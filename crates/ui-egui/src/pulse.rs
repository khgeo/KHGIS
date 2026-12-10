//! Ripples on the map from a pulsing time layer's features (`time.bind`'s `pulse`): as the time
//! slider reaches a step, a ring goes out from each of its features and fades, over most of the
//! step's time. Drawn over the map, on screen only (an export draws the layer's own rings), and
//! with the running total a layer may carry (`total_so_far_t`: the Bomb–Soil Dot Map's tonnes
//! dropped so far) in the map's corner.

use std::cell::RefCell;

use egui::{Color32, FontId, Painter, Rect, Stroke, Ui, pos2, vec2};
use rustgis_engine::data::Geometry;

use crate::RustGisApp;

/// The most features rippling at once: past it the rest stay still, so a step doesn't stall the
/// map.
const MOST: usize = 4000;

/// The field holding a running total, shown in the corner while the layer plays.
const TOTAL_FIELD: &str = "total_so_far_t";

#[derive(Default)]
struct State {
    /// The step the ripples went out for, and when (seconds, egui's clock).
    step: Option<f64>,
    started: f64,
    /// The last running total read, kept through steps with no features.
    total: Option<f64>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Draws the ripples of the current step (and asks for the next frame while they spread), and the
/// running total.
pub(crate) fn paint(app: &RustGisApp, ui: &Ui, p: &Painter, rect: Rect) {
    let m = app.session.map();
    let Some(t) = m.time.as_ref() else {
        STATE.with(|s| *s.borrow_mut() = State::default());
        return;
    };
    let pulsing: Vec<&rustgis_engine::map::Layer> =
        m.layers.iter().filter(|l| l.visible && l.time.as_ref().is_some_and(|b| b.pulse)).collect();
    if pulsing.is_empty() {
        return;
    }
    let now = ui.input(|i| i.time);
    let (started, first) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let first = s.step != Some(t.current);
        if first {
            s.step = Some(t.current);
            s.started = now;
        }
        (s.started, first)
    });
    // Over most of a step while playing; long enough to see when stepping by hand.
    let span = (f64::from(t.speed_ms) * 0.9).clamp(250.0, 1400.0) / 1000.0;
    let k = ((now - started) / span) as f32;
    let scale = m.scale();
    let mut total = None;
    let mut drawn = 0usize;
    for l in pulsing {
        let Some(keep) = l.time.as_ref().and_then(|b| b.keeps(&l.dataset)) else { continue };
        let total_field = l.dataset.field_index(TOTAL_FIELD);
        let styler = l.styler(Some(scale));
        let factor = l.size_factor(scale);
        for row in keep.iter().enumerate().filter(|(_, k)| **k).map(|(r, _)| r) {
            if total.is_none()
                && let Some(fi) = total_field
            {
                total = l.dataset.value(row, fi).as_f64();
            }
            if k >= 1.0 || drawn >= MOST {
                continue;
            }
            let Some(g) = l.dataset.features.geometry(row) else { continue };
            let Ok(ll) = l.dataset.geometry_to_lonlat(g) else { continue };
            let Geometry::Point(c) = ll.as_ref() else { continue };
            let c = *c;
            let Some(at) = crate::mapview::lonlat_to_screen(app, rect, c) else { continue };
            if !rect.expand(60.0).contains(at) {
                continue;
            }
            drawn += 1;
            let sym = styler.symbol(row);
            // A marker's size is its width in points; a point is 4/3 of egui's.
            let r0 = (sym.size * factor * 4.0 / 3.0 / 2.0).max(2.0);
            ripple(p, at, r0, k, crate::theme::c32(sym.stroke));
        }
    }
    let shown = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if total.is_some() || first {
            s.total = total.or(if first { s.total } else { None });
        }
        s.total
    });
    if let Some(total) = shown {
        let text = crate::i18n::fmt("{tonnes} tonnes dropped so far", &[("tonnes", &thousands(total))]);
        // Beside the north arrow, not over it.
        let arrow = crate::mapview::north_arrow_rect(rect);
        let at = pos2(arrow.right() + 16.0, arrow.center().y - 9.0);
        let font = FontId::proportional(15.0);
        let g = p.layout_no_wrap(format!("{}  ·  {text}", t.label(t.current)), font, Color32::from_rgb(40, 40, 40));
        let bg = Rect::from_min_size(at - vec2(8.0, 5.0), g.size() + vec2(16.0, 10.0));
        p.rect_filled(bg, 4.0, Color32::from_white_alpha(225));
        p.galley(at, g, Color32::from_rgb(40, 40, 40));
    }
    if k < 1.0 && drawn > 0 {
        ui.ctx().request_repaint();
    }
}

/// Draws the glow breathing round each point of the layers set pulsing (`layer.pulse`), each a
/// little out of step with its neighbours, and asks for the next frame while any is on screen.
pub(crate) fn paint_glow(app: &RustGisApp, ui: &Ui, p: &Painter, rect: Rect) {
    let m = app.session.map();
    let now = ui.input(|i| i.time);
    let scale = m.scale();
    let mut drawn = 0usize;
    for l in m.layers.iter().filter(|l| l.visible && l.pulse.is_some() && l.in_scale_range(scale)) {
        let Some(pulse) = l.pulse else { continue };
        let styler = l.styler(Some(scale));
        let factor = l.size_factor(scale);
        let period = pulse.period.clamp(0.3, 20.0);
        for row in 0..l.dataset.features.len() {
            if drawn >= MOST {
                break;
            }
            let Some(g) = l.dataset.features.geometry(row) else { continue };
            let Ok(ll) = l.dataset.geometry_to_lonlat(g) else { continue };
            let Geometry::Point(c) = ll.as_ref() else { continue };
            let Some(at) = crate::mapview::lonlat_to_screen(app, rect, *c) else { continue };
            if !rect.expand(30.0).contains(at) {
                continue;
            }
            drawn += 1;
            let sym = styler.symbol(row);
            let colour = pulse.color.unwrap_or(if sym.fill.a() > 0 { sym.fill } else { sym.stroke });
            // Out of step by a phase of its own (golden-ratio steps spread them evenly).
            let phase = (row as f64 * 0.618_034).fract();
            let s = (0.5 + 0.5 * ((now / period + phase) * std::f64::consts::TAU).sin()) as f32;
            let r0 = (sym.size * factor * 4.0 / 3.0 / 2.0).max(2.0);
            let c = crate::theme::c32(colour);
            for (grow, alpha) in [(2.6, 0.10), (1.9, 0.18), (1.35, 0.30)] {
                let r = r0 * (1.0 + (grow - 1.0) * (0.55 + 0.45 * s));
                let a = (alpha * (0.35 + 0.65 * s) * 255.0) as u8;
                p.circle_filled(at, r, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a));
            }
        }
    }
    if drawn > 0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

/// One ripple, `k` of the way through (0 to 1): a ring growing to three times the feature's size
/// and fading, over a brief flash at its heart.
fn ripple(p: &Painter, at: egui::Pos2, r0: f32, k: f32, color: Color32) {
    let k = k.clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - k).powi(3);
    let fade = (1.0 - k).powf(1.4);
    let r = r0 * (1.0 + 2.0 * ease);
    let a = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
    let c = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a(fade));
    p.circle_stroke(at, r, Stroke::new(0.8 + 2.2 * fade, c));
    if k < 0.3 {
        let flash = 1.0 - k / 0.3;
        p.circle_filled(at, r0 * (0.6 + 0.6 * k / 0.3), Color32::from_rgba_unmultiplied(255, 214, 120, a(0.75 * flash)));
    }
    // A second, fainter ring behind the first.
    if k > 0.15 {
        let k2 = (k - 0.15) / 0.85;
        let e2 = 1.0 - (1.0 - k2).powi(3);
        let c2 = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a(0.45 * (1.0 - k2)));
        p.circle_stroke(at, r0 * (1.0 + 1.4 * e2), Stroke::new(1.0, c2));
    }
}

/// A whole number with thousands separated by commas: 2,638,210.
fn thousands(v: f64) -> String {
    let n = v.max(0.0).round() as u64;
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn totals_read_with_thousands() {
        assert_eq!(super::thousands(2_638_210.4), "2,638,210");
        assert_eq!(super::thousands(999.0), "999");
        assert_eq!(super::thousands(1000.0), "1,000");
        assert_eq!(super::thousands(-3.0), "0");
    }
}
