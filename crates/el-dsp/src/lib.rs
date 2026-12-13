//! Pure DSP: peaks, VAD segmentation, F0, DTW, and resampling for `EchoLoop`.

pub mod peaks;
pub mod prosody;
pub mod segment;

pub use peaks::{
    compute_peaks, encode_level_bytes, encode_peaks_file, extract_level_bytes, PeakPyramid,
    PeakSample, PEAK_LEVELS,
};
pub use prosody::{dtw_distance, extract_prosody, yin_f0, ProsodyFeatures};
pub use segment::{
    auto_segment, downsample_to_16khz_mono, SegmentationParams, ANALYSIS_SAMPLE_RATE_HZ,
};

#[cfg(test)]
mod tests {
    use super::*;
    use el_model::{IdSource, Ms, Segment, SegmentList, SeqIdSource};
    use proptest::prelude::*;

    fn make_burst_signal(burst_ms: usize, pause_ms: usize, count: usize) -> Vec<f32> {
        let sr = ANALYSIS_SAMPLE_RATE_HZ as usize;
        let burst_samples = (sr * burst_ms) / 1000;
        let pause_samples = (sr * pause_ms) / 1000;
        let mut out = Vec::new();
        for idx in 0..count {
            for i in 0..burst_samples {
                #[allow(clippy::cast_precision_loss)]
                let t = (i as f32) / (sr as f32);
                out.push(0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin());
            }
            if idx + 1 < count {
                out.resize(out.len() + pause_samples, 0.0);
            }
        }
        out
    }

    #[test]
    fn computes_three_resolution_peaks_and_roundtrips_binary() {
        let mut samples = vec![0_i16; 20_000];
        samples[10] = -12_000;
        samples[11] = 15_000;
        samples[18_000] = 20_000;

        let pyramid = compute_peaks(&samples, 1);
        assert_eq!(pyramid.levels[0].len(), 20_000_usize.div_ceil(256));
        assert_eq!(pyramid.levels[1].len(), 20_000_usize.div_ceil(2048));
        assert_eq!(pyramid.levels[2].len(), 20_000_usize.div_ceil(16384));

        assert_eq!(
            pyramid.levels[0][0],
            PeakSample {
                min: -12_000,
                max: 15_000
            }
        );
        assert_eq!(
            pyramid.levels[2][0],
            PeakSample {
                min: -12_000,
                max: 15_000
            }
        );
        assert_eq!(
            pyramid.levels[2][1],
            PeakSample {
                min: 0,
                max: 20_000
            }
        );

        let encoded = encode_peaks_file(&pyramid);
        let l0 = extract_level_bytes(&encoded, 0);
        let l1 = extract_level_bytes(&encoded, 1);
        let l2 = extract_level_bytes(&encoded, 2);
        assert_eq!(l0.map(<[u8]>::len), Some(pyramid.levels[0].len() * 4));
        assert_eq!(l1.map(<[u8]>::len), Some(pyramid.levels[1].len() * 4));
        assert_eq!(l2.map(<[u8]>::len), Some(pyramid.levels[2].len() * 4));
        assert!(extract_level_bytes(&encoded, 3).is_none());
    }

    #[test]
    fn at_seg_001_splits_five_bursts_with_800ms_pauses() {
        let sig = make_burst_signal(1500, 800, 5);
        let segs = auto_segment(&sig, SegmentationParams::standard(), None);
        assert_eq!(segs.len(), 5);
    }

    #[test]
    fn at_seg_002_respects_min_pause_ms() {
        let sig = make_burst_signal(1500, 300, 5);
        let p400 = SegmentationParams {
            min_pause_ms: 400,
            ..SegmentationParams::standard()
        };
        assert_eq!(auto_segment(&sig, p400, None).len(), 1);

        let p200 = SegmentationParams {
            min_pause_ms: 200,
            ..SegmentationParams::standard()
        };
        assert_eq!(auto_segment(&sig, p200, None).len(), 5);
    }

    #[test]
    fn at_seg_003_noise_bursts_respected() {
        let sr = ANALYSIS_SAMPLE_RATE_HZ as usize;
        let mut sig = Vec::new();
        // 1500ms tone
        sig.extend(make_burst_signal(1500, 0, 1));
        // 300ms silence + 30ms burst + 300ms silence + 30ms burst + 300ms silence
        sig.resize(sig.len() + (sr * 300) / 1000, 0.0);
        sig.extend(make_burst_signal(30, 0, 1));
        sig.resize(sig.len() + (sr * 300) / 1000, 0.0);
        sig.extend(make_burst_signal(30, 0, 1));
        sig.resize(sig.len() + (sr * 300) / 1000, 0.0);
        // 1500ms tone
        sig.extend(make_burst_signal(1500, 0, 1));

        let p1 = SegmentationParams {
            min_pause_ms: 900,
            allowed_noise_bursts: 1,
            ..SegmentationParams::standard()
        };
        assert_eq!(auto_segment(&sig, p1, None).len(), 1);

        let p2 = SegmentationParams {
            min_pause_ms: 900,
            allowed_noise_bursts: 2,
            ..SegmentationParams::standard()
        };
        assert_eq!(auto_segment(&sig, p2, None).len(), 2);
    }

    #[test]
    fn at_seg_004_merges_short_first_segment() {
        let sr = ANALYSIS_SAMPLE_RATE_HZ as usize;
        let mut sig = Vec::new();
        sig.extend(make_burst_signal(400, 0, 1));
        sig.resize(sig.len() + (sr * 600) / 1000, 0.0);
        sig.extend(make_burst_signal(2200, 0, 1));

        let segs = auto_segment(&sig, SegmentationParams::standard(), None);
        assert_eq!(segs.len(), 1);
    }

    #[test]
    fn at_seg_005_extreme_bounds_do_not_panic() {
        let sig = make_burst_signal(1000, 500, 2);
        let extreme_low = SegmentationParams {
            noise_threshold: 500,
            min_pause_ms: 10,
            min_segment_ms: 150,
            allowed_noise_bursts: 0,
            trim_silence: true,
        };
        let extreme_high = SegmentationParams {
            noise_threshold: 15_000,
            min_pause_ms: 6000,
            min_segment_ms: 20_000,
            allowed_noise_bursts: 20,
            trim_silence: false,
        };
        let _ = auto_segment(&sig, extreme_low, None);
        let _ = auto_segment(&sig, extreme_high, None);
    }

    #[test]
    fn yin_f0_detects_220hz_sine() {
        let sr = 16_000_u32;
        let frame: Vec<f32> = (0..640)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let t = (i as f32) / (sr as f32);
                0.5 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
            })
            .collect();
        let hz = yin_f0(&frame, sr, 70.0, 450.0);
        assert!(hz.is_some_and(|f| (f - 220.0).abs() < 3.0));
    }

    proptest! {
        #[test]
        fn at_seg_012_proptest_output_satisfies_segment_list_invariants(
            samples in proptest::collection::vec(-1.0_f32..=1.0_f32, 1600..16000),
            noise_threshold in 500_u16..=15_000,
            min_pause_ms in 10_u32..=6_000,
            min_segment_ms in 150_u32..=20_000,
            allowed_noise_bursts in 0_u32..=20,
            trim_silence in any::<bool>(),
        ) {
            let params = SegmentationParams {
                noise_threshold,
                min_pause_ms,
                min_segment_ms,
                allowed_noise_bursts,
                trim_silence,
            };
            let intervals = auto_segment(&samples, params, None);
            let dur_ms = Ms(i64::try_from((samples.len() as u64 * 1000) / u64::from(ANALYSIS_SAMPLE_RATE_HZ)).unwrap_or(0));
            let mut ids = SeqIdSource::new(1);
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
            let list = SegmentList::new(segs, dur_ms);
            prop_assert!(list.is_ok());
        }
    }
}
