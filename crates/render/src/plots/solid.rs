//! Charts in three dimensions: surfaces, bars, points, paths, ribbons and pies, turned and tilted
//! as asked. Each is faces, lines and balls in a box, drawn from the farthest to the nearest.

use rustgis_map::Rgba;
use tiny_skia::Rect;

use super::draw::{Axis, Pen, Pt, Scale, date_ticks, mix};
use super::flow::graph;
use super::formula::Formula;
use super::kinds::{alpha, legend, measure_name, none_left, ranked};
use super::stats::{self, Stat};
use super::{Cell, Frame, PlotKind, PlotNotes, PlotSpec};
use crate::text::Align;

type P3 = [f64; 3];

/// A colour ramp from low to high as MATLAB's surfaces have it, but even in its steps.
const TURBO: [u32; 11] = [0x30123B, 0x4454C4, 0x4490FE, 0x1FC8DE, 0x29EFA2, 0x7DFF56, 0xC1F334, 0xF1CA3A, 0xFE922A, 0xEA4F0D, 0x990C0A];

pub(super) fn draw(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    match spec.kind {
        PlotKind::Surface3d => surface(p, area, spec, f, notes),
        PlotKind::Function3d => function(p, area, spec),
        PlotKind::Bars3d | PlotKind::Cylinders3d | PlotKind::Cones3d | PlotKind::Lollipops3d | PlotKind::StackedBars3d => {
            bars(p, area, spec, f, notes)
        }
        PlotKind::Histogram3d => histogram(p, area, spec, f, notes),
        PlotKind::Scatter3d => scatter(p, area, spec, f, notes),
        PlotKind::Path3d => path(p, area, spec, f, notes),
        PlotKind::Ribbon3d | PlotKind::Area3d => ribbons(p, area, spec, f, notes),
        PlotKind::Pie3d | PlotKind::Donut3d => pie(p, area, spec, f, notes),
        PlotKind::Pyramid3d => pyramid(p, area, spec, f, notes),
        PlotKind::Infographic3d => infographic(p, area, spec, f, notes),
        _ => network(p, area, spec, f, notes),
    }
}

/// The eye: how the box is turned and tilted, and where it stands on the page.
struct Eye {
    sin: f64,
    cos: f64,
    tilt_sin: f64,
    tilt_cos: f64,
    /// Half the box each way.
    half: P3,
    c: Pt,
    s: f64,
}

/// How far the eye stands, in half boxes: near enough to see depth, far enough to read off.
const FAR: f64 = 7.0;

impl Eye {
    /// The box `half` large in `area`, with `margin` points left round it for words.
    fn new(p: &Pen, area: Rect, spec: &PlotSpec, half: P3, margin: f32) -> Eye {
        let (turn, tilt) = (spec.turn.to_radians(), spec.tilt.clamp(3.0, 88.0).to_radians());
        let mut eye = Eye { sin: turn.sin(), cos: turn.cos(), tilt_sin: tilt.sin(), tilt_cos: tilt.cos(), half, c: (0.0, 0.0), s: 1.0 };
        // As large as fits however it is turned, so a turn doesn't swell and shrink it.
        let round = half[0].hypot(half[1]);
        let (w, h) = (f64::from(area.width() - 2.0 * p.pt(margin)), f64::from(area.height() - 1.4 * p.pt(margin)));
        let high = half[2] * eye.tilt_cos + round * eye.tilt_sin;
        eye.s = (w / (2.0 * round)).min(h / (2.0 * high)).max(4.0) / 1.02;
        eye.c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0 - p.pt(margin) * 0.1);
        eye
    }
    /// Where a place shows, and how far it is.
    fn see(&self, q: P3) -> (Pt, f64) {
        let across = q[0] * self.cos - q[1] * self.sin;
        let into = q[0] * self.sin + q[1] * self.cos;
        let up = q[2] * self.tilt_cos + into * self.tilt_sin;
        let depth = into * self.tilt_cos - q[2] * self.tilt_sin;
        let k = FAR / (FAR + depth) * self.s;
        ((self.c.0 + (across * k) as f32, self.c.1 - (up * k) as f32), depth)
    }
    fn at(&self, q: P3) -> Pt {
        self.see(q).0
    }
    /// The sides of the box at its back: 1 or -1 along x and y.
    fn back(&self) -> (f64, f64) {
        (if self.sin >= 0.0 { 1.0 } else { -1.0 }, if self.cos >= 0.0 { 1.0 } else { -1.0 })
    }
    /// How much of the light a face with these corners takes, 0 to 1: it comes from over the
    /// eye's left shoulder.
    fn light(&self, q: &[P3]) -> f32 {
        let [a, b, c] = match q {
            [a, b, c] => [*a, *b, *c],
            // By its diagonals.
            [a, b, c, d, ..] => {
                let u = sub(*c, *a);
                let v = sub(*d, *b);
                return self.lit(cross(u, v));
            }
            _ => return 1.0,
        };
        self.lit(cross(sub(b, a), sub(c, a)))
    }
    fn lit(&self, n: P3) -> f32 {
        let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if long < 1e-12 {
            return 1.0;
        }
        let across = n[0] * self.cos - n[1] * self.sin;
        let into = n[0] * self.sin + n[1] * self.cos;
        (((across * -0.45 + into * -0.4 + n[2] * 0.8) / long).abs()).min(1.0) as f32
    }
    /// Whether a face whose corners run anticlockwise as seen from outside is turned to the eye.
    fn faces(&self, q: &[P3]) -> bool {
        let pts: Vec<Pt> = q.iter().map(|c| self.at(*c)).collect();
        area_of(&pts) < 0.0
    }
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(u: P3, v: P3) -> P3 {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

/// Twice a polygon's area on the page, negative when it runs anticlockwise as seen.
fn area_of(pts: &[Pt]) -> f32 {
    (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
}

/// `c` in a light of `t`, 0 to 1.
fn lit(c: Rgba, t: f32) -> Rgba {
    let shade = mix(Rgba::rgb(0, 0, 0), c, 0.55 + 0.45 * t);
    mix(shade, Rgba::rgb(255, 255, 255), ((t - 0.85) * 0.8).max(0.0)).with_alpha(c.a())
}

/// Something drawn in the box.
enum Thing {
    Face {
        q: Vec<P3>,
        fill: Rgba,
        edge: Option<(Rgba, f32)>,
    },
    Line {
        a: P3,
        b: P3,
        color: Rgba,
        width: f32,
    },
    /// A ball, its radius in points.
    Ball {
        at: P3,
        r: f32,
        fill: Rgba,
    },
}

/// Draws the things from the farthest to the nearest.
fn show(p: &mut Pen, eye: &Eye, things: Vec<Thing>) {
    let far = |t: &Thing| match t {
        Thing::Face { q, .. } => q.iter().map(|c| eye.see(*c).1).sum::<f64>() / q.len().max(1) as f64,
        Thing::Line { a, b, .. } => (eye.see(*a).1 + eye.see(*b).1) / 2.0 - 1e-3,
        Thing::Ball { at, .. } => eye.see(*at).1,
    };
    let mut order: Vec<(f64, Thing)> = things.into_iter().map(|t| (far(&t), t)).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (depth, t) in order {
        match t {
            Thing::Face { q, fill, edge } => {
                let pts: Vec<Pt> = q.iter().map(|c| eye.at(*c)).collect();
                p.polygon(&pts, fill, edge);
            }
            Thing::Line { a, b, color, width } => p.line(eye.at(a), eye.at(b), color, width),
            Thing::Ball { at, r, fill } => ball(p, eye.at(at), r * (FAR / (FAR + depth)) as f32, fill),
        }
    }
}

/// A ball with the light on its upper left.
fn ball(p: &mut Pen, at: Pt, r: f32, fill: Rgba) {
    let px = p.pt(r);
    p.circle(at, px, mix(Rgba::rgb(0, 0, 0), fill, 0.72).with_alpha(fill.a()), None);
    p.circle((at.0 - px * 0.12, at.1 - px * 0.14), px * 0.82, fill, None);
    if px > 2.0 {
        p.circle((at.0 - px * 0.3, at.1 - px * 0.34), px * 0.3, alpha(Rgba::rgb(255, 255, 255), 150), None);
    }
}

/// The colour ramp of the palette picked: viridis and magma as they are, turbo for the others,
/// whose colours are for categories.
fn ramp(p: &Pen, spec: &PlotSpec) -> Vec<Rgba> {
    match spec.palette.as_str() {
        "viridis" | "magma" => p.colors.clone(),
        // Even in lightness, so it reads in print and to everyone.
        _ if spec.paper => (0..=8).map(|i| p.seq(f64::from(i) / 8.0)).collect(),
        _ => TURBO.iter().map(|c| Rgba::rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8)).collect(),
    }
}

fn along(ramp: &[Rgba], t: f64) -> Rgba {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 } * (ramp.len().max(2) - 1) as f64;
    let i = (t.floor() as usize).min(ramp.len().saturating_sub(2));
    match (ramp.get(i), ramp.get(i + 1)) {
        (Some(a), Some(b)) => a.lerp(*b, t - i as f64),
        (Some(a), None) => *a,
        _ => Rgba::rgb(0x69, 0xb3, 0xa2),
    }
}

/// The box's three scales, from data to places in it.
struct Room {
    eye: Eye,
    x: Scale,
    y: Scale,
    z: Scale,
}

impl Room {
    fn at(&self, x: f64, y: f64, z: f64) -> P3 {
        [f64::from(self.x.at(x)), f64::from(self.y.at(y)), f64::from(self.z.at(z))]
    }
    fn floor(&self) -> f64 {
        -self.eye.half[2]
    }
}

/// The box with its floor and two back walls, their grid, ticks and names.
fn room(p: &mut Pen, area: Rect, spec: &PlotSpec, axes: (Axis, Axis, (f64, f64)), names: [&str; 3], half: P3) -> Room {
    let eye = Eye::new(p, area, spec, half, 27.0);
    let own = p.names.clone();
    let names = [own.0.as_deref().unwrap_or(names[0]), own.1.as_deref().unwrap_or(names[1]), names[2]];
    let scale = |a: &Axis, h: f64| match a {
        Axis::Num(lo, hi) | Axis::Dates(lo, hi) => Scale::new(*lo, *hi, -h as f32, h as f32),
        Axis::Cats(c) => Scale::new(-0.5, c.len() as f64 - 0.5, -h as f32, h as f32),
    };
    let (x, y) = (scale(&axes.0, half[0]), scale(&axes.1, half[1]));
    let z = Scale::nice(axes.2.0, axes.2.1, -half[2] as f32, half[2] as f32);
    let (bx, by) = eye.back();
    let [hx, hy, hz] = half;
    let (panel, grid, dim, ink) = (p.panel(), p.grid(), p.dim(), p.ink());
    let line = mix(grid.with_alpha(255), dim, 0.35);
    // The walls.
    for (q, t) in [
        ([[-hx, -hy, -hz], [hx, -hy, -hz], [hx, hy, -hz], [-hx, hy, -hz]], 1.0f32),
        ([[bx * hx, -hy, -hz], [bx * hx, hy, -hz], [bx * hx, hy, hz], [bx * hx, -hy, hz]], 0.55),
        ([[-hx, by * hy, -hz], [hx, by * hy, -hz], [hx, by * hy, hz], [-hx, by * hy, hz]], 0.0),
    ] {
        let pts = q.map(|c| eye.at(c));
        p.polygon(&pts, mix(p.ground(), panel, t), Some((line, 0.7)));
    }
    // Ticks: where along the axis, and their words.
    let ticks = |a: &Axis, s: &Scale| -> Vec<(f64, String)> {
        match a {
            Axis::Num(..) => {
                let t = stats::ticks(s.lo, s.hi, 5);
                let step = if t.len() > 1 { t[1] - t[0] } else { 1.0 };
                t.into_iter().map(|v| (v, stats::tick_text(v, step))).collect()
            }
            Axis::Dates(..) => date_ticks(s.lo, s.hi),
            Axis::Cats(c) => c.iter().enumerate().map(|(i, n)| (i as f64, n.clone())).collect(),
        }
    };
    let middle = eye.at([0.0, 0.0, -hz]);
    let mut said: Vec<Pt> = Vec::new();
    // Along the floor's front edges: x at the front of y, y at the front of x.
    for (axis, s, across, name) in [(&axes.0, &x, true, names[0]), (&axes.1, &y, false, names[1])] {
        let place = |v: f64, out: f64| -> P3 { if across { [v, -by * (hy + out), -hz] } else { [-bx * (hx + out), v, -hz] } };
        let list = ticks(axis, s);
        let (a, b) = (eye.at(place(-1.0, 0.0)), eye.at(place(1.0, 0.0)));
        // Words go away from the box, across or down as the edge runs.
        let out = eye.at(place(0.0, 0.3));
        let edge = eye.at(place(0.0, 0.0));
        let side = (out.0 - edge.0) / (out.0 - edge.0).hypot(out.1 - edge.1).max(1e-3);
        let align = if side > 0.35 {
            Align::Left
        } else if side < -0.35 {
            Align::Right
        } else {
            Align::Center
        };
        // One word clears the next beside it or below it.
        let each = if across { hx } else { hy } as f32 / list.len().max(1) as f32;
        let (dx, dy) = ((b.0 - a.0).abs() * each, (b.1 - a.1).abs() * each);
        let wide = list.iter().map(|t| p.width(&t.1, 8.0, false)).fold(0.0, f32::max).min(p.pt(76.0)) + p.pt(5.0);
        let every = (wide / dx.max(0.1)).min(p.pt(10.5) / dy.max(0.1)).ceil().max(1.0) as usize;
        let gap = p.pt(5.0);
        let mut widest = 0.0f32;
        for (i, (v, t)) in list.iter().enumerate() {
            let at = f64::from(s.at(*v));
            // Up the back wall and over the floor.
            if !matches!(axis, Axis::Cats(_)) {
                let (f0, f1) = (eye.at(place(at, 0.0)), eye.at(if across { [at, by * hy, -hz] } else { [bx * hx, at, -hz] }));
                let up = eye.at(if across { [at, by * hy, hz] } else { [bx * hx, at, hz] });
                p.polyline(&[f0, f1, up], line, 0.5);
            }
            if i % every == 0 {
                let q = eye.at(place(at, 0.0));
                let t = p.fit(t, p.pt(8.0), p.pt(76.0), false);
                widest = widest.max(p.width(&t, 8.0, false));
                let dy = gap * (1.0 - side.abs()) + p.pt(4.0);
                p.text(q.0 + gap * side, q.1 + dy, &t, 8.0, dim, align, false);
                said.push((q.0 + gap * side, q.1 + dy));
            }
        }
        if !name.is_empty() {
            // Beyond the words, by the middle of the edge.
            let (dx, dy) = (edge.0 - middle.0, edge.1 - middle.1);
            let d = dx.hypot(dy).max(1.0);
            let beyond = if align == Align::Center { p.pt(20.0) } else { p.pt(12.0) + widest * side.abs() };
            let (qx, qy) = (edge.0 + dx / d * beyond, edge.1 + (dy / d * beyond).abs().max(p.pt(12.0)));
            let t = p.fit(name, p.pt(9.0), p.pt(130.0), false);
            // Whole on the page.
            let w = p.width(&t, 9.0, false);
            let left = match align {
                Align::Left => qx,
                Align::Right => qx - w,
                Align::Center => qx - w / 2.0,
            };
            let left = left.clamp(area.left(), (area.right() - w).max(area.left()));
            p.text(left, qy.min(area.bottom()), &t, 9.0, ink, Align::Left, false);
        }
    }
    // Up: at the box's leftmost upright.
    let uprights = [(-bx * hx, by * hy), (bx * hx, -by * hy)];
    let (ux, uy) = if eye.at([uprights[0].0, uprights[0].1, 0.0]).0 <= eye.at([uprights[1].0, uprights[1].1, 0.0]).0 {
        uprights[0]
    } else {
        uprights[1]
    };
    let t = stats::ticks(z.lo, z.hi, 5);
    let step = if t.len() > 1 { t[1] - t[0] } else { 1.0 };
    for v in t {
        let h = f64::from(z.at(v));
        let round = [[-bx * hx, by * hy, h], [bx * hx, by * hy, h], [bx * hx, -by * hy, h]].map(|q| eye.at(q));
        p.polyline(&round, line, 0.5);
        let q = eye.at([ux, uy, h]);
        // (The lowest may stand where the floor's last does.)
        if said.iter().all(|s| (s.0 - q.0).abs() > p.pt(24.0) || (s.1 - q.1).abs() > p.pt(8.5)) {
            p.text(q.0 - p.pt(5.0), q.1, &stats::tick_text(v, step), 8.0, dim, Align::Right, false);
        }
    }
    if !names[2].is_empty() {
        let q = eye.at([ux, uy, hz]);
        let t = p.fit(names[2], p.pt(9.0), p.pt(150.0), false);
        p.text((q.0 - p.pt(20.0)).max(area.left()), (q.1 - p.pt(11.0)).max(area.top()), &t, 9.0, ink, Align::Left, false);
    }
    Room { eye, x, y, z }
}

// Surfaces.

/// A grid of heights as a surface coloured by height, with its mesh and, on the floor under it,
/// its contours. `None` where there is no height.
fn mesh(p: &mut Pen, spec: &PlotSpec, room: &Room, grid: &[Option<f64>], n: usize, at: impl Fn(usize, usize) -> (f64, f64)) {
    let colours = ramp(p, spec);
    let (lo, hi) = stats::range(grid.iter().flatten().copied()).unwrap_or((0.0, 1.0));
    let t = |v: f64| (v - lo) / (hi - lo).max(1e-12);
    let floor = room.floor();
    if spec.contours {
        const LEVELS: usize = 9;
        for k in 1..=LEVELS {
            let level = lo + (hi - lo) * k as f64 / (LEVELS + 1) as f64;
            let color = along(&colours, t(level));
            for (a, b) in contour(grid, n, level) {
                let place = |(c, r): (f64, f64)| {
                    let (x0, y0) = at(0, 0);
                    let (x1, y1) = at(n - 1, n - 1);
                    let q = room.at(x0 + (x1 - x0) * c / (n - 1) as f64, y0 + (y1 - y0) * r / (n - 1) as f64, lo);
                    room.eye.at([q[0], q[1], floor])
                };
                p.line(place(a), place(b), color, 0.9);
            }
        }
    }
    let line = alpha(if p.dark { Rgba::rgb(0, 0, 0) } else { Rgba::rgb(0x18, 0x18, 0x18) }, 150);
    let mut things = Vec::with_capacity((n - 1) * (n - 1));
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let corner = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)];
            let Some(v) = corner.iter().map(|(c, r)| grid[r * n + c]).collect::<Option<Vec<f64>>>() else { continue };
            let q: Vec<P3> = corner
                .iter()
                .zip(&v)
                .map(|((c, r), v)| {
                    let (x, y) = at(*c, *r);
                    room.at(x, y, *v)
                })
                .collect();
            let fill = lit(along(&colours, t(v.iter().sum::<f64>() / 4.0)), room.eye.light(&q));
            let edge = if spec.mesh { (line, 0.35) } else { (fill, 0.5) };
            things.push(Thing::Face { q, fill, edge: Some(edge) });
        }
    }
    show(p, &room.eye, things);
}

/// The pieces of the line at `level` through a grid of heights, in columns and rows (marching
/// squares).
fn contour(grid: &[Option<f64>], n: usize, level: f64) -> Vec<((f64, f64), (f64, f64))> {
    let mut out = Vec::new();
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let corner = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)];
            let Some(v) = corner.iter().map(|(c, r)| grid[r * n + c]).collect::<Option<Vec<f64>>>() else { continue };
            let mut cut = Vec::with_capacity(4);
            for k in 0..4 {
                let (a, b) = (corner[k], corner[(k + 1) % 4]);
                let (va, vb) = (v[k], v[(k + 1) % 4]);
                if (va >= level) != (vb >= level) {
                    let t = (level - va) / (vb - va);
                    let between = |a: usize, b: usize| a as f64 + (b as f64 - a as f64) * t;
                    cut.push((between(a.0, b.0), between(a.1, b.1)));
                }
            }
            for [a, b] in cut.as_chunks::<2>().0 {
                out.push((*a, *b));
            }
        }
    }
    out
}

/// The rows as places: across, along and up; those without all three left out.
fn places(spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<Vec<(usize, P3)>, String> {
    // Without fields for them, where the features are.
    let (x, y): (Vec<Option<f64>>, Vec<Option<f64>>) = if spec.x.is_none() || spec.y.is_none() {
        if f.place.iter().all(Option::is_none) {
            return Err(format!("a {} of a table needs fields for x and y", spec.kind.name()));
        }
        f.place.iter().map(|c| (c.map(|c| c.0), c.map(|c| c.1))).unzip()
    } else {
        (f.x.iter().map(Cell::num).collect(), f.y.iter().map(Cell::num).collect())
    };
    let got: Vec<(usize, P3)> = (0..f.rows)
        .filter_map(|i| Some((i, [*x.get(i)?.as_ref()?, *y.get(i)?.as_ref()?, f.value.get(i)?.num()?])))
        .filter(|(_, q)| q.iter().all(|v| v.is_finite()))
        .collect();
    notes.skipped += f.rows - got.len();
    if got.is_empty() { Err(none_left("all three numbers")) } else { Ok(got) }
}

/// The names of the axes across and along.
fn floor_names(spec: &PlotSpec) -> [&str; 2] {
    match (&spec.x, &spec.y) {
        (Some(x), Some(y)) => [x, y],
        _ => ["Longitude", "Latitude"],
    }
}

fn extent(q: &[(usize, P3)], k: usize) -> (f64, f64) {
    stats::range(q.iter().map(|q| q.1[k])).unwrap_or((0.0, 1.0))
}

fn surface(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let got = places(spec, f, notes)?;
    if got.len() < 3 {
        return Err("a surface needs three places or more".into());
    }
    let ((xl, xh), (yl, yh)) = (extent(&got, 0), extent(&got, 1));
    // The means of the values close together, so many rows are worked through once.
    const BINS: usize = 48;
    let mut bins: std::collections::BTreeMap<(usize, usize), [f64; 4]> = std::collections::BTreeMap::new();
    let bin = |v: f64, lo: f64, hi: f64| (((v - lo) / (hi - lo)).clamp(0.0, 1.0) * BINS as f64) as usize;
    for (_, q) in &got {
        let b = bins.entry((bin(q[0], xl, xh), bin(q[1], yl, yh))).or_default();
        for (k, v) in [(q[0] - xl) / (xh - xl), (q[1] - yl) / (yh - yl), q[2], 1.0].into_iter().enumerate() {
            b[k] += v;
        }
    }
    let known: Vec<P3> = bins.values().map(|b| [b[0] / b[3], b[1] / b[3], b[2] / b[3]]).collect();
    // Each corner the mean of those round it, the nearer the more (inverse distance).
    let n = 41;
    let grid: Vec<Option<f64>> = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f64 / (n - 1) as f64, (i / n) as f64 / (n - 1) as f64);
            let (mut sum, mut weight) = (0.0, 0.0);
            for k in &known {
                let d = (k[0] - x).powi(2) + (k[1] - y).powi(2);
                let w = 1.0 / (d * d.sqrt() + 1e-7);
                sum += w * k[2];
                weight += w;
            }
            Some(sum / weight)
        })
        .collect();
    let (zl, zh) = stats::range(grid.iter().flatten().copied()).unwrap_or((0.0, 1.0));
    let [xn, yn] = floor_names(spec);
    let zn = spec.value.as_deref().unwrap_or("");
    let below = if spec.contours { (zh - zl) * 0.7 } else { 0.0 };
    let r = room(p, area, spec, (Axis::Num(xl, xh), Axis::Num(yl, yh), (zl - below, zh)), [xn, yn, zn], [1.0, 1.0, 0.72]);
    let step = |i: usize, lo: f64, hi: f64| lo + (hi - lo) * i as f64 / (n - 1) as f64;
    mesh(p, spec, &r, &grid, n, |c, r| (step(c, xl, xh), step(r, yl, yh)));
    Ok(())
}

fn function(p: &mut Pen, area: Rect, spec: &PlotSpec) -> Result<(), String> {
    let f = Formula::read(&spec.formula)?;
    let far = spec.span;
    let n = 57;
    // (Off the round numbers, where sin(r)/r has a hole.)
    let step = |i: usize| -far + 2.0 * far * i as f64 / (n - 1) as f64 + far * 1e-9;
    let grid: Vec<Option<f64>> =
        (0..n * n).map(|i| f.at(step(i % n), step(i / n))).map(|v| (v.is_finite() && v.abs() < 1e12).then_some(v)).collect();
    let (zl, zh) = stats::range(grid.iter().flatten().copied()).ok_or("the formula has no value anywhere here")?;
    let below = if spec.contours { (zh - zl) * 0.7 } else { 0.0 };
    let r = room(p, area, spec, (Axis::Num(-far, far), Axis::Num(-far, far), (zl - below, zh)), ["x", "y", "z"], [1.0, 1.0, 0.72]);
    mesh(p, spec, &r, &grid, n, |c, r| (step(c), step(r)));
    Ok(())
}

// Bars.

/// An upright box from `z0` to `z1` about (`x`, `y`), `w` and `d` half as wide and deep.
fn bar(eye: &Eye, (x, y): (f64, f64), (w, d): (f64, f64), (z0, z1): (f64, f64), fill: Rgba) -> Vec<Thing> {
    let (z0, z1) = (z0.min(z1), z0.max(z1));
    let c = [(x - w, y - d), (x + w, y - d), (x + w, y + d), (x - w, y + d)];
    let mut faces: Vec<Vec<P3>> = (0..4)
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            vec![[a.0, a.1, z0], [b.0, b.1, z0], [b.0, b.1, z1], [a.0, a.1, z1]]
        })
        .collect();
    faces.push(c.iter().map(|c| [c.0, c.1, z1]).collect());
    faces
        .into_iter()
        .filter(|q| eye.faces(q))
        .map(|q| {
            let fill = lit(fill, eye.light(&q));
            Thing::Face { q, fill, edge: Some((mix(fill, Rgba::rgb(0, 0, 0), 0.35), 0.4)) }
        })
        .collect()
}

/// An upright round column, `rx` and `ry` half as wide each way; its top `narrow` as wide as its
/// foot (0: a cone).
fn round(eye: &Eye, (x, y): (f64, f64), (rx, ry): (f64, f64), (z0, z1): (f64, f64), narrow: f64, fill: Rgba) -> Vec<Thing> {
    const N: usize = 36;
    let (z0, z1, foot, head) = if z0 <= z1 { (z0, z1, 1.0, narrow) } else { (z1, z0, narrow, 1.0) };
    let ring = |k: f64, z: f64| -> Vec<P3> {
        (0..N).map(|i| i as f64 / N as f64 * std::f64::consts::TAU).map(|a| [x + rx * k * a.cos(), y + ry * k * a.sin(), z]).collect()
    };
    let (low, high) = (ring(foot, z0), ring(head, z1));
    let mut out = Vec::new();
    for i in 0..N {
        let j = (i + 1) % N;
        let q = if head <= 0.0 {
            vec![low[i], low[j], high[i]]
        } else if foot <= 0.0 {
            vec![low[i], high[j], high[i]]
        } else {
            vec![low[i], low[j], high[j], high[i]]
        };
        if eye.faces(&q) {
            let fill = lit(fill, eye.light(&q));
            out.push(Thing::Face { q, fill, edge: Some((fill, 0.5)) });
        }
    }
    if head > 0.0 {
        let fill = lit(fill, eye.light(&high));
        out.push(Thing::Face { q: high, fill, edge: Some((mix(fill, Rgba::rgb(255, 255, 255), 0.35), 0.5)) });
    }
    out
}

/// Draws upright boxes whole, the farthest first: none runs into another.
fn show_bars(p: &mut Pen, eye: &Eye, mut bars: Vec<((f64, f64), Vec<Thing>)>) {
    bars.sort_by(|a, b| {
        let far = |c: (f64, f64)| c.0 * eye.sin + c.1 * eye.cos;
        far(b.0).total_cmp(&far(a.0))
    });
    for (_, faces) in bars {
        show(p, eye, faces);
    }
}

/// The categories of `x` (the largest `most`) by those of the group, each cell measured.
fn bars(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = ranked(&PlotSpec { most: spec.most.min(24), ..spec.clone() }, f, notes)?;
    let stacked = spec.kind == PlotKind::StackedBars3d;
    let grouped = spec.group.is_some();
    // Rows of bars, one behind another.
    let by = grouped && !stacked;
    let cats = stats::categories(&f.x);
    let groups: Vec<(String, Vec<usize>)> = stats::categories(&f.group).into_iter().take(12).collect();
    let stat = if spec.value.is_some() && spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
    let mut cells: Vec<(usize, usize, f64)> = Vec::new();
    // Three-dimensional bars hide each other the least with the highest at the back.
    let mut names: Vec<String> = m.iter().map(|c| c.0.clone()).collect();
    if grouped {
        for (i, (name, _)) in m.iter().enumerate() {
            let own = cats.iter().find(|c| c.0 == *name).map(|c| c.1.as_slice());
            for (g, (_, rows)) in groups.iter().enumerate() {
                let both: Vec<usize> = match own {
                    Some(own) => rows.iter().copied().filter(|r| own.binary_search(r).is_ok()).collect(),
                    // "Other": what isn't in those named.
                    None => {
                        let named = |r: &usize| cats.iter().any(|c| c.1.binary_search(r).is_ok() && m.iter().any(|m| m.0 == c.0));
                        rows.iter().copied().filter(|r| !named(r)).collect()
                    }
                };
                if both.is_empty() {
                    continue;
                }
                let v = if spec.value.is_none() || stat == Stat::Count {
                    Some(both.len() as f64)
                } else {
                    let mut v: Vec<f64> = both.iter().filter_map(|&r| f.value.get(r).and_then(Cell::num)).collect();
                    stat.of(&mut v)
                };
                cells.extend(v.map(|v| (i, g, v)));
            }
        }
    } else {
        cells.extend(m.iter().enumerate().map(|(i, c)| (i, 0, c.1)));
    }
    let gnames: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let area = if grouped { legend(p, area, &gnames) } else { area };
    // Where each stands: from nought, or on the one under it.
    let mut up = vec![0.0f64; m.len()];
    let cells: Vec<(usize, usize, f64, f64)> = cells
        .into_iter()
        .filter(|c| !stacked || c.2 > 0.0)
        .map(|(i, g, v)| match up.get_mut(i) {
            Some(u) if stacked => {
                let from = *u;
                *u += v;
                (i, g, from, *u)
            }
            _ => (i, g, 0.0, v),
        })
        .collect();
    let (lo, hi) = cells.iter().fold((0.0f64, 0.0f64), |a, c| (a.0.min(c.3), a.1.max(c.3)));
    let hi = if hi <= lo { lo + 1.0 } else { hi };
    let deep = if by { (groups.len() as f64 / m.len().max(1) as f64).clamp(0.45, 1.0) } else { (1.2 / m.len() as f64).clamp(0.12, 0.35) };
    let second = Axis::Cats(if by { gnames } else { vec![String::new()] });
    let (xn, gn) = (spec.x.clone().unwrap_or_default(), spec.group.clone().unwrap_or_default());
    let zn = measure_name(spec);
    for n in &mut names {
        *n = p.fit(n, p.pt(8.0), p.pt(76.0), false);
    }
    let r = room(p, area, spec, (Axis::Cats(names), second, (lo, hi)), [&xn, &gn, &zn], [1.0, deep, 0.72]);
    let (w, d) = (0.36 * 2.0 / m.len() as f64, 0.36 * 2.0 * deep / if by { groups.len().max(1) as f64 } else { 1.0 });
    let zero = f64::from(r.z.at(0.0));
    let mut out: Vec<((f64, f64), Vec<Thing>)> = Vec::new();
    let mut tops = Vec::new();
    for (i, g, from, v) in &cells {
        let q = r.at(*i as f64, if by { *g as f64 } else { 0.0 }, *v);
        let color = p.cat(if grouped { *g } else { *i });
        let (c, foot) = ((q[0], q[1]), f64::from(r.z.at(*from)));
        // As round as the room allows.
        let near = w.min(d);
        let things = match spec.kind {
            PlotKind::Cylinders3d => round(&r.eye, c, (near, near), (foot, q[2]), 1.0, color),
            PlotKind::Cones3d => round(&r.eye, c, (near * 1.15, near * 1.15), (foot, q[2]), 0.0, color),
            PlotKind::Lollipops3d => {
                let stem = (near * 0.16).max(0.008);
                let mut t = round(&r.eye, c, (stem, stem), (foot, q[2]), 1.0, mix(color, Rgba::rgb(0x55, 0x5C, 0x66), 0.55));
                let ball = (near * 0.8).min(0.13) * r.eye.s / f64::from(p.pt(1.0)).max(0.01);
                t.push(Thing::Ball { at: q, r: ball as f32, fill: color });
                t
            }
            _ => bar(&r.eye, c, (w, d), (foot, q[2]), color),
        };
        match out.last_mut() {
            // One on another: a single column to sort.
            Some(last) if stacked && last.0 == c => last.1.extend(things),
            _ => out.push((c, things)),
        }
        if stacked && up.get(*i).is_some_and(|u| u != v) {
            continue;
        }
        // Over the farthest corner of its top.
        let (bx, by) = r.eye.back();
        let (over, far) = (r.eye.at([q[0], q[1], q[2].max(zero)]), r.eye.at([q[0] + bx * w, q[1] + by * d, q[2].max(zero)]));
        let high = if spec.kind == PlotKind::Lollipops3d { p.pt(4.0) + (near.min(0.16) * r.eye.s * 0.8) as f32 } else { 0.0 };
        tops.push(((over.0, far.1 - high), *v));
    }
    show_bars(p, &r.eye, out);
    if !by && m.len() <= 16 {
        let ink = p.ink();
        // The larger first; one that would lie on another is left out.
        let mut put: Vec<(Pt, f32)> = Vec::new();
        tops.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (at, v) in tops {
            let words = amount(v);
            let half = p.width(&words, 8.0, true) / 2.0 + p.pt(1.5);
            if put.iter().all(|(o, h)| (o.0 - at.0).abs() > half + h || (o.1 - at.1).abs() > p.pt(8.5)) {
                p.text(at.0, at.1 - p.pt(8.0), &words, 8.0, ink, Align::Center, true);
                put.push((at, half));
            }
        }
    }
    Ok(())
}

fn histogram(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let pairs: Vec<(f64, f64)> = f.x.iter().zip(&f.y).filter_map(|(a, b)| Some((a.num()?, b.num()?))).collect();
    notes.skipped += f.rows - pairs.len();
    let (xl, xh) = stats::range(pairs.iter().map(|p| p.0)).ok_or_else(|| none_left("both numbers"))?;
    let (yl, yh) = stats::range(pairs.iter().map(|p| p.1)).unwrap_or((0.0, 1.0));
    let n = if spec.bins >= 2 { spec.bins.min(30) } else { 10 };
    let mut count = vec![0usize; n * n];
    let bin = |v: f64, lo: f64, hi: f64| (((v - lo) / (hi - lo) * n as f64) as usize).min(n - 1);
    for (x, y) in &pairs {
        count[bin(*y, yl, yh) * n + bin(*x, xl, xh)] += 1;
    }
    let most = count.iter().copied().max().unwrap_or(1).max(1) as f64;
    let (xn, yn) = (spec.x.clone().unwrap_or_default(), spec.y.clone().unwrap_or_default());
    let r = room(p, area, spec, (Axis::Num(xl, xh), Axis::Num(yl, yh), (0.0, most)), [&xn, &yn, "count"], [1.0, 1.0, 0.72]);
    let colours = ramp(p, spec);
    let (dx, dy) = ((xh - xl) / n as f64, (yh - yl) / n as f64);
    let wide = |s: &Scale, d: f64| (f64::from(s.at(s.lo + d)) - f64::from(s.at(s.lo))) * 0.46;
    let (w, d) = (wide(&r.x, dx), wide(&r.y, dy));
    let out = (0..n * n)
        .filter(|i| count[*i] > 0)
        .map(|i| {
            let c = count[i] as f64;
            let q = r.at(xl + dx * ((i % n) as f64 + 0.5), yl + dy * ((i / n) as f64 + 0.5), c);
            let color = along(&colours, 0.08 + 0.87 * c / most);
            ((q[0], q[1]), bar(&r.eye, (q[0], q[1]), (w, d), (r.floor(), q[2]), color))
        })
        .collect();
    show_bars(p, &r.eye, out);
    Ok(())
}

// Points and lines.

/// The plane that fits the places best (least squares): z = a + b x + c y.
fn plane(q: &[(usize, P3)]) -> Option<P3> {
    let n = q.len() as f64;
    let mean = |k: usize| q.iter().map(|q| q.1[k]).sum::<f64>() / n;
    let (mx, my, mz) = (mean(0), mean(1), mean(2));
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (_, [x, y, z]) in q {
        let (x, y, z) = (x - mx, y - my, z - mz);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xz += x * z;
        yz += y * z;
    }
    let det = xx * yy - xy * xy;
    if q.len() < 3 || det <= 1e-9 * xx * yy {
        return None;
    }
    let (b, c) = ((xz * yy - yz * xy) / det, (yz * xx - xz * xy) / det);
    Some([mz - b * mx - c * my, b, c])
}

fn scatter(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mut got = places(spec, f, notes)?;
    let fit = if spec.mesh { plane(&got) } else { None };
    // More would only hide each other: a sample spread through them.
    const MOST: usize = 6000;
    if got.len() > MOST {
        let step = got.len() as f64 / MOST as f64;
        got = (0..MOST).map(|i| got[(i as f64 * step) as usize]).collect();
        p.note(&format!("{MOST} of the points drawn"));
    }
    let groups: Vec<String> = stats::categories(&f.group).into_iter().map(|g| g.0).take(12).collect();
    let area = if groups.len() > 1 { legend(p, area, &groups) } else { area };
    let ((xl, xh), (yl, yh), (zl, zh)) = (extent(&got, 0), extent(&got, 1), extent(&got, 2));
    let [xn, yn] = floor_names(spec);
    let zn = spec.value.as_deref().unwrap_or("");
    let r = room(p, area, spec, (Axis::Num(xl, xh), Axis::Num(yl, yh), (zl, zh)), [xn, yn, zn], [1.0, 1.0, 0.8]);
    let colours = ramp(p, spec);
    let sizes = stats::range(f.size.iter().filter_map(Cell::num));
    let dim = p.dim();
    let small = if got.len() > 1500 { 1.7 } else { 2.8 };
    let mut things = Vec::new();
    for (i, q) in &got {
        let color = match f.group.get(*i).and_then(Cell::text) {
            Some(g) => groups.iter().position(|x| *x == g).map_or(dim, |k| p.cat(k)),
            None => along(&colours, 0.05 + 0.9 * (q[2] - zl) / (zh - zl)),
        };
        let size = match (sizes, f.size.get(*i).and_then(Cell::num)) {
            (Some((lo, hi)), Some(v)) => 1.6 + 6.0 * ((v - lo) / (hi - lo)).clamp(0.0, 1.0).sqrt() as f32,
            _ => small,
        };
        let at = r.at(q[0], q[1], q[2]);
        if spec.contours && got.len() <= 400 {
            let foot = [at[0], at[1], r.floor()];
            p.line(r.eye.at(foot), r.eye.at(at), alpha(dim, 70), 0.5);
            p.circle(r.eye.at(foot), p.pt(1.0), alpha(dim, 110), None);
        }
        things.push(Thing::Ball { at, r: size, fill: color });
    }
    if let Some([a, b, c]) = fit {
        const N: usize = 14;
        let step = |i: usize, lo: f64, hi: f64| lo + (hi - lo) * i as f64 / N as f64;
        let fill = Rgba::new(0x9B, 0xD8, 0x5A, 70);
        for i in 0..N * N {
            let (k, j) = (i % N, i / N);
            let q: Vec<P3> = [(k, j), (k + 1, j), (k + 1, j + 1), (k, j + 1)]
                .iter()
                .map(|(k, j)| (step(*k, xl, xh), step(*j, yl, yh)))
                .map(|(x, y)| [x, y, a + b * x + c * y])
                .collect();
            // Only where it is in the box.
            if q.iter().all(|q| (r.z.lo..=r.z.hi).contains(&q[2])) {
                let q = q.iter().map(|q| r.at(q[0], q[1], q[2])).collect();
                things.push(Thing::Face { q, fill, edge: Some((Rgba::new(0x5E, 0x9A, 0x22, 90), 0.3)) });
            }
        }
    }
    show(p, &r.eye, things);
    Ok(())
}

fn path(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let got = places(spec, f, notes)?;
    if got.len() < 2 {
        return Err("a path needs two places or more".into());
    }
    let ((xl, xh), (yl, yh), (zl, zh)) = (extent(&got, 0), extent(&got, 1), extent(&got, 2));
    let [xn, yn] = floor_names(spec);
    let zn = spec.value.as_deref().unwrap_or("");
    let r = room(p, area, spec, (Axis::Num(xl, xh), Axis::Num(yl, yh), (zl, zh)), [xn, yn, zn], [1.0, 1.0, 0.8]);
    let colours = ramp(p, spec);
    let at: Vec<P3> = got.iter().map(|(_, q)| r.at(q[0], q[1], q[2])).collect();
    let shadow = alpha(p.dim(), 90);
    let floor: Vec<Pt> = at.iter().map(|q| r.eye.at([q[0], q[1], r.floor()])).collect();
    if spec.contours {
        p.polyline(&floor, shadow, 0.8);
    }
    let last = (at.len() - 1) as f64;
    let mut things: Vec<Thing> = at
        .windows(2)
        .enumerate()
        .map(|(i, w)| Thing::Line { a: w[0], b: w[1], color: along(&colours, 0.05 + 0.9 * i as f64 / last), width: 1.8 })
        .collect();
    if at.len() <= 80 {
        things.extend(at.iter().enumerate().map(|(i, q)| Thing::Ball {
            at: *q,
            r: 2.4,
            fill: along(&colours, 0.05 + 0.9 * i as f64 / last),
        }));
    }
    show(p, &r.eye, things);
    // Where it starts and ends.
    let ink = p.ink();
    for (q, t) in [(at[0], "Start"), (at[at.len() - 1], "End")] {
        let c = r.eye.at(q);
        p.text(c.0, c.1 - p.pt(9.0), t, 8.0, ink, Align::Center, true);
    }
    Ok(())
}

/// A ribbon per group along x, one behind another.
fn ribbons(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let text_x = f.x.iter().any(|c| matches!(c, Cell::Text(_))) && !f.x.iter().any(|c| matches!(c, Cell::Num(_)));
    let order: Vec<String> = if text_x { stats::categories(&f.x).into_iter().map(|c| c.0).collect() } else { Vec::new() };
    let place: std::collections::HashMap<&str, usize> = order.iter().enumerate().map(|(i, t)| (t.as_str(), i)).collect();
    let mut groups = stats::categories(&f.group);
    if groups.is_empty() {
        return Err(none_left("a group"));
    }
    if groups.len() > 12 {
        notes.gathered += groups.len() - 12;
        groups.truncate(12);
    }
    let stat = if spec.stat == Stat::Count { Stat::Mean } else { spec.stat };
    const GRAIN: f64 = 1e6;
    let mut read = 0;
    let mut series: Vec<Vec<(f64, f64)>> = Vec::new();
    for (_, rows) in &groups {
        let mut at: std::collections::BTreeMap<i64, Vec<f64>> = std::collections::BTreeMap::new();
        for &i in rows {
            let x =
                if text_x { f.x[i].text().and_then(|t| place.get(t.as_str()).map(|k| *k as f64)) } else { f.x.get(i).and_then(Cell::num) };
            if let (Some(x), Some(y)) = (x, f.y.get(i).and_then(Cell::num)) {
                at.entry((x * GRAIN).round() as i64).or_default().push(y);
                read += 1;
            }
        }
        series.push(at.into_iter().filter_map(|(k, mut v)| stat.of(&mut v).map(|s| (k as f64 / GRAIN, s))).collect());
    }
    notes.skipped += f.rows.saturating_sub(read);
    let points = || series.iter().flatten().copied();
    let (xl, xh) = stats::range(points().map(|q| q.0)).ok_or_else(|| none_left("an x and a y"))?;
    let (yl, yh) = stats::range(points().map(|q| q.1)).unwrap_or((0.0, 1.0));
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let across = if text_x {
        Axis::Cats(order)
    } else if f.x_dates {
        Axis::Dates(xl, xh)
    } else {
        Axis::Num(xl, xh)
    };
    let n = series.len() as f64;
    let deep = (n / 8.0).clamp(0.45, 1.0);
    let (xn, gn, zn) = (spec.x.clone().unwrap_or_default(), spec.group.clone().unwrap_or_default(), spec.y.clone().unwrap_or_default());
    let r = room(p, area, spec, (across, Axis::Cats(names), (yl.min(0.0), yh)), [&xn, &gn, &zn], [1.0, deep, 0.72]);
    let solid = spec.kind == PlotKind::Area3d;
    let w = if solid { 0.26 } else { 0.3 } * 2.0 * deep / n;
    let zero = f64::from(r.z.at(0.0));
    let mut order: Vec<usize> = (0..series.len()).collect();
    if r.eye.cos >= 0.0 {
        order.reverse();
    }
    // From the back to the front: a curtain down to nought, and the ribbon on it.
    for g in order {
        let fill = p.cat(g);
        let mut things = Vec::new();
        // The end that shows.
        let end = if r.eye.sin >= 0.0 { series[g].first() } else { series[g].last() };
        if let (true, Some(e)) = (solid, end) {
            let q = r.at(e.0, g as f64, e.1);
            let face = lit(fill, 0.3);
            let q = vec![[q[0], q[1] - w, zero], [q[0], q[1] + w, zero], [q[0], q[1] + w, q[2]], [q[0], q[1] - w, q[2]]];
            things.push(Thing::Face { q, fill: face, edge: Some((face, 0.5)) });
        }
        for s in series[g].windows(2) {
            let (a, b) = (r.at(s[0].0, g as f64, s[0].1), r.at(s[1].0, g as f64, s[1].1));
            let front = if r.eye.cos >= 0.0 { -w } else { w };
            let curtain =
                vec![[a[0], a[1] + front, zero], [b[0], b[1] + front, zero], [b[0], b[1] + front, b[2]], [a[0], a[1] + front, a[2]]];
            if solid {
                let face = lit(fill, 0.55);
                things.push(Thing::Face { q: curtain, fill: face, edge: Some((face, 0.5)) });
            } else {
                things.push(Thing::Face { q: curtain, fill: alpha(fill, 110), edge: None });
            }
            let top = vec![[a[0], a[1] - w, a[2]], [b[0], b[1] - w, b[2]], [b[0], b[1] + w, b[2]], [a[0], a[1] + w, a[2]]];
            let fill = lit(fill, r.eye.light(&top));
            things.push(Thing::Face { q: top, fill, edge: Some((mix(fill, Rgba::rgb(0, 0, 0), 0.25), 0.4)) });
        }
        show(p, &r.eye, things);
    }
    Ok(())
}

// Solids without axes.

/// The slices of a pie `r` large about (`x`, `y`) with a hole `hole` large, from `z0` to `z1`: the walls that show from the
/// farthest, then the tops, which nothing of the pie hides.
fn slices(
    p: &mut Pen,
    eye: &Eye,
    m: &[(String, f64)],
    (x, y): (f64, f64),
    (r, hole): (f64, f64),
    (z0, z1): (f64, f64),
    apart: f64,
) -> Vec<Pt> {
    let total: f64 = m.iter().map(|c| c.1).sum();
    let mut walls = Vec::new();
    let mut tops = Vec::new();
    let mut middles = Vec::new();
    // Anticlockwise from the back, as the box is seen from above.
    let mut from = std::f64::consts::FRAC_PI_2;
    for (i, (_, v)) in m.iter().enumerate() {
        let wide = v / total * std::f64::consts::TAU;
        let mid = from + wide / 2.0;
        let gap = if m.len() > 1 { apart } else { 0.0 };
        let c = (x + gap * mid.cos(), y + gap * mid.sin());
        let steps = ((wide / 0.07).ceil() as usize).max(2);
        let rim: Vec<(f64, f64)> =
            (0..=steps).map(|k| from + wide * k as f64 / steps as f64).map(|a| (c.0 + r * a.cos(), c.1 + r * a.sin())).collect();
        let fill = p.cat(i);
        let wall = |a: (f64, f64), b: (f64, f64)| vec![[a.0, a.1, z0], [b.0, b.1, z0], [b.0, b.1, z1], [a.0, a.1, z1]];
        let mut sides: Vec<Vec<P3>> = rim.windows(2).map(|w| wall(w[0], w[1])).collect();
        // Round the hole, or the point.
        let inner: Vec<(f64, f64)> = if hole > 0.0 {
            (0..=steps).map(|k| from + wide * k as f64 / steps as f64).map(|a| (c.0 + hole * a.cos(), c.1 + hole * a.sin())).collect()
        } else {
            vec![c]
        };
        sides.extend(inner.windows(2).map(|w| wall(w[1], w[0])));
        if let (true, Some(first), Some(last)) = (gap > 0.0, inner.first(), inner.last()) {
            sides.push(wall(*first, rim[0]));
            sides.push(wall(rim[steps], *last));
        }
        for q in sides.into_iter().filter(|q| eye.faces(q)) {
            let fill = lit(mix(fill, Rgba::rgb(0, 0, 0), 0.12), eye.light(&q));
            walls.push(Thing::Face { q, fill, edge: Some((fill, 0.8)) });
        }
        let mut top: Vec<P3> = rim.iter().map(|q| [q.0, q.1, z1]).collect();
        top.extend(inner.iter().rev().map(|q| [q.0, q.1, z1]));
        tops.push((top, lit(fill, 0.95)));
        let half = if hole > 0.0 { (r + hole) / 2.0 } else { r * 0.66 };
        middles.push(eye.at([c.0 + half * mid.cos(), c.1 + half * mid.sin(), z1]));
        from += wide;
    }
    show(p, eye, walls);
    for (q, fill) in tops {
        let pts: Vec<Pt> = q.iter().map(|c| eye.at(*c)).collect();
        p.polygon(&pts, fill, Some((mix(fill, Rgba::rgb(255, 255, 255), 0.45), 0.6)));
    }
    middles
}

/// The shares of a whole: positive ones alone.
fn shares(spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<Vec<(String, f64)>, String> {
    let mut m = ranked(&PlotSpec { most: spec.most.min(12), ..spec.clone() }, f, notes)?;
    m.retain(|c| c.1 > 0.0);
    if m.is_empty() { Err("a pie needs positive values".into()) } else { Ok(m) }
}

/// An amount to be read at a glance: whole from a hundred up, its thousands apart.
fn amount(v: f64) -> String {
    if v.abs() < 100.0 {
        return stats::short(v);
    }
    let digits = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

/// Black or white, whichever reads on `c`.
fn on(c: Rgba) -> Rgba {
    let l = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if l > 150.0 { Rgba::rgb(0x18, 0x18, 0x18) } else { Rgba::rgb(255, 255, 255) }
}

fn percents(p: &mut Pen, m: &[(String, f64)], at: &[Pt]) {
    let total: f64 = m.iter().map(|c| c.1).sum();
    for (i, ((_, v), c)) in m.iter().zip(at).enumerate() {
        let share = v / total * 100.0;
        if share >= 3.0 {
            let ink = on(p.cat(i));
            p.text(c.0, c.1, &format!("{share:.0}%"), 9.0, ink, Align::Center, true);
        }
    }
}

fn pie(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = shares(spec, f, notes)?;
    let names: Vec<String> = m.iter().map(|c| format!("{} ({})", c.0, amount(c.1))).collect();
    let area = legend(p, area, &names);
    let ring = spec.kind == PlotKind::Donut3d;
    let eye = Eye::new(p, area, spec, [0.78, 0.78, 0.2], 6.0);
    let at = slices(
        p,
        &eye,
        &m,
        (0.0, 0.0),
        (1.0, if ring { 0.52 } else { 0.0 }),
        if ring { (-0.2, 0.2) } else { (-0.17, 0.17) },
        if spec.mesh { 0.09 } else { 0.0 },
    );
    percents(p, &m, &at);
    Ok(())
}

/// A pie and bars of the same categories, standing on one disc.
fn infographic(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = shares(&PlotSpec { most: spec.most.min(8), ..spec.clone() }, f, notes)?;
    let names: Vec<String> = m.iter().map(|c| c.0.clone()).collect();
    let area = legend(p, area, &names);
    let eye = Eye::new(p, area, spec, [0.85, 0.85, 0.9], 8.0);
    // The disc.
    let (z0, z1) = (-0.72, -0.56);
    const N: usize = 72;
    let ring: Vec<(f64, f64)> =
        (0..N).map(|i| i as f64 / N as f64 * std::f64::consts::TAU).map(|a| (1.2 * a.cos(), 1.2 * a.sin())).collect();
    let metal = Rgba::rgb(0xC4, 0xC9, 0xD0);
    let mut side = Vec::new();
    for i in 0..N {
        let (a, b) = (ring[i], ring[(i + 1) % N]);
        let q = vec![[a.0, a.1, z0], [b.0, b.1, z0], [b.0, b.1, z1], [a.0, a.1, z1]];
        if eye.faces(&q) {
            let fill = lit(metal, eye.light(&q));
            side.push(Thing::Face { q, fill, edge: Some((fill, 0.4)) });
        }
    }
    show(p, &eye, side);
    let top: Vec<Pt> = ring.iter().map(|q| eye.at([q.0, q.1, z1])).collect();
    p.polygon(&top, lit(metal, 1.0), Some((Rgba::rgb(0xFF, 0xFF, 0xFF), 0.8)));
    // The bars across the back, the pie before them, whichever way the disc is turned.
    let (back, front) = ((eye.sin, eye.cos), (-eye.sin, -eye.cos));
    let along_row = (eye.cos, -eye.sin);
    let most = m.iter().map(|c| c.1).fold(0.0, f64::max).max(1e-12);
    let gap = 1.75 / m.len() as f64;
    let half = (gap * 0.3).min(0.12);
    let mut tops = Vec::new();
    for (i, (_, v)) in m.iter().enumerate() {
        let s = (i as f64 - (m.len() - 1) as f64 / 2.0) * gap.min(0.42);
        let c = (back.0 * 0.5 + along_row.0 * s, back.1 * 0.5 + along_row.1 * s);
        let up = z1 + (1.45 * v / most).max(0.01);
        // Turned a little, so a side of each shows.
        let turned = |a: f64, b: f64| {
            let (x, y) = (a * 0.9 + b * 0.42, b * 0.9 - a * 0.42);
            (c.0 + (along_row.0 * x + back.0 * y) * half, c.1 + (along_row.1 * x + back.1 * y) * half)
        };
        let q = [turned(-1.0, -1.0), turned(1.0, -1.0), turned(1.0, 1.0), turned(-1.0, 1.0)];
        let mut faces: Vec<Vec<P3>> = (0..4)
            .map(|k| (q[k], q[(k + 1) % 4]))
            .map(|(a, b)| vec![[a.0, a.1, z1], [b.0, b.1, z1], [b.0, b.1, up], [a.0, a.1, up]])
            .collect();
        faces.push(q.iter().map(|q| [q.0, q.1, up]).collect());
        let things = faces
            .into_iter()
            .filter(|q| eye.faces(q))
            .map(|q| {
                let fill = lit(p.cat(i), eye.light(&q));
                Thing::Face { q, fill, edge: Some((fill, 0.4)) }
            })
            .collect();
        show(p, &eye, things);
        tops.push((eye.at([c.0, c.1, up]), *v));
    }
    let ink = p.ink();
    for (at, v) in tops {
        p.text(at.0, at.1 - p.pt(9.0), &amount(v), 8.5, ink, Align::Center, true);
    }
    let at = slices(p, &eye, &m, (front.0 * 0.46, front.1 * 0.46), (0.6, 0.0), (z1, z1 + 0.17), 0.05);
    percents(p, &m, &at);
    Ok(())
}

/// A pyramid cut into layers, the largest at the foot, each as high as its share.
fn pyramid(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = shares(&PlotSpec { most: spec.most.min(9), ..spec.clone() }, f, notes)?;
    let total: f64 = m.iter().map(|c| c.1).sum();
    // The words stand at its right.
    let left = Rect::from_ltrb(area.left(), area.top(), area.left() + area.width() * 0.62, area.bottom()).unwrap_or(area);
    let eye = Eye::new(p, left, spec, [0.8, 0.8, 0.95], 6.0);
    let gap = 0.035;
    let high = 1.9 - gap * (m.len() - 1) as f64;
    let mut z = -0.95;
    let mut marks: Vec<(Pt, usize)> = Vec::new();
    for (i, (_, v)) in m.iter().enumerate() {
        let up = z + high * v / total;
        let wide = |z: f64| 0.8 * (0.95 - z) / 1.9;
        let ring = |z: f64| {
            let w = wide(z).max(0.0);
            [[-w, -w, z], [w, -w, z], [w, w, z], [-w, w, z]]
        };
        let (a, b) = (ring(z), ring(up));
        let fill = p.cat(i);
        let mut things = Vec::new();
        for k in 0..4 {
            let q = vec![a[k], a[(k + 1) % 4], b[(k + 1) % 4], b[k]];
            if eye.faces(&q) {
                let fill = lit(fill, eye.light(&q));
                things.push(Thing::Face { q, fill, edge: Some((fill, 0.4)) });
            }
        }
        show(p, &eye, things);
        let top = b.map(|c| eye.at(c));
        p.polygon(&top, lit(fill, 1.0), None);
        // The right edge of the layer's middle.
        let mid = ring((z + up) / 2.0).map(|c| eye.at(c));
        marks.push((mid.into_iter().fold(mid[0], |a, b| if b.0 > a.0 { b } else { a }), i));
        z = up + gap;
    }
    // From the top down, none over another.
    let ink = p.ink();
    let dim = p.dim();
    let x = left.right() + p.pt(4.0);
    let each = p.pt(24.0).min(area.height() / m.len() as f32);
    marks.reverse();
    let mut least = area.top() + each / 2.0;
    let count = marks.len();
    for (k, (at, i)) in marks.into_iter().enumerate() {
        let most = area.bottom() - each * ((count - 1 - k) as f32 + 0.5);
        let y = at.1.max(least).min(most);
        least = y + each;
        p.polyline(&[at, (x - p.pt(10.0), y), (x - p.pt(3.0), y)], dim, 0.6);
        let name = p.fit(&m[i].0, p.pt(9.5), area.right() - x, true);
        p.text(x, y - p.pt(5.0), &name, 9.5, ink, Align::Left, true);
        let share = format!("{} ({:.0}%)", amount(m[i].1), m[i].1 / total * 100.0);
        p.text(x, y + p.pt(6.0), &share, 8.0, dim, Align::Left, false);
    }
    Ok(())
}

/// Nodes on a ball, joined by the flows between them.
fn network(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let g = graph(spec, f, notes)?;
    let n = g.nodes.len();
    let eye = Eye::new(p, area, spec, [0.75, 0.75, 1.0], 16.0);
    // Spread evenly over the ball, turn by the golden angle.
    let at: Vec<P3> = (0..n)
        .map(|i| {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
            let a = i as f64 * 2.399_963_229_728_653;
            let r = (1.0 - z * z).sqrt();
            [r * a.cos(), r * a.sin(), z * 0.95]
        })
        .collect();
    let mut size = vec![0.0f64; n];
    for (a, b, w) in &g.links {
        size[*a] += w;
        size[*b] += w;
    }
    let (most, widest) = (size.iter().copied().fold(1e-12, f64::max), g.links.iter().map(|l| l.2).fold(1e-12, f64::max));
    let mut things = Vec::new();
    for (a, b, w) in g.links.iter().filter(|l| l.0 != l.1) {
        // In pieces, so each is as near as it is.
        let color = mix(p.ground(), p.cat(*a), 0.55);
        const N: usize = 6;
        let step = |k: usize| {
            let t = k as f64 / N as f64;
            [0, 1, 2].map(|c| at[*a][c] + (at[*b][c] - at[*a][c]) * t)
        };
        for k in 0..N {
            things.push(Thing::Line { a: step(k), b: step(k + 1), color, width: 0.5 + 2.6 * (w / widest) as f32 });
        }
    }
    let r = |i: usize| 3.0 + 6.0 * (size[i] / most).sqrt() as f32;
    things.extend((0..n).map(|i| Thing::Ball { at: at[i], r: r(i), fill: p.cat(i) }));
    show(p, &eye, things);
    // The nearest are named first; one that would cover another isn't.
    let ink = p.ink();
    let ground = alpha(p.ground(), 190);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| eye.see(at[*a]).1.total_cmp(&eye.see(at[*b]).1));
    let mut taken: Vec<[f32; 4]> = Vec::new();
    for i in order {
        let c = eye.at(at[i]);
        let t = p.fit(&g.nodes[i], p.pt(8.5), p.pt(100.0), false);
        let (w, y) = (p.width(&t, 8.5, false), c.1 - p.pt(r(i) + 6.0));
        let b = [c.0 - w / 2.0 - p.pt(1.5), y - p.pt(5.5), c.0 + w / 2.0 + p.pt(1.5), y + p.pt(5.5)];
        if taken.iter().any(|t| b[0] < t[2] && t[0] < b[2] && b[1] < t[3] && t[1] < b[3]) {
            continue;
        }
        taken.push(b);
        p.rect_xywh(b[0], b[1], b[2] - b[0], b[3] - b[1], ground);
        p.text(c.0, y, &t, 8.5, ink, Align::Center, false);
    }
    Ok(())
}
