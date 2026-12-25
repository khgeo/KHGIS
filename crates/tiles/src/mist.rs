//! Valley mist: the pale haze lying in the valleys of Eduard Imhof's relief paintings, and the
//! broad light and shade of whole ridges beneath it.
//!
//! Mist lies where ground is low *for its surroundings*, not low above the sea: a valley floor
//! high in the mountains takes it as a plain does. So each place is measured between the lowest
//! and the highest ground within a window round it. The windows are worked out on a coarse grid
//! kept to the ground (`phase`), so pictures drawn side by side meet without a seam and the mist
//! doesn't swim as the map moves.

/// The least height between a window's lowest and highest ground, in the heights' own units: over
/// flatter country the ground counts as low throughout rather than its smallest bumps as hills.
const LEAST_RELIEF: f32 = 60.0;

/// Coarse cells to a window's radius, and the reach of each of the two smoothings after it.
const RADIUS: usize = 6;
const SMOOTH: usize = 3;

/// The share of the local relief the mist fills: whole below the first, gone above the second.
const FILLS: (f32, f32) = (0.02, 0.42);

/// The blue-grey of the mist's edge, and the light and shade of whole ridges.
const EDGE: [f32; 3] = [140.0 / 191.0, 143.0 / 191.0, 166.0 / 191.0];
const LIGHT: [f32; 3] = [1.0, 0.95, 0.78];
const SHADE: [f32; 3] = [0.36, 0.35, 0.52];

/// How the mist is laid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mist {
    pub color: [u8; 3],
    /// How thick, 0 (none) to 1 (hides the valley floors).
    pub amount: f32,
    /// How strongly whole ridges are lit and shaded, 0 to 1.
    pub broad: f32,
    /// The window's radius, pixels: about the width of the valleys to fill.
    pub size: f32,
    /// The sun's direction on the picture, degrees clockwise from up.
    pub azimuth: f32,
}

impl Mist {
    /// How far past a picture's edge heights are needed for it to meet its neighbours, pixels.
    pub fn margin(size: f32) -> usize {
        (cell(size) * (RADIUS + 2 * SMOOTH + 2) as f64).ceil() as usize
    }
}

/// A coarse cell's side, pixels.
fn cell(size: f32) -> f64 {
    (f64::from(size.clamp(2.0, 2000.0)) / RADIUS as f64).max(1.0)
}

/// The surroundings of each place in a picture, ready to lay the mist.
pub struct Field {
    mist: Mist,
    step: f64,
    /// Where the first cell's centre is, pixels from the picture's first pixel's.
    from: (f64, f64),
    w: usize,
    /// Each cell's lowest ground, local relief and broad light (−1 shaded to 1 lit).
    cells: Vec<[f32; 3]>,
}

impl Field {
    /// Measures the surroundings in a `w` × `h` picture whose pixel (x, y) is at `height(x, y)`
    /// (NaN: none), which may be asked as far as `margin` pixels past the edges. `phase` is the
    /// first pixel's place in the map's own pixel grid.
    pub fn new(
        height: impl Fn(isize, isize) -> f32,
        (w, h): (usize, usize),
        margin: usize,
        phase: (f64, f64),
        mist: Mist,
    ) -> Option<Field> {
        if w == 0 || h == 0 || !(phase.0.is_finite() && phase.1.is_finite()) || !(mist.amount > 0.0 || mist.broad > 0.0) {
            return None;
        }
        let step = cell(mist.size);
        let m = margin as f64;
        let first = |p: f64| ((p - m) / step).floor();
        let count = |p: f64, n: usize| (((p + n as f64 + m) / step).ceil() - first(p)) as usize + 1;
        let (i0, j0) = (first(phase.0), first(phase.1));
        let (cw, ch) = (count(phase.0, w), count(phase.1, h));
        let from = (i0 * step - phase.0, j0 * step - phase.1);
        // Each cell's lowest, highest and mean ground, from nine places in it.
        let n = cw.checked_mul(ch)?;
        let (mut low, mut high, mut mean) = (vec![f32::NAN; n], vec![f32::NAN; n], vec![f32::NAN; n]);
        let (mx, my) = (margin as isize, margin as isize);
        for (k, ((lo, hi), me)) in low.iter_mut().zip(&mut high).zip(&mut mean).enumerate() {
            let (cx, cy) = (from.0 + (k % cw) as f64 * step, from.1 + (k / cw) as f64 * step);
            let (mut sum, mut seen) = (0.0f32, 0u32);
            for d in 0..9 {
                let at = |c: f64, o: i32| (c + f64::from(o - 1) * step / 3.0).round() as isize;
                let (x, y) = (at(cx, d % 3), at(cy, d / 3));
                if x < -mx || y < -my || x >= w as isize + mx || y >= h as isize + my {
                    continue;
                }
                let v = height(x, y);
                if v.is_finite() {
                    *lo = lo.min(v);
                    *hi = hi.max(v);
                    sum += v;
                    seen += 1;
                }
            }
            if seen > 0 {
                *me = sum / seen as f32;
            }
        }
        let low = smooth(&smooth(&window(&low, cw, f32::min), cw), cw);
        let high = smooth(&smooth(&window(&high, cw, f32::max), cw), cw);
        let mean = if mist.broad > 0.0 { smooth(&smooth(&mean, cw), cw) } else { mean };
        let (sun_x, sun_y) = (mist.azimuth.to_radians().sin(), -mist.azimuth.to_radians().cos());
        let at = |x: usize, y: usize| mean.get(y * cw + x).copied().filter(|v| v.is_finite());
        let cells = low
            .iter()
            .zip(&high)
            .enumerate()
            .map(|(k, (lo, hi))| {
                let relief = (hi - lo).max(LEAST_RELIEF);
                let (x, y) = (k % cw, k / cw);
                let lit = match (x.checked_sub(1), y.checked_sub(1)) {
                    (Some(l), Some(u)) if x + 1 < cw && y + 1 < ch => match (at(l, y), at(x + 1, y), at(x, u), at(x, y + 1)) {
                        (Some(l), Some(r), Some(u), Some(d)) => {
                            let k = 0.5 * RADIUS as f32 / relief;
                            ((-(r - l) * sun_x - (d - u) * sun_y) * k).clamp(-1.0, 1.0)
                        }
                        _ => 0.0,
                    },
                    _ => 0.0,
                };
                [*lo, relief, lit]
            })
            .collect();
        Some(Field { mist, step, from, w: cw, cells })
    }

    /// Lights and mists the premultiplied pixel (`x`, `y`), at `height`.
    pub fn lay(&self, px: &mut [u8; 4], x: usize, y: usize, height: f32) {
        if px[3] == 0 || !height.is_finite() {
            return;
        }
        // The surroundings there, blended from the four cells round it.
        let (u, v) = (((x as f64 - self.from.0) / self.step).max(0.0), ((y as f64 - self.from.1) / self.step).max(0.0));
        let (i, j) = (u as usize, v as usize);
        let (fu, fv) = ((u - i as f64) as f32, (v - j as f64) as f32);
        if i + 1 >= self.w {
            return;
        }
        let row = |r: usize| self.cells.get(r * self.w + i..r * self.w + i + 2);
        let (Some([a, b]), Some([c, d])) = (row(j), row(j + 1)) else { return };
        let mut s = [0.0f32; 3];
        for (k, s) in s.iter_mut().enumerate() {
            let (t, u) = (a[k] + (b[k] - a[k]) * fu, c[k] + (d[k] - c[k]) * fu);
            *s = t + (u - t) * fv;
        }
        let [low, relief, lit] = s;
        if !low.is_finite() || relief <= 0.0 {
            return;
        }
        let rel = (height - low) / relief;
        let t = ((rel - FILLS.0) / (FILLS.1 - FILLS.0)).clamp(0.0, 1.0);
        let fog = 1.0 - t * t * (3.0 - 2.0 * t);
        let edge = (4.0 * fog * (1.0 - fog)) * 0.45 * self.mist.amount;
        let fog = fog * self.mist.amount;
        let broad = lit * self.mist.broad;
        let alpha = f32::from(px[3]);
        for k in 0..3 {
            let mut c = f32::from(px[k]);
            if broad >= 0.0 {
                c += (LIGHT[k] * alpha - c) * broad * 0.5;
            } else {
                c *= 1.0 + broad * (1.0 - SHADE[k]);
            }
            c *= 1.0 - edge * (1.0 - EDGE[k]);
            c += (f32::from(self.mist.color[k]) / 255.0 * alpha - c) * fog;
            px[k] = (c + 0.5).clamp(0.0, alpha) as u8;
        }
    }
}

/// Runs `f` along the rows and then the columns of `grid` (`w` wide): each is given a line and
/// writes the line made from it.
fn both_ways(grid: &[f32], w: usize, f: impl Fn(&[f32], &mut [f32])) -> Vec<f32> {
    let h = grid.len() / w.max(1);
    let mut across = vec![f32::NAN; grid.len()];
    for (line, out) in grid.chunks_exact(w).zip(across.chunks_exact_mut(w)) {
        f(line, out);
    }
    let mut done = vec![f32::NAN; grid.len()];
    let (mut line, mut out) = (vec![0.0; h], vec![0.0; h]);
    for x in 0..w {
        for (l, v) in line.iter_mut().zip(across.iter().skip(x).step_by(w)) {
            *l = *v;
        }
        f(&line, &mut out);
        for (d, v) in done.iter_mut().skip(x).step_by(w).zip(&out) {
            *d = *v;
        }
    }
    done
}

/// The least or greatest (`pick`) within [`RADIUS`] cells of each, missing ones passed over.
fn window(grid: &[f32], w: usize, pick: fn(f32, f32) -> f32) -> Vec<f32> {
    both_ways(grid, w, |line, out| {
        for (i, o) in out.iter_mut().enumerate() {
            let near = line.get(i.saturating_sub(RADIUS)..(i + RADIUS + 1).min(line.len())).unwrap_or(&[]);
            // f32's own least and greatest pass over a missing one.
            *o = near.iter().copied().fold(f32::NAN, pick);
        }
    })
}

/// Each cell the mean of those within [`SMOOTH`], nearer ones more, missing ones passed over.
fn smooth(grid: &[f32], w: usize) -> Vec<f32> {
    both_ways(grid, w, |line, out| {
        for (i, o) in out.iter_mut().enumerate() {
            let from = i.saturating_sub(SMOOTH);
            let near = line.get(from..(i + SMOOTH + 1).min(line.len())).unwrap_or(&[]);
            let (mut sum, mut weight) = (0.0f32, 0.0f32);
            for (k, v) in near.iter().enumerate().filter(|(_, v)| v.is_finite()) {
                let share = (SMOOTH + 1 - (from + k).abs_diff(i)) as f32;
                sum += v * share;
                weight += share;
            }
            *o = if weight > 0.0 { sum / weight } else { f32::NAN };
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIST: Mist = Mist { color: [234, 241, 228], amount: 0.9, broad: 0.0, size: 24.0, azimuth: 315.0 };

    /// A valley running south, its floor at 1000 m and its ridges 600 m above it, 80 pixels apart.
    fn valley(x: isize, _: isize) -> f32 {
        1300.0 - 300.0 * (x as f32 / 80.0 * std::f32::consts::TAU).cos()
    }

    fn laid(f: &Field, x: usize, y: usize, height: f32) -> [u8; 4] {
        let mut px = [90, 60, 30, 255];
        f.lay(&mut px, x, y, height);
        px
    }

    #[test]
    fn mist_lies_in_the_valleys_however_high_and_leaves_the_ridges() {
        for lift in [0.0, 3000.0] {
            let h = |x, y| valley(x, y) + lift;
            let f = Field::new(h, (160, 64), Mist::margin(24.0), (0.0, 0.0), MIST).unwrap();
            let floor = laid(&f, 80, 32, h(80, 32));
            let ridge = laid(&f, 40, 32, h(40, 32));
            assert!(floor[0] > 200 && floor[2] > 190, "{lift}: {floor:?}");
            assert_eq!(ridge, [90, 60, 30, 255], "{lift}");
        }
    }

    #[test]
    fn pictures_side_by_side_meet() {
        let m = Mist::margin(24.0);
        let mist = Mist { broad: 0.6, ..MIST };
        let h = |x: isize, y: isize| valley(x, y) + (y as f32 / 23.0).sin() * 120.0;
        let whole = Field::new(h, (200, 64), m, (5000.3, 70.1), mist).unwrap();
        let right = Field::new(|x, y| h(x + 100, y), (100, 64), m, (5100.3, 70.1), mist).unwrap();
        for y in [0, 31, 63] {
            for x in [0, 1, 50, 99] {
                let v = h(x as isize + 100, y as isize);
                assert_eq!(laid(&whole, x + 100, y, v), laid(&right, x, y, v), "{x}, {y}");
            }
        }
    }

    #[test]
    fn broad_light_falls_on_the_sunny_side_and_gaps_are_left() {
        let mist = Mist { amount: 0.0, broad: 1.0, ..MIST };
        let f = Field::new(valley, (160, 64), Mist::margin(24.0), (0.0, 0.0), mist).unwrap();
        // West of a ridge the ground faces the north-west sun; east of it, away.
        let (sunny, shady) = (laid(&f, 20, 32, 1300.0), laid(&f, 60, 32, 1300.0));
        assert!(sunny[0] > 90 && shady[0] < 90, "{sunny:?} {shady:?}");
        assert_eq!(laid(&f, 20, 32, f32::NAN), [90, 60, 30, 255]);
        let none = Field::new(|_, _| f32::NAN, (32, 32), 8, (0.0, 0.0), MIST).unwrap();
        assert_eq!(laid(&none, 5, 5, 10.0), [90, 60, 30, 255]);
        assert!(Field::new(valley, (32, 32), 8, (0.0, 0.0), Mist { amount: 0.0, broad: 0.0, ..MIST }).is_none());
        // See-through pixels stay so.
        let mut px = [0, 0, 0, 0];
        f.lay(&mut px, 20, 32, 1300.0);
        assert_eq!(px, [0; 4]);
    }
}
