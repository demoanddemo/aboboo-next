//! Language detection, CJK helpers, and bilingual subtitle splitting (`SPEC-SUB §4`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by textkit operations.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TextkitError {
    /// Language-detection bilingual split is disabled for Chinese/Japanese learning languages (`SUB-032`).
    #[error("language-detection split is disabled when learning language is `{0}`")]
    LanguageDetectionDisabled(String),
}

/// Ordering of original and translated text in delimiter mode (`SUB-030`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BilingualOrder {
    /// First part is original, second part is translation.
    #[default]
    OriginalFirst,
    /// First part is translation, second part is original.
    TranslationFirst,
}

/// Bilingual subtitle separation mode (`SUB-030`–`SUB-032`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BilingualMode {
    /// Split by newline, tab, or `|`.
    Delimiter(BilingualOrder),
    /// Classify each line by CJK Hanzi ratio `>= 30%`.
    LanguageDetect,
}

/// Returns `true` if `ch` is a CJK Unified Ideograph (`SUB-031`).
pub const fn is_cjk_hanzi(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF
    )
}

/// Computes the fraction of non-whitespace characters that are CJK Hanzi (`0.0..=1.0`).
pub fn cjk_ratio(text: &str) -> f32 {
    let mut total = 0_usize;
    let mut cjk = 0_usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        total += 1;
        if is_cjk_hanzi(ch) {
            cjk += 1;
        }
    }
    if total == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    {
        (cjk as f32) / (total as f32)
    }
}

/// Returns `true` if CJK Hanzi make up at least 30% of non-whitespace characters (`SUB-031`).
pub fn is_chinese_dominant(line: &str) -> bool {
    cjk_ratio(line) >= 0.30
}

/// Checks whether language-detection bilingual split is allowed for `learning_language` (`SUB-032`).
///
/// # Errors
///
/// Returns [`TextkitError::LanguageDetectionDisabled`] when `learning_language` is `zh*` or `ja*`.
pub fn ensure_language_detection_allowed(learning_language: &str) -> Result<(), TextkitError> {
    let lower = learning_language.trim().to_ascii_lowercase();
    if lower.starts_with("zh") || lower.starts_with("ja") {
        return Err(TextkitError::LanguageDetectionDisabled(
            learning_language.to_string(),
        ));
    }
    Ok(())
}

/// Splits a bilingual cue string into `(original, translation)` (`SUB-030`–`SUB-032`).
///
/// # Errors
///
/// Returns [`TextkitError::LanguageDetectionDisabled`] if `mode` is [`BilingualMode::LanguageDetect`]
/// and `learning_language` is `zh*` or `ja*`.
pub fn split_bilingual_text(
    text: &str,
    mode: BilingualMode,
    learning_language: &str,
) -> Result<(String, String), TextkitError> {
    match mode {
        BilingualMode::Delimiter(order) => Ok(split_by_delimiter(text, order)),
        BilingualMode::LanguageDetect => {
            ensure_language_detection_allowed(learning_language)?;
            let mut orig = Vec::new();
            let mut trans = Vec::new();
            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if is_chinese_dominant(trimmed) {
                    trans.push(trimmed);
                } else {
                    orig.push(trimmed);
                }
            }
            Ok((orig.join("\n"), trans.join("\n")))
        }
    }
}

fn split_by_delimiter(text: &str, order: BilingualOrder) -> (String, String) {
    let parts: Vec<&str> = if text.contains('\n') {
        text.splitn(2, '\n').collect()
    } else if text.contains('\t') {
        text.splitn(2, '\t').collect()
    } else if text.contains('|') {
        text.splitn(2, '|').collect()
    } else {
        vec![text]
    };

    let first = parts.first().map_or("", |s| s.trim()).to_string();
    let second = parts.get(1).map_or("", |s| s.trim()).to_string();

    match order {
        BilingualOrder::OriginalFirst => (first, second),
        BilingualOrder::TranslationFirst => (second, first),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_sub_008_bilingual_language_detection_splits_en_and_zh() -> Result<(), TextkitError> {
        let (orig, trans) = split_bilingual_text(
            "Hello world!\n你好，世界！",
            BilingualMode::LanguageDetect,
            "en",
        )?;
        assert_eq!(orig, "Hello world!");
        assert_eq!(trans, "你好，世界！");
        Ok(())
    }

    #[test]
    fn at_sub_009_disables_language_detect_for_japanese_and_chinese() {
        let res_ja = split_bilingual_text("A\nB", BilingualMode::LanguageDetect, "ja");
        assert!(matches!(
            res_ja,
            Err(TextkitError::LanguageDetectionDisabled(_))
        ));
        let res_zh = split_bilingual_text("A\nB", BilingualMode::LanguageDetect, "zh-CN");
        assert!(matches!(
            res_zh,
            Err(TextkitError::LanguageDetectionDisabled(_))
        ));
    }

    #[test]
    fn delimiter_mode_respects_order() -> Result<(), TextkitError> {
        let (o, t) = split_bilingual_text(
            "中文译文 | English original",
            BilingualMode::Delimiter(BilingualOrder::TranslationFirst),
            "ja",
        )?;
        assert_eq!(o, "English original");
        assert_eq!(t, "中文译文");
        Ok(())
    }
}
