//! Multi-resolution waveform peak pyramid (`ARCH §4`: 256 / 2048 / 16384 samples per bin).

/// Bin sizes (in frames) for the 3 peak resolution levels (`ARCH §4`).
pub const PEAK_LEVELS: [usize; 3] = [256, 2048, 16384];

const PEAKS_MAGIC: &[u8; 8] = b"ELPK0001";
const PEAKS_HEADER_LEN: usize = 32;

/// Minimum and maximum `i16` sample pair for a single waveform bin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeakSample {
    /// Minimum sample amplitude in the bin.
    pub min: i16,
    /// Maximum sample amplitude in the bin.
    pub max: i16,
}

/// Three-level min/max peak pyramid (`256`, `2048`, `16384` frames per bin).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PeakPyramid {
    /// Level 0 = 256, Level 1 = 2048, Level 2 = 16384 frames/bin.
    pub levels: [Vec<PeakSample>; 3],
}

/// Computes the 3-level [`PeakPyramid`] from interleaved `i16` PCM samples.
///
/// Level 0 (256 frames/bin) is computed directly from PCM; Levels 1 and 2 are
/// hierarchically reduced from the previous level (`8x` each) for cache efficiency.
pub fn compute_peaks(samples: &[i16], channels: u16) -> PeakPyramid {
    let ch = usize::from(channels.max(1));
    if samples.len() < ch {
        return PeakPyramid::default();
    }

    let level0 = compute_base_level(samples, ch, PEAK_LEVELS[0]);
    let level1 = downsample_level(&level0, 8);
    let level2 = downsample_level(&level1, 8);

    PeakPyramid {
        levels: [level0, level1, level2],
    }
}

fn compute_base_level(samples: &[i16], ch: usize, bin_frames: usize) -> Vec<PeakSample> {
    let frame_count = samples.len() / ch;
    let bin_count = frame_count.div_ceil(bin_frames);
    let mut out = Vec::with_capacity(bin_count);

    for bin_idx in 0..bin_count {
        let start_frame = bin_idx * bin_frames;
        let end_frame = ((bin_idx + 1) * bin_frames).min(frame_count);
        let mut min_v = i16::MAX;
        let mut max_v = i16::MIN;

        for f in start_frame..end_frame {
            let base = f * ch;
            for c in 0..ch {
                let s = samples[base + c];
                if s < min_v {
                    min_v = s;
                }
                if s > max_v {
                    max_v = s;
                }
            }
        }
        out.push(PeakSample {
            min: min_v,
            max: max_v,
        });
    }
    out
}

fn downsample_level(prev: &[PeakSample], factor: usize) -> Vec<PeakSample> {
    if prev.is_empty() || factor == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(prev.len().div_ceil(factor));
    for chunk in prev.chunks(factor) {
        let mut min_v = i16::MAX;
        let mut max_v = i16::MIN;
        for p in chunk {
            if p.min < min_v {
                min_v = p.min;
            }
            if p.max > max_v {
                max_v = p.max;
            }
        }
        out.push(PeakSample {
            min: min_v,
            max: max_v,
        });
    }
    out
}

/// Encodes a single peak level as little-endian `[min_i16, max_i16]` pairs
/// suitable for direct `Int16Array` consumption on the frontend.
pub fn encode_level_bytes(level: &[PeakSample]) -> Vec<u8> {
    let mut out = Vec::with_capacity(level.len() * 4);
    for p in level {
        out.extend_from_slice(&p.min.to_le_bytes());
        out.extend_from_slice(&p.max.to_le_bytes());
    }
    out
}

/// Serializes all 3 peak levels into the binary `.peaks` file format.
///
/// Header (32 bytes):
/// - `0..8`: magic `"ELPK0001"`
/// - `8..16`: `u64` count of level 0 bins
/// - `16..24`: `u64` count of level 1 bins
/// - `24..32`: `u64` count of level 2 bins
///
/// Followed sequentially by level 0, level 1, level 2 `[min_i16, max_i16]` bytes.
pub fn encode_peaks_file(pyramid: &PeakPyramid) -> Vec<u8> {
    let l0 = u64::try_from(pyramid.levels[0].len()).unwrap_or(0);
    let l1 = u64::try_from(pyramid.levels[1].len()).unwrap_or(0);
    let l2 = u64::try_from(pyramid.levels[2].len()).unwrap_or(0);

    let total_bins = pyramid.levels[0].len() + pyramid.levels[1].len() + pyramid.levels[2].len();
    let mut out = Vec::with_capacity(PEAKS_HEADER_LEN + total_bins * 4);
    out.extend_from_slice(PEAKS_MAGIC);
    out.extend_from_slice(&l0.to_le_bytes());
    out.extend_from_slice(&l1.to_le_bytes());
    out.extend_from_slice(&l2.to_le_bytes());

    for level in &pyramid.levels {
        out.extend_from_slice(&encode_level_bytes(level));
    }
    out
}

/// Extracts the raw `[min_i16, max_i16]` byte slice for `level_idx` (`0..=2`)
/// from a `.peaks` binary payload.
pub fn extract_level_bytes(file_bytes: &[u8], level_idx: usize) -> Option<&[u8]> {
    if level_idx >= 3 || file_bytes.len() < PEAKS_HEADER_LEN || &file_bytes[0..8] != PEAKS_MAGIC {
        return None;
    }

    let c0 = usize::try_from(u64::from_le_bytes(file_bytes[8..16].try_into().ok()?)).ok()?;
    let c1 = usize::try_from(u64::from_le_bytes(file_bytes[16..24].try_into().ok()?)).ok()?;
    let c2 = usize::try_from(u64::from_le_bytes(file_bytes[24..32].try_into().ok()?)).ok()?;

    let counts = [c0, c1, c2];
    let mut offset = PEAKS_HEADER_LEN;
    for (idx, &count) in counts.iter().enumerate() {
        let byte_len = count.checked_mul(4)?;
        let end = offset.checked_add(byte_len)?;
        if end > file_bytes.len() {
            return None;
        }
        if idx == level_idx {
            return Some(&file_bytes[offset..end]);
        }
        offset = end;
    }
    None
}
