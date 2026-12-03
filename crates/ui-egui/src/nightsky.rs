//! The live night sky behind the globe, as Cambodia 3D draws it: the stars, the Milky Way, the Sun,
//! the Moon and the planets where they are at this moment, seen through the globe's own camera,
//! so the sky turns as the globe is turned and drifts with the hours. Drawn by the map view each
//! frame (one mesh of the glow, one of the stars), so it moves with the globe while it is dragged.

use egui::{Color32, Mesh, Painter, Pos2, Rect, vec2};
use rustgis_engine::map::{Globe, Map};
use rustgis_engine::render::sky;

use crate::theme::c32;

/// The spacing of the glow's grid, in points.
const GLOW_STEP: f32 = 26.0;

/// Paints space in `rect`: its colour, and with the map's stars on, the night sky through the
/// globe's camera at this moment.
pub fn paint(painter: &Painter, rect: Rect, map: &Map) {
    painter.rect_filled(rect, 0.0, c32(rustgis_engine::render::globe_space(true)));
    if !map.view.effects.stars || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let g = Globe::new(&map.camera, f64::from(rect.width()), f64::from(rect.height()));
    paint_sky(painter, rect, &g, sky::julian_now());
}

/// The sky through `g` at Julian date `jd`.
pub(crate) fn paint_sky(painter: &Painter, rect: Rect, g: &Globe, jd: f64) {
    let f = g.sky_focal();
    let gmst = sky::gmst(jd);
    // The Milky Way: a grid of vertices coloured by the glow behind them.
    let (cols, rows) = ((rect.width() / GLOW_STEP).ceil() as usize + 1, (rect.height() / GLOW_STEP).ceil() as usize + 1);
    let mut glow = Mesh::default();
    for j in 0..rows {
        for i in 0..cols {
            let (x, y) = ((i as f32 * GLOW_STEP).min(rect.width()), (j as f32 * GLOW_STEP).min(rect.height()));
            let eq = sky::from_earth(g.sky_ray(f64::from(x), f64::from(y), f), gmst);
            // Brighter than the table, as a long exposure shows it.
            let c = sky::glow(eq).map(|v| (f32::from(v) * 1.6).min(255.0) as u8);
            glow.colored_vertex(rect.min + vec2(x, y), Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]));
        }
    }
    for j in 0..rows.saturating_sub(1) {
        for i in 0..cols.saturating_sub(1) {
            let a = (j * cols + i) as u32;
            let (b, c, d) = (a + 1, a + cols as u32, a + cols as u32 + 1);
            glow.add_triangle(a, b, c);
            glow.add_triangle(b, d, c);
        }
    }
    painter.add(egui::Shape::mesh(glow));
    // The stars: the faint as small squares in one mesh, the brightest as discs with a glow.
    let on = |p: (f64, f64)| -> Option<Pos2> {
        let (x, y) = (p.0 as f32, p.1 as f32);
        (x > -8.0 && y > -8.0 && x < rect.width() + 8.0 && y < rect.height() + 8.0).then(|| rect.min + vec2(x, y))
    };
    let mut dots = Mesh::default();
    let mut bright = Vec::new();
    for s in sky::stars() {
        let Some(p) = g.sky_project(sky::to_earth(s.dir, gmst), f).and_then(on) else { continue };
        let lift = (6.6 - s.mag).max(0.0);
        let alpha = (0.34 + 0.14 * lift).clamp(0.3, 1.0);
        let colour = Color32::from_rgba_unmultiplied(s.rgb[0], s.rgb[1], s.rgb[2], (alpha * 255.0).round() as u8);
        if s.mag < 2.0 {
            bright.push((p, 0.9 + 0.32 * lift, colour));
        } else {
            let h = (0.45 + 0.2 * lift).max(0.6);
            dots.add_colored_rect(Rect::from_center_size(p, vec2(2.0 * h, 2.0 * h)), colour);
        }
    }
    painter.add(egui::Shape::mesh(dots));
    for (p, r, c) in bright {
        painter.circle_filled(p, r * 3.2, c.gamma_multiply(0.08));
        painter.circle_filled(p, r * 1.8, c.gamma_multiply(0.2));
        painter.circle_filled(p, r, c);
    }
    // The Sun, the Moon and the planets, named.
    for b in sky::bodies(jd) {
        let Some(p) = g.sky_project(sky::to_earth(b.dir, gmst), f).and_then(on) else { continue };
        let c = Color32::from_rgb(b.rgb[0], b.rgb[1], b.rgb[2]);
        let disc = (b.radius_deg.to_radians() * f) as f32;
        let r = match b.name {
            "Sun" => {
                // The glare of a star seen from space, with its rays.
                for (k, a) in [(14.0, 0.05), (8.0, 0.1), (4.0, 0.25)] {
                    painter.circle_filled(p, disc.max(3.0) * k, c.gamma_multiply(a));
                }
                for k in 0..6 {
                    let t = k as f32 * std::f32::consts::PI / 6.0;
                    let d = vec2(t.cos(), t.sin()) * disc.max(3.0) * 9.0;
                    painter.line_segment([p - d, p + d], egui::Stroke::new(1.2, c.gamma_multiply(0.35)));
                }
                painter.circle_filled(p, disc.max(3.0), Color32::WHITE);
                disc.max(3.0)
            }
            "Moon" => {
                let r = disc.max(3.0);
                painter.circle_filled(p, r, Color32::from_gray(40));
                // Its lit part, as a disc narrowed by the phase (a fair likeness at this size).
                let lit = b.lit.clamp(0.0, 1.0) as f32;
                if lit > 0.02 {
                    painter.circle_filled(p + vec2(r * (1.0 - lit) * 0.9, 0.0), r * (0.35 + 0.65 * lit), c);
                }
                r
            }
            _ => {
                let lift = (6.0 - b.mag).max(0.0) as f32;
                let r = 1.0 + 0.4 * lift;
                painter.circle_filled(p, r * 2.4, c.gamma_multiply(0.12));
                painter.circle_filled(p, r, c);
                r
            }
        };
        painter.text(
            p + vec2(r + 5.0, -1.0),
            egui::Align2::LEFT_CENTER,
            tl!(b.name),
            egui::FontId::proportional(12.0),
            Color32::from_rgba_unmultiplied(200, 214, 240, 210),
        );
    }
}

/// How long until the sky has turned enough to draw again (a pixel's worth of the Earth's turn
/// at this view, at least every 30 seconds).
pub fn next_turn(rect: Rect, map: &Map) -> std::time::Duration {
    let g = Globe::new(&map.camera, f64::from(rect.width()), f64::from(rect.height()));
    // The sky turns 360° a sidereal day: 0.00417° a second.
    let px_per_second = (0.004_178_f64).to_radians() * g.sky_focal();
    let s = if px_per_second > 0.0 { (0.5 / px_per_second).clamp(1.0, 30.0) } else { 30.0 };
    std::time::Duration::from_secs_f64(s)
}
