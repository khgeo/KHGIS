//! The GPS lab on a phone (KHGIS Lite): the phone's position, field data collection (points,
//! lines and areas with names, notes and photos), land cover validation in the field, going to
//! a place, and saving what was collected. For the Cartography course's field work and any survey.
//!
//! Positions come from the phone (the browser's geolocation, a phone app's GPS) through
//! `RustGisApp::locate` and `RustGisApp::position`; with none (a computer), the map's cross
//! stands in. Collected features go in three layers, made the first time they are needed:
//! GPS Points, GPS Lines and GPS Areas, each with its name, notes, time, accuracy, elevation and
//! photo.

use egui::{RichText, Ui, Vec2};
use rustgis_engine::geom::Coord;
use serde_json::{Value, json};

use crate::phonelabs::{TALL, big, chips, heading, log, note, steps};
use crate::{RustGisApp, Slot};

const STEPS: [&str; 6] = ["1 GPS", "2 Collect", "3 Validate", "4 Go To", "5 Layout", "6 Save"];

/// The layers collected into: kind, layer template, English and Khmer names.
pub(crate) const LAYERS: [(&str, &str, &str); 3] =
    [("points", "GPS Points", "ចំណុច GPS"), ("lines", "GPS Lines", "ខ្សែ GPS"), ("polygons", "GPS Areas", "ផ្ទៃ GPS")];

/// The validation points' layer.
const VALIDATION: &str = "Validation points";

/// How long Average Position collects positions.
const AVERAGE_SECONDS: f64 = 30.0;

/// The lab's choices and work under way.
pub struct State {
    pub step: usize,
    /// 0 point, 1 line, 2 area.
    pub kind: usize,
    /// Where a vertex goes: the phone's position (true) or the map's cross.
    pub gps: bool,
    pub name: String,
    pub notes: String,
    /// The line or area being collected, in longitude/latitude.
    pub vertices: Vec<(f64, f64)>,
    /// Adding a vertex every [`State::every`] metres walked.
    pub walking: bool,
    pub every: f64,
    pub photo: Option<String>,
    /// The land cover class of the next point (RS Lab's classes), for training and checking.
    pub class: Option<String>,
    /// The survey form being made: its name, kind (point, line, area) and questions.
    pub form_name: String,
    pub form_kind: usize,
    pub form: Vec<Question>,
    photo_pending: Option<Slot<Result<String, String>>>,
    /// The DEM's elevation at the position, and where it was asked.
    pub elevation: Option<(f64, f64, f64)>,
    elevation_pending: Option<((f64, f64), Slot<Result<Vec<u8>, String>>)>,
    /// Average Position: when it started and the positions so far; its answer.
    average: Option<web_time::Instant>,
    avg_fixes: Vec<(f64, f64)>,
    /// How many of `RustGisApp::fixes` were taken last frame (the touch interface empties it
    /// after each frame; a desktop never does).
    fixes_seen: usize,
    pub averaged: Option<(f64, f64, usize, f64)>,
    pub target: Option<(f64, f64, String)>,
    pub goto_text: String,
    pub per_class: f64,
    pub vrow: Option<usize>,
    /// The last accuracy report (raster.accuracy's answer), for the report.
    pub accuracy: Option<serde_json::Value>,
    pub log: Vec<(bool, String)>,
    /// How a measurement's points are written and typed: 0 UTM, 1 latitude and longitude, 2 both.
    pub coord_mode: usize,
    /// A point to add by its coordinates: UTM zone (47 or 48 in Cambodia), easting, northing,
    /// latitude, longitude.
    pub add_zone: u8,
    pub add_en: [f64; 2],
    pub add_ll: [f64; 2],
    /// A kept area or line whose corners are being changed: its layer and row.
    pub editing: Option<(String, usize)>,
    /// The kept measurements' table shows lines (true) or areas.
    pub table_lines: bool,
    /// The kept row the photo being taken goes to (its layer and row), not the next feature.
    pub photo_row: Option<(String, usize)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            step: 0,
            kind: 0,
            gps: true,
            name: String::new(),
            notes: String::new(),
            vertices: Vec::new(),
            walking: false,
            every: 10.0,
            photo: None,
            class: None,
            form_name: String::new(),
            form_kind: 0,
            form: vec![Question::default()],
            photo_pending: None,
            elevation: None,
            elevation_pending: None,
            average: None,
            avg_fixes: Vec::new(),
            fixes_seen: 0,
            averaged: None,
            target: None,
            goto_text: String::new(),
            per_class: 10.0,
            vrow: None,
            accuracy: None,
            log: Vec::new(),
            coord_mode: 0,
            add_zone: 48,
            add_en: [0.0, 0.0],
            add_ll: [0.0, 0.0],
            editing: None,
            table_lines: false,
            photo_row: None,
        }
    }
}

fn gps_log(app: &mut RustGisApp) -> &mut Vec<(bool, String)> {
    &mut app.ui.phone.gps.log
}

/// Whether the map's cross is wanted: collecting at the cross, or setting a target there.
pub fn wants_cross(app: &RustGisApp) -> bool {
    let st = &app.ui.phone.gps;
    (st.step == 1 && !st.gps) || st.step == 3
}

/// The phone's position, when it has one.
fn here(app: &RustGisApp) -> Option<(f64, f64, Option<f64>)> {
    app.position.map(|f| (f.lon, f.lat, f.accuracy))
}

/// The map's cross, in longitude/latitude.
fn cross(app: &RustGisApp) -> Option<(f64, f64)> {
    let map = app.session.map();
    map.to_lonlat(map.camera.center).map(|c| (c.x, c.y))
}

/// Where a new vertex or point goes: the averaged position (when one was just taken), the
/// phone's, or the cross; with its accuracy.
fn place(app: &RustGisApp) -> Option<(f64, f64, Option<f64>)> {
    let st = &app.ui.phone.gps;
    if !st.gps {
        return cross(app).map(|(x, y)| (x, y, None));
    }
    if let Some((x, y, _, spread)) = st.averaged {
        return Some((x, y, Some(spread)));
    }
    here(app)
}

pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let mut step = app.ui.phone.gps.step;
    steps(ui, &STEPS, &mut step);
    app.ui.phone.gps.step = step;
    status(app, ui);
    egui::ScrollArea::vertical().id_salt("phone_gps").auto_shrink([false, true]).show(ui, |ui| {
        match step {
            0 => {
                position(app, ui);
                if app.services.cache_tiles.is_some() {
                    ui.add_space(8.0);
                    heading(ui, tl!("Offline map"));
                    let bbox = crate::rslab::area(app).ok().map(|a| a.bbox);
                    crate::phonelabs::offline(app, ui, bbox);
                }
            }
            1 => collect(app, ui),
            2 => validate(app, ui),
            3 => goto(app, ui),
            4 => {
                // The map framed on what was kept, then the shared Map Layout page.
                if let Some(layer) = [LAYERS[2].1, LAYERS[2].2, LAYERS[1].1, LAYERS[1].2]
                    .into_iter()
                    .find(|n| app.session.map().layer_by_name(n).is_some_and(|l| !l.dataset.features.is_empty()))
                    && app.session.active_layout.is_none()
                    && ui.button(tl!("Zoom to the Kept Areas and Lines")).clicked()
                {
                    let _ = app.run("layer.zoomTo", json!({"layer": layer}));
                }
                crate::phonelabs::layout(app, ui, crate::phonelabs::LayoutLab::Gps);
            }
            _ => save(app, ui),
        }
        ui.add_space(6.0);
        log(ui, &app.ui.phone.gps.log);
    });
}

/// The GPS line: on or off, and how good the position is.
fn status(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        let on = app.locate;
        let label = if on { tl!("GPS On") } else { tl!("Start GPS") };
        let b = egui::Button::new(RichText::new(label).size(12.5).color(if on { t.accent_text } else { t.text }))
            .fill(if on { t.checked } else { t.input })
            .min_size(Vec2::new(TALL * 2.2, TALL - 8.0));
        if ui.add(b).clicked() {
            app.locate = !on;
        }
        match here(app) {
            Some((_, _, acc)) => {
                let (text, colour) = match acc {
                    Some(a) if a <= 5.0 => (crate::i18n::fmt("±{m} m: good", &[("m", &format!("{a:.0}"))]), t.green),
                    Some(a) if a <= 15.0 => (crate::i18n::fmt("±{m} m: fair", &[("m", &format!("{a:.0}"))]), t.amber),
                    Some(a) => (crate::i18n::fmt("±{m} m: poor, wait or go outside", &[("m", &format!("{a:.0}"))]), t.red),
                    None => (tl!("Position found").to_string(), t.text_dim),
                };
                ui.label(RichText::new(format!("● {text}")).size(11.5).color(colour));
            }
            None if on => {
                ui.spinner();
                ui.label(RichText::new(tl!("Finding the position… (allow it when the browser asks)")).size(11.0).weak());
            }
            None => {
                ui.label(RichText::new(tl!("No GPS: the map's cross is used")).size(11.0).weak());
            }
        }
    });
}

/// Degrees as degrees, minutes and seconds, with N/S or E/W.
pub(crate) fn dms(v: f64, lat: bool) -> String {
    let hemi = match (lat, v >= 0.0) {
        (true, true) => 'N',
        (true, false) => 'S',
        (false, true) => 'E',
        (false, false) => 'W',
    };
    let a = v.abs();
    let mut d = a.floor();
    let mut m = ((a - d) * 60.0).floor();
    let mut s = ((a - d) * 60.0 - m) * 60.0;
    if s >= 59.995 {
        s = 0.0;
        m += 1.0;
    }
    if m >= 60.0 {
        m = 0.0;
        d += 1.0;
    }
    format!("{d:.0}°{m:02.0}′{s:05.2}″{hemi}")
}

fn position(app: &mut RustGisApp, ui: &mut Ui) {
    let Some((lon, lat, acc)) = here(app).or_else(|| cross(app).map(|(x, y)| (x, y, None))) else { return };
    heading(ui, if here(app).is_some() { tl!("My position") } else { tl!("The map's cross") });
    let c = Coord::new(lon, lat);
    let rows: Vec<(&str, String)> = vec![
        (tl!("Latitude"), format!("{lat:.6}°")),
        (tl!("Longitude"), format!("{lon:.6}°")),
        (tl!("Degrees, minutes, seconds"), format!("{} {}", dms(lat, true), dms(lon, false))),
        ("UTM", rustgis_engine::geom::utm::format_utm(c).unwrap_or_default()),
        ("MGRS", rustgis_engine::geom::utm::format_mgrs(c).unwrap_or_default()),
    ];
    egui::Grid::new("phone_gps_pos").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        for (label, value) in rows {
            ui.label(RichText::new(label).size(11.5).weak());
            ui.label(RichText::new(value).size(12.5).strong());
            ui.end_row();
        }
        if let Some(a) = acc {
            ui.label(RichText::new(tl!("Accuracy")).size(11.5).weak());
            ui.label(RichText::new(format!("± {a:.1} m")).size(12.5).strong());
            ui.end_row();
        }
        if let Some((h, ha)) = app.altitude.filter(|_| here(app).is_some()) {
            ui.label(RichText::new(tl!("GPS height")).size(11.5).weak());
            let pm = ha.map(|a| format!(" ± {a:.0}")).unwrap_or_default();
            ui.label(RichText::new(format!("{h:.0}{pm} m")).size(12.5).strong());
            ui.end_row();
        }
        if let Some((x, y, e)) = app.ui.phone.gps.elevation
            && (x - lon).abs() < 0.002
            && (y - lat).abs() < 0.002
        {
            ui.label(RichText::new(tl!("Ground elevation (DEM)")).size(11.5).weak());
            ui.label(RichText::new(format!("{e:.0} m")).size(12.5).strong());
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let w = Vec2::new(TALL * 3.2, TALL - 6.0);
        if ui.add(egui::Button::new(tl!("Go to My Position")).min_size(w)).clicked() {
            zoom_to(app, lon, lat, 0.004);
        }
        if ui.add(egui::Button::new(tl!("Elevation Here")).min_size(w)).clicked() {
            ask_elevation(app, lon, lat);
        }
        if ui.add(egui::Button::new(tl!("Copy Coordinates")).min_size(w)).clicked() {
            ui.ctx().copy_text(format!("{lat:.6}, {lon:.6}"));
            app.ui.phone.gps.log.push((true, tl!("The coordinates are copied.").to_string()));
        }
        if ui.add(egui::Button::new(tl!("Open in Google Maps")).min_size(w)).clicked() {
            app.ui.open_url = Some(format!("https://www.google.com/maps/search/?api=1&query={lat:.6},{lon:.6}"));
        }
        if ui.add(egui::Button::new(tl!("Street View")).min_size(w)).clicked() {
            app.ui.open_url = Some(crate::streetview::google_url(rustgis_engine::geom::Coord::new(lon, lat)));
        }
    });
    heading(ui, tl!("Average position"));
    note(
        ui,
        tl!(
            "Stand still: KHGIS averages the phone's positions for 30 seconds, a steadier place than one reading. The next point collected uses it."
        ),
    );
    match (app.ui.phone.gps.average, app.ui.phone.gps.averaged) {
        (Some(since), _) => {
            let left = (AVERAGE_SECONDS - since.elapsed().as_secs_f64()).max(0.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::fmt("Averaging… {s} s left", &[("s", &format!("{left:.0}"))]));
            });
        }
        (None, Some((x, y, n, spread))) => {
            note(
                ui,
                &crate::i18n::fmt(
                    "Averaged {n} positions: {lat}, {lon} (spread ± {m} m)",
                    &[("n", &n.to_string()), ("lat", &format!("{y:.6}")), ("lon", &format!("{x:.6}")), ("m", &format!("{spread:.1}"))],
                ),
            );
            if big(ui, tl!("Forget the Average"), false, true) {
                app.ui.phone.gps.averaged = None;
            }
        }
        (None, None) => {
            if big(ui, tl!("Average for 30 Seconds"), false, app.locate) {
                app.ui.phone.gps.average = Some(web_time::Instant::now());
                app.ui.phone.gps.avg_fixes.clear();
            }
        }
    }
}

fn zoom_to(app: &mut RustGisApp, lon: f64, lat: f64, d: f64) {
    let _ = app.run("map.zoomToExtent", json!({"extent": [lon - d, lat - d, lon + d, lat + d]}));
    app.map.invalidate();
}

/// Asks Open-Meteo's elevation service (Copernicus 90 m DEM) for the ground's height.
fn ask_elevation(app: &mut RustGisApp, lon: f64, lat: f64) {
    let url = format!("https://api.open-meteo.com/v1/elevation?latitude={lat:.6}&longitude={lon:.6}");
    let slot: Slot<Result<Vec<u8>, String>> = Default::default();
    match &app.services.fetch {
        Some(fetch) => fetch(&url, slot.clone()),
        None => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let out = slot.clone();
                crate::work_off_frame("khgis-elevation", &slot, move || {
                    let req = rustgis_assistant::HttpRequest { method: "GET", url, headers: Vec::new(), body: None };
                    let r = rustgis_assistant::http::send_timeout(&req, std::time::Duration::from_secs(30))
                        .map(|r| r.body)
                        .map_err(|e| e.to_string());
                    *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                });
            }
            #[cfg(target_arch = "wasm32")]
            {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("no network here".into()));
            }
        }
    }
    app.ui.phone.gps.elevation_pending = Some(((lon, lat), slot));
}

/// The elevation in Open-Meteo's answer.
pub(crate) fn elevation_in(body: &[u8]) -> Option<f64> {
    let v: Value = serde_json::from_slice(body).ok()?;
    v["elevation"].as_array()?.first()?.as_f64().filter(|e| e.is_finite())
}

/// Lands answers and follows the walk, every frame.
pub fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let st = &mut app.ui.phone.gps;
    let elevation =
        st.elevation_pending.as_ref().and_then(|(at, slot)| slot.lock().unwrap_or_else(|e| e.into_inner()).take().map(|r| (*at, r)));
    if let Some((at, r)) = elevation {
        st.elevation_pending = None;
        match r.ok().and_then(|b| elevation_in(&b)) {
            Some(e) => {
                st.elevation = Some((at.0, at.1, e));
                st.log.push((true, crate::i18n::fmt("Ground elevation: {m} m", &[("m", &format!("{e:.0}"))])));
            }
            None => st.log.push((false, tl!("The elevation service didn't answer: check the internet connection.").to_string())),
        }
        ctx.request_repaint();
    }
    let photo = st.photo_pending.as_ref().and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take());
    if let Some(r) = photo {
        st.photo_pending = None;
        match r {
            Ok(url) => {
                st.photo = Some(url);
                if st.photo_row.is_none() {
                    st.log.push((true, tl!("Photo taken: it goes with the next feature added.").to_string()));
                }
            }
            Err(e) => st.log.push((false, e)),
        }
    }
    // The positions that came since the last frame.
    let from = if app.fixes.len() < st.fixes_seen { 0 } else { st.fixes_seen };
    st.fixes_seen = app.fixes.len();
    if st.average.is_some() {
        st.avg_fixes.extend(app.fixes.iter().skip(from).map(|f| (f.lon, f.lat)));
    }
    if let Some(since) = st.average {
        if since.elapsed().as_secs_f64() >= AVERAGE_SECONDS {
            st.average = None;
            let fixes = std::mem::take(&mut st.avg_fixes);
            match average(&fixes) {
                Some(a) => st.averaged = Some(a),
                None => st.log.push((false, tl!("No position arrived while averaging: is the GPS on?").to_string())),
            }
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
    // Walking a line or area: a vertex every so many metres.
    let st = &app.ui.phone.gps;
    if st.walking
        && st.step == 1
        && let Some((x, y, _)) = here(app)
    {
        let far = st
            .vertices
            .last()
            .is_none_or(|&(px, py)| rustgis_engine::geom::wgs84_distance_m(Coord::new(px, py), Coord::new(x, y)) >= st.every);
        if far {
            app.ui.phone.gps.vertices.push((x, y));
        }
    }
}

/// The mean of positions in longitude/latitude, their count and their spread (the root mean
/// square distance from the mean, in metres).
pub(crate) fn average(fixes: &[(f64, f64)]) -> Option<(f64, f64, usize, f64)> {
    if fixes.is_empty() {
        return None;
    }
    let n = fixes.len() as f64;
    let (x, y) = fixes.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (x, y) = (x / n, y / n);
    let m = Coord::new(x, y);
    let var = fixes.iter().map(|&(a, b)| rustgis_engine::geom::wgs84_distance_m(m, Coord::new(a, b)).powi(2)).sum::<f64>() / n;
    Some((x, y, fixes.len(), var.sqrt()))
}

/// The layer a kind collects into, made (with its fields) when it isn't on the map.
fn ensure_layer(app: &mut RustGisApp, kind: usize) -> Option<String> {
    let (template, en, km) = *LAYERS.get(kind)?;
    let name = if crate::khdata::khmer() { km } else { en };
    if app.session.map().layer_by_name(name).is_none() {
        app.run("layer.template", json!({"template": template, "name": name})).map_err(|e| app.ui.phone.gps.log.push((false, e))).ok()?;
    }
    let mut fields = vec![("time", "text"), ("accuracy_m", "double"), ("photo", "text")];
    match kind {
        0 => fields.splice(1..1, [("lon", "double"), ("lat", "double"), ("elevation_m", "double")]).for_each(drop),
        1 => fields.extend([("length_m", "double"), ("length_text", "text")]),
        _ => fields.extend([
            ("area_ha", "double"),
            ("area_m2", "double"),
            ("perimeter_m", "double"),
            ("land_title", "text"),
            ("owner", "text"),
            ("area_text", "text"),
        ]),
    }
    if kind > 0 {
        fields.extend([("province", "text"), ("district", "text"), ("commune", "text")]);
    }
    // Fields a layer made by an earlier version lacks are added.
    let have: Vec<String> =
        app.session.map().layer_by_name(name).map(|l| l.dataset.fields.iter().map(|f| f.name.to_lowercase()).collect()).unwrap_or_default();
    for (f, ty) in fields {
        if !have.iter().any(|h| h == f) {
            let _ = app.run("edit.addField", json!({"layer": name, "name": f, "type": ty}));
        }
    }
    if !app.session.map().editing.settings.enabled {
        let _ = app.run("edit.enable", json!({"on": true}));
    }
    Some(name.to_string())
}

/// Now, as people write it: 2026-12-11 14:05.
fn now_text() -> String {
    let ms = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) + 7 * 3600;
    let days = ms.div_euclid(86_400);
    let secs = ms.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// The calendar day of a count of days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

const KINDS: [&str; 3] = ["Point", "Line", "Area"];

fn collect(app: &mut RustGisApp, ui: &mut Ui) {
    // A kept shape's corners being changed: its Save and Cancel first, where they show.
    if let Some((layer, row)) = app.ui.phone.gps.editing.clone() {
        let t = crate::theme::Tokens::get(ui.ctx());
        egui::Frame::NONE.fill(t.accent.gamma_multiply(0.12)).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
            ui.label(
                RichText::new(crate::i18n::fmt(
                    "Changing the corners of {layer}, row {row}.",
                    &[("layer", &layer), ("row", &(row + 1).to_string())],
                ))
                .strong(),
            );
            note(ui, tl!("Drag a corner to move it; tap a hollow dot to add one; or type its coordinates under Measure on the Map."));
            ui.horizontal_wrapped(|ui| {
                if big(ui, tl!("Save the Corners"), true, true) && !save_editing(app) {
                    app.ui.phone.gps.log.push((false, tl!("The corners could not be saved.").to_string()));
                }
                if ui.button(tl!("Undo Last Point")).clicked() {
                    app.map.undo_sketch_point();
                }
                if ui.button(tl!("Cancel")).clicked() {
                    cancel_editing(app);
                }
            });
        });
        ui.add_space(4.0);
    } else if let Some((layer, row)) = selected_kept(app) {
        // A kept shape tapped on the map: its corners can be changed from here.
        if ui.button(crate::i18n::fmt("✎ Change the Corners of Row {row}", &[("row", &(row + 1).to_string())])).clicked() {
            edit_kept(app, &layer, row);
        }
    }
    let kinds: Vec<(usize, &str)> = KINDS.iter().enumerate().map(|(i, k)| (i, tl!(k))).collect();
    if let Some(k) = chips(ui, &kinds, app.ui.phone.gps.kind, false)
        && k != app.ui.phone.gps.kind
    {
        app.ui.phone.gps.kind = k;
        app.ui.phone.gps.vertices.clear();
        app.ui.phone.gps.walking = false;
    }
    let sources = [(true, tl!("At my GPS position")), (false, tl!("At the map's cross"))];
    if let Some(g) = chips(ui, &sources, app.ui.phone.gps.gps, false) {
        app.ui.phone.gps.gps = g;
    }
    if app.ui.phone.gps.gps && here(app).is_none() {
        note(ui, tl!("Start GPS above, or collect at the map's cross (move the map under it)."));
    }
    let st = &mut app.ui.phone.gps;
    let w = ui.available_width().min(360.0);
    ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(w).hint_text(tl!("Name (e.g. school, rice field, well)")));
    ui.add(egui::TextEdit::multiline(&mut st.notes).desired_rows(2).desired_width(w).hint_text(tl!("Notes")));
    if st.kind == 0 {
        class_pick(app, ui);
    }
    ui.horizontal_wrapped(|ui| {
        let can = app.services.pick_photo.is_some() && app.ui.phone.gps.photo_pending.is_none();
        if ui.add_enabled(can, egui::Button::new(tl!("Take Photo")).min_size(Vec2::new(TALL * 3.0, TALL - 6.0))).clicked()
            && let Some(pick) = &app.services.pick_photo
        {
            let slot: Slot<Result<String, String>> = Default::default();
            pick(slot.clone());
            app.ui.phone.gps.photo_pending = Some(slot);
        }
        if app.ui.phone.gps.photo.is_some() {
            ui.label(RichText::new(tl!("✓ Photo ready")).size(11.5));
            if ui.small_button("✕").clicked() {
                app.ui.phone.gps.photo = None;
            }
        }
    });
    let kind = app.ui.phone.gps.kind;
    let at = place(app);
    if kind == 0 {
        if big(ui, tl!("Add Point"), true, at.is_some()) {
            add_point(app);
        }
    } else {
        let n = app.ui.phone.gps.vertices.len();
        let pts: Vec<Coord> = app.ui.phone.gps.vertices.iter().map(|&(x, y)| Coord::new(x, y)).collect();
        let measure = if kind == 1 {
            crate::i18n::fmt(
                "{n} vertices, {m} m long",
                &[("n", &n.to_string()), ("m", &format!("{:.0}", rustgis_engine::geom::wgs84_length_m(&pts)))],
            )
        } else {
            let mut ring = pts.clone();
            if let Some(&first) = ring.first() {
                ring.push(first);
            }
            let area = if n >= 3 { rustgis_engine::geom::wgs84_ring_perimeter_area_m2(&ring).1.abs() / 1e4 } else { 0.0 };
            crate::i18n::fmt("{n} vertices, {ha} ha", &[("n", &n.to_string()), ("ha", &format!("{area:.3}"))])
        };
        heading(ui, &measure);
        ui.horizontal_wrapped(|ui| {
            let s = Vec2::new(TALL * 2.6, TALL);
            if ui.add_enabled(at.is_some(), egui::Button::new(RichText::new(tl!("Add Vertex")).size(12.5)).min_size(s)).clicked()
                && let Some((x, y, _)) = at
            {
                app.ui.phone.gps.vertices.push((x, y));
            }
            if ui.add_enabled(n > 0, egui::Button::new(tl!("Undo Vertex")).min_size(s)).clicked() {
                app.ui.phone.gps.vertices.pop();
            }
        });
        let st = &mut app.ui.phone.gps;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.walking, RichText::new(tl!("Walk it: a vertex every")).size(11.5));
            ui.add(egui::Slider::new(&mut st.every, 2.0..=50.0).suffix(" m").integer());
        });
        if st.walking && !app.locate {
            app.locate = true;
        }
        let enough = if kind == 1 { n >= 2 } else { n >= 3 };
        let label = if kind == 1 { tl!("Finish the Line") } else { tl!("Finish the Area") };
        if big(ui, label, true, enough) {
            finish(app);
        }
    }
    ui.add_space(4.0);
    for (i, (_, en, km)) in LAYERS.iter().enumerate() {
        let name = if crate::khdata::khmer() { km } else { en };
        if let Some(l) = app.session.map().layer_by_name(name) {
            let n = l.dataset.features.len();
            if n > 0 {
                note(ui, &format!("{name}: {n}"));
            }
            let _ = i;
        }
    }
    ui.add_space(4.0);
    if big(ui, tl!("More: Any Layer, Forms, Tracks"), false, true) {
        app.ui.phone.open_capture = true;
    }
    egui::CollapsingHeader::new(RichText::new(tl!("Measure on the Map")).size(12.5).strong())
        .id_salt("gps_measure")
        .default_open(true)
        .show(ui, |ui| measure(app, ui));
    egui::CollapsingHeader::new(RichText::new(tl!("Make a Survey Form")).size(12.5).strong())
        .id_salt("gps_form")
        .show(ui, |ui| form_builder(app, ui));
    note(ui, tl!("Capture adds to any layer with its form, moves and deletes features, and records a track of where you walk."));
}

/// The attributes every collected feature has.
fn attributes(app: &RustGisApp, acc: Option<f64>) -> serde_json::Map<String, Value> {
    let st = &app.ui.phone.gps;
    let mut a = serde_json::Map::new();
    a.insert("name".into(), json!(st.name.trim()));
    a.insert("notes".into(), json!(st.notes.trim()));
    a.insert("time".into(), json!(now_text()));
    if let Some(acc) = acc {
        a.insert("accuracy_m".into(), json!((acc * 10.0).round() / 10.0));
    }
    if let Some(p) = &st.photo {
        a.insert("photo".into(), json!(p));
    }
    if let Some(c) = st.class.as_ref().filter(|_| st.kind == 0) {
        a.insert("class".into(), json!(c));
    }
    a
}

/// The land cover class of the next point: RS Lab's classes, so the points train or check its
/// map (ground truth).
fn class_pick(app: &mut RustGisApp, ui: &mut Ui) {
    let names: Vec<String> = app.ui.rslab.class_list.iter().map(|c| c.name.clone()).collect();
    if names.is_empty() {
        return;
    }
    ui.label(RichText::new(tl!("Land cover here (for RS Lab)")).size(11.5));
    let st = &mut app.ui.phone.gps;
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new(tl!("None")).selected(st.class.is_none())).clicked() {
            st.class = None;
        }
        for n in &names {
            let on = st.class.as_deref() == Some(n.as_str());
            if ui.add(egui::Button::new(tl_raw!(n.as_str())).selected(on).min_size(Vec2::new(TALL * 1.6, TALL - 12.0))).clicked() {
                st.class = Some(n.clone());
            }
        }
    });
}

fn add_point(app: &mut RustGisApp) {
    let Some((x, y, acc)) = place(app) else { return };
    let Some(layer) = ensure_layer(app, 0) else { return };
    let has_class = app.session.map().layer_by_name(&layer).is_some_and(|l| l.dataset.fields.iter().any(|f| f.name == "class"));
    if app.ui.phone.gps.class.is_some() && !has_class {
        let _ = app.run("edit.addField", json!({"layer": layer, "name": "class", "type": "text"}));
    }
    let mut a = attributes(app, acc);
    a.insert("lon".into(), json!((x * 1e7).round() / 1e7));
    a.insert("lat".into(), json!((y * 1e7).round() / 1e7));
    if let Some((ex, ey, e)) = app.ui.phone.gps.elevation
        && (ex - x).abs() < 0.002
        && (ey - y).abs() < 0.002
    {
        a.insert("elevation_m".into(), json!(e.round()));
    }
    let geometry = json!({"type": "Point", "coordinates": [x, y]});
    if crate::phonelabs::run(app, gps_log, "edit.addFeature", json!({"layer": layer, "geometry": geometry, "attributes": a})).is_some() {
        let st = &mut app.ui.phone.gps;
        st.log.push((true, crate::i18n::fmt("Point added to {layer}.", &[("layer", &layer)])));
        st.photo = None;
        st.averaged = None;
        st.name.clear();
        st.notes.clear();
    }
}

fn finish(app: &mut RustGisApp) {
    let kind = app.ui.phone.gps.kind;
    let Some(layer) = ensure_layer(app, kind) else { return };
    let pts: Vec<[f64; 2]> = app.ui.phone.gps.vertices.iter().map(|&(x, y)| [x, y]).collect();
    let coords: Vec<Coord> = pts.iter().map(|p| Coord::new(p[0], p[1])).collect();
    let acc = here(app).and_then(|h| h.2);
    let mut a = attributes(app, acc);
    a.extend(shape_figures(&coords, kind == 2));
    let geometry = shape_geometry(&pts, kind == 2);
    if crate::phonelabs::run(app, gps_log, "edit.addFeature", json!({"layer": layer, "geometry": geometry, "attributes": a})).is_some() {
        let st = &mut app.ui.phone.gps;
        st.log.push((true, crate::i18n::fmt("Added to {layer}.", &[("layer", &layer)])));
        st.vertices.clear();
        st.walking = false;
        st.photo = None;
        st.name.clear();
        st.notes.clear();
    }
}

/// A line's or an area's GeoJSON geometry from its points (an area's ring closed).
fn shape_geometry(pts: &[[f64; 2]], area: bool) -> Value {
    if area {
        let mut ring = pts.to_vec();
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        json!({"type": "Polygon", "coordinates": [ring]})
    } else {
        json!({"type": "LineString", "coordinates": pts})
    }
}

/// A line's or an area's measured fields: length, or area (m², ha, as on a land title) and
/// perimeter, and the text its label shows.
fn shape_figures(coords: &[Coord], area: bool) -> serde_json::Map<String, Value> {
    let mut a = serde_json::Map::new();
    if area {
        let mut ring = coords.to_vec();
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        let (perimeter, m2) = rustgis_engine::geom::wgs84_ring_perimeter_area_m2(&ring);
        let m2 = m2.abs();
        a.insert("area_ha".into(), json!((m2).round() / 1e4));
        a.insert("area_m2".into(), json!((m2 * 100.0).round() / 100.0));
        a.insert("perimeter_m".into(), json!((perimeter * 100.0).round() / 100.0));
        a.insert("land_title".into(), json!(land_title_area(m2)));
        a.insert("area_text".into(), json!(format!("{} m²\n{:.4} ha", thousands(m2), m2 / 1e4)));
    } else {
        let m = rustgis_engine::geom::wgs84_length_m(coords);
        a.insert("length_m".into(), json!((m * 100.0).round() / 100.0));
        a.insert("length_text".into(), json!(format!("{} m", thousands(m))));
    }
    a
}

/// A kept shape's label: its number (its row, two digits at least) and name, then its size in
/// square metres (an area) or metres (a line), whole.
fn shape_label(area: bool) -> String {
    let (field, unit) = if area { ("area_m2", "m²") } else { ("length_m", "m") };
    format!(
        "concat(if(@row_number < 10, '0', ''), to_string(@row_number), \
         if(length(trim(coalesce(\"name\", ''))) > 0, concat(': ', \"name\"), ''), '\n', \
         to_string(to_int(round(\"{field}\"))), ' {unit}')"
    )
}

/// The kept area or line selected alone on the map (tapped, or its row in the table): its layer
/// and row.
pub fn selected_kept(app: &RustGisApp) -> Option<(String, usize)> {
    [LAYERS[2].1, LAYERS[2].2, LAYERS[1].1, LAYERS[1].2].into_iter().find_map(|name| {
        let l = app.session.map().layer_by_name(name)?;
        match l.selection[..] {
            [row] => Some((name.to_string(), row)),
            _ => None,
        }
    })
}

/// The kept area or line whose corners are being changed, if any: its row.
pub fn editing(app: &RustGisApp) -> Option<usize> {
    app.ui.phone.gps.editing.as_ref().map(|(_, r)| *r)
}

/// A kept area's or line's corners opened to change: dragged, added between, typed in; the GPS
/// lab's Collect step shows Save the Corners.
pub fn edit_kept(app: &mut RustGisApp, layer: &str, row: usize) -> bool {
    let shape = app.session.map().layer_by_name(layer).and_then(|l| {
        match l.lonlat_cache().get(row).and_then(Option::as_ref).or(l.dataset.features.geometry(row))? {
            rustgis_engine::data::Geometry::Polygon(p) => {
                let mut ring = p.first()?.first()?.clone();
                if ring.len() > 1 && ring.first() == ring.last() {
                    ring.pop();
                }
                Some((ring, true))
            }
            rustgis_engine::data::Geometry::Line(parts) => parts.first().cloned().map(|p| (p, false)),
            _ => None,
        }
    });
    let Some((shape, area)) = shape else { return false };
    let _ = app.run("tool.set", json!({"tool": if area { "measureArea" } else { "measure" }}));
    app.map.load_sketch(shape);
    app.ui.phone.gps.editing = Some((layer.to_string(), row));
    app.ui.phone.gps.step = 1;
    true
}

/// The changed corners saved to their row, the change ended.
pub fn save_editing(app: &mut RustGisApp) -> bool {
    let Some((layer, row)) = app.ui.phone.gps.editing.clone() else { return false };
    let area = [LAYERS[2].1, LAYERS[2].2].contains(&layer.as_str());
    let pts: Vec<[f64; 2]> = app.map.sketch_points().0.iter().map(|c| [c.x, c.y]).collect();
    if pts.len() < if area { 3 } else { 2 } || !save_measurement(app, &pts, area, Some((layer, row))) {
        return false;
    }
    cancel_editing(app);
    true
}

/// The change of a kept shape's corners left, the row as it was.
pub fn cancel_editing(app: &mut RustGisApp) {
    app.ui.phone.gps.editing = None;
    app.map.cancel_sketch();
    let _ = app.run("tool.set", json!({"tool": "explore"}));
}

/// The GPS lines' and areas' layers, by both their names: the map writes their sides' lengths.
pub(crate) fn measured_layer_names() -> [&'static str; 4] {
    [LAYERS[1].1, LAYERS[1].2, LAYERS[2].1, LAYERS[2].2]
}

/// A measurement filed as a feature of the GPS lines' or areas' layer, with its figures, labelled
/// with its size (in the map and in layouts): its row's place in the table, or the change of a
/// kept one's corners (`editing`).
fn save_measurement(app: &mut RustGisApp, pts: &[[f64; 2]], area: bool, editing: Option<(String, usize)>) -> bool {
    let kind = if area { 2 } else { 1 };
    let Some(layer) = ensure_layer(app, kind) else { return false };
    let coords: Vec<Coord> = pts.iter().map(|p| Coord::new(p[0], p[1])).collect();
    let mut figures = shape_figures(&coords, area);
    // Where it is: the province, district and commune round its middle, filled in for you.
    if !coords.is_empty() {
        let n = coords.len() as f64;
        let (x, y) = coords.iter().fold((0.0, 0.0), |(x, y), c| (x + c.x / n, y + c.y / n));
        if let Some((province, district, commune)) = crate::khdata::place_of(x, y) {
            figures.insert("province".into(), json!(province));
            figures.insert("district".into(), json!(district));
            figures.insert("commune".into(), json!(commune));
        }
    }
    let geometry = shape_geometry(pts, area);
    let ok = match editing.filter(|(l, _)| *l == layer) {
        Some((_, row)) => {
            let done = crate::phonelabs::run(app, gps_log, "edit.setGeometry", json!({"layer": layer, "row": row, "geometry": geometry}));
            if done.is_some() {
                for (field, value) in figures {
                    let _ = app.run("edit.setValue", json!({"layer": layer, "row": row, "field": field, "value": value}));
                }
                app.ui.phone.gps.log.push((true, crate::i18n::fmt("Row {row} changed.", &[("row", &(row + 1).to_string())])));
            }
            done.is_some()
        }
        None => {
            let mut a = serde_json::Map::new();
            a.insert("time".into(), json!(now_text()));
            a.extend(figures);
            let done =
                crate::phonelabs::run(app, gps_log, "edit.addFeature", json!({"layer": layer, "geometry": geometry, "attributes": a}));
            if done.is_some() {
                let n = app.session.map().layer_by_name(&layer).map_or(0, |l| l.dataset.features.len());
                app.ui.phone.gps.log.push((
                    true,
                    crate::i18n::fmt(
                        "Kept in {layer}, row {row}: fill in its name and owner in the table.",
                        &[("layer", &layer), ("row", &n.to_string())],
                    ),
                ));
            }
            done.is_some()
        }
    };
    if ok {
        let field = if area { "area_text" } else { "length_text" };
        let _ = app.run("labels.field", json!({"layer": layer, "field": field}));
        let _ = app.run("labels.enable", json!({"layer": layer, "on": true}));
        // Each one's number and name, then its size: "01: Sarath" over "153 m²".
        if let Err(e) = app.run("labels.by", json!({"layer": layer, "text": shape_label(area)})) {
            app.ui.phone.gps.log.push((false, e));
        }
    }
    ok
}

/// The validation points: (row, id, map class, reference class, lon, lat).
fn validation_rows(app: &RustGisApp) -> Vec<(usize, String, String, String, f64, f64)> {
    let Some(l) = app.session.map().layer_by_name(VALIDATION) else { return Vec::new() };
    let ds = &l.dataset;
    let k = |n: &str| ds.fields.iter().position(|f| f.name == n);
    let (Some(id), Some(map), Some(rf)) = (k("id"), k("map_class"), k("ref_class")) else { return Vec::new() };
    (0..ds.features.len())
        .filter_map(|r| {
            let g = l.lonlat_cache().get(r).and_then(Option::as_ref).or(ds.features.geometry(r))?;
            let c = g.extent().center();
            Some((r, ds.value(r, id).to_string(), ds.value(r, map).to_string(), ds.value(r, rf).to_string(), c.x, c.y))
        })
        .collect()
}

fn validate(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        tl!(
            "Check a land cover map on the ground: KHGIS picks random points in each class; go to each, look, and record what is really there. The map's accuracy follows."
        ),
    );
    let class_map = app.ui.rslab.class_map.clone();
    let has_map = !class_map.is_empty() && app.session.map().layer_by_name(&class_map).is_some();
    if !has_map {
        note(ui, tl!("First make a class map in the RS lab (4 Classify), or with Land cover in GEE downloaded as a GeoTIFF."));
        // The class map made in RS Lab, brought here to check in the field.
        if !class_map.is_empty()
            && crate::phonelabs::course_layer(app, "rs", &class_map).is_some()
            && big(ui, tl!("Bring the Class Map from RS Lab"), true, true)
        {
            match crate::phonelabs::bring_layer(app, "rs", &class_map) {
                Ok(name) => {
                    app.ui.phone.gps.log.push((true, crate::i18n::fmt("{name} is on the map.", &[("name", &name)])));
                }
                Err(e) => app.ui.phone.gps.log.push((false, e)),
            }
        }
    }
    let rows = validation_rows(app);
    if rows.is_empty() {
        let st = &mut app.ui.phone.gps;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tl!("Points per class")).size(12.5));
            ui.add(egui::Slider::new(&mut st.per_class, 3.0..=50.0).integer());
        });
        if big(ui, tl!("Make Validation Points"), true, has_map) {
            let p = json!({"layer": class_map, "perClass": app.ui.phone.gps.per_class.round() as u64, "name": VALIDATION});
            if crate::phonelabs::run(app, gps_log, "raster.samplePoints", p).is_some() {
                let _ = app.run("layer.symbology", json!({"layer": VALIDATION, "type": "unique", "field": "map_class"}));
                app.ui.phone.gps.log.push((true, tl!("Validation points made: go to each one.").to_string()));
            }
        }
        return;
    }
    let done = rows.iter().filter(|r| !r.3.trim().is_empty()).count();
    heading(ui, &crate::i18n::fmt("{done} of {n} points checked", &[("done", &done.to_string()), ("n", &rows.len().to_string())]));
    // The point to check: the one picked, else the nearest not yet checked.
    let from = place(app).map(|(x, y, _)| (x, y)).or_else(|| cross(app));
    let current = app
        .ui
        .phone
        .gps
        .vrow
        .and_then(|r| rows.iter().find(|x| x.0 == r))
        .or_else(|| {
            let todo = rows.iter().filter(|r| r.3.trim().is_empty());
            match from {
                Some((x, y)) => todo.min_by(|a, b| {
                    let da = rustgis_engine::geom::wgs84_distance_m(Coord::new(x, y), Coord::new(a.4, a.5));
                    let db = rustgis_engine::geom::wgs84_distance_m(Coord::new(x, y), Coord::new(b.4, b.5));
                    da.total_cmp(&db)
                }),
                None => todo.min_by_key(|r| r.0),
            }
        })
        .cloned();
    if let Some((row, id, map_class, refc, x, y)) = current {
        ui.label(
            RichText::new(crate::i18n::fmt("Point {id}: the map says {class}", &[("id", &id), ("class", &map_class)])).size(13.0).strong(),
        );
        if !refc.trim().is_empty() {
            note(ui, &crate::i18n::fmt("Recorded: {class}", &[("class", &refc)]));
        }
        if let Some((fx, fy)) = from {
            direction(ui, (fx, fy), (x, y));
        }
        ui.horizontal_wrapped(|ui| {
            let s = Vec2::new(TALL * 2.6, TALL - 6.0);
            if ui.add(egui::Button::new(tl!("Show on Map")).min_size(s)).clicked() {
                zoom_to(app, x, y, 0.003);
            }
            if ui.add(egui::Button::new(tl!("Skip")).min_size(s)).clicked() {
                let next = rows.iter().filter(|r| r.3.trim().is_empty() && r.0 > row).map(|r| r.0).next();
                app.ui.phone.gps.vrow = next.or_else(|| rows.iter().find(|r| r.3.trim().is_empty() && r.0 != row).map(|r| r.0));
            }
        });
        heading(ui, tl!("What is really there?"));
        let classes: Vec<String> = app.ui.rslab.class_list.iter().map(|c| c.name.clone()).collect();
        let mut names: Vec<String> = classes;
        for r in &rows {
            if !names.contains(&r.2) && !r.2.is_empty() {
                names.push(r.2.clone());
            }
        }
        let items: Vec<(usize, &str)> = names.iter().enumerate().map(|(i, n)| (i, tl_raw!(n.as_str()))).collect();
        if let Some(i) = chips(ui, &items, usize::MAX, false)
            && let Some(class) = names.get(i)
        {
            if !app.session.map().editing.settings.enabled {
                let _ = app.run("edit.enable", json!({"on": true}));
            }
            let p = json!({"layer": VALIDATION, "row": row, "field": "ref_class", "value": class});
            if crate::phonelabs::run(app, gps_log, "edit.setValue", p).is_some() {
                let agree = class == &map_class;
                app.ui.phone.gps.log.push((
                    agree,
                    if agree {
                        crate::i18n::fmt("Point {id}: {class}, as the map says.", &[("id", &id), ("class", class)])
                    } else {
                        crate::i18n::fmt("Point {id}: {class}, the map says {map}.", &[("id", &id), ("class", class), ("map", &map_class)])
                    },
                ));
                app.ui.phone.gps.vrow = None;
            }
        }
    } else {
        note(ui, tl!("Every point is checked."));
    }
    if done > 0 {
        let agree = rows.iter().filter(|r| !r.3.trim().is_empty() && r.3 == r.2).count();
        heading(
            ui,
            &crate::i18n::fmt(
                "Agreement so far: {p}% of {n}",
                &[("p", &format!("{:.0}", 100.0 * agree as f64 / done as f64)), ("n", &done.to_string())],
            ),
        );
        if has_map && big(ui, tl!("Accuracy Report"), false, true) {
            let p = json!({"layer": class_map, "reference": VALIDATION, "classField": "ref_class"});
            if let Some(v) = crate::phonelabs::run(app, gps_log, "raster.accuracy", p) {
                let line = crate::i18n::fmt(
                    "Overall accuracy {oa}%, kappa {k}",
                    &[
                        ("oa", &format!("{:.1}", v["overall"].as_f64().unwrap_or(0.0) * 100.0)),
                        ("k", &format!("{:.3}", v["kappa"].as_f64().unwrap_or(0.0))),
                    ],
                );
                app.ui.phone.gps.log.push((true, line));
                app.ui.phone.gps.accuracy = Some(v);
            }
        }
        if let Some(v) = app.ui.phone.gps.accuracy.clone() {
            let pct = |k: &str| format!("{:.1}%", v[k].as_f64().unwrap_or(0.0) * 100.0);
            egui::Grid::new("gps_accuracy").striped(true).num_columns(2).show(ui, |ui| {
                for (l, val) in accuracy_figures(&v, &pct) {
                    ui.label(RichText::new(l).size(11.0));
                    ui.label(RichText::new(val).size(11.0).strong());
                    ui.end_row();
                }
            });
            note(
                ui,
                tl!(
                    "Area-adjusted (Olofsson et al. 2014): each class's area corrected for the map's errors, with its 95% confidence interval, as UN-REDD and FAO ask."
                ),
            );
        }
        if let Some(v) = app.ui.phone.gps.accuracy.clone()
            && crate::phonereport::button(ui)
        {
            let pct = |k: &str| format!("{:.1}%", v[k].as_f64().unwrap_or(0.0) * 100.0);
            let figures = accuracy_figures(&v, &pct);
            let item = crate::phonereport::Item {
                lab: "GPS".into(),
                title: tl!("Accuracy of the class map, checked in the field").to_string(),
                figures,
                ..Default::default()
            };
            let said = crate::phonereport::add(app, item);
            app.ui.phone.gps.log.push(match said {
                Ok(s) => (true, s),
                Err(e) => (false, e),
            });
        }
    }
}

/// Distance and direction from `from` to `to`: metres or km, the compass bearing, and an arrow
/// (north up, as the map is).
fn direction(ui: &mut Ui, from: (f64, f64), to: (f64, f64)) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (d, az, _) = rustgis_engine::geom::wgs84_inverse(Coord::new(from.0, from.1), Coord::new(to.0, to.1));
    if !d.is_finite() {
        return;
    }
    let az = (az + 360.0) % 360.0;
    let dist = if d >= 1000.0 { format!("{:.2} km", d / 1000.0) } else { format!("{d:.0} m") };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), egui::Sense::hover());
        let c = r.center();
        ui.painter().circle_stroke(c, 26.0, egui::Stroke::new(1.5, t.border));
        ui.painter().text(egui::pos2(c.x, r.top() + 2.0), egui::Align2::CENTER_TOP, "N", egui::FontId::proportional(10.0), t.text_dim);
        let a = (az as f32).to_radians();
        let dir = Vec2::new(a.sin(), -a.cos());
        let tip = c + dir * 22.0;
        let tail = c - dir * 14.0;
        let side = Vec2::new(-dir.y, dir.x) * 7.0;
        ui.painter().line_segment([tail, tip], egui::Stroke::new(3.0, t.accent));
        ui.painter().add(egui::Shape::convex_polygon(
            vec![tip, tip - dir * 10.0 + side, tip - dir * 10.0 - side],
            t.accent,
            egui::Stroke::NONE,
        ));
        ui.vertical(|ui| {
            let arrived = d < 10.0;
            let head = if arrived { tl!("You are there").to_string() } else { dist };
            ui.label(RichText::new(head).size(16.0).strong().color(if arrived { t.green } else { t.text }));
            ui.label(
                RichText::new(crate::i18n::fmt("Bearing {deg}° ({dir})", &[("deg", &format!("{az:.0}")), ("dir", compass(az))])).size(11.5),
            );
        });
    });
}

/// The compass point of a bearing.
pub(crate) fn compass(az: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    POINTS[(((az % 360.0 + 360.0) % 360.0 + 22.5) / 45.0) as usize % 8]
}

/// "lat, lon" in degrees (either order of N/S/E/W letters aside), or a UTM or MGRS reference.
pub(crate) fn parse_place(text: &str) -> Option<(f64, f64)> {
    let t = text.trim();
    let nums: Vec<f64> =
        t.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    if nums.len() == 2 && t.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).count() == 2 {
        let (lat, lon) = (nums[0], nums[1]);
        if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
            return Some((lon, lat));
        }
    }
    if let Ok(c) = rustgis_engine::geom::utm::parse_utm(t) {
        return Some((c.x, c.y));
    }
    if let Ok(c) = rustgis_engine::geom::utm::parse_mgrs(t).and_then(|m| m.centre()) {
        return Some((c.x, c.y));
    }
    None
}

fn goto(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        tl!(
            "Type a place's coordinates (latitude, longitude, as 11.5564, 104.9282; or UTM, or MGRS), or move the map so the cross is on it."
        ),
    );
    let st = &mut app.ui.phone.gps;
    ui.add(egui::TextEdit::singleline(&mut st.goto_text).desired_width(ui.available_width().min(360.0)).hint_text("11.5564, 104.9282"));
    ui.horizontal_wrapped(|ui| {
        let s = Vec2::new(TALL * 3.2, TALL - 4.0);
        let parsed = parse_place(&app.ui.phone.gps.goto_text);
        if ui.add_enabled(parsed.is_some(), egui::Button::new(tl!("Go to These Coordinates")).min_size(s)).clicked()
            && let Some((x, y)) = parsed
        {
            app.ui.phone.gps.target = Some((x, y, app.ui.phone.gps.goto_text.trim().to_string()));
            zoom_to(app, x, y, 0.004);
        }
        if ui.add(egui::Button::new(tl!("Target at the Cross")).min_size(s)).clicked()
            && let Some((x, y)) = cross(app)
        {
            app.ui.phone.gps.target = Some((x, y, format!("{y:.6}, {x:.6}")));
        }
    });
    if !app.ui.phone.gps.goto_text.trim().is_empty() && parse_place(&app.ui.phone.gps.goto_text).is_none() {
        note(ui, tl!("Not coordinates KHGIS can read."));
    }
    let Some((x, y, label)) = app.ui.phone.gps.target.clone() else { return };
    heading(ui, &crate::i18n::fmt("Target: {place}", &[("place", &label)]));
    match here(app) {
        Some((hx, hy, _)) => direction(ui, (hx, hy), (x, y)),
        None => note(ui, tl!("Start GPS to see how far it is and which way to go.")),
    }
    ui.horizontal_wrapped(|ui| {
        let s = Vec2::new(TALL * 3.0, TALL - 6.0);
        if ui.add(egui::Button::new(tl!("Show on Map")).min_size(s)).clicked() {
            zoom_to(app, x, y, 0.004);
        }
        if ui.add(egui::Button::new(tl!("Directions (Google Maps)")).min_size(s)).clicked() {
            app.ui.open_url = Some(format!("https://www.google.com/maps/dir/?api=1&destination={y:.6},{x:.6}"));
        }
        if ui.add(egui::Button::new(tl!("Clear Target")).min_size(s)).clicked() {
            app.ui.phone.gps.target = None;
        }
    });
}

fn save(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("Saved to the phone's downloads. GeoJSON and KML keep the photos inside; KML opens in Google Earth; CSV opens in Excel."));
    let mut names: Vec<String> =
        LAYERS.iter().map(|(_, en, km)| if crate::khdata::khmer() { km.to_string() } else { en.to_string() }).collect();
    names.push(VALIDATION.into());
    for name in names {
        let Some(n) = app.session.map().layer_by_name(&name).map(|l| l.dataset.features.len()) else { continue };
        heading(ui, &format!("{name} ({n})"));
        let formats = [("geojson", "GeoJSON"), ("kml", "KML"), ("csv", "CSV"), ("shp", "Shapefile (zip)")];
        if let Some(f) = chips(ui, &formats, "", false) {
            crate::phonelabs::run(app, gps_log, "ui.exportLayer", json!({"layer": name, "format": f}));
        }
    }
    crate::phonelabs::save_common(app, ui);
}

/// An accuracy report's figures: overall, kappa, area-adjusted overall, and for each class its
/// user's and producer's accuracy and its area-adjusted estimate with the 95% interval.
fn accuracy_figures(v: &Value, pct: &dyn Fn(&str) -> String) -> Vec<(String, String)> {
    let mut out = vec![
        (tl!("Overall accuracy").to_string(), pct("overall")),
        (tl!("Kappa").to_string(), format!("{:.3}", v["kappa"].as_f64().unwrap_or(0.0))),
        (tl!("Area-adjusted overall accuracy").to_string(), pct("weightedOverall")),
        (tl!("Field points").to_string(), v["samples"].to_string()),
    ];
    let at = |k: &str, i: usize| v[k].get(i).and_then(Value::as_f64).unwrap_or(0.0);
    for (i, c) in v["classes"].as_array().into_iter().flatten().enumerate() {
        let name = c.as_str().unwrap_or_default();
        out.push((
            name.to_string(),
            crate::i18n::fmt(
                "user's {u}%, producer's {p}%, {ha} ± {ci} ha",
                &[
                    ("u", &format!("{:.0}", at("users", i) * 100.0)),
                    ("p", &format!("{:.0}", at("producers", i) * 100.0)),
                    ("ha", &format!("{:.0}", at("estimatedHectares", i))),
                    ("ci", &format!("{:.0}", at("ci95Hectares", i))),
                ],
            ),
        ));
    }
    out
}

/// Measure on the map, by tapping: an area (its corners) or a distance (its points), shown as it
/// grows, in m², hectares, km² and the perimeter, or metres and kilometres; kept as a feature of
/// the GPS lab's areas or lines.
fn measure(app: &mut RustGisApp, ui: &mut Ui) {
    let tool = app.session.tool;
    let (area_on, line_on) = (tool == rustgis_engine::Tool::MeasureArea, tool == rustgis_engine::Tool::Measure);
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new(tl!("Area")).selected(area_on)).clicked() {
            let _ = app.run("tool.set", json!({"tool": "measureArea"}));
        }
        if ui.add(egui::Button::new(tl!("Distance")).selected(line_on)).clicked() {
            let _ = app.run("tool.set", json!({"tool": "measure"}));
        }
        if (area_on || line_on) && ui.button(tl!("Stop")).clicked() {
            let _ = app.run("tool.set", json!({"tool": "explore"}));
        }
        // Corners snap to features' corners and edges (other kept areas, the GIS layers).
        let snap = app.session.map().editing.snapping.enabled;
        if ui.add(egui::Button::new(tl!("🧲 Snap")).selected(snap)).clicked() {
            let _ = app.run("edit.snapping", json!({"on": !snap, "vertex": true, "edge": true, "end": true}));
        }
    });
    // A measurement finished and left by a new tap is filed in the table.
    for (shape, area) in app.map.take_measurements() {
        let pts: Vec<[f64; 2]> = shape.iter().map(|c| [c.x, c.y]).collect();
        save_measurement(app, &pts, area, None);
    }
    if !area_on && !line_on {
        kept_table(app, ui);
        note(ui, tl!("Tap Area or Distance, then tap points on the map: the figures show here as you go."));
        return;
    }
    let editing = app.ui.phone.gps.editing.clone();
    if let Some((layer, row)) = &editing {
        note(ui, &crate::i18n::fmt("Changing the corners of {layer}, row {row}.", &[("layer", layer), ("row", &(row + 1).to_string())]));
    }
    let pts: Vec<[f64; 2]> = app.map.sketch_points().0.iter().map(|c| [c.x, c.y]).collect();
    let mut rows: Vec<(String, String)> = vec![(tl!("Points").to_string(), pts.len().to_string())];
    if area_on && pts.len() >= 3 {
        let (perimeter, area) = crate::rslab::ring_measure(&pts);
        let area = area.abs();
        rows.extend([
            (tl!("Area").to_string(), format!("{} m²", thousands(area))),
            (tl!("Hectares").to_string(), format!("{:.4} ha", area / 1e4)),
            (tl!("Square kilometres").to_string(), format!("{:.4} km²", area / 1e6)),
            (tl!("Acres").to_string(), format!("{:.3} ac", area / 4_046.856_422_4)),
            (tl!("As on a land title").to_string(), land_title_area(area)),
            (tl!("Perimeter").to_string(), format!("{} m", thousands(perimeter))),
        ]);
    } else if line_on && pts.len() >= 2 {
        let coords: Vec<Coord> = pts.iter().map(|p| Coord::new(p[0], p[1])).collect();
        let m = rustgis_engine::geom::wgs84_length_m(&coords);
        rows.extend([
            (tl!("Length").to_string(), format!("{} m", thousands(m))),
            (tl!("Kilometres").to_string(), format!("{:.3} km", m / 1000.0)),
        ]);
    }
    if let Some(last) = pts.last() {
        rows.push((tl!("Last point").to_string(), place_text(last[0], last[1])));
    }
    egui::Grid::new("gps_measure_grid").striped(true).num_columns(2).show(ui, |ui| {
        for (l, v) in &rows {
            ui.label(RichText::new(l).size(11.0));
            ui.label(RichText::new(v).size(11.5).strong());
            ui.end_row();
        }
    });
    coordinates(app, ui, &pts, area_on);
    note(
        ui,
        tl!(
            "Drag a corner to move it (the map zooms in while it moves); tap a hollow dot between two corners to add one there. After Finish, a new tap starts another measurement and the last one stays on the map."
        ),
    );
    let enough = if area_on { pts.len() >= 3 } else { pts.len() >= 2 };
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!pts.is_empty(), egui::Button::new(tl!("Undo Last Point"))).clicked() {
            app.map.undo_sketch_point();
        }
        // A corner where the phone is, for walking a field's edge.
        if let Some((lon, lat, _)) = here(app)
            && ui.button(tl!("Add My Position")).clicked()
        {
            app.map.push_sketch_point(Coord::new(lon, lat), area_on);
        }
        let kept = app.map.measurements().len();
        if kept > 0 && ui.button(crate::i18n::fmt("Clear Kept Measurements ({n})", &[("n", &kept.to_string())])).clicked() {
            app.map.clear_measurements();
        }
        if area_on && ui.add_enabled(enough, egui::Button::new(tl!("Use as the Study Area"))).clicked() {
            app.ui.rslab.polygon = pts.clone();
            app.ui.rslab.area_kind = 5;
            app.ui.phone.gps.log.push((true, tl!("The polygon is the study area of every lab now.").to_string()));
        }
    });
    let keep = match (&editing, area_on) {
        (Some(_), _) => tl!("Save the Corners"),
        (None, true) => tl!("Keep as an Area"),
        (None, false) => tl!("Keep as a Line"),
    };
    ui.horizontal_wrapped(|ui| {
        if big(ui, keep, true, enough) && save_measurement(app, &pts, area_on, editing.clone()) {
            app.ui.phone.gps.editing = None;
            app.map.cancel_sketch();
        }
        if editing.is_some() && big(ui, tl!("Cancel"), false, true) {
            app.ui.phone.gps.editing = None;
            app.map.cancel_sketch();
        }
    });
    kept_table(app, ui);
}

/// The kept measurements' attribute table (the GIS lab's own: sort, edit, add fields, calculate,
/// select, send as CSV), a kept one's corners opened to change, and the table added to the
/// report.
fn kept_table(app: &mut RustGisApp, ui: &mut Ui) {
    // A photo taken for a kept row goes into that row.
    if app.ui.phone.gps.photo_row.is_some() && app.ui.phone.gps.photo.is_some() {
        let (layer, row) = app.ui.phone.gps.photo_row.take().unwrap_or_default();
        let photo = app.ui.phone.gps.photo.take();
        if crate::phonelabs::run(app, gps_log, "edit.setValue", json!({"layer": layer, "row": row, "field": "photo", "value": photo}))
            .is_some()
        {
            app.ui.phone.gps.log.push((true, crate::i18n::fmt("Photo kept with row {row}.", &[("row", &(row + 1).to_string())])));
        }
    }
    egui::CollapsingHeader::new(RichText::new(tl!("Table of Kept Measurements")).size(11.0).strong())
        .id_salt("gps_measure_table")
        .show(ui, |ui| {
            let lines = app.ui.phone.gps.table_lines;
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(tl!("Areas")).selected(!lines)).clicked() {
                    app.ui.phone.gps.table_lines = false;
                }
                if ui.add(egui::Button::new(tl!("Lines")).selected(lines)).clicked() {
                    app.ui.phone.gps.table_lines = true;
                }
            });
            let kind = if lines { 1 } else { 2 };
            let (_, en, km) = LAYERS[kind];
            let Some(layer) = [en, km].into_iter().find(|n| app.session.map().layer_by_name(n).is_some()) else {
                note(ui, tl!("Nothing kept yet: measure, then Keep, or tap the map again after Finish."));
                return;
            };
            note(ui, tl!("Tap a row to select it on the map; tap a heading to sort. Add fields (owner, land use, plot number…) under Edit the Table."));
            crate::phonegis::layer_table(app, ui, layer);
            let picked: Vec<usize> = app.session.map().layer_by_name(layer).map(|l| l.selection.clone()).unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                if let [row] = picked[..]
                    && ui.button(crate::i18n::fmt("✎ Change the Corners of Row {row}", &[("row", &(row + 1).to_string())])).clicked()
                {
                    edit_kept(app, layer, row);
                }
                if let [row] = picked[..] {
                    let can = app.services.pick_photo.is_some() && app.ui.phone.gps.photo_pending.is_none();
                    if ui.add_enabled(can, egui::Button::new(crate::i18n::fmt("📷 Photo for Row {row}", &[("row", &(row + 1).to_string())]))).clicked()
                        && let Some(pick) = &app.services.pick_photo
                    {
                        let slot: Slot<Result<String, String>> = Default::default();
                        pick(slot.clone());
                        app.ui.phone.gps.photo_pending = Some(slot);
                        app.ui.phone.gps.photo_row = Some((layer.to_string(), row));
                    }
                    if !lines && ui.button(crate::i18n::fmt("🗎 Plot Sheet of Row {row} (PDF)", &[("row", &(row + 1).to_string())])).clicked() {
                        let said = plot_sheet(app, layer, row);
                        app.ui.phone.gps.log.push(match said {
                            Ok(s) => (true, s),
                            Err(e) => (false, e),
                        });
                    }
                }
                if ui.button(tl!("🗺 Add to Map Layout")).clicked() {
                    let said = to_layout(app, layer, lines);
                    app.ui.phone.gps.log.push(match said {
                        Ok(s) => (true, s),
                        Err(e) => (false, e),
                    });
                }
                if ui.button(tl!("Send as KML")).clicked() {
                    share_kml(app, layer);
                }
                if crate::phonereport::button(ui) {
                    let said = report_table(app, layer, lines);
                    app.ui.phone.gps.log.push(match said {
                        Ok(s) => (true, s),
                        Err(e) => (false, e),
                    });
                }
            });
        });
}

/// Every kept area's and line's sides as lines with their lengths (GeoJSON), so the lengths print
/// in a layout too (the map draws them over the shapes; a layout prints layers).
fn sides_geojson(app: &RustGisApp) -> Option<String> {
    let mut features = Vec::new();
    for name in measured_layer_names() {
        let Some(l) = app.session.map().layer_by_name(name).filter(|l| l.visible) else { continue };
        let ds = &l.dataset;
        for r in 0..ds.features.len() {
            let (pts, closed) = match l.lonlat_cache().get(r).and_then(Option::as_ref).or(ds.features.geometry(r)) {
                Some(rustgis_engine::data::Geometry::Polygon(p)) => {
                    let mut ring = p.first().and_then(|p| p.first()).cloned().unwrap_or_default();
                    if ring.len() > 1 && ring.first() == ring.last() {
                        ring.pop();
                    }
                    (ring, true)
                }
                Some(rustgis_engine::data::Geometry::Line(parts)) => (parts.first().cloned().unwrap_or_default(), false),
                _ => continue,
            };
            let n = pts.len();
            let count = if closed && n >= 3 { n } else { n.saturating_sub(1) };
            for k in 0..count {
                let (a, b) = (pts[k], pts[(k + 1) % n]);
                let m = rustgis_engine::geom::wgs84_length_m(&[a, b]);
                features.push(json!({
                    "type": "Feature",
                    "properties": {"length_m": (m * 100.0).round() / 100.0, "length_text": crate::measure_units::distance(m, false)},
                    "geometry": {"type": "LineString", "coordinates": [[a.x, a.y], [b.x, b.y]]},
                }));
            }
        }
    }
    (!features.is_empty()).then(|| json!({"type": "FeatureCollection", "features": features}).to_string())
}

/// The kept measurements put on the Map Layout page (the one of GIS 7 Layout, RS and GEE's
/// Layout): the map zoomed to them, their sides' lengths as a layer that prints, a title naming
/// where they are, the layout made, and their table on the map's lower-left corner. The GIS lab's
/// Layout step opens, to change the texts, paper and style.
fn to_layout(app: &mut RustGisApp, layer: &str, lines: bool) -> Result<String, String> {
    // The sides' lengths, as a layer drawn without lines (the shapes' edges show), labelled along.
    let sides = tl!("Side lengths").to_string();
    if app.session.map().layer_by_name(&sides).is_some() {
        let _ = app.run("layer.remove", json!({"layer": sides}));
    }
    if let Some(text) = sides_geojson(app) {
        app.run("layer.addDataText", json!({"fileName": "sides.geojson", "text": text, "name": sides}))?;
        let _ = app.run("layer.color", json!({"layer": sides, "color": "#FFFFFF00"}));
        let _ = app.run("labels.field", json!({"layer": sides, "field": "length_text"}));
        let _ = app.run("labels.enable", json!({"layer": sides, "on": true}));
        let _ = app.run("labels.placement", json!({"layer": sides, "position": "parallel"}));
    }
    app.run("layer.zoomTo", json!({"layer": layer}))?;
    // A title naming what and where, unless one was typed.
    let what = if lines { tl!("Measured lines") } else { tl!("Measured land plots") };
    let title = kept_title(app, lines);
    let c = &mut app.ui.phone.carto;
    if c.title.trim().is_empty() || c.title == c.suggested {
        c.title = title.clone();
        c.suggested = title;
    }
    crate::phonelabs::make_layout_in(app, crate::phonelabs::LayoutLab::Gps);
    let li = app.session.active_layout.ok_or_else(|| tl!("The map layout could not be made.").to_string())?;
    // Their table, on the map's lower-left corner, on white.
    let frame = app.session.project.layouts.get(li).and_then(|l| {
        l.elements
            .iter()
            .find(|e| matches!(e.kind, rustgis_engine::map::layout::ElementKind::MapFrame { .. }))
            .map(|e| (e.id, e.x, e.y, e.w, e.h))
    });
    let layout_name = app.session.project.layouts.get(li).map(|l| l.name.clone()).unwrap_or_default();
    if let Some((frame, x, y, w, h)) = frame {
        let l = app.session.map().layer_by_name(layer).ok_or("no kept measurements")?;
        let ds = &l.dataset;
        let get = |r: usize, f: &str| {
            ds.fields
                .iter()
                .position(|x| x.name == f)
                .map(|k| ds.value(r, k))
                .filter(|v| !v.is_null())
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        let head: Vec<&str> = if lines {
            vec![tl!("No."), tl!("Name"), tl!("Length (m)")]
        } else {
            vec![tl!("No."), tl!("Name"), tl!("Owner"), tl!("Area (m²)"), tl!("As on a land title")]
        };
        let rows: Vec<Vec<String>> = (0..ds.features.len())
            .map(|r| {
                let mut row = vec![(r + 1).to_string(), get(r, "name")];
                if lines {
                    row.push(get(r, "length_m"));
                } else {
                    row.extend([get(r, "owner"), get(r, "area_m2"), get(r, "land_title")]);
                }
                row
            })
            .collect();
        let tname = format!("{} {}", what, tl!("table"));
        crate::rstools::add_table(app, &tname, crate::rstools::csv(&head, &rows), (104.92, 11.56))?;
        let shown = rows.len().clamp(1, 15);
        let th = ((shown + 1) as f64 * 4.5).min(h * 0.6);
        let tw = (w * 0.6).min(115.0);
        let r = app.run(
            "layout.addElement",
            json!({"layout": layout_name, "kind": "table", "frame": frame, "layer": tname, "fields": head, "rows": shown, "textSize": 7,
                   "x": x + 3.0, "y": y + h - th - 3.0, "w": tw, "h": th}),
        )?;
        if let Some(id) = r["element"].as_u64() {
            let _ = app.run("layout.update", json!({"layout": layout_name, "element": id, "background": {"padding": 1.5}}));
        }
    }
    // This lab's Layout step, to change it (each lab keeps its own project, so its own layout).
    app.ui.phone.gps.step = 4;
    Ok(crate::i18n::fmt("Added to the map layout {name}: it shows in place of the map; change it in 5 Layout.", &[("name", &layout_name)]))
}

/// The title of a map of the kept areas (or lines): what, and where (the communes, districts and
/// provinces filled in round them).
pub(crate) fn kept_title(app: &RustGisApp, lines: bool) -> String {
    let (_, en, km) = LAYERS[if lines { 1 } else { 2 }];
    let place = [en, km]
        .into_iter()
        .find_map(|n| app.session.map().layer_by_name(n))
        .map(|l| {
            let ds = &l.dataset;
            let field = |f: &str| {
                ds.fields
                    .iter()
                    .position(|x| x.name == f)
                    .and_then(|k| (0..ds.features.len()).map(|r| ds.value(r, k)).find(|v| !v.is_null() && !v.to_string().trim().is_empty()))
                    .map(|v| v.to_string())
            };
            ["commune", "district", "province"].iter().filter_map(|f| field(f)).collect::<Vec<_>>().join(", ")
        })
        .unwrap_or_default();
    let what = if lines { tl!("Measured lines") } else { tl!("Measured land plots") };
    if place.is_empty() { what.to_string() } else { format!("{what}, {place}") }
}

/// The kept lines or areas as KML (Google Earth, Google My Maps, Avenza Maps, Locus and most GPS
/// apps open it), through the phone's share sheet, or downloaded.
fn share_kml(app: &mut RustGisApp, layer: &str) {
    let Some(l) = app.session.map().layer_by_name(layer) else { return };
    let ds = &l.dataset;
    let name = ds.fields.iter().position(|f| f.name == "name");
    match rustgis_engine::data::interop::to_kml(ds, name) {
        Ok(text) => {
            let file = format!("{}.kml", rustgis_engine::qgispkg::title_file(layer));
            let bytes = std::sync::Arc::new(text.into_bytes());
            let shared = matches!(app.services.share_file.as_ref().map(|s| s(&file, bytes.clone())), Some(Ok(())));
            if !shared {
                app.download_bytes(&file, (*bytes).clone());
            }
        }
        Err(e) => app.ui.phone.gps.log.push((false, e.to_string())),
    }
}

/// One A4 sheet for a kept area, as a land plot's plan: its map with a north arrow and scale bar,
/// where it is, its owner, its size (m², ha, as on a land title) and perimeter, its corners' UTM
/// coordinates and its sides' lengths and bearings; a layout (to change in Map Layout) sent as a
/// PDF.
fn plot_sheet(app: &mut RustGisApp, layer: &str, row: usize) -> Result<String, String> {
    let (ring, get) = {
        let l = app.session.map().layer_by_name(layer).ok_or("no kept areas")?;
        let ds = &l.dataset;
        let ring = match l.lonlat_cache().get(row).and_then(Option::as_ref).or(ds.features.geometry(row)) {
            Some(rustgis_engine::data::Geometry::Polygon(p)) => p.first().and_then(|p| p.first()).cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        let get: std::collections::HashMap<String, String> = ds
            .fields
            .iter()
            .enumerate()
            .map(|(k, f)| {
                (f.name.to_lowercase(), Some(ds.value(row, k)).filter(|v| !v.is_null()).map(|v| v.to_string()).unwrap_or_default())
            })
            .collect();
        (ring, get)
    };
    let mut pts: Vec<[f64; 2]> = ring.iter().map(|c| [c.x, c.y]).collect();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 {
        return Err(tl!("That row has no area to draw.").to_string());
    }
    let field = |k: &str| get.get(k).cloned().unwrap_or_default();
    let name = Some(field("name"))
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| crate::i18n::fmt("Plot {row}", &[("row", &(row + 1).to_string())]));
    let r = app.run(
        "layout.new",
        json!({"name": format!("{} {}", tl!("Plot sheet"), name), "page": "a4", "orientation": "portrait", "template": "blank"}),
    )?;
    let li = r["layout"].as_u64().ok_or("no layout")? as usize;
    let layout = r["name"].as_str().unwrap_or_default().to_string();
    let el = |app: &mut RustGisApp, mut p: Value| {
        p["layout"] = json!(layout);
        app.run("layout.addElement", p).map(|_| ())
    };
    el(app, json!({"kind": "text", "text": name, "size": 18, "bold": true, "wrap": true, "x": 15, "y": 12, "w": 180, "h": 10}))?;
    let place: Vec<String> = ["commune", "district", "province"].iter().map(|k| field(k)).filter(|t| !t.is_empty()).collect();
    let mut sub = place.join(", ");
    if !field("owner").is_empty() {
        sub = format!("{}: {}\n{sub}", tl!("Owner"), field("owner"));
    }
    el(app, json!({"kind": "text", "text": sub, "size": 10, "wrap": true, "x": 15, "y": 23, "w": 180, "h": 10}))?;
    // The map: the plot filling the frame, with the north arrow and scale bar.
    let f = app.run("layout.addFrame", json!({"layout": layout, "x": 15, "y": 35, "w": 180, "h": 120}))?;
    let frame = f["element"].as_u64().ok_or("no map frame")?;
    let _ = app.run("select.rows", json!({"layer": layer, "rows": [row]}));
    app.run("layout.frameZoom", json!({"layout": layout, "element": frame, "to": "selection"}))?;
    let _ = app.run("select.clear", Value::Null);
    el(app, json!({"kind": "northArrow", "x": 180, "y": 38, "w": 12, "h": 16}))?;
    el(app, json!({"kind": "scaleBar", "x": 18, "y": 145, "w": 60, "h": 8}))?;
    // Its size.
    let figures = [
        (tl!("Area"), format!("{} m²", field("area_m2"))),
        (tl!("Hectares"), format!("{} ha", field("area_ha"))),
        (tl!("As on a land title"), field("land_title")),
        (tl!("Perimeter"), format!("{} m", field("perimeter_m"))),
    ];
    let text = figures.iter().map(|(l, v)| format!("{l}: {v}")).collect::<Vec<_>>().join("\n");
    el(app, json!({"kind": "text", "text": text, "size": 10, "wrap": true, "x": 15, "y": 158, "w": 180, "h": 22}))?;
    // Its corners (UTM, as on a survey plan) and sides.
    let corners: Vec<Vec<String>> = pts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let u = rustgis_engine::geom::to_utm(Coord::new(p[0], p[1]));
            vec![
                (i + 1).to_string(),
                u.as_ref().map(|u| format!("{}{}", u.zone, u.band)).unwrap_or_default(),
                u.as_ref().map(|u| format!("{:.2}", u.easting)).unwrap_or_default(),
                u.as_ref().map(|u| format!("{:.2}", u.northing)).unwrap_or_default(),
            ]
        })
        .collect();
    let n = pts.len();
    let sides: Vec<Vec<String>> = (0..n)
        .map(|k| {
            let (a, b) = (pts[k], pts[(k + 1) % n]);
            let m = rustgis_engine::geom::wgs84_length_m(&[Coord::new(a[0], a[1]), Coord::new(b[0], b[1])]);
            vec![format!("{}-{}", k + 1, (k + 1) % n + 1), format!("{m:.2}"), format!("{:.1}", bearing(a, b))]
        })
        .collect();
    let corner_head = [tl!("Corner"), tl!("Zone"), "E", "N"];
    let side_head = [tl!("Side"), tl!("Length (m)"), tl!("Bearing (°)")];
    let shown = n.min(30);
    let h = ((shown + 1) as f64 * 5.0).min(100.0);
    for (tname, head, rows, x, w) in [
        (format!("{name} {}", tl!("corners")), &corner_head[..], &corners, 15.0, 100.0),
        (format!("{name} {}", tl!("sides")), &side_head[..], &sides, 120.0, 75.0),
    ] {
        crate::rstools::add_table(app, &tname, crate::rstools::csv(head, rows), (pts[0][0], pts[0][1]))?;
        el(
            app,
            json!({"kind": "table", "frame": frame, "layer": tname, "fields": head, "rows": shown, "textSize": 8, "x": x, "y": 183, "w": w, "h": h}),
        )?;
    }
    el(
        app,
        json!({"kind": "text", "text": format!("{}: {}   KHGIS", tl!("Made"), now_text()), "size": 7, "x": 15, "y": 285, "w": 180, "h": 4}),
    )?;
    // Sent as a PDF.
    let pdf = rustgis_engine::cmd::layout::layout_bytes(&mut app.session, li, true, 200.0, false)?;
    let file = format!("{}.pdf", rustgis_engine::qgispkg::title_file(&layout));
    let bytes = std::sync::Arc::new(pdf);
    if !matches!(app.services.share_file.as_ref().map(|s| s(&file, bytes.clone())), Some(Ok(()))) {
        app.download_bytes(&file, (*bytes).clone());
    }
    Ok(crate::i18n::fmt("Plot sheet made: {name}. It is also in Map Layout, to change.", &[("name", &layout)]))
}

/// The kept measurements as a table in the report: each one's name, owner and size.
fn report_table(app: &mut RustGisApp, layer: &str, lines: bool) -> Result<String, String> {
    let l = app.session.map().layer_by_name(layer).ok_or("no kept measurements")?;
    let ds = &l.dataset;
    let get = |r: usize, f: &str| {
        ds.fields
            .iter()
            .position(|x| x.name.eq_ignore_ascii_case(f))
            .map(|k| ds.value(r, k))
            .filter(|v| !v.is_null())
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    let header: Vec<String> = if lines {
        [tl!("No."), tl!("Name"), tl!("Length (m)")].map(str::to_string).to_vec()
    } else {
        [tl!("No."), tl!("Name"), tl!("Owner"), tl!("Area (m²)"), tl!("Area (ha)"), tl!("As on a land title"), tl!("Perimeter (m)")]
            .map(str::to_string)
            .to_vec()
    };
    let rows: Vec<Vec<String>> = (0..ds.features.len())
        .map(|r| {
            let mut row = vec![(r + 1).to_string(), get(r, "name")];
            if lines {
                row.push(get(r, "length_m"));
            } else {
                row.extend([get(r, "owner"), get(r, "area_m2"), get(r, "area_ha"), get(r, "land_title"), get(r, "perimeter_m")]);
            }
            row
        })
        .collect();
    if rows.is_empty() {
        return Err(tl!("Nothing kept yet: measure, then Keep, or tap the map again after Finish.").to_string());
    }
    let mut figures = vec![(tl!("Count").to_string(), rows.len().to_string())];
    let total = |f: &str| (0..ds.features.len()).filter_map(|r| get(r, f).parse::<f64>().ok()).sum::<f64>();
    if lines {
        figures.push((tl!("Total length").to_string(), format!("{} m", thousands(total("length_m")))));
    } else {
        let m2 = total("area_m2");
        figures.push((tl!("Total area").to_string(), format!("{} m² ({:.4} ha)", thousands(m2), m2 / 1e4)));
    }
    // The map with the measurements, as the result's picture.
    let (picture, size) = crate::phonereport::picture(app).map_or((None, (0, 0)), |(p, s)| (Some(p), s));
    let title = if lines { tl!("Measured lines") } else { tl!("Measured areas") }.to_string();
    let item =
        crate::phonereport::Item { lab: "GPS".into(), title, picture, size, figures, table: Some((header, rows)), ..Default::default() };
    crate::phonereport::add(app, item)
}

/// A measurement's points, each one's coordinates typed in to move it (UTM, as Cambodia's land
/// documents give them, or latitude and longitude), and a point added by its coordinates.
fn coordinates(app: &mut RustGisApp, ui: &mut Ui, pts: &[[f64; 2]], area: bool) {
    egui::CollapsingHeader::new(RichText::new(tl!("Every point's coordinates")).size(11.0)).id_salt("gps_measure_points").show(ui, |ui| {
        ui.horizontal(|ui| {
            for (i, l) in [tl!("UTM"), tl!("Latitude, Longitude"), tl!("Both")].into_iter().enumerate() {
                if ui.add(egui::Button::new(l).selected(app.ui.phone.gps.coord_mode == i)).clicked() {
                    app.ui.phone.gps.coord_mode = i;
                }
            }
        });
        let mode = app.ui.phone.gps.coord_mode;
        let (utm, dd) = (mode != 1, mode != 0);
        egui::Grid::new("gps_measure_coords").striped(true).num_columns(1 + 2 * (utm as usize + dd as usize)).show(ui, |ui| {
            for (i, p) in pts.iter().enumerate() {
                ui.label(RichText::new(format!("{}.", i + 1)).size(11.0));
                let mut moved = None;
                if utm {
                    if let Some(u) = rustgis_engine::geom::to_utm(Coord::new(p[0], p[1])) {
                        let (mut e, mut n) = (u.easting, u.northing);
                        let ce = ui.add(egui::DragValue::new(&mut e).speed(0.5).max_decimals(2).prefix("E ")).changed();
                        let cn = ui.add(egui::DragValue::new(&mut n).speed(0.5).max_decimals(2).prefix("N ")).changed();
                        if ce || cn {
                            moved = rustgis_engine::geom::utm::from_utm(u.zone, u.band >= 'N', e, n);
                        }
                    } else {
                        ui.label("");
                        ui.label("");
                    }
                }
                if dd {
                    let (mut lat, mut lon) = (p[1], p[0]);
                    let cl = ui.add(egui::DragValue::new(&mut lat).speed(0.000_005).max_decimals(7).range(-90.0..=90.0)).changed();
                    let co = ui.add(egui::DragValue::new(&mut lon).speed(0.000_005).max_decimals(7).range(-180.0..=180.0)).changed();
                    if cl || co {
                        moved = Some(Coord::new(lon, lat));
                    }
                }
                if let Some(c) = moved {
                    app.map.set_sketch_point(i, c);
                }
                ui.end_row();
            }
        });
        // Each side: its length and bearing, as a surveyor's plan gives them.
        if pts.len() >= 2 {
            ui.label(RichText::new(tl!("Sides: length and bearing")).size(11.0).strong());
            let n = pts.len();
            let count = if area && n >= 3 { n } else { n - 1 };
            egui::Grid::new("gps_measure_sides").striped(true).num_columns(3).show(ui, |ui| {
                for k in 0..count {
                    let (a, b) = (pts[k], pts[(k + 1) % n]);
                    let m = rustgis_engine::geom::wgs84_length_m(&[Coord::new(a[0], a[1]), Coord::new(b[0], b[1])]);
                    ui.label(format!("{}–{}", k + 1, (k + 1) % n + 1));
                    ui.label(RichText::new(format!("{m:.2} m")).strong());
                    ui.label(format!("{:.1}°", bearing(a, b)));
                    ui.end_row();
                }
            });
        }
        // A point typed in: from a land title, a survey sheet or another GPS.
        ui.label(RichText::new(tl!("Add a point by its coordinates")).size(11.0).strong());
        let st = &mut app.ui.phone.gps;
        let mut add = None;
        if utm {
            ui.horizontal_wrapped(|ui| {
                ui.label(tl!("Zone"));
                for z in [47u8, 48] {
                    if ui.add(egui::Button::new(format!("{z}N")).selected(st.add_zone == z)).clicked() {
                        st.add_zone = z;
                    }
                }
                ui.add(egui::DragValue::new(&mut st.add_en[0]).speed(1.0).max_decimals(2).prefix("E "));
                ui.add(egui::DragValue::new(&mut st.add_en[1]).speed(1.0).max_decimals(2).prefix("N "));
                if ui.button(tl!("Add (UTM)")).clicked() {
                    add = Some(rustgis_engine::geom::utm::from_utm(st.add_zone, true, st.add_en[0], st.add_en[1]));
                }
            });
        }
        if dd {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::DragValue::new(&mut st.add_ll[0])
                        .speed(0.0001)
                        .max_decimals(7)
                        .range(-90.0..=90.0)
                        .prefix(format!("{} ", tl!("Lat"))),
                );
                ui.add(
                    egui::DragValue::new(&mut st.add_ll[1])
                        .speed(0.0001)
                        .max_decimals(7)
                        .range(-180.0..=180.0)
                        .prefix(format!("{} ", tl!("Lon"))),
                );
                if ui.button(tl!("Add (Lat, Lon)")).clicked() {
                    let [lat, lon] = st.add_ll;
                    add = Some((lat != 0.0 || lon != 0.0).then_some(Coord::new(lon, lat)));
                }
            });
        }
        match add {
            Some(Some(c)) => {
                app.map.push_sketch_point(c, area);
                // The map goes to the point, about 200 m across.
                let d = 0.001;
                let _ = app.run("map.zoomToExtent", json!({"extent": [c.x - d, c.y - d, c.x + d, c.y + d]}));
            }
            Some(None) => {
                app.ui.phone.gps.log.push((false, tl!("Those coordinates are not a place: check the numbers and the zone.").to_string()))
            }
            None => {}
        }
    });
}

/// The compass bearing from `a` to `b` (lon, lat), degrees from north, clockwise.
fn bearing(a: [f64; 2], b: [f64; 2]) -> f64 {
    let (la, lb) = (a[1].to_radians(), b[1].to_radians());
    let dl = (b[0] - a[0]).to_radians();
    let y = dl.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * dl.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// An area as Cambodia's land titles write it: hectares, ares (100 m²) and centiares (m²).
fn land_title_area(m2: f64) -> String {
    let m2 = m2.round().max(0.0) as u64;
    let (ha, rest) = (m2 / 10_000, m2 % 10_000);
    crate::i18n::fmt(
        "{ha} ha {a} a {ca} ca",
        &[("ha", &ha.to_string()), ("a", &(rest / 100).to_string()), ("ca", &(rest % 100).to_string())],
    )
}

/// A place as latitude and longitude and its UTM coordinates (zone 48 north for most of
/// Cambodia).
fn place_text(lon: f64, lat: f64) -> String {
    let ll = format!("{:.6}° {}, {:.6}° {}", lat.abs(), if lat >= 0.0 { "N" } else { "S" }, lon.abs(), if lon >= 0.0 { "E" } else { "W" });
    match rustgis_engine::geom::to_utm(Coord::new(lon, lat)) {
        Some(u) => format!("{ll}\nUTM {u}"),
        None => ll,
    }
}

/// A whole number with thousands separated by commas.
fn thousands(v: f64) -> String {
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

/// A survey form's question: its name, its kind, its choices (one a line) and whether it must
/// be answered.
#[derive(Clone, Debug, Default)]
pub struct Question {
    pub name: String,
    /// 0 text, 1 number, 2 one of the choices, 3 yes or no, 4 a date.
    pub kind: usize,
    pub choices: String,
    pub required: bool,
}

const QUESTION_KINDS: [&str; 5] = ["Text", "Number", "Choice", "Yes / No", "Date"];

/// A field name from a question: letters, digits and underscores.
pub(crate) fn field_name(question: &str) -> String {
    let mut out: String = question
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || ('\u{1780}'..='\u{17FF}').contains(&c) { c.to_ascii_lowercase() } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    out.truncate(40);
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "q_");
    }
    out
}

/// The survey form builder: questions of a kind each, made into a layer whose form the Capture
/// sheet shows (choices as a list, required answers marked).
fn form_builder(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        tl!(
            "A form for your survey, as KoBo or Survey123: each question a field; choices become a list to tap; required ones must be answered."
        ),
    );
    let st = &mut app.ui.phone.gps;
    let w = ui.available_width().min(360.0);
    ui.add(egui::TextEdit::singleline(&mut st.form_name).desired_width(w).hint_text(tl!("Survey name (e.g. Wells of Kandal)")));
    let kinds: Vec<(usize, &str)> = KINDS.iter().enumerate().map(|(i, k)| (i, tl!(k))).collect();
    if let Some(k) = chips(ui, &kinds, st.form_kind, false) {
        st.form_kind = k;
    }
    let mut remove = None;
    let n = st.form.len();
    for (i, q) in st.form.iter_mut().enumerate() {
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}.", i + 1)).size(12.5));
            ui.add(egui::TextEdit::singleline(&mut q.name).desired_width(w - 60.0).hint_text(tl!("Question (e.g. Water quality)")));
            if n > 1 && ui.small_button("✕").clicked() {
                remove = Some(i);
            }
        });
        let qk: Vec<(usize, &str)> = QUESTION_KINDS.iter().enumerate().map(|(i, k)| (i, tl!(k))).collect();
        if let Some(k) = chips(ui, &qk, q.kind, false) {
            q.kind = k;
        }
        if q.kind == 2 {
            ui.add(egui::TextEdit::multiline(&mut q.choices).desired_rows(3).desired_width(w).hint_text(tl!("Choices, one a line")));
        }
        ui.checkbox(&mut q.required, tl!("Must be answered"));
    }
    if let Some(i) = remove {
        st.form.remove(i);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new(tl!("＋ Question")).min_size(Vec2::new(TALL * 2.5, TALL - 8.0))).clicked() && st.form.len() < 40 {
            st.form.push(Question::default());
        }
    });
    let ready = !st.form_name.trim().is_empty() && st.form.iter().any(|q| !q.name.trim().is_empty());
    if big(ui, tl!("Make the Form and Collect"), true, ready) {
        match make_form(app) {
            Ok(name) => {
                app.ui.phone.gps.log.push((true, crate::i18n::fmt("{name} is ready: collect with its form.", &[("name", &name)])));
                app.ui.phone.open_capture = true;
            }
            Err(e) => app.ui.phone.gps.log.push((false, e)),
        }
    }
}

/// Makes the survey form's layer: its name.
fn make_form(app: &mut RustGisApp) -> Result<String, String> {
    let st = &app.ui.phone.gps;
    let template = LAYERS.get(st.form_kind).map_or("points", |l| l.0);
    let name = crate::rslab::fresh(app, st.form_name.trim());
    let questions: Vec<Question> = st.form.iter().filter(|q| !q.name.trim().is_empty()).cloned().collect();
    app.run("layer.template", json!({"template": template, "name": name}))?;
    let mut used: Vec<String> = Vec::new();
    for q in &questions {
        let mut field = field_name(&q.name);
        while used.contains(&field) {
            field.push('2');
        }
        used.push(field.clone());
        let ty = match q.kind {
            1 => "double",
            4 => "date",
            _ => "text",
        };
        app.run("edit.addField", json!({"layer": name, "name": field, "type": ty}))?;
        let coded: Vec<Value> = match q.kind {
            2 => q.choices.lines().map(str::trim).filter(|c| !c.is_empty()).take(100).map(|c| json!([c, c])).collect(),
            3 => vec![json!([tl!("Yes"), tl!("Yes")]), json!([tl!("No"), tl!("No")])],
            _ => Vec::new(),
        };
        if !coded.is_empty() {
            app.run("data.domain", json!({"layer": name, "field": field, "coded": coded}))?;
        }
        if q.required {
            let rule = json!({"layer": name, "name": format!("{field} required"), "kind": "constraint", "expression": format!("\"{field}\" IS NOT NULL")});
            app.run("data.attributeRule", rule)?;
        }
    }
    for (f, ty) in [("time", "text"), ("photo", "text")] {
        let _ = app.run("edit.addField", json!({"layer": name, "name": f, "type": ty}));
    }
    let _ = app.run("layer.select", json!({"layer": name}));
    if !app.session.map().editing.settings.enabled {
        let _ = app.run("edit.enable", json!({"on": true}));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kept area is filed with its figures and where it is, makes a plot sheet and goes out as
    /// KML.
    #[test]
    fn a_kept_area_has_its_place_and_makes_a_plot_sheet() {
        let mut app = RustGisApp::with_sample();
        // About 50 m by 50 m in Phnom Penh.
        let pts = [[104.9280, 11.5560], [104.92846, 11.5560], [104.92846, 11.55645], [104.9280, 11.55645]];
        assert!(save_measurement(&mut app, &pts, true, None), "{:?}", app.ui.phone.gps.log);
        let layer = LAYERS[2].1;
        let l = app.session.map().layer_by_name(layer).unwrap();
        let ds = &l.dataset;
        let v = |f: &str| ds.value(0, ds.fields.iter().position(|x| x.name == f).unwrap()).to_string();
        assert!(v("province").contains("Phnom Penh"), "{}", v("province"));
        let m2: f64 = v("area_m2").parse().unwrap();
        assert!((2_000.0..3_000.0).contains(&m2), "{m2}");
        assert!(v("land_title").contains("ha"));
        // Its label: its number and name over its square metres.
        let _ = app.run("edit.setValue", json!({"layer": layer, "row": 0, "field": "name", "value": "Sarath"}));
        let l = app.session.map().layer_by_name(layer).unwrap();
        if let Err(e) = rustgis_engine::data::query::parse(&shape_label(true), &l.dataset) {
            panic!("{e}: {}", shape_label(true));
        }
        let text = l.labels.default.by.text.clone().unwrap_or_else(|| panic!("a label expression: {:?}", app.ui.phone.gps.log));
        let e = rustgis_engine::data::query::parse(&text, &l.dataset).expect("it parses");
        let shown = rustgis_engine::data::query::value(&e, &l.dataset, 0, &Default::default()).to_string();
        assert!(shown.starts_with("01: Sarath\n") && shown.ends_with(" m²"), "{shown}");
        // Selected alone, its corners open to change, and save back.
        let _ = app.run("select.rows", json!({"layer": layer, "rows": [0]}));
        assert_eq!(selected_kept(&app), Some((layer.to_string(), 0)));
        assert!(edit_kept(&mut app, layer, 0));
        assert_eq!(editing(&app), Some(0));
        assert!(save_editing(&mut app), "{:?}", app.ui.phone.gps.log);
        assert_eq!(editing(&app), None);
        let layouts = app.session.project.layouts.len();
        let said = plot_sheet(&mut app, layer, 0);
        assert!(said.is_ok(), "{said:?}");
        assert_eq!(app.session.project.layouts.len(), layouts + 1);
        share_kml(&mut app, layer);
        // On the Map Layout page: the sides' lengths as a layer that prints, and the table.
        let said = to_layout(&mut app, layer, false);
        assert!(said.is_ok(), "{said:?}");
        assert!(app.session.map().layer_by_name(tl!("Side lengths")).is_some_and(|l| l.dataset.features.len() == 4));
        let li = app.session.active_layout.expect("the layout is open");
        // In this lab, whose project holds the kept areas: its Layout step, not another lab's map.
        assert_eq!((app.ui.phone.course, app.ui.phone.gps.step), (0, 4));
        assert!(
            app.session.project.layouts[li]
                .elements
                .iter()
                .any(|e| matches!(e.kind, rustgis_engine::map::layout::ElementKind::Table { .. }))
        );
        assert!((bearing([104.0, 11.0], [104.0, 11.1]) - 0.0).abs() < 1e-6);
        assert!((bearing([104.0, 11.0], [104.1, 11.0]) - 90.0).abs() < 0.1);
    }

    #[test]
    fn coordinates_read_and_written() {
        assert_eq!(dms(11.5564, true), "11°33′23.04″N");
        assert_eq!(dms(-0.5, false), "0°30′00.00″W");
        assert_eq!(parse_place("11.5564, 104.9282"), Some((104.9282, 11.5564)));
        assert_eq!(parse_place("11.5564 104.9282"), Some((104.9282, 11.5564)));
        assert!(parse_place("48P 492000 1277000").is_some());
        assert_eq!(parse_place("hello"), None);
        assert_eq!(parse_place("100, 200"), None);
        assert_eq!(compass(0.0), "N");
        assert_eq!(compass(350.0), "N");
        assert_eq!(compass(135.0), "SE");
        assert_eq!(civil(20_433), (2025, 12, 11));
    }

    #[test]
    fn averaging_positions() {
        assert!(average(&[]).is_none());
        let (x, y, n, spread) = average(&[(104.0, 11.0), (104.0002, 11.0), (104.0001, 11.0)]).unwrap();
        assert_eq!(n, 3);
        assert!((x - 104.0001).abs() < 1e-9 && (y - 11.0).abs() < 1e-12);
        assert!(spread > 5.0 && spread < 30.0, "{spread}");
        assert_eq!(elevation_in(br#"{"elevation":[12.0]}"#), Some(12.0));
        assert_eq!(elevation_in(b"oops"), None);
    }

    #[test]
    fn collecting_points_lines_and_areas() {
        let mut app = RustGisApp::with_sample();
        app.ui.phone.gps.gps = false;
        app.ui.phone.gps.name = "Well".into();
        add_point(&mut app);
        let l = app.session.map().layer_by_name("GPS Points").expect("the points layer");
        assert_eq!(l.dataset.features.len(), 1);
        let k = l.dataset.fields.iter().position(|f| f.name == "name").unwrap();
        assert_eq!(l.dataset.value(0, k).to_string(), "Well");
        assert!(app.ui.phone.gps.name.is_empty());
        for kind in [1, 2] {
            app.ui.phone.gps.kind = kind;
            app.ui.phone.gps.vertices = vec![(104.90, 11.55), (104.91, 11.55), (104.91, 11.56)];
            finish(&mut app);
            assert!(app.ui.phone.gps.vertices.is_empty(), "{:?}", app.ui.phone.gps.log);
        }
        let area = app.session.map().layer_by_name("GPS Areas").expect("the areas layer");
        let k = area.dataset.fields.iter().position(|f| f.name == "area_ha").unwrap();
        let ha = area.dataset.value(0, k).as_f64().unwrap();
        assert!(ha > 50.0 && ha < 70.0, "{ha}");
    }

    #[test]
    fn an_area_is_written_as_on_a_land_title() {
        assert_eq!(land_title_area(12_540.4), "1 ha 25 a 40 ca");
        assert!(place_text(104.92, 11.56).contains("UTM 48"));
    }

    #[test]
    fn big_numbers_are_grouped_and_a_square_is_measured() {
        assert_eq!(thousands(1234567.4), "1,234,567");
        assert_eq!(thousands(999.0), "999");
        // A square of 0.001° at the equator: about 111 m a side.
        let (p, a) = crate::rslab::ring_measure(&[[0.0, 0.0], [0.001, 0.0], [0.001, 0.001], [0.0, 0.001]]);
        assert!((a.abs() - 12_300.0).abs() < 200.0, "{a}");
        assert!((p - 444.0).abs() < 5.0, "{p}");
    }

    #[test]
    fn questions_become_field_names() {
        assert_eq!(field_name("Water quality?"), "water_quality");
        assert_eq!(field_name("  2 wells "), "q_2_wells");
        assert_eq!(field_name("គុណភាពទឹក"), "គុណភាពទឹក");
        assert_eq!(field_name("!!"), "q_");
    }

    /// A survey form becomes a layer with a field for each question, its choices a list and its
    /// required answers a rule.
    #[test]
    fn a_survey_form_makes_its_layer() {
        let mut app = RustGisApp::with_sample();
        let st = &mut app.ui.phone.gps;
        st.form_name = "Wells".into();
        st.form = vec![
            Question { name: "Water quality".into(), kind: 2, choices: "Good\nSalty\nDirty".into(), required: true },
            Question { name: "Depth (m)".into(), kind: 1, ..Default::default() },
            Question { name: "Used".into(), kind: 3, ..Default::default() },
        ];
        let name = make_form(&mut app).unwrap();
        let l = app.session.map().layer_by_name(&name).unwrap();
        let fields: Vec<&str> = l.dataset.fields.iter().map(|f| f.name.as_str()).collect();
        for f in ["water_quality", "depth_m", "used", "time", "photo"] {
            assert!(fields.contains(&f), "{f} in {fields:?}");
        }
    }
}
