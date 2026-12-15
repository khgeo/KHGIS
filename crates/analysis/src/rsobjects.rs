//! Object-based image analysis and more for LEE RS Lab in KHGIS: three segmentations beside SLIC
//! (graph-based, marker-controlled watershed and multiresolution region merging), each object's
//! features (spread, area, shape), segments traced as polygons, change vector analysis and linear
//! spectral unmixing.
//!
//! Published methods, implemented here from their papers: Felzenszwalb & Huttenlocher (2004),
//! *Efficient Graph-Based Image Segmentation*, IJCV 59(2); Meyer (1994), *Topographic distance and
//! watershed lines*, Signal Processing 38; Baatz & Schäpe (2000), *Multiresolution Segmentation:
//! an optimization approach for high quality multi-scale image segmentation*; Malila (1980),
//! *Change Vector Analysis: An Approach for Detecting Forest Changes with Landsat*; Ren & Chang
//! (2003), *Automatic spectral target recognition in hyperspectral imagery* (ATGP endmembers);
//! Heinz & Chang (2001), *Fully constrained least squares linear spectral mixture analysis*.

#![expect(clippy::needless_range_loop, reason = "matrix arithmetic reads clearest by index")]

use std::collections::{HashMap, VecDeque};

use rustgis_data::raster::Raster;

use crate::rasterops::{NODATA, new_band};
use crate::rslab::{Segments, bands_of, finish_segments, invert, pixel_into};

/// The image's bands, each scaled by its spread (z-scores from a sample), so bands of different
/// ranges count alike.
struct Scaled<'a> {
    r: &'a Raster,
    data: Vec<&'a [f32]>,
    mean: Vec<f64>,
    spread: Vec<f64>,
}

impl<'a> Scaled<'a> {
    fn new(r: &'a Raster, bands: &[usize]) -> Result<Scaled<'a>, String> {
        let data = bands_of(r, bands)?;
        let n = r.width as usize * r.height as usize;
        let d = data.len();
        let (mut sum, mut sq, mut taken) = (vec![0.0f64; d], vec![0.0f64; d], 0usize);
        let mut buf = Vec::with_capacity(d);
        for i in (0..n).step_by((n / 50_000).max(1)) {
            if pixel_into(r, &data, i, &mut buf) {
                for (k, v) in buf.iter().enumerate() {
                    sum[k] += v;
                    sq[k] += v * v;
                }
                taken += 1;
            }
        }
        if taken == 0 {
            return Err("the image has no valid pixels".into());
        }
        let mean: Vec<f64> = sum.iter().map(|s| s / taken as f64).collect();
        let spread = sq.iter().zip(&mean).map(|(q, m)| (q / taken as f64 - m * m).max(0.0).sqrt().max(1e-9)).collect();
        Ok(Scaled { r, data, mean, spread })
    }

    /// Pixel `i`'s scaled values into `out`: false where any band has no data.
    fn at(&self, i: usize, out: &mut Vec<f64>) -> bool {
        if !pixel_into(self.r, &self.data, i, out) {
            return false;
        }
        for (k, v) in out.iter_mut().enumerate() {
            *v = (*v - self.mean[k]) / self.spread[k];
        }
        true
    }
}

fn pixels(r: &Raster) -> Result<(usize, usize, usize), String> {
    let (w, h) = (r.width as usize, r.height as usize);
    let n = w.checked_mul(h).ok_or("the image is too large")?;
    if n >= (u32::MAX / 2) as usize {
        return Err("the image is too large to segment: resample it first".into());
    }
    Ok((w, h, n))
}

fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while let Some(&p) = parent.get(i as usize) {
        if p == i {
            break;
        }
        let gp = parent.get(p as usize).copied().unwrap_or(p);
        if let Some(slot) = parent.get_mut(i as usize) {
            *slot = gp;
        }
        i = gp;
    }
    i
}

/// Graph-based segmentation (Felzenszwalb & Huttenlocher 2004): neighbouring pixels joined, the
/// most alike first, while the difference between two segments is no more than within either
/// (plus `scale` / 100 over its size: higher, larger segments). Segments under `min_size` pixels
/// are joined to their most alike neighbour. Segments follow the land's own shapes, large over
/// even ground and small where it is busy.
pub fn felzenszwalb(r: &Raster, bands: &[usize], scale: f64, min_size: usize) -> Result<Segments, String> {
    let sc = Scaled::new(r, bands)?;
    let (w, h, n) = pixels(r)?;
    let k = (scale.clamp(1.0, 100_000.0) / 100.0) as f32;
    let mut valid = new_band(w, h, false)?;
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for (i, v) in valid.iter_mut().enumerate() {
        *v = sc.at(i, &mut a);
    }
    // Edges to the right (even) and below (odd), with the pixels' difference.
    let mut edges: Vec<(f32, u32)> = Vec::new();
    edges.try_reserve(n.saturating_mul(2)).map_err(|_| "not enough memory for the image's edges")?;
    for i in 0..n {
        if i.is_multiple_of((w * 256).max(1)) {
            crate::control::check()?;
        }
        if !valid[i] || !sc.at(i, &mut a) {
            continue;
        }
        let (x, y) = (i % w, i / w);
        for (j, dir) in [((x + 1 < w).then_some(i + 1), 0u32), ((y + 1 < h).then_some(i + w), 1u32)] {
            if let Some(j) = j
                && valid[j]
                && sc.at(j, &mut b)
            {
                let d: f64 = a.iter().zip(&b).map(|(p, q)| (p - q) * (p - q)).sum();
                edges.push((d.sqrt() as f32, i as u32 * 2 + dir));
            }
        }
    }
    crate::control::check()?;
    edges.sort_unstable_by(|p, q| p.0.total_cmp(&q.0));
    let mut parent: Vec<u32> = (0..n as u32).collect();
    let mut size: Vec<u32> = new_band(w, h, 1u32)?;
    let mut limit: Vec<f32> = new_band(w, h, k)?;
    let ends = |e: u32| {
        let i = (e / 2) as usize;
        (i, if e.is_multiple_of(2) { i + 1 } else { i + w })
    };
    for (c, (wt, e)) in edges.iter().enumerate() {
        if c.is_multiple_of(1_000_000) {
            crate::control::check()?;
        }
        let (i, j) = ends(*e);
        let (p, q) = (find(&mut parent, i as u32), find(&mut parent, j as u32));
        if p == q {
            continue;
        }
        let (lp, lq) = (limit.get(p as usize).copied().unwrap_or(0.0), limit.get(q as usize).copied().unwrap_or(0.0));
        if *wt <= lp && *wt <= lq {
            let (big, small) = if size[p as usize] >= size[q as usize] { (p, q) } else { (q, p) };
            parent[small as usize] = big;
            size[big as usize] += size[small as usize];
            limit[big as usize] = wt + k / size[big as usize] as f32;
        }
    }
    // Too small: joined along their most alike edge.
    let min_size = min_size.max(1) as u32;
    for (_, e) in &edges {
        let (i, j) = ends(*e);
        let (p, q) = (find(&mut parent, i as u32), find(&mut parent, j as u32));
        if p != q && (size[p as usize] < min_size || size[q as usize] < min_size) {
            let (big, small) = if size[p as usize] >= size[q as usize] { (p, q) } else { (q, p) };
            parent[small as usize] = big;
            size[big as usize] += size[small as usize];
        }
    }
    drop(edges);
    let mut labels: Vec<u32> = new_band(w, h, u32::MAX)?;
    for i in 0..n {
        if valid[i] {
            labels[i] = find(&mut parent, i as u32);
        }
    }
    finish_segments(r, &sc.data, &labels, 1)
}

/// Each pixel's gradient (how fast the scaled bands change there), smoothed over 3 × 3 and put in
/// 4,096 levels; `None` where the image has no data.
fn gradient_levels(sc: &Scaled, w: usize, h: usize) -> Result<Vec<u16>, String> {
    const NONE: u16 = u16::MAX;
    let n = w * h;
    let mut g: Vec<f32> = new_band(w, h, -1.0)?;
    let (mut c, mut p, mut q) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..n {
        if i.is_multiple_of((w * 256).max(1)) {
            crate::control::check()?;
        }
        if !sc.at(i, &mut c) {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let mut sum = 0.0;
        for (a, b) in [
            (if x > 0 { i - 1 } else { i }, if x + 1 < w { i + 1 } else { i }),
            (if y > 0 { i - w } else { i }, if y + 1 < h { i + w } else { i }),
        ] {
            let pa = if sc.at(a, &mut p) { &p } else { &c };
            let pb = if sc.at(b, &mut q) { &q } else { &c };
            sum += pa.iter().zip(pb.iter()).map(|(u, v)| (u - v) * (u - v)).sum::<f64>();
        }
        g[i] = (sum.sqrt() / 2.0) as f32;
    }
    // 3 × 3 mean over the valid pixels.
    let mut s: Vec<f32> = new_band(w, h, -1.0)?;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if g[i] < 0.0 {
                continue;
            }
            let (mut t, mut k) = (0.0f32, 0.0f32);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    let v = g[yy * w + xx];
                    if v >= 0.0 {
                        t += v;
                        k += 1.0;
                    }
                }
            }
            s[i] = t / k.max(1.0);
        }
    }
    drop(g);
    // Levels up to the 99th percentile (a few strong edges don't squash the rest).
    let mut sample: Vec<f32> = s.iter().step_by((n / 100_000).max(1)).copied().filter(|v| *v >= 0.0).collect();
    sample.sort_unstable_by(f32::total_cmp);
    let top = sample.get(sample.len() * 99 / 100).copied().unwrap_or(1.0).max(1e-6);
    Ok(s.iter().map(|v| if *v < 0.0 { NONE } else { ((v / top).min(1.0) * 4095.0) as u16 }).collect())
}

/// The least of each pixel's (2 `radius` + 1)² window (rows then columns).
fn window_min(v: &[u16], w: usize, h: usize, radius: usize) -> Result<Vec<u16>, String> {
    let mut rows: Vec<u16> = new_band(w, h, u16::MAX)?;
    for y in 0..h {
        for x in 0..w {
            let line = &v[y * w + x.saturating_sub(radius)..y * w + (x + radius + 1).min(w)];
            rows[y * w + x] = line.iter().copied().min().unwrap_or(u16::MAX);
        }
    }
    let mut out: Vec<u16> = new_band(w, h, u16::MAX)?;
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = (y.saturating_sub(radius)..(y + radius + 1).min(h)).map(|yy| rows[yy * w + x]).min().unwrap_or(u16::MAX);
        }
    }
    Ok(out)
}

/// Marker-controlled watershed (Meyer 1994): the image's gradient is a relief; markers are its
/// lowest places within `spacing` pixels of one another, and each floods outwards, the lowest
/// first, until it meets another's water at the ridges (the edges). Good for tree crowns,
/// buildings and fields that stand out from their surroundings.
pub fn watershed(r: &Raster, bands: &[usize], spacing: usize) -> Result<Segments, String> {
    const NONE: u16 = u16::MAX;
    let sc = Scaled::new(r, bands)?;
    let (w, h, n) = pixels(r)?;
    let spacing = spacing.clamp(2, 500);
    let q = gradient_levels(&sc, w, h)?;
    crate::control::check()?;
    let low = window_min(&q, w, h, spacing / 2)?;
    // Markers: connected pixels at their window's lowest, a marker kept within its spacing's cell
    // of a grid: a flat stretch (the gradient at its lowest over many fields, as on a dry
    // season's image) gives a marker a cell, not one for the whole stretch.
    let cell_of = |i: usize| ((i % w) / spacing, (i / w) / spacing);
    let mut labels: Vec<u32> = new_band(w, h, u32::MAX)?;
    let mut next = 0u32;
    let mut stack = Vec::new();
    let around = |i: usize| {
        let (x, y) = (i % w, i / w);
        [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)]
    };
    let marker = |i: usize| q[i] != NONE && q[i] == low[i];
    for s in 0..n {
        if labels[s] != u32::MAX || !marker(s) {
            continue;
        }
        labels[s] = next;
        stack.push(s);
        while let Some(i) = stack.pop() {
            for j in around(i).into_iter().flatten() {
                if labels[j] == u32::MAX && marker(j) && cell_of(j) == cell_of(s) {
                    labels[j] = next;
                    stack.push(j);
                }
            }
        }
        next += 1;
    }
    drop(low);
    // Flooding from the markers, a level at a time.
    // First in, first out within a level: water meets at the ridge between two markers.
    let mut queue: Vec<VecDeque<(u32, u32)>> = vec![VecDeque::new(); 4096];
    for i in 0..n {
        if labels[i] != u32::MAX {
            for j in around(i).into_iter().flatten() {
                if labels[j] == u32::MAX && q[j] != NONE {
                    queue[q[j] as usize].push_back((j as u32, labels[i]));
                }
            }
        }
    }
    let mut level = 0usize;
    let mut done = 0usize;
    while level < queue.len() {
        let Some((i, l)) = queue[level].pop_front() else {
            level += 1;
            continue;
        };
        let i = i as usize;
        if labels[i] != u32::MAX {
            continue;
        }
        labels[i] = l;
        done += 1;
        if done.is_multiple_of(1_000_000) {
            crate::control::check()?;
        }
        for j in around(i).into_iter().flatten() {
            if labels[j] == u32::MAX && q[j] != NONE {
                let at = (q[j] as usize).max(level);
                queue[at].push_back((j as u32, l));
            }
        }
    }
    finish_segments(r, &sc.data, &labels, (spacing * spacing / 8).max(1))
}

/// A region's sums for multiresolution merging.
#[derive(Clone)]
struct Region {
    n: f64,
    sum: Vec<f64>,
    sq: Vec<f64>,
    perimeter: f64,
    bbox: (u32, u32, u32, u32),
    near: Vec<(u32, u32)>,
    alive: bool,
}

impl Region {
    fn spread(&self, k: usize) -> f64 {
        let m = self.sum[k] / self.n;
        (self.sq[k] / self.n - m * m).max(0.0).sqrt()
    }
    fn box_perimeter(b: (u32, u32, u32, u32)) -> f64 {
        2.0 * (f64::from(b.2 - b.0 + 1) + f64::from(b.3 - b.1 + 1))
    }
}

/// Multiresolution segmentation (Baatz & Schäpe 2000, eCognition's): small objects merged in
/// pairs, each with the neighbour it fits best, while the merge adds less heterogeneity than
/// `scale`² (higher scale: larger objects). Heterogeneity is colour (the bands' spread, scaled)
/// and, by `shape` (0 to 0.9), shape: half compactness, half smoothness.
pub fn multiresolution(r: &Raster, bands: &[usize], scale: f64, shape: f64) -> Result<Segments, String> {
    let (w, h, _) = pixels(r)?;
    let start = felzenszwalb(r, bands, 5.0, 4)?;
    let sc = Scaled::new(r, bands)?;
    let d = sc.data.len();
    let shape = shape.clamp(0.0, 0.9);
    let limit = scale.clamp(1.0, 10_000.0).powi(2);
    let count = start.count;
    let mut regs: Vec<Region> = (0..count)
        .map(|_| Region {
            n: 0.0,
            sum: vec![0.0; d],
            sq: vec![0.0; d],
            perimeter: 0.0,
            bbox: (u32::MAX, u32::MAX, 0, 0),
            near: Vec::new(),
            alive: true,
        })
        .collect();
    let id = |v: f32| if v >= 1.0 && v != NODATA { Some(v as usize - 1) } else { None };
    let mut shared: HashMap<(u32, u32), u32> = HashMap::new();
    let mut px = Vec::with_capacity(d);
    for (i, l) in start.labels.iter().enumerate() {
        let Some(a) = id(*l) else { continue };
        let (x, y) = (i % w, i / w);
        if let Some(g) = regs.get_mut(a) {
            if sc.at(i, &mut px) {
                // Colour counted in tenths of a standard deviation, like 8-bit values.
                for k in 0..d {
                    let v = px[k] * 10.0;
                    g.sum[k] += v;
                    g.sq[k] += v * v;
                }
            }
            g.n += 1.0;
            g.bbox = (g.bbox.0.min(x as u32), g.bbox.1.min(y as u32), g.bbox.2.max(x as u32), g.bbox.3.max(y as u32));
        }
        for (j, inside) in [(i + 1, x + 1 < w), (i + w, y + 1 < h)] {
            let other = if inside { start.labels.get(j).copied().and_then(id) } else { None };
            if other != Some(a) {
                if let Some(g) = regs.get_mut(a) {
                    g.perimeter += 1.0;
                }
                if let Some(b) = other {
                    if let Some(g) = regs.get_mut(b) {
                        g.perimeter += 1.0;
                    }
                    let key = (a.min(b) as u32, a.max(b) as u32);
                    *shared.entry(key).or_insert(0) += 1;
                }
            }
        }
        if (x == 0 || y == 0)
            && let Some(g) = regs.get_mut(a)
        {
            g.perimeter += f64::from(u8::from(x == 0) + u8::from(y == 0));
        }
    }
    for ((a, b), len) in shared {
        if let Some(g) = regs.get_mut(a as usize) {
            g.near.push((b, len));
        }
        if let Some(g) = regs.get_mut(b as usize) {
            g.near.push((a, len));
        }
    }
    let cost = |regs: &[Region], a: usize, b: usize, len: u32| -> f64 {
        let (p, q) = (&regs[a], &regs[b]);
        let n = p.n + q.n;
        let mut colour = 0.0;
        for k in 0..d {
            let m = (p.sum[k] + q.sum[k]) / n;
            let s = ((p.sq[k] + q.sq[k]) / n - m * m).max(0.0).sqrt();
            colour += n * s - (p.n * p.spread(k) + q.n * q.spread(k));
        }
        colour /= d.max(1) as f64;
        let l = p.perimeter + q.perimeter - 2.0 * f64::from(len);
        let bb = (p.bbox.0.min(q.bbox.0), p.bbox.1.min(q.bbox.1), p.bbox.2.max(q.bbox.2), p.bbox.3.max(q.bbox.3));
        let compact = n * l / n.sqrt() - (p.n * p.perimeter / p.n.sqrt() + q.n * q.perimeter / q.n.sqrt());
        let smooth = n * l / Region::box_perimeter(bb)
            - (p.n * p.perimeter / Region::box_perimeter(p.bbox) + q.n * q.perimeter / Region::box_perimeter(q.bbox));
        (1.0 - shape) * colour + shape * (0.5 * compact + 0.5 * smooth)
    };
    let best = |regs: &[Region], a: usize| -> Option<(usize, f64)> {
        regs[a]
            .near
            .iter()
            .filter(|(b, _)| regs.get(*b as usize).is_some_and(|g| g.alive))
            .map(|(b, len)| (*b as usize, cost(regs, a, *b as usize, *len)))
            .min_by(|x, y| x.1.total_cmp(&y.1))
    };
    let mut into: Vec<u32> = (0..count as u32).collect();
    crate::control::begin(100);
    for pass in 0..100 {
        crate::control::check()?;
        crate::control::reached(pass);
        let mut merged = 0usize;
        for a in 0..count {
            if !regs[a].alive {
                continue;
            }
            let Some((b, f)) = best(&regs, a) else { continue };
            if f >= limit || best(&regs, b).map(|x| x.0) != Some(a) {
                continue;
            }
            // b takes a in.
            let pa = regs[a].clone();
            regs[a].alive = false;
            regs[a].near.clear();
            let len = pa.near.iter().find(|x| x.0 as usize == b).map_or(0, |x| x.1);
            {
                let g = &mut regs[b];
                g.n += pa.n;
                for k in 0..d {
                    g.sum[k] += pa.sum[k];
                    g.sq[k] += pa.sq[k];
                }
                g.perimeter = g.perimeter + pa.perimeter - 2.0 * f64::from(len);
                g.bbox = (g.bbox.0.min(pa.bbox.0), g.bbox.1.min(pa.bbox.1), g.bbox.2.max(pa.bbox.2), g.bbox.3.max(pa.bbox.3));
                g.near.retain(|x| x.0 as usize != a);
            }
            for (c, l) in pa.near {
                let c = c as usize;
                if c == b {
                    continue;
                }
                if let Some(g) = regs.get_mut(c) {
                    g.near.retain(|x| x.0 as usize != a);
                    match g.near.iter_mut().find(|x| x.0 as usize == b) {
                        Some(x) => x.1 += l,
                        None => g.near.push((b as u32, l)),
                    }
                }
                let g = &mut regs[b];
                match g.near.iter_mut().find(|x| x.0 as usize == c) {
                    Some(x) => x.1 += l,
                    None => g.near.push((c as u32, l)),
                }
            }
            into[a] = b as u32;
            merged += 1;
        }
        if merged == 0 {
            break;
        }
    }
    crate::control::finish();
    let mut labels: Vec<u32> = new_band(w, h, u32::MAX)?;
    for (i, l) in start.labels.iter().enumerate() {
        if let Some(a) = id(*l) {
            labels[i] = find(&mut into, a as u32);
        }
    }
    finish_segments(r, &sc.data, &labels, 1)
}

/// Each object's features, as bands over the image (each pixel its segment's): every band's
/// mean and standard deviation, the area in hectares, the shape index (perimeter over that of a
/// square of its area: 1 square, higher more ragged) and the elongation (long axis over short).
pub fn object_features(r: &Raster, bands: &[usize], seg: &Segments) -> Result<Vec<(String, Vec<f32>)>, String> {
    let data = bands_of(r, bands)?;
    let (w, h) = (r.width as usize, r.height as usize);
    let d = data.len();
    let m = seg.count + 1;
    let mut n = vec![0.0f64; m];
    let mut sq = vec![vec![0.0f64; d]; m];
    let mut sum = vec![vec![0.0f64; d]; m];
    let mut edge = vec![0.0f64; m];
    // Sums of x, y, x², y², xy for the elongation.
    let mut mo = vec![[0.0f64; 5]; m];
    let id = |v: f32| if v >= 1.0 && v != NODATA { Some(v as usize) } else { None };
    let mut buf = Vec::with_capacity(d);
    for (i, l) in seg.labels.iter().enumerate() {
        let Some(s) = id(*l).filter(|s| *s < m) else { continue };
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        n[s] += 1.0;
        mo[s] = [mo[s][0] + x, mo[s][1] + y, mo[s][2] + x * x, mo[s][3] + y * y, mo[s][4] + x * y];
        if pixel_into(r, &data, i, &mut buf) {
            for k in 0..d {
                sum[s][k] += buf[k];
                sq[s][k] += buf[k] * buf[k];
            }
        }
        let (c, rr) = (i % w, i / w);
        for (j, inside) in [(i.wrapping_sub(1), c > 0), (i + 1, c + 1 < w), (i.wrapping_sub(w), rr > 0), (i + w, rr + 1 < h)] {
            if !inside || seg.labels.get(j).copied().and_then(id) != Some(s) {
                edge[s] += 1.0;
            }
        }
    }
    let ha = crate::rslab::pixel_hectares(r);
    let per = |f: &dyn Fn(usize) -> f64| -> Result<Vec<f32>, String> {
        let mut band = new_band(w, h, NODATA)?;
        for (v, l) in band.iter_mut().zip(&seg.labels) {
            if let Some(s) = id(*l).filter(|s| *s < m && n[*s] > 0.0) {
                *v = f(s) as f32;
            }
        }
        Ok(band)
    };
    let name = |b: usize| r.bands.get(b).map(|x| x.name.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| format!("Band {}", b + 1));
    let mut out = Vec::new();
    for (k, b) in bands.iter().enumerate() {
        out.push((format!("{} mean", name(*b)), per(&|s| sum[s][k] / n[s])?));
    }
    for (k, b) in bands.iter().enumerate() {
        out.push((format!("{} std dev", name(*b)), per(&|s| (sq[s][k] / n[s] - (sum[s][k] / n[s]).powi(2)).max(0.0).sqrt())?));
    }
    out.push(("Area (ha)".into(), per(&|s| n[s] * ha)?));
    out.push(("Shape index".into(), per(&|s| edge[s] / (4.0 * n[s].sqrt()))?));
    out.push((
        "Elongation".into(),
        per(&|s| {
            let k = n[s];
            let (mx, my) = (mo[s][0] / k, mo[s][1] / k);
            // Each pixel a unit square: 1/12 added to the spreads.
            let (a, c, b) = (mo[s][2] / k - mx * mx + 1.0 / 12.0, mo[s][3] / k - my * my + 1.0 / 12.0, mo[s][4] / k - mx * my);
            let t = ((a - c).powi(2) / 4.0 + b * b).sqrt();
            let (l1, l2) = ((a + c) / 2.0 + t, ((a + c) / 2.0 - t).max(1e-9));
            (l1 / l2).sqrt()
        })?,
    ));
    Ok(out)
}

/// A polygon's rings of pixel corners, the first its outside and the others its holes.
pub type Polygon = Vec<Vec<(f64, f64)>>;

/// The outlines of each value's regions in a raster of segment (or class) numbers, `w` across:
/// (value, polygon) with the polygon's rings of pixel corners (column, row), the first its
/// outside and the others its holes. Neighbouring regions share their edges exactly.
pub fn trace_values(values: &[f32], w: usize, h: usize) -> Vec<(f32, Polygon)> {
    let at = |c: i64, r: i64| -> Option<u32> {
        if c < 0 || r < 0 || c as usize >= w || r as usize >= h {
            return None;
        }
        values.get(r as usize * w + c as usize).copied().filter(|v| v.is_finite() && *v != NODATA).map(f32::to_bits)
    };
    // Each region's edges, clockwise round its cells, keyed by where they start and the value.
    let mut from: HashMap<(i64, i64, u32), Vec<(i64, i64)>> = HashMap::new();
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            let Some(v) = at(c, r) else { continue };
            if at(c, r - 1) != Some(v) {
                from.entry((c, r, v)).or_default().push((c + 1, r));
            }
            if at(c + 1, r) != Some(v) {
                from.entry((c + 1, r, v)).or_default().push((c + 1, r + 1));
            }
            if at(c, r + 1) != Some(v) {
                from.entry((c + 1, r + 1, v)).or_default().push((c, r + 1));
            }
            if at(c - 1, r) != Some(v) {
                from.entry((c, r + 1, v)).or_default().push((c, r));
            }
        }
    }
    let mut starts: Vec<(i64, i64, u32)> = from.keys().copied().collect();
    starts.sort_unstable();
    let mut rings: HashMap<u32, Vec<Vec<(f64, f64)>>> = HashMap::new();
    for s0 in starts {
        let v = s0.2;
        while let Some(first) = from.get_mut(&s0).and_then(Vec::pop) {
            let start = (s0.0, s0.1);
            let mut ring = vec![start];
            let (mut prev, mut cur) = (start, first);
            while cur != start {
                ring.push(cur);
                let dir = (cur.0 - prev.0, cur.1 - prev.1);
                let Some(nexts) = from.get_mut(&(cur.0, cur.1, v)) else { break };
                if nexts.is_empty() {
                    break;
                }
                let right = (-dir.1, dir.0);
                let k = nexts.iter().position(|n| (n.0 - cur.0, n.1 - cur.1) == right).unwrap_or(0);
                let n = nexts.swap_remove(k);
                prev = cur;
                cur = n;
            }
            if ring.len() < 4 {
                continue;
            }
            let len = ring.len();
            let mut out: Vec<(f64, f64)> = (0..len)
                .filter(|i| {
                    let (a, b, c) = (ring[(i + len - 1) % len], ring[*i], ring[(i + 1) % len]);
                    (b.0 - a.0) * (c.1 - b.1) != (b.1 - a.1) * (c.0 - b.0)
                })
                .map(|i| (ring[i].0 as f64, ring[i].1 as f64))
                .collect();
            if let Some(f) = out.first().copied() {
                out.push(f);
            }
            if out.len() >= 4 {
                rings.entry(v).or_default().push(out);
            }
        }
    }
    let area = |ring: &[(f64, f64)]| ring.windows(2).map(|p| p[0].0 * p[1].1 - p[1].0 * p[0].1).sum::<f64>() / 2.0;
    let inside = |pt: (f64, f64), ring: &[(f64, f64)]| {
        let mut hit = false;
        for k in 0..ring.len().saturating_sub(1) {
            let (a, b) = (ring[k], ring[k + 1]);
            if (a.1 > pt.1) != (b.1 > pt.1) && pt.0 < (b.0 - a.0) * (pt.1 - a.1) / (b.1 - a.1) + a.0 {
                hit = !hit;
            }
        }
        hit
    };
    let mut keys: Vec<u32> = rings.keys().copied().collect();
    keys.sort_unstable_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)));
    let mut out = Vec::new();
    for v in keys {
        let Some(list) = rings.remove(&v) else { continue };
        let (outer, holes): (Vec<_>, Vec<_>) = list.into_iter().partition(|r| area(r) > 0.0);
        let mut polys: Vec<Vec<Vec<(f64, f64)>>> = outer.into_iter().map(|o| vec![o]).collect();
        for hole in holes {
            let (a, b) = (hole[0], hole[1]);
            let probe = ((a.0 + b.0) / 2.0 + (b.1 - a.1) * 0.25, (a.1 + b.1) / 2.0 - (b.0 - a.0) * 0.25);
            let owner = polys
                .iter()
                .enumerate()
                .filter(|(_, p)| inside(probe, &p[0]))
                .min_by(|x, y| area(&x.1[0]).total_cmp(&area(&y.1[0])))
                .map(|(i, _)| i);
            if let Some(i) = owner {
                polys[i].push(hole);
            }
        }
        out.extend(polys.into_iter().map(|p| (f32::from_bits(v), p)));
    }
    out
}

/// Change vector analysis (Malila 1980) of two dates' bands on one grid (no-data as
/// [`NODATA`]): each pixel's change magnitude (the length of its change in all bands), direction
/// (the angle of the change in the first two bands, degrees from the first band's axis) and
/// sector (1 + which bands rose, as bits: band 1 is 1, band 2 is 2, …), and the change map:
/// the sector where the magnitude is over the mean + `k` standard deviations, 0 elsewhere.
pub struct ChangeVector {
    pub magnitude: Vec<f32>,
    pub direction: Vec<f32>,
    pub change: Vec<f32>,
    pub threshold: f64,
    pub changed: usize,
}

pub fn change_vector(before: &[Vec<f32>], after: &[Vec<f32>], k: f64) -> Result<ChangeVector, String> {
    let d = before.len().min(after.len());
    if d == 0 {
        return Err("give at least one band of each date".into());
    }
    let n = before[0].len();
    let ok = |v: f32| v.is_finite() && v != NODATA;
    let mut magnitude = vec![NODATA; n];
    let mut direction = vec![NODATA; n];
    let mut sector = vec![0u32; n];
    let (mut s, mut s2, mut c) = (0.0f64, 0.0f64, 0usize);
    for i in 0..n {
        if i.is_multiple_of(1_000_000) {
            crate::control::check()?;
        }
        let mut sum = 0.0f64;
        let mut code = 0u32;
        let mut delta = [0.0f64; 2];
        let mut valid = true;
        for b in 0..d {
            let (x, y) = (before[b].get(i).copied().unwrap_or(NODATA), after[b].get(i).copied().unwrap_or(NODATA));
            if !ok(x) || !ok(y) {
                valid = false;
                break;
            }
            let dv = f64::from(y) - f64::from(x);
            sum += dv * dv;
            if dv > 0.0 && b < 16 {
                code |= 1 << b;
            }
            if b < 2 {
                delta[b] = dv;
            }
        }
        if !valid {
            continue;
        }
        let m = sum.sqrt();
        magnitude[i] = m as f32;
        direction[i] = (delta[1].atan2(delta[0]).to_degrees().rem_euclid(360.0)) as f32;
        sector[i] = code + 1;
        s += m;
        s2 += m * m;
        c += 1;
    }
    if c == 0 {
        return Err("the two dates don't overlap with data".into());
    }
    let mean = s / c as f64;
    let sd = (s2 / c as f64 - mean * mean).max(0.0).sqrt();
    let threshold = mean + k * sd;
    let mut changed = 0usize;
    let change = magnitude
        .iter()
        .zip(&sector)
        .map(|(m, code)| {
            if *m == NODATA {
                NODATA
            } else if f64::from(*m) > threshold {
                changed += 1;
                *code as f32
            } else {
                0.0
            }
        })
        .collect();
    Ok(ChangeVector { magnitude, direction, change, threshold, changed })
}

/// `count` endmembers found in the image by the automatic target generation process (ATGP, Ren
/// & Chang 2003): the brightest pixel, then each time the pixel farthest from the space the ones
/// found so far span. At most as many as there are bands.
pub fn endmembers(r: &Raster, bands: &[usize], count: usize) -> Result<Vec<Vec<f64>>, String> {
    let data = bands_of(r, bands)?;
    let d = data.len();
    if count < 2 || count > d {
        return Err(format!("give 2 to {d} endmembers (no more than the bands)"));
    }
    let n = r.width as usize * r.height as usize;
    let mut buf = Vec::with_capacity(d);
    let mut sample: Vec<Vec<f64>> = Vec::new();
    for i in (0..n).step_by((n / 100_000).max(1)) {
        if pixel_into(r, &data, i, &mut buf) {
            sample.push(buf.clone());
        }
    }
    if sample.len() < count {
        return Err("the image has too few valid pixels".into());
    }
    let mut basis: Vec<Vec<f64>> = Vec::new();
    let mut found: Vec<Vec<f64>> = Vec::new();
    for _ in 0..count {
        let rest = |p: &[f64]| -> Vec<f64> {
            let mut v = p.to_vec();
            for q in &basis {
                let dot: f64 = v.iter().zip(q).map(|(a, b)| a * b).sum();
                for (a, b) in v.iter_mut().zip(q) {
                    *a -= dot * b;
                }
            }
            v
        };
        let Some(best) = sample.iter().max_by(|a, b| {
            let (x, y) = (rest(a), rest(b));
            x.iter().map(|v| v * v).sum::<f64>().total_cmp(&y.iter().map(|v| v * v).sum::<f64>())
        }) else {
            break;
        };
        let v = rest(best);
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm < 1e-12 {
            break;
        }
        basis.push(v.iter().map(|x| x / norm).collect());
        found.push(best.clone());
    }
    if found.len() < count {
        return Err(format!("found only {} distinct endmembers", found.len()));
    }
    Ok(found)
}

/// Fractions of `ems` (each a spectrum over the bands) that sum to one and are none negative,
/// fitting `x` least squares: endmembers that would go negative are dropped and the rest fitted
/// again (Heinz & Chang 2001, by elimination).
fn fractions(ems: &[Vec<f64>], x: &[f64], out: &mut Vec<f64>) {
    let p = ems.len();
    let mut keep: Vec<usize> = (0..p).collect();
    out.clear();
    out.resize(p, 0.0);
    loop {
        let q = keep.len();
        if q == 1 {
            out.iter_mut().for_each(|v| *v = 0.0);
            out[keep[0]] = 1.0;
            return;
        }
        let g: Vec<Vec<f64>> =
            keep.iter().map(|a| keep.iter().map(|b| ems[*a].iter().zip(&ems[*b]).map(|(u, v)| u * v).sum()).collect()).collect();
        let (inv, _) = invert(&g);
        let mx: Vec<f64> = keep.iter().map(|a| ems[*a].iter().zip(x).map(|(u, v)| u * v).sum()).collect();
        let ls: Vec<f64> = (0..q).map(|i| (0..q).map(|j| inv[i][j] * mx[j]).sum()).collect();
        let g1: Vec<f64> = (0..q).map(|i| (0..q).map(|j| inv[i][j]).sum()).collect();
        let denom: f64 = g1.iter().sum();
        let lambda = if denom.abs() > 1e-300 { (1.0 - ls.iter().sum::<f64>()) / denom } else { 0.0 };
        let a: Vec<f64> = (0..q).map(|i| ls[i] + lambda * g1[i]).collect();
        let worst = (0..q).filter(|i| a[*i] < 0.0).min_by(|i, j| a[*i].total_cmp(&a[*j]));
        match worst {
            Some(i) => {
                keep.remove(i);
            }
            None => {
                out.iter_mut().for_each(|v| *v = 0.0);
                for (i, k) in keep.iter().enumerate() {
                    out[*k] = a[i];
                }
                return;
            }
        }
    }
}

/// Linear spectral unmixing: each pixel as a mix of the endmembers `ems`, its fractions (summing
/// to one, none negative) a band each, then the fit's root mean square error.
pub fn unmix(r: &Raster, bands: &[usize], ems: &[Vec<f64>]) -> Result<(Vec<Vec<f32>>, Vec<f32>), String> {
    let data = bands_of(r, bands)?;
    let d = data.len();
    if ems.len() < 2 || ems.iter().any(|e| e.len() != d) {
        return Err("give at least two endmembers, each over the bands".into());
    }
    let (w, h) = (r.width as usize, r.height as usize);
    let mut out: Vec<Vec<f32>> = (0..ems.len()).map(|_| new_band(w, h, NODATA)).collect::<Result<_, _>>()?;
    let mut rmse = new_band(w, h, NODATA)?;
    let (mut buf, mut a) = (Vec::with_capacity(d), Vec::new());
    crate::control::begin(h);
    for y in 0..h {
        crate::control::check()?;
        crate::control::reached(y);
        for x in 0..w {
            let i = y * w + x;
            if !pixel_into(r, &data, i, &mut buf) {
                continue;
            }
            fractions(ems, &buf, &mut a);
            let mut e = 0.0;
            for k in 0..d {
                let fit: f64 = ems.iter().zip(&a).map(|(em, f)| em[k] * f).sum();
                e += (fit - buf[k]).powi(2);
            }
            for (band, f) in out.iter_mut().zip(&a) {
                band[i] = *f as f32;
            }
            rmse[i] = (e / d as f64).sqrt() as f32;
        }
    }
    crate::control::finish();
    Ok((out, rmse))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_data::raster::{ColorHint, Crs, GeoTransform};

    fn img(w: u32, h: u32, bands: Vec<Vec<f32>>) -> Raster {
        let t = GeoTransform { origin_x: 104.0, origin_y: 12.0, pixel_width: 0.001, pixel_height: -0.001 };
        Raster::new("t", w, h, bands, t, Crs::LonLat, Some(NODATA as f64), ColorHint::Gray, "Float32").unwrap()
    }

    /// Two halves, a little noise: no segment of any method spans both.
    fn halves() -> Raster {
        let (w, h) = (40usize, 40usize);
        let band: Vec<f32> = (0..w * h).map(|i| if i % w < 20 { 10.0 } else { 90.0 } + ((i * 7919) % 5) as f32 * 0.2).collect();
        img(w as u32, h as u32, vec![band])
    }

    fn keeps_halves(seg: &Segments, what: &str) {
        assert!(seg.count >= 2, "{what}: {}", seg.count);
        assert!(seg.means[0].iter().all(|v| *v < 12.0 || *v > 88.0), "{what}: a segment spans both halves");
        assert!(seg.labels.iter().all(|l| *l >= 1.0), "{what}");
    }

    #[test]
    fn graph_watershed_and_multiresolution_segments_follow_the_image() {
        let r = halves();
        keeps_halves(&felzenszwalb(&r, &[0], 100.0, 20).unwrap(), "felzenszwalb");
        keeps_halves(&watershed(&r, &[0], 8).unwrap(), "watershed");
        let m = multiresolution(&r, &[0], 30.0, 0.1).unwrap();
        keeps_halves(&m, "multiresolution");
        // A larger scale makes fewer, larger objects.
        let small = multiresolution(&r, &[0], 3.0, 0.1).unwrap();
        assert!(small.count >= m.count, "{} {}", small.count, m.count);
    }

    #[test]
    fn a_flat_stretch_is_cut_into_cells_not_one_segment() {
        // Two halves, each perfectly even: the watershed's markers stay within their cells.
        let (w, h) = (40usize, 40usize);
        let band: Vec<f32> = (0..w * h).map(|i| if i % w < 20 { 10.0 } else { 90.0 }).collect();
        let r = img(w as u32, h as u32, vec![band]);
        let seg = watershed(&r, &[0], 8).unwrap();
        assert!(seg.count >= 8, "{} segments", seg.count);
        keeps_halves(&seg, "flat watershed");
    }

    #[test]
    fn object_features_give_area_shape_and_spread() {
        let r = halves();
        let seg = felzenszwalb(&r, &[0], 100.0, 20).unwrap();
        let f = object_features(&r, &[0], &seg).unwrap();
        let names: Vec<&str> = f.iter().map(|x| x.0.as_str()).collect();
        assert!(names.contains(&"Area (ha)") && names.contains(&"Shape index") && names.contains(&"Elongation"), "{names:?}");
        let shape = &f.iter().find(|x| x.0 == "Shape index").unwrap().1;
        assert!(shape.iter().all(|v| *v >= 0.9), "a shape index under a square's");
    }

    #[test]
    fn traced_segments_cover_their_pixels() {
        let (w, h) = (6usize, 4usize);
        let v: Vec<f32> = (0..w * h)
            .map(|i| {
                if i % w < 2 {
                    1.0
                } else if i / w < 2 {
                    2.0
                } else {
                    3.0
                }
            })
            .collect();
        let polys = trace_values(&v, w, h);
        assert_eq!(polys.len(), 3);
        let area = |ring: &Vec<(f64, f64)>| ring.windows(2).map(|p| p[0].0 * p[1].1 - p[1].0 * p[0].1).sum::<f64>().abs() / 2.0;
        let total: f64 = polys.iter().map(|p| area(&p.1[0])).sum();
        assert!((total - (w * h) as f64).abs() < 1e-9);
    }

    #[test]
    fn change_vectors_find_the_changed_pixels() {
        let before = vec![vec![0.1f32; 100], vec![0.3f32; 100]];
        let mut after = before.clone();
        for i in 0..10 {
            after[0][i] = 0.4;
            after[1][i] = 0.1;
        }
        let cv = change_vector(&before, &after, 1.0).unwrap();
        assert_eq!(cv.changed, 10);
        // Band 1 rose, band 2 fell: sector 1 + 1.
        assert_eq!(cv.change[0], 2.0);
        assert_eq!(cv.change[50], 0.0);
        assert!((cv.direction[0] - (-0.2f64).atan2(0.3).to_degrees().rem_euclid(360.0) as f32).abs() < 0.01);
    }

    #[test]
    fn unmixing_recovers_the_mix() {
        let veg = [0.05, 0.08, 0.5];
        let soil = [0.2, 0.25, 0.3];
        let water = [0.06, 0.04, 0.01];
        let (w, h) = (10usize, 10usize);
        let mut bands = vec![vec![0.0f32; w * h]; 3];
        for i in 0..w * h {
            let f = i as f64 / (w * h - 1) as f64;
            for k in 0..3 {
                bands[k][i] = (veg[k] * f + soil[k] * (1.0 - f) * 0.7 + water[k] * (1.0 - f) * 0.3) as f32;
            }
        }
        bands[0][0] = veg[0] as f32;
        bands[1][0] = veg[1] as f32;
        bands[2][0] = veg[2] as f32;
        let r = img(w as u32, h as u32, bands);
        let ems = vec![veg.to_vec(), soil.to_vec(), water.to_vec()];
        let (f, e) = unmix(&r, &[0, 1, 2], &ems).unwrap();
        assert!((f[0][55] - 55.0 / 99.0).abs() < 0.02, "{}", f[0][55]);
        assert!((f[0][55] + f[1][55] + f[2][55] - 1.0).abs() < 1e-4);
        assert!(e[55] < 1e-3);
        let found = endmembers(&r, &[0, 1, 2], 2).unwrap();
        assert_eq!(found.len(), 2);
    }
}
