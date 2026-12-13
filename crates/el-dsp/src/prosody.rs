//! Pitch (`YIN F0`), energy contour, and `DTW` alignment (`T-603`).

const YIN_THRESHOLD: f32 = 0.15;

/// Per-frame acoustic features extracted at 10 ms hop.
#[derive(Debug, Clone, PartialEq)]
pub struct ProsodyFeatures {
    /// Estimated fundamental frequency in Hz (`None` for unvoiced/silent frames).
    pub f0_hz: Vec<Option<f32>>,
    /// Frame RMS amplitude in `[0.0, 1.0]`.
    pub rms: Vec<f32>,
}

/// Estimates fundamental frequency `F0` of a single audio frame using the `YIN` algorithm.
pub fn yin_f0(frame: &[f32], sample_rate: u32, min_hz: f32, max_hz: f32) -> Option<f32> {
    if frame.len() < 16 || sample_rate == 0 || min_hz <= 0.0 || max_hz <= min_hz {
        return None;
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let tau_min = ((f32::from(sample_rate as u16) / max_hz).floor() as usize).max(2);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let tau_max = (((sample_rate as f32) / min_hz).ceil() as usize).min(frame.len() / 2);
    if tau_max <= tau_min + 2 {
        return None;
    }

    let half = frame.len() / 2;
    let mut diff = vec![0.0_f32; tau_max + 1];
    for (tau, d) in diff.iter_mut().enumerate().take(tau_max + 1).skip(1) {
        let mut sum = 0.0_f32;
        for j in 0..half {
            let delta = frame[j] - frame[j + tau];
            sum += delta * delta;
        }
        *d = sum;
    }

    // Cumulative mean normalized difference function (CMNDF).
    let mut cmndf = vec![1.0_f32; tau_max + 1];
    let mut running_sum = 0.0_f32;
    for tau in 1..=tau_max {
        running_sum += diff[tau];
        if running_sum > 1e-12 {
            #[allow(clippy::cast_precision_loss)]
            {
                cmndf[tau] = diff[tau] * (tau as f32) / running_sum;
            }
        }
    }

    // Find first local minimum below threshold.
    let mut best_tau: Option<usize> = None;
    for tau in tau_min..tau_max {
        if cmndf[tau] < YIN_THRESHOLD {
            let mut cur = tau;
            while cur + 1 < tau_max && cmndf[cur + 1] < cmndf[cur] {
                cur += 1;
            }
            best_tau = Some(cur);
            break;
        }
    }

    let tau = best_tau?;
    // Parabolic interpolation around `tau`.
    let better_tau = if tau > 1 && tau < tau_max {
        let s0 = cmndf[tau - 1];
        let s1 = cmndf[tau];
        let s2 = cmndf[tau + 1];
        let denom = 2.0 * (2.0 * s1 - s2 - s0);
        #[allow(clippy::cast_precision_loss)]
        if denom.abs() > 1e-9 {
            (tau as f32) + (s2 - s0) / denom
        } else {
            tau as f32
        }
    } else {
        #[allow(clippy::cast_precision_loss)]
        {
            tau as f32
        }
    };

    if better_tau <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let hz = (sample_rate as f32) / better_tau;
    (hz >= min_hz && hz <= max_hz).then_some(hz)
}

/// Extracts `F0` (70–450 Hz) and RMS contours at 10 ms hop with a 40 ms window.
pub fn extract_prosody(samples: &[f32], sample_rate: u32) -> ProsodyFeatures {
    let win = ((sample_rate as usize) * 40) / 1000;
    let hop = ((sample_rate as usize) * 10) / 1000;
    if samples.len() < win || hop == 0 {
        return ProsodyFeatures {
            f0_hz: Vec::new(),
            rms: Vec::new(),
        };
    }

    let mut f0_hz = Vec::new();
    let mut rms = Vec::new();
    let mut pos = 0_usize;

    while pos + win <= samples.len() {
        let frame = &samples[pos..pos + win];
        #[allow(clippy::cast_precision_loss)]
        let mean_sq = frame.iter().map(|&x| x * x).sum::<f32>() / (frame.len() as f32);
        let frame_rms = mean_sq.sqrt();
        rms.push(frame_rms);
        let f0 = if frame_rms > 0.01 {
            yin_f0(frame, sample_rate, 70.0, 450.0)
        } else {
            None
        };
        f0_hz.push(f0);
        pos += hop;
    }

    ProsodyFeatures { f0_hz, rms }
}

/// Computes Dynamic Time Warping (`DTW`) normalized distance and warping path between two `f32` sequences.
pub fn dtw_distance(seq_a: &[f32], seq_b: &[f32]) -> (f32, Vec<(usize, usize)>) {
    let n = seq_a.len();
    let m = seq_b.len();
    if n == 0 || m == 0 {
        return (f32::INFINITY, Vec::new());
    }

    let mut dp = vec![vec![f32::INFINITY; m + 1]; n + 1];
    dp[0][0] = 0.0;

    for i in 1..=n {
        for j in 1..=m {
            let cost = (seq_a[i - 1] - seq_b[j - 1]).abs();
            let prev = dp[i - 1][j].min(dp[i][j - 1]).min(dp[i - 1][j - 1]);
            dp[i][j] = cost + prev;
        }
    }

    let mut path = Vec::with_capacity(n + m);
    let mut i = n;
    let mut j = m;
    while i > 0 && j > 0 {
        path.push((i - 1, j - 1));
        let diag = dp[i - 1][j - 1];
        let up = dp[i - 1][j];
        let left = dp[i][j - 1];
        if diag <= up && diag <= left {
            i -= 1;
            j -= 1;
        } else if up <= left {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    path.reverse();

    #[allow(clippy::cast_precision_loss)]
    let norm_cost = dp[n][m] / (path.len().max(1) as f32);
    (norm_cost, path)
}
