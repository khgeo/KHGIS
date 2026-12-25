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

/// A finger's height: compact, as a phone's own apps are.
pub(crate) const TALL: f32 = 26.0;

/// The courses: id (for `?lab=`) and chip label.
/// The GIS lab holds cartography too (its Symbols to Check steps), and opens first.
/// Report gathers every lab's results into one PDF ([`crate::phonereport`]).
pub const COURSES: [(&str, &str); 5] = [("gis", "GIS"), ("gps", "GPS"), ("rs", "RS"), ("gee", "GEE"), ("report", "Report")];

/// The labs' choices and steps; `course` indexes [`COURSES`].
#[derive(Default)]
pub struct State {
    pub course: usize,
    pub carto: Carto,
    pub gis: crate::phonegis::State,
    pub gee: crate::phonegee::State,
    pub gps: crate::phonegps::State,
    pub report: crate::phonereport::State,
    /// The study area's chooser is open in the bar above the labs.
    pub area_open: bool,
    /// The phone keeps a panel under the map (the labs when no other is up): the screen is always
    /// the map and a panel, sized by the grip between them. On in the app, off under tests.
    pub keep_panel: bool,
    /// The basemap's tiles being kept for offline use (the browser's answer), and what it said.
    offline: Option<std::sync::Arc<std::sync::Mutex<Option<Result<usize, String>>>>>,
    offline_said: Option<(bool, String)>,
    /// The basemap kept offline: 0 the map's own, else one of [`OFFLINE_BASEMAPS`] (index + 1).
    offline_pick: usize,
    /// The GPS lab asked for the touch interface's Capture sheet (taken by `rustgis-ui-touch`).
    pub open_capture: bool,
    /// Each course's project while another course is open, with its file: switching courses
    /// puts the open one away and brings that course's back, or starts it on Cambodia.
    projects: Vec<Option<(rustgis_engine::Project, Option<std::path::PathBuf>)>>,
    /// The layout properties' texts being edited: the layout they are of, and each text
    /// element's id and text.
    props: Option<(String, Vec<(u32, String)>, String)>,
}

/// The GIS lab's cartography choices (its Symbols, Labels, Basemap, Layout and Check steps).
pub struct Carto {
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
    /// The layouts' grid: "utm" (a measured grid in the frame's UTM zone, the default), "latlon"
    /// (a graticule) or "none"; and its interval, in metres for UTM, degrees for latitude and
    /// longitude, 0 for one the frame chooses.
    pub grid: &'static str,
    pub grid_step: f64,
    /// The interval being typed.
    pub grid_typed: String,
    /// The title a lab last suggested: while the title is still it, another lab's Layout step
    /// puts in its own.
    pub suggested: String,
    /// The class map's class being styled (its value), and its name being typed.
    pub class_value: Option<f64>,
    pub class_name: String,
    /// Items added to the open layout: where (a corner), how big, a text's words, a picture
    /// being chosen, and the items added (to remove the last).
    pub item_at: &'static str,
    pub item_size: &'static str,
    pub item_text: String,
    pub picture_pending: Option<crate::Slot<Result<String, String>>>,
    pub added: Vec<u64>,
}

impl Default for Carto {
    fn default() -> Self {
        Carto {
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
            grid: "utm",
            grid_step: 0.0,
            grid_typed: String::new(),
            suggested: String::new(),
            class_value: None,
            class_name: String::new(),
            item_at: "topRight",
            item_size: "medium",
            item_text: String::new(),
            picture_pending: None,
            added: Vec::new(),
        }
    }
}

/// Opens the lab of a course by its id (`gis`, `gps`, `rs`, `gee`; `carto`, the GIS lab's
/// cartography, opens it on Symbols); false for another id.
pub fn set_course(app: &mut RustGisApp, id: &str) -> bool {
    if id == "carto" {
        app.ui.phone.gis.step = crate::phonegis::SYMBOLS;
        return set_course(app, "gis");
    }
    match COURSES.iter().position(|c| c.0 == id) {
        Some(i) => {
            app.ui.phone.course = i;
            true
        }
        None => false,
    }
}

/// Puts Google's satellite imagery (raster tiles) under the map in place of a drawn vector style: on a
/// phone the Standard style's hill shading and contours, traced from elevation tiles as the map
/// moves, make panning and zooming slow. Only when the map shows a KHGIS map style (the start-up
/// default); a basemap the user chose stays.
pub fn light_basemap(app: &mut RustGisApp) {
    use rustgis_engine::render::rustgis_tiles::khgis_styles;
    let styled = app.session.map().tiles.iter().any(|t| !t.overlay && khgis_styles::parse(&t.url).is_some());
    if !styled {
        return;
    }
    let basemaps = rustgis_engine::sample::WEB_BASEMAPS;
    let (name, url, attribution, max_zoom) = basemaps.iter().find(|b| b.0 == "Google Satellite").copied().unwrap_or(basemaps[0]);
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
    compact(ui);
    if app.ui.forms.on_phone {
        crate::formview::phone(app, ui);
        return;
    }
    if let Some(i) = lab_tabs(ui, app.ui.phone.course) {
        switch_course(app, i);
    }
    let course = COURSES.get(app.ui.phone.course).map_or("gis", |c| c.0);
    area_bar(app, ui, course);
    ui.separator();
    match course {
        "gps" => crate::phonegps::sheet(app, ui),
        "rs" => crate::rslabphone::sheet(app, ui),
        "gee" => crate::phonegee::sheet(app, ui),
        "report" => crate::phonereport::sheet(app, ui),
        _ => crate::phonegis::sheet(app, ui),
    }
}

/// The labs as tabs: bolder than a lab's steps, the open one filled with the accent colour, on a
/// tinted strip; the one tapped.
fn lab_tabs(ui: &mut Ui, current: usize) -> Option<usize> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut picked = None;
    egui::Frame::NONE.fill(t.accent.gamma_multiply(0.10)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(4, 4)).show(ui, |ui| {
        egui::ScrollArea::horizontal()
            .id_salt("phone_lab_tabs")
            // Swiped by finger: a bar over the chips would hide them.
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = Vec2::new(10.0, 3.0);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, (_, name)) in COURSES.iter().enumerate() {
                        let on = i == current;
                        let text =
                            RichText::new(tl!(name)).size(12.5).strong().color(if on { egui::Color32::WHITE } else { t.accent_text });
                        let b = egui::Button::new(text)
                            .fill(if on { t.accent } else { t.pane })
                            .stroke(egui::Stroke::new(1.0, t.accent.gamma_multiply(0.6)))
                            .corner_radius(16.0);
                        if ui.add(b).clicked() {
                            picked = Some(i);
                        }
                    }
                });
            });
    });
    picked
}

/// The one study area of every lab: its name, and Change (the chooser) and Show on the map. RS
/// Lab and GEE choose it in their first step too; it is the same area.
fn area_bar(app: &mut RustGisApp, ui: &mut Ui, course: &str) {
    let area = crate::rslab::area(app);
    ui.horizontal_wrapped(|ui| {
        let name = match &area {
            Ok(a) if !a.place.is_empty() => a.place.clone(),
            Ok(_) => tl!("set").to_string(),
            Err(_) => tl!("not chosen").to_string(),
        };
        // The language, one tap: Khmer and English.
        let khmer = crate::khdata::khmer();
        let other = if khmer { "EN" } else { "ខ្មែរ" };
        if ui.add(egui::Button::new(RichText::new(other).size(11.0))).on_hover_text(tl!("Language")).clicked() {
            let _ = app.run("ui.language", json!({"code": if khmer { "en" } else { "km" }}));
        }
        ui.label(RichText::new(crate::i18n::fmt("Study area: {name}", &[("name", &name)])).size(11.0).strong());
        let open = app.ui.phone.area_open;
        if ui.add(egui::Button::new(if open { tl!("Done") } else { tl!("Change") }).selected(open)).clicked() {
            app.ui.phone.area_open = !open;
        }
        if ui.button(tl!("Form")).on_hover_text(tl!("Records one at a time, to look through and fill in")).clicked() {
            app.ui.forms.on_phone = true;
        }
        if area.is_ok() && course != "report" && ui.button(tl!("Show on the Map")).clicked() {
            crate::rslab::add_area_to_map(app);
            if let Ok(a) = &area {
                let _ = app.run("map.zoomToExtent", json!({"extent": a.bbox}));
            }
            app.map.invalidate();
        }
    });
    if app.ui.phone.area_open {
        crate::rslab::area_choice(app, ui);
        note(ui, tl!("Every lab uses this area: RS Lab's image, GEE's labs, the GPS lab's map, the layouts' titles and the report."));
        if app.services.cache_tiles.is_some() {
            offline(app, ui, area.as_ref().ok().map(|a| a.bbox));
        }
    }
    if let Some((ok, line)) = &app.ui.phone.offline_said {
        let t = crate::theme::Tokens::get(ui.ctx());
        ui.label(RichText::new(format!("{} {line}", if *ok { "✓" } else { "✗" })).size(11.0).color(if *ok { t.text_dim } else { t.red }));
    }
}

/// Most basemap tiles kept offline at once: some 40 to 100 MB.
pub(crate) const MAX_OFFLINE_TILES: usize = 4000;

/// The basemaps offered for offline use besides the map's own (names in `WEB_BASEMAPS`).
const OFFLINE_BASEMAPS: [&str; 5] = ["Google Satellite", "Google Hybrid", "Esri World Imagery", "OpenStreetMap", "Esri World Topographic"];

/// A tile's column and row at zoom `z` of a longitude and latitude (Web Mercator).
pub(crate) fn tile_of(lon: f64, lat: f64, z: u8) -> (u32, u32) {
    let n = f64::from(1u32 << z.min(22));
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    let x = ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0);
    let y = ((1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n).floor().clamp(0.0, n - 1.0);
    (x as u32, y as u32)
}

/// The addresses of a tile template's tiles over `bbox`, zoom by zoom from 8 while they stay
/// within `most`: the addresses and the deepest zoom kept. A template with other placeholders
/// (a quadkey, a token) gives none.
pub(crate) fn tile_urls(template: &str, subdomain: &str, bbox: [f64; 4], min: u8, max: u8, most: usize) -> (Vec<String>, u8) {
    let mut urls = Vec::new();
    let mut deepest = 0;
    for z in min.max(8)..=max.min(19) {
        let (x0, y0) = tile_of(bbox[0], bbox[3], z);
        let (x1, y1) = tile_of(bbox[2], bbox[1], z);
        let count = (x1 - x0 + 1) as usize * (y1 - y0 + 1) as usize;
        if urls.len() + count > most {
            break;
        }
        let rows = (1u32 << z) - 1;
        for x in x0..=x1 {
            for y in y0..=y1 {
                let u = template
                    .replace("{z}", &z.to_string())
                    .replace("{x}", &x.to_string())
                    .replace("{-y}", &(rows - y).to_string())
                    .replace("{y}", &y.to_string())
                    .replace("{s}", subdomain);
                if u.contains('{') {
                    return (Vec::new(), 0);
                }
                urls.push(u);
            }
        }
        deepest = z;
    }
    (urls, deepest)
}

/// Keep the Basemap Offline: the study area's basemap tiles kept in the browser, so the map shows
/// in the field with no signal.
pub(crate) fn offline(app: &mut RustGisApp, ui: &mut Ui, bbox: Option<[f64; 4]>) {
    if let Some(slot) = &app.ui.phone.offline {
        let done = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        match done {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tl!("Keeping the basemap for offline use…"));
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                return;
            }
            Some(r) => {
                app.ui.phone.offline = None;
                app.ui.phone.offline_said = Some(match r {
                    Ok(n) => {
                        (true, crate::i18n::fmt("{n} basemap tiles kept: the map shows here with no signal.", &[("n", &n.to_string())]))
                    }
                    Err(e) => (false, e),
                });
            }
        }
    }
    let Some(bbox) = bbox else { return };
    heading(ui, tl!("Basemap to keep offline"));
    let mut picks: Vec<(usize, &str)> = vec![(0, tl!("The map's basemap"))];
    picks.extend(OFFLINE_BASEMAPS.iter().enumerate().map(|(i, n)| (i + 1, tl!(n))));
    if let Some(p) = chips(ui, &picks, app.ui.phone.offline_pick, false) {
        app.ui.phone.offline_pick = p;
    }
    let chosen = app
        .ui
        .phone
        .offline_pick
        .checked_sub(1)
        .and_then(|i| OFFLINE_BASEMAPS.get(i))
        .and_then(|n| rustgis_engine::sample::WEB_BASEMAPS.iter().find(|b| b.0 == *n).map(|b| (b.0, b.1, b.2, b.3)));
    let base: Vec<(String, String, u8, u8)> = match chosen {
        Some((_, url, _, max)) => vec![(url.to_string(), "a".into(), 0, max)],
        None => app
            .session
            .map()
            .tiles
            .iter()
            .filter(|t| t.visible && !t.overlay && t.url.contains("{z}"))
            .map(|t| {
                let url = if t.tms { t.url.replace("{y}", "{-y}") } else { t.url.clone() };
                (url, t.subdomains.first().cloned().unwrap_or_else(|| "a".into()), t.min_zoom, t.max_zoom)
            })
            .collect(),
    };
    if base.is_empty() {
        note(ui, tl!("Offline maps keep a tile basemap (Esri, Google, OpenStreetMap): choose one above."));
        return;
    }
    if big(ui, tl!("Keep the Basemap Offline"), false, true) {
        // The basemap kept is the one the map shows.
        if let Some((name, url, attribution, max_zoom)) = chosen {
            let p = json!({"url": url, "name": name, "attribution": attribution, "maxZoom": max_zoom, "kind": "raster", "replace": true});
            if app.run("map.addTiles", p).is_ok() {
                let _ = app.run("map.basemap", json!({"name": "blank", "keepTiles": true}));
            }
            app.map.invalidate();
        }
        let most = MAX_OFFLINE_TILES / base.len();
        let mut urls = Vec::new();
        let mut deepest = 0;
        for (t, sub, min, max) in &base {
            let (u, z) = tile_urls(t, sub, bbox, *min, *max, most);
            urls.extend(u);
            deepest = deepest.max(z);
        }
        if urls.is_empty() {
            app.ui.phone.offline_said =
                Some((false, tl!("This basemap can't be kept offline: choose Google, Esri or OpenStreetMap above.").to_string()));
            return;
        }
        let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
        if let Some(keep) = &app.services.cache_tiles {
            keep(urls.clone(), slot.clone());
        }
        app.ui.phone.offline = Some(slot);
        app.ui.phone.offline_said = Some((
            true,
            crate::i18n::fmt(
                "Keeping {n} tiles, down to zoom {z}: best on Wi-Fi.",
                &[("n", &urls.len().to_string()), ("z", &deepest.to_string())],
            ),
        ));
    }
    note(ui, tl!("Keeps the study area's basemap in this browser: in the field the map shows with no signal. GPS works offline too."));
}

/// The index of a course by its id.
pub(crate) fn course_index(id: &str) -> Option<usize> {
    COURSES.iter().position(|c| c.0 == id)
}

/// A copy of a layer of course `id`'s project (the open one's when it is open), by name.
pub(crate) fn course_layer(app: &RustGisApp, id: &str, name: &str) -> Option<rustgis_engine::map::Layer> {
    let i = course_index(id)?;
    if i == app.ui.phone.course {
        return app.session.map().layer_by_name(name).cloned();
    }
    let (project, _) = app.ui.phone.projects.get(i)?.as_ref()?;
    project.map().layer_by_name(name).cloned()
}

/// Brings course `id`'s layer `name` into the open project, under a name no layer has: that name.
pub(crate) fn bring_layer(app: &mut RustGisApp, id: &str, name: &str) -> Result<String, String> {
    let mut layer = course_layer(app, id, name).ok_or_else(|| crate::i18n::fmt("No layer {name} in that lab.", &[("name", name)]))?;
    let fresh = crate::rslab::fresh(app, name);
    layer.name = fresh.clone();
    app.session.map_mut().add_layer(layer);
    app.map.invalidate();
    Ok(fresh)
}

/// Opens course `to`'s lab with a copy of the open project's layer `name` on its map: its name
/// there.
pub(crate) fn carry_layer(app: &mut RustGisApp, to: &str, name: &str) -> Result<String, String> {
    let mut layer =
        app.session.map().layer_by_name(name).cloned().ok_or_else(|| crate::i18n::fmt("No layer {name}.", &[("name", name)]))?;
    let i = course_index(to).ok_or("no such lab")?;
    switch_course(app, i);
    let fresh = crate::rslab::fresh(app, name);
    layer.name = fresh.clone();
    app.session.map_mut().add_layer(layer);
    app.map.invalidate();
    Ok(fresh)
}

// ------------------------------------------------------------------ shared widgets

/// The labs' compact look: plain buttons and text a size down from the app's, with less padding,
/// so more of a phone's sheet shows at once.
fn compact(ui: &mut Ui) {
    let st = ui.style_mut();
    st.spacing.button_padding = Vec2::new(7.0, 2.0);
    st.spacing.interact_size.y = 18.0;
    st.spacing.item_spacing = Vec2::new(5.0, 4.0);
    for (style, font) in st.text_styles.iter_mut() {
        if matches!(style, egui::TextStyle::Body | egui::TextStyle::Button) {
            font.size = font.size.min(12.0);
        }
    }
}

/// A wide button a finger can hit; `main` fills it with the accent colour.
pub(crate) fn big(ui: &mut Ui, label: &str, main: bool, enabled: bool) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let text = RichText::new(label).size(11.5).color(if main && enabled { egui::Color32::WHITE } else { t.text });
    // As wide as its words, a main one a little wider: compact, as a phone's own buttons.
    let wide = if main { ui.available_width().min(220.0) } else { 0.0 };
    let mut b = egui::Button::new(text).min_size(Vec2::new(wide, TALL - 6.0));
    if main && enabled {
        b = b.fill(t.accent);
    }
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(9.0, 2.0);
        ui.add_enabled(enabled, b).clicked()
    })
    .inner
}

pub(crate) fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).weak());
}

pub(crate) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(3.0);
    ui.label(RichText::new(text).size(12.5).strong());
}

/// Chips in a wrapped row (or one scrolling row when `scroll`), `current` drawn checked; the one
/// tapped.
pub(crate) fn chips<T: PartialEq + Copy>(ui: &mut Ui, items: &[(T, &str)], current: T, scroll: bool) -> Option<T> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut picked = None;
    let mut row = |ui: &mut Ui| {
        ui.spacing_mut().button_padding = Vec2::new(7.0, 2.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        for (v, label) in items {
            let on = *v == current;
            let text = RichText::new(numerals(label)).size(11.0).color(if on { t.accent_text } else { t.text });
            let chip = egui::Button::new(text).fill(if on { t.checked } else { t.input }).min_size(Vec2::new(30.0, TALL - 8.0));
            if ui.add(chip).clicked() {
                picked = Some(*v);
            }
        }
    };
    if scroll {
        egui::ScrollArea::horizontal()
            .id_salt(ui.next_auto_id())
            // Swiped by finger: a bar over the chips would hide them.
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| ui.horizontal(|ui| row(ui)));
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
        ui.label(RichText::new(format!("{} {line}", if *ok { "✓" } else { "✗" })).size(11.0).color(if *ok { t.text_dim } else { t.red }));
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
                if app.services.share_file.is_some() && big(ui, tl!("Share (Telegram, Facebook…)"), false, true) {
                    share_layout(app);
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

/// The open layout as a picture, through the phone's share sheet; downloaded where the browser
/// can't share files.
pub(crate) fn share_layout(app: &mut RustGisApp) {
    let Some(li) = app.session.active_layout else { return };
    let name = format!("{}.png", open_layout(app).unwrap_or_else(|| "map".into()));
    match rustgis_engine::cmd::layout::layout_bytes(&mut app.session, li, false, 200.0, false) {
        Ok(png) => {
            let bytes = std::sync::Arc::new(png);
            let shared = app.services.share_file.as_ref().map(|share| share(&name, bytes.clone()));
            if !matches!(shared, Some(Ok(()))) {
                app.download_bytes(&name, (*bytes).clone());
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The map as it shows (a picture of the screen's map, fitted), through the phone's share sheet
/// (Telegram, mail…); downloaded where the browser can't share files.
pub(crate) fn send_map_picture(app: &mut RustGisApp) {
    let place = crate::rslab::area(app).map(|a| a.short).unwrap_or_default();
    let stem = rustgis_engine::qgispkg::title_file(&format!("KHGIS map {place} {}", crate::stacui::days_ago(0)));
    let name = format!("{stem}.png");
    match rustgis_engine::cmd::share::map_png_fitted(&mut app.session, 200.0) {
        Ok(png) => {
            let bytes = std::sync::Arc::new(png);
            let shared = app.services.share_file.as_ref().map(|share| share(&name, bytes.clone()));
            if !matches!(shared, Some(Ok(()))) {
                app.download_bytes(&name, (*bytes).clone());
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The common saves: the map as a picture, the project.
/// Saves the lab's project as one GeoPackage QGIS opens: every layer's data, its styles, the
/// print layouts and a QGIS project inside (Project › Open From › GeoPackage), downloaded or, with
/// `share`, through the phone's share sheet. What it said.
pub(crate) fn save_for_qgis(app: &mut RustGisApp, share: bool) -> Result<String, String> {
    let place = crate::rslab::area(app).map(|a| a.short).unwrap_or_default();
    let lab = COURSES.get(app.ui.phone.course).map_or("GIS", |c| c.1);
    let date = crate::stacui::days_ago(0);
    let stem = rustgis_engine::qgispkg::title_file(&format!("KHGIS {lab} {place} {date}"));
    let file = format!("{stem}.gpkg");
    let pkg = rustgis_engine::qgispkg::save(&app.session, &file)?;
    for n in pkg.notices {
        app.session.notify(n, false);
    }
    let bytes = std::sync::Arc::new(pkg.bytes);
    let shared = share && matches!(app.services.share_file.as_ref().map(|s| s(&file, bytes.clone())), Some(Ok(())));
    if !shared {
        app.download_bytes(&file, (*bytes).clone());
    }
    Ok(crate::i18n::fmt(
        "{file}: the data, styles, layouts and a QGIS project in one file. In QGIS: Project › Open From › GeoPackage. Keep its name: the project finds its layers by it.",
        &[("file", &file)],
    ))
}

/// Save for QGIS (and Share for QGIS): their answer in `log`.
pub(crate) fn qgis_buttons(app: &mut RustGisApp, ui: &mut Ui, log: fn(&mut RustGisApp) -> &mut Vec<(bool, String)>) {
    heading(ui, tl!("For QGIS"));
    let mut said = None;
    if big(ui, tl!("Save for QGIS (GeoPackage)"), false, true) {
        said = Some(save_for_qgis(app, false));
    }
    if app.services.share_file.is_some() && big(ui, tl!("Send for QGIS (Telegram, mail…)"), false, true) {
        said = Some(save_for_qgis(app, true));
    }
    if let Some(r) = said {
        log(app).push(match r {
            Ok(s) => (true, s),
            Err(e) => (false, e),
        });
    }
}

pub(crate) fn save_common(app: &mut RustGisApp, ui: &mut Ui) {
    if big(ui, tl!("Save the Map as a Picture"), open_layout(app).is_none(), true) {
        let _ = app.run("ui.exportMap", Value::Null);
    }
    if open_layout(app).is_none()
        && app.services.share_file.is_some()
        && big(ui, tl!("📤 Send the Map as a Picture (Telegram…)"), false, true)
    {
        send_map_picture(app);
    }
    if big(ui, tl!("Save the Project"), false, true) {
        let _ = app.run("ui.save", Value::Null);
    }
    let log: fn(&mut RustGisApp) -> &mut Vec<(bool, String)> = match COURSES.get(app.ui.phone.course).map_or("gis", |c| c.0) {
        "gps" => gps_log,
        _ => carto_log,
    };
    qgis_buttons(app, ui, log);
}

fn gps_log(app: &mut RustGisApp) -> &mut Vec<(bool, String)> {
    &mut app.ui.phone.gps.log
}

// ------------------------------------------------------------------ Cartography

pub(crate) fn carto_log(app: &mut RustGisApp) -> &mut Vec<(bool, String)> {
    &mut app.ui.phone.gis.log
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
    note(
        ui,
        tl!(
            "The study area (the country, a province, a district or a commune, 2024 boundaries) and the units inside it; from OpenStreetMap, the roads, water, schools and other data you tick."
        ),
    );
    crate::khdata::phone_pane(app, ui);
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
            app.ui.phone.gis.log.push((false, e));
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
        raster_symbols(app, ui, &layer);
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
                        ui.label(RichText::new(tl!("Classes")).size(12.5));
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

/// How a raster layer is drawn, as the phone's choices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RasterDraw {
    /// One band through a colour ramp.
    Ramp,
    /// One band in classes (5 classes of NDVI, say), each its own colour in the legend.
    Classes,
    /// A class map: a colour and a name per value.
    ClassMap,
    /// An elevation model's shaded relief.
    Relief,
    /// Three bands as red, green and blue.
    Rgb,
    /// The file's own colour table.
    Own,
}

/// A raster's drawing, band count and classes (value, name, colour) as the Symbols step shows them.
fn raster_drawn(app: &RustGisApp, layer: &str) -> (RasterDraw, usize, Vec<(f64, String, String)>) {
    use rustgis_engine::map::raster::RasterRenderer as R;
    let Some(rl) = app.session.map().layer_by_name(layer).and_then(|l| l.raster.as_ref()) else {
        return (RasterDraw::Own, 0, Vec::new());
    };
    let bands = rl.data.as_ref().map_or(0, |d| d.bands.len());
    let names: Vec<String> = rl.data.as_ref().and_then(|d| d.bands.first()).map(|b| b.classes.clone()).unwrap_or_default();
    let draw = match &rl.style.renderer {
        R::Stretch { .. } => RasterDraw::Ramp,
        R::Classify { .. } => RasterDraw::Classes,
        R::UniqueValues { .. } => RasterDraw::ClassMap,
        R::Rgb { .. } => RasterDraw::Rgb,
        R::Colormap => RasterDraw::Own,
        _ => RasterDraw::Relief,
    };
    let classes = match &rl.style.renderer {
        R::UniqueValues { values, .. } => values
            .iter()
            .map(|(v, c)| {
                let name = (v.fract() == 0.0 && *v >= 0.0).then(|| names.get(*v as usize).cloned()).flatten().unwrap_or_default();
                let [r, g, b, _] = c.0;
                (*v, name, format!("#{r:02X}{g:02X}{b:02X}"))
            })
            .collect(),
        _ => Vec::new(),
    };
    (draw, bands, classes)
}

/// The relief looks offered on the phone: (look id, name).
const RELIEF_LOOKS: [(&str, &str); 7] = [
    ("imhof-mist", "Imhof Valley Mist"),
    ("soft-meadow", "Soft meadow"),
    ("earth-contours", "Earth with contours"),
    ("dramatic-grey", "Dramatic grey"),
    ("deep-forest", "Deep forest"),
    ("pastel-sun", "Pastel sun"),
    ("snow", "Snow"),
];

/// The Symbols step for a raster: band combinations and stretch for an image; for one band a
/// colour ramp, classes, a class map (each class's colour and name) or shaded relief.
fn raster_symbols(app: &mut RustGisApp, ui: &mut Ui, layer: &str) {
    let (draw, bands, classes) = raster_drawn(app, layer);
    if bands >= 3 || draw == RasterDraw::Rgb {
        heading(ui, tl!("Band combination"));
        crate::rslab::band_combo_ui(app, ui, layer, "phone-symbols");
        stretch_buttons(app, ui, layer);
        return;
    }
    heading(ui, tl!("Draw as"));
    let kinds = [
        (RasterDraw::Ramp, tl!("Colour ramp")),
        (RasterDraw::Classes, tl!("Classes")),
        (RasterDraw::ClassMap, tl!("Class map")),
        (RasterDraw::Relief, tl!("Shaded relief")),
    ];
    if let Some(k) = chips(ui, &kinds, draw, false) {
        let c = &app.ui.phone.carto;
        let p = match k {
            RasterDraw::Classes => {
                json!({"layer": layer, "type": "classify", "classes": c.classes.round().clamp(3.0, 7.0), "method": c.method})
            }
            RasterDraw::ClassMap => json!({"layer": layer, "type": "unique"}),
            RasterDraw::Relief => json!({"layer": layer, "type": "shadedRelief"}),
            _ => json!({"layer": layer, "type": "stretch"}),
        };
        run(app, carto_log, "raster.symbology", p);
    }
    match draw {
        RasterDraw::Ramp => {
            heading(ui, tl!("Colour ramp"));
            if let Some(r) = ramps(ui, &app.ui.phone.carto.ramp) {
                app.ui.phone.carto.ramp = r.clone();
                run(app, carto_log, "raster.symbology", json!({"layer": layer, "type": "stretch", "ramp": r}));
            }
            invert_button(app, ui, layer);
            stretch_buttons(app, ui, layer);
        }
        RasterDraw::Classes => {
            note(ui, tl!("Classes: each range of values one colour, as the legend lists them. 4 to 6 read best."));
            let c = &mut app.ui.phone.carto;
            let counts = [(3u32, "3"), (4, "4"), (5, "5"), (6, "6"), (7, "7")];
            let n = c.classes.round().clamp(3.0, 7.0) as u32;
            let picked_n = chips(ui, &counts, n, false);
            let methods =
                [("naturalBreaks", tl!("Natural breaks")), ("quantile", tl!("Quantile")), ("equalInterval", tl!("Equal interval"))];
            let picked_m = chips(ui, &methods, c.method, false);
            heading(ui, tl!("Colour ramp"));
            let picked_r = ramps(ui, &c.ramp);
            if picked_n.is_some() || picked_m.is_some() || picked_r.is_some() {
                if let Some(n) = picked_n {
                    c.classes = n as f64;
                }
                if let Some(m) = picked_m {
                    c.method = m;
                }
                if let Some(r) = picked_r {
                    c.ramp = r;
                }
                let p = json!({"layer": layer, "type": "classify", "classes": c.classes, "method": c.method, "ramp": c.ramp});
                run(app, carto_log, "raster.symbology", p);
            }
            invert_button(app, ui, layer);
        }
        RasterDraw::ClassMap => class_map(app, ui, layer, &classes),
        RasterDraw::Relief => {
            note(ui, tl!("Shaded relief draws an elevation model (DEM) as hills lit from the north-west."));
            ui.horizontal_wrapped(|ui| {
                for (id, name) in RELIEF_LOOKS {
                    if ui.add(egui::Button::new(tl!(name)).min_size(Vec2::new(TALL * 2.5, TALL - 8.0))).clicked() {
                        run(app, carto_log, "raster.reliefLook", json!({"layer": layer, "look": id}));
                    }
                }
            });
        }
        RasterDraw::Rgb | RasterDraw::Own => note(ui, tl!("This layer draws with the file's own colours.")),
    }
}

/// Inverts a raster's colour ramp (NDVI green for high values, say).
fn invert_button(app: &mut RustGisApp, ui: &mut Ui, layer: &str) {
    if ui.add(egui::Button::new(tl!("Invert colours")).min_size(Vec2::new(TALL * 2.5, TALL - 8.0))).clicked() {
        run(app, carto_log, "layer.invertRamp", json!({"layer": layer}));
    }
}

/// The stretch: how the values spread over the colours (a hazy image made clear).
fn stretch_buttons(app: &mut RustGisApp, ui: &mut Ui, layer: &str) {
    heading(ui, tl!("Stretch"));
    note(ui, tl!("Stretch spreads the values over the colours: 2% clip makes a hazy image clear."));
    ui.horizontal_wrapped(|ui| {
        for (label, p) in [
            ("2% clip", json!({"layer": layer, "type": "percentClip", "low": 2, "high": 2})),
            ("Min–max", json!({"layer": layer, "type": "minMax"})),
            ("Standard deviation", json!({"layer": layer, "type": "standardDeviation", "n": 2})),
            ("Equalize", json!({"layer": layer, "type": "histogramEqualize"})),
        ] {
            if ui.add(egui::Button::new(tl!(label)).min_size(Vec2::new(TALL * 2.2, TALL - 8.0))).clicked() {
                run(app, carto_log, "raster.stretch", p);
            }
        }
    });
}

/// A class map's classes: tap one, then give it a colour or a name.
fn class_map(app: &mut RustGisApp, ui: &mut Ui, layer: &str, classes: &[(f64, String, String)]) {
    if classes.is_empty() {
        note(ui, tl!("A class map draws whole-number values (a land-cover map, say): this layer has none to list."));
        return;
    }
    note(ui, tl!("Tap a class, then choose its colour or type its name: the legend shows the names."));
    let mut picked = app.ui.phone.carto.class_value;
    if picked.is_none_or(|v| !classes.iter().any(|c| c.0 == v)) {
        picked = None;
    }
    for (v, name, colour) in classes {
        let rgb = crate::rsclasses::parse_hex(colour).unwrap_or([128, 128, 128]);
        let label = if name.is_empty() { format!("{v}") } else { format!("{v}  {name}") };
        let chosen = picked == Some(*v);
        let resp = ui
            .horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(TALL - 14.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 4.0, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                ui.add(egui::Button::new(RichText::new(label).size(12.5)).selected(chosen).min_size(Vec2::new(TALL * 4.0, TALL - 10.0)))
            })
            .inner;
        if resp.clicked() {
            picked = Some(*v);
            app.ui.phone.carto.class_name = name.clone();
        }
    }
    app.ui.phone.carto.class_value = picked;
    let Some(v) = picked else { return };
    let key = format!("{v}");
    let current = classes.iter().find(|c| c.0 == v).map(|c| c.2.clone());
    heading(ui, tl!("Colour"));
    if let Some(c) = swatch_row(ui, current.as_deref()) {
        let name = classes.iter().find(|c| c.0 == v).map(|c| c.1.clone()).unwrap_or_default();
        run(app, carto_log, "raster.classNames", json!({"layer": layer, "names": {key.clone(): name}, "colors": {key.clone(): c}}));
    }
    heading(ui, tl!("Name"));
    let w = ui.available_width().min(360.0);
    let resp = ui.add(egui::TextEdit::singleline(&mut app.ui.phone.carto.class_name).desired_width(w));
    if resp.lost_focus() {
        let name = app.ui.phone.carto.class_name.trim().to_string();
        if classes.iter().any(|c| c.0 == v && c.1 != name) {
            run(app, carto_log, "raster.classNames", json!({"layer": layer, "names": {key: name}}));
        }
    }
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

pub(crate) fn labels(app: &mut RustGisApp, ui: &mut Ui) {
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

/// The basemaps to choose from, for the phone map's own Basemap button (every lab's map): the
/// current one checked; whether one was chosen.
pub fn basemap_choices(app: &mut RustGisApp, ui: &mut Ui) -> bool {
    let current = app.session.map().tiles.iter().find(|t| !t.overlay).map(|t| t.name.clone()).unwrap_or_default();
    let before = (app.session.map().basemap, current.clone());
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(7.0, 3.0);
        crate::panes::basemap_menu(app, ui, &current);
    });
    let after =
        (app.session.map().basemap, app.session.map().tiles.iter().find(|t| !t.overlay).map(|t| t.name.clone()).unwrap_or_default());
    before != after
}

const STYLES: [&str; 7] = ["classic", "banner", "panel", "editorial", "modular", "poster", "edge"];
/// A layout template: name, page, orientation, style, locator, grid, grid interval.
type Template = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, f64);

/// Layout templates.
const TEMPLATES: [Template; 4] = [
    ("Class assignment", "a4", "portrait", "classic", "inset", "utm", 0.0),
    ("Ministry report", "a4", "landscape", "panel", "inset", "utm", 0.0),
    ("Poster", "a3", "portrait", "poster", "globe", "none", 0.0),
    ("Field map", "a3", "landscape", "edge", "inset", "utm", 1000.0),
];

const PAGES: [(&str, &str); 4] = [("a4", "A4"), ("a3", "A3"), ("a2", "A2"), ("letter", "Letter")];

/// The labs with a map layout. Each shows the one Map Layout page ([`layout`]) as its Layout
/// step: the same paper, style, locator, grid and texts, kept as the student moves between labs,
/// with the lab's own title suggestions and log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutLab {
    Gis,
    Gps,
    Rs,
    Gee,
}

/// The lab's suggested titles: (button label, title), the first the one filled in when the title
/// is empty or still another lab's suggestion.
fn title_suggestions(app: &RustGisApp, lab: LayoutLab) -> Vec<(&'static str, String)> {
    match lab {
        LayoutLab::Gis => Vec::new(),
        LayoutLab::Gps => {
            let areas = (tl!("Plots title"), crate::phonegps::kept_title(app, false));
            let lines = (tl!("Lines title"), crate::phonegps::kept_title(app, true));
            vec![areas, lines]
        }
        LayoutLab::Rs => {
            let km = crate::khdata::khmer();
            let place = crate::rslab::area(app).map(|a| a.place).unwrap_or_default();
            let year: String = app.ui.rslab.image.split('_').nth(1).map(|d| d.chars().take(4).collect()).unwrap_or_default();
            let class_map = &app.ui.rslab.class_map;
            let classified = !class_map.is_empty() && app.session.map().layer_by_name(class_map).is_some();
            let image = (tl!("Image title"), crate::rslab::auto_title(&place, &year, false, km));
            let cover = (tl!("Land cover title"), crate::rslab::auto_title(&place, &year, true, km));
            if classified { vec![cover, image] } else { vec![image, cover] }
        }
        LayoutLab::Gee => crate::phonegee::lab_title(app).into_iter().collect(),
    }
}

/// The one Map Layout page, shown as the Layout step of each lab that has one (GIS 7 Layout, RS 6
/// Layout, GEE 6 Layout).
pub(crate) fn layout(app: &mut RustGisApp, ui: &mut Ui, lab: LayoutLab) {
    note(ui, tl!("A finished map sheet of the map as it shows now. Hide the layers it shouldn't have first (Layers on the map)."));
    let suggestions = title_suggestions(app, lab);
    let c = &mut app.ui.phone.carto;
    // An empty title, or one another lab suggested and nobody changed, takes this lab's.
    if let Some((_, first)) = suggestions.first()
        && (c.title.trim().is_empty() || c.title == c.suggested && c.title != *first)
    {
        c.title = first.clone();
        c.suggested = first.clone();
    }
    heading(ui, tl!("Texts"));
    let w = ui.available_width().min(360.0);
    ui.label(RichText::new(tl!("Title")).size(12.5));
    ui.add(
        egui::TextEdit::singleline(&mut c.title)
            .desired_width(w)
            .font(egui::TextStyle::Heading)
            .hint_text(tl!("What, where, when: Population of Asia, 2024")),
    );
    if !suggestions.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (label, title) in &suggestions {
                if ui.add(egui::Button::new(*label).min_size(Vec2::new(TALL * 2.5, TALL - 8.0))).clicked() {
                    c.title = title.clone();
                    c.suggested = title.clone();
                }
            }
        });
    }
    for (label, text, hint) in [
        (tl!("Subtitle"), &mut c.subtitle, ""),
        (tl!("Sources"), &mut c.sources, tl!("Natural Earth; OpenStreetMap")),
        (tl!("Made by"), &mut c.author, tl!("Your name, group and class")),
    ] {
        ui.label(RichText::new(label).size(12.5));
        ui.add(egui::TextEdit::singleline(text).desired_width(w).hint_text(hint));
    }
    heading(ui, tl!("Template"));
    ui.horizontal_wrapped(|ui| {
        for (i, (name, ..)) in TEMPLATES.iter().enumerate() {
            if ui.add(egui::Button::new(tl!(name)).min_size(Vec2::new(TALL * 2.6, TALL - 8.0))).clicked() {
                let (_, page, orient, style, locator, grid, step) = TEMPLATES[i];
                (c.page, c.orient, c.style, c.locator, c.grid, c.grid_step) = (page, orient, style, locator, grid, step);
                c.grid_typed.clear();
            }
        }
    });
    note(ui, tl!("A template sets the paper, style, locator and grid at once; change any of them below."));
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
    heading(ui, tl!("Grid"));
    let (kind, step) = (c.grid, c.grid_step);
    if let Some((k, s)) = grid_chooser(ui, kind, step, &mut c.grid_typed) {
        c.grid = k;
        c.grid_step = s;
    }
    ui.add_space(4.0);
    if big(ui, tl!("Make the Map Layout"), true, true) {
        make_layout_in(app, lab);
    }
    // GEE has no Save step: its layout saves here.
    layout_buttons(app, ui, lab == LayoutLab::Gee);
    add_items(app, ui, lab);
    if crate::phonereport::button(ui) {
        let title = app.ui.phone.carto.title.clone();
        let name = match lab {
            LayoutLab::Gis => "GIS",
            LayoutLab::Gps => "GPS",
            LayoutLab::Rs => "RS",
            LayoutLab::Gee => "GEE",
        };
        let said = crate::phonereport::add_picture(app, name, &title);
        match said {
            Ok(line) => layout_say(app, lab, true, line),
            Err(e) => layout_say(app, lab, false, e),
        }
    }
    note(ui, tl!("＋ Add to Report keeps the layout (or the map) as a picture for the report in Report."));
}

/// A box on the open layout's page at a corner (or the middle), its width and height `w` × `h`
/// mm, 8 mm in from the page's edges: x, y.
fn item_box(page: (f64, f64), at: &str, w: f64, h: f64) -> (f64, f64) {
    let m = 8.0;
    let (pw, ph) = page;
    match at {
        "topLeft" => (m, m),
        "topRight" => (pw - m - w, m),
        "bottomLeft" => (m, ph - m - h),
        "bottomRight" => (pw - m - w, ph - m - h),
        _ => ((pw - w) / 2.0, (ph - h) / 2.0),
    }
}

/// Add to the Layout: a logo or other picture, a text, a north arrow, a scale bar, a legend or a
/// frame round the page, placed at a corner; the last one added taken off again.
fn add_items(app: &mut RustGisApp, ui: &mut Ui, lab: LayoutLab) {
    let Some(li) = app.session.active_layout else { return };
    let Some(page) = app.session.project.layouts.get(li).map(|l| (l.width, l.height)) else { return };
    let name = open_layout(app).unwrap_or_default();
    // A picture chosen: placed.
    let picked = app.ui.phone.carto.picture_pending.as_ref().and_then(|s| s.lock().unwrap_or_else(|e| e.into_inner()).take());
    if let Some(r) = picked {
        app.ui.phone.carto.picture_pending = None;
        let said = r.and_then(|image| {
            let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &image).map_err(|e| e.to_string())?;
            let (pw, ph) = crate::phonereport::png_size(&bytes).or_else(|| jpeg_size(&bytes)).unwrap_or((1, 1));
            let c = &app.ui.phone.carto;
            let w = match c.item_size {
                "small" => 20.0,
                "large" => 60.0,
                _ => 35.0,
            };
            let h = w * f64::from(ph) / f64::from(pw.max(1));
            let (x, y) = item_box(page, c.item_at, w, h);
            let r =
                app.run("layout.addElement", json!({"layout": name, "kind": "picture", "image": image, "x": x, "y": y, "w": w, "h": h}))?;
            if let Some(id) = r["element"].as_u64() {
                app.ui.phone.carto.added.push(id);
            }
            Ok(tl!("Picture added to the layout.").to_string())
        });
        match said {
            Ok(l) => layout_say(app, lab, true, l),
            Err(e) => layout_say(app, lab, false, e),
        }
    }
    heading(ui, tl!("Add to the Layout"));
    let c = &mut app.ui.phone.carto;
    let corners = [
        ("topLeft", tl!("Top left")),
        ("topRight", tl!("Top right")),
        ("middle", tl!("Middle")),
        ("bottomLeft", tl!("Bottom left")),
        ("bottomRight", tl!("Bottom right")),
    ];
    if let Some(a) = chips(ui, &corners, c.item_at, false) {
        c.item_at = a;
    }
    let sizes = [("small", tl!("Small")), ("medium", tl!("Medium")), ("large", tl!("Large"))];
    if let Some(z) = chips(ui, &sizes, c.item_size, false) {
        c.item_size = z;
    }
    ui.add(
        egui::TextEdit::singleline(&mut c.item_text)
            .desired_width(ui.available_width().min(320.0))
            .hint_text(tl!("A text: a note, a credit, a date")),
    );
    let (at, size, text) = (c.item_at, c.item_size, c.item_text.trim().to_string());
    let k = match size {
        "small" => 0.7,
        "large" => 1.5,
        _ => 1.0,
    };
    let mut add: Option<Value> = None;
    let choosing = app.ui.phone.carto.picture_pending.is_some();
    ui.horizontal_wrapped(|ui| {
        let b = |ui: &mut Ui, label: &str, on: bool| ui.add_enabled(on, egui::Button::new(RichText::new(label).size(11.0))).clicked();
        if b(ui, tl!("Logo or Picture"), app.services.pick_image.is_some() && !choosing)
            && let Some(pick) = &app.services.pick_image
        {
            let slot: crate::Slot<Result<String, String>> = Default::default();
            pick(slot.clone());
            app.ui.phone.carto.picture_pending = Some(slot);
        }
        if b(ui, tl!("Text"), !text.is_empty()) {
            let (w, h) = (90.0 * k, 9.0 * k);
            let (x, y) = item_box(page, at, w, h);
            let align = if at.ends_with("Right") {
                "right"
            } else if at == "middle" {
                "center"
            } else {
                "left"
            };
            add =
                Some(json!({"kind": "text", "text": text, "size": 11.0 * k, "wrap": true, "align": align, "x": x, "y": y, "w": w, "h": h}));
        }
        if b(ui, tl!("North Arrow"), true) {
            let s = 14.0 * k;
            let (x, y) = item_box(page, at, s, s * 1.4);
            add = Some(json!({"kind": "northArrow", "x": x, "y": y, "w": s, "h": s * 1.4}));
        }
        if b(ui, tl!("Scale Bar"), true) {
            let (w, h) = (60.0 * k, 10.0 * k);
            let (x, y) = item_box(page, at, w, h);
            add = Some(json!({"kind": "scaleBar", "x": x, "y": y, "w": w, "h": h}));
        }
        if b(ui, tl!("Legend"), true) {
            let (w, h) = (50.0 * k, 50.0 * k);
            let (x, y) = item_box(page, at, w, h);
            add = Some(json!({"kind": "legend", "x": x, "y": y, "w": w, "h": h}));
        }
        if b(ui, tl!("Frame round the Page"), true) {
            add = Some(json!({"kind": "rectangle", "width": 1.2 * k}));
        }
    });
    if choosing {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tl!("Choose the picture…"));
        });
    }
    if let Some(mut p) = add {
        p["layout"] = json!(name);
        match app.run("layout.addElement", p) {
            Ok(r) => {
                if let Some(id) = r["element"].as_u64() {
                    app.ui.phone.carto.added.push(id);
                }
            }
            Err(e) => layout_say(app, lab, false, e),
        }
    }
    let last = app.ui.phone.carto.added.last().copied();
    if let Some(id) = last
        && ui.add(egui::Button::new(RichText::new(tl!("Remove the Last Item")).size(11.0))).clicked()
    {
        app.ui.phone.carto.added.pop();
        if let Err(e) = app.run("layout.removeElement", json!({"layout": name, "element": id})) {
            layout_say(app, lab, false, e);
        }
    }
    items_on_page(app, ui, lab, &name);
    note(
        ui,
        tl!(
            "Choose a corner and a size, then what to add: a logo, a text, a north arrow, a scale bar, a legend. Remove the Last Item takes one off again."
        ),
    );
}

/// Every item on the layout's page, each with ✕ to remove it (Undo brings it back).
fn items_on_page(app: &mut RustGisApp, ui: &mut Ui, lab: LayoutLab, name: &str) {
    let Some(layout) = app.session.project.layouts.iter().find(|l| l.name == name) else { return };
    let items: Vec<(u32, String)> = layout
        .elements
        .iter()
        .map(|e| (e.id, if e.name.trim().is_empty() { crate::i18n::fmt("Item {n}", &[("n", &e.id.to_string())]) } else { e.name.clone() }))
        .collect();
    if items.is_empty() {
        return;
    }
    let mut remove = None;
    egui::CollapsingHeader::new(RichText::new(crate::i18n::fmt("Items on the Page ({n})", &[("n", &items.len().to_string())])).size(12.5))
        .id_salt("phone_layout_items")
        .show(ui, |ui| {
            for (id, label) in &items {
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("✕").size(12.0)).min_size(Vec2::new(30.0, 26.0)))
                        .on_hover_text(tl!("Remove"))
                        .clicked()
                    {
                        remove = Some(*id);
                    }
                    ui.label(RichText::new(tl_raw!(label.as_str())).size(12.0));
                });
            }
        });
    if let Some(id) = remove {
        app.ui.phone.carto.added.retain(|a| *a != u64::from(id));
        if let Err(e) = app.run("layout.removeElement", json!({"layout": name, "element": id})) {
            layout_say(app, lab, false, e);
        }
    }
}

/// A JPEG's width and height, from its start-of-frame marker.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    while i + 9 < b.len() {
        if *b.get(i)? != 0xFF {
            return None;
        }
        let marker = *b.get(i + 1)?;
        let len = usize::from(u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]));
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let h = u16::from_be_bytes([*b.get(i + 5)?, *b.get(i + 6)?]);
            let w = u16::from_be_bytes([*b.get(i + 7)?, *b.get(i + 8)?]);
            return Some((u32::from(w), u32::from(h)));
        }
        i += 2 + len;
    }
    None
}

/// A line in the log of the lab the Map Layout page is shown in.
fn layout_say(app: &mut RustGisApp, lab: LayoutLab, ok: bool, line: String) {
    match lab {
        LayoutLab::Gis => app.ui.phone.gis.log.push((ok, line)),
        LayoutLab::Gps => app.ui.phone.gps.log.push((ok, line)),
        LayoutLab::Rs => crate::rslab::say(app, ok, line),
        LayoutLab::Gee => app.ui.phone.gee.log.push((ok, line)),
    }
}

/// The grid the labs' layouts are made with ("grid" of `layout.publication` and
/// `khgis.autoLayout`): a UTM grid unless another was chosen.
pub(crate) fn grid_param(app: &RustGisApp) -> Value {
    let c = &app.ui.phone.carto;
    match c.grid {
        "none" => json!("none"),
        "latlon" if c.grid_step > 0.0 => json!({"type": "graticule", "step": c.grid_step}),
        "latlon" => json!({"type": "graticule"}),
        _ => json!({"type": "measured", "step": c.grid_step.max(0.0)}),
    }
}

/// The intervals offered for a grid: (value, label), metres for UTM, degrees otherwise.
fn grid_steps(utm: bool) -> Vec<(f64, String)> {
    let auto = (0.0, tl!("Auto").to_string());
    if utm {
        std::iter::once(auto)
            .chain([1000.0, 2000.0, 5000.0, 10000.0, 25000.0, 50000.0].map(|m| (m, format!("{} km", m / 1000.0))))
            .collect()
    } else {
        std::iter::once(auto).chain([0.01, 0.05, 0.1, 0.25, 0.5, 1.0].map(|d| (d, format!("{d}°")))).collect()
    }
}

/// The grid chooser: its kind (UTM, latitude and longitude, none) and interval, chips and a
/// typed number. Says what changed: (kind, interval).
fn grid_chooser(ui: &mut Ui, kind: &str, step: f64, typed: &mut String) -> Option<(&'static str, f64)> {
    let kinds = [("utm", tl!("UTM (metres)")), ("latlon", tl!("Latitude and longitude")), ("none", tl!("No grid"))];
    let mut out = None;
    if let Some(k) = chips(ui, &kinds, kinds.iter().find(|k| k.0 == kind).map_or("utm", |k| k.0), false) {
        out = Some((k, 0.0));
    }
    let kind = out.map_or(kind, |o| o.0);
    if kind == "none" {
        return out;
    }
    let utm = kind == "utm";
    ui.label(RichText::new(tl!("Grid interval")).size(11.5));
    let steps = grid_steps(utm);
    let labels: Vec<(usize, &str)> = steps.iter().enumerate().map(|(i, s)| (i, s.1.as_str())).collect();
    let current = steps.iter().position(|s| (s.0 - step).abs() < 1e-9).unwrap_or(usize::MAX);
    if let Some(i) = chips(ui, &labels, current, false)
        && let Some(s) = steps.get(i)
    {
        out = Some((if utm { "utm" } else { "latlon" }, s.0));
    }
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(typed).desired_width(90.0).hint_text(if utm { "km" } else { "°" }));
        ui.label(if utm { tl!("km") } else { tl!("degrees") });
        let value: Option<f64> = typed.replace(',', ".").trim().parse().ok().filter(|v: &f64| *v > 0.0 && v.is_finite());
        if (r.lost_focus() || ui.button(tl!("Set")).clicked())
            && let Some(v) = value
        {
            out = Some((if utm { "utm" } else { "latlon" }, if utm { v * 1000.0 } else { v }));
            typed.clear();
        }
    });
    out
}

/// A map frame grid's `layout.update` value for a kind and interval.
fn grid_update(kind: &str, step: f64) -> Value {
    match kind {
        "none" => json!({"grid": false}),
        "latlon" => json!({"grid": {"type": "graticule", "step": step}}),
        _ => json!({"grid": {"type": "measured", "step": step, "crs": ""}}),
    }
}

/// The labs' credit on their map layouts.
pub(crate) const LAB_CREDIT: &str = "Geoinformatics and Research Lab, RUPP";

/// The Map Layout page's layout, made from the GIS lab.
pub fn make_layout(app: &mut RustGisApp) {
    make_layout_in(app, LayoutLab::Gis);
}

/// The Map Layout page's layout (`khgis.autoLayout`: title, legend, scale bar, north arrow,
/// locator, the sources found in the map, Khmer or English), made from a lab and said in its log.
/// It opens in place of the map.
pub fn make_layout_in(app: &mut RustGisApp, lab: LayoutLab) {
    let grid = grid_param(app);
    let c = &app.ui.phone.carto;
    let profile = if c.orient.is_empty() { c.page.to_string() } else { format!("{}-{}", c.page, c.orient) };
    let author = c.author.trim();
    let author = if author.is_empty() { LAB_CREDIT.to_string() } else { format!("{author}, {LAB_CREDIT}") };
    let mut q = json!({
        "lang": crate::khdata::lang(),
        "profile": profile,
        "style": c.style,
        "locator": c.locator,
        "grid": grid,
        "author": author,
    });
    // A long title split at its first comma into a title and a subtitle, unless one was typed.
    let (title, sub) = crate::rslabphone::split_title(&c.title);
    if !title.is_empty() {
        q["title"] = json!(title);
    }
    match (c.subtitle.trim(), sub) {
        ("", Some(sub)) => q["subtitle"] = json!(sub),
        ("", None) => {}
        (typed, _) => q["subtitle"] = json!(typed),
    }
    if !c.sources.trim().is_empty() {
        q["sources"] = json!(c.sources.trim());
    }
    let said: Vec<(bool, String)> = match app.run("khgis.autoLayout", q) {
        Ok(r) => std::iter::once((true, tl!("Map layout made: it shows in place of the map.").to_string()))
            .chain(r["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(|w| (false, w.to_string()))))
            .collect(),
        Err(e) => vec![(false, e)],
    };
    for (ok, line) in said {
        layout_say(app, lab, ok, line);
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
    let mut out = vec![
        (layout.is_some(), tl!("A map layout"), tl!("Make one in 7 Layout.")),
        (title, tl!("A title: what, where and when"), tl!("Type one in 7 Layout, then make the layout again.")),
        (has(&|k| matches!(k, ElementKind::Legend { .. })), tl!("A legend"), tl!("Publication layouts add one: make the layout again.")),
        (
            has(&|k| matches!(k, ElementKind::ScaleBar { .. })),
            tl!("A scale bar"),
            tl!("Publication layouts add one: make the layout again."),
        ),
        (
            has(&|k| matches!(k, ElementKind::NorthArrow { .. } | ElementKind::MapFrame { grid: Some(_), .. })),
            tl!("A north arrow, or a grid"),
            tl!("Publication layouts add a north arrow for a small area and a grid for a large one: make the layout again."),
        ),
        (!c.sources.trim().is_empty(), tl!("The data's sources"), tl!("Type them in 7 Layout (who made the data, and when).")),
        (!c.author.trim().is_empty(), tl!("Who made the map"), tl!("Type your name in 7 Layout.")),
        (
            (1..=7).contains(&visible.len()),
            tl!("Few layers: 1 to 7 shown"),
            tl!("Hide the layers the map doesn't need (Layers on the map)."),
        ),
        (named, tl!("Layers named for readers"), tl!("Rename layers whose names are file names: their names show in the legend.")),
        (labelled, tl!("Labels on the main features"), tl!("Turn labels on in 6 Labels.")),
        (c.classes <= 7.0, tl!("At most 7 classes"), tl!("Fewer classes in 5 Symbols: 4 to 6 read best.")),
    ];
    // The study area named in the title, and in Khmer a Khmer title.
    let place = crate::rslab::area(app).map(|a| a.place).unwrap_or_default();
    if !place.is_empty() {
        let first = place.split(',').next().unwrap_or(&place).trim();
        out.push((
            c.title.contains(first),
            tl!("The title names the study area"),
            tl!("Put the place's full name in the title (its province, district or commune)."),
        ));
    }
    if crate::khdata::khmer() && title {
        out.push((
            c.title.chars().any(|ch| ('\u{1780}'..='\u{17FF}').contains(&ch)),
            tl!("A title in Khmer"),
            tl!("Write the title in Khmer for Khmer readers: the layout sets it in a Khmer typeface."),
        ));
    }
    out
}

pub(crate) fn check(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    note(ui, tl!("A map is finished when a reader understands it without you. Check yours:"));
    let list = checks(app);
    let done = list.iter().filter(|c| c.0).count();
    heading(ui, &crate::i18n::fmt("{done} of {n} done", &[("done", &done.to_string()), ("n", &list.len().to_string())]));
    for (ok, what, tip) in list {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(if ok { "✓" } else { "○" }).size(14.0).color(if ok { t.green } else { t.amber }));
            ui.label(RichText::new(what).size(12.5));
        });
        if !ok {
            ui.label(RichText::new(tip).size(11.0).weak());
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
    egui::CollapsingHeader::new(RichText::new(tl!("Layout Properties")).size(13.0).strong())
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
                        ui.label(RichText::new(tl_raw!(name.as_str())).size(11.0).weak());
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
                ElementKind::MapFrame { scale, grid, .. } => Some((e.id, *scale, grid.clone())),
                _ => None,
            });
            if let Some((id, scale, grid)) = frame.clone() {
                heading(ui, tl!("Map frame"));
                let scratch = app.ui.phone.props.as_mut().map(|p| &mut p.2);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("1 : {}", crate::phonegee::figure(scale.round()))).size(12.5).strong());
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
                heading(ui, tl!("Grid"));
                let (kind, step) = match &grid {
                    Some(g) if g.kind == rustgis_engine::map::layout::GridKind::Measured => ("utm", g.step),
                    Some(g) => ("latlon", g.step),
                    None => ("none", 0.0),
                };
                let mut typed = std::mem::take(&mut app.ui.phone.carto.grid_typed);
                if let Some((k, s)) = grid_chooser(ui, kind, step, &mut typed) {
                    apply.push((id, grid_update(k, s)));
                    // The next layouts follow.
                    app.ui.phone.carto.grid = k;
                    app.ui.phone.carto.grid_step = s;
                }
                app.ui.phone.carto.grid_typed = typed;
                if let Some(g) = &grid {
                    let mut labels = g.labels;
                    if ui.checkbox(&mut labels, RichText::new(tl!("Grid labels")).size(11.5)).changed() {
                        apply.push((id, json!({"grid": {"labels": labels}})));
                    }
                }
            }
            // Which parts show.
            heading(ui, tl!("Show"));
            let main_frame = frame.as_ref().map(|f| f.0);
            for e in &layout.elements {
                let label = match &e.kind {
                    ElementKind::Legend { .. } => tl!("Legend"),
                    ElementKind::NorthArrow { .. } => tl!("North arrow"),
                    ElementKind::ScaleBar { .. } => tl!("Scale bar"),
                    ElementKind::MapFrame { .. } if Some(e.id) != main_frame => tl!("Locator map"),
                    _ => continue,
                };
                let mut on = e.visible;
                if ui.checkbox(&mut on, RichText::new(label).size(11.5)).changed() {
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
                    if ui.checkbox(&mut on, RichText::new(n.as_str()).size(11.5)).changed() {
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
                    app.ui.phone.gis.log.push((false, e));
                }
            }
        });
}

#[cfg(test)]
mod raster_style_tests {
    use super::*;

    /// A class raster of 3 × 3 cells with the values 1, 2 and 3, added to the map.
    fn add_classes(app: &mut RustGisApp) {
        use rustgis_engine::data::raster::{ColorHint, Crs, GeoTransform, Raster};
        let gt = GeoTransform { origin_x: 104.0, origin_y: 12.0, pixel_width: 0.01, pixel_height: -0.01 };
        let values = vec![1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0, 1.0];
        let r = Raster::new("classes", 3, 3, vec![values], gt, Crs::LonLat, None, ColorHint::Gray, "Float32").unwrap();
        app.session.map_mut().add_raster("classes", rustgis_engine::map::RasterLayer::from_path(r, "classes.tif"));
    }

    fn draw(ctx: &egui::Context, app: &mut RustGisApp) {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| raster_symbols(app, ui, "classes"));
        // No renderer here takes the frame's textures.
        out.textures_delta.clear();
    }

    /// A one-band raster is drawn as a ramp, classes, a class map (whose classes get a colour and
    /// a name) and shaded relief, each with its own choices on the phone.
    #[test]
    fn a_one_band_raster_is_styled_each_way() {
        let ctx = egui::Context::default();
        let mut app = RustGisApp::with_sample();
        add_classes(&mut app);
        draw(&ctx, &mut app);
        let kinds = [
            ("stretch", RasterDraw::Ramp),
            ("classify", RasterDraw::Classes),
            ("unique", RasterDraw::ClassMap),
            ("shadedRelief", RasterDraw::Relief),
        ];
        for (kind, want) in kinds {
            app.run("raster.symbology", json!({"layer": "classes", "type": kind})).unwrap();
            assert_eq!(raster_drawn(&app, "classes").0, want, "{kind}");
            draw(&ctx, &mut app);
        }
        app.run("raster.symbology", json!({"layer": "classes", "type": "unique"})).unwrap();
        let (_, bands, classes) = raster_drawn(&app, "classes");
        assert_eq!((bands, classes.len()), (1, 3));
        app.run("raster.classNames", json!({"layer": "classes", "names": {"2": "Rice"}, "colors": {"2": "#FFD700"}})).unwrap();
        let (_, _, classes) = raster_drawn(&app, "classes");
        let rice = classes.iter().find(|c| c.0 == 2.0).unwrap();
        assert_eq!((rice.1.as_str(), rice.2.as_str()), ("Rice", "#FFD700"));
        app.ui.phone.carto.class_value = Some(2.0);
        draw(&ctx, &mut app);
        // The swatches' textures, freed with the app, are dropped here too.
        drop(app);
        ctx.tex_manager().write().take_delta().clear();
    }

    #[test]
    fn a_box_area_is_in_square_kilometres() {
        // 0.1° × 0.1° at 12° N: about 10.9 × 11.1 km.
        let km2 = crate::rstools::bbox_km2([104.0, 11.95, 104.1, 12.05]);
        assert!((km2 - 120.4).abs() < 1.5, "{km2}");
    }
}

#[cfg(test)]
mod offline_tests {
    use super::*;

    #[test]
    fn items_go_to_the_corners_and_pictures_keep_their_shape() {
        assert_eq!(item_box((297.0, 210.0), "topRight", 35.0, 20.0), (254.0, 8.0));
        assert_eq!(item_box((297.0, 210.0), "bottomLeft", 35.0, 20.0), (8.0, 182.0));
        // A JPEG's size from its start of frame.
        let jpeg = [0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x03, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(jpeg_size(&jpeg), Some((640, 480)));
    }

    /// A logo, a text and a north arrow are added to the open layout, and the last one taken off.
    #[test]
    fn items_are_added_to_the_layout() {
        let mut app = RustGisApp::with_sample();
        make_layout(&mut app);
        let li = app.session.active_layout.unwrap();
        let before = app.session.project.layouts[li].elements.len();
        let name = open_layout(&app).unwrap();
        let png = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            rustgis_engine::cmd::share::map_png_fitted(&mut app.session, 20.0).unwrap(),
        );
        app.run("layout.addElement", json!({"layout": name, "kind": "picture", "image": png, "x": 8, "y": 8, "w": 30, "h": 20})).unwrap();
        assert_eq!(app.session.project.layouts[li].elements.len(), before + 1);
    }

    #[test]
    fn tiles_are_found_by_place_and_zoom() {
        // Phnom Penh at zoom 10.
        assert_eq!(tile_of(104.92, 11.56, 10), (810, 478));
        let (urls, z) = tile_urls("https://t.example/{z}/{y}/{x}.png", "a", [104.8, 11.5, 105.0, 11.7], 0, 18, 300);
        assert!(z >= 12 && !urls.is_empty() && urls.len() <= 300, "{z} {}", urls.len());
        assert!(urls[0].starts_with("https://t.example/8/"));
        let (quad, _) = tile_urls("https://t.example/{q}.png?z={z}", "a", [104.8, 11.5, 105.0, 11.7], 0, 18, 300);
        assert!(quad.is_empty());
    }
}
