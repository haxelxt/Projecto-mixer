#![cfg_attr(windows, windows_subsystem = "windows")]

mod adaptive;
mod worker;
use worker::run_background_worker;
mod listening;
mod metadata_agent;
use autoeq_audio::{SimulatedAudioBackend, apo_format::format_equalizer_apo_config};
use autoeq_core::{
    AppConfig, AudioBackend, ClassificationResult, EqCurve, MediaSource, OverrideScope,
    PlaybackStatus, SpectrumSnapshot, TrackInfo,
};
use autoeq_database::Database;

use autoeq_platform_windows::{
    AppPaths, SingleInstanceGuard, TrayAction, TrayController, is_autostart_enabled,
};
use autoeq_presets::PresetLibrary;
use autoeq_spotify::{SimulatedMediaController, SimulatedMediaSource, demo_playlist};
use autoeq_ui::{AbSlot, AutoEqApp, AutoEqUiState, RuntimeUiEvent, UiCommand, UiNavTab};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::channel;
use tokio::sync::mpsc::unbounded_channel;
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

fn initial_curve(config: &AppConfig) -> EqCurve {
    EqCurve {
        intensity: config.intensity,
        auto_headroom: config.auto_headroom,
        clipping_protection: config.clipping_protection,
        bypass: config.bypass_for(PlaybackStatus::Unknown),
        ..Default::default()
    }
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

    let playlist = if force_sim {
        demo_playlist()
    } else {
        Vec::new()
    };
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

    let (cmd_tx, cmd_rx) = unbounded_channel::<UiCommand>();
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
        match force_sim {
            #[cfg(windows)]
            false => (Arc::new(autoeq_spotify::GsmtcMediaSource::new()), None),
            _ => {
                let initial = playlist.first().cloned().unwrap_or_default();
                let (src, ctrl) = SimulatedMediaSource::new(initial);
                (Arc::new(src), Some(ctrl))
            }
        };

    let audio_backend: Arc<dyn AudioBackend> = match force_sim {
        #[cfg(windows)]
        false => Arc::new(autoeq_audio::native::NativeBackend::default()),
        _ => Arc::new(SimulatedAudioBackend::new(&paths.data_dir)),
    };

    let tray = TrayController::create();

    let shutdown_backend = Arc::clone(&audio_backend);
    let worker = rt.spawn(run_background_worker(
        paths.clone(),
        config.clone(),
        presets,
        db,
        overrides.clone(),
        media_source,
        sim_controller,
        playlist,
        Arc::clone(&audio_backend),
        cmd_rx,
        event_tx,
    ));

    let initial_curve = initial_curve(&config);
    let ui_state = AutoEqUiState {
        adaptive: None,
        lastfm_key_draft: None,
        mb_test: String::new(),
        agent_status: "Initializing".into(),
        active_tab: UiNavTab::Dashboard,
        config,
        track: TrackInfo::default(),
        classification: ClassificationResult::default(),
        apo_preview: format_equalizer_apo_config(&initial_curve),
        curve_a: initial_curve,
        curve_b: EqCurve::flat(),
        active_slot: AbSlot::A,
        backend_status: Default::default(),
        devices: Vec::new(),
        presets: preset_vec,
        overrides,
        preference_events: pref_events,
        spectrum: SpectrumSnapshot::default(),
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
                    "Native Windows (GSMTC + WASAPI)"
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

    let app = AutoEqApp::new(ui_state, cmd_tx, event_rx, audio_backend);
    let tray_wrapper = TrayUiBridge { inner: app, tray };

    let res = eframe::run_native(
        "AutoEQ",
        native_options,
        Box::new(move |_cc| Ok(Box::new(tray_wrapper))),
    );

    // Closing the UI drops the command sender. Flush pending settings first.
    rt.block_on(async {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), worker).await;
    });
    let _ = rt.block_on(shutdown_backend.restore_neutral());
    res
}

struct TrayUiBridge {
    inner: AutoEqApp,
    tray: Option<TrayController>,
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
                        self.inner.toggle_eq();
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
