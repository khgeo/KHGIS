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
    Phenology,
    Water,
    Forest,
    Burn,
    Urban,
    Heat,
    Topo,
}

/// The cards' settings and the searches under way.
pub struct Apps {
    pub rice_year: f64,
    pub rice_dates: f64,
    pub rice_cell: f64,
    pub rice_flood: f64,
    pub rice_rise: f64,
    /// SPRI (Xu et al. 2023), else the simple rule; Sentinel-2's fields and levels; hilly ground.
    pub rice_spri: bool,
    pub rice_s2: bool,
    pub rice_hilly: bool,
    /// Only ESA WorldCover's cropland, grassland and herbaceous wetland looked at.
    pub rice_cropland: bool,
    pub rice_threshold: f64,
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
    pub ph_year: f64,
    pub ph_dates: f64,
    pub water_period: (String, String),
    pub water_radar: bool,
    pub water_dates: f64,
    pub forest_years: (f64, f64),
    pub forest_drop: f64,
    pub burn_pre: (String, String),
    pub burn_post: (String, String),
    pub urban_years: String,
    pub heat_year: f64,
    /// Dry-season months for the yearly composites (forest, urban, heat).
    pub months: (String, String),
    pub ts_image: String,
    pub ps_image: String,
    pub ps_pan: String,
    pub ps_pan_band: f64,
    pub ps_brovey: bool,
    pub tc_image: String,
    pub tc_dem: String,
    pub tc_sun: (f64, f64),
    pub tc_cosine: bool,
    pub lib_image: String,
    pub insar_layer: String,
    pub(crate) job: Option<Job>,
    /// The layer each application made last.
    pub(crate) made: Vec<(Job, String)>,
    /// The application the phone's Apps step shows.
    pub phone_app: usize,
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
            rice_spri: true,
            rice_s2: true,
            rice_hilly: false,
            rice_cropland: true,
            rice_threshold: 0.6,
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
            ph_year: 2025.0,
            ph_dates: 18.0,
            water_period: ("2025-01-01".into(), "2025-12-31".into()),
            water_radar: true,
            water_dates: 15.0,
            forest_years: (2017.0, 2025.0),
            forest_drop: 0.2,
            burn_pre: ("2025-01-01".into(), "2025-02-15".into()),
            burn_post: ("2025-04-01".into(), "2025-05-15".into()),
            urban_years: "2017, 2019, 2021, 2023, 2025".into(),
            heat_year: 2025.0,
            months: ("01-01".into(), "04-30".into()),
            ts_image: String::new(),
            ps_image: String::new(),
            ps_pan: String::new(),
            ps_pan_band: 4.0,
            ps_brovey: false,
            tc_image: String::new(),
            tc_dem: String::new(),
            tc_sun: (135.0, 55.0),
            tc_cosine: false,
            lib_image: String::new(),
            insar_layer: String::new(),
            job: None,
            made: Vec::new(),
            phone_app: 0,
            search: Vec::new(),
            found: Vec::new(),
        }
    }
}

/// Starts an application with its card's settings (the desktop's cards and the phone's Apps
/// step): the searches, then the downloads and the map.
pub(crate) fn run_job(app: &mut RustGisApp, job: Job) {
    let a = &app.ui.rslab.apps;
    let wanted: Vec<(usize, Dataset, String, String)> = match job {
        Job::Rice => {
            let y = a.rice_year.round() as i64;
            let mut w = vec![(0, Dataset::Sentinel1, format!("{y}-01-01"), format!("{y}-12-31"))];
            if a.rice_spri && a.rice_s2 {
                w.push((1, Dataset::Sentinel2, format!("{y}-01-01"), format!("{y}-12-31")));
            }
            if a.rice_spri && a.rice_cropland {
                w.push((2, Dataset::WorldCover, format!("{y}-01-01"), format!("{y}-12-31")));
            }
            w
        }
        Job::Flood => vec![
            (0, Dataset::Sentinel1, a.flood_ref.0.clone(), a.flood_ref.1.clone()),
            (1, Dataset::Sentinel1, a.flood_event.0.clone(), a.flood_event.1.clone()),
        ],
        Job::Drought => {
            let y = a.drought_year.round() as i64;
            let back = a.drought_years.round() as i64;
            let d = app.ui.rslab.dataset;
            let ds = if matches!(d, Dataset::Landsat89 | Dataset::Landsat47 | Dataset::Sentinel2) { d } else { Dataset::Sentinel2 };
            (0..=back)
                .map(|k| {
                    let yr = y - back + k;
                    (k as usize, ds, format!("{yr}-{}", a.drought_from), format!("{yr}-{}", a.drought_to))
                })
                .collect()
        }
        Job::Water => {
            let ds = if a.water_radar { Dataset::Sentinel1 } else { optical_of(app) };
            vec![(0, ds, a.water_period.0.clone(), a.water_period.1.clone())]
        }
        Job::Forest => yearly(&year_list(app, Job::Forest), optical_of(app), &a.months.clone()),
        Job::Burn => {
            let ds = optical_of(app);
            vec![(0, ds, a.burn_pre.0.clone(), a.burn_pre.1.clone()), (1, ds, a.burn_post.0.clone(), a.burn_post.1.clone())]
        }
        Job::Urban => {
            let years = years_in(&a.urban_years);
            if years.len() < 2 {
                return say(app, false, tl!("Give at least two years, such as 2017, 2021, 2025.").to_string());
            }
            yearly(&years, optical_of(app), &a.months.clone())
        }
        _ => return,
    };
    start(app, job, wanted);
}

/// The layer an application made, for the phone to show, report and share.
fn remember(app: &mut RustGisApp, job: Job, layer: &str) {
    let m = &mut app.ui.rslab.apps.made;
    m.retain(|(j, _)| *j != job);
    m.push((job, layer.to_string()));
}

/// The layer `job` made last, while on the map.
pub(crate) fn made_by(app: &RustGisApp, job: Job) -> Option<String> {
    let name = app.ui.rslab.apps.made.iter().find(|(j, _)| *j == job)?.1.clone();
    app.session.map().layer_by_name(&name).is_some().then_some(name)
}

/// Whether a search or a run is under way.
pub(crate) fn busy(app: &RustGisApp) -> bool {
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
    section(ui, &t, 6, "Crop phenology (NDVI through the season)", false, crate::rslab::result(app, "phenology").is_some(), |ui| {
        phenology_ui(app, ui, free);
    });
    section(ui, &t, 7, "Tree crops: cashew, mango, rubber", false, false, |ui| {
        trees_ui(app, ui);
    });
    section(ui, &t, 8, "Surface water through the year", false, crate::rslab::result(app, "water").is_some(), |ui| {
        water_ui(app, ui, free);
    });
    section(ui, &t, 9, "Forest loss: the year it was cleared", false, crate::rslab::result(app, "forest").is_some(), |ui| {
        forest_ui(app, ui, free);
    });
    section(ui, &t, 10, "Burned area and severity (dNBR)", false, false, |ui| {
        burn_ui(app, ui, free);
    });
    section(ui, &t, 11, "Urban growth: the year land was built up", false, crate::rslab::result(app, "urban").is_some(), |ui| {
        urban_ui(app, ui, free);
    });
    section(ui, &t, 12, "Urban heat islands (Landsat)", false, crate::rslab::result(app, "heat").is_some(), |ui| {
        heat_ui(app, ui, free);
    });
    section(ui, &t, 13, "Time-series classification", false, false, |ui| {
        timeseries_class_ui(app, ui);
    });
    section(ui, &t, 14, "Pan-sharpening", false, false, |ui| {
        sharpen_ui(app, ui);
    });
    section(ui, &t, 15, "Topographic correction", false, false, |ui| {
        topo_ui(app, ui, area_ok);
    });
    section(ui, &t, 16, "Spectral library matching", false, false, |ui| {
        library_ui(app, ui);
    });
    section(ui, &t, 17, "InSAR: ground movement hot spots", false, crate::rslab::result(app, "insar").is_some(), |ui| {
        insar_ui(app, ui);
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
        "Radar sees through the monsoon's clouds. A paddy is flooded at transplanting (VH backscatter drops), then the rice grows (it rises). SPRI (Xu et al. 2023) scores each field 0 to 1 by how deep the flooding goes (near water), how high the crop rises (near vegetation) and how far, against the area's own levels; short rain dips are filtered out.",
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
        ui.label(tl!("Method"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut a.rice_spri, true, tl!("SPRI (recommended)"));
            ui.selectable_value(&mut a.rice_spri, false, tl!("Simple rule"));
        });
        ui.end_row();
        if a.rice_spri {
            ui.label(tl!("Rice from SPRI"));
            ui.add(egui::DragValue::new(&mut a.rice_threshold).range(0.3..=0.9).speed(0.01).fixed_decimals(2)).on_hover_text(tl!(
                "0.5 to 0.7 balances the errors: higher, fewer fields wrongly called rice; lower, fewer rice fields missed"
            ));
            ui.end_row();
        } else {
            ui.label(tl!("Flooded under"));
            ui.add(egui::DragValue::new(&mut a.rice_flood).range(-30.0..=-10.0).speed(0.1).suffix(" dB"));
            ui.end_row();
            ui.label(tl!("Rise after"));
            ui.add(egui::DragValue::new(&mut a.rice_rise).range(1.0..=15.0).speed(0.1).suffix(" dB"));
            ui.end_row();
        }
    });
    if a.rice_spri {
        ui.checkbox(&mut a.rice_s2, tl!("Fields and levels from Sentinel-2 (a few clear dates)"))
            .on_hover_text(tl!("Field objects segmented from Sentinel-2, each classified as a whole (no speckle), and the vegetation and water levels from its NDVImax and NDWImax; without, each pixel with its neighbours, and the levels from the radar"));
        ui.checkbox(&mut a.rice_cropland, tl!("Only cropland (ESA WorldCover)"))
            .on_hover_text(tl!("Villages, trees and roads left out: only land WorldCover maps as cropland, grassland or herbaceous wetland is classified; its permanent water is water"));
        ui.checkbox(&mut a.rice_hilly, tl!("Hilly ground"))
            .on_hover_text(tl!("In hills, lakes are deeper than flooded paddies: the water level is taken higher (75th percentile)"));
    }
    if ui.add_enabled(free, egui::Button::new(tl!("Map Paddy Rice"))).clicked() {
        run_job(app, Job::Rice);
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
        if let (Some(vl), Some(wl)) = (v["v"].as_f64(), v["w"].as_f64()) {
            let mut lines = crate::i18n::fmt("V line {v} dB, W line {w} dB", &[("v", &format!("{vl:.1}")), ("w", &format!("{wl:.1}"))]);
            if let Some(f) = v["fields"].as_u64() {
                lines.push_str(&crate::i18n::fmt(", {n} fields", &[("n", &f.to_string())]));
            }
            ui.label(egui::RichText::new(lines).weak());
        }
        note(
            ui,
            "Band 2 is SPRI (0 to 1), band 3 the start of season (day of the year), band 4 the seasons a year. Check the map against what you know, then estimate the area with its confidence interval in card 4.",
        );
    }
}

/// The study area's polygon layer on the map, to clip a result to: the outline the lab put on
/// the map (1 Data, Show the Study Area), or the polygon layer chosen as the area.
fn area_polygon(app: &RustGisApp) -> Option<String> {
    let st = &app.ui.rslab;
    let map = app.session.map();
    [st.area_outline.as_str(), if st.area_kind == 2 { st.area_layer.as_str() } else { "" }]
        .into_iter()
        .find(|n| !n.is_empty() && map.layer_by_name(n).is_some())
        .map(str::to_string)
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
    let (spri, hilly, threshold, cropland) = (a.rice_spri, a.rice_hilly, a.rice_threshold, a.rice_cropland);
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
    let mut temporary = layers.clone();
    let out = unique(app, &format!("Rice_{year}"), &mut taken);
    let p = if spri {
        let mut p =
            json!({"layers": layers, "method": "spri", "dates": dates, "band": 2, "threshold": threshold, "hilly": hilly, "name": out});
        // Sentinel-2: a few clear dates through the year, their median for the fields and their
        // NDVI and NDWI maxima for the levels.
        let optical = found.iter().find(|f| f.0 == 1).map(|f| f.1.clone()).unwrap_or_default();
        let clear: Vec<Scene> = optical.into_iter().filter(|s| s.cloud <= 20.0).collect();
        let s2_cell = app.ui.rslab.cell.max(Dataset::Sentinel2.cell());
        match singles(app, &clear, Dataset::Sentinel2, 6, s2_cell, &format!("lee_s2_{year}"), &mut taken) {
            Ok((s2, mut s2_steps, _)) if !s2.is_empty() => {
                steps.append(&mut s2_steps);
                temporary.extend(s2.iter().cloned());
                let median = unique(app, &format!("lee_s2_{year}_seasons"), &mut taken);
                let maxima = unique(app, &format!("lee_s2_{year}_maxima"), &mut taken);
                let fields = unique(app, &format!("Fields_{year}"), &mut taken);
                // One date: its own bands; several: their median.
                let mut layers = s2.clone();
                if layers.len() == 1 {
                    layers.push(s2[0].clone());
                }
                // The dates' low, middle and high (P20, median, P80) of each band: fields planted or
                // flooded at different times stand apart, as one date's or the median's don't.
                steps.push(makes(
                    "raster.temporal",
                    json!({"layers": layers, "metrics": ["p20", "median", "p80"], "name": median}),
                    &median,
                ));
                steps.push(makes(
                    "raster.temporal",
                    json!({"layers": layers, "metrics": [], "indices": [{"name": "NDVImax", "expression": "(b4 - b3) / (b4 + b3)", "metrics": ["max"]},
                        {"name": "NDWImax", "expression": "(b2 - b4) / (b2 + b4)", "metrics": ["max"]}], "name": maxima}),
                    &maxima,
                ));
                // Field objects: the watershed of their edges (as Canny + watershed in the paper),
                // markers about 40 m apart, the size of a Cambodian paddy.
                steps.push(makes(
                    "raster.segment",
                    json!({"layer": median, "method": "watershed", "size": 4, "output": "segments", "name": fields}),
                    &fields,
                ));
                temporary.extend([median, maxima.clone(), fields.clone()]);
                p["objects"] = json!(fields);
                p["optical"] = json!(maxima);
            }
            Ok(_) => say(
                app,
                false,
                tl!("No clear Sentinel-2 date that year: rice is mapped pixel by pixel, the levels from the radar.").to_string(),
            ),
            Err(e) => return say(app, false, e),
        }
        // Cropland only: ESA WorldCover over the area.
        let cover = found.iter().find(|f| f.0 == 2).map(|f| f.1.clone()).unwrap_or_default();
        if cropland && !cover.is_empty() {
            let wc = unique(app, "lee_worldcover", &mut taken);
            match crate::rslab::composite_steps_named(app, Dataset::WorldCover, &cover, Dataset::WorldCover.cell(), false, &wc) {
                Ok(mut s) => steps.append(&mut s),
                Err(e) => return say(app, false, e),
            }
            p["cropland"] = json!(wc);
            temporary.push(wc);
        } else if cropland {
            say(app, false, tl!("No ESA WorldCover over the area: every land cover is classified.").to_string());
        }
        p
    } else {
        json!({"layers": layers, "method": "rice", "dates": dates, "band": 2, "threshold": flood, "rise": rise, "name": out})
    };
    // Clipped to the study area: the downloads cover its whole box.
    match area_polygon(app) {
        Some(polygon) => {
            let full = unique(app, &format!("{out}_full"), &mut taken);
            let mut p = p;
            p["name"] = json!(full);
            steps.push(kept("raster.timeSeries", p, &full, "rice"));
            steps.push(makes(
                "raster.process",
                json!({"layer": full, "operation": "clip", "polygon": polygon, "selectedOnly": false, "name": out}),
                &out,
            ));
            temporary.push(full);
        }
        None => steps.push(kept("raster.timeSeries", p, &out, "rice")),
    }
    steps.push(step("layer.remove", json!({"layer": temporary})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "Other", "1": "Paddy rice", "2": "Water"}, "colors": {"0": "#e9e5d9", "1": "#3fa34d", "2": "#2b6cd6"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: paddy rice, its start of season and seasons a year.", &[("name", &out)]);
    app.ui.rslab.class_map = out.clone();
    remember(app, Job::Rice, &out);
    app.ui.rslab.apps.area_map = out;
    crate::rslab::start_chain(app, tl!("Paddy rice mapping").to_string(), steps, done);
}

// ------------------------------------------------------------------------------- field boundaries

fn fields_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Fields from segments of an image, best a temporal stack (1 Data, card 4): fields planted at different times stand apart. Each becomes a polygon with its area, perimeter and compactness; too small, too large or too ragged ones are filtered out.",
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
        run_job(app, Job::Flood);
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
    remember(app, Job::Flood, &out);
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
                crate::statistics::add_accuracy(app, &map, &app.ui.rslab.reference.clone(), &v);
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
        crate::rslab::accuracy_send(app, ui, &map, &v);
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
        run_job(app, Job::Drought);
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
    remember(app, Job::Drought, &classes);
    app.ui.rslab.apps.area_map = classes;
    crate::rslab::start_chain(app, tl!("Drought mapping").to_string(), steps, done);
}

// ------------------------------------------------------------------------------- shared helpers

/// The lab's optical dataset (1 Data), or Sentinel-2.
fn optical_of(app: &RustGisApp) -> Dataset {
    let d = app.ui.rslab.dataset;
    if d.optical() { d } else { Dataset::Sentinel2 }
}

/// The lab's Landsat (1 Data), or Landsat 8–9.
fn landsat_of(app: &RustGisApp) -> Dataset {
    if app.ui.rslab.dataset == Dataset::Landsat47 { Dataset::Landsat47 } else { Dataset::Landsat89 }
}

/// A date field and a second one, in a row.
fn period(ui: &mut Ui, label: &str, p: &mut (String, String), width: f32) {
    ui.label(tl!(label));
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut p.0).desired_width(width));
        ui.label("–");
        ui.add(egui::TextEdit::singleline(&mut p.1).desired_width(width));
    });
    ui.end_row();
}

/// Each search's scenes, one composite a search (the median of its `per` clearest, most covering
/// scenes), in the searches' order: the names, the steps and the searches each is for; searches
/// with no scene are left out.
#[expect(clippy::too_many_arguments, reason = "each argument is a separate setting of the one call")]
fn composites(
    app: &RustGisApp,
    found: &[(usize, Vec<Scene>)],
    ds: Dataset,
    per: usize,
    base: &str,
    labels: &[String],
    taken: &mut Vec<String>,
    extra: Option<Extra>,
) -> Result<(Vec<String>, Vec<crate::rslab::Step>, Vec<usize>), String> {
    let cell = app.ui.rslab.cell.max(ds.cell());
    let mut sorted: Vec<&(usize, Vec<Scene>)> = found.iter().collect();
    sorted.sort_by_key(|f| f.0);
    let (mut names, mut steps, mut which) = (Vec::new(), Vec::new(), Vec::new());
    for (k, scenes) in sorted {
        let mut s = scenes.clone();
        let best_cover = s.iter().map(|x| x.cover).fold(0.0, f64::max);
        s.retain(|x| x.cover >= (best_cover * 0.8).min(80.0));
        s.sort_by(|a, b| a.cloud.total_cmp(&b.cloud));
        s.truncate(per);
        if s.is_empty() {
            continue;
        }
        let label = labels.get(*k).cloned().unwrap_or_else(|| k.to_string());
        let name = unique(app, &format!("{base}_{label}"), taken);
        steps.extend(match extra {
            Some(e) => crate::rslab::composite_steps_extra(app, ds, &s, cell, s.len() > 1, &name, Some(e))?,
            None => crate::rslab::composite_steps_named(app, ds, &s, cell, s.len() > 1, &name)?,
        });
        names.push(name);
        which.push(*k);
    }
    Ok((names, steps, which))
}

/// Up to `n` single dates of `scenes`, spread through the period: the names, the steps and the
/// dates (YYYY-MM-DD).
fn singles(
    app: &RustGisApp,
    scenes: &[Scene],
    ds: Dataset,
    n: usize,
    cell: f64,
    base: &str,
    taken: &mut Vec<String>,
) -> Result<(Vec<String>, Vec<crate::rslab::Step>, Vec<String>), String> {
    let mut usable = scenes.to_vec();
    if ds.optical() {
        let best_cover = usable.iter().map(|x| x.cover).fold(0.0, f64::max);
        usable.retain(|x| x.cover >= (best_cover * 0.8).min(80.0) && x.cloud <= 60.0);
    }
    let chosen = spread(&usable, n);
    let (mut names, mut steps, mut dates) = (Vec::new(), Vec::new(), Vec::new());
    for (k, scene) in chosen.iter().enumerate() {
        let name = unique(app, &format!("{base}_{:02}", k + 1), taken);
        steps.extend(crate::rslab::composite_steps_named(app, ds, std::slice::from_ref(scene), cell, false, &name)?);
        names.push(name);
        dates.push(scene.date.get(..10).unwrap_or(&scene.date).to_string());
    }
    Ok((names, steps, dates))
}

/// The years written in `text` ("2017, 2019 2021"), in order, at most 12.
fn years_in(text: &str) -> Vec<i64> {
    let mut y: Vec<i64> =
        text.split(|c: char| !c.is_ascii_digit()).filter_map(|t| t.parse().ok()).filter(|y| (1982..=2100).contains(y)).collect();
    y.sort_unstable();
    y.dedup();
    y.truncate(12);
    y
}

/// The searches for each year's months (`months`, MM-DD to MM-DD).
fn yearly(years: &[i64], ds: Dataset, months: &(String, String)) -> Vec<(usize, Dataset, String, String)> {
    years.iter().enumerate().map(|(k, y)| (k, ds, format!("{y}-{}", months.0), format!("{y}-{}", months.1))).collect()
}

const NDVI: &str = "(b4 - b3) / (b4 + b3)";
const NBR: &str = "(b4 - b6) / (b4 + b6)";

// ------------------------------------------------------------------------------------ phenology

fn phenology_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "Each pixel's NDVI through the year, smoothed: when the crop greens up (start of season), peaks and is harvested (end), how long the season lasts and its growth (the integral, which follows yield).",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_ph").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Year"));
        ui.add(egui::DragValue::new(&mut a.ph_year).range(2015.0..=2030.0).speed(0.05).fixed_decimals(0));
        ui.end_row();
        ui.label(tl!("Dates used"));
        ui.add(egui::DragValue::new(&mut a.ph_dates).range(6.0..=40.0).speed(0.1).fixed_decimals(0));
        ui.end_row();
    });
    if ui.add_enabled(free, egui::Button::new(tl!("Map the Phenology"))).clicked() {
        let y = app.ui.rslab.apps.ph_year.round() as i64;
        let ds = optical_of(app);
        start(app, Job::Phenology, vec![(0, ds, format!("{y}-01-01"), format!("{y}-12-31"))]);
    }
}

fn build_phenology(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let ds = optical_of(app);
    let (n, y) = (app.ui.rslab.apps.ph_dates.round() as usize, app.ui.rslab.apps.ph_year.round() as i64);
    let scenes = found.iter().find(|f| f.0 == 0).map(|f| f.1.clone()).unwrap_or_default();
    let mut taken = Vec::new();
    let cell = app.ui.rslab.cell.max(ds.cell());
    let (layers, mut steps, dates) = match singles(app, &scenes, ds, n, cell, &format!("lee_ph_{y}"), &mut taken) {
        Ok(x) => x,
        Err(e) => return say(app, false, e),
    };
    if layers.len() < 6 {
        return say(
            app,
            false,
            crate::i18n::fmt(
                "Only {n} clear dates in {y}: phenology needs at least 6.",
                &[("n", &layers.len().to_string()), ("y", &y.to_string())],
            ),
        );
    }
    let out = unique(app, &format!("Phenology_{y}"), &mut taken);
    steps.push(kept(
        "raster.timeSeries",
        json!({"layers": layers, "method": "phenology", "expression": NDVI, "dates": dates, "name": out}),
        &out,
        "phenology",
    ));
    steps.push(step("layer.remove", json!({"layer": layers})));
    let done = crate::i18n::fmt(
        "{name} is ready: start, peak and end of season (days of the year), peak NDVI, length and integral.",
        &[("name", &out)],
    );
    crate::rslab::start_chain(app, tl!("Crop phenology").to_string(), steps, done);
}

// ------------------------------------------------------------------------------------ tree crops

fn trees_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Cashew, mango and rubber look alike on one date. They differ by season (rubber sheds its leaves in the dry season, cashew flowers early) and by texture (rows of crowns). Build a multi-season stack, add texture, then classify objects with Random Forest.",
    );
    ui.label(egui::RichText::new(tl!("1 A multi-season stack")).strong());
    crate::rstools::seasons_ui(app, ui);
    ui.label(egui::RichText::new(tl!("2 Set up the classification for tree crops")).strong());
    if ui
        .button(tl!("Objects (multiresolution) + texture + Random Forest"))
        .on_hover_text(tl!("Classifies objects with their spread, area and shape, by Random Forest; then opens 1 Data to add the texture"))
        .clicked()
    {
        let st = &mut app.ui.rslab;
        st.objects = true;
        st.seg_method = "multiresolution";
        st.seg_scale = 20.0;
        st.seg_features = true;
        st.stack_texture = true;
        st.method = "randomForest";
        st.step = 0;
    }
    note(
        ui,
        "Then: 1 Data, card 5 (texture) and card 6 (combine it with the image), and 3 Classify: draw training polygons of each tree crop and classify.",
    );
}

// ----------------------------------------------------------------------------------------- water

fn water_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "How often each pixel is under water through the period: permanent lakes and rivers, the Tonle Sap's seasonal flood plain, and rice fields flooded for a time.",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_water").num_columns(2).show(ui, |ui| {
        period(ui, "Period", &mut a.water_period, 86.0);
        ui.label(tl!("Dates used"));
        ui.add(egui::DragValue::new(&mut a.water_dates).range(4.0..=40.0).speed(0.1).fixed_decimals(0));
        ui.end_row();
    });
    ui.checkbox(&mut a.water_radar, tl!("Sentinel-1 radar (through clouds); else optical MNDWI"));
    if ui.add_enabled(free, egui::Button::new(tl!("Map Surface Water"))).clicked() {
        run_job(app, Job::Water);
    }
    if let Some(v) = crate::rslab::result(app, "water") {
        let text = crate::i18n::fmt(
            "Permanent water {p}, seasonal water {s}, from {n} dates.",
            &[
                ("p", &hectares(v["permanentHectares"].as_f64().unwrap_or(0.0))),
                ("s", &hectares(v["seasonalHectares"].as_f64().unwrap_or(0.0))),
                ("n", &v["dates"].to_string()),
            ],
        );
        ui.label(egui::RichText::new(text).strong());
    }
}

fn build_water(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let radar = app.ui.rslab.apps.water_radar;
    let ds = if radar { Dataset::Sentinel1 } else { optical_of(app) };
    let n = app.ui.rslab.apps.water_dates.round() as usize;
    let scenes = found.iter().find(|f| f.0 == 0).map(|f| f.1.clone()).unwrap_or_default();
    let mut taken = Vec::new();
    let cell = if radar { 20.0f64.max(app.ui.rslab.cell) } else { app.ui.rslab.cell.max(ds.cell()) };
    let (layers, mut steps, _) = match singles(app, &scenes, ds, n, cell, "lee_water", &mut taken) {
        Ok(x) => x,
        Err(e) => return say(app, false, e),
    };
    if layers.len() < 2 {
        return say(app, false, tl!("Fewer than 2 dates in the period over the area: widen it.").to_string());
    }
    let out = unique(app, "Surface_water", &mut taken);
    let p = if radar {
        json!({"layers": layers, "method": "water", "band": 1, "threshold": -16, "name": out})
    } else {
        json!({"layers": layers, "method": "water", "expression": "(b2 - b5) / (b2 + b5)", "threshold": 0, "name": out})
    };
    steps.push(kept("raster.timeSeries", p, &out, "water"));
    steps.push(step("layer.remove", json!({"layer": layers})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "Dry", "1": "Seasonal water", "2": "Permanent water"}, "colors": {"0": "#efebe0", "1": "#7fd3f7", "2": "#1c4fb0"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: permanent and seasonal water, and how often (%).", &[("name", &out)]);
    remember(app, Job::Water, &out);
    crate::rslab::start_chain(app, tl!("Surface water").to_string(), steps, done);
}

// ---------------------------------------------------------------------------------------- forest

fn forest_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "A dry-season image of every year; each pixel's NBR (the forest's moisture and structure) falling and staying down marks clearing, with the year it happened.",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_forest").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Years"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut a.forest_years.0).range(1985.0..=2030.0).speed(0.05).fixed_decimals(0));
            ui.label("–");
            ui.add(egui::DragValue::new(&mut a.forest_years.1).range(1986.0..=2030.0).speed(0.05).fixed_decimals(0));
        });
        ui.end_row();
        period(ui, "Months (MM-DD)", &mut a.months, 50.0);
        ui.label(tl!("Least fall of NBR"));
        ui.add(egui::DragValue::new(&mut a.forest_drop).range(0.05..=1.0).speed(0.005).fixed_decimals(2));
        ui.end_row();
    });
    note(ui, "Up to 12 years. Before 2017 choose Landsat in 1 Data.");
    if ui.add_enabled(free, egui::Button::new(tl!("Map Forest Loss"))).clicked() {
        run_job(app, Job::Forest);
    }
    if let Some(v) = crate::rslab::result(app, "forest") {
        ui.label(
            egui::RichText::new(crate::i18n::fmt("Cleared {ha}.", &[("ha", &hectares(v["lostHectares"].as_f64().unwrap_or(0.0)))]))
                .strong(),
        );
    }
}

fn year_list(app: &RustGisApp, job: Job) -> Vec<i64> {
    let a = &app.ui.rslab.apps;
    match job {
        Job::Forest => {
            let (y0, y1) = (a.forest_years.0.round() as i64, a.forest_years.1.round() as i64);
            let years: Vec<i64> = (y0.min(y1)..=y1.max(y0)).collect();
            if years.len() > 12 { years[years.len() - 12..].to_vec() } else { years }
        }
        _ => years_in(&a.urban_years),
    }
}

fn build_forest(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let years = year_list(app, Job::Forest);
    let labels: Vec<String> = years.iter().map(i64::to_string).collect();
    let ds = optical_of(app);
    let mut taken = Vec::new();
    let (layers, mut steps, which) = match composites(app, found, ds, 3, "lee_forest", &labels, &mut taken, None) {
        Ok(x) => x,
        Err(e) => return say(app, false, e),
    };
    if layers.len() < 3 {
        return say(app, false, tl!("Forest loss needs clear images in at least 3 years: widen the months or the years.").to_string());
    }
    let dates: Vec<String> = which.iter().filter_map(|k| labels.get(*k).cloned()).collect();
    let out = unique(
        app,
        &format!("Forest_loss_{}_{}", dates.first().cloned().unwrap_or_default(), dates.last().cloned().unwrap_or_default()),
        &mut taken,
    );
    let drop = app.ui.rslab.apps.forest_drop;
    steps.push(kept(
        "raster.timeSeries",
        json!({"layers": layers, "method": "breaks", "expression": NBR, "dates": dates, "threshold": drop, "name": out}),
        &out,
        "forest",
    ));
    steps.push(step("layer.remove", json!({"layer": layers})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "No loss", "1": "Loss"}, "colors": {"0": "#d8e8cf", "1": "#d7301f"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: cleared or not, the year (band 2) and how much NBR fell (band 3).", &[("name", &out)]);
    remember(app, Job::Forest, &out);
    crate::rslab::start_chain(app, tl!("Forest loss").to_string(), steps, done);
}

// ------------------------------------------------------------------------------------------ burn

fn burn_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "NBR before the fire less NBR after (dNBR): burned land loses its green and its moisture. Classes by the USGS's severity limits: low (over 0.1), moderate-low (0.27), moderate-high (0.44), high (0.66).",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_burn").num_columns(2).show(ui, |ui| {
        period(ui, "Before the fire", &mut a.burn_pre, 86.0);
        period(ui, "After the fire", &mut a.burn_post, 86.0);
    });
    if ui.add_enabled(free, egui::Button::new(tl!("Map Burned Area"))).clicked() {
        run_job(app, Job::Burn);
    }
}

fn build_burn(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let ds = optical_of(app);
    let mut taken = Vec::new();
    let labels = vec!["before".to_string(), "after".to_string()];
    let (layers, mut steps, which) = match composites(app, found, ds, 3, "lee_burn", &labels, &mut taken, None) {
        Ok(x) => x,
        Err(e) => return say(app, false, e),
    };
    if which != [0, 1] {
        return say(app, false, tl!("No clear image before or after the fire over the area: widen the periods.").to_string());
    }
    let both = unique(app, "lee_burn_both", &mut taken);
    steps.push(makes("raster.process", json!({"layer": layers[0], "operation": "stack", "layers": [layers[1]], "name": both}), &both));
    let dnbr = unique(app, "dNBR", &mut taken);
    steps.push(makes(
        "raster.function",
        json!({"layer": both, "function": "bandMath", "expression": "(b4 - b6) / (b4 + b6) - (b10 - b12) / (b10 + b12)", "name": dnbr}),
        &dnbr,
    ));
    let out = unique(app, "Burn_severity", &mut taken);
    steps.push(makes(
        "raster.function",
        json!({"layer": dnbr, "function": "remap", "ranges": [[-10, 0.1, 0], [0.1, 0.27, 1], [0.27, 0.44, 2], [0.44, 0.66, 3], [0.66, 10, 4]], "name": out}),
        &out,
    ));
    let mut temporary = layers.clone();
    temporary.push(both);
    steps.push(step("layer.remove", json!({"layer": temporary})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "Unburned", "1": "Low", "2": "Moderate-low", "3": "Moderate-high", "4": "High"},
            "colors": {"0": "#e5efd8", "1": "#fde68a", "2": "#f59e0b", "3": "#dc4a1d", "4": "#7f1d1d"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: burn severity from dNBR (kept beside it).", &[("name", &out)]);
    remember(app, Job::Burn, &out);
    crate::rslab::start_chain(app, tl!("Burned area").to_string(), steps, done);
}

// ----------------------------------------------------------------------------------------- urban

fn urban_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "A dry-season image for each year given; land counts as built up where the built-up index (NDBI − NDVI) is over 0, and the year it became so and stayed is mapped: the rings of a town's growth.",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_urban").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Years"));
        ui.add(egui::TextEdit::singleline(&mut a.urban_years).desired_width(180.0));
        ui.end_row();
        period(ui, "Months (MM-DD)", &mut a.months, 50.0);
    });
    if ui.add_enabled(free, egui::Button::new(tl!("Map Urban Growth"))).clicked() {
        run_job(app, Job::Urban);
    }
    if let Some(v) = crate::rslab::result(app, "urban") {
        let text = crate::i18n::fmt(
            "Built up at the start {a}, newly built {b}.",
            &[("a", &hectares(v["startHectares"].as_f64().unwrap_or(0.0))), ("b", &hectares(v["newHectares"].as_f64().unwrap_or(0.0)))],
        );
        ui.label(egui::RichText::new(text).strong());
    }
}

fn build_urban(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let years = year_list(app, Job::Urban);
    let labels: Vec<String> = years.iter().map(i64::to_string).collect();
    let ds = optical_of(app);
    let mut taken = Vec::new();
    let (layers, mut steps, which) = match composites(app, found, ds, 3, "lee_urban", &labels, &mut taken, None) {
        Ok(x) => x,
        Err(e) => return say(app, false, e),
    };
    if layers.len() < 2 {
        return say(app, false, tl!("Urban growth needs clear images in at least 2 of the years.").to_string());
    }
    let dates: Vec<String> = which.iter().filter_map(|k| labels.get(*k).cloned()).collect();
    let out = unique(app, &format!("Urban_growth_{}", dates.last().cloned().unwrap_or_default()), &mut taken);
    let bu = "(b5 - b4) / (b5 + b4) - (b4 - b3) / (b4 + b3)";
    steps.push(kept(
        "raster.timeSeries",
        json!({"layers": layers, "method": "onset", "expression": bu, "dates": dates, "threshold": 0, "name": out}),
        &out,
        "urban",
    ));
    steps.push(step("layer.remove", json!({"layer": layers})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"0": "Not built up", "1": "Built up at the start", "2": "Newly built up"}, "colors": {"0": "#eef0e6", "1": "#6b7280", "2": "#e11d48"}}),
    ));
    let done = crate::i18n::fmt("{name} is ready: built up at the start, newly built, and the year (band 2).", &[("name", &out)]);
    remember(app, Job::Urban, &out);
    crate::rslab::start_chain(app, tl!("Urban growth").to_string(), steps, done);
}

// ------------------------------------------------------------------------------------------ heat

fn heat_ui(app: &mut RustGisApp, ui: &mut Ui, free: bool) {
    note(
        ui,
        "Land surface temperature from Landsat's thermal band in °C, and where it stands out from the area's mean: hot spots of roofs and roads, cool parks, water and trees.",
    );
    let a = &mut app.ui.rslab.apps;
    egui::Grid::new("rsapps_heat").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Year"));
        ui.add(egui::DragValue::new(&mut a.heat_year).range(1985.0..=2030.0).speed(0.05).fixed_decimals(0));
        ui.end_row();
        period(ui, "Months (MM-DD)", &mut a.months, 50.0);
    });
    if ui.add_enabled(free, egui::Button::new(tl!("Map Heat Islands"))).clicked() {
        let y = app.ui.rslab.apps.heat_year.round() as i64;
        let q = yearly(&[y], landsat_of(app), &app.ui.rslab.apps.months.clone());
        start(app, Job::Heat, q);
    }
    if let Some(v) = crate::rslab::result(app, "heat") {
        let text = crate::i18n::fmt(
            "Mean {m} °C, standard deviation {s} °C.",
            &[("m", &format!("{:.1}", v["mean"].as_f64().unwrap_or(0.0))), ("s", &format!("{:.1}", v["sd"].as_f64().unwrap_or(0.0)))],
        );
        ui.label(egui::RichText::new(text).strong());
    }
}

fn build_heat(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let ds = landsat_of(app);
    let y = app.ui.rslab.apps.heat_year.round() as i64;
    let mut taken = Vec::new();
    let (layers, mut steps, _) = match composites(app, found, ds, 3, "lee_lst", &[y.to_string()], &mut taken, Some(Extra::Thermal)) {
        Ok(x) => x,
        Err(e) => return say(app, false, e),
    };
    let Some(lst) = layers.first().cloned() else {
        return say(app, false, tl!("No clear Landsat image in those months over the area: widen them.").to_string());
    };
    let celsius = unique(app, &format!("LST_{y}_C"), &mut taken);
    steps.push(makes(
        "raster.function",
        json!({"layer": lst, "function": "bandMath", "expression": "b1 - 273.15", "name": celsius}),
        &celsius,
    ));
    let out = unique(app, &format!("Heat_islands_{y}"), &mut taken);
    steps.push(kept("raster.timeSeries", json!({"layers": [celsius], "method": "zscore", "name": out}), &out, "heat"));
    steps.push(step("layer.remove", json!({"layer": layers})));
    steps.push(step(
        "raster.classNames",
        json!({"layer": out, "names": {"1": "Much cooler", "2": "Cooler", "3": "Usual", "4": "Warmer", "5": "Hot spot"},
            "colors": {"1": "#2c7bb6", "2": "#abd9e9", "3": "#ffffbf", "4": "#fdae61", "5": "#d7191c"}}),
    ));
    let done = crate::i18n::fmt(
        "{name} is ready: heat classes by the standard score, beside the temperature in °C ({lst}).",
        &[("name", &out), ("lst", &celsius)],
    );
    crate::rslab::start_chain(app, tl!("Urban heat islands").to_string(), steps, done);
}

// ------------------------------------------------------------------------------------- batch 3

/// A raster chooser that starts on `default` when empty.
fn raster_pick(
    app: &mut RustGisApp,
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: fn(&mut crate::rslab::State) -> &mut String,
    default: &str,
) {
    let rs = crate::rslab::rasters(app);
    let v = value(&mut app.ui.rslab);
    if v.is_empty() {
        *v = default.to_string();
    }
    crate::rslab::pick(ui, id, label, value(&mut app.ui.rslab), &rs);
}

fn has_layer(app: &RustGisApp, name: &str) -> bool {
    !name.is_empty() && app.session.map().layer_by_name(name).is_some()
}

fn timeseries_class_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Classify a temporal stack (1 Data, card 4, or the multi-season stack) with Random Forest: the classes are told apart by how they change through the year, and Random Forest shows which bands and dates mattered most (band importance).",
    );
    let latest = crate::rslab::rasters(app)
        .into_iter()
        .rev()
        .find(|n| n.contains("_temporal") || n.contains("_stack") || n.contains("_seasons_"))
        .unwrap_or_default();
    raster_pick(app, ui, "rsapps_ts_img", "Stack", |s| &mut s.apps.ts_image, &latest);
    let image = app.ui.rslab.apps.ts_image.clone();
    if ui.add_enabled(has_layer(app, &image), egui::Button::new(tl!("Classify It in 3 Classify (Random Forest)"))).clicked() {
        let st = &mut app.ui.rslab;
        st.image = image;
        st.method = "randomForest";
        st.objects = false;
        st.step = 2;
    }
}

fn sharpen_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Sharpen coarse bands with a sharper one: Sentinel-2's 20 m SWIR bands with its 10 m NIR (band 4 of a LEE image), or any image with a panchromatic band added from elsewhere. High-pass filtering keeps the colours; Brovey gives crisper but shifted colours.",
    );
    let image = app.ui.rslab.image.clone();
    raster_pick(app, ui, "rsapps_ps_img", "Image", |s| &mut s.apps.ps_image, &image);
    let rs = crate::rslab::rasters(app);
    let a = &mut app.ui.rslab.apps;
    ui.horizontal(|ui| {
        ui.label(tl!("Sharp band from"));
        let own = tl!("The image itself").to_string();
        egui::ComboBox::from_id_salt("rsapps_ps_pan")
            .selected_text(if a.ps_pan.is_empty() { own.clone() } else { a.ps_pan.clone() })
            .width(170.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut a.ps_pan, String::new(), own.as_str());
                for r in &rs {
                    ui.selectable_value(&mut a.ps_pan, r.clone(), r.as_str());
                }
            });
        ui.label(tl!("band"));
        ui.add(egui::DragValue::new(&mut a.ps_pan_band).range(1.0..=64.0).speed(0.05).fixed_decimals(0));
    });
    ui.checkbox(&mut a.ps_brovey, tl!("Brovey (else high-pass filter)"));
    let a = &app.ui.rslab.apps;
    let (img, pan, band, brovey) = (a.ps_image.clone(), a.ps_pan.clone(), a.ps_pan_band.round() as u64, a.ps_brovey);
    if ui.add_enabled(has_layer(app, &img) && !busy(app), egui::Button::new(tl!("Sharpen"))).clicked() {
        let out = crate::rslab::fresh(app, &format!("{img}_sharpened"));
        let mut p = json!({"layer": img, "panBand": band, "method": if brovey { "brovey" } else { "hpf" }, "name": out});
        if !pan.is_empty() {
            p["pan"] = json!(pan);
        } else if crate::rslab::band_count(app, &img) >= 6 && band == 4 {
            // Sentinel-2's SWIR bands (20 m) by its NIR (10 m).
            p["bands"] = json!([5, 6]);
        }
        crate::rslab::start_chain(
            app,
            tl!("Pan-sharpening").to_string(),
            vec![makes("raster.pansharpen", p, &out)],
            crate::i18n::fmt("{name} is ready.", &[("name", &out)]),
        );
    }
}

fn topo_ui(app: &mut RustGisApp, ui: &mut Ui, area_ok: bool) {
    note(
        ui,
        "In the hills (the Cardamoms, Mondulkiri) slopes facing the sun look brighter than those facing away, though the forest is the same. The C-correction evens them out before classification, from an elevation model and the sun's angles of the scene (its metadata: sun azimuth and elevation).",
    );
    let image = app.ui.rslab.image.clone();
    raster_pick(app, ui, "rsapps_tc_img", "Image", |s| &mut s.apps.tc_image, &image);
    let rs = crate::rslab::rasters(app);
    let a = &mut app.ui.rslab.apps;
    ui.horizontal(|ui| {
        ui.label(tl!("Elevation model"));
        let download = tl!("Copernicus DEM (downloaded)").to_string();
        egui::ComboBox::from_id_salt("rsapps_tc_dem")
            .selected_text(if a.tc_dem.is_empty() { download.clone() } else { a.tc_dem.clone() })
            .width(190.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut a.tc_dem, String::new(), download.as_str());
                for r in &rs {
                    ui.selectable_value(&mut a.tc_dem, r.clone(), r.as_str());
                }
            });
    });
    egui::Grid::new("rsapps_tc").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Sun azimuth"));
        ui.add(egui::DragValue::new(&mut a.tc_sun.0).range(0.0..=360.0).speed(0.5).suffix("°"));
        ui.end_row();
        ui.label(tl!("Sun elevation"));
        ui.add(egui::DragValue::new(&mut a.tc_sun.1).range(1.0..=90.0).speed(0.5).suffix("°"));
        ui.end_row();
    });
    ui.checkbox(&mut a.tc_cosine, tl!("Cosine correction (else C-correction)"));
    let (img, dem) = (a.tc_image.clone(), a.tc_dem.clone());
    let ok = has_layer(app, &img) && !busy(app) && (has_layer(app, &dem) || (dem.is_empty() && area_ok));
    if ui.add_enabled(ok, egui::Button::new(tl!("Correct the Image"))).clicked() {
        if dem.is_empty() {
            start(app, Job::Topo, vec![(0, Dataset::Dem, String::new(), String::new())]);
        } else {
            let steps = vec![topo_step(app, &img, &dem)];
            crate::rslab::start_chain(
                app,
                tl!("Topographic correction").to_string(),
                steps,
                tl!("The image is corrected for the terrain.").to_string(),
            );
        }
    }
}

fn topo_step(app: &RustGisApp, image: &str, dem: &str) -> crate::rslab::Step {
    let a = &app.ui.rslab.apps;
    let out = crate::rslab::fresh(app, &format!("{image}_topocorrected"));
    makes(
        "raster.topoCorrect",
        json!({"layer": image, "dem": dem, "sunAzimuth": a.tc_sun.0, "sunElevation": a.tc_sun.1, "method": if a.tc_cosine { "cosine" } else { "c" }, "name": out}),
        &out,
    )
}

fn build_topo(app: &mut RustGisApp, found: &[(usize, Vec<Scene>)]) {
    let image = app.ui.rslab.apps.tc_image.clone();
    let tiles = found.iter().find(|f| f.0 == 0).map(|f| f.1.clone()).unwrap_or_default();
    let Some(dem_scene) = tiles.first() else {
        return say(app, false, tl!("The Copernicus DEM has no tile over the area: add a DEM of your own.").to_string());
    };
    let mut taken = Vec::new();
    let dem = unique(app, "lee_dem_topo", &mut taken);
    let mut steps =
        match crate::rslab::composite_steps_named(app, Dataset::Dem, std::slice::from_ref(dem_scene), Dataset::Dem.cell(), false, &dem) {
            Ok(s) => s,
            Err(e) => return say(app, false, e),
        };
    steps.push(topo_step(app, &image, &dem));
    steps.push(step("layer.remove", json!({"layer": [dem]})));
    crate::rslab::start_chain(
        app,
        tl!("Topographic correction").to_string(),
        steps,
        tl!("The image is corrected for the terrain.").to_string(),
    );
}

fn library_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Keep each class's spectral signature in KHGIS's signature library, from your training polygons, and classify any later image by matching its pixels to them: no new training needed for the next year or the next province.",
    );
    let image = app.ui.rslab.image.clone();
    raster_pick(app, ui, "rsapps_lib_img", "Image", |s| &mut s.apps.lib_image, &image);
    let img = app.ui.rslab.apps.lib_image.clone();
    let (training, field) = (app.ui.rslab.training.clone(), app.ui.rslab.class_field.clone());
    ui.horizontal_wrapped(|ui| {
        let can_save = has_layer(app, &img) && has_layer(app, &training) && !field.is_empty();
        if ui
            .add_enabled(can_save, egui::Button::new(tl!("Save the Training Classes to the Library")))
            .on_hover_text(tl!("Each class of the training polygons (3 Classify), its mean signature over this image"))
            .clicked()
            && crate::rslab::now(
                app,
                "raster.signatureLibrary",
                json!({"action": "save", "layer": img, "training": training, "classField": field}),
            )
            .is_some()
        {
            say(app, true, tl!("The training classes' signatures are saved in the library.").to_string());
        }
        if ui.add_enabled(has_layer(app, &img) && !busy(app), egui::Button::new(tl!("Classify with the Library"))).clicked() {
            let out = crate::rslab::fresh(app, &format!("{img}_library"));
            app.ui.rslab.class_map = out.clone();
            crate::rslab::start_chain(
                app,
                tl!("Spectral library matching").to_string(),
                // Not a background command: it runs as a step of its own.
                vec![step("raster.classifyLibrary", json!({"layer": img, "name": out}))],
                crate::i18n::fmt("{name} is ready: each pixel the library's nearest signature.", &[("name", &out)]),
            );
        }
    });
}

fn insar_ui(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        "Add a Sentinel-1 InSAR product first: a displacement or velocity GeoTIFF from ASF HyP3 (hyp3.asf.alaska.edu) or from your InSAR processing. The hot spots are where the ground moves much more than around it: sinking (subsidence, cavities) or rising.",
    );
    raster_pick(app, ui, "rsapps_insar", "Displacement or velocity", |s| &mut s.apps.insar_layer, "");
    let layer = app.ui.rslab.apps.insar_layer.clone();
    if ui.add_enabled(has_layer(app, &layer) && !busy(app), egui::Button::new(tl!("Find the Hot Spots"))).clicked() {
        let out = crate::rslab::fresh(app, &format!("{layer}_hotspots"));
        let steps = vec![
            kept("raster.timeSeries", json!({"layers": [layer], "method": "zscore", "name": out}), &out, "insar"),
            step(
                "raster.classNames",
                json!({"layer": out, "names": {"1": "Much lower (sinking)", "2": "Lower", "3": "Usual", "4": "Higher", "5": "Much higher (rising)"},
                    "colors": {"1": "#b2182b", "2": "#ef8a62", "3": "#f7f7f7", "4": "#67a9cf", "5": "#2166ac"}}),
            ),
        ];
        crate::rslab::start_chain(
            app,
            tl!("InSAR hot spots").to_string(),
            steps,
            crate::i18n::fmt("{name} is ready: ground movement by its standard score.", &[("name", &out)]),
        );
    }
    if let Some(v) = crate::rslab::result(app, "insar") {
        ui.label(crate::i18n::fmt(
            "Mean {m}, standard deviation {s} (the layer's units).",
            &[("m", &format!("{:.4}", v["mean"].as_f64().unwrap_or(0.0))), ("s", &format!("{:.4}", v["sd"].as_f64().unwrap_or(0.0)))],
        ));
    }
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
        Job::Water if app.ui.rslab.apps.water_radar => Dataset::Sentinel1,
        Job::Heat => landsat_of(app),
        Job::Topo => Dataset::Dem,
        Job::Drought => {
            if matches!(app.ui.rslab.dataset, Dataset::Landsat89 | Dataset::Landsat47) {
                app.ui.rslab.dataset
            } else {
                Dataset::Sentinel2
            }
        }
        _ => optical_of(app),
    };
    let mut i = 0;
    while i < app.ui.rslab.apps.search.len() {
        let landed = app.ui.rslab.apps.search[i].1.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(r) = landed else {
            i += 1;
            continue;
        };
        let (k, _) = app.ui.rslab.apps.search.remove(i);
        // Rice's second search is Sentinel-2's, its third WorldCover's.
        let d = match (job, k) {
            (Job::Rice, 1) => Dataset::Sentinel2,
            (Job::Rice, 2) => Dataset::WorldCover,
            _ => ds,
        };
        match r.and_then(|b| crate::rslab::scenes(d, &b)) {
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
            Job::Phenology => build_phenology(app, &found),
            Job::Water => build_water(app, &found),
            Job::Forest => build_forest(app, &found),
            Job::Burn => build_burn(app, &found),
            Job::Urban => build_urban(app, &found),
            Job::Heat => build_heat(app, &found),
            Job::Topo => build_topo(app, &found),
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
