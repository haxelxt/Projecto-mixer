use crate::state::{AbSlot, AppCommand, NavTab, UiState};
use crate::theme::*;
use crate::widgets::{eq_curve_graph, spectrum_panel, ten_band_sliders};
use autoeq_audio::TestSignalKind;
use autoeq_classifier::ClassifierEngine;
use autoeq_core::{EqCurve, OperatingMode, OverrideScope, PlaybackStatus};
use autoeq_presets::Preset;
use egui::{Color32, CornerRadius, RichText, Stroke, TextureHandle, Ui, Vec2};
use std::path::PathBuf;
use tokio::sync::mpsc::UnboundedSender as Sender;

mod dashboard;
pub use dashboard::*;
mod library;
pub use library::*;
mod devices;
pub use devices::*;
mod settings;
pub use settings::*;
mod diagnostics;
pub use diagnostics::*;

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
        for tab in NavTab::SIDEBAR {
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
