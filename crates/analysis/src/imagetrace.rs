//! A picture traced into areas: its colours brought down to a few, each colour's cells outlined.
//!
//! The colours are found by k-means (S. Lloyd, "Least squares quantization in PCM", IEEE
//! Transactions on Information Theory 28(2), 1982) over a coarse histogram, started from the
//! commonest colour and then the ones both common and far from those taken. An area's outline
//! follows the edges between its cells and the others, so a hole is an outline of its own.

use std::collections::HashMap;

/// A picture's cells, row by row: its colour, or `None` where it is see-through.
pub type Cells = [Option<[u8; 3]>];

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(&b).map(|(x, y)| (x - y) * (x - y)).sum()
}

/// `cells` in at most `count` colours: the colours, and each cell's place in them.
pub fn quantize(cells: &Cells, count: usize) -> (Vec<[u8; 3]>, Vec<Option<usize>>) {
    // Sixteen steps a channel, each bin its cells' mean colour and how many they are.
    let mut bins: Vec<([f64; 3], f64)> = vec![([0.0; 3], 0.0); 4096];
    let bin = |c: [u8; 3]| (usize::from(c[0] >> 4) << 8) | (usize::from(c[1] >> 4) << 4) | usize::from(c[2] >> 4);
    for c in cells.iter().flatten() {
        if let Some((sum, n)) = bins.get_mut(bin(*c)) {
            sum.iter_mut().zip(c).for_each(|(s, v)| *s += f64::from(*v));
            *n += 1.0;
        }
    }
    let used: Vec<([f64; 3], f64)> = bins.into_iter().filter(|(_, n)| *n > 0.0).map(|(s, n)| (s.map(|v| v / n), n)).collect();
    let mut centres: Vec<[f64; 3]> = Vec::new();
    while centres.len() < count.max(1) {
        // The commonest first; then common and far from those taken.
        let score = |(c, n): &([f64; 3], f64)| centres.iter().map(|k| far(*c, *k)).fold(2e5, f64::min) * n;
        let Some(next) = used.iter().max_by(|a, b| score(a).total_cmp(&score(b))) else { break };
        if score(next) <= 0.0 {
            break;
        }
        let next = next.0;
        centres.push(next);
    }
    let nearest = |centres: &[[f64; 3]], c: [f64; 3]| {
        centres.iter().enumerate().min_by(|a, b| far(*a.1, c).total_cmp(&far(*b.1, c))).map_or(0, |(i, _)| i)
    };
    for _ in 0..10 {
        let mut sums = vec![([0.0; 3], 0.0); centres.len()];
        for (c, n) in &used {
            if let Some((sum, all)) = sums.get_mut(nearest(&centres, *c)) {
                sum.iter_mut().zip(c).for_each(|(s, v)| *s += v * n);
                *all += n;
            }
        }
        for (k, (sum, all)) in centres.iter_mut().zip(sums) {
            if all > 0.0 {
                *k = sum.map(|v| v / all);
            }
        }
    }
    let places = cells.iter().map(|c| c.map(|c| nearest(&centres, c.map(f64::from)))).collect();
    (centres.into_iter().map(|c| c.map(|v| v.round().clamp(0.0, 255.0) as u8)).collect(), places)
}

/// The outlines of the cells on in `mask` (`w` × `h`, row by row), in cells from its top left:
/// each closed (its first point not repeated), an area's and its holes' alike. Cells that only
/// touch at a corner are apart.
pub fn outlines(mask: &[bool], w: usize, h: usize) -> Vec<Vec<(f64, f64)>> {
    if mask.len() < w.saturating_mul(h) {
        return Vec::new();
    }
    let on = |c: i64, r: i64| c >= 0 && r >= 0 && (c as usize) < w && (r as usize) < h && mask[r as usize * w + c as usize];
    // Each edge with a cell on at its right and one off at its left, from its start.
    let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    let mut starts = Vec::new();
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            if !on(c, r) {
                continue;
            }
            for (beside, from, to) in [
                (on(c, r - 1), (c, r), (c + 1, r)),
                (on(c + 1, r), (c + 1, r), (c + 1, r + 1)),
                (on(c, r + 1), (c + 1, r + 1), (c, r + 1)),
                (on(c - 1, r), (c, r + 1), (c, r)),
            ] {
                if !beside {
                    next.entry(from).or_default().push(to);
                    starts.push(from);
                }
            }
        }
    }
    let mut all = Vec::new();
    for start in starts {
        let mut line = Vec::new();
        let (mut at, mut dir) = (start, (0i64, 0i64));
        while let Some(ways) = next.get_mut(&at).filter(|w| !w.is_empty()) {
            // Where two areas touch at a corner, the turn that stays with this one: to the right.
            let right = (-dir.1, dir.0);
            let i = ways.iter().position(|t| (t.0 - at.0, t.1 - at.1) == right).unwrap_or(0);
            let to = ways.swap_remove(i);
            let step = (to.0 - at.0, to.1 - at.1);
            if step != dir {
                line.push((at.0 as f64, at.1 as f64));
            }
            (at, dir) = (to, step);
            if at == start {
                break;
            }
        }
        if line.len() > 3 {
            all.push(line);
        }
    }
    all
}

/// An outline's area in cells, negative for a hole's.
pub fn area(line: &[(f64, f64)]) -> f64 {
    let n = line.len();
    (0..n).filter_map(|i| Some((line.get(i)?, line.get((i + 1) % n)?))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_an_area_and_a_hole_and_colours_are_told_apart() {
        // A 6 by 6 square with a 2 by 2 hole, in a 10 by 10 picture.
        let mask: Vec<bool> = (0..100)
            .map(|i| (i % 10, i / 10))
            .map(|(c, r)| (2..8).contains(&c) && (2..8).contains(&r) && !((4..6).contains(&c) && (4..6).contains(&r)))
            .collect();
        let mut areas: Vec<f64> = outlines(&mask, 10, 10).iter().map(|l| area(l)).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, vec![-4.0, 36.0]);
        // Two cells touching at a corner are two areas.
        assert_eq!(outlines(&[true, false, false, true], 2, 2).len(), 2);
        let colour = |i: i32| match i {
            0..60 => Some([250, 250, 250]),
            60..80 => Some([200, 20, 30]),
            80..90 => Some([20, 40, 200]),
            _ => None,
        };
        let cells: Vec<Option<[u8; 3]>> = (0..91).map(colour).collect();
        let (colours, at) = quantize(&cells, 3);
        assert_eq!(colours.len(), 3);
        assert_eq!(colours[0], [250, 250, 250], "the commonest first");
        assert!(at[0] != at[65] && at[65] != at[85] && at[0] != at[85] && at[90].is_none());
        assert_eq!(quantize(&[None; 4], 3).1, vec![None; 4]);
    }
}
