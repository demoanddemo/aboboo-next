//! Deterministic VAD / pause-based smart segmentation (`SPEC-SEG §1.1–1.4`).

use el_model::{Ms, MIN_SEGMENT_DURATION};

/// Sample rate expected by [`auto_segment`].
pub const ANALYSIS_SAMPLE_RATE_HZ: u32 = 16_000;
const FRAME_MS: usize = 10;
const SAMPLES_PER_FRAME: usize = (ANALYSIS_SAMPLE_RATE_HZ as usize * FRAME_MS) / 1000; // 160
const MAX_BURST_FRAMES: usize = 6; // 60 ms
const TRIM_PRE_PAD_MS: i64 = 80;
const TRIM_POST_PAD_MS: i64 = 120;

/// User-facing smart segmentation parameters (`SPEC-SEG §1.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentationParams {
    /// Amplitude threshold on `i16` scale (`500..=15000`).
    pub noise_threshold: u16,
    /// Minimum pause duration to split (`10..=6000` ms).
    pub min_pause_ms: u32,
    /// Minimum segment duration before merging (`150..=20000` ms).
    pub min_segment_ms: u32,
    /// Maximum short noise bursts (`<= 60 ms`) tolerated inside one pause (`0..=20`).
    pub allowed_noise_bursts: u32,
    /// Trim leading/trailing silence around each segment.
    pub trim_silence: bool,
}

impl Default for SegmentationParams {
    fn default() -> Self {
        Self::standard()
    }
}

impl SegmentationParams {
    /// Clamps all fields to their valid specification bounds (`SPEC-SEG §1.1`).
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            noise_threshold: self.noise_threshold.clamp(500, 15_000),
            min_pause_ms: self.min_pause_ms.clamp(10, 6_000),
            min_segment_ms: self.min_segment_ms.clamp(150, 20_000),
            allowed_noise_bursts: self.allowed_noise_bursts.clamp(0, 20),
            trim_silence: self.trim_silence,
        }
    }

    /// Standard preset (default, `SPEC-SEG §1.4`).
    pub const fn standard() -> Self {
        Self {
            noise_threshold: 2000,
            min_pause_ms: 400,
            min_segment_ms: 1200,
            allowed_noise_bursts: 2,
            trim_silence: true,
        }
    }

    /// Slow & clear speech (VOA Slow, textbooks).
    pub const fn slow_clear() -> Self {
        Self {
            noise_threshold: 1500,
            min_pause_ms: 600,
            min_segment_ms: 1500,
            allowed_noise_bursts: 2,
            trim_silence: true,
        }
    }

    /// Fast dialogue.
    pub const fn fast_dialogue() -> Self {
        Self {
            noise_threshold: 2500,
            min_pause_ms: 250,
            min_segment_ms: 800,
            allowed_noise_bursts: 3,
            trim_silence: true,
        }
    }

    /// Noisy recording.
    pub const fn noisy_recording() -> Self {
        Self {
            noise_threshold: 5000,
            min_pause_ms: 450,
            min_segment_ms: 1200,
            allowed_noise_bursts: 6,
            trim_silence: true,
        }
    }

    /// Movie dialogue.
    pub const fn movie_dialogue() -> Self {
        Self {
            noise_threshold: 3500,
            min_pause_ms: 300,
            min_segment_ms: 700,
            allowed_noise_bursts: 4,
            trim_silence: false,
        }
    }

    /// Podcast / long sentences.
    pub const fn podcast() -> Self {
        Self {
            noise_threshold: 2000,
            min_pause_ms: 700,
            min_segment_ms: 3000,
            allowed_noise_bursts: 3,
            trim_silence: true,
        }
    }

    /// Vocabulary list.
    pub const fn word_list() -> Self {
        Self {
            noise_threshold: 1500,
            min_pause_ms: 300,
            min_segment_ms: 300,
            allowed_noise_bursts: 1,
            trim_silence: true,
        }
    }

    /// Fine-grained phrase-by-phrase segmentation.
    pub const fn fine_phrases() -> Self {
        Self {
            noise_threshold: 3000,
            min_pause_ms: 150,
            min_segment_ms: 500,
            allowed_noise_bursts: 2,
            trim_silence: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Run {
    start_frame: usize,
    end_frame: usize,
    silent: bool,
}

impl Run {
    const fn len(self) -> usize {
        self.end_frame - self.start_frame
    }

    const fn is_burst(self) -> bool {
        !self.silent && self.len() <= MAX_BURST_FRAMES
    }
}

/// Resamples interleaved `i16` PCM of any sample rate/channels into 16 kHz mono `f32` (`[-1.0, 1.0]`).
pub fn downsample_to_16khz_mono(samples: &[i16], src_rate: u32, channels: u16) -> Vec<f32> {
    let ch = usize::from(channels.max(1));
    let src_frames = samples.len() / ch;
    if src_frames == 0 || src_rate == 0 {
        return Vec::new();
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let out_frames = ((src_frames as f64) * f64::from(ANALYSIS_SAMPLE_RATE_HZ)
        / f64::from(src_rate))
    .floor() as usize;
    let mut out = Vec::with_capacity(out_frames);

    for i in 0..out_frames {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let src_f = ((i as f64) * f64::from(src_rate) / f64::from(ANALYSIS_SAMPLE_RATE_HZ)).floor()
            as usize;
        let idx = src_f.min(src_frames - 1) * ch;
        let mut sum = 0.0_f32;
        for c in 0..ch {
            sum += f32::from(samples[idx + c]) / 32_768.0;
        }
        #[allow(clippy::cast_precision_loss)]
        out.push((sum / (ch as f32)).clamp(-1.0, 1.0));
    }
    out
}

/// Deterministically segments 16 kHz mono `f32` audio into `(start, end)` `Ms` intervals (`SPEC-SEG §1.2`).
///
/// If `range` is `Some((from, to))`, only that region is segmented and all returned intervals
/// lie strictly within `[from, to)`.
pub fn auto_segment(
    samples_16khz: &[f32],
    params: SegmentationParams,
    range: Option<(Ms, Ms)>,
) -> Vec<(Ms, Ms)> {
    let params = params.clamped();
    let total_ms_u64 = (u64::try_from(samples_16khz.len()).unwrap_or(0) * 1000)
        / u64::from(ANALYSIS_SAMPLE_RATE_HZ);
    let total_ms = i64::try_from(total_ms_u64).unwrap_or(i64::MAX);

    let (range_start_ms, range_end_ms) = match range {
        Some((from, to)) => (from.0.clamp(0, total_ms), to.0.clamp(0, total_ms)),
        None => (0, total_ms),
    };
    if range_end_ms - range_start_ms < MIN_SEGMENT_DURATION.0 {
        return Vec::new();
    }

    let start_sample =
        usize::try_from((range_start_ms * i64::from(ANALYSIS_SAMPLE_RATE_HZ)) / 1000).unwrap_or(0);
    let end_sample = usize::try_from((range_end_ms * i64::from(ANALYSIS_SAMPLE_RATE_HZ)) / 1000)
        .unwrap_or(samples_16khz.len())
        .min(samples_16khz.len());

    let slice = &samples_16khz[start_sample..end_sample];
    let frame_count = slice.len() / SAMPLES_PER_FRAME;
    if frame_count == 0 {
        return Vec::new();
    }

    let threshold = f32::from(params.noise_threshold);
    let is_silent: Vec<bool> = (0..frame_count)
        .map(|f| {
            let frame = &slice[f * SAMPLES_PER_FRAME..(f + 1) * SAMPLES_PER_FRAME];
            let peak = frame.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs())) * 32_767.0;
            peak < threshold
        })
        .collect();

    let runs = build_runs(&is_silent);
    let min_pause_frames = (params.min_pause_ms as usize).div_ceil(FRAME_MS);
    let split_frames = find_split_frames(
        &runs,
        min_pause_frames,
        params.allowed_noise_bursts as usize,
    );

    // Build initial raw frame intervals between split points, skipping pure-silence/burst-only intervals.
    let mut raw: Vec<(usize, usize)> = Vec::new();
    let mut prev_split = 0_usize;
    for &sp in &split_frames {
        if sp > prev_split && has_speech_frames(&runs, prev_split, sp) {
            raw.push((prev_split, sp));
        }
        prev_split = sp;
    }
    if frame_count > prev_split && has_speech_frames(&runs, prev_split, frame_count) {
        raw.push((prev_split, frame_count));
    }

    if raw.is_empty() {
        return Vec::new();
    }

    // Merge segments shorter than `min_segment_ms` (left-to-right; last merges into previous).
    let min_seg_frames = (params.min_segment_ms as usize).div_ceil(FRAME_MS);
    let merged = merge_short_segments(raw, min_seg_frames);

    // Convert to Ms, apply optional trim_silence, and clamp to neighbors + range bounds.
    let mut out: Vec<(Ms, Ms)> = Vec::with_capacity(merged.len());
    for (idx, &(s_frame, e_frame)) in merged.iter().enumerate() {
        let mut s_ms = range_start_ms + i64::try_from(s_frame * FRAME_MS).unwrap_or(0);
        let mut e_ms = range_start_ms + i64::try_from(e_frame * FRAME_MS).unwrap_or(0);

        if params.trim_silence {
            if let Some((first_active, last_active)) = active_bounds(&is_silent, s_frame, e_frame) {
                let trimmed_s = range_start_ms
                    + i64::try_from(first_active * FRAME_MS).unwrap_or(0)
                    - TRIM_PRE_PAD_MS;
                let trimmed_e = range_start_ms
                    + i64::try_from((last_active + 1) * FRAME_MS).unwrap_or(0)
                    + TRIM_POST_PAD_MS;

                let min_bound = out.last().map_or(range_start_ms, |prev| prev.1 .0);
                let max_bound = if idx + 1 < merged.len() {
                    e_ms
                } else {
                    range_end_ms
                };
                s_ms = trimmed_s.max(min_bound).max(s_ms);
                e_ms = trimmed_e.min(max_bound).min(e_ms);
            }
        }

        s_ms = s_ms.clamp(range_start_ms, range_end_ms);
        e_ms = e_ms.clamp(range_start_ms, range_end_ms);
        if let Some(prev) = out.last() {
            s_ms = s_ms.max(prev.1 .0);
        }

        if e_ms - s_ms >= MIN_SEGMENT_DURATION.0 {
            out.push((Ms(s_ms), Ms(e_ms)));
        }
    }

    out
}

fn build_runs(is_silent: &[bool]) -> Vec<Run> {
    let mut runs = Vec::new();
    if is_silent.is_empty() {
        return runs;
    }
    let mut start = 0;
    let mut cur = is_silent[0];
    for (i, &s) in is_silent.iter().enumerate().skip(1) {
        if s != cur {
            runs.push(Run {
                start_frame: start,
                end_frame: i,
                silent: cur,
            });
            start = i;
            cur = s;
        }
    }
    runs.push(Run {
        start_frame: start,
        end_frame: is_silent.len(),
        silent: cur,
    });
    runs
}

fn find_split_frames(runs: &[Run], min_pause_frames: usize, allowed_bursts: usize) -> Vec<usize> {
    let mut splits = Vec::new();
    let mut i = 0;

    while i < runs.len() {
        if !runs[i].silent {
            i += 1;
            continue;
        }

        // Candidate pause starting at silent run `i`, absorbing up to `allowed_bursts` short bursts.
        let pause_start = runs[i].start_frame;
        let mut pause_end = runs[i].end_frame;
        let mut best_silent = runs[i];
        let mut bursts = 0_usize;
        let mut j = i + 1;

        while j + 1 < runs.len() {
            let maybe_burst = runs[j];
            let next_silent = runs[j + 1];
            if maybe_burst.is_burst() && next_silent.silent && bursts < allowed_bursts {
                bursts += 1;
                pause_end = next_silent.end_frame;
                if next_silent.len() > best_silent.len() {
                    best_silent = next_silent;
                }
                j += 2;
            } else {
                break;
            }
        }

        let total_pause_frames = pause_end - pause_start;
        if total_pause_frames >= min_pause_frames {
            let mid = best_silent.start_frame + best_silent.len() / 2;
            splits.push(mid);
        }

        i = j;
    }

    splits
}

fn has_speech_frames(runs: &[Run], start_frame: usize, end_frame: usize) -> bool {
    runs.iter().any(|r| {
        let overlap_start = r.start_frame.max(start_frame);
        let overlap_end = r.end_frame.min(end_frame);
        overlap_end > overlap_start && !r.silent && (overlap_end - overlap_start) > MAX_BURST_FRAMES
    })
}

fn merge_short_segments(raw: Vec<(usize, usize)>, min_seg_frames: usize) -> Vec<(usize, usize)> {
    let mut segs = raw;
    let mut i = 0;
    while i < segs.len() && segs.len() > 1 {
        let len = segs[i].1 - segs[i].0;
        if len < min_seg_frames {
            if i + 1 < segs.len() {
                segs[i + 1].0 = segs[i].0;
                segs.remove(i);
                continue;
            }
            // Last segment merges into the previous one.
            segs[i - 1].1 = segs[i].1;
            segs.pop();
            break;
        }
        i += 1;
    }
    segs
}

fn active_bounds(
    is_silent: &[bool],
    start_frame: usize,
    end_frame: usize,
) -> Option<(usize, usize)> {
    let slice = &is_silent[start_frame..end_frame];
    let first = slice.iter().position(|&s| !s)?;
    let last = slice.iter().rposition(|&s| !s)?;
    Some((start_frame + first, start_frame + last))
}
