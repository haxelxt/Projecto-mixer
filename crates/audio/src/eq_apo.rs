use crate::apo_format::{
    AUTOEQ_INCLUDE_FILENAME, ensure_include_line, format_equalizer_apo_config,
};
use crate::wasapi_devices::enumerate_render_devices;
use async_trait::async_trait;
use autoeq_core::{AudioBackend, AudioDeviceInfo, AutoEqError, BackendStatus, EqCurve, Result};
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};

/// Windows Equalizer APO backend managing a dedicated `Include: autoeq.txt` file safely.
pub struct EqualizerApoBackend {
    override_config_dir: Option<PathBuf>,
}

impl EqualizerApoBackend {
    pub fn new(override_config_dir: Option<PathBuf>) -> Self {
        Self {
            override_config_dir,
        }
    }

    fn detect_config_dir(&self) -> (bool, Option<PathBuf>) {
        if let Some(custom) = &self.override_config_dir
            && custom.exists()
        {
            return (true, Some(custom.clone()));
        }

        if let Ok(hklm) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags("SOFTWARE\\EqualizerAPO", KEY_READ)
        {
            if let Ok(cfg_path) = hklm.get_value::<String, _>("ConfigPath") {
                let path = PathBuf::from(cfg_path);
                if path.exists() {
                    return (true, Some(path));
                }
            }
            if let Ok(install_path) = hklm.get_value::<String, _>("InstallPath") {
                let path = PathBuf::from(install_path).join("config");
                if path.exists() {
                    return (true, Some(path));
                }
            }
        }

        let default_dir = PathBuf::from(r"C:\Program Files\EqualizerAPO\config");
        if default_dir.exists() {
            return (true, Some(default_dir));
        }

        (false, None)
    }

    fn is_include_configured(config_dir: &Path) -> bool {
        let main_cfg = config_dir.join("config.txt");
        if let Ok(raw) = std::fs::read_to_string(&main_cfg) {
            return raw.lines().any(|line| {
                let t = line.trim();
                !t.starts_with('#') && t.to_lowercase().contains(AUTOEQ_INCLUDE_FILENAME)
            });
        }
        false
    }

    fn can_write_dir(config_dir: &Path) -> bool {
        let probe = config_dir.join(".autoeq_write_probe.tmp");
        match std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&probe)
        {
            Ok(_) => {
                let _ = std::fs::remove_file(&probe);
                true
            }
            Err(_) => false,
        }
    }

    fn write_autoeq_file(&self, content: &str) -> Result<()> {
        let (installed, cfg_dir_opt) = self.detect_config_dir();
        if !installed {
            return Err(AutoEqError::AudioBackend(
                "Equalizer APO is not installed on this system.".to_string(),
            ));
        }
        let cfg_dir = cfg_dir_opt.ok_or_else(|| {
            AutoEqError::AudioBackend("Equalizer APO config directory not found.".to_string())
        })?;

        let target = cfg_dir.join(AUTOEQ_INCLUDE_FILENAME);
        let tmp = cfg_dir.join("autoeq.txt.tmp");

        if let Err(err) = std::fs::write(&tmp, content) {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(AutoEqError::PermissionDenied {
                    path: cfg_dir.display().to_string(),
                    detail: "Grant your user Modify/Write permission to EqualizerAPO\\config or select a custom config folder.".to_string(),
                });
            }
            return Err(AutoEqError::Io(err));
        }

        if let Err(err) = std::fs::rename(&tmp, &target) {
            let _ = std::fs::remove_file(&tmp);
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(AutoEqError::PermissionDenied {
                    path: target.display().to_string(),
                    detail: err.to_string(),
                });
            }
            return Err(AutoEqError::Io(err));
        }

        Ok(())
    }
}

#[async_trait]
impl AudioBackend for EqualizerApoBackend {
    fn name(&self) -> &str {
        "Equalizer APO (System-Wide Endpoint)"
    }

    async fn inspect_status(&self) -> Result<BackendStatus> {
        let (installed, cfg_dir) = self.detect_config_dir();
        let (include_configured, writable, cfg_str) = match &cfg_dir {
            Some(dir) => (
                Self::is_include_configured(dir),
                Self::can_write_dir(dir),
                Some(dir.display().to_string()),
            ),
            None => (false, false, None),
        };

        let devices = enumerate_render_devices().unwrap_or_default();
        let default_dev = devices
            .iter()
            .find(|d| d.is_default)
            .or_else(|| devices.first());

        let warning_message = if !installed {
            Some(
                "Equalizer APO was not detected. Install Equalizer APO and attach it to your output device in Configurator."
                    .to_string(),
            )
        } else if !writable {
            Some(
                "Equalizer APO config folder is read-only for standard users. Grant write permission to the config folder in Setup Wizard / Diagnostics."
                    .to_string(),
            )
        } else if !include_configured {
            Some(
                "Equalizer APO detected, but 'Include: autoeq.txt' is not enabled in config.txt yet. Run Setup Integration to safely back up config.txt and enable AutoEQ."
                    .to_string(),
            )
        } else {
            Some(
                "Notice: Equalizer APO processes all system audio routed through the selected output device."
                    .to_string(),
            )
        };

        Ok(BackendStatus {
            backend_name: self.name().to_string(),
            connected: installed,
            active: installed && include_configured && writable,
            is_simulated: false,
            eq_apo_installed: installed,
            eq_apo_include_configured: include_configured,
            eq_apo_writable: writable,
            sample_rate_hz: default_dev.map(|d| d.sample_rate_hz),
            channels: default_dev.map(|d| d.channels),
            active_output_id: None,
            active_device_name: default_dev.map(|d| d.name.clone()),
            config_path: cfg_str,
            warning_message,
            last_error: None,
        })
    }

    async fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>> {
        enumerate_render_devices()
    }

    async fn apply_curve(&self, curve: &EqCurve) -> Result<()> {
        let content = format_equalizer_apo_config(curve);
        self.write_autoeq_file(&content)
    }

    async fn restore_neutral(&self) -> Result<()> {
        self.apply_curve(&EqCurve::flat()).await
    }

    async fn setup_integration(&self) -> Result<BackendStatus> {
        let (installed, cfg_dir_opt) = self.detect_config_dir();
        if !installed {
            return Err(AutoEqError::AudioBackend(
                "Equalizer APO is not installed.".to_string(),
            ));
        }
        let cfg_dir = cfg_dir_opt.ok_or_else(|| {
            AutoEqError::AudioBackend("Equalizer APO config folder missing.".to_string())
        })?;

        let main_cfg = cfg_dir.join("config.txt");
        let backup_cfg = cfg_dir.join("config.txt.autoeq.bak");

        let existing = if main_cfg.exists() {
            std::fs::read_to_string(&main_cfg)?
        } else {
            String::new()
        };

        if main_cfg.exists()
            && !backup_cfg.exists()
            && let Err(err) = std::fs::write(&backup_cfg, &existing)
        {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(AutoEqError::PermissionDenied {
                    path: cfg_dir.display().to_string(),
                    detail: "Cannot create config.txt.autoeq.bak without write access.".to_string(),
                });
            }
            return Err(AutoEqError::Io(err));
        }

        let (updated, changed) = ensure_include_line(&existing, AUTOEQ_INCLUDE_FILENAME);
        if changed && let Err(err) = std::fs::write(&main_cfg, updated) {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(AutoEqError::PermissionDenied {
                    path: main_cfg.display().to_string(),
                    detail: err.to_string(),
                });
            }
            return Err(AutoEqError::Io(err));
        }

        self.restore_neutral().await?;
        self.inspect_status().await
    }
}
