//! Where a model is looked at from, and its picture: faces filled with their depths kept, so what
//! is behind is hidden. Worked out here and not by the graphics card, so it is the same
//! everywhere; the lines over it are drawn sharp by the interface.

use rustgis_engine::data::scene3d::Clear;

use super::detail::Seen;
use super::model::World;
use super::solid::{NEAR, Plane, Solid, V3, add, cross, dot, mul, sub, unit};
use super::stuff::{self, Cloth};

/// Nothing nearer than this is seen, in metres.
const NEAREST: f64 = 0.05;
const NOTHING: f32 = f32::NEG_INFINITY;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Camera {
    pub target: V3,
    /// Which way the eye is from the target: about the up axis from east, and above level.
    pub round: f64,
    pub above: f64,
    pub far: f64,
    /// No perspective.
    pub flat: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { target: [4.0, 4.0, 0.0], round: -1.05, above: 0.5, far: 26.0, flat: false }
    }
}

/// A camera over a picture of a size, ready to place things.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Eye {
    pub at: V3,
    pub right: V3,
    pub up: V3,
    pub fore: V3,
    pub size: [f64; 2],
    focal: f64,
    /// Pixels to a metre, without perspective.
    scale: Option<f64>,
    far: f64,
    /// A section: what lies past this plane is not seen.
    pub cut: Option<(V3, f64)>,
}

impl Camera {
    /// From the target to the eye.
    pub(crate) fn away(&self) -> V3 {
        let (s, c) = self.above.sin_cos();
        [c * self.round.cos(), c * self.round.sin(), s]
    }

    pub(crate) fn over(&self, w: f64, h: f64) -> Eye {
        let away = self.away();
        let right = [-self.round.sin(), self.round.cos(), 0.0];
        let focal = h.min(w * 1.2).max(1.0) * 1.35;
        Eye {
            at: add(self.target, mul(away, self.far)),
            right,
            up: cross(away, right),
            fore: mul(away, -1.0),
            size: [w, h],
            focal,
            scale: self.flat.then_some(focal / self.far),
            far: self.far,
            cut: None,
        }
    }

    pub(crate) fn turn(&mut self, dx: f64, dy: f64) {
        self.round = (self.round - dx * 0.008).rem_euclid(std::f64::consts::TAU);
        self.above = (self.above + dy * 0.008).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    }

    /// All of a box in view, as near as shows it whole.
    pub(crate) fn fit(&mut self, [lo, hi]: [V3; 2], w: f64, h: f64) {
        self.target = mul(add(lo, hi), 0.5);
        let corners: Vec<V3> = (0..8).map(|c| [0, 1, 2].map(|k| if (c >> k) & 1 == 1 { hi[k] } else { lo[k] })).collect();
        self.far = (super::solid::dist(lo, hi) * 0.3).max(1.0);
        for _ in 0..60 {
            let eye = self.over(w, h);
            let seen: Option<Vec<[f64; 3]>> = corners.iter().map(|p| eye.see(*p)).collect();
            if let Some(seen) = seen {
                let side = |k: usize| seen.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], q| [a.min(q[k]), b.max(q[k])]);
                let ([l, r], [t, b]) = (side(0), side(1));
                // What is near looks larger: it is moved to the middle of the picture.
                let grain = eye.grain(self.target);
                let (dx, dy) = (f64::midpoint(l, r) - w / 2.0, f64::midpoint(t, b) - h / 2.0);
                self.target = add(self.target, add(mul(eye.right, dx / grain), mul(eye.up, -dy / grain)));
                if r - l < w * 0.8 && b - t < h * 0.76 && dx.abs() < w * 0.02 && dy.abs() < h * 0.02 {
                    return;
                }
                if r - l < w * 0.8 && b - t < h * 0.76 {
                    continue;
                }
            }
            self.far *= 1.06;
        }
    }
}

impl Eye {
    /// Where a place is in the picture, and how near: greater is nearer.
    pub(crate) fn see(&self, p: V3) -> Option<[f64; 3]> {
        let d = sub(p, self.at);
        let z = dot(d, self.fore);
        let (x, y) = (dot(d, self.right), dot(d, self.up));
        let [cx, cy] = [self.size[0] / 2.0, self.size[1] / 2.0];
        match self.scale {
            Some(s) => Some([cx + x * s, cy - y * s, -z]),
            None => (z > NEAREST).then_some([cx + self.focal * x / z, cy - self.focal * y / z, 1.0 / z]),
        }
    }

    /// The line of sight through a place in the picture: from where, and which way.
    pub(crate) fn ray(&self, x: f64, y: f64) -> (V3, V3) {
        let (x, y) = (x - self.size[0] / 2.0, self.size[1] / 2.0 - y);
        match self.scale {
            // (From well behind the eye: without perspective all of it is seen.)
            Some(s) => {
                let o = add(self.at, add(mul(self.right, x / s), mul(self.up, y / s)));
                (sub(o, mul(self.fore, 1e4)), self.fore)
            }
            None => (self.at, unit(add(mul(self.fore, self.focal), add(mul(self.right, x), mul(self.up, y))))),
        }
    }

    /// Pixels to a metre at a place.
    pub(crate) fn grain(&self, p: V3) -> f64 {
        self.scale.unwrap_or_else(|| self.focal / dot(sub(p, self.at), self.fore).max(NEAREST))
    }

    /// Where a line of sight meets a plane, before the eye.
    pub(crate) fn meet(&self, x: f64, y: f64, plane: &Plane) -> Option<V3> {
        let (o, d) = self.ray(x, y);
        let s = dot(d, plane.n);
        // (Nearly along it, it would be anywhere.)
        if s.abs() < 0.015 {
            return None;
        }
        let t = -plane.off(o) / s;
        (t > 0.0 && t < 1e5).then(|| add(o, mul(d, t)))
    }

    /// The place on the line through `p` along `d` that comes nearest a line of sight.
    pub(crate) fn along(&self, x: f64, y: f64, p: V3, d: V3) -> Option<V3> {
        let (o, r) = self.ray(x, y);
        let w = sub(p, o);
        let k = dot(d, r);
        let m = 1.0 - k * k;
        (m > 1e-4).then(|| add(p, mul(d, (k * dot(r, w) - dot(d, w)) / m)))
    }

    /// How high up the picture the ground ends.
    pub(crate) fn horizon(&self) -> Option<f64> {
        let ahead = unit([self.fore[0], self.fore[1], 0.0]);
        let z = dot(ahead, self.fore);
        (self.scale.is_none() && z > 1e-3).then(|| self.size[1] / 2.0 - self.focal * dot(ahead, self.up) / z)
    }

    pub(crate) fn flat(&self) -> bool {
        self.scale.is_some()
    }

    /// The place seen at a pixel this near.
    fn place(&self, x: f64, y: f64, q: f64) -> V3 {
        let (x, y) = (x - self.size[0] / 2.0, self.size[1] / 2.0 - y);
        let (k, z) = match self.scale {
            Some(s) => (1.0 / s, -q),
            None => (1.0 / q / self.focal, 1.0 / q),
        };
        add(self.at, add(mul(self.fore, z), add(mul(self.right, x * k), mul(self.up, y * k))))
    }

    /// Whether a plane shows the eye its front.
    fn faces(&self, p: &Plane) -> bool {
        if self.scale.is_some() { dot(p.n, self.fore) < 0.0 } else { dot(p.n, sub(self.at, p.at)) > 0.0 }
    }

    /// How much nearer than an edge a face must be to hide it.
    fn slack(&self, q: f64) -> f64 {
        if self.scale.is_some() { self.far * 0.001 } else { q * 0.0015 }
    }

    /// Whether a section leaves a place.
    pub(crate) fn left(&self, p: V3) -> bool {
        self.cut.is_none_or(|(n, c)| dot(n, p) < c + 1e-4)
    }

    /// The part of a line a section leaves.
    fn uncut(&self, a: V3, b: V3) -> Option<(V3, V3)> {
        let Some((n, c)) = self.cut else { return Some((a, b)) };
        let (da, db) = (dot(n, a) - c, dot(n, b) - c);
        let cross = || add(a, mul(sub(b, a), da / (da - db)));
        match (da < 1e-4, db < 1e-4) {
            (true, true) => Some((a, b)),
            (true, false) => Some((a, cross())),
            (false, true) => Some((cross(), b)),
            _ => None,
        }
    }

    /// How near a plane is over the picture: at its corner, and by a pixel across and down.
    fn slope(&self, p: &Plane) -> Option<[f64; 3]> {
        let k = dot(sub(p.at, self.at), p.n);
        let [cx, cy] = [self.size[0] / 2.0, self.size[1] / 2.0];
        let (f, r, u) = (dot(self.fore, p.n), dot(self.right, p.n), dot(self.up, p.n));
        match self.scale {
            None if k.abs() > 1e-9 => {
                let (gx, gy) = (r / self.focal / k, -u / self.focal / k);
                Some([f / k - gx * cx - gy * cy, gx, gy])
            }
            Some(s) if f.abs() > 1e-9 => {
                let (gx, gy) = (r / s / f, -u / s / f);
                Some([-k / f - gx * cx - gy * cy, gx, gy])
            }
            _ => None,
        }
    }

    /// The part of a line before the eye.
    fn before(&self, a: V3, b: V3) -> Option<(V3, V3)> {
        if self.scale.is_some() {
            return Some((a, b));
        }
        let z = |p| dot(sub(p, self.at), self.fore) - 2.0 * NEAREST;
        let (za, zb) = (z(a), z(b));
        let cut = || add(a, mul(sub(b, a), za / (za - zb)));
        match (za > 0.0, zb > 0.0) {
            (true, true) => Some((a, b)),
            (true, false) => Some((a, cut())),
            (false, true) => Some((cut(), b)),
            _ => None,
        }
    }

    /// A line in the picture, cut to it: its ends with their nearness.
    pub(crate) fn line(&self, a: V3, b: V3) -> Option<[[f64; 3]; 2]> {
        let (a, b) = self.uncut(a, b)?;
        let (a, b) = self.before(a, b)?;
        let (a, b) = (self.see(a)?, self.see(b)?);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for k in 0..2 {
            let d = b[k] - a[k];
            let (lo, hi) = (-4.0 - a[k], self.size[k] + 4.0 - a[k]);
            if d.abs() < 1e-9 {
                if lo > 0.0 || hi < 0.0 {
                    return None;
                }
                continue;
            }
            let (s, e) = (lo / d, hi / d);
            t0 = t0.max(s.min(e));
            t1 = t1.min(s.max(e));
        }
        let at = |t: f64| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
        (t0 < t1).then(|| [at(t0), at(t1)])
    }
}

/// The ground under a model: a picture of it from above, and how high it lies.
pub(crate) struct Ground {
    /// Metres from its middle to its sides; its middle is the model's zero.
    pub half: f64,
    pub cloth: Cloth,
    /// Heights over it, so many to a side, from its south-west corner; none: level.
    pub high: Option<(usize, Vec<f32>)>,
    /// Where its picture is empty: so many squares to a side, from its north-west corner.
    pub bare: Option<(usize, Vec<bool>)>,
}

impl Ground {
    /// Whether its picture shows nothing at a place.
    pub(crate) fn is_bare(&self, x: f64, y: f64) -> bool {
        let Some((n, all)) = &self.bare else { return false };
        let k = |v: f64| (((v + self.half) / (2.0 * self.half) * *n as f64).max(0.0) as usize).min(n - 1);
        all.get(k(-y) * n + k(x)).copied().unwrap_or(false)
    }

    /// How high it lies at a place.
    pub(crate) fn z(&self, x: f64, y: f64) -> Option<f64> {
        let (u, v) = ((x + self.half) / (2.0 * self.half), (y + self.half) / (2.0 * self.half));
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let Some((n, z)) = &self.high else { return Some(0.0) };
        let (u, v) = (u * (n - 1) as f64, v * (n - 1) as f64);
        let (i, j) = ((u as usize).min(n - 2), (v as usize).min(n - 2));
        let (fu, fv) = (u - i as f64, v - j as f64);
        let at = |i: usize, j: usize| f64::from(z[j * n + i]);
        Some((at(i, j) * (1.0 - fu) + at(i + 1, j) * fu) * (1.0 - fv) + (at(i, j + 1) * (1.0 - fu) + at(i + 1, j + 1) * fu) * fv)
    }

    /// Where a line of sight first meets it.
    pub(crate) fn hit(&self, eye: &Eye, x: f64, y: f64) -> Option<V3> {
        if self.high.is_none() {
            return eye.meet(x, y, &Plane::new([0.0; 3], [0.0, 0.0, 1.0])).filter(|p| self.z(p[0], p[1]).is_some());
        }
        let (o, d) = eye.ray(x, y);
        let over = |t: f64| {
            let p = add(o, mul(d, t));
            self.z(p[0], p[1]).map(|z| p[2] - z)
        };
        let far = super::solid::dist(o, [0.0; 3]) + self.half * 1.5;
        let from = (super::solid::dist(o, [0.0; 3]) - self.half * 1.5).max(0.0);
        let mut last: Option<f64> = None;
        for k in 0..=400 {
            let t = from + (far - from) * f64::from(k) / 400.0;
            match (over(t), last) {
                (Some(h), Some(mut a)) if h <= 0.0 => {
                    let mut b = t;
                    for _ in 0..24 {
                        let m = (a + b) / 2.0;
                        if over(m).is_some_and(|h| h > 0.0) { a = m } else { b = m }
                    }
                    return Some(add(o, mul(d, b)));
                }
                (Some(h), _) if h > 0.0 => last = Some(t),
                _ => last = None,
            }
        }
        None
    }
}

/// Where the sun is, and what it doesn't reach.
pub(crate) struct Sun {
    /// The way to it.
    pub to: V3,
    eye: Eye,
    w: usize,
    near: Vec<f32>,
    grain: f64,
}

impl Sun {
    pub(crate) fn new(world: &World, to: V3, clear: &dyn Fn(u32) -> bool) -> Sun {
        const W: usize = 2200;
        let s = &world.solid;
        let [lo, hi] = world.bounds().unwrap_or([[0.0; 3], [1.0; 3]]);
        let wide = super::solid::dist(lo, hi).max(1.0) * 1.02;
        // (Seen from the sun, without perspective, all of the model across the picture.)
        let far = wide * 1.35;
        let c = Camera { target: mul(add(lo, hi), 0.5), round: to[1].atan2(to[0]), above: to[2].clamp(-1.0, 1.0).asin(), far, flat: true };
        let eye = c.over(W as f64, W as f64);
        let mut shot =
            Shot { w: W, h: W, rgba: Vec::new(), near: vec![NOTHING; W * W], who: Vec::new(), cuts: Vec::new(), land: Vec::new() };
        for l in &world.looks {
            shot.look(None, &eye, l, None, false);
        }
        for (id, f) in s.faces.iter().filter(|f| !clear(f.1.paint)) {
            if let Some(p) = s.plane(*id) {
                let sides = sides(s, f, &eye);
                shot.fill(&eye, &sides, &p, |_, _, _| true);
            }
        }
        Sun { to, eye, w: W, near: shot.near, grain: far / (W as f64 * 1.35) }
    }

    /// How much of the sun a place on a face gets, past what stands between: 0 to 1.
    fn reaches(&self, p: V3, n: V3) -> f32 {
        // (A little off the face, that it doesn't shade itself.)
        let p = add(p, add(mul(n, self.grain * 2.0 + 0.004), mul(self.to, self.grain * 2.0 + 0.004)));
        let Some([x, y, q]) = self.eye.see(p) else { return 1.0 };
        let (x, y, q) = (x - 0.5, y - 0.5, q as f32);
        let (i, j) = (x.floor(), y.floor());
        if i < 0.0 || j < 0.0 || i as usize + 1 >= self.w || j as usize + 1 >= self.w {
            return 1.0;
        }
        let (u, v) = ((x - i) as f32, (y - j) as f32);
        let k = j as usize * self.w + i as usize;
        let on = |k: usize| if self.near[k] > q { 0.0f32 } else { 1.0 };
        let (a, b, c, d) = (on(k), on(k + 1), on(k + self.w), on(k + self.w + 1));
        (a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v
    }
}

/// What a face looks like: its paint, and a colour it is tinted with.
pub(crate) type Paint<'a> = &'a dyn Fn(u32, u32) -> (u32, Option<[u8; 3]>);

/// What a picture is taken of, and in what light.
pub(crate) struct Scene<'a> {
    pub solid: &'a Solid,
    pub paint: Paint<'a>,
    pub ground: Option<&'a Ground>,
    pub sun: Option<&'a Sun>,
    /// The box all of it fills.
    pub bounds: Option<[V3; 2]>,
    pub looks: &'a [Seen],
    /// A colour a look is tinted with.
    pub look: &'a dyn Fn(&Seen) -> Option<[u8; 3]>,
}

/// A model's picture: its colours (with none where nothing is), and how near each pixel is.
#[derive(Default)]
pub(crate) struct Shot {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    near: Vec<f32>,
    /// Which look each pixel shows, and which skin of it (none: 0).
    who: Vec<u32>,
    /// Where a section cuts faces.
    pub cuts: Vec<[V3; 2]>,
    /// Which pixels show the ground under the model.
    land: Vec<bool>,
}

type Side = [[f64; 3]; 2];

/// A face's sides in a picture, less what is behind the eye.
fn sides(s: &Solid, f: &super::solid::Face, eye: &Eye) -> Vec<Side> {
    f.rings.iter().flat_map(|r| clipped(&s.ring(r), eye)).collect()
}

fn clipped(r: &[V3], eye: &Eye) -> Vec<Side> {
    let mut out: Vec<[f64; 3]> = Vec::with_capacity(r.len() + 2);
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        if let Some((p, q)) = eye.before(a, b) {
            out.extend(eye.see(p));
            if q != b {
                out.extend(eye.see(q));
            }
        }
    }
    (0..out.len()).map(|i| [out[i], out[(i + 1) % out.len()]]).collect()
}

/// How a face takes the light and what is on it.
struct Skin<'a> {
    plane: Plane,
    /// Its side toward the eye.
    n: V3,
    color: [f32; 3],
    cloth: Option<(&'a Cloth, Plane)>,
    tint: Option<[u8; 3]>,
    solid: f32,
}

/// How a look's skin is drawn: its colour, or what its picture is multiplied by.
struct Coat<'a> {
    color: [f32; 3],
    solid: f32,
    picture: Option<&'a super::detail::Picture>,
    cloth: Option<&'a Cloth>,
    holes: bool,
}

/// A triangle's coat and its light.
struct Lit<'a> {
    coat: &'a Coat<'a>,
    n: V3,
    shade: f32,
    lit: f32,
    tint: Option<[u8; 3]>,
    sun: Option<&'a Sun>,
    who: u32,
    /// Seen, not only how near it is.
    drawn: bool,
}

/// The light that goes with the eye.
fn lamp(eye: &Eye) -> V3 {
    unit(add(mul(eye.fore, -0.55), add([0.35, -0.5, 0.75], mul(eye.right, -0.2))))
}

/// How bright a surface is in the light of the sky alone, and in the sun.
fn light(sun: Option<&Sun>, lamp: V3, n: V3) -> (f64, f64) {
    match sun {
        Some(s) => {
            let sky = 0.56 + 0.07 * n[2];
            (sky, sky + 0.48 * dot(n, s.to).max(0.0))
        }
        None => {
            let l = 0.66 + 0.34 * dot(n, lamp).max(0.0) + 0.04 * n[2];
            (l, l)
        }
    }
}

/// Where a plane cuts a look.
fn cut_look(l: &Seen, n: V3, c: f64) -> Vec<[V3; 2]> {
    let ends = l.corners().map(|p| dot(n, p) - c);
    if ends.iter().all(|v| *v > 0.0) || ends.iter().all(|v| *v <= 0.0) {
        return Vec::new();
    }
    let points: Vec<V3> = l.detail.points.iter().map(|p| l.place.to(p.map(f64::from))).collect();
    let far: Vec<f64> = points.iter().map(|p| dot(n, *p) - c).collect();
    let mut out = Vec::new();
    for t in &l.detail.tris {
        let t = t.map(|k| k as usize);
        let mut on = [[0.0; 3]; 2];
        let mut k = 0;
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if (far[a] > 0.0) != (far[b] > 0.0) && k < 2 {
                on[k] = add(points[a], mul(sub(points[b], points[a]), far[a] / (far[a] - far[b])));
                k += 1;
            }
        }
        if k == 2 && super::solid::dist(on[0], on[1]) > NEAR {
            out.push(on);
        }
    }
    out
}

impl Shot {
    pub(crate) fn take(scene: &Scene<'_>, eye: &Eye) -> Shot {
        let (w, h) = (eye.size[0] as usize, eye.size[1] as usize);
        let mut out =
            Shot { w, h, rgba: vec![0; w * h * 4], near: vec![NOTHING; w * h], who: vec![0; w * h], cuts: Vec::new(), land: Vec::new() };
        let s = scene.solid;
        let mut through: Vec<(f64, u32)> = Vec::new();
        for (id, f) in &s.faces {
            let Some(p) = s.plane(*id) else { continue };
            if let Some((n, c)) = eye.cut {
                out.cuts.extend(sliced(s, f, &p, n, c));
            }
            let (paint, _) = (scene.paint)(*id, f.paint);
            if stuff::solid(paint) < 1.0 {
                let mid = f.rings[0].iter().fold([0.0; 3], |a, k| add(a, mul(s.p(*k), 1.0 / f.rings[0].len() as f64)));
                through.push((super::solid::dist(mid, eye.at), *id));
            } else {
                out.face(scene, eye, *id, &p);
            }
        }
        for l in scene.looks {
            if let Some((n, c)) = eye.cut {
                out.cuts.extend(cut_look(l, n, c));
            }
            out.look(Some(scene), eye, l, Some((scene.look)(l)), false);
        }
        if let Some(g) = scene.ground {
            let before = out.near.clone();
            out.ground(scene, eye, g);
            out.land = before.iter().zip(&out.near).map(|(a, b)| a != b).collect();
        } else if let Some(sun) = scene.sun.filter(|s| s.to[2] > 0.01) {
            out.shade_ground(s, scene.bounds, eye, sun);
        }
        if let Some((n, c)) = eye.cut {
            // What was cut through is filled, so walls read as walls.
            let p = Plane::new(mul(n, c), n);
            let sides: Vec<Side> = loops(&out.cuts).iter().filter_map(|[a, b]| Some([eye.see(*a)?, eye.see(*b)?])).collect();
            let Shot { rgba, .. } = &mut out;
            let mut rgba = std::mem::take(rgba);
            let w = out.w;
            out.fill(eye, &sides, &p, |x, y, _| {
                let hatch = (x + y) % 8 < 2;
                let c: [u8; 4] = if hatch { [92, 98, 110, 255] } else { [70, 75, 86, 255] };
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&c);
                true
            });
            out.rgba = rgba;
        }
        // What is seen through comes last, the farthest first.
        through.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, id) in through {
            if let Some(p) = s.plane(id) {
                out.face(scene, eye, id, &p);
            }
        }
        for l in scene.looks {
            out.look(Some(scene), eye, l, Some((scene.look)(l)), true);
        }
        out
    }

    /// The place a pixel shows, if any.
    pub(crate) fn place(&self, eye: &Eye, x: usize, y: usize) -> Option<V3> {
        let q = *self.near.get(y * self.w + x)?;
        (q > NOTHING).then(|| eye.place(x as f64 + 0.5, y as f64 + 0.5, f64::from(q)))
    }

    pub(crate) fn is_land(&self, x: usize, y: usize) -> bool {
        self.land.get(y * self.w + x).copied().unwrap_or(false)
    }

    /// Something else is seen at a pixel, at this place: lines behind it are hidden.
    pub(crate) fn hide(&mut self, eye: &Eye, x: usize, y: usize, p: V3) {
        if let Some([_, _, q]) = eye.see(p) {
            self.near[y * self.w + x] = q as f32;
        }
    }

    pub(crate) fn nothing(&mut self, x: usize, y: usize) {
        self.near[y * self.w + x] = NOTHING;
        if let Some(l) = self.land.get_mut(y * self.w + x) {
            *l = false;
        }
    }

    /// Whether nothing stands before a place that is in the picture.
    pub(crate) fn clear(&self, eye: &Eye, p: V3) -> Option<[f32; 2]> {
        let [x, y, q] = eye.see(p)?;
        if x < 0.0 || y < 0.0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        (self.near[y as usize * self.w + x as usize] < q as f32).then_some([x as f32, y as f32])
    }

    /// The look a pixel shows, the skin of it, and the place seen.
    pub(crate) fn over(&self, eye: &Eye, x: f64, y: f64) -> Option<(Option<usize>, u16, V3)> {
        if x < 0.0 || y < 0.0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        let i = y as usize * self.w + x as usize;
        let who = *self.who.get(i).filter(|w| **w > 0)?;
        let part = (who >> 16) as usize;
        Some(((part != 0xffff).then(|| part - 1), who as u16, eye.place(x, y, f64::from(self.near[i]))))
    }

    /// Draws a look: what of it is whole, or what is seen through. Without a scene, only how near
    /// it is.
    fn look(&mut self, scene: Option<&Scene<'_>>, eye: &Eye, l: &Seen, tint: Option<Option<[u8; 3]>>, through: bool) {
        let d = &l.detail;
        let tint = tint.flatten();
        // None of it is in the picture.
        let seen: Vec<Option<[f64; 3]>> = l.corners().iter().map(|p| eye.see(*p)).collect();
        if seen.iter().all(Option::is_none) {
            return;
        }
        if seen.iter().all(Option::is_some) {
            let side = |k: usize| seen.iter().flatten().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| [a.min(p[k]), b.max(p[k])]);
            let ([x0, x1], [y0, y1]) = (side(0), side(1));
            if x1 < 0.0 || y1 < 0.0 || x0 > self.w as f64 || y0 > self.h as f64 {
                return;
            }
        }
        let skins: Vec<Coat<'_>> = (0..d.set.skins.len())
            .map(|k| {
                let s = &d.set.skins[k];
                if let Some(paint) = l.repaint.get(&(k as u16)) {
                    let solid = stuff::solid(*paint);
                    let color = stuff::color(*paint).map(f32::from);
                    return Coat { color, solid, picture: None, cloth: stuff::cloth(*paint), holes: false };
                }
                let picture = s.picture.and_then(|p| d.set.pictures.get(p));
                let by = if picture.is_some() { 1.0 } else { 255.0 };
                let solid = if s.clear == Clear::Glass { s.color[3] } else { 1.0 };
                Coat { color: [0, 1, 2].map(|k| s.color[k] * by), solid, picture, cloth: None, holes: s.clear == Clear::Holes }
            })
            .collect();
        if through && skins.iter().all(|c| c.solid >= 1.0) {
            return;
        }
        let points: Vec<(V3, Option<[f64; 3]>)> = d
            .points
            .iter()
            .map(|p| {
                let p = l.place.to(p.map(f64::from));
                (p, eye.see(p))
            })
            .collect();
        let lamp = lamp(eye);
        let sun = scene.and_then(|s| s.sun);
        let who = (l.part.map_or(0xffff, |p| p as u32 + 1)) << 16;
        for (t, skin) in d.tris.iter().zip(&d.skins) {
            let coat = &skins[usize::from(*skin)];
            if (coat.solid < 1.0) != through {
                continue;
            }
            let c = t.map(|k| k as usize);
            let world = c.map(|k| points[k].0);
            let n = cross(sub(world[1], world[0]), sub(world[2], world[0]));
            let long = super::solid::len(n);
            if long < 1e-12 {
                continue;
            }
            let mut n = mul(n, 1.0 / long);
            let away = if eye.scale.is_some() { dot(n, eye.fore) > 0.0 } else { dot(n, sub(eye.at, world[0])) < 0.0 };
            if away {
                n = mul(n, -1.0);
            }
            let uv = c.map(|k| d.uvs[k]);
            let (shade, lit) = light(sun, lamp, n);
            let skin =
                Lit { coat, n, shade: shade as f32, lit: lit as f32, tint, sun, who: who | u32::from(*skin), drawn: scene.is_some() };
            if let [Some(a), Some(b), Some(e)] = c.map(|k| points[k].1) {
                self.triangle(eye, [a, b, e], world, uv, &skin);
                continue;
            }
            // Part of it is behind the eye.
            let ahead = |p: V3| dot(sub(p, eye.at), eye.fore) - 2.0 * NEAREST;
            let mut left: Vec<(V3, [f32; 2])> = Vec::with_capacity(4);
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (a, b) = (ahead(world[i]), ahead(world[j]));
                if a > 0.0 {
                    left.push((world[i], uv[i]));
                }
                if (a > 0.0) != (b > 0.0) {
                    let k = a / (a - b);
                    let on = |k: usize| uv[i][k] + (uv[j][k] - uv[i][k]) * (a / (a - b)) as f32;
                    left.push((add(world[i], mul(sub(world[j], world[i]), k)), [on(0), on(1)]));
                }
            }
            for i in 1..left.len().saturating_sub(1) {
                let of = [left[0], left[i], left[i + 1]];
                if let [Some(a), Some(b), Some(e)] = of.map(|q| eye.see(q.0)) {
                    self.triangle(eye, [a, b, e], of.map(|q| q.0), of.map(|q| q.1), &skin);
                }
            }
        }
    }

    fn triangle(&mut self, eye: &Eye, s: [[f64; 3]; 3], world: [V3; 3], uv: [[f32; 2]; 3], k: &Lit<'_>) {
        let area = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[2][0] - s[0][0]) * (s[1][1] - s[0][1]);
        let (w, h) = (self.w as f64, self.h as f64);
        let ends = |i: usize| (s[0][i].min(s[1][i]).min(s[2][i]), s[0][i].max(s[1][i]).max(s[2][i]));
        let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
        if area.abs() < 1e-9 || x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h {
            return;
        }
        let from = (y0 - 0.5).ceil().max(0.0) as usize;
        let to = (y1 - 0.5).floor().min(h - 1.0);
        if to < from as f64 {
            return;
        }
        // A value at the three corners, as what it is at the picture's corner and gains by a pixel
        // across and down.
        let over = |v: [f64; 3]| {
            let (a, b) = (v[1] - v[0], v[2] - v[0]);
            let gx = (a * (s[2][1] - s[0][1]) - b * (s[1][1] - s[0][1])) / area;
            let gy = (b * (s[1][0] - s[0][0]) - a * (s[2][0] - s[0][0])) / area;
            [v[0] - gx * s[0][0] - gy * s[0][1], gx, gy]
        };
        let near = over([s[0][2], s[1][2], s[2][2]]);
        // (What is even over the surface is even over the picture once divided by how far it is.)
        let by = |v: [f64; 3]| over(if eye.scale.is_some() { v } else { [v[0] * s[0][2], v[1] * s[1][2], v[2] * s[2][2]] });
        let small = (x1 - x0) * (y1 - y0) < 40.0;
        let pictured = k.coat.picture.filter(|_| k.drawn || k.coat.holes);
        let size = pictured.map_or([1.0; 2], super::detail::Picture::size);
        let (u, v) = if pictured.is_some() {
            (by([0, 1, 2].map(|i| f64::from(uv[i][0]))), by([0, 1, 2].map(|i| f64::from(uv[i][1]))))
        } else {
            ([0.0; 3], [0.0; 3])
        };
        let sun = k.sun.filter(|q| k.drawn && dot(k.n, q.to) > 0.0);
        let at_all = |q: &Sun| {
            let mid = mul(add(world[0], add(world[1], world[2])), 1.0 / 3.0);
            q.reaches(mid, k.n)
        };
        let once = if small { sun.map(at_all) } else { None };
        let placed = (sun.is_some() && !small) || eye.cut.is_some() || k.coat.cloth.is_some();
        let p = if placed { [0, 1, 2].map(|i| by([world[0][i], world[1][i], world[2][i]])) } else { [[0.0; 3]; 3] };
        let frame = Plane::new([0.0; 3], if k.n[2] < 0.0 { mul(k.n, -1.0) } else { k.n });
        let flat = eye.scale.is_some();
        for y in from..=to as usize {
            let yc = y as f64 + 0.5;
            let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                if (s[i][1] > yc) != (s[j][1] > yc) {
                    let x = s[i][0] + (yc - s[i][1]) / (s[j][1] - s[i][1]) * (s[j][0] - s[i][0]);
                    (a, b) = (a.min(x), b.max(x));
                }
            }
            if a > b {
                continue;
            }
            let a = (a - 0.5).ceil().max(0.0) as usize;
            let b = (b - 0.5).ceil().clamp(0.0, w) as usize;
            let value = |g: &[f64; 3], xc: f64| g[0] + g[1] * xc + g[2] * yc;
            let mut covers = 1.0f32;
            for x in a..b.max(a) {
                let xc = x as f64 + 0.5;
                let q = value(&near, xc);
                let i = y * self.w + x;
                if q as f32 <= self.near[i] {
                    continue;
                }
                let far = if flat { 1.0 } else { 1.0 / q };
                if placed && eye.cut.is_some() && !eye.left([0, 1, 2].map(|i| value(&p[i], xc) * far)) {
                    continue;
                }
                let mut c = [k.coat.color[0], k.coat.color[1], k.coat.color[2]];
                if let Some(im) = pictured {
                    let (uu, vv) = (value(&u, xc) * far, value(&v, xc) * far);
                    if x == a || x.is_multiple_of(8) {
                        // How many of the picture's pixels one here covers.
                        let g = if flat { [0.0; 2] } else { [near[1], near[2]] };
                        let along = |i: usize| {
                            let du = (u[i + 1] - uu * g[i]) * far * f64::from(size[0]);
                            let dv = (v[i + 1] - vv * g[i]) * far * f64::from(size[1]);
                            du * du + dv * dv
                        };
                        covers = (along(0) * along(1)).sqrt().sqrt() as f32;
                    }
                    let px = im.at(uu as f32, vv as f32, covers);
                    if k.coat.holes && px[3] < super::detail::Picture::least(covers) {
                        continue;
                    }
                    c = [c[0] * px[0], c[1] * px[1], c[2] * px[2]];
                }
                if !k.drawn {
                    self.near[i] = q as f32;
                    continue;
                }
                let place = if placed { [0, 1, 2].map(|i| value(&p[i], xc) * far) } else { [0.0; 3] };
                if let Some(cloth) = k.coat.cloth {
                    let level = cloth.level((1.0 / eye.grain(place)) as f32);
                    c = cloth.at(level, dot(place, frame.u) as f32, dot(place, frame.v) as f32).map(f32::from);
                }
                if let Some(t) = k.tint {
                    c = [0, 1, 2].map(|i| c[i] * 0.42 + f32::from(t[i]) * 0.58);
                }
                let m = match (once, sun) {
                    (Some(m), _) => m,
                    (None, Some(q)) => q.reaches(place, k.n),
                    (None, None) => f32::from(u8::from(k.sun.is_none())),
                };
                let l = [0.95, 0.99, 1.09].map(|sky| k.shade * sky * (1.0 - m) + k.lit * m);
                let at = &mut self.rgba[i * 4..][..4];
                if k.coat.solid >= 1.0 {
                    for i in 0..3 {
                        at[i] = (c[i] * l[i]).min(255.0) as u8;
                    }
                    at[3] = 255;
                    self.near[i] = q as f32;
                    self.who[i] = k.who;
                } else {
                    let (a, under) = (k.coat.solid, f32::from(at[3]) / 255.0);
                    let all = (a + under * (1.0 - a)).max(1e-3);
                    for i in 0..3 {
                        at[i] = ((c[i] * l[i] * a + f32::from(at[i]) * under * (1.0 - a)) / all).min(255.0) as u8;
                    }
                    at[3] = (all * 255.0) as u8;
                }
            }
        }
    }

    fn face(&mut self, scene: &Scene<'_>, eye: &Eye, id: u32, p: &Plane) {
        let f = &scene.solid.faces[&id];
        let (paint, tint) = (scene.paint)(id, f.paint);
        let n = if eye.faces(p) { p.n } else { mul(p.n, -1.0) };
        let skin = Skin {
            plane: *p,
            n,
            color: stuff::color(paint).map(f32::from),
            // Laid from the model's zero, so that it runs on from face to face.
            cloth: stuff::cloth(paint).map(|c| (c, Plane::new(mul(p.n, dot(p.at, p.n)), if p.n[2] < 0.0 { mul(p.n, -1.0) } else { p.n }))),
            tint,
            solid: stuff::solid(paint),
        };
        let sides = sides(scene.solid, f, eye);
        self.lay(scene, eye, &sides, &skin);
    }

    fn lay(&mut self, scene: &Scene<'_>, eye: &Eye, sides: &[Side], k: &Skin<'_>) {
        let (shade, lit) = light(scene.sun, lamp(eye), k.n);
        let sun = scene.sun.filter(|s| dot(k.n, s.to) > 0.0);
        let place = sun.is_some() || k.cloth.is_some() || eye.cut.is_some();
        let lean = dot(k.n, mul(eye.fore, -1.0)).abs().max(0.12);
        let mut rgba = std::mem::take(&mut self.rgba);
        let w = self.w;
        let whole = k.solid >= 1.0;
        self.fill(eye, sides, &k.plane, |x, y, q| {
            let p = if place { eye.place(x as f64 + 0.5, y as f64 + 0.5, q) } else { [0.0; 3] };
            if !eye.left(p) {
                return false;
            }
            let mut c = match &k.cloth {
                Some((cloth, f)) => {
                    let d = sub(p, f.at);
                    let level = cloth.level((1.0 / eye.grain(p) / lean) as f32);
                    cloth.at(level, dot(d, f.u) as f32, dot(d, f.v) as f32).map(f32::from)
                }
                None => k.color,
            };
            if let Some(t) = k.tint {
                c = [0, 1, 2].map(|i| c[i] * 0.42 + f32::from(t[i]) * 0.58);
            }
            let m = sun.map_or(f32::from(u8::from(scene.sun.is_none())), |s| s.reaches(p, k.n));
            // The sky's light alone is a little blue.
            let l = [0.95, 0.99, 1.09].map(|sky| shade as f32 * sky * (1.0 - m) + lit as f32 * m);
            let at = &mut rgba[(y * w + x) * 4..][..4];
            if whole {
                for i in 0..3 {
                    at[i] = (c[i] * l[i]).min(255.0) as u8;
                }
                at[3] = 255;
            } else {
                let (a, under) = (k.solid, f32::from(at[3]) / 255.0);
                let all = a + under * (1.0 - a);
                for i in 0..3 {
                    at[i] = ((c[i] * l[i] * a + f32::from(at[i]) * under * (1.0 - a)) / all).min(255.0) as u8;
                }
                at[3] = (all * 255.0) as u8;
            }
            whole
        });
        self.rgba = rgba;
    }

    /// The ground's picture, open where the model is dug into it.
    fn ground(&mut self, scene: &Scene<'_>, eye: &Eye, g: &Ground) {
        const UP: V3 = [0.0, 0.0, 1.0];
        let h = g.half;
        // (What came with a ground of its own at the same height hides this one.)
        let low = if scene.looks.is_empty() { 0.0 } else { -0.04 };
        let from = Plane { at: [-h, -h, 0.0], n: UP, u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
        let skin = |plane: Plane| Skin {
            n: if eye.faces(&plane) { plane.n } else { mul(plane.n, -1.0) },
            plane,
            color: [255.0; 3],
            cloth: Some((&g.cloth, from)),
            tint: None,
            solid: 1.0,
        };
        let Some((n, z)) = &g.high else {
            let mut sides = clipped(&[[-h, -h, low], [h, -h, low], [h, h, low], [-h, h, low]], eye);
            for pit in scene.solid.pits() {
                sides.extend(clipped(&pit, eye));
            }
            return self.lay(scene, eye, &sides, &skin(Plane::new([0.0, 0.0, low], UP)));
        };
        let at = |i: usize, j: usize| {
            let k = |v: usize| -h + 2.0 * h * v as f64 / (n - 1) as f64;
            [k(i), k(j), f64::from(z[j * n + i]) + low]
        };
        for j in 0..n - 1 {
            for i in 0..n - 1 {
                for t in [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]] {
                    let plane = Plane::new(t[0], cross(sub(t[1], t[0]), sub(t[2], t[0])));
                    self.lay(scene, eye, &clipped(&t, eye), &skin(plane));
                }
            }
        }
    }

    /// The model's shadow on bare ground.
    fn shade_ground(&mut self, s: &Solid, bounds: Option<[V3; 2]>, eye: &Eye, sun: &Sun) {
        let far = bounds.map_or(50.0, |[lo, hi]| super::solid::dist(lo, hi) / sun.to[2].max(0.05) + super::solid::dist(lo, [0.0; 3]));
        let far = far.min(3000.0);
        let plane = Plane::new([0.0; 3], [0.0, 0.0, 1.0]);
        let mut sides = clipped(&[[-far, -far, 0.0], [far, -far, 0.0], [far, far, 0.0], [-far, far, 0.0]], eye);
        for pit in s.pits() {
            sides.extend(clipped(&pit, eye));
        }
        let mut rgba = std::mem::take(&mut self.rgba);
        let w = self.w;
        self.fill(eye, &sides, &plane, |x, y, q| {
            let p = eye.place(x as f64 + 0.5, y as f64 + 0.5, q);
            let at = &mut rgba[(y * w + x) * 4..][..4];
            let m = if at[3] == 0 { sun.reaches(p, plane.n) } else { 1.0 };
            if m < 1.0 {
                at.copy_from_slice(&[20, 28, 40, (92.0 * (1.0 - m)) as u8]);
            }
            false
        });
        self.rgba = rgba;
    }

    /// Fills what some sides close in, in a plane. `put` is told each pixel nearer than what is
    /// there, and says whether it hides what comes after.
    fn fill(&mut self, eye: &Eye, sides: &[Side], plane: &Plane, mut put: impl FnMut(usize, usize, f64) -> bool) {
        let Some([base, gx, gy]) = eye.slope(plane) else { return };
        let ys = || sides.iter().flatten().map(|p| p[1]);
        let from = (ys().fold(f64::INFINITY, f64::min) - 0.5).ceil().max(0.0) as usize;
        let to = (ys().fold(f64::NEG_INFINITY, f64::max) - 0.5).floor().min(self.h as f64 - 1.0);
        if to < 0.0 {
            return;
        }
        let mut xs: Vec<f64> = Vec::new();
        for y in from..=to as usize {
            let yc = y as f64 + 0.5;
            xs.clear();
            for [a, b] in sides {
                if (a[1] > yc) != (b[1] > yc) {
                    xs.push(a[0] + (yc - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
            xs.sort_by(f64::total_cmp);
            for x in xs.as_chunks::<2>().0 {
                let a = (x[0] - 0.5).ceil().max(0.0) as usize;
                let b = (x[1] - 0.5).ceil().clamp(0.0, self.w as f64) as usize;
                let first = base + gx * (a as f64 + 0.5) + gy * yc;
                for x in a..b.max(a) {
                    let q = first + gx * (x - a) as f64;
                    let i = y * self.w + x;
                    if q as f32 > self.near[i] && put(x, y, q) {
                        self.near[i] = q as f32;
                        if let Some(w) = self.who.get_mut(i) {
                            *w = 0;
                        }
                    }
                }
            }
        }
    }

    /// Whether a place in the picture this near is before all faces about it.
    fn open(&self, eye: &Eye, p: [f64; 3]) -> bool {
        let (x, y) = (p[0].floor() as i64, p[1].floor() as i64);
        let q = (p[2] + eye.slack(p[2])) as f32;
        let mut out = false;
        for (u, v) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (x, y) = (x + u, y + v);
            if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
                out |= self.near[y as usize * self.w + x as usize] <= q;
            } else {
                out |= u == 0 && v == 0;
            }
        }
        out
    }

    /// The parts of a line that no face hides, as places in the picture.
    pub(crate) fn seen(&self, eye: &Eye, a: V3, b: V3) -> Vec<[[f32; 2]; 2]> {
        let Some([a, b]) = eye.line(a, b) else { return Vec::new() };
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (long / 2.5).ceil().clamp(1.0, 1200.0) as usize;
        let at = |t: f64| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
        let flat = |t: f64| [at(t)[0] as f32, at(t)[1] as f32];
        let mut out = Vec::new();
        let mut from: Option<usize> = None;
        for i in 0..=n {
            // (Ends are looked at a little way in: at a corner others hide them.)
            let t = (i as f64 / n as f64).clamp(0.12 / n as f64, 1.0 - 0.12 / n as f64);
            match (self.open(eye, at(t)), from) {
                (true, None) => from = Some(i),
                (false, Some(s)) => {
                    out.push([flat(s as f64 / n as f64), flat((i as f64 - 0.5) / n as f64)]);
                    from = None;
                }
                _ => {}
            }
        }
        if let Some(s) = from {
            out.push([flat(s as f64 / n as f64), flat(1.0)]);
        }
        out
    }
}

impl Solid {
    /// The first face a line of sight meets, and where; not those of `but`.
    pub(crate) fn hit(&self, eye: &Eye, x: f64, y: f64, but: &std::collections::BTreeSet<u32>) -> Option<(u32, V3)> {
        let (o, d) = eye.ray(x, y);
        let mut best: Option<(f64, u32, V3)> = None;
        for id in self.faces.keys().filter(|k| !but.contains(k)) {
            let Some(p) = self.plane(*id) else { continue };
            let s = dot(d, p.n);
            if s.abs() < 1e-9 {
                continue;
            }
            let t = -p.off(o) / s;
            if t > NEAREST && best.is_none_or(|b| t < b.0) {
                let q = add(o, mul(d, t));
                if eye.left(q) && self.covers(*id, &p, q) {
                    best = Some((t, *id, q));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// Whether no face lies between the eye and a place.
    pub(crate) fn clear(&self, eye: &Eye, p: V3) -> bool {
        let Some([x, y, _]) = eye.see(p).filter(|_| eye.left(p)) else { return false };
        let (o, d) = eye.ray(x, y);
        let t = dot(sub(p, o), d);
        self.hit(eye, x, y, &std::collections::BTreeSet::new()).is_none_or(|(_, q)| dot(sub(q, o), d) > t - (t * 1e-3).clamp(2e-3, 0.05))
    }
}

/// The cuts that close: a lone sheet's, such as a pane's, has nothing inside to fill.
fn loops(cuts: &[[V3; 2]]) -> Vec<[V3; 2]> {
    let key = |p: V3| p.map(|v| (v * 500.0).round() as i64);
    let mut left = cuts.to_vec();
    loop {
        let mut at: std::collections::HashMap<[i64; 3], usize> = std::collections::HashMap::new();
        for q in left.iter().flatten() {
            *at.entry(key(*q)).or_default() += 1;
        }
        let n = left.len();
        left.retain(|c| c.iter().all(|q| at[&key(*q)] > 1));
        if left.len() == n {
            return left;
        }
    }
}

/// Where a plane cuts a face.
fn sliced(s: &Solid, f: &super::solid::Face, p: &Plane, n: V3, c: f64) -> Vec<[V3; 2]> {
    let way = cross(p.n, n);
    if super::solid::len(way) < 1e-6 {
        return Vec::new();
    }
    let mut on: Vec<V3> = Vec::new();
    for r in &f.rings {
        let r = s.ring(r);
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            let (da, db) = (dot(n, a) - c, dot(n, b) - c);
            if (da > 0.0) != (db > 0.0) {
                on.push(add(a, mul(sub(b, a), da / (da - db))));
            }
        }
    }
    on.sort_by(|a, b| dot(*a, way).total_cmp(&dot(*b, way)));
    on.as_chunks::<2>().0.iter().filter(|q| super::solid::dist(q[0], q[1]) > NEAR).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_seen_where_its_line_of_sight_runs() {
        for flat in [false, true] {
            let c = Camera { flat, ..Camera::default() };
            let e = c.over(800.0, 600.0);
            let [x, y, _] = e.see([1.0, 2.0, 3.0]).unwrap();
            let p = e.meet(x, y, &Plane::new([0.0, 0.0, 3.0], [0.0, 0.0, 1.0])).unwrap();
            assert!(super::super::solid::dist(p, [1.0, 2.0, 3.0]) < 1e-6, "{p:?}");
            let q = e.along(x, y, [1.0, 2.0, 0.0], [0.0, 0.0, 1.0]).unwrap();
            assert!((q[2] - 3.0).abs() < 1e-6);
            let [x, y, _] = e.see(c.target).unwrap();
            assert!((x - 400.0).abs() < 1e-9 && (y - 300.0).abs() < 1e-9);
        }
    }

    #[test]
    fn what_is_behind_is_hidden() {
        let mut s = Solid::default();
        s.draw_ring(&[[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 8.0, 0.0], [0.0, 8.0, 0.0]]);
        let id = *s.faces.keys().next().unwrap();
        s.push(id, 4.0 * s.plane(id).unwrap().n[2].signum());
        for flat in [false, true] {
            let eye = Camera { flat, ..Camera::default() }.over(400.0, 300.0);
            let shot = Shot::take(
                &Scene { solid: &s, paint: &|_, p| (p, None), ground: None, sun: None, bounds: None, looks: &[], look: &|_| None },
                &eye,
            );
            assert!(shot.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 5000);
            // Of twelve edges three meet at the far corner below, out of sight.
            let seen = s.edges.iter().filter(|e| {
                let (a, b) = (s.p(e.0), s.p(e.1));
                let long: f32 = shot.seen(&eye, a, b).iter().map(|l| (l[0][0] - l[1][0]).hypot(l[0][1] - l[1][1])).sum();
                long > 8.0
            });
            assert_eq!(seen.count(), 9, "{flat}");
            assert!(s.clear(&eye, [0.0, 0.0, 4.0]) && !s.clear(&eye, [0.0, 8.0, 0.0]));
            assert!((s.hit(&eye, 200.0, 150.0, &Default::default()).unwrap().1[2]) > 0.0);
        }
    }
}
