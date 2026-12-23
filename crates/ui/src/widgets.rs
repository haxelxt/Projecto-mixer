use crate::theme::*;
use autoeq_core::{
    BackendStatus, EQ_BAND_COUNT, EQ_FREQUENCIES, EQ_FREQUENCY_LABELS, EqCurve, MAX_GAIN_DB,
    MIN_GAIN_DB, SpectrumSnapshot,
};
use autoeq_dsp::{compute_curve_response, effective_gains_and_preamp, log_spaced_frequencies};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

/// Draws the AutoEQ vector diamond/wave emblem.
pub fn draw_autoeq_logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = size * 0.44;
    let diamond = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + r, c.y),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - r, c.y),
    ];
    p.add(egui::Shape::convex_polygon(
        diamond,
        Color32::from_rgba_unmultiplied(16, 185, 129, 32),
        Stroke::new(1.8, ACCENT_EMERALD_BRIGHT),
    ));
    let bar_w = size * 0.09;
    let heights = [0.22, 0.46, 0.30];
    for (idx, h) in heights.iter().enumerate() {
        let x = c.x + (idx as f32 - 1.0) * (bar_w * 1.9);
        let half_h = size * h * 0.48;
        p.line_segment(
            [Pos2::new(x, c.y - half_h), Pos2::new(x, c.y + half_h)],
            Stroke::new(2.0, ACCENT_CYAN),
        );
    }
}

/// Draws a status dot + label pill.
pub fn status_pill(ui: &mut Ui, dot_color: Color32, text: &str) {
    egui::Frame::new()
        .fill(BG_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 4.0, dot_color);
                ui.label(egui::RichText::new(text).size(12.0).color(TEXT_PRIMARY));
            });
        });
}

/// Interactive 10-band EQ curve canvas backed by real biquad frequency response math.
pub fn eq_curve_graph(
    ui: &mut Ui,
    curve: &mut EqCurve,
    reference_curve: Option<&EqCurve>,
    height: f32,
    highlight_delta: bool,
) -> bool {
    let desired = Vec2::new(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, CornerRadius::same(10), Color32::from_rgb(13, 16, 22));
    p.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let pad_l = 38.0;
    let pad_r = 16.0;
    let pad_t = 14.0;
    let pad_b = 24.0;
    let plot = Rect::from_min_max(
        Pos2::new(rect.min.x + pad_l, rect.min.y + pad_t),
        Pos2::new(rect.max.x - pad_r, rect.max.y - pad_b),
    );

    let log_min = 20.0_f32.ln();
    let log_max = 20_000.0_f32.ln();
    let freq_to_x = |f: f32| -> f32 {
        let t = ((f.clamp(20.0, 20_000.0).ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
        plot.left() + t * plot.width()
    };
    let db_to_y = |db: f32| -> f32 {
        let t = ((db - MIN_GAIN_DB) / (MAX_GAIN_DB - MIN_GAIN_DB)).clamp(0.0, 1.0);
        plot.bottom() - t * plot.height()
    };
    let y_to_db = |y: f32| -> f32 {
        let t = ((plot.bottom() - y) / plot.height()).clamp(0.0, 1.0);
        (MIN_GAIN_DB + t * (MAX_GAIN_DB - MIN_GAIN_DB)).clamp(MIN_GAIN_DB, MAX_GAIN_DB)
    };

    // Horizontal dB grid lines
    for db in [-12.0_f32, -6.0, 0.0, 6.0, 12.0] {
        let y = db_to_y(db);
        let stroke = if db.abs() < 0.01 {
            Stroke::new(1.1, Color32::from_rgb(65, 78, 102))
        } else {
            Stroke::new(0.7, Color32::from_rgb(30, 36, 49))
        };
        p.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            stroke,
        );
        p.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{:+.0}", db),
            FontId::proportional(10.0),
            TEXT_MUTED,
        );
    }

    // Vertical frequency grid lines
    for (idx, &freq) in EQ_FREQUENCIES.iter().enumerate() {
        let x = freq_to_x(freq);
        p.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(0.7, Color32::from_rgb(28, 34, 46)),
        );
        p.text(
            Pos2::new(x, plot.bottom() + 11.0),
            Align2::CENTER_CENTER,
            EQ_FREQUENCY_LABELS[idx],
            FontId::proportional(10.5),
            TEXT_MUTED,
        );
    }

    let sample_freqs = log_spaced_frequencies(20.0, 20_000.0, 96);
    let resp_db = compute_curve_response(curve, 48_000.0, &sample_freqs, false);
    let curve_pts: Vec<Pos2> = sample_freqs
        .iter()
        .zip(resp_db.iter())
        .map(|(&f, &db)| Pos2::new(freq_to_x(f), db_to_y(db)))
        .collect();

    // Optional A/B comparison curve
    if let Some(ref_curve) = reference_curve {
        let ref_db = compute_curve_response(ref_curve, 48_000.0, &sample_freqs, false);
        let ref_pts: Vec<Pos2> = sample_freqs
            .iter()
            .zip(ref_db.iter())
            .map(|(&f, &db)| Pos2::new(freq_to_x(f), db_to_y(db)))
            .collect();
        if highlight_delta {
            for (a, b) in ref_pts.windows(2).zip(curve_pts.windows(2)) {
                p.add(egui::Shape::convex_polygon(
                    vec![a[0], a[1], b[1], b[0]],
                    Color32::from_rgba_unmultiplied(16, 185, 129, 75),
                    Stroke::NONE,
                ));
            }
            p.extend(egui::Shape::dashed_line(
                &ref_pts,
                Stroke::new(1.5, TEXT_SECONDARY),
                5.0,
                4.0,
            ));
        } else {
            p.add(egui::Shape::line(
                ref_pts,
                Stroke::new(1.3, Color32::from_rgba_unmultiplied(148, 163, 184, 120)),
            ));
        }
    }

    // Active biquad response curve
    let zero_y = db_to_y(0.0);
    if curve_pts.len() >= 2 {
        let mut fill_pts = Vec::with_capacity(curve_pts.len() + 2);
        fill_pts.push(Pos2::new(curve_pts[0].x, zero_y));
        fill_pts.extend_from_slice(&curve_pts);
        if let Some(last) = curve_pts.last() {
            fill_pts.push(Pos2::new(last.x, zero_y));
        }
        let fill_color = if highlight_delta {
            Color32::TRANSPARENT
        } else if curve.bypass {
            Color32::from_rgba_unmultiplied(100, 116, 139, 25)
        } else {
            Color32::from_rgba_unmultiplied(16, 185, 129, 36)
        };
        p.add(egui::Shape::convex_polygon(
            fill_pts,
            fill_color,
            Stroke::NONE,
        ));

        let line_color = if curve.bypass {
            TEXT_MUTED
        } else {
            ACCENT_EMERALD_BRIGHT
        };
        p.add(egui::Shape::line(curve_pts, Stroke::new(2.3, line_color)));
    }

    // Interactive band nodes
    let mut changed = false;
    let pointer_pos = response.interact_pointer_pos();
    let (effective_gains, effective_preamp) = effective_gains_and_preamp(curve);

    for (idx, &freq) in EQ_FREQUENCIES.iter().enumerate() {
        let x = freq_to_x(freq);
        let y = db_to_y(effective_gains[idx]);
        let node = Pos2::new(x, y);

        let is_near = pointer_pos
            .map(|pos| pos.distance(node) < 16.0 || (pos.x - x).abs() < 12.0 && response.dragged())
            .unwrap_or(false);

        if response.dragged()
            && let Some(pos) = pointer_pos
            && (pos.x - x).abs() < 18.0
        {
            let target_db = y_to_db(pos.y);
            let denom = curve.intensity.max(0.1);
            curve.bands_db[idx] = (target_db / denom).clamp(MIN_GAIN_DB, MAX_GAIN_DB);
            changed = true;
        }

        let node_color = if curve.bypass {
            TEXT_MUTED
        } else if is_near {
            ACCENT_CYAN
        } else {
            ACCENT_EMERALD
        };
        p.circle_filled(node, 5.5, BG_ROOT);
        p.circle_stroke(node, 5.5, Stroke::new(2.0, node_color));
    }

    p.text(
        Pos2::new(plot.right() - 4.0, plot.top() + 2.0),
        Align2::RIGHT_TOP,
        if curve.adaptive_level && !curve.bypass {
            match (curve.auto_headroom, curve.clipping_protection) {
                (true, true) => "Level matching + limiter",
                (true, false) => "Level matching",
                (false, true) => "Peak limiter",
                (false, false) => "Level control off",
            }
            .to_owned()
        } else {
            format!("Headroom Preamp: {effective_preamp:+.2} dB")
        },
        FontId::proportional(11.0),
        TEXT_SECONDARY,
    );

    changed
}

/// Custom 10 vertical band sliders with double-click reset and numeric readout.
pub fn ten_band_sliders(ui: &mut Ui, curve: &mut EqCurve) -> bool {
    let mut changed = false;
    let avail_w = ui.available_width();
    let col_w = ((avail_w - 18.0) / EQ_BAND_COUNT as f32).max(38.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for idx in 0..EQ_BAND_COUNT {
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let val = curve.bands_db[idx];
                    let color = if curve.bypass {
                        TEXT_MUTED
                    } else if val > 0.1 {
                        ACCENT_EMERALD_BRIGHT
                    } else if val < -0.1 {
                        ACCENT_CYAN
                    } else {
                        TEXT_SECONDARY
                    };
                    ui.label(
                        egui::RichText::new(format!("{val:+.1}"))
                            .size(11.0)
                            .monospace()
                            .color(color),
                    );

                    if custom_vertical_slider(ui, &mut curve.bands_db[idx], curve.bypass) {
                        changed = true;
                    }

                    ui.label(
                        egui::RichText::new(EQ_FREQUENCY_LABELS[idx])
                            .size(11.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                });
            });
        }
    });

    changed
}

fn custom_vertical_slider(ui: &mut Ui, value: &mut f32, bypassed: bool) -> bool {
    let size = Vec2::new(30.0, 146.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let mut changed = false;

    if response.double_clicked() {
        *value = 0.0;
        changed = true;
    } else if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let top = rect.top() + 8.0;
        let bottom = rect.bottom() - 8.0;
        let t = ((bottom - pos.y) / (bottom - top)).clamp(0.0, 1.0);
        let new_val = MIN_GAIN_DB + t * (MAX_GAIN_DB - MIN_GAIN_DB);
        let snapped = (new_val * 10.0).round() / 10.0;
        if (snapped - *value).abs() > 0.01 {
            *value = snapped.clamp(MIN_GAIN_DB, MAX_GAIN_DB);
            changed = true;
        }
    }

    let p = ui.painter();
    let cx = rect.center().x;
    let top = rect.top() + 8.0;
    let bottom = rect.bottom() - 8.0;
    let mid_y = (top + bottom) * 0.5;

    // Track groove
    let track_rect = Rect::from_min_max(Pos2::new(cx - 2.5, top), Pos2::new(cx + 2.5, bottom));
    p.rect_filled(
        track_rect,
        CornerRadius::same(3),
        Color32::from_rgb(24, 30, 42),
    );

    // Center 0 dB tick
    p.line_segment(
        [Pos2::new(cx - 8.0, mid_y), Pos2::new(cx + 8.0, mid_y)],
        Stroke::new(1.0, Color32::from_rgb(65, 78, 102)),
    );

    let t = ((*value - MIN_GAIN_DB) / (MAX_GAIN_DB - MIN_GAIN_DB)).clamp(0.0, 1.0);
    let thumb_y = bottom - t * (bottom - top);

    let active_color = if bypassed {
        TEXT_MUTED
    } else if *value >= 0.0 {
        ACCENT_EMERALD
    } else {
        ACCENT_CYAN
    };

    let fill_top = thumb_y.min(mid_y);
    let fill_bottom = thumb_y.max(mid_y);
    let fill_rect = Rect::from_min_max(
        Pos2::new(cx - 2.5, fill_top),
        Pos2::new(cx + 2.5, fill_bottom),
    );
    p.rect_filled(fill_rect, CornerRadius::same(3), active_color);

    // Thumb handle
    let handle_rect = Rect::from_center_size(Pos2::new(cx, thumb_y), Vec2::new(16.0, 10.0));
    p.rect_filled(
        handle_rect,
        CornerRadius::same(4),
        if response.hovered() || response.dragged() {
            TEXT_PRIMARY
        } else {
            BG_ELEVATED
        },
    );
    p.rect_stroke(
        handle_rect,
        CornerRadius::same(4),
        Stroke::new(1.6, active_color),
        egui::StrokeKind::Inside,
    );

    changed
}

pub fn spectrum_panel(
    ui: &mut Ui,
    snapshot: &SpectrumSnapshot,
    status: &BackendStatus,
    height: f32,
) {
    let desired = Vec2::new(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(13, 16, 22));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    if !snapshot.available || snapshot.bands_normalized.is_empty() {
        let (title, hint) = if status.is_simulated {
            (
                "Modalità simulata",
                "Apri Diagnostics per analizzare un file WAV o generare un segnale di prova.",
            )
        } else if status.active {
            (
                "WASAPI in attesa di audio",
                "Avvia la riproduzione e verifica l’uscita dell’app nel mixer volume di Windows.",
            )
        } else {
            (
                "Nessuna sorgente selezionata",
                "In Audio Devices premi Use as source su un’uscita diversa da quella predefinita.",
            )
        };
        p.text(
            rect.center() - Vec2::new(0.0, 8.0),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(14.0),
            TEXT_SECONDARY,
        );
        p.text(
            rect.center() + Vec2::new(0.0, 11.0),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(11.0),
            TEXT_MUTED,
        );
        return;
    }

    let inner = rect.shrink2(Vec2::new(12.0, 10.0));
    let count = snapshot.bands_normalized.len();
    let step = inner.width() / count as f32;
    let bar_w = (step * 0.68).max(3.0);

    for (idx, &val) in snapshot.bands_normalized.iter().enumerate() {
        let x = inner.left() + idx as f32 * step + (step - bar_w) * 0.5;
        let h = (inner.height() - 16.0) * val.clamp(0.02, 1.0);
        let bar_rect = Rect::from_min_max(
            Pos2::new(x, inner.bottom() - h),
            Pos2::new(x + bar_w, inner.bottom()),
        );
        let color = if snapshot.is_demo_data {
            ACCENT_AMBER
        } else if idx < count / 3 {
            ACCENT_EMERALD
        } else {
            ACCENT_CYAN
        };
        p.rect_filled(bar_rect, CornerRadius::same(2), color);
    }

    let badge_color = if snapshot.is_demo_data {
        ACCENT_AMBER
    } else {
        ACCENT_EMERALD_BRIGHT
    };
    p.text(
        Pos2::new(inner.left(), inner.top()),
        Align2::LEFT_TOP,
        &snapshot.source_label,
        FontId::proportional(10.5),
        badge_color,
    );

    if let (Some(rms), Some(peak)) = (snapshot.rms_dbfs, snapshot.peak_dbfs) {
        p.text(
            Pos2::new(inner.right(), inner.top()),
            Align2::RIGHT_TOP,
            format!("RMS {rms:.1} dBFS  •  Peak {peak:.1} dBFS"),
            FontId::proportional(10.5),
            TEXT_SECONDARY,
        );
    }
}
