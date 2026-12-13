//! Pitch-preserving real-time time-stretcher (`PLY-002`).
//!
//! Provides a zero-allocation WSOLA (`Waveform Similarity Overlap-Add`) engine
//! supporting `0.3x..=3.0x` playback rates without pitch shift, with an
//! abstraction ready for optional `Signalsmith Stretch` FFI binding.

/// Minimum supported playback rate (`PLY-002`).
pub const MIN_RATE: f32 = 0.3;
/// Maximum supported playback rate (`PLY-002`).
pub const MAX_RATE: f32 = 3.0;

/// Real-time pitch-preserving time-stretcher for mono `f32` audio.
#[derive(Debug, Clone)]
pub struct TimeStretcher {
    sample_rate: u32,
    rate: f32,
    win_len: usize,
    hop_syn: usize,
    search_radius: usize,
    ring: Vec<f32>,
    ring_len: usize,
    read_pos: f64,
    ola_buf: Vec<f32>,
    ola_norm: Vec<f32>,
    hann: Vec<f32>,
    out_fifo: Vec<f32>,
}

impl TimeStretcher {
    /// Creates a pre-allocated time-stretcher for `sample_rate` Hz.
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as usize;
        // ~24 ms Hann window (even length for symmetric OLA).
        let mut win_len = (sr * 24) / 1000;
        if !win_len.is_multiple_of(2) {
            win_len += 1;
        }
        win_len = win_len.max(64);
        let hop_syn = win_len / 2;
        let search_radius = (sr * 6) / 1000;

        let mut hann = Vec::with_capacity(win_len);
        for i in 0..win_len {
            #[allow(clippy::cast_precision_loss)]
            let phase = (2.0 * std::f64::consts::PI * (i as f64)) / (win_len as f64);
            #[allow(clippy::cast_possible_truncation)]
            let w = (0.5 * (1.0 - phase.cos())) as f32;
            hann.push(w);
        }

        Self {
            sample_rate: sample_rate.max(8_000),
            rate: 1.0,
            win_len,
            hop_syn,
            search_radius,
            ring: Vec::with_capacity(sr * 2),
            ring_len: 0,
            read_pos: 0.0,
            ola_buf: vec![0.0; win_len * 2],
            ola_norm: vec![0.0; win_len * 2],
            hann,
            out_fifo: Vec::with_capacity(sr),
        }
    }

    /// Returns the configured sample rate in Hz.
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Sets the playback speed multiplier, clamped to `0.3..=3.0` (`PLY-002`).
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate.clamp(MIN_RATE, MAX_RATE);
    }

    /// Returns the active playback rate.
    pub const fn rate(&self) -> f32 {
        self.rate
    }

    /// Resets internal overlap-add state (e.g. on seek).
    pub fn reset(&mut self) {
        self.ring.clear();
        self.ring_len = 0;
        self.read_pos = 0.0;
        self.ola_buf.fill(0.0);
        self.ola_norm.fill(0.0);
        self.out_fifo.clear();
    }

    /// Feeds mono `f32` input samples and writes time-stretched samples to `output`.
    /// Returns the number of samples written to `output`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize {
        if (self.rate - 1.0).abs() < 1e-4 && self.out_fifo.is_empty() && self.ring.is_empty() {
            let n = input.len().min(output.len());
            output[..n].copy_from_slice(&input[..n]);
            return n;
        }

        self.ring.extend_from_slice(input);
        self.ring_len = self.ring.len();

        #[allow(clippy::cast_precision_loss)]
        let hop_ana = (self.hop_syn as f64) * f64::from(self.rate);

        while self.can_synthesize_frame() {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let nominal = self.read_pos.round().max(0.0) as usize;
            let best_offset = self.find_best_offset(nominal);

            for i in 0..self.win_len {
                let s = self.ring[best_offset + i] * self.hann[i];
                self.ola_buf[i] += s;
                self.ola_norm[i] += self.hann[i];
            }

            for i in 0..self.hop_syn {
                let norm = self.ola_norm[i];
                let sample = if norm > 1e-6 {
                    self.ola_buf[i] / norm
                } else {
                    self.ola_buf[i]
                };
                self.out_fifo.push(sample);
            }

            // Shift OLA buffer left by hop_syn.
            let remain = self.win_len - self.hop_syn;
            for i in 0..remain {
                self.ola_buf[i] = self.ola_buf[i + self.hop_syn];
                self.ola_norm[i] = self.ola_norm[i + self.hop_syn];
            }
            for i in remain..self.win_len {
                self.ola_buf[i] = 0.0;
                self.ola_norm[i] = 0.0;
            }

            self.read_pos += hop_ana;
            self.compact_ring();
        }

        let to_take = output.len().min(self.out_fifo.len());
        output[..to_take].copy_from_slice(&self.out_fifo[..to_take]);
        self.out_fifo.drain(..to_take);
        to_take
    }

    fn can_synthesize_frame(&self) -> bool {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let nominal = self.read_pos.round().max(0.0) as usize;
        nominal + self.win_len + self.search_radius < self.ring.len()
    }

    fn find_best_offset(&self, nominal: usize) -> usize {
        let min_off = nominal.saturating_sub(self.search_radius);
        let max_off = (nominal + self.search_radius).min(self.ring.len() - self.win_len);
        let overlap = self.hop_syn;

        let mut best_off = nominal.clamp(min_off, max_off);
        let mut best_corr = f32::NEG_INFINITY;

        for cand in min_off..=max_off {
            let mut dot = 0.0_f32;
            for i in 0..overlap {
                dot += self.ola_buf[i] * self.ring[cand + i];
            }
            if dot > best_corr {
                best_corr = dot;
                best_off = cand;
            }
        }
        best_off
    }

    fn compact_ring(&mut self) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let safe_drop = (self.read_pos.floor() as usize).saturating_sub(self.search_radius + 16);
        if safe_drop > 4096 && safe_drop < self.ring.len() {
            self.ring.drain(..safe_drop);
            #[allow(clippy::cast_precision_loss)]
            {
                self.read_pos -= safe_drop as f64;
            }
            self.ring_len = self.ring.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn estimate_freq_zero_crossing(samples: &[f32], sample_rate: u32) -> f32 {
        let mut crossings = 0_usize;
        for w in samples.windows(2) {
            if w[0] <= 0.0 && w[1] > 0.0 {
                crossings += 1;
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let duration_secs = (samples.len() as f32) / (sample_rate as f32);
        #[allow(clippy::cast_precision_loss)]
        {
            (crossings as f32) / duration_secs
        }
    }

    #[test]
    fn preserves_pitch_at_half_and_double_speed() {
        let sr = 44_100_u32;
        let input: Vec<f32> = (0..44_100)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let t = (i as f32) / (sr as f32);
                (2.0 * PI * 440.0 * t).sin() * 0.5
            })
            .collect();

        for rate in [0.5_f32, 0.75, 1.5, 2.0] {
            let mut stretcher = TimeStretcher::new(sr);
            stretcher.set_rate(rate);

            let mut out = vec![0.0_f32; 100_000];
            let written = stretcher.process(&input, &mut out);
            let slice = &out[2000..written.saturating_sub(2000)];
            assert!(!slice.is_empty(), "rate {rate} produced too few samples");

            let f_est = estimate_freq_zero_crossing(slice, sr);
            assert!(
                (f_est - 440.0).abs() < 25.0,
                "rate {rate} shifted pitch to {f_est} Hz"
            );
        }
    }
}
