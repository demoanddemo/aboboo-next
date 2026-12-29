//! M3 persistence and domain operations: repeat plans (`T-302`), bookmarks (`T-303`), and playlist (`T-305`).

use el_model::Ms;
use el_repeat::{Pass, PassValue, PostPause, RepeatPlan};
use el_storage::Storage;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::AppServiceError;

/// A saved bookmark in slot `0..=9` (`PLY-060`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    /// Slot index `0..=9`.
    pub slot: u8,
    /// Start position (or point position when `to_ms` is `None`).
    pub from_ms: Ms,
    /// Optional region end position.
    pub to_ms: Option<Ms>,
}

/// Playlist entry kind (`LIB-001`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaylistKind {
    /// `.ecw` courseware package.
    Courseware,
    /// Audio/video media file.
    Media,
    /// Virtual folder grouping items.
    Folder,
}

impl PlaylistKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Courseware => "courseware",
            Self::Media => "media",
            Self::Folder => "folder",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "courseware" => Self::Courseware,
            "folder" => Self::Folder,
            _ => Self::Media,
        }
    }
}

/// Playlist item (`LIB-001`–`LIB-011`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    /// Unique ULID.
    pub id: String,
    /// Entry kind.
    pub kind: PlaylistKind,
    /// File path or folder name.
    pub path: String,
    /// Optional parent folder ID.
    pub parent_id: Option<String>,
    /// Lexicographic sort key.
    pub sort_key: String,
}

/// Toggles bookmark in `slot` (`0..=9`): inserts if empty, deletes if occupied (`PLY-060`).
/// Returns `Ok(Some(bookmark))` if created, or `Ok(None)` if removed.
///
/// # Errors
///
/// Returns [`AppServiceError`] if the SQLite query or write fails.
pub fn toggle_bookmark(
    storage: &Storage,
    workspace_id: &str,
    slot: u8,
    from_ms: Ms,
    to_ms: Option<Ms>,
) -> Result<Option<Bookmark>, AppServiceError> {
    let slot = slot.min(9);
    let exists: bool = storage.conn().query_row(
        "SELECT EXISTS(SELECT 1 FROM bookmark WHERE workspace_id = ?1 AND slot = ?2)",
        params![workspace_id, i64::from(slot)],
        |r| r.get(0),
    )?;

    if exists {
        storage.conn().execute(
            "DELETE FROM bookmark WHERE workspace_id = ?1 AND slot = ?2",
            params![workspace_id, i64::from(slot)],
        )?;
        Ok(None)
    } else {
        storage.conn().execute(
            "INSERT INTO bookmark (workspace_id, slot, from_ms, to_ms) VALUES (?1, ?2, ?3, ?4)",
            params![workspace_id, i64::from(slot), from_ms.0, to_ms.map(|m| m.0)],
        )?;
        Ok(Some(Bookmark {
            slot,
            from_ms,
            to_ms,
        }))
    }
}

/// Lists all bookmarks for `workspace_id` ordered by slot `0..=9`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if the SQLite query fails.
pub fn list_bookmarks(
    storage: &Storage,
    workspace_id: &str,
) -> Result<Vec<Bookmark>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT slot, from_ms, to_ms FROM bookmark WHERE workspace_id = ?1 ORDER BY slot ASC",
    )?;
    let rows = stmt.query_map([workspace_id], |r| {
        let slot: u8 = r.get(0)?;
        let from_ms: i64 = r.get(1)?;
        let to_ms: Option<i64> = r.get(2)?;
        Ok(Bookmark {
            slot,
            from_ms: Ms(from_ms),
            to_ms: to_ms.map(Ms),
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn valid_pass(pass: &Pass) -> bool {
    let rate = matches!(pass.rate, PassValue::Default)
        || matches!(pass.rate, PassValue::Fixed(v) if (0.3..=3.0).contains(&v));
    let volume = matches!(pass.volume, PassValue::Default)
        || matches!(pass.volume, PassValue::Fixed(v) if (0.0..=2.0).contains(&v));
    rate && volume
        && match pass.post_pause {
            PostPause::Fixed(Ms(ms)) => u32::try_from(ms).is_ok(),
            PostPause::SegmentRatio(k) => (0.1..=5.0).contains(&k),
            PostPause::Default | PostPause::Custom => true,
        }
}

/// Lists all built-in + custom repeat plans (`PLY-043`, `PLY-044`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if the SQLite query fails.
pub fn list_repeat_plans(storage: &Storage) -> Result<Vec<RepeatPlan>, AppServiceError> {
    let mut plans = RepeatPlan::builtins();

    let mut stmt = storage.conn().prepare(
        "SELECT id, name, passes_json FROM repeat_plan WHERE builtin = 0 ORDER BY name ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        let id: String = r.get(0)?;
        let name: String = r.get(1)?;
        let passes_json: String = r.get(2)?;
        Ok((id, name, passes_json))
    })?;

    for row in rows {
        let (id, name, passes_json) = row?;
        if let Ok(passes) = serde_json::from_str::<Vec<Pass>>(&passes_json) {
            if !passes.is_empty() && passes.iter().all(valid_pass) && !id.starts_with("builtin-") {
                plans.push(RepeatPlan {
                    id,
                    name,
                    builtin: false,
                    passes,
                });
            }
        }
    }
    Ok(plans)
}

/// Creates or updates a custom repeat plan (`PLY-044`). Built-in IDs are rejected.
///
/// # Errors
///
/// Returns [`AppServiceError`] if serialization or SQLite upsert fails.
pub fn save_custom_plan(
    storage: &Storage,
    plan: &RepeatPlan,
) -> Result<RepeatPlan, AppServiceError> {
    let name = plan.name.trim();
    if name.is_empty()
        || plan.builtin
        || plan.id.starts_with("builtin-")
        || plan.passes.is_empty()
        || !plan.passes.iter().all(valid_pass)
    {
        return Err(
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid custom plan").into(),
        );
    }
    let passes_json = serde_json::to_string(&plan.passes).map_err(std::io::Error::other)?;
    let id = if plan.id.is_empty() {
        let id = Ulid::new().to_string();
        storage.conn().execute("INSERT INTO repeat_plan (id, name, builtin, passes_json, loops) VALUES (?1, ?2, 0, ?3, 1)", params![id,name,passes_json])?;
        id
    } else {
        if storage.conn().execute(
            "UPDATE repeat_plan SET name=?2, passes_json=?3 WHERE id=?1 AND builtin=0",
            params![plan.id, name, passes_json],
        )? == 0
        {
            return Err(std::io::Error::other("unknown custom plan").into());
        }
        plan.id.clone()
    };
    Ok(RepeatPlan {
        id,
        name: name.to_owned(),
        builtin: false,
        passes: plan.passes.clone(),
    })
}

/// Deletes a custom repeat plan (`PLY-044`). Built-in plans cannot be deleted.
///
/// # Errors
///
/// Returns [`AppServiceError`] if the SQLite delete fails.
pub fn delete_custom_plan(storage: &Storage, plan_id: &str) -> Result<bool, AppServiceError> {
    if plan_id.starts_with("builtin-") {
        return Ok(false);
    }
    let affected = storage.conn().execute(
        "DELETE FROM repeat_plan WHERE id = ?1 AND builtin = 0",
        [plan_id],
    )?;
    Ok(affected > 0)
}

/// Adds a playlist item, deduplicating non-folder paths within the same parent (`LIB-001`–`LIB-003`).
///
/// # Errors
///
/// Returns [`AppServiceError`] if the SQLite query or insert fails.
pub fn add_playlist_item(
    storage: &Storage,
    kind: PlaylistKind,
    path: &str,
    parent_id: Option<&str>,
) -> Result<PlaylistItem, AppServiceError> {
    if kind != PlaylistKind::Folder {
        let existing: Option<String> = storage
            .conn()
            .query_row(
                "SELECT id FROM playlist_item WHERE path = ?1 AND COALESCE(parent_id, '') = COALESCE(?2, '') LIMIT 1",
                params![path, parent_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            let sort_key: String = storage.conn().query_row(
                "SELECT sort_key FROM playlist_item WHERE id = ?1",
                [&id],
                |r| r.get(0),
            )?;
            return Ok(PlaylistItem {
                id,
                kind,
                path: path.to_string(),
                parent_id: parent_id.map(str::to_string),
                sort_key,
            });
        }
    }

    let id = Ulid::new().to_string();
    let sort_key = id.clone();
    storage.conn().execute(
        "INSERT INTO playlist_item (id, kind, path, parent_id, sort_key) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, kind.as_str(), path, parent_id, sort_key],
    )?;

    Ok(PlaylistItem {
        id,
        kind,
        path: path.to_string(),
        parent_id: parent_id.map(str::to_string),
        sort_key,
    })
}

/// Lists all playlist items ordered by `sort_key`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if the SQLite query fails.
pub fn list_playlist_items(storage: &Storage) -> Result<Vec<PlaylistItem>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT id, kind, path, parent_id, sort_key FROM playlist_item ORDER BY sort_key ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        let id: String = r.get(0)?;
        let kind_str: String = r.get(1)?;
        let path: String = r.get(2)?;
        let parent_id: Option<String> = r.get(3)?;
        let sort_key: String = r.get(4)?;
        Ok(PlaylistItem {
            id,
            kind: PlaylistKind::parse(&kind_str),
            path,
            parent_id,
            sort_key,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Exports non-folder playlist entries to `#EXTM3U` format (`LIB-010`).
pub fn export_m3u8(items: &[PlaylistItem]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for item in items {
        if item.kind != PlaylistKind::Folder {
            out.push_str(&item.path);
            out.push('\n');
        }
    }
    out
}
