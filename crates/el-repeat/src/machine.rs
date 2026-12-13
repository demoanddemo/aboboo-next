//! Pure repeat scheduling state machine (`SPEC-PLY §4`).

use el_model::{Ms, SegmentId, SegmentList};
use serde::{Deserialize, Serialize};

use crate::plan::{Pass, PassValue, RepeatPlan};
use crate::types::{Action, Button, EngineCmd, Loops, Region, RepeatMode};

/// Internal execution phase of the repeat scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Stopped / idle.
    #[default]
    Idle,
    /// Actively playing a range.
    Playing,
    /// Paused during playback.
    PausedPlaying,
    /// Waiting in post-pass pause.
    WaitingPause,
    /// Paused during post-pass pause (`PLY-047`: resume skips remaining wait).
    PausedAfterWait,
}

/// Complete immutable state of the repeat scheduler.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatState {
    /// Active repeat mode.
    pub mode: RepeatMode,
    /// Active repeat plan.
    pub plan: RepeatPlan,
    /// Loop count setting.
    pub loops: Loops,
    /// Current execution phase.
    pub phase: Phase,
    /// Current segment ID (used in `Marked` mode and for `SegmentsChanged`).
    pub current_segment: Option<SegmentId>,
    /// Active region (used in `OneKey` / `TwoKey` modes).
    pub region: Option<Region>,
    /// Pending A-point in `TwoKey` mode before B-point is set.
    pub two_key_pending_a: Option<Ms>,
    /// Zero-based pass index within `plan.passes`.
    pub pass_index: usize,
    /// Zero-based loop index within `loops`.
    pub loop_index: u16,
    /// Last observed playhead position.
    pub pos: Ms,
    /// Token of the most recently issued `PlayRange` or `Wait`.
    pub active_token: u64,
    /// Next token to issue.
    pub next_token: u64,
}

impl Default for RepeatState {
    fn default() -> Self {
        Self {
            mode: RepeatMode::Marked,
            plan: RepeatPlan::simple(),
            loops: Loops::Count(1),
            phase: Phase::Idle,
            current_segment: None,
            region: None,
            two_key_pending_a: None,
            pass_index: 0,
            loop_index: 0,
            pos: Ms(0),
            active_token: 0,
            next_token: 1,
        }
    }
}

/// Read-only context passed into [`step`].
pub struct RepeatCtx<'a> {
    /// Current segment list.
    pub segments: &'a SegmentList,
    /// Toolbar default playback rate.
    pub toolbar_rate: f32,
    /// Toolbar default volume.
    pub toolbar_volume: f32,
    /// User's custom post-read pause setting (`PLY-042`).
    pub custom_pause: Ms,
}

/// Events fed into the pure [`step`] state machine.
#[derive(Debug, Clone, PartialEq)]
pub enum RepeatEvent {
    /// Periodic playhead update.
    Tick {
        /// Current playhead position.
        pos: Ms,
    },
    /// Engine finished executing a `PlayRange` command.
    RangeFinished {
        /// Token of the completed `PlayRange`.
        token: u64,
    },
    /// Post-pass wait timer elapsed.
    PauseElapsed {
        /// Token of the completed `Wait`.
        token: u64,
    },
    /// Semantic action from keymap.
    Action(Action),
    /// Mouse click on waveform.
    Click {
        /// Clicked media timestamp.
        at: Ms,
        /// Mouse button.
        button: Button,
        /// Whether click landed inside the currently highlighted segment.
        on_highlighted: bool,
        /// Optional segment index containing `at`.
        segment_index: Option<usize>,
    },
    /// Mouse drag selection on waveform.
    DragSelect {
        /// Drag start timestamp.
        from: Ms,
        /// Drag end timestamp.
        to: Ms,
    },
    /// Switch repeat mode.
    SetMode(RepeatMode),
    /// Switch repeat plan.
    SetPlan(RepeatPlan),
    /// Change loop count.
    SetLoops(Loops),
    /// Segment list was edited; re-anchor `current_segment`.
    SegmentsChanged,
}

/// Pure transition function: `(state, event, ctx) -> (next_state, engine_cmds)` (`SPEC-PLY §4`).
pub fn step(
    state: &RepeatState,
    event: RepeatEvent,
    ctx: &RepeatCtx<'_>,
) -> (RepeatState, Vec<EngineCmd>) {
    let mut next = state.clone();
    let mut cmds = Vec::new();

    match event {
        RepeatEvent::Tick { pos } => {
            next.pos = clamp_pos(pos, ctx.segments.media_duration());
        }
        RepeatEvent::RangeFinished { token } => {
            if token == next.active_token && next.phase == Phase::Playing {
                handle_range_finished(&mut next, ctx, &mut cmds);
            }
        }
        RepeatEvent::PauseElapsed { token } => {
            if token == next.active_token && next.phase == Phase::WaitingPause {
                advance_after_pause(&mut next, ctx, &mut cmds);
            }
        }
        RepeatEvent::Action(action) => {
            handle_action(&mut next, action, ctx, &mut cmds);
        }
        RepeatEvent::Click {
            at,
            button,
            on_highlighted,
            segment_index,
        } => {
            handle_click(
                &mut next,
                at,
                button,
                on_highlighted,
                segment_index,
                ctx,
                &mut cmds,
            );
        }
        RepeatEvent::DragSelect { from, to } => {
            let dur = ctx.segments.media_duration();
            let a = clamp_pos(Ms(from.0.min(to.0)), dur);
            let b = clamp_pos(Ms(from.0.max(to.0)), dur);
            if a < b {
                next.region = Some(Region { from: a, to: b });
                reset_counters(&mut next);
                play_current_target(&mut next, ctx, &mut cmds);
            }
        }
        RepeatEvent::SetMode(mode) => {
            if next.mode != mode {
                next.mode = mode;
                next.region = None;
                next.two_key_pending_a = None;
                reset_counters(&mut next);
            }
        }
        RepeatEvent::SetPlan(plan) => {
            next.plan = if plan.passes.is_empty() {
                RepeatPlan::simple()
            } else {
                plan
            };
            reset_counters(&mut next);
        }
        RepeatEvent::SetLoops(loops) => {
            next.loops = loops;
        }
        RepeatEvent::SegmentsChanged => {
            reanchor_segment(&mut next, ctx);
        }
    }

    (next, cmds)
}

fn clamp_pos(pos: Ms, dur: Ms) -> Ms {
    Ms(pos.0.clamp(0, dur.0.max(0)))
}

const fn reset_counters(state: &mut RepeatState) {
    state.pass_index = 0;
    state.loop_index = 0;
}

fn alloc_token(state: &mut RepeatState) -> u64 {
    let tok = state.next_token;
    state.next_token = state.next_token.saturating_add(1);
    state.active_token = tok;
    tok
}

fn current_pass(state: &RepeatState) -> Pass {
    state
        .plan
        .passes
        .get(state.pass_index)
        .cloned()
        .unwrap_or_default()
}

fn resolve_rate_volume(pass: &Pass, ctx: &RepeatCtx<'_>) -> (f32, f32) {
    let rate = match pass.rate {
        PassValue::Default => ctx.toolbar_rate,
        PassValue::Fixed(r) => r,
    }
    .clamp(0.3, 3.0);
    let volume = match pass.volume {
        PassValue::Default => ctx.toolbar_volume,
        PassValue::Fixed(v) => v,
    }
    .clamp(0.0, 2.0);
    (rate, volume)
}

fn active_bounds(state: &RepeatState, ctx: &RepeatCtx<'_>) -> Option<(Ms, Ms)> {
    let dur = ctx.segments.media_duration();
    match state.mode {
        RepeatMode::Marked => {
            let seg = find_current_or_first_selected(state, ctx)?;
            let from = clamp_pos(seg.start, dur);
            let to = clamp_pos(seg.end, dur);
            (from < to).then_some((from, to))
        }
        RepeatMode::OneKey | RepeatMode::TwoKey => state
            .region
            .map(|r| (clamp_pos(r.from, dur), clamp_pos(r.to, dur)))
            .filter(|(a, b)| a < b),
        RepeatMode::Continuous => None,
    }
}

fn play_current_target(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    let pass = current_pass(state);
    let (rate, volume) = resolve_rate_volume(&pass, ctx);
    let dur = ctx.segments.media_duration();

    if let Some((from, to)) = active_bounds(state, ctx) {
        if state.mode == RepeatMode::Marked {
            if let Some(seg) = find_current_or_first_selected(state, ctx) {
                state.current_segment = Some(seg.id);
            }
        }
        let token = alloc_token(state);
        state.phase = Phase::Playing;
        state.pos = from;
        cmds.push(EngineCmd::PlayRange {
            from,
            to: Some(to),
            rate,
            volume,
            token,
        });
    } else if state.mode != RepeatMode::Marked && state.pos < dur {
        let token = alloc_token(state);
        state.phase = Phase::Playing;
        cmds.push(EngineCmd::PlayRange {
            from: state.pos,
            to: None,
            rate,
            volume,
            token,
        });
    } else {
        state.phase = Phase::Idle;
        cmds.push(EngineCmd::Stop);
    }
}

fn handle_range_finished(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    let Some((from, to)) = active_bounds(state, ctx) else {
        state.phase = Phase::Idle;
        cmds.push(EngineCmd::Stop);
        return;
    };

    let seg_dur = Ms((to.0 - from.0).max(0));
    let pass = current_pass(state);
    let pause_ms = pass.post_pause.resolve(seg_dur, ctx.custom_pause);
    if pause_ms.0 > 0 {
        let token = alloc_token(state);
        state.phase = Phase::WaitingPause;
        cmds.push(EngineCmd::Wait {
            ms: pause_ms,
            token,
        });
    } else {
        advance_after_pause(state, ctx, cmds);
    }
}

fn advance_after_pause(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    let pass_count = state.plan.passes.len().max(1);
    state.pass_index += 1;
    let mut finished_all_loops = false;

    if state.pass_index >= pass_count {
        state.pass_index = 0;
        if let Loops::Count(max_loops) = state.loops {
            state.loop_index = state.loop_index.saturating_add(1);
            if state.loop_index >= max_loops {
                finished_all_loops = true;
            }
        }
    }

    if !finished_all_loops {
        play_current_target(state, ctx, cmds);
        return;
    }

    match state.mode {
        RepeatMode::Marked => {
            if let Some(next_seg) = next_selected_segment(state, ctx) {
                state.current_segment = Some(next_seg.id);
                reset_counters(state);
                play_current_target(state, ctx, cmds);
            } else {
                state.phase = Phase::Idle;
                cmds.push(EngineCmd::Stop);
            }
        }
        RepeatMode::OneKey => {
            // PLY §2.2: after region loops finish, clear region and continue playback from region.to.
            let resume_from = state.region.map_or(state.pos, |r| r.to);
            state.region = None;
            reset_counters(state);
            state.pos = clamp_pos(resume_from, ctx.segments.media_duration());
            play_current_target(state, ctx, cmds);
        }
        RepeatMode::TwoKey => {
            // PLY §2.3: pause at region end.
            let end_pos = state.region.map_or(state.pos, |r| r.to);
            reset_counters(state);
            state.phase = Phase::Idle;
            state.pos = clamp_pos(end_pos, ctx.segments.media_duration());
            cmds.push(EngineCmd::Seek { to: state.pos });
            cmds.push(EngineCmd::Pause);
        }
        RepeatMode::Continuous => {
            state.phase = Phase::Idle;
            cmds.push(EngineCmd::Stop);
        }
    }
}

fn handle_action(
    state: &mut RepeatState,
    action: Action,
    ctx: &RepeatCtx<'_>,
    cmds: &mut Vec<EngineCmd>,
) {
    match action {
        Action::TransportToggle => match state.phase {
            Phase::Playing => {
                state.phase = Phase::PausedPlaying;
                cmds.push(EngineCmd::Pause);
            }
            Phase::PausedPlaying => {
                state.phase = Phase::Playing;
                cmds.push(EngineCmd::Resume);
            }
            Phase::WaitingPause => {
                state.phase = Phase::PausedAfterWait;
                cmds.push(EngineCmd::Pause);
            }
            Phase::PausedAfterWait => {
                // AT-PLY-007: resuming from post-pass pause skips remaining wait.
                advance_after_pause(state, ctx, cmds);
            }
            Phase::Idle => {
                play_current_target(state, ctx, cmds);
            }
        },
        Action::SeekRegionStart => {
            reset_counters(state);
            let dur = ctx.segments.media_duration();
            let target_from = active_bounds(state, ctx).map(|(from, _)| from).or_else(|| {
                find_current_or_first_selected(state, ctx).map(|s| clamp_pos(s.start, dur))
            });
            if let Some(from) = target_from {
                state.pos = from;
                play_current_target(state, ctx, cmds);
            }
        }
        Action::SegmentPrev => jump_prev_segment(state, ctx, cmds),
        Action::SegmentNext => jump_next_segment(state, ctx, cmds),
        Action::RepeatKey1 => match state.mode {
            RepeatMode::Marked | RepeatMode::Continuous => jump_prev_segment(state, ctx, cmds),
            RepeatMode::OneKey => one_key_left(state, ctx, cmds),
            RepeatMode::TwoKey => two_key_press(state, false, ctx, cmds),
        },
        Action::RepeatKey2 => match state.mode {
            RepeatMode::Marked | RepeatMode::Continuous => jump_next_segment(state, ctx, cmds),
            RepeatMode::OneKey => one_key_right(state, ctx, cmds),
            RepeatMode::TwoKey => two_key_press(state, true, ctx, cmds),
        },
    }
}

fn jump_prev_segment(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    state.region = None;
    reset_counters(state);
    let dur = ctx.segments.media_duration();
    if let Some(prev_seg) = prev_selected_segment(state, ctx) {
        state.current_segment = Some(prev_seg.id);
        state.pos = clamp_pos(prev_seg.start, dur);
        play_current_target(state, ctx, cmds);
    } else if let Some(first) = first_selected_segment(ctx) {
        // PLY §2.1: already on first segment -> replay first segment from start.
        state.current_segment = Some(first.id);
        state.pos = clamp_pos(first.start, dur);
        play_current_target(state, ctx, cmds);
    }
}

fn jump_next_segment(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    state.region = None;
    reset_counters(state);
    let dur = ctx.segments.media_duration();
    if let Some(next_seg) = next_selected_segment(state, ctx) {
        state.current_segment = Some(next_seg.id);
        state.pos = clamp_pos(next_seg.start, dur);
        play_current_target(state, ctx, cmds);
    } else if let Some(last) = last_selected_segment(ctx) {
        // PLY §2.1: already on last segment -> stop/pause at start of last segment.
        state.current_segment = Some(last.id);
        state.phase = Phase::Idle;
        state.pos = clamp_pos(last.start, dur);
        cmds.push(EngineCmd::Seek { to: state.pos });
        cmds.push(EngineCmd::Pause);
    }
}

fn one_key_left(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    let dur = ctx.segments.media_duration();
    let segs = ctx.segments.as_slice();
    if let Some(region) = state.region {
        // Expand left by one boundary.
        let new_from = segs
            .iter()
            .rev()
            .find(|s| s.start < region.from)
            .map_or(Ms(0), |s| s.start);
        let new_from = clamp_pos(new_from, dur);
        if new_from < region.to {
            state.region = Some(Region {
                from: new_from,
                to: region.to,
            });
            reset_counters(state);
            play_current_target(state, ctx, cmds);
        }
        return;
    }

    let pos = clamp_pos(state.pos, dur);
    let probe = Ms((pos.0 - 200).max(0));
    let mut start = segs
        .iter()
        .find(|s| s.start <= probe && probe < s.end)
        .or_else(|| segs.iter().rfind(|s| s.start <= probe))
        .map_or(Ms(0), |s| s.start);

    if pos.0 - start.0 < 600 {
        start = segs
            .iter()
            .rev()
            .find(|s| s.start < start)
            .map_or(Ms(0), |s| s.start);
    }

    let start = clamp_pos(start, dur);
    if start < pos {
        state.region = Some(Region {
            from: start,
            to: pos,
        });
        reset_counters(state);
        play_current_target(state, ctx, cmds);
    }
}

fn one_key_right(state: &mut RepeatState, ctx: &RepeatCtx<'_>, cmds: &mut Vec<EngineCmd>) {
    let dur = ctx.segments.media_duration();
    let segs = ctx.segments.as_slice();
    if let Some(region) = state.region {
        if let Some(next_seg) = segs.iter().find(|s| s.start >= region.to) {
            let from = clamp_pos(next_seg.start, dur);
            let to = clamp_pos(next_seg.end, dur);
            if from < to {
                state.region = Some(Region { from, to });
                reset_counters(state);
                play_current_target(state, ctx, cmds);
            }
        }
        return;
    }

    let pos = clamp_pos(state.pos, dur);
    let boundary = segs.iter().find(|s| s.end > pos).map_or(dur, |s| s.end);
    let boundary = clamp_pos(boundary, dur);
    if pos < boundary {
        state.region = Some(Region {
            from: pos,
            to: boundary,
        });
        reset_counters(state);
        play_current_target(state, ctx, cmds);
    }
}

fn two_key_press(
    state: &mut RepeatState,
    is_key2: bool,
    ctx: &RepeatCtx<'_>,
    cmds: &mut Vec<EngineCmd>,
) {
    let dur = ctx.segments.media_duration();
    let pos = clamp_pos(state.pos, dur);

    if state.region.is_some() {
        if is_key2 {
            state.region = None;
            state.two_key_pending_a = None;
            reset_counters(state);
            play_current_target(state, ctx, cmds);
        } else if pos < dur {
            state.region = Some(Region { from: pos, to: dur });
            state.two_key_pending_a = None;
            reset_counters(state);
            play_current_target(state, ctx, cmds);
        }
        return;
    }

    match state.two_key_pending_a {
        None => {
            state.two_key_pending_a = Some(pos);
        }
        Some(a) => {
            let from = Ms(a.0.min(pos.0));
            let to = Ms(a.0.max(pos.0));
            state.two_key_pending_a = None;
            if from < to {
                state.region = Some(Region { from, to });
                reset_counters(state);
                play_current_target(state, ctx, cmds);
            }
        }
    }
}

fn handle_click(
    state: &mut RepeatState,
    at: Ms,
    button: Button,
    on_highlighted: bool,
    segment_index: Option<usize>,
    ctx: &RepeatCtx<'_>,
    cmds: &mut Vec<EngineCmd>,
) {
    let dur = ctx.segments.media_duration();
    let at = clamp_pos(at, dur);

    if state.mode != RepeatMode::Marked {
        state.pos = at;
        reset_counters(state);
        play_current_target(state, ctx, cmds);
        return;
    }

    if let Some(idx) = segment_index {
        if let Some(seg) = ctx.segments.as_slice().get(idx) {
            state.current_segment = Some(seg.id);
            reset_counters(state);
            if on_highlighted && button == Button::Left && at < seg.end {
                let pass = current_pass(state);
                let (rate, volume) = resolve_rate_volume(&pass, ctx);
                let token = alloc_token(state);
                state.phase = Phase::Playing;
                state.pos = at;
                cmds.push(EngineCmd::PlayRange {
                    from: at,
                    to: Some(clamp_pos(seg.end, dur)),
                    rate,
                    volume,
                    token,
                });
            } else {
                play_current_target(state, ctx, cmds);
            }
        }
    }
}

fn reanchor_segment(state: &mut RepeatState, ctx: &RepeatCtx<'_>) {
    let segs = ctx.segments.as_slice();
    if let Some(id) = state.current_segment {
        if segs.iter().any(|s| s.id == id) {
            return;
        }
    }
    state.current_segment = segs
        .iter()
        .find(|s| s.selected && s.start <= state.pos && state.pos < s.end)
        .or_else(|| segs.iter().find(|s| s.selected))
        .map(|s| s.id);
    reset_counters(state);
}

fn first_selected_segment<'a>(ctx: &RepeatCtx<'a>) -> Option<&'a el_model::Segment> {
    ctx.segments.as_slice().iter().find(|s| s.selected)
}

fn last_selected_segment<'a>(ctx: &RepeatCtx<'a>) -> Option<&'a el_model::Segment> {
    ctx.segments.as_slice().iter().rfind(|s| s.selected)
}

fn find_current_or_first_selected<'a>(
    state: &RepeatState,
    ctx: &'a RepeatCtx<'_>,
) -> Option<&'a el_model::Segment> {
    let segs = ctx.segments.as_slice();
    if let Some(id) = state.current_segment {
        if let Some(found) = segs.iter().find(|s| s.id == id && s.selected) {
            return Some(found);
        }
    }
    first_selected_segment(ctx)
}

fn next_selected_segment<'a>(
    state: &RepeatState,
    ctx: &'a RepeatCtx<'_>,
) -> Option<&'a el_model::Segment> {
    let segs = ctx.segments.as_slice();
    let Some(cur_id) = state.current_segment else {
        return first_selected_segment(ctx);
    };
    let cur_idx = segs.iter().position(|s| s.id == cur_id)?;
    segs[cur_idx + 1..].iter().find(|s| s.selected)
}

fn prev_selected_segment<'a>(
    state: &RepeatState,
    ctx: &'a RepeatCtx<'_>,
) -> Option<&'a el_model::Segment> {
    let segs = ctx.segments.as_slice();
    let cur_id = state.current_segment?;
    let cur_idx = segs.iter().position(|s| s.id == cur_id)?;
    segs[..cur_idx].iter().rfind(|s| s.selected)
}
