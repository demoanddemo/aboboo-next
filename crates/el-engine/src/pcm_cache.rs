//! Memory-mapped PCM cache with streaming writes and LRU eviction (`ARCH §4`).

#![allow(unsafe_code)]

use memmap2::Mmap;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::EngineError;

const MAGIC: &[u8; 8] = b"ELPCM001";
const HEADER_LEN: usize = 64;
const QUICK_HASH_CHUNK: usize = 64 * 1024;

/// Default maximum PCM cache size (5 GiB, `ARCH §4`).
pub const DEFAULT_PCM_CACHE_MAX_BYTES: u64 = 5 * 1024 * 1024 * 1024;

/// Header metadata stored at the start of each `.pcm` cache file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmHeader {
    /// Sample rate in Hz (capped at 48,000 Hz).
    pub sample_rate: u32,
    /// Channel count (1 = mono, 2 = stereo).
    pub channels: u16,
    /// Number of `i16` frames currently written to disk.
    pub written_frames: u64,
    /// Whether decoding completed without truncation.
    pub complete: bool,
}

impl PcmHeader {
    fn encode(&self) -> [u8; HEADER_LEN] {
        let mut buf = [0_u8; HEADER_LEN];
        buf[0..8].copy_from_slice(MAGIC);
        buf[8..12].copy_from_slice(&self.sample_rate.to_le_bytes());
        buf[12..14].copy_from_slice(&self.channels.to_le_bytes());
        buf[14] = u8::from(self.complete);
        buf[16..24].copy_from_slice(&self.written_frames.to_le_bytes());
        buf
    }

    fn decode(buf: &[u8], path: &Path) -> Result<Self, EngineError> {
        if buf.len() < HEADER_LEN || &buf[0..8] != MAGIC {
            return Err(EngineError::InvalidPcmCache {
                path: path.to_path_buf(),
                reason: "missing or invalid ELPCM001 header".to_string(),
            });
        }
        let sample_rate = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
        let channels = u16::from_le_bytes([buf[12], buf[13]]);
        if sample_rate == 0 || channels == 0 {
            return Err(EngineError::InvalidPcmCache {
                path: path.to_path_buf(),
                reason: "zero sample_rate or channels".to_string(),
            });
        }
        let complete = buf[14] != 0;
        let written_frames = u64::from_le_bytes([
            buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
        ]);
        Ok(Self {
            sample_rate,
            channels,
            written_frames,
            complete,
        })
    }
}

/// Computes a fast `quickHash` from file size + first 64 KiB + last 64 KiB (`ARCH §4`).
///
/// # Errors
///
/// Returns [`EngineError::Io`] if the file cannot be opened or read.
pub fn compute_quick_hash(path: &Path) -> Result<String, EngineError> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hasher = Sha256::new();
    hasher.update(size.to_le_bytes());

    let mut buf = vec![0_u8; QUICK_HASH_CHUNK];
    let n1 = file.read(&mut buf)?;
    hasher.update(&buf[..n1]);

    if size > u64::try_from(QUICK_HASH_CHUNK).unwrap_or(u64::MAX) {
        let tail_offset = size.saturating_sub(u64::try_from(QUICK_HASH_CHUNK).unwrap_or(0));
        file.seek(SeekFrom::Start(tail_offset))?;
        let n2 = file.read(&mut buf)?;
        hasher.update(&buf[..n2]);
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

// T-101b: keep the existing 64-byte header and sample offsets. Bytes 24..32
// store a version and decoder flag, 32..64 bind this file to the entire source.
const CACHE_VERSION: &[u8; 7] = b"ELHIT01";

pub(crate) fn source_digest(path: &Path) -> Result<[u8; 32], EngineError> {
    let mut file = File::open(path)?;
    let mut buf = vec![0; 256 * 1024];
    let mut hash = Sha256::new();
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().into())
}

/// Streaming writer for a `.pcm` cache file.
pub struct PcmCacheWriter {
    file: File,
    path: PathBuf,
    header: PcmHeader,
}

impl PcmCacheWriter {
    /// Creates or truncates a `.pcm` cache file and writes its initial header.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Io`] if creating the directory or file fails.
    pub fn create(path: &Path, sample_rate: u32, channels: u16) -> Result<Self, EngineError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(path)?;

        let header = PcmHeader {
            sample_rate,
            channels,
            written_frames: 0,
            complete: false,
        };
        file.write_all(&header.encode())?;
        file.flush()?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            header,
        })
    }

    /// Appends interleaved `i16` frames and updates `written_frames` in the header.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Io`] if writing or seeking fails.
    pub fn write_frames(&mut self, samples: &[i16]) -> Result<(), EngineError> {
        let ch = usize::from(self.header.channels.max(1));
        let frames = u64::try_from(samples.len() / ch).unwrap_or(0);
        if frames == 0 {
            return Ok(());
        }

        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        self.file.seek(SeekFrom::End(0))?;
        self.file.write_all(&bytes)?;

        self.header.written_frames = self.header.written_frames.saturating_add(frames);
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&self.header.encode())?;
        self.file.flush()?;
        Ok(())
    }

    /// Marks the cache file as complete and flushes to disk.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Io`] if updating the header fails.
    pub fn finish(mut self) -> Result<PathBuf, EngineError> {
        self.header.complete = true;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&self.header.encode())?;
        self.file.flush()?;
        Ok(self.path)
    }

    /// Returns the number of frames written so far.
    pub const fn written_frames(&self) -> u64 {
        self.header.written_frames
    }
}

/// Memory-mapped read-only view of a `.pcm` cache file.
pub struct PcmCacheReader {
    mmap: Mmap,
    header: PcmHeader,
}

impl PcmCacheReader {
    /// Opens an existing `.pcm` cache file via `mmap`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the file cannot be opened, mapped, or has an invalid header.
    pub fn open(path: &Path) -> Result<Self, EngineError> {
        let file = File::open(path)?;
        // SAFETY: The file is opened read-only and bounds are checked against `mmap.len()`
        // and `header.written_frames` before any slice indexing.
        let mmap = unsafe { Mmap::map(&file)? };
        let header = PcmHeader::decode(&mmap, path)?;
        Ok(Self { mmap, header })
    }

    fn fingerprint(&self, source: &[u8; 32], fallback: u8) -> [u8; 32] {
        Sha256::new()
            .chain_update(CACHE_VERSION)
            .chain_update([fallback])
            .chain_update(source)
            .chain_update(&self.mmap[..24])
            .chain_update(&self.mmap[HEADER_LEN..])
            .finalize()
            .into()
    }

    // Only the private staging file may be sealed. Drop its mapping before writing.
    pub(crate) fn seal(path: &Path, source: &[u8; 32], fallback: bool) -> Result<(), EngineError> {
        let flag = u8::from(fallback);
        let digest = Self::open(path)?.fingerprint(source, flag);
        let mut file = OpenOptions::new().write(true).open(path)?;
        file.seek(SeekFrom::Start(24))?;
        file.write_all(CACHE_VERSION)?;
        file.write_all(&[flag])?;
        file.write_all(&digest)?;
        Ok(())
    }

    pub(crate) fn cached_decoder(&self, source: &[u8; 32], channels: u16) -> Option<bool> {
        let header = self.header;
        let bytes = usize::try_from(header.written_frames)
            .ok()?
            .checked_mul(usize::from(channels) * 2)?
            .checked_add(HEADER_LEN)?;
        let flag = self.mmap[31];
        if !header.complete
            || header.channels != channels
            || header.written_frames == 0
            || bytes != self.mmap.len()
            || &self.mmap[24..31] != CACHE_VERSION
            || flag > 1
            || self.mmap[32..64] != self.fingerprint(source, flag)
        {
            return None;
        }
        Some(flag == 1)
    }

    /// Binds derived data (such as waveform peaks) to this exact PCM generation.
    pub fn derived_digest(&self, payload: &[u8]) -> [u8; 32] {
        Sha256::new()
            .chain_update(&self.mmap[32..64])
            .chain_update(payload)
            .finalize()
            .into()
    }

    /// Returns the parsed PCM header.
    pub const fn header(&self) -> PcmHeader {
        self.header
    }

    /// Reads up to `out.len() / channels` frames starting at `start_frame` into `out`.
    /// Returns the number of frames actually copied.
    pub fn read_frames(&self, start_frame: u64, out: &mut [i16]) -> usize {
        let ch = usize::from(self.header.channels);
        let max_frames = self.available_frames();
        if start_frame >= max_frames || ch == 0 {
            return 0;
        }
        let req_frames = out.len() / ch;
        let avail = usize::try_from(max_frames - start_frame).unwrap_or(usize::MAX);
        let to_copy = req_frames.min(avail);
        let start_byte = HEADER_LEN
            + usize::try_from(start_frame).unwrap_or(usize::MAX) * ch * std::mem::size_of::<i16>();

        for (i, slot) in out.iter_mut().enumerate().take(to_copy * ch) {
            let offset = start_byte + i * 2;
            if offset + 2 > self.mmap.len() {
                return i / ch;
            }
            *slot = i16::from_le_bytes([self.mmap[offset], self.mmap[offset + 1]]);
        }
        to_copy
    }

    fn available_frames(&self) -> u64 {
        let byte_len = self.mmap.len().saturating_sub(HEADER_LEN);
        let frame_bytes = usize::from(self.header.channels) * 2;
        if frame_bytes == 0 {
            return 0;
        }
        let file_frames = u64::try_from(byte_len / frame_bytes).unwrap_or(0);
        file_frames.min(self.header.written_frames)
    }
}

/// Manages `cache/pcm/` directory quota and LRU eviction (`ARCH §4`).
#[derive(Debug, Clone)]
pub struct PcmCacheManager {
    cache_dir: PathBuf,
    max_bytes: u64,
    in_use: HashSet<String>,
}

impl PcmCacheManager {
    /// Creates a manager for `cache_dir` with `max_bytes` quota.
    pub fn new(cache_dir: impl Into<PathBuf>, max_bytes: u64) -> Self {
        Self {
            cache_dir: cache_dir.into(),
            max_bytes,
            in_use: HashSet::new(),
        }
    }

    /// Returns the `.pcm` file path for a given `quick_hash`.
    pub fn pcm_path(&self, quick_hash: &str) -> PathBuf {
        self.cache_dir.join(format!("{quick_hash}.pcm"))
    }

    /// Marks `quick_hash` as actively used so LRU eviction will skip it.
    pub fn mark_in_use(&mut self, quick_hash: &str) {
        self.in_use.insert(quick_hash.to_string());
    }

    /// Releases `quick_hash` from the active set.
    pub fn release(&mut self, quick_hash: &str) {
        self.in_use.remove(quick_hash);
    }

    /// Evicts oldest non-in-use `.pcm` files until total size `<= max_bytes`.
    /// Returns the number of evicted bytes.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Io`] if reading directory entries or removing files fails.
    pub fn evict_lru(&self) -> Result<u64, EngineError> {
        if !self.cache_dir.exists() {
            return Ok(0);
        }

        let mut entries: Vec<(PathBuf, String, u64, SystemTime)> = Vec::new();
        let mut total_bytes = 0_u64;

        for entry in fs::read_dir(&self.cache_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("pcm") {
                continue;
            }
            let meta = entry.metadata()?;
            let len = meta.len();
            total_bytes = total_bytes.saturating_add(len);
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            entries.push((path, stem, len, modified));
        }

        if total_bytes <= self.max_bytes {
            return Ok(0);
        }

        entries.sort_by_key(|e| e.3);
        let mut evicted = 0_u64;

        for (path, stem, len, _) in entries {
            if total_bytes <= self.max_bytes {
                break;
            }
            if self.in_use.contains(&stem) {
                continue;
            }
            fs::remove_file(&path)?;
            total_bytes = total_bytes.saturating_sub(len);
            evicted = evicted.saturating_add(len);
        }

        Ok(evicted)
    }
}
