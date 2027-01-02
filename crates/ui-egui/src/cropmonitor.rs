//! The Crop Monitor tab ([`crate::doctabs::Doc::CropMonitor`]): crops watched from space, field by field,
//! after the Srae Monitor web app. The fields are a polygon layer of the map, one polygon a field,
//! with its crop and its sowing and harvest dates in the layer's own columns, so they are drawn,
//! printed, edited and exported as any layer. The figures read from Sentinel-2 (Planetary
//! Computer) are kept with the project, each by its field's outline: a field drawn anew is read
//! anew.

mod crop;
mod edges;
pub(crate) mod net;
mod parcels;
mod soil;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
mod view;
mod weather;
mod weatherview;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use rustgis_engine::data::{Dataset, Geometry};
use rustgis_engine::geom::Coord;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::rslab::{Answer, Scene, fetch, scenes, search_url};
use crate::rssignal::{civil, day_of, inside};
use crop::{BANDS, Cells, Crop, INDICES, Picture, Reading, Ring, Stage, crop_of};

pub(crate) use view::show;

/// The project's setting key.
pub(crate) const KEY: &str = "cropMonitor";
/// A field's columns.
const COLUMNS: [(&str, &str); 9] = [
    ("name", "text"),
    ("crop", "text"),
    ("variety", "text"),
    ("sowing", "date"),
    ("harvest", "date"),
    ("owner", "text"),
    ("notes", "text"),
    ("area_ha", "double"),
    ("location", "text"),
];
/// How far NDVI falls between two clear images before a field is said to need a look.
const DROP: f64 = -0.05;
/// The images read at once, and the most of one field's season.
const AT_ONCE: usize = 8;
const MOST_DATES: usize = 80;
/// Check All looks this many days back, at this many images of a field at the most.
const CHECK_DAYS: i64 = 60;
const CHECK_MOST: usize = 12;
/// The most fields watched.
const MOST_FIELDS: usize = 2000;

/// A field: a polygon of the layer.
#[derive(Clone, Debug)]
struct Field {
    row: usize,
    /// Of its outline: what its readings are kept by.
    key: String,
    name: String,
    /// The text of its crop, and the crop when it is a known one.
    crop: String,
    kind: Option<&'static Crop>,
    sowing: Option<i64>,
    harvest: Option<i64>,
    area_ha: f64,
    rings: Arc<Vec<Ring>>,
    bbox: [f64; 4],
}

impl Field {
    fn stage(&self, today: i64) -> Option<Stage> {
        crop::stage(self.kind?, self.sowing, self.harvest, today)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Sort {
    #[default]
    Name,
    Lowest,
    Drop,
    Largest,
}

type Dates = BTreeMap<String, Reading>;

/// What is kept with the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    layer: String,
    #[serde(skip_serializing_if = "is_default")]
    index: usize,
    #[serde(skip_serializing_if = "is_default")]
    sort: Sort,
    #[serde(skip_serializing_if = "is_default")]
    last_year: bool,
    /// Each field's readings by date.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    readings: BTreeMap<String, Dates>,
    /// Each field's soil.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    soils: BTreeMap<String, soil::Soil>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// A field being read: its dates still to read, the newest first.
struct Task {
    key: String,
    name: String,
    cells: Arc<Cells>,
    /// Check All reads until this many clear dates are known; a season, every date.
    enough: Option<usize>,
    /// The dates looked for.
    from: i64,
    to: i64,
    queue: VecDeque<Read>,
    ready: bool,
    running: usize,
    read: usize,
}

#[derive(Clone)]
struct Read {
    date: String,
    item: String,
    offset: f64,
    again: bool,
}

/// A search under way for the dates over the fields near each other.
struct Search {
    tasks: Vec<String>,
    waiting: Vec<Answer>,
    found: Vec<Scene>,
}

/// The images being read for a field, or the fields being looked at: how many are done, of how
/// many. `None` while nothing is.
pub(crate) fn under_way(app: &RustGisApp) -> Option<(usize, usize)> {
    let job = &app.ui.crops.job;
    match job.tasks.iter().find(|t| t.ready && t.enough.is_none()) {
        Some(t) => Some((t.read, t.read + t.running + t.queue.len())),
        None if job.tasks.is_empty() => None,
        None => Some((job.all.saturating_sub(job.tasks.len()), job.all)),
    }
}

#[derive(Default)]
struct Job {
    searches: Vec<Search>,
    tasks: Vec<Task>,
    running: Vec<(String, Read, Answer)>,
    all: usize,
}

/// The picture shown of the picked field, or on its way.
#[derive(Default)]
struct Shown {
    key: String,
    date: String,
    waiting: Option<Answer>,
    picture: Option<Arc<Picture>>,
    failed: Option<String>,
}

#[derive(Default)]
pub struct State {
    kept: Kept,
    picked: Option<String>,
    find: String,
    colour: bool,
    job: Job,
    shown: Shown,
    /// The date asked for; none: the last clear one.
    date: Option<String>,
    said: Option<(bool, String)>,
    /// The layer's fields as last read, and what they were read from.
    fields: Arc<Vec<Field>>,
    of: Option<(u64, rustgis_engine::data::Features, usize)>,
    /// The row picked on the map last seen.
    chosen: Option<usize>,
    /// The layer and its rows last seen, so what is drawn next is known.
    rows: Option<(u64, usize)>,
    view: view::View,
    pub(crate) trace: trace::State,
    weather: Vec<weather::Asked>,
    soil: soil::Sources,
}

impl State {
    /// Whether clicks on the map trace a field.
    pub(crate) fn tracing(&self) -> bool {
        self.trace.on
    }
}

// ------------------------------------------------------------------------- with the project

pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let k = &app.ui.crops.kept;
    (*k != Kept::default()).then(|| serde_json::to_value(k).unwrap_or_default())
}

pub(crate) fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) => {
            settings.insert(KEY.to_string(), v);
        }
    }
}

pub(crate) fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let mut kept: Kept = serde_json::from_value(v).unwrap_or_default();
    kept.index = kept.index.min(INDICES.len() - 1);
    app.ui.crops = State { kept, ..State::default() };
}

// ------------------------------------------------------------------------------- the fields

/// The outline's name for its readings: the same for the same corners.
fn key_of(rings: &[Ring]) -> String {
    // FNV-1a, which is the same on every machine.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in rings.iter().flatten() {
        for v in p {
            for b in ((v * 1e6).round() as i64).to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    format!("{h:016x}")
}

/// The first of `names` that is a column of `ds`.
fn column(ds: &Dataset, names: &[&str]) -> Option<usize> {
    names.iter().find_map(|n| ds.field_index(n))
}

fn read_fields(ds: &Dataset) -> Vec<Field> {
    let to = ds.lonlat_conversion().ok();
    let name = column(ds, &["name", "field", "field_name", "ឈ្មោះ"]);
    let crop = column(ds, &["crop", "ដំណាំ"]);
    let sowing = column(ds, &["sowing", "sowing_date", "planted"]);
    let harvest = column(ds, &["harvest", "harvest_date"]);
    let said = |r: usize, c: Option<usize>| -> String {
        c.map(|c| ds.value(r, c)).filter(|v| !v.is_null()).map(|v| v.to_string().trim().to_string()).unwrap_or_default()
    };
    let mut out = Vec::new();
    for r in 0..ds.features.len() {
        let Some(g) = ds.features.geometry(r) else { continue };
        let g = match &to {
            Some(to) => match Dataset::geometry_to_lonlat_by(to, g) {
                Ok(g) => g.into_owned(),
                Err(_) => continue,
            },
            None => continue,
        };
        let Geometry::Polygon(polys) = &g else { continue };
        let rings: Vec<Ring> = polys.iter().flatten().map(|r| r.iter().map(|c| [c.x, c.y]).collect()).collect();
        let mut area = 0.0;
        for p in polys {
            for (i, ring) in p.iter().enumerate() {
                let ring: &[Coord] = ring;
                let a = rustgis_engine::geom::wgs84_ring_perimeter_area_m2(ring).1.abs();
                area += if i == 0 { a } else { -a };
            }
        }
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in rings.iter().flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        if !b.iter().all(|v| v.is_finite()) || area.is_nan() || area <= 0.0 {
            continue;
        }
        let crop = said(r, crop);
        let name = Some(said(r, name)).filter(|n| !n.is_empty());
        out.push(Field {
            row: r,
            key: key_of(&rings),
            name: name.unwrap_or_else(|| fmt("Field {n}", &[("n", &(r + 1).to_string())])),
            kind: crop_of(&crop),
            crop,
            sowing: day_of(&said(r, sowing)),
            harvest: day_of(&said(r, harvest)),
            area_ha: area / 10_000.0,
            rings: Arc::new(rings),
            bbox: b,
        });
        if out.len() == MOST_FIELDS {
            break;
        }
    }
    out
}

/// Reads the layer's fields again when they changed, and fills in what was just drawn.
fn follow(app: &mut RustGisApp) {
    let Some(l) = app.session.map().layer_by_name(&app.ui.crops.kept.layer) else {
        app.ui.crops.fields = Arc::default();
        app.ui.crops.of = None;
        return;
    };
    let (instance, rows, columns) = (l.instance_id(), l.dataset.features.len(), l.dataset.fields.len());
    let same = app.ui.crops.of.as_ref().is_some_and(|(i, f, c)| *i == instance && *c == columns && f.shares(&l.dataset.features));
    if !same {
        let fields = Arc::new(read_fields(&l.dataset));
        let of = Some((instance, l.dataset.features.clone(), columns));
        let st = &mut app.ui.crops;
        (st.fields, st.of) = (fields, of);
        if st.picked.as_ref().is_none_or(|p| !st.fields.iter().any(|f| f.key == *p)) {
            st.picked = st.fields.first().map(|f| f.key.clone());
        }
    }
    let chosen = app.session.map().layer_by_name(&app.ui.crops.kept.layer).and_then(|l| l.selection.first().copied());
    if chosen != app.ui.crops.chosen {
        let st = &mut app.ui.crops;
        st.chosen = chosen;
        if let Some(f) = st.fields.iter().find(|f| Some(f.row) == chosen)
            && st.picked.as_ref() != Some(&f.key)
        {
            (st.picked, st.date) = (Some(f.key.clone()), None);
        }
    }
    let before = app.ui.crops.rows.replace((instance, rows));
    if let Some((i, n)) = before
        && i == instance
        && rows == n + 1
        && app.session.map().editing.settings.enabled
        && let Some(f) = app.ui.crops.fields.iter().find(|f| f.row == n).cloned()
    {
        app.ui.crops.picked = Some(f.key.clone());
        fill_in(app, &f);
    }
}

fn run(app: &mut RustGisApp, command: &str, p: Value) -> bool {
    match app.run(command, p) {
        Ok(_) => {
            app.map.invalidate();
            true
        }
        Err(e) => {
            app.ui.crops.said = Some((false, e));
            false
        }
    }
}

/// Gives a field just drawn its name, area and place, where it has none.
fn fill_in(app: &mut RustGisApp, f: &Field) {
    let layer = app.ui.crops.kept.layer.clone();
    let place = place_of((f.bbox[0] + f.bbox[2]) / 2.0, (f.bbox[1] + f.bbox[3]) / 2.0);
    let area = (f.area_ha * 10_000.0).round() / 10_000.0;
    for (field, value) in [("name", json!(f.name)), ("area_ha", json!(area)), ("location", json!(place))] {
        let Some(l) = app.session.map().layer_by_name(&layer) else { return };
        let empty = |c: usize| l.dataset.value(f.row, c).to_string().trim().is_empty() || l.dataset.value(f.row, c).is_null();
        if l.dataset.field_index(field).is_some_and(empty) && value != json!("") {
            run(app, "edit.setValue", json!({"layer": layer, "row": f.row, "field": field, "value": value}));
        }
    }
}

/// The commune, district and province of a place in Cambodia, in the interface's language; empty
/// elsewhere.
fn place_of(lon: f64, lat: f64) -> String {
    use crate::khdata::{communes, contains, districts, khmer, provinces};
    let km = khmer();
    let say = |en: &str, kh: &str| if km && !kh.is_empty() { kh.to_string() } else { en.to_string() };
    let Some(p) = provinces().into_iter().find(|p| contains(&p.3, lon, lat)) else { return String::new() };
    let mut out = vec![say(&p.0, &p.1)];
    if let Some(d) = districts(&p.0).into_iter().find(|d| contains(&d.3, lon, lat)) {
        out.insert(0, say(&d.0, &d.1));
        if let Some(c) = communes(&p.0, &d.0).into_iter().find(|c| contains(&c.3, lon, lat)) {
            out.insert(0, say(&c.0, &c.1));
        }
    }
    out.join(", ")
}

/// Makes the layer the fields are drawn in, when there is none, and gives it the columns it lacks.
fn field_layer(app: &mut RustGisApp) -> bool {
    let named = app.ui.crops.kept.layer.clone();
    if app.session.map().layer_by_name(&named).is_none() {
        let name = crate::rslab::fresh(app, tl_raw!("Crop Fields"));
        let fields: Vec<Value> = COLUMNS.iter().map(|(n, t)| json!({"name": n, "type": t})).collect();
        if !run(app, "layer.create", json!({"name": name, "geometry": "polygon", "crs": "EPSG:4326", "fields": fields})) {
            return false;
        }
        // Outlines, so the images show inside them.
        run(app, "layer.noFill", json!({"layer": name}));
        run(app, "layer.outline", json!({"layer": name, "color": "#e08a00", "width": 2}));
        app.ui.crops.kept.layer = name;
    }
    let layer = app.ui.crops.kept.layer.clone();
    if !app.session.map().editing.settings.enabled && !run(app, "edit.enable", json!({"on": true})) {
        return false;
    }
    for (name, ty) in COLUMNS {
        let lacks = app.session.map().layer_by_name(&layer).is_some_and(|l| l.dataset.field_index(name).is_none());
        if lacks && !run(app, "edit.addField", json!({"layer": layer, "name": name, "type": ty})) {
            return false;
        }
    }
    true
}

/// The map beside the tab, with Add Polygon in hand.
fn draw_field(app: &mut RustGisApp) {
    if !field_layer(app) {
        return;
    }
    let layer = app.ui.crops.kept.layer.clone();
    run(app, "layer.select", json!({"layer": layer}));
    if app.ui.doc_tabs.active == Some(crate::doctabs::Doc::CropMonitor) {
        crate::doctabs::split(app, crate::doctabs::Doc::CropMonitor, false);
    }
    run(app, "tool.set", json!({"tool": "createPolygon"}));
    let line = tl!("Click the field's corners on the map; double-click the last one.").to_string();
    app.ui.crops.said = Some((true, line));
}

/// Sets a field's column.
fn set(app: &mut RustGisApp, row: usize, field: &str, value: Value) {
    if field_layer(app) {
        let layer = app.ui.crops.kept.layer.clone();
        run(app, "edit.setValue", json!({"layer": layer, "row": row, "field": field, "value": value}));
    }
}

// -------------------------------------------------------------------------- the backup file

/// Whether a file is a backup of the Srae Monitor web app.
pub(crate) fn is_backup(name: &str, bytes: &[u8]) -> bool {
    name.to_lowercase().ends_with(".json")
        && bytes.get(..bytes.len().min(400)).is_some_and(|b| String::from_utf8_lossy(b).contains("\"srae-monitor\""))
}

/// Opens a backup of the web app: its fields go in the field layer (those already there are left),
/// and its scouting notes in a layer of points.
pub(crate) fn open_backup(app: &mut RustGisApp, bytes: &[u8]) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if v["app"].as_str() != Some("srae-monitor") {
        return Err(tl!("This isn't a Srae Monitor backup file.").to_string());
    }
    crate::doctabs::open(app, crate::doctabs::Doc::CropMonitor);
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let km = crate::khdata::khmer();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut features = Vec::new();
    follow(app);
    let have: Vec<String> = app.ui.crops.fields.iter().map(|f| f.key.clone()).collect();
    for f in v["fields"].as_array().into_iter().flatten() {
        names.insert(text(f, "id"), text(f, "name"));
        let rings: Vec<Ring> = crate::rslab::polygons(&f["geometry"]).into_iter().flatten().collect();
        if rings.is_empty() || have.contains(&key_of(&rings)) {
            continue;
        }
        let a = &f["admin"];
        let place: Vec<String> =
            (if km { ["km", "dkm", "pkm"] } else { ["en", "den", "pen"] }).iter().map(|k| text(a, k)).filter(|s| !s.is_empty()).collect();
        let middle = rings.first().and_then(|r| Some((r.first()?, r.get(r.len() / 2)?)));
        let found = || middle.map(|(p, q)| place_of((p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0)).unwrap_or_default();
        let crop = text(f, "crop");
        let date = |k: &str| Some(text(f, k)).filter(|d| day_of(d).is_some());
        features.push(json!({"type": "Feature", "geometry": f["geometry"], "properties": {
            "name": text(f, "name"),
            "crop": crop_of(&crop).map_or(crop.clone(), |c| tl_raw!(c.name).to_string()),
            "variety": text(f, "variety"),
            "sowing": date("sowing"),
            "harvest": date("harvest"),
            "owner": text(f, "owner"),
            "notes": text(f, "desc"),
            "area_ha": f["areaM2"].as_f64().map(|a| a.round() / 10_000.0),
            "location": if place.is_empty() { found() } else { place.join(", ") },
        }}));
    }
    let added = features.len();
    if added > 0 {
        if !field_layer(app) {
            return Err(app.ui.crops.said.clone().map_or_else(String::new, |s| s.1));
        }
        let layer = app.ui.crops.kept.layer.clone();
        for f in &features {
            let mut a = f["properties"].clone();
            if let Some(m) = a.as_object_mut() {
                m.retain(|_, v| !v.is_null() && *v != json!(""));
            }
            app.run("edit.addFeature", json!({"layer": layer, "geometry": f["geometry"], "attributes": a}))?;
        }
        let _ = app.run("select.clear", Value::Null);
        // Not taken for one just drawn.
        app.ui.crops.rows = None;
        app.ui.crops.picked = None;
        follow(app);
        let _ = app.run("layer.zoomTo", json!({"layer": layer}));
    }
    let notes: Vec<Value> = v["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let (x, y) = (n["lng"].as_f64()?, n["lat"].as_f64()?);
            Some(json!({"type": "Feature", "geometry": {"type": "Point", "coordinates": [x, y]}, "properties": {
                "field": names.get(&text(n, "fieldId")).cloned().unwrap_or_default(),
                "kind": text(n, "cat"), "date": text(n, "date"), "notes": text(n, "text"), "photo": text(n, "photo"),
            }}))
        })
        .collect();
    let scouted = notes.len();
    if scouted > 0 {
        let name = crate::rslab::fresh(app, tl_raw!("Scouting"));
        let all = json!({"type": "FeatureCollection", "features": notes});
        app.run("layer.addDataText", json!({"fileName": "scouting.geojson", "text": all.to_string(), "name": name}))?;
    }
    app.map.invalidate();
    let line = fmt("{n} fields and {k} scouting notes opened.", &[("n", &added.to_string()), ("k", &scouted.to_string())]);
    app.ui.crops.said = Some((true, line));
    Ok(json!({"fields": added, "notes": scouted}))
}

/// The field the web app shows people first: rice by Battambang.
fn try_one(app: &mut RustGisApp) {
    if !field_layer(app) {
        return;
    }
    let today = crate::plan::today();
    let g = json!({"type": "Polygon", "coordinates": [[[103.1352, 13.0905], [103.1418, 13.0909], [103.1421, 13.0861], [103.1356, 13.0856], [103.1352, 13.0905]]]});
    let a = json!({"name": tl_raw!("Example field"), "crop": tl_raw!("Rice, dry season"), "sowing": civil(today - 60)});
    let layer = app.ui.crops.kept.layer.clone();
    if run(app, "edit.addFeature", json!({"layer": layer, "geometry": g, "attributes": a})) {
        app.ui.crops.rows = None;
        follow(app);
        if let Some(f) = app.ui.crops.fields.last().cloned() {
            app.ui.crops.picked = Some(f.key.clone());
            fill_in(app, &f);
        }
        let _ = app.run("layer.zoomTo", json!({"layer": layer}));
    }
}

// ----------------------------------------------------------------------- reading the images

fn image_url(cells: &Cells, item: &str) -> String {
    let (b, (w, h)) = (cells.bbox, cells.size);
    let assets: String = BANDS.iter().map(|a| format!("&assets={a}")).collect();
    format!(
        "{}/{:.6},{:.6},{:.6},{:.6}/{w}x{h}.tif?collection=sentinel-2-l2a&item={item}{assets}&return_mask=false",
        crate::rslab::DATA,
        b[0],
        b[1],
        b[2],
        b[3]
    )
}

/// The clear dates of a field, the newest first.
fn clear_dates(kept: &Kept, key: &str) -> Vec<(i64, f64)> {
    let dates = kept.readings.get(key);
    dates.into_iter().flatten().rev().filter_map(|(d, r)| Some((day_of(d)?, r.value(0)?))).collect()
}

/// NDVI now and how it changed since the clear image before, and whether that needs a look: not
/// when the crop is ripening, nor over more than a month.
fn standing(kept: &Kept, f: &Field, today: i64) -> (Option<(i64, f64)>, Option<f64>, bool) {
    let list = clear_dates(kept, &f.key);
    let last = list.first().copied();
    let change = list.first().zip(list.get(1)).filter(|(a, b)| a.0 - b.0 <= 40).map(|(a, b)| a.1 - b.1);
    let ripe = last.is_some_and(|l| f.stage(l.0.min(today)).is_some_and(|s| s.ripe()));
    (last, change, change.is_some_and(|c| c <= DROP) && !ripe)
}

/// Starts reading `fields`: the last clear images of each (`enough` of them), or every date
/// between `from` and `to`.
fn start(app: &mut RustGisApp, fields: &[Field], span: (i64, i64), enough: Option<usize>) {
    let st = &mut app.ui.crops;
    st.said = None;
    let (from, to) = span;
    let mut boxes: Vec<([f64; 4], Vec<String>)> = Vec::new();
    for f in fields {
        if st.job.tasks.iter().any(|t| t.key == f.key) {
            continue;
        }
        let Some(cells) = Cells::of(&f.rings) else { continue };
        let task = Task {
            key: f.key.clone(),
            name: f.name.clone(),
            cells: Arc::new(cells),
            enough,
            from,
            to,
            queue: VecDeque::new(),
            ready: false,
            running: 0,
            read: 0,
        };
        st.job.tasks.push(task);
        st.job.all += 1;
        // Fields near each other are searched together.
        let join = |b: &[f64; 4]| [b[0].min(f.bbox[0]), b[1].min(f.bbox[1]), b[2].max(f.bbox[2]), b[3].max(f.bbox[3])];
        let near = boxes.iter_mut().find(|(b, _)| {
            let j = join(b);
            j[2] - j[0] <= 0.3 && j[3] - j[1] <= 0.3
        });
        match near {
            Some((b, keys)) => {
                *b = join(b);
                keys.push(f.key.clone());
            }
            None => boxes.push((f.bbox, vec![f.key.clone()])),
        }
    }
    for (b, tasks) in boxes {
        // A search answers 200 images at the most: a long season is asked for in parts.
        let mut waiting = Vec::new();
        let mut a = from;
        while a <= to {
            let z = (a + 120).min(to);
            waiting.push(fetch(&search_url(crate::rslab::Dataset::Sentinel2, b, &civil(a), &civil(z), 80.0)));
            a = z + 1;
        }
        st.job.searches.push(Search { tasks, waiting, found: Vec::new() });
    }
}

fn check_all(app: &mut RustGisApp) {
    let today = crate::plan::today();
    let fields = app.ui.crops.fields.clone();
    start(app, &fields, (today - CHECK_DAYS, today), Some(2));
}

/// The season looked at: from a month before sowing to a month after harvest, or the year past;
/// never after today.
fn season(f: &Field, today: i64) -> (i64, i64) {
    match f.sowing {
        Some(s) if s <= today => {
            let end = f.stage(today).map_or(s + 330, |g| g.harvest) + 30;
            (s - 30, end.min(today))
        }
        _ => (today - 365, today),
    }
}

/// The weather of a field since its season began, asked for the first time it is looked at.
fn weather_of<'a>(st: &'a mut State, f: &Field, today: i64) -> &'a weather::Asked {
    let from = f.sowing.filter(|s| *s <= today && *s > today - 700).unwrap_or(today - 90);
    let key = (f.key.clone(), from);
    let at = st.weather.iter().position(|w| w.key == key).unwrap_or_else(|| {
        // The last few fields looked at are remembered.
        if st.weather.len() >= 40 {
            st.weather.remove(0);
        }
        let middle = [(f.bbox[0] + f.bbox[2]) / 2.0, (f.bbox[1] + f.bbox[3]) / 2.0];
        st.weather.push(weather::ask(key.0, middle, from, today));
        st.weather.len() - 1
    });
    &st.weather[at]
}

fn read_season(app: &mut RustGisApp, f: &Field) {
    let (a, b) = season(f, crate::plan::today());
    let back = if app.ui.crops.kept.last_year { 365 } else { 0 };
    // A year before too, when compared: the days between are not read.
    if back > 0 && b - a < 300 {
        app.ui.crops.job.tasks.retain(|t| t.key != f.key);
        start(app, std::slice::from_ref(f), (a - back, b), None);
        if let Some(t) = app.ui.crops.job.tasks.iter_mut().find(|t| t.key == f.key) {
            (t.from, t.to) = (a, b);
        }
    } else {
        start(app, std::slice::from_ref(f), (a - back, b), None);
    }
}

/// The dates of `found` over a field, as reads: of each date, the image that holds the field's middle.
fn reads_of(found: &[Scene], cells: &Cells) -> Vec<Read> {
    let b = cells.bbox;
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let mut out: Vec<Read> = Vec::new();
    for s in found {
        let holds = s.footprints.iter().position(|f| inside(std::slice::from_ref(f), c[0], c[1]));
        let k = match holds {
            Some(k) => s.owners.get(k).copied().unwrap_or(k),
            None if s.footprints.is_empty() => 0,
            None => continue,
        };
        let Some(item) = s.items.get(k) else { continue };
        let date: String = s.date.chars().take(10).collect();
        if !out.iter().any(|r| r.date == date) {
            out.push(Read { date, item: item.clone(), offset: s.offset, again: false });
        }
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

fn take(a: &Answer) -> Option<Result<Vec<u8>, String>> {
    a.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// Lands what came and asks for the next: called every frame.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    trace::poll(app, ctx);
    let st = &mut app.ui.crops;
    for w in st.weather.iter_mut().filter(|w| w.waiting()) {
        w.poll();
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    if let Some((key, s)) = st.soil.poll() {
        st.kept.soils.insert(key, s);
    }
    if st.soil.waiting() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let st = &mut app.ui.crops;
    if let Some(a) = &st.shown.waiting
        && let Some(r) = take(a)
    {
        st.shown.waiting = None;
        let task = st.fields.iter().find(|f| f.key == st.shown.key).and_then(|f| Cells::of(&f.rings));
        let offset = st.kept.readings.get(&st.shown.key).and_then(|d| d.get(&st.shown.date)).map_or(-0.1, |r| r.offset);
        if let Some(cells) = task {
            match r.and_then(|b| Picture::read(&b, cells.bbox, offset)) {
                Ok(p) => st.shown.picture = Some(Arc::new(p)),
                Err(e) => st.shown.failed = Some(e),
            }
        }
    }
    if st.shown.waiting.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    if st.job.tasks.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
    let mut wrong: Option<String> = None;
    // The searches.
    for s in &mut st.job.searches {
        s.waiting.retain(|a| {
            let Some(r) = take(a) else { return true };
            match r.and_then(|b| scenes(crate::rslab::Dataset::Sentinel2, &b)) {
                Ok(found) => s.found.extend(found),
                Err(e) => wrong = Some(e),
            }
            false
        });
    }
    let (done, left) = std::mem::take(&mut st.job.searches).into_iter().partition(|s: &Search| s.waiting.is_empty());
    st.job.searches = left;
    for s in done {
        for t in st.job.tasks.iter_mut().filter(|t| s.tasks.contains(&t.key)) {
            let known = st.kept.readings.get(&t.key);
            let mut reads = reads_of(&s.found, &t.cells);
            if t.enough.is_none() {
                // A season, and the same days the year before.
                reads.retain(|r| {
                    day_of(&r.date).is_some_and(|d| (d >= t.from && d <= t.to) || (d + 365 >= t.from && d + 365 <= t.to))
                        && known.is_none_or(|k| !k.contains_key(&r.date))
                });
                while reads.len() > MOST_DATES {
                    // Every other of the oldest half goes.
                    let half = reads.len() / 2;
                    let mut k = 0;
                    reads.retain(|_| {
                        k += 1;
                        k <= half || k % 2 == 0
                    });
                }
            } else {
                reads.truncate(CHECK_MOST);
            }
            (t.queue, t.ready) = (reads.into(), true);
        }
    }
    // The images.
    let mut k = 0;
    while k < st.job.running.len() {
        let Some(r) = take(&st.job.running[k].2) else {
            k += 1;
            continue;
        };
        let (key, mut read, _) = st.job.running.remove(k);
        let Some(t) = st.job.tasks.iter_mut().find(|t| t.key == key) else { continue };
        t.running -= 1;
        match r.and_then(|b| Picture::read(&b, t.cells.bbox, read.offset)) {
            Ok(p) => {
                t.read += 1;
                let figures = p.figures(&t.cells, &read.item);
                st.kept.readings.entry(key).or_default().insert(read.date, figures);
            }
            Err(_) if !read.again => {
                read.again = true;
                t.queue.push_front(read);
            }
            Err(e) => wrong = Some(e),
        }
    }
    // The next ones, field after field.
    for t in &mut st.job.tasks {
        while st.job.running.len() < AT_ONCE {
            if let Some(n) = t.enough {
                // One at a time, until enough of the last dates are clear.
                if t.running > 0 {
                    break;
                }
                let known = st.kept.readings.get(&t.key);
                while t.queue.front().is_some_and(|r| known.is_some_and(|k| k.contains_key(&r.date))) {
                    t.queue.pop_front();
                }
                let next = t.queue.front().map(|r| r.date.clone()).unwrap_or_default();
                let clear = known.into_iter().flatten().filter(|(d, r)| **d > next && r.value(0).is_some()).count();
                if clear >= n {
                    t.queue.clear();
                }
            }
            let Some(r) = t.queue.pop_front() else { break };
            let a = fetch(&image_url(&t.cells, &r.item));
            st.job.running.push((t.key.clone(), r, a));
            t.running += 1;
        }
    }
    st.job.tasks.retain(|t| !t.done());
    if let Some(e) = wrong {
        st.said = Some((false, fmt("Some images could not be read: {error}", &[("error", &e)])));
    }
    if st.job.tasks.is_empty() {
        let n = st.job.all;
        st.job = Job::default();
        if st.said.is_none() {
            let one = st.fields.iter().find(|f| Some(&f.key) == st.picked.as_ref()).filter(|_| n == 1).map(|f| f.name.clone());
            let line = match one {
                Some(name) => fmt("{name} is up to date.", &[("name", &name)]),
                None => fmt("{n} fields are up to date.", &[("n", &n.to_string())]),
            };
            st.said = Some((true, line));
        }
    }
}

impl Task {
    /// Nothing more to do once its dates are read.
    fn done(&self) -> bool {
        self.ready && self.running == 0 && self.queue.is_empty()
    }
}

/// Asks for the picture of a field on a date, unless it is the one there.
fn want_picture(st: &mut State, f: &Field, date: &str) {
    if st.shown.key == f.key && st.shown.date == date {
        return;
    }
    let Some(r) = st.kept.readings.get(&f.key).and_then(|d| d.get(date)) else { return };
    let Some(cells) = Cells::of(&f.rings) else { return };
    let waiting = Some(fetch(&image_url(&cells, &r.item)));
    st.shown = Shown { key: f.key.clone(), date: date.to_string(), waiting, picture: None, failed: None };
}

// --------------------------------------------------------------------------- to the project

/// The picture shown as a raster layer on the map, cut to the field.
fn to_map(app: &mut RustGisApp, f: &Field) {
    use rustgis_engine::data::raster::{ColorHint, Crs, GeoTransform, Raster, geotiff};
    let st = &app.ui.crops;
    let (Some(p), i) = (st.shown.picture.clone(), st.kept.index) else { return };
    let x = &INDICES[i];
    let (b, (w, h)) = (p.bbox, p.size);
    let (dx, dy) = ((b[2] - b[0]) / w as f64, (b[3] - b[1]) / h as f64);
    let mut data = Vec::with_capacity(w * h);
    for r in 0..h {
        for c in 0..w {
            let at = [b[0] + (c as f64 + 0.5) * dx, b[3] - (r as f64 + 0.5) * dy];
            let v = inside(&f.rings, at[0], at[1]).then(|| p.at(i, at)).flatten();
            data.push(v.map_or(-9999.0, |v| v as f32));
        }
    }
    let name = crate::rslab::fresh(app, &format!("{} {} {}", x.name, f.name, st.shown.date));
    let place = GeoTransform { origin_x: b[0], origin_y: b[3], pixel_width: dx, pixel_height: -dy };
    let made = Raster::new(name.clone(), w as u32, h as u32, vec![data], place, Crs::LonLat, Some(-9999.0), ColorHint::Gray, "Float32")
        .and_then(|r| geotiff::write(&r, 0));
    let bytes = match made {
        Ok(b) => b,
        Err(e) => return app.ui.crops.said = Some((false, e.to_string())),
    };
    let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    if run(
        app,
        "layer.addDataBytes",
        json!({"fileName": format!("{}.tif", name.replace(['/', '\\'], "_")), "data": data, "name": name, "zoom": false}),
    ) {
        run(app, "raster.stretch", json!({"layer": name, "type": "custom", "min": x.range.0, "max": x.range.1}));
        // Under the outlines.
        run(app, "layer.moveDown", json!({"layer": name}));
        to_field(app, f);
    }
}

/// The map beside the tab, at the field.
fn to_field(app: &mut RustGisApp, f: &Field) {
    if app.ui.doc_tabs.active == Some(crate::doctabs::Doc::CropMonitor) {
        crate::doctabs::split(app, crate::doctabs::Doc::CropMonitor, false);
    }
    let b = f.bbox;
    let (x, y) = ((b[2] - b[0]) * 0.4, (b[3] - b[1]) * 0.4);
    run(app, "map.zoomToExtent", json!({"extent": [b[0] - x, b[1] - y, b[2] + x, b[3] + y]}));
}

/// A field's readings as a table: a row a date, a column an index.
fn table(kept: &Kept, f: &Field) -> (Vec<String>, Vec<Vec<String>>) {
    let mut heads = vec!["Date".to_string(), "Clear %".to_string()];
    heads.extend(INDICES.iter().map(|x| x.name.to_string()));
    let rows = kept.readings.get(&f.key).into_iter().flatten().filter(|(_, r)| r.clear >= 0.5).map(|(d, r)| {
        let mut row = vec![d.clone(), format!("{:.0}", r.clear * 100.0)];
        row.extend((0..INDICES.len()).map(|i| r.value(i).map_or_else(String::new, |v| format!("{v:.4}"))));
        row
    });
    (heads, rows.collect())
}
