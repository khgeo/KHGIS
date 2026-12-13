//! The GEE lab on a phone (KHGIS Lite), for the Applied GIS and Remote Sensing course: ready-made
//! Google Earth Engine labs run by the KHGIS GEE bridge (its `recipe` tool, `recipes.py`), so a
//! student with a phone and no Earth Engine account runs them over their study area, sees the
//! results on the map with their figures and charts, and reads the same work as Code Editor
//! JavaScript with their own choices in it, to learn from and paste into the Code Editor later.

use egui::{Color32, RichText, Ui, Vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::phonelabs::{TALL, big, chips, heading, log, note, steps};

const STEPS: [&str; 6] = ["1 Area", "2 Lab", "3 Run", "4 Result", "5 Code", "6 Layout"];

/// A ready-made lab: id (the bridge's), title, what it shows, and the choices it takes.
pub(crate) struct Recipe {
    pub id: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    /// Dates: none, one period, or two (before and after).
    pub periods: u8,
    pub cloud: bool,
    /// Default dates: (start, end, start B, end B).
    pub dates: (&'static str, &'static str, &'static str, &'static str),
}

pub(crate) const RECIPES: [Recipe; 13] = [
    Recipe {
        id: "composite",
        title: "Cloud-free image",
        what: "A Sentinel-2 median of the dates, clouds masked: true and false colour.",
        periods: 1,
        cloud: true,
        dates: ("2025-01-01", "2025-03-31", "", ""),
    },
    Recipe {
        id: "ndvi",
        title: "Vegetation (NDVI)",
        what: "NDVI from Sentinel-2, its mean, range and the area of dense vegetation.",
        periods: 1,
        cloud: true,
        dates: ("2025-01-01", "2025-03-31", "", ""),
    },
    Recipe {
        id: "series",
        title: "NDVI through the year",
        what: "MODIS NDVI every 16 days as a chart: the crops' seasons.",
        periods: 1,
        cloud: false,
        dates: ("2025-01-01", "2025-12-31", "", ""),
    },
    Recipe {
        id: "change",
        title: "Vegetation change",
        what: "NDVI after minus before: where vegetation was lost or gained, in hectares.",
        periods: 2,
        cloud: true,
        dates: ("2024-01-01", "2024-03-31", "2025-01-01", "2025-03-31"),
    },
    Recipe {
        id: "flood",
        title: "Flood map (radar)",
        what: "Sentinel-1 radar before and during a flood: the flooded area, through clouds.",
        periods: 2,
        cloud: false,
        dates: ("2025-05-01", "2025-06-15", "2025-09-15", "2025-10-15"),
    },
    Recipe {
        id: "lst",
        title: "Land surface temperature",
        what: "Landsat 8 and 9 surface temperature in °C: hot and cool places.",
        periods: 1,
        cloud: true,
        dates: ("2025-03-01", "2025-05-31", "", ""),
    },
    Recipe {
        id: "rain",
        title: "Rainfall",
        what: "CHIRPS rainfall total and each month's, as a chart.",
        periods: 1,
        cloud: false,
        dates: ("2025-01-01", "2025-12-31", "", ""),
    },
    Recipe {
        id: "landcover",
        title: "Land cover",
        what: "ESA WorldCover 2021 (10 m) and each class's area.",
        periods: 0,
        cloud: false,
        dates: ("", "", "", ""),
    },
    Recipe {
        id: "terrain",
        title: "Elevation and slope",
        what: "Copernicus 30 m elevation, slope and hillshade, with their figures.",
        periods: 0,
        cloud: false,
        dates: ("", "", "", ""),
    },
    Recipe {
        id: "forest",
        title: "Forest loss",
        what: "Hansen forest in 2000 and the area lost each year since, as a chart.",
        periods: 0,
        cloud: false,
        dates: ("", "", "", ""),
    },
    Recipe {
        id: "lights",
        title: "Night-time lights",
        what: "VIIRS night lights: towns, growth and power, month by month.",
        periods: 1,
        cloud: false,
        dates: ("2024-01-01", "2024-12-31", "", ""),
    },
    Recipe {
        id: "seasons",
        title: "Multi-season stack",
        what: "Sentinel-2 for each season of a year (early dry, late dry, wet), each season's NDVI as red, green and blue: forest, wet-season rice and dry-season crops in their own colours, for any area, even a province.",
        periods: 0,
        cloud: true,
        dates: ("", "", "", ""),
    },
    Recipe {
        id: "formula",
        title: "Your own formula",
        what: "Write a band formula on Sentinel-2 (B2 blue, B3 green, B4 red, B8 NIR, B11 SWIR) and map it.",
        periods: 1,
        cloud: true,
        dates: ("2025-01-01", "2025-03-31", "", ""),
    },
];

/// The lab's choices, the run under way and its answer.
pub struct State {
    pub step: usize,
    pub recipe: usize,
    pub start: String,
    pub end: String,
    pub start_b: String,
    pub end_b: String,
    pub cloud: f64,
    pub threshold: f64,
    pub canopy: f64,
    pub formula: String,
    /// The Seasons lab's year.
    pub year: f64,
    /// NDVI through the year at one place (the map's cross), not over the study area.
    pub at_cross: bool,
    pub palette: &'static str,
    pub download: bool,
    pending: Option<crate::geelulc::Answer>,
    pub result: Option<Value>,
    /// The result's downloaded files (layers), to carry to RS Lab.
    pub files: Vec<String>,
    pub log: Vec<(bool, String)>,
}

impl Default for State {
    fn default() -> Self {
        let r = &RECIPES[1];
        State {
            step: 0,
            recipe: 1,
            start: r.dates.0.into(),
            end: r.dates.1.into(),
            start_b: String::new(),
            end_b: String::new(),
            cloud: 30.0,
            threshold: 0.2,
            canopy: 30.0,
            formula: "(B8 - B4) / (B8 + B4)".into(),
            year: 2025.0,
            at_cross: false,
            palette: "ndvi",
            download: false,
            pending: None,
            result: None,
            files: Vec::new(),
            log: Vec::new(),
        }
    }
}

pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let mut step = app.ui.phone.gee.step;
    steps(ui, &STEPS, &mut step);
    app.ui.phone.gee.step = step;
    if app.ui.phone.gee.pending.is_some() {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label(RichText::new(tl!("Earth Engine is working… (up to a few minutes for a large area)")).size(14.0));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
    egui::ScrollArea::vertical().id_salt("phone_gee").auto_shrink([false, true]).show(ui, |ui| {
        match step {
            0 => area(app, ui),
            1 => pick(app, ui),
            2 => choices(app, ui),
            3 => result(app, ui),
            4 => code(app, ui),
            _ => crate::phonelabs::layout(app, ui, crate::phonelabs::LayoutLab::Gee),
        }
        ui.add_space(6.0);
        log(ui, &app.ui.phone.gee.log);
    });
}

fn area(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        tl!(
            "Earth Engine runs on Google's computers: the phone only sends the study area and shows the results. No Earth Engine account is needed."
        ),
    );
    heading(ui, tl!("Study area"));
    crate::rslab::area_choice(app, ui);
    match crate::rslab::area(app) {
        Ok(a) => {
            note(ui, &format!("✓ {}", if a.place.is_empty() { tl!("The area is set.").to_string() } else { a.place }));
            if big(ui, tl!("Next: Choose a Lab"), true, true) {
                app.ui.phone.gee.step = 1;
            }
        }
        Err(e) => note(ui, &e),
    }
    note(ui, tl!("A district or commune runs in seconds; a province or the whole country takes longer and shows coarser figures."));
}

fn pick(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    note(ui, tl!("Each lab is one Earth Engine script. Tap one, set its dates, run it, then read its code."));
    for (i, r) in RECIPES.iter().enumerate() {
        let on = app.ui.phone.gee.recipe == i;
        let w = ui.available_width().min(380.0);
        let b = egui::Button::new(RichText::new(tl!(r.title)).size(16.0).color(if on { t.accent_text } else { t.text }))
            .fill(if on { t.checked } else { t.input })
            .min_size(Vec2::new(w, TALL - 4.0));
        if ui.add(b).clicked() {
            choose(app, i);
            app.ui.phone.gee.step = 2;
        }
        ui.label(RichText::new(tl!(r.what)).size(12.5).weak());
        ui.add_space(2.0);
    }
}

/// Picks a recipe, with its own default dates.
pub fn choose(app: &mut RustGisApp, i: usize) {
    let Some(r) = RECIPES.get(i) else { return };
    let st = &mut app.ui.phone.gee;
    if st.recipe != i {
        st.start = r.dates.0.into();
        st.end = r.dates.1.into();
        st.start_b = r.dates.2.into();
        st.end_b = r.dates.3.into();
    }
    st.recipe = i;
}

fn date_row(ui: &mut Ui, label: &str, start: &mut String, end: &mut String) {
    ui.label(RichText::new(label).size(15.0));
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(start).desired_width(112.0).hint_text("YYYY-MM-DD"));
        ui.label("→");
        ui.add(egui::TextEdit::singleline(end).desired_width(112.0).hint_text("YYYY-MM-DD"));
    });
}

fn choices(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(r) = RECIPES.get(app.ui.phone.gee.recipe) else { return };
    heading(ui, tl!(r.title));
    note(ui, tl!(r.what));
    let st = &mut app.ui.phone.gee;
    match r.periods {
        1 => date_row(ui, tl!("Dates"), &mut st.start, &mut st.end),
        2 => {
            date_row(ui, tl!("Before"), &mut st.start, &mut st.end);
            date_row(ui, tl!("After"), &mut st.start_b, &mut st.end_b);
        }
        _ => {}
    }
    if r.cloud {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tl!("Most cloud")).size(15.0));
            ui.add(egui::Slider::new(&mut st.cloud, 0.0..=100.0).suffix(" %").integer());
        });
    }
    match r.id {
        "change" => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tl!("Change counted from")).size(15.0));
                ui.add(egui::Slider::new(&mut st.threshold, 0.05..=0.6).fixed_decimals(2));
            });
        }
        "series" => {
            ui.checkbox(&mut st.at_cross, RichText::new(tl!("At one place: the map's cross (a field, a forest)")).size(14.0));
            if st.at_cross {
                note(ui, tl!("Move the map until the cross is on the place, then Run: its NDVI through the year shows the crop's cycle."));
            }
        }
        "seasons" => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tl!("Year")).size(15.0));
                ui.add(egui::DragValue::new(&mut st.year).range(2018.0..=2030.0).speed(0.05).fixed_decimals(0));
            });
            note(ui, tl!("Early dry is December of the year before to February; late dry March to May; wet June to October."));
            note(ui, tl!("With the GeoTIFF: the 12-band stack (each season's red, NIR, SWIR1, NDVI) to classify in RS Lab."));
        }
        "forest" => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tl!("Forest: canopy at least")).size(15.0));
                ui.add(egui::Slider::new(&mut st.canopy, 10.0..=90.0).suffix(" %").integer());
            });
        }
        "formula" => {
            ui.label(RichText::new(tl!("Formula")).size(15.0));
            ui.add(
                egui::TextEdit::singleline(&mut st.formula).desired_width(ui.available_width().min(360.0)).font(egui::TextStyle::Monospace),
            );
            ui.horizontal_wrapped(|ui| {
                for (f, label) in [
                    ("(B8 - B4) / (B8 + B4)", "NDVI"),
                    ("(B3 - B8) / (B3 + B8)", "NDWI"),
                    ("(B3 - B11) / (B3 + B11)", "MNDWI"),
                    ("(B11 - B8) / (B11 + B8)", "NDBI"),
                    ("2.5 * (B8 - B4) / (B8 + 6 * B4 - 7.5 * B2 + 1)", "EVI"),
                ] {
                    if ui.add(egui::Button::new(label).min_size(Vec2::new(TALL * 1.4, TALL - 10.0))).clicked() {
                        st.formula = f.into();
                    }
                }
            });
            let palettes = [("ndvi", tl!("Brown–green")), ("heat", tl!("Blue–red")), ("water", tl!("White–blue")), ("grey", tl!("Grey"))];
            if let Some(p) = chips(ui, &palettes, st.palette, false) {
                st.palette = p;
            }
        }
        _ => {}
    }
    ui.checkbox(&mut st.download, RichText::new(tl!("Also download the result as a GeoTIFF (slower)")).size(14.0));
    let busy = st.pending.is_some();
    if big(ui, tl!("Run on Earth Engine"), true, !busy) {
        start(app, ui.ctx());
    }
}

/// Sends the recipe chosen to the bridge.
pub(crate) fn start(app: &mut RustGisApp, ctx: &egui::Context) {
    let (g, place) = match crate::geelulc::aoi(app) {
        Ok(a) => a,
        Err(e) => {
            app.ui.phone.gee.step = 0;
            return app.ui.phone.gee.log.push((false, e));
        }
    };
    let st = &app.ui.phone.gee;
    let Some(r) = RECIPES.get(st.recipe) else { return };
    // One place: a square of 250 m (one MODIS cell) at the map's cross.
    let (g, place) = match (r.id, st.at_cross) {
        ("series", true) => {
            let map = app.session.map();
            match map.to_lonlat(map.camera.center) {
                Some(c) => {
                    let (dy, dx) = (0.00113, 0.00113 / c.y.to_radians().cos().max(0.05));
                    let ring =
                        [[c.x - dx, c.y - dy], [c.x + dx, c.y - dy], [c.x + dx, c.y + dy], [c.x - dx, c.y + dy], [c.x - dx, c.y - dy]];
                    (json!({"type": "Polygon", "coordinates": [ring]}), format!("{:.5}, {:.5}", c.y, c.x))
                }
                None => (g, place),
            }
        }
        _ => (g, place),
    };
    let st = &app.ui.phone.gee;
    let mut p = json!({
        "recipe": r.id, "aoi": g, "cloud": st.cloud.round(), "threshold": st.threshold, "canopy": st.canopy.round(),
        "formula": st.formula, "palette": st.palette, "download": st.download, "place": place,
        "year": st.year.round(),
    });
    if r.periods >= 1 {
        p["start"] = json!(st.start.trim());
        p["end"] = json!(st.end.trim());
    }
    if r.periods == 2 {
        p["startB"] = json!(st.start_b.trim());
        p["endB"] = json!(st.end_b.trim());
    }
    let slot = crate::geelulc::send(app, ctx, "/run", Some(json!({"tool": "recipe", "params": p})));
    let st = &mut app.ui.phone.gee;
    st.pending = Some(slot);
    st.result = None;
    st.log.push((true, crate::i18n::fmt("{lab}: sent to Earth Engine", &[("lab", tl!(r.title))])));
}

/// Lands the bridge's answer: its tile layers and files on the map, the rest for 4 Result.
pub fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(slot) = app.ui.phone.gee.pending.as_ref() else { return };
    let Some(r) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
        return;
    };
    app.ui.phone.gee.pending = None;
    match crate::geelulc::answer(r) {
        Ok(v) => landed(app, v),
        Err(e) if e.contains("tool is one of") => app.ui.phone.gee.log.push((
            false,
            tl!("The GEE bridge is older than this lab: run its deploy command again (packaging/gee-bridge/README.md) to add the GEE Lab's recipes.").to_string(),
        )),
        Err(e) => app.ui.phone.gee.log.push((false, e)),
    }
    app.map.invalidate();
}

fn landed(app: &mut RustGisApp, v: Value) {
    let bounds = crate::rslab::area(app).ok().map(|a| a.bbox);
    for t in v["tiles"].as_array().into_iter().flatten() {
        let (Some(url), Some(name)) = (t["url"].as_str(), t["name"].as_str()) else { continue };
        let mut q = json!({"url": url, "name": format!("{name} (Earth Engine)"), "overlay": true, "kind": "raster"});
        if let Some(b) = bounds {
            q["bounds"] = json!(b);
        }
        if let Err(e) = app.run("map.addTiles", q) {
            app.ui.phone.gee.log.push((false, e));
        }
    }
    app.ui.phone.gee.files.clear();
    for f in v["files"].as_array().cloned().unwrap_or_default() {
        if let Some(name) = crate::geelulc::add_file(app, &f) {
            app.ui.phone.gee.files.push(name);
        }
    }
    if let Some(b) = bounds {
        let _ = app.run("map.zoomToExtent", json!({"extent": b}));
    }
    for n in v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        app.ui.phone.gee.log.push((true, n.to_string()));
    }
    let title = RECIPES.iter().find(|r| Some(r.id) == v["recipe"].as_str()).map_or("", |r| r.title);
    let st = &mut app.ui.phone.gee;
    st.log.push((true, crate::i18n::fmt("{lab} is on the map.", &[("lab", tl!(title))])));
    st.result = Some(v);
    st.step = 3;
}

fn result(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(v) = app.ui.phone.gee.result.clone() else {
        note(ui, tl!("No result yet: run a lab in 3 Run."));
        return;
    };
    let title = RECIPES.iter().find(|r| Some(r.id) == v["recipe"].as_str()).map_or("", |r| r.title);
    heading(ui, tl!(title));
    note(ui, tl!("The layers are on the map (Layers, top right): Earth Engine draws them at every zoom."));
    // Figures.
    let stats = v["stats"].as_array().cloned().unwrap_or_default();
    if !stats.is_empty() {
        egui::Grid::new("phone_gee_stats").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            for s in &stats {
                ui.label(RichText::new(tl!(s["label"].as_str().unwrap_or_default())).size(14.0));
                let value = s["value"].as_f64().map(figure).unwrap_or_default();
                ui.label(RichText::new(format!("{value} {}", s["unit"].as_str().unwrap_or_default())).size(15.0).strong());
                ui.end_row();
            }
        });
    }
    // The chart.
    if let Some(c) = v.get("chart").filter(|c| c.is_object()) {
        heading(ui, tl!(c["title"].as_str().unwrap_or_default()));
        chart(ui, c);
    }
    // Class areas.
    let table = v["table"].as_array().cloned().unwrap_or_default();
    if !table.is_empty() {
        egui::Grid::new("phone_gee_table").striped(true).num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
            for row in &table {
                let c = row["color"].as_str().and_then(crate::rsclasses::parse_hex).unwrap_or([128, 128, 128]);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
                    ui.label(tl!(row["name"].as_str().unwrap_or_default()));
                });
                ui.label(format!("{} ha", figure(row["ha"].as_f64().unwrap_or(0.0))));
                ui.label(format!("{:.1}%", row["percent"].as_f64().unwrap_or(0.0)));
                ui.end_row();
            }
        });
    }
    // Each layer's legend.
    for t in v["tiles"].as_array().into_iter().flatten() {
        if let Some(l) = t.get("legend").filter(|l| l.is_object() && l.get("palette").is_some()) {
            ui.add_space(4.0);
            ui.label(RichText::new(t["name"].as_str().unwrap_or_default()).size(14.0));
            colour_bar(ui, l);
        }
    }
    ui.add_space(8.0);
    if big(ui, tl!("Read Its Code"), true, true) {
        app.ui.phone.gee.step = 4;
    }
    if big(ui, tl!("Map Layout"), false, true) {
        app.ui.phone.gee.step = 5;
    }
    if crate::phonereport::button(ui) {
        let said = add_to_report(app, &v);
        app.ui.phone.gee.log.push(match said {
            Ok(s) => (true, s),
            Err(e) => (false, e),
        });
    }
    crate::phonelabs::qgis_buttons(app, ui, |app| &mut app.ui.phone.gee.log);
    // A downloaded image, classified in RS Lab.
    let files: Vec<String> = app.ui.phone.gee.files.iter().filter(|f| crate::rslab::layer_ready(app, f)).cloned().collect();
    for f in files {
        let raster = app.session.map().layer_by_name(&f).is_some_and(|l| l.is_raster());
        if raster && big(ui, &crate::i18n::fmt("Classify {name} in RS Lab", &[("name", &f)]), false, true) {
            match crate::phonelabs::carry_layer(app, "rs", &f) {
                Ok(name) => {
                    app.ui.rslab.image = name.clone();
                    app.ui.rslab.phone_step = 1;
                    crate::rslab::say(app, true, crate::i18n::fmt("{name} came from GEE: look at it, then train.", &[("name", &name)]));
                }
                Err(e) => app.ui.phone.gee.log.push((false, e)),
            }
            return;
        }
    }
}

/// The lab's result as a report item: the map's view, its figures, its class areas and its chart.
fn add_to_report(app: &mut RustGisApp, v: &Value) -> Result<String, String> {
    let title = lab_title(app).map_or_else(|| tl!("Earth Engine result").to_string(), |t| t.1);
    let (picture, size) = crate::phonereport::picture(app)?;
    let mut figures: Vec<(String, String)> = v["stats"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let value = s["value"].as_f64().map(figure).unwrap_or_default();
            (
                tl!(s["label"].as_str().unwrap_or_default()).to_string(),
                format!("{value} {}", s["unit"].as_str().unwrap_or_default()).trim().to_string(),
            )
        })
        .collect();
    for row in v["table"].as_array().into_iter().flatten() {
        figures.push((
            tl!(row["name"].as_str().unwrap_or_default()).to_string(),
            format!("{} ha ({:.1}%)", figure(row["ha"].as_f64().unwrap_or(0.0)), row["percent"].as_f64().unwrap_or(0.0)),
        ));
    }
    let chart = v.get("chart").filter(|c| c.is_object()).map(|c| crate::phonereport::Chart {
        title: tl!(c["title"].as_str().unwrap_or_default()).to_string(),
        labels: c["x"].as_array().into_iter().flatten().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect(),
        values: c["y"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect(),
        unit: c["unit"].as_str().unwrap_or_default().to_string(),
    });
    let notes: Vec<String> = v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let item = crate::phonereport::Item {
        lab: "GEE".into(),
        title,
        picture: Some(picture),
        size,
        figures,
        chart,
        caption: notes.join(" "),
        ..Default::default()
    };
    crate::phonereport::add(app, item)
}

/// The title of the last lab run, with its study area: (the lab's name, its title), for the Map
/// Layout page to suggest.
pub(crate) fn lab_title(app: &RustGisApp) -> Option<(&'static str, String)> {
    let v = app.ui.phone.gee.result.as_ref()?;
    let title = RECIPES.iter().find(|r| Some(r.id) == v["recipe"].as_str())?.title;
    let name = tl!(title);
    let place = crate::rslab::area(app).map(|a| a.place).unwrap_or_default();
    Some((name, if place.is_empty() { name.to_string() } else { format!("{name}: {place}") }))
}

/// A figure as people read it: whole numbers with thousands apart, others to 3 places.
pub(crate) fn figure(v: f64) -> String {
    if v.abs() >= 100.0 || v.fract() == 0.0 {
        let whole = format!("{:.0}", v.abs());
        let mut out = String::new();
        for (i, c) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        if v < 0.0 { format!("-{out}") } else { out }
    } else {
        format!("{v:.3}")
    }
}

fn hex(c: &str) -> Color32 {
    let [r, g, b] = crate::rsclasses::parse_hex(&format!("#{}", c.trim_start_matches('#'))).unwrap_or([128, 128, 128]);
    Color32::from_rgb(r, g, b)
}

/// A legend's colours from its minimum to its maximum.
fn colour_bar(ui: &mut Ui, l: &Value) {
    let pal: Vec<Color32> = l["palette"].as_array().into_iter().flatten().filter_map(Value::as_str).map(hex).collect();
    if pal.is_empty() {
        return;
    }
    let w = ui.available_width().min(320.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 14.0), egui::Sense::hover());
    let n = pal.len();
    for (i, c) in pal.iter().enumerate() {
        let x0 = r.left() + w * i as f32 / n as f32;
        let x1 = r.left() + w * (i + 1) as f32 / n as f32;
        ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(x0, r.top()), egui::pos2(x1, r.bottom())), 0.0, *c);
    }
    let (lo, hi) = (l["min"].as_f64(), l["max"].as_f64());
    if let (Some(lo), Some(hi)) = (lo, hi)
        && hi > lo
    {
        ui.horizontal(|ui| {
            ui.label(RichText::new(figure(lo)).size(12.0).weak());
            ui.add_space((w - 90.0).max(0.0));
            ui.label(RichText::new(figure(hi)).size(12.0).weak());
        });
    }
}

/// A line or bar chart of the answer's series, with its lowest and highest values marked.
fn chart(ui: &mut Ui, c: &Value) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let xs: Vec<String> = c["x"].as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or_default().to_string()).collect();
    let ys: Vec<Option<f64>> = c["y"].as_array().into_iter().flatten().map(Value::as_f64).collect();
    let vals: Vec<f64> = ys.iter().flatten().copied().collect();
    if xs.is_empty() || vals.is_empty() {
        return;
    }
    let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    let bars = c["kind"].as_str() == Some("bars");
    let lo = if bars { lo.min(0.0) } else { lo };
    let span = if hi > lo { hi - lo } else { 1.0 };
    let w = ui.available_width().min(380.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 150.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_stroke(r, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let inner = r.shrink2(Vec2::new(6.0, 10.0));
    let n = ys.len().max(1);
    let at = |i: usize, v: f64| {
        let x = inner.left() + inner.width() * (i as f32 + 0.5) / n as f32;
        let y = inner.bottom() - inner.height() * ((v - lo) / span) as f32;
        egui::pos2(x, y)
    };
    if bars {
        let bw = (inner.width() / n as f32 * 0.7).max(1.0);
        for (i, y) in ys.iter().enumerate() {
            if let Some(y) = y {
                let top = at(i, *y);
                let base = at(i, lo.max(0.0).min(hi));
                p.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(top.x - bw / 2.0, top.y.min(base.y)),
                        egui::pos2(top.x + bw / 2.0, top.y.max(base.y)),
                    ),
                    1.0,
                    t.accent,
                );
            }
        }
    } else {
        let pts: Vec<egui::Pos2> = ys.iter().enumerate().filter_map(|(i, y)| y.map(|y| at(i, y))).collect();
        p.add(egui::Shape::line(pts.clone(), egui::Stroke::new(2.0, t.accent)));
        for q in pts {
            p.circle_filled(q, 2.2, t.accent);
        }
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(xs.first().cloned().unwrap_or_default()).size(12.0).weak());
        ui.add_space((w - 160.0).max(0.0));
        ui.label(RichText::new(xs.last().cloned().unwrap_or_default()).size(12.0).weak());
    });
    note(
        ui,
        &crate::i18n::fmt(
            "Lowest {lo}, highest {hi} {unit}",
            &[
                ("lo", &figure(vals.iter().copied().fold(f64::INFINITY, f64::min))),
                ("hi", &figure(hi)),
                ("unit", c["unit"].as_str().unwrap_or_default()),
            ],
        ),
    );
}

fn code(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(code) = app.ui.phone.gee.result.as_ref().and_then(|v| v["code"].as_str()).map(str::to_string) else {
        note(ui, tl!("Run a lab first: its code shows here, with your area and dates in it."));
        return;
    };
    note(
        ui,
        tl!(
            "This is the lab's Earth Engine script, with your area and dates. Read it line by line: comments (//) say what each part does. On a computer, paste it into the Code Editor and press Run."
        ),
    );
    if big(ui, tl!("Copy the Code"), true, true) {
        ui.ctx().copy_text(code.clone());
        app.ui.phone.gee.log.push((true, tl!("The code is copied.").to_string()));
    }
    if big(ui, tl!("Open the Code Editor"), false, true) {
        app.ui.open_url = Some("https://code.earthengine.google.com/".into());
    }
    ui.add_space(4.0);
    egui::ScrollArea::horizontal().id_salt("phone_gee_code").show(ui, |ui| {
        let mut shown = code.as_str();
        ui.add(egui::TextEdit::multiline(&mut shown).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).code_editor());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_read_as_people_write_them() {
        assert_eq!(figure(1234567.0), "1,234,567");
        assert_eq!(figure(-2500.4), "-2,500");
        assert_eq!(figure(0.4567), "0.457");
        assert_eq!(figure(12.0), "12");
    }

    #[test]
    fn every_recipe_is_the_bridges() {
        let bridge = include_str!("../../../packaging/gee-bridge/recipes.py");
        for r in &RECIPES {
            assert!(bridge.contains(&format!("\"{}\": r_", r.id)), "{} is a recipe of the bridge", r.id);
        }
    }

    #[test]
    fn recipes_have_their_dates() {
        for r in &RECIPES {
            let dates = [r.dates.0, r.dates.1, r.dates.2, r.dates.3];
            let given = dates.iter().filter(|d| !d.is_empty()).count();
            assert_eq!(given, usize::from(r.periods) * 2, "{}", r.id);
        }
    }
}
