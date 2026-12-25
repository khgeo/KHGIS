//! Layer effects drawn in place of plain features: point aggregation into counted bins, and
//! polygons extruded with lit walls and cast shadows: in an oblique 2.5D view on a flat map, in
//! perspective on a tilted one.

use std::collections::BTreeMap;

use crate::Canvas;
use rustgis_data::{Dataset, Geometry};
use rustgis_map::effects::{Aggregation, Extrusion};
use rustgis_map::{Ramp, Rgba, Symbol};
use tiny_skia::{FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint, Point, SpreadMode, Stroke, Transform};

use crate::{Ctx, View, paint};

/// Points binned into hexagons or squares, each bin coloured by its count.
#[derive(Default)]
pub(crate) struct AggregationBins {
    bins: BTreeMap<(i64, i64), u32>,
    /// The view's size in pixels, for a heatmap's grid.
    size: (u32, u32),
}

/// A heatmap's grid cell: a sixth of its radius, two pixels at least.
fn heat_cell(a: &Aggregation, ppp: f32) -> f32 {
    ((a.size.clamp(4.0, 400.0) as f32 * ppp) / 6.0).max(2.0)
}

impl AggregationBins {
    pub fn add(&mut self, size: (u32, u32), ctx: &Ctx, geoms: &[Option<&Geometry>], rows: &[bool], a: Aggregation) {
        self.size = size;
        // A heatmap counts points in small cells (smoothed when drawn), a radius around the view.
        let s = if a.heatmap { heat_cell(&a, ctx.ppp) } else { (a.size.clamp(4.0, 400.0) * ctx.ppp as f64) as f32 };
        let margin = if a.heatmap { (a.size.clamp(4.0, 400.0) as f32) * ctx.ppp } else { s };
        let (w, h) = (size.0 as f32, size.1 as f32);
        let bins = &mut self.bins;
        let sqrt3 = 3f32.sqrt();
        for (row, g) in geoms.iter().enumerate() {
            let Some(g) = g else { continue };
            if rows.get(row) != Some(&true) {
                continue;
            }
            let pts: Vec<rustgis_geom::Coord> = match g {
                Geometry::Point(c) => vec![*c],
                Geometry::MultiPoint(v) => v.clone(),
                _ => continue,
            };
            for c in pts {
                let (x, y) = ctx.px(c);
                if !(x.is_finite() && y.is_finite()) || x < -margin || y < -margin || x > w + margin || y > h + margin {
                    continue;
                }
                let key = if a.heatmap {
                    ((x / s).floor() as i64, (y / s).floor() as i64)
                } else if a.hexagons {
                    // Pointy-top hexagons in axial coordinates, rounded through cube coordinates.
                    let q = (sqrt3 / 3.0 * x - y / 3.0) / s;
                    let r = (2.0 / 3.0 * y) / s;
                    let (cx, cz) = (q, r);
                    let cy = -cx - cz;
                    let (mut rx, ry, mut rz) = (cx.round(), cy.round(), cz.round());
                    let (dx, dy, dz) = ((rx - cx).abs(), (ry - cy).abs(), (rz - cz).abs());
                    if dx > dy && dx > dz {
                        rx = -ry - rz;
                    } else if dy <= dz {
                        rz = -rx - ry;
                    }
                    (rx as i64, rz as i64)
                } else {
                    ((x / s).floor() as i64, (y / s).floor() as i64)
                };
                let count = bins.entry(key).or_insert(0);
                *count = count.saturating_add(1);
            }
        }
    }
    /// Draws the bins as hexagons or squares `a.size` points across, shaded by their counts on
    /// the ember ramp, each outlined.
    pub fn draw(&self, pm: &mut Canvas, ctx: &Ctx, a: Aggregation, base: &Symbol) {
        if a.heatmap {
            self.draw_heat(pm, ctx, a);
            return;
        }
        let bins = &self.bins;
        let s = (a.size.clamp(4.0, 400.0) * ctx.ppp as f64) as f32;
        let sqrt3 = 3f32.sqrt();
        let max = bins.values().copied().max().unwrap_or(1).max(1) as f64;
        let ramp = Ramp::Ember;
        let stroke = Stroke { width: 0.8 * ctx.ppp, ..Stroke::default() };
        for (&(q, r), &n) in bins {
            let t = if max > 1.0 { (n as f64).ln() / max.ln() } else { 1.0 };
            let fill = ramp.at(0.15 + 0.85 * t).with_alpha(210);
            let mut pb = PathBuilder::new();
            if a.hexagons {
                let (cx, cy) = (s * sqrt3 * (q as f32 + r as f32 / 2.0), s * 1.5 * r as f32);
                for k in 0..6 {
                    let ang = (60.0 * k as f32 - 30.0).to_radians();
                    let (x, y) = (cx + s * ang.cos(), cy + s * ang.sin());
                    if k == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
                }
                pb.close();
            } else if let Some(rect) = tiny_skia::Rect::from_xywh(q as f32 * s, r as f32 * s, s, s) {
                pb.push_rect(rect);
            }
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(fill, 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint(base.stroke.with_alpha(160), 1.0), &stroke, Transform::identity(), None);
            }
        }
    }
}

impl AggregationBins {
    /// The heatmap: the cells' counts smoothed by three box blurs a third of the radius each
    /// (close to a Gaussian kernel), the density coloured on the ember ramp from transparent where
    /// there are no points to opaque at the densest, drawn over the view smoothly scaled up.
    fn draw_heat(&self, pm: &mut Canvas, ctx: &Ctx, a: Aggregation) {
        let c = heat_cell(&a, ctx.ppp);
        let pad = 6i64;
        let gw = ((self.size.0 as f32 / c).ceil() as i64 + 2 * pad).clamp(1, 4096) as usize;
        let gh = ((self.size.1 as f32 / c).ceil() as i64 + 2 * pad).clamp(1, 4096) as usize;
        let mut grid = vec![0f32; gw * gh];
        for (&(x, y), &n) in &self.bins {
            let (gx, gy) = (x + pad, y + pad);
            if gx >= 0
                && gy >= 0
                && (gx as usize) < gw
                && let Some(v) = grid.get_mut(gy as usize * gw + gx as usize).filter(|_| (gy as usize) < gh)
            {
                *v += n as f32;
            }
        }
        // The radius is six cells: three passes of a box two cells either way.
        for _ in 0..3 {
            box_blur(&mut grid, gw, gh, 2);
        }
        let max = grid.iter().copied().fold(0f32, f32::max);
        if max <= 0.0 {
            return;
        }
        let Some(mut img) = Pixmap::new(gw as u32, gh as u32) else { return };
        let ramp = Ramp::Ember;
        for (i, px) in img.pixels_mut().iter_mut().enumerate() {
            let d = grid.get(i).copied().unwrap_or(0.0) / max;
            if d < 0.02 {
                continue;
            }
            let col = ramp.at(0.1 + 0.9 * d as f64);
            let alpha = (d.sqrt() * 235.0).clamp(0.0, 235.0) as u8;
            *px = tiny_skia::ColorU8::from_rgba(col.r(), col.g(), col.b(), alpha).premultiply();
        }
        let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..PixmapPaint::default() };
        let t = Transform::from_scale(c, c).post_translate(-(pad as f32) * c, -(pad as f32) * c);
        pm.draw_pixmap(0, 0, img.as_ref(), &paint, t, None);
    }
}

/// One horizontal and one vertical box blur `r` cells either way, in place.
fn box_blur(grid: &mut [f32], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0f32; grid.len()];
    let n = (2 * r + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let (lo, hi) = (x.saturating_sub(r), (x + r).min(w - 1));
            let sum: f32 = (lo..=hi).filter_map(|i| grid.get(y * w + i)).sum();
            if let Some(t) = tmp.get_mut(y * w + x) {
                *t = sum / n;
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let (lo, hi) = (y.saturating_sub(r), (y + r).min(h - 1));
            let sum: f32 = (lo..=hi).filter_map(|j| tmp.get(j * w + x)).sum();
            if let Some(g) = grid.get_mut(y * w + x) {
                *g = sum / n;
            }
        }
    }
}

/// A feature's pitched roof, its height in the units its outline is drawn in (`None`: from the
/// slope), and its own colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoofSpec {
    pub shape: rustgis_map::roof::RoofShape,
    pub height: Option<f64>,
    pub slope: f64,
    pub across: bool,
    pub color: Option<Rgba>,
}

impl RoofSpec {
    /// Feature `row`'s roof, its height converted by `per_metre` (units per metre); `None` flat.
    pub fn of(x: &Extrusion, ds: &Dataset, row: usize, c: rustgis_map::effects::ExtrusionColumns, per_metre: f64) -> Option<Self> {
        let r = x.roof_at(ds, row, c)?;
        let height = r.metres.map(|m| m * per_metre).filter(|h| h.is_finite() && *h >= 0.0).map(|h| h.min(1e7));
        Some(Self { shape: r.shape, height, slope: r.slope, across: r.across, color: r.color })
    }

    /// The same roof drawn `k` times as large (its height in other units).
    pub fn scaled(self, k: f64) -> Self {
        Self { height: self.height.map(|h| h * k).filter(|h| h.is_finite()), ..self }
    }

    /// The roofs over `rings` (outer rings, no holes), one per ring; `None` when any can't be
    /// pitched (a courtyard's, or one with no area), so the feature keeps its flat roof.
    pub fn planes(&self, rings: &[Vec<(f64, f64)>], holes: bool) -> Option<Vec<rustgis_map::roof::RoofPlanes>> {
        if holes || rings.is_empty() {
            return None;
        }
        rings.iter().map(|r| rustgis_map::roof::planes(r, self.shape, self.height, self.slope, self.across)).collect()
    }
}

/// A piece of a pitched roof drawn: its corners on screen, its triangles (indices into them),
/// how much its colour is shaded, and whether it is the roof (else a gable's wall).
#[derive(Clone, Debug)]
pub struct RoofPiece {
    pub points: Vec<(f64, f64)>,
    pub triangles: Vec<[usize; 3]>,
    pub shade: f64,
    pub roof: bool,
}

/// The pieces of the pitched roofs `planes` over `rings` (any planar units, the roofs' heights in
/// the same), in the order to paint them: the gables and faces turned from the eye (skipped with
/// `culling`), then those turned toward it. `project` puts a point `z` above the walls' top on
/// screen; `facing` says whether a wall with outward normal `n` at `mid` faces the eye; `light`
/// is the light's direction (x, y, up), its faces and gables lit by it with `lighting`.
pub fn roof_pieces(
    rings: &[Vec<(f64, f64)>],
    planes: &[rustgis_map::roof::RoofPlanes],
    project: impl Fn(f64, f64, f64) -> Option<(f64, f64)>,
    facing: impl Fn((f64, f64), (f64, f64)) -> bool,
    light: (f64, f64, f64),
    culling: bool,
    lighting: bool,
) -> Vec<RoofPiece> {
    let area2 = |r: &[(f64, f64)]| -> f64 {
        (0..r.len()).filter_map(|i| Some((r.get(i)?, r.get((i + 1) % r.len())?))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
    };
    let ll = light.0.hypot(light.1).max(1e-9);
    let l3 = (light.0 * light.0 + light.1 * light.1 + light.2 * light.2).sqrt().max(1e-9);
    // (front, piece): back ones first, gables before faces.
    let mut back_gables = Vec::new();
    let mut back_faces = Vec::new();
    let mut front_gables = Vec::new();
    let mut front_faces = Vec::new();
    for (r, p) in rings.iter().zip(planes) {
        let ring: Vec<(f64, f64)> = {
            let mut v = r.clone();
            if v.len() > 1 && v.first() == v.last() {
                v.pop();
            }
            v
        };
        let ccw = area2(&ring) > 0.0;
        for i in 0..ring.len() {
            let (Some(&a), Some(&b)) = (ring.get(i), ring.get((i + 1) % ring.len())) else { continue };
            let (du, dv) = (b.0 - a.0, b.1 - a.1);
            let len = du.hypot(dv);
            if !(len > 0.0 && len.is_finite()) {
                continue;
            }
            let Some(g) = p.gable(a, b) else { continue };
            let nrm = if ccw { (dv / len, -du / len) } else { (-dv / len, du / len) };
            let front = facing(nrm, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
            if culling && !front {
                continue;
            }
            let pts: Option<Vec<(f64, f64)>> = g.iter().map(|q| project(q[0], q[1], q[2])).collect();
            let Some(points) = pts else { continue };
            let lit = ((nrm.0 * light.0 + nrm.1 * light.1) / ll).max(0.0);
            let shade = if lighting { 0.6 + 0.4 * lit } else { 0.8 };
            let triangles = (1..points.len().saturating_sub(1)).map(|k| [0, k, k + 1]).collect();
            let piece = RoofPiece { points, triangles, shade, roof: false };
            if front { front_gables.push(piece) } else { back_gables.push(piece) }
        }
        for f in p.faces(&ring) {
            let pts: Option<Vec<(f64, f64)>> = f.points.iter().map(|q| project(q[0], q[1], q[2])).collect();
            let Some(points) = pts else { continue };
            let ground: Vec<(f64, f64)> = f.points.iter().map(|q| (q[0], q[1])).collect();
            // Seen from above, a face keeps its winding on screen; turned from the eye, it flips.
            let front = (area2(&ground) > 0.0) == (area2(&points) > 0.0);
            if culling && !front {
                continue;
            }
            let n = (-f.slope[0], -f.slope[1], 1.0);
            let nl = (n.0 * n.0 + n.1 * n.1 + 1.0).sqrt();
            let lit = ((n.0 * light.0 + n.1 * light.1 + n.2 * light.2) / nl / l3).max(0.0);
            let shade = if lighting { 0.62 + 0.5 * lit } else { 1.0 };
            let piece = RoofPiece { points, triangles: f.triangles, shade, roof: true };
            if front { front_faces.push(piece) } else { back_faces.push(piece) }
        }
    }
    back_gables.into_iter().chain(back_faces).chain(front_gables).chain(front_faces).collect()
}

/// The paths of roof `pieces`, each with its colour: `walls` for gables and `roof` for the roof,
/// shaded.
fn roof_paths(pieces: &[RoofPiece], walls: Rgba, roof: Rgba) -> Vec<(tiny_skia::Path, Rgba)> {
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let mut pb = PathBuilder::new();
        for (i, p) in piece.points.iter().enumerate() {
            if i == 0 { pb.move_to(p.0 as f32, p.1 as f32) } else { pb.line_to(p.0 as f32, p.1 as f32) }
        }
        pb.close();
        let Some(path) = pb.finish() else { continue };
        let c = if piece.roof { roof } else { walls };
        out.push((path, c.shade(piece.shade)));
    }
    out
}

/// Polygons extruded upward on screen by their height (`px_per_m` pixels per metre), drawn far
/// to near, with shadows first, then walls (lit by their facing), then roofs.
/// Polygons extruded upward on screen from their base by their height (`px_per_m` pixels per
/// metre), drawn far to near, with shadows first, then walls (lit by their facing), then roofs.
pub(crate) fn extrude(
    pm: &mut Canvas,
    ctx: &Ctx,
    ds: &Dataset,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
    x: &Extrusion,
    px_per_m: f64,
    symbol: impl Fn(usize) -> Symbol,
) {
    let shapes = shapes(ctx, ds, geoms, rows, x, px_per_m, symbol);
    paint_shapes(pm, ctx, x, &shapes, true, true);
}

/// (base centre y, outer rings in pixels, height in pixels, base in pixels, symbol, the roof with
/// its height in pixels when pitched)
type Shape = (f32, Vec<Vec<(f32, f32)>>, f32, f32, Symbol, Option<RoofSpec>);

fn shapes(
    ctx: &Ctx,
    ds: &Dataset,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
    x: &Extrusion,
    px_per_m: f64,
    symbol: impl Fn(usize) -> Symbol,
) -> Vec<Shape> {
    let mut shapes: Vec<Shape> = Vec::new();
    let columns = x.columns(ds);
    for (row, g) in geoms.iter().enumerate() {
        let Some(Geometry::Polygon(polys)) = g else { continue };
        if rows.get(row) != Some(&true) {
            continue;
        }
        // The base and the height together stay within the 4000 px cap; a base that comes out no
        // number (a scale with no size) is the ground, so the height's cap is never NaN.
        let bp = base_within(x.base_metres_at(ds, row, columns) * px_per_m, 4000.0);
        let hp = (x.metres_at(ds, row, columns) * px_per_m).clamp(0.0, 4000.0 - bp) as f32;
        let bp = bp as f32;
        let rings: Vec<Vec<(f32, f32)>> = polys
            .iter()
            .filter_map(|p| p.first())
            .map(|r| r.iter().map(|c| ctx.px(*c)).filter(|(a, b)| a.is_finite() && b.is_finite()).collect::<Vec<_>>())
            .filter(|r| r.len() >= 3)
            .collect();
        if rings.is_empty() {
            continue;
        }
        let count = rings.iter().map(Vec::len).sum::<usize>().max(1);
        let sum = rings.iter().flatten().map(|p| p.1).sum::<f32>();
        // Preserve ordinary painter order exactly; only widen an overflowing sum.
        let cy = if sum.is_finite() {
            sum / count as f32
        } else {
            (rings.iter().flatten().map(|p| f64::from(p.1)).sum::<f64>() / count as f64) as f32
        };
        // A courtyard keeps a flat roof.
        let holes = polys.iter().any(|p| p.len() > 1);
        let roof = if holes { None } else { RoofSpec::of(x, ds, row, columns, px_per_m) };
        let mut sym = symbol(row);
        if let Some(w) = x.walls_at(ds, row, columns) {
            sym.fill = w.with_alpha(sym.fill.a());
        }
        shapes.push((cy, rings, hp, bp, sym, roof));
    }
    // Painted by where they stand on the ground: a part raised over a building behind it may be
    // painted under it; the GPU's depth buffer has no such limit.
    shapes.sort_by(|a, b| a.0.total_cmp(&b.0));
    shapes
}

/// Draws extruded `shapes`: their shadows (`shadows`), then their walls and roofs (`solids`).
fn paint_shapes(pm: &mut Canvas, ctx: &Ctx, x: &Extrusion, shapes: &[Shape], shadows: bool, solids: bool) {
    let poly_path = |rings: &[Vec<(f32, f32)>], dx: f32, dy: f32| {
        let mut pb = PathBuilder::new();
        for r in rings {
            for (i, (px, py)) in r.iter().enumerate() {
                if i == 0 { pb.move_to(px + dx, py + dy) } else { pb.line_to(px + dx, py + dy) }
            }
            pb.close();
        }
        pb.finish()
    };
    let quad = |a: (f32, f32), b: (f32, f32), dx: f32, dy: f32| {
        let mut pb = PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        pb.line_to(b.0 + dx, b.1 + dy);
        pb.line_to(a.0 + dx, a.1 + dy);
        pb.close();
        pb.finish()
    };
    let wide = |rings: &[Vec<(f32, f32)>]| -> Vec<Vec<(f64, f64)>> {
        rings.iter().map(|r| r.iter().map(|p| (f64::from(p.0), f64::from(p.1))).collect()).collect()
    };
    let roofs: Vec<Option<Vec<rustgis_map::roof::RoofPlanes>>> =
        shapes.iter().map(|sh| sh.5.as_ref().and_then(|spec| spec.planes(&wide(&sh.1), false))).collect();
    if x.shadows && shadows {
        // Light from the north-west casts shadows to the south-east.
        let shade = paint(Rgba::new(0, 0, 0, 70), 1.0);
        for ((_, rings, hp, bp, _, _), roof) in shapes.iter().zip(&roofs) {
            // A pitched roof casts as high as its ridge, in part: about half of it.
            let ridge = roof.as_ref().map_or(0.0, |v| v.iter().map(|p| p.top).fold(0.0, f64::max)) as f32 * 0.5;
            let hp = &(*hp + ridge);
            // From the shadow of the base to the shadow of the top.
            let (ox, oy) = (bp * 0.7, bp * 0.35);
            let (sx, sy) = ((bp + hp) * 0.7 - ox, (bp + hp) * 0.35 - oy);
            for r in rings {
                for i in 0..r.len() {
                    if let (Some(a), Some(b)) = (r.get(i), r.get((i + 1) % r.len()))
                        && let Some(p) = quad((a.0 + ox, a.1 + oy), (b.0 + ox, b.1 + oy), sx, sy)
                    {
                        pm.fill_path(&p, &shade, FillRule::Winding, Transform::identity(), None);
                    }
                }
            }
            if let Some(p) = poly_path(rings, ox + sx, oy + sy) {
                pm.fill_path(&p, &shade, FillRule::EvenOdd, Transform::identity(), None);
            }
        }
    }
    let light = (-std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2);
    let edge_stroke = Stroke { width: 0.35 * ctx.ppp, ..Stroke::default() };
    if !solids {
        return;
    }
    for ((_, rings, hp, bp, sym, spec), roof) in shapes.iter().zip(&roofs) {
        let base = sym.fill.with_alpha(255);
        let (foot, up) = (-bp, -(bp + hp));
        // Walls: the back ones first (when drawn), then the ones facing the viewer.
        let mut walls: Vec<(bool, (f32, f32), (f32, f32), f32)> = Vec::new();
        for r in rings {
            let area2: f32 =
                (0..r.len()).filter_map(|i| Some((r.get(i)?, r.get((i + 1) % r.len())?))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
            for i in 0..r.len() {
                let (Some(a), Some(b)) = (r.get(i), r.get((i + 1) % r.len())) else { continue };
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt();
                // Sub-pixel edges (detailed coastlines) add nothing but streaks.
                if len < 0.75 {
                    continue;
                }
                let n = if area2 > 0.0 { (dy / len, -dx / len) } else { (-dy / len, dx / len) };
                let facing = n.1 > 0.0;
                let lit = n.0 * light.0 + n.1 * light.1;
                walls.push((facing, *a, *b, lit));
            }
        }
        walls.sort_by_key(|w| w.0);
        for (facing, a, b, lit) in walls {
            if x.face_culling && !facing {
                continue;
            }
            let f = if x.lighting { 0.55 + 0.4 * lit.max(0.0) as f64 } else { 0.75 };
            if let Some(p) = quad((a.0, a.1 + foot), (b.0, b.1 + foot), 0.0, up - foot) {
                pm.fill_path(&p, &paint(base.shade(f), 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint(sym.stroke.with_alpha(45), 1.0), &edge_stroke, Transform::identity(), None);
            }
        }
        if let (Some(planes), Some(spec)) = (roof, spec) {
            // Pitched: gables and faces over the walls, the eye looking north and down.
            let top = f64::from(up);
            let pieces = roof_pieces(
                &wide(rings),
                planes,
                |px, py, z| Some((px, py + top - z)),
                |n, _| n.1 > 0.0,
                (-0.5, -0.5, 0.707),
                x.face_culling,
                x.lighting,
            );
            let edge = Stroke { width: sym.stroke_width.max(0.5) * 0.6 * ctx.ppp, ..Stroke::default() };
            for (p, c) in roof_paths(&pieces, base, spec.color.unwrap_or(base).with_alpha(255)) {
                pm.fill_path(&p, &paint(c, 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint(sym.stroke.with_alpha(110), 1.0), &edge, Transform::identity(), None);
            }
            continue;
        }
        if let Some(p) = poly_path(rings, 0.0, up) {
            let roof = if x.lighting { base.shade(1.08) } else { base };
            pm.fill_path(&p, &paint(roof, 1.0), FillRule::EvenOdd, Transform::identity(), None);
            pm.stroke_path(
                &p,
                &paint(sym.stroke, 1.0),
                &Stroke { width: sym.stroke_width.max(0.5) * ctx.ppp, ..Stroke::default() },
                Transform::identity(),
                None,
            );
        }
    }
}

// Store float bits as integers so JSON cannot turn a non-finite height or symbol into null.
// This is a disposable internal payload, not a persisted file format.
#[cfg(not(target_arch = "wasm32"))]
type StoredShape = (u32, Vec<Vec<(u32, u32)>>, u32, u32, Rgba, Rgba, u32, u32, rustgis_map::Marker, Option<StoredRoof>);

/// A [`RoofSpec`] as stored: its shape's name, its height's and slope's bits, across, colour.
#[cfg(not(target_arch = "wasm32"))]
type StoredRoof = (String, Option<u64>, u64, bool, Option<Rgba>);

#[cfg(not(target_arch = "wasm32"))]
fn encode_shape(shape: &Shape) -> rustgis_data::Result<Vec<u8>> {
    let (cy, rings, hp, bp, sym, roof) = shape;
    let stored: StoredShape = (
        cy.to_bits(),
        rings.iter().map(|r| r.iter().map(|(x, y)| (x.to_bits(), y.to_bits())).collect()).collect(),
        hp.to_bits(),
        bp.to_bits(),
        sym.fill,
        sym.stroke,
        sym.stroke_width.to_bits(),
        sym.size.to_bits(),
        sym.marker,
        roof.map(|r| (r.shape.name().to_string(), r.height.map(f64::to_bits), r.slope.to_bits(), r.across, r.color)),
    );
    serde_json::to_vec(&stored).map_err(|e| rustgis_data::DataError::Format(e.to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
fn decode_shape(bytes: &[u8]) -> rustgis_data::Result<Shape> {
    let (cy, rings, hp, bp, fill, stroke, width, size, marker, roof): StoredShape =
        serde_json::from_slice(bytes).map_err(|e| rustgis_data::DataError::Format(e.to_string()))?;
    Ok((
        f32::from_bits(cy),
        rings.into_iter().map(|r| r.into_iter().map(|(x, y)| (f32::from_bits(x), f32::from_bits(y))).collect()).collect(),
        f32::from_bits(hp),
        f32::from_bits(bp),
        Symbol { fill, stroke, stroke_width: f32::from_bits(width), size: f32::from_bits(size), marker },
        roof.and_then(|(shape, height, slope, across, color)| {
            Some(RoofSpec {
                shape: rustgis_map::roof::RoofShape::parse(&shape)?,
                height: height.map(f64::from_bits),
                slope: f64::from_bits(slope),
                across,
                color,
            })
        }),
    ))
}

/// Global painter ordering and a separate shadow pass, without retaining every feature.
pub(crate) struct ExtrusionSpool {
    #[cfg(not(target_arch = "wasm32"))]
    disk: rustgis_data::source::spill::Ordered,
    #[cfg(target_arch = "wasm32")]
    shapes: Vec<Shape>,
}
#[cfg(test)]
thread_local! {
    pub(crate) static SPOOL_FAILURE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn check_spool_failure(stage: &str) -> rustgis_data::Result<()> {
    if SPOOL_FAILURE.with(|s| s.get() == Some(stage)) {
        return Err(rustgis_data::DataError::Format(format!("injected spool {stage} failure")));
    }
    Ok(())
}

impl ExtrusionSpool {
    pub fn new() -> rustgis_data::Result<Self> {
        #[cfg(test)]
        check_spool_failure("create")?;
        Ok(Self {
            #[cfg(not(target_arch = "wasm32"))]
            disk: rustgis_data::source::spill::Ordered::new()?,
            #[cfg(target_arch = "wasm32")]
            shapes: Vec::new(),
        })
    }
    pub fn add(
        &mut self,
        ctx: &Ctx,
        ds: &Dataset,
        geoms: &[Option<&Geometry>],
        rows: &[bool],
        x: &Extrusion,
        px_per_m: f64,
        symbol: impl Fn(usize) -> Symbol,
    ) -> rustgis_data::Result<()> {
        #[cfg(test)]
        check_spool_failure("insert")?;
        for shape in shapes(ctx, ds, geoms, rows, x, px_per_m, symbol) {
            #[cfg(not(target_arch = "wasm32"))]
            self.disk.insert(f64::from(shape.0), &encode_shape(&shape)?)?;
            #[cfg(target_arch = "wasm32")]
            self.shapes.push(shape);
        }
        Ok(())
    }
    /// Draws the spooled shapes as [`paint_shapes`] does, every shadow before any wall; an error
    /// if the spool can't be read back.
    pub fn draw(&mut self, pm: &mut Canvas, ctx: &Ctx, x: &Extrusion) -> rustgis_data::Result<()> {
        #[cfg(test)]
        check_spool_failure("draw")?;
        #[cfg(not(target_arch = "wasm32"))]
        for shadows in [true, false].into_iter().filter(|shadow| !*shadow || x.shadows) {
            self.disk.visit(|bytes| {
                let shape = decode_shape(bytes)?;
                paint_shapes(pm, ctx, x, std::slice::from_ref(&shape), shadows, !shadows);
                Ok(())
            })?;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.shapes.sort_by(|a, b| a.0.total_cmp(&b.0));
            paint_shapes(pm, ctx, x, &self.shapes, true, true);
        }
        Ok(())
    }
}

/// A base in pixels within 0..=`cap`, 0 when it is no number, so the height's cap above it is
/// always a number.
pub fn base_within(v: f64, cap: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, cap.max(0.0)) }
}

/// The light of a tilted view's extrusions, as MapLibre's default: from the view's upper left,
/// mostly overhead (toward it: right, down the screen and up, in ground px).
pub const LIGHT: (f64, f64, f64) = (-0.25, -0.43, 0.87);
/// The light of an isometric view: from the front left, lower, as an isometric drawing is lit,
/// so of the two walls a box turns toward the eye one is lit and one in shade (with the roof,
/// three tones), and shadows fall behind and to the right.
pub const ISO_LIGHT: (f64, f64, f64) = (-0.72, 0.3, 0.62);

/// The extrusions' light for camera `cam`: [`ISO_LIGHT`] in an isometric view, else [`LIGHT`].
pub fn light_for(cam: &rustgis_map::Camera) -> (f64, f64, f64) {
    if cam.isometric { ISO_LIGHT } else { LIGHT }
}

/// The part of the polygon `pts` (ground px) down the view no farther than `v_max`: what stands
/// in front of the eye ([`rustgis_map::Camera::near_v`]). Sutherland–Hodgman against one edge.
/// A polygon wholly behind the eye (or with no number in it) comes back empty: nothing of it is
/// drawn. Where an edge crosses the limit its ends differ in v, so the division is safe.
pub fn clip_near(pts: &[(f64, f64)], v_max: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(pts.len() + 2);
    for i in 0..pts.len() {
        let (Some(&a), Some(&b)) = (pts.get(i), pts.get((i + 1) % pts.len())) else { continue };
        let (ina, inb) = (a.1 <= v_max, b.1 <= v_max);
        if ina {
            out.push(a);
        }
        if ina != inb {
            let t = (v_max - a.1) / (b.1 - a.1);
            out.push((a.0 + (b.0 - a.0) * t, v_max));
        }
    }
    out
}

/// The part of the segment a–b (ground px) no farther down the view than `v_max`.
fn clip_segment(a: (f64, f64), b: (f64, f64), v_max: f64) -> Option<((f64, f64), (f64, f64))> {
    let at = |p: (f64, f64), q: (f64, f64)| {
        let t = (v_max - p.1) / (q.1 - p.1);
        (p.0 + (q.0 - p.0) * t, v_max)
    };
    match (a.1 <= v_max, b.1 <= v_max) {
        (true, true) => Some((a, b)),
        (true, false) => Some((a, at(a, b))),
        (false, true) => Some((at(b, a), b)),
        (false, false) => None,
    }
}

/// A wall of an extruded feature in a tilted view ([`tilted_walls`]).
pub struct TiltedWall {
    /// How far up the view it stands (ground px; smaller is farther).
    pub depth: f64,
    /// Its corners on screen (logical px): foot a, foot b, top b, top a.
    pub quad: [(f64, f64); 4],
    /// The shades (multipliers of the fill colour) of its top and its foot.
    pub top: f64,
    pub foot: f64,
}

/// The walls of a feature whose outer `rings` (ground px, [`rustgis_map::Camera::ground_px`])
/// stand from `base` px up to `base + up` px, in a tilted `w`×`h` view of `cam`, far first: with
/// `culling`, only those facing the eye; with `lighting`, lit by the way they face MapLibre's
/// default light and darker toward their foot. Both the settled frame and the moving view's
/// mesh draw these.
pub fn tilted_walls(
    cam: &rustgis_map::Camera,
    w: f64,
    h: f64,
    rings: &[Vec<(f64, f64)>],
    holes: &[Vec<(f64, f64)>],
    base: f64,
    up: f64,
    culling: bool,
    lighting: bool,
) -> Vec<TiltedWall> {
    let (eu, ev, _) = cam.eye(h);
    let light = light_for(cam);
    let light_len = light.0.hypot(light.1).max(1e-9);
    let at = |u: f64, v: f64, up: f64| cam.project_raised(u, v, up, w, h).filter(|p| p.0.is_finite() && p.1.is_finite());
    // Walls reaching behind the eye are cut where they still stand in front of it.
    let v_max = cam.near_v(base + up, h);
    let mut walls = Vec::new();
    // A hole's walls face into it (a courtyard).
    for (r, hole) in rings.iter().map(|r| (r, false)).chain(holes.iter().map(|r| (r, true))) {
        let area2: f64 =
            (0..r.len()).filter_map(|i| Some((r.get(i)?, r.get((i + 1) % r.len())?))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
        for i in 0..r.len() {
            let (Some(&a), Some(&b)) = (r.get(i), r.get((i + 1) % r.len())) else { continue };
            let (du, dv) = (b.0 - a.0, b.1 - a.1);
            let len = du.hypot(dv);
            if len <= 0.0 {
                continue;
            }
            // The outward normal (the rings wind either way).
            let nrm = if (area2 > 0.0) != hole { (dv / len, -du / len) } else { (-dv / len, du / len) };
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            if culling && nrm.0 * (eu - mid.0) + nrm.1 * (ev - mid.1) <= 0.0 {
                continue;
            }
            let Some((a, b)) = clip_segment(a, b, v_max) else { continue };
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (Some(fa), Some(fb), Some(tb), Some(ta)) =
                (at(a.0, a.1, base), at(b.0, b.1, base), at(b.0, b.1, base + up), at(a.0, a.1, base + up))
            else {
                continue;
            };
            let lit = ((nrm.0 * light.0 + nrm.1 * light.1) / light_len).max(0.0);
            // Darker toward the foot, as MapLibre's vertical gradient.
            let (top, foot) = if lighting { (0.6 + 0.4 * lit, (0.6 + 0.4 * lit) * 0.72) } else { (0.8, 0.8) };
            walls.push(TiltedWall { depth: mid.1, quad: [fa, fb, tb, ta], top, foot });
        }
    }
    walls.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    walls
}

/// How far (ground px) the shadow of a feature raised `up` px falls from it, away from the light.
pub fn shadow_shift(up: f64) -> (f64, f64) {
    shadow_shift_in(LIGHT, up)
}

/// [`shadow_shift`] under light `light` (see [`light_for`]).
pub fn shadow_shift_in(light: (f64, f64, f64), up: f64) -> (f64, f64) {
    (-light.0 / light.2 * up, -light.1 / light.2 * up)
}

/// The sides of the shadow a feature standing from `base` px up to `base + up` px casts on the
/// ground in a tilted view: a convex polygon (screen, logical px) between each edge of its outer
/// `rings` (ground px) moved by [`shadow_shift`] of `base` and moved by that of `base + up`, cut
/// where it reaches behind the eye. Its footprint moved by the shift of `base + up` completes it.
pub fn tilted_shadow_quads(
    cam: &rustgis_map::Camera,
    w: f64,
    h: f64,
    rings: &[Vec<(f64, f64)>],
    base: f64,
    up: f64,
) -> Vec<Vec<(f64, f64)>> {
    let light = light_for(cam);
    let (bu, bv) = shadow_shift_in(light, base);
    let (du, dv) = shadow_shift_in(light, base + up);
    let at = |p: (f64, f64)| cam.project_raised(p.0, p.1, 0.0, w, h).filter(|p| p.0.is_finite() && p.1.is_finite());
    let v_max = cam.near_v(0.0, h);
    let mut out = Vec::new();
    for r in rings {
        for i in 0..r.len() {
            let (Some(&a), Some(&b)) = (r.get(i), r.get((i + 1) % r.len())) else { continue };
            // On the ground, cut where it reaches behind the eye.
            let side = clip_near(&[(a.0 + bu, a.1 + bv), (b.0 + bu, b.1 + bv), (b.0 + du, b.1 + dv), (a.0 + du, a.1 + dv)], v_max);
            let pts: Option<Vec<_>> = side.into_iter().map(at).collect();
            if let Some(pts) = pts.filter(|p| p.len() >= 3) {
                out.push(pts);
            }
        }
    }
    out
}

/// Polygons extruded in perspective in a tilted view, as MapLibre's fill extrusions: each
/// feature's walls stand from its base (0 on the ground) and its roof is raised by its height
/// above them (converted at the feature's place by `m_per_unit`, the ground metres per map unit
/// there). Features and walls are drawn far to near; walls facing away from the eye are culled,
/// walls are lit by the way they face the light and shade darker toward their base, and
/// features fade into `fog` with distance as the ground does.
pub(crate) fn extrude_tilted(
    pm: &mut Pixmap,
    view: &View,
    ds: &Dataset,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
    x: &Extrusion,
    m_per_unit: impl Fn(rustgis_geom::Coord) -> f64,
    fog: Rgba,
    symbol: impl Fn(usize) -> Symbol,
) {
    let cam = view.camera;
    let (w, h) = (view.width, view.height);
    let ppp = view.pixels_per_point as f32;
    let far = rustgis_map::camera::FAR;
    type Rings = Vec<Vec<(f64, f64)>>;
    // (centroid depth along the view, outer rings and holes in ground px, base and height in
    // ground px, fog, row)
    let mut shapes: Vec<(f64, Rings, Rings, f64, f64, f64, usize, Option<RoofSpec>)> = Vec::new();
    let columns = x.columns(ds);
    for (row, g) in geoms.iter().enumerate() {
        let Some(Geometry::Polygon(polys)) = g else { continue };
        if rows.get(row) != Some(&true) {
            continue;
        }
        // Thinned on screen: a point closer than about a pixel to the last kept adds a sliver.
        let mut rings = Vec::new();
        let (mut sum, mut n) = (rustgis_geom::Coord::new(0.0, 0.0), 0.0);
        // Drawn while any of its outline is in front of the eye and within the view's reach.
        let mut in_reach = false;
        let mut holes = Vec::new();
        for (k, r) in polys.iter().flat_map(|p| p.iter().enumerate()) {
            let mut kept: Vec<(f64, f64)> = Vec::new();
            let mut last: Option<(f64, f64)> = None;
            for c in r {
                if !c.is_finite() {
                    continue;
                }
                let g = cam.ground_px(*c);
                if !g.0.is_finite() || !g.1.is_finite() {
                    continue;
                }
                let s = cam.project_raised(g.0, g.1, 0.0, w, h);
                let near = match (s, last) {
                    (Some(s), Some(l)) => (s.0 - l.0).hypot(s.1 - l.1) < 0.75,
                    _ => false,
                };
                if !near {
                    kept.push(g);
                    last = s;
                }
                if k == 0 {
                    sum = rustgis_geom::Coord::new(sum.x + c.x, sum.y + c.y);
                    n += 1.0;
                }
                in_reach |= cam.depth_scale(*c, h).is_some_and(|k| k * far >= 1.0);
            }
            if kept.len() >= 3 {
                if k == 0 { rings.push(kept) } else { holes.push(kept) }
            }
        }
        if rings.is_empty() || n == 0.0 || !in_reach {
            continue;
        }
        let centroid = rustgis_geom::Coord::new(sum.x / n, sum.y / n);
        let depth_y = cam.ground_px(centroid).1;
        if !centroid.is_finite() || !depth_y.is_finite() {
            continue;
        }
        // At the feature's own scale (Web Mercator stretches the ground toward the poles).
        let (unit, res) = (m_per_unit(centroid).max(1e-9), cam.res.max(1e-9));
        let base = base_within(x.base_metres_at(ds, row, columns) / unit / res, 1e7);
        let up = (x.metres_at(ds, row, columns) / unit / res).clamp(0.0, 1e7 - base);
        // Fog on the way to the view's reach, by the middle of the feature.
        let depth = cam.depth_scale(centroid, h).map_or(1.0, |k| 1.0 / k.max(1e-9));
        let t = ((depth - far * 0.5) / (far * 0.5)).clamp(0.0, 1.0);
        let roof = RoofSpec::of(x, ds, row, columns, 1.0 / unit / res);
        shapes.push((depth_y, rings, holes, base, up, t * t * (3.0 - 2.0 * t), row, roof));
    }
    // Far (up the screen) first.
    shapes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |u: f64, v: f64, up: f64| cam.project_raised(u, v, up, w, h).map(|(x, y)| (x as f32 * ppp, y as f32 * ppp));
    let path = |pts: &[(f32, f32)]| {
        let mut pb = PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 { pb.move_to(p.0, p.1) } else { pb.line_to(p.0, p.1) }
        }
        pb.close();
        pb.finish()
    };
    let px = |p: (f64, f64)| (p.0 as f32 * ppp, p.1 as f32 * ppp);
    if x.shadows
        && let Some(mut shade_layer) = Pixmap::new(pm.width(), pm.height())
    {
        // Cast on the ground away from the light: every piece opaque on a layer of its own, laid
        // over the map once, so where pieces (or neighbours' shadows) overlap it is no darker.
        let shade = paint(Rgba::new(0, 0, 0, 255), 1.0);
        for (_, rings, _, base, up, _, _, _) in &shapes {
            for q in tilted_shadow_quads(&cam, w, h, rings, *base, *up) {
                let q: Vec<_> = q.into_iter().map(px).collect();
                if let Some(p) = path(&q) {
                    shade_layer.fill_path(&p, &shade, FillRule::Winding, Transform::identity(), None);
                }
            }
            let (du, dv) = shadow_shift_in(light_for(&cam), *base + *up);
            for r in rings {
                let moved: Vec<_> = r.iter().map(|&(u, v)| (u + du, v + dv)).collect();
                let shifted: Option<Vec<_>> = clip_near(&moved, cam.near_v(0.0, h)).into_iter().map(|(u, v)| at(u, v, 0.0)).collect();
                if let Some(p) = shifted.as_deref().and_then(path) {
                    shade_layer.fill_path(&p, &shade, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        let over = PixmapPaint { opacity: 60.0 / 255.0, ..PixmapPaint::default() };
        pm.draw_pixmap(0, 0, shade_layer.as_ref(), &over, Transform::identity(), None);
    }
    let (eye_u, eye_v, _) = cam.eye(h);
    for (_, rings, holes, base, up, fogged, row, spec) in &shapes {
        let sym = symbol(*row);
        let walls = x.walls_at(ds, *row, columns).unwrap_or(sym.fill);
        let fill = walls.with_alpha(255).lerp(fog, *fogged);
        for wall in tilted_walls(&cam, w, h, rings, holes, *base, *up, x.face_culling, x.lighting) {
            let [fa, fb, tb, ta] = wall.quad.map(px);
            let (top, foot) = (fill.shade(wall.top), fill.shade(wall.foot));
            // A hair longer each way, so neighbouring walls leave no seam between them.
            let grow = |p: (f32, f32), q: (f32, f32)| {
                let (dx, dy) = (p.0 - q.0, p.1 - q.1);
                let l = dx.hypot(dy).max(1e-6);
                (p.0 + dx / l * 0.4 * ppp, p.1 + dy / l * 0.4 * ppp)
            };
            let quad = [grow(fa, fb), grow(fb, fa), grow(tb, ta), grow(ta, tb)];
            let Some(p) = path(&quad) else { continue };
            let mid = |p: (f32, f32), q: (f32, f32)| Point::from_xy((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            let color = |c: Rgba| tiny_skia::Color::from_rgba8(c.r(), c.g(), c.b(), 255);
            let shader = LinearGradient::new(
                mid(fa, fb),
                mid(ta, tb),
                vec![GradientStop::new(0.0, color(foot)), GradientStop::new(1.0, color(top))],
                SpreadMode::Pad,
                Transform::identity(),
            );
            let paint_wall = match shader {
                Some(shader) => Paint { shader, anti_alias: true, ..Paint::default() },
                None => paint(top, 1.0),
            };
            pm.fill_path(&p, &paint_wall, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(spec) = spec
            && let Some(planes) = spec.planes(rings, !holes.is_empty())
        {
            let top = *base + *up;
            let pieces = roof_pieces(
                rings,
                &planes,
                |u, v, z| {
                    cam.project_raised(u, v, top + z, w, h)
                        .filter(|p| p.0.is_finite() && p.1.is_finite())
                        .map(|(x, y)| (x * f64::from(ppp), y * f64::from(ppp)))
                },
                |n, mid| n.0 * (eye_u - mid.0) + n.1 * (eye_v - mid.1) > 0.0,
                light_for(&cam),
                x.face_culling,
                x.lighting,
            );
            let roof_fill = spec.color.map_or(fill, |c| c.with_alpha(255).lerp(fog, *fogged));
            let edge = sym.stroke.lerp(fog, *fogged).with_alpha(90);
            for (p, c) in roof_paths(&pieces, fill, roof_fill) {
                pm.fill_path(&p, &paint(c, 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint(edge, 1.0), &Stroke { width: 0.5 * ppp, ..Stroke::default() }, Transform::identity(), None);
            }
            continue;
        }
        // The roof, over its walls, open over its holes.
        let mut pb = PathBuilder::new();
        for r in rings.iter().chain(holes) {
            // Cut where it reaches behind the eye.
            let top = *base + *up;
            let pts: Option<Vec<_>> = clip_near(r, cam.near_v(top, h)).into_iter().map(|(u, v)| at(u, v, top)).collect();
            let pts = pts.filter(|p| p.len() >= 3);
            let Some(pts) = pts else { continue };
            for (i, p) in pts.iter().enumerate() {
                if i == 0 { pb.move_to(p.0, p.1) } else { pb.line_to(p.0, p.1) }
            }
            pb.close();
        }
        if let Some(p) = pb.finish() {
            pm.fill_path(&p, &paint(fill, 1.0), FillRule::EvenOdd, Transform::identity(), None);
            let edge = sym.stroke.lerp(fog, *fogged).with_alpha(110);
            pm.stroke_path(&p, &paint(edge, 1.0), &Stroke { width: 0.6 * ppp, ..Stroke::default() }, Transform::identity(), None);
        }
    }
}

/// A layer's drop shadow: its pixels' coverage in the shadow's colour, blurred by three box
/// passes (close to a Gaussian of `blur` points), as a picture the size of the layer's; placed
/// moved by its offset under the layer. `None` for a layer with nothing drawn.
pub(crate) fn shadow_of(target: &Pixmap, sh: &rustgis_map::effects::DropShadow, ppp: f32) -> Option<Pixmap> {
    let (w, h) = (target.width() as usize, target.height() as usize);
    let mut alpha: Vec<f32> = target.pixels().iter().map(|p| p.alpha() as f32).collect();
    if alpha.iter().all(|a| *a == 0.0) {
        return None;
    }
    let r = ((sh.blur.max(0.0) * ppp) / 2.0).round() as usize;
    if r > 0 {
        for _ in 0..3 {
            running_blur(&mut alpha, w, h, r.min(64));
        }
    }
    let mut out = Pixmap::new(w as u32, h as u32)?;
    let c = sh.color;
    for (px, a) in out.pixels_mut().iter_mut().zip(alpha) {
        let oa = (a * c.a() as f32 / 255.0).round().clamp(0.0, 255.0) as u8;
        if oa > 0 {
            *px = tiny_skia::ColorU8::from_rgba(c.r(), c.g(), c.b(), oa).premultiply();
        }
    }
    Some(out)
}

/// A box blur `r` cells either way, rows then columns, by running sums (each cell's cost is the
/// same whatever `r` is).
pub(crate) fn running_blur(v: &mut [f32], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let n = (2 * r + 1) as f32;
    let mut line = vec![0f32; w.max(h)];
    for y in 0..h {
        let row = y * w;
        let mut sum = 0f32;
        for i in 0..=r.min(w - 1) {
            sum += v.get(row + i).copied().unwrap_or(0.0);
        }
        for x in 0..w {
            if let Some(l) = line.get_mut(x) {
                *l = sum / n;
            }
            let add = x + r + 1;
            if add < w {
                sum += v.get(row + add).copied().unwrap_or(0.0);
            }
            if x >= r {
                sum -= v.get(row + x - r).copied().unwrap_or(0.0);
            }
        }
        for x in 0..w {
            if let (Some(d), Some(s)) = (v.get_mut(row + x), line.get(x)) {
                *d = *s;
            }
        }
    }
    for x in 0..w {
        let mut sum = 0f32;
        for j in 0..=r.min(h - 1) {
            sum += v.get(j * w + x).copied().unwrap_or(0.0);
        }
        for y in 0..h {
            if let Some(l) = line.get_mut(y) {
                *l = sum / n;
            }
            let add = y + r + 1;
            if add < h {
                sum += v.get(add * w + x).copied().unwrap_or(0.0);
            }
            if y >= r {
                sum -= v.get((y - r) * w + x).copied().unwrap_or(0.0);
            }
        }
        for y in 0..h {
            if let (Some(d), Some(s)) = (v.get_mut(y * w + x), line.get(y)) {
                *d = *s;
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod spool_tests {
    use super::*;
    #[test]
    fn spool_payload_preserves_all_float_bits_and_large_finite_centres() {
        let symbol = Symbol { stroke_width: f32::NAN, size: f32::INFINITY, ..Symbol::default_for(rustgis_data::GeometryType::Polygon, 1) };
        let shape = (1.0, vec![vec![(f32::MAX, -0.0)]], f32::NAN, -0.0f32, symbol, None);
        let decoded = decode_shape(&encode_shape(&shape).unwrap()).unwrap();
        assert_eq!(decoded.0.to_bits(), shape.0.to_bits());
        assert_eq!(decoded.1[0][0].0.to_bits(), f32::MAX.to_bits());
        assert_eq!(decoded.1[0][0].1.to_bits(), (-0.0f32).to_bits());
        assert_eq!(decoded.2.to_bits(), shape.2.to_bits());
        assert_eq!(decoded.3.to_bits(), shape.3.to_bits(), "the base keeps its bits");
        assert_eq!(decoded.4.stroke_width.to_bits(), symbol.stroke_width.to_bits());
        assert_eq!(decoded.4.size.to_bits(), symbol.size.to_bits());
        let view = View {
            width: 100.0,
            height: 100.0,
            pixels_per_point: 1.0,
            camera: rustgis_map::Camera::new(rustgis_geom::Coord::new(0.0, 0.0), 1.0),
            sky: false,
        };
        let ctx = Ctx {
            view: &view,
            ppp: 1.0,
            wireframe: false,
            cull: rustgis_geom::Extent::EMPTY,
            globe: None,
            sprites: Default::default(),
            bursts: Default::default(),
            outline_join: tiny_skia::LineJoin::Round,
        };
        let geom = Geometry::Polygon(vec![vec![vec![
            rustgis_geom::Coord::new(0.0, -2e38),
            rustgis_geom::Coord::new(1.0, -2e38),
            rustgis_geom::Coord::new(1.0, -2e38),
            rustgis_geom::Coord::new(0.0, -2e38),
        ]]]);
        let ds = Dataset::new("large", rustgis_data::GeometryType::Polygon, vec![]);
        let x = Extrusion { height: 1.0, shadows: true, ..Extrusion::default() };
        let got = shapes(&ctx, &ds, &[Some(&geom)], &[true], &x, 1.0, |_| symbol);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_finite());
        let ordered = rustgis_data::source::spill::Ordered::new().unwrap();
        ordered.insert(f64::from(got[0].0), &encode_shape(&got[0]).unwrap()).unwrap();
        ordered
            .visit(|bytes| {
                decode_shape(bytes)?;
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn a_spooled_shape_keeps_its_base_within_the_cap() {
        let symbol = Symbol::default_for(rustgis_data::GeometryType::Polygon, 1);
        let view = View {
            width: 100.0,
            height: 100.0,
            pixels_per_point: 1.0,
            camera: rustgis_map::Camera::new(rustgis_geom::Coord::new(0.0, 0.0), 1.0),
            sky: false,
        };
        let ctx = Ctx {
            view: &view,
            ppp: 1.0,
            wireframe: false,
            cull: rustgis_geom::Extent::EMPTY,
            globe: None,
            sprites: Default::default(),
            bursts: Default::default(),
            outline_join: tiny_skia::LineJoin::Round,
        };
        let c = rustgis_geom::Coord::new;
        let geom = Geometry::Polygon(vec![vec![vec![c(0.0, 0.0), c(1.0, 0.0), c(1.0, 1.0), c(0.0, 1.0), c(0.0, 0.0)]]]);
        let ds = Dataset::new("b", rustgis_data::GeometryType::Polygon, vec![]);
        let shape = |x: &Extrusion| shapes(&ctx, &ds, &[Some(&geom)], &[true], x, 2.0, |_| symbol).remove(0);
        let raised = shape(&Extrusion { height: 10.0, base: 5.0, ..Extrusion::default() });
        assert_eq!((raised.2, raised.3), (20.0, 10.0), "20 px high from 10 px up");
        let decoded = decode_shape(&encode_shape(&raised).unwrap()).unwrap();
        assert_eq!((decoded.2, decoded.3), (20.0, 10.0));
        let grounded = shape(&Extrusion { height: 10.0, ..Extrusion::default() });
        assert_eq!((grounded.2, grounded.3), (20.0, 0.0));
        // A base and height past the cap together stay within it.
        let tall = shape(&Extrusion { height: 1e9, base: 1e9, ..Extrusion::default() });
        assert!(tall.2 + tall.3 <= 4000.0 && tall.3 == 4000.0, "{} + {}", tall.3, tall.2);
        // A scale with no size (infinite pixels a metre) and no base: 0 × ∞ is no number, and the
        // base is the ground rather than a cap that isn't one.
        let flat =
            shapes(&ctx, &ds, &[Some(&geom)], &[true], &Extrusion { height: 10.0, ..Extrusion::default() }, f64::INFINITY, |_| symbol);
        assert_eq!(flat.first().map(|s| s.3), Some(0.0));
    }

    #[test]
    fn extrude_tilted_skips_non_finite_vertices_and_depths() {
        let symbol = Symbol::default_for(rustgis_data::GeometryType::Polygon, 1);
        let mut camera = rustgis_map::Camera::new(rustgis_geom::Coord::new(0.0, 0.0), 1.0);
        camera.pitch = 45.0;
        let view = View { width: 100.0, height: 100.0, pixels_per_point: 1.0, camera, sky: false };
        let c = rustgis_geom::Coord::new;
        let mut geoms = Vec::new();
        // Ascending runs bridged by NaN depths fool driftsort's run detector into treating
        // non-monotonic slices as sorted, triggering a merge panic under
        // `partial_cmp().unwrap_or(Equal)`.
        let mut keys: Vec<Option<f64>> = Vec::new();
        for block in 0..8 {
            for k in 0..12 {
                keys.push(Some(20.0 - (block * 2 + k) as f64 * 0.5));
            }
            keys.push(None);
            for k in 0..12 {
                keys.push(Some(-20.0 + k as f64 * 0.5));
            }
        }
        for (i, ky) in keys.into_iter().enumerate() {
            let y = ky.unwrap_or(0.0);
            let x0 = ((i % 7) as f64 - 3.0) * 6.0;
            let mut ring = vec![c(x0 - 3.0, y), c(x0 + 3.0, y), c(x0, y + 3.0)];
            if ky.is_none() {
                ring.push(c(f64::NAN, f64::NAN));
            }
            ring.push(c(x0 - 3.0, y));
            geoms.push(Geometry::Polygon(vec![vec![ring]]));
        }
        // Also include an all-NaN polygon and a polygon whose vertex sum overflows to infinity.
        geoms.push(Geometry::Polygon(vec![vec![vec![c(f64::NAN, f64::NAN), c(f64::NAN, f64::NAN), c(f64::NAN, f64::NAN)]]]));
        geoms.push(Geometry::Polygon(vec![vec![vec![c(1e308, 0.0), c(1e308, 1.0), c(1e308, 2.0), c(1e308, 0.0)]]]));
        let refs: Vec<Option<&Geometry>> = geoms.iter().map(Some).collect();
        let rows = vec![true; geoms.len()];
        let ds = Dataset::new("tilt", rustgis_data::GeometryType::Polygon, vec![]);
        let x = Extrusion { height: 10.0, shadows: true, ..Extrusion::default() };
        let mut pm = Pixmap::new(100, 100).unwrap();
        extrude_tilted(&mut pm, &view, &ds, &refs, &rows, &x, |_| 1.0, Rgba::rgb(255, 255, 255), |_| symbol);
        assert!(pm.pixels().iter().any(|px| px.alpha() > 0), "valid tilted polygons still draw");

        // A polygon with 3 valid vertices plus 1 NaN vertex must render identically to the clean
        // 3-vertex polygon once the non-finite vertex is skipped.
        let clean = Geometry::Polygon(vec![vec![vec![c(-10.0, -10.0), c(10.0, -10.0), c(0.0, 10.0), c(-10.0, -10.0)]]]);
        let dirty =
            Geometry::Polygon(vec![vec![vec![c(-10.0, -10.0), c(10.0, -10.0), c(0.0, 10.0), c(f64::NAN, f64::NAN), c(-10.0, -10.0)]]]);
        let mut pm_clean = Pixmap::new(100, 100).unwrap();
        let mut pm_dirty = Pixmap::new(100, 100).unwrap();
        extrude_tilted(&mut pm_clean, &view, &ds, &[Some(&clean)], &[true], &x, |_| 1.0, Rgba::rgb(255, 255, 255), |_| symbol);
        extrude_tilted(&mut pm_dirty, &view, &ds, &[Some(&dirty)], &[true], &x, |_| 1.0, Rgba::rgb(255, 255, 255), |_| symbol);
        assert!(pm_dirty.data() == pm_clean.data(), "skipping NaN vertex matches clean polygon");
    }
}
