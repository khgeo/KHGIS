//! Map features from a classified cloud: building footprints with their heights, road surfaces
//! and centre lines with their widths, curb lines with their step, manhole covers, trees with their
//! crowns, and poles; and the terrain, surface and canopy height models.

use serde::{Deserialize, Serialize};

use crate::grid::{Grid, Ring, components, outline, signed_area, skeleton, skeleton_lines};
use crate::{Ctl, PointCloud, Result, class};

/// A feature's shape, in the cloud's coordinates (metres).
#[derive(Clone, Debug, PartialEq)]
pub enum Geom {
    Point([f64; 3]),
    Line(Vec<[f64; 3]>),
    /// An outer ring and its holes.
    Polygon(Vec<Ring>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub geom: Geom,
    pub attrs: Vec<Val>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Point,
    Line,
    Polygon,
}

/// A layer of features of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: &'static str,
    pub kind: Kind,
    pub fields: Vec<&'static str>,
    pub features: Vec<Feature>,
}

impl Layer {
    fn new(name: &'static str, kind: Kind, fields: &[&'static str]) -> Layer {
        Layer { name, kind, fields: fields.to_vec(), features: Vec::new() }
    }

    /// Adds the features of another layer of the same kind (another tile's).
    pub fn append(&mut self, o: Layer) {
        self.features.extend(o.features);
    }
}

/// What to extract and how finely.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtractParams {
    pub buildings: bool,
    pub roads: bool,
    pub curbs: bool,
    pub manholes: bool,
    pub trees: bool,
    pub poles: bool,
    /// The cell outlines are traced on, metres.
    pub cell: f64,
    /// How far an outline may stray from the cells when simplified, metres.
    pub simplify: f64,
    pub min_building_area: f64,
    pub min_road_area: f64,
    pub min_tree_height: f64,
    pub min_pole_height: f64,
}

impl Default for ExtractParams {
    fn default() -> Self {
        ExtractParams {
            buildings: true,
            roads: true,
            curbs: true,
            manholes: true,
            trees: true,
            poles: true,
            cell: 0.5,
            simplify: 0.4,
            min_building_area: 12.0,
            min_road_area: 40.0,
            min_tree_height: 3.0,
            min_pole_height: 2.5,
        }
    }
}

/// Every layer extracted.
#[derive(Clone, Debug, PartialEq)]
pub struct Extracted {
    pub layers: Vec<Layer>,
}

impl Extracted {
    pub fn layer(&self, name: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.name == name)
    }
}

pub const BUILDINGS: &str = "Buildings";
pub const ROADS: &str = "Road surfaces";
pub const CENTRELINES: &str = "Road centre lines";
pub const CURBS: &str = "Curbs";
pub const MANHOLES: &str = "Manholes";
pub const TREES: &str = "Trees";
pub const CROWNS: &str = "Tree crowns";
pub const POLES: &str = "Poles";

/// The points of `classes`, rasterised: each cell's count.
fn counts(pc: &PointCloud, g: &Grid, keep: impl Fn(u8) -> bool) -> Vec<u32> {
    let mut n = vec![0u32; g.v.len()];
    for i in 0..pc.len() {
        if keep(pc.class.get(i).copied().unwrap_or(0))
            && let Some(k) = g.index(pc.x[i], pc.y[i])
            && let Some(c) = n.get_mut(k)
        {
            *c += 1;
        }
    }
    n
}

/// A mask closed (grown then shrunk) by `r` cells: small gaps (a car on a road, a window) filled.
fn close(mask: &[bool], g: &Grid, r: usize) -> Vec<bool> {
    if r == 0 {
        return mask.to_vec();
    }
    let mut m = g.like(0.0);
    for (v, k) in m.v.iter_mut().zip(mask) {
        *v = if *k { 1.0 } else { 0.0 };
    }
    let closed = m.extreme(r, true).extreme(r, false);
    closed.v.iter().map(|v| *v > 0.5).collect()
}

/// Each cell's distance to the nearest cell outside the mask, in cells (chamfer 3-4).
fn distance(mask: &[bool], w: usize, h: usize) -> Vec<f32> {
    let big = 1e9f32;
    let mut d: Vec<f32> = mask.iter().map(|m| if *m { big } else { 0.0 }).collect();
    let at = |d: &Vec<f32>, c: i64, r: i64| {
        if c < 0 || r < 0 || c >= w as i64 || r >= h as i64 { 0.0 } else { d.get(r as usize * w + c as usize).copied().unwrap_or(0.0) }
    };
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            let k = r as usize * w + c as usize;
            if d.get(k).copied().unwrap_or(0.0) == 0.0 {
                continue;
            }
            let v = at(&d, c - 1, r).min(at(&d, c, r - 1)) + 3.0;
            let v = v.min(at(&d, c - 1, r - 1).min(at(&d, c + 1, r - 1)) + 4.0);
            if let Some(x) = d.get_mut(k) {
                *x = x.min(v);
            }
        }
    }
    for r in (0..h as i64).rev() {
        for c in (0..w as i64).rev() {
            let k = r as usize * w + c as usize;
            if d.get(k).copied().unwrap_or(0.0) == 0.0 {
                continue;
            }
            let v = at(&d, c + 1, r).min(at(&d, c, r + 1)) + 3.0;
            let v = v.min(at(&d, c + 1, r + 1).min(at(&d, c - 1, r + 1)) + 4.0);
            if let Some(x) = d.get_mut(k) {
                *x = x.min(v);
            }
        }
    }
    d.iter().map(|v| v / 3.0).collect()
}

fn polygon_area(rings: &[Ring]) -> f64 {
    rings.iter().map(|r| signed_area(r)).sum::<f64>().abs()
}

fn percentile(v: &mut [f32], q: f64) -> f32 {
    if v.is_empty() {
        return f32::NAN;
    }
    let k = ((v.len() - 1) as f64 * q).round() as usize;
    v.select_nth_unstable_by(k.min(v.len() - 1), |a, b| a.total_cmp(b));
    v.get(k).copied().unwrap_or(f32::NAN)
}

/// Extracts the features `p` asks for from a classified cloud.
pub fn extract(pc: &PointCloud, hag: &[f32], dtm: &Grid, p: &ExtractParams, ctl: &Ctl) -> Result<Extracted> {
    let b = pc.bounds();
    let cell = if p.cell.is_finite() && p.cell > 0.05 { p.cell } else { 0.5 };
    let mut layers = Vec::new();
    ctl.begin("Extracting features", 6);
    if p.buildings {
        layers.push(buildings(pc, hag, dtm, b, cell, p));
    }
    ctl.advance(1);
    ctl.check()?;
    if p.roads {
        let (surfaces, lines) = roads(pc, dtm, b, cell, p);
        layers.push(surfaces);
        layers.push(lines);
    }
    ctl.advance(1);
    ctl.check()?;
    if p.curbs {
        layers.push(curbs(pc, b, dtm));
    }
    ctl.advance(1);
    ctl.check()?;
    if p.manholes {
        layers.push(manholes(pc, b));
    }
    ctl.advance(1);
    ctl.check()?;
    if p.trees {
        let (tops, crowns) = trees(pc, hag, dtm, b, cell, p);
        layers.push(tops);
        layers.push(crowns);
    }
    ctl.advance(1);
    ctl.check()?;
    if p.poles {
        layers.push(poles(pc, hag, dtm, b, p));
    }
    ctl.advance(1);
    Ok(Extracted { layers })
}

fn buildings(pc: &PointCloud, hag: &[f32], dtm: &Grid, b: [f64; 6], cell: f64, p: &ExtractParams) -> Layer {
    let mut layer = Layer::new(BUILDINGS, Kind::Polygon, &["height_m", "roof_z", "ground_z", "area_m2", "points"]);
    let g = Grid::new(b[0], b[1], b[3], b[4], cell);
    let n = counts(pc, &g, |c| c == class::BUILDING);
    let mask = close(&n.iter().map(|c| *c > 0).collect::<Vec<_>>(), &g, 1);
    let (labels, parts) = components(&mask, g.w, g.h);
    let mut heights: Vec<Vec<f32>> = vec![Vec::new(); parts as usize + 1];
    let mut tops: Vec<Vec<f32>> = vec![Vec::new(); parts as usize + 1];
    for i in 0..pc.len() {
        if pc.class.get(i) != Some(&class::BUILDING) {
            continue;
        }
        if let Some(k) = g.index(pc.x[i], pc.y[i]) {
            let l = labels.get(k).copied().unwrap_or(0) as usize;
            if let (Some(hv), Some(tv)) = (heights.get_mut(l), tops.get_mut(l)) {
                hv.push(hag.get(i).copied().unwrap_or(0.0));
                tv.push(pc.z[i] as f32);
            }
        }
    }
    for l in 1..=parts {
        let polys = outline(&labels, l, &g, p.simplify);
        let (Some(hv), Some(tv)) = (heights.get_mut(l as usize), tops.get_mut(l as usize)) else { continue };
        let points = hv.len();
        let height = percentile(hv, 0.95);
        let roof = percentile(tv, 0.95);
        for rings in polys {
            let area = polygon_area(&rings);
            if area < p.min_building_area {
                continue;
            }
            let c = rings.first().and_then(|r| r.first()).copied().unwrap_or([0.0, 0.0]);
            let ground = f64::from(roof - height);
            let ground = if ground.is_finite() { ground } else { f64::from(dtm.sample(c[0], c[1])) };
            layer.features.push(Feature {
                geom: Geom::Polygon(rings),
                attrs: vec![
                    Val::Num(f64::from(height)),
                    Val::Num(f64::from(roof)),
                    Val::Num(ground),
                    Val::Num(area),
                    Val::Num(points as f64),
                ],
            });
        }
    }
    layer
}

fn roads(pc: &PointCloud, dtm: &Grid, b: [f64; 6], cell: f64, p: &ExtractParams) -> (Layer, Layer) {
    let mut surfaces = Layer::new(ROADS, Kind::Polygon, &["area_m2", "mean_z"]);
    let mut lines = Layer::new(CENTRELINES, Kind::Line, &["length_m", "width_m"]);
    let g = Grid::new(b[0], b[1], b[3], b[4], cell);
    let n = counts(pc, &g, |c| c == class::ROAD || c == class::MANHOLE);
    // Cars and people leave holes: closed over 1.5 m.
    let reach = (1.5 / cell).ceil() as usize;
    let mask = close(&n.iter().map(|c| *c > 0).collect::<Vec<_>>(), &g, reach);
    let (labels, parts) = components(&mask, g.w, g.h);
    let mut area = vec![0usize; parts as usize + 1];
    for l in &labels {
        if let Some(a) = area.get_mut(*l as usize) {
            *a += 1;
        }
    }
    let min_cells = (p.min_road_area / (cell * cell)).ceil() as usize;
    let keep: Vec<bool> = labels.iter().map(|l| *l > 0 && area.get(*l as usize).copied().unwrap_or(0) >= min_cells).collect();
    for l in 1..=parts {
        if area.get(l as usize).copied().unwrap_or(0) < min_cells {
            continue;
        }
        for rings in outline(&labels, l, &g, p.simplify.max(0.5)) {
            let a = polygon_area(&rings);
            let c = rings.first().and_then(|r| r.first()).copied().unwrap_or([0.0, 0.0]);
            surfaces
                .features
                .push(Feature { geom: Geom::Polygon(rings), attrs: vec![Val::Num(a), Val::Num(f64::from(dtm.sample(c[0], c[1])))] });
        }
    }
    let dist = distance(&keep, g.w, g.h);
    let sk = skeleton(&keep, g.w, g.h);
    for line in skeleton_lines(&sk, &g, 6.0, 0.75) {
        let len: f64 =
            line.windows(2).map(|w| if let [a, b] = w { ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() } else { 0.0 }).sum();
        let widths: Vec<f32> = line.iter().filter_map(|q| g.index(q[0], q[1]).and_then(|k| dist.get(k).copied())).collect();
        let width = if widths.is_empty() { f64::NAN } else { 2.0 * f64::from(widths.iter().sum::<f32>()) / widths.len() as f64 * cell };
        let pts = line.iter().map(|q| [q[0], q[1], f64::from(dtm.sample(q[0], q[1]))]).collect();
        lines.features.push(Feature { geom: Geom::Line(pts), attrs: vec![Val::Num(len), Val::Num(width)] });
    }
    (surfaces, lines)
}

fn curbs(pc: &PointCloud, b: [f64; 6], dtm: &Grid) -> Layer {
    let mut layer = Layer::new(CURBS, Kind::Line, &["length_m", "step_m"]);
    let cell = 0.25;
    let g = Grid::new(b[0], b[1], b[3], b[4], cell);
    let n = counts(pc, &g, |c| c == class::CURB);
    if n.iter().all(|c| *c == 0) {
        return layer;
    }
    // The ground's highest and lowest within 0.5 m, for each line's step.
    let mut zg = g.clone();
    let mut zc = vec![0u32; g.v.len()];
    for v in &mut zg.v {
        *v = 0.0;
    }
    for i in 0..pc.len() {
        if class::is_ground(pc.class.get(i).copied().unwrap_or(0))
            && let Some(k) = g.index(pc.x[i], pc.y[i])
            && let (Some(s), Some(c)) = (zg.v.get_mut(k), zc.get_mut(k))
        {
            *s += pc.z[i] as f32;
            *c += 1;
        }
    }
    for (s, c) in zg.v.iter_mut().zip(&zc) {
        *s = if *c > 0 { *s / *c as f32 } else { f32::NAN };
    }
    let hi = zg.extreme(2, true);
    let lo = zg.extreme(2, false);
    let mask = close(&n.iter().map(|c| *c > 0).collect::<Vec<_>>(), &g, 1);
    let sk = skeleton(&mask, g.w, g.h);
    for line in skeleton_lines(&sk, &g, 2.0, 0.15) {
        let len: f64 =
            line.windows(2).map(|w| if let [a, b] = w { ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() } else { 0.0 }).sum();
        let mut steps: Vec<f32> = line
            .iter()
            .filter_map(|q| {
                let k = g.index(q[0], q[1])?;
                let s = hi.v.get(k)? - lo.v.get(k)?;
                s.is_finite().then_some(s)
            })
            .collect();
        let step = percentile(&mut steps, 0.5);
        let pts = line.iter().map(|q| [q[0], q[1], f64::from(hi.sample(q[0], q[1])).max(f64::from(dtm.sample(q[0], q[1])))]).collect();
        layer.features.push(Feature { geom: Geom::Line(pts), attrs: vec![Val::Num(len), Val::Num(f64::from(step))] });
    }
    layer
}

fn manholes(pc: &PointCloud, b: [f64; 6]) -> Layer {
    let mut layer = Layer::new(MANHOLES, Kind::Point, &["diameter_m", "area_m2", "points"]);
    let cell = 0.1;
    let _ = b;
    let idx: Vec<usize> = (0..pc.len()).filter(|&i| pc.class.get(i) == Some(&class::MANHOLE)).collect();
    if idx.is_empty() {
        return layer;
    }
    // A small grid around the covers only.
    let sub = pc.subset(&idx);
    let sb = sub.bounds();
    let g = Grid::new(sb[0] - 0.2, sb[1] - 0.2, sb[3] + 0.2, sb[4] + 0.2, cell);
    let n = counts(&sub, &g, |_| true);
    let mask = close(&n.iter().map(|c| *c > 0).collect::<Vec<_>>(), &g, 2);
    let (labels, parts) = components(&mask, g.w, g.h);
    let mut acc = vec![(0.0f64, 0.0f64, 0.0f64, 0usize, 0usize); parts as usize + 1];
    for (k, l) in labels.iter().enumerate() {
        if let Some(a) = acc.get_mut(*l as usize) {
            a.4 += 1;
            let _ = k;
        }
    }
    for i in 0..sub.len() {
        if let Some(k) = g.index(sub.x[i], sub.y[i])
            && let Some(a) = acc.get_mut(labels.get(k).copied().unwrap_or(0) as usize)
        {
            a.0 += sub.x[i];
            a.1 += sub.y[i];
            a.2 += sub.z[i];
            a.3 += 1;
        }
    }
    for (x, y, z, np, cells) in acc.into_iter().skip(1) {
        if np == 0 {
            continue;
        }
        let area = cells as f64 * cell * cell;
        let n = np as f64;
        layer.features.push(Feature {
            geom: Geom::Point([x / n, y / n, z / n]),
            attrs: vec![Val::Num(2.0 * (area / std::f64::consts::PI).sqrt()), Val::Num(area), Val::Num(n)],
        });
    }
    layer
}

fn trees(pc: &PointCloud, hag: &[f32], dtm: &Grid, b: [f64; 6], cell: f64, p: &ExtractParams) -> (Layer, Layer) {
    let mut tops = Layer::new(TREES, Kind::Point, &["height_m", "crown_diameter_m", "crown_area_m2", "base_z"]);
    let mut crowns = Layer::new(CROWNS, Kind::Polygon, &["tree", "height_m", "area_m2"]);
    let g = Grid::new(b[0], b[1], b[3], b[4], cell);
    let mut chm = g.clone();
    for i in 0..pc.len() {
        let c = pc.class.get(i).copied().unwrap_or(0);
        if c != class::MEDIUM_VEGETATION && c != class::HIGH_VEGETATION {
            continue;
        }
        if let Some(k) = chm.index(pc.x[i], pc.y[i])
            && let Some(v) = chm.v.get_mut(k)
        {
            let h = hag.get(i).copied().unwrap_or(0.0);
            if v.is_nan() || h > *v {
                *v = h;
            }
        }
    }
    if chm.v.iter().all(|v| v.is_nan()) {
        return (tops, crowns);
    }
    // Smoothed over 3 × 3 cells: one top a crown.
    let mut smooth = chm.clone();
    for r in 0..g.h {
        for c in 0..g.w {
            if chm.at(c, r).is_nan() {
                continue;
            }
            let (mut s, mut k) = (0.0, 0.0);
            for dr in -1i64..=1 {
                for dc in -1i64..=1 {
                    let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                    if cc >= 0 && rr >= 0 {
                        let v = chm.at(cc as usize, rr as usize);
                        if v.is_finite() {
                            s += v;
                            k += 1.0;
                        }
                    }
                }
            }
            smooth.set(c, r, s / k);
        }
    }
    // Tree tops: the highest within a window that widens with height.
    let mut seeds: Vec<(usize, usize, f32)> = Vec::new();
    for r in 0..g.h {
        for c in 0..g.w {
            let v = smooth.at(c, r);
            if !(v.is_finite() && f64::from(v) >= p.min_tree_height) {
                continue;
            }
            let win = ((0.6 + 0.08 * f64::from(v)).clamp(1.0, 4.0) / cell).round() as i64;
            let mut top = true;
            'w: for dr in -win..=win {
                for dc in -win..=win {
                    if (dc, dr) == (0, 0) || dc * dc + dr * dr > win * win {
                        continue;
                    }
                    let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                    if cc < 0 || rr < 0 {
                        continue;
                    }
                    let u = smooth.at(cc as usize, rr as usize);
                    // Ties go to the cell first in reading order.
                    if u > v || (u == v && (rr, cc) < (r as i64, c as i64)) {
                        top = false;
                        break 'w;
                    }
                }
            }
            if top {
                seeds.push((c, r, v));
            }
        }
    }
    // Crowns grown from the tops, highest cells first, down to 40 % of the top's height.
    let mut label = vec![0u32; g.w * g.h];
    let mut heap = std::collections::BinaryHeap::new();
    for (k, (c, r, v)) in seeds.iter().enumerate() {
        if let Some(l) = label.get_mut(r * g.w + c) {
            *l = k as u32 + 1;
        }
        heap.push((ordered(*v), *c, *r));
    }
    while let Some((_, c, r)) = heap.pop() {
        let l = label.get(r * g.w + c).copied().unwrap_or(0);
        let Some(&(sc, sr, top)) = (l as usize).checked_sub(1).and_then(|k| seeds.get(k)) else { continue };
        let max_r = (0.35 * f64::from(top)).clamp(1.5, 9.0) / cell;
        for (dc, dr) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            let (cc, rr) = (c as i64 + dc, r as i64 + dr);
            if cc < 0 || rr < 0 || cc as usize >= g.w || rr as usize >= g.h {
                continue;
            }
            let (cc, rr) = (cc as usize, rr as usize);
            let k = rr * g.w + cc;
            let v = smooth.at(cc, rr);
            let far = ((cc as f64 - sc as f64).powi(2) + (rr as f64 - sr as f64).powi(2)).sqrt() > max_r;
            if label.get(k) == Some(&0) && v.is_finite() && v >= (0.4 * top).max(1.5) && !far {
                if let Some(x) = label.get_mut(k) {
                    *x = l;
                }
                heap.push((ordered(v), cc, rr));
            }
        }
    }
    let mut cells = vec![0usize; seeds.len() + 1];
    for l in &label {
        if let Some(n) = cells.get_mut(*l as usize) {
            *n += 1;
        }
    }
    for (k, (c, r, v)) in seeds.iter().enumerate() {
        let (x, y) = g.centre(*c, *r);
        let area = cells.get(k + 1).copied().unwrap_or(0) as f64 * cell * cell;
        // A crown of a cell or two is a stray point, not a tree.
        if area < 2.0 {
            continue;
        }
        let diameter = 2.0 * (area / std::f64::consts::PI).sqrt();
        let base = f64::from(dtm.sample(x, y));
        tops.features.push(Feature {
            geom: Geom::Point([x, y, base + f64::from(*v)]),
            attrs: vec![Val::Num(f64::from(*v)), Val::Num(diameter), Val::Num(area), Val::Num(base)],
        });
        for rings in outline(&label, k as u32 + 1, &g, 0.3) {
            crowns.features.push(Feature {
                geom: Geom::Polygon(rings),
                attrs: vec![Val::Num((k + 1) as f64), Val::Num(f64::from(*v)), Val::Num(area)],
            });
        }
    }
    (tops, crowns)
}

/// An `f32` ordered for a heap.
fn ordered(v: f32) -> u32 {
    let b = v.to_bits();
    if b >> 31 == 1 { !b } else { b | (1 << 31) }
}

fn poles(pc: &PointCloud, hag: &[f32], dtm: &Grid, b: [f64; 6], p: &ExtractParams) -> Layer {
    let mut layer = Layer::new(POLES, Kind::Point, &["height_m", "base_z", "points"]);
    let cell = 0.25;
    let g = Grid::new(b[0], b[1], b[3], b[4], cell);
    let n = counts(pc, &g, |c| c == class::POLE);
    if n.iter().all(|c| *c == 0) {
        return layer;
    }
    let mask = close(&n.iter().map(|c| *c > 0).collect::<Vec<_>>(), &g, 1);
    let (labels, parts) = components(&mask, g.w, g.h);
    let mut acc = vec![(0.0f64, 0.0f64, 0usize, 0.0f32); parts as usize + 1];
    for i in 0..pc.len() {
        if pc.class.get(i) != Some(&class::POLE) {
            continue;
        }
        if let Some(k) = g.index(pc.x[i], pc.y[i])
            && let Some(a) = acc.get_mut(labels.get(k).copied().unwrap_or(0) as usize)
        {
            a.0 += pc.x[i];
            a.1 += pc.y[i];
            a.2 += 1;
            a.3 = a.3.max(hag.get(i).copied().unwrap_or(0.0));
        }
    }
    for (x, y, np, top) in acc.into_iter().skip(1) {
        if np == 0 || f64::from(top) < p.min_pole_height {
            continue;
        }
        let (x, y) = (x / np as f64, y / np as f64);
        let base = f64::from(dtm.sample(x, y));
        layer
            .features
            .push(Feature { geom: Geom::Point([x, y, base]), attrs: vec![Val::Num(f64::from(top)), Val::Num(base), Val::Num(np as f64)] });
    }
    layer
}

/// The terrain (DTM), surface (DSM) and height above ground (nDSM) models at `cell` metres.
pub fn models(pc: &PointCloud, dtm_fine: &Grid, cell: f64) -> (Grid, Grid, Grid) {
    let b = pc.bounds();
    let dtm = crate::ground::terrain(pc, b, cell);
    let mut dsm = Grid::new(b[0], b[1], b[3], b[4], cell);
    for i in 0..pc.len() {
        if pc.class.get(i) == Some(&class::NOISE) {
            continue;
        }
        if let Some(k) = dsm.index(pc.x[i], pc.y[i])
            && let Some(v) = dsm.v.get_mut(k)
        {
            let z = pc.z[i] as f32;
            if v.is_nan() || z > *v {
                *v = z;
            }
        }
    }
    dsm.fill(2);
    let mut ndsm = dsm.clone();
    for r in 0..ndsm.h {
        for c in 0..ndsm.w {
            let (x, y) = ndsm.centre(c, r);
            let d = dsm.at(c, r);
            let t = if dtm.at(c, r).is_finite() { dtm.at(c, r) } else { dtm_fine.sample(x, y) };
            ndsm.set(c, r, if d.is_finite() && t.is_finite() { (d - t).max(0.0) } else { f32::NAN });
        }
    }
    (dtm, dsm, ndsm)
}
