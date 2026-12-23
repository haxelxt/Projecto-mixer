use super::*;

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
                "Recent saved preferences ({})",
                state.preference_events.len()
            ))
            .size(14.0)
            .strong()
            .color(TEXT_PRIMARY),
        );
        ui.label(
            RichText::new("Only explicit bindings are recorded locally. Gains are relative to flat EQ.")
                .size(11.5)
                .color(TEXT_MUTED),
        );
        egui::ScrollArea::vertical()
            .id_salt("recent_preferences")
            .max_height(160.0)
            .show(ui, |ui| {
                for event in &state.preference_events {
                    let day = event.created_at.split('T').next().unwrap_or_default();
                    ui.label(format!("{day}  ·  {} — {}  ·  {}", event.artist, event.title, event.genre))
                        .on_hover_ui(|ui| {
                            for (hz, gain) in autoeq_core::EQ_FREQUENCY_LABELS.iter().zip(event.band_deltas) {
                                ui.label(format!("{hz} Hz  {gain:+.1} dB"));
                            }
                        });
                }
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
                let can_bind = match state.save_override_scope {
                    OverrideScope::Track => {
                        state.track.has_usable_metadata() && !state.track.is_podcast
                    }
                    OverrideScope::Album => !state.track.album.trim().is_empty(),
                    OverrideScope::Artist => !state.track.artist.trim().is_empty(),
                    OverrideScope::Genre => {
                        !state.classification.is_conservative_fallback
                            && !matches!(
                                state.classification.primary_genre.trim(),
                                "" | "Personal"
                                    | "Unclassified"
                                    | "Neutral"
                                    | "Advertisement"
                                    | "Spoken Word"
                            )
                    }
                    OverrideScope::Device => state.devices.iter().any(|d| d.is_default),
                };
                if ui
                    .add_enabled(can_bind, egui::Button::new("Save & Bind Override"))
                    .on_disabled_hover_text(
                        "No matching track, genre or listening output available.",
                    )
                    .clicked()
                {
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
                        OverrideScope::Device => state
                            .devices
                            .iter()
                            .find(|d| d.is_default)
                            .map(|d| (d.id.to_lowercase(), d.name.clone()))
                            .unwrap_or_default(),
                    };

                    if !match_key.is_empty() && match_key != "::" {
                        let _ = cmd_tx.send(AppCommand::SaveOverride {
                            artist: state.track.artist.clone(),
                            title: state.track.title.clone(),
                            genre: state.classification.primary_genre.clone(),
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
