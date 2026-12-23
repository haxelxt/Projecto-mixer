use egui::{vec2, Color32, Rect, Sense, Ui};
use std::time::Duration;

pub fn render(ui: &mut Ui) {
    let width = ui.available_width();
    let height = (width * 0.6).min(ui.clip_rect().height()).max(1.0);
    let (rect, painter) = ui.allocate_painter(vec2(width, height), Sense::hover());
    let rect = rect.rect;
    let scale = (width / 640.0).min(height / 380.0);
    let at = |x, y| rect.center() + vec2(x, y) * scale;
    let line = |a, b, w: f32, c| {
        painter.line_segment([a, b], (w * scale, c));
    };
    let panel = |x, y, w, h, r: f32, c| {
        painter.rect_filled(
            Rect::from_center_size(at(x, y), vec2(w, h) * scale),
            r * scale,
            c,
        );
    };
    let rgb = Color32::from_rgb;
    let mint = rgb(74, 255, 194);
    let pink = rgb(255, 97, 170);
    let ink = rgb(15, 13, 38);
    let white = rgb(238, 247, 255);
    let beat = ui.input(|i| (i.time * std::f64::consts::TAU * 113.0 / 120.0) as f32);
    let sway = beat.sin();
    let bounce = (2.0 * beat).cos() * 6.0;
    painter.rect_filled(rect, 12, ink);

    // Striped sunset and mirrored audio meters.
    for i in -10..=10 {
        let y = i as f32 * 10.0;
        let half = (110.0_f32.powi(2) - y * y).sqrt();
        panel(
            0.,
            y - 46.,
            half * 2.,
            8.,
            3.,
            rgb(205, (95. - y * 0.55) as u8, 129),
        );
    }
    for side in [-1., 1.] {
        for i in 0..10 {
            let n = 6 + (5.0 * (beat * 2. + i as f32 * 0.75).sin()) as i32;
            for j in 0..n {
                panel(
                    side * (143. + i as f32 * 16.),
                    99. - j as f32 * 14.,
                    11.,
                    9.,
                    2.,
                    if j > 7 { pink } else { rgb(31, 128, 121) },
                );
            }
        }
    }
    line(at(-300., 112.), at(300., 112.), 2., mint);

    // BoB shifts weight between planted feet and pumps opposite arms.
    let x = 26. * sway;
    for s in [-1., 1.] {
        let knee = at(s * 35. + x, 76. + bounce);
        let foot = at(s * 50., 132.);
        line(at(x + s * 15., 29. + bounce), knee, 20., white);
        line(knee, foot, 18., white);
        panel(s * 56., 137., 42., 16., 7., mint);
        let elbow = at(x + s * 72., bounce + 13. + s * sway * 12.);
        let fist = at(
            x + s * (52. + 12. * sway * s),
            bounce - 22. + s * sway * 29.,
        );
        line(at(x + s * 35., bounce - 25.), elbow, 17., white);
        line(elbow, fist, 15., white);
        painter.circle_filled(fist, 12. * scale, mint);
    }
    panel(x, bounce, 86., 82., 14., mint);
    panel(x, bounce, 59., 62., 8., ink);
    for j in -2..=2 {
        panel(x, bounce + j as f32 * 11., 48., 4., 1., white);
    }
    let head = x * 1.35;
    panel(head, bounce - 77., 112., 70., 20., white);
    panel(head, bounce - 79., 96., 46., 16., ink);
    for s in [-1., 1.] {
        panel(head + s * 21., bounce - 82., 12., 18., 6., mint);
        panel(head + s * 56., bounce - 77., 13., 36., 6., pink);
    }
    panel(head, bounce - 66., 14., 4., 2., pink);

    // Chrome microphone and stand.
    let chrome = rgb(157, 171, 202);
    line(at(90., 145.), at(90., -53.), 5., chrome);
    panel(90., 145., 55., 7., 3., chrome);
    panel(90., -54., 26., 40., 12., white);
    for j in -2..=2 {
        panel(90., -54. + j as f32 * 6., 19., 3., 1., ink);
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}
