#![cfg_attr(windows, windows_subsystem = "windows")]

mod adaptive;
mod listening;
mod metadata_agent;
use autoeq_audio::{
    SimulatedAudioBackend, apo_format::format_equalizer_apo_config, generate_test_wav,
    process_wav_with_curve,
};
use autoeq_classifier::ClassifierEngine;
use autoeq_core::{
    AppConfig, AudioBackend, ClassificationResult, EqCurve, MediaSource, OperatingMode,
    OverrideScope, PlaybackStatus, SpectrumSnapshot, TrackInfo, UserOverride,
};
use autoeq_database::Database;

use autoeq_platform_windows::{
    AppPaths, SingleInstanceGuard, TrayAction, TrayController, is_autostart_enabled, set_autostart,
};
use autoeq_presets::PresetLibrary;
use autoeq_spotify::{SimulatedMediaController, SimulatedMediaSource, demo_playlist};
use autoeq_ui::{AbSlot, AutoEqApp, AutoEqUiState, RuntimeUiEvent, UiCommand, UiNavTab};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use tracing_subscriber::EnvFilter;

#[cfg(windows)]
fn window_icon() -> image::ImageResult<egui::IconData> {
    let icon = image::load_from_memory_with_format(
        include_bytes!("../../../assets/rickroll.ico"),
        image::ImageFormat::Ico,
    )?
    .into_rgba8();
    Ok(egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    })
}

#[cfg(windows)]
#[test]
fn window_icon_decodes_at_full_size() -> image::ImageResult<()> {
    let icon = window_icon()?;
    assert_eq!((icon.width, icon.height), (256, 256));
    Ok(())
}

fn main() -> eframe::Result<()> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,autoeq=debug"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let paths = AppPaths::resolve();
    if let Err(err) = paths.ensure_dirs() {
        tracing::error!(%err, "Failed to initialize AppData directories");
    }

    let _instance_guard = match SingleInstanceGuard::acquire(&paths.data_dir) {
        Ok(g) => Some(g),
        Err(msg) => {
            tracing::error!("{msg}");
            return Ok(());
        }
    };

    let mut config = AppConfig::load_or_default(&paths.config_file);
    if cfg!(target_os = "windows") {
        config.autostart_windows = is_autostart_enabled();
    }

    let presets = PresetLibrary::load_with_builtins(Some(&paths.user_presets_dir));
    let preset_vec: Vec<_> = presets.all().into_iter().cloned().collect();

    let db = match Database::open(&paths.database_file) {
        Ok(d) => Arc::new(d),
        Err(err) => {
            tracing::error!(%err, "Failed to open SQLite database; falling back to in-memory");
            match Database::open_in_memory() {
                Ok(d) => Arc::new(d),
                Err(e) => {
                    tracing::error!(%e, "Fatal: cannot initialize SQLite");
                    return Ok(());
                }
            }
        }
    };

    let overrides = db.list_overrides().unwrap_or_default();
    let pref_events = db.list_preference_events().unwrap_or_default();

    let force_sim = std::env::args_os().skip(1).any(|arg| arg == "--simulate")
        || std::env::var("AUTOEQ_CONTAINER").ok().as_deref() == Some("1")
        || std::env::var("AUTOEQ_SIMULATE").ok().as_deref() == Some("1")
        || !cfg!(target_os = "windows");

    let playlist = demo_playlist();
    let sim_labels: Vec<String> = playlist
        .iter()
        .map(|t| {
            if t.playback_status == PlaybackStatus::Closed {
                "Closed".to_string()
            } else if t.playback_status == PlaybackStatus::Paused {
                "Paused".to_string()
            } else if t.is_advertisement {
                "Ad".to_string()
            } else if t.is_podcast {
                "Podcast".to_string()
            } else {
                format!("{} - {}", t.artist, t.title)
            }
        })
        .collect();

    let (cmd_tx, cmd_rx) = channel::<UiCommand>();
    let (event_tx, event_rx) = channel::<RuntimeUiEvent>();

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .build()
    {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(%err, "Failed to create Tokio runtime");
            return Ok(());
        }
    };

    let (media_source, sim_controller): (Arc<dyn MediaSource>, Option<SimulatedMediaController>) =
        if force_sim {
            let initial = playlist.first().cloned().unwrap_or_default();
            let (src, ctrl) = SimulatedMediaSource::new(initial);
            (Arc::new(src), Some(ctrl))
        } else {
            #[cfg(target_os = "windows")]
            {
                (Arc::new(autoeq_spotify::GsmtcMediaSource::new()), None)
            }
            #[cfg(not(target_os = "windows"))]
            {
                let initial = playlist.first().cloned().unwrap_or_default();
                let (src, ctrl) = SimulatedMediaSource::new(initial);
                (Arc::new(src), Some(ctrl))
            }
        };

    let audio_backend: Arc<dyn AudioBackend> = if force_sim {
        Arc::new(SimulatedAudioBackend::new(paths.data_dir.clone()))
    } else {
        #[cfg(target_os = "windows")]
        {
            Arc::new(autoeq_audio::native::NativeBackend::default())
        }
        #[cfg(not(target_os = "windows"))]
        {
            Arc::new(SimulatedAudioBackend::new(paths.data_dir.clone()))
        }
    };

    let tray = TrayController::create();

    let worker_paths = paths.clone();
    let worker_config = config.clone();
    let worker_overrides = overrides.clone();
    let worker_db = Arc::clone(&db);
    let worker_backend = Arc::clone(&audio_backend);
    let worker_event_tx = event_tx.clone();
    let worker_presets = presets.clone();
    let worker_playlist = playlist.clone();

    let shutdown_backend = Arc::clone(&audio_backend);
    let rt_handle = rt.handle().clone();

    rt.spawn(async move {
        run_background_worker(
            worker_paths,
            worker_config,
            worker_presets,
            worker_db,
            worker_overrides,
            media_source,
            sim_controller,
            worker_playlist,
            worker_backend,
            cmd_rx,
            worker_event_tx,
        )
        .await;
    });

    let initial_curve = EqCurve {
        intensity: config.intensity,
        auto_headroom: config.auto_headroom,
        clipping_protection: config.clipping_protection,
        bypass: !config.global_enabled || config.mode == OperatingMode::Bypass,
        ..Default::default()
    };

    let ui_state = AutoEqUiState {
        adaptive: None,
        lastfm_key_draft: None,
        mb_test: String::new(),
        agent_status: "Initializing".into(),
        active_tab: UiNavTab::Dashboard,
        config,
        track: TrackInfo::default(),
        classification: ClassificationResult::default(),
        curve_a: initial_curve.clone(),
        curve_b: EqCurve::flat(),
        active_slot: AbSlot::A,
        backend_status: Default::default(),
        devices: Vec::new(),
        presets: preset_vec,
        overrides,
        preference_events: pref_events,
        spectrum: SpectrumSnapshot::default(),
        apo_preview: format_equalizer_apo_config(&initial_curve),
        logs: VecDeque::from([
            format!(
                "AutoEQ initialized (config: {})",
                paths.config_file.display()
            ),
            format!(
                "Mode: {}",
                if force_sim {
                    "Container / Simulated Media & Audio Backend"
                } else {
                    "Native Windows (GSMTC + Equalizer APO)"
                }
            ),
        ]),
        toast: None,
        preset_search: String::new(),
        artist_search: String::new(),
        save_modal_open: false,
        save_preset_name: String::new(),
        save_override_scope: OverrideScope::Track,
        wizard_open: false,
        is_simulated_media: force_sim,
        sim_playlist_labels: sim_labels,
        local_wav_input: paths.data_dir.join("test_signal.wav").display().to_string(),
        local_wav_output: paths
            .data_dir
            .join("test_signal_eq.wav")
            .display()
            .to_string(),
        local_dsp_report: None,
        test_signal_kind: autoeq_audio::TestSignalKind::MultiBandMusicSim,
        demo_phase: 0.0,
    };

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1160.0, 760.0])
        .with_min_inner_size([920.0, 620.0])
        .with_title("AutoEQ — Intelligent Adaptive Equalizer");
    #[cfg(windows)]
    let viewport = match window_icon() {
        Ok(icon) => viewport.with_icon(icon),
        Err(err) => {
            tracing::warn!(%err, "Could not decode window icon");
            viewport
        }
    };
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let tray_cmd_tx = cmd_tx.clone();
    let app = AutoEqApp::new(ui_state, cmd_tx, event_rx, audio_backend);
    let tray_wrapper = TrayUiBridge {
        inner: app,
        tray,
        cmd_tx: tray_cmd_tx,
    };

    let res = eframe::run_native(
        "AutoEQ",
        native_options,
        Box::new(move |_cc| Ok(Box::new(tray_wrapper))),
    );

    // Safe shutdown: restore neutral curve so Windows audio is not left modified.
    let _ = rt_handle.block_on(async move { shutdown_backend.restore_neutral().await });
    res
}

struct TrayUiBridge {
    inner: AutoEqApp,
    tray: Option<TrayController>,
    cmd_tx: Sender<UiCommand>,
}

impl eframe::App for TrayUiBridge {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(tray) = &self.tray {
            for action in tray.poll_actions() {
                match action {
                    TrayAction::ShowWindow => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    TrayAction::ToggleBypass => {
                        let _ = self.cmd_tx.send(UiCommand::SetMode(OperatingMode::Bypass));
                    }
                    TrayAction::Quit => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        self.inner.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.inner.ui(ui, frame);
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_background_worker(
    paths: AppPaths,
    mut config: AppConfig,
    mut presets: PresetLibrary,
    db: Arc<Database>,
    mut overrides: Vec<UserOverride>,
    media: Arc<dyn MediaSource>,
    sim_controller: Option<SimulatedMediaController>,
    sim_playlist: Vec<TrackInfo>,
    backend: Arc<dyn AudioBackend>,
    cmd_rx: Receiver<UiCommand>,
    event_tx: Sender<RuntimeUiEvent>,
) {
    let classifier = ClassifierEngine::new();
    let mut api_test: Option<tokio::task::JoinHandle<()>> = None;
    let mut agent_status = String::new();
    let mut agent = metadata_agent::Agent::with_catalog(&paths.data_dir);
    let mut current = ClassificationResult::default();
    let mut user_edited = false;
    let mut manual_curve = EqCurve {
        intensity: config.intensity,
        auto_headroom: config.auto_headroom,
        clipping_protection: config.clipping_protection,
        bypass: !config.global_enabled || config.mode == OperatingMode::Bypass,
        ..Default::default()
    };
    let mut active_curve = manual_curve.clone();
    let mut adaptive: Option<adaptive::Session> = None;
    let mut fft = autoeq_dsp::SpectralAnalyzer::new();
    let mut profile = listening::ListeningProfile::default();
    let mut last_track_key = String::new();
    let mut last_genres = String::new();
    let mut last_status = PlaybackStatus::Unknown;

    let refresh_backend =
        |backend: Arc<dyn AudioBackend>, event_tx: Sender<RuntimeUiEvent>, curve: EqCurve| {
            tokio::spawn(async move {
                let status = backend.inspect_status().await.unwrap_or_default();
                let devices = backend.list_devices().await.unwrap_or_default();
                let apo_preview = format_equalizer_apo_config(&curve);
                let _ = event_tx.send(RuntimeUiEvent::BackendUpdated {
                    status,
                    devices,
                    apo_preview,
                });
            });
        };

    let _ = backend.apply_curve(&active_curve).await;
    refresh_backend(Arc::clone(&backend), event_tx.clone(), active_curve.clone());

    loop {
        // Coalesce slider updates into one settings write per media tick.
        let mut settings_dirty = false;
        // Drain pending UI commands non-blockingly
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                UiCommand::UpdateCurve(c) => {
                    user_edited |= c.bands_db != active_curve.bands_db
                        || c.preamp_db != active_curve.preamp_db;
                    manual_curve = c.clamped();
                    active_curve = manual_curve.clone();
                    config.intensity = active_curve.intensity;
                    config.auto_headroom = active_curve.auto_headroom;
                    config.clipping_protection = active_curve.clipping_protection;
                    let _ = config.save_to_file(&paths.config_file);
                    apply_and_notify(&backend, &event_tx, &active_curve).await;
                }
                UiCommand::SetMode(mode) => {
                    config.mode = mode;
                    let _ = config.save_to_file(&paths.config_file);
                    last_track_key.clear();
                    let _ = event_tx.send(RuntimeUiEvent::LogLine(format!(
                        "Operating mode switched to {}",
                        mode.label()
                    )));
                    if mode == OperatingMode::Bypass {
                        active_curve.bypass = true;
                        apply_and_notify(&backend, &event_tx, &active_curve).await;
                    }
                }
                UiCommand::SetGlobalEnabled(enabled) => {
                    config.global_enabled = enabled;
                    last_track_key.clear();
                    let _ = config.save_to_file(&paths.config_file);
                    active_curve.bypass = !enabled || config.mode == OperatingMode::Bypass;
                    apply_and_notify(&backend, &event_tx, &active_curve).await;
                }
                UiCommand::SelectPreset(id) => {
                    if let Some(p) = presets.get(&id) {
                        user_edited = true;
                        manual_curve = p.to_eq_curve(Some(config.intensity));
                        manual_curve.auto_headroom = config.auto_headroom;
                        manual_curve.clipping_protection = config.clipping_protection;
                        manual_curve.bypass =
                            !config.global_enabled || config.mode == OperatingMode::Bypass;
                        active_curve = manual_curve.clone();
                        apply_and_notify(&backend, &event_tx, &active_curve).await;
                        let _ = event_tx.send(RuntimeUiEvent::Toast {
                            message: format!("Applied preset '{}'", p.name),
                            is_error: false,
                        });
                    }
                }
                UiCommand::SaveUserPreset(preset) => {
                    match presets.upsert_user_preset(preset.clone(), Some(&paths.user_presets_dir))
                    {
                        Ok(()) => {
                            let all: Vec<_> = presets.all().into_iter().cloned().collect();
                            let _ = event_tx.send(RuntimeUiEvent::PresetsUpdated(all));
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Saved preset '{}'", preset.name),
                                is_error: false,
                            });
                        }
                        Err(err) => {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Failed to save preset: {err}"),
                                is_error: true,
                            });
                        }
                    }
                }
                UiCommand::SaveOverride {
                    scope,
                    match_key,
                    display_label,
                    preset_id,
                    custom_curve,
                } => {
                    let ov = UserOverride {
                        scope,
                        match_key,
                        display_label: display_label.clone(),
                        preset_id,
                        custom_curve,
                        updated_at: String::new(),
                    };
                    if let Err(err) = db.upsert_override(&ov) {
                        let _ = event_tx.send(RuntimeUiEvent::Toast {
                            message: format!("Database error: {err}"),
                            is_error: true,
                        });
                    } else {
                        last_track_key.clear();
                        overrides = db.list_overrides().unwrap_or_default();
                        let preference_events = db.list_preference_events().unwrap_or_default();
                        let _ = event_tx.send(RuntimeUiEvent::OverridesUpdated {
                            overrides: overrides.clone(),
                            preference_events,
                        });
                        let _ = event_tx.send(RuntimeUiEvent::Toast {
                            message: format!(
                                "Saved {} override for '{}'",
                                scope.label(),
                                display_label
                            ),
                            is_error: false,
                        });
                    }
                }
                UiCommand::DeleteOverride { scope, match_key } => {
                    let _ = db.delete_override(scope, &match_key);
                    last_track_key.clear();
                    overrides = db.list_overrides().unwrap_or_default();
                    let preference_events = db.list_preference_events().unwrap_or_default();
                    let _ = event_tx.send(RuntimeUiEvent::OverridesUpdated {
                        overrides: overrides.clone(),
                        preference_events,
                    });
                }
                UiCommand::ImportPresetPath(path) => {
                    match presets.import_from_file(&path, Some(&paths.user_presets_dir)) {
                        Ok(p) => {
                            let all: Vec<_> = presets.all().into_iter().cloned().collect();
                            let _ = event_tx.send(RuntimeUiEvent::PresetsUpdated(all));
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Imported preset '{}'", p.name),
                                is_error: false,
                            });
                        }
                        Err(err) => {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Import failed: {err}"),
                                is_error: true,
                            });
                        }
                    }
                }
                UiCommand::ExportPresetPath { preset, path } => {
                    match preset.export_to_file(&path) {
                        Ok(()) => {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Exported preset to {}", path.display()),
                                is_error: false,
                            });
                        }
                        Err(err) => {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Export failed: {err}"),
                                is_error: true,
                            });
                        }
                    }
                }
                UiCommand::RouteAudio(source) => {
                    // Do not seed a new stream with a correction from the old source.
                    if let Some(session) = &adaptive
                        && !user_edited
                        && config.mode == OperatingMode::Adaptive
                        && config.global_enabled
                    {
                        active_curve = session.base().clone();
                        let _ = backend.apply_curve(&active_curve).await;
                        last_track_key.clear();
                    }
                    match backend.route_audio(source).await {
                        Ok(status) => {
                            profile = listening::ListeningProfile::default();
                            if !user_edited {
                                last_track_key.clear();
                            }
                            let devices = backend.list_devices().await.unwrap_or_default();
                            let _ = event_tx.send(RuntimeUiEvent::BackendUpdated {
                                status,
                                devices,
                                apo_preview: format_equalizer_apo_config(&active_curve),
                            });
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: "Audio routing updated.".to_string(),
                                is_error: false,
                            });
                        }
                        Err(err) => {
                            refresh_backend(
                                Arc::clone(&backend),
                                event_tx.clone(),
                                active_curve.clone(),
                            );
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Routing failed: {err}"),
                                is_error: true,
                            });
                        }
                    }
                }
                UiCommand::RestoreNeutral => {
                    if config.mode == OperatingMode::Adaptive {
                        user_edited = true;
                        active_curve = EqCurve::flat();
                    }
                    let _ = backend.restore_neutral().await;
                    let _ = event_tx.send(RuntimeUiEvent::Toast {
                        message: "Restored neutral EQ curve.".to_string(),
                        is_error: false,
                    });
                }
                UiCommand::RefreshBackend => {
                    refresh_backend(Arc::clone(&backend), event_tx.clone(), active_curve.clone());
                }
                UiCommand::TestMusicBrainz => {
                    if config.collect_metadata
                        && config.enable_musicbrainz
                        && api_test.as_ref().is_none_or(|t| t.is_finished())
                    {
                        let tx = event_tx.clone();
                        let timeout = Duration::from_secs(config.agent_timeout_secs.clamp(1, 30));
                        let _ = tx.send(RuntimeUiEvent::MusicBrainzTest("Testing...".into()));
                        api_test = Some(tokio::spawn(async move {
                            let client = autoeq_metadata::MusicBrainzProvider::new(true);
                            let result =
                                match tokio::time::timeout(timeout, client.test_api()).await {
                                    Ok(Ok(())) => "MusicBrainz connected".into(),
                                    Ok(Err(err)) => format!("Test failed - {err}"),
                                    Err(_) => "Test timed out".into(),
                                };
                            let _ = tx.send(RuntimeUiEvent::MusicBrainzTest(result));
                        }));
                    }
                }
                UiCommand::UpdateConfig(new_cfg) => {
                    if (!new_cfg.collect_metadata || !new_cfg.enable_musicbrainz)
                        && let Some(test) = api_test.take()
                    {
                        test.abort();
                        let _ = event_tx.send(RuntimeUiEvent::MusicBrainzTest(String::new()));
                    }
                    if cfg!(target_os = "windows")
                        && new_cfg.autostart_windows != config.autostart_windows
                    {
                        let _ = set_autostart(new_cfg.autostart_windows);
                    }
                    if new_cfg.mode != config.mode
                        || new_cfg.global_enabled != config.global_enabled
                        || new_cfg.metadata_eq != config.metadata_eq
                        || (new_cfg.intensity != config.intensity && adaptive.is_none())
                    {
                        last_track_key.clear();
                    }
                    if new_cfg.metadata_cache_days != config.metadata_cache_days
                        || new_cfg.agent_timeout_secs != config.agent_timeout_secs
                        || new_cfg.reuse_cached_tags != config.reuse_cached_tags
                        || new_cfg.lastfm_first != config.lastfm_first
                        || new_cfg.collect_metadata != config.collect_metadata
                        || new_cfg.enable_catalog != config.enable_catalog
                        || new_cfg.metadata_eq.minimum_confidence
                            != config.metadata_eq.minimum_confidence
                        || new_cfg.metadata_eq.enabled != config.metadata_eq.enabled
                        || new_cfg.enable_musicbrainz != config.enable_musicbrainz
                        || new_cfg.enable_lastfm != config.enable_lastfm
                        || new_cfg.lastfm_api_key != config.lastfm_api_key
                    {
                        agent.reset_providers();
                        last_track_key.clear();
                    }
                    config = new_cfg;
                    settings_dirty = true;
                }
                UiCommand::ExportPersonalData(path) => match db.export_all_json() {
                    Ok(json) => {
                        if let Err(err) = std::fs::write(&path, json) {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Export failed: {err}"),
                                is_error: true,
                            });
                        } else {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Personal data exported to {}", path.display()),
                                is_error: false,
                            });
                        }
                    }
                    Err(err) => {
                        let _ = event_tx.send(RuntimeUiEvent::Toast {
                            message: format!("Export failed: {err}"),
                            is_error: true,
                        });
                    }
                },
                UiCommand::WipePersonalData => {
                    if let Err(err) = agent.wipe(&db) {
                        let _ = event_tx.send(RuntimeUiEvent::Toast {
                            message: err.to_string(),
                            is_error: true,
                        });
                        continue;
                    }
                    overrides.clear();
                    last_track_key.clear();
                    let _ = event_tx.send(RuntimeUiEvent::OverridesUpdated {
                        overrides: Vec::new(),
                        preference_events: Vec::new(),
                    });
                    let _ = event_tx.send(RuntimeUiEvent::Toast {
                        message: "Deleted all personal overrides, cache, and history.".to_string(),
                        is_error: false,
                    });
                }
                UiCommand::SimulatedSelectTrack(idx) => {
                    if let (Some(ctrl), Some(track)) = (&sim_controller, sim_playlist.get(idx)) {
                        ctrl.set_track_async(track.clone()).await;
                    }
                }
                UiCommand::RunLocalFileDsp {
                    input_path,
                    output_path,
                } => {
                    let curve_snapshot = active_curve.clone();
                    match process_wav_with_curve(
                        &input_path,
                        output_path.as_deref(),
                        &curve_snapshot,
                    ) {
                        Ok(report) => {
                            let _ = event_tx.send(RuntimeUiEvent::LogLine(format!(
                                "Local DSP processed '{}' -> clipped={}",
                                report.input_path, report.metrics.clipped_samples
                            )));
                            let _ = event_tx.send(RuntimeUiEvent::LocalDspCompleted(report));
                        }
                        Err(err) => {
                            let _ = event_tx.send(RuntimeUiEvent::Toast {
                                message: format!("Local DSP error: {err}"),
                                is_error: true,
                            });
                        }
                    }
                }
                UiCommand::GenerateAndRunTestWav { kind } => {
                    let in_wav = paths.data_dir.join("test_signal.wav");
                    let out_wav = paths.data_dir.join("test_signal_eq.wav");
                    let curve_snapshot = active_curve.clone();
                    if let Err(err) = generate_test_wav(&in_wav, kind, 2.0) {
                        let _ = event_tx.send(RuntimeUiEvent::Toast {
                            message: format!("Failed to generate test WAV: {err}"),
                            is_error: true,
                        });
                    } else {
                        match process_wav_with_curve(&in_wav, Some(&out_wav), &curve_snapshot) {
                            Ok(report) => {
                                let _ = event_tx.send(RuntimeUiEvent::LogLine(format!(
                                    "Generated & processed {} -> out_rms={:.1} dBFS",
                                    kind.label(),
                                    report.metrics.output_rms_dbfs
                                )));
                                let _ = event_tx.send(RuntimeUiEvent::LocalDspCompleted(report));
                            }
                            Err(err) => {
                                let _ = event_tx.send(RuntimeUiEvent::Toast {
                                    message: format!("Local DSP error: {err}"),
                                    is_error: true,
                                });
                            }
                        }
                    }
                }
            }
        }

        if settings_dirty && let Err(err) = config.save_to_file(&paths.config_file) {
            let _ = event_tx.send(RuntimeUiEvent::Toast {
                message: format!("Could not save settings: {err}"),
                is_error: true,
            });
        }

        // Poll / react to media state
        let mut adapt = false;
        if let Ok(track) = media.current_track().await {
            let track_key = format!(
                "{}|{}|{:?}|{:?}",
                track.canonical_key(),
                track.album,
                track.is_podcast,
                track.is_advertisement
            );
            let status_changed = track.playback_status != last_status;
            let track_changed = track_key != last_track_key;

            agent.observe(&track, &config, &db);
            let windows = backend.take_analysis_windows();
            let listen = config.global_enabled
                && config.metadata_eq.enabled
                && matches!(
                    config.mode,
                    OperatingMode::Auto | OperatingMode::Personal | OperatingMode::Adaptive
                )
                && track.playback_status == PlaybackStatus::Playing
                && track.has_usable_metadata()
                && !track.is_podcast;
            if track_changed {
                profile = listening::ListeningProfile::default();
            }
            let ready = listen
                && !track_changed
                && !status_changed
                && !user_edited
                && current.origin == autoeq_core::ClassificationOrigin::NeutralFallback
                && profile.observe(&mut fft, windows);
            let enriched = agent.poll() || ready || track.session_genres != last_genres;
            last_genres.clone_from(&track.session_genres);
            if track_changed {
                user_edited = false;
            }
            if track_changed || status_changed || enriched {
                last_track_key = track_key;
                last_status = track.playback_status;
                // Keep local and remote evidence independent. Otherwise a matching
                // provider tag would replace the local genre before blending.
                let hint = agent.hint.as_ref();
                let mut classification = if config.metadata_eq.enabled
                    && !matches!(config.mode, OperatingMode::Manual | OperatingMode::Bypass)
                {
                    classifier.local_context(&track, &overrides, &presets)
                } else {
                    classifier.classify(&track, &overrides, hint, None, &presets)
                };
                let mut generated = autoeq_classifier::metadata_eq::calculate(
                    &track,
                    &mut classification,
                    hint,
                    &config,
                );

                if listen
                    && generated.is_some()
                    && classification.origin == autoeq_core::ClassificationOrigin::NeutralFallback
                {
                    if let Some(curve) = profile.curve(&mut classification, &config) {
                        generated = Some(curve);
                    } else {
                        classification.reason =
                            "No matching tags. Waiting for audio from the selected source.".into();
                    }
                }
                let changed = classification != current;
                current = classification;
                if track_changed
                    || status_changed
                    || (enriched
                        && !user_edited
                        && config.global_enabled
                        && matches!(
                            config.mode,
                            OperatingMode::Auto | OperatingMode::Personal | OperatingMode::Adaptive
                        ))
                {
                    let should_neutralize = !config.global_enabled
                        || config.mode == OperatingMode::Bypass
                        || (config.pause_neutral_eq
                            && !matches!(track.playback_status, PlaybackStatus::Playing));

                    let next_curve = if should_neutralize {
                        let mut c = active_curve.clone();
                        c.bypass = true;
                        c
                    } else {
                        match config.mode {
                            OperatingMode::Manual => manual_curve.clone(),
                            OperatingMode::Bypass => {
                                let mut c = active_curve.clone();
                                c.bypass = true;
                                c
                            }
                            OperatingMode::Auto
                            | OperatingMode::Personal
                            | OperatingMode::Adaptive => generated.unwrap_or_else(|| {
                                resolve_curve_for_classification(
                                    &current, &overrides, &presets, &config,
                                )
                            }),
                        }
                    };

                    if adaptive::eligible(&config, &track, current.origin, user_edited) {
                        let now = std::time::Instant::now();
                        if let Some(session) = &mut adaptive
                            && !track_changed
                            && !status_changed
                        {
                            session.retarget(next_curve, now);
                        } else {
                            adaptive = Some(adaptive::Session::new(&next_curve, now));
                        }
                    } else if track_changed || status_changed || active_curve != next_curve {
                        active_curve = next_curve;
                        apply_and_notify(&backend, &event_tx, &active_curve).await;
                    }
                }
                if (track_changed || changed) && !track.title.is_empty() {
                    let _ = event_tx.send(RuntimeUiEvent::LogLine(format!(
                        "Track: {} - {} -> {} ({:.0}% via {})",
                        track.artist,
                        track.title,
                        current.preset_name,
                        current.confidence * 100.0,
                        current.origin.label()
                    )));
                }
            }
            adapt = adaptive::eligible(&config, &track, current.origin, user_edited);
            if adapt && let Some(session) = &mut adaptive {
                session
                    .tick(backend.as_ref(), &config, &mut active_curve, &event_tx)
                    .await;
            }
            let _ = event_tx.send(RuntimeUiEvent::TrackUpdated {
                track,
                classification: current.clone(),
                applied_curve: active_curve.clone(),
            });
        } else if adaptive.is_some() {
            // Rebuild the base from the next successful player snapshot.
            last_track_key.clear();
            active_curve.bypass = true;
            apply_and_notify(&backend, &event_tx, &active_curve).await;
        }
        if !adapt && adaptive.take().is_some() {
            let _ = event_tx.send(RuntimeUiEvent::AdaptiveUpdated(None));
        }

        if let Some(ctrl) = &sim_controller {
            ctrl.advance_position(1.0).await;
        }
        let (requests, failures) = autoeq_metadata::MusicBrainzProvider::counters();
        let status = format!(
            "{}\n{}\nMusicBrainz this session - {requests} requests / {failures} errors",
            agent.status(config.collect_metadata),
            agent.catalog_status()
        );
        if status != agent_status {
            agent_status = status;
            let _ = event_tx.send(RuntimeUiEvent::AgentStatus(agent_status.clone()));
        }

        let wait = media.wait_for_change(Duration::from_secs(1));
        tokio::pin!(wait);
        if let Some(session) = &mut adaptive {
            loop {
                tokio::select! {
                    _ = &mut wait => break,
                    _ = tokio::time::sleep(Duration::from_millis(250)) => {
                        session.tick(backend.as_ref(), &config, &mut active_curve, &event_tx).await;
                    }
                }
            }
        } else {
            let _ = wait.await;
        }
    }
}

fn resolve_curve_for_classification(
    classification: &ClassificationResult,
    overrides: &[UserOverride],
    presets: &PresetLibrary,
    config: &AppConfig,
) -> EqCurve {
    if let Some(ov) = overrides.iter().find(|o| {
        o.preset_id.as_deref() == Some(classification.preset_id.as_str())
            && o.custom_curve.is_some()
    }) && let Some(custom) = &ov.custom_curve
    {
        let mut c = custom.clone();
        c.intensity = config.intensity;
        c.auto_headroom = config.auto_headroom;
        c.clipping_protection = config.clipping_protection;
        c.bypass = false;
        return c.clamped();
    }

    let mut curve = presets
        .get(&classification.preset_id)
        .map(|p| p.to_eq_curve(Some(config.intensity)))
        .unwrap_or_else(EqCurve::flat);
    curve.auto_headroom = config.auto_headroom;
    curve.clipping_protection = config.clipping_protection;
    curve.bypass = false;
    curve.clamped()
}

async fn apply_and_notify(
    backend: &Arc<dyn AudioBackend>,
    event_tx: &Sender<RuntimeUiEvent>,
    curve: &EqCurve,
) {
    if let Err(err) = backend.apply_curve(curve).await {
        tracing::warn!(%err, "Failed to apply EQ curve to backend");
        let _ = event_tx.send(RuntimeUiEvent::Toast {
            message: format!("Audio backend error: {err}"),
            is_error: true,
        });
    }
    let status = backend.inspect_status().await.unwrap_or_default();
    let devices = backend.list_devices().await.unwrap_or_default();
    let _ = event_tx.send(RuntimeUiEvent::BackendUpdated {
        status,
        devices,
        apo_preview: format_equalizer_apo_config(curve),
    });
}
