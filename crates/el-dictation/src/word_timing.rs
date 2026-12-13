//! Proportional word-level timing estimation (`SEG-043`, `T-402`).

use el_model::{Ms, TimingSource, WordTiming};

use crate::tokenize::{Token, TokenKind};

/// Estimates word-level timings within `[seg_start, seg_end)` proportionally to token character lengths (`SEG-043`).
pub fn estimate_word_timings(seg_start: Ms, seg_end: Ms, tokens: &[Token]) -> Vec<WordTiming> {
    let word_tokens: Vec<(usize, &Token)> = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind != TokenKind::Punct)
        .collect();

    if word_tokens.is_empty() || seg_end <= seg_start {
        return Vec::new();
    }

    let total_chars: usize = word_tokens
        .iter()
        .map(|(_, t)| t.text.chars().count().max(1))
        .sum();
    let total_ms = seg_end.0 - seg_start.0;
    let mut out = Vec::with_capacity(word_tokens.len());
    let mut acc_chars = 0_usize;

    for (idx, (tok_idx, tok)) in word_tokens.iter().enumerate() {
        let len = tok.text.chars().count().max(1);
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let start_offset =
            ((acc_chars as f64 / total_chars as f64) * (total_ms as f64)).round() as i64;
        acc_chars += len;
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let end_offset = if idx + 1 == word_tokens.len() {
            total_ms
        } else {
            ((acc_chars as f64 / total_chars as f64) * (total_ms as f64)).round() as i64
        };

        let start = Ms(seg_start.0 + start_offset);
        let end = Ms((seg_start.0 + end_offset).max(start.0 + 1).min(seg_end.0));
        out.push(WordTiming {
            token_index: u32::try_from(*tok_idx).unwrap_or(u32::MAX),
            start,
            end,
            source: TimingSource::Estimated,
        });
    }

    out
}
