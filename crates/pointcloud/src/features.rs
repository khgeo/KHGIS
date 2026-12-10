//! Each point's shape around it (Weinmann et al. 2015): the eigenvalues of its neighbours'
//! covariance give how linear, planar or scattered they lie, the eigenvectors how they lean; with
//! the height above ground, the column's height, intensity, returns and colour, a row of numbers
//! the classifiers read.

use crate::grid::Grid;
use crate::index::GridIndex;
use crate::{Ctl, PointCloud, Result, class, par_ranges};

/// A neighbourhood's principal axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eigen {
    /// Eigenvalues, largest first.
    pub values: [f64; 3],
    /// The axis of least spread: a plane's normal (pointing up when it can).
    pub normal: [f64; 3],
    /// The axis of most spread: a line's direction.
    pub principal: [f64; 3],
}

/// The principal axes of points (at least three, not all on a line through one spot).
pub fn pca(pts: &[[f64; 3]]) -> Option<Eigen> {
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len() as f64;
    let mut m = [0.0; 3];
    for p in pts {
        for k in 0..3 {
            m[k] += p[k] / n;
        }
    }
    let mut c = [[0.0f64; 3]; 3];
    for p in pts {
        let d = [p[0] - m[0], p[1] - m[1], p[2] - m[2]];
        for r in 0..3 {
            for s in 0..3 {
                c[r][s] += d[r] * d[s] / n;
            }
        }
    }
    let (vals, vecs) = jacobi(c);
    let mut order = [0usize, 1, 2];
    order.sort_by(|&a, &b| vals[b].total_cmp(&vals[a]));
    let col = |k: usize| [vecs[0][k], vecs[1][k], vecs[2][k]];
    let mut normal = col(order[2]);
    if normal[2] < 0.0 {
        normal = normal.map(|v| -v);
    }
    let values = [vals[order[0]].max(0.0), vals[order[1]].max(0.0), vals[order[2]].max(0.0)];
    values.iter().all(|v| v.is_finite()).then_some(Eigen { values, normal, principal: col(order[0]) })
}

/// Eigenvalues and eigenvectors (columns) of a symmetric 3×3 matrix by cyclic Jacobi rotations.
#[expect(clippy::needless_range_loop, reason = "the rotation reads two columns of the same rows")]
fn jacobi(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off < 1e-15 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-18 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for k in 0..3 {
                let (vkp, vkq) = (v[k][p], v[k][q]);
                v[k][p] = c * vkp - s * vkq;
                v[k][q] = s * vkp + c * vkq;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

/// The features, in the order of a row.
pub const NAMES: [&str; 17] = [
    "height above ground",
    "linearity",
    "planarity",
    "scattering",
    "verticality",
    "principal axis upright",
    "normal upright",
    "roughness",
    "neighbourhood height range",
    "column height range",
    "intensity rank",
    "return ratio",
    "multiple returns",
    "density",
    "height in column",
    "luminance",
    "saturation",
];

pub const COUNT: usize = NAMES.len();

/// Every point's features, `COUNT` a row.
pub struct Features {
    pub rows: Vec<f32>,
}

impl Features {
    pub fn row(&self, i: usize) -> &[f32] {
        self.rows.get(i * COUNT..(i + 1) * COUNT).unwrap_or(&[])
    }

    pub fn get(&self, i: usize, f: usize) -> f32 {
        self.rows.get(i * COUNT + f).copied().unwrap_or(0.0)
    }
}

/// Computes every point's features with neighbours within `radius` (at most 32 of them), given each
/// point's height above ground `hag`.
pub fn compute(pc: &PointCloud, hag: &[f32], radius: f64, threads: usize, ctl: &Ctl) -> Result<Features> {
    compute_for(pc, hag, None, radius, threads, ctl)
}

/// [`compute`] for only the points `only` names (their rows in that order), their neighbours
/// still the whole cloud: a sample to train on.
pub fn compute_for(pc: &PointCloud, hag: &[f32], only: Option<&[usize]>, radius: f64, threads: usize, ctl: &Ctl) -> Result<Features> {
    let n = pc.len();
    let rows_n = only.map_or(n, <[usize]>::len);
    if n == 0 {
        return Ok(Features { rows: Vec::new() });
    }
    let radius = if radius.is_finite() && radius > 0.0 { radius } else { 0.6 };
    let idx = GridIndex::new(pc, radius, true);
    // Each 1 m column's lowest and highest point, noise left out.
    let b = pc.bounds();
    let mut lo = Grid::new(b[0], b[1], b[3], b[4], 1.0);
    let mut hi = lo.clone();
    for i in 0..n {
        if pc.class.get(i) == Some(&class::NOISE) {
            continue;
        }
        let z = pc.z[i] as f32;
        if let Some(k) = lo.index(pc.x[i], pc.y[i]) {
            if let Some(v) = lo.v.get_mut(k)
                && (v.is_nan() || z < *v)
            {
                *v = z;
            }
            if let Some(v) = hi.v.get_mut(k)
                && (v.is_nan() || z > *v)
            {
                *v = z;
            }
        }
    }
    // Intensity ranks.
    let mut hist = vec![0u64; 65_536];
    for &v in &pc.intensity {
        if let Some(h) = hist.get_mut(usize::from(v)) {
            *h += 1;
        }
    }
    let mut cum = vec![0f32; 65_536];
    let mut acc = 0u64;
    for (k, h) in hist.iter().enumerate() {
        acc += h;
        if let Some(c) = cum.get_mut(k) {
            *c = acc as f32 / n.max(1) as f32;
        }
    }
    let volume = 4.0 / 3.0 * std::f64::consts::PI * radius.powi(3);
    ctl.begin("Measuring each point's shape", rows_n);
    let parts = par_ranges(rows_n, threads, ctl, |r| {
        let mut near = Vec::with_capacity(64);
        let mut pts = Vec::with_capacity(32);
        let mut out = Vec::with_capacity(r.len() * COUNT);
        for (done, row) in r.clone().enumerate() {
            if done % 16_384 == 16_383 {
                ctl.check()?;
            }
            let i = match only {
                Some(o) => o.get(row).copied().unwrap_or(0).min(n.saturating_sub(1)),
                None => row,
            };
            idx.nearest(pc, pc.x[i], pc.y[i], pc.z[i], radius, 32, &mut near);
            pts.clear();
            let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
            for (_, j) in &near {
                if let (Some(x), Some(y), Some(z)) = (pc.x.get(*j), pc.y.get(*j), pc.z.get(*j)) {
                    pts.push([*x, *y, *z]);
                    zmin = zmin.min(*z);
                    zmax = zmax.max(*z);
                }
            }
            let (lin, pla, sca, vert, pz, nz, rough) = match pca(&pts) {
                Some(e) if e.values[0] > 1e-12 => {
                    let [l1, l2, l3] = e.values;
                    ((l1 - l2) / l1, (l2 - l3) / l1, l3 / l1, 1.0 - e.normal[2].abs(), e.principal[2].abs(), e.normal[2].abs(), l3.sqrt())
                }
                _ => (0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0),
            };
            let (clo, chi) = match lo.index(pc.x[i], pc.y[i]) {
                Some(k) => (lo.v.get(k).copied().unwrap_or(f32::NAN), hi.v.get(k).copied().unwrap_or(f32::NAN)),
                None => (f32::NAN, f32::NAN),
            };
            let crange = if clo.is_finite() && chi.is_finite() { chi - clo } else { 0.0 };
            let rel = if crange > 0.05 { (pc.z[i] as f32 - clo) / crange } else { 0.0 };
            let ret = pc.return_number.get(i).copied().unwrap_or(1).max(1);
            let rets = pc.returns.get(i).copied().unwrap_or(1).max(1);
            let (lum, sat) = if pc.has_rgb {
                let c = pc.rgb.get(i).copied().unwrap_or([0; 3]).map(|v| f32::from(v) / 65535.0);
                let mx = c[0].max(c[1]).max(c[2]);
                let mn = c[0].min(c[1]).min(c[2]);
                (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2], if mx > 0.0 { (mx - mn) / mx } else { 0.0 })
            } else {
                (0.5, 0.0)
            };
            out.extend_from_slice(&[
                hag.get(i).copied().unwrap_or(0.0),
                lin as f32,
                pla as f32,
                sca as f32,
                vert as f32,
                pz as f32,
                nz as f32,
                rough as f32,
                if zmax >= zmin { (zmax - zmin) as f32 } else { 0.0 },
                crange,
                cum.get(usize::from(pc.intensity.get(i).copied().unwrap_or(0))).copied().unwrap_or(0.0),
                f32::from(ret) / f32::from(rets),
                if rets > 1 { 1.0 } else { 0.0 },
                ((near.len() as f64 / volume) + 1.0).ln() as f32,
                rel,
                lum,
                sat,
            ]);
        }
        ctl.advance(r.len());
        Ok(out)
    })?;
    Ok(Features { rows: parts.concat() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plane_a_line_and_a_cloud_are_told_apart() {
        let plane: Vec<[f64; 3]> = (0..100).map(|i| [f64::from(i % 10), f64::from(i / 10), 0.0]).collect();
        let e = pca(&plane).unwrap();
        assert!(e.normal[2] > 0.99 && e.values[2] < 1e-9);
        let line: Vec<[f64; 3]> = (0..50).map(|i| [0.0, 0.0, f64::from(i)]).collect();
        let e = pca(&line).unwrap();
        assert!(e.principal[2].abs() > 0.99 && e.values[1] < 1e-9);
        let wall: Vec<[f64; 3]> = (0..100).map(|i| [f64::from(i % 10), 3.0, f64::from(i / 10)]).collect();
        let e = pca(&wall).unwrap();
        assert!(e.normal[1].abs() > 0.99);
    }
}
