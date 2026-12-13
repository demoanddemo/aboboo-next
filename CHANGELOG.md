# Changelog

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循语义化版本。

## [Unreleased]

- **M8 (`T-803`) Release Build & Windows Installers**: Enable Tauri bundling (`bundle.active = true`) and produce Release `echoloop-desktop.exe`, MSI (`EchoLoop_0.1.0_x64_en-US.msi`), and NSIS (`EchoLoop_0.1.0_x64-setup.exe`) installers with embedded application icons.

- **M5 (`T-507`) Word Pronunciation Drill & M8 (`T-802`) Quick Onboarding**: Add TTS word pronunciation and listen-and-spell drill in `LibraryPanel` and a 3-step onboarding card in the empty Listen & Segment workspace.

- **M6 (`T-606`) Pimsleur Flow & M7 (`T-702`) `.ecw` Courseware Export/Import**: Add `AppService::export_courseware_ecw` / `import_courseware_ecw`, `export_courseware` / `open_courseware` Tauri IPC, `.ecw` export/open controls in `ToolsPanel`, and hands-free Pimsleur shadowing flow in `SpeakingPanel`.

- **M3 (`T-307`) & M8 (`T-805`) Settings, Keymap Editor & About/Licenses**: Build `SettingsPanel` tab ("设置与关于 / Settings & About") with live shortcut rebinding, `detectConflicts` scope-chain conflict detection, JSON import/export, `localStorage` persistence, and third-party open-source license disclosures.

- **M9 (`T-902`) Forced Text Alignment**: Add `AppService::align_transcript_active_workspace`, `align_transcript_to_vad` (1-to-1 VAD sentence matching & active-speech proportional mapping), `align_transcript` IPC, and "文本强制对齐 / Align Transcript" drawer in Listen & Segment.

- **ASR Progress Bar & M5 Dictionary / Screen Word Lookup (`T-501`, `T-502`)**: Stream real-time chunk progress (`PROGRESS: done/total`) from `tools/asr_transcribe.py` via `el-asr` + Tauri `asr-progress` event into a live progress bar; add `el-dict::search_contains`, `lookup_word` IPC, `WordLookupDrawer` (exact/lemma, prefix, contains + one-click Add to Vocabulary), and clickable screen-word lookup across segment text.

- **M7 Desktop Tools & Export UI (`T-704`, `T-705`, `T-706`)**: Expose `export_repeat_audio`, `merge_audio_files`, `scramble_sentence`, `check_sentence_order`, `pick_save_wav`, and `pick_audio_files` in `src-tauri`, and build the `ToolsPanel` tab ("造句与导出 / Tools & Export") with interactive word-chip sentence building, repeat-plan WAV + `.lrc` export, and multi-audio merger.

- **M9 (`T-901`) Local Whisper GPU ASR Sync**: Implement `tools/asr_transcribe.py` + `el-asr` subprocess bridge (`detect_local_asr_config`, `transcribe_wav`), `AppService::transcribe_active_workspace`, async `transcribe_media` Tauri IPC, and one-click "AI Transcribe & Sync" in Listen & Segment to auto-generate timestamped segments and text directly in SQLite.

- **M4 (`T-405`, `T-406`) Dictation Enhancements**: Add live instant alignment checking, reference reveal toggle, per-sentence draft retention, inline prev/next segment navigation, `Ctrl+Enter` shortcut, and Free Dictation full-passage editor with continuous play & passage alignment in `DictationPanel`.
- **M6 (`T-601`, `T-602`) Speaking & Prosody Shadowing**: Implement `el-engine::recorder::CpalRecorder` lock-free microphone capture + RMS level metering, `el-app::speaking` WAV persistence + `el-scoring::score_prosody` Tier B scoring + SQLite persistence, Tauri IPC (`start_recording`, `poll_recording_level`, `stop_recording_and_score`, `get_reference_waveform`, `get_segment_words`, `play_region`), and desktop `SpeakingPanel` UI with always-visible dual waveform comparison, word-level repeat drill, recording playback, and SVG F0 intonation curve.
- **Desktop UI & IPC (`apps/desktop`)**: Expose 25 `specta`-typed IPC commands and build the multi-tab EchoLoop Studio UI (Listen & Segment with `WaveformCanvas`, Bookmarks 1–5, Split/Merge/Undo/Redo, Smart Segmentation drawer; Sentence Dictation with color/shape diff; Library & Vocab with Playlist, Vocabulary, Hard Sentences, and Study Check-in) with full `zh-CN`/`en` i18n.
- **M5 (`T-504`–`T-506`) & M7 (`T-705`, `T-706`)**: Implement `el-app::m5` vocabulary notebook, hard sentences, and study log/check-in persistence; `el-export::merge_sources_to_wav`; and `el-dictation::sentence_building` (`scramble_tokens` / `check_sentence_order`).
- **T-704**: Implement `el-export` offline segment-by-segment WAV renderer using `OfflineRenderer`, `RepeatPlan` pass/pause timing, and synchronized `.lrc` output.
- **T-603**: Implement `el-dsp::prosody` (`yin_f0`, `extract_prosody`, `dtw_distance`) and `el-scoring` Tier B prosody scorer (`score_prosody`) verified for monotonicity (`self > shifted > silence`).
- **T-701**: Implement `el-courseware` `.ecw` ZIP reader/writer with unknown-field preservation, `formatVersion` compatibility/read-only guard, SHA-256 verification, path-traversal rejection, and 2 GiB / 10,000-entry zip-bomb protection.
- **T-407**: Implement `el-app::dictation` SQLite `dictation_session` / `dictation_item` persistence, progress save/resume, completion history transition, and optional-reference score reports (`AT-DCT-013`–`015`).
- **T-403 / T-404**: Implement `el-dict` SQLite `dict.db` schema, lemmatized lookup & `DCT-017` difficulty filtering (`AT-DCT-005`, `AT-DCT-006`), plus `el-dictation::word_session::WordDictationState` with out-of-order leftmost matching, hint tracking, clip window adjustment, and `DCT-018` scoring (`AT-DCT-003`, `AT-DCT-004`).
- **M3 (`T-301`–`T-303`, `T-305`) & `el-engine` resampling**: Implement `RenderKernel` device sample-rate linear resampling + `TransportCmd::SetRate` (`0.3x–3.0x`), plus `el-app::m3` SQLite persistence for bookmarks `0–9`, builtin/custom repeat plans, and deduplicated playlist items with `#EXTM3U` export.
- **T-401 / T-402**: Implement `el-dictation` tokenizer, NFKC/punctuation-equivalence normalizer, Myers + Patience anchor aligner with Damerau-Levenshtein spelling tolerance, scoring (`AT-DCT-001`, `002`, `008`–`011`, `017`), and proportional `SEG-043` word timing estimation.
- **T-202**: Implement `el-app` smart segmentation preview (`SEG-002`, `AT-SEG-008`), overlap-based text migration (`SEG-005`), and range re-segmentation (`SEG-003`, `AT-SEG-007`).
- **T-207 / T-208**: Implement `el-subtitle::align` IoU translation alignment (`AT-SUB-010`), `el-textkit` CJK ratio detection & bilingual splitting (`AT-SUB-008`, `AT-SUB-009`), and `el-app` subtitle loading/batch bilingual split.
- **T-203 / T-109**: Implement `el-app` SQLite workspace/segment/playback_state/edit_log persistence, `SUB-020` multi-format auto-loading (`.lrc > .srt > .vtt > .ass`), auto-segmentation fallback, and `split`/`merge`/`undo`/`redo` (`AT-SUB-012`, `AT-SEG-009`).
- **T-206**: Implement `el-subtitle` SRT, WebVTT, and ASS/SSA parsers plus LRC/SRT/VTT/TXT serializers (`AT-SUB-005`, `AT-SUB-007`, `AT-SUB-011` proptest roundtrip).
- **T-201**: Implement `el-dsp::segment::auto_segment` deterministic VAD/pause segmentation with 8 presets (`AT-SEG-001`–`005`, `AT-SEG-012` proptest).
- **T-110**: Wire desktop study UI (`App.tsx`) with `WaveformCanvas`, `@echoloop/keymap`, `bindings.ts` IPC, and `zh-CN`/`en` i18n.
- **T-107**: Implement `@echoloop/waveform` (`packages/waveform`) Canvas 2D renderer with `devicePixelRatio` scaling, zoom-aware `el://peaks/<hash>/<level>` fetching, `requestAnimationFrame` playhead interpolation, and semantic click/split/boundary-drag/region-drag events.
- **T-104**: Implement `el-ffi-stretch` real-time pitch-preserving time-stretcher (`0.3x–3.0x`) with zero-crossing frequency verification across `0.5x`, `0.75x`, `1.5x`, `2.0x`.
- **T-103**: Implement `el-engine` lock-free `RenderKernel` (`rtrb` SPSC queues, 5 ms edge fade, `PLY-003` soft limiter), `OfflineRenderer`, and `CpalOutput`.
- **T-102**: Implement `el-dsp` 3-level peak pyramid (`256`/`2048`/`16384`) and Tauri `el://peaks/<hash>/<level>` binary protocol handler.
- **T-101**: Implement `el-engine` `symphonia` + `FFmpeg` sidecar fallback decoder, `compute_quick_hash`, memory-mapped `PcmCacheReader`/`PcmCacheWriter`, and `PcmCacheManager` LRU eviction.
- **T-108**: Implement `@echoloop/keymap` (`packages/keymap`) with physical `KeyboardEvent.code` matching, `Mod` platform mapping, scope stack inheritance, `inInput` filtering, conflict detection, and `study`/`listen` defaults.
- **T-106**: Implement `el-repeat` pure scheduling state machine (`step`, `Marked`/`OneKey`/`TwoKey`/`Continuous` modes, `RepeatPlan` & `Loops`, builtin plans, token race guard, `AT-PLY-001`–`008` + `proptest`).
- **T-105**: Implement `el-subtitle` LRC & Enhanced LRC parser (`SUB-001`, `SUB-010`–`012`, `chardetng` + `encoding_rs` auto-detection, NFC normalization, `AT-SUB-001`–`004`, `AT-SUB-006`).
- **T-008**: Add `tools/check-at-coverage` script to scan `docs/03-specs/SPEC-*.md` for `AT-xxx` IDs and report automated/manual test coverage.
- **T-007**: Implement `el-tools fixtures` deterministic synthetic audio fixture generator (sine, white/pink noise bursts, silence intervals, noisy pauses, stepped volume, linear chirp) with JSON sidecars.
- **T-006**: Implement `el-storage` SQLite persistence (`user.db` 18-table initial migration `0001_initial.sql`, transactional migration runner, `AppSettings` with `#[serde(default)]` fallback, and platform default data dir).
- **T-004**: Add GitHub Actions 3-OS CI workflow (`.github/workflows/ci.yml`) and `deny.toml` license/advisory policy (`CLEAN-ROOM-AND-LICENSES §2`).
- **T-005**: Implement `el-model` domain core (`Ms`/`Frames`/`SampleRate`/`Db`/`Semitones` conversions with round-half-even/floor, `Segment`, `WordTiming`, `TimingSource`, `SegmentList` with invariants and all 8 mutations, plus reversible `EditOp` for undo/redo) with unit and `proptest` coverage.
- **T-003**: Integrate `tauri-specta` (`2.0.0-rc.30`) and `specta` (`2.0.0-rc.29`) in `echoloop-desktop`, expose `app_health` command, and generate `apps/desktop/src/bindings.ts` via `pnpm gen:bindings`.
- **T-002**: Scaffold Tauri 2 + React 19 + Vite 6 + Tailwind v4 + i18next (`zh-CN`/`en`) desktop shell (`apps/desktop`, `packages/waveform`, `packages/keymap`).
- **T-001**: Initialize Cargo workspace (`crates/el-*`, `tools/el-tools`), `rust-toolchain.toml` (`1.100.1`), and workspace lints (`CODING-RUST §1`).

### Added
- 开发规约与功能规格初版（AGENTS.md、docs/）。
