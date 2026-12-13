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
}
