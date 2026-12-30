//! Pronunciation & prosody scoring engine (`SPEC-ORL §4`, `T-603`).

use el_dsp::{dtw_distance, extract_prosody};
use serde::{Deserialize, Serialize};

/// Active scoring tier (`SPEC-ORL §4.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScoringTier {
    /// Tier B: acoustic prosody + DTW without phoneme model.
    Prosody,
    /// Tier A: local CTC-GOP phoneme alignment.
    CtcGop,
    /// Tier C: cloud scoring adapter.
    Cloud,
}

/// Per-phoneme pronunciation score (`T-604`, `T-605`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhonemeScore {
    /// IPA / `ARPAbet` phoneme label.
    pub phoneme: String,
    /// Score (`0.0..=100.0`).
    pub score: f32,
}

/// Per-word pronunciation & prosody score (`T-605`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordScore {
    /// Surface word text.
    pub word: String,
    /// Word start timestamp in ms.
    pub start_ms: i64,
    /// Word end timestamp in ms.
    pub end_ms: i64,
    /// Overall word score (`0.0..=100.0`).
    pub score: f32,
    /// Local intonation match (`0.0..=100.0`).
    pub intonation: f32,
    /// Local energy / clarity match (`0.0..=100.0`).
    pub energy: f32,
    /// Per-phoneme breakdown.
    pub phonemes: Vec<PhonemeScore>,
}

/// Multi-dimensional speaking score report (`DATA-MODEL §4`, `SPEC-ORL §4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakingScoreReport {
    /// Engine tier used.
    pub engine: ScoringTier,
    /// Overall score (`0.0..=100.0`).
    pub overall: f32,
    /// Intonation match score (`0.0..=100.0`).
    pub intonation: f32,
    /// Fluency / pacing score (`0.0..=100.0`).
    pub fluency: f32,
    /// Volume / energy contour score (`0.0..=100.0`).
    pub volume: f32,
    /// Voiced completeness score (`0.0..=100.0`).
    pub completeness: f32,
    /// Reference F0 contour (Hz).
    pub ref_f0: Vec<Option<f32>>,
    /// User F0 contour (Hz).
    pub user_f0: Vec<Option<f32>>,
}

/// Evaluates user recording against reference audio (both 16 kHz mono `f32`) using Tier B prosody (`T-603`).
pub fn score_prosody(
    reference_16khz: &[f32],
    user_16khz: &[f32],
    sample_rate: u32,
) -> SpeakingScoreReport {
    let ref_feat = extract_prosody(reference_16khz, sample_rate);
    let usr_feat = extract_prosody(user_16khz, sample_rate);

    let ref_log_f0 = normalized_log_f0(&ref_feat.f0_hz);
    let usr_log_f0 = normalized_log_f0(&usr_feat.f0_hz);

    let intonation = if ref_log_f0.is_empty() || usr_log_f0.is_empty() {
        0.0
    } else {
        let (dist, _) = dtw_distance(&ref_log_f0, &usr_log_f0);
        (100.0 * (-dist * 2.5).exp()).clamp(0.0, 100.0)
    };

    let ref_voiced = ref_feat.f0_hz.iter().filter(|f| f.is_some()).count();
    let usr_voiced = usr_feat.f0_hz.iter().filter(|f| f.is_some()).count();
    #[allow(clippy::cast_precision_loss)]
    let completeness = if ref_voiced == 0 {
        0.0
    } else {
        let ratio = (usr_voiced as f32) / (ref_voiced as f32);
        (100.0 * ratio.min(1.0 / ratio.max(0.01))).clamp(0.0, 100.0)
    };

    #[allow(clippy::cast_precision_loss)]
    let fluency = if ref_feat.rms.is_empty() || usr_feat.rms.is_empty() {
        0.0
    } else {
        let len_ratio = (usr_feat.rms.len() as f32) / (ref_feat.rms.len() as f32);
        let penalty = (len_ratio - 1.0).abs();
        (100.0 * (1.0 - penalty).clamp(0.0, 1.0)).clamp(0.0, 100.0)
    };

    let (rms_dist, _) = dtw_distance(&ref_feat.rms, &usr_feat.rms);
    let volume = if rms_dist.is_finite() {
        (100.0 * (-rms_dist * 4.0).exp()).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let overall = (intonation * 0.35 + fluency * 0.25 + volume * 0.20 + completeness * 0.20)
        .clamp(0.0, 100.0);

    SpeakingScoreReport {
        engine: ScoringTier::Prosody,
        overall,
        intonation,
        fluency,
        volume,
        completeness,
        ref_f0: ref_feat.f0_hz,
        user_f0: usr_feat.f0_hz,
    }
}

fn normalized_log_f0(f0: &[Option<f32>]) -> Vec<f32> {
    let vals: Vec<f32> = f0.iter().flatten().map(|&hz| hz.max(1.0).ln()).collect();
    if vals.is_empty() {
        return vals;
    }
    #[allow(clippy::cast_precision_loss)]
    let mean = vals.iter().sum::<f32>() / (vals.len() as f32);
    vals.into_iter().map(|v| v - mean).collect()
}

/// Rule-based English G2P phoneme tokenizer for per-phoneme feedback (`T-604`, `T-605`).
pub fn word_to_phonemes(word: &str) -> Vec<String> {
    let clean: String = word
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if clean.is_empty() {
        return Vec::new();
    }
    let bytes = clean.as_bytes();
    let mut out = Vec::new();
    let mut i = 0_usize;
    while i < bytes.len() {
        let rem = &clean[i..];
        let (ph, step) = if rem.starts_with("tion") || rem.starts_with("sion") {
            ("ʃən", 4)
        } else if rem.starts_with("tch") {
            ("tʃ", 3)
        } else if rem.starts_with("igh") {
            ("aɪ", 3)
        } else if rem.starts_with("th") {
            ("θ", 2)
        } else if rem.starts_with("sh") {
            ("ʃ", 2)
        } else if rem.starts_with("ch") {
            ("tʃ", 2)
        } else if rem.starts_with("ph") {
            ("f", 2)
        } else if rem.starts_with("ng") {
            ("ŋ", 2)
        } else if rem.starts_with("wh") {
            ("w", 2)
        } else if rem.starts_with("ck") {
            ("k", 2)
        } else if rem.starts_with("kn") {
            ("n", 2)
        } else if rem.starts_with("ee") || rem.starts_with("ea") {
            ("iː", 2)
        } else if rem.starts_with("oo") {
            ("uː", 2)
        } else if rem.starts_with("ou") || rem.starts_with("ow") {
            ("aʊ", 2)
        } else if rem.starts_with("ai") || rem.starts_with("ay") {
            ("eɪ", 2)
        } else if rem.starts_with("oi") || rem.starts_with("oy") {
            ("ɔɪ", 2)
        } else if rem.starts_with("er") || rem.starts_with("ir") || rem.starts_with("ur") {
            ("ɜːr", 2)
        } else if rem.starts_with("ar") {
            ("ɑːr", 2)
        } else if rem.starts_with("or") {
            ("ɔːr", 2)
        } else {
            let p = match bytes[i] {
                b'a' => "æ",
                b'e' => "e",
                b'i' => "ɪ",
                b'o' => "ɒ",
                b'u' => "ʌ",
                b'c' | b'q' => "k",
                b'j' => "dʒ",
                b'x' => "ks",
                b'y' => "j",
                _ => &clean[i..=i],
            };
            (p, 1)
        };
        out.push(ph.to_string());
        i += step;
    }
    out
}

fn slice_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let mean_sq = samples.iter().map(|&s| s * s).sum::<f32>() / (samples.len() as f32);
    mean_sq.sqrt()
}

/// Computes per-word and per-phoneme pronunciation scores by aligning each word's time window
/// against the user's recording (`T-604`, `T-605`).
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn score_words(
    reference_16khz: &[f32],
    user_16khz: &[f32],
    sample_rate: u32,
    seg_start_ms: i64,
    seg_end_ms: i64,
    words: &[(String, i64, i64)],
) -> Vec<WordScore> {
    if words.is_empty() || reference_16khz.is_empty() {
        return Vec::new();
    }
    let seg_dur = (seg_end_ms - seg_start_ms).max(1) as f64;
    let ref_len = reference_16khz.len();
    let usr_len = user_16khz.len();
    let ref_global_rms = slice_rms(reference_16khz).max(1e-4);
    let usr_global_rms = slice_rms(user_16khz).max(1e-4);

    let mut out = Vec::with_capacity(words.len());
    for (word, w_start, w_end) in words {
        let rel_s = ((*w_start - seg_start_ms) as f64 / seg_dur).clamp(0.0, 1.0);
        let rel_e = ((*w_end - seg_start_ms) as f64 / seg_dur).clamp(rel_s, 1.0);

        let r_s = ((rel_s * (ref_len as f64)).floor() as usize).min(ref_len);
        let r_e = ((rel_e * (ref_len as f64)).ceil() as usize).clamp(r_s, ref_len);
        let u_s = ((rel_s * (usr_len as f64)).floor() as usize).min(usr_len);
        let u_e = ((rel_e * (usr_len as f64)).ceil() as usize).clamp(u_s, usr_len);

        let r_slice = &reference_16khz[r_s..r_e];
        let u_slice = &user_16khz[u_s..u_e];

        let r_rms_norm = slice_rms(r_slice) / ref_global_rms;
        let u_rms_norm = slice_rms(u_slice) / usr_global_rms;

        let (word_score, intonation, energy) = if u_slice.is_empty() || slice_rms(u_slice) < 0.004 {
            (15.0_f32, 10.0_f32, 15.0_f32)
        } else {
            let sub = score_prosody(r_slice, u_slice, sample_rate);
            let ratio = (u_rms_norm / r_rms_norm.max(0.05)).clamp(0.0, 4.0);
            let e_score = (100.0 * (1.0 - (ratio - 1.0).abs().min(1.0))).clamp(0.0, 100.0);
            let blended = (sub.overall * 0.65 + e_score * 0.35).clamp(0.0, 100.0);
            (blended, sub.intonation, e_score)
        };

        let ph_labels = word_to_phonemes(word);
        let ph_count = ph_labels.len().max(1);
        let mut phonemes = Vec::with_capacity(ph_labels.len());
        for (p_idx, ph) in ph_labels.into_iter().enumerate() {
            let reference_start = (p_idx * r_slice.len()) / ph_count;
            let reference_end = (((p_idx + 1) * r_slice.len()) / ph_count)
                .max(reference_start)
                .min(r_slice.len());
            let user_start = (p_idx * u_slice.len()) / ph_count;
            let user_end = (((p_idx + 1) * u_slice.len()) / ph_count)
                .max(user_start)
                .min(u_slice.len());
            let pr = slice_rms(&r_slice[reference_start..reference_end]) / ref_global_rms;
            let pu = slice_rms(&u_slice[user_start..user_end]) / usr_global_rms;
            let local_match = if slice_rms(&u_slice[user_start..user_end]) < 0.003 {
                20.0_f32
            } else {
                let r = (pu / pr.max(0.05)).clamp(0.0, 4.0);
                (100.0 * (1.0 - (r - 1.0).abs().min(1.0))).clamp(0.0, 100.0)
            };
            let p_score = (word_score * 0.6 + local_match * 0.4).clamp(0.0, 100.0);
            phonemes.push(PhonemeScore {
                phoneme: ph,
                score: p_score,
            });
        }

        out.push(WordScore {
            word: word.clone(),
            start_ms: *w_start,
            end_ms: *w_end,
            score: word_score,
            intonation,
            energy,
            phonemes,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn voiced_sweep(sr: u32, start_hz: f32, end_hz: f32, dur_ms: usize) -> Vec<f32> {
        let count = ((sr as usize) * dur_ms) / 1000;
        let mut phase = 0.0_f32;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            #[allow(clippy::cast_precision_loss)]
            let frac = (i as f32) / (count.max(1) as f32);
            let hz = start_hz + (end_hz - start_hz) * frac;
            #[allow(clippy::cast_precision_loss)]
            {
                phase += (2.0 * PI * hz) / (sr as f32);
            }
            out.push(0.4 * phase.sin());
        }
        out
    }

    #[test]
    fn prosody_scoring_is_monotonic_self_vs_shifted_vs_noise() {
        let sr = 16_000_u32;
        let reference = voiced_sweep(sr, 150.0, 260.0, 1000);
        let shifted = voiced_sweep(sr, 220.0, 140.0, 1200);
        let silence = vec![0.0_f32; 16_000];

        let self_score = score_prosody(&reference, &reference, sr);
        let shifted_score = score_prosody(&reference, &shifted, sr);
        let silent_score = score_prosody(&reference, &silence, sr);

        assert!(self_score.overall > 95.0);
        assert!(self_score.overall > shifted_score.overall);
        assert!(shifted_score.overall > silent_score.overall);
    }

    #[test]
    fn word_scoring_flags_silent_word_and_preserves_phonemes() {
        let sr = 16_000_u32;
        let reference = voiced_sweep(sr, 160.0, 220.0, 1000);
        let mut user = reference.clone();
        // Mute the second half ("world")
        for s in &mut user[8_000..16_000] {
            *s = 0.0;
        }
        let words = vec![
            ("hello".to_string(), 0_i64, 500_i64),
            ("world".to_string(), 500_i64, 1000_i64),
        ];
        let scored = score_words(&reference, &user, sr, 0, 1000, &words);
        assert_eq!(scored.len(), 2);
        assert!(scored[0].score > 75.0);
        assert!(scored[1].score < 40.0);
        assert_ne!(scored[0].phonemes.len(), 0);
    }
}
