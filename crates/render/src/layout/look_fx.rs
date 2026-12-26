//! What a look paints over an element's pixels (a gradient, the grain of paper, a bevel, an inner
//! shadow), how it bends and turns them, and the border of lines round its box.

use rustgis_map::effects::DropShadow;
use rustgis_map::layout::{Bevel, BorderKind, Element, Gradient2, Light, LightKind, Look, LookBorder, Sink, Texture, TextureKind};

use super::look::Place;
use super::*;
use crate::effects::running_blur;

/// `e`'s box in pixels: left, top, width, height.
fn box_px(e: &Element, at: Place) -> (f64, f64, f64, f64) {
    (e.x * at.k - at.origin.0, e.y * at.k - at.origin.1, (e.w * at.k).max(1.0), (e.h * at.k).max(1.0))
}

/// Paints the look's gradient, texture, bevel and inner shadow over `pm`, inside what it draws.
pub(super) fn over(pm: &mut Pixmap, e: &Element, look: &Look, at: Place, ppp: f32) {
    if let Some(g) = &look.gradient {
        gradient(pm, g, box_px(e, at));
    }
    if let Some(l) = &look.light {
        light(pm, l, box_px(e, at), at);
    }
    if let Some(t) = &look.texture {
        texture(pm, t, box_px(e, at), at);
    }
    if let Some(b) = &look.bevel {
        bevel(pm, b, ppp);
    }
    if let Some(s) = &look.inner {
        inner_shadow(pm, s, ppp);
    }
}

fn gradient(pm: &mut Pixmap, g: &Gradient2, (x0, y0, w, h): (f64, f64, f64, f64)) {
    let (s, c) = g.angle.to_radians().sin_cos();
    // The box's length along the way it runs.
    let long = (w * c.abs() + h * s.abs()).max(1.0);
    let wide = pm.width() as usize;
    for (i, px) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if px[3] == 0 {
            continue;
        }
        let (x, y) = ((i % wide) as f64 + 0.5 - x0 - w / 2.0, (i / wide) as f64 + 0.5 - y0 - h / 2.0);
        let t = ((x * c + y * s) / long + 0.5).clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| f64::from(a) + (f64::from(b) - f64::from(a)) * t;
        let share = mix(g.from.a(), g.to.a()) / 255.0;
        let alpha = f64::from(px[3]) / 255.0;
        for (p, v) in px.iter_mut().zip([mix(g.from.r(), g.to.r()), mix(g.from.g(), g.to.g()), mix(g.from.b(), g.to.b())]) {
            *p = (f64::from(*p) * (1.0 - share) + v * alpha * share).round() as u8;
        }
    }
}

fn hash(x: i32, y: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise, −1 to 1, a unit apart.
fn noise(x: f32, y: f32, salt: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(fx), ease(fy));
    let at = |dx: i32, dy: i32| hash(xi as i32 + dx, yi as i32 + dy, salt);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * u;
    let low = at(0, 1) + (at(1, 1) - at(0, 1)) * u;
    (top + (low - top) * v) * 2.0 - 1.0
}

fn clouds(x: f32, y: f32, salt: u32) -> f32 {
    noise(x, y, salt) * 0.55 + noise(x * 2.1, y * 2.1, salt + 1) * 0.28 + noise(x * 4.3, y * 4.3, salt + 2) * 0.17
}

/// The light on a sheet crushed into facets about a unit across, −1 to 1.
fn facets(x: f32, y: f32, salt: u32) -> f32 {
    // The facets' edges wander a little.
    let (x, y) = (x + 0.18 * noise(x * 2.0, y * 2.0, salt + 7), y + 0.18 * noise(x * 2.0, y * 2.0, salt + 8));
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (mut near, mut next, mut whose) = (f32::MAX, f32::MAX, (0, 0, 0.0, 0.0));
    for cy in yi - 1..=yi + 1 {
        for cx in xi - 1..=xi + 1 {
            let (sx, sy) = (cx as f32 + hash(cx, cy, salt), cy as f32 + hash(cx, cy, salt + 1));
            let d = (sx - x).hypot(sy - y);
            if d < near {
                next = near;
                near = d;
                whose = (cx, cy, x - sx, y - sy);
            } else if d < next {
                next = d;
            }
        }
    }
    let tilt = |s: u32| hash(whose.0, whose.1, salt + s) * 2.0 - 1.0;
    // Each facet's slope, bent a little across it, and the bright worn fold between two.
    let slope = tilt(2) * 0.55 + (whose.2 * tilt(3) + whose.3 * tilt(4)) * 0.7;
    let fold = (-(next - near) * 16.0).exp();
    slope * (1.0 - fold * 0.5) + fold * if tilt(5) > 0.0 { 0.35 } else { -0.45 }
}

/// How light a texture is at (`x`, `y`) mm, at (`u`, `v`) of its box: 0 as the paper, below it
/// darker, above it lighter.
fn grain(t: &Texture, (x, y): (f32, f32), (u, v): (f32, f32)) -> f32 {
    let s = t.size as f32;
    let fine = noise(x * 2.6, y * 2.6, 11) * 0.022 + noise(x * 1.1, y * 1.3, 12) * 0.018;
    match t.kind {
        TextureKind::Paper => fine * 1.5 + clouds(x / s, y / s, 21) * 0.045 - 0.015,
        TextureKind::Crumpled => fine + facets(x / s, y / s, 31) * 0.20 + facets(x / s * 2.7, y / s * 2.7, 41) * 0.09 - 0.05,
        TextureKind::Folded => {
            // Straight creases, dark on one side and worn pale along the fold.
            let crease = |a: f32, along: f32, salt: u32, step: f32| {
                let a = a / step + 0.5;
                let n = a.round();
                let d = (a - n) * step + 0.5 * noise(along * 0.12, n, salt);
                let soft = (-d.abs() / (step * 0.10)).exp() * if d > 0.0 { -0.13 } else { 0.05 };
                soft + (-d * d / 0.09).exp() * -0.16 + (-(d - 0.5) * (d - 0.5) / 0.12).exp() * 0.14
            };
            let folds = crease(x, y, 51, s * 1.5) + crease(y, x, 52, s * 1.9) * 0.7;
            fine + folds + clouds(x / s * 1.6, y / s * 1.6, 61) * 0.10 + facets(x / s * 1.3, y / s * 1.3, 71) * 0.045 - 0.02
        }
        TextureKind::Canvas => {
            let step = (s / 45.0).max(0.2);
            let (a, b) = (x / step * std::f32::consts::PI, y / step * std::f32::consts::PI);
            let over = if (a.sin() > 0.0) == (b.sin() > 0.0) { a.cos().abs() } else { b.cos().abs() };
            (over - 0.6) * 0.28 + noise(x * 0.8, y * 6.0, 81) * 0.05 + noise(x * 6.0, y * 0.8, 82) * 0.05
        }
        TextureKind::Worn => {
            let edge = u.min(1.0 - u).min(v.min(1.0 - v)).max(0.0);
            let burnt = (-(edge + 0.02 * clouds(x / 9.0, y / 9.0, 93)) * 16.0).exp() * 0.5;
            // Stains with a darker rim.
            let c = clouds(x / s, y / s, 91);
            let stain = if c > 0.12 { 0.10 } else { 0.0 } + (-((c - 0.12) / 0.03).powi(2)).exp() * 0.10;
            fine * 1.5 - burnt - stain + clouds(x / s * 0.6, y / s * 0.6, 92) * 0.08 - 0.03
        }
    }
}

fn texture(pm: &mut Pixmap, t: &Texture, (x0, y0, w, h): (f64, f64, f64, f64), at: Place) {
    let strength = (t.strength / 50.0) as f32;
    if strength <= 0.0 {
        return;
    }
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    // Worked out no finer than eight a millimetre, and smoothly between.
    let step = (at.k / 8.0).max(1.0);
    let (gw, gh) = ((pw as f64 / step).ceil() as usize + 2, (ph as f64 / step).ceil() as usize + 2);
    let mut light = Vec::with_capacity(gw * gh);
    for gy in 0..gh {
        let py = gy as f64 * step;
        let (y, v) = (((py + at.origin.1) / at.k) as f32, ((py - y0) / h) as f32);
        for gx in 0..gw {
            let px = gx as f64 * step;
            light.push(grain(t, (((px + at.origin.0) / at.k) as f32, y), (((px - x0) / w) as f32, v)) * strength);
        }
    }
    for (y, row) in pm.data_mut().chunks_exact_mut(pw * 4).enumerate() {
        let fy = y as f64 / step;
        let (gy, ty) = (fy as usize, fy.fract() as f32);
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if px[3] == 0 {
                continue;
            }
            let fx = x as f64 / step;
            let (gx, tx) = (fx as usize, fx.fract() as f32);
            let i = gy * gw + gx;
            let (a, b) = (light[i] + (light[i + 1] - light[i]) * tx, light[i + gw] + (light[i + gw + 1] - light[i + gw]) * tx);
            let by = a + (b - a) * ty;
            lit(px, by);
            // Old paper darkens to brown, not grey.
            if t.kind == TextureKind::Worn && by < 0.0 {
                px[1] = (f32::from(px[1]) * (1.0 + by * 0.35)) as u8;
                px[2] = (f32::from(px[2]) * (1.0 + by * 0.9)) as u8;
            }
        }
    }
}

/// A premultiplied pixel made lighter (toward white) or darker (toward black) by `by`.
fn lit(px: &mut [u8; 4], by: f32) {
    let alpha = f32::from(px[3]);
    let by = by.clamp(-1.0, 1.0);
    for p in px.iter_mut().take(3) {
        let v = f32::from(*p);
        *p = (if by < 0.0 { v * (1.0 + by) } else { v + (alpha - v) * by } + 0.5) as u8;
    }
}

/// Lays `l` over the box, whatever is drawn there.
fn light(pm: &mut Pixmap, l: &Light, (x0, y0, w, h): (f64, f64, f64, f64), at: Place) {
    let (pw, k) = (pm.width() as usize, at.k as f32);
    let (x0, y0, w, h) = (x0 as f32, y0 as f32, w as f32, h as f32);
    let (power, size) = (l.strength as f32 / 100.0, l.size as f32 / 100.0);
    let ink = [l.color.r(), l.color.g(), l.color.b()].map(|v| f32::from(v) / 255.0);
    let long = w.hypot(h);
    let (s, c) = (l.angle as f32).to_radians().sin_cos();
    // The planet: a circle a page and a half round, its edge crossing the box near that side.
    let round = long * 1.35;
    let reach = (w * s.abs() + h * c.abs()) / 2.0;
    let mid = (x0 + w / 2.0 + s * (reach * 0.93 - round), y0 + h / 2.0 - c * (reach * 0.93 - round));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t.clamp(0.0, 1.0);
    // Sparks and stars, each in its own square of the box.
    let step = match l.kind {
        LightKind::Sparks => (7.0 + 5.0 * size) * k,
        _ => 5.0 * k,
    };
    let spark = |x: f32, y: f32, salt: u32, large: f32| -> f32 {
        let (cx, cy) = (((x - x0) / step).floor() as i32, ((y - y0) / step).floor() as i32);
        let mut sum = 0.0f32;
        for gy in cy - 1..=cy + 1 {
            for gx in cx - 1..=cx + 1 {
                let odds = hash(gx, gy, salt + 2);
                // Where they gather, as towns do.
                if odds > 0.42 + 0.35 * noise(gx as f32 * 0.35, gy as f32 * 0.35, salt + 3) {
                    continue;
                }
                let (px, py) = (x0 + (gx as f32 + hash(gx, gy, salt)) * step, y0 + (gy as f32 + hash(gx, gy, salt + 1)) * step);
                let (dx, dy) = ((x - px) / k, (y - py) / k);
                // Most small, a few bright.
                let big = hash(gx, gy, salt + 4).powi(4) * 0.85 + 0.15;
                let r = large * big;
                let d2 = (dx * dx + dy * dy) / (r * r);
                if d2 > 60.0 {
                    continue;
                }
                let star = (-(dx.abs() * 9.0 + dy.abs()) / (r * 2.2)).exp() + (-(dy.abs() * 9.0 + dx.abs()) / (r * 2.2)).exp();
                sum += (-d2 * 2.2).exp() * 1.3 + (-d2.sqrt() * 1.5).exp() * 0.4 + star * 0.5 * big;
            }
        }
        sum
    };
    for (i, px) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % pw) as f32 + 0.5, (i / pw) as f32 + 0.5);
        if x < x0 || y < y0 || x > x0 + w || y > y0 + h {
            continue;
        }
        let (rgb, share) = match l.kind {
            LightKind::Atmosphere => {
                let out = (x - mid.0).hypot(y - mid.1) - round;
                if out > 0.0 {
                    // The air's thin blue halo, then space.
                    let halo = (-out / (long * 0.022)).exp();
                    let star = (spark(x, y, 171, 0.22) * (1.0 - halo)).min(1.0) * 0.8;
                    (ink.map(|v| mix(v, 1.0, 0.55 + 0.45 * halo) * halo + star), 1.0)
                } else {
                    let deep = -out / (long * (0.05 + 0.28 * size));
                    let white = (-deep * 4.5).exp();
                    (ink.map(|v| mix(v, 1.0, white)), ((-deep * 1.25).exp() * power * 1.15 + white * 0.4).min(1.0))
                }
            }
            LightKind::Sparks => {
                let v = spark(x, y, 211, 0.55 + 1.1 * size) * power * 1.25;
                (ink.map(|c| mix(c, 1.0, v * 0.8)), v)
            }
            LightKind::Flare => {
                let (dx, dy) = ((x - x0 - w / 2.0) / (w.min(h) / 2.0), (y - y0 - h / 2.0) / (w.min(h) / 2.0));
                let d = dx.hypot(dy);
                let tail = (1.0 - d).clamp(0.0, 1.0);
                let ray = |a: f32, b: f32| (-(a.abs() * 34.0)).exp() * (1.0 - b.abs()).clamp(0.0, 1.0).powi(2);
                let slant = std::f32::consts::FRAC_1_SQRT_2;
                let rays = ray(dx, dy)
                    + ray(dy, dx)
                    + 0.4 * (ray((dx + dy) * slant, (dx - dy) * slant * 1.8) + ray((dx - dy) * slant, (dx + dy) * slant * 1.8));
                let ring = (-((d - 0.55) / 0.02).powi(2)).exp() * 0.12;
                let v = ((-d * d * mix(60.0, 9.0, size)).exp() * 1.2 + rays * 0.8 + (-d * 4.0).exp() * 0.5 * tail + ring)
                    * power
                    * tail.min(0.25)
                    * 4.0;
                (ink.map(|c| mix(c, 1.0, v * 0.9)), v)
            }
            LightKind::Vignette => {
                let (dx, dy) = ((x - x0) / w * 2.0 - 1.0, (y - y0) / h * 2.0 - 1.0);
                let d = (dx * dx + dy * dy).sqrt() / std::f32::consts::SQRT_2;
                let from = 0.85 - 0.6 * size;
                let t = ((d - from) / (1.0 - from)).clamp(0.0, 1.0);
                (ink, t * t * power)
            }
        };
        let share = share.clamp(0.0, 1.0) * f32::from(l.color.a()) / 255.0;
        for (p, v) in px.iter_mut().zip(rgb.map(|v| v.clamp(0.0, 1.0)).into_iter().chain([1.0])) {
            *p = (f32::from(*p) * (1.0 - share) + v * 255.0 * share + 0.5) as u8;
        }
    }
}

/// Hides the foot of what `pm` draws behind the ground of the map in `frame`: the ground's higher
/// parts stand in front of it, the higher the further up. Whether heights are still on their way.
pub(super) fn sink(pm: &mut Pixmap, s: &Sink, frame: (&rustgis_map::layout::Element, &Map, View), at: Place) -> bool {
    let (of, map, view) = frame;
    let Some((l, t, r, b)) = inked(pm) else { return false };
    let globe = map.projection.is_globe().then(|| rustgis_map::globe::Globe::new(&view.camera, view.width, view.height));
    let ground = crate::terrain::Ground::for_page(map, &view.camera);
    // Without a terrain, a layer of heights: one band of numbers.
    let layer = map.layers.iter().filter_map(|l| l.raster.as_ref()?.data.as_ref()).find(|r| r.bands.len() == 1 && r.georeferenced);
    let height = |x: f64, y: f64| -> Option<f64> {
        let (sx, sy) = ((x + at.origin.0 - of.x * at.k) / at.k * PT_PER_MM, (y + at.origin.1 - of.y * at.k) / at.k * PT_PER_MM);
        if sx < 0.0 || sy < 0.0 || sx > view.width || sy > view.height {
            return None;
        }
        let m = rustgis_geom::lonlat_to_merc(crate::mapgrid::at(map, &view, globe.as_ref(), sx, sy)?);
        match (&ground, layer) {
            (Some(g), _) => g.height(m),
            (None, Some(r)) => crate::terrain::dem_height(r, m),
            _ => None,
        }
    };
    // Heights on a grid over it, no finer than four a millimetre.
    let step = (at.k / 4.0).max(1.0);
    let (gw, gh) = (((r - l) as f64 / step).ceil() as usize + 2, ((b - t) as f64 / step).ceil() as usize + 2);
    let mut up: Vec<f32> = Vec::with_capacity(gw * gh);
    for gy in 0..gh {
        for gx in 0..gw {
            up.push(height(l as f64 + gx as f64 * step, t as f64 + gy as f64 * step).map_or(f32::NAN, |v| v as f32));
        }
    }
    let waits = ground.as_ref().is_some_and(crate::terrain::Ground::pending);
    // Hills and valleys told from their surroundings: what the ground there stands at on average.
    let mean = {
        let known: Vec<f32> = up.iter().copied().filter(|v| v.is_finite()).collect();
        known.iter().sum::<f32>() / known.len().max(1) as f32
    };
    let mut around: Vec<f32> = up.iter().map(|v| if v.is_finite() { *v } else { mean }).collect();
    let wide = (gh.min(gw) / 5).max(2);
    for _ in 0..2 {
        running_blur(&mut around, gw, gh, wide);
    }
    up.iter_mut().zip(&around).for_each(|(v, a)| *v -= a * 0.75);
    let depth = (s.depth as f32 / 100.0).max(0.01);
    // Every line of a text stands on its own foot: grid rows, from its top to its foot.
    let mut over = vec![-1.0f32; up.len()];
    let mut joined = vec![false; up.len()];
    for (top, foot) in stands(pm, (l, t, r, b)) {
        let row = |y: usize| (((y - t) as f64 / step) as usize).min(gh - 1);
        let (top, foot) = (row(top), row(foot).max(row(top) + 1).min(gh - 1));
        // Measured on the ground at its foot.
        let mut known: Vec<f32> = up[gw * (top + foot).div_ceil(2)..gw * (foot + 1)].iter().copied().filter(|v| v.is_finite()).collect();
        if known.len() < 16 {
            continue;
        }
        known.sort_by(f32::total_cmp);
        let share = |q: f32| known[((known.len() - 1) as f32 * q) as usize];
        let (low, high) = (share(0.10), share(0.97));
        if high - low < 1.0 {
            continue;
        }
        // How far the ground stands over the line of sight there: over 0, in front. The highest
        // ground hides the depth's share of it, so words can still be read.
        let steep = (0.05 + 0.95 * depth) / (0.8 * depth);
        for y in top..=foot {
            let from_foot = (foot - y) as f32 / (foot - top) as f32;
            for i in y * gw..(y + 1) * gw {
                let v = if up[i].is_finite() { ((up[i] - low) / (high - low)).clamp(0.0, 1.0) } else { -1.0 };
                over[i] = v - (0.95 - depth * 0.95) - from_foot * steep;
            }
        }
        // Only what joins on to the ground at its foot: a hill's top alone would be a hole.
        let mut open: Vec<usize> = ((foot - 1) * gw..(foot + 1) * gw).filter(|i| over[*i] > -0.04).collect();
        open.iter().for_each(|i| joined[*i] = true);
        while let Some(i) = open.pop() {
            let (x, y) = (i % gw, i / gw);
            let near = [(x > 0).then(|| i - 1), (x + 1 < gw).then(|| i + 1), (y > top).then(|| i - gw), (y < foot).then(|| i + gw)];
            for n in near.into_iter().flatten() {
                if !joined[n] && over[n] > -0.04 {
                    joined[n] = true;
                    open.push(n);
                }
            }
        }
    }
    let shown: Vec<f32> = over.iter().zip(&joined).map(|(v, j)| if *j { *v } else { -1.0 }).collect();
    let w = pm.width() as usize;
    let sharp = 26.0 * (step as f32).max(1.0);
    let px = pm.data_mut().as_chunks_mut::<4>().0;
    for y in t..b {
        let fy = (y - t) as f64 / step;
        let (gy, ty) = (fy as usize, fy.fract() as f32);
        for x in l..r {
            let p = &mut px[y * w + x];
            if p[3] == 0 {
                continue;
            }
            let fx = (x - l) as f64 / step;
            let (gx, tx) = (fx as usize, fx.fract() as f32);
            let i = gy * gw + gx;
            let (a, c) = (shown[i] + (shown[i + 1] - shown[i]) * tx, shown[i + gw] + (shown[i + gw + 1] - shown[i + gw]) * tx);
            let keep = 1.0 - ((a + (c - a) * ty) * sharp + 0.5).clamp(0.0, 1.0);
            if keep < 1.0 {
                *p = p.map(|v| (f32::from(v) * keep + 0.5) as u8);
            }
        }
    }
    waits
}

/// The rows, top to foot, of what stands apart in a drawing: each line of a text. A thin row of
/// marks (Khmer's feet, a dot) belongs to the line above it.
fn stands(pm: &Pixmap, (l, t, r, b): (usize, usize, usize, usize)) -> Vec<(usize, usize)> {
    let (w, px) = (pm.width() as usize, pm.pixels());
    let inked = |y: usize| px[y * w + l..y * w + r].iter().any(|p| p.alpha() > 8);
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut from = None;
    for y in t..=b {
        match (from, y < b && inked(y)) {
            (None, true) => from = Some(y),
            (Some(a), false) => {
                lines.push((a, y));
                from = None;
            }
            _ => {}
        }
    }
    let tallest = lines.iter().map(|(a, z)| z - a).max().unwrap_or(0);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (a, z) in lines {
        match out.last_mut() {
            Some(o) if (z - a) * 5 < tallest * 2 || (o.1 - o.0) * 5 < tallest * 2 => o.1 = z,
            _ => out.push((a, z)),
        }
    }
    out
}

fn alphas(pm: &Pixmap) -> Vec<f32> {
    pm.pixels().iter().map(|p| f32::from(p.alpha()) / 255.0).collect()
}

fn bevel(pm: &mut Pixmap, b: &Bevel, ppp: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let depth = (b.depth as f32 * ppp).max(1.0);
    let r = (depth / 2.0).round().max(1.0) as usize;
    let mut up = alphas(pm);
    for _ in 0..2 {
        running_blur(&mut up, w, h, r);
    }
    let (s, c) = (b.angle as f32).to_radians().sin_cos();
    let gain = depth * (b.strength / 100.0) as f32 * 1.1;
    let at = |x: usize, y: usize| up[y * w + x];
    let px = pm.data_mut().as_chunks_mut::<4>().0;
    for y in 0..h {
        for x in 0..w {
            let p = &mut px[y * w + x];
            if p[3] == 0 {
                continue;
            }
            let gx = at((x + 1).min(w - 1), y) - at(x.saturating_sub(1), y);
            let gy = at(x, (y + 1).min(h - 1)) - at(x, y.saturating_sub(1));
            // The slope rises inwards: lit where it faces the light, which is at (s, −c).
            let by = -(gx * s - gy * c) * gain;
            lit(p, by.clamp(-0.85, 0.85));
        }
    }
}

fn inner_shadow(pm: &mut Pixmap, s: &DropShadow, ppp: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let mut out: Vec<f32> = alphas(pm).into_iter().map(|a| 1.0 - a).collect();
    let r = ((s.blur.max(0.0) * ppp) / 2.0).round() as usize;
    if r > 0 {
        for _ in 0..3 {
            running_blur(&mut out, w, h, r.min(64));
        }
    }
    let (dx, dy) = ((s.offset_x * ppp).round() as i64, (s.offset_y * ppp).round() as i64);
    let c = s.color;
    let px = pm.data_mut().as_chunks_mut::<4>().0;
    for y in 0..h {
        for x in 0..w {
            let p = &mut px[y * w + x];
            if p[3] == 0 {
                continue;
            }
            let (fx, fy) = (x as i64 - dx, y as i64 - dy);
            // Past the picture's side there is nothing: all shadow.
            let dark = if fx < 0 || fy < 0 || fx >= w as i64 || fy >= h as i64 { 1.0 } else { out[fy as usize * w + fx as usize] };
            let share = dark * f32::from(c.a()) / 255.0;
            let alpha = f32::from(p[3]) / 255.0;
            for (v, to) in p.iter_mut().zip([c.r(), c.g(), c.b()]) {
                *v = (f32::from(*v) * (1.0 - share) + f32::from(to) * alpha * share + 0.5) as u8;
            }
        }
    }
}

/// The box of what `pm` draws: left, top, right, bottom.
fn inked(pm: &Pixmap) -> Option<(usize, usize, usize, usize)> {
    let w = pm.width() as usize;
    let mut b: Option<(usize, usize, usize, usize)> = None;
    for (y, row) in pm.pixels().chunks_exact(w).enumerate() {
        let Some(first) = row.iter().position(|p| p.alpha() > 0) else { continue };
        let last = row.iter().rposition(|p| p.alpha() > 0).unwrap_or(first);
        b = Some(b.map_or((first, y, last + 1, y + 1), |b| (b.0.min(first), b.1, b.2.max(last + 1), y + 1)));
    }
    b
}

/// `pm` bent into an arc and turned about the middle of `e`'s box, as `look` says.
pub(super) fn swung(pm: Pixmap, e: &Element, look: &Look, at: Place) -> Pixmap {
    let Some((l, t, r, b)) = inked(&pm).filter(|_| look.bend != 0.0 || look.turn != 0.0) else { return pm };
    let Some(mut out) = Pixmap::new(pm.width(), pm.height()) else { return pm };
    let (w, h) = (pm.width() as i64, pm.height() as i64);
    let (bx, by, bw, bh) = box_px(e, at);
    let mid = ((bx + bw / 2.0) as f32, (by + bh / 2.0) as f32);
    // The arc: what is drawn, end to end, over this much of a circle.
    let (cx, cy, long) = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0, (r - l) as f32);
    let round = look.bend as f32 / 100.0 * std::f32::consts::PI;
    let radius = if round == 0.0 { 0.0 } else { long / round };
    // What the arc's ends drop by, half of it taken up again, so it stays about its box.
    let rise = radius * (1.0 - (round / 2.0).cos()) / 2.0;
    let (s, c) = (look.turn as f32).to_radians().sin_cos();
    let from = pm.data().as_chunks::<4>().0;
    let sample = |x: f32, y: f32| -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (xi, yi) = (x.floor(), y.floor());
        let (fx, fy) = (x - xi, y - yi);
        let mut v = [0f32; 4];
        for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let (px, py) = (xi as i64 + dx, yi as i64 + dy);
            if px >= 0 && py >= 0 && px < w && py < h {
                for (o, p) in v.iter_mut().zip(from[(py * w + px) as usize]) {
                    *o += f32::from(p) * k;
                }
            }
        }
        v
    };
    for (i, px) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (dx, dy) = ((i as i64 % w) as f32 + 0.5 - mid.0, (i as i64 / w) as f32 + 0.5 - mid.1);
        // Turned back, then unbent.
        let (mut x, mut y) = (mid.0 + dx * c + dy * s, mid.1 - dx * s + dy * c);
        if round != 0.0 {
            // The circle's middle: under the arc for a bend up, over it for one down.
            let (ox, oy) = (x - cx, y + rise - (cy + radius));
            let away = ox.hypot(oy) * radius.signum();
            let a = if radius > 0.0 { ox.atan2(-oy) } else { (-ox).atan2(oy) };
            let a = if radius > 0.0 { a } else { -a };
            if a.abs() > (round.abs() / 2.0 + 0.25).min(std::f32::consts::PI) {
                continue;
            }
            x = cx + a * radius.abs();
            y = cy + (radius - away);
        }
        let v = sample(x, y);
        if v[3] > 0.0 {
            *px = v.map(|v| (v + 0.5) as u8);
        }
    }
    out
}

/// A map frame's place, for the degrees along its border: its map, and its view in points.
pub(super) type FrameView<'a> = (&'a Map, View);

/// Draws `b` round `e`'s box, outside it.
pub(super) fn border(pm: &mut Canvas, e: &Element, b: &LookBorder, at: Place, frame: Option<FrameView>) {
    let (x0, y0, w, h) = box_px(e, at);
    let (x0, y0) = (x0.round() as f32, y0.round() as f32);
    let (w, h) = (w as f32, h as f32);
    let wide = (b.width * at.k) as f32;
    let oval = matches!(&e.kind, ElementKind::MapFrame { shape: FrameShape::Circle | FrameShape::Ellipse, .. })
        || matches!(e.kind, ElementKind::Ellipse { .. });
    let steps = frame.filter(|_| !oval).map(|(m, v)| Steps::of(m, &v));
    // A shaped border goes over the element ([`border_over`]); round an oval it is two lines.
    let kind = match (super::ornaments::drawn_over(b.kind), oval) {
        (true, false) => return,
        (true, true) => BorderKind::Double,
        _ => b.kind,
    };
    plain_border(pm, (x0, y0, w, h), wide, kind, (b.color, b.paper), oval, steps.map(|s| (s, b.degrees && kind == b.kind)));
}

/// Draws a border with shape or ornament over its element, whose corners it may cover.
pub(super) fn border_over(pm: &mut Canvas, e: &Element, b: &LookBorder, at: Place) {
    let oval = matches!(&e.kind, ElementKind::MapFrame { shape: FrameShape::Circle | FrameShape::Ellipse, .. })
        || matches!(e.kind, ElementKind::Ellipse { .. });
    if !oval && super::ornaments::drawn_over(b.kind) {
        let (x, y, w, h) = box_px(e, at);
        super::ornaments::draw(pm, (x as f32, y as f32, w as f32, h as f32), (b.width * at.k) as f32, b.kind, b.color, b.paper);
    }
}

/// Lines round a box, `wide` pixels to the outermost, with a frame's degree steps, written if so
/// asked.
pub(super) fn plain_border(
    pm: &mut Canvas,
    (x0, y0, w, h): (f32, f32, f32, f32),
    wide: f32,
    kind: BorderKind,
    (color, paper): (Rgba, Rgba),
    oval: bool,
    steps: Option<(Steps, bool)>,
) {
    let ring = |pm: &mut Canvas, a: f32, z: f32, color: Rgba| {
        if color.a() == 0 || z <= a {
            return;
        }
        let mut pb = PathBuilder::new();
        for d in [a, z] {
            let Some(r) = Rect::from_ltrb(x0 - d, y0 - d, x0 + w + d, y0 + h + d) else { return };
            if oval { pb.push_oval(r) } else { pb.push_rect(r) }
        }
        if let Some(p) = pb.finish() {
            pm.fill_path(&p, &paint(color, 1.0), FillRule::EvenOdd, Transform::identity(), None);
        }
    };
    ring(pm, 0.0, wide, paper);
    // Each line between two shares of the width; the band the degrees go in.
    let (lines, band): (&[(f32, f32)], (f32, f32)) = match kind {
        BorderKind::Band => (&[(0.0, 1.0)], (0.2, 0.8)),
        BorderKind::Double => (&[(0.0, 0.07), (0.72, 1.0)], (0.10, 0.70)),
        BorderKind::Atlas => (&[(0.0, 0.13), (0.62, 0.66), (0.77, 0.80), (0.91, 1.0)], (0.15, 0.60)),
        BorderKind::Checker => (&[(0.0, 0.05), (0.26, 0.31), (0.92, 1.0)], (0.33, 0.90)),
        _ => (&[(0.84, 1.0)], (0.10, 0.80)),
    };
    if kind == BorderKind::Checker {
        checks(pm, (x0, y0, w, h), (0.05 * wide, 0.26 * wide), color, steps.as_ref().map(|s| &s.0));
    }
    for (a, z) in lines {
        ring(pm, a * wide, z * wide, color);
    }
    if let Some((steps, true)) = steps {
        let ink = if kind == BorderKind::Band { paper } else { color };
        steps.write(pm, (x0, y0, w, h), (band.0 * wide, band.1 * wide), ink);
    }
}

/// Segments dark by turns along the four sides, from `a` to `z` pixels out: a degree step each,
/// or evenly.
fn checks(pm: &mut Canvas, (x0, y0, w, h): (f32, f32, f32, f32), (a, z): (f32, f32), color: Rgba, steps: Option<&Steps>) {
    let even = |long: f32| -> Vec<(f32, bool)> {
        let n = ((long / (z * 3.2).max(1.0)).round() as usize).clamp(4, 60) & !1;
        (1..n).map(|i| (long * i as f32 / n as f32, i % 2 == 0)).collect()
    };
    let mut pb = PathBuilder::new();
    for side in 0..4usize {
        let long = if side < 2 { w } else { h };
        // Where it changes, and whether what comes before is dark.
        let mut marks: Vec<(f32, bool)> = match steps {
            Some(s) => s.sides[side].iter().map(|m| (m.at * long, m.n.rem_euclid(2) == 0)).collect(),
            None => even(long),
        };
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let last = marks.last().is_some_and(|m| m.1);
        marks.push((long, !last));
        let mut from = 0.0;
        for (to, dark) in marks {
            if dark && to > from {
                let r = match side {
                    0 => Rect::from_ltrb(x0 + from, y0 - z, x0 + to, y0 - a),
                    1 => Rect::from_ltrb(x0 + from, y0 + h + a, x0 + to, y0 + h + z),
                    2 => Rect::from_ltrb(x0 - z, y0 + from, x0 - a, y0 + to),
                    _ => Rect::from_ltrb(x0 + w + a, y0 + from, x0 + w + z, y0 + to),
                };
                if let Some(r) = r {
                    pb.push_rect(r);
                }
            }
            from = to;
        }
    }
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint(color, 1.0), FillRule::Winding, Transform::identity(), None);
    }
}

/// Where a degree step meets a side: how far along it (0 to 1), and which step it is.
struct Mark {
    at: f32,
    n: i64,
}

/// The degree steps along a frame's sides: top, bottom, left, right.
pub(super) struct Steps {
    step: f64,
    sides: [Vec<Mark>; 4],
}

impl Steps {
    fn of(map: &Map, view: &View) -> Steps {
        let globe = map.projection.is_globe().then(|| rustgis_map::globe::Globe::new(&view.camera, view.width, view.height));
        const N: usize = 200;
        let along = |side: usize| -> Vec<Option<f64>> {
            (0..=N)
                .map(|i| {
                    let t = i as f64 / N as f64;
                    let (x, y) = match side {
                        0 => (view.width * t, 0.0),
                        1 => (view.width * t, view.height),
                        2 => (0.0, view.height * t),
                        _ => (view.width, view.height * t),
                    };
                    crate::mapgrid::at(map, view, globe.as_ref(), x, y).map(|c| if side < 2 { c.x } else { c.y })
                })
                .collect()
        };
        let values = [along(0), along(1), along(2), along(3)];
        let span = |v: &[Option<f64>]| {
            let (lo, hi) = v.iter().flatten().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
            (hi - lo).max(0.0)
        };
        // About a label every 25 mm at most, and six across or more.
        let most = (view.width / PT_PER_MM / 17.0).clamp(3.0, 24.0);
        const STEPS: [f64; 18] = [
            30.0,
            20.0,
            10.0,
            5.0,
            2.0,
            1.0,
            0.5,
            1.0 / 3.0,
            0.25,
            1.0 / 6.0,
            1.0 / 12.0,
            1.0 / 30.0,
            1.0 / 60.0,
            1.0 / 120.0,
            1.0 / 180.0,
            1.0 / 360.0,
            1.0 / 720.0,
            1.0 / 3600.0,
        ];
        let across = span(&values[1]).max(1e-9);
        let step = STEPS.iter().copied().rfind(|s| across / s <= most).unwrap_or(STEPS[0]);
        let sides = values.map(|v| {
            let mut out = Vec::new();
            for (i, w) in v.windows(2).enumerate() {
                let [Some(a), Some(b)] = *w else { continue };
                // Across the date line it jumps.
                if (a - b).abs() > 90.0 || out.len() > 400 {
                    continue;
                }
                let (na, nb) = ((a / step).floor() as i64, (b / step).floor() as i64);
                if na == nb {
                    continue;
                }
                let n = na.max(nb);
                let t = (n as f64 * step - a) / (b - a);
                out.push(Mark { at: ((i as f64 + t) / N as f64) as f32, n });
            }
            out
        });
        Steps { step, sides }
    }

    fn write(&self, pm: &mut Canvas, (x0, y0, w, h): (f32, f32, f32, f32), (a, z): (f32, f32), ink: Rgba) {
        let px = ((z - a) * 0.62).max(1.0);
        let mid = (a + z) / 2.0;
        let tick = |pm: &mut Canvas, l: f32, t: f32, r: f32, b: f32| {
            if let Some(q) = Rect::from_ltrb(l, t, r, b) {
                pm.fill_path(&PathBuilder::from_rect(q), &paint(ink, 1.0), FillRule::Winding, Transform::identity(), None);
            }
        };
        let thin = ((z - a) * 0.035).max(0.35);
        for (side, marks) in self.sides.iter().enumerate() {
            let long = if side < 2 { w } else { h };
            let mut last = f32::MIN;
            for m in marks.iter().filter(|m| (0.0..=1.0).contains(&m.at)) {
                let at = m.at * long;
                let text = degrees(m.n as f64 * self.step, side < 2);
                let wide = text::measure(&text, px / 1.33, false);
                // One that runs past its side's end, or into the one before it, is left out.
                if at - wide / 2.0 < last || at < wide / 2.0 || at > long - wide / 2.0 {
                    continue;
                }
                last = at + wide / 2.0 + px * 0.7;
                let (bit, half) = ((z - a) * 0.14, thin / 2.0);
                match side {
                    0 => {
                        tick(pm, x0 + at - half, y0 - a - bit, x0 + at + half, y0 - a);
                        text::text_at(pm, &text, x0 + at, y0 - mid, px, ink, false, text::Align::Center, false);
                    }
                    1 => {
                        tick(pm, x0 + at - half, y0 + h + a, x0 + at + half, y0 + h + a + bit);
                        text::text_at(pm, &text, x0 + at, y0 + h + mid, px, ink, false, text::Align::Center, false);
                    }
                    2 => {
                        tick(pm, x0 - a - bit, y0 + at - half, x0 - a, y0 + at + half);
                        upright(pm, &text, x0 - mid, y0 + at, px, ink);
                    }
                    _ => {
                        tick(pm, x0 + w + a, y0 + at - half, x0 + w + a + bit, y0 + at + half);
                        upright(pm, &text, x0 + w + mid, y0 + at, px, ink);
                    }
                }
            }
        }
    }
}

/// A text about (`cx`, `cy`) read from the bottom up.
fn upright(pm: &mut Canvas, s: &str, cx: f32, cy: f32, px: f32, ink: Rgba) {
    let tw = (text::measure(s, px / 1.33, false) + px * 0.4).ceil().max(1.0);
    let th = (px * 1.6).ceil().max(1.0);
    let t = Transform::from_row(0.0, -1.0, 1.0, 0.0, (cx - th / 2.0).round(), (cy + tw / 2.0).round());
    if pm.is_recording() {
        pm.with_transform(t, |c| text::text_at(c, s, tw / 2.0, th / 2.0, px, ink, false, text::Align::Center, false));
        return;
    }
    let Some(mut tmp) = Canvas::new(tw as u32, th as u32) else { return };
    text::text_at(&mut tmp, s, tw / 2.0, th / 2.0, px, ink, false, text::Align::Center, false);
    let nearest = PixmapPaint { quality: tiny_skia::FilterQuality::Nearest, ..PixmapPaint::default() };
    pm.draw_pixmap(0, 0, tmp.pixmap().as_ref(), &nearest, t, None);
}

/// Degrees, minutes and seconds with their hemisphere: `23°40'W`.
fn degrees(v: f64, lon: bool) -> String {
    let s = (v.abs() * 3600.0).round() as i64;
    let (d, m, s) = (s / 3600, s / 60 % 60, s % 60);
    let side = match (lon, v > 0.0) {
        _ if d == 0 && m == 0 && s == 0 => "",
        (true, true) => "E",
        (true, false) => "W",
        (false, true) => "N",
        (false, false) => "S",
    };
    match (m, s) {
        (0, 0) => format!("{d}°{side}"),
        (_, 0) => format!("{d}°{m:02}'{side}"),
        _ => format!("{d}°{m:02}'{s:02}\"{side}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrees_read_as_a_map_has_them() {
        assert_eq!(degrees(-23.0 - 2.0 / 3.0, true), "23°40'W");
        assert_eq!(degrees(12.0, false), "12°N");
        assert_eq!(degrees(0.0, true), "0°");
    }

    #[test]
    fn a_bend_keeps_the_middle_near_and_moves_the_ends() {
        let mut pm = Pixmap::new(200, 200).unwrap();
        let bar = Rect::from_xywh(20.0, 95.0, 160.0, 10.0).unwrap();
        pm.fill_rect(bar, &paint(Rgba::rgb(0, 0, 0), 1.0), Transform::identity(), None);
        let e =
            Element { x: 0.0, y: 0.0, w: 200.0, h: 200.0, ..Layout::new("t", 10.0, 10.0).elements.first().cloned().unwrap_or_else(blank) };
        let at = Place { k: 1.0, origin: (0.0, 0.0) };
        let ink = |bend: f64| {
            let out = swung(pm.clone(), &e, &Look { bend, ..Look::default() }, at);
            let row = |x: u32| {
                (0..200).filter(|y| out.pixel(x, *y).unwrap().alpha() > 127).map(f64::from).sum::<f64>()
                    / (0..200).filter(|y| out.pixel(x, *y).unwrap().alpha() > 127).count().max(1) as f64
            };
            (row(100), row(40))
        };
        let (mid, end) = ink(60.0);
        assert!(mid + 8.0 < end, "up in the middle: {mid} {end}");
        let (mid, end) = ink(-60.0);
        assert!(mid > end + 8.0, "down in the middle: {mid} {end}");
    }

    fn blank() -> Element {
        let mut l = Layout::new("t", 200.0, 200.0);
        l.add("t", (0.0, 0.0, 10.0, 10.0), ElementKind::text("t", 10.0, Rgba::rgb(0, 0, 0), false));
        l.elements.remove(0)
    }
}
