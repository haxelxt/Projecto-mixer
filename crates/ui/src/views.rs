use crate::state::{AbSlot, AppCommand, NavTab, UiState};
use crate::theme::*;
use crate::widgets::{eq_curve_graph, spectrum_panel, ten_band_sliders};
use autoeq_audio::TestSignalKind;
use autoeq_classifier::ClassifierEngine;
use autoeq_core::{EqCurve, OperatingMode, OverrideScope, PlaybackStatus};
use autoeq_presets::Preset;
use egui::{Color32, CornerRadius, RichText, Stroke, TextureHandle, Ui, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub fn format_time(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m}:{s:02}")
}

pub fn render_now_playing_card(
    ui: &mut Ui,
    state: &mut UiState,
    cover_texture: Option<&TextureHandle>,
    cmd_tx: &Sender<AppCommand>,
) {
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;

            // Album Art
            let art_size = Vec2::splat(88.0);
            if let Some(tex) = cover_texture {
                ui.add(
                    egui::Image::from_texture(tex)
                        .fit_to_exact_size(art_size)
                        .corner_radius(CornerRadius::same(8)),
                );
            } else {
                let (rect, _) = ui.allocate_exact_size(art_size, egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, CornerRadius::same(8), BG_ELEVATED);
                p.rect_stroke(
                    rect,
                    CornerRadius::same(8),
                    Stroke::new(1.0, BORDER_SUBTLE),
                    egui::StrokeKind::Inside,
                );
                p.circle_stroke(rect.center(), 24.0, Stroke::new(1.5, ACCENT_EMERALD));
                p.circle_filled(rect.center(), 6.0, ACCENT_CYAN);
            }

            // Track Metadata & Classification
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let title_text = if state.track.title.is_empty() {
                        "No Active Spotify Track".to_string()
                    } else {
                        state.track.title.clone()
                    };
                    ui.label(
                        RichText::new(title_text)
                            .size(18.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let live = state.classification.origin
                            == autoeq_core::ClassificationOrigin::LocalAudioAnalysis;
                        let conf_pct = if live {
                            String::new()
                        } else {
                            format!(" ({:.0}%)", state.classification.confidence * 100.0)
                        };
                        let badge_bg = if state.classification.is_conservative_fallback {
                            Color32::from_rgb(56, 48, 28)
                        } else {
                            Color32::from_rgb(18, 56, 48)
                        };
                        egui::Frame::new()
                            .fill(badge_bg)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} • {}{conf_pct}",
                                        state.classification.preset_name,
                                        state.config.mode.label()
                                    ))
                                    .size(11.5)
                                    .strong()
                                    .color(ACCENT_EMERALD_BRIGHT),
                                );
                            });
                    });
                });

                let subtitle = if state.track.artist.is_empty() && state.track.album.is_empty() {
                    state.track.playback_status.label().to_string()
                } else if state.track.album.is_empty() {
                    state.track.artist.clone()
                } else {
                    format!("{}  •  {}", state.track.artist, state.track.album)
                };
                ui.label(RichText::new(subtitle).size(13.0).color(TEXT_SECONDARY));

                ui.horizontal(|ui| {
                    let genre_label = state
                        .classification
                        .subgenre
                        .as_deref()
                        .unwrap_or(&state.classification.primary_genre);
                    ui.label(
                        RichText::new(
                            if state.classification.origin
                                == autoeq_core::ClassificationOrigin::LocalAudioAnalysis
                            {
                                "Source: Local Audio Analysis / Live EQ".to_string()
                            } else {
                                format!(
                                    "Genre: {genre_label}  /  Source: {}",
                                    state.classification.origin.label()
                                )
                            },
                        )
                        .size(12.0)
                        .color(ACCENT_CYAN),
                    );
                });

                ui.label(
                    RichText::new(&state.classification.reason)
                        .size(11.5)
                        .color(TEXT_MUTED),
                );

                if !state.config.global_enabled
                    || !state.config.metadata_eq.enabled
                    || matches!(
                        state.config.mode,
                        OperatingMode::Manual | OperatingMode::Bypass
                    )
                {
                    if ui.button("Enable Auto Track EQ").clicked() {
                        state.config.mode = OperatingMode::Auto;
                        state.config.global_enabled = true;
                        state.config.metadata_eq.enabled = true;
                        let _ = cmd_tx.send(AppCommand::UpdateConfig(state.config.clone()));
                    }
                } else if !state.backend_status.active && !state.backend_status.is_simulated {
                    ui.label("Audio Devices: select a source to hear EQ.");
                }
                // Progress bar
                if state.track.duration_secs > 0.0 {
                    let frac = (state.track.position_secs / state.track.duration_secs)
                        .clamp(0.0, 1.0) as f32;
                    ui.horizontal(|ui| {
                        let bar_w = (ui.available_width() - 95.0).max(120.0);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(bar_w, 6.0), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(bar_rect, CornerRadius::same(3), BG_ELEVATED);
                        let fill = egui::Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new(bar_rect.width() * frac, bar_rect.height()),
                        );
                        p.rect_filled(fill, CornerRadius::same(3), ACCENT_EMERALD);

                        ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                format_time(state.track.position_secs),
                                format_time(state.track.duration_secs)
                            ))
                            .size(11.0)
                            .monospace()
                            .color(TEXT_SECONDARY),
                        );
                    });
                }
            });
        });

        if state.is_simulated_media && !state.sim_playlist_labels.is_empty() {
            ui.add_space(6.0);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Simulated Spotify Deck:")
                        .size(11.5)
                        .strong()
                        .color(ACCENT_AMBER),
                );
                for (idx, label) in state.sim_playlist_labels.iter().enumerate() {
                    if ui.small_button(label).clicked() {
                        let _ = cmd_tx.send(AppCommand::SimulatedSelectTrack(idx));
                    }
                }
            });
        }
    });
}

pub fn render_equalizer_section(
    ui: &mut Ui,
    state: &mut UiState,
    cmd_tx: &Sender<AppCommand>,
    show_spectrum: bool,
) {
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("10-Band Equalizer")
                    .size(15.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Save Preset / Override").clicked() {
                    state.save_preset_name = if !state.track.title.is_empty() {
                        format!("{} - {}", state.track.artist, state.track.title)
                    } else {
                        "Custom Curve".to_string()
                    };
                    state.save_modal_open = true;
                }
                if ui.button("Reset").clicked() {
                    if state.config.mode == OperatingMode::Adaptive {
                        state.config.mode = OperatingMode::Manual;
                        let _ = cmd_tx.send(AppCommand::SetMode(OperatingMode::Manual));
                    }
                    let c = state.active_curve_mut();
                    c.bands_db = [0.0; 10];
                    c.preamp_db = 0.0;
                    let snapshot = c.clone();
                    let _ = cmd_tx.send(AppCommand::UpdateCurve(snapshot));
                }

                // A/B Compare controls
                let is_b = state.active_slot == AbSlot::B;
                if ui.selectable_label(is_b, "B").clicked() && !is_b {
                    state.active_slot = AbSlot::B;
                    let snapshot = state.active_curve().clone();
                    let _ = cmd_tx.send(AppCommand::UpdateCurve(snapshot));
                }
                if ui.selectable_label(!is_b, "A").clicked() && is_b {
                    state.active_slot = AbSlot::A;
                    if state.config.mode == OperatingMode::Adaptive {
                        let _ = cmd_tx.send(AppCommand::SetMode(OperatingMode::Adaptive));
                    } else {
                        let snapshot = state.active_curve().clone();
                        let _ = cmd_tx.send(AppCommand::UpdateCurve(snapshot));
                    }
                }
                if ui.small_button("A→B").clicked() {
                    state.curve_b = state.curve_a.clone();
                }
                ui.label(RichText::new("Compare:").size(11.5).color(TEXT_MUTED));
            });
        });

        ui.add_space(6.0);

        let adaptive =
            state.config.mode == OperatingMode::Adaptive && state.active_slot == AbSlot::A;
        if adaptive {
            adaptive_monitor(ui, state);
        }
        let ref_curve = match state.active_slot {
            AbSlot::A if adaptive => state
                .adaptive
                .as_ref()
                .filter(|_| state.config.adaptive.show_base)
                .map(|view| &view.base),
            AbSlot::A => Some(&state.curve_b),
            AbSlot::B => Some(&state.curve_a),
        };

        let mut curve_copy = state.active_curve().clone();
        let graph_changed = eq_curve_graph(ui, &mut curve_copy, ref_curve, 180.0, adaptive);

        if show_spectrum {
            ui.add_space(6.0);
            let status = &state.backend_status;
            let live = status.active && !status.is_simulated;
            let snapshot = match &state.local_dsp_report {
                Some(report) if !live && !state.config.demo_spectrum_mode => &report.post_spectrum,
                _ => &state.spectrum,
            };
            spectrum_panel(ui, snapshot, status, 74.0);
        }

        ui.add_space(8.0);
        let sliders_changed = ten_band_sliders(ui, &mut curve_copy);

        ui.add_space(6.0);
        let mut preamp_changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Preamp:").size(12.0).color(TEXT_SECONDARY));
            if ui
                .add(
                    egui::Slider::new(&mut curve_copy.preamp_db, -12.0..=12.0)
                        .suffix(" dB")
                        .step_by(0.1),
                )
                .changed()
            {
                preamp_changed = true;
            }
            if ui
                .checkbox(&mut curve_copy.auto_headroom, "Auto Headroom")
                .changed()
            {
                preamp_changed = true;
            }
            if ui
                .checkbox(&mut curve_copy.clipping_protection, "Clipping Protection")
                .changed()
            {
                preamp_changed = true;
            }
        });

        if graph_changed || sliders_changed || preamp_changed {
            state.config.auto_headroom = curve_copy.auto_headroom;
            state.config.clipping_protection = curve_copy.clipping_protection;
            *state.active_curve_mut() = curve_copy.clone();
            if state.config.mode != OperatingMode::Manual {
                state.config.mode = OperatingMode::Manual;
                let _ = cmd_tx.send(AppCommand::SetMode(OperatingMode::Manual));
            }
            let _ = cmd_tx.send(AppCommand::UpdateCurve(curve_copy));
        }
    });
}

pub fn render_dashboard(
    ui: &mut Ui,
    state: &mut UiState,
    cover_texture: Option<&TextureHandle>,
    cmd_tx: &Sender<AppCommand>,
) {
    render_now_playing_card(ui, state, cover_texture, cmd_tx);
    ui.add_space(10.0);
    render_equalizer_section(ui, state, cmd_tx, true);
}

pub fn render_presets_view(ui: &mut Ui, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Preset Library ({})", state.presets.len()))
                    .size(16.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let generated = matches!(
                    state.classification.origin,
                    autoeq_core::ClassificationOrigin::MetadataEq
                        | autoeq_core::ClassificationOrigin::LocalAudioAnalysis
                );
                if ui
                    .button(if generated {
                        "Export Track EQ"
                    } else {
                        "Export Selected"
                    })
                    .clicked()
                {
                    let preset = if generated {
                        build_preset_from_curve(&state.track.title, &state.curve_a)
                    } else if let Some(selected) = state
                        .presets
                        .iter()
                        .find(|p| p.id == state.classification.preset_id)
                    {
                        selected.clone()
                    } else {
                        return;
                    };
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("TOML Preset", &["toml"])
                        .add_filter("JSON Preset", &["json"])
                        .set_file_name(format!("{}.toml", preset.id))
                        .save_file()
                    {
                        let _ = cmd_tx.send(AppCommand::ExportPresetPath { preset, path });
                    }
                }
                if ui.button("Import Preset...").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Preset", &["toml", "json"])
                        .pick_file()
                {
                    let _ = cmd_tx.send(AppCommand::ImportPresetPath(path));
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.text_edit_singleline(&mut state.preset_search);
        });
        ui.add_space(8.0);

        let needle = state.preset_search.trim().to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for preset in &state.presets {
                if !needle.is_empty()
                    && !preset.name.to_lowercase().contains(&needle)
                    && !preset
                        .genres
                        .iter()
                        .any(|g| g.to_lowercase().contains(&needle))
                {
                    continue;
                }
                let is_active = state.classification.preset_id == preset.id;
                egui::Frame::new()
                    .fill(if is_active {
                        Color32::from_rgb(18, 52, 46)
                    } else {
                        BG_ELEVATED
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if is_active {
                            ACCENT_EMERALD
                        } else {
                            BORDER_SUBTLE
                        },
                    ))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&preset.name)
                                        .size(14.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.label(
                                    RichText::new(&preset.description)
                                        .size(11.5)
                                        .color(TEXT_SECONDARY),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Genres: {}  •  Preamp: {:+.1} dB  •  Intensity: {:.0}%",
                                        preset.genres.join(", "),
                                        preset.preamp_db,
                                        preset.recommended_intensity * 100.0
                                    ))
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Apply").clicked() {
                                        let _ = cmd_tx
                                            .send(AppCommand::SelectPreset(preset.id.clone()));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
            }
        });
    });
}

pub fn render_artists_view(ui: &mut Ui, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    let kb = ClassifierEngine::new();
    let artists = kb.knowledge_base().all_known_artists();

    card_frame().show(ui, |ui| {
        ui.label(
            RichText::new("Known Artists & Reference Rules")
                .size(16.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.label(
            RichText::new(
                "Built-in artist defaults and song-level exceptions. Custom overrides always take higher priority.",
            )
            .size(12.0)
            .color(TEXT_SECONDARY),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Filter artist:");
            ui.text_edit_singleline(&mut state.artist_search);
        });
        ui.add_space(8.0);

        let filter = state.artist_search.trim().to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (artist, rule) in artists {
                if !filter.is_empty() && !artist.contains(&filter) {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(artist.to_uppercase())
                            .size(12.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            rule.primary_genre,
                            rule.subgenre.as_deref().unwrap_or("-")
                        ))
                        .size(12.0)
                        .color(ACCENT_CYAN),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(format!("Apply {}", rule.default_preset_id))
                            .clicked()
                        {
                            let _ = cmd_tx
                                .send(AppCommand::SelectPreset(rule.default_preset_id.clone()));
                        }
                    });
                });
                ui.separator();
            }
        });
    });
}

pub fn render_library_view(ui: &mut Ui, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Personal Music Library & Overrides")
                    .size(16.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete All Personal Data").clicked() {
                    let _ = cmd_tx.send(AppCommand::WipePersonalData);
                }
                if ui.button("Export Personal Data (JSON)").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .set_file_name("autoeq_personal_data.json")
                        .save_file()
                {
                    let _ = cmd_tx.send(AppCommand::ExportPersonalData(path));
                }
            });
        });

        ui.add_space(8.0);
        if state.overrides.is_empty() {
            ui.label(
                RichText::new(
                    "No personal overrides saved yet. Use 'Save Preset / Override' on the Equalizer to bind curves to tracks, albums, artists, genres, or audio devices.",
                )
                .size(12.5)
                .color(TEXT_SECONDARY),
            );
        } else {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for ov in &state.overrides {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("[{}]", ov.scope.label()))
                                .size(11.5)
                                .strong()
                                .color(ACCENT_EMERALD_BRIGHT),
                        );
                        ui.label(
                            RichText::new(&ov.display_label)
                                .size(12.5)
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(
                                ov.preset_id
                                    .as_deref()
                                    .map(|p| format!("Preset: {p}"))
                                    .unwrap_or_else(|| "Custom Curve".to_string()),
                            )
                            .size(12.0)
                            .color(ACCENT_CYAN),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Delete").clicked() {
                                let _ = cmd_tx.send(AppCommand::DeleteOverride {
                                    scope: ov.scope,
                                    match_key: ov.match_key.clone(),
                                });
                            }
                        });
                    });
                    ui.separator();
                }
            });
        }

        ui.add_space(10.0);
        ui.label(
            RichText::new(format!(
                "Local Preference Learning Events ({})",
                state.preference_events.len()
            ))
            .size(14.0)
            .strong()
            .color(TEXT_PRIMARY),
        );
        ui.label(
            RichText::new("Stored strictly locally in SQLite; never uploaded.")
                .size(11.5)
                .color(TEXT_MUTED),
        );
    });
}

pub fn render_devices_view(ui: &mut Ui, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Audio Backend & Devices")
                    .size(16.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    let _ = cmd_tx.send(AppCommand::RefreshBackend);
                }
                if ui.button("Restore Neutral EQ").clicked() {
                    let _ = cmd_tx.send(AppCommand::RestoreNeutral);
                }
                if state.backend_status.active && !state.backend_status.is_simulated && ui.button("Stop routing").clicked() {
                    let _ = cmd_tx.send(AppCommand::RouteAudio(None));
                }
            });
        });

        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("Backend: {}", state.backend_status.backend_name))
                .size(13.0)
                .strong()
                .color(ACCENT_CYAN),
        );

        if let Some(warn) = &state.backend_status.warning_message {
            egui::Frame::new()
                .fill(Color32::from_rgb(48, 39, 20))
                .stroke(Stroke::new(1.0, ACCENT_AMBER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new(warn).size(12.0).color(TEXT_PRIMARY));
                });
        }

        if let Some(err) = &state.backend_status.last_error {
            ui.label(RichText::new(format!("Last error: {err}")).color(ACCENT_RED));
        }

        ui.add_space(8.0);
        ui.label(
            RichText::new("Detected Output Endpoints")
                .size(14.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        if !state.backend_status.is_simulated {
            ui.label("In Windows Volume Mixer, send Spotify or other apps to a spare output. Silence its physical speakers. Select that source below. Listen on your Windows default output.");
            if let Some(route) = &state.backend_status.active_device_name {
                ui.label(format!("Route: {route}"));
            }
        }
        for dev in &state.devices {
            egui::Frame::new()
                .fill(BG_ELEVATED)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            if !state.backend_status.is_simulated && !dev.is_default && ui.button("Use as source").clicked() {
                                let _ = cmd_tx.send(AppCommand::RouteAudio(Some(dev.id.clone())));
                            }
                            ui.label(RichText::new(&dev.name).strong().color(TEXT_PRIMARY));
                            ui.label(
                                RichText::new(format!(
                                    "{} Hz / {} ch / {}",
                                    dev.sample_rate_hz, dev.channels,
                                    if dev.is_default { "Listening output" } else { "Source" }
                                ))
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                            );
                        });
                    });
                });
            ui.add_space(4.0);
        }
    });
}

fn adaptive_monitor(ui: &mut Ui, state: &UiState) {
    let cfg = &state.config.adaptive;
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(ACCENT_EMERALD_BRIGHT, "Adaptive");
        let Some(view) = &state.adaptive else {
            ui.small("Suspended · Check playback, EQ and preset overrides");
            return;
        };
        ui.label(view.status);
        ui.small(format!(
            "Strength {:.0}%   ·   Limit ±{:.1} dB",
            cfg.strength * 100.0,
            cfg.gain_limit_db()
        ));
        if let Some(hz) = view.centroid_hz {
            ui.small(format!("Centroid {hz:.0} Hz"));
        }
        if cfg.show_base {
            ui.colored_label(TEXT_SECONDARY, "– – Base");
            ui.colored_label(ACCENT_EMERALD_BRIGHT, "━ Applied");
        }
    });
    if let Some(view) = &state.adaptive {
        ui.horizontal_wrapped(|ui| {
            for (region, name) in ["Bass", "Warmth", "Presence", "Air"].iter().enumerate() {
                let delta = autoeq_dsp::adaptive::REGIONS
                    .iter()
                    .enumerate()
                    .filter(|&(_, &r)| r == region)
                    .map(|(i, _)| view.applied.bands_db[i] - view.base.bands_db[i])
                    .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                    .unwrap_or(0.0);
                ui.colored_label(
                    if delta.abs() < 0.05 {
                        TEXT_MUTED
                    } else {
                        ACCENT_CYAN
                    },
                    format!("{name} {delta:+.1} dB"),
                )
                .on_hover_text("Largest correction in this region before global intensity");
            }
        });
    }
}

fn adaptive_controls(ui: &mut Ui, opts: &mut autoeq_core::AdaptiveConfig) -> bool {
    use autoeq_core::ResponseSpeed;
    let before = opts.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Adaptive EQ").strong().color(ACCENT_CYAN));
        if ui.button("Reset Adaptive EQ").clicked() {
            *opts = Default::default();
        }
    });
    ui.small("Follows the real pre-EQ signal in Adaptive mode. Saved overrides take priority.");
    ui.add(
        egui::Slider::new(&mut opts.max_gain_db, 0.0..=autoeq_core::MAX_GAIN_DB)
            .step_by(0.1)
            .suffix(" dB")
            .text("Maximum Adaptive Correction"),
    );
    ui.small(
        "Boost and cut per band. The combined curve stays within ±12 dB before global intensity.",
    );
    let percent = |ui: &mut Ui, value: &mut f32, label: &str| {
        let mut pct = *value * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .step_by(1.0)
                    .suffix("%")
                    .text(label),
            )
            .changed()
        {
            *value = pct / 100.0;
        }
    };
    percent(ui, &mut opts.strength, "Adaptive Strength");
    ui.horizontal_wrapped(|ui| {
        ui.label("Response Speed");
        ui.selectable_value(&mut opts.speed, ResponseSpeed::Slow, "Slow");
        ui.selectable_value(&mut opts.speed, ResponseSpeed::Balanced, "Balanced");
        ui.selectable_value(&mut opts.speed, ResponseSpeed::Fast, "Fast");
    });
    for (weight, name) in opts
        .regions
        .iter_mut()
        .zip(["Bass", "Warmth", "Presence", "Air"])
    {
        percent(ui, weight, name);
    }
    ui.checkbox(&mut opts.show_base, "Show Base Curve");
    before != *opts
}

fn metadata_controls(ui: &mut Ui, opts: &mut autoeq_core::config::MetadataEqConfig) -> bool {
    let before = opts.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Track EQ").strong().color(ACCENT_CYAN));
        ui.checkbox(&mut opts.enabled, "Generate a curve from metadata");
        if ui.button("Reset Track EQ").clicked() {
            *opts = Default::default();
        }
    });
    ui.small(
        "Auto, Adaptive and Personal • Saved overrides take priority. Disable to use the original presets.",
    );
    ui.add_enabled_ui(opts.enabled, |ui| {
        tone_settings(ui, opts);
    });
    before != *opts
}

fn tone_settings(ui: &mut Ui, opts: &mut autoeq_core::config::MetadataEqConfig) {
    ui.label(RichText::new("Relative influence").strong());
    ui.small("Set a weight to zero to ignore that input. Version uses live, acoustic and remix annotations.");
    for (label, value) in [
        ("Genre and subgenre", &mut opts.genre_weight),
        ("Tags and secondary genres", &mut opts.tag_weight),
        ("Version", &mut opts.version_weight),
    ] {
        ui.add(
            egui::Slider::new(value, 0.0..=2.0)
                .step_by(0.05)
                .text(label),
        );
    }
    ui.label(RichText::new("Tone multipliers").strong());
    for (label, value) in [
        ("Bass · 63 Hz", &mut opts.bass),
        ("Warmth · 315 Hz", &mut opts.warmth),
        ("Presence · 2.4 kHz", &mut opts.presence),
        ("Air · 11 kHz", &mut opts.air),
    ] {
        ui.add(
            egui::Slider::new(value, 0.0..=2.0)
                .step_by(0.05)
                .text(label),
        );
    }
    ui.label(RichText::new("Limits").strong());
    ui.add(
        egui::Slider::new(&mut opts.minimum_confidence, 0.0..=1.0)
            .step_by(0.05)
            .text("Minimum confidence"),
    );
    ui.checkbox(
        &mut opts.scale_by_confidence,
        "Reduce changes for less certain matches",
    );
    ui.add(
        egui::Slider::new(&mut opts.max_gain_db, 0.0..=autoeq_core::MAX_GAIN_DB)
            .step_by(0.1)
            .suffix(" dB")
            .text("Maximum boost or cut"),
    );
    ui.small("The limit applies to Track EQ and Live EQ. Global intensity and headroom apply afterwards.");
}

pub fn render_settings_view(ui: &mut Ui, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    card_frame().show(ui, |ui| {
        ui.label(
            RichText::new("Application Settings")
                .size(16.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(8.0);

        let mut changed = metadata_controls(ui, &mut state.config.metadata_eq);
        ui.separator();
        changed |= adaptive_controls(ui, &mut state.config.adaptive);
        if state.config.metadata_eq.enabled {
            ui.separator();
            ui.label(RichText::new("Current track").strong());
            if matches!(
                state.config.mode,
                OperatingMode::Bypass | OperatingMode::Manual
            ) || !state.config.global_enabled
            {
                ui.small("Switch to Auto and turn EQ on to apply Track EQ.");
            } else {
                ui.small(&state.classification.reason);
                ui.add_enabled_ui(false, |ui| {
                    eq_curve_graph(ui, &mut state.curve_a.clone(), None, 125.0, false);
                });
            }
        }
        ui.separator();
        ui.label(RichText::new("Playback and application").strong());
        changed |= ui
            .checkbox(
                &mut state.config.pause_neutral_eq,
                "Restore neutral EQ when Spotify is paused or closed",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut state.config.minimize_to_tray,
                "Minimize to Windows system tray on close",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut state.config.autostart_windows,
                "Launch AutoEQ automatically at Windows sign-in",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut state.config.demo_spectrum_mode,
                "Demo Spectrum Mode (explicitly displays simulated spectrum bars)",
            )
            .changed();

        ui.separator();
        card_frame().show(ui, |ui| {
            let cfg = &mut state.config;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Metadata agent").size(16.0).strong());
            });
            ui.colored_label(ACCENT_CYAN, &state.agent_status);
            changed |= ui.checkbox(&mut cfg.enable_catalog, "Check the offline catalog first").changed();
            ui.small("Zenodo · Oleg Fostenko (2024) · CC BY 4.0 · Local matches skip online requests.");
            if cfg.collect_metadata && state.track.has_usable_metadata() && !state.track.is_podcast {
                let track = &state.track;
                ui.label(format!("{} - {}",track.artist,track.title));
                if !track.album.is_empty() {
                    ui.small(format!("Album - {}",track.album));
                }
                if !track.session_genres.is_empty() {
                    ui.small(format!("Session genres - {}",track.session_genres));
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!cfg.collect_metadata, egui::Button::new("Start")).clicked() {
                    cfg.collect_metadata = true;
                    changed = true;
                }
                if ui.add_enabled(cfg.collect_metadata, egui::Button::new("Stop")).clicked() {
                    cfg.collect_metadata = false;
                    changed = true;
                }
                ui.small("Stop keeps saved data and leaves local EQ active.");
            });
            ui.separator();
            ui.strong("Online sources");
            ui.small("Services receive artist and title. MusicBrainz also receives the album. Leave both off for local collection only.");
            changed |= ui.checkbox(&mut cfg.enable_musicbrainz, "MusicBrainz").changed();
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(cfg.collect_metadata && cfg.enable_musicbrainz && state.mb_test!="Testing...",egui::Button::new("Test API")).on_hover_text("Start the agent and enable MusicBrainz to run a sample search.").clicked(){
                    let _ = cmd_tx.send(AppCommand::TestMusicBrainz);
                }
                ui.label(&state.mb_test);
            });
            ui.small("MusicBrainz requires no key. Requests are spaced at least 1.1 seconds apart.");
            changed |= ui.checkbox(&mut cfg.enable_lastfm, "Last.fm").changed();
            ui.horizontal_wrapped(|ui| {
                ui.label("Last.fm API key");
                let draft = state.lastfm_key_draft.get_or_insert_with(|| cfg.lastfm_api_key.clone());
                ui.add(egui::TextEdit::singleline(draft).password(true).desired_width(200.0));
                if ui.add_enabled(draft != &cfg.lastfm_api_key, egui::Button::new("Save key")).clicked() {
                    cfg.lastfm_api_key = draft.trim().to_owned();
                    draft.clone_from(&cfg.lastfm_api_key);
                    changed = true;
                }
            });
            if cfg.enable_lastfm && cfg.lastfm_api_key.trim().is_empty() {
                ui.colored_label(egui::Color32::GOLD, "Last.fm is skipped until you save a key.");
            }
            ui.small("The key is stored in the local settings file.");
            ui.separator();
            ui.strong("Lookup settings");
            ui.horizontal_wrapped(|ui| {
                ui.label("Try first");
                changed |= ui.selectable_value(&mut cfg.lastfm_first, false, "MusicBrainz").changed();
                changed |= ui.selectable_value(&mut cfg.lastfm_first, true, "Last.fm").changed();
            });
            ui.small("The next enabled source is used if the first returns no tags or fails.");
            changed |= ui.add(egui::Slider::new(&mut cfg.agent_timeout_secs, 1..=30).suffix(" s").text("Timeout per service")).changed();
            changed |= ui.checkbox(&mut cfg.reuse_cached_tags, "Reuse cached tags before going online").changed();
            ui.add_enabled_ui(cfg.reuse_cached_tags, |ui| {
                changed |= ui.add(egui::Slider::new(&mut cfg.metadata_cache_days,1..=365).suffix(" days").text("Refresh cached tags after")).changed();
            });
            ui.small("When unchecked, each new track triggers a fresh lookup if a service is configured. Offline mode always uses the cache.");
        });

        if changed {
            let _ = cmd_tx.send(AppCommand::UpdateConfig(state.config.clone()));
        }
    });
}

pub fn render_diagnostics_view(ui: &mut Ui, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        // Local File DSP Tester (for container & Windows DSP verification)
        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Local Audio File DSP Tester (Real Biquad + RustFFT)")
                    .size(15.0)
                    .strong()
                    .color(ACCENT_EMERALD_BRIGHT),
            );
            ui.label(
                RichText::new(
                    "Test AutoEQ's real 10-band IIR cascade, headroom compensation, and FFT spectrum analyzer on local .wav files or generated signals (ideal inside Docker).",
                )
                .size(12.0)
                .color(TEXT_SECONDARY),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label("Test Signal:");
                for kind in [
                    TestSignalKind::MultiBandMusicSim,
                    TestSignalKind::PinkishNoise,
                    TestSignalKind::LowMidHighSweep,
                ] {
                    ui.selectable_value(&mut state.test_signal_kind, kind, kind.label());
                }
            });

            if ui.button("Generate & Process Test WAV Now").clicked() {
                let _ = cmd_tx.send(AppCommand::GenerateAndRunTestWav {
                    kind: state.test_signal_kind,
                });
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Input WAV:");
                ui.text_edit_singleline(&mut state.local_wav_input);
                if ui.small_button("Browse...").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("WAV Audio", &["wav"])
                        .pick_file()
                {
                    state.local_wav_input = p.display().to_string();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Output WAV (optional):");
                ui.text_edit_singleline(&mut state.local_wav_output);
            });
            if ui.button("Process Local WAV with Active EQ").clicked()
                && !state.local_wav_input.trim().is_empty()
            {
                let out = if state.local_wav_output.trim().is_empty() {
                    None
                } else {
                    Some(PathBuf::from(state.local_wav_output.trim()))
                };
                let _ = cmd_tx.send(AppCommand::RunLocalFileDsp {
                    input_path: PathBuf::from(state.local_wav_input.trim()),
                    output_path: out,
                });
            }

            if let Some(report) = &state.local_dsp_report {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Processed {} ({} Hz, {} ch, {:.2}s) — Preamp: {:+.2} dB — In RMS/Peak: {:.1}/{:.1} dBFS — Out RMS/Peak: {:.1}/{:.1} dBFS — Clipped: {}",
                        report.input_path,
                        report.sample_rate_hz,
                        report.channels,
                        report.duration_secs,
                        report.metrics.applied_preamp_db,
                        report.metrics.input_rms_dbfs,
                        report.metrics.input_peak_dbfs,
                        report.metrics.output_rms_dbfs,
                        report.metrics.output_peak_dbfs,
                        report.metrics.clipped_samples,
                    ))
                    .size(11.5)
                    .monospace()
                    .color(ACCENT_CYAN),
                );
            }
        });

        ui.add_space(8.0);
        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Curve preview (APO export format)")
                    .size(14.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add(
                egui::TextEdit::multiline(&mut state.apo_preview.clone())
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY)
                    .desired_rows(4),
            );
        });

        ui.add_space(8.0);
        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Diagnostic Event Log")
                    .size(14.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &state.logs {
                        ui.label(RichText::new(line).size(11.0).monospace().color(TEXT_SECONDARY));
                    }
                });
        });
    });
}

pub fn render_save_modal(ctx: &egui::Context, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    if !state.save_modal_open {
        return;
    }
    egui::Window::new("Save Preset / Personal Override")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label("Preset / Profile Name:");
            ui.text_edit_singleline(&mut state.save_preset_name);
            ui.add_space(6.0);
            ui.label("Bind Override Scope:");
            ui.horizontal(|ui| {
                for scope in [
                    OverrideScope::Track,
                    OverrideScope::Album,
                    OverrideScope::Artist,
                    OverrideScope::Genre,
                    OverrideScope::Device,
                ] {
                    ui.selectable_value(&mut state.save_override_scope, scope, scope.label());
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save Preset Only").clicked() {
                    let preset =
                        build_preset_from_curve(&state.save_preset_name, state.active_curve());
                    let _ = cmd_tx.send(AppCommand::SaveUserPreset(preset));
                    state.save_modal_open = false;
                }
                if ui.button("Save & Bind Override").clicked() {
                    let preset =
                        build_preset_from_curve(&state.save_preset_name, state.active_curve());
                    let preset_id = preset.id.clone();
                    let _ = cmd_tx.send(AppCommand::SaveUserPreset(preset));

                    let (match_key, label) = match state.save_override_scope {
                        OverrideScope::Track => (
                            state.track.canonical_key(),
                            format!("{} - {}", state.track.artist, state.track.title),
                        ),
                        OverrideScope::Album => (
                            state.track.album.trim().to_lowercase(),
                            state.track.album.clone(),
                        ),
                        OverrideScope::Artist => (
                            state.track.artist.trim().to_lowercase(),
                            state.track.artist.clone(),
                        ),
                        OverrideScope::Genre => (
                            state.classification.primary_genre.trim().to_lowercase(),
                            state.classification.primary_genre.clone(),
                        ),
                        OverrideScope::Device => (
                            state
                                .backend_status
                                .active_device_name
                                .clone()
                                .unwrap_or_else(|| "default".to_string())
                                .to_lowercase(),
                            state
                                .backend_status
                                .active_device_name
                                .clone()
                                .unwrap_or_else(|| "Default Device".to_string()),
                        ),
                    };

                    if !match_key.is_empty() && match_key != "::" {
                        let _ = cmd_tx.send(AppCommand::SaveOverride {
                            scope: state.save_override_scope,
                            match_key,
                            display_label: label,
                            preset_id: Some(preset_id),
                            custom_curve: Some(state.active_curve().clone()),
                        });
                    }
                    state.save_modal_open = false;
                }
                if ui.button("Cancel").clicked() {
                    state.save_modal_open = false;
                }
            });
        });
}

pub fn render_wizard_modal(ctx: &egui::Context, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    if !state.wizard_open {
        return;
    }
    egui::Window::new("AutoEQ First-Run Setup")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(
                RichText::new("Audio Backend Integration")
                    .size(15.0)
                    .strong()
                    .color(ACCENT_EMERALD_BRIGHT),
            );
            ui.add_space(6.0);
            ui.label(
                "Open Audio Devices and select a spare output as your source. Send apps to that output in Windows Volume Mixer.",
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Listen through the default output. Silence the source speakers separately to avoid hearing both signals.",
                )
                .color(ACCENT_AMBER),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {

                if ui.button("Later / Continue").clicked() {
                    state.config.first_run_completed = true;
                    let _ = cmd_tx.send(AppCommand::UpdateConfig(state.config.clone()));
                    state.wizard_open = false;
                }
            });
        });
}

fn build_preset_from_curve(name: &str, curve: &EqCurve) -> Preset {
    let clean_name = if name.trim().is_empty() {
        "Custom Curve"
    } else {
        name.trim()
    };
    let id: String = clean_name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    Preset {
        id: format!("user_{}", id.trim_matches('_')),
        name: clean_name.to_string(),
        description: "User-saved custom curve".to_string(),
        genres: vec!["custom".to_string()],
        bands_db: curve.bands_db,
        preamp_db: curve.preamp_db,
        recommended_intensity: curve.intensity,
        version: 1,
        is_builtin: false,
    }
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
}

pub fn spotify_dot_color(status: PlaybackStatus) -> Color32 {
    match status {
        PlaybackStatus::Playing => ACCENT_EMERALD_BRIGHT,
        PlaybackStatus::Paused => ACCENT_AMBER,
        PlaybackStatus::Stopped | PlaybackStatus::Closed | PlaybackStatus::Unknown => TEXT_MUTED,
    }
}

pub fn render_sidebar(ui: &mut Ui, state: &mut UiState) {
    ui.vertical(|ui| {
        ui.add_space(6.0);
        for tab in NavTab::ALL {
            let selected = state.active_tab == tab;
            let fill = if selected {
                Color32::from_rgba_unmultiplied(16, 185, 129, 28)
            } else {
                Color32::TRANSPARENT
            };
            let stroke = if selected {
                Stroke::new(1.0, ACCENT_EMERALD)
            } else {
                Stroke::NONE
            };
            let resp =
                egui::Frame::new()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(tab.label()).size(13.0).strong().color(
                            if selected {
                                ACCENT_EMERALD_BRIGHT
                            } else {
                                TEXT_SECONDARY
                            },
                        ));
                    })
                    .response
                    .interact(egui::Sense::click());
            if resp.clicked() {
                state.active_tab = tab;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_controls_and_overlay_render_at_both_limits() {
        let ctx = egui::Context::default();
        for max_gain_db in [0.0, 12.0] {
            let mut cfg = autoeq_core::AdaptiveConfig {
                max_gain_db,
                ..Default::default()
            };
            let mut curve = EqCurve::flat();
            curve.bands_db = [12.0, -12.0, 6.0, -6.0, 0.0, 3.0, 1.0, 0.0, -2.0, 4.0];
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert!(!adaptive_controls(ui, &mut cfg));
                assert!(!eq_curve_graph(
                    ui,
                    &mut curve,
                    Some(&EqCurve::flat()),
                    180.0,
                    true
                ));
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            assert_eq!(cfg.max_gain_db, max_gain_db);
        }
    }

    #[test]
    fn track_controls_render_without_mutating_saved_settings() {
        let ctx = egui::Context::default();
        for enabled in [true, false] {
            let mut cfg = autoeq_core::config::MetadataEqConfig {
                enabled,
                ..Default::default()
            };
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert!(!metadata_controls(ui, &mut cfg));
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            assert_eq!(cfg.enabled, enabled);
        }
    }
}
