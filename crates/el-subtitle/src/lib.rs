//! Subtitle parsing, encoding detection, and normalization for `EchoLoop`.

pub mod align;
pub mod encoding;
pub mod error;
pub mod formats;
pub mod lrc;
pub mod serialize;

pub use align::{
    align_translations, compute_iou, fill_text_by_overlap, TranslationAlignReport, DEFAULT_MIN_IOU,
};
pub use encoding::{decode_bytes, normalize_text, DecodedText};
pub use error::SubtitleError;
pub use formats::{parse_ass_str, parse_srt_str, parse_vtt_str};
pub use lrc::{parse_lrc_bytes, parse_lrc_str, Cue, LrcMetadata, ParseReport, ParseWarning};
pub use serialize::{serialize_lrc, serialize_srt, serialize_txt, serialize_vtt};

#[cfg(test)]
mod tests {
    use super::*;
    use el_model::{Ms, Segment, TimingSource};

    #[test]
    fn at_sub_001_multi_tag_same_line() -> Result<(), SubtitleError> {
        let input = "[00:01.50][00:10.00]Hello\n";
        let report = parse_lrc_str(input, Some(Ms(15_000)))?;
        assert_eq!(report.cues.len(), 2);
        assert_eq!(report.cues[0].start, Ms(1500));
        assert_eq!(report.cues[0].end, Ms(10_000));
        assert_eq!(report.cues[0].text, "Hello");
        assert_eq!(report.cues[1].start, Ms(10_000));
        assert_eq!(report.cues[1].end, Ms(15_000));
        assert_eq!(report.cues[1].text, "Hello");
        Ok(())
    }

    #[test]
    fn at_sub_002_offset_shifts_earlier() -> Result<(), SubtitleError> {
        let input = "[offset:500]\n[00:02.00]A\n";
        let report = parse_lrc_str(input, Some(Ms(5000)))?;
        assert_eq!(report.cues.len(), 1);
        assert_eq!(report.cues[0].start, Ms(1500));
        assert_eq!(report.metadata.offset_ms, 500);
        Ok(())
    }

    #[test]
    fn at_sub_003_empty_line_ends_previous_cue() -> Result<(), SubtitleError> {
        let input = "[00:01.00]A\n[00:03.00]\n[00:05.00]B\n";
        let report = parse_lrc_str(input, Some(Ms(8000)))?;
        assert_eq!(report.cues.len(), 2);
        assert_eq!(report.cues[0].text, "A");
        assert_eq!(report.cues[0].start, Ms(1000));
        assert_eq!(report.cues[0].end, Ms(3000));
        assert_eq!(report.cues[1].text, "B");
        assert_eq!(report.cues[1].start, Ms(5000));
        assert_eq!(report.cues[1].end, Ms(8000));
        Ok(())
    }

    #[test]
    fn at_sub_004_enhanced_lrc_word_timings() -> Result<(), SubtitleError> {
        let input = "[00:01.00]<00:01.00>Hi <00:01.40>there\n";
        let report = parse_lrc_str(input, Some(Ms(3000)))?;
        assert_eq!(report.cues.len(), 1);
        assert_eq!(report.cues[0].text, "Hi there");
        assert_eq!(report.cues[0].words.len(), 2);
        assert_eq!(report.cues[0].words[0].start, Ms(1000));
        assert_eq!(report.cues[0].words[0].end, Ms(1400));
        assert_eq!(report.cues[0].words[0].source, TimingSource::EnhancedLrc);
        assert_eq!(report.cues[0].words[1].start, Ms(1400));
        assert_eq!(report.cues[0].words[1].end, Ms(3000));
        Ok(())
    }

    #[test]
    fn at_sub_006_gbk_auto_detection() -> Result<(), SubtitleError> {
        let lrc_utf8 = "[00:01.00]你好，世界，这是一个中文测试句子。\n[00:04.00]第二句中文字幕。\n";
        let (gbk_bytes, _, had_errors) = encoding_rs::GB18030.encode(lrc_utf8);
        assert!(!had_errors);

        let report = parse_lrc_bytes(&gbk_bytes, Some(Ms(6000)), None)?;
        assert!(matches!(report.encoding.as_str(), "GBK" | "GB18030"));
        assert_eq!(report.cues.len(), 2);
        assert_eq!(report.cues[0].text, "你好，世界，这是一个中文测试句子。");
        Ok(())
    }

    #[test]
    fn tolerates_bad_lines_and_minutes_over_100() -> Result<(), SubtitleError> {
        let input = "garbage line\n[ti:Lesson 1]\n[120:05.123]Long audio\n";
        let report = parse_lrc_str(input, None)?;
        assert_eq!(report.metadata.title.as_deref(), Some("Lesson 1"));
        assert_eq!(report.cues.len(), 1);
        assert_eq!(report.cues[0].start, Ms(120 * 60_000 + 5123));
        assert_eq!(report.warnings.len(), 1);
        Ok(())
    }

    #[test]
    fn at_sub_005_srt_dot_ms_missing_index_no_trailing_blank() -> Result<(), SubtitleError> {
        let input =
            "00:00:01.200 --> 00:00:02.500\nFirst line\n00:00:03.000 --> 00:00:04.500\nSecond line";
        let report = parse_srt_str(input)?;
        assert_eq!(report.warnings.len(), 0);
        assert_eq!(report.cues.len(), 2);
        assert_eq!(report.cues[0].start, Ms(1200));
        assert_eq!(report.cues[0].end, Ms(2500));
        assert_eq!(report.cues[1].text, "Second line");
        Ok(())
    }

    #[test]
    fn at_sub_007_ass_strips_override_tags_and_newlines() -> Result<(), SubtitleError> {
        let input = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.50,Default,,0,0,0,,{\\an8}Hello\\NWorld\n";
        let report = parse_ass_str(input)?;
        assert_eq!(report.cues.len(), 1);
        assert_eq!(report.cues[0].text, "Hello\nWorld");
        assert_eq!(report.cues[0].start, Ms(1000));
        assert_eq!(report.cues[0].end, Ms(3500));
        Ok(())
    }

    #[test]
    fn at_sub_010_aligns_shifted_translations_by_iou() {
        let mut segs: Vec<Segment> = (0_i64..3)
            .map(|i| Segment {
                id: el_model::SegmentId::from_u128(u128::try_from(i + 1).unwrap_or(1)),
                origin: Vec::new(),
                start: Ms(i * 2000),
                end: Ms((i + 1) * 2000),
                text: format!("Sentence {}", i + 1),
                translation: String::new(),
                note: String::new(),
                speaker: None,
                selected: true,
                check_text: None,
                needs_text: false,
                words: Vec::new(),
            })
            .collect();

        // Shifted +200ms compared to original segments.
        let cues: Vec<Cue> = (0_i64..3)
            .map(|i| Cue {
                start: Ms(i * 2000 + 200),
                end: Ms((i + 1) * 2000 + 200),
                text: format!("译文 {}", i + 1),
                speaker: None,
                words: Vec::new(),
            })
            .collect();

        let report = align_translations(&mut segs, &cues, DEFAULT_MIN_IOU);
        assert_eq!(report.matched_cues, 3);
        assert_eq!(report.unmatched_cues.len(), 0);
        assert_eq!(segs[0].translation, "译文 1");
        assert_eq!(segs[1].translation, "译文 2");
        assert_eq!(segs[2].translation, "译文 3");
    }

    proptest::proptest! {
        #[test]
        fn at_sub_011_proptest_roundtrip_srt_vtt_lrc(
            starts in proptest::collection::vec(100_i64..5000, 1..8)
        ) {
            let mut cues = Vec::new();
            let mut cursor = 0_i64;
            for (idx, dur) in starts.into_iter().enumerate() {
                // Align to 10ms so LRC centisecond precision roundtrips identically.
                let s = ((cursor + 100) / 10) * 10;
                let e = ((s + dur.max(100)) / 10) * 10;
                cursor = e;
                cues.push(Cue {
                    start: Ms(s),
                    end: Ms(e),
                    text: format!("Line {}", idx + 1),
                    speaker: None,
                    words: Vec::new(),
                });
            }

            let srt = serialize_srt(&cues);
            let srt_back = parse_srt_str(&srt).map_err(|e| proptest::test_runner::TestCaseError::fail(e.to_string()))?;
            proptest::prop_assert_eq!(srt_back.cues, cues.clone());

            let vtt = serialize_vtt(&cues);
            let vtt_back = parse_vtt_str(&vtt).map_err(|e| proptest::test_runner::TestCaseError::fail(e.to_string()))?;
            proptest::prop_assert_eq!(vtt_back.cues, cues.clone());

            let lrc = serialize_lrc(&cues);
            let lrc_back = parse_lrc_str(&lrc, Some(Ms(cursor + 1000)))
                .map_err(|e| proptest::test_runner::TestCaseError::fail(e.to_string()))?;
            proptest::prop_assert_eq!(lrc_back.cues, cues);
        }
    }
}
