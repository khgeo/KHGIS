//! The tab's bar and canvas: what is seen, and what the pointer does there.

use std::collections::{BTreeMap, BTreeSet};

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, PointerButton, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::build::{self, Kit, Top, What};
use super::detail::Seen;
use super::eye::{Camera, Eye, Scene, Shot, Sun};
use super::land;
use super::model::{Cut, Hour, Land, World};
use super::room::Room;
use super::solid::{self, NEAR, Plane, Solid, V3, add, cross, dist, dot, len, mul, sub, unit};
use super::stuff;
use super::tools::{self, AXES, Act, Kind, Picked, PlaneOf, Snap, Tool, UP, metres};
use super::{LANDS, State, TOOLS, To, makers, send};
use crate::RustGisApp;
use crate::i18n::fmt;
use crate::theme::Tokens;

/// East, north and up; and what is even with the model's own side.
const COLORS: [Color32; 4] =
    [Color32::from_rgb(214, 48, 49), Color32::from_rgb(30, 160, 70), Color32::from_rgb(40, 90, 220), Color32::from_rgb(190, 60, 190)];
const PICKED: [u8; 3] = [70, 140, 240];
const UNDER: [u8; 3] = [150, 190, 235];
const FADED: [u8; 3] = [226, 230, 234];
const INK: Color32 = Color32::from_rgb(38, 42, 48);
const BLUE: Color32 = Color32::from_rgb(20, 110, 230);
const SKY: [[u8; 3]; 2] = [[176, 205, 230], [232, 240, 246]];
const GROUND: [u8; 3] = [226, 228, 220];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// A picture slower than this, in seconds, is made coarser while things move.
const SLOW: f64 = 0.03;

/// What a picture was made of, to make it again only when that changes.
#[derive(Clone, PartialEq)]
struct Made {
    version: u64,
    at: usize,
    within: Option<usize>,
    camera: Camera,
    size: [usize; 2],
    act: Option<Act>,
    picked: Picked,
    under: Option<u32>,
    sun: Option<Hour>,
    cut: Option<Cut>,
    ground: bool,
    room: Option<f32>,
    /// How many times coarser than the screen.
    coarse: u8,
}

#[derive(Default)]
pub(crate) struct Drawn {
    of: Option<Made>,
    pub(super) world: World,
    image: Option<egui::TextureHandle>,
    /// The picture's depths, by which what isn't faces is met.
    pub(super) shot: Option<(Shot, Eye)>,
    /// The lines in sight: from, to, and how they are drawn.
    pub lines: Vec<([Pos2; 2], Line)>,
    /// Seconds the last fine picture took.
    pub(super) took: f64,
    sun: Option<((u64, usize, Option<usize>, Hour), Sun)>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Line {
    Plain,
    /// Of a part, finer.
    Fine,
    /// Between a face seen and one not.
    Outline,
    /// Within what is round.
    Soft,
    Picked,
    Grid,
    Axis(usize),
    /// Where a section cuts.
    Cut,
    /// Of what is light, in the Hologram Room, and of the glass there.
    Light,
    Glass,
}

// --------------------------------------------------------------------------------------- the bar

/// Opens the menu under a tool's button.
fn chooser(ui: &mut Ui, name: &'static str, add: impl FnOnce(&mut Ui)) {
    let b = egui::Button::new(RichText::new("▾").size(10.0)).frame(false).min_size(vec2(9.0, 20.0));
    egui::containers::menu::MenuButton::from_button(b)
        .ui(ui, add)
        .0
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!(name)));
}

/// A tool's menu that stays open while it is written in.
fn stays_open(ui: &mut Ui, name: &'static str, add: impl FnOnce(&mut Ui)) {
    let b = egui::Button::new(RichText::new("▾").size(10.0)).frame(false).min_size(vec2(9.0, 20.0));
    let menu = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let r = egui::containers::menu::MenuButton::from_button(b).config(menu).ui(ui, add).0;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!(name)));
}

/// A menu that stays open while things in it are set.
fn stays(ui: &mut Ui, name: &'static str, add: impl FnOnce(&mut Ui)) {
    let menu = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::new(tl!(name)).config(menu).ui(ui, add);
}

pub(crate) fn bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        models(app, ui);
        ui.separator();
        let st = &mut app.ui.model3d;
        for (i, (tool, icon, name, tip, key)) in TOOLS.into_iter().enumerate() {
            if matches!(i, 1 | 5 | 10 | 17 | 20) {
                ui.separator();
            }
            let on = st.tool == tool;
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(name)));
            if on || resp.hovered() {
                ui.painter().rect_filled(r, 4.0, if on { t.accent.gamma_multiply(0.28) } else { t.hover });
            }
            crate::icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), icon, t.text, t.accent);
            if tool == Tool::Paint {
                let [a, b, c] = stuff::color(st.paint);
                let chip = Rect::from_min_size(r.right_bottom() - vec2(9.0, 8.0), vec2(8.0, 7.0));
                ui.painter().rect(chip, 1.0, Color32::from_rgb(a, b, c), Stroke::new(1.0, t.text), StrokeKind::Inside);
            }
            let resp = resp.on_hover_ui(|ui| {
                ui.label(RichText::new(format!("{} ({})", tl!(name), key.name())).strong());
                ui.label(tl!(tip));
            });
            if resp.clicked() {
                st.set_tool(tool);
            }
            match tool {
                Tool::Sign => stays_open(ui, "Write a Sign", |ui| signs(st, ui)),
                Tool::Paint => chooser(ui, "Choose a Material", |ui| materials(st, ui)),
                Tool::Roof => chooser(ui, "Choose a Roof", |ui| {
                    for (top, name) in Top::ALL {
                        if ui.selectable_label(st.top == top, tl!(name)).clicked() {
                            st.top = top;
                            st.set_tool(Tool::Roof);
                            ui.close();
                        }
                    }
                }),
                Tool::Insert => chooser(ui, "Choose What to Insert", |ui| {
                    for (k, (kit, name, _)) in Kit::ALL.into_iter().enumerate() {
                        if matches!(k, 4 | 8 | 12) {
                            ui.separator();
                        }
                        if ui.selectable_label(st.kit == kit, tl!(name)).clicked() {
                            (st.kit, st.kit_size) = (kit, None);
                            st.set_tool(Tool::Insert);
                            ui.close();
                        }
                    }
                }),
                _ => {}
            }
        }
        ui.separator();
        for (sign, tip, redo) in [("↶", "Undo", false), ("↷", "Redo", true)] {
            if ui.add_enabled(st.can_undo(redo), egui::Button::new(sign)).on_hover_text(tl!(tip)).clicked() {
                st.undo(redo);
            }
        }
        if ui.button("⛶").on_hover_text(tl!("Show All")).clicked() {
            st.fit = true;
        }
        ui.separator();
        stays(ui, "View", |ui| views(st, ui));
        stays(ui, "Sun", |ui| sunshine(st, ui));
        stays(ui, "Section", |ui| section(st, ui));
        stays(ui, "Ground", |ui| grounds(app, ui));
        ui.menu_button(tl!("Send to ▾"), |ui| out(app, ui));
        room(&mut app.ui.model3d, ui);
    });
}

/// The Hologram Room, on and off, and how much of the model is light there.
fn room(st: &mut State, ui: &mut Ui) {
    let on = st.room.is_some();
    let b = ui.selectable_label(on, tl!("Room")).on_hover_text(tl!("Hologram Room: the model on a table, as it is and as light"));
    if b.clicked() {
        st.room = if on { None } else { Some(0.5) };
        if !on {
            st.camera.flat = false;
            (st.camera.round, st.camera.above) = (-1.15, 0.34);
        }
        (st.fit, st.flight) = (true, None);
    }
    if let Some(light) = &mut st.room {
        ui.spacing_mut().slider_width = 90.0;
        let r = ui.add(egui::Slider::new(light, 0.0..=1.0).show_value(false)).on_hover_text(tl!("From real to light"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("From real to light")));
    }
}

fn models(app: &mut RustGisApp, ui: &mut Ui) {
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
        ui.separator();
        if ui.button(tl!("Add a 3D File…")).on_hover_text(tl!("A .glb or .obj, put into this model")).clicked() {
            super::pick_file(app);
            ui.close();
        }
    })
    .response
    .on_hover_text(tl!("New Model"));
}

fn materials(st: &mut State, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    let mut chosen = None;
    egui::Grid::new("model3d_stuff").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
        for (k, s) in stuff::ALL.iter().enumerate() {
            let paint = k as u32 + 1;
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
            swatch(ui, r, paint);
            let on = st.paint == paint;
            ui.painter().rect_stroke(
                r,
                2.0,
                Stroke::new(if on { 2.0 } else { 1.0 }, if on { BLUE } else { Color32::from_gray(130) }),
                StrokeKind::Outside,
            );
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(s.name)));
            if resp.on_hover_text(tl!(s.name)).clicked() {
                chosen = Some(paint);
            }
            if k % 6 == 5 {
                ui.end_row();
            }
        }
    });
    ui.horizontal(|ui| {
        let mut c = stuff::color(st.paint);
        if crate::widgets::rgb_button(ui, &mut c).on_hover_text(tl!("Any Colour")).changed() {
            st.paint = stuff::of_color(c);
            st.tool = Tool::Paint;
        }
        if ui.button(tl!("No Material")).clicked() {
            chosen = Some(0);
        }
    });
    if let Some(p) = chosen {
        st.set_tool(Tool::Paint);
        st.paint = p;
        ui.close();
    }
}

/// A little of a material.
fn swatch(ui: &Ui, r: Rect, paint: u32) {
    let p = ui.painter();
    let Some(c) = stuff::cloth(paint) else {
        let [a, b, c] = stuff::color(paint);
        p.rect_filled(r, 2.0, Color32::from_rgb(a, b, c));
        return;
    };
    let mut mesh = egui::Mesh::default();
    let (nx, ny) = (14, 12);
    let cell = vec2(r.width() / nx as f32, r.height() / ny as f32);
    let level = c.level(c.size / 26.0);
    for y in 0..ny {
        for x in 0..nx {
            let [a, b, d] = c.at(level, x as f32 / 26.0 * c.size, (ny - y) as f32 / 26.0 * c.size);
            mesh.add_colored_rect(
                Rect::from_min_size(r.min + vec2(x as f32 * cell.x, y as f32 * cell.y), cell),
                Color32::from_rgb(a, b, d),
            );
        }
    }
    p.add(mesh);
}

fn views(st: &mut State, ui: &mut Ui) {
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
            (st.fit, st.flight) = (true, None);
            ui.close();
        }
    }
    let mut deep = !st.camera.flat;
    if ui.checkbox(&mut deep, tl!("Perspective")).changed() {
        st.camera.flat = !deep;
    }
    ui.separator();
    let names: Vec<String> = st.model().map(|m| m.views.iter().map(|v| v.name.clone()).collect()).unwrap_or_default();
    for (k, n) in names.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.button(n).clicked() {
                st.fly(k, false);
                ui.close();
            }
            if ui.small_button("×").on_hover_text(tl!("Delete")).clicked() {
                st.change(|m| {
                    m.views.remove(k);
                });
            }
        });
    }
    if ui.button(tl!("Keep This View")).on_hover_text(tl!("With its sun and its section, to come back to")).clicked() {
        st.keep_view();
        ui.close();
    }
    if names.len() > 1 && ui.button(tl!("Play the Views")).clicked() {
        st.fly(0, true);
        ui.close();
    }
}

fn sunshine(st: &mut State, ui: &mut Ui) {
    let mut on = st.sun.is_some();
    if ui.checkbox(&mut on, tl!("Shadows")).changed() {
        let today = crate::plan::today();
        // (Days since 1970, to a day of a common year.)
        let day = u32::try_from((today - 20_454).rem_euclid(365)).map_or(1, |d| d + 1);
        st.sun = on.then_some(Hour { day, hour: 15.0 });
    }
    let Some(h) = &mut st.sun else { return };
    ui.spacing_mut().slider_width = 150.0;
    let (m, d) = land::date_of(h.day);
    ui.label(format!("{d} {}   {:02}:{:02}", tl!(MONTHS[m as usize - 1]), h.hour as u32, (h.hour.fract() * 60.0).round() as u32));
    ui.add(egui::Slider::new(&mut h.day, 1..=365).show_value(false).text(tl!("Day")));
    ui.add(egui::Slider::new(&mut h.hour, 5.0..=19.0).step_by(0.25).show_value(false).text(tl!("Hour")));
    ui.horizontal(|ui| {
        for m in [3, 6, 12] {
            if ui.small_button(format!("21 {}", tl!(MONTHS[m as usize - 1]))).clicked() {
                h.day = land::day_of(m, 21);
            }
        }
    });
}

fn section(st: &mut State, ui: &mut Ui) {
    if ui.selectable_label(st.cut.is_none(), tl!("None")).clicked() {
        st.cut = None;
    }
    let w = st.world();
    let b = w.bounds().unwrap_or([[0.0; 3], [1.0; 3]]);
    for (axis, name) in [(1, "East-West"), (0, "North-South"), (2, "Level (Floor Plan)")] {
        let on = st.cut.is_some_and(|c| c.axis == axis);
        if ui.selectable_label(on, tl!(name)).clicked() && !on {
            let at = if axis == 2 { b[0][2] + 1.6f64.min((b[1][2] - b[0][2]) / 2.0) } else { (b[0][axis] + b[1][axis]) / 2.0 };
            // What is nearer the eye is what is taken away.
            let turned = axis != 2 && st.camera.away()[axis] < 0.0;
            st.cut = Some(Cut { axis, at, turned });
        }
    }
    if let Some(c) = &mut st.cut {
        ui.spacing_mut().slider_width = 150.0;
        ui.add(egui::Slider::new(&mut c.at, b[0][c.axis] - 0.01..=b[1][c.axis] + 0.01).step_by(0.05).suffix(" m").text(tl!("Place")));
        ui.checkbox(&mut c.turned, tl!("From the Other Side"));
    }
}

/// A sign's board and letters: a name, the board (none: letters alone) and the letters.
pub(crate) const BOARDS: [(&str, Option<[u8; 3]>, [u8; 3]); 5] = [
    ("Blue", Some([22, 62, 140]), [255, 255, 255]),
    ("White", Some([250, 250, 248]), [22, 62, 140]),
    ("Red", Some([170, 30, 36]), [255, 214, 90]),
    ("Letters Alone, Blue", None, [22, 62, 140]),
    ("Letters Alone, Gold", None, [196, 146, 40]),
];

fn signs(st: &mut State, ui: &mut Ui) {
    let r = ui.add(egui::TextEdit::singleline(&mut st.sign.text).hint_text(tl!("What it says")).desired_width(200.0));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("What it says")));
    for (k, (name, ..)) in BOARDS.into_iter().enumerate() {
        ui.radio_value(&mut st.sign.board, k, tl!(name));
    }
    ui.horizontal(|ui| {
        ui.label(tl!("Height"));
        ui.add(egui::DragValue::new(&mut st.sign.high).range(0.1..=5.0).speed(0.01).suffix(" m"));
    });
    if st.tool != Tool::Sign {
        st.set_tool(Tool::Sign);
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        ui.close();
    }
}

/// Stands the sign where the pointer is: against a wall, or on the ground facing the eye.
fn put_sign(st: &mut State, ui: &Ui, eye: &Eye, w: &World, [x, y]: [f64; 2], q: &Snap) {
    let text = st.sign.text.trim().to_string();
    if text.is_empty() {
        return st.say(ui.ctx(), tl!("Write what it says first, in the menu beside the tool."));
    }
    // Which way the wall there looks: a face's own, else by what is seen beside it.
    let seen = || {
        let at = |i: f64, j: f64| look_at(st, eye, [x + i, y + j]).map(|l| l.2);
        let (a, b, c) = (at(-3.0, 0.0)?, at(3.0, 0.0)?, at(0.0, -4.0)?);
        Some(unit(cross(sub(b, a), sub(c, a))))
    };
    let n = q.face.and_then(|f| w.solid.plane(f)).map(|p| p.n).or_else(seen).filter(|n| n[2].abs() < 0.3);
    let back = if q.part.is_some() || q.face.is_some() { n } else { None };
    let toward = back.unwrap_or(mul(eye.fore, -1.0));
    let mut out = unit([toward[0], toward[1], 0.0]);
    if dot(out, eye.fore) > 0.0 {
        out = mul(out, -1.0);
    }
    let (_, board, ink) = BOARDS[st.sign.board.min(BOARDS.len() - 1)];
    use rustgis_engine::map::Rgba;
    let color = |c: [u8; 3]| Rgba::rgb(c[0], c[1], c[2]);
    let Some((png, pw, ph)) = rustgis_engine::render::sign_png(&text, 160, color(ink), board.map(color)) else { return };
    // On the web a script's letters come when first asked for.
    let missing = rustgis_engine::render::fonts::peek_missing_text();
    if missing.iter().any(|(_, c)| c.iter().any(|c| text.contains(*c))) {
        ui.ctx().request_repaint();
        return st.say(ui.ctx(), tl!("Its letters are still being fetched: click again in a moment."));
    }
    let high = st.sign.high;
    let wide = high * f64::from(pw) / f64::from(ph);
    let design = super::detail::sign(&text, png, wide, high, board.is_none());
    let mut at = add(q.p, mul(out, 0.03));
    at[2] = if back.is_some() { q.p[2] - high / 2.0 } else { q.p[2] };
    let place = super::model::Place { x: cross(UP, mul(out, -1.0)), y: out, z: UP, at };
    st.enter(None);
    let mut made = 0;
    st.change(|m| {
        let of = m.designs.keys().next_back().map_or(0, |k| k + 1);
        m.designs.insert(of, design);
        m.parts.push(super::model::Part { of, place });
        made = m.parts.len() - 1;
    });
    st.picked.parts = [made].into();
}

/// Two numbers with a comma or a space between: a latitude and a longitude.
fn read_place(text: &str) -> Option<[f64; 2]> {
    let v: Vec<f64> = text.split([',', ' ', ';']).filter(|s| !s.is_empty()).map(|s| s.parse().ok()).collect::<Option<_>>()?;
    let [lat, lon] = v[..] else { return None };
    (lat.abs() < 85.0 && lon.abs() <= 180.0).then_some([lon, lat])
}

fn grounds(app: &mut RustGisApp, ui: &mut Ui) {
    let middle = super::map_middle(app);
    let Some(m) = app.ui.model3d.model() else { return };
    let (mut origin, mut now) = (m.origin, m.land);
    let was = (origin, now);
    let mut take = false;
    let mine = now.is_some_and(|l| l.own.is_some());
    let size = now.map_or(100.0, |l| l.half);
    if ui.radio(now.is_none(), tl!("None")).clicked() {
        now = None;
    }
    if ui.radio(now.is_some() && !mine, tl!("Satellite Picture")).clicked() {
        now = Some(Land { half: size, high: now.is_some_and(|l| l.high), own: None });
        origin = origin.or(middle);
    }
    if ui
        .radio(mine, tl!("The Map as It Is Now"))
        .on_hover_text(tl!("A picture of the map's own layers, such as your drone image; click again to take a new one"))
        .clicked()
    {
        (take, origin) = (true, origin.or(middle));
    }
    if let Some(l) = &mut now {
        ui.horizontal(|ui| {
            ui.label(tl!("Across"));
            for h in LANDS {
                // (A picture of its own is taken again to the new size.)
                take |= ui.selectable_value(&mut l.half, h, format!("{:.0}", h * 2.0)).changed() && mine;
            }
            ui.label("m");
        });
        ui.checkbox(&mut l.high, tl!("With Its Heights"))
            .on_hover_text(tl!("Hills and slopes, to about 10 m; a pond can only be dug in level ground"));
    }
    ui.separator();
    let st = &mut app.ui.model3d;
    ui.horizontal(|ui| {
        ui.label(tl!("Place")).on_hover_text(tl!("Where the model stands on the Earth: its picture and its sun"));
        let shown = origin.map_or_else(String::new, |[lon, lat]| format!("{lat:.6}, {lon:.6}"));
        let text = st.typed_place.get_or_insert_with(|| shown.clone());
        let r = ui.add(egui::TextEdit::singleline(text).hint_text("11.930555, 104.713915").desired_width(150.0));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Latitude, Longitude")));
        if r.lost_focus() {
            if *text != shown {
                origin = read_place(text).or(origin);
            }
            st.typed_place = None;
        } else if !r.has_focus() {
            st.typed_place = None;
        }
    });
    if ui.button(tl!("Place at the Map's Middle")).clicked() {
        origin = middle.or(origin);
    }
    ui.horizontal(|ui| {
        let r = ui.add(egui::DragValue::new(&mut st.turn).range(-360.0..=360.0).speed(0.1).max_decimals(2).suffix("°"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!("Degrees Clockwise")));
        if ui.button(tl!("Turn All of It")).on_hover_text(tl!("Clockwise about its zero, where the coloured lines meet")).clicked() {
            let by = st.turn;
            st.turn_all(by);
        }
    });
    if take && let Some(at) = origin {
        let half = now.map_or(size, |l| l.half);
        let time = ui.input(|i| i.time);
        let land = Land { half, high: now.is_some_and(|l| l.high), own: None };
        app.ui.model3d.taking = Some(land::Taking { at, land, model: app.ui.model3d.at, so_far: None, next: time, until: time + 45.0 });
        ui.ctx().request_repaint();
    } else if (origin, now) != was {
        app.ui.model3d.change(|m| (m.origin, m.land) = (origin, now));
    }
}

fn out(app: &mut RustGisApp, ui: &mut Ui) {
    for (k, (to, name, tip)) in [
        (To::Map, "The Map", "Standing at its place, on a layer of its own"),
        (To::Layout, "Map Layout", "As a picture on the layout"),
        (To::Document, "Document", "A picture at the end of the Document"),
        (To::Slide, "Slide", "A page of the presentation"),
        (To::Png, "Picture (PNG)", "As it is seen here, larger"),
        (To::Glb, "glTF (.glb)", "With its materials, for Blender, SketchUp and the web"),
        (To::Obj, "OBJ", "Shapes and colours, for most 3D programs"),
        (To::Stl, "STL", "Its shape alone, for a 3D printer"),
    ]
    .into_iter()
    .enumerate()
    {
        if k == 4 {
            ui.separator();
        }
        if ui.button(tl!(name)).on_hover_text(tl!(tip)).clicked() {
            if let Err(e) = send(app, to) {
                app.session.notify(e, true);
            }
            ui.close();
        }
    }
}

/// Under the picture: what to do, what is picked, and the size, which can be typed.
pub(crate) fn status(st: &mut State, ui: &mut Ui, t: &Tokens, rect: Rect) {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.set_clip_rect(rect);
    let said = st.act.as_ref().filter(|a| a.ready()).or(st.last.as_ref()).or(st.ghost.as_ref());
    let (name, size) = said.map_or(("Size", String::new()), Act::says);
    let now = ui.input(|i| i.time);
    st.said = st.said.take().filter(|s| s.1 > now);
    let width = ui.painter().layout_no_wrap(tl!(name).to_string(), FontId::proportional(12.0), t.text).size().x;
    let long = ui.painter().layout_no_wrap(size.clone(), FontId::proportional(12.5), t.text).size().x;
    let boxed = Rect::from_min_max(
        pos2(rect.max.x - (long + 14.0).clamp(118.0, rect.width() * 0.6), rect.min.y + 1.0),
        pos2(rect.max.x - 1.0, rect.max.y - 1.0),
    );
    let left = boxed.min.x - width - 6.0;
    let words = match &st.said {
        Some((s, _)) => s.clone(),
        None if !st.picked.is_empty() => about(st),
        None => TOOLS.iter().find(|q| q.0 == st.tool).map(|q| tl!(q.3).to_string()).unwrap_or_default(),
    };
    let room = Rect::from_min_max(rect.min, pos2((left - 8.0).max(rect.min.x), rect.max.y));
    if room.width() > 60.0 {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let color = if st.said.is_some() { t.accent } else { t.text_dim };
        ui.add(egui::Label::new(RichText::new(words).size(12.0).color(color)).truncate());
    }
    let p = ui.painter();
    p.text(pos2(left, rect.center().y), Align2::LEFT_CENTER, tl!(name), FontId::proportional(12.0), t.text_dim);
    let typing = !st.typed.is_empty();
    p.rect(boxed, 4.0, t.pane, Stroke::new(1.0, if typing { t.accent } else { t.border }), StrokeKind::Inside);
    let text = if typing { format!("{}|", st.typed) } else { size };
    p.with_clip_rect(boxed).text(boxed.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(12.5), t.text);
    let r = ui.interact(boxed, egui::Id::unique("model3d_size"), Sense::hover());
    r.on_hover_text(tl!("Just type while drawing, or right after: 5 or 5,3 in metres (also cm, mm), then Enter"));
}

/// What is picked, in words: its length, area or volume.
pub(crate) fn about(st: &mut State) -> String {
    let w = st.world();
    let s = &w.own;
    let of = &st.picked;
    let area = |v: f64| format!("{v:.2} m²");
    let size = |b: Option<[V3; 2]>| {
        b.map(|[a, b]| format!(" ({:.2} × {:.2} × {:.2} m)", b[0] - a[0], b[1] - a[1], b[2] - a[2])).unwrap_or_default()
    };
    match (of.parts.len(), of.faces.len(), of.edges.len()) {
        (1, 0, 0) => {
            let k = of.parts.iter().next().copied().unwrap_or_default();
            let Some(m) = st.model() else { return String::new() };
            let Some(d) = m.parts.get(k).and_then(|p| m.designs.get(&p.of)) else { return String::new() };
            let n = m.parts.iter().filter(|p| p.of == m.parts[k].of).count();
            let mut out = tl!(d.name.as_str()).to_string();
            if n > 1 {
                out += &format!(", {n}×");
            }
            let n = w.looks.iter().filter(|l| l.part == Some(k)).map(|l| l.detail.tris.len()).sum::<usize>();
            if n > 0 {
                out += ", ";
                out += &fmt("{n} triangles", &[("n", &n.to_string())]);
            }
            out + &size(w.bounds_of(of))
        }
        (n, 0, 0) => fmt("{n} things", &[("n", &n.to_string())]) + &size(w.bounds_of(of)),
        (0, 0, 1) => of.edges.iter().map(|e| fmt("Edge: {n}", &[("n", &metres(dist(s.p(e.0), s.p(e.1))))])).collect(),
        (0, 1, _) => of.faces.iter().map(|f| fmt("Face: {n}", &[("n", &area(s.area(*f)))])).collect(),
        (0, 0, n) => fmt("{n} edges", &[("n", &n.to_string())]),
        (_, n, _) => {
            let mut out = fmt("{n} faces, {a}", &[("n", &n.to_string()), ("a", &area(of.faces.iter().map(|f| s.area(*f)).sum()))]);
            if let Some(v) = s.volume(&of.faces) {
                out += ", ";
                out += &fmt("volume {v}", &[("v", &format!("{v:.2} m³"))]);
            }
            out + &size(s.bounds(&of.points(s)))
        }
    }
}

// ----------------------------------------------------------------------------------- the canvas

/// The picture's place, with its corner taken off.
fn local(rect: Rect, p: Pos2) -> [f64; 2] {
    [f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)]
}

fn xy_pos(rect: Rect, [x, y]: [f64; 2]) -> Pos2 {
    rect.min + vec2(x as f32, y as f32)
}

/// What isn't faces, where it is seen in the last picture: whose, its skin, and the place. Not what
/// is being moved.
fn look_at(st: &State, eye: &Eye, [x, y]: [f64; 2]) -> Option<(Option<usize>, u16, V3)> {
    let (shot, with) = st.drawn.shot.as_ref()?;
    let hit = shot.over(with, x * with.size[0] / eye.size[0], y * with.size[1] / eye.size[1])?;
    let moved = matches!((&st.act, hit.0),
        (Some(Act::Move { of, .. } | Act::Rotate { of, .. } | Act::Scale { of, .. }), Some(k)) if of.parts.contains(&k));
    (!moved).then_some(hit)
}

fn eye_of(st: &State, w: f64, h: f64) -> Eye {
    let mut eye = st.camera.over(w, h);
    eye.cut = st.cut.map(|c| c.plane());
    eye
}

pub(crate) fn canvas(app: &mut RustGisApp, ui: &mut Ui, rect: Rect) {
    if rect.width() < 40.0 || rect.height() < 40.0 {
        return;
    }
    let st = &mut app.ui.model3d;
    let r = ui.interact(rect, egui::Id::unique("model3d_canvas"), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, tl!("3D Model")));
    let size = [f64::from(rect.width()), f64::from(rect.height())];
    let w = st.world();
    if st.fit {
        st.fit = false;
        let b = w.bounds().unwrap_or([[0.0, 0.0, 0.0], [14.0, 10.0, 4.0]]);
        let b = room_of(st, &w).map_or(b, |r| r.shown());
        st.camera.fit(b, size[0], size[1]);
    }
    fly(st, ui, &r);
    if st.tool == Tool::Walk {
        walk(st, ui, &r, rect)
    } else {
        look_around(st, ui, &r, rect)
    }
    let eye = eye_of(st, size[0], size[1]);
    let at = r.hover_pos().or_else(|| ui.input(|i| i.pointer.interact_pos()).filter(|_| r.dragged()));
    let q = at.and_then(|p| {
        let through = match &st.act {
            Some(Act::Move { of, .. } | Act::Rotate { of, .. } | Act::Scale { of, .. }) => {
                let mine = |k: &u32| matches!(w.face_of(*k), Some(Some(p)) if of.parts.contains(&p));
                of.faces.iter().copied().chain(w.solid.faces.keys().copied().filter(mine)).collect()
            }
            Some(Act::Push { face, .. }) => BTreeSet::from([*face]),
            _ => BTreeSet::new(),
        };
        let from = st.act.as_ref().and_then(Act::from);
        let ways = st.ways();
        let xy = local(rect, p);
        let look = look_at(st, &eye, xy);
        let snap = tools::snap(&w.solid, &eye, xy, from, &ways, st.lock, &through);
        let far = |p: V3| dot(sub(p, eye.at), eye.fore);
        // What isn't faces is met where it is seen.
        if let Some((part, _, p)) = look
            && snap.is_none_or(|q| matches!(q.kind, Kind::Face | Kind::Ground) && far(p) < far(q.p) + 0.02)
        {
            return Some((xy_pos(rect, xy), Snap { p, kind: Kind::Face, face: None, part }));
        }
        let mut q = snap?;
        // Ground that isn't level is met where it lies.
        if q.kind == Kind::Ground
            && let Some(g) = land::meet(st.lands.here.as_ref().map(|h| &h.1), &eye, xy[0], xy[1])
        {
            q.p = g;
        }
        Some((p, q))
    });
    let mut even = None;
    if let (Some((p, q)), Some(mut a)) = (&q, st.act.take()) {
        // (Held still once a size is typed.)
        if st.typed.is_empty() {
            even = a.follow(&w.solid, &eye, local(rect, *p), q);
        }
        if let Act::Move { copy, .. } | Act::Rotate { copy, .. } = &mut a {
            *copy = ui.input(|i| i.modifiers.alt || i.modifiers.ctrl || i.modifiers.command);
        }
        st.act = Some(a);
    }
    st.ghost = q.as_ref().filter(|_| st.tool == Tool::Insert && st.act.is_none()).and_then(|q| stand(st, &w, &eye, &q.1));
    pointer(st, ui, &r, rect, &eye, &w, q.as_ref());
    menu(st, &r);
    picture(st, ui, rect, q.as_ref().map(|q| &q.1));
    marks(st, ui, rect, &eye, q.as_ref(), even);
    if r.hovered() {
        ui.ctx().set_cursor_icon(match st.tool {
            Tool::Select => CursorIcon::Default,
            Tool::Orbit | Tool::Walk => CursorIcon::Move,
            Tool::Pan => CursorIcon::Grab,
            _ => CursorIcon::Crosshair,
        });
    }
}

/// The thing of the kit, where the pointer is: against a wall for what belongs in one.
fn stand(st: &State, w: &World, eye: &Eye, q: &Snap) -> Option<Act> {
    let kit = st.kit;
    let size = st.kit_size.unwrap_or(kit.size());
    let (mut at, mut out) = (q.p, UP);
    if kit.in_wall() {
        let f = q.face?;
        let p = w.solid.plane(f).filter(|p| p.n[2].abs() < 0.02)?;
        out = if dot(p.n, eye.fore) > 0.0 { mul(p.n, -1.0) } else { p.n };
        let foot = w.solid.faces.get(&f)?.rings[0].iter().map(|k| w.solid.p(*k)[2]).fold(f64::INFINITY, f64::min);
        // A door stands on the wall's foot; a window's sill is a little under where one points.
        at[2] = if matches!(kit, Kit::Door | Kit::DoubleDoor) {
            foot
        } else {
            foot + tools::round((q.p[2] - foot - size[1] / 2.0).max(0.05), 0.05)
        };
        // Along the wall in round steps from its corner.
        let along = p.u;
        let from = w.solid.faces.get(&f)?.rings[0].iter().map(|k| dot(w.solid.p(*k), along)).fold(f64::INFINITY, f64::min);
        let k = dot(at, along) - from;
        at = add(at, mul(along, tools::round(k, 0.05) - k));
    }
    Some(Act::Build { what: What::Kit { kit, at, out, size }, typed: false })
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
    let was = *c;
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
    if (near - 1.0).abs() > 1e-4
        && let Some(p) = r.hover_pos().or(fingers.map(|m| m.center_pos))
    {
        let c = st.camera;
        let far = (c.far * near).clamp(0.3, 20_000.0);
        let k = far / c.far;
        let [x, y] = local(rect, p);
        // What is under the pointer stays there.
        let on = look_at(st, &eye, [x, y]).map(|l| l.2);
        let on = on.or_else(|| st.world().solid.hit(&eye, x, y, &BTreeSet::new()).map(|h| h.1));
        let on = on.or_else(|| eye.meet(x, y, &Plane::new([0.0; 3], UP)).filter(|p| dist(*p, c.target) < c.far * 6.0));
        let on = on.or_else(|| eye.meet(x, y, &Plane::new(c.target, eye.fore)));
        if let Some(on) = on {
            st.camera.target = add(on, mul(sub(c.target, on), k));
        }
        st.camera.far = far;
    }
    if st.camera != was {
        st.flight = None;
    }
}

/// The camera on its way from one view to another.
fn fly(st: &mut State, ui: &Ui, r: &egui::Response) {
    const TAKES: f64 = 1.4;
    const STAYS: f64 = 1.2;
    let Some(f) = &mut st.flight else { return };
    if r.dragged() {
        st.flight = None;
        return;
    }
    let now = ui.input(|i| i.time);
    let t = (now - *f.since.get_or_insert(now)) / TAKES;
    let k = t.clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    let on = |a: f64, b: f64| a + (b - a) * k;
    let turn = (f.to.round - f.from.round + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    st.camera = Camera {
        target: [0, 1, 2].map(|i| on(f.from.target[i], f.to.target[i])),
        round: f.from.round + turn * k,
        above: on(f.from.above, f.to.above),
        far: (on(f.from.far.ln(), f.to.far.ln())).exp(),
        flat: f.to.flat,
    };
    ui.ctx().request_repaint();
    match f.then {
        None if t >= 1.0 => st.flight = None,
        Some(k) if t >= 1.0 + STAYS / TAKES => st.fly(k, true),
        _ => {}
    }
}

/// How high the eyes of someone walking are.
const EYES: f64 = 1.6;

/// The floor under a place that can be stepped on from where one stands.
pub(crate) fn floor(w: &World, g: Option<&super::eye::Ground>, at: V3) -> f64 {
    let s = &w.solid;
    let ground = g.and_then(|g| g.z(at[0], at[1])).unwrap_or(0.0);
    let reach = at[2] - EYES + 0.6;
    let on = |k: &u32| {
        let p = s.plane(*k).filter(|p| p.n[2].abs() > 0.5)?;
        let z = p.at[2] - (p.n[0] * (at[0] - p.at[0]) + p.n[1] * (at[1] - p.at[1])) / p.n[2];
        (z <= reach && s.covers(*k, &p, [at[0], at[1], z])).then_some(z)
    };
    let floors = s.faces.keys().filter_map(on).chain(w.looks.iter().filter_map(|l| l.floor(at[0], at[1], reach)));
    floors.fold(if ground <= reach { ground } else { f64::NEG_INFINITY }, f64::max)
}

/// Comes down to walk: where the camera is, or before the model when it is far off.
pub(crate) fn stand_up(st: &mut State) {
    let w = st.world();
    let c = st.camera;
    let back = c.far.min(c.target[2].abs() * 2.0 + 14.0);
    let mut eye = add(c.target, mul([c.round.cos(), c.round.sin(), 0.0], back));
    eye[2] = EYES + 0.5;
    let z = floor(&w, st.lands.here.as_ref().map(|h| &h.1), eye);
    eye[2] = if z.is_finite() { z } else { 0.0 } + EYES;
    st.camera = Camera { target: eye, round: c.round, above: 0.0, far: 0.5, flat: false };
    st.camera.target = sub(eye, mul(st.camera.away(), st.camera.far));
}

fn walk(st: &mut State, ui: &Ui, r: &egui::Response, rect: Rect) {
    let (dt, keys, wheel) = ui.input(|i| {
        // (A tap may be over before it is seen held.)
        let k = |a: Key| f64::from(u8::from(i.key_down(a) || i.key_pressed(a)));
        let keys = [k(Key::ArrowRight) - k(Key::ArrowLeft), k(Key::ArrowUp) - k(Key::ArrowDown)];
        let tap = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().any(|a| i.key_pressed(*a));
        (f64::from(i.stable_dt).clamp(if tap { 0.06 } else { 0.0 }, 0.1), keys, f64::from(i.smooth_scroll_delta().y))
    });
    // Away from where the button went down: ahead and back, and to turn.
    let pull = if r.dragged_by(PointerButton::Primary) {
        ui.input(|i| Some((i.pointer.interact_pos()?, i.pointer.press_origin()?))).map_or([0.0; 2], |(a, b)| {
            let v = |d: f32, all: f32| f64::from(d / all * 3.0).clamp(-1.5, 1.5);
            [v(a.x - b.x, rect.width()), v(b.y - a.y, rect.height())]
        })
    } else {
        [0.0; 2]
    };
    let c = st.camera;
    let mut eye = add(c.target, mul(c.away(), c.far));
    let (turn, ahead) = (pull[0] + keys[0], pull[1] + keys[1]);
    let look = r.drag_delta().y * f32::from(u8::from(r.dragged_by(PointerButton::Secondary) || r.dragged_by(PointerButton::Middle)));
    if turn == 0.0 && ahead == 0.0 && look == 0.0 && wheel.abs() < 0.1 {
        return;
    }
    ui.ctx().request_repaint();
    let mut c = Camera { flat: false, far: 0.5, ..c };
    c.round -= turn * dt * 1.5;
    c.above = (c.above + f64::from(look) * 0.004).clamp(-1.2, 1.2);
    let step = ahead * dt * 4.0 + if r.hovered() { wheel * 0.01 } else { 0.0 };
    let to = add(eye, mul([c.round.cos(), c.round.sin(), 0.0], -step));
    let w = st.world();
    let z = floor(&w, st.lands.here.as_ref().map(|h| &h.1), to);
    if z.is_finite() {
        eye = to;
        // Up and down steps smoothly.
        eye[2] += (z + EYES - eye[2]) * (dt * 10.0).min(1.0);
    }
    c.target = sub(eye, mul(c.away(), c.far));
    st.camera = c;
}

fn menu(st: &mut State, r: &egui::Response) {
    if matches!(st.tool, Tool::Walk) {
        return;
    }
    r.context_menu(|ui| {
        let one = st.picked.parts.len() == 1 && st.picked.faces.is_empty() && st.picked.edges.is_empty();
        let whole = st.within.is_none();
        let some = !st.picked.is_empty();
        if st.within.is_some() && ui.button(tl!("Close the Group")).clicked() {
            st.enter(None);
            ui.close();
        }
        if one && whole && ui.button(tl!("Edit the Group")).clicked() {
            let k = st.picked.parts.first().copied();
            st.enter(k);
            st.tool = Tool::Select;
            ui.close();
        }
        if ui.add_enabled(some && whole, egui::Button::new(tl!("Make a Group")).shortcut_text(short(ui, "G"))).clicked() {
            st.group();
            ui.close();
        }
        if ui.add_enabled(!st.picked.parts.is_empty() && whole, egui::Button::new(tl!("Explode"))).clicked() {
            st.explode();
            ui.close();
        }
        let fine = |k: &usize| st.model().and_then(|m| m.designs.get(&m.parts.get(*k)?.of)).is_some_and(|d| !d.looks.is_empty());
        if whole && st.picked.parts.iter().any(fine) {
            if ui.button(tl!("Take Apart")).on_hover_text(tl!("Into the separate things it is of: each building, tree or window")).clicked()
            {
                let of = std::mem::take(&mut st.picked.parts);
                let mut made = BTreeSet::new();
                st.change(|m| made = super::detail::take_apart(m, &of));
                let n = made.len();
                // (So many boxes would hide them.)
                st.picked.parts = if n == 0 {
                    of
                } else if n > 80 {
                    BTreeSet::new()
                } else {
                    made
                };
                let words = if n == 0 { tl!("It is all one piece.").to_string() } else { fmt("{n} things", &[("n", &n.to_string())]) };
                st.say(ui.ctx(), &words);
                ui.close();
            }
            if one
                && ui
                    .button(tl!("Make Faces of It"))
                    .on_hover_text(tl!("What is plain of it, such as walls, to push and pull; what has pictures stays as it is"))
                    .clicked()
            {
                let k = st.picked.parts.first().copied().unwrap_or_default();
                let mut r = Ok(0);
                st.change(|m| r = super::detail::to_faces(m, k));
                match r {
                    Ok(n) => {
                        st.enter(Some(k));
                        st.tool = Tool::Select;
                        st.say(ui.ctx(), &fmt("{n} faces", &[("n", &n.to_string())]));
                    }
                    Err(e) => st.say(ui.ctx(), tl!(e)),
                }
                ui.close();
            }
        }
        if ui
            .add_enabled(!st.picked.parts.is_empty() && whole, egui::Button::new(tl!("Make Unique")))
            .on_hover_text(tl!("So that its copies don't change with it"))
            .clicked()
        {
            let of = st.picked.parts.clone();
            st.change(|m| m.part_ways(&of));
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(some, egui::Button::new(tl!("Delete"))).clicked() {
            st.erase_picked();
            ui.close();
        }
        if ui.button(tl!("Select All")).clicked() {
            st.pick_all();
            ui.close();
        }
    });
}

fn short(ui: &Ui, key: &str) -> String {
    if ui.ctx().os().is_mac() { format!("⌘{key}") } else { format!("Ctrl+{key}") }
}

/// What the pointer's button does with the tool in hand.
fn pointer(st: &mut State, ui: &Ui, r: &egui::Response, rect: Rect, eye: &Eye, w: &World, q: Option<&(Pos2, Snap)>) {
    let (down, up, held, shift, twice) = ui.input(|i| {
        let b = PointerButton::Primary;
        (
            i.pointer.button_pressed(b),
            i.pointer.button_released(b),
            i.pointer.button_down(b),
            i.modifiers.shift,
            i.pointer.button_double_clicked(b),
        )
    });
    let mine = r.hovered() || r.dragged() || r.is_pointer_button_down_on();
    match st.tool {
        Tool::Orbit | Tool::Pan | Tool::Walk => return,
        Tool::Select => return select(st, ui, r, rect, eye, w, q, shift),
        Tool::Eraser | Tool::Paint => {
            if !held {
                st.stroke = false;
            } else if mine && let Some((p, q)) = q {
                stroke(st, ui, eye, w, local(rect, *p), q, shift);
            }
            return;
        }
        _ => {}
    }
    let Some((p, q)) = q.copied() else { return };
    if down && mine {
        match &mut st.act {
            None if st.tool == Tool::Insert => {
                st.act = st.ghost.take();
                if st.act.is_none() && st.kit.in_wall() {
                    st.say(ui.ctx(), tl!("Point at a wall for it to stand in."));
                }
                st.finish();
            }
            None if st.tool == Tool::Sign => put_sign(st, ui, eye, w, local(rect, p), &q),
            None => {
                st.act = begin(st, ui, eye, w, local(rect, p), &q);
                (st.last, st.pressed) = (None, st.act.is_some().then_some(p));
                st.typed.clear();
                // A roof is put up at once; its height is typed after.
                if matches!(&st.act, Some(Act::Build { what: What::Roof { .. }, .. })) {
                    st.finish();
                }
            }
            Some(Act::Rotate { plane, start: start @ None, .. }) => {
                let d = sub(q.p, plane.0.at);
                let d = sub(d, mul(plane.0.n, dot(d, plane.0.n)));
                if len(d) > NEAR {
                    *start = Some(d);
                }
            }
            Some(Act::Build { what, typed }) => {
                if what.click() {
                    st.finish();
                } else {
                    *typed = false;
                }
            }
            Some(_) => st.finish(),
        }
    } else if up
        && let Some(from) = st.pressed.take()
        && from.distance(p) > 6.0
    {
        // Dragged, not clicked: it ends where it is let go.
        match &mut st.act {
            Some(Act::Rotate { plane, start: start @ None, .. }) => *start = Some(sub(q.p, plane.0.at)).filter(|d| len(*d) > NEAR),
            Some(Act::Build { what: what @ What::Wall { .. }, .. }) => {
                what.click();
            }
            _ => st.finish(),
        }
    } else if up
        && twice
        && let Some(Act::Build { what: what @ What::Wall { .. }, .. }) = &mut st.act
    {
        what.end();
        st.finish();
    }
}

/// The Eraser or the Paint passing over things. One stroke is one step to undo.
fn stroke(st: &mut State, ui: &Ui, eye: &Eye, w: &World, [x, y]: [f64; 2], q: &Snap, shift: bool) {
    let (at, within) = (st.at, st.within);
    let begin = |st: &mut State| {
        if !std::mem::replace(&mut st.stroke, true) {
            st.keep();
        }
        st.version += 1;
        ui.ctx().request_repaint();
    };
    if st.tool == Tool::Eraser {
        let Some((e, _)) = tools::edge_at(&w.solid, eye, x, y, 7.0) else {
            if let Some(k) = q.part.filter(|_| within.is_none()) {
                begin(st);
                st.models[at].remove(None, &Picked { parts: [k].into(), ..Picked::default() });
                // (What was seen there isn't any more.)
                st.drawn.shot = None;
            }
            return;
        };
        match w.point_of(e.0) {
            None => {
                begin(st);
                st.models[at].change(within, |s| s.erase(e));
            }
            Some(Some(k)) if within.is_none() => {
                begin(st);
                st.models[at].remove(None, &Picked { parts: [k].into(), ..Picked::default() });
            }
            _ => {}
        }
        return;
    }
    let paint = st.paint;
    let Some(face) = q.face else {
        let Some((part, skin, _)) = look_at(st, eye, [x, y]) else { return };
        let Some(of) = part.or(within).and_then(|k| st.models[at].parts.get(k)).map(|p| p.of) else { return };
        let on = |l: &&mut super::detail::Look| {
            l.detail.as_ref().is_some_and(|d| d.set.skins.len() > usize::from(skin)) && l.repaint.get(&skin).copied().unwrap_or(0) != paint
        };
        if st.models[at].designs.get_mut(&of).is_some_and(|d| d.looks.iter_mut().any(|l| on(&l))) {
            begin(st);
            for l in st.models[at].designs.get_mut(&of).into_iter().flat_map(|d| &mut d.looks) {
                // (With no material it is as it came.)
                if paint == 0 {
                    l.repaint.remove(&skin)
                } else {
                    l.repaint.insert(skin, paint)
                };
            }
        }
        return;
    };
    let was = w.solid.faces.get(&face).map_or(0, |f| f.paint);
    if was == paint {
        return;
    }
    let whose = w.face_of(face);
    let id = w.inner(face);
    let all = |s: &mut Solid| {
        for (k, f) in &mut s.faces {
            if *k == id || (shift && f.paint == was) {
                f.paint = paint;
            }
        }
    };
    begin(st);
    let m = &mut st.models[at];
    match whose {
        None => m.change(within, all),
        Some(None) => all(&mut m.solid),
        // Wherever its design stands, it is painted.
        Some(Some(k)) => {
            if let Some(d) = m.parts.get(k).map(|p| p.of).and_then(|of| m.designs.get_mut(&of)) {
                all(&mut d.solid);
            }
        }
    }
}

/// The act a tool begins at a place.
fn begin(st: &mut State, ui: &Ui, eye: &Eye, w: &World, [x, y]: [f64; 2], q: &Snap) -> Option<Act> {
    let s = &w.solid;
    let mine = |f: u32| w.face_of(f).is_none();
    // What a tool acts on: what is picked, else what is under the pointer.
    let under = || {
        let edge = tools::edge_at(s, eye, x, y, 6.0).map(|e| e.0);
        let whose = match (edge, q.face) {
            (Some(e), _) => w.point_of(e.0),
            (None, Some(f)) => w.face_of(f),
            _ => q.part.map(Some),
        };
        let mut of = Picked::default();
        match (whose, edge, q.face) {
            (Some(Some(k)), _, _) if st.within.is_none() => of.parts.insert(k),
            (None, Some(e), _) => of.edges.insert(e),
            (None, None, Some(f)) => of.faces.insert(f),
            _ => return None,
        };
        Some(of)
    };
    let picked = || if st.picked.is_empty() { under() } else { Some(st.picked.clone()) };
    let whole = |of: Picked| match of.points(&w.own).first() {
        Some(k) if of.parts.is_empty() => Picked::whole(&w.own, *k),
        _ => of,
    };
    let sheet = || tools::canvas(s, eye, q);
    Some(match st.tool {
        Tool::Line => Act::Line { from: q.p, to: q.p },
        Tool::Tape => Act::Tape { from: q.p, to: q.p },
        Tool::Rectangle => Act::Rectangle { plane: PlaneOf(sheet()), a: 0.0, b: 0.0 },
        Tool::Circle => Act::Round { plane: PlaneOf(sheet()), r: 0.0, sides: 24 },
        Tool::Polygon => Act::Round { plane: PlaneOf(sheet()), r: 0.0, sides: st.sides },
        Tool::Push | Tool::Offset | Tool::Dig => {
            let (face, hit) = s.hit(eye, x, y, &BTreeSet::new())?;
            if !mine(face) {
                st.say(ui.ctx(), tl!("This is a group: double-click it with Select to change it inside."));
                return None;
            }
            let p = s.plane(face)?;
            match st.tool {
                Tool::Offset => Act::Offset { face, by: 0.0 },
                Tool::Dig => {
                    if p.n[2].abs() < 0.999 {
                        st.say(ui.ctx(), tl!("Draw the pond's rim on level ground first, then dig in it."));
                        return None;
                    }
                    let slope = st.slope.unwrap_or(1.5);
                    Act::Build { what: What::Dig { face, hit, depth: 0.0, slope, cut: 0.0 }, typed: false }
                }
                _ => {
                    let n = if dot(p.n, eye.fore) > 0.0 { mul(p.n, -1.0) } else { p.n };
                    Act::Push { face, hit, n, by: 0.0, stops: tools::stops(s, face, n, hit) }
                }
            }
        }
        Tool::Wall => {
            let [high, thick] = st.wall.unwrap_or([3.0, 0.2]);
            Act::Build { what: What::Wall { path: vec![q.p], to: q.p, closed: false, high, thick }, typed: false }
        }
        Tool::Building => {
            let what =
                What::Building { from: q.p, to: q.p, inward: [0.0, 1.0, 0.0], deep: 9.0, floors: st.floors.unwrap_or(2), top: st.top };
            Act::Build { what, typed: false }
        }
        Tool::Stairs => Act::Build { what: What::Stairs { from: q.p, to: q.p, high: 3.0, wide: 1.2 }, typed: false },
        Tool::Roof => {
            let ring = q.face.and_then(|f| build::under_roof(s, f));
            let Some(ring) = ring else {
                st.say(ui.ctx(), tl!("Click a level face, such as the top of the walls."));
                return None;
            };
            Act::Build { what: What::roof(ring, st.top), typed: false }
        }
        Tool::Move => {
            let of = picked()?;
            st.picked = of.clone();
            Act::Move { of, from: q.p, to: q.p, copy: false, times: 1 }
        }
        Tool::Rotate => {
            // One face or edge alone is seldom meant to turn: all it belongs to is.
            let of = if st.picked.is_empty() { whole(under()?) } else { st.picked.clone() };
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
                st.picked = whole(under()?);
                return None;
            }
            let b = w.bounds_of(&st.picked)?;
            let near = |p: V3| eye.see(p).map_or(f64::INFINITY, |q| (q[0] - x).hypot(q[1] - y));
            let grip = tools::grips(b).into_iter().filter(|g| near(g.0) < 12.0).min_by(|a, b| near(a.0).total_cmp(&near(b.0)));
            let Some((grip, base, ways)) = grip else {
                st.picked.clear();
                return None;
            };
            Act::Scale { of: st.picked.clone(), base, grip, ways, k: 1.0 }
        }
        Tool::Select | Tool::Eraser | Tool::Paint | Tool::Insert | Tool::Sign | Tool::Orbit | Tool::Pan | Tool::Walk => return None,
    })
}

#[expect(clippy::too_many_arguments, reason = "what the pointer is over, and how")]
fn select(st: &mut State, ui: &Ui, r: &egui::Response, rect: Rect, eye: &Eye, w: &World, q: Option<&(Pos2, Snap)>, shift: bool) {
    if r.drag_started_by(PointerButton::Primary) {
        st.boxed = ui.input(|i| i.pointer.press_origin());
    }
    let s = &w.solid;
    let edge = |a: u32, b: u32| (a.min(b), a.max(b));
    if let (Some(from), Some(to)) = (st.boxed, ui.input(|i| i.pointer.interact_pos())) {
        if r.dragged() {
            return;
        }
        st.boxed = None;
        let b = Rect::from_two_pos(from, to).intersect(rect);
        // Rightward only what is all within; leftward whatever it touches.
        let whole = to.x >= from.x;
        let on = |a: V3, b2: V3| {
            let Some([p, q]) = eye.line(a, b2) else { return false };
            let at = |t: f64| rect.min + vec2((p[0] + (q[0] - p[0]) * t) as f32, (p[1] + (q[1] - p[1]) * t) as f32);
            if whole { b.contains(at(0.0)) && b.contains(at(1.0)) } else { (0..=40).any(|k| b.contains(at(f64::from(k) / 40.0))) }
        };
        let mut new = Picked::default();
        let mut parts: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for e in &s.edges {
            let hit = on(s.p(e.0), s.p(e.1));
            match w.point_of(e.0) {
                None if hit => {
                    new.edges.insert(*e);
                }
                Some(Some(k)) => {
                    let c = parts.entry(k).or_default();
                    *c = (c.0 + usize::from(hit), c.1 + 1);
                }
                _ => {}
            }
        }
        if st.within.is_none() {
            new.parts = parts.into_iter().filter(|(_, (n, all))| if whole { n == all } else { *n > 0 }).map(|p| p.0).collect();
        }
        if st.within.is_none() {
            // A look by its box.
            for l in &w.looks {
                let Some(k) = l.part else { continue };
                let c: Vec<[V3; 2]> = {
                    let c = l.corners();
                    (0..8)
                        .flat_map(|k| (0..3).filter(move |i| (k >> i) & 1 == 0).map(move |i| [k, k | 1 << i]))
                        .map(|e| e.map(|k| c[k]))
                        .collect()
                };
                let hit = if whole { c.iter().all(|e| on(e[0], e[1])) } else { c.iter().any(|e| on(e[0], e[1])) };
                if hit {
                    new.parts.insert(k);
                } else if whole {
                    new.parts.remove(&k);
                }
            }
        }
        let has = |f: &solid::Face| {
            let mut e = f.rings.iter().flat_map(|r| (0..r.len()).map(|i| edge(r[i], r[(i + 1) % r.len()]))).map(|e| new.edges.contains(&e));
            if whole { e.all(|v| v) } else { e.any(|v| v) }
        };
        new.faces = w.own.faces.iter().filter(|(_, f)| has(f)).map(|(k, _)| *k).collect();
        if shift {
            st.picked.edges.extend(new.edges);
            st.picked.faces.extend(new.faces);
            st.picked.parts.extend(new.parts);
        } else {
            st.picked = new;
        }
        return;
    }
    if !r.clicked() {
        // The other button picks what it is over, for its menu.
        if r.secondary_clicked()
            && st.picked.is_empty()
            && let Some((_, q)) = q
        {
            match q.face.map(|f| (f, w.face_of(f))) {
                Some((_, Some(Some(k)))) if st.within.is_none() => st.picked.parts = [k].into(),
                Some((f, None)) => st.picked.faces = [f].into(),
                None if st.within.is_none() => st.picked.parts.extend(q.part),
                _ => {}
            }
        }
        return;
    }
    let mut new = Picked::default();
    let hit = q.and_then(|(p, q)| {
        let [x, y] = local(rect, *p);
        let e = tools::edge_at(s, eye, x, y, 6.0).map(|e| e.0);
        let whose = e.map(|e| w.point_of(e.0)).or_else(|| q.face.map(|f| w.face_of(f)));
        let whose = whose.or_else(|| q.part.map(|k| Some(Some(k))))?;
        Some((e, q.face, whose))
    });
    match hit {
        Some((_, _, Some(Some(k)))) if st.within.is_none() => {
            if r.double_clicked() {
                // What has no faces has nothing to change inside.
                if st.model().and_then(|m| m.designs.get(&m.parts.get(k)?.of)).is_some_and(|d| d.solid.faces.is_empty()) {
                    st.say(ui.ctx(), tl!("This came with its pictures on: the right button takes it apart or makes faces of it."));
                } else {
                    return st.enter(Some(k));
                }
            }
            new.parts.insert(k);
        }
        Some((e, f, None)) => {
            let start = e.map(|e| e.0).or_else(|| f.and_then(|f| s.faces.get(&f)).map(|f| f.rings[0][0]));
            if r.triple_clicked() {
                new = start.map(|k| Picked::whole(&w.own, k)).unwrap_or_default();
            } else if let Some(e) = e {
                new.edges.insert(e);
                if r.double_clicked() {
                    new.faces.extend(w.own.faces_at(e));
                }
            } else if let Some(f) = f {
                new.faces.insert(f);
                if r.double_clicked() {
                    new.edges.extend(s.faces[&f].rings.iter().flat_map(|r| (0..r.len()).map(|i| edge(r[i], r[(i + 1) % r.len()]))));
                }
            }
        }
        // Away from the group being changed: it is left.
        _ if st.within.is_some() => return st.enter(None),
        _ => {}
    }
    if shift {
        fn turn<T: Ord>(has: &mut BTreeSet<T>, new: BTreeSet<T>) {
            for v in new {
                if !has.remove(&v) {
                    has.insert(v);
                }
            }
        }
        turn(&mut st.picked.edges, new.edges);
        turn(&mut st.picked.faces, new.faces);
        turn(&mut st.picked.parts, new.parts);
    } else {
        st.picked = new;
    }
}

// ----------------------------------------------------------------------------------- the picture

/// How the model is lit and stood on, for a picture.
fn taken(st: &State, w: &World, eye: &Eye, paint: super::eye::Paint<'_>, sun: Option<&Sun>, within: bool) -> Shot {
    let ground = st.lands.here.as_ref().map(|h| &h.1);
    let look = |l: &Seen| (within && l.part.is_some()).then_some(FADED);
    Shot::take(&Scene { solid: &w.solid, paint, ground, sun, bounds: w.bounds(), looks: &w.looks, look: &look }, eye)
}

/// The room about the model, when it is looked at in one.
fn room_of(st: &State, w: &World) -> Option<Room> {
    st.room.map(|light| Room::of(w, st.lands.here.as_ref().map(|h| &h.1), light))
}

/// The model as it is, or as the act under way would make it.
fn picture(st: &mut State, ui: &Ui, rect: Rect, q: Option<&Snap>) {
    let size = [rect.width() as usize, rect.height() as usize];
    let w = st.world();
    let w0 = w.clone();
    let under = match (st.tool, &st.act) {
        (Tool::Push | Tool::Offset | Tool::Dig, None) => q.and_then(|q| q.face).filter(|f| w.face_of(*f).is_none()),
        (Tool::Roof, None) => q.and_then(|q| q.face),
        // (What has the material already shows it as it is.)
        (Tool::Paint, None) => q.and_then(|q| q.face).filter(|f| w.solid.faces.get(f).is_some_and(|f| f.paint != st.paint)),
        _ => None,
    };
    let act = st.act.clone().or_else(|| st.ghost.clone()).filter(Act::ready);
    let mut of = Made {
        version: st.version,
        at: st.at,
        within: st.within,
        camera: st.camera,
        size,
        act,
        picked: st.picked.clone(),
        under,
        sun: st.sun,
        cut: st.cut,
        ground: st.lands.here.is_some(),
        room: st.room,
        coarse: 1,
    };
    let was = st.drawn.of.as_ref();
    // While something moves, a slow picture is made coarser; then it is made again in full.
    let moves = was.is_some_and(|d| d.camera != of.camera || d.act != of.act || d.sun != of.sun || d.cut != of.cut || d.room != of.room);
    let by = if st.drawn.took > SLOW * 4.0 { 3 } else { 2 };
    if st.drawn.took > SLOW && (moves || was.is_some_and(|d| *d == Made { coarse: by, ..of.clone() }) && ui.input(|i| i.pointer.any_down()))
    {
        of.coarse = by;
    }
    if st.drawn.of.as_ref() != Some(&of) {
        make(st, ui, rect, of, w);
    } else if st.drawn.of.as_ref().is_some_and(|d| d.coarse > 1) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    }
    let eye = eye_of(st, size[0] as f64, size[1] as f64);
    let d = &st.drawn;
    let p = ui.painter().with_clip_rect(rect);
    // The sky, down to where the ground begins.
    let color = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let line = eye.horizon().map_or(if eye.fore[2] < -0.02 { rect.min.y } else { rect.max.y }, |y| rect.min.y + y as f32);
    let line = line.clamp(rect.min.y, rect.max.y);
    let mut mesh = egui::Mesh::default();
    for (y, c) in [(rect.min.y, SKY[0]), (line, SKY[1])] {
        mesh.colored_vertex(pos2(rect.min.x, y), color(c));
        mesh.colored_vertex(pos2(rect.max.x, y), color(c));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(mesh);
    p.rect_filled(Rect::from_min_max(pos2(rect.min.x, line), rect.max), 0.0, color(GROUND));
    let draw = |of: &dyn Fn(Line) -> Option<Stroke>| {
        p.extend(d.lines.iter().filter_map(|(l, k)| Some(Shape::line_segment(l.map(|q| q + rect.min.to_vec2()), of(*k)?))));
    };
    draw(&|k| if k == Line::Grid { stroke_of(k) } else { None });
    if let Some(i) = &d.image {
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(i.id(), Rect::from_min_size(rect.min, vec2(size[0] as f32, size[1] as f32)), all, Color32::WHITE);
    }
    draw(&|k| if k == Line::Grid { None } else { stroke_of(k) });
    // Sparks rise from what is light.
    if let (Some(r), Some((shot, eye))) = (room_of(st, &w0), &st.drawn.shot) {
        let by = vec2(size[0] as f32 / shot.w.max(1) as f32, size[1] as f32 / shot.h.max(1) as f32);
        let time = ui.input(|i| i.time);
        p.extend(r.sparks(time).filter_map(|(at, wide, [a, b, c, d])| {
            let [x, y] = shot.clear(eye, at)?;
            Some(Shape::circle_filled(rect.min + vec2(x * by.x, y * by.y), wide, Color32::from_rgba_unmultiplied(a, b, c, d)))
        }));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
    }
}

fn stroke_of(k: Line) -> Option<Stroke> {
    Some(match k {
        Line::Grid => Stroke::new(1.0, Color32::from_black_alpha(18)),
        Line::Axis(k) => Stroke::new(1.3, COLORS[k]),
        Line::Plain => Stroke::new(1.0, INK.gamma_multiply(0.9)),
        Line::Fine => Stroke::new(0.7, INK.gamma_multiply(0.55)),
        Line::Outline => Stroke::new(1.8, INK),
        Line::Soft => Stroke::new(1.0, INK.gamma_multiply(0.12)),
        Line::Picked => Stroke::new(2.2, BLUE),
        Line::Light => Stroke::new(0.8, Color32::from_rgba_unmultiplied(170, 240, 250, 90)),
        Line::Glass => Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 236, 244, 150)),
        Line::Cut => Stroke::new(2.4, Color32::from_rgb(20, 22, 28)),
    })
}

fn make(st: &mut State, ui: &Ui, rect: Rect, of: Made, now: std::sync::Arc<World>) {
    let clock = web_time::Instant::now();
    let world = match (&of.act, st.model()) {
        (Some(a), Some(m)) if !matches!(a, Act::Tape { .. }) => {
            let mut m = m.clone();
            m.act(of.within, a);
            m.world(of.within)
        }
        _ => World::clone(&now),
    };
    let k = 1.0 / f64::from(of.coarse);
    let eye = eye_of(st, (of.size[0] as f64 * k).floor(), (of.size[1] as f64 * k).floor());
    let paint = |id: u32, paint: u32| {
        let whose = world.face_of(id);
        let tint = match whose {
            None if of.picked.faces.contains(&id) => Some(PICKED),
            _ if of.under == Some(id) => Some(UNDER),
            // Around a group being changed the rest is faint.
            Some(_) if of.within.is_some() => Some(FADED),
            _ => None,
        };
        (paint, tint)
    };
    // The sun's own picture is kept while nothing is built, only looked at.
    let sun = of.sun.and_then(|h| {
        let to = land::to_sun(st.model().and_then(|m| m.origin).unwrap_or(land::HOME), h);
        (to[2] > 0.0).then_some((h, to))
    });
    if let Some((h, to)) = sun {
        let key = (of.version, of.at, of.within, h);
        if st.drawn.sun.as_ref().is_none_or(|d| d.0 != key) {
            st.drawn.sun = Some((key, land::shine(&now, to)));
        }
    } else {
        st.drawn.sun = None;
    }
    let mut shot = taken(st, &world, &eye, &paint, st.drawn.sun.as_ref().map(|d| &d.1), of.within.is_some());
    let room = room_of(st, &world);
    if let Some(r) = &room {
        r.dress(&mut shot, &eye, st.lands.here.as_ref().map(|h| &h.1));
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([shot.w, shot.h], &shot.rgba);
    match &mut st.drawn.image {
        Some(i) => i.set(image, egui::TextureOptions::LINEAR),
        None => st.drawn.image = Some(ui.ctx().load_texture("model3d", image, egui::TextureOptions::LINEAR)),
    }
    let mut lines = lines(&world, &eye, &shot, &of.picked, of.within, of.ground, room.as_ref());
    if of.coarse > 1 {
        let by = [of.size[0] as f32 / shot.w.max(1) as f32, of.size[1] as f32 / shot.h.max(1) as f32];
        for (l, _) in &mut lines {
            *l = l.map(|q| pos2(q.x * by[0], q.y * by[1]));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    } else {
        st.drawn.took = clock.elapsed().as_secs_f64();
    }
    let _ = rect;
    st.drawn.lines = lines;
    st.drawn.world = world;
    st.drawn.shot = Some((shot, eye));
    st.drawn.of = Some(of);
}

/// A box's edges.
fn box_edges([a, b]: [V3; 2]) -> Vec<[V3; 2]> {
    let c = |k: usize| [0, 1, 2].map(|i| if (k >> i) & 1 == 1 { b[i] } else { a[i] });
    (0..8).flat_map(|k| (0..3).filter(move |i| (k >> i) & 1 == 0).map(move |i| (k, k | 1 << i))).map(|(k, m)| [c(k), c(m)]).collect()
}

/// The lines in sight: the ground's grid, the axes and the edges.
fn lines(
    w: &World,
    eye: &Eye,
    shot: &Shot,
    picked: &Picked,
    within: Option<usize>,
    ground: bool,
    room: Option<&Room>,
) -> Vec<([Pos2; 2], Line)> {
    let s = &w.solid;
    let mut out = Vec::new();
    let mut put = |a: V3, b: V3, kind: Line| {
        // What is light has lines of light.
        let ink = matches!(kind, Line::Plain | Line::Fine | Line::Outline | Line::Soft);
        let kind = if ink && room.is_some_and(|r| r.light(solid::mid(a, b))) { Line::Light } else { kind };
        out.extend(shot.seen(eye, a, b).into_iter().map(|l| (l.map(|q| pos2(q[0], q[1])), kind)));
    };
    if let Some(r) = room {
        for [a, b] in box_edges(r.glass()) {
            put(a, b, Line::Glass);
        }
    } else if eye.fore[2] < -0.05 && !ground {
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
    for (k, d) in AXES.iter().enumerate().filter(|_| room.is_none()) {
        put([0.0; 3], mul(*d, 2000.0), Line::Axis(k));
    }
    for [a, b] in &shot.cuts {
        put(*a, *b, Line::Cut);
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
        let part = w.point_of(e.0).is_some();
        let plain = if part { Line::Fine } else { Line::Plain };
        let kind = match at.get(e).map(Vec::as_slice) {
            _ if !part && picked.edges.contains(e) => Line::Picked,
            _ if part && within.is_some() => Line::Soft,
            Some([p, q]) => {
                // Where both faces lie to one side of the edge, as the eye sees it, the shape ends.
                let across = cross(sub(b, a), sub(solid::mid(a, b), eye.at));
                if (0.96..0.99999).contains(&dot(p.0, q.0)) {
                    Line::Soft
                } else if !part && dot(p.1, across) * dot(q.1, across) > 0.0 {
                    Line::Outline
                } else {
                    plain
                }
            }
            _ => plain,
        };
        put(a, b, kind);
    }
    for k in &picked.parts {
        // One look alone by its own box, turned as it is.
        let mut looks = w.looks.iter().filter(|l| l.part == Some(*k));
        let points: BTreeSet<u32> = w.edges_of(&[*k].into()).into_iter().flat_map(|e| [e.0, e.1]).collect();
        if let (Some(l), None, true) = (looks.next(), looks.next(), points.is_empty()) {
            let c = l.corners();
            for i in (0..8).flat_map(|k| (0..3).filter(move |i| (k >> i) & 1 == 0).map(move |i| [k, k | 1 << i])) {
                put(c[i[0]], c[i[1]], Line::Picked);
            }
            continue;
        }
        for [a, b] in w.bounds_of(&Picked { parts: [*k].into(), ..Picked::default() }).map(box_edges).unwrap_or_default() {
            put(a, b, Line::Picked);
        }
    }
    out
}

/// The model as it is looked at, as a PNG of a size.
pub(crate) fn photo(st: &mut State, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let world = st.world();
    // Looked at from as far, with what is beside it as the picture is wide.
    let eye = eye_of(st, w as f64, h as f64);
    let origin = st.model().and_then(|m| m.origin).unwrap_or(land::HOME);
    let sun = st.sun.map(|h| land::to_sun(origin, h)).filter(|to| to[2] > 0.0).map(|to| land::shine(&world, to));
    let mut shot = taken(st, &world, &eye, &|_, p| (p, None), sun.as_ref(), false);
    let room = room_of(st, &world);
    if let Some(r) = &room {
        r.dress(&mut shot, &eye, st.lands.here.as_ref().map(|h| &h.1));
        for (p, wide, c) in r.sparks(0.0) {
            if let Some([x, y]) = shot.clear(&eye, p) {
                let wide = wide * w as f32 / 700.0;
                super::share::ink(&mut shot.rgba, w, h, [[x - wide / 2.0, y], [x + wide / 2.0, y]], wide, c);
            }
        }
    }
    let line = eye.horizon().unwrap_or(if eye.fore[2] < -0.02 { 0.0 } else { h as f64 }).clamp(0.0, h as f64);
    let mut out = vec![255u8; w * h * 4];
    for y in 0..h {
        let k = (y as f64 / line.max(1.0)).min(1.0) as f32;
        let c = if (y as f64) < line {
            [0, 1, 2].map(|i| f32::from(SKY[0][i]) * (1.0 - k) + f32::from(SKY[1][i]) * k)
        } else {
            GROUND.map(f32::from)
        };
        for x in 0..w {
            let i = (y * w + x) * 4;
            let a = f32::from(shot.rgba[i + 3]) / 255.0;
            for j in 0..3 {
                out[i + j] = (f32::from(shot.rgba[i + j]) * a + c[j] * (1.0 - a)) as u8;
            }
        }
    }
    let wide = w as f32 / 1000.0;
    for (l, k) in lines(&world, &eye, &shot, &Picked::default(), None, st.lands.here.is_some(), room.as_ref()) {
        if matches!(k, Line::Axis(_) | Line::Grid) {
            continue;
        }
        if let Some(s) = stroke_of(k) {
            super::share::ink(&mut out, w, h, l.map(|q| [q.x, q.y]), s.width * wide, s.color.to_srgba_unmultiplied());
        }
    }
    super::share::png(&out, w, h)
}

/// What is said over the picture: the place meant, the way it keeps to, and the size.
fn marks(st: &mut State, ui: &Ui, rect: Rect, eye: &Eye, q: Option<&(Pos2, Snap)>, even: Option<&'static str>) {
    let p = ui.painter().with_clip_rect(rect);
    let w = st.world();
    let ways = st.ways();
    let s = &w.solid;
    let to = |v: V3| eye.see(v).map(|q| rect.min + vec2(q[0] as f32, q[1] as f32));
    let line = |a: V3, b: V3| eye.line(a, b).map(|l| l.map(|q| rect.min + vec2(q[0] as f32, q[1] as f32)));
    let north = [0.0, st.camera.far * 0.45, 0.0];
    if eye.fore[2] < -0.05
        && st.room.is_none()
        && s.clear(eye, north)
        && let Some(n) = to(north)
    {
        p.text(n, Align2::CENTER_BOTTOM, tl!("N"), FontId::proportional(12.0), COLORS[1]);
    }
    if let Some(from) = st.boxed
        && let Some(at) = ui.input(|i| i.pointer.interact_pos())
    {
        let b = Rect::from_two_pos(from, at);
        p.rect(b, 0.0, BLUE.gamma_multiply(0.10), Stroke::new(1.0, BLUE), StrokeKind::Middle);
    }
    if let Some(from) = st.act.as_ref().and_then(Act::from)
        && let Some(k) = st.lock.or(match q.map(|q| q.1.kind) {
            Some(Kind::Along(k)) => Some(k),
            _ => None,
        })
        && let Some(d) = ways.get(k)
        && let Some(l) = line(sub(from, mul(*d, 500.0)), add(from, mul(*d, 500.0)))
    {
        p.extend(Shape::dashed_line(&l, Stroke::new(1.2, COLORS[k.min(3)]), 5.0, 4.0));
    }
    match st.act.as_ref().or(st.last.as_ref()) {
        Some(Act::Tape { from, to: end }) => {
            if let Some([a, b]) = line(*from, *end) {
                p.line_segment([a, b], Stroke::new(1.6, INK));
                for e in [a, b] {
                    p.circle_filled(e, 3.0, INK);
                }
                tag(&p, a + (b - a) * 0.5 - vec2(0.0, 14.0), &metres(dist(*from, *end)));
            }
        }
        Some(Act::Build { what: What::Wall { path, to: end, closed, .. }, .. }) if st.act.is_some() => {
            let last = path.last().copied().unwrap_or(*end);
            for [a, b] in path.windows(2).map(|w| [w[0], w[1]]).chain((!closed).then_some([last, *end])) {
                if let Some(l) = line(a, b) {
                    p.line_segment(l, Stroke::new(1.6, BLUE));
                }
            }
        }
        Some(Act::Build { what: What::Stairs { from, to: end, .. } | What::Building { from, to: end, .. }, .. }) if st.act.is_some() => {
            if let Some(l) = line(*from, *end) {
                p.line_segment(l, Stroke::new(1.6, BLUE));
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
                    p.extend(Shape::dashed_line(&l, Stroke::new(1.2, BLUE), 4.0, 3.0));
                }
            }
        }
        _ => {}
    }
    if st.tool == Tool::Scale {
        let shown = &st.drawn.world;
        if let Some(b) = shown.bounds_of(&st.picked) {
            for (g, _, ways) in tools::grips(b) {
                if let Some(c) = to(g) {
                    let near = q.is_some_and(|q| q.0.distance(c) < 12.0);
                    let fill = if near { COLORS[0] } else { COLORS[1] };
                    let r = if ways.iter().filter(|w| **w).count() > 1 { 7.0 } else { 6.0 };
                    p.rect(Rect::from_center_size(c, vec2(r, r)), 0.0, fill, Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
                }
            }
        }
    }
    let Some((at, q)) = q else { return };
    let quiet = [Tool::Select, Tool::Orbit, Tool::Pan, Tool::Walk, Tool::Eraser, Tool::Paint, Tool::Scale, Tool::Roof, Tool::Insert];
    if !ui.rect_contains_pointer(rect) || quiet.contains(&st.tool) {
        return;
    }
    let free = matches!(st.tool, Tool::Push | Tool::Offset | Tool::Dig);
    let (color, word) = match q.kind {
        Kind::End if len(q.p) < NEAR && s.used().iter().all(|k| len(s.p(*k)) > NEAR) => (Color32::from_rgb(250, 190, 30), "Origin"),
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
        StrokeKind::Outside,
    );
    p.galley(at, g, INK);
}
