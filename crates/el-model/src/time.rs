//! Time, frame, sample rate, and audio scalar newtypes (`DATA-MODEL §1`, `CODING-RUST §2`).

use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

/// Milliseconds (`i64`) used as the canonical time unit across domain, IPC, and storage.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Ms(pub i64);

/// Audio sample frames (`u64`) used internally by `el-engine` and `el-dsp`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Frames(pub u64);

/// Audio sample rate in Hz (`u32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SampleRate(pub u32);

/// Decibels (`f32`).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Db(pub f32);

/// Pitch shift in semitones (`f32`).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Semitones(pub f32);

impl Ms {
    /// Zero milliseconds.
    pub const ZERO: Self = Self(0);

    /// Returns the raw `i64` millisecond value.
    pub const fn as_i64(self) -> i64 {
        self.0
    }

    /// Converts milliseconds to sample frames using round-half-to-even (`DATA-MODEL §1`).
    ///
    /// Negative or zero millisecond values clamp to `Frames(0)`.
    /// Returns `Frames(0)` if `sample_rate.0 == 0`.
    pub fn to_frames(self, sample_rate: SampleRate) -> Frames {
        if self.0 <= 0 || sample_rate.0 == 0 {
            return Frames(0);
        }
        let num = i128::from(self.0) * i128::from(sample_rate.0);
        let den = 1000_i128;
        let q = num / den;
        let r = num % den;
        let twice_r = r * 2;
        let rounded = if twice_r > den || (twice_r == den && (q & 1) == 1) {
            q + 1
        } else {
            q
        };
        Frames(u64::try_from(rounded).unwrap_or(u64::MAX))
    }
}

impl Frames {
    /// Zero frames.
    pub const ZERO: Self = Self(0);

    /// Returns the raw `u64` frame count.
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Converts sample frames to milliseconds using floor (`DATA-MODEL §1`).
    ///
    /// Returns `Ms(0)` if `sample_rate.0 == 0`.
    pub fn to_ms(self, sample_rate: SampleRate) -> Ms {
        if sample_rate.0 == 0 {
            return Ms(0);
        }
        let num = u128::from(self.0) * 1000_u128;
        let ms = num / u128::from(sample_rate.0);
        Ms(i64::try_from(ms).unwrap_or(i64::MAX))
    }
}

impl Add for Ms {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl Sub for Ms {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self(self.0.saturating_sub(rhs.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn round_half_even_ms_to_frames() {
        let sr = SampleRate(44_100);
        // 1 ms * 44100 / 1000 = 44.1 -> 44
        assert_eq!(Ms(1).to_frames(sr), Frames(44));
        // 500 ms * 1001 / 1000 = 500.5 -> even 500
        assert_eq!(Ms(500).to_frames(SampleRate(1_001)), Frames(500));
        // 500 ms * 1003 / 1000 = 501.5 -> even 502
        assert_eq!(Ms(500).to_frames(SampleRate(1_003)), Frames(502));
        // Negative clamps to 0
        assert_eq!(Ms(-10).to_frames(sr), Frames(0));
    }

    #[test]
    fn floor_frames_to_ms() {
        let sr = SampleRate(48_000);
        // 48 frames = 1 ms
        assert_eq!(Frames(48).to_ms(sr), Ms(1));
        // 47 frames = 0.979 ms -> floor 0
        assert_eq!(Frames(47).to_ms(sr), Ms(0));
        // 95 frames = 1.979 ms -> floor 1
        assert_eq!(Frames(95).to_ms(sr), Ms(1));
        assert_eq!(Frames(100).to_ms(SampleRate(0)), Ms(0));
    }

    proptest! {
        #[test]
        fn ms_frames_roundtrip_within_one_ms(ms in 0_i64..10_000_000, sr in 8_000_u32..192_000) {
            let rate = SampleRate(sr);
            let frames = Ms(ms).to_frames(rate);
            let back = frames.to_ms(rate);
            prop_assert!((back.as_i64() - ms).abs() <= 1);
        }
    }
}
