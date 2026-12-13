//! Local ASR transcription bridge for `EchoLoop` (`T-901`).

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;

/// Input time window passed to `asr_transcribe.py --segments`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrWindow {
    /// Window start timestamp in milliseconds.
    pub start_ms: i64,
    /// Window end timestamp in milliseconds.
    pub end_ms: i64,
}

/// Single transcribed segment produced by the local ASR runner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrSegment {
    /// Segment start timestamp in milliseconds.
    pub start_ms: i64,
    /// Segment end timestamp in milliseconds.
    pub end_ms: i64,
    /// Transcribed text.
    pub text: String,
}

#[derive(Debug, Deserialize)]
struct AsrOutput {
    segments: Vec<AsrSegment>,
}

/// Configuration for invoking the local Python Whisper runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsrConfig {
    /// Path to Python executable with `torch` + `transformers` installed.
    pub python_exe: PathBuf,
    /// Path to `tools/asr_transcribe.py`.
    pub script_path: PathBuf,
    /// `HuggingFace` model identifier or local path.
    pub model: String,
}

/// Errors returned by local ASR transcription.
#[derive(Debug, Error)]
pub enum AsrError {
    /// Local Python environment or script could not be located.
    #[error("local ASR environment not found: {0}")]
    NotConfigured(String),
    /// Failed to spawn or wait for the ASR subprocess.
    #[error("ASR process error: {0}")]
    Process(#[from] std::io::Error),
    /// ASR subprocess exited with a non-zero status.
    #[error("ASR exited with error: {0}")]
    Failed(String),
    /// ASR stdout JSON could not be parsed.
    #[error("ASR JSON parse error: {0}")]
    Parse(#[from] serde_json::Error),
}

/// Auto-discovers the local ASR Python executable and `tools/asr_transcribe.py` script.
///
/// # Errors
///
/// Returns [`AsrError::NotConfigured`] if either the Python executable or script cannot be found.
pub fn detect_local_asr_config() -> Result<AsrConfig, AsrError> {
    let python_exe = std::env::var_os("ECHOLOOP_ASR_PYTHON")
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| {
            let candidate = PathBuf::from(r"P:\AtCoderDubbing\tts_engine\.venv\Scripts\python.exe");
            candidate.exists().then_some(candidate)
        })
        .ok_or_else(|| {
            AsrError::NotConfigured(
                "set ECHOLOOP_ASR_PYTHON or install P:\\AtCoderDubbing\\tts_engine\\.venv"
                    .to_string(),
            )
        })?;

    let script_path = find_asr_script().ok_or_else(|| {
        AsrError::NotConfigured("could not locate tools/asr_transcribe.py".to_string())
    })?;

    let model =
        std::env::var("ECHOLOOP_ASR_MODEL").unwrap_or_else(|_| "openai/whisper-small".to_string());

    Ok(AsrConfig {
        python_exe,
        script_path,
        model,
    })
}

fn find_asr_script() -> Option<PathBuf> {
    find_tool_script("ECHOLOOP_ASR_SCRIPT", "asr_transcribe.py")
}

/// Locates `tools/word_align.py` for forced word-level alignment.
#[must_use]
pub fn find_word_align_script() -> Option<PathBuf> {
    find_tool_script("ECHOLOOP_WORD_ALIGN_SCRIPT", "word_align.py")
}

fn find_tool_script(env_var: &str, filename: &str) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(env_var).map(PathBuf::from) {
        if p.exists() {
            return Some(p);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("tools").join(filename));
        if let Some(p1) = cwd.parent() {
            candidates.push(p1.join("tools").join(filename));
            if let Some(p2) = p1.parent() {
                candidates.push(p2.join("tools").join(filename));
            }
        }
    }
    candidates.push(PathBuf::from(r"P:\aboboo-next\tools").join(filename));
    candidates.into_iter().find(|p| p.exists())
}

/// Parses JSON stdout from `asr_transcribe.py` and normalizes timestamps.
///
/// # Errors
///
/// Returns [`AsrError::Parse`] if `stdout` is not valid ASR JSON.
pub fn parse_asr_stdout(stdout: &str) -> Result<Vec<AsrSegment>, AsrError> {
    let trimmed = stdout
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .unwrap_or(stdout);
    let parsed: AsrOutput = serde_json::from_str(trimmed)?;
    Ok(normalize_asr_segments(parsed.segments))
}

fn normalize_asr_segments(raw: Vec<AsrSegment>) -> Vec<AsrSegment> {
    let mut out = Vec::with_capacity(raw.len());
    let mut prev_end = 0_i64;
    for seg in raw {
        let text = seg.text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        let start_ms = seg.start_ms.max(prev_end);
        let end_ms = seg.end_ms.max(start_ms + 50);
        prev_end = end_ms;
        out.push(AsrSegment {
            start_ms,
            end_ms,
            text,
        });
    }
    out
}

/// Runs local Whisper ASR on a 16 kHz mono WAV file and returns timestamped segments.
///
/// # Errors
///
/// Returns [`AsrError`] if the subprocess fails or returns invalid output.
pub fn transcribe_wav(
    wav_path: &Path,
    lang: Option<&str>,
    config: &AsrConfig,
) -> Result<Vec<AsrSegment>, AsrError> {
    transcribe_wav_inner(wav_path, None, lang, config, |_, _| {})
}

/// Runs local Whisper ASR on a 16 kHz mono WAV file and streams `(done, total)` progress updates.
///
/// # Errors
///
/// Returns [`AsrError`] if the subprocess fails or returns invalid output.
pub fn transcribe_wav_with_progress<F: FnMut(u32, u32)>(
    wav_path: &Path,
    lang: Option<&str>,
    config: &AsrConfig,
    on_progress: F,
) -> Result<Vec<AsrSegment>, AsrError> {
    transcribe_wav_inner(wav_path, None, lang, config, on_progress)
}

/// Runs local Whisper ASR batched over explicit `[startMs, endMs]` windows (`T-901`).
///
/// # Errors
///
/// Returns [`AsrError`] if the subprocess fails or returns invalid output.
pub fn transcribe_wav_segments(
    wav_path: &Path,
    segments_json: &Path,
    lang: Option<&str>,
    config: &AsrConfig,
) -> Result<Vec<AsrSegment>, AsrError> {
    transcribe_wav_inner(wav_path, Some(segments_json), lang, config, |_, _| {})
}

fn transcribe_wav_inner<F: FnMut(u32, u32)>(
    wav_path: &Path,
    segments_json: Option<&Path>,
    lang: Option<&str>,
    config: &AsrConfig,
    mut on_progress: F,
) -> Result<Vec<AsrSegment>, AsrError> {
    let mut cmd = Command::new(&config.python_exe);
    cmd.arg(&config.script_path)
        .arg("--audio")
        .arg(wav_path)
        .arg("--model")
        .arg(&config.model)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(segs) = segments_json {
        cmd.arg("--segments").arg(segs);
    }
    if let Some(l) = lang {
        let trimmed = l.trim();
        if !trimmed.is_empty() {
            cmd.arg("--lang").arg(trimmed);
        }
    }

    let mut child = cmd.spawn()?;
    let mut stderr_lines = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(rest) = line.trim().strip_prefix("PROGRESS:") {
                if let Some((d, t)) = rest.split_once('/') {
                    if let (Ok(done), Ok(total)) = (d.parse::<u32>(), t.parse::<u32>()) {
                        on_progress(done, total);
                        continue;
                    }
                }
            }
            stderr_lines.push(line);
        }
    }

    let mut stdout = String::new();
    if let Some(mut out) = child.stdout.take() {
        out.read_to_string(&mut stdout)?;
    }

    let status = child.wait()?;
    if !status.success() {
        return Err(AsrError::Failed(stderr_lines.join("\n").trim().to_string()));
    }
    if segments_json.is_some() {
        let trimmed = stdout
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
            .unwrap_or(&stdout);
        let parsed: AsrOutput = serde_json::from_str(trimmed)?;
        return Ok(parsed.segments);
    }
    parse_asr_stdout(&stdout)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlignedWordJson {
    start_ms: i64,
    end_ms: i64,
}

/// Runs `Wav2Vec2` CTC forced alignment on a 16 kHz mono WAV clip for `words`.
///
/// # Errors
///
/// Returns [`AsrError`] if `word_align.py` is missing or the Python process fails.
pub fn align_words_wav(
    wav_path: &Path,
    words: &[String],
    offset_ms: i64,
    cfg: &AsrConfig,
) -> Result<Vec<(i64, i64)>, AsrError> {
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let script_path = find_word_align_script().ok_or_else(|| {
        AsrError::NotConfigured("could not locate tools/word_align.py".to_string())
    })?;
    let words_json = serde_json::to_string(words)?;
    let mut cmd = Command::new(&cfg.python_exe);
    cmd.arg(&script_path)
        .arg("--audio")
        .arg(wav_path)
        .arg("--words-json")
        .arg(&words_json)
        .arg("--offset-ms")
        .arg(offset_ms.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AsrError::Failed(stderr.trim().to_string()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('['))
        .unwrap_or(&stdout);
    let parsed: Vec<AlignedWordJson> = serde_json::from_str(trimmed)?;
    Ok(parsed.into_iter().map(|w| (w.start_ms, w.end_ms)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() -> Result<(), AsrError> {
        let json = r#"{"segments":[{"startMs":0,"endMs":1200,"text":" Hello world. "},{"startMs":1100,"endMs":2400,"text":"Second line"}]}"#;
        let parsed = parse_asr_stdout(json)?;
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].text, "Hello world.");
        assert_eq!(parsed[1].start_ms, 1200);
        assert_eq!(parsed[1].end_ms, 2400);
        Ok(())
    }
}
