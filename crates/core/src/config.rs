use crate::{AutoEqError, OperatingMode, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mode: OperatingMode,
    pub global_enabled: bool,
    pub intensity: f32,
    pub auto_headroom: bool,
    pub clipping_protection: bool,
    pub pause_neutral_eq: bool,
    pub minimize_to_tray: bool,
    pub autostart_windows: bool,
    pub notifications_enabled: bool,
    pub enable_musicbrainz: bool,
    pub enable_lastfm: bool,
    pub lastfm_api_key: String,
    pub demo_spectrum_mode: bool,
    pub preferred_device_id: String,
    pub eq_apo_config_dir: String,
    pub first_run_completed: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: OperatingMode::Auto,
            global_enabled: true,
            intensity: 0.80,
            auto_headroom: true,
            clipping_protection: true,
            pause_neutral_eq: true,
            minimize_to_tray: true,
            autostart_windows: false,
            notifications_enabled: false,
            enable_musicbrainz: false,
            enable_lastfm: false,
            lastfm_api_key: String::new(),
            demo_spectrum_mode: false,
            preferred_device_id: String::new(),
            eq_apo_config_dir: String::new(),
            first_run_completed: false,
        }
    }
}

impl AppConfig {
    pub fn load_or_default(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        match std::fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let encoded =
            toml::to_string_pretty(self).map_err(|e| AutoEqError::Serialization(e.to_string()))?;
        std::fs::write(path, encoded)?;
        Ok(())
    }
}
