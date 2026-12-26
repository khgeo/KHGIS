//! The storybook map's pen (`map.storybook`): mountains, hills and trees drawn one by one, as on
//! the maps in the front of adventure stories, each hiding what stands behind it. All of them are
//! drawn here, from a few lines and chance; none is a picture.

use super::draw::{Kind, Stroke, chance};

/// What a storybook map is drawn of: `w` × `h` cells, the first row in the north.
pub struct Land<'a> {
    pub w: usize,
    pub h: usize,
    /// How mountainous each cell is, 0 level to 1.
    pub rise: &'a [f32],
    pub forest: &'a [bool],
    pub water: &'a [bool],
    /// Rivers' places in cells.
    pub rivers: &'a [Vec<(f32, f32)>],
    /// Cells between strokes.
    pub gap: f32,
    /// How large mountains and trees are, 1 the usual.
    pub size: f32,
}

/// Mask cells a map cell.
const FINE: f32 = 2.0;

/// What is hidden already, at [`FINE`] times the grid.
struct Hidden {
    w: usize,
    h: usize,
    on: Vec<bool>,
}

impl Hidden {
    fn at(&self, p: (f32, f32)) -> bool {
        let (x, y) = (p.0 * FINE, p.1 * FINE);
        x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h && self.on[y as usize * self.w + x as usize]
    }

    /// Hides what a closed outline covers.
    fn cover(&mut self, ring: &[(f32, f32)]) {
        let top = ring.iter().map(|p| p.1).fold(f32::MAX, f32::min) * FINE;
        let low = ring.iter().map(|p| p.1).fold(f32::MIN, f32::max) * FINE;
        for y in top.max(0.0) as usize..(low.max(0.0).ceil() as usize).min(self.h) {
            let at = y as f32 + 0.5;
            let mut cross: Vec<f32> = Vec::new();
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let (a, b) = ((a.0 * FINE, a.1 * FINE), (b.0 * FINE, b.1 * FINE));
                if (a.1 <= at) != (b.1 <= at) {
                    cross.push(a.0 + (b.0 - a.0) * (at - a.1) / (b.1 - a.1));
                }
            }
            cross.sort_by(f32::total_cmp);
            for p in cross.as_chunks::<2>().0 {
                let (from, to) = (p[0].max(0.0).round() as usize, (p[1].max(0.0).round() as usize).min(self.w));
                if from < to {
                    self.on[y * self.w + from..y * self.w + to].fill(true);
                }
            }
        }
    }

    /// The parts of a line that are not hidden.
    fn seen(&self, line: &[(f32, f32)], kind: Kind, weight: u8, out: &mut Vec<Stroke>) {
        let mut run: Vec<(f32, f32)> = Vec::new();
        let mut flush = |run: &mut Vec<(f32, f32)>| {
            if run.len() > 1 {
                out.push(Stroke { kind, weight, line: std::mem::take(run) });
            }
            run.clear();
        };
        for e in line.windows(2) {
            let long = (e[1].0 - e[0].0).hypot(e[1].1 - e[0].1);
            let n = (long * FINE).ceil().max(1.0) as usize;
            let mut last = None;
            for k in 0..=n {
                let t = k as f32 / n as f32;
                let p = (e[0].0 + (e[1].0 - e[0].0) * t, e[0].1 + (e[1].1 - e[0].1) * t);
                if self.at(p) {
                    // Where it goes behind.
                    run.extend(last.take());
                    flush(&mut run);
                } else if run.is_empty() || k == n {
                    run.push(p);
                } else if k > 0 {
                    last = Some(p);
                }
            }
        }
        flush(&mut run);
    }
}

/// One thing standing on the map: its strokes and its outline.
struct Figure {
    foot: f32,
    lines: Vec<(u8, Vec<(f32, f32)>)>,
    outline: Vec<(f32, f32)>,
    kind: Kind,
}

/// A mountain with its foot's middle at (`x`, `y`), `wide` from there to each side and `tall`.
fn mountain(x: f32, y: f32, wide: f32, tall: f32, gap: f32, id: usize) -> Figure {
    let c = |k: u32| chance(id, 77, k);
    let top = (x + (c(1) - 0.5) * wide * 0.36, y - tall);
    // A side from the top to a foot, stepping in and out.
    let side = |to: (f32, f32), salt: u32| -> Vec<(f32, f32)> {
        let n = 6;
        (0..=n)
            .map(|k| {
                let t = k as f32 / n as f32;
                let bow = (t * std::f32::consts::PI).sin();
                let step = if k == 0 || k == n { 0.0 } else { (c(salt + k) - 0.5) * wide * 0.17 };
                let across = t.powf(0.94);
                (top.0 + (to.0 - top.0) * across + step * bow, top.1 + (to.1 - top.1) * t)
            })
            .collect()
    };
    let left = side((x - wide, y + (c(2) - 0.5) * tall * 0.08), 10);
    let right = side((x + wide, y + (c(3) - 0.5) * tall * 0.08), 20);
    let mut lines = vec![(2, left.clone()), (3, right.clone())];
    // The ridge coming forward from the top.
    let ridge_foot = (x + wide * (0.02 + 0.22 * c(4)), y - tall * 0.12);
    let ridge: Vec<(f32, f32)> = (0..=5)
        .map(|k| {
            let t = k as f32 / 5.0;
            let zig = if k == 0 { 0.0 } else { (c(30 + k) - 0.5) * wide * 0.2 };
            (top.0 + (ridge_foot.0 - top.0) * t + zig, top.1 + (ridge_foot.1 - top.1) * t)
        })
        .collect();
    lines.push((2, ridge.clone()));
    let on = |l: &[(f32, f32)], t: f32| {
        let k = t.clamp(0.0, 1.0) * (l.len() - 1) as f32;
        let i = (k as usize).min(l.len() - 2);
        let u = k - i as f32;
        (l[i].0 + (l[i + 1].0 - l[i].0) * u, l[i].1 + (l[i + 1].1 - l[i].1) * u)
    };
    // The far side in shade: strokes slanting from the ridge down toward the right side.
    let n = (tall / (gap * 0.62)).clamp(4.0, 14.0) as usize;
    for k in 0..n {
        let t = 0.10 + 0.78 * (k as f32 + 0.4 * c(40 + k as u32)) / n as f32;
        let from = on(&ridge, t);
        let to = on(&right, (t + 0.20).min(0.99));
        let reach = 0.55 + 0.4 * c(60 + k as u32);
        let end = (from.0 + (to.0 - from.0) * reach, from.1 + (to.1 - from.1) * reach);
        let mid = ((from.0 + end.0) / 2.0 + wide * 0.02, (from.1 + end.1) / 2.0 - tall * 0.015);
        lines.push((if k % 3 == 0 { 2 } else { 1 }, vec![from, mid, end]));
    }
    // A few folds on the lit side.
    for k in 0..2u32 {
        let from = on(&left, 0.30 + 0.28 * k as f32 + 0.1 * c(80 + k));
        lines.push((
            1,
            vec![from, (from.0 + wide * 0.10, from.1 + tall * 0.10), (from.0 + wide * 0.13, from.1 + tall * (0.20 + 0.1 * c(84 + k)))],
        ));
    }
    let mut outline = left;
    outline.reverse();
    outline.extend(right.into_iter().skip(1));
    Figure { foot: y, lines, outline, kind: Kind::Mountain }
}

/// A hill: a low bow with a few short strokes under its right.
fn hill(x: f32, y: f32, wide: f32, id: usize) -> Figure {
    let c = |k: u32| chance(id, 78, k);
    let tall = wide * (0.42 + 0.2 * c(1));
    let bow: Vec<(f32, f32)> = (0..=8)
        .map(|k| {
            let a = std::f32::consts::PI * (1.0 - k as f32 / 8.0);
            (x + a.cos() * wide, y - a.sin().max(0.0).powf(0.8) * tall)
        })
        .collect();
    let mut lines = vec![(2, bow.clone())];
    for k in 0..3u8 {
        let at = bow[5 + usize::from(k)];
        lines.push((1, vec![(at.0 - wide * 0.05, at.1 + tall * 0.14), (at.0 - wide * 0.12, at.1 + tall * (0.36 - 0.06 * f32::from(k)))]));
    }
    Figure { foot: y, lines, outline: bow, kind: Kind::Mountain }
}

/// A tree: a crown of bumps, shaded at its right, on a trunk where its foot shows.
fn tree(x: f32, y: f32, r: f32, trunk: bool, id: usize) -> Figure {
    let c = |k: u32| chance(id, 79, k);
    let mid = (x, y - r * 1.25);
    let bumps = 6;
    let mut crown = Vec::new();
    for k in 0..bumps {
        let a = std::f32::consts::TAU * (k as f32 + 0.5 * c(3)) / bumps as f32;
        let (s, co) = a.sin_cos();
        let from = (mid.0 + co * r * 0.62, mid.1 + s * r * 0.58);
        for j in 0..4 {
            let b = a + (j as f32 / 3.0 - 0.5) * 2.0;
            let (s, co) = b.sin_cos();
            crown.push((from.0 + co * r * 0.42, from.1 + s * r * 0.42));
        }
    }
    let mut ring = crown.clone();
    ring.push(crown[0]);
    let mut lines = vec![(1, ring)];
    for k in 0..2u8 {
        let d = 0.22 + 0.24 * f32::from(k);
        lines.push((
            1,
            vec![(mid.0 + r * d, mid.1 + r * 0.05), (mid.0 + r * (d - 0.05), mid.1 + r * 0.42), (mid.0 + r * (d - 0.22), mid.1 + r * 0.66)],
        ));
    }
    if trunk {
        let top = mid.1 + r * 0.9;
        lines.push((2, vec![(x - r * 0.12, top), (x - r * 0.14, y + r * 0.15)]));
        lines.push((2, vec![(x + r * 0.12, top), (x + r * 0.16, y + r * 0.15)]));
    }
    Figure { foot: y, lines, outline: crown, kind: Kind::Tree }
}

/// Draws the mountains, hills, trees and rivers.
pub fn draw(l: &Land) -> Vec<Stroke> {
    let (w, h) = (l.w, l.h);
    let n = w * h;
    if w < 8 || h < 8 || l.rise.len() != n || l.forest.len() != n || l.water.len() != n {
        return Vec::new();
    }
    let size = 1.3 * l.size.clamp(0.3, 4.0);
    let cell = |x: f32, y: f32| -> Option<usize> {
        (x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h).then(|| y as usize * w + x as usize)
    };
    let mut figures: Vec<Figure> = Vec::new();
    // Mountains closer up and down than side to side, which strings them into ranges.
    let (dx, dy) = (l.gap * 5.0 * size, l.gap * 3.0 * size);
    for r in 0..(h as f32 / dy) as usize + 1 {
        for c in 0..(w as f32 / dx) as usize + 1 {
            let x = (c as f32 + if r % 2 == 0 { 0.0 } else { 0.5 } + 0.75 * (chance(c, r, 31) - 0.5)) * dx;
            let y = (r as f32 + 0.6 * (chance(c, r, 32) - 0.5)) * dy;
            let Some(i) = cell(x, y) else { continue };
            let rise = l.rise[i];
            // Its foot on dry land.
            if l.water[i] || cell(x, y + dy * 0.3).is_some_and(|j| l.water[j]) || !rise.is_finite() {
                continue;
            }
            let id = r * 4099 + c;
            if rise > 0.26 {
                let wide = l.gap * size * (2.0 + 1.9 * rise) * (0.85 + 0.3 * chance(c, r, 33));
                let tall = wide * (0.92 + 0.45 * rise) * (0.85 + 0.3 * chance(c, r, 34));
                figures.push(mountain(x, y, wide, tall, l.gap, id));
            } else if rise > 0.11 && chance(c, r, 35) < 0.72 {
                figures.push(hill(x, y, l.gap * size * (1.0 + 2.6 * rise), id));
            }
        }
    }
    let hills = figures.len();
    let (dx, dy) = (l.gap * 1.75 * size, l.gap * 1.15 * size);
    for r in 0..(h as f32 / dy) as usize + 1 {
        for c in 0..(w as f32 / dx) as usize + 1 {
            let x = (c as f32 + if r % 2 == 0 { 0.0 } else { 0.5 } + 0.4 * (chance(c, r, 41) - 0.5)) * dx;
            let y = (r as f32 + 0.4 * (chance(c, r, 42) - 0.5)) * dy;
            let Some(i) = cell(x, y) else { continue };
            // Trees at the feet of mountains, none up them.
            if !l.forest[i] || l.water[i] || l.rise[i] > 0.26 {
                continue;
            }
            let edge = cell(x, y + dy * 1.3).is_none_or(|j| !l.forest[j]);
            figures.push(tree(x, y, l.gap * size * (0.78 + 0.24 * chance(c, r, 43)), edge, hills + r * 4099 + c));
        }
    }
    // The nearest first: each hides what is drawn after it.
    figures.sort_by(|a, b| b.foot.total_cmp(&a.foot));
    let (mw, mh) = ((w as f32 * FINE) as usize, (h as f32 * FINE) as usize);
    let mut hidden = Hidden { w: mw, h: mh, on: vec![false; mw * mh] };
    let mut out = Vec::new();
    for f in &figures {
        for (weight, line) in &f.lines {
            hidden.seen(line, f.kind, *weight, &mut out);
        }
        hidden.cover(&f.outline);
    }
    for r in l.rivers {
        hidden.seen(r, Kind::River, 2, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountains_and_trees_stand_where_they_should_and_hide_what_is_behind() {
        let (w, h) = (300usize, 200usize);
        let rise: Vec<f32> = (0..w * h).map(|i| if i % w < 120 { 0.7 } else { 0.0 }).collect();
        let forest: Vec<bool> = (0..w * h).map(|i| i % w > 180 && i / w < 100).collect();
        let water: Vec<bool> = (0..w * h).map(|i| i / w > 170).collect();
        let river = vec![(10.0, 5.0), (10.0, 165.0)];
        let l = Land { w, h, rise: &rise, forest: &forest, water: &water, rivers: std::slice::from_ref(&river), gap: 5.0, size: 1.0 };
        let all = draw(&l);
        let of = |k: Kind| all.iter().filter(move |s| s.kind == k).collect::<Vec<_>>();
        assert!(of(Kind::Mountain).len() > 200 && of(Kind::Tree).len() > 200);
        assert!(of(Kind::Mountain).iter().all(|s| s.line.iter().all(|p| p.0 < 150.0 && p.1 < 172.0)));
        assert!(of(Kind::Tree).iter().all(|s| s.line.iter().all(|p| p.0 > 170.0 && p.1 < 106.0)));
        let long = |s: &Stroke| s.line.windows(2).map(|e| (e[1].0 - e[0].0).hypot(e[1].1 - e[0].1)).sum::<f32>();
        let shown: f32 = of(Kind::River).iter().map(|s| long(s)).sum();
        assert!(shown < 120.0, "the river goes behind the mountains: {shown}");
        assert_eq!(all.len(), draw(&l).len());
    }
}
