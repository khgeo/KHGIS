//! LEE RS Lab's applications (tab 6): ready workflows that turn the lab's tools into answers for
//! Cambodia: paddy rice and its start of season from Sentinel-1, field boundaries, flood extent,
//! crop area with its confidence interval, and drought (VCI, TCI, VHI). Each card fills its
//! settings from the study area (tab 1) and runs as one of the lab's runs, with progress and
//! Cancel.

use egui::Ui;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{Answer, Dataset, Extra, Scene, kept, makes, say, section, step};

/// Which workflow the searches under way are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    Rice,
    Flood,
    Drought,
}

/// The cards' settings and the searches under way.
pub struct Apps {
    pub rice_year: f64,
    pub rice_dates: f64,
    pub rice_cell: f64,
    pub rice_flood: f64,
    pub rice_rise: f64,
    pub fb_image: String,
    pub fb_method: &'static str,
    pub fb_size: f64,
    pub fb_min_ha: f64,
    pub fb_max_ha: f64,
    pub fb_compact: f64,
    pub flood_ref: (String, String),
    pub flood_event: (String, String),
    pub flood_dates: f64,
    pub flood_cell: f64,
    pub flood_water: f64,
    pub flood_drop: f64,
    pub area_map: String,
    pub drought_year: f64,
    pub drought_from: String,
    pub drought_to: String,
    pub drought_years: f64,
    pub(crate) job: Option<Job>,
    pub(crate) search: Vec<(usize, Answer)>,
    pub(crate) found: Vec<(usize, Vec<Scene>)>,
}

impl Default for Apps {
    fn default() -> Self {
        Apps {
            rice_year: 2025.0,
            rice_dates: 24.0,
            rice_cell: 20.0,
            rice_flood: -19.0,
            rice_rise: 5.0,
            fb_image: String::new(),
            fb_method: "watershed",
            fb_size: 6.0,
            fb_min_ha: 0.05,
            fb_max_ha: 50.0,
            fb_compact: 0.2,
            flood_ref: ("2025-02-01".into(), "2025-04-15".into()),
            flood_event: ("2025-09-01".into(), "2025-10-31".into()),
            flood_dates: 6.0,
            flood_cell: 20.0,
            flood_water: -16.0,
            flood_drop: 3.0,
            area_map: String::new(),
            drought_year: 2026.0,
            drought_from: "03-01".into(),
            drought_to: "04-30".into(),
            drought_years: 5.0,
            job: None,
            search: Vec::new(),
            found: Vec::new(),
        }
    }
}

fn busy(app: &RustGisApp) -> bool {
    crate::rslab::busy(app) || !app.ui.rslab.apps.search.is_empty()
}

fn note(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(tl!(text)).weak());
}

fn hectares(v: f64) -> String {
    let r = v.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out} ha", if r < 0 { "-" } else { "" })
}

/// The tab: a card per application.
pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let area_ok = crate::rslab::area_bbox(app).is_ok();
    if !area_ok {
        ui.colored_label(t.red, tl!("Choose the study area first, in 1 Data."));
    }
    let free = area_ok && !busy(app);
    section(ui, &t, 1, "Paddy rice and start of season (Sentinel-1)", false, crate::rslab::result(app, "rice").is_some(), |ui| {
        rice_ui(app, ui, free);
    });
    section(ui, &t, 2, "Field boundaries", false, false, |ui| {
        fields_ui(app, ui);
    });
    section(ui, &t, 3, "Flood mapping (Sentinel-1)", false, crate::rslab::result(app, "flood").is_some(), |ui| {
        flood_ui(app, ui, free);
    });
    section(ui, &t, 4, "Crop area with its confidence interval", false, false, |ui| {
        area_ui(app, ui);
    });
    section(ui, &t, 5, "Drought: VCI, TCI and VHI", false, crate::rslab::result(app, "vci").is_some(), |ui| {
        drought_ui(app, ui, free);
    });
    if !app.ui.rslab.apps.search.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tl!("Searching the dates…"));
        });
    }
}

// ------------------------------------------------------------------------------------------ rice

fn rice_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "Radar sees through the monsoon's clouds. A paddy is flooded at transplanting (VH backscatter drops), then the rice grows (it rises): each pixel's VH through the year gives rice or not, the start of season and how many crops a year.",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_rice").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Year"));
        ui.add(egui::DragValue::new(&mut a.rice_year).range(2017.0..=2030.0).speed(0.05).fixed_decimals(0));
        ui.end_row();
        ui.label(tl!("Dates used"));
        ui.add(egui::DragValue::new(&mut a.rice_dates).range(8.0..=60.0).speed(0.1).fixed_decimals(0))
            .on_hover_text(tl!("Sentinel-1 passes every 6 to 12 days: about 30 a year. Each is a download"));
        ui.end_row();
        ui.label(tl!("Pixel size"));
        ui.add(egui::DragValue::new(&mut a.rice_cell).range(10.0..=100.0).speed(0.5).suffix(" m"));
        ui.end_row();
        ui.label(tl!("Flooded under"));
        ui.add(egui::DragValue::new(&mut a.rice_flood).range(-30.0..=-10.0).speed(0.1).suffix(" dB"));
        ui.end_row();
        ui.label(tl!("Rise after"));
        ui.add(egui::DragValue::new(&mut a.rice_rise).range(1.0..=15.0).speed(0.1).suffix(" dB"));
        ui.end_row();
    });
    if ui.add_enabled(free, egui::Button::new(tl!("Map Paddy Rice"))).clicked() {
        let y = app.ui.rslab.apps.rice_year.round() as i64;
        start(app, Job::Rice, vec![(0, Dataset::Sentinel1, format!("{y}-01-01"), format!("{y}-12-31"))]);
    }
    if let Some(v) = crate::rslab::result(app, "rice") {
        let text = crate::i18n::fmt(
            "Paddy rice {rice}, water {water}, from {n} dates.",
            &[
                ("rice", &hectares(v["riceHectares"].as_f64().unwrap_or(0.0))),
                ("water", &hectares(v["waterHectares"].as_f64().unwrap_or(0.0))),
                ("n", &v["dates"].to_string()),
            ],
        );
        ui.label(egui::RichText::new(text).strong());
        note(
            ui,
            "Band 2 is the start of season (day of the year), band 3 the seasons a year. Check the map against what you know, then estimate the area with its confidence interval in card 4.",
        );
    }
}

/// Up to `n` dates spread evenly through `scenes` (in date order), one scene a date.
fn spread(scenes: &[Scene], n: usize) -> Vec<Scene> {
    let mut by_date: Vec<Scene> = Vec::new();
    let mut sorted = scenes.to_vec();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));
    for s in sorted {
        if by_date.last().is_none_or(|l| l.date.get(..10) != s.date.get(..10)) {
            by_date.push(s);
        }
    }
    if by_date.len() <= n || n < 2 {
        return by_date;
    }
    (0..n).filter_map(|k| by_date.get((k * (by_date.len() - 1) + (n - 1) / 2) / (n - 1)).cloned()).collect()
}

/// A layer name not on the map and not among `taken`.
fn unique(app: &RustGisApp, base: &str, taken: &mut Vec<String>) -> String {
    let free = |n: &str, taken: &[String]| app.session.map().layer_by_name(n).is_none() && !taken.iter().any(|t| t == n);
    let name = if free(base, taken) {
        base.to_string()
    } else {
        (2..1000).map(|i| format!("{base}_{i}")).find(|n| free(n, taken)).unwrap_or_else(|| format!("{base}_new"))
    };
    taken.push(name.clone());
    name
}

fn build_rice(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let a = &app.ui.rslab.apps;
    let (n, cell, flood, rise, year) = (a.rice_dates.round() as usize, a.rice_cell, a.rice_flood, a.rice_rise, a.rice_year.round() as i64);
    let scenes = found.iter().find(|f| f.0 == 0).map(|f| f.1.clone()).unwrap_or_default();
    let chosen = spread(&scenes, n);
    if chosen.len() < 8 {
        let msg = crate::i18n::fmt(
            "Only {n} Sentinel-1 dates over the area in {y}: rice mapping needs at least 8.",
            &[("n", &chosen.len().to_string()), ("y", &year.to_string())],
        );
        return say(app, false, msg);
    }
    let mut taken = Vec::new();
    let mut steps = Vec::new();
    let mut layers = Vec::new();
    let mut dates = Vec::new();
    for (k, scene) in chosen.iter().enumerate() {
        let name = unique(app, &format!("lee_s1_{year}_{:02}", k + 1), &mut taken);
        match crate::rslab::composite_steps_named(app, Dataset::Sentinel1, std::slice::from_ref(scene), cell, false, &name) {
            Ok(mut s) => steps.append(&mut s),
            Err(e) => return say(app, false, e),
        }
        layers.push(name);
        dates.push(scene.date.get(..10).unwrap_or(&scene.date).to_string());
    }
    let out = unique(app, &format!("Rice_{year}"), &mut taken);
    steps.push(kept(
        "raster.timeSeries",
        json!({"layers": layers, "method": "rice", "dates": dates, "band": 2, "threshold": flood, "rise": rise, "name": out}),
        &out,
        "rice",
    ));
    steps.push(step("layer.remove", json!({"layer": layers})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "Other", "1": "Paddy rice", "2": "Water"}, "colors": {"0": "#e9e5d9", "1": "#3fa34d", "2": "#2b6cd6"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: paddy rice, its start of season and seasons a year.", &[("name", &out)]);
    app.ui.rslab.class_map = out.clone();
    app.ui.rslab.apps.area_map = out;
    crate::rslab::start_chain(app, tl!("Paddy rice mapping").to_string(), steps, done);
}

// ------------------------------------------------------------------------------- field boundaries

fn fields_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Fields from segments of an image, best a temporal stack (1 Data, card 6): fields planted at different times stand apart. Each becomes a polygon with its area, perimeter and compactness; too small, too large or too ragged ones are filtered out.",
    );
    let rs = crate::rslab::rasters(app);
    if app.ui.rslab.apps.fb_image.is_empty() {
        app.ui.rslab.apps.fb_image = app.ui.rslab.image.clone();
    }
    crate::rslab::pick(ui, "rsapps_fb_img", "Image", &mut app.ui.rslab.apps.fb_image, &rs);
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_fb").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Method"));
        egui::ComboBox::from_id_salt("rsapps_fb_m")
            .selected_text(if a.fb_method == "watershed" { tl!("Watershed") } else { tl!("Multiresolution (eCognition-style)") })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut a.fb_method, "watershed", tl!("Watershed"));
                ui.selectable_value(&mut a.fb_method, "multiresolution", tl!("Multiresolution (eCognition-style)"));
            });
        ui.end_row();
        ui.label(if a.fb_method == "watershed" { tl!("Marker spacing (pixels)") } else { tl!("Scale") });
        ui.add(egui::DragValue::new(&mut a.fb_size).range(2.0..=200.0).speed(0.2).fixed_decimals(0));
        ui.end_row();
        ui.label(tl!("Field size"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut a.fb_min_ha).range(0.0..=100.0).speed(0.01).fixed_decimals(2));
            ui.label("–");
            ui.add(egui::DragValue::new(&mut a.fb_max_ha).range(0.1..=10_000.0).speed(0.5).fixed_decimals(1));
            ui.label("ha");
        });
        ui.end_row();
        ui.label(tl!("Least compactness"));
        ui.add(egui::DragValue::new(&mut a.fb_compact).range(0.0..=0.9).speed(0.01).fixed_decimals(2))
            .on_hover_text(tl!("4πA/P²: about 0.79 for a square, lower for long or ragged shapes such as roads and rivers"));
        ui.end_row();
    });
    let image = app.ui.rslab.apps.fb_image.clone();
    let ok = !image.is_empty() && app.session.map().layer_by_name(&image).is_some() && !busy(app);
    if ui.add_enabled(ok, egui::Button::new(tl!("Extract Field Boundaries"))).clicked() {
        build_fields(app, &image);
    }
}

fn build_fields(app: &mut RustGisApp, image: &str) {
    let a = &app.ui.rslab.apps;
    let (method, size, lo, hi, compact) = (a.fb_method, a.fb_size, a.fb_min_ha, a.fb_max_ha.max(a.fb_min_ha), a.fb_compact);
    let mut taken = Vec::new();
    let seg = unique(app, &format!("{image}_field_segments"), &mut taken);
    let out = unique(app, &format!("{image}_fields"), &mut taken);
    let mut p = json!({"layer": image, "method": method, "output": "segments", "name": seg});
    if method == "watershed" {
        p["size"] = json!(size.round() as u64);
    } else {
        p["scale"] = json!(size);
        p["shape"] = json!(0.5);
    }
    let filter = format!("\"hectares\" >= {lo} AND \"hectares\" <= {hi} AND \"compactness\" >= {compact}");
    let steps = vec![
        makes("raster.segment", p, &seg),
        step("raster.toPolygons", json!({"layer": seg, "segments": true, "image": image, "name": out})),
        step("layer.remove", json!({"layer": [seg]})),
        step("layer.definitionQuery", json!({"layer": out, "where": filter})),
        step("layer.color", json!({"layer": out, "color": "#00000000"})),
        step("layer.outline", json!({"layer": out, "color": "#ffd400", "width": 1.2})),
    ];
    let done = crate::i18n::fmt(
        "{name} is ready: field polygons with hectares, perimeter_m and compactness; those outside the limits are filtered out (Definition Query).",
        &[("name", &out)],
    );
    crate::rslab::start_chain(app, tl!("Field boundaries").to_string(), steps, done);
}

// ----------------------------------------------------------------------------------------- flood

fn flood_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "Calm water is dark to radar. Pixels much darker than in a dry reference period are flooded; those dark in both are permanent water. Works through the clouds of the rainy season.",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_flood").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Dry reference"));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut a.flood_ref.0).desired_width(86.0));
            ui.label("–");
            ui.add(egui::TextEdit::singleline(&mut a.flood_ref.1).desired_width(86.0));
        });
        ui.end_row();
        ui.label(tl!("Flood period"));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut a.flood_event.0).desired_width(86.0));
            ui.label("–");
            ui.add(egui::TextEdit::singleline(&mut a.flood_event.1).desired_width(86.0));
        });
        ui.end_row();
        ui.label(tl!("Flood dates used"));
        ui.add(egui::DragValue::new(&mut a.flood_dates).range(1.0..=20.0).speed(0.05).fixed_decimals(0));
        ui.end_row();
        ui.label(tl!("Pixel size"));
        ui.add(egui::DragValue::new(&mut a.flood_cell).range(10.0..=100.0).speed(0.5).suffix(" m"));
        ui.end_row();
        ui.label(tl!("Water under (VV)"));
        ui.add(egui::DragValue::new(&mut a.flood_water).range(-30.0..=-8.0).speed(0.1).suffix(" dB"));
        ui.end_row();
        ui.label(tl!("Drop from the reference"));
        ui.add(egui::DragValue::new(&mut a.flood_drop).range(0.5..=15.0).speed(0.1).suffix(" dB"));
        ui.end_row();
    });
    if ui.add_enabled(free, egui::Button::new(tl!("Map the Flood"))).clicked() {
        let a = &app.ui.rslab.apps;
        let wanted = vec![
            (0, Dataset::Sentinel1, a.flood_ref.0.clone(), a.flood_ref.1.clone()),
            (1, Dataset::Sentinel1, a.flood_event.0.clone(), a.flood_event.1.clone()),
        ];
        start(app, Job::Flood, wanted);
    }
    if let Some(v) = crate::rslab::result(app, "flood") {
        let text = crate::i18n::fmt(
            "Flooded {ha} (beyond permanent water), from {n} dates.",
            &[("ha", &hectares(v["floodedHectares"].as_f64().unwrap_or(0.0))), ("n", &v["dates"].to_string())],
        );
        ui.label(egui::RichText::new(text).strong());
        note(ui, "Band 2 is how many dates each pixel was flooded: the flood's duration.");
    }
}

fn build_flood(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let a = &app.ui.rslab.apps;
    let (n, cell, water, drop) = (a.flood_dates.round() as usize, a.flood_cell, a.flood_water, a.flood_drop);
    let of = |k: usize| found.iter().find(|f| f.0 == k).map(|f| f.1.clone()).unwrap_or_default();
    let reference = spread(&of(0), 6);
    let event = spread(&of(1), n);
    if reference.is_empty() || event.is_empty() {
        return say(app, false, tl!("No Sentinel-1 dates in the reference or the flood period over the area: widen them.").to_string());
    }
    let mut taken = Vec::new();
    let mut steps = Vec::new();
    let reference_name = unique(app, "lee_s1_dry", &mut taken);
    match crate::rslab::composite_steps_named(app, Dataset::Sentinel1, &reference, cell, true, &reference_name) {
        Ok(mut s) => steps.append(&mut s),
        Err(e) => return say(app, false, e),
    }
    let mut layers = vec![reference_name];
    for (k, scene) in event.iter().enumerate() {
        let name = unique(app, &format!("lee_s1_flood_{:02}", k + 1), &mut taken);
        match crate::rslab::composite_steps_named(app, Dataset::Sentinel1, std::slice::from_ref(scene), cell, false, &name) {
            Ok(mut s) => steps.append(&mut s),
            Err(e) => return say(app, false, e),
        }
        layers.push(name);
    }
    let first = event.first().map(|s| s.date.get(..10).unwrap_or("").to_string()).unwrap_or_default();
    let out = unique(app, &format!("Flood_{}", first.replace('-', "")), &mut taken);
    steps.push(kept(
        "raster.timeSeries",
        json!({"layers": layers, "method": "flood", "band": 1, "threshold": water, "rise": drop, "name": out}),
        &out,
        "flood",
    ));
    steps.push(step("layer.remove", json!({"layer": layers})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "Dry", "1": "Flooded", "2": "Permanent water"}, "colors": {"0": "#ece8dc", "1": "#16b6f0", "2": "#1c3f9e"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: flooded and permanent water.", &[("name", &out)]);
    app.ui.rslab.apps.area_map = out;
    crate::rslab::start_chain(app, tl!("Flood mapping").to_string(), steps, done);
}

// ------------------------------------------------------------------------------------------ area

fn area_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Counting a map's pixels over- or under-counts by its errors. Check a stratified random sample of points against the imagery, and the area is estimated with its 95% confidence interval (Olofsson et al. 2014; FAO/GSARS).",
    );
    let rs = crate::rslab::rasters(app);
    if app.ui.rslab.apps.area_map.is_empty() {
        app.ui.rslab.apps.area_map = app.ui.rslab.class_map.clone();
    }
    crate::rslab::pick(ui, "rsapps_area_map", "Class map", &mut app.ui.rslab.apps.area_map, &rs);
    let map = app.ui.rslab.apps.area_map.clone();
    let has = !map.is_empty() && app.session.map().layer_by_name(&map).is_some();
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(has, egui::Button::new(tl!("1 Make the Sample Points")))
            .on_hover_text(tl!("Cochran's sample size (85% expected accuracy, ±5%), shared out by class area, at least 20 a class"))
            .clicked()
        {
            let name = format!("{map}_sample");
            let p =
                json!({"layer": map, "design": "proportional", "expectedAccuracy": 0.85, "margin": 0.05, "minPerClass": 20, "name": name});
            if let Some(v) = crate::rslab::now(app, "raster.samplePoints", p) {
                app.ui.rslab.reference = name;
                app.ui.rslab.ref_field = "ref_class".into();
                app.ui.rslab.lb_row = None;
                say(
                    app,
                    true,
                    crate::i18n::fmt("{n} sample points: label each below, from the imagery.", &[("n", &v["points"].to_string())]),
                );
            }
        }
    });
    if has && !app.ui.rslab.reference.is_empty() && app.session.map().layer_by_name(&app.ui.rslab.reference.clone()).is_some() {
        ui.label(egui::RichText::new(tl!("2 Label the points")).strong());
        crate::rsclasses::label_points_ui(app, ui, &map);
        if ui.button(egui::RichText::new(tl!("3 Estimate the Areas")).strong()).clicked() {
            let (r, f) = (app.ui.rslab.reference.clone(), app.ui.rslab.ref_field.clone());
            if let Some(v) = crate::rslab::now(app, "raster.accuracy", json!({"layer": map, "reference": r, "classField": f})) {
                crate::rslab::keep_result(app, "accuracy", v);
            }
        }
    }
    if let Some(v) = crate::rslab::result(app, "accuracy").cloned() {
        let classes: Vec<String> =
            v["classes"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let arr = |k: &str| -> Vec<f64> { v[k].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default() };
        let (mapped, est, ci) = (arr("mappedHectares"), arr("estimatedHectares"), arr("ci95Hectares"));
        egui::Grid::new("rsapps_area").striped(true).show(ui, |ui| {
            ui.label(egui::RichText::new(tl!("Class")).strong());
            ui.label(egui::RichText::new(tl!("Mapped")).strong());
            ui.label(egui::RichText::new(tl!("Estimated (95% CI)")).strong());
            ui.end_row();
            for (i, c) in classes.iter().enumerate() {
                ui.label(c);
                ui.label(hectares(mapped.get(i).copied().unwrap_or(0.0)));
                ui.label(
                    egui::RichText::new(format!(
                        "{} ± {}",
                        hectares(est.get(i).copied().unwrap_or(0.0)),
                        hectares(ci.get(i).copied().unwrap_or(0.0))
                    ))
                    .strong(),
                );
                ui.end_row();
            }
        });
        egui::CollapsingHeader::new(tl!("Error matrix and accuracy"))
            .id_salt("rsapps_acc")
            .show(ui, |ui| crate::rslab::accuracy_tables(ui, &v));
    }
}

// --------------------------------------------------------------------------------------- drought

fn drought_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "This year's vegetation against the same months of earlier years (VCI): 0 the worst seen, 100 the best. With Landsat (1 Data, card 2) also the land temperature (TCI) and their mean, the vegetation health index (VHI). Classes: extreme (under 10), severe, moderate, mild (under 40).",
    );
    let landsat = matches!(app.ui.rslab.dataset, Dataset::Landsat89 | Dataset::Landsat47);
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_drought").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Year looked at"));
        ui.add(egui::DragValue::new(&mut a.drought_year).range(2015.0..=2030.0).speed(0.05).fixed_decimals(0));
        ui.end_row();
        ui.label(tl!("Months (MM-DD)"));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut a.drought_from).desired_width(50.0));
            ui.label("–");
            ui.add(egui::TextEdit::singleline(&mut a.drought_to).desired_width(50.0));
        });
        ui.end_row();
        ui.label(tl!("Earlier years compared"));
        ui.add(egui::DragValue::new(&mut a.drought_years).range(2.0..=15.0).speed(0.05).fixed_decimals(0));
        ui.end_row();
    });
    ui.label(
        egui::RichText::new(if landsat {
            tl!("Landsat: VCI, TCI and VHI.")
        } else {
            tl!("Sentinel-2: VCI only (choose Landsat in 1 Data for TCI and VHI).")
        })
        .weak()
        .small(),
    );
    if ui.add_enabled(free, egui::Button::new(tl!("Map Drought"))).clicked() {
        let a = &app.ui.rslab.apps;
        let y = a.drought_year.round() as i64;
        let back = a.drought_years.round() as i64;
        let ds = if landsat || app.ui.rslab.dataset == Dataset::Sentinel2 { app.ui.rslab.dataset } else { Dataset::Sentinel2 };
        let wanted: Vec<(usize, Dataset, String, String)> = (0..=back)
            .map(|k| {
                let yr = y - back + k;
                (k as usize, ds, format!("{yr}-{}", a.drought_from), format!("{yr}-{}", a.drought_to))
            })
            .collect();
        start(app, Job::Drought, wanted);
    }
    if let Some(v) = crate::rslab::result(app, "vci") {
        let mut text = crate::i18n::fmt(
            "Mean VCI {v} over {n} years.",
            &[("v", &format!("{:.0}", v["mean"].as_f64().unwrap_or(0.0))), ("n", &v["dates"].to_string())],
        );
        if let Some(t) = crate::rslab::result(app, "tci") {
            text.push(' ');
            text.push_str(&crate::i18n::fmt("Mean TCI {v}.", &[("v", &format!("{:.0}", t["mean"].as_f64().unwrap_or(0.0)))]));
        }
        ui.label(egui::RichText::new(text).strong());
    }
}

fn build_drought(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let a = &app.ui.rslab.apps;
    let back = a.drought_years.round() as usize;
    let y = a.drought_year.round() as i64;
    let ds = if matches!(app.ui.rslab.dataset, Dataset::Landsat89 | Dataset::Landsat47 | Dataset::Sentinel2) {
        app.ui.rslab.dataset
    } else {
        Dataset::Sentinel2
    };
    let landsat = ds != Dataset::Sentinel2;
    let cell = app.ui.rslab.cell.max(ds.cell());
    let mut years: Vec<(usize, Vec<Scene>)> = Vec::new();
    for k in 0..=back {
        let mut s = found.iter().find(|f| f.0 == k).map(|f| f.1.clone()).unwrap_or_default();
        s.sort_by(|a, b| a.cloud.total_cmp(&b.cloud));
        s.truncate(3);
        if !s.is_empty() {
            years.push((k, s));
        }
    }
    if years.last().is_none_or(|l| l.0 != back) || years.len() < 3 {
        let msg = crate::i18n::fmt(
            "Drought needs clear images in {y} and at least two earlier years in those months; found {n} year(s). Widen the months or raise the cloud cover.",
            &[("y", &y.to_string()), ("n", &years.len().to_string())],
        );
        return say(app, false, msg);
    }
    let mut taken = Vec::new();
    let mut steps = Vec::new();
    let (mut optical, mut thermal, mut temporary) = (Vec::new(), Vec::new(), Vec::new());
    for (k, scenes) in &years {
        let yr = y - back as i64 + *k as i64;
        let name = unique(app, &format!("lee_dry_{yr}"), &mut taken);
        match crate::rslab::composite_steps_named(app, ds, scenes, cell, true, &name) {
            Ok(mut s) => steps.append(&mut s),
            Err(e) => return say(app, false, e),
        }
        optical.push(name.clone());
        temporary.push(name);
        if landsat {
            let lst = unique(app, &format!("lee_lst_{yr}"), &mut taken);
            match crate::rslab::composite_steps_extra(app, ds, scenes, cell, true, &lst, Some(Extra::Thermal)) {
                Ok(mut s) => steps.append(&mut s),
                Err(e) => return say(app, false, e),
            }
            thermal.push(lst.clone());
            temporary.push(lst);
        }
    }
    let vci = unique(app, &format!("VCI_{y}"), &mut taken);
    steps.push(kept(
        "raster.timeSeries",
        json!({"layers": optical, "method": "vci", "expression": "(b4 - b3) / (b4 + b3)", "name": vci}),
        &vci,
        "vci",
    ));
    let mut index = vci.clone();
    if landsat {
        let tci = unique(app, &format!("TCI_{y}"), &mut taken);
        steps.push(kept("raster.timeSeries", json!({"layers": thermal, "method": "tci", "band": 1, "name": tci}), &tci, "tci"));
        let both = unique(app, &format!("VCI_TCI_{y}"), &mut taken);
        steps.push(makes("raster.process", json!({"layer": vci, "operation": "stack", "layers": [tci], "name": both}), &both));
        let vhi = unique(app, &format!("VHI_{y}"), &mut taken);
        steps.push(makes(
            "raster.function",
            json!({"layer": both, "function": "bandMath", "expression": "0.5 * b1 + 0.5 * b2", "name": vhi}),
            &vhi,
        ));
        temporary.push(both);
        index = vhi;
    }
    let classes = unique(app, &format!("Drought_{y}"), &mut taken);
    steps.push(makes(
        "raster.function",
        json!({"layer": index, "function": "remap", "ranges": [[-1, 10, 1], [10, 20, 2], [20, 30, 3], [30, 40, 4], [40, 101, 5]], "name": classes}),
        &classes,
    ));
    steps.push(step("layer.remove", json!({"layer": temporary})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": classes, "names": {"1": "Extreme drought", "2": "Severe drought", "3": "Moderate drought", "4": "Mild drought", "5": "No drought"},
            "colors": {"1": "#8b1a1a", "2": "#e0452b", "3": "#f39c33", "4": "#f7dc6f", "5": "#9fd08a"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: drought classes from the condition index (kept beside it).", &[("name", &classes)]);
    app.ui.rslab.apps.area_map = classes;
    crate::rslab::start_chain(app, tl!("Drought mapping").to_string(), steps, done);
}

// ------------------------------------------------------------------------------------- searching

fn start(app: &mut RustGisApp, job: Job, wanted: Vec<(usize, Dataset, String, String)>) {
    let bbox = match crate::rslab::area_bbox(app) {
        Ok(b) => b,
        Err(e) => return say(app, false, e),
    };
    let cloud = app.ui.rslab.cloud.max(30.0);
    let a = &mut app.ui.rslab.apps;
    a.job = Some(job);
    a.found.clear();
    a.search.clear();
    for (k, d, s, e) in wanted {
        let url = crate::rslab::search_url(d, bbox, &s, &e, cloud);
        a.search.push((k, crate::rslab::fetch(&url)));
    }
}

/// Collects the searches' answers each frame; when all are in, builds the job's run.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    if app.ui.rslab.apps.search.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(300));
    let Some(job) = app.ui.rslab.apps.job else {
        app.ui.rslab.apps.search.clear();
        return;
    };
    let ds = match job {
        Job::Rice | Job::Flood => Dataset::Sentinel1,
        Job::Drought => {
            if matches!(app.ui.rslab.dataset, Dataset::Landsat89 | Dataset::Landsat47) {
                app.ui.rslab.dataset
            } else {
                Dataset::Sentinel2
            }
        }
    };
    let mut i = 0;
    while i < app.ui.rslab.apps.search.len() {
        let landed = app.ui.rslab.apps.search[i].1.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(r) = landed else {
            i += 1;
            continue;
        };
        let (k, _) = app.ui.rslab.apps.search.remove(i);
        match r.and_then(|b| crate::rslab::scenes(ds, &b)) {
            Ok(s) => app.ui.rslab.apps.found.push((k, s)),
            Err(e) => say(app, false, e),
        }
    }
    if app.ui.rslab.apps.search.is_empty() {
        let found = std::mem::take(&mut app.ui.rslab.apps.found);
        app.ui.rslab.apps.job = None;
        match job {
            Job::Rice => build_rice(app, &found),
            Job::Flood => build_flood(app, &found),
            Job::Drought => build_drought(app, &found),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(date: &str) -> Scene {
        Scene {
            date: date.into(),
            items: vec![date.into()],
            cloud: 0.0,
            scale: 1.0,
            offset: 0.0,
            footprints: Vec::new(),
            cover: 100.0,
            boxes: Vec::new(),
            owners: Vec::new(),
        }
    }

    #[test]
    fn dates_spread_through_the_year_one_a_day() {
        let all: Vec<Scene> =
            (1..=30).map(|d| scene(&format!("2025-01-{d:02}T03:00:00Z"))).chain([scene("2025-01-05T15:00:00Z")]).collect();
        let picked = spread(&all, 4);
        let days: Vec<&str> = picked.iter().map(|s| &s.date[..10]).collect();
        assert_eq!(days.len(), 4);
        assert_eq!(days.first(), Some(&"2025-01-01"));
        assert_eq!(days.last(), Some(&"2025-01-30"));
        assert_eq!(spread(&all, 50).len(), 30, "one scene a date");
        assert_eq!(hectares(12_400.4), "12,400 ha");
    }
}
