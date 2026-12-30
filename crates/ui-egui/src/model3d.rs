//! The 3D Model tab ([`crate::doctabs::Doc::Model3d`]): shapes drawn on the ground or on a face and
//! pushed or pulled into buildings, with exact sizes typed as they are drawn; walls, roofs, stairs
//! and ponds put up whole; doors, windows and trees stood in place; all of it in true metres east,
//! north and up, over the satellite picture of its place, lit by that place's sun.
//!
//! [`solid`] keeps faces and edges and [`model`] what stands in a model; [`tools`] is what each tool
//! does and [`build`] what goes up whole; [`stuff`] is what faces are made of, [`eye`] the camera
//! and the picture, [`land`] the ground and the sun, and [`share`] the files.

mod build;
mod detail;
mod eye;
mod land;
mod model;
mod nature;
mod room;
pub(crate) use eye::{Camera, Eye};
pub(crate) use room::{Room, city};
pub(crate) use share::{ink, png};
pub(crate) use solid::{V3, add, mul};
mod share;
mod solid;
mod stuff;
#[cfg(test)]
mod tests;
mod tools;
mod view;

use std::collections::BTreeSet;
use std::sync::Arc;

use build::{Kit, Top, What};
use egui::{Key, Modifiers, Pos2, Rect, RichText, Sense, Ui, pos2, vec2};
use model::{Cut, Hour, Land, Model, View, World};
use rustgis_engine::data::{Dataset, Geometry};
use serde_json::{Value, json};
use solid::{NEAR, Plane, Solid, cross, dist, dot, len, sub, unit};
use tools::{AXES, Act, Picked, Tool, UP};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::theme::Tokens;

/// The project's setting key.
pub(crate) const KEY: &str = "models3d";
const MOST_MODELS: usize = 50;
const UNDO: usize = 100;
/// The most buildings taken from the map at once.
const MOST_TAKEN: usize = 200;
/// How far the ground reaches from the model's zero, in metres.
const LANDS: [f64; 5] = [50.0, 100.0, 250.0, 500.0, 1000.0];

/// What a sign says, how high it is, and its colours (one of [`BOARDS`]).
struct Sign {
    text: String,
    high: f64,
    board: usize,
}

impl Default for Sign {
    fn default() -> Self {
        Sign { text: String::new(), high: 0.6, board: 0 }
    }
}

/// Going from one view to the next.
struct Flight {
    from: Camera,
    to: Camera,
    /// When it began, once it has.
    since: Option<f64>,
    /// The view after this, when all are played.
    then: Option<usize>,
}

#[derive(Default)]
pub struct State {
    pub(crate) models: Vec<Model>,
    pub(crate) at: usize,
    undo: Vec<(Vec<Model>, usize)>,
    redo: Vec<(Vec<Model>, usize)>,
    /// Goes up with each change.
    version: u64,
    /// The part being worked on, in place of the model's own faces.
    within: Option<usize>,
    world: Option<((u64, usize, Option<usize>), Arc<World>)>,
    camera: Camera,
    /// To be shown whole once the picture's size is known.
    fit: bool,
    tool: Tool,
    picked: Picked,
    act: Option<Act>,
    /// The thing about to be stood where the pointer is.
    ghost: Option<Act>,
    /// The last act done, which a size typed changes.
    last: Option<Act>,
    typed: String,
    /// The direction held to, by the arrow keys.
    lock: Option<usize>,
    /// Where the button went down.
    pressed: Option<Pos2>,
    /// The corner a box of picking began at.
    boxed: Option<Pos2>,
    /// The Eraser or the Paint has already changed something this stroke.
    stroke: bool,
    sides: usize,
    paint: u32,
    top: Top,
    kit: Kit,
    /// The size things of the kit are stood at, when it was typed.
    kit_size: Option<[f64; 3]>,
    /// A wall's height and thickness, and the slope of a pond's sides.
    wall: Option<[f64; 2]>,
    slope: Option<f64>,
    floors: Option<usize>,
    sign: Sign,
    /// The place being typed, and how far the model is to be turned.
    typed_place: Option<String>,
    turn: f64,
    sun: Option<Hour>,
    cut: Option<Cut>,
    lands: land::Lands,
    /// A picture of the map that is still being taken for its ground.
    taking: Option<land::Taking>,
    flight: Option<Flight>,
    /// The Hologram Room, and how much of the model is light in it: 0 to 1.
    room: Option<f32>,
    drawn: view::Drawn,
    renaming: bool,
    /// Something to say, and until when.
    said: Option<(String, f64)>,
}

impl State {
    pub(crate) fn can_undo(&self, redo: bool) -> bool {
        self.act.is_some() || if redo { !self.redo.is_empty() } else { !self.undo.is_empty() }
    }

    pub(crate) fn undo(&mut self, redo: bool) {
        if self.act.take().is_some() {
            return self.rest();
        }
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some((models, at)) = from.pop() {
            to.push((std::mem::replace(&mut self.models, models), self.at));
            self.at = at.min(self.models.len().saturating_sub(1));
            self.version += 1;
            self.within = self.within.filter(|k| self.models.get(self.at).is_some_and(|m| *k < m.parts.len()));
            self.rest();
            self.last = None;
        }
    }

    /// Remembers the models as they are, before a change.
    fn keep(&mut self) {
        self.undo.push((self.models.clone(), self.at));
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.version += 1;
    }

    fn model(&self) -> Option<&Model> {
        self.models.get(self.at)
    }

    /// The model as one, and what is worked on in it.
    fn world(&mut self) -> Arc<World> {
        let key = (self.version, self.at, self.within);
        if let Some((k, w)) = &self.world
            && *k == key
        {
            return w.clone();
        }
        let w = Arc::new(self.model().map(|m| m.world(self.within)).unwrap_or_default());
        self.world = Some((key, w.clone()));
        w
    }

    /// Nothing under way, and nothing picked that is gone.
    fn rest(&mut self) {
        (self.act, self.ghost, self.pressed, self.boxed, self.lock) = (None, None, None, None, None);
        self.typed.clear();
        self.sift();
    }

    fn sift(&mut self) {
        let w = self.world();
        let parts = self.model().map_or(0, |m| m.parts.len());
        self.picked.edges.retain(|e| w.own.edges.contains(e));
        self.picked.faces.retain(|f| w.own.faces.contains_key(f));
        self.picked.parts.retain(|k| *k < parts);
    }

    /// Changes the model shown, as one step to undo.
    fn change(&mut self, f: impl FnOnce(&mut Model)) {
        if self.model().is_none() {
            return;
        }
        self.keep();
        f(&mut self.models[self.at]);
    }

    fn add(&mut self, m: Model) {
        if self.models.len() < MOST_MODELS {
            self.keep();
            self.models.push(m);
            self.show_model(self.models.len() - 1);
        }
    }

    fn show_model(&mut self, at: usize) {
        (self.at, self.within, self.cut, self.flight) = (at, None, None, None);
        self.version += 1;
        self.picked.clear();
        self.rest();
        self.last = None;
        self.fit = true;
        self.camera = Camera::default();
    }

    fn enter(&mut self, part: Option<usize>) {
        self.within = part;
        self.picked.clear();
        self.last = None;
        self.rest();
    }

    fn set_tool(&mut self, tool: Tool) {
        self.rest();
        self.last = None;
        self.tool = tool;
        if self.sides == 0 {
            self.sides = 6;
        }
        // Drawing picks nothing; the tools that act on what is picked keep it.
        if !matches!(tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale | Tool::Orbit | Tool::Pan | Tool::Walk) {
            self.picked.clear();
        }
        if tool == Tool::Walk {
            view::stand_up(self);
        }
    }

    /// Ends what is under way, doing it.
    fn finish(&mut self) {
        let Some(mut a) = self.act.take() else { return };
        self.pressed = None;
        if !a.ready() {
            self.typed.clear();
            return;
        }
        if let Act::Build { what: What::Wall { high, thick, .. }, .. } = &a {
            self.wall = Some([*high, *thick]);
        }
        let before = self.world();
        a.measure(&before.solid);
        self.commit(&a);
        // A line goes on from its end until it closes something.
        if let Act::Line { to, .. } = &a {
            let now = self.world();
            let was = before.solid.used().iter().any(|k| dist(before.solid.p(*k), *to) < NEAR);
            if !was && now.own.faces.len() <= before.own.faces.len() {
                self.act = Some(Act::Line { from: *to, to: *to });
            }
        }
        if let Act::Build { typed, .. } = &mut a {
            *typed = false;
        }
        self.last = Some(a);
        self.typed.clear();
        self.lock = None;
    }

    fn commit(&mut self, a: &Act) {
        if matches!(a, Act::Tape { .. }) {
            return;
        }
        let within = self.within;
        let had = self.model().map_or(0, |m| m.parts.len());
        self.change(|m| m.act(within, a));
        // What was stood is picked, to be moved or turned.
        let has = self.model().map_or(0, |m| m.parts.len());
        if has > had && matches!(a, Act::Build { .. }) {
            self.picked = Picked { parts: [has - 1].into(), ..Picked::default() };
        }
        self.sift();
    }

    /// Does the last act over again, changed.
    fn redo_last(&mut self, mut a: Act) {
        if let Some((models, at)) = self.undo.pop() {
            (self.models, self.at) = (models, at);
            self.version += 1;
            self.sift();
            a.measure(&self.world().solid);
            self.commit(&a);
        }
        self.last = Some(a);
    }

    /// Gives what is under way, or what was just done, the size typed.
    fn take_size(&mut self) {
        let text = std::mem::take(&mut self.typed);
        if self.act.as_ref().is_some_and(Act::ready) || !matches!(self.act, None | Some(Act::Line { .. })) {
            if self.act.as_mut().is_some_and(|a| a.size(&text)) {
                // Sides alone don't end it, nor a wall's height.
                let ends = match &self.act {
                    Some(Act::Build { what: What::Wall { .. }, .. }) => {
                        if !text.trim_end().ends_with(['h', 'H', 't', 'T'])
                            && let Some(Act::Build { what, typed }) = &mut self.act
                        {
                            what.click();
                            *typed = false;
                        }
                        false
                    }
                    _ => !text.trim_end().ends_with(['s', 'S']),
                };
                if ends {
                    self.finish();
                }
            }
            return;
        }
        let Some(mut a) = self.last.clone() else {
            // The size of the thing about to be stood.
            if let Some(g) = &mut self.ghost
                && g.size(&text)
                && let Act::Build { what: What::Kit { size, .. }, .. } = g
            {
                self.kit_size = Some(*size);
            }
            return;
        };
        if a.size(&text) && a.ready() && !matches!(a, Act::Tape { .. }) {
            if let Act::Build { what, typed } = &mut a {
                *typed = false;
                match what {
                    What::Kit { size, .. } => self.kit_size = Some(*size),
                    What::Dig { slope, .. } => self.slope = Some(*slope),
                    What::Building { floors, .. } => self.floors = Some(*floors),
                    _ => {}
                }
            }
            let line = self.act.take();
            let on = if let Act::Line { to, .. } = &a { Some(*to) } else { None };
            self.redo_last(a);
            if let (Some(_), Some(to)) = (line, on) {
                self.act = Some(Act::Line { from: to, to });
            }
        }
    }

    fn erase_picked(&mut self) {
        let of = std::mem::take(&mut self.picked);
        if !of.is_empty() {
            let within = self.within;
            self.change(|m| m.remove(within, &of));
        }
        self.last = None;
    }

    fn pick_all(&mut self) {
        let w = self.world();
        let parts = if self.within.is_some() { 0 } else { self.model().map_or(0, |m| m.parts.len()) };
        self.picked = Picked { edges: w.own.edges.clone(), faces: w.own.faces.keys().copied().collect(), parts: (0..parts).collect() };
    }

    fn group(&mut self) {
        if self.within.is_some() || self.picked.is_empty() {
            return;
        }
        let of = std::mem::take(&mut self.picked);
        let name = fmt("Group {n}", &[("n", &(self.model().map_or(0, |m| m.designs.len()) + 1).to_string())]);
        let mut made = None;
        self.change(|m| made = m.group(&of, &name));
        self.picked.parts.extend(made);
        self.last = None;
    }

    /// Turns all of the model about its zero, so many degrees clockwise.
    fn turn_all(&mut self, degrees: f64) {
        self.enter(None);
        let w = self.world();
        let parts = (0..self.model().map_or(0, |m| m.parts.len())).collect();
        let of = Picked { edges: w.own.edges.clone(), faces: w.own.faces.keys().copied().collect(), parts };
        let plane = tools::PlaneOf(Plane::new([0.0; 3], UP));
        let a = Act::Rotate { of, plane, start: Some([1.0, 0.0, 0.0]), angle: -degrees.to_radians(), copy: false, times: 1 };
        self.change(|m| m.act(None, &a));
        self.sift();
        self.last = None;
    }

    fn explode(&mut self) {
        let of = std::mem::take(&mut self.picked.parts);
        if self.within.is_none() && !of.is_empty() {
            let mut out = Picked::default();
            self.change(|m| out = m.explode(&of));
            self.picked = out;
            self.sift();
            self.last = None;
        }
    }

    /// The directions offered from where an act began: the axes, and those of the side there.
    fn ways(&mut self) -> Vec<V3> {
        let mut out = AXES.to_vec();
        if let Some(from) = self.act.as_ref().and_then(Act::from) {
            let w = self.world();
            let s = &w.solid;
            let on = s.edges.iter().filter(|e| {
                let (a, b) = (s.p(e.0), s.p(e.1));
                let d = unit(sub(b, a));
                let t = dot(sub(from, a), d);
                t > -NEAR && t < dist(a, b) + NEAR && dist(from, add(a, mul(d, t))) < NEAR
            });
            let mut more: Vec<V3> = on.map(|e| unit(sub(s.p(e.1), s.p(e.0)))).collect();
            // On along the wall drawn last, or square to it.
            if let Some(Act::Build { what: What::Wall { path, .. }, .. }) = &self.act
                && let [.., a, b] = path.as_slice()
            {
                more.push(unit(sub(*b, *a)));
            }
            for d in more {
                for d in [d, unit(cross(UP, d))] {
                    if len(d) > 0.5 && !out.iter().any(|o| len(cross(*o, d)) < 1e-3) && out.len() < 9 {
                        out.push(d);
                    }
                }
            }
        }
        out
    }

    fn say(&mut self, ctx: &egui::Context, words: &str) {
        self.said = Some((words.to_string(), ctx.input(|i| i.time) + 4.0));
    }

    /// Keeps the camera, the sun and the section as they are, to come back to.
    fn keep_view(&mut self) {
        let (c, sun, cut) = (self.camera, self.sun, self.cut);
        self.change(|m| {
            let name = fmt("View {n}", &[("n", &(m.views.len() + 1).to_string())]);
            m.views.push(View { name, target: c.target, round: c.round, above: c.above, far: c.far, flat: c.flat, sun, cut });
        });
    }

    fn fly(&mut self, k: usize, all: bool) {
        let Some(v) = self.model().and_then(|m| m.views.get(k)).cloned() else {
            self.flight = None;
            return;
        };
        (self.sun, self.cut) = (v.sun, v.cut);
        let to = Camera { target: v.target, round: v.round, above: v.above, far: v.far, flat: v.flat };
        let mut from = self.camera;
        from.flat = to.flat;
        self.flight = Some(Flight { from, to, since: None, then: all.then_some(k + 1) });
        if matches!(self.tool, Tool::Walk) {
            self.tool = Tool::Select;
        }
    }
}

// -------------------------------------------------------------------------------- the project's

pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let s = &app.ui.model3d;
    if s.models.is_empty() {
        return None;
    }
    let mut v = json!({"models": s.models.iter().map(|m| json!(m.tidy())).collect::<Vec<_>>()});
    if let Some((details, sets)) = detail::kept(&s.models) {
        (v["details"], v["sets"]) = (details, sets);
    }
    Some(v)
}

pub fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) => {
            settings.insert(KEY.to_string(), v);
        }
    }
}

pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let read = v["models"].as_array().into_iter().flatten().filter_map(|m| serde_json::from_value::<Model>(m.clone()).ok());
    let mut models: Vec<Model> = read.take(MOST_MODELS).collect();
    detail::follow(&mut models, &v);
    let models: Vec<Model> = models.iter().map(Model::tidy).collect();
    let version = app.ui.model3d.version + 1;
    app.ui.model3d = State { models, version, fit: true, ..State::default() };
}

// --------------------------------------------------------------------------------- from the map

/// Metres to a degree of longitude and of latitude, on WGS 84.
pub(crate) fn degrees(lat: f64) -> [f64; 2] {
    let p = lat.to_radians();
    let north = 111_132.954 - 559.822 * (2.0 * p).cos() + 1.175 * (4.0 * p).cos();
    let east = 111_412.84 * p.cos() - 93.5 * (3.0 * p).cos() + 0.118 * (5.0 * p).cos();
    [east, north]
}

/// The features picked in the active layer (or all of it, when they are few), as footprints, and
/// raised as the layer raises them.
fn from_map(app: &mut RustGisApp) -> Result<(), String> {
    let id = app.session.active_layer;
    let l = id.and_then(|id| app.session.map().layers.iter().find(|l| l.id == id));
    let l = l.ok_or(tl!("Pick a polygon layer in the Layers pane first."))?;
    let ds = &l.dataset;
    let rows: Vec<usize> = if l.selection.is_empty() { (0..ds.features.len()).collect() } else { l.selection.clone() };
    if rows.len() > MOST_TAKEN {
        return Err(fmt("Select the buildings to model, up to {n}.", &[("n", &MOST_TAKEN.to_string())]));
    }
    let to = ds.lonlat_conversion().map_err(|e| e.to_string())?;
    let high = l.extrusion.as_ref().map(|e| (e, e.columns(ds)));
    let mut shapes: Vec<(Vec<Vec<[f64; 2]>>, f64)> = Vec::new();
    for r in rows {
        let Some(Ok(g)) = ds.features.geometry(r).map(|g| Dataset::geometry_to_lonlat_by(&to, g)) else { continue };
        let Geometry::Polygon(polys) = &*g else { continue };
        let h = high.map_or(0.0, |(e, c)| e.metres_at(ds, r, c)).clamp(0.0, 1000.0);
        for p in polys {
            shapes.push((p.iter().map(|r| r.iter().map(|c| [c.x, c.y]).collect()).collect(), h));
        }
    }
    let name = l.name.clone();
    let all = || shapes.iter().flat_map(|s| s.0.iter().flatten());
    let n = all().count() as f64;
    if n < 3.0 {
        return Err(tl!("Pick a polygon layer in the Layers pane first.").to_string());
    }
    let origin = all().fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    let [east, north] = degrees(origin[1]);
    let place = |p: &[f64; 2]| [(p[0] - origin[0]) * east, (p[1] - origin[1]) * north, 0.0];
    if all().map(place).any(|p| p[0].abs() > 20_000.0 || p[1].abs() > 20_000.0) {
        return Err(tl!("These are too far apart for one model: select fewer.").to_string());
    }
    let mut s = Solid::default();
    for (rings, h) in &shapes {
        let before: BTreeSet<u32> = s.faces.keys().copied().collect();
        for (k, r) in rings.iter().enumerate() {
            let mut r: Vec<V3> = r.iter().map(place).collect();
            r.dedup_by(|a, b| dist(*a, *b) < 0.01);
            if r.len() > 1 && dist(r[0], r[r.len() - 1]) < 0.01 {
                r.pop();
            }
            if r.len() > 2 {
                let had: BTreeSet<u32> = s.faces.keys().copied().collect();
                s.draw_ring(&r);
                // A courtyard is no part of it.
                if k > 0 {
                    let mid = Plane::new(r[0], UP);
                    let inner = s.faces.keys().copied().filter(|f| !had.contains(f)).filter(|f| {
                        let ring = s.faces.get(f).and_then(|f| f.rings.first()).map(|q| s.ring(q)).unwrap_or_default();
                        ring.len() == r.len() && ring.iter().all(|p| r.iter().any(|q| dist(*p, *q) < NEAR)) && mid.has(ring[0])
                    });
                    for f in inner.collect::<Vec<_>>() {
                        s.faces.remove(&f);
                    }
                }
            }
        }
        if *h > 0.01 {
            for f in s.faces.keys().copied().filter(|f| !before.contains(f)).collect::<Vec<_>>() {
                let way = s.plane(f).map_or(1.0, |p| p.n[2].signum());
                s.push(f, h * way);
            }
        }
    }
    if s.faces.is_empty() {
        return Err(tl!("Pick a polygon layer in the Layers pane first.").to_string());
    }
    // The place's own picture under them.
    let far = s.bounds(&s.used()).map_or(50.0, |[lo, hi]| lo.iter().chain(&hi).take(5).fold(0.0f64, |a, v| a.max(v.abs())));
    let half = LANDS.into_iter().find(|h| *h > far * 1.4).unwrap_or(1000.0);
    let land = Some(Land { half, high: false, own: None });
    app.ui.model3d.add(Model { name, origin: Some(origin), solid: s.tidy(), land, ..Model::default() });
    app.ui.model3d.set_tool(Tool::Push);
    Ok(())
}

/// The middle of the map's view, for a model with no place of its own.
fn map_middle(app: &RustGisApp) -> Option<[f64; 2]> {
    let e = rustgis_engine::cmd::workspace::view_extent(&app.session);
    let c = [(e.min_x + e.max_x) / 2.0, (e.min_y + e.max_y) / 2.0];
    (c.iter().all(|v| v.is_finite()) && c[1].abs() < 85.0).then_some(c)
}

/// Whether a file dropped or picked is for the tab: a 3D file while it is shown.
pub(crate) fn takes(app: &RustGisApp, name: &str) -> bool {
    let n = name.to_lowercase();
    (n.ends_with(".glb") || n.ends_with(".obj")) && crate::doctabs::works(app, crate::doctabs::Doc::Model3d)
}

/// Asks for a 3D file to stand in the model.
fn pick_file(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        // (What another picker was asked for isn't this file.)
        (app.ui.pending_layout_picture, app.ui.pending_picture) = (false, None);
        (app.ui.pending_open, app.ui.pending_csv) = (None, None);
        if let Some(snapshot) = &app.services.open_options {
            snapshot(&app.ui);
        }
        open("model");
    } else if let Some(path) = crate::dialogs::pick_open(&["glb", "obj"], tl!("3D models")) {
        let r = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| open_file(app, &path, &b));
        if let Err(e) = r {
            app.session.notify(e, true);
        }
    }
}

/// Stands a `.glb` or `.obj` in the model.
pub(crate) fn open_file(app: &mut RustGisApp, name: &str, bytes: &[u8]) -> Result<Value, String> {
    let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map_or(stem, |n| n.0).to_string();
    let scene = share::scene(bytes)?;
    // Little and plain, it is faces at once; else it stays as it came, its things apart.
    let small = scene.things.iter().map(|t| t.triangles.len()).sum::<usize>() < 3000 && scene.pictures.is_empty();
    let st = &mut app.ui.model3d;
    if st.models.is_empty() {
        st.add(Model { name: stem.clone(), ..Model::default() });
    }
    st.enter(None);
    let mut parts = BTreeSet::new();
    if small {
        let s = share::read(bytes)?;
        st.change(|m| {
            parts.insert(m.stand(&stem, s, model::Place::shift([0.0; 3])));
        });
    } else {
        let more = detail::model(scene, &stem);
        st.change(|m| {
            if m.solid.faces.is_empty() && m.parts.is_empty() {
                m.name.clone_from(&stem);
            }
            parts = m.take_in(more);
        });
    }
    // One thing is put in its place next; many stand as they are.
    let n = parts.len();
    if n == 1 {
        st.set_tool(Tool::Move);
        st.picked = Picked { parts, ..Picked::default() };
    } else {
        st.set_tool(Tool::Select);
    }
    (st.fit, st.drawn) = (true, view::Drawn::default());
    st.version += 1;
    Ok(json!({"name": stem, "things": n}))
}

// ------------------------------------------------------------------------------- what goes out

/// All of the model as one solid.
fn whole(app: &RustGisApp) -> Result<(String, World), String> {
    let m = app.ui.model3d.model().ok_or(tl!("There is no 3D model yet."))?;
    let w = m.world(None);
    if w.solid.faces.is_empty() && w.looks.is_empty() {
        return Err(tl!("There is no 3D model yet.").to_string());
    }
    Ok((m.name.clone(), w))
}

/// The model as it can stand on the map, whose ground can't be dug: what is dug is a patch of water,
/// or of soil, level with it.
fn above_ground(s: &Solid) -> Solid {
    let mut out = s.clone();
    let under =
        |f: &solid::Face| f.rings.iter().flatten().all(|k| s.p(*k)[2] < NEAR) && f.rings.iter().flatten().any(|k| s.p(*k)[2] < -NEAR);
    let wet = s.faces.values().any(|f| under(f) && f.paint == stuff::named("Water"));
    out.faces.retain(|_, f| !under(f));
    for pit in s.pits() {
        let from = out.points.len() as u32;
        out.points.extend(pit.iter().map(|p| [p[0], p[1], 0.02]));
        let ring = (from..out.points.len() as u32).collect();
        out.face(vec![ring], stuff::named(if wet { "Water" } else { "Soil" }));
    }
    out
}

/// The model stood on the map, as a point layer's own 3D model.
fn to_map(app: &mut RustGisApp) -> Result<(), String> {
    use base64::Engine as _;
    let (name, w) = whole(app)?;
    let s = above_ground(&w.solid);
    let origin = match app.ui.model3d.model().and_then(|m| m.origin) {
        Some(o) => o,
        None => map_middle(app).ok_or(tl!("The map shows no place to stand the model at."))?,
    };
    let [lo, hi] = w.bounds().ok_or(tl!("There is no 3D model yet."))?;
    // The layer stands a model with its middle on its point, its foot on the ground.
    let [east, north] = degrees(origin[1]);
    let at = |lo: V3, hi: V3| [origin[0] + (lo[0] + hi[0]) / 2.0 / east, origin[1] + (lo[1] + hi[1]) / 2.0 / north];
    let encode = |s: &Solid, looks: &[detail::Seen]| base64::engine::general_purpose::STANDARD.encode(share::glb(s, looks, &name, 1.0));
    let title = format!("{name} 3D");
    if w.looks.is_empty() {
        let [lo, hi] = s.bounds(&s.used()).ok_or(tl!("There is no 3D model yet."))?;
        app.run("layer.modelLayer", json!({"name": title, "data": encode(&s, &[]), "modelName": name, "at": at(lo, hi)}))?;
    } else {
        // So many triangles to a model, all of them on one layer: as one they would be too many.
        // What doesn't stand on the ground goes with the faces.
        let foot = |l: &detail::Seen| l.corners().iter().map(|c| c[2]).fold(f64::INFINITY, f64::min);
        let (low, high): (Vec<detail::Seen>, Vec<detail::Seen>) =
            w.looks.iter().map(detail::Seen::on_ground).filter(|l| !l.detail.tris.is_empty()).partition(|l| foot(l).abs() < 0.3);
        const MOST: usize = 50_000;
        let mut all: Vec<(Solid, Vec<detail::Seen>)> = Vec::new();
        let mut n = MOST;
        for l in low {
            n += l.detail.tris.len();
            if n > MOST {
                n = l.detail.tris.len();
                all.push((Solid::default(), Vec::new()));
            }
            all.last_mut().into_iter().for_each(|a| a.1.push(l.clone()));
        }
        if !s.faces.is_empty() || !high.is_empty() {
            all.push((s, high));
        }
        let mut places = Vec::new();
        let mut models = Vec::new();
        for (k, (s, looks)) in all.into_iter().enumerate() {
            let w = World { solid: s, looks, ..World::default() };
            let Some([lo, hi]) = w.bounds() else { continue };
            let own = format!("{name} {}", k + 1);
            places.push(json!({"at": at(lo, hi), "model": own}));
            models.push((own, encode(&w.solid, &w.looks)));
        }
        let id = app.run("layer.modelLayer", json!({"name": title, "places": places}))?["layer"].clone();
        for (own, data) in models {
            app.run("layer.modelImport", json!({"layer": id, "data": data, "name": own, "add": true}))?;
        }
    }
    // Near enough to see it, and tilted.
    let at = at(lo, hi);
    let far = dist(lo, hi).max(20.0) * 1.6;
    let _ = app.run("map.goToXY", json!({"lon": at[0], "lat": at[1], "scale": (far * 4.0).max(300.0).round()}));
    let _ = app.run("map.setPitch", json!({"pitch": 55}));
    crate::doctabs::leave(app);
    Ok(())
}

#[derive(Clone, Copy)]
enum To {
    Map,
    Layout,
    Document,
    Slide,
    Png,
    Glb,
    Obj,
    Stl,
}

fn send(app: &mut RustGisApp, to: To) -> Result<(), String> {
    let (name, w) = whole(app)?;
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { ' ' }).collect();
    let file = clean.trim().to_string();
    use crate::document::{Block, FILE_SOURCE, Kind, save};
    use base64::Engine as _;
    let picture = |app: &mut RustGisApp, w, h| view::photo(&mut app.ui.model3d, w, h);
    let base = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    match to {
        To::Map => return to_map(app),
        To::Layout => {
            let png = picture(app, 1920, 1200)?;
            crate::plotsend::image_to_layout(app, base(&png), 1200.0 / 1920.0)?;
        }
        To::Document => {
            let png = picture(app, 1920, 1200)?;
            let blocks = [
                Block { text: name, level: 2, ..Block::new(Kind::Heading) },
                Block { image: base(&png), size: (1920, 1200), map: FILE_SOURCE.into(), ..Block::new(Kind::Map) },
            ];
            app.ui.document.blocks.extend(blocks);
            crate::doctabs::open(app, crate::doctabs::Doc::Document);
        }
        To::Slide => {
            let png = picture(app, 1920, 1080)?;
            if app.session.project.presentations.is_empty() {
                app.run("presentation.new", json!({}))?;
            }
            let added = app.run("presentation.imagePage", json!({"title": name, "image": base(&png)}))?;
            if let Some(k) = added["page"].as_u64().and_then(|k| usize::try_from(k).ok()) {
                (app.docs.page, app.docs.step) = (k, 0);
            }
            crate::doctabs::open(app, crate::doctabs::Doc::Presentation);
        }
        To::Png => {
            let png = picture(app, 2400, 1500)?;
            save(app, &format!("{file}.png"), "png", tl!("3D Model"), png);
        }
        To::Glb => save(app, &format!("{file}.glb"), "glb", tl!("3D Model"), share::glb(&w.solid, &w.looks, &name, share::LINEAR)),
        To::Stl => save(app, &format!("{file}.stl"), "stl", tl!("3D Model"), share::stl(&w.solid, &w.looks)),
        To::Obj => {
            let (o, m) = share::obj(&w.solid, &w.looks, &file);
            save(app, &format!("{file}.obj"), "obj", tl!("3D Model"), o.into_bytes());
            save(app, &format!("{file}.mtl"), "mtl", tl!("3D Model"), m.into_bytes());
        }
    }
    Ok(())
}

fn new_name(st: &State) -> String {
    fmt("Model {n}", &[("n", &(st.models.len() + 1).to_string())])
}

/// The ways to begin a model.
fn makers(app: &mut RustGisApp, ui: &mut Ui) {
    if ui.button(tl!("Empty Model")).clicked() {
        let name = new_name(&app.ui.model3d);
        app.ui.model3d.add(Model { name, ..Model::default() });
        app.ui.model3d.set_tool(Tool::Rectangle);
        ui.close();
    }
    if ui.button(tl!("From the Map")).on_hover_text(tl!("The buildings selected in the active layer, with their heights")).clicked() {
        if let Err(e) = from_map(app) {
            app.session.notify(e, true);
        }
        ui.close();
    }
    if ui.button(tl!("Example House")).clicked() {
        app.ui.model3d.add(Model { name: tl!("Example House").to_string(), ..build::example() });
        app.ui.model3d.set_tool(Tool::Select);
        ui.close();
    }
    // (The menu beside a model's name has its own, into that model.)
    if app.ui.model3d.models.is_empty()
        && ui.button(tl!("Open a 3D File…")).on_hover_text(tl!("A .glb or .obj, with its pictures")).clicked()
    {
        pick_file(app);
        ui.close();
    }
}

// -------------------------------------------------------------------------------------- the keys

const TOOLS: [(Tool, &str, &str, &str, Key); 23] = [
    (
        Tool::Select,
        "m3_select",
        "Select",
        "Click a face or an edge; twice for its sides too, three times for all of it. Drag for a box",
        Key::Space,
    ),
    (Tool::Line, "m3_line", "Line", "Click from place to place; a closed loop is a face", Key::L),
    (Tool::Rectangle, "m3_rect", "Rectangle", "Two corners, on the ground or on a face", Key::R),
    (Tool::Circle, "m3_circle", "Circle", "Its middle, then its edge", Key::C),
    (Tool::Polygon, "m3_polygon", "Polygon", "Its middle, then a corner; type 8s for eight sides", Key::G),
    (Tool::Push, "m3_push", "Push/Pull", "Drag a face to raise it, sink it or cut through", Key::P),
    (Tool::Offset, "m3_offset", "Offset", "Drag from a face's sides for a second outline in or out", Key::F),
    (Tool::Move, "m3_move", "Move", "Drag what is picked, or an edge or a face; with Alt or Ctrl a copy, then type 4x for four", Key::M),
    (Tool::Rotate, "m3_rotate", "Rotate", "The middle, where to turn from, then to", Key::Q),
    (Tool::Scale, "m3_scale", "Scale", "Drag a grip of what is picked", Key::S),
    (Tool::Wall, "m3_wall", "Wall", "Click from corner to corner; Enter ends it. Type 3h for its height, 0.2t for its thickness", Key::W),
    (
        Tool::Building,
        "m3_building",
        "Building",
        "Its front from end to end: rooms, corridor and roof. Then type 40,9 for its size, 3s for its floors",
        Key::N,
    ),
    (Tool::Roof, "m3_roof", "Roof", "Click a level face; then type its height, or 2.5,0.8 for the overhang too", Key::U),
    (Tool::Stairs, "m3_stairs", "Stairs", "From their foot to where they end; type their height, or 3,1.2 for the width too", Key::J),
    (Tool::Insert, "m3_door", "Doors, Windows, Trees…", "Click where it stands; then type 0.9,2.1 for its size", Key::I),
    (Tool::Sign, "m3_sign", "Sign", "Write it in the menu beside the tool, then click a wall or the ground", Key::A),
    (Tool::Dig, "m3_dig", "Pond", "Draw its rim, then drag down in it; type 2,1.5 for the depth and the slope of the sides", Key::D),
    (Tool::Paint, "m3_paint", "Materials", "Click or drag over faces; with Shift all of the same material", Key::B),
    (Tool::Tape, "m3_tape", "Tape Measure", "Between two places", Key::T),
    (Tool::Eraser, "m3_eraser", "Eraser", "Click or drag over edges", Key::E),
    (Tool::Orbit, "m3_orbit", "Orbit", "Drag to turn around; with any tool, drag with the middle button", Key::O),
    (Tool::Pan, "m3_pan", "Pan", "Drag to slide; with any tool, drag with the right button", Key::H),
    (Tool::Walk, "m3_walk", "Walk", "Hold the button and move to walk and turn, or use the arrow keys", Key::K),
];

/// The tab's keys, taken before the map's.
pub(crate) fn keys(app: &mut RustGisApp, ctx: &egui::Context) {
    if !crate::doctabs::works(app, crate::doctabs::Doc::Model3d) || ctx.text_edit_focused() || app.ui.model3d.models.is_empty() {
        return;
    }
    // An open menu has the keys.
    if egui::Popup::is_any_open(ctx) {
        return;
    }
    let st = &mut app.ui.model3d;
    // Sizes: figures begin one, and letters only go on with it.
    let typing = !st.typed.is_empty();
    if st.act.is_some() || st.last.is_some() || st.ghost.is_some() {
        let text: String = ctx.input(|i| {
            let said = i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None });
            said.collect()
        });
        for c in text.chars() {
            // Khmer figures as they are typed on a Khmer keyboard.
            let c = match c {
                '០'..='៩' => char::from(b'0' + (c as u32 - '០' as u32) as u8),
                c => c,
            };
            let more = !st.typed.is_empty()
                && matches!(c, 's' | 'S' | 'x' | 'X' | '*' | 'h' | 'H' | 't' | 'T' | 'm' | 'M' | 'c' | 'C' | ' ' | ';');
            if (c.is_ascii_digit() || matches!(c, '.' | ',' | '-') || more) && st.typed.len() < 40 {
                st.typed.push(c);
            }
        }
    }
    let typing = typing || !st.typed.is_empty();
    let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if typing {
        // Taken from the map's own keys while a size is typed.
        for k in [Key::S, Key::X, Key::M, Key::C, Key::H, Key::T, Key::Space, Key::Minus, Key::Period, Key::Comma] {
            pressed(k);
        }
        if pressed(Key::Backspace) || pressed(Key::Delete) {
            st.typed.pop();
        }
        if pressed(Key::Escape) {
            st.typed.clear();
        }
        if !pressed(Key::Enter) {
            return;
        }
        // (A tool's key may follow at once.)
        st.take_size();
    }
    for k in [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9] {
        pressed(k);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Z)) {
        st.fit = true;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
        st.pick_all();
        st.tool = if matches!(st.tool, Tool::Move | Tool::Rotate | Tool::Scale) { st.tool } else { Tool::Select };
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G)) {
        st.explode();
    } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::G)) {
        st.group();
    }
    if pressed(Key::Delete) || pressed(Key::Backspace) {
        st.erase_picked();
    }
    if pressed(Key::Escape) {
        if st.act.is_some() {
            st.rest();
        } else if st.flight.take().is_some() {
        } else if !st.picked.is_empty() {
            st.picked.clear();
        } else if st.within.is_some() {
            st.enter(None);
        } else {
            st.set_tool(Tool::Select);
        }
    }
    if pressed(Key::Enter) && st.act.is_some() {
        if let Some(Act::Build { what, .. }) = &mut st.act {
            what.end();
        }
        st.finish();
    }
    for (tool, _, _, _, k) in TOOLS {
        if pressed(k) {
            st.set_tool(tool);
        }
    }
    // (Walking has the arrows itself.)
    if st.tool == Tool::Walk {
        return;
    }
    for (k, way) in [(Key::ArrowRight, 0), (Key::ArrowLeft, 1), (Key::ArrowUp, 2)] {
        if pressed(k) && st.act.as_ref().is_some_and(|a| a.from().is_some()) {
            st.lock = if st.lock == Some(way) { None } else { Some(way) };
        }
    }
    if pressed(Key::ArrowDown) {
        st.lock = None;
    }
}

// --------------------------------------------------------------------------------------- the tab

pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    land::taking(app, ui.ctx());
    let want = app.ui.model3d.model().and_then(|m| Some((m.origin?, m.land?)));
    let own = app.ui.model3d.model().and_then(|m| m.photo.clone());
    let lay = app.ui.model3d.lands.here.as_ref().map(|h| h.0);
    if let Some(e) = app.ui.model3d.lands.poll(want, own.as_ref()) {
        app.session.notify(tl!(e).to_string(), true);
    }
    // (A ground that comes later than it was asked for is drawn at once, not when the view next moves.)
    if app.ui.model3d.lands.here.as_ref().map(|h| h.0) != lay {
        app.ui.model3d.version += 1;
        // (The table is made to its ground.)
        app.ui.model3d.fit |= app.ui.model3d.room.is_some();
    }
    if app.ui.model3d.lands.waiting() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(6.0, 1.0);
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            ui.spacing_mut().interact_size.y = 20.0;
            if app.ui.model3d.models.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new(tl!("Build in 3D")).size(16.0).strong());
                ui.label(RichText::new(tl!("Draw a shape, then push or pull it into a building.")).color(t.text_dim));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| makers(app, ui));
                return;
            }
            view::bar(app, ui, &t);
            let room = ui.available_size();
            let all = Rect::from_min_size(ui.cursor().min, room);
            let foot = all.max.y - 22.0;
            view::canvas(app, ui, Rect::from_min_max(all.min, pos2(all.max.x, foot - 2.0)));
            view::status(&mut app.ui.model3d, ui, &t, Rect::from_min_max(pos2(all.min.x, foot), all.max));
            ui.allocate_rect(all, Sense::hover());
        });
    });
}
