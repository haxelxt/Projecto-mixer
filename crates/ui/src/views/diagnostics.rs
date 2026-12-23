use super::*;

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
                    "Test Rickroll AutoEQ's real 10-band IIR cascade, headroom compensation, and FFT spectrum analyzer on local .wav files or generated signals (ideal inside Docker).",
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
