use crate::{AutoEqError, OperatingMode, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mode: OperatingMode,
    pub metadata_eq: MetadataEqConfig,
    pub adaptive: AdaptiveConfig,
    pub global_enabled: bool,
    pub intensity: f32,
    pub auto_headroom: bool,
    pub clipping_protection: bool,
    pub pause_neutral_eq: bool,
    pub minimize_to_tray: bool,
    pub autostart_windows: bool,
    pub notifications_enabled: bool,
    pub metadata_cache_days: u32,
    pub agent_timeout_secs: u64,
    pub lastfm_first: bool,
    pub reuse_cached_tags: bool,
    pub collect_metadata: bool,
    pub enable_catalog: bool,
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
            metadata_eq: MetadataEqConfig::default(),
            adaptive: AdaptiveConfig::default(),
            global_enabled: true,
            intensity: 0.80,
            auto_headroom: true,
            clipping_protection: true,
            pause_neutral_eq: true,
            minimize_to_tray: true,
            autostart_windows: false,
            notifications_enabled: false,
            metadata_cache_days: 30,
            agent_timeout_secs: 6,
            lastfm_first: false,
            reuse_cached_tags: true,
            collect_metadata: true,
            enable_catalog: true,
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
    pub fn bypass_for(&self, status: crate::PlaybackStatus) -> bool {
        !self.global_enabled
            || self.mode == OperatingMode::Bypass
            || (self.pause_neutral_eq && status != crate::PlaybackStatus::Playing)
    }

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

/// Relative weights control the balance of evidence. Tone controls scale
/// computed contributions, so no evidence always means a neutral curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetadataEqConfig {
    pub enabled: bool,
    pub genre_weight: f32,
    pub tag_weight: f32,
    pub version_weight: f32,
    pub minimum_confidence: f32,
    pub scale_by_confidence: bool,
    pub max_gain_db: f32,
    pub bass: f32,
    pub warmth: f32,
    pub presence: f32,
    pub air: f32,
}

impl MetadataEqConfig {
    pub fn gain_limit_db(&self) -> f32 {
        if self.max_gain_db.is_finite() {
            self.max_gain_db.clamp(0.0, crate::MAX_GAIN_DB)
        } else {
            0.0
        }
    }
}

impl Default for MetadataEqConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            genre_weight: 1.0,
            tag_weight: 0.75,
            version_weight: 1.0,
            minimum_confidence: 0.45,
            scale_by_confidence: true,
            max_gain_db: 3.0,
            bass: 1.0,
            warmth: 1.0,
            presence: 1.0,
            air: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ResponseSpeed {
    Slow,
    #[default]
    Balanced,
    Fast,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdaptiveConfig {
    pub max_gain_db: f32,
    pub strength: f32,
    pub speed: ResponseSpeed,
    /// Bass, warmth, presence and air, in order.
    pub regions: [f32; 4],
    pub show_base: bool,
}

impl Default for AdaptiveConfig {
    fn default() -> Self {
        Self {
            max_gain_db: 4.0,
            strength: 0.6,
            speed: ResponseSpeed::Balanced,
            regions: [1.0; 4],
            show_base: true,
        }
    }
}

impl AdaptiveConfig {
    pub fn gain_limit_db(&self) -> f32 {
        if self.max_gain_db.is_finite() {
            self.max_gain_db.clamp(0.0, crate::MAX_GAIN_DB)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn generated_eq_uses_the_full_band_range() {
        let mut opts = MetadataEqConfig {
            max_gain_db: 9.0,
            ..Default::default()
        };
        assert_eq!(opts.gain_limit_db(), 9.0);
        opts.max_gain_db = 20.0;
        assert_eq!(opts.gain_limit_db(), crate::MAX_GAIN_DB);
        opts.max_gain_db = f32::NAN;
        assert_eq!(opts.gain_limit_db(), 0.0);
    }

    #[test]
    fn legacy_config_loads_and_track_settings_round_trip() {
        let mut cfg: AppConfig = toml::from_str("intensity = 0.6").unwrap();
        assert_eq!(cfg.intensity, 0.6);
        assert!(cfg.metadata_eq.enabled);
        assert_eq!(cfg.adaptive.gain_limit_db(), 4.0);
        cfg.adaptive.max_gain_db = 12.0;
        cfg.adaptive.speed = ResponseSpeed::Fast;
        cfg.adaptive.regions[1] = 0.25;
        cfg.metadata_eq.tag_weight = 1.5;
        cfg.metadata_eq.max_gain_db = 2.2;
        cfg.collect_metadata = false;
        cfg.agent_timeout_secs = 12;
        cfg.metadata_cache_days = 7;
        cfg.lastfm_first = true;
        cfg.reuse_cached_tags = false;
        assert_eq!(
            cfg,
            toml::from_str::<AppConfig>(&toml::to_string_pretty(&cfg).unwrap()).unwrap()
        );
    }
}
