mod bob;
pub mod state;
pub mod theme;
pub mod views;
pub mod widgets;

use autoeq_core::{AudioBackend, OperatingMode, SpectrumSnapshot, SpectrumWindow};
use autoeq_dsp::SpectralAnalyzer;
use egui::{Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, TextureOptions};
use state::{AppCommand, NavTab, UiEvent, UiState};
use std::sync::{Arc, mpsc::Receiver};
use std::time::{Duration, Instant};
use theme::*;
use tokio::sync::mpsc::UnboundedSender as Sender;
use views::*;
use widgets::{draw_autoeq_logo, status_pill};

pub use state::{
    AbSlot, AppCommand as UiCommand, NavTab as UiNavTab, UiEvent as RuntimeUiEvent,
    UiState as AutoEqUiState,
};

pub struct AutoEqApp {
    state: UiState,
    backend: Arc<dyn AudioBackend>,
    analyzer: SpectralAnalyzer,
    last_signal: Option<Instant>,
    cmd_tx: Sender<AppCommand>,
    event_rx: Receiver<UiEvent>,
    cover_texture: Option<TextureHandle>,
    last_cover_key: String,
    theme_applied: bool,
}

impl AutoEqApp {
    pub fn new(
        state: UiState,
        cmd_tx: Sender<AppCommand>,
        event_rx: Receiver<UiEvent>,
        backend: Arc<dyn AudioBackend>,
    ) -> Self {
        Self {
            state,
            backend,
            analyzer: SpectralAnalyzer::new(),
            last_signal: None,
            cmd_tx,
            event_rx,
            cover_texture: None,
            last_cover_key: String::new(),
            theme_applied: false,
        }
    }

    pub fn toggle_eq(&mut self) {
        let cfg = &mut self.state.config;
        if cfg.mode == OperatingMode::Bypass {
            cfg.mode = OperatingMode::Auto;
            cfg.global_enabled = true;
            let _ = self.cmd_tx.send(AppCommand::UpdateConfig(cfg.clone()));
        } else {
            cfg.global_enabled = !cfg.global_enabled;
            let _ = self
                .cmd_tx
                .send(AppCommand::SetGlobalEnabled(cfg.global_enabled));
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                UiEvent::AdaptiveUpdated(view) => {
                    if self.state.config.mode == OperatingMode::Adaptive
                        && let Some(ref info) = view
                    {
                        self.state.curve_a = info.applied.clone();
                        self.state.apo_preview =
                            autoeq_audio::apo_format::format_equalizer_apo_config(&info.applied);
                    }
                    self.state.adaptive = view;
                }
                UiEvent::TrackUpdated {
                    track,
                    classification,
                    applied_curve,
                } => {
                    let cover_key = format!(
                        "{}::{}",
                        track.canonical_key(),
                        track.cover_art.as_ref().map(|b| b.len()).unwrap_or(0)
                    );
                    if cover_key != self.last_cover_key {
                        self.last_cover_key = cover_key;
                        self.cover_texture = track.cover_art.as_deref().and_then(|bytes| {
                            let img = image::load_from_memory(bytes).ok()?.into_rgba8();
                            let size = [img.width() as usize, img.height() as usize];
                            let color_img = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                            Some(ctx.load_texture("album_cover", color_img, TextureOptions::LINEAR))
                        });
                    }
                    self.state.apo_preview =
                        autoeq_audio::apo_format::format_equalizer_apo_config(&applied_curve);
                    self.state.track = track;
                    self.state.classification = classification;
                    if self.state.config.mode != OperatingMode::Manual
                        && self.state.active_slot == AbSlot::A
                    {
                        self.state.curve_a = applied_curve;
                    } else {
                        self.state.active_curve_mut().bypass = applied_curve.bypass;
                    }
                }
                UiEvent::ManualCurve(curve) => *self.state.active_curve_mut() = curve,
                UiEvent::BackendUpdated {
                    preferred_device_id,
                    status,
                    devices,
                    apo_preview,
                } => {
                    if !status.active
                        || status.active_device_name != self.state.backend_status.active_device_name
                    {
                        self.last_signal = None;
                    }
                    if !self.state.config.first_run_completed && !status.is_simulated {
                        self.state.wizard_open = true;
                    }
                    self.state.config.preferred_device_id = preferred_device_id;
                    self.state.backend_status = status;
                    self.state.devices = devices;
                    self.state.apo_preview = apo_preview;
                }
                UiEvent::MusicBrainzTest(result) => self.state.mb_test = result,
                UiEvent::AgentStatus(status) => self.state.agent_status = status,
                UiEvent::PresetsUpdated(presets) => {
                    self.state.presets = presets;
                }
                UiEvent::OverridesUpdated {
                    overrides,
                    preference_events,
                } => {
                    self.state.overrides = overrides;
                    self.state.preference_events = preference_events;
                }
                UiEvent::LocalDspCompleted(report) => {
                    self.state.local_dsp_report = Some(report);
                }
                UiEvent::LogLine(line) => {
                    self.state.push_log(line);
                }
                UiEvent::Toast { message, is_error } => {
                    self.state.toast = Some((message, is_error, std::time::Instant::now()));
                }
            }
        }
    }
}

fn update_live_spectrum(
    analyzer: &mut SpectralAnalyzer,
    snapshot: &mut SpectrumSnapshot,
    last_signal: &mut Option<Instant>,
    window: Option<SpectrumWindow>,
) {
    const TIMEOUT: Duration = Duration::from_millis(300);
    if let Some(window) = window.filter(|w| w.captured_at.elapsed() < TIMEOUT) {
        let frame = analyzer.analyze_mono(
            &window.samples,
            window.rate as f32,
            "WASAPI · Live (Pre-EQ)",
        );
        if frame.peak_dbfs.is_some_and(|db| db > -100.0) {
            *snapshot = frame;
            *last_signal = Some(window.captured_at);
        }
    }
    // WASAPI can send silent buffers or stop sending packets entirely.
    if last_signal.is_none_or(|t| t.elapsed() >= TIMEOUT) && snapshot.available {
        *snapshot = SpectrumSnapshot::default();
        *last_signal = None;
    }
}

impl eframe::App for AutoEqApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            apply_studio_theme(ctx);
            self.theme_applied = true;
        }

        self.drain_events(ctx);

        let live = self.state.backend_status.active && !self.state.backend_status.is_simulated;
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let visible =
            matches!(self.state.active_tab, NavTab::Dashboard | NavTab::Equalizer) && !is_minimized;
        if self.state.config.demo_spectrum_mode {
            self.last_signal = None;
            self.state.demo_phase += 0.08;
            self.state.spectrum =
                SpectralAnalyzer::generate_demo(self.state.demo_phase, self.state.active_curve());
        } else if live && visible {
            update_live_spectrum(
                &mut self.analyzer,
                &mut self.state.spectrum,
                &mut self.last_signal,
                self.backend.take_spectrum_window(),
            );
        } else {
            self.last_signal = None;
            if self.state.spectrum.available {
                self.state.spectrum = SpectrumSnapshot::default();
            }
        }

        if is_minimized {
            ctx.request_repaint_after(Duration::from_millis(1000));
        } else if visible && (live || self.state.config.demo_spectrum_mode) {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Header
        egui::Panel::top("autoeq_header")
            .frame(
                egui::Frame::new()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_autoeq_logo(ui, 26.0);
                    ui.label(
                        RichText::new("Rickroll AutoEQ")
                            .size(17.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(10.0);

                    let spotify_label = if self.state.is_simulated_media {
                        format!(
                            "Spotify (Sim): {}",
                            self.state.track.playback_status.label()
                        )
                    } else {
                        format!("Spotify: {}", self.state.track.playback_status.label())
                    };
                    status_pill(
                        ui,
                        spotify_dot_color(self.state.track.playback_status),
                        &spotify_label,
                    );

                    let dev_label = self
                        .state
                        .backend_status
                        .active_device_name
                        .as_deref()
                        .unwrap_or("No Audio Device");
                    status_pill(
                        ui,
                        if self.state.backend_status.active {
                            ACCENT_CYAN
                        } else {
                            ACCENT_AMBER
                        },
                        dev_label,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let eq_on = self.state.config.global_enabled
                            && self.state.config.mode != OperatingMode::Bypass;
                        let btn_text = if eq_on { "EQ ON" } else { "EQ OFF" };
                        let btn =
                            egui::Button::new(RichText::new(btn_text).strong().color(if eq_on {
                                Color32::BLACK
                            } else {
                                TEXT_PRIMARY
                            }))
                            .fill(if eq_on {
                                ACCENT_EMERALD_BRIGHT
                            } else {
                                BG_ELEVATED
                            });
                        if ui.add(btn).clicked() {
                            self.toggle_eq();
                        }

                        status_pill(ui, ACCENT_EMERALD, self.state.config.mode.label());
                    });
                });
            });

        // Bottom Bar
        egui::Panel::bottom("autoeq_bottom")
            .frame(
                egui::Frame::new()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Intensity").size(12.0).color(TEXT_SECONDARY));
                    let mut pct = (self.state.active_curve().intensity * 100.0).round();
                    if ui
                        .add(
                            egui::Slider::new(&mut pct, 0.0..=100.0)
                                .suffix("%")
                                .step_by(1.0),
                        )
                        .changed()
                    {
                        let norm = (pct / 100.0).clamp(0.0, 1.0);
                        self.state.active_curve_mut().intensity = norm;
                        self.state.config.intensity = norm;
                        let command = if self.state.config.mode == OperatingMode::Adaptive {
                            AppCommand::UpdateConfig(self.state.config.clone())
                        } else {
                            AppCommand::UpdateCurve(self.state.active_curve().clone())
                        };
                        let _ = self.cmd_tx.send(command);
                    }

                    ui.separator();

                    for mode in [
                        OperatingMode::Manual,
                        OperatingMode::Auto,
                        OperatingMode::Adaptive,
                        OperatingMode::Personal,
                        OperatingMode::Bypass,
                    ] {
                        let selected = self.state.config.mode == mode;
                        let resp = ui.selectable_label(selected, mode.label());
                        if resp.clicked() {
                            if mode == OperatingMode::Adaptive {
                                self.state.active_slot = AbSlot::A;
                            }
                            self.state.config.mode = mode;
                            let _ = self.cmd_tx.send(AppCommand::SetMode(mode));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let sr = self
                            .state
                            .backend_status
                            .sample_rate_hz
                            .map(|r| format!("{:.1} kHz", r as f32 / 1000.0))
                            .unwrap_or_else(|| "-".to_string());
                        let ch = match self.state.backend_status.channels {
                            Some(2) => "Stereo",
                            Some(1) => "Mono",
                            Some(_) => "Multi",
                            None => "-",
                        };
                        ui.label(
                            RichText::new(format!(
                                "{}  •  {}  •  {}",
                                if self.state.backend_status.is_simulated {
                                    "Simulated Engine"
                                } else if self.state.backend_status.active {
                                    "EQ routing active"
                                } else {
                                    "EQ standby"
                                },
                                sr,
                                ch
                            ))
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                        );
                    });
                });
            });

        // Sidebar
        egui::Panel::left("autoeq_sidebar")
            .exact_size(172.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ui, |ui| {
                render_sidebar(ui, &mut self.state);
            });

        // Central Area
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG_ROOT)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ui, |ui| {
                if let Some((msg, is_err, when)) = &self.state.toast {
                    if when.elapsed() < Duration::from_secs(5) {
                        egui::Frame::new()
                            .fill(if *is_err {
                                Color32::from_rgb(68, 22, 24)
                            } else {
                                Color32::from_rgb(16, 56, 44)
                            })
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).color(TEXT_PRIMARY));
                            });
                        ui.add_space(6.0);
                    } else {
                        self.state.toast = None;
                    }
                }

                egui::ScrollArea::vertical().show(ui, |ui| match self.state.active_tab {
                    NavTab::Bob => bob::render(ui),
                    NavTab::Dashboard => render_dashboard(
                        ui,
                        &mut self.state,
                        self.cover_texture.as_ref(),
                        &self.cmd_tx,
                    ),
                    NavTab::Equalizer => {
                        render_equalizer_section(ui, &mut self.state, &self.cmd_tx, true)
                    }
                    NavTab::Presets => render_presets_view(ui, &mut self.state, &self.cmd_tx),
                    NavTab::Artists => render_artists_view(ui, &mut self.state, &self.cmd_tx),
                    NavTab::Library => render_library_view(ui, &mut self.state, &self.cmd_tx),
                    NavTab::Devices => render_devices_view(ui, &mut self.state, &self.cmd_tx),
                    NavTab::Settings => render_settings_view(ui, &mut self.state, &self.cmd_tx),
                    NavTab::Diagnostics => {
                        render_diagnostics_view(ui, &mut self.state, &self.cmd_tx)
                    }
                });
            });

        render_save_modal(&ctx, &mut self.state, &self.cmd_tx);
        render_wizard_modal(&ctx, &mut self.state, &self.cmd_tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_spectrum_replaces_demo_and_expires_on_silence_or_missing_packets() {
        let mut analyzer = SpectralAnalyzer::new();
        let mut snapshot = SpectralAnalyzer::generate_demo(0.0, &autoeq_core::EqCurve::flat());
        let mut last_signal = None;
        let tone = || SpectrumWindow {
            captured_at: Instant::now(),
            rate: 48000,
            samples: std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / 48.0).sin() * 0.5),
        };
        update_live_spectrum(&mut analyzer, &mut snapshot, &mut last_signal, Some(tone()));
        assert!(snapshot.available && !snapshot.is_demo_data);
        assert_eq!(snapshot.bands_normalized.len(), 24);
        assert!(snapshot.peak_dbfs.is_some_and(|db| (db + 6.02).abs() < 0.1));
        assert!(
            snapshot
                .spectral_centroid_hz
                .is_some_and(|hz| (hz - 1000.0).abs() < 20.0)
        );
        update_live_spectrum(&mut analyzer, &mut snapshot, &mut last_signal, None);
        assert!(snapshot.available);

        let stale = Instant::now() - Duration::from_secs(1);
        last_signal = Some(stale);
        let silence = SpectrumWindow {
            samples: [0.0; 2048],
            ..tone()
        };
        update_live_spectrum(
            &mut analyzer,
            &mut snapshot,
            &mut last_signal,
            Some(silence),
        );
        assert!(!snapshot.available);
        let old = SpectrumWindow {
            captured_at: stale,
            ..tone()
        };
        update_live_spectrum(&mut analyzer, &mut snapshot, &mut last_signal, Some(old));
        assert!(!snapshot.available);
        update_live_spectrum(&mut analyzer, &mut snapshot, &mut last_signal, Some(tone()));
        assert!(snapshot.available);
        last_signal = Some(stale);
        update_live_spectrum(&mut analyzer, &mut snapshot, &mut last_signal, None);
        assert!(!snapshot.available);
    }
}
