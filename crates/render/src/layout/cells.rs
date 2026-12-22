//! Cells on a page ([`Cells`]): a table fitted to its box, or a chart of their numbers.

use rustgis_map::layout::{Cells, CellsShow, cell_number, chart_value_text};

use super::*;

/// The series' colours after the first, which is the accent.
const SERIES: [Rgba; 9] = [
    Rgba::rgb(0xE0, 0x7B, 0x39),
    Rgba::rgb(0x4C, 0xA6, 0x4C),
    Rgba::rgb(0xC0, 0x50, 0x4D),
    Rgba::rgb(0x80, 0x64, 0xA2),
    Rgba::rgb(0x4B, 0xAC, 0xC6),
    Rgba::rgb(0xF2, 0xB1, 0x34),
    Rgba::rgb(0x8C, 0x56, 0x4B),
    Rgba::rgb(0xD9, 0x7A, 0xB0),
    Rgba::rgb(0x7F, 0x7F, 0x7F),
];

fn series_color(accent: Rgba, i: usize) -> Rgba {
    if i == 0 { accent } else { SERIES[(i - 1) % SERIES.len()] }
}

/// White or dark, whichever reads on `c`.
fn on(c: Rgba) -> Rgba {
    let light = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if light > 150.0 { Rgba::rgb(0x22, 0x22, 0x22) } else { Rgba::rgb(0xFF, 0xFF, 0xFF) }
}

fn wide(s: &str, px: f32, bold: bool) -> f32 {
    text::measure(s, px / 1.33, bold)
}

/// `s` cut with an ellipsis to fit `room` pixels.
fn fitted(s: &str, px: f32, bold: bool, room: f32) -> String {
    if wide(s, px, bold) <= room {
        return s.to_string();
    }
    let mut out = s.to_string();
    while !out.is_empty() && wide(&format!("{out}…"), px, bold) > room {
        out.pop();
    }
    if out.is_empty() { out } else { format!("{}…", out.trim_end()) }
}

/// What the drawing needs throughout: the text's height in pixels, pixels a point, the ink, and
/// whether decimals take a comma.
#[derive(Clone, Copy)]
struct Pen {
    px: f32,
    ppp: f32,
    ink: Rgba,
    comma: bool,
}

/// Draws the cells in `r`, their title over them.
pub(super) fn draw_cells(pm: &mut Canvas, r: Rect, c: &Cells, ppp: f64, comma: bool) {
    let ppp = ppp as f32;
    // A little in from its box's edges, unless that is most of it.
    let pad = (3.0 * ppp).min(r.width() / 8.0).min(r.height() / 8.0);
    let Some(r) = r.inset(pad, pad) else { return };
    let pen = Pen { px: c.text_size as f32 * 1.33 * ppp, ppp, ink: c.color.unwrap_or(INK), comma };
    let mut top = r.y();
    if !c.title.is_empty() {
        let px = pen.px * 1.15;
        text::text_at(pm, &fitted(&c.title, px, true, r.width()), r.x(), top + px * 0.9, px, pen.ink, true, text::Align::Left, false);
        top += px * 1.9;
    }
    let Some(area) = Rect::from_ltrb(r.x(), top, r.right(), r.bottom()).filter(|a| a.height() > pen.px && a.width() > pen.px) else {
        return;
    };
    if c.rows.is_empty() {
        return placeholder(pm, area, "Table", f64::from(ppp));
    }
    match c.show {
        CellsShow::Table => table(pm, area, c, pen),
        show => chart(pm, area, c, show, pen),
    }
}

fn table(pm: &mut Canvas, r: Rect, c: &Cells, pen: Pen) {
    let Pen { px, ppp, ink, comma } = pen;
    let row_h = px * 1.7;
    let pad = 4.0 * ppp;
    let columns = c.rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let numeric: Vec<bool> = (0..columns).map(|k| c.numeric(k)).collect();
    // The rows shown: the header, as many as fit, a line saying how many are left out, the totals.
    let fit = ((r.height() / row_h) as usize).max(1);
    let (head, body) = (usize::from(c.header && !c.rows.is_empty()), c.body());
    let total = c.rows.last().filter(|_| c.total && c.rows.len() > head);
    let fixed = head + usize::from(total.is_some());
    let whole = body.len() + fixed <= fit && c.left_out == 0;
    let n = if whole { body.len() } else { fit.saturating_sub(fixed + 1).min(body.len()) };
    let hidden = body.len() - n + c.left_out;
    let written = |t: &str| if cell_number(t).is_some() { decimal(c.text(t), comma) } else { t.to_string() };
    // Each column as wide as its text asks, all of them together as wide as the box.
    let shown = c.rows.first().filter(|_| head > 0).into_iter().chain(body.iter().take(n)).chain(total);
    let mut widths = vec![px * 1.5; columns];
    for (i, row) in shown.enumerate() {
        for (w, t) in widths.iter_mut().zip(row) {
            *w = w.max(wide(&written(t), px, i == 0 && head > 0 || c.total) + 2.0 * pad);
        }
    }
    let asked: f32 = widths.iter().sum();
    if asked > r.width() {
        // The widest give way first: every column is held to one width, the most that fits.
        let (mut lo, mut hi) = (0.0f32, r.width());
        for _ in 0..30 {
            let mid = (lo + hi) / 2.0;
            if widths.iter().map(|w| w.min(mid)).sum::<f32>() > r.width() { hi = mid } else { lo = mid }
        }
        widths.iter_mut().for_each(|w| *w = w.min(lo));
    } else {
        let more = (r.width() - asked) / columns as f32;
        widths.iter_mut().for_each(|w| *w += more);
    }
    let mut y = r.y();
    let line = |pm: &mut Canvas, row: &[String], y: f32, color: Rgba, bold: bool| {
        let mut x = r.x();
        for (k, w) in widths.iter().enumerate() {
            let t = fitted(&written(row.get(k).map_or("", |t| t.trim())), px, bold, w - 2.0 * pad);
            let (at, align) = if numeric[k] { (x + w - pad, text::Align::Right) } else { (x + pad, text::Align::Left) };
            if !t.is_empty() {
                text::text_at(pm, &t, at, y + row_h / 2.0, px, color, bold, align, false);
            }
            x += w;
        }
    };
    let rule = |pm: &mut Canvas, y: f32, thick: f32| fill(pm, c.accent, r.x(), y - thick * ppp / 2.0, r.width(), thick * ppp);
    if let Some(row) = c.rows.first().filter(|_| head > 0) {
        fill(pm, c.accent, r.x(), y, r.width(), row_h);
        line(pm, row, y, on(c.accent), true);
        y += row_h;
    } else {
        rule(pm, y, 0.8);
    }
    for (i, row) in body.iter().take(n).enumerate() {
        if c.stripes
            && i % 2 == 1
            && let Some(b) = Rect::from_xywh(r.x(), y, r.width(), row_h)
        {
            pm.fill_rect(b, &paint(c.accent, 0.09), Transform::identity(), None);
        }
        line(pm, row, y, ink, false);
        y += row_h;
    }
    if hidden > 0 {
        let t = fitted(&format!("… +{hidden}"), px, false, r.width() - 2.0 * pad);
        text::text_at(pm, &t, r.x() + pad, y + row_h / 2.0, px, ink, false, text::Align::Left, false);
        y += row_h;
    }
    if let Some(row) = total {
        rule(pm, y, 0.8);
        line(pm, row, y, ink, true);
        y += row_h;
    }
    rule(pm, y, 0.8);
}

/// A step of 1, 2 or 5 times a power of ten that cuts `span` into about `parts`.
fn nice_step(span: f64, parts: f64) -> f64 {
    let raw = (span / parts).max(f64::MIN_POSITIVE);
    let ten = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= raw * 0.999).unwrap_or(raw)
}

fn chart(pm: &mut Canvas, r: Rect, c: &Cells, show: CellsShow, pen: Pen) {
    let Pen { px, ppp, ink, comma } = pen;
    let mut data = c.series();
    if data.names.is_empty() || data.series.is_empty() {
        return placeholder(pm, r, "Chart", f64::from(ppp));
    }
    let number = |v: f64| decimal(chart_value_text(v, c.decimals), comma);
    if show == CellsShow::Pie {
        return pie(pm, r, c, &data, pen);
    }
    // One series names itself in the title; several have a key.
    let key: Vec<(String, Rgba)> = data
        .series
        .iter()
        .enumerate()
        .map(|(i, (n, _))| (n.clone(), series_color(c.accent, i)))
        .filter(|_| data.series.len() > 1)
        .collect();
    let key_h = chart_key(Some(pm), r, r.y(), &key, px, ppp, ink);
    let across = show == CellsShow::Bars;
    let stacked = c.stacked && show != CellsShow::Line && data.series.len() > 1;
    // As many names as have room for their text; the rest are said to be left out.
    let line_h = px * 1.4;
    let top = r.y() + key_h + px * 0.6;
    let room = if across { r.bottom() - top - line_h } else { r.width() - px * 3.0 };
    let least = if across { line_h } else { px * 0.6 };
    let most = ((room / least) as usize).max(1);
    let hidden = data.names.len().saturating_sub(most) + c.left_out;
    data.names.truncate(most);
    data.series.iter_mut().for_each(|s| s.1.truncate(most));
    let foot = if hidden > 0 { line_h } else { 0.0 };
    if hidden > 0 {
        let t = fitted(&format!("… +{hidden}"), px, false, r.width());
        text::text_at(pm, &t, r.x(), r.bottom() - line_h / 2.0, px, ink, false, text::Align::Left, false);
    }
    let count = data.names.len();
    // The values' span, zero among them.
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for i in 0..count {
        let of = data.series.iter().filter_map(|s| s.1.get(i).copied().flatten());
        if stacked {
            let (n, p) = of.fold((0.0, 0.0), |(n, p), v| if v < 0.0 { (n + v, p) } else { (n, p + v) });
            (lo, hi) = (lo.min(n), hi.max(p));
        } else {
            (lo, hi) = of.fold((lo, hi), |(l, h), v| (l.min(v), h.max(v)));
        }
    }
    if hi <= lo {
        hi = lo + 1.0;
    }
    let step = nice_step(hi - lo, if across { 4.0 } else { 5.0 });
    (lo, hi) = ((lo / step).floor() * step, (hi / step).ceil() * step);
    let ticks: Vec<f64> = (0..=((hi - lo) / step).round().min(50.0) as usize).map(|i| lo + step * i as f64).collect();
    // Few decimals on the axis: as many as its step has.
    let places = (-step.log10().floor()).clamp(0.0, 6.0) as u8;
    let tick = |v: f64| decimal(chart_value_text(v, Some(places)), comma);
    let tick_w = ticks.iter().map(|t| wide(&tick(*t), px * 0.9, false)).fold(0.0f32, f32::max);
    let names_w = data.names.iter().map(|n| wide(n, px, false)).fold(0.0f32, f32::max);
    // The widest value written past a bar's end: on a stack they are written on the bars.
    let past = c.values && !stacked;
    let every = data.series.iter().flat_map(|s| s.1.iter().copied().flatten());
    let value_w = if past { every.map(|v| wide(&number(v), px * 0.9, false)).fold(0.0f32, f32::max) } else { 0.0 };
    // Room for those of bars running below zero, between them and the names.
    let negative = past && lo < 0.0;
    // Upright, the names turn when they don't fit side by side.
    let slot_at = |w: f32| w / count as f32;
    let gutter = if across && negative { value_w + 3.0 * ppp } else { 0.0 };
    let left = if across { names_w.min(r.width() * 0.4) + 4.0 * ppp + gutter } else { tick_w + 4.0 * ppp };
    let turned = !across && names_w > slot_at(r.width() - left) - 2.0 * ppp;
    let below = if across {
        line_h
    } else if turned {
        names_w.min(r.height() * 0.35) + 4.0 * ppp
    } else {
        line_h
    };
    // Upright, the values are all written across, or all turned when one is wider than its bar's
    // place, or none when they are taller than that.
    let place = slot_at(r.width() - left)
        * if data.series.len() > 1 && show == CellsShow::Columns { 0.74 / data.series.len() as f32 } else { 0.95 };
    let values_turned = show == CellsShow::Columns && past && value_w > place;
    let written = !values_turned || px * 0.8 < place;
    let over = match (across || !past || !written, values_turned) {
        (true, _) => 0.0,
        (false, true) => value_w + 3.0 * ppp,
        (false, false) => line_h * 0.8,
    };
    let drop = if negative { over } else { 0.0 };
    let right = if across && past { value_w + 3.0 * ppp } else { tick_w / 2.0 * f32::from(u8::from(across)) };
    let Some(plot) = Rect::from_ltrb(r.x() + left, top + over, r.right() - right, r.bottom() - foot - below - drop)
        .filter(|p| p.width() > px && p.height() > px)
    else {
        return placeholder(pm, r, "Chart", f64::from(ppp));
    };
    let along = |v: f64| ((v - lo) / (hi - lo)) as f32;
    let at = |v: f64| if across { plot.x() + plot.width() * along(v) } else { plot.bottom() - plot.height() * along(v) };
    let hair = 0.5 * ppp;
    for t in &ticks {
        let p = at(*t);
        let grid = if *t == 0.0 { Rgba::rgb(0x80, 0x84, 0x8A) } else { Rgba::rgb(0xDD, 0xDF, 0xE3) };
        if across {
            fill(pm, grid, p - hair / 2.0, plot.y(), hair, plot.height());
            text::text_at(pm, &tick(*t), p, plot.bottom() + line_h / 2.0, px * 0.9, ink, false, text::Align::Center, false);
        } else {
            fill(pm, grid, plot.x(), p - hair / 2.0, plot.width(), hair);
            text::text_at(pm, &tick(*t), plot.x() - 3.0 * ppp, p, px * 0.9, ink, false, text::Align::Right, false);
        }
    }
    let slot = slot_at(if across { plot.height() } else { plot.width() });
    let middle = |i: usize| (if across { plot.y() } else { plot.x() }) + slot * (i as f32 + 0.5);
    for (i, name) in data.names.iter().enumerate() {
        if across {
            let t = fitted(name, px, false, left - gutter - 4.0 * ppp);
            text::text_at(pm, &t, plot.x() - gutter - 4.0 * ppp, middle(i), px, ink, false, text::Align::Right, false);
        } else if turned {
            // A name every so often when they are closer than a line.
            let every = (line_h * 0.85 / slot).ceil().max(1.0) as usize;
            if i % every == 0 {
                let t = fitted(name, px, false, below - 4.0 * ppp);
                let mid = plot.bottom() + drop + 4.0 * ppp + wide(&t, px, false) / 2.0;
                upright(pm, &t, (middle(i), mid), px, ink);
            }
        } else {
            text::text_at(pm, name, middle(i), plot.bottom() + drop + line_h / 2.0, px, ink, false, text::Align::Center, false);
        }
    }
    if show == CellsShow::Line {
        for (k, (_, vals)) in data.series.iter().enumerate() {
            let color = series_color(c.accent, k);
            let mut pb = PathBuilder::new();
            let mut down = false;
            for (i, v) in vals.iter().enumerate() {
                match v {
                    Some(v) if down => pb.line_to(middle(i), at(*v)),
                    Some(v) => {
                        pb.move_to(middle(i), at(*v));
                        down = true;
                    }
                    None => down = false,
                }
            }
            if let Some(p) = pb.finish() {
                let stroke = Stroke { width: 1.5 * ppp, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
                pm.stroke_path(&p, &paint(color, 1.0), &stroke, Transform::identity(), None);
            }
            for (i, v) in vals.iter().enumerate() {
                let Some(v) = v else { continue };
                if let Some(dot) = PathBuilder::from_circle(middle(i), at(*v), 2.0 * ppp) {
                    pm.fill_path(&dot, &paint(color, 1.0), FillRule::Winding, Transform::identity(), None);
                }
                let t = number(*v);
                if c.values && data.series.len() == 1 && value_w < slot {
                    text::text_at(pm, &t, middle(i), at(*v) - px * 0.8, px * 0.9, ink, false, text::Align::Center, false);
                }
            }
        }
        return;
    }
    let groups = if stacked { 1 } else { data.series.len() };
    let thick = slot * 0.74 / groups as f32;
    for i in 0..count {
        let (mut under, mut above) = (0.0f64, 0.0f64);
        for (k, (_, vals)) in data.series.iter().enumerate() {
            let Some(v) = vals.get(i).copied().flatten() else { continue };
            let from = match (stacked, v < 0.0) {
                (false, _) => 0.0,
                (true, true) => under,
                (true, false) => above,
            };
            let to = from + v;
            if stacked {
                if v < 0.0 { under = to } else { above = to }
            }
            let g = if stacked { 0 } else { k };
            let side = middle(i) - slot * 0.37 + thick * g as f32;
            let (a, b) = (at(from).min(at(to)), at(from).max(at(to)));
            let color = series_color(c.accent, k);
            let gap = (thick * 0.04).min(0.5 * ppp);
            if across {
                fill(pm, color, a, side + gap, b - a, thick - 2.0 * gap)
            } else {
                fill(pm, color, side + gap, a, thick - 2.0 * gap, b - a)
            }
            if !c.values {
                continue;
            }
            let t = number(v);
            let (tw, th) = (wide(&t, px * 0.9, false), px * 0.9);
            let mid = side + thick / 2.0;
            // On a stretch of a stack, where it fits; else past the bar's end.
            if stacked {
                let fits = if across { tw < b - a - 2.0 * ppp && th < thick } else { th < b - a && tw < thick };
                if fits {
                    let (x, y) = if across { ((a + b) / 2.0, mid) } else { (mid, (a + b) / 2.0) };
                    text::text_at(pm, &t, x, y, th, on(color), false, text::Align::Center, false);
                }
            } else if across && th * 0.9 < thick {
                let (x, align) = if v < 0.0 { (a - 2.0 * ppp, text::Align::Right) } else { (b + 2.0 * ppp, text::Align::Left) };
                text::text_at(pm, &t, x, mid, th, ink, false, align, false);
            } else if !across && values_turned && written {
                let y = if v < 0.0 { b + tw / 2.0 + 2.0 * ppp } else { a - tw / 2.0 - 2.0 * ppp };
                upright(pm, &t, (mid, y), th, ink);
            } else if !across && written {
                let y = if v < 0.0 { b + th * 0.7 } else { a - th * 0.7 };
                text::text_at(pm, &t, mid, y, th, ink, false, text::Align::Center, false);
            }
        }
    }
}

/// `t` read upwards, its middle at `at`.
fn upright(pm: &mut Canvas, t: &str, at: (f32, f32), px: f32, ink: Rgba) {
    let (w, h) = ((wide(t, px, false) + 4.0).ceil(), (px * 2.0).ceil());
    let Some(mut own) = pm.sub(w as u32, h as u32) else { return };
    text::text_at(&mut own, t, w / 2.0, h / 2.0, px, ink, false, text::Align::Center, false);
    // A quarter turn anticlockwise about its middle.
    let turn = Transform::from_row(0.0, -1.0, 1.0, 0.0, at.0 - h / 2.0, at.1 + w / 2.0);
    pm.place(own, turn, 1.0, rustgis_map::effects::Blend::Normal, None);
}

/// The first series as slices of a circle, clockwise from the top, with a key saying each one's
/// value and share.
fn pie(pm: &mut Canvas, r: Rect, c: &Cells, data: &rustgis_map::layout::CellSeries, pen: Pen) {
    let Pen { px, ppp, ink, comma } = pen;
    let Some((_, vals)) = data.series.first() else { return };
    let mut slices: Vec<(String, f64)> =
        data.names.iter().zip(vals).filter_map(|(n, v)| v.filter(|v| *v > 0.0).map(|v| (n.clone(), v))).collect();
    slices.sort_by(|a, b| b.1.total_cmp(&a.1));
    let all: f64 = slices.iter().map(|s| s.1).sum();
    if slices.is_empty() || !all.is_finite() {
        return placeholder(pm, r, "Chart", f64::from(ppp));
    }
    // As many as have a colour and a line in the key; the smallest go together.
    let line_h = px * 1.5;
    let beside = r.width() > r.height() * 1.25;
    let key_room = if beside { r.height() } else { r.height() * 0.45 };
    let most = ((key_room / line_h) as usize).clamp(1, SERIES.len() + 1);
    if slices.len() > most {
        let rest = slices.split_off(most.saturating_sub(1));
        slices.push((format!("… +{}", rest.len()), rest.iter().map(|s| s.1).sum()));
    }
    let key_h = line_h * slices.len() as f32;
    let (side, center) = if beside {
        let d = r.height().min(r.width() * 0.5);
        (d, (r.x() + d / 2.0, r.y() + r.height() / 2.0))
    } else {
        let d = (r.height() - key_h - px * 0.5).min(r.width());
        (d, (r.x() + r.width() / 2.0, r.y() + d / 2.0))
    };
    if side < px {
        return placeholder(pm, r, "Chart", f64::from(ppp));
    }
    let radius = side / 2.0 * 0.98;
    let mut from = 0.0f64;
    let (kx, ky) = if beside { (r.x() + side + px, center.1 - key_h / 2.0) } else { (r.x(), r.y() + side + px * 0.5) };
    for (i, (name, v)) in slices.iter().enumerate() {
        let color = series_color(c.accent, i);
        let share = v / all;
        let steps = ((share * 120.0).ceil() as usize).max(2);
        let mut pb = PathBuilder::new();
        if slices.len() > 1 {
            pb.move_to(center.0, center.1);
        }
        for k in 0..=steps {
            let a = std::f64::consts::TAU * (from + share * k as f64 / steps as f64);
            let (x, y) = (center.0 + radius * a.sin() as f32, center.1 - radius * a.cos() as f32);
            if k == 0 && slices.len() == 1 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        pb.close();
        if let Some(p) = pb.finish() {
            pm.fill_path(&p, &paint(color, 1.0), FillRule::Winding, Transform::identity(), None);
            if slices.len() > 1 {
                let white = Stroke { width: 0.7 * ppp, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
                pm.stroke_path(&p, &paint(Rgba::rgb(0xFF, 0xFF, 0xFF), 1.0), &white, Transform::identity(), None);
            }
        }
        from += share;
        let y = ky + line_h * (i as f32 + 0.5);
        let box_ = px * 0.75;
        fill(pm, color, kx, y - box_ / 2.0, box_, box_);
        let share = decimal(chart_value_text(share * 100.0, Some(1)), comma);
        let said =
            if c.values { format!(": {} ({share}%)", decimal(chart_value_text(*v, c.decimals), comma)) } else { format!(" ({share}%)") };
        let room = r.right() - kx - box_ - 3.0 * ppp;
        let name = fitted(name, px, false, (room - wide(&said, px, false)).max(px * 2.0));
        text::text_at(pm, &format!("{name}{said}"), kx + box_ + 3.0 * ppp, y, px, ink, false, text::Align::Left, false);
    }
}
