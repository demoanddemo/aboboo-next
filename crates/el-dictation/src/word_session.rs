//! Word Dictation state machine (`SPEC-DCT §2`, `T-404`).

use el_model::{Ms, WordTiming};
use serde::{Deserialize, Serialize};

use crate::normalize::{normalize, PunctEquivTable, ScoringPolicy};
use crate::tokenize::{tokenize, TokenKind};
use crate::word_timing::estimate_word_timings;

const CLIP_PAD_MS: i64 = 60;
const CLIP_STEP_MS: i64 = 30;
const MIN_CLIP_MS: i64 = 80;

/// Outcome of submitting a word in Word Dictation (`DCT-012`, `DCT-013`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubmitOutcome {
    /// Input was empty: caller should replay the focused word's audio clip (`DCT-011`).
    ReplayClip,
    /// Matched the currently focused slot.
    MatchedFocus {
        /// Filled slot index.
        slot_index: usize,
    },
    /// Matched another unfilled slot out-of-order (leftmost match, focus unchanged, `DCT-012`).
    MatchedOutOfOrder {
        /// Filled slot index.
        slot_index: usize,
    },
    /// Did not match any unfilled slot (`DCT-013`).
    Mismatch {
        /// Focused slot index whose `attempts` was incremented.
        slot_index: usize,
        /// Updated attempt count.
        attempts: u32,
    },
    /// All blanked slots are now completed.
    SentenceCompleted,
}

/// State of a single token slot in Word Dictation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordSlot {
    /// Original reference token text.
    pub reference: String,
    /// Normalized comparison key.
    pub key: String,
    /// `true` if the user must dictate this slot; `false` if punctuation or auto-filled.
    pub blanked: bool,
    /// User-filled text once solved (or reference if auto-filled).
    pub filled: Option<String>,
    /// Number of incorrect submissions on this slot.
    pub attempts: u32,
    /// Recorded wrong inputs for the score report (`AT-DCT-004`).
    pub wrong_inputs: Vec<String>,
    /// Highest hint level revealed (`0..=4`, `DCT-016`).
    pub max_hint_level: u8,
    /// Audio clip start for this word (`DCT-015`).
    pub clip_start: Ms,
    /// Audio clip end for this word (`DCT-015`).
    pub clip_end: Ms,
}

/// Complete state of a single sentence in Word Dictation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDictationState {
    /// Segment bounds.
    pub seg_start: Ms,
    /// Segment exclusive end.
    pub seg_end: Ms,
    /// All token slots (both blanked and auto-filled).
    pub slots: Vec<WordSlot>,
    /// Currently focused blanked slot index, if any remain unfilled.
    pub focus_slot: Option<usize>,
}

impl WordDictationState {
    /// Initializes a Word Dictation sentence from `text`, optional `word_timings`, and an optional
    /// filter predicate `should_blank(word_text) -> bool` (`DCT-017`).
    pub fn new(
        seg_start: Ms,
        seg_end: Ms,
        text: &str,
        lang: &str,
        word_timings: &[WordTiming],
        policy: &ScoringPolicy,
        should_blank: &dyn Fn(&str) -> bool,
    ) -> Self {
        let tokens = tokenize(text, lang);
        let timings = if word_timings.is_empty() {
            estimate_word_timings(seg_start, seg_end, &tokens)
        } else {
            word_timings.to_vec()
        };
        let equiv = PunctEquivTable::parse(&policy.punct_equiv);

        let mut slots = Vec::with_capacity(tokens.len());
        for (idx, tok) in tokens.iter().enumerate() {
            let blanked = tok.kind != TokenKind::Punct && should_blank(&tok.text);
            let timing = timings
                .iter()
                .find(|w| usize::try_from(w.token_index).ok() == Some(idx));
            let (clip_start, clip_end) = match timing {
                Some(w) => (
                    Ms((w.start.0 - CLIP_PAD_MS).max(seg_start.0)),
                    Ms((w.end.0 + CLIP_PAD_MS).min(seg_end.0)),
                ),
                None => (seg_start, seg_end),
            };
            let key = normalize(&tok.text, policy, &equiv);
            slots.push(WordSlot {
                reference: tok.text.clone(),
                key,
                blanked,
                filled: (!blanked).then(|| tok.text.clone()),
                attempts: 0,
                wrong_inputs: Vec::new(),
                max_hint_level: 0,
                clip_start,
                clip_end,
            });
        }

        let focus_slot = slots.iter().position(|s| s.blanked && s.filled.is_none());
        Self {
            seg_start,
            seg_end,
            slots,
            focus_slot,
        }
    }

    /// Submits `input` against the focused slot or any unfilled slot (`DCT-011`–`DCT-013`).
    pub fn submit(&mut self, input: &str, policy: &ScoringPolicy) -> SubmitOutcome {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return SubmitOutcome::ReplayClip;
        }
        let Some(focus) = self.focus_slot else {
            return SubmitOutcome::SentenceCompleted;
        };

        let equiv = PunctEquivTable::parse(&policy.punct_equiv);
        let inp_key = normalize(trimmed, policy, &equiv);

        if self.slots[focus].key == inp_key {
            self.slots[focus].filled = Some(self.slots[focus].reference.clone());
            self.advance_focus_from(focus);
            if self.focus_slot.is_none() {
                return SubmitOutcome::SentenceCompleted;
            }
            return SubmitOutcome::MatchedFocus { slot_index: focus };
        }

        // Out-of-order leftmost match (`AT-DCT-003`): keep focus unchanged!
        if let Some(other_idx) = self
            .slots
            .iter()
            .position(|s| s.blanked && s.filled.is_none() && s.key == inp_key)
        {
            self.slots[other_idx].filled = Some(self.slots[other_idx].reference.clone());
            if self.slots.iter().all(|s| !s.blanked || s.filled.is_some()) {
                self.focus_slot = None;
                return SubmitOutcome::SentenceCompleted;
            }
            return SubmitOutcome::MatchedOutOfOrder {
                slot_index: other_idx,
            };
        }

        self.slots[focus].attempts = self.slots[focus].attempts.saturating_add(1);
        self.slots[focus].wrong_inputs.push(trimmed.to_string());
        SubmitOutcome::Mismatch {
            slot_index: focus,
            attempts: self.slots[focus].attempts,
        }
    }

    /// Records a hint level (`1..=4`, `DCT-016`) on the focused slot.
    pub fn record_hint(&mut self, level: u8) {
        if let Some(focus) = self.focus_slot {
            self.slots[focus].max_hint_level = self.slots[focus].max_hint_level.max(level.min(4));
        }
    }

    /// Adjusts the focused slot's clip window by `±30ms` on both ends (`DCT-015`).
    pub fn adjust_focus_clip(&mut self, widen: bool) {
        let Some(focus) = self.focus_slot else {
            return;
        };
        let slot = &mut self.slots[focus];
        if widen {
            slot.clip_start = Ms((slot.clip_start.0 - CLIP_STEP_MS).max(self.seg_start.0));
            slot.clip_end = Ms((slot.clip_end.0 + CLIP_STEP_MS).min(self.seg_end.0));
        } else {
            let next_start = slot.clip_start.0 + CLIP_STEP_MS;
            let next_end = slot.clip_end.0 - CLIP_STEP_MS;
            if next_end - next_start >= MIN_CLIP_MS {
                slot.clip_start = Ms(next_start);
                slot.clip_end = Ms(next_end);
            }
        }
    }

    /// Computes sentence score `0..=100` per `DCT-018`.
    pub fn sentence_score(&self) -> u8 {
        let blanked: Vec<&WordSlot> = self.slots.iter().filter(|s| s.blanked).collect();
        if blanked.is_empty() {
            return 100;
        }
        let sum: f32 = blanked.iter().map(|s| score_slot(s)).sum();
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let pct = ((sum / (blanked.len() as f32)) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;
        pct
    }

    fn advance_focus_from(&mut self, from_idx: usize) {
        let len = self.slots.len();
        for offset in 1..=len {
            let idx = (from_idx + offset) % len;
            if self.slots[idx].blanked && self.slots[idx].filled.is_none() {
                self.focus_slot = Some(idx);
                return;
            }
        }
        self.focus_slot = None;
    }
}

/// Computes score `0.0..=1.0` for a single blanked slot (`DCT-018`).
pub fn score_slot(slot: &WordSlot) -> f32 {
    let err_score = if slot.attempts == 0 { 1.0_f32 } else { 0.5_f32 };
    let hint_score = match slot.max_hint_level {
        0 => 1.0_f32,
        1 => 0.9,
        2 => 0.7,
        3 => 0.5,
        _ => 0.0,
    };
    err_score.min(hint_score)
}
