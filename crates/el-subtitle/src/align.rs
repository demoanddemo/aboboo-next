//! Time-overlap (`IoU`) alignment for translations and retained segmentation (`SUB-022`, `SUB-023`).

use el_model::{Ms, Segment};
use serde::{Deserialize, Serialize};

use crate::lrc::Cue;

/// Default minimum Intersection-over-Union threshold for translation alignment (`SUB-023`).
pub const DEFAULT_MIN_IOU: f32 = 0.3;

/// Report produced when aligning translation cues against existing segments (`SUB-023`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationAlignReport {
    /// Number of cues matched to at least one segment.
    pub matched_cues: usize,
    /// Cues whose maximum `IoU` with any segment was below `min_iou`.
    pub unmatched_cues: Vec<Cue>,
}

/// Computes Intersection-over-Union (`IoU`) between two half-open intervals `[a_start, a_end)` and `[b_start, b_end)`.
pub fn compute_iou(a_start: Ms, a_end: Ms, b_start: Ms, b_end: Ms) -> f32 {
    let inter_start = a_start.0.max(b_start.0);
    let inter_end = a_end.0.min(b_end.0);
    if inter_end <= inter_start {
        return 0.0;
    }
    let union_start = a_start.0.min(b_start.0);
    let union_end = a_end.0.max(b_end.0);
    let union_len = union_end - union_start;
    if union_len <= 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    {
        ((inter_end - inter_start) as f32) / (union_len as f32)
    }
}

/// Aligns translation `cues` to `segments` by maximum time `IoU >= min_iou` (`SUB-023`, `AT-SUB-010`).
pub fn align_translations(
    segments: &mut [Segment],
    cues: &[Cue],
    min_iou: f32,
) -> TranslationAlignReport {
    let mut per_seg: Vec<Vec<&str>> = vec![Vec::new(); segments.len()];
    let mut matched_cues = 0_usize;
    let mut unmatched_cues = Vec::new();

    for cue in cues {
        let mut best_idx: Option<usize> = None;
        let mut best_iou = 0.0_f32;
        for (idx, seg) in segments.iter().enumerate() {
            let iou = compute_iou(seg.start, seg.end, cue.start, cue.end);
            if iou >= min_iou && iou > best_iou {
                best_iou = iou;
                best_idx = Some(idx);
            }
        }

        if let Some(idx) = best_idx {
            per_seg[idx].push(cue.text.as_str());
            matched_cues += 1;
        } else {
            unmatched_cues.push(cue.clone());
        }
    }

    for (seg, lines) in segments.iter_mut().zip(per_seg) {
        if !lines.is_empty() {
            seg.translation = lines.join("\n");
        }
    }

    TranslationAlignReport {
        matched_cues,
        unmatched_cues,
    }
}

/// Fills original `text` into existing `segments` by time overlap without changing breakpoints (`SUB-022(b)`).
pub fn fill_text_by_overlap(segments: &mut [Segment], cues: &[Cue]) -> TranslationAlignReport {
    let mut per_seg: Vec<Vec<&str>> = vec![Vec::new(); segments.len()];
    let mut matched_cues = 0_usize;
    let mut unmatched_cues = Vec::new();

    for cue in cues {
        let mut best_idx: Option<usize> = None;
        let mut best_overlap = 0_i64;
        for (idx, seg) in segments.iter().enumerate() {
            let overlap = (seg.end.0.min(cue.end.0) - seg.start.0.max(cue.start.0)).max(0);
            if overlap > best_overlap {
                best_overlap = overlap;
                best_idx = Some(idx);
            }
        }

        if let Some(idx) = best_idx {
            per_seg[idx].push(cue.text.as_str());
            matched_cues += 1;
        } else {
            unmatched_cues.push(cue.clone());
        }
    }

    for (seg, lines) in segments.iter_mut().zip(per_seg) {
        if !lines.is_empty() {
            seg.text = lines.join(" ");
            seg.needs_text = false;
        }
    }

    TranslationAlignReport {
        matched_cues,
        unmatched_cues,
    }
}
