//! Real-time `cpal` audio output stream wrapper (`PLY-007`).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::error::EngineError;
use crate::transport::{PcmSource, RenderKernel, TransportCmd, TransportEvent, TransportTelemetry};

/// `Send + Sync` handle to a `cpal` output stream running on a dedicated host thread.
pub struct CpalOutput {
    shutdown_tx: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    /// Lock-free command producer.
    pub cmd_tx: Producer<TransportCmd>,
    /// Lock-free event consumer.
    pub evt_rx: Consumer<TransportEvent>,
    /// Shared atomic playhead telemetry.
    pub telemetry: Arc<TransportTelemetry>,
    /// Output device sample rate.
    pub device_sample_rate: u32,
    /// Output channel count.
    pub device_channels: u16,
}

impl Drop for CpalOutput {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl CpalOutput {
    /// Opens the system default audio output device on a dedicated stream-owner thread.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::InvalidPcmCache`] if no default audio output device or
    /// supported `f32` stream configuration is available.
    pub fn open_default(source: Arc<dyn PcmSource>) -> Result<Self, EngineError> {
        let (cmd_tx, cmd_rx) = RingBuffer::new(128);
        let (evt_tx, evt_rx) = RingBuffer::new(128);
        let telemetry = Arc::new(TransportTelemetry::default());
        let telemetry_clone = Arc::clone(&telemetry);

        let (init_tx, init_rx) = mpsc::channel::<Result<(u32, u16), EngineError>>();
        let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>();

        let thread = thread::spawn(move || {
            let host = cpal::default_host();
            let Some(device) = host.default_output_device() else {
                let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                    path: std::path::PathBuf::from("cpal:default"),
                    reason: "no default audio output device".to_string(),
                }));
                return;
            };

            let supported = match device.default_output_config() {
                Ok(cfg) => cfg,
                Err(e) => {
                    let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                        path: std::path::PathBuf::from("cpal:config"),
                        reason: e.to_string(),
                    }));
                    return;
                }
            };

            let config: StreamConfig = supported.config();
            let device_sample_rate = config.sample_rate.0;
            let device_channels = config.channels;
            let ch = usize::from(device_channels.max(1));

            let mut kernel = RenderKernel::new(
                source,
                cmd_rx,
                evt_tx,
                telemetry_clone,
                4096,
                device_sample_rate,
            );

            let stream_res = match supported.sample_format() {
                SampleFormat::F32 => device.build_output_stream(
                    &config,
                    move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                        kernel.process_block(data, ch);
                    },
                    |_err| {},
                    None,
                ),
                other => {
                    let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                        path: std::path::PathBuf::from("cpal:format"),
                        reason: format!("unsupported sample format: {other:?}"),
                    }));
                    return;
                }
            };

            let stream = match stream_res {
                Ok(s) => s,
                Err(e) => {
                    let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                        path: std::path::PathBuf::from("cpal:stream"),
                        reason: e.to_string(),
                    }));
                    return;
                }
            };

            if let Err(e) = stream.play() {
                let _ = init_tx.send(Err(EngineError::InvalidPcmCache {
                    path: std::path::PathBuf::from("cpal:play"),
                    reason: e.to_string(),
                }));
                return;
            }

            let _ = init_tx.send(Ok((device_sample_rate, device_channels)));
            let _ = shutdown_rx.recv();
            drop(stream);
        });

        let (device_sample_rate, device_channels) =
            init_rx.recv().map_err(|_| EngineError::InvalidPcmCache {
                path: std::path::PathBuf::from("cpal:thread"),
                reason: "audio device thread terminated unexpectedly".to_string(),
            })??;

        Ok(Self {
            shutdown_tx: Some(shutdown_tx),
            thread: Some(thread),
            cmd_tx,
            evt_rx,
            telemetry,
            device_sample_rate,
            device_channels,
        })
    }
}
