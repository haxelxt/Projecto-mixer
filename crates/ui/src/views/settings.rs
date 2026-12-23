use super::*;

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
                "Launch Rickroll AutoEQ automatically at Windows sign-in",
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
