//! Encoding detection, decoding, and text normalization (`SUB-010`, `SUB-012`).

use chardetng::EncodingDetector;
use encoding_rs::Encoding;
use unicode_normalization::UnicodeNormalization;

use crate::error::SubtitleError;

/// Result of decoding raw subtitle bytes into normalized UTF-8 text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedText {
    /// Normalized UTF-8 text (`LF` line endings, no zero-width chars, NFC).
    pub text: String,
    /// Canonical `encoding_rs` label of the detected or overridden encoding.
    pub encoding: String,
    /// Whether any unmappable byte sequences were replaced during decoding.
    pub had_errors: bool,
}

/// Decodes raw bytes using BOM priority, optional manual override, or `chardetng` auto-detection,
/// then normalizes line endings, removes zero-width characters, and applies Unicode NFC (`SUB-010`, `SUB-012`).
///
/// # Errors
///
/// Returns [`SubtitleError::UnsupportedEncoding`] if `override_encoding` is not a valid encoding label.
pub fn decode_bytes(
    bytes: &[u8],
    override_encoding: Option<&str>,
) -> Result<DecodedText, SubtitleError> {
    let (encoding, slice) = if let Some((bom_enc, bom_len)) = Encoding::for_bom(bytes) {
        (bom_enc, &bytes[bom_len..])
    } else if let Some(label) = override_encoding {
        let enc = Encoding::for_label(label.as_bytes())
            .ok_or_else(|| SubtitleError::UnsupportedEncoding(label.to_string()))?;
        (enc, bytes)
    } else {
        let mut detector = EncodingDetector::new();
        detector.feed(bytes, true);
        let enc = detector.guess(None, true);
        (enc, bytes)
    };

    let (decoded, _, had_errors) = encoding.decode(slice);
    let normalized = normalize_text(&decoded);
    Ok(DecodedText {
        text: normalized,
        encoding: encoding.name().to_string(),
        had_errors,
    })
}

/// Normalizes line endings (`CRLF`/`CR` -> `LF`), strips zero-width characters, and applies NFC (`SUB-012`).
pub fn normalize_text(input: &str) -> String {
    let lf = input.replace("\r\n", "\n").replace('\r', "\n");
    let stripped: String = lf
        .chars()
        .filter(|&c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .collect();
    stripped.nfc().collect()
}
