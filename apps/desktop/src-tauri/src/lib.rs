//! Tauri 2 shell for `EchoLoop`: commands, events, and `AppState` wiring.

#![allow(clippy::needless_pass_by_value)]

mod repeat_plans;
use el_app::dictation::{
    finish_session as dict_finish_session, list_sessions_by_status as dict_list_sessions,
    save_item as dict_save_item, start_session as dict_start_session, DictationItemRecord,
    DictationMode as AppDictationMode,
};
use el_app::m3::{
    add_playlist_item, list_bookmarks, list_playlist_items, toggle_bookmark as m3_toggle_bookmark,
    PlaylistKind,
};
use el_app::m5::{
    add_hard_sentence, list_vocab as m5_list_vocab, review_items, upsert_vocab, HardSentenceSource,
};
use el_app::{AppService, AppServiceError, PlaybackSnapshot, SegmentDto, WorkspaceSnapshot};
use el_dictation::{
    align, check_sentence_order as dict_check_sentence_order,
    scramble_tokens as dict_scramble_tokens, ScoringPolicy, TokenStatus, WrongKind,
};
use el_dsp::SegmentationParams;
use el_model::Ms;
use el_repeat::{Action, Button, Phase, RepeatMode};
use repeat_plans::{RepeatPlanDto, SubtitleView};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};
use tauri_specta::{collect_commands, Builder};

/// Application error payload across IPC (`ARCHITECTURE §7`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    /// Stable machine-readable error code.
    pub code: String,
    /// Frontend i18n message key.
    pub message_key: String,
    /// Optional diagnostic detail.
    pub detail: Option<String>,
}

impl From<AppServiceError> for AppError {
    fn from(err: AppServiceError) -> Self {
        if matches!(err, AppServiceError::ReviewChanged) {
            return Self {
                code: "REVIEW_CHANGED".into(),
                message_key: "library.changed".into(),
                detail: None,
            };
        }
        Self {
            code: "APP_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(err.to_string()),
        }
    }
}

/// Basic runtime health check response.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    /// Application version string.
    pub version: String,
    /// Active IPC protocol marker.
    pub ready: bool,
}

/// Segment DTO exported to TypeScript.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SegmentViewDto {
    /// Segment ID.
    pub id: String,
    /// Start timestamp in milliseconds.
    pub start_ms: f64,
    /// End timestamp in milliseconds.
    pub end_ms: f64,
    /// Original text.
    pub text: String,
    /// Translation text.
    pub translation: String,
    /// Whether segment is enabled in `Marked` mode.
    pub selected: bool,
}

/// Workspace DTO returned by `open_media`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceViewDto {
    /// Diagnostic for an unavailable audio output device.
    pub output_error: Option<String>,
    /// Quick hash for `el://peaks/<quickHash>/<level>`.
    pub quick_hash: String,
    /// Media title.
    pub title: String,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Total media duration in milliseconds.
    pub duration_ms: f64,
    /// Loaded segments.
    pub segments: Vec<SegmentViewDto>,
    /// Active repeat mode (`"marked" | "range" | "continuous"`).
    pub repeat_mode: String,
    /// Currently selected segment ID.
    pub current_segment_id: Option<String>,
    /// Current playback rate.
    pub rate: f32,
    /// Current volume.
    pub volume: f32,
}

/// Active A-B region DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegionDto {
    /// Inclusive start timestamp in milliseconds.
    pub from_ms: f64,
    /// Exclusive end timestamp in milliseconds.
    pub to_ms: f64,
}

/// Live playback state DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackViewDto {
    /// PLY-080: actual playback speed including fixed-rate passes.
    pub effective_rate: f32,
    /// Playhead position in milliseconds.
    pub pos_ms: f64,
    /// Whether audio is currently playing.
    pub is_playing: bool,
    /// Scheduler phase.
    pub phase: String,
    /// Active repeat mode.
    pub repeat_mode: String,
    /// Current segment ID.
    pub current_segment_id: Option<String>,
    /// Active A-B region.
    pub region: Option<RegionDto>,
    /// Active repeat preset.
    pub plan_id: String,
    /// Passes per plan.
    pub pass_count: u32,
    /// Rounds, absent for infinite repetition.
    pub loop_count: Option<u16>,
    /// Subtitle override for the current pass.
    pub text_view: SubtitleView,
    /// Remaining post-pass delay in milliseconds.
    pub wait_ms: u32,
    /// Zero-based pass index.
    pub pass_index: u32,
    /// Zero-based loop index.
    pub loop_index: u16,
    /// Current rate.
    pub rate: f32,
    /// Current volume.
    pub volume: f32,
}

/// Dictation token diff item DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DictationTokenDto {
    /// Reference token text.
    pub reference: String,
    /// `"correct" | "missing" | "spelling" | "wrongWord"`.
    pub status: String,
    /// User-typed token if mismatched.
    pub typed: Option<String>,
}

/// Sentence dictation alignment result DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DictationCheckDto {
    /// Integer score `0..=100`.
    pub score: u8,
    /// Total scored reference tokens.
    pub n: u32,
    /// Correct count.
    pub c: u32,
    /// Substituted count.
    pub s: u32,
    /// Missing count.
    pub d: u32,
    /// Extra count.
    pub i: u32,
    /// Per-reference-token diff items.
    pub items: Vec<DictationTokenDto>,
    /// Extra typed tokens.
    pub extras: Vec<String>,
    /// Four-category error diagnosis & phonetic tags (`SPEC-DIAG`).
    pub diagnosis: Option<DiagnosisViewDto>,
}

/// Completed dictation report DTO (`T-407`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DictationReportDto {
    /// `"word" | "sentence" | "free"`.
    pub mode: String,
    /// Whether reference text was available.
    pub has_reference: bool,
    /// Integer score `0..=100` if reference exists.
    pub score: Option<u8>,
    /// Total scored tokens.
    pub n: u32,
    /// Correct tokens.
    pub c: u32,
    /// Substituted tokens.
    pub s: u32,
    /// Missing tokens.
    pub d: u32,
    /// Extra tokens.
    pub i: u32,
    /// Total elapsed milliseconds.
    pub elapsed_ms: f64,
}

/// Dictation session history item DTO (`T-407`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DictationSessionViewDto {
    /// Session ULID.
    pub id: String,
    /// `"word" | "sentence" | "free"`.
    pub mode: String,
    /// `"in_progress" | "completed"`.
    pub status: String,
    /// Epoch start timestamp in seconds.
    pub started_at: f64,
    /// Epoch finish timestamp in seconds.
    pub finished_at: Option<f64>,
    /// Completed report if available.
    pub report: Option<DictationReportDto>,
}

/// Diagnosed dictation error item (`DIAG-001`, `DIAG-003`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosedItemDto {
    /// Reference token.
    pub reference: String,
    /// Typed token, if any.
    pub typed: Option<String>,
    /// Error category (`spelling` | `morphologyOrFunction` | `vocab` | `phoneticPerception`).
    pub category: String,
    /// Phonetic boundary tags (`linking` | `flapping` | `weakForm` | `elision` | `assimilation`).
    pub phonetic_tags: Vec<String>,
}

/// Full dictation diagnosis report (`DIAG-004`, `DIAG-005`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosisViewDto {
    /// Spelling error count.
    pub spelling_count: u32,
    /// Morphology / function-word error count.
    pub morphology_count: u32,
    /// Unknown vocabulary error count.
    pub vocab_count: u32,
    /// Phonetic perception error count.
    pub phonetic_count: u32,
    /// Per-error diagnosed items.
    pub items: Vec<DiagnosedItemDto>,
    /// Actionable recommendation text.
    pub recommendation: String,
    /// Recommended UI action (`practice_speaking` | `add_vocab` | `replay_slow`).
    pub recommended_action: String,
}

/// Bookmark DTO (`0..=9`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkViewDto {
    /// Slot `0..=9`.
    pub slot: u8,
    /// Start timestamp in milliseconds.
    pub from_ms: f64,
    /// Optional end timestamp in milliseconds.
    pub to_ms: Option<f64>,
}

/// Playlist entry DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItemViewDto {
    /// Entry ID.
    pub id: String,
    /// Entry kind.
    pub kind: String,
    /// File path.
    pub path: String,
}

/// Vocabulary entry DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VocabViewDto {
    /// Entry ID.
    pub id: String,
    /// Surface word.
    pub word: String,
    /// Lemma.
    pub lemma: String,
    /// Mastery level `1..=5`.
    pub level: u8,
    /// Context JSON/note.
    pub context_json: String,
}

/// Hard sentence DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HardSentenceViewDto {
    /// Entry ID.
    pub id: String,
    /// Segment ID.
    pub segment_id: String,
    /// Snapshot text.
    pub snapshot_text: String,
    /// Collection activity.
    pub source: String,
    /// Current media location.
    pub path: String,
    /// Local date.
    pub day: String,
    /// Source sentence missing or edited.
    pub changed: bool,
}

/// Recent lesson and saved position.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecentLessonDto {
    /// Location of the source file.
    pub path: String,
    /// Identity of the current media.
    pub quick_hash: String,
    /// Saved playback position.
    pub position_ms: u32,
    /// Media length.
    pub duration_ms: u32,
}

/// Study statistics DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyStatsViewDto {
    /// Total active study time in milliseconds.
    pub total_active_ms: String,
    /// Time this local study day.
    pub today_ms: u32,
    /// Time since Monday.
    pub week_ms: u32,
    /// Daily goal.
    pub goal_ms: u32,
    /// Consecutive checked days.
    pub streak: u32,
    /// Seven study dates ending today.
    pub days: Vec<(String, bool, u32)>,
    /// Today's active time by activity.
    pub activities: Vec<(String, u32)>,
    /// Last opened media with study history.
    pub recent: Vec<RecentLessonDto>,
    /// Number of checked-in days.
    pub checkin_days: u32,
    /// Whether today is checked in.
    pub checked_in_today: bool,
}

/// Per-phoneme pronunciation score DTO (`T-604`, `T-605`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhonemeScoreViewDto {
    /// IPA phoneme symbol.
    pub phoneme: String,
    /// Score (`0..=100`).
    pub score: f32,
}

/// Per-word pronunciation score DTO (`T-605`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WordScoreViewDto {
    /// Word text.
    pub word: String,
    /// Start timestamp in milliseconds.
    pub start_ms: f64,
    /// End timestamp in milliseconds.
    pub end_ms: f64,
    /// Overall word score (`0..=100`).
    pub score: f32,
    /// Local intonation score (`0..=100`).
    pub intonation: f32,
    /// Local energy clarity score (`0..=100`).
    pub energy: f32,
    /// Per-phoneme breakdown.
    pub phonemes: Vec<PhonemeScoreViewDto>,
}

/// Local Wav2Vec2 CTC-GOP phoneme score item (`T-604`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CtcGopPhoneDto {
    /// Character / phoneme label.
    pub label: String,
    /// GOP confidence score (`0..=100`).
    pub score: f32,
}

/// Local Wav2Vec2 CTC-GOP word score item (`T-604`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CtcGopWordDto {
    /// Reference word.
    pub word: String,
    /// Word GOP score (`0..=100`).
    pub score: f32,
    /// Per-character/phoneme breakdown.
    pub phones: Vec<CtcGopPhoneDto>,
}

/// Local Wav2Vec2 CTC-GOP + ASR transcript result (`T-604`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CtcGopScoreDto {
    /// Overall GOP score (`0..=100`).
    pub overall: f32,
    /// Actual CTC-decoded transcript of what user spoke.
    pub recognized_text: String,
    /// Execution device (`cuda` or `cpu`).
    pub device: String,
    /// Per-word breakdown.
    pub words: Vec<CtcGopWordDto>,
}

/// Azure Cloud Pronunciation Assessment result (`T-903`, Tier C).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AzurePronunciationDto {
    /// Overall pronunciation score (`0..=100`).
    pub pron_score: f32,
    /// Accuracy score (`0..=100`).
    pub accuracy_score: f32,
    /// Fluency score (`0..=100`).
    pub fluency_score: f32,
    /// Completeness score (`0..=100`).
    pub completeness_score: f32,
    /// Prosody score (`0..=100`).
    pub prosody_score: f32,
    /// Recognized text from Azure STT.
    pub recognized_text: String,
}

/// Historical speaking recording item DTO.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecordingHistoryViewDto {
    /// Recording ULID.
    pub recording_id: String,
    /// Duration in ms.
    pub duration_ms: f64,
    /// Creation epoch seconds.
    pub created_at: f64,
    /// Overall score (`0..=100`).
    pub overall: f32,
    /// Intonation score.
    pub intonation: f32,
    /// Fluency score.
    pub fluency: f32,
}

/// Speaking prosody score DTO (`T-602`, `T-603`, `T-605`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeakingScoreViewDto {
    /// Recording ID.
    pub recording_id: String,
    /// Saved WAV path.
    pub recording_path: String,
    /// Overall score (`0..=100`).
    pub overall: f32,
    /// Intonation score.
    pub intonation: f32,
    /// Fluency score.
    pub fluency: f32,
    /// Volume score.
    pub volume: f32,
    /// Completeness score.
    pub completeness: f32,
    /// Reference F0 contour (`null` = unvoiced).
    pub ref_f0: Vec<Option<f32>>,
    /// User F0 contour (`null` = unvoiced).
    pub user_f0: Vec<Option<f32>>,
    /// Downsampled reference amplitude envelope (`0..=1`).
    pub ref_wave: Vec<f32>,
    /// Downsampled user recording amplitude envelope (`0..=1`).
    pub user_wave: Vec<f32>,
    /// Per-word & per-phoneme pronunciation breakdown.
    pub word_scores: Vec<WordScoreViewDto>,
}

/// Dictionary entry DTO (`T-501`, `T-502`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DictEntryDto {
    /// Headword.
    pub word: String,
    /// IPA phonetic transcription.
    pub phonetic_ipa: String,
    /// English definition.
    pub definition_en: String,
    /// Chinese translation.
    pub translation_zh: String,
    /// Part of speech.
    pub pos: String,
    /// Frequency rank.
    pub frq_rank: Option<u32>,
    /// Oxford 3000/5000 flag.
    pub oxford: bool,
}

/// Export / merge summary DTO (`T-704`, `T-705`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummaryDto {
    /// Number of exported segments or merged files.
    pub segment_count: u32,
    /// Total output duration in milliseconds.
    pub total_duration_ms: f64,
    /// Output WAV file path.
    pub out_wav: String,
    /// Optional synced `.lrc` file path.
    pub out_lrc: Option<String>,
}

/// Word timing DTO for word-level repeat & shadowing drills.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WordTimingViewDto {
    /// Word text.
    pub word: String,
    /// Word start timestamp in milliseconds.
    pub start_ms: f64,
    /// Word end timestamp in milliseconds.
    pub end_ms: f64,
}

struct ManagedApp(Arc<Mutex<AppService>>);

fn lock_app<'a>(
    state: &'a State<'_, ManagedApp>,
) -> Result<std::sync::MutexGuard<'a, AppService>, AppError> {
    state.0.lock().map_err(|_| AppError {
        code: "STATE_POISONED".to_string(),
        message_key: "errors.statePoisoned".to_string(),
        detail: None,
    })
}

#[tauri::command]
fn app_health() -> HealthStatus {
    HealthStatus {
        version: env!("CARGO_PKG_VERSION").to_string(),
        ready: true,
    }
}

#[tauri::command]
async fn open_media(
    state: State<'_, ManagedApp>,
    path: String,
    review_id: Option<String>,
) -> Result<WorkspaceViewDto, AppError> {
    let app = Arc::clone(&state.0);
    let ws = tauri::async_runtime::spawn_blocking(move || {
        let mut svc = app.lock().map_err(|_| AppError {
            code: "STATE_POISONED".to_string(),
            message_key: "errors.statePoisoned".to_string(),
            detail: None,
        })?;
        match review_id {
            Some(id) => svc.open_review(&id, false),
            None => svc.open_media(Path::new(&path), false),
        }
        .map_err(AppError::from)
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })??;
    Ok(workspace_to_dto(ws))
}

#[tauri::command]
fn dispatch_repeat_action(
    state: State<'_, ManagedApp>,
    action: String,
) -> Result<PlaybackViewDto, AppError> {
    if action == "repeat.cycleMode" {
        return lock_app(&state)?
            .cycle_repeat_mode()
            .map(playback_to_dto)
            .map_err(AppError::from);
    }
    let parsed = match action.as_str() {
        "repeat.key1" => Action::RepeatKey1,
        "repeat.key2" => Action::RepeatKey2,
        "segment.prev" => Action::SegmentPrev,
        "segment.next" => Action::SegmentNext,
        "seek.regionStart" => Action::SeekRegionStart,
        "seek.back" => Action::VideoBack,
        "seek.fwd" => Action::VideoForward,
        "video.practice" => Action::PreparePractice,
        "transport.toggle" => Action::TransportToggle,
        _ => {
            return Err(AppError {
                code: "UNKNOWN_ACTION".to_string(),
                message_key: "errors.unknownAction".to_string(),
                detail: Some(action),
            });
        }
    };
    let mut svc = lock_app(&state)?;
    let snap = svc.dispatch_action(parsed)?;
    Ok(playback_to_dto(snap))
}

#[tauri::command]
fn click_waveform(
    state: State<'_, ManagedApp>,
    at_ms: f64,
    button: String,
    highlighted: bool,
    segment_index: Option<u32>,
) -> Result<PlaybackViewDto, AppError> {
    let btn = if button == "right" {
        Button::Right
    } else {
        Button::Left
    };
    let mut svc = lock_app(&state)?;
    #[allow(clippy::cast_possible_truncation)]
    let snap = svc.click_waveform(
        at_ms.round() as i64,
        btn,
        highlighted,
        segment_index.and_then(|i| usize::try_from(i).ok()),
    )?;
    Ok(playback_to_dto(snap))
}

#[tauri::command]
fn set_playback_rate(state: State<'_, ManagedApp>, rate: f32) -> Result<f32, AppError> {
    let mut svc = lock_app(&state)?;
    Ok(svc.set_rate(rate)?)
}

#[tauri::command]
fn set_playback_volume(state: State<'_, ManagedApp>, volume: f32) -> Result<f32, AppError> {
    let mut svc = lock_app(&state)?;
    Ok(svc.set_volume(volume)?)
}

#[tauri::command]
fn list_repeat_plans(state: State<'_, ManagedApp>) -> Result<Vec<RepeatPlanDto>, AppError> {
    Ok(el_app::m3::list_repeat_plans(lock_app(&state)?.storage())?
        .into_iter()
        .map(RepeatPlanDto::from)
        .collect())
}

#[tauri::command]
fn save_repeat_plan(
    state: State<'_, ManagedApp>,
    plan: RepeatPlanDto,
) -> Result<PlaybackViewDto, AppError> {
    Ok(playback_to_dto(
        lock_app(&state)?.save_repeat_plan(&plan.into())?,
    ))
}

#[tauri::command]
fn delete_repeat_plan(
    state: State<'_, ManagedApp>,
    id: String,
) -> Result<PlaybackViewDto, AppError> {
    Ok(playback_to_dto(lock_app(&state)?.delete_repeat_plan(&id)?))
}

#[tauri::command]
fn set_repeat_plan(state: State<'_, ManagedApp>, id: String) -> Result<PlaybackViewDto, AppError> {
    Ok(playback_to_dto(lock_app(&state)?.set_repeat_plan(&id)?))
}

#[tauri::command]
fn set_repeat_loops(
    state: State<'_, ManagedApp>,
    count: Option<u16>,
) -> Result<PlaybackViewDto, AppError> {
    let loops = count.map_or(el_repeat::Loops::Forever, el_repeat::Loops::Count);
    Ok(playback_to_dto(lock_app(&state)?.set_loops(loops)?))
}

#[tauri::command]
fn set_repeat_mode(
    state: State<'_, ManagedApp>,
    mode: String,
) -> Result<PlaybackViewDto, AppError> {
    let parsed = RepeatMode::from_name(&mode);
    let mut svc = lock_app(&state)?;
    let snap = svc.set_repeat_mode(parsed)?;
    Ok(playback_to_dto(snap))
}

#[tauri::command]
fn poll_playback(state: State<'_, ManagedApp>) -> Result<Option<PlaybackViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    Ok(svc.poll_playback().map(playback_to_dto))
}

#[tauri::command]
fn search_subtitles(
    state: State<'_, ManagedApp>,
    query: String,
    replacement: String,
    column: String,
    pattern: bool,
    expected: Option<Vec<(String, String, String)>>,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let result = lock_app(&state)?.search_subtitles(
        &query,
        &replacement,
        &column,
        pattern,
        expected.as_deref(),
    )?;
    Ok(result.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn edit_subtitle(
    state: State<'_, ManagedApp>,
    segment_id: String,
    previous_text: String,
    previous_translation: String,
    text: String,
    translation: String,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let segs = lock_app(&state)?.edit_subtitle(
        &segment_id,
        &previous_text,
        &previous_translation,
        &text,
        &translation,
    )?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn split_segment_at(
    state: State<'_, ManagedApp>,
    at_ms: f64,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    #[allow(clippy::cast_possible_truncation)]
    let segs = svc.split_segment_at(at_ms.round() as i64)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn boundary_audition(
    state: State<'_, ManagedApp>,
    enabled: Option<bool>,
) -> Result<bool, AppError> {
    Ok(lock_app(&state)?.boundary_audition(enabled)?)
}

#[tauri::command]
fn preview_boundary(state: State<'_, ManagedApp>, at_ms: u32) -> Result<(), AppError> {
    Ok(lock_app(&state)?.preview_boundary(Ms(i64::from(at_ms)))?)
}

#[tauri::command]
fn merge_prev_segment(
    state: State<'_, ManagedApp>,
    segment_id: String,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.merge_prev_segment(&segment_id)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn delete_segment(
    state: State<'_, ManagedApp>,
    segment_id: String,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.delete_segment(&segment_id)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn merge_next_segment(
    state: State<'_, ManagedApp>,
    segment_id: String,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.merge_next_segment(&segment_id)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn move_segment_boundary(
    state: State<'_, ManagedApp>,
    segment_id: String,
    edge: String,
    to_ms: f64,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    #[allow(clippy::cast_possible_truncation)]
    let segs = svc.move_segment_boundary(&segment_id, &edge, to_ms.round() as i64)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn shift_all_segments(
    state: State<'_, ManagedApp>,
    delta_ms: f64,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    #[allow(clippy::cast_possible_truncation)]
    let segs = svc.shift_all_segments(delta_ms.round() as i64)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn undo_segment_edit(state: State<'_, ManagedApp>) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.undo_segment_edit()?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn redo_segment_edit(state: State<'_, ManagedApp>) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.redo_segment_edit()?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn review_segments(
    state: State<'_, ManagedApp>,
    min_segment_ms: u32,
) -> Result<Vec<(String, String)>, AppError> {
    Ok(lock_app(&state)?.review_segments(min_segment_ms)?)
}

#[tauri::command]
fn pause_centers(
    state: State<'_, ManagedApp>,
    noise_threshold: u16,
    min_pause_ms: u32,
) -> Result<Vec<u32>, AppError> {
    Ok(lock_app(&state)?.pause_centers(noise_threshold, min_pause_ms)?)
}

#[tauri::command]
fn preview_auto_segment(
    state: State<'_, ManagedApp>,
    noise_threshold: u16,
    min_pause_ms: u32,
    min_segment_ms: u32,
    allowed_noise_bursts: u32,
    trim_silence: bool,
) -> Result<Vec<[f64; 2]>, AppError> {
    let svc = lock_app(&state)?;
    let params = SegmentationParams {
        noise_threshold,
        min_pause_ms,
        min_segment_ms,
        allowed_noise_bursts,
        trim_silence,
    };
    let intervals = svc.preview_auto_segment(params, None)?;
    #[allow(clippy::cast_precision_loss)]
    Ok(intervals
        .into_iter()
        .map(|(s, e)| [s as f64, e as f64])
        .collect())
}

#[tauri::command]
fn apply_auto_segment(
    state: State<'_, ManagedApp>,
    noise_threshold: u16,
    min_pause_ms: u32,
    min_segment_ms: u32,
    allowed_noise_bursts: u32,
    trim_silence: bool,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let params = SegmentationParams {
        noise_threshold,
        min_pause_ms,
        min_segment_ms,
        allowed_noise_bursts,
        trim_silence,
    };
    let segs = svc.apply_auto_segment(params, None)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

fn low_vocab_words(state: &State<'_, ManagedApp>) -> std::collections::HashSet<String> {
    lock_app(state)
        .ok()
        .and_then(|svc| m5_list_vocab(svc.storage(), None).ok())
        .map_or_default(|list| {
            list.into_iter()
                .filter(|v| v.level <= 2)
                .flat_map(|v| [v.word.to_ascii_lowercase(), v.lemma.to_ascii_lowercase()])
                .collect()
        })
}

#[tauri::command]
fn check_dictation_sentence(
    state: State<'_, ManagedApp>,
    reference: String,
    input: String,
    lang: String,
    vocab_size: Option<u32>,
) -> DictationCheckDto {
    let policy = ScoringPolicy {
        punctuation: el_dictation::PunctuationPolicy::Ignore,
        ..ScoringPolicy::default()
    };
    let res = align(&reference, &input, &lang, &policy);

    let dict_db = el_storage::default_data_dir()
        .ok()
        .map(|d| d.join("dict.db"))
        .filter(|p| p.exists())
        .and_then(|p| el_dict::DictDb::open(&p).ok());

    let low_vocab = low_vocab_words(&state);
    let effective_vocab_size = vocab_size.unwrap_or(el_diag::DEFAULT_VOCAB_SIZE);
    let diag = el_diag::diagnose_alignment(
        &res,
        effective_vocab_size,
        |word| {
            dict_db
                .as_ref()
                .and_then(|db| db.lookup(word).ok().flatten())
                .and_then(|entry| entry.frq_rank)
        },
        |word| {
            dict_db
                .as_ref()
                .is_some_and(|db| db.lookup(word).ok().flatten().is_some())
        },
        |word| low_vocab.contains(&word.to_ascii_lowercase()),
    );
    let diag_dto = DiagnosisViewDto {
        spelling_count: u32::try_from(diag.spelling_count).unwrap_or(u32::MAX),
        morphology_count: u32::try_from(diag.morphology_count).unwrap_or(u32::MAX),
        vocab_count: u32::try_from(diag.vocab_count).unwrap_or(u32::MAX),
        phonetic_count: u32::try_from(diag.phonetic_count).unwrap_or(u32::MAX),
        items: diag
            .items
            .into_iter()
            .map(|d| DiagnosedItemDto {
                reference: d.reference,
                typed: d.typed,
                category: match d.category {
                    el_diag::ErrorCategory::Spelling => "spelling",
                    el_diag::ErrorCategory::MorphologyOrFunction => "morphologyOrFunction",
                    el_diag::ErrorCategory::Vocab => "vocab",
                    el_diag::ErrorCategory::PhoneticPerception => "phoneticPerception",
                }
                .to_string(),
                phonetic_tags: d
                    .phonetic_tags
                    .into_iter()
                    .map(|t| {
                        match t {
                            el_diag::PhoneticTag::Linking => "linking",
                            el_diag::PhoneticTag::Flapping => "flapping",
                            el_diag::PhoneticTag::WeakForm => "weakForm",
                            el_diag::PhoneticTag::Elision => "elision",
                            el_diag::PhoneticTag::Assimilation => "assimilation",
                        }
                        .to_string()
                    })
                    .collect(),
            })
            .collect(),
        recommendation: diag.recommendation,
        recommended_action: diag.recommended_action,
    };
    let items = res
        .items
        .into_iter()
        .map(|it| {
            let (status, typed) = match it.status {
                TokenStatus::Correct => ("correct".to_string(), None),
                TokenStatus::Missing => ("missing".to_string(), None),
                TokenStatus::Wrong { typed, kind } => {
                    let s = match kind {
                        WrongKind::Spelling => "spelling",
                        WrongKind::WrongWord => "wrongWord",
                    };
                    (s.to_string(), Some(typed))
                }
            };
            DictationTokenDto {
                reference: it.reference.text,
                status,
                typed,
            }
        })
        .collect();
    let extras = res.extras.into_iter().map(|e| e.typed.text).collect();

    DictationCheckDto {
        score: res.stats.score,
        n: u32::try_from(res.stats.n).unwrap_or(u32::MAX),
        c: u32::try_from(res.stats.c).unwrap_or(u32::MAX),
        s: u32::try_from(res.stats.s).unwrap_or(u32::MAX),
        d: u32::try_from(res.stats.d).unwrap_or(u32::MAX),
        i: u32::try_from(res.stats.i).unwrap_or(u32::MAX),
        items,
        extras,
        diagnosis: Some(diag_dto),
    }
}

fn parse_app_dictation_mode(mode: &str) -> AppDictationMode {
    match mode {
        "word" => AppDictationMode::Word,
        "free" => AppDictationMode::Free,
        _ => AppDictationMode::Sentence,
    }
}

const fn app_dictation_mode_str(mode: AppDictationMode) -> &'static str {
    match mode {
        AppDictationMode::Word => "word",
        AppDictationMode::Sentence => "sentence",
        AppDictationMode::Free => "free",
    }
}

#[allow(clippy::cast_precision_loss)]
fn report_to_dto(r: el_app::dictation::DictationReport) -> DictationReportDto {
    DictationReportDto {
        mode: app_dictation_mode_str(r.mode).to_string(),
        has_reference: r.has_reference,
        score: r.score,
        n: u32::try_from(r.n).unwrap_or(u32::MAX),
        c: u32::try_from(r.c).unwrap_or(u32::MAX),
        s: u32::try_from(r.s).unwrap_or(u32::MAX),
        d: u32::try_from(r.d).unwrap_or(u32::MAX),
        i: u32::try_from(r.i).unwrap_or(u32::MAX),
        elapsed_ms: r.elapsed_ms as f64,
    }
}

#[tauri::command]
fn start_dictation_session(state: State<'_, ManagedApp>, mode: String) -> Result<String, AppError> {
    let svc = lock_app(&state)?;
    let ws_id = svc
        .active_workspace_id()
        .ok_or(AppServiceError::NoActiveSession)?;
    Ok(dict_start_session(
        svc.storage(),
        ws_id,
        parse_app_dictation_mode(&mode),
        "{}",
    )?)
}

#[tauri::command]
#[allow(clippy::cast_possible_truncation)]
fn save_dictation_item(
    state: State<'_, ManagedApp>,
    session_id: String,
    segment_id: String,
    input: String,
    attempts: u32,
    elapsed_ms: f64,
) -> Result<(), AppError> {
    let svc = lock_app(&state)?;
    let item = DictationItemRecord {
        segment_id,
        input,
        result_json: "{}".to_string(),
        hints_json: "{}".to_string(),
        attempts,
        elapsed_ms: elapsed_ms.round() as i64,
    };
    dict_save_item(svc.storage(), &session_id, &item)?;
    Ok(())
}

#[tauri::command]
fn finish_dictation_session(
    state: State<'_, ManagedApp>,
    session_id: String,
    lang: String,
) -> Result<DictationReportDto, AppError> {
    let svc = lock_app(&state)?;
    let refs = svc.active_segment_references();
    let policy = ScoringPolicy {
        punctuation: el_dictation::PunctuationPolicy::Ignore,
        ..ScoringPolicy::default()
    };
    let report = dict_finish_session(svc.storage(), &session_id, &refs, &lang, &policy)?;
    Ok(report_to_dto(report))
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
fn list_dictation_history(
    state: State<'_, ManagedApp>,
) -> Result<Vec<DictationSessionViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let Some(ws_id) = svc.active_workspace_id() else {
        return Ok(Vec::new());
    };
    let rows = dict_list_sessions(svc.storage(), ws_id, "completed")?;
    Ok(rows
        .into_iter()
        .map(|s| DictationSessionViewDto {
            id: s.id,
            mode: app_dictation_mode_str(s.mode).to_string(),
            status: s.status,
            started_at: s.started_at as f64,
            finished_at: s.finished_at.map(|t| t as f64),
            report: s.report.map(report_to_dto),
        })
        .collect())
}

#[tauri::command]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn toggle_bookmark(
    state: State<'_, ManagedApp>,
    slot: u8,
    from_ms: f64,
) -> Result<Vec<BookmarkViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let ws_id = svc
        .active_workspace_id()
        .ok_or(AppServiceError::NoActiveSession)?;
    let _ = m3_toggle_bookmark(svc.storage(), ws_id, slot, Ms(from_ms.round() as i64), None)?;
    let list = list_bookmarks(svc.storage(), ws_id)?;
    Ok(list
        .into_iter()
        .map(|b| BookmarkViewDto {
            slot: b.slot,
            from_ms: b.from_ms.0 as f64,
            to_ms: b.to_ms.map(|m| m.0 as f64),
        })
        .collect())
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
fn get_bookmarks(state: State<'_, ManagedApp>) -> Result<Vec<BookmarkViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let Some(ws_id) = svc.active_workspace_id() else {
        return Ok(Vec::new());
    };
    let list = list_bookmarks(svc.storage(), ws_id)?;
    Ok(list
        .into_iter()
        .map(|b| BookmarkViewDto {
            slot: b.slot,
            from_ms: b.from_ms.0 as f64,
            to_ms: b.to_ms.map(|m| m.0 as f64),
        })
        .collect())
}

#[tauri::command]
fn add_playlist_entry(
    state: State<'_, ManagedApp>,
    path: String,
) -> Result<Vec<PlaylistItemViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let _ = add_playlist_item(svc.storage(), PlaylistKind::Media, &path, None)?;
    let items = list_playlist_items(svc.storage())?;
    Ok(items
        .into_iter()
        .map(|it| PlaylistItemViewDto {
            id: it.id,
            kind: format!("{:?}", it.kind),
            path: it.path,
        })
        .collect())
}

#[tauri::command]
fn get_playlist_entries(
    state: State<'_, ManagedApp>,
) -> Result<Vec<PlaylistItemViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let items = list_playlist_items(svc.storage())?;
    Ok(items
        .into_iter()
        .map(|it| PlaylistItemViewDto {
            id: it.id,
            kind: format!("{:?}", it.kind),
            path: it.path,
        })
        .collect())
}

#[tauri::command]
async fn pick_folder() -> Result<Option<String>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(|| rfd::FileDialog::new().pick_folder())
        .await
        .map_err(|e| AppError {
            code: "DIALOG_ERROR".to_string(),
            message_key: "errors.dialog".to_string(),
            detail: Some(e.to_string()),
        })?;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

fn collect_media_in_dir(dir: &Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<std::path::PathBuf> =
        entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_media_in_dir(&p, depth - 1, out);
        } else if p.is_file() {
            let is_media = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .is_some_and(|ext| {
                    matches!(
                        ext.as_str(),
                        "mp3"
                            | "wav"
                            | "flac"
                            | "aac"
                            | "m4a"
                            | "ogg"
                            | "opus"
                            | "mp4"
                            | "mkv"
                            | "webm"
                            | "avi"
                            | "mov"
                            | "m4v"
                    )
                });
            if is_media {
                out.push(p);
            }
        }
    }
}

#[tauri::command]
fn sync_playlist_directory(
    state: State<'_, ManagedApp>,
    dir_path: String,
) -> Result<Vec<PlaylistItemViewDto>, AppError> {
    let root = Path::new(dir_path.trim());
    if !root.is_dir() {
        return Err(AppError {
            code: "INVALID_DIR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(format!("目录不存在: {dir_path}")),
        });
    }
    let mut found = Vec::new();
    collect_media_in_dir(root, 4, &mut found);

    let svc = lock_app(&state)?;
    let existing: std::collections::HashSet<String> = list_playlist_items(svc.storage())?
        .into_iter()
        .map(|it| it.path.to_ascii_lowercase())
        .collect();
    for path in found {
        let s = path.to_string_lossy().into_owned();
        if !existing.contains(&s.to_ascii_lowercase()) {
            let _ = add_playlist_item(svc.storage(), PlaylistKind::Media, &s, None)?;
        }
    }
    let items = list_playlist_items(svc.storage())?;
    Ok(items
        .into_iter()
        .map(|it| PlaylistItemViewDto {
            id: it.id,
            kind: format!("{:?}", it.kind),
            path: it.path,
        })
        .collect())
}

#[tauri::command]
fn add_vocab_entry(
    state: State<'_, ManagedApp>,
    word: String,
    lemma: String,
    level: u8,
    context: String,
) -> Result<Vec<VocabViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let _ = upsert_vocab(svc.storage(), &word, &lemma, level, &context)?;
    let list = m5_list_vocab(svc.storage(), None)?;
    Ok(list
        .into_iter()
        .map(|v| VocabViewDto {
            id: v.id,
            word: v.word,
            lemma: v.lemma,
            level: v.level,
            context_json: v.context_json,
        })
        .collect())
}

#[tauri::command]
fn get_vocab_entries(state: State<'_, ManagedApp>) -> Result<Vec<VocabViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let list = m5_list_vocab(svc.storage(), None)?;
    Ok(list
        .into_iter()
        .map(|v| VocabViewDto {
            id: v.id,
            word: v.word,
            lemma: v.lemma,
            level: v.level,
            context_json: v.context_json,
        })
        .collect())
}

#[tauri::command]
fn star_hard_sentence(
    state: State<'_, ManagedApp>,
    segment_id: String,
    text: String,
    source: String,
) -> Result<Vec<HardSentenceViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let ws_id = svc
        .active_workspace_id()
        .ok_or(AppServiceError::NoActiveSession)?;
    let _ = add_hard_sentence(
        svc.storage(),
        ws_id,
        &segment_id,
        &text,
        match source.as_str() {
            "dictation" => HardSentenceSource::Dictation,
            "speaking" => HardSentenceSource::Speaking,
            _ => HardSentenceSource::Manual,
        },
    )?;
    review_list(&svc)
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
struct FocusViewDto {
    id: String,
    path: String,
    source: String,
    snapshot_text: String,
    words: Vec<String>,
    extra: bool,
}

#[tauri::command]
async fn focus_review(state: State<'_, ManagedApp>) -> Result<Vec<FocusViewDto>, AppError> {
    let svc = lock_app(&state)?;
    Ok(el_app::focus::list(svc.storage())?
        .into_iter()
        .map(|row| FocusViewDto {
            id: row.item.id,
            path: row.item.path,
            source: row.item.source,
            snapshot_text: row.item.snapshot_text,
            words: row.words,
            extra: row.extra,
        })
        .collect())
}

#[tauri::command]
fn get_hard_sentences(state: State<'_, ManagedApp>) -> Result<Vec<HardSentenceViewDto>, AppError> {
    let svc = lock_app(&state)?;
    review_list(&svc)
}

fn review_list(svc: &AppService) -> Result<Vec<HardSentenceViewDto>, AppError> {
    let list = review_items(svc.storage(), None)?;
    Ok(list
        .into_iter()
        .map(|h| HardSentenceViewDto {
            id: h.id,
            segment_id: h.segment_id,
            snapshot_text: h.snapshot_text,
            path: h.path,
            source: h.source,
            day: h.day,
            changed: h.changed,
        })
        .collect())
}

#[tauri::command]
fn list_input_devices() -> Vec<String> {
    AppService::list_input_devices()
}

#[tauri::command]
fn start_recording(
    state: State<'_, ManagedApp>,
    device_name: Option<String>,
) -> Result<(), AppError> {
    let mut svc = lock_app(&state)?;
    Ok(svc.start_recording_with_device(device_name)?)
}

#[tauri::command]
fn cancel_recording(state: State<'_, ManagedApp>) -> Result<(), AppError> {
    let mut svc = lock_app(&state)?;
    svc.cancel_recording();
    Ok(())
}

#[tauri::command]
fn poll_recording_level(state: State<'_, ManagedApp>) -> Result<f32, AppError> {
    let svc = lock_app(&state)?;
    Ok(svc.recording_level())
}

#[allow(clippy::cast_possible_truncation)]
fn ms_from_f64(v: f64) -> Ms {
    Ms(v.round() as i64)
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
fn stop_recording_and_score(
    state: State<'_, ManagedApp>,
    segment_id: String,
    start_ms: Option<f64>,
    end_ms: Option<f64>,
) -> Result<SpeakingScoreViewDto, AppError> {
    let mut svc = lock_app(&state)?;
    let s = svc.stop_recording_and_score_range(
        &segment_id,
        start_ms.map(ms_from_f64),
        end_ms.map(ms_from_f64),
    )?;
    Ok(SpeakingScoreViewDto {
        recording_id: s.recording_id,
        recording_path: s.recording_path,
        overall: s.overall,
        intonation: s.intonation,
        fluency: s.fluency,
        volume: s.volume,
        completeness: s.completeness,
        ref_f0: s.ref_f0,
        user_f0: s.user_f0,
        ref_wave: s.ref_wave,
        user_wave: s.user_wave,
        word_scores: s
            .word_scores
            .into_iter()
            .map(|w| WordScoreViewDto {
                word: w.word,
                start_ms: w.start_ms as f64,
                end_ms: w.end_ms as f64,
                score: w.score,
                intonation: w.intonation,
                energy: w.energy,
                phonemes: w
                    .phonemes
                    .into_iter()
                    .map(|p| PhonemeScoreViewDto {
                        phoneme: p.phoneme,
                        score: p.score,
                    })
                    .collect(),
            })
            .collect(),
    })
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
fn list_segment_recordings(
    state: State<'_, ManagedApp>,
    segment_id: String,
) -> Result<Vec<RecordingHistoryViewDto>, AppError> {
    let svc = lock_app(&state)?;
    let Some(ws_id) = svc.active_workspace_id() else {
        return Ok(Vec::new());
    };
    let rows = el_app::speaking::list_segment_recordings(svc.storage(), ws_id, &segment_id)?;
    Ok(rows
        .into_iter()
        .map(|r| RecordingHistoryViewDto {
            recording_id: r.recording_id,
            duration_ms: r.duration_ms as f64,
            created_at: r.created_at as f64,
            overall: r.overall,
            intonation: r.intonation,
            fluency: r.fluency,
        })
        .collect())
}

#[tauri::command]
fn delete_recording(state: State<'_, ManagedApp>, recording_id: String) -> Result<(), AppError> {
    let svc = lock_app(&state)?;
    el_app::speaking::delete_recording_entry(svc.storage(), &recording_id)?;
    Ok(())
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn find_ctc_gop_script() -> Option<std::path::PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        for base in [
            cwd.clone(),
            cwd.parent().map(Path::to_path_buf).unwrap_or_default(),
            cwd.parent()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        ] {
            let cand = base.join("tools").join("ctc_gop_score.py");
            if cand.exists() {
                return Some(cand);
            }
        }
    }
    let fallback = std::path::PathBuf::from(r"P:\aboboo-next\tools\ctc_gop_score.py");
    fallback.exists().then_some(fallback)
}

#[tauri::command]
async fn score_recording_ctc_gop(
    recording_id: String,
    reference_text: String,
) -> Result<CtcGopScoreDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = el_storage::default_data_dir().map_err(|e| AppError {
            code: "DATA_DIR_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(e.to_string()),
        })?;
        let wav_path = data_dir
            .join("recordings")
            .join(format!("{recording_id}.wav"));
        if !wav_path.exists() {
            return Err(AppError {
                code: "RECORDING_NOT_FOUND".to_string(),
                message_key: "errors.generic".to_string(),
                detail: Some("未找到录音 WAV 文件".to_string()),
            });
        }
        let cfg = el_asr::detect_local_asr_config().map_err(|e| AppError {
            code: "ASR_ENV_MISSING".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(format!("未检测到本地 Python/Torch 环境: {e}")),
        })?;
        let script = find_ctc_gop_script().ok_or_else(|| AppError {
            code: "SCRIPT_MISSING".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some("未找到 tools/ctc_gop_score.py".to_string()),
        })?;

        let output = std::process::Command::new(&cfg.python_exe)
            .arg(&script)
            .arg("--audio")
            .arg(&wav_path)
            .arg("--text")
            .arg(&reference_text)
            .output()
            .map_err(|e| AppError {
                code: "GOP_EXEC_ERROR".to_string(),
                message_key: "errors.generic".to_string(),
                detail: Some(e.to_string()),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(AppError {
                code: "GOP_FAILED".to_string(),
                message_key: "errors.generic".to_string(),
                detail: Some(stderr.chars().take(260).collect()),
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str::<CtcGopScoreDto>(stdout.trim()).map_err(|e| AppError {
            code: "GOP_PARSE_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(format!("CTC-GOP 输出解析失败: {e}")),
        })
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?
}

#[tauri::command]
async fn azure_pronunciation_assess(
    recording_id: String,
    reference_text: String,
    speech_key: String,
    region: String,
) -> Result<AzurePronunciationDto, AppError> {
    let key = speech_key.trim();
    let reg = region.trim();
    if key.is_empty() || reg.is_empty() {
        return Err(AppError {
            code: "AZURE_CONFIG_MISSING".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some("请先在「设置与关于」中配置 Azure Speech Key 与 Region（如 eastus）。".to_string()),
        });
    }
    let data_dir = el_storage::default_data_dir().map_err(|e| AppError {
        code: "DATA_DIR_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;
    let wav_bytes = std::fs::read(
        data_dir
            .join("recordings")
            .join(format!("{recording_id}.wav")),
    )
    .map_err(|e| AppError {
        code: "WAV_READ_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;

    let pron_cfg = serde_json::json!({
        "ReferenceText": reference_text,
        "GradingSystem": "HundredMark",
        "Granularity": "Phoneme",
        "Dimension": "Comprehensive",
        "EnableProsodyAssessment": true
    });
    let pron_header = base64_encode(pron_cfg.to_string().as_bytes());
    let url = format!(
        "https://{reg}.stt.speech.microsoft.com/speech/recognition/conversation/cognitiveservices/v1?language=en-US&format=detailed"
    );

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| AppError {
            code: "AZURE_HTTP_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(e.to_string()),
        })?;

    let resp = client
        .post(&url)
        .header("Ocp-Apim-Subscription-Key", key)
        .header("Content-Type", "audio/wav; codecs=audio/pcm; samplerate=16000")
        .header("Accept", "application/json")
        .header("Pronunciation-Assessment", pron_header)
        .body(wav_bytes)
        .send()
        .await
        .map_err(|e| AppError {
            code: "AZURE_NETWORK_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(format!("Azure 请求失败: {e}")),
        })?;

    let status = resp.status();
    let body = resp.text().await.map_err(|e| AppError {
        code: "AZURE_READ_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;
    if !status.is_success() {
        return Err(AppError {
            code: "AZURE_API_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(format!(
                "Azure 返回 HTTP {status}: {}",
                body.chars().take(200).collect::<String>()
            )),
        });
    }

    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| AppError {
        code: "AZURE_PARSE_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;
    let best = json.pointer("/NBest/0");
    let pa = best.and_then(|b| b.get("PronunciationAssessment"));
    #[allow(clippy::cast_possible_truncation)]
    let get_f32 = |field: &str| -> f32 {
        pa.and_then(|p| p.get(field))
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0) as f32
    };
    let recognized_text = best
        .and_then(|b| b.get("Display"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();

    Ok(AzurePronunciationDto {
        pron_score: get_f32("PronScore"),
        accuracy_score: get_f32("AccuracyScore"),
        fluency_score: get_f32("FluencyScore"),
        completeness_score: get_f32("CompletenessScore"),
        prosody_score: get_f32("ProsodyScore"),
        recognized_text,
    })
}

#[tauri::command]
fn export_workspace_dubbing(
    state: State<'_, ManagedApp>,
    out_wav: String,
    gap_ms: u32,
) -> Result<u32, AppError> {
    let svc = lock_app(&state)?;
    let ws_id = svc
        .active_workspace_id()
        .ok_or(AppServiceError::NoActiveSession)?;
    let seg_ids: Vec<String> = svc
        .active_segment_references()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let count = el_app::speaking::export_workspace_dubbing(
        svc.storage(),
        ws_id,
        &seg_ids,
        Path::new(&out_wav),
        gap_ms,
    )?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

#[tauri::command]
fn lookup_word(query: String, mode: String) -> Result<Vec<DictEntryDto>, AppError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(data_dir) = el_storage::default_data_dir() else {
        return Ok(Vec::new());
    };
    let dict_path = data_dir.join("dict.db");
    if !dict_path.exists() {
        return Ok(Vec::new());
    }
    let db = el_dict::DictDb::open(&dict_path).map_err(|e| AppError {
        code: "DICT_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;
    let entries = match mode.as_str() {
        "prefix" => db.search_prefix(trimmed, 20),
        "contains" => db.search_contains(trimmed, 20),
        "phonetic" => db.search_phonetic(trimmed, 20),
        _ => db.lookup(trimmed).map(|opt| opt.into_iter().collect()),
    }
    .map_err(|e| AppError {
        code: "DICT_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;
    Ok(entries
        .into_iter()
        .map(|e| DictEntryDto {
            word: e.word,
            phonetic_ipa: e.phonetic_ipa,
            definition_en: e.definition_en,
            translation_zh: e.translation_zh,
            pos: e.pos,
            frq_rank: e.frq_rank,
            oxford: e.oxford,
        })
        .collect())
}

#[tauri::command]
fn scramble_sentence(sentence: String, lang: String, seed: u32) -> Vec<String> {
    dict_scramble_tokens(&sentence, &lang, u64::from(seed))
}

#[tauri::command]
fn check_sentence_order(reference: String, arranged: Vec<String>, lang: String) -> bool {
    dict_check_sentence_order(&reference, &arranged, &lang)
}

#[tauri::command]
async fn pick_save_ecw() -> Result<Option<String>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("EchoLoop Courseware", &["ecw"])
            .set_file_name("lesson.ecw")
            .save_file()
    })
    .await
    .map_err(|e| AppError {
        code: "DIALOG_ERROR".to_string(),
        message_key: "errors.dialog".to_string(),
        detail: Some(e.to_string()),
    })?;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn pick_open_ecw() -> Result<Option<String>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("EchoLoop Courseware", &["ecw"])
            .pick_file()
    })
    .await
    .map_err(|e| AppError {
        code: "DIALOG_ERROR".to_string(),
        message_key: "errors.dialog".to_string(),
        detail: Some(e.to_string()),
    })?;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn export_courseware(
    state: State<'_, ManagedApp>,
    out_ecw: String,
    title: String,
) -> Result<u32, AppError> {
    let app = Arc::clone(&state.0);
    let ecw_path = std::path::PathBuf::from(out_ecw);
    let count = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.lock().map_err(|_| AppError {
            code: "STATE_POISONED".to_string(),
            message_key: "errors.statePoisoned".to_string(),
            detail: None,
        })?;
        svc.export_courseware_ecw(&ecw_path, &title)
            .map_err(AppError::from)
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })??;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

#[tauri::command]
async fn open_courseware(
    state: State<'_, ManagedApp>,
    ecw_path: String,
) -> Result<WorkspaceViewDto, AppError> {
    let app = Arc::clone(&state.0);
    let path = std::path::PathBuf::from(ecw_path);
    let ws = tauri::async_runtime::spawn_blocking(move || {
        let mut svc = app.lock().map_err(|_| AppError {
            code: "STATE_POISONED".to_string(),
            message_key: "errors.statePoisoned".to_string(),
            detail: None,
        })?;
        svc.import_courseware_ecw(&path, false)
            .map_err(AppError::from)
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })??;
    Ok(workspace_to_dto(ws))
}

#[tauri::command]
async fn pick_save_wav() -> Result<Option<String>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("WAV Audio", &["wav"])
            .set_file_name("echoloop_export.wav")
            .save_file()
    })
    .await
    .map_err(|e| AppError {
        code: "DIALOG_ERROR".to_string(),
        message_key: "errors.dialog".to_string(),
        detail: Some(e.to_string()),
    })?;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn pick_audio_files() -> Result<Vec<String>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter(
                "Audio",
                &["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus"],
            )
            .pick_files()
    })
    .await
    .map_err(|e| AppError {
        code: "DIALOG_ERROR".to_string(),
        message_key: "errors.dialog".to_string(),
        detail: Some(e.to_string()),
    })?;
    Ok(picked
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

#[tauri::command]
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
async fn export_repeat_audio(
    state: State<'_, ManagedApp>,
    out_wav: String,
    with_lrc: bool,
    repeat_count: u8,
    pause_ms: f64,
) -> Result<ExportSummaryDto, AppError> {
    let app = Arc::clone(&state.0);
    let wav_path = std::path::PathBuf::from(&out_wav);
    let summary = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.lock().map_err(|_| AppError {
            code: "STATE_POISONED".to_string(),
            message_key: "errors.statePoisoned".to_string(),
            detail: None,
        })?;
        svc.export_active_segments_wav(&wav_path, with_lrc, repeat_count, pause_ms.round() as i64)
            .map_err(AppError::from)
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })??;
    let out_lrc = with_lrc.then(|| {
        std::path::Path::new(&out_wav)
            .with_extension("lrc")
            .to_string_lossy()
            .into_owned()
    });
    Ok(ExportSummaryDto {
        segment_count: u32::try_from(summary.segment_count).unwrap_or(u32::MAX),
        total_duration_ms: summary.total_duration_ms as f64,
        out_wav,
        out_lrc,
    })
}

#[tauri::command]
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
async fn merge_audio_files(
    state: State<'_, ManagedApp>,
    paths: Vec<String>,
    out_wav: String,
    gap_ms: f64,
) -> Result<ExportSummaryDto, AppError> {
    let app = Arc::clone(&state.0);
    let path_bufs: Vec<std::path::PathBuf> =
        paths.into_iter().map(std::path::PathBuf::from).collect();
    let wav_path = std::path::PathBuf::from(&out_wav);
    let summary = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.lock().map_err(|_| AppError {
            code: "STATE_POISONED".to_string(),
            message_key: "errors.statePoisoned".to_string(),
            detail: None,
        })?;
        svc.merge_audio_files(&path_bufs, &wav_path, gap_ms.round() as i64)
            .map_err(AppError::from)
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })??;
    Ok(ExportSummaryDto {
        segment_count: u32::try_from(summary.segment_count).unwrap_or(u32::MAX),
        total_duration_ms: summary.total_duration_ms as f64,
        out_wav,
        out_lrc: None,
    })
}

#[derive(Clone, Serialize)]
struct AsrProgressEvent {
    done: u32,
    total: u32,
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
fn align_transcript(
    state: State<'_, ManagedApp>,
    transcript: String,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let dtos = svc.align_transcript_active_workspace(&transcript)?;
    Ok(dtos
        .into_iter()
        .map(|s| SegmentViewDto {
            id: s.id,
            start_ms: s.start_ms as f64,
            end_ms: s.end_ms as f64,
            text: s.text,
            translation: s.translation,
            selected: s.selected,
        })
        .collect())
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
async fn transcribe_media(
    app_handle: tauri::AppHandle,
    state: State<'_, ManagedApp>,
    lang: Option<String>,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let job = {
        let svc = lock_app(&state)?;
        svc.prepare_transcription()?
    };

    let segs = tauri::async_runtime::spawn_blocking(move || {
        el_app::AppService::run_transcription_job_with_progress(
            &job,
            lang.as_deref(),
            |done, total| {
                let _ = app_handle.emit("asr-progress", AsrProgressEvent { done, total });
            },
        )
        .map(|list| (job.workspace_id, job.duration_ms, list))
        .map_err(AppError::from)
    })
    .await
    .map_err(|e| AppError {
        code: "JOIN_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })??;

    let dtos = {
        let mut svc = lock_app(&state)?;
        svc.apply_transcription(&segs.0, segs.1, segs.2)?
    };
    Ok(dtos
        .into_iter()
        .map(|s| SegmentViewDto {
            id: s.id,
            start_ms: s.start_ms as f64,
            end_ms: s.end_ms as f64,
            text: s.text,
            translation: s.translation,
            selected: s.selected,
        })
        .collect())
}

#[tauri::command]
fn get_reference_waveform(
    state: State<'_, ManagedApp>,
    segment_id: String,
    start_ms: Option<f64>,
    end_ms: Option<f64>,
) -> Result<Vec<f32>, AppError> {
    let svc = lock_app(&state)?;
    Ok(svc.reference_waveform(
        &segment_id,
        start_ms.map(ms_from_f64),
        end_ms.map(ms_from_f64),
    )?)
}

#[tauri::command]
#[allow(clippy::cast_precision_loss)]
fn get_segment_words(
    state: State<'_, ManagedApp>,
    segment_id: String,
) -> Result<Vec<WordTimingViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let words = svc.segment_words(&segment_id)?;
    Ok(words
        .into_iter()
        .map(|(word, start, end)| WordTimingViewDto {
            word,
            start_ms: start.0 as f64,
            end_ms: end.0 as f64,
        })
        .collect())
}

#[tauri::command]
fn play_region(
    state: State<'_, ManagedApp>,
    from_ms: f64,
    to_ms: f64,
) -> Result<PlaybackViewDto, AppError> {
    let mut svc = lock_app(&state)?;
    let snap = svc.play_region(ms_from_f64(from_ms), ms_from_f64(to_ms))?;
    Ok(playback_to_dto(snap))
}

#[tauri::command]
fn clear_region(state: State<'_, ManagedApp>) -> Result<PlaybackViewDto, AppError> {
    let mut svc = lock_app(&state)?;
    let snap = svc.clear_region()?;
    Ok(playback_to_dto(snap))
}

#[tauri::command]
fn set_segment_selected(
    state: State<'_, ManagedApp>,
    segment_id: String,
    selected: bool,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.set_segment_selected(&segment_id, selected)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn set_all_segments_selected(
    state: State<'_, ManagedApp>,
    selected: bool,
) -> Result<Vec<SegmentViewDto>, AppError> {
    let mut svc = lock_app(&state)?;
    let segs = svc.set_all_segments_selected(selected)?;
    Ok(segs.into_iter().map(seg_dto_to_view).collect())
}

#[tauri::command]
fn study_tick(state: State<'_, ManagedApp>, activity: Option<String>) -> Result<(), AppError> {
    // A decode worker can own the session; never block the UI heartbeat on it.
    if let Ok(mut svc) = state.0.try_lock() {
        svc.study_tick(activity.as_deref())?;
    }
    Ok(())
}

#[tauri::command]
fn get_study_stats(
    state: State<'_, ManagedApp>,
    minutes: Option<u32>,
    check: bool,
) -> Result<StudyStatsViewDto, AppError> {
    let svc = lock_app(&state)?;
    let data = svc.study_dashboard(minutes, check)?;
    let duration = |ms: i64| u32::try_from(ms).unwrap_or(u32::MAX);
    Ok(StudyStatsViewDto {
        total_active_ms: data.stats.total_active_ms.to_string(),
        today_ms: duration(data.today_ms),
        week_ms: duration(data.week_ms),
        goal_ms: data.goal_ms,
        checkin_days: u32::try_from(data.stats.checkin_days).unwrap_or(u32::MAX),
        checked_in_today: data.stats.checked_in_today,
        streak: data.streak,
        days: data
            .days
            .into_iter()
            .map(|(date, done, ms)| (date, done, duration(ms)))
            .collect(),
        activities: data
            .activities
            .into_iter()
            .map(|(k, ms)| (k, duration(ms)))
            .collect(),
        recent: data
            .recent
            .into_iter()
            .map(|item| RecentLessonDto {
                path: item.path,
                quick_hash: item.quick_hash,
                position_ms: duration(item.position_ms),
                duration_ms: duration(item.duration_ms),
            })
            .collect(),
    })
}

fn mode_to_str(mode: RepeatMode) -> String {
    mode.as_str().to_string()
}

fn phase_to_str(phase: Phase) -> String {
    match phase {
        Phase::Idle => "idle",
        Phase::Playing => "playing",
        Phase::PausedPlaying => "pausedPlaying",
        Phase::WaitingPause => "waitingPause",
        Phase::PausedAfterWait => "pausedAfterWait",
    }
    .to_string()
}

#[allow(clippy::cast_precision_loss)]
fn seg_dto_to_view(s: SegmentDto) -> SegmentViewDto {
    SegmentViewDto {
        id: s.id,
        start_ms: s.start_ms as f64,
        end_ms: s.end_ms as f64,
        text: s.text,
        translation: s.translation,
        selected: s.selected,
    }
}

#[allow(clippy::cast_precision_loss)]
fn workspace_to_dto(ws: WorkspaceSnapshot) -> WorkspaceViewDto {
    WorkspaceViewDto {
        output_error: ws.output_error,
        quick_hash: ws.quick_hash,
        title: ws.title,
        sample_rate: ws.sample_rate,
        duration_ms: ws.duration_ms as f64,
        segments: ws.segments.into_iter().map(seg_dto_to_view).collect(),
        repeat_mode: mode_to_str(ws.repeat_mode),
        current_segment_id: ws.current_segment_id,
        rate: ws.rate,
        volume: ws.volume,
    }
}

#[allow(clippy::cast_precision_loss)]
fn playback_to_dto(snap: PlaybackSnapshot) -> PlaybackViewDto {
    PlaybackViewDto {
        effective_rate: snap.effective_rate,
        pos_ms: snap.pos_ms as f64,
        is_playing: snap.is_playing,
        phase: phase_to_str(snap.phase),
        repeat_mode: mode_to_str(snap.repeat_mode),
        current_segment_id: snap.current_segment_id,
        region: snap.region.map(|r| RegionDto {
            from_ms: r.from.0 as f64,
            to_ms: r.to.0 as f64,
        }),
        plan_id: snap.plan_id,
        pass_count: u32::try_from(snap.pass_count).unwrap_or(u32::MAX),
        loop_count: snap.loop_count,
        text_view: snap.text_view.into(),
        wait_ms: snap.wait_ms,
        pass_index: u32::try_from(snap.pass_index).unwrap_or(u32::MAX),
        loop_index: snap.loop_index,
        rate: snap.rate,
        volume: snap.volume,
    }
}

#[tauri::command]
async fn ai_chat_completion(
    base_url: String,
    api_key: String,
    model: String,
    system_prompt: String,
    user_prompt: String,
) -> Result<String, AppError> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() || model.trim().is_empty() {
        return Err(AppError {
            code: "AI_CONFIG_MISSING".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some("请先在「设置与关于」中填写 AI Base URL 与模型名称。".to_string()),
        });
    }
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| AppError {
            code: "AI_HTTP_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(e.to_string()),
        })?;

    let payload = serde_json::json!({
        "model": model.trim(),
        "temperature": 0.4,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
    });

    let mut req = client.post(&endpoint).json(&payload);
    let key = api_key.trim();
    if !key.is_empty() {
        req = req.bearer_auth(key);
    }

    let resp = req.send().await.map_err(|e| AppError {
        code: "AI_NETWORK_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(format!("AI 请求失败: {e}")),
    })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| AppError {
        code: "AI_READ_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(e.to_string()),
    })?;
    if !status.is_success() {
        let preview: String = text.chars().take(240).collect();
        return Err(AppError {
            code: "AI_API_ERROR".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some(format!("AI 接口返回 HTTP {status}: {preview}")),
        });
    }

    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| AppError {
        code: "AI_PARSE_ERROR".to_string(),
        message_key: "errors.generic".to_string(),
        detail: Some(format!("AI 响应解析失败: {e}")),
    })?;
    let content = json
        .pointer("/choices/0/message/content")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if content.is_empty() {
        return Err(AppError {
            code: "AI_EMPTY_RESPONSE".to_string(),
            message_key: "errors.generic".to_string(),
            detail: Some("AI 返回内容为空".to_string()),
        });
    }
    Ok(content)
}

#[tauri::command]
async fn pick_media_file() -> Result<Option<String>, AppError> {
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter(
                "Media",
                &[
                    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "mp4", "mkv", "webm", "avi",
                    "mov",
                ],
            )
            .pick_file()
    })
    .await
    .map_err(|e| AppError {
        code: "DIALOG_ERROR".to_string(),
        message_key: "errors.dialog".to_string(),
        detail: Some(e.to_string()),
    })?;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

fn build_specta() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        app_health,
        ai_chat_completion,
        pick_media_file,
        open_media,
        dispatch_repeat_action,
        click_waveform,
        set_playback_rate,
        set_playback_volume,
        set_repeat_mode,
        list_repeat_plans,
        save_repeat_plan,
        delete_repeat_plan,
        set_repeat_plan,
        set_repeat_loops,
        poll_playback,
        search_subtitles,
        edit_subtitle,
        split_segment_at,
        merge_next_segment,
        merge_prev_segment,
        delete_segment,
        boundary_audition,
        preview_boundary,
        move_segment_boundary,
        shift_all_segments,
        undo_segment_edit,
        redo_segment_edit,
        review_segments,
        pause_centers,
        preview_auto_segment,
        apply_auto_segment,
        check_dictation_sentence,
        start_dictation_session,
        save_dictation_item,
        finish_dictation_session,
        list_dictation_history,
        toggle_bookmark,
        get_bookmarks,
        add_playlist_entry,
        get_playlist_entries,
        pick_folder,
        sync_playlist_directory,
        add_vocab_entry,
        get_vocab_entries,
        star_hard_sentence,
        get_hard_sentences,
        focus_review,
        study_tick,
        get_study_stats,
        list_input_devices,
        start_recording,
        cancel_recording,
        poll_recording_level,
        stop_recording_and_score,
        list_segment_recordings,
        delete_recording,
        score_recording_ctc_gop,
        azure_pronunciation_assess,
        export_workspace_dubbing,
        transcribe_media,
        align_transcript,
        lookup_word,
        scramble_sentence,
        check_sentence_order,
        pick_save_wav,
        pick_audio_files,
        pick_save_ecw,
        pick_open_ecw,
        export_courseware,
        open_courseware,
        export_repeat_audio,
        merge_audio_files,
        get_reference_waveform,
        get_segment_words,
        play_region,
        clear_region,
        set_segment_selected,
        set_all_segments_selected
    ])
}

/// Starts the `EchoLoop` Tauri desktop application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_dir =
        el_storage::default_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("EchoLoop"));
    let service = match AppService::new(data_dir) {
        Ok(svc) => svc,
        Err(err) => {
            eprintln!("failed to initialize AppService: {err}");
            return;
        }
    };

    let builder = build_specta();
    let shared_app = Arc::new(Mutex::new(service));
    let protocol_app = Arc::clone(&shared_app);
    if let Err(err) = tauri::Builder::default()
        .manage(ManagedApp(shared_app))
        .register_uri_scheme_protocol("el", move |_ctx, request| {
            serve_el_protocol(&protocol_app, &request)
        })
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app)?;
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_icon(tauri::include_image!("icons/icon.png"));
            }
            Ok(())
        })
        .run(tauri::generate_context!())
    {
        eprintln!("error while running echoloop desktop: {err}");
    }
}

fn serve_el_protocol(
    app: &Arc<Mutex<AppService>>,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    let segments: Vec<&str> = uri
        .path()
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    let is_media_req =
        uri.host() == Some("media") || (segments.len() >= 2 && segments[0] == "media");
    if is_media_req {
        return serve_active_media(app, request);
    }

    let rec_id = if uri.host() == Some("recording") && segments.len() == 1 {
        Some(segments[0])
    } else if segments.len() == 2 && segments[0] == "recording" {
        Some(segments[1])
    } else {
        None
    };
    if let Some(raw_name) = rec_id {
        let id = raw_name.trim_end_matches(".wav");
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return http_error(400, b"invalid recording id");
        }
        let Ok(data_dir) = el_storage::default_data_dir() else {
            return http_error(500, b"failed to resolve data directory");
        };
        let wav_path = data_dir.join("recordings").join(format!("{id}.wav"));
        let Ok(wav_bytes) = std::fs::read(&wav_path) else {
            return http_error(404, b"recording not found");
        };
        return tauri::http::Response::builder()
            .status(200)
            .header("content-type", "audio/wav")
            .header("access-control-allow-origin", "*")
            .body(wav_bytes)
            .unwrap_or_else(|_| http_error(500, b"response build failed"));
    }

    let parsed = if uri.host() == Some("peaks") && segments.len() == 2 {
        Some((segments[0], segments[1]))
    } else if segments.len() == 3 && segments[0] == "peaks" {
        Some((segments[1], segments[2]))
    } else {
        None
    };

    let Some((hash, level_str)) = parsed else {
        return http_error(400, b"invalid el://peaks URI");
    };

    if hash.is_empty()
        || !hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return http_error(400, b"invalid media hash");
    }

    let Ok(level) = level_str.parse::<usize>() else {
        return http_error(400, b"invalid peak level");
    };

    let Ok(data_dir) = el_storage::default_data_dir() else {
        return http_error(500, b"failed to resolve data directory");
    };
    let peaks_path = data_dir
        .join("cache")
        .join("peaks")
        .join(format!("{hash}.peaks"));
    let Ok(file_bytes) = std::fs::read(&peaks_path) else {
        return http_error(404, b"peaks file not found");
    };

    let Some(level_bytes) = el_dsp::extract_level_bytes(&file_bytes, level) else {
        return http_error(404, b"peak level not found");
    };

    tauri::http::Response::builder()
        .status(200)
        .header("content-type", "application/octet-stream")
        .header("access-control-allow-origin", "*")
        .body(level_bytes.to_vec())
        .unwrap_or_else(|_| http_error(500, b"response build failed"))
}

fn serve_active_media(
    app: &Arc<Mutex<AppService>>,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};

    let media_path = {
        let Ok(svc) = app.lock() else {
            return http_error(500, b"state lock poisoned");
        };
        svc.active_media_path()
    };
    let Some(path) = media_path else {
        return http_error(404, b"no active media");
    };
    let Ok(mut file) = std::fs::File::open(&path) else {
        return http_error(404, b"media file not found");
    };
    let Ok(meta) = file.metadata() else {
        return http_error(500, b"failed to read metadata");
    };
    let total_len = meta.len();
    if total_len == 0 {
        return http_error(416, b"empty media file");
    }

    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("ogg" | "opus") => "audio/ogg",
        _ => "application/octet-stream",
    };

    let max_chunk: u64 = 2 * 1024 * 1024;
    let range_hdr = request.headers().get("range").and_then(|v| v.to_str().ok());

    if let Some(raw_range) = range_hdr.and_then(|r| r.strip_prefix("bytes=")) {
        let first_spec = raw_range.split(',').next().unwrap_or("").trim();
        let (start_s, end_s) = first_spec.split_once('-').unwrap_or(("", ""));
        let start = start_s.parse::<u64>().unwrap_or(0);
        if start >= total_len {
            return http_error(416, b"range not satisfiable");
        }
        let requested_end = end_s.parse::<u64>().ok().map_or_else(
            || (start + max_chunk - 1).min(total_len - 1),
            |e| e.min(total_len - 1),
        );
        let end = requested_end
            .min(start.saturating_add(max_chunk - 1))
            .min(total_len - 1);
        let len = usize::try_from(end - start + 1).unwrap_or(0);
        let mut buf = vec![0_u8; len];
        if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut buf).is_err() {
            return http_error(500, b"failed to read range");
        }
        return tauri::http::Response::builder()
            .status(206)
            .header("content-type", mime)
            .header("accept-ranges", "bytes")
            .header("content-range", format!("bytes {start}-{end}/{total_len}"))
            .header("content-length", len.to_string())
            .header("access-control-allow-origin", "*")
            .body(buf)
            .unwrap_or_else(|_| http_error(500, b"response build failed"));
    }

    let len = usize::try_from(total_len.min(max_chunk)).unwrap_or(0);
    let mut buf = vec![0_u8; len];
    if file.read_exact(&mut buf).is_err() {
        return http_error(500, b"failed to read media");
    }
    let status = if u64::try_from(len).unwrap_or(0) < total_len {
        206
    } else {
        200
    };
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("content-type", mime)
        .header("accept-ranges", "bytes")
        .header("content-length", len.to_string())
        .header("access-control-allow-origin", "*");
    if status == 206 {
        let end = len.saturating_sub(1);
        builder = builder.header("content-range", format!("bytes 0-{end}/{total_len}"));
    }
    builder
        .body(buf)
        .unwrap_or_else(|_| http_error(500, b"response build failed"))
}

fn http_error(status: u16, msg: &[u8]) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("content-type", "text/plain; charset=utf-8")
        .header("access-control-allow-origin", "*")
        .body(msg.to_vec())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use specta_typescript::Typescript;
    use std::path::PathBuf;

    #[test]
    fn export_bindings() {
        let bindings_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src")
            .join("bindings.ts");
        let res = build_specta().export(Typescript::default(), &bindings_path);
        assert!(res.is_ok(), "failed to export bindings.ts: {res:?}");
    }
}
