//! Dictation session, progress save/resume, and score report persistence (`SPEC-DCT §5`, `T-407`).

use el_dictation::{align, ScoringPolicy};
use el_storage::Storage;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use ulid::Ulid;

use crate::AppServiceError;

/// Dictation mode (`SPEC-DCT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationMode {
    /// Word-by-word cloze dictation.
    Word,
    /// Sentence-by-sentence dictation.
    Sentence,
    /// Full-passage free dictation.
    Free,
}

impl DictationMode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::Sentence => "sentence",
            Self::Free => "free",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "word" => Self::Word,
            "free" => Self::Free,
            _ => Self::Sentence,
        }
    }
}

/// Persisted per-segment dictation item (`DATA-MODEL §4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationItemRecord {
    /// Target segment ID.
    pub segment_id: String,
    /// User input text (or JSON for word slots).
    pub input: String,
    /// Alignment/result JSON payload.
    pub result_json: String,
    /// Hint usage JSON payload.
    pub hints_json: String,
    /// Number of attempts.
    pub attempts: u32,
    /// Elapsed time in milliseconds.
    pub elapsed_ms: i64,
}

/// Summary report generated upon finishing a dictation session (`DCT-074`, `AT-DCT-015`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationReport {
    /// Session mode.
    pub mode: DictationMode,
    /// Whether reference text was available (`AT-DCT-015`).
    pub has_reference: bool,
    /// Integer score (`None` when `has_reference == false`).
    pub score: Option<u8>,
    /// Total scored tokens (`N`).
    pub n: usize,
    /// Correct tokens (`C`).
    pub c: usize,
    /// Substituted tokens (`S`).
    pub s: usize,
    /// Missing tokens (`D`).
    pub d: usize,
    /// Extra tokens (`I`).
    pub i: usize,
    /// Total elapsed milliseconds.
    pub elapsed_ms: i64,
}

/// Persisted dictation session header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationSessionRecord {
    /// Session ULID.
    pub id: String,
    /// Workspace ID.
    pub workspace_id: String,
    /// Dictation mode.
    pub mode: DictationMode,
    /// `"in_progress"` or `"completed"`.
    pub status: String,
    /// Epoch start timestamp.
    pub started_at: i64,
    /// Epoch finish timestamp.
    pub finished_at: Option<i64>,
    /// Final report if completed.
    pub report: Option<DictationReport>,
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Creates a new `in_progress` dictation session in `user.db`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite insert fails.
pub fn start_session(
    storage: &Storage,
    workspace_id: &str,
    mode: DictationMode,
    settings_json: &str,
) -> Result<String, AppServiceError> {
    let id = Ulid::new().to_string();
    let now = now_epoch_secs();
    storage.conn().execute(
        "INSERT INTO dictation_session (id, workspace_id, mode, settings_json, status, started_at)
         VALUES (?1, ?2, ?3, ?4, 'in_progress', ?5)",
        params![id, workspace_id, mode.as_str(), settings_json, now],
    )?;
    Ok(id)
}

/// Upserts progress for one segment inside an active dictation session (`DCT-071`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite upsert fails.
pub fn save_item(
    storage: &Storage,
    session_id: &str,
    item: &DictationItemRecord,
) -> Result<(), AppServiceError> {
    let result = crate::focus::dictation_result(
        storage,
        session_id,
        &item.segment_id,
        &item.input,
        &item.result_json,
    )?;
    storage.conn().execute(
        "INSERT INTO dictation_item (session_id, segment_id, input, result_json, hints_json, attempts, elapsed_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(session_id, segment_id) DO UPDATE SET
           input = excluded.input,
           result_json = excluded.result_json,
           hints_json = excluded.hints_json,
           attempts = excluded.attempts,
           elapsed_ms = excluded.elapsed_ms",
        params![
            session_id,
            item.segment_id,
            item.input,
            result,
            item.hints_json,
            i64::from(item.attempts),
            item.elapsed_ms,
        ],
    )?;
    Ok(())
}

/// Loads all saved items for `session_id` (`AT-DCT-013`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query fails.
pub fn load_session_items(
    storage: &Storage,
    session_id: &str,
) -> Result<Vec<DictationItemRecord>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT segment_id, input, result_json, hints_json, attempts, elapsed_ms
         FROM dictation_item WHERE session_id = ?1",
    )?;
    let rows = stmt.query_map([session_id], |r| {
        let attempts: i64 = r.get(4)?;
        Ok(DictationItemRecord {
            segment_id: r.get(0)?,
            input: r.get(1)?,
            result_json: r.get(2)?,
            hints_json: r.get(3)?,
            attempts: u32::try_from(attempts).unwrap_or(0),
            elapsed_ms: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Completes `session_id`, computes [`DictationReport`], and moves it from progress saves to history (`AT-DCT-014`, `AT-DCT-015`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query or update fails.
pub fn finish_session(
    storage: &Storage,
    session_id: &str,
    references: &[(String, String)],
    lang: &str,
    policy: &ScoringPolicy,
) -> Result<DictationReport, AppServiceError> {
    let mode_str: String = storage
        .conn()
        .query_row(
            "SELECT mode FROM dictation_session WHERE id = ?1",
            [session_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "sentence".to_string());
    let mode = DictationMode::parse(&mode_str);

    let items = load_session_items(storage, session_id)?;
    let has_reference = references.iter().any(|(_, txt)| !txt.trim().is_empty());
    let elapsed_ms: i64 = items.iter().map(|it| it.elapsed_ms).sum();

    let mut total_n = 0_usize;
    let mut total_c = 0_usize;
    let mut total_s = 0_usize;
    let mut total_d = 0_usize;
    let mut total_i = 0_usize;

    if has_reference {
        for (seg_id, ref_text) in references {
            if ref_text.trim().is_empty() {
                continue;
            }
            let typed = items
                .iter()
                .find(|it| &it.segment_id == seg_id)
                .map_or("", |it| it.input.as_str());
            let aligned = align(ref_text, typed, lang, policy);
            total_n += aligned.stats.n;
            total_c += aligned.stats.c;
            total_s += aligned.stats.s;
            total_d += aligned.stats.d;
            total_i += aligned.stats.i;
        }
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let score = if has_reference {
        let denom = (total_n + total_i).max(1);
        Some(
            ((100.0 * (total_c as f64)) / (denom as f64))
                .round()
                .clamp(0.0, 100.0) as u8,
        )
    } else {
        None
    };

    let report = DictationReport {
        mode,
        has_reference,
        score,
        n: total_n,
        c: total_c,
        s: total_s,
        d: total_d,
        i: total_i,
        elapsed_ms,
    };
    let report_json = serde_json::to_string(&report)
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    let now = now_epoch_secs();

    storage.conn().execute(
        "UPDATE dictation_session SET status = 'completed', finished_at = ?1, report_json = ?2 WHERE id = ?3",
        params![now, report_json, session_id],
    )?;

    Ok(report)
}

/// Lists sessions by `status` (`"in_progress"` or `"completed"`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query fails.
pub fn list_sessions_by_status(
    storage: &Storage,
    workspace_id: &str,
    status: &str,
) -> Result<Vec<DictationSessionRecord>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT id, mode, status, started_at, finished_at, report_json
         FROM dictation_session WHERE workspace_id = ?1 AND status = ?2 ORDER BY started_at DESC",
    )?;
    let rows = stmt.query_map(params![workspace_id, status], |r| {
        let id: String = r.get(0)?;
        let mode_str: String = r.get(1)?;
        let st: String = r.get(2)?;
        let started_at: i64 = r.get(3)?;
        let finished_at: Option<i64> = r.get(4)?;
        let report_json: Option<String> = r.get(5)?;
        Ok((id, mode_str, st, started_at, finished_at, report_json))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, mode_str, st, started_at, finished_at, report_json) = row?;
        let report = report_json.and_then(|j| serde_json::from_str(&j).ok());
        out.push(DictationSessionRecord {
            id,
            workspace_id: workspace_id.to_string(),
            mode: DictationMode::parse(&mode_str),
            status: st,
            started_at,
            finished_at,
            report,
        });
    }
    Ok(out)
}
