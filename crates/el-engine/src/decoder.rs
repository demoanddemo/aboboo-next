//! Audio decoding via `symphonia` with `FFmpeg` sidecar fallback (`PLY-001`).

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::error::EngineError;
use crate::pcm_cache::{compute_quick_hash, source_digest, PcmCacheReader, PcmCacheWriter};

/// Maximum PCM cache sample rate (`ARCH §4`).
const MAX_CACHE_SAMPLE_RATE: u32 = 48_000;

/// Metadata returned after decoding media into the PCM cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedMediaInfo {
    /// Quick hash identifying the source media file.
    pub quick_hash: String,
    /// Path to the generated `.pcm` cache file.
    pub pcm_path: PathBuf,
    /// Output sample rate in Hz.
    pub sample_rate: u32,
    /// Output channel count.
    pub channels: u16,
    /// Total decoded frames.
    pub total_frames: u64,
    /// Whether `FFmpeg` sidecar fallback was used.
    pub used_ffmpeg_fallback: bool,
}

/// Decodes `media_path` into `<cache_dir>/<quick_hash>.pcm` using `symphonia` first
/// and falling back to the `ffmpeg` sidecar binary on unsupported formats (`PLY-001`).
///
/// # Errors
///
/// Returns [`EngineError::DecodeFailed`] if both `symphonia` and `ffmpeg` fail.
pub fn decode_to_pcm_cache(
    media_path: &Path,
    cache_dir: &Path,
    target_channels: u16,
    ffmpeg_bin: Option<&Path>,
) -> Result<DecodedMediaInfo, EngineError> {
    let original = std::fs::metadata(media_path)?;
    let quick_hash = compute_quick_hash(media_path)?;
    let pcm_path = cache_dir.join(format!("{quick_hash}.pcm"));
    let channels = target_channels.clamp(1, 2);

    // A workspace quick hash samples only the ends. Never reuse it alone as
    // evidence that the middle of the recording is unchanged.
    let source = source_digest(media_path)?;
    let check_source = || -> Result<(), EngineError> {
        let current = std::fs::metadata(media_path)?;
        if current.len() != original.len() || current.modified().ok() != original.modified().ok() {
            return Err(std::io::Error::other("media changed while opening").into());
        }
        Ok(())
    };
    if let Ok(reader) = PcmCacheReader::open(&pcm_path) {
        if let Some(used_ffmpeg_fallback) = reader.cached_decoder(&source, channels) {
            check_source()?;
            let header = reader.header();
            return Ok(DecodedMediaInfo {
                quick_hash,
                pcm_path,
                sample_rate: header.sample_rate,
                channels,
                total_frames: header.written_frames,
                used_ffmpeg_fallback,
            });
        }
    }

    // PLY-001: active audio streams may still map the last published file.
    // Both decoders truncate their destination, so only give them a private path.
    std::fs::create_dir_all(cache_dir)?;
    let staging = tempfile::NamedTempFile::new_in(cache_dir)?.into_temp_path();
    let (sample_rate, total_frames, used_ffmpeg_fallback) =
        match decode_with_symphonia(media_path, &staging, channels) {
            Ok((rate, frames)) => (rate, frames, false),
            Err(symphonia_err) => {
                let ffmpeg_exe = ffmpeg_bin.unwrap_or_else(|| Path::new("ffmpeg"));
                let (rate, frames) = decode_with_ffmpeg(media_path, &staging, channels, ffmpeg_exe)
                    .map_err(|ffmpeg_err| EngineError::DecodeFailed {
                        path: media_path.to_path_buf(),
                        format: media_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("unknown")
                            .to_ascii_uppercase(),
                        symphonia_err,
                        ffmpeg_err,
                    })?;
                (rate, frames, true)
            }
        };
    PcmCacheReader::seal(&staging, &source, used_ffmpeg_fallback)?;
    check_source()?;
    staging.persist(&pcm_path).map_err(|err| err.error)?;
    Ok(DecodedMediaInfo {
        quick_hash,
        pcm_path,
        sample_rate,
        channels,
        total_frames,
        used_ffmpeg_fallback,
    })
}

fn decode_with_symphonia(
    media_path: &Path,
    pcm_path: &Path,
    target_channels: u16,
) -> Result<(u32, u64), String> {
    let file = File::open(media_path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());

    let mut hint = Hint::new();
    if let Some(ext) = media_path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "no supported audio track found".to_string())?;

    let track_id = track.id;
    let src_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| "missing sample rate".to_string())?;
    let out_rate = src_rate.min(MAX_CACHE_SAMPLE_RATE);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;

    let mut writer =
        PcmCacheWriter::create(pcm_path, out_rate, target_channels).map_err(|e| e.to_string())?;
    let mut sample_buf: Option<SampleBuffer<i16>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(pkt) => pkt,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(err.to_string()),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let audio_buf = decoder.decode(&packet).map_err(|e| e.to_string())?;
        let spec = *audio_buf.spec();
        let src_channels = spec.channels.count().max(1);

        let buf = sample_buf
            .get_or_insert_with(|| SampleBuffer::<i16>::new(audio_buf.capacity() as u64, spec));
        buf.copy_interleaved_ref(audio_buf);

        let converted = remix_channels(buf.samples(), src_channels, usize::from(target_channels));
        writer.write_frames(&converted).map_err(|e| e.to_string())?;
    }

    let total_frames = writer.written_frames();
    writer.finish().map_err(|e| e.to_string())?;
    Ok((out_rate, total_frames))
}

fn remix_channels(input: &[i16], src_ch: usize, dst_ch: usize) -> Vec<i16> {
    if src_ch == dst_ch {
        return input.to_vec();
    }
    let frames = input.len() / src_ch;
    let mut out = Vec::with_capacity(frames * dst_ch);
    for frame in input.chunks_exact(src_ch) {
        if dst_ch == 1 {
            let sum: i32 = frame.iter().map(|&s| i32::from(s)).sum();
            let avg = sum / i32::try_from(src_ch).unwrap_or(1);
            #[allow(clippy::cast_possible_truncation)]
            out.push(avg.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
        } else {
            let l = frame[0];
            let r = if src_ch > 1 { frame[1] } else { frame[0] };
            out.push(l);
            out.push(r);
        }
    }
    out
}

fn decode_with_ffmpeg(
    media_path: &Path,
    pcm_path: &Path,
    target_channels: u16,
    ffmpeg_exe: &Path,
) -> Result<(u32, u64), String> {
    let out_rate = 44_100_u32;
    let mut child = Command::new(ffmpeg_exe)
        .args(["-v", "error", "-i"])
        .arg(media_path)
        .args([
            "-vn",
            "-ac",
            &target_channels.to_string(),
            "-ar",
            &out_rate.to_string(),
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn {}: {e}", ffmpeg_exe.display()))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "ffmpeg stdout unavailable".to_string())?;

    let mut writer =
        PcmCacheWriter::create(pcm_path, out_rate, target_channels).map_err(|e| e.to_string())?;
    let mut byte_buf = [0_u8; 8192];
    let mut leftover: Option<u8> = None;

    loop {
        let n = stdout.read(&mut byte_buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let mut samples = Vec::with_capacity(n.div_ceil(2));
        let mut idx = 0;
        if let Some(prev) = leftover.take() {
            samples.push(i16::from_le_bytes([prev, byte_buf[0]]));
            idx = 1;
        }
        while idx + 1 < n {
            samples.push(i16::from_le_bytes([byte_buf[idx], byte_buf[idx + 1]]));
            idx += 2;
        }
        if idx < n {
            leftover = Some(byte_buf[idx]);
        }
        writer.write_frames(&samples).map_err(|e| e.to_string())?;
    }

    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg exited with {}: {stderr}", output.status));
    }

    let total_frames = writer.written_frames();
    writer.finish().map_err(|e| e.to_string())?;
    Ok((out_rate, total_frames))
}
