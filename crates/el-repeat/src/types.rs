//! Core types for the `el-repeat` scheduling state machine (`SPEC-PLY`).

use el_model::Ms;
use serde::{Deserialize, Serialize};

/// Active repeat mode (`SPEC-PLY §2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RepeatMode {
    /// Segment-based intensive listening (`SPEC-PLY §2.1`).
    #[default]
    Marked,
    /// Keyboard and pointer selection share one region (ADR-0001).
    #[serde(alias = "oneKey", alias = "twoKey")]
    Range,
    /// Continuous playback without segment stopping.
    Continuous,
}

impl RepeatMode {
    /// Parse persisted and IPC names, including legacy modes (PLY-009).
    pub fn from_name(name: &str) -> Self {
        match name {
            "range" | "oneKey" | "twoKey" => Self::Range,
            "continuous" => Self::Continuous,
            _ => Self::Marked,
        }
    }

    /// Canonical name used by IPC and SQLite.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Marked => "marked",
            Self::Range => "range",
            Self::Continuous => "continuous",
        }
    }

    /// Cycle in selector order (PLY §2).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Marked => Self::Range,
            Self::Range => Self::Continuous,
            Self::Continuous => Self::Marked,
        }
    }
}

/// Loop count setting (`PLY-040`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Loops {
    /// Repeat indefinitely until user navigates or stops.
    Forever,
    /// Repeat `1..=99` full plan cycles per segment/region.
    Count(u16),
}

impl Default for Loops {
    fn default() -> Self {
        Self::Count(1)
    }
}

/// Semantic actions dispatched from the keymap system (`SPEC-KEY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Mode-dependent primary repeat key (`Esc` / `F5`).
    RepeatKey1,
    /// Mode-dependent secondary repeat key (`` ` `` / `F6`).
    RepeatKey2,
    /// Jump to previous selected segment (`PgUp`).
    SegmentPrev,
    /// Jump to next selected segment (`PgDn`).
    SegmentNext,
    /// Jump to start of active region or current segment (`Home`).
    SeekRegionStart,
    /// Toggle play/pause (`Tab`).
    TransportToggle,
    /// PLY-082: step backward in video.
    VideoBack,
    /// PLY-082: step forward in video.
    VideoForward,
    /// ORL §2: hold the current sentence without starting the microphone.
    PreparePractice,
}

/// Mouse button for waveform click events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Button {
    /// Primary mouse button.
    Left,
    /// Secondary mouse button.
    Right,
}

/// Active A-B repeat region `[from, to)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    /// Inclusive start timestamp.
    pub from: Ms,
    /// Exclusive end timestamp.
    pub to: Ms,
}

/// Commands emitted by `el-repeat` for `el-engine` to execute (`SPEC-PLY §4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineCmd {
    /// Play `[from, to)` (or until EOF when `to` is `None`) at the given rate/volume.
    PlayRange {
        /// Start position in milliseconds.
        from: Ms,
        /// Optional exclusive end position in milliseconds.
        to: Option<Ms>,
        /// Playback speed multiplier (`0.3..=3.0`).
        rate: f32,
        /// Volume multiplier (`0.0..=2.0`).
        volume: f32,
        /// Monotonically increasing command token.
        token: u64,
    },
    /// Wait `ms` milliseconds after a pass before starting the next pass.
    Wait {
        /// Pause duration in milliseconds.
        ms: Ms,
        /// Monotonically increasing command token.
        token: u64,
    },
    /// Pause active playback or wait timer.
    Pause,
    /// Resume paused playback.
    Resume,
    /// Stop playback completely.
    Stop,
    /// Seek playhead without automatically starting playback.
    Seek {
        /// Target timestamp in milliseconds.
        to: Ms,
    },
}
