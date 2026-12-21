//! Whole-raster retouching: an elevation model smoothed with its ridges and valleys kept, an image
//! sharpened, and haze taken off an image's bands.
//!
//! - The smoothing is the feature-preserving denoising of Sun, Rosin, Martin and Langbein ("Fast
//!   and Effective Feature-Preserving Mesh Denoising", IEEE TVCG 13(5), 2007) on a grid: each
//!   cell's surface normal is averaged with the normals near it that point within a threshold
//!   angle of its own (weighted by how close they are), then the elevations are moved onto the
//!   planes those normals give, a few times over. Noise is smoothed; a ridge's two sides, whose
//!   normals differ by more than the threshold, are not averaged together.
//! - Sharpening is the unsharp mask: each value pushed away from its blurred neighbourhood.
//! - Haze is taken off by dark-object subtraction (Chavez, "An improved dark-object subtraction
//!   technique for atmospheric scattering correction of multispectral data", Remote Sensing of
//!   Environment 24, 1988): a band's darkest values (a low percentile) are taken as the haze's
//!   and subtracted.

use crate::control::{self, Cancelled};

/// A cell's surface normal, unit length: `None` where a neighbour has no data.
fn normals(z: &[f32], w: usize, h: usize, cx: f64, cy: f64, valid: &dyn Fn(f32) -> bool) -> Result<Vec<Option<[f64; 3]>>, Cancelled> {
    let mut out = vec![None; z.len()];
    let at = |x: usize, y: usize| z.get(y * w + x).copied().filter(|v| valid(*v)).map(f64::from);
    for y in 1..h.saturating_sub(1) {
        if y.is_multiple_of(64) {
            control::check()?;
        }
        for x in 1..w.saturating_sub(1) {
            let (Some(_), Some(l), Some(r), Some(u), Some(d)) = (at(x, y), at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)) else {
                continue;
            };
            let (dx, dy) = ((r - l) / (2.0 * cx), (d - u) / (2.0 * cy));
            let len = (dx * dx + dy * dy + 1.0).sqrt();
            if let Some(o) = out.get_mut(y * w + x) {
                *o = Some([-dx / len, -dy / len, 1.0 / len]);
            }
        }
    }
    Ok(out)
}

/// An elevation model smoothed with its features kept: `size` the window the normals are averaged
/// over (odd, cells), `angle` the threshold in degrees (normals further apart are not averaged),
/// `iterations` the passes moving the elevations. `cx`, `cy` are a cell's width and height in the
/// elevations' units (metres). Cells without data stay as they are.
pub fn smooth_dem(
    z: &[f32],
    w: usize,
    h: usize,
    (cx, cy): (f64, f64),
    (size, angle, iterations): (usize, f64, usize),
    valid: &dyn Fn(f32) -> bool,
) -> Result<Vec<f32>, Cancelled> {
    if z.len() != w.saturating_mul(h) || w < 3 || h < 3 || cx.is_nan() || cy.is_nan() || cx <= 0.0 || cy <= 0.0 {
        return Ok(z.to_vec());
    }
    let reach = (size.clamp(3, 31) / 2) as i64;
    let threshold = angle.clamp(1.0, 90.0).to_radians().cos();
    let n = normals(z, w, h, cx, cy, valid)?;
    // The normals averaged with those near them that point within the threshold of their own.
    let mut smooth = vec![None; z.len()];
    for y in 0..h {
        if y.is_multiple_of(16) {
            control::check()?;
        }
        for x in 0..w {
            let i = y * w + x;
            let Some(Some(ni)) = n.get(i).copied() else { continue };
            let mut sum = [0.0f64; 3];
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let (xx, yy) = (x as i64 + dx, y as i64 + dy);
                    if xx < 0 || yy < 0 || xx >= w as i64 || yy >= h as i64 {
                        continue;
                    }
                    let Some(Some(nj)) = n.get(yy as usize * w + xx as usize).copied() else { continue };
                    let d = ni[0] * nj[0] + ni[1] * nj[1] + ni[2] * nj[2];
                    if d > threshold {
                        let wt = (d - threshold) * (d - threshold);
                        sum = [sum[0] + wt * nj[0], sum[1] + wt * nj[1], sum[2] + wt * nj[2]];
                    }
                }
            }
            let len = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
            if let Some(o) = smooth.get_mut(i) {
                *o = if len > 0.0 && sum[2] > 1e-6 { Some([sum[0] / len, sum[1] / len, sum[2] / len]) } else { Some(ni) };
            }
        }
    }
    // The elevations moved onto the planes of their neighbours' smoothed normals.
    let mut cur: Vec<f32> = z.to_vec();
    for _ in 0..iterations.clamp(1, 50) {
        control::check()?;
        let prev = cur.clone();
        for y in 1..h - 1 {
            if y.is_multiple_of(64) {
                control::check()?;
            }
            for x in 1..w - 1 {
                let i = y * w + x;
                if smooth.get(i).copied().flatten().is_none() {
                    continue;
                }
                let (mut sum, mut count) = (0.0f64, 0u32);
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        if (dx, dy) == (0, 0) {
                            continue;
                        }
                        let j = (y as i64 + dy) as usize * w + (x as i64 + dx) as usize;
                        let (Some(Some(nj)), Some(zj)) = (smooth.get(j).copied(), prev.get(j).copied().filter(|v| valid(*v))) else {
                            continue;
                        };
                        // The neighbour's plane where this cell is: it lies -dx, -dy cells from it.
                        let (ox, oy) = (-dx as f64 * cx, -dy as f64 * cy);
                        sum += f64::from(zj) - (nj[0] * ox + nj[1] * oy) / nj[2];
                        count += 1;
                    }
                }
                if count >= 3
                    && let Some(o) = cur.get_mut(i)
                {
                    *o = (sum / f64::from(count)) as f32;
                }
            }
        }
    }
    Ok(cur)
}

/// The band blurred `radius` cells each way (a box taken twice, near a Gaussian), over the cells
/// with data only; a cell without data keeps its value.
pub fn blurred(values: &[f32], w: usize, h: usize, radius: usize, valid: &dyn Fn(f32) -> bool) -> Result<Vec<f32>, Cancelled> {
    if values.len() != w.saturating_mul(h) {
        return Ok(values.to_vec());
    }
    let r = radius.clamp(1, 100);
    let mut val: Vec<f64> = values.iter().map(|v| if valid(*v) { f64::from(*v) } else { 0.0 }).collect();
    let mut has: Vec<f64> = values.iter().map(|v| if valid(*v) { 1.0 } else { 0.0 }).collect();
    for _ in 0..2 {
        for across in [true, false] {
            control::check()?;
            val = box_pass(&val, w, h, r, across);
            has = box_pass(&has, w, h, r, across);
        }
        for (v, c) in val.iter_mut().zip(has.iter_mut()) {
            if *c > 0.0 {
                *v /= *c;
                *c = 1.0;
            }
        }
    }
    Ok(values.iter().zip(&val).zip(&has).map(|((o, v), c)| if valid(*o) && *c > 0.0 { *v as f32 } else { *o }).collect())
}

fn box_pass(src: &[f64], w: usize, h: usize, r: usize, across: bool) -> Vec<f64> {
    let mut out = vec![0.0f64; src.len()];
    let (lines, len) = if across { (h, w) } else { (w, h) };
    let at = |line: usize, k: usize| if across { line * w + k } else { k * w + line };
    let mut sums = vec![0.0f64; len + 1];
    for line in 0..lines {
        for k in 0..len {
            sums[k + 1] = sums[k] + src.get(at(line, k)).copied().unwrap_or(0.0);
        }
        for k in 0..len {
            let (a, b) = (k.saturating_sub(r), (k + r + 1).min(len));
            if let Some(o) = out.get_mut(at(line, k)) {
                *o = sums[b] - sums[a];
            }
        }
    }
    out
}

/// The unsharp mask: each value with data pushed `amount` times its difference from its
/// neighbourhood blurred `radius` cells.
pub fn sharpen(values: &[f32], w: usize, h: usize, radius: usize, amount: f32, valid: &dyn Fn(f32) -> bool) -> Result<Vec<f32>, Cancelled> {
    let b = blurred(values, w, h, radius, valid)?;
    Ok(values.iter().zip(&b).map(|(v, b)| if valid(*v) { v + amount * (v - b) } else { *v }).collect())
}

/// The band's dark value: its `percentile` (0 to 50) over the values with data, read from at most
/// a million of them, evenly spread. `None` with no data.
pub fn dark_value(values: &[f32], percentile: f64, valid: &dyn Fn(f32) -> bool) -> Option<f32> {
    let step = (values.len() / 1_000_000).max(1);
    let mut sample: Vec<f32> = values.iter().step_by(step).copied().filter(|v| valid(*v)).collect();
    if sample.is_empty() {
        return None;
    }
    sample.sort_by(f32::total_cmp);
    let k = ((percentile.clamp(0.0, 50.0) / 100.0) * (sample.len() - 1) as f64).round() as usize;
    sample.get(k).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_smoothed_and_a_ridge_kept() {
        // A ridge along the middle column, with a little noise on both sides.
        let (w, h) = (21, 21);
        let mut z = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let ridge = 100.0 - (x as f32 - 10.0).abs() * 10.0;
                let noise = if (x * 7 + y * 13).is_multiple_of(3) { 2.0 } else { -1.0 };
                z[y * w + x] = ridge + noise;
            }
        }
        let s = smooth_dem(&z, w, h, (10.0, 10.0), (5, 15.0, 3), &|v| v.is_finite()).unwrap();
        let rough = |z: &[f32]| (2..8).map(|x| (z[10 * w + x + 1] - z[10 * w + x] - 10.0).abs()).sum::<f32>();
        assert!(rough(&s) < rough(&z), "smoother: {} then {}", rough(&z), rough(&s));
        assert!(s[10 * w + 10] > 95.0, "the ridge kept: {}", s[10 * w + 10]);
    }

    #[test]
    fn sharpen_raises_an_edge_and_dark_values_are_found() {
        let v: Vec<f32> = (0..100).map(|i| if i % 10 < 5 { 10.0 } else { 20.0 }).collect();
        let s = sharpen(&v, 10, 10, 1, 1.0, &|x| x.is_finite()).unwrap();
        assert!(s[5 * 10 + 5] > 20.0 && s[5 * 10 + 4] < 10.0);
        let d: Vec<f32> = (0..1000).map(|i| i as f32).collect();
        assert_eq!(dark_value(&d, 1.0, &|x| x.is_finite()), Some(10.0));
        assert_eq!(dark_value(&[f32::NAN], 1.0, &|x| x.is_finite()), None);
    }
}
