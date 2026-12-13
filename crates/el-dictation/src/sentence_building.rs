//! Sentence building (token-ordering) exercise (`SPEC-MKS`, `T-706`).

use crate::tokenize::{tokenize, TokenKind};

/// Deterministically scrambles non-punctuation tokens for sentence-building practice (`T-706`).
pub fn scramble_tokens(sentence: &str, lang: &str, seed: u64) -> Vec<String> {
    let mut words: Vec<String> = tokenize(sentence, lang)
        .into_iter()
        .filter(|t| t.kind != TokenKind::Punct)
        .map(|t| t.text)
        .collect();

    let len = words.len();
    if len <= 1 {
        return words;
    }

    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    for i in (1..len).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let j = usize::try_from(state % u64::try_from(i + 1).unwrap_or(1)).unwrap_or(0);
        words.swap(i, j);
    }
    words
}

/// Checks whether `arranged` matches the reference word sequence (`T-706`).
pub fn check_sentence_order(reference: &str, arranged: &[String], lang: &str) -> bool {
    let expected: Vec<String> = tokenize(reference, lang)
        .into_iter()
        .filter(|t| t.kind != TokenKind::Punct)
        .map(|t| t.text.to_lowercase())
        .collect();
    if expected.len() != arranged.len() {
        return false;
    }
    expected
        .iter()
        .zip(arranged)
        .all(|(e, a)| e == &a.trim().to_lowercase())
}
