//! Courseware package (`.ecw`) reader/writer, validation, and migrations (`DATA-MODEL §3`).

use el_model::{ModelError, Ms, Segment, SegmentList};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Current `.ecw` package format version (`DATA-MODEL §3`).
pub const CURRENT_FORMAT_VERSION: u32 = 1;
/// Maximum allowed archive entries (`DATA-MODEL §3`: zip-bomb protection).
pub const MAX_ARCHIVE_ENTRIES: usize = 10_000;
/// Maximum allowed single-file uncompressed size (2 GiB, `DATA-MODEL §3`).
pub const MAX_ENTRY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Errors returned by `.ecw` reading, writing, and validation.
#[derive(Debug, Error)]
pub enum CoursewareError {
    /// Filesystem I/O error.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// ZIP archive error.
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// JSON serialization or deserialization error.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Domain segment validation error.
    #[error("invalid segments: {0}")]
    Model(#[from] ModelError),
    /// Path traversal attempt inside archive (`DATA-MODEL §3`).
    #[error("unsafe archive entry path rejected: `{0}`")]
    UnsafePath(String),
    /// Zip-bomb limit exceeded (`DATA-MODEL §3`).
    #[error("archive exceeds safety limits: {0}")]
    ArchiveLimitExceeded(String),
    /// Missing required entry (`manifest.json` or `segments.json`).
    #[error("missing required courseware entry: `{0}`")]
    MissingEntry(String),
}

/// Media descriptor inside `manifest.json` (`DATA-MODEL §3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursewareMedia {
    /// `"embedded"` or `"linked"`.
    pub mode: String,
    /// Relative path inside `.ecw` (e.g. `"media/lesson.mp3"`).
    pub path: String,
    /// Original file name.
    pub file_name: String,
    /// SHA-256 hex digest of media bytes.
    pub sha256: String,
    /// Media duration in milliseconds.
    pub duration_ms: i64,
    /// `"audio"` or `"video"`.
    pub kind: String,
    /// Unknown forward-compatible fields (`DATA-MODEL §3`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Courseware manifest (`manifest.json`, `DATA-MODEL §3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursewareManifest {
    /// Schema format version.
    pub format_version: u32,
    /// Courseware ULID.
    pub id: String,
    /// Courseware title.
    pub title: String,
    /// Target language code.
    pub language: String,
    /// Media metadata.
    pub media: CoursewareMedia,
    /// Unknown forward-compatible fields preserved on save (`DATA-MODEL §3`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SegmentsFile {
    segments: Vec<Segment>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Opened `.ecw` package with validation flags.
#[derive(Debug, Clone)]
pub struct LoadedCourseware {
    /// Parsed (and migrated if older) manifest.
    pub manifest: CoursewareManifest,
    /// Validated [`SegmentList`].
    pub segments: SegmentList,
    /// `true` when `manifest.format_version > CURRENT_FORMAT_VERSION` (`DATA-MODEL §3`).
    pub read_only_newer_version: bool,
    /// `true` if embedded media SHA-256 did not match `manifest.media.sha256` (`DATA-MODEL §3`).
    pub media_sha256_mismatch: bool,
    /// Raw embedded media bytes if present in the archive.
    pub embedded_media: Option<Vec<u8>>,
}

/// Validates an archive entry path against path traversal (`DATA-MODEL §3`).
fn validate_entry_path(name: &str) -> Result<(), CoursewareError> {
    if name.starts_with('/') || name.starts_with('\\') || name.contains(':') {
        return Err(CoursewareError::UnsafePath(name.to_string()));
    }
    for comp in name.split(['/', '\\']) {
        if comp == ".." {
            return Err(CoursewareError::UnsafePath(name.to_string()));
        }
    }
    Ok(())
}

/// Computes lowercase SHA-256 hex digest.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// Writes an `.ecw` archive to `dest_path` (`DATA-MODEL §3`).
///
/// # Errors
///
/// Returns [`CoursewareError`] if creating or writing the ZIP archive fails.
pub fn write_ecw(
    dest_path: &Path,
    manifest: &CoursewareManifest,
    segments: &SegmentList,
    embedded_media: Option<&[u8]>,
) -> Result<(), CoursewareError> {
    let file = File::create(dest_path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest_json = serde_json::to_vec_pretty(manifest)?;
    zip.start_file("manifest.json", opts)?;
    zip.write_all(&manifest_json)?;

    let seg_file = SegmentsFile {
        segments: segments.as_slice().to_vec(),
        extra: Map::new(),
    };
    let seg_json = serde_json::to_vec_pretty(&seg_file)?;
    zip.start_file("segments.json", opts)?;
    zip.write_all(&seg_json)?;

    if let Some(media_bytes) = embedded_media {
        validate_entry_path(&manifest.media.path)?;
        zip.start_file(&manifest.media.path, opts)?;
        zip.write_all(media_bytes)?;
    }

    zip.finish()?;
    Ok(())
}

/// Opens and validates an `.ecw` archive (`DATA-MODEL §3`).
///
/// # Errors
///
/// Returns [`CoursewareError`] if the archive is malformed, unsafe, or fails segment validation.
pub fn read_ecw(path: &Path) -> Result<LoadedCourseware, CoursewareError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;

    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(CoursewareError::ArchiveLimitExceeded(format!(
            "entry count {} exceeds {}",
            archive.len(),
            MAX_ARCHIVE_ENTRIES
        )));
    }

    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        validate_entry_path(entry.name())?;
        if entry.size() > MAX_ENTRY_BYTES {
            return Err(CoursewareError::ArchiveLimitExceeded(format!(
                "entry `{}` size {} exceeds 2 GiB",
                entry.name(),
                entry.size()
            )));
        }
    }

    let manifest_bytes = read_entry_capped(&mut archive, "manifest.json")?
        .ok_or_else(|| CoursewareError::MissingEntry("manifest.json".to_string()))?;
    let mut manifest: CoursewareManifest = serde_json::from_slice(&manifest_bytes)?;
    let read_only_newer_version = manifest.format_version > CURRENT_FORMAT_VERSION;
    if manifest.format_version < CURRENT_FORMAT_VERSION {
        manifest.format_version = CURRENT_FORMAT_VERSION;
    }

    let seg_bytes = read_entry_capped(&mut archive, "segments.json")?
        .ok_or_else(|| CoursewareError::MissingEntry("segments.json".to_string()))?;
    let seg_file: SegmentsFile = serde_json::from_slice(&seg_bytes)?;
    let segments = SegmentList::new(seg_file.segments, Ms(manifest.media.duration_ms))?;

    let embedded_media = read_entry_capped(&mut archive, &manifest.media.path)?;
    let media_sha256_mismatch = embedded_media
        .as_ref()
        .is_some_and(|bytes| sha256_hex(bytes) != manifest.media.sha256);

    Ok(LoadedCourseware {
        manifest,
        segments,
        read_only_newer_version,
        media_sha256_mismatch,
        embedded_media,
    })
}

fn read_entry_capped(
    archive: &mut ZipArchive<File>,
    name: &str,
) -> Result<Option<Vec<u8>>, CoursewareError> {
    let Ok(entry) = archive.by_name(name) else {
        return Ok(None);
    };
    let mut buf = Vec::new();
    let mut limited = entry.take(MAX_ENTRY_BYTES + 1);
    limited.read_to_end(&mut buf)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > MAX_ENTRY_BYTES {
        return Err(CoursewareError::ArchiveLimitExceeded(format!(
            "entry `{name}` decompressed beyond 2 GiB"
        )));
    }
    Ok(Some(buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use el_model::{SegmentId, TimingSource};
    use tempfile::tempdir;

    #[test]
    fn ecw_roundtrip_preserves_unknown_fields_and_verifies_sha256(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let ecw_path = dir.path().join("lesson.ecw");
        let media = b"fake mp3 bytes".to_vec();

        let mut extra = Map::new();
        extra.insert(
            "customTag".to_string(),
            Value::String("keep-me".to_string()),
        );

        let manifest = CoursewareManifest {
            format_version: CURRENT_FORMAT_VERSION,
            id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".to_string(),
            title: "Lesson 1".to_string(),
            language: "en".to_string(),
            media: CoursewareMedia {
                mode: "embedded".to_string(),
                path: "media/lesson.mp3".to_string(),
                file_name: "lesson.mp3".to_string(),
                sha256: sha256_hex(&media),
                duration_ms: 2000,
                kind: "audio".to_string(),
                extra: Map::new(),
            },
            extra,
        };

        let segs = SegmentList::new(
            vec![Segment {
                id: SegmentId::from_u128(1),
                origin: Vec::new(),
                start: Ms(0),
                end: Ms(2000),
                text: "Hello".to_string(),
                translation: String::new(),
                note: String::new(),
                speaker: None,
                selected: true,
                check_text: None,
                needs_text: false,
                words: vec![el_model::WordTiming {
                    token_index: 0,
                    start: Ms(0),
                    end: Ms(500),
                    source: TimingSource::EnhancedLrc,
                }],
            }],
            Ms(2000),
        )?;

        write_ecw(&ecw_path, &manifest, &segs, Some(&media))?;
        let loaded = read_ecw(&ecw_path)?;
        assert!(!loaded.read_only_newer_version);
        assert!(!loaded.media_sha256_mismatch);
        assert_eq!(loaded.segments, segs);
        assert_eq!(
            loaded.manifest.extra.get("customTag"),
            Some(&Value::String("keep-me".to_string()))
        );
        Ok(())
    }

    #[test]
    fn rejects_path_traversal_entries() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let bad_zip = dir.path().join("evil.ecw");
        {
            let file = File::create(&bad_zip)?;
            let mut zip = ZipWriter::new(file);
            zip.start_file("../evil.txt", SimpleFileOptions::default())?;
            zip.write_all(b"pwned")?;
            zip.finish()?;
        }
        let err = read_ecw(&bad_zip);
        assert!(matches!(err, Err(CoursewareError::UnsafePath(_))));
        Ok(())
    }
}
