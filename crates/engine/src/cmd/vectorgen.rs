//! Vector geometry tools: a grid of squares or hexagons, Thiessen (Voronoi) polygons, random
//! points, multipart features split into single parts, and lines densified or smoothed. Each
//! reads a layer in longitude and latitude and adds its result as a new layer.
//!
//! Distances are in metres, measured on a local flat projection at the data's middle latitude
//! (one degree of latitude 111,320 m, of longitude that times the cosine of the latitude): close
//! enough for the district and province sizes these tools are for.

use serde_json::{Value, json};

use super::{ps, uint};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        // Runs here: refused past 100,000 cells.
        C::new("analysis.grid", "Create Grid (Squares or Hexagons)", "Analyze › Geoprocessing", grid)
            .inputs(layer_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer"?: a layer whose extent the grid covers, "extent"?: [west, south, east, north] degrees (in place of layer), "size": metres (a square's side, a hexagon's width across its flats), "shape"?: "square" (default)|"hexagon", "name"?: output layer} → a polygon layer of the cells: id, row, col"#),
        // Runs here: refused past 5,000 points.
        C::new("analysis.voronoi", "Thiessen (Voronoi) Polygons", "Analyze › Geoprocessing", voronoi)
            .inputs(layer_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": point layer, "name"?: output layer} → a polygon layer: each point's area, the places nearer it than any other point, within the points' extent and a margin; the point's attributes"#),
        // Runs here: refused past 100,000 points.
        C::new("analysis.randomPoints", "Random Points", "Analyze › Geoprocessing", random_points)
            .inputs(layer_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer"?: polygon layer (the points fall inside its polygons), "extent"?: [west, south, east, north] degrees (in place of layer), "count"?: n (default 100), "perFeature"?: true (count in each polygon, else in all of them together), "seed"?: n (the same seed, the same points), "name"?: output layer} → a point layer: id, and the polygon's attributes"#),
        // Runs here, as the tools above: a pass over at most 200,000 features.
        C::new("analysis.singleparts", "Multipart To Singlepart", "Analyze › Geoprocessing", singleparts)
            .inputs(layer_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": layer, "name"?: output layer} → each part of each multipart feature a feature of its own, with its attributes and part (from 1)"#),
        C::new("analysis.densify", "Densify", "Analyze › Geoprocessing", densify)
            .inputs(layer_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": line or polygon layer, "every": metres (the longest a segment may be), "name"?: output layer} → the features with vertices added along each segment longer than every"#),
        C::new("analysis.smooth", "Smooth Lines and Polygons", "Analyze › Geoprocessing", smooth)
            .inputs(layer_input)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": line or polygon layer, "iterations"?: 1..5 (default 2; each cuts every corner, as Chaikin's method), "name"?: output layer} → the features with their corners rounded; a line's ends stay where they are"#),
    ]
}

fn layer_input(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), ps(p, "layer"))
}

/// The most features a tool here reads.
const MOST_FEATURES: usize = 200_000;

/// A layer's features as GeoJSON, in longitude and latitude.
fn features(s: &Session, p: &Value) -> Result<(String, Vec<Value>), String> {
    let name = ps(p, "layer").ok_or("layer is required")?;
    let l = s.map().layer_by_name(name).ok_or_else(|| format!("no layer {name}"))?;
    if l.is_raster() {
        return Err(format!("{name} is a raster: these tools read vector layers"));
    }
    let n = l.dataset.features.len();
    if n > MOST_FEATURES {
        return Err(format!("{name} has {n} features; these tools read {MOST_FEATURES} at most: select or clip fewer first"));
    }
    let mut buf = Vec::new();
    rustgis_data::io::write_geojson_in_lonlat(&l.dataset, &mut buf).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
    let list = v.get("features").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok((l.name.clone(), list))
}

/// Adds `features` as a new layer named `name` (or `default`).
fn add(s: &mut Session, p: &Value, default: String, features: Vec<Value>, what: &str) -> CmdResult {
    let layer = super::imagery::name(p, default)?;
    let n = features.len();
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out[what] = json!(n);
    Ok(out)
}

/// Every coordinate of a geometry, flattened.
fn coords(g: &Value, out: &mut Vec<[f64; 2]>) {
    match g {
        Value::Array(a) if a.len() >= 2 && a.iter().take(2).all(Value::is_number) => {
            if let (Some(x), Some(y)) = (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64))
                && x.is_finite()
                && y.is_finite()
            {
                out.push([x, y]);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| coords(x, out)),
        Value::Object(o) => {
            if let Some(c) = o.get("coordinates") {
                coords(c, out);
            }
            if let Some(gs) = o.get("geometries") {
                coords(gs, out);
            }
        }
        _ => {}
    }
}

fn extent_of(points: &[[f64; 2]]) -> Option<[f64; 4]> {
    let mut e = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for q in points {
        e = [e[0].min(q[0]), e[1].min(q[1]), e[2].max(q[0]), e[3].max(q[1])];
    }
    e[0].is_finite().then_some(e)
}

/// The extent asked for: `extent`, else the layer's.
fn extent_param(s: &Session, p: &Value) -> Result<[f64; 4], String> {
    if let Some(a) = p.get("extent").and_then(Value::as_array) {
        let v: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
        if let [w, so, e, n] = v[..]
            && w < e
            && so < n
            && [w, so, e, n].iter().all(|x| x.is_finite())
        {
            return Ok([w.max(-180.0), so.max(-85.0), e.min(180.0), n.min(85.0)]);
        }
        return Err("extent is [west, south, east, north] in degrees".into());
    }
    let (_, fs) = features(s, p)?;
    let mut pts = Vec::new();
    for f in &fs {
        if let Some(g) = f.get("geometry") {
            coords(g, &mut pts);
        }
    }
    extent_of(&pts).ok_or_else(|| "the layer has no coordinates".to_string())
}

/// Metres a degree of longitude and of latitude at latitude `lat`.
fn metres_per_degree(lat: f64) -> (f64, f64) {
    (111_320.0 * lat.to_radians().cos().max(0.01), 111_320.0)
}

fn round7(x: f64) -> f64 {
    (x * 1e7).round() / 1e7
}

fn grid(s: &mut Session, p: &Value) -> CmdResult {
    const MOST: usize = 100_000;
    let size = super::f(p, "size").ok_or("size (metres) is required")?;
    if !(size.is_finite() && size > 0.0) {
        return Err("size is a length in metres, more than 0".into());
    }
    let hex = ps(p, "shape") == Some("hexagon");
    let e = extent_param(s, p)?;
    let (mx, my) = metres_per_degree((e[1] + e[3]) / 2.0);
    let (dx, dy) = (size / mx, size / my);
    let mut cells = Vec::new();
    if hex {
        // Flat-topped rows: width across the flats `size`, rows `size` apart, every other one
        // half a cell across.
        let w = dx / 3f64.sqrt() * 2.0; // corner to corner, in degrees of longitude
        let col_step = w * 0.75;
        let (cols, rows) = (((e[2] - e[0]) / col_step).ceil() as usize + 1, ((e[3] - e[1]) / dy).ceil() as usize + 1);
        if cols.saturating_mul(rows) > MOST {
            return Err(format!("{cols} × {rows} hexagons; this makes {MOST} at most: make them larger"));
        }
        for c in 0..cols {
            for r in 0..rows {
                let cx = e[0] + c as f64 * col_step;
                let cy = e[1] + r as f64 * dy + if c % 2 == 1 { dy / 2.0 } else { 0.0 };
                let ring: Vec<[f64; 2]> = (0..=6)
                    .map(|k| {
                        let a = (60.0 * (k % 6) as f64).to_radians();
                        [round7(cx + w / 2.0 * a.cos()), round7(cy + dy / 2.0 * a.sin() * 2.0 / 3f64.sqrt())]
                    })
                    .collect();
                cells.push((r, c, ring));
            }
        }
    } else {
        let (cols, rows) = (((e[2] - e[0]) / dx).ceil().max(1.0) as usize, ((e[3] - e[1]) / dy).ceil().max(1.0) as usize);
        if cols.saturating_mul(rows) > MOST {
            return Err(format!("{cols} × {rows} cells; this makes {MOST} at most: make them larger"));
        }
        for r in 0..rows {
            for c in 0..cols {
                let (x0, y0) = (e[0] + c as f64 * dx, e[1] + r as f64 * dy);
                let ring = [[x0, y0], [x0 + dx, y0], [x0 + dx, y0 + dy], [x0, y0 + dy], [x0, y0]]
                    .into_iter()
                    .map(|q| [round7(q[0]), round7(q[1])])
                    .collect();
                cells.push((r, c, ring));
            }
        }
    }
    let features: Vec<Value> = cells
        .into_iter()
        .enumerate()
        .map(|(i, (r, c, ring))| {
            json!({"type": "Feature", "properties": {"id": i + 1, "row": r + 1, "col": c + 1}, "geometry": {"type": "Polygon", "coordinates": [ring]}})
        })
        .collect();
    let default = if hex { "Hexagon Grid" } else { "Grid" };
    add(s, p, default.to_string(), features, "cells")
}

/// The convex polygon `poly` less what lies on the far side of the line half way between `a` and
/// `b` from `a` (Sutherland and Hodgman's clipping by one half-plane).
fn clip_half(poly: &[[f64; 2]], a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let n = [b[0] - a[0], b[1] - a[1]];
    let side = |q: [f64; 2]| (q[0] - m[0]) * n[0] + (q[1] - m[1]) * n[1];
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, &q) in poly.iter().enumerate() {
        let r = poly[(i + 1) % poly.len()];
        let (sq, sr) = (side(q), side(r));
        if sq <= 0.0 {
            out.push(q);
        }
        if (sq <= 0.0) != (sr <= 0.0) {
            let t = sq / (sq - sr);
            out.push([q[0] + (r[0] - q[0]) * t, q[1] + (r[1] - q[1]) * t]);
        }
    }
    out
}

fn voronoi(s: &mut Session, p: &Value) -> CmdResult {
    const MOST: usize = 5_000;
    let (name, fs) = features(s, p)?;
    let mut sites: Vec<([f64; 2], Value)> = Vec::new();
    for f in &fs {
        let g = f.get("geometry");
        if g.and_then(|g| g.get("type")).and_then(Value::as_str) != Some("Point") {
            continue;
        }
        let mut pts = Vec::new();
        if let Some(g) = g {
            coords(g, &mut pts);
        }
        if let Some(q) = pts.first() {
            sites.push((*q, f.get("properties").cloned().unwrap_or(Value::Null)));
        }
    }
    if sites.len() < 2 {
        return Err(format!("{name} needs two points or more"));
    }
    if sites.len() > MOST {
        return Err(format!("{name} has {} points; this makes the polygons of {MOST} at most", sites.len()));
    }
    let all: Vec<[f64; 2]> = sites.iter().map(|x| x.0).collect();
    let e = extent_of(&all).ok_or("no points")?;
    let pad = ((e[2] - e[0]).max(e[3] - e[1]) * 0.05).max(1e-4);
    let (mx, my) = metres_per_degree((e[1] + e[3]) / 2.0);
    // On the flat projection, so the lines between points are halfway in metres.
    let to = |q: [f64; 2]| [(q[0] - e[0]) * mx, (q[1] - e[1]) * my];
    let back = |q: [f64; 2]| [round7(q[0] / mx + e[0]), round7(q[1] / my + e[1])];
    let frame = [to([e[0] - pad, e[1] - pad]), to([e[2] + pad, e[1] - pad]), to([e[2] + pad, e[3] + pad]), to([e[0] - pad, e[3] + pad])];
    let flat: Vec<[f64; 2]> = all.iter().map(|q| to(*q)).collect();
    let mut out = Vec::with_capacity(sites.len());
    let mut dupes = 0usize;
    for (i, (_, props)) in sites.iter().enumerate() {
        if i % 64 == 0 && rustgis_analysis::control::stop_requested() {
            return Err(rustgis_analysis::control::CANCELLED.to_string());
        }
        let a = flat[i];
        let mut cell = frame.to_vec();
        // Nearest first, so the cell shrinks early and the rest are quick to rule out.
        let mut order: Vec<usize> = (0..flat.len()).filter(|j| *j != i).collect();
        order.sort_by(|x, y| {
            let d = |k: usize| (flat[k][0] - a[0]).powi(2) + (flat[k][1] - a[1]).powi(2);
            d(*x).total_cmp(&d(*y))
        });
        let mut same = false;
        for j in order {
            let b = flat[j];
            let d2 = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
            if d2 == 0.0 {
                // The same place twice: the first of them takes the cell.
                same = j < i;
                if same {
                    break;
                }
                continue;
            }
            // A point farther than twice the cell's farthest corner can't cut it.
            let reach = cell.iter().map(|q| (q[0] - a[0]).powi(2) + (q[1] - a[1]).powi(2)).fold(0.0, f64::max);
            if d2 > 4.0 * reach {
                break;
            }
            cell = clip_half(&cell, a, b);
            if cell.len() < 3 {
                break;
            }
        }
        if same {
            dupes += 1;
            continue;
        }
        if cell.len() < 3 {
            continue;
        }
        let mut ring: Vec<[f64; 2]> = cell.iter().map(|q| back(*q)).collect();
        if let Some(first) = ring.first().copied() {
            ring.push(first);
        }
        out.push(json!({"type": "Feature", "properties": props, "geometry": {"type": "Polygon", "coordinates": [ring]}}));
    }
    if dupes > 0 {
        s.notify(format!("Thiessen polygons: {dupes} point(s) at the same place as another left out"), false);
    }
    add(s, p, format!("{name} Thiessen"), out, "polygons")
}

/// Whether `q` is inside a polygon's rings (the first its outline, the rest holes): the
/// even-odd rule.
fn inside(rings: &[Vec<[f64; 2]>], q: [f64; 2]) -> bool {
    let mut yes = false;
    for ring in rings {
        for w in ring.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                yes = !yes;
            }
        }
    }
    yes
}

/// A polygon or multipolygon's polygons, each as its rings.
fn polygons(g: &Value) -> Vec<Vec<Vec<[f64; 2]>>> {
    let ring = |r: &Value| -> Vec<[f64; 2]> {
        let mut pts = Vec::new();
        coords(r, &mut pts);
        pts
    };
    let poly = |p: &Value| -> Vec<Vec<[f64; 2]>> { p.as_array().map(|rs| rs.iter().map(ring).collect()).unwrap_or_default() };
    match (g.get("type").and_then(Value::as_str), g.get("coordinates")) {
        (Some("Polygon"), Some(c)) => vec![poly(c)],
        (Some("MultiPolygon"), Some(Value::Array(ps))) => ps.iter().map(poly).collect(),
        _ => Vec::new(),
    }
}

/// A small, seeded random number generator (xorshift64*): the same seed, the same points.
struct Rng(u64);

impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn random_points(s: &mut Session, p: &Value) -> CmdResult {
    const MOST: usize = 100_000;
    let count = uint(p, "count").map_or(100, |n| n as usize);
    let per = p.get("perFeature").and_then(Value::as_bool) == Some(true);
    let mut rng = Rng(uint(p, "seed").unwrap_or(0x9E37_79B9_7F4A_7C15) | 1);
    // The areas to fill: the layer's polygons (with their attributes), or the extent.
    let mut areas: Vec<(Vec<Vec<[f64; 2]>>, Value)> = Vec::new();
    let default;
    if ps(p, "layer").is_some() && p.get("extent").is_none() {
        let (name, fs) = features(s, p)?;
        for f in &fs {
            let props = f.get("properties").cloned().unwrap_or(Value::Null);
            for poly in f.get("geometry").map(polygons).unwrap_or_default() {
                areas.push((poly, props.clone()));
            }
        }
        if areas.is_empty() {
            return Err(format!("{name} has no polygons to put points in"));
        }
        default = format!("{name} Random Points");
    } else {
        let e = extent_param(s, p)?;
        areas.push((vec![vec![[e[0], e[1]], [e[2], e[1]], [e[2], e[3]], [e[0], e[3]], [e[0], e[1]]]], Value::Null));
        default = "Random Points".to_string();
    }
    let total = if per { count.saturating_mul(areas.len()) } else { count };
    if total > MOST {
        return Err(format!("{total} points; this makes {MOST} at most"));
    }
    // Points shared among the polygons by their size (their boxes' area, near enough).
    let boxes: Vec<[f64; 4]> =
        areas.iter().map(|(rings, _)| extent_of(rings.first().map_or(&[][..], |r| r.as_slice())).unwrap_or([0.0; 4])).collect();
    let weights: Vec<f64> = boxes.iter().map(|b| ((b[2] - b[0]) * (b[3] - b[1])).max(0.0)).collect();
    let sum: f64 = weights.iter().sum();
    let mut out = Vec::with_capacity(total);
    let mut missed = 0usize;
    let place = |k: usize, rng: &mut Rng, out: &mut Vec<Value>| -> bool {
        let (rings, props) = &areas[k];
        let b = boxes[k];
        for _ in 0..1000 {
            let q = [b[0] + rng.uniform() * (b[2] - b[0]), b[1] + rng.uniform() * (b[3] - b[1])];
            if inside(rings, q) {
                let mut pr = props.as_object().cloned().unwrap_or_default();
                pr.insert("id".into(), json!(out.len() + 1));
                out.push(json!({"type": "Feature", "properties": pr, "geometry": {"type": "Point", "coordinates": [round7(q[0]), round7(q[1])]}}));
                return true;
            }
        }
        false
    };
    if per {
        for k in 0..areas.len() {
            for _ in 0..count {
                if !place(k, &mut rng, &mut out) {
                    missed += 1;
                }
            }
        }
    } else {
        for _ in 0..count {
            let mut t = rng.uniform() * sum;
            let mut k = 0;
            while k + 1 < weights.len() && t > weights[k] {
                t -= weights[k];
                k += 1;
            }
            if !place(k, &mut rng, &mut out) {
                missed += 1;
            }
        }
    }
    if missed > 0 {
        s.notify(format!("Random points: {missed} point(s) could not be placed (polygons too thin to hit)"), false);
    }
    add(s, p, default, out, "points")
}

fn singleparts(s: &mut Session, p: &Value) -> CmdResult {
    let (name, fs) = features(s, p)?;
    let mut out = Vec::new();
    for f in &fs {
        let props = f.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
        let g = f.get("geometry").cloned().unwrap_or(Value::Null);
        let single = match g.get("type").and_then(Value::as_str) {
            Some("MultiPoint") => Some("Point"),
            Some("MultiLineString") => Some("LineString"),
            Some("MultiPolygon") => Some("Polygon"),
            _ => None,
        };
        let parts: Vec<Value> = match (single, g.get("coordinates").and_then(Value::as_array)) {
            (Some(t), Some(cs)) => cs.iter().map(|c| json!({"type": t, "coordinates": c})).collect(),
            _ => vec![g],
        };
        for (k, part) in parts.into_iter().enumerate() {
            let mut pr = props.clone();
            pr.insert("part".into(), json!(k + 1));
            out.push(json!({"type": "Feature", "properties": pr, "geometry": part}));
        }
    }
    add(s, p, format!("{name} Singlepart"), out, "features")
}

/// Each line and ring of a geometry changed by `f` (a ring: closed, `true`).
fn map_lines(g: &Value, f: &dyn Fn(&[[f64; 2]], bool) -> Vec<[f64; 2]>) -> Value {
    let line = |c: &Value, closed: bool| -> Value {
        let mut pts = Vec::new();
        coords(c, &mut pts);
        json!(f(&pts, closed).into_iter().map(|q| [round7(q[0]), round7(q[1])]).collect::<Vec<_>>())
    };
    let rings =
        |c: &Value| -> Value { json!(c.as_array().map(|rs| rs.iter().map(|r| line(r, true)).collect::<Vec<_>>()).unwrap_or_default()) };
    let t = g.get("type").and_then(Value::as_str).unwrap_or_default();
    let Some(c) = g.get("coordinates") else { return g.clone() };
    let coordinates = match t {
        "LineString" => line(c, false),
        "MultiLineString" => json!(c.as_array().map(|ls| ls.iter().map(|l| line(l, false)).collect::<Vec<_>>()).unwrap_or_default()),
        "Polygon" => rings(c),
        "MultiPolygon" => json!(c.as_array().map(|ps| ps.iter().map(rings).collect::<Vec<_>>()).unwrap_or_default()),
        _ => return g.clone(),
    };
    json!({"type": t, "coordinates": coordinates})
}

fn reshape(s: &mut Session, p: &Value, suffix: &str, f: &dyn Fn(&[[f64; 2]], bool) -> Vec<[f64; 2]>) -> CmdResult {
    let (name, fs) = features(s, p)?;
    let out: Vec<Value> = fs
        .iter()
        .map(|x| {
            let g = x.get("geometry").map_or(Value::Null, |g| map_lines(g, f));
            json!({"type": "Feature", "properties": x.get("properties").cloned().unwrap_or(Value::Null), "geometry": g})
        })
        .collect();
    add(s, p, format!("{name} {suffix}"), out, "features")
}

fn densify(s: &mut Session, p: &Value) -> CmdResult {
    let every = super::f(p, "every").ok_or("every (metres) is required")?;
    if !(every.is_finite() && every > 0.0) {
        return Err("every is a length in metres, more than 0".into());
    }
    let step = move |pts: &[[f64; 2]], _closed: bool| -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (mx, my) = metres_per_degree((a[1] + b[1]) / 2.0);
            let len = (((b[0] - a[0]) * mx).powi(2) + ((b[1] - a[1]) * my).powi(2)).sqrt();
            let n = ((len / every).ceil() as usize).clamp(1, 10_000);
            for k in 0..n {
                let t = k as f64 / n as f64;
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        if let Some(last) = pts.last() {
            out.push(*last);
        }
        out
    };
    reshape(s, p, "Densified", &step)
}

/// Chaikin's corner cutting: each segment's quarter and three-quarter points in place of its
/// corners, `n` times; an open line keeps its ends.
fn chaikin(pts: &[[f64; 2]], closed: bool, n: usize) -> Vec<[f64; 2]> {
    let mut cur = pts.to_vec();
    for _ in 0..n {
        if cur.len() < 3 {
            return cur;
        }
        let mut next = Vec::with_capacity(cur.len() * 2);
        if !closed {
            next.push(cur[0]);
        }
        for w in cur.windows(2) {
            let (a, b) = (w[0], w[1]);
            next.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
            next.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        }
        if closed {
            if let Some(first) = next.first().copied() {
                next.push(first);
            }
        } else if let Some(last) = cur.last() {
            next.push(*last);
        }
        cur = next;
    }
    cur
}

fn smooth(s: &mut Session, p: &Value) -> CmdResult {
    let n = uint(p, "iterations").map_or(2, |n| n as usize).clamp(1, 5);
    reshape(s, p, "Smoothed", &|pts, closed| chaikin(pts, closed, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_corners_and_insides() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let left = clip_half(&square, [2.0, 5.0], [8.0, 5.0]);
        assert!(left.iter().all(|q| q[0] <= 5.0 + 1e-9), "{left:?}");
        let ring = vec![vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [0.0, 0.0]]];
        assert!(inside(&ring, [1.0, 1.0]));
        assert!(!inside(&ring, [5.0, 1.0]));
        let line = chaikin(&[[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]], false, 1);
        assert_eq!(line.first(), Some(&[0.0, 0.0]));
        assert_eq!(line.last(), Some(&[2.0, 0.0]));
        assert_eq!(line.len(), 6);
        let mut r = Rng(7);
        assert!((0..100).map(|_| r.uniform()).all(|x| (0.0..1.0).contains(&x)));
    }
}
