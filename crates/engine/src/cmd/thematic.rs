//! Thematic maps that make a layer of their own: dot density (`layer.dotDensity`), cartograms
//! (`layer.cartogram`: Dorling's circles, or contiguous areas grown and shrunk by Dougenik,
//! Chrisman and Niemeyer's rubber sheet) and flow lines (`layer.flowLines`: each origin to its
//! nearest destination, or to the one whose key it shares). Each adds a new layer, as GeoJSON, so
//! Undo removes it and saving keeps it; the layer it was made from is left as it is.
//!
//! References: Dorling, D. (1996), *Area Cartograms: Their Use and Creation*, CATMOG 59;
//! Dougenik, J. A., Chrisman, N. R. and Niemeyer, D. R. (1985), "An algorithm to construct
//! continuous area cartograms", *The Professional Geographer* 37(1), 75–81.

use rustgis_data::Geometry;
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("layer.dotDensity", "Dot Density", "Style › Drawing", dot_density).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer"?, "field": numeric field name (an amount per area, such as people), "perDot"?: the amount one dot stands for (default: a round number giving about 3,000 dots), "color"?: "#RRGGBB" (default #1D4ED8), "size"?: points (default 1.6), "seed"?: integer (the same dots each time; default 1), "name"?: the new layer's name} → a point layer of dots placed at random inside each polygon, one for each perDot of its value (a remainder a dot by chance), on top; the polygons stay as they are. At most 100,000 dots: past it perDot is raised, and said."##,
        ),
        C::new("layer.cartogram", "Cartogram", "Style › Drawing", cartogram).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer"?, "field": numeric field name (positive amounts), "kind"?: "dorling" (default: a circle for each area, its size the value, pushed apart until none overlap) | "contiguous" (the areas themselves grown and shrunk to the value, their shared borders kept), "iterations"?: 1..200 (default 60 for dorling, 10 for contiguous), "name"?: the new layer's name} → a polygon layer with every field of the original (units without a positive value left out, and said)"##,
        ),
        C::new("layer.flowLines", "Flow Lines", "Style › Drawing", flow_lines).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"origins": layer (points, or polygons by their centres), "destinations": layer (the same), "value"?: a numeric field of the origins (the flow: line widths grow with it; default 1 each), "originKey"?: a field of the origins, "destinationKey"?: a field of the destinations (both given: each origin to the destination with the same key; else to its nearest destination), "curve"?: 0..0.5 (how far each line bends, as a share of its length; default 0.2), "name"?: the new layer's name} → a line layer, a curved line from each origin to its destination with fields from, to, value and km, the widths drawn by value"##,
        ),
    ]
}

// ------------------------------------------------------------------------------- helpers

/// A local plane in metres about `(lon0, lat0)`: longitude and latitude to x and y, and back.
#[derive(Clone, Copy)]
struct Plane {
    lon0: f64,
    lat0: f64,
    kx: f64,
}

const M_PER_DEG: f64 = 111_320.0;

impl Plane {
    fn new(lon0: f64, lat0: f64) -> Plane {
        Plane { lon0, lat0, kx: M_PER_DEG * lat0.to_radians().cos().abs().max(0.05) }
    }
    fn xy(self, lon: f64, lat: f64) -> [f64; 2] {
        [(lon - self.lon0) * self.kx, (lat - self.lat0) * M_PER_DEG]
    }
    fn lonlat(self, p: [f64; 2]) -> [f64; 2] {
        [self.lon0 + p[0] / self.kx, self.lat0 + p[1] / M_PER_DEG]
    }
}

/// The layer's number field, by name (any case).
fn number_field(s: &Session, id: u32, name: Option<&str>) -> Result<(usize, String), String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    let name = name.ok_or("field is a numeric field's name")?;
    let (i, f) = l
        .dataset
        .fields
        .iter()
        .enumerate()
        .find(|(_, f)| f.name.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| format!("no field {name} on {}", l.name))?;
    if !f.ty.is_numeric() {
        return Err(format!("{} isn't a number field", f.name));
    }
    Ok((i, f.name.clone()))
}

/// The layer's features in longitude and latitude, refused when held in another system.
fn lonlat_layer(s: &Session, id: u32, what: &str) -> Result<(), String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.graphics || l.is_raster() {
        return Err(format!("{what} is made from a feature layer"));
    }
    if !l.dataset.held_in.is_geographic() {
        return Err(format!("{what} works on a layer in longitude and latitude: {} is held in another system; reproject it first", l.name));
    }
    Ok(())
}

/// A polygon's rings in plane coordinates.
fn rings_of(g: &Geometry, plane: Plane) -> Vec<Vec<[f64; 2]>> {
    match g {
        Geometry::Polygon(polys) => polys.iter().flatten().map(|r| r.iter().map(|c| plane.xy(c.x, c.y)).collect()).collect(),
        _ => Vec::new(),
    }
}

/// Whether a point is inside rings (even-odd: holes and several parts alike).
fn inside(rings: &[Vec<[f64; 2]>], x: f64, y: f64) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + n - 1) % n]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                odd = !odd;
            }
        }
    }
    odd
}

/// The rings' area (holes subtracted, as their winding makes them) and centroid.
fn area_centroid(rings: &[Vec<[f64; 2]>]) -> (f64, [f64; 2]) {
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            let cross = p[0] * q[1] - q[0] * p[1];
            a += cross;
            cx += (p[0] + q[0]) * cross;
            cy += (p[1] + q[1]) * cross;
        }
    }
    if a.abs() < 1e-9 {
        // Degenerate: the mean of its vertices.
        let pts: Vec<&[f64; 2]> = rings.iter().flatten().collect();
        let n = pts.len().max(1) as f64;
        return (0.0, [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n]);
    }
    (a.abs() / 2.0, [cx / (3.0 * a), cy / (3.0 * a)])
}

/// A small seeded random number generator (xorshift64*), so the dots are the same each time.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A round amount near `x`: 1, 2 or 5 times a power of ten.
fn round_amount(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 1.0;
    }
    let p = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * p).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap_or(p)
}

fn name_param(p: &Value, default: String) -> String {
    p.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).map_or(default, str::to_string)
}

/// Adds a GeoJSON feature collection as a new layer; answers its name.
fn add_layer(s: &mut Session, name: &str, features: Vec<Value>) -> Result<String, String> {
    let text = serde_json::to_string(&json!({"type": "FeatureCollection", "features": features})).map_err(|e| e.to_string())?;
    let r = s.run("layer.addDataText", &json!({"fileName": format!("{name}.geojson"), "text": text, "name": name}))?;
    Ok(r.get("layer").and_then(Value::as_str).map_or_else(|| name.to_string(), str::to_string))
}

// ----------------------------------------------------------------------------- dot density

/// The most dots a layer is given.
const MAX_DOTS: f64 = 100_000.0;

fn dot_density(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    lonlat_layer(s, id, "Dot Density")?;
    let (fi, field) = number_field(s, id, p.get("field").and_then(Value::as_str))?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let layer_name = l.name.clone();
    let ds = &l.dataset;
    // Each polygon's rings (in a plane about the layer's middle) and value.
    let mut lon = (f64::INFINITY, f64::NEG_INFINITY);
    let mut lat = (f64::INFINITY, f64::NEG_INFINITY);
    for row in 0..ds.features.len() {
        if let Some(g) = ds.features.geometry(row) {
            g.for_each_coord(|c| {
                lon = (lon.0.min(c.x), lon.1.max(c.x));
                lat = (lat.0.min(c.y), lat.1.max(c.y));
            });
        }
    }
    if !lon.0.is_finite() {
        return Err(format!("{layer_name} has no polygons"));
    }
    let plane = Plane::new((lon.0 + lon.1) / 2.0, (lat.0 + lat.1) / 2.0);
    let mut units: Vec<(Vec<Vec<[f64; 2]>>, f64)> = Vec::new();
    let mut skipped = 0usize;
    for row in 0..ds.features.len() {
        let Some(g) = ds.features.geometry(row).filter(|g| matches!(g, Geometry::Polygon(_))) else { continue };
        match ds.features.value(row, fi).as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
            Some(v) => units.push((rings_of(g, plane), v)),
            None => skipped += 1,
        }
    }
    if units.is_empty() {
        return Err(format!("{layer_name} has no polygons with a value of {field} (Dot Density places dots in polygons)"));
    }
    let total: f64 = units.iter().map(|u| u.1).sum();
    let asked = p.get("perDot").and_then(Value::as_f64).filter(|v| v.is_finite() && *v > 0.0);
    let mut per = asked.unwrap_or_else(|| round_amount(total / 3000.0));
    if total / per > MAX_DOTS {
        let raised = round_amount(total / MAX_DOTS * 1.5).max(total / MAX_DOTS);
        if asked.is_some() {
            s.notify(format!("Dot Density: {per} per dot would make more than 100,000 dots; one dot stands for {raised} instead"), false);
        }
        per = raised;
    }
    let seed = p.get("seed").and_then(Value::as_u64).unwrap_or(1);
    let mut rng = Rng::new(seed);
    let mut dots: Vec<Value> = Vec::new();
    let mut missed = 0usize;
    for (unit, (rings, v)) in units.iter().enumerate() {
        let whole = (v / per).floor();
        let n = whole as usize + usize::from(rng.uniform() < v / per - whole);
        if n == 0 {
            continue;
        }
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for q in rings.iter().flatten() {
            b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
        }
        let mut placed = 0;
        let mut tries = 0;
        // Rejection sampling in the polygon's box: a thin polygon may need many tries; those not
        // placed after 200 tries a dot are counted and said.
        while placed < n && tries < 200 * n {
            tries += 1;
            let x = b[0] + (b[2] - b[0]) * rng.uniform();
            let y = b[1] + (b[3] - b[1]) * rng.uniform();
            if inside(rings, x, y) {
                let ll = plane.lonlat([x, y]);
                dots.push(json!({"type": "Feature", "properties": {"unit": unit + 1}, "geometry": {"type": "Point", "coordinates": ll}}));
                placed += 1;
            }
        }
        missed += n - placed;
    }
    if skipped > 0 {
        s.notify(format!("Dot Density: {skipped} polygon(s) without a value of {field} have no dots"), false);
    }
    if missed > 0 {
        s.notify(format!("Dot Density: {missed} dot(s) didn't fit inside their polygon and were left out"), false);
    }
    let per_text = if per >= 1.0 { format!("{per:.0}") } else { format!("{per}") };
    let name = name_param(p, format!("{layer_name}: {field}, 1 dot = {per_text}"));
    let n = dots.len();
    let out = add_layer(s, &name, dots)?;
    let color = p.get("color").and_then(Value::as_str).unwrap_or("#1D4ED8");
    let size = p.get("size").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(1.6).clamp(0.3, 12.0);
    s.run("layer.symbology", &json!({"layer": out, "type": "single"}))?;
    s.run("layer.color", &json!({"layer": out, "color": color}))?;
    let _ = s.run("layer.marker", &json!({"layer": out, "shape": "circle", "size": size}));
    let _ = s.run("layer.outline", &json!({"layer": out, "width": 0}));
    Ok(json!({"layer": out, "dots": n, "perDot": per, "field": field}))
}

// -------------------------------------------------------------------------------- cartogram

/// A circle of radius `r` about `c` as a closed ring in longitude and latitude.
fn circle(plane: Plane, c: [f64; 2], r: f64) -> Vec<[f64; 2]> {
    let n = 48;
    (0..=n)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k % n) / f64::from(n);
            plane.lonlat([c[0] + r * a.cos(), c[1] + r * a.sin()])
        })
        .collect()
}

/// Dorling's circles: each starts at its area's centre, sized so their areas sum to the areas'
/// (each in proportion to its value), then overlapping pairs are pushed apart and each is drawn
/// back a little toward its centre, `iterations` times.
fn dorling(centres: &[[f64; 2]], radii: &[f64], iterations: usize) -> Vec<[f64; 2]> {
    let mut pos = centres.to_vec();
    let n = pos.len();
    for _ in 0..iterations {
        let mut moves = vec![[0.0f64; 2]; n];
        for i in 0..n {
            for (j, (pj, rj)) in pos.iter().zip(radii).enumerate().skip(i + 1) {
                let (dx, dy) = (pj[0] - pos[i][0], pj[1] - pos[i][1]);
                let d = (dx * dx + dy * dy).sqrt();
                let overlap = radii[i] + rj - d;
                if overlap > 0.0 {
                    let (ux, uy) = if d > 1e-9 { (dx / d, dy / d) } else { (1.0, 0.0) };
                    // The smaller circle moves more.
                    let share = rj / (radii[i] + rj).max(1e-12);
                    moves[i][0] -= ux * overlap * share * 0.5;
                    moves[i][1] -= uy * overlap * share * 0.5;
                    moves[j][0] += ux * overlap * (1.0 - share) * 0.5;
                    moves[j][1] += uy * overlap * (1.0 - share) * 0.5;
                }
            }
        }
        for ((p, m), c) in pos.iter_mut().zip(&moves).zip(centres) {
            p[0] += m[0] + (c[0] - p[0]) * 0.02;
            p[1] += m[1] + (c[1] - p[1]) * 0.02;
        }
    }
    pos
}

/// Dougenik, Chrisman and Niemeyer's contiguous cartogram: every vertex is moved by the forces
/// of all the areas (each area pushing out when smaller than it should be, pulling in when
/// larger), `iterations` times. A vertex shared by two areas moves the same in both, so shared
/// borders stay shared.
fn contiguous(units: &mut [Vec<Vec<[f64; 2]>>], values: &[f64], iterations: usize) {
    let total_value: f64 = values.iter().sum();
    if total_value <= 0.0 {
        return;
    }
    for _ in 0..iterations {
        let stats: Vec<(f64, [f64; 2])> = units.iter().map(|u| area_centroid(u.as_slice())).collect();
        let total_area: f64 = stats.iter().map(|s| s.0).sum();
        if total_area <= 0.0 {
            return;
        }
        let mut forces: Vec<([f64; 2], f64, f64)> = Vec::with_capacity(units.len());
        let mut error_sum = 0.0;
        for ((a, c), v) in stats.iter().zip(values) {
            let desired = v / total_value * total_area;
            let radius = (a / std::f64::consts::PI).sqrt();
            let mass = (desired / std::f64::consts::PI).sqrt() - radius;
            error_sum += a.max(desired) / a.min(desired).max(1e-9);
            forces.push((*c, radius, mass));
        }
        let reduction = 1.0 / (1.0 + error_sum / units.len() as f64);
        for unit in units.iter_mut() {
            for ring in unit.iter_mut() {
                for pt in ring.iter_mut() {
                    let (mut dx, mut dy) = (0.0, 0.0);
                    for (c, r, m) in &forces {
                        let (ox, oy) = (pt[0] - c[0], pt[1] - c[1]);
                        let d = (ox * ox + oy * oy).sqrt();
                        if d < 1e-9 || *r <= 0.0 {
                            continue;
                        }
                        let f = if d > *r { m * r / d } else { m * (d * d / (r * r)) * (4.0 - 3.0 * d / r) };
                        dx += ox / d * f;
                        dy += oy / d * f;
                    }
                    pt[0] += dx * reduction;
                    pt[1] += dy * reduction;
                }
            }
        }
    }
}

/// The most vertex-and-area pairs a contiguous cartogram works through each round.
const MAX_CONTIGUOUS_WORK: f64 = 6.0e7;

fn cartogram(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    lonlat_layer(s, id, "Cartogram")?;
    let (fi, field) = number_field(s, id, p.get("field").and_then(Value::as_str))?;
    let kind = p.get("kind").and_then(Value::as_str).unwrap_or("dorling");
    if !matches!(kind, "dorling" | "contiguous") {
        return Err(format!("kind is dorling or contiguous, not '{kind}'"));
    }
    let iterations = match p.get("iterations") {
        None | Some(Value::Null) => {
            if kind == "dorling" {
                60
            } else {
                10
            }
        }
        Some(v) => v.as_u64().filter(|n| (1..=200).contains(n)).ok_or("iterations is 1 to 200")? as usize,
    };
    let l = s.map().layer(id).ok_or("no such layer")?;
    let layer_name = l.name.clone();
    let ds = &l.dataset;
    let fields: Vec<String> = ds.fields.iter().map(|f| f.name.clone()).collect();
    let mut lon = (f64::INFINITY, f64::NEG_INFINITY);
    let mut lat = (f64::INFINITY, f64::NEG_INFINITY);
    for row in 0..ds.features.len() {
        if let Some(g) = ds.features.geometry(row) {
            g.for_each_coord(|c| {
                lon = (lon.0.min(c.x), lon.1.max(c.x));
                lat = (lat.0.min(c.y), lat.1.max(c.y));
            });
        }
    }
    if !lon.0.is_finite() {
        return Err(format!("{layer_name} has no polygons"));
    }
    let plane = Plane::new((lon.0 + lon.1) / 2.0, (lat.0 + lat.1) / 2.0);
    let mut units: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
    // Each polygon's parts (rings per part, to write back as a multipolygon).
    let mut parts: Vec<Vec<usize>> = Vec::new();
    let mut values: Vec<f64> = Vec::new();
    let mut props: Vec<Value> = Vec::new();
    let mut skipped = 0usize;
    for row in 0..ds.features.len() {
        let Some(g) = ds.features.geometry(row) else { continue };
        let Geometry::Polygon(polys) = g else { continue };
        let Some(v) = ds.features.value(row, fi).as_f64().filter(|v| v.is_finite() && *v > 0.0) else {
            skipped += 1;
            continue;
        };
        units.push(rings_of(g, plane));
        parts.push(polys.iter().map(Vec::len).collect());
        values.push(v);
        let mut m = serde_json::Map::new();
        for (k, name) in fields.iter().enumerate() {
            m.insert(name.clone(), ds.features.value(row, k).to_json());
        }
        props.push(Value::Object(m));
    }
    if units.len() < 2 {
        return Err(format!("a cartogram needs two or more polygons with a positive {field} on {layer_name}"));
    }
    let features: Vec<Value> = if kind == "dorling" {
        let stats: Vec<(f64, [f64; 2])> = units.iter().map(|u| area_centroid(u.as_slice())).collect();
        let total_area: f64 = stats.iter().map(|s| s.0).sum();
        let total_value: f64 = values.iter().sum();
        let radii: Vec<f64> = values.iter().map(|v| (v / total_value * total_area / std::f64::consts::PI).sqrt()).collect();
        let centres: Vec<[f64; 2]> = stats.iter().map(|s| s.1).collect();
        let pos = dorling(&centres, &radii, iterations);
        pos.iter()
            .zip(&radii)
            .zip(props)
            .map(|((c, r), props)| json!({"type": "Feature", "properties": props, "geometry": {"type": "Polygon", "coordinates": [circle(plane, *c, *r)]}}))
            .collect()
    } else {
        let vertices: usize = units.iter().flatten().map(Vec::len).sum();
        if vertices as f64 * units.len() as f64 > MAX_CONTIGUOUS_WORK {
            return Err(format!(
                "a contiguous cartogram of {} areas with {vertices} vertices is too much work here: make it for fewer areas (a province's communes, the country's provinces)",
                units.len()
            ));
        }
        contiguous(&mut units, &values, iterations);
        units
            .iter()
            .zip(&parts)
            .zip(props)
            .map(|((rings, counts), props)| {
                let mut polys: Vec<Value> = Vec::new();
                let mut it = rings.iter();
                for n in counts {
                    let part: Vec<Value> =
                        it.by_ref().take(*n).map(|r| json!(r.iter().map(|q| plane.lonlat(*q)).collect::<Vec<_>>())).collect();
                    polys.push(Value::Array(part));
                }
                json!({"type": "Feature", "properties": props, "geometry": {"type": "MultiPolygon", "coordinates": polys}})
            })
            .collect()
    };
    if skipped > 0 {
        s.notify(format!("Cartogram: {skipped} polygon(s) without a positive {field} are left out"), false);
    }
    let kind_name = if kind == "dorling" { "Dorling cartogram" } else { "Cartogram" };
    let name = name_param(p, format!("{kind_name}: {layer_name}, {field}"));
    let n = features.len();
    let out = add_layer(s, &name, features)?;
    Ok(json!({"layer": out, "features": n, "kind": kind, "field": field}))
}

// ------------------------------------------------------------------------------- flow lines

/// A layer's places: each feature's point (a polygon's or line's centre) in longitude and
/// latitude, with its row.
fn places(s: &Session, id: u32) -> Vec<(usize, [f64; 2])> {
    let Some(l) = s.map().layer(id) else { return Vec::new() };
    let ds = &l.dataset;
    (0..ds.features.len())
        .filter_map(|row| {
            let g = ds.features.geometry(row)?;
            let at = match g {
                Geometry::Point(c) => [c.x, c.y],
                Geometry::Polygon(_) => {
                    let plane = Plane::new(0.0, 0.0);
                    let (_, c) = area_centroid(&rings_of(g, plane));
                    plane.lonlat(c)
                }
                _ => {
                    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
                    g.for_each_coord(|c| {
                        sx += c.x;
                        sy += c.y;
                        n += 1.0;
                    });
                    if n == 0.0 {
                        return None;
                    }
                    [sx / n, sy / n]
                }
            };
            at.iter().all(|v| v.is_finite()).then_some((row, at))
        })
        .collect()
}

/// A feature's name: its first field whose name says name.
fn name_of(s: &Session, id: u32, row: usize) -> String {
    let Some(l) = s.map().layer(id) else { return String::new() };
    let ds = &l.dataset;
    let k = ds.fields.iter().position(|f| f.name.to_lowercase().contains("name"));
    k.map(|k| ds.features.value(row, k).to_string()).filter(|v| v != "NULL").unwrap_or_else(|| format!("#{}", row + 1))
}

/// The key field's text for a row.
fn key_of(s: &Session, id: u32, field: usize, row: usize) -> String {
    s.map().layer(id).map(|l| l.dataset.features.value(row, field).to_string()).unwrap_or_default()
}

fn field_index(s: &Session, id: u32, name: &str) -> Result<usize, String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    l.dataset.fields.iter().position(|f| f.name.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("no field {name} on {}", l.name))
}

fn flow_lines(s: &mut Session, p: &Value) -> CmdResult {
    let layer = |k: &str| p.get(k).filter(|v| !v.is_null()).cloned().ok_or_else(|| format!("{k} is a layer"));
    let from = s.layer_id(&json!({"layer": layer("origins")?}))?;
    let to = s.layer_id(&json!({"layer": layer("destinations")?}))?;
    lonlat_layer(s, from, "Flow Lines")?;
    lonlat_layer(s, to, "Flow Lines")?;
    let value = match p.get("value").and_then(Value::as_str).filter(|v| !v.trim().is_empty()) {
        Some(v) => Some(number_field(s, from, Some(v))?),
        None => None,
    };
    let keys = match (p.get("originKey").and_then(Value::as_str), p.get("destinationKey").and_then(Value::as_str)) {
        (Some(a), Some(b)) => Some((field_index(s, from, a)?, field_index(s, to, b)?)),
        (None, None) => None,
        _ => return Err("originKey and destinationKey go together".into()),
    };
    let curve = p.get("curve").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.2).clamp(0.0, 0.5);
    let origins = places(s, from);
    let dests = places(s, to);
    if origins.is_empty() || dests.is_empty() {
        return Err("both origins and destinations need features with a place".into());
    }
    let from_name = s.map().layer(from).map(|l| l.name.clone()).unwrap_or_default();
    let mut lines: Vec<Value> = Vec::new();
    let (mut unmatched, mut no_value) = (0usize, 0usize);
    let mut largest: f64 = 0.0;
    for (row, a) in &origins {
        let v = match &value {
            Some((fi, _)) => {
                match s.map().layer(from).and_then(|l| l.dataset.features.value(*row, *fi).as_f64()).filter(|v| v.is_finite() && *v >= 0.0)
                {
                    Some(v) => v,
                    None => {
                        no_value += 1;
                        continue;
                    }
                }
            }
            None => 1.0,
        };
        let plane = Plane::new(a[0], a[1]);
        let target = match keys {
            Some((ka, kb)) => {
                let k = key_of(s, from, ka, *row);
                dests.iter().find(|(r, _)| key_of(s, to, kb, *r) == k)
            }
            None => dests.iter().min_by(|x, y| {
                let (u, w) = (plane.xy(x.1[0], x.1[1]), plane.xy(y.1[0], y.1[1]));
                (u[0].hypot(u[1])).total_cmp(&w[0].hypot(w[1]))
            }),
        };
        let Some((drow, b)) = target else {
            unmatched += 1;
            continue;
        };
        let end = plane.xy(b[0], b[1]);
        let len = end[0].hypot(end[1]);
        if len < 1e-6 {
            continue;
        }
        // A quadratic curve, its middle pushed to the left of the way by `curve` of its length.
        let mid = [end[0] / 2.0 - end[1] * curve, end[1] / 2.0 + end[0] * curve];
        let coords: Vec<[f64; 2]> = (0..=16)
            .map(|k| {
                let t = f64::from(k) / 16.0;
                let u = 1.0 - t;
                plane.lonlat([2.0 * u * t * mid[0] + t * t * end[0], 2.0 * u * t * mid[1] + t * t * end[1]])
            })
            .collect();
        largest = largest.max(v);
        lines.push(json!({
            "type": "Feature",
            "properties": {"from": name_of(s, from, *row), "to": name_of(s, to, *drow), "value": v, "km": (len / 1000.0 * 100.0).round() / 100.0},
            "geometry": {"type": "LineString", "coordinates": coords}
        }));
    }
    if no_value > 0 {
        s.notify(format!("Flow Lines: {no_value} origin(s) without a value have no line"), false);
    }
    if unmatched > 0 {
        s.notify(format!("Flow Lines: {unmatched} origin(s) had no destination with their key"), false);
    }
    if lines.is_empty() {
        return Err("no flow line could be drawn".into());
    }
    let name = name_param(p, format!("Flows: {from_name}"));
    let n = lines.len();
    let out = add_layer(s, &name, lines)?;
    s.run("layer.symbology", &json!({"layer": out, "type": "single"}))?;
    let _ = s.run("layer.color", &json!({"layer": out, "color": "#C2410CCC"}));
    if largest > 0.0 {
        let w = format!("0.6 + 5.4 * sqrt(\"value\" / {largest})");
        let _ = s.run("layer.symbolBy", &json!({"layer": out, "strokeWidth": w}));
    }
    Ok(json!({"layer": out, "lines": n}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, side: f64) -> Vec<Vec<[f64; 2]>> {
        vec![vec![[x0, y0], [x0 + side, y0], [x0 + side, y0 + side], [x0, y0 + side]]]
    }

    #[test]
    fn amounts_round_to_one_two_or_five() {
        assert!((round_amount(7.3) - 5.0).abs() < 1e-9);
        assert!((round_amount(180.0) - 200.0).abs() < 1e-9);
        assert!((round_amount(0.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn dorling_circles_end_apart() {
        let centres = vec![[0.0, 0.0], [1.0, 0.0], [0.5, 0.5]];
        let radii = vec![2.0, 2.0, 1.0];
        let pos = dorling(&centres, &radii, 200);
        for i in 0..3 {
            for j in i + 1..3 {
                let d = (pos[i][0] - pos[j][0]).hypot(pos[i][1] - pos[j][1]);
                assert!(d > (radii[i] + radii[j]) * 0.9, "{i} and {j} still overlap: {d}");
            }
        }
    }

    #[test]
    fn a_contiguous_cartogram_grows_the_larger_value_and_keeps_shared_borders() {
        let mut units = vec![square(0.0, 0.0, 100.0), square(100.0, 0.0, 100.0)];
        contiguous(&mut units, &[3.0, 1.0], 10);
        let (a, _) = area_centroid(&units[0]);
        let (b, _) = area_centroid(&units[1]);
        assert!(a > b * 1.5, "{a} against {b}");
        // The shared corner (100, 0) moved the same in both.
        let (p, q) = (units[0][0][1], units[1][0][0]);
        assert!((p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9);
    }

    #[test]
    fn the_plane_goes_there_and_back() {
        let plane = Plane::new(104.9, 11.55);
        let ll = plane.lonlat(plane.xy(105.0, 11.6));
        assert!((ll[0] - 105.0).abs() < 1e-9 && (ll[1] - 11.6).abs() < 1e-9);
        assert!(inside(&square(0.0, 0.0, 2.0), 1.0, 1.0));
    }
}
