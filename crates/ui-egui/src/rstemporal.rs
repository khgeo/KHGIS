//! LEE RS Lab's temporal stack (1 Data): many dates of Sentinel-2 or Landsat over the study area,
//! reduced to each pixel's temporal metrics (median, P20 and P80 composites, spread, temporal
//! NDVI), with spectral indices, Sentinel-1 radar (fusion) and terrain as extra bands, ready to
//! classify, as land-cover workflows in Earth Engine build them.

use egui::Ui;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{Dataset, Extra, Scene, makes, say, step};

/// What an index reads: the image's six reflectance bands (b1 Blue … b6 SWIR2), Sentinel-2's
/// red-edge bands too (downloaded for it as b7 B05, b8 B06, b9 B07), or Sentinel-1's VV and VH
/// in decibels (b1, b2).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reads {
    Optical,
    RedEdge,
    Radar,
}

/// The spectral indices offered: name, what it shows, formula and what it reads.
pub(crate) const INDICES: &[(&str, &str, &str, Reads)] = &[
    ("NDVI", "Vegetation", "(b4 - b3) / (b4 + b3)", Reads::Optical),
    ("GNDVI", "Chlorophyll", "(b4 - b2) / (b4 + b2)", Reads::Optical),
    ("EVI", "Dense vegetation", "2.5 * (b4 - b3) / (b4 + 6 * b3 - 7.5 * b1 + 1)", Reads::Optical),
    ("EVI2", "Vegetation (no blue band)", "2.5 * (b4 - b3) / (b4 + 2.4 * b3 + 1)", Reads::Optical),
    ("SAVI", "Vegetation on bare soil", "1.5 * (b4 - b3) / (b4 + b3 + 0.5)", Reads::Optical),
    ("MSAVI", "Sparse vegetation", "(2 * b4 + 1 - sqrt((2 * b4 + 1) ^ 2 - 8 * (b4 - b3))) / 2", Reads::Optical),
    ("OSAVI", "Vegetation, soil adjusted", "(b4 - b3) / (b4 + b3 + 0.16)", Reads::Optical),
    ("ARVI", "Vegetation through haze", "(b4 - (2 * b3 - b1)) / (b4 + (2 * b3 - b1))", Reads::Optical),
    ("VARI", "Green cover from visible bands", "(b2 - b3) / (b2 + b3 - b1)", Reads::Optical),
    ("GCVI", "Green chlorophyll", "b4 / b2 - 1", Reads::Optical),
    ("NDWI", "Open water", "(b2 - b4) / (b2 + b4)", Reads::Optical),
    ("MNDWI", "Water near towns", "(b2 - b5) / (b2 + b5)", Reads::Optical),
    ("NDMI", "Moisture in plants", "(b4 - b5) / (b4 + b5)", Reads::Optical),
    ("AWEI_NSH", "Water (no shadow)", "4 * (b2 - b5) - (0.25 * b4 + 2.75 * b6)", Reads::Optical),
    ("AWEI_SH", "Water (with shadow)", "b1 + 2.5 * b2 - 1.5 * (b4 + b5) - 0.25 * b6", Reads::Optical),
    ("WRI", "Water ratio", "(b2 + b3) / (b4 + b5)", Reads::Optical),
    ("NDBI", "Built-up areas", "(b5 - b4) / (b5 + b4)", Reads::Optical),
    ("UI", "Urban areas", "(b6 - b4) / (b6 + b4)", Reads::Optical),
    (
        "IBI",
        "Built-up, index-based",
        "(2 * b5 / (b5 + b4) - (b4 / (b4 + b3) + b2 / (b2 + b5))) / (2 * b5 / (b5 + b4) + (b4 / (b4 + b3) + b2 / (b2 + b5)))",
        Reads::Optical,
    ),
    ("BSI", "Bare soil", "((b5 + b3) - (b4 + b1)) / ((b5 + b3) + (b4 + b1))", Reads::Optical),
    ("NBR", "Burned areas", "(b4 - b6) / (b4 + b6)", Reads::Optical),
    // Tasselled cap for surface reflectance (Baig et al. 2014, Landsat 8 OLI).
    (
        "TCB",
        "Brightness (tasselled cap)",
        "0.3029 * b1 + 0.2786 * b2 + 0.4733 * b3 + 0.5599 * b4 + 0.508 * b5 + 0.1872 * b6",
        Reads::Optical,
    ),
    (
        "TCG",
        "Greenness (tasselled cap)",
        "-0.2941 * b1 - 0.243 * b2 - 0.5424 * b3 + 0.7276 * b4 + 0.0713 * b5 - 0.1608 * b6",
        Reads::Optical,
    ),
    ("TCW", "Wetness (tasselled cap)", "0.1511 * b1 + 0.1973 * b2 + 0.3283 * b3 + 0.3407 * b4 - 0.7117 * b5 - 0.4559 * b6", Reads::Optical),
    ("NDRE1", "Red edge 1 (crop health)", "(b4 - b7) / (b4 + b7)", Reads::RedEdge),
    ("NDRE2", "Red edge 2", "(b4 - b8) / (b4 + b8)", Reads::RedEdge),
    ("CIRE", "Chlorophyll, red edge", "b4 / b7 - 1", Reads::RedEdge),
    ("VH_VV", "Radar ratio (dB)", "b2 - b1", Reads::Radar),
    ("RVI", "Radar vegetation index", "4 * 10 ^ (b2 / 10) / (10 ^ (b1 / 10) + 10 ^ (b2 / 10))", Reads::Radar),
    ("RFDI", "Radar forest degradation", "(10 ^ (b1 / 10) - 10 ^ (b2 / 10)) / (10 ^ (b1 / 10) + 10 ^ (b2 / 10))", Reads::Radar),
];

/// The important bands preset's indices (as each date's median).
const PRESET: [&str; 6] = ["EVI", "NDWI", "MNDWI", "NDMI", "NDBI", "BSI"];

/// Temporal NDVI's metrics.
const NDVI_METRICS: [&str; 4] = ["mean", "std", "p20", "p80"];

/// The searches: the optical dates, Sentinel-1 and the elevation model.
const OPTICAL: usize = 0;
const RADAR: usize = 1;
const TERRAIN: usize = 2;

/// The stack's settings and the searches under way.
pub struct Temporal {
    pub dates: f64,
    pub median: bool,
    pub percentiles: bool,
    pub std: bool,
    pub ndvi: bool,
    pub terrain: bool,
    pub fusion: bool,
    /// Landsat's surface temperature (kelvin), its median across the dates.
    pub lst: bool,
    pub preset: bool,
    pub indices: Vec<String>,
    pub custom: Vec<(String, String)>,
    pub custom_name: String,
    pub custom_expr: String,
    pub(crate) search: Vec<(usize, crate::rslab::Answer)>,
    pub(crate) found: Vec<(usize, Vec<Scene>)>,
}

impl Default for Temporal {
    fn default() -> Self {
        Temporal {
            dates: 6.0,
            median: true,
            percentiles: true,
            std: false,
            ndvi: true,
            terrain: false,
            fusion: false,
            lst: false,
            preset: false,
            indices: vec!["NDVI".into(), "NDWI".into()],
            custom: Vec::new(),
            custom_name: String::new(),
            custom_expr: String::new(),
            search: Vec::new(),
            found: Vec::new(),
        }
    }
}

impl Temporal {
    /// The band metrics asked for, as `raster.temporal` takes them.
    fn metrics(&self) -> Vec<&'static str> {
        let mut m = Vec::new();
        if self.median {
            m.push("median");
        }
        if self.percentiles {
            m.extend(["p20", "p80"]);
        }
        if self.std {
            m.push("std");
        }
        m
    }

    /// Whether each date needs its red-edge bands (Sentinel-2, a red-edge index ticked).
    fn red_edge(&self, ds: Dataset) -> bool {
        ds == Dataset::Sentinel2 && INDICES.iter().any(|i| i.3 == Reads::RedEdge && self.indices.iter().any(|n| n == i.0))
    }

    /// Whether each date needs its thermal band (Landsat, LST ticked).
    fn thermal(&self, ds: Dataset) -> bool {
        self.lst && matches!(ds, Dataset::Landsat89 | Dataset::Landsat47)
    }

    /// The optical indices, each with its metrics (median as an extra band; NDVI's temporal
    /// metrics too), then LST and the custom ones.
    fn optical_indices(&self, ds: Dataset) -> Vec<Value> {
        let mut out = Vec::new();
        for (name, _, expr, reads) in INDICES {
            let usable = match reads {
                Reads::Optical => true,
                Reads::RedEdge => ds == Dataset::Sentinel2,
                Reads::Radar => false,
            };
            if !usable {
                continue;
            }
            let mut metrics: Vec<&str> = Vec::new();
            if self.indices.iter().any(|i| i == name) {
                metrics.push("median");
            }
            if *name == "NDVI" && self.ndvi {
                metrics.extend(NDVI_METRICS);
            }
            if !metrics.is_empty() {
                out.push(json!({"name": name, "expression": expr, "metrics": metrics}));
            }
        }
        if self.thermal(ds) {
            // The thermal band follows the six reflectance bands.
            out.push(json!({"name": "LST", "expression": "b7", "metrics": ["median"]}));
        }
        for (name, expr) in &self.custom {
            out.push(json!({"name": name, "expression": expr, "metrics": ["median"]}));
        }
        out
    }

    /// How many bands the stack will have.
    fn band_count(&self, ds: Dataset) -> usize {
        let optical: usize = self.optical_indices(ds).iter().filter_map(|i| i["metrics"].as_array().map(Vec::len)).sum();
        let radar = if self.fusion { 2 + self.radar_indices().len() } else { 0 };
        6 * self.metrics().len() + optical + radar + if self.terrain { 2 } else { 0 }
    }

    fn radar_indices(&self) -> Vec<(&'static str, &'static str)> {
        INDICES.iter().filter(|i| i.3 == Reads::Radar && self.indices.iter().any(|n| n == i.0)).map(|i| (i.0, i.2)).collect()
    }

    /// The important bands: P20 and P80 of every band, temporal NDVI, six indices and terrain,
    /// and no median composite.
    fn apply_preset(&mut self) {
        self.median = false;
        self.percentiles = true;
        self.std = false;
        self.ndvi = true;
        self.terrain = true;
        self.indices = PRESET.iter().map(|s| s.to_string()).collect();
        if self.fusion {
            self.indices.push("VH_VV".into());
        }
    }
}

/// 1 Data's card: the dates, the metrics and extra bands, and Build.
pub fn temporal_ui(app: &mut RustGisApp, ui: &mut Ui) {
    let ds = app.ui.rslab.dataset;
    if !ds.optical() {
        ui.label(egui::RichText::new(tl!("Choose Sentinel-2 or Landsat in 2 Imagery and dates for a temporal stack.")).weak());
        return;
    }
    ui.label(
        egui::RichText::new(tl!(
            "Many dates between From and To (2 Imagery and dates), each pixel summed up across them: crops, forest and water differ more through the year than on any one date."
        ))
        .weak(),
    );
    let busy = crate::rstools::seasons_busy(app) || !app.ui.rslab.temporal.search.is_empty();
    let landsat = matches!(ds, Dataset::Landsat89 | Dataset::Landsat47);
    let tm = &mut app.ui.rslab.temporal;
    ui.horizontal(|ui| {
        ui.label(tl!("Dates used (the clearest)"));
        ui.add(egui::DragValue::new(&mut tm.dates).range(2.0..=24.0).speed(0.05).fixed_decimals(0))
            .on_hover_text(tl!("Each date is downloaded: more dates, better metrics, a longer download"));
    });
    ui.label(egui::RichText::new(tl!("Temporal metrics & extra bands")).strong());
    let before = tm.preset;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_enabled(!tm.preset, egui::Checkbox::new(&mut tm.median, tl!("Median composite (per band)")));
        ui.add_enabled(!tm.preset, egui::Checkbox::new(&mut tm.percentiles, tl!("P20 + P80 percentile composites (per band)")));
        ui.add_enabled(!tm.preset, egui::Checkbox::new(&mut tm.std, tl!("Per-band StdDev (temporal variability)")));
        ui.add_enabled(!tm.preset, egui::Checkbox::new(&mut tm.ndvi, tl!("Temporal NDVI (mean/std/p20/p80)")));
        ui.add_enabled(!tm.preset, egui::Checkbox::new(&mut tm.terrain, tl!("Terrain: Copernicus DEM elevation + slope")));
        ui.add_enabled(landsat, egui::Checkbox::new(&mut tm.lst, tl!("Landsat LST (Kelvin)")))
            .on_hover_text(tl!(
                "Land surface temperature from Landsat's thermal band, each date's, then its median: towns, bare soil and water stand out"
            ))
            .on_disabled_hover_text(tl!("Choose Landsat in 2 Imagery and dates"));
        ui.checkbox(&mut tm.fusion, tl!("Sentinel-1 VV + VH (optical and radar fusion)")).on_hover_text(tl!(
            "The median of Sentinel-1's dates in the same period: radar sees through clouds and tells rice, forest and water apart"
        ));
        ui.checkbox(
            &mut tm.preset,
            tl!("Important bands preset (about 25 bands): ticks the needed metrics and indices and drops the rest"),
        );
    });
    if tm.preset && !before {
        tm.apply_preset();
    }
    ui.label(egui::RichText::new(tl!("Spectral indices (added as extra bands)")).strong());
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if ui.small_button(tl!("Select all")).clicked() {
                tm.indices = INDICES
                    .iter()
                    .filter(|i| {
                        i.3 == Reads::Optical || (i.3 == Reads::Radar && tm.fusion) || (i.3 == Reads::RedEdge && ds == Dataset::Sentinel2)
                    })
                    .map(|i| i.0.to_string())
                    .collect();
            }
            if ui.small_button(tl!("Select none")).clicked() {
                tm.indices.clear();
            }
        });
        let fusion = tm.fusion;
        egui::Grid::new("rslab_tm_indices").num_columns(3).spacing([10.0, 2.0]).show(ui, |ui| {
            for (k, (name, what, _, reads)) in INDICES.iter().enumerate() {
                let usable = match reads {
                    Reads::Optical => true,
                    Reads::RedEdge => ds == Dataset::Sentinel2,
                    Reads::Radar => fusion,
                };
                let mut on = usable && tm.indices.iter().any(|i| i == name);
                let why = match reads {
                    Reads::RedEdge => tl!("Sentinel-2 only: its red-edge bands are downloaded for these").to_string(),
                    _ => tl!("Tick Sentinel-1 VV + VH (fusion) first").to_string(),
                };
                if ui
                    .add_enabled(usable, egui::Checkbox::new(&mut on, *name))
                    .on_hover_text(tl!(what))
                    .on_disabled_hover_text(why)
                    .changed()
                {
                    tm.indices.retain(|i| i != name);
                    if on {
                        tm.indices.push(name.to_string());
                    }
                }
                if k % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tl!("Custom index"));
            ui.add(egui::TextEdit::singleline(&mut tm.custom_name).desired_width(70.0).hint_text(tl!("Name")));
            ui.add(egui::TextEdit::singleline(&mut tm.custom_expr).desired_width(170.0).hint_text("(b4 - b5) / (b4 + b5)"))
                .on_hover_text(tl!("Band math over each date's bands: b1 Blue, b2 Green, b3 Red, b4 NIR, b5 SWIR1, b6 SWIR2"));
            let ok = !tm.custom_name.trim().is_empty() && !tm.custom_expr.trim().is_empty();
            if ui.add_enabled(ok, egui::Button::new(tl!("Add"))).clicked() {
                let name: String = tm.custom_name.trim().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
                // The expression is checked when the stack is built (a wrong one stops it, saying why).
                if !name.is_empty() {
                    tm.custom.retain(|c| c.0 != name);
                    tm.custom.push((name, tm.custom_expr.trim().to_string()));
                    tm.custom_name.clear();
                    tm.custom_expr.clear();
                }
            }
        });
        let mut drop = None;
        if tm.custom.is_empty() {
            ui.label(egui::RichText::new(tl!("No custom indices.")).weak().small());
        }
        for (k, (name, expr)) in tm.custom.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{name} = {expr}")).small());
                if ui.small_button("×").on_hover_text(tl!("Remove")).clicked() {
                    drop = Some(k);
                }
            });
        }
        if let Some(k) = drop {
            tm.custom.remove(k);
        }
    });
    let bands = tm.band_count(ds);
    let note = crate::i18n::fmt("{n} bands in the stack", &[("n", &bands.to_string())]);
    ui.label(egui::RichText::new(note).weak());
    let too_many = bands > 64;
    if too_many {
        ui.colored_label(egui::Color32::from_rgb(200, 80, 60), tl!("At most 64 bands: untick some metrics or indices."));
    }
    let can = bands > 0 && !too_many && !busy && crate::rslab::area_bbox(app).is_ok();
    if ui.add_enabled(can, egui::Button::new(tl!("Build Temporal Stack"))).clicked() {
        start(app);
    }
    if !app.ui.rslab.temporal.search.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tl!("Searching the dates…"));
        });
    }
}

fn start(app: &mut RustGisApp) {
    let bbox = match crate::rslab::area_bbox(app) {
        Ok(b) => b,
        Err(e) => return say(app, false, e),
    };
    let st = &mut app.ui.rslab;
    let (start, end, cloud, ds) = (st.start.clone(), st.end.clone(), st.cloud, st.dataset);
    let tm = &mut st.temporal;
    tm.found.clear();
    tm.search.clear();
    let mut wanted = vec![(OPTICAL, ds)];
    if tm.fusion {
        wanted.push((RADAR, Dataset::Sentinel1));
    }
    if tm.terrain {
        wanted.push((TERRAIN, Dataset::Dem));
    }
    for (k, d) in wanted {
        let url = crate::rslab::search_url(d, bbox, &start, &end, cloud.max(30.0));
        tm.search.push((k, crate::rslab::fetch(&url)));
    }
}

/// Collects the searches' answers each frame; when all are in, builds the stack.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    if app.ui.rslab.temporal.search.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(300));
    let ds = app.ui.rslab.dataset;
    let mut i = 0;
    while i < app.ui.rslab.temporal.search.len() {
        let landed = app.ui.rslab.temporal.search[i].1.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(r) = landed else {
            i += 1;
            continue;
        };
        let (k, _) = app.ui.rslab.temporal.search.remove(i);
        let d = match k {
            RADAR => Dataset::Sentinel1,
            TERRAIN => Dataset::Dem,
            _ => ds,
        };
        match r.and_then(|b| crate::rslab::scenes(d, &b)) {
            Ok(s) => app.ui.rslab.temporal.found.push((k, s)),
            Err(e) => say(app, false, e),
        }
    }
    if app.ui.rslab.temporal.search.is_empty() {
        build(app);
    }
}

/// The dates to use: those covering most of the area, the clearest first, then in date order.
fn clearest(scenes: &[Scene], n: usize) -> Vec<Scene> {
    let best_cover = scenes.iter().map(|s| s.cover).fold(0.0, f64::max);
    let mut good: Vec<Scene> = scenes.iter().filter(|s| s.cover >= (best_cover * 0.8).min(80.0)).cloned().collect();
    good.sort_by(|a, b| a.cloud.total_cmp(&b.cloud));
    good.truncate(n);
    good.sort_by(|a, b| a.date.cmp(&b.date));
    good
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

fn build(app: &mut RustGisApp) {
    let found = std::mem::take(&mut app.ui.rslab.temporal.found);
    let ds = app.ui.rslab.dataset;
    let cell = app.ui.rslab.cell;
    let tm = &app.ui.rslab.temporal;
    let (metrics, indices, radar) = (tm.metrics(), tm.optical_indices(ds), tm.radar_indices());
    let extras: Vec<Extra> =
        [(tm.red_edge(ds), Extra::RedEdge), (tm.thermal(ds), Extra::Thermal)].into_iter().filter_map(|(on, e)| on.then_some(e)).collect();
    let n = tm.dates.round().clamp(2.0, 24.0) as usize;
    let of = |k: usize| found.iter().find(|f| f.0 == k).map(|f| f.1.clone()).unwrap_or_default();
    let dates = clearest(&of(OPTICAL), n);
    if dates.len() < 2 {
        let msg = crate::i18n::fmt(
            "Only {n} clear date(s) between From and To: a temporal stack needs at least 2. Widen the dates or raise the cloud cover.",
            &[("n", &dates.len().to_string())],
        );
        return say(app, false, msg);
    }
    let mut taken = Vec::new();
    let mut steps = Vec::new();
    let mut temporary: Vec<String> = Vec::new();
    let mut layers = Vec::new();
    let short = ds.short().replace('-', "").to_lowercase();
    for (k, scene) in dates.iter().enumerate() {
        let name = unique(app, &format!("lee_{short}_date{}", k + 1), &mut taken);
        match crate::rslab::composite_steps_named(app, ds, std::slice::from_ref(scene), cell, false, &name) {
            Ok(mut s) => steps.append(&mut s),
            Err(e) => return say(app, false, e),
        }
        temporary.push(name.clone());
        if extras.is_empty() {
            layers.push(name);
            continue;
        }
        // The date's red edge or thermal band, on its grid, stacked after its six bands (b7…).
        let mut more = Vec::new();
        for e in &extras {
            let part = unique(app, &format!("{name}_{}", if *e == Extra::RedEdge { "rededge" } else { "thermal" }), &mut taken);
            match crate::rslab::composite_steps_extra(app, ds, std::slice::from_ref(scene), cell, false, &part, Some(*e)) {
                Ok(mut s) => steps.append(&mut s),
                Err(e) => return say(app, false, e),
            }
            temporary.push(part.clone());
            more.push(part);
        }
        let full = unique(app, &format!("{name}_all"), &mut taken);
        steps.push(makes("raster.process", json!({"layer": name, "operation": "stack", "layers": more, "name": full}), &full));
        temporary.push(full.clone());
        layers.push(full);
    }
    let tm_name = unique(app, &format!("lee_{short}_temporal"), &mut taken);
    // The six reflectance bands' metrics (not the red edge's or the temperature's: those go in
    // through their indices).
    let p = json!({"layers": layers, "bands": [1, 2, 3, 4, 5, 6], "metrics": metrics, "indices": indices, "minDates": 1, "name": tm_name});
    steps.push(makes("raster.temporal", p, &tm_name));
    let mut extra: Vec<String> = Vec::new();
    // Sentinel-1: the period's median, and its indices.
    if app.ui.rslab.temporal.fusion {
        let s1 = of(RADAR);
        if s1.is_empty() {
            say(app, false, tl!("No Sentinel-1 dates over the area in that period: the stack is made without radar.").to_string());
        } else {
            let chosen: Vec<Scene> = s1.iter().take(8).cloned().collect();
            let name = unique(app, "lee_s1_median", &mut taken);
            match crate::rslab::composite_steps_named(app, Dataset::Sentinel1, &chosen, cell, true, &name) {
                Ok(mut s) => steps.append(&mut s),
                Err(e) => return say(app, false, e),
            }
            extra.push(name.clone());
            temporary.push(name.clone());
            for (iname, expr) in &radar {
                let out = unique(app, &format!("lee_s1_{}", iname.to_lowercase()), &mut taken);
                steps.push(makes("raster.function", json!({"layer": name, "function": "bandMath", "expression": expr, "name": out}), &out));
                extra.push(out.clone());
                temporary.push(out);
            }
        }
    }
    // Terrain: elevation and slope.
    if app.ui.rslab.temporal.terrain {
        let dem = of(TERRAIN);
        if dem.is_empty() {
            say(app, false, tl!("No elevation model over the area: the stack is made without terrain.").to_string());
        } else {
            let name = unique(app, "lee_dem", &mut taken);
            match crate::rslab::composite_steps_named(app, Dataset::Dem, &dem, Dataset::Dem.cell(), false, &name) {
                Ok(mut s) => steps.append(&mut s),
                Err(e) => return say(app, false, e),
            }
            let slope = unique(app, "lee_slope", &mut taken);
            steps.push(makes("raster.function", json!({"layer": name, "function": "slope", "name": slope}), &slope));
            extra.push(name.clone());
            extra.push(slope.clone());
            temporary.push(name);
            temporary.push(slope);
        }
    }
    let out = if extra.is_empty() {
        tm_name.clone()
    } else {
        let out = unique(app, &format!("lee_{short}_stack"), &mut taken);
        temporary.push(tm_name.clone());
        steps.push(makes("raster.process", json!({"layer": tm_name, "operation": "stack", "layers": extra, "name": out}), &out));
        out
    };
    steps.push(step("layer.remove", json!({"layer": temporary})));
    if !metrics.is_empty() {
        // The first metric's Red, Green and Blue (bands 3, 2, 1): natural colour.
        steps.push(step("raster.bands", json!({"layer": out, "red": 3, "green": 2, "blue": 1})));
        steps.push(step("raster.stretch", json!({"layer": out, "type": "percentClip", "low": 2, "high": 2})));
    }
    let done = crate::i18n::fmt(
        "{name} is ready: {n} dates summed up per pixel, with the extra bands, ready to classify in 3 Classify.",
        &[("name", &out), ("n", &dates.len().to_string())],
    );
    app.ui.rslab.image.clone_from(&out);
    app.ui.rslab.made[2] = out;
    crate::rslab::start_chain(app, tl!("Temporal stack").to_string(), steps, done);
}
