//! Neatlines with shape or ornament (`layout.look`'s border): rounded, cut and scooped corners,
//! dashes, stripes, ticks, and corners with stars, leaves, scrolls or cut stones. Drawn over the
//! element's own corners, which a rounded or cut line leaves outside it.

use rustgis_map::Rgba;
use rustgis_map::layout::BorderKind;
use tiny_skia::{FillRule, LineCap, LineJoin, Path, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform};

use crate::{Canvas, paint};

/// How a line turns its corners, by a length in pixels.
#[derive(Clone, Copy)]
enum Corner {
    Square,
    Round(f32),
    Cut(f32),
    /// A quarter circle taken out.
    Scoop(f32),
}

/// The outer edge of a border and its width.
struct Edge {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    wide: f32,
}

/// How far a quarter circle's handles are, of its radius.
const K: f32 = 0.552_284_8;

impl Edge {
    /// The line `d` pixels in from the outer edge, its corners keeping their distance too.
    fn line(&self, c: Corner, d: f32, pb: &mut PathBuilder) {
        let (l, t, r, b) = (self.x + d, self.y + d, self.x + self.w - d, self.y + self.h - d);
        if r - l < 1.0 || b - t < 1.0 {
            return;
        }
        let most = (r - l).min(b - t) / 2.0;
        match c {
            Corner::Square => {
                if let Some(q) = Rect::from_ltrb(l, t, r, b) {
                    pb.push_rect(q);
                }
            }
            Corner::Round(v) | Corner::Cut(v) | Corner::Scoop(v) => {
                let v = match c {
                    Corner::Round(_) => v - d,
                    Corner::Cut(_) => v - d * 0.586,
                    _ => v + d * 0.35,
                }
                .clamp(0.0, most);
                // Each corner from one side to the next: where it starts, the corner, where it ends.
                let turns = [
                    ((l, t + v), (l, t), (l + v, t)),
                    ((r - v, t), (r, t), (r, t + v)),
                    ((r, b - v), (r, b), (r - v, b)),
                    ((l + v, b), (l, b), (l, b - v)),
                ];
                for (i, (from, at, to)) in turns.into_iter().enumerate() {
                    if i == 0 {
                        pb.move_to(from.0, from.1)
                    } else {
                        pb.line_to(from.0, from.1)
                    }
                    let toward = |p: (f32, f32), q: (f32, f32)| (p.0 + (q.0 - p.0) * K, p.1 + (q.1 - p.1) * K);
                    match c {
                        Corner::Round(_) => {
                            let (a, z) = (toward(from, at), toward(to, at));
                            pb.cubic_to(a.0, a.1, z.0, z.1, to.0, to.1);
                        }
                        Corner::Scoop(_) => {
                            let inner = (from.0 + to.0 - at.0, from.1 + to.1 - at.1);
                            let (a, z) = (toward(from, inner), toward(to, inner));
                            pb.cubic_to(a.0, a.1, z.0, z.1, to.0, to.1);
                        }
                        _ => pb.line_to(to.0, to.1),
                    }
                }
                pb.close();
            }
        }
    }

    /// Fills between two such lines, given as shares of the width from the outer edge in.
    fn ring(&self, pm: &mut Canvas, (outer, inner): (Corner, Corner), (a, z): (f32, f32), color: Rgba) {
        if color.a() == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        self.line(outer, a * self.wide, &mut pb);
        self.line(inner, z * self.wide, &mut pb);
        if let Some(p) = pb.finish() {
            pm.fill_path(&p, &paint(color, 1.0), FillRule::EvenOdd, Transform::identity(), None);
        }
    }

    /// Strokes the line at a share `d` of the width.
    fn stroke(&self, pm: &mut Canvas, c: Corner, d: f32, color: Rgba, width: f32, dash: Option<(f32, f32)>, cap: LineCap) {
        if let (Corner::Square, Some((on, off))) = (c, dash) {
            // Each side by itself, a whole dash at each end, so every corner is closed.
            let d = d * self.wide;
            let (l, t, r, b) = (self.x + d, self.y + d, self.x + self.w - d, self.y + self.h - d);
            for (from, to) in [((l, t), (r, t)), ((r, t), (r, b)), ((r, b), (l, b)), ((l, b), (l, t))] {
                let long = (to.0 - from.0).hypot(to.1 - from.1);
                let n = ((long + off) / (on + off)).round().max(2.0);
                let gap = ((long - n * on) / (n - 1.0)).max(0.01);
                let mut pb = PathBuilder::new();
                pb.move_to(from.0, from.1);
                pb.line_to(to.0, to.1);
                let s = Stroke { width, line_cap: cap, dash: StrokeDash::new(vec![on, gap], 0.0), ..Stroke::default() };
                if let Some(p) = pb.finish() {
                    pm.stroke_path(&p, &paint(color, 1.0), &s, Transform::identity(), None);
                }
            }
            if cap == LineCap::Butt {
                // The corners themselves, square.
                for (x, y) in [(l, t), (r, t), (r, b), (l, b)] {
                    fill(pm, Rect::from_xywh(x - width / 2.0, y - width / 2.0, width, width).map(PathBuilder::from_rect), color);
                }
            }
            return;
        }
        let mut pb = PathBuilder::new();
        self.line(c, d * self.wide, &mut pb);
        let Some(p) = pb.finish() else { return };
        // As many whole dashes as go round.
        let dash = dash.and_then(|(on, off)| {
            let round = 2.0 * (self.w + self.h) - 8.0 * d * self.wide;
            let n = (round / (on + off)).round().max(1.0);
            let k = round / n / (on + off);
            StrokeDash::new(vec![(on * k).max(0.01), off * k], 0.0)
        });
        let s = Stroke { width, line_cap: cap, line_join: LineJoin::Miter, dash, ..Stroke::default() };
        pm.stroke_path(&p, &paint(color, 1.0), &s, Transform::identity(), None);
    }

    /// The map's corners (where the border's inner edge turns) and which way is into the map.
    fn corners(&self) -> [((f32, f32), (f32, f32)); 4] {
        let d = self.wide;
        let (l, t, r, b) = (self.x + d, self.y + d, self.x + self.w - d, self.y + self.h - d);
        [((l, t), (1.0, 1.0)), ((r, t), (-1.0, 1.0)), ((r, b), (-1.0, -1.0)), ((l, b), (1.0, -1.0))]
    }
}

fn poly(pts: &[(f32, f32)]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 { pb.move_to(p.0, p.1) } else { pb.line_to(p.0, p.1) }
    }
    pb.close();
    pb.finish()
}

fn fill(pm: &mut Canvas, path: Option<Path>, color: Rgba) {
    if let Some(p) = path {
        pm.fill_path(&p, &paint(color, 1.0), FillRule::Winding, Transform::identity(), None);
    }
}

fn outline(pm: &mut Canvas, path: Option<Path>, color: Rgba, width: f32) {
    if let Some(p) = path {
        let s = Stroke { width, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Stroke::default() };
        pm.stroke_path(&p, &paint(color, 1.0), &s, Transform::identity(), None);
    }
}

/// `c` toward white (above 0) or black (below).
fn tone(c: Rgba, by: f64) -> Rgba {
    c.lerp(if by < 0.0 { Rgba::rgb(0, 0, 0) } else { Rgba::rgb(255, 255, 255) }.with_alpha(c.a()), by.abs())
}

/// A leaf from `at` toward `angle` (radians), `long` and `wide`: its blade, and its midrib.
fn leaf(at: (f32, f32), angle: f32, long: f32, wide: f32) -> (Option<Path>, Option<Path>) {
    let (s, c) = angle.sin_cos();
    let p = |u: f32, v: f32| (at.0 + c * u * long - s * v * wide, at.1 + s * u * long + c * v * wide);
    let mut pb = PathBuilder::new();
    pb.move_to(at.0, at.1);
    let (tip, a, b) = (p(1.0, 0.0), p(0.28, 0.62), p(0.72, 0.42));
    pb.cubic_to(a.0, a.1, b.0, b.1, tip.0, tip.1);
    let (a, b) = (p(0.72, -0.42), p(0.28, -0.62));
    pb.cubic_to(a.0, a.1, b.0, b.1, at.0, at.1);
    pb.close();
    let mut rib = PathBuilder::new();
    let end = p(0.86, 0.0);
    rib.move_to(at.0, at.1);
    rib.line_to(end.0, end.1);
    (pb.finish(), rib.finish())
}

/// A star of four points, `r` from its middle to each.
fn star(at: (f32, f32), r: f32) -> Option<Path> {
    let pts: Vec<(f32, f32)> = (0..8u8)
        .map(|i| {
            let (s, c) = (f32::from(i) * std::f32::consts::FRAC_PI_4).sin_cos();
            let r = if i % 2 == 0 { r } else { r * 0.36 };
            (at.0 + c * r, at.1 + s * r)
        })
        .collect();
    poly(&pts)
}

/// Marks across the border every so often along each side, from `a` to `z` of its width, `lean`
/// of the width askew; `on` says which are filled.
fn bars(e: &Edge, step: f32, (a, z): (f32, f32), lean: f32, share: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let (a, z, lean) = (a * e.wide, z * e.wide, lean * e.wide);
    let mut quad = |p: [(f32, f32); 4]| {
        pb.move_to(p[0].0, p[0].1);
        for q in &p[1..] {
            pb.line_to(q.0, q.1);
        }
        pb.close();
    };
    for (long, across) in [(e.w, false), (e.h, true)] {
        // Between the corners.
        let room = long - 2.0 * e.wide;
        let n = (room / step).round().max(1.0);
        let step = room / n;
        for i in 0..n as usize {
            let from = e.wide + step * i as f32;
            let to = from + step * share;
            let end = long - e.wide;
            let cut = |v: f32| v.clamp(e.wide, end);
            let near = [(from, a), (to, a), (cut(to + lean), z), (cut(from + lean), z)];
            for far in [false, true] {
                quad(near.map(|(u, v)| {
                    let v = if far { if across { e.w - v } else { e.h - v } } else { v };
                    if across { (e.x + v, e.y + u) } else { (e.x + u, e.y + v) }
                }));
            }
        }
    }
    pb.finish()
}

/// Whether a border is drawn here, over its element.
pub(super) fn drawn_over(kind: BorderKind) -> bool {
    !matches!(kind, BorderKind::Band | BorderKind::Double | BorderKind::Atlas | BorderKind::Checker | BorderKind::Fine)
}

/// Draws border `kind` round the box (`x`, `y`, `w`, `h`), `wide` pixels outside it.
pub(super) fn draw(pm: &mut Canvas, (x, y, w, h): (f32, f32, f32, f32), wide: f32, kind: BorderKind, color: Rgba, paper: Rgba) {
    use Corner::{Cut, Round, Scoop, Square};
    if !(wide > 0.1 && [x, y, w, h].iter().all(|v| v.is_finite()) && w > 2.0 && h > 2.0) {
        return;
    }
    let e = Edge { x: x - wide, y: y - wide, w: w + 2.0 * wide, h: h + 2.0 * wide, wide };
    let both = |c: Corner| (c, c);
    // The page's side of a line, then the line.
    let lines = |pm: &mut Canvas, c: Corner, at: &[(f32, f32)]| {
        e.ring(pm, both(c), (0.0, 1.0), paper);
        for s in at {
            e.ring(pm, both(c), *s, color);
        }
    };
    match kind {
        BorderKind::Triple => lines(pm, Square, &[(0.0, 0.16), (0.36, 0.46), (0.88, 1.0)]),
        BorderKind::Inlay => {
            e.ring(pm, both(Square), (0.0, 1.0), color);
            e.ring(pm, both(Square), (0.62, 0.74), paper);
        }
        BorderKind::Rounded => {
            let c = Round(2.6 * wide);
            e.ring(pm, both(c), (0.0, 1.0), color);
            e.ring(pm, both(c), (0.56, 0.7), paper);
        }
        BorderKind::RoundChecker => {
            let c = Round(2.2 * wide);
            lines(pm, c, &[]);
            e.stroke(pm, c, 0.5, color, 0.8 * wide, Some((1.7 * wide, 1.7 * wide)), LineCap::Butt);
            for s in [(0.0, 0.14), (0.86, 1.0)] {
                e.ring(pm, both(c), s, color);
            }
        }
        BorderKind::Squares => {
            lines(pm, Square, &[(0.32, 0.44), (0.62, 0.7)]);
            for ((cx, cy), (dx, dy)) in e.corners() {
                let (mx, my, r) = (cx - dx * 0.5 * wide, cy - dy * 0.5 * wide, 0.62 * wide);
                let sq = Rect::from_ltrb(mx - r, my - r, mx + r, my + r).map(PathBuilder::from_rect);
                fill(pm, sq.clone(), paper.with_alpha(255));
                outline(pm, sq, color, 0.16 * wide);
            }
        }
        BorderKind::Dashed => {
            lines(pm, Square, &[]);
            e.stroke(pm, Square, 0.5, color, 0.28 * wide, Some((2.2 * wide, 1.0 * wide)), LineCap::Butt);
        }
        BorderKind::Dotted => {
            lines(pm, Square, &[]);
            e.stroke(pm, Square, 0.5, color, 0.42 * wide, Some((0.01, 0.95 * wide)), LineCap::Round);
        }
        BorderKind::RoundDashed => {
            let c = Round(3.0 * wide);
            lines(pm, c, &[]);
            e.stroke(pm, c, 0.5, color, 0.28 * wide, Some((1.7 * wide, 0.9 * wide)), LineCap::Butt);
        }
        BorderKind::Plaque => lines(pm, Scoop(1.1 * wide), &[(0.0, 0.3), (0.58, 0.7)]),
        BorderKind::Octagon => lines(pm, Cut(1.9 * wide), &[(0.0, 0.46)]),
        BorderKind::OctagonInlay => {
            let c = Cut(1.9 * wide);
            e.ring(pm, both(c), (0.0, 1.0), color);
            e.ring(pm, both(c), (0.36, 0.62), paper);
        }
        BorderKind::Mount => {
            e.ring(pm, (Square, Cut(2.9 * wide)), (0.0, 1.0), color);
            e.ring(pm, (Square, Cut(2.9 * wide)), (0.88, 1.0), tone(color, -0.4));
            // Each corner's cut face in the light or out of it.
            for (i, ((cx, cy), (dx, dy))) in e.corners().into_iter().enumerate() {
                let c = 1.3 * wide;
                fill(pm, poly(&[(cx, cy), (cx + dx * c, cy), (cx, cy + dy * c)]), tone(color, [0.22, 0.1, -0.22, -0.08][i]));
            }
            e.ring(pm, both(Square), (0.42, 0.52), paper);
        }
        BorderKind::Deco => {
            lines(pm, Square, &[(0.2, 0.48), (0.74, 0.84)]);
            for ((cx, cy), (dx, dy)) in e.corners() {
                for (at, r, s) in [(0.42, 0.42, 0.14), (-0.28, 0.5, 0.1)] {
                    let (mx, my) = (cx - dx * at * wide, cy - dy * at * wide);
                    let sq = Rect::from_ltrb(mx - r * wide, my - r * wide, mx + r * wide, my + r * wide).map(PathBuilder::from_rect);
                    outline(pm, sq, color, s * wide);
                }
            }
        }
        BorderKind::Stars => {
            lines(pm, Square, &[(0.22, 0.4), (0.62, 0.7)]);
            for ((cx, cy), (dx, dy)) in e.corners() {
                let at = (cx - dx * 0.5 * wide, cy - dy * 0.5 * wide);
                fill(pm, star(at, 1.65 * wide), color);
                fill(pm, star(at, 1.0 * wide), tone(color, 0.45));
                fill(pm, PathBuilder::from_circle(at.0, at.1, 0.2 * wide), paper.with_alpha(255));
            }
        }
        BorderKind::Stripes => {
            e.ring(pm, both(Square), (0.0, 1.0), paper);
            fill(pm, bars(&e, 1.7 * wide, (0.12, 0.88), 0.7, 0.5), color);
            for s in [(0.0, 0.12), (0.88, 1.0)] {
                e.ring(pm, both(Square), s, color);
            }
        }
        BorderKind::Ruler => {
            lines(pm, Square, &[(0.0, 0.1), (0.9, 1.0)]);
            fill(pm, bars(&e, 0.8 * wide, (0.62, 0.95), 0.0, 0.12), color);
            fill(pm, bars(&e, 4.0 * wide, (0.3, 0.95), 0.0, 0.035), color);
            fill(pm, bars(&e, 8.0 * wide, (0.05, 0.3), 0.0, 0.5), color);
            for ((cx, cy), (dx, dy)) in e.corners() {
                fill(pm, poly(&[(cx, cy), (cx - dx * wide, cy), (cx - dx * wide, cy - dy * wide), (cx, cy - dy * wide)]), color);
            }
        }
        BorderKind::Leaves => {
            let c = Round(1.6 * wide);
            e.ring(pm, both(c), (0.0, 1.0), paper);
            e.ring(pm, both(c), (0.0, 0.3), color);
            e.ring(pm, both(c), (0.66, 0.8), color);
            for ((cx, cy), (dx, dy)) in e.corners() {
                let at = (cx - dx * 0.62 * wide, cy - dy * 0.62 * wide);
                // Long ones along the sides and into the map, small ones over them.
                for (turn, long, by) in
                    [(4.0, 3.5, -0.3), (86.0, 3.5, -0.3), (45.0, 3.3, -0.12), (25.0, 3.0, 0.1), (65.0, 3.0, 0.1), (45.0, 1.7, 0.32)]
                {
                    let a = (turn as f32).to_radians();
                    let angle = (a.sin() * dy).atan2(a.cos() * dx);
                    let (blade, rib) = leaf(at, angle, long * wide, 1.05 * wide);
                    fill(pm, blade.clone(), tone(color, by));
                    outline(pm, blade, tone(color, -0.5), 0.07 * wide);
                    outline(pm, rib, tone(color, 0.55), 0.07 * wide);
                }
            }
        }
        BorderKind::Ornate => {
            let c = Round(1.3 * wide);
            e.ring(pm, both(c), (0.0, 1.0), color);
            e.ring(pm, both(c), (0.0, 0.14), tone(color, -0.45));
            e.ring(pm, both(c), (0.34, 0.56), tone(color, 0.5));
            e.ring(pm, both(c), (0.86, 1.0), tone(color, -0.45));
            for ((cx, cy), (dx, dy)) in e.corners() {
                let p = |u: f32, v: f32| (cx + dx * u * wide, cy + dy * v * wide);
                // A scroll along each side, curling back, and a bud between them.
                for flip in [false, true] {
                    let q = |u: f32, v: f32| if flip { p(v, u) } else { p(u, v) };
                    let mut pb = PathBuilder::new();
                    let (a, b, c, d) = (q(0.1, 0.1), q(1.0, 1.5), q(2.6, 1.3), q(3.3, 0.35));
                    pb.move_to(a.0, a.1);
                    pb.cubic_to(b.0, b.1, c.0, c.1, d.0, d.1);
                    let (b, c, d) = (q(2.6, -0.1), q(1.9, 0.55), q(2.35, 0.75));
                    pb.cubic_to(b.0, b.1, c.0, c.1, d.0, d.1);
                    let path = pb.finish();
                    outline(pm, path.clone(), tone(color, -0.45), 0.34 * wide);
                    outline(pm, path, tone(color, 0.18), 0.2 * wide);
                    let (dot, bead) = (q(1.55, 1.42), q(3.75, 0.3));
                    fill(pm, PathBuilder::from_circle(dot.0, dot.1, 0.2 * wide), color);
                    fill(pm, PathBuilder::from_circle(bead.0, bead.1, 0.15 * wide), color);
                }
                let at = p(-0.35, -0.35);
                for (turn, long) in [(22.0f32, 2.0), (68.0, 2.0), (45.0, 2.9)] {
                    let a = turn.to_radians();
                    let (blade, rib) = leaf(at, (a.sin() * dy).atan2(a.cos() * dx), long * wide, 0.72 * wide);
                    fill(pm, blade.clone(), tone(color, 0.28));
                    outline(pm, blade, tone(color, -0.45), 0.09 * wide);
                    outline(pm, rib, tone(color, -0.3), 0.06 * wide);
                }
            }
        }
        BorderKind::Crest => {
            let c = Cut(1.1 * wide);
            e.ring(pm, both(c), (0.0, 1.0), paper);
            e.ring(pm, both(c), (0.0, 0.42), color);
            // The gem at the middle of the top, in a setting of the outer colour.
            let (mx, my) = (e.x + e.w / 2.0, e.y + 0.42 * wide);
            let gem = |r: f32, flat: f32| poly(&[(mx - r * flat, my), (mx, my - r), (mx + r * flat, my), (mx, my + r)]);
            fill(
                pm,
                poly(&[
                    (mx - 2.6 * wide, e.y),
                    (mx - 1.1 * wide, e.y - 0.7 * wide),
                    (mx + 1.1 * wide, e.y - 0.7 * wide),
                    (mx + 2.6 * wide, e.y),
                ]),
                color,
            );
            fill(pm, gem(1.35 * wide, 0.95), color);
            fill(pm, gem(0.98 * wide, 0.9), paper.with_alpha(255));
            fill(pm, poly(&[(mx - 0.88 * wide, my), (mx, my - 0.98 * wide), (mx, my)]), tone(paper.with_alpha(255), 0.45));
            fill(pm, poly(&[(mx + 0.88 * wide, my), (mx, my + 0.98 * wide), (mx, my)]), tone(paper.with_alpha(255), -0.4));
        }
        BorderKind::Facets => {
            e.ring(pm, both(Square), (0.0, 1.0), color);
            e.ring(pm, both(Square), (0.0, 0.16), tone(color, -0.5));
            for (n, ((cx, cy), (dx, dy))) in e.corners().into_iter().enumerate() {
                let p = |u: f32, v: f32| (cx + dx * (u - 0.84) * wide, cy + dy * (v - 0.84) * wide);
                // Cut stones from the corner out, in steps down each side.
                let grid: [&[(f32, f32)]; 9] = [
                    &[(0.0, 0.0), (1.9, 0.0), (0.9, 1.1)],
                    &[(0.0, 0.0), (0.9, 1.1), (0.0, 1.9)],
                    &[(1.9, 0.0), (2.3, 1.5), (0.9, 1.1)],
                    &[(0.9, 1.1), (1.5, 2.3), (0.0, 1.9)],
                    &[(0.9, 1.1), (2.3, 1.5), (2.2, 2.2), (1.5, 2.3)],
                    &[(1.9, 0.0), (3.9, 0.0), (3.5, 1.4), (2.3, 1.5)],
                    &[(0.0, 1.9), (1.5, 2.3), (1.4, 3.5), (0.0, 3.9)],
                    &[(3.9, 0.0), (5.6, 0.0), (5.1, 0.95), (3.7, 1.0)],
                    &[(0.0, 3.9), (1.0, 3.7), (0.95, 5.1), (0.0, 5.6)],
                ];
                for (k, g) in grid.iter().enumerate() {
                    let pts: Vec<(f32, f32)> = g.iter().map(|q| p(q.0, q.1)).collect();
                    // Some of them the second colour's; each its own share of the light.
                    let base = if (k + n) % 3 == 1 { color.lerp(paper.with_alpha(255), 0.6) } else { color };
                    let by = [0.3, -0.2, 0.05, 0.18, -0.35, -0.08, 0.26, 0.12, -0.25][(k * 5 + n * 2) % 9];
                    let path = poly(&pts);
                    fill(pm, path.clone(), tone(base, by));
                    outline(pm, path, tone(color, -0.5), 0.07 * wide);
                }
            }
            e.ring(pm, both(Square), (0.3, 0.38), tone(color, 0.35));
        }
        // Drawn under the element (`look_fx::border`).
        BorderKind::Band | BorderKind::Double | BorderKind::Atlas | BorderKind::Checker | BorderKind::Fine => {}
    }
}

/// A picture of border `kind` in its usual colours, `w` × `h` pixels on clear (a picker's).
pub fn border_image(kind: BorderKind, w: u32, h: u32) -> Option<Pixmap> {
    let mut c = Canvas::new(w, h)?;
    let (color, paper) = kind.usual();
    let wide = h as f32 * 0.1;
    let edge = wide * 1.8;
    let inside = (edge, edge, w as f32 - 2.0 * edge, h as f32 - 2.0 * edge);
    if drawn_over(kind) {
        draw(&mut c, inside, wide, kind, color, paper);
    } else {
        super::look_fx::plain_border(&mut c, inside, wide, kind, (color, paper), false, None);
    }
    Some(c.into_pixmap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_border_is_drawn_round_its_box_and_leaves_its_middle_clear() {
        let mut seen = std::collections::HashSet::new();
        for kind in BorderKind::ALL {
            let pm = border_image(kind, 160, 100).unwrap();
            assert_eq!(pm.pixel(80, 50).unwrap().alpha(), 0, "{kind:?}");
            assert!(pm.pixels().iter().filter(|p| p.alpha() > 200).count() > 150, "{kind:?}");
            assert!(seen.insert(pm.data().to_vec()), "{kind:?} is as another");
        }
    }

    #[test]
    fn cut_and_rounded_borders_cover_the_corners_of_what_they_go_round() {
        for kind in [BorderKind::Rounded, BorderKind::Octagon, BorderKind::OctagonInlay, BorderKind::Plaque, BorderKind::RoundDashed] {
            let mut c = Canvas::new(200, 140).unwrap();
            let map = Rect::from_xywh(20.0, 20.0, 160.0, 100.0).map(PathBuilder::from_rect);
            fill(&mut c, map, Rgba::rgb(255, 0, 255));
            draw(&mut c, (20.0, 20.0, 160.0, 100.0), 10.0, kind, Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255));
            let pm = c.into_pixmap();
            for (x, y) in [(20, 20), (179, 20), (179, 119), (20, 119)] {
                let p = pm.pixel(x, y).unwrap();
                assert!(!(p.red() > 200 && p.green() < 60), "{kind:?}: the map shows at its corner");
            }
        }
    }
}
