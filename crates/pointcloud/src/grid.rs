//! Grids made from points: the terrain, surface and canopy models, the masks features are found
//! in, and the steps that turn a mask into map features: connected parts, their outlines as
//! polygons, skeletons as lines (Zhang & Suen 1984), simplified (Douglas & Peucker 1973).

/// A grid of `f32` cells, north up: row 0 at the top; NaN is no value.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub left: f64,
    pub top: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

/// The most cells one grid takes (a tile's is far smaller).
pub const MAX_CELLS: usize = 200_000_000;

impl Grid {
    /// A grid covering the box at `cell` metres, every cell without a value. A box that would
    /// need more than [`MAX_CELLS`] takes larger cells.
    pub fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64, cell: f64) -> Grid {
        let mut cell = if cell.is_finite() && cell > 0.0 { cell } else { 1.0 };
        let (min_x, min_y) = if min_x.is_finite() && min_y.is_finite() { (min_x, min_y) } else { (0.0, 0.0) };
        let (max_x, max_y) = if max_x.is_finite() && max_y.is_finite() { (max_x.max(min_x), max_y.max(min_y)) } else { (min_x, min_y) };
        let (mut w, mut h);
        loop {
            w = ((max_x - min_x) / cell).floor() as usize + 1;
            h = ((max_y - min_y) / cell).floor() as usize + 1;
            if w.saturating_mul(h) <= MAX_CELLS {
                break;
            }
            cell *= 2.0;
        }
        let left = (min_x / cell).floor() * cell;
        let top = (max_y / cell).floor() * cell + cell;
        let w = ((max_x - left) / cell).floor() as usize + 1;
        let h = ((top - min_y) / cell).ceil().max(1.0) as usize;
        Grid { left, top, cell, w, h, v: vec![f32::NAN; w * h] }
    }

    /// A grid of the same place and size, every cell set to `fill`.
    pub fn like(&self, fill: f32) -> Grid {
        Grid { v: vec![fill; self.v.len()], ..self.clone() }
    }

    pub fn col_row(&self, x: f64, y: f64) -> Option<(usize, usize)> {
        let c = ((x - self.left) / self.cell).floor();
        let r = ((self.top - y) / self.cell).floor();
        (c >= 0.0 && r >= 0.0 && (c as usize) < self.w && (r as usize) < self.h).then_some((c as usize, r as usize))
    }

    pub fn index(&self, x: f64, y: f64) -> Option<usize> {
        self.col_row(x, y).map(|(c, r)| r * self.w + c)
    }

    pub fn at(&self, c: usize, r: usize) -> f32 {
        if c < self.w && r < self.h { self.v.get(r * self.w + c).copied().unwrap_or(f32::NAN) } else { f32::NAN }
    }

    pub fn set(&mut self, c: usize, r: usize, v: f32) {
        if c < self.w
            && r < self.h
            && let Some(x) = self.v.get_mut(r * self.w + c)
        {
            *x = v;
        }
    }

    /// The centre of a cell.
    pub fn centre(&self, c: usize, r: usize) -> (f64, f64) {
        (self.left + (c as f64 + 0.5) * self.cell, self.top - (r as f64 + 0.5) * self.cell)
    }

    /// The value at (x, y), interpolated between cell centres (bilinearly, over the cells that
    /// have one).
    pub fn sample(&self, x: f64, y: f64) -> f32 {
        let fx = (x - self.left) / self.cell - 0.5;
        let fy = (self.top - y) / self.cell - 0.5;
        let (c0, r0) = (fx.floor(), fy.floor());
        let (tx, ty) = ((fx - c0) as f32, (fy - r0) as f32);
        let (mut sum, mut wsum) = (0.0f32, 0.0f32);
        for (dc, dr, w) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
            let (c, r) = (c0 as i64 + dc, r0 as i64 + dr);
            if c < 0 || r < 0 {
                continue;
            }
            let v = self.at(c as usize, r as usize);
            if v.is_finite() && w > 0.0 {
                sum += v * w;
                wsum += w;
            }
        }
        if wsum > 0.0 {
            sum / wsum
        } else {
            match self.col_row(x, y) {
                Some((c, r)) => self.at(c, r),
                None => f32::NAN,
            }
        }
    }

    /// Fills cells without a value from those around them, ring by ring, up to `passes` cells
    /// away (all of them with `usize::MAX`).
    pub fn fill(&mut self, passes: usize) {
        let (w, h) = (self.w, self.h);
        for _ in 0..passes {
            let mut changed = Vec::new();
            for r in 0..h {
                for c in 0..w {
                    if !self.at(c, r).is_nan() {
                        continue;
                    }
                    let (mut s, mut n) = (0.0f32, 0u32);
                    for (dc, dr) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                        let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                        if cc < 0 || rr < 0 {
                            continue;
                        }
                        let v = self.at(cc as usize, rr as usize);
                        if v.is_finite() {
                            s += v;
                            n += 1;
                        }
                    }
                    if n > 0 {
                        changed.push((r * w + c, s / n as f32));
                    }
                }
            }
            if changed.is_empty() {
                break;
            }
            for (k, v) in changed {
                if let Some(x) = self.v.get_mut(k) {
                    *x = v;
                }
            }
        }
    }

    /// The minimum (`max` false) or maximum over a square of `2 * radius + 1` cells around each
    /// cell, NaN cells left out (van Herk 1992 / Gil & Werman 1993: a few operations a cell,
    /// whatever the square's size).
    pub fn extreme(&self, radius: usize, max: bool) -> Grid {
        let pick = |a: f32, b: f32| {
            if a.is_nan() {
                b
            } else if b.is_nan() {
                a
            } else if max {
                a.max(b)
            } else {
                a.min(b)
            }
        };
        let k = 2 * radius + 1;
        let pass = |line: &[f32]| -> Vec<f32> {
            let n = line.len();
            if n == 0 || radius == 0 {
                return line.to_vec();
            }
            // Padded on both sides with "no value".
            let m = n + 2 * radius;
            let padded: Vec<f32> = (0..m)
                .map(|i| if i < radius || i >= radius + n { f32::NAN } else { line.get(i - radius).copied().unwrap_or(f32::NAN) })
                .collect();
            let mut g = vec![f32::NAN; m];
            let mut hh = vec![f32::NAN; m];
            for i in 0..m {
                let pv = padded.get(i).copied().unwrap_or(f32::NAN);
                g[i] = if i % k == 0 { pv } else { pick(g[i - 1], pv) };
            }
            for i in (0..m).rev() {
                let pv = padded.get(i).copied().unwrap_or(f32::NAN);
                hh[i] = if i % k == k - 1 || i == m - 1 { pv } else { pick(hh[i + 1], pv) };
            }
            (0..n).map(|i| pick(g.get(i + 2 * radius).copied().unwrap_or(f32::NAN), hh.get(i).copied().unwrap_or(f32::NAN))).collect()
        };
        let mut out = self.clone();
        for r in 0..self.h {
            let row: Vec<f32> = (0..self.w).map(|c| self.at(c, r)).collect();
            for (c, v) in pass(&row).into_iter().enumerate() {
                out.set(c, r, v);
            }
        }
        let mid = out.clone();
        for c in 0..self.w {
            let col: Vec<f32> = (0..self.h).map(|r| mid.at(c, r)).collect();
            for (r, v) in pass(&col).into_iter().enumerate() {
                out.set(c, r, v);
            }
        }
        out
    }

    /// Cells holding a value at least `min`.
    pub fn mask(&self, f: impl Fn(f32) -> bool) -> Vec<bool> {
        self.v.iter().map(|v| f(*v)).collect()
    }
}

/// The 8-connected parts of a mask: each cell's part (0 for cells outside), and how many parts.
pub fn components(mask: &[bool], w: usize, h: usize) -> (Vec<u32>, u32) {
    let mut label = vec![0u32; mask.len()];
    let mut n = 0u32;
    let mut stack = Vec::new();
    for start in 0..mask.len().min(w * h) {
        if !mask.get(start).copied().unwrap_or(false) || label.get(start).copied().unwrap_or(1) != 0 {
            continue;
        }
        n += 1;
        stack.push(start);
        if let Some(l) = label.get_mut(start) {
            *l = n;
        }
        while let Some(k) = stack.pop() {
            let (c, r) = ((k % w) as i64, (k / w) as i64);
            for dr in -1..=1 {
                for dc in -1..=1 {
                    let (cc, rr) = (c + dc, r + dr);
                    if cc < 0 || rr < 0 || cc >= w as i64 || rr >= h as i64 {
                        continue;
                    }
                    let j = rr as usize * w + cc as usize;
                    if mask.get(j).copied().unwrap_or(false) && label.get(j) == Some(&0) {
                        if let Some(l) = label.get_mut(j) {
                            *l = n;
                        }
                        stack.push(j);
                    }
                }
            }
        }
    }
    (label, n)
}

/// A ring of map coordinates, closed (its last point is its first).
pub type Ring = Vec<[f64; 2]>;

/// The outlines of the cells labelled `part`: polygons, each an outer ring (anticlockwise)
/// followed by its holes (clockwise), simplified to `tolerance` metres.
pub fn outline(labels: &[u32], part: u32, g: &Grid, tolerance: f64) -> Vec<Vec<Ring>> {
    let (w, h) = (g.w, g.h);
    let inside =
        |c: i64, r: i64| c >= 0 && r >= 0 && c < w as i64 && r < h as i64 && labels.get(r as usize * w + c as usize) == Some(&part);
    // Edges between corners (column, row), the inside on their left.
    // Ordered, so the same cells always trace the same rings from the same corners.
    let mut next: std::collections::BTreeMap<(i64, i64), Vec<(i64, i64)>> = std::collections::BTreeMap::new();
    let mut edges = 0usize;
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            if !inside(c, r) {
                continue;
            }
            // Map y runs up, rows down: anticlockwise on the map is BL → BR → TR → TL.
            let (tl, tr, br, bl) = ((c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1));
            if !inside(c, r + 1) {
                next.entry(bl).or_default().push(br);
                edges += 1;
            }
            if !inside(c + 1, r) {
                next.entry(br).or_default().push(tr);
                edges += 1;
            }
            if !inside(c, r - 1) {
                next.entry(tr).or_default().push(tl);
                edges += 1;
            }
            if !inside(c - 1, r) {
                next.entry(tl).or_default().push(bl);
                edges += 1;
            }
        }
    }
    let mut rings: Vec<Vec<(i64, i64)>> = Vec::new();
    let mut used = 0usize;
    while used < edges {
        let Some((&start, _)) = next.iter().find(|(_, v)| !v.is_empty()) else { break };
        let mut ring = vec![start];
        let mut at = start;
        let mut prev_dir = (0i64, 0i64);
        for _ in 0..=edges {
            let Some(outs) = next.get_mut(&at) else { break };
            if outs.is_empty() {
                break;
            }
            // Where two outlines touch at a corner, turn left: the parts stay apart.
            let pick = if outs.len() > 1 {
                let left = (-prev_dir.1, prev_dir.0);
                outs.iter().position(|o| (o.0 - at.0, o.1 - at.1) == (left.0, -left.1)).unwrap_or(0)
            } else {
                0
            };
            let to = outs.swap_remove(pick.min(outs.len() - 1));
            // Corners used up leave, so finding the next ring's start stays quick.
            if outs.is_empty() {
                next.remove(&at);
            }
            used += 1;
            prev_dir = (to.0 - at.0, at.1 - to.1);
            at = to;
            ring.push(at);
            if at == start {
                break;
            }
        }
        if ring.len() >= 4 {
            rings.push(ring);
        }
    }
    let to_map = |(c, r): (i64, i64)| [g.left + c as f64 * g.cell, g.top - r as f64 * g.cell];
    let mut outers: Vec<Vec<Ring>> = Vec::new();
    let mut holes: Vec<Ring> = Vec::new();
    for ring in rings {
        let ring: Ring = simplify_ring(&ring.into_iter().map(to_map).collect::<Vec<_>>(), tolerance);
        if ring.len() < 4 {
            continue;
        }
        if signed_area(&ring) > 0.0 {
            outers.push(vec![ring]);
        } else {
            holes.push(ring);
        }
    }
    for hole in holes {
        let Some(p) = hole.first().copied() else { continue };
        if let Some(poly) = outers.iter_mut().find(|o| o.first().is_some_and(|ring| contains(ring, p))) {
            poly.push(hole);
        }
    }
    outers
}

/// Twice nothing: the ring's area, positive anticlockwise.
pub fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for w in ring.windows(2) {
        if let [p, q] = w {
            a += p[0] * q[1] - q[0] * p[1];
        }
    }
    a / 2.0
}

/// Whether a point lies inside a ring (even-odd).
pub fn contains(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut inside = false;
    for w in ring.windows(2) {
        if let [a, b] = w
            && (a[1] > p[1]) != (b[1] > p[1])
        {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// A closed ring simplified to `tol` (Douglas–Peucker), kept closed with at least a triangle.
pub fn simplify_ring(ring: &[[f64; 2]], tol: f64) -> Ring {
    if ring.len() < 5 || tol <= 0.0 {
        return ring.to_vec();
    }
    // Started at a true corner (the lowest-left point): a start in the middle of a side would
    // stay as a needless vertex.
    let open_len = ring.len() - 1;
    let start = (0..open_len).min_by(|&a, &b| ring[a][0].total_cmp(&ring[b][0]).then(ring[a][1].total_cmp(&ring[b][1]))).unwrap_or(0);
    let mut rotated: Vec<[f64; 2]> = (0..open_len).map(|k| ring[(start + k) % open_len]).collect();
    if let Some(f) = rotated.first().copied() {
        rotated.push(f);
    }
    let ring = &rotated[..];
    // Split at the point farthest from the first, so each half is an open line.
    let first = ring.first().copied().unwrap_or([0.0, 0.0]);
    let far = ring.iter().enumerate().max_by(|a, b| d2(*a.1, first).total_cmp(&d2(*b.1, first))).map_or(0, |(i, _)| i);
    let a = simplify(ring.get(..=far).unwrap_or(&[]), tol);
    let b = simplify(ring.get(far..).unwrap_or(&[]), tol);
    let mut out = a;
    out.extend(b.into_iter().skip(1));
    if out.len() < 4 { ring.to_vec() } else { out }
}

fn d2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// An open line simplified to `tol` (Douglas–Peucker), its ends kept.
pub fn simplify(line: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    if let Some(k) = keep.first_mut() {
        *k = true;
    }
    if let Some(k) = keep.last_mut() {
        *k = true;
    }
    let mut stack = vec![(0usize, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (line[a], line[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let mut best = (0.0, a);
        for (k, p) in line.iter().enumerate().take(b).skip(a + 1) {
            let d = if len > 0.0 { ((p[0] - pa[0]) * dy - (p[1] - pa[1]) * dx).abs() / len } else { d2(*p, pa).sqrt() };
            if d > best.0 {
                best = (d, k);
            }
        }
        if best.0 > tol {
            if let Some(k) = keep.get_mut(best.1) {
                *k = true;
            }
            stack.push((a, best.1));
            stack.push((best.1, b));
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Thins a mask to lines one cell wide (Zhang & Suen 1984).
pub fn skeleton(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut m: Vec<bool> = mask.to_vec();
    m.resize(w * h, false);
    let at = |m: &[bool], c: i64, r: i64| {
        c >= 0 && r >= 0 && c < w as i64 && r < h as i64 && m.get(r as usize * w + c as usize).copied().unwrap_or(false)
    };
    for _ in 0..10_000 {
        let mut changed = false;
        for step in 0..2 {
            let mut clear = Vec::new();
            for r in 0..h as i64 {
                for c in 0..w as i64 {
                    if !at(&m, c, r) {
                        continue;
                    }
                    // P2..P9 clockwise from north.
                    let p = [
                        at(&m, c, r - 1),
                        at(&m, c + 1, r - 1),
                        at(&m, c + 1, r),
                        at(&m, c + 1, r + 1),
                        at(&m, c, r + 1),
                        at(&m, c - 1, r + 1),
                        at(&m, c - 1, r),
                        at(&m, c - 1, r - 1),
                    ];
                    let b = p.iter().filter(|v| **v).count();
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    let a = (0..8).filter(|&k| !p[k] && p[(k + 1) % 8]).count();
                    if a != 1 {
                        continue;
                    }
                    let (p2, p4, p6, p8) = (p[0], p[2], p[4], p[6]);
                    let ok = if step == 0 { !(p2 && p4 && p6) && !(p4 && p6 && p8) } else { !(p2 && p4 && p8) && !(p2 && p6 && p8) };
                    if ok {
                        clear.push(r as usize * w + c as usize);
                    }
                }
            }
            changed |= !clear.is_empty();
            for k in clear {
                if let Some(v) = m.get_mut(k) {
                    *v = false;
                }
            }
        }
        if !changed {
            break;
        }
    }
    m
}

/// A skeleton's lines, from end to end or junction to junction, in map coordinates (cell centres),
/// those shorter than `min_len` metres that end freely left out, simplified to `tol`.
pub fn skeleton_lines(sk: &[bool], g: &Grid, min_len: f64, tol: f64) -> Vec<Vec<[f64; 2]>> {
    let (w, h) = (g.w, g.h);
    let on =
        |c: i64, r: i64| c >= 0 && r >= 0 && c < w as i64 && r < h as i64 && sk.get(r as usize * w + c as usize).copied().unwrap_or(false);
    let nbrs = |c: i64, r: i64| -> Vec<(i64, i64)> {
        let mut v = Vec::with_capacity(8);
        for dr in -1..=1 {
            for dc in -1..=1 {
                if (dc, dr) != (0, 0) && on(c + dc, r + dr) {
                    v.push((c + dc, r + dr));
                }
            }
        }
        v
    };
    let node = |c: i64, r: i64| nbrs(c, r).len() != 2;
    let mut seen: std::collections::HashSet<((i64, i64), (i64, i64))> = std::collections::HashSet::new();
    let mut lines: Vec<(Vec<(i64, i64)>, bool)> = Vec::new();
    let walk = |start: (i64, i64),
                first: (i64, i64),
                seen: &mut std::collections::HashSet<((i64, i64), (i64, i64))>|
     -> Option<(Vec<(i64, i64)>, bool)> {
        if seen.contains(&(start, first)) {
            return None;
        }
        let mut path = vec![start, first];
        seen.insert((start, first));
        seen.insert((first, start));
        let (mut prev, mut at) = (start, first);
        for _ in 0..(w * h) {
            if node(at.0, at.1) || at == start {
                break;
            }
            let Some(nx) = nbrs(at.0, at.1).into_iter().find(|n| *n != prev && !seen.contains(&(at, *n))) else { break };
            seen.insert((at, nx));
            seen.insert((nx, at));
            path.push(nx);
            prev = at;
            at = nx;
        }
        let free = nbrs(start.0, start.1).len() == 1 || nbrs(at.0, at.1).len() == 1;
        Some((path, free))
    };
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            if on(c, r) && node(c, r) {
                for n in nbrs(c, r) {
                    if let Some(l) = walk((c, r), n, &mut seen) {
                        lines.push(l);
                    }
                }
            }
        }
    }
    // Loops without a junction.
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            if on(c, r) && !node(c, r) {
                for n in nbrs(c, r) {
                    if let Some(l) = walk((c, r), n, &mut seen) {
                        lines.push(l);
                    }
                }
            }
        }
    }
    lines
        .into_iter()
        .filter_map(|(path, free)| {
            let pts: Vec<[f64; 2]> =
                path.iter().map(|&(c, r)| [g.left + (c as f64 + 0.5) * g.cell, g.top - (r as f64 + 0.5) * g.cell]).collect();
            let len: f64 = pts.windows(2).map(|w| if let [a, b] = w { d2(*a, *b).sqrt() } else { 0.0 }).sum();
            (len >= min_len || !free && len > 0.0).then(|| simplify(&pts, tol))
        })
        .filter(|l| l.len() >= 2)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_with_a_hole_outlines_as_one_polygon() {
        let mut g = Grid::new(0.0, 0.0, 9.9, 9.9, 1.0);
        let (w, h) = (g.w, g.h);
        let mut mask = vec![false; w * h];
        for r in 2..8 {
            for c in 2..8 {
                if !(4..6).contains(&r) || !(4..6).contains(&c) {
                    mask[r * w + c] = true;
                }
            }
        }
        g.v = mask.iter().map(|m| if *m { 1.0 } else { f32::NAN }).collect();
        let (labels, n) = components(&mask, w, h);
        assert_eq!(n, 1);
        let polys = outline(&labels, 1, &g, 0.01);
        assert_eq!(polys.len(), 1);
        assert_eq!(polys[0].len(), 2, "the hole");
        assert!((signed_area(&polys[0][0]) - 36.0).abs() < 1e-9);
        assert!((signed_area(&polys[0][1]) + 4.0).abs() < 1e-9);
        assert_eq!(polys[0][0].len(), 5, "a square, simplified");
    }

    #[test]
    fn a_bar_thins_to_its_centre_line() {
        let g = Grid::new(0.0, 0.0, 39.9, 9.9, 1.0);
        let (w, h) = (g.w, g.h);
        let mut mask = vec![false; w * h];
        for r in 3..7 {
            for c in 2..38 {
                mask[r * w + c] = true;
            }
        }
        let sk = skeleton(&mask, w, h);
        let lines = skeleton_lines(&sk, &g, 3.0, 0.5);
        assert_eq!(lines.len(), 1);
        let len: f64 = lines[0].windows(2).map(|w| d2(w[0], w[1]).sqrt()).sum();
        assert!(len > 28.0, "{len}");
    }

    #[test]
    fn min_and_max_filters_and_fill() {
        let mut g = Grid::new(0.0, 0.0, 9.9, 0.5, 1.0);
        for c in 0..10 {
            g.set(c, 0, c as f32);
        }
        let lo = g.extreme(1, false);
        assert_eq!((lo.at(0, 0), lo.at(5, 0), lo.at(9, 0)), (0.0, 4.0, 8.0));
        let hi = g.extreme(2, true);
        assert_eq!((hi.at(0, 0), hi.at(5, 0), hi.at(9, 0)), (2.0, 7.0, 9.0));
        g.set(4, 0, f32::NAN);
        g.fill(5);
        assert_eq!(g.at(4, 0), 4.0);
    }
}
