//! Statistics of where things are: neighbours and their weights, spatial autocorrelation (Moran's
//! I, its local clusters after Anselin 1995, Getis and Ord's hot spots), how evenly points lie
//! (Clark and Evans's nearest neighbours), their centre and spread, and the variogram.
//!
//! Places are metres on a plane. Local p values are by conditional permutation with a fixed
//! seed, so a run gives the same answer again.

#![allow(clippy::needless_range_loop, reason = "neighbours and values are walked by place")]

use std::collections::HashMap;

use rustgis_geom::Coord;

use crate::inference::{Dice, mean, normal_p};

/// Each place's neighbours, by number.
pub type Neighbours = Vec<Vec<usize>>;

/// The `k` nearest of each place.
pub fn nearest(at: &[Coord], k: usize) -> Neighbours {
    let grid = Grid::new(at);
    (0..at.len()).map(|i| grid.nearest(at, i, k).into_iter().map(|n| n.0).collect()).collect()
}

/// Those within `reach` metres of each place.
pub fn within(at: &[Coord], reach: f64) -> Neighbours {
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = |c: &Coord| ((c.x / reach).floor() as i64, (c.y / reach).floor() as i64);
    for (i, c) in at.iter().enumerate() {
        cells.entry(cell(c)).or_default().push(i);
    }
    at.iter()
        .enumerate()
        .map(|(i, c)| {
            let (x, y) = cell(c);
            let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)));
            let mut out: Vec<usize> =
                near.filter_map(|k| cells.get(&k)).flatten().copied().filter(|j| *j != i && gap(c, &at[*j]) <= reach).collect();
            out.sort_unstable();
            out
        })
        .collect()
}

/// Areas that share a corner or an edge (queen contiguity), from each one's vertices, those
/// within `snap` of each other taken as one.
pub fn touching(corners: &[Vec<Coord>], snap: f64) -> Neighbours {
    let key = |c: &Coord| ((c.x / snap).round() as i64, (c.y / snap).round() as i64);
    let mut by: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, cs) in corners.iter().enumerate() {
        for c in cs {
            let e = by.entry(key(c)).or_default();
            if e.last() != Some(&i) {
                e.push(i);
            }
        }
    }
    let mut out: Neighbours = vec![Vec::new(); corners.len()];
    for of in by.values().filter(|v| v.len() > 1) {
        for a in of {
            for b in of {
                if a != b {
                    out[*a].push(*b);
                }
            }
        }
    }
    for n in &mut out {
        n.sort_unstable();
        n.dedup();
    }
    out
}

fn gap(a: &Coord, b: &Coord) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Places in square cells, some two in each, to find the nearest without looking at them all.
struct Grid {
    cells: HashMap<(i64, i64), Vec<usize>>,
    size: f64,
    /// The most cells away anything can be.
    across: i64,
}

impl Grid {
    fn new(at: &[Coord]) -> Grid {
        let (x0, y0, x1, y1) =
            at.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |e, c| (e.0.min(c.x), e.1.min(c.y), e.2.max(c.x), e.3.max(c.y)));
        let (w, h) = ((x1 - x0).max(1e-9), (y1 - y0).max(1e-9));
        let size = (w * h / at.len().max(1) as f64 * 2.0).sqrt().max(w.max(h) / 2000.0);
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, c) in at.iter().enumerate() {
            cells.entry(((c.x / size).floor() as i64, (c.y / size).floor() as i64)).or_default().push(i);
        }
        Grid { cells, size, across: (w.max(h) / size).ceil() as i64 + 1 }
    }

    fn nearest(&self, at: &[Coord], i: usize, k: usize) -> Vec<(usize, f64)> {
        let c = at[i];
        let (x, y) = ((c.x / self.size).floor() as i64, (c.y / self.size).floor() as i64);
        let mut found: Vec<(usize, f64)> = Vec::new();
        for ring in 0..=self.across {
            for dx in -ring..=ring {
                for dy in -ring..=ring {
                    if dx.abs().max(dy.abs()) == ring
                        && let Some(list) = self.cells.get(&(x + dx, y + dy))
                    {
                        found.extend(list.iter().filter(|j| **j != i).map(|j| (*j, gap(&c, &at[*j]))));
                    }
                }
            }
            found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            // Nothing in the next ring can be nearer than this one's edge.
            if found.len() >= k && found.get(k.max(1) - 1).is_some_and(|f| f.1 <= ring as f64 * self.size) {
                break;
            }
        }
        found.truncate(k);
        found
    }
}

/// Moran's I with row-standardised weights.
#[derive(Clone, Copy, Debug)]
pub struct Moran {
    pub i: f64,
    /// What chance would give.
    pub expected: f64,
    pub z: f64,
    pub p: f64,
}

/// Whether near places have like values: I, and its z and p under randomisation.
pub fn moran(v: &[f64], near: &Neighbours) -> Option<Moran> {
    let n = v.len();
    if n < 4 || near.len() != n || near.iter().all(Vec::is_empty) {
        return None;
    }
    let m = mean(v);
    let z: Vec<f64> = v.iter().map(|x| x - m).collect();
    let m2: f64 = z.iter().map(|z| z * z).sum::<f64>();
    if m2 <= 0.0 {
        return None;
    }
    let nf = n as f64;
    let (mut s0, mut num) = (0.0, 0.0);
    let mut into = vec![0.0; n];
    let mut weight: HashMap<(usize, usize), f64> = HashMap::new();
    for i in 0..n {
        if near[i].is_empty() {
            continue;
        }
        let w = 1.0 / near[i].len() as f64;
        for j in &near[i] {
            num += w * z[i] * z[*j];
            into[*j] += w;
            *weight.entry((i.min(*j), i.max(*j))).or_default() += w;
        }
        s0 += 1.0;
    }
    let i = nf / s0 * num / m2;
    let s1: f64 = weight.values().map(|w| w * w).sum();
    let s2: f64 = (0..n).map(|i| (f64::from(u8::from(!near[i].is_empty())) + into[i]).powi(2)).sum();
    let k = nf * z.iter().map(|z| z.powi(4)).sum::<f64>() / (m2 * m2);
    let expected = -1.0 / (nf - 1.0);
    let square = (nf * ((nf * nf - 3.0 * nf + 3.0) * s1 - nf * s2 + 3.0 * s0 * s0)
        - k * ((nf * nf - nf) * s1 - 2.0 * nf * s2 + 6.0 * s0 * s0))
        / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0) * s0 * s0);
    let sd = (square - expected * expected).max(1e-300).sqrt();
    let at = (i - expected) / sd;
    Some(Moran { i, expected, z: at, p: normal_p(at) })
}

/// What a place is among its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {
    HighHigh,
    LowLow,
    HighLow,
    LowHigh,
    NotSignificant,
}

impl Local {
    pub fn label(self) -> &'static str {
        match self {
            Local::HighHigh => "High-High",
            Local::LowLow => "Low-Low",
            Local::HighLow => "High-Low",
            Local::LowHigh => "Low-High",
            Local::NotSignificant => "Not significant",
        }
    }
}

/// Anselin's local Moran: each place's I, pseudo p (999 permutations) and kind at `alpha`.
pub fn local_moran(v: &[f64], near: &Neighbours, alpha: f64) -> Option<Vec<(f64, f64, Local)>> {
    let n = v.len();
    let m = mean(v);
    let s2 = v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (n.max(2) - 1) as f64;
    if n < 5 || near.len() != n || s2 <= 0.0 {
        return None;
    }
    let z: Vec<f64> = v.iter().map(|x| (x - m) / s2.sqrt()).collect();
    let mut dice = Dice(12_345);
    let runs = 999;
    let mut order: Vec<usize> = (0..n - 1).collect();
    Some(
        (0..n)
            .map(|i| {
                let k = near[i].len();
                if k == 0 {
                    return (0.0, 1.0, Local::NotSignificant);
                }
                let lag = near[i].iter().map(|j| z[*j]).sum::<f64>() / k as f64;
                let stat = z[i] * lag;
                let mut more = 0;
                for _ in 0..runs {
                    // k of the others, without putting any back.
                    let mut sum = 0.0;
                    for a in 0..k.min(n - 1) {
                        let b = a + dice.below(n - 1 - a);
                        order.swap(a, b);
                        let j = order[a];
                        sum += z[if j >= i { j + 1 } else { j }];
                    }
                    more += usize::from(z[i] * sum / k as f64 >= stat);
                }
                let p = (more.min(runs - more) + 1) as f64 / (runs + 1) as f64;
                let kind = match (p <= alpha, z[i] > 0.0, lag > 0.0) {
                    (false, _, _) => Local::NotSignificant,
                    (_, true, true) => Local::HighHigh,
                    (_, false, false) => Local::LowLow,
                    (_, true, false) => Local::HighLow,
                    (_, false, true) => Local::LowHigh,
                };
                (stat, p, kind)
            })
            .collect(),
    )
}

/// Getis and Ord's Gi*: each place's z score, itself among its neighbours.
pub fn hot_spots(v: &[f64], near: &Neighbours) -> Option<Vec<f64>> {
    let n = v.len() as f64;
    let m = mean(v);
    let s = (v.iter().map(|x| x * x).sum::<f64>() / n - m * m).max(0.0).sqrt();
    if v.len() < 4 || near.len() != v.len() || s <= 0.0 {
        return None;
    }
    Some(
        near.iter()
            .enumerate()
            .map(|(i, near)| {
                let w = near.len() as f64 + 1.0;
                let sum = v[i] + near.iter().map(|j| v[*j]).sum::<f64>();
                let below = s * ((n * w - w * w) / (n - 1.0)).max(0.0).sqrt();
                if below > 0.0 { (sum - m * w) / below } else { 0.0 }
            })
            .collect(),
    )
}

/// How evenly places lie: the mean distance to the nearest, what chance would give over `area`
/// square metres, their ratio (under 1 clustered, over 1 spread out), z and p.
pub fn clark_evans(at: &[Coord], area: f64) -> Option<(f64, f64, f64, f64, f64)> {
    let n = at.len() as f64;
    if at.len() < 3 || area <= 0.0 {
        return None;
    }
    let grid = Grid::new(at);
    let seen = (0..at.len()).filter_map(|i| grid.nearest(at, i, 1).first().map(|f| f.1)).sum::<f64>() / n;
    let chance = 0.5 / (n / area).sqrt();
    let z = (seen - chance) / (0.261_36 / (n * n / area).sqrt());
    Some((seen, chance, seen / chance, z, normal_p(z)))
}

/// The middle of places and how they spread.
#[derive(Clone, Copy, Debug)]
pub struct Spread {
    pub center: Coord,
    /// The standard distance.
    pub distance: f64,
    /// The standard deviational ellipse: its half axes, longer first, and the longer one's angle
    /// from east, anticlockwise, in radians.
    pub axes: (f64, f64),
    pub angle: f64,
}

/// With weights (all 1 for none).
pub fn spread(at: &[Coord], weight: &[f64]) -> Option<Spread> {
    let w: f64 = weight.iter().sum();
    if at.len() < 3 || w <= 0.0 || weight.len() != at.len() {
        return None;
    }
    let sum = |f: &dyn Fn(&Coord) -> f64| at.iter().zip(weight).map(|(c, w)| f(c) * w).sum::<f64>() / w;
    let center = Coord::new(sum(&|c| c.x), sum(&|c| c.y));
    let xx = sum(&|c| (c.x - center.x).powi(2));
    let yy = sum(&|c| (c.y - center.y).powi(2));
    let xy = sum(&|c| (c.x - center.x) * (c.y - center.y));
    let mid = (xx + yy) / 2.0;
    let off = ((xx - yy) / 2.0).hypot(xy);
    // One standard deviation along each axis, by the root of two that covers some 63 % of a
    // normal scatter, as ArcGIS and CrimeStat draw it.
    let axis = |v: f64| (2.0 * v.max(0.0)).sqrt();
    Some(Spread { center, distance: (xx + yy).sqrt(), axes: (axis(mid + off), axis(mid - off)), angle: 0.5 * (2.0 * xy).atan2(xx - yy) })
}

/// A variogram's model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Spherical,
    Exponential,
    Gaussian,
}

impl Model {
    pub const ALL: [Model; 3] = [Model::Spherical, Model::Exponential, Model::Gaussian];

    pub fn label(self) -> &'static str {
        match self {
            Model::Spherical => "Spherical",
            Model::Exponential => "Exponential",
            Model::Gaussian => "Gaussian",
        }
    }

    /// Nought to one with distance, at its practical range `r`.
    pub fn shape(self, h: f64, r: f64) -> f64 {
        let t = h / r;
        match self {
            Model::Spherical => {
                if t >= 1.0 {
                    1.0
                } else {
                    1.5 * t - 0.5 * t * t * t
                }
            }
            Model::Exponential => 1.0 - (-3.0 * t).exp(),
            Model::Gaussian => 1.0 - (-3.0 * t * t).exp(),
        }
    }
}

/// How difference grows with distance.
#[derive(Clone, Debug)]
pub struct Variogram {
    /// Each lag's mean distance, half the mean square difference, and pairs.
    pub lags: Vec<(f64, f64, usize)>,
    pub model: Model,
    pub nugget: f64,
    pub sill: f64,
    pub range: f64,
}

/// The variogram over twelve lags to half the places' extent, and the model nearest it by
/// Cressie's weights. Over some two thousand places, a sample of them.
pub fn variogram(at: &[Coord], v: &[f64]) -> Option<Variogram> {
    let step = at.len().div_ceil(2000).max(1);
    let keep: Vec<usize> = (0..at.len()).step_by(step).collect();
    let (x0, y0, x1, y1) =
        at.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |e, c| (e.0.min(c.x), e.1.min(c.y), e.2.max(c.x), e.3.max(c.y)));
    let most = (x1 - x0).hypot(y1 - y0) / 2.0;
    if keep.len() < 10 || v.len() != at.len() || most <= 0.0 {
        return None;
    }
    let bins = 12;
    let mut sums = vec![(0.0, 0.0, 0usize); bins];
    for (a, i) in keep.iter().enumerate() {
        for j in keep.iter().skip(a + 1) {
            let h = gap(&at[*i], &at[*j]);
            if h < most {
                let b = &mut sums[((h / most * bins as f64) as usize).min(bins - 1)];
                b.0 += h;
                b.1 += (v[*i] - v[*j]).powi(2) / 2.0;
                b.2 += 1;
            }
        }
    }
    let lags: Vec<(f64, f64, usize)> = sums.into_iter().filter(|s| s.2 > 0).map(|s| (s.0 / s.2 as f64, s.1 / s.2 as f64, s.2)).collect();
    if lags.len() < 4 || lags.iter().all(|l| l.1 <= 0.0) {
        return None;
    }
    let mut best: Option<(f64, Model, f64, f64, f64)> = None;
    for model in Model::ALL {
        for k in 1..=60 {
            let r = most * 1.5 * f64::from(k) / 60.0;
            // With the range held, the nugget and the partial sill are a weighted line.
            let mut weight: Vec<f64> = lags.iter().map(|l| l.2 as f64).collect();
            for _ in 0..3 {
                let (mut s, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for (l, w) in lags.iter().zip(&weight) {
                    let x = model.shape(l.0, r);
                    s += w;
                    sx += w * x;
                    sy += w * l.1;
                    sxx += w * x * x;
                    sxy += w * x * l.1;
                }
                let d = s * sxx - sx * sx;
                let mut partial = if d.abs() > 1e-300 { (s * sxy - sx * sy) / d } else { 0.0 };
                let mut nugget = (sy - partial * sx) / s;
                if nugget < 0.0 {
                    (nugget, partial) = (0.0, sxy / sxx.max(1e-300));
                }
                if partial < 0.0 {
                    (nugget, partial) = (sy / s, 0.0);
                }
                let mut off = 0.0;
                for (l, w) in lags.iter().zip(weight.iter_mut()) {
                    let g = (nugget + partial * model.shape(l.0, r)).max(1e-300);
                    *w = l.2 as f64 / (g * g);
                    off += *w * (l.1 - g).powi(2);
                }
                if best.as_ref().is_none_or(|b| off < b.0) {
                    best = Some((off, model, nugget, nugget + partial, r));
                }
            }
        }
    }
    let (_, model, nugget, sill, range) = best?;
    Some(Variogram { lags, model, nugget, sill, range })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eight by eight cells, high in one corner.
    fn field() -> (Vec<Coord>, Vec<f64>) {
        let at: Vec<Coord> = (0..64).map(|i| Coord::new(f64::from(i % 8) * 100.0, f64::from(i / 8) * 100.0)).collect();
        let v = (0..64).map(|i| f64::from((i * 7) % 5) + if i % 8 < 3 && i / 8 < 3 { 20.0 } else { 0.0 }).collect();
        (at, v)
    }

    #[test]
    fn neighbours_are_found() {
        let (at, _) = field();
        let near = nearest(&at, 4);
        assert_eq!(
            {
                let mut n = near[9].clone();
                n.sort_unstable();
                n
            },
            [1, 8, 10, 17]
        );
        assert_eq!(within(&at, 100.0)[9], [1, 8, 10, 17]);
        assert_eq!(within(&at, 150.0)[0], [1, 8, 9]);
        let square = |x: f64, y: f64| vec![Coord::new(x, y), Coord::new(x + 1.0, y), Coord::new(x + 1.0, y + 1.0), Coord::new(x, y + 1.0)];
        assert_eq!(
            touching(&[square(0.0, 0.0), square(1.0, 0.0), square(2.0, 1.0), square(5.0, 5.0)], 0.01),
            [vec![1], vec![0, 2], vec![1], vec![]]
        );
    }

    /// Against PySAL's esda with the same weights.
    #[test]
    fn autocorrelation_agrees_with_pysal() {
        let (at, v) = field();
        let near = within(&at, 100.0);
        let m = moran(&v, &near).unwrap();
        assert!((m.i - 0.739181838).abs() < 1e-7 && (m.z - 8.256594).abs() < 1e-5, "{m:?}");
        let g = hot_spots(&v, &near).unwrap();
        for (k, want) in [(0, 4.040835), (9, 5.631745), (40, -0.8846788)] {
            assert!((g[k] - want).abs() < 1e-5, "{} for {want}", g[k]);
        }
        let l = local_moran(&v, &near, 0.05).unwrap();
        assert!((l[9].0 - 6.0977413).abs() < 1e-6, "{}", l[9].0);
        assert_eq!((l[9].2, l[9].1), (Local::HighHigh, 0.001));
        assert_eq!(l[0].2, Local::HighHigh);
    }

    #[test]
    fn places_spread_and_differ() {
        let (at, v) = field();
        // A lattice is as spread out as it can be: twice chance (less its edge).
        let (seen, _, ratio, z, _) = clark_evans(&at, 640_000.0).unwrap();
        assert!((seen - 100.0).abs() < 1e-9 && (ratio - 2.0).abs() < 1e-9 && z > 10.0);
        let line: Vec<Coord> = (0..11).map(|i| Coord::new(f64::from(i), f64::from(i))).collect();
        let s = spread(&line, &[1.0; 11]).unwrap();
        assert!((s.angle - std::f64::consts::FRAC_PI_4).abs() < 1e-9 && s.axes.1 < 1e-6 && (s.center.x - 5.0).abs() < 1e-9);
        let g = variogram(&at, &v).unwrap();
        assert!(g.lags.first().unwrap().1 < g.lags.last().unwrap().1 && g.range > 100.0 && g.sill > g.nugget, "{g:?}");
    }
}
