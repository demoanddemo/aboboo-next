//! Speaking practice recording persistence and Tier B prosody scoring (`SPEC-ORL`, `T-602`).

use el_dictation::{estimate_word_timings, tokenize, TokenKind};
use el_dsp::{downsample_to_16khz_mono, ANALYSIS_SAMPLE_RATE_HZ};
use el_engine::PcmCacheReader;
use el_model::{Ms, SampleRate, Segment, TimingSource, WordTiming};
use el_scoring::{score_prosody, score_words, WordScore};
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
    /// Per-word & per-phoneme pronunciation scores (`T-604`, `T-605`).
    pub word_scores: Vec<WordScore>,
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

#[allow(clippy::cast_precision_loss)]
fn compute_smoothed_rms_10ms(samples_16k: &[f32]) -> Vec<f32> {
    let frame_len = 160_usize; // 10 ms at 16 kHz
    let n_frames = samples_16k.len() / frame_len;
    if n_frames == 0 {
        return Vec::new();
    }
    let rms: Vec<f32> = (0..n_frames)
        .map(|i| {
            let slice = &samples_16k[i * frame_len..(i + 1) * frame_len];
            let sum_sq: f32 = slice.iter().map(|&s| s * s).sum();
            (sum_sq / (frame_len as f32)).sqrt()
        })
        .collect();
    (0..n_frames)
        .map(|i| {
            let a = i.saturating_sub(1);
            let b = (i + 1).min(n_frames - 1);
            let count = (b - a + 1) as f32;
            rms[a..=b].iter().sum::<f32>() / count
        })
        .collect()
}

/// Runs `Wav2Vec2` CTC forced alignment for `segment` when local ASR Python/torchaudio
/// is configured, returning token-indexed [`WordTiming`]s on success.
pub fn forced_align_segment_words(
    segment: &Segment,
    samples_16k: &[f32],
    cache_dir: &Path,
) -> Option<Vec<WordTiming>> {
    if segment.text.trim().is_empty() || samples_16k.is_empty() {
        return None;
    }
    let cfg = el_asr::detect_local_asr_config().ok()?;
    let tokens = tokenize(&segment.text, "en");
    let word_items: Vec<(u32, String)> = tokens
        .into_iter()
        .enumerate()
        .filter_map(|(idx, tok)| {
            if tok.kind == TokenKind::Punct {
                return None;
            }
            let tidx = u32::try_from(idx).ok()?;
            Some((tidx, tok.text))
        })
        .collect();
    if word_items.is_empty() {
        return None;
    }

    let _ = fs::create_dir_all(cache_dir);
    let tmp_wav = cache_dir.join("word_align_16k.wav");
    let spec = WavSpec {
        channels: 1,
        sample_rate: ANALYSIS_SAMPLE_RATE_HZ,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    {
        let mut writer = WavWriter::create(&tmp_wav, spec).ok()?;
        for &s in samples_16k {
            #[allow(clippy::cast_possible_truncation)]
            let q = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            writer.write_sample(q).ok()?;
        }
        writer.finalize().ok()?;
    }

    let word_texts: Vec<String> = word_items.iter().map(|(_, w)| w.clone()).collect();
    let aligned = el_asr::align_words_wav(&tmp_wav, &word_texts, segment.start.0, &cfg).ok();
    let _ = fs::remove_file(&tmp_wav);
    let aligned = aligned?;
    if aligned.len() != word_items.len() {
        return None;
    }

    Some(
        word_items
            .into_iter()
            .zip(aligned)
            .map(|((token_index, _), (s, e))| WordTiming {
                token_index,
                start: Ms(s.clamp(segment.start.0, segment.end.0)),
                end: Ms(e.clamp(s.clamp(segment.start.0, segment.end.0), segment.end.0)),
                source: TimingSource::ForcedAlign,
            })
            .collect(),
    )
}

/// Aligns segment words to acoustic speech energy (10 ms RMS envelope) when explicit
/// word timestamps are absent, trimming leading/trailing silence, discounting internal
/// pauses, and snapping boundaries to local energy valleys.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]
pub fn align_segment_words(segment: &Segment, samples_16k: &[f32]) -> Vec<(String, Ms, Ms)> {
    if segment.text.trim().is_empty() {
        return Vec::new();
    }
    if !segment.words.is_empty() {
        return segment_words(segment);
    }

    let tokens = tokenize(&segment.text, "en");
    let word_texts: Vec<String> = tokens
        .into_iter()
        .filter(|t| t.kind != TokenKind::Punct)
        .map(|t| t.text)
        .collect();
    if word_texts.is_empty() {
        return Vec::new();
    }

    let smooth = compute_smoothed_rms_10ms(samples_16k);
    let n_frames = smooth.len();
    let min_word_frames = 6_usize; // 60 ms minimum per word
    if n_frames < word_texts.len() * min_word_frames {
        return segment_words(segment);
    }

    let peak = smooth.iter().copied().fold(0.0_f32, f32::max);
    if peak <= 1e-5 {
        return segment_words(segment);
    }
    let speech_thresh = (peak * 0.08).max(0.004);

    let Some(first_active_raw) = smooth.iter().position(|&v| v >= speech_thresh) else {
        return segment_words(segment);
    };
    let Some(last_active_raw) = smooth.iter().rposition(|&v| v >= speech_thresh) else {
        return segment_words(segment);
    };

    let first_active = first_active_raw.saturating_sub(2);
    let last_active = (last_active_raw + 3).min(n_frames - 1);
    let active_span = last_active.saturating_sub(first_active) + 1;
    if active_span < word_texts.len() * min_word_frames {
        return segment_words(segment);
    }

    if word_texts.len() == 1 {
        let s = (segment.start.0 + (first_active as i64) * 10).max(segment.start.0);
        let e = (segment.start.0 + ((last_active + 1) as i64) * 10).min(segment.end.0);
        return vec![(word_texts[0].clone(), Ms(s), Ms(e.max(s + 60)))];
    }

    // Cumulative speech-activity weights across [first_active..=last_active].
    let mut cum = Vec::with_capacity(active_span + 1);
    cum.push(0.0_f64);
    for &v in &smooth[first_active..=last_active] {
        let w = if v >= speech_thresh {
            1.0_f64
        } else {
            0.05_f64
        };
        cum.push(cum.last().copied().unwrap_or(0.0) + w);
    }
    let total_activity = cum.last().copied().unwrap_or(1.0).max(1e-6);

    let total_chars: usize = word_texts.iter().map(|w| w.chars().count().max(1)).sum();
    let total_chars_f = (total_chars.max(1)) as f64;
    let mut acc_chars = 0_usize;

    let mut boundaries = Vec::with_capacity(word_texts.len() + 1);
    boundaries.push(first_active);

    let search_radius = 12_usize; // +/- 120 ms local valley search
    for (idx, word) in word_texts.iter().enumerate() {
        if idx + 1 == word_texts.len() {
            break;
        }
        acc_chars += word.chars().count().max(1);
        let target_act = (acc_chars as f64 / total_chars_f) * total_activity;
        let rel_est = cum.partition_point(|&c| c < target_act);
        let est_frame = (first_active + rel_est).min(last_active);

        let prev_b = boundaries.last().copied().unwrap_or(first_active);
        let remaining_words = word_texts.len() - idx - 1;
        let min_b = prev_b + min_word_frames;
        let max_b = (last_active + 1).saturating_sub(remaining_words * min_word_frames);
        if min_b >= max_b {
            boundaries.push(min_b.min(last_active));
            continue;
        }

        let win_lo = est_frame.saturating_sub(search_radius).max(min_b);
        let win_hi = (est_frame + search_radius).min(max_b);

        let mut best_f = est_frame.clamp(min_b, max_b);
        let mut best_val = f32::MAX;
        for (f, &val) in smooth.iter().enumerate().take(win_hi + 1).skip(win_lo) {
            let better = val < best_val - 1e-5
                || ((val - best_val).abs() <= 1e-5
                    && f.abs_diff(est_frame) < best_f.abs_diff(est_frame));
            if better {
                best_val = val;
                best_f = f;
            }
        }
        boundaries.push(best_f);
    }
    boundaries.push(last_active + 1);

    let mut out = Vec::with_capacity(word_texts.len());
    for (idx, word) in word_texts.into_iter().enumerate() {
        let s =
            (segment.start.0 + (boundaries[idx] as i64) * 10).clamp(segment.start.0, segment.end.0);
        let e = (segment.start.0 + (boundaries[idx + 1] as i64) * 10).clamp(s, segment.end.0);
        out.push((word, Ms(s), Ms(e)));
    }
    out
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
    segment: &Segment,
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
    let aligned_words: Vec<(String, i64, i64)> = align_segment_words(segment, &ref_16k)
        .into_iter()
        .filter(|(_, s, e)| e.0 > seg_start.0 && s.0 < seg_end.0)
        .map(|(w, s, e)| (w, s.0.max(seg_start.0), e.0.min(seg_end.0)))
        .collect();
    let word_scores = score_words(
        &ref_16k,
        &usr_16k,
        ANALYSIS_SAMPLE_RATE_HZ,
        seg_start.0,
        seg_end.0,
        &aligned_words,
    );
    let detail_json = crate::focus::speaking_detail(
        &segment.text,
        &word_scores,
        seg_start == segment.start && seg_end == segment.end,
    );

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
         VALUES (?1, 'prosody', ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            rec_id,
            f64::from(report.overall),
            f64::from(report.overall),
            f64::from(report.intonation),
            f64::from(report.fluency),
            f64::from(report.volume),
            f64::from(report.completeness),
            detail_json,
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
        word_scores,
    })
}

/// Historical recording + score row for one segment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingHistoryEntry {
    /// Recording ULID.
    pub recording_id: String,
    /// Duration in ms.
    pub duration_ms: i64,
    /// Epoch creation timestamp (seconds).
    pub created_at: i64,
    /// Overall score (`0..=100`).
    pub overall: f32,
    /// Intonation score.
    pub intonation: f32,
    /// Fluency score.
    pub fluency: f32,
}

/// Lists historical speaking recordings and scores for `(workspace_id, segment_id)`.
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite query fails.
pub fn list_segment_recordings(
    storage: &Storage,
    workspace_id: &str,
    segment_id: &str,
) -> Result<Vec<RecordingHistoryEntry>, AppServiceError> {
    let mut stmt = storage.conn().prepare(
        "SELECT r.id, r.duration_ms, r.created_at,
                COALESCE(s.overall, 0), COALESCE(s.intonation, 0), COALESCE(s.fluency, 0)
         FROM recording r
         LEFT JOIN speaking_score s ON s.recording_id = r.id
         WHERE r.workspace_id = ?1 AND r.segment_id = ?2
         ORDER BY r.created_at DESC
         LIMIT 20",
    )?;
    let rows = stmt.query_map(params![workspace_id, segment_id], |r| {
        let overall: f64 = r.get(3)?;
        let intonation: f64 = r.get(4)?;
        let fluency: f64 = r.get(5)?;
        #[allow(clippy::cast_possible_truncation)]
        Ok(RecordingHistoryEntry {
            recording_id: r.get(0)?,
            duration_ms: r.get(1)?,
            created_at: r.get(2)?,
            overall: overall as f32,
            intonation: intonation as f32,
            fluency: fluency as f32,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Deletes a speaking recording from `user.db` and removes its WAV file if present.
///
/// # Errors
///
/// Returns [`AppServiceError`] if SQLite delete fails.
pub fn delete_recording_entry(
    storage: &Storage,
    recording_id: &str,
) -> Result<(), AppServiceError> {
    let path_opt: Option<String> = storage
        .conn()
        .query_row(
            "SELECT path FROM recording WHERE id = ?1",
            [recording_id],
            |r| r.get(0),
        )
        .ok();
    storage.conn().execute(
        "DELETE FROM speaking_score WHERE recording_id = ?1",
        [recording_id],
    )?;
    storage
        .conn()
        .execute("DELETE FROM recording WHERE id = ?1", [recording_id])?;
    if let Some(p) = path_opt {
        let _ = fs::remove_file(p);
    }
    Ok(())
}

/// Stitches the latest recording of each recorded segment in `segment_ids` into a single 16 kHz mono WAV.
///
/// # Errors
///
/// Returns [`AppServiceError`] if database querying, WAV reading, or output writing fails.
pub fn export_workspace_dubbing(
    storage: &Storage,
    workspace_id: &str,
    segment_ids: &[String],
    out_wav: &Path,
    gap_ms: u32,
) -> Result<usize, AppServiceError> {
    let mut combined: Vec<f32> = Vec::new();
    let gap_samples = ((u64::from(gap_ms) * u64::from(ANALYSIS_SAMPLE_RATE_HZ)) / 1000) as usize;
    let mut exported_count = 0_usize;

    for seg_id in segment_ids {
        let path_opt: Option<String> = storage
            .conn()
            .query_row(
                "SELECT path FROM recording
                 WHERE workspace_id = ?1 AND segment_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![workspace_id, seg_id],
                |r| r.get(0),
            )
            .ok();
        let Some(rec_path) = path_opt else {
            continue;
        };
        let Ok(mut reader) = hound::WavReader::open(&rec_path) else {
            continue;
        };
        let spec = reader.spec();
        let ch = usize::from(spec.channels.max(1));
        let mut mono = Vec::new();
        match spec.sample_format {
            SampleFormat::Int => {
                let raw: Vec<i16> = reader.samples::<i16>().filter_map(Result::ok).collect();
                for frame in raw.chunks_exact(ch) {
                    let sum: f32 = frame.iter().map(|&s| f32::from(s) / f32::from(i16::MAX)).sum();
                    #[allow(clippy::cast_precision_loss)]
                    mono.push(sum / (ch as f32));
                }
            }
            SampleFormat::Float => {
                let raw: Vec<f32> = reader.samples::<f32>().filter_map(Result::ok).collect();
                for frame in raw.chunks_exact(ch) {
                    let sum: f32 = frame.iter().sum();
                    #[allow(clippy::cast_precision_loss)]
                    mono.push(sum / (ch as f32));
                }
            }
        }
        if mono.is_empty() {
            continue;
        }
        let resampled = resample_f32_to_16khz(&mono, spec.sample_rate);
        if exported_count > 0 && gap_samples > 0 {
            combined.resize(combined.len() + gap_samples, 0.0_f32);
        }
        combined.extend_from_slice(&resampled);
        exported_count += 1;
    }

    if exported_count == 0 {
        return Err(AppServiceError::Io(std::io::Error::other(
            "当前素材还没有任何已保存的跟读录音",
        )));
    }

    let out_spec = WavSpec {
        channels: 1,
        sample_rate: ANALYSIS_SAMPLE_RATE_HZ,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(out_wav, out_spec)
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    for &s in &combined {
        #[allow(clippy::cast_possible_truncation)]
        let q = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        writer
            .write_sample(q)
            .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    }
    writer
        .finalize()
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    Ok(exported_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use el_model::SegmentId;

    #[test]
    fn align_segment_words_skips_silence_and_snaps_to_valleys() {
        // 3.0s segment: 500ms silence, 400ms burst ("hello"), 600ms silence, 500ms burst ("world"), 1000ms silence
        let mut samples = vec![0.0_f32; 48_000];
        for s in &mut samples[8_000..14_400] {
            *s = 0.5;
        }
        for s in &mut samples[24_000..32_000] {
            *s = 0.5;
        }
        let seg = Segment {
            id: SegmentId(Ulid::from_parts(1, 1)),
            origin: Vec::new(),
            start: Ms(1_000),
            end: Ms(4_000),
            text: "hello world".to_string(),
            translation: String::new(),
            note: String::new(),
            speaker: None,
            selected: true,
            check_text: None,
            needs_text: false,
            words: Vec::new(),
        };
        let aligned = align_segment_words(&seg, &samples);
        assert_eq!(aligned.len(), 2);
        // Word 1 ("hello") should start near 1500ms (trimmed 500ms leading silence)
        assert!(aligned[0].1 .0 >= 1_450 && aligned[0].1 .0 <= 1_550);
        // Word 2 ("world") should end near 3000ms (trimmed 1000ms trailing silence)
        assert!(aligned[1].2 .0 >= 2_950 && aligned[1].2 .0 <= 3_050);
        // Boundary between "hello" and "world" should land in the silence gap [1900ms..2500ms]
        assert!(aligned[0].2 .0 >= 1_850 && aligned[0].2 .0 <= 2_550);
        assert_eq!(aligned[0].2, aligned[1].1);
    }
}
