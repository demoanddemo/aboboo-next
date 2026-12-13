//! Speaking practice recording persistence and Tier B prosody scoring (`SPEC-ORL`, `T-602`).

use el_dictation::{estimate_word_timings, tokenize, TokenKind};
use el_dsp::{downsample_to_16khz_mono, ANALYSIS_SAMPLE_RATE_HZ};
use el_engine::PcmCacheReader;
use el_model::{Ms, SampleRate, Segment};
use el_scoring::score_prosody;
use el_storage::Storage;
use hound::{SampleFormat, WavSpec, WavWriter};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use ulid::Ulid;

use crate::AppServiceError;

/// Summary returned after scoring a user speaking recording (`T-602`, `T-603`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakingScoreSummary {
    /// Saved recording ULID.
    pub recording_id: String,
    /// Path to saved WAV recording.
    pub recording_path: String,
    /// Overall score (`0..=100`).
    pub overall: f32,
    /// Intonation score (`0..=100`).
    pub intonation: f32,
    /// Fluency score (`0..=100`).
    pub fluency: f32,
    /// Volume score (`0..=100`).
    pub volume: f32,
    /// Completeness score (`0..=100`).
    pub completeness: f32,
    /// Reference F0 contour (Hz, 10 ms hop).
    pub ref_f0: Vec<Option<f32>>,
    /// User F0 contour (Hz, 10 ms hop).
    pub user_f0: Vec<Option<f32>>,
    /// Downsampled reference amplitude envelope (`0.0..=1.0`, ~120 bins).
    pub ref_wave: Vec<f32>,
    /// Downsampled user recording amplitude envelope (`0.0..=1.0`, ~120 bins).
    pub user_wave: Vec<f32>,
}

/// Computes a normalized signed `[min, max]` peak-pair waveform (`-1.0..=1.0`, `2 * bins` values).
pub fn downsample_envelope(samples: &[f32], bins: usize) -> Vec<f32> {
    if samples.is_empty() || bins == 0 {
        return Vec::new();
    }
    let len = samples.len();
    let mut out = Vec::with_capacity(bins * 2);
    let mut max_abs = 0.0_f32;
    for b in 0..bins {
        let start = b * len / bins;
        let end = ((b + 1) * len / bins).max(start + 1).min(len);
        let mut lo = 0.0_f32;
        let mut hi = 0.0_f32;
        for &s in &samples[start..end] {
            if s < lo {
                lo = s;
            }
            if s > hi {
                hi = s;
            }
        }
        max_abs = max_abs.max(lo.abs()).max(hi.abs());
        out.push(lo);
        out.push(hi);
    }
    if max_abs > 1e-6 {
        for v in &mut out {
            *v /= max_abs;
        }
    }
    out
}

/// Returns word timings for `segment` (explicit timings if present, else proportional estimates).
pub fn segment_words(segment: &Segment) -> Vec<(String, Ms, Ms)> {
    if segment.text.trim().is_empty() {
        return Vec::new();
    }
    let tokens = tokenize(&segment.text, "en");
    let timings = if segment.words.is_empty() {
        estimate_word_timings(segment.start, segment.end, &tokens)
    } else {
        segment.words.clone()
    };
    timings
        .into_iter()
        .filter_map(|wt| {
            let idx = usize::try_from(wt.token_index).ok()?;
            let tok = tokens.get(idx)?;
            if tok.kind == TokenKind::Punct {
                return None;
            }
            Some((tok.text.clone(), wt.start, wt.end))
        })
        .collect()
}

/// Resamples mono `f32` audio from `src_rate` Hz to 16 kHz mono `f32`.
pub fn resample_f32_to_16khz(samples: &[f32], src_rate: u32) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == ANALYSIS_SAMPLE_RATE_HZ {
        return samples.to_vec();
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let out_len = ((samples.len() as f64) * f64::from(ANALYSIS_SAMPLE_RATE_HZ)
        / f64::from(src_rate))
    .floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let idx = ((i as f64) * f64::from(src_rate) / f64::from(ANALYSIS_SAMPLE_RATE_HZ)).floor()
            as usize;
        out.push(samples[idx.min(samples.len() - 1)]);
    }
    out
}

/// Extracts 16 kHz mono `f32` audio for `[seg_start, seg_end)` from `pcm_path`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if reading the PCM cache fails.
pub fn extract_ref_16k(
    pcm_path: &Path,
    seg_start: Ms,
    seg_end: Ms,
) -> Result<Vec<f32>, AppServiceError> {
    let reader = PcmCacheReader::open(pcm_path)?;
    let hdr = reader.header();
    let sr = SampleRate(hdr.sample_rate);
    let ch = usize::from(hdr.channels.max(1));
    let start_frame = seg_start.to_frames(sr).0;
    let end_frame = seg_end.to_frames(sr).0;
    let frame_count = usize::try_from(end_frame.saturating_sub(start_frame)).unwrap_or(0);
    let mut ref_pcm = vec![0_i16; frame_count * ch];
    reader.read_frames(start_frame, &mut ref_pcm);
    Ok(downsample_to_16khz_mono(
        &ref_pcm,
        hdr.sample_rate,
        hdr.channels,
    ))
}

/// Extracts a normalized amplitude envelope (`0.0..=1.0`) for `[seg_start, seg_end)`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if reading the PCM cache fails.
pub fn extract_segment_wave(
    pcm_path: &Path,
    seg_start: Ms,
    seg_end: Ms,
    bins: usize,
) -> Result<Vec<f32>, AppServiceError> {
    let ref_16k = extract_ref_16k(pcm_path, seg_start, seg_end)?;
    Ok(downsample_envelope(&ref_16k, bins))
}

/// Saves `rec_samples` to `<data_dir>/recordings/`, scores it against `[seg_start, seg_end)`,
/// and persists `recording` + `speaking_score` rows in `user.db`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if file writing, PCM reading, or SQLite insert fails.
#[allow(clippy::too_many_arguments)]
pub fn save_and_score_recording(
    storage: &Storage,
    data_dir: &Path,
    workspace_id: &str,
    segment_id: &str,
    pcm_path: &Path,
    seg_start: Ms,
    seg_end: Ms,
    rec_rate: u32,
    rec_samples: &[f32],
) -> Result<SpeakingScoreSummary, AppServiceError> {
    let rec_dir = data_dir.join("recordings");
    fs::create_dir_all(&rec_dir)?;
    let rec_id = Ulid::new().to_string();
    let rec_path = rec_dir.join(format!("{rec_id}.wav"));

    let spec = WavSpec {
        channels: 1,
        sample_rate: rec_rate.max(8_000),
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(&rec_path, spec)
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    for &s in rec_samples {
        #[allow(clippy::cast_possible_truncation)]
        let pcm = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        writer
            .write_sample(pcm)
            .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    }
    writer
        .finalize()
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;

    // Extract reference segment PCM and downsample to 16 kHz.
    let ref_16k = extract_ref_16k(pcm_path, seg_start, seg_end)?;
    let usr_16k = resample_f32_to_16khz(rec_samples, rec_rate);
    let ref_wave = downsample_envelope(&ref_16k, 240);
    let user_wave = downsample_envelope(&usr_16k, 240);

    let report = score_prosody(&ref_16k, &usr_16k, ANALYSIS_SAMPLE_RATE_HZ);

    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let rec_duration_ms =
        ((rec_samples.len() as f64) * 1000.0 / f64::from(rec_rate.max(1))).round() as i64;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let rec_path_str = rec_path.to_string_lossy().to_string();

    storage.conn().execute(
        "INSERT INTO recording (id, workspace_id, segment_id, path, duration_ms, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            rec_id,
            workspace_id,
            segment_id,
            rec_path_str,
            rec_duration_ms,
            now
        ],
    )?;

    storage.conn().execute(
        "INSERT INTO speaking_score (recording_id, engine, overall, pron, intonation, fluency, volume, completeness, detail_json)
         VALUES (?1, 'prosody', ?2, ?3, ?4, ?5, ?6, ?7, '{}')",
        params![
            rec_id,
            f64::from(report.overall),
            f64::from(report.overall),
            f64::from(report.intonation),
            f64::from(report.fluency),
            f64::from(report.volume),
            f64::from(report.completeness),
        ],
    )?;

    Ok(SpeakingScoreSummary {
        recording_id: rec_id,
        recording_path: rec_path_str,
        overall: report.overall,
        intonation: report.intonation,
        fluency: report.fluency,
        volume: report.volume,
        completeness: report.completeness,
        ref_f0: report.ref_f0,
        user_f0: report.user_f0,
        ref_wave,
        user_wave,
    })
}
