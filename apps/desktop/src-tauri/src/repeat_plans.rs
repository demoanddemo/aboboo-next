//! Typed editor payloads, separate from the on-disk repeat plan format.
use el_model::Ms;
use el_repeat::{Pass, PassValue, PostPause, RepeatPlan, TextView};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleView {
    Default,
    ShowAll,
    HideText,
    TranslationOnly,
}

impl From<TextView> for SubtitleView {
    fn from(value: TextView) -> Self {
        match value {
            TextView::Default => Self::Default,
            TextView::ShowAll => Self::ShowAll,
            TextView::HideText => Self::HideText,
            TextView::TranslationOnly => Self::TranslationOnly,
        }
    }
}

#[derive(Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PauseDto {
    Default,
    Custom,
    FixedMs(u32),
    SegmentRatio(f32),
}

#[derive(Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RepeatPassDto {
    rate: Option<f32>,
    volume: Option<f32>,
    pause: PauseDto,
    text_view: SubtitleView,
}

#[derive(Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RepeatPlanDto {
    id: String,
    name: String,
    builtin: bool,
    passes: Vec<RepeatPassDto>,
}

fn override_value(value: PassValue<f32>) -> Option<f32> {
    match value {
        PassValue::Default => None,
        PassValue::Fixed(n) => Some(n),
    }
}

impl From<RepeatPlan> for RepeatPlanDto {
    fn from(plan: RepeatPlan) -> Self {
        Self {
            id: plan.id,
            name: plan.name,
            builtin: plan.builtin,
            passes: plan
                .passes
                .into_iter()
                .map(|pass| RepeatPassDto {
                    rate: override_value(pass.rate),
                    volume: override_value(pass.volume),
                    pause: match pass.post_pause {
                        PostPause::Default => PauseDto::Default,
                        PostPause::Custom => PauseDto::Custom,
                        PostPause::Fixed(ms) => {
                            PauseDto::FixedMs(u32::try_from(ms.0).unwrap_or(u32::MAX))
                        }
                        PostPause::SegmentRatio(k) => PauseDto::SegmentRatio(k),
                    },
                    text_view: pass.text_view.into(),
                })
                .collect(),
        }
    }
}

impl From<RepeatPlanDto> for RepeatPlan {
    fn from(plan: RepeatPlanDto) -> Self {
        Self {
            id: plan.id,
            name: plan.name,
            builtin: plan.builtin,
            passes: plan
                .passes
                .into_iter()
                .map(|pass| Pass {
                    rate: pass.rate.map_or(PassValue::Default, PassValue::Fixed),
                    volume: pass.volume.map_or(PassValue::Default, PassValue::Fixed),
                    post_pause: match pass.pause {
                        PauseDto::Default => PostPause::Default,
                        PauseDto::Custom => PostPause::Custom,
                        PauseDto::FixedMs(ms) => PostPause::Fixed(Ms(i64::from(ms))),
                        PauseDto::SegmentRatio(k) => PostPause::SegmentRatio(k),
                    },
                    text_view: match pass.text_view {
                        SubtitleView::Default => TextView::Default,
                        SubtitleView::ShowAll => TextView::ShowAll,
                        SubtitleView::HideText => TextView::HideText,
                        SubtitleView::TranslationOnly => TextView::TranslationOnly,
                    },
                })
                .collect(),
        }
    }
}

#[test]
fn ply_044_editor_round_trips_all_presets() {
    for plan in RepeatPlan::builtins() {
        assert_eq!(RepeatPlan::from(RepeatPlanDto::from(plan.clone())), plan);
    }
}
