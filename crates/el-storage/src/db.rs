//! SQLite storage handle and settings persistence.

use directories::BaseDirs;
use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::StorageError;
use crate::migrations::{apply_migrations, LATEST_VERSION};
use crate::settings::{AppSettings, APP_SETTINGS_KEY};

/// Returns the platform default `EchoLoop` data directory (`DATA-MODEL §4`).
///
/// - Windows: `%APPDATA%/EchoLoop`
/// - macOS: `~/Library/Application Support/EchoLoop`
/// - Linux: `$XDG_DATA_HOME/echoloop` (or `~/.local/share/echoloop`)
///
/// # Errors
///
/// Returns [`StorageError::NoDataDir`] if the OS user data directory cannot be resolved.
pub fn default_data_dir() -> Result<PathBuf, StorageError> {
    let base = BaseDirs::new().ok_or(StorageError::NoDataDir)?;
    #[cfg(target_os = "linux")]
    let folder = "echoloop";
    #[cfg(not(target_os = "linux"))]
    let folder = "EchoLoop";
    Ok(base.data_dir().join(folder))
}

/// Persistent SQLite storage handle for `user.db`.
#[derive(Debug)]
pub struct Storage {
    conn: Connection,
}

impl Storage {
    /// Opens (or creates) a SQLite database at `path`, enables foreign keys/WAL,
    /// and runs any pending schema migrations.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if directory creation, SQLite open/pragma, or migration fails.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let mut conn = Connection::open(path)?;
        configure_connection(&conn)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        apply_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    /// Opens an in-memory SQLite database and runs all schema migrations.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if SQLite initialization or migration fails.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&conn)?;
        apply_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    /// Returns a shared reference to the underlying SQLite connection.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Returns a mutable reference to the underlying SQLite connection.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Returns the highest schema version applied in `schema_migrations`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Sqlite`] if the query fails.
    pub fn schema_version(&self) -> Result<u32, StorageError> {
        let version: Option<u32> =
            self.conn
                .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                    row.get(0)
                })?;
        Ok(version.unwrap_or(0))
    }

    /// Reads a JSON-encoded setting by key, returning `T::default()` if absent.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if the database query or JSON deserialization fails.
    pub fn get_setting<T: DeserializeOwned + Default>(&self, key: &str) -> Result<T, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM setting WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;

        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(T::default()),
        }
    }

    /// Upserts a JSON-encoded setting by key.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if JSON serialization or the SQLite upsert fails.
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<(), StorageError> {
        let json = serde_json::to_string(value)?;
        self.conn.execute(
            "INSERT INTO setting (key, value_json) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            rusqlite::params![key, json],
        )?;
        Ok(())
    }

    /// Reads the root [`AppSettings`], filling any missing fields with defaults.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if reading or deserializing the settings fails.
    pub fn get_settings(&self) -> Result<AppSettings, StorageError> {
        self.get_setting(APP_SETTINGS_KEY)
    }

    /// Saves the root [`AppSettings`].
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if serializing or persisting the settings fails.
    pub fn set_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        self.set_setting(APP_SETTINGS_KEY, settings)
    }

    /// Returns the latest compiled schema version.
    pub const fn latest_schema_version() -> u32 {
        LATEST_VERSION
    }
}

fn configure_connection(conn: &Connection) -> Result<(), StorageError> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    Ok(())
}
