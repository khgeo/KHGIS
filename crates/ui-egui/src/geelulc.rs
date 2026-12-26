//! GEE LULC Toolkit: YAM Sarath's QGIS plugin as a KHGIS panel, its work done on Google Earth
//! Engine through the KHGIS GEE bridge (`packaging/gee-bridge`), which runs the toolkit's own
//! Earth Engine code.
//!
//! The panel follows the plugin's tools, each a tab of numbered step cards as LEE RS Lab's:
//! 1 Data (a composite and its indices), 2 Samples (points stratified by ESA WorldCover), 3 Label
//! (a class per point), 4 Classify (supervised or clustering, the map cleaned, its accuracy with
//! Olofsson's area-adjusted estimates), 5 Signatures (class means and Jeffries-Matusita
//! separability), 6 Map (a print layout), and Auto (the automated hierarchical Random Forest, one
//! year or a change). The study area is LEE RS Lab's, shared.
//!
//! Each request goes to the bridge as `POST /run {tool, params}`; its GeoTIFFs come back as Earth
//! Engine links, read through the bridge's `/proxy` and added as layers.

use std::collections::BTreeSet;

use egui::Ui;
use rustgis_assistant::{HttpRequest, HttpResponse};
use serde_json::{Value, json};

use crate::rsclasses::ClassDef;
use crate::rslab::{action, area, section};
use crate::{RustGisApp, Slot};

/// The Geoinformatics and Research Lab's bridge on Cloud Run, used when no other address is
/// given: with it set, Setup is just Connect (gee-geotech, asia-southeast1).
const DEFAULT_BRIDGE: &str = "https://khgis-gee-bridge-425364258325.asia-southeast1.run.app";

/// The pref the bridge's address and token are kept in.
const PREF: &str = "gee_lulc_bridge";

/// The sensors, as the bridge names them, and their labels.
const SENSORS: [(&str, &str); 7] = [
    ("S2", "Sentinel-2 (10 m)"),
    ("L89", "Landsat 8 + 9 (30 m)"),
    ("L8", "Landsat 8 (30 m)"),
    ("L9", "Landsat 9 (30 m)"),
    ("S1", "Sentinel-1 radar (10 m)"),
    ("FUSION", "Sentinel-2 + Sentinel-1 fusion"),
    ("EMBED", "Google Satellite Embedding (yearly, 64 bands)"),
];

/// The toolkit's optical indices, grouped as its loader lists them.
const INDEX_GROUPS: [(&str, &[&str]); 5] = [
    ("Vegetation", &["NDVI", "GNDVI", "EVI", "EVI2", "SAVI", "MSAVI", "OSAVI", "ARVI", "VARI", "GCVI"]),
    ("Water and moisture", &["NDWI", "MNDWI", "NDMI", "AWEI_NSH", "AWEI_SH", "WRI"]),
    ("Built-up, bare and burnt", &["NDBI", "UI", "IBI", "BSI", "NBR"]),
    ("Tasseled cap", &["TCB", "TCG", "TCW"]),
    ("Red edge (Sentinel-2)", &["NDRE1", "NDRE2", "CIRE"]),
];
const SAR_INDICES: [&str; 3] = ["VH_VV", "RVI", "RFDI"];
const CLASSIFIERS: [&str; 4] = ["Random Forest", "Gradient Tree Boost", "CART", "SVM (RBF)"];
const CLUSTERERS: [&str; 4] = ["K-Means (wekaKMeans)", "X-Means (wekaXMeans)", "Cascade K-Means", "LVQ (wekaLVQ)"];

/// The toolkit's default LULC classes (gee_utils.LULC_CLASSES).
const LULC: [(u32, &str, &str); 8] = [
    (1, "Forest", "#1a7431"),
    (2, "Agriculture", "#f2d43d"),
    (3, "Barren", "#b08a5a"),
    (4, "Built-up", "#d7191c"),
    (5, "Water", "#2b7cb5"),
    (6, "Grassland", "#a3d977"),
    (7, "Shrubland", "#8f9e3d"),
    (8, "Other", "#9e9e9e"),
];

/// How a layer from the bridge is drawn once its file is in.
#[derive(Clone, Debug)]
pub(crate) enum Look {
    /// A class map: its classes' names and colours.
    Classes(Vec<ClassDef>),
    /// A stack: these bands (1-based) as red, green and blue, stretched.
    Rgb([usize; 3]),
}

/// How long a layer's styling waits for its file to come in.
const STYLE_WAIT: std::time::Duration = std::time::Duration::from_secs(900);

/// A request under way: its tool and the bridge's answer.
pub(crate) type Answer = Slot<Result<HttpResponse, rustgis_assistant::Error>>;

/// The panel's choices, results and the request under way.
pub struct State {
    pub step: usize,
    pub url: String,
    pub token: String,
    pub(crate) loaded: bool,
    pub(crate) health: Option<Answer>,
    pub(crate) connected: Option<Result<String, String>>,
    // 1 Data.
    pub sensor: usize,
    pub start: String,
    pub end: String,
    pub cloud: f64,
    pub method: usize,
    pub indices: BTreeSet<String>,
    pub sar: BTreeSet<String>,
    pub percentiles: bool,
    pub std: bool,
    pub ndvi_temporal: bool,
    pub lst: bool,
    pub terrain: bool,
    pub important: bool,
    pub year: i32,
    /// The stack built: its parameters (sent again to classify and sample it), layer and bands.
    pub(crate) stack: Option<Value>,
    pub(crate) stack_layer: String,
    pub(crate) bands: Vec<String>,
    // 2 Samples.
    pub stratified: bool,
    pub expected: f64,
    pub margin: f64,
    pub min_per_class: u32,
    pub equal: bool,
    pub train_share: f64,
    pub(crate) points: String,
    pub(crate) samples_note: String,
    // 3 Label.
    pub classes: Vec<ClassDef>,
    pub(crate) row: Option<usize>,
    pub show_hint: bool,
    // 4 Classify.
    pub supervised: bool,
    pub classifier: usize,
    pub trees: u32,
    pub compare: bool,
    pub majority: bool,
    pub mmu: f64,
    pub fill: bool,
    pub smooth: u32,
    pub clusters: u32,
    pub clusterer: usize,
    pub scale: u32,
    pub(crate) result: Option<Value>,
    pub(crate) classified: String,
    // 5 Signatures.
    pub(crate) signatures: Option<Value>,
    // Auto.
    pub auto_year: i32,
    pub ref_year: i32,
    pub auto_change: bool,
    pub year_a: i32,
    pub year_b: i32,
    pub auto_scale: u32,
    pub(crate) auto: Option<Value>,
    // The request under way, and the layers to style once they are in.
    pub(crate) pending: Option<(String, Answer)>,
    pub(crate) to_style: Vec<(String, Look, web_time::Instant)>,
    pub(crate) log: Vec<(bool, String)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            step: 0,
            url: String::new(),
            token: String::new(),
            loaded: false,
            health: None,
            connected: None,
            sensor: 0,
            start: "2024-01-01".into(),
            end: "2024-12-31".into(),
            cloud: 30.0,
            method: 0,
            indices: ["NDVI", "NDWI", "MNDWI", "NDBI", "BSI"].iter().map(|s| s.to_string()).collect(),
            sar: SAR_INDICES.iter().map(|s| s.to_string()).collect(),
            percentiles: false,
            std: false,
            ndvi_temporal: false,
            lst: false,
            terrain: false,
            important: false,
            year: 2024,
            stack: None,
            stack_layer: String::new(),
            bands: Vec::new(),
            stratified: true,
            expected: 0.85,
            margin: 0.05,
            min_per_class: 30,
            equal: false,
            train_share: 0.7,
            points: String::new(),
            samples_note: String::new(),
            classes: lulc_classes(),
            row: None,
            show_hint: true,
            supervised: true,
            classifier: 0,
            trees: 300,
            compare: false,
            majority: true,
            mmu: 0.0,
            fill: false,
            smooth: 0,
            clusters: 8,
            clusterer: 0,
            scale: 10,
            result: None,
            classified: String::new(),
            signatures: None,
            auto_year: 2024,
            ref_year: 2021,
            auto_change: false,
            year_a: 2019,
            year_b: 2024,
            auto_scale: 30,
            auto: None,
            pending: None,
            to_style: Vec::new(),
            log: Vec::new(),
        }
    }
}

fn lulc_classes() -> Vec<ClassDef> {
    LULC.iter()
        .map(|(id, n, c)| ClassDef { id: *id, name: (*n).to_string(), color: crate::rsclasses::parse_hex(c).unwrap_or([128, 128, 128]) })
        .collect()
}

fn say(app: &mut RustGisApp, ok: bool, line: String) {
    let log = &mut app.ui.gee.log;
    log.push((ok, line));
    if log.len() > 8 {
        log.remove(0);
    }
}

// ------------------------------------------------------------------------------ the project

/// The panel's entry in the project's tool settings.
pub(crate) const TOOL_KEY: &str = "geeLulc";

/// The panel's choices and results as kept with the project (never the bridge's token).
fn saved(st: &State) -> Value {
    let classes: Vec<Value> =
        st.classes.iter().map(|c| json!({"id": c.id, "name": c.name, "color": crate::rsclasses::hex(c.color)})).collect();
    let mut m = serde_json::Map::new();
    m.insert("step".into(), json!(st.step));
    m.insert("sensor".into(), json!(SENSORS.get(st.sensor).map_or("S2", |s| s.0)));
    m.insert("start".into(), json!(st.start));
    m.insert("end".into(), json!(st.end));
    m.insert("cloud".into(), json!(st.cloud));
    m.insert("method".into(), json!(st.method));
    m.insert("indices".into(), json!(st.indices));
    m.insert("sar".into(), json!(st.sar));
    m.insert("percentiles".into(), json!(st.percentiles));
    m.insert("std".into(), json!(st.std));
    m.insert("ndviTemporal".into(), json!(st.ndvi_temporal));
    m.insert("lst".into(), json!(st.lst));
    m.insert("terrain".into(), json!(st.terrain));
    m.insert("important".into(), json!(st.important));
    m.insert("year".into(), json!(st.year));
    m.insert("stack".into(), json!(st.stack));
    m.insert("stackLayer".into(), json!(st.stack_layer));
    m.insert("bands".into(), json!(st.bands));
    m.insert("stratified".into(), json!(st.stratified));
    m.insert("expected".into(), json!(st.expected));
    m.insert("margin".into(), json!(st.margin));
    m.insert("minPerClass".into(), json!(st.min_per_class));
    m.insert("equal".into(), json!(st.equal));
    m.insert("trainShare".into(), json!(st.train_share));
    m.insert("points".into(), json!(st.points));
    m.insert("classes".into(), json!(classes));
    m.insert("supervised".into(), json!(st.supervised));
    m.insert("classifier".into(), json!(st.classifier));
    m.insert("trees".into(), json!(st.trees));
    m.insert("compare".into(), json!(st.compare));
    m.insert("majority".into(), json!(st.majority));
    m.insert("mmu".into(), json!(st.mmu));
    m.insert("fill".into(), json!(st.fill));
    m.insert("smooth".into(), json!(st.smooth));
    m.insert("clusters".into(), json!(st.clusters));
    m.insert("clusterer".into(), json!(st.clusterer));
    m.insert("scale".into(), json!(st.scale));
    m.insert("result".into(), json!(st.result));
    m.insert("classified".into(), json!(st.classified));
    m.insert("signatures".into(), json!(st.signatures));
    m.insert("autoYear".into(), json!(st.auto_year));
    m.insert("refYear".into(), json!(st.ref_year));
    m.insert("autoChange".into(), json!(st.auto_change));
    m.insert("yearA".into(), json!(st.year_a));
    m.insert("yearB".into(), json!(st.year_b));
    m.insert("autoScale".into(), json!(st.auto_scale));
    m.insert("auto".into(), json!(st.auto));
    Value::Object(m)
}

/// The panel as `v` keeps it; anything missing or malformed as the panel starts.
fn restored(v: Option<&Value>) -> State {
    let mut st = State::default();
    let Some(v) = v.and_then(Value::as_object) else { return st };
    let f = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d);
    let u = |k: &str, d: u32| v.get(k).and_then(Value::as_u64).map_or(d, |x| x.min(u64::from(u32::MAX)) as u32);
    let i = |k: &str, d: i32| v.get(k).and_then(Value::as_i64).map_or(d, |x| x.clamp(1900, 2200) as i32);
    let b = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
    let text = |k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
    let set = |k: &str, d: &BTreeSet<String>| {
        v.get(k).and_then(Value::as_array).map_or_else(|| d.clone(), |a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
    };
    let obj = |k: &str| v.get(k).filter(|x| x.is_object()).cloned();
    st.step = u("step", 0).min(7) as usize;
    st.sensor = v.get("sensor").and_then(Value::as_str).and_then(|s| SENSORS.iter().position(|x| x.0 == s)).unwrap_or(0);
    st.start = text("start", &st.start);
    st.end = text("end", &st.end);
    st.cloud = f("cloud", st.cloud).clamp(0.0, 100.0);
    st.method = u("method", 0).min(3) as usize;
    st.indices = set("indices", &st.indices);
    st.sar = set("sar", &st.sar);
    st.percentiles = b("percentiles", false);
    st.std = b("std", false);
    st.ndvi_temporal = b("ndviTemporal", false);
    st.lst = b("lst", false);
    st.terrain = b("terrain", false);
    st.important = b("important", false);
    st.year = i("year", st.year);
    st.stack = obj("stack");
    st.stack_layer = text("stackLayer", "");
    if let Some(a) = v.get("bands").and_then(Value::as_array) {
        st.bands = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
    }
    st.stratified = b("stratified", true);
    st.expected = f("expected", st.expected).clamp(0.5, 0.99);
    st.margin = f("margin", st.margin).clamp(0.01, 0.2);
    st.min_per_class = u("minPerClass", st.min_per_class).min(500);
    st.equal = b("equal", false);
    st.train_share = f("trainShare", st.train_share).clamp(0.1, 0.9);
    st.points = text("points", "");
    if let Some(a) = v.get("classes").and_then(Value::as_array) {
        let classes: Vec<ClassDef> = a
            .iter()
            .filter_map(|c| {
                Some(ClassDef {
                    id: u32::try_from(c.get("id")?.as_u64()?).ok()?,
                    name: c.get("name")?.as_str()?.to_string(),
                    color: c.get("color").and_then(Value::as_str).and_then(crate::rsclasses::parse_hex).unwrap_or([128, 128, 128]),
                })
            })
            .collect();
        if !classes.is_empty() {
            st.classes = classes;
        }
    }
    st.supervised = b("supervised", true);
    st.classifier = u("classifier", 0).min(3) as usize;
    st.trees = u("trees", st.trees).clamp(10, 1000);
    st.compare = b("compare", false);
    st.majority = b("majority", true);
    st.mmu = f("mmu", 0.0).clamp(0.0, 100.0);
    st.fill = b("fill", false);
    st.smooth = u("smooth", 0).min(5);
    st.clusters = u("clusters", st.clusters).clamp(2, 30);
    st.clusterer = u("clusterer", 0).min(3) as usize;
    st.scale = u("scale", st.scale).clamp(10, 500);
    st.result = obj("result");
    st.classified = text("classified", "");
    st.signatures = obj("signatures");
    st.auto_year = i("autoYear", st.auto_year);
    st.ref_year = if i("refYear", 2021) == 2020 { 2020 } else { 2021 };
    st.auto_change = b("autoChange", false);
    st.year_a = i("yearA", st.year_a);
    st.year_b = i("yearB", st.year_b);
    st.auto_scale = u("autoScale", st.auto_scale).clamp(10, 500);
    st.auto = obj("auto");
    st
}

/// Puts the panel's settings into the project, ready for a save.
pub(crate) fn keep_in_project(app: &mut RustGisApp) {
    let v = saved(&app.ui.gee);
    let settings = &mut app.session.project.tool_settings;
    if settings.get(TOOL_KEY) != Some(&v) {
        settings.insert(TOOL_KEY.to_string(), v);
    }
}

/// The panel as the project now open left it (as it starts, for a new project); the bridge's
/// address and token stay, being this computer's.
pub(crate) fn follow_project(app: &mut RustGisApp) {
    let (url, token, loaded, connected) =
        (std::mem::take(&mut app.ui.gee.url), std::mem::take(&mut app.ui.gee.token), app.ui.gee.loaded, app.ui.gee.connected.take());
    app.ui.gee = restored(app.session.project.tool_settings.get(TOOL_KEY));
    app.ui.gee.url = url;
    app.ui.gee.token = token;
    app.ui.gee.loaded = loaded;
    app.ui.gee.connected = connected;
}

// ------------------------------------------------------------------------------ the bridge

/// The bridge's address and token, read once from the prefs.
pub(crate) fn load(app: &mut RustGisApp) {
    if app.ui.gee.loaded {
        return;
    }
    app.ui.gee.loaded = true;
    if let Some(v) = app.services.load_pref.as_ref().and_then(|l| l(PREF)).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        app.ui.gee.url = v["url"].as_str().unwrap_or_default().to_string();
        app.ui.gee.token = v["token"].as_str().unwrap_or_default().to_string();
    }
}

fn store(app: &RustGisApp) {
    if let Some(save) = &app.services.save_pref {
        save(PREF, &json!({"url": app.ui.gee.url, "token": app.ui.gee.token}).to_string());
    }
}

fn base(app: &RustGisApp) -> String {
    let own = app.ui.gee.url.trim();
    if own.is_empty() { DEFAULT_BRIDGE } else { own }.trim_end_matches('/').to_string()
}

/// The bridge's address and token, for Earth Engine Code.
pub(crate) fn bridge(app: &RustGisApp) -> (String, String) {
    (base(app), app.ui.gee.token.trim().to_string())
}

/// A request to the bridge: `GET path`, or `POST path` with a JSON body.
pub(crate) fn send(app: &RustGisApp, ctx: &egui::Context, path: &str, body: Option<Value>) -> Answer {
    let slot: Answer = Default::default();
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !app.ui.gee.token.trim().is_empty() {
        headers.push(("Authorization".into(), format!("Bearer {}", app.ui.gee.token.trim())));
    }
    let req = HttpRequest {
        method: if body.is_some() { "POST" } else { "GET" },
        url: format!("{}{path}", base(app)),
        headers,
        body: body.map(|b| b.to_string()),
    };
    if !rustgis_assistant::provider::allowed_url(&req.url) {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Err(tl!("The bridge's address is https://…, or http:// on this computer or network").to_string().into()));
        return slot;
    }
    if let Some(http) = &app.services.http {
        http(req, slot.clone());
        return slot;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (out, ctx) = (slot.clone(), ctx.clone());
        crate::work_off_frame("khgis-gee-bridge", &slot, move || {
            // Earth Engine can take minutes for a classification over a district.
            let r = rustgis_assistant::http::send_timeout(&req, std::time::Duration::from_secs(900));
            *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            ctx.request_repaint();
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (req, ctx);
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("this build can't reach the bridge".to_string().into()));
    }
    slot
}

/// The bridge's answer as `Ok(value)` or the error it said.
pub(crate) fn answer(r: Result<HttpResponse, rustgis_assistant::Error>) -> Result<Value, String> {
    let r = r.map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| {
        crate::i18n::fmt("The bridge answered {status}, not KHGIS's GEE bridge: check its address", &[("status", &r.status.to_string())])
    })?;
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        return Err(e.to_string());
    }
    v.get("ok").cloned().ok_or_else(|| tl!("The bridge's answer has no result").to_string())
}

/// Starts a tool on the bridge.
fn run_tool(app: &mut RustGisApp, ctx: &egui::Context, tool: &str, params: Value) {
    if app.ui.gee.pending.is_some() {
        return say(app, false, tl!("Earth Engine is still working on the last step: wait for it.").to_string());
    }
    if base(app).is_empty() {
        app.ui.gee.step = 0;
        return say(app, false, tl!("Enter the GEE bridge's address first (Setup).").to_string());
    }
    let slot = send(app, ctx, "/run", Some(json!({"tool": tool, "params": params})));
    app.ui.gee.pending = Some((tool.to_string(), slot));
}

/// The study area as GeoJSON: the boundary chosen, or the box.
pub(crate) fn aoi(app: &RustGisApp) -> Result<(Value, String), String> {
    let a = area(app)?;
    let g = match a.shape.as_ref().and_then(|f| f.get("geometry")).cloned() {
        // x and y only: Earth Engine refuses a boundary whose points carry a height.
        Some(mut g) => {
            flatten(&mut g["coordinates"]);
            for part in g["geometries"].as_array_mut().into_iter().flatten() {
                flatten(&mut part["coordinates"]);
            }
            g
        }
        None => {
            let [x0, y0, x1, y1] = a.bbox;
            json!({"type": "Polygon", "coordinates": [[[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]]})
        }
    };
    Ok((g, if a.place.is_empty() { a.short } else { a.place }))
}

/// Coordinates with x and y only: a position's third and fourth values (a height, a measure)
/// dropped, at any depth.
fn flatten(c: &mut Value) {
    let Some(a) = c.as_array_mut() else { return };
    if a.first().is_some_and(Value::is_number) {
        a.truncate(2);
    } else {
        a.iter_mut().for_each(flatten);
    }
}

/// The stack's parameters as chosen in 1 Data.
fn stack_params(app: &RustGisApp) -> Result<Value, String> {
    let (g, place) = aoi(app)?;
    let st = &app.ui.gee;
    let sensor = SENSORS.get(st.sensor).map_or("S2", |s| s.0);
    let method = ["Median", "Mean", "Min", "Max"].get(st.method).copied().unwrap_or("Median");
    let name = format!("{place} {sensor} {}", st.start.get(..4).unwrap_or(""));
    Ok(json!({
        "aoi": g, "sensor": sensor, "start": st.start, "end": st.end, "cloud": st.cloud,
        "method": method,
        "indices": st.indices, "sarIndices": st.sar, "percentiles": st.percentiles, "std": st.std,
        "ndviTemporal": st.ndvi_temporal, "lst": st.lst, "terrain": st.terrain, "important": st.important,
        "year": st.year, "name": name
    }))
}

/// A GeoTIFF from the bridge's answer added as a layer (read through the bridge's proxy).
pub(crate) fn add_file(app: &mut RustGisApp, f: &Value) -> Option<String> {
    let (name, url) = (f["name"].as_str()?, f["url"].as_str()?);
    let name = crate::rslab::fresh(app, name);
    let proxied = format!("{}/proxy?u={}", base(app), urlencode(url));
    if let Err(e) = app.run("ui.addUrl", json!({"url": proxied, "name": name, "whole": true})) {
        say(app, false, e);
        return None;
    }
    if let Some(n) = f["note"].as_str() {
        say(app, true, n.to_string());
    }
    Some(name)
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Lands what the bridge answered, and styles the class maps once they are in.
pub fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    // Each downloaded layer styled once it is in: waited for while its download runs (it isn't
    // on the map until then), given up when it failed or after STYLE_WAIT.
    let waiting = std::mem::take(&mut app.ui.gee.to_style);
    for (layer, look, since) in waiting {
        if crate::rslab::layer_ready(app, &layer) {
            match &look {
                Look::Classes(classes) => style_classes(app, &layer, classes),
                Look::Rgb([r, g, b]) => {
                    let _ = app.run("raster.bands", json!({"layer": layer, "red": r, "green": g, "blue": b}));
                    let _ = app.run("raster.stretch", json!({"layer": layer, "type": "percentClip", "low": 2, "high": 2}));
                }
            }
        } else if since.elapsed() < STYLE_WAIT && !app.ui.failed_adds.iter().any(|(n, _)| *n == layer) {
            app.ui.gee.to_style.push((layer, look, since));
        }
    }
    if !app.ui.gee.to_style.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
    let health = app.ui.gee.health.as_ref().and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take());
    if let Some(r) = health {
        app.ui.gee.health = None;
        app.ui.gee.connected = Some(answer(r).map(|v| {
            crate::i18n::fmt(
                "Connected: Earth Engine {ee}, project {project}",
                &[
                    ("ee", v["earthEngine"].as_str().unwrap_or("?")),
                    ("project", v["project"].as_str().filter(|p| !p.is_empty()).unwrap_or("default")),
                ],
            )
        }));
    }
    let Some((tool, slot)) = app.ui.gee.pending.as_ref() else { return };
    let Some(r) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
        return;
    };
    let tool = tool.clone();
    app.ui.gee.pending = None;
    match answer(r) {
        Ok(v) => landed(app, &tool, v),
        Err(e) => say(app, false, e),
    }
    app.map.invalidate();
}

fn landed(app: &mut RustGisApp, tool: &str, v: Value) {
    let files: Vec<Value> = v["files"].as_array().cloned().unwrap_or_default();
    // The results as Earth Engine's own map tiles first, as the toolkit shows them in QGIS: at
    // full resolution, however large the area; the files follow, for keeping and the layout.
    let bounds = area(app).ok().map(|a| a.bbox);
    for t in v["tiles"].as_array().into_iter().flatten() {
        let (Some(url), Some(name)) = (t["url"].as_str(), t["name"].as_str()) else { continue };
        let mut q = json!({"url": url, "name": format!("{name} (Earth Engine)"), "overlay": true, "kind": "raster"});
        if let Some(b) = bounds {
            q["bounds"] = json!(b);
        }
        if let Err(e) = app.run("map.addTiles", q) {
            say(app, false, e);
        }
    }
    for n in v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        say(app, false, n.to_string());
    }
    match tool {
        "stack" => {
            let names: Vec<String> = files.iter().filter_map(|f| add_file(app, f)).collect();
            app.ui.gee.stack_layer = names.into_iter().next().unwrap_or_default();
            app.ui.gee.bands = v["bands"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
            // The file drawn as the tiles are: red, green and blue, stretched.
            let at = |n: &str| app.ui.gee.bands.iter().position(|b| b == n).map(|i| i + 1);
            if let (Some(r), Some(g), Some(b)) = (at("red"), at("green"), at("blue"))
                && !app.ui.gee.stack_layer.is_empty()
            {
                let layer = app.ui.gee.stack_layer.clone();
                app.ui.gee.to_style.push((layer, Look::Rgb([r, g, b]), web_time::Instant::now()));
            }
            let n = app.ui.gee.bands.len();
            say(app, true, crate::i18n::fmt("The stack is in: {n} bands, from Earth Engine.", &[("n", &n.to_string())]));
            app.ui.gee.step = app.ui.gee.step.max(1);
        }
        "samples" => {
            let mut fc = v["points"].clone();
            // Empty labels as values of their type, so the fields are a number and a text.
            for f in fc["features"].as_array_mut().into_iter().flatten() {
                f["properties"]["class_code"] = json!(0);
                f["properties"]["class_name"] = json!("");
            }
            let name = crate::rslab::fresh(app, "sample_points");
            let r = app.run("layer.addDataText", json!({"fileName": "sample_points.geojson", "text": fc.to_string(), "name": name}));
            match r {
                Ok(_) => {
                    let _ = app.run("layer.symbology", json!({"layer": name, "type": "unique", "field": "use"}));
                    app.ui.gee.points = name;
                    app.ui.gee.row = None;
                    let mut note = v["note"].as_str().unwrap_or_default().to_string();
                    let short: Vec<&str> = v["short"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    if !short.is_empty() {
                        note.push_str(&format!(" · {}: {}", tl!("short"), short.join(", ")));
                    }
                    app.ui.gee.samples_note = note;
                    say(
                        app,
                        true,
                        crate::i18n::fmt(
                            "{train} training and {valid} validation points: label them next.",
                            &[("train", &v["train"].to_string()), ("valid", &v["valid"].to_string())],
                        ),
                    );
                }
                Err(e) => say(app, false, e),
            }
        }
        "classify" => {
            let unsupervised = v.get("clusters").is_some();
            let classes =
                if unsupervised { cluster_classes(v["clusters"].as_u64().unwrap_or(8) as u32) } else { app.ui.gee.classes.clone() };
            if let Some(name) = files.first().and_then(|f| add_file(app, f)) {
                app.ui.gee.to_style.push((name.clone(), Look::Classes(classes), web_time::Instant::now()));
                app.ui.gee.classified = name;
            }
            if !unsupervised {
                say(
                    app,
                    true,
                    crate::i18n::fmt(
                        "Classified: overall accuracy {oa}%, kappa {kappa}.",
                        &[
                            ("oa", &format!("{:.1}", v["oa"].as_f64().unwrap_or(0.0) * 100.0)),
                            ("kappa", &format!("{:.3}", v["kappa"].as_f64().unwrap_or(0.0))),
                        ],
                    ),
                );
            }
            app.ui.gee.result = Some(v);
        }
        "signatures" => app.ui.gee.signatures = Some(v),
        "auto" => {
            let classes: Vec<ClassDef> = v["classes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| ClassDef {
                    id: c["code"].as_u64().unwrap_or(0) as u32,
                    name: c["name"].as_str().unwrap_or_default().to_string(),
                    color: c["color"].as_str().and_then(crate::rsclasses::parse_hex).unwrap_or([128, 128, 128]),
                })
                .collect();
            // Class maps first in the list; true colour images after.
            for f in &files {
                let true_colour = f["name"].as_str().is_some_and(|n| n.contains("true colour"));
                if let Some(name) = add_file(app, f)
                    && !true_colour
                {
                    app.ui.gee.to_style.push((name.clone(), Look::Classes(classes.clone()), web_time::Instant::now()));
                    app.ui.gee.classified = name;
                }
            }
            say(app, true, tl!("Automated LULC is in.").to_string());
            app.ui.gee.auto = Some(v);
        }
        _ => {}
    }
}

/// A cluster map's classes: one colour per cluster, numbered from 0.
fn cluster_classes(n: u32) -> Vec<ClassDef> {
    (0..n).map(|i| ClassDef { id: i, name: format!("Cluster {}", i + 1), color: rgb(crate::rslab::class_color(i as usize)) }).collect()
}

fn rgb(c: egui::Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// A class map styled with its classes' names and colours.
fn style_classes(app: &mut RustGisApp, layer: &str, classes: &[ClassDef]) {
    let _ = app.run("raster.symbology", json!({"layer": layer, "type": "unique"}));
    let names: serde_json::Map<String, Value> = classes.iter().map(|c| (c.id.to_string(), json!(c.name))).collect();
    let colors: serde_json::Map<String, Value> =
        classes.iter().map(|c| (c.id.to_string(), json!(crate::rsclasses::hex(c.color)))).collect();
    if let Err(e) = app.run("raster.classNames", json!({"layer": layer, "names": names, "colors": colors})) {
        say(app, false, e);
    }
}

// ------------------------------------------------------------------------------ the panel

pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    load(app);
    let t = crate::theme::Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    ui.horizontal_wrapped(|ui| {
        for (i, label) in
            ["Setup", "1 Data", "2 Samples", "3 Label", "4 Classify", "5 Signatures", "6 Map", "Auto LULC"].into_iter().enumerate()
        {
            if ui.add(egui::Button::selectable(app.ui.gee.step == i, tl!(label))).clicked() {
                app.ui.gee.step = i;
            }
        }
    });
    if let Some((tool, _)) = &app.ui.gee.pending {
        let tool = tool.clone();
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::i18n::fmt("Earth Engine is working: {tool}…", &[("tool", &tool)]));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
    ui.separator();
    egui::ScrollArea::vertical().id_salt("gee_lulc_step").auto_shrink([false, true]).show(ui, |ui| {
        match app.ui.gee.step {
            0 => setup_step(app, ui, &ctx, &t),
            1 => data_step(app, ui, &ctx, &t),
            2 => samples_step(app, ui, &ctx, &t),
            3 => label_step(app, ui, &t),
            4 => classify_step(app, ui, &ctx, &t),
            5 => signatures_step(app, ui, &ctx, &t),
            6 => map_step(app, ui, &t),
            _ => auto_step(app, ui, &ctx, &t),
        }
        ui.add_space(6.0);
        for (ok, line) in &app.ui.gee.log {
            ui.label(egui::RichText::new(format!("{} {line}", if *ok { "✓" } else { "✗" })).color(if *ok { t.text_dim } else { t.red }));
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(tl!("Computed on Google Earth Engine: Copernicus Sentinel-1/2 (ESA), Landsat (USGS/NASA), ESA WorldCover, NASADEM, Google Satellite Embedding. After the GEE LULC Toolkit plugin by YAM Sarath, Geoinformatics and Research Lab, RUPP."))
                .small()
                .color(t.text_dim),
        );
    });
}

fn busy(app: &RustGisApp) -> bool {
    app.ui.gee.pending.is_some()
}

fn setup_step(app: &mut RustGisApp, ui: &mut Ui, ctx: &egui::Context, t: &crate::theme::Tokens) {
    let ok = matches!(app.ui.gee.connected, Some(Ok(_)));
    section(ui, t, 1, "Connect the GEE bridge", !ok, ok, |ui| {
        let mut changed = false;
        let own_open = !app.ui.gee.url.trim().is_empty();
        let mut fields = |ui: &mut Ui, changed: &mut bool| {
            egui::Grid::new("gee_bridge_grid").num_columns(2).show(ui, |ui| {
                let l = ui.label(tl!("Address"));
                *changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut app.ui.gee.url)
                            .hint_text("https://khgis-gee-bridge-….run.app")
                            .desired_width(260.0),
                    )
                    .labelled_by(l.id)
                    .changed();
                ui.end_row();
                let l = ui.label(tl!("Token"));
                *changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut app.ui.gee.token)
                            .password(true)
                            .hint_text(tl!("if the bridge has one"))
                            .desired_width(260.0),
                    )
                    .labelled_by(l.id)
                    .changed();
                ui.end_row();
            });
        };
        if DEFAULT_BRIDGE.is_empty() {
            ui.label(
                egui::RichText::new(tl!("KHGIS has no Python, so the toolkit's Earth Engine work runs in the KHGIS GEE bridge, which signs in to Earth Engine for everyone. No bridge is built into this KHGIS yet: enter the address of one that is running (on Cloud Run, or this computer)."))
                    .color(t.text_dim),
            );
            fields(ui, &mut changed);
        } else {
            ui.label(
                egui::RichText::new(tl!(
                    "Earth Engine through the Geoinformatics and Research Lab's bridge: no Google account or sign-in needed. Click Connect."
                ))
                .color(t.text_dim),
            );
            egui::CollapsingHeader::new(tl!("Another bridge"))
                .id_salt("gee_other_bridge")
                .default_open(own_open)
                .show(ui, |ui| fields(ui, &mut changed));
        }
        if changed {
            store(app);
            app.ui.gee.connected = None;
        }
        ui.horizontal_wrapped(|ui| {
            let can = !base(app).is_empty() && app.ui.gee.health.is_none();
            if action(ui, t, "Connect", !ok, can).clicked() {
                app.ui.gee.health = Some(send(app, ctx, "/health", None));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui
                .button(tl!("Use this computer's bridge"))
                .on_hover_text(tl!("http://localhost:8765: python khgis_gee_bridge.py --project <your project>"))
                .clicked()
            {
                app.ui.gee.url = "http://localhost:8765".into();
                store(app);
            }
            if app.ui.gee.health.is_some() {
                ui.spinner();
            }
        });
        match &app.ui.gee.connected {
            Some(Ok(s)) => {
                ui.label(egui::RichText::new(format!("✓ {s}")).color(t.green));
            }
            Some(Err(e)) => {
                ui.label(egui::RichText::new(e).color(t.red));
            }
            None => {}
        }
    });
    section(ui, t, 2, "Study area", false, area(app).is_ok(), |ui| {
        ui.label(
            egui::RichText::new(tl!("Shared with LEE RS Lab: a province, district or commune, the map view, a polygon layer or a box."))
                .color(t.text_dim),
        );
        crate::rslab::area_choice(app, ui);
        match aoi(app) {
            Ok((_, place)) => {
                ui.label(egui::RichText::new(format!("✓ {place}")).color(t.text_dim));
                if ui.button(tl!("Add Area to Map")).clicked() {
                    crate::rslab::add_area_to_map(app);
                }
            }
            Err(e) => {
                ui.label(egui::RichText::new(e).color(t.text_dim));
            }
        }
    });
}

fn data_step(app: &mut RustGisApp, ui: &mut Ui, ctx: &egui::Context, t: &crate::theme::Tokens) {
    let have = app.ui.gee.stack.is_some();
    section(ui, t, 1, "Sensor and dates", !have, have, |ui| {
        let st = &mut app.ui.gee;
        ui.horizontal(|ui| {
            ui.label(tl!("Sensor"));
            egui::ComboBox::from_id_salt("gee_sensor")
                .selected_text(tl!(SENSORS[st.sensor.min(SENSORS.len() - 1)].1))
                .width(ui.available_width().min(300.0))
                .truncate()
                .show_ui(ui, |ui| {
                    for (i, (_, label)) in SENSORS.iter().enumerate() {
                        ui.selectable_value(&mut st.sensor, i, tl!(label));
                    }
                });
        });
        let embed = SENSORS[st.sensor.min(SENSORS.len() - 1)].0 == "EMBED";
        egui::Grid::new("gee_dates").num_columns(2).show(ui, |ui| {
            if embed {
                ui.label(tl!("Year"));
                ui.add(egui::DragValue::new(&mut st.year).range(2017..=2100));
                ui.end_row();
            } else {
                for (label, v) in [("From", &mut st.start), ("To", &mut st.end)] {
                    let l = ui.label(tl!(label));
                    ui.add(egui::TextEdit::singleline(v).desired_width(100.0).hint_text("YYYY-MM-DD")).labelled_by(l.id);
                    ui.end_row();
                }
                ui.label(tl!("Cloud (%)"));
                ui.add(egui::Slider::new(&mut st.cloud, 0.0..=100.0).integer());
                ui.end_row();
                ui.label(tl!("Composite"));
                egui::ComboBox::from_id_salt("gee_method").selected_text(tl!(["Median", "Mean", "Min", "Max"][st.method.min(3)])).show_ui(
                    ui,
                    |ui| {
                        for (i, m) in ["Median", "Mean", "Min", "Max"].into_iter().enumerate() {
                            ui.selectable_value(&mut st.method, i, tl!(m));
                        }
                    },
                );
                ui.end_row();
            }
        });
    });
    section(ui, t, 2, "Spectral indices and extra bands", false, false, |ui| {
        let st = &mut app.ui.gee;
        let sensor = SENSORS[st.sensor.min(SENSORS.len() - 1)].0;
        if matches!(sensor, "S2" | "L8" | "L9" | "L89" | "FUSION") {
            for (group, names) in INDEX_GROUPS {
                if group.starts_with("Red edge") && !matches!(sensor, "S2" | "FUSION") {
                    continue;
                }
                ui.label(egui::RichText::new(tl!(group)).small().strong());
                ui.horizontal_wrapped(|ui| {
                    for n in names.iter() {
                        let mut on = st.indices.contains(*n);
                        if ui.checkbox(&mut on, *n).changed() {
                            if on {
                                st.indices.insert((*n).to_string());
                            } else {
                                st.indices.remove(*n);
                            }
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut st.percentiles, tl!("Dry/wet percentiles (P20, P80)"));
                ui.checkbox(&mut st.std, tl!("Temporal std"));
                ui.checkbox(&mut st.ndvi_temporal, tl!("NDVI over time (rice)"));
            });
        }
        if matches!(sensor, "S1" | "FUSION") {
            ui.label(egui::RichText::new(tl!("Radar")).small().strong());
            ui.horizontal_wrapped(|ui| {
                for n in SAR_INDICES {
                    let mut on = st.sar.contains(n);
                    if ui.checkbox(&mut on, n).changed() {
                        if on {
                            st.sar.insert(n.to_string());
                        } else {
                            st.sar.remove(n);
                        }
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if sensor != "EMBED" {
                ui.checkbox(&mut st.lst, tl!("Land surface temperature (Landsat)"));
                ui.checkbox(&mut st.important, tl!("Only the important bands"));
            }
            ui.checkbox(&mut st.terrain, tl!("Elevation and slope (NASADEM)"));
        });
    });
    section(ui, t, 3, "Build the stack on Earth Engine", !have, have, |ui| {
        ui.label(
            egui::RichText::new(tl!(
                "Earth Engine makes the composite and its bands over the study area; it comes back as a layer (and a true-colour image)."
            ))
            .color(t.text_dim),
        );
        if action(ui, t, "Build Stack", !have, !busy(app)).clicked() {
            match stack_params(app) {
                Ok(p) => {
                    app.ui.gee.stack = Some(p.clone());
                    run_tool(app, ctx, "stack", p);
                }
                Err(e) => say(app, false, e),
            }
        }
        if have && !app.ui.gee.bands.is_empty() {
            ui.label(egui::RichText::new(format!("{}: {}", tl!("Bands"), app.ui.gee.bands.join(", "))).small().color(t.text_dim));
        }
    });
}

fn samples_step(app: &mut RustGisApp, ui: &mut Ui, ctx: &egui::Context, t: &crate::theme::Tokens) {
    let have = !app.ui.gee.points.is_empty() && app.session.map().layer_by_name(&app.ui.gee.points).is_some();
    section(ui, t, 1, "Sample size (Cochran)", false, have, |ui| {
        let st = &mut app.ui.gee;
        egui::Grid::new("gee_samples").num_columns(2).show(ui, |ui| {
            ui.label(tl!("Expected accuracy"));
            ui.add(egui::Slider::new(&mut st.expected, 0.5..=0.99).max_decimals(2));
            ui.end_row();
            ui.label(tl!("Margin of error"));
            ui.add(egui::Slider::new(&mut st.margin, 0.01..=0.2).max_decimals(2));
            ui.end_row();
            ui.label(tl!("Points"));
            let n = (1.96f64 * 1.96 * st.expected * (1.0 - st.expected) / (st.margin * st.margin)).ceil();
            ui.label(format!("{n}"));
            ui.end_row();
            ui.label(tl!("Minimum per class"));
            ui.add(egui::DragValue::new(&mut st.min_per_class).range(0..=500));
            ui.end_row();
            ui.label(tl!("Training share"));
            ui.add(egui::Slider::new(&mut st.train_share, 0.1..=0.9).max_decimals(2));
            ui.end_row();
        });
    });
    section(ui, t, 2, "Strata", false, have, |ui| {
        let st = &mut app.ui.gee;
        ui.radio_value(&mut st.stratified, true, tl!("Stratified by ESA WorldCover (Olofsson 2014)"));
        ui.radio_value(&mut st.stratified, false, tl!("Simple random"));
        if st.stratified {
            ui.horizontal(|ui| {
                ui.radio_value(&mut st.equal, false, tl!("In proportion to area"));
                ui.radio_value(&mut st.equal, true, tl!("Equal per class"));
            });
        }
    });
    section(ui, t, 3, "Create the points", !have, have, |ui| {
        if action(ui, t, "Create Sample Points", !have, !busy(app)).clicked() {
            match aoi(app) {
                Ok((g, _)) => {
                    let st = &app.ui.gee;
                    let p = json!({"aoi": g, "expected": st.expected, "margin": st.margin, "minPerClass": st.min_per_class,
                        "trainShare": st.train_share, "method": if st.stratified { "worldcover" } else { "random" },
                        "allocation": if st.equal { "equal" } else { "proportional" }});
                    run_tool(app, ctx, "samples", p);
                }
                Err(e) => say(app, false, e),
            }
        }
        if !app.ui.gee.samples_note.is_empty() {
            ui.label(egui::RichText::new(&app.ui.gee.samples_note).small().color(t.text_dim));
        }
    });
}

/// The points layer's rows: (row, x, y, class code, use, WorldCover hint).
fn sample_rows(app: &RustGisApp) -> Vec<(usize, f64, f64, i64, String, String)> {
    let Some(l) = app.session.map().layer_by_name(&app.ui.gee.points) else { return Vec::new() };
    let ds = &l.dataset;
    let (Some(ci), ui_, hi) = (ds.field_index("class_code"), ds.field_index("use"), ds.field_index("wc_hint")) else { return Vec::new() };
    (0..ds.features.len())
        .filter_map(|r| {
            let c = match ds.features.geometry(r)? {
                rustgis_engine::data::Geometry::Point(c) => *c,
                _ => return None,
            };
            let text = |k: Option<usize>| k.map(|k| ds.value(r, k).to_string()).filter(|s| s != "NULL").unwrap_or_default();
            let code = ds.value(r, ci).as_f64().map_or(0, |v| v as i64);
            Some((r, c.x, c.y, code, text(ui_), text(hi)))
        })
        .collect()
}

fn label_step(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let rows = sample_rows(app);
    let done = rows.iter().filter(|r| r.3 > 0).count();
    section(ui, t, 1, "Classes", false, !app.ui.gee.classes.is_empty(), |ui| {
        ui.horizontal_wrapped(|ui| {
            for c in &app.ui.gee.classes {
                let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgb(c.color[0], c.color[1], c.color[2]));
                ui.label(format!("{} {}", c.id, tl!(&c.name)));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tl!("Toolkit LULC (8 classes)")).clicked() {
                app.ui.gee.classes = lulc_classes();
            }
            if ui.button(tl!("LEE RS Lab's class list")).on_hover_text(tl!("The classes set in LEE RS Lab › 3 Classify")).clicked() {
                app.ui.gee.classes = app.ui.rslab.class_list.clone();
            }
        });
    });
    section(ui, t, 2, "Label the points", rows.is_empty() || done < rows.len(), !rows.is_empty() && done == rows.len(), |ui| {
        if rows.is_empty() {
            ui.label(egui::RichText::new(tl!("Create the sample points first (2 Samples).")).color(t.text_dim));
            return;
        }
        let i = app.ui.gee.row.filter(|i| *i < rows.len());
        ui.label(crate::i18n::fmt("{done} of {n} labelled", &[("done", &done.to_string()), ("n", &rows.len().to_string())]));
        let mut go: Option<usize> = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("◀").clicked() {
                go = Some(i.map_or(rows.len() - 1, |i| (i + rows.len() - 1) % rows.len()));
            }
            if ui.button("▶").clicked() {
                go = Some(i.map_or(0, |i| (i + 1) % rows.len()));
            }
            if ui.button(tl!("Next unlabelled")).clicked() {
                let start = i.map_or(0, |i| i + 1);
                go = (0..rows.len()).map(|k| (start + k) % rows.len()).find(|k| rows[*k].3 <= 0);
            }
            if ui
                .button(tl!("Esri imagery basemap"))
                .on_hover_text(tl!("High-resolution imagery under the points, to see what each one is"))
                .clicked()
            {
                let _ = app.run("map.basemap", json!({"name": "Imagery"}));
            }
        });
        if let Some(p) = i.and_then(|i| rows.get(i)) {
            let mut text = crate::i18n::fmt("Point {i} ({use})", &[("i", &(p.0 + 1).to_string()), ("use", &p.4)]);
            if app.ui.gee.show_hint && !p.5.is_empty() {
                text.push_str(&format!(" · WorldCover: {}", p.5));
            }
            ui.label(egui::RichText::new(text).strong());
        }
        let mut assign: Option<ClassDef> = None;
        ui.horizontal_wrapped(|ui| {
            for c in &app.ui.gee.classes {
                let current = i.and_then(|i| rows.get(i)).is_some_and(|p| p.3 == i64::from(c.id));
                let fill = egui::Color32::from_rgb(c.color[0], c.color[1], c.color[2]);
                let light = u32::from(c.color[0]) * 299 + u32::from(c.color[1]) * 587 + u32::from(c.color[2]) * 114 > 140_000;
                let text = egui::RichText::new(format!("{} {}", c.id, tl!(&c.name))).color(if light {
                    egui::Color32::BLACK
                } else {
                    egui::Color32::WHITE
                });
                let stroke = if current {
                    egui::Stroke::new(2.5, egui::Color32::BLACK)
                } else {
                    egui::Stroke::new(1.0, egui::Color32::from_gray(120))
                };
                if ui.add_enabled(i.is_some(), egui::Button::new(text).fill(fill).stroke(stroke).corner_radius(4.0)).clicked() {
                    assign = Some(c.clone());
                }
            }
        });
        ui.checkbox(&mut app.ui.gee.show_hint, tl!("Show the WorldCover hint (off for blind labelling)"));
        if let (Some(c), Some(i)) = (assign, i)
            && let Some(p) = rows.get(i)
        {
            let layer = app.ui.gee.points.clone();
            let _ = app.run("edit.enable", json!({"on": true}));
            let r = app
                .run("edit.setValue", json!({"layer": layer, "row": p.0, "field": "class_code", "value": c.id}))
                .and_then(|_| app.run("edit.setValue", json!({"layer": layer, "row": p.0, "field": "class_name", "value": c.name})));
            match r {
                Err(e) => say(app, false, e),
                Ok(_) => {
                    let start = i + 1;
                    go = (0..rows.len()).map(|k| (start + k) % rows.len()).find(|k| *k != i && rows[*k].3 <= 0);
                }
            }
        }
        if let Some(g) = go {
            app.ui.gee.row = Some(g);
            if let Some(p) = rows.get(g) {
                let d = 0.0025;
                let _ = app.run("map.zoomToExtent", json!({"extent": [p.1 - d, p.2 - d, p.1 + d, p.2 + d]}));
                let _ = app.run("select.rows", json!({"layer": app.ui.gee.points, "rows": [p.0]}));
                app.map.flash = Some(rustgis_engine::geom::Coord::new(p.1, p.2));
            }
        }
    });
}

/// The labelled points as GeoJSON, for the bridge.
fn points_geojson(app: &RustGisApp) -> Value {
    let rows = sample_rows(app);
    let features: Vec<Value> = rows
        .iter()
        .filter(|r| r.3 > 0)
        .map(|r| json!({"type": "Feature", "properties": {"class_code": r.3, "use": r.4, "point_id": r.0 + 1}, "geometry": {"type": "Point", "coordinates": [r.1, r.2]}}))
        .collect();
    json!({"type": "FeatureCollection", "features": features})
}

fn classify_step(app: &mut RustGisApp, ui: &mut Ui, ctx: &egui::Context, t: &crate::theme::Tokens) {
    let have = app.ui.gee.result.is_some();
    let labelled = sample_rows(app).iter().filter(|r| r.3 > 0).count();
    section(ui, t, 1, "Method", false, false, |ui| {
        let st = &mut app.ui.gee;
        ui.radio_value(&mut st.supervised, true, tl!("Supervised (labelled points)"));
        ui.radio_value(&mut st.supervised, false, tl!("Unsupervised (clusters)"));
        egui::Grid::new("gee_classify").num_columns(2).show(ui, |ui| {
            if st.supervised {
                ui.label(tl!("Classifier"));
                egui::ComboBox::from_id_salt("gee_clf").selected_text(tl!(CLASSIFIERS[st.classifier.min(3)])).show_ui(ui, |ui| {
                    for (i, c) in CLASSIFIERS.iter().enumerate() {
                        ui.selectable_value(&mut st.classifier, i, tl!(c));
                    }
                });
                ui.end_row();
                ui.label(tl!("Trees"));
                ui.add(egui::DragValue::new(&mut st.trees).range(10..=1000));
                ui.end_row();
            } else {
                ui.label(tl!("Algorithm"));
                egui::ComboBox::from_id_salt("gee_clu").selected_text(tl!(CLUSTERERS[st.clusterer.min(3)])).show_ui(ui, |ui| {
                    for (i, c) in CLUSTERERS.iter().enumerate() {
                        ui.selectable_value(&mut st.clusterer, i, tl!(c));
                    }
                });
                ui.end_row();
                ui.label(tl!("Clusters"));
                ui.add(egui::DragValue::new(&mut st.clusters).range(2..=30));
                ui.end_row();
            }
            ui.label(tl!("Scale (m)"));
            ui.add(egui::DragValue::new(&mut st.scale).range(10..=500));
            ui.end_row();
        });
        if st.supervised {
            ui.checkbox(&mut st.compare, tl!("Compare the four classifiers"));
        }
    });
    if app.ui.gee.supervised {
        section(ui, t, 2, "Cleaning", false, false, |ui| {
            let st = &mut app.ui.gee;
            ui.checkbox(&mut st.majority, tl!("3×3 majority filter"));
            ui.checkbox(&mut st.fill, tl!("Fill single-pixel holes"));
            egui::Grid::new("gee_post").num_columns(2).show(ui, |ui| {
                ui.label(tl!("Minimum mapping unit (ha)"));
                ui.add(egui::DragValue::new(&mut st.mmu).range(0.0..=100.0).speed(0.1));
                ui.end_row();
                ui.label(tl!("Boundary smoothing passes"));
                ui.add(egui::DragValue::new(&mut st.smooth).range(0..=5));
                ui.end_row();
            });
        });
    }
    let n = if app.ui.gee.supervised { 3 } else { 2 };
    let ready = app.ui.gee.stack.is_some() && (!app.ui.gee.supervised || labelled >= 20);
    section(ui, t, n, "Classify on Earth Engine", !have, have, |ui| {
        if app.ui.gee.stack.is_none() {
            ui.label(egui::RichText::new(tl!("Build the stack first (1 Data).")).color(t.text_dim));
        } else if app.ui.gee.supervised && labelled < 20 {
            ui.label(
                egui::RichText::new(crate::i18n::fmt(
                    "{n} points labelled: label at least 20, across your classes (3 Label).",
                    &[("n", &labelled.to_string())],
                ))
                .color(t.text_dim),
            );
        }
        if action(ui, t, "Classify", !have && ready, ready && !busy(app)).clicked() {
            let st = &app.ui.gee;
            let mut p = json!({"stack": st.stack, "scale": st.scale, "name": if st.supervised { "LULC" } else { "Clusters" }});
            if st.supervised {
                p["classifier"] = json!(CLASSIFIERS[st.classifier.min(3)]);
                p["trees"] = json!(st.trees);
                p["compare"] = json!(st.compare);
                p["post"] = json!({"majority": st.majority, "mmuHa": st.mmu, "fill": st.fill, "smooth": st.smooth});
                // The classes' colours, for Earth Engine's map tiles.
                let colors: serde_json::Map<String, Value> =
                    st.classes.iter().map(|c| (c.id.to_string(), json!(crate::rsclasses::hex(c.color)))).collect();
                p["colors"] = json!(colors);
                p["points"] = points_geojson(app);
            } else {
                p["mode"] = json!("unsupervised");
                p["clusters"] = json!(st.clusters);
                p["algorithm"] = json!(CLUSTERERS[st.clusterer.min(3)]);
            }
            run_tool(app, ctx, "classify", p);
        }
        if let Some(v) = app.ui.gee.result.clone() {
            report(app, ui, &v, t);
        }
    });
}

fn class_name(app: &RustGisApp, code: i64) -> String {
    app.ui.gee.classes.iter().find(|c| i64::from(c.id) == code).map_or_else(|| code.to_string(), |c| c.name.clone())
}

/// The accuracy report: overall accuracy and kappa, per-class accuracies, the error matrix,
/// Olofsson's area-adjusted estimates, the classifiers compared and the most important bands.
fn report(app: &RustGisApp, ui: &mut Ui, v: &Value, t: &crate::theme::Tokens) {
    if v.get("clusters").is_some() {
        ui.label(crate::i18n::fmt(
            "{n} clusters: name them in LEE RS Lab › 3 Classify, or label points and classify.",
            &[("n", &v["clusters"].to_string())],
        ));
        return;
    }
    let pct = |x: &Value| x.as_f64().map_or("—".to_string(), |f| format!("{:.1}%", f * 100.0));
    ui.label(
        egui::RichText::new(crate::i18n::fmt(
            "{clf}: overall accuracy {oa}, kappa {kappa} ({train} training, {valid} validation points)",
            &[
                ("clf", v["classifier"].as_str().unwrap_or("")),
                ("oa", &pct(&v["oa"])),
                ("kappa", &format!("{:.3}", v["kappa"].as_f64().unwrap_or(0.0))),
                ("train", &v["train"].to_string()),
                ("valid", &v["valid"].to_string()),
            ],
        ))
        .strong(),
    );
    let post: Vec<&str> = v["post"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !post.is_empty() {
        ui.label(egui::RichText::new(format!("{}: {}", tl!("Cleaning"), post.join(", "))).small().color(t.text_dim));
    }
    // Olofsson's table.
    if let Some(o) = v["olofsson"].as_object() {
        if let Some(s) = o.get("skipped").and_then(Value::as_str) {
            ui.label(egui::RichText::new(format!("{}: {s}", tl!("Area-adjusted accuracy skipped"))).small().color(t.text_dim));
        } else {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(crate::i18n::fmt(
                    "Area-adjusted (Olofsson et al. 2014): overall accuracy {oa}",
                    &[("oa", &pct(&o["oa"]))],
                ))
                .strong(),
            );
            egui::Grid::new("gee_olofsson").striped(true).num_columns(6).show(ui, |ui| {
                for h in ["Class", "Producer's", "User's", "Mapped (ha)", "Adjusted (ha)", "± 95% (ha)"] {
                    ui.label(egui::RichText::new(tl!(h)).small().strong());
                }
                ui.end_row();
                for r in o.get("rows").and_then(Value::as_array).into_iter().flatten() {
                    ui.label(class_name(app, r["class"].as_i64().unwrap_or(0)));
                    ui.label(pct(&r["pa"]));
                    ui.label(pct(&r["ua"]));
                    for k in ["mappedHa", "areaHa", "ciHa"] {
                        ui.label(format!("{:.1}", r[k].as_f64().unwrap_or(0.0)));
                    }
                    ui.end_row();
                }
            });
        }
    }
    // The error matrix: rows the reference, columns the map (Earth Engine's), classes from 1.
    if let Some(m) = v["matrix"].as_array() {
        let codes: Vec<usize> = (1..m.len())
            .filter(|i| {
                m[*i].as_array().is_some_and(|r| r.iter().any(|x| x.as_f64().unwrap_or(0.0) > 0.0))
                    || m.iter().any(|r| r[*i].as_f64().unwrap_or(0.0) > 0.0)
            })
            .collect();
        if !codes.is_empty() {
            egui::CollapsingHeader::new(tl!("Error matrix (rows: reference, columns: map)")).id_salt("gee_matrix").show(ui, |ui| {
                egui::Grid::new("gee_matrix_grid").striped(true).show(ui, |ui| {
                    ui.label("");
                    for c in &codes {
                        ui.label(egui::RichText::new(class_name(app, *c as i64)).small().strong());
                    }
                    ui.end_row();
                    for r in &codes {
                        ui.label(egui::RichText::new(class_name(app, *r as i64)).small().strong());
                        for c in &codes {
                            let x = m[*r][*c].as_f64().unwrap_or(0.0);
                            let text = egui::RichText::new(format!("{x:.0}"));
                            ui.label(if r == c { text.strong().color(t.green) } else { text });
                        }
                        ui.end_row();
                    }
                });
            });
        }
    }
    if let Some(c) = v["comparison"].as_object() {
        egui::CollapsingHeader::new(tl!("Classifiers compared")).id_salt("gee_compare").show(ui, |ui| {
            for (name, r) in c {
                ui.label(format!("{name}: {} · kappa {:.3}", pct(&r["oa"]), r["kappa"].as_f64().unwrap_or(0.0)));
            }
        });
    }
    if let Some(imp) = v["importance"].as_object()
        && !imp.is_empty()
    {
        let mut rows: Vec<(&String, f64)> = imp.iter().map(|(k, x)| (k, x.as_f64().unwrap_or(0.0))).collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top = rows.first().map_or(1.0, |r| r.1).max(1e-9);
        egui::CollapsingHeader::new(tl!("Band importance")).id_salt("gee_importance").show(ui, |ui| {
            for (k, x) in rows.into_iter().take(15) {
                ui.horizontal(|ui| {
                    ui.add_sized(egui::vec2(90.0, 16.0), egui::Label::new(egui::RichText::new(k.as_str()).small()));
                    let (r, _) = ui.allocate_exact_size(egui::vec2(160.0 * (x / top) as f32, 10.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 2.0, t.accent);
                });
            }
        });
    }
    let wrong = v["mismatches"].as_array().map_or(0, Vec::len);
    if wrong > 0 {
        ui.label(
            egui::RichText::new(crate::i18n::fmt(
                "{n} validation points disagree with the map: check their labels (3 Label).",
                &[("n", &wrong.to_string())],
            ))
            .small()
            .color(t.text_dim),
        );
    }
}

fn signatures_step(app: &mut RustGisApp, ui: &mut Ui, ctx: &egui::Context, t: &crate::theme::Tokens) {
    let have = app.ui.gee.signatures.is_some();
    let labelled = sample_rows(app).iter().filter(|r| r.3 > 0).count();
    section(ui, t, 1, "Signatures and separability", !have, have, |ui| {
        ui.label(egui::RichText::new(tl!("Each class's mean value in every band at its points, and how well each pair of classes is told apart (Jeffries-Matusita: 0 none, 2 fully; under 1.9 is worth a look).")).color(t.text_dim));
        let ready = app.ui.gee.stack.is_some() && labelled >= 10;
        if action(ui, t, "Compute Signatures", !have && ready, ready && !busy(app)).clicked() {
            let p = json!({"stack": app.ui.gee.stack, "points": points_geojson(app)});
            run_tool(app, ctx, "signatures", p);
        }
        let Some(v) = app.ui.gee.signatures.clone() else { return };
        let bands: Vec<String> = v["bands"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
        let classes: Vec<i64> = v["classes"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let series: Vec<(String, egui::Color32, Vec<f64>)> = classes
            .iter()
            .map(|c| {
                let def = app.ui.gee.classes.iter().find(|d| i64::from(d.id) == *c);
                let colour = def.map_or(egui::Color32::GRAY, |d| egui::Color32::from_rgb(d.color[0], d.color[1], d.color[2]));
                let means = v["means"][c.to_string()].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                (class_name(app, *c), colour, means)
            })
            .collect();
        crate::rsclasses::spectra_chart(ui, &bands, &series, t);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tl!("Jeffries-Matusita separability")).strong());
        egui::Grid::new("gee_jm").striped(true).show(ui, |ui| {
            ui.label("");
            for c in &classes {
                ui.label(egui::RichText::new(class_name(app, *c)).small().strong());
            }
            ui.end_row();
            for (a, row) in classes.iter().zip(v["jm"].as_array().into_iter().flatten()) {
                ui.label(egui::RichText::new(class_name(app, *a)).small().strong());
                for x in row.as_array().into_iter().flatten() {
                    match x.as_f64() {
                        Some(d) => {
                            let colour = if d >= 1.9 {
                                t.green
                            } else if d >= 1.0 {
                                t.text
                            } else {
                                t.red
                            };
                            ui.label(egui::RichText::new(format!("{d:.2}")).color(colour));
                        }
                        None => {
                            ui.label("—");
                        }
                    }
                }
                ui.end_row();
            }
        });
    });
}

fn map_step(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let map = app.ui.gee.classified.clone();
    let have = !map.is_empty() && app.session.map().layer_by_name(&map).is_some();
    section(ui, t, 1, "Map layout (print)", have, false, |ui| {
        if !have {
            ui.label(
                egui::RichText::new(tl!("Classify first (4 Classify or Auto LULC): the map is made of the class map.")).color(t.text_dim),
            );
            return;
        }
        ui.label(
            egui::RichText::new(crate::i18n::fmt(
                "Of {map}: title, legend, scale bar, north arrow, a locator inset and the accuracy, in Khmer or English.",
                &[("map", &map)],
            ))
            .color(t.text_dim),
        );
        if action(ui, t, "Make the Map Layout", true, true).clicked() {
            let place = aoi(app).map(|a| a.1).unwrap_or_default();
            let year = app
                .ui
                .gee
                .stack
                .as_ref()
                .and_then(|s| s["start"].as_str().map(|d| d.get(..4).unwrap_or("").to_string()))
                .unwrap_or_default();
            let title = crate::rslab::auto_title(&place, &year, true, crate::khdata::khmer());
            let mut q = json!({"lang": crate::khdata::lang(), "title": title, "author": "Geoinformatics and Research Lab, RUPP"});
            if let Some(v) = app.ui.gee.result.as_ref().filter(|v| v.get("oa").is_some()) {
                q["note"] = json!(crate::i18n::fmt(
                    "Overall accuracy {oa}%, kappa {kappa} ({clf}, Google Earth Engine)",
                    &[
                        ("oa", &format!("{:.1}", v["oa"].as_f64().unwrap_or(0.0) * 100.0)),
                        ("kappa", &format!("{:.2}", v["kappa"].as_f64().unwrap_or(0.0))),
                        ("clf", v["classifier"].as_str().unwrap_or("")),
                    ],
                ));
            }
            let _ = app.run("layer.select", json!({"layer": map}));
            match app.run("khgis.autoLayout", q) {
                Ok(_) => say(app, true, tl!("The map layout is open.").to_string()),
                Err(e) => say(app, false, e),
            }
        }
    });
}

fn auto_step(app: &mut RustGisApp, ui: &mut Ui, ctx: &egui::Context, t: &crate::theme::Tokens) {
    let have = app.ui.gee.auto.is_some();
    section(ui, t, 1, "Automated LULC (no labelling)", false, false, |ui| {
        ui.label(
            egui::RichText::new(tl!("Labels come from ESA WorldCover: a hierarchical Random Forest (water, non-water, vegetation) is trained on the reference year and applied to the year you map. Its accuracy is agreement with WorldCover on held-out blocks, not field-checked accuracy."))
                .color(t.text_dim),
        );
        let st = &mut app.ui.gee;
        ui.horizontal(|ui| {
            ui.radio_value(&mut st.auto_change, false, tl!("One year"));
            ui.radio_value(&mut st.auto_change, true, tl!("Change between two years"));
        });
        egui::Grid::new("gee_auto").num_columns(2).show(ui, |ui| {
            if st.auto_change {
                ui.label(tl!("From year"));
                ui.add(egui::DragValue::new(&mut st.year_a).range(2017..=2100));
                ui.end_row();
                ui.label(tl!("To year"));
                ui.add(egui::DragValue::new(&mut st.year_b).range(2017..=2100));
                ui.end_row();
            } else {
                ui.label(tl!("Year"));
                ui.add(egui::DragValue::new(&mut st.auto_year).range(2017..=2100));
                ui.end_row();
            }
            ui.label(tl!("Reference year (WorldCover)"));
            egui::ComboBox::from_id_salt("gee_ref").selected_text(st.ref_year.to_string()).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.ref_year, 2020, "2020");
                ui.selectable_value(&mut st.ref_year, 2021, "2021");
            });
            ui.end_row();
            ui.label(tl!("Scale (m)"));
            ui.add(egui::DragValue::new(&mut st.auto_scale).range(10..=500));
            ui.end_row();
            ui.label(tl!("Cloud (%)"));
            ui.add(egui::Slider::new(&mut st.cloud, 0.0..=100.0).integer());
            ui.end_row();
        });
    });
    section(ui, t, 2, "Run on Earth Engine", !have, have, |ui| {
        if action(ui, t, "Run Automated LULC", !have, !busy(app)).clicked() {
            match aoi(app) {
                Ok((g, _)) => {
                    let st = &app.ui.gee;
                    let p = json!({"aoi": g, "change": st.auto_change, "year": st.auto_year, "yearA": st.year_a, "yearB": st.year_b,
                        "refYear": st.ref_year, "scale": st.auto_scale, "cloud": st.cloud, "trees": 80});
                    run_tool(app, ctx, "auto", p);
                }
                Err(e) => say(app, false, e),
            }
        }
        let Some(v) = app.ui.gee.auto.clone() else { return };
        let r = &v["report"];
        let pct = |x: &Value| x.as_f64().map_or("—".to_string(), |f| format!("{:.1}%", f * 100.0));
        ui.label(
            egui::RichText::new(crate::i18n::fmt(
                "Agreement with WorldCover {oa}, kappa {kappa}, macro F1 {f1} ({n} held-out pixels)",
                &[
                    ("oa", &pct(&r["oa"])),
                    ("kappa", &format!("{:.3}", r["kappa"].as_f64().unwrap_or(0.0))),
                    ("f1", &pct(&r["macro_f1"])),
                    ("n", &r["n"].to_string()),
                ],
            ))
            .strong(),
        );
        if let Some(s) = v["summary"].as_object() {
            ui.label(crate::i18n::fmt(
                "Changed: {ha} ha of {total} ha ({pct}%)",
                &[
                    ("ha", &format!("{:.0}", s["changed_ha"].as_f64().unwrap_or(0.0))),
                    ("total", &format!("{:.0}", s["total_ha"].as_f64().unwrap_or(0.0))),
                    ("pct", &format!("{:.1}", s["changed_pct"].as_f64().unwrap_or(0.0))),
                ],
            ));
            let flows: Vec<(String, String, f64)> = s["top_flows"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| Some((f[0].as_str()?.to_string(), f[1].as_str()?.to_string(), f[2].as_f64()?)))
                .collect();
            if !flows.is_empty() {
                crate::rslab::sankey(ui, &flows);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panel's settings go into the project and come back; a new project starts it afresh
    /// but keeps the bridge, and the token never goes into the project.
    #[test]
    fn settings_follow_the_project() {
        let mut app = RustGisApp::with_sample();
        app.ui.gee.url = "https://bridge.example".into();
        app.ui.gee.token = "secret".into();
        app.ui.gee.sensor = 4;
        app.ui.gee.trees = 120;
        app.ui.gee.classes.truncate(3);
        app.ui.gee.result = Some(json!({"oa": 0.9}));
        keep_in_project(&mut app);
        let kept = app.session.project.tool_settings[TOOL_KEY].clone();
        assert!(!kept.to_string().contains("secret"));
        app.ui.gee = State::default();
        follow_project(&mut app);
        assert_eq!((app.ui.gee.sensor, app.ui.gee.trees, app.ui.gee.classes.len()), (4, 120, 3));
        assert_eq!(app.ui.gee.result.as_ref().unwrap()["oa"], 0.9);
        app.ui.gee.url = "https://bridge.example".into();
        app.session.project.tool_settings.remove(TOOL_KEY);
        follow_project(&mut app);
        assert_eq!((app.ui.gee.trees, app.ui.gee.url.as_str()), (300, "https://bridge.example"));
        assert!(app.ui.gee.result.is_none());
    }

    /// A boundary's heights are dropped before it goes to Earth Engine, which refuses them.
    #[test]
    fn heights_are_dropped_from_the_area() {
        let mut g = json!({"type": "MultiPolygon", "coordinates": [[[[104.8, 11.5, 0.0], [104.9, 11.5, 3.5, 1.0], [104.8, 11.6]]]]});
        flatten(&mut g["coordinates"]);
        assert_eq!(g["coordinates"], json!([[[[104.8, 11.5], [104.9, 11.5], [104.8, 11.6]]]]));
    }

    #[test]
    fn links_are_encoded_for_the_proxy() {
        assert_eq!(urlencode("https://e.g/a?b=c&d=1 2"), "https%3A%2F%2Fe.g%2Fa%3Fb%3Dc%26d%3D1%202");
    }

    #[test]
    fn the_bridge_answer_is_read() {
        let ok = |body: &str| Ok(HttpResponse { status: 200, body: body.as_bytes().to_vec(), headers: Vec::new() });
        assert_eq!(answer(ok(r#"{"ok": {"bands": ["red"]}}"#)).unwrap()["bands"][0], "red");
        assert_eq!(answer(ok(r#"{"error": "no clear images"}"#)).unwrap_err(), "no clear images");
        assert!(answer(ok("<html>")).unwrap_err().contains("200"));
    }

    /// A finished classification lands as a styled class map and its report; a points answer
    /// as a layer whose class fields are a number and a text.
    #[test]
    fn answers_land_as_layers() {
        let mut app = RustGisApp::with_sample();
        app.ui.gee.url = "https://bridge.example".into();
        let fc = json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "properties": {"point_id": 1, "use": "train", "class_code": null, "class_name": null, "wc_hint": "Cropland"},
             "geometry": {"type": "Point", "coordinates": [104.9, 11.55]}},
            {"type": "Feature", "properties": {"point_id": 2, "use": "valid", "class_code": null, "class_name": null, "wc_hint": "Water"},
             "geometry": {"type": "Point", "coordinates": [104.95, 11.56]}}]});
        landed(&mut app, "samples", json!({"points": fc, "train": 1, "valid": 1, "note": "", "short": []}));
        let rows = sample_rows(&app);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].3, rows[0].4.as_str(), rows[0].5.as_str()), (0, "train", "Cropland"));
        // A labelled point goes to the bridge with its class and use.
        let layer = app.ui.gee.points.clone();
        app.run("edit.enable", json!({"on": true})).unwrap();
        app.run("edit.setValue", json!({"layer": layer, "row": 0, "field": "class_code", "value": 2})).unwrap();
        let g = points_geojson(&app);
        assert_eq!(g["features"].as_array().unwrap().len(), 1);
        assert_eq!(g["features"][0]["properties"]["class_code"], 2);
        assert_eq!(g["features"][0]["properties"]["use"], "train");
        // A report with Olofsson's rows reads.
        let v = json!({"classifier": "Random Forest", "oa": 0.9, "kappa": 0.85, "train": 70, "valid": 30, "files": [],
            "olofsson": {"oa": 0.88, "rows": [{"class": 1, "pa": 0.9, "ua": 0.8, "areaHa": 10.0, "ciHa": 1.0, "mappedHa": 9.0}]}});
        landed(&mut app, "classify", v);
        assert!(app.ui.gee.result.is_some());
        // A stack's Earth Engine tiles go on the map at once, its notes are said, and its file
        // waits to be drawn red, green and blue.
        let tiles = json!([{"name": "S2", "url": "https://earthengine.googleapis.com/v1/projects/p/maps/m/tiles/{z}/{x}/{y}"}]);
        let files = json!([{"name": "S2 file", "url": "https://earthengine.googleapis.com/x"}]);
        landed(
            &mut app,
            "stack",
            json!({"bands": ["blue", "green", "red", "nir"], "tiles": tiles, "notes": ["S2: a note"], "files": files}),
        );
        let listed = app.run("map.tiles", json!({})).unwrap().to_string();
        assert!(listed.contains("S2 (Earth Engine)"), "{listed}");
        assert!(app.ui.gee.log.iter().any(|l| l.1 == "S2: a note"));
        assert!(app.ui.gee.to_style.iter().any(|(_, look, _)| matches!(look, Look::Rgb([3, 2, 1]))));
        assert!(app.ui.gee.log.iter().any(|l| l.1.contains("90.0")), "{:?}", app.ui.gee.log);
    }
}
