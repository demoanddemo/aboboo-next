//! Repeat plans and pass definitions (`PLY-041`–`PLY-043`).

use el_model::Ms;
use serde::{Deserialize, Serialize};

/// Pass-level override or inheritance from the player toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PassValue<T> {
    /// Inherit the toolbar's current value.
    #[default]
    Default,
    /// Use an explicit fixed value for this pass.
    Fixed(T),
}

/// Post-pass pause duration (`PLY-042`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PostPause {
    /// Use the toolbar's default (0 ms unless configured).
    #[default]
    Default,
    /// Use the user's "custom post-read pause" setting.
    Custom,
    /// Fixed pause in milliseconds.
    Fixed(Ms),
    /// Proportional to the segment/region duration (`duration * k`, `k` in `0.1..=5.0`).
    SegmentRatio(f32),
}

impl PostPause {
    /// Resolves the concrete pause duration in milliseconds.
    pub fn resolve(self, segment_duration: Ms, custom_pause: Ms) -> Ms {
        match self {
            Self::Default => Ms(0),
            Self::Custom => Ms(custom_pause.0.max(0)),
            Self::Fixed(ms) => Ms(ms.0.max(0)),
            Self::SegmentRatio(k) => {
                let clamped_k = k.clamp(0.1, 5.0);
                #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                let ms = (segment_duration.0.max(0) as f64 * f64::from(clamped_k)).round() as i64;
                Ms(ms.max(0))
            }
        }
    }
}

/// Subtitle visibility override during a pass (`PLY-042`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextView {
    /// Inherit current subtitle visibility.
    #[default]
    Default,
    /// Show both original and translation.
    ShowAll,
    /// Hide subtitle text.
    HideText,
    /// Show translation only.
    TranslationOnly,
}

/// A single pass inside a [`RepeatPlan`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Pass {
    /// Playback rate override.
    pub rate: PassValue<f32>,
    /// Playback volume override.
    pub volume: PassValue<f32>,
    /// Pause duration after this pass completes.
    pub post_pause: PostPause,
    /// Subtitle visibility override.
    pub text_view: TextView,
}

/// Ordered sequence of passes executed per loop (`PLY-041`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatPlan {
    /// Stable plan identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Built-in plans cannot be modified or deleted (`PLY-043`).
    pub builtin: bool,
    /// Non-empty list of passes.
    pub passes: Vec<Pass>,
}

impl RepeatPlan {
    /// Built-in "Simple" plan: 1 pass with all toolbar defaults (`PLY-043`).
    pub fn simple() -> Self {
        Self {
            id: "builtin-simple".to_string(),
            name: "Simple".to_string(),
            builtin: true,
            passes: vec![Pass::default()],
        }
    }

    /// Built-in "Listening Practice" plan: 100%/500ms -> 75%/500ms -> 100%/1000ms (`PLY-043`).
    pub fn listening_practice() -> Self {
        Self {
            id: "builtin-listening".to_string(),
            name: "Listening Practice".to_string(),
            builtin: true,
            passes: vec![
                Pass {
                    rate: PassValue::Fixed(1.0),
                    volume: PassValue::Default,
                    post_pause: PostPause::Fixed(Ms(500)),
                    text_view: TextView::Default,
                },
                Pass {
                    rate: PassValue::Fixed(0.75),
                    volume: PassValue::Default,
                    post_pause: PostPause::Fixed(Ms(500)),
                    text_view: TextView::Default,
                },
                Pass {
                    rate: PassValue::Fixed(1.0),
                    volume: PassValue::Default,
                    post_pause: PostPause::Fixed(Ms(1000)),
                    text_view: TextView::Default,
                },
            ],
        }
    }

    /// Built-in "Oral Practice" plan: 100%/1.2x -> 100%/1.2x -> 100%/1.5x (`HideText`) (`PLY-043`).
    pub fn oral_practice() -> Self {
        Self {
            id: "builtin-oral".to_string(),
            name: "Oral Practice".to_string(),
            builtin: true,
            passes: vec![
                Pass {
                    rate: PassValue::Fixed(1.0),
                    volume: PassValue::Default,
                    post_pause: PostPause::SegmentRatio(1.2),
                    text_view: TextView::Default,
                },
                Pass {
                    rate: PassValue::Fixed(1.0),
                    volume: PassValue::Default,
                    post_pause: PostPause::SegmentRatio(1.2),
                    text_view: TextView::Default,
                },
                Pass {
                    rate: PassValue::Fixed(1.0),
                    volume: PassValue::Default,
                    post_pause: PostPause::SegmentRatio(1.5),
                    text_view: TextView::HideText,
                },
            ],
        }
    }

    /// Built-in "Blind Challenge" plan: 1 pass at 100% with `HideText` (`PLY-043`).
    pub fn blind_challenge() -> Self {
        Self {
            id: "builtin-blind".to_string(),
            name: "Blind Challenge".to_string(),
            builtin: true,
            passes: vec![Pass {
                rate: PassValue::Fixed(1.0),
                volume: PassValue::Default,
                post_pause: PostPause::Default,
                text_view: TextView::HideText,
            }],
        }
    }

    /// Returns all 4 purpose-named built-in repeat plans (`PLY-043`).
    pub fn builtins() -> Vec<Self> {
        vec![
            Self::simple(),
            Self::listening_practice(),
            Self::oral_practice(),
            Self::blind_challenge(),
        ]
    }
}

impl Default for RepeatPlan {
    fn default() -> Self {
        Self::simple()
    }
}
