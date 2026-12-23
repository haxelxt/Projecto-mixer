use crate::wasapi_devices::{enumerate_render_devices, read_device_id};
use async_trait::async_trait;
use autoeq_core::{
    AdaptiveWindow, AudioBackend, AudioDeviceInfo, AutoEqError, BackendStatus, EqCurve, Result,
    SpectrumWindow,
};
use autoeq_dsp::TenBandEqProcessor;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{Media::Audio::*, System::Com::*},
    core::HSTRING,
};

struct Stream {
    render_gain: Arc<AtomicU32>,
    windows: mpsc::Receiver<(u32, [f32; 2048])>,
    spectrum: Arc<Mutex<Option<SpectrumWindow>>>,
    adaptive: mpsc::Receiver<AdaptiveWindow>,
    changes: mpsc::Sender<CurveChange>,
    worker: thread::JoinHandle<std::result::Result<(), String>>,
}

struct AnalysisTap {
    adaptive: mpsc::SyncSender<AdaptiveWindow>,
    long_window: Box<[f32; 8192]>,
    profile: mpsc::SyncSender<(u32, [f32; 2048])>,
    spectrum: Arc<Mutex<Option<SpectrumWindow>>>,
    window: [f32; 2048],
    index: usize,
}

impl AnalysisTap {
    fn capture(&mut self, samples: &[f32], rate: u32) {
        // Keep the original four profile windows per second. Reuse their buffer
        // for up to four more display windows between profile samples.
        let period = rate as usize / 4;
        let stride = (period / 5).max(self.window.len());
        for frame in samples.as_chunks::<2>().0 {
            let mono = (frame[0] + frame[1]) * 0.5;
            if self.index < self.long_window.len() {
                self.long_window[self.index] = mono;
                if self.index + 1 == period.min(self.long_window.len()) {
                    let _ = self.adaptive.try_send(AdaptiveWindow {
                        captured_at: Instant::now(),
                        rate,
                        samples: *self.long_window,
                    });
                }
            }
            let offset = self.index % stride;
            if offset < self.window.len() {
                self.window[offset] = mono;
                if offset + 1 == self.window.len() {
                    if self.index < stride {
                        let _ = self.profile.try_send((rate, self.window));
                    }
                    // Never wait on the UI. Only the latest complete window matters.
                    if let Ok(mut latest) = self.spectrum.try_lock() {
                        *latest = Some(SpectrumWindow {
                            captured_at: Instant::now(),
                            rate,
                            samples: self.window,
                        });
                    }
                }
            }
            self.index += 1;
            if self.index == period {
                self.index = 0;
            }
        }
    }
}

struct CurveChange {
    curve: EqCurve,
    smooth: bool,
}

struct State {
    stream: Option<Stream>,
    curve: EqCurve,
    status: BackendStatus,
}

pub struct NativeBackend(Mutex<State>);

fn standby() -> BackendStatus {
    BackendStatus {
        backend_name: "AutoEQ / Windows WASAPI".into(),
        warning_message: Some("Select a source in Audio Devices to start EQ.".into()),
        ..Default::default()
    }
}

impl Default for NativeBackend {
    fn default() -> Self {
        Self(Mutex::new(State {
            stream: None,
            curve: EqCurve::flat(),
            status: standby(),
        }))
    }
}

impl State {
    fn stop(&mut self) {
        self.status = standby();
        if let Some(Stream {
            changes, worker, ..
        }) = self.stream.take()
        {
            drop(changes);
            self.status.last_error = worker
                .join()
                .unwrap_or_else(|_| Err("Audio thread stopped unexpectedly".into()))
                .err();
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.stop();
    }
}

impl NativeBackend {
    fn send_curve(&self, curve: &EqCurve, smooth: bool) -> Result<()> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.curve = curve.clone();
        if let Some(stream) = &state.stream {
            stream
                .changes
                .send(CurveChange {
                    curve: curve.clone(),
                    smooth,
                })
                .map_err(|_| AutoEqError::AudioBackend("Stream disconnected".into()))?;
        }
        Ok(())
    }
}

#[async_trait]
impl AudioBackend for NativeBackend {
    fn name(&self) -> &str {
        "AutoEQ / Windows WASAPI"
    }

    fn take_analysis_windows(&self) -> Vec<(u32, [f32; 2048])> {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state
            .stream
            .as_ref()
            .map(|stream| stream.windows.try_iter().take(8).collect())
            .unwrap_or_default()
    }

    fn take_spectrum_window(&self) -> Option<SpectrumWindow> {
        let state = self.0.try_lock().ok()?;
        let stream = state.stream.as_ref()?;
        stream.spectrum.try_lock().ok()?.take()
    }

    fn take_adaptive_windows(&self) -> Vec<AdaptiveWindow> {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state
            .stream
            .as_ref()
            .map(|stream| stream.adaptive.try_iter().take(4).collect())
            .unwrap_or_default()
    }

    fn take_render_gain_db(&self) -> Option<f32> {
        let state = self.0.try_lock().ok()?;
        let gain = &state.stream.as_ref()?.render_gain;
        let db = f32::from_bits(gain.swap(f32::NAN.to_bits(), Ordering::Relaxed));
        db.is_finite().then_some(db)
    }

    async fn inspect_status(&self) -> Result<BackendStatus> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state
            .stream
            .as_ref()
            .is_some_and(|s| s.worker.is_finished())
        {
            state.stop();
        }
        Ok(state.status.clone())
    }

    async fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>> {
        tokio::task::spawn_blocking(enumerate_render_devices)
            .await
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?
    }

    async fn apply_curve(&self, curve: &EqCurve) -> Result<()> {
        self.send_curve(curve, false)
    }

    async fn transition_curve(&self, curve: &EqCurve) -> Result<()> {
        self.send_curve(curve, true)
    }

    async fn restore_neutral(&self) -> Result<()> {
        self.apply_curve(&EqCurve::flat()).await
    }
    async fn setup_integration(&self) -> Result<BackendStatus> {
        self.inspect_status().await
    }

    async fn route_audio(&self, source: Option<String>) -> Result<BackendStatus> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.stop();
        let Some(id) = source else {
            return Ok(state.status.clone());
        };
        let devices = enumerate_render_devices()?;
        let src = devices
            .iter()
            .find(|d| d.id == id && !d.is_default)
            .ok_or_else(|| {
                AutoEqError::AudioBackend(
                    "Select a source different from the default output.".into(),
                )
            })?;
        let dst = devices
            .iter()
            .find(|d| d.is_default)
            .ok_or_else(|| AutoEqError::AudioBackend("No default output".into()))?;
        let route = format!("{} -> {}", src.name, dst.name);
        let destination = dst.id.clone();
        let (changes, rx) = mpsc::channel();
        let (profile, windows) = mpsc::sync_channel(8);
        let (long_tx, adaptive) = mpsc::sync_channel(4);
        let spectrum = Arc::new(Mutex::new(None));
        let tap = AnalysisTap {
            adaptive: long_tx,
            long_window: Box::new([0.0; 8192]),
            profile,
            spectrum: Arc::clone(&spectrum),
            window: [0.0; 2048],
            index: 0,
        };
        let (ready, init) = mpsc::channel();
        let render_gain = Arc::new(AtomicU32::new(f32::NAN.to_bits()));
        let meter = Arc::clone(&render_gain);
        let curve = state.curve.clone();
        let worker = thread::Builder::new()
            .name("AutoEQ WASAPI".into())
            .spawn(move || {
                // COM objects are created, used and released on this thread only.
                unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
                    .map_err(|e| e.to_string())?;
                let result = pump(&id, &destination, curve, rx, ready, tap, &meter)
                    .map_err(|e| e.to_string());
                unsafe { CoUninitialize() };
                result
            })
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
        state.stream = Some(Stream {
            render_gain,
            adaptive,
            changes,
            worker,
            windows,
            spectrum,
        });
        let Ok(rate) = init.recv() else {
            state.stop();
            return Err(AutoEqError::AudioBackend(
                state
                    .status
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "Cannot open audio devices".into()),
            ));
        };
        state.status = BackendStatus {
            connected: true,
            active: true,
            warning_message: None,
            active_output_id: Some(dst.id.clone()),
            active_device_name: Some(route),
            sample_rate_hz: Some(rate),
            channels: Some(2),
            ..standby()
        };
        Ok(state.status.clone())
    }
}

fn pump(
    source: &str,
    destination: &str,
    curve: EqCurve,
    changes: mpsc::Receiver<CurveChange>,
    ready: mpsc::Sender<u32>,
    mut tap: AnalysisTap,
    meter: &AtomicU32,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    // SAFETY: both clients remain alive through all service calls. Shared streams use
    // stereo IEEE float, so each acquired frame contains exactly two f32 samples.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let src = devices.GetDevice(&HSTRING::from(source))?;
        let dst = devices.GetDevice(&HSTRING::from(destination))?;
        let a = read_device_id(&src).ok_or("Missing source ID")?;
        let b = read_device_id(&dst).ok_or("Missing destination ID")?;
        if a.eq_ignore_ascii_case(&b) {
            return Err("Feedback loop prevented".into());
        }
        let input: IAudioClient = src.Activate(CLSCTX_ALL, None)?;
        let output: IAudioClient = dst.Activate(CLSCTX_ALL, None)?;
        let mix = input.GetMixFormat()?;
        let rate = (*mix).nSamplesPerSec;
        CoTaskMemFree(Some(mix.cast()));
        if !(32000..=192000).contains(&rate) {
            return Err("Unsupported sample rate".into());
        }
        let format = WAVEFORMATEX {
            wFormatTag: 3,
            nChannels: 2,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        input.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            flags | AUDCLNT_STREAMFLAGS_LOOPBACK,
            800_000,
            0,
            &format,
            None,
        )?;
        output.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 800_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = input.GetService()?;
        let render: IAudioRenderClient = output.GetService()?;
        let capacity = output.GetBufferSize()?;
        let mut buffer = vec![0.0f32; input.GetBufferSize()? as usize * 2];
        let mut queue = crate::clock_buffer::ClockBuffer::new(rate, buffer.len() / 2);
        let mut rendered = vec![0.0f32; capacity as usize * 2];
        let mut last_packet = Instant::now();
        let mut processor = TenBandEqProcessor::new(rate as f32);
        processor.update_curve(&curve);
        input.Start()?;
        output.Start()?;
        ready.send(rate)?;
        loop {
            match changes.try_recv() {
                Ok(c) if c.smooth => processor.transition_curve(&c.curve),
                Ok(c) => processor.update_curve(&c.curve),
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => (),
            }
            let packet = capture.GetNextPacketSize()? as usize;
            let padding = output.GetCurrentPadding()?;
            let can_capture = packet > 0 && packet <= queue.room();
            if can_capture {
                let mut data = std::ptr::null_mut();
                let (mut frames, mut flags) = (0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if frames > 0 {
                    let samples = &mut buffer[..frames as usize * 2];
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        samples.fill(0.);
                    } else {
                        std::ptr::copy_nonoverlapping(
                            data.cast::<f32>(),
                            samples.as_mut_ptr(),
                            samples.len(),
                        );
                    }
                    capture.ReleaseBuffer(frames)?;
                    tap.capture(samples, rate);
                    queue.push(samples, padding as usize);
                    last_packet = Instant::now();
                }
            }
            // Drain independently of capture. Never discard an unwritten packet tail.
            let free = capacity.saturating_sub(padding) as usize;
            let idle = packet == 0 && last_packet.elapsed() >= Duration::from_millis(22);
            let count = queue.render(&mut rendered[..free * 2], idle);
            if count > 0 {
                // Limit the actual samples sent to WASAPI, including peaks
                // created by the drift-correction resampler.
                let metrics = processor.process_stereo_interleaved(&mut rendered[..count * 2]);
                meter.store(metrics.applied_preamp_db.to_bits(), Ordering::Relaxed);
                let out = render.GetBuffer(count as u32)?;
                std::ptr::copy_nonoverlapping(rendered.as_ptr(), out.cast::<f32>(), count * 2);
                render.ReleaseBuffer(count as u32, 0)?;
            }
            if !can_capture {
                thread::sleep(Duration::from_millis(2));
            }
        }
        input.Stop()?;
        output.Stop()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn display_follows_the_latest_audio_without_consuming_profile_windows() {
        for rate in [32000, 44100, 48000, 96000, 192000] {
            let (long_tx, adaptive) = mpsc::sync_channel(4);
            let (profile, windows) = mpsc::sync_channel(8);
            let spectrum = Arc::new(Mutex::new(None));
            let mut tap = AnalysisTap {
                adaptive: long_tx,
                long_window: Box::new([0.0; 8192]),
                profile,
                spectrum: Arc::clone(&spectrum),
                window: [0.0; 2048],
                index: 0,
            };
            let mut displayed = 0;
            // Deliberately split windows across irregularly sized stereo packets.
            let audio = (0..rate).flat_map(|i| [i as f32, 0.0]).collect::<Vec<_>>();
            for packet in audio.chunks(746) {
                tap.capture(packet, rate);
                if let Some(frame) = spectrum.lock().unwrap().take() {
                    displayed += 1;
                    assert_eq!(frame.rate, rate);
                    assert_eq!(frame.samples[2047] - frame.samples[0], 1023.5);
                }
            }
            assert_eq!(displayed, if rate == 32000 { 12 } else { 20 });
            assert_eq!(adaptive.try_iter().count(), 4);
            let starts: Vec<_> = windows.try_iter().map(|(_, w)| w[0]).collect();
            assert_eq!(
                starts,
                [
                    0.0,
                    rate as f32 / 8.0,
                    rate as f32 / 4.0,
                    3.0 * rate as f32 / 8.0
                ]
            );

            // A busy display must never block capture or prevent profiling.
            let busy = spectrum.lock().unwrap();
            tap.capture(&audio, rate);
            assert!(busy.is_none());
            assert_eq!(windows.try_iter().count(), 4);
            drop(busy);
            tap.capture(&audio, rate);
            assert!(spectrum.lock().unwrap().as_ref().unwrap().samples[0] > rate as f32 * 0.4);
        }
    }

    #[tokio::test]
    async fn standby_accepts_curves_without_external_software() -> Result<()> {
        let backend = NativeBackend::default();
        backend.apply_curve(&EqCurve::flat()).await?;
        let status = backend.route_audio(None).await?;
        assert!(!status.active && !status.is_simulated && status.last_error.is_none());
        Ok(())
    }

    #[tokio::test]
    #[ignore = "opens real Windows playback devices"]
    async fn windows_route() -> Result<()> {
        let backend = NativeBackend::default();
        let devices = backend.list_devices().await?;
        for d in &devices {
            println!(
                "{} default={} {} Hz",
                d.name, d.is_default, d.sample_rate_hz
            );
        }
        let output = devices
            .iter()
            .find(|d| d.is_default)
            .ok_or_else(|| AutoEqError::AudioBackend("No default".into()))?;
        assert!(backend.route_audio(Some(output.id.clone())).await.is_err());
        let source = devices
            .iter()
            .find(|d| !d.is_default && d.name.contains("NVIDIA"))
            .or_else(|| devices.iter().find(|d| !d.is_default))
            .ok_or_else(|| AutoEqError::AudioBackend("No spare device".into()))?;
        let status = backend.route_audio(Some(source.id.clone())).await?;
        println!("{:?}", status.active_device_name);
        assert!(status.active);
        backend.restore_neutral().await?;
        thread::sleep(Duration::from_millis(300));
        assert!(backend.inspect_status().await?.active);
        let stopped = backend.route_audio(None).await?;
        assert!(!stopped.active && stopped.last_error.is_none());
        Ok(())
    }
}
