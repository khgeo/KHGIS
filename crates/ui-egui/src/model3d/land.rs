//! The ground under a model: a satellite picture of the place, and its heights where asked for.

use super::eye::{Eye, Ground, Sun};
use super::model::{Hour, Land, Photo, World};
use super::solid::V3;
use super::stuff::{self, Cloth};
use crate::rslab::{Answer, fetch};

const TILE: usize = 256;
/// The most pixels to a side of a picture taken from the map.
const OWN: usize = 4096;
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
    /// (None where the model has its own.)
    picture: Option<Sheet>,
    high: Option<Sheet>,
}

impl Lands {
    pub(crate) fn waiting(&self) -> bool {
        self.coming.is_some()
    }

    /// Follows what a model asks for. What went wrong comes back, to be said.
    pub(crate) fn poll(&mut self, want: Option<([f64; 2], Land)>, own: Option<&Photo>) -> Option<&'static str> {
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
            self.coming = Some(Coming { of, picture: of.1.own.is_none().then(|| photo(of, z)), high });
        }
        let c = self.coming.as_mut()?;
        let (a, b) = (c.picture.as_mut().is_none_or(Sheet::poll), c.high.as_mut().is_none_or(Sheet::poll));
        if !a || !b {
            return None;
        }
        if c.picture.as_ref().is_some_and(|p| p.come * 2 < p.tiles.len()) {
            (self.coming, self.failed) = (None, Some(of));
            return Some("The satellite picture could not be read here: look at the connection.");
        }
        if let Some(p) = c.picture.as_mut().filter(|p| p.z > 15 && p.plain()) {
            *p = photo(of, p.z - 1);
            return None;
        }
        let c = self.coming.take()?;
        self.here = Some((of, lay(&c, own)));
        None
    }
}

fn opened(p: &Photo) -> Option<image::RgbImage> {
    use base64::Engine as _;
    let b = base64::engine::general_purpose::STANDARD.decode(p.file.as_bytes()).ok()?;
    Some(image::load_from_memory(&b).ok()?.to_rgb8()).filter(|i| i.width() > 0 && i.height() > 0)
}

/// A picture of the map being taken: in a browser its tiles come after they are asked for, so it
/// is taken again until it has them all.
#[derive(Clone, Copy)]
pub(crate) struct Taking {
    pub at: [f64; 2],
    pub land: Land,
    /// Which of the open models it is for.
    pub model: usize,
    /// The picture it has so far.
    pub so_far: Option<u32>,
    pub next: f64,
    pub until: f64,
}

/// Takes what was asked for once more, where it is time to.
pub(crate) fn taking(app: &mut crate::RustGisApp, ctx: &egui::Context) {
    let Some(mut t) = app.ui.model3d.taking else { return };
    let now = ctx.input(|i| i.time);
    if now < t.next {
        return ctx.request_repaint_after(std::time::Duration::from_secs_f64((t.next - now).clamp(0.05, 2.0)));
    }
    // Undone, or given another ground or place meanwhile: no more of it.
    let kept = |m: &super::model::Model| m.origin == Some(t.at) && m.land.is_some_and(|l| l.own == t.so_far && l.half == t.land.half);
    if app.ui.model3d.at != t.model || t.so_far.is_some() && !app.ui.model3d.model().is_some_and(kept) {
        app.ui.model3d.taking = None;
        return;
    }
    let got = take(app, t.at, t.land.half);
    let more = rustgis_engine::render::export_unfinished() && now < t.until;
    match got {
        Ok(p) => {
            let n = p.number();
            let first = t.so_far.replace(n).is_none();
            let put = |m: &mut super::model::Model| {
                let high = if first { t.land.high } else { m.land.is_some_and(|l| l.high) };
                (m.origin, m.land, m.photo) = (Some(t.at), Some(Land { half: t.land.half, high, own: Some(n) }), Some(p));
            };
            let st = &mut app.ui.model3d;
            if first {
                st.change(put);
            } else if let Some(m) = st.models.get_mut(st.at) {
                // (One step to undo, however often it was taken.)
                put(m);
            }
        }
        Err(e) if !more => app.session.notify(e, true),
        Err(_) => {}
    }
    t.next = now + 1.5;
    app.ui.model3d.taking = more.then_some(t);
    if more {
        app.ui.model3d.say(ctx, tl!("The map's own tiles are still coming…"));
        ctx.request_repaint_after(std::time::Duration::from_millis(1500));
    }
}

/// The map as it is drawn, straight down on a square of the ground: any layers, the user's own
/// drone picture with them. (Layers that stand up in 3D are left out.)
pub(crate) fn take(app: &mut crate::RustGisApp, at: [f64; 2], half: f64) -> Result<Photo, String> {
    use base64::Engine as _;
    use rustgis_engine::geom::Coord;
    use rustgis_engine::render::{View, render_placed};
    let mut side = ((2.0 * half / 0.12) as usize).next_power_of_two().clamp(1024, OWN);
    let [east, north] = super::degrees(at[1]);
    let s = &mut app.session;
    let was = s.map().camera;
    let outside = || tl!("The map shows no place to stand the model at.").to_string();
    let on = |x: f64, y: f64| s.map().to_map(Coord::new(at[0] + x / east, at[1] + y / north)).ok_or_else(outside);
    let (mid, right, up) = (on(0.0, 0.0)?, on(half, 0.0)?, on(0.0, half)?);
    // North up whatever the map's own system is turned.
    let bearing = (right.y - mid.y).atan2(right.x - mid.x).to_degrees();
    let wide = (right.x - mid.x).hypot(right.y - mid.y) + (up.x - mid.x).hypot(up.y - mid.y);
    let m = s.map_mut();
    let hidden: Vec<u32> = m.layers.iter().filter(|l| l.visible && (l.model.is_some() || l.extrusion.is_some())).map(|l| l.id).collect();
    let show = |m: &mut rustgis_engine::map::Map, on: bool| {
        for k in &hidden {
            if let Some(l) = m.layer_mut(*k) {
                l.visible = on;
            }
        }
    };
    show(m, false);
    m.camera.center = mid;
    m.camera.set_pitch(0.0);
    m.camera.set_bearing(-bearing);
    // (Its own view, whatever the size of the map's window; no scale bar or credits on the ground.)
    let drawn = loop {
        let m = s.map_mut();
        m.camera.res = wide / side as f64;
        let view = View { width: side as f64, height: side as f64, pixels_per_point: 1.0, camera: m.camera, sky: false };
        let r = render_placed(m, &view);
        // (Too fine for a large image to be read at once: coarser, then.)
        if r.is_ok() || side <= 512 || rustgis_engine::render::export_unfinished() {
            break r;
        }
        side /= 2;
    };
    let m = s.map_mut();
    show(m, true);
    m.camera = was;
    let pm = drawn?.pixmap;
    let rgb = pm.pixels().iter().flat_map(|p| [p.red(), p.green(), p.blue()].map(|c| c.saturating_add(255 - p.alpha()))).collect();
    let im = image::RgbImage::from_raw(pm.width(), pm.height(), rgb).ok_or_else(|| tl!("The picture could not be made.").to_string())?;
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&im).map_err(|e| e.to_string())?;
    Ok(Photo { at, half, file: base64::engine::general_purpose::STANDARD.encode(out).into() })
}

fn photo(of: ([f64; 2], Land), z: u32) -> Sheet {
    let url =
        |z: u32, x: i64, y: i64| format!("https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}");
    Sheet::ask(of.0, of.1.half, z, &url)
}

/// What came, laid out in metres about the model's zero.
fn lay(c: &Coming, own: Option<&Photo>) -> Ground {
    let (origin, land) = c.of;
    let [east, north] = super::degrees(origin[1]);
    let half = land.half;
    let lonlat = |x: f64, y: f64| [origin[0] + x / east, origin[1] + y / north];
    let (side, whole): (usize, Vec<[u8; 3]>) = match (&c.picture, own.and_then(|p| Some((p, opened(p)?)))) {
        (Some(picture), _) => {
            let k = |v: usize| (v as f64 + 0.5) / SIDE as f64 * 2.0 * half - half;
            let at = |i: usize| {
                let [x, y] = picture.at(lonlat(k(i % SIDE), -k(i / SIDE)));
                picture.pixel(x, y)
            };
            (SIDE, (0..SIDE * SIDE).map(at).collect())
        }
        (None, Some((p, im))) => {
            // As it was taken, about this place and to this size.
            let n = (im.width() as usize).next_power_of_two().clamp(256, OWN);
            let (dx, dy) = ((origin[0] - p.at[0]) * east, (origin[1] - p.at[1]) * north);
            let (w, h) = (f64::from(im.width()), f64::from(im.height()));
            let at = |i: usize| {
                let k = |v: usize| (v as f64 + 0.5) / n as f64 * 2.0 * half - half;
                let (u, v) = ((k(i % n) + dx) / p.half, (-k(i / n) + dy) / p.half);
                if u.abs() > 1.0 || v.abs() > 1.0 {
                    return [226, 228, 220];
                }
                let x = ((u + 1.0) / 2.0 * w).min(w - 1.0) as u32;
                im.get_pixel(x, ((1.0 - v) / 2.0 * h).min(h - 1.0) as u32).0
            };
            (n, (0..n * n).map(at).collect())
        }
        (None, None) => (1, vec![[226, 228, 220]]),
    };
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
    let bare = c.of.1.own.and_then(|_| empty(side, &whole));
    Ground { half, cloth: Cloth::new(2.0 * half as f32, side, whole), high, bare }
}

/// Where a picture of the map is empty: what is as good as white, in from its sides.
fn empty(side: usize, rgb: &[[u8; 3]]) -> Option<(usize, Vec<bool>)> {
    let n = side.min(512);
    let by = side / n.max(1);
    let white = |i: usize| {
        let c = rgb[(i / n * by + by / 2) * side + i % n * by + by / 2];
        let (a, b) = (c.iter().min().copied().unwrap_or(0), c.iter().max().copied().unwrap_or(0));
        a > 222 && b - a < 16
    };
    let mut out = vec![false; n * n];
    let mut next: Vec<usize> = (0..n).flat_map(|k| [k, (n - 1) * n + k, k * n, k * n + n - 1]).collect();
    while let Some(i) = next.pop() {
        if out[i] || !white(i) {
            continue;
        }
        out[i] = true;
        let (x, y) = (i % n, i / n);
        next.extend(
            [(x > 0).then(|| i - 1), (x + 1 < n).then(|| i + 1), (y > 0).then(|| i - n), (y + 1 < n).then(|| i + n)].into_iter().flatten(),
        );
    }
    out.contains(&true).then_some((n, out))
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

pub(crate) fn shine(s: &World, to: V3) -> Sun {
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
        let land = Land { half: 50.0, high: false, own: None };
        let z = 18;
        let p = world(origin, z);
        let (x, y) = ((p[0] / 256.0).floor() as i64 - 1, (p[1] / 256.0).floor() as i64 - 1);
        let mut s = Sheet { z, x, y, w: 3, h: 3, tiles: vec![None], rgb: Vec::new(), come: 1 };
        let line = s.at(origin)[1];
        s.rgb = (0..768 * 768).map(|i| if ((i / 768) as f64) < line { [255; 3] } else { [0; 3] }).collect();
        let g = lay(&Coming { of: (origin, land), picture: Some(s), high: None }, None);
        // (The ground's cloth begins at its south-west corner.)
        assert_eq!((g.cloth.at(0, 50.0, 60.0), g.cloth.at(0, 50.0, 40.0)), ([255; 3], [0; 3]));
        assert_eq!((g.z(0.0, 0.0), g.z(60.0, 0.0)), (Some(0.0), None));
    }
}
