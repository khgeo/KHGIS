//! The north arrow.

use super::*;

/// A north arrow in `style`, with an `N` above it, pointing north on a map turned to `bearing`
/// (degrees clockwise from north): turned about the middle of `r`, the `N` kept upright.
pub(super) fn north_arrow(pm: &mut Canvas, r: Rect, style: ArrowStyle, fill: Rgba, outline: Rgba, ppp: f64, bearing: f64) {
    let white = Rgba::rgb(0xFF, 0xFF, 0xFF);
    let sw = 0.8 * ppp as f32;
    let (cx, top) = (r.x() + r.width() / 2.0, r.y());
    let label_h = (r.height() * 0.25).min(14.0 * ppp as f32);
    let (tip, base) = (top + label_h + 2.0, r.y() + r.height());
    // North lies `bearing` anticlockwise of the page's up.
    let (sin, cos) = if bearing.is_finite() { (-bearing.to_radians()).sin_cos() } else { (0.0, 1.0) };
    let (sin, cos) = (sin as f32, cos as f32);
    let (mx, my) = (cx, r.y() + r.height() / 2.0);
    let turn = |(x, y): (f32, f32)| {
        let (dx, dy) = (x - mx, y - my);
        (mx + dx * cos - dy * sin, my + dx * sin + dy * cos)
    };
    let shape = |pm: &mut Canvas, pts: &[(f32, f32)], fill: Rgba, outline: Rgba, sw: f32| {
        let pts: Vec<(f32, f32)> = pts.iter().map(|p| turn(*p)).collect();
        shape(pm, &pts, fill, outline, sw)
    };
    // A circle (as a ring of `n` points) and a line, turned with the arrow.
    let ring = |pm: &mut Canvas, (x, y): (f32, f32), rad: f32, width: f32, color: Rgba, dash: Option<(f32, f32)>| {
        let n = 96;
        let mut pb = tiny_skia::PathBuilder::new();
        for k in 0..=n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let (px, py) = turn((x + rad * a.sin(), y - rad * a.cos()));
            if k == 0 { pb.move_to(px, py) } else { pb.line_to(px, py) }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let dash = dash.and_then(|(on, off)| tiny_skia::StrokeDash::new(vec![on, off], 0.0));
            let stroke = tiny_skia::Stroke { width, dash, ..tiny_skia::Stroke::default() };
            pm.stroke_path(&path, &paint(color, 1.0), &stroke, tiny_skia::Transform::identity(), None);
        }
    };
    let line = |pm: &mut Canvas, a: (f32, f32), b: (f32, f32), width: f32, color: Rgba| {
        let (a, b) = (turn(a), turn(b));
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        if let Some(path) = pb.finish() {
            let stroke = tiny_skia::Stroke { width, line_cap: tiny_skia::LineCap::Round, ..tiny_skia::Stroke::default() };
            pm.stroke_path(&path, &paint(color, 1.0), &stroke, tiny_skia::Transform::identity(), None);
        }
    };
    // An arm from (cx, cy) at `angle` (clockwise from north), split down its length: one half
    // filled, one light.
    let split_arm = |pm: &mut Canvas, (cx, cy): (f32, f32), angle: f32, len: f32, half: f32| {
        let (dx, dy) = (angle.sin(), -angle.cos());
        let end = (cx + dx * len, cy + dy * len);
        let (lx, ly) = (cx + dy * half, cy - dx * half);
        let (rx, ry) = (cx - dy * half, cy + dx * half);
        shape(pm, &[(cx, cy), end, (lx, ly)], fill, outline, sw);
        shape(pm, &[(cx, cy), end, (rx, ry)], white, outline, sw);
    };
    // A letter at a point, upright whatever the bearing.
    let letter = |pm: &mut Canvas, s: &str, at: (f32, f32), px: f32, color: Rgba| {
        let (x, y) = turn(at);
        text::text_at(pm, s, x, y, px, color, true, text::Align::Center, false);
    };
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
    // The round styles: the middle of the box, a radius leaving room for the letters.
    let (mx0, my0) = (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0);
    let side = r.width().min(r.height());
    let letters_px = (side * 0.13).clamp(4.0, 18.0 * ppp as f32);
    let own_letters = matches!(style, ArrowStyle::RoseRing | ArrowStyle::Rose8 | ArrowStyle::Needle);
    match style {
        ArrowStyle::RoseRing => {
            let rad = side / 2.0 - letters_px * 1.1;
            let c = (mx0, my0);
            ring(pm, c, rad * 0.8, (rad * 0.06).max(sw), outline, None);
            ring(pm, c, rad * 0.55, (rad * 0.04).max(sw), fill, Some((rad * 0.12, rad * 0.08)));
            for k in 0..4 {
                split_arm(pm, c, FRAC_PI_4 + k as f32 * FRAC_PI_2, rad * 0.5, rad * 0.1);
            }
            for k in 0..4 {
                split_arm(pm, c, k as f32 * FRAC_PI_2, rad, rad * 0.16);
            }
            for (k, l) in ["N", "E", "S", "W"].iter().enumerate() {
                let a = k as f32 * FRAC_PI_2;
                let d = rad + letters_px * 0.75;
                letter(pm, l, (mx0 + a.sin() * d, my0 - a.cos() * d), letters_px, if k == 0 { fill } else { outline });
            }
        }
        ArrowStyle::Rose8 => {
            let rad = side / 2.0 - letters_px * 1.1;
            let c = (mx0, my0);
            ring(pm, c, rad * 0.72, sw, outline, None);
            ring(pm, c, rad * 0.6, sw, outline, None);
            for k in 0..32 {
                let a = k as f32 / 32.0 * TAU;
                let (s0, s1) = (rad * 0.6, rad * 0.72);
                line(pm, (mx0 + a.sin() * s0, my0 - a.cos() * s0), (mx0 + a.sin() * s1, my0 - a.cos() * s1), sw * 0.8, outline);
            }
            for k in 0..8 {
                let a = FRAC_PI_4 / 2.0 + k as f32 * FRAC_PI_4;
                split_arm(pm, c, a, rad * 0.45, rad * 0.06);
            }
            for k in 0..4 {
                split_arm(pm, c, FRAC_PI_4 + k as f32 * FRAC_PI_2, rad * 0.62, rad * 0.1);
            }
            for k in 0..4 {
                split_arm(pm, c, k as f32 * FRAC_PI_2, rad, rad * 0.14);
            }
            for (k, l) in ["N", "NE", "E", "SE", "S", "SW", "W", "NW"].iter().enumerate() {
                let a = k as f32 * FRAC_PI_4;
                let main = k % 2 == 0;
                let d = if main { rad + letters_px * 0.75 } else { rad * 0.82 };
                letter(pm, l, (mx0 + a.sin() * d, my0 - a.cos() * d), if main { letters_px } else { letters_px * 0.55 }, outline);
            }
        }
        ArrowStyle::Nautical => {
            let cy = (tip + base) / 2.0;
            let rad = (r.width() / 2.0).min((base - tip) / 2.0);
            let c = (cx, cy);
            ring(pm, c, rad * 0.86, sw, outline, None);
            ring(pm, c, rad * 0.74, sw, outline, None);
            for k in 0..72 {
                let a = k as f32 / 72.0 * TAU;
                let s1 = if k % 2 == 0 { rad * 0.86 } else { rad * 0.8 };
                line(pm, (cx + a.sin() * rad * 0.74, cy - a.cos() * rad * 0.74), (cx + a.sin() * s1, cy - a.cos() * s1), sw * 0.7, outline);
            }
            // Sixteen rays, the cardinal ones longest, each a thin filled spike.
            for k in 0..16 {
                let a = k as f32 * FRAC_PI_4 / 2.0;
                let (len, half) = match k % 4 {
                    0 => (rad, rad * 0.09),
                    2 => (rad * 0.7, rad * 0.07),
                    _ => (rad * 0.5, rad * 0.05),
                };
                split_arm(pm, c, a, len, half);
            }
            ring(pm, c, rad * 0.05, sw, outline, None);
        }
        ArrowStyle::Needle => {
            let rad = side * 0.34;
            let c = (mx0, my0 + side * 0.08);
            ring(pm, c, rad, (rad * 0.16).max(sw), fill, None);
            ring(pm, c, rad * 0.8, sw, fill, None);
            // Cross hairs reaching past the ring.
            for k in 0..8 {
                let a = k as f32 * FRAC_PI_4;
                let (s0, s1) = if k % 2 == 0 { (rad * 0.8, rad * 1.25) } else { (rad * 0.7, rad * 1.2) };
                if k != 0 {
                    line(pm, (c.0 + a.sin() * s0, c.1 - a.cos() * s0), (c.0 + a.sin() * s1, c.1 - a.cos() * s1), sw * 1.2, fill);
                }
            }
            // The needle: from below the middle to well above the ring.
            let top_y = r.y() + side * 0.02;
            let foot = c.1 + rad * 0.62;
            let half = rad * 0.3;
            shape(pm, &[(c.0, top_y), (c.0 - half, foot), (c.0, c.1)], white, fill, sw * 1.4);
            shape(pm, &[(c.0, top_y), (c.0 + half, foot), (c.0, c.1)], fill, fill, sw * 1.4);
            letter(pm, "N", (c.0, c.1 + rad * 0.42), (rad * 0.42).max(4.0), fill);
        }
        ArrowStyle::Arrow => {
            let s = (r.width() * 0.32).min(r.height() * 0.2);
            let head = tip + (base - tip) * 0.4;
            line(pm, (cx, head - 1.0), (cx, base), (s * 0.35).max(sw), fill);
            shape(pm, &[(cx, tip), (cx + s, head), (cx - s, head)], fill, outline, sw);
        }
        ArrowStyle::Classic => {
            let s = (r.width() * 0.5).min(r.height() * 0.32);
            let mid = tip + (base - tip) * 0.68;
            shape(pm, &[(cx, tip), (cx - s, base), (cx, mid)], fill, fill, sw);
            shape(pm, &[(cx, tip), (cx + s, base), (cx, mid)], white, outline, sw);
        }
        ArrowStyle::Triangle => {
            let s = (r.width() * 0.4).min(r.height() * 0.25);
            shape(pm, &[(cx, tip), (cx + s, base), (cx - s, base)], fill, outline, sw);
        }
        ArrowStyle::Compass | ArrowStyle::Star => {
            let cy = (tip + base) / 2.0;
            let rad = (r.width() / 2.0).min((base - tip) / 2.0);
            let arm = |pm: &mut Canvas, angle: f32, len: f32, half: f32| {
                // An arm from the centre, split down its length: one half filled, one light.
                let (dx, dy) = (angle.sin(), -angle.cos());
                let end = (cx + dx * len, cy + dy * len);
                let (lx, ly) = (cx + dy * half, cy - dx * half);
                let (rx, ry) = (cx - dy * half, cy + dx * half);
                shape(pm, &[(cx, cy), end, (lx, ly)], fill, outline, sw);
                shape(pm, &[(cx, cy), end, (rx, ry)], white, outline, sw);
            };
            if style == ArrowStyle::Star {
                for k in 0..4 {
                    arm(pm, std::f32::consts::FRAC_PI_4 + k as f32 * std::f32::consts::FRAC_PI_2, rad * 0.6, rad * 0.14);
                }
            }
            for k in 0..4 {
                arm(pm, k as f32 * std::f32::consts::FRAC_PI_2, rad, rad * 0.2);
            }
        }
    }
    if !own_letters {
        let (nx, ny) = turn((cx, top + label_h / 2.0));
        text::text_at(pm, "N", nx, ny, label_h * 1.1, outline, true, text::Align::Center, false);
    }
}
