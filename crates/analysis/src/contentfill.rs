//! Content-aware fill: a hole in a raster filled with patches of its surroundings, so the fill
//! carries their texture (fields, forest, the grain of terrain) rather than a smooth membrane.
//!
//! The method is exemplar-based inpainting (Criminisi, Pérez and Toyama, "Region Filling and
//! Object Removal by Exemplar-Based Image Inpainting", IEEE Transactions on Image Processing
//! 13(9), 2004): the hole is filled from its edge inwards, the edge point with the most known
//! pixels and the strongest structure round it first; each time, the known patch that best
//! matches what is known round that point (least squared difference, over every band) is copied
//! into its unknown pixels. The search tries a sample of the known patches spread over the
//! window and then every patch near the best, as PatchMatch's random search does (Barnes,
//! Shechtman, Finkelstein and Goldman, SIGGRAPH 2009), so the time stays in step with the hole.
//!
//! With `relative`, patches are matched and copied by their shape, not their level: each patch
//! less its mean, put on the mean of what is known round the point. A DEM's texture is copied that
//! way without steps where heights differ.

use crate::control::{self, Cancelled};

/// The patches sampled at each fill step, before the search near the best.
const SAMPLES: usize = 3000;
/// How far round the best sampled patch every patch is tried.
const NEAR: i64 = 4;

/// A fill's settings: the patch's half-size and whether patches go by shape alone.
#[derive(Clone, Copy)]
pub struct Settings {
    pub radius: usize,
    pub relative: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { radius: 4, relative: false }
    }
}

/// Fills the cells of `bands` (each `w` × `h`, the same cells) where `unknown` is set, from the
/// known cells round them (not unknown, every band holding data by `valid`). How many were filled:
/// none when there is no whole known patch to copy from.
pub fn fill(
    bands: &mut [Vec<f32>],
    w: usize,
    h: usize,
    unknown: &[bool],
    valid: &dyn Fn(f32) -> bool,
    settings: Settings,
) -> Result<usize, Cancelled> {
    let n = w.saturating_mul(h);
    if n == 0 || unknown.len() != n || bands.is_empty() || bands.iter().any(|b| b.len() != n) {
        return Ok(0);
    }
    let r = settings.radius.clamp(1, 12) as i64;
    let (wi, hi) = (w as i64, h as i64);
    // Known: not to fill, and holding data in every band.
    let mut known: Vec<bool> = (0..n).map(|i| !unknown[i] && bands.iter().all(|b| valid(b[i]))).collect();
    let mut todo: Vec<bool> = unknown.to_vec();
    let mut left = todo.iter().filter(|t| **t).count();
    if left == 0 {
        return Ok(0);
    }
    // Each band's spread, so every band weighs alike in the match.
    let scale: Vec<f64> = bands
        .iter()
        .map(|b| {
            let vals: Vec<f64> = (0..n).filter(|i| known[*i]).map(|i| f64::from(b[i])).collect();
            let m = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
            let var = vals.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / vals.len().max(1) as f64;
            if var > 0.0 { 1.0 / var.sqrt() } else { 1.0 }
        })
        .collect();
    // The patches to copy from: centres whose patch is all known (fixed from the start).
    let whole = |known: &[bool], x: i64, y: i64| -> bool {
        if x < r || y < r || x + r >= wi || y + r >= hi {
            return false;
        }
        (-r..=r).all(|dy| (-r..=r).all(|dx| known[((y + dy) * wi + x + dx) as usize]))
    };
    let mut sources = Vec::new();
    for y in r..hi - r {
        if y.is_multiple_of(64) {
            control::check()?;
        }
        for x in r..wi - r {
            if whole(&known, x, y) {
                sources.push((x, y));
            }
        }
    }
    if sources.is_empty() {
        return Ok(0);
    }
    let is_source = {
        let mut m = vec![false; n];
        for (x, y) in &sources {
            m[(*y * wi + *x) as usize] = true;
        }
        m
    };
    // Confidence: 1 where known, 0 where to fill; a filled cell takes its step's.
    let mut confidence: Vec<f32> = known.iter().map(|k| if *k { 1.0 } else { 0.0 }).collect();
    // Structure: the gradient's size over the known cells (the first band), at most 1.
    let structure: Vec<f32> = {
        let b = &bands[0];
        let mut g = vec![0.0f32; n];
        let mut most = 0.0f32;
        for y in 1..h.saturating_sub(1) {
            for x in 1..w.saturating_sub(1) {
                let i = y * w + x;
                if [i, i - 1, i + 1, i - w, i + w].iter().all(|j| known[*j]) {
                    let v = ((b[i + 1] - b[i - 1]).powi(2) + (b[i + w] - b[i - w]).powi(2)).sqrt();
                    g[i] = v;
                    most = most.max(v);
                }
            }
        }
        if most > 0.0 {
            g.iter_mut().for_each(|v| *v /= most);
        }
        g
    };
    // The hole's box: its edge is always inside it.
    let (mut hx0, mut hy0, mut hx1, mut hy1) = (wi, hi, -1i64, -1i64);
    for (i, t) in todo.iter().enumerate() {
        if *t {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            (hx0, hy0, hx1, hy1) = (hx0.min(x), hy0.min(y), hx1.max(x), hy1.max(y));
        }
    }
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut filled = 0usize;
    let mut steps = 0usize;
    while left > 0 {
        steps += 1;
        if steps.is_multiple_of(16) {
            control::check()?;
        }
        // The edge point to fill first: most confidence and structure round it.
        let mut best: Option<(f32, i64, i64)> = None;
        for y in hy0..=hy1 {
            for x in hx0..=hx1 {
                let i = (y * wi + x) as usize;
                if !todo[i] {
                    continue;
                }
                let edge = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| {
                    let (xx, yy) = (x + dx, y + dy);
                    xx >= 0 && yy >= 0 && xx < wi && yy < hi && known[(yy * wi + xx) as usize]
                });
                if !edge {
                    continue;
                }
                let (mut c, mut s, mut count) = (0.0f32, 0.0f32, 0.0f32);
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (xx, yy) = (x + dx, y + dy);
                        if xx < 0 || yy < 0 || xx >= wi || yy >= hi {
                            continue;
                        }
                        let j = (yy * wi + xx) as usize;
                        count += 1.0;
                        if known[j] {
                            c += confidence[j];
                            s = s.max(structure[j]);
                        }
                    }
                }
                let p = (c / count.max(1.0)) * (0.1 + s);
                if best.is_none_or(|b| p > b.0) {
                    best = Some((p, x, y));
                }
            }
        }
        // Nothing known touches what is left: it can't be reached.
        let Some((_, px, py)) = best else { break };
        let conf = {
            let (mut c, mut count) = (0.0f32, 0.0f32);
            for dy in -r..=r {
                for dx in -r..=r {
                    let (xx, yy) = (px + dx, py + dy);
                    if xx >= 0 && yy >= 0 && xx < wi && yy < hi {
                        count += 1.0;
                        let j = (yy * wi + xx) as usize;
                        if known[j] {
                            c += confidence[j];
                        }
                    }
                }
            }
            c / count.max(1.0)
        };
        // The target's known cells, and their means by band (for relative).
        let mut target = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                let (xx, yy) = (px + dx, py + dy);
                if xx >= 0 && yy >= 0 && xx < wi && yy < hi && known[(yy * wi + xx) as usize] {
                    target.push((dx, dy));
                }
            }
        }
        let means = |cx: i64, cy: i64, at: &[(i64, i64)]| -> Vec<f64> {
            bands
                .iter()
                .map(|b| at.iter().map(|(dx, dy)| f64::from(b[((cy + dy) * wi + cx + dx) as usize])).sum::<f64>() / at.len().max(1) as f64)
                .collect()
        };
        let target_mean = if settings.relative { means(px, py, &target) } else { vec![0.0; bands.len()] };
        let cost = |sx: i64, sy: i64, bound: f64| -> f64 {
            let src_mean = if settings.relative { means(sx, sy, &target) } else { vec![0.0; bands.len()] };
            let mut d = 0.0f64;
            for (dx, dy) in &target {
                let (t, s) = (((py + dy) * wi + px + dx) as usize, ((sy + dy) * wi + sx + dx) as usize);
                for (k, b) in bands.iter().enumerate() {
                    let e = ((f64::from(b[t]) - target_mean[k]) - (f64::from(b[s]) - src_mean[k])) * scale[k];
                    d += e * e;
                }
                if d >= bound {
                    return d;
                }
            }
            d
        };
        // The best patch: a sample spread over the sources, then every one near the best.
        let mut found = (f64::MAX, sources[0].0, sources[0].1);
        let tries = SAMPLES.min(sources.len());
        for k in 0..tries {
            let pick = if sources.len() <= SAMPLES { k } else { (rand() as usize) % sources.len() };
            let (sx, sy) = sources[pick];
            let d = cost(sx, sy, found.0);
            if d < found.0 {
                found = (d, sx, sy);
            }
        }
        let (_, bx, by) = found;
        for dy in -NEAR..=NEAR {
            for dx in -NEAR..=NEAR {
                let (sx, sy) = (bx + dx, by + dy);
                if sx < 0 || sy < 0 || sx >= wi || sy >= hi || !is_source[(sy * wi + sx) as usize] {
                    continue;
                }
                let d = cost(sx, sy, found.0);
                if d < found.0 {
                    found = (d, sx, sy);
                }
            }
        }
        let (_, sx, sy) = found;
        let shift = if settings.relative {
            let src = means(sx, sy, &target);
            target_mean.iter().zip(&src).map(|(t, s)| t - s).collect()
        } else {
            vec![0.0; bands.len()]
        };
        // Its cells copied into the target's unknown ones.
        let mut copied = 0;
        for dy in -r..=r {
            for dx in -r..=r {
                let (xx, yy) = (px + dx, py + dy);
                if xx < 0 || yy < 0 || xx >= wi || yy >= hi {
                    continue;
                }
                let t = (yy * wi + xx) as usize;
                if !todo[t] {
                    continue;
                }
                let s = ((sy + dy) * wi + sx + dx) as usize;
                for (k, b) in bands.iter_mut().enumerate() {
                    b[t] = (f64::from(b[s]) + shift[k]) as f32;
                }
                todo[t] = false;
                known[t] = true;
                confidence[t] = conf;
                copied += 1;
            }
        }
        if copied == 0 {
            break;
        }
        filled += copied;
        left -= copied;
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_in_stripes_is_filled_with_stripes() {
        // Vertical stripes, 2 cells wide: 0, 0, 10, 10, 0, 0, …
        let (w, h) = (40, 40);
        let stripe = |x: usize| if (x / 2).is_multiple_of(2) { 0.0 } else { 10.0 };
        let mut b: Vec<f32> = (0..w * h).map(|i| stripe(i % w)).collect();
        let mut unknown = vec![false; w * h];
        for y in 15..25 {
            for x in 15..25 {
                unknown[y * w + x] = true;
                b[y * w + x] = f32::NAN;
            }
        }
        let mut bands = vec![b];
        let n = fill(&mut bands, w, h, &unknown, &|v| v.is_finite(), Settings::default()).unwrap();
        assert_eq!(n, 100);
        let wrong = (15..25).flat_map(|y| (15..25).map(move |x| (x, y))).filter(|(x, y)| bands[0][y * w + x] != stripe(*x)).count();
        assert!(wrong < 10, "{wrong} of 100 cells off the stripes");
        // A slope's texture copied by shape: the fill keeps the slope's level.
        let mut slope: Vec<f32> = (0..w * h).map(|i| (i % w) as f32 * 5.0 + stripe(i / w)).collect();
        for y in 15..25 {
            for x in 15..25 {
                slope[y * w + x] = f32::NAN;
            }
        }
        let mut bands = vec![slope];
        fill(&mut bands, w, h, &unknown, &|v| v.is_finite(), Settings { radius: 4, relative: true }).unwrap();
        let v = bands[0][20 * w + 20];
        assert!((v - 100.0).abs() < 20.0, "{v}");
        // Nothing whole to copy from: nothing filled.
        let mut tiny = vec![vec![1.0f32, f32::NAN, 1.0, 1.0]];
        assert_eq!(fill(&mut tiny, 2, 2, &[false, true, false, false], &|v| v.is_finite(), Settings::default()).unwrap(), 0);
    }
}
