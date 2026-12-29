//! SQLite persistence helpers for workspaces, segments, playback state, and edit logs (`T-109`, `T-203`).

use el_model::{EditOp, Ms, Segment, SegmentId, SegmentList, TimingSource, WordTiming};
use el_repeat::{RepeatMode, RepeatState};
use el_storage::Storage;
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use ulid::Ulid;

use crate::AppServiceError;

const MAX_EDIT_LOG_STEPS: i64 = 200;

/// Resumed playback parameters loaded from `playback_state`.
#[derive(Debug, Clone)]
pub struct PlaybackResume {
    pub pos_ms: Ms,
    pub segment_id: Option<SegmentId>,
    pub repeat_mode: RepeatMode,
    pub rate: f32,
    pub volume: f32,
}

pub struct LoadedWorkspace {
    pub workspace_id: String,
    pub segments: Option<SegmentList>,
    pub resume: Option<PlaybackResume>,
    pub undo_stack: Vec<EditOp>,
    pub redo_stack: Vec<EditOp>,
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

pub fn load_or_create_workspace(
    storage: &Storage,
    quick_hash: &str,
    media_path: &Path,
    duration_ms: Ms,
    title: &str,
) -> Result<LoadedWorkspace, AppServiceError> {
    let conn = storage.conn();
    let now = now_epoch_secs();
    let file_size =
        std::fs::metadata(media_path).map_or(0_i64, |m| i64::try_from(m.len()).unwrap_or(i64::MAX));
    let path_str = media_path.to_string_lossy().to_string();

    let existing_media_id: Option<String> = conn
        .query_row(
            "SELECT id FROM media_file WHERE quick_hash = ?1",
            [quick_hash],
            |row| row.get(0),
        )
        .optional()?;

    let media_id = if let Some(id) = existing_media_id {
        conn.execute(
            "UPDATE media_file SET path = ?1, last_opened_at = ?2 WHERE id = ?3",
            params![path_str, now, id],
        )?;
        id
    } else {
        let id = Ulid::new().to_string();
        conn.execute(
            "INSERT INTO media_file (id, quick_hash, path, size, duration_ms, kind, last_opened_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'audio', ?6)",
            params![id, quick_hash, path_str, file_size, duration_ms.0, now],
        )?;
        id
    };

    let existing_ws_id: Option<String> = conn
        .query_row(
            "SELECT id FROM workspace WHERE media_id = ?1 LIMIT 1",
            [&media_id],
            |row| row.get(0),
        )
        .optional()?;

    let workspace_id = if let Some(ws_id) = existing_ws_id {
        conn.execute(
            "UPDATE workspace SET updated_at = ?1 WHERE id = ?2",
            params![now, ws_id],
        )?;
        ws_id
    } else {
        let ws_id = Ulid::new().to_string();
        conn.execute(
            "INSERT INTO workspace (id, media_id, title, language, updated_at)
             VALUES (?1, ?2, ?3, 'en', ?4)",
            params![ws_id, media_id, title, now],
        )?;
        return Ok(LoadedWorkspace {
            workspace_id: ws_id,
            segments: None,
            resume: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        });
    };

    let resume = load_playback_resume(storage, &workspace_id)?;
    let mut undo_stack = load_edit_logs(storage, &workspace_id)?;
    let count: usize = storage.get_setting(&format!("segment.redo.{workspace_id}"))?;
    let mut redo_stack = undo_stack.split_off(undo_stack.len().saturating_sub(count));
    redo_stack.reverse();
    // The segment table omits lineage and stores only a check_text flag.
    // Recover these from the nearest edit without replacing current text or timing.
    let mut metadata = HashMap::new();
    for op in &redo_stack {
        for seg in &op.removed {
            metadata.insert(seg.id, seg);
        }
    }
    for op in &undo_stack {
        for seg in &op.inserted {
            metadata.insert(seg.id, seg);
        }
    }
    let segments = load_segments(storage, &workspace_id, duration_ms, &metadata)?;
    let segments = if segments.is_none() && (!undo_stack.is_empty() || !redo_stack.is_empty()) {
        Some(SegmentList::empty(duration_ms)?)
    } else {
        segments
    };

    Ok(LoadedWorkspace {
        workspace_id,
        segments,
        resume,
        undo_stack,
        redo_stack,
    })
}

fn load_segments(
    storage: &Storage,
    workspace_id: &str,
    duration_ms: Ms,
    metadata: &HashMap<SegmentId, &Segment>,
) -> Result<Option<SegmentList>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT id, start_ms, end_ms, text, translation, note, speaker, selected, check_text, needs_text
         FROM segment WHERE workspace_id = ?1 ORDER BY idx ASC",
    )?;
    let rows = stmt.query_map([workspace_id], |row| {
        let id_str: String = row.get(0)?;
        let start_ms: i64 = row.get(1)?;
        let end_ms: i64 = row.get(2)?;
        let text: String = row.get(3)?;
        let translation: Option<String> = row.get(4)?;
        let note: Option<String> = row.get(5)?;
        let speaker: Option<String> = row.get(6)?;
        let selected: i64 = row.get(7)?;
        let check_text: i64 = row.get(8)?;
        let needs_text: i64 = row.get(9)?;
        Ok((
            id_str,
            start_ms,
            end_ms,
            text,
            translation,
            note,
            speaker,
            selected,
            check_text,
            needs_text,
        ))
    })?;

    let mut segs = Vec::new();
    for r in rows {
        let (
            id_str,
            start_ms,
            end_ms,
            text,
            translation,
            note,
            speaker,
            selected,
            check_text,
            needs_text,
        ) = r?;
        let Ok(ulid) = Ulid::from_string(&id_str) else {
            continue;
        };
        segs.push(Segment {
            id: SegmentId(ulid),
            origin: Vec::new(),
            start: Ms(start_ms),
            end: Ms(end_ms),
            text,
            translation: translation.unwrap_or_default(),
            note: note.unwrap_or_default(),
            speaker,
            selected: selected != 0,
            check_text: (check_text != 0).then(String::new),
            needs_text: needs_text != 0,
            words: Vec::new(),
        });
    }

    if segs.is_empty() {
        return Ok(None);
    }

    let mut by_seg = load_word_timings(storage, workspace_id)?;
    for seg in &mut segs {
        if let Some(snapshot) = metadata.get(&seg.id) {
            seg.origin.clone_from(&snapshot.origin);
            if seg.check_text.is_some() && snapshot.check_text.is_some() {
                seg.check_text.clone_from(&snapshot.check_text);
            }
        }
        if let Some(words) = by_seg.remove(&seg.id.0.to_string()) {
            seg.words = words;
        }
    }

    Ok(SegmentList::new(segs, duration_ms).ok())
}

fn load_word_timings(
    storage: &Storage,
    workspace_id: &str,
) -> Result<HashMap<String, Vec<WordTiming>>, AppServiceError> {
    let mut wt_stmt = storage.conn().prepare(
        "SELECT wt.segment_id, wt.token_index, wt.start_ms, wt.end_ms, wt.source
         FROM word_timing wt
         JOIN segment s ON wt.segment_id = s.id
         WHERE s.workspace_id = ?1
         ORDER BY wt.segment_id, wt.token_index",
    )?;
    let mut wt_rows = wt_stmt.query([workspace_id])?;
    let mut by_seg: HashMap<String, Vec<WordTiming>> = HashMap::new();
    while let Some(r) = wt_rows.next()? {
        let seg_id: String = r.get(0)?;
        let token_idx: i64 = r.get(1)?;
        let start_ms: i64 = r.get(2)?;
        let end_ms: i64 = r.get(3)?;
        if let Ok(token_index) = u32::try_from(token_idx) {
            by_seg.entry(seg_id).or_default().push(WordTiming {
                token_index,
                start: Ms(start_ms),
                end: Ms(end_ms),
                source: match r.get::<_, String>(4)?.as_str() {
                    "enhanced_lrc" => TimingSource::EnhancedLrc,
                    "asr" => TimingSource::Asr,
                    "estimated" => TimingSource::Estimated,
                    _ => TimingSource::ForcedAlign,
                },
            });
        }
    }
    Ok(by_seg)
}

fn timing_source(source: TimingSource) -> &'static str {
    match source {
        TimingSource::EnhancedLrc => "enhanced_lrc",
        TimingSource::Asr => "asr",
        TimingSource::ForcedAlign => "forced_align",
        TimingSource::Estimated => "estimated",
    }
}

#[allow(dead_code)]
pub fn save_segment_word_timings(
    storage: &mut Storage,
    segment_id: &str,
    words: &[WordTiming],
) -> Result<(), AppServiceError> {
    let tx = storage.conn_mut().transaction()?;
    tx.execute(
        "DELETE FROM word_timing WHERE segment_id = ?1",
        [segment_id],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO word_timing (segment_id, token_index, start_ms, end_ms, source)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for wt in words {
            stmt.execute(params![
                segment_id,
                i64::from(wt.token_index),
                wt.start.0,
                wt.end.0,
                timing_source(wt.source),
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn save_segments(
    storage: &mut Storage,
    workspace_id: &str,
    segments: &SegmentList,
) -> Result<(), AppServiceError> {
    save_history(storage, workspace_id, segments, None)
}

// SEG-020: the snapshot and edit cursor must either both commit or both roll back.
pub fn save_history(
    storage: &mut Storage,
    workspace_id: &str,
    segments: &SegmentList,
    history: Option<(usize, Option<&EditOp>)>,
) -> Result<(), AppServiceError> {
    let tx = storage.conn_mut().transaction()?;
    let correction = history
        .and_then(|(_, op)| op)
        .filter(|op| op.removed.len() == 1 && super::is_subtitle_edit(op));
    if let Some(op) = correction {
        let before = &op.removed[0];
        let after = &op.inserted[0];
        let id = after.id.0.to_string();
        let changed = tx.execute(
            "UPDATE segment SET text=?1, translation=?2, needs_text=?3
                WHERE workspace_id=?4 AND id=?5 AND text=?6 AND COALESCE(translation, '')=?7",
            params![
                after.text,
                after.translation,
                after.needs_text,
                workspace_id,
                id,
                before.text,
                before.translation
            ],
        )?;
        if changed != 1 {
            return Err(el_model::ModelError::EditConflict.into());
        }
        if before.text != after.text {
            tx.execute("DELETE FROM word_timing WHERE segment_id=?1", [id])?;
        }
    } else {
        replace_snapshot(&tx, workspace_id, segments)?;
    }
    if let Some((redo_count, edit)) = history {
        let count = if let Some(op) = edit {
            tx.execute("DELETE FROM segment_edit_log WHERE id IN (SELECT id FROM segment_edit_log WHERE workspace_id = ?1 ORDER BY id DESC LIMIT ?2)", params![workspace_id, redo_count])?;
            push_edit_log(&tx, workspace_id, op)?;
            0
        } else {
            redo_count
        };
        tx.execute(
            "INSERT OR REPLACE INTO setting (key, value_json) VALUES (?1, ?2)",
            params![format!("segment.redo.{workspace_id}"), count.to_string()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn replace_snapshot(
    tx: &rusqlite::Transaction,
    workspace_id: &str,
    segments: &SegmentList,
) -> Result<(), AppServiceError> {
    tx.execute(
        "DELETE FROM segment WHERE workspace_id = ?1",
        [workspace_id],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO segment (id, workspace_id, idx, start_ms, end_ms, text, translation, note, speaker, selected, check_text, needs_text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        for (idx, seg) in segments.as_slice().iter().enumerate() {
            stmt.execute(params![
                seg.id.0.to_string(),
                workspace_id,
                i64::try_from(idx).unwrap_or(i64::MAX),
                seg.start.0,
                seg.end.0,
                seg.text,
                seg.translation,
                seg.note,
                seg.speaker,
                i64::from(seg.selected),
                i64::from(seg.check_text.is_some()),
                i64::from(seg.needs_text),
            ])?;
        }
    }
    {
        let mut wt_stmt = tx.prepare(
            "INSERT INTO word_timing (segment_id, token_index, start_ms, end_ms, source)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for seg in segments.as_slice() {
            let sid = seg.id.0.to_string();
            for wt in &seg.words {
                wt_stmt.execute(params![
                    sid,
                    i64::from(wt.token_index),
                    wt.start.0,
                    wt.end.0,
                    timing_source(wt.source),
                ])?;
            }
        }
    }
    Ok(())
}

fn load_playback_resume(
    storage: &Storage,
    workspace_id: &str,
) -> Result<Option<PlaybackResume>, AppServiceError> {
    let row = storage
        .conn()
        .query_row(
            "SELECT pos_ms, segment_id, repeat_mode, rate, volume FROM playback_state WHERE workspace_id = ?1",
            [workspace_id],
            |r| {
                let pos_ms: i64 = r.get(0)?;
                let seg_id: Option<String> = r.get(1)?;
                let mode_str: String = r.get(2)?;
                let rate: f64 = r.get(3)?;
                let volume: f64 = r.get(4)?;
                Ok((pos_ms, seg_id, mode_str, rate, volume))
            },
        )
        .optional()?;

    let Some((pos_ms, seg_id, mode_str, rate, volume)) = row else {
        return Ok(None);
    };

    let repeat_mode = RepeatMode::from_name(&mode_str);
    let segment_id = seg_id
        .and_then(|s| Ulid::from_string(&s).ok())
        .map(SegmentId);

    #[allow(clippy::cast_possible_truncation)]
    Ok(Some(PlaybackResume {
        pos_ms: Ms(pos_ms),
        segment_id,
        repeat_mode,
        rate: rate as f32,
        volume: volume as f32,
    }))
}

pub fn save_playback_state(
    storage: &Storage,
    workspace_id: &str,
    state: &RepeatState,
    saved_mode: Option<RepeatMode>,
    rate: f32,
    volume: f32,
) -> Result<(), AppServiceError> {
    let mode_str = saved_mode.unwrap_or(state.mode).as_str();
    let seg_str = state.current_segment.map(|id| id.0.to_string());
    storage.conn().execute(
        "INSERT INTO playback_state (workspace_id, pos_ms, segment_id, repeat_mode, rate, volume)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(workspace_id) DO UPDATE SET
           pos_ms = excluded.pos_ms,
           segment_id = excluded.segment_id,
           repeat_mode = excluded.repeat_mode,
           rate = excluded.rate,
           volume = excluded.volume",
        params![
            workspace_id,
            state.pos.0,
            seg_str,
            mode_str,
            f64::from(rate),
            f64::from(volume),
        ],
    )?;
    Ok(())
}

fn push_edit_log(
    tx: &rusqlite::Transaction,
    workspace_id: &str,
    op: &EditOp,
) -> Result<(), AppServiceError> {
    let op_json =
        serde_json::to_string(op).map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    let now = now_epoch_secs();
    tx.execute(
        "INSERT INTO segment_edit_log (workspace_id, op_json, created_at) VALUES (?1, ?2, ?3)",
        params![workspace_id, op_json, now],
    )?;
    tx.execute(
        "DELETE FROM segment_edit_log WHERE workspace_id = ?1 AND id NOT IN (
            SELECT id FROM segment_edit_log WHERE workspace_id = ?1 ORDER BY id DESC LIMIT ?2
        )",
        params![workspace_id, MAX_EDIT_LOG_STEPS],
    )?;
    Ok(())
}

fn load_edit_logs(storage: &Storage, workspace_id: &str) -> Result<Vec<EditOp>, AppServiceError> {
    let mut stmt = storage
        .conn()
        .prepare("SELECT op_json FROM segment_edit_log WHERE workspace_id = ?1 ORDER BY id ASC")?;
    let rows = stmt.query_map([workspace_id], |row| row.get::<_, String>(0))?;
    let mut ops = Vec::new();
    for r in rows {
        if let Ok(op) = serde_json::from_str::<EditOp>(&r?) {
            ops.push(op);
        }
    }
    Ok(ops)
}
