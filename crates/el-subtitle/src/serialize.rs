//! Subtitle serializers for LRC, SRT, `WebVTT`, and TXT (`SUB-040`–`SUB-042`).

use el_model::Ms;
use std::fmt::Write as _;

use crate::lrc::Cue;

/// Formats [`Ms`] as `mm:ss.xx` (centiseconds) for LRC.
fn format_lrc_ts(ms: Ms) -> String {
    let total_cs = (ms.0.max(0) + 5) / 10;
    let mins = total_cs / 6000;
    let secs = (total_cs % 6000) / 100;
    let cs = total_cs % 100;
    format!("{mins:02}:{secs:02}.{cs:02}")
}

/// Formats [`Ms`] as `hh:mm:ss<sep>mmm`.
fn format_hms_ms(ms: Ms, sep: char) -> String {
    let total = ms.0.max(0);
    let h = total / 3_600_000;
    let m = (total % 3_600_000) / 60_000;
    let s = (total % 60_000) / 1000;
    let rem = total % 1000;
    format!("{h:02}:{m:02}:{s:02}{sep}{rem:03}")
}

/// Serializes cues to LRC (`SUB-040`, `SUB-041`).
pub fn serialize_lrc(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        let single_line = cue.text.replace('\n', " ");
        let _ = writeln!(out, "[{}]{}", format_lrc_ts(cue.start), single_line);
        // Emit explicit empty end marker if there is a gap before the next cue (or at EOF).
        let next_start = cues.get(idx + 1).map(|n| n.start);
        if next_start != Some(cue.end) {
            let _ = writeln!(out, "[{}]", format_lrc_ts(cue.end));
        }
    }
    out
}

/// Serializes cues to SRT (`SUB-040`).
pub fn serialize_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        let _ = writeln!(out, "{}", idx + 1);
        let _ = writeln!(
            out,
            "{} --> {}",
            format_hms_ms(cue.start, ','),
            format_hms_ms(cue.end, ',')
        );
        let _ = writeln!(out, "{}\n", cue.text);
    }
    out
}

/// Serializes cues to `WebVTT` (`SUB-040`).
pub fn serialize_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        let _ = writeln!(
            out,
            "{} --> {}",
            format_hms_ms(cue.start, '.'),
            format_hms_ms(cue.end, '.')
        );
        if let Some(speaker) = cue.speaker.as_deref() {
            let _ = writeln!(out, "<v {speaker}>{}\n", cue.text);
        } else {
            let _ = writeln!(out, "{}\n", cue.text);
        }
    }
    out
}

/// Serializes cues to plain text lines (`SUB-040`).
pub fn serialize_txt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for cue in cues {
        let _ = writeln!(out, "{}", cue.text);
    }
    out
}
