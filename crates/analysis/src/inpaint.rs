//! Filling a raster's holes from what is round them, and taking out its spikes and pits: Spot
//! Heal and Patch in Raster Paint, and Fill Voids and Spikes for a DEM's voids.
//!
//! The fill is the pull-push method of Gortler, Grzeszczuk, Szeliski and Cohen ("The Lumigraph",
//! SIGGRAPH 1996): the known values averaged down a pyramid until every cell has one, then each
//! level's empty cells take their parent's value, smoothed by a few Gauss-Seidel passes (the
//! membrane a Laplace fill gives), finest last. It takes time in step with the cells.

use crate::control::{self, Cancelled};

/// One level of the pyramid: its size, its values, and which are known (given, or averaged from
/// given ones below).
struct Level {
    w: usize,
    h: usize,
    val: Vec<f32>,
    known: Vec<bool>,
}

/// The passes of smoothing at each level.
const PASSES: usize = 6;

/// Fills the cells of `values` (`w` × `h`) where `unknown` is set from the cells round them that
/// are not unknown and hold data (`valid`). Cells neither unknown nor valid are left as they are.
/// How many were filled: none when no cell is known.
pub fn fill(values: &mut [f32], w: usize, h: usize, unknown: &[bool], valid: &dyn Fn(f32) -> bool) -> Result<usize, Cancelled> {
    let n = w.saturating_mul(h);
    if n == 0 || values.len() != n || unknown.len() != n {
        return Ok(0);
    }
    let known: Vec<bool> = values.iter().zip(unknown).map(|(v, u)| !u && valid(*v)).collect();
    if !known.iter().any(|k| *k) || !unknown.iter().any(|u| *u) {
        return Ok(0);
    }
    let val: Vec<f32> = values.iter().zip(&known).map(|(v, k)| if *k { *v } else { 0.0 }).collect();
    let mut levels = vec![Level { w, h, val, known }];
    // Push: each level the mean of the known cells under each of its own.
    loop {
        control::check()?;
        let Some(l) = levels.last() else { break };
        if (l.w == 1 && l.h == 1) || l.known.iter().all(|k| *k) {
            break;
        }
        let (cw, ch) = (l.w.div_ceil(2), l.h.div_ceil(2));
        let mut val = vec![0.0f32; cw * ch];
        let mut known = vec![false; cw * ch];
        for y in 0..ch {
            for x in 0..cw {
                let (mut sum, mut count) = (0.0f64, 0u32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (fx, fy) = (2 * x + dx, 2 * y + dy);
                    if fx < l.w && fy < l.h && l.known.get(fy * l.w + fx).copied().unwrap_or(false) {
                        sum += f64::from(l.val.get(fy * l.w + fx).copied().unwrap_or(0.0));
                        count += 1;
                    }
                }
                if count > 0 {
                    val[y * cw + x] = (sum / f64::from(count)) as f32;
                    known[y * cw + x] = true;
                }
            }
        }
        levels.push(Level { w: cw, h: ch, val, known });
    }
    // Pull: each level's empty cells from the level above, then smoothed, finest last.
    for k in (0..levels.len().saturating_sub(1)).rev() {
        control::check()?;
        let (fine, coarse) = levels.split_at_mut(k + 1);
        let (Some(f), Some(c)) = (fine.last_mut(), coarse.first()) else { continue };
        for y in 0..f.h {
            for x in 0..f.w {
                let i = y * f.w + x;
                if !f.known.get(i).copied().unwrap_or(true) {
                    f.val[i] = c.val.get((y / 2) * c.w + x / 2).copied().unwrap_or(0.0);
                }
            }
        }
        relax(f, if k == 0 { PASSES * 2 } else { PASSES });
    }
    let Some(top) = levels.first() else { return Ok(0) };
    let mut filled = 0;
    for (i, v) in values.iter_mut().enumerate() {
        if unknown.get(i).copied().unwrap_or(false)
            && let Some(f) = top.val.get(i)
        {
            *v = *f;
            filled += 1;
        }
    }
    Ok(filled)
}

/// Gauss-Seidel passes over a level's empty cells: each the mean of its four neighbours.
fn relax(l: &mut Level, passes: usize) {
    for _ in 0..passes {
        for y in 0..l.h {
            for x in 0..l.w {
                let i = y * l.w + x;
                if l.known.get(i).copied().unwrap_or(true) {
                    continue;
                }
                let (mut sum, mut count) = (0.0f32, 0.0f32);
                let mut add = |j: usize| {
                    if let Some(v) = l.val.get(j) {
                        sum += *v;
                        count += 1.0;
                    }
                };
                if x > 0 {
                    add(i - 1);
                }
                if x + 1 < l.w {
                    add(i + 1);
                }
                if y > 0 {
                    add(i - l.w);
                }
                if y + 1 < l.h {
                    add(i + l.w);
                }
                if count > 0.0
                    && let Some(v) = l.val.get_mut(i)
                {
                    *v = sum / count;
                }
            }
        }
    }
}

/// The holes in a band to fill: its runs of no-data (`valid` false), four-connected, of at most
/// `most` cells and not touching the band's edge (a scene's border, not a void). The cells to
/// fill, and how many holes were left as too large and how many as at the edge.
pub fn voids(values: &[f32], w: usize, h: usize, most: usize, valid: &dyn Fn(f32) -> bool) -> Result<(Vec<bool>, usize, usize), Cancelled> {
    let n = w.saturating_mul(h);
    let mut out = vec![false; n];
    if values.len() != n {
        return Ok((out, 0, 0));
    }
    let mut seen = vec![false; n];
    let (mut large, mut edge) = (0, 0);
    let mut stack = Vec::new();
    let mut region = Vec::new();
    for start in 0..n {
        if start.is_multiple_of(w.max(1) * 64) {
            control::check()?;
        }
        if seen[start] || values.get(start).is_none_or(|v| valid(*v)) {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        region.clear();
        let mut touches = false;
        while let Some(i) = stack.pop() {
            region.push(i);
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                touches = true;
            }
            let mut near = [None; 4];
            if x > 0 {
                near[0] = Some(i - 1);
            }
            if x + 1 < w {
                near[1] = Some(i + 1);
            }
            if y > 0 {
                near[2] = Some(i - w);
            }
            if y + 1 < h {
                near[3] = Some(i + w);
            }
            for j in near.into_iter().flatten() {
                if !seen[j] && values.get(j).is_some_and(|v| !valid(*v)) {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        if touches {
            edge += 1;
        } else if region.len() > most {
            large += 1;
        } else {
            for i in &region {
                out[*i] = true;
            }
        }
    }
    Ok((out, large, edge))
}

/// Takes out spikes and pits: each cell more than `threshold` from the median of its eight
/// neighbours that hold data (five at least) takes that median. How many did.
pub fn despike(values: &mut [f32], w: usize, h: usize, threshold: f32, valid: &dyn Fn(f32) -> bool) -> Result<usize, Cancelled> {
    if values.len() != w.saturating_mul(h) || threshold.is_nan() || threshold <= 0.0 {
        return Ok(0);
    }
    let src = values.to_vec();
    let mut changed = 0;
    let mut near = Vec::with_capacity(8);
    for y in 0..h {
        if y.is_multiple_of(64) {
            control::check()?;
        }
        for x in 0..w {
            let i = y * w + x;
            let Some(v) = src.get(i).copied().filter(|v| valid(*v)) else { continue };
            near.clear();
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if (dx, dy) == (0, 0) || nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    if let Some(u) = src.get(ny as usize * w + nx as usize).copied().filter(|u| valid(*u)) {
                        near.push(u);
                    }
                }
            }
            if near.len() < 5 {
                continue;
            }
            near.sort_by(f32::total_cmp);
            let m = near.len();
            let median = if m % 2 == 1 { near[m / 2] } else { (near[m / 2 - 1] + near[m / 2]) / 2.0 };
            if (v - median).abs() > threshold
                && let Some(o) = values.get_mut(i)
            {
                *o = median;
                changed += 1;
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_is_filled_smoothly_between_its_sides() {
        // A slope from 0 on the left to 90 on the right, with a hole in the middle.
        let (w, h) = (10, 10);
        let mut v: Vec<f32> = (0..w * h).map(|i| (i % w) as f32 * 10.0).collect();
        let mut unknown = vec![false; w * h];
        for y in 3..7 {
            for x in 3..7 {
                unknown[y * w + x] = true;
                v[y * w + x] = -9999.0;
            }
        }
        let n = fill(&mut v, w, h, &unknown, &|x| x > -9000.0).unwrap();
        assert_eq!(n, 16);
        for y in 3..7 {
            for x in 3..7 {
                let got = v[y * w + x];
                assert!((got - x as f32 * 10.0).abs() < 15.0, "({x}, {y}): {got}");
            }
        }
        assert!(v[3 * w + 3] < v[3 * w + 6], "it keeps the slope");
        // Nothing known: nothing filled.
        let mut none = vec![-9999.0; 4];
        assert_eq!(fill(&mut none, 2, 2, &[true; 4], &|x| x > -9000.0).unwrap(), 0);
    }

    #[test]
    fn voids_inside_are_found_and_spikes_taken_out() {
        let (w, h) = (8, 8);
        let mut v = vec![5.0f32; w * h];
        v[3 * w + 3] = f32::NAN;
        v[3 * w + 4] = f32::NAN;
        v[0] = f32::NAN;
        for x in 0..4 {
            v[6 * w + x + 2] = f32::NAN;
        }
        let (holes, large, edge) = voids(&v, w, h, 2, &|x| x.is_finite()).unwrap();
        assert!(holes[3 * w + 3] && holes[3 * w + 4]);
        assert!(!holes[0], "at the edge");
        assert_eq!((large, edge), (1, 1));
        let mut d = vec![10.0f32; 25];
        d[12] = 100.0;
        d[6] = -50.0;
        assert_eq!(despike(&mut d, 5, 5, 20.0, &|x| x.is_finite()).unwrap(), 2);
        assert_eq!(d[12], 10.0);
        assert_eq!(d[6], 10.0);
    }
}
