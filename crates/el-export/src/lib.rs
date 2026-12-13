//! Offline audio rendering, segment-by-segment export, and synced subtitles (`SPEC-EXP §1`, `T-704`).

use el_engine::{OfflineRenderer, PcmSource, TransportCmd};
use el_model::{Ms, SampleRate, SegmentList};
use el_repeat::{PassValue, RepeatPlan};
use el_subtitle::{serialize_lrc, Cue};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use thiserror::Error;

/// Errors returned by offline export operations.
#[derive(Debug, Error)]
pub enum ExportError {
    /// Filesystem I/O error.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// WAV encoding error.
    #[error("wav error: {0}")]
    Wav(#[from] hound::Error),
}

/// Summary returned after exporting segments (`SPEC-EXP §1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    /// Number of segments exported.
    pub segment_count: usize,
    /// Total exported audio duration in milliseconds.
    pub total_duration_ms: i64,
}

/// Renders all `selected` segments through `plan` into a 16-bit WAV file and optional synced `.lrc` (`T-704`).
///
/// # Errors
///
/// Returns [`ExportError`] if writing the output WAV or `.lrc` fails.
pub fn export_segments_to_wav(
    source: Arc<dyn PcmSource>,
    segments: &SegmentList,
    plan: &RepeatPlan,
    out_wav: &Path,
    out_lrc: Option<&Path>,
    custom_pause: Ms,
) -> Result<ExportSummary, ExportError> {
    let sr = SampleRate(source.sample_rate().max(1));
    let ch = source.channels().max(1);
    let mut renderer = OfflineRenderer::new(source, 512);

    let spec = WavSpec {
        channels: ch,
        sample_rate: sr.0,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(out_wav, spec)?;
    let mut out_cues = Vec::new();
    let mut cursor_ms = 0_i64;
    let mut exported_segments = 0_usize;

    for seg in segments.as_slice() {
        if !seg.selected {
            continue;
        }
        exported_segments += 1;
        let seg_start_out = Ms(cursor_ms);
        let seg_dur = seg.duration();

        for pass in &plan.passes {
            let rate = match pass.rate {
                PassValue::Default => 1.0,
                PassValue::Fixed(r) => r.clamp(0.3, 3.0),
            };
            let volume = match pass.volume {
                PassValue::Default => 1.0,
                PassValue::Fixed(v) => v.clamp(0.0, 2.0),
            };

            let from_frame = seg.start.to_frames(sr).0;
            let to_frame = seg.end.to_frames(sr).0;
            let render_frames = usize::try_from(to_frame.saturating_sub(from_frame)).unwrap_or(0);
            if render_frames > 0 {
                let _ = renderer.send(TransportCmd::PlayRange {
                    from_frame,
                    to_frame: Some(to_frame),
                    rate,
                    volume,
                    token: 1,
                });
                let samples = renderer.render(render_frames, 512);
                for &s in &samples {
                    #[allow(clippy::cast_possible_truncation)]
                    let pcm = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
                    writer.write_sample(pcm)?;
                }
                let _ = renderer.drain_events();
                cursor_ms += seg_dur.0;
            }

            let pause_ms = pass.post_pause.resolve(seg_dur, custom_pause);
            if pause_ms.0 > 0 {
                let silence_frames = usize::try_from(pause_ms.to_frames(sr).0).unwrap_or(0);
                for _ in 0..(silence_frames * usize::from(ch)) {
                    writer.write_sample(0_i16)?;
                }
                cursor_ms += pause_ms.0;
            }
        }

        if !seg.text.is_empty() && cursor_ms > seg_start_out.0 {
            out_cues.push(Cue {
                start: seg_start_out,
                end: Ms(cursor_ms),
                text: seg.text.clone(),
                speaker: seg.speaker.clone(),
                words: Vec::new(),
            });
        }
    }

    writer.finalize()?;

    if let Some(lrc_path) = out_lrc {
        fs::write(lrc_path, serialize_lrc(&out_cues))?;
    }

    Ok(ExportSummary {
        segment_count: exported_segments,
        total_duration_ms: cursor_ms,
    })
}

/// Concatenates multiple PCM sources sequentially into a single WAV file (`T-705`).
///
/// # Errors
///
/// Returns [`ExportError`] if writing the output WAV fails.
pub fn merge_sources_to_wav(
    sources: &[Arc<dyn PcmSource>],
    silence_gap_ms: i64,
    out_wav: &Path,
) -> Result<ExportSummary, ExportError> {
    let Some(first) = sources.first() else {
        return Ok(ExportSummary {
            segment_count: 0,
            total_duration_ms: 0,
        });
    };
    let sr = SampleRate(first.sample_rate().max(1));
    let ch = first.channels().max(1);
    let spec = WavSpec {
        channels: ch,
        sample_rate: sr.0,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(out_wav, spec)?;
    let mut total_ms = 0_i64;
    let gap_frames = usize::try_from(Ms(silence_gap_ms.max(0)).to_frames(sr).0).unwrap_or(0);

    for (idx, src) in sources.iter().enumerate() {
        let total_frames = src.total_frames();
        let src_ch = usize::from(src.channels().max(1));
        let mut buf = vec![0_i16; 4096 * src_ch];
        let mut frame = 0_u64;
        while frame < total_frames {
            let read = src.read_frames(frame, &mut buf);
            if read == 0 {
                break;
            }
            for f in 0..read {
                for c in 0..usize::from(ch) {
                    let s = buf[f * src_ch + c.min(src_ch - 1)];
                    writer.write_sample(s)?;
                }
            }
            frame = frame.saturating_add(u64::try_from(read).unwrap_or(0));
        }
        total_ms += el_model::Frames(total_frames).to_ms(sr).0;

        if idx + 1 < sources.len() && gap_frames > 0 {
            for _ in 0..(gap_frames * usize::from(ch)) {
                writer.write_sample(0_i16)?;
            }
            total_ms += silence_gap_ms.max(0);
        }
    }

    writer.finalize()?;
    Ok(ExportSummary {
        segment_count: sources.len(),
        total_duration_ms: total_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use el_engine::MemoryPcmSource;
    use el_model::{Segment, SegmentId};
    use tempfile::tempdir;

    #[test]
    fn exports_selected_segments_with_pause_and_synced_lrc(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_out = dir.path().join("export.wav");
        let lrc_out = dir.path().join("export.lrc");

        let sr = 16_000_u32;
        let src = Arc::new(MemoryPcmSource::new(sr, 1, vec![8000_i16; 32_000]));
        let segs = SegmentList::new(
            vec![
                Segment {
                    id: SegmentId::from_u128(1),
                    origin: Vec::new(),
                    start: Ms(0),
                    end: Ms(1000),
                    text: "One".to_string(),
                    translation: String::new(),
                    note: String::new(),
                    speaker: None,
                    selected: true,
                    check_text: None,
                    needs_text: false,
                    words: Vec::new(),
                },
                Segment {
                    id: SegmentId::from_u128(2),
                    origin: Vec::new(),
                    start: Ms(1000),
                    end: Ms(2000),
                    text: "Two".to_string(),
                    translation: String::new(),
                    note: String::new(),
                    speaker: None,
                    selected: false,
                    check_text: None,
                    needs_text: false,
                    words: Vec::new(),
                },
            ],
            Ms(2000),
        )?;

        let plan = RepeatPlan::listening_practice(); // 3 passes: 500 + 500 + 1000 ms pauses
        let summary = export_segments_to_wav(src, &segs, &plan, &wav_out, Some(&lrc_out), Ms(0))?;
        assert_eq!(summary.segment_count, 1);
        // 3 * 1000ms + (500 + 500 + 1000)ms = 5000ms
        assert_eq!(summary.total_duration_ms, 5000);
        assert!(wav_out.exists());
        let lrc = fs::read_to_string(lrc_out)?;
        assert!(lrc.contains("One"));
        assert!(!lrc.contains("Two"));
        Ok(())
    }
}
