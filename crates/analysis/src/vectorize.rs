//! Raster to vector: lines traced along the middle of a raster's line work (roads, rivers,
//! contour lines and boundaries scanned from a paper map), as centreline vectorization does.
//!
//! The cells on are thinned to one cell wide by Zhang and Suen's parallel thinning (T. Y. Zhang
//! and C. Y. Suen, "A fast parallel algorithm for thinning digital patterns", Communications of
//! the ACM 27(3), 1984), the skeleton is followed from end to end and junction to junction into
//! lines, and each line is simplified by Douglas and Peucker's method (1973).

use std::collections::HashSet;

use crate::control;

/// The eight neighbours of a cell, clockwise from north, as (column, row) steps.
const AROUND: [(i64, i64); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

fn at(mask: &[bool], w: usize, h: usize, c: i64, r: i64) -> bool {
    c >= 0 && r >= 0 && (c as usize) < w && (r as usize) < h && mask.get(r as usize * w + c as usize).copied().unwrap_or(false)
}

/// Thins `mask` (`w` × `h` cells, row by row) to one cell wide in place, keeping its lines
/// connected and their ends. Looks at Cancel between passes; false when cancelled.
pub fn thin(mask: &mut [bool], w: usize, h: usize) -> bool {
    if mask.len() < w.saturating_mul(h) {
        return true;
    }
    let mut gone = Vec::new();
    loop {
        let mut changed = false;
        for step in 0..2 {
            if control::stop_requested() {
                return false;
            }
            gone.clear();
            for r in 0..h {
                for c in 0..w {
                    if !mask[r * w + c] {
                        continue;
                    }
                    let (ci, ri) = (c as i64, r as i64);
                    let n: [bool; 8] = std::array::from_fn(|i| AROUND.get(i).is_some_and(|(dc, dr)| at(mask, w, h, ci + dc, ri + dr)));
                    let b = n.iter().filter(|x| **x).count();
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    // How many times the ring of neighbours goes from off to on.
                    let a = (0..8).filter(|i| !n[*i] && n[(i + 1) % 8]).count();
                    if a != 1 {
                        continue;
                    }
                    // P2 P4 P6 and P4 P6 P8 in the first pass, P2 P4 P8 and P2 P6 P8 in the second
                    // (north 0, east 2, south 4, west 6).
                    let (x, y) =
                        if step == 0 { (n[0] && n[2] && n[4], n[2] && n[4] && n[6]) } else { (n[0] && n[2] && n[6], n[0] && n[4] && n[6]) };
                    if !x && !y {
                        gone.push(r * w + c);
                    }
                }
            }
            for i in &gone {
                mask[*i] = false;
            }
            changed |= !gone.is_empty();
        }
        if !changed {
            return true;
        }
    }
}

/// The lines of a one-cell-wide skeleton, as (column, row) of cell centres: each from an end or
/// junction to the next, and closed loops whole. None when cancelled.
pub fn trace(mask: &[bool], w: usize, h: usize) -> Option<Vec<Vec<(f64, f64)>>> {
    let on = |c: i64, r: i64| at(mask, w, h, c, r);
    let neighbours =
        |c: i64, r: i64| -> Vec<(i64, i64)> { AROUND.iter().map(|(dc, dr)| (c + dc, r + dr)).filter(|(x, y)| on(*x, *y)).collect() };
    let key = |a: (i64, i64), b: (i64, i64)| if a <= b { (a, b) } else { (b, a) };
    let mut used: HashSet<((i64, i64), (i64, i64))> = HashSet::new();
    let mut lines = Vec::new();
    let centre = |p: (i64, i64)| (p.0 as f64 + 0.5, p.1 as f64 + 0.5);
    let walk = |start: (i64, i64), first: (i64, i64), used: &mut HashSet<((i64, i64), (i64, i64))>| -> Vec<(f64, f64)> {
        let mut line = vec![centre(start), centre(first)];
        used.insert(key(start, first));
        let (mut prev, mut cur) = (start, first);
        loop {
            if cur == start {
                break;
            }
            let next: Vec<(i64, i64)> = neighbours(cur.0, cur.1).into_iter().filter(|n| *n != prev).collect();
            if next.len() != 1 {
                break;
            }
            let n = next[0];
            if !used.insert(key(cur, n)) {
                break;
            }
            line.push(centre(n));
            (prev, cur) = (cur, n);
        }
        line
    };
    // From the ends and junctions.
    for r in 0..h as i64 {
        if control::stop_requested() {
            return None;
        }
        for c in 0..w as i64 {
            if !on(c, r) {
                continue;
            }
            let ns = neighbours(c, r);
            if ns.len() == 2 {
                continue;
            }
            for n in ns {
                if !used.contains(&key((c, r), n)) {
                    lines.push(walk((c, r), n, &mut used));
                }
            }
        }
    }
    // What is left is loops: each from any of its cells round to it again.
    for r in 0..h as i64 {
        if control::stop_requested() {
            return None;
        }
        for c in 0..w as i64 {
            if !on(c, r) {
                continue;
            }
            if let Some(n) = neighbours(c, r).into_iter().find(|n| !used.contains(&key((c, r), *n))) {
                lines.push(walk((c, r), n, &mut used));
            }
        }
    }
    Some(lines)
}

/// `line` with the points that lie within `tolerance` of the line between their neighbours left
/// out, by Douglas and Peucker's method; its ends always kept.
pub fn simplify(line: &[(f64, f64)], tolerance: f64) -> Vec<(f64, f64)> {
    if line.len() < 3 || tolerance <= 0.0 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0usize, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p, q) = (line[a], line[b]);
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let len = (dx * dx + dy * dy).sqrt();
        let dist = |x: (f64, f64)| {
            if len == 0.0 { ((x.0 - p.0).powi(2) + (x.1 - p.1).powi(2)).sqrt() } else { ((x.0 - p.0) * dy - (x.1 - p.1) * dx).abs() / len }
        };
        let (far, d) = (a + 1..b).map(|i| (i, dist(line[i]))).fold((a, -1.0), |m, x| if x.1 > m.1 { x } else { m });
        if d > tolerance {
            keep[far] = true;
            stack.push((a, far));
            stack.push((far, b));
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// A line's length in cells.
pub fn length(line: &[(f64, f64)]) -> f64 {
    line.windows(2).map(|s| ((s[1].0 - s[0].0).powi(2) + (s[1].1 - s[0].1).powi(2)).sqrt()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thick_stroke_becomes_one_line() {
        // A bar 3 cells thick and 20 long, and a lone ring of cells.
        let (w, h) = (30, 14);
        let mut m = vec![false; w * h];
        for r in 2..5 {
            for c in 2..22 {
                m[r * w + c] = true;
            }
        }
        for (c, r) in [(10, 9), (11, 9), (12, 9), (12, 10), (12, 11), (11, 11), (10, 11), (10, 10)] {
            m[r * w + c] = true;
        }
        assert!(thin(&mut m, w, h));
        let left: usize = (0..5).map(|r| (0..w).filter(|c| m[r * w + c]).count()).sum();
        assert!((14..=26).contains(&left), "about one cell wide: {left} of 60 cells left");
        let lines = trace(&m, w, h).unwrap_or_default();
        assert!(!lines.is_empty());
        let longest = lines.iter().map(|l| length(l)).fold(0.0, f64::max);
        assert!(longest > 14.0, "{longest}");
        let straight = simplify(&[(0.0, 0.0), (1.0, 0.05), (2.0, 0.0), (3.0, 2.0)], 0.5);
        assert_eq!(straight, vec![(0.0, 0.0), (2.0, 0.0), (3.0, 2.0)]);
    }
}
