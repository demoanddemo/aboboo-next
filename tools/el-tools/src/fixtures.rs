//! Deterministic synthetic audio fixture generator (`TESTING §3`).

use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors produced during synthetic fixture generation.
#[derive(Debug, Error)]
pub enum FixtureError {
    /// Filesystem I/O error.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// WAV encoding error.
    #[error("wav error: {0}")]
    Wav(#[from] hound::Error),
    /// JSON serialization error.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Invalid generation parameters.
    #[error("invalid sample rate: {0}")]
    InvalidSampleRate(u32),
}

/// Metadata sidecar written next to each generated WAV file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixtureMetadata {
    /// File name of the generated WAV asset.
    pub file_name: String,
    /// Signal category (`sine`, `noise_bursts`, `silence_intervals`, `noisy_pauses`, `stepped_volume`, `chirp`).
    pub kind: String,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Total duration in milliseconds.
    pub duration_ms: u64,
    /// Deterministic PRNG seed used.
    pub seed: u64,
    /// Expected active/silent segments or signal stages.
    pub regions: Vec<SignalRegion>,
}

/// A labeled time region within a synthetic fixture.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalRegion {
    /// Start timestamp in milliseconds.
    pub start_ms: u64,
    /// End timestamp in milliseconds.
    pub end_ms: u64,
    /// Region label (e.g. `"tone"`, `"silence"`, `"white_noise"`, `"pink_noise"`).
    pub label: String,
    /// Optional amplitude or frequency note.
    pub detail: String,
}

/// Deterministic 64-bit PRNG (`SplitMix64`) so CI fixtures are bit-identical across platforms.
struct Rng(u64);

impl Rng {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a uniform sample in `[-1.0, 1.0)`.
    fn next_bipolar(&mut self) -> f64 {
        // Use top 53 bits for exact IEEE-754 mantissa precision.
        let bits = self.next_u64() >> 11;
        #[allow(clippy::cast_precision_loss)]
        let unit = (bits as f64) / ((1_u64 << 53) as f64);
        unit * 2.0 - 1.0
    }
}

/// Paul Kellet's refined pink-noise filter state.
#[derive(Default)]
struct PinkFilter {
    b0: f64,
    b1: f64,
    b2: f64,
    b3: f64,
    b4: f64,
    b5: f64,
    b6: f64,
}

impl PinkFilter {
    fn step(&mut self, white: f64) -> f64 {
        self.b0 = 0.99886 * self.b0 + white * 0.055_517_9;
        self.b1 = 0.99332 * self.b1 + white * 0.075_075_9;
        self.b2 = 0.96900 * self.b2 + white * 0.153_852_0;
        self.b3 = 0.86650 * self.b3 + white * 0.310_485_6;
        self.b4 = 0.55000 * self.b4 + white * 0.532_952_2;
        self.b5 = -0.7616 * self.b5 - white * 0.016_898_0;
        let pink =
            self.b0 + self.b1 + self.b2 + self.b3 + self.b4 + self.b5 + self.b6 + white * 0.5362;
        self.b6 = white * 0.115_926;
        (pink * 0.11).clamp(-1.0, 1.0)
    }
}

/// Generates all 6 synthetic audio fixtures and JSON sidecars into `out_dir`.
///
/// Returns the list of generated WAV file paths.
///
/// # Errors
///
/// Returns [`FixtureError`] if `sample_rate` is zero or writing any WAV/JSON file fails.
pub fn generate_all(
    out_dir: &Path,
    seed: u64,
    sample_rate: u32,
) -> Result<Vec<PathBuf>, FixtureError> {
    if sample_rate == 0 {
        return Err(FixtureError::InvalidSampleRate(sample_rate));
    }
    fs::create_dir_all(out_dir)?;

    Ok(vec![
        write_sine(out_dir, seed, sample_rate)?,
        write_noise_bursts(out_dir, seed.wrapping_add(1), sample_rate)?,
        write_silence_intervals(out_dir, seed.wrapping_add(2), sample_rate)?,
        write_noisy_pauses(out_dir, seed.wrapping_add(3), sample_rate)?,
        write_stepped_volume(out_dir, seed.wrapping_add(4), sample_rate)?,
        write_chirp(out_dir, seed.wrapping_add(5), sample_rate)?,
    ])
}

fn samples_for_ms(sample_rate: u32, ms: u64) -> usize {
    let frames = (u64::from(sample_rate) * ms) / 1000;
    usize::try_from(frames).unwrap_or(usize::MAX)
}

fn write_wav_and_meta(
    out_dir: &Path,
    stem: &str,
    sample_rate: u32,
    samples: &[f64],
    meta: &FixtureMetadata,
) -> Result<PathBuf, FixtureError> {
    let wav_path = out_dir.join(format!("{stem}.wav"));
    let json_path = out_dir.join(format!("{stem}.json"));

    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(&wav_path, spec)?;
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        #[allow(clippy::cast_possible_truncation)]
        let pcm = (clamped * f64::from(i16::MAX)).round() as i16;
        writer.write_sample(pcm)?;
    }
    writer.finalize()?;

    let json = serde_json::to_string_pretty(meta)?;
    fs::write(json_path, json)?;
    Ok(wav_path)
}

fn push_sine(samples: &mut Vec<f64>, sample_rate: u32, ms: u64, freq_hz: f64, amp: f64) {
    let count = samples_for_ms(sample_rate, ms);
    let sr = f64::from(sample_rate);
    for i in 0..count {
        #[allow(clippy::cast_precision_loss)]
        let t = (i as f64) / sr;
        samples.push(amp * (2.0 * PI * freq_hz * t).sin());
    }
}

fn push_silence(samples: &mut Vec<f64>, sample_rate: u32, ms: u64) {
    let count = samples_for_ms(sample_rate, ms);
    samples.resize(samples.len() + count, 0.0);
}

fn write_sine(out_dir: &Path, seed: u64, sample_rate: u32) -> Result<PathBuf, FixtureError> {
    let mut samples = Vec::new();
    push_sine(&mut samples, sample_rate, 2000, 440.0, 0.5);
    let stem = "sine_440hz_2000ms";
    let meta = FixtureMetadata {
        file_name: format!("{stem}.wav"),
        kind: "sine".to_string(),
        sample_rate,
        duration_ms: 2000,
        seed,
        regions: vec![SignalRegion {
            start_ms: 0,
            end_ms: 2000,
            label: "tone".to_string(),
            detail: "440 Hz sine, amp 0.5".to_string(),
        }],
    };
    write_wav_and_meta(out_dir, stem, sample_rate, &samples, &meta)
}

fn write_noise_bursts(
    out_dir: &Path,
    seed: u64,
    sample_rate: u32,
) -> Result<PathBuf, FixtureError> {
    let mut rng = Rng::new(seed);
    let mut pink = PinkFilter::default();
    let mut samples = Vec::new();

    let burst_len = samples_for_ms(sample_rate, 500);
    for _ in 0..burst_len {
        samples.push(0.4 * rng.next_bipolar());
    }
    push_silence(&mut samples, sample_rate, 500);
    for _ in 0..burst_len {
        samples.push(0.5 * pink.step(rng.next_bipolar()));
    }
    push_silence(&mut samples, sample_rate, 500);

    let stem = "noise_bursts_white_pink";
    let meta = FixtureMetadata {
        file_name: format!("{stem}.wav"),
        kind: "noise_bursts".to_string(),
        sample_rate,
        duration_ms: 2000,
        seed,
        regions: vec![
            SignalRegion {
                start_ms: 0,
                end_ms: 500,
                label: "white_noise".to_string(),
                detail: "amp 0.4".to_string(),
            },
            SignalRegion {
                start_ms: 500,
                end_ms: 1000,
                label: "silence".to_string(),
                detail: "0.0".to_string(),
            },
            SignalRegion {
                start_ms: 1000,
                end_ms: 1500,
                label: "pink_noise".to_string(),
                detail: "amp 0.5".to_string(),
            },
            SignalRegion {
                start_ms: 1500,
                end_ms: 2000,
                label: "silence".to_string(),
                detail: "0.0".to_string(),
            },
        ],
    };
    write_wav_and_meta(out_dir, stem, sample_rate, &samples, &meta)
}

fn write_silence_intervals(
    out_dir: &Path,
    seed: u64,
    sample_rate: u32,
) -> Result<PathBuf, FixtureError> {
    let mut samples = Vec::new();
    push_sine(&mut samples, sample_rate, 800, 440.0, 0.5);
    push_silence(&mut samples, sample_rate, 1000);
    push_sine(&mut samples, sample_rate, 800, 440.0, 0.5);
    push_silence(&mut samples, sample_rate, 200);
    push_sine(&mut samples, sample_rate, 800, 440.0, 0.5);
    push_silence(&mut samples, sample_rate, 500);
    push_sine(&mut samples, sample_rate, 800, 440.0, 0.5);

    let stem = "silence_intervals_1000_200_500ms";
    let meta = FixtureMetadata {
        file_name: format!("{stem}.wav"),
        kind: "silence_intervals".to_string(),
        sample_rate,
        duration_ms: 4900,
        seed,
        regions: vec![
            SignalRegion {
                start_ms: 0,
                end_ms: 800,
                label: "tone".to_string(),
                detail: "440 Hz".to_string(),
            },
            SignalRegion {
                start_ms: 800,
                end_ms: 1800,
                label: "silence".to_string(),
                detail: "1000 ms pause".to_string(),
            },
            SignalRegion {
                start_ms: 1800,
                end_ms: 2600,
                label: "tone".to_string(),
                detail: "440 Hz".to_string(),
            },
            SignalRegion {
                start_ms: 2600,
                end_ms: 2800,
                label: "silence".to_string(),
                detail: "200 ms intra-sentence pause".to_string(),
            },
            SignalRegion {
                start_ms: 2800,
                end_ms: 3600,
                label: "tone".to_string(),
                detail: "440 Hz".to_string(),
            },
            SignalRegion {
                start_ms: 3600,
                end_ms: 4100,
                label: "silence".to_string(),
                detail: "500 ms pause".to_string(),
            },
            SignalRegion {
                start_ms: 4100,
                end_ms: 4900,
                label: "tone".to_string(),
                detail: "440 Hz".to_string(),
            },
        ],
    };
    write_wav_and_meta(out_dir, stem, sample_rate, &samples, &meta)
}

fn write_noisy_pauses(
    out_dir: &Path,
    seed: u64,
    sample_rate: u32,
) -> Result<PathBuf, FixtureError> {
    let mut rng = Rng::new(seed);
    let mut samples = Vec::new();

    // Tone 1000ms + noisy pause 1000ms + tone 1000ms (noise floor amp 0.05 vs tone 0.5 => ~20 dB SNR).
    let sr = f64::from(sample_rate);
    let seg_len = samples_for_ms(sample_rate, 1000);
    for i in 0..seg_len {
        #[allow(clippy::cast_precision_loss)]
        let t = (i as f64) / sr;
        samples.push(0.5 * (2.0 * PI * 440.0 * t).sin() + 0.02 * rng.next_bipolar());
    }
    for _ in 0..seg_len {
        samples.push(0.05 * rng.next_bipolar());
    }
    for i in 0..seg_len {
        #[allow(clippy::cast_precision_loss)]
        let t = (i as f64) / sr;
        samples.push(0.5 * (2.0 * PI * 440.0 * t).sin() + 0.02 * rng.next_bipolar());
    }

    let stem = "noisy_pauses_snr20db";
    let meta = FixtureMetadata {
        file_name: format!("{stem}.wav"),
        kind: "noisy_pauses".to_string(),
        sample_rate,
        duration_ms: 3000,
        seed,
        regions: vec![
            SignalRegion {
                start_ms: 0,
                end_ms: 1000,
                label: "tone_with_noise".to_string(),
                detail: "440 Hz amp 0.5 + noise 0.02".to_string(),
            },
            SignalRegion {
                start_ms: 1000,
                end_ms: 2000,
                label: "noisy_pause".to_string(),
                detail: "noise floor amp 0.05".to_string(),
            },
            SignalRegion {
                start_ms: 2000,
                end_ms: 3000,
                label: "tone_with_noise".to_string(),
                detail: "440 Hz amp 0.5 + noise 0.02".to_string(),
            },
        ],
    };
    write_wav_and_meta(out_dir, stem, sample_rate, &samples, &meta)
}

fn write_stepped_volume(
    out_dir: &Path,
    seed: u64,
    sample_rate: u32,
) -> Result<PathBuf, FixtureError> {
    let levels_db = [-24.0_f64, -12.0, -6.0, -3.0];
    let mut samples = Vec::new();
    let mut regions = Vec::new();

    for (idx, db) in levels_db.iter().enumerate() {
        let amp = 10.0_f64.powf(db / 20.0);
        push_sine(&mut samples, sample_rate, 500, 440.0, amp);
        let start_ms = u64::try_from(idx).unwrap_or(0) * 500;
        regions.push(SignalRegion {
            start_ms,
            end_ms: start_ms + 500,
            label: "step".to_string(),
            detail: format!("{db:.0} dBFS"),
        });
    }

    let stem = "stepped_volume";
    let meta = FixtureMetadata {
        file_name: format!("{stem}.wav"),
        kind: "stepped_volume".to_string(),
        sample_rate,
        duration_ms: 2000,
        seed,
        regions,
    };
    write_wav_and_meta(out_dir, stem, sample_rate, &samples, &meta)
}

fn write_chirp(out_dir: &Path, seed: u64, sample_rate: u32) -> Result<PathBuf, FixtureError> {
    let duration_ms = 2000_u64;
    let count = samples_for_ms(sample_rate, duration_ms);
    let sr = f64::from(sample_rate);
    let total_secs = 2.0_f64;
    let f0 = 200.0_f64;
    let f1 = 4000.0_f64;

    let mut samples = Vec::with_capacity(count);
    for i in 0..count {
        #[allow(clippy::cast_precision_loss)]
        let t = (i as f64) / sr;
        let phase = 2.0 * PI * (f0 * t + 0.5 * ((f1 - f0) / total_secs) * t * t);
        samples.push(0.5 * phase.sin());
    }

    let stem = "chirp_200_to_4000hz_2000ms";
    let meta = FixtureMetadata {
        file_name: format!("{stem}.wav"),
        kind: "chirp".to_string(),
        sample_rate,
        duration_ms,
        seed,
        regions: vec![SignalRegion {
            start_ms: 0,
            end_ms: duration_ms,
            label: "linear_chirp".to_string(),
            detail: "200 Hz -> 4000 Hz, amp 0.5".to_string(),
        }],
    };
    write_wav_and_meta(out_dir, stem, sample_rate, &samples, &meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn generates_all_six_fixtures_deterministically() -> Result<(), FixtureError> {
        let dir1 = tempdir()?;
        let dir2 = tempdir()?;

        let files1 = generate_all(dir1.path(), 42, 44_100)?;
        let files2 = generate_all(dir2.path(), 42, 44_100)?;

        assert_eq!(files1.len(), 6);
        assert_eq!(files2.len(), 6);

        for (p1, p2) in files1.iter().zip(files2.iter()) {
            let b1 = fs::read(p1)?;
            let b2 = fs::read(p2)?;
            assert_eq!(b1, b2, "fixture {:?} must be deterministic", p1.file_name());
            assert!(p1.with_extension("json").exists());
        }
        Ok(())
    }
}
