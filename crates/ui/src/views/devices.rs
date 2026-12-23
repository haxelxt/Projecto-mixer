use super::*;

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
                if !state.backend_status.is_simulated && ui.button("Setup guide").clicked() {
                    state.wizard_open = true;
                }
                if ui.button("Refresh").clicked() {
                    let _ = cmd_tx.send(AppCommand::RefreshBackend);
                }
                if ui.button("Restore Neutral EQ").clicked() {
                    let _ = cmd_tx.send(AppCommand::RestoreNeutral);
                }
                if (state.backend_status.active || !state.config.preferred_device_id.is_empty()) && !state.backend_status.is_simulated && ui.button("Stop routing").clicked() {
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
            ui.label("Send Spotify to a spare output in Windows Volume Mixer. Mute its physical speakers.");
            ui.small("Rickroll AutoEQ follows the Windows default output. Unplugging headphones can switch playback to speakers.");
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

#[cfg(windows)]
fn open_mixer(ui: &mut Ui, state: &mut UiState) {
    use std::os::windows::process::CommandExt;
    if ui.button("Open Windows volume mixer").clicked()
        && let Err(e) = std::process::Command::new("explorer.exe")
            .arg("ms-settings:apps-volume")
            .creation_flags(0x08000000)
            .spawn()
    {
        state.toast = Some((
            format!("Open Windows Sound settings manually: {e}"),
            true,
            std::time::Instant::now(),
        ));
    }
}

pub fn render_wizard_modal(ctx: &egui::Context, state: &mut UiState, cmd_tx: &Sender<AppCommand>) {
    if !state.wizard_open {
        return;
    }
    egui::Window::new("Rickroll AutoEQ audio setup")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(490.);
            ui.heading("1. Check your listening output");
            let output = state.devices.iter().find(|d| d.is_default);
            let ready = output.is_some();
            ui.colored_label(ACCENT_CYAN, output.map(|d| d.name.as_str())
                .unwrap_or("Choose a default output in Windows, then refresh."));
            ui.label("Start at low volume. If you unplug headphones, playback can switch to speakers.");
            ui.add_space(10.);
            ui.heading("2. Send Spotify to a separate output");
            ui.label("Play a track. In the Windows volume mixer, set Spotify’s output to a spare HDMI monitor or an installed virtual audio cable.");
            ui.colored_label(ACCENT_AMBER,
                "Mute the monitor with its physical controls and keep Windows volume on. Rickroll AutoEQ processes every app on the selected source.");
            #[cfg(windows)]
            open_mixer(ui, state);
            ui.add_space(10.);
            ui.heading("3. Select that source");
            if state.devices.iter().all(|d| d.is_default) {
                ui.label("Connect another playback device or configure a virtual cable, then refresh.");
            }
            egui::ScrollArea::vertical().max_height(90.).show(ui, |ui| {
                for device in state.devices.iter().filter(|d| !d.is_default) {
                    let button = egui::Button::new(format!("Use {}", device.name));
                    if ui.add_enabled(ready, button).clicked() {
                        let _ = cmd_tx.send(AppCommand::RouteAudio(Some(device.id.clone())));
                    }
                }
            });
            let status = &state.backend_status;
            if status.active {
                ui.colored_label(ACCENT_EMERALD_BRIGHT,
                    status.active_device_name.as_deref().unwrap_or("Connected"));
                ui.label("Check the spectrum on Dashboard. Rickroll AutoEQ remembers this source until you stop routing.");
            } else if let Some(err) = &status.last_error {
                ui.colored_label(ACCENT_RED, err);
            }
            ui.horizontal(|ui| {
                if ui.button("Refresh devices").clicked() {
                    let _ = cmd_tx.send(AppCommand::RefreshBackend);
                }
                let done = if status.active { "Finish" } else { "Set up later" };
                if ui.button(done).clicked() {
                    state.config.first_run_completed = true;
                    let _ = cmd_tx.send(AppCommand::UpdateConfig(state.config.clone()));
                    state.wizard_open = false;
                }
            });
        });
}
