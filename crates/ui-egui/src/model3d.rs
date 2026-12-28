//! The 3D Model tab ([`crate::doctabs::Doc::Model3d`]): shapes drawn on the ground or on a face and
//! pushed or pulled into buildings, with exact sizes typed as they are drawn. It starts from
//! nothing or from buildings picked on the map, in true metres east, north and up.
//!
//! [`solid`] keeps the faces and edges, [`tools`] is what each tool does, and [`eye`] the camera
//! and the picture.

mod eye;
mod solid;
#[cfg(test)]
mod tests;
mod tools;

use std::collections::{BTreeMap, BTreeSet};

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2,
};
use eye::{Camera, Eye, Shot};
use rustgis_engine::data::{Dataset, Geometry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use solid::{NEAR, Plane, Solid, V3, add, cross, dist, dot, len, mul, sub, unit};
use tools::{AXES, Act, Kind, Picked, PlaneOf, Snap, Tool, UP, metres};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::theme::Tokens;

/// The project's setting key.
pub(crate) const KEY: &str = "models3d";
const MOST_MODELS: usize = 50;
const UNDO: usize = 100;
/// The most buildings taken from the map at once.
const MOST_TAKEN: usize = 200;

/// East, north and up; and what is even with the model's own side.
const COLORS: [Color32; 4] =
    [Color32::from_rgb(214, 48, 49), Color32::from_rgb(30, 160, 70), Color32::from_rgb(40, 90, 220), Color32::from_rgb(190, 60, 190)];
const WALL: [u8; 3] = [240, 238, 230];
const PICKED: [u8; 3] = [140, 186, 240];
const UNDER: [u8; 3] = [214, 226, 240];
const INK: Color32 = Color32::from_rgb(38, 42, 48);
const BLUE: Color32 = Color32::from_rgb(20, 110, 230);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Model {
    pub name: String,
    /// The longitude and latitude its zero stands at, when it came from the map.
    pub origin: Option<[f64; 2]>,
    solid: Solid,
}

impl Model {
    pub(crate) fn faces(&self) -> usize {
        self.solid.faces.len()
    }
}

/// What a picture was made of, to make it again only when that changes.
#[derive(Clone, PartialEq)]
struct Made {
    version: u64,
    at: usize,
    camera: Camera,
    size: [usize; 2],
    act: Option<Act>,
    picked: Picked,
    under: Option<u32>,
}

struct Drawn {
    of: Made,
    solid: Solid,
    image: egui::TextureHandle,
    /// The lines in sight: from, to, and how they are drawn.
    lines: Vec<([Pos2; 2], Line)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Plain,
    /// Between a face seen and one not.
    Outline,
    /// Within what is round.
    Soft,
    Picked,
    Grid,
    Axis(usize),
}

#[derive(Default)]
pub struct State {
    pub(crate) models: Vec<Model>,
    pub(crate) at: usize,
    undo: Vec<(Vec<Model>, usize)>,
    redo: Vec<(Vec<Model>, usize)>,
    /// Goes up with each change.
    version: u64,
    camera: Camera,
    /// To be shown whole once the picture's size is known.
    fit: bool,
    tool: Tool,
    picked: Picked,
    act: Option<Act>,
    /// The last act done, which a size typed changes.
    last: Option<Act>,
    typed: String,
    /// The direction held to, by the arrow keys.
    lock: Option<usize>,
    /// Where the button went down.
    pressed: Option<Pos2>,
    /// The corner a box of picking began at.
    boxed: Option<Pos2>,
    /// The Eraser has already taken something this stroke.
    erasing: bool,
    sides: usize,
    drawn: Option<Drawn>,
    renaming: bool,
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

    /// Nothing under way, and nothing picked that is gone.
    fn rest(&mut self) {
        (self.act, self.pressed, self.boxed, self.lock) = (None, None, None, None);
        self.typed.clear();
        let Some(s) = self.models.get(self.at).map(|m| &m.solid) else { return self.picked.clear() };
        self.picked.edges.retain(|e| s.edges.contains(e));
        self.picked.faces.retain(|f| s.faces.contains_key(f));
    }

    fn solid(&self) -> Option<&Solid> {
        self.models.get(self.at).map(|m| &m.solid)
    }

    /// Changes the model shown, as one step to undo.
    fn change(&mut self, f: impl FnOnce(&mut Solid)) {
        if self.models.get(self.at).is_none() {
            return;
        }
        self.keep();
        f(&mut self.models[self.at].solid);
    }

    fn add(&mut self, m: Model) {
        if self.models.len() < MOST_MODELS {
            self.keep();
            self.models.push(m);
            self.show_model(self.models.len() - 1);
        }
    }

    fn show_model(&mut self, at: usize) {
        self.at = at;
        self.picked.clear();
        self.rest();
        self.last = None;
        self.fit = true;
        self.camera = Camera::default();
        self.version += 1;
    }

    fn set_tool(&mut self, tool: Tool) {
        self.rest();
        self.last = None;
        self.tool = tool;
        if self.sides == 0 {
            self.sides = 6;
        }
        // Drawing picks nothing; the tools that act on what is picked keep it.
        if !matches!(tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale | Tool::Orbit | Tool::Pan) {
            self.picked.clear();
        }
    }

    /// Ends what is under way, doing it.
    fn finish(&mut self) {
        let Some(a) = self.act.take() else { return };
        self.pressed = None;
        if !a.ready() {
            self.typed.clear();
            return;
        }
        self.commit(&a);
        // A line goes on from its end until it closes something.
        if let Act::Line { to, .. } = &a {
            let (before, now) = (self.undo.last().and_then(|u| u.0.get(self.at)), self.solid());
            let closed = before.zip(now).is_some_and(|(b, s)| {
                let was = b.solid.used().iter().any(|k| dist(b.solid.p(*k), *to) < NEAR);
                was || s.faces.len() > b.solid.faces.len()
            });
            if !closed {
                self.act = Some(Act::Line { from: *to, to: *to });
            }
        }
        self.last = Some(a);
        self.typed.clear();
        self.lock = None;
    }

    fn commit(&mut self, a: &Act) {
        if matches!(a, Act::Tape { .. }) {
            return;
        }
        self.change(|s| a.apply(s));
        let now = std::mem::take(&mut self.picked);
        if let Some(s) = self.solid() {
            self.picked = Picked {
                edges: now.edges.into_iter().filter(|e| s.edges.contains(e)).collect(),
                faces: now.faces.into_iter().filter(|f| s.faces.contains_key(f)).collect(),
            };
        }
    }

    /// Gives what is under way, or what was just done, the size typed.
    fn take_size(&mut self) {
        let text = std::mem::take(&mut self.typed);
        if self.act.as_ref().is_some_and(Act::ready) || !matches!(self.act, None | Some(Act::Line { .. })) {
            if self.act.as_mut().is_some_and(|a| a.size(&text)) {
                // Sides alone don't end it.
                if !text.trim_end().ends_with(['s', 'S']) {
                    self.finish();
                }
            }
            return;
        }
        let Some(mut a) = self.last.clone() else { return };
        if a.size(&text) && a.ready() && !matches!(a, Act::Tape { .. }) {
            let line = self.act.take();
            if let Some((models, at)) = self.undo.pop() {
                (self.models, self.at) = (models, at);
                self.commit(&a);
            }
            if let (Some(_), Act::Line { to, .. }) = (line, &a) {
                self.act = Some(Act::Line { from: *to, to: *to });
            }
            self.last = Some(a);
        }
    }

    fn erase_picked(&mut self) {
        let of = std::mem::take(&mut self.picked);
        if !of.is_empty() {
            self.change(|s| remove(s, &of));
        }
        self.last = None;
    }

    fn pick_all(&mut self) {
        if let Some(s) = self.solid() {
            self.picked = Picked { edges: s.edges.clone(), faces: s.faces.keys().copied().collect() };
        }
    }

    /// The directions offered from where an act began: the axes, and those of the side there.
    fn ways(&self) -> Vec<V3> {
        let mut out = AXES.to_vec();
        if let (Some(from), Some(s)) = (self.act.as_ref().and_then(Act::from), self.solid()) {
            let on = s.edges.iter().filter(|e| {
                let (a, b) = (s.p(e.0), s.p(e.1));
                let d = unit(sub(b, a));
                let t = dot(sub(from, a), d);
                t > -NEAR && t < dist(a, b) + NEAR && dist(from, add(a, mul(d, t))) < NEAR
            });
            for e in on {
                let d = unit(sub(s.p(e.1), s.p(e.0)));
                for d in [d, unit(cross(UP, d))] {
                    if len(d) > 0.5 && !out.iter().any(|o| len(cross(*o, d)) < 1e-3) && out.len() < 9 {
                        out.push(d);
                    }
                }
            }
        }
        out
    }
}

/// Takes edges and faces away.
fn remove(s: &mut Solid, of: &Picked) {
    for f in &of.faces {
        s.faces.remove(f);
    }
    for e in &of.edges {
        s.erase(*e);
    }
}

// -------------------------------------------------------------------------------- the project's

pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let s = &app.ui.model3d;
    let tidy = |m: &Model| json!(Model { solid: m.solid.tidy(), ..m.clone() });
    (!s.models.is_empty()).then(|| json!({"models": s.models.iter().map(tidy).collect::<Vec<_>>()}))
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
    let models: Vec<Model> = read.take(MOST_MODELS).map(|m| Model { solid: m.solid.tidy(), ..m }).collect();
    let version = app.ui.model3d.version + 1;
    app.ui.model3d = State { models, version, fit: true, ..State::default() };
}

// --------------------------------------------------------------------------------- from the map

/// Metres to a degree of longitude and of latitude, on WGS 84.
fn degrees(lat: f64) -> [f64; 2] {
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
    app.ui.model3d.add(Model { name, origin: Some(origin), solid: s.tidy() });
    app.ui.model3d.set_tool(Tool::Push);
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
        app.ui.model3d.add(Model { name: tl!("Example House").to_string(), origin: None, solid: tools::house() });
        app.ui.model3d.set_tool(Tool::Select);
        ui.close();
    }
}

// -------------------------------------------------------------------------------------- the keys

const TOOLS: [(Tool, &str, &str, &str, Key); 14] = [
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
    (Tool::Tape, "m3_tape", "Tape Measure", "Between two places", Key::T),
    (Tool::Eraser, "m3_eraser", "Eraser", "Click or drag over edges", Key::E),
    (Tool::Orbit, "m3_orbit", "Orbit", "Drag to turn around; with any tool, drag with the middle button", Key::O),
    (Tool::Pan, "m3_pan", "Pan", "Drag to slide; with any tool, drag with the right button", Key::H),
];

/// The tab's keys, taken before the map's.
pub(crate) fn keys(app: &mut RustGisApp, ctx: &egui::Context) {
    if !crate::doctabs::works(app, crate::doctabs::Doc::Model3d) || ctx.text_edit_focused() || app.ui.model3d.models.is_empty() {
        return;
    }
    let st = &mut app.ui.model3d;
    // Sizes: figures begin one, and letters only go on with it.
    let typing = !st.typed.is_empty();
    if st.act.is_some() || st.last.is_some() {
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
            let more = !st.typed.is_empty() && matches!(c, 's' | 'S' | 'x' | 'X' | '*' | 'm' | 'M' | 'c' | 'C' | ' ' | ';');
            if (c.is_ascii_digit() || matches!(c, '.' | ',' | '-') || more) && st.typed.len() < 40 {
                st.typed.push(c);
            }
        }
    }
    let typing = typing || !st.typed.is_empty();
    let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if typing {
        // Taken from the map's own keys while a size is typed.
        for k in [Key::S, Key::X, Key::M, Key::C, Key::Space, Key::Minus, Key::Period, Key::Comma] {
            pressed(k);
        }
        if pressed(Key::Backspace) || pressed(Key::Delete) {
            st.typed.pop();
        }
        if pressed(Key::Enter) {
            st.take_size();
        }
        if pressed(Key::Escape) {
            st.typed.clear();
        }
        return;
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
    if pressed(Key::Delete) || pressed(Key::Backspace) {
        st.erase_picked();
    }
    if pressed(Key::Escape) {
        if st.act.is_some() {
            st.rest();
        } else if !st.picked.is_empty() {
            st.picked.clear();
        } else {
            st.set_tool(Tool::Select);
        }
    }
    if pressed(Key::Enter) && st.act.is_some() {
        st.finish();
    }
    for (k, way) in [(Key::ArrowRight, 0), (Key::ArrowLeft, 1), (Key::ArrowUp, 2)] {
        if pressed(k) && st.act.as_ref().is_some_and(|a| a.from().is_some()) {
            st.lock = if st.lock == Some(way) { None } else { Some(way) };
        }
    }
    if pressed(Key::ArrowDown) {
        st.lock = None;
    }
    for (tool, _, _, _, k) in TOOLS {
        if pressed(k) {
            st.set_tool(tool);
        }
    }
}

// --------------------------------------------------------------------------------------- the tab

pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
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
            bar(app, ui, &t);
            let room = ui.available_size();
            let whole = Rect::from_min_size(ui.cursor().min, room);
            let foot = whole.max.y - 22.0;
            canvas(app, ui, Rect::from_min_max(whole.min, pos2(whole.max.x, foot - 2.0)));
            status(&mut app.ui.model3d, ui, &t, Rect::from_min_max(pos2(whole.min.x, foot), whole.max));
            ui.allocate_rect(whole, Sense::hover());
        });
    });
}

fn bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        let st = &mut app.ui.model3d;
        let names: Vec<String> = st.models.iter().map(|m| m.name.clone()).collect();
        if st.renaming {
            let name = &mut st.models[st.at].name;
            let r = ui.add(egui::TextEdit::singleline(name).desired_width(120.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Name")));
            r.request_focus();
            if r.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape)) {
                (st.renaming, st.version) = (false, st.version + 1);
            }
        } else {
            let mut at = st.at;
            let now = names.get(at).cloned().unwrap_or_default();
            let r = egui::ComboBox::from_id_salt("model3d_which").width(110.0).truncate().selected_text(now).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut at, i, n);
                }
                ui.separator();
                if ui.button(tl!("Rename")).clicked() {
                    st.renaming = true;
                }
                if ui.button(tl!("Duplicate")).clicked() {
                    let mut m = st.models[st.at].clone();
                    m.name = format!("{} 2", m.name);
                    st.add(m);
                    at = st.at;
                }
                if ui.button(tl!("Delete")).clicked() {
                    st.keep();
                    st.models.remove(st.at);
                    at = st.at.min(st.models.len().saturating_sub(1));
                    st.show_model(at);
                }
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Model")));
            if at != st.at {
                st.show_model(at);
            }
        }
        ui.menu_button("+", |ui| {
            ui.set_min_width(140.0);
            makers(app, ui);
        })
        .response
        .on_hover_text(tl!("New Model"));
        ui.separator();
        let st = &mut app.ui.model3d;
        for (i, (tool, icon, name, tip, key)) in TOOLS.into_iter().enumerate() {
            if matches!(i, 1 | 5 | 10 | 12) {
                ui.separator();
            }
            let on = st.tool == tool;
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(name)));
            if on || resp.hovered() {
                ui.painter().rect_filled(r, 4.0, if on { t.accent.gamma_multiply(0.28) } else { t.hover });
            }
            crate::icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), icon, t.text, t.accent);
            let resp = resp.on_hover_ui(|ui| {
                ui.label(RichText::new(format!("{} ({})", tl!(name), key.name())).strong());
                ui.label(tl!(tip));
            });
            if resp.clicked() {
                st.set_tool(tool);
            }
        }
        ui.separator();
        for (sign, tip, redo) in [("↶", "Undo", false), ("↷", "Redo", true)] {
            if ui.add_enabled(st.can_undo(redo), egui::Button::new(sign)).on_hover_text(tl!(tip)).clicked() {
                st.undo(redo);
            }
        }
        ui.separator();
        if ui.button("⛶").on_hover_text(tl!("Show All")).clicked() {
            st.fit = true;
        }
        ui.menu_button(tl!("View"), |ui| {
            use std::f64::consts::{FRAC_PI_2, PI};
            for (name, round, above) in [
                ("Corner", -1.05, 0.5),
                ("Top", -FRAC_PI_2, FRAC_PI_2),
                ("Front (South)", -FRAC_PI_2, 0.0),
                ("Back (North)", FRAC_PI_2, 0.0),
                ("Left (West)", PI, 0.0),
                ("Right (East)", 0.0, 0.0),
            ] {
                if ui.button(tl!(name)).clicked() {
                    (st.camera.round, st.camera.above) = (round, above);
                    st.camera.flat = name != "Corner";
                    st.fit = true;
                    ui.close();
                }
            }
            ui.separator();
            let mut deep = !st.camera.flat;
            if ui.checkbox(&mut deep, tl!("Perspective")).changed() {
                st.camera.flat = !deep;
            }
        });
    });
}

/// Under the picture: what to do, what is picked, and the size, which can be typed.
fn status(st: &mut State, ui: &mut Ui, t: &Tokens, rect: Rect) {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.set_clip_rect(rect);
    let said = st.act.as_ref().filter(|a| a.ready()).or(st.last.as_ref().filter(|_| !matches!(st.act, Some(ref a) if a.ready())));
    let (name, size) = said.map_or(("Size", String::new()), Act::says);
    let width = ui.painter().layout_no_wrap(tl!(name).to_string(), FontId::proportional(12.0), t.text).size().x;
    let boxed = Rect::from_min_max(pos2(rect.max.x - 118.0, rect.min.y + 1.0), pos2(rect.max.x - 1.0, rect.max.y - 1.0));
    let left = boxed.min.x - width - 6.0;
    let words = if st.picked.is_empty() {
        TOOLS.iter().find(|q| q.0 == st.tool).map(|q| tl!(q.3).to_string()).unwrap_or_default()
    } else {
        about(st)
    };
    let room = Rect::from_min_max(rect.min, pos2((left - 8.0).max(rect.min.x), rect.max.y));
    if room.width() > 60.0 {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)));
        ui.add(egui::Label::new(RichText::new(words).size(12.0).color(t.text_dim)).truncate());
    }
    let p = ui.painter();
    p.text(pos2(left, rect.center().y), Align2::LEFT_CENTER, tl!(name), FontId::proportional(12.0), t.text_dim);
    let typing = !st.typed.is_empty();
    p.rect(boxed, 4.0, t.pane, Stroke::new(1.0, if typing { t.accent } else { t.border }), egui::StrokeKind::Inside);
    let text = if typing { format!("{}|", st.typed) } else { size };
    p.with_clip_rect(boxed).text(boxed.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(12.5), t.text);
    let r = ui.interact(boxed, egui::Id::unique("model3d_size"), Sense::hover());
    r.on_hover_text(tl!("Just type while drawing, or right after: 5 or 5,3 in metres (also cm, mm), then Enter"));
}

/// What is picked, in words: its length, area or volume.
fn about(st: &State) -> String {
    let Some(s) = st.solid() else { return String::new() };
    let of = &st.picked;
    let area = |v: f64| format!("{v:.2} m²");
    match (of.faces.len(), of.edges.len()) {
        (0, 1) => of.edges.iter().map(|e| fmt("Edge: {n}", &[("n", &metres(dist(s.p(e.0), s.p(e.1))))])).collect(),
        (1, _) => of.faces.iter().map(|f| fmt("Face: {n}", &[("n", &area(s.area(*f)))])).collect(),
        (0, n) => fmt("{n} edges", &[("n", &n.to_string())]),
        (n, _) => {
            let mut out = fmt("{n} faces, {a}", &[("n", &n.to_string()), ("a", &area(of.faces.iter().map(|f| s.area(*f)).sum()))]);
            if let Some(v) = s.volume(&of.faces) {
                out += ", ";
                out += &fmt("volume {v}", &[("v", &format!("{v:.2} m³"))]);
            }
            if let Some([a, b]) = s.bounds(&of.points(s)) {
                out += &format!(" ({:.2} × {:.2} × {:.2} m)", b[0] - a[0], b[1] - a[1], b[2] - a[2]);
            }
            out
        }
    }
}

// ----------------------------------------------------------------------------------- the picture

/// The picture's place, with its corner taken off.
fn local(rect: Rect, p: Pos2) -> [f64; 2] {
    [f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)]
}

fn canvas(app: &mut RustGisApp, ui: &mut Ui, rect: Rect) {
    if rect.width() < 40.0 || rect.height() < 40.0 {
        return;
    }
    let st = &mut app.ui.model3d;
    let r = ui.interact(rect, egui::Id::unique("model3d_canvas"), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, tl!("3D Model")));
    if st.fit {
        st.fit = false;
        let b = st.solid().and_then(|s| s.bounds(&s.used())).unwrap_or([[0.0, 0.0, 0.0], [14.0, 10.0, 4.0]]);
        st.camera.fit(b, f64::from(rect.width()), f64::from(rect.height()));
    }
    let size = [f64::from(rect.width()), f64::from(rect.height())];
    look_around(st, ui, &r, rect);
    let eye = st.camera.over(size[0], size[1]);
    let at = r.hover_pos().or_else(|| ui.input(|i| i.pointer.interact_pos()).filter(|_| r.dragged()));
    let q = at.and_then(|p| {
        let s = st.models.get(st.at).map(|m| &m.solid)?;
        let through = match &st.act {
            Some(Act::Move { of, .. } | Act::Rotate { of, .. } | Act::Scale { of, .. }) => of.faces.clone(),
            Some(Act::Push { face, .. }) => BTreeSet::from([*face]),
            _ => BTreeSet::new(),
        };
        let from = st.act.as_ref().and_then(Act::from);
        let ways = st.ways();
        Some((p, tools::snap(s, &eye, local(rect, p), from, &ways, st.lock, &through)?))
    });
    let mut even = None;
    if let (Some((p, q)), Some(mut a)) = (&q, st.act.take()) {
        // (Held still once a size is typed.)
        if st.typed.is_empty()
            && let Some(s) = st.solid()
        {
            even = a.follow(s, &eye, local(rect, *p), q);
        }
        if let Act::Move { copy, .. } | Act::Rotate { copy, .. } = &mut a {
            *copy = ui.input(|i| i.modifiers.alt || i.modifiers.ctrl || i.modifiers.command);
        }
        st.act = Some(a);
    }
    pointer(st, ui, &r, rect, &eye, q.as_ref());
    picture(st, ui, rect, &eye, q.as_ref().map(|q| &q.1));
    marks(st, ui, rect, &eye, q.as_ref(), even);
    if r.hovered() {
        ui.ctx().set_cursor_icon(match st.tool {
            Tool::Select => CursorIcon::Default,
            Tool::Orbit => CursorIcon::Move,
            Tool::Pan => CursorIcon::Grab,
            _ => CursorIcon::Crosshair,
        });
    }
}

/// Turning, sliding and coming nearer, with any tool.
fn look_around(st: &mut State, ui: &Ui, r: &egui::Response, rect: Rect) {
    let c = &mut st.camera;
    let eye = c.over(f64::from(rect.width()), f64::from(rect.height()));
    let (shift, wheel, pinch, fingers) = ui.input(|i| {
        let over = i.pointer.hover_pos().is_some_and(|p| rect.contains(p));
        (i.modifiers.shift, if over { i.smooth_scroll_delta().y } else { 0.0 }, i.zoom_delta(), i.multi_touch())
    });
    let d = r.drag_delta();
    let (dx, dy) = (f64::from(d.x), f64::from(d.y));
    let slide = |c: &mut Camera, dx: f64, dy: f64| {
        let g = eye.grain(c.target);
        c.target = add(c.target, add(mul(eye.right, -dx / g), mul(eye.up, dy / g)));
    };
    if let Some(m) = fingers {
        slide(c, f64::from(m.translation_delta.x), f64::from(m.translation_delta.y));
        c.round -= f64::from(m.rotation_delta);
        st.act = None;
        st.pressed = None;
    } else if r.dragged_by(PointerButton::Middle) && !shift || (st.tool == Tool::Orbit && r.dragged_by(PointerButton::Primary)) {
        c.turn(dx, dy);
    } else if r.dragged_by(PointerButton::Middle)
        || r.dragged_by(PointerButton::Secondary)
        || (st.tool == Tool::Pan && r.dragged_by(PointerButton::Primary))
    {
        slide(c, dx, dy);
    }
    let near = f64::from((-wheel * 0.0035).exp() / pinch);
    let c = &mut st.camera;
    if (near - 1.0).abs() > 1e-4
        && let Some(p) = r.hover_pos().or(fingers.map(|m| m.center_pos))
    {
        let far = (c.far * near).clamp(0.3, 20_000.0);
        let k = far / c.far;
        let [x, y] = local(rect, p);
        // What is under the pointer stays there.
        let on = st.models.get(st.at).and_then(|m| m.solid.hit(&eye, x, y, &BTreeSet::new())).map(|h| h.1);
        let on = on.or_else(|| eye.meet(x, y, &Plane::new([0.0; 3], UP)).filter(|p| dist(*p, c.target) < c.far * 6.0));
        let on = on.or_else(|| eye.meet(x, y, &Plane::new(c.target, eye.fore)));
        if let Some(on) = on {
            c.target = add(on, mul(sub(c.target, on), k));
        }
        c.far = far;
    }
}

/// What the pointer's button does with the tool in hand.
fn pointer(st: &mut State, ui: &Ui, r: &egui::Response, rect: Rect, eye: &Eye, q: Option<&(Pos2, Snap)>) {
    let (down, up, held, shift) = ui.input(|i| {
        let b = PointerButton::Primary;
        (i.pointer.button_pressed(b), i.pointer.button_released(b), i.pointer.button_down(b), i.modifiers.shift)
    });
    let mine = r.hovered() || r.dragged() || r.is_pointer_button_down_on();
    if matches!(st.tool, Tool::Orbit | Tool::Pan) {
        return;
    }
    if st.tool == Tool::Select {
        return select(st, ui, r, rect, eye, q, shift);
    }
    if st.tool == Tool::Eraser {
        if !held {
            st.erasing = false;
        } else if mine
            && let Some((p, _)) = q
            && let Some(s) = st.solid()
            && let [x, y] = local(rect, *p)
            && let Some((e, _)) = tools::edge_at(s, eye, x, y, 7.0)
        {
            // One stroke is one step to undo.
            if !std::mem::replace(&mut st.erasing, true) {
                st.keep();
            }
            st.version += 1;
            let at = st.at;
            st.models[at].solid.erase(e);
            ui.ctx().request_repaint();
        }
        return;
    }
    let Some((p, q)) = q.copied() else { return };
    if down && mine {
        match &mut st.act {
            None => {
                st.act = begin(st, eye, local(rect, p), &q);
                (st.last, st.pressed) = (None, st.act.is_some().then_some(p));
                st.typed.clear();
            }
            Some(Act::Rotate { plane, start: start @ None, .. }) => {
                let d = sub(q.p, plane.0.at);
                let d = sub(d, mul(plane.0.n, dot(d, plane.0.n)));
                if len(d) > NEAR {
                    *start = Some(d);
                }
            }
            Some(_) => st.finish(),
        }
    } else if up
        && let Some(from) = st.pressed.take()
        && from.distance(p) > 6.0
    {
        // Dragged, not clicked: it ends where it is let go.
        if let Some(Act::Rotate { plane, start: start @ None, .. }) = &mut st.act {
            *start = Some(sub(q.p, plane.0.at)).filter(|d| len(*d) > NEAR);
        } else {
            st.finish();
        }
    }
}

/// The act a tool begins at a place.
fn begin(st: &mut State, eye: &Eye, [x, y]: [f64; 2], q: &Snap) -> Option<Act> {
    let s = st.models.get(st.at).map(|m| &m.solid)?;
    // What a tool acts on: what is picked, else what is under the pointer.
    let picked = || {
        if !st.picked.is_empty() {
            return Some(st.picked.clone());
        }
        let mut of = Picked::default();
        match (tools::edge_at(s, eye, x, y, 6.0), q.face) {
            (Some((e, _)), _) => of.edges.insert(e),
            (None, Some(f)) => of.faces.insert(f),
            _ => return None,
        };
        Some(of)
    };
    let sheet = || tools::canvas(s, eye, q);
    Some(match st.tool {
        Tool::Line => Act::Line { from: q.p, to: q.p },
        Tool::Tape => Act::Tape { from: q.p, to: q.p },
        Tool::Rectangle => Act::Rectangle { plane: PlaneOf(sheet()), a: 0.0, b: 0.0 },
        Tool::Circle => Act::Round { plane: PlaneOf(sheet()), r: 0.0, sides: 24 },
        Tool::Polygon => Act::Round { plane: PlaneOf(sheet()), r: 0.0, sides: st.sides },
        Tool::Push => {
            let (face, hit) = s.hit(eye, x, y, &BTreeSet::new())?;
            let n = s.plane(face)?.n;
            let n = if dot(n, eye.fore) > 0.0 { mul(n, -1.0) } else { n };
            Act::Push { face, hit, n, by: 0.0, stops: tools::stops(s, face, n, hit) }
        }
        Tool::Offset => Act::Offset { face: q.face?, by: 0.0 },
        Tool::Move => {
            let of = picked()?;
            st.picked = of.clone();
            Act::Move { of, from: q.p, to: q.p, copy: false, times: 1 }
        }
        Tool::Rotate => {
            let mut of = picked()?;
            // One face or edge alone is seldom meant to turn: all it belongs to is.
            if st.picked.is_empty() {
                of = Picked::whole(s, of.points(s).first().copied()?);
            }
            let mut plane = sheet();
            // Upright, or lying in the face clicked.
            if plane.n[2].abs() > 0.02 || q.face.is_none() {
                plane = Plane::new(q.p, UP);
            }
            st.picked = of.clone();
            Act::Rotate { of, plane: PlaneOf(plane), start: None, angle: 0.0, copy: false, times: 1 }
        }
        Tool::Scale => {
            if st.picked.is_empty() {
                let of = picked()?;
                st.picked = Picked::whole(s, of.points(s).first().copied()?);
                return None;
            }
            let b = s.bounds(&st.picked.points(s))?;
            let near = |p: V3| eye.see(p).map_or(f64::INFINITY, |q| (q[0] - x).hypot(q[1] - y));
            let grip = tools::grips(b).into_iter().filter(|g| near(g.0) < 12.0).min_by(|a, b| near(a.0).total_cmp(&near(b.0)));
            let Some((grip, base, ways)) = grip else {
                st.picked.clear();
                return None;
            };
            Act::Scale { of: st.picked.clone(), base, grip, ways, k: 1.0 }
        }
        Tool::Select | Tool::Eraser | Tool::Orbit | Tool::Pan => return None,
    })
}

fn select(st: &mut State, ui: &Ui, r: &egui::Response, rect: Rect, eye: &Eye, q: Option<&(Pos2, Snap)>, shift: bool) {
    if r.drag_started_by(PointerButton::Primary) {
        st.boxed = ui.input(|i| i.pointer.press_origin());
    }
    let Some(s) = st.models.get(st.at).map(|m| &m.solid) else { return };
    if let (Some(from), Some(to)) = (st.boxed, ui.input(|i| i.pointer.interact_pos())) {
        let b = Rect::from_two_pos(from, to).intersect(rect);
        // Rightward only what is all within; leftward whatever it touches.
        let whole = to.x >= from.x;
        ui.painter().rect_filled(b, 0.0, BLUE.gamma_multiply(0.10));
        if !r.dragged() {
            st.boxed = None;
            let on = |a: V3, b2: V3| {
                let Some([p, q]) = eye.line(a, b2) else { return false };
                let at = |t: f64| rect.min + vec2((p[0] + (q[0] - p[0]) * t) as f32, (p[1] + (q[1] - p[1]) * t) as f32);
                if whole { b.contains(at(0.0)) && b.contains(at(1.0)) } else { (0..=40).any(|k| b.contains(at(f64::from(k) / 40.0))) }
            };
            let edges: BTreeSet<(u32, u32)> = s.edges.iter().filter(|e| on(s.p(e.0), s.p(e.1))).copied().collect();
            let sides =
                |f: &solid::Face| f.rings.iter().flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()]))).collect::<Vec<_>>();
            let has = |f: &solid::Face| {
                let mut e = sides(f).into_iter().map(|(a, b)| edges.contains(&(a.min(b), a.max(b))));
                if whole { e.all(|v| v) } else { e.any(|v| v) }
            };
            let faces = s.faces.iter().filter(|(_, f)| has(f)).map(|(k, _)| *k).collect();
            let new = Picked { edges, faces };
            if shift {
                st.picked.edges.extend(new.edges);
                st.picked.faces.extend(new.faces);
            } else {
                st.picked = new;
            }
        }
        return;
    }
    if !r.clicked() {
        return;
    }
    let Some((p, q)) = q else { return };
    let [x, y] = local(rect, *p);
    let edge = tools::edge_at(s, eye, x, y, 6.0).map(|e| e.0);
    let mut new = Picked::default();
    let start = edge.map(|e| e.0).or_else(|| q.face.and_then(|f| s.faces.get(&f)).map(|f| f.rings[0][0]));
    if r.triple_clicked() {
        new = start.map(|k| Picked::whole(s, k)).unwrap_or_default();
    } else if let Some(e) = edge {
        new.edges.insert(e);
        if r.double_clicked() {
            new.faces.extend(s.faces_at(e));
        }
    } else if let Some(f) = q.face {
        new.faces.insert(f);
        if r.double_clicked() {
            let rings = &s.faces[&f].rings;
            new.edges
                .extend(rings.iter().flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()]))).map(|(a, b)| (a.min(b), a.max(b))));
        }
    }
    if shift {
        for e in new.edges {
            if !st.picked.edges.remove(&e) {
                st.picked.edges.insert(e);
            }
        }
        for f in new.faces {
            if !st.picked.faces.remove(&f) {
                st.picked.faces.insert(f);
            }
        }
    } else {
        st.picked = new;
    }
}

/// The model as it is, or as the act under way would make it.
fn picture(st: &mut State, ui: &Ui, rect: Rect, eye: &Eye, q: Option<&Snap>) {
    let size = [rect.width() as usize, rect.height() as usize];
    let under = match (st.tool, &st.act) {
        (Tool::Push | Tool::Offset, None) => q.and_then(|q| q.face),
        _ => None,
    };
    let act = st.act.clone().filter(Act::ready);
    let of = Made { version: st.version, at: st.at, camera: st.camera, size, act, picked: st.picked.clone(), under };
    if st.drawn.as_ref().is_none_or(|d| d.of != of) {
        let Some(mut s) = st.solid().cloned() else { return };
        if let Some(a) = &of.act {
            a.apply(&mut s);
        }
        let paint = |k: u32| {
            if of.picked.faces.contains(&k) {
                PICKED
            } else if of.under == Some(k) {
                UNDER
            } else {
                WALL
            }
        };
        let shot = Shot::take(&s, eye, &paint);
        let image = egui::ColorImage::from_rgba_unmultiplied([shot.w, shot.h], &shot.rgba);
        let image = match st.drawn.take() {
            Some(mut d) => {
                d.image.set(image, egui::TextureOptions::LINEAR);
                d.image
            }
            None => ui.ctx().load_texture("model3d", image, egui::TextureOptions::LINEAR),
        };
        let lines = lines(&s, eye, &shot, &of.picked);
        st.drawn = Some(Drawn { of, solid: s, image, lines });
    }
    let Some(d) = &st.drawn else { return };
    let p = ui.painter().with_clip_rect(rect);
    // The sky, down to where the ground begins.
    let sky = (Color32::from_rgb(176, 205, 230), Color32::from_rgb(232, 240, 246));
    let ground = Color32::from_rgb(226, 228, 220);
    let line = eye.horizon().map_or(if eye.fore[2] < -0.02 { rect.min.y } else { rect.max.y }, |y| rect.min.y + y as f32);
    let line = line.clamp(rect.min.y, rect.max.y);
    let mut mesh = egui::Mesh::default();
    for (y, c) in [(rect.min.y, sky.0), (line, sky.1)] {
        mesh.colored_vertex(pos2(rect.min.x, y), c);
        mesh.colored_vertex(pos2(rect.max.x, y), c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(mesh);
    p.rect_filled(Rect::from_min_max(pos2(rect.min.x, line), rect.max), 0.0, ground);
    let draw = |of: &dyn Fn(Line) -> Option<Stroke>| {
        p.extend(d.lines.iter().filter_map(|(l, k)| Some(Shape::line_segment(l.map(|q| q + rect.min.to_vec2()), of(*k)?))));
    };
    draw(&|k| match k {
        Line::Grid => Some(Stroke::new(1.0, Color32::from_black_alpha(18))),
        Line::Axis(k) => Some(Stroke::new(1.3, COLORS[k])),
        _ => None,
    });
    p.image(
        d.image.id(),
        Rect::from_min_size(rect.min, vec2(size[0] as f32, size[1] as f32)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    draw(&|k| match k {
        Line::Plain => Some(Stroke::new(1.1, INK)),
        Line::Outline => Some(Stroke::new(2.0, INK)),
        Line::Soft => Some(Stroke::new(1.0, INK.gamma_multiply(0.16))),
        Line::Picked => Some(Stroke::new(2.4, BLUE)),
        _ => None,
    });
}

/// The lines in sight: the ground's grid, the axes and the edges.
fn lines(s: &Solid, eye: &Eye, shot: &Shot, picked: &Picked) -> Vec<([Pos2; 2], Line)> {
    let mut out = Vec::new();
    let mut put = |a: V3, b: V3, kind: Line| out.extend(shot.seen(eye, a, b).into_iter().map(|l| (l.map(|q| pos2(q[0], q[1])), kind)));
    if eye.fore[2] < -0.05 {
        let mid = [eye.at[0] + eye.fore[0] * eye.at[2].abs().min(400.0), eye.at[1] + eye.fore[1] * eye.at[2].abs().min(400.0), 0.0];
        let grain = eye.grain(mid);
        let gap = [1.0, 5.0, 10.0, 50.0, 100.0, 500.0, 1000.0].into_iter().find(|g| g * grain > 14.0).unwrap_or(5000.0);
        let (cx, cy) = ((mid[0] / gap).round() * gap, (mid[1] / gap).round() * gap);
        let n = 24;
        let far = gap * f64::from(n);
        for k in -n..=n {
            let v = f64::from(k) * gap;
            // (The axes are drawn there.)
            if (cy + v).abs() > 1e-9 {
                put([cx - far, cy + v, 0.0], [cx + far, cy + v, 0.0], Line::Grid);
            }
            if (cx + v).abs() > 1e-9 {
                put([cx + v, cy - far, 0.0], [cx + v, cy + far, 0.0], Line::Grid);
            }
        }
    }
    for (k, d) in AXES.iter().enumerate() {
        put([0.0; 3], mul(*d, 2000.0), Line::Axis(k));
    }
    // Each edge's faces: which way each faces the eye, and which way it lies from the edge.
    let mut at: BTreeMap<(u32, u32), Vec<(V3, V3)>> = BTreeMap::new();
    for (id, f) in &s.faces {
        let Some(p) = s.plane(*id) else { continue };
        let n = if dot(p.n, sub(eye.at, p.at)) < 0.0 { mul(p.n, -1.0) } else { p.n };
        for r in &f.rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                let (pa, pb) = (s.p(a), s.p(b));
                let inward = unit(cross(p.n, sub(pb, pa)));
                let near = add(solid::mid(pa, pb), mul(inward, 1e-3));
                let inward = if s.covers(*id, &p, near) { inward } else { mul(inward, -1.0) };
                at.entry((a.min(b), a.max(b))).or_default().push((n, inward));
            }
        }
    }
    for e in &s.edges {
        let (a, b) = (s.p(e.0), s.p(e.1));
        let kind = match at.get(e).map(Vec::as_slice) {
            _ if picked.edges.contains(e) => Line::Picked,
            Some([p, q]) => {
                // Where both faces lie to one side of the edge, as the eye sees it, the shape ends.
                let across = cross(sub(b, a), sub(solid::mid(a, b), eye.at));
                if dot(p.1, across) * dot(q.1, across) > 0.0 {
                    Line::Outline
                } else if (0.96..0.99999).contains(&dot(p.0, q.0)) {
                    Line::Soft
                } else {
                    Line::Plain
                }
            }
            _ => Line::Plain,
        };
        put(a, b, kind);
    }
    out
}

/// What is said over the picture: the place meant, the way it keeps to, and the size.
fn marks(st: &State, ui: &Ui, rect: Rect, eye: &Eye, q: Option<&(Pos2, Snap)>, even: Option<&'static str>) {
    let p = ui.painter().with_clip_rect(rect);
    let to = |v: V3| eye.see(v).map(|q| rect.min + vec2(q[0] as f32, q[1] as f32));
    let line = |a: V3, b: V3| eye.line(a, b).map(|l| l.map(|q| rect.min + vec2(q[0] as f32, q[1] as f32)));
    let north = [0.0, st.camera.far * 0.45, 0.0];
    if eye.fore[2] < -0.05
        && st.solid().is_none_or(|s| s.clear(eye, north))
        && let Some(n) = to(north)
    {
        p.text(n, Align2::CENTER_BOTTOM, tl!("N"), FontId::proportional(12.0), COLORS[1]);
    }
    if let Some(from) = st.boxed
        && let Some(at) = ui.input(|i| i.pointer.interact_pos())
    {
        p.rect_stroke(Rect::from_two_pos(from, at), 0.0, Stroke::new(1.0, BLUE), egui::StrokeKind::Middle);
    }
    let s = st.solid();
    let ways = st.ways();
    if let Some(from) = st.act.as_ref().and_then(Act::from)
        && let Some(k) = st.lock.or(match q.map(|q| q.1.kind) {
            Some(Kind::Along(k)) => Some(k),
            _ => None,
        })
        && let Some(d) = ways.get(k)
        && let Some(l) = line(sub(from, mul(*d, 500.0)), add(from, mul(*d, 500.0)))
    {
        p.extend(egui::Shape::dashed_line(&l, Stroke::new(1.2, COLORS[k.min(3)]), 5.0, 4.0));
    }
    let shown = st.act.as_ref().or(st.last.as_ref());
    match shown {
        Some(Act::Tape { from, to: end }) => {
            if let Some([a, b]) = line(*from, *end) {
                p.line_segment([a, b], Stroke::new(1.6, INK));
                for e in [a, b] {
                    p.circle_filled(e, 3.0, INK);
                }
                tag(&p, a + (b - a) * 0.5 - vec2(0.0, 14.0), &metres(dist(*from, *end)));
            }
        }
        Some(Act::Rotate { plane, start, .. }) if st.act.is_some() => {
            let o = plane.0.at;
            let r = 46.0 / eye.grain(o);
            let ring: Vec<Pos2> = (0..=48)
                .filter_map(|k| {
                    let a = f64::from(k) / 48.0 * std::f64::consts::TAU;
                    to(plane.0.up([r * a.cos(), r * a.sin()]))
                })
                .collect();
            p.add(Shape::line(ring, Stroke::new(1.6, BLUE)));
            let ends = [*start, q.map(|q| sub(q.1.p, o))];
            for d in ends.into_iter().flatten() {
                if let Some(l) = line(o, add(o, d)) {
                    p.extend(egui::Shape::dashed_line(&l, Stroke::new(1.2, BLUE), 4.0, 3.0));
                }
            }
        }
        _ => {}
    }
    if st.tool == Tool::Scale
        && let Some(s) = st.drawn.as_ref().map(|d| &d.solid)
        && let Some(b) = s.bounds(&st.picked.points(s))
    {
        for (g, _, ways) in tools::grips(b) {
            if let Some(c) = to(g) {
                let near = q.is_some_and(|q| q.0.distance(c) < 12.0);
                let fill = if near { COLORS[0] } else { COLORS[1] };
                let r = if ways.iter().filter(|w| **w).count() > 1 { 7.0 } else { 6.0 };
                p.rect(Rect::from_center_size(c, vec2(r, r)), 0.0, fill, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
            }
        }
    }
    let Some((at, q)) = q else { return };
    if !ui.rect_contains_pointer(rect) || matches!(st.tool, Tool::Select | Tool::Orbit | Tool::Pan | Tool::Eraser | Tool::Scale) {
        return;
    }
    let free = matches!(st.tool, Tool::Push | Tool::Offset);
    let (color, word) = match q.kind {
        Kind::End if len(q.p) < NEAR && s.is_none_or(|s| s.used().iter().all(|k| len(s.p(*k)) > NEAR)) => {
            (Color32::from_rgb(250, 190, 30), "Origin")
        }
        Kind::End => (COLORS[1], "Corner Point"),
        Kind::Mid => (Color32::from_rgb(20, 170, 200), "Midpoint"),
        Kind::Edge(..) => (COLORS[0], "On Edge"),
        Kind::Along(0) => (COLORS[0], "East-West"),
        Kind::Along(1) => (COLORS[1], "North-South"),
        Kind::Along(2) => (COLORS[2], "Straight Up"),
        Kind::Along(_) => (COLORS[3], "In Line"),
        Kind::Face => (COLORS[2], ""),
        Kind::Ground => (INK, ""),
    };
    if (!free || (q.firm() && st.act.is_some()))
        && let Some(c) = to(q.p)
    {
        p.circle(c, 4.0, color, Stroke::new(1.2, Color32::WHITE));
    }
    let mut words = String::new();
    if let Some(a) = st.act.as_ref().filter(|a| a.ready() && !matches!(a, Act::Tape { .. })) {
        words = a.says().1;
    }
    let word = even.unwrap_or(if free && st.act.is_none() { "" } else { word });
    if !word.is_empty() {
        words = if words.is_empty() { tl!(word).to_string() } else { format!("{words}\n{}", tl!(word)) };
    }
    if !words.is_empty() {
        tag(&p, *at + vec2(16.0, 18.0), &words);
    }
}

/// A small label over the picture.
fn tag(p: &egui::Painter, at: Pos2, text: &str) {
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(12.0), INK);
    let r = Rect::from_min_size(at, g.size()).expand2(vec2(5.0, 2.0));
    p.rect(
        r,
        3.0,
        Color32::from_rgba_unmultiplied(255, 255, 250, 235),
        Stroke::new(1.0, Color32::from_black_alpha(60)),
        egui::StrokeKind::Outside,
    );
    p.galley(at, g, INK);
}
