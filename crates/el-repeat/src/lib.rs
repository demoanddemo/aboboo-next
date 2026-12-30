//! Pure repeat scheduling state machine for `EchoLoop` (`SPEC-PLY`).

pub mod machine;
pub mod plan;
pub mod types;

pub use machine::{step, Phase, RepeatCtx, RepeatEvent, RepeatState};
pub use plan::{Pass, PassValue, PostPause, RepeatPlan, TextView};
pub use types::{Action, Button, EngineCmd, Loops, Region, RepeatMode};

#[cfg(test)]
mod tests {
    use super::*;
    use el_model::{ModelError, Ms, Segment, SegmentId, SegmentList};
    use proptest::prelude::*;

    fn seg(id: u128, start: i64, end: i64, selected: bool) -> Segment {
        Segment {
            id: SegmentId::from_u128(id),
            origin: Vec::new(),
            start: Ms(start),
            end: Ms(end),
            text: format!("seg-{id}"),
            translation: String::new(),
            note: String::new(),
            speaker: None,
            selected,
            check_text: None,
            needs_text: false,
            words: Vec::new(),
        }
    }

    fn five_segments() -> Result<SegmentList, ModelError> {
        SegmentList::new(
            vec![
                seg(1, 0, 2000, true),
                seg(2, 2000, 4000, true),
                seg(3, 4000, 6000, true),
                seg(4, 6000, 8000, true),
                seg(5, 8000, 10000, true),
            ],
            Ms(12_000),
        )
    }

    fn default_ctx(segments: &SegmentList) -> RepeatCtx<'_> {
        RepeatCtx {
            segments,
            toolbar_rate: 1.0,
            toolbar_volume: 1.0,
            custom_pause: Ms(800),
        }
    }

    #[test]
    fn ply_082_video_steps_stay_in_sentence_and_practice_pauses() -> Result<(), ModelError> {
        let segments = five_segments()?;
        let ctx = default_ctx(&segments);
        let state = RepeatState {
            current_segment: Some(SegmentId::from_u128(2)),
            pos: Ms(2400),
            phase: Phase::Playing,
            ..RepeatState::default()
        };
        let (back, cmds) = step(&state, RepeatEvent::Action(Action::VideoBack), &ctx);
        assert_eq!(cmds, vec![EngineCmd::Seek { to: Ms(2000) }]);
        let (forward, _) = step(&back, RepeatEvent::Action(Action::VideoForward), &ctx);
        assert_eq!(forward.pos, Ms(3000));
        let (paused, _) = step(&forward, RepeatEvent::Action(Action::PreparePractice), &ctx);
        assert_eq!(paused.phase, Phase::Idle);
        assert_eq!(paused.pos, Ms(2000));
        assert_eq!(paused.current_segment, state.current_segment);
        Ok(())
    }

    #[test]
    fn at_ply_001_marked_key1_goes_to_prev_and_resets_counter() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let state = RepeatState {
            current_segment: Some(SegmentId::from_u128(3)),
            pass_index: 1,
            loop_index: 2,
            ..RepeatState::default()
        };

        let (next, cmds) = step(&state, RepeatEvent::Action(Action::RepeatKey1), &ctx);
        assert_eq!(next.current_segment, Some(SegmentId::from_u128(2)));
        assert_eq!(next.pass_index, 0);
        assert_eq!(next.loop_index, 0);
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                from: Ms(2000),
                to: Some(Ms(4000)),
                ..
            }]
        ));
        Ok(())
    }

    #[test]
    fn at_ply_002_skips_unselected_segments() -> Result<(), ModelError> {
        let segs = SegmentList::new(
            vec![
                seg(1, 0, 2000, true),
                seg(2, 2000, 4000, false),
                seg(3, 4000, 6000, true),
            ],
            Ms(8000),
        )?;
        let ctx = default_ctx(&segs);
        let state = RepeatState {
            current_segment: Some(SegmentId::from_u128(1)),
            ..RepeatState::default()
        };

        let (next, cmds) = step(&state, RepeatEvent::Action(Action::RepeatKey2), &ctx);
        assert_eq!(next.current_segment, Some(SegmentId::from_u128(3)));
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                from: Ms(4000),
                to: Some(Ms(6000)),
                ..
            }]
        ));
        Ok(())
    }

    #[test]
    fn at_ply_003_simple_plan_three_loops_advances() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let mut state = RepeatState {
            loops: Loops::Count(3),
            current_segment: Some(SegmentId::from_u128(1)),
            ..RepeatState::default()
        };

        let mut seg1_plays = 0;
        let (s, cmds) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        state = s;
        if let Some(EngineCmd::PlayRange { from, .. }) = cmds.first() {
            if *from == Ms(0) {
                seg1_plays += 1;
            }
        }

        for _ in 0..3 {
            let tok = state.active_token;
            let (s, cmds) = step(&state, RepeatEvent::RangeFinished { token: tok }, &ctx);
            state = s;
            if let Some(EngineCmd::PlayRange { from, .. }) = cmds.first() {
                if *from == Ms(0) {
                    seg1_plays += 1;
                }
            }
        }

        assert_eq!(seg1_plays, 3);
        assert_eq!(state.current_segment, Some(SegmentId::from_u128(2)));
        Ok(())
    }

    #[test]
    fn at_ply_004_listening_plan_two_loops_sequence() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let mut state = RepeatState {
            plan: RepeatPlan::listening_practice(),
            loops: Loops::Count(2),
            current_segment: Some(SegmentId::from_u128(1)),
            ..RepeatState::default()
        };

        let mut rates = Vec::new();
        let mut waits = Vec::new();

        let (s, cmds) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        state = s;
        for cmd in cmds {
            if let EngineCmd::PlayRange { rate, .. } = cmd {
                rates.push(rate);
            }
        }

        for _ in 0..6 {
            let tok = state.active_token;
            let (s, cmds) = step(&state, RepeatEvent::RangeFinished { token: tok }, &ctx);
            state = s;
            for cmd in cmds {
                if let EngineCmd::Wait { ms, .. } = cmd {
                    waits.push(ms.0);
                }
            }
            let wait_tok = state.active_token;
            let (s2, cmds2) = step(&state, RepeatEvent::PauseElapsed { token: wait_tok }, &ctx);
            state = s2;
            for cmd in cmds2 {
                if let EngineCmd::PlayRange { rate, from, .. } = cmd {
                    if from == Ms(0) {
                        rates.push(rate);
                    }
                }
            }
        }

        assert_eq!(rates, vec![1.0, 0.75, 1.0, 1.0, 0.75, 1.0]);
        assert_eq!(waits, vec![500, 500, 1000, 500, 500, 1000]);
        assert_eq!(state.current_segment, Some(SegmentId::from_u128(2)));
        Ok(())
    }

    #[test]
    fn at_ply_005_segment_ratio_pause() -> Result<(), ModelError> {
        let segs = SegmentList::new(vec![seg(1, 0, 2500, true)], Ms(3000))?;
        let ctx = default_ctx(&segs);
        let mut state = RepeatState {
            plan: RepeatPlan {
                id: "ratio".to_string(),
                name: "Ratio".to_string(),
                builtin: false,
                passes: vec![Pass {
                    rate: PassValue::Default,
                    volume: PassValue::Default,
                    post_pause: PostPause::SegmentRatio(1.2),
                    text_view: TextView::Default,
                }],
            },
            loops: Loops::Count(2),
            current_segment: Some(SegmentId::from_u128(1)),
            ..RepeatState::default()
        };

        let (s, _) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        state = s;
        let tok = state.active_token;
        let (_, cmds) = step(&state, RepeatEvent::RangeFinished { token: tok }, &ctx);
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::Wait { ms: Ms(3000), .. }]
        ));
        Ok(())
    }

    #[test]
    fn at_ply_006_forever_loops_never_advances() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let mut state = RepeatState {
            loops: Loops::Forever,
            current_segment: Some(SegmentId::from_u128(1)),
            ..RepeatState::default()
        };
        let (s, _) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        state = s;

        for _ in 0..50 {
            let tok = state.active_token;
            let (s, _) = step(&state, RepeatEvent::RangeFinished { token: tok }, &ctx);
            state = s;
        }
        assert_eq!(state.current_segment, Some(SegmentId::from_u128(1)));
        Ok(())
    }

    #[test]
    fn at_ply_007_resume_during_pause_skips_remaining_wait() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let mut state = RepeatState {
            plan: RepeatPlan::listening_practice(),
            loops: Loops::Count(1),
            current_segment: Some(SegmentId::from_u128(1)),
            ..RepeatState::default()
        };

        let (s, _) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        state = s;
        let tok = state.active_token;
        let (s, _) = step(&state, RepeatEvent::RangeFinished { token: tok }, &ctx);
        state = s;
        assert_eq!(state.phase, Phase::WaitingPause);

        let (s, cmds) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        state = s;
        assert_eq!(state.phase, Phase::PausedAfterWait);
        assert_eq!(cmds, vec![EngineCmd::Pause]);

        let (s, cmds) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        assert_eq!(s.phase, Phase::Playing);
        assert_eq!(s.pass_index, 1);
        assert!(matches!(cmds.as_slice(), [EngineCmd::PlayRange { .. }]));
        Ok(())
    }

    #[test]
    fn at_ply_008_range_left_captures_region() -> Result<(), ModelError> {
        let segs = SegmentList::new(vec![seg(1, 10_000, 14_000, true)], Ms(20_000))?;
        let ctx = default_ctx(&segs);
        let state = RepeatState {
            mode: RepeatMode::Range,
            pos: Ms(12_300),
            ..RepeatState::default()
        };

        let (next, cmds) = step(&state, RepeatEvent::Action(Action::RepeatKey1), &ctx);
        assert_eq!(
            next.region,
            Some(Region {
                from: Ms(10_000),
                to: Ms(12_300),
            })
        );
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                from: Ms(10_000),
                to: Some(Ms(12_300)),
                ..
            }]
        ));
        Ok(())
    }

    #[test]
    fn at_ply_009_range_right_click_and_finite_resume() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let state = RepeatState {
            mode: RepeatMode::Range,
            phase: Phase::Playing,
            pos: Ms(3300),
            ..RepeatState::default()
        };
        let click = |at, button| RepeatEvent::Click {
            at: Ms(at),
            button,
            on_highlighted: false,
            segment_index: None,
        };
        let (paused, cmds) = step(&state, click(4000, Button::Right), &ctx);
        assert_eq!(paused.pos, Ms(3300));
        assert_eq!(paused.phase, Phase::PausedPlaying);
        assert_eq!(cmds, [EngineCmd::Pause]);
        let (selected, _) = step(&paused, click(2500, Button::Right), &ctx);
        assert_eq!(
            selected.region,
            Some(Region {
                from: Ms(2500),
                to: Ms(3300)
            })
        );
        let (cleared, _) = step(&selected, click(4400, Button::Left), &ctx);
        assert_eq!((cleared.region, cleared.pos), (None, Ms(4400)));
        let (done, cmds) = step(
            &selected,
            RepeatEvent::RangeFinished {
                token: selected.active_token,
            },
            &ctx,
        );
        assert_eq!(done.region, None);
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                from: Ms(3300),
                to: None,
                ..
            }]
        ));
        Ok(())
    }

    #[test]
    fn range_keys_and_mode_changes_ignore_stale_tokens() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let ctx = default_ctx(&segs);
        let state = RepeatState {
            mode: RepeatMode::Range,
            pos: Ms(2300),
            ..RepeatState::default()
        };
        let (right, _) = step(&state, RepeatEvent::Action(Action::RepeatKey2), &ctx);
        assert_eq!(
            right.region,
            Some(Region {
                from: Ms(2300),
                to: Ms(4000)
            })
        );
        let (left, _) = step(&right, RepeatEvent::Action(Action::RepeatKey1), &ctx);
        assert_eq!(
            left.region,
            Some(Region {
                from: Ms(2000),
                to: Ms(4000)
            })
        );
        let (next, _) = step(&left, RepeatEvent::Action(Action::RepeatKey2), &ctx);
        assert_eq!(
            next.region,
            Some(Region {
                from: Ms(4000),
                to: Ms(6000)
            })
        );
        let (changed, cmds) = step(&next, RepeatEvent::SetMode(RepeatMode::Continuous), &ctx);
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                from: Ms(4000),
                to: None,
                ..
            }]
        ));
        let (after, cmds) = step(
            &changed,
            RepeatEvent::RangeFinished {
                token: next.active_token,
            },
            &ctx,
        );
        assert_eq!(after, changed);
        assert_eq!(cmds, Vec::<EngineCmd>::new());
        Ok(())
    }

    #[test]
    fn legacy_mode_names_and_cycle_order() {
        for name in ["oneKey", "twoKey", "range"] {
            assert_eq!(RepeatMode::from_name(name), RepeatMode::Range);
        }
        let mode = RepeatMode::Marked;
        assert_eq!(mode.next().as_str(), "range");
        assert_eq!(mode.next().next(), RepeatMode::Continuous);
        assert_eq!(mode.next().next().next(), mode);
    }

    #[test]
    fn ply_043_presets_have_expected_passes_and_visibility() {
        let plans = RepeatPlan::builtins();
        assert_eq!(
            plans.iter().map(|p| p.passes.len()).collect::<Vec<_>>(),
            [1, 3, 2, 1]
        );
        assert_eq!(
            plans[1]
                .passes
                .iter()
                .map(|p| p.text_view)
                .collect::<Vec<_>>(),
            [TextView::HideText, TextView::HideText, TextView::Default]
        );
        assert_eq!(plans[2].passes[1].post_pause, PostPause::SegmentRatio(1.5));
        assert_eq!(plans[3].passes[0].text_view, TextView::HideText);
    }

    #[test]
    fn cleared_region_never_resumes_old_transport_target() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let mut ctx = default_ctx(&segs);
        ctx.toolbar_rate = 1.25;
        let state = RepeatState {
            mode: RepeatMode::Range,
            plan: RepeatPlan::listening_practice(),
            region: Some(Region {
                from: Ms(2200),
                to: Ms(3400),
            }),
            pos: Ms(2600),
            phase: Phase::PausedPlaying,
            pass_index: 1,
            ..RepeatState::default()
        };
        let (cleared, _) = step(&state, RepeatEvent::ClearRegion, &ctx);
        assert_eq!((cleared.region, cleared.pass_index), (None, 0));
        let (_, cmds) = step(&cleared, RepeatEvent::Action(Action::TransportToggle), &ctx);
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                from: Ms(2600),
                to: None,
                rate: 1.25,
                ..
            }]
        ));
        Ok(())
    }

    #[test]
    fn ply_042_custom_pass_overrides_only_requested_fields() -> Result<(), ModelError> {
        let segs = five_segments()?;
        let mut ctx = default_ctx(&segs);
        ctx.toolbar_rate = 1.25;
        ctx.toolbar_volume = 0.5;
        let mut state = RepeatState::default();
        state.plan.passes = vec![
            Pass {
                rate: PassValue::Fixed(0.7),
                volume: PassValue::Fixed(0.0),
                post_pause: PostPause::Fixed(Ms(350)),
                text_view: TextView::TranslationOnly,
            },
            Pass {
                rate: PassValue::Fixed(0.85),
                post_pause: PostPause::SegmentRatio(0.5),
                ..Pass::default()
            },
            Pass::default(),
        ];
        let (first, cmds) = step(&state, RepeatEvent::Action(Action::TransportToggle), &ctx);
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                rate: 0.7,
                volume: 0.0,
                ..
            }]
        ));
        let (pause, cmds) = step(
            &first,
            RepeatEvent::RangeFinished {
                token: first.active_token,
            },
            &ctx,
        );
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::Wait { ms: Ms(350), .. }]
        ));
        let (second, cmds) = step(
            &pause,
            RepeatEvent::PauseElapsed {
                token: pause.active_token,
            },
            &ctx,
        );
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                rate: 0.85,
                volume: 0.5,
                ..
            }]
        ));
        let (pause, cmds) = step(
            &second,
            RepeatEvent::RangeFinished {
                token: second.active_token,
            },
            &ctx,
        );
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::Wait { ms: Ms(1000), .. }]
        ));
        let (_, cmds) = step(
            &pause,
            RepeatEvent::PauseElapsed {
                token: pause.active_token,
            },
            &ctx,
        );
        assert!(matches!(
            cmds.as_slice(),
            [EngineCmd::PlayRange {
                rate: 1.25,
                volume: 0.5,
                ..
            }]
        ));
        Ok(())
    }

    proptest! {
        #[test]
        fn proptest_valid_play_range_invariants(ops in proptest::collection::vec(0_u8..12, 1..60)) {
            let segs = five_segments().map_err(|e| TestCaseError::fail(e.to_string()))?;
            let ctx = default_ctx(&segs);
            let mut state = RepeatState::default();

            for op in ops {
                let ev = match op {
                    0 => RepeatEvent::Action(Action::TransportToggle),
                    1 => RepeatEvent::Action(Action::RepeatKey1),
                    2 => RepeatEvent::Action(Action::RepeatKey2),
                    3 => RepeatEvent::Action(Action::SegmentPrev),
                    4 => RepeatEvent::Action(Action::SegmentNext),
                    5 => RepeatEvent::Action(Action::SeekRegionStart),
                    6 => RepeatEvent::RangeFinished { token: state.active_token },
                    7 => RepeatEvent::PauseElapsed { token: state.active_token },
                    8 => RepeatEvent::Tick { pos: Ms(3500) },
                    9 => RepeatEvent::SetMode(RepeatMode::Range),
                    10 => RepeatEvent::SetMode(RepeatMode::Marked),
                    _ => RepeatEvent::SegmentsChanged,
                };
                let (next, cmds) = step(&state, ev, &ctx);
                for cmd in cmds {
                    if let EngineCmd::PlayRange { from, to: Some(to), .. } = cmd {
                        prop_assert!(from < to);
                        prop_assert!(from >= Ms(0) && to <= segs.media_duration());
                    }
                }
                state = next;
            }
        }
    }
}
