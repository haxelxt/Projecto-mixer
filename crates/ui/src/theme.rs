use egui::{Color32, CornerRadius, Stroke, Style, Visuals};

pub const BG_ROOT: Color32 = Color32::from_rgb(14, 17, 22);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(19, 23, 32);
pub const BG_CARD: Color32 = Color32::from_rgb(23, 28, 38);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(30, 37, 51);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(41, 50, 68);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(236, 242, 248);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(154, 168, 188);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(102, 116, 138);

pub const ACCENT_EMERALD: Color32 = Color32::from_rgb(16, 185, 129);
pub const ACCENT_EMERALD_BRIGHT: Color32 = Color32::from_rgb(52, 211, 153);
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(6, 182, 212);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 158, 11);
pub const ACCENT_RED: Color32 = Color32::from_rgb(239, 68, 68);

pub fn apply_studio_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = BG_ROOT;
    visuals.window_fill = BG_CARD;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.extreme_bg_color = Color32::from_rgb(10, 12, 16);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 48, 66);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_CYAN);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = Color32::from_rgb(20, 66, 56);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, ACCENT_EMERALD);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(16, 185, 129, 55);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_EMERALD);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0, BORDER_SUBTLE);

    let mut style: Style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.slider_width = 160.0;
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}
