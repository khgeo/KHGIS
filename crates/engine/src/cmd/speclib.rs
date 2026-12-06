//! KHGIS: the spectral signature library. A spectral signature is how bright a kind of surface
//! (water, forest, rice, soil, …) is in each band of an image: its reflectance, from blue to
//! shortwave infrared. The library keeps signatures by name with a colour, and an image is then
//! classified with them, with no training polygons: each pixel takes the class whose signature
//! its own spectrum is most like.
//!
//! It starts with starter signatures: typical surface reflectance of the land covers of
//! Cambodia's lowlands, a few values a band, written for the six broad bands that Sentinel-2,
//! Landsat 8–9 and RS Lab's downloads share (blue, green, red, near infrared, SWIR 1 and 2).
//! They are approximate and meant to be replaced: signatures saved from an image's own training
//! polygons, or from pixels read on it, fit that image and its season far better, and are kept
//! for the next image too.
//!
//! Bands are matched by what they measure, not by number: by the wavelength the file gives, else
//! by the band's name (`Red`, `B04`, `nir08`, `SWIR1`, …). Images stored as reflectance × 10,000
//! (Sentinel-2 L2A) are read as reflectance.
//!
//! On the desktop the saved signatures are a file in KHGIS's data folder; in the browser, which
//! has no folder, they last until the page closes (export them as CSV to keep them).

use std::sync::Mutex;

use rustgis_analysis::rasterops::{self, NODATA};
use rustgis_analysis::rslab;
use rustgis_data::raster::Raster;
use serde_json::{Value, json};

use super::imagery::{name, raster, raster_name};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Session};

const VERSION: u64 = 1;
/// The most signatures saved.
const MOST: usize = 200;
/// The fewest bands an image and a signature must share to be compared.
const FEWEST_BANDS: usize = 3;

/// The bands a signature can hold, by what they measure, in order of wavelength: the key, a
/// label and the range of central wavelengths (nm) taken as it.
pub(crate) const BANDS: [(&str, &str, f64, f64); 11] = [
    ("coastal", "Coastal", 400.0, 455.0),
    ("blue", "Blue", 455.0, 520.0),
    ("green", "Green", 520.0, 600.0),
    ("red", "Red", 620.0, 690.0),
    ("rededge1", "Red edge 1", 690.0, 720.0),
    ("rededge2", "Red edge 2", 720.0, 760.0),
    ("rededge3", "Red edge 3", 760.0, 800.0),
    ("nir", "NIR", 800.0, 900.0),
    ("swir1", "SWIR1", 1500.0, 1750.0),
    ("swir2", "SWIR2", 2000.0, 2400.0),
    ("tir", "Thermal", 8000.0, 14000.0),
];

/// The starter signatures: name, colour and reflectance in blue, green, red, NIR, SWIR1, SWIR2.
/// Typical values for Cambodia's lowlands, to begin with; replace them with the image's own.
const STARTERS: [(&str, &str, [f64; 6]); 10] = [
    ("Water", "#2b83ba", [0.060, 0.060, 0.040, 0.025, 0.012, 0.008]),
    ("Turbid water", "#7fb8d8", [0.080, 0.110, 0.120, 0.075, 0.030, 0.020]),
    ("Forest", "#1a7f3c", [0.025, 0.050, 0.028, 0.300, 0.140, 0.060]),
    ("Rice (green)", "#b5e24f", [0.040, 0.080, 0.050, 0.380, 0.200, 0.100]),
    ("Flooded paddy", "#59c3c3", [0.060, 0.080, 0.070, 0.120, 0.070, 0.040]),
    ("Shrub / grassland", "#9bd06b", [0.050, 0.080, 0.080, 0.280, 0.250, 0.150]),
    ("Bare soil", "#c2a079", [0.090, 0.130, 0.170, 0.240, 0.320, 0.260]),
    ("Built-up", "#d7191c", [0.120, 0.130, 0.140, 0.200, 0.220, 0.190]),
    ("Sand", "#f1dc8f", [0.180, 0.220, 0.260, 0.300, 0.350, 0.280]),
    ("Cloud", "#e8e8e8", [0.450, 0.450, 0.460, 0.500, 0.380, 0.280]),
];

pub fn commands() -> Vec<C> {
    vec![
        C::new("raster.signatureLibrary", "Spectral Signature Library", "Analyze › Image Classification", library)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r##"{"action"?: "list" (the default)|"save"|"delete"|"reset"|"export"|"import", "signatures"?: (save) [{"name", "color"?: "#rrggbb", "values": [n, …], "bands": [band names, as the image's]} …] or {"name": {"blue": n, "red": n, …}}, "layer"?: (save) raster: the bands' wavelengths and whether it is reflectance × 10,000, and with "training" and "classField" each training class's mean, "training"?: polygon layer, "classField"?: its class field, "points"?: (save) [[lon, lat], …] on layer: their mean saved as "name", "name"?: (save with points; delete) a signature's name, "source"?: (save) where it came from, "csv"?: (import) text, as export writes it} → the signatures (starter and saved: name, colour, source, starter, each band's reflectance), the bands and where the library is kept; export: "csv""##),
        // Runs here: one pass over the image.
        C::new("raster.classifyLibrary", "Classify with Signature Library", "Analyze › Image Classification", classify)
            .inputs(|input, p| super::Inputs::named(input.map(), [raster_name(p)?]))
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster (bands named or with wavelengths: Blue, Red, B04, nir08, …), "classes"?: [signature names] (default every one the image's bands fit), "method"?: "sam" (spectral angle, the default: brightness doesn't matter)|"minDistance" (nearest reflectance), "maxAngle"?: degrees (sam: pixels further from every signature are left unclassified; default 0, none), "maxDistance"?: reflectance (minDistance: the same), "name"?: output} → a class map named and coloured by the signatures, each class's pixels and percent, the bands used, and the scale the image was read at"#),
    ]
}

/// A signature: its name, colour (#rrggbb), where it came from, whether it is a starter, and its
/// reflectance in each band it has (by the keys of [`BANDS`], or a band's own name).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Signature {
    pub(crate) name: String,
    pub(crate) color: String,
    pub(crate) source: String,
    pub(crate) starter: bool,
    pub(crate) values: Vec<(String, f64)>,
}

impl Signature {
    fn value(&self, band: &str) -> Option<f64> {
        self.values.iter().find(|(k, _)| k == band).map(|(_, v)| *v)
    }

    fn to_json(&self) -> Value {
        let values: serde_json::Map<String, Value> = self.values.iter().map(|(k, v)| (k.clone(), json!(round(*v)))).collect();
        json!({"name": self.name, "color": self.color, "source": self.source, "starter": self.starter, "values": values})
    }
}

fn round(v: f64) -> f64 {
    (v * 1e5).round() / 1e5
}

fn starters() -> Vec<Signature> {
    let keys = ["blue", "green", "red", "nir", "swir1", "swir2"];
    STARTERS
        .iter()
        .map(|(n, c, v)| Signature {
            name: (*n).into(),
            color: (*c).into(),
            source: "Starter (typical values)".into(),
            starter: true,
            values: keys.iter().zip(v).map(|(k, v)| ((*k).to_string(), *v)).collect(),
        })
        .collect()
}

// ------------------------------------------------------------------------------ the bands

/// What a band measures (a key of [`BANDS`]), from its central wavelength in nanometres.
pub(crate) fn band_by_wavelength(nm: f64) -> Option<&'static str> {
    BANDS.iter().find(|b| nm >= b.2 && nm < b.3).map(|b| b.0)
}

/// What a band measures, from its name: the words (`Red`, `NIR`, `SWIR 1`, `red edge 2`) and
/// Sentinel-2's two-digit band codes (`B04`, `B8A`), and earth-search's asset names (`nir08`,
/// `swir16`). A bare `B4` or `SR_B4` names a different band in each Landsat, so it isn't guessed.
pub(crate) fn band_by_name(name: &str) -> Option<&'static str> {
    let n: String = name.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let n = n.strip_prefix("sr").filter(|r| !r.starts_with('b')).unwrap_or(&n).to_string();
    Some(match n.as_str() {
        "coastal" | "coastalaerosol" | "aerosol" | "b01" => "coastal",
        "blue" | "b" | "b02" => "blue",
        "green" | "g" | "b03" => "green",
        "red" | "r" | "b04" => "red",
        "rededge1" | "rededge" | "re1" | "b05" => "rededge1",
        "rededge2" | "re2" | "b06" => "rededge2",
        "rededge3" | "re3" | "b07" => "rededge3",
        "nir" | "nir08" | "nir1" | "nearinfrared" | "b08" | "b8a" | "nirnarrow" | "narrownir" => "nir",
        "swir1" | "swir16" | "swir" | "b11" | "shortwaveinfrared1" => "swir1",
        "swir2" | "swir22" | "b12" | "shortwaveinfrared2" => "swir2",
        "thermal" | "tir" | "lwir" | "lwir11" | "st" => "tir",
        _ => return None,
    })
}

/// Each band of `r`'s key: what it measures, by its wavelength or name, else its own name (as
/// a signature saved from a like image keeps it). A second band of the same kind (B08 and B8A,
/// both near infrared) keeps its own name.
pub(crate) fn band_keys(r: &Raster) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, b) in r.bands.iter().enumerate() {
        let known = b.wavelength.and_then(band_by_wavelength).or_else(|| band_by_name(&b.name));
        let own = if b.name.trim().is_empty() { format!("b{}", i + 1) } else { b.name.trim().to_string() };
        let key = match known {
            Some(k) if !out.iter().any(|o| o == k) => k.to_string(),
            _ => own,
        };
        out.push(key);
    }
    out
}

fn band_label(key: &str) -> String {
    BANDS.iter().find(|b| b.0 == key).map_or_else(|| key.to_string(), |b| b.1.to_string())
}

/// What `r`'s numbers are multiplied by to read as reflectance: 1/10,000 when its pixels are
/// mostly above 1.5 (reflectance × 10,000, as Sentinel-2 L2A stores it), else 1.
fn reflectance_scale(r: &Raster, bands: &[usize]) -> f64 {
    let mut seen: Vec<f32> = Vec::new();
    let n = r.width as usize * r.height as usize;
    let step = (n / 20_000).max(1);
    for b in bands {
        let Some(band) = r.bands.get(*b) else { continue };
        seen.extend(band.data.iter().step_by(step).copied().filter(|v| r.is_valid(*v)));
    }
    if seen.is_empty() {
        return 1.0;
    }
    let mid = seen.len() / 2;
    let (_, m, _) = seen.select_nth_unstable_by(mid, f32::total_cmp);
    if *m > 1.5 { 1e-4 } else { 1.0 }
}

// ---------------------------------------------------------------------------- the library

static IN_MEMORY: Mutex<Option<Value>> = Mutex::new(None);

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn file() -> Option<std::path::PathBuf> {
    rustgis_data::dirs::app_data_dir().map(|d| d.join("speclib").join("signatures.json"))
}

#[cfg(any(target_arch = "wasm32", test))]
fn file() -> Option<std::path::PathBuf> {
    None
}

fn kept_at() -> String {
    match file() {
        Some(p) => p.display().to_string(),
        None => "in this page only (the browser keeps no file): export them as CSV to keep them".into(),
    }
}

fn read_saved() -> Result<Vec<Signature>, String> {
    let v = match file() {
        #[cfg(not(target_arch = "wasm32"))]
        Some(p) => match std::fs::read(&p) {
            Ok(b) => {
                serde_json::from_slice::<Value>(&b).map_err(|e| format!("the signature library ({}) can't be read: {e}", p.display()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("the signature library ({}) can't be read: {e}", p.display())),
        },
        #[cfg(target_arch = "wasm32")]
        Some(_) => return Ok(Vec::new()),
        None => match IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(v) => v,
            None => return Ok(Vec::new()),
        },
    };
    let version = v["version"].as_u64().unwrap_or(0);
    if version > VERSION {
        return Err(format!("the signature library was saved by a newer KHGIS (version {version}); this one reads version {VERSION}"));
    }
    Ok(v["signatures"].as_array().into_iter().flatten().filter_map(|s| parse_one(s, false)).collect())
}

fn write_saved(sigs: &[Signature]) -> Result<(), String> {
    let v = json!({"version": VERSION, "signatures": sigs.iter().map(Signature::to_json).collect::<Vec<_>>()});
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = file() {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("the signature library's folder can't be made: {e}"))?;
        }
        let tmp = p.with_extension("json.part");
        std::fs::write(&tmp, v.to_string()).map_err(|e| format!("the signature library can't be saved: {e}"))?;
        return std::fs::rename(&tmp, &p).map_err(|e| format!("the signature library can't be saved: {e}"));
    }
    *IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
    Ok(())
}

/// A signature as JSON: {"name", "color"?, "source"?, "values": {"band": reflectance, …}}.
fn parse_one(s: &Value, starter: bool) -> Option<Signature> {
    let name: String = s["name"].as_str()?.trim().chars().take(60).collect();
    if name.is_empty() {
        return None;
    }
    let values: Vec<(String, f64)> = s["values"]
        .as_object()?
        .iter()
        .filter_map(|(k, v)| Some((k.trim().to_string(), v.as_f64().filter(|x| x.is_finite())?)))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    if values.is_empty() {
        return None;
    }
    Some(Signature {
        name,
        color: s["color"].as_str().filter(|c| hex(c)).unwrap_or("#888888").to_string(),
        source: s["source"].as_str().unwrap_or("").chars().take(120).collect(),
        starter,
        values,
    })
}

fn hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

/// Every signature: the saved ones, then the starters whose names none saved has.
pub(crate) fn all() -> Result<Vec<Signature>, String> {
    let mut out = read_saved()?;
    for s in starters() {
        if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&s.name)) {
            out.push(s);
        }
    }
    Ok(out)
}

/// Adds signatures, each replacing a saved one of its name.
fn keep(new: Vec<Signature>) -> Result<usize, String> {
    let mut saved = read_saved()?;
    let n = new.len();
    for s in new {
        saved.retain(|o| !o.name.eq_ignore_ascii_case(&s.name));
        saved.push(s);
    }
    if saved.len() > MOST {
        return Err(format!("the library keeps at most {MOST} signatures: delete some first"));
    }
    write_saved(&saved)?;
    Ok(n)
}

/// A colour for a new class: the starter's of its name, else one of a dozen in turn.
fn colour_for(name: &str, i: usize) -> String {
    const MORE: [&str; 12] = [
        "#e6194b", "#3cb44b", "#ffe119", "#4363d8", "#f58231", "#911eb4", "#46f0f0", "#f032e6", "#bcf60c", "#008080", "#9a6324", "#800000",
    ];
    let lower = name.to_ascii_lowercase();
    starters()
        .into_iter()
        .find(|s| s.name.eq_ignore_ascii_case(name) || lower.contains(&s.name.to_ascii_lowercase()))
        .map_or_else(|| MORE[i % MORE.len()].to_string(), |s| s.color)
}

fn library(s: &mut Session, p: &Value) -> CmdResult {
    let action = ps(p, "action").unwrap_or("list");
    let mut said: Option<String> = None;
    match action {
        "list" => {}
        "save" => {
            let source = ps(p, "source").map(str::to_string);
            let new = if ps(p, "training").is_some() {
                from_training(s, p, source)?
            } else if p.get("points").is_some() {
                vec![from_points(s, p, source)?]
            } else {
                given(s, p, source)?
            };
            let n = keep(new)?;
            said = Some(format!("{n} signature{} saved", if n == 1 { "" } else { "s" }));
        }
        "delete" => {
            let n = ps(p, "name").ok_or("name is required")?;
            let mut saved = read_saved()?;
            let before = saved.len();
            saved.retain(|o| !o.name.eq_ignore_ascii_case(n.trim()));
            if saved.len() == before {
                return Err(if starters().iter().any(|o| o.name.eq_ignore_ascii_case(n.trim())) {
                    format!("'{n}' is a starter signature: it can't be deleted, but one saved by its name takes its place")
                } else {
                    format!("no saved signature '{n}'")
                });
            }
            write_saved(&saved)?;
        }
        "reset" => write_saved(&[])?,
        "export" => return Ok(json!({"csv": to_csv(&all()?)})),
        "import" => {
            let text = ps(p, "csv").ok_or("csv is required")?;
            let n = keep(from_csv(text)?)?;
            said = Some(format!("{n} signature{} imported", if n == 1 { "" } else { "s" }));
        }
        o => return Err(format!("action is list, save, delete, reset, export or import, not '{o}'")),
    }
    let sigs = all()?;
    let mut keys: Vec<String> = BANDS.iter().map(|b| b.0.to_string()).filter(|k| sigs.iter().any(|s| s.value(k).is_some())).collect();
    for s in &sigs {
        for (k, _) in &s.values {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    let mut v = json!({
        "signatures": sigs.iter().map(Signature::to_json).collect::<Vec<_>>(),
        "bands": keys.iter().map(|k| json!({"key": k, "label": band_label(k)})).collect::<Vec<_>>(),
        "kept": kept_at(),
    });
    if let Some(m) = said {
        v["message"] = json!(m);
    }
    Ok(v)
}

/// Signatures given as values: {"name": {"band": v}} or [{"name", "color"?, "values", "bands"}],
/// a list's bands named as `layer`'s (when given) or by what they measure.
fn given(s: &Session, p: &Value, source: Option<String>) -> Result<Vec<Signature>, String> {
    let sigs = p.get("signatures").ok_or("signatures, training or points is required")?;
    let layer = if ps(p, "layer").is_some() { Some(raster(s, p)?) } else { None };
    let mut out = Vec::new();
    let items: Vec<Value> = match sigs {
        Value::Object(m) => m.iter().map(|(k, v)| json!({"name": k, "values": v})).collect(),
        Value::Array(a) => a.clone(),
        _ => return Err("signatures is a list or an object".into()),
    };
    for (i, it) in items.iter().enumerate() {
        let name = it["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("each signature needs a name")?;
        let values: Vec<(String, f64)> = match &it["values"] {
            Value::Object(m) => m.iter().filter_map(|(k, v)| Some((key_of(k), v.as_f64()?))).collect(),
            Value::Array(a) => {
                let names: Vec<String> =
                    it["bands"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
                let keys: Vec<String> = match &layer {
                    Some(r) if names.is_empty() => band_keys(r),
                    _ => names.iter().map(|n| key_of(n)).collect(),
                };
                if keys.len() != a.len() {
                    return Err(format!("'{name}' has {} values for {} bands", a.len(), keys.len()));
                }
                let scale = layer.as_ref().map_or(1.0, |r| reflectance_scale(r, &(0..r.band_count()).collect::<Vec<_>>()));
                keys.into_iter().zip(a).filter_map(|(k, v)| Some((k, v.as_f64()? * scale))).collect()
            }
            _ => return Err(format!("'{name}' has no values")),
        };
        if values.is_empty() {
            return Err(format!("'{name}' has no values"));
        }
        let color = it["color"].as_str().filter(|c| hex(c)).map_or_else(|| colour_for(name, i), str::to_string);
        out.push(Signature {
            name: name.chars().take(60).collect(),
            color,
            source: source.clone().unwrap_or_default(),
            starter: false,
            values,
        });
    }
    Ok(out)
}

/// A band name as a key: what it measures when known, else itself.
fn key_of(name: &str) -> String {
    let n = name.trim();
    BANDS.iter().find(|b| b.0 == n).map(|b| b.0).or_else(|| band_by_name(n)).map_or_else(|| n.to_string(), str::to_string)
}

/// Each training class's mean spectrum, as reflectance.
fn from_training(s: &Session, p: &Value, source: Option<String>) -> Result<Vec<Signature>, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands: Vec<usize> = (0..r.band_count()).collect();
    let polygons = super::rslab::training_polygons(s, p)?;
    let samples = rslab::samples_from_polygons(&r, &bands, &polygons, 5_000)?;
    if samples.is_empty() {
        return Err("no pixel of the image is under the training polygons".into());
    }
    let keys = band_keys(&r);
    let scale = reflectance_scale(&r, &bands);
    let source = source.unwrap_or_else(|| format!("{} (training)", r.name));
    Ok(samples
        .iter()
        .enumerate()
        .filter(|(_, (_, px))| !px.is_empty())
        .map(|(i, (class, px))| Signature {
            name: class.trim().chars().take(60).collect(),
            color: colour_for(class, i),
            source: source.clone(),
            starter: false,
            values: keys.iter().enumerate().map(|(b, k)| (k.clone(), mean(px, b) * scale)).collect(),
        })
        .collect())
}

fn mean(px: &[Vec<f64>], b: usize) -> f64 {
    let v: Vec<f64> = px.iter().filter_map(|p| p.get(b).copied()).collect();
    if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
}

/// The mean of the pixels at the points given.
fn from_points(s: &Session, p: &Value, source: Option<String>) -> Result<Signature, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let name = ps(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or("name is required")?;
    let tr = r.transformer();
    let mut px: Vec<Vec<f64>> = Vec::new();
    for pt in p["points"].as_array().into_iter().flatten() {
        let (Some(lon), Some(lat)) = (pt[0].as_f64(), pt[1].as_f64()) else { continue };
        let Some(world) = tr.from_lonlat(rustgis_geom::Coord::new(lon, lat)) else { continue };
        let (c, row) = r.transform.to_pixel(world);
        let (c, row) = (c.floor(), row.floor());
        if c < 0.0 || row < 0.0 || c >= f64::from(r.width) || row >= f64::from(r.height) {
            continue;
        }
        let i = row as usize * r.width as usize + c as usize;
        let vals: Option<Vec<f64>> = r.bands.iter().map(|b| b.data.get(i).copied().filter(|v| r.is_valid(*v)).map(f64::from)).collect();
        if let Some(v) = vals {
            px.push(v);
        }
    }
    if px.is_empty() {
        return Err("no point is on a pixel of the image with a value in every band".into());
    }
    let scale = reflectance_scale(&r, &(0..r.band_count()).collect::<Vec<_>>());
    let keys = band_keys(&r);
    Ok(Signature {
        name: name.chars().take(60).collect(),
        color: ps(p, "color").filter(|c| hex(c)).map_or_else(|| colour_for(name, 0), str::to_string),
        source: source.unwrap_or_else(|| format!("{} ({} pixel{})", r.name, px.len(), if px.len() == 1 { "" } else { "s" })),
        starter: false,
        values: keys.iter().enumerate().map(|(b, k)| (k.clone(), mean(&px, b) * scale)).collect(),
    })
}

// --------------------------------------------------------------------------------- CSV

/// The library as CSV: name, color, source, then a column a band (reflectance).
pub(crate) fn to_csv(sigs: &[Signature]) -> String {
    let mut keys: Vec<String> = BANDS.iter().map(|b| b.0.to_string()).filter(|k| sigs.iter().any(|s| s.value(k).is_some())).collect();
    for s in sigs {
        for (k, _) in &s.values {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    let field = |t: &str| if t.contains([',', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() };
    let mut out = format!("name,color,source,{}\n", keys.iter().map(|k| field(k)).collect::<Vec<_>>().join(","));
    for s in sigs {
        let vals: Vec<String> = keys.iter().map(|k| s.value(k).map_or_else(String::new, |v| round(v).to_string())).collect();
        out.push_str(&format!("{},{},{},{}\n", field(&s.name), s.color, field(&s.source), vals.join(",")));
    }
    out
}

fn csv_row(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',' | ';' | '\t', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).collect()
}

/// Signatures from CSV: a header naming the columns (name, optional color and source, then the
/// bands), a row a signature. Values above 1.5 are read as reflectance × 10,000.
pub(crate) fn from_csv(text: &str) -> Result<Vec<Signature>, String> {
    let mut lines = text.lines().map(|l| l.trim_start_matches('\u{feff}')).filter(|l| !l.trim().is_empty());
    let head = csv_row(lines.next().ok_or("the CSV is empty")?);
    let col = |n: &str| head.iter().position(|h| h.eq_ignore_ascii_case(n));
    let name_at = col("name").or_else(|| col("class")).ok_or("the CSV has no name column")?;
    let (color_at, source_at) = (col("color").or_else(|| col("colour")), col("source"));
    let bands: Vec<(usize, String)> = head
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != name_at && Some(*i) != color_at && Some(*i) != source_at)
        .map(|(i, h)| (i, key_of(h)))
        .collect();
    if bands.len() < FEWEST_BANDS {
        return Err(format!("the CSV has {} band columns; signatures need at least {FEWEST_BANDS}", bands.len()));
    }
    let mut out = Vec::new();
    for (row, line) in lines.enumerate() {
        let f = csv_row(line);
        let name = f.get(name_at).map(|s| s.trim()).filter(|s| !s.is_empty()).ok_or_else(|| format!("row {} has no name", row + 2))?;
        let mut values: Vec<(String, f64)> =
            bands.iter().filter_map(|(i, k)| Some((k.clone(), f.get(*i)?.parse::<f64>().ok().filter(|v| v.is_finite())?))).collect();
        if values.iter().any(|(_, v)| *v > 1.5) {
            values.iter_mut().for_each(|(_, v)| *v *= 1e-4);
        }
        if values.len() < FEWEST_BANDS {
            return Err(format!("'{name}' has values in {} bands; at least {FEWEST_BANDS} are needed", values.len()));
        }
        let color = color_at.and_then(|i| f.get(i)).filter(|c| hex(c)).cloned().unwrap_or_else(|| colour_for(name, row));
        let source = source_at.and_then(|i| f.get(i)).cloned().unwrap_or_else(|| "Imported".into());
        out.push(Signature { name: name.chars().take(60).collect(), color, source, starter: false, values });
    }
    if out.is_empty() {
        return Err("the CSV has no signature rows".into());
    }
    Ok(out)
}

// ----------------------------------------------------------------------------- classifying

/// The spectral angle between two spectra, in degrees (0: the same shape, however bright).
pub(crate) fn angle(a: &[f64], b: &[f64]) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa <= 0.0 || bb <= 0.0 {
        return 90.0;
    }
    (ab / (aa.sqrt() * bb.sqrt())).clamp(-1.0, 1.0).acos().to_degrees()
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt()
}

fn classify(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let method = ps(p, "method").unwrap_or("sam");
    if !["sam", "minDistance"].contains(&method) {
        return Err(format!("method is sam or minDistance, not '{method}'"));
    }
    let wanted: Option<Vec<String>> =
        p.get("classes").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.as_str().map(|x| x.trim().to_lowercase())).collect());
    let keys = band_keys(&r);
    let mut sigs: Vec<Signature> = all()?;
    if let Some(w) = &wanted {
        let missing: Vec<&String> = w.iter().filter(|n| !sigs.iter().any(|s| s.name.to_lowercase() == **n)).collect();
        if !missing.is_empty() {
            return Err(format!("no signature named {}", missing.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", ")));
        }
        sigs.retain(|s| w.contains(&s.name.to_lowercase()));
    }
    // The bands every signature used has: those it is compared in.
    let fits = |s: &Signature| keys.iter().filter(|k| s.value(k).is_some()).count() >= FEWEST_BANDS;
    let skipped: Vec<String> = sigs.iter().filter(|s| !fits(s)).map(|s| s.name.clone()).collect();
    sigs.retain(fits);
    if sigs.len() < 2 {
        let names: Vec<String> = keys.iter().map(|k| band_label(k)).collect();
        return Err(format!(
            "fewer than 2 signatures share {FEWEST_BANDS} or more bands with {} (its bands read as {}): name its bands (Blue, Green, Red, NIR, SWIR1, SWIR2) or save signatures from it",
            r.name,
            names.join(", ")
        ));
    }
    let used: Vec<usize> = (0..keys.len()).filter(|b| sigs.iter().all(|s| s.value(&keys[*b]).is_some())).collect();
    if used.len() < FEWEST_BANDS {
        return Err(format!(
            "the signatures chosen share fewer than {FEWEST_BANDS} bands with {}: choose signatures from like images",
            r.name
        ));
    }
    let refs: Vec<Vec<f64>> = sigs.iter().map(|s| used.iter().map(|b| s.value(&keys[*b]).unwrap_or(0.0)).collect()).collect();
    let scale = reflectance_scale(&r, &used);
    let limit = match method {
        "sam" => super::f(p, "maxAngle").filter(|a| *a > 0.0),
        _ => super::f(p, "maxDistance").filter(|d| *d > 0.0),
    };
    let n = r.width as usize * r.height as usize;
    let mut counts = vec![0usize; sigs.len()];
    let mut unclassified = 0usize;
    let mut px = vec![0.0f64; used.len()];
    let data: Vec<f32> = (0..n)
        .map(|i| {
            for (k, b) in used.iter().enumerate() {
                let v = r.bands[*b].data.get(i).copied().unwrap_or(f32::NAN);
                if !r.is_valid(v) {
                    return NODATA;
                }
                px[k] = f64::from(v) * scale;
            }
            let score = |s: &Vec<f64>| if method == "sam" { angle(&px, s) } else { distance(&px, s) };
            let (best, d) = refs.iter().enumerate().map(|(c, s)| (c, score(s))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            if limit.is_some_and(|l| d > l) {
                unclassified += 1;
                return 0.0;
            }
            counts[best] += 1;
            (best + 1) as f32
        })
        .collect();
    let out = name(p, format!("{}_library", r.name))?;
    let mut res = rasterops::derive(&r, &out, vec![data])?;
    if let Some(b) = res.bands.get_mut(0) {
        b.classes = std::iter::once(if limit.is_some() { "Unclassified".to_string() } else { String::new() })
            .chain(sigs.iter().map(|s| s.name.clone()))
            .collect();
    }
    let mut v = super::imagery::add(s, res, true)?;
    let mut colors: serde_json::Map<String, Value> = sigs.iter().enumerate().map(|(i, s)| ((i + 1).to_string(), json!(s.color))).collect();
    if limit.is_some() {
        colors.insert("0".into(), json!("#000000"));
    }
    super::rslab::set_class_colors(s, &out, &colors)?;
    let total = (counts.iter().sum::<usize>() + unclassified).max(1) as f64;
    v["name"] = json!(out);
    v["method"] = json!(method);
    v["bands"] = json!(used.iter().map(|b| band_label(&keys[*b])).collect::<Vec<_>>());
    v["scale"] = json!(scale);
    v["classes"] = json!(
        sigs.iter()
            .zip(&counts)
            .enumerate()
            .map(|(i, (s, c))| json!({"value": i + 1, "class": s.name, "color": s.color, "pixels": c, "percent": (*c as f64 / total * 1000.0).round() / 10.0}))
            .collect::<Vec<_>>()
    );
    if limit.is_some() {
        v["unclassified"] = json!({"pixels": unclassified, "percent": (unclassified as f64 / total * 1000.0).round() / 10.0});
    }
    if !skipped.is_empty() {
        v["skipped"] = json!(skipped);
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_are_known_by_name_and_wavelength() {
        assert_eq!(band_by_name("Red"), Some("red"));
        assert_eq!(band_by_name("SWIR 1"), Some("swir1"));
        assert_eq!(band_by_name("B8A"), Some("nir"));
        assert_eq!(band_by_name("nir08"), Some("nir"));
        assert_eq!(band_by_name("B04"), Some("red"));
        // Each Landsat numbers its bands its own way.
        assert_eq!(band_by_name("SR_B4"), None);
        assert_eq!(band_by_name("B4"), None);
        assert_eq!(band_by_wavelength(665.0), Some("red"));
        assert_eq!(band_by_wavelength(1610.0), Some("swir1"));
        assert_eq!(band_by_wavelength(1000.0), None);
    }

    #[test]
    fn the_angle_ignores_brightness() {
        let veg = [0.03, 0.06, 0.03, 0.4, 0.2, 0.1];
        let darker: Vec<f64> = veg.iter().map(|v| v * 0.5).collect();
        assert!(angle(&veg, &darker) < 1e-6);
        let soil = [0.09, 0.13, 0.17, 0.24, 0.32, 0.26];
        assert!(angle(&veg, &soil) > 20.0, "{}", angle(&veg, &soil));
    }

    #[test]
    fn csv_goes_out_and_back() {
        let sigs = starters();
        let csv = to_csv(&sigs);
        assert!(csv.starts_with("name,color,source,blue,green,red,nir,swir1,swir2\n"), "{csv}");
        let back = from_csv(&csv).unwrap();
        assert_eq!(back.len(), sigs.len());
        assert_eq!(back[0].name, "Water");
        assert_eq!(back[0].value("nir"), Some(0.025));
        // Reflectance × 10,000, with band codes for headers.
        let s2 = from_csv("class,B02,B03,B04,B08\nPaddy,600,800,700,1200\n").unwrap();
        assert_eq!(s2[0].value("red"), Some(0.07));
        assert!(from_csv("name,blue\nA,0.1\n").is_err());
    }
}
