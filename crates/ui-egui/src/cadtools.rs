//! A CAD program's drawing tools on the map: offset, mirror, array, fillet, chamfer, trim, extend
//! and dimensions, each a click or two with its numbers in a small bar over the map; and lengths
//! typed while a line is drawn, as AutoCAD takes them.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::Tool;
use rustgis_engine::cmd::cad::{self, CAD_TOOLS};
use rustgis_engine::geom::Coord;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::mapview::{halo_text, lonlat_to_screen, snapped};
use crate::theme::Tokens;

/// The numbers of the bar, and the places clicked so far.
pub struct State {
    distance: f64,
    radius: f64,
    chamfer: f64,
    keep: bool,
    /// An array round a place, rather than in rows and columns.
    round: bool,
    grid: [u32; 2],
    gap: [f64; 2],
    count: u32,
    sweep: f64,
    kind: &'static str,
    places: Vec<Coord>,
    /// What is being typed for the next place.
    typed: String,
    last: &'static str,
    /// What a drawing saved holds besides its lines.
    pub(crate) labels: bool,
    pub(crate) fills: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            distance: 5.0,
            radius: 5.0,
            chamfer: 2.0,
            keep: true,
            round: false,
            grid: [3, 3],
            gap: [10.0, 10.0],
            count: 6,
            sweep: 360.0,
            kind: "aligned",
            places: Vec::new(),
            typed: String::new(),
            last: "offset",
            labels: true,
            fills: false,
        }
    }
}

const KINDS: [(&str, &str); 3] = [("aligned", "Aligned"), ("horizontal", "Horizontal"), ("vertical", "Vertical")];

fn tool_of(app: &RustGisApp) -> Option<&'static str> {
    if let Tool::Cad(t) = app.session.tool { Some(t) } else { None }
}

pub(crate) fn cancel(app: &mut RustGisApp) {
    app.cad.places.clear();
    app.cad.typed.clear();
}

fn run(app: &mut RustGisApp, id: &str, p: Value) -> bool {
    match app.run(id, p) {
        Ok(_) => true,
        Err(e) => {
            app.session.notify(e, true);
            false
        }
    }
}

fn pair(c: Coord) -> [f64; 2] {
    [c.x, c.y]
}

/// Whether nothing the tool works on is selected yet: a click then picks it.
fn picks(app: &RustGisApp, tool: &str) -> bool {
    matches!(tool, "offset" | "mirror" | "array") && app.session.map().selection_count() == 0
}

pub(crate) fn click(app: &mut RustGisApp, c: Coord, shift: bool) {
    let Some(tool) = tool_of(app) else { return };
    if picks(app, tool) || (shift && matches!(tool, "offset" | "mirror" | "array")) {
        let mode = if shift { "add" } else { "new" };
        run(app, "select.atPoint", json!({"lon": c.x, "lat": c.y, "mode": mode}));
        return;
    }
    // Where a place matters, it snaps to what is near it.
    let at = if matches!(tool, "mirror" | "array" | "dimension") && app.cad.places.len() < 2 { snapped(app, c) } else { c };
    let at = match app.cad.places.last() {
        Some(from) if shift && app.cad.places.len() == 1 => cad::squared(&app.session, *from, at),
        _ => at,
    };
    place(app, tool, at);
}

/// A place given to the tool, by a click or typed.
fn place(app: &mut RustGisApp, tool: &str, at: Coord) {
    app.cad.typed.clear();
    let d = &app.cad;
    match tool {
        "offset" => {
            let p = json!({"distance": d.distance, "towards": pair(at), "keep": d.keep});
            run(app, "edit.offset", p);
        }
        "fillet" | "chamfer" => {
            let (key, size) = if tool == "fillet" { ("radius", d.radius) } else { ("distance", d.chamfer) };
            run(app, &format!("edit.{tool}"), json!({key: size, "at": pair(at)}));
        }
        "trim" | "extend" => {
            run(app, &format!("edit.{tool}"), json!({"at": pair(at)}));
        }
        "array" if d.round => {
            let p = json!({"count": d.count, "center": pair(at), "sweep": d.sweep});
            run(app, "edit.array", p);
        }
        "mirror" => {
            app.cad.places.push(at);
            if let [a, b] = app.cad.places.as_slice() {
                let p = json!({"from": pair(*a), "to": pair(*b), "keep": app.cad.keep});
                app.cad.places.clear();
                run(app, "edit.mirror", p);
            }
        }
        "dimension" => {
            app.cad.places.push(at);
            if let [a, b, c] = app.cad.places.as_slice() {
                let p = json!({"from": pair(*a), "to": pair(*b), "through": pair(*c), "kind": app.cad.kind});
                app.cad.places.clear();
                // The layer drawn in stays the one it was: a dimension goes in its own.
                let layer = app.session.active_layer;
                run(app, "edit.dimension", p);
                app.session.active_layer = layer.or(app.session.active_layer);
            }
        }
        _ => {}
    }
}

/// The place a line being drawn goes on from: the sketch's last, or the tool's.
fn from(app: &RustGisApp) -> Option<Coord> {
    if app.session.tool.draws_edit() || matches!(app.session.tool, Tool::Measure | Tool::MeasureArea) {
        let (pts, done) = app.map.sketch_points();
        return pts.last().copied().filter(|_| !done);
    }
    let one = app.cad.places.len() == 1 && matches!(tool_of(app), Some("mirror" | "dimension"));
    one.then(|| app.cad.places.first().copied()).flatten()
}

/// Where the next place of a line being drawn goes: with Shift, level, upright or half way.
pub(crate) fn aimed(app: &RustGisApp, c: Coord, shift: bool) -> Coord {
    match from(app).filter(|_| shift) {
        Some(f) => cad::squared(&app.session, f, c),
        None => c,
    }
}

/// A length typed while a line is drawn, kept until Enter puts the place down; true when it was
/// (Enter then doesn't finish the line).
pub(crate) fn typing(app: &mut RustGisApp, ui: &Ui) -> bool {
    let Some(start) = from(app) else {
        app.cad.typed.clear();
        return false;
    };
    if ui.ctx().egui_wants_keyboard_input() {
        return false;
    }
    let mut enter = false;
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Text(t) if t.chars().all(|c| c.is_ascii_digit() || "@<.,-".contains(c)) => {
                if app.cad.typed.len() < 40 {
                    app.cad.typed.push_str(t);
                }
                false
            }
            egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } if !app.cad.typed.is_empty() => {
                enter = true;
                false
            }
            egui::Event::Key { key: egui::Key::Backspace | egui::Key::Delete, pressed: true, .. } if !app.cad.typed.is_empty() => {
                app.cad.typed.pop();
                false
            }
            egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } if !app.cad.typed.is_empty() => {
                app.cad.typed.clear();
                false
            }
            _ => true,
        });
    });
    if !enter {
        return false;
    }
    let text = std::mem::take(&mut app.cad.typed);
    let towards = app.map.pointer_lonlat.unwrap_or(start);
    match cad::typed_place(&app.session, start, towards, &text) {
        Some(c) => match tool_of(app) {
            Some(t) => place(app, t, c),
            None => app.map.push_sketch_point(c, app.session.tool == Tool::MeasureArea),
        },
        None => app.session.notify(crate::i18n::fmt("'{text}' isn't a length: 25, 25<90 or @10,5", &[("text", &text)]), true),
    }
    ui.ctx().request_repaint();
    true
}

/// What is typed, or the length and direction of the line on to the pointer, by the pointer; and
/// what the tool in hand would draw.
pub(crate) fn draw(app: &RustGisApp, ui: &Ui, p: &egui::Painter, rect: Rect) {
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|q| rect.contains(*q));
    let shift = ui.input(|i| i.modifiers.shift);
    let to = |c: Coord| lonlat_to_screen(app, rect, c);
    let ink = Color32::from_rgb(0xC6, 0x28, 0x28);
    if let Some(f) = from(app)
        && let Some(q) = pointer
        && let Some(c) = app.map.pointer_lonlat.map(|c| aimed(app, c, shift))
    {
        let measuring = matches!(app.session.tool, Tool::Measure | Tool::MeasureArea);
        let text = if !app.cad.typed.is_empty() {
            Some(format!("{}▏", app.cad.typed))
        } else if measuring {
            None
        } else {
            cad::length_and_turn(&app.session, f, c)
                .map(|(l, turn)| format!("{}  {turn:.1}°", crate::measure_units::distance(l, app.ui.measurement_imperial)))
        };
        if let Some(t) = text {
            halo_text(p, q + vec2(0.0, 24.0), &t, 12.5, 0.0);
        }
    }
    let Some(tool) = tool_of(app) else { return };
    let mut pts: Vec<Pos2> = app.cad.places.iter().filter_map(|c| to(*c)).collect();
    if pts.is_empty() {
        return;
    }
    let next = app.map.pointer_lonlat.filter(|_| pointer.is_some()).map(|c| aimed(app, c, shift)).and_then(to);
    let marks = pts.clone();
    pts.extend(next);
    match (tool, pts.as_slice()) {
        ("dimension", [a, b, c]) => {
            let turn = match app.cad.kind {
                "horizontal" => Some(0.0),
                "vertical" => Some(std::f64::consts::FRAC_PI_2),
                _ => None,
            };
            let at = |q: &Pos2| Coord::new(f64::from(q.x), f64::from(q.y));
            for l in rustgis_engine::analysis::drafting::dimension(at(a), at(b), at(c), turn, 9.0).into_iter().flat_map(|d| d.0) {
                p.add(egui::Shape::line(l.iter().map(|c| pos2(c.x as f32, c.y as f32)).collect(), Stroke::new(1.5, ink)));
            }
        }
        (_, [a, b, ..]) => {
            p.extend(egui::Shape::dashed_line(&[*a, *b], Stroke::new(1.5, ink), 7.0, 4.0));
        }
        _ => {}
    }
    for s in marks {
        p.circle_filled(s, 3.5, Color32::WHITE);
        p.circle_stroke(s, 3.5, Stroke::new(1.6, ink));
    }
}

/// A small picture of a tool.
fn picture(p: &egui::Painter, r: Rect, tool: &str, color: Color32, accent: Color32) {
    let at = |x: f32, y: f32| pos2(r.min.x + x * r.width(), r.min.y + y * r.height());
    let line = |pts: &[(f32, f32)], c: Color32| {
        p.add(egui::Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), Stroke::new(1.5, c)));
    };
    let arc = |x: f32, y: f32, k: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=8).map(|i| from + (to - from) * i as f32 / 8.0).map(|a| (x + k * a.cos(), y + k * a.sin())).collect()
    };
    let half = std::f32::consts::FRAC_PI_2;
    match tool {
        "offset" => {
            line(&[(0.0, 1.0), (0.0, 0.0), (1.0, 0.0)], color);
            line(&[(0.4, 1.0), (0.4, 0.4), (1.0, 0.4)], accent);
        }
        "mirror" => {
            line(&[(0.0, 0.1), (0.35, 0.5), (0.0, 0.9), (0.0, 0.1)], color);
            line(&[(1.0, 0.1), (0.65, 0.5), (1.0, 0.9), (1.0, 0.1)], accent);
            line(&[(0.5, 0.0), (0.5, 0.35)], color);
            line(&[(0.5, 0.65), (0.5, 1.0)], color);
        }
        "array" => {
            for (i, (x, y)) in [(0.0, 0.6), (0.6, 0.6), (0.0, 0.0), (0.6, 0.0)].into_iter().enumerate() {
                let c = if i == 0 { color } else { accent };
                p.rect_stroke(Rect::from_min_max(at(x, y), at(x + 0.4, y + 0.4)), 0.0, Stroke::new(1.4, c), egui::StrokeKind::Inside);
            }
        }
        "fillet" => {
            line(&[(0.0, 1.0), (0.0, 0.6)], color);
            line(&arc(0.6, 0.6, 0.6, 2.0 * half, 3.0 * half), accent);
            line(&[(0.6, 0.0), (1.0, 0.0)], color);
        }
        "chamfer" => {
            line(&[(0.0, 1.0), (0.0, 0.55)], color);
            line(&[(0.0, 0.55), (0.55, 0.0)], accent);
            line(&[(0.55, 0.0), (1.0, 0.0)], color);
        }
        "trim" => {
            line(&[(0.5, 0.0), (0.5, 1.0)], color);
            line(&[(0.0, 0.5), (0.5, 0.5)], color);
            line(&[(0.62, 0.5), (0.76, 0.5)], accent);
            line(&[(0.86, 0.5), (1.0, 0.5)], accent);
        }
        "extend" => {
            line(&[(1.0, 0.0), (1.0, 1.0)], color);
            line(&[(0.0, 0.5), (0.45, 0.5)], color);
            line(&[(0.45, 0.5), (0.95, 0.5)], accent);
            line(&[(0.75, 0.3), (0.95, 0.5), (0.75, 0.7)], accent);
        }
        _ => {
            line(&[(0.0, 0.1), (0.0, 0.9)], color);
            line(&[(1.0, 0.1), (1.0, 0.9)], color);
            line(&[(0.0, 0.5), (1.0, 0.5)], accent);
            line(&[(0.2, 0.32), (0.0, 0.5), (0.2, 0.68)], accent);
            line(&[(0.8, 0.32), (1.0, 0.5), (0.8, 0.68)], accent);
        }
    }
}

/// Takes a tool in hand, with editing turned on for it.
pub(crate) fn choose(app: &mut RustGisApp, tool: &'static str, code: &str) {
    cancel(app);
    crate::digitize::cancel(app);
    app.map.cancel_sketch();
    app.cad.last = tool;
    if !app.session.map().editing.settings.enabled && !run(app, "edit.enable", json!({"on": true})) {
        return;
    }
    run(app, "tool.set", json!({"tool": code}));
}

/// The tools with their pictures, one to a row.
fn list(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    for (tool, code, name) in CAD_TOOLS {
        let on = tool_of(app) == Some(*tool);
        let resp = ui.add(egui::Button::selectable(on, format!("       {}", tl!(*name))));
        let r = Rect::from_center_size(pos2(resp.rect.min.x + 14.0, resp.rect.center().y), vec2(13.0, 13.0));
        picture(ui.painter(), r, tool, t.icon, t.accent);
        if resp.clicked() {
            choose(app, tool, code);
            ui.close();
        }
    }
}

/// The toolbar's two buttons: the tool used last, and all of them.
pub(crate) fn toolbar(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let last = app.cad.last;
    let (code, name) = CAD_TOOLS.iter().find(|s| s.0 == last).map_or(("cadOffset", "Offset Lines"), |s| (s.1, s.2));
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let on = tool_of(app).is_some();
    let label = crate::i18n::fmt("CAD Tools: {name}", &[("name", tl!(name))]);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &label));
    if on {
        ui.painter().rect_filled(r, 4.0, t.checked);
        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    picture(ui.painter(), r.shrink(6.5), last, t.icon, t.accent);
    if resp.on_hover_text(label).clicked() {
        choose(app, last, code);
    }
    ui.menu_button(egui::RichText::new("▾").size(11.0), |ui| list(app, ui)).response.on_hover_text(tl!("CAD Tools"));
}

pub(crate) fn menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("CAD Tools"), |ui| list(app, ui));
}

/// The map saved as an AutoCAD drawing: its two file types, and what goes in besides the lines.
pub(crate) fn save_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("Save as CAD Drawing"), |ui| {
        for (ext, name) in [("dwg", "DWG…"), ("dxf", "DXF…")] {
            if ui.button(name).clicked() {
                run(app, "ui.exportCad", json!({"format": ext}));
                ui.close();
            }
        }
        ui.separator();
        ui.checkbox(&mut app.cad.labels, tl!("Labels"));
        ui.checkbox(&mut app.cad.fills, tl!("Polygon Fills"));
    });
}

/// The bar over the map while a tool is in hand: its numbers.
pub(crate) fn bar(app: &mut RustGisApp, ui: &mut Ui, rect: Rect) {
    let Some(tool) = tool_of(app) else { return };
    if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel(app);
    }
    let t = Tokens::get(ui.ctx());
    let selected = app.session.map().selection_count();
    egui::Area::new(egui::Id::unique("cad_bar"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(rect.center().x, rect.min.y + 8.0))
        .pivot(egui::Align2::CENTER_TOP)
        .constrain_to(rect)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(t.menu)
                .stroke(Stroke::new(1.0, t.border_strong))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().button_padding = vec2(5.0, 1.0);
                        let name = CAD_TOOLS.iter().find(|s| s.0 == tool).map_or("", |s| s.2);
                        ui.menu_button(format!("{} ▾", tl!(name)), |ui| list(app, ui));
                        numbers(app, ui, tool, selected);
                    });
                });
        });
}

fn field(ui: &mut Ui, v: &mut f64, name: &str, tip: &'static str, range: std::ops::RangeInclusive<f64>, unit: &str) {
    let r = ui.add(egui::DragValue::new(v).range(range).speed(0.1).max_decimals(3).prefix(name).suffix(unit));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!(tip)));
    r.on_hover_text(tl!(tip));
}

fn whole(ui: &mut Ui, v: &mut u32, name: &str, tip: &'static str, range: std::ops::RangeInclusive<u32>) {
    let r = ui.add(egui::DragValue::new(v).range(range).speed(0.05).prefix(name));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!(tip)));
    r.on_hover_text(tl!(tip));
}

fn numbers(app: &mut RustGisApp, ui: &mut Ui, tool: &str, selected: usize) {
    let far = 0.001..=100_000.0;
    let mut go: Option<(&str, Value)> = None;
    let d = &mut app.cad;
    match tool {
        "offset" => {
            field(ui, &mut d.distance, "↔ ", "How far", far, " m");
            ui.checkbox(&mut d.keep, tl!("Keep Original"));
        }
        "mirror" => {
            ui.checkbox(&mut d.keep, tl!("Keep Original"));
        }
        "array" => {
            ui.selectable_value(&mut d.round, false, tl!("Rows"));
            ui.selectable_value(&mut d.round, true, tl!("Round"));
            if d.round {
                whole(ui, &mut d.count, "× ", "How many", 2..=1000);
                field(ui, &mut d.sweep, "∠ ", "How far round", -360.0..=360.0, "°");
            } else {
                let gap = -100_000.0..=100_000.0;
                whole(ui, &mut d.grid[1], "↔ ", "Columns", 1..=1000);
                field(ui, &mut d.gap[0], "", "Between columns", gap.clone(), " m");
                whole(ui, &mut d.grid[0], "↕ ", "Rows", 1..=1000);
                field(ui, &mut d.gap[1], "", "Between rows", gap, " m");
                if ui.add_enabled(selected > 0, egui::Button::new(tl!("Make"))).clicked() {
                    go = Some(("edit.array", json!({"rows": d.grid[0], "columns": d.grid[1], "dx": d.gap[0], "dy": d.gap[1]})));
                }
            }
        }
        "fillet" | "chamfer" => {
            let round = tool == "fillet";
            if round {
                field(ui, &mut d.radius, "R ", "Radius", 0.0..=100_000.0, " m");
            } else {
                field(ui, &mut d.chamfer, "↔ ", "Distance from the corner", far, " m");
            }
            let tip = tl!("Every corner of the selected features; two selected lines are joined");
            if ui.add_enabled(selected > 0, egui::Button::new(tl!("All Corners"))).on_hover_text(tip).clicked() {
                go = Some(if round {
                    ("edit.fillet", json!({"radius": d.radius}))
                } else {
                    ("edit.chamfer", json!({"distance": d.chamfer}))
                });
            }
        }
        "dimension" => {
            for (kind, name) in KINDS {
                ui.selectable_value(&mut d.kind, kind, tl!(name));
            }
        }
        _ => {}
    }
    if let Some((id, p)) = go {
        run(app, id, p);
    }
}

/// What to do, said at the foot of the map.
pub(crate) fn hint(app: &RustGisApp, tool: &str) -> &'static str {
    if picks(app, tool) {
        return "Click the feature to work on";
    }
    match (tool, app.cad.places.len()) {
        ("offset", _) => "Click the side it goes to",
        ("mirror", 0) => "Click where the mirror line begins",
        ("mirror", _) => "Click where it ends (Shift: straight)",
        ("array", _) if app.cad.round => "Click the middle they go round",
        ("array", _) => "Set the rows and columns, then Make",
        ("fillet" | "chamfer", _) => "Click by a corner",
        ("trim", _) => "Click the part of a line to take out",
        ("extend", _) => "Click by the end of a line",
        (_, 0) => "Click the first place",
        (_, 1) => "Click the second place",
        _ => "Click where the dimension goes",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_offset_trimmed_and_dimensioned_by_clicks() {
        let mut app = RustGisApp::with_sample();
        let fc = json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "properties": {}, "geometry": {"type": "LineString", "coordinates": [[104.90, 11.55], [104.902, 11.55]]}},
            {"type": "Feature", "properties": {}, "geometry": {"type": "LineString", "coordinates": [[104.901, 11.549], [104.901, 11.551]]}}]});
        app.run("layer.addDataText", json!({"fileName": "l.geojson", "text": fc.to_string(), "name": "Lines"})).unwrap();
        app.run("layer.zoomTo", json!({"layer": "Lines"})).unwrap();
        let lines = app.session.active_layer;
        let count = |app: &RustGisApp| app.session.map().layer_by_name("Lines").map_or(0, |l| l.dataset.features.len());
        choose(&mut app, "offset", "cadOffset");
        assert_eq!(tool_of(&app), Some("offset"));
        app.run("select.clear", json!({})).ok();
        assert_eq!(hint(&app, "offset"), "Click the feature to work on");
        click(&mut app, Coord::new(104.9005, 11.55), false);
        assert_eq!(app.session.map().selection_count(), 1);
        click(&mut app, Coord::new(104.9005, 11.5495), false);
        assert_eq!(count(&app), 3);
        choose(&mut app, "trim", "cadTrim");
        click(&mut app, Coord::new(104.9015, 11.55), false);
        let e = app.session.map().layer_by_name("Lines").and_then(|l| l.dataset.features.geometry(0)).map(|g| g.extent()).unwrap();
        assert!((e.max_x - 104.901).abs() < 1e-6, "{e:?}");
        choose(&mut app, "dimension", "cadDimension");
        for c in [(104.90, 11.55), (104.901, 11.55), (104.9005, 11.5495)] {
            click(&mut app, Coord::new(c.0, c.1), false);
        }
        let d = app.session.map().layer_by_name(cad::DIMENSIONS).unwrap();
        assert_eq!(d.dataset.features.len(), 1);
        assert!(app.session.active_layer == lines && app.cad.places.is_empty());
    }

    #[test]
    fn lengths_are_typed_from_the_last_place() {
        let app = RustGisApp::with_sample();
        let (a, b) = (Coord::new(104.9, 11.55), Coord::new(104.91, 11.55));
        let long = |t: &str| cad::length_and_turn(&app.session, a, cad::typed_place(&app.session, a, b, t).unwrap()).unwrap();
        let near = |x: (f64, f64), l: f64, turn: f64| assert!((x.0 - l).abs() < 1e-3 && (x.1 - turn).abs() < 0.01, "{x:?}");
        near(long("25<90"), 25.0, 90.0);
        near(long("@3,4"), 5.0, 53.1301);
        assert!((long("25").0 - 25.0).abs() < 1e-3 && !(1.0..359.0).contains(&long("25").1));
        assert!(cad::typed_place(&app.session, a, b, "x").is_none());
        let c = cad::squared(&app.session, a, Coord::new(104.901, 11.5501));
        let level = cad::length_and_turn(&app.session, a, c).unwrap();
        assert!((level.0 - 109.04).abs() < 0.05 && level.1.abs() < 0.01, "{level:?}");
    }
}
