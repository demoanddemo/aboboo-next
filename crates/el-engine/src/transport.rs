//! Lock-free sample-accurate transport and offline/real-time render kernel (`PLY-003`–`PLY-006`).

use el_ffi_stretch::TimeStretcher;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::pcm_cache::PcmCacheReader;

/// 5 ms edge fade duration (`PLY-004`).
const EDGE_FADE_MS: u64 = 5;

/// Read-only PCM source queried by the render kernel.
pub trait PcmSource: Send + Sync {
    /// Sample rate in Hz.
    fn sample_rate(&self) -> u32;
    /// Channel count (`1` or `2`).
    fn channels(&self) -> u16;
    /// Total available frames.
    fn total_frames(&self) -> u64;
    /// Copies up to `out.len() / channels` interleaved `i16` frames starting at `start_frame`.
    fn read_frames(&self, start_frame: u64, out: &mut [i16]) -> usize;
}

impl PcmSource for PcmCacheReader {
    fn sample_rate(&self) -> u32 {
        self.header().sample_rate
    }

    fn channels(&self) -> u16 {
        self.header().channels
    }

    fn total_frames(&self) -> u64 {
        self.header().written_frames
    }

    fn read_frames(&self, start_frame: u64, out: &mut [i16]) -> usize {
        Self::read_frames(self, start_frame, out)
    }
}

/// In-memory PCM source for offline rendering and unit tests.
#[derive(Debug, Clone)]
pub struct MemoryPcmSource {
    sample_rate: u32,
    channels: u16,
    samples: Vec<i16>,
}

impl MemoryPcmSource {
    /// Creates an in-memory PCM source from interleaved `i16` samples.
    pub fn new(sample_rate: u32, channels: u16, samples: Vec<i16>) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            channels: channels.max(1),
            samples,
        }
    }
}

impl PcmSource for MemoryPcmSource {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn total_frames(&self) -> u64 {
        let ch = usize::from(self.channels);
        u64::try_from(self.samples.len() / ch).unwrap_or(0)
    }

    fn read_frames(&self, start_frame: u64, out: &mut [i16]) -> usize {
        let ch = usize::from(self.channels);
        let total = self.total_frames();
        if start_frame >= total || ch == 0 {
            return 0;
        }
        let req_frames = out.len() / ch;
        let avail = usize::try_from(total - start_frame).unwrap_or(usize::MAX);
        let to_copy = req_frames.min(avail);
        let start_idx = usize::try_from(start_frame).unwrap_or(usize::MAX) * ch;
        let count = to_copy * ch;
        out[..count].copy_from_slice(&self.samples[start_idx..start_idx + count]);
        to_copy
    }
}

/// Lock-free commands sent to the audio render thread.
#[derive(Debug, Clone, PartialEq)]
pub enum TransportCmd {
    /// Play `[from_frame, to_frame)` (or to EOF if `None`).
    PlayRange {
        /// Inclusive start frame.
        from_frame: u64,
        /// Exclusive end frame.
        to_frame: Option<u64>,
        /// Speed multiplier (`0.3..=3.0`).
        rate: f32,
        /// Volume multiplier (`0.0..=2.0`).
        volume: f32,
        /// Command token echoed in [`TransportEvent::RangeFinished`].
        token: u64,
    },
    /// SEG-024: audition 300 ms without changing the active repeat range.
    Audition {
        /// Boundary in source frames.
        center: u64,
        /// User volume.
        volume: f32,
    },
    /// Pause playback.
    Pause,
    /// Resume paused playback.
    Resume,
    /// Stop playback and clear active range.
    Stop,
    /// Seek playhead without starting playback.
    Seek {
        /// Target frame index.
        frame: u64,
    },
    /// Update playback speed (`0.3..=3.0`).
    SetRate(f32),
    /// Update volume (`0.0..=2.0`).
    SetVolume(f32),
}

/// Events emitted by the render kernel back to the controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportEvent {
    /// Emitted on the exact block where `to_frame` (or EOF) is reached.
    RangeFinished {
        /// Token of the completed `PlayRange`.
        token: u64,
    },
}

/// Shared atomic telemetry readable from UI/controller threads without locking.
#[derive(Debug, Default)]
pub struct TransportTelemetry {
    /// Current playhead frame index.
    pub position_frame: AtomicU64,
    /// Whether the transport is currently playing.
    pub is_playing: AtomicBool,
}

struct Audition {
    start: u64,
    end: u64,
    // Source position relative to start, in units of 1/device_sample_rate frames.
    phase: u64,
    volume: f32,
}

/// Zero-allocation audio callback kernel (`CODING-RUST §4`).
pub struct RenderKernel {
    source: Arc<dyn PcmSource>,
    cmd_rx: Consumer<TransportCmd>,
    evt_tx: Producer<TransportEvent>,
    telemetry: Arc<TransportTelemetry>,
    scratch_i16: Vec<i16>,
    stretch_in: Vec<Vec<f32>>,
    stretch_out: Vec<Vec<f32>>,
    stretchers: Vec<TimeStretcher>,
    device_sample_rate: u32,
    playing: bool,
    cur_frame: u64,
    frac_pos: f64,
    range_start: u64,
    range_end: u64,
    active_token: u64,
    rate: f32,
    volume: f32,
    fade_frames: u64,
    audition: Option<Audition>,
}

impl RenderKernel {
    /// Creates a pre-allocated render kernel for `source` targeting `device_sample_rate` Hz.
    pub fn new(
        source: Arc<dyn PcmSource>,
        cmd_rx: Consumer<TransportCmd>,
        evt_tx: Producer<TransportEvent>,
        telemetry: Arc<TransportTelemetry>,
        max_block_frames: usize,
        device_sample_rate: u32,
    ) -> Self {
        let ch = usize::from(source.channels().max(1));
        let sr = u64::from(source.sample_rate().max(1));
        let dev_sr = device_sample_rate.max(1);
        let fade_frames = (sr * EDGE_FADE_MS) / 1000;
        let block = max_block_frames.max(256);
        let stretch_ch = ch.min(2);
        Self {
            source,
            cmd_rx,
            evt_tx,
            telemetry,
            scratch_i16: vec![0_i16; block * ch * 4],
            stretch_in: (0..stretch_ch).map(|_| vec![0.0_f32; block * 4]).collect(),
            stretch_out: (0..stretch_ch).map(|_| vec![0.0_f32; block]).collect(),
            stretchers: (0..stretch_ch)
                .map(|_| TimeStretcher::new(dev_sr))
                .collect(),
            device_sample_rate: dev_sr,
            playing: false,
            cur_frame: 0,
            frac_pos: 0.0,
            range_start: 0,
            range_end: 0,
            active_token: 0,
            rate: 1.0,
            volume: 1.0,
            fade_frames,
            audition: None,
        }
    }

    /// Processes a single output audio block (`out.len() = frames * out_channels`) without allocating.
    pub fn process_block(&mut self, out: &mut [f32], out_channels: usize) {
        self.drain_commands();

        out.fill(0.0);
        if out_channels > 0 && self.audition.is_some() {
            self.render_audition(out, out_channels);
            return;
        }
        if !self.playing || out_channels == 0 {
            self.telemetry.is_playing.store(false, Ordering::Relaxed);
            return;
        }

        let total_out_frames = out.len() / out_channels;
        let src_ch = usize::from(self.source.channels().max(1));
        let src_sr = f64::from(self.source.sample_rate().max(1));
        let dev_sr = f64::from(self.device_sample_rate.max(1));
        let step_sr = src_sr / dev_sr;

        if (self.rate - 1.0).abs() < 1e-4 {
            if (step_sr - 1.0).abs() < 1e-6 {
                let remaining_in_range = self.range_end.saturating_sub(self.cur_frame);
                let frames_to_render = total_out_frames
                    .min(usize::try_from(remaining_in_range).unwrap_or(usize::MAX))
                    .min(self.scratch_i16.len() / src_ch);

                if frames_to_render > 0 {
                    let read = self.source.read_frames(
                        self.cur_frame,
                        &mut self.scratch_i16[..frames_to_render * src_ch],
                    );

                    for f in 0..read {
                        let abs_frame = self.cur_frame + u64::try_from(f).unwrap_or(0);
                        let env = self.edge_envelope(abs_frame);
                        let gain = self.volume * env;

                        for c in 0..out_channels {
                            let src_c = c.min(src_ch - 1);
                            let raw = f32::from(self.scratch_i16[f * src_ch + src_c]) / 32_768.0;
                            out[f * out_channels + c] = soft_limit(raw * gain);
                        }
                    }

                    self.cur_frame = self
                        .cur_frame
                        .saturating_add(u64::try_from(read).unwrap_or(0));
                    #[allow(clippy::cast_precision_loss)]
                    {
                        self.frac_pos = self.cur_frame as f64;
                    }
                    self.telemetry
                        .position_frame
                        .store(self.cur_frame, Ordering::Relaxed);

                    if read < frames_to_render {
                        self.finish_range();
                        return;
                    }
                }
            } else {
                self.render_resampled(out, out_channels, src_ch, step_sr);
                if !self.playing {
                    return;
                }
            }

            if self.cur_frame >= self.range_end {
                self.finish_range();
            } else {
                self.telemetry.is_playing.store(true, Ordering::Relaxed);
            }
        } else {
            self.render_stretched(out, out_channels, src_ch, step_sr);
        }
    }

    fn feed_stretch_input(&mut self, need_out: usize, src_ch: usize, step_sr: f64) -> usize {
        if self.cur_frame >= self.range_end {
            return 0;
        }
        let stretch_ch = self.stretchers.len();
        let max_in_cap = self.stretch_in[0].len();
        let remaining_src = self.range_end.saturating_sub(self.cur_frame);
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let want_dev_frames = (((need_out as f64) * f64::from(self.rate)).ceil() as usize + 64)
            .max(512)
            .min(max_in_cap);

        if (step_sr - 1.0).abs() < 1e-6 {
            let to_read = want_dev_frames
                .min(usize::try_from(remaining_src).unwrap_or(usize::MAX))
                .min(self.scratch_i16.len() / src_ch);
            if to_read == 0 {
                return 0;
            }
            let read = self
                .source
                .read_frames(self.cur_frame, &mut self.scratch_i16[..to_read * src_ch]);
            for f in 0..read {
                let abs_frame = self.cur_frame + u64::try_from(f).unwrap_or(0);
                let env = self.edge_envelope(abs_frame);
                for c in 0..stretch_ch {
                    let src_c = c.min(src_ch - 1);
                    let raw = f32::from(self.scratch_i16[f * src_ch + src_c]) / 32_768.0;
                    self.stretch_in[c][f] = raw * env;
                }
            }
            self.cur_frame = self
                .cur_frame
                .saturating_add(u64::try_from(read).unwrap_or(0));
            #[allow(clippy::cast_precision_loss)]
            {
                self.frac_pos = self.cur_frame as f64;
            }
            return read;
        }

        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let src_span = ((want_dev_frames as f64) * step_sr).ceil() as usize + 2;
        let max_read = src_span
            .min(usize::try_from(remaining_src).unwrap_or(usize::MAX))
            .min(self.scratch_i16.len() / src_ch);
        if max_read == 0 {
            return 0;
        }
        let start_frame = self.cur_frame;
        let read = self
            .source
            .read_frames(start_frame, &mut self.scratch_i16[..max_read * src_ch]);
        let mut fed = 0_usize;
        for f in 0..want_dev_frames {
            let pos = self.frac_pos;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let abs_f0 = pos.floor().max(0.0) as u64;
            if abs_f0 >= self.range_end {
                self.cur_frame = self.range_end;
                break;
            }
            let rel_f0 = usize::try_from(abs_f0.saturating_sub(start_frame)).unwrap_or(0);
            if rel_f0 >= read {
                break;
            }
            let rel_f1 = (rel_f0 + 1).min(read - 1);
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let frac = (pos - (abs_f0 as f64)) as f32;
            let env = self.edge_envelope(abs_f0);
            for c in 0..stretch_ch {
                let src_c = c.min(src_ch - 1);
                let s0 = f32::from(self.scratch_i16[rel_f0 * src_ch + src_c]) / 32_768.0;
                let s1 = f32::from(self.scratch_i16[rel_f1 * src_ch + src_c]) / 32_768.0;
                self.stretch_in[c][f] = (s0 + (s1 - s0) * frac) * env;
            }
            fed += 1;
            self.frac_pos += step_sr;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            self.cur_frame = (self.frac_pos.floor().max(0.0) as u64).min(self.range_end);
        }
        fed
    }

    fn render_stretched(
        &mut self,
        out: &mut [f32],
        out_channels: usize,
        src_ch: usize,
        step_sr: f64,
    ) {
        let total_out_frames = out.len() / out_channels;
        if total_out_frames == 0 || self.stretchers.is_empty() {
            return;
        }
        let stretch_ch = self.stretchers.len();
        for s in &mut self.stretchers {
            s.set_rate(self.rate);
        }

        let mut written_out = 0_usize;
        let max_out_cap = self.stretch_out[0].len();

        while written_out < total_out_frames {
            let need_out = (total_out_frames - written_out).min(max_out_cap);
            let fed_frames = self.feed_stretch_input(need_out, src_ch, step_sr);

            let mut min_produced = need_out;
            for c in 0..stretch_ch {
                let n = self.stretchers[c].process(
                    &self.stretch_in[c][..fed_frames],
                    &mut self.stretch_out[c][..need_out],
                );
                min_produced = min_produced.min(n);
            }

            for f in 0..min_produced {
                for c in 0..out_channels {
                    let sc = c.min(stretch_ch - 1);
                    out[(written_out + f) * out_channels + c] =
                        soft_limit(self.stretch_out[sc][f] * self.volume);
                }
            }
            written_out += min_produced;

            if min_produced == 0 && (self.cur_frame >= self.range_end || fed_frames == 0) {
                break;
            }
        }

        self.telemetry
            .position_frame
            .store(self.cur_frame, Ordering::Relaxed);
        if self.cur_frame >= self.range_end && written_out < total_out_frames {
            self.finish_range();
        } else {
            self.telemetry.is_playing.store(true, Ordering::Relaxed);
        }
    }

    fn render_resampled(
        &mut self,
        out: &mut [f32],
        out_channels: usize,
        src_ch: usize,
        step_per_out: f64,
    ) {
        let total_out_frames = out.len() / out_channels;
        #[allow(clippy::cast_precision_loss)]
        let needed_span = ((total_out_frames as f64) * step_per_out).ceil().max(2.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let start_frame = self.frac_pos.floor().max(0.0) as u64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let max_read = (needed_span as usize + 2)
            .min(usize::try_from(self.range_end.saturating_sub(start_frame)).unwrap_or(usize::MAX))
            .min(self.scratch_i16.len() / src_ch);

        if max_read == 0 {
            return;
        }
        let read = self
            .source
            .read_frames(start_frame, &mut self.scratch_i16[..max_read * src_ch]);
        if read == 0 {
            self.finish_range();
            return;
        }

        for out_f in 0..total_out_frames {
            let pos = self.frac_pos;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let abs_f0 = pos.floor().max(0.0) as u64;
            if abs_f0 >= self.range_end {
                self.cur_frame = self.range_end;
                self.telemetry
                    .position_frame
                    .store(self.cur_frame, Ordering::Relaxed);
                self.finish_range();
                return;
            }
            let rel_f0 = usize::try_from(abs_f0.saturating_sub(start_frame)).unwrap_or(0);
            if rel_f0 >= read {
                break;
            }
            let rel_f1 = (rel_f0 + 1).min(read - 1);
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let frac = (pos - (abs_f0 as f64)) as f32;
            let env = self.edge_envelope(abs_f0);
            let gain = self.volume * env;

            for c in 0..out_channels {
                let src_c = c.min(src_ch - 1);
                let s0 = f32::from(self.scratch_i16[rel_f0 * src_ch + src_c]) / 32_768.0;
                let s1 = f32::from(self.scratch_i16[rel_f1 * src_ch + src_c]) / 32_768.0;
                let interp = s0 + (s1 - s0) * frac;
                out[out_f * out_channels + c] = soft_limit(interp * gain);
            }

            self.frac_pos += step_per_out;
        }

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            self.cur_frame = self.frac_pos.floor().max(0.0) as u64;
        }
        self.telemetry
            .position_frame
            .store(self.cur_frame, Ordering::Relaxed);
    }

    // TODO(Q-010): keep the main cursor, stretch buffers, telemetry and token intact.
    fn render_audition(&mut self, out: &mut [f32], channels: usize) {
        let Some(mut clip) = self.audition.take() else {
            return;
        };
        let sr = u64::from(self.source.sample_rate().max(1));
        let device = u64::from(self.device_sample_rate);
        let src_ch = usize::from(self.source.channels().max(1));
        let mut base = clip.start + clip.phase / device;
        let mut read = 0;
        for frame in out.chunks_exact_mut(channels) {
            let pos = clip.start + clip.phase / device;
            if pos >= clip.end {
                return;
            }
            if pos - base >= read {
                base = pos;
                let count = usize::try_from(clip.end - pos)
                    .unwrap_or(usize::MAX)
                    .min(self.scratch_i16.len() / src_ch);
                read = self
                    .source
                    .read_frames(pos, &mut self.scratch_i16[..count * src_ch])
                    as u64;
                if read == 0 {
                    return;
                }
            }
            let gain =
                clip.volume * Self::fade(self.fade_frames, clip.start, clip.end, pos) / 32768.0;
            let offset = usize::try_from(pos - base).unwrap_or(0) * src_ch;
            for (c, sample) in frame.iter_mut().enumerate() {
                *sample =
                    soft_limit(f32::from(self.scratch_i16[offset + c.min(src_ch - 1)]) * gain);
            }
            clip.phase += sr;
        }
        if clip.phase / device < clip.end - clip.start {
            self.audition = Some(clip);
        }
    }

    fn drain_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.pop() {
            if !matches!(cmd, TransportCmd::SetRate(_) | TransportCmd::SetVolume(_)) {
                self.audition = None;
            }
            match cmd {
                TransportCmd::Audition { center, volume } => {
                    let len = (u64::from(self.source.sample_rate()) * 300 / 1000)
                        .min(self.source.total_frames());
                    let start = center
                        .saturating_sub(len / 2)
                        .min(self.source.total_frames() - len);
                    self.audition = Some(Audition {
                        start,
                        end: start + len,
                        phase: 0,
                        volume: volume.clamp(0.0, 2.0),
                    });
                }
                TransportCmd::PlayRange {
                    from_frame,
                    to_frame,
                    rate,
                    volume,
                    token,
                } => {
                    let total = self.source.total_frames();
                    let start = from_frame.min(total);
                    let end = to_frame.unwrap_or(total).min(total);
                    self.range_start = start;
                    self.range_end = end.max(start);
                    self.cur_frame = start;
                    #[allow(clippy::cast_precision_loss)]
                    {
                        self.frac_pos = start as f64;
                    }
                    self.rate = rate.clamp(0.3, 3.0);
                    self.volume = volume.clamp(0.0, 2.0);
                    self.active_token = token;
                    self.playing = self.range_start < self.range_end;
                    self.telemetry
                        .position_frame
                        .store(start, Ordering::Relaxed);
                    self.telemetry
                        .is_playing
                        .store(self.playing, Ordering::Relaxed);
                    for s in &mut self.stretchers {
                        s.reset();
                    }
                }
                TransportCmd::Pause => {
                    self.playing = false;
                    self.telemetry.is_playing.store(false, Ordering::Relaxed);
                }
                TransportCmd::Resume => {
                    if self.cur_frame < self.range_end {
                        self.playing = true;
                        self.telemetry.is_playing.store(true, Ordering::Relaxed);
                    }
                }
                TransportCmd::Stop => {
                    self.playing = false;
                    self.range_end = self.cur_frame;
                    self.telemetry.is_playing.store(false, Ordering::Relaxed);
                }
                TransportCmd::Seek { frame } => {
                    self.cur_frame = frame.min(self.source.total_frames());
                    #[allow(clippy::cast_precision_loss)]
                    {
                        self.frac_pos = self.cur_frame as f64;
                    }
                    self.telemetry
                        .position_frame
                        .store(self.cur_frame, Ordering::Relaxed);
                    for s in &mut self.stretchers {
                        s.reset();
                    }
                }
                TransportCmd::SetRate(r) => {
                    self.rate = r.clamp(0.3, 3.0);
                }
                TransportCmd::SetVolume(vol) => {
                    self.volume = vol.clamp(0.0, 2.0);
                }
            }
        }
    }

    fn edge_envelope(&self, abs_frame: u64) -> f32 {
        Self::fade(
            self.fade_frames,
            self.range_start,
            self.range_end,
            abs_frame,
        )
    }

    fn fade(fade_frames: u64, start: u64, end: u64, abs_frame: u64) -> f32 {
        if fade_frames == 0 {
            return 1.0;
        }
        let fade_len = fade_frames.min(end.saturating_sub(start) / 2);
        if fade_len == 0 {
            return 1.0;
        }
        let from_start = abs_frame.saturating_sub(start);
        let to_end = end.saturating_sub(abs_frame);
        let min_dist = from_start.min(to_end);
        if min_dist >= fade_len {
            1.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            {
                (min_dist as f32) / (fade_len as f32)
            }
        }
    }

    fn finish_range(&mut self) {
        self.playing = false;
        self.telemetry.is_playing.store(false, Ordering::Relaxed);
        let _ = self.evt_tx.push(TransportEvent::RangeFinished {
            token: self.active_token,
        });
    }
}

/// Soft limiter preventing clipping above 100% volume (`PLY-003`).
#[inline]
fn soft_limit(x: f32) -> f32 {
    if x.abs() <= 0.85 {
        x
    } else {
        x.tanh()
    }
}

/// Offline audio renderer for deterministic `PLY-004` / `PLY-003` verification (`TESTING §4`).
pub struct OfflineRenderer {
    kernel: RenderKernel,
    cmd_tx: Producer<TransportCmd>,
    evt_rx: Consumer<TransportEvent>,
    channels: usize,
}

impl OfflineRenderer {
    /// Creates an offline renderer backed by `source`.
    pub fn new(source: Arc<dyn PcmSource>, block_frames: usize) -> Self {
        let (cmd_tx, cmd_rx) = RingBuffer::new(64);
        let (evt_tx, evt_rx) = RingBuffer::new(64);
        let telemetry = Arc::new(TransportTelemetry::default());
        let channels = usize::from(source.channels().max(1));
        let sr = source.sample_rate();
        let kernel = RenderKernel::new(source, cmd_rx, evt_tx, telemetry, block_frames, sr);
        Self {
            kernel,
            cmd_tx,
            evt_rx,
            channels,
        }
    }

    /// Pushes a command into the lock-free transport queue.
    pub fn send(&mut self, cmd: TransportCmd) -> bool {
        self.cmd_tx.push(cmd).is_ok()
    }

    /// Renders `total_frames` in chunks of `block_frames` and returns interleaved `f32` samples.
    pub fn render(&mut self, total_frames: usize, block_frames: usize) -> Vec<f32> {
        let mut out = vec![0.0_f32; total_frames * self.channels];
        let step = block_frames.max(1) * self.channels;
        for chunk in out.chunks_mut(step) {
            self.kernel.process_block(chunk, self.channels);
        }
        out
    }

    /// Drains all pending [`TransportEvent`]s.
    pub fn drain_events(&mut self) -> Vec<TransportEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.evt_rx.pop() {
            events.push(ev);
        }
        events
    }
}

#[cfg(test)]
mod audition_tests {
    use super::*;

    #[test]
    fn seg_024_preview_preserves_playhead_and_completion_token() {
        let source = MemoryPcmSource::new(1000, 1, vec![8000; 1000]);
        let mut player = OfflineRenderer::new(Arc::new(source), 32);
        assert!(player.send(TransportCmd::PlayRange {
            from_frame: 10,
            to_frame: Some(110),
            rate: 1.0,
            volume: 1.0,
            token: 42
        }));
        player.render(20, 10);
        assert!(player.send(TransportCmd::Audition {
            center: 980,
            volume: 1.0
        }));
        let preview = player.render(300, 10);
        assert!(preview[150] > 0.2);
        assert!(preview[298] > 0.0);
        assert_eq!(player.kernel.cur_frame, 30);
        assert_eq!(player.drain_events(), Vec::<TransportEvent>::new());
        player.render(80, 10);
        assert_eq!(
            player.drain_events(),
            vec![TransportEvent::RangeFinished { token: 42 }]
        );
    }

    #[test]
    fn seg_024_short_clip_stays_paused_after_resampling() {
        let source = MemoryPcmSource::new(1000, 1, vec![8000; 100]);
        let mut player = OfflineRenderer::new(Arc::new(source), 32);
        player.kernel.device_sample_rate = 2000;
        assert!(player.send(TransportCmd::Audition {
            center: 0,
            volume: 1.0
        }));
        let preview = player.render(250, 10);
        assert!(preview[195] > 0.0);
        assert!(preview[200..].iter().all(|s| *s == 0.0));
        assert_eq!(player.drain_events(), Vec::<TransportEvent>::new());
        assert!(!player.kernel.playing);
    }
}
