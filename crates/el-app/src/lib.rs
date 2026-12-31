//! Application service layer orchestrating `EchoLoop` use cases.

pub mod dictation;
pub mod focus;
pub mod m3;
pub mod m5;
mod persistence;
mod repeat_plans;
pub mod speaking;
pub mod study;
mod subtitle_search;

use el_dsp::{
    auto_segment, compute_peaks, downsample_to_16khz_mono, encode_peaks_file, SegmentationParams,
};
use el_engine::{
    decode_to_pcm_cache, CpalOutput, CpalRecorder, EngineError, PcmCacheReader, PcmSource,
    TransportCmd, TransportEvent,
};
use el_model::{
    EditOp, Frames, IdSource, ModelError, Ms, SampleRate, Segment, SegmentId, SegmentList,
    SeqIdSource,
};
use el_repeat::{
    step, Action, Button, EngineCmd, Loops, Phase, Region, RepeatCtx, RepeatEvent, RepeatMode,
    RepeatState,
};
use el_storage::{Storage, StorageError};
use el_subtitle::{
    align_translations, decode_bytes, fill_text_by_overlap, parse_ass_str, parse_lrc_bytes,
    parse_srt_str, parse_vtt_str, Cue, DEFAULT_MIN_IOU,
};
use el_textkit::{split_bilingual_text, BilingualMode, TextkitError};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use ulid::Ulid;

/// Errors returned by [`AppService`].
#[derive(Debug, Error)]
pub enum AppServiceError {
    /// Storage error.
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),
    /// SQLite error.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Audio engine / decoding error.
    #[error("engine error: {0}")]
    Engine(#[from] EngineError),
    /// Courseware `.ecw` error.
    #[error("courseware error: {0}")]
    Courseware(#[from] el_courseware::CoursewareError),
    /// Local ASR transcription error.
    #[error("asr error: {0}")]
    Asr(#[from] el_asr::AsrError),
    /// Domain model error.
    #[error("model error: {0}")]
    Model(#[from] ModelError),
    /// Subtitle error.
    #[error("subtitle error: {0}")]
    Subtitle(#[from] el_subtitle::SubtitleError),
    /// Textkit error.
    #[error("textkit error: {0}")]
    Textkit(#[from] TextkitError),
    /// Filesystem I/O error.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// LIB-071: saved sentence no longer matches its source.
    #[error("saved sentence source changed")]
    ReviewChanged,
    /// No media workspace is currently open.
    #[error("no active media session")]
    NoActiveSession,
}

/// Snapshot of a segment returned to callers/UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentDto {
    /// Stringified segment ID.
    pub id: String,
    /// Start timestamp in milliseconds.
    pub start_ms: i64,
    /// End timestamp in milliseconds.
    pub end_ms: i64,
    /// Segment text.
    pub text: String,
    /// Translation text.
    pub translation: String,
    /// Whether segment is enabled in Marked repeat mode.
    pub selected: bool,
}

/// Snapshot returned after opening a media file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSnapshot {
    /// Diagnostic when opening the default output failed. Headless mode has no error.
    pub output_error: Option<String>,
    /// Media quick hash (used for `el://peaks/<quickHash>/<level>`).
    pub quick_hash: String,
    /// Display title.
    pub title: String,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Total duration in milliseconds.
    pub duration_ms: i64,
    /// Loaded segments.
    pub segments: Vec<SegmentDto>,
    /// Active repeat mode.
    pub repeat_mode: RepeatMode,
    /// Currently selected segment ID.
    pub current_segment_id: Option<String>,
    /// Current playback rate.
    pub rate: f32,
    /// Current playback volume.
    pub volume: f32,
}

/// Live playback & repeat state snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSnapshot {
    /// PLY-080: resolved speed for the current pass.
    pub effective_rate: f32,
    /// Current playhead position in milliseconds.
    pub pos_ms: i64,
    /// Whether audio is currently playing.
    pub is_playing: bool,
    /// Active repeat phase.
    pub phase: Phase,
    /// Active repeat mode.
    pub repeat_mode: RepeatMode,
    /// Currently highlighted segment ID.
    pub current_segment_id: Option<String>,
    /// Active A-B region, if any.
    pub region: Option<Region>,
    /// Built-in plan identifier (PLY-043).
    pub plan_id: String,
    /// Passes per round.
    pub pass_count: usize,
    /// Configured rounds, absent for unlimited.
    pub loop_count: Option<u16>,
    /// Subtitle visibility override for the current pass.
    pub text_view: el_repeat::TextView,
    /// Remaining post-pass wait in milliseconds.
    pub wait_ms: u32,
    /// Zero-based pass index.
    pub pass_index: usize,
    /// Zero-based loop index.
    pub loop_index: u16,
    /// Current playback rate.
    pub rate: f32,
    /// Current playback volume.
    pub volume: f32,
}

struct ActiveSession {
    workspace_id: String,
    quick_hash: String,
    pcm_path: PathBuf,
    sample_rate: SampleRate,
    duration_ms: Ms,
    segments: SegmentList,
    undo_stack: Vec<EditOp>,
    redo_stack: Vec<EditOp>,
    repeat_state: RepeatState,
    toolbar_rate: f32,
    toolbar_volume: f32,
    custom_pause: Ms,
    wait_deadline: Option<(std::time::Instant, u64)>,
    saved_loops_before_region: Option<Loops>,
    saved_mode_before_region: Option<RepeatMode>,
    output: Option<CpalOutput>,
}

/// Role of a manually loaded subtitle file (`SUB-021`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleRole {
    /// Original language text.
    Original,
    /// Translation text aligned by `IoU`.
    Translation,
    /// Bilingual cues split by `BilingualMode`.
    Bilingual,
}

/// Summary returned after loading a subtitle file (`SUB-023`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleLoadReport {
    /// Updated segments.
    pub segments: Vec<SegmentDto>,
    /// Detected character encoding.
    pub encoding: String,
    /// Number of translation/overlap cues matched.
    pub matched_cues: usize,
    /// Number of cues that did not meet the `IoU` threshold.
    pub unmatched_cues: usize,
}

/// Top-level application service coordinating storage, decoding, peaks, subtitles, and repeat.
pub struct AppService {
    study_timer: study::Timer,
    data_dir: PathBuf,
    storage: Storage,
    session: Option<ActiveSession>,
    recorder: Option<CpalRecorder>,
}

impl AppService {
    /// Initializes [`AppService`] with `data_dir` and opens `user.db`.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if `user.db` cannot be opened or migrated.
    pub fn new(data_dir: impl Into<PathBuf>) -> Result<Self, AppServiceError> {
        let data_dir = data_dir.into();
        let db_path = data_dir.join("user.db");
        let storage = Storage::open(&db_path)?;
        Ok(Self {
            data_dir,
            storage,
            session: None,
            recorder: None,
            study_timer: study::Timer::default(),
        })
    }

    /// Initializes [`AppService`] with an in-memory database for testing.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if SQLite initialization fails.
    pub fn new_in_memory(data_dir: impl Into<PathBuf>) -> Result<Self, AppServiceError> {
        let storage = Storage::open_in_memory()?;
        Ok(Self {
            data_dir: data_dir.into(),
            storage,
            session: None,
            recorder: None,
            study_timer: study::Timer::default(),
        })
    }

    /// Returns a reference to the persistent storage handle.
    pub const fn storage(&self) -> &Storage {
        &self.storage
    }

    /// Opens a media file: decodes to PCM cache, generates 3-level peaks, loads same-name LRC,
    /// and optionally opens the default `cpal` audio output device.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if decoding, peak generation, or segment validation fails.
    pub fn open_media(
        &mut self,
        media_path: &Path,
        headless: bool,
    ) -> Result<WorkspaceSnapshot, AppServiceError> {
        self.open_target(media_path, headless, None)
    }

    /// LIB-072: open the verified original sentence, paused at its start.
    ///
    /// # Errors
    /// Returns a source mismatch or ordinary media open error.
    pub fn open_review(
        &mut self,
        id: &str,
        headless: bool,
    ) -> Result<WorkspaceSnapshot, AppServiceError> {
        let target = if id.starts_with("focus-") {
            focus::list(&self.storage)?
                .into_iter()
                .map(|row| row.item)
                .find(|item| item.id == id)
        } else {
            m5::review_items(&self.storage, Some(id))?
                .pop()
                .filter(|item| !item.changed)
        }
        .ok_or(AppServiceError::ReviewChanged)?;
        self.open_target(Path::new(&target.path), headless, Some(&target))
    }

    fn open_target(
        &mut self,
        media_path: &Path,
        headless: bool,
        target: Option<&m5::ReviewItem>,
    ) -> Result<WorkspaceSnapshot, AppServiceError> {
        self.open_media_with_output(media_path, target, |reader| {
            if headless {
                Ok(None)
            } else {
                CpalOutput::open_default(Arc::new(reader)).map(Some)
            }
        })
    }

    fn playback_start(
        &self,
        saved: Option<persistence::PlaybackResume>,
        segments: &SegmentList,
        workspace: &str,
        target: Option<&m5::ReviewItem>,
    ) -> Result<persistence::PlaybackResume, AppServiceError> {
        let mut resume = saved.unwrap_or_else(|| {
            let defaults = self.storage.get_settings().unwrap_or_default().playback;
            persistence::PlaybackResume {
                pos_ms: Ms(0),
                segment_id: None,
                repeat_mode: RepeatMode::from_name(&defaults.default_repeat_mode),
                rate: defaults.default_rate,
                volume: defaults.default_volume,
            }
        });
        if let Some(item) = target {
            let id = parse_segment_id(&item.segment_id)?;
            let segment = segments
                .as_slice()
                .iter()
                .find(|s| workspace == item.workspace && s.id == id && s.text == item.snapshot_text)
                .ok_or(AppServiceError::ReviewChanged)?;
            resume.pos_ms = segment.start;
            resume.segment_id = Some(id);
            resume.repeat_mode = RepeatMode::Marked;
        } else if resume.segment_id.is_none() {
            resume.segment_id = segments.as_slice().first().map(|s| s.id);
        }
        Ok(resume)
    }

    fn open_media_with_output(
        &mut self,
        media_path: &Path,
        target: Option<&m5::ReviewItem>,
        open_output: impl FnOnce(PcmCacheReader) -> Result<Option<CpalOutput>, EngineError>,
    ) -> Result<WorkspaceSnapshot, AppServiceError> {
        let pcm_dir = self.data_dir.join("cache").join("pcm");
        let peaks_dir = self.data_dir.join("cache").join("peaks");
        fs::create_dir_all(&peaks_dir)?;

        let info = decode_to_pcm_cache(media_path, &pcm_dir, 1, None)?;
        if target.is_some_and(|item| item.hash != info.quick_hash) {
            return Err(AppServiceError::ReviewChanged);
        }
        let reader = PcmCacheReader::open(&info.pcm_path)?;
        let header = reader.header();
        let sample_rate = SampleRate(header.sample_rate);
        let duration_ms = Frames(header.written_frames).to_ms(sample_rate);

        let peaks_path = peaks_dir.join(format!("{}.peaks", info.quick_hash));
        let title = media_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_string();

        let loaded = persistence::load_or_create_workspace(
            &self.storage,
            &info.quick_hash,
            media_path,
            duration_ms,
            &title,
        )?;

        let segments = ensure_peaks_and_segments(
            &mut self.storage,
            &reader,
            &peaks_path,
            media_path,
            duration_ms,
            &loaded.workspace_id,
            loaded.segments,
        )?;

        let persistence::PlaybackResume {
            pos_ms: resume_pos,
            segment_id: resume_seg,
            repeat_mode: resume_mode,
            rate: resume_rate,
            volume: resume_vol,
        } = self.playback_start(loaded.resume, &segments, &loaded.workspace_id, target)?;

        // PLY-007, TODO(Q-006): preserve editing when the default device is unavailable.
        let (mut output, output_error) = match open_output(reader) {
            Ok(device) => (device, None),
            Err(err) => (None, Some(err.to_string())),
        };

        if let Some(out) = &mut output {
            let frame = resume_pos.to_frames(sample_rate).0;
            let _ = out.cmd_tx.push(TransportCmd::Seek { frame });
            out.telemetry
                .position_frame
                .store(frame, std::sync::atomic::Ordering::Relaxed);
        }
        let (plan, loops) = repeat_plans::restore(&self.storage, &loaded.workspace_id)?;
        let repeat_state = RepeatState {
            review_target: target.and(resume_seg),
            plan,
            loops,
            mode: resume_mode,
            current_segment: resume_seg,
            pos: resume_pos,
            ..RepeatState::default()
        };

        let snapshot = WorkspaceSnapshot {
            output_error,
            quick_hash: info.quick_hash.clone(),
            title,
            sample_rate: header.sample_rate,
            duration_ms: duration_ms.0,
            segments: segments_to_dtos(&segments),
            repeat_mode: repeat_state.mode,
            current_segment_id: repeat_state.current_segment.map(|id| id.0.to_string()),
            rate: resume_rate,
            volume: resume_vol,
        };

        self.session = Some(ActiveSession {
            workspace_id: loaded.workspace_id,
            quick_hash: info.quick_hash,
            pcm_path: info.pcm_path,
            sample_rate,
            duration_ms,
            segments,
            undo_stack: loaded.undo_stack,
            redo_stack: loaded.redo_stack,
            repeat_state,
            toolbar_rate: resume_rate,
            toolbar_volume: resume_vol,
            custom_pause: Ms(800),
            wait_deadline: None,
            saved_loops_before_region: None,
            saved_mode_before_region: None,
            output,
        });

        Ok(snapshot)
    }

    /// Dispatches a semantic repeat [`Action`] and forwards resulting commands to the audio engine.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn dispatch_action(&mut self, action: Action) -> Result<PlaybackSnapshot, AppServiceError> {
        if action == Action::PreparePractice {
            self.clear_region()?;
        }
        if matches!(action, Action::SegmentPrev | Action::SegmentNext) {
            if let Some(session) = self.session.as_mut() {
                if let Some(prev_loops) = session.saved_loops_before_region.take() {
                    session.repeat_state.loops = prev_loops;
                }
                if let Some(prev_mode) = session.saved_mode_before_region.take() {
                    session.repeat_state.mode = prev_mode;
                }
                session.repeat_state.region = None;
            }
        }
        self.apply_repeat_event(RepeatEvent::Action(action))
    }

    /// Cycles repeat modes using the current service state (KEY, Alt+F).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn cycle_repeat_mode(&mut self) -> Result<PlaybackSnapshot, AppServiceError> {
        let mode = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?
            .repeat_state
            .mode;
        self.set_repeat_mode(mode.next())
    }

    /// Switches the active [`RepeatMode`].
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn set_repeat_mode(
        &mut self,
        mode: RepeatMode,
    ) -> Result<PlaybackSnapshot, AppServiceError> {
        if let Some(session) = self.session.as_mut() {
            if let Some(prev_loops) = session.saved_loops_before_region.take() {
                session.repeat_state.loops = prev_loops;
            }
            session.saved_mode_before_region = None;
            session.repeat_state.region = None;
        }
        self.apply_repeat_event(RepeatEvent::SetMode(mode))
    }

    /// Handles a waveform click.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn click_waveform(
        &mut self,
        at_ms: i64,
        button: Button,
        highlighted: bool,
        segment_index: Option<usize>,
    ) -> Result<PlaybackSnapshot, AppServiceError> {
        if let Some(session) = self.session.as_mut() {
            if button == Button::Left && session.saved_mode_before_region.is_some() {
                if let Some(prev_loops) = session.saved_loops_before_region.take() {
                    session.repeat_state.loops = prev_loops;
                }
                if let Some(prev_mode) = session.saved_mode_before_region.take() {
                    session.repeat_state.mode = prev_mode;
                }
                session.repeat_state.region = None;
            }
        }
        self.apply_repeat_event(RepeatEvent::Click {
            at: Ms(at_ms),
            button,
            on_highlighted: highlighted,
            segment_index,
        })
    }

    /// Updates playback rate (`0.3..=3.0`) and persists playback state.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn set_rate(&mut self, rate: f32) -> Result<f32, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        session.toolbar_rate = rate.clamp(0.3, 3.0);
        // PLY-042: toolbar changes apply to inherited values only.
        let inherits = session
            .repeat_state
            .active_pass()
            .is_none_or(|pass| matches!(pass.rate, el_repeat::PassValue::Default));
        if let Some(out) = session.output.as_mut().filter(|_| inherits) {
            let _ = out.cmd_tx.push(TransportCmd::SetRate(session.toolbar_rate));
        }
        let _ = persistence::save_playback_state(
            &self.storage,
            &session.workspace_id,
            &session.repeat_state,
            session.saved_mode_before_region,
            session.toolbar_rate,
            session.toolbar_volume,
        );
        Ok(session.toolbar_rate)
    }

    /// Updates playback volume (`0.0..=2.0`) and persists playback state.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn set_volume(&mut self, volume: f32) -> Result<f32, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        session.toolbar_volume = volume.clamp(0.0, 2.0);
        // PLY-042: toolbar changes apply to inherited values only.
        let inherits = session
            .repeat_state
            .active_pass()
            .is_none_or(|pass| matches!(pass.volume, el_repeat::PassValue::Default));
        if let Some(out) = session.output.as_mut().filter(|_| inherits) {
            let _ = out
                .cmd_tx
                .push(TransportCmd::SetVolume(session.toolbar_volume));
        }
        let _ = persistence::save_playback_state(
            &self.storage,
            &session.workspace_id,
            &session.repeat_state,
            session.saved_mode_before_region,
            session.toolbar_rate,
            session.toolbar_volume,
        );
        Ok(session.toolbar_volume)
    }

    /// Reads or updates the SEG-024 preference.
    ///
    /// # Errors
    /// Returns database errors.
    pub fn boundary_audition(&self, enabled: Option<bool>) -> Result<bool, AppServiceError> {
        let mut settings = self.storage.get_settings()?;
        if let Some(value) = enabled {
            settings.playback.boundary_audition = value;
            self.storage.set_settings(&settings)?;
        }
        Ok(settings.playback.boundary_audition)
    }

    /// Queues a SEG-024 preview independently of the repeat machine.
    ///
    /// # Errors
    /// Returns an error if no session is open or settings cannot be read.
    pub fn preview_boundary(&mut self, at: Ms) -> Result<(), AppServiceError> {
        if !self.boundary_audition(None)? {
            return Ok(());
        }
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        if let Some(out) = session.output.as_mut() {
            let _ = out.cmd_tx.push(TransportCmd::Audition {
                center: at.to_frames(session.sample_rate).0,
                volume: session.toolbar_volume,
            });
        }
        Ok(())
    }

    /// Removes a sentence marker via the SEG-020 undo log.
    ///
    /// # Errors
    /// Returns errors for missing segments or failed persistence.
    pub fn delete_segment(&mut self, segment_id: &str) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let (next, op) = session.segments.delete(parse_segment_id(segment_id)?)?;
        commit_segment_edit(&mut self.storage, session, next, op)
    }

    /// Saves a bilingual correction if the displayed text is still current (CWE-010).
    ///
    /// # Errors
    /// Returns a conflict for stale drafts or propagates storage errors.
    pub fn edit_subtitle(
        &mut self,
        segment_id: &str,
        previous_text: &str,
        previous_translation: &str,
        text: &str,
        translation: &str,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let id = parse_segment_id(segment_id)?;
        let current = session.segments.get(id).ok_or(ModelError::NotFound)?;
        if current.text != previous_text || current.translation != previous_translation {
            return Err(ModelError::EditConflict.into());
        }
        let (next, op) = session.segments.edit_subtitle(id, text, translation)?;
        commit_segment_edit(&mut self.storage, session, next, op)
    }

    /// Splits the segment containing `at_ms` (`F5` / `Mod+Click`, `T-203`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no segment contains `at_ms` or split violates minimum duration.
    pub fn split_segment_at(&mut self, at_ms: i64) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let at = Ms(at_ms);
        let target = session
            .segments
            .as_slice()
            .iter()
            .find(|s| s.start < at && at < s.end)
            .map(|s| s.id)
            .ok_or(ModelError::NotFound)?;

        let mut ids = SeqIdSource::new(next_seq_seed(&session.segments));
        let (next_list, op) = session.segments.split(target, at, &mut ids)?;
        commit_segment_edit(&mut self.storage, session, next_list, op)
    }

    /// Merges `segment_id` with the previous segment (`F10`, `T-203`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if the segment is not found or has no previous neighbor.
    pub fn merge_prev_segment(
        &mut self,
        segment_id: &str,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let id = parse_segment_id(segment_id)?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let mut ids = SeqIdSource::new(next_seq_seed(&session.segments));
        let (next_list, op) = session.segments.merge_prev(id, &mut ids)?;
        commit_segment_edit(&mut self.storage, session, next_list, op)
    }

    /// Merges `segment_id` with the next segment (`F11`, `T-203`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if the segment is not found or has no next neighbor.
    pub fn merge_next_segment(
        &mut self,
        segment_id: &str,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let id = parse_segment_id(segment_id)?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let mut ids = SeqIdSource::new(next_seq_seed(&session.segments));
        let (next_list, op) = session.segments.merge_next(id, &mut ids)?;
        commit_segment_edit(&mut self.storage, session, next_list, op)
    }

    /// Moves a segment's `"start"` or `"end"` boundary to `to_ms` with undo/redo & persistence.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open, the segment is missing, or the new boundary is invalid.
    pub fn move_segment_boundary(
        &mut self,
        segment_id: &str,
        edge: &str,
        to_ms: i64,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let id = parse_segment_id(segment_id)?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let (next_list, op) = session
            .segments
            .adjust_boundary(id, edge == "start", Ms(to_ms))?;
        commit_segment_edit(&mut self.storage, session, next_list, op)
    }

    /// Shifts all segment boundaries by `delta_ms` with undo/redo and persistence.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or the shift fails.
    pub fn shift_all_segments(
        &mut self,
        delta_ms: i64,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let (next_list, op) = session.segments.shift_all(delta_ms)?;
        commit_segment_edit(&mut self.storage, session, next_list, op)
    }

    /// Undoes the last segment edit (`Mod+Z`, `T-203`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or applying the inverse edit fails.
    pub fn undo_segment_edit(&mut self) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        if let Some(op) = session.undo_stack.last() {
            let reanchor = !is_subtitle_edit(op);
            let next_list = apply_history(&session.segments, &op.inverse())?;
            persistence::save_history(
                &mut self.storage,
                &session.workspace_id,
                &next_list,
                Some((session.redo_stack.len() + 1, None)),
            )?;
            if let Some(op) = session.undo_stack.pop() {
                session.redo_stack.push(op);
            }
            session.segments = next_list;
            if reanchor {
                reanchor_after_edit(session);
            }
        }
        Ok(segments_to_dtos(&session.segments))
    }

    /// SEG-002: report duration outliers in timeline order without changing segments.
    ///
    /// # Errors
    /// Returns an error if no media is open.
    pub fn review_segments(
        &self,
        min_segment_ms: u32,
    ) -> Result<Vec<(String, String)>, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        // TODO(Q-012) Advisory only. Do not reject long sentences or split them.
        let lower = Ms(i64::from(min_segment_ms.clamp(150, 10000)));
        Ok(session
            .segments
            .as_slice()
            .iter()
            .filter_map(|seg| {
                let kind = if seg.duration() < lower {
                    "short"
                } else if seg.duration() > Ms(12000) {
                    "long"
                } else {
                    return None;
                };
                Some((seg.id.0.to_string(), kind.to_owned()))
            })
            .collect())
    }

    /// SEG-022: reuse the active recording's verified waveform instead of decoding PCM.
    ///
    /// # Errors
    /// Returns an error for a missing workspace or missing/invalid peak file.
    pub fn pause_centers(
        &self,
        noise_threshold: u16,
        min_pause_ms: u32,
    ) -> Result<Vec<u32>, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        let path = self
            .data_dir
            .join("cache/peaks")
            .join(format!("{}.peaks", session.quick_hash));
        let bytes = fs::read(path)?;
        let level = el_dsp::extract_level_bytes(&bytes, 0).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid waveform cache")
        })?;
        Ok(el_dsp::peaks::pause_centers(
            level,
            session.sample_rate.0,
            noise_threshold.clamp(500, 15000),
            min_pause_ms.clamp(10, 6000),
        ))
    }

    /// Previews smart segmentation without modifying the workspace (`SEG-002`, `AT-SEG-008`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or reading the PCM cache fails.
    pub fn preview_auto_segment(
        &self,
        params: SegmentationParams,
        range: Option<(i64, i64)>,
    ) -> Result<Vec<(i64, i64)>, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        let mono_16k = read_16khz_mono(&session.pcm_path)?;
        let ms_range = range.map(|(a, b)| (Ms(a), Ms(b)));
        let intervals = auto_segment(&mono_16k, params, ms_range);
        Ok(intervals.into_iter().map(|(s, e)| (s.0, e.0)).collect())
    }

    /// Applies smart segmentation (full or regional) with overlap-based text migration (`SEG-003`, `SEG-005`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or segmentation violates `SegmentList` invariants.
    pub fn apply_auto_segment(
        &mut self,
        params: SegmentationParams,
        range: Option<(i64, i64)>,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let mono_16k = read_16khz_mono(&session.pcm_path)?;
        let ms_range = range.map(|(a, b)| (Ms(a), Ms(b)));
        let intervals = auto_segment(&mono_16k, params, ms_range);

        let mut ids = SeqIdSource::new(next_seq_seed(&session.segments));
        let mut new_segs: Vec<Segment> = intervals
            .into_iter()
            .map(|(start, end)| Segment {
                id: ids.next_id(),
                origin: Vec::new(),
                start,
                end,
                text: String::new(),
                translation: String::new(),
                note: String::new(),
                speaker: None,
                selected: true,
                check_text: None,
                needs_text: true,
                words: Vec::new(),
            })
            .collect();

        migrate_text_by_overlap(session.segments.as_slice(), &mut new_segs);

        if let Some((from, to)) = range {
            let (next_list, op) = session.segments.replace_range(Ms(from), Ms(to), new_segs)?;
            commit_segment_edit(&mut self.storage, session, next_list, op)
        } else {
            let next_list = SegmentList::new(new_segs, session.duration_ms)?;
            let op = EditOp {
                index: 0,
                removed: session.segments.as_slice().to_vec(),
                inserted: next_list.as_slice().to_vec(),
            };
            commit_segment_edit(&mut self.storage, session, next_list, op)
        }
    }

    /// Loads an external subtitle file as Original, Translation, or Bilingual (`SUB-021`–`023`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or subtitle decoding/parsing fails.
    pub fn load_subtitle_file(
        &mut self,
        path: &Path,
        role: SubtitleRole,
        replace_timing: bool,
        bilingual_mode: Option<BilingualMode>,
        learning_language: &str,
    ) -> Result<SubtitleLoadReport, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let bytes = fs::read(path)?;
        let (mut cues, encoding) = parse_subtitle_file_cues(path, &bytes, session.duration_ms)?;

        let mut split_translations: Vec<String> = Vec::new();
        if role == SubtitleRole::Bilingual {
            let mode = bilingual_mode.unwrap_or(BilingualMode::LanguageDetect);
            for cue in &mut cues {
                let (orig, trans) = split_bilingual_text(&cue.text, mode, learning_language)?;
                cue.text = orig;
                split_translations.push(trans);
            }
        }

        let (matched_cues, unmatched_cues) = match role {
            SubtitleRole::Translation => {
                let mut segs = session.segments.as_slice().to_vec();
                let rep = align_translations(&mut segs, &cues, DEFAULT_MIN_IOU);
                let next_list = SegmentList::new(segs, session.duration_ms)?;
                let op = EditOp {
                    index: 0,
                    removed: session.segments.as_slice().to_vec(),
                    inserted: next_list.as_slice().to_vec(),
                };
                commit_segment_edit(&mut self.storage, session, next_list, op)?;
                (rep.matched_cues, rep.unmatched_cues.len())
            }
            SubtitleRole::Original | SubtitleRole::Bilingual if replace_timing => {
                let mut ids = SeqIdSource::new(next_seq_seed(&session.segments));
                let segs: Vec<Segment> = cues
                    .iter()
                    .enumerate()
                    .map(|(idx, cue)| Segment {
                        id: ids.next_id(),
                        origin: Vec::new(),
                        start: cue.start,
                        end: Ms(cue.end.0.min(session.duration_ms.0)),
                        text: cue.text.clone(),
                        translation: split_translations.get(idx).cloned().unwrap_or_default(),
                        note: String::new(),
                        speaker: cue.speaker.clone(),
                        selected: true,
                        check_text: None,
                        needs_text: false,
                        words: cue.words.clone(),
                    })
                    .filter(|s| s.end.0 - s.start.0 >= 50)
                    .collect();
                let count = segs.len();
                let next_list = SegmentList::new(segs, session.duration_ms)?;
                let op = EditOp {
                    index: 0,
                    removed: session.segments.as_slice().to_vec(),
                    inserted: next_list.as_slice().to_vec(),
                };
                commit_segment_edit(&mut self.storage, session, next_list, op)?;
                (count, 0)
            }
            SubtitleRole::Original | SubtitleRole::Bilingual => {
                let mut segs = session.segments.as_slice().to_vec();
                let rep = fill_text_by_overlap(&mut segs, &cues);
                if role == SubtitleRole::Bilingual {
                    let trans_cues: Vec<Cue> = cues
                        .iter()
                        .zip(split_translations)
                        .map(|(c, t)| Cue {
                            start: c.start,
                            end: c.end,
                            text: t,
                            speaker: c.speaker.clone(),
                            words: Vec::new(),
                        })
                        .collect();
                    let _ = align_translations(&mut segs, &trans_cues, DEFAULT_MIN_IOU);
                }
                let next_list = SegmentList::new(segs, session.duration_ms)?;
                let op = EditOp {
                    index: 0,
                    removed: session.segments.as_slice().to_vec(),
                    inserted: next_list.as_slice().to_vec(),
                };
                commit_segment_edit(&mut self.storage, session, next_list, op)?;
                (rep.matched_cues, rep.unmatched_cues.len())
            }
        };

        Ok(SubtitleLoadReport {
            segments: segments_to_dtos(&session.segments),
            encoding,
            matched_cues,
            unmatched_cues,
        })
    }

    /// Batch-splits bilingual `text` on existing segments (`SUB-033`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or language detection is disabled.
    pub fn split_bilingual_segments(
        &mut self,
        mode: BilingualMode,
        learning_language: &str,
        preview_only: bool,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let mut segs = session.segments.as_slice().to_vec();
        for seg in &mut segs {
            let (orig, trans) = split_bilingual_text(&seg.text, mode, learning_language)?;
            seg.text = orig;
            if !trans.is_empty() {
                seg.translation = trans;
            }
        }
        let next_list = SegmentList::new(segs, session.duration_ms)?;
        if preview_only {
            return Ok(segments_to_dtos(&next_list));
        }
        let op = EditOp {
            index: 0,
            removed: session.segments.as_slice().to_vec(),
            inserted: next_list.as_slice().to_vec(),
        };
        commit_segment_edit(&mut self.storage, session, next_list, op)
    }

    /// Redoes the last undone segment edit (`Mod+Shift+Z` / `Mod+Y`, `T-203`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is open or applying the edit fails.
    pub fn redo_segment_edit(&mut self) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        if let Some(op) = session.redo_stack.last() {
            let reanchor = !is_subtitle_edit(op);
            let next_list = apply_history(&session.segments, op)?;
            persistence::save_history(
                &mut self.storage,
                &session.workspace_id,
                &next_list,
                Some((session.redo_stack.len() - 1, None)),
            )?;
            if let Some(op) = session.redo_stack.pop() {
                session.undo_stack.push(op);
            }
            session.segments = next_list;
            if reanchor {
                reanchor_after_edit(session);
            }
        }
        Ok(segments_to_dtos(&session.segments))
    }

    /// Polls audio engine events and returns the latest [`PlaybackSnapshot`].
    pub fn poll_playback(&mut self) -> Option<PlaybackSnapshot> {
        let session = self.session.as_mut()?;

        let mut finished_tokens = Vec::new();
        if let Some(out) = session.output.as_mut() {
            let frame = out
                .telemetry
                .position_frame
                .load(std::sync::atomic::Ordering::Relaxed);
            session.repeat_state.pos = Frames(frame).to_ms(session.sample_rate);
            if session.repeat_state.mode != RepeatMode::Marked {
                let segments = session.segments.as_slice();
                let idx = segments.partition_point(|seg| seg.start <= session.repeat_state.pos);
                session.repeat_state.current_segment =
                    segments.get(idx.saturating_sub(1)).map(|seg| seg.id);
            }
            while let Ok(ev) = out.evt_rx.pop() {
                match ev {
                    TransportEvent::RangeFinished { token } => finished_tokens.push(token),
                }
            }
        }

        for token in finished_tokens {
            let ctx = RepeatCtx {
                segments: &session.segments,
                toolbar_rate: session.toolbar_rate,
                toolbar_volume: session.toolbar_volume,
                custom_pause: session.custom_pause,
            };
            let (next_state, cmds) = step(
                &session.repeat_state,
                RepeatEvent::RangeFinished { token },
                &ctx,
            );
            session.repeat_state = next_state;
            forward_cmds(session, &cmds);
        }

        if let Some((deadline, token)) = session.wait_deadline {
            if std::time::Instant::now() >= deadline {
                session.wait_deadline = None;
                let ctx = RepeatCtx {
                    segments: &session.segments,
                    toolbar_rate: session.toolbar_rate,
                    toolbar_volume: session.toolbar_volume,
                    custom_pause: session.custom_pause,
                };
                let (next_state, cmds) = step(
                    &session.repeat_state,
                    RepeatEvent::PauseElapsed { token },
                    &ctx,
                );
                session.repeat_state = next_state;
                forward_cmds(session, &cmds);
            }
        }

        Some(build_playback_snapshot(session))
    }

    /// Returns the active media quick hash, if any.
    pub fn active_quick_hash(&self) -> Option<&str> {
        self.session.as_ref().map(|s| s.quick_hash.as_str())
    }

    /// Returns the active workspace ID, if any.
    pub fn active_workspace_id(&self) -> Option<&str> {
        self.session.as_ref().map(|s| s.workspace_id.as_str())
    }

    /// Returns the filesystem path of the active workspace's media file, if any.
    pub fn active_media_path(&self) -> Option<std::path::PathBuf> {
        let ws_id = self.active_workspace_id()?;
        let path_str: String = self
            .storage
            .conn()
            .query_row(
                "SELECT m.path FROM workspace w JOIN media_file m ON m.id=w.media_id WHERE w.id = ?1",
                [ws_id],
                |r| r.get(0),
            )
            .ok()?;
        Some(std::path::PathBuf::from(path_str))
    }

    /// Returns `(segment_id, text)` pairs for all segments in the active session.
    pub fn active_segment_references(&self) -> Vec<(String, String)> {
        self.session.as_ref().map_or_else(Vec::new, |s| {
            s.segments
                .as_slice()
                .iter()
                .map(|seg| (seg.id.0.to_string(), seg.text.clone()))
                .collect()
        })
    }

    /// Lists available audio input device names.
    pub fn list_input_devices() -> Vec<String> {
        CpalRecorder::list_input_devices()
    }

    /// Starts microphone recording (`T-601`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no default input device is available.
    pub fn start_recording(&mut self) -> Result<(), AppServiceError> {
        self.start_recording_with_device(None)
    }

    /// Starts microphone recording on an optional preferred input device.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no input device is available.
    pub fn start_recording_with_device(
        &mut self,
        device_name: Option<String>,
    ) -> Result<(), AppServiceError> {
        let rec = CpalRecorder::start_with_device(device_name)?;
        self.recorder = Some(rec);
        Ok(())
    }

    /// Cancels an active recording without scoring and releases the microphone.
    pub fn cancel_recording(&mut self) {
        self.recorder = None;
    }

    /// Returns the current RMS microphone input level (`0.0..=1.0`).
    pub fn recording_level(&self) -> f32 {
        self.recorder
            .as_ref()
            .map_or(0.0, CpalRecorder::current_level)
    }

    /// Stops recording, scores it against `segment_id` using Tier B prosody, and persists the result (`T-602`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session/recorder is active or scoring/saving fails.
    /// Stops recording, saves WAV, scores against the segment (or custom sub-range), and persists to SQLite (`T-602`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no recording is active, segment is missing, or persistence fails.
    pub fn stop_recording_and_score(
        &mut self,
        segment_id: &str,
    ) -> Result<speaking::SpeakingScoreSummary, AppServiceError> {
        self.stop_recording_and_score_range(segment_id, None, None)
    }

    /// Stops recording and scores against `[start_ms, end_ms)` when provided, otherwise the full segment.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no recording is active, segment is missing, or persistence fails.
    pub fn stop_recording_and_score_range(
        &mut self,
        segment_id: &str,
        start_ms: Option<Ms>,
        end_ms: Option<Ms>,
    ) -> Result<speaking::SpeakingScoreSummary, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        let rec = self
            .recorder
            .take()
            .ok_or(AppServiceError::NoActiveSession)?;
        let (rec_rate, rec_samples) = rec.stop();
        let target_id = parse_segment_id(segment_id)?;
        let seg = session
            .segments
            .as_slice()
            .iter()
            .find(|s| s.id == target_id)
            .ok_or(ModelError::NotFound)?;

        let ref_start = start_ms.unwrap_or(seg.start).max(seg.start);
        let ref_end = end_ms.unwrap_or(seg.end).min(seg.end);
        let (ref_start, ref_end) = if ref_end > ref_start {
            (ref_start, ref_end)
        } else {
            (seg.start, seg.end)
        };

        speaking::save_and_score_recording(
            &self.storage,
            &self.data_dir,
            &session.workspace_id,
            segment_id,
            seg,
            &session.pcm_path,
            ref_start,
            ref_end,
            rec_rate,
            &rec_samples,
        )
    }

    /// Returns the normalized reference waveform envelope (`0..=1`) for a segment or sub-range.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active, segment is missing, or PCM reading fails.
    pub fn reference_waveform(
        &self,
        segment_id: &str,
        start_ms: Option<Ms>,
        end_ms: Option<Ms>,
    ) -> Result<Vec<f32>, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        let target_id = parse_segment_id(segment_id)?;
        let seg = session
            .segments
            .as_slice()
            .iter()
            .find(|s| s.id == target_id)
            .ok_or(ModelError::NotFound)?;

        let ref_start = start_ms.unwrap_or(seg.start).max(seg.start);
        let ref_end = end_ms.unwrap_or(seg.end).min(seg.end);
        let (ref_start, ref_end) = if ref_end > ref_start {
            (ref_start, ref_end)
        } else {
            (seg.start, seg.end)
        };
        speaking::extract_segment_wave(&session.pcm_path, ref_start, ref_end, 240)
    }

    /// Exports selected segments with repeat passes and optional synced `.lrc` (`T-704`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active, PCM reading fails, or export fails.
    pub fn export_active_segments_wav(
        &self,
        out_wav: &Path,
        with_lrc: bool,
        repeat_count: u8,
        pause_ms: i64,
    ) -> Result<el_export::ExportSummary, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        let reader = Arc::new(PcmCacheReader::open(&session.pcm_path)?);
        let plan = el_repeat::RepeatPlan {
            id: "export".to_string(),
            name: "export".to_string(),
            builtin: false,
            passes: vec![el_repeat::Pass::default(); usize::from(repeat_count.max(1))],
        };
        let out_lrc = with_lrc.then(|| out_wav.with_extension("lrc"));
        el_export::export_segments_to_wav(
            reader,
            &session.segments,
            &plan,
            out_wav,
            out_lrc.as_deref(),
            Ms(pause_ms.max(0)),
        )
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))
    }

    /// Exports the active workspace and embedded media into a `.ecw` courseware package (`T-702`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active, media reading fails, or zip writing fails.
    pub fn export_courseware_ecw(
        &self,
        out_ecw: &Path,
        title: &str,
    ) -> Result<usize, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        let media_path_str: String = self.storage.conn().query_row(
            "SELECT m.path FROM workspace w JOIN media_file m ON m.id=w.media_id WHERE w.id = ?1",
            [&session.workspace_id],
            |r| r.get(0),
        )?;
        let media_path = Path::new(&media_path_str);
        let media_bytes = fs::read(media_path)?;
        let file_name = media_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("audio.mp3")
            .to_string();
        let manifest = el_courseware::CoursewareManifest {
            format_version: el_courseware::CURRENT_FORMAT_VERSION,
            id: ulid::Ulid::new().to_string(),
            title: if title.trim().is_empty() {
                file_name.clone()
            } else {
                title.trim().to_string()
            },
            language: "en".to_string(),
            media: el_courseware::CoursewareMedia {
                mode: "embedded".to_string(),
                path: format!("media/{file_name}"),
                file_name,
                sha256: el_courseware::sha256_hex(&media_bytes),
                duration_ms: session.duration_ms.0,
                kind: "audio".to_string(),
                extra: serde_json::Map::new(),
            },
            extra: serde_json::Map::new(),
        };
        el_courseware::write_ecw(out_ecw, &manifest, &session.segments, Some(&media_bytes))?;
        Ok(session.segments.as_slice().len())
    }

    /// Opens an `.ecw` courseware package, extracts embedded media, and loads its segments (`T-702`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if the `.ecw` archive is invalid or media decoding fails.
    pub fn import_courseware_ecw(
        &mut self,
        ecw_path: &Path,
        headless: bool,
    ) -> Result<WorkspaceSnapshot, AppServiceError> {
        let loaded = el_courseware::read_ecw(ecw_path)?;
        let media_bytes = loaded.embedded_media.ok_or_else(|| {
            AppServiceError::Courseware(el_courseware::CoursewareError::MissingEntry(
                loaded.manifest.media.path.clone(),
            ))
        })?;
        let cw_dir = self.data_dir.join("courseware").join(&loaded.manifest.id);
        fs::create_dir_all(&cw_dir)?;
        let media_file = cw_dir.join(&loaded.manifest.media.file_name);
        fs::write(&media_file, media_bytes)?;

        let mut ws = self.open_media(&media_file, headless)?;
        let mut ids = fresh_id_source();
        let remapped: Vec<Segment> = loaded
            .segments
            .as_slice()
            .iter()
            .map(|s| {
                let mut cloned = s.clone();
                cloned.id = ids.next_id();
                cloned
            })
            .collect();
        let list = SegmentList::new(remapped, Ms(ws.duration_ms))?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        persistence::save_segments(&mut self.storage, &session.workspace_id, &list)?;
        session.segments = list;
        reanchor_after_edit(session);
        ws.title = loaded.manifest.title;
        ws.segments = segments_to_dtos(&session.segments);
        ws.current_segment_id = session
            .repeat_state
            .current_segment
            .map(|id| id.0.to_string());
        Ok(ws)
    }

    /// Merges multiple audio files into a single WAV with optional silence gap (`T-705`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if decoding or exporting fails.
    pub fn merge_audio_files(
        &self,
        paths: &[PathBuf],
        out_wav: &Path,
        gap_ms: i64,
    ) -> Result<el_export::ExportSummary, AppServiceError> {
        let pcm_dir = self.data_dir.join("cache").join("pcm");
        let mut sources: Vec<Arc<dyn PcmSource>> = Vec::with_capacity(paths.len());
        for p in paths {
            let info = decode_to_pcm_cache(p, &pcm_dir, 1, None)?;
            let reader = PcmCacheReader::open(&info.pcm_path)?;
            sources.push(Arc::new(reader));
        }
        el_export::merge_sources_to_wav(&sources, gap_ms, out_wav)
            .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))
    }

    /// Prepares a lock-free transcription job for the active workspace (`T-901`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn prepare_transcription(&self) -> Result<TranscriptionJob, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        Ok(TranscriptionJob {
            workspace_id: session.workspace_id.clone(),
            pcm_path: session.pcm_path.clone(),
            duration_ms: session.duration_ms,
            data_dir: self.data_dir.clone(),
        })
    }

    /// Executes local Whisper ASR and VAD-snapped sentence splitting without holding any lock.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if PCM reading, WAV export, or ASR fails.
    pub fn run_transcription_job(
        job: &TranscriptionJob,
        lang: Option<&str>,
    ) -> Result<Vec<Segment>, AppServiceError> {
        Self::run_transcription_job_with_progress(job, lang, |_, _| {})
    }

    /// Executes local Whisper ASR with `(done, total)` progress callback.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if PCM reading, WAV export, or ASR fails.
    pub fn run_transcription_job_with_progress<F: FnMut(u32, u32)>(
        job: &TranscriptionJob,
        lang: Option<&str>,
        on_progress: F,
    ) -> Result<Vec<Segment>, AppServiceError> {
        let samples_16k = speaking::extract_ref_16k(&job.pcm_path, Ms(0), job.duration_ms)?;
        let cache_dir = job.data_dir.join("cache");
        fs::create_dir_all(&cache_dir)?;
        let tmp_wav = cache_dir.join("asr_input_16k.wav");
        write_16k_wav(&tmp_wav, &samples_16k)?;

        let cfg = el_asr::detect_local_asr_config()?;
        let asr_segs = el_asr::transcribe_wav_with_progress(&tmp_wav, lang, &cfg, on_progress)?;
        let _ = fs::remove_file(&tmp_wav);

        let vad_intervals = auto_segment(&samples_16k, SegmentationParams::standard(), None);
        let mut ids = fresh_id_source();
        let mut segs = Vec::with_capacity(asr_segs.len() * 2);
        let mut prev_end = 0_i64;
        for item in asr_segs {
            let raw_start = item.start_ms.max(prev_end);
            let raw_end = item.end_ms.max(raw_start + 50).min(job.duration_ms.0);
            for (sub_start, sub_end, sub_text) in
                split_asr_chunk_sentences(raw_start, raw_end, &item.text, &vad_intervals)
            {
                let start_ms = sub_start
                    .max(prev_end)
                    .min(job.duration_ms.0.saturating_sub(50));
                let end_ms = sub_end.max(start_ms + 50).min(job.duration_ms.0);
                if end_ms - start_ms < 50 {
                    continue;
                }
                prev_end = end_ms;
                let text = sub_text.trim().to_string();
                let needs_text = text.is_empty();
                segs.push(Segment {
                    id: ids.next_id(),
                    origin: Vec::new(),
                    start: Ms(start_ms),
                    end: Ms(end_ms),
                    text,
                    translation: String::new(),
                    note: String::new(),
                    speaker: None,
                    selected: true,
                    check_text: None,
                    needs_text,
                    words: Vec::new(),
                });
            }
        }
        Ok(segs)
    }

    /// Applies transcribed segments to the active workspace and persists them to SQLite.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if the active session changed or SQLite fails.
    pub fn apply_transcription(
        &mut self,
        workspace_id: &str,
        duration_ms: Ms,
        segs: Vec<Segment>,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        if segs.is_empty() {
            return Ok(self
                .session
                .as_ref()
                .map_or_default(|s| segments_to_dtos(&s.segments)));
        }
        let list = SegmentList::new(segs, duration_ms)?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        if session.workspace_id != workspace_id {
            return Ok(segments_to_dtos(&session.segments));
        }
        persistence::save_segments(&mut self.storage, &session.workspace_id, &list)?;
        session.segments = list;
        reanchor_after_edit(session);
        Ok(segments_to_dtos(&session.segments))
    }

    /// Runs local Whisper ASR on the active workspace audio, syncs segments & text, and persists to SQLite (`T-901`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active, ASR fails, or SQLite persistence fails.
    pub fn transcribe_active_workspace(
        &mut self,
        lang: Option<&str>,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let job = self.prepare_transcription()?;
        let segs = Self::run_transcription_job(&job, lang)?;
        self.apply_transcription(&job.workspace_id, job.duration_ms, segs)
    }

    /// Force-aligns a plain-text transcript onto the active audio's VAD speech timeline (`T-902`).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active, text is empty, or SQLite fails.
    pub fn align_transcript_active_workspace(
        &mut self,
        transcript: &str,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let (pcm_path, duration_ms) = {
            let session = self
                .session
                .as_ref()
                .ok_or(AppServiceError::NoActiveSession)?;
            (session.pcm_path.clone(), session.duration_ms)
        };
        let samples_16k = speaking::extract_ref_16k(&pcm_path, Ms(0), duration_ms)?;
        let vad = auto_segment(&samples_16k, SegmentationParams::standard(), None);
        let segs = align_transcript_to_vad(transcript, &vad, duration_ms);
        if segs.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "transcript contains no alignable sentences",
            )
            .into());
        }
        let list = SegmentList::new(segs, duration_ms)?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        persistence::save_segments(&mut self.storage, &session.workspace_id, &list)?;
        session.segments = list;
        reanchor_after_edit(session);
        Ok(segments_to_dtos(&session.segments))
    }

    /// Returns word timings for a segment (explicit/cached forced-aligned timings if present,
    /// otherwise runs `Wav2Vec2` CTC forced alignment when available and persists to `SQLite`,
    /// falling back to acoustic energy alignment).
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active or the segment does not exist.
    pub fn segment_words(
        &mut self,
        segment_id: &str,
    ) -> Result<Vec<(String, Ms, Ms)>, AppServiceError> {
        let target_id = parse_segment_id(segment_id)?;
        let (seg, pcm_path) = {
            let session = self
                .session
                .as_ref()
                .ok_or(AppServiceError::NoActiveSession)?;
            let seg = session
                .segments
                .as_slice()
                .iter()
                .find(|s| s.id == target_id)
                .ok_or(ModelError::NotFound)?
                .clone();
            (seg, session.pcm_path.clone())
        };
        if !seg.words.is_empty() {
            return Ok(speaking::segment_words(&seg));
        }
        if let Ok(samples_16k) = speaking::extract_ref_16k(&pcm_path, seg.start, seg.end) {
            return Ok(speaking::align_segment_words(&seg, &samples_16k));
        }
        Ok(speaking::segment_words(&seg))
    }

    /// Sets an A-B region `[from, to)` and starts repeat-loop playback for word/phrase practice.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active or `to <= from`.
    pub fn play_region(&mut self, from: Ms, to: Ms) -> Result<PlaybackSnapshot, AppServiceError> {
        if to <= from {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "to_ms must be greater than from_ms",
            )
            .into());
        }
        {
            let session = self
                .session
                .as_mut()
                .ok_or(AppServiceError::NoActiveSession)?;
            // Explicit Range mode honors PLY-041. Temporary A-B from other
            // modes keeps the established infinite loop until cleared.
            if session.repeat_state.mode != RepeatMode::Range {
                session.saved_loops_before_region = Some(session.repeat_state.loops);
                session.saved_mode_before_region = Some(session.repeat_state.mode);
                session.repeat_state.loops = Loops::Forever;
                session.repeat_state.mode = RepeatMode::Range;
            }
        }
        let min_end = Ms(to.0.max(from.0.saturating_add(120)));
        self.apply_repeat_event(RepeatEvent::DragSelect { from, to: min_end })
    }

    /// Clears any active A-B region, restores previous loop count and mode, and pauses playback.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn clear_region(&mut self) -> Result<PlaybackSnapshot, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        if let Some(loops) = session.saved_loops_before_region.take() {
            session.repeat_state.loops = loops;
        }
        if let Some(mode) = session.saved_mode_before_region.take() {
            session.repeat_state.mode = mode;
        }
        session.wait_deadline = None;
        self.apply_repeat_event(RepeatEvent::ClearRegion)
    }

    /// Toggles whether a segment is marked for `Marked` repeat mode.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError`] if no session is active or the segment does not exist.
    pub fn set_segment_selected(
        &mut self,
        segment_id: &str,
        selected: bool,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let target_id = parse_segment_id(segment_id)?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        if session.repeat_state.review_target == Some(target_id) {
            session.repeat_state.review_target = None;
        }
        if !session.segments.set_segment_selected(target_id, selected) {
            return Err(ModelError::NotFound.into());
        }
        persistence::save_segments(&mut self.storage, &session.workspace_id, &session.segments)?;
        Ok(segments_to_dtos(&session.segments))
    }

    /// Marks or unmarks all segments for `Marked` repeat mode.
    ///
    /// # Errors
    ///
    /// Returns [`AppServiceError::NoActiveSession`] if no media is open.
    pub fn set_all_segments_selected(
        &mut self,
        selected: bool,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        session.repeat_state.review_target = None;
        session.segments.set_all_selected(selected);
        persistence::save_segments(&mut self.storage, &session.workspace_id, &session.segments)?;
        Ok(segments_to_dtos(&session.segments))
    }

    /// Returns the active media duration, if any.
    pub fn active_duration_ms(&self) -> Option<Ms> {
        self.session.as_ref().map(|s| s.duration_ms)
    }

    fn apply_repeat_event(
        &mut self,
        event: RepeatEvent,
    ) -> Result<PlaybackSnapshot, AppServiceError> {
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let ctx = RepeatCtx {
            segments: &session.segments,
            toolbar_rate: session.toolbar_rate,
            toolbar_volume: session.toolbar_volume,
            custom_pause: session.custom_pause,
        };
        let (next_state, cmds) = step(&session.repeat_state, event, &ctx);
        session.repeat_state = next_state;
        forward_cmds(session, &cmds);
        let _ = persistence::save_playback_state(
            &self.storage,
            &session.workspace_id,
            &session.repeat_state,
            session.saved_mode_before_region,
            session.toolbar_rate,
            session.toolbar_volume,
        );
        Ok(build_playback_snapshot(session))
    }
}

fn forward_cmds(session: &mut ActiveSession, cmds: &[EngineCmd]) {
    for cmd in cmds {
        match cmd {
            EngineCmd::Wait { ms, token } => {
                let dur = std::time::Duration::from_millis(u64::try_from(ms.0.max(0)).unwrap_or(0));
                session.wait_deadline = Some((std::time::Instant::now() + dur, *token));
            }
            EngineCmd::PlayRange { .. } | EngineCmd::Resume | EngineCmd::Stop => {
                session.wait_deadline = None;
            }
            EngineCmd::Pause | EngineCmd::Seek { .. } => {}
        }
    }
    let Some(out) = session.output.as_mut() else {
        return;
    };
    let sr = session.sample_rate;
    for cmd in cmds {
        let tcmd = match cmd {
            EngineCmd::PlayRange {
                from,
                to,
                rate,
                volume,
                token,
            } => TransportCmd::PlayRange {
                from_frame: from.to_frames(sr).0,
                to_frame: to.map(|t| t.to_frames(sr).0),
                rate: *rate,
                volume: *volume,
                token: *token,
            },
            EngineCmd::Wait { .. } | EngineCmd::Pause => TransportCmd::Pause,
            EngineCmd::Resume => TransportCmd::Resume,
            EngineCmd::Stop => TransportCmd::Stop,
            EngineCmd::Seek { to } => TransportCmd::Seek {
                frame: to.to_frames(sr).0,
            },
        };
        let _ = out.cmd_tx.push(tcmd);
    }
}

fn build_playback_snapshot(session: &ActiveSession) -> PlaybackSnapshot {
    let is_playing =
        session
            .output
            .as_ref()
            .map_or(session.repeat_state.phase == Phase::Playing, |o| {
                o.telemetry
                    .is_playing
                    .load(std::sync::atomic::Ordering::Relaxed)
            });
    PlaybackSnapshot {
        effective_rate: match session.repeat_state.active_pass().map(|pass| &pass.rate) {
            Some(el_repeat::PassValue::Fixed(rate)) => *rate,
            _ => session.toolbar_rate,
        },
        pos_ms: session.repeat_state.pos.0,
        is_playing,
        phase: session.repeat_state.phase,
        repeat_mode: session.repeat_state.mode,
        current_segment_id: session
            .repeat_state
            .current_segment
            .map(|id| id.0.to_string()),
        region: session.repeat_state.region,
        plan_id: session.repeat_state.plan.id.clone(),
        pass_count: session.repeat_state.plan.passes.len(),
        loop_count: match session.repeat_state.loops {
            Loops::Count(count) => Some(count),
            Loops::Forever => None,
        },
        text_view: session
            .repeat_state
            .active_pass()
            .map_or_default(|pass| pass.text_view),
        wait_ms: session
            .wait_deadline
            .filter(|(_, token)| {
                session.repeat_state.phase == Phase::WaitingPause
                    && *token == session.repeat_state.active_token
            })
            .map_or(0, |(deadline, _)| {
                u32::try_from(
                    deadline
                        .saturating_duration_since(std::time::Instant::now())
                        .as_millis(),
                )
                .unwrap_or(u32::MAX)
            }),
        pass_index: session.repeat_state.pass_index,
        loop_index: session.repeat_state.loop_index,
        rate: session.toolbar_rate,
        volume: session.toolbar_volume,
    }
}

fn segments_to_dtos(list: &SegmentList) -> Vec<SegmentDto> {
    list.as_slice().iter().map(segment_dto).collect()
}

fn segment_dto(s: &Segment) -> SegmentDto {
    SegmentDto {
        id: s.id.0.to_string(),
        start_ms: s.start.0,
        end_ms: s.end.0,
        text: s.text.clone(),
        translation: s.translation.clone(),
        selected: s.selected,
    }
}

fn ensure_peaks_and_segments(
    storage: &mut Storage,
    reader: &PcmCacheReader,
    peaks_path: &Path,
    media_path: &Path,
    duration_ms: Ms,
    workspace_id: &str,
    existing_segments: Option<SegmentList>,
) -> Result<SegmentList, AppServiceError> {
    let header = reader.header();
    // T-101b: old or damaged peaks, including stale peaks left by a failed
    // open or a separate export, must never be paired with another PCM file.
    let bins: u64 = el_dsp::PEAK_LEVELS
        .iter()
        .map(|&width| header.written_frames.div_ceil(width as u64))
        .sum();
    // A 32-byte level directory, four bytes per min/max pair and a 32-byte digest.
    let expected_bytes = 64 + bins * 4;
    let need_peaks = !fs::metadata(peaks_path).is_ok_and(|m| m.len() == expected_bytes)
        || !fs::read(peaks_path).is_ok_and(|bytes| {
            bytes
                .split_last_chunk::<32>()
                .is_some_and(|(payload, digest)| reader.derived_digest(payload) == *digest)
        });
    let preloaded_sub = if existing_segments.is_none() {
        load_same_name_segments(media_path, duration_ms)
    } else {
        None
    };
    let need_pcm_all = need_peaks || (existing_segments.is_none() && preloaded_sub.is_none());
    let all_pcm = if need_pcm_all {
        let total_samples =
            usize::try_from(header.written_frames).unwrap_or(0) * usize::from(header.channels);
        let mut buf = vec![0_i16; total_samples];
        reader.read_frames(0, &mut buf);
        buf
    } else {
        Vec::new()
    };

    if need_peaks {
        let pyramid = compute_peaks(&all_pcm, header.channels);
        let mut payload = encode_peaks_file(&pyramid);
        // The protocol serves only the level ranges declared in the header.
        let digest = reader.derived_digest(&payload);
        payload.extend_from_slice(&digest);
        fs::write(peaks_path, payload)?;
    }

    if let Some(existing) = existing_segments {
        Ok(existing)
    } else if let Some(sub_list) = preloaded_sub {
        persistence::save_segments(storage, workspace_id, &sub_list)?;
        Ok(sub_list)
    } else {
        let generated = load_or_auto_segment(
            media_path,
            duration_ms,
            &all_pcm,
            header.sample_rate,
            header.channels,
        )?;
        persistence::save_segments(storage, workspace_id, &generated)?;
        Ok(generated)
    }
}

fn read_16khz_mono(pcm_path: &Path) -> Result<Vec<f32>, AppServiceError> {
    let reader = PcmCacheReader::open(pcm_path)?;
    let header = reader.header();
    let total_samples =
        usize::try_from(header.written_frames).unwrap_or(0) * usize::from(header.channels);
    let mut pcm = vec![0_i16; total_samples];
    reader.read_frames(0, &mut pcm);
    Ok(downsample_to_16khz_mono(
        &pcm,
        header.sample_rate,
        header.channels,
    ))
}

/// Migrates existing segment text to new segments by maximum time overlap (`SEG-005`).
///
/// When one old segment splits into multiple new segments, its text stays on the first
/// new segment that overlaps it most strongly.
fn migrate_text_by_overlap(old_segs: &[Segment], new_segs: &mut [Segment]) {
    let mut claimed_old = vec![false; old_segs.len()];
    for new_seg in new_segs.iter_mut() {
        let mut best_idx: Option<usize> = None;
        let mut best_overlap = 0_i64;
        for (idx, old_seg) in old_segs.iter().enumerate() {
            if claimed_old[idx] || old_seg.text.trim().is_empty() {
                continue;
            }
            let overlap =
                (new_seg.end.0.min(old_seg.end.0) - new_seg.start.0.max(old_seg.start.0)).max(0);
            if overlap > best_overlap {
                best_overlap = overlap;
                best_idx = Some(idx);
            }
        }
        if let Some(idx) = best_idx {
            claimed_old[idx] = true;
            new_seg.text.clone_from(&old_segs[idx].text);
            new_seg.translation.clone_from(&old_segs[idx].translation);
            new_seg.needs_text = false;
        }
    }
}

/// Snapshot of inputs required to run local ASR without holding the `AppService` lock.
#[derive(Debug, Clone)]
pub struct TranscriptionJob {
    /// Active workspace ID.
    pub workspace_id: String,
    /// Path to cached PCM file.
    pub pcm_path: PathBuf,
    /// Media duration.
    pub duration_ms: Ms,
    /// Application data directory.
    pub data_dir: PathBuf,
}

fn write_16k_wav(path: &Path, samples: &[f32]) -> Result<(), AppServiceError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    for s in samples {
        #[allow(clippy::cast_possible_truncation)]
        let pcm = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        writer
            .write_sample(pcm)
            .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))?;
    }
    writer
        .finalize()
        .map_err(|e| AppServiceError::Io(std::io::Error::other(e)))
}

fn map_speech_offset(
    intervals: &[(i64, i64)],
    total_speech: i64,
    duration_ms: i64,
    offset: i64,
) -> i64 {
    let mut rem = offset.clamp(0, total_speech);
    for &(s, e) in intervals {
        let len = (e - s).max(0);
        if rem <= len {
            return s + rem;
        }
        rem -= len;
    }
    intervals.last().map_or(duration_ms, |x| x.1)
}

fn align_transcript_to_vad(transcript: &str, vad: &[(Ms, Ms)], duration_ms: Ms) -> Vec<Segment> {
    let mut sentences = Vec::new();
    for line in transcript.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        sentences.extend(split_sentences_preserving_abbrevs(trimmed));
    }
    if sentences.is_empty() || duration_ms.0 < 50 {
        return Vec::new();
    }

    let mut ids = fresh_id_source();
    let mut out = Vec::with_capacity(sentences.len());

    // Exact 1-to-1 fast path when sentence count matches VAD segment count.
    if sentences.len() == vad.len() {
        for (sent, &(vs, ve)) in sentences.into_iter().zip(vad) {
            out.push(Segment {
                id: ids.next_id(),
                origin: Vec::new(),
                start: vs,
                end: ve,
                text: sent,
                translation: String::new(),
                note: String::new(),
                speaker: None,
                selected: true,
                check_text: None,
                needs_text: false,
                words: Vec::new(),
            });
        }
        return out;
    }

    // Proportional alignment over concatenated VAD speech time (or full duration if no VAD).
    let intervals: Vec<(i64, i64)> = if vad.is_empty() {
        vec![(0, duration_ms.0)]
    } else {
        vad.iter().map(|&(s, e)| (s.0, e.0)).collect()
    };
    let total_speech: i64 = intervals
        .iter()
        .map(|&(s, e)| (e - s).max(0))
        .sum::<i64>()
        .max(1);
    let total_chars: usize = sentences.iter().map(|s| s.chars().count().max(1)).sum();
    let mut acc_chars = 0_usize;
    let mut prev_end = 0_i64;
    for (idx, sent) in sentences.iter().enumerate() {
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let start_offset = if idx == 0 {
            0
        } else {
            ((total_speech as f64) * (acc_chars as f64) / (total_chars as f64)).round() as i64
        };
        acc_chars += sent.chars().count().max(1);
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let end_offset = if idx + 1 == sentences.len() {
            total_speech
        } else {
            ((total_speech as f64) * (acc_chars as f64) / (total_chars as f64)).round() as i64
        };
        let raw_s = map_speech_offset(&intervals, total_speech, duration_ms.0, start_offset);
        let raw_e = map_speech_offset(&intervals, total_speech, duration_ms.0, end_offset);
        let start_ms = raw_s.max(prev_end).min(duration_ms.0.saturating_sub(50));
        let end_ms = raw_e.max(start_ms + 50).min(duration_ms.0);
        if end_ms - start_ms < 50 {
            continue;
        }
        prev_end = end_ms;
        out.push(Segment {
            id: ids.next_id(),
            origin: Vec::new(),
            start: Ms(start_ms),
            end: Ms(end_ms),
            text: sent.clone(),
            translation: String::new(),
            note: String::new(),
            speaker: None,
            selected: true,
            check_text: None,
            needs_text: false,
            words: Vec::new(),
        });
    }
    out
}

fn split_sentences_preserving_abbrevs(text: &str) -> Vec<String> {
    const ABBREVS: &[&str] = &[
        "dr", "mr", "mrs", "ms", "prof", "st", "jr", "sr", "vs", "etc", "e.g", "i.e",
    ];
    let mut out = Vec::new();
    let mut start = 0_usize;
    let bytes = text.as_bytes();
    for (idx, ch) in text.char_indices() {
        let is_end = matches!(ch, '.' | '?' | '!' | '。' | '？' | '！');
        if !is_end {
            continue;
        }
        let next_idx = idx + ch.len_utf8();
        let at_end_or_space = next_idx >= bytes.len()
            || text[next_idx..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace);
        if !at_end_or_space {
            continue;
        }
        if ch == '.' {
            let prefix = text[start..idx].trim_end();
            let last_word = prefix
                .rsplit(|c: char| c.is_whitespace())
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if ABBREVS.contains(&last_word.as_str()) {
                continue;
            }
        }
        let slice = text[start..next_idx].trim();
        if !slice.is_empty() {
            out.push(slice.to_string());
        }
        start = next_idx;
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    if out.is_empty() && !text.trim().is_empty() {
        out.push(text.trim().to_string());
    }
    out
}

fn split_asr_chunk_sentences(
    raw_start: i64,
    raw_end: i64,
    text: &str,
    vad: &[(Ms, Ms)],
) -> Vec<(i64, i64, String)> {
    let sentences = split_sentences_preserving_abbrevs(text);
    if sentences.len() <= 1 {
        let (s, e) = snap_to_vad(raw_start, raw_end, vad);
        return vec![(s, e, sentences.into_iter().next().unwrap_or_default())];
    }

    let total_chars: usize = sentences.iter().map(|s| s.chars().count().max(1)).sum();
    let span = (raw_end - raw_start).max(50);
    let mut cursor = raw_start;
    let mut acc_chars = 0_usize;
    let mut out = Vec::with_capacity(sentences.len());

    for (i, sent) in sentences.into_iter().enumerate() {
        acc_chars += sent.chars().count().max(1);
        let est_end = if i + 1 == total_chars || acc_chars >= total_chars {
            raw_end
        } else {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let frac = (acc_chars as f64) / (total_chars as f64);
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let pos = raw_start + ((span as f64) * frac).round() as i64;
            pos.max(cursor + 50).min(raw_end)
        };
        let (s, e) = snap_to_vad(cursor, est_end, vad);
        let seg_s = s.max(cursor);
        let seg_e = e.max(seg_s + 50).min(raw_end);
        cursor = seg_e;
        out.push((seg_s, seg_e, sent));
    }
    out
}

fn snap_to_vad(raw_start: i64, raw_end: i64, vad: &[(Ms, Ms)]) -> (i64, i64) {
    let mut first_start: Option<i64> = None;
    let mut last_end: Option<i64> = None;
    for &(vs, ve) in vad {
        if ve.0 > raw_start && vs.0 < raw_end {
            first_start = Some(first_start.map_or(vs.0, |prev| prev.min(vs.0)));
            last_end = Some(last_end.map_or(ve.0, |prev| prev.max(ve.0)));
        }
    }
    match (first_start, last_end) {
        (Some(fs), Some(le)) => {
            let s = raw_start.max(fs);
            let e = raw_end.min(le);
            if e - s >= 200 {
                (s, e)
            } else {
                (raw_start, raw_end)
            }
        }
        _ => (raw_start, raw_end),
    }
}

fn parse_subtitle_file_cues(
    path: &Path,
    bytes: &[u8],
    duration_ms: Ms,
) -> Result<(Vec<Cue>, String), AppServiceError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match ext.as_str() {
        "lrc" => {
            let rep = parse_lrc_bytes(bytes, Some(duration_ms), None)?;
            Ok((rep.cues, rep.encoding))
        }
        "vtt" => {
            let dec = decode_bytes(bytes, None)?;
            let rep = parse_vtt_str(&dec.text)?;
            Ok((rep.cues, dec.encoding))
        }
        "ass" | "ssa" => {
            let dec = decode_bytes(bytes, None)?;
            let rep = parse_ass_str(&dec.text)?;
            Ok((rep.cues, dec.encoding))
        }
        _ => {
            let dec = decode_bytes(bytes, None)?;
            let rep = parse_srt_str(&dec.text)?;
            Ok((rep.cues, dec.encoding))
        }
    }
}

fn parse_segment_id(raw: &str) -> Result<SegmentId, AppServiceError> {
    let ulid = Ulid::from_string(raw).map_err(|_| ModelError::InvalidId(raw.to_string()))?;
    Ok(SegmentId(ulid))
}

fn next_seq_seed(list: &SegmentList) -> u128 {
    let max_id = list.as_slice().iter().map(|s| s.id.0 .0).max().unwrap_or(0);
    if max_id < 0x1_0000_0000 {
        (ulid::Ulid::new().0 & !0xFFFF_FFFF_u128) + 1
    } else {
        max_id.saturating_add(1)
    }
}

fn reanchor_after_edit(session: &mut ActiveSession) {
    let ctx = RepeatCtx {
        segments: &session.segments,
        toolbar_rate: session.toolbar_rate,
        toolbar_volume: session.toolbar_volume,
        custom_pause: session.custom_pause,
    };
    let (next_state, _) = step(&session.repeat_state, RepeatEvent::SegmentsChanged, &ctx);
    session.repeat_state = next_state;
}

fn is_subtitle_edit(op: &EditOp) -> bool {
    op.removed.len() == op.inserted.len()
        && op.removed.iter().zip(&op.inserted).all(|(a, b)| {
            a.id == b.id
                && a.start == b.start
                && a.end == b.end
                && a.origin == b.origin
                && a.note == b.note
                && a.speaker == b.speaker
                && a.check_text == b.check_text
                && a.selected == b.selected
                && (a.words == b.words
                    || (a.text != b.text && (a.words.is_empty() || b.words.is_empty())))
        })
}

// Marked-mode selection changes independently of subtitle history.
fn apply_history(list: &SegmentList, op: &EditOp) -> Result<SegmentList, ModelError> {
    if is_subtitle_edit(op) {
        let mut adjusted = op.clone();
        for (offset, (before, after)) in adjusted
            .removed
            .iter_mut()
            .zip(&mut adjusted.inserted)
            .enumerate()
        {
            let current = list
                .as_slice()
                .get(op.index.saturating_add(offset))
                .ok_or(ModelError::EditConflict)?;
            before.selected = current.selected;
            after.selected = current.selected;
        }
        return list.apply(&adjusted);
    }
    list.apply(op)
}

fn commit_segment_edit(
    storage: &mut Storage,
    session: &mut ActiveSession,
    next_list: SegmentList,
    op: EditOp,
) -> Result<Vec<SegmentDto>, AppServiceError> {
    if op.removed == op.inserted {
        return Ok(segments_to_dtos(&session.segments));
    }
    persistence::save_history(
        storage,
        &session.workspace_id,
        &next_list,
        Some((session.redo_stack.len(), Some(&op))),
    )?;
    session.segments = next_list;
    let reanchor = !is_subtitle_edit(&op);
    session.undo_stack.push(op);
    if session.undo_stack.len() > 200 {
        session.undo_stack.remove(0);
    }
    session.redo_stack.clear();
    if reanchor {
        reanchor_after_edit(session);
    }
    Ok(segments_to_dtos(&session.segments))
}

fn fresh_id_source() -> SeqIdSource {
    // Upper 96 bits from a fresh ULID ensure uniqueness across workspaces in SQLite,
    // while keeping sequential lower 32 bits for deterministic ordering within a workspace.
    let base = ulid::Ulid::new().0 & !0xFFFF_FFFF_u128;
    SeqIdSource::new(base + 1)
}

fn load_or_auto_segment(
    media_path: &Path,
    duration_ms: Ms,
    pcm_samples: &[i16],
    sample_rate: u32,
    channels: u16,
) -> Result<SegmentList, AppServiceError> {
    if let Some(sub_list) = load_same_name_segments(media_path, duration_ms) {
        return Ok(sub_list);
    }

    let mono_16k = downsample_to_16khz_mono(pcm_samples, sample_rate, channels);
    let intervals = auto_segment(&mono_16k, SegmentationParams::standard(), None);
    let mut ids = fresh_id_source();
    let segs: Vec<Segment> = intervals
        .into_iter()
        .map(|(start, end)| Segment {
            id: ids.next_id(),
            origin: Vec::new(),
            start,
            end,
            text: String::new(),
            translation: String::new(),
            note: String::new(),
            speaker: None,
            selected: true,
            check_text: None,
            needs_text: true,
            words: Vec::new(),
        })
        .collect();

    if !segs.is_empty() {
        if let Ok(list) = SegmentList::new(segs, duration_ms) {
            return Ok(list);
        }
    }

    if duration_ms.0 >= 50 {
        let single = Segment {
            id: ids.next_id(),
            origin: Vec::new(),
            start: Ms(0),
            end: duration_ms,
            text: String::new(),
            translation: String::new(),
            note: String::new(),
            speaker: None,
            selected: true,
            check_text: None,
            needs_text: true,
            words: Vec::new(),
        };
        Ok(SegmentList::new(vec![single], duration_ms)?)
    } else {
        Ok(SegmentList::empty(duration_ms)?)
    }
}

fn load_same_name_segments(media_path: &Path, duration_ms: Ms) -> Option<SegmentList> {
    let parent = media_path.parent()?;
    let stem = media_path.file_stem()?.to_str()?;

    // Priority order per SUB-020: .lrc > .srt > .vtt > .ass, plus common language suffixes.
    let exts = ["lrc", "srt", "vtt", "ass"];
    let langs = ["", ".en", ".zh", ".zh-CN", ".ja"];
    let mut candidates = Vec::new();
    for ext in exts {
        for lang in langs {
            candidates.push(parent.join(format!("{stem}{lang}.{ext}")));
        }
    }

    let mut ids = fresh_id_source();
    for path in candidates {
        if !path.exists() {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();

        let report = match ext.as_str() {
            "lrc" => parse_lrc_bytes(&bytes, Some(duration_ms), None).ok(),
            "srt" => decode_bytes(&bytes, None)
                .ok()
                .and_then(|d| parse_srt_str(&d.text).ok()),
            "vtt" => decode_bytes(&bytes, None)
                .ok()
                .and_then(|d| parse_vtt_str(&d.text).ok()),
            "ass" => decode_bytes(&bytes, None)
                .ok()
                .and_then(|d| parse_ass_str(&d.text).ok()),
            _ => None,
        };

        if let Some(rep) = report {
            let segs: Vec<Segment> = rep
                .cues
                .into_iter()
                .map(|cue| Segment {
                    id: ids.next_id(),
                    origin: Vec::new(),
                    start: cue.start,
                    end: cue.end,
                    text: cue.text,
                    translation: String::new(),
                    note: String::new(),
                    speaker: cue.speaker,
                    selected: true,
                    check_text: None,
                    needs_text: false,
                    words: cue.words,
                })
                .collect();
            if let Ok(list) = SegmentList::new(segs, duration_ms) {
                return Some(list);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::f32::consts::PI;
    use tempfile::tempdir;

    #[test]
    fn at_lib_006_snapshot_survives_changed_and_deleted_source(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let path = dir.path().join("review.wav");
        let mut writer = WavWriter::create(
            &path,
            WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            },
        )?;
        for _ in 0..16000 {
            writer.write_sample(1200_i16)?;
        }
        writer.finalize()?;
        fs::write(path.with_extension("lrc"), "[00:00.00]One\n[00:01.00]Two\n")?;
        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&path, true)?;
        let seg = &ws.segments[1];
        let saved = m5::add_hard_sentence(
            svc.storage(),
            svc.active_workspace_id().ok_or("workspace")?,
            &seg.id,
            &seg.text,
            m5::HardSentenceSource::Speaking,
        )?;
        let items = m5::review_items(svc.storage(), None)?;
        assert_eq!(items[0].source, "speaking");
        assert!(!items[0].changed);
        // LIB-072: practice an unmarked sentence without changing its saved marker.
        svc.set_segment_selected(&seg.id, false)?;
        let review = svc.open_review(&saved.id, true)?;
        assert!(!review.segments[1].selected);
        assert_eq!(svc.active_media_path(), Some(path.clone()));
        assert_eq!(review.current_segment_id.as_ref(), Some(&seg.id));
        assert_eq!(review.repeat_mode, RepeatMode::Marked);
        let playback = svc.poll_playback().ok_or("playback")?;
        assert_eq!(playback.pos_ms, 1000);
        assert!(!playback.is_playing);
        let playing = svc.dispatch_action(Action::TransportToggle)?;
        assert_eq!(playing.current_segment_id.as_ref(), Some(&seg.id));
        assert_eq!(playing.pos_ms, 1000);
        for sql in [
            "UPDATE segment SET text='Edited' WHERE id=?1",
            "DELETE FROM segment WHERE id=?1",
        ] {
            svc.storage().conn().execute(sql, [&seg.id])?;
            let items = m5::review_items(svc.storage(), None)?;
            assert_eq!(items[0].snapshot_text, "Two");
            assert!(items[0].changed);
            assert!(matches!(
                svc.open_review(&saved.id, true),
                Err(AppServiceError::ReviewChanged)
            ));
        }
        Ok(())
    }

    #[test]
    fn opens_wav_with_same_name_lrc_and_generates_peaks() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempdir()?;
        let wav_path = dir.path().join("lesson.wav");
        let lrc_path = dir.path().join("lesson.lrc");

        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for i in 0..88_200_usize {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let s = ((2.0 * PI * 440.0 * (i as f32) / 44_100.0).sin() * 12_000.0) as i16;
            writer.write_sample(s)?;
        }
        writer.finalize()?;

        fs::write(
            &lrc_path,
            "[00:00.00]First sentence\n[00:01.00]Second sentence\n",
        )?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&wav_path, true)?;
        assert!(ws.output_error.is_none());
        // T-101b: a damaged waveform must not survive a PCM cache hit.
        let peaks = dir
            .path()
            .join("data/cache/peaks")
            .join(format!("{}.peaks", ws.quick_hash));
        let good = fs::read(&peaks)?;
        let mut damaged = good.clone();
        damaged[32] ^= 1;
        fs::write(&peaks, damaged)?;
        svc.open_media(&wav_path, true)?;
        assert!(fs::read(&peaks)? == good);
        // PLY-007: keep the document editable if the audio device cannot start.
        let ws = svc.open_media_with_output(&wav_path, None, |_| {
            Err(EngineError::Io(std::io::Error::other("device unavailable")))
        })?;
        assert!(ws
            .output_error
            .as_deref()
            .is_some_and(|msg| msg.contains("device unavailable")));
        assert_eq!(ws.segments.len(), 2);
        assert_eq!(ws.segments[0].text, "First sentence");
        assert_eq!(ws.segments[1].text, "Second sentence");
        assert!(dir
            .path()
            .join("data/cache/peaks")
            .join(format!("{}.peaks", ws.quick_hash))
            .exists());

        let snap = svc.dispatch_action(Action::RepeatKey2)?;
        assert_eq!(
            snap.current_segment_id.as_deref(),
            Some(ws.segments[1].id.as_str())
        );
        Ok(())
    }

    #[test]
    fn at_sub_012_prefers_lrc_over_srt_and_resumes_state() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempdir()?;
        let wav_path = dir.path().join("a.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for i in 0..88_200_usize {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let s = ((2.0 * PI * 440.0 * (i as f32) / 44_100.0).sin() * 12_000.0) as i16;
            writer.write_sample(s)?;
        }
        writer.finalize()?;

        fs::write(dir.path().join("a.lrc"), "[00:00.00]From LRC\n")?;
        fs::write(
            dir.path().join("a.srt"),
            "1\n00:00:00,000 --> 00:01:00,000\nFrom SRT\n",
        )?;

        let data_dir = dir.path().join("data");
        {
            let mut svc = AppService::new(&data_dir)?;
            let ws = svc.open_media(&wav_path, true)?;
            assert_eq!(ws.segments[0].text, "From LRC");
            svc.set_rate(1.25)?;
            svc.set_repeat_mode(RepeatMode::Range)?;
        }

        // Reopen with persistent user.db -> resumes rate and mode (PLY-009).
        let mut svc2 = AppService::new(&data_dir)?;
        let ws2 = svc2.open_media(&wav_path, true)?;
        assert!((ws2.rate - 1.25).abs() < 0.01);
        assert_eq!(ws2.repeat_mode, RepeatMode::Range);
        // PLY-009: legacy rows migrate on the next successful playback action.
        for name in ["oneKey", "twoKey"] {
            svc2.storage
                .conn()
                .execute("UPDATE playback_state SET repeat_mode = ?1", [name])?;
            assert_eq!(
                svc2.open_media(&wav_path, true)?.repeat_mode,
                RepeatMode::Range
            );
            assert_eq!(
                svc2.cycle_repeat_mode()?.repeat_mode,
                RepeatMode::Continuous
            );
            assert_eq!(svc2.cycle_repeat_mode()?.repeat_mode, RepeatMode::Marked);
            svc2.cycle_repeat_mode()?;
            let saved: String = svc2.storage.conn().query_row(
                "SELECT repeat_mode FROM playback_state",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(saved, "range");
        }
        // PLY-040/043/048: selected Range uses finite rounds, with a live post-pass wait.
        assert!(svc2.set_repeat_plan("missing").is_err());
        assert!(svc2.set_loops(Loops::Count(100)).is_err());
        svc2.set_repeat_plan("builtin-listening")?;
        svc2.set_loops(Loops::Count(3))?;
        let snap = svc2.play_region(Ms(100), Ms(600))?;
        assert_eq!(
            (
                snap.pass_count,
                snap.loop_count,
                snap.text_view == el_repeat::TextView::HideText
            ),
            (3, Some(3), true)
        );
        let token = svc2
            .session
            .as_ref()
            .ok_or("no session")?
            .repeat_state
            .active_token;
        let wait = svc2.apply_repeat_event(RepeatEvent::RangeFinished { token })?;
        assert_eq!(wait.phase, Phase::WaitingPause);
        assert!(wait.wait_ms <= 500);
        let paused = svc2.dispatch_action(Action::TransportToggle)?;
        assert_eq!(paused.wait_ms, 0);
        let resumed = svc2.dispatch_action(Action::TransportToggle)?;
        assert_eq!(resumed.pass_index, 1);
        assert_eq!(resumed.text_view, el_repeat::TextView::HideText);
        Ok(())
    }

    #[test]
    fn seg_002_review_is_read_only_and_respects_thresholds(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let path = dir.path().join("review.wav");
        let mut pcm = vec![0.5; 16_000 * 15];
        pcm[16_000..32_000].fill(0.0);
        write_16k_wav(&path, &pcm)?;
        fs::write(
            path.with_extension("lrc"),
            "[00:00.00]A\n[00:00.80]B\n[00:02.00]C\n",
        )?;
        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&path, true)?;
        assert_eq!(
            svc.review_segments(1200)?,
            vec![
                (ws.segments[0].id.clone(), "short".to_owned()),
                (ws.segments[2].id.clone(), "long".to_owned())
            ]
        );
        assert_eq!(svc.review_segments(800)?.len(), 1);
        let pauses = svc.pause_centers(2000, 400)?;
        assert_eq!(pauses.len(), 1);
        assert!(pauses[0].abs_diff(1500) <= 16);
        assert_eq!(svc.undo_segment_edit()?.len(), 3);
        Ok(())
    }

    #[test]
    fn cwe_010_autosave_updates_one_row_and_rolls_back_on_log_error(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let path = dir.path().join("transaction.wav");
        write_16k_wav(&path, &vec![0.0; 32000])?;
        fs::write(path.with_extension("lrc"), "[00:00.00]A\n[00:01.00]B\n")?;
        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&path, true)?;
        let id = &ws.segments[0].id;
        svc.storage.conn().execute_batch("CREATE TEMP TRIGGER no_rebuild BEFORE DELETE ON segment BEGIN SELECT RAISE(ABORT, 'must not rebuild'); END;
            CREATE TEMP TRIGGER reject_log BEFORE INSERT ON segment_edit_log BEGIN SELECT RAISE(ABORT, 'test rollback'); END;")?;
        assert!(svc.edit_subtitle(id, "A", "", "C", "").is_err());
        let text: String =
            svc.storage
                .conn()
                .query_row("SELECT text FROM segment WHERE id=?1", [id], |r| r.get(0))?;
        assert_eq!(text, "A");
        svc.storage
            .conn()
            .execute_batch("DROP TRIGGER reject_log;")?;
        let result = svc.edit_subtitle(id, "A", "", "D", "新")?;
        assert_eq!(result[0].text, "D");
        assert_eq!(result[1].text, "B");
        Ok(())
    }

    #[test]
    fn cwe_010_bilingual_edits_survive_reopen_and_undo() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let path = dir.path().join("editor.wav");
        write_16k_wav(&path, &vec![0.0; 16000])?;
        fs::write(path.with_extension("lrc"), "[00:00.00]hello\n")?;
        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&path, true)?;
        let id = &ws.segments[0].id;
        let updated = svc.edit_subtitle(id, "hello", "", "Hello!", "你好")?;
        assert_eq!(updated[0].text, "Hello!");
        assert!(svc.edit_subtitle(id, "hello", "", "stale", "").is_err());
        svc.edit_subtitle(id, "Hello!", "你好", "Hello!", "你好")?;
        svc.set_segment_selected(id, false)?;
        let reopened = svc.open_media(&path, true)?;
        assert_eq!(reopened.segments[0].translation, "你好");
        let undone = svc.undo_segment_edit()?;
        assert_eq!(undone[0].text, "hello");
        assert!(!undone[0].selected);
        svc.open_media(&path, true)?;
        assert_eq!(svc.redo_segment_edit()?[0].translation, "你好");
        assert_eq!(
            fs::read_to_string(path.with_extension("lrc"))?,
            "[00:00.00]hello\n"
        );
        Ok(())
    }

    #[test]
    fn at_seg_009_split_merge_undo_redo_persisted() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("edit.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for i in 0..88_200_usize {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let s = ((2.0 * PI * 440.0 * (i as f32) / 44_100.0).sin() * 12_000.0) as i16;
            writer.write_sample(s)?;
        }
        writer.finalize()?;
        fs::write(dir.path().join("edit.lrc"), "[00:00.00]Full sentence\n")?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&wav_path, true)?;
        assert_eq!(ws.segments.len(), 1);

        let after_split = svc.split_segment_at(1000)?;
        assert_eq!(after_split.len(), 2);

        let after_merge = svc.merge_next_segment(&after_split[0].id)?;
        assert_eq!(after_merge.len(), 1);

        let after_undo1 = svc.undo_segment_edit()?;
        assert_eq!(after_undo1.len(), 2);

        let after_undo2 = svc.undo_segment_edit()?;
        assert_eq!(after_undo2.len(), 1);

        let after_redo = svc.redo_segment_edit()?;
        assert_eq!(after_redo.len(), 2);
        let reopened = svc.open_media(&wav_path, true)?;
        assert_eq!(reopened.segments.len(), 2);
        assert_eq!(svc.redo_segment_edit()?.len(), 1);
        assert_eq!(svc.undo_segment_edit()?.len(), 2);
        svc.open_media(&wav_path, true)?;
        assert_eq!(svc.undo_segment_edit()?.len(), 1);
        assert!(svc.boundary_audition(None)?);
        assert!(!svc.boundary_audition(Some(false))?);
        assert!(!svc.boundary_audition(None)?);
        svc.preview_boundary(Ms(50))?;
        let single = svc.open_media(&wav_path, true)?;
        let id = &single.segments[0].id;
        assert_eq!(svc.delete_segment(id)?.len(), 0);
        assert_eq!(svc.open_media(&wav_path, true)?.segments.len(), 0);
        assert_eq!(svc.redo_segment_edit()?.len(), 0);
        assert_eq!(svc.undo_segment_edit()?.len(), 1);
        Ok(())
    }

    #[test]
    fn at_seg_007_and_008_preview_and_range_resegment_preserve_outside(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("range.wav");
        let sr = 44_100_u32;
        let spec = WavSpec {
            channels: 1,
            sample_rate: sr,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        // 4 seconds: tone [0..1s], silence [1..2s], tone [2..3s], silence [3..4s].
        for i in 0..(sr * 4) {
            let second_idx = i / sr;
            let amp = if second_idx == 0 || second_idx == 2 {
                12_000.0
            } else {
                0.0
            };
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let s = ((2.0 * PI * 440.0 * (i as f32) / (sr as f32)).sin() * amp) as i16;
            writer.write_sample(s)?;
        }
        writer.finalize()?;
        fs::write(
            dir.path().join("range.lrc"),
            "[00:00.00]Outside keep\n[00:01.50]Inside region\n",
        )?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&wav_path, true)?;
        let outside_id = ws.segments[0].id.clone();

        // AT-SEG-008: preview does not mutate existing segments.
        let preview =
            svc.preview_auto_segment(SegmentationParams::standard(), Some((1500, 4000)))?;
        assert_ne!(preview.len(), 0);
        assert_eq!(svc.split_segment_at(500)?.len(), 3);
        let _ = svc.undo_segment_edit()?;

        // AT-SEG-007: range apply keeps outside segment id and text untouched.
        let after = svc.apply_auto_segment(SegmentationParams::standard(), Some((1500, 4000)))?;
        assert_eq!(after[0].id, outside_id);
        assert_eq!(after[0].text, "Outside keep");
        Ok(())
    }

    #[test]
    fn m3_bookmarks_plans_and_playlist_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("m3.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for _ in 0..44_100_usize {
            writer.write_sample(1000)?;
        }
        writer.finalize()?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let _ = svc.open_media(&wav_path, true)?;
        let ws_id = svc
            .session
            .as_ref()
            .map_or_default(|s| s.workspace_id.clone());

        // Bookmarks toggle on/off
        let created = m3::toggle_bookmark(svc.storage(), &ws_id, 1, Ms(200), Some(Ms(800)))?;
        assert!(created.is_some());
        assert_eq!(m3::list_bookmarks(svc.storage(), &ws_id)?.len(), 1);
        let removed = m3::toggle_bookmark(svc.storage(), &ws_id, 1, Ms(200), Some(Ms(800)))?;
        assert!(removed.is_none());

        // PLY-043/044: expose all four built-ins alongside stored custom plans.
        assert_eq!(
            m3::list_repeat_plans(svc.storage())?,
            el_repeat::RepeatPlan::builtins()
        );
        let custom = m3::save_custom_plan(
            svc.storage(),
            &el_repeat::RepeatPlan {
                id: String::new(),
                name: "My Plan".to_string(),
                builtin: false,
                passes: vec![el_repeat::Pass::default()],
            },
        )?;
        let plans = m3::list_repeat_plans(svc.storage())?;
        assert_eq!(plans.len(), 5);
        assert_eq!(plans.last(), Some(&custom));
        assert!(m3::delete_custom_plan(svc.storage(), &custom.id)?);
        assert!(!m3::delete_custom_plan(svc.storage(), "builtin-simple")?);

        // Playlist dedup + m3u8 export
        let item1 = m3::add_playlist_item(svc.storage(), m3::PlaylistKind::Media, "a.mp3", None)?;
        let item2 = m3::add_playlist_item(svc.storage(), m3::PlaylistKind::Media, "a.mp3", None)?;
        assert_eq!(item1.id, item2.id);
        let all = m3::list_playlist_items(svc.storage())?;
        assert_eq!(all.len(), 1);
        assert!(m3::export_m3u8(&all).contains("a.mp3"));
        Ok(())
    }

    #[test]
    fn at_dct_013_014_015_dictation_session_resume_complete_and_no_ref(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("dct.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for _ in 0..44_100_usize {
            writer.write_sample(1000)?;
        }
        writer.finalize()?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let _ = svc.open_media(&wav_path, true)?;
        let ws_id = svc
            .session
            .as_ref()
            .map_or_default(|s| s.workspace_id.clone());

        // AT-DCT-013: start session, save item, verify in_progress list and resume items.
        let sid = dictation::start_session(
            svc.storage(),
            &ws_id,
            dictation::DictationMode::Sentence,
            "{}",
        )?;
        dictation::save_item(
            svc.storage(),
            &sid,
            &dictation::DictationItemRecord {
                segment_id: "seg-1".to_string(),
                input: "hello world".to_string(),
                result_json: "{}".to_string(),
                hints_json: "[]".to_string(),
                attempts: 2,
                elapsed_ms: 1500,
            },
        )?;
        assert_eq!(
            dictation::list_sessions_by_status(svc.storage(), &ws_id, "in_progress")?.len(),
            1
        );
        let items = dictation::load_session_items(svc.storage(), &sid)?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].attempts, 2);

        // AT-DCT-014 & AT-DCT-015: finish with no reference -> score is None, moved to completed.
        let report = dictation::finish_session(
            svc.storage(),
            &sid,
            &[],
            "en",
            &el_dictation::ScoringPolicy::default(),
        )?;
        assert!(!report.has_reference);
        assert!(report.score.is_none());
        assert_eq!(
            dictation::list_sessions_by_status(svc.storage(), &ws_id, "in_progress")?.len(),
            0
        );
        assert_eq!(
            dictation::list_sessions_by_status(svc.storage(), &ws_id, "completed")?.len(),
            1
        );
        Ok(())
    }

    #[test]
    fn m5_vocab_hard_sentences_and_study_stats() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("m5.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for _ in 0..44_100_usize {
            writer.write_sample(1000)?;
        }
        writer.finalize()?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let _ = svc.open_media(&wav_path, true)?;
        let ws_id = svc
            .session
            .as_ref()
            .map_or_default(|s| s.workspace_id.clone());

        let v = m5::upsert_vocab(svc.storage(), "ephemeral", "ephemeral", 2, "{}")?;
        assert_eq!(v.level, 2);
        assert_eq!(m5::list_vocab(svc.storage(), Some(2))?.len(), 1);

        let hs = m5::add_hard_sentence(
            svc.storage(),
            &ws_id,
            "seg-1",
            "Hard sentence here.",
            m5::HardSentenceSource::Manual,
        )?;
        assert_eq!(hs.snapshot_text, "Hard sentence here.");
        assert_eq!(m5::list_hard_sentences(svc.storage())?.len(), 1);

        // T-506a: historical check-ins without a goal still count.
        study::credit(svc.storage(), "2026-12-13", Some(&ws_id), "listen", 45_000)?;
        svc.storage().conn().execute(
            "INSERT INTO checkin(date,goal_json,done_at) VALUES('2026-12-13','{}',1)",
            [],
        )?;
        let stats = m5::get_study_stats(svc.storage(), "2026-12-13")?;
        assert_eq!(stats.total_active_ms, 45_000);
        assert_eq!(stats.checkin_days, 1);
        assert!(stats.checked_in_today);
        Ok(())
    }

    #[test]
    fn t602_speaking_save_and_score_persists_to_sqlite() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("speak.wav");
        let sr = 16_000_u32;
        let spec = WavSpec {
            channels: 1,
            sample_rate: sr,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        let mut ref_f32 = Vec::with_capacity(16_000);
        for i in 0..16_000_usize {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let v = 0.4 * (2.0 * PI * 220.0 * (i as f32) / (sr as f32)).sin();
            ref_f32.push(v);
            #[allow(clippy::cast_possible_truncation)]
            writer.write_sample((v * 32_000.0) as i16)?;
        }
        writer.finalize()?;

        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&wav_path, true)?;
        let session = svc.session.as_ref().ok_or("missing session")?;
        let seg = &session.segments.as_slice()[0];

        let summary = speaking::save_and_score_recording(
            svc.storage(),
            &svc.data_dir,
            &session.workspace_id,
            &ws.segments[0].id,
            seg,
            &session.pcm_path,
            seg.start,
            seg.end,
            sr,
            &ref_f32,
        )?;
        assert!(summary.overall > 90.0);
        assert!(Path::new(&summary.recording_path).exists());
        Ok(())
    }

    #[test]
    fn opens_two_distinct_media_files_without_segment_id_collision(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use hound::{SampleFormat, WavSpec, WavWriter};

        let dir = tempdir()?;
        let data_dir = dir.path().join("data");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let wav1 = dir.path().join("first.wav");
        let wav2 = dir.path().join("second.wav");
        for (path, amp) in [(&wav1, 10_000_i16), (&wav2, 20_000_i16)] {
            let mut writer = WavWriter::create(path, spec)?;
            for _ in 0..16_000_usize {
                writer.write_sample(amp)?;
            }
            writer.finalize()?;
        }

        let mut svc = AppService::new_in_memory(&data_dir)?;
        let ws1 = svc.open_media(&wav1, true)?;
        let ws2 = svc.open_media(&wav2, true)?;
        assert_ne!(ws1.quick_hash, ws2.quick_hash);
        assert!(!ws1.segments.is_empty());
        assert!(!ws2.segments.is_empty());
        assert_ne!(ws1.segments[0].id, ws2.segments[0].id);
        Ok(())
    }

    #[test]
    fn splits_coarse_asr_chunk_into_sentences_and_snaps_to_vad() {
        let vad = vec![(Ms(800), Ms(14_000)), (Ms(15_000), Ms(29_000))];
        let text =
            "Welcome to ESL Podcast. My name is Dr. Jeff McQuillan. Visit www.eslpod.com today!";
        let parts = split_asr_chunk_sentences(0, 30_000, text, &vad);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].2, "Welcome to ESL Podcast.");
        assert_eq!(parts[1].2, "My name is Dr. Jeff McQuillan.");
        assert_eq!(parts[2].2, "Visit www.eslpod.com today!");
        assert!(parts[0].0 >= 800);
        assert!(parts[2].1 <= 29_000);
    }

    #[test]
    fn t902_aligns_transcript_sentences_to_vad_intervals() {
        let vad = vec![(Ms(500), Ms(2500)), (Ms(3500), Ms(6500))];
        let transcript = "Hello world. How are you today?";
        let segs = align_transcript_to_vad(transcript, &vad, Ms(7000));
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].start, Ms(500));
        assert_eq!(segs[0].end, Ms(2500));
        assert_eq!(segs[0].text, "Hello world.");
        assert_eq!(segs[1].start, Ms(3500));
        assert_eq!(segs[1].end, Ms(6500));
        assert_eq!(segs[1].text, "How are you today?");
    }

    #[test]
    fn play_region_repeats_forever_and_clear_region_restores_loops(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let data_dir = tmp.path().join("data");
        let wav = tmp.path().join("word_loop.wav");
        {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 16_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::create(&wav, spec)?;
            for _ in 0..32_000_usize {
                writer.write_sample(1000_i16)?;
            }
            writer.finalize()?;
        }

        let mut svc = AppService::new_in_memory(&data_dir)?;
        svc.open_media(&wav, true)?;
        let snap1 = svc.play_region(Ms(200), Ms(500))?;
        assert_eq!(snap1.pos_ms, 200);
        assert_eq!(snap1.repeat_mode, RepeatMode::Range);
        assert_eq!(
            svc.session.as_ref().map(|s| s.repeat_state.loops),
            Some(Loops::Forever)
        );
        assert_eq!(snap1.phase, el_repeat::Phase::Playing);

        let token = svc
            .session
            .as_ref()
            .ok_or("missing session")?
            .repeat_state
            .active_token;
        let snap2 = svc.apply_repeat_event(RepeatEvent::RangeFinished { token })?;
        assert_eq!(snap2.pos_ms, 200);
        assert_eq!(snap2.phase, el_repeat::Phase::Playing);
        assert_eq!(
            svc.session
                .as_ref()
                .and_then(|s| s.repeat_state.region)
                .map(|r| (r.from, r.to)),
            Some((Ms(200), Ms(500)))
        );

        let snap3 = svc.clear_region()?;
        assert_eq!(snap3.repeat_mode, RepeatMode::Marked);
        assert_eq!(
            svc.session.as_ref().map(|s| s.repeat_state.loops),
            Some(Loops::Count(1))
        );
        assert!(svc
            .session
            .as_ref()
            .and_then(|s| s.repeat_state.region)
            .is_none());
        Ok(())
    }
    #[test]
    fn ply_044_custom_plans_restore_per_workspace() -> Result<(), Box<dyn std::error::Error>> {
        use el_repeat::{Pass, PassValue, PostPause, RepeatPlan, TextView};
        let dir = tempdir()?;
        let data = dir.path().join("data");
        let wav = dir.path().join("lesson.wav");
        let other = dir.path().join("other.wav");
        for (path, sample) in [(&wav, 2_i16), (&other, 3_i16)] {
            let mut writer = WavWriter::create(
                path,
                WavSpec {
                    channels: 1,
                    sample_rate: 16000,
                    bits_per_sample: 16,
                    sample_format: SampleFormat::Int,
                },
            )?;
            for _ in 0..16000 {
                writer.write_sample(sample)?;
            }
            writer.finalize()?;
            fs::write(path.with_extension("lrc"), "[00:00.00]Lesson\n")?;
        }
        let mut svc = AppService::new(&data)?;
        svc.open_media(&wav, true)?;
        let mut plan = RepeatPlan {
            id: String::new(),
            builtin: false,
            name: " Practice ".into(),
            passes: vec![
                Pass {
                    rate: PassValue::Fixed(0.75),
                    volume: PassValue::Fixed(0.6),
                    post_pause: PostPause::Fixed(Ms(300)),
                    text_view: TextView::TranslationOnly,
                },
                Pass {
                    text_view: TextView::ShowAll,
                    ..Pass::default()
                },
            ],
        };
        let snap = svc.save_repeat_plan(&plan)?;
        plan.id.clone_from(&snap.plan_id);
        assert_eq!(snap.text_view, TextView::TranslationOnly);
        assert_eq!(snap.effective_rate.to_bits(), 0.75_f32.to_bits());
        plan.name = "Renamed".into();
        assert_eq!(svc.save_repeat_plan(&plan)?.plan_id, plan.id);
        svc.set_loops(Loops::Count(5))?;
        svc.play_region(Ms(100), Ms(500))?;
        drop(svc);
        let mut svc = AppService::new(&data)?;
        svc.open_media(&other, true)?;
        let other_snap = svc.poll_playback().ok_or("no snapshot")?;
        assert_eq!(other_snap.plan_id, "builtin-simple");
        assert_eq!(other_snap.loop_count, Some(1));
        svc.set_loops(Loops::Forever)?;
        svc.open_media(&wav, true)?;
        let restored = svc.poll_playback().ok_or("no snapshot")?;
        assert_eq!(restored.plan_id, plan.id);
        assert_eq!(restored.loop_count, Some(5));
        assert_eq!(restored.repeat_mode, RepeatMode::Marked);
        assert_eq!(restored.phase, Phase::Idle);
        assert_eq!(m3::list_repeat_plans(svc.storage())?.last(), Some(&plan));
        assert!(svc.delete_repeat_plan("builtin-simple").is_err());
        assert_eq!(svc.delete_repeat_plan(&plan.id)?.plan_id, "builtin-simple");
        svc.open_media(&other, true)?;
        assert_eq!(svc.poll_playback().ok_or("no snapshot")?.loop_count, None);
        svc.open_media(&wav, true)?;
        assert_eq!(
            svc.poll_playback().ok_or("no snapshot")?.plan_id,
            "builtin-simple"
        );
        Ok(())
    }

    #[test]
    fn ply_044_reject_invalid_plan_edits() -> Result<(), Box<dyn std::error::Error>> {
        let storage = Storage::open_in_memory()?;
        let mut plan = el_repeat::RepeatPlan::simple();
        assert!(m3::save_custom_plan(&storage, &plan).is_err());
        plan.builtin = false;
        assert!(m3::save_custom_plan(&storage, &plan).is_err());
        plan.id.clear();
        plan.passes[0].rate = el_repeat::PassValue::Fixed(3.5);
        assert!(m3::save_custom_plan(&storage, &plan).is_err());
        plan.passes.clear();
        assert!(m3::save_custom_plan(&storage, &plan).is_err());
        assert_eq!(m3::list_repeat_plans(&storage)?.len(), 4);
        Ok(())
    }
}
