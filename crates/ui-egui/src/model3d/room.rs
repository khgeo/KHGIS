//! The Hologram Room: the model on a table in a room high over a city at dusk, one side of it as
//! it is and the other as light. It is only another way of looking: the room is made to the
//! model's size around it, so what is built in it keeps its own metres.

use super::eye::{Eye, Ground, Shot};
use super::model::World;
use super::solid::{V3, add, dot, mul, sub};

type Rgb = [f32; 3];

const CYAN: Rgb = [126.0, 234.0, 242.0];
/// How far the table's rim is beyond what stands on it, and how high the table is, in the room's
/// own metres (a tenth of the table's longer side).
const RIM: f64 = 0.45;
const TABLE: f64 = 1.35;
const SPARKS: u32 = 900;

/// The room, in the model's metres.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    /// What the table shows, from its south-west corner to its north-east.
    lo: [f64; 2],
    hi: [f64; 2],
    /// How high the table's top is, and the highest thing on it.
    top: f64,
    peak: f64,
    /// A metre of the room.
    unit: f64,
    /// The room's floor and ceiling, and half of its width each way.
    floor: f64,
    ceiling: f64,
    half: f64,
    /// East of this all is light.
    from: f64,
    /// How deep things go below the table's top.
    deep: f64,
    /// Its ground isn't level.
    hills: bool,
}

/// The step a length is rounded by, so that the table doesn't change with each push and pull.
fn step(v: f64) -> f64 {
    let ten = 10f64.powf(v.max(1e-3).log10().floor());
    if v / ten < 2.0 { ten * 0.2 } else { ten * 0.5 }
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

fn glow(c: Rgb, by: Rgb, k: f32) -> Rgb {
    [0, 1, 2].map(|i| c[i] + by[i] * k)
}

/// A number from 0 to 1 that is always the same for the same two.
fn dice(a: i64, b: i64) -> f32 {
    let mut h = (a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (b as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h = (h ^ (h >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    ((h ^ (h >> 32)) & 0xffff) as f32 / 65535.0
}

/// How much of a pixel a band this wide covers, so far from its middle.
fn band(off: f64, half: f64, pixel: f64) -> f32 {
    ((half - off.abs()) / pixel.max(1e-9) + 0.5).clamp(0.0, 1.0) as f32
}

fn smooth(a: f64, b: f64, v: f64) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

/// The colour of light at a height, from the lowest (0) to the highest (1).
fn hue(h: f64) -> Rgb {
    mix(mix([40.0, 196.0, 240.0], [104.0, 122.0, 255.0], smooth(0.0, 0.5, h)), [255.0, 150.0, 86.0], smooth(0.5, 1.05, h))
}

/// The city at dusk, which way one looks: how far round, and how far above level.
pub(crate) fn city(d: V3, pixel: f64) -> Rgb {
    let flat = d[0].hypot(d[1]).max(1e-9);
    let (round, rise) = (d[1].atan2(d[0]), d[2] / flat);
    let mut c = mix([240.0, 178.0, 130.0], [72.0, 124.0, 142.0], smooth(-0.02, 0.32, rise));
    c = mix(c, [18.0, 52.0, 72.0], smooth(0.25, 1.1, rise));
    if rise < 0.0 {
        c = mix(c, [26.0, 58.0, 72.0], smooth(0.0, -0.35, rise));
    }
    // Two rows of towers, the farther paler.
    for (row, wide, low, tall, paint, haze) in
        [(1i64, 0.052, -0.16, 0.27, [74.0, 116.0, 130.0], 0.6f32), (2, 0.083, -0.42, 0.42, [30.0, 64.0, 79.0], 0.0)]
    {
        let n = (round / wide).floor();
        let of = n as i64 * 7 + row;
        let across = (round / wide - n) * wide;
        let (gap, high) = (f64::from(dice(of, 3)) * 0.3 * wide, low + tall * f64::from(dice(of, 5)).powi(2) + 0.03);
        if across < gap || rise > high || rise < -0.9 {
            continue;
        }
        c = mix(paint, [150.0, 150.0, 140.0], haze * 0.4 * smooth(-0.1, 0.1, rise));
        let (sx, sy) = (0.0072, 0.0105);
        let (i, j) = ((across / sx).floor(), (rise / sy).floor());
        let (x, y) = (across / sx - i, rise / sy - j);
        let lit = dice(of * 97 + i as i64, j as i64);
        let far = smooth(sx * 0.7, sx * 0.25, pixel);
        if x > 0.25 && y > 0.4 && across + sx < wide {
            let light = if lit > 0.8 { [255.0, 214.0, 150.0] } else { [64.0, 116.0, 132.0] };
            c = mix(c, light, if lit > 0.8 { 0.62 } else { 0.3 } * far);
        } else if far < 0.5 {
            c = mix(c, [90.0, 112.0, 112.0], 0.12);
        }
    }
    // (The streets far below are in haze.)
    mix(c, [44.0, 84.0, 98.0], 0.75 * smooth(-0.12, -0.55, rise))
}

impl Room {
    pub(crate) fn of(world: &World, ground: Option<&Ground>, light: f32) -> Room {
        let mut b = world.bounds();
        let mut base: f64 = b.map_or(0.0, |b| b[0][2].max(0.0));
        if let Some(g) = ground {
            let (mut low, mut high) = (0.0, 0.0);
            if let Some((_, z)) = &g.high {
                (low, high) = z.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(f64::from(*z)), b.max(f64::from(*z))));
            }
            base = low;
            // As much of the ground as the model is on, and some about it; all of it under none, and of hills.
            let on = b.filter(|_| g.high.is_none()).map(|[lo, hi]| {
                let long = (hi[0] - lo[0]).max(hi[1] - lo[1]);
                let more = (long * 0.06).max(long.min(30.0));
                let cut = |v: f64| v.clamp(-g.half, g.half);
                [[cut(lo[0] - more), cut(lo[1] - more)], [cut(hi[0] + more), cut(hi[1] + more)]]
            });
            let [lo, hi] = on.filter(|[lo, hi]| lo[0] < hi[0] && lo[1] < hi[1]).unwrap_or([[-g.half; 2], [g.half; 2]]);
            let [z0, z1] = b.map_or([low, high], |b| [b[0][2].min(low), b[1][2].max(high)]);
            b = Some([[lo[0], lo[1], z0], [hi[0], hi[1], z1]]);
        }
        let [lo, hi] = b.unwrap_or([[0.0; 3], [12.0, 9.0, 3.0]]);
        let long = (hi[0] - lo[0]).max(hi[1] - lo[1]).max((hi[2] - base) * 0.6).max(1.0);
        // (A ground is the table's own; else there is room about what stands on it.)
        let s = step(long);
        let round = |v: f64, up: bool| {
            if ground.is_some() {
                v
            } else if up {
                ((v + s * 0.4) / s).ceil() * s
            } else {
                ((v - s * 0.4) / s).floor() * s
            }
        };
        let (mut a, mut c) = ([round(lo[0], false), round(lo[1], false)], [round(hi[0], true), round(hi[1], true)]);
        // Not a plank: at least half as deep as it is wide.
        let long = (c[0] - a[0]).max(c[1] - a[1]).max(long);
        for k in 0..2 {
            let more = (long * 0.5 - (c[k] - a[k])).max(0.0) / 2.0;
            (a[k], c[k]) = (a[k] - more, c[k] + more);
        }
        let unit = long / 10.0;
        let deep = (base - lo[2]).max(0.0);
        let floor = base - (TABLE * unit).max(deep + 0.4 * unit);
        let peak = hi[2].max(base + 0.02 * unit);
        let ceiling = (floor + 6.4 * unit).max(peak + 1.5 * unit);
        Room {
            lo: a,
            hi: c,
            top: base,
            peak,
            unit,
            floor,
            ceiling,
            half: 13.0 * unit,
            from: a[0] - 0.05 * long + (1.0 - f64::from(light)) * (c[0] - a[0] + 0.1 * long),
            deep,
            hills: ground.is_some_and(|g| g.high.is_some()),
        }
    }

    /// A room about a square table so far from its middle to its sides, with all of what is on it
    /// as it is, up to a height.
    pub(crate) fn about(half: f64, peak: f64) -> Room {
        let unit = half / 5.0;
        let floor = -TABLE * unit;
        Room {
            lo: [-half; 2],
            hi: [half; 2],
            top: 0.0,
            peak,
            unit,
            floor,
            ceiling: (floor + 6.4 * unit).max(peak + 1.5 * unit),
            half: 13.0 * unit,
            from: f64::INFINITY,
            deep: 0.0,
            hills: false,
        }
    }

    fn mid(&self) -> [f64; 2] {
        [0, 1].map(|k| f64::midpoint(self.lo[k], self.hi[k]))
    }

    /// The box that is to be in view when all is shown.
    pub(crate) fn shown(&self) -> [V3; 2] {
        let m = 0.3 * self.unit;
        [
            [self.lo[0] - m, self.lo[1] - m, self.top - 0.5 * self.unit],
            [self.hi[0] + m, self.hi[1] + m, self.peak.max(self.top + 1.6 * self.unit)],
        ]
    }

    /// How far a place is past where things turn into light.
    fn past(&self, p: V3) -> f64 {
        let k = (p[1] - self.lo[1]) / self.unit;
        p[0] - self.from - self.unit * (0.2 * (k * 1.7).sin() + 0.09 * (k * 5.3 + 1.0).sin())
    }

    pub(crate) fn light(&self, p: V3) -> bool {
        self.past(p) > 0.0
    }

    /// The edges of the glass over the table.
    pub(crate) fn glass(&self) -> [V3; 2] {
        let m = 0.16 * self.unit;
        [
            [self.lo[0] - m, self.lo[1] - m, self.top],
            [self.hi[0] + m, self.hi[1] + m, self.top + (2.4 * self.unit).max(self.peak - self.top + 0.4 * self.unit)],
        ]
    }

    /// How far outside a box around the table a place is, seen from above (within: less than 0).
    fn off(&self, x: f64, y: f64, more: f64) -> f64 {
        let [cx, cy] = self.mid();
        let (dx, dy) = ((x - cx).abs() - (self.hi[0] - cx) - more, (y - cy).abs() - (self.hi[1] - cy) - more);
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)
    }

    /// Where a line goes into a box and out of it.
    fn through(o: V3, d: V3, lo: V3, hi: V3) -> Option<(f64, usize, f64, usize)> {
        let (mut a, mut b, mut ka, mut kb) = (f64::NEG_INFINITY, f64::INFINITY, 0, 0);
        for k in 0..3 {
            if d[k].abs() < 1e-12 {
                if o[k] < lo[k] || o[k] > hi[k] {
                    return None;
                }
                continue;
            }
            let (s, e) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
            if s.min(e) > a {
                (a, ka) = (s.min(e), k);
            }
            if s.max(e) < b {
                (b, kb) = (s.max(e), k);
            }
        }
        (a < b && b > 0.0).then_some((a, ka, b, kb))
    }

    /// The table along a line of sight: how far, and its colour.
    fn table(&self, o: V3, d: V3, pixel: &dyn Fn(f64) -> f64) -> Option<(f64, Rgb)> {
        let u = self.unit;
        let slab = |more: f64, lo: f64, hi: f64| {
            Room::through(o, d, [self.lo[0] - more, self.lo[1] - more, lo], [self.hi[0] + more, self.hi[1] + more, hi])
                .filter(|t| t.0 > 0.0)
        };
        let mut best: Option<(f64, Rgb)> = None;
        let mut put = |t: f64, c: Rgb| {
            if best.is_none_or(|b| t < b.0) {
                best = Some((t, c));
            }
        };
        if let Some((t, k, ..)) = slab(RIM * u, self.top - 0.2 * u, self.top) {
            let p = add(o, mul(d, t));
            if k == 2 && d[2] < 0.0 {
                let off = self.off(p[0], p[1], 0.0);
                if off > 0.0 {
                    let mut c = [150.0, 172.0, 180.0];
                    c = mix(c, CYAN, band(off - 0.12 * u, 0.035 * u, pixel(t)));
                    put(t, glow(c, CYAN, 0.35 * (-(off - 0.12 * u).abs() / (0.12 * u)).exp() as f32));
                } else {
                    // Within the rim: down to what the model stands on.
                    let low = self.top - self.deep - 0.004 * u;
                    let t = (low - o[2]) / d[2];
                    let p = add(o, mul(d, t));
                    let mut c = [9.0, 34.0, 44.0];
                    if self.off(p[0], p[1], 0.0) <= 0.0 && self.deep < 0.01 * u {
                        let g = step((self.hi[0] - self.lo[0]).max(self.hi[1] - self.lo[1]));
                        let near = |v: f64| (v / g - (v / g).round()).abs() * g;
                        c = mix(c, [40.0, 132.0, 148.0], band(near(p[0]).min(near(p[1])), 0.006 * u, pixel(t)) * 0.8);
                    }
                    put(t, c);
                }
            } else if k != 2 {
                put(t, [104.0, 124.0, 132.0]);
            } else {
                put(t, [22.0, 40.0, 48.0]);
            }
        }
        if let Some((t, ..)) = slab(-0.35 * u, self.floor, self.top - 0.2 * u) {
            let z = o[2] + d[2] * t;
            put(t, mix([8.0, 24.0, 31.0], CYAN, band(z - self.floor - 0.06 * u, 0.02 * u, pixel(t))));
        }
        best
    }

    /// What is seen past the model, along a line of sight: how far, and its colour.
    pub(crate) fn seen(&self, o: V3, d: V3, pixel: &dyn Fn(f64) -> f64) -> (f64, Rgb) {
        if let Some(t) = self.table(o, d, pixel) {
            return t;
        }
        let u = self.unit;
        let [cx, cy] = self.mid();
        let h = self.half;
        let Some((_, _, t, k)) = Room::through(o, d, [cx - h, cy - h, self.floor], [cx + h, cy + h, self.ceiling]) else {
            return (f64::INFINITY, mix(city(d, pixel(1.0)), [40.0, 84.0, 98.0], 0.16));
        };
        let p = add(o, mul(d, t));
        let px = pixel(t);
        if k == 2 && d[2] < 0.0 {
            // The floor: tiles, and the light of the table on it.
            let near = |v: f64| (v / 1.5 / u - (v / 1.5 / u).round()).abs() * 1.5 * u;
            let off = self.off(p[0], p[1], RIM * u);
            let mut c = [70.0, 96.0, 105.0];
            let along = near(p[0] - cx).min(near(p[1] - cy));
            // (Seen nearly level, its lines run together.)
            c = mix(c, [46.0, 68.0, 77.0], band(along, 0.014 * u, px) * smooth(0.7 * u, 0.1 * u, px));
            let wall = (h - (p[0] - cx).abs()).min(h - (p[1] - cy).abs());
            c = mix(c, [44.0, 68.0, 78.0], 0.7 * smooth(5.0 * u, 0.0, wall));
            if off < 0.0 {
                return (t, mix(c, [10.0, 24.0, 30.0], 0.8));
            }
            return (t, glow(c, [54.0, 116.0, 124.0], 0.75 * (-off / (1.9 * u)).exp() as f32));
        }
        if k == 2 {
            // The ceiling, and the loop of light in it.
            let (dx, dy, r) = ((p[0] - cx).abs() - 4.6 * u, (p[1] - cy).abs() - 2.6 * u, 0.9 * u);
            let loop_ = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r).abs();
            let c = glow([24.0, 44.0, 53.0], [150.0, 200.0, 205.0], 0.45 * (-loop_ / (0.4 * u)).exp() as f32);
            return (t, mix(c, [234.0, 252.0, 255.0], band(loop_, 0.07 * u, px)));
        }
        // The windows, and what is beyond them.
        let side = if k == 0 { p[1] - cy } else { p[0] - cx };
        let post = (side / 3.25 / u - (side / 3.25 / u).round()).abs() * 3.25 * u;
        let mut c = mix(city(d, pixel(1.0)), [40.0, 84.0, 98.0], 0.16);
        let low = p[2] - self.floor;
        let frame = band(post, 0.06 * u, px).max(band(low, 0.12 * u, px)).max(band(low - 0.55 * u, 0.035 * u, px));
        c = mix(c, [24.0, 46.0, 55.0], frame);
        (t, mix(c, CYAN, 0.8 * band(low - 0.15 * u, 0.02 * u, px)))
    }

    /// A pixel of the model, as it is or as light.
    fn turned(&self, c: Rgb, p: V3, px: f64, ground: bool) -> Rgb {
        let u = self.unit;
        let past = self.past(p);
        let rim = (-past.abs() / (0.1 * u)).exp() as f32;
        if past < 0.0 {
            return glow(c, [70.0, 214.0, 236.0], rim * 0.9);
        }
        let lum = (c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11) / 255.0;
        let tall = (self.peak - self.top).max(0.2 * u);
        let at = (p[2] - self.top) / tall;
        let out = if ground && at > 0.0 && tall > 0.5 * u && self.hills {
            // Hills by their height, with a line of light at each so many metres.
            let gap = (tall / 26.0).max(px * 5.0);
            let near = (p[2] / gap - (p[2] / gap).round()).abs() * gap;
            let line = smooth(gap * 0.2, 0.0, near);
            mul_rgb(hue(at), 0.24 + 0.5 * lum + 0.55 * line)
        } else if ground {
            let g = u * 0.5;
            let near = |v: f64| (v / g - (v / g).round()).abs() * g;
            let line = band(near(p[0]).min(near(p[1])), 0.004 * u, px) * smooth(0.25 * g, 0.05 * g, px);
            mix([8.0, 40.0, 54.0], [70.0, 206.0, 224.0], lum * 0.85 + line * 0.3)
        } else {
            // Lines of light, one above the other, never finer than can be seen.
            let gap = (tall / 46.0).max(px * 3.2);
            let s = ((p[2] - self.top) / gap).rem_euclid(1.0);
            let on = smooth(0.12, 0.34, (s - 0.5).abs());
            let c = hue(at * (0.55 + 0.45 * (tall / (3.0 * u)).min(1.0)));
            mul_rgb(c, (0.42 + 0.7 * on) * (0.62 + 0.72 * lum))
        };
        glow(out, [90.0, 230.0, 240.0], rim)
    }

    /// Puts the room about a model's picture, and turns what is past the line into light.
    pub(crate) fn dress(&self, shot: &mut Shot, eye: &Eye, ground: Option<&Ground>) {
        let (w, h) = (shot.w, shot.h);
        let flat = eye.flat();
        // A pixel's size so far along a line of sight.
        let grain = 1.0 / eye.grain(add(eye.at, eye.fore));
        let pixel = |t: f64| if flat { grain } else { grain * t };
        let [ga, gb] = self.glass();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let a = shot.rgba[i * 4 + 3];
                let (xc, yc) = (x as f64 + 0.5, y as f64 + 0.5);
                let (o, d) = eye.ray(xc, yc);
                let own: Rgb = [0, 1, 2].map(|k| f32::from(shot.rgba[i * 4 + k]));
                let mut far = f64::INFINITY;
                let mut c = own;
                let mut a = a;
                let mut place = shot.place(eye, x, y);
                let on_ground = shot.is_land(x, y);
                // The ground is only on the table.
                let off = |p: V3| self.off(p[0], p[1], 0.0) > 0.0;
                let gone = |p: V3| (off(p) || ground.is_some_and(|g| g.is_bare(p[0], p[1]))) && on_ground;
                // (And so are the shadows on it.)
                let shade = |z: f64| add(o, mul(d, z));
                if place.map_or(a > 0 && a < 255 && (d[2] >= 0.0 || off(shade(-o[2] / d[2]))), gone) {
                    shot.nothing(x, y);
                    (place, a) = (None, 0);
                }
                if let Some(p) = place {
                    far = dot(sub(p, o), d);
                    c = self.turned(own, p, pixel(far), on_ground);
                }
                // (What the model stands on, or stands below, can hide it.)
                if a < 255 || place.is_some_and(|p| p[2] < self.top - 0.002 * self.unit) {
                    let (t, back) = self.seen(o, d, &pixel);
                    if place.is_none() || t < far - 1e-6 * far.abs() {
                        let k = if place.is_none() { f32::from(a) / 255.0 } else { 0.0 };
                        (c, far) = (mix(back, own, k), t);
                        // (A little past it, for what lies on it.)
                        if t.is_finite() {
                            shot.hide(eye, x, y, add(o, mul(d, t + 0.002 * self.unit)));
                        }
                    } else if a < 255 {
                        c = mix(back, c, f32::from(a) / 255.0);
                    }
                }
                // The glass over the table glows where it stands.
                if let Some((s, ks, e, ke)) = Room::through(o, d, ga, gb) {
                    for (t, k) in [(s, ks), (e, ke)] {
                        if k != 2 && t > 0.0 && t < far * (1.0 + 1e-6) {
                            let up = (o[2] + d[2] * t - self.top) / self.unit;
                            c = glow(c, [60.0, 170.0, 184.0], 0.42 * (-up / 0.42).exp() as f32 + 0.03);
                        }
                    }
                }
                for k in 0..3 {
                    shot.rgba[i * 4 + k] = c[k].clamp(0.0, 255.0) as u8;
                }
                shot.rgba[i * 4 + 3] = 255;
            }
        }
    }

    /// The sparks over what is light at a time: where each is, how large, and its colour.
    pub(crate) fn sparks(&self, time: f64) -> impl Iterator<Item = (V3, f32, [u8; 4])> {
        let tall = (self.peak - self.top).clamp(0.5 * self.unit, 2.0 * self.unit);
        let me = *self;
        (0..SPARKS).filter_map(move |k| {
            let k = i64::from(k);
            let at = |s: i64| f64::from(dice(k, s));
            let up = (time * (0.03 + 0.05 * at(4)) + at(3)).rem_euclid(1.0);
            let p = [
                me.lo[0] + (me.hi[0] - me.lo[0]) * at(1),
                me.lo[1] + (me.hi[1] - me.lo[1]) * at(2),
                me.top + tall * (0.04 + 0.9 * up * (0.35 + 0.65 * at(5))),
            ];
            let c = hue(up * 0.8);
            let fade = ((1.0 - up) * up.min(0.1) * 10.0) as f32;
            me.light(p).then(|| (p, 0.6 + 1.1 * at(6) as f32, [c[0] as u8, c[1] as u8, c[2] as u8, (210.0 * fade) as u8]))
        })
    }
}

fn mul_rgb(c: Rgb, k: f32) -> Rgb {
    c.map(|v| v * k)
}
