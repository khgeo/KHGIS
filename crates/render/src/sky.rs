//! The night sky around the globe: the real bright stars of the Yale Bright Star Catalogue at
//! their places, colours and brightnesses, the Milky Way as a glow along the true galactic plane
//! (its bright bulge towards Sagittarius, star clouds and dark dust lanes, drawn from noise), and
//! the faint stars too many to list, thicker along the Milky Way as in a long-exposure photograph.
//!
//! The view looks at one fixed part of the sky (the Milky Way from Aquila to Scorpius), so the
//! stars stay put while the globe turns, as the tiled starfield did before.

use tiny_skia::{Color, FillRule, GradientStop, Paint, PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, SpreadMode, Transform};

/// The bright stars, to magnitude 6: after an 8-byte header, 6 bytes each, brightest first:
/// right ascension (u16, a full turn), declination (i16, ±90° as ±32767), magnitude (u8, (mag + 2)
/// × 20) and B−V colour index (i8, × 50).
const STARS: &[u8] = include_bytes!("../data/bright_stars.bin");

/// The angle across the view's diagonal, in degrees.
const FIELD_DEG: f64 = 110.0;

/// The largest sky drawn, in pixels a side.
const MAX_SIDE: u32 = 8192;

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
}

fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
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

fn from_gal(g: V3) -> V3 {
    let m = EQ_TO_GAL;
    [
        m[0][0] * g[0] + m[1][0] * g[1] + m[2][0] * g[2],
        m[0][1] * g[0] + m[1][1] * g[1] + m[2][1] * g[2],
        m[0][2] * g[0] + m[1][2] * g[1] + m[2][2] * g[2],
    ]
}

/// How the view looks at the sky: its forward, right and up directions (equatorial), and the
/// stereographic scale in pixels.
struct Camera {
    f: V3,
    r: V3,
    u: V3,
    k: f64,
    cx: f64,
    cy: f64,
}

impl Camera {
    fn new(w: f64, h: f64) -> Camera {
        // Centred on galactic longitude 35°, a little south of the plane: the bulge sits off to
        // one side of the globe, the plane runs across the view at a slant.
        let f = from_gal(dir(35.0, -4.0));
        let pole = from_gal([0.0, 0.0, 1.0]);
        let up = norm(add(pole, f, -dot(pole, f)));
        // Seen from inside the sphere of the sky: east to the left of north.
        let right = norm(cross(f, up));
        let roll = 32f64.to_radians();
        let (s, c) = roll.sin_cos();
        let r = norm(add([right[0] * c, right[1] * c, right[2] * c], up, s));
        let u = norm(add([up[0] * c, up[1] * c, up[2] * c], right, -s));
        let half_diag = 0.5 * w.hypot(h);
        let k = half_diag / (2.0 * (FIELD_DEG / 4.0).to_radians().tan());
        Camera { f, r, u, k, cx: w / 2.0, cy: h / 2.0 }
    }

    /// Where direction `d` falls in the view, in pixels; none behind.
    fn forward(&self, d: V3) -> Option<(f64, f64)> {
        let z = dot(d, self.f);
        if z < -0.3 {
            return None;
        }
        let s = 2.0 / (1.0 + z);
        Some((self.cx + self.k * s * dot(d, self.r), self.cy - self.k * s * dot(d, self.u)))
    }

    /// The direction at pixel `(x, y)`.
    fn inverse(&self, x: f64, y: f64) -> V3 {
        let (sx, sy) = ((x - self.cx) / self.k, (self.cy - y) / self.k);
        let rho2 = sx * sx + sy * sy;
        let z = (4.0 - rho2) / (4.0 + rho2);
        let t = (1.0 + z) / 2.0;
        add(add([self.f[0] * z, self.f[1] * z, self.f[2] * z], self.r, sx * t), self.u, sy * t)
    }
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

/// Adds light of colour `c` and strength `a` (0 to 1) to the pixel at `(x, y)`.
fn add_light(data: &mut [u8], w: usize, h: usize, x: i64, y: i64, c: (f64, f64, f64), a: f64) {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h || a <= 0.0 {
        return;
    }
    let i = (y as usize * w + x as usize) * 4;
    let Some(px) = data.get_mut(i..i + 4) else { return };
    // Premultiplied: light added in the colour, the cover combined.
    let cover = f64::from(px[3]) / 255.0;
    let na = cover + a * (1.0 - cover);
    for (ch, v) in px.iter_mut().take(3).zip([c.0, c.1, c.2]) {
        *ch = (f64::from(*ch) + 255.0 * v * a).min(255.0 * na).round().clamp(0.0, 255.0) as u8;
    }
    px[3] = (255.0 * na).round().clamp(0.0, 255.0) as u8;
}

/// The night sky for a view `w` × `h` pixels at `ppp` pixels per point: transparent where it is
/// dark, to be drawn over the space colour. The same view size gives the same sky every time.
pub fn sky(w: u32, h: u32, ppp: f32) -> Option<Pixmap> {
    let ppp = f64::from(if ppp.is_finite() { ppp.clamp(0.25, 4.0) } else { 1.0 });
    let (w, h) = (w.clamp(1, MAX_SIDE), h.clamp(1, MAX_SIDE));
    let mut pm = Pixmap::new(w, h)?;
    let cam = Camera::new(f64::from(w), f64::from(h));

    // The Milky Way, worked out on a coarse grid (it has no sharp edges) and drawn up smoothly.
    let step = (4.0 * ppp).round().max(2.0);
    let (gw, gh) = ((f64::from(w) / step).ceil() as u32 + 1, (f64::from(h) / step).ceil() as u32 + 1);
    let mut glow = Pixmap::new(gw, gh)?;
    {
        let data = glow.data_mut();
        for gy in 0..gh {
            for gx in 0..gw {
                let d = cam.inverse(f64::from(gx) * step, f64::from(gy) * step);
                let (light, warm) = milky_way(d);
                let a = (light * 0.55).clamp(0.0, 0.75);
                // Cool white arms, a warm yellow-orange bulge, as long exposures show them.
                let (r, g, b) = (0.80 + 0.2 * warm, 0.84 + 0.02 * warm, 0.95 - 0.25 * warm);
                let i = ((gy * gw + gx) * 4) as usize;
                if let Some(px) = data.get_mut(i..i + 4) {
                    let a8 = (a * 255.0).round();
                    px[0] = (r * a8).round() as u8;
                    px[1] = (g * a8).round() as u8;
                    px[2] = (b * a8).round() as u8;
                    px[3] = a8 as u8;
                }
            }
        }
    }
    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..PixmapPaint::default() };
    pm.draw_pixmap(0, 0, glow.as_ref(), &paint, Transform::from_scale(step as f32, step as f32), None);

    // The faint stars, too many to list: more of them where the Milky Way is bright.
    let mut seed: u64 = 0x5EED_57A2_F1E1_D000;
    let mut next = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let area_pts = f64::from(w) * f64::from(h) / (ppp * ppp);
    let tries = (area_pts / 30.0).min(400_000.0) as usize;
    let (wu, hu) = (w as usize, h as usize);
    let dot_px = ppp.round().max(1.0) as i64;
    {
        let data = pm.data_mut();
        for _ in 0..tries {
            let (x, y) = (next() * f64::from(w), next() * f64::from(h));
            let (light, _) = milky_way(cam.inverse(x, y));
            if next() > 0.12 + light * 1.6 {
                continue;
            }
            let bright = next().powi(4);
            let c = star_colour(next() * 1.6 - 0.2);
            let a = 0.12 + 0.55 * bright;
            for dy in 0..dot_px {
                for dx in 0..dot_px {
                    add_light(data, wu, hu, x as i64 + dx, y as i64 + dy, c, a);
                }
            }
        }
    }

    // The bright stars at their real places.
    let body = STARS.get(8..).unwrap_or_default();
    for s in body.as_chunks::<6>().0 {
        let ra = f64::from(u16::from_le_bytes([s[0], s[1]])) / 65535.0 * 360.0;
        let dec = f64::from(i16::from_le_bytes([s[2], s[3]])) / 32767.0 * 90.0;
        let mag = f64::from(s[4]) / 20.0 - 2.0;
        let bv = f64::from(i8::from_le_bytes([s[5]])) / 50.0;
        let Some((x, y)) = cam.forward(dir(ra, dec)) else { continue };
        if x < -20.0 || y < -20.0 || x > f64::from(w) + 20.0 || y > f64::from(h) + 20.0 {
            continue;
        }
        let (r, g, b) = star_colour(bv);
        let lift = (6.5 - mag).max(0.0);
        let radius = ((0.35 + 0.2 * lift) * ppp) as f32;
        let alpha = (0.35 + 0.12 * lift).min(1.0) as f32;
        let colour = |a: f32| Color::from_rgba(r as f32, g as f32, b as f32, a.clamp(0.0, 1.0)).unwrap_or(Color::WHITE);
        let (x, y) = (x as f32, y as f32);
        if mag < 2.5 {
            // A soft glow round the brightest, as a lens spreads their light.
            let glow_r = radius * (4.0 + (2.5 - mag as f32) * 1.6);
            let stops = vec![
                GradientStop::new(0.0, colour(0.35 * alpha)),
                GradientStop::new(0.35, colour(0.08 * alpha)),
                GradientStop::new(1.0, colour(0.0)),
            ];
            if let (Some(shader), Some(path)) = (
                RadialGradient::new(Point::from_xy(x, y), 0.0, Point::from_xy(x, y), glow_r, stops, SpreadMode::Pad, Transform::identity()),
                PathBuilder::from_circle(x, y, glow_r),
            ) {
                let p = Paint { shader, anti_alias: true, ..Paint::default() };
                pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
        if let Some(path) = PathBuilder::from_circle(x, y, radius.max(0.4)) {
            let mut p = Paint::default();
            p.set_color(colour(alpha));
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_star_list_is_whole() {
        assert_eq!(STARS.get(..8), Some(&b"KHSTARS1"[..]));
        assert_eq!((STARS.len() - 8) % 6, 0);
        assert_eq!((STARS.len() - 8) / 6, 5044);
    }

    #[test]
    fn the_projection_goes_there_and_back() {
        let cam = Camera::new(1200.0, 800.0);
        for (x, y) in [(600.0, 400.0), (10.0, 20.0), (1190.0, 790.0)] {
            let (bx, by) = cam.forward(cam.inverse(x, y)).unwrap();
            assert!((bx - x).abs() < 1e-6 && (by - y).abs() < 1e-6, "{x},{y} → {bx},{by}");
        }
        // The galactic centre is in the view, off to one side.
        let (gx, gy) = cam.forward(from_gal([1.0, 0.0, 0.0])).unwrap();
        assert!((0.0..1200.0).contains(&gx) && (0.0..800.0).contains(&gy), "{gx},{gy}");
        assert!((gx - 600.0).hypot(gy - 400.0) > 250.0);
    }

    #[test]
    fn the_milky_way_is_bright_in_the_plane_and_dark_away_from_it() {
        let in_plane = (0..36).map(|i| milky_way(from_gal(dir(f64::from(i) * 10.0, 0.0))).0).sum::<f64>();
        let at_pole = (0..36).map(|i| milky_way(from_gal(dir(f64::from(i) * 10.0, 70.0))).0).sum::<f64>();
        assert!(in_plane > 10.0 * at_pole, "{in_plane} against {at_pole}");
    }

    #[test]
    fn the_sky_is_the_same_every_time_and_starry() {
        let a = sky(300, 200, 1.0).unwrap();
        assert_eq!(a.data(), sky(300, 200, 1.0).unwrap().data());
        let lit = a.data().as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert!(lit > 300, "{lit} pixels lit");
        assert!(sky(0, 0, f32::NAN).is_some_and(|p| p.width() == 1));
        assert!(sky(u32::MAX, 10, 1.0).is_some_and(|p| p.width() == MAX_SIDE));
    }
}
