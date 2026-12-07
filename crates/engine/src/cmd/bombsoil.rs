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
        C::new("khgis.bombSoilPlay", "Play the Bombing", "Cambodia › Maps", bomb_soil_play).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"stop"?: bool (puts the finished map back), "speed"?: milliseconds a month shows for (default 450)} → the time slider, set to the months"#),
        C::new("khgis.bombSoil", "Bomb–Soil Dot Map", "Cambodia › Maps", bomb_soil).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"bombs"?: point layer of bombing sites (default: the first whose name says bomb), "weight"?: the payload field (default: guessed, load_lbs first), "unit"?: "lbs" (default)|"kg"|"t"|"shortTons"|"count" (every record 1), "date"?: a date field (default: guessed; none: every record), "from"?: year (default 1965), "to"?: year (default 1973, as the original), "fertility"?: polygon layer of soil fertility (default: the first whose name says fertility or soil), "fertField"?: its class field (default: the one whose values read as Low, Medium and High), "boundary"?: polygon layer of the land (default: the built-in provinces of Cambodia), "spacing"?: km (1 to 100; default 9), "mode"?: "majority" (default: the class covering most of the cell)|"center", "minTonnes"?: number (cells with less are left out), "outliers"?: "drop" (default: a lone heavy cell far from other bombing is left out, with a notice)|"keep", "maxFactor"?: the largest dot across as a multiple of the spacing (default 3.2), "minFactor"?: the smallest (default 0.16), "legend"?: [values in thousand tonnes] (the size key's circles; default three nice ones), "layout"?: bool (default true: the print layout), "animate"?: bool (default true: also the layers that play the bombing month by month, hidden; see khgis.bombSoilPlay), "title"?, "kicker"?, "sizeTitle"?, "callouts"?: text, one per line as lon, lat, dx_mm, dy_mm | caption (\\n a new line), or "original" (the online version's three; default none, as the printed original), "source"?, "lang"?: "km"|"en"} → the cells by fertility, the tonnage, the heaviest cell and the layout"#),
    ]
}

/// The most bombing records it takes (the full 1965-75 dataset has 115,273 sites).
pub const MOST_RECORDS: usize = 5_000_000;

/// The plugin's palette: each class's fill and outline, the land, the water.
const PALETTE: &[(&str, &str, &str)] =
    &[("Low", "#c9c6bf", "#8f8c86"), ("Medium", "#8fd4a9", "#3f9e6f"), ("High", "#1d6b52", "#0e3f30"), ("No data", "#e9e8e4", "#b5b3ae")];
/// The land under each fertility class, as the original's: a pale tint of the dots' colour.
const TINT: &[(&str, &str)] = &[("Low", "#e4e3e0"), ("Medium", "#d3ece1"), ("High", "#a9ccc6")];
const LAND: &str = "#e3e2df";
const WATER: &str = "#a3c8c2";
const MUTED: &str = "#555555";
/// Cambodia in the locator inset: the original's grey-green.
const LOCATOR: &str = "#b3b7a6";
const TEXT: &str = "#1a1a1a";

const DEFAULT_TITLE: &str = "Cambodia, soil fertility and American bombs dropped 1965-73";
const DEFAULT_SIZE_TITLE: &str = "Estimated weight of bomb payloads\nin area, tonnes, '000";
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
/// The year and month of a date as the bombing data writes them: 19700415, 1970-04-15,
/// 1970/4/15, 15/04/1970 or 4/15/70 (a month and day that could be either way round read as
/// day/month only when the first is over 12). `None` for a year alone.
pub fn parse_month(v: &str) -> Option<(i32, u32)> {
    let s = v.trim();
    let s = s.split(['T', ' ']).next().unwrap_or(s);
    let s = s.split('.').next().unwrap_or(s);
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        let y: i32 = s.get(..4)?.parse().ok()?;
        let m: u32 = s.get(4..6)?.parse().ok()?;
        return (1..=12).contains(&m).then_some((y, m));
    }
    let parts: Vec<&str> = s.split(['/', '-']).filter(|x| !x.is_empty()).collect();
    let num = |x: &str| x.parse::<i64>().ok();
    let (y, m) = match parts.as_slice() {
        [a, b, ..] if a.len() == 4 => (num(a)?, num(b)?),
        [a, b, c] => {
            let y = num(c)?;
            let y = if c.len() == 2 { 1900 + y } else { y };
            let (a, b) = (num(a)?, num(b)?);
            // Day first when the first can't be a month.
            (y, if a > 12 { b } else { a })
        }
        _ => return None,
    };
    let m = u32::try_from(m).ok().filter(|m| (1..=12).contains(m))?;
    Some((i32::try_from(y).ok()?, m))
}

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

/// The cells (column, row, tonnes) that stand alone: heavier than a fifth of the heaviest, and
/// more than eight times any cell within two cells of them. Their indices, ascending.
pub fn lone_cells(cells: &[(i64, i64, f64)]) -> Vec<usize> {
    let at: BTreeMap<(i64, i64), f64> = cells.iter().map(|c| ((c.0, c.1), c.2)).collect();
    let top = cells.iter().map(|c| c.2).fold(0.0, f64::max);
    let mut out = Vec::new();
    for (i, &(c, r, t)) in cells.iter().enumerate() {
        if t < top * 0.2 {
            continue;
        }
        let mut near = 0.0_f64;
        for dc in -2..=2 {
            for dr in -2..=2 {
                if (dc, dr) != (0, 0) {
                    near = near.max(at.get(&(c + dc, r + dr)).copied().unwrap_or(0.0));
                }
            }
        }
        if t > near * 8.0 {
            out.push(i);
        }
    }
    out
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
        // Not a layer a run made: built again, the map reads the sources, not its own dots or tint.
        .filter(|l| !l.is_raster() && l.has_geometry(g) && !OWN_LAYERS.contains(&l.name.as_str()))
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
    let max_factor = super::f(p, "maxFactor").unwrap_or(3.2).clamp(0.1, 10.0);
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
    // The fertility again, in longitude and latitude, as the land's tint under the dots.
    let mut tint: Vec<Value> = Vec::new();
    {
        let to_utm = fl.dataset.coord_crs().to(utm)?;
        for row in 0..fl.dataset.features.len() {
            let class = classify_fertility(&fl.dataset.features.value(row, fert_field).to_string());
            if let Some(g) = fl.dataset.features.geometry(row) {
                fert.add(&to_utm.geometry(g), class);
                if class != "No data"
                    && let Ok(ll) = fl.dataset.geometry_to_lonlat(g)
                {
                    tint.push(
                        json!({"type": "Feature", "properties": {"fert": class}, "geometry": rustgis_data::io::geometry_to_geojson(&ll)}),
                    );
                }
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
    // Each cell's tonnes month by month (year × 12 + month − 1), for playing the bombing.
    let mut monthly: BTreeMap<(i64, i64), BTreeMap<i32, f64>> = BTreeMap::new();
    let mut no_month = 0usize;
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
        match date.and_then(|fi| parse_month(&bds.features.value(row, fi).to_string())) {
            Some((y, m)) => *monthly.entry(key).or_default().entry(y * 12 + m as i32 - 1).or_default() += w,
            None => no_month += 1,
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
    // A lone heavy cell far from any bombing (Koh Kong's, in the US Air Force data: a record or
    // two whose place or payload is out of line) would set the size of every dot and leave the
    // rest specks: left out, and said so, unless asked to keep them.
    let keep_outliers = p.get("outliers").and_then(Value::as_str) == Some("keep");
    if !keep_outliers {
        let lone = lone_cells(&cells.iter().map(|c| (c.4, c.5, c.0)).collect::<Vec<_>>());
        // Only a few among many: a sparse map's cells are all alone, and none is out of line.
        if !lone.is_empty() && cells.len() >= 50 && lone.len() <= (cells.len() / 200).max(2) {
            for i in lone.iter().rev() {
                let (t, n, _, ll, ..) = cells.remove(*i);
                sum -= t;
                notes.push(format!(
                    "a lone cell of {:.1} thousand tonnes ({n} records) at {:.2}°E {:.2}°N, with little bombing round it, was left out as out of line with the rest (outliers: \"keep\" keeps it)",
                    t / 1000.0,
                    ll.x,
                    ll.y
                ));
            }
            counts.clear();
            for c in &cells {
                *counts.entry(c.2).or_default() += 1;
            }
        }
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
    let tint_name = if khmer { "ជីជាតិដី (ពណ៌ផ្ទៃ)" } else { "Soil fertility (tint)" };
    for n in [dots_name, land_name, water_name, tint_name].into_iter().chain(PLAY_NAMES.iter().flat_map(|(en, km)| [*en, *km])) {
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
        // In the browser the geology may still be on its way: the map is made without the water.
        if let Some(why) = rustgis_data::bundled::not_ready(rustgis_data::bundled::Bundle::CambodiaGeology)
            && crate::sample::cambodia_geology().is_empty()
        {
            notes.push(format!("the water (Tonle Sap, the Mekong) was left out: {why}"));
        }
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
    // The land tinted by fertility, without lines, as the original: the dots' colour, pale.
    if !tint.is_empty() {
        let text = json!({"type": "FeatureCollection", "features": tint}).to_string();
        s.run("layer.addDataText", &json!({"fileName": "fertility_tint.geojson", "text": text, "name": tint_name}))?;
        s.run("layer.symbology", &json!({"layer": tint_name, "type": "unique", "field": "fert"}))?;
        let present: std::collections::BTreeSet<&str> = tint.iter().filter_map(|f| f["properties"]["fert"].as_str()).collect();
        for (class, fill) in TINT.iter().filter(|c| present.contains(c.0)) {
            let _ = s
                .run("layer.classStyle", &json!({"layer": tint_name, "value": class, "color": fill, "outline": fill, "outlineWidth": 0.3}));
        }
    }
    // The fertility and bombing layers themselves are drawn over by these: hidden.
    for n in [fert_name.as_str(), bombs_name.as_str()] {
        let _ = s.run("layer.visibility", &json!({"layer": n, "visible": false}));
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
    // Only the classes there are: ordering one that isn't says so.
    let order: Vec<&str> = ["Low", "Medium", "High", "No data"].into_iter().filter(|c| counts.contains_key(c)).collect();
    let _ = s.run("layer.orderClasses", &json!({"layer": dots_name, "values": order}));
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
    // The bombing month by month, to play (khgis.bombSoilPlay): hidden until then.
    let mut play = Value::Null;
    if super::b(p, "animate").unwrap_or(true) && !monthly.is_empty() {
        let scale = json!({"min": 0, "max": max_val, "minSize": pt_at(min_m), "maxSize": pt_at(max_m), "scaling": "area"});
        let (months, rows) = play_layers(s, &cells, &monthly, khmer, &scale)?;
        if no_month > 0 {
            notes.push(format!("{no_month} records had no month that could be read and are left out of playing the bombing"));
        }
        play = json!({"months": months, "rows": rows});
    }
    // In the plugin's order: the dots over the water, over the land.
    let _ = s.run("layer.move", &json!({"layer": land_name, "to": 0}));
    let _ = s.run("layer.move", &json!({"layer": tint_name, "to": 0}));
    let _ = s.run("layer.move", &json!({"layer": water_name, "to": 0}));
    let _ = s.run("layer.move", &json!({"layer": dots_name, "to": 0}));
    // Plain white round the land, as the original: no neighbours, sea or grid.
    let _ = s.run("map.basemap", &json!({"name": "blank", "color": "#FFFFFF"}));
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
            // None by default, as the original; "original" for the three of the article's online version.
            callouts: parse_callouts(match p.get("callouts").and_then(Value::as_str) {
                Some("original") => DEFAULT_CALLOUTS,
                Some(t) => t,
                None => "",
            }),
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
        "fertility": fert_name, "fertField": fert_field_name, "bombs": bombs_name, "layout": layout, "play": play,
    }))
}

/// The layers a run makes, in English and Khmer.
const OWN_LAYERS: &[&str] = &[
    "Bomb payload × soil fertility",
    "ទម្ងន់គ្រាប់បែក × ជីជាតិដី",
    "Soil fertility (tint)",
    "ជីជាតិដី (ពណ៌ផ្ទៃ)",
    "Land",
    "ដីគោក",
    "Water",
    "ផ្ទៃទឹក",
    "Bombs month by month",
    "គ្រាប់បែកតាមខែ",
    "Strikes this month",
    "ការទម្លាក់គ្រាប់បែកខែនេះ",
];

/// The two layers that play the bombing, in English and Khmer: the dots growing month by month,
/// and each month's strikes, which pulse.
const PLAY_NAMES: [(&str, &str); 2] = [("Bombs month by month", "គ្រាប់បែកតាមខែ"), ("Strikes this month", "ការទម្លាក់គ្រាប់បែកខែនេះ")];

/// The strikes' ring: the colour of a flash.
const FLASH: &str = "#E8590C";

/// `year × 12 + month − 1` as the first of its month (`YYYY-MM-01`).
fn month_text(k: i32) -> String {
    format!("{:04}-{:02}-01", k.div_euclid(12), k.rem_euclid(12) + 1)
}

/// Adds the two layers that play the bombing (hidden): each cell's dot at the end of each month it
/// was bombed, sized by its tonnes so far (later months drawn over earlier, so the dot grows), and
/// that month's strikes as rings sized by the month's tonnes, with the tonnes dropped so far in
/// all. The months and the rows made.
fn play_layers(
    s: &mut Session,
    cells: &[(f64, u32, &'static str, Coord, i64, i64)],
    monthly: &BTreeMap<(i64, i64), BTreeMap<i32, f64>>,
    khmer: bool,
    scale: &Value,
) -> Result<(usize, usize), String> {
    let (grow_name, flash_name) = play_names(khmer);
    // Every month's tonnes over the cells drawn, for the running total.
    let mut by_month: BTreeMap<i32, f64> = BTreeMap::new();
    for (.., c, r) in cells {
        for (k, t) in monthly.get(&(*c, *r)).into_iter().flatten() {
            *by_month.entry(*k).or_default() += t;
        }
    }
    let mut so_far: BTreeMap<i32, f64> = BTreeMap::new();
    let mut run = 0.0;
    for (k, t) in &by_month {
        run += t;
        so_far.insert(*k, run);
    }
    let mut grow: Vec<(i32, Value)> = Vec::new();
    let mut flash: Vec<Value> = Vec::new();
    for (i, (_, _, class, ll, c, r)) in cells.iter().enumerate() {
        let mut cum = 0.0;
        for (k, t) in monthly.get(&(*c, *r)).into_iter().flatten() {
            if *t <= 0.0 {
                continue;
            }
            cum += t;
            let at = json!({"type": "Point", "coordinates": [(ll.x * 1e6).round() / 1e6, (ll.y * 1e6).round() / 1e6]});
            let date = month_text(*k);
            grow.push((
                *k,
                json!({"type": "Feature", "properties": {"cell_id": i + 1, "date": date, "fert": class, "so_far_k": (cum / 10.0).round() / 100.0}, "geometry": at}),
            ));
            flash.push(json!({"type": "Feature", "properties": {"cell_id": i + 1, "date": date, "fert": class,
                "month_k": (t / 10.0).round() / 100.0, "total_so_far_t": so_far.get(k).copied().unwrap_or(0.0).round()}, "geometry": at}));
        }
    }
    if grow.is_empty() {
        return Ok((0, 0));
    }
    // Later months over earlier: a cell's grown dot covers the smaller ones under it.
    grow.sort_by_key(|g| g.0);
    let rows = grow.len();
    let grow: Vec<Value> = grow.into_iter().map(|g| g.1).collect();
    let text = json!({"type": "FeatureCollection", "features": grow}).to_string();
    s.run("layer.addDataText", &json!({"fileName": "bombs_by_month.geojson", "text": text, "name": grow_name}))?;
    s.run("layer.symbology", &json!({"layer": grow_name, "type": "unique", "field": "fert"}))?;
    // Only the classes there are: styling one that isn't says so.
    let present: std::collections::BTreeSet<&str> = cells.iter().map(|c| c.2).collect();
    for (class, fill, line) in PALETTE.iter().filter(|c| present.contains(c.0)) {
        let _ =
            s.run("layer.classStyle", &json!({"layer": grow_name, "value": class, "color": fill, "outline": line, "outlineWidth": 0.71}));
    }
    let mut size = scale.clone();
    size["layer"] = json!(grow_name);
    size["field"] = json!("so_far_k");
    s.run("layer.sizeBy", &size)?;
    s.run("layer.referenceScale", &json!({"layer": grow_name, "scale": REFERENCE_SCALE}))?;
    let text = json!({"type": "FeatureCollection", "features": flash}).to_string();
    s.run("layer.addDataText", &json!({"fileName": "strikes_by_month.geojson", "text": text, "name": flash_name}))?;
    // Classed as the dots are (sized by a field, a layer is), every class the same flash.
    s.run("layer.symbology", &json!({"layer": flash_name, "type": "unique", "field": "fert"}))?;
    for (class, ..) in PALETTE.iter().filter(|c| present.contains(c.0)) {
        let _ = s.run(
            "layer.classStyle",
            &json!({"layer": flash_name, "value": class, "color": "#E8590C33", "outline": FLASH, "outlineWidth": 1.1}),
        );
    }
    let mut size = scale.clone();
    size["layer"] = json!(flash_name);
    size["field"] = json!("month_k");
    s.run("layer.sizeBy", &size)?;
    s.run("layer.referenceScale", &json!({"layer": flash_name, "scale": REFERENCE_SCALE}))?;
    for n in [grow_name, flash_name] {
        let _ = s.run("layer.visibility", &json!({"layer": n, "visible": false}));
    }
    Ok((by_month.len(), rows))
}

fn play_names(khmer: bool) -> (&'static str, &'static str) {
    let [(g_en, g_km), (f_en, f_km)] = PLAY_NAMES;
    if khmer { (g_km, f_km) } else { (g_en, f_en) }
}

/// Plays the bombing on the map, month by month (`khgis.bombSoilPlay`): the dots grow as the
/// tonnes fall and each month's strikes pulse, on the time slider; or with `stop` puts the
/// finished map back.
fn bomb_soil_play(s: &mut Session, p: &Value) -> CmdResult {
    let found = |s: &Session, khmer: bool| {
        let (g, f) = play_names(khmer);
        (s.map().layer_by_name(g).is_some() && s.map().layer_by_name(f).is_some()).then_some((g, f, khmer))
    };
    let (grow, flash, khmer) = found(s, false)
        .or_else(|| found(s, true))
        .ok_or("make the Bomb–Soil Dot Map first (Cambodia › Maps › Bomb–Soil Dot Map), from bombing sites with dates")?;
    let dots =
        if khmer { "ទម្ងន់គ្រាប់បែក × ជីជាតិដី" } else { "Bomb payload × soil fertility" };
    if super::b(p, "stop") == Some(true) {
        for n in [grow, flash] {
            let _ = s.run("time.unbind", &json!({"layer": n}));
            let _ = s.run("layer.visibility", &json!({"layer": n, "visible": false}));
        }
        s.run("time.set", &json!({"off": true}))?;
        let _ = s.run("layer.visibility", &json!({"layer": dots, "visible": true}));
        return Ok(json!({"playing": false}));
    }
    let speed = super::f(p, "speed").unwrap_or(450.0).clamp(50.0, 10_000.0);
    for n in [grow, flash] {
        s.run("layer.visibility", &json!({"layer": n, "visible": true}))?;
    }
    let _ = s.run("layer.visibility", &json!({"layer": dots, "visible": false}));
    // The rings over the dots.
    let _ = s.run("layer.move", &json!({"layer": grow, "to": 0}));
    let _ = s.run("layer.move", &json!({"layer": flash, "to": 0}));
    s.run("time.bind", &json!({"layer": grow, "field": "date", "unit": "month", "show": "cumulative"}))?;
    s.run("time.bind", &json!({"layer": flash, "field": "date", "pulse": true}))?;
    // The months the strikes span, whatever the slider spanned before.
    let span = s.map().layer_by_name(grow).and_then(|l| rustgis_map::time::field_span(&l.dataset, "date")).ok_or("no month to play")?;
    s.run(
        "time.set",
        &json!({"start": span.0, "end": span.1, "unit": "month", "interval": 1, "show": "cumulative", "speed": speed, "loop": false, "format": "MMM YYYY"}),
    )?;
    s.run("time.goTo", &json!({"step": 0}))?;
    let mut r = s.run("time.info", &json!({}))?;
    r["playing"] = json!(true);
    r["layers"] = json!([grow, flash]);
    Ok(r)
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

/// Where places fall on the page in a map frame: the map's centre in map units, map units a
/// millimetre, and the frame's centre on the page (mm).
struct Placer {
    cm: Coord,
    per_mm: f64,
    fc: (f64, f64),
}

impl Placer {
    /// For a frame (its rectangle in mm) showing `centre` (longitude, latitude) at 1:`scale`.
    fn new(map: &rustgis_map::Map, centre: Coord, scale: f64, frame: (f64, f64, f64, f64)) -> Option<Placer> {
        let cm = map.to_map(centre)?;
        let per_mm = scale * 0.001 / map.ground_per_unit(cm).max(1e-9);
        Some(Placer { cm, per_mm, fc: (frame.0 + frame.2 / 2.0, frame.1 + frame.3 / 2.0) })
    }

    fn at(&self, map: &rustgis_map::Map, lon: f64, lat: f64) -> Option<(f64, f64)> {
        let q = map.to_map(Coord::new(lon, lat))?;
        Some((self.fc.0 + (q.x - self.cm.x) / self.per_mm, self.fc.1 - (q.y - self.cm.y) / self.per_mm))
    }
}

/// The print layout, after the original's: portrait, the title in two lines under its short
/// rule, the fertility key (each class a pale box round its dot), the nested-circle size key with
/// its leaders, the map edge to edge, the locator inset in the corner the land leaves empty, and
/// the sources. Callouts, when given, stay on the page.
fn build_layout(s: &mut Session, ext: rustgis_geom::Extent, pg: &Page, dots: &str) -> Result<String, String> {
    let (pw, ph, m) = (150.0, 250.0, 6.0);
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
    // ---- the header: the short rule, the title in two lines ----
    text(s, &pg.kicker, m, 1.5, pw - 2.0 * m, 4.0, 7.5, false, MUTED, "left")?;
    add(
        s,
        json!({"kind": "rectangle", "x": m, "y": 6.0, "w": 9.0, "h": 0.5, "fill": format!("{TEXT}FF"), "color": "#00000000", "width": 0}),
    )?;
    text(s, &pg.title, m, 8.0, pw - 2.0 * m, 17.0, 15.0, true, TEXT, "left")?;
    // ---- the fertility key: each class's dot in a pale box of its land's tint ----
    let ky = 31.5;
    text(s, "Soil fertility", m, ky - 2.6, 28.0, 6.0, 10.5, false, TEXT, "left")?;
    let mut kx = m + 29.0;
    for (class, fill, line) in PALETTE.iter().take(3) {
        let tint = TINT.iter().find(|t| t.0 == *class).map_or(LAND, |t| t.1);
        add(
            s,
            json!({"kind": "rectangle", "x": kx, "y": ky - 3.4, "w": 6.8, "h": 6.8, "fill": format!("{tint}FF"), "color": format!("{MUTED}FF"), "width": 0.5, "radius": 0.8}),
        )?;
        circle(s, kx + 3.4, ky, 3.8, &format!("{fill}FF"), &format!("{line}FF"), 0.25)?;
        text(s, class, kx + 8.2, ky - 2.6, 22.0, 6.0, 10.5, false, TEXT, "left")?;
        kx += 8.2 + 6.0 + 2.6 * class.len() as f64 + 4.0;
    }
    // ---- the map, edge to edge, the land at its top and the room below for the inset ----
    let (map_top, map_bottom) = (55.0, ph - 4.0);
    let map_h = map_bottom - map_top;
    let (fx, fw) = (0.0, pw);
    let frame = s.run("layout.addFrame", &json!({"layout": layout, "x": fx, "y": map_top, "w": fw, "h": map_h}))?;
    let frame_id = frame.get("element").cloned().unwrap_or(Value::Null);
    let padded = rustgis_geom::Extent::new(ext.min_x - pg.pad, ext.min_y - pg.pad, ext.max_x + pg.pad, ext.max_y + pg.pad);
    let (mut centre, scale) = rustgis_map::layout::fit_scale(s.map(), &padded, fw, map_h).ok_or("the land has no extent to fit")?;
    // Moved up: the land's top a little under the frame's.
    if let Some(at) = Placer::new(s.map(), centre, scale, (fx, map_top, fw, map_h))
        && let Some((_, top)) = at.at(s.map(), centre.x, padded.max_y)
    {
        let shift_mm = top - (map_top + 1.0);
        if shift_mm > 0.0 {
            let deg_per_mm = (padded.max_y - padded.min_y) / at.at(s.map(), centre.x, padded.min_y).map_or(1.0, |b| (b.1 - top).max(1e-6));
            centre = Coord::new(centre.x, centre.y - shift_mm * deg_per_mm);
        }
    }
    s.run(
        "layout.update",
        &json!({"layout": layout, "element": frame_id, "scale": scale, "center": [centre.x, centre.y], "border": {"color": "#FFFFFF", "width": 0}}),
    )?;
    let mm_per_m = 1000.0 / scale;
    let to_page = Placer::new(s.map(), centre, scale, (fx, map_top, fw, map_h)).ok_or("the land's centre isn't on the map")?;
    let land_bottom = to_page.at(s.map(), ext.center().x, ext.min_y).map_or(map_bottom - 60.0, |p| p.1);
    // ---- the nested-circle size key, true to the map's scale, its leaders to a column ----
    let diam: Vec<(f64, f64)> = pg.legend.iter().map(|v| (*v, dot_size(*v, pg.max_val, pg.min_m, pg.max_m) * mm_per_m)).collect();
    let big = diam.iter().map(|d| d.1).fold(5.0_f64, f64::max);
    text(s, &pg.size_title, m, 40.0, 68.0, 12.0, 10.5, false, TEXT, "left")?;
    let base_y = 51.5;
    let cx = m + 74.0 + big / 2.0;
    let label_x = cx + big / 2.0 + 7.0;
    let mut items = diam.clone();
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut last: Option<f64> = None;
    for (v, d) in items {
        let top = base_y - d;
        let ly = match last {
            Some(l) if top < l + 3.6 => l + 3.6,
            _ => top,
        };
        last = Some(ly);
        circle(s, cx, base_y - d / 2.0, d, "#FFFFFF00", &format!("{TEXT}FF"), 0.2)?;
        if (ly - top).abs() < 0.05 {
            segment(s, (cx, top), (label_x - 0.6, top), &format!("{TEXT}FF"), 0.15)?;
        } else {
            segment(s, (cx, top), (label_x - 2.0, top), &format!("{TEXT}FF"), 0.15)?;
            segment(s, (label_x - 2.0, top), (label_x - 0.6, ly), &format!("{TEXT}FF"), 0.15)?;
        }
        let shown = if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v}") };
        text(s, &shown, label_x, ly - 2.3, 16.0, 4.6, 10.0, false, TEXT, "left")?;
    }
    // ---- callouts, when given: each text off to the side, kept on the page ----
    for (lon, lat, dx, dy, caption) in &pg.callouts {
        let Some((px, py)) = to_page.at(s.map(), *lon, *lat) else { continue };
        let lines = caption.lines().count().max(1) as f64;
        let (lw, lh) = (34.0, 3.6 * lines);
        let (lx, ly) = (px + dx, (py + dy).clamp(map_top + lh / 2.0, map_bottom - lh / 2.0 - 1.0));
        let (tx, end, align) = if *dx < 0.0 { (lx - lw, (lx + 0.8, ly), "right") } else { (lx, (lx - 0.8, ly), "left") };
        // Kept inside the page's margins, the curve following it.
        let tx = tx.clamp(m, pw - m - lw);
        let end = if *dx < 0.0 { (tx + lw + 0.8, end.1) } else { (tx - 0.8, end.1) };
        text(s, caption, tx, ly - lh / 2.0, lw, lh + 1.0, 7.5, false, TEXT, align)?;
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
    // ---- the locator inset, in the corner the land leaves empty, with the countries named ----
    // Under the land's south-east, as the original: its top a little above the land's bottom.
    let (iw, ih) = (54.0, 62.0);
    let (ix, iy) = (pw - m - iw, (land_bottom - 16.0).clamp(map_top + 20.0, map_bottom - ih - 2.0));
    let locator = "Locator";
    // Made again each time, so an older one (its provinces drawn) gives way.
    if s.project.maps.iter().any(|mp| mp.name == locator) {
        let _ = s.run("map.remove", &json!({"name": locator}));
    }
    if !s.project.maps.iter().any(|mp| mp.name == locator) {
        s.run("map.new", &json!({"name": locator}))?;
        let _ = s.run("map.basemap", &json!({"name": "paper"}));
        s.run("layer.addDataText", &json!({"fileName": "cambodia.geojson", "text": crate::sample::CAMBODIA_COUNTRY, "name": "Cambodia"}))?;
        // One shape, no provinces, as the original's.
        let _ = s.run("layer.color", &json!({"layer": "Cambodia", "color": LOCATOR}));
        let _ = s.run("layer.outline", &json!({"layer": "Cambodia", "color": "#8f9384", "width": 0.3}));
        s.run("map.activate", &json!({"name": main_map}))?;
    }
    let inset = s.run("layout.addFrame", &json!({"layout": layout, "map": locator, "x": ix, "y": iy, "w": iw, "h": ih}))?;
    let inset_id = inset.get("element").cloned().unwrap_or(Value::Null);
    // Cambodia low in the inset, as the original: China at its top, Vietnam below.
    let (cxl, cyl) = (ext.center().x + 0.5, ext.center().y + 4.5);
    let half = ext.width().max(ext.height()) * 2.0;
    let wide = rustgis_geom::Extent::new(cxl - half, cyl - half, cxl + half, cyl + half);
    let (ic, iscale) = rustgis_map::layout::fit_scale(s.map(), &wide, iw, ih).ok_or("the inset has no extent")?;
    s.run(
        "layout.update",
        &json!({"layout": layout, "element": inset_id, "scale": iscale, "center": [ic.x, ic.y], "border": {"color": "#8a8a8a", "width": 0.57}}),
    )?;
    if let Some(place) = Placer::new(s.map(), ic, iscale, (ix, iy, iw, ih)) {
        for (label, lon, lat, bold) in [
            ("CHINA", 109.0, 23.2, false),
            ("LAOS", 102.4, 19.6, false),
            ("THAILAND", 101.0, 15.6, false),
            ("CAMBODIA", 104.4, 12.2, true),
            ("VIETNAM", 106.4, 9.5, false),
        ] {
            let Some((x, y)) = place.at(s.map(), lon, lat) else { continue };
            let w = 2.3 * label.len() as f64;
            if x - w / 2.0 < ix + 1.0 || x + w / 2.0 > ix + iw - 1.0 || y < iy + 2.0 || y > iy + ih - 3.0 {
                continue;
            }
            text(s, label, x - w / 2.0, y - 2.0, w, 4.0, 7.0, bold, if bold { TEXT } else { MUTED }, "center")?;
        }
    }
    // ---- the page cut to what it holds: the inset's foot, or the sources under the land ----
    let foot = (iy + ih + 3.0).max(land_bottom + 16.0).min(ph);
    if foot < ph - 1.0 {
        let frame_h = foot - 2.0 - map_top;
        // The frame shortened from below, the map kept where it was on the page.
        let up_mm = (map_h - frame_h) / 2.0;
        if let Some(at) = Placer::new(s.map(), centre, scale, (fx, map_top, fw, map_h))
            && let (Some(a), Some(b)) = (at.at(s.map(), centre.x, padded.max_y), at.at(s.map(), centre.x, padded.min_y))
        {
            let deg_per_mm = (padded.max_y - padded.min_y) / (b.1 - a.1).max(1e-6);
            let c = Coord::new(centre.x, centre.y + up_mm * deg_per_mm);
            s.run("layout.update", &json!({"layout": layout, "element": frame_id, "h": frame_h, "center": [c.x, c.y]}))?;
        }
        s.run("layout.page", &json!({"layout": layout, "width": pw, "height": foot}))?;
    }
    // ---- the sources, left of the inset ----
    text(s, &pg.source, m, foot - 11.5, ix - 2.0 * m, 9.0, 5.5, false, MUTED, "left")?;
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
        assert_eq!(parse_month("19700415"), Some((1970, 4)));
        assert_eq!(parse_month("1970-04-15"), Some((1970, 4)));
        assert_eq!(parse_month("1970/4/15 00:00"), Some((1970, 4)));
        assert_eq!(parse_month("4/15/70"), Some((1970, 4)));
        assert_eq!(parse_month("15/04/1970"), Some((1970, 4)));
        assert_eq!(parse_month("1970"), None);
        assert_eq!(parse_month("19701315"), None);
        assert_eq!(month_text(1970 * 12 + 3), "1970-04-01");
        assert_eq!(nice_legend_values(63.0), vec![50.0, 25.0, 1.0]);
        assert!((dot_size(25.0, 100.0, 0.0, 10.0) - 5.0).abs() < 1e-9, "area-proportional");
        // A heavy cell alone among light ones is out of line; a heavy cell among heavy ones is not.
        let mut grid: Vec<(i64, i64, f64)> = (0..6).flat_map(|c| (0..6).map(move |r| (c, r, 1.0))).collect();
        grid.push((20, 20, 90.0));
        grid.push((3, 3, 40.0));
        grid.retain(|g| (g.0, g.1) != (3, 3) || g.2 > 1.0);
        let lone = lone_cells(&grid);
        assert_eq!(lone.iter().map(|i| (grid[*i].0, grid[*i].1)).collect::<Vec<_>>(), vec![(20, 20), (3, 3)]);
        grid.push((4, 3, 30.0));
        let lone = lone_cells(&grid);
        assert_eq!(lone.iter().map(|i| (grid[*i].0, grid[*i].1)).collect::<Vec<_>>(), vec![(20, 20)], "a heavy neighbour keeps it");
        let c = parse_callouts("# a comment\n103.95, 12.75, -42, 6 | Fertile\\nfarmland\nnot a callout");
        assert_eq!(c, vec![(103.95, 12.75, -42.0, 6.0, "Fertile\nfarmland".to_string())]);
    }
}
