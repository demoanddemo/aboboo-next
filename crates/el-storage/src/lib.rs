//! SQLite persistence, migrations, and settings for `EchoLoop`.

pub mod db;
pub mod error;
pub mod migrations;
pub mod settings;

pub use db::{default_data_dir, Storage};
pub use error::StorageError;
pub use migrations::{apply_migrations, Migration, LATEST_VERSION, MIGRATIONS};
pub use settings::{
    AppSettings, GeneralSettings, PlaybackSettings, StorageSettings, SubtitleSettings,
    APP_SETTINGS_KEY,
};

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn opens_in_memory_and_applies_initial_migration() -> Result<(), StorageError> {
        let storage = Storage::open_in_memory()?;
        assert_eq!(storage.schema_version()?, LATEST_VERSION);

        let expected_tables = [
            "media_file",
            "workspace",
            "segment",
            "word_timing",
            "segment_edit_log",
            "repeat_plan",
            "bookmark",
            "playback_state",
            "dictation_session",
            "dictation_item",
            "recording",
            "speaking_score",
            "hard_sentence",
            "vocab_entry",
            "study_log",
            "checkin",
            "playlist_item",
            "setting",
            "schema_migrations",
        ];

        for table in expected_tables {
            let exists: bool = storage.conn().query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                [table],
                |row| row.get(0),
            )?;
            assert!(exists, "expected table `{table}` to exist");
        }
        Ok(())
    }

    #[test]
    fn migration_is_idempotent_and_rejects_future_schema() -> Result<(), StorageError> {
        let dir = tempdir()?;
        let db_path = dir.path().join("nested").join("user.db");

        {
            let storage = Storage::open(&db_path)?;
            assert_eq!(storage.schema_version()?, LATEST_VERSION);
        }

        {
            let mut storage = Storage::open(&db_path)?;
            let applied = apply_migrations(storage.conn_mut())?;
            assert_eq!(applied, 0);

            storage.conn().execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![LATEST_VERSION + 1, "future", 0_i64],
            )?;
        }

        assert!(matches!(
            Storage::open(&db_path),
            Err(StorageError::UnsupportedSchemaVersion { .. })
        ));
        Ok(())
    }

    #[test]
    fn settings_roundtrip_and_partial_defaults() -> Result<(), StorageError> {
        let storage = Storage::open_in_memory()?;
        let defaults = storage.get_settings()?;
        assert_eq!(defaults, AppSettings::default());

        // Partial JSON missing most fields should populate defaults automatically.
        storage.conn().execute(
            "INSERT INTO setting (key, value_json) VALUES (?1, ?2)",
            rusqlite::params![APP_SETTINGS_KEY, r#"{"general":{"locale":"en"}}"#],
        )?;

        let loaded = storage.get_settings()?;
        assert_eq!(loaded.general.locale, "en");
        assert_eq!(loaded.general.theme, "system");
        assert!(loaded.general.auto_resume);
        assert_eq!(loaded.general.daily_goal_ms, 1_800_000);
        assert_eq!(loaded.playback.edge_fade_ms, 8);
        assert!(loaded.playback.boundary_audition);
        assert_eq!(loaded.subtitle.font_size_px, 18);

        let mut updated = loaded;
        updated.storage.pcm_cache_limit_mb = 4096;
        storage.set_settings(&updated)?;
        assert_eq!(storage.get_settings()?, updated);
        Ok(())
    }

    #[test]
    fn foreign_keys_are_enforced() -> Result<(), StorageError> {
        let storage = Storage::open_in_memory()?;
        let res = storage.conn().execute(
            "INSERT INTO workspace (id, media_id, title, language, updated_at)
             VALUES ('ws1', 'missing-media', 'Title', 'en', 100)",
            [],
        );
        assert!(res.is_err());
        Ok(())
    }
}
