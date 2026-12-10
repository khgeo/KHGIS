//! Bringing sources together: thinning to an even density, noise marked, and one cloud fitted onto
//! another by point-to-plane ICP (Chen & Medioni 1992), for a SLAM walk or a drive placed by hand
//! (or by its GNSS) onto the drone survey.

use crate::features::pca;
use crate::index::GridIndex;
use crate::{Ctl, PcError, PointCloud, Result, class, par_ranges};

/// Keeps one point per cube of `cell` metres (the one nearest the cube's centre), in the cloud's
/// order: an even density from sources that differ tenfold (a drive's street, a drone's roof).
pub fn thin(pc: &PointCloud, cell: f64) -> Vec<usize> {
    if !(cell.is_finite() && cell > 0.0) || pc.is_empty() {
        return (0..pc.len()).collect();
    }
    let b = pc.bounds();
    let key = |i: usize| {
        let f = |v: f64, o: f64| ((v - o) / cell).floor().max(0.0) as u64;
        (f(pc.x[i], b[0]), f(pc.y[i], b[1]), f(pc.z[i], b[2]))
    };
    let mut best: std::collections::HashMap<(u64, u64, u64), (f64, usize)> = std::collections::HashMap::new();
    for i in 0..pc.len() {
        let k = key(i);
        let c = |v: u64, o: f64| o + (v as f64 + 0.5) * cell;
        let d = (pc.x[i] - c(k.0, b[0])).powi(2) + (pc.y[i] - c(k.1, b[1])).powi(2) + (pc.z[i] - c(k.2, b[2])).powi(2);
        best.entry(k)
            .and_modify(|e| {
                if d < e.0 {
                    *e = (d, i)
                }
            })
            .or_insert((d, i));
    }
    let mut keep: Vec<usize> = best.into_values().map(|(_, i)| i).collect();
    keep.sort_unstable();
    keep
}

/// Marks as noise (class 7) the points far from their neighbours: a point with fewer than `k`
/// others within `radius`, or whose mean distance to its `k` nearest is more than `sigmas` times
/// the median of its neighbours' own (birds, dust, multipath). Measured against the neighbours, not
/// the whole cloud, so a drone's sparse roof beside a vehicle's dense street isn't noise. How many
/// were marked.
pub fn mark_noise(pc: &mut PointCloud, k: usize, sigmas: f64, radius: f64, threads: usize, ctl: &Ctl) -> Result<usize> {
    let n = pc.len();
    if n < k + 1 {
        return Ok(0);
    }
    let idx = GridIndex::new(pc, radius.max(0.1), true);
    ctl.begin("Finding noise", 2 * n);
    let means: Vec<f64> = {
        let pc = &*pc;
        par_ranges(n, threads, ctl, |r| {
            let mut near = Vec::new();
            let len = r.len();
            let out: Vec<f64> = r
                .map(|i| {
                    idx.nearest(pc, pc.x[i], pc.y[i], pc.z[i], radius, k + 1, &mut near);
                    if near.len() < k + 1 { f64::INFINITY } else { near.iter().skip(1).map(|(d2, _)| d2.sqrt()).sum::<f64>() / k as f64 }
                })
                .collect();
            ctl.advance(len);
            Ok(out)
        })?
        .into_iter()
        .flatten()
        .collect()
    };
    let noisy: Vec<usize> = {
        let pc = &*pc;
        let means = &means;
        par_ranges(n, threads, ctl, |r| {
            let mut near = Vec::new();
            let mut theirs = Vec::new();
            let mut out = Vec::new();
            let len = r.len();
            for i in r {
                let m = means.get(i).copied().unwrap_or(f64::INFINITY);
                if !m.is_finite() {
                    out.push(i);
                    continue;
                }
                idx.nearest(pc, pc.x[i], pc.y[i], pc.z[i], radius, k + 1, &mut near);
                theirs.clear();
                theirs.extend(near.iter().skip(1).filter_map(|(_, j)| means.get(*j).copied()).filter(|v| v.is_finite()));
                if theirs.is_empty() {
                    continue;
                }
                theirs.sort_unstable_by(f64::total_cmp);
                let median = theirs.get(theirs.len() / 2).copied().unwrap_or(m);
                if m > sigmas * median && m > 0.05 {
                    out.push(i);
                }
            }
            ctl.advance(len);
            Ok(out)
        })?
        .into_iter()
        .flatten()
        .collect()
    };
    let mut marked = 0;
    for i in noisy {
        if let Some(c) = pc.class.get_mut(i) {
            *c = class::NOISE;
            marked += 1;
        }
    }
    Ok(marked)
}

/// How a fit went.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    /// The transform that moves the source onto the reference (row-major 3×4).
    pub transform: [[f64; 4]; 3],
    /// Root mean square of the point-to-plane distances (of the pairs within three medians:
    /// leaves and things that moved left out), before and after (metres).
    pub rms_before: f64,
    pub rms_after: f64,
    /// The share of the source's sample that found the reference within reach.
    pub overlap: f64,
    pub iterations: usize,
}

/// Fits `source` onto `reference` by point-to-plane ICP: both thinned to `cell`, pairs within
/// `reach` metres at first (shrinking as it converges). The source should already lie within
/// about `reach` of its place (its GNSS, or a shift given by hand).
pub fn icp(reference: &PointCloud, source: &PointCloud, cell: f64, reach: f64, ctl: &Ctl) -> Result<Fit> {
    let cell = if cell.is_finite() && cell > 0.0 { cell } else { 0.5 };
    let mut rref = reference.subset(&thin(reference, cell));
    let mut src = source.subset(&thin(source, cell));
    // Worked about the reference's centre: map coordinates are large, and rotations about the
    // origin of the projection would be ill-conditioned.
    let n = rref.len().max(1) as f64;
    let centre = [rref.x.iter().sum::<f64>() / n, rref.y.iter().sum::<f64>() / n, rref.z.iter().sum::<f64>() / n];
    let to_centre = crate::cloud::shift_rotate(-centre[0], -centre[1], -centre[2], 0.0);
    rref.transform(&to_centre);
    src.transform(&to_centre);
    if rref.len() < 50 || src.len() < 50 {
        return Err(PcError::Other("too few points to fit one source onto the other".into()));
    }
    // A sample of the source: enough pairs, not every point.
    if src.len() > 200_000 {
        let step = src.len() / 200_000 + 1;
        let idx: Vec<usize> = (0..src.len()).step_by(step).collect();
        src = src.subset(&idx);
    }
    let idx = GridIndex::new(&rref, (reach / 2.0).max(cell), true);
    // The reference's normals.
    let normal_r = (cell * 4.0).max(1.0);
    let nidx = GridIndex::new(&rref, normal_r, true);
    let mut normals = Vec::with_capacity(rref.len());
    let mut near = Vec::new();
    ctl.begin("Fitting sources", rref.len());
    for i in 0..rref.len() {
        if i % 65_536 == 0 {
            ctl.check()?;
            ctl.advance(65_536.min(rref.len() - i));
        }
        nidx.nearest(&rref, rref.x[i], rref.y[i], rref.z[i], normal_r, 24, &mut near);
        let pts: Vec<[f64; 3]> = near.iter().filter_map(|(_, j)| Some([*rref.x.get(*j)?, *rref.y.get(*j)?, *rref.z.get(*j)?])).collect();
        normals.push(pca(&pts).map(|e| e.normal));
    }
    let mut total = crate::cloud::IDENTITY;
    let mut reach = reach.max(cell);
    let (mut first, mut last, mut overlap, mut iters) = (None, f64::NAN, 0.0, 0);
    for it in 0..40 {
        ctl.check()?;
        iters = it + 1;
        let mut ata = [[0.0f64; 6]; 6];
        let mut atb = [0.0f64; 6];
        let mut residuals = Vec::new();
        let mut rows = Vec::new();
        for i in 0..src.len() {
            let (px, py, pz) = (src.x[i], src.y[i], src.z[i]);
            idx.nearest(&rref, px, py, pz, reach, 1, &mut near);
            let Some(&(_, j)) = near.first() else { continue };
            let Some(Some(nv)) = normals.get(j) else { continue };
            let (qx, qy, qz) = (rref.x[j], rref.y[j], rref.z[j]);
            let r = nv[0] * (qx - px) + nv[1] * (qy - py) + nv[2] * (qz - pz);
            let c = [py * nv[2] - pz * nv[1], pz * nv[0] - px * nv[2], px * nv[1] - py * nv[0]];
            rows.push(([c[0], c[1], c[2], nv[0], nv[1], nv[2]], r));
            residuals.push(r.abs());
        }
        if rows.len() < 30 {
            return Err(PcError::Other(format!("the sources don't overlap within {reach:.1} m: shift the source closer first")));
        }
        overlap = rows.len() as f64 / src.len() as f64;
        let mut sorted = residuals.clone();
        sorted.sort_unstable_by(f64::total_cmp);
        let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
        // Over the pairs within three medians: leaves and things that moved aside.
        let inl: Vec<f64> = residuals.iter().copied().filter(|r| *r <= (3.0 * median).max(0.02)).collect();
        let rms = (inl.iter().map(|r| r * r).sum::<f64>() / inl.len().max(1) as f64).sqrt();
        if first.is_none() {
            first = Some(rms);
        }
        last = rms;
        // Huber weights past three medians: pairs on things that moved count less.
        let cut = (3.0 * median).max(0.02);
        for (a, b) in &rows {
            let w = if b.abs() <= cut { 1.0 } else { cut / b.abs() };
            for r in 0..6 {
                atb[r] += w * a[r] * b;
                for c in 0..6 {
                    ata[r][c] += w * a[r] * a[c];
                }
            }
        }
        let Some(x) = solve6(ata, atb) else { break };
        let (a, b, g) = (x[0], x[1], x[2]);
        // A small rotation, made orthonormal.
        let step = rotation(a, b, g, [x[3], x[4], x[5]]);
        src.transform(&step);
        total = crate::cloud::compose(&step, &total);
        let moved = (x[3] * x[3] + x[4] * x[4] + x[5] * x[5]).sqrt() + (a.abs() + b.abs() + g.abs()) * 10.0;
        reach = (reach * 0.8).max(cell * 1.5).max(3.0 * median);
        if moved < 1e-4 {
            break;
        }
    }
    // Back to map coordinates: x' = R(x - c) + t + c.
    let back = crate::cloud::shift_rotate(centre[0], centre[1], centre[2], 0.0);
    let total = crate::cloud::compose(&back, &crate::cloud::compose(&total, &to_centre));
    Ok(Fit { transform: total, rms_before: first.unwrap_or(f64::NAN), rms_after: last, overlap, iterations: iters })
}

/// The rotation about x, y and z by small angles, then a translation.
fn rotation(a: f64, b: f64, g: f64, t: [f64; 3]) -> [[f64; 4]; 3] {
    let (sa, ca) = a.sin_cos();
    let (sb, cb) = b.sin_cos();
    let (sg, cg) = g.sin_cos();
    // R = Rz(g) Ry(b) Rx(a)
    [
        [cg * cb, cg * sb * sa - sg * ca, cg * sb * ca + sg * sa, t[0]],
        [sg * cb, sg * sb * sa + cg * ca, sg * sb * ca - cg * sa, t[1]],
        [-sb, cb * sa, cb * ca, t[2]],
    ]
}

/// Solves a 6×6 system by Gaussian elimination with partial pivoting.
fn solve6(mut a: [[f64; 6]; 6], mut b: [f64; 6]) -> Option<[f64; 6]> {
    for c in 0..6 {
        let p = (c..6).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        let (pivot, pb) = (a[c], b[c]);
        for (row, rb) in a.iter_mut().zip(b.iter_mut()).skip(c + 1) {
            let f = row[c] / pivot[c];
            for (v, p) in row.iter_mut().zip(pivot).skip(c) {
                *v -= f * p;
            }
            *rb -= f * pb;
        }
    }
    let mut x = [0.0; 6];
    for r in (0..6).rev() {
        let v = b[r] - a[r].iter().zip(&x).skip(r + 1).map(|(p, q)| p * q).sum::<f64>();
        x[r] = v / a[r][r];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point;

    /// A street: ground, two walls and a box, so every direction is pinned.
    fn scene() -> PointCloud {
        let mut pc = PointCloud::default();
        let mut add = |x: f64, y: f64, z: f64| pc.push(Point { x, y, z, ..Point::default() });
        for i in 0..120 {
            for j in 0..60 {
                let (x, y) = (f64::from(i) * 0.25, f64::from(j) * 0.25);
                add(x, y, 0.02 * x);
            }
        }
        for i in 0..120 {
            for k in 0..40 {
                add(f64::from(i) * 0.25, 15.0, f64::from(k) * 0.25);
            }
        }
        for j in 0..60 {
            for k in 0..40 {
                add(30.0, f64::from(j) * 0.25, f64::from(k) * 0.25);
            }
        }
        for i in 0..20 {
            for j in 0..20 {
                add(10.0 + f64::from(i) * 0.2, 5.0 + f64::from(j) * 0.2, 2.0);
            }
        }
        pc
    }

    #[test]
    fn icp_puts_a_shifted_and_turned_cloud_back() {
        let reference = scene();
        let mut source = scene();
        let moved = crate::cloud::shift_rotate(0.6, -0.4, 0.3, 1.5);
        source.transform(&moved);
        let fit = icp(&reference, &source, 0.3, 2.0, &Ctl::default()).unwrap();
        assert!(fit.rms_after < 0.03, "{fit:?}");
        assert!(fit.rms_after < fit.rms_before);
        // The fitted source lies on the reference.
        source.transform(&fit.transform);
        let back = source.point(0);
        let orig = reference.point(0);
        assert!((back.x - orig.x).abs() < 0.05 && (back.y - orig.y).abs() < 0.05 && (back.z - orig.z).abs() < 0.05, "{back:?}");
    }

    #[test]
    fn thinning_and_noise() {
        let mut pc = scene();
        let n = pc.len();
        let kept = thin(&pc, 1.0);
        assert!(kept.len() < n / 4 && !kept.is_empty());
        pc.push(Point { x: 15.0, y: 7.0, z: 60.0, ..Point::default() });
        let marked = mark_noise(&mut pc, 8, 3.0, 2.0, 2, &Ctl::default()).unwrap();
        assert!(marked >= 1);
        assert_eq!(pc.class.last(), Some(&class::NOISE));
    }
}
