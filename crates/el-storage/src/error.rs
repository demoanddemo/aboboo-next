//! Error types for `el-storage`.

use thiserror::Error;

/// Errors returned by storage operations.
#[derive(Debug, Error)]
pub enum StorageError {
    /// Underlying SQLite error.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// JSON serialization or deserialization error.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// I/O error (creating directories, reading files).
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// System data directory could not be resolved.
    #[error("could not resolve default application data directory")]
    NoDataDir,

    /// Database schema version is newer than this binary supports.
    #[error("database schema version {found} is newer than supported version {supported}")]
    UnsupportedSchemaVersion {
        /// Version recorded in `schema_migrations`.
        found: u32,
        /// Maximum version known to this build.
        supported: u32,
    },
}
