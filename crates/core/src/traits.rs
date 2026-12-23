use crate::{AudioDeviceInfo, BackendStatus, EqCurve, Result, TrackInfo, TrackMetadataHint};
use async_trait::async_trait;

/// One mono pre-EQ window, timestamped at capture so a paused UI can discard stale audio.
pub struct SpectrumWindow {
    pub captured_at: std::time::Instant,
    pub rate: u32,
    pub samples: [f32; 2048],
}

/// Longer pre-EQ window to resolve low octaves even at 96 kHz.
pub struct AdaptiveWindow {
    pub captured_at: std::time::Instant,
    pub rate: u32,
    pub samples: [f32; 8192],
}

/// Abstraction over native and simulated audio equalization backends.
#[async_trait]
pub trait AudioBackend: Send + Sync {
    fn name(&self) -> &str;

    /// Drain short pre-EQ mono windows for analysis outside the audio thread.
    fn take_analysis_windows(&self) -> Vec<(u32, [f32; 2048])> {
        Vec::new()
    }

    /// Non-blocking display feed, independent of the per-song listening profile.
    fn take_spectrum_window(&self) -> Option<SpectrumWindow> {
        None
    }

    fn take_adaptive_windows(&self) -> Vec<AdaptiveWindow> {
        Vec::new()
    }

    /// Most recent gain applied by the render thread, including peak limiting.
    fn take_render_gain_db(&self) -> Option<f32> {
        None
    }

    async fn transition_curve(&self, curve: &EqCurve) -> Result<()> {
        self.apply_curve(curve).await
    }

    /// Start routing from a render endpoint, or stop when no source is supplied.
    async fn route_audio(&self, _source: Option<String>) -> Result<BackendStatus> {
        self.inspect_status().await
    }

    /// Checks environment availability, permissions, and current status.
    async fn inspect_status(&self) -> Result<BackendStatus>;

    /// Lists available audio output devices.
    async fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>>;

    /// Applies an EQ curve (or neutral curve when bypassed).
    async fn apply_curve(&self, curve: &EqCurve) -> Result<()>;

    /// Restores a flat/neutral EQ configuration without deleting user backups.
    async fn restore_neutral(&self) -> Result<()>;

    /// Installs non-destructive include hook (e.g., Equalizer APO `Include: autoeq.txt`)
    /// after backing up original config. Requires explicit user confirmation.
    async fn setup_integration(&self) -> Result<BackendStatus>;
}

/// Abstraction over media playback detection (Windows GSMTC for Spotify Desktop,
/// or simulated media source in tests / Docker containers).
#[async_trait]
pub trait MediaSource: Send + Sync {
    fn name(&self) -> &str;

    /// Fetches the current snapshot of Spotify playback and metadata.
    async fn current_track(&self) -> Result<TrackInfo>;

    /// Waits until a media event occurs or the fallback timeout expires.
    async fn wait_for_change(&self, fallback_timeout: std::time::Duration) -> Result<()>;
}

/// Abstraction over genre/style metadata lookup providers
/// (local knowledge base, MusicBrainz, Last.fm, SQLite cache).
#[async_trait]
pub trait MetadataProvider: Send + Sync {
    fn name(&self) -> &str;

    async fn lookup_track(
        &self,
        artist: &str,
        title: &str,
        album: Option<&str>,
    ) -> Result<Option<TrackMetadataHint>>;
}
