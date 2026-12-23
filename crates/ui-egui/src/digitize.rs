//! Digitizing with an illustration program's tools: ready shapes dragged on the map or put down
//! at a size in metres, the Pen's curves and the Pencil's freehand line, each a new feature or
//! added to, cut out of or kept within the polygons already there.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::Tool;
use rustgis_engine::cmd::shapes::{self, SHAPE_TOOLS};
use rustgis_engine::geom::Coord;
use rustgis_engine::map::layout::{DrawnPath, PathNode};
use serde_json::json;

use crate::RustGisApp;
use crate::mapview::{lonlat_to_screen, screen_to_lonlat};
use crate::theme::Tokens;

/// What a drawn shape does to the polygons there: (code for `edit.combineShape`, name, tip).
const HOWS: [(&str, &str, &str); 5] = [
    ("new", "New", "Each shape is a new feature"),
    ("union", "Add", "Joined to the selected polygon"),
    ("subtract", "Cut Out", "Cut out of the selected polygons, or those under it: a pond, a road, a hole"),
    ("intersect", "Keep Inside", "Only what is inside the shape is kept"),
    ("exclude", "Exclude", "Added, but cut out where they overlap"),
];

/// The drawing under way, and the settings of the bar.
pub struct State {
    how: usize,
    /// The size a click puts a shape down at, in metres, and its turn in degrees.
    size: [f64; 2],
    turn: f64,
    /// The box being dragged, on the screen.
    drag: Option<[Pos2; 2]>,
    /// The Pencil's line, on the screen.
    line: Vec<Pos2>,
    /// The Pen's nodes in longitude and latitude, and whether the last one's handle is pulled.
    pen: Vec<PathNode>,
    pull: bool,
    /// The shape chosen last, for the toolbar's button.
    last: &'static str,
}

impl Default for State {
    fn default() -> Self {
        State { how: 0, size: [20.0, 10.0], turn: 0.0, drag: None, line: Vec::new(), pen: Vec::new(), pull: false, last: "rectangle" }
    }
}

fn shape_of(app: &RustGisApp) -> Option<&'static str> {
    if let Tool::Shape(s) = app.session.tool { Some(s) } else { None }
}

fn at(c: Coord) -> PathNode {
    PathNode::corner(c.x, c.y)
}

/// Whether the Pen has a line begun, which Enter, a double-click or a right-click ends.
pub(crate) fn begun(app: &RustGisApp) -> bool {
    shape_of(app) == Some("pen") && !app.digitize.pen.is_empty()
}

pub(crate) fn cancel(app: &mut RustGisApp) {
    let d = &mut app.digitize;
    d.drag = None;
    d.line.clear();
    d.pen.clear();
    d.pull = false;
}

/// A press that begins to drag; false where this tool doesn't take it.
pub(crate) fn drag_start(app: &mut RustGisApp, rect: Rect, origin: Pos2) -> bool {
    let Some(shape) = shape_of(app) else { return false };
    let place = screen_to_lonlat(app, rect, origin);
    let first = first_on_screen(app, rect);
    let d = &mut app.digitize;
    match shape {
        "pen" => {
            if first.is_some_and(|f| f.distance(origin) < 9.0) && d.pen.len() > 1 {
                finish_pen(app, rect, true);
                return true;
            }
            let Some(c) = place else { return false };
            d.pen.push(at(c));
            d.pull = true;
        }
        "pencil" => d.line = vec![origin],
        _ => d.drag = Some([origin, origin]),
    }
    true
}

pub(crate) fn drag_to(app: &mut RustGisApp, rect: Rect, p: Pos2, shift: bool) {
    let c = screen_to_lonlat(app, rect, p);
    let d = &mut app.digitize;
    if d.pull {
        if let (Some(c), Some(n)) = (c, d.pen.last_mut()) {
            n.handle_out = Some([c.x, c.y]);
            n.handle_in = Some([2.0 * n.x - c.x, 2.0 * n.y - c.y]);
        }
    } else if let Some([a, b]) = &mut d.drag {
        *b = p;
        if shift {
            // As wide as it is high.
            let v = p - *a;
            let side = v.x.abs().max(v.y.abs());
            *b = *a + vec2(side * v.x.signum(), side * v.y.signum());
        }
    } else if d.line.last().is_some_and(|l| l.distance(p) > 2.0) && d.line.len() < 20_000 {
        d.line.push(p);
    }
}

pub(crate) fn drag_stop(app: &mut RustGisApp, rect: Rect) {
    let d = &mut app.digitize;
    d.pull = false;
    if let Some([a, b]) = d.drag.take() {
        let r = Rect::from_two_pos(a, b);
        if r.width() > 3.0 && r.height() > 3.0 {
            let rings = placed(app, r);
            finish(app, rect, &rings, true);
        }
        return;
    }
    let line = std::mem::take(&mut d.line);
    if line.len() < 3 {
        return;
    }
    let closed = closes(app);
    let pts: Vec<(f64, f64)> = line.iter().map(|p| (f64::from(p.x), f64::from(p.y))).collect();
    let nodes = DrawnPath::smooth_freehand(&pts, 1.5, closed);
    let ring = flat(&nodes, closed, |x, y| pos2(x as f32, y as f32));
    finish(app, rect, &[ring], closed);
}

/// A click: a node of the Pen, or the shape at the size set.
pub(crate) fn click(app: &mut RustGisApp, rect: Rect, p: Pos2, c: Coord) {
    match shape_of(app) {
        Some("pen") => {
            if app.digitize.pen.len() > 1 && first_on_screen(app, rect).is_some_and(|f| f.distance(p) < 9.0) {
                finish_pen(app, rect, true);
            } else {
                app.digitize.pen.push(at(c));
            }
        }
        Some("pencil") | None => {}
        Some(_) => {
            if let Some(r) = sized(app, rect, p) {
                let rings = placed(app, r);
                finish(app, rect, &rings, true);
            }
        }
    }
}

/// Ends the Pen's line: closed on a polygon layer.
pub(crate) fn finish_pen(app: &mut RustGisApp, rect: Rect, close: bool) {
    let closed = close || closes(app);
    let mut nodes = std::mem::take(&mut app.digitize.pen);
    app.digitize.pull = false;
    // A double-click's second click put a node where the first did.
    if let [.., a, b] = nodes.as_slice()
        && (a.x - b.x).abs() < 1e-9
        && (a.y - b.y).abs() < 1e-9
    {
        nodes.pop();
    }
    if nodes.len() < if closed { 3 } else { 2 } && !nodes.iter().any(PathNode::is_smooth) {
        return;
    }
    let ring = on_screen(app, rect, &nodes, closed);
    finish(app, rect, &[ring], closed);
}

/// Whether a line drawn by hand closes: on a polygon layer.
fn closes(app: &RustGisApp) -> bool {
    let l = app.session.active_layer.and_then(|id| app.session.map().layer(id));
    l.is_some_and(|l| l.geometry_type() == rustgis_engine::data::GeometryType::Polygon)
}

fn first_on_screen(app: &RustGisApp, rect: Rect) -> Option<Pos2> {
    app.digitize.pen.first().and_then(|n| lonlat_to_screen(app, rect, Coord::new(n.x, n.y)))
}

/// Points along nodes and their curves, on the screen.
fn flat(nodes: &[PathNode], closed: bool, to: impl Fn(f64, f64) -> Pos2) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = nodes.first().map(|n| to(n.x, n.y)).into_iter().collect();
    let n = nodes.len();
    let sides = if closed { n } else { n.saturating_sub(1) };
    for i in 0..sides {
        let (Some(a), Some(b)) = (nodes.get(i), nodes.get((i + 1) % n)) else { continue };
        let (p0, p3) = (to(a.x, a.y), to(b.x, b.y));
        if a.handle_out.is_none() && b.handle_in.is_none() {
            out.push(p3);
            continue;
        }
        let p1 = a.handle_out.map_or(p0, |h| to(h[0], h[1]));
        let p2 = b.handle_in.map_or(p3, |h| to(h[0], h[1]));
        // Closer together on a longer curve, some three pixels apart.
        let long = p0.distance(p1) + p1.distance(p2) + p2.distance(p3);
        let steps = ((long / 6.0) as usize).clamp(4, 60);
        for k in 1..=steps {
            let t = k as f32 / steps as f32;
            let u = 1.0 - t;
            let v = p0.to_vec2() * (u * u * u)
                + p1.to_vec2() * (3.0 * u * u * t)
                + p2.to_vec2() * (3.0 * u * t * t)
                + p3.to_vec2() * (t * t * t);
            out.push(v.to_pos2());
        }
    }
    if closed && out.len() > 1 {
        out.pop();
    }
    out
}

fn on_screen(app: &RustGisApp, rect: Rect, nodes: &[PathNode], closed: bool) -> Vec<Pos2> {
    // Off the globe, where it can't be drawn: the corner it is nearest.
    flat(nodes, closed, |x, y| lonlat_to_screen(app, rect, Coord::new(x, y)).unwrap_or(rect.min))
}

/// The shape chosen, in a box on the screen, turned about its middle.
fn placed(app: &RustGisApp, r: Rect) -> Vec<Vec<Pos2>> {
    let Some(shape) = shape_of(app) else { return Vec::new() };
    let (sin, cos) = (app.digitize.turn as f32).to_radians().sin_cos();
    let c = r.center();
    let turned = |x: f64, y: f64| {
        let v = pos2(r.min.x + x as f32, r.min.y + y as f32) - c;
        c + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
    };
    let rings = shapes::outline(shape, f64::from(r.width()), f64::from(r.height()));
    rings.into_iter().map(|ring| ring.into_iter().map(|(x, y)| turned(x, y)).collect()).collect()
}

/// The box about `p` of the size set in metres.
fn sized(app: &RustGisApp, rect: Rect, p: Pos2) -> Option<Rect> {
    let (a, b) = (screen_to_lonlat(app, rect, p - vec2(20.0, 0.0))?, screen_to_lonlat(app, rect, p + vec2(20.0, 0.0))?);
    let m = rustgis_engine::geom::wgs84_length_m(&[a, b]) / 40.0;
    (m > 0.0).then(|| Rect::from_center_size(p, vec2((app.digitize.size[0] / m) as f32, (app.digitize.size[1] / m) as f32)))
}

/// Makes a feature of outlines on the screen, or changes the ones there with it.
fn finish(app: &mut RustGisApp, rect: Rect, rings: &[Vec<Pos2>], closed: bool) {
    let mut all: Vec<Vec<Coord>> = Vec::new();
    for r in rings {
        let ring: Option<Vec<Coord>> = r.iter().map(|p| screen_to_lonlat(app, rect, *p)).collect();
        let Some(mut ring) = ring else {
            return app.session.notify(tl!("Part of the shape is off the map.").to_string(), true);
        };
        if closed && let Some(f) = ring.first().copied() {
            ring.push(f);
        }
        all.push(ring);
    }
    let Some(outer) = all.first().cloned() else { return };
    let pairs = |r: &Vec<Coord>| r.iter().map(|c| [c.x, c.y]).collect::<Vec<_>>();
    if !closes(app) {
        let geometry = if let [one] = all.as_slice() {
            json!({"type": "LineString", "coordinates": pairs(one)})
        } else {
            json!({"type": "MultiLineString", "coordinates": all.iter().map(pairs).collect::<Vec<_>>()})
        };
        let p = crate::mapview::with_template(app, json!({"geometry": geometry}));
        return crate::featureform::add(app, p, outer, false);
    }
    let geometry = json!({"type": "Polygon", "coordinates": all.iter().map(pairs).collect::<Vec<_>>()});
    let how = HOWS.get(app.digitize.how).map_or("new", |h| h.0);
    if how == "new" {
        let p = crate::mapview::with_template(app, json!({"geometry": geometry}));
        // The form keeps the outline shown while it is filled in.
        let shown = outer.split_last().map_or(Vec::new(), |(_, r)| r.to_vec());
        crate::featureform::add(app, p, shown, true);
    } else if let Err(e) = app.run("edit.combineShape", json!({"geometry": geometry, "how": how})) {
        app.session.notify(e, true);
    }
}

/// What is being drawn, over the map.
pub(crate) fn draw(app: &RustGisApp, ui: &Ui, p: &egui::Painter, rect: Rect) {
    let Some(shape) = shape_of(app) else { return };
    let cut = matches!(HOWS.get(app.digitize.how).map(|h| h.0), Some("subtract"));
    let green = if cut { Color32::from_rgb(0xD0, 0x30, 0x30) } else { Color32::from_rgb(0x16, 0x9A, 0x5A) };
    let stroke = Stroke::new(2.0, green);
    let d = &app.digitize;
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|q| rect.contains(*q));
    if let Some([a, b]) = d.drag {
        for r in placed(app, Rect::from_two_pos(a, b)) {
            p.add(egui::Shape::closed_line(r, stroke));
        }
        size_label(app, p, rect, Rect::from_two_pos(a, b));
    } else if d.line.len() > 1 {
        p.add(egui::Shape::line(d.line.clone(), stroke));
    } else if shape == "pen" && !d.pen.is_empty() {
        let mut nodes = d.pen.clone();
        // On to the pointer.
        if let Some(c) = pointer.filter(|_| !d.pull).and_then(|q| screen_to_lonlat(app, rect, q)) {
            nodes.push(at(c));
        }
        p.add(egui::Shape::line(on_screen(app, rect, &nodes, false), stroke));
        let to = |c: [f64; 2]| lonlat_to_screen(app, rect, Coord::new(c[0], c[1]));
        for n in &d.pen {
            let Some(s) = to([n.x, n.y]) else { continue };
            for h in [n.handle_in, n.handle_out].into_iter().flatten().filter_map(to) {
                p.line_segment([s, h], Stroke::new(1.0, green));
                p.circle_filled(h, 3.0, green);
            }
            p.circle_filled(s, 4.0, Color32::WHITE);
            p.circle_stroke(s, 4.0, Stroke::new(1.8, green));
        }
    } else if !matches!(shape, "pen" | "pencil")
        && let Some(r) = pointer.and_then(|q| sized(app, rect, q))
        && r.width() > 6.0
        && r.width() < rect.width()
    {
        // What a click would put down.
        for ring in placed(app, r) {
            p.add(egui::Shape::closed_line(ring, Stroke::new(1.2, green.gamma_multiply(0.7))));
        }
    }
}

/// The width and height of a dragged box, in metres.
fn size_label(app: &RustGisApp, p: &egui::Painter, rect: Rect, r: Rect) {
    let to = |q: Pos2| screen_to_lonlat(app, rect, q);
    let (Some(a), Some(b), Some(c)) = (to(r.left_top()), to(r.right_top()), to(r.left_bottom())) else { return };
    let unit = |m: f64| crate::measure_units::distance(m, app.ui.measurement_imperial);
    let text = format!("{} × {}", unit(rustgis_engine::geom::wgs84_length_m(&[a, b])), unit(rustgis_engine::geom::wgs84_length_m(&[a, c])));
    crate::mapview::halo_text(p, pos2(r.center().x, r.max.y + 14.0), &text, 13.0, 0.0);
}

/// A small picture of a shape.
fn picture(p: &egui::Painter, r: Rect, shape: &str, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    match shape {
        "pen" => {
            let nodes = [
                PathNode { x: 0.0, y: 1.0, handle_in: None, handle_out: Some([0.1, 0.1]) },
                PathNode { x: 1.0, y: 0.0, handle_in: Some([0.9, 0.9]), handle_out: None },
            ];
            let to = |x: f64, y: f64| pos2(r.min.x + x as f32 * r.width(), r.min.y + y as f32 * r.height());
            p.add(egui::Shape::line(flat(&nodes, false, to), stroke));
            for q in [r.left_bottom(), r.right_top()] {
                p.rect_filled(Rect::from_center_size(q, vec2(4.0, 4.0)), 0.0, color);
            }
        }
        "pencil" => {
            let pts = (0..=12)
                .map(|i| i as f32 / 12.0)
                .map(|t| pos2(r.min.x + t * r.width(), r.center().y + (t * 9.0).sin() * r.height() * 0.35));
            p.add(egui::Shape::line(pts.collect(), stroke));
        }
        _ => {
            // Those that are longer than high look so.
            let wide =
                !matches!(shape, "ellipse" | "ring" | "star" | "cross" | "pentagon" | "hexagon" | "octagon" | "diamond" | "quarterCircle");
            let r = if wide { r.shrink2(vec2(0.0, r.height() * 0.14)) } else { r };
            for ring in shapes::outline(shape, f64::from(r.width()), f64::from(r.height())) {
                p.add(egui::Shape::closed_line(ring.into_iter().map(|(x, y)| r.min + vec2(x as f32, y as f32)).collect(), stroke));
            }
        }
    }
}

/// Every shape in a grid, to choose one.
fn grid(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Grid::new("digitize_shapes").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        for (i, (shape, code, name)) in SHAPE_TOOLS.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
            let on = shape_of(app) == Some(*shape);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(*name)));
            if on || resp.hovered() {
                ui.painter().rect_filled(r, 4.0, if on { t.checked } else { t.hover });
            }
            picture(ui.painter(), r.shrink2(vec2(7.0, 6.0)), shape, t.icon);
            if resp.on_hover_text(tl!(*name)).clicked() {
                choose(app, shape, code);
                ui.close();
            }
            if i % 6 == 5 {
                ui.end_row();
            }
        }
    });
}

fn choose(app: &mut RustGisApp, shape: &'static str, code: &str) {
    cancel(app);
    app.map.cancel_sketch();
    app.digitize.last = shape;
    if let Err(e) = app.run("tool.set", json!({"tool": code})) {
        app.session.notify(e, true);
    }
}

/// The toolbar's two buttons: the shape chosen last, and all of them.
pub(crate) fn toolbar(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let editing = app.session.map().editing.settings.enabled;
    let last = app.digitize.last;
    let (code, name) = SHAPE_TOOLS.iter().find(|s| s.0 == last).map_or(("shapeRectangle", "Rectangle"), |s| (s.1, s.2));
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let on = matches!(app.session.tool, Tool::Shape(_));
    let label = crate::i18n::fmt("Draw a Shape: {name}", &[("name", tl!(name))]);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, editing, on, &label));
    if on {
        ui.painter().rect_filled(r, 4.0, t.checked);
        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if editing && resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    picture(ui.painter(), r.shrink(6.5), last, if editing { t.icon } else { t.text_disabled });
    if resp.on_hover_text(label).clicked() && editing {
        choose(app, last, code);
    }
    ui.add_enabled_ui(editing, |ui| {
        ui.menu_button(egui::RichText::new("▾").size(11.0), |ui| grid(app, ui))
            .response
            .on_hover_text(tl!("Shapes, Pen and Pencil to digitize with"));
    });
}

/// The shapes as a menu, and the selected polygons combined.
pub(crate) fn menu(app: &mut RustGisApp, ui: &mut Ui) {
    let editing = app.session.map().editing.settings.enabled;
    ui.add_enabled_ui(editing, |ui| {
        ui.menu_button(tl!("Draw a Shape"), |ui| grid(app, ui));
        let two = app.session.map().selection_count() > 1;
        ui.add_enabled_ui(two, |ui| {
            ui.menu_button(tl!("Combine Selected Polygons"), |ui| {
                for (how, name) in [
                    ("union", "Join"),
                    ("subtract", "Cut the Others out of the First"),
                    ("intersect", "Keep Where They Overlap"),
                    ("exclude", "Exclude Where They Overlap"),
                ] {
                    if ui.button(tl!(name)).clicked() {
                        if let Err(e) = app.run("edit.combine", json!({"how": how})) {
                            app.session.notify(e, true);
                        }
                        ui.close();
                    }
                }
            });
        });
    });
}

/// The bar over the map while a shape tool is in hand: what the shape does, and its size.
pub(crate) fn bar(app: &mut RustGisApp, ui: &mut Ui, rect: Rect) {
    let Some(shape) = shape_of(app) else { return };
    // The keys of the Pen's line, where no field is typed in.
    if !ui.ctx().egui_wants_keyboard_input() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && begun(app) {
            finish_pen(app, rect, false);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
            app.digitize.pen.pop();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel(app);
        }
    }
    let t = Tokens::get(ui.ctx());
    let polygons = closes(app);
    egui::Area::new(egui::Id::unique("digitize_bar"))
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
                        let name = SHAPE_TOOLS.iter().find(|s| s.0 == shape).map_or("", |s| s.2);
                        ui.menu_button(format!("{} ▾", tl!(name)), |ui| grid(app, ui));
                        if polygons {
                            let (_, now, tip) = HOWS.get(app.digitize.how).copied().unwrap_or(HOWS[0]);
                            let r = egui::ComboBox::from_id_salt("digitize_how").width(80.0).selected_text(tl!(now)).show_ui(ui, |ui| {
                                for (i, (_, name, tip)) in HOWS.iter().enumerate() {
                                    ui.selectable_value(&mut app.digitize.how, i, tl!(*name)).on_hover_text(tl!(*tip));
                                }
                            });
                            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("What the shape does")));
                            r.response.on_hover_text(tl!(tip));
                        }
                        if matches!(shape, "pen" | "pencil") {
                            if begun(app)
                                && ui
                                    .button(tl!("Finish"))
                                    .on_hover_text(tl!("Enter, or a double-click; Backspace takes the last point back"))
                                    .clicked()
                            {
                                finish_pen(app, rect, false);
                            }
                            return;
                        }
                        let d = &mut app.digitize;
                        let field = |ui: &mut Ui, v: &mut f64, name: &str, tip: &str, range: std::ops::RangeInclusive<f64>, unit: &str| {
                            let r = ui.add(egui::DragValue::new(v).range(range).speed(0.5).max_decimals(2).prefix(name).suffix(unit));
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!(tip)));
                            r.on_hover_text(tl!(tip));
                        };
                        field(ui, &mut d.size[0], "↔ ", "The width a click puts it down at", 0.1..=1_000_000.0, " m");
                        field(ui, &mut d.size[1], "↕ ", "The height a click puts it down at", 0.1..=1_000_000.0, " m");
                        field(ui, &mut d.turn, "∠ ", "Its turn", -180.0..=180.0, "°");
                    });
                });
        });
}

/// What to do, said at the foot of the map.
pub(crate) fn hint(shape: &str) -> &'static str {
    match shape {
        "pen" => "Click for corners, drag for curves; click the first point or press Enter to finish",
        "pencil" => "Drag to draw freehand",
        _ => "Drag its box (Shift: regular), or click to put it down at the size above",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_shape_is_a_feature_and_cuts_another() {
        let mut app = RustGisApp::with_sample();
        let sq = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {}, "geometry":
            {"type": "Polygon", "coordinates": [[[104.0, 11.0], [104.4, 11.0], [104.4, 11.4], [104.0, 11.4], [104.0, 11.0]]]}}]});
        app.run("layer.addDataText", json!({"fileName": "p.geojson", "text": sq.to_string(), "name": "Fields"})).unwrap();
        app.session.map_mut().editing.settings.enabled = true;
        app.run("layer.zoomTo", json!({"layer": "Fields"})).unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        app.session.view_size = (800.0, 600.0);
        app.run("tool.set", json!({"tool": "shapeEllipse"})).unwrap();
        let count = |app: &RustGisApp| app.session.map().layer_by_name("Fields").map_or(0, |l| l.dataset.features.len());
        let mid = lonlat_to_screen(&app, rect, Coord::new(104.2, 11.2)).unwrap();
        assert!(drag_start(&mut app, rect, mid - vec2(20.0, 20.0)));
        drag_to(&mut app, rect, mid + vec2(30.0, 20.0), true);
        assert!(app.digitize.drag.is_some_and(|[a, b]| (b - a) == vec2(50.0, 50.0)), "Shift: as wide as high");
        app.digitize.how = 2;
        drag_stop(&mut app, rect);
        let rings = |app: &RustGisApp| match app.session.map().layer_by_name("Fields").and_then(|l| l.dataset.features.geometry(0)) {
            Some(rustgis_engine::data::Geometry::Polygon(p)) => p.iter().map(Vec::len).sum::<usize>(),
            _ => 0,
        };
        assert_eq!((count(&app), rings(&app)), (1, 2), "a hole");
        // Put down at its size in metres.
        app.digitize.how = 0;
        app.digitize.size = [5000.0, 3000.0];
        app.run("tool.set", json!({"tool": "shapeRectangle"})).unwrap();
        click(&mut app, rect, mid, Coord::new(104.2, 11.2));
        assert_eq!(count(&app), 2);
        let g = app.session.map().layer_by_name("Fields").and_then(|l| l.dataset.features.geometry(1)).map(|g| g.extent()).unwrap();
        let wide = rustgis_engine::geom::wgs84_length_m(&[Coord::new(g.min_x, 11.2), Coord::new(g.max_x, 11.2)]);
        assert!((wide - 5000.0).abs() < 10.0, "{wide}");
        // The Pen: two corners and a curve, closed on the first.
        app.run("tool.set", json!({"tool": "shapePen"})).unwrap();
        for q in [vec2(-60.0, 40.0), vec2(60.0, 40.0)] {
            let c = screen_to_lonlat(&app, rect, mid + q).unwrap();
            click(&mut app, rect, mid + q, c);
        }
        drag_start(&mut app, rect, mid - vec2(0.0, 60.0));
        drag_to(&mut app, rect, mid - vec2(40.0, 60.0), false);
        drag_stop(&mut app, rect);
        assert!(begun(&app));
        finish_pen(&mut app, rect, false);
        assert_eq!((count(&app), begun(&app)), (3, false));
    }
}
