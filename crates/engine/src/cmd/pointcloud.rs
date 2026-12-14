//! Analyze › Point Clouds: drone, SLAM and mobile-mapping clouds brought into one place, their
//! points classified (by rules, or by a model trained on a classified area), and roads, curbs,
//! manholes, buildings, trees and poles extracted as map layers, with terrain and surface models
//! and a CityJSON city model for a digital twin (`rustgis-pointcloud`).
//!
//! `pc.process` runs in the background (`.raster` on its command, as the other background raster commands): its work grows with
//! the clouds, a tile at a time on every core, and Cancel stops it. Its results are written to a
//! folder of their own, made beside the work as it runs and put in place only when the run lands,
//! so a cancelled or abandoned run leaves nothing behind.

use std::path::{Path, PathBuf};

use rustgis_data::raster::{ColorHint, Crs, GeoTransform, Raster};
use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value as V};
use rustgis_geom::Coord;
use rustgis_pointcloud::extract::{Geom, Kind, Layer, Val};
use rustgis_pointcloud::grid::Grid;
use rustgis_pointcloud::pipeline::{Classifier, Options, Source};
use rustgis_pointcloud::{Sensor, class};
use serde_json::{Value, json};

use super::{b, f, ps, uint};
use crate::{CmdResult, CommandSpec as C, Session};

const FILES: crate::policy::Effects = crate::policy::Effects::NONE.with(crate::policy::Effect::Files);

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("pc.info", "Point Cloud Info", "Analyze › Point Clouds", info).view().roles(&[]).effects(FILES).params(
            r#"{"paths": [file] (LAS, LAZ, E57, PLY, XYZ, PTS, CSV, TXT)}"#,
        ),
        C::new("pc.sample", "Sample Street Clouds", "Analyze › Point Clouds", sample).view().roles(&[]).effects(FILES).params(
            r#"{"folder": folder (a drone and a mobile-mapping cloud of a made-up street are written there), "spacing"?: metres (the vehicle's point spacing; default 0.1)}"#,
        ),
        C::new("pc.process", "Point Cloud Studio", "Analyze › Point Clouds", |s, p| super::workflows::made_or_ran(s, p, "pc.process"))
            .raster("Point Cloud Studio", process_work)
            .roles(&[])
            .effects(FILES)
            .params(
                r#"{"sources": [file | {"path": file, "sensor"?: "drone"|"slam"|"mobile"|"terrestrial", "shift"?: [dx, dy, dz], "heading"?: degrees, "align"?: bool (fit onto the first source)}], "folder": folder (a new results folder is made in it), "classify"?: "rules"|"model"|"train"|"keep" (default rules), "model"?: file (a model to classify with), "train"?: [file] (classified clouds to train a model on), "saveModel"?: file, "trees"?: 1..500, "extract"?: ["buildings"|"roads"|"curbs"|"manholes"|"trees"|"poles"] (default all), "tile"?: metres (default 250), "margin"?: metres (default 25), "thin"?: metres (0 keeps every point), "denoise"?: bool, "groundCell"?: metres, "maxBuilding"?: metres (the widest building the ground filter sees through; default 40), "curb"?: [min, max] metres, "radius"?: metres, "rasterCell"?: metres (0: no terrain or surface models; default 0.5), "cityjson"?: bool, "writePoints"?: bool, "epsg"?: code (when the clouds don't say), "name"?: output, "ran"?: (internal)}"#,
            ),
    ]
}

/// `pc.info`: what each cloud's header says (reading no points).
fn info(_: &mut Session, p: &Value) -> CmdResult {
    let paths = strings(p, "paths")?;
    if paths.is_empty() {
        return Err("paths names one or more point cloud files".into());
    }
    let out: Vec<Value> = rustgis_pointcloud::pipeline::info(&paths)
        .into_iter()
        .zip(&paths)
        .map(|(r, path)| match r {
            Ok(i) => json!({"path": path, "format": i.format, "points": i.count, "bounds": i.bounds, "rgb": i.rgb, "epsg": i.epsg,
                            "wkt": i.wkt, "scans": i.scans.iter().map(|(n, c)| json!({"name": n, "points": c})).collect::<Vec<_>>()}),
            Err(e) => json!({"path": path, "error": e}),
        })
        .collect();
    Ok(json!({"files": out}))
}

/// `pc.sample`: writes a drone and a mobile-mapping cloud of a made-up street, to try the tools
/// on. Runs on the calling thread: the clouds are of a fixed, small size (some hundred thousand
/// points; a spacing finer than 5 cm is refused).
fn sample(_: &mut Session, p: &Value) -> CmdResult {
    let folder = ps(p, "folder").map(str::trim).filter(|s| !s.is_empty()).ok_or("folder is required")?;
    let spacing = match p.get("spacing") {
        None | Some(Value::Null) => 0.1,
        Some(_) => f(p, "spacing").filter(|v| (0.05..=2.0).contains(v)).ok_or("spacing is 0.05 to 2 metres")?,
    };
    if cfg!(target_arch = "wasm32") {
        return Err("writing sample clouds needs the desktop app".into());
    }
    let dir = Path::new(folder);
    std::fs::create_dir_all(dir).map_err(|e| format!("{folder}: {e}"))?;
    let crs = vec![rustgis_pointcloud::las::Vlr::for_epsg(rustgis_pointcloud::synth::EPSG, false)];
    let drone = rustgis_pointcloud::synth::street((spacing * 5.0).max(0.25), false, 1);
    let mobile = rustgis_pointcloud::synth::street(spacing, true, 2);
    let (dp, mp) = (dir.join("street-drone.laz"), dir.join("street-mobile.laz"));
    let dn = rustgis_pointcloud::las::write_file(&dp, &drone, &crs).map_err(|e| e.to_string())?;
    let mn = rustgis_pointcloud::las::write_file(&mp, &mobile, &crs).map_err(|e| e.to_string())?;
    Ok(json!({"paths": [dp.display().to_string(), mp.display().to_string()], "points": [dn, mn], "epsg": rustgis_pointcloud::synth::EPSG,
              "offset": rustgis_pointcloud::synth::MOBILE_OFFSET}))
}

fn strings(p: &Value, k: &str) -> Result<Vec<String>, String> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(a)) if a.len() <= 10_000 => {
            a.iter().map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("{k} is a list of file paths"))).collect()
        }
        _ => Err(format!("{k} is a list of file paths")),
    }
}

fn metres(p: &Value, k: &str, range: std::ops::RangeInclusive<f64>, default: f64) -> Result<f64, String> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(default),
        Some(_) => f(p, k).filter(|v| range.contains(v)).ok_or_else(|| format!("{k} is {} to {} metres", range.start(), range.end())),
    }
}

/// The run's settings from the command's parameters.
fn options(p: &Value) -> Result<(Options, PathBuf), String> {
    let mut o = Options::default();
    let list = match p.get("sources") {
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= 1000 => a.clone(),
        Some(Value::String(s)) => vec![Value::String(s.clone())],
        _ => return Err("sources names one or more point cloud files".into()),
    };
    for (k, v) in list.iter().enumerate() {
        let src = match v {
            Value::String(path) => Source { path: path.clone(), align: k > 0, ..Source::default() },
            Value::Object(_) => {
                let path = ps(v, "path").ok_or("each source has a path")?.to_string();
                let sensor = match ps(v, "sensor") {
                    None => Sensor::Drone,
                    Some(s) => Sensor::parse(s).ok_or_else(|| format!("sensor {s:?} is drone, slam, mobile or terrestrial"))?,
                };
                let shift = match v.get("shift") {
                    None | Some(Value::Null) => [0.0; 3],
                    Some(Value::Array(a)) if a.len() == 3 => {
                        let n: Vec<f64> = a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite() && x.abs() < 1e8).collect();
                        match n.as_slice() {
                            [x, y, z] => [*x, *y, *z],
                            _ => return Err("shift is [dx, dy, dz] in metres".into()),
                        }
                    }
                    _ => return Err("shift is [dx, dy, dz] in metres".into()),
                };
                let heading = match v.get("heading") {
                    None | Some(Value::Null) => 0.0,
                    Some(h) => h.as_f64().filter(|h| (-360.0..=360.0).contains(h)).ok_or("heading is -360 to 360 degrees")?,
                };
                let align = b(v, "align").unwrap_or(k > 0 && matches!(sensor, Sensor::Slam | Sensor::Mobile | Sensor::Terrestrial));
                Source { path, sensor, shift, heading, align }
            }
            _ => return Err("each source is a file path or {\"path\": …}".into()),
        };
        if src.path.trim().is_empty() {
            return Err("a source has no path".into());
        }
        if !rustgis_pointcloud::io::is_cloud_name(&src.path) {
            return Err(format!("{}: not a point cloud KHGIS reads (LAS, LAZ, E57, PLY, XYZ, PTS, CSV, TXT)", src.path));
        }
        o.sources.push(src);
    }
    let folder =
        ps(p, "folder").map(str::trim).filter(|s| !s.is_empty()).ok_or("folder is required: the results go in a new folder there")?;
    o.tile = metres(p, "tile", 20.0..=5000.0, o.tile)?;
    o.margin = metres(p, "margin", 0.0..=1000.0, o.margin)?;
    o.thin = metres(p, "thin", 0.0..=10.0, 0.0)?;
    o.denoise = b(p, "denoise").unwrap_or(true);
    o.ground.cell = metres(p, "groundCell", 0.1..=10.0, o.ground.cell)?;
    o.ground.max_window = metres(p, "maxBuilding", 2.0..=2000.0, o.ground.max_window)?;
    o.radius = metres(p, "radius", 0.1..=10.0, o.radius)?;
    o.raster_cell = metres(p, "rasterCell", 0.0..=100.0, o.raster_cell)?;
    o.cityjson = b(p, "cityjson").unwrap_or(true);
    o.write_points = b(p, "writePoints").unwrap_or(true);
    if let Some(c) = p.get("curb").filter(|v| !v.is_null()) {
        let n: Vec<f64> = c.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        match n.as_slice() {
            [a, b] if 0.01 <= *a && a < b && *b <= 1.0 => {
                o.rules.curb_min = *a;
                o.rules.curb_max = *b;
            }
            _ => return Err("curb is [least, greatest] step in metres, between 0.01 and 1".into()),
        }
    }
    o.epsg = match p.get("epsg") {
        None | Some(Value::Null) => None,
        Some(_) => Some(
            uint(p, "epsg")
                .and_then(|e| u16::try_from(e).ok())
                .filter(|e| Crs::from_epsg(u32::from(*e)).is_some())
                .ok_or("epsg is an EPSG code KHGIS knows")?,
        ),
    };
    if let Some(list) = p.get("extract").filter(|v| !v.is_null()) {
        let names = list.as_array().ok_or("extract is a list: buildings, roads, curbs, manholes, trees, poles")?;
        let e = &mut o.extract;
        (e.buildings, e.roads, e.curbs, e.manholes, e.trees, e.poles) = (false, false, false, false, false, false);
        for n in names {
            match n.as_str().unwrap_or_default() {
                "buildings" => e.buildings = true,
                "roads" => e.roads = true,
                "curbs" => e.curbs = true,
                "manholes" => e.manholes = true,
                "trees" => e.trees = true,
                "poles" => e.poles = true,
                other => return Err(format!("extract {other:?}: buildings, roads, curbs, manholes, trees or poles")),
            }
        }
    }
    o.classifier = match ps(p, "classify").unwrap_or(if p.get("train").is_some_and(|v| !v.is_null()) {
        "train"
    } else if ps(p, "model").is_some() {
        "model"
    } else {
        "rules"
    }) {
        "rules" => Classifier::Rules,
        "keep" => Classifier::Keep,
        "model" => Classifier::Model { path: ps(p, "model").ok_or("classify by model needs model: the model's file")?.to_string() },
        "train" => {
            let from = strings(p, "train")?;
            if from.is_empty() {
                return Err("classify by training needs train: one or more classified clouds".into());
            }
            let mut params = rustgis_pointcloud::forest::TrainParams::default();
            if p.get("trees").is_some_and(|v| !v.is_null()) {
                params.trees = uint(p, "trees").filter(|n| (1..=500).contains(n)).ok_or("trees is 1 to 500")? as usize;
            }
            Classifier::Train { from, save: ps(p, "saveModel").map(str::to_string), params }
        }
        other => return Err(format!("classify {other:?} is rules, model, train or keep")),
    };
    o.suit_sensors();
    Ok((o, PathBuf::from(folder)))
}

/// A results folder name not yet taken in `folder`.
fn results_folder(folder: &Path) -> PathBuf {
    let base = "Point cloud results";
    let mut k = 1;
    loop {
        let name = if k == 1 { base.to_string() } else { format!("{base} {k}") };
        let p = folder.join(&name);
        if !p.exists() || k > 9999 {
            return p;
        }
        k += 1;
    }
}

/// The folder the work writes in, removed unless the run lands ([`Staging::commit`]).
struct Staging {
    dir: PathBuf,
    /// The folder it is put in, and whether the run made that.
    folder: PathBuf,
    made_folder: bool,
    done: bool,
}

impl Staging {
    fn commit(mut self, to: &Path) -> Result<(), String> {
        std::fs::rename(&self.dir, to).map_err(|e| format!("{}: {e}", to.display()))?;
        self.done = true;
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_dir_all(&self.dir);
            if self.made_folder {
                let _ = std::fs::remove_dir(&self.folder);
            }
        }
    }
}

/// The layer of features as a dataset in `crs`.
fn dataset(l: &Layer, crs: Option<Crs>) -> Dataset {
    let kind = match l.kind {
        Kind::Point => GeometryType::Point,
        Kind::Line => GeometryType::Polyline,
        Kind::Polygon => GeometryType::Polygon,
    };
    let mut fields: Vec<Field> = vec![Field::new("id", FieldType::Integer)];
    fields.extend(l.fields.iter().map(|n| Field::new(*n, FieldType::Double)));
    if l.kind == Kind::Point {
        fields.push(Field::new("z", FieldType::Double));
    }
    let mut ds = Dataset::new(l.name, kind, fields);
    for (k, feat) in l.features.iter().enumerate() {
        let geom = match &feat.geom {
            Geom::Point(p) => Geometry::Point(Coord::new(p[0], p[1])),
            Geom::Line(ps) => Geometry::Line(vec![ps.iter().map(|p| Coord::new(p[0], p[1])).collect()]),
            Geom::Polygon(rs) => Geometry::Polygon(vec![rs.iter().map(|r| r.iter().map(|p| Coord::new(p[0], p[1])).collect()).collect()]),
        };
        let mut attrs = vec![V::Int(k as i64 + 1)];
        attrs.extend(feat.attrs.iter().map(|a| match a {
            Val::Num(n) if n.is_finite() => V::Float((n * 1000.0).round() / 1000.0),
            Val::Num(_) => V::Null,
            Val::Text(t) => V::Text(t.clone()),
        }));
        if let Geom::Point(p) = &feat.geom {
            attrs.push(V::Float((p[2] * 1000.0).round() / 1000.0));
        }
        ds.push(Some(geom), attrs);
    }
    if let Some(c) = crs {
        ds.held_in = c;
        ds.crs = Some(c);
    }
    ds
}

/// A grid as a single-band raster, no value written as -9999.
fn raster(name: &str, g: &Grid, crs: Option<Crs>) -> Result<Raster, String> {
    let nodata = -9999.0f32;
    let band: Vec<f32> = g.v.iter().map(|v| if v.is_finite() { *v } else { nodata }).collect();
    let t = GeoTransform { origin_x: g.left, origin_y: g.top, pixel_width: g.cell, pixel_height: -g.cell };
    Raster::new(
        name,
        g.w as u32,
        g.h as u32,
        vec![band],
        t,
        crs.unwrap_or(Crs::LonLat),
        Some(f64::from(nodata)),
        ColorHint::Gray,
        "Float32",
    )
    .map_err(|e| e.to_string())
}

/// `pc.process`'s work: its parameters checked and its sources found now; the clouds read, the
/// results written in a staging folder on the run's thread.
pub(crate) fn process_work(_: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let (mut o, folder) = options(p)?;
    if cfg!(target_arch = "wasm32") {
        return Err("point cloud processing needs the desktop app: it reads and writes files".into());
    }
    for s in &o.sources {
        if !Path::new(&s.path).is_file() {
            return Err(format!("{}: no such file", s.path));
        }
    }
    let name = super::workflows::out_name(p, "DTM".into())?;
    let final_dir = results_folder(&folder);
    Ok(Box::new(move || {
        let made_folder = !folder.exists();
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = folder.join(format!(".khgis-pointcloud-{}-{run}", std::process::id()));
        let staging = Staging { dir: dir.clone(), folder: folder.clone(), made_folder, done: false };
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        o.out_dir = dir.display().to_string();
        let ctl = rustgis_pointcloud::Ctl::current();
        let r = rustgis_pointcloud::pipeline::run(&o, rustgis_data::threads::max(), &ctl).map_err(|e| e.to_string())?;
        ctl.check().map_err(|e| e.to_string())?;
        let crs = r.epsg.and_then(|e| Crs::from_epsg(u32::from(e))).or_else(|| r.wkt.as_deref().and_then(|w| Crs::parse(w).ok()));
        let mut notes = r.notes.clone();
        if crs.is_none() {
            notes.push("the results have no coordinate system: give the clouds' EPSG code (epsg) to place them on the map".into());
        }
        let in_final = |p: &str| p.replacen(&dir.display().to_string(), &final_dir.display().to_string(), 1);
        // The features, one GeoPackage table a layer.
        let mut datasets = Vec::new();
        if let Some(ex) = &r.extracted {
            for l in &ex.layers {
                let ds = dataset(l, crs);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let gpkg = dir.join("features.gpkg");
                    let target = rustgis_data::io::GpkgTable { mode: rustgis_data::io::GpkgMode::AddTable, name: Some(l.name.to_string()) };
                    rustgis_data::source::gpkg::write_table_in_at(&ds, &gpkg, crs.unwrap_or(Crs::LonLat), &target, r.surveyed)
                        .map_err(|e| format!("{}: {e}", gpkg.display()))?;
                }
                ctl.check().map_err(|e| e.to_string())?;
                datasets.push(ds);
            }
        }
        // The terrain, surface and height models.
        let mut rasters: Vec<(String, Raster, String)> = Vec::new();
        for (label, file, g) in [("DSM", "dsm.tif", &r.dsm), ("nDSM", "ndsm.tif", &r.ndsm), (name.as_str(), "dtm.tif", &r.dtm)] {
            let Some(g) = g else { continue };
            let ras = raster(label, g, crs)?;
            let bytes = rustgis_data::raster::geotiff::write_all(&ras).map_err(|e| e.to_string())?;
            let path = dir.join(file);
            std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            rasters.push((label.to_string(), ras, in_final(&path.display().to_string())));
            ctl.check().map_err(|e| e.to_string())?;
        }
        let summary = json!({
            "folder": final_dir.display().to_string(),
            "tiles": r.tiles,
            "pointsRead": r.points_read,
            "pointsKept": r.points_kept,
            "classes": r.counts.iter().map(|(c, n)| json!({"class": c, "name": class::name(*c), "points": n})).collect::<Vec<_>>(),
            "features": r.extracted.as_ref().map(|ex| ex.layers.iter().map(|l| json!({"layer": l.name, "count": l.features.len()})).collect::<Vec<_>>()),
            "fits": r.fits.iter().map(|(n, a, b, o, m)| json!({"source": n, "rmsBefore": a, "rmsAfter": b, "overlap": o, "moved": m})).collect::<Vec<_>>(),
            "trained": r.trained.as_ref().map(|(acc, path)| json!({"accuracy": acc, "model": path})),
            "files": r.files.iter().map(|f| in_final(f)).collect::<Vec<_>>(),
            "notes": notes,
        });
        let preview = r.preview.as_deref().map(in_final);
        let Some((main_name, main, main_path)) = rasters.pop() else {
            return Err("the run made no terrain model: give rasterCell above 0".into());
        };
        let layer = rustgis_map::RasterLayer::from_path(main, main_path);
        let then: super::workflows::Then = Box::new(move |s: &mut Session, answer: &mut Value| {
            if let Err(e) = staging.commit(&final_dir) {
                s.notify(format!("Point Cloud Studio: the results couldn't be put in place: {e}"), true);
                return;
            }
            for n in &notes {
                s.notify(format!("Point Cloud Studio: {n}"), false);
            }
            for (label, ras, path) in rasters {
                let _ = super::raster::add_raster(s, &label, rustgis_map::RasterLayer::from_path(ras, path));
            }
            for ds in datasets {
                if !ds.features.is_empty() {
                    super::layer::add_dataset(s, ds);
                }
            }
            if let Some(path) = preview {
                let _ = super::layer::add_data(s, &json!({"path": path, "name": "Classified points"}));
            }
            if let Some(o) = answer.as_object_mut() {
                o.insert("pointCloud".into(), summary);
            }
        });
        Ok(super::workflows::made_layer(main_name, layer, None, Some(then)))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_are_checked() {
        for bad in [
            json!({}),
            json!({"sources": [], "folder": "x"}),
            json!({"sources": ["a.las"]}),
            json!({"sources": ["a.doc"], "folder": "x"}),
            json!({"sources": [{"path": "a.las", "sensor": "car"}], "folder": "x"}),
            json!({"sources": ["a.las"], "folder": "x", "tile": 1}),
            json!({"sources": ["a.las"], "folder": "x", "classify": "model"}),
            json!({"sources": ["a.las"], "folder": "x", "classify": "train"}),
            json!({"sources": ["a.las"], "folder": "x", "extract": ["cars"]}),
            json!({"sources": ["a.las"], "folder": "x", "curb": [0.3, 0.1]}),
            json!({"sources": ["a.las"], "folder": "x", "epsg": 1}),
        ] {
            assert!(options(&bad).is_err(), "{bad}");
        }
        let (o, folder) = options(&json!({"sources": ["drone.laz", {"path": "walk.e57", "sensor": "slam", "shift": [10, 20, 0], "heading": 90}], "folder": "out", "extract": ["buildings", "trees"]})).unwrap();
        assert_eq!(folder, PathBuf::from("out"));
        assert!(o.sources[1].align && !o.sources[0].align);
        assert!(o.extract.buildings && o.extract.trees && !o.extract.roads);
        // A drone survey alone sees no curbs.
        let (o, _) = options(&json!({"sources": ["drone.laz"], "folder": "out"})).unwrap();
        assert!(!o.extract.curbs && !o.extract.manholes);
    }
}
