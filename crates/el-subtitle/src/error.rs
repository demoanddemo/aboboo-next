//! Error types for `el-subtitle`.

use thiserror::Error;

/// Errors returned by subtitle decoding and parsing.
#[derive(Debug, Error)]
pub enum SubtitleError {
    /// Requested encoding label is not recognized by `encoding_rs`.
    #[error("unsupported encoding: {0}")]
    UnsupportedEncoding(String),

    /// No valid subtitle cues could be parsed from the input.
    #[error("no valid subtitle cues found")]
    EmptyOrInvalid,
}
