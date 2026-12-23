mod commands;
mod playback;
mod routing;
#[cfg(test)]
mod tests;

use crate::{adaptive, initial_curve, listening, metadata_agent};
use autoeq_audio::apo_format::format_equalizer_apo_config;
use autoeq_classifier::ClassifierEngine;
use autoeq_core::{
    AppConfig, AudioBackend, AudioDeviceInfo, BackendStatus, ClassificationResult, EqCurve,
    MediaSource, OperatingMode, PlaybackStatus, TrackInfo, UserOverride,
};
use autoeq_database::Database;
use autoeq_platform_windows::AppPaths;
use autoeq_presets::PresetLibrary;
use autoeq_spotify::SimulatedMediaController;
use autoeq_ui::{RuntimeUiEvent as Event, UiCommand};
use std::sync::{Arc, mpsc::Sender};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{MissedTickBehavior, interval};

async fn scan_devices(
    backend: &dyn AudioBackend,
    delay: Duration,
) -> autoeq_core::Result<Vec<AudioDeviceInfo>> {
    tokio::time::sleep(delay).await;
    backend.list_devices().await
}

struct Worker {
    paths: AppPaths,
    config: AppConfig,
    dirty: bool,
    presets: PresetLibrary,
    db: Arc<Database>,
    overrides: Vec<UserOverride>,
    backend: Arc<dyn AudioBackend>,
    events: Sender<Event>,
    classifier: ClassifierEngine,
    agent: metadata_agent::Agent,
    agent_status: String,
    api_test: Option<tokio::task::JoinHandle<()>>,
    route: routing::Route,
    track: TrackInfo,
    current: ClassificationResult,
    manual: EqCurve,
    active: EqCurve,
    edited: bool,
    adaptive: Option<adaptive::Session>,
    fft: autoeq_dsp::SpectralAnalyzer,
    profile: listening::ListeningProfile,
}

async fn snapshot(media: &dyn MediaSource, wait: bool) -> autoeq_core::Result<TrackInfo> {
    if wait {
        let _ = media.wait_for_change(Duration::from_secs(1)).await;
    }
    media.current_track().await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_background_worker(
    paths: AppPaths,
    config: AppConfig,
    presets: PresetLibrary,
    db: Arc<Database>,
    overrides: Vec<UserOverride>,
    media: Arc<dyn MediaSource>,
    sim_controller: Option<SimulatedMediaController>,
    sim_playlist: Vec<TrackInfo>,
    backend: Arc<dyn AudioBackend>,
    mut cmd_rx: UnboundedReceiver<UiCommand>,
    events: Sender<Event>,
) {
    let active = initial_curve(&config);
    let mut worker = Worker {
        agent: metadata_agent::Agent::with_catalog(&paths.data_dir),
        manual: EqCurve {
            bypass: false,
            ..active.clone()
        },
        active,
        paths,
        config,
        presets,
        db,
        overrides,
        backend,
        events,
        dirty: false,
        classifier: ClassifierEngine::new(),
        agent_status: String::new(),
        api_test: None,
        route: Default::default(),
        track: Default::default(),
        current: Default::default(),
        edited: false,
        adaptive: None,
        fft: autoeq_dsp::SpectralAnalyzer::new(),
        profile: Default::default(),
    };
    worker.apply().await;
    // Keep in-flight GSMTC reads alive across UI commands, including cover downloads.
    let pending = snapshot(media.as_ref(), false);
    tokio::pin!(pending);
    let mut ticks = interval(Duration::from_millis(250));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let backend = Arc::clone(&worker.backend);
    let scan = scan_devices(backend.as_ref(), Duration::ZERO);
    tokio::pin!(scan);
    loop {
        tokio::select! {
            command = cmd_rx.recv() => match command {
                None => break,
                Some(UiCommand::SimulatedSelectTrack(idx)) => {
                    if let (Some(ctrl), Some(t)) = (&sim_controller, sim_playlist.get(idx)) {
                        ctrl.set_track_async(t.clone()).await;
                        pending.set(snapshot(media.as_ref(), false));
                    }
                }
                Some(UiCommand::RouteAudio(source)) => {
                    worker.route_audio(source).await;
                    scan.set(scan_devices(backend.as_ref(), Duration::ZERO));
                }
                Some(UiCommand::RefreshBackend) => {
                    scan.set(scan_devices(backend.as_ref(), Duration::ZERO));
                }
                Some(command) => worker.command(command).await,
            },
            result = &mut pending => {
                match result {
                    Ok(track) => worker.observe(track).await,
                    Err(err) => {
                        tracing::warn!(%err, "Media read failed");
                        if worker.adaptive.is_some() {
                            worker.observe(TrackInfo::default()).await;
                        }
                    }
                }
                if let Some(ctrl) = &sim_controller {
                    ctrl.advance_position(1.0).await;
                }
                pending.set(snapshot(media.as_ref(), true));
            }
            result = &mut scan => {
                match result {
                    Ok(list) => worker.refresh_route(list).await,
                    Err(e) => worker.toast(format!("Audio devices unavailable: {e}"), true),
                }
                scan.set(scan_devices(backend.as_ref(), Duration::from_secs(2)));
            }
            _ = ticks.tick() => {
                worker.flush();
                worker.tick().await;
            }
        }
    }
    worker.flush();
}

impl Worker {
    fn toast(&self, message: String, is_error: bool) {
        let _ = self.events.send(Event::Toast { message, is_error });
    }

    fn flush(&mut self) {
        if std::mem::take(&mut self.dirty)
            && let Err(e) = self.config.save_to_file(&self.paths.config_file)
        {
            self.toast(format!("Could not save settings: {e}"), true);
        }
    }

    async fn apply(&self) {
        if let Err(e) = self.backend.apply_curve(&self.active).await {
            self.toast(format!("Audio backend error: {e}"), true);
        }
    }
}
