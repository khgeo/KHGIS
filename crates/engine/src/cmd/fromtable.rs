//! A table put on the map, and beside it: points, lines and polygons made from the coordinates in
//! its columns (a land survey's corners, each parcel's together), and its columns joined to a
//! layer's or another table's by a name or a code both have. The table is one of the project's, a
//! layer's attributes, or text (a sheet of the Spreadsheet).
//!
//! What the caller leaves out is told from the values: which columns hold the coordinates and in
//! which system, the order the corners go in, and the columns that match.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rustgis_data::raster::Crs;
use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value};
use rustgis_geom::Coord;
use serde_json::{Value as Json, json};

use super::edit::{Target, data, data_mut, editing_on, typed, write_target};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Session};

/// The most different names said one by one.
const MAX_SAID: usize = 100;
/// The rows a column is told by.
const SAMPLE: usize = 2_000;
/// The most corners whose crossings are looked for.
const MAX_CORNERS: usize = 1_500;

pub fn commands() -> Vec<C> {
    vec![
        C::new("table.toShapes", "Coordinates to Points, Lines and Polygons", "Attribute Table", to_shapes).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"table"? | "layer"?: name|id | "text"?: delimited text with a heading row, "name"?: string, "x"?, "y"?: the columns of easting and northing, or longitude and latitude (one column of both for each: "11.55, 104.92"), "id"?: the column that numbers the points, "group"?: the column that names each parcel (none: one shape), "crs"?: EPSG code (32648: UTM zone 48N), "order"?: "auto" (default: the first of these whose boundary doesn't cross itself) | "id" | "row" | "around", "make"?: ["points", "lines", "polygons"]} → layers labelled with the points' numbers, each side's metres and each parcel's hectares; what is left out is told from the values"#,
        ),
        C::new("table.join", "Join Table", "Attribute Table", join).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id (the one that gets the columns), "with"?: {"table" | "layer": name} | "text"?: delimited text with a heading row, "by"?: its field, "theirs"?: the other's column that matches it (left out: the two that match the most), "columns"?: [the other's columns to bring] (default all), "update"?: true (values into fields it has of the same name, instead of new ones)} → how many rows matched, and the names that didn't on each side"#,
        ),
    ]
}

/// A table as text: its name, headings and rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows {
    pub name: String,
    pub heads: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Rows {
    /// The table in the rows of a sheet: its headings are the first row with something in each
    /// column the data below it has, so a title written over the table isn't taken for them.
    pub fn of_sheet(name: &str, all: Vec<Vec<String>>) -> Self {
        let filled = |r: &Vec<String>| r.iter().filter(|c| !c.trim().is_empty()).count();
        let most = all.iter().take(60).map(filled).max().unwrap_or(0);
        // A heading row may lack one or two of a wide table's.
        let enough = if most <= 2 { most } else { (most * 2).div_ceil(3).max(2) };
        let at = all.iter().position(|r| filled(r) >= enough.max(1)).unwrap_or(0);
        let mut all = all.into_iter().skip(at);
        let mut heads: Vec<String> = all.next().unwrap_or_default().iter().map(|h| h.trim().to_string()).collect();
        let mut seen = BTreeSet::new();
        for (i, h) in heads.iter_mut().enumerate() {
            if h.is_empty() {
                *h = format!("column_{}", i + 1);
            }
            let base = h.clone();
            let mut n = 1;
            while !seen.insert(h.to_lowercase()) {
                n += 1;
                *h = format!("{base}_{n}");
            }
        }
        let rows = all.filter(|r| filled(r) > 0).collect();
        Rows { name: name.to_string(), heads, rows }
    }

    pub fn of_data(name: &str, ds: &Dataset) -> Self {
        let cell = |v: &Value| match v {
            Value::Null => String::new(),
            Value::Float(f) => f.to_string(),
            v => v.to_string(),
        };
        Rows {
            name: name.to_string(),
            heads: ds.fields.iter().map(|f| f.name.clone()).collect(),
            rows: ds.features.rows().map(|r| r.values().map(cell).collect()).collect(),
        }
    }

    fn at(&self, head: &str) -> Option<usize> {
        self.heads.iter().position(|h| h.eq_ignore_ascii_case(head.trim()))
    }

    fn column(&self, i: usize) -> impl Iterator<Item = &str> + Clone {
        self.rows.iter().map(move |r| r.get(i).map_or("", |t| t.trim()))
    }
}

/// A number as it is written in a table: `240,320.5`, `240 320.5`, `240320,5`.
pub fn number(t: &str) -> Option<f64> {
    let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    let t = if t.matches(',').count() == 1 && !t.contains('.') && t.rsplit(',').next().is_some_and(|d| d.len() != 3) {
        t.replace(',', ".")
    } else {
        t.replace(',', "")
    };
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A coordinate: a number, or degrees, minutes and seconds (`11°33'20.5"N`).
fn coordinate(t: &str) -> Option<f64> {
    if let Some(n) = number(t) {
        return Some(n);
    }
    let marked = t.contains(['°', 'º', '\'', '"', '′', '″', '’', '”']) || t.contains(|c: char| "NSEWnsew".contains(c));
    if !marked || t.chars().any(|c| c.is_alphabetic() && !"NSEWnsewº".contains(c)) {
        return None;
    }
    let parts: Vec<f64> =
        t.split(|c: char| !c.is_ascii_digit() && c != '.').filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().skip(1).any(|p| *p >= 60.0) {
        return None;
    }
    let v = parts.iter().zip([1.0, 60.0, 3600.0]).map(|(p, d)| p / d).sum::<f64>();
    let west = t.trim_start().starts_with('-') || t.contains(['S', 's', 'W', 'w']);
    Some(if west { -v } else { v })
}

/// Both of a place in one cell, latitude first as maps write it: `11.5563, 104.9282`.
fn both(t: &str) -> Option<(f64, f64)> {
    let (a, b) = t.split_once([',', ';']).or_else(|| t.trim().split_once(' '))?;
    let (a, b) = (coordinate(a.trim())?, coordinate(b.trim())?);
    // 240,320 is one number.
    (t.contains(['.', '°']) && a.abs() <= 180.0 && b.abs() <= 180.0).then_some(if a.abs() > 90.0 { (a, b) } else { (b, a) })
}

/// What the columns of a table are, for putting it on the map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guess {
    pub x: String,
    pub y: String,
    pub id: String,
    pub group: String,
    pub crs: u32,
}

/// The column of `t` whose heading is one of `names`, or begins or ends with one, and whose values
/// pass `ok`.
fn headed(t: &Rows, names: &[&str], ok: &dyn Fn(usize) -> bool) -> Option<usize> {
    let low: Vec<String> = t.heads.iter().map(|h| h.trim().to_lowercase()).collect();
    let words: Vec<Vec<&str>> = low.iter().map(|h| h.split(|c: char| c.is_whitespace() || "_-()/.".contains(c)).collect()).collect();
    let find = |f: &dyn Fn(usize, &str) -> bool| names.iter().find_map(|n| (0..low.len()).find(|i| f(*i, n) && ok(*i)));
    find(&|i, n| low.get(i).is_some_and(|h| h == n))
        .or_else(|| find(&|i, n| words.get(i).is_some_and(|w| w.contains(&n))))
        .or_else(|| find(&|i, n| n.chars().count() >= 3 && low.get(i).is_some_and(|h| h.contains(n))))
}

/// Tells a table's columns and its coordinates' system from their headings and values.
pub fn guess(t: &Rows) -> Guess {
    let share = |i: usize, f: &dyn Fn(&str) -> bool| {
        let all: Vec<&str> = t.column(i).filter(|c| !c.is_empty()).take(SAMPLE).collect();
        !all.is_empty() && all.iter().filter(|c| f(c)).count() * 10 >= all.len() * 8
    };
    let placed = |i: usize| share(i, &|c| coordinate(c).is_some());
    let mut out = Guess { crs: 32648, ..Guess::default() };
    let head = |i: Option<usize>| i.and_then(|i| t.heads.get(i)).cloned().unwrap_or_default();
    let x = headed(t, &["x", "easting", "east", "longitude", "long", "lon", "lng", "utm_x", "utmx", "e", "រយៈបណ្តោយ", "បណ្តោយ"], &placed);
    let y =
        headed(t, &["y", "northing", "north", "latitude", "lat", "utm_y", "utmy", "n", "រយៈទទឹង", "ទទឹង"], &|i| {
            Some(i) != x && placed(i)
        });
    match (x, y) {
        (Some(_), Some(_)) => (out.x, out.y) = (head(x), head(y)),
        _ => {
            if let Some(i) = (0..t.heads.len()).find(|i| share(*i, &|c| both(c).is_some())) {
                (out.x, out.y) = (head(Some(i)), head(Some(i)));
            } else {
                // Two columns of numbers as large as Cambodia's eastings and northings, or as
                // small as its degrees.
                let within = |i: usize, a: f64, b: f64| share(i, &|c| coordinate(c).is_some_and(|n| n >= a && n <= b));
                let find = |a: f64, b: f64| (0..t.heads.len()).find(|i| within(*i, a, b));
                let pair = |x: Option<usize>, y: Option<usize>| x.zip(y);
                if let Some((x, y)) =
                    pair(find(100_000.0, 900_000.0), find(1_000_000.0, 1_700_000.0)).or_else(|| pair(find(102.0, 108.0), find(9.0, 15.0)))
                {
                    (out.x, out.y) = (head(Some(x)), head(Some(y)));
                }
            }
        }
    }
    let used = |i: usize| t.heads.get(i).is_some_and(|h| *h == out.x || *h == out.y);
    let group = headed(
        t,
        &["parcel", "lot", "plot", "polygon", "poly", "group", "block", "farm", "field", "boundary", "ក្បាលដី", "ឡូត៍", "ប្លង់", "ដី"],
        &|i| {
            // Each of them has several corners.
            let all: Vec<&str> = t.column(i).filter(|c| !c.is_empty()).collect();
            let kinds: BTreeSet<&str> = all.iter().copied().collect();
            !used(i) && !kinds.is_empty() && kinds.len() * 3 <= all.len()
        },
    );
    let id = headed(
        t,
        &[
            "id",
            "point_id",
            "point",
            "pt",
            "pt_id",
            "no",
            "no.",
            "num",
            "number",
            "corner",
            "vertex",
            "station",
            "code",
            "name",
            "label",
            "ល.រ",
            "លរ",
            "ចំណុច",
            "លេខ",
        ],
        &|i| !used(i) && Some(i) != group,
    );
    (out.id, out.group) = (head(id), head(group));
    // Degrees, by their size.
    if let (Some(x), Some(y)) = (t.at(&out.x), t.at(&out.y))
        && (x == y
            || share(x, &|c| coordinate(c).is_some_and(|n| n.abs() <= 180.0))
                && share(y, &|c| coordinate(c).is_some_and(|n| n.abs() <= 180.0)))
    {
        out.crs = 4326;
    }
    out
}

/// An id's place in order: P2 before P10.
fn natural(t: &str) -> Vec<(u8, f64, String)> {
    let mut out = Vec::new();
    let mut rest = t.trim();
    while let Some(c) = rest.chars().next() {
        let digit = c.is_ascii_digit();
        let end = rest.find(|c: char| c.is_ascii_digit() != digit).unwrap_or(rest.len());
        let (a, b) = rest.split_at(end);
        out.push(if digit { (0, a.parse().unwrap_or(f64::MAX), String::new()) } else { (1, 0.0, a.to_lowercase()) });
        rest = b;
    }
    out
}

fn by_natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (natural(a), natural(b));
    for (x, y) in a.iter().zip(&b) {
        let o = x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then_with(|| x.2.cmp(&y.2));
        if o.is_ne() {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// Whether the closed boundary through `r` crosses itself.
fn crosses(r: &[Coord]) -> bool {
    let n = r.len();
    if !(4..=MAX_CORNERS).contains(&n) {
        return false;
    }
    let side = |a: Coord, b: Coord, c: Coord| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let at = |i: usize| r.get(i % n).copied().unwrap_or(Coord::new(0.0, 0.0));
    (0..n).any(|i| {
        let (a, b) = (at(i), at(i + 1));
        // Not the sides beside it.
        (i + 2..n).filter(|j| !(i == 0 && *j == n - 1)).any(|j| {
            let (c, d) = (at(j), at(j + 1));
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        })
    })
}

/// A corner: its row, its number, and its place as written.
#[derive(Clone, Debug)]
struct Corner {
    row: usize,
    id: String,
    at: Coord,
}

fn ordered(all: &[Corner], how: &str) -> Vec<Corner> {
    let mut v = all.to_vec();
    match how {
        "id" => v.sort_by(|a, b| by_natural(&a.id, &b.id).then(a.row.cmp(&b.row))),
        "around" => {
            let n = v.len().max(1) as f64;
            let (cx, cy) = (v.iter().map(|c| c.at.x).sum::<f64>() / n, v.iter().map(|c| c.at.y).sum::<f64>() / n);
            let turn = |c: &Corner| (c.at.x - cx).atan2(c.at.y - cy);
            v.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
        }
        _ => v.sort_by_key(|c| c.row),
    }
    // One written again to close the boundary, or twice by mistake.
    v.dedup_by(|a, b| a.at == b.at);
    if v.len() > 1 && v.first().map(|c| c.at) == v.last().map(|c| c.at) {
        v.pop();
    }
    v
}

fn source(s: &Session, p: &Json) -> Result<Rows, String> {
    if let Some(t) = ps(p, "text") {
        let (heads, rows) = rustgis_data::sheets::table_csv(t.as_bytes()).map_err(|e| e.to_string())?;
        return Ok(Rows { name: ps(p, "name").unwrap_or("Table").to_string(), heads, rows });
    }
    let t = super::edit::target(s, p)?;
    let name = match t {
        Target::Layer(id) => s.map().layer(id).map(|l| l.name.clone()),
        Target::Table(i) => s.project.tables.get(i).map(|t| t.name.clone()),
    };
    Ok(Rows::of_data(&name.unwrap_or_default(), data(s, t)?))
}

/// The type a column's values are of, a code beginning with a nought kept as text.
fn kind_of<'a>(values: impl Iterator<Item = &'a str> + Clone) -> FieldType {
    let all = values.filter(|t| !t.is_empty());
    let plain = |t: &str| !(t.len() > 1 && t.starts_with('0') && !t.starts_with("0.")) && !t.contains(char::is_whitespace);
    let any = all.clone().next().is_some();
    if !any {
        FieldType::Text
    } else if all.clone().all(|t| plain(t) && number(t).is_some()) {
        // A half anywhere makes them all decimals.
        let whole = all.clone().filter_map(number).all(|n| n.fract() == 0.0 && n.abs() < 9e15);
        if whole { FieldType::Integer } else { FieldType::Double }
    } else if all.clone().all(|t| typed(json!(t), FieldType::Date).is_ok_and(|v| !v.is_null())) {
        FieldType::Date
    } else {
        FieldType::Text
    }
}

fn held(t: &str, ty: FieldType) -> Value {
    match (ty, number(t)) {
        _ if t.is_empty() => Value::Null,
        (FieldType::Integer, Some(n)) if n.fract() == 0.0 && n.abs() < 9e15 => Value::Int(n as i64),
        // Not cut to a whole number.
        (FieldType::Integer, _) => Value::Null,
        (FieldType::Double, Some(n)) => Value::Float(n),
        _ => typed(json!(t), ty).unwrap_or(Value::Null),
    }
}

fn to_shapes(s: &mut Session, p: &Json) -> CmdResult {
    let t = source(s, p)?;
    let told = guess(&t);
    let pick = |k: &str, told: &str| -> Result<Option<usize>, String> {
        match ps(p, k) {
            Some("") => Ok(None),
            Some(h) => t.at(h).map(Some).ok_or_else(|| format!("no column '{h}'")),
            None => Ok(t.at(told)),
        }
    };
    let none = "which columns hold the coordinates? Give x and y";
    let (x, y) = (pick("x", &told.x)?.ok_or(none)?, pick("y", &told.y)?.ok_or(none)?);
    let (id, group) = (pick("id", &told.id)?, pick("group", &told.group)?);
    let code = match p.get("crs").filter(|c| !c.is_null()) {
        None => told.crs,
        Some(c) => c
            .as_u64()
            .or_else(|| c.as_str()?.to_uppercase().trim_start_matches("EPSG:").trim().parse().ok())
            .and_then(|c| u32::try_from(c).ok())
            .ok_or("crs is an EPSG code, as 32648")?,
    };
    let crs = Crs::from_epsg(code).ok_or_else(|| format!("EPSG:{code} isn't known"))?;
    let degrees = crs.is_geographic();
    let order = ps(p, "order").unwrap_or("auto");
    if !matches!(order, "auto" | "id" | "row" | "around") {
        return Err("order is \"auto\", \"id\", \"row\" or \"around\"".into());
    }
    let make: Vec<&str> = match p.get("make").and_then(Json::as_array) {
        Some(m) => m.iter().filter_map(Json::as_str).collect(),
        None => vec!["points", "lines", "polygons"],
    };
    if make.is_empty() || make.iter().any(|m| !matches!(*m, "points" | "lines" | "polygons")) {
        return Err("make is some of \"points\", \"lines\" and \"polygons\"".into());
    }
    let name = ps(p, "name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&t.name).to_string();
    let to = crs.to(Crs::LonLat)?;

    let mut corners = Vec::new();
    let mut skipped = 0;
    for (row, r) in t.rows.iter().enumerate() {
        let cell = |i: usize| r.get(i).map_or("", |t| t.trim());
        let at = if x == y { both(cell(x)) } else { coordinate(cell(x)).zip(coordinate(cell(y))) };
        match at {
            Some((a, b)) => {
                let id = id.map(cell).filter(|t| !t.is_empty()).map_or_else(|| (row + 1).to_string(), str::to_string);
                corners.push((group.map(cell).unwrap_or_default().to_string(), Corner { row, id, at: Coord::new(a, b) }));
            }
            None => skipped += 1,
        }
    }
    if corners.is_empty() {
        return Err("no row has two numbers in those columns".into());
    }
    // Easting and northing, or longitude and latitude, the wrong way round: a place must be on the
    // globe, and Cambodia's are told apart by their size.
    let share = |f: &dyn Fn(&Coord) -> bool| corners.iter().filter(|(_, c)| f(&c.at)).count() * 10 >= corners.len() * 9;
    let turned = x != y
        && if degrees {
            share(&|c| (9.0..=15.5).contains(&c.x) && (101.0..=109.0).contains(&c.y)) || share(&|c| c.y.abs() > 90.0 && c.x.abs() <= 90.0)
        } else {
            share(&|c| (900_000.0..=1_800_000.0).contains(&c.x) && (100_000.0..900_000.0).contains(&c.y))
        };
    if turned {
        for (_, c) in &mut corners {
            c.at = Coord::new(c.at.y, c.at.x);
        }
    }
    let place = |c: Coord| to.point(c).filter(|c| c.x.abs() <= 180.0 && c.y.abs() <= 90.0);
    let before = corners.len();
    corners.retain(|(_, c)| place(c.at).is_some());
    skipped += before - corners.len();
    if corners.is_empty() {
        return Err(format!("the coordinates name no place in EPSG:{code}: choose their coordinate system"));
    }
    let away =
        corners.iter().filter_map(|(_, c)| place(c.at)).filter(|c| !(101.5..=108.5).contains(&c.x) || !(9.0..=15.5).contains(&c.y)).count();
    let outside = away * 2 > corners.len();

    // Each parcel's, in the order met.
    let mut names: Vec<String> = Vec::new();
    let mut by: HashMap<String, Vec<Corner>> = HashMap::new();
    for (g, c) in corners {
        if !by.contains_key(&g) {
            names.push(g.clone());
        }
        by.entry(g).or_default().push(c);
    }
    let mut crossed = Vec::new();
    let mut few = Vec::new();
    let mut around = Vec::new();
    let mut shapes: Vec<(String, Vec<Corner>)> = Vec::new();
    for g in names {
        let Some(all) = by.remove(&g) else { continue };
        let ring = |how: &str| ordered(&all, how);
        let fine = |r: &Vec<Corner>| !crosses(&r.iter().map(|c| c.at).collect::<Vec<_>>());
        let title = if g.is_empty() { name.clone() } else { g.clone() };
        let v = if order == "auto" {
            let first = ring(if id.is_some() { "id" } else { "row" });
            if fine(&first) {
                first
            } else {
                let row = ring("row");
                if fine(&row) {
                    row
                } else {
                    around.push(title.clone());
                    ring("around")
                }
            }
        } else {
            ring(order)
        };
        if v.len() >= 3 && !fine(&v) {
            crossed.push(title.clone());
        }
        if v.len() < 3 {
            few.push(title.clone());
        }
        shapes.push((title, v));
    }

    // In metres: on the grid the corners were measured in, or on the globe for degrees.
    let lonlat = |c: &Corner| place(c.at).unwrap_or(c.at);
    let metres = |a: &Corner, b: &Corner| {
        if degrees { rustgis_geom::wgs84_length_m(&[lonlat(a), lonlat(b)]) } else { (a.at.x - b.at.x).hypot(a.at.y - b.at.y) }
    };
    let round = |v: f64, d: i32| (v * 10f64.powi(d)).round() / 10f64.powi(d);
    let mut parcels = Vec::new();
    let mut areas = Dataset::new(
        &name,
        GeometryType::Polygon,
        [
            ("parcel", FieldType::Text),
            ("points", FieldType::Integer),
            ("area_m2", FieldType::Double),
            ("area_ha", FieldType::Double),
            ("perim_m", FieldType::Double),
            ("epsg", FieldType::Integer),
        ]
        .map(|(n, t)| Field::new(n, t))
        .to_vec(),
    );
    let mut sides = Dataset::new(
        format!("{name} sides"),
        GeometryType::Polyline,
        [("parcel", FieldType::Text), ("from_id", FieldType::Text), ("to_id", FieldType::Text), ("dist_m", FieldType::Double)]
            .map(|(n, t)| Field::new(n, t))
            .to_vec(),
    );
    let closed = make.contains(&"polygons");
    for (title, v) in &shapes {
        let next = |i: usize| v.get((i + 1) % v.len());
        // An open line where no polygon is asked for.
        let last = if v.len() < 3 || !closed { v.len().saturating_sub(1) } else { v.len() };
        for (i, a) in v.iter().enumerate().take(last) {
            let Some(b) = next(i) else { continue };
            let cells = vec![
                Value::Text(title.clone()),
                Value::Text(a.id.clone()),
                Value::Text(b.id.clone()),
                Value::Float(round(metres(a, b), 2)),
            ];
            sides.push(Some(Geometry::Line(vec![vec![lonlat(a), lonlat(b)]])), cells);
        }
        if v.len() < 3 {
            continue;
        }
        let mut ring: Vec<Coord> = v.iter().map(&lonlat).collect();
        let m2 = if degrees {
            ring.first().copied().into_iter().for_each(|c| ring.push(c));
            rustgis_geom::wgs84_ring_perimeter_area_m2(&ring).1.abs()
        } else {
            let first = v.first().map_or(Coord::new(0.0, 0.0), |c| c.at);
            let doubled: f64 = v
                .iter()
                .enumerate()
                .filter_map(|(i, a)| Some((a.at, next(i)?.at)))
                .map(|(a, b)| (a.x - first.x) * (b.y - first.y) - (b.x - first.x) * (a.y - first.y))
                .sum();
            ring.first().copied().into_iter().for_each(|c| ring.push(c));
            doubled.abs() / 2.0
        };
        let around: f64 = v.iter().enumerate().filter_map(|(i, a)| Some(metres(a, next(i)?))).sum();
        let cells = vec![
            Value::Text(title.clone()),
            Value::Int(v.len() as i64),
            Value::Float(round(m2, 2)),
            Value::Float(round(m2, 0) / 10_000.0),
            Value::Float(round(around, 2)),
            Value::Int(i64::from(code)),
        ];
        areas.push(Some(Geometry::Polygon(vec![vec![ring]])), cells);
        parcels.push(json!({"parcel": title, "points": v.len(), "area_ha": round(m2, 0) / 10_000.0, "perim_m": round(around, 2)}));
    }
    let mut fields = vec![Field::new("seq", FieldType::Integer)];
    let mut heads: Vec<(usize, FieldType)> = Vec::new();
    for (i, h) in t.heads.iter().enumerate() {
        let mut h = h.clone();
        while fields.iter().any(|f| f.name.eq_ignore_ascii_case(&h)) {
            h.push('_');
        }
        let ty = kind_of(t.column(i));
        fields.push(Field::new(h, ty));
        heads.push((i, ty));
    }
    let mut dots = Dataset::new(format!("{name} points"), GeometryType::Point, fields);
    let mut points = 0;
    for (_, v) in &shapes {
        for (i, c) in v.iter().enumerate() {
            let row = t.rows.get(c.row);
            let mut cells = vec![Value::Int(i as i64 + 1)];
            cells.extend(heads.iter().map(|(h, ty)| held(row.and_then(|r| r.get(*h)).map_or("", |t| t.trim()), *ty)));
            dots.push(Some(Geometry::Point(lonlat(c))), cells);
            points += 1;
        }
    }

    let mut layers = Vec::new();
    let quoted = |f: &str| format!("\"{}\"", f.replace('"', "\"\""));
    let mut add = |s: &mut Session, ds: Dataset, color: &str, label: &str, style: Json| -> Result<(), String> {
        if ds.features.is_empty() {
            return Ok(());
        }
        let id = super::layer::add_dataset(s, ds);
        s.run_part("layer.color", &json!({"layer": id, "color": color}))?;
        s.run_part("labels.by", &json!({"layer": id, "text": label}))?;
        s.run_part("labels.enable", &json!({"layer": id, "on": true}))?;
        let mut style = style;
        style["layer"] = json!(id);
        s.run_part("labels.style", &style)?;
        layers.push(json!({"layer": id, "name": s.map().layer(id).map(|l| l.name.clone())}));
        Ok(())
    };
    if closed {
        let label = "\"parcel\" || ': ' || \"area_ha\" || ' ha'";
        add(s, areas, "#F2C14E66", label, json!({"size": 11, "color": "#5A3E00", "halo": true, "bold": true}))?;
    }
    if make.contains(&"lines") {
        add(s, sides, "#C0392B", "\"dist_m\" || ' m'", json!({"size": 9, "color": "#C0392B", "halo": true}))?;
        // Beside each side (the layer just added), not over its corner's number.
        s.run_part("labels.placement", &json!({"position": "parallel", "lineOffset": 3, "otherPositions": true}))?;
    }
    if make.contains(&"points") {
        let field = id.and_then(|i| dots.fields.get(i + 1)).map_or_else(|| "seq".to_string(), |f| f.name.clone());
        add(s, dots, "#1F6FEB", &quoted(&field), json!({"size": 10, "color": "#1F3A5F", "halo": true}))?;
    }
    if layers.is_empty() {
        return Err("a polygon needs three corners or more: no parcel has them".into());
    }
    if let Some(id) = layers.first().and_then(|l| l["layer"].as_u64()) {
        s.run_part("layer.zoomTo", &json!({"layer": id}))?;
    }
    Ok(json!({
        "layers": layers, "points": points, "parcels": parcels, "skipped": skipped, "crs": code, "swapped": turned, "outside": outside,
        "crossed": crossed, "fewCorners": if closed { few } else { Vec::new() }, "around": around,
    }))
}

// ---------------------------------------------------------------------------------------------
// Join.

/// A name or code as compared: without case, spaces, marks not seen, and a number's noughts.
fn key(t: &str) -> String {
    let t = super::xlsform::norm(t);
    match t.parse::<f64>() {
        Ok(n) if n.is_finite() => n.to_string(),
        _ => t.chars().filter(|c| !c.is_whitespace()).collect(),
    }
}

/// How two tables match.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Match {
    pub by: String,
    pub theirs: String,
    /// Rows here that have one there, of how many.
    pub matched: usize,
    pub of: usize,
    /// Names there more than once: the first is taken.
    pub twice: usize,
    pub only_here: Vec<String>,
    pub only_there: Vec<String>,
}

/// How `with` matches `here`, by the columns given or the two that match the most rows.
pub fn matching(here: &Rows, with: &Rows, by: Option<&str>, theirs: Option<&str>) -> Option<Match> {
    let pick = |t: &Rows, h: Option<&str>| -> Option<Vec<usize>> {
        match h.filter(|h| !h.is_empty()) {
            Some(h) => t.at(h).map(|i| vec![i]),
            None => Some((0..t.heads.len()).collect()),
        }
    };
    let (a, b) = (pick(here, by)?, pick(with, theirs)?);
    let given = a.len() == 1 && b.len() == 1;
    let keys = |t: &Rows, i: usize| t.column(i).filter(|c| !c.is_empty()).map(key).take(SAMPLE).collect::<Vec<_>>();
    let there: Vec<(usize, BTreeSet<String>)> = b
        .into_iter()
        .filter_map(|i| {
            let all = keys(with, i);
            let set: BTreeSet<String> = all.iter().cloned().collect();
            // One that names its rows apart.
            (given || !set.is_empty() && set.len() * 10 >= all.len() * 8).then_some((i, set))
        })
        .collect();
    let mut best: Option<(usize, usize, (usize, bool, usize))> = None;
    for i in a {
        let mine = keys(here, i);
        for (j, set) in &there {
            let n = mine.iter().filter(|k| set.contains(*k)).count();
            let same = here.heads.get(i).zip(with.heads.get(*j)).is_some_and(|(a, b)| key(a) == key(b));
            // More rows; then headings alike; then more names told apart.
            let kinds = mine.iter().filter(|k| set.contains(*k)).collect::<BTreeSet<_>>().len();
            // A few numbers alike by chance are no match.
            let enough = given || n * 2 >= mine.len().min(set.len()) && kinds > 0;
            let score = (n, same, kinds);
            if enough && best.is_none_or(|b| score > b.2) {
                best = Some((i, *j, score));
            }
        }
    }
    let (i, j, _) = best?;
    let mut set: BTreeMap<String, usize> = BTreeMap::new();
    for k in with.column(j).filter(|c| !c.is_empty()).map(key) {
        *set.entry(k).or_default() += 1;
    }
    let mut out = Match {
        by: here.heads.get(i).cloned().unwrap_or_default(),
        theirs: with.heads.get(j).cloned().unwrap_or_default(),
        of: here.rows.len(),
        twice: set.values().filter(|n| **n > 1).count(),
        ..Match::default()
    };
    let mut met = BTreeSet::new();
    let mut lost = BTreeSet::new();
    for c in here.column(i) {
        let k = key(c);
        if !c.is_empty() && set.contains_key(&k) {
            out.matched += 1;
            met.insert(k);
        } else if lost.insert(k) && out.only_here.len() < MAX_SAID {
            out.only_here.push(if c.is_empty() { "–".into() } else { c.to_string() });
        }
    }
    for c in with.column(j).filter(|c| !c.is_empty()) {
        if met.insert(key(c)) && out.only_there.len() < MAX_SAID {
            out.only_there.push(c.to_string());
        }
    }
    Some(out)
}

fn join(s: &mut Session, p: &Json) -> CmdResult {
    editing_on(s)?;
    let t = write_target(s, p)?;
    let with = match p.get("with").filter(|w| w.is_object()) {
        Some(w) => source(s, w)?,
        None if p.get("text").is_some() => source(s, &json!({"text": p["text"]}))?,
        None => return Err("give the table to join: with, or text".into()),
    };
    let here = Rows::of_data("", data(s, t)?);
    let m = matching(&here, &with, ps(p, "by"), ps(p, "theirs")).ok_or("no two columns match: choose by and theirs")?;
    if m.matched == 0 {
        return Err(format!("no value of {} is in {}", m.by, m.theirs));
    }
    let (i, j) = (here.at(&m.by).ok_or("no such field")?, with.at(&m.theirs).ok_or("no such column")?);
    let mut first: HashMap<String, usize> = HashMap::new();
    for (r, c) in with.column(j).enumerate().filter(|(_, c)| !c.is_empty()) {
        first.entry(key(c)).or_insert(r);
    }
    let rows: Vec<Option<usize>> = here.column(i).map(|c| if c.is_empty() { None } else { first.get(&key(c)).copied() }).collect();
    let bring: Vec<usize> = match p.get("columns").and_then(Json::as_array) {
        Some(c) => {
            c.iter().filter_map(Json::as_str).map(|h| with.at(h).ok_or_else(|| format!("no column '{h}'"))).collect::<Result<_, _>>()?
        }
        None => (0..with.heads.len()).filter(|c| *c != j).collect(),
    };
    if bring.is_empty() {
        return Err("choose the columns to bring".into());
    }
    let update = p.get("update") == Some(&json!(true));
    let mut fields = Vec::new();
    for c in bring {
        let head = with.heads.get(c).cloned().unwrap_or_default();
        let found = data(s, t)?.field_index(&head).filter(|f| update && *f != i);
        let ds = data_mut(s, t)?;
        let at = match found {
            Some(f) => f,
            None => {
                let mut name = head.clone();
                let mut n = 1;
                while ds.field_index(&name).is_some() {
                    n += 1;
                    name = format!("{head}_{n}");
                }
                ds.fields.push(Field::new(name, kind_of(with.column(c))));
                ds.features.try_add_columns(1, Value::Null, || Ok::<(), String>(()))?;
                ds.fields.len() - 1
            }
        };
        let (ty, name) = ds.fields.get(at).map(|f| (f.ty, f.name.clone())).ok_or("no field")?;
        let values = rows
            .iter()
            .enumerate()
            .filter_map(|(r, w)| Some((r, held(with.rows.get((*w)?)?.get(c).map_or("", |t| t.trim()), ty))))
            .collect();
        super::tabletools::write_column(s, t, at, values, "Join Table")?;
        fields.push(name);
    }
    Ok(json!({
        "by": m.by, "theirs": m.theirs, "matched": m.matched, "rows": m.of, "twice": m.twice, "fields": fields,
        "onlyHere": m.only_here, "onlyThere": m.only_there,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    const LOTS: &str = "Lot,Point,X,Y\nA,1,500000,1270000\nA,2,500100,1270000\nA,10,500000,1270100\nA,3,500100,1270100\n\
                        B,1,500200,1270000\nB,2,500300,1270000\nB,3,500300,1270050\nB,4,500200,1270050\nB,5,500200,1270000\nC,1,x,1\n";

    fn value(s: &Session, layer: &str, row: usize, field: &str) -> String {
        let d = &s.map().layer_by_name(layer).unwrap().dataset;
        d.features.value(row, d.field_index(field).unwrap()).to_string()
    }

    #[test]
    fn corners_make_parcels() {
        let mut s = Session::new(Project::default());
        let r = s.run("table.toShapes", &json!({"text": LOTS, "name": "Survey"})).unwrap();
        assert_eq!((&r["crs"], &r["skipped"], &r["swapped"], &r["outside"]), (&json!(32648), &json!(1), &json!(false), &json!(false)));
        assert_eq!(r["layers"].as_array().unwrap().len(), 3);
        // 1, 2, 3, 10: a hectare; and one closed by its first corner again.
        assert_eq!((value(&s, "Survey", 0, "area_ha").as_str(), value(&s, "Survey", 1, "points").as_str()), ("1", "4"));
        assert_eq!(value(&s, "Survey", 1, "area_m2"), "5000");
        assert_eq!((value(&s, "Survey sides", 2, "from_id").as_str(), value(&s, "Survey sides", 2, "dist_m").as_str()), ("3", "100"));
        assert_eq!(value(&s, "Survey points", 3, "Point"), "10");
        // On the ground: 105 degrees east is the middle of the zone.
        let ds = &s.map().layer_by_name("Survey points").unwrap().dataset;
        let e = ds.geometry_to_lonlat(ds.features.geometry(0).unwrap()).unwrap().extent();
        assert!((e.min_x - 105.0).abs() < 1e-6 && (e.min_y - 11.487).abs() < 0.01, "{e:?}");
    }

    #[test]
    fn columns_are_told_by_their_values() {
        let t = |rows: &[&[&str]]| Rows::of_sheet("t", rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect());
        // Under a title; the wrong way round.
        let g =
            t(&[&["Land survey", "", ""], &["", "", ""], &["No", "E", "N"], &["1", "500,100.5", "1,270,000"], &["2", "500200", "1270000"]]);
        assert_eq!(g.heads, ["No", "E", "N"]);
        assert_eq!(guess(&g), Guess { x: "E".into(), y: "N".into(), id: "No".into(), group: String::new(), crs: 32648 });
        let g = guess(&t(&[&["name", "GPS"], &["a", "11.5563, 104.9282"], &["b", "11.6, 104.8"]]));
        assert_eq!((g.x.as_str(), g.y.as_str(), g.crs), ("GPS", "GPS", 4326));
        let g = guess(&t(&[&["a", "b"], &["212000", "1500000"], &["212100", "1500100"]]));
        assert_eq!((g.x.as_str(), g.y.as_str()), ("a", "b"));
        assert_eq!(
            (number("240,320.5"), number("240320,5"), number("1,270,000"), number("500,100")),
            (Some(240_320.5), Some(240_320.5), Some(1_270_000.0), Some(500_100.0))
        );
        assert!(
            (coordinate("11°30'36\"N").unwrap() - 11.51).abs() < 1e-9 && coordinate("house").is_none() && coordinate("5 Nov").is_none()
        );
        let mut s = Session::new(Project::default());
        let r = s.run("table.toShapes", &json!({"text": "x,y\n1270000,500000\n1270000,500100\n1270100,500100\n"})).unwrap();
        assert_eq!((&r["swapped"], &r["outside"], &r["parcels"][0]["area_ha"]), (&json!(true), &json!(false), &json!(0.5)));
    }

    #[test]
    fn a_crossed_boundary_is_put_in_order() {
        let mut s = Session::new(Project::default());
        let text = "x,y\n500000,1270000\n500100,1270100\n500100,1270000\n500000,1270100\n";
        let r = s.run("table.toShapes", &json!({"text": text, "make": ["polygons"]})).unwrap();
        assert_eq!((r["around"].as_array().unwrap().len(), &r["parcels"][0]["area_ha"]), (1, &json!(1.0)));
        let r = s.run("table.toShapes", &json!({"text": text, "order": "row"})).unwrap();
        assert_eq!(r["crossed"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_table_is_joined() {
        let mut s = Session::new(Project::default());
        s.run("form.sample", &json!({})).unwrap();
        s.run("edit.enable", &json!({"on": true})).unwrap();
        let text = "Income,Household,code\n120,hh-001,01\n90.5,HH-003,02\n70,HH-009,03\n";
        let r = s.run("table.join", &json!({"layer": "Households", "text": text})).unwrap();
        assert_eq!((&r["by"], &r["theirs"], &r["matched"], &r["rows"]), (&json!("hh_id"), &json!("Household"), &json!(2), &json!(3)));
        assert_eq!((&r["onlyHere"], &r["onlyThere"]), (&json!(["HH-002"]), &json!(["HH-009"])));
        assert_eq!((value(&s, "Households", 0, "Income").as_str(), value(&s, "Households", 2, "code").as_str()), ("120", "02"));
        // Again, into the same fields.
        let text = "Household,Income\nHH-001,130\n";
        let r = s.run("table.join", &json!({"layer": "Households", "text": text, "update": true})).unwrap();
        assert_eq!((&r["fields"], value(&s, "Households", 0, "Income").as_str()), (&json!(["Income"]), "130"));
        assert_eq!(value(&s, "Households", 2, "Income"), "90.5");
        assert!(s.run("table.join", &json!({"layer": "Households", "text": "a,b\nq,777\n"})).is_err());
    }
}
