//! Classification by rules, after the ground is found: the ground split into road surface, curbs
//! (a step of 6 to 35 cm) and manholes (a cover's round or square patch of another brightness in
//! the road); everything above it split into parts that touch, each part a building, a pole, trees
//! or something else (a car, a person, a barrier) by its size and shape.

use std::collections::HashMap;

use crate::features::Features;
use crate::grid::{Grid, components};
use crate::{Ctl, PointCloud, Result, class};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleParams {
    /// The cell of the ground grid curbs and manholes are found on (finer for denser clouds).
    pub ground_cell: f64,
    /// A curb's step, metres.
    pub curb_min: f64,
    pub curb_max: f64,
    /// The least road area between curbs, square metres.
    pub min_road_area: f64,
    /// A manhole cover's least and greatest area, square metres.
    pub manhole_min: f64,
    pub manhole_max: f64,
    /// How much brighter or darker than the road around it a cover is (a share of the road's).
    pub manhole_contrast: f64,
    /// The least height of a building, and its least footprint, square metres.
    pub building_height: f64,
    pub building_area: f64,
    /// The least height of a pole, and its widest.
    pub pole_height: f64,
    pub pole_width: f64,
    /// The cube size objects above ground are joined in.
    pub object_cell: f64,
}

impl Default for RuleParams {
    fn default() -> Self {
        RuleParams {
            ground_cell: 0.25,
            curb_min: 0.06,
            curb_max: 0.35,
            min_road_area: 40.0,
            manhole_min: 0.2,
            manhole_max: 1.8,
            manhole_contrast: 0.22,
            building_height: 2.5,
            building_area: 12.0,
            pole_height: 2.5,
            pole_width: 1.2,
            object_cell: 0.5,
        }
    }
}

/// What the rules found, as counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleReport {
    pub road_regions: usize,
    pub curb_cells: usize,
    pub manholes: usize,
    pub buildings: usize,
    pub poles: usize,
    pub objects: usize,
    /// Why roads couldn't be told from other ground, when they couldn't.
    pub notes: Vec<String>,
}

/// Classifies a cloud whose ground is found ([`crate::ground::classify`]), given each point's
/// height above ground and features.
pub fn classify(pc: &mut PointCloud, hag: &[f32], f: &Features, p: &RuleParams, ctl: &Ctl) -> Result<RuleReport> {
    let mut report = RuleReport::default();
    ctl.begin("Classifying by rules", 3);
    ground_parts(pc, p, &mut report)?;
    ctl.advance(1);
    ctl.check()?;
    objects(pc, hag, f, p, &mut report, ctl)?;
    ctl.advance(2);
    Ok(report)
}

/// Road, curb and manhole among the ground points.
fn ground_parts(pc: &mut PointCloud, p: &RuleParams, report: &mut RuleReport) -> Result<()> {
    let n = pc.len();
    let ground: Vec<usize> = (0..n).filter(|&i| pc.class.get(i) == Some(&class::GROUND)).collect();
    if ground.len() < 100 {
        return Ok(());
    }
    let b = pc.bounds();
    let cell = if p.ground_cell.is_finite() && p.ground_cell > 0.0 { p.ground_cell } else { 0.25 };
    let mut z = Grid::new(b[0], b[1], b[3], b[4], cell);
    let mut cnt = vec![0u32; z.v.len()];
    for v in &mut z.v {
        *v = 0.0;
    }
    for &i in &ground {
        if let Some(k) = z.index(pc.x[i], pc.y[i])
            && let (Some(s), Some(c)) = (z.v.get_mut(k), cnt.get_mut(k))
        {
            *s += pc.z[i] as f32;
            *c += 1;
        }
    }
    let covered = cnt.iter().filter(|c| **c > 0).count();
    for (s, c) in z.v.iter_mut().zip(&cnt) {
        *s = if *c > 0 { *s / *c as f32 } else { f32::NAN };
    }
    // Ground too sparse for its grid (a drone cloud at 0.25 m): curbs can't be seen.
    if (covered as f64) < 0.35 * (ground.len() as f64).min(z.v.len() as f64) || covered < 400 {
        report.notes.push(format!(
            "roads, curbs and manholes weren't told from other ground: the ground is too sparse for {cell} m cells (mobile mapping or SLAM shows them)"
        ));
        return Ok(());
    }
    z.fill(2);
    let (w, h) = (z.w, z.h);
    // Steps: flat on both sides (two cells each), a rise of a curb's height between them over
    // at most two cells (the curb's face).
    let mut curb = vec![false; w * h];
    let at = |c: i64, r: i64| if c < 0 || r < 0 { f32::NAN } else { z.at(c as usize, r as usize) };
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            for (dc, dr) in [(1i64, 0i64), (0, 1)] {
                let v = |k: i64| at(c + k * dc, r + k * dr);
                let (a1, a2, b1, b2) = (v(-1), v(-2), v(2), v(3));
                if !(a1.is_finite() && a2.is_finite() && b1.is_finite() && b2.is_finite()) {
                    continue;
                }
                let step = f64::from(((b1 + b2) - (a1 + a2)).abs() / 2.0);
                let flat = f64::from((a1 - a2).abs()) < step * 0.35 && f64::from((b1 - b2).abs()) < step * 0.35;
                if (p.curb_min..=p.curb_max).contains(&step) && flat {
                    for k in 0..2 {
                        let (cc, rr) = (c + k * dc, r + k * dr);
                        if cc >= 0 && rr >= 0 && (cc as usize) < w && (rr as usize) < h {
                            curb[rr as usize * w + cc as usize] = true;
                        }
                    }
                }
            }
        }
    }
    // Curb cells in a line: lone cells are bumps.
    let (cl, cn) = components(&curb, w, h);
    let mut size = vec![0usize; cn as usize + 1];
    for l in &cl {
        if let Some(s) = size.get_mut(*l as usize) {
            *s += 1;
        }
    }
    let min_curb_cells = (1.5 / cell).ceil() as usize;
    for (k, l) in cl.iter().enumerate() {
        if *l > 0
            && size.get(*l as usize).copied().unwrap_or(0) < min_curb_cells
            && let Some(c) = curb.get_mut(k)
        {
            *c = false;
        }
    }
    report.curb_cells = curb.iter().filter(|c| **c).count();
    if report.curb_cells == 0 {
        report.notes.push("no curbs: the road surface wasn't told from other ground".into());
        return Ok(());
    }
    // Regions between curbs (the curbs widened so a diagonal can't leak through).
    let mut wall = curb.clone();
    for r in 0..h {
        for c in 0..w {
            if curb.get(r * w + c).copied().unwrap_or(false) {
                for (dc, dr) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                    let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                    if cc >= 0 && rr >= 0 && (cc as usize) < w && (rr as usize) < h {
                        wall[rr as usize * w + cc as usize] = true;
                    }
                }
            }
        }
    }
    // Only cells with ground points of their own: filled cells past the data's edge would join
    // the road to the pavement around a curb's end.
    let open: Vec<bool> = (0..w * h).map(|k| cnt.get(k).copied().unwrap_or(0) > 0 && !wall.get(k).copied().unwrap_or(true)).collect();
    let (labels, nr) = components(&open, w, h);
    let mut area = vec![0usize; nr as usize + 1];
    for l in &labels {
        if let Some(a) = area.get_mut(*l as usize) {
            *a += 1;
        }
    }
    // Each curb cell's low and high sides.
    let mut low = vec![0usize; nr as usize + 1];
    let mut high = vec![0usize; nr as usize + 1];
    let reach = 3i64;
    for r in 0..h {
        for c in 0..w {
            if !curb.get(r * w + c).copied().unwrap_or(false) {
                continue;
            }
            let mut sides: Vec<(f32, u32)> = Vec::new();
            for dr in -reach..=reach {
                for dc in -reach..=reach {
                    let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                    if cc < 0 || rr < 0 || cc as usize >= w || rr as usize >= h {
                        continue;
                    }
                    let k = rr as usize * w + cc as usize;
                    let l = labels.get(k).copied().unwrap_or(0);
                    if l > 0 {
                        sides.push((z.v.get(k).copied().unwrap_or(f32::NAN), l));
                    }
                }
            }
            sides.retain(|s| s.0.is_finite());
            let lo = sides.iter().min_by(|a, b| a.0.total_cmp(&b.0));
            let hi = sides.iter().max_by(|a, b| a.0.total_cmp(&b.0));
            if let (Some(lo), Some(hi)) = (lo, hi)
                && lo.1 != hi.1
                && f64::from(hi.0 - lo.0) >= p.curb_min * 0.7
            {
                if let Some(x) = low.get_mut(lo.1 as usize) {
                    *x += 1;
                }
                if let Some(x) = high.get_mut(hi.1 as usize) {
                    *x += 1;
                }
            }
        }
    }
    let min_cells = (p.min_road_area / (cell * cell)).ceil() as usize;
    let road: Vec<bool> = (0..=nr as usize)
        .map(|l| {
            l > 0
                && area.get(l).copied().unwrap_or(0) >= min_cells
                && low.get(l).copied().unwrap_or(0) > high.get(l).copied().unwrap_or(0)
                && low.get(l).copied().unwrap_or(0) >= 3
        })
        .collect();
    report.road_regions = road.iter().filter(|r| **r).count();
    // Manholes in the road: patches of another brightness.
    let manhole_cells = manholes(pc, &ground, &z, &labels, &road, p, report);
    for &i in &ground {
        let Some(k) = z.index(pc.x[i], pc.y[i]) else { continue };
        let Some(c) = pc.class.get_mut(i) else { continue };
        if manhole_cells.get(k).copied().unwrap_or(false) {
            *c = class::MANHOLE;
        } else if curb.get(k).copied().unwrap_or(false) {
            *c = class::CURB;
        } else if road.get(labels.get(k).copied().unwrap_or(0) as usize).copied().unwrap_or(false) {
            *c = class::ROAD;
        }
    }
    Ok(())
}

/// Cells of manhole covers: in road regions, patches whose brightness (intensity, else colour)
/// differs from the road around them, of a cover's size and compact shape.
fn manholes(
    pc: &PointCloud,
    ground: &[usize],
    z: &Grid,
    labels: &[u32],
    road: &[bool],
    p: &RuleParams,
    report: &mut RuleReport,
) -> Vec<bool> {
    let (w, h) = (z.w, z.h);
    let has_intensity = pc.intensity.iter().any(|v| *v > 0);
    if !has_intensity && !pc.has_rgb {
        report.notes.push("manholes weren't looked for: the cloud has neither intensity nor colour".into());
        return vec![false; w * h];
    }
    let bright = |i: usize| -> f32 {
        if has_intensity {
            f32::from(pc.intensity.get(i).copied().unwrap_or(0))
        } else {
            let c = pc.rgb.get(i).copied().unwrap_or([0; 3]);
            0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2])
        }
    };
    let mut sum = vec![0f32; w * h];
    let mut cnt = vec![0u32; w * h];
    for &i in ground {
        if let Some(k) = z.index(pc.x[i], pc.y[i])
            && road.get(labels.get(k).copied().unwrap_or(0) as usize).copied().unwrap_or(false)
            && let (Some(s), Some(c)) = (sum.get_mut(k), cnt.get_mut(k))
        {
            *s += bright(i);
            *c += 1;
        }
    }
    let mean: Vec<f32> = sum.iter().zip(&cnt).map(|(s, c)| if *c > 0 { s / *c as f32 } else { f32::NAN }).collect();
    // The road around each cell: a mean over 3 m, by integral images.
    let rad = (1.5 / z.cell).ceil() as usize;
    let mut is = vec![0f64; (w + 1) * (h + 1)];
    let mut ic = vec![0f64; (w + 1) * (h + 1)];
    for r in 0..h {
        for c in 0..w {
            let v = mean.get(r * w + c).copied().unwrap_or(f32::NAN);
            let (a, k) = if v.is_finite() { (f64::from(v), 1.0) } else { (0.0, 0.0) };
            let at = (r + 1) * (w + 1) + c + 1;
            is[at] = a + is[at - 1] + is[at - (w + 1)] - is[at - (w + 1) - 1];
            ic[at] = k + ic[at - 1] + ic[at - (w + 1)] - ic[at - (w + 1) - 1];
        }
    }
    let boxed = |t: &[f64], c0: usize, r0: usize, c1: usize, r1: usize| {
        t[r1 * (w + 1) + c1] - t[r0 * (w + 1) + c1] - t[r1 * (w + 1) + c0] + t[r0 * (w + 1) + c0]
    };
    let mut blob = vec![false; w * h];
    for r in 0..h {
        for c in 0..w {
            let v = mean.get(r * w + c).copied().unwrap_or(f32::NAN);
            if !v.is_finite() {
                continue;
            }
            let (c0, r0, c1, r1) = (c.saturating_sub(rad), r.saturating_sub(rad), (c + rad + 1).min(w), (r + rad + 1).min(h));
            let k = boxed(&ic, c0, r0, c1, r1);
            if k < 4.0 {
                continue;
            }
            let bg = boxed(&is, c0, r0, c1, r1) / k;
            if bg > 0.0 && ((f64::from(v) - bg) / bg).abs() > p.manhole_contrast {
                blob[r * w + c] = true;
            }
        }
    }
    let (bl, bn) = components(&blob, w, h);
    let mut stats: HashMap<u32, (usize, usize, usize, usize, usize)> = HashMap::new();
    for (k, l) in bl.iter().enumerate() {
        if *l == 0 {
            continue;
        }
        let (c, r) = (k % w, k / w);
        let e = stats.entry(*l).or_insert((0, c, r, c, r));
        e.0 += 1;
        e.1 = e.1.min(c);
        e.2 = e.2.min(r);
        e.3 = e.3.max(c);
        e.4 = e.4.max(r);
    }
    let cell_area = z.cell * z.cell;
    let keep: std::collections::HashSet<u32> = stats
        .iter()
        .filter(|(_, (n, c0, r0, c1, r1))| {
            let area = *n as f64 * cell_area;
            let (bw, bh) = ((c1 - c0 + 1) as f64, (r1 - r0 + 1) as f64);
            let fill = *n as f64 / (bw * bh);
            let aspect = bw.max(bh) / bw.min(bh);
            (p.manhole_min..=p.manhole_max).contains(&area) && fill >= 0.55 && aspect <= 1.7
        })
        .map(|(l, _)| *l)
        .collect();
    let _ = bn;
    report.manholes = keep.len();
    bl.iter().map(|l| keep.contains(l)).collect()
}

/// The parts above ground, each classified whole, then point by point where a part mixes.
fn objects(pc: &mut PointCloud, hag: &[f32], f: &Features, p: &RuleParams, report: &mut RuleReport, ctl: &Ctl) -> Result<()> {
    let n = pc.len();
    let cell = if p.object_cell.is_finite() && p.object_cell > 0.0 { p.object_cell } else { 0.5 };
    let above: Vec<usize> = (0..n)
        .filter(|&i| {
            let c = pc.class.get(i).copied().unwrap_or(0);
            !class::is_ground(c) && c != class::NOISE && hag.get(i).copied().unwrap_or(0.0) >= 0.3
        })
        .collect();
    // Low points that aren't ground: low vegetation when scattered.
    for i in 0..n {
        let c = pc.class.get(i).copied().unwrap_or(0);
        let hg = hag.get(i).copied().unwrap_or(0.0);
        if !class::is_ground(c) && c != class::NOISE && hg < 0.3 {
            let scattered = f.get(i, 3) > 0.25 || f.get(i, 12) > 0.5;
            if let Some(c) = pc.class.get_mut(i) {
                *c = if scattered { class::LOW_VEGETATION } else { class::UNCLASSIFIED };
            }
        }
    }
    if above.is_empty() {
        return Ok(());
    }
    // Voxels and their union by touching.
    let key = |i: usize| ((pc.x[i] / cell).floor() as i64, (pc.y[i] / cell).floor() as i64, (pc.z[i] / cell).floor() as i64);
    let mut voxel: HashMap<(i64, i64, i64), u32> = HashMap::with_capacity(above.len() / 4);
    let mut of_point = Vec::with_capacity(above.len());
    for &i in &above {
        let k = key(i);
        let next = voxel.len() as u32;
        let v = *voxel.entry(k).or_insert(next);
        of_point.push(v);
    }
    let mut parent: Vec<u32> = (0..voxel.len() as u32).collect();
    fn find(parent: &mut [u32], mut a: u32) -> u32 {
        while let Some(&p) = parent.get(a as usize) {
            if p == a {
                break;
            }
            let gp = parent.get(p as usize).copied().unwrap_or(p);
            if let Some(x) = parent.get_mut(a as usize) {
                *x = gp;
            }
            a = gp;
        }
        a
    }
    for (k, &v) in &voxel {
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(&u) = voxel.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                        let (a, b) = (find(&mut parent, v), find(&mut parent, u));
                        if a != b
                            && let Some(x) = parent.get_mut(a.max(b) as usize)
                        {
                            *x = a.min(b);
                        }
                    }
                }
            }
        }
    }
    ctl.check()?;
    // Each part's figures.
    #[derive(Default, Clone)]
    struct Part {
        n: usize,
        minx: f64,
        miny: f64,
        maxx: f64,
        maxy: f64,
        top: f32,
        scatter: f64,
        planar: f64,
        upright: f64,
        multi: f64,
        columns: std::collections::HashSet<(i64, i64)>,
    }
    let mut parts: HashMap<u32, Part> = HashMap::new();
    let mut part_of = Vec::with_capacity(above.len());
    for (j, &i) in above.iter().enumerate() {
        let root = find(&mut parent, of_point.get(j).copied().unwrap_or(0));
        part_of.push(root);
        let e = parts.entry(root).or_insert_with(|| Part {
            minx: f64::INFINITY,
            miny: f64::INFINITY,
            maxx: f64::NEG_INFINITY,
            maxy: f64::NEG_INFINITY,
            ..Part::default()
        });
        e.n += 1;
        e.minx = e.minx.min(pc.x[i]);
        e.miny = e.miny.min(pc.y[i]);
        e.maxx = e.maxx.max(pc.x[i]);
        e.maxy = e.maxy.max(pc.y[i]);
        e.top = e.top.max(hag.get(i).copied().unwrap_or(0.0));
        e.scatter += f64::from(f.get(i, 3));
        e.planar += f64::from(f.get(i, 2));
        e.upright += f64::from(f.get(i, 5));
        e.multi += f64::from(f.get(i, 12));
        e.columns.insert(((pc.x[i] / cell).floor() as i64, (pc.y[i] / cell).floor() as i64));
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Building,
        Pole,
        Trees,
        Other,
    }
    let mut kinds: HashMap<u32, Kind> = HashMap::with_capacity(parts.len());
    for (k, part) in &parts {
        let nn = part.n.max(1) as f64;
        let (scatter, planar, upright, multi) = (part.scatter / nn, part.planar / nn, part.upright / nn, part.multi / nn);
        let footprint = part.columns.len() as f64 * cell * cell;
        let width = (part.maxx - part.minx).max(part.maxy - part.miny);
        let top = f64::from(part.top);
        let kind = if top >= p.pole_height && width <= p.pole_width && top / width.max(0.1) >= 3.0 && upright >= 0.6 {
            Kind::Pole
        } else if top >= p.building_height && footprint >= p.building_area && (planar >= 0.42 || scatter <= 0.1) && multi < 0.5 {
            Kind::Building
        } else if scatter >= 0.12 || multi >= 0.2 {
            Kind::Trees
        } else {
            Kind::Other
        };
        match kind {
            Kind::Building => report.buildings += 1,
            Kind::Pole => report.poles += 1,
            Kind::Other => report.objects += 1,
            Kind::Trees => {}
        }
        kinds.insert(*k, kind);
    }
    let veg = |hg: f32| {
        if hg < 0.5 {
            class::LOW_VEGETATION
        } else if hg < 2.0 {
            class::MEDIUM_VEGETATION
        } else {
            class::HIGH_VEGETATION
        }
    };
    for (j, &i) in above.iter().enumerate() {
        let kind = part_of.get(j).and_then(|r| kinds.get(r)).copied().unwrap_or(Kind::Other);
        let hg = hag.get(i).copied().unwrap_or(0.0);
        // Leaves over a roof: scattered and returning more than once (a roof's sparse points can
        // look scattered, but return once).
        let scattered = f.get(i, 3) > 0.3 && f.get(i, 12) > 0.5;
        let c = match kind {
            // Trees over a roof are trees.
            Kind::Building if scattered => veg(hg),
            Kind::Building => class::BUILDING,
            Kind::Pole => class::POLE,
            Kind::Trees => veg(hg),
            Kind::Other => class::UNCLASSIFIED,
        };
        if let Some(x) = pc.class.get_mut(i) {
            *x = c;
        }
    }
    Ok(())
}

/// Smooths a classification: each point takes the class most of its `k` nearest neighbours
/// within `radius` have, where it is outvoted by more than two to one. Ground classes are left
/// as they are. How many changed.
pub fn smooth(pc: &mut PointCloud, radius: f64, k: usize, threads: usize, ctl: &Ctl) -> Result<usize> {
    let idx = crate::index::GridIndex::new(pc, radius.max(0.1), true);
    let n = pc.len();
    ctl.begin("Smoothing the classes", n);
    let new: Vec<Vec<(usize, u8)>> = {
        let pc = &*pc;
        crate::par_ranges(n, threads, ctl, |r| {
            let mut near = Vec::new();
            let mut out = Vec::new();
            let len = r.len();
            for i in r {
                let c = pc.class.get(i).copied().unwrap_or(0);
                if class::is_ground(c) || c == class::NOISE {
                    continue;
                }
                idx.nearest(pc, pc.x[i], pc.y[i], pc.z[i], radius, k, &mut near);
                let mut votes = [0u16; 256];
                for (_, j) in &near {
                    if let Some(v) = votes.get_mut(usize::from(pc.class.get(*j).copied().unwrap_or(0))) {
                        *v += 1;
                    }
                }
                let (best, nb) = votes.iter().enumerate().max_by_key(|(_, v)| **v).map_or((0, 0), |(c, v)| (c as u8, *v));
                let mine = votes.get(usize::from(c)).copied().unwrap_or(0);
                if best != c && nb > 2 * mine && !class::is_ground(best) && best != class::NOISE {
                    out.push((i, best));
                }
            }
            ctl.advance(len);
            Ok(out)
        })?
    };
    let mut changed = 0;
    for (i, c) in new.into_iter().flatten() {
        if let Some(x) = pc.class.get_mut(i) {
            *x = c;
            changed += 1;
        }
    }
    Ok(changed)
}
