//! Error types for `el-engine`.

use std::path::PathBuf;
use thiserror::Error;

/// Errors returned by audio decoding, caching, and playback engine operations.
#[derive(Debug, Error)]
pub enum EngineError {
    /// Filesystem I/O error.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Audio output initialization failed (PLY-007).
    #[error("audio output ({stage}): {reason}")]
    AudioOutput {
        /// Device setup step that failed.
        stage: &'static str,
        /// Platform diagnostic.
        reason: String,
    },

    /// Invalid or corrupted PCM cache header.
    #[error("invalid pcm cache file `{path}`: {reason}")]
    InvalidPcmCache {
        /// Path to the cache file.
        path: PathBuf,
        /// Failure detail.
        reason: String,
    },

    /// Both `symphonia` and the `FFmpeg` sidecar failed to decode the media (`PLY-001`).
    #[error(
        "failed to decode {format} media `{path}`: symphonia={symphonia_err}; ffmpeg={ffmpeg_err}"
    )]
    DecodeFailed {
        /// Media file path.
        path: PathBuf,
        /// Detected file extension / format name.
        format: String,
        /// Primary `symphonia` error message.
        symphonia_err: String,
        /// Fallback `FFmpeg` sidecar error message.
        ffmpeg_err: String,
    },
}
