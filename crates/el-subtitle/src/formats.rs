//! SRT, `WebVTT`, and ASS/SSA subtitle parsers (`SUB-002`–`SUB-004`).

use el_model::{Ms, MIN_SEGMENT_DURATION};

use crate::encoding::normalize_text;
use crate::error::SubtitleError;
use crate::lrc::{Cue, LrcMetadata, ParseReport, ParseWarning};

/// Parses SRT text (`SUB-002`).
///
/// Tolerates missing/out-of-order sequence numbers, `.` or `,` millisecond separators,
/// and missing trailing blank lines (`AT-SUB-005`).
///
/// # Errors
///
/// Returns [`SubtitleError::EmptyOrInvalid`] if no valid cues are found.
pub fn parse_srt_str(input: &str) -> Result<ParseReport, SubtitleError> {
    let text = normalize_text(input);
    let mut raw_cues: Vec<Cue> = Vec::new();
    let mut warnings: Vec<ParseWarning> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim();
        if line.is_empty() {
            i += 1;
            continue;
        }

        // Optional numeric index line.
        let timing_idx = if line.bytes().all(|b| b.is_ascii_digit()) {
            if i + 1 < lines.len() && lines[i + 1].contains("-->") {
                i + 1
            } else {
                i += 1;
                continue;
            }
        } else {
            i
        };

        let timing_line = lines[timing_idx].trim();
        let Some((start, end)) = parse_arrow_range(timing_line) else {
            warnings.push(ParseWarning {
                line: timing_idx + 1,
                message: "expected SRT timing line".to_string(),
            });
            i = timing_idx + 1;
            continue;
        };

        let mut body_lines = Vec::new();
        let mut j = timing_idx + 1;
        while j < lines.len() {
            let cur = lines[j];
            if cur.trim().is_empty() {
                break;
            }
            // Also stop if next block starts without a blank line.
            if cur.trim().bytes().all(|b| b.is_ascii_digit())
                && j + 1 < lines.len()
                && lines[j + 1].contains("-->")
            {
                break;
            }
            if cur.contains("-->") {
                break;
            }
            body_lines.push(strip_html_tags(cur.trim()));
            j += 1;
        }

        let clean_text = body_lines.join("\n").trim().to_string();
        if !clean_text.is_empty() {
            raw_cues.push(Cue {
                start,
                end,
                text: clean_text,
                speaker: None,
                words: Vec::new(),
            });
        }
        i = j;
    }

    finalize_cues(raw_cues, warnings)
}

/// Parses `WebVTT` text (`SUB-003`).
///
/// # Errors
///
/// Returns [`SubtitleError::EmptyOrInvalid`] if no valid cues are found.
pub fn parse_vtt_str(input: &str) -> Result<ParseReport, SubtitleError> {
    let text = normalize_text(input);
    let mut raw_cues: Vec<Cue> = Vec::new();
    let mut warnings: Vec<ParseWarning> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    // Skip optional WEBVTT header line.
    if let Some(first) = lines.first() {
        if first.trim_start().starts_with("WEBVTT") {
            i = 1;
        }
    }

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed.starts_with("NOTE")
            || trimmed.starts_with("STYLE")
            || trimmed.starts_with("REGION")
        {
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() {
                i += 1;
            }
            continue;
        }

        let timing_idx = if trimmed.contains("-->") {
            i
        } else if i + 1 < lines.len() && lines[i + 1].contains("-->") {
            i + 1
        } else {
            i += 1;
            continue;
        };

        let Some((start, end)) = parse_arrow_range(lines[timing_idx].trim()) else {
            warnings.push(ParseWarning {
                line: timing_idx + 1,
                message: "invalid WebVTT timing".to_string(),
            });
            i = timing_idx + 1;
            continue;
        };

        let mut body_lines = Vec::new();
        let mut speaker: Option<String> = None;
        let mut j = timing_idx + 1;
        while j < lines.len() && !lines[j].trim().is_empty() {
            let raw = lines[j].trim();
            if speaker.is_none() {
                speaker = extract_vtt_voice(raw);
            }
            body_lines.push(strip_html_tags(raw));
            j += 1;
        }

        let clean_text = body_lines.join("\n").trim().to_string();
        if !clean_text.is_empty() {
            raw_cues.push(Cue {
                start,
                end,
                text: clean_text,
                speaker,
                words: Vec::new(),
            });
        }
        i = j + 1;
    }

    finalize_cues(raw_cues, warnings)
}

/// Parses ASS / SSA `[Events]` `Dialogue` lines (`SUB-004`).
///
/// # Errors
///
/// Returns [`SubtitleError::EmptyOrInvalid`] if no valid cues are found.
pub fn parse_ass_str(input: &str) -> Result<ParseReport, SubtitleError> {
    let text = normalize_text(input);
    let mut raw_cues: Vec<Cue> = Vec::new();
    let mut warnings: Vec<ParseWarning> = Vec::new();

    let mut in_events = false;
    let mut start_col = 1_usize;
    let mut end_col = 2_usize;
    let mut name_col: Option<usize> = Some(4);
    let mut text_col = 9_usize;
    let mut col_count = 10_usize;

    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_events = line.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events {
            continue;
        }

        if let Some(fmt) = line.strip_prefix("Format:") {
            let cols: Vec<String> = fmt
                .split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .collect();
            col_count = cols.len().max(1);
            if let Some(p) = cols.iter().position(|c| c == "start") {
                start_col = p;
            }
            if let Some(p) = cols.iter().position(|c| c == "end") {
                end_col = p;
            }
            name_col = cols.iter().position(|c| c == "name" || c == "actor");
            if let Some(p) = cols.iter().position(|c| c == "text") {
                text_col = p;
            }
            continue;
        }

        if let Some(body) = line.strip_prefix("Dialogue:") {
            let fields: Vec<&str> = body.splitn(col_count, ',').collect();
            let (Some(s_str), Some(e_str), Some(t_str)) = (
                fields.get(start_col),
                fields.get(end_col),
                fields.get(text_col),
            ) else {
                warnings.push(ParseWarning {
                    line: idx + 1,
                    message: "malformed ASS Dialogue line".to_string(),
                });
                continue;
            };

            let (Some(start), Some(end)) =
                (parse_ass_time(s_str.trim()), parse_ass_time(e_str.trim()))
            else {
                warnings.push(ParseWarning {
                    line: idx + 1,
                    message: "invalid ASS timestamp".to_string(),
                });
                continue;
            };

            let speaker = name_col
                .and_then(|c| fields.get(c))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            let clean_text = strip_ass_tags(t_str)
                .replace("\\N", "\n")
                .replace("\\n", "\n")
                .replace("\\h", " ")
                .trim()
                .to_string();

            if !clean_text.is_empty() {
                raw_cues.push(Cue {
                    start,
                    end,
                    text: clean_text,
                    speaker,
                    words: Vec::new(),
                });
            }
        }
    }

    finalize_cues(raw_cues, warnings)
}

fn finalize_cues(
    mut raw_cues: Vec<Cue>,
    mut warnings: Vec<ParseWarning>,
) -> Result<ParseReport, SubtitleError> {
    raw_cues.sort_by_key(|c| (c.start, c.end));

    // Truncate overlapping cues and drop cues shorter than 50ms (`SPEC-SUB §1`).
    let mut cues: Vec<Cue> = Vec::with_capacity(raw_cues.len());
    for cue in raw_cues {
        if let Some(prev) = cues.last_mut() {
            if prev.end > cue.start {
                prev.end = cue.start;
            }
        }
        if cue.end.0 - cue.start.0 < MIN_SEGMENT_DURATION.0 {
            warnings.push(ParseWarning {
                line: 0,
                message: format!("dropped short cue {}..{}ms", cue.start.0, cue.end.0),
            });
            continue;
        }
        cues.push(cue);
    }

    // Re-check previous cue if truncation shrank it below 50ms.
    cues.retain(|c| c.end.0 - c.start.0 >= MIN_SEGMENT_DURATION.0);

    if cues.is_empty() {
        return Err(SubtitleError::EmptyOrInvalid);
    }

    Ok(ParseReport {
        cues,
        warnings,
        metadata: LrcMetadata::default(),
        encoding: "UTF-8".to_string(),
    })
}

fn parse_arrow_range(line: &str) -> Option<(Ms, Ms)> {
    let (left, right) = line.split_once("-->")?;
    let start = parse_hms_or_ms(left.trim())?;
    let right_token = right.split_whitespace().next()?;
    let end = parse_hms_or_ms(right_token)?;
    Some((start, end))
}

fn parse_hms_or_ms(s: &str) -> Option<Ms> {
    let normalized = s.replace(',', ".");
    let (hms, frac_ms) = if let Some((base, frac)) = normalized.split_once('.') {
        (base, parse_frac_3(frac)?)
    } else {
        (normalized.as_str(), 0)
    };

    let parts: Vec<&str> = hms.split(':').collect();
    let (h, m, sec) = match parts.as_slice() {
        [m, s] => (0_i64, m.parse::<i64>().ok()?, s.parse::<i64>().ok()?),
        [h, m, s] => (
            h.parse::<i64>().ok()?,
            m.parse::<i64>().ok()?,
            s.parse::<i64>().ok()?,
        ),
        _ => return None,
    };
    Some(Ms((h * 3600 + m * 60 + sec) * 1000 + frac_ms))
}

fn parse_ass_time(s: &str) -> Option<Ms> {
    // ASS format: `h:mm:ss.cc` (centiseconds).
    let (hms, frac_ms) = if let Some((base, frac)) = s.split_once('.') {
        (base, parse_frac_3(frac)?)
    } else {
        (s, 0)
    };
    let parts: Vec<&str> = hms.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let sec: i64 = parts[2].parse().ok()?;
    Some(Ms((h * 3600 + m * 60 + sec) * 1000 + frac_ms))
}

fn parse_frac_3(frac: &str) -> Option<i64> {
    if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v: i64 = frac.parse().ok()?;
    Some(match frac.len() {
        1 => v * 100,
        2 => v * 10,
        _ => v,
    })
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }
    out
}

fn strip_ass_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_brace = false;
    for ch in input.chars() {
        if ch == '{' {
            in_brace = true;
        } else if ch == '}' && in_brace {
            in_brace = false;
        } else if !in_brace {
            out.push(ch);
        }
    }
    out
}

fn extract_vtt_voice(input: &str) -> Option<String> {
    let start = input.find("<v ")?;
    let rest = &input[start + 3..];
    let end = rest.find('>')?;
    let name = rest[..end].trim();
    (!name.is_empty()).then(|| name.to_string())
}
