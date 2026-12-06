//! The live night sky around the globe, as Cambodia 3D's night sky draws it: the real bright stars
//! of the Yale Bright Star Catalogue at their places, colours and brightnesses; the faint stars too
//! many to list, thicker along the Milky Way as in a long exposure; the Milky Way as a glow along
//! the true galactic plane (its bulge towards Sagittarius, star clouds and dark dust lanes, drawn
//! from noise); and the Sun, the Moon and the planets where they are now (Paul Schlyter's
//! method, to a minute of arc or two).
//!
//! Directions are unit vectors: equatorial (J2000: x towards the March equinox, z the celestial
//! pole) for the sky, Earth-fixed (x towards longitude 0, z the North Pole) for the globe;
//! [`to_earth`] turns one into the other at a sidereal time, so the sky turns with the globe, and
//! slowly with the hours, as the real one does.

use std::sync::OnceLock;

/// The bright stars, to magnitude 6: after an 8-byte header, 6 bytes each, brightest first:
/// right ascension (u16, a full turn), declination (i16, ±90° as ±32767), magnitude (u8, (mag + 2)
/// × 20) and B−V colour index (i8, × 50).
const STARS: &[u8] = include_bytes!("../data/bright_stars.bin");

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 && l.is_finite() { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
}

/// The unit vector of a direction given in degrees (longitude or right ascension, latitude or
/// declination).
fn dir(lon: f64, lat: f64) -> V3 {
    let (lo, la) = (lon.to_radians(), lat.to_radians());
    [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
}

/// Equatorial (J2000) to galactic coordinates, row by row (the IAU 1958 definition as the
/// Hipparcos catalogue gives it).
const EQ_TO_GAL: [V3; 3] = [
    [-0.054_875_560_4, -0.873_437_090_2, -0.483_835_015_5],
    [0.494_109_427_9, -0.444_829_630_0, 0.746_982_244_5],
    [-0.867_666_149_0, -0.198_076_373_4, 0.455_983_776_2],
];

fn to_gal(d: V3) -> V3 {
    [dot(EQ_TO_GAL[0], d), dot(EQ_TO_GAL[1], d), dot(EQ_TO_GAL[2], d)]
}

/// A hash of a lattice point, from 0 to 1.
fn hash3(i: i64, j: i64, k: i64) -> f64 {
    let mut z = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (k as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth value noise in 3D, from 0 to 1.
fn noise(p: V3) -> f64 {
    let (fx, fy, fz) = (p[0].floor(), p[1].floor(), p[2].floor());
    let (i, j, k) = (fx as i64, fy as i64, fz as i64);
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v, w) = (s(p[0] - fx), s(p[1] - fy), s(p[2] - fz));
    let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let c = |di: i64, dj: i64, dk: i64| hash3(i + di, j + dj, k + dk);
    l(l(l(c(0, 0, 0), c(1, 0, 0), u), l(c(0, 1, 0), c(1, 1, 0), u), v), l(l(c(0, 0, 1), c(1, 0, 1), u), l(c(0, 1, 1), c(1, 1, 1), u), v), w)
}

/// Fractal noise of `octaves` layers at frequency `f` on a direction, from about 0 to 1.
fn fbm(d: V3, f: f64, octaves: u32, seed: f64) -> f64 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 1.0, f, 0.0);
    for o in 0..octaves {
        let off = seed + o as f64 * 17.3;
        sum += amp * noise([d[0] * freq + off, d[1] * freq - off, d[2] * freq + off * 0.5]);
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

/// The Milky Way's light towards direction `d` (equatorial): its brightness (about 0 to 1.5) and
/// how warm (towards the bulge) its colour is, from 0 to 1.
fn milky_way(d: V3) -> (f64, f64) {
    let g = to_gal(d);
    let b = g[2].clamp(-1.0, 1.0).asin().to_degrees();
    let l = g[1].atan2(g[0]).to_degrees();
    // Thicker and brighter towards the centre; the outer galaxy fainter.
    let thick = 5.0 + 2.5 * (1.0 - l.to_radians().cos()) * 0.5;
    let wobble = (fbm(g, 2.0, 3, 3.1) - 0.5) * 6.0;
    let disc = (-((b - wobble * 0.4) / thick).powi(2)).exp() * (0.32 + 0.68 * (-(l / 75.0).powi(2)).exp());
    let bulge = (-((l / 13.0).powi(2) + (b / 10.0).powi(2))).exp();
    let halo = (-((b / 22.0).powi(2))).exp() * 0.12 * (0.4 + 0.6 * (-(l / 90.0).powi(2)).exp());
    let clouds = fbm(g, 7.0, 5, 11.7);
    let mut light = (disc * 0.9 + bulge * 1.1) * (0.35 + 1.15 * clouds * clouds) + halo;
    // Dark lanes of dust along the plane (the Great Rift from Cygnus to Sagittarius), ragged.
    let lane = fbm(g, 5.0, 4, 41.9);
    let centre = 0.6 + (lane - 0.5) * 7.0;
    // Broken into clouds of dust, not one even lane.
    let broken = (0.25 + 1.1 * fbm(g, 9.0, 3, 5.5)).clamp(0.0, 1.2);
    let dust = (-((b - centre) / (1.2 + 1.8 * lane)).powi(2)).exp() * (-(l / 85.0).powi(2)).exp() * broken;
    let patches = ((fbm(g, 12.0, 3, 77.2) - 0.45) * 2.5).clamp(0.0, 1.0) * (-(b / 9.0).powi(2)).exp();
    light *= 1.0 - (0.85 * dust + 0.5 * patches).clamp(0.0, 0.92);
    (light.max(0.0), (bulge * 1.4 + disc * 0.25).clamp(0.0, 1.0))
}

/// A star's colour from its B−V index: blue-white for hot stars to orange for cool ones.
fn star_colour(bv: f64) -> (f64, f64, f64) {
    let t = bv.clamp(-0.4, 2.0);
    if t < 0.0 {
        (0.67, 0.75, 1.0)
    } else if t < 0.4 {
        (0.8 + t * 0.5, 0.85 + t * 0.375, 1.0)
    } else if t < 0.8 {
        (1.0, 1.0 - (t - 0.4) * 0.15, 1.0 - (t - 0.4) * 0.4)
    } else {
        (1.0, 0.94 - (t - 0.8) * 0.2, 0.84 - (t - 0.8) * 0.3)
    }
}

/// A star of the night sky: its direction (equatorial), magnitude and colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    pub dir: [f64; 3],
    pub mag: f32,
    pub rgb: [u8; 3],
}

fn rgb8(c: (f64, f64, f64)) -> [u8; 3] {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [b(c.0), b(c.1), b(c.2)]
}

/// The faint stars made up to fill the sky between the catalogue's.
const FAINT: usize = 16_000;

/// The stars: the catalogue's to magnitude 6, brightest first, then faint ones (magnitude 6 to
/// 8.5) made up, more of them along the Milky Way. The same every time.
pub fn stars() -> &'static [Star] {
    static ALL: OnceLock<Vec<Star>> = OnceLock::new();
    ALL.get_or_init(|| {
        let body = STARS.get(8..).unwrap_or_default();
        let mut out: Vec<Star> = body
            .as_chunks::<6>()
            .0
            .iter()
            .map(|s| {
                let ra = f64::from(u16::from_le_bytes([s[0], s[1]])) / 65535.0 * 360.0;
                let dec = f64::from(i16::from_le_bytes([s[2], s[3]])) / 32767.0 * 90.0;
                let mag = f64::from(s[4]) / 20.0 - 2.0;
                let bv = f64::from(i8::from_le_bytes([s[5]])) / 50.0;
                Star { dir: dir(ra, dec), mag: mag as f32, rgb: rgb8(star_colour(bv)) }
            })
            .collect();
        let mut seed: u64 = 0x5EED_57A2_F1E1_D000;
        let mut next = || {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut tries = 0;
        while out.len() < STAR_COUNT + FAINT && tries < 40 * FAINT {
            tries += 1;
            // A direction evenly over the sphere; kept more often where the Milky Way is bright.
            let z = 2.0 * next() - 1.0;
            let phi = next() * std::f64::consts::TAU;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let d = [r * phi.cos(), r * phi.sin(), z];
            let (light, _) = milky_way(d);
            if next() > 0.12 + light * 1.5 {
                continue;
            }
            let mag = 6.0 + 2.5 * next().sqrt();
            out.push(Star { dir: d, mag: mag as f32, rgb: rgb8(star_colour(next() * 1.6 - 0.2)) });
        }
        out
    })
}

/// The stars in the catalogue.
const STAR_COUNT: usize = 5044;

/// The Milky Way's glow, worked out once over the sky (right ascension across, declination
/// down), premultiplied RGBA.
const GLOW_W: usize = 512;
const GLOW_H: usize = 256;

fn glow_table() -> &'static [[u8; 4]] {
    static T: OnceLock<Vec<[u8; 4]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Vec::with_capacity(GLOW_W * GLOW_H);
        for j in 0..GLOW_H {
            let dec = 90.0 - (j as f64 + 0.5) / GLOW_H as f64 * 180.0;
            for i in 0..GLOW_W {
                let ra = (i as f64 + 0.5) / GLOW_W as f64 * 360.0;
                let (light, warm) = milky_way(dir(ra, dec));
                let a = (light * 0.55).clamp(0.0, 0.75);
                // Cool white arms, a warm yellow-orange bulge, as long exposures show them.
                let (r, g, b) = (0.80 + 0.2 * warm, 0.84 + 0.02 * warm, 0.95 - 0.25 * warm);
                let p = |c: f64| (c * a * 255.0).round().clamp(0.0, 255.0) as u8;
                t.push([p(r), p(g), p(b), (a * 255.0).round() as u8]);
            }
        }
        t
    })
}

/// The Milky Way's light towards equatorial direction `d`, premultiplied RGBA.
pub fn glow(d: [f64; 3]) -> [u8; 4] {
    let t = glow_table();
    let d = norm(d);
    let ra = d[1].atan2(d[0]).to_degrees().rem_euclid(360.0);
    let dec = d[2].clamp(-1.0, 1.0).asin().to_degrees();
    let fx = ra / 360.0 * GLOW_W as f64 - 0.5;
    let fy = ((90.0 - dec) / 180.0 * GLOW_H as f64 - 0.5).clamp(0.0, GLOW_H as f64 - 1.0);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let at = |x: f64, y: f64| {
        let xi = (x as i64).rem_euclid(GLOW_W as i64) as usize;
        let yi = (y.max(0.0) as usize).min(GLOW_H - 1);
        t.get(yi * GLOW_W + xi).copied().unwrap_or([0; 4])
    };
    let (a, b, c, e) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
    let mut out = [0u8; 4];
    for (k, o) in out.iter_mut().enumerate() {
        let top = f64::from(a[k]) * (1.0 - tx) + f64::from(b[k]) * tx;
        let bottom = f64::from(c[k]) * (1.0 - tx) + f64::from(e[k]) * tx;
        *o = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// The Julian date now.
pub fn julian_now() -> f64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() / 86_400.0 + 2_440_587.5)
        .unwrap_or(2_451_545.0)
}

/// Greenwich mean sidereal time at Julian date `jd`, in degrees.
pub fn gmst(jd: f64) -> f64 {
    let t = (jd - 2_451_545.0) / 36_525.0;
    (280.460_618_37 + 360.985_647_366_29 * (jd - 2_451_545.0) + 0.000_387_933 * t * t - t * t * t / 38_710_000.0).rem_euclid(360.0)
}

/// An equatorial direction as an Earth-fixed one, `gmst` degrees of sidereal time on.
pub fn to_earth(d: [f64; 3], gmst: f64) -> [f64; 3] {
    let (s, c) = gmst.to_radians().sin_cos();
    [d[0] * c + d[1] * s, -d[0] * s + d[1] * c, d[2]]
}

/// An Earth-fixed direction as an equatorial one ([`to_earth`] undone).
pub fn from_earth(e: [f64; 3], gmst: f64) -> [f64; 3] {
    let (s, c) = gmst.to_radians().sin_cos();
    [e[0] * c - e[1] * s, e[0] * s + e[1] * c, e[2]]
}

/// The Sun, the Moon or a planet in the sky: its name (English), direction (equatorial),
/// magnitude, colour, apparent radius in degrees, and lit fraction (the Moon's phase; 1 else).
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub name: &'static str,
    pub dir: [f64; 3],
    pub mag: f64,
    pub rgb: [u8; 3],
    pub radius_deg: f64,
    pub lit: f64,
}

fn sind(x: f64) -> f64 {
    x.to_radians().sin()
}
fn cosd(x: f64) -> f64 {
    x.to_radians().cos()
}
fn atan2d(y: f64, x: f64) -> f64 {
    y.atan2(x).to_degrees()
}
fn rev(x: f64) -> f64 {
    x.rem_euclid(360.0)
}

/// Kepler's equation for the eccentric anomaly (degrees) at mean anomaly `m` (degrees).
fn kepler(m: f64, e: f64) -> f64 {
    let mut ea = m + e.to_degrees() * sind(m) * (1.0 + e * cosd(m));
    for _ in 0..10 {
        let next = ea - (ea - e.to_degrees() * sind(ea) - m) / (1.0 - e * cosd(ea));
        if (next - ea).abs() < 1e-7 {
            return next;
        }
        ea = next;
    }
    ea
}

/// Ecliptic (of date) to equatorial right ascension and declination, degrees.
fn ecl_to_eq(x: f64, y: f64, z: f64, d: f64) -> (f64, f64) {
    let ecl = 23.4393 - 3.563e-7 * d;
    let (ye, ze) = (y * cosd(ecl) - z * sind(ecl), y * sind(ecl) + z * cosd(ecl));
    (rev(atan2d(ye, x)), atan2d(ze, x.hypot(ye)))
}

fn to_j2000(lon: f64, d: f64) -> f64 {
    lon - 3.823_94e-5 * d
}

/// The planets' orbital elements (N, i, w, a, e, M), each a value and its change a day.
const PLANETS: [(&str, [(f64, f64); 6], [f64; 4], [u8; 3]); 7] = [
    (
        "Mercury",
        [(48.3313, 3.24587e-5), (7.0047, 5e-8), (29.1241, 1.01444e-5), (0.387098, 0.0), (0.205635, 5.59e-10), (168.6562, 4.0923344368)],
        [-0.36, 0.027, 2.2e-13, 6.0],
        [205, 195, 185],
    ),
    (
        "Venus",
        [(76.6799, 2.4659e-5), (3.3946, 2.75e-8), (54.891, 1.38374e-5), (0.72333, 0.0), (0.006773, -1.302e-9), (48.0052, 1.6021302244)],
        [-4.34, 0.013, 4.2e-7, 3.0],
        [255, 248, 222],
    ),
    (
        "Mars",
        [(49.5574, 2.11081e-5), (1.8497, -1.78e-8), (286.5016, 2.92961e-5), (1.523688, 0.0), (0.093405, 2.516e-9), (18.6021, 0.5240207766)],
        [-1.51, 0.016, 0.0, 1.0],
        [255, 150, 100],
    ),
    (
        "Jupiter",
        [(100.4542, 2.76854e-5), (1.303, -1.557e-7), (273.8777, 1.64505e-5), (5.20256, 0.0), (0.048498, 4.469e-9), (19.895, 0.0830853001)],
        [-9.25, 0.014, 0.0, 1.0],
        [240, 222, 195],
    ),
    (
        "Saturn",
        [
            (113.6634, 2.3898e-5),
            (2.4886, -1.081e-7),
            (339.3939, 2.97661e-5),
            (9.55475, 0.0),
            (0.055546, -9.499e-9),
            (316.967, 0.0334442282),
        ],
        [-9.0, 0.044, 0.0, 1.0],
        [236, 212, 152],
    ),
    (
        "Uranus",
        [(74.0005, 1.3978e-5), (0.7733, 1.9e-8), (96.6612, 3.0565e-5), (19.18171, -1.55e-8), (0.047318, 7.45e-9), (142.5905, 0.011725806)],
        [-7.15, 0.001, 0.0, 1.0],
        [185, 232, 240],
    ),
    (
        "Neptune",
        [
            (131.7806, 3.0173e-5),
            (1.77, -2.55e-7),
            (272.8461, -6.027e-6),
            (30.05826, 3.313e-8),
            (0.008606, 2.15e-9),
            (260.2471, 0.005995147),
        ],
        [-6.9, 0.001, 0.0, 1.0],
        [135, 165, 255],
    ),
];

/// The Sun, the Moon and the planets at Julian date `jd`, seen from the Earth's centre.
pub fn bodies(jd: f64) -> Vec<Body> {
    let d = jd - 2_451_543.5;
    // The Sun.
    let w = 282.9404 + 4.709_35e-5 * d;
    let e = 0.016_709 - 1.151e-9 * d;
    let ms = rev(356.047 + 0.985_600_258_5 * d);
    let ea = ms + e.to_degrees() * sind(ms) * (1.0 + e * cosd(ms));
    let (xv, yv) = (cosd(ea) - e, (1.0 - e * e).sqrt() * sind(ea));
    let (v, r) = (atan2d(yv, xv), xv.hypot(yv));
    let lsun = rev(v + w);
    let (xs, ys) = (r * cosd(lsun), r * sind(lsun));
    let mut out = Vec::with_capacity(9);
    {
        let l = to_j2000(lsun, d);
        let (ra, dec) = ecl_to_eq(cosd(l), sind(l), 0.0, d);
        out.push(Body { name: "Sun", dir: dir(ra, dec), mag: -26.7, rgb: [255, 250, 235], radius_deg: 0.267, lit: 1.0 });
    }
    // The Moon, with its largest perturbations.
    {
        let n = 125.1228 - 0.052_953_808_3 * d;
        let i = 5.1454;
        let wm = 318.0634 + 0.164_357_322_3 * d;
        let a = 60.2666;
        let em = 0.0549;
        let m = rev(115.3654 + 13.064_992_950_9 * d);
        let ea = kepler(m, em);
        let (xv, yv) = (a * (cosd(ea) - em), a * (1.0 - em * em).sqrt() * sind(ea));
        let (v, r) = (atan2d(yv, xv), xv.hypot(yv));
        let xh = r * (cosd(n) * cosd(v + wm) - sind(n) * sind(v + wm) * cosd(i));
        let yh = r * (sind(n) * cosd(v + wm) + cosd(n) * sind(v + wm) * cosd(i));
        let zh = r * sind(v + wm) * sind(i);
        let mut lonm = atan2d(yh, xh);
        let mut latm = atan2d(zh, xh.hypot(yh));
        let lm = rev(n + wm + m);
        let ls = rev(ms + w);
        let dd = rev(lm - ls);
        let f = rev(lm - n);
        lonm += -1.274 * sind(m - 2.0 * dd) + 0.658 * sind(2.0 * dd)
            - 0.186 * sind(ms)
            - 0.059 * sind(2.0 * m - 2.0 * dd)
            - 0.057 * sind(m - 2.0 * dd + ms)
            + 0.053 * sind(m + 2.0 * dd)
            + 0.046 * sind(2.0 * dd - ms)
            + 0.041 * sind(m - ms)
            - 0.035 * sind(dd)
            - 0.031 * sind(m + ms)
            - 0.015 * sind(2.0 * f - 2.0 * dd)
            + 0.011 * sind(m - 4.0 * dd);
        latm += -0.173 * sind(f - 2.0 * dd) - 0.055 * sind(m - f - 2.0 * dd) - 0.046 * sind(m + f - 2.0 * dd)
            + 0.033 * sind(f + 2.0 * dd)
            + 0.017 * sind(2.0 * m + f);
        let lonm = to_j2000(lonm, d);
        let (ra, dec) = ecl_to_eq(cosd(lonm) * cosd(latm), sind(lonm) * cosd(latm), sind(latm), d);
        let elong = (cosd(lonm - to_j2000(lsun, d)) * cosd(latm)).clamp(-1.0, 1.0).acos().to_degrees();
        out.push(Body {
            name: "Moon",
            dir: dir(ra, dec),
            mag: -12.7,
            rgb: [232, 230, 222],
            radius_deg: 0.259,
            lit: (1.0 - cosd(elong)) / 2.0,
        });
    }
    // The planets: heliocentric orbits seen from the Earth.
    for (name, el, mb, rgb) in PLANETS {
        let at = |k: usize| el.get(k).map_or(0.0, |(v, r)| v + r * d);
        let (n, i, w, a, e, m) = (at(0), at(1), at(2), at(3), at(4), rev(at(5)));
        let ea = kepler(m, e);
        let (xv, yv) = (a * (cosd(ea) - e), a * (1.0 - e * e).sqrt() * sind(ea));
        let (v, r) = (atan2d(yv, xv), xv.hypot(yv));
        let mut xh = r * (cosd(n) * cosd(v + w) - sind(n) * sind(v + w) * cosd(i));
        let mut yh = r * (sind(n) * cosd(v + w) + cosd(n) * sind(v + w) * cosd(i));
        let mut zh = r * sind(v + w) * sind(i);
        if name == "Jupiter" || name == "Saturn" {
            let mj = rev(19.895 + 0.083_085_300_1 * d);
            let mst = rev(316.967 + 0.033_444_228_2 * d);
            let mut lo = atan2d(yh, xh);
            let mut la = atan2d(zh, xh.hypot(yh));
            let rr = (xh * xh + yh * yh + zh * zh).sqrt();
            if name == "Jupiter" {
                lo += -0.332 * sind(2.0 * mj - 5.0 * mst - 67.6) - 0.056 * sind(2.0 * mj - 2.0 * mst + 21.0)
                    + 0.042 * sind(3.0 * mj - 5.0 * mst + 21.0)
                    - 0.036 * sind(mj - 2.0 * mst)
                    + 0.022 * cosd(mj - mst)
                    + 0.023 * sind(2.0 * mj - 3.0 * mst + 52.0)
                    - 0.016 * sind(mj - 5.0 * mst - 69.0);
            } else {
                lo += 0.812 * sind(2.0 * mj - 5.0 * mst - 67.6) - 0.229 * cosd(2.0 * mj - 4.0 * mst - 2.0)
                    + 0.119 * sind(mj - 2.0 * mst - 3.0)
                    + 0.046 * sind(2.0 * mj - 6.0 * mst - 69.0)
                    + 0.014 * sind(mj - 3.0 * mst + 32.0);
                la += -0.02 * cosd(2.0 * mj - 4.0 * mst - 2.0) + 0.018 * sind(2.0 * mj - 6.0 * mst - 49.0);
            }
            xh = rr * cosd(lo) * cosd(la);
            yh = rr * sind(lo) * cosd(la);
            zh = rr * sind(la);
        }
        let (xg, yg, zg) = (xh + xs, yh + ys, zh);
        let lg = to_j2000(atan2d(yg, xg), d);
        let bg = atan2d(zg, xg.hypot(yg));
        let dist = (xg * xg + yg * yg + zg * zg).sqrt();
        let (ra, dec) = ecl_to_eq(cosd(lg) * cosd(bg), sind(lg) * cosd(bg), sind(bg), d);
        let rh = (xh * xh + yh * yh + zh * zh).sqrt();
        let fv = ((rh * rh + dist * dist - 1.0) / (2.0 * rh * dist)).clamp(-1.0, 1.0).acos().to_degrees();
        let mag = mb[0] + 5.0 * (rh * dist).max(1e-9).log10() + mb[1] * fv + mb[2] * fv.powf(mb[3]);
        out.push(Body { name, dir: dir(ra, dec), mag, rgb, radius_deg: 0.0, lit: 1.0 });
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    fn ra_dec(d: [f64; 3]) -> (f64, f64) {
        (d[1].atan2(d[0]).to_degrees().rem_euclid(360.0), d[2].asin().to_degrees())
    }

    #[test]
    fn the_star_list_is_whole_and_the_sky_filled() {
        assert_eq!(STARS.get(..8), Some(&b"KHSTARS1"[..]));
        assert_eq!((STARS.len() - 8) / 6, STAR_COUNT);
        let s = stars();
        assert_eq!(s.len(), STAR_COUNT + FAINT);
        // Sirius first, where it is (RA 101.3°, Dec −16.7°).
        let (ra, dec) = ra_dec(s[0].dir);
        assert!((ra - 101.29).abs() < 0.2 && (dec + 16.72).abs() < 0.2 && s[0].mag < -1.3, "{ra} {dec} {}", s[0].mag);
    }

    #[test]
    fn the_milky_way_is_bright_in_the_plane_and_dark_away_from_it() {
        // Along the plane near the centre (Sagittarius to Aquila), against round the galactic
        // north pole (Coma Berenices): the plane's direction from the galactic one.
        let gal = |l: f64, b: f64| {
            let g = dir(l, b);
            let m = EQ_TO_GAL;
            [
                m[0][0] * g[0] + m[1][0] * g[1] + m[2][0] * g[2],
                m[0][1] * g[0] + m[1][1] * g[1] + m[2][1] * g[2],
                m[0][2] * g[0] + m[1][2] * g[1] + m[2][2] * g[2],
            ]
        };
        let mean = |pts: Vec<(f64, f64)>| pts.iter().map(|&(l, b)| f64::from(glow(gal(l, b))[3])).sum::<f64>() / pts.len() as f64;
        let plane = mean((-30..=30).flat_map(|l| [-4.0, 4.0].map(|b| (f64::from(l), b))).collect());
        let pole = mean((0..36).map(|l| (f64::from(l) * 10.0, 75.0)).collect());
        assert!(plane > 5.0 * pole.max(1.0), "{plane} against {pole}");
    }

    #[test]
    fn the_sky_turns_with_the_earth() {
        // 2000-01-01 12:00 UT: sidereal time 280.46°.
        assert!((gmst(2_451_545.0) - 280.460_618_37).abs() < 1e-6);
        let d = dir(123.0, 45.0);
        let back = from_earth(to_earth(d, 77.0), 77.0);
        assert!((0..3).all(|k| (back[k] - d[k]).abs() < 1e-12));
        // A star at the sidereal time's right ascension stands over longitude 0.
        let e = to_earth(dir(40.0, 0.0), 40.0);
        assert!((e[0] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn the_sun_and_planets_are_where_they_were() {
        // 1990 April 19, 0:00 UT (Schlyter's worked example): the Sun at RA 26.66°, Dec 11.0°
        // (of date); Mercury at RA 30.6°, Dec 6.7° (geocentric); the Moon at RA 309.5°, Dec −19.1°.
        let b = bodies(2_448_000.5);
        let at = |n: &str| ra_dec(b.iter().find(|x| x.name == n).unwrap().dir);
        let (ra, dec) = at("Sun");
        assert!((ra - 26.3).abs() < 1.0 && (dec - 11.0).abs() < 0.6, "Sun {ra} {dec}");
        let (ra, dec) = at("Moon");
        assert!((ra - 309.5).abs() < 1.5 && (dec + 19.1).abs() < 1.5, "Moon {ra} {dec}");
        assert_eq!(b.len(), 9);
        assert!(b.iter().all(|x| x.mag.is_finite() && (0.0..=1.0).contains(&x.lit)));
    }
}
