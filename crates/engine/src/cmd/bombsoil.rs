//! KHGIS: Bomb–Soil Dot Map, Sarath's QGIS plugin made native. Recreates the style of the March
//! 2021 graphic "Cambodia, soil fertility and American bombs dropped 1965-73": a regular grid of
//! area-proportional dots sized by the bomb tonnage that fell in each cell and coloured by the
//! cell's soil fertility (Low, Medium, High), with the fertility key, a nested-circle size key,
//! curved callouts, a locator inset and the sources in a ready print layout.
//!
//! As the plugin does: the bombs are binned on a grid in UTM zone 48N (9 km by default, the
//! original's density), each cell's fertility is the class covering most of it (here sampled on
//! a 5 × 5 grid of points in the cell, or the class at its centre), cells touching the coast or
//! border are kept when bombs fell in them, and a dot's area grows with its tonnage, the largest
//! 2.4 times the spacing across so neighbours overlap. Lin, E. (2022), AJPS 66(1): 222-37.
//!
//! Runs here (on the thread it is called on): its work is one pass over the bombing records and
//! one over the cells, it looks at Stop between records, and it refuses more than
//! [`MOST_RECORDS`] records.

use std::collections::{BTreeMap, HashMap};

use rustgis_data::raster::Crs;
use rustgis_data::{Dataset, Geometry, GeometryType};
use rustgis_geom::Coord;
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec as C, Session};

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("khgis.bombSoil", "Bomb–Soil Dot Map", "Cambodia › Maps", bomb_soil).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"bombs"?: point layer of bombing sites (default: the first whose name says bomb), "weight"?: the payload field (default: guessed, load_lbs first), "unit"?: "lbs" (default)|"kg"|"t"|"shortTons"|"count" (every record 1), "date"?: a date field (default: guessed; none: every record), "from"?: year (default 1965), "to"?: year (default 1973, as the original), "fertility"?: polygon layer of soil fertility (default: the first whose name says fertility or soil), "fertField"?: its class field (default: the one whose values read as Low, Medium and High), "boundary"?: polygon layer of the land (default: the built-in provinces of Cambodia), "spacing"?: km (1 to 100; default 9), "mode"?: "majority" (default: the class covering most of the cell)|"center", "minTonnes"?: number (cells with less are left out), "maxFactor"?: the largest dot across as a multiple of the spacing (default 2.4), "minFactor"?: the smallest (default 0.16), "legend"?: [values in thousand tonnes] (the size key's circles; default three nice ones), "layout"?: bool (default true: the print layout), "title"?, "kicker"?, "sizeTitle"?, "callouts"?: text, one per line as lon, lat, dx_mm, dy_mm | caption (\\n a new line; default the original's three), "source"?, "lang"?: "km"|"en"} → the cells by fertility, the tonnage, the heaviest cell and the layout"#),
    ]
}

/// The most bombing records it takes (the full 1965-75 dataset has 115,273 sites).
pub const MOST_RECORDS: usize = 5_000_000;

/// The plugin's palette: each class's fill and outline, the land, the water.
const PALETTE: &[(&str, &str, &str)] =
    &[("Low", "#c9c6bf", "#8f8c86"), ("Medium", "#8fd4a9", "#3f9e6f"), ("High", "#1d6b52", "#0e3f30"), ("No data", "#e9e8e4", "#b5b3ae")];
const LAND: &str = "#e3e2df";
const WATER: &str = "#b9d6cd";
const MUTED: &str = "#555555";
const TEXT: &str = "#1a1a1a";

const DEFAULT_TITLE: &str = "Cambodia, soil fertility and American bombs dropped 1965-73";
const DEFAULT_SIZE_TITLE: &str = "Estimated weight of\nbomb payloads in\narea, tonnes, '000";
const DEFAULT_CALLOUTS: &str = "103.95, 12.75, -42, 6 | Fertile farmland in lightly\\nbombed areas is now\\nthe most productive\n\
106.05, 11.55, 10, 3 | Many munitions that hit\\nsoft, fertile soil\\nfailed to explode\n\
104.25, 10.75, 14, 24 | On hard, stony ground\\nmost bombs detonated";
const SOURCE_NOTE: &str = "Sources: US Air Force bombing database (Yale Center for Earth Observation, via Open Development Cambodia, CC-BY-3.0-IGO); Forestry Administration soil fertility map 2003 (Save Cambodia's Wildlife Atlas, via ODC, CC-BY-4.0); E. Lin, AJPS 2022; Geology of Cambodia 2006 (water); KHGIS";

/// A raw fertility value read as Low, Medium or High (or No data), as the plugin reads it.
pub fn classify_fertility(v: &str) -> &'static str {
    let s = v.trim().to_lowercase();
    match s.as_str() {
        "" | "null" | "none" | "nan" => return "No data",
        "1" | "1.0" | "l" => return "Low",
        "2" | "2.0" | "m" => return "Medium",
        "3" | "3.0" | "h" => return "High",
        _ => {}
    }
    if s.contains("high") || s.contains("ខ្ពស់") || s.contains("good") || s.contains("rich") {
        "High"
    } else if s.contains("med") || s.contains("moder") || s.contains("mid") || s.contains("មធ្យម") || s.contains("fair") {
        "Medium"
    } else if s.contains("low") || s.contains("poor") || s.contains("ទាប") {
        "Low"
    } else {
        "No data"
    }
}

/// The year in a date, as the plugin reads one: 19700415, 1970, 1970-04-15, 4/15/1970, 4/15/70.
pub fn parse_year(v: &str) -> Option<i32> {
    let s = v.trim();
    let s = s.split('.').next().unwrap_or(s);
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) || s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()) {
        return s.get(..4)?.parse().ok();
    }
    let b = s.as_bytes();
    for i in 0..b.len().saturating_sub(3) {
        let w = s.get(i..i + 4)?;
        let before = i == 0 || !b.get(i - 1).is_some_and(u8::is_ascii_digit);
        let after = !b.get(i + 4).is_some_and(u8::is_ascii_digit);
        if before && after && w.bytes().all(|c| c.is_ascii_digit()) {
            let y: i32 = w.parse().ok()?;
            if (1950..=2029).contains(&y) {
                return Some(y);
            }
        }
    }
    let parts: Vec<&str> = s.split(['/', '-']).collect();
    if let [_, _, yy] = parts.as_slice()
        && yy.len() == 2
    {
        return yy.parse::<i32>().ok().map(|y| 1900 + y);
    }
    None
}

/// Three nested circles' values like the original's (50 / 25 / 1).
pub fn nice_legend_values(max: f64) -> Vec<f64> {
    if max <= 0.0 || !max.is_finite() {
        return vec![1.0];
    }
    let exp = 10f64.powf(max.log10().floor());
    let mut top = exp;
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * exp <= max {
            top = m * exp;
        }
    }
    let low = top / 50.0;
    let lexp = 10f64.powf(low.log10().floor());
    let low = (low / lexp).round() * lexp;
    let mut out: Vec<f64> = Vec::new();
    for v in [top, top / 2.0, low] {
        let v = format!("{v:.3e}").parse::<f64>().unwrap_or(v);
        if v > 0.0 && !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// A dot's diameter for `value` of `max`: area-proportional between `min` and `max_size`.
pub fn dot_size(value: f64, max: f64, min: f64, max_size: f64) -> f64 {
    if max <= 0.0 {
        return min;
    }
    min + (max_size - min) * (value.clamp(0.0, max) / max).sqrt()
}

/// The callouts: lon, lat, dx_mm, dy_mm | caption, one a line (# lines left out).
pub fn parse_callouts(text: &str) -> Vec<(f64, f64, f64, f64, String)> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((coords, caption)) = line.split_once('|') else { continue };
        let n: Vec<Option<f64>> = coords.split(',').map(|p| p.trim().parse::<f64>().ok()).collect();
        let (Some(Some(lon)), Some(Some(lat))) = (n.first(), n.get(1)) else { continue };
        let dx = n.get(2).copied().flatten().unwrap_or(-30.0);
        let dy = n.get(3).copied().flatten().unwrap_or(15.0);
        out.push((*lon, *lat, dx, dy, caption.trim().replace("\\n", "\n")));
    }
    out
}

fn unit_factor(unit: &str) -> Result<Option<f64>, String> {
    Ok(Some(match unit {
        "lbs" | "pounds" => 0.000_453_592_37,
        "kg" | "kilograms" => 0.001,
        "t" | "tonnes" => 1.0,
        "shortTons" => 0.907_184_74,
        "count" => return Ok(None),
        other => return Err(format!("unit is lbs, kg, t, shortTons or count, not '{other}'")),
    }))
}

/// A field whose name best matches the hints (an exact name first, then one containing it).
fn guess_field(ds: &Dataset, hints: &[&str]) -> Option<String> {
    let mut best: Option<(i32, String)> = None;
    for f in &ds.fields {
        let n = f.name.to_lowercase();
        let mut score = 0;
        for (i, h) in hints.iter().enumerate() {
            let i = i as i32;
            if n == *h {
                score = score.max(100 - i);
            } else if n.contains(h) {
                score = score.max(50 - i);
            }
        }
        if score > 0 && best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, f.name.clone()));
        }
    }
    best.map(|b| b.1)
}

/// Polygons with their boxes, in UTM metres, and an index of them by grid cell.
struct Shapes {
    polys: Vec<(Vec<Vec<Coord>>, [f64; 4], &'static str)>,
    buckets: HashMap<(i64, i64), Vec<usize>>,
    size: f64,
}

impl Shapes {
    fn new(size: f64) -> Shapes {
        Shapes { polys: Vec::new(), buckets: HashMap::new(), size }
    }

    fn add(&mut self, g: &Geometry, class: &'static str) {
        let Geometry::Polygon(polys) = g else { return };
        for rings in polys {
            let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for c in rings.iter().flatten() {
                b = [b[0].min(c.x), b[1].min(c.y), b[2].max(c.x), b[3].max(c.y)];
            }
            if b[0] > b[2] {
                continue;
            }
            let i = self.polys.len();
            self.polys.push((rings.clone(), b, class));
            let (c0, r0, c1, r1) = (self.at(b[0]), self.at(b[1]), self.at(b[2]), self.at(b[3]));
            // A huge polygon (a whole country) indexed over at most a few thousand cells.
            if (c1 - c0 + 1) * (r1 - r0 + 1) > 40_000 {
                self.buckets.entry((i64::MIN, i64::MIN)).or_default().push(i);
                continue;
            }
            for c in c0..=c1 {
                for r in r0..=r1 {
                    self.buckets.entry((c, r)).or_default().push(i);
                }
            }
        }
    }

    fn at(&self, v: f64) -> i64 {
        (v / self.size).floor() as i64
    }

    /// The class of the polygon holding `p`, if one does.
    fn class_at(&self, p: Coord) -> Option<&'static str> {
        let key = (self.at(p.x), self.at(p.y));
        let near = self.buckets.get(&key).into_iter().flatten();
        let big = self.buckets.get(&(i64::MIN, i64::MIN)).into_iter().flatten();
        for &i in near.chain(big) {
            let Some((rings, b, class)) = self.polys.get(i) else { continue };
            if p.x < b[0] || p.x > b[2] || p.y < b[1] || p.y > b[3] {
                continue;
            }
            if rings.iter().fold(false, |inside, r| inside ^ rustgis_data::geometry::ring_contains(r, p)) {
                return Some(class);
            }
        }
        None
    }

    /// The class of the polygon nearest `p` by its box, of those near (none: No data).
    fn nearest(&self, p: Coord) -> &'static str {
        let mut best: Option<(f64, &'static str)> = None;
        for (_, b, class) in self.polys.iter().filter(|x| x.2 != "No data") {
            let dx = (b[0] - p.x).max(0.0).max(p.x - b[2]);
            let dy = (b[1] - p.y).max(0.0).max(p.y - b[3]);
            let d = dx.hypot(dy);
            if best.is_none_or(|x| d < x.0) {
                best = Some((d, class));
            }
        }
        best.map_or("No data", |b| b.1)
    }
}

/// A layer by name, or the first of a geometry whose name holds one of the words.
fn find_layer(s: &Session, p: &Value, key: &str, g: GeometryType, words: &[&str]) -> Result<Option<u32>, String> {
    if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
        return Ok(Some(s.layer_id(&json!({"layer": v}))?));
    }
    Ok(s.map()
        .layers
        .iter()
        .filter(|l| !l.is_raster() && l.has_geometry(g))
        .find(|l| {
            let n = l.name.to_lowercase();
            words.iter().any(|w| n.contains(w))
        })
        .map(|l| l.id))
}

/// `khgis.bombSoil`.
fn bomb_soil(s: &mut Session, p: &Value) -> CmdResult {
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let bombs = find_layer(s, p, "bombs", GeometryType::Point, &["bomb", "បំផ្ទុះ", "sortie", "thor"])?
        .ok_or("load the US bombing sites first (Bomb–Soil Dot Map › Download Data, or name a point layer as bombs)")?;
    let fert_id = find_layer(s, p, "fertility", GeometryType::Polygon, &["fertil", "soil", "ដី"])?
        .ok_or("load the soil fertility map first (Bomb–Soil Dot Map › Download Data, or name a polygon layer as fertility)")?;
    let spacing_km = match super::f(p, "spacing") {
        None => 9.0,
        Some(v) if (1.0..=100.0).contains(&v) => v,
        Some(_) => return Err("spacing is 1 to 100 km".into()),
    };
    let spacing = spacing_km * 1000.0;
    let unit = p.get("unit").and_then(Value::as_str);
    let (from, to) = (super::f(p, "from").map_or(1965, |v| v as i32), super::f(p, "to").map_or(1973, |v| v as i32));
    let majority = p.get("mode").and_then(Value::as_str).unwrap_or("majority") != "center";
    let min_t = super::f(p, "minTonnes").unwrap_or(0.0).max(0.0);
    let max_factor = super::f(p, "maxFactor").unwrap_or(2.4).clamp(0.1, 10.0);
    let min_factor = super::f(p, "minFactor").unwrap_or(0.16).clamp(0.0, max_factor);
    let utm = Crs::from_epsg(32648).ok_or("UTM zone 48N isn't known here")?;

    // ---- the land and the fertility, in UTM ------------------------------------------------
    let mut land = Shapes::new(spacing * 4.0);
    match find_layer(s, p, "boundary", GeometryType::Polygon, &[])? {
        Some(b) if p.get("boundary").is_some() => {
            let l = s.map().layer(b).ok_or("no such boundary layer")?;
            let to_utm = l.dataset.coord_crs().to(utm)?;
            for row in 0..l.dataset.features.len() {
                if let Some(g) = l.dataset.features.geometry(row) {
                    land.add(&to_utm.geometry(g), "land");
                }
            }
        }
        _ => {
            let (ds, _) = rustgis_data::io::read_geojson(crate::sample::CAMBODIA_PROVINCES, "Provinces").map_err(|e| e.to_string())?;
            let to_utm = ds.coord_crs().to(utm)?;
            for row in 0..ds.features.len() {
                if let Some(g) = ds.features.geometry(row) {
                    land.add(&to_utm.geometry(g), "land");
                }
            }
        }
    }
    if land.polys.is_empty() {
        return Err("the land has no polygons".into());
    }
    let mut ext = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (_, b, _) in &land.polys {
        ext = [ext[0].min(b[0]), ext[1].min(b[1]), ext[2].max(b[2]), ext[3].max(b[3])];
    }
    let fl = s.map().layer(fert_id).ok_or("no such fertility layer")?;
    let fert_name = fl.name.clone();
    let fert_field = match p.get("fertField").and_then(Value::as_str) {
        Some(f) => {
            fl.dataset.fields.iter().position(|x| x.name.eq_ignore_ascii_case(f)).ok_or_else(|| format!("no field {f} on {fert_name}"))?
        }
        None => best_fertility_field(&fl.dataset)
            .ok_or_else(|| format!("no field of {fert_name} reads as Low, Medium and High: name it as fertField"))?,
    };
    let fert_field_name = fl.dataset.fields.get(fert_field).map(|f| f.name.clone()).unwrap_or_default();
    let mut fert = Shapes::new(spacing);
    {
        let to_utm = fl.dataset.coord_crs().to(utm)?;
        for row in 0..fl.dataset.features.len() {
            let class = classify_fertility(&fl.dataset.features.value(row, fert_field).to_string());
            if let Some(g) = fl.dataset.features.geometry(row) {
                fert.add(&to_utm.geometry(g), class);
            }
        }
    }

    // ---- the bombs, binned -------------------------------------------------------------------
    let bl = s.map().layer(bombs).ok_or("no such bombing layer")?;
    let bds = &bl.dataset;
    if bds.features.len() > MOST_RECORDS {
        return Err(format!("{} has {} records: at most {MOST_RECORDS}", bl.name, bds.features.len()));
    }
    let field_of = |key: &str, hints: &[&str]| -> Result<Option<usize>, String> {
        let name = match p.get(key) {
            Some(Value::Null) => return Ok(None),
            Some(Value::String(n)) => Some(n.clone()),
            Some(_) => return Err(format!("{key} is a field's name, or null for none")),
            None => guess_field(bds, hints),
        };
        Ok(match name {
            Some(n) => Some(
                bds.fields.iter().position(|f| f.name.eq_ignore_ascii_case(&n)).ok_or_else(|| format!("no field {n} on {}", bl.name))?,
            ),
            None => None,
        })
    };
    let weight = field_of("weight", &["load_lbs", "lbs", "payload", "weight", "tonnage", "tons", "kg", "lb", "load"])?;
    let date = field_of("date", &["date", "msndate", "day", "time", "year"])?;
    let unit = unit.map(str::to_string).unwrap_or_else(|| {
        let n = weight.and_then(|i| bds.fields.get(i)).map(|f| f.name.to_lowercase()).unwrap_or_default();
        if n.contains("kg") || n.contains("kilo") {
            "kg".into()
        } else if n.contains("ton") {
            "shortTons".into()
        } else {
            "lbs".into()
        }
    });
    let factor = unit_factor(&unit)?;
    let to_utm = bds.coord_crs().to(utm)?;
    let (x0, y0) = ((ext[0] / spacing).floor() * spacing, (ext[1] / spacing).floor() * spacing);
    let ncols = ((ext[2] - x0) / spacing) as i64 + 1;
    let nrows = ((ext[3] - y0) / spacing) as i64 + 1;
    let mut tonnes: BTreeMap<(i64, i64), (f64, u32)> = BTreeMap::new();
    let (mut used, mut by_year, mut no_place, mut outside, mut zero) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut sum = 0.0;
    for row in 0..bds.features.len() {
        if row % 5000 == 0 && rustgis_analysis::control::stop_requested() {
            return Err("stopped".into());
        }
        if let Some(fi) = date {
            match parse_year(&bds.features.value(row, fi).to_string()) {
                Some(y) if (from..=to).contains(&y) => {}
                _ => {
                    by_year += 1;
                    continue;
                }
            }
        }
        let at = match bds.features.geometry(row) {
            Some(Geometry::Point(c)) => Some(*c),
            Some(Geometry::MultiPoint(v)) => v.first().copied(),
            _ => None,
        };
        let Some(pt) = at.and_then(|c| to_utm.point(c)) else {
            no_place += 1;
            continue;
        };
        let key = (((pt.x - x0) / spacing).floor() as i64, ((pt.y - y0) / spacing).floor() as i64);
        if !(0..ncols).contains(&key.0) || !(0..nrows).contains(&key.1) {
            outside += 1;
            continue;
        }
        let w = match factor {
            None => 1.0,
            Some(k) => {
                weight.map_or(1.0, |fi| bds.features.value(row, fi).as_f64().filter(|v| v.is_finite() && *v >= 0.0).map_or(0.0, |v| v * k))
            }
        };
        if w <= 0.0 {
            zero += 1;
        }
        let e = tonnes.entry(key).or_insert((0.0, 0));
        e.0 += w;
        e.1 += 1;
        sum += w;
        used += 1;
    }
    let bombs_name = bl.name.clone();
    if used == 0 {
        return Err(format!(
            "none of the {} bombing records could be placed: {by_year} outside {from}-{to}, {no_place} with no point, {outside} outside the land",
            bds.features.len()
        ));
    }
    let mut notes: Vec<String> = Vec::new();
    if sum <= 0.0 {
        notes.push("every payload value was 0 or unreadable, so a dot's size is the number of records in its cell".into());
        for v in tonnes.values_mut() {
            v.0 = f64::from(v.1);
        }
        sum = used as f64;
    }

    // ---- the cells -----------------------------------------------------------------------------
    let to_ll = utm.to(Crs::LonLat)?;
    let mut cells: Vec<(f64, u32, &'static str, Coord, i64, i64)> = Vec::new();
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (&(c, r), &(t, n)) in &tonnes {
        if t <= 0.0 || t < min_t {
            continue;
        }
        let centre = Coord::new(x0 + (c as f64 + 0.5) * spacing, y0 + (r as f64 + 0.5) * spacing);
        let samples: Vec<Coord> = (0..25)
            .map(|i| {
                Coord::new(
                    x0 + (c as f64 + (f64::from(i % 5) + 0.5) / 5.0) * spacing,
                    y0 + (r as f64 + (f64::from(i / 5) + 0.5) / 5.0) * spacing,
                )
            })
            .collect();
        // On the land, or touching it with bombs in it (the coast and the border).
        if land.class_at(centre).is_none() && !samples.iter().any(|q| land.class_at(*q).is_some()) {
            continue;
        }
        let class = if majority {
            let mut votes: BTreeMap<&'static str, usize> = BTreeMap::new();
            for q in &samples {
                if let Some(k) = fert.class_at(*q).filter(|k| *k != "No data") {
                    *votes.entry(k).or_default() += 1;
                }
            }
            votes.into_iter().max_by_key(|v| v.1).map(|v| v.0)
        } else {
            None
        };
        let class = class.or_else(|| fert.class_at(centre).filter(|k| *k != "No data")).unwrap_or_else(|| fert.nearest(centre));
        let Some(ll) = to_ll.point(centre) else { continue };
        *counts.entry(class).or_default() += 1;
        cells.push((t, n, class, ll, c, r));
    }
    if cells.is_empty() {
        return Err("no cell on the land had bombs: check the years, the date field and the layers' coordinate systems".into());
    }
    if counts.get("No data") == Some(&cells.len()) {
        return Err(format!(
            "every cell came out No data: {fert_name}'s field {fert_field_name} doesn't hold Low, Medium and High: name the right one as fertField"
        ));
    }
    // The large dots drawn first, so the small stay on top.
    cells.sort_by(|a, b| b.0.total_cmp(&a.0));
    let max_k = cells.first().map_or(0.0, |c| c.0 / 1000.0);
    let features: Vec<Value> = cells
        .iter()
        .enumerate()
        .map(|(i, (t, n, class, ll, c, r))| {
            json!({"type": "Feature", "properties": {"cell_id": i + 1, "col": c, "row": r, "fert": class, "tonnes": (t * 1000.0).round() / 1000.0, "tonnes_k": (t / 10.0).round() / 100.0, "n_sites": n},
                "geometry": {"type": "Point", "coordinates": [(ll.x * 1e6).round() / 1e6, (ll.y * 1e6).round() / 1e6]}})
        })
        .collect();
    let dots_name =
        if khmer { "ទម្ងន់គ្រាប់បែក × ជីជាតិដី" } else { "Bomb payload × soil fertility" };
    let land_name = if khmer { "ដីគោក" } else { "Land" };
    let water_name = if khmer { "ផ្ទៃទឹក" } else { "Water" };
    for n in [dots_name, land_name, water_name] {
        if s.map().layer_by_name(n).is_some() {
            let _ = s.run("layer.remove", &json!({"layer": n}));
        }
    }

    // ---- the layers, styled as the plugin styles them --------------------------------------------
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    s.run("layer.addDataText", &json!({"fileName": "bomb_soil_dots.geojson", "text": text, "name": dots_name}))?;
    // The land: the provinces in one colour, their lines the same, so it reads as one shape.
    s.run("layer.addDataText", &json!({"fileName": "land.geojson", "text": crate::sample::CAMBODIA_PROVINCES, "name": land_name}))?;
    s.run("layer.color", &json!({"layer": land_name, "color": LAND}))?;
    s.run("layer.outline", &json!({"layer": land_name, "color": LAND, "width": 0.85, "join": "round"}))?;
    // The water: Tonle Sap, the Mekong and the reservoirs, from the built-in geology's water.
    {
        if let Ok(v) = serde_json::from_str::<Value>(crate::sample::cambodia_geology()) {
            let water: Vec<Value> = v["features"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|f| f["properties"]["name"].as_str().is_some_and(|n| super::topo::geology_class(n).0 == 4))
                .cloned()
                .collect();
            if !water.is_empty() {
                let text = json!({"type": "FeatureCollection", "features": water}).to_string();
                s.run("layer.addDataText", &json!({"fileName": "water.geojson", "text": text, "name": water_name}))?;
                s.run("layer.color", &json!({"layer": water_name, "color": WATER}))?;
                s.run("layer.outline", &json!({"layer": water_name, "color": "#FFFFFF", "width": 0.42}))?;
            }
        }
    }
    s.run("layer.symbology", &json!({"layer": dots_name, "type": "unique", "field": "fert"}))?;
    for (class, fill, line) in PALETTE {
        if counts.contains_key(class) {
            let _ = s.run(
                "layer.classStyle",
                &json!({"layer": dots_name, "value": class, "color": fill, "outline": line, "outlineWidth": 0.71}),
            );
        }
    }
    let _ = s.run("layer.orderClasses", &json!({"layer": dots_name, "values": ["Low", "Medium", "High", "No data"]}));
    if counts.contains_key("No data") {
        let _ = s.run("layer.classVisible", &json!({"layer": dots_name, "value": "No data", "visible": false}));
    }
    let legend: Vec<f64> = match p.get("legend").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_f64).filter(|v| *v > 0.0 && v.is_finite()).collect(),
        None => nice_legend_values(max_k),
    };
    let max_val = legend.iter().copied().fold(max_k, f64::max).max(1e-9);
    // Area-proportional dots in map units, as the plugin's: sized in points at a reference scale,
    // so they grow and shrink with the map.
    let (min_m, max_m) = (spacing * min_factor, spacing * max_factor);
    let pt_at = |m: f64| m / REFERENCE_SCALE * 1000.0 * 72.0 / 25.4;
    s.run(
        "layer.sizeBy",
        &json!({"layer": dots_name, "field": "tonnes_k", "min": 0, "max": max_val, "minSize": pt_at(min_m), "maxSize": pt_at(max_m), "scaling": "area"}),
    )?;
    s.run("layer.referenceScale", &json!({"layer": dots_name, "scale": REFERENCE_SCALE}))?;
    // In the plugin's order: the dots over the water, over the land.
    let _ = s.run("layer.move", &json!({"layer": land_name, "to": 0}));
    let _ = s.run("layer.move", &json!({"layer": water_name, "to": 0}));
    let _ = s.run("layer.move", &json!({"layer": dots_name, "to": 0}));
    s.active_layer = s.map().layer_by_name(dots_name).map(|l| l.id);
    let _ = s.run("layer.zoomTo", &json!({"layer": land_name}));
    let heaviest = cells.first().map(|(t, n, _, ll, ..)| json!({"tonnesK": t / 1000.0, "lon": ll.x, "lat": ll.y, "records": n}));
    if outside > 0 {
        notes.push(format!("{outside} records lay outside the land's extent and were left out"));
    }
    if zero > 0 {
        notes.push(format!("{zero} records had no payload value"));
    }
    for n in &notes {
        s.notify(format!("Bomb–Soil Dot Map: {n}"), false);
    }
    let mut layout = Value::Null;
    if super::b(p, "layout").unwrap_or(true) {
        let ll_ext = rustgis_geom::Extent::new(
            to_ll.point(Coord::new(ext[0], ext[1])).map_or(102.3, |c| c.x),
            to_ll.point(Coord::new(ext[0], ext[1])).map_or(10.4, |c| c.y),
            to_ll.point(Coord::new(ext[2], ext[3])).map_or(107.7, |c| c.x),
            to_ll.point(Coord::new(ext[2], ext[3])).map_or(14.7, |c| c.y),
        );
        let page = Page {
            title: p.get("title").and_then(Value::as_str).unwrap_or(DEFAULT_TITLE).to_string(),
            kicker: p.get("kicker").and_then(Value::as_str).unwrap_or("").to_string(),
            size_title: p.get("sizeTitle").and_then(Value::as_str).unwrap_or(DEFAULT_SIZE_TITLE).replace("\\n", "\n"),
            callouts: parse_callouts(p.get("callouts").and_then(Value::as_str).unwrap_or(DEFAULT_CALLOUTS)),
            source: p.get("source").and_then(Value::as_str).unwrap_or(SOURCE_NOTE).to_string(),
            legend: legend.clone(),
            max_val,
            min_m,
            max_m,
            pad: spacing_km / 111.0,
        };
        layout = json!(build_layout(s, ll_ext, &page, dots_name)?);
    }
    Ok(json!({
        "layer": dots_name, "cells": cells.len(), "byClass": counts, "records": used, "outsideYears": by_year,
        "totalTonnes": sum.round(), "maxK": max_k, "legend": legend, "heaviest": heaviest, "unit": unit,
        "fertility": fert_name, "fertField": fert_field_name, "bombs": bombs_name, "layout": layout,
    }))
}

/// The scale the dots are sized for (1:N); the map scales them from it.
const REFERENCE_SCALE: f64 = 2_500_000.0;

/// The fertility field: the one whose values read most as Low, Medium and High (numeric codes
/// only when the field holds just 1 to 3).
fn best_fertility_field(ds: &Dataset) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    let n = ds.features.len().min(2000);
    for (fi, _) in ds.fields.iter().enumerate() {
        let vals: Vec<String> =
            (0..n).map(|r| ds.features.value(r, fi).to_string()).filter(|v| !v.trim().is_empty() && v != "NULL").collect();
        if vals.is_empty() {
            continue;
        }
        let numeric = vals.iter().all(|v| v.trim().parse::<f64>().is_ok());
        let mut distinct: Vec<&String> = vals.iter().collect();
        distinct.sort();
        distinct.dedup();
        if numeric && distinct.len() > 3 {
            continue;
        }
        let classes: Vec<&str> = vals.iter().map(|v| classify_fertility(v)).collect();
        let found = {
            let mut f: Vec<&&str> = classes.iter().filter(|c| **c != "No data").collect();
            f.sort();
            f.dedup();
            f.len()
        };
        let share = classes.iter().filter(|c| **c != "No data").count() as f64 / classes.len() as f64;
        let score = share + 0.1 * found as f64;
        if found > 0 && best.is_none_or(|b| score > b.0) {
            best = Some((score, fi));
        }
    }
    best.map(|b| b.1)
}

struct Page {
    title: String,
    kicker: String,
    size_title: String,
    callouts: Vec<(f64, f64, f64, f64, String)>,
    source: String,
    legend: Vec<f64>,
    max_val: f64,
    min_m: f64,
    max_m: f64,
    /// Degrees round the land in the frame.
    pad: f64,
}

/// The plugin's print layout: the title with its rule, the fertility key, the nested-circle size
/// key, the map, the callouts curving to their places, the locator inset and the sources.
fn build_layout(s: &mut Session, ext: rustgis_geom::Extent, pg: &Page, dots: &str) -> Result<String, String> {
    let (pw, ph, m) = (190.0, 215.0, 8.0);
    let main_map = s.map().name.clone();
    let name = "Bomb-soil dot map";
    if s.project.layouts.iter().any(|l| l.name == name) {
        let _ = s.run("layout.remove", &json!({"layout": name}));
    }
    s.run("layout.new", &json!({"name": name, "width": pw, "height": ph, "template": "blank"}))?;
    let layout = s.project.layouts.last().map(|l| l.name.clone()).ok_or("the layout wasn't made")?;
    let add = |s: &mut Session, mut q: Value| -> Result<Value, String> {
        q["layout"] = json!(layout);
        s.run("layout.addElement", &q)
    };
    let text = |s: &mut Session,
                t: &str,
                x: f64,
                y: f64,
                w: f64,
                h: f64,
                size: f64,
                bold: bool,
                color: &str,
                align: &str|
     -> Result<(), String> {
        if t.trim().is_empty() {
            return Ok(());
        }
        add(
            s,
            json!({"kind": "text", "text": t, "x": x, "y": y, "w": w, "h": h, "size": size, "bold": bold, "color": color, "align": align, "wrap": true, "valign": "top"}),
        )?;
        Ok(())
    };
    let circle = |s: &mut Session, cx: f64, cy: f64, d: f64, fill: &str, stroke: &str, width_mm: f64| -> Result<(), String> {
        add(
            s,
            json!({"kind": "circle", "x": cx - d / 2.0, "y": cy - d / 2.0, "w": d.max(0.2), "h": d.max(0.2), "fill": fill, "color": stroke, "width": width_mm / 0.3528}),
        )?;
        Ok(())
    };
    // A straight piece of line from one point to another (mm), as a line element.
    let segment = |s: &mut Session, a: (f64, f64), b: (f64, f64), color: &str, width_mm: f64| -> Result<(), String> {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let thin = 0.05;
        let (x, y, w, h, dir) = if dy.abs() < thin {
            (a.0.min(b.0), a.1 - 0.5, dx.abs().max(thin), 1.0, "horizontal")
        } else if dx.abs() < thin {
            (a.0 - 0.5, a.1.min(b.1), 1.0, dy.abs().max(thin), "vertical")
        } else {
            (a.0.min(b.0), a.1.min(b.1), dx.abs(), dy.abs(), if (dx > 0.0) == (dy > 0.0) { "falling" } else { "rising" })
        };
        add(s, json!({"kind": "line", "x": x, "y": y, "w": w, "h": h, "dir": dir, "color": color, "width": (width_mm / 0.3528).max(0.3)}))?;
        Ok(())
    };
    // ---- the header ----
    text(s, &pg.kicker, 0.0, 4.0, pw, 5.0, 7.5, false, MUTED, "center")?;
    add(
        s,
        json!({"kind": "rectangle", "x": m, "y": 12.8, "w": 7.0, "h": 0.4, "fill": format!("{TEXT}FF"), "color": "#00000000", "width": 0}),
    )?;
    text(s, &pg.title, m, 14.0, pw - 2.0 * m, 7.0, 11.0, true, TEXT, "left")?;
    // ---- the map ----
    let (map_top, map_h) = (39.0, ph - 39.0 - 14.0);
    let (fx, fw) = (m - 2.0, pw - 2.0 * m + 4.0);
    let frame = s.run("layout.addFrame", &json!({"layout": layout, "x": fx, "y": map_top, "w": fw, "h": map_h}))?;
    let frame_id = frame.get("element").cloned().unwrap_or(Value::Null);
    let padded = rustgis_geom::Extent::new(ext.min_x - pg.pad, ext.min_y - pg.pad, ext.max_x + pg.pad, ext.max_y + pg.pad);
    let (centre, scale) = rustgis_map::layout::fit_scale(s.map(), &padded, fw, map_h).ok_or("the land has no extent to fit")?;
    s.run(
        "layout.update",
        &json!({"layout": layout, "element": frame_id, "scale": scale, "center": [centre.x, centre.y], "border": {"color": "#FFFFFF", "width": 0}}),
    )?;
    let mm_per_m = 1000.0 / scale;
    let to_page = {
        let map = s.map();
        let cm = map.to_map(centre).ok_or("the land's centre isn't on the map")?;
        let per_mm = scale * 0.001 / map.ground_per_unit(cm).max(1e-9);
        let (fcx, fcy) = (fx + fw / 2.0, map_top + map_h / 2.0);
        move |map: &rustgis_map::Map, lon: f64, lat: f64| -> Option<(f64, f64)> {
            let q = map.to_map(Coord::new(lon, lat))?;
            Some((fcx + (q.x - cm.x) / per_mm, fcy - (q.y - cm.y) / per_mm))
        }
    };
    // ---- the fertility key ----
    let ky = 31.0;
    text(s, "Soil fertility", m, ky - 2.2, 22.0, 4.5, 8.0, false, TEXT, "left")?;
    let mut kx = m + 21.0;
    for (class, fill, line) in PALETTE.iter().take(3) {
        circle(s, kx + 1.6, ky, 3.2, &format!("{fill}FF"), &format!("{line}FF"), 0.25)?;
        text(s, class, kx + 4.2, ky - 2.2, 18.0, 4.5, 8.0, false, MUTED, "left")?;
        kx += 21.0;
    }
    // ---- the nested-circle size key, true to the map's scale ----
    let diam: Vec<(f64, f64)> = pg.legend.iter().map(|v| (*v, dot_size(*v, pg.max_val, pg.min_m, pg.max_m) * mm_per_m)).collect();
    let big = diam.iter().map(|d| d.1).fold(5.0_f64, f64::max);
    let sx = pw * 0.52;
    text(s, &pg.size_title, sx, 24.0, 40.0, 11.0, 8.0, false, MUTED, "left")?;
    let base_y = 35.0;
    let cx = sx + 44.0 + big / 2.0;
    let tick_x = cx + big / 2.0 + 3.0;
    let mut items = diam.clone();
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut last: Option<f64> = None;
    for (v, d) in items {
        let top = base_y - d;
        let ly = match last {
            Some(l) if top < l + 3.4 => l + 3.4,
            _ => top,
        };
        last = Some(ly);
        circle(s, cx, base_y - d / 2.0, d, "#FFFFFF00", &format!("{MUTED}FF"), 0.2)?;
        segment(s, (cx, top), (tick_x, top), &format!("{MUTED}FF"), 0.15)?;
        segment(s, (tick_x, top), (tick_x + 1.2, ly), &format!("{MUTED}FF"), 0.15)?;
        text(s, &format!("{v}"), tick_x + 2.0, ly - 1.8, 12.0, 3.6, 7.0, false, MUTED, "left")?;
    }
    // ---- the callouts: each text off to the side, a curve back to its place ----
    for (lon, lat, dx, dy, caption) in &pg.callouts {
        let Some((px, py)) = to_page(s.map(), *lon, *lat) else { continue };
        let lines = caption.lines().count().max(1) as f64;
        let (lw, lh) = (34.0, 3.6 * lines);
        let (lx, ly) = (px + dx, py + dy);
        let (tx, end, align) = if *dx < 0.0 { (lx - lw, (lx + 0.8, ly), "right") } else { (lx, (lx - 0.8, ly), "left") };
        text(s, caption, tx, ly - lh / 2.0, lw, lh + 1.0, 7.5, false, TEXT, align)?;
        // Leaving the dot upright and arriving level, as the plugin's quadratic curve.
        let ctrl = (px, ly);
        let pts: Vec<(f64, f64)> = (0..=8)
            .map(|i| {
                let t = f64::from(i) / 8.0;
                let u = 1.0 - t;
                (u * u * px + 2.0 * u * t * ctrl.0 + t * t * end.0, u * u * py + 2.0 * u * t * ctrl.1 + t * t * end.1)
            })
            .collect();
        for w in pts.windows(2) {
            if let [a, b] = w {
                segment(s, *a, *b, &format!("{TEXT}FF"), 0.25)?;
            }
        }
    }
    // ---- the locator inset ----
    let (iw, ih) = (38.0, 46.0);
    let (ix, iy) = (pw - m - iw, ph - 14.0 - ih - 2.0);
    let locator = "Locator";
    if !s.project.maps.iter().any(|mp| mp.name == locator) {
        s.run("map.new", &json!({"name": locator}))?;
        let _ = s.run("map.basemap", &json!({"name": "paper"}));
        s.run(
            "layer.addDataText",
            &json!({"fileName": "cambodia.geojson", "text": crate::sample::CAMBODIA_PROVINCES, "name": "Cambodia"}),
        )?;
        let _ = s.run("layer.color", &json!({"layer": "Cambodia", "color": "#a9a6a0"}));
        let _ = s.run("layer.outline", &json!({"layer": "Cambodia", "color": "#a9a6a0", "width": 0.3}));
        s.run("map.activate", &json!({"name": main_map}))?;
    }
    let inset = s.run("layout.addFrame", &json!({"layout": layout, "map": locator, "x": ix, "y": iy, "w": iw, "h": ih}))?;
    let inset_id = inset.get("element").cloned().unwrap_or(Value::Null);
    let wide = rustgis_geom::Extent::new(
        ext.center().x - ext.width() * 2.1,
        ext.center().y - ext.height() * 2.1,
        ext.center().x + ext.width() * 2.1,
        ext.center().y + ext.height() * 2.1,
    );
    let (ic, iscale) = rustgis_map::layout::fit_scale(s.map(), &wide, iw, ih).ok_or("the inset has no extent")?;
    s.run(
        "layout.update",
        &json!({"layout": layout, "element": inset_id, "scale": iscale, "center": [ic.x, ic.y], "border": {"color": "#b0b0b0", "width": 0.57}}),
    )?;
    // ---- the sources ----
    text(s, &pg.source, m, ph - 11.0, pw - 2.0 * m, 9.0, 6.0, false, MUTED, "left")?;
    let _ = dots;
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugins_readings() {
        assert_eq!(classify_fertility("High"), "High");
        assert_eq!(classify_fertility("Moderate"), "Medium");
        assert_eq!(classify_fertility("2"), "Medium");
        assert_eq!(classify_fertility("poor soil"), "Low");
        assert_eq!(classify_fertility(""), "No data");
        assert_eq!(parse_year("19700415"), Some(1970));
        assert_eq!(parse_year("1970-04-15"), Some(1970));
        assert_eq!(parse_year("4/15/1970"), Some(1970));
        assert_eq!(parse_year("4/15/70"), Some(1970));
        assert_eq!(parse_year("1973.0"), Some(1973));
        assert_eq!(parse_year("abc"), None);
        assert_eq!(nice_legend_values(63.0), vec![50.0, 25.0, 1.0]);
        assert!((dot_size(25.0, 100.0, 0.0, 10.0) - 5.0).abs() < 1e-9, "area-proportional");
        let c = parse_callouts("# a comment\n103.95, 12.75, -42, 6 | Fertile\\nfarmland\nnot a callout");
        assert_eq!(c, vec![(103.95, 12.75, -42.0, 6.0, "Fertile\nfarmland".to_string())]);
    }
}
