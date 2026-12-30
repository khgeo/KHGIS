//! The Coordinates window: a point, a line or a polygon made by typing where each of its nodes is,
//! in UTM, degrees, an old map's system or any other; or a feature's own nodes changed the same way.
//! A line's nodes are the drawing tool's own, so clicks on the map and typed places mix.

use egui::{Color32, RichText, Ui, vec2};
use rustgis_engine::Tool;
use rustgis_engine::data::raster::{Crs, Transformer};
use rustgis_engine::data::{GeometryType, VertexId};
use rustgis_engine::geom::{self, Coord};
use serde_json::{Value, json};

use crate::mapview::{halo_text, lonlat_to_screen};
use crate::theme::Tokens;
use crate::{RustGisApp, i18n};

/// The most nodes of a feature listed.
const MOST: usize = 20_000;
/// The most places taken from one pasted list.
const LIST: usize = 5_000;

/// How the next node is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum How {
    #[default]
    Place,
    /// So far from the last node, along a bearing from north.
    Polar,
    /// So far east and north of the last node.
    Step,
}

/// The system the places are typed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum System {
    /// The UTM zone the place is in, WGS 84.
    #[default]
    Utm,
    Degrees,
    Other,
}

#[derive(Default)]
pub struct State {
    pub(crate) open: bool,
    system: System,
    /// The code of another system.
    other: String,
    how: How,
    a: String,
    b: String,
    name: String,
    listing: bool,
    list: String,
    said: String,
    wrong: bool,
    /// Where the window was opened, which says the UTM zone.
    at: Option<Coord>,
    /// The feature whose nodes are listed: layer and row.
    feature: Option<(u32, usize)>,
    /// The cell being typed in: node, first or second number, text.
    cell: Option<(usize, bool, String)>,
    /// The node pointed at or typed in, ringed on the map.
    hot: Option<usize>,
    /// The first number is typed in next.
    again: bool,
    converter: Option<(String, Option<Transformer>)>,
}

/// Reads and writes places in the system chosen.
enum Conv {
    Degrees,
    Grid(Transformer),
}

impl Conv {
    /// The two numbers of a place: latitude and longitude, or easting and northing.
    fn numbers(&self, c: Coord) -> Option<(f64, f64)> {
        match self {
            Conv::Degrees => Some((c.y, crate::mapmenu::wrap_lon(c.x))),
            Conv::Grid(t) => t.from_lonlat(c).filter(|p| p.is_finite()).map(|p| (p.x, p.y)),
        }
    }

    fn place(&self, a: f64, b: f64) -> Option<Coord> {
        let c = match self {
            Conv::Degrees => Coord::new(b, a),
            Conv::Grid(t) => t.to_lonlat(Coord::new(a, b))?,
        };
        (c.is_finite() && c.x.abs() <= 180.0 && c.y.abs() <= 90.0).then_some(c)
    }

    fn degrees(&self) -> bool {
        matches!(self, Conv::Degrees)
    }

    fn text(&self, v: f64) -> String {
        if self.degrees() { format!("{v:.7}") } else { format!("{v:.2}") }
    }

    fn read(&self, a: &str, b: &str) -> Option<Coord> {
        self.place(number(a, self.degrees().then_some(true))?, number(b, self.degrees().then_some(false))?)
    }
}

/// A number as typed: `487,000.5`, and for an angle (`latitude` given) `11°33′20″N` too.
fn number(text: &str, latitude: Option<bool>) -> Option<f64> {
    let t = text.trim();
    let plain = |t: &str| t.parse::<f64>().ok().filter(|v| v.is_finite());
    plain(t).or_else(|| match latitude {
        Some(l) => rustgis_engine::cmd::navigate::read_axis(t, l).ok(),
        None => plain(&t.replace([',', ' '], "")),
    })
}

/// The WGS 84 UTM zone of a place.
fn utm_code(c: Coord) -> Option<String> {
    let zone = geom::utm::utm_zone(c)?;
    Some(format!("EPSG:{}", if c.y < 0.0 { 32700 } else { 32600 } + u32::from(zone)))
}

/// The code of the system chosen, `None` for degrees.
fn code(app: &RustGisApp) -> Option<String> {
    let st = &app.coords;
    match st.system {
        System::Degrees => None,
        System::Utm => utm_code(st.at.unwrap_or_else(|| app.session.map().center_lonlat())),
        System::Other => Some(st.other.trim().to_string()),
    }
}

fn transformer(app: &mut RustGisApp, code: &str) -> Option<Transformer> {
    if app.coords.converter.as_ref().is_none_or(|k| k.0 != code) {
        let t = Crs::parse(code).ok().and_then(|c| c.transformer().ok());
        app.coords.converter = Some((code.to_string(), t));
    }
    app.coords.converter.as_ref().and_then(|k| k.1.clone())
}

fn conv(app: &mut RustGisApp) -> Option<Conv> {
    match code(app) {
        None => Some(Conv::Degrees),
        Some(c) => {
            let t = transformer(app, &c)?;
            Some(if Crs::parse(&c).is_ok_and(|c| c.is_geographic()) { Conv::Degrees } else { Conv::Grid(t) })
        }
    }
}

/// What is being made: by the tool in hand.
fn making(app: &RustGisApp) -> GeometryType {
    match app.session.tool {
        Tool::CreateLine => GeometryType::Polyline,
        Tool::CreatePolygon => GeometryType::Polygon,
        _ => GeometryType::Point,
    }
}

fn run(app: &mut RustGisApp, id: &str, p: Value) -> bool {
    match app.run(id, p) {
        Ok(_) => true,
        Err(e) => {
            say(app, e, true);
            false
        }
    }
}

fn say(app: &mut RustGisApp, text: impl Into<String>, wrong: bool) {
    (app.coords.said, app.coords.wrong) = (text.into(), wrong);
}

/// The one feature selected on the map whose nodes can be changed: its layer and row.
pub(crate) fn selected(app: &RustGisApp) -> Option<(u32, usize)> {
    let mut all = app.session.map().layers.iter().filter(|l| !l.is_raster() && !l.selection.is_empty());
    match (all.next(), all.next()) {
        (Some(l), None) if !l.graphics && !l.dataset.windowed && !l.is_streamed() => match l.selection[..] {
            [row] => Some((l.id, row)),
            _ => None,
        },
        _ => None,
    }
}

/// Opens the window to make a point, a line or a polygon (`of`), the boxes holding the place `at`;
/// or, with no `of`, on the nodes of the feature selected.
pub(crate) fn open(app: &mut RustGisApp, of: Option<GeometryType>, at: Option<Coord>) -> Result<(), String> {
    let feature = if of.is_none() { selected(app) } else { None };
    if of.is_none() && feature.is_none() {
        return Err(tl!("Select one feature first.").into());
    }
    if !app.session.map().editing.settings.enabled {
        app.run("edit.enable", json!({"on": true}))?;
    }
    if let Some(of) = of {
        make(app, of)?;
    }
    let st = &mut app.coords;
    (st.open, st.feature, st.cell, st.how) = (true, feature, None, How::Place);
    st.said.clear();
    st.at = at.or(st.at);
    if let Some(f) = feature {
        app.coords.at = nodes_of(app, f).and_then(|n| n.first().map(|n| n.1)).or(at);
    }
    fill(app, at);
    Ok(())
}

/// The boxes filled with the place `at`, to be changed or taken as it is.
fn fill(app: &mut RustGisApp, at: Option<Coord>) {
    let n = conv(app).and_then(|k| at.and_then(|c| k.numbers(c)).map(|(a, b)| (k.text(a), k.text(b)))).unwrap_or_default();
    (app.coords.a, app.coords.b) = n;
}

/// Takes up the tool that makes `of`, in the active layer or in a new one of its kind.
fn make(app: &mut RustGisApp, of: GeometryType) -> Result<(), String> {
    app.coords.feature = None;
    if of == GeometryType::Point {
        return app.run("tool.set", json!({"tool": "explore"})).map(|_| ());
    }
    if making(app) == of {
        return Ok(());
    }
    crate::mapmenu::take_up(app, of)
}

/// The nodes of a feature, in longitude/latitude.
fn nodes_of(app: &RustGisApp, (layer, row): (u32, usize)) -> Option<Vec<(VertexId, Coord)>> {
    let l = app.session.map().layer(layer)?;
    let f = l.dataset.features.get(row)?;
    let g = l.dataset.feature_to_lonlat(f.id, f.geometry.as_ref()?).ok()?;
    let v = g.vertices();
    (v.len() <= MOST).then_some(v)
}

/// The nodes listed: the feature's, or those of the line being drawn.
fn nodes(app: &RustGisApp) -> Option<Vec<(Option<VertexId>, Coord)>> {
    match app.coords.feature {
        Some(f) => Some(nodes_of(app, f)?.into_iter().map(|(v, c)| (Some(v), c)).collect()),
        None if making(app) == GeometryType::Point => Some(Vec::new()),
        None => Some(app.map.sketch_points().0.iter().map(|c| (None, *c)).collect()),
    }
}

/// Changes a feature's node, one undo step.
fn vertex(app: &mut RustGisApp, v: VertexId, action: &str, at: Option<Coord>) {
    let Some((layer, row)) = app.coords.feature else { return };
    let mut p = json!({"layer": layer, "row": row, "action": action, "part": v.part, "ring": v.ring, "index": v.index});
    if let Some(c) = at {
        (p["lon"], p["lat"]) = (json!(c.x), json!(c.y));
    }
    if run(app, "edit.vertex", p) {
        app.coords.said.clear();
    }
}

fn move_node(app: &mut RustGisApp, k: usize, v: Option<VertexId>, to: Coord) {
    match v {
        Some(v) => vertex(app, v, "move", Some(to)),
        None => app.map.set_sketch_point(k, to),
    }
}

/// A place added: a point feature, or the next node. True when it was.
fn add(app: &mut RustGisApp, c: Coord, name: &str) -> bool {
    if making(app) != GeometryType::Point {
        app.map.push_sketch_point(c, false);
        return true;
    }
    let mut p = json!({"x": c.x, "y": c.y});
    if !name.trim().is_empty() {
        p["name"] = json!(name.trim());
    }
    run(app, "edit.addPoint", p)
}

/// The place the boxes give, as they are read now.
fn given(app: &mut RustGisApp) -> Option<Coord> {
    let k = conv(app)?;
    let (a, b) = (app.coords.a.clone(), app.coords.b.clone());
    if app.coords.how == How::Place {
        return k.read(&a, &b);
    }
    let from = app.map.sketch_points().0.last().copied()?;
    let (a, b) = (number(&a, None)?, number(&b, None)?);
    let c = match app.coords.how {
        How::Polar => geom::wgs84_direct(from, b, a).0,
        // Metres on the grid typed in, or on the UTM grid when that is degrees.
        _ => {
            let k = if k.degrees() { Conv::Grid(transformer(app, &utm_code(from)?)?) } else { k };
            let (x, y) = k.numbers(from)?;
            k.place(x + a, y + b)?
        }
    };
    c.is_finite().then_some(c)
}

fn add_given(app: &mut RustGisApp) {
    let Some(c) = given(app) else {
        let from = app.coords.how != How::Place && app.map.sketch_len() == 0;
        say(app, if from { tl!("Give the first node's place first.") } else { tl!("These numbers name no place in this system.") }, true);
        return;
    };
    let name = app.coords.name.clone();
    if add(app, c, &name) {
        let st = &mut app.coords;
        st.a.clear();
        st.b.clear();
        st.name.clear();
        st.said.clear();
        st.again = true;
        show(app, c);
    }
}

/// Moves the map to `c` when it is out of view.
fn show(app: &mut RustGisApp, c: Coord) {
    let seen = app.session.run("map.extent", &Value::Null).ok().is_some_and(|v| {
        let e: Vec<f64> = v["extent"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        matches!(e[..], [w, s, e, n] if (w..=e).contains(&c.x) && (s..=n).contains(&c.y))
    });
    if !seen && let Err(e) = app.run("map.goToXY", json!({"lon": c.x, "lat": c.y})) {
        say(app, e, true);
    }
}

/// Two numbers pasted in the first box as one: `487000 1280000`, `11.55, 104.92`.
fn pair(text: &str) -> Option<(String, String)> {
    let t = text.trim();
    let two = |p: Vec<&str>| match p[..] {
        [a, b] if !a.trim().is_empty() && !b.trim().is_empty() => Some((a.trim().to_string(), b.trim().to_string())),
        _ => None,
    };
    let numeric = |p: &(String, String)| p.0.parse::<f64>().is_ok() && p.1.parse::<f64>().is_ok();
    two(t.split(['\t', ';']).collect())
        .or_else(|| two(t.split_whitespace().map(|s| s.trim_end_matches(',')).collect()).filter(numeric))
        // `487,000` is one number; `11.55,104.92` and `11°33′,104°55′` are two.
        .or_else(|| two(t.split(',').collect()).filter(|p| p.0.contains(['.', '°']) || p.1.len() != 3))
}

/// The places of a pasted list, a line each with a name before it if it has one (`P1 487000
/// 1280000`), and how many lines held none.
fn read_list(text: &str, k: &Conv, utm: bool) -> (Vec<(String, Coord)>, usize) {
    let (mut out, mut left) = (Vec::new(), 0);
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let cells: Vec<&str> = if line.contains(['\t', ';']) {
            line.split(['\t', ';']).collect()
        } else if line.contains(',') {
            line.split(',').collect()
        } else {
            line.split_whitespace().collect()
        };
        let cells: Vec<&str> = cells.into_iter().map(str::trim).filter(|c| !c.is_empty()).collect();
        let read = |i: usize| -> Option<Coord> {
            let (a, b) = (cells.get(i)?, cells.get(i + 1)?);
            if k.degrees() {
                // Longitude first is told by its size, or its letter.
                let lat_lon = number(a, Some(true)).zip(number(b, Some(false))).and_then(|(a, b)| k.place(a, b));
                return lat_lon.or_else(|| number(a, Some(false)).zip(number(b, Some(true))).and_then(|(b, a)| k.place(a, b)));
            }
            let (a, b) = (number(a, None)?, number(b, None)?);
            // A grid's numbers are large: a row's own number before them is no easting.
            if a.abs() < 1000.0 || b.abs() < 1000.0 {
                return None;
            }
            // A UTM easting is under a million metres: a larger one is the northing.
            if utm && a >= 1e6 && b < 1e6 { k.place(b, a) } else { k.place(a, b) }
        };
        // In degrees a whole number before two with decimals is the row's own.
        let first = usize::from(k.degrees() && cells.len() >= 3 && !cells[0].contains(['.', '°']));
        match (first..cells.len()).find_map(|i| read(i).map(|c| (i, c))) {
            Some((i, c)) => out.push((if i > 0 { cells[0].to_string() } else { String::new() }, c)),
            None => left += 1,
        }
    }
    (out, left)
}

fn add_list(app: &mut RustGisApp) {
    let Some(k) = conv(app) else { return };
    let utm = app.coords.system == System::Utm;
    let text = std::mem::take(&mut app.coords.list);
    let (places, left) = read_list(&text, &k, utm);
    if places.is_empty() || places.len() > LIST {
        app.coords.list = text;
        let said = if places.is_empty() {
            tl!("No line holds two numbers of this system.").to_string()
        } else {
            i18n::fmt("At most {n} places at a time.", &[("n", &LIST.to_string())])
        };
        return say(app, said, true);
    }
    let mut n = 0;
    for (name, c) in &places {
        // A name goes with a point where its layer has a field for it.
        if !add(app, *c, name) && (name.is_empty() || !add(app, *c, "")) {
            return;
        }
        n += 1;
    }
    let mut said = i18n::fmt("{n} places added.", &[("n", &n.to_string())]);
    if left > 0 {
        said = format!("{said} {}", i18n::fmt("Lines left out: {n}.", &[("n", &left.to_string())]));
    }
    say(app, said, false);
    app.coords.listing = false;
    if let Some((_, c)) = places.first() {
        show(app, *c);
    }
}

pub(crate) fn window(app: &mut RustGisApp, ctx: &egui::Context) {
    if !app.coords.open {
        return;
    }
    if app.coords.feature.is_some_and(|f| nodes_of(app, f).is_none()) {
        app.coords.open = false;
        app.session.notify(tl!("This feature's nodes can't be listed."), true);
        return;
    }
    let mut open = true;
    app.coords.hot = None;
    egui::Window::new(tl!("Coordinates"))
        .id(egui::Id::unique("coordinates"))
        .open(&mut open)
        .default_pos(ctx.content_rect().left_top() + vec2(310.0, 170.0))
        .default_width(330.0)
        .constrain(true)
        .collapsible(true)
        .show(ctx, |ui| body(app, ui));
    app.coords.open &= open;
}

fn body(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
    ui.horizontal_wrapped(|ui| {
        if let Some((layer, row)) = app.coords.feature {
            let name = app.session.map().layer(layer).map(|l| l.name.clone()).unwrap_or_default();
            ui.label(RichText::new(i18n::fmt("{layer}, feature {n}", &[("layer", &name), ("n", &(row + 1).to_string())])).strong());
        } else {
            let now = making(app);
            for (of, name) in
                [(GeometryType::Point, tl!("Point")), (GeometryType::Polyline, tl!("Line")), (GeometryType::Polygon, tl!("Polygon"))]
            {
                if ui.selectable_label(now == of, name).clicked() && now != of {
                    app.coords.how = How::Place;
                    match make(app, of) {
                        Ok(()) => app.coords.said.clear(),
                        Err(e) => say(app, e, true),
                    }
                }
            }
        }
        systems(app, ui);
    });
    let Some(k) = conv(app) else {
        ui.label(RichText::new(tl!("Type a system's code, such as EPSG:32648.")).small().color(t.text_dim));
        return;
    };
    // A datum with no transformation here, such as Indian 1960 over Cambodia.
    if let Conv::Grid(c) = &k
        && app.coords.system == System::Other
        && !c.shift_at(app.coords.at.unwrap_or_else(|| app.session.map().center_lonlat()))
    {
        let said = tl!("KHGIS knows no shift from this system to WGS 84 here: places may be some hundreds of metres off.");
        ui.label(RichText::new(said).small().color(t.red));
    }
    if app.coords.feature.is_none() {
        entry(app, ui, &k);
    }
    table(app, ui, &k, &t);
    foot(app, ui, &t);
}

fn systems(app: &mut RustGisApp, ui: &mut Ui) {
    let at = app.coords.at.unwrap_or_else(|| app.session.map().center_lonlat());
    let utm = geom::utm::utm_zone(at).map(|z| format!("UTM {z}{} (WGS 84)", if at.y < 0.0 { "S" } else { "N" }));
    let was = (app.coords.system, app.coords.other.clone());
    // Kept as a place, so that the boxes read the same in the system chosen next.
    let held = if app.coords.how == How::Place { given(app) } else { None };
    let st = &mut app.coords;
    if utm.is_none() && st.system == System::Utm {
        st.system = System::Degrees;
    }
    let name = |s: System| match s {
        System::Utm => utm.clone().unwrap_or_default(),
        System::Degrees => tl!("Latitude, longitude").to_string(),
        System::Other => tl!("Other").to_string(),
    };
    egui::ComboBox::from_id_salt("coordinates_system").width(150.0).selected_text(name(st.system)).show_ui(ui, |ui| {
        for s in [System::Utm, System::Degrees, System::Other] {
            if s == System::Utm && utm.is_none() {
                continue;
            }
            ui.selectable_value(&mut st.system, s, name(s));
        }
    });
    if st.system == System::Other {
        ui.add(egui::TextEdit::singleline(&mut st.other).hint_text("EPSG:32647").desired_width(90.0));
    }
    if was != (app.coords.system, app.coords.other.clone()) {
        app.coords.cell = None;
        if held.is_some() {
            fill(app, held);
        }
    }
}

/// The next place, typed.
fn entry(app: &mut RustGisApp, ui: &mut Ui, k: &Conv) {
    let shape = making(app) != GeometryType::Point;
    let (ida, idb) = (egui::Id::unique("coordinates_a"), egui::Id::unique("coordinates_b"));
    let mut enter = false;
    ui.horizontal_wrapped(|ui| {
        let st = &mut app.coords;
        if shape {
            let name = |h: How| match h {
                How::Place => tl!("X, Y"),
                How::Polar => tl!("Distance"),
                How::Step => tl!("ΔX, ΔY"),
            };
            egui::ComboBox::from_id_salt("coordinates_how").width(78.0).selected_text(name(st.how)).show_ui(ui, |ui| {
                for (h, tip) in [
                    (How::Place, tl!("The node's own coordinates")),
                    (How::Polar, tl!("Metres from the last node, and the bearing in degrees from north")),
                    (How::Step, tl!("Metres east and north of the last node")),
                ] {
                    if ui.selectable_value(&mut st.how, h, name(h)).on_hover_text(tip).clicked() {
                        st.a.clear();
                        st.b.clear();
                    }
                }
            });
        } else {
            st.how = How::Place;
        }
        let hints = match (st.how, k.degrees()) {
            (How::Place, true) => (tl!("Latitude"), tl!("Longitude")),
            (How::Place, false) => (tl!("X (east)"), tl!("Y (north)")),
            (How::Polar, _) => (tl!("Metres"), tl!("Bearing °")),
            (How::Step, _) => (tl!("East, m"), tl!("North, m")),
        };
        let a = ui.add(egui::TextEdit::singleline(&mut st.a).id(ida).hint_text(hints.0).desired_width(84.0));
        if a.changed()
            && st.how == How::Place
            && let Some((x, y)) = pair(&st.a)
        {
            (st.a, st.b) = (x, y);
        }
        if std::mem::take(&mut st.again) {
            a.request_focus();
        }
        let b = ui.add(egui::TextEdit::singleline(&mut st.b).id(idb).hint_text(hints.1).desired_width(84.0));
        let mut gone = a.lost_focus() || b.lost_focus();
        if !shape {
            gone |= ui.add(egui::TextEdit::singleline(&mut st.name).hint_text(tl!("Name")).desired_width(62.0)).lost_focus();
        }
        let key = gone && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if key && a.lost_focus() && st.b.trim().is_empty() {
            b.request_focus();
        } else {
            enter = key;
        }
        enter |= ui.button("➕").on_hover_text(tl!("Add (Enter)")).clicked();
    });
    if enter {
        add_given(app);
    }
}

/// Every node, each number a box to type in.
fn table(app: &mut RustGisApp, ui: &mut Ui, k: &Conv, t: &Tokens) {
    let Some(list) = nodes(app).filter(|l| !l.is_empty()) else { return };
    let feature = app.coords.feature.is_some();
    let closed = !feature && making(app) == GeometryType::Polygon;
    enum Do {
        Move(Coord),
        After,
        Gone,
    }
    let mut todo = None;
    let imperial = app.ui.measurement_imperial;
    egui::ScrollArea::vertical().id_salt("coordinates_nodes").max_height(230.0).auto_shrink([false, true]).show_rows(
        ui,
        22.0,
        list.len(),
        |ui, rows| {
            for i in rows {
                let Some(&(node, c)) = list.get(i) else { continue };
                let row = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_sized([26.0, 18.0], egui::Label::new(RichText::new((i + 1).to_string()).small().color(t.text_dim)));
                    let n = k.numbers(c);
                    let st = &mut app.coords;
                    for second in [false, true] {
                        let shown = n.map(|(a, b)| k.text(if second { b } else { a })).unwrap_or_default();
                        let typed = st.cell.as_ref().is_some_and(|e| e.0 == i && e.1 == second);
                        let mut text = if typed { st.cell.as_ref().map(|e| e.2.clone()).unwrap_or_default() } else { shown };
                        let id = egui::Id::unique(("coordinates_cell", i, second));
                        let r = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(86.0));
                        if r.changed() {
                            st.cell = Some((i, second, text.clone()));
                        }
                        if r.has_focus() {
                            st.hot = Some(i);
                        }
                        if r.lost_focus() && st.cell.as_ref().is_some_and(|e| e.0 == i && e.1 == second) {
                            st.cell = None;
                            let v = number(&text, k.degrees().then_some(!second));
                            let to = n.zip(v).and_then(|((a, b), v)| if second { k.place(a, v) } else { k.place(v, b) });
                            match to {
                                Some(to) => todo = Some((i, node, Do::Move(to))),
                                None => {
                                    st.said = tl!("These numbers name no place in this system.").to_string();
                                    st.wrong = true;
                                }
                            }
                        }
                    }
                    if ui.small_button("➕").on_hover_text(tl!("Add a node halfway to the next one")).clicked() {
                        todo = Some((i, node, Do::After));
                    }
                    if ui.small_button("🗑").on_hover_text(tl!("Delete this node")).clicked() {
                        todo = Some((i, node, Do::Gone));
                    }
                    // The side from the node before: its length and its bearing.
                    let before = i.checked_sub(1).and_then(|j| list.get(j)).filter(|p| same_path(p.0, node));
                    if let Some(p) = before {
                        let (m, turn, _) = geom::wgs84_inverse(p.1, c);
                        let side = format!(
                            "{}  {:.1}°",
                            crate::measure_units::distance(m, imperial),
                            (turn.rem_euclid(360.0) * 10.0).round() / 10.0 % 360.0
                        );
                        ui.add(egui::Label::new(RichText::new(side).small().color(t.text_dim)).truncate())
                            .on_hover_text(tl!("From the node before: length, and bearing from north"));
                    }
                });
                if row.response.contains_pointer() {
                    app.coords.hot = Some(i);
                }
            }
        },
    );
    let Some((i, v, what)) = todo else { return };
    match (what, v) {
        (Do::Move(to), v) => move_node(app, i, v, to),
        (Do::Gone, Some(v)) => vertex(app, v, "delete", None),
        (Do::Gone, None) => app.map.remove_sketch_point(i),
        (Do::After, v) => {
            // The next node of the same path; the last goes round to the first in an area.
            let next = list.get(i + 1).filter(|n| same_path(n.0, v)).or_else(|| {
                let round = closed || v.is_some_and(|_| ring(app));
                round.then(|| list.iter().find(|n| same_path(n.0, v))).flatten()
            });
            let (Some(a), Some(b)) = (list.get(i), next) else { return };
            let half = Coord::new((a.1.x + b.1.x) / 2.0, (a.1.y + b.1.y) / 2.0);
            match v {
                Some(v) => vertex(app, v, "insert", Some(half)),
                None => app.map.insert_sketch_point(i + 1, half),
            }
        }
    }
}

fn same_path(a: Option<VertexId>, b: Option<VertexId>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a.part, a.ring) == (b.part, b.ring),
        _ => true,
    }
}

/// Whether the feature listed is an area.
fn ring(app: &RustGisApp) -> bool {
    app.coords.feature.and_then(|f| app.session.map().layer(f.0)).is_some_and(|l| l.geometry_type() == GeometryType::Polygon)
}

fn foot(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let of = making(app);
    let drawing = app.coords.feature.is_none();
    if drawing && of != GeometryType::Point {
        let pts = app.map.sketch_points().0;
        let imperial = app.ui.measurement_imperial;
        let sum = match (of, pts.len()) {
            (GeometryType::Polygon, 3..) => {
                let (round, area) = geom::wgs84_ring_perimeter_area_m2(pts);
                format!("{}, {}", crate::measure_units::area(area, imperial), crate::measure_units::distance(round, imperial))
            }
            (_, 2..) => crate::measure_units::distance(geom::wgs84_length_m(pts), imperial),
            _ => String::new(),
        };
        if !sum.is_empty() {
            ui.label(RichText::new(sum).small().color(t.text_dim));
        }
    }
    if app.coords.listing && drawing {
        let hint = "P1  487000  1280000\nP2  487250  1280120";
        ui.add(egui::TextEdit::multiline(&mut app.coords.list).hint_text(hint).desired_rows(5).desired_width(f32::INFINITY));
    }
    if drawing {
        ui.horizontal_wrapped(|ui| {
            if app.coords.listing {
                if ui.button(tl!("Add all")).clicked() {
                    add_list(app);
                }
                if ui.button(tl!("Cancel")).clicked() {
                    app.coords.listing = false;
                }
                return;
            }
            if ui
                .button(tl!("Paste a list…"))
                .on_hover_text(tl!("Rows from Excel or a GPS: a name if there is one, then two numbers"))
                .clicked()
            {
                app.coords.listing = true;
            }
            if of == GeometryType::Point {
                return;
            }
            let n = app.map.sketch_len();
            if ui.add_enabled(n > 0, egui::Button::new(tl!("Undo"))).clicked() {
                app.map.undo_sketch_point();
            }
            let enough = n >= if of == GeometryType::Polygon { 3 } else { 2 };
            let b = egui::Button::new(RichText::new(tl!("Create")).color(if enough { t.on_accent } else { t.text_dim }));
            if ui.add_enabled(enough, if enough { b.fill(t.accent) } else { b }).clicked() {
                crate::mapview::finish_sketch(app);
                app.coords.said.clear();
            }
        });
    }
    if !app.coords.said.is_empty() {
        let ink = if app.coords.wrong { t.red } else { t.text_dim };
        ui.label(RichText::new(&app.coords.said).small().color(ink));
    }
}

/// The nodes' numbers on the map, and a ring round the one pointed at in the list.
pub(crate) fn draw(app: &RustGisApp, p: &egui::Painter, rect: egui::Rect) {
    if !app.coords.open {
        return;
    }
    let Some(list) = nodes(app) else { return };
    let ink = Color32::from_rgb(0xC6, 0x28, 0x28);
    // More would cover the shape.
    let numbered = list.len() <= 200;
    for (i, (_, c)) in list.iter().enumerate().filter(|(i, _)| numbered || app.coords.hot == Some(*i)) {
        let Some(s) = lonlat_to_screen(app, rect, *c).filter(|s| rect.contains(*s)) else { continue };
        if app.coords.hot == Some(i) {
            p.circle_stroke(s, 9.0, egui::Stroke::new(2.5, ink));
        }
        halo_text(p, s + vec2(0.0, -14.0), &(i + 1).to_string(), 12.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> RustGisApp {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.session.view_size = (900.0, 600.0);
        app
    }

    fn type_in(app: &mut RustGisApp, a: &str, b: &str) {
        (app.coords.a, app.coords.b) = (a.into(), b.into());
        add_given(app);
        assert!(!app.coords.wrong, "{}", app.coords.said);
    }

    #[test]
    fn a_field_is_made_from_its_corners_in_utm() {
        let mut app = app();
        open(&mut app, Some(GeometryType::Polygon), Some(Coord::new(104.9, 11.55))).unwrap();
        // The boxes hold the place clicked; degrees read as the same place.
        let clicked = given(&mut app).unwrap();
        assert!((clicked.x - 104.9).abs() < 1e-6 && (clicked.y - 11.55).abs() < 1e-6);
        type_in(&mut app, "487000", "1280000");
        type_in(&mut app, "487,100.00", "1280000");
        app.coords.how = How::Step;
        type_in(&mut app, "0", "50");
        app.coords.how = How::Polar;
        type_in(&mut app, "100", "270");
        let k = conv(&mut app).unwrap();
        let at: Vec<(f64, f64)> = nodes(&app).unwrap().iter().map(|n| k.numbers(n.1).unwrap()).collect();
        assert!((at[2].0 - 487_100.0).abs() < 0.01 && (at[2].1 - 1_280_050.0).abs() < 0.01, "{at:?}");
        assert!((at[3].0 - 487_000.0).abs() < 0.1 && (at[3].1 - 1_280_050.0).abs() < 0.2, "{at:?}");
        crate::mapview::finish_sketch(&mut app);
        let l = app.session.map().layers.iter().find(|l| l.geometry_type() == GeometryType::Polygon).unwrap();
        assert_eq!((l.dataset.features.len(), app.map.sketch_len()), (1, 0));

        // The field's own corners, changed after.
        let (id, name) = (l.id, l.name.clone());
        app.run("select.rows", json!({"layer": name, "rows": [0]})).unwrap();
        open(&mut app, None, None).unwrap();
        assert_eq!((app.coords.feature, nodes(&app).unwrap().len()), (Some((id, 0)), 4));
        let v = nodes(&app).unwrap()[1].0;
        let to = k.place(487_200.0, 1_280_000.0).unwrap();
        move_node(&mut app, 1, v, to);
        let now = k.numbers(nodes(&app).unwrap()[1].1).unwrap();
        assert!((now.0 - 487_200.0).abs() < 0.01, "{now:?}");
        app.run("edit.undo", Value::Null).unwrap();
        assert!((k.numbers(nodes(&app).unwrap()[1].1).unwrap().0 - 487_100.0).abs() < 0.01);
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        assert_eq!(pair("487000 1280000"), Some(("487000".into(), "1280000".into())));
        assert_eq!(pair("11.55, 104.92"), Some(("11.55".into(), "104.92".into())));
        assert_eq!((pair("487,000"), pair("487000")), (None, None));
        assert!((Conv::Degrees.read("11°33′N", "104°55′12″E").unwrap().x - 104.92).abs() < 1e-9);
        assert!(Conv::Degrees.read("95", "104").is_none());
        let (l, left) = read_list("id,lat,lon\n1,11.55,104.92\nB,104.93,11.56\n", &Conv::Degrees, false);
        assert_eq!((l.len(), left), (2, 1));
        assert_eq!((l[0].0.as_str(), l[0].1), ("1", Coord::new(104.92, 11.55)));
        assert_eq!(l[1].1, Coord::new(104.93, 11.56));
        let utm = Conv::Grid(Crs::parse("EPSG:32648").unwrap().transformer().unwrap());
        let (l, _) = read_list("1\t487000\t1280000\t12.5\n1280000 487000", &utm, true);
        assert!(l.len() == 2 && (l[0].1.x - l[1].1.x).abs() < 1e-9 && l[0].0 == "1");
        // An old map's system with no known shift here says so.
        let old = Crs::parse("EPSG:3148").unwrap().transformer().unwrap();
        assert!(!old.shift_at(Coord::new(104.9, 11.55)));
    }

    #[test]
    fn a_list_makes_named_points() {
        let mut app = app();
        open(&mut app, Some(GeometryType::Point), Some(Coord::new(104.9, 11.55))).unwrap();
        app.coords.list = "P1 487000 1280000\nP2 487250 1280120\nnote".into();
        add_list(&mut app);
        assert_eq!(app.coords.said, "2 places added. Lines left out: 1.");
        let l = app.session.map().layers.first().unwrap();
        assert_eq!((l.dataset.features.len(), l.geometry_type()), (2, GeometryType::Point));
    }

    /// The window as it stands over the map.
    #[test]
    fn the_window_draws() {
        let mut a = app();
        open(&mut a, Some(GeometryType::Polygon), Some(Coord::new(104.9, 11.55))).unwrap();
        for (x, y) in [("487000", "1280000"), ("487100", "1280000"), ("487100", "1280060")] {
            type_in(&mut a, x, y);
        }
        let mut h = egui_kittest::Harness::builder().with_size(vec2(420.0, 330.0)).with_accessibility_check(false).build_ui_state(
            |ui, app: &mut RustGisApp| {
                egui::Frame::new().fill(ui.visuals().window_fill).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(330.0);
                    body(app, ui);
                });
            },
            a,
        );
        h.run_steps(3);
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/coordinates.png")).unwrap();
        }
    }
}
