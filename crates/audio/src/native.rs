use crate::wasapi_devices::{enumerate_render_devices, read_device_id};
use async_trait::async_trait;
use autoeq_core::{AudioBackend, AudioDeviceInfo, AutoEqError, BackendStatus, EqCurve, Result};
use autoeq_dsp::TenBandEqProcessor;
use std::{
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};
use windows::{
    Win32::{Media::Audio::*, System::Com::*},
    core::HSTRING,
};

struct Stream {
    windows: mpsc::Receiver<(u32, [f32; 2048])>,
    changes: mpsc::Sender<EqCurve>,
    worker: thread::JoinHandle<std::result::Result<(), String>>,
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
        enumerate_render_devices()
    }

    async fn apply_curve(&self, curve: &EqCurve) -> Result<()> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.curve = curve.clone();
        if let Some(stream) = &state.stream {
            stream
                .changes
                .send(curve.clone())
                .map_err(|_| AutoEqError::AudioBackend("Stream disconnected".into()))?;
        }
        Ok(())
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
        let (tap, windows) = mpsc::sync_channel(8);
        let (ready, init) = mpsc::channel();
        let curve = state.curve.clone();
        let worker = thread::Builder::new()
            .name("AutoEQ WASAPI".into())
            .spawn(move || {
                // COM objects are created, used and released on this thread only.
                unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
                    .map_err(|e| e.to_string())?;
                let result =
                    pump(&id, &destination, curve, rx, ready, tap).map_err(|e| e.to_string());
                unsafe { CoUninitialize() };
                result
            })
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
        state.stream = Some(Stream {
            changes,
            worker,
            windows,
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
    changes: mpsc::Receiver<EqCurve>,
    ready: mpsc::Sender<u32>,
    tap: mpsc::SyncSender<(u32, [f32; 2048])>,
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
        let mut processor = TenBandEqProcessor::new(rate as f32);
        processor.update_curve(&curve);
        input.Start()?;
        output.Start()?;
        let mut window = [0.0; 2048];
        let mut index = 0;
        ready.send(rate)?;
        loop {
            match changes.try_recv() {
                Ok(c) => processor.update_curve(&c),
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => (),
            }
            if capture.GetNextPacketSize()? == 0 {
                thread::sleep(Duration::from_millis(3));
                continue;
            }
            let mut data = std::ptr::null_mut();
            let (mut frames, mut flags) = (0, 0);
            capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            if frames == 0 {
                continue;
            }
            let samples = &mut buffer[..frames as usize * 2];
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                samples.fill(0.0);
            } else {
                std::ptr::copy_nonoverlapping(
                    data.cast::<f32>(),
                    samples.as_mut_ptr(),
                    samples.len(),
                );
            }
            capture.ReleaseBuffer(frames)?;
            // Four snapshots per second. Never wait for the UI or FFT worker.
            for frame in samples.chunks_exact(2) {
                if index < window.len() {
                    window[index] = (frame[0] + frame[1]) * 0.5;
                }
                index += 1;
                if index == window.len() {
                    let _ = tap.try_send((rate, window));
                }
                if index == rate as usize / 4 {
                    index = 0;
                }
            }
            processor.process_stereo_interleaved(samples);
            // Bound latency if the independent endpoint clocks drift.
            let count = frames.min(capacity.saturating_sub(output.GetCurrentPadding()?));
            if count > 0 {
                let out = render.GetBuffer(count)?;
                std::ptr::copy_nonoverlapping(
                    samples.as_ptr(),
                    out.cast::<f32>(),
                    count as usize * 2,
                );
                render.ReleaseBuffer(count, 0)?;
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
