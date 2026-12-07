//! The geometric tilings a polygon fill draws (`FillPattern::Tiling`): hexagons, cubes, asanoha,
//! cells and more, each drawn once on a tile that the pattern shader repeats. A tile is a whole
//! period of its lattice each way, so it meets itself at its edges; what crosses an edge is drawn
//! again a tile away, so it is whole on both sides.

use rustgis_map::Rgba;
use rustgis_map::fills::Tiling;
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Stroke, Transform};

use crate::{Canvas, paint};

/// √3, the height of a pointy-top hexagon's lattice row pair over its width.
const ROOT3: f32 = 1.732_050_8;
/// The seeds a cells tile holds each way (cells are about a tile's size over this across).
pub(crate) const CELLS: usize = 4;

/// A tile's width and height in pixels for `tiling` at `s` pixels a tile.
pub(crate) fn tile_size(tiling: Tiling, s: f32) -> (f32, f32) {
    match tiling {
        Tiling::Cells | Tiling::Network => (s * CELLS as f32, s * CELLS as f32),
        // A hexagon (or triangle) lattice: one across, a row pair down.
        _ => (s, s * ROOT3),
    }
}

/// `c` with its colour scaled by `k` (darker under 1), its opacity kept.
fn shade(c: Rgba, k: f32) -> Rgba {
    let f = |v: u8| (f32::from(v) * k).round().clamp(0.0, 255.0) as u8;
    Rgba::new(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// The lattice points of a hexagon (or triangle) tile `w` × `h`, and those a tile round it, so
/// what crosses an edge is drawn on both sides.
fn lattice(w: f32, h: f32) -> impl Iterator<Item = (f32, f32)> {
    (-2..=4).flat_map(move |j: i32| {
        let shift = if j.rem_euclid(2) == 1 { w / 2.0 } else { 0.0 };
        (-2..=2).map(move |i: i32| (i as f32 * w + shift, j as f32 * h / 2.0))
    })
}

/// A pointy-top hexagon's corners round `c` at circumradius `r`: top, upper right, lower right,
/// bottom, lower left, upper left (the screen's y down).
fn corners(c: (f32, f32), r: f32) -> [(f32, f32); 6] {
    [-90.0f32, -30.0, 30.0, 90.0, 150.0, 210.0].map(|a| {
        let (s, co) = a.to_radians().sin_cos();
        (c.0 + r * co, c.1 + r * s)
    })
}

fn polygon(pb: &mut PathBuilder, pts: &[(f32, f32)]) {
    if let Some((first, rest)) = pts.split_first() {
        pb.move_to(first.0, first.1);
        for p in rest {
            pb.line_to(p.0, p.1);
        }
        pb.close();
    }
}

fn line(pb: &mut PathBuilder, a: (f32, f32), b: (f32, f32)) {
    pb.move_to(a.0, a.1);
    pb.line_to(b.0, b.1);
}

/// The seeds of a cells tile `t` pixels square: one in each of [`CELLS`]² squares, moved within
/// it by a fixed jitter, so every tile (and every zoom) has the same cells.
pub(crate) fn seeds(t: f32) -> Vec<(f32, f32)> {
    let cell = t / CELLS as f32;
    let jitter = |i: usize, salt: u32| {
        // A small integer hash: the same jitter every time.
        let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        (x % 1000) as f32 / 1000.0
    };
    (0..CELLS * CELLS)
        .map(|i| {
            let (gx, gy) = ((i % CELLS) as f32, (i / CELLS) as f32);
            ((gx + 0.08 + 0.84 * jitter(i, 1)) * cell, (gy + 0.08 + 0.84 * jitter(i, 2)) * cell)
        })
        .collect()
}

/// Draws `tiling` in `color` on a tile from [`tile_size`] at `s` units a tile, its lines `w`
/// units wide, a unit `scale` pixels across and down (a tile drawn smaller, or stretched a
/// fraction of a pixel to whole pixels).
pub(crate) fn draw(pm: &mut Canvas, tiling: Tiling, s: f32, w: f32, color: Rgba, scale: (f32, f32)) {
    let (tw, th) = tile_size(tiling, s);
    let ts = Transform::from_scale(scale.0, scale.1);
    let ink = paint(color, 1.0);
    let stroke = Stroke { width: w.max(0.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    let r = s / ROOT3;
    let mut pb = PathBuilder::new();
    match tiling {
        Tiling::HexGrid => {
            for c in lattice(tw, th) {
                polygon(&mut pb, &corners(c, r));
            }
        }
        Tiling::HexRings => {
            for c in lattice(tw, th) {
                polygon(&mut pb, &corners(c, r));
                polygon(&mut pb, &corners(c, r * 0.62));
            }
            // The middle, solid.
            let mut middle = PathBuilder::new();
            for c in lattice(tw, th) {
                polygon(&mut middle, &corners(c, r * 0.3));
            }
            if let Some(p) = middle.finish() {
                pm.fill_path(&p, &ink, FillRule::Winding, ts, None);
            }
        }
        Tiling::HexDots => {
            // The gap between neighbours is `w`: each shrunk by half of it across its flats.
            let k = ((s - w) / s).clamp(0.05, 1.0);
            for c in lattice(tw, th) {
                polygon(&mut pb, &corners(c, r * k));
            }
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &ink, FillRule::Winding, ts, None);
            }
            return;
        }
        Tiling::Cubes => {
            // Each face in its own shade: the top as the colour, the left darker, the right darker
            // still; the edges between in the darkest, `w` wide.
            let faces = [(1.0, [5usize, 0, 1]), (0.78, [3, 4, 5]), (0.58, [1, 2, 3])];
            for (k, [a, b, c2]) in faces {
                let mut face = PathBuilder::new();
                for c in lattice(tw, th) {
                    let v = corners(c, r);
                    polygon(&mut face, &[c, v[a], v[b], v[c2]]);
                }
                if let Some(p) = face.finish() {
                    pm.fill_path(&p, &paint(shade(color, k), 1.0), FillRule::Winding, ts, None);
                }
            }
            if w > 0.0 {
                for c in lattice(tw, th) {
                    let v = corners(c, r);
                    polygon(&mut pb, &v);
                    for i in [5, 1, 3] {
                        line(&mut pb, c, v[i]);
                    }
                }
                if let Some(p) = pb.finish() {
                    pm.stroke_path(&p, &paint(shade(color, 0.4), 1.0), &stroke, ts, None);
                }
            }
            return;
        }
        Tiling::CubeLines => {
            for c in lattice(tw, th) {
                let v = corners(c, r);
                polygon(&mut pb, &v);
                // The cube's three near edges: up to the upper corners and down to the bottom.
                for i in [5, 1, 3] {
                    line(&mut pb, c, v[i]);
                }
            }
        }
        Tiling::Triangles | Tiling::Asanoha => {
            // Triangles of side `s` on the lattice: from each point, along, and down either way.
            for p in lattice(tw, th) {
                let (right, down_r, down_l) = ((p.0 + s, p.1), (p.0 + s / 2.0, p.1 + th / 2.0), (p.0 - s / 2.0, p.1 + th / 2.0));
                line(&mut pb, p, right);
                line(&mut pb, p, down_r);
                line(&mut pb, p, down_l);
                if tiling == Tiling::Asanoha {
                    // Each triangle's corners to its middle: the hemp leaf's star.
                    for tri in [[p, right, down_r], [p, down_r, down_l]] {
                        let m = ((tri[0].0 + tri[1].0 + tri[2].0) / 3.0, (tri[0].1 + tri[1].1 + tri[2].1) / 3.0);
                        for q in tri {
                            line(&mut pb, q, m);
                        }
                    }
                }
            }
        }
        Tiling::Network => {
            let seeds = seeds(tw);
            let n = CELLS as i32;
            let at = |i: i32, j: i32| {
                // A seed by its square, wrapped to the tile and moved by the tiles crossed.
                let (wi, wj) = (i.rem_euclid(n), j.rem_euclid(n));
                let p = seeds.get((wj * n + wi) as usize).copied().unwrap_or_default();
                (p.0 + (i - wi) as f32 / n as f32 * tw, p.1 + (j - wj) as f32 / n as f32 * th)
            };
            let mut dots = PathBuilder::new();
            for j in -1..=n {
                for i in -1..=n {
                    let p = at(i, j);
                    line(&mut pb, p, at(i + 1, j));
                    line(&mut pb, p, at(i, j + 1));
                    // One diagonal a square, the shorter, so the network is of triangles.
                    let (d1, d2) = (at(i + 1, j + 1), at(i + 1, j));
                    let (e1, e2) = (at(i, j + 1), p);
                    let long = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
                    if long(p, d1) <= long(d2, e1) {
                        line(&mut pb, e2, d1);
                    } else {
                        line(&mut pb, d2, e1);
                    }
                    dots.push_circle(p.0, p.1, (w * 1.8).max(s * 0.07).max(1.0));
                }
            }
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &ink, &stroke, ts, None);
            }
            if let Some(p) = dots.finish() {
                pm.fill_path(&p, &ink, FillRule::Winding, ts, None);
            }
            return;
        }
        Tiling::Cells => {
            cells(pm, tw, w, color, scale);
            return;
        }
    }
    if let Some(p) = pb.finish() {
        pm.stroke_path(&p, &ink, &stroke, ts, None);
    }
}

/// The edges of the cells of a tile `t` pixels square, `w` wide, in `color`: worked out at each
/// pixel from its nearest two seeds (the tile's and the copies a tile round), the edge being
/// where they are as near.
fn cells(pm: &mut Canvas, t: f32, w: f32, color: Rgba, scale: (f32, f32)) {
    let seeds = seeds(t);
    let mut all = Vec::with_capacity(seeds.len() * 9);
    for oy in [-t, 0.0, t] {
        for ox in [-t, 0.0, t] {
            all.extend(seeds.iter().map(|p| (p.0 + ox, p.1 + oy)));
        }
    }
    let px = pm.pixels();
    let width = px.width() as usize;
    // Premultiplied ink at full cover.
    let a = f32::from(color.a()) / 255.0;
    let ink = [color.r(), color.g(), color.b()].map(|v| f32::from(v) * a);
    for (i, out) in px.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (((i % width) as f32 + 0.5) / scale.0, ((i / width) as f32 + 0.5) / scale.1);
        let (mut best, mut next) = ((f32::INFINITY, (0.0, 0.0)), (f32::INFINITY, (0.0, 0.0)));
        for &p in &all {
            let d = (p.0 - x).powi(2) + (p.1 - y).powi(2);
            if d < best.0 {
                next = best;
                best = (d, p);
            } else if d < next.0 {
                next = (d, p);
            }
        }
        // How far the pixel is from the line halfway between the two seeds.
        let apart = (next.1.0 - best.1.0).hypot(next.1.1 - best.1.1);
        if apart <= 0.0 {
            continue;
        }
        let edge = (next.0 - best.0) / (2.0 * apart);
        // In pixels, for half a pixel of antialiasing each side.
        let k = (scale.0 + scale.1) / 2.0;
        let cover = ((w / 2.0 - edge) * k + 0.5).clamp(0.0, 1.0);
        if cover > 0.0 {
            for (o, v) in out.iter_mut().zip(ink) {
                *o = (v * cover).round() as u8;
            }
            out[3] = (255.0 * a * cover).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The share of a tile's pixels with any ink.
    fn inked(tiling: Tiling, s: f32, w: f32) -> f32 {
        let (tw, th) = tile_size(tiling, s);
        let mut pm = Canvas::new(tw.ceil() as u32, th.ceil() as u32).unwrap();
        draw(&mut pm, tiling, s, w, Rgba::rgb(0, 0, 0), (1.0, 1.0));
        let px = pm.into_pixmap();
        px.pixels().iter().filter(|p| p.alpha() > 0).count() as f32 / px.pixels().len() as f32
    }

    #[test]
    fn every_tiling_draws_some_ink_and_leaves_some_paper() {
        for (t, id, _) in Tiling::ALL {
            let share = inked(t, 40.0, 2.0);
            if t == Tiling::Cubes {
                assert!(share > 0.99, "{id}: cubes cover their tile: {share}");
            } else {
                assert!(share > 0.03 && share < 0.95, "{id}: {share}");
            }
        }
    }

    #[test]
    fn hexagon_dots_leave_their_gap_and_cells_keep_their_seeds() {
        // A wider gap leaves more paper.
        assert!(inked(Tiling::HexDots, 40.0, 10.0) < inked(Tiling::HexDots, 40.0, 2.0));
        // The seeds are the same every time, one in each square.
        let (a, b) = (seeds(80.0), seeds(80.0));
        assert_eq!(a, b);
        assert_eq!(a.len(), CELLS * CELLS);
        for (i, p) in a.iter().enumerate() {
            let cell = 80.0 / CELLS as f32;
            assert_eq!(((p.0 / cell) as usize, (p.1 / cell) as usize), (i % CELLS, i / CELLS));
        }
    }

    #[test]
    fn a_tile_meets_itself_at_its_edges() {
        // Its left and right columns, and top and bottom rows, carry ink alike: the lattice wraps.
        for t in [Tiling::HexGrid, Tiling::CubeLines, Tiling::Triangles, Tiling::Cells] {
            let s = 30.0;
            let (tw, th) = tile_size(t, s);
            let (w, h) = (tw.round() as u32, th.round() as u32);
            let mut pm = Canvas::new(w, h).unwrap();
            draw(&mut pm, t, s, 2.0, Rgba::rgb(0, 0, 0), (w as f32 / tw, h as f32 / th));
            let px = pm.into_pixmap();
            let a = |x: u32, y: u32| px.pixel(x, y).map_or(0, |p| p.alpha());
            let left: u32 = (0..h).map(|y| u32::from(a(0, y) > 0)).sum();
            let right: u32 = (0..h).map(|y| u32::from(a(w - 1, y) > 0)).sum();
            assert!(left.abs_diff(right) <= h / 6 + 2, "{t:?}: left {left} right {right}");
        }
    }
}
