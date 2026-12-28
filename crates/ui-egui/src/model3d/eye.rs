//! Where a model is looked at from, and its picture: faces filled with their depths kept, so what
//! is behind is hidden. Worked out here and not by the graphics card, so it is the same
//! everywhere; the lines over it are drawn sharp by the interface.

use super::solid::{Plane, Solid, V3, add, cross, dot, mul, sub, unit};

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
    size: [f64; 2],
    focal: f64,
    /// Pixels to a metre, without perspective.
    scale: Option<f64>,
    far: f64,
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
        }
    }

    pub(crate) fn turn(&mut self, dx: f64, dy: f64) {
        self.round = (self.round - dx * 0.008).rem_euclid(std::f64::consts::TAU);
        self.above = (self.above + dy * 0.008).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    }

    /// All of a box in view, as near as shows it whole.
    pub(crate) fn fit(&mut self, [lo, hi]: [V3; 2], w: f64, h: f64) {
        self.target = mul(add(lo, hi), 0.5);
        self.far = (super::solid::dist(lo, hi) * 0.3).max(1.0);
        let corners: Vec<V3> = (0..8).map(|c| [0, 1, 2].map(|k| if (c >> k) & 1 == 1 { hi[k] } else { lo[k] })).collect();
        for _ in 0..60 {
            let eye = self.over(w, h);
            let within = |p: &V3| eye.see(*p).is_some_and(|q| (q[0] - w / 2.0).abs() < w * 0.43 && (q[1] - h / 2.0).abs() < h * 0.43);
            if corners.iter().all(within) {
                return;
            }
            self.far *= 1.08;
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

    /// How much nearer than an edge a face must be to hide it.
    fn slack(&self, q: f64) -> f64 {
        if self.scale.is_some() { self.far * 0.001 } else { q * 0.0015 }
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

/// A model's picture: its colours (with none where nothing is), and how near each pixel is.
#[derive(Default)]
pub(crate) struct Shot {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    near: Vec<f32>,
}

impl Shot {
    /// Takes a model's picture; `paint` gives each face its colour, as lit head on.
    pub(crate) fn take(s: &Solid, eye: &Eye, paint: &dyn Fn(u32) -> [u8; 3]) -> Shot {
        let (w, h) = (eye.size[0] as usize, eye.size[1] as usize);
        let mut out = Shot { w, h, rgba: vec![0; w * h * 4], near: vec![NOTHING; w * h] };
        let light = unit(add(mul(eye.fore, -0.55), add([0.35, -0.5, 0.75], mul(eye.right, -0.2))));
        for (id, f) in &s.faces {
            let Some(p) = s.plane(*id) else { continue };
            // Lit the same on both sides, by the one that is seen.
            let n = if dot(p.n, sub(eye.at, p.at)) < 0.0 { mul(p.n, -1.0) } else { p.n };
            let lit = 0.66 + 0.34 * dot(n, light).max(0.0) + 0.04 * n[2];
            let c = paint(*id).map(|v| (f64::from(v) * lit).min(255.0) as u8);
            let rings: Vec<Vec<[f64; 3]>> = f.rings.iter().map(|r| out.clipped(&s.ring(r), eye)).collect();
            out.fill(&rings, c);
        }
        out
    }

    /// A ring in the picture, less what is behind the eye.
    fn clipped(&self, r: &[V3], eye: &Eye) -> Vec<[f64; 3]> {
        let mut out = Vec::with_capacity(r.len() + 2);
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if let Some((p, q)) = eye.before(a, b) {
                out.extend(eye.see(p));
                if q != b {
                    out.extend(eye.see(q));
                }
            }
        }
        out
    }

    fn fill(&mut self, rings: &[Vec<[f64; 3]>], c: [u8; 3]) {
        let Some(r) = rings.first().filter(|r| r.len() > 2) else { return };
        // How nearness runs over the picture: a plane's runs evenly.
        let o = r[0];
        let d = |p: [f64; 3], k: usize| p[k] - o[k];
        let n = (1..r.len() - 1).fold([0.0; 3], |s, i| {
            let (a, b) = ([0, 1, 2].map(|k| d(r[i], k)), [0, 1, 2].map(|k| d(r[i + 1], k)));
            add(s, cross(a, b))
        });
        if n[2].abs() < 1e-6 {
            return;
        }
        let (gx, gy) = (-n[0] / n[2], -n[1] / n[2]);
        let ys = || rings.iter().flatten().map(|p| p[1]);
        let from = (ys().fold(f64::INFINITY, f64::min) - 0.5).ceil().max(0.0) as usize;
        let to = (ys().fold(f64::NEG_INFINITY, f64::max) - 0.5).floor().min(self.h as f64 - 1.0);
        if to < 0.0 {
            return;
        }
        let mut xs: Vec<f64> = Vec::new();
        for y in from..=to as usize {
            let yc = y as f64 + 0.5;
            xs.clear();
            for r in rings {
                let mut a = match r.last() {
                    Some(a) => a,
                    None => continue,
                };
                for b in r {
                    if (a[1] > yc) != (b[1] > yc) {
                        xs.push(a[0] + (yc - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                    a = b;
                }
            }
            xs.sort_by(f64::total_cmp);
            for x in xs.as_chunks::<2>().0 {
                let a = (x[0] - 0.5).ceil().max(0.0) as usize;
                let b = (x[1] - 0.5).ceil().clamp(0.0, self.w as f64) as usize;
                let first = o[2] + gx * (a as f64 + 0.5 - o[0]) + gy * (yc - o[1]);
                for (k, i) in (y * self.w + a..y * self.w + b.max(a)).enumerate() {
                    let q = (first + gx * k as f64) as f32;
                    if q > self.near[i] {
                        self.near[i] = q;
                        self.rgba[i * 4..i * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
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
                if self.covers(*id, &p, q) {
                    best = Some((t, *id, q));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// Whether no face lies between the eye and a place.
    pub(crate) fn clear(&self, eye: &Eye, p: V3) -> bool {
        let Some([x, y, _]) = eye.see(p) else { return false };
        let (o, d) = eye.ray(x, y);
        let t = dot(sub(p, o), d);
        self.hit(eye, x, y, &std::collections::BTreeSet::new()).is_none_or(|(_, q)| dot(sub(q, o), d) > t - (t * 1e-3).clamp(2e-3, 0.05))
    }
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
            let shot = Shot::take(&s, &eye, &|_| [200, 200, 200]);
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
