//! Plants grown as 3D models, after Rupa 3D Studio's generators (github.com/khgeo/rupa-3d, by the
//! same author): rice hills at every growth stage, cashew trees by age, mango, tamarind, pine,
//! sugar palm and coconut palms, cassava and bok choy. Trees grow EZ-Tree's way (sections bent by
//! gnarliness and a growth force, child branches around each, leaves on the last ones), each part
//! in its own colour rather than a photo texture, so a map draws them without textures.
//!
//! Every model is built y up in metres as Rupa builds it, then turned to the map's axes (x east,
//! y north, z up), standing on the ground at its point.

use rustgis_data::mesh3d::Mesh3d;

/// A plant to grow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Plant {
    Rice,
    Cashew,
    Mango,
    Tamarind,
    Pine,
    SugarPalm,
    Coconut,
    Cassava,
    BokChoy,
}

/// Rice's growth stages, as Rupa 3D Studio and cambodia-3d name them.
pub const RICE_STAGES: [&str; 9] = ["germ", "leaf", "tiller", "elong", "boot", "flower", "milk", "mature", "stubble"];

/// The rice stage `s` names: its own name, a number (0 to 8), or English and Khmer words.
pub fn rice_stage(s: &str) -> Option<usize> {
    let t = s.trim().to_ascii_lowercase();
    if let Ok(n) = t.parse::<f64>() {
        return (n.is_finite() && n >= 0.0).then(|| (n.round() as usize).min(8));
    }
    let i = match t.as_str() {
        "germ" | "germination" | "seedling" | "ដុះពន្លក" | "សំណាប" => 0,
        "leaf" | "leaf development" | "បែកស្លឹក" => 1,
        "tiller" | "tillering" | "បែកគុម្ព" => 2,
        "elong" | "elongation" | "stem elongation" | "ដុះដើម" => 3,
        "boot" | "booting" | "ពពោះ" => 4,
        "flower" | "flowering" | "heading" | "ចេញផ្កា" | "ចេញកួរ" => 5,
        "milk" | "milky" | "ទឹកដោះ" => 6,
        "mature" | "maturity" | "ripe" | "harvest" | "ទុំ" => 7,
        "stubble" | "harvested" | "ជញ្ជ្រាំង" => 8,
        _ => return None,
    };
    Some(i)
}

type V = [f64; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}
fn lerp(a: V, b: V, t: f64) -> V {
    add(a, mul(sub(b, a), t))
}
/// `v` turned `angle` radians about the unit `axis` (Rodrigues).
fn rotate(v: V, axis: V, angle: f64) -> V {
    let (c, s) = (angle.cos(), angle.sin());
    add(add(mul(v, c), mul(cross(axis, v), s)), mul(axis, dot(axis, v) * (1.0 - c)))
}
/// A unit vector square to `d`.
fn perp(d: V) -> V {
    let a = if d[1].abs() < 0.95 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    unit(cross(d, a))
}

const UP: V = [0.0, 1.0, 0.0];

/// Rupa's random numbers (mulberry32), so a seed grows the same plant.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// Corners with their colours, and triangles.
#[derive(Default)]
struct Mb {
    p: Vec<V>,
    c: Vec<V>,
    t: Vec<[u32; 3]>,
}

impl Mb {
    fn n(&self) -> u32 {
        self.p.len() as u32
    }
    fn v(&mut self, p: V, c: V) -> u32 {
        self.p.push(p);
        self.c.push(c);
        self.p.len() as u32 - 1
    }
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.t.push([a, b, c]);
    }

    /// A tube from `a` to `b`, `r0` to `r1` round, `seg` sides.
    fn tube(&mut self, a: V, b: V, r0: f64, r1: f64, seg: usize, c0: V, c1: V) {
        let d = sub(b, a);
        if len(d) < 1e-9 {
            return;
        }
        let d = unit(d);
        let (u, w) = (perp(d), cross(d, perp(d)));
        let s0 = self.n();
        for k in 0..seg {
            let th = k as f64 / seg as f64 * std::f64::consts::TAU;
            let o = add(mul(u, th.cos()), mul(w, th.sin()));
            self.v(add(a, mul(o, r0)), c0);
            self.v(add(b, mul(o, r1)), c1);
        }
        for k in 0..seg as u32 {
            let k2 = (k + 1) % seg as u32;
            let (a0, a1, b0, b1) = (s0 + 2 * k, s0 + 2 * k + 1, s0 + 2 * k2, s0 + 2 * k2 + 1);
            self.tri(a0, b0, a1);
            self.tri(b0, b1, a1);
        }
    }

    /// A tube along `pts`, each `rad` round and coloured `cols`, `seg` sides.
    fn sweep(&mut self, pts: &[V], rad: &[f64], seg: usize, cols: &[V]) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        let base = self.n();
        let mut u0: Option<V> = None;
        for i in 0..n {
            let t = if i + 1 < n { unit(sub(pts[i + 1], pts[i])) } else { unit(sub(pts[i], pts[i - 1])) };
            let mut u = match u0 {
                Some(u) => sub(u, mul(t, dot(u, t))),
                None => perp(t),
            };
            if len(u) < 1e-6 {
                u = perp(t);
            }
            let u = unit(u);
            u0 = Some(u);
            let w = cross(t, u);
            let r = rad.get(i).copied().unwrap_or(0.01);
            let col = cols.get(i).copied().unwrap_or([0.5, 0.5, 0.5]);
            for j in 0..seg {
                let th = j as f64 / seg as f64 * std::f64::consts::TAU;
                self.v(add(pts[i], mul(add(mul(u, th.cos()), mul(w, th.sin())), r)), col);
            }
        }
        let seg32 = seg as u32;
        for i in 0..n as u32 - 1 {
            for j in 0..seg32 {
                let j2 = (j + 1) % seg32;
                let (a, b, c, d) = (base + i * seg32 + j, base + (i + 1) * seg32 + j, base + i * seg32 + j2, base + (i + 1) * seg32 + j2);
                self.tri(a, c, b);
                self.tri(c, d, b);
            }
        }
    }

    /// A flat strip along `pts`, `wf(s)` wide either side (s from 0 to 1 along it), coloured `cf(s)`,
    /// cupped `cup` of its width.
    fn sheet(&mut self, pts: &[V], wf: impl Fn(f64) -> f64, cf: impl Fn(f64) -> V, cup: f64) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        let mut prev: Option<[u32; 3]> = None;
        for k in 0..n {
            let s = k as f64 / (n - 1) as f64;
            let p = pts[k];
            let t = if k + 1 < n { unit(sub(pts[k + 1], p)) } else { unit(sub(p, pts[k - 1])) };
            let mut sd = cross(t, UP);
            if len(sd) < 1e-6 {
                sd = [1.0, 0.0, 0.0];
            }
            let sd = unit(sd);
            let mut nr = unit(cross(sd, t));
            if nr[1] < 0.0 {
                nr = mul(nr, -1.0);
            }
            let (w, c) = (wf(s), cf(s));
            let ids = [
                self.v(add(add(p, mul(sd, -w)), mul(nr, -w * cup)), c),
                self.v(p, c),
                self.v(add(add(p, mul(sd, w)), mul(nr, -w * cup)), c),
            ];
            if let Some(pr) = prev {
                for q in 0..2 {
                    self.tri(pr[q], ids[q], pr[q + 1]);
                    self.tri(pr[q + 1], ids[q], ids[q + 1]);
                }
            }
            prev = Some(ids);
        }
    }

    /// An ellipsoid at `c`, `rx`, `ry`, `rz` across.
    fn ell(&mut self, c: V, r: V, col: V, ws: usize, hs: usize) {
        let s0 = self.n();
        for j in 0..=hs {
            let th = j as f64 / hs as f64 * std::f64::consts::PI;
            let (sy, sr) = (th.cos(), th.sin());
            let sh = 0.72 + 0.28 * (sy + 1.0) / 2.0;
            for i in 0..=ws {
                let ph = i as f64 / ws as f64 * std::f64::consts::TAU;
                self.v([c[0] + r[0] * sr * ph.cos(), c[1] + r[1] * sy, c[2] + r[2] * sr * ph.sin()], mul(col, sh));
            }
        }
        let w1 = ws as u32 + 1;
        for j in 0..hs as u32 {
            for i in 0..ws as u32 {
                let a = s0 + j * w1 + i;
                let (cc, b) = (a + 1, a + w1);
                self.tri(a, cc, b);
                self.tri(cc, b + 1, b);
            }
        }
    }

    /// A leaf: a diamond from `p` out along `d`, `l` long and `w` wide across `side`.
    fn leaf(&mut self, p: V, d: V, side: V, l: f64, w: f64, col: V) {
        let tip = add(p, mul(d, l));
        let m = add(p, mul(d, l * 0.45));
        let dark = mul(col, 0.7);
        let (a, b) = (add(m, mul(side, w / 2.0)), add(m, mul(side, -w / 2.0)));
        let (i0, i1, i2, i3) = (self.v(p, dark), self.v(a, col), self.v(tip, col), self.v(b, col));
        self.tri(i0, i1, i2);
        self.tri(i0, i2, i3);
    }

    /// The model: turned to the map's axes, each triangle in its corners' mean colour.
    fn done(self) -> Mesh3d {
        let positions = self.p.iter().map(|p| [p[0] as f32, -p[2] as f32, p[1].max(0.0) as f32]).collect();
        let colors = self
            .t
            .iter()
            .map(|t| {
                let c = t.iter().filter_map(|&i| self.c.get(i as usize)).fold([0.0; 3], |a, c| add(a, *c));
                [
                    (c[0] / 3.0 * 255.0).clamp(0.0, 255.0) as u8,
                    (c[1] / 3.0 * 255.0).clamp(0.0, 255.0) as u8,
                    (c[2] / 3.0 * 255.0).clamp(0.0, 255.0) as u8,
                    255,
                ]
            })
            .collect();
        Mesh3d { positions, triangles: self.t, colors, skin: None }
    }
}

/// Points from `st` along a curve leaning out toward the level way `d`: starting `phi0` from
/// upright and bending `bend` more by its end (`pw` how late), `l` long in `n` steps.
fn bent(st: V, d: V, phi0: f64, bend: f64, l: f64, n: usize, pw: f64) -> Vec<V> {
    let mut pts = vec![st];
    let mut c = st;
    for k in 0..n {
        let s = (k as f64 + 0.5) / n as f64;
        let ph = phi0 + bend * s.powf(pw);
        c = add(c, mul(d, ph.sin() * l / n as f64));
        c[1] += ph.cos() * l / n as f64;
        pts.push(c);
    }
    pts
}

/// The point and way `s` of the way along `pts`.
fn along(pts: &[V], s: f64) -> (V, V) {
    let n = pts.len().saturating_sub(1).max(1);
    let f = (s * n as f64).clamp(0.0, n as f64 - 1e-6);
    let i = (f.floor() as usize).min(pts.len().saturating_sub(2));
    let (a, b) = (pts.get(i).copied().unwrap_or([0.0; 3]), pts.get(i + 1).copied().unwrap_or([0.0, 1.0, 0.0]));
    (lerp(a, b, f - i as f64), unit(sub(b, a)))
}

/// A tree species' growth: as Rupa's `TREES` table.
struct Species {
    l0: f64,
    r0: f64,
    levels: usize,
    sec: [usize; 4],
    seg: [usize; 4],
    kids: [usize; 3],
    start: [f64; 3],
    ang: [f64; 3],
    len_r: [f64; 3],
    rad_r: [f64; 3],
    cone: [f64; 3],
    gn: [f64; 4],
    force: [f64; 4],
    taper: [f64; 4],
    flare: f64,
    leaf_size: f64,
    leaf_n: usize,
    leaf_start: f64,
    leaf_ang: f64,
    leaf_also: bool,
    bark: V,
    leaf: V,
}

fn species(p: Plant) -> Species {
    match p {
        Plant::Mango => Species {
            l0: 2.0,
            r0: 0.26,
            levels: 3,
            sec: [8, 8, 6, 4],
            seg: [8, 6, 4, 3],
            kids: [6, 5, 4],
            start: [0.6, 0.25, 0.3],
            ang: [0.7, 0.8, 0.85],
            len_r: [2.1, 0.62, 0.55],
            rad_r: [0.6, 0.6, 0.6],
            cone: [0.0, 0.35, 0.4],
            gn: [0.04, 0.11, 0.16, 0.2],
            force: [0.01, 0.03, 0.02, 0.02],
            taper: [0.35, 0.55, 0.65, 0.8],
            flare: 0.3,
            leaf_size: 0.55,
            leaf_n: 9,
            leaf_start: 0.25,
            leaf_ang: 0.8,
            leaf_also: false,
            bark: [0.33, 0.27, 0.22],
            leaf: [0.16, 0.36, 0.13],
        },
        Plant::Tamarind => Species {
            l0: 2.4,
            r0: 0.34,
            levels: 3,
            sec: [9, 8, 6, 4],
            seg: [8, 6, 4, 3],
            kids: [6, 5, 5],
            start: [0.55, 0.25, 0.25],
            ang: [0.85, 0.9, 0.9],
            len_r: [2.3, 0.6, 0.55],
            rad_r: [0.58, 0.6, 0.6],
            cone: [0.0, 0.3, 0.35],
            gn: [0.06, 0.15, 0.22, 0.25],
            force: [0.008, 0.03, 0.02, 0.01],
            taper: [0.35, 0.55, 0.65, 0.8],
            flare: 0.5,
            leaf_size: 0.6,
            leaf_n: 9,
            leaf_start: 0.2,
            leaf_ang: 0.9,
            leaf_also: false,
            bark: [0.36, 0.3, 0.25],
            leaf: [0.3, 0.48, 0.18],
        },
        Plant::Pine => Species {
            l0: 13.0,
            r0: 0.3,
            levels: 2,
            sec: [16, 6, 4, 4],
            seg: [8, 4, 3, 3],
            kids: [30, 6, 0],
            start: [0.22, 0.15, 0.0],
            ang: [1.62, 0.75, 0.0],
            len_r: [0.3, 0.42, 0.0],
            rad_r: [0.35, 0.5, 0.0],
            cone: [0.92, 0.3, 0.0],
            gn: [0.015, 0.08, 0.12, 0.12],
            force: [0.004, -0.02, 0.01, 0.01],
            taper: [0.85, 0.75, 0.8, 0.8],
            flare: 0.25,
            leaf_size: 0.6,
            leaf_n: 7,
            leaf_start: 0.1,
            leaf_ang: 0.7,
            leaf_also: false,
            bark: [0.45, 0.3, 0.22],
            leaf: [0.13, 0.3, 0.15],
        },
        // Cashew, and any other tree.
        _ => Species {
            l0: 1.0,
            r0: 0.22,
            levels: 3,
            sec: [8, 9, 7, 5],
            seg: [8, 6, 4, 3],
            kids: [4, 5, 4],
            start: [0.75, 0.35, 0.4],
            ang: [0.9, 0.75, 0.7],
            len_r: [3.4, 0.58, 0.5],
            rad_r: [0.72, 0.55, 0.55],
            cone: [0.0, 0.25, 0.3],
            gn: [0.05, 0.12, 0.16, 0.18],
            force: [0.012, 0.012, -0.005, -0.004],
            taper: [0.3, 0.55, 0.65, 0.75],
            flare: 0.4,
            leaf_size: 0.42,
            leaf_n: 9,
            leaf_start: 0.35,
            leaf_ang: 1.0,
            leaf_also: true,
            bark: [0.47, 0.42, 0.36],
            leaf: [0.22, 0.42, 0.14],
        },
    }
}

/// The most branches a tree grows.
const MAX_BRANCHES: usize = 1200;

/// How a designed tree differs from its species' own, as Rupa 3D Studio's tree panel sets it:
/// multipliers of its branching, leaves, leaf size and gnarliness, how much fruit (0 to 1), and
/// its leaves' and bark's colours (red, green, blue from 0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tweak {
    pub branching: f64,
    pub leaves: f64,
    pub leaf_size: f64,
    pub gnarl: f64,
    pub fruit: Option<f64>,
    pub leaf: Option<[f64; 3]>,
    pub bark: Option<[f64; 3]>,
}

impl Default for Tweak {
    fn default() -> Self {
        Tweak { branching: 1.0, leaves: 1.0, leaf_size: 1.0, gnarl: 1.0, fruit: None, leaf: None, bark: None }
    }
}

impl Tweak {
    /// Its values held to what a tree can grow within its budget.
    pub fn held(self) -> Tweak {
        let k = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        let rgb = |c: Option<[f64; 3]>| c.map(|c| c.map(|v| k(v, 0.0, 1.0, 0.5)));
        Tweak {
            branching: k(self.branching, 0.4, 2.0, 1.0),
            leaves: k(self.leaves, 0.0, 2.5, 1.0),
            leaf_size: k(self.leaf_size, 0.4, 2.5, 1.0),
            gnarl: k(self.gnarl, 0.0, 3.0, 1.0),
            fruit: self.fruit.map(|f| k(f, 0.0, 1.0, 0.0)),
            leaf: rgb(self.leaf),
            bark: rgb(self.bark),
        }
    }
}

/// The plants a [`Tweak`] shapes (the trees grown branch by branch).
pub fn designable(p: Plant) -> bool {
    matches!(p, Plant::Cashew | Plant::Mango | Plant::Tamarind | Plant::Pine)
}

/// A plant of one's own design: `plant` grown to `growth`, the `variant`th, a tree shaped by
/// `tweak` (the other plants as they grow).
pub fn design(plant: Plant, growth: f64, variant: u32, tweak: Tweak) -> Mesh3d {
    if designable(plant) { tree_with(plant, growth, 7 + variant.wrapping_mul(97), tweak.held()) } else { grow(plant, growth, variant) }
}

/// A tree of `plant`, `age` years old for a cashew (else grown), from `seed`.
fn tree(plant: Plant, age: f64, seed: u32) -> Mesh3d {
    tree_with(plant, age, seed, Tweak::default())
}

fn tree_with(plant: Plant, age: f64, seed: u32, tw: Tweak) -> Mesh3d {
    let mut r = Rng(seed.wrapping_mul(7919).wrapping_add(17));
    let mut s = species(plant);
    let mut mb = Mb::default();
    if tw != Tweak::default() {
        for n in s.kids.iter_mut().filter(|n| **n > 0) {
            *n = ((*n as f64) * tw.branching).round().clamp(1.0, 60.0) as usize;
        }
        s.leaf_n = ((s.leaf_n as f64) * tw.leaves).round().clamp(0.0, 30.0) as usize;
        s.leaf_size *= tw.leaf_size;
        for g in &mut s.gn {
            *g *= tw.gnarl;
        }
        if let Some(c) = tw.leaf {
            s.leaf = c;
        }
        if let Some(c) = tw.bark {
            s.bark = c;
        }
    }
    // A cashew's size and girth come with its age (Rupa's cashewParams).
    let (k, flush, fruit) = if plant == Plant::Cashew {
        let age = if age.is_finite() { age.clamp(1.0, 40.0) } else { 8.0 };
        let h = 1.0 + 5.2 * (1.0 - (-age / 5.5).exp());
        let k = h / 4.6;
        s.r0 = (0.012 + 0.16 * (age.min(18.0) / 10.0).powf(1.25)) / k;
        if age < 5.0 {
            s.leaf_start = 0.2;
        }
        (k, if age < 5.0 { 0.5 } else { 0.22 }, if age < 3.0 { 0.0 } else { 0.3 * ((age - 2.0) / 4.0).min(1.0) })
    } else {
        (1.0, 0.0, if plant == Plant::Pine { 0.0 } else { 0.2 })
    };
    let fruit = tw.fruit.unwrap_or(fruit);
    struct Branch {
        p: V,
        d: V,
        l: f64,
        r: f64,
        lv: usize,
    }
    let lean = (r.next() - 0.5) * 0.1;
    let az0 = r.next() * std::f64::consts::TAU;
    let d0 = unit(rotate(UP, [az0.cos(), 0.0, az0.sin()], lean));
    let mut queue = std::collections::VecDeque::from([Branch { p: [0.0; 3], d: d0, l: s.l0 * k, r: s.r0 * k, lv: 0 }]);
    let mut grown = 0;
    let mut tips: Vec<(V, V)> = Vec::new();
    while let Some(b) = queue.pop_front() {
        grown += 1;
        if grown > MAX_BRANCHES {
            break;
        }
        let lv = b.lv.min(3);
        let ns = (s.sec[lv] / 2).max(2);
        let seg = s.seg[lv].max(3);
        let sl = b.l / ns as f64;
        let mut secs: Vec<(V, V, f64)> = Vec::with_capacity(ns + 1);
        let (mut p, mut d) = (b.p, b.d);
        let fd = if s.force[lv] < 0.0 { [0.0, -1.0, 0.0] } else { UP };
        let fs = s.force[lv].abs() * 2.0;
        for i in 0..=ns {
            let t = i as f64 / ns as f64;
            let mut rr = b.r * (1.0 - s.taper[lv] * t);
            if b.lv == 0 {
                rr *= 1.0 + s.flare * (-t * 9.0).exp();
            }
            secs.push((p, d, rr));
            let g = s.gn[lv] * (0.3 / rr.max(0.004).sqrt()).max(1.0);
            let ax = perp(d);
            d = rotate(d, ax, (r.next() - 0.5) * 2.0 * g);
            d = rotate(d, unit(cross(d, ax)), (r.next() - 0.5) * 2.0 * g);
            d = unit(add(d, mul(fd, fs)));
            // Low limbs turn up off the ground.
            if b.lv > 0 && p[1] < 0.6 * k {
                d = unit(add(d, mul(UP, 0.12)));
            }
            p = add(p, mul(d, sl));
            if p[1] < rr {
                p[1] = rr;
            }
        }
        let bark = mul(s.bark, if b.lv == 0 { 0.9 } else { 1.0 });
        let pts: Vec<V> = secs.iter().map(|x| x.0).collect();
        let rads: Vec<f64> = secs.iter().map(|x| x.2).collect();
        mb.sweep(&pts, &rads, seg, &vec![bark; pts.len()]);
        let at = |t: f64| -> (V, V, f64) {
            let fi = (t * ns as f64).clamp(0.0, ns as f64 - 1e-4);
            let i0 = fi.floor() as usize;
            let f = fi - i0 as f64;
            let (a, b2) = (secs[i0.min(ns)], secs[(i0 + 1).min(ns)]);
            (lerp(a.0, b2.0, f), unit(lerp(a.1, b2.1, f)), a.2 + (b2.2 - a.2) * f)
        };
        if b.lv < s.levels {
            let n = s.kids[b.lv.min(2)].max(1);
            let ro = r.next() * std::f64::consts::TAU;
            let st = s.start[b.lv.min(2)];
            for c in 0..n {
                let t = st + (1.0 - st) * ((c as f64 + r.next() * 0.8) / n as f64).min(0.98);
                let (ap, ad, ar) = at(t);
                let axis = rotate(perp(ad), ad, ro + c as f64 * 2.39996 + (r.next() - 0.5) * 0.6);
                let cd = unit(rotate(ad, axis, s.ang[b.lv.min(2)] * (0.8 + 0.4 * r.next())));
                let lr = s.len_r[b.lv.min(2)] * (1.0 - s.cone[b.lv.min(2)] * (t - st) / (1.0 - st + 1e-6)) * (0.85 + 0.3 * r.next());
                queue.push_back(Branch { p: ap, d: cd, l: b.l * lr, r: ar * s.rad_r[b.lv.min(2)], lv: b.lv + 1 });
            }
        }
        if b.lv == s.levels || (b.lv + 1 == s.levels && s.leaf_also) {
            let n = s.leaf_n;
            let size = s.leaf_size * if plant == Plant::Cashew { k.max(0.5) } else { 1.0 };
            for _ in 0..n {
                let (ap, ad, _) = at(s.leaf_start + (1.0 - s.leaf_start) * r.next());
                let axis = rotate(perp(ad), ad, r.next() * std::f64::consts::TAU);
                let ld = unit(rotate(ad, axis, s.leaf_ang * (0.6 + 0.6 * r.next())));
                let side = unit(cross(ld, axis));
                let j = 0.85 + 0.3 * r.next();
                mb.leaf(ap, ld, side, size, size * 0.55, mul(s.leaf, j));
            }
            if b.lv == s.levels {
                let (tp, td, _) = at(1.0);
                // A cashew's new leaves come in red at its twigs' tips.
                if r.next() < flush {
                    for q in 0..4 {
                        let axis = rotate(perp(td), td, q as f64 * 1.57);
                        let ld = unit(rotate(td, axis, 0.6));
                        mb.leaf(tp, ld, unit(cross(ld, axis)), size * 0.8, size * 0.45, [0.62, 0.24, 0.16]);
                    }
                }
                tips.push((tp, td));
            }
        }
    }
    // Fruit hanging under the twigs' tips.
    for (tp, _) in tips.iter().copied() {
        if r.next() >= fruit {
            continue;
        }
        let c = add(tp, [0.0, -0.08 * k.max(0.5), 0.0]);
        match plant {
            Plant::Cashew => {
                let apple = if r.next() < 0.5 { [0.85, 0.2, 0.12] } else { [0.95, 0.72, 0.15] };
                mb.ell(c, [0.035, 0.05, 0.035], apple, 5, 3);
                mb.ell(add(c, [0.0, -0.06, 0.0]), [0.02, 0.018, 0.012], [0.45, 0.4, 0.33], 4, 2);
            }
            Plant::Mango => mb.ell(add(c, [0.0, -0.06, 0.0]), [0.05, 0.08, 0.05], [0.55, 0.62, 0.2], 5, 3),
            Plant::Tamarind => mb.ell(add(c, [0.0, -0.06, 0.0]), [0.015, 0.07, 0.025], [0.5, 0.36, 0.22], 4, 3),
            _ => {}
        }
    }
    mb.done()
}

/// A sugar palm or (`coco`) a coconut palm, after Rupa's `growPalm`.
fn palm(coco: bool, seed: u32) -> Mesh3d {
    let mut r = Rng(seed.wrapping_mul(104_729).wrapping_add(3));
    let mut mb = Mb::default();
    let h = if coco { 12.0 } else { 15.0 } * (0.85 + 0.3 * r.next());
    let az = r.next() * std::f64::consts::TAU;
    let dl = [az.cos(), 0.0, az.sin()];
    let lean = if coco { 0.28 + r.next() * 0.18 } else { 0.03 };
    let ns = 10;
    let pos = |t: f64| add([0.0, t * h, 0.0], mul(dl, lean * h * if coco { t * t * 0.85 + t * 0.2 } else { t * t * 0.3 }));
    let rad = |t: f64| {
        if coco {
            0.16 * (1.0 - 0.3 * t) + 0.12 * (-t * 14.0).exp()
        } else {
            0.3 * (1.0 - 0.28 * t) + 0.05 * (t * 3.0).sin() + 0.14 * (-t * 16.0).exp()
        }
    };
    let pts: Vec<V> = (0..=ns).map(|i| pos(i as f64 / ns as f64)).collect();
    let rads: Vec<f64> = (0..=ns).map(|i| rad(i as f64 / ns as f64)).collect();
    let trunk = if coco { [0.55, 0.5, 0.42] } else { [0.33, 0.3, 0.27] };
    mb.sweep(&pts, &rads, 7, &vec![trunk; pts.len()]);
    let top = pts[ns];
    let n_f = if coco { 14 } else { 18 };
    for f in 0..n_f {
        let fa = f as f64 * 2.39996 + r.next() * 0.3;
        let el = if coco { 0.95 } else { 1.1 } - if coco { 1.15 } else { 1.75 } * (f as f64 / n_f as f64) + (r.next() - 0.5) * 0.25;
        let d = unit([el.cos() * fa.cos(), el.sin(), el.cos() * fa.sin()]);
        let old = el < -0.25;
        let lc = if old {
            [0.55, 0.45, 0.25]
        } else if coco {
            [0.38, 0.56, 0.2]
        } else {
            [0.3, 0.46, 0.2]
        };
        let mut s = cross(d, UP);
        if len(s) < 1e-4 {
            s = [1.0, 0.0, 0.0];
        }
        let s = unit(s);
        let nn = unit(cross(s, d));
        if coco {
            // A long arching frond: its rib, and leaflets either side.
            let l = 4.3 * (0.85 + 0.3 * r.next());
            let m = 6;
            let mut mid = vec![top];
            let (mut c, mut dd) = (top, d);
            for _ in 0..m {
                c = add(c, mul(dd, l / m as f64));
                mid.push(c);
                dd[1] -= 0.16;
                dd = unit(dd);
            }
            let rr: Vec<f64> = (0..=m).map(|i| 0.035 * (1.0 - i as f64 / m as f64 * 0.8)).collect();
            mb.sweep(&mid, &rr, 4, &vec![[0.62, 0.6, 0.3]; mid.len()]);
            for sgn in [-1.0, 1.0] {
                let mut prev: Option<(u32, u32)> = None;
                for (i, p) in mid.iter().enumerate() {
                    let t = i as f64 / m as f64;
                    let tt = if i < m { unit(sub(mid[i + 1], *p)) } else { unit(sub(*p, mid[i - 1])) };
                    let mut sd = cross(tt, UP);
                    if len(sd) < 1e-6 {
                        sd = s;
                    }
                    let sd = mul(unit(sd), sgn);
                    let w = 0.85 * (std::f64::consts::PI * (t * 1.1 + 0.05).min(1.0)).sin() * (1.0 - 0.3 * t);
                    let a = mb.v(*p, lc);
                    let b = mb.v(add(add(*p, mul(sd, w)), [0.0, -w * 0.45, 0.0]), mul(lc, 1.1));
                    if let Some((pa, pb)) = prev {
                        mb.tri(pa, a, pb);
                        mb.tri(pb, a, b);
                    }
                    prev = Some((a, b));
                }
            }
        } else {
            // A sugar palm's fan on its stalk.
            let pe = add(top, mul(d, 1.5));
            mb.tube(top, pe, 0.06, 0.03, 4, [0.55, 0.55, 0.3], [0.5, 0.55, 0.28]);
            let rf = 1.55 * (0.9 + 0.2 * r.next());
            let (jj, ii, al) = (12usize, 3usize, 1.9);
            let s0 = mb.n();
            for i in 0..=ii {
                for j in 0..=jj {
                    let th = -al + 2.0 * al * j as f64 / jj as f64;
                    let rho = rf * i as f64 / ii as f64;
                    let e = add(mul(d, th.cos()), mul(s, th.sin()));
                    let fold = if j % 2 == 1 { 1.0 } else { -1.0 } * 0.035 * i as f64 / ii as f64;
                    let droop = -(i as f64 / ii as f64).powi(2) * 0.32 * if old { 2.0 } else { 1.0 };
                    let q = add(add(add(pe, mul(e, rho)), mul(nn, fold)), [0.0, droop, 0.0]);
                    mb.v(q, mul(lc, if j % 2 == 1 { 1.08 } else { 0.92 }));
                }
            }
            let w1 = jj as u32 + 1;
            for i in 0..ii as u32 {
                for j in 0..jj as u32 {
                    let a = s0 + i * w1 + j;
                    let b = a + w1;
                    mb.tri(a, b, a + 1);
                    mb.tri(a + 1, b, b + 1);
                }
            }
        }
    }
    // Coconuts, or the sugar palm's dark fruit.
    let n = if coco { 8 + (r.next() * 6.0) as usize } else { 10 };
    for _ in 0..n {
        let a = r.next() * std::f64::consts::TAU;
        let rr = if coco { 0.3 } else { 0.4 };
        let c = add(top, [a.cos() * rr, -(0.25 + r.next() * 0.3), a.sin() * rr]);
        let (rad, col) = if coco {
            ([0.12, 0.14, 0.12], if r.next() < 0.6 { [0.45, 0.58, 0.18] } else { [0.75, 0.6, 0.2] })
        } else {
            ([0.08, 0.08, 0.08], [0.14, 0.09, 0.08])
        };
        mb.ell(c, rad, col, 5, 3);
    }
    mb.done()
}

/// One rice hill (a clump of tillers) at `stage` (0 germination to 8 stubble), after Rupa's
/// `riceHill`; heights as cambodia-3d's `RICE_SPEC`.
fn rice(stage: usize, seed: u32) -> Mesh3d {
    struct St {
        h: f64,
        til: usize,
        nl: usize,
        cf: f64,
        leaf: V,
        straw: V,
        pan: Option<(f64, f64, f64, V)>,
    }
    let st = match stage {
        0 => St { h: 0.07, til: 2, nl: 2, cf: 0.25, leaf: [0.61, 0.8, 0.29], straw: [0.56, 0.68, 0.29], pan: None },
        1 => St { h: 0.22, til: 3, nl: 4, cf: 0.3, leaf: [0.5, 0.75, 0.23], straw: [0.5, 0.61, 0.23], pan: None },
        2 => St { h: 0.45, til: 10, nl: 4, cf: 0.35, leaf: [0.35, 0.6, 0.16], straw: [0.37, 0.54, 0.18], pan: None },
        3 => St { h: 0.75, til: 10, nl: 5, cf: 0.6, leaf: [0.25, 0.5, 0.13], straw: [0.31, 0.48, 0.15], pan: None },
        4 => St { h: 0.92, til: 10, nl: 5, cf: 0.72, leaf: [0.21, 0.44, 0.12], straw: [0.27, 0.44, 0.16], pan: None },
        5 => St {
            h: 1.0,
            til: 10,
            nl: 5,
            cf: 0.78,
            leaf: [0.23, 0.45, 0.13],
            straw: [0.31, 0.47, 0.16],
            pan: Some((0.5, 0.7, 0.06, [0.8, 0.86, 0.6])),
        },
        6 => St {
            h: 1.0,
            til: 10,
            nl: 5,
            cf: 0.78,
            leaf: [0.37, 0.54, 0.17],
            straw: [0.48, 0.54, 0.2],
            pan: Some((1.5, 0.42, 0.2, [0.62, 0.72, 0.32])),
        },
        7 => St {
            h: 0.98,
            til: 10,
            nl: 5,
            cf: 0.8,
            leaf: [0.71, 0.6, 0.28],
            straw: [0.79, 0.64, 0.29],
            pan: Some((2.5, 0.24, 0.38, [0.86, 0.65, 0.22])),
        },
        _ => St { h: 0.2, til: 12, nl: 0, cf: 1.0, leaf: [0.64, 0.54, 0.35], straw: [0.76, 0.64, 0.42], pan: None },
    };
    let mut r = Rng(seed.wrapping_mul(2_654_435_761).wrapping_add(11));
    let mut mb = Mb::default();
    let h = st.h * (0.92 + 0.16 * r.next());
    let n = st.til;
    for t in 0..n {
        let az = std::f64::consts::TAU * (t as f64 + (r.next() - 0.5) * 0.7) / n as f64;
        let rb = if n < 4 { 0.003 } else { 0.01 } + r.next() * 0.03 * (n as f64 / 8.0).min(1.0);
        let d = [az.cos(), 0.0, az.sin()];
        let base = [d[0] * rb, 0.0, d[2] * rb];
        if stage >= 8 {
            // Stubble: cut straw.
            let pts = bent(base, d, 0.05 + r.next() * 0.15, 0.0, h * (0.6 + 0.5 * r.next()), 2, 1.0);
            mb.sweep(&pts, &[0.0032, 0.003, 0.0028], 3, &[mul(st.straw, 0.7), st.straw, st.straw]);
            continue;
        }
        let tilt = 0.05 + 0.22 * rb / 0.04 + r.next() * 0.08;
        let hc = h * st.cf * (0.85 + 0.3 * r.next());
        let culm = bent(base, d, tilt, 0.1, hc, 3, 1.0);
        let nc = culm.len();
        let rads: Vec<f64> = (0..nc).map(|i| if h > 0.5 { 0.003 } else { 0.0018 } * (1.0 - 0.4 * i as f64 / (nc - 1) as f64)).collect();
        let cols: Vec<V> = (0..nc).map(|i| lerp(mul(st.straw, 0.6), st.straw, i as f64 / (nc - 1) as f64)).collect();
        mb.sweep(&culm, &rads, 3, &cols);
        for k in 0..st.nl {
            let flag = st.pan.is_some() && k + 1 == st.nl;
            let f = if flag { 0.92 } else { [0.03, 0.16, 0.32, 0.5, 0.68].get(k).copied().unwrap_or(0.6) };
            let (ap, _) = along(&culm, f);
            let laz = az + if k % 2 == 1 { 1.0 } else { -1.0 } * (0.5 + r.next() * 0.8) + (r.next() - 0.5) * 0.4;
            let ld = [laz.cos(), 0.0, laz.sin()];
            let age = (st.nl - 1 - k) as f64 / st.nl.max(1) as f64;
            let sen = match stage {
                7 => 0.85,
                6 => 0.45,
                _ => 0.0,
            };
            let lc = lerp(st.leaf, [0.6, 0.48, 0.28], age * sen);
            let lb = (h - ap[1] * 0.5) * (0.7 + 0.3 * r.next()) * if flag { 0.45 } else { 1.0 };
            let phi0 = if flag { 0.1 } else { 0.12 + 0.25 * r.next() + (st.nl - 1 - k) as f64 * 0.06 };
            let bend = if flag { 0.35 } else { 0.8 + r.next() * 1.1 };
            let w = if flag {
                0.0072
            } else if h < 0.3 {
                0.0035
            } else {
                0.0055
            };
            let pts = bent(ap, ld, phi0, bend, lb, 4, 1.4);
            mb.sheet(&pts, |s| w * (s / 0.06 + 0.2).min(1.0).sqrt() * (1.0 - s.powf(2.4)), |s| lerp(mul(lc, 0.62), lc, s.min(1.0)), 0.25);
        }
        if let Some((droop, _open, _gm, grain)) = st.pan {
            // The panicle hanging from the neck, as two crossed ribbons of grain.
            let neck = culm[nc - 1];
            let lp = 0.25 * h * (0.85 + 0.3 * r.next());
            let rach = bent(neck, d, tilt + 0.15, droop * (0.85 + 0.3 * r.next()), lp, 5, 1.3);
            let (Some(first), Some(last)) = (rach.first().copied(), rach.last().copied()) else { continue };
            let tt = unit(sub(last, first));
            let s1 = perp(tt);
            let s2 = unit(cross(tt, s1));
            for sd in [s1, s2] {
                let mut prev: Option<(u32, u32)> = None;
                for (k, p) in rach.iter().enumerate() {
                    let s = k as f64 / (rach.len() - 1) as f64;
                    let w = 0.018 * (1.0 - s * 0.45) + 0.004;
                    let a = mb.v(add(*p, mul(sd, -w)), grain);
                    let b = mb.v(add(*p, mul(sd, w)), mul(grain, 1.08));
                    if let Some((pa, pb)) = prev {
                        mb.tri(pa, a, pb);
                        mb.tri(pb, a, b);
                    }
                    prev = Some((a, b));
                }
            }
        }
    }
    mb.done()
}

/// Cassava, `g` grown (0 to 1), after Rupa's `cassava`: one to three woody stems and palmate
/// leaves on red stalks.
fn cassava(g: f64, seed: u32) -> Mesh3d {
    let mut r = Rng(seed.wrapping_mul(31_337).wrapping_add(5));
    let mut mb = Mb::default();
    let g = if g.is_finite() { g.clamp(0.1, 1.0) } else { 0.8 };
    let h = 0.35 + 1.95 * g.powf(0.8);
    let ns = if g < 0.2 || r.next() < 0.15 {
        1
    } else if r.next() < 0.6 {
        2
    } else {
        3
    };
    let (stem_c, green_c, pet) = ([0.56, 0.5, 0.42], [0.42, 0.55, 0.3], [0.62, 0.22, 0.24]);
    for k in 0..ns {
        let az = k as f64 / ns as f64 * std::f64::consts::TAU + r.next();
        let lean = if ns > 1 { 0.14 + r.next() * 0.14 } else { r.next() * 0.06 };
        let d = [az.cos(), 0.0, az.sin()];
        let hh = h * (0.82 + 0.25 * r.next()) * if k > 0 { 0.9 } else { 1.0 };
        let stem = bent([d[0] * 0.035, 0.0, d[2] * 0.035], d, lean, lean * 0.3, hh, 4, 1.0);
        let r0 = 0.008 + 0.014 * g;
        let m = stem.len();
        let rads: Vec<f64> = (0..m).map(|i| r0 * (1.0 - 0.45 * i as f64 / (m - 1) as f64)).collect();
        let cols: Vec<V> = (0..m).map(|i| lerp(stem_c, green_c, (i as f64 / (m - 1) as f64).powi(3))).collect();
        mb.sweep(&stem, &rads, 4, &cols);
        let nl = ((10.0 * (0.55 + 0.6 * g)).round() as usize).max(3);
        for q in 0..nl {
            let s = 0.45 + 0.55 * ((q as f64 + 0.5) / nl as f64).sqrt();
            let (ap, _) = along(&stem, s.min(0.99));
            let young = q + 2 >= nl;
            let size = (0.13 + 0.12 * g) * if young { 0.55 } else { 1.0 };
            let ld = [(q as f64 * 2.4 + az).cos(), 0.0, (q as f64 * 2.4 + az).sin()];
            // The stalk, then the leaf's lobes spread from its tip.
            let l = size * (1.0 + 0.8 * r.next());
            let pd = unit(rotate(ld, UP, (r.next() - 0.5) * 1.2));
            let pp = bent(ap, pd, 0.55 + r.next() * 0.35, 0.5 + r.next() * 0.4, l, 2, 1.0);
            mb.sweep(&pp, &vec![0.0028 * (0.6 + size); pp.len()], 3, &vec![pet; pp.len()]);
            let Some(tip) = pp.last().copied() else { continue };
            let lobes = if young {
                5
            } else if g < 0.15 {
                3
            } else {
                7
            };
            let span = if young { 1.2 } else { 2.4 };
            let lc = if young { [0.62, 0.7, 0.36] } else { [0.2 + 0.06 * r.next(), 0.42 + 0.08 * r.next(), 0.16 + 0.04 * r.next()] };
            for j in 0..lobes {
                let half = (lobes as f64 - 1.0) / 2.0;
                let a = (j as f64 - half) / if half > 0.0 { half } else { 1.0 } * span / 2.0;
                let dd = rotate(pd, UP, a);
                let ll =
                    size * if (j as f64 - half).abs() < 0.1 { 1.0 } else { 0.82 - 0.25 * a.abs() / (span / 2.0) } * (0.9 + 0.2 * r.next());
                let pts = bent(tip, dd, 1.2 + r.next() * 0.25, if young { 0.25 } else { 0.6 + r.next() * 0.5 }, ll, 3, 1.3);
                mb.sheet(
                    &pts,
                    |s| ll * 0.16 * (std::f64::consts::PI * (s * 1.02).min(1.0)).sin() + 0.002,
                    |s| lerp(mul(lc, 0.85), mul(lc, 1.15), s * 0.4),
                    0.18,
                );
            }
        }
    }
    mb.done()
}

/// Bok choy, `g` grown (0 to 1), after Rupa's `bokchoy`: spoon leaves on pale stalks.
fn bokchoy(g: f64, seed: u32) -> Mesh3d {
    let mut r = Rng(seed.wrapping_mul(7_727).wrapping_add(9));
    let mut mb = Mb::default();
    let g = if g.is_finite() { g.clamp(0.1, 1.0) } else { 0.8 };
    let n = (5.0 + 9.0 * g).round() as usize;
    let h = 0.08 + 0.24 * g;
    for k in 0..n {
        let outer = 1.0 - k as f64 / n as f64;
        let az = k as f64 * 2.4 + r.next() * 0.3;
        let d = [az.cos(), 0.0, az.sin()];
        let base = [d[0] * 0.006 * outer, 0.0, d[2] * 0.006 * outer];
        let tilt = 0.12 + 0.75 * outer * outer + r.next() * 0.08;
        let (lp, lb) = (h * (0.4 + 0.15 * r.next()), h * (0.6 + 0.2 * r.next()) * (0.75 + 0.35 * outer));
        let pts = bent(base, d, tilt, 0.25 + 0.4 * outer, lp + lb, 4, 1.2);
        let split = lp / (lp + lb);
        let (pc, bc) = ([0.8, 0.88, 0.68], [0.22 + 0.08 * r.next(), 0.42 + 0.08 * r.next(), 0.18]);
        let w = 0.006 + 0.02 * g * (0.8 + 0.4 * r.next());
        mb.sheet(
            &pts,
            |s| {
                if s < split {
                    w * (0.55 + 0.6 * s / split)
                } else {
                    w * 0.9 + lb * 0.36 * (std::f64::consts::PI * ((s - split) / (1.0 - split) * 0.9 + 0.1).min(1.0)).sin()
                }
            },
            |s| if s < split { pc } else { lerp(bc, mul(bc, 1.2), (s - split) / (1.0 - split) * 0.5) },
            0.35,
        );
    }
    mb.done()
}

/// `plant` grown to `growth` (a rice stage 0 to 8; a cashew's age in years; a crop's growth from
/// 0 to 1; unused by the others), the `variant`th of its kind.
pub fn grow(plant: Plant, growth: f64, variant: u32) -> Mesh3d {
    let seed = 7 + variant.wrapping_mul(97);
    match plant {
        Plant::Rice => rice(if growth.is_finite() { growth.clamp(0.0, 8.0).round() as usize } else { 7 }, seed),
        // The first four as they always were; from the fifth, each its own build too (more or
        // fewer branches and leaves, a gnarlier or straighter limb), so a layer of 10 or 40
        // different trees looks it.
        Plant::Cashew | Plant::Mango | Plant::Tamarind | Plant::Pine if variant >= 4 => {
            tree_with(plant, growth, seed, variant_tweak(variant))
        }
        Plant::Cashew | Plant::Mango | Plant::Tamarind | Plant::Pine => tree(plant, growth, seed),
        Plant::SugarPalm => palm(false, seed),
        Plant::Coconut => palm(true, seed),
        Plant::Cassava => cassava(growth, seed),
        Plant::BokChoy => bokchoy(growth, seed),
    }
}

/// The build of tree `variant` (from the fifth): its own share of branches, leaves, leaf size and
/// gnarl, each within about a fifth of the species'.
fn variant_tweak(variant: u32) -> Tweak {
    let u = |k: u32| f64::from((variant.wrapping_mul(2_654_435_761).wrapping_add(k.wrapping_mul(40_503)) >> 16) & 0xFFFF) / 65_535.0;
    Tweak {
        branching: 0.8 + 0.4 * u(1),
        leaves: 0.8 + 0.45 * u(2),
        leaf_size: 0.85 + 0.3 * u(3),
        gnarl: 0.7 + 0.7 * u(4),
        ..Tweak::default()
    }
}

/// Plants grown, by what they were grown as, so a frame grows none again.
type Grown = (Plant, u64, u32, std::sync::Arc<Mesh3d>);
static GROWN: std::sync::Mutex<Vec<Grown>> = std::sync::Mutex::new(Vec::new());

/// [`grow`], kept for the next frame.
pub fn grown(plant: Plant, growth: f64, variant: u32) -> std::sync::Arc<Mesh3d> {
    let key = growth.to_bits();
    if let Ok(v) = GROWN.lock()
        && let Some(m) = v.iter().find(|g| g.0 == plant && g.1 == key && g.2 == variant)
    {
        return m.3.clone();
    }
    let m = std::sync::Arc::new(grow(plant, growth, variant));
    if let Ok(mut v) = GROWN.lock() {
        if v.len() >= 256 {
            v.remove(0);
        }
        v.push((plant, key, variant, m.clone()));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn height(m: &Mesh3d) -> f32 {
        m.height()
    }

    /// From the fifth, each variant is a build of its own, not only a reshuffle of the four.
    #[test]
    fn many_variants_grow_different_trees() {
        let sizes: std::collections::BTreeSet<usize> = (4..14).map(|v| grow(Plant::Cashew, 6.0, v).triangles.len()).collect();
        assert!(sizes.len() >= 4, "{sizes:?}");
        assert_eq!(
            grow(Plant::Cashew, 6.0, 2).triangles.len(),
            tree(Plant::Cashew, 6.0, 7 + 2 * 97).triangles.len(),
            "the first four as before"
        );
    }

    #[test]
    fn a_designed_tree_follows_its_sliders() {
        let plain = design(Plant::Mango, 0.0, 3, Tweak::default());
        assert_eq!(plain.triangles.len(), grow(Plant::Mango, 0.0, 3).triangles.len(), "no change, the species' own tree");
        let leafy = design(Plant::Mango, 0.0, 3, Tweak { leaves: 2.0, ..Tweak::default() });
        let bare = design(Plant::Mango, 0.0, 3, Tweak { leaves: 0.0, fruit: Some(0.0), ..Tweak::default() });
        assert!(leafy.triangles.len() > plain.triangles.len() && bare.triangles.len() < plain.triangles.len());
        let red = design(Plant::Mango, 0.0, 3, Tweak { leaf: Some([0.8, 0.1, 0.1]), ..Tweak::default() });
        assert!(red.colors.iter().any(|c| c[0] > 150 && c[1] < 60), "red leaves");
        // Junk is held to a tree's budget.
        let wild =
            design(Plant::Cashew, 8.0, 1, Tweak { branching: f64::NAN, leaves: 1e9, leaf_size: -3.0, gnarl: 99.0, ..Tweak::default() });
        assert!(!wild.triangles.is_empty());
        // A palm grows as it does.
        assert_eq!(
            design(Plant::Coconut, 0.0, 2, Tweak { leaves: 2.0, ..Tweak::default() }).triangles.len(),
            grow(Plant::Coconut, 0.0, 2).triangles.len()
        );
    }

    #[test]
    fn every_plant_grows_within_its_budget() {
        for (p, g) in [
            (Plant::Rice, 7.0),
            (Plant::Cashew, 8.0),
            (Plant::Mango, 0.0),
            (Plant::Tamarind, 0.0),
            (Plant::Pine, 0.0),
            (Plant::SugarPalm, 0.0),
            (Plant::Coconut, 0.0),
            (Plant::Cassava, 0.8),
            (Plant::BokChoy, 0.8),
        ] {
            let m = grow(p, g, 0);
            assert!(!m.triangles.is_empty(), "{p:?}");
            assert!(m.triangles.len() <= 20_000, "{p:?}: {} triangles", m.triangles.len());
            assert_eq!(m.triangles.len(), m.colors.len());
            assert!(m.triangles.iter().flatten().all(|&i| (i as usize) < m.positions.len()), "{p:?}");
            assert!(m.positions.iter().flatten().all(|v| v.is_finite()), "{p:?}");
            assert!(height(&m) > 0.0, "{p:?}");
        }
    }

    #[test]
    fn rice_rises_through_its_stages_and_a_cashew_with_its_age() {
        let h = |s: f64| height(&grow(Plant::Rice, s, 0));
        assert!(h(0.0) < 0.15 && h(3.0) > 0.4 && h(7.0) > 0.7 && h(8.0) < 0.4, "{} {} {} {}", h(0.0), h(3.0), h(7.0), h(8.0));
        let c = |a: f64| height(&grow(Plant::Cashew, a, 0));
        assert!(c(2.0) < c(15.0), "{} {}", c(2.0), c(15.0));
        let palm = height(&grow(Plant::SugarPalm, 0.0, 0));
        assert!(palm > 10.0 && palm < 22.0, "{palm}");
        assert_eq!(rice_stage("ទុំ"), Some(7));
        assert_eq!(rice_stage("Heading"), Some(5));
        assert_eq!(rice_stage("3"), Some(3));
        let (first, again) = (grow(Plant::Mango, 0.0, 1), grow(Plant::Mango, 0.0, 1));
        assert!(first == again, "a seed grows the same tree");
        assert!(grow(Plant::Mango, 0.0, 2) != first, "another seed, another tree");
    }
}
