//! Real-time audio playback/recording, transport, and PCM cache for `EchoLoop`.

pub mod cpal_out;
pub mod decoder;
pub mod error;
pub mod pcm_cache;
pub mod recorder;
pub mod transport;

pub use cpal_out::CpalOutput;
pub use recorder::CpalRecorder;

pub use decoder::{decode_to_pcm_cache, DecodedMediaInfo};
pub use error::EngineError;
pub use pcm_cache::{
    compute_quick_hash, PcmCacheManager, PcmCacheReader, PcmCacheWriter, PcmHeader,
    DEFAULT_PCM_CACHE_MAX_BYTES,
};
pub use transport::{
    MemoryPcmSource, OfflineRenderer, PcmSource, RenderKernel, TransportCmd, TransportEvent,
    TransportTelemetry,
};

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::f32::consts::PI;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn decodes_wav_to_mmap_pcm_cache_and_reads_frames() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let wav_path = dir.path().join("tone.wav");
        let cache_dir = dir.path().join("cache/pcm");

        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&wav_path, spec)?;
        for i in 0..4410_usize {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let s = ((2.0 * PI * 440.0 * (i as f32) / 44_100.0).sin() * 16_000.0) as i16;
            writer.write_sample(s)?;
        }
        writer.finalize()?;

        let info = decode_to_pcm_cache(&wav_path, &cache_dir, 1, None)?;
        assert!(!info.used_ffmpeg_fallback);
        assert_eq!(info.sample_rate, 44_100);
        assert_eq!(info.channels, 1);
        assert_eq!(info.total_frames, 4410);

        let reader = PcmCacheReader::open(&info.pcm_path)?;
        assert!(reader.header().complete);
        let mut buf = vec![0_i16; 128];
        let read = reader.read_frames(100, &mut buf);
        assert_eq!(read, 128);
        assert!(buf.iter().any(|&s| s != 0));
        Ok(())
    }

    // T-101b / PLY-001: cache hits must leave the published file in place.
    #[test]
    fn reuse_valid_pcm_and_rebuild_damaged_or_stale_files() -> Result<(), Box<dyn std::error::Error>>
    {
        use std::io::{Seek, SeekFrom, Write};
        use std::time::SystemTime;
        let dir = tempdir()?;
        let wav = dir.path().join("lesson.wav");
        let cache = dir.path().join("pcm");
        let mut writer = WavWriter::create(
            &wav,
            WavSpec {
                channels: 1,
                sample_rate: 44100,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            },
        )?;
        for _ in 0..100_000 {
            writer.write_sample(100_i16)?;
        }
        writer.finalize()?;
        let open = || decode_to_pcm_cache(&wav, &cache, 1, None);
        let initial = open()?;
        let path = &initial.pcm_path;
        let valid = fs::read(path)?;
        fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(SystemTime::UNIX_EPOCH)?;
        let stamp = fs::metadata(path)?.modified()?;
        assert_eq!(initial, open()?);
        assert_eq!(
            fs::metadata(path)?.modified()?,
            stamp,
            "cache rewritten on hit"
        );

        for offset in [0, 8, 14, 16, 32, 1000] {
            let mut broken = valid.clone();
            broken[offset] ^= 1;
            fs::write(path, broken)?;
            open()?;
            assert!(
                fs::read(path)? == valid,
                "failed to rebuild at offset {offset}"
            );
        }
        fs::write(path, &valid[..valid.len() - 1])?;
        open()?;
        assert!(fs::read(path)? == valid);

        // Change only the middle, keeping the quick hash, size and timestamp intact.
        let mut src = fs::File::options().write(true).open(&wav)?;
        let modified = src.metadata()?.modified()?;
        src.seek(SeekFrom::Start(100_000))?;
        src.write_all(&200_i16.to_le_bytes())?;
        src.set_modified(modified)?;
        drop(src);
        assert_eq!(initial.quick_hash, open()?.quick_hash);
        assert!(fs::read(path)?[64..] != valid[64..]);
        Ok(())
    }

    // PLY-001: a decoder must never truncate the file held by an active reader.
    #[test]
    fn reopening_media_preserves_previous_pcm_generation() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempdir()?;
        let wav = dir.path().join("lesson.wav");
        let cache = dir.path().join("pcm");
        let mut writer = WavWriter::create(
            &wav,
            WavSpec {
                channels: 1,
                sample_rate: 44100,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            },
        )?;
        for sample in 0_i16..2048 {
            writer.write_sample(sample)?;
        }
        writer.finalize()?;

        let mono = decode_to_pcm_cache(&wav, &cache, 1, None)?;
        let previous = dir.path().join("playing.pcm");
        fs::hard_link(&mono.pcm_path, &previous)?;
        let before = fs::read(&previous)?;
        let stereo = decode_to_pcm_cache(&wav, &cache, 2, None)?;
        assert_eq!(PcmCacheReader::open(&stereo.pcm_path)?.header().channels, 2);
        assert!(
            fs::read(previous)? == before,
            "active PCM file was rewritten"
        );
        assert_eq!(fs::read_dir(cache)?.count(), 1);
        Ok(())
    }

    #[test]
    fn decode_failure_includes_format_name() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let bad_path = dir.path().join("broken.wma");
        fs::write(&bad_path, b"not a real wma file")?;
        let cache_dir = dir.path().join("cache/pcm");

        let err = decode_to_pcm_cache(
            &bad_path,
            &cache_dir,
            1,
            Some(std::path::Path::new("nonexistent-ffmpeg-bin")),
        );
        assert!(matches!(
            err,
            Err(EngineError::DecodeFailed { ref format, .. }) if format == "WMA"
        ));
        assert_eq!(fs::read_dir(cache_dir)?.count(), 0);
        Ok(())
    }

    #[test]
    fn lru_eviction_skips_in_use_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let cache_dir = dir.path().join("pcm");
        fs::create_dir_all(&cache_dir)?;

        let p1 = cache_dir.join("aaa.pcm");
        let p2 = cache_dir.join("bbb.pcm");
        fs::write(&p1, vec![1_u8; 100])?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&p2, vec![2_u8; 100])?;

        let mut mgr = PcmCacheManager::new(&cache_dir, 120);
        mgr.mark_in_use("aaa");
        let evicted = mgr.evict_lru()?;
        assert_eq!(evicted, 100);
        assert!(p1.exists());
        assert!(!p2.exists());
        Ok(())
    }

    #[test]
    fn offline_renderer_sample_accurate_range_and_soft_limit() {
        let sr = 44_100_u32;
        let samples = vec![16_384_i16; 44_100]; // 1.0s constant 0.5 amplitude
        let src = std::sync::Arc::new(MemoryPcmSource::new(sr, 1, samples));
        let mut renderer = OfflineRenderer::new(src, 256);

        assert!(renderer.send(TransportCmd::PlayRange {
            from_frame: 1000,
            to_frame: Some(2000),
            rate: 1.0,
            volume: 2.0,
            token: 42,
        }));

        let out = renderer.render(1500, 256);
        // Rendered exactly 1000 frames (0..1000), remaining 500 frames silent.
        assert!(out[500].abs() > 0.1 && out[500].abs() <= 1.0);
        assert!((out[1100] - 0.0).abs() < f32::EPSILON);
        // Fade-in starts at 0.0 on first frame.
        assert!((out[0] - 0.0).abs() < f32::EPSILON);

        let events = renderer.drain_events();
        assert_eq!(events, vec![TransportEvent::RangeFinished { token: 42 }]);
    }
}
