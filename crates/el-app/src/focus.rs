//! DCT-075, ORL-020, LIB-071/072: review verified, unresolved full-sentence attempts.
use crate::{m5::ReviewItem, AppServiceError};
use el_dictation::{align, PunctuationPolicy, ScoringPolicy, TokenStatus};
use el_scoring::WordScore;
use el_storage::Storage;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use ulid::Ulid;

/// A retriable sentence and the reference words that need work.
pub struct Focus {
    /// Source verified against the current workspace.
    pub item: ReviewItem,
    /// Missing, incorrect or low-scoring words.
    pub words: Vec<String>,
    /// Extra words in a dictation attempt.
    pub extra: bool,
}

fn snapshot(text: &str, words: &[&str], extra: bool) -> Value {
    json!({"id":format!("focus-{}",Ulid::new()),"text":text,"words":words,"extra":extra})
}

pub(crate) fn dictation_result(
    db: &Storage,
    session: &str,
    segment: &str,
    input: &str,
    previous: &str,
) -> Result<String, AppServiceError> {
    let reference: Option<String> = db
        .conn()
        .query_row(
            "SELECT s.text FROM segment s JOIN dictation_session d ON d.workspace_id=s.workspace_id
         WHERE d.id=?1 AND s.id=?2 AND d.mode='sentence' AND trim(s.text)<>''",
            [session, segment],
            |r| r.get(0),
        )
        .optional()?;
    let Some(text) = reference else {
        return Ok(previous.into());
    };
    let mut result: Value = serde_json::from_str(previous).unwrap_or(Value::Null);
    if !result.is_object() {
        return Ok(previous.into());
    }
    let policy = ScoringPolicy {
        punctuation: PunctuationPolicy::Ignore,
        ..ScoringPolicy::default()
    };
    let diff = align(&text, input, "en", &policy);
    let words: Vec<_> = diff
        .items
        .iter()
        .filter(|i| i.status != TokenStatus::Correct)
        .map(|i| i.reference.text.as_str())
        .collect();
    result["focus"] = snapshot(&text, &words, !diff.extras.is_empty());
    Ok(result.to_string())
}

pub(crate) fn speaking_detail(text: &str, scores: &[WordScore], full: bool) -> String {
    if !full || scores.is_empty() {
        return json!(scores).to_string();
    }
    let words: Vec<_> = scores
        .iter()
        .filter(|s| s.score < 60.)
        .map(|s| s.word.as_str())
        .collect();
    json!({"wordScores":scores,"focus":snapshot(text,&words,false)}).to_string()
}

/// TODO(Q-017): rank attempts before filtering successful answers. Partial recordings
/// and legacy entries without a reference snapshot cannot replace a full attempt.
///
/// # Errors
/// Propagates database query errors.
pub fn list(db: &Storage) -> Result<Vec<Focus>, AppServiceError> {
    let mut stmt=db.conn().prepare(
        "WITH history(kind,ws,seg,detail,seq) AS (
           SELECT 'dictation',d.workspace_id,i.segment_id,i.result_json,i.rowid
           FROM dictation_item i JOIN dictation_session d ON d.id=i.session_id WHERE d.mode='sentence'
           UNION ALL
           SELECT 'speaking',r.workspace_id,r.segment_id,p.detail_json,r.rowid
           FROM recording r JOIN speaking_score p ON p.recording_id=r.id
         ), snapshots AS (
           SELECT kind,ws,seg,seq,json_extract(CASE WHEN json_valid(detail) THEN detail END,'$.focus') AS f
           FROM history
         ), ranked AS (
           SELECT *,row_number() OVER (PARTITION BY kind,ws,seg ORDER BY
               substr(json_extract(f,'$.id'),7,10) DESC,seq DESC) AS priority
           FROM snapshots WHERE json_valid(f) AND json_type(f)='object'
         )
         SELECT ranked.kind,ws,seg,f,m.path,m.quick_hash FROM ranked
         JOIN segment s ON s.id=seg AND s.workspace_id=ws
         JOIN workspace w ON w.id=ws JOIN media_file m ON m.id=w.media_id
         WHERE priority=1 AND s.text=json_extract(f,'$.text')
           AND (json_array_length(f,'$.words')>0 OR json_extract(f,'$.extra')=1)
         ORDER BY json_extract(f,'$.id') DESC")?;
    let mut rows = stmt.query([])?;
    let mut queue = Vec::new();
    while let Some(row) = rows.next()? {
        let raw: String = row.get(3)?;
        let Ok(data) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(id) = data["id"].as_str() else {
            continue;
        };
        queue.push(Focus {
            item: ReviewItem {
                id: id.into(),
                source: row.get(0)?,
                workspace: row.get(1)?,
                segment_id: row.get(2)?,
                snapshot_text: data["text"].as_str().unwrap_or_default().into(),
                path: row.get(4)?,
                hash: row.get(5)?,
                changed: false,
                day: String::new(),
            },
            words: serde_json::from_value(data["words"].clone()).unwrap_or_default(),
            extra: data["extra"].as_bool().unwrap_or(false),
        });
    }
    Ok(queue)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictation::{save_item, start_session, DictationItemRecord, DictationMode};

    #[test]
    fn lib_072_reopen_exact_sentence_and_reject_resolved_attempt(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let media = root.path().join("test.wav");
        let mut audio = hound::WavWriter::create(
            &media,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for _ in 0..16000 {
            audio.write_sample(100_i16)?;
        }
        audio.finalize()?;
        std::fs::write(
            media.with_extension("lrc"),
            "[00:00.00]First\n[00:01.00]Second\n",
        )?;
        let mut app = crate::AppService::new_in_memory(root.path())?;
        let ws = app.open_media(&media, true)?;
        let segment = &ws.segments[1];
        let workspace = app.active_workspace_id().ok_or("no workspace")?.to_owned();
        let submit = |app: &crate::AppService, answer: &str| {
            let sid = start_session(app.storage(), &workspace, DictationMode::Sentence, "{}")?;
            save_item(
                app.storage(),
                &sid,
                &DictationItemRecord {
                    segment_id: segment.id.clone(),
                    input: answer.into(),
                    result_json: "{}".into(),
                    hints_json: "{}".into(),
                    attempts: 1,
                    elapsed_ms: 50,
                },
            )
        };
        submit(&app, "Secnd")?;
        let id = list(app.storage())?.pop().ok_or("missing attempt")?.item.id;
        let review = app.open_review(&id, true)?;
        assert_eq!(review.current_segment_id.as_ref(), Some(&segment.id));
        submit(&app, "Second")?;
        assert_eq!(list(app.storage())?.len(), 0);
        assert!(matches!(
            app.open_review(&id, true),
            Err(AppServiceError::ReviewChanged)
        ));
        Ok(())
    }

    #[test]
    fn dct_075_latest_submission_resolves_errors_and_invalidates_stale_targets(
    ) -> Result<(), AppServiceError> {
        let db = Storage::open_in_memory()?;
        db.conn().execute_batch("
          INSERT INTO media_file VALUES('m','abc','lesson.wav',1,3000,'audio',1);
          INSERT INTO workspace VALUES('w','m',NULL,'lesson','en',1);
          INSERT INTO segment(id,workspace_id,idx,start_ms,end_ms,text) VALUES('s','w',0,0,3000,'Hello world');")?;
        let sid = start_session(&db, "w", DictationMode::Sentence, "{}")?;
        let submit = |input: &str| {
            save_item(
                &db,
                &sid,
                &DictationItemRecord {
                    segment_id: "s".into(),
                    input: input.into(),
                    result_json: "{}".into(),
                    hints_json: "{}".into(),
                    attempts: 1,
                    elapsed_ms: 12,
                },
            )
        };
        submit("helo")?;
        let queue = list(&db)?;
        assert_eq!(queue[0].words, ["Hello", "world"]);
        let key = &queue[0].item.id;
        db.conn().execute("UPDATE segment SET text='Edited'", [])?;
        assert_eq!(list(&db)?.len(), 0);
        db.conn()
            .execute("UPDATE segment SET text='Hello world'", [])?;
        submit("Hello world now")?;
        assert!(list(&db)?[0].extra);
        assert_ne!(list(&db)?[0].item.id, *key);
        submit("Hello world")?;
        assert_eq!(list(&db)?.len(), 0);
        Ok(())
    }

    #[test]
    fn orl_020_only_below_sixty_and_legacy_arrays_are_skipped() -> Result<(), AppServiceError> {
        let db = Storage::open_in_memory()?;
        db.conn().execute_batch("
          INSERT INTO media_file VALUES('m','abc','lesson.wav',1,3000,'audio',1);
          INSERT INTO workspace VALUES('w','m',NULL,'lesson','en',1);
          INSERT INTO segment(id,workspace_id,idx,start_ms,end_ms,text) VALUES('s','w',0,0,3000,'Hello world');
          INSERT INTO recording VALUES('r','w','s','rec.wav',1000,1);
          INSERT INTO speaking_score VALUES('r','prosody',50,50,50,50,50,50,'[]');")?;
        assert_eq!(list(&db)?.len(), 0);
        let word = |text: &str, score| WordScore {
            word: text.into(),
            score,
            start_ms: 0,
            end_ms: 1,
            intonation: 0.,
            energy: 0.,
            phonemes: vec![],
        };
        for (score, n) in [(59.9, 1), (60., 0)] {
            let detail = speaking_detail(
                "Hello world",
                &[word("Hello", score), word("world", 60.)],
                true,
            );
            db.conn()
                .execute("UPDATE speaking_score SET detail_json=?1", [detail])?;
            let queue = list(&db)?;
            assert_eq!(queue.len(), n);
            if n > 0 {
                assert_eq!(queue[0].words, ["Hello"]);
            }
        }
        Ok(())
    }
}
