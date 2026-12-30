//! Read-only/builder interface for `dict.db` (`DATA-MODEL §5`, `DCT-017`).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Errors returned by dictionary queries and builds.
#[derive(Debug, Error)]
pub enum DictError {
    /// Underlying SQLite error.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// Dictionary entry row (`DATA-MODEL §5`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictEntry {
    /// Row ID.
    pub id: i64,
    /// Headword.
    pub word: String,
    /// IPA transcription.
    pub phonetic_ipa: String,
    /// English definition.
    pub definition_en: String,
    /// Chinese translation.
    pub translation_zh: String,
    /// Part of speech.
    pub pos: String,
    /// Frequency rank (1 = most frequent, `None` if unranked).
    pub frq_rank: Option<u32>,
    /// BNC rank.
    pub bnc_rank: Option<u32>,
    /// Collins star rating (`0..=5`).
    pub collins: Option<u8>,
    /// Oxford 3000/5000 flag.
    pub oxford: bool,
}

/// Handle to `dict.db`.
pub struct DictDb {
    conn: Connection,
}

impl DictDb {
    /// Opens an existing `dict.db` file.
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if opening fails.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DictError> {
        let conn = Connection::open(path)?;
        Ok(Self { conn })
    }

    /// Creates an in-memory `dict.db` with the full `DATA-MODEL §5` schema for testing.
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if schema creation fails.
    pub fn open_in_memory() -> Result<Self, DictError> {
        let conn = Connection::open_in_memory()?;
        init_schema(&conn)?;
        Ok(Self { conn })
    }

    /// Inserts a dictionary entry (used by `el-tools dict build` and tests).
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if insertion fails.
    pub fn insert_entry(&self, entry: &DictEntry) -> Result<i64, DictError> {
        self.conn.execute(
            "INSERT INTO entry (word, phonetic_ipa, definition_en, translation_zh, pos, tags, frq_rank, bnc_rank, collins, oxford)
             VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, ?7, ?8, ?9)",
            params![
                entry.word,
                entry.phonetic_ipa,
                entry.definition_en,
                entry.translation_zh,
                entry.pos,
                entry.frq_rank.map(i64::from),
                entry.bnc_rank.map(i64::from),
                entry.collins.map(i64::from),
                i64::from(entry.oxford),
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "INSERT INTO entry_fts (rowid, word, definition_en, translation_zh) VALUES (?1, ?2, ?3, ?4)",
            params![id, entry.word, entry.definition_en, entry.translation_zh],
        )?;
        Ok(id)
    }

    /// Inserts a word inflection -> lemma mapping.
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if insertion fails.
    pub fn insert_inflection(&self, word: &str, lemma: &str, kind: &str) -> Result<(), DictError> {
        self.conn.execute(
            "INSERT INTO inflection (word, lemma, kind) VALUES (?1, ?2, ?3)",
            params![word, lemma, kind],
        )?;
        Ok(())
    }

    /// Resolves `word` to its lemma if an inflection exists, otherwise returns `word` lowercased.
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if the query fails.
    pub fn lemmatize(&self, word: &str) -> Result<String, DictError> {
        let lower = word.to_ascii_lowercase();
        let lemma: Option<String> = self
            .conn
            .query_row(
                "SELECT lemma FROM inflection WHERE lower(word) = ?1 LIMIT 1",
                [&lower],
                |r| r.get(0),
            )
            .optional()?;
        Ok(lemma.unwrap_or(lower))
    }

    /// Looks up an exact word (or its lemma) in `entry`.
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if the query fails.
    pub fn lookup(&self, word: &str) -> Result<Option<DictEntry>, DictError> {
        if let Some(hit) = self.query_exact(word)? {
            return Ok(Some(hit));
        }
        let lemma = self.lemmatize(word)?;
        if lemma != word.to_ascii_lowercase() {
            return self.query_exact(&lemma);
        }
        Ok(None)
    }

    fn query_exact(&self, word: &str) -> Result<Option<DictEntry>, DictError> {
        self.conn
            .query_row(
                "SELECT id, word, phonetic_ipa, definition_en, translation_zh, pos, frq_rank, bnc_rank, collins, oxford
                 FROM entry WHERE lower(word) = lower(?1) LIMIT 1",
                [word],
                |r| {
                    let frq: Option<i64> = r.get(6)?;
                    let bnc: Option<i64> = r.get(7)?;
                    let col: Option<i64> = r.get(8)?;
                    let ox: i64 = r.get(9)?;
                    Ok(DictEntry {
                        id: r.get(0)?,
                        word: r.get(1)?,
                        phonetic_ipa: r.get(2)?,
                        definition_en: r.get(3)?,
                        translation_zh: r.get(4)?,
                        pos: r.get(5)?,
                        frq_rank: frq.and_then(|v| u32::try_from(v).ok()),
                        bnc_rank: bnc.and_then(|v| u32::try_from(v).ok()),
                        collins: col.and_then(|v| u8::try_from(v).ok()),
                        oxford: ox != 0,
                    })
                },
            )
            .optional()
            .map_err(DictError::from)
    }

    /// Prefix search via `entry_fts` (`ARCH §6`: `< 30ms`).
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if the query fails.
    pub fn search_prefix(&self, prefix: &str, limit: usize) -> Result<Vec<DictEntry>, DictError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, word, phonetic_ipa, definition_en, translation_zh, pos, frq_rank, bnc_rank, collins, oxford
             FROM entry WHERE word LIKE ?1 ORDER BY COALESCE(frq_rank, 999999) ASC LIMIT ?2",
        )?;
        let pattern = format!("{prefix}%");
        let rows = stmt.query_map(params![pattern, i64::try_from(limit).unwrap_or(50)], |r| {
            let frq: Option<i64> = r.get(6)?;
            let bnc: Option<i64> = r.get(7)?;
            let col: Option<i64> = r.get(8)?;
            let ox: i64 = r.get(9)?;
            Ok(DictEntry {
                id: r.get(0)?,
                word: r.get(1)?,
                phonetic_ipa: r.get(2)?,
                definition_en: r.get(3)?,
                translation_zh: r.get(4)?,
                pos: r.get(5)?,
                frq_rank: frq.and_then(|v| u32::try_from(v).ok()),
                bnc_rank: bnc.and_then(|v| u32::try_from(v).ok()),
                collins: col.and_then(|v| u8::try_from(v).ok()),
                oxford: ox != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Substring search across headwords and Chinese translations (`T-501`).
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if the query fails.
    pub fn search_contains(&self, query: &str, limit: usize) -> Result<Vec<DictEntry>, DictError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, word, phonetic_ipa, definition_en, translation_zh, pos, frq_rank, bnc_rank, collins, oxford
             FROM entry WHERE word LIKE ?1 OR translation_zh LIKE ?1
             ORDER BY COALESCE(frq_rank, 999999) ASC LIMIT ?2",
        )?;
        let pattern = format!("%{query}%");
        let rows = stmt.query_map(params![pattern, i64::try_from(limit).unwrap_or(50)], |r| {
            let frq: Option<i64> = r.get(6)?;
            let bnc: Option<i64> = r.get(7)?;
            let col: Option<i64> = r.get(8)?;
            let ox: i64 = r.get(9)?;
            Ok(DictEntry {
                id: r.get(0)?,
                word: r.get(1)?,
                phonetic_ipa: r.get(2)?,
                definition_en: r.get(3)?,
                translation_zh: r.get(4)?,
                pos: r.get(5)?,
                frq_rank: frq.and_then(|v| u32::try_from(v).ok()),
                bnc_rank: bnc.and_then(|v| u32::try_from(v).ok()),
                collins: col.and_then(|v| u8::try_from(v).ok()),
                oxford: ox != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Phonetic / sound-alike lookup (`T-503`, `DIC §4`).
    ///
    /// Matches either IPA subsequence (`phonetic_ipa`) or English consonant-class skeleton
    /// so learners can look up words by how they sound (e.g. `"nolij"` -> `"knowledge"`).
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if the query fails.
    pub fn search_phonetic(&self, query: &str, limit: usize) -> Result<Vec<DictEntry>, DictError> {
        let q_ipa = normalize_ipa_subseq(query);
        let q_skel = phonetic_skeleton(query);
        if q_ipa.is_empty() && q_skel.is_empty() {
            return Ok(Vec::new());
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, word, phonetic_ipa, definition_en, translation_zh, pos, frq_rank, bnc_rank, collins, oxford
             FROM entry ORDER BY COALESCE(frq_rank, 999999) ASC LIMIT 4000",
        )?;
        let rows = stmt.query_map([], |r| {
            let frq: Option<i64> = r.get(6)?;
            let bnc: Option<i64> = r.get(7)?;
            let col: Option<i64> = r.get(8)?;
            let ox: i64 = r.get(9)?;
            Ok(DictEntry {
                id: r.get(0)?,
                word: r.get(1)?,
                phonetic_ipa: r.get(2)?,
                definition_en: r.get(3)?,
                translation_zh: r.get(4)?,
                pos: r.get(5)?,
                frq_rank: frq.and_then(|v| u32::try_from(v).ok()),
                bnc_rank: bnc.and_then(|v| u32::try_from(v).ok()),
                collins: col.and_then(|v| u8::try_from(v).ok()),
                oxford: ox != 0,
            })
        })?;

        let mut scored: Vec<(u8, u32, DictEntry)> = Vec::new();
        for row in rows {
            let entry = row?;
            let ipa_norm = normalize_ipa_subseq(&entry.phonetic_ipa);
            let word_skel = phonetic_skeleton(&entry.word);
            let ipa_skel = phonetic_skeleton(&entry.phonetic_ipa);

            let rank = if !q_ipa.is_empty() && ipa_norm.contains(&q_ipa) {
                0_u8
            } else if !q_skel.is_empty() && (ipa_skel == q_skel || word_skel == q_skel) {
                1_u8
            } else if !q_ipa.is_empty() && is_subsequence(&q_ipa, &ipa_norm) {
                2_u8
            } else if q_skel.len() >= 2
                && (is_subsequence(&q_skel, &ipa_skel) || is_subsequence(&q_skel, &word_skel))
            {
                3_u8
            } else {
                continue;
            };
            scored.push((rank, entry.frq_rank.unwrap_or(999_999), entry));
        }

        scored.sort_by_key(|(rank, frq, _)| (*rank, *frq));
        Ok(scored.into_iter().take(limit).map(|(_, _, e)| e).collect())
    }

    /// Returns whether `word` should be blanked in Word Dictation for `difficulty` (`0..=5`, `DCT-017`).
    ///
    /// # Errors
    ///
    /// Returns [`DictError::Sqlite`] if the dictionary lookup fails.
    pub fn should_dictate_word(&self, word: &str, difficulty: u8) -> Result<bool, DictError> {
        if difficulty == 0 {
            return Ok(true);
        }
        let entry = self.lookup(word)?;
        let Some(entry) = entry else {
            return Ok(false);
        };
        if difficulty >= 5 {
            return Ok(true);
        }
        let max_rank = match difficulty {
            1 => 3_000,
            2 => 5_000,
            3 => 10_000,
            _ => 30_000,
        };
        Ok(entry.frq_rank.is_some_and(|r| r <= max_rank))
    }
}

fn normalize_ipa_subseq(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !matches!(
                c,
                '/' | '[' | ']' | 'ˈ' | 'ˌ' | 'ː' | ':' | ' ' | '-' | '\'' | '.'
            )
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn phonetic_skeleton(raw: &str) -> String {
    let lower = raw
        .to_ascii_lowercase()
        .replace("ph", "f")
        .replace("kn", "n")
        .replace("wr", "r")
        .replace("gh", "")
        .replace("ck", "k")
        .replace("ch", "s")
        .replace("sh", "s")
        .replace("th", "t")
        .replace("dg", "j");
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for ch in lower.chars() {
        let mapped = match ch {
            'p' | 'b' => 'p',
            'f' | 'v' => 'f',
            't' | 'd' | 'θ' | 'ð' => 't',
            'k' | 'g' | 'c' | 'q' | 'x' => 'k',
            's' | 'z' | 'ʃ' | 'ʒ' => 's',
            'j' => 'j',
            'm' | 'n' | 'ŋ' => 'n',
            'l' | 'r' | 'ɹ' => 'l',
            'w' => 'w',
            _ => continue,
        };
        if prev != Some(mapped) {
            out.push(mapped);
            prev = Some(mapped);
        }
    }
    out
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut h = haystack.chars();
    for nc in needle.chars() {
        if !h.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

/// Initializes the `dict.db` schema (`DATA-MODEL §5`).
///
/// # Errors
///
/// Returns [`DictError::Sqlite`] if DDL execution fails.
pub fn init_schema(conn: &Connection) -> Result<(), DictError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS entry (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            word TEXT NOT NULL,
            phonetic_ipa TEXT NOT NULL DEFAULT '',
            definition_en TEXT NOT NULL DEFAULT '',
            translation_zh TEXT NOT NULL DEFAULT '',
            pos TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '',
            frq_rank INTEGER,
            bnc_rank INTEGER,
            collins INTEGER,
            oxford INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_entry_word ON entry(word);
        CREATE TABLE IF NOT EXISTS inflection (
            word TEXT NOT NULL,
            lemma TEXT NOT NULL,
            kind TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_inflection_word ON inflection(word);
        CREATE TABLE IF NOT EXISTS pron (
            word TEXT NOT NULL,
            arpabet TEXT NOT NULL,
            phone_classes TEXT NOT NULL DEFAULT ''
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS entry_fts USING fts5(word, definition_en, translation_zh);",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_dct_005_and_006_difficulty_filtering_with_lemmatization() -> Result<(), DictError> {
        let db = DictDb::open_in_memory()?;
        db.insert_entry(&DictEntry {
            id: 0,
            word: "sit".to_string(),
            phonetic_ipa: "/sɪt/".to_string(),
            definition_en: "be seated".to_string(),
            translation_zh: "坐".to_string(),
            pos: "v.".to_string(),
            frq_rank: Some(5200),
            bnc_rank: None,
            collins: Some(4),
            oxford: true,
        })?;
        db.insert_inflection("sat", "sit", "past")?;

        // AT-DCT-005: difficulty 1 (<= 3000), `sat` -> lemma `sit` (rank 5200) -> auto-filled (false).
        assert!(!db.should_dictate_word("sat", 1)?);
        // At difficulty 2 (<= 5000) still false, at difficulty 3 (<= 10000) true.
        assert!(db.should_dictate_word("sat", 3)?);

        // AT-DCT-006: difficulty 5, unknown proper noun `Zhangjiajie` -> auto-filled (false).
        assert!(!db.should_dictate_word("Zhangjiajie", 5)?);
        assert!(db.should_dictate_word("sat", 5)?);
        Ok(())
    }

    #[test]
    fn t_503_phonetic_search_matches_sound_alike_and_ipa() -> Result<(), DictError> {
        let db = DictDb::open_in_memory()?;
        db.insert_entry(&DictEntry {
            id: 0,
            word: "knowledge".to_string(),
            phonetic_ipa: "/ˈnɒlɪdʒ/".to_string(),
            definition_en: "information and skills".to_string(),
            translation_zh: "知识".to_string(),
            pos: "n.".to_string(),
            frq_rank: Some(800),
            bnc_rank: None,
            collins: Some(5),
            oxford: true,
        })?;
        db.insert_entry(&DictEntry {
            id: 0,
            word: "apple".to_string(),
            phonetic_ipa: "/ˈæpəl/".to_string(),
            definition_en: "fruit".to_string(),
            translation_zh: "苹果".to_string(),
            pos: "n.".to_string(),
            frq_rank: Some(900),
            bnc_rank: None,
            collins: Some(4),
            oxford: true,
        })?;

        let by_sound = db.search_phonetic("nolij", 10)?;
        assert_eq!(by_sound.first().map(|e| e.word.as_str()), Some("knowledge"));

        let by_ipa = db.search_phonetic("nɒl", 10)?;
        assert_eq!(by_ipa.first().map(|e| e.word.as_str()), Some("knowledge"));
        Ok(())
    }
}
