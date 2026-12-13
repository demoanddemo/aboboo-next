//! Dictation tokenizer (`SPEC-DCT §1.1`).

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Token classification (`SPEC-DCT §1.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenKind {
    /// Lexical word or abbreviation (e.g. `Don't`, `U.S.`).
    Word,
    /// Numeric token (e.g. `3,000`, `3.5`, `50%`, `1990s`).
    Number,
    /// Punctuation mark.
    Punct,
}

/// A single token with its byte span in the source string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    /// Raw token text.
    pub text: String,
    /// Token kind.
    pub kind: TokenKind,
    /// Byte span in the original input.
    pub span: Range<usize>,
}

const fn is_apostrophe(ch: char) -> bool {
    matches!(ch, '\'' | '’' | '‘' | '`' | '´')
}

const fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0xF900..=0xFAFF
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
    )
}

/// Tokenizes `text` according to `lang` (`SPEC-DCT §1.1`).
pub fn tokenize(text: &str, lang: &str) -> Vec<Token> {
    let lower_lang = lang.trim().to_ascii_lowercase();
    let is_cjk_lang = lower_lang.starts_with("zh") || lower_lang.starts_with("ja");
    let mut tokens = Vec::new();
    let mut idx = 0_usize;

    while idx < text.len() {
        let Some(ch) = text[idx..].chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            idx += ch.len_utf8();
            continue;
        }

        if is_cjk_lang && is_cjk_char(ch) {
            let end = idx + ch.len_utf8();
            tokens.push(Token {
                text: text[idx..end].to_string(),
                kind: TokenKind::Word,
                span: idx..end,
            });
            idx = end;
            continue;
        }

        if ch.is_ascii_digit() {
            let end = scan_number(text, idx);
            let kind = if text[idx..end].chars().any(char::is_alphabetic)
                && !text[idx..end].ends_with('s')
            {
                TokenKind::Word
            } else {
                TokenKind::Number
            };
            tokens.push(Token {
                text: text[idx..end].to_string(),
                kind,
                span: idx..end,
            });
            idx = end;
            continue;
        }

        if ch.is_alphabetic() {
            if let Some(abbr_end) = try_scan_abbreviation(text, idx) {
                tokens.push(Token {
                    text: text[idx..abbr_end].to_string(),
                    kind: TokenKind::Word,
                    span: idx..abbr_end,
                });
                idx = abbr_end;
                continue;
            }
            let end = scan_word(text, idx, is_cjk_lang);
            tokens.push(Token {
                text: text[idx..end].to_string(),
                kind: TokenKind::Word,
                span: idx..end,
            });
            idx = end;
            continue;
        }

        let end = idx + ch.len_utf8();
        tokens.push(Token {
            text: text[idx..end].to_string(),
            kind: TokenKind::Punct,
            span: idx..end,
        });
        idx = end;
    }

    tokens
}

fn try_scan_abbreviation(text: &str, start: usize) -> Option<usize> {
    // Matches repeating `(single ASCII letter + '.')` with at least 2 pairs, e.g. `U.S.`, `e.g.`.
    let bytes = text.as_bytes();
    let mut pos = start;
    let mut pairs = 0_usize;
    while pos + 1 < bytes.len() && bytes[pos].is_ascii_alphabetic() && bytes[pos + 1] == b'.' {
        pairs += 1;
        pos += 2;
    }
    if pairs >= 2 {
        // Ensure not followed immediately by another alphanumeric (which would be a different token).
        if pos == bytes.len() || !bytes[pos].is_ascii_alphanumeric() {
            return Some(pos);
        }
    }
    None
}

fn scan_number(text: &str, start: usize) -> usize {
    let mut pos = start;
    while pos < text.len() {
        let Some(ch) = text[pos..].chars().next() else {
            break;
        };
        if ch.is_ascii_digit()
            || ch == '%'
            || ((ch == ',' || ch == '.')
                && text[pos + ch.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(|n| n.is_ascii_digit()))
        {
            pos += ch.len_utf8();
        } else if ch == 's' && pos > start {
            // e.g. `1990s`
            pos += 1;
            break;
        } else {
            break;
        }
    }
    pos
}

fn scan_word(text: &str, start: usize, is_cjk_lang: bool) -> usize {
    let mut pos = start;
    while pos < text.len() {
        let Some(ch) = text[pos..].chars().next() else {
            break;
        };
        if is_cjk_lang && is_cjk_char(ch) {
            break;
        }
        if ch.is_alphanumeric()
            || ((is_apostrophe(ch) || ch == '-')
                && text[pos + ch.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric))
        {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}
