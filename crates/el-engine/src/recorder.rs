//! Lock-free `cpal` microphone input recorder (`SPEC-ORL §1`, `T-601`).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use rtrb::RingBuffer;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

use crate::error::EngineError;

/// `Send + Sync` handle to a running `cpal` microphone capture stream.
pub struct CpalRecorder {
    running: Arc<AtomicBool>,
    level_bits: Arc<AtomicU32>,
    shutdown_tx: Option<mpsc::Sender<()>>,
    stream_thread: Option<JoinHandle<()>>,
    collector_thread: Option<JoinHandle<Vec<f32>>>,
    sample_rate: u32,
}

impl CpalRecorder {
    /// Lists available audio input device names on the current host.
    pub fn list_input_devices() -> Vec<String> {
        let host = cpal::default_host();
        let Ok(devices) = host.input_devices() else {
            return Vec::new();
        };
        devices
            .filter_map(|d| d.name().ok())
            .filter(|n| !n.trim().is_empty())
            .collect()
    }

    /// Opens the system default audio input device and begins recording mono `f32` samples.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::InvalidPcmCache`] if no input device or supported `f32` config exists.
    pub fn start() -> Result<Self, EngineError> {
        Self::start_with_device(None)
    }

    /// Opens the requested audio input device (or system default if `None` / not found) and begins recording.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::InvalidPcmCache`] if no input device or supported config exists.
    pub fn start_with_device(device_name: Option<String>) -> Result<Self, EngineError> {
        let (prod, mut cons) = RingBuffer::<f32>::new(65_536);
        let running = Arc::new(AtomicBool::new(true));
        let running_cb = Arc::clone(&running);
        let running_col = Arc::clone(&running);
        let level_bits = Arc::new(AtomicU32::new(0.0_f32.to_bits()));
        let level_cb = Arc::clone(&level_bits);

        let (init_tx, init_rx) = mpsc::channel::<Result<u32, EngineError>>();
        let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>();

        let stream_thread = thread::spawn(move || {
            run_input_stream(
                device_name.as_deref(),
                prod,
                running_cb,
                level_cb,
                &init_tx,
                &shutdown_rx,
            );
        });

        let sample_rate = init_rx.recv().map_err(|_| EngineError::InvalidPcmCache {
            path: std::path::PathBuf::from("cpal:input_thread"),
            reason: "audio input thread terminated unexpectedly".to_string(),
        })??;

        let collector_thread = thread::spawn(move || {
            let mut captured = Vec::new();
            while running_col.load(Ordering::Relaxed) {
                while let Ok(s) = cons.pop() {
                    captured.push(s);
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            while let Ok(s) = cons.pop() {
                captured.push(s);
            }
            captured
        });

        Ok(Self {
            running,
            level_bits,
            shutdown_tx: Some(shutdown_tx),
            stream_thread: Some(stream_thread),
            collector_thread: Some(collector_thread),
            sample_rate,
        })
    }

    /// Returns the latest lock-free RMS input level (`0.0..=1.0`).
    pub fn current_level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed))
    }

    /// Stops recording and returns `(sample_rate_hz, mono_f32_samples)`.
    pub fn stop(mut self) -> (u32, Vec<f32>) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.stream_thread.take() {
            let _ = h.join();
        }
        let samples = self
            .collector_thread
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        (self.sample_rate, samples)
    }
}

impl Drop for CpalRecorder {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.stream_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.collector_thread.take() {
            let _ = h.join();
        }
    }
}

fn push_input_samples<T: Copy, F: Fn(T) -> f32>(
    data: &[T],
    ch: usize,
    running: &AtomicBool,
    level_cb: &AtomicU32,
    prod: &mut rtrb::Producer<f32>,
    to_f32: F,
) {
    if !running.load(Ordering::Relaxed) {
        return;
    }
    let mut sum_sq = 0.0_f32;
    let mut frames = 0_usize;
    for frame in data.chunks_exact(ch) {
        let mut mono = 0.0_f32;
        for &s in frame {
            mono += to_f32(s);
        }
        #[allow(clippy::cast_precision_loss)]
        let mono = mono / (ch as f32);
        sum_sq += mono * mono;
        frames += 1;
        let _ = prod.push(mono);
    }
    if frames > 0 {
        #[allow(clippy::cast_precision_loss)]
        let rms = (sum_sq / (frames as f32)).sqrt().clamp(0.0, 1.0);
        level_cb.store(rms.to_bits(), Ordering::Relaxed);
    }
}

fn run_input_stream(
    preferred_name: Option<&str>,
    mut prod: rtrb::Producer<f32>,
    running_cb: Arc<AtomicBool>,
    level_cb: Arc<AtomicU32>,
    init_tx: &mpsc::Sender<Result<u32, EngineError>>,
    shutdown_rx: &mpsc::Receiver<()>,
) {
    let host = cpal::default_host();
    let matched = preferred_name.and_then(|wanted| {
        host.input_devices()
            .ok()?
            .find(|d| d.name().ok().as_deref() == Some(wanted))
    });
    let Some(device) = matched.or_else(|| host.default_input_device()) else {
        let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
            path: std::path::PathBuf::from("cpal:input"),
            reason: "no default audio input device".to_string(),
        }));
        return;
    };

    let supported = match device.default_input_config() {
        Ok(cfg) => cfg,
        Err(e) => {
            let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                path: std::path::PathBuf::from("cpal:input_config"),
                reason: e.to_string(),
            }));
            return;
        }
    };

    let config: StreamConfig = supported.config();
    let sample_rate = config.sample_rate.0;
    let ch = usize::from(config.channels.max(1));

    let stream_res = match supported.sample_format() {
        SampleFormat::F32 => device.build_input_stream(
            &config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                push_input_samples(data, ch, &running_cb, &level_cb, &mut prod, |s| s);
            },
            |_err| {},
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            &config,
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                push_input_samples(data, ch, &running_cb, &level_cb, &mut prod, |s| {
                    f32::from(s) / f32::from(i16::MAX)
                });
            },
            |_err| {},
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            &config,
            move |data: &[u16], _: &cpal::InputCallbackInfo| {
                push_input_samples(data, ch, &running_cb, &level_cb, &mut prod, |s| {
                    (f32::from(s) - 32768.0) / 32768.0
                });
            },
            |_err| {},
            None,
        ),
        other => {
            let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                path: std::path::PathBuf::from("cpal:input_format"),
                reason: format!("unsupported input format: {other:?}"),
            }));
            return;
        }
    };

    let stream = match stream_res {
        Ok(s) => s,
        Err(e) => {
            let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                path: std::path::PathBuf::from("cpal:input_stream"),
                reason: e.to_string(),
            }));
            return;
        }
    };

    if let Err(e) = stream.play() {
        let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
            path: std::path::PathBuf::from("cpal:input_play"),
            reason: e.to_string(),
        }));
        return;
    }

    let _ = init_tx.send(Ok(sample_rate));
    let _ = shutdown_rx.recv();
    drop(stream);
}
