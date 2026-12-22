use crate::apo_format::format_equalizer_apo_config;
use async_trait::async_trait;
use autoeq_core::{AudioBackend, AudioDeviceInfo, BackendStatus, EqCurve, Result};
use std::path::PathBuf;
use tokio::sync::RwLock;

/// Cross-platform simulated Equalizer APO backend for Linux/Docker development and tests.
/// Writes the exact Equalizer APO config text into a local file so behavior can be inspected.
pub struct SimulatedAudioBackend {
    preview_file: PathBuf,
    active_curve: RwLock<EqCurve>,
    include_configured: RwLock<bool>,
}

impl SimulatedAudioBackend {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            preview_file: data_dir.join("simulated_autoeq_apo.txt"),
            active_curve: RwLock::new(EqCurve::flat()),
            include_configured: RwLock::new(true),
        }
    }
}

#[async_trait]
impl AudioBackend for SimulatedAudioBackend {
    fn name(&self) -> &str {
        "Simulated Audio Backend (Container/Test)"
    }

    async fn inspect_status(&self) -> Result<BackendStatus> {
        let configured = *self.include_configured.read().await;
        Ok(BackendStatus {
            backend_name: self.name().to_string(),
            connected: true,
            active: configured,
            is_simulated: true,
            eq_apo_installed: false,
            eq_apo_include_configured: configured,
            eq_apo_writable: true,
            sample_rate_hz: Some(48_000),
            channels: Some(2),
            active_device_name: Some("Container Virtual Headphones (Simulated)".to_string()),
            config_path: Some(self.preview_file.display().to_string()),
            warning_message: Some(
                "Running with simulated audio backend (container/non-Windows mode). Use Local File DSP Tester to verify real biquad & FFT processing."
                    .to_string(),
            ),
            last_error: None,
        })
    }

    async fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>> {
        Ok(vec![
            AudioDeviceInfo {
                id: "sim-headphones".to_string(),
                name: "Container Virtual Headphones (Simulated)".to_string(),
                sample_rate_hz: 48_000,
                channels: 2,
                is_default: true,
                apo_hooked: true,
            },
            AudioDeviceInfo {
                id: "sim-monitors".to_string(),
                name: "Container Studio Monitors (Simulated)".to_string(),
                sample_rate_hz: 48_000,
                channels: 2,
                is_default: false,
                apo_hooked: true,
            },
        ])
    }

    async fn apply_curve(&self, curve: &EqCurve) -> Result<()> {
        if let Some(parent) = self.preview_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = format_equalizer_apo_config(curve);
        std::fs::write(&self.preview_file, text)?;
        *self.active_curve.write().await = curve.clone();
        Ok(())
    }

    async fn restore_neutral(&self) -> Result<()> {
        self.apply_curve(&EqCurve::flat()).await
    }

    async fn setup_integration(&self) -> Result<BackendStatus> {
        *self.include_configured.write().await = true;
        self.restore_neutral().await?;
        self.inspect_status().await
    }
}
