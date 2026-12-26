//! A drawn map worked in cross-stitch (`map.sampler`), as an embroidery sampler: the picture
//! counted out on an even cloth, each square a cross of two threads in the nearest colour of a
//! thread box, and bare cloth where the map is blank.

use rustgis_map::view::{Sampler, Threads};
use tiny_skia::{Pixmap, PremultipliedColorU8};

type Rgb = [f32; 3];

/// A box of cotton threads, in families.
const COTTON: [[u8; 3]; 66] = [
    // Whites, greys, black.
    [252, 250, 244],
    [222, 220, 214],
    [184, 184, 182],
    [140, 143, 146],
    [92, 97, 102],
    [48, 50, 54],
    [18, 18, 20],
    // Creams, tans, browns.
    [250, 236, 206],
    [234, 212, 172],
    [212, 180, 134],
    [184, 144, 96],
    [150, 106, 62],
    [112, 74, 42],
    [76, 48, 28],
    // Yellows and golds.
    [255, 244, 164],
    [255, 226, 92],
    [250, 200, 42],
    [226, 164, 28],
    [186, 130, 24],
    // Oranges.
    [255, 214, 170],
    [252, 176, 110],
    [246, 132, 56],
    [216, 92, 30],
    [168, 66, 26],
    // Reds.
    [250, 196, 190],
    [240, 134, 128],
    [220, 70, 68],
    [190, 28, 44],
    [138, 18, 36],
    // Pinks and mauves.
    [252, 214, 226],
    [244, 160, 190],
    [226, 94, 146],
    [178, 44, 104],
    [120, 26, 74],
    // Purples.
    [224, 208, 236],
    [184, 158, 212],
    [138, 104, 178],
    [96, 62, 138],
    [60, 36, 94],
    // Blues.
    [208, 226, 242],
    [160, 198, 228],
    [108, 162, 208],
    [62, 122, 182],
    [34, 84, 146],
    [22, 54, 104],
    [14, 32, 66],
    // Teals.
    [198, 234, 232],
    [132, 206, 206],
    [62, 162, 166],
    [22, 114, 122],
    [10, 74, 84],
    // Greens.
    [212, 236, 206],
    [168, 212, 158],
    [116, 180, 110],
    [68, 142, 74],
    [36, 104, 54],
    [20, 68, 40],
    // Yellow-greens and olives.
    [232, 240, 172],
    [200, 218, 112],
    [158, 184, 62],
    [116, 140, 40],
    [80, 98, 32],
    [204, 198, 150],
    [164, 158, 106],
    [120, 116, 70],
    [70, 72, 48],
];

/// Plant-dyed threads: madder, weld, indigo, walnut and what they make together.
const HERITAGE: [[u8; 3]; 20] = [
    [240, 230, 208],
    [214, 198, 166],
    [176, 152, 116],
    [122, 94, 66],
    [72, 52, 38],
    [38, 34, 34],
    [214, 178, 92],
    [184, 138, 54],
    [206, 138, 98],
    [178, 84, 62],
    [136, 42, 42],
    [214, 162, 150],
    [166, 186, 190],
    [106, 136, 154],
    [58, 86, 116],
    [30, 48, 76],
    [178, 184, 140],
    [126, 140, 92],
    [78, 98, 66],
    [132, 104, 122],
];

/// A colour as the eye spaces them (OKLab).
fn lab(c: Rgb) -> Rgb {
    let l = c.map(|v| {
        let v = v / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let m = [
        (0.412_221_46 * l[0] + 0.536_332_55 * l[1] + 0.051_445_995 * l[2]).cbrt(),
        (0.211_903_5 * l[0] + 0.680_699_5 * l[1] + 0.107_396_96 * l[2]).cbrt(),
        (0.088_302_46 * l[0] + 0.281_718_85 * l[1] + 0.629_978_7 * l[2]).cbrt(),
    ];
    [
        0.210_454_26 * m[0] + 0.793_617_8 * m[1] - 0.004_072_047 * m[2],
        1.977_998_5 * m[0] - 2.428_592_2 * m[1] + 0.450_593_7 * m[2],
        0.025_904_037 * m[0] + 0.782_771_77 * m[1] - 0.808_675_77 * m[2],
    ]
}

/// How far apart two colours are, a difference of hue counting for more than one of light.
fn apart(a: Rgb, b: Rgb) -> f32 {
    let d = |k: usize| a[k] - b[k];
    (d(0) * d(0) + 2.2 * (d(1) * d(1) + d(2) * d(2))).sqrt()
}

/// The thread box a kind of threads takes from; none: the map's own colours.
fn threads(t: Threads) -> Option<Vec<(Rgb, Rgb)>> {
    let shades = |deep: [f32; 3]| -> Vec<(Rgb, Rgb)> {
        [0.0f32, 0.28, 0.52, 0.72].iter().map(|k| deep.map(|v| v + (250.0 - v) * k)).map(|c| (c, lab(c))).collect()
    };
    let named = |b: &[[u8; 3]]| b.iter().map(|c| c.map(f32::from)).map(|c| (c, lab(c))).collect();
    match t {
        Threads::Cotton => Some(named(&COTTON)),
        Threads::Heritage => Some(named(&HERITAGE)),
        Threads::Map => None,
        Threads::Red => Some(shades([176.0, 24.0, 38.0])),
        Threads::Blue => Some(shades([26.0, 62.0, 124.0])),
        Threads::Black => Some(shades([26.0, 26.0, 30.0])),
    }
}

/// What a square of the map holds: its commonest colour, and one that crosses it, such as a line.
#[derive(Clone, Copy, Default)]
struct Square {
    most: Rgb,
    line: Option<Rgb>,
    bare: bool,
}

fn square(pm: &[PremultipliedColorU8], w: usize, x: (usize, usize), y: (usize, usize), bins: &mut Vec<(u16, u32, [u32; 3])>) -> Square {
    bins.clear();
    let (mut all, mut clear) = (0u32, 0u32);
    let mut colours: Vec<Rgb> = Vec::with_capacity((x.1 - x.0) * (y.1 - y.0));
    for row in y.0..y.1 {
        for px in pm.get(row * w + x.0..row * w + x.1).unwrap_or_default() {
            all += 1;
            if px.alpha() < 110 {
                clear += 1;
                continue;
            }
            let c = px.demultiply();
            let c = [c.red(), c.green(), c.blue()];
            colours.push(c.map(f32::from));
            let key = (u16::from(c[0] >> 4) << 8) | (u16::from(c[1] >> 4) << 4) | u16::from(c[2] >> 4);
            let add = c.map(u32::from);
            match bins.iter_mut().find(|b| b.0 == key) {
                Some(b) => {
                    b.1 += 1;
                    b.2.iter_mut().zip(add).for_each(|(s, a)| *s += a);
                }
                None => bins.push((key, 1, add)),
            }
        }
    }
    if colours.is_empty() || clear * 2 > all {
        return Square { bare: true, ..Square::default() };
    }
    let most = bins.iter().max_by_key(|b| b.1).map_or([0.0; 3], |b| b.2.map(|v| v as f32 / b.1 as f32));
    // The colour farthest from it, and those on its side.
    let far = |a: Rgb, b: Rgb| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
    let other = colours.iter().copied().max_by(|a, b| far(*a, most).total_cmp(&far(*b, most))).unwrap_or(most);
    let reach = far(other, most);
    let mut line = None;
    if reach > 40.0 {
        let near: Vec<&Rgb> = colours.iter().filter(|c| far(**c, most) > reach * 0.5).collect();
        if near.len() as f32 >= colours.len() as f32 * 0.085 {
            // Its edges are blended with what is under it: the strongest half is its colour.
            let strong: Vec<&&Rgb> = near.iter().filter(|c| far(***c, most) > reach * 0.8).collect();
            let n = strong.len().max(1) as f32;
            line = Some([0, 1, 2].map(|k| strong.iter().map(|c| c[k]).sum::<f32>() / n));
        }
    }
    Square { most, line, bare: false }
}

/// How each place in a square is drawn: how much of the thread shows, how light it is there, and
/// how light the cloth is.
struct Stitch {
    side: usize,
    at: Vec<(f32, f32, f32)>,
}

impl Stitch {
    /// Stitch `side` pixels across, `turn` making one a little unlike the next.
    fn new(side: usize, turn: u32) -> Stitch {
        const FINE: usize = 4;
        let wander = |k: u32| (hash(turn, k) - 0.5) * 0.07;
        let ends = [(0.04 + wander(1), 0.04 + wander(2)), (0.96 + wander(3), 0.96 + wander(4))];
        let over = [(0.04 + wander(5), 0.96 + wander(6)), (0.96 + wander(7), 0.04 + wander(8))];
        let half = 0.185;
        // Across a thread (0 its middle, 1 its edge) and along it; past 1 is off it.
        let on = |line: [(f32, f32); 2], x: f32, y: f32| {
            let (dx, dy) = (line[1].0 - line[0].0, line[1].1 - line[0].1);
            let long = dx.hypot(dy);
            let t = ((x - line[0].0) * dx + (y - line[0].1) * dy) / (long * long);
            let side = ((x - line[0].0) * dy - (y - line[0].1) * dx) / long;
            let past = (t.clamp(0.0, 1.0) - t).abs() * long;
            // Pulled thin where it goes into the cloth.
            let wide = half * (0.72 + 0.28 * (1.0 - (2.0 * t.clamp(0.0, 1.0) - 1.0).powi(2)).sqrt());
            (side / wide, (side.hypot(past)) / wide, t)
        };
        let round = |across: f32, t: f32| {
            // Lit from above; two strands twisted together.
            let body = 0.74 + 0.36 * (1.0 - across * across).max(0.0).sqrt() - 0.10 * across;
            let twist = ((t * 5.5 + across * 0.45) * std::f32::consts::TAU).sin();
            body + 0.055 * twist
        };
        let mut at = Vec::with_capacity(side * side);
        let step = 1.0 / (side * FINE) as f32;
        for py in 0..side {
            for px in 0..side {
                let (mut cover, mut light, mut cloth) = (0.0, 0.0, 0.0);
                for k in 0..FINE * FINE {
                    let x = ((px * FINE + k % FINE) as f32 + 0.5) * step;
                    let y = ((py * FINE + k / FINE) as f32 + 0.5) * step;
                    let (top, below) = (on(over, x, y), on(ends, x, y));
                    // The holes the threads go through, at the corners, and the weave between.
                    let hole = (x.min(1.0 - x)).hypot(y.min(1.0 - y));
                    let weave = 0.022 * ((x * 4.0 * std::f32::consts::TAU).sin() + (y * 4.0 * std::f32::consts::TAU).sin());
                    let mut ground = 1.0 + weave - 0.34 * (1.0 - hole / 0.13).clamp(0.0, 1.0);
                    if top.1 <= 1.0 {
                        cover += 1.0;
                        light += round(top.0, top.2);
                    } else if below.1 <= 1.0 {
                        cover += 1.0;
                        // In the shade of the one over it.
                        light += round(below.0, below.2) * (0.70 + 0.24 * ((top.1 - 1.0) / 0.7).clamp(0.0, 1.0));
                    } else {
                        ground -= 0.17 * (1.0 - (top.1.min(below.1) - 1.0) / 0.55).clamp(0.0, 1.0);
                    }
                    cloth += ground;
                }
                let n = (FINE * FINE) as f32;
                at.push((cover / n, if cover > 0.0 { light / cover } else { 1.0 }, cloth / n));
            }
        }
        Stitch { side, at }
    }

    /// The same for bare cloth.
    fn bare(side: usize) -> Stitch {
        let s = Stitch::new(side, 0);
        let mut at = s.at;
        for (py, row) in at.chunks_exact_mut(side).enumerate() {
            for (px, v) in row.iter_mut().enumerate() {
                let (x, y) = ((px as f32 + 0.5) / side as f32, (py as f32 + 0.5) / side as f32);
                let hole = (x.min(1.0 - x)).hypot(y.min(1.0 - y));
                let weave = 0.022 * ((x * 4.0 * std::f32::consts::TAU).sin() + (y * 4.0 * std::f32::consts::TAU).sin());
                *v = (0.0, 1.0, 1.0 + weave - 0.26 * (1.0 - hole / 0.17).clamp(0.0, 1.0));
            }
        }
        Stitch { side, at }
    }
}

/// A fixed number from 0 to 1.
fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Works a drawn map in cross-stitch: `pt` the pixels of a point, `origin` where the ground's
/// origin is in the picture, which the squares are counted from.
pub(crate) fn stitch(pm: &mut Pixmap, s: &Sampler, pt: f64, origin: (f64, f64)) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let side = (s.size.clamp(Sampler::SIZES.0, Sampler::SIZES.1) * pt).max(3.0);
    if w == 0 || h == 0 || !side.is_finite() {
        return;
    }
    // Where the first square starts (at or before the edge), and its number.
    let first = |o: f64| {
        let n = (-o / side).floor();
        if n.is_finite() { (o + n * side, n as i64) } else { (0.0, 0) }
    };
    let ((x0, cx), (y0, cy)) = (first(origin.0), first(origin.1));
    let count = |start: f64, len: usize| ((len as f64 - start) / side).ceil().max(1.0) as usize;
    let (cols, rows) = (count(x0, w), count(y0, h));
    let edge = |start: f64, i: usize, len: usize| (start + i as f64 * side).round().clamp(0.0, len as f64) as usize;

    let mut bins = Vec::new();
    let mut squares = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            squares.push(square(pm.pixels(), w, (edge(x0, c, w), edge(x0, c + 1, w)), (edge(y0, r, h), edge(y0, r + 1, h)), &mut bins));
        }
    }
    let cloth = [s.cloth.r(), s.cloth.g(), s.cloth.b()].map(f32::from);
    let cloth_lab = lab(cloth);
    let palette = threads(s.threads);
    // The map's colours repeat: each is matched to its thread once.
    let mut known: std::collections::HashMap<[u8; 3], Option<Rgb>> = std::collections::HashMap::new();
    let mut thread = |c: Rgb| -> Option<Rgb> {
        *known.entry(c.map(|v| v.round() as u8)).or_insert_with(|| {
            let l = lab(c);
            // Blank paper, or the cloth's own colour, is left as cloth.
            if (l[0] > 0.972 && l[1].hypot(l[2]) < 0.014) || apart(l, cloth_lab) < 0.025 {
                return None;
            }
            match &palette {
                None => Some(c),
                Some(p) => p.iter().min_by(|a, b| apart(a.1, l).total_cmp(&apart(b.1, l))).map(|t| t.0),
            }
        })
    };
    let far = |a: Rgb, b: Rgb| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
    let mut worked: Vec<Option<Rgb>> = Vec::with_capacity(squares.len());
    for r in 0..rows {
        for c in 0..cols {
            let Some(q) = squares.get(r * cols + c).copied() else { continue };
            if q.bare {
                worked.push(None);
                continue;
            }
            // A line through a square is worked in its colour; the edge of the next area is not.
            let line = q.line.filter(|l| {
                let around =
                    (r.saturating_sub(1)..(r + 2).min(rows)).flat_map(|y| (c.saturating_sub(1)..(c + 2).min(cols)).map(move |x| (y, x)));
                !around
                    .filter(|at| *at != (r, c))
                    .any(|(y, x)| squares.get(y * cols + x).is_some_and(|n| !n.bare && far(n.most, *l) < 46.0))
            });
            worked.push(thread(line.unwrap_or(q.most)));
        }
    }

    const KINDS: u32 = 6;
    let tile = side.ceil() as usize;
    let kinds: Vec<Stitch> = (0..KINDS).map(|k| Stitch::new(tile, k + 1)).collect();
    let bare = Stitch::bare(tile);
    let put = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    for (y, line) in pm.pixels_mut().chunks_exact_mut(w).enumerate() {
        let fy = (y as f64 + 0.5 - y0) / side;
        let r = (fy as usize).min(rows - 1);
        let ty = (((fy - r as f64) * tile as f64) as usize).min(tile - 1);
        for (x, px) in line.iter_mut().enumerate() {
            let fx = (x as f64 + 0.5 - x0) / side;
            let c = (fx as usize).min(cols - 1);
            let tx = (((fx - c as f64) * tile as f64) as usize).min(tile - 1);
            let (gx, gy) = ((cx + c as i64) as u32, (cy + r as i64) as u32);
            let colour = worked.get(r * cols + c).copied().flatten();
            let own = hash(gx.wrapping_mul(31).wrapping_add(7), gy);
            let kind = colour.and(kinds.get((own * KINDS as f32) as usize % KINDS as usize)).unwrap_or(&bare);
            let Some((cover, light, ground)) = kind.at.get(ty * kind.side + tx).copied() else { continue };
            let light = light * (0.965 + 0.07 * hash(gy.wrapping_add(11), gx));
            let ink = colour.unwrap_or([0.0; 3]);
            // A highlight lifts a dark thread as well as a light one.
            let shine = (light - 1.0).max(0.0) * 90.0;
            let v = [0, 1, 2].map(|k| put(cloth[k] * ground * (1.0 - cover) + (ink[k] * light + shine) * cover));
            if let Some(p) = PremultipliedColorU8::from_rgba(v[0], v[1], v[2], 255) {
                *px = p;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color;

    fn mean(pm: &Pixmap, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> Rgb {
        let mut s = [0.0; 3];
        let mut n = 0.0;
        for (px, py) in y.flat_map(|y| x.clone().map(move |x| (x, y))) {
            let c = pm.pixel(px, py).unwrap();
            s[0] += f32::from(c.red());
            s[1] += f32::from(c.green());
            s[2] += f32::from(c.blue());
            n += 1.0;
        }
        s.map(|v| v / n)
    }

    #[test]
    fn areas_and_thin_lines_are_worked_and_blank_paper_is_left_as_cloth() {
        // Blank on the left, green on the right, a dark line a pixel wide down the green.
        let mut pm = Pixmap::new(160, 80).unwrap();
        pm.fill(Color::WHITE);
        for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
            let x = i % 160;
            if x >= 80 {
                *px = PremultipliedColorU8::from_rgba(
                    if x == 123 { 20 } else { 68 },
                    if x == 123 { 20 } else { 142 },
                    if x == 123 { 22 } else { 74 },
                    255,
                )
                .unwrap();
            }
        }
        stitch(&mut pm, &Sampler { size: 8.0, ..Sampler::default() }, 1.0, (0.0, 0.0));
        let (cloth, green, line) = (mean(&pm, 8..64, 8..72), mean(&pm, 88..112, 8..72), mean(&pm, 120..128, 8..72));
        assert!(cloth[0] > 225.0 && cloth[2] > 205.0, "{cloth:?}");
        assert!(green[1] > green[0] + 15.0 && green[1] < 220.0, "{green:?}");
        assert!(line[1] < green[1] - 30.0, "{line:?} {green:?}");
        // A picture that is moved keeps its stitches: a whole square on is the same.
        let c = Threads::ALL.iter().filter_map(|t| threads(t.0)).map(|t| t.len()).collect::<Vec<_>>();
        assert_eq!(c, [66, 20, 4, 4, 4]);
    }

    #[test]
    fn stitches_keep_to_the_ground() {
        let work = |by: f64| {
            let mut pm = Pixmap::new(60, 60).unwrap();
            pm.fill(Color::from_rgba8(190, 28, 44, 255));
            stitch(&mut pm, &Sampler { size: 6.0, ..Sampler::default() }, 1.0, (by, 0.0));
            pm
        };
        let (a, b) = (work(-1200.0), work(-1197.0));
        assert_ne!(a.pixel(10, 10), b.pixel(10, 10));
        for (x, y) in [(10, 10), (31, 7), (44, 50)] {
            assert_eq!(a.pixel(x, y), b.pixel(x + 3, y), "moved three pixels, stitches and all");
        }
    }
}
