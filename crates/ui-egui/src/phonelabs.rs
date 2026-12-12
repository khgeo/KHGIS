//! KHGIS Lite's labs on a phone: one sheet of the touch interface for each of the department's
//! courses, each in steps sized for a finger, for students with a phone and no computer.
//!
//! - **RS Lab** (Remote Sensing): [`crate::rslabphone`].
//! - **Cartography**: data, symbols, labels, basemap, layout design, a cartographic check, save.
//! - **GIS**: data, the attribute table, geoprocessing tools, exercises, save ([`crate::phonegis`]).
//! - **GEE** (Applied GIS and RS): ready-made Earth Engine labs with their code
//!   ([`crate::phonegee`]).
//!
//! Every step runs the commands the desktop's panes run; the desktop has every other option.

use egui::{RichText, Ui, Vec2};
use rustgis_engine::data::GeometryType;
use serde_json::{Value, json};

use crate::RustGisApp;

/// A finger's height.
pub(crate) const TALL: f32 = 44.0;

/// The courses: id (for `?lab=`) and chip label.
pub const COURSES: [(&str, &str); 5] = [("carto", "Carto"), ("gps", "GPS"), ("gis", "GIS"), ("rs", "RS"), ("gee", "GEE")];

/// The labs' choices and steps; `course` indexes [`COURSES`].
#[derive(Default)]
pub struct State {
    pub course: usize,
    pub carto: Carto,
    pub gis: crate::phonegis::State,
    pub gee: crate::phonegee::State,
    pub gps: crate::phonegps::State,
    /// The GPS lab asked for the touch interface's Capture sheet (taken by `rustgis-ui-touch`).
    pub open_capture: bool,
    /// Each course's project while another course is open, with its file: switching courses
    /// puts the open one away and brings that course's back, or starts it on Cambodia.
    projects: Vec<Option<(rustgis_engine::Project, Option<std::path::PathBuf>)>>,
    /// The layout properties' texts being edited: the layout they are of, and each text
    /// element's id and text.
    props: Option<(String, Vec<(u32, String)>, String)>,
}

/// The Cartography lab's choices.
pub struct Carto {
    pub step: usize,
    pub layer: String,
    /// 0 single colour, 1 categories, 2 graduated, 3 proportional symbols.
    pub kind: usize,
    pub field: String,
    pub classes: f64,
    pub method: &'static str,
    pub ramp: String,
    pub page: &'static str,
    pub orient: &'static str,
    pub style: &'static str,
    pub locator: &'static str,
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub sources: String,
    pub log: Vec<(bool, String)>,
}

impl Default for Carto {
    fn default() -> Self {
        Carto {
            step: 0,
            layer: String::new(),
            kind: 0,
            field: String::new(),
            classes: 5.0,
            method: "naturalBreaks",
            ramp: "Viridis".into(),
            page: "a4",
            orient: "",
            style: "classic",
            locator: "globe",
            title: String::new(),
            subtitle: String::new(),
            author: String::new(),
            sources: String::new(),
            log: Vec::new(),
        }
    }
}

/// Opens the lab of a course by its id (`rs`, `carto`, `gis`, `gee`); false for another id.
pub fn set_course(app: &mut RustGisApp, id: &str) -> bool {
    match COURSES.iter().position(|c| c.0 == id) {
        Some(i) => {
            app.ui.phone.course = i;
            true
        }
        None => false,
    }
}

/// Puts Esri's shaded relief (raster tiles) under the map in place of a drawn vector style: on a
/// phone the Standard style's hill shading and contours, traced from elevation tiles as the map
/// moves, make panning and zooming slow. Only when the map shows a KHGIS map style (the start-up
/// default); a basemap the user chose stays.
pub fn light_basemap(app: &mut RustGisApp) {
    use rustgis_engine::render::rustgis_tiles::khgis_styles;
    let styled = app.session.map().tiles.iter().any(|t| !t.overlay && khgis_styles::parse(&t.url).is_some());
    if !styled {
        return;
    }
    let (name, url, attribution, max_zoom) = rustgis_engine::sample::WEB_BASEMAPS[0];
    let was_dirty = app.session.dirty();
    let p = json!({"url": url, "name": name, "attribution": attribution, "maxZoom": max_zoom, "kind": "raster", "replace": true});
    if app.run("map.addTiles", p).is_ok() {
        let _ = app.run("map.basemap", json!({"name": "blank", "keepTiles": true}));
    }
    if !was_dirty {
        app.session.mark_saved();
    }
    app.session.clear_history();
    app.map.invalidate();
}

/// Opens course `to`'s lab with its own project: the open project is kept for its course, and
/// `to`'s comes back as it was left, or starts on Cambodia's view with no layers.
pub fn switch_course(app: &mut RustGisApp, to: usize) {
    let from = app.ui.phone.course;
    if from == to || to >= COURSES.len() {
        return;
    }
    let st = &mut app.ui.phone;
    st.projects.resize_with(COURSES.len(), || None);
    let back = st.projects.get_mut(to).and_then(Option::take);
    let fresh = back.is_none();
    let (project, path) = back.unwrap_or_default();
    let kept = app.session.exchange_project(project, path);
    if let Some(slot) = app.ui.phone.projects.get_mut(from) {
        *slot = Some(kept);
    }
    if fresh {
        let _ = app.run("project.cambodia", json!({"khmer": crate::khdata::khmer(), "layers": false}));
        app.session.mark_saved();
    }
    app.ui.phone.course = to;
    app.ui.phone.props = None;
    app.gp.tool = None;
    app.map.invalidate();
}

/// Whether the map's cross is wanted (RS Lab's training areas go where it is).
pub fn wants_cross(app: &RustGisApp) -> bool {
    match COURSES.get(app.ui.phone.course).map_or("", |c| c.0) {
        "rs" => crate::rslabphone::wants_cross(app),
        "gps" => crate::phonegps::wants_cross(app),
        _ => false,
    }
}

/// The Labs sheet: the course chips, then the course's steps.
pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let labels: Vec<(usize, &str)> = COURSES.iter().enumerate().map(|(i, c)| (i, tl!(c.1))).collect();
    if let Some(i) = chips(ui, &labels, app.ui.phone.course, true) {
        switch_course(app, i);
    }
    ui.separator();
    match COURSES.get(app.ui.phone.course).map_or("carto", |c| c.0) {
        "gps" => crate::phonegps::sheet(app, ui),
        "gis" => crate::phonegis::sheet(app, ui),
        "rs" => crate::rslabphone::sheet(app, ui),
        "gee" => crate::phonegee::sheet(app, ui),
        _ => carto(app, ui),
    }
}

// ------------------------------------------------------------------ shared widgets

/// A wide button a finger can hit; `main` fills it with the accent colour.
pub(crate) fn big(ui: &mut Ui, label: &str, main: bool, enabled: bool) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let text = RichText::new(label).size(16.0).color(if main && enabled { egui::Color32::WHITE } else { t.text });
    let mut b = egui::Button::new(text).min_size(Vec2::new(ui.available_width().min(360.0), TALL));
    if main && enabled {
        b = b.fill(t.accent);
    }
    ui.add_enabled(enabled, b).clicked()
}

pub(crate) fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(14.0).weak());
}

pub(crate) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(16.0).strong());
}

/// Chips in a wrapped row (or one scrolling row when `scroll`), `current` drawn checked; the one
/// tapped.
pub(crate) fn chips<T: PartialEq + Copy>(ui: &mut Ui, items: &[(T, &str)], current: T, scroll: bool) -> Option<T> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut picked = None;
    let mut row = |ui: &mut Ui| {
        for (v, label) in items {
            let on = *v == current;
            let text = RichText::new(numerals(label)).size(15.0).color(if on { t.accent_text } else { t.text });
            let chip = egui::Button::new(text).fill(if on { t.checked } else { t.input }).min_size(Vec2::new(TALL, TALL - 6.0));
            if ui.add(chip).clicked() {
                picked = Some(*v);
            }
        }
    };
    if scroll {
        egui::ScrollArea::horizontal().id_salt(ui.next_auto_id()).show(ui, |ui| ui.horizontal(|ui| row(ui)));
    } else {
        ui.horizontal_wrapped(|ui| row(ui));
    }
    picked
}

/// The steps of a lab as chips in one scrolling row.
pub(crate) fn steps(ui: &mut Ui, names: &[&str], step: &mut usize) {
    let items: Vec<(usize, &str)> = names.iter().enumerate().map(|(i, n)| (i, tl!(n))).collect();
    if let Some(i) = chips(ui, &items, *step, true) {
        *step = i;
    }
}

/// A label with Khmer numerals in Khmer.
pub(crate) fn numerals(label: &str) -> String {
    if !crate::khdata::khmer() {
        return label.to_string();
    }
    label.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect()
}

/// The last lines of a log.
pub(crate) fn log(ui: &mut Ui, log: &[(bool, String)]) {
    let t = crate::theme::Tokens::get(ui.ctx());
    for (ok, line) in log.iter().rev().take(3) {
        ui.label(RichText::new(format!("{} {line}", if *ok { "✓" } else { "✗" })).size(13.0).color(if *ok { t.text_dim } else { t.red }));
    }
}

/// A command run, its error said in `log`; its answer when it ran.
pub(crate) fn run(app: &mut RustGisApp, log: fn(&mut RustGisApp) -> &mut Vec<(bool, String)>, id: &str, p: Value) -> Option<Value> {
    match app.run(id, p) {
        Ok(v) => {
            app.map.invalidate();
            Some(v)
        }
        Err(e) => {
            log(app).push((false, e));
            None
        }
    }
}

/// What kind of layer a pick wants.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Want {
    Any,
    Vector,
}

/// Layer chips: the map's layers of the kind wanted, `current` checked; a layer picked becomes
/// the active one. An empty or vanished `current` takes the first.
pub(crate) fn layer_pick(app: &mut RustGisApp, ui: &mut Ui, current: &mut String, want: Want) {
    let names: Vec<String> = app
        .session
        .map()
        .layers
        .iter()
        .rev()
        .filter(|l| match want {
            Want::Any => true,
            Want::Vector => !l.is_raster() && l.geometry_type() != GeometryType::None,
        })
        .map(|l| l.name.clone())
        .collect();
    if names.is_empty() {
        note(ui, tl!("No layer of this kind on the map yet: add data in 1 Data."));
        current.clear();
        return;
    }
    if !names.contains(current) {
        *current = names[0].clone();
    }
    let items: Vec<(usize, &str)> = names.iter().enumerate().map(|(i, n)| (i, n.as_str())).collect();
    let at = names.iter().position(|n| n == current).unwrap_or(0);
    if let Some(i) = chips(ui, &items, at, true)
        && let Some(n) = names.get(i)
    {
        *current = n.clone();
        let _ = app.run("layer.select", json!({"layer": n}));
    }
}

/// The fields of a layer, numeric ones only when `numeric`.
pub(crate) fn fields(app: &RustGisApp, layer: &str, numeric: bool) -> Vec<String> {
    app.session
        .map()
        .layer_by_name(layer)
        .map(|l| l.dataset.fields.iter().filter(|f| !numeric || f.ty.is_numeric()).map(|f| f.name.clone()).collect())
        .unwrap_or_default()
}

/// Field chips; the field tapped.
pub(crate) fn field_pick(ui: &mut Ui, names: &[String], current: &mut String) -> bool {
    if names.is_empty() {
        note(ui, tl!("This layer has no field of this kind."));
        return false;
    }
    if !names.contains(current) {
        *current = names[0].clone();
    }
    let items: Vec<(usize, &str)> = names.iter().enumerate().map(|(i, n)| (i, n.as_str())).collect();
    let at = names.iter().position(|n| n == current).unwrap_or(0);
    match chips(ui, &items, at, false).and_then(|i| names.get(i)) {
        Some(n) => {
            *current = n.clone();
            true
        }
        None => false,
    }
}

/// The open layout's name.
pub(crate) fn open_layout(app: &RustGisApp) -> Option<String> {
    app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)).map(|l| l.name.clone())
}

/// See the layout / Back to the map, and Save as PDF, picture or SVG.
pub(crate) fn layout_buttons(app: &mut RustGisApp, ui: &mut Ui, save: bool) {
    match open_layout(app) {
        Some(name) => {
            note(ui, &crate::i18n::fmt("The map layout {name} is open.", &[("name", &name)]));
            layout_props(app, ui, !save);
            if save {
                if big(ui, tl!("Save the Layout as PDF"), true, true) {
                    let _ = app.run("ui.exportLayout", json!({"format": "pdf"}));
                }
                if big(ui, tl!("Save the Layout as a Picture"), false, true) {
                    let _ = app.run("ui.exportLayout", json!({"format": "png"}));
                }
            }
            if big(ui, tl!("Back to the Map"), false, true) {
                let _ = app.run("layout.close", Value::Null);
            }
        }
        None => {
            if let Some(last) = app.session.project.layouts.last().map(|l| l.name.clone())
                && big(ui, tl!("See the Map Layout"), false, true)
            {
                let _ = app.run("layout.activate", json!({"name": last}));
            }
        }
    }
}

/// The common saves: the map as a picture, the project.
pub(crate) fn save_common(app: &mut RustGisApp, ui: &mut Ui) {
    if big(ui, tl!("Save the Map as a Picture"), open_layout(app).is_none(), true) {
        let _ = app.run("ui.exportMap", Value::Null);
    }
    if big(ui, tl!("Save the Project"), false, true) {
        let _ = app.run("ui.save", Value::Null);
    }
}

// ------------------------------------------------------------------ Cartography

const CARTO_STEPS: [&str; 7] = ["1 Data", "2 Symbols", "3 Labels", "4 Basemap", "5 Layout", "6 Check", "7 Save"];

fn carto_log(app: &mut RustGisApp) -> &mut Vec<(bool, String)> {
    &mut app.ui.phone.carto.log
}

fn carto(app: &mut RustGisApp, ui: &mut Ui) {
    let mut step = app.ui.phone.carto.step;
    steps(ui, &CARTO_STEPS, &mut step);
    app.ui.phone.carto.step = step;
    egui::ScrollArea::vertical().id_salt("phone_carto").auto_shrink([false, true]).show(ui, |ui| {
        match step {
            0 => data_step(app, ui),
            1 => symbols(app, ui),
            2 => labels(app, ui),
            3 => basemap(app, ui),
            4 => layout(app, ui),
            5 => check(app, ui),
            _ => {
                note(ui, tl!("Saved to the phone's downloads, to share or hand in."));
                layout_buttons(app, ui, true);
                save_common(app, ui);
            }
        }
        ui.add_space(6.0);
        log(ui, &app.ui.phone.carto.log);
    });
}

/// 1 Data, shared with the GIS lab: Cambodia's data by province or district (boundaries and
/// OpenStreetMap themes), as the Cambodia Data pane loads it; the World Atlas sample is there
/// to practise on.
pub(crate) fn data_step(app: &mut RustGisApp, ui: &mut Ui) {
    heading(ui, tl!("World Atlas"));
    note(ui, tl!("Countries, Cities, Rivers and Lakes of the world: the GIS exercises use them."));
    let missing = !world_missing(app).is_empty();
    if big(ui, tl!("Add the World Atlas Layers"), false, missing) {
        add_world(app);
    }
    heading(ui, tl!("Cambodia"));
    note(ui, tl!("A province or district: its boundaries and, from OpenStreetMap, roads, water, schools, health facilities and villages."));
    crate::khdata::pane(app, ui);
    ui.add_space(4.0);
    note(ui, tl!("Your own files (GeoJSON, Shapefile, GeoPackage, CSV, KML): Add Data at the bottom."));
}

/// The World Atlas sample's layers, bottom to top: the name `layer.addSample` takes, and the
/// layer it adds.
const WORLD: [(&str, &str); 4] = [("countries", "Countries"), ("lakes", "Lakes"), ("rivers", "Rivers"), ("cities", "Cities")];

/// The World Atlas layers not on the map.
pub fn world_missing(app: &RustGisApp) -> Vec<&'static str> {
    WORLD.iter().filter(|(_, title)| app.session.map().layer_by_name(title).is_none()).map(|(id, _)| *id).collect()
}

/// Adds the World Atlas layers not on the map yet, and shows the world.
pub fn add_world(app: &mut RustGisApp) {
    for id in world_missing(app) {
        if let Err(e) = app.run("layer.addSample", json!({"name": id})) {
            app.ui.phone.carto.log.push((false, e));
        }
    }
    let _ = app.run("map.zoomToExtent", json!({"extent": [-180.0, -60.0, 180.0, 80.0]}));
    app.map.invalidate();
}

/// Twelve colours a map often wants, as #RRGGBB.
const SWATCHES: [&str; 12] =
    ["#1B9E77", "#66A61E", "#A6D854", "#E6AB02", "#D95F02", "#E7298A", "#7570B3", "#1F78B4", "#A6CEE3", "#B15928", "#999999", "#333333"];

fn swatch_row(ui: &mut Ui, current: Option<&str>) -> Option<&'static str> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for c in SWATCHES {
            let rgb = crate::rsclasses::parse_hex(c).unwrap_or([128, 128, 128]);
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(TALL - 8.0), egui::Sense::click());
            ui.painter().rect_filled(r.shrink(2.0), 6.0, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            if current == Some(c) {
                ui.painter().rect_stroke(r, 6.0, egui::Stroke::new(2.5, ui.visuals().strong_text_color()), egui::StrokeKind::Inside);
            }
            if resp.clicked() {
                picked = Some(c);
            }
        }
    });
    picked
}

const KINDS: [&str; 4] = ["Single Colour", "Categories", "Graduated", "Proportional"];

/// 2 Symbols, shared with the GIS lab's map step.
pub(crate) fn symbols(app: &mut RustGisApp, ui: &mut Ui) {
    heading(ui, tl!("Layer"));
    let mut layer = std::mem::take(&mut app.ui.phone.carto.layer);
    layer_pick(app, ui, &mut layer, Want::Any);
    app.ui.phone.carto.layer = layer.clone();
    if layer.is_empty() {
        return;
    }
    let raster = app.session.map().layer_by_name(&layer).is_some_and(|l| l.is_raster());
    if raster {
        heading(ui, tl!("Colour ramp"));
        if let Some(r) = ramps(ui, &app.ui.phone.carto.ramp) {
            app.ui.phone.carto.ramp = r.clone();
            run(app, carto_log, "layer.ramp", json!({"layer": layer, "ramp": r}));
        }
    } else {
        note(
            ui,
            tl!(
                "Single colour for one kind of thing; categories for kinds (names, types); graduated colours for amounts per area; proportional circles for counts at places."
            ),
        );
        let kinds: Vec<(usize, &str)> = KINDS.iter().enumerate().map(|(i, k)| (i, tl!(k))).collect();
        if let Some(k) = chips(ui, &kinds, app.ui.phone.carto.kind, false) {
            app.ui.phone.carto.kind = k;
        }
        match app.ui.phone.carto.kind {
            0 => {
                heading(ui, tl!("Fill colour"));
                if let Some(c) = swatch_row(ui, None) {
                    run(app, carto_log, "layer.symbology", json!({"layer": layer, "type": "single"}));
                    run(app, carto_log, "layer.color", json!({"layer": layer, "color": c}));
                }
                heading(ui, tl!("Outline"));
                ui.horizontal_wrapped(|ui| {
                    for (w, label) in [(0.0, "None"), (0.4, "Thin"), (1.0, "Medium"), (2.0, "Thick")] {
                        if ui.add(egui::Button::new(tl!(label)).min_size(Vec2::new(TALL * 1.6, TALL - 8.0))).clicked() {
                            let p = json!({"layer": layer, "width": w, "color": "#333333"});
                            run(app, carto_log, "layer.outline", p);
                        }
                    }
                });
            }
            1 => {
                heading(ui, tl!("Field"));
                let names = fields(app, &layer, false);
                let mut f = std::mem::take(&mut app.ui.phone.carto.field);
                let tapped = field_pick(ui, &names, &mut f);
                app.ui.phone.carto.field = f.clone();
                heading(ui, tl!("Colours"));
                let ramp = ramps(ui, &app.ui.phone.carto.ramp);
                if let Some(r) = &ramp {
                    app.ui.phone.carto.ramp = r.clone();
                }
                if (tapped || ramp.is_some() || big(ui, tl!("Apply"), true, !f.is_empty())) && !f.is_empty() {
                    let r = app.ui.phone.carto.ramp.clone();
                    run(app, carto_log, "layer.symbology", json!({"layer": layer, "type": "unique", "field": f, "ramp": r}));
                }
            }
            k => {
                heading(ui, tl!("Number field"));
                let names = fields(app, &layer, true);
                let mut f = std::mem::take(&mut app.ui.phone.carto.field);
                field_pick(ui, &names, &mut f);
                app.ui.phone.carto.field = f.clone();
                if k == 2 {
                    let c = &mut app.ui.phone.carto;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tl!("Classes")).size(15.0));
                        ui.add(egui::Slider::new(&mut c.classes, 3.0..=9.0).integer());
                    });
                    let methods = [
                        ("naturalBreaks", tl!("Natural breaks")),
                        ("quantile", tl!("Quantile")),
                        ("equalInterval", tl!("Equal interval")),
                        ("standardDeviation", tl!("Standard deviation")),
                    ];
                    if let Some(m) = chips(ui, &methods, c.method, false) {
                        c.method = m;
                    }
                    if c.classes > 7.0 {
                        note(ui, tl!("More than 7 classes are hard to tell apart: 4 to 6 read best."));
                    }
                    heading(ui, tl!("Colour ramp"));
                    if let Some(r) = ramps(ui, &app.ui.phone.carto.ramp) {
                        app.ui.phone.carto.ramp = r;
                    }
                }
                if big(ui, tl!("Apply"), true, !f.is_empty()) {
                    let c = &app.ui.phone.carto;
                    let p = if k == 2 {
                        json!({"layer": layer, "type": "graduated", "field": f, "classes": c.classes.round() as u64, "method": c.method, "ramp": c.ramp})
                    } else {
                        json!({"layer": layer, "type": "proportional", "field": f})
                    };
                    run(app, carto_log, "layer.symbology", p);
                }
            }
        }
    }
    heading(ui, tl!("Transparency"));
    let mut tr = app.session.map().layer_by_name(&layer).map_or(0.0, |l| l.transparency * 100.0);
    if ui.add(egui::Slider::new(&mut tr, 0.0..=90.0).suffix(" %").integer()).drag_stopped() {
        run(app, carto_log, "layer.transparency", json!({"layer": layer, "value": tr.round()}));
    }
    ui.add_space(6.0);
    if big(ui, tl!("Auto Style"), false, true) {
        run(app, carto_log, "layer.autoStyle", json!({"layer": layer, "lang": crate::khdata::lang()}));
    }
    note(ui, tl!("Auto Style draws a layer as a topographic map draws it (roads, rivers, schools, boundaries…), from its name."));
}

/// Colour ramps as swatches; the one tapped.
fn ramps(ui: &mut Ui, current: &str) -> Option<String> {
    use rustgis_engine::map::color::Ramp;
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut picked = None;
    let w = ((ui.available_width() - 16.0) / 2.0).clamp(80.0, 170.0);
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
        for (i, r) in Ramp::ALL.iter().enumerate() {
            let resp = crate::panes::ramp_swatch(ui, r, w, r.name() == current, &t);
            if resp.on_hover_text(r.name()).clicked() {
                picked = Some(r.name().to_string());
            }
            if i % 2 == 1 {
                ui.end_row();
            }
        }
    });
    picked
}

fn labels(app: &mut RustGisApp, ui: &mut Ui) {
    heading(ui, tl!("Layer"));
    let mut layer = std::mem::take(&mut app.ui.phone.carto.layer);
    layer_pick(app, ui, &mut layer, Want::Vector);
    app.ui.phone.carto.layer = layer.clone();
    if layer.is_empty() {
        return;
    }
    let (on, field, size) = app
        .session
        .map()
        .layer_by_name(&layer)
        .map(|l| (l.labels.enabled, l.labels.default.field.clone(), l.labels.default.size))
        .unwrap_or((false, String::new(), 9.0));
    let label = if on { tl!("Labels On") } else { tl!("Labels Off") };
    if big(ui, label, on, true) {
        run(app, carto_log, "labels.enable", json!({"layer": layer, "on": !on}));
    }
    heading(ui, tl!("Label with"));
    let names = fields(app, &layer, false);
    let mut f = field.clone();
    if field_pick(ui, &names, &mut f) {
        run(app, carto_log, "labels.field", json!({"layer": layer, "field": f}));
        if !on {
            run(app, carto_log, "labels.enable", json!({"layer": layer, "on": true}));
        }
    }
    heading(ui, tl!("Size"));
    let mut s = size;
    if ui.add(egui::Slider::new(&mut s, 6.0..=24.0).suffix(" pt")).drag_stopped() {
        run(app, carto_log, "labels.style", json!({"layer": layer, "size": s}));
    }
    heading(ui, tl!("Colour"));
    ui.horizontal_wrapped(|ui| {
        for (label, color, halo) in
            [("Dark, white halo", "#222222", "#FFFFFF"), ("White, dark halo", "#FFFFFF", "#222222"), ("Blue (water)", "#1F5FA8", "#FFFFFF")]
        {
            if ui.add(egui::Button::new(tl!(label)).min_size(Vec2::new(TALL * 2.5, TALL - 8.0))).clicked() {
                let p = json!({"layer": layer, "color": color, "halo": true, "haloColor": halo, "haloWidth": 1.2});
                run(app, carto_log, "labels.style", p);
            }
        }
    });
    note(ui, tl!("Labels: dark text with a light halo reads on any background. Water names in blue italic, places upright."));
}

fn basemap(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        tl!(
            "The basemap sits under your layers: pale ones (light grey, shaded relief) let your symbols stand out; imagery suits land cover."
        ),
    );
    note(
        ui,
        tl!(
            "On a phone, the tile basemaps (Esri, OpenStreetMap) move fastest; the KHGIS map styles are drawn on the phone itself and are slower."
        ),
    );
    if big(ui, tl!("Fast Basemap: Esri Shaded Relief"), false, true) {
        let (name, url, attribution, max_zoom) = rustgis_engine::sample::WEB_BASEMAPS[0];
        let p = json!({"url": url, "name": name, "attribution": attribution, "maxZoom": max_zoom, "kind": "raster", "replace": true});
        if run(app, carto_log, "map.addTiles", p).is_some() {
            let _ = app.run("map.basemap", json!({"name": "blank", "keepTiles": true}));
        }
    }
    let current = app.session.map().tiles.iter().find(|t| !t.overlay).map(|t| t.name.clone()).unwrap_or_default();
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(10.0, 9.0);
        crate::panes::basemap_menu(app, ui, &current);
    });
    ui.add_space(6.0);
    if big(ui, tl!("Grid of Latitude and Longitude"), false, true) {
        run(app, carto_log, "map.graticule", json!({}));
    }
}

const STYLES: [&str; 7] = ["classic", "banner", "panel", "editorial", "modular", "poster", "edge"];
const PAGES: [(&str, &str); 4] = [("a4", "A4"), ("a3", "A3"), ("a2", "A2"), ("letter", "Letter")];

fn layout(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("A finished map sheet of the map as it shows now. Hide the layers it shouldn't have first (Layers on the map)."));
    let c = &mut app.ui.phone.carto;
    heading(ui, tl!("Paper"));
    if let Some(p) = chips(ui, &PAGES, c.page, false) {
        c.page = p;
    }
    let orients = [("", tl!("Auto")), ("portrait", tl!("Portrait")), ("landscape", tl!("Landscape"))];
    if let Some(o) = chips(ui, &orients, c.orient, false) {
        c.orient = o;
    }
    heading(ui, tl!("Style"));
    let styles: Vec<(&str, &str)> = STYLES.iter().map(|s| (*s, crate::ribbon::publication_style(s).map_or(*s, |(name, _)| name))).collect();
    if let Some(s) = chips(ui, &styles, c.style, false) {
        c.style = s;
    }
    if let Some((_, what)) = crate::ribbon::publication_style(c.style) {
        note(ui, what);
    }
    heading(ui, tl!("Locator map"));
    let locators = [("globe", tl!("Globe")), ("inset", tl!("Region")), ("none", tl!("None"))];
    if let Some(l) = chips(ui, &locators, c.locator, false) {
        c.locator = l;
    }
    heading(ui, tl!("Texts"));
    let w = ui.available_width().min(360.0);
    for (label, text, hint) in [
        (tl!("Title"), &mut c.title, tl!("What, where, when: Population of Asia, 2024")),
        (tl!("Subtitle"), &mut c.subtitle, ""),
        (tl!("Sources"), &mut c.sources, tl!("Natural Earth; OpenStreetMap")),
        (tl!("Made by"), &mut c.author, tl!("Your name, group and class")),
    ] {
        ui.label(RichText::new(label).size(15.0));
        ui.add(egui::TextEdit::singleline(text).desired_width(w).hint_text(hint));
    }
    if big(ui, tl!("Make the Map Layout"), true, true) {
        make_layout(app);
    }
    layout_buttons(app, ui, false);
}

/// The Cartography lab's layout, as chosen in 5 Layout.
pub fn make_layout(app: &mut RustGisApp) {
    let c = &app.ui.phone.carto;
    let profile = if c.orient.is_empty() { c.page.to_string() } else { format!("{}-{}", c.page, c.orient) };
    let mut p = json!({"profile": profile, "style": c.style, "locator": c.locator});
    let title = c.title.trim();
    p["title"] = json!(if title.is_empty() { "{map}" } else { title });
    if !c.subtitle.trim().is_empty() {
        p["subtitle"] = json!(c.subtitle.trim());
    }
    if !c.sources.trim().is_empty() {
        p["sources"] = json!(c.sources.trim());
    }
    let author = c.author.trim();
    p["author"] = json!(if author.is_empty() {
        "Geoinformatics and Research Lab, RUPP".to_string()
    } else {
        format!("{author} · Geoinformatics and Research Lab, RUPP")
    });
    match app.run("layout.publication", p) {
        Ok(r) => {
            let said: Vec<String> = r["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect();
            let log = &mut app.ui.phone.carto.log;
            log.push((true, tl!("Map layout made: it shows in place of the map.").to_string()));
            log.extend(said.into_iter().map(|w| (false, w)));
        }
        Err(e) => app.ui.phone.carto.log.push((false, e)),
    }
}

/// One line of the cartographic check: done, what, a tip when not.
pub fn checks(app: &RustGisApp) -> Vec<(bool, &'static str, &'static str)> {
    use rustgis_engine::map::layout::ElementKind;
    let c = &app.ui.phone.carto;
    let layout = app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)).or(app.session.project.layouts.last());
    let has = |f: &dyn Fn(&ElementKind) -> bool| layout.is_some_and(|l| l.elements.iter().any(|e| e.visible && f(&e.kind)));
    let visible: Vec<&rustgis_engine::map::Layer> = app.session.map().layers.iter().filter(|l| l.visible).collect();
    let named =
        visible.iter().all(|l| !l.name.contains('✂') && !l.name.to_lowercase().starts_with("layer") && !l.name.contains(".geojson"));
    let labelled = visible.iter().any(|l| l.labels.enabled);
    let title = !c.title.trim().is_empty();
    vec![
        (layout.is_some(), tl!("A map layout"), tl!("Make one in 5 Layout.")),
        (title, tl!("A title: what, where and when"), tl!("Type one in 5 Layout, then make the layout again.")),
        (has(&|k| matches!(k, ElementKind::Legend { .. })), tl!("A legend"), tl!("Publication layouts add one: make the layout again.")),
        (
            has(&|k| matches!(k, ElementKind::ScaleBar { .. })),
            tl!("A scale bar"),
            tl!("Publication layouts add one: make the layout again."),
        ),
        (
            has(&|k| matches!(k, ElementKind::NorthArrow { .. } | ElementKind::MapFrame { grid: Some(_), .. })),
            tl!("A north arrow, or a grid of latitude and longitude"),
            tl!("Publication layouts add a north arrow for a small area and a grid for a large one: make the layout again."),
        ),
        (!c.sources.trim().is_empty(), tl!("The data's sources"), tl!("Type them in 5 Layout (who made the data, and when).")),
        (!c.author.trim().is_empty(), tl!("Who made the map"), tl!("Type your name in 5 Layout.")),
        (
            (1..=7).contains(&visible.len()),
            tl!("Few layers: 1 to 7 shown"),
            tl!("Hide the layers the map doesn't need (Layers on the map)."),
        ),
        (named, tl!("Layers named for readers"), tl!("Rename layers whose names are file names: their names show in the legend.")),
        (labelled, tl!("Labels on the main features"), tl!("Turn labels on in 3 Labels.")),
        (c.classes <= 7.0, tl!("At most 7 classes"), tl!("Fewer classes in 2 Symbols: 4 to 6 read best.")),
    ]
}

fn check(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    note(ui, tl!("A map is finished when a reader understands it without you. Check yours:"));
    let list = checks(app);
    let done = list.iter().filter(|c| c.0).count();
    heading(ui, &crate::i18n::fmt("{done} of {n} done", &[("done", &done.to_string()), ("n", &list.len().to_string())]));
    for (ok, what, tip) in list {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(if ok { "✓" } else { "○" }).size(17.0).color(if ok { t.green } else { t.amber }));
            ui.label(RichText::new(what).size(15.0));
        });
        if !ok {
            ui.label(RichText::new(tip).size(13.0).weak());
        }
    }
    ui.add_space(6.0);
    note(
        ui,
        tl!(
            "Also look: does the eye go to the main subject first? Are colours easy to tell apart, and dark for more? Is there white space around the parts?"
        ),
    );
}

// ------------------------------------------------------------------ layout properties

/// The open layout's properties, for a phone: its texts (title, subtitle, sources, credits…), the
/// map frame's scale and grid, which parts show (legend, north arrow, scale bar, locator), and
/// which layers the legend lists. Each change is a `layout.update` (or `layout.frameZoom`), so Undo
/// takes it back.
pub(crate) fn layout_props(app: &mut RustGisApp, ui: &mut Ui, open: bool) {
    use rustgis_engine::map::layout::ElementKind;
    let Some(layout) = app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)).cloned() else { return };
    egui::CollapsingHeader::new(RichText::new(tl!("Layout Properties")).size(16.0).strong())
        .id_salt("phone_layout_props")
        .default_open(open)
        .show(ui, |ui| {
            // The texts, top to bottom, as they read on the page.
            let mut texts: Vec<(u32, String, f64, f64)> = layout
                .elements
                .iter()
                .filter_map(|e| match &e.kind {
                    ElementKind::Text { text, size, .. } if !text.trim().is_empty() => Some((e.id, text.clone(), e.y, *size)),
                    _ => None,
                })
                .collect();
            texts.sort_by(|a, b| a.2.total_cmp(&b.2));
            let key = format!("{}:{}", layout.name, texts.iter().map(|t| t.0.to_string()).collect::<Vec<_>>().join(","));
            let fresh = app.ui.phone.props.as_ref().is_none_or(|p| p.0 != key);
            if fresh {
                app.ui.phone.props = Some((key, texts.iter().map(|t| (t.0, t.1.clone())).collect(), String::new()));
            }
            heading(ui, tl!("Texts"));
            let w = ui.available_width().min(360.0);
            let mut apply: Vec<(u32, Value)> = Vec::new();
            if let Some((_, edits, _)) = app.ui.phone.props.as_mut() {
                for (id, text) in edits.iter_mut() {
                    let Some((_, old, _, size)) = texts.iter().find(|t| t.0 == *id) else { continue };
                    let name = layout.elements.iter().find(|e| e.id == *id).map_or(String::new(), |e| e.name.clone());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tl_raw!(name.as_str())).size(13.0).weak());
                        if ui.small_button("A−").clicked() {
                            apply.push((*id, json!({"size": (size - 1.0).max(4.0)})));
                        }
                        if ui.small_button("A+").clicked() {
                            apply.push((*id, json!({"size": size + 1.0})));
                        }
                    });
                    let r = ui.add(egui::TextEdit::multiline(text).desired_rows(1).desired_width(w));
                    if r.lost_focus() && text != old {
                        apply.push((*id, json!({"text": text.clone()})));
                    }
                }
            }
            // The map frame: its scale, zoom and grid.
            let frame = layout.elements.iter().find_map(|e| match &e.kind {
                ElementKind::MapFrame { scale, grid, .. } => Some((e.id, *scale, grid.is_some())),
                _ => None,
            });
            if let Some((id, scale, grid)) = frame {
                heading(ui, tl!("Map frame"));
                let scratch = app.ui.phone.props.as_mut().map(|p| &mut p.2);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("1 : {}", crate::phonegee::figure(scale.round()))).size(15.0).strong());
                    if let Some(s) = scratch {
                        let r = ui.add(egui::TextEdit::singleline(s).desired_width(110.0).hint_text(tl!("new scale, e.g. 50000")));
                        let typed: Option<f64> =
                            s.replace([',', ' '], "").trim_start_matches("1:").trim().parse().ok().filter(|v: &f64| *v >= 1.0);
                        if (r.lost_focus() || ui.button(tl!("Set")).clicked()) && typed.is_some() {
                            apply.push((id, json!({"scale": typed})));
                            s.clear();
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let b = Vec2::new(TALL * 2.2, TALL - 10.0);
                    if ui.add(egui::Button::new(tl!("Zoom In")).min_size(b)).clicked() {
                        apply.push((id, json!({"scale": (scale / 2.0).max(1.0)})));
                    }
                    if ui.add(egui::Button::new(tl!("Zoom Out")).min_size(b)).clicked() {
                        apply.push((id, json!({"scale": scale * 2.0})));
                    }
                    if ui.add(egui::Button::new(tl!("Fit All Layers")).min_size(b)).clicked() {
                        let _ = app.run("layout.frameZoom", json!({"element": id, "to": "full"}));
                    }
                    if ui.add(egui::Button::new(tl!("As the Map Shows")).min_size(b)).clicked() {
                        let _ = app.run("layout.frameZoom", json!({"element": id, "to": "view"}));
                    }
                });
                let mut g = grid;
                if ui.checkbox(&mut g, RichText::new(tl!("Grid of latitude and longitude")).size(14.0)).changed() {
                    apply.push((id, if g { json!({"grid": {}}) } else { json!({"grid": false}) }));
                }
            }
            // Which parts show.
            heading(ui, tl!("Show"));
            let main_frame = frame.map(|f| f.0);
            for e in &layout.elements {
                let label = match &e.kind {
                    ElementKind::Legend { .. } => tl!("Legend"),
                    ElementKind::NorthArrow { .. } => tl!("North arrow"),
                    ElementKind::ScaleBar { .. } => tl!("Scale bar"),
                    ElementKind::MapFrame { .. } if Some(e.id) != main_frame => tl!("Locator map"),
                    _ => continue,
                };
                let mut on = e.visible;
                if ui.checkbox(&mut on, RichText::new(label).size(14.0)).changed() {
                    apply.push((e.id, json!({"visible": on})));
                }
            }
            // The legend's layers.
            if let Some((id, excluded)) = layout.elements.iter().find_map(|e| match &e.kind {
                ElementKind::Legend { exclude, .. } => Some((e.id, exclude.clone())),
                _ => None,
            }) {
                heading(ui, tl!("Layers in the legend"));
                let names: Vec<String> = app.session.map().layers.iter().rev().filter(|l| l.visible).map(|l| l.name.clone()).collect();
                for n in names {
                    let mut on = !excluded.contains(&n);
                    if ui.checkbox(&mut on, RichText::new(n.as_str()).size(14.0)).changed() {
                        let mut ex: Vec<String> = excluded.iter().filter(|x| **x != n).cloned().collect();
                        if !on {
                            ex.push(n.clone());
                        }
                        apply.push((id, json!({"exclude": ex})));
                    }
                }
            }
            note(ui, tl!("Drag an element on the page to move it; Undo takes a change back."));
            for (id, mut p) in apply {
                p["element"] = json!(id);
                if let Err(e) = app.run("layout.update", p) {
                    app.ui.phone.carto.log.push((false, e));
                }
            }
        });
}
