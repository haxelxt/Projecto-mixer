use super::*;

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
                    state.config.mode = OperatingMode::Manual;
                    let c = state.active_curve_mut();
                    c.bands_db = [0.0; 10];
                    c.preamp_db = 0.0;
                    let snapshot = c.clone();
                    let _ = cmd_tx.send(AppCommand::EditManual(snapshot));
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
        let mut protection_changed = false;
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
            protection_changed |= ui
                .checkbox(&mut curve_copy.auto_headroom, "Auto Headroom")
                .on_hover_text("In Adaptive, match the input level and follow measured peaks.")
                .changed();
            protection_changed |= ui
                .checkbox(&mut curve_copy.clipping_protection, "Clipping Protection")
                .on_hover_text("In Adaptive, limit peaks with the same gain on both channels.")
                .changed();
        });

        if protection_changed {
            state.config.auto_headroom = curve_copy.auto_headroom;
            state.config.clipping_protection = curve_copy.clipping_protection;
        }
        if graph_changed || sliders_changed || preamp_changed || (protection_changed && !adaptive) {
            curve_copy.adaptive_level = false;
            *state.active_curve_mut() = curve_copy.clone();
            state.config.mode = OperatingMode::Manual;
            let _ = cmd_tx.send(AppCommand::EditManual(curve_copy));
        } else if protection_changed {
            let _ = cmd_tx.send(AppCommand::UpdateConfig(state.config.clone()));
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

fn adaptive_monitor(ui: &mut Ui, state: &UiState) {
    let cfg = &state.config.adaptive;
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(ACCENT_EMERALD_BRIGHT, "Adaptive");
        let Some(view) = &state.adaptive else {
            ui.small("Suspended · Check playback, EQ and preset overrides");
            return;
        };
        ui.label(view.status);
        if let Some(db) = view.render_gain_db {
            ui.small(format!("Live gain {db:+.1} dB")).on_hover_text(
                "Preamp, level matching and limiter gain at the output. Excludes EQ bands.",
            );
        }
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
