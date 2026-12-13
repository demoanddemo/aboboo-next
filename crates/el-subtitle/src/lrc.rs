//! LRC & Enhanced LRC parser (`SUB-001`, `SUB-011`).

use el_model::{Ms, TimingSource, WordTiming, MIN_SEGMENT_DURATION};
use serde::{Deserialize, Serialize};

use crate::encoding::{decode_bytes, normalize_text};
use crate::error::SubtitleError;

/// A single parsed subtitle cue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    /// Start timestamp in milliseconds.
    pub start: Ms,
    /// End timestamp in milliseconds.
    pub end: Ms,
    /// Clean cue text (without inline timing tags).
    pub text: String,
    /// Optional speaker label (e.g. from `WebVTT` `<v>`).
    pub speaker: Option<String>,
    /// Optional word-level timings (e.g. Enhanced LRC).
    pub words: Vec<WordTiming>,
}

/// LRC file-level metadata tags (`[ti:]`, `[ar:]`, `[al:]`, `[by:]`, `[offset:]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcMetadata {
    /// Track title (`[ti:]`).
    pub title: Option<String>,
    /// Artist (`[ar:]`).
    pub artist: Option<String>,
    /// Album (`[al:]`).
    pub album: Option<String>,
    /// LRC author (`[by:]`).
    pub by: Option<String>,
    /// Global timing offset in milliseconds (`[offset:±ms]`); positive shifts subtitles earlier.
    pub offset_ms: i64,
}

/// Non-fatal warning recorded while parsing a subtitle file (`SUB-011`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParseWarning {
    /// 1-based source line number.
    pub line: usize,
    /// Human-readable reason.
    pub message: String,
}

/// Complete result of parsing a subtitle file (`SUB-011`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParseReport {
    /// Validated, non-overlapping cues sorted by `start`.
    pub cues: Vec<Cue>,
    /// Non-fatal line warnings.
    pub warnings: Vec<ParseWarning>,
    /// LRC metadata tags.
    pub metadata: LrcMetadata,
    /// Detected or overridden character encoding.
    pub encoding: String,
}

#[derive(Debug, Clone)]
struct RawLrcEntry {
    start: Ms,
    text: String,
    words: Vec<WordTiming>,
}

/// Decodes raw LRC bytes (auto-detecting encoding) and parses into a [`ParseReport`].
///
/// # Errors
///
/// Returns [`SubtitleError`] if encoding override is invalid or no valid cues exist.
pub fn parse_lrc_bytes(
    bytes: &[u8],
    media_duration: Option<Ms>,
    override_encoding: Option<&str>,
) -> Result<ParseReport, SubtitleError> {
    let decoded = decode_bytes(bytes, override_encoding)?;
    let mut report = parse_lrc_str(&decoded.text, media_duration)?;
    report.encoding = decoded.encoding;
    Ok(report)
}

/// Parses normalized UTF-8 LRC text into a [`ParseReport`] (`SUB-001`, `SUB-011`).
///
/// # Errors
///
/// Returns [`SubtitleError::EmptyOrInvalid`] if the file contains no valid cues.
pub fn parse_lrc_str(
    input: &str,
    media_duration: Option<Ms>,
) -> Result<ParseReport, SubtitleError> {
    let text = normalize_text(input);
    let mut metadata = LrcMetadata::default();
    let mut warnings = Vec::new();
    let mut raw_entries: Vec<RawLrcEntry> = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_num = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if !line.starts_with('[') {
            warnings.push(ParseWarning {
                line: line_num,
                message: "ignored non-tag line".to_string(),
            });
            continue;
        }

        let mut rest = line;
        let mut line_times = Vec::new();
        let mut is_metadata_only = false;

        while rest.starts_with('[') {
            let Some(close_pos) = rest.find(']') else {
                warnings.push(ParseWarning {
                    line: line_num,
                    message: "unclosed bracket tag".to_string(),
                });
                line_times.clear();
                break;
            };

            let tag = &rest[1..close_pos];
            rest = &rest[close_pos + 1..];

            if let Some(ms) = parse_timestamp(tag) {
                line_times.push(ms);
            } else if apply_metadata_tag(tag, &mut metadata) {
                is_metadata_only = true;
            } else {
                warnings.push(ParseWarning {
                    line: line_num,
                    message: format!("unrecognized tag `[{tag}]`"),
                });
                line_times.clear();
                break;
            }
        }

        if line_times.is_empty() {
            if !is_metadata_only && !rest.trim().is_empty() {
                warnings.push(ParseWarning {
                    line: line_num,
                    message: "line has no valid timestamp".to_string(),
                });
            }
            continue;
        }

        let (clean_text, words) = parse_enhanced_words(rest.trim(), metadata.offset_ms);
        for raw_ms in line_times {
            let adjusted = Ms((raw_ms.0 - metadata.offset_ms).max(0));
            let adjusted_words = words
                .iter()
                .map(|w| WordTiming {
                    token_index: w.token_index,
                    start: Ms((w.start.0 - metadata.offset_ms).max(0)),
                    end: Ms((w.end.0 - metadata.offset_ms).max(0)),
                    source: w.source,
                })
                .collect();
            raw_entries.push(RawLrcEntry {
                start: adjusted,
                text: clean_text.clone(),
                words: adjusted_words,
            });
        }
    }

    // Sort chronologically; keep empty-text end markers after non-empty entries at the same timestamp.
    raw_entries.sort_by_key(|e| (e.start, e.text.is_empty()));
    let cues = build_cues_from_entries(&raw_entries, media_duration, &mut warnings);

    if cues.is_empty() {
        return Err(SubtitleError::EmptyOrInvalid);
    }

    Ok(ParseReport {
        cues,
        warnings,
        metadata,
        encoding: "UTF-8".to_string(),
    })
}

fn build_cues_from_entries(
    raw_entries: &[RawLrcEntry],
    media_duration: Option<Ms>,
    warnings: &mut Vec<ParseWarning>,
) -> Vec<Cue> {
    let mut cues = Vec::new();
    for i in 0..raw_entries.len() {
        let entry = &raw_entries[i];
        if entry.text.is_empty() {
            // Empty text lines only serve as end markers for the preceding cue (SUB-001).
            continue;
        }

        let next_start = raw_entries
            .get(i + 1)
            .map(|n| n.start)
            .or(media_duration)
            .unwrap_or_else(|| Ms(entry.start.0 + 1000));

        let end = if let Some(dur) = media_duration {
            Ms(next_start.0.min(dur.0))
        } else {
            next_start
        };

        if end.0 - entry.start.0 < MIN_SEGMENT_DURATION.0 {
            warnings.push(ParseWarning {
                line: 0,
                message: format!(
                    "dropped short cue at {}ms..{}ms (< {}ms)",
                    entry.start.0, end.0, MIN_SEGMENT_DURATION.0
                ),
            });
            continue;
        }

        let mut words = entry.words.clone();
        finalize_word_ends(&mut words, end);

        cues.push(Cue {
            start: entry.start,
            end,
            text: entry.text.clone(),
            speaker: None,
            words,
        });
    }
    cues
}

fn apply_metadata_tag(tag: &str, meta: &mut LrcMetadata) -> bool {
    let Some((key, val)) = tag.split_once(':') else {
        return false;
    };
    let val = val.trim();
    match key.trim().to_ascii_lowercase().as_str() {
        "ti" => meta.title = Some(val.to_string()),
        "ar" => meta.artist = Some(val.to_string()),
        "al" => meta.album = Some(val.to_string()),
        "by" => meta.by = Some(val.to_string()),
        "offset" => {
            if let Ok(ms) = val.parse::<i64>() {
                meta.offset_ms = ms;
            } else {
                return false;
            }
        }
        _ => return false,
    }
    true
}

/// Parses `mm:ss`, `mm:ss.xx`, `mm:ss.xxx`, `m:ss.xx`, including minutes >= 100 (`SUB-001`).
fn parse_timestamp(tag: &str) -> Option<Ms> {
    let (min_str, sec_part) = tag.split_once(':')?;
    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mins: i64 = min_str.parse().ok()?;

    let (sec_str, frac_ms) = if let Some((s, f)) = sec_part.split_once('.') {
        (s, parse_fraction_ms(f)?)
    } else if let Some((s, f)) = sec_part.split_once(':') {
        (s, parse_fraction_ms(f)?)
    } else {
        (sec_part, 0_i64)
    };

    if sec_str.is_empty() || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs: i64 = sec_str.parse().ok()?;
    if secs >= 60 {
        return None;
    }

    Some(Ms(mins * 60_000 + secs * 1_000 + frac_ms))
}

fn parse_fraction_ms(frac: &str) -> Option<i64> {
    if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let val: i64 = frac.parse().ok()?;
    Some(match frac.len() {
        1 => val * 100,
        2 => val * 10,
        _ => val,
    })
}

/// Extracts Enhanced LRC `<mm:ss.xx>word` timings without applying offset yet (offset applied by caller).
fn parse_enhanced_words(raw_text: &str, _offset_ms: i64) -> (String, Vec<WordTiming>) {
    if !raw_text.contains('<') {
        return (raw_text.to_string(), Vec::new());
    }

    let mut clean = String::with_capacity(raw_text.len());
    let mut words = Vec::new();
    let mut rest = raw_text;

    while let Some(open) = rest.find('<') {
        clean.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('>') else {
            clean.push('<');
            rest = after_open;
            continue;
        };
        let tag = &after_open[..close];
        if let Some(ts) = parse_timestamp(tag) {
            let token_index = u32::try_from(words.len()).unwrap_or(u32::MAX);
            words.push(WordTiming {
                token_index,
                start: ts,
                end: ts,
                source: TimingSource::EnhancedLrc,
            });
            rest = &after_open[close + 1..];
        } else {
            clean.push('<');
            rest = after_open;
        }
    }
    clean.push_str(rest);

    (clean.trim().to_string(), words)
}

fn finalize_word_ends(words: &mut [WordTiming], cue_end: Ms) {
    let len = words.len();
    for i in 0..len {
        let next_start = if i + 1 < len {
            words[i + 1].start
        } else {
            cue_end
        };
        words[i].end = Ms(next_start.0.max(words[i].start.0));
    }
}
