use super::*;
use autoeq_audio::{generate_test_wav, process_wav_with_curve};
use autoeq_platform_windows::set_autostart;

impl Worker {
    pub(super) async fn command(&mut self, cmd: UiCommand) {
        let manual = matches!(cmd, UiCommand::EditManual(_));
        match cmd {
            UiCommand::UpdateCurve(curve) | UiCommand::EditManual(curve) => {
                if manual && self.config.mode != OperatingMode::Manual {
                    self.config.mode = OperatingMode::Manual;
                    self.dirty = true;
                }
                let changed = curve.bands_db != self.active.bands_db
                    || curve.preamp_db != self.active.preamp_db;
                self.dirty |= self.config.intensity != curve.intensity
                    || self.config.auto_headroom != curve.auto_headroom
                    || self.config.clipping_protection != curve.clipping_protection;
                self.config.intensity = curve.intensity;
                self.config.auto_headroom = curve.auto_headroom;
                self.config.clipping_protection = curve.clipping_protection;
                if changed || self.config.mode == OperatingMode::Manual || self.edited {
                    self.edit(curve).await;
                } else {
                    self.recalculate(false).await;
                }
            }
            UiCommand::SetMode(mode) => {
                self.config.mode = mode;
                self.edited = false;
                self.dirty = true;
                self.recalculate(true).await;
                if mode == OperatingMode::Manual {
                    let _ = self.events.send(Event::ManualCurve(self.active.clone()));
                }
            }
            UiCommand::SetGlobalEnabled(enabled) => {
                self.config.global_enabled = enabled;
                self.dirty = true;
                self.recalculate(true).await;
            }
            UiCommand::SelectPreset(id) => {
                if let Some(p) = self.presets.get(&id) {
                    let curve = p.to_eq_curve(Some(self.config.intensity));
                    self.toast(format!("Applied preset '{}'", p.name), false);
                    self.edit(curve).await;
                    let _ = self.events.send(Event::ManualCurve(self.active.clone()));
                }
            }
            UiCommand::RestoreNeutral => {
                self.edit(EqCurve::flat()).await;
                let _ = self.events.send(Event::ManualCurve(self.active.clone()));
                self.toast("Restored neutral EQ curve.".into(), false);
            }
            UiCommand::UpdateConfig(cfg) => self.update_config(cfg).await,
            UiCommand::TestMusicBrainz => self.test_musicbrainz(),
            UiCommand::RunLocalFileDsp { .. } | UiCommand::GenerateAndRunTestWav { .. } => {
                let (event_tx, active_curve, paths) =
                    (self.events.clone(), self.active.clone(), self.paths.clone());
                tokio::task::spawn_blocking(move || match cmd {
                    UiCommand::RunLocalFileDsp {
                        input_path,
                        output_path,
                    } => {
                        match process_wav_with_curve(
                            &input_path,
                            output_path.as_deref(),
                            &active_curve,
                        ) {
                            Ok(report) => {
                                let _ = event_tx.send(Event::LogLine(format!(
                                    "Local DSP processed '{}' -> clipped={}",
                                    report.input_path, report.metrics.clipped_samples
                                )));
                                let _ = event_tx.send(Event::LocalDspCompleted(report));
                            }
                            Err(err) => {
                                let _ = event_tx.send(Event::Toast {
                                    message: format!("Local DSP error: {err}"),
                                    is_error: true,
                                });
                            }
                        }
                    }
                    UiCommand::GenerateAndRunTestWav { kind } => {
                        let in_wav = paths.data_dir.join("test_signal.wav");
                        let out_wav = paths.data_dir.join("test_signal_eq.wav");
                        if let Err(err) = generate_test_wav(&in_wav, kind, 2.0) {
                            let _ = event_tx.send(Event::Toast {
                                message: format!("Failed to generate test WAV: {err}"),
                                is_error: true,
                            });
                        } else {
                            match process_wav_with_curve(&in_wav, Some(&out_wav), &active_curve) {
                                Ok(report) => {
                                    let _ = event_tx.send(Event::LogLine(format!(
                                        "Generated & processed {} -> out_rms={:.1} dBFS",
                                        kind.label(),
                                        report.metrics.output_rms_dbfs
                                    )));
                                    let _ = event_tx.send(Event::LocalDspCompleted(report));
                                }
                                Err(err) => {
                                    let _ = event_tx.send(Event::Toast {
                                        message: format!("Local DSP error: {err}"),
                                        is_error: true,
                                    });
                                }
                            }
                        }
                    }
                    _ => unreachable!(),
                });
            }
            UiCommand::RouteAudio(_)
            | UiCommand::RefreshBackend
            | UiCommand::SimulatedSelectTrack(_) => unreachable!("handled by event loop"),
            _ => {
                if let Err(err) = self.library(cmd).await {
                    self.toast(err.to_string(), true);
                }
            }
        }
    }

    async fn library(&mut self, cmd: UiCommand) -> autoeq_core::Result<()> {
        match cmd {
            UiCommand::SaveUserPreset(preset) => {
                let name = preset.name.clone();
                self.presets
                    .upsert_user_preset(preset, Some(&self.paths.user_presets_dir))?;
                self.publish_presets();
                self.toast(format!("Saved preset '{name}'"), false);
                return Ok(());
            }
            UiCommand::ImportPresetPath(path) => {
                let p = self
                    .presets
                    .import_from_file(&path, Some(&self.paths.user_presets_dir))?;
                self.publish_presets();
                self.toast(format!("Imported preset '{}'", p.name), false);
                return Ok(());
            }
            UiCommand::ExportPresetPath { preset, path } => {
                preset.export_to_file(&path)?;
                self.toast(format!("Exported preset to {}", path.display()), false);
                return Ok(());
            }
            UiCommand::ExportPersonalData(path) => {
                std::fs::write(&path, self.db.export_all_json()?)?;
                self.toast(
                    format!("Personal data exported to {}", path.display()),
                    false,
                );
                return Ok(());
            }
            UiCommand::WipePersonalData => {
                self.agent.wipe(&self.db)?;
                self.toast(
                    "Deleted personal overrides, cache and history.".into(),
                    false,
                );
            }
            UiCommand::SaveOverride {
                scope,
                match_key,
                display_label,
                preset_id,
                mut custom_curve,
                artist,
                title,
                genre,
            } => {
                if let Some(curve) = &mut custom_curve {
                    curve.bypass = false;
                }
                let ov = UserOverride {
                    scope,
                    match_key,
                    display_label,
                    preset_id,
                    custom_curve,
                    updated_at: String::new(),
                };
                self.db.save_binding(&ov, Some((&artist, &title, &genre)))?;
                self.toast(
                    format!(
                        "Saved {} override for '{}'",
                        scope.label(),
                        ov.display_label
                    ),
                    false,
                );
            }
            UiCommand::DeleteOverride { scope, match_key } => {
                self.db.delete_override(scope, &match_key)?
            }
            _ => unreachable!("not a library operation"),
        }
        self.overrides = self.db.list_overrides()?;
        let _ = self.events.send(Event::OverridesUpdated {
            overrides: self.overrides.clone(),
            preference_events: self.db.list_preference_events()?,
        });
        self.edited = false;
        self.recalculate(true).await;
        Ok(())
    }

    fn publish_presets(&self) {
        let _ = self.events.send(Event::PresetsUpdated(
            self.presets.all().into_iter().cloned().collect(),
        ));
    }

    fn test_musicbrainz(&mut self) {
        if self.config.collect_metadata
            && self.config.enable_musicbrainz
            && self.api_test.as_ref().is_none_or(|t| t.is_finished())
        {
            let tx = self.events.clone();
            let timeout = Duration::from_secs(self.config.agent_timeout_secs.clamp(1, 30));
            let _ = tx.send(Event::MusicBrainzTest("Testing...".into()));
            self.api_test = Some(tokio::spawn(async move {
                let client = autoeq_metadata::MusicBrainzProvider::new(true);
                let result = match tokio::time::timeout(timeout, client.test_api()).await {
                    Ok(Ok(())) => "MusicBrainz connected".into(),
                    Ok(Err(err)) => format!("Test failed - {err}"),
                    Err(_) => "Test timed out".into(),
                };
                let _ = tx.send(Event::MusicBrainzTest(result));
            }));
        }
    }

    async fn update_config(&mut self, mut new_cfg: AppConfig) {
        if (!new_cfg.collect_metadata || !new_cfg.enable_musicbrainz)
            && let Some(test) = self.api_test.take()
        {
            test.abort();
            let _ = self.events.send(Event::MusicBrainzTest(String::new()));
        }
        if cfg!(windows) && new_cfg.autostart_windows != self.config.autostart_windows {
            let _ = set_autostart(new_cfg.autostart_windows);
        }
        // Only a successful routing command can replace the preferred source.
        new_cfg
            .preferred_device_id
            .clone_from(&self.config.preferred_device_id);
        let mut reset = new_cfg.mode != self.config.mode
            || new_cfg.global_enabled != self.config.global_enabled
            || new_cfg.metadata_eq != self.config.metadata_eq;
        if new_cfg.metadata_cache_days != self.config.metadata_cache_days
            || new_cfg.agent_timeout_secs != self.config.agent_timeout_secs
            || new_cfg.reuse_cached_tags != self.config.reuse_cached_tags
            || new_cfg.lastfm_first != self.config.lastfm_first
            || new_cfg.collect_metadata != self.config.collect_metadata
            || new_cfg.enable_catalog != self.config.enable_catalog
            || new_cfg.metadata_eq.minimum_confidence != self.config.metadata_eq.minimum_confidence
            || new_cfg.metadata_eq.enabled != self.config.metadata_eq.enabled
            || new_cfg.enable_musicbrainz != self.config.enable_musicbrainz
            || new_cfg.enable_lastfm != self.config.enable_lastfm
            || new_cfg.lastfm_api_key != self.config.lastfm_api_key
        {
            self.agent.reset_providers();
            reset = true;
        }

        if reset {
            self.edited = false;
        }
        self.config = new_cfg;
        self.dirty = true;
        self.agent.observe(&self.track, &self.config, &self.db);
        self.recalculate(reset).await;
    }
}
