//! Core `Segment`, `SegmentList`, and reversible `EditOp` types (`DATA-MODEL §2`).

use crate::time::Ms;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use ulid::Ulid;

/// Minimum allowed duration for any segment (`DATA-MODEL §2`).
pub const MIN_SEGMENT_DURATION: Ms = Ms(50);

/// ULID-backed unique identifier for a [`Segment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SegmentId(pub Ulid);

impl SegmentId {
    /// Creates a `SegmentId` from a raw `u128` value (useful for deterministic tests).
    pub const fn from_u128(value: u128) -> Self {
        Self(Ulid(value))
    }

    /// Parses a ULID string into a `SegmentId`.
    ///
    /// # Errors
    /// Returns [`ModelError::InvalidId`] if the string is not a valid ULID.
    pub fn parse(s: &str) -> Result<Self, ModelError> {
        Ulid::from_string(s)
            .map(Self)
            .map_err(|_| ModelError::InvalidId(s.to_string()))
    }
}

/// Pure ID generator trait so `el-model` avoids direct `SystemTime` / global RNG access.
pub trait IdSource {
    /// Produces a fresh [`SegmentId`].
    fn next_id(&mut self) -> SegmentId;
}

/// Deterministic sequential ID source for tests and offline tools.
#[derive(Debug, Clone)]
pub struct SeqIdSource {
    next: u128,
}

impl SeqIdSource {
    /// Starts generating IDs from `start` (must be non-zero for readability; wraps on overflow).
    pub const fn new(start: u128) -> Self {
        Self { next: start }
    }
}

impl IdSource for SeqIdSource {
    fn next_id(&mut self) -> SegmentId {
        let id = SegmentId::from_u128(self.next);
        self.next = self.next.wrapping_add(1);
        id
    }
}

/// Origin of a [`WordTiming`] entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimingSource {
    /// Parsed from enhanced LRC word tags.
    EnhancedLrc,
    /// Produced by ASR word-level timestamps.
    Asr,
    /// Produced by forced alignment.
    ForcedAlign,
    /// Estimated proportionally from character lengths.
    Estimated,
}

/// Word-level timing inside a [`Segment`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordTiming {
    /// Zero-based token index within the segment's text.
    pub token_index: u32,
    /// Word start timestamp.
    pub start: Ms,
    /// Word end timestamp.
    pub end: Ms,
    /// How this timing was obtained.
    pub source: TimingSource,
}

/// A single sentence/study segment (`DATA-MODEL §2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// Unique identifier; regenerated on split/merge.
    pub id: SegmentId,
    /// Optional provenance IDs when created from split/merge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub origin: Vec<SegmentId>,
    /// Inclusive start timestamp.
    pub start: Ms,
    /// Exclusive end timestamp (invariant: `start < end`).
    pub end: Ms,
    /// Original transcript text (may be empty).
    pub text: String,
    /// Translation text.
    pub translation: String,
    /// User note.
    pub note: String,
    /// Optional speaker label.
    pub speaker: Option<String>,
    /// Whether this segment is selected for playback/study (default `true`).
    pub selected: bool,
    /// Optional override text used for dictation checking (`None` means use `text`).
    pub check_text: Option<String>,
    /// Optional word-level timings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<WordTiming>,
    /// True if split left this trailing segment without text (`DATA-MODEL §2`).
    #[serde(default)]
    pub needs_text: bool,
}

impl Segment {
    /// Constructs a minimal [`Segment`] with `selected = true` and empty metadata.
    pub fn new(id: SegmentId, start: Ms, end: Ms, text: impl Into<String>) -> Self {
        Self {
            id,
            origin: Vec::new(),
            start,
            end,
            text: text.into(),
            translation: String::new(),
            note: String::new(),
            speaker: None,
            selected: true,
            check_text: None,
            words: Vec::new(),
            needs_text: false,
        }
    }

    /// Returns the duration (`end - start`).
    pub fn duration(&self) -> Ms {
        self.end - self.start
    }
}

/// Errors returned by [`SegmentList`] construction and mutation operations.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    /// Invalid ULID string.
    #[error("invalid segment id: {0}")]
    InvalidId(String),
    /// Target segment was not found.
    #[error("segment not found")]
    NotFound,
    /// Media duration must be positive.
    #[error("media duration must be positive, got {0:?}")]
    InvalidMediaDuration(Ms),
    /// Segment violates `[0, media_duration]` or `start < end`.
    #[error("segment bounds [{start:?}, {end:?}) out of range [0, {media_duration:?})")]
    OutOfBounds {
        /// Segment start.
        start: Ms,
        /// Segment end.
        end: Ms,
        /// Media total duration.
        media_duration: Ms,
    },
    /// Segment is shorter than [`MIN_SEGMENT_DURATION`].
    #[error("segment duration {0:?} is shorter than minimum {MIN_SEGMENT_DURATION:?}")]
    TooShort(Ms),
    /// Segments are not strictly ordered or overlap.
    #[error("segments overlap or are out of order at index {0}")]
    OverlapOrOrder(usize),
    /// Split point is not strictly inside the segment with >= 50ms on both sides.
    #[error("invalid split point {at:?} for segment [{start:?}, {end:?})")]
    InvalidSplitPoint {
        /// Requested split timestamp.
        at: Ms,
        /// Segment start.
        start: Ms,
        /// Segment end.
        end: Ms,
    },
    /// Cannot merge with previous/next because no adjacent segment exists.
    #[error("no adjacent segment to merge")]
    NoAdjacentSegment,
    /// Cannot apply or undo an edit operation on the current list state.
    #[error("edit operation cannot be applied cleanly to current segment list")]
    EditConflict,
}

/// Reversible edit operation for the undo/redo stack (`DATA-MODEL §2`, `segment_edit_log`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditOp {
    /// Zero-based index where segments were replaced.
    pub index: usize,
    /// Segments removed by the forward edit.
    pub removed: Vec<Segment>,
    /// Segments inserted by the forward edit.
    pub inserted: Vec<Segment>,
}

impl EditOp {
    /// Returns the inverse operation for undo.
    #[must_use]
    pub fn inverse(&self) -> Self {
        Self {
            index: self.index,
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
        }
    }
}

/// Validated, ordered, non-overlapping list of [`Segment`]s within `[0, media_duration]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentList {
    media_duration: Ms,
    segments: Vec<Segment>,
}

impl SegmentList {
    /// Validates and constructs a [`SegmentList`].
    ///
    /// # Errors
    /// Returns [`ModelError`] if any `SegmentList` invariant (`DATA-MODEL §2`) is violated.
    pub fn new(segments: Vec<Segment>, media_duration: Ms) -> Result<Self, ModelError> {
        if media_duration <= Ms::ZERO {
            return Err(ModelError::InvalidMediaDuration(media_duration));
        }
        Self::validate_slice(&segments, media_duration)?;
        Ok(Self {
            media_duration,
            segments,
        })
    }

    /// Creates an empty [`SegmentList`] for a media file of `media_duration`.
    ///
    /// # Errors
    /// Returns [`ModelError::InvalidMediaDuration`] if `media_duration <= Ms(0)`.
    pub fn empty(media_duration: Ms) -> Result<Self, ModelError> {
        Self::new(Vec::new(), media_duration)
    }

    /// Returns the media duration bound.
    pub const fn media_duration(&self) -> Ms {
        self.media_duration
    }

    /// Returns the underlying slice of segments.
    pub fn as_slice(&self) -> &[Segment] {
        &self.segments
    }

    /// Finds a segment by [`SegmentId`].
    pub fn get(&self, id: SegmentId) -> Option<&Segment> {
        self.segments.iter().find(|s| s.id == id)
    }

    /// Updates cached word-level timestamps on a segment without altering segment bounds.
    pub fn set_segment_words(&mut self, id: SegmentId, words: Vec<WordTiming>) -> bool {
        if let Some(seg) = self.segments.iter_mut().find(|s| s.id == id) {
            seg.words = words;
            true
        } else {
            false
        }
    }

    /// Toggles whether a segment is included in `Marked` repeat mode.
    pub fn set_segment_selected(&mut self, id: SegmentId, selected: bool) -> bool {
        if let Some(seg) = self.segments.iter_mut().find(|s| s.id == id) {
            seg.selected = selected;
            true
        } else {
            false
        }
    }

    /// Sets `selected` across all segments in the list.
    pub fn set_all_selected(&mut self, selected: bool) {
        for seg in &mut self.segments {
            seg.selected = selected;
        }
    }

    fn index_of(&self, id: SegmentId) -> Result<usize, ModelError> {
        self.segments
            .iter()
            .position(|s| s.id == id)
            .ok_or(ModelError::NotFound)
    }

    fn validate_slice(segments: &[Segment], media_duration: Ms) -> Result<(), ModelError> {
        let mut prev_end = Ms::ZERO;
        let mut prev_start: Option<Ms> = None;
        for (idx, seg) in segments.iter().enumerate() {
            if seg.start < Ms::ZERO || seg.end > media_duration || seg.start >= seg.end {
                return Err(ModelError::OutOfBounds {
                    start: seg.start,
                    end: seg.end,
                    media_duration,
                });
            }
            if seg.duration() < MIN_SEGMENT_DURATION {
                return Err(ModelError::TooShort(seg.duration()));
            }
            if let Some(ps) = prev_start {
                if seg.start <= ps || seg.start < prev_end {
                    return Err(ModelError::OverlapOrOrder(idx));
                }
            }
            prev_start = Some(seg.start);
            prev_end = seg.end;
        }
        Ok(())
    }

    /// Edits both subtitle columns in a single undoable operation (CWE-010).
    ///
    /// # Errors
    /// Returns a model error if the segment is missing or the edit is invalid.
    pub fn edit_subtitle(
        &self,
        id: SegmentId,
        text: &str,
        translation: &str,
    ) -> Result<(Self, EditOp), ModelError> {
        let index = self.index_of(id)?;
        let old = &self.segments[index];
        let mut updated = old.clone();
        if text != old.text {
            text.clone_into(&mut updated.text);
            updated.needs_text = text.trim().is_empty();
            updated.words.clear();
        }
        translation.clone_into(&mut updated.translation);
        let op = EditOp {
            index,
            removed: vec![old.clone()],
            inserted: vec![updated],
        };
        Ok((self.apply(&op)?, op))
    }

    /// Applies an [`EditOp`] and returns the resulting [`SegmentList`].
    ///
    /// # Errors
    /// Returns [`ModelError`] if the splice does not match or violates invariants.
    pub fn apply(&self, op: &EditOp) -> Result<Self, ModelError> {
        let end = op
            .index
            .checked_add(op.removed.len())
            .ok_or(ModelError::EditConflict)?;
        if end > self.segments.len() || self.segments[op.index..end] != op.removed[..] {
            return Err(ModelError::EditConflict);
        }
        let mut next =
            Vec::with_capacity(self.segments.len() - op.removed.len() + op.inserted.len());
        next.extend_from_slice(&self.segments[..op.index]);
        next.extend(op.inserted.iter().cloned());
        next.extend_from_slice(&self.segments[end..]);
        Self::new(next, self.media_duration)
    }

    /// Reverts an [`EditOp`] produced by a prior mutation.
    ///
    /// # Errors
    /// Returns [`ModelError`] if the inverse splice cannot be applied.
    pub fn undo(&self, op: &EditOp) -> Result<Self, ModelError> {
        self.apply(&op.inverse())
    }

    /// Splits segment `id` at timestamp `at` (`DATA-MODEL §2`).
    ///
    /// # Errors
    /// Returns [`ModelError`] if `id` is missing or either half would be `< 50ms`.
    pub fn split(
        &self,
        id: SegmentId,
        at: Ms,
        ids: &mut impl IdSource,
    ) -> Result<(Self, EditOp), ModelError> {
        let idx = self.index_of(id)?;
        let seg = &self.segments[idx];
        if at - seg.start < MIN_SEGMENT_DURATION || seg.end - at < MIN_SEGMENT_DURATION {
            return Err(ModelError::InvalidSplitPoint {
                at,
                start: seg.start,
                end: seg.end,
            });
        }

        let (left_text, right_text, left_words, right_words, right_needs_text) =
            split_content(seg, at);

        let left = Segment {
            id: ids.next_id(),
            origin: vec![seg.id],
            start: seg.start,
            end: at,
            text: left_text,
            translation: seg.translation.clone(),
            note: seg.note.clone(),
            speaker: seg.speaker.clone(),
            selected: seg.selected,
            check_text: seg.check_text.clone(),
            words: left_words,
            needs_text: seg.needs_text,
        };
        let right = Segment {
            id: ids.next_id(),
            origin: vec![seg.id],
            start: at,
            end: seg.end,
            text: right_text,
            translation: String::new(),
            note: String::new(),
            speaker: seg.speaker.clone(),
            selected: seg.selected,
            check_text: None,
            words: right_words,
            needs_text: right_needs_text,
        };

        let op = EditOp {
            index: idx,
            removed: vec![seg.clone()],
            inserted: vec![left, right],
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Merges segment `id` with its preceding segment (`DATA-MODEL §2`).
    ///
    /// # Errors
    /// Returns [`ModelError::NoAdjacentSegment`] if `id` is the first segment.
    pub fn merge_prev(
        &self,
        id: SegmentId,
        ids: &mut impl IdSource,
    ) -> Result<(Self, EditOp), ModelError> {
        let idx = self.index_of(id)?;
        if idx == 0 {
            return Err(ModelError::NoAdjacentSegment);
        }
        self.merge_pair(idx - 1, ids)
    }

    /// Merges segment `id` with its following segment (`DATA-MODEL §2`).
    ///
    /// # Errors
    /// Returns [`ModelError::NoAdjacentSegment`] if `id` is the last segment.
    pub fn merge_next(
        &self,
        id: SegmentId,
        ids: &mut impl IdSource,
    ) -> Result<(Self, EditOp), ModelError> {
        let idx = self.index_of(id)?;
        if idx + 1 >= self.segments.len() {
            return Err(ModelError::NoAdjacentSegment);
        }
        self.merge_pair(idx, ids)
    }

    fn merge_pair(
        &self,
        first_idx: usize,
        ids: &mut impl IdSource,
    ) -> Result<(Self, EditOp), ModelError> {
        let a = &self.segments[first_idx];
        let b = &self.segments[first_idx + 1];

        let mut words = Vec::with_capacity(a.words.len() + b.words.len());
        for (i, w) in a.words.iter().chain(b.words.iter()).enumerate() {
            words.push(WordTiming {
                token_index: u32::try_from(i).unwrap_or(u32::MAX),
                start: w.start,
                end: w.end,
                source: w.source,
            });
        }

        let check_text = match (&a.check_text, &b.check_text) {
            (None, None) => None,
            (Some(ca), None) => Some(join_non_empty(ca, &b.text)),
            (None, Some(cb)) => Some(join_non_empty(&a.text, cb)),
            (Some(ca), Some(cb)) => Some(join_non_empty(ca, cb)),
        };

        let merged = Segment {
            id: ids.next_id(),
            origin: vec![a.id, b.id],
            start: a.start,
            end: b.end,
            text: join_non_empty(&a.text, &b.text),
            translation: join_non_empty(&a.translation, &b.translation),
            note: join_non_empty(&a.note, &b.note),
            speaker: a.speaker.clone(),
            selected: a.selected || b.selected,
            check_text,
            words,
            needs_text: false,
        };

        let op = EditOp {
            index: first_idx,
            removed: vec![a.clone(), b.clone()],
            inserted: vec![merged],
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Deletes segment `id`.
    ///
    /// # Errors
    /// Returns [`ModelError::NotFound`] if `id` does not exist.
    pub fn delete(&self, id: SegmentId) -> Result<(Self, EditOp), ModelError> {
        let idx = self.index_of(id)?;
        let op = EditOp {
            index: idx,
            removed: vec![self.segments[idx].clone()],
            inserted: Vec::new(),
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Moves the start boundary of segment `id` to `to`.
    ///
    /// # Errors
    /// Returns [`ModelError`] if the new bounds violate invariants.
    pub fn move_start(&self, id: SegmentId, to: Ms) -> Result<(Self, EditOp), ModelError> {
        let idx = self.index_of(id)?;
        let mut updated = self.segments[idx].clone();
        updated.start = to;
        let op = EditOp {
            index: idx,
            removed: vec![self.segments[idx].clone()],
            inserted: vec![updated],
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Moves the end boundary of segment `id` to `to`.
    ///
    /// # Errors
    /// Returns [`ModelError`] if the new bounds violate invariants.
    pub fn move_end(&self, id: SegmentId, to: Ms) -> Result<(Self, EditOp), ModelError> {
        let idx = self.index_of(id)?;
        let mut updated = self.segments[idx].clone();
        updated.end = to;
        let op = EditOp {
            index: idx,
            removed: vec![self.segments[idx].clone()],
            inserted: vec![updated],
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Adjusts `id`'s start (`is_start == true`) or end (`is_start == false`) boundary to `to`,
    /// automatically pushing/pulling the adjacent segment's touching boundary within safe bounds
    /// so dragging across an adjacent edge never fails with `OverlappingSegments`.
    ///
    /// # Errors
    /// Returns [`ModelError`] if `id` is not found or the resulting bounds are still invalid.
    pub fn adjust_boundary(
        &self,
        id: SegmentId,
        is_start: bool,
        to: Ms,
    ) -> Result<(Self, EditOp), ModelError> {
        const MIN_SEG_MS: i64 = 50;
        let idx = self.index_of(id)?;
        let cur = &self.segments[idx];

        if is_start {
            let max_start = (cur.end.0 - MIN_SEG_MS).max(cur.start.0);
            let min_start = if idx > 0 {
                (self.segments[idx - 1].start.0 + MIN_SEG_MS).min(cur.start.0)
            } else {
                0
            };
            let clamped = Ms(to.0.clamp(min_start, max_start));
            if idx > 0 && clamped.0 < self.segments[idx - 1].end.0 {
                let mut prev = self.segments[idx - 1].clone();
                let mut updated = cur.clone();
                prev.end = clamped;
                updated.start = clamped;
                let op = EditOp {
                    index: idx - 1,
                    removed: vec![self.segments[idx - 1].clone(), cur.clone()],
                    inserted: vec![prev, updated],
                };
                let next = self.apply(&op)?;
                Ok((next, op))
            } else {
                self.move_start(id, clamped)
            }
        } else {
            let min_end = (cur.start.0 + MIN_SEG_MS).min(cur.end.0);
            let max_end = if idx + 1 < self.segments.len() {
                (self.segments[idx + 1].end.0 - MIN_SEG_MS).max(cur.end.0)
            } else {
                self.media_duration.0
            };
            let clamped = Ms(to.0.clamp(min_end, max_end));
            if idx + 1 < self.segments.len() && clamped.0 > self.segments[idx + 1].start.0 {
                let mut updated = cur.clone();
                let mut next_seg = self.segments[idx + 1].clone();
                updated.end = clamped;
                next_seg.start = clamped;
                let op = EditOp {
                    index: idx,
                    removed: vec![cur.clone(), self.segments[idx + 1].clone()],
                    inserted: vec![updated, next_seg],
                };
                let next = self.apply(&op)?;
                Ok((next, op))
            } else {
                self.move_end(id, clamped)
            }
        }
    }

    /// Shifts every segment boundary by `delta_ms` (clamped within `[0, media_duration]`
    /// while preserving ordering and minimum segment duration) as a single undoable [`EditOp`].
    ///
    /// # Errors
    /// Returns [`ModelError`] if the resulting segment list violates invariants.
    pub fn shift_all(&self, delta_ms: i64) -> Result<(Self, EditOp), ModelError> {
        const MIN_SEG_MS: i64 = 50;
        if self.segments.is_empty() || delta_ms == 0 {
            let op = EditOp {
                index: 0,
                removed: Vec::new(),
                inserted: Vec::new(),
            };
            return Ok((self.clone(), op));
        }
        let dur = self.media_duration.0;
        let mut shifted = Vec::with_capacity(self.segments.len());
        let mut prev_end = 0_i64;
        for seg in &self.segments {
            let mut next_seg = seg.clone();
            let raw_start = (seg.start.0 + delta_ms).clamp(prev_end, (dur - MIN_SEG_MS).max(0));
            let raw_end = (seg.end.0 + delta_ms).clamp(raw_start + MIN_SEG_MS, dur);
            if raw_end <= raw_start {
                continue;
            }
            next_seg.start = Ms(raw_start);
            next_seg.end = Ms(raw_end);
            prev_end = raw_end;
            shifted.push(next_seg);
        }
        let op = EditOp {
            index: 0,
            removed: self.segments.clone(),
            inserted: shifted,
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Inserts a new [`Segment`] into the list in sorted position.
    ///
    /// # Errors
    /// Returns [`ModelError`] if it overlaps existing segments or violates bounds.
    pub fn insert(&self, segment: Segment) -> Result<(Self, EditOp), ModelError> {
        let idx = self.segments.partition_point(|s| s.start < segment.start);
        let op = EditOp {
            index: idx,
            removed: Vec::new(),
            inserted: vec![segment],
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }

    /// Replaces all segments overlapping `[from, to)` with `new_segments` (local re-segmentation).
    ///
    /// # Errors
    /// Returns [`ModelError`] if `[from, to)` is invalid or replacement violates invariants.
    pub fn replace_range(
        &self,
        from: Ms,
        to: Ms,
        new_segments: Vec<Segment>,
    ) -> Result<(Self, EditOp), ModelError> {
        if from < Ms::ZERO || to > self.media_duration || from >= to {
            return Err(ModelError::OutOfBounds {
                start: from,
                end: to,
                media_duration: self.media_duration,
            });
        }
        let start_idx = self.segments.partition_point(|s| s.end <= from);
        let end_idx = self.segments.partition_point(|s| s.start < to);
        let op = EditOp {
            index: start_idx,
            removed: self.segments[start_idx..end_idx].to_vec(),
            inserted: new_segments,
        };
        let next = self.apply(&op)?;
        Ok((next, op))
    }
}

fn join_non_empty(a: &str, b: &str) -> String {
    match (a.trim(), b.trim()) {
        ("", "") => String::new(),
        ("", right) => right.to_string(),
        (left, "") => left.to_string(),
        (left, right) => format!("{left} {right}"),
    }
}

fn split_content(
    seg: &Segment,
    at: Ms,
) -> (String, String, Vec<WordTiming>, Vec<WordTiming>, bool) {
    if seg.words.is_empty() {
        return (
            seg.text.clone(),
            String::new(),
            Vec::new(),
            Vec::new(),
            true,
        );
    }

    let split_word_idx = seg.words.partition_point(|w| w.start < at && w.end <= at);
    let tokens: Vec<&str> = seg.text.split_whitespace().collect();

    let (left_text, right_text) = if tokens.len() == seg.words.len() {
        (
            tokens[..split_word_idx].join(" "),
            tokens[split_word_idx..].join(" "),
        )
    } else {
        (seg.text.clone(), String::new())
    };

    let mut left_words = Vec::with_capacity(split_word_idx);
    for (i, w) in seg.words[..split_word_idx].iter().enumerate() {
        left_words.push(WordTiming {
            token_index: u32::try_from(i).unwrap_or(u32::MAX),
            start: w.start,
            end: w.end,
            source: w.source,
        });
    }

    let mut right_words = Vec::with_capacity(seg.words.len() - split_word_idx);
    for (i, w) in seg.words[split_word_idx..].iter().enumerate() {
        right_words.push(WordTiming {
            token_index: u32::try_from(i).unwrap_or(u32::MAX),
            start: w.start,
            end: w.end,
            source: w.source,
        });
    }

    let needs_text = right_text.is_empty();
    (left_text, right_text, left_words, right_words, needs_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(id: u128, start: i64, end: i64, text: &str) -> Segment {
        Segment::new(SegmentId::from_u128(id), Ms(start), Ms(end), text)
    }

    #[test]
    fn cwe_010_translation_preserves_word_times_and_undo_recovers_them() -> Result<(), ModelError> {
        let mut original = seg(1, 0, 1000, "hello");
        original.words.push(WordTiming {
            token_index: 0,
            start: Ms(0),
            end: Ms(900),
            source: TimingSource::EnhancedLrc,
        });
        let id = original.id;
        let list = SegmentList::new(vec![original], Ms(1000))?;
        let (translated, _) = list.edit_subtitle(id, "hello", "你好")?;
        assert_eq!(translated.as_slice()[0].words, list.as_slice()[0].words);
        let (edited, op) = translated.edit_subtitle(id, "", "你好")?;
        assert!(edited.as_slice()[0].needs_text);
        assert_eq!(edited.as_slice()[0].words.len(), 0);
        assert_eq!(edited.undo(&op)?, translated);
        Ok(())
    }

    #[test]
    fn validates_invariants() {
        // Duration < 50ms rejected
        assert_eq!(
            SegmentList::new(vec![seg(1, 0, 49, "hi")], Ms(1000)),
            Err(ModelError::TooShort(Ms(49)))
        );
        // Overlap rejected
        assert_eq!(
            SegmentList::new(vec![seg(1, 0, 500, "a"), seg(2, 400, 900, "b")], Ms(1000)),
            Err(ModelError::OverlapOrOrder(1))
        );
        // Out of bounds rejected
        assert!(matches!(
            SegmentList::new(vec![seg(1, 0, 1200, "a")], Ms(1000)),
            Err(ModelError::OutOfBounds { .. })
        ));
    }

    #[test]
    fn split_and_undo_roundtrip() -> Result<(), ModelError> {
        let mut ids = SeqIdSource::new(100);
        let list = SegmentList::new(vec![seg(1, 0, 1000, "hello world")], Ms(2000))?;

        let (split_list, op) = list.split(SegmentId::from_u128(1), Ms(500), &mut ids)?;
        assert_eq!(split_list.as_slice().len(), 2);
        assert_eq!(split_list.as_slice()[0].start, Ms(0));
        assert_eq!(split_list.as_slice()[0].end, Ms(500));
        assert_eq!(split_list.as_slice()[0].text, "hello world");
        assert!(split_list.as_slice()[1].needs_text);

        let undone = split_list.undo(&op)?;
        assert_eq!(undone, list);
        Ok(())
    }

    #[test]
    fn split_with_words_distributes_tokens() -> Result<(), ModelError> {
        let mut ids = SeqIdSource::new(200);
        let mut s = seg(1, 0, 1000, "hello world");
        s.words = vec![
            WordTiming {
                token_index: 0,
                start: Ms(50),
                end: Ms(400),
                source: TimingSource::ForcedAlign,
            },
            WordTiming {
                token_index: 1,
                start: Ms(550),
                end: Ms(900),
                source: TimingSource::ForcedAlign,
            },
        ];
        let list = SegmentList::new(vec![s], Ms(1000))?;
        let (split_list, _) = list.split(SegmentId::from_u128(1), Ms(500), &mut ids)?;
        assert_eq!(split_list.as_slice()[0].text, "hello");
        assert_eq!(split_list.as_slice()[1].text, "world");
        assert!(!split_list.as_slice()[1].needs_text);
        Ok(())
    }

    #[test]
    fn merge_insert_delete_move_and_replace() -> Result<(), ModelError> {
        let mut ids = SeqIdSource::new(300);
        let mut s1 = seg(1, 0, 400, "hello");
        s1.speaker = Some("A".to_string());
        s1.selected = false;
        let mut s2 = seg(2, 500, 900, "world");
        s2.speaker = Some("B".to_string());
        s2.selected = true;

        let list = SegmentList::new(vec![s1, s2], Ms(2000))?;
        let (merged, op_m) = list.merge_next(SegmentId::from_u128(1), &mut ids)?;
        assert_eq!(merged.as_slice().len(), 1);
        assert_eq!(merged.as_slice()[0].text, "hello world");
        assert_eq!(merged.as_slice()[0].speaker.as_deref(), Some("A"));
        assert!(merged.as_slice()[0].selected);
        assert_eq!(merged.undo(&op_m)?, list);

        let (inserted, op_i) = merged.insert(seg(3, 1000, 1500, "next"))?;
        assert_eq!(inserted.as_slice().len(), 2);
        assert_eq!(inserted.undo(&op_i)?, merged);

        let (moved, op_mv) = inserted.move_end(SegmentId::from_u128(3), Ms(1600))?;
        assert_eq!(moved.as_slice()[1].end, Ms(1600));
        assert_eq!(moved.undo(&op_mv)?, inserted);

        let (moved_start, op_start) = moved.move_start(SegmentId::from_u128(3), Ms(1100))?;
        assert_eq!(moved_start.as_slice()[1].start, Ms(1100));
        assert_eq!(moved_start.undo(&op_start)?, moved);

        let (deleted, op_d) = moved_start.delete(SegmentId::from_u128(3))?;
        assert_eq!(deleted.as_slice().len(), 1);
        assert_eq!(deleted.undo(&op_d)?, moved_start);

        let (replaced, op_r) =
            moved_start.replace_range(Ms(1000), Ms(1700), vec![seg(4, 1050, 1400, "replaced")])?;
        assert_eq!(replaced.as_slice()[1].text, "replaced");
        assert_eq!(replaced.undo(&op_r)?, moved_start);
        Ok(())
    }
}
