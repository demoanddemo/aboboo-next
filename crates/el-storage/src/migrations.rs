//! Embedded SQLite schema migration runner.

use rusqlite::Connection;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StorageError;

/// A single forward-only SQLite migration.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// Monotonically increasing 1-based version number.
    pub version: u32,
    /// Human-readable migration name.
    pub name: &'static str,
    /// Raw SQL script to execute.
    pub sql: &'static str,
}

/// All compiled migrations, in ascending version order.
pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "0001_initial",
    sql: include_str!("../migrations/0001_initial.sql"),
}];

/// Highest schema version supported by this binary.
pub const LATEST_VERSION: u32 = 1;

/// Applies any pending migrations inside a transaction.
///
/// Returns the number of newly applied migrations.
///
/// # Errors
///
/// Returns [`StorageError::UnsupportedSchemaVersion`] if the database is newer than
/// [`LATEST_VERSION`], or [`StorageError::Sqlite`] if any migration statement fails.
pub fn apply_migrations(conn: &mut Connection) -> Result<usize, StorageError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );",
    )?;

    let max_applied: Option<u32> =
        conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;

    if let Some(found) = max_applied {
        if found > LATEST_VERSION {
            return Err(StorageError::UnsupportedSchemaVersion {
                found,
                supported: LATEST_VERSION,
            });
        }
    }

    let mut applied_count = 0usize;
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));

    for migration in MIGRATIONS {
        let already_applied: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [migration.version],
            |row| row.get(0),
        )?;

        if already_applied {
            continue;
        }

        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![migration.version, migration.name, now_secs],
        )?;
        tx.commit()?;
        applied_count += 1;
    }

    Ok(applied_count)
}
