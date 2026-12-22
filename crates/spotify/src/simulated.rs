use async_trait::async_trait;
use autoeq_core::{MediaSource, PlaybackStatus, Result, TrackInfo};
use std::sync::Arc;
use tokio::sync::{Notify, RwLock};
use tokio::time::{Duration, timeout};

/// Thread-safe handle allowing tests or the container UI to control the simulated Spotify deck.
#[derive(Clone)]
pub struct SimulatedMediaController {
    state: Arc<RwLock<TrackInfo>>,
    notify: Arc<Notify>,
}

impl SimulatedMediaController {
    pub fn set_track(&self, track: TrackInfo) {
        if let Ok(mut guard) = self.state.try_write() {
            *guard = track;
            self.notify.notify_waiters();
        }
    }

    pub async fn set_track_async(&self, track: TrackInfo) {
        let mut guard = self.state.write().await;
        *guard = track;
        self.notify.notify_waiters();
    }

    pub async fn advance_position(&self, delta_secs: f64) {
        let mut guard = self.state.write().await;
        if guard.playback_status == PlaybackStatus::Playing && guard.duration_secs > 0.0 {
            guard.position_secs = (guard.position_secs + delta_secs) % guard.duration_secs;
        }
    }
}

/// Cross-platform simulated Spotify media source for Linux/Docker development and automated tests.
pub struct SimulatedMediaSource {
    state: Arc<RwLock<TrackInfo>>,
    notify: Arc<Notify>,
}

impl SimulatedMediaSource {
    pub fn new(initial: TrackInfo) -> (Self, SimulatedMediaController) {
        let state = Arc::new(RwLock::new(initial));
        let notify = Arc::new(Notify::new());
        let controller = SimulatedMediaController {
            state: Arc::clone(&state),
            notify: Arc::clone(&notify),
        };
        (Self { state, notify }, controller)
    }
}

#[async_trait]
impl MediaSource for SimulatedMediaSource {
    fn name(&self) -> &str {
        "Simulated Spotify Deck (Container/Test)"
    }

    async fn current_track(&self) -> Result<TrackInfo> {
        let guard = self.state.read().await;
        Ok(guard.clone())
    }

    async fn wait_for_change(&self, fallback_timeout: Duration) -> Result<()> {
        let _ = timeout(fallback_timeout, self.notify.notified()).await;
        Ok(())
    }
}

/// Reference tracks matching the AutoEQ specification for interactive testing inside containers.
pub fn demo_playlist() -> Vec<TrackInfo> {
    vec![
        TrackInfo {
            title: "Master of Puppets".into(),
            artist: "Metallica".into(),
            album: "Master of Puppets (Remastered)".into(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 142.0,
            duration_secs: 515.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "Nothing Else Matters".into(),
            artist: "Metallica".into(),
            album: "Metallica".into(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 95.0,
            duration_secs: 388.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "One More Time".into(),
            artist: "Daft Punk".into(),
            album: "Discovery".into(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 76.0,
            duration_secs: 320.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "Hello".into(),
            artist: "Adele".into(),
            album: "25".into(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 64.0,
            duration_secs: 295.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "Comfortably Numb".into(),
            artist: "Pink Floyd".into(),
            album: "The Wall".into(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 210.0,
            duration_secs: 382.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "Episode 42: Studio Acoustics".into(),
            artist: "Sound Engineering Podcast".into(),
            album: "Sound Engineering Podcast".into(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 320.0,
            duration_secs: 2400.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            is_podcast: true,
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "Advertisement".into(),
            artist: String::new(),
            album: String::new(),
            playback_status: PlaybackStatus::Playing,
            position_secs: 8.0,
            duration_secs: 30.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            is_advertisement: true,
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            title: "Master of Puppets".into(),
            artist: "Metallica".into(),
            album: "Master of Puppets".into(),
            playback_status: PlaybackStatus::Paused,
            position_secs: 142.0,
            duration_secs: 515.0,
            source_app_id: "Spotify.exe (Simulated)".into(),
            detected_sessions_count: 1,
            ..Default::default()
        },
        TrackInfo {
            playback_status: PlaybackStatus::Closed,
            source_app_id: "Spotify.exe (Simulated)".into(),
            ..Default::default()
        },
    ]
}
