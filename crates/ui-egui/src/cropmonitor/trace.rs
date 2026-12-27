//! Trace a Field: a click inside a field on the map finds its outline in Esri's World Imagery, about
//! 0.6 m a pixel, whatever the map shows under it. Shift-click adds a part it missed, Enter keeps
//! the field and Escape stops; the fields there already are not run into.

use egui::{Color32, Stroke, Ui};
use serde_json::json;

use super::edges::{self, Px, Ready, Traced};
use super::{Field, fill_in, follow, run, take};
use crate::RustGisApp;
use crate::rslab::{Answer, fetch};
use rustgis_engine::Tool;
use rustgis_engine::geom::Coord;

/// The zoom read, and the lowest tried where that is blank.
const ZOOM: u32 = 18;
const LOWEST: u32 = 16;
const TILE: usize = 256;
/// Tiles across the picture read, and across a second look when a field runs out of it.
const TILES: usize = 3;
const MORE: usize = 5;
/// The map must be this near, in metres a point, to click a field.
const NEAR: f64 = 5.0;
/// The least field, in hectares: smaller is a bund, a tree or a path.
const LEAST: f64 = 0.004;

/// A square of the web's tiles.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    z: u32,
    x: i64,
    y: i64,
    n: usize,
}

impl Place {
    fn about(at: [f64; 2], z: u32, n: usize) -> Place {
        let p = world(at, z);
        let t = |v: f64| (v / TILE as f64).floor() as i64 - n as i64 / 2;
        Place { z, x: t(p[0]), y: t(p[1]), n }
    }
    fn px(&self, at: [f64; 2]) -> Px {
        let p = world(at, self.z);
        [p[0] - self.x as f64 * TILE as f64, p[1] - self.y as f64 * TILE as f64]
    }
    fn lonlat(&self, p: Px) -> [f64; 2] {
        let whole = TILE as f64 * f64::from(1u32 << self.z);
        let (x, y) = ((p[0] + self.x as f64 * TILE as f64) / whole, (p[1] + self.y as f64 * TILE as f64) / whole);
        let lat = (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
        [x * 360.0 - 180.0, lat].map(|v| (v * 1e7).round() / 1e7)
    }
    fn side(&self) -> usize {
        self.n * TILE
    }
    fn holds(&self, at: [f64; 2]) -> bool {
        let far = self.side() as f64 - 64.0;
        self.px(at).iter().all(|v| (64.0..far).contains(v))
    }
}

/// A place in the web's pixels at zoom `z`.
fn world(at: [f64; 2], z: u32) -> [f64; 2] {
    let whole = TILE as f64 * f64::from(1u32 << z);
    let lat = at[1].clamp(-85.0, 85.0).to_radians();
    [(at[0] + 180.0) / 360.0 * whole, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * whole]
}

struct Picture {
    place: Place,
    fine: Ready,
    coarse: Ready,
}

/// A picture on its way, for the click at `at`.
struct Waiting {
    place: Place,
    tiles: Vec<Option<Answer>>,
    rgb: Vec<[u8; 3]>,
    come: usize,
    at: [f64; 2],
    add: bool,
}

/// The tool in hand, or not.
pub(crate) struct State {
    pub on: bool,
    /// How unlike the clicked colour a field may be, 1 to 10.
    pub ease: f32,
    /// The next click adds a part.
    pub adding: bool,
    picture: Option<Picture>,
    waiting: Option<Waiting>,
    /// The outline so far, closed, and the clicks it came of.
    ring: Vec<[f64; 2]>,
    clicks: Vec<[f64; 2]>,
}

impl Default for State {
    fn default() -> Self {
        State { on: false, ease: 5.0, adding: false, picture: None, waiting: None, ring: Vec::new(), clicks: Vec::new() }
    }
}

impl State {
    pub(crate) fn busy(&self) -> bool {
        self.waiting.is_some()
    }
    pub(crate) fn has(&self) -> bool {
        !self.ring.is_empty()
    }
    pub(crate) fn hectares(&self) -> f64 {
        let ring: Vec<Coord> = self.ring.iter().map(|p| Coord::new(p[0], p[1])).collect();
        rustgis_engine::geom::wgs84_ring_perimeter_area_m2(&ring).1.abs() / 10_000.0
    }
    pub(crate) fn clear(&mut self) {
        (self.ring, self.clicks, self.waiting, self.adding) = (Vec::new(), Vec::new(), None, false);
    }
}

pub(crate) fn start(app: &mut RustGisApp) {
    run(app, "tool.set", json!({"tool": "explore"}));
    let st = &mut app.ui.crops;
    st.trace.clear();
    st.trace.on = true;
    st.said = None;
    if app.ui.doc_tabs.active == Some(crate::doctabs::Doc::CropMonitor) {
        crate::doctabs::split(app, crate::doctabs::Doc::CropMonitor, false);
    }
}

pub(crate) fn stop(app: &mut RustGisApp) {
    let st = &mut app.ui.crops;
    st.trace.clear();
    (st.trace.on, st.trace.picture, st.said) = (false, None, None);
}

fn say(app: &mut RustGisApp, line: &str) {
    app.ui.crops.said = Some((false, line.to_string()));
}

/// A click on the map while tracing; `near` is the map's metres a point. Whether it was taken.
pub(crate) fn click(app: &mut RustGisApp, c: Coord, near: f64, shift: bool) -> bool {
    if !app.ui.crops.trace.on {
        return false;
    }
    if near > NEAR {
        say(app, tl!("Zoom in closer to the field to trace it."));
        return true;
    }
    if app.ui.crops.trace.busy() {
        return true;
    }
    app.ui.crops.said = None;
    let add = (shift || app.ui.crops.trace.adding) && app.ui.crops.trace.has();
    app.ui.crops.trace.adding = false;
    if !add {
        app.ui.crops.trace.clear();
    }
    seek(app, [c.x, c.y], add);
    true
}

/// Finds the field at `at`, reading the picture there first when it isn't the one read.
fn seek(app: &mut RustGisApp, at: [f64; 2], add: bool) {
    let st = &mut app.ui.crops;
    if st.fields.iter().any(|f| crate::rssignal::inside(&f.rings, at[0], at[1])) {
        return say(app, tl!("This spot is already in one of your fields."));
    }
    match &st.trace.picture {
        Some(p) if p.place.holds(at) => find(app, at, add),
        _ => st.trace.waiting = Some(ask(Place::about(at, ZOOM, TILES), at, add)),
    }
}

fn ask(place: Place, at: [f64; 2], add: bool) -> Waiting {
    let n = place.n as i64;
    let tiles = (0..n * n).map(|k| {
        let (x, y) = (place.x + k % n, place.y + k / n);
        let z = place.z;
        Some(fetch(&format!("https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}")))
    });
    Waiting { place, tiles: tiles.collect(), rgb: vec![[0; 3]; place.side() * place.side()], come: 0, at, add }
}

fn find(app: &mut RustGisApp, at: [f64; 2], add: bool) {
    let st = &app.ui.crops;
    let Some(p) = &st.trace.picture else { return };
    let (place, side) = (p.place, p.place.side());
    let mut taken = vec![false; side * side];
    for f in st.fields.iter() {
        let rings: Vec<Vec<Px>> = f.rings.iter().map(|r| r.iter().map(|q| place.px(*q)).collect()).collect();
        edges::rasterize(&rings, side, side, &mut taken);
    }
    let ring = match edges::trace(&p.fine, &p.coarse, place.px(at), st.trace.ease, &taken) {
        Traced::Nothing => {
            return say(app, tl!("No clear field edge here: try a higher tolerance, or draw the field."));
        }
        Traced::TooFar if place.n < MORE => {
            // It may be larger than the picture: looked at once more in a wider one.
            app.ui.crops.trace.waiting = Some(ask(Place::about(at, place.z, MORE), at, add));
            return;
        }
        Traced::TooFar => {
            return say(app, tl!("The edge is unclear here and the shape spread too far: lower the tolerance, or draw the field."));
        }
        Traced::Field(r) => r,
    };
    let ring = if add {
        let have: Vec<Px> = st.trace.ring.iter().map(|q| place.px(*q)).collect();
        match edges::union(&have, &ring, side, side) {
            Some(r) => r,
            None => return say(app, tl!("That part doesn't touch the outline: click inside the same field.")),
        }
    } else {
        ring
    };
    let tr = &mut app.ui.crops.trace;
    let was = std::mem::replace(&mut tr.ring, ring.iter().map(|q| place.lonlat(*q)).collect());
    if tr.hectares() < LEAST {
        tr.ring = was;
        return say(app, tl!("No clear field edge here: try a higher tolerance, or draw the field."));
    }
    tr.clicks.push(at);
}

/// Finds the outline again from its clicks, at another tolerance.
pub(crate) fn again(app: &mut RustGisApp) {
    if app.ui.crops.trace.busy() {
        return;
    }
    app.ui.crops.said = None;
    app.ui.crops.trace.ring.clear();
    for (k, at) in std::mem::take(&mut app.ui.crops.trace.clicks).into_iter().enumerate() {
        if app.ui.crops.trace.picture.as_ref().is_some_and(|p| p.place.holds(at)) {
            find(app, at, k > 0 && app.ui.crops.trace.has());
        }
    }
}

/// The outline as a field of the layer.
pub(crate) fn keep(app: &mut RustGisApp) {
    if !app.ui.crops.trace.has() || !super::field_layer(app) {
        return;
    }
    let layer = app.ui.crops.kept.layer.clone();
    let mut ring = app.ui.crops.trace.ring.clone();
    // Counter-clockwise, as GeoJSON has it.
    ring.reverse();
    if run(app, "edit.addFeature", json!({"layer": layer, "geometry": {"type": "Polygon", "coordinates": [ring]}})) {
        app.ui.crops.trace.clear();
        app.ui.crops.rows = None;
        follow(app);
        let last: Option<Field> = app.ui.crops.fields.last().cloned();
        if let Some(f) = last {
            app.ui.crops.picked = Some(f.key.clone());
            fill_in(app, &f);
        }
        app.ui.crops.said = Some((true, tl!("Field kept. Click the next one, or press Done.").to_string()));
    }
}

/// Lands the picture asked for, and the keys while tracing.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    if !app.ui.crops.trace.on {
        return;
    }
    if app.session.tool != Tool::Explore {
        // Another tool was picked.
        return stop(app);
    }
    if ctx.memory(|m| m.focused()).is_none() {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            return stop(app);
        }
        if app.ui.crops.trace.has() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            keep(app);
        }
    }
    let Some(w) = &mut app.ui.crops.trace.waiting else { return };
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    let side = w.place.side();
    for (k, slot) in w.tiles.iter_mut().enumerate() {
        let Some(r) = slot.as_ref().and_then(take) else { continue };
        *slot = None;
        let Some(im) = r.ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgb8()) else { continue };
        if im.dimensions() != (TILE as u32, TILE as u32) {
            continue;
        }
        w.come += 1;
        let (x0, y0) = (k % w.place.n * TILE, k / w.place.n * TILE);
        for (x, y, p) in im.enumerate_pixels() {
            w.rgb[(y0 + y as usize) * side + x0 + x as usize] = p.0;
        }
    }
    if w.tiles.iter().any(Option::is_some) {
        return;
    }
    let Some(w) = app.ui.crops.trace.waiting.take() else { return };
    if w.come * 2 < w.tiles.len() {
        return say(app, tl!("The satellite picture could not be read here: look at the connection, or draw the field."));
    }
    // Where there is no picture this near, the service sends plain grey.
    if w.place.z > LOWEST && plain(&w.rgb) {
        app.ui.crops.trace.waiting = Some(ask(Place::about(w.at, w.place.z - 1, w.place.n), w.at, w.add));
        return;
    }
    if let (Some(fine), Some(coarse)) = (Ready::new(&w.rgb, side, 1), Ready::new(&w.rgb, side, 2)) {
        app.ui.crops.trace.picture = Some(Picture { place: w.place, fine, coarse });
        find(app, w.at, w.add);
    }
}

fn plain(rgb: &[[u8; 3]]) -> bool {
    let v: Vec<f64> = rgb.iter().step_by(97).map(|p| f64::from(p[1])).collect();
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (v.len().max(1) as f64) < 6.0
}

/// The outline over the map, and the place being read.
pub(crate) fn paint(app: &RustGisApp, ui: &Ui, painter: &egui::Painter, rect: egui::Rect) {
    let tr = &app.ui.crops.trace;
    if !tr.on {
        return;
    }
    let at = |q: &[f64; 2]| crate::mapview::lonlat_to_screen(app, rect, Coord::new(q[0], q[1]));
    let ring: Vec<egui::Pos2> = tr.ring.iter().filter_map(at).collect();
    if ring.len() == tr.ring.len() && ring.len() > 3 {
        let gold = Color32::from_rgb(255, 213, 74);
        painter.add(super::view::epaint_mesh(&ring, gold.gamma_multiply(0.22)));
        painter.add(egui::Shape::closed_line(ring.clone(), Stroke::new(4.0, Color32::from_black_alpha(110))));
        painter.add(egui::Shape::closed_line(ring, Stroke::new(2.0, gold)));
    }
    for p in tr.clicks.iter().filter_map(at) {
        painter.circle(p, 3.5, Color32::WHITE, Stroke::new(1.5, Color32::BLACK));
    }
    if let Some(p) = tr.waiting.as_ref().and_then(|w| at(&w.at)) {
        egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(p, egui::vec2(22.0, 22.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_pixels_agree() {
        let at = [104.916, 11.5564];
        let p = Place::about(at, ZOOM, TILES);
        let q = p.px(at);
        assert!(p.holds(at) && q.iter().all(|v| (256.0..512.0).contains(v)), "{q:?}");
        let back = p.lonlat(q);
        assert!((back[0] - at[0]).abs() < 1e-6 && (back[1] - at[1]).abs() < 1e-6);
        assert!(plain(&vec![[204; 3]; 5000]));
    }

    /// A click far out says to zoom in; an outline kept is a field with its name and area, and a
    /// click inside it is refused.
    #[test]
    fn an_outline_kept_is_a_field() {
        let mut app = RustGisApp::with_sample();
        assert!(!click(&mut app, Coord::new(104.9, 11.5), 1.0, false), "not tracing");
        start(&mut app);
        assert!(click(&mut app, Coord::new(104.9, 11.5), 60.0, false));
        assert!(app.ui.crops.said.is_some() && !app.ui.crops.trace.busy());
        app.ui.crops.trace.ring = vec![[104.9, 11.5], [104.9, 11.501], [104.901, 11.501], [104.901, 11.5], [104.9, 11.5]];
        assert!((app.ui.crops.trace.hectares() - 1.2).abs() < 0.05);
        keep(&mut app);
        let f = app.ui.crops.fields.last().expect("a field").clone();
        assert!((f.area_ha - 1.2).abs() < 0.05 && !app.ui.crops.trace.has() && app.ui.crops.trace.on);
        assert_eq!(app.ui.crops.picked.as_ref(), Some(&f.key));
        seek(&mut app, [104.9005, 11.5005], false);
        assert!(app.ui.crops.said.as_ref().is_some_and(|s| !s.0) && !app.ui.crops.trace.busy());
        stop(&mut app);
        assert!(!app.ui.crops.trace.on);
    }
}
