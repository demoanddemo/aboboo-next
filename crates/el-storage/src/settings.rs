//! Strongly-typed application settings with automatic default filling.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Root settings key stored in the `setting` table.
pub const APP_SETTINGS_KEY: &str = "app_settings";

/// Top-level `EchoLoop` user settings (`DATA-MODEL §4`).
///
/// Every field uses `#[serde(default)]` so partial or older JSON payloads
/// deserialize cleanly with missing fields filled from `Default`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
pub struct AppSettings {
    /// General UI & locale preferences.
    pub general: GeneralSettings,
    /// Audio playback & repeat defaults.
    pub playback: PlaybackSettings,
    /// Subtitle display & encoding defaults.
    pub subtitle: SubtitleSettings,
    /// Storage & cache preferences.
    pub storage: StorageSettings,
}

/// General UI & locale settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralSettings {
    /// UI locale (`"zh-CN"` or `"en"`).
    pub locale: String,
    /// Color theme (`"system"`, `"light"`, `"dark"`).
    pub theme: String,
    /// Auto-resume last opened workspace on startup.
    pub auto_resume: bool,
    /// LIB-050: daily active study target in milliseconds.
    pub daily_goal_ms: u32,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            locale: "zh-CN".to_string(),
            theme: "system".to_string(),
            auto_resume: true,
            daily_goal_ms: 1_800_000,
        }
    }
}

/// Playback & repeat settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaybackSettings {
    /// Default playback speed multiplier (`0.5..=2.0`).
    pub default_rate: f32,
    /// Default master volume (`0.0..=1.0`).
    pub default_volume: f32,
    /// Fade-in / fade-out duration in milliseconds at segment edges.
    pub edge_fade_ms: u32,
    /// Play a short preview while dragging a sentence boundary (SEG-024).
    pub boundary_audition: bool,
    /// Default repeat mode (`"marked"`, `"plan"`, `"single"`, `"continuous"`).
    pub default_repeat_mode: String,
    /// Seek step in milliseconds for left/right arrow keys.
    pub seek_step_ms: i64,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            default_rate: 1.0,
            default_volume: 1.0,
            edge_fade_ms: 8,
            boundary_audition: true,
            default_repeat_mode: "marked".to_string(),
            seek_step_ms: 3000,
        }
    }
}

/// Subtitle display & encoding settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SubtitleSettings {
    /// Whether to show translation line when available.
    pub show_translation: bool,
    /// Fallback text encoding when auto-detection is ambiguous.
    pub fallback_encoding: String,
    /// Subtitle font size in logical pixels.
    pub font_size_px: u16,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        Self {
            show_translation: true,
            fallback_encoding: "UTF-8".to_string(),
            font_size_px: 18,
        }
    }
}

/// Storage & cache directory settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StorageSettings {
    /// Optional custom data directory overriding the OS default.
    pub custom_data_dir: Option<PathBuf>,
    /// Maximum PCM decode cache size in megabytes.
    pub pcm_cache_limit_mb: u64,
}

impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            custom_data_dir: None,
            pcm_cache_limit_mb: 2048,
        }
    }
}
