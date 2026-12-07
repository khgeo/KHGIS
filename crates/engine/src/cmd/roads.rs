//! KHGIS: roads traced from an image, as Sarath's Sat2Topo plugin finds the roads no map has
//! yet. A road is a long narrow strip brighter or darker than the ground on both its sides: an
//! oriented line filter (12 directions) scores each pixel by how much its line stands out from
//! the two lines beside it; the best direction's crest is kept, thinned to a centre line, traced
//! as lines, its short dead ends and pieces dropped and its zig-zags (field bunds, tree rows)
//! left out. Best on sharp imagery (0.5 to 3 m: Google, Esri, drone); at 10 m most roads are
//! narrower than a pixel.

use serde_json::{Value, json};

use rustgis_analysis::rasterops;

use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![C::new("raster.detectRoads", "Detect Roads", "Imagery › Image Classification", detect_roads).inputs(inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r#"{"layer": image raster, "bands"?: [1-based] (averaged into brightness; default the first three, or the one), "sensitivity"?: 0..1 (default 0.4: higher finds more tracks, lower fewer field edges), "width"?: metres (a road's usual width; default 8), "minLength"?: metres (pieces shorter left out; default 150), "name"?: output layer} → a line layer of the roads traced, with length_m and source "detected from image""#,
    )]
}

fn inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [super::imagery::raster_name(input.map(), p)?])
}

/// The most pixels traced: it runs on the UI thread (the filter on every thread the computer
/// gives), and looks at Cancel between its steps.
const MOST: usize = 8_000_000;
const DIRECTIONS: usize = 12;

/// The filter's answer at each pixel: how much it stands out (0 to 1) and its direction.
pub(crate) fn line_filter(lum: &[f32], w: usize, h: usize, half: usize, side: f32) -> Result<(Vec<f32>, Vec<u8>), String> {
    let dirs: Vec<(f32, f32)> =
        (0..DIRECTIONS).map(|k| k as f32 * std::f32::consts::PI / DIRECTIONS as f32).map(|a| (a.cos(), a.sin())).collect();
    let at = |x: f32, y: f32| -> Option<f32> {
        let (c, r) = (x.round(), y.round());
        if c < 0.0 || r < 0.0 || c >= w as f32 || r >= h as f32 {
            return None;
        }
        lum.get(r as usize * w + c as usize).copied().filter(|v| v.is_finite())
    };
    let step = if half > 6 { 2 } else { 1 };
    let packed = rasterops::per_index(
        w * h,
        w,
        DIRECTIONS * (half + 1) * 3,
        || (),
        |_, i| {
            let (x0, y0) = ((i % w) as f32, (i / w) as f32);
            let mut best = (0.0f32, 0usize);
            for (k, (dx, dy)) in dirs.iter().enumerate() {
                let (nx, ny) = (-dy * side, dx * side);
                let (mut c, mut l, mut r, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                let mut t = -(half as i64);
                while t <= half as i64 {
                    let (px, py) = (x0 + dx * t as f32, y0 + dy * t as f32);
                    if let (Some(a), Some(b), Some(d)) = (at(px, py), at(px + nx, py + ny), at(px - nx, py - ny)) {
                        c += a;
                        l += b;
                        r += d;
                        n += 1.0;
                    }
                    t += step;
                }
                if n < 3.0 {
                    continue;
                }
                let (c, l, r) = (c / n, l / n, r / n);
                // Brighter than both sides, or darker than both.
                let score = (c - l).min(c - r).max((l - c).min(r - c)).max(0.0);
                if score > best.0 {
                    best = (score, k);
                }
            }
            // The direction in the whole part, the score (under 1) in the fraction.
            best.1 as f32 + best.0.min(0.999)
        },
    )?;
    let score: Vec<f32> = packed.iter().map(|v| if v.is_finite() { v.fract() } else { 0.0 }).collect();
    let dir: Vec<u8> = packed.iter().map(|v| if v.is_finite() { v.trunc().clamp(0.0, (DIRECTIONS - 1) as f32) as u8 } else { 0 }).collect();
    Ok((score, dir))
}

/// Zhang and Suen's thinning (1984): the mask worn down to lines a pixel wide.
pub(crate) fn thin(mask: &mut [bool], w: usize, h: usize) {
    let get = |m: &[bool], c: isize, r: isize| -> bool {
        c >= 0 && r >= 0 && (c as usize) < w && (r as usize) < h && m.get(r as usize * w + c as usize).copied().unwrap_or(false)
    };
    loop {
        let mut changed = false;
        for pass in 0..2 {
            let mut gone = Vec::new();
            for r in 0..h as isize {
                for c in 0..w as isize {
                    if !get(mask, c, r) {
                        continue;
                    }
                    // P2..P9 clockwise from north.
                    let n = [
                        get(mask, c, r - 1),
                        get(mask, c + 1, r - 1),
                        get(mask, c + 1, r),
                        get(mask, c + 1, r + 1),
                        get(mask, c, r + 1),
                        get(mask, c - 1, r + 1),
                        get(mask, c - 1, r),
                        get(mask, c - 1, r - 1),
                    ];
                    let b = n.iter().filter(|x| **x).count();
                    let a = (0..8).filter(|i| !n[*i] && n[(i + 1) % 8]).count();
                    let (p2, p4, p6, p8) = (n[0], n[2], n[4], n[6]);
                    let cond = if pass == 0 { !(p2 && p4 && p6) && !(p4 && p6 && p8) } else { !(p2 && p4 && p8) && !(p2 && p6 && p8) };
                    if (2..=6).contains(&b) && a == 1 && cond {
                        gone.push(r as usize * w + c as usize);
                    }
                }
            }
            for i in &gone {
                if let Some(m) = mask.get_mut(*i) {
                    *m = false;
                }
            }
            changed |= !gone.is_empty();
        }
        if !changed {
            break;
        }
    }
}

/// The skeleton's lines in pixel coordinates: each run between junctions and ends, and loops.
pub(crate) fn trace(mask: &[bool], w: usize, h: usize) -> Vec<Vec<(usize, usize)>> {
    let on = |c: isize, r: isize| {
        c >= 0 && r >= 0 && (c as usize) < w && (r as usize) < h && mask.get(r as usize * w + c as usize).copied().unwrap_or(false)
    };
    let near = |c: usize, r: usize| -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        for dr in -1isize..=1 {
            for dc in -1isize..=1 {
                if (dr, dc) != (0, 0) && on(c as isize + dc, r as isize + dr) {
                    v.push(((c as isize + dc) as usize, (r as isize + dr) as usize));
                }
            }
        }
        v
    };
    let node = |c: usize, r: usize| near(c, r).len() != 2;
    let mut used = std::collections::HashSet::new();
    let key = |a: (usize, usize), b: (usize, usize)| if a <= b { (a, b) } else { (b, a) };
    let mut lines = Vec::new();
    let walk = |start: (usize, usize), next: (usize, usize), used: &mut std::collections::HashSet<_>| -> Vec<(usize, usize)> {
        let mut line = vec![start, next];
        used.insert(key(start, next));
        let (mut prev, mut cur) = (start, next);
        while !node(cur.0, cur.1) {
            let Some(n) = near(cur.0, cur.1).into_iter().find(|n| *n != prev && !used.contains(&key(cur, *n))) else { break };
            used.insert(key(cur, n));
            line.push(n);
            prev = cur;
            cur = n;
            if cur == start {
                break;
            }
        }
        line
    };
    // From each end and junction, then the loops left.
    for pass in 0..2 {
        for r in 0..h {
            for c in 0..w {
                if !on(c as isize, r as isize) || (pass == 0 && !node(c, r)) {
                    continue;
                }
                for n in near(c, r) {
                    if !used.contains(&key((c, r), n)) {
                        lines.push(walk((c, r), n, &mut used));
                    }
                }
            }
        }
    }
    lines
}

/// Douglas and Peucker's simplification of a traced line within `tol` pixels.
fn simplify(line: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return line.to_vec() };
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-9);
    let (mut far, mut at) = (0.0, 0);
    for (i, p) in line.iter().enumerate().skip(1).take(line.len() - 2) {
        let d = ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len;
        if d > far {
            far = d;
            at = i;
        }
    }
    if far <= tol {
        return vec![*a, *b];
    }
    let mut left = simplify(line.get(..=at).unwrap_or(&[]), tol);
    let right = simplify(line.get(at..).unwrap_or(&[]), tol);
    left.pop();
    left.extend(right);
    left
}

fn length(line: &[(f64, f64)]) -> f64 {
    line.windows(2).map(|q| (q[1].0 - q[0].0).hypot(q[1].1 - q[0].1)).sum()
}

/// `raster.detectRoads`: an image's roads as lines.
fn detect_roads(s: &mut Session, p: &Value) -> CmdResult {
    let r = super::imagery::raster(s, p)?;
    r.require_coordinates()?;
    let (w, h) = (r.width as usize, r.height as usize);
    if w.saturating_mul(h) > MOST {
        return Err(format!("{} has {} pixels; roads are traced in {MOST} at most: clip or resample it first", r.name, w * h));
    }
    let bands: Vec<usize> = match p.get("bands").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).map(|b| (b as usize).saturating_sub(1)).collect(),
        None => (0..r.bands.len().min(3)).collect(),
    };
    if bands.is_empty() || bands.iter().any(|b| *b >= r.bands.len()) {
        return Err(format!("{} has {} band(s)", r.name, r.bands.len()));
    }
    let sensitivity = super::f(p, "sensitivity").unwrap_or(0.4).clamp(0.0, 1.0);
    let pixel = rustgis_analysis::rslab::pixel_hectares(&r).sqrt() * 100.0;
    if !(pixel.is_finite() && pixel > 0.0) {
        return Err("the image's pixel size is unknown".into());
    }
    let width = super::f(p, "width").unwrap_or(8.0).clamp(1.0, 60.0);
    let min_len = super::f(p, "minLength").unwrap_or(150.0).max(0.0);
    let nodata = r.nodata;
    // Brightness, stretched to 0..1 between the 2nd and 98th percentiles.
    let mut lum: Vec<f32> = (0..w * h)
        .map(|i| {
            let mut sum = 0.0f32;
            for b in &bands {
                let v = r.bands.get(*b).and_then(|x| x.data.get(i)).copied().unwrap_or(f32::NAN);
                if !v.is_finite() || v < -1e30 || nodata.is_some_and(|n| (f64::from(v) - n).abs() < 1e-6) {
                    return f32::NAN;
                }
                sum += v;
            }
            sum / bands.len() as f32
        })
        .collect();
    let mut sorted: Vec<f32> = lum.iter().copied().filter(|v| v.is_finite()).step_by(((w * h) / 200_000).max(1)).collect();
    if sorted.len() < 100 {
        return Err(format!("{} has too few pixels with values to trace roads", r.name));
    }
    sorted.sort_by(f32::total_cmp);
    let q = |f: f64| sorted.get(((sorted.len() - 1) as f64 * f) as usize).copied().unwrap_or(0.0);
    let (lo, hi) = (q(0.02), q(0.98));
    let span = (hi - lo).max(1e-6);
    for v in &mut lum {
        *v = ((*v - lo) / span).clamp(0.0, 1.0);
    }
    // A line about 30 m long; its sides a road's width away.
    let half = ((15.0 / pixel).round() as usize).clamp(3, 20);
    let side = ((width / pixel).max(1.5)) as f32;
    let (score, dir) = line_filter(&lum, w, h, half, side)?;
    if rustgis_analysis::control::stop_requested() {
        return Err(rustgis_analysis::control::CANCELLED.to_string());
    }
    // The strongest few per cent, more with sensitivity, and never faint lines.
    let mut ranked: Vec<f32> = score.iter().copied().filter(|v| *v > 0.0).step_by(((w * h) / 200_000).max(1)).collect();
    ranked.sort_by(f32::total_cmp);
    let keep = 0.035 + 0.06 * sensitivity;
    let cut = ranked
        .get(((ranked.len() as f64) * (1.0 - keep)) as usize)
        .copied()
        .unwrap_or(f32::MAX)
        .max(0.04 + 0.06 * (1.0 - sensitivity as f32));
    // The crest: stronger than its neighbours across the line.
    let mut mask = vec![false; w * h];
    for row in 0..h {
        for col in 0..w {
            let i = row * w + col;
            let v = score.get(i).copied().unwrap_or(0.0);
            if v < cut {
                continue;
            }
            let a = f32::from(dir.get(i).copied().unwrap_or(0)) * std::f32::consts::PI / DIRECTIONS as f32;
            let (nx, ny) = (-a.sin(), a.cos());
            let side_of = |k: f32| {
                let (c, rr) = ((col as f32 + nx * k).round(), (row as f32 + ny * k).round());
                if c < 0.0 || rr < 0.0 || c >= w as f32 || rr >= h as f32 {
                    0.0
                } else {
                    score.get(rr as usize * w + c as usize).copied().unwrap_or(0.0)
                }
            };
            if v >= side_of(1.0) && v >= side_of(-1.0) {
                // Widened by a pixel, so the thinning joins a crest broken by a pixel.
                for dr in 0..=1 {
                    for dc in 0..=1 {
                        if let Some(m) = mask.get_mut((row + dr).min(h - 1) * w + (col + dc).min(w - 1)) {
                            *m = true;
                        }
                    }
                }
            }
        }
    }
    thin(&mut mask, w, h);
    if rustgis_analysis::control::stop_requested() {
        return Err(rustgis_analysis::control::CANCELLED.to_string());
    }
    let lines = trace(&mask, w, h);
    // Short dead ends and pieces dropped, zig-zags (bunds, tree rows) left out.
    let spur = 40.0 / pixel;
    let shortest = min_len / pixel;
    let mut kept = Vec::new();
    let (mut short, mut zigzag) = (0usize, 0usize);
    for line in lines {
        let pts: Vec<(f64, f64)> = line.iter().map(|(c, rr)| (*c as f64 + 0.5, *rr as f64 + 0.5)).collect();
        let len = length(&pts);
        if len < spur.max(shortest.min(spur * 2.0)) {
            short += 1;
            continue;
        }
        let simple = simplify(&pts, 1.0);
        let (Some(a), Some(b)) = (simple.first(), simple.last()) else { continue };
        let straight = (b.0 - a.0).hypot(b.1 - a.1) / len.max(1e-9);
        if simple.len() > 3 && straight < 0.35 && len < 4.0 * shortest {
            zigzag += 1;
            continue;
        }
        kept.push((simple, len));
    }
    // Pieces shorter than minLength go, unless they touch a longer line (part of the network).
    let ends: Vec<(f64, f64)> = kept.iter().filter(|(_, l)| *l >= shortest).flat_map(|(v, _)| v.iter().copied()).collect();
    let touches = |v: &[(f64, f64)]| v.iter().any(|p| ends.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) < 2.5));
    let before = kept.len();
    kept.retain(|(v, l)| *l >= shortest || touches(v));
    short += before - kept.len();
    let tr = r.transformer();
    let features: Vec<Value> = kept
        .iter()
        .filter_map(|(v, l)| {
            let coords: Vec<[f64; 2]> = v
                .iter()
                .filter_map(|(c, rr)| tr.to_lonlat(r.transform.to_world(*c, *rr)))
                .map(|ll| [(ll.x * 1e7).round() / 1e7, (ll.y * 1e7).round() / 1e7])
                .collect();
            (coords.len() >= 2).then(|| {
                json!({"type": "Feature", "properties": {"length_m": (l * pixel).round(), "source": "detected from image"}, "geometry": {"type": "LineString", "coordinates": coords}})
            })
        })
        .collect();
    if short + zigzag > 0 {
        s.notify(format!("Detect roads: {short} short piece(s) and {zigzag} zig-zag line(s) (field bunds, tree rows) left out"), false);
    }
    if features.is_empty() {
        return Err(format!("no road found in {}: raise the sensitivity, or use a sharper image (0.5 to 3 m)", r.name));
    }
    let n = features.len();
    let layer = super::imagery::name(p, format!("{} roads detected", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["roads"] = json!(n);
    out["pixel"] = json!(pixel);
    if pixel > 5.0 {
        s.notify(
            format!("Detect roads: the image's pixels are {pixel:.0} m; roads narrower than a pixel are missed (best at 0.5 to 3 m)"),
            false,
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bright_road_is_traced_as_one_line() {
        // A 4-pixel-wide bright road crossing a dark 120 × 80 field diagonally.
        let (w, h) = (120usize, 80usize);
        let lum: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let d = (y - (10.0 + x * 0.5)).abs() / (1.0f32 + 0.25).sqrt();
                if d < 2.0 { 0.9 } else { 0.2 + 0.02 * ((x * 7.0 + y * 13.0) % 5.0) }
            })
            .collect();
        let (score, _) = line_filter(&lum, w, h, 6, 4.0).unwrap();
        let on = score[(10 + 30) * w + 60];
        let off = score[70 * w + 10];
        assert!(on > 0.4 && off < 0.1, "on {on} off {off}");
        let mut mask: Vec<bool> = score.iter().map(|v| *v > 0.4).collect();
        thin(&mut mask, w, h);
        let lines = trace(&mask, w, h);
        let longest = lines.iter().map(Vec::len).max().unwrap_or(0);
        assert!(longest > 40, "a long line: {longest}");
    }
}
