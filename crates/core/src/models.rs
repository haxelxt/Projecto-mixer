use serde::{Deserialize, Serialize};

/// Standard 10-band graphic/parametric EQ center frequencies in Hz.
pub const EQ_BAND_COUNT: usize = 10;
pub const EQ_FREQUENCIES: [f32; EQ_BAND_COUNT] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const EQ_FREQUENCY_LABELS: [&str; EQ_BAND_COUNT] = [
    "31", "62", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
];

pub const MIN_GAIN_DB: f32 = -12.0;
pub const MAX_GAIN_DB: f32 = 12.0;

/// Active 10-band equalization state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EqCurve {
    pub bands_db: [f32; EQ_BAND_COUNT],
    pub preamp_db: f32,
    /// Scales the curve amplitude between 0.0 (flat) and 1.0 (100% preset/slider intensity).
    pub intensity: f32,
    pub auto_headroom: bool,
    pub clipping_protection: bool,
    /// Runtime decision. Ignore legacy persisted bypass values as well.
    #[serde(skip)]
    pub bypass: bool,
    /// Only live Adaptive sessions use signal-dependent gain. Never store it in a preset.
    #[serde(skip)]
    pub adaptive_level: bool,
}

impl Default for EqCurve {
    fn default() -> Self {
        Self {
            bands_db: [0.0; EQ_BAND_COUNT],
            preamp_db: 0.0,
            intensity: 0.80,
            auto_headroom: true,
            clipping_protection: true,
            bypass: false,
            adaptive_level: false,
        }
    }
}

impl EqCurve {
    pub fn flat() -> Self {
        Self::default()
    }

    /// Clamps all gains to `[-12.0, +12.0]`, preamp to `[-18.0, +12.0]`, and intensity to `[0.0, 1.0]`.
    pub fn clamped(&self) -> Self {
        let mut copy = self.clone();
        for gain in &mut copy.bands_db {
            *gain = gain.clamp(MIN_GAIN_DB, MAX_GAIN_DB);
        }
        copy.preamp_db = copy.preamp_db.clamp(-18.0, 12.0);
        copy.intensity = copy.intensity.clamp(0.0, 1.0);
        copy
    }

    pub fn is_effectively_flat(&self) -> bool {
        if self.bypass || self.intensity <= 0.001 {
            return true;
        }
        self.bands_db.iter().all(|g| g.abs() < 0.05) && self.preamp_db.abs() < 0.05
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OperatingMode {
    Manual,
    Auto,
    /// Continuously adapts the track curve to pre-EQ audio.
    Adaptive,
    Personal,
    Bypass,
}

impl OperatingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Auto => "Auto",
            Self::Adaptive => "Adaptive",
            Self::Personal => "Personal",
            Self::Bypass => "Bypass",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackStatus {
    Closed,
    Stopped,
    Paused,
    Playing,
    Unknown,
}

impl PlaybackStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Closed => "Spotify Closed",
            Self::Stopped => "Stopped",
            Self::Paused => "Paused",
            Self::Playing => "Playing",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_art: Option<Vec<u8>>,
    pub playback_status: PlaybackStatus,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub source_app_id: String,
    pub is_podcast: bool,
    pub is_advertisement: bool,
    #[serde(default)]
    pub session_genres: String,
    pub is_remote_connect: bool,
    pub detected_sessions_count: usize,
}

impl Default for TrackInfo {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover_art: None,
            playback_status: PlaybackStatus::Closed,
            position_secs: 0.0,
            duration_secs: 0.0,
            source_app_id: String::new(),
            is_podcast: false,
            is_advertisement: false,
            session_genres: String::new(),
            is_remote_connect: false,
            detected_sessions_count: 0,
        }
    }
}

impl TrackInfo {
    pub fn canonical_key(&self) -> String {
        format!(
            "{}::{}",
            self.artist.trim().to_lowercase(),
            self.title.trim().to_lowercase()
        )
    }

    pub fn has_usable_metadata(&self) -> bool {
        !self.title.trim().is_empty() && !self.is_advertisement
    }
}

/// Origin of the selected curve. Numeric IDs are stable, not priority ranks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ClassificationOrigin {
    /// 1. Custom preset saved by user for this exact track
    UserTrackOverride = 1,
    /// 2. Custom preference saved by user for this album
    UserAlbumOverride = 2,
    /// 3. Specific song match (e.g., Metallica - Nothing Else Matters)
    SpecificSongRule = 3,
    /// 4. Custom preset saved by user for this artist
    UserArtistOverride = 4,
    /// 5. Subgenre match
    SubgenreRule = 5,
    /// 6. Genre match (local rules, cache, or metadata provider)
    GenreRule = 6,
    /// 7. Local audio spectral analysis (Milestone 5/6)
    LocalAudioAnalysis = 7,
    /// 8. Neutral fallback
    NeutralFallback = 8,
    MetadataEq = 9,
    UserGenreOverride = 10,
    UserDeviceOverride = 11,
}

impl ClassificationOrigin {
    pub fn is_override(self) -> bool {
        matches!(
            self,
            Self::UserTrackOverride
                | Self::UserAlbumOverride
                | Self::UserArtistOverride
                | Self::UserGenreOverride
                | Self::UserDeviceOverride
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UserTrackOverride => "Personal Track Override",
            Self::UserAlbumOverride => "Personal Album Override",
            Self::SpecificSongRule => "Song-Specific Profile",
            Self::UserArtistOverride => "Personal Artist Override",
            Self::SubgenreRule => "Subgenre Classification",
            Self::GenreRule => "Genre Classification",
            Self::LocalAudioAnalysis => "Local Audio Analysis",
            Self::NeutralFallback => "Neutral Fallback",
            Self::MetadataEq => "Metadata EQ",
            Self::UserGenreOverride => "Personal Genre Override",
            Self::UserDeviceOverride => "Personal Output Override",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassificationResult {
    /// Snapshot of the matched override. Several bindings can share a preset ID.
    #[serde(default)]
    pub custom_curve: Option<EqCurve>,
    pub primary_genre: String,
    pub secondary_genres: Vec<String>,
    pub subgenre: Option<String>,
    /// Confidence from 0.0 to 1.0.
    pub confidence: f32,
    pub origin: ClassificationOrigin,
    pub preset_id: String,
    pub preset_name: String,
    pub reason: String,
    pub is_conservative_fallback: bool,
}

impl Default for ClassificationResult {
    fn default() -> Self {
        Self {
            custom_curve: None,
            primary_genre: "Neutral".to_string(),
            secondary_genres: Vec::new(),
            subgenre: None,
            confidence: 0.0,
            origin: ClassificationOrigin::NeutralFallback,
            preset_id: "flat".to_string(),
            preset_name: "Flat".to_string(),
            reason: "No active track detected; neutral curve applied.".to_string(),
            is_conservative_fallback: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OverrideScope {
    Track,
    Album,
    Artist,
    Genre,
    Device,
}

impl OverrideScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Album => "Album",
            Self::Artist => "Artist",
            Self::Genre => "Genre",
            Self::Device => "Audio Device",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserOverride {
    pub scope: OverrideScope,
    pub match_key: String,
    pub display_label: String,
    pub preset_id: Option<String>,
    pub custom_curve: Option<EqCurve>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_default: bool,
    pub apo_hooked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackendStatus {
    pub backend_name: String,
    pub connected: bool,
    pub active: bool,
    pub is_simulated: bool,
    pub eq_apo_installed: bool,
    pub eq_apo_include_configured: bool,
    pub eq_apo_writable: bool,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u16>,
    #[serde(default)]
    pub active_output_id: Option<String>,
    pub active_device_name: Option<String>,
    pub config_path: Option<String>,
    pub warning_message: Option<String>,
    pub last_error: Option<String>,
}

impl Default for BackendStatus {
    fn default() -> Self {
        Self {
            backend_name: "Uninitialized".to_string(),
            connected: false,
            active: false,
            is_simulated: false,
            eq_apo_installed: false,
            eq_apo_include_configured: false,
            eq_apo_writable: false,
            sample_rate_hz: None,
            channels: None,
            active_output_id: None,
            active_device_name: None,
            config_path: None,
            warning_message: None,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackMetadataHint {
    pub primary_genre: Option<String>,
    pub subgenre: Option<String>,
    pub secondary_genres: Vec<String>,
    pub tags: Vec<String>,
    pub provider_name: String,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumSnapshot {
    pub available: bool,
    pub is_demo_data: bool,
    /// Magnitude values in dB (normalized 0.0..=1.0 for UI bars) across 24 log-spaced bands.
    pub bands_normalized: Vec<f32>,
    pub rms_dbfs: Option<f32>,
    pub peak_dbfs: Option<f32>,
    pub spectral_centroid_hz: Option<f32>,
    pub source_label: String,
}

impl Default for SpectrumSnapshot {
    fn default() -> Self {
        Self {
            available: false,
            is_demo_data: false,
            bands_normalized: Vec::new(),
            rms_dbfs: None,
            peak_dbfs: None,
            spectral_centroid_hz: None,
            source_label: "Analisi non disponibile".to_string(),
        }
    }
}
