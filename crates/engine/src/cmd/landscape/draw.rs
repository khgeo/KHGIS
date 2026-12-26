//! The pen: a ground of heights drawn as a landscape in ink, seen from the south and from above at
//! once, as Erwin Raisz drew his landform maps. Each place is moved up the page by its height, so
//! mountains stand up and hide what is behind them; strokes run down the slopes, thick and close
//! on the side away from the light and few on the lit side; low hills are dotted, and the sea is
//! ruled along its shores. Flat land is left as paper.

/// What a stroke draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The edge of a mountain against what is behind it.
    Outline,
    /// A stroke down a slope.
    Slope,
    /// A dot on low, rolling ground.
    Dot,
    /// Where land meets water.
    Shore,
    /// A line ruled on water.
    Water,
    /// A mountain or hill of a storybook map.
    Mountain,
    /// A tree of one.
    Tree,
    /// A river of one.
    River,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Outline, Kind::Slope, Kind::Dot, Kind::Shore, Kind::Water, Kind::Mountain, Kind::Tree, Kind::River];

    pub fn code(self) -> &'static str {
        match self {
            Kind::Outline => "outline",
            Kind::Slope => "slope",
            Kind::Dot => "dot",
            Kind::Shore => "shore",
            Kind::Water => "water",
            Kind::Mountain => "mountain",
            Kind::Tree => "tree",
            Kind::River => "river",
        }
    }
}

/// One stroke: its places on the page in grid cells, and how heavy the pen is (1 to 4).
#[derive(Clone, Debug)]
pub struct Stroke {
    pub kind: Kind,
    pub weight: u8,
    pub line: Vec<(f32, f32)>,
}

/// The ground to draw: `w` × `h` cells, the first row in the north.
pub struct Ground<'a> {
    pub w: usize,
    pub h: usize,
    /// Metres; not a number where there is no ground.
    pub z: &'a [f32],
    /// Where there is water, sea or lake; a lake keeps its height.
    pub water: &'a [bool],
    /// Cells between strokes.
    pub gap: f32,
    /// How tall mountains stand, 1 the usual.
    pub height: f32,
    /// Where the light comes from: degrees clockwise from the north.
    pub light: f32,
}

/// A fixed number from 0 to 1 for a place: the same map draws the same each time.
pub(super) fn chance(x: usize, y: usize, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

/// `v` averaged over a square `r` cells either way, by running sums.
fn smooth(v: &mut Vec<f32>, w: usize, h: usize, r: usize) {
    if r == 0 {
        return;
    }
    let mut out = vec![0f32; v.len()];
    for (n, m, step, line) in [(h, w, 1usize, w), (w, h, w, 1usize)] {
        for i in 0..n {
            let at = |j: usize| i * line + j * step;
            let mut sum = 0f64;
            let mut count = 0usize;
            for j in 0..r.min(m) {
                sum += f64::from(v[at(j)]);
                count += 1;
            }
            for j in 0..m {
                if j + r < m {
                    sum += f64::from(v[at(j + r)]);
                    count += 1;
                }
                if j > r {
                    sum -= f64::from(v[at(j - r - 1)]);
                    count -= 1;
                }
                out[at(j)] = (sum / count.max(1) as f64) as f32;
            }
        }
        std::mem::swap(v, &mut out);
    }
}

/// How far each cell is from the nearest one `from` holds, in cells (about), up to `most`.
fn distance(from: &[bool], w: usize, h: usize, most: f32) -> Vec<f32> {
    let mut d: Vec<f32> = from.iter().map(|b| if *b { 0.0 } else { most }).collect();
    let near = |d: &mut [f32], i: usize, j: usize, by: f32| {
        if d[j] + by < d[i] {
            d[i] = d[j] + by;
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                near(&mut d, i, i - 1, 1.0);
            }
            if y > 0 {
                near(&mut d, i, i - w, 1.0);
                if x > 0 {
                    near(&mut d, i, i - w - 1, 1.41);
                }
                if x + 1 < w {
                    near(&mut d, i, i - w + 1, 1.41);
                }
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                near(&mut d, i, i + 1, 1.0);
            }
            if y + 1 < h {
                near(&mut d, i, i + w, 1.0);
                if x > 0 {
                    near(&mut d, i, i + w - 1, 1.41);
                }
                if x + 1 < w {
                    near(&mut d, i, i + w + 1, 1.41);
                }
            }
        }
    }
    d
}

/// The ground stood up: how far each cell is moved up the page, and the highest place on the page
/// anything south of it (itself too) reaches, which hides what is lower.
struct Page {
    w: usize,
    h: usize,
    up: Vec<f32>,
    edge: Vec<f32>,
}

impl Page {
    /// `v` at a place between cells.
    fn at(&self, v: &[f32], x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0.0, (self.w - 1) as f32), y.clamp(0.0, (self.h - 1) as f32));
        let (i, j) = ((x as usize).min(self.w - 2), (y as usize).min(self.h - 2));
        let (tx, ty) = (x - i as f32, y - j as f32);
        let k = j * self.w + i;
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        mix(mix(v[k], v[k + 1], tx), mix(v[k + self.w], v[k + self.w + 1], tx), ty)
    }

    /// Where a place on the ground is on the page, and whether it is seen there.
    fn seen(&self, x: f32, y: f32) -> ((f32, f32), bool) {
        let on = y - self.at(&self.up, x, y);
        ((x, on), on <= self.at(&self.edge, x, y) + 0.75)
    }
}

/// Draws the ground.
pub fn draw(g: &Ground) -> Vec<Stroke> {
    let (w, h) = (g.w, g.h);
    let mut out = Vec::new();
    if w < 8 || h < 8 || g.z.len() != w * h || g.water.len() != w * h {
        return out;
    }
    let land = |i: usize| g.z[i].is_finite() && !g.water[i];
    // Heights over the lowest land, but over the sea where there is one.
    let mut all: Vec<f32> = (0..w * h).filter(|i| land(*i)).map(|i| g.z[i]).collect();
    if all.is_empty() {
        return out;
    }
    all.sort_by(f32::total_cmp);
    let share = |p: f32| all[((all.len() - 1) as f32 * p) as usize];
    let (low, high) = (share(0.02), share(0.995));
    let relief = (high - low).max(60.0);
    let tall = 0.062 * w.max(h) as f32 * g.height.clamp(0.0, 4.0);
    let mut up: Vec<f32> = (0..w * h).map(|i| if g.z[i].is_finite() { (g.z[i] - low).max(0.0) / relief * tall } else { 0.0 }).collect();
    // Forms, not every gully: no finer than the pen.
    let fine = ((g.gap * 0.32).round() as usize).max(1);
    smooth(&mut up, w, h, fine);
    smooth(&mut up, w, h, fine);
    let mut edge = vec![0f32; w * h];
    for x in 0..w {
        let mut top = f32::MAX;
        for y in (0..h).rev() {
            let i = y * w + x;
            top = top.min(y as f32 - up[i]);
            edge[i] = top;
        }
    }
    let page = Page { w, h, up, edge };
    outlines(&page, g.gap, &mut out);
    slopes(g, &page, &mut out);
    shores(g, &page, &mut out);
    waters(g, &page, &mut out);
    out
}

/// The edges of mountains against what is behind them: in each column, where the ground seen
/// drops away behind; joined from column to column.
fn outlines(p: &Page, gap: f32, out: &mut Vec<Stroke>) {
    struct Chain {
        line: Vec<(f32, f32)>,
        row: f32,
        drop: f32,
        done: bool,
    }
    let mut chains: Vec<Chain> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for x in 0..p.w {
        // This column's edges: where on the page, the row on the ground, and how much is hidden.
        let mut here: Vec<(f32, f32, f32)> = Vec::new();
        let mut y = p.h - 1;
        while y > 0 {
            let i = y * p.w + x;
            let on = y as f32 - p.up[i];
            if on > p.edge[i] + 1e-3 {
                y -= 1;
                continue;
            }
            // Behind it, how far down the page the ground goes before it is seen again.
            let mut k = y - 1;
            let mut deep = 0f32;
            while k > 0 {
                let there = k as f32 - p.up[k * p.w + x];
                if there <= on {
                    break;
                }
                deep = deep.max(there - on);
                k -= 1;
            }
            if deep > 0.35 {
                here.push((on, y as f32, deep));
            }
            y = if deep > 0.0 { k } else { y - 1 };
        }
        let mut used = vec![false; here.len()];
        open.retain(|c| {
            let ch = &mut chains[*c];
            let last = ch.line.last().map_or(0.0, |l| l.1);
            let next = here
                .iter()
                .enumerate()
                .filter(|(k, e)| !used[*k] && (e.0 - last).abs() < 2.4 && (e.1 - ch.row).abs() < gap * 3.0)
                .min_by(|a, b| (a.1.0 - last).abs().total_cmp(&(b.1.0 - last).abs()));
            match next {
                Some((k, e)) => {
                    used[k] = true;
                    ch.line.push((x as f32, e.0));
                    ch.row = e.1;
                    ch.drop = ch.drop.max(e.2);
                }
                None => ch.done = true,
            }
            !ch.done
        });
        for (k, e) in here.iter().enumerate() {
            if !used[k] {
                chains.push(Chain { line: vec![(x as f32, e.0)], row: e.1, drop: e.2, done: false });
                open.push(chains.len() - 1);
            }
        }
    }
    for c in chains {
        if c.line.len() as f32 >= gap * 0.8 {
            let weight = if c.drop > gap * 1.6 { 3 } else { 2 };
            out.push(Stroke { kind: Kind::Outline, weight, line: thin(&c.line) });
        }
    }
}

/// A line without the places that hardly bend it.
fn thin(line: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (i, p) in line.iter().enumerate() {
        if i == 0 || i + 1 == line.len() || i % 2 == 0 {
            out.push(*p);
        }
    }
    out
}

/// The strokes down the slopes, and the dots of low ground.
fn slopes(g: &Ground, p: &Page, out: &mut Vec<Stroke>) {
    let (w, h) = (g.w, g.h);
    let gap = g.gap.max(1.5);
    let (ls, lc) = g.light.to_radians().sin_cos();
    // Toward the light: east is x, south is y.
    let (alt_s, alt_c) = 40f32.to_radians().sin_cos();
    let sun = (ls * alt_c, -lc * alt_c, alt_s);
    let grade = |x: f32, y: f32| {
        let d = 1.0;
        let dx = (p.at(&p.up, x + d, y) - p.at(&p.up, x - d, y)) / (2.0 * d);
        let dy = (p.at(&p.up, x, y + d) - p.at(&p.up, x, y - d)) / (2.0 * d);
        (dx, dy)
    };
    // How dark a slope is: 0 flat or lit, 1 turned from the light.
    let dark = |(dx, dy): (f32, f32)| {
        let k = 2.6;
        let n = (-dx * k, -dy * k, 1.0);
        let long = (n.0 * n.0 + n.1 * n.1 + 1.0).sqrt();
        let lit = (n.0 * sun.0 + n.1 * sun.1 + n.2 * sun.2) / long;
        ((sun.2 - lit) / sun.2).clamp(-1.0, 1.0)
    };
    let (cols, rows) = ((w as f32 / gap) as usize, (h as f32 / gap) as usize);
    for pass in 0..2u32 {
        for r in 0..rows {
            for c in 0..cols {
                let x = (c as f32 + chance(c, r, 1 + pass * 10)) * gap;
                let y = (r as f32 + chance(c, r, 2 + pass * 10)) * gap;
                let i = (y as usize).min(h - 1) * w + (x as usize).min(w - 1);
                if g.water[i] || !g.z[i].is_finite() {
                    continue;
                }
                let slope = grade(x, y);
                let steep = slope.0.hypot(slope.1);
                let shade = dark(slope);
                if steep < 0.10 {
                    // Rolling ground: a dot here and there on its shaded side.
                    if pass == 0 && steep > 0.022 && shade > 0.0 && chance(c, r, 3) < steep * 7.0 {
                        let (at, seen) = p.seen(x, y);
                        if seen {
                            out.push(Stroke {
                                kind: Kind::Dot,
                                weight: 1 + u8::from(chance(c, r, 4) > 0.6),
                                line: vec![at, (at.0 + 0.3, at.1)],
                            });
                        }
                    }
                    continue;
                }
                let odds = if shade > 0.0 { 0.12 + shade * 1.35 } else { 0.13 * (1.0 + shade).max(0.25) } * (steep * 3.0).min(1.0);
                // A second round darkens the shaded sides alone.
                let odds = if pass == 1 { (shade - 0.35) * 1.3 } else { odds };
                if chance(c, r, 5 + pass * 10) > odds {
                    continue;
                }
                // Down the slope, as water runs.
                let long = gap * (1.1 + 2.6 * steep.min(1.0)) * (0.7 + 0.6 * chance(c, r, 6)) * if shade > 0.0 { 1.15 } else { 0.8 };
                let (mut x, mut y) = (x, y);
                let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
                let mut gone = 0.0;
                while gone < long {
                    let (at, seen) = p.seen(x, y);
                    if seen {
                        if let Some(l) = runs.last_mut() {
                            l.push(at);
                        }
                    } else if runs.last().is_some_and(|l| !l.is_empty()) {
                        runs.push(Vec::new());
                    }
                    let (dx, dy) = grade(x, y);
                    let s = dx.hypot(dy);
                    if s < 0.05 {
                        break;
                    }
                    x -= dx / s;
                    y -= dy / s;
                    gone += 1.0;
                    if x < 0.0 || y < 0.0 || x > (w - 1) as f32 || y > (h - 1) as f32 {
                        break;
                    }
                }
                let heavy = if shade > 0.75 {
                    3
                } else if shade > 0.3 {
                    2
                } else {
                    1
                };
                for l in runs.into_iter().filter(|l| l.len() >= 2) {
                    // The pen lifts: its end finer than its start.
                    let cut = (l.len() * 3 / 5).max(1);
                    if heavy > 1 && l.len() > 3 {
                        out.push(Stroke { kind: Kind::Slope, weight: heavy, line: l[..=cut].to_vec() });
                        out.push(Stroke { kind: Kind::Slope, weight: heavy - 1, line: l[cut..].to_vec() });
                    } else {
                        out.push(Stroke { kind: Kind::Slope, weight: heavy, line: l });
                    }
                }
            }
        }
    }
}

/// The water of a level ground alone: its shores and the lines ruled on it.
pub fn water(g: &Ground) -> Vec<Stroke> {
    let mut out = Vec::new();
    if g.w >= 8 && g.h >= 8 && g.water.len() == g.w * g.h {
        let edge = (0..g.w * g.h).map(|i| (i / g.w) as f32).collect();
        let page = Page { w: g.w, h: g.h, up: vec![0.0; g.w * g.h], edge };
        shores(g, &page, &mut out);
        waters(g, &page, &mut out);
    }
    out
}

/// Where land meets water, drawn along.
fn shores(g: &Ground, p: &Page, out: &mut Vec<Stroke>) {
    if !g.water.iter().any(|b| *b) {
        return;
    }
    let mut wet: Vec<f32> = g.water.iter().map(|b| f32::from(u8::from(*b))).collect();
    smooth(&mut wet, g.w, g.h, 1);
    for line in super::super::topo::contour_lines(&wet, g.w, g.h, &|v| v.is_finite(), 0.5) {
        if (line.len() as f32) < g.gap * 2.0 {
            continue;
        }
        let mut run = Vec::new();
        for (x, y) in line {
            // Cell centres are half a cell in.
            let (x, y) = (x as f32 - 0.5, y as f32 - 0.5);
            let (at, seen) = p.seen(x, y);
            // (The edge of what is known is no shore.)
            let near = |x: f32, y: f32| g.z[(y.max(0.0) as usize).min(g.h - 1) * g.w + (x.max(0.0) as usize).min(g.w - 1)].is_finite();
            if seen && near(x - 1.5, y) && near(x + 2.5, y) && near(x, y - 1.5) && near(x, y + 2.5) {
                run.push(at);
            } else if run.len() > 1 {
                out.push(Stroke { kind: Kind::Shore, weight: 2, line: std::mem::take(&mut run) });
            } else {
                run.clear();
            }
        }
        if run.len() > 1 {
            out.push(Stroke { kind: Kind::Shore, weight: 2, line: run });
        }
    }
}

/// Lines ruled across the water, many by the shore and none far out.
fn waters(g: &Ground, p: &Page, out: &mut Vec<Stroke>) {
    if !g.water.iter().any(|b| *b) {
        return;
    }
    let (w, h) = (g.w, g.h);
    let ground: Vec<bool> = (0..w * h).map(|i| !g.water[i] && g.z[i].is_finite()).collect();
    let far = (w.max(h) as f32 * 0.035).max(g.gap * 5.0);
    let d = distance(&ground, w, h, far * 2.0);
    let step = (g.gap * 0.72).max(1.6);
    for r in 0..(h as f32 / step) as usize {
        let base = r as f32 * step;
        let mut x = chance(r, 7, 21) * g.gap * 2.0;
        let mut k = 0;
        while x < w as f32 {
            k += 1;
            let i = (base as usize).min(h - 1) * w + (x as usize).min(w - 1);
            let near = 1.0 - d[i] / far;
            let long = g.gap * (0.8 + 4.5 * near.max(0.0)) * (0.6 + 0.9 * chance(r, k, 22));
            if !g.water[i] || near <= 0.0 || chance(r, k, 23) > near * near * 1.5 {
                x += g.gap * 0.7;
                continue;
            }
            // Gently waved, and only as far as there is water.
            let mut line = Vec::new();
            let mut a = 0.0;
            while a <= long {
                let (px, py) = (x + a, base + 0.28 * g.gap * ((x + a) / (g.gap * 2.4) + r as f32 * 1.7).sin() * 0.5);
                let j = (py.max(0.0) as usize).min(h - 1) * w + (px as usize).min(w - 1);
                if px >= w as f32 || !g.water[j] || d[j] < 1.0 {
                    break;
                }
                let (at, seen) = p.seen(px, py);
                if !seen {
                    break;
                }
                line.push(at);
                a += (g.gap * 0.6).max(1.0);
            }
            if line.len() >= 2 {
                out.push(Stroke { kind: Kind::Water, weight: 1, line });
            }
            x += long + g.gap * (0.4 + 1.2 * chance(r, k, 24));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A round mountain on a plain with a sea to the south.
    fn ground() -> (Vec<f32>, Vec<bool>) {
        let (w, h) = (200, 160);
        let mut z = vec![0f32; w * h];
        let mut water = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let r = ((x as f32 - 100.0).powi(2) + (y as f32 - 70.0).powi(2)).sqrt();
                z[y * w + x] = 10.0 + (1.0 - r / 40.0).max(0.0) * 2000.0;
                water[y * w + x] = y > 135;
            }
        }
        (z, water)
    }

    #[test]
    fn a_mountain_stands_up_shaded_away_from_the_light_and_plains_stay_paper() {
        let (z, water) = ground();
        let g = Ground { w: 200, h: 160, z: &z, water: &water, gap: 4.0, height: 3.0, light: 300.0 };
        let all = draw(&g);
        let of = |k: Kind| all.iter().filter(move |s| s.kind == k);
        assert!(
            of(Kind::Outline).count() > 0 && of(Kind::Slope).count() > 60 && of(Kind::Water).count() > 10 && of(Kind::Shore).count() == 1
        );
        // Its top is moved up the page: above where it stands on the ground.
        let top = of(Kind::Outline).flat_map(|s| &s.line).map(|p| p.1).fold(f32::MAX, f32::min);
        assert!(top < 70.0 - 20.0, "{top}");
        // Darker to the south-east than the north-west.
        let ink = |east: bool| -> f32 {
            of(Kind::Slope).filter(|s| (s.line[0].0 > 100.0) == east).map(|s| f32::from(s.weight) * s.line.len() as f32).sum()
        };
        assert!(ink(true) > ink(false) * 2.0, "{} {}", ink(true), ink(false));
        // The plain is bare; the water's lines stay on the water.
        assert!(of(Kind::Slope).all(|s| s.line.iter().all(|p| (p.0 - 100.0).abs() < 50.0)));
        assert!(of(Kind::Water).all(|s| s.line.iter().all(|p| p.1 > 134.0)));
        // The same each time.
        assert_eq!(all.len(), draw(&g).len());
        // Nothing to draw, and grids that don't fit, draw nothing.
        assert!(draw(&Ground { z: &[f32::NAN; 64], water: &[false; 64], w: 8, h: 8, ..g }).is_empty());
    }
}
