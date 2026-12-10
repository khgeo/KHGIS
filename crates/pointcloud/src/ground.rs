//! The ground under everything else, by a simple morphological filter (Pingel, Clarke & McBride
//! 2013, SMRF): the lowest point of each cell, opened with growing windows; cells that drop more
//! than the slope allows are objects (buildings, cars, trees). Points near the surface left are
//! ground; every point's height above it follows.

use crate::grid::Grid;
use crate::{Ctl, PointCloud, Result, class};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroundParams {
    /// The cell of the lowest-point surface, metres.
    pub cell: f64,
    /// The widest object to see through (the largest building's width), metres.
    pub max_window: f64,
    /// The steepest ground, rise over run.
    pub slope: f64,
    /// How far from the ground surface a point may lie and still be ground, metres.
    pub threshold: f64,
    /// How much more that is on steep ground, per unit of slope.
    pub scale: f64,
}

impl Default for GroundParams {
    fn default() -> Self {
        GroundParams { cell: 1.0, max_window: 40.0, slope: 0.15, threshold: 0.25, scale: 1.0 }
    }
}

/// What the filter found.
pub struct Ground {
    /// The terrain model from the ground points, at `cell`, its holes filled.
    pub dtm: Grid,
    /// Each point's height above it.
    pub hag: Vec<f32>,
    pub ground_points: usize,
    /// Points far below the ground, marked as noise.
    pub low_noise: usize,
}

/// Finds the ground: ground points get class 2, the rest (noise aside) class 1; returns the
/// terrain model and each point's height above it.
pub fn classify(pc: &mut PointCloud, p: &GroundParams, ctl: &Ctl) -> Result<Ground> {
    let n = pc.len();
    let b = pc.bounds();
    let cell = if p.cell.is_finite() && p.cell > 0.0 { p.cell } else { 1.0 };
    ctl.begin("Finding the ground", 4);
    let mut zmin = Grid::new(b[0], b[1], b[3], b[4], cell);
    for i in 0..n {
        if pc.class.get(i) == Some(&class::NOISE) {
            continue;
        }
        if let Some(k) = zmin.index(pc.x[i], pc.y[i])
            && let Some(v) = zmin.v.get_mut(k)
        {
            let z = pc.z[i] as f32;
            if v.is_nan() || z < *v {
                *v = z;
            }
        }
    }
    let observed = zmin.clone();
    zmin.fill(usize::MAX);
    ctl.advance(1);
    ctl.check()?;
    // The progressive opening.
    let max_r = ((p.max_window / cell) / 2.0).ceil().max(1.0) as usize;
    let mut radii = vec![1usize];
    while let Some(&last) = radii.last() {
        if last >= max_r {
            break;
        }
        radii.push(((last as f64 * 1.4).ceil() as usize).max(last + 1).min(max_r));
    }
    let mut object = vec![false; zmin.v.len()];
    let mut surface = zmin.clone();
    let mut last_r = 0usize;
    for r in radii {
        ctl.check()?;
        let opened = surface.extreme(r, false).extreme(r, true);
        let rise = (p.slope * (r - last_r).max(1) as f64 * cell) as f32 + 0.05;
        for (k, o) in object.iter_mut().enumerate() {
            let (s, op) = (surface.v.get(k).copied().unwrap_or(f32::NAN), opened.v.get(k).copied().unwrap_or(f32::NAN));
            if s.is_finite() && op.is_finite() && s - op > rise {
                *o = true;
            }
        }
        surface = opened;
        last_r = r;
    }
    ctl.advance(1);
    // The provisional terrain: the cells that weren't objects.
    let mut provisional = observed.clone();
    for (k, v) in provisional.v.iter_mut().enumerate() {
        if object.get(k).copied().unwrap_or(true) {
            *v = f32::NAN;
        }
    }
    provisional.fill(usize::MAX);
    if provisional.v.iter().all(|v| v.is_nan()) {
        provisional = zmin.clone();
    }
    // Each point against it.
    let slope_at = |g: &Grid, x: f64, y: f64| {
        let d = g.cell;
        let gx = (g.sample(x + d, y) - g.sample(x - d, y)) as f64 / (2.0 * d);
        let gy = (g.sample(x, y + d) - g.sample(x, y - d)) as f64 / (2.0 * d);
        let s = (gx * gx + gy * gy).sqrt();
        if s.is_finite() { s } else { 0.0 }
    };
    let mut ground_points = 0;
    let mut low_noise = 0;
    for i in 0..n {
        if i % 1_000_000 == 999_999 {
            ctl.check()?;
        }
        let Some(c) = pc.class.get_mut(i) else { continue };
        if *c == class::NOISE {
            continue;
        }
        let surf = f64::from(provisional.sample(pc.x[i], pc.y[i]));
        let dz = pc.z[i] - surf;
        let thr = p.threshold + p.scale * slope_at(&provisional, pc.x[i], pc.y[i]) * cell;
        if !dz.is_finite() {
            *c = class::UNCLASSIFIED;
        } else if dz < -(thr + 1.0) {
            *c = class::NOISE;
            low_noise += 1;
        } else if dz.abs() <= thr {
            *c = class::GROUND;
            ground_points += 1;
        } else {
            *c = class::UNCLASSIFIED;
        }
    }
    ctl.advance(1);
    // The terrain from the ground points.
    let dtm = terrain(pc, b, cell);
    let hag: Vec<f32> =
        (0..n).map(|i| (pc.z[i] - f64::from(dtm.sample(pc.x[i], pc.y[i]))) as f32).map(|h| if h.is_finite() { h } else { 0.0 }).collect();
    ctl.advance(1);
    Ok(Ground { dtm, hag, ground_points, low_noise })
}

/// The mean height of the ground points (any ground class) in each cell, holes filled.
pub fn terrain(pc: &PointCloud, b: [f64; 6], cell: f64) -> Grid {
    let mut sum = Grid::new(b[0], b[1], b[3], b[4], cell);
    let mut cnt = vec![0u32; sum.v.len()];
    for v in &mut sum.v {
        *v = 0.0;
    }
    for i in 0..pc.len() {
        if !class::is_ground(pc.class.get(i).copied().unwrap_or(0)) {
            continue;
        }
        if let Some(k) = sum.index(pc.x[i], pc.y[i])
            && let (Some(s), Some(c)) = (sum.v.get_mut(k), cnt.get_mut(k))
        {
            *s += pc.z[i] as f32;
            *c += 1;
        }
    }
    for (s, c) in sum.v.iter_mut().zip(&cnt) {
        *s = if *c > 0 { *s / *c as f32 } else { f32::NAN };
    }
    sum.fill(usize::MAX);
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point;

    #[test]
    fn a_building_on_a_slope_is_not_ground() {
        let mut pc = PointCloud::default();
        for i in 0..200 {
            for j in 0..200 {
                let (x, y) = (f64::from(i) * 0.5, f64::from(j) * 0.5);
                let ground = 0.05 * x;
                let roof = (30.0..60.0).contains(&x) && (30.0..60.0).contains(&y);
                pc.push(Point { x, y, z: if roof { ground + 12.0 } else { ground }, ..Point::default() });
            }
        }
        let g = classify(&mut pc, &GroundParams::default(), &Ctl::default()).unwrap();
        let roof_ground = (0..pc.len()).filter(|&i| pc.z[i] > 0.05 * pc.x[i] + 6.0 && pc.class[i] == class::GROUND).count();
        assert_eq!(roof_ground, 0);
        let bare = (0..pc.len()).filter(|&i| pc.z[i] < 0.05 * pc.x[i] + 1.0).count();
        assert!(g.ground_points as f64 > bare as f64 * 0.98, "{} of {bare}", g.ground_points);
        // Under the roof the terrain carries on the slope.
        let t = g.dtm.sample(45.0, 45.0);
        assert!((t - 2.25).abs() < 0.5, "{t}");
        let i = (0..pc.len()).find(|&i| pc.x[i] == 45.0 && pc.y[i] == 45.0).unwrap();
        assert!((g.hag[i] - 12.0).abs() < 0.5);
    }
}
