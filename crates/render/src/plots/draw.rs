//! The pen the charts draw with: shapes, text, axes, legends and colours, at the chart's scale.

use rustgis_map::Rgba;
use tiny_skia::{FillRule, Paint, PathBuilder, Rect, Stroke, Transform};

use super::stats;
use crate::canvas::Canvas;
use crate::text::{self, Align};

/// A point on the canvas, in pixels.
pub type Pt = (f32, f32);

pub struct Pen<'a> {
    pub c: &'a mut Canvas,
    /// Pixels to the point.
    pub s: f32,
    pub dark: bool,
    pub colors: Vec<Rgba>,
    /// Drawn for a journal: no ground or grid behind it, its axes black, no title (its caption
    /// says it).
    pub paper: bool,
    /// The axes' names, where others than the fields' are given.
    pub names: (Option<String>, Option<String>),
    /// Colours categories have elsewhere, by name.
    pub known: Vec<(String, Rgba)>,
}

/// A linear scale from data to pixels.
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub lo: f64,
    pub hi: f64,
    pub a: f32,
    pub b: f32,
}

impl Scale {
    pub fn new(lo: f64, hi: f64, a: f32, b: f32) -> Scale {
        let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 0.5, lo + 0.5) };
        Scale { lo, hi, a, b }
    }
    pub fn at(&self, v: f64) -> f32 {
        self.a + (self.b - self.a) * ((v - self.lo) / (self.hi - self.lo)) as f32
    }
    /// Spans its ticks: widened out to round numbers.
    pub fn nice(lo: f64, hi: f64, a: f32, b: f32) -> Scale {
        let widened = |want: usize| {
            let t = stats::ticks(lo, hi, want);
            let step = if t.len() > 1 { t[1] - t[0] } else { 0.0 };
            if step > 0.0 { ((lo / step).floor() * step, (hi / step).ceil() * step) } else { (lo, hi) }
        };
        // Percentages with room for their labels end at 120, not at 150: a finer step when the
        // round number is far past the data.
        let wide = widened(5);
        let (lo, hi) = if (wide.1 - wide.0) > 1.25 * (hi - lo) { widened(10) } else { wide };
        Scale::new(lo, hi, a, b)
    }
}

pub fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
    p.anti_alias = true;
    p
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    a.lerp(b, f64::from(t.clamp(0.0, 1.0)))
}

impl<'a> Pen<'a> {
    pub fn new(c: &'a mut Canvas, s: f32, dark: bool, colors: Vec<Rgba>) -> Pen<'a> {
        Pen { c, s: s.max(0.25), dark, colors, paper: false, names: (None, None), known: Vec::new() }
    }
    pub fn w(&self) -> f32 {
        self.c.width() as f32
    }
    pub fn h(&self) -> f32 {
        self.c.height() as f32
    }
    /// Points to pixels.
    pub fn pt(&self, v: f32) -> f32 {
        v * self.s
    }
    pub fn ground(&self) -> Rgba {
        if self.dark { Rgba::rgb(0x0B, 0x12, 0x20) } else { Rgba::rgb(0xFF, 0xFF, 0xFF) }
    }
    pub fn ink(&self) -> Rgba {
        if self.dark {
            Rgba::rgb(0xE6, 0xEE, 0xF5)
        } else if self.paper {
            Rgba::rgb(0, 0, 0)
        } else {
            Rgba::rgb(0x2B, 0x2B, 0x2B)
        }
    }
    pub fn dim(&self) -> Rgba {
        if self.dark {
            Rgba::rgb(0x9A, 0xA8, 0xB8)
        } else if self.paper {
            Rgba::rgb(0x1A, 0x1A, 0x1A)
        } else {
            Rgba::rgb(0x6B, 0x6B, 0x6B)
        }
    }
    pub fn grid(&self) -> Rgba {
        if self.dark { Rgba::new(0xFF, 0xFF, 0xFF, 28) } else { Rgba::rgb(0xEB, 0xEB, 0xEB) }
    }
    /// The panel behind the plot (the gallery's grey).
    pub fn panel(&self) -> Rgba {
        if self.dark {
            Rgba::rgb(0x11, 0x1B, 0x2E)
        } else if self.paper {
            Rgba::rgb(0xFF, 0xFF, 0xFF)
        } else {
            Rgba::rgb(0xF4, 0xF4, 0xF4)
        }
    }
    /// The `i`th category colour.
    pub fn cat(&self, i: usize) -> Rgba {
        self.colors.get(i % self.colors.len().max(1)).copied().unwrap_or(Rgba::rgb(0x69, 0xb3, 0xa2))
    }
    /// The first colour: a chart of one series.
    pub fn main(&self) -> Rgba {
        self.cat(0)
    }
    /// A sequential colour at `t` (0 low, 1 high): viridis.
    pub fn seq(&self, t: f64) -> Rgba {
        const V: [u32; 9] = [0x440154, 0x472D7B, 0x3B528B, 0x2C728E, 0x21908D, 0x27AD81, 0x5DC863, 0xAADC32, 0xFDE725];
        ramp(&V, t)
    }
    /// A diverging colour at `t` (-1 to 1): red, white, blue.
    pub fn div(&self, t: f64) -> Rgba {
        const D: [u32; 7] = [0xB2182B, 0xEF8A62, 0xFDDBC7, 0xF7F7F7, 0xD1E5F0, 0x67A9CF, 0x2166AC];
        ramp(&D, (t + 1.0) / 2.0)
    }

    pub fn background(&mut self) {
        let g = self.ground();
        self.c.fill(tiny_skia::Color::from_rgba8(g.r(), g.g(), g.b(), 255));
    }

    /// Writes the title along the top; the room left for the chart.
    pub fn title(&mut self, t: &str) -> Option<Rect> {
        let size = self.pt(13.0);
        if self.paper {
            let pad = self.pt(3.0);
            return Rect::from_ltrb(pad, pad, self.w() - pad, self.h() - pad);
        }
        let pad = self.pt(10.0);
        let ink = self.ink();
        let shown = self.fit(t, size, self.w() - 2.0 * pad, true);
        self.text(pad, pad + size * 0.6, &shown, 13.0, ink, Align::Left, true);
        Rect::from_ltrb(pad, pad + size * 1.6, self.w() - pad, self.h() - pad)
    }

    /// A small note at the bottom right.
    pub fn note(&mut self, t: &str) {
        let dim = self.dim();
        let (w, h) = (self.w(), self.h());
        self.text(w - self.pt(6.0), h - self.pt(6.0), t, 7.5, dim, Align::Right, false);
    }

    /// Text in points, `y` its middle.
    #[expect(clippy::too_many_arguments, reason = "text is drawn from its place, size, colour, alignment and weight")]
    pub fn text(&mut self, x: f32, y: f32, t: &str, size_pt: f32, color: Rgba, align: Align, bold: bool) {
        if t.is_empty() {
            return;
        }
        text::text_at(self.c, t, x, y, self.pt(size_pt), color, bold, align, false);
    }

    /// Text read upwards, its middle at (`x`, `y`).
    pub fn text_up(&mut self, x: f32, y: f32, t: &str, size_pt: f32, color: Rgba) {
        let (w, h) = (self.width(t, size_pt, false) + self.pt(4.0), self.pt(size_pt) * 1.8);
        let (cw, ch) = (w.ceil().clamp(1.0, 8000.0), h.ceil().clamp(1.0, 800.0));
        let Some(mut c) = self.c.sub(cw as u32, ch as u32) else { return };
        text::text_at(&mut c, t, cw / 2.0, ch / 2.0, self.pt(size_pt), color, false, Align::Center, false);
        // A quarter turn, on whole pixels so it stays sharp.
        let to = Transform::from_row(0.0, -1.0, 1.0, 0.0, (x - ch / 2.0).round(), (y + cw / 2.0).round());
        self.c.place(c, to, 1.0, rustgis_map::effects::Blend::Normal, None);
    }

    /// A scale of the colours from `lo` to `hi` down the right side of `area`, `of` answering each
    /// one's (0 at the least, 1 at the most); the room left of it.
    pub fn colour_bar(&mut self, area: Rect, lo: f64, hi: f64, name: &str, of: &dyn Fn(&Pen, f64) -> Rgba) -> Rect {
        let ticks = stats::ticks(lo, hi, 5);
        let step = if ticks.len() > 1 { ticks[1] - ticks[0] } else { 1.0 };
        let words: Vec<(f64, String)> =
            ticks.into_iter().filter(|v| *v >= lo - 1e-9 && *v <= hi + 1e-9).map(|v| (v, stats::tick_text(v, step))).collect();
        let wide = words.iter().map(|w| self.width(&w.1, 7.5, false)).fold(0.0, f32::max);
        let named = if name.is_empty() { 0.0 } else { self.pt(12.0) };
        let (bar, gap) = (self.pt(9.0), self.pt(10.0));
        let room = bar + gap + self.pt(5.0) + wide + named;
        if area.width() < room * 3.0 || hi <= lo {
            return area;
        }
        let x = area.right() - room + gap;
        let h = (area.height() * 0.8).min(self.pt(220.0));
        let top = area.top() + (area.height() - h) / 2.0;
        let (ink, dim) = (self.ink(), self.dim());
        const N: usize = 64;
        for i in 0..N {
            let c = of(self, 1.0 - (i as f64 + 0.5) / N as f64);
            // A little over the next, so no seam shows.
            self.rect_xywh(x, top + h * i as f32 / N as f32, bar, h / N as f32 + if i + 1 < N { 0.6 } else { 0.0 }, c);
        }
        for (v, t) in words {
            let y = top + h * (1.0 - ((v - lo) / (hi - lo)) as f32);
            self.line((x + bar, y), (x + bar + self.pt(2.5), y), dim, 0.6);
            self.text(x + bar + self.pt(5.0), y, &t, 7.5, dim, Align::Left, false);
        }
        if named > 0.0 {
            let t = self.fit(name, self.pt(8.5), h * 1.2, false);
            self.text_up(x + bar + self.pt(5.0) + wide + named * 0.6, top + h / 2.0, &t, 8.5, ink);
        }
        Rect::from_ltrb(area.left(), area.top(), area.right() - room, area.bottom()).unwrap_or(area)
    }

    /// Its width in pixels at `size_pt`.
    pub fn width(&self, t: &str, size_pt: f32, bold: bool) -> f32 {
        text::measure(t, self.pt(size_pt) / 1.33, bold)
    }

    /// `t` cut with an ellipsis to fit `max` pixels (its size given in pixels).
    pub fn fit(&self, t: &str, size_px: f32, max: f32, bold: bool) -> String {
        let width = |s: &str| text::measure(s, size_px / 1.33, bold);
        if width(t) <= max {
            return t.to_string();
        }
        let chars: Vec<char> = t.chars().collect();
        let mut n = chars.len();
        while n > 1 {
            n -= 1;
            let s: String = chars[..n].iter().collect::<String>() + "…";
            if width(&s) <= max {
                return s;
            }
        }
        "…".into()
    }

    pub fn rect(&mut self, r: Rect, color: Rgba) {
        self.c.fill_rect(r, &paint(color), Transform::identity(), None);
    }

    pub fn rect_xywh(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
        if let Some(r) = Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
            self.rect(r, color);
        }
    }

    pub fn line(&mut self, a: Pt, b: Pt, color: Rgba, width_pt: f32) {
        self.polyline(&[a, b], color, width_pt);
    }

    pub fn polyline(&mut self, pts: &[Pt], color: Rgba, width_pt: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            pb.line_to(p.0, p.1);
        }
        if let Some(path) = pb.finish() {
            let st = Stroke {
                width: self.pt(width_pt),
                line_join: tiny_skia::LineJoin::Round,
                line_cap: tiny_skia::LineCap::Round,
                ..Default::default()
            };
            self.c.stroke_path(&path, &paint(color), &st, Transform::identity(), None);
        }
    }

    pub fn polygon(&mut self, pts: &[Pt], fill: Rgba, edge: Option<(Rgba, f32)>) {
        if pts.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            pb.line_to(p.0, p.1);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.fill_path(&path, fill, edge);
        }
    }

    pub fn fill_path(&mut self, path: &tiny_skia::Path, fill: Rgba, edge: Option<(Rgba, f32)>) {
        if fill.a() > 0 {
            self.c.fill_path(path, &paint(fill), FillRule::Winding, Transform::identity(), None);
        }
        if let Some((c, w)) = edge {
            let st = Stroke { width: self.pt(w), line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            self.c.stroke_path(path, &paint(c), &st, Transform::identity(), None);
        }
    }

    pub fn stroke_path(&mut self, path: &tiny_skia::Path, color: Rgba, width_pt: f32) {
        let stroke = tiny_skia::Stroke { width: self.pt(width_pt).max(0.5), ..Default::default() };
        self.c.stroke_path(path, &paint(color), &stroke, Transform::identity(), None);
    }

    /// A box with round corners.
    #[expect(clippy::too_many_arguments, reason = "a box is its place, size, corners and colours")]
    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Rgba, edge: Option<(Rgba, f32)>) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.quad_to(x + w, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.quad_to(x, y + h, x, y + h - r);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        if let Some(path) = pb.finish() {
            self.fill_path(&path, fill, edge);
        }
    }

    pub fn circle(&mut self, c: Pt, r: f32, fill: Rgba, edge: Option<(Rgba, f32)>) {
        if let Some(path) = PathBuilder::from_circle(c.0, c.1, r.max(0.3)) {
            self.fill_path(&path, fill, edge);
        }
    }

    /// An annular sector round `c` from angle `a0` to `a1` (radians, 0 at the top, clockwise),
    /// radii `r0` (0: a slice) to `r1`.
    pub fn sector(&mut self, c: Pt, r0: f32, r1: f32, a0: f32, a1: f32, fill: Rgba, edge: Option<(Rgba, f32)>) {
        let steps = (((a1 - a0).abs() / 0.05).ceil() as usize).clamp(2, 400);
        let at = |r: f32, a: f32| (c.0 + r * a.sin(), c.1 - r * a.cos());
        let mut pts: Vec<Pt> = (0..=steps).map(|i| at(r1, a0 + (a1 - a0) * i as f32 / steps as f32)).collect();
        if r0 > 0.0 {
            pts.extend((0..=steps).rev().map(|i| at(r0, a0 + (a1 - a0) * i as f32 / steps as f32)));
        } else {
            pts.push(c);
        }
        self.polygon(&pts, fill, edge);
    }

    /// A legend of `items` in a row under the title (wrapping); the room left under it.
    pub fn legend_top(&mut self, area: Rect, items: &[(String, Rgba)]) -> Rect {
        if items.len() < 2 {
            return area;
        }
        let size = 8.5;
        let (sw, gap) = (self.pt(9.0), self.pt(12.0));
        let row_h = self.pt(14.0);
        let (mut x, mut y) = (area.left(), area.top() + row_h * 0.5);
        let ink = self.ink();
        for (name, color) in items.iter().take(24) {
            let t = self.fit(name, self.pt(size), area.width() * 0.4, false);
            let w = sw + self.pt(4.0) + self.width(&t, size, false);
            if x + w > area.right() && x > area.left() {
                x = area.left();
                y += row_h;
            }
            self.rect_xywh(x, y - sw / 2.0, sw, sw, *color);
            self.text(x + sw + self.pt(4.0), y, &t, size, ink, Align::Left, false);
            x += w + gap;
        }
        Rect::from_ltrb(area.left(), y + row_h * 0.7, area.right(), area.bottom()).unwrap_or(area)
    }

    /// Axes in `area`: the room for the plot inside them, with a grid, ticks and labels, `x` a
    /// numeric scale (or categories, `cats`) and `y` numeric. Answers the plot's rectangle and
    /// the scales.
    pub fn axes(&mut self, area: Rect, x: Axis, y: Axis, x_name: &str, y_name: &str) -> (Rect, Scale, Scale) {
        let tick = 8.0;
        let (x_own, y_own) = self.names.clone();
        let (x_name, y_name) = (x_own.as_deref().unwrap_or(x_name), y_own.as_deref().unwrap_or(y_name));
        let paper = self.paper;
        let y_text_w = match &y {
            Axis::Num(lo, hi) => stats::ticks(*lo, *hi, 6)
                .iter()
                .map(|t| self.width(&stats::tick_text(*t, (hi - lo) / 5.0), tick, false))
                .fold(0.0, f32::max),
            Axis::Cats(c) => c.iter().map(|t| self.width(t, tick, false)).fold(0.0, f32::max).min(area.width() * 0.3),
            Axis::Dates(..) => self.width("2026-12", tick, false),
        };
        let left = area.left() + y_text_w + self.pt(if y_name.is_empty() { 8.0 } else { 20.0 }) + self.pt(if paper { 2.0 } else { 0.0 });
        let bottom = area.bottom() - self.pt(if x_name.is_empty() { 16.0 } else { 28.0 });
        // The y axis's name sits over the plot, clear of its top tick.
        // (Beside it, read upwards, in a paper.)
        let top = area.top() + self.pt(if y_name.is_empty() || paper { 4.0 } else { 16.0 });
        let right = area.right() - self.pt(8.0);
        let plot = Rect::from_ltrb(left, top, right.max(left + 10.0), bottom.max(top + 10.0)).unwrap_or(area);
        let panel = self.panel();
        self.rect(plot, panel);
        let (grid, dim, ink) = (self.grid(), self.dim(), self.ink());
        let xs = match &x {
            Axis::Num(lo, hi) | Axis::Dates(lo, hi) => Scale::nice(*lo, *hi, plot.left(), plot.right()),
            Axis::Cats(c) => Scale::new(-0.5, c.len() as f64 - 0.5, plot.left(), plot.right()),
        };
        let ys = match &y {
            Axis::Num(lo, hi) | Axis::Dates(lo, hi) => Scale::nice(*lo, *hi, plot.bottom(), plot.top()),
            Axis::Cats(c) => Scale::new(-0.5, c.len() as f64 - 0.5, plot.bottom(), plot.top()),
        };
        // Black axes at the left and foot, with ticks outward.
        let reach = self.pt(3.0);
        if paper {
            self.line((plot.left(), plot.top()), (plot.left(), plot.bottom()), ink, 0.8);
            self.line((plot.left(), plot.bottom()), (plot.right(), plot.bottom()), ink, 0.8);
        }
        let (tx, ty) = if paper { (self.pt(10.0), self.pt(6.0)) } else { (self.pt(8.0), self.pt(4.0)) };
        // Across.
        match &x {
            Axis::Num(..) => {
                let t = stats::ticks(xs.lo, xs.hi, 6);
                let step = if t.len() > 1 { t[1] - t[0] } else { 1.0 };
                for v in t {
                    let px = xs.at(v);
                    if paper {
                        self.line((px, plot.bottom()), (px, plot.bottom() + reach), ink, 0.8);
                    } else {
                        self.line((px, plot.top()), (px, plot.bottom()), grid, 0.7);
                    }
                    self.text(px, plot.bottom() + tx, &stats::tick_text(v, step), tick, dim, Align::Center, false);
                }
            }
            Axis::Dates(..) => {
                for (v, t) in date_ticks(xs.lo, xs.hi) {
                    let px = xs.at(v);
                    if paper {
                        self.line((px, plot.bottom()), (px, plot.bottom() + reach), ink, 0.8);
                    } else {
                        self.line((px, plot.top()), (px, plot.bottom()), grid, 0.7);
                    }
                    self.text(px, plot.bottom() + tx, &t, tick, dim, Align::Center, false);
                }
            }
            Axis::Cats(c) => {
                let each = plot.width() / c.len().max(1) as f32;
                let every = ((self.pt(40.0) / each).ceil() as usize).max(1);
                for (i, name) in c.iter().enumerate() {
                    if i % every != 0 {
                        continue;
                    }
                    let px = xs.at(i as f64);
                    let t = self.fit(name, self.pt(tick), each * every as f32 - self.pt(2.0), false);
                    self.text(px, plot.bottom() + tx, &t, tick, dim, Align::Center, false);
                }
            }
        }
        // Up.
        match &y {
            Axis::Num(..) | Axis::Dates(..) => {
                let t = stats::ticks(ys.lo, ys.hi, 6);
                let step = if t.len() > 1 { t[1] - t[0] } else { 1.0 };
                for v in t {
                    let py = ys.at(v);
                    if paper {
                        self.line((plot.left() - reach, py), (plot.left(), py), ink, 0.8);
                    } else {
                        self.line((plot.left(), py), (plot.right(), py), grid, 0.7);
                    }
                    self.text(plot.left() - ty, py, &stats::tick_text(v, step), tick, dim, Align::Right, false);
                }
            }
            Axis::Cats(c) => {
                let each = plot.height() / c.len().max(1) as f32;
                let every = ((self.pt(11.0) / each).ceil() as usize).max(1);
                for (i, name) in c.iter().enumerate() {
                    if i % every == 0 {
                        let t = self.fit(name, self.pt(tick), y_text_w, false);
                        self.text(plot.left() - ty, ys.at(i as f64), &t, tick, dim, Align::Right, false);
                    }
                }
            }
        }
        if !x_name.is_empty() {
            let t = self.fit(x_name, self.pt(9.0), plot.width(), false);
            self.text((plot.left() + plot.right()) / 2.0, area.bottom() - self.pt(6.0), &t, 9.0, ink, Align::Center, false);
        }
        if !y_name.is_empty() && paper {
            let t = self.fit(y_name, self.pt(9.0), plot.height(), false);
            self.text_up(area.left() + self.pt(6.0), (plot.top() + plot.bottom()) / 2.0, &t, 9.0, ink);
        } else if !y_name.is_empty() {
            let t = self.fit(y_name, self.pt(9.0), plot.height(), false);
            self.text(area.left(), area.top() + self.pt(6.0), &t, 9.0, ink, Align::Left, false);
        }
        (plot, xs, ys)
    }
}

/// What an axis shows.
pub enum Axis {
    Num(f64, f64),
    /// Days since 1970.
    Dates(f64, f64),
    Cats(Vec<String>),
}

/// Ticks for dates from `lo` to `hi` (days since 1970): years, months or days by the span, each
/// with its text.
pub fn date_ticks(lo: f64, hi: f64) -> Vec<(f64, String)> {
    let span = hi - lo;
    let (y0, m0, _) = ymd(lo);
    let (y1, m1, _) = ymd(hi);
    if span > 3.0 * 365.0 {
        let years = (y1 - y0).max(1);
        let step = [1, 2, 5, 10, 20, 50, 100].into_iter().find(|s| years / s <= 6).unwrap_or(100);
        return (y0..=y1 + 1)
            .filter(|y| y % step == 0)
            .map(|y| (days_of(y, 1, 1), y.to_string()))
            .filter(|(d, _)| *d >= lo && *d <= hi)
            .collect();
    }
    if span > 60.0 {
        let months = (y1 - y0) * 12 + (m1 - m0) + 1;
        let step = [1, 2, 3, 6, 12].into_iter().find(|s| months / s <= 6).unwrap_or(12);
        let mut out = Vec::new();
        let (mut y, mut m) = (y0, m0);
        while (y, m) <= (y1, m1) {
            if (m - 1) % step == 0 {
                let d = days_of(y, m, 1);
                if d >= lo && d <= hi {
                    out.push((d, format!("{y}-{m:02}")));
                }
            }
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
        return out;
    }
    stats::ticks(lo, hi, 5)
        .into_iter()
        .map(|d| {
            let (_, m, dd) = ymd(d);
            (d, format!("{m:02}-{dd:02}"))
        })
        .collect()
}

/// The day count since 1970 of a date.
pub fn days_of(y: i64, m: i64, d: i64) -> f64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as f64
}

/// The year, month and day of a day count since 1970.
pub fn ymd(days: f64) -> (i64, i64, i64) {
    let z = days.floor() as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The day a text written as a date (2024-03-15, 2024/3/15) is, since 1970.
pub fn day_of(t: &str) -> Option<i64> {
    let p: Vec<i64> = t.trim().get(..10).unwrap_or(t.trim()).split(['-', '/']).map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match p.as_slice() {
        [y, m, d] if *y > 999 && (1..=12).contains(m) && (1..=31).contains(d) => Some(days_of(*y, *m, *d) as i64),
        _ => None,
    }
}

/// A day count since 1970 as its date.
#[cfg(test)]
pub fn date_text(days: f64) -> String {
    let (y, m, d) = ymd(days);
    format!("{y}-{m:02}-{d:02}")
}

fn ramp(stops: &[u32], t: f64) -> Rgba {
    let c = |v: u32| Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    if !t.is_finite() {
        return c(stops[0]);
    }
    let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
    let i = (x.floor() as usize).min(stops.len() - 2);
    c(stops[i]).lerp(c(stops[i + 1]), x - i as f64)
}
