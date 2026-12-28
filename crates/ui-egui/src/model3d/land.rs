//! The ground under a model: a satellite picture of the place, and its heights where asked for.

use super::eye::{Eye, Ground, Sun};
use super::model::{Hour, Land};
use super::solid::{Solid, V3};
use super::stuff::{self, Cloth};
use crate::rslab::{Answer, fetch};

const TILE: usize = 256;
/// The picture's side as it is kept, a power of two.
const SIDE: usize = 1024;
/// Heights to a side, and the zoom they are read at (about 10 m).
const HEIGHTS: usize = 65;
const HIGH_ZOOM: u32 = 14;

/// A place in the web's pixels at a zoom.
fn world([lon, lat]: [f64; 2], z: u32) -> [f64; 2] {
    let n = TILE as f64 * f64::from(1u32 << z);
    let l = lat.to_radians();
    [(lon + 180.0) / 360.0 * n, (1.0 - (l.tan() + 1.0 / l.cos()).ln() / std::f64::consts::PI) / 2.0 * n]
}

/// Tiles over a box of the ground, on their way.
struct Sheet {
    z: u32,
    x: i64,
    y: i64,
    w: usize,
    h: usize,
    tiles: Vec<Option<Answer>>,
    rgb: Vec<[u8; 3]>,
    come: usize,
}

impl Sheet {
    fn ask(origin: [f64; 2], half: f64, z: u32, url: &dyn Fn(u32, i64, i64) -> String) -> Sheet {
        let [east, north] = super::degrees(origin[1]);
        let at = |k: f64| world([origin[0] + k * half / east, origin[1] - k * half / north], z).map(|v| (v / TILE as f64).floor() as i64);
        let ([x, y], [x1, y1]) = (at(-1.0), at(1.0));
        let n = |a: i64, b: i64| usize::try_from(b - a + 1).unwrap_or(1).clamp(1, 12);
        let (w, h) = (n(x, x1), n(y, y1));
        let tiles = (0..w * h).map(|k| Some(fetch(&url(z, x + (k % w) as i64, y + (k / w) as i64)))).collect();
        Sheet { z, x, y, w, h, tiles, rgb: vec![[128; 3]; w * h * TILE * TILE], come: 0 }
    }

    /// Lands what has come; whether all has.
    fn poll(&mut self) -> bool {
        for k in 0..self.tiles.len() {
            let Some(r) = self.tiles[k].as_ref().and_then(|a| a.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()) else {
                continue;
            };
            self.tiles[k] = None;
            let Some(im) = r.ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgb8()) else { continue };
            if im.dimensions() != (TILE as u32, TILE as u32) {
                continue;
            }
            self.come += 1;
            let (x0, y0) = (k % self.w * TILE, k / self.w * TILE);
            for (x, y, p) in im.enumerate_pixels() {
                self.rgb[(y0 + y as usize) * self.w * TILE + x0 + x as usize] = p.0;
            }
        }
        self.tiles.iter().all(Option::is_none)
    }

    fn at(&self, lonlat: [f64; 2]) -> [f64; 2] {
        let p = world(lonlat, self.z);
        [p[0] - (self.x * TILE as i64) as f64, p[1] - (self.y * TILE as i64) as f64]
    }

    fn pixel(&self, x: f64, y: f64) -> [u8; 3] {
        let (w, h) = (self.w * TILE, self.h * TILE);
        self.rgb[(y.max(0.0) as usize).min(h - 1) * w + (x.max(0.0) as usize).min(w - 1)]
    }

    /// Nothing but one grey: the service has no picture this near.
    fn plain(&self) -> bool {
        let first = self.rgb[self.rgb.len() / 2];
        let same = self.rgb.iter().step_by(97).filter(|p| (0..3).all(|k| p[k].abs_diff(first[k]) < 5)).count();
        same * 10 > self.rgb.len() / 97 * 9
    }
}

#[derive(Default)]
pub(crate) struct Lands {
    /// What is here, and for which place and size.
    pub here: Option<(([f64; 2], Land), Ground)>,
    coming: Option<Coming>,
    /// What couldn't be read, so as not to ask for it over and over.
    failed: Option<([f64; 2], Land)>,
}

struct Coming {
    of: ([f64; 2], Land),
    picture: Sheet,
    high: Option<Sheet>,
}

impl Lands {
    pub(crate) fn waiting(&self) -> bool {
        self.coming.is_some()
    }

    /// Follows what a model asks for. What went wrong comes back, to be said.
    pub(crate) fn poll(&mut self, want: Option<([f64; 2], Land)>) -> Option<&'static str> {
        let Some(of) = want else {
            *self = Lands::default();
            return None;
        };
        if self.here.as_ref().is_some_and(|h| h.0 == of) || self.failed == Some(of) {
            self.coming = None;
            return None;
        }
        if self.coming.as_ref().is_none_or(|c| c.of != of) {
            // As near as makes a pixel of the picture kept.
            let grain = 2.0 * of.1.half / SIDE as f64;
            let z = (15..=19).find(|z| 156_543.03 * of.0[1].to_radians().cos() / f64::from(1u32 << z) <= grain * 1.15).unwrap_or(19);
            let high = of.1.high.then(|| {
                let url = |z: u32, x: i64, y: i64| {
                    crate::mapview::TERRAIN_TILES
                        .replace("{z}", &z.to_string())
                        .replace("{x}", &x.to_string())
                        .replace("{y}", &y.to_string())
                };
                Sheet::ask(of.0, of.1.half, HIGH_ZOOM, &url)
            });
            self.coming = Some(Coming { of, picture: photo(of, z), high });
        }
        let c = self.coming.as_mut()?;
        let (a, b) = (c.picture.poll(), c.high.as_mut().is_none_or(Sheet::poll));
        if !a || !b {
            return None;
        }
        if c.picture.come * 2 < c.picture.tiles.len() {
            (self.coming, self.failed) = (None, Some(of));
            return Some("The satellite picture could not be read here: look at the connection.");
        }
        if c.picture.z > 15 && c.picture.plain() {
            c.picture = photo(of, c.picture.z - 1);
            return None;
        }
        let c = self.coming.take()?;
        self.here = Some((of, lay(&c)));
        None
    }
}

fn photo(of: ([f64; 2], Land), z: u32) -> Sheet {
    let url =
        |z: u32, x: i64, y: i64| format!("https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}");
    Sheet::ask(of.0, of.1.half, z, &url)
}

/// What came, laid out in metres about the model's zero.
fn lay(c: &Coming) -> Ground {
    let (origin, land) = c.of;
    let [east, north] = super::degrees(origin[1]);
    let half = land.half;
    let lonlat = |x: f64, y: f64| [origin[0] + x / east, origin[1] + y / north];
    let whole = (0..SIDE * SIDE)
        .map(|i| {
            let k = |v: usize| (v as f64 + 0.5) / SIDE as f64 * 2.0 * half - half;
            let [x, y] = c.picture.at(lonlat(k(i % SIDE), -k(i / SIDE)));
            c.picture.pixel(x, y)
        })
        .collect();
    let high = c.high.as_ref().filter(|h| h.come == h.tiles.len()).map(|h| {
        let read = |x: f64, y: f64| {
            let [r, g, b] = h.pixel(x, y).map(f64::from);
            r * 256.0 + g + b / 256.0 - 32768.0
        };
        let at = |x: f64, y: f64| {
            let [x, y] = h.at(lonlat(x, y)).map(|v| v - 0.5);
            let (fx, fy) = (x - x.floor(), y - y.floor());
            let (a, b) = (read(x, y) * (1.0 - fx) + read(x + 1.0, y) * fx, read(x, y + 1.0) * (1.0 - fx) + read(x + 1.0, y + 1.0) * fx);
            a * (1.0 - fy) + b * fy
        };
        let k = |v: usize| -half + 2.0 * half * v as f64 / (HEIGHTS - 1) as f64;
        let raw: Vec<f64> = (0..HEIGHTS * HEIGHTS).map(|i| at(k(i % HEIGHTS), k(i / HEIGHTS))).collect();
        // The model's own place is its zero; whole-metre steps are smoothed over.
        let mid = raw[HEIGHTS * HEIGHTS / 2];
        let soft = |i: usize| {
            let (x, y) = ((i % HEIGHTS) as i64, (i / HEIGHTS) as i64);
            let near = (-1..=1).flat_map(|v| (-1..=1).map(move |u| (x + u, y + v)));
            let n = HEIGHTS as i64;
            let all: Vec<f64> =
                near.filter(|(u, v)| (0..n).contains(u) && (0..n).contains(v)).map(|(u, v)| raw[(v * n + u) as usize]).collect();
            (all.iter().sum::<f64>() / all.len() as f64 - mid) as f32
        };
        let z: Vec<f32> = (0..raw.len()).map(soft).collect();
        (HEIGHTS, z)
    });
    Ground { half, cloth: Cloth::new(2.0 * half as f32, SIDE, whole), high }
}

// ------------------------------------------------------------------------------------- the sun

/// Where Cambodia's sun shines when a model has no place of its own.
pub(crate) const HOME: [f64; 2] = [104.92, 11.56];

/// The way to the sun at a place, by the clock kept there (whole hours from Greenwich).
pub(crate) fn to_sun([lon, lat]: [f64; 2], h: Hour) -> V3 {
    let day = f64::from(h.day);
    let g = std::f64::consts::TAU / 365.0 * (day - 1.0 + (h.hour - 12.0) / 24.0);
    // NOAA's: how far the sun's clock is from ours in minutes, and its height over the equator.
    let late = 229.18 * (0.000_075 + 0.001_868 * g.cos() - 0.032_077 * g.sin() - 0.014_615 * (2.0 * g).cos() - 0.040_849 * (2.0 * g).sin());
    let tilt = 0.006_918 - 0.399_912 * g.cos() + 0.070_257 * g.sin() - 0.006_758 * (2.0 * g).cos() + 0.000_907 * (2.0 * g).sin()
        - 0.002_697 * (3.0 * g).cos()
        + 0.001_48 * (3.0 * g).sin();
    let zone = (lon / 15.0).round();
    let turn = ((h.hour * 60.0 + late + 4.0 * lon - 60.0 * zone) / 4.0 - 180.0).to_radians();
    let lat = lat.to_radians();
    let (st, ct) = tilt.sin_cos();
    [-ct * turn.sin(), lat.cos() * st - lat.sin() * ct * turn.cos(), lat.sin() * st + lat.cos() * ct * turn.cos()]
}

pub(crate) fn shine(s: &Solid, to: V3) -> Sun {
    Sun::new(s, to, &|p| stuff::solid(p) < 1.0)
}

/// The day of the year of a day and month.
pub(crate) fn day_of(month: u32, day: u32) -> u32 {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    BEFORE[(month.clamp(1, 12) - 1) as usize] + day.clamp(1, 31)
}

/// The month and day of a day of the year.
pub(crate) fn date_of(day: u32) -> (u32, u32) {
    let m = (1..=12).rev().find(|m| day_of(*m, 1) <= day).unwrap_or(1);
    (m, day + 1 - day_of(m, 1))
}

/// Where a line of sight meets the ground: the land's, or level.
pub(crate) fn meet(g: Option<&Ground>, eye: &Eye, x: f64, y: f64) -> Option<V3> {
    g.filter(|g| g.high.is_some())?.hit(eye, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_is_where_it_should_be() {
        let up = |lat: f64, m: u32, d: u32, hour: f64| to_sun([104.92, lat], Hour { day: day_of(m, d), hour });
        // Phnom Penh at the turn of the year: noon is near 12:00, the sun to the south at 55 degrees.
        let n = up(11.56, 12, 22, 12.0);
        assert!(n[1] < -0.5 && (n[2].asin().to_degrees() - 55.0).abs() < 1.0 && n[0].abs() < 0.03, "{n:?}");
        // In late June it stands to the north; it rises in the east about 5:40.
        assert!(up(11.56, 6, 21, 12.0)[1] > 0.15);
        let (a, b) = (up(11.56, 6, 21, 5.4), up(11.56, 6, 21, 6.0));
        assert!(a[2] < 0.0 && b[2] > 0.0 && b[0] > 0.9, "{a:?} {b:?}");
        // In mid-afternoon it is in the west.
        assert!(up(11.56, 3, 21, 15.0)[0] < -0.6);
        assert_eq!((date_of(1), date_of(59), date_of(60), date_of(365)), ((1, 1), (2, 28), (3, 1), (12, 31)));
    }

    #[test]
    fn a_picture_is_laid_in_metres() {
        // One tile's worth, white north of the model's zero and black south of it.
        let origin = [104.9, 11.5];
        let land = Land { half: 50.0, high: false };
        let z = 18;
        let p = world(origin, z);
        let (x, y) = ((p[0] / 256.0).floor() as i64 - 1, (p[1] / 256.0).floor() as i64 - 1);
        let mut s = Sheet { z, x, y, w: 3, h: 3, tiles: vec![None], rgb: Vec::new(), come: 1 };
        let line = s.at(origin)[1];
        s.rgb = (0..768 * 768).map(|i| if ((i / 768) as f64) < line { [255; 3] } else { [0; 3] }).collect();
        let g = lay(&Coming { of: (origin, land), picture: s, high: None });
        // (The ground's cloth begins at its south-west corner.)
        assert_eq!((g.cloth.at(0, 50.0, 60.0), g.cloth.at(0, 50.0, 40.0)), ([255; 3], [0; 3]));
        assert_eq!((g.z(0.0, 0.0), g.z(60.0, 0.0)), (Some(0.0), None));
    }
}
