//! Trace a Field: a click inside a field on the map finds its outline in Esri's World Imagery, about
//! 0.6 m a pixel, whatever the map shows under it. AgriMapper's field model reads the picture on this
//! device ([`super::net`], [`super::parcels`]); By Colour follows the colour clicked instead
//! ([`super::edges`]). Shift-click adds a part it missed, Enter keeps the field and Escape stops; the
//! fields there already are not run into. Find All Fields outlines every field in the map's view.

use std::collections::VecDeque;
use std::sync::Arc;

use egui::{Color32, Stroke, Ui};
use serde_json::json;

use super::edges::{self, Px, Ready, Traced};
use super::net::{self, Reading};
use super::parcels::Parcels;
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
/// The most tiles Find All Fields reads: some 1.3 km by 1.3 km.
const MOST: usize = 80;
/// How far from a click its field may begin, in pixels.
const REACH: usize = 12;
/// The metres of a pixel at the equator at zoom 0.
const WHOLE: f64 = 156_543.033_928;
/// The map must be this near, in metres a point, to click a field.
const NEAR: f64 = 5.0;
/// The least field, in hectares: smaller is a bund, a tree or a path.
const LEAST: f64 = 0.004;

/// A block of the web's tiles, `w` by `h` of them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    z: u32,
    x: i64,
    y: i64,
    w: usize,
    h: usize,
}

impl Place {
    fn about(at: [f64; 2], z: u32, n: usize) -> Place {
        let p = world(at, z);
        let t = |v: f64| (v / TILE as f64).floor() as i64 - n as i64 / 2;
        Place { z, x: t(p[0]), y: t(p[1]), w: n, h: n }
    }
    /// Over a box of longitudes and latitudes.
    fn over(b: [f64; 4], z: u32) -> Place {
        let t = |v: f64| (v / TILE as f64).floor() as i64;
        let (a, b) = (world([b[0], b[3]], z).map(t), world([b[2], b[1]], z).map(t));
        let n = |a: i64, b: i64| usize::try_from(b - a + 1).unwrap_or(1).min(1 << 20);
        Place { z, x: a[0], y: a[1], w: n(a[0], b[0]), h: n(a[1], b[1]) }
    }
    /// The same ground a zoom farther out.
    fn out(&self) -> Place {
        let end = |v: i64, n: usize| (v + n as i64 - 1).div_euclid(2);
        let (x, y) = (self.x.div_euclid(2), self.y.div_euclid(2));
        let n = |a: i64, b: i64| usize::try_from(b - a + 1).unwrap_or(1);
        Place { z: self.z - 1, x, y, w: n(x, end(self.x, self.w)), h: n(y, end(self.y, self.h)) }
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
    /// Its pixels, across and down.
    fn size(&self) -> (usize, usize) {
        (self.w * TILE, self.h * TILE)
    }
    fn holds(&self, at: [f64; 2]) -> bool {
        let (p, (w, h)) = (self.px(at), self.size());
        (64.0..w as f64 - 64.0).contains(&p[0]) && (64.0..h as f64 - 64.0).contains(&p[1])
    }
    /// A pixel's side in metres.
    fn metres(&self) -> f64 {
        let lat = self.lonlat([0.0, self.size().1 as f64 / 2.0])[1];
        WHOLE / f64::from(1u32 << self.z) * lat.to_radians().cos()
    }
}

/// A place in the web's pixels at zoom `z`.
fn world(at: [f64; 2], z: u32) -> [f64; 2] {
    let whole = TILE as f64 * f64::from(1u32 << z);
    let lat = at[1].clamp(-85.0, 85.0).to_radians();
    [(at[0] + 180.0) / 360.0 * whole, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * whole]
}

/// A picture read, and what has been made of it so far.
struct Picture {
    place: Place,
    rgb: Arc<Vec<[u8; 3]>>,
    /// For By Colour: as it is, and at half its size.
    colours: Option<(Ready, Ready)>,
    /// For the field model, and the tolerance its neighbours were joined at.
    parcels: Option<(Parcels, f32)>,
}

/// A picture on its way.
struct Waiting {
    place: Place,
    tiles: Vec<Option<Answer>>,
    rgb: Vec<[u8; 3]>,
    come: usize,
}

/// What is asked for.
#[derive(Clone, Copy)]
enum Want {
    /// The field at a place, or a part of the one there.
    Field { at: [f64; 2], add: bool },
    /// Every field of a box.
    All([f64; 4]),
}

/// A field found by Find All Fields, and whether it is to be kept.
pub(crate) struct Found {
    ring: Vec<[f64; 2]>,
    pub on: bool,
}

/// The tool in hand, or not.
pub(crate) struct State {
    pub on: bool,
    /// How unlike the clicked colour a field may be, or how clear an edge must be to part two, 1 to 10.
    pub ease: f32,
    /// The next click adds a part.
    pub adding: bool,
    /// By the colour clicked, not by the field model.
    pub by_colour: bool,
    picture: Option<Picture>,
    waiting: Option<Waiting>,
    /// The model at work on the picture, or none yet while the model itself is on its way.
    thinking: Option<Option<Reading>>,
    todo: VecDeque<Want>,
    /// The outline so far, closed, and the clicks it came of.
    ring: Vec<[f64; 2]>,
    clicks: Vec<[f64; 2]>,
    pub found: Vec<Found>,
}

impl Default for State {
    fn default() -> Self {
        State {
            on: false,
            ease: 5.0,
            adding: false,
            by_colour: false,
            picture: None,
            waiting: None,
            thinking: None,
            todo: VecDeque::new(),
            ring: Vec::new(),
            clicks: Vec::new(),
            found: Vec::new(),
        }
    }
}

fn hectares(ring: &[[f64; 2]]) -> f64 {
    let ring: Vec<Coord> = ring.iter().map(|p| Coord::new(p[0], p[1])).collect();
    rustgis_engine::geom::wgs84_ring_perimeter_area_m2(&ring).1.abs() / 10_000.0
}

impl State {
    pub(crate) fn busy(&self) -> bool {
        self.waiting.is_some() || self.thinking.is_some()
    }
    pub(crate) fn has(&self) -> bool {
        !self.ring.is_empty()
    }
    pub(crate) fn hectares(&self) -> f64 {
        hectares(&self.ring)
    }
    pub(crate) fn clear(&mut self) {
        (self.ring, self.clicks, self.found) = (Vec::new(), Vec::new(), Vec::new());
        (self.waiting, self.thinking, self.adding) = (None, None, false);
        self.todo.clear();
    }
    /// The fields found that are to be kept.
    pub(crate) fn chosen(&self) -> usize {
        self.found.iter().filter(|f| f.on).count()
    }
    /// How far the model is: the pieces read, and all of them. None while the picture or the
    /// model is on its way.
    pub(crate) fn read(&self) -> Option<(usize, usize)> {
        self.thinking.as_ref()?.as_ref().map(|r| (r.done, r.all()))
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
    if let Some(f) = app.ui.crops.trace.found.iter_mut().find(|f| crate::rssignal::inside(std::slice::from_ref(&f.ring), c.x, c.y)) {
        f.on = !f.on;
        return true;
    }
    if !app.ui.crops.trace.found.is_empty() {
        return true;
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

/// Asks for the field at `at`.
fn seek(app: &mut RustGisApp, at: [f64; 2], add: bool) {
    let st = &mut app.ui.crops;
    if st.fields.iter().any(|f| crate::rssignal::inside(&f.rings, at[0], at[1])) {
        return say(app, tl!("This spot is already in one of your fields."));
    }
    st.trace.todo.push_back(Want::Field { at, add });
    go(app);
}

/// Every field in the map's view.
pub(crate) fn find_all(app: &mut RustGisApp) {
    if app.ui.crops.trace.busy() {
        return;
    }
    let e = rustgis_engine::cmd::workspace::view_extent(&app.session);
    let b = [e.min_x, e.min_y, e.max_x, e.max_y];
    app.ui.crops.trace.clear();
    app.ui.crops.said = None;
    let place = Place::over(b, ZOOM);
    if !b.iter().all(|v| v.is_finite()) || place.w * place.h > MOST {
        return say(app, tl!("Zoom in until the map shows about one kilometre, then find its fields."));
    }
    app.ui.crops.trace.todo.push_back(Want::All(b));
    go(app);
}

fn ask(place: Place) -> Waiting {
    let tiles = (0..place.w * place.h).map(|k| {
        let (x, y) = (place.x + (k % place.w) as i64, place.y + (k / place.w) as i64);
        let z = place.z;
        Some(fetch(&format!("https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}")))
    });
    let (w, h) = place.size();
    Waiting { place, tiles: tiles.collect(), rgb: vec![[0; 3]; w * h], come: 0 }
}

/// Does what is asked for, in order, as far as what it needs is here; asks for what is not.
fn go(app: &mut RustGisApp) {
    while !app.ui.crops.trace.busy()
        && let Some(want) = app.ui.crops.trace.todo.pop_front()
    {
        let tr = &mut app.ui.crops.trace;
        // By Colour doesn't look at pictures as large as Find All Fields reads.
        let fits = |p: &Place| !tr.by_colour || p.w.max(p.h) <= MORE;
        let here = tr.picture.as_ref().map(|p| p.place).filter(fits).filter(|p| match want {
            Want::Field { at, .. } => p.holds(at),
            // At this zoom, or as near as there is a picture.
            Want::All(b) => *p == Place::over(b, p.z),
        });
        if here.is_none() {
            tr.waiting = Some(ask(match want {
                Want::Field { at, .. } => Place::about(at, ZOOM, TILES),
                Want::All(b) => Place::over(b, ZOOM),
            }));
            tr.todo.push_front(want);
            return;
        }
        let model = !tr.by_colour || matches!(want, Want::All(_));
        let Some(p) = &mut tr.picture else { return };
        if model && p.parcels.is_none() {
            tr.thinking = Some(None);
            tr.todo.push_front(want);
            return;
        }
        let (w, h) = p.place.size();
        if !model && p.colours.is_none() {
            p.colours = Ready::new(&p.rgb, w, 1).zip(Ready::new(&p.rgb, w, 2));
        }
        if let Some((parcels, at)) = &mut p.parcels
            && *at != tr.ease
        {
            parcels.join(weakest(tr.ease));
            *at = tr.ease;
        }
        let mut taken = vec![false; w * h];
        for f in app.ui.crops.fields.iter() {
            let rings: Vec<Vec<Px>> = f.rings.iter().map(|r| r.iter().map(|q| p.place.px(*q)).collect()).collect();
            edges::rasterize(&rings, w, h, &mut taken);
        }
        match want {
            Want::Field { at, add } => find(app, at, add, &taken),
            Want::All(_) => found(app, &taken),
        }
    }
}

/// How strong, on average, the edge between two fields must be: what AgriMapper takes, 0.25, at the
/// middle tolerance.
fn weakest(ease: f32) -> f32 {
    ease * 0.05
}

fn found(app: &mut RustGisApp, taken: &[bool]) {
    let Some((p, (parcels, _))) = app.ui.crops.trace.picture.as_ref().and_then(|p| Some((p, p.parcels.as_ref()?))) else { return };
    let rings = parcels.all(taken, p.place.metres());
    let place = p.place;
    let all = rings.iter().map(|r| Found { ring: r.iter().map(|q| place.lonlat(*q)).collect(), on: true });
    app.ui.crops.trace.found = all.collect();
    if app.ui.crops.trace.found.is_empty() {
        say(app, tl!("No new fields were found in this view."));
    }
}

/// Finds the field at `at` in the picture that holds it.
fn find(app: &mut RustGisApp, at: [f64; 2], add: bool, taken: &[bool]) {
    let st = &app.ui.crops;
    let Some(p) = &st.trace.picture else { return };
    let (place, (w, h)) = (p.place, p.place.size());
    let add = add && st.trace.has();
    let mut whole = false;
    let traced = match (&p.parcels, &p.colours) {
        (Some((parcels, _)), _) if !st.trace.by_colour => match parcels.at(place.px(at), REACH) {
            None => return say(app, tl!("The field model sees no field here: try By Colour, or draw the field.")),
            Some(k) => {
                // The parts clicked before are cut anew with this one, as one field.
                let mut of: Vec<u32> =
                    if add { st.trace.clicks.iter().filter_map(|c| parcels.at(place.px(*c), REACH)).collect() } else { Vec::new() };
                whole = add && !of.is_empty() && st.trace.clicks.iter().all(|c| place.holds(*c));
                if !whole {
                    of.clear();
                }
                of.push(k);
                let boxes = parcels.boxes().into_iter().filter(|(k, _)| of.contains(k)).map(|b| b.1);
                let within = boxes.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
                match within.and_then(|b| parcels.ring(&of, b, taken)) {
                    Some((_, true)) => Traced::TooFar,
                    Some((r, false)) => Traced::Field(r),
                    None if whole => return say(app, tl!("That part doesn't touch the outline: click inside the same field.")),
                    None => Traced::Nothing,
                }
            }
        },
        (_, Some((fine, coarse))) => edges::trace(fine, coarse, place.px(at), st.trace.ease, taken),
        _ => Traced::Nothing,
    };
    let ring = match traced {
        Traced::Nothing => {
            return say(app, tl!("No clear field edge here: try a higher tolerance, or draw the field."));
        }
        Traced::TooFar if place.w.max(place.h) < MORE => {
            // It may be larger than the picture: looked at once more in a wider one.
            let tr = &mut app.ui.crops.trace;
            tr.waiting = Some(ask(Place::about(at, place.z, MORE)));
            tr.todo.push_front(Want::Field { at, add });
            return;
        }
        Traced::TooFar => {
            return say(app, tl!("The edge is unclear here and the shape spread too far: lower the tolerance, or draw the field."));
        }
        Traced::Field(r) => r,
    };
    let ring = if add && !whole {
        let have: Vec<Px> = st.trace.ring.iter().map(|q| place.px(*q)).collect();
        match edges::union(&have, &ring, w, h) {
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
    if !add {
        tr.clicks.clear();
    }
    tr.clicks.push(at);
}

/// Finds what is shown again, at another tolerance or the other way.
pub(crate) fn again(app: &mut RustGisApp) {
    let tr = &mut app.ui.crops.trace;
    if tr.busy() {
        return;
    }
    app.ui.crops.said = None;
    if !tr.found.is_empty() {
        return find_again(app);
    }
    tr.ring.clear();
    let clicks = std::mem::take(&mut tr.clicks);
    tr.todo = clicks.into_iter().enumerate().map(|(k, at)| Want::Field { at, add: k > 0 }).collect();
    go(app);
}

/// All the fields of the picture read, wherever the map is now.
fn find_again(app: &mut RustGisApp) {
    let tr = &mut app.ui.crops.trace;
    let Some(p) = tr.picture.as_ref().map(|p| p.place) else { return };
    let (w, h) = p.size();
    // Half a pixel in, so the same tiles.
    let (a, b) = (p.lonlat([0.5, h as f64 - 0.5]), p.lonlat([w as f64 - 0.5, 0.5]));
    tr.found.clear();
    tr.todo.push_back(Want::All([a[0], a[1], b[0], b[1]]));
    go(app);
}

/// The fields found and not left out, as fields of the layer, in one step.
pub(crate) fn keep_all(app: &mut RustGisApp) {
    if app.ui.crops.trace.chosen() == 0 || !super::field_layer(app) {
        return;
    }
    let layer = app.ui.crops.kept.layer.clone();
    let first = app.ui.crops.fields.len();
    let mut features = Vec::new();
    for f in app.ui.crops.trace.found.iter().filter(|f| f.on) {
        let mut ring = f.ring.clone();
        ring.reverse();
        let n = (ring.len() - 1).max(1) as f64;
        let mid = ring[1..].iter().fold([0.0, 0.0], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
        let name = crate::i18n::fmt("Field {n}", &[("n", &(first + features.len() + 1).to_string())]);
        let area = (hectares(&ring) * 10_000.0).round() / 10_000.0;
        let properties = json!({"name": name, "area_ha": area, "location": super::place_of(mid[0], mid[1])});
        features.push(json!({"type": "Feature", "properties": properties, "geometry": {"type": "Polygon", "coordinates": [ring]}}));
    }
    let n = features.len();
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    if run(app, "edit.paste", json!({"layer": layer, "text": text})) {
        // Pasted, they are all selected; the map is easier to look at without, and it is no step
        // to undo.
        let id = app.session.map().layer_by_name(&layer).map(|l| l.id);
        if let Some(l) = id.and_then(|id| app.session.map_mut().layer_mut(id)) {
            l.selection.clear();
        }
        app.ui.crops.trace.clear();
        app.ui.crops.rows = None;
        follow(app);
        app.ui.crops.said = Some((true, crate::i18n::fmt("{n} fields kept.", &[("n", &n.to_string())])));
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
        if app.ui.crops.trace.chosen() > 0 && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            keep_all(app);
        }
    }
    if app.ui.crops.trace.thinking.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
        return think(app);
    }
    let Some(w) = &mut app.ui.crops.trace.waiting else { return };
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    let (side, _) = w.place.size();
    for (k, slot) in w.tiles.iter_mut().enumerate() {
        let Some(r) = slot.as_ref().and_then(take) else { continue };
        *slot = None;
        let Some(im) = r.ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgb8()) else { continue };
        if im.dimensions() != (TILE as u32, TILE as u32) {
            continue;
        }
        w.come += 1;
        let (x0, y0) = (k % w.place.w * TILE, k / w.place.w * TILE);
        for (x, y, p) in im.enumerate_pixels() {
            w.rgb[(y0 + y as usize) * side + x0 + x as usize] = p.0;
        }
    }
    if w.tiles.iter().any(Option::is_some) {
        return;
    }
    let Some(w) = app.ui.crops.trace.waiting.take() else { return };
    if w.come * 2 < w.tiles.len() {
        app.ui.crops.trace.todo.clear();
        return say(app, tl!("The satellite picture could not be read here: look at the connection, or draw the field."));
    }
    // Where there is no picture this near, the service sends plain grey.
    if w.place.z > LOWEST && plain(&w.rgb) {
        app.ui.crops.trace.waiting = Some(ask(w.place.out()));
        return;
    }
    app.ui.crops.trace.picture = Some(Picture { place: w.place, rgb: Arc::new(w.rgb), colours: None, parcels: None });
    go(app);
}

/// The model at work: started once it is here, and what it saw cut into fields once it is done.
fn think(app: &mut RustGisApp) {
    let tr = &mut app.ui.crops.trace;
    let Some(p) = &mut tr.picture else {
        tr.thinking = None;
        return;
    };
    let seen = match &mut tr.thinking {
        Some(Some(r)) => match r.poll() {
            None => return,
            Some(r) => r,
        },
        _ => match net::model() {
            Ok(None) => return,
            Ok(Some(n)) => match Reading::start(n, p.rgb.clone(), p.place.size().0, app.services.field_net.as_ref()) {
                Ok(r) => {
                    tr.thinking = Some(Some(r));
                    return;
                }
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        },
    };
    tr.thinking = None;
    match seen {
        Ok(s) => {
            p.parcels = Some((Parcels::new(&s, weakest(tr.ease)), tr.ease));
            go(app);
        }
        Err(e) => {
            // What was clicked is found by its colour instead.
            tr.by_colour = true;
            tr.todo.retain(|w| matches!(w, Want::Field { .. }));
            log::warn!("field model: {e}");
            go(app);
            if app.ui.crops.said.is_none() {
                say(app, tl!("The field model couldn't run here: fields are traced by their colour."));
            }
        }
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
    for f in &tr.found {
        let ring: Vec<egui::Pos2> = f.ring.iter().filter_map(at).collect();
        if ring.len() != f.ring.len() || !ring.iter().any(|p| rect.expand(200.0).contains(*p)) {
            continue;
        }
        if f.on {
            let gold = Color32::from_rgb(255, 213, 74);
            painter.add(super::view::epaint_mesh(&ring, gold.gamma_multiply(0.18)));
            painter.add(egui::Shape::closed_line(ring.clone(), Stroke::new(3.0, Color32::from_black_alpha(100))));
            painter.add(egui::Shape::closed_line(ring, Stroke::new(1.5, gold)));
        } else {
            painter.extend(egui::Shape::dashed_line(&ring, Stroke::new(1.5, Color32::from_white_alpha(170)), 4.0, 4.0));
        }
    }
    for p in tr.clicks.iter().filter_map(at) {
        painter.circle(p, 3.5, Color32::WHITE, Stroke::new(1.5, Color32::BLACK));
    }
    if let Some(p) = tr.todo.front().filter(|_| tr.busy()).and_then(|w| match w {
        Want::Field { at: q, .. } => at(q),
        Want::All(_) => None,
    }) {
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

    #[test]
    fn a_view_is_covered_and_a_zoom_out_covers_the_same() {
        let p = Place::over([104.90, 11.50, 104.905, 11.505], ZOOM);
        assert!((4..=6).contains(&p.w) && (4..=6).contains(&p.h), "{p:?}");
        let q = p.out();
        assert_eq!(q, Place::over([104.90, 11.50, 104.905, 11.505], ZOOM - 1));
        assert!((p.metres() - 0.585).abs() < 0.01 && (q.metres() / p.metres() - 2.0).abs() < 0.01);
    }

    /// The fields found are offered on the map, one clicked is left out, and the rest are kept in
    /// one step and not found again.
    #[test]
    fn all_fields_found_are_kept_in_one_step() {
        let mut app = RustGisApp::with_sample();
        start(&mut app);
        let place = Place::about([103.1388, 13.0868], ZOOM, 3);
        let (w, h) = place.size();
        // Three by two fields of 214 by 320 pixels to the middle of the bunds between them.
        let (mut field, mut edge) = (vec![0.0; w * h], vec![0.0; w * h]);
        for i in 0..w * h {
            let (x, y) = ((i % w).wrapping_sub(50), (i / w).wrapping_sub(50));
            if x < 640 && y < 640 {
                field[i] = 0.9;
                edge[i] = if x % 214 > 206 || y % 320 > 312 { 0.9 } else { 0.01 };
            }
        }
        let seen = net::Seen { w, h, field, edge };
        let parcels = Some((Parcels::new(&seen, weakest(5.0)), 5.0));
        app.ui.crops.trace.picture = Some(Picture { place, rgb: Arc::default(), colours: None, parcels });
        find_again(&mut app);
        assert_eq!((app.ui.crops.trace.found.len(), app.ui.crops.trace.chosen()), (6, 6));
        let at = |x: f64, y: f64| {
            let q = place.lonlat([x, y]);
            Coord::new(q[0], q[1])
        };
        assert!(click(&mut app, at(150.0, 200.0), 1.0, false));
        assert_eq!(app.ui.crops.trace.chosen(), 5);
        let before = app.ui.crops.fields.len();
        keep_all(&mut app);
        assert_eq!(app.ui.crops.fields.len(), before + 5);
        let f = app.ui.crops.fields.last().unwrap().clone();
        assert!((f.area_ha - 212.0 * 318.0 * place.metres().powi(2) / 10_000.0).abs() < 0.03, "{}", f.area_ha);
        assert!(!f.name.is_empty() && app.ui.crops.trace.found.is_empty());
        // The one left out is there still for a click, and what is kept isn't offered again.
        find_again(&mut app);
        assert_eq!(app.ui.crops.trace.found.len(), 1);
        app.ui.crops.trace.clear();
        assert!(click(&mut app, at(150.0, 200.0), 1.0, false));
        assert!(app.ui.crops.trace.has() && app.ui.crops.trace.ring.len() == 5, "{:?}", app.ui.crops.trace.ring);
        app.run("edit.undo", serde_json::Value::Null).unwrap();
        follow(&mut app);
        assert_eq!(app.ui.crops.fields.len(), before);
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
