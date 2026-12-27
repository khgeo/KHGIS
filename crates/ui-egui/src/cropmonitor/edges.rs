//! A field's outline found in a satellite picture, after Srae Monitor's: the ground of a colour
//! like the one clicked is grown until it meets strong edges (bunds, roads, canals, trees), kept
//! from leaking through narrow gaps, and turned into a plain polygon. In pixels, x right and y
//! down; [`super::trace`] turns them into places.

pub(crate) type Px = [f64; 2];

/// A picture made ready once: its colours in L*a*b*, smoothed, and how strong an edge each pixel is.
pub(crate) struct Ready {
    w: usize,
    h: usize,
    lab: Vec<[f32; 3]>,
    edge: Vec<f32>,
    /// The edge strength three quarters of the picture stay under.
    usual: f32,
    /// Pixels of the picture to one of these.
    scale: usize,
}

/// What a trace came to.
#[derive(Debug, PartialEq)]
pub(crate) enum Traced {
    /// No clear field there.
    Nothing,
    /// It ran to the picture's edge, or over most of it.
    TooFar,
    Field(Vec<Px>),
}

fn lab_of(rgb: &[[u8; 3]]) -> Vec<[f32; 3]> {
    let line: Vec<f32> = (0..256)
        .map(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        })
        .collect();
    let f = |t: f32| if t > 0.008_856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    rgb.iter()
        .map(|p| {
            let [r, g, b] = p.map(|v| line[v as usize]);
            let x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47);
            let y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
            let z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83);
            [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
        })
        .collect()
}

/// Each pixel the mean of the three by three about it.
fn blur(img: &[[f32; 3]], w: usize, h: usize) -> Vec<[f32; 3]> {
    let mean = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
    let mut across = Vec::with_capacity(img.len());
    for row in img.chunks_exact(w) {
        across.extend((0..w).map(|x| mean(row[x.saturating_sub(1)], row[x], row[(x + 1).min(w - 1)])));
    }
    let mut out = Vec::with_capacity(img.len());
    for y in 0..h {
        let (a, c) = (y.saturating_sub(1) * w, (y + 1).min(h - 1) * w);
        out.extend((0..w).map(|x| mean(across[a + x], across[y * w + x], across[c + x])));
    }
    out
}

/// How strong an edge each pixel is: the colour's slope, or how it stands out from both sides (a
/// thin bund or path, which the slope alone blurs away).
fn edges(lab: &[[f32; 3]], w: usize, h: usize) -> Vec<f32> {
    const WEIGHT: [f32; 3] = [1.0, 1.5, 1.5];
    let mut out = vec![0.0f32; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            let mut m = 0.0;
            for (c, k) in WEIGHT.iter().enumerate() {
                let (a, b, d) = (&lab[i - w - 1..=i - w + 1], &lab[i - 1..=i + 1], &lab[i + w - 1..=i + w + 1]);
                let gx = a[2][c] + 2.0 * b[2][c] + d[2][c] - a[0][c] - 2.0 * b[0][c] - d[0][c];
                let gy = d[0][c] + 2.0 * d[1][c] + d[2][c] - a[0][c] - 2.0 * a[1][c] - a[2][c];
                m += k * k * (gx * gx + gy * gy);
            }
            out[i] = m.sqrt() / 8.0;
        }
    }
    for y in 3..h.saturating_sub(3) {
        for x in 3..w.saturating_sub(3) {
            let i = y * w + x;
            let mut best = 0.0f32;
            for step in [1, w, w + 1, w - 1] {
                for d in [2, 3] {
                    let (a, b) = (&lab[i + step * d], &lab[i - step * d]);
                    let mut s = 0.0;
                    for (c, k) in [(0, 1.0f32), (1, 1.5)] {
                        let (p, q) = (lab[i][c] - a[c], lab[i][c] - b[c]);
                        if p * q > 0.0 {
                            let m = p.abs().min(q.abs()) * k;
                            s += m * m;
                        }
                    }
                    best = best.max(s);
                }
            }
            out[i] = out[i].max(best.sqrt());
        }
    }
    out
}

impl Ready {
    /// Of a picture `w` wide; `scale` 2 takes two by two pixels as one, which calms a field's texture.
    pub(crate) fn new(rgb: &[[u8; 3]], w: usize, scale: usize) -> Option<Ready> {
        let h = rgb.len().checked_div(w)?;
        let (sw, sh) = (w / scale, h / scale);
        if sw < 16 || sh < 16 {
            return None;
        }
        let small: Vec<[u8; 3]>;
        let rgb = if scale == 1 {
            rgb
        } else {
            small = (0..sw * sh)
                .map(|i| {
                    let (x, y) = (i % sw * scale, i / sw * scale);
                    let mut sum = [0u32; 3];
                    for p in (0..scale * scale).map(|k| rgb[(y + k / scale) * w + x + k % scale]) {
                        for (s, v) in sum.iter_mut().zip(p) {
                            *s += u32::from(v);
                        }
                    }
                    sum.map(|s| (s / (scale * scale) as u32) as u8)
                })
                .collect();
            &small
        };
        let lab = blur(&blur(&lab_of(&rgb[..sw * sh]), sw, sh), sw, sh);
        let edge = edges(&lab, sw, sh);
        let mut some: Vec<f32> = edge.iter().step_by(37).copied().collect();
        some.sort_by(f32::total_cmp);
        let usual = some.get(some.len() * 3 / 4).copied().unwrap_or(1.0).max(1.0);
        Some(Ready { w: sw, h: sh, lab, edge, usual, scale })
    }
}

/// How far each set pixel is from the nearest one not set, in thirds of a pixel.
fn distance(mask: &[bool], w: usize, h: usize) -> Vec<u32> {
    let mut d: Vec<u32> = mask.iter().map(|m| if *m { u32::MAX / 2 } else { 0 }).collect();
    for i in 0..w * h {
        if d[i] == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let mut v = d[i];
        if x > 0 {
            v = v.min(d[i - 1] + 3);
        }
        if y > 0 {
            v = v.min(d[i - w] + 3);
            if x > 0 {
                v = v.min(d[i - w - 1] + 4);
            }
            if x + 1 < w {
                v = v.min(d[i - w + 1] + 4);
            }
        }
        d[i] = v;
    }
    for i in (0..w * h).rev() {
        if d[i] == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let mut v = d[i];
        if x + 1 < w {
            v = v.min(d[i + 1] + 3);
        }
        if y + 1 < h {
            v = v.min(d[i + w] + 3);
            if x + 1 < w {
                v = v.min(d[i + w + 1] + 4);
            }
            if x > 0 {
                v = v.min(d[i + w - 1] + 4);
            }
        }
        d[i] = v;
    }
    d
}

pub(super) fn erode(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    distance(mask, w, h).iter().map(|d| *d > 3 * r as u32).collect()
}

pub(super) fn dilate(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let not: Vec<bool> = mask.iter().map(|m| !m).collect();
    distance(&not, w, h).iter().map(|d| *d <= 3 * r as u32).collect()
}

/// The set pixels joined to `seed` by their sides, or to the nearest set one within `reach`; and
/// how many.
pub(super) fn joined(mask: &[bool], w: usize, h: usize, seed: usize, reach: usize) -> (Vec<bool>, usize) {
    let mut out = vec![false; w * h];
    let (sx, sy) = (seed % w, seed / w);
    let near = (sy.saturating_sub(reach)..(sy + reach + 1).min(h))
        .flat_map(|y| (sx.saturating_sub(reach)..(sx + reach + 1).min(w)).map(move |x| (x, y)))
        .filter(|(x, y)| mask[y * w + x])
        .min_by_key(|(x, y)| x.abs_diff(sx).pow(2) + y.abs_diff(sy).pow(2));
    let Some((x, y)) = near else { return (out, 0) };
    let mut stack = vec![y * w + x];
    out[y * w + x] = true;
    let mut n = 0;
    while let Some(i) = stack.pop() {
        n += 1;
        let x = i % w;
        let mut go = |j: usize| {
            if mask[j] && !out[j] {
                out[j] = true;
                stack.push(j);
            }
        };
        if x > 0 {
            go(i - 1);
        }
        if x + 1 < w {
            go(i + 1);
        }
        if i >= w {
            go(i - w);
        }
        if i + w < w * h {
            go(i + w);
        }
    }
    (out, n)
}

/// What is not set, and is closed off from the picture's edge, is set.
pub(super) fn fill_holes(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    // A border round the picture joins all that reaches its edge.
    let (bw, bh) = (w + 2, h + 2);
    let mut open = vec![true; bw * bh];
    for (y, row) in mask.chunks_exact(w).enumerate() {
        for (x, m) in row.iter().enumerate() {
            open[(y + 1) * bw + x + 1] = !m;
        }
    }
    let (out, _) = joined(&open, bw, bh, 0, 0);
    (0..w * h).map(|i| !out[(i / w + 1) * bw + i % w + 1]).collect()
}

/// The outer edge of the shape set, along its pixels' sides, closed.
pub(super) fn outline(mask: &[bool], w: usize, h: usize) -> Vec<Px> {
    let at = |x: i64, y: i64| x >= 0 && y >= 0 && x < w as i64 && y < h as i64 && mask[y as usize * w + x as usize];
    let Some(s) = mask.iter().position(|m| *m) else { return Vec::new() };
    let start = ((s % w) as i64, (s / w) as i64);
    const GO: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let (mut x, mut y) = start;
    let mut dir = 0;
    let mut ring = vec![[x as f64, y as f64]];
    for _ in 0..4 * (w + 1) * (h + 1) {
        (x, y) = (x + GO[dir].0, y + GO[dir].1);
        if (x, y) == start {
            break;
        }
        // The shape is kept on the right.
        let (left, right) = match dir {
            0 => (at(x, y - 1), at(x, y)),
            1 => (at(x, y), at(x - 1, y)),
            2 => (at(x - 1, y), at(x - 1, y - 1)),
            _ => (at(x - 1, y - 1), at(x, y - 1)),
        };
        let next = if left {
            (dir + 3) % 4
        } else if right {
            dir
        } else {
            (dir + 1) % 4
        };
        if next != dir {
            ring.push([x as f64, y as f64]);
        }
        dir = next;
    }
    ring.push([start.0 as f64, start.1 as f64]);
    ring
}

/// The ring with the corners that matter by more than `by` pixels.
fn simplify(ring: &[Px], by: f64) -> Vec<Px> {
    if ring.len() <= 5 {
        return ring.to_vec();
    }
    let far = |p: &Px| (p[0] - ring[0][0]).powi(2) + (p[1] - ring[0][1]).powi(2);
    let mid = (0..ring.len()).max_by(|a, b| far(&ring[*a]).total_cmp(&far(&ring[*b]))).unwrap_or(0);
    let mut keep = vec![false; ring.len()];
    let last = ring.len() - 1;
    (keep[0], keep[mid], keep[last]) = (true, true, true);
    let mut parts = vec![(0, mid), (mid, last)];
    while let Some((i, j)) = parts.pop() {
        let (a, b) = (ring[i], ring[j]);
        let long = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        let off = |k: usize| ((b[0] - a[0]) * (a[1] - ring[k][1]) - (a[0] - ring[k][0]) * (b[1] - a[1])).abs() / long;
        if let Some(k) = (i + 1..j).max_by(|p, q| off(*p).total_cmp(&off(*q)))
            && off(k) > by
        {
            keep[k] = true;
            parts.extend([(i, k), (k, j)]);
        }
    }
    let out: Vec<Px> = ring.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect();
    if out.len() >= 4 { out } else { ring.to_vec() }
}

/// The ring with straight sides and sharp corners: each side is the line that best fits the edge
/// along it, sides meet where their lines cross, and a short side that only cuts a corner goes.
pub(super) fn straighten(edge: &[Px], by: f64, side: f64) -> Vec<Px> {
    let rough = simplify(edge, by);
    // The edge a pixel at a time.
    let dots: Vec<Px> = edge
        .windows(2)
        .flat_map(|s| {
            let n = (s[1][0] - s[0][0]).abs().max((s[1][1] - s[0][1]).abs()).max(1.0) as usize;
            let (a, b) = (s[0], s[1]);
            (0..n).map(move |k| [0, 1].map(|c| a[c] + (b[c] - a[c]) * k as f64 / n as f64))
        })
        .collect();
    let mut at = 0;
    let corners: Vec<usize> = rough[..rough.len() - 1]
        .iter()
        .map(|q| {
            at = (at..dots.len()).find(|i| dots[*i] == *q).unwrap_or(at);
            at
        })
        .collect();
    // Each side: a point on it, its direction, and its length.
    let mut sides: Vec<(Px, Px, f64)> = Vec::new();
    for (k, a) in corners.iter().enumerate() {
        let b = corners.get(k + 1).copied().unwrap_or(dots.len());
        let trim = (b - a) / 8;
        let part = &dots[a + trim..(b - trim).max(a + trim + 1).min(dots.len())];
        let n = part.len() as f64;
        let mid = [0, 1].map(|c| part.iter().map(|q| q[c]).sum::<f64>() / n);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for q in part {
            let (x, y) = (q[0] - mid[0], q[1] - mid[1]);
            (xx, xy, yy) = (xx + x * x, xy + x * y, yy + y * y);
        }
        let turn = 0.5 * (2.0 * xy).atan2(xx - yy);
        sides.push((mid, [turn.cos(), turn.sin()], (b - a) as f64));
    }
    let cross = |a: &(Px, Px, f64), b: &(Px, Px, f64)| {
        let d = a.1[0] * b.1[1] - a.1[1] * b.1[0];
        // Nearly one line: no corner to find.
        (d.abs() > 0.3).then(|| {
            let t = ((b.0[0] - a.0[0]) * b.1[1] - (b.0[1] - a.0[1]) * b.1[0]) / d;
            [a.0[0] + t * a.1[0], a.0[1] + t * a.1[1]]
        })
    };
    let far = |a: Px, b: Px| (a[0] - b[0]).hypot(a[1] - b[1]);
    // The shortest first.
    while sides.len() > 4 {
        let n = sides.len();
        let cut = (0..n)
            .filter(|k| sides[*k].2 < side)
            .filter(|k| cross(&sides[(k + n - 1) % n], &sides[(k + 1) % n]).is_some_and(|c| far(c, sides[*k].0) < side))
            .min_by(|a, b| sides[*a].2.total_cmp(&sides[*b].2));
        match cut {
            Some(k) => sides.remove(k),
            None => break,
        };
    }
    let n = sides.len();
    let mut out: Vec<Px> = Vec::new();
    for k in 0..n {
        let (a, b) = (&sides[k], &sides[(k + 1) % n]);
        let ends = |s: &(Px, Px, f64)| [-0.5, 0.5].map(|h| [0, 1].map(|c| s.0[c] + s.1[c] * s.2 * h));
        match cross(a, b).filter(|c| ends(a).iter().chain(&ends(b)).any(|e| far(*e, *c) < side * 1.5)) {
            Some(c) => out.push(c),
            // Nearly in line: half way between their nearest ends.
            None => {
                let pairs = ends(a).into_iter().flat_map(|p| ends(b).map(|q| (p, q)));
                if let Some((p, q)) = pairs.min_by(|x, y| far(x.0, x.1).total_cmp(&far(y.0, y.1))) {
                    out.push([0, 1].map(|c| (p[c] + q[c]) / 2.0));
                }
            }
        }
    }
    out.extend(out.first().copied());
    let out = simplify(&out, by * 0.3);
    // Only if it is still the same field, and no side crosses another.
    let (was, now) = (area(edge), area(&out));
    let turn = |a: Px, b: Px, c: Px| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let n = out.len() - 1;
    let knots = (0..n).any(|i| {
        (i + 2..n).filter(|j| i > 0 || j + 1 < n).any(|j| {
            let (a, b, c, d) = (out[i], out[i + 1], out[j], out[j + 1]);
            turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0
        })
    });
    if out.len() >= 4 && !knots && (now / was - 1.0).abs() < 0.1 { out } else { simplify(edge, by * 0.45) }
}

pub(crate) fn area(ring: &[Px]) -> f64 {
    ring.windows(2).map(|p| p[0][0] * p[1][1] - p[1][0] * p[0][1]).sum::<f64>().abs() / 2.0
}

/// How much of its convex hull a ring fills: 1 for a plain field, less for a ragged leak.
pub(super) fn solid(ring: &[Px]) -> f64 {
    let mut p = ring.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    let half = |points: &mut dyn Iterator<Item = &Px>| {
        let mut out: Vec<Px> = Vec::new();
        for q in points {
            while let [.., o, a] = out[..]
                && (a[0] - o[0]) * (q[1] - o[1]) - (a[1] - o[1]) * (q[0] - o[0]) <= 0.0
            {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut hull = half(&mut p.iter());
    hull.extend(half(&mut p.iter().rev()));
    if let Some(first) = hull.first().copied() {
        hull.push(first);
    }
    let whole = area(&hull);
    if whole > 0.0 { area(ring) / whole } else { 0.0 }
}

/// The rings (by the odd and even rule) as set pixels of a picture `w` by `h`.
pub(crate) fn rasterize(rings: &[Vec<Px>], w: usize, h: usize, into: &mut [bool]) {
    let ys = rings.iter().flatten().map(|p| p[1]);
    let (lo, hi) = ys.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
    if lo > h as f64 || hi < 0.0 || !lo.is_finite() || !hi.is_finite() {
        return;
    }
    let mut xs = Vec::new();
    for y in lo.max(0.0) as usize..(hi.ceil().max(0.0) as usize).min(h) {
        let cy = y as f64 + 0.5;
        xs.clear();
        for s in rings.iter().flat_map(|r| r.windows(2)) {
            let (a, b) = (s[0], s[1]);
            if (a[1] <= cy) != (b[1] <= cy) {
                xs.push(a[0] + (cy - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
        xs.sort_by(f64::total_cmp);
        for s in xs.as_chunks::<2>().0 {
            let (a, b) = ((s[0] - 0.5).ceil().max(0.0) as usize, (s[1] + 0.5).floor().max(0.0) as usize);
            if let Some(row) = into.get_mut(y * w + a.min(w)..y * w + b.min(w)) {
                row.fill(true);
            }
        }
    }
}

/// The field about `at`. `ease` (1 to 10) is how unlike the clicked colour it may be; gaps in a
/// bund up to about twice `gap` wide are closed; `taken` pixels belong to other fields.
fn trace_once(p: &Ready, at: Px, ease: f32, gap: usize, taken: &[bool], full: (usize, usize)) -> Traced {
    let (w, h, k) = (p.w, p.h, p.scale);
    let (sx, sy) = ((at[0] / k as f64 - 0.5).round(), (at[1] / k as f64 - 0.5).round());
    if sx < 5.0 || sy < 5.0 || sx >= w as f64 - 5.0 || sy >= h as f64 - 5.0 {
        return Traced::Nothing;
    }
    let (sx, sy) = (sx as usize, sy as usize);
    let seed = sy * w + sx;
    // The colour clicked: the middle one of nine by nine.
    let near: Vec<[f32; 3]> = (sy - 4..=sy + 4).flat_map(|y| p.lab[y * w + sx - 4..=y * w + sx + 4].iter().copied()).collect();
    let mid = [0, 1, 2].map(|c| {
        let mut v: Vec<f32> = near.iter().map(|q| q[c]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    });
    let off = |q: &[f32; 3], light: f32| {
        let d = [0, 1, 2].map(|c| q[c] - mid[c]);
        (d[0] * d[0] * light + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let spread = near.iter().map(|q| off(q, 1.0)).sum::<f32>() / near.len() as f32;
    let ease = ease.clamp(1.0, 10.0);
    let unlike = (spread * 1.2).max(3.0) + ease * 1.6;
    let stop = p.usual * (0.55 + ease * 0.09);
    let strong: Vec<bool> = p.edge.iter().map(|e| *e > stop).collect();
    let barrier = dilate(&strong, w, h, gap);
    let other = |i: usize| {
        let (x, y) = (i % w * k + k / 2, i / w * k + k / 2);
        taken.get(y.min(full.1 - 1) * full.0 + x.min(full.0 - 1)).copied().unwrap_or(false)
    };
    // Lightness counts less: shadows and wet patches.
    let ok: Vec<bool> = (0..w * h).map(|i| !barrier[i] && !other(i) && off(&p.lab[i], 0.5) <= unlike).collect();
    let (grown, n) = joined(&ok, w, h, seed, 3 * gap + 4);
    if n == 0 {
        return Traced::Nothing;
    }
    if n * 10 > w * h * 6 {
        return Traced::TooFar;
    }
    // The margin the barrier took is given back, but not across the edges themselves; thin leaks
    // are cut, holes filled.
    let mut m = dilate(&grown, w, h, gap);
    for i in 0..w * h {
        m[i] = m[i] && (!strong[i] || grown[i]);
    }
    let m = dilate(&erode(&m, w, h, gap), w, h, gap);
    let (m, _) = joined(&m, w, h, seed, 4 * gap);
    let (mut m, n) = joined(&fill_holes(&m, w, h), w, h, seed, 4 * gap);
    if n == 0 {
        return Traced::Nothing;
    }
    // Then out to the bund itself, over the ground still of the field's colour: the edge found is as
    // wide as the smoothing made it, and its corners were cut.
    let mut rim: Vec<usize> = (0..w * h).filter(|i| m[*i]).collect();
    for _ in 0..2 * gap {
        let mut next = Vec::new();
        for i in rim {
            for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w] {
                if j < w * h && !m[j] && !other(j) && off(&p.lab[j], 0.5) <= unlike {
                    m[j] = true;
                    next.push(j);
                }
            }
        }
        rim = next;
    }
    // And one more pixel, to about the middle of the smoothed edge.
    let m = dilate(&erode(&m, w, h, 1), w, h, 2);
    // Notches up to four gaps wide (a wheel's track, a bush) are closed, and spurs cut.
    let m = erode(&dilate(&m, w, h, 2 * gap), w, h, 2 * gap);
    let mut m = fill_holes(&dilate(&erode(&m, w, h, gap), w, h, gap), w, h);
    for (i, on) in m.iter_mut().enumerate() {
        *on = *on && !other(i);
    }
    let (m, n) = joined(&m, w, h, seed, 4 * gap);
    if n == 0 {
        return Traced::Nothing;
    }
    let edge = |i: usize| i < w || i >= w * (h - 1) || i.is_multiple_of(w) || i % w == w - 1;
    if m.iter().enumerate().any(|(i, on)| *on && edge(i)) {
        return Traced::TooFar;
    }
    // Bunds run straight: corners that stand out by less than a small share of the field go.
    let across = (n as f64).sqrt();
    let ring = straighten(&outline(&m, w, h), (across * 0.075).clamp(1.2, 14.0 / k as f64), across * 0.28);
    Traced::Field(ring.iter().map(|q| [q[0] * k as f64, q[1] * k as f64]).collect())
}

/// The field about `at`, looked for in the picture as it is (which keeps thin bunds) and at half
/// its size (which calms textured fields): the smaller outline if it is a plain shape, else the
/// plainer of the two.
pub(crate) fn trace(fine: &Ready, coarse: &Ready, at: Px, ease: f32, taken: &[bool]) -> Traced {
    let full = (fine.w, fine.h);
    let a = trace_once(fine, at, ease, 3, taken, full);
    let b = trace_once(coarse, at, ease, 2, taken, full);
    match (a, b) {
        (Traced::Field(a), Traced::Field(b)) => {
            let (small, big) = if area(&a) <= area(&b) { (a, b) } else { (b, a) };
            let plain = area(&small) >= 200.0 && solid(&small) >= 0.86;
            Traced::Field(if plain || solid(&small) > solid(&big) { small } else { big })
        }
        (Traced::Field(a), _) | (_, Traced::Field(a)) => Traced::Field(a),
        (Traced::TooFar, _) | (_, Traced::TooFar) => Traced::TooFar,
        _ => Traced::Nothing,
    }
}

/// Two outlines as one, if they touch or nearly do.
pub(crate) fn union(a: &[Px], b: &[Px], w: usize, h: usize) -> Option<Vec<Px>> {
    let mask = |r: &[Px]| {
        let mut m = vec![false; w * h];
        rasterize(&[r.to_vec()], w, h, &mut m);
        m
    };
    let (ma, mb) = (mask(a), mask(b));
    let both: Vec<bool> = ma.iter().zip(&mb).map(|(a, b)| *a || *b).collect();
    let closed: Vec<bool> = erode(&dilate(&both, w, h, 2), w, h, 2).iter().zip(&both).map(|(a, b)| *a || *b).collect();
    let seed = ma.iter().position(|m| *m)?;
    let (one, _) = joined(&fill_holes(&closed, w, h), w, h, seed, 0);
    mb.iter().zip(&one).any(|(b, o)| *b && *o).then(|| simplify(&outline(&one, w, h), 1.6))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two fields, 100 by 60 and 60 by 60, with a pale bund four wide round each, in rough ground.
    fn picture() -> Vec<[u8; 3]> {
        let mut seed = 7u32;
        (0..256 * 256)
            .map(|i| {
                let (x, y) = (i % 256, i / 256);
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let n = (seed >> 16) % 7;
                let within = |a: usize, b: usize| (a..b).contains(&x) && (80..140).contains(&y);
                let near = |a: usize, b: usize| (a - 4..b + 4).contains(&x) && (76..144).contains(&y);
                let c = if within(40, 140) || within(144, 204) {
                    [70, 120, 50]
                } else if near(40, 140) || near(144, 204) {
                    [190, 170, 130]
                } else {
                    [110, 90, 60]
                };
                c.map(|v: u8| v + n as u8)
            })
            .collect()
    }

    #[test]
    fn a_field_is_outlined_to_its_bunds() {
        let px = picture();
        let (fine, coarse) = (Ready::new(&px, 256, 1).unwrap(), Ready::new(&px, 256, 2).unwrap());
        let mut taken = vec![false; px.len()];
        let Traced::Field(a) = trace(&fine, &coarse, [90.0, 110.0], 5.0, &taken) else { panic!("no field") };
        assert!((area(&a) / 6000.0 - 1.0).abs() < 0.12, "{} {a:?}", area(&a));
        assert!((5..8).contains(&a.len()) && a.first() == a.last(), "plain sides: {a:?}");
        // The one beside it, and the two as one.
        let Traced::Field(b) = trace(&fine, &coarse, [170.0, 100.0], 5.0, &taken) else { panic!("no field") };
        assert!((area(&b) / 3600.0 - 1.0).abs() < 0.12, "{}", area(&b));
        let both = union(&a, &b, 256, 256);
        assert!(both.is_none_or(|r| area(&r) > 9000.0));
        let apart: Vec<Px> = vec![[5.0, 5.0], [20.0, 5.0], [20.0, 20.0], [5.0, 20.0], [5.0, 5.0]];
        assert_eq!(union(&a, &apart, 256, 256), None);
        // Another's field is left alone, and open ground runs to the picture's edge.
        rasterize(&[a], 256, 256, &mut taken);
        assert_eq!(trace(&fine, &coarse, [90.0, 110.0], 5.0, &taken), Traced::Nothing);
        assert_eq!(trace(&fine, &coarse, [120.0, 220.0], 5.0, &taken), Traced::TooFar);
    }
}
