//! M5 persistence: vocabulary notebook (`T-504`), hard sentences (`T-505`), study logs & check-ins (`T-506`).

use el_storage::Storage;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use ulid::Ulid;

use crate::AppServiceError;

/// Source of a saved hard sentence (`DATA-MODEL §4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HardSentenceSource {
    /// Starred manually (`Mod+B`).
    Manual,
    /// Added from dictation score report.
    Dictation,
    /// Added from speaking practice.
    Speaking,
}

impl HardSentenceSource {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Dictation => "dictation",
            Self::Speaking => "speaking",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "dictation" => Self::Dictation,
            "speaking" => Self::Speaking,
            _ => Self::Manual,
        }
    }
}

/// Hard sentence entry (`T-505`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardSentence {
    /// ULID.
    pub id: String,
    /// Workspace ID.
    pub workspace_id: String,
    /// Segment ID.
    pub segment_id: String,
    /// Snapshot text at save time.
    pub snapshot_text: String,
    /// Origin source.
    pub source: HardSentenceSource,
    /// Epoch seconds created.
    pub created_at: i64,
}

/// Vocabulary notebook entry (`T-504`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VocabEntry {
    /// ULID.
    pub id: String,
    /// Surface word.
    pub word: String,
    /// Lemma form.
    pub lemma: String,
    /// Mastery level `1..=5`.
    pub level: u8,
    /// Context sentence or note JSON.
    pub context_json: String,
    /// Epoch seconds added.
    pub added_at: i64,
    /// Review metadata JSON.
    pub review_json: String,
}

/// Daily study summary (`T-506`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyStats {
    /// Total active study time in milliseconds.
    pub total_active_ms: i64,
    /// Number of checked-in days.
    pub checkin_days: usize,
    /// Whether today (`YYYY-MM-DD`) is checked in.
    pub checked_in_today: bool,
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Adds or updates a word in the vocabulary notebook (`T-504`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query or write fails.
pub fn upsert_vocab(
    storage: &Storage,
    word: &str,
    lemma: &str,
    level: u8,
    context_json: &str,
) -> Result<VocabEntry, AppServiceError> {
    let clamped_level = level.clamp(1, 5);
    let now = now_epoch_secs();
    let existing: Option<(String, i64, String)> = storage
        .conn()
        .query_row(
            "SELECT id, added_at, review_json FROM vocab_entry WHERE lower(word) = lower(?1) LIMIT 1",
            [word],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    if let Some((id, added_at, review_json)) = existing {
        storage.conn().execute(
            "UPDATE vocab_entry SET level = ?1, context_json = ?2 WHERE id = ?3",
            params![i64::from(clamped_level), context_json, id],
        )?;
        return Ok(VocabEntry {
            id,
            word: word.to_string(),
            lemma: lemma.to_string(),
            level: clamped_level,
            context_json: context_json.to_string(),
            added_at,
            review_json,
        });
    }

    let id = Ulid::new().to_string();
    let review_json = "{}".to_string();
    storage.conn().execute(
        "INSERT INTO vocab_entry (id, word, lemma, level, context_json, added_at, review_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            word,
            lemma,
            i64::from(clamped_level),
            context_json,
            now,
            review_json
        ],
    )?;

    Ok(VocabEntry {
        id,
        word: word.to_string(),
        lemma: lemma.to_string(),
        level: clamped_level,
        context_json: context_json.to_string(),
        added_at: now,
        review_json,
    })
}

/// Lists vocabulary entries optionally filtered by mastery `level` (`1..=5`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query fails.
pub fn list_vocab(
    storage: &Storage,
    level: Option<u8>,
) -> Result<Vec<VocabEntry>, AppServiceError> {
    let mut out = Vec::new();
    if let Some(lvl) = level {
        let mut stmt = storage.conn().prepare(
            "SELECT id, word, lemma, level, context_json, added_at, review_json
             FROM vocab_entry WHERE level = ?1 ORDER BY added_at DESC",
        )?;
        let rows = stmt.query_map([i64::from(lvl)], map_vocab_row)?;
        for r in rows {
            out.push(r?);
        }
    } else {
        let mut stmt = storage.conn().prepare(
            "SELECT id, word, lemma, level, context_json, added_at, review_json
             FROM vocab_entry ORDER BY added_at DESC",
        )?;
        let rows = stmt.query_map([], map_vocab_row)?;
        for r in rows {
            out.push(r?);
        }
    }
    Ok(out)
}

fn map_vocab_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<VocabEntry> {
    let lvl: i64 = r.get(3)?;
    Ok(VocabEntry {
        id: r.get(0)?,
        word: r.get(1)?,
        lemma: r.get(2)?,
        level: u8::try_from(lvl).unwrap_or(1),
        context_json: r.get(4)?,
        added_at: r.get(5)?,
        review_json: r.get(6)?,
    })
}

/// Saves a hard sentence (`T-505`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite insert fails.
pub fn add_hard_sentence(
    storage: &Storage,
    workspace_id: &str,
    segment_id: &str,
    snapshot_text: &str,
    source: HardSentenceSource,
) -> Result<HardSentence, AppServiceError> {
    let id = Ulid::new().to_string();
    let now = now_epoch_secs();
    storage.conn().execute(
        "INSERT INTO hard_sentence (id, workspace_id, segment_id, snapshot_text, source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, workspace_id, segment_id, snapshot_text, source.as_str(), now],
    )?;
    Ok(HardSentence {
        id,
        workspace_id: workspace_id.to_string(),
        segment_id: segment_id.to_string(),
        snapshot_text: snapshot_text.to_string(),
        source,
        created_at: now,
    })
}

/// Lists all saved hard sentences (`T-505`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query fails.
pub fn list_hard_sentences(storage: &Storage) -> Result<Vec<HardSentence>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT id, workspace_id, segment_id, snapshot_text, source, created_at
         FROM hard_sentence ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let src: String = r.get(4)?;
        Ok(HardSentence {
            id: r.get(0)?,
            workspace_id: r.get(1)?,
            segment_id: r.get(2)?,
            snapshot_text: r.get(3)?,
            source: HardSentenceSource::parse(&src),
            created_at: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Logs study activity duration and records daily check-in (`T-506`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite insert/upsert fails.
pub fn log_study_and_checkin(
    storage: &Storage,
    date: &str,
    workspace_id: Option<&str>,
    activity: &str,
    active_ms: i64,
    goal_json: &str,
) -> Result<StudyStats, AppServiceError> {
    let id = Ulid::new().to_string();
    let now = now_epoch_secs();
    storage.conn().execute(
        "INSERT INTO study_log (id, date, workspace_id, activity, active_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, date, workspace_id, activity, active_ms.max(0)],
    )?;
    storage.conn().execute(
        "INSERT INTO checkin (date, goal_json, done_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(date) DO UPDATE SET done_at = excluded.done_at",
        params![date, goal_json, now],
    )?;
    get_study_stats(storage, date)
}

/// Queries aggregate study statistics (`T-506`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query fails.
pub fn get_study_stats(storage: &Storage, today: &str) -> Result<StudyStats, AppServiceError> {
    let total_active_ms: i64 = storage.conn().query_row(
        "SELECT COALESCE(SUM(active_ms), 0) FROM study_log",
        [],
        |r| r.get(0),
    )?;
    let checkin_count: i64 = storage.conn().query_row(
        "SELECT COUNT(*) FROM checkin WHERE done_at IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    let checked_in_today: bool = storage.conn().query_row(
        "SELECT EXISTS(SELECT 1 FROM checkin WHERE date = ?1 AND done_at IS NOT NULL)",
        [today],
        |r| r.get(0),
    )?;
    Ok(StudyStats {
        total_active_ms,
        checkin_days: usize::try_from(checkin_count).unwrap_or(0),
        checked_in_today,
    })
}

/// LIB-071/072: saved text and current source status for the review list.
pub struct ReviewItem {
    /// Saved entry identifier.
    pub id: String,
    /// Referenced segment.
    pub segment_id: String,
    /// Original sentence, retained even when deleted.
    pub snapshot_text: String,
    /// Original learning activity.
    pub source: String,
    /// Last known media path.
    pub path: String,
    /// Local calendar date of collection.
    pub day: String,
    /// The referenced sentence was edited or deleted.
    pub changed: bool,
    pub(crate) hash: String,
    pub(crate) workspace: String,
}

/// Resolve one review request or list saved sentences in reverse time order.
///
/// # Errors
/// Propagates database read errors.
pub fn review_items(
    storage: &Storage,
    id: Option<&str>,
) -> Result<Vec<ReviewItem>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT h.id,h.segment_id,h.snapshot_text,h.source,m.path,
                date(h.created_at,'unixepoch','localtime'),s.text IS NOT h.snapshot_text,
                m.quick_hash,h.workspace_id
         FROM hard_sentence h
         JOIN workspace w ON w.id=h.workspace_id
         JOIN media_file m ON m.id=w.media_id
         LEFT JOIN segment s ON s.id=h.segment_id AND s.workspace_id=h.workspace_id
         WHERE ?1 IS NULL OR h.id=?1 ORDER BY h.created_at DESC,h.id DESC",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(ReviewItem {
            id: r.get(0)?,
            segment_id: r.get(1)?,
            snapshot_text: r.get(2)?,
            source: r.get(3)?,
            path: r.get(4)?,
            day: r.get(5)?,
            changed: r.get(6)?,
            hash: r.get(7)?,
            workspace: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}
