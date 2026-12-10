//! A CityJSON 2.0 city model of what was extracted: the terrain as a TIN, buildings as LoD1
//! solids (their footprints raised to their roofs), roads draped on the terrain, trees, poles,
//! manhole covers and curbs: the classified base a digital twin is built on, read by CityJSON
//! tools, 3D viewers and KHGIS itself.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::extract::{BUILDINGS, CENTRELINES, CROWNS, CURBS, Extracted, Geom, MANHOLES, POLES, ROADS, TREES, Val};
use crate::grid::{Grid, Ring};

/// Vertices, shared and stored as integers of a millimetre from `origin`.
struct Vertices {
    origin: [f64; 3],
    index: HashMap<[i64; 3], usize>,
    list: Vec<[i64; 3]>,
}

impl Vertices {
    fn add(&mut self, p: [f64; 3]) -> usize {
        let q = [
            ((p[0] - self.origin[0]) * 1000.0).round() as i64,
            ((p[1] - self.origin[1]) * 1000.0).round() as i64,
            ((p[2] - self.origin[2]) * 1000.0).round() as i64,
        ];
        let n = self.list.len();
        *self.index.entry(q).or_insert_with(|| {
            self.list.push(q);
            n
        })
    }
}

/// A ring without its closing point.
fn open(r: &Ring) -> &[[f64; 2]] {
    match (r.first(), r.last()) {
        (Some(a), Some(b)) if r.len() > 1 && a == b => r.get(..r.len() - 1).unwrap_or(&[]),
        _ => r,
    }
}

fn num(v: Option<&Val>) -> f64 {
    match v {
        Some(Val::Num(n)) => *n,
        _ => f64::NAN,
    }
}

/// A LoD1 solid: the footprint `rings` (outer anticlockwise, holes clockwise) from `base` to `top`.
fn prism(v: &mut Vertices, rings: &[Ring], base: f64, top: f64) -> Value {
    let mut shell: Vec<Value> = Vec::new();
    let level = |v: &mut Vertices, r: &[[f64; 2]], z: f64| r.iter().map(|p| v.add([p[0], p[1], z])).collect::<Vec<usize>>();
    // The floor faces down: its rings reversed.
    let floor: Vec<Value> = rings
        .iter()
        .map(|r| {
            let mut ids = level(v, open(r), base);
            ids.reverse();
            json!(ids)
        })
        .collect();
    shell.push(Value::Array(floor));
    let roof: Vec<Value> = rings.iter().map(|r| json!(level(v, open(r), top))).collect();
    shell.push(Value::Array(roof));
    for r in rings {
        let pts = open(r);
        for k in 0..pts.len() {
            let (Some(a), Some(b)) = (pts.get(k), pts.get((k + 1) % pts.len())) else { continue };
            let ids = [v.add([a[0], a[1], base]), v.add([b[0], b[1], base]), v.add([b[0], b[1], top]), v.add([a[0], a[1], top])];
            shell.push(json!([ids]));
        }
    }
    json!({"type": "Solid", "lod": "1", "boundaries": [shell]})
}

/// A small closed shape for a tree: a trunk and an eight-faced crown.
fn tree_shape(v: &mut Vertices, x: f64, y: f64, base: f64, height: f64, diameter: f64) -> Value {
    let r = (diameter / 2.0).clamp(0.5, 12.0);
    let crown_mid = base + height - r.min(height * 0.45);
    let lo = (crown_mid - r.min(height * 0.45)).max(base + 0.5);
    let hi = base + height;
    let t = 0.15;
    let mut faces: Vec<Value> = Vec::new();
    // Trunk: four sides.
    let c = [[x - t, y - t], [x + t, y - t], [x + t, y + t], [x - t, y + t]];
    for k in 0..4 {
        let (a, b) = (c[k], c[(k + 1) % 4]);
        faces.push(json!([[v.add([a[0], a[1], base]), v.add([b[0], b[1], base]), v.add([b[0], b[1], lo]), v.add([a[0], a[1], lo])]]));
    }
    // Crown: an octahedron.
    let top = v.add([x, y, hi]);
    let bottom = v.add([x, y, lo]);
    let ring: Vec<usize> = (0..4)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::FRAC_PI_2;
            v.add([x + r * a.cos(), y + r * a.sin(), crown_mid])
        })
        .collect();
    for k in 0..4 {
        let (a, b) = (ring.get(k).copied().unwrap_or(0), ring.get((k + 1) % 4).copied().unwrap_or(0));
        faces.push(json!([[a, b, top]]));
        faces.push(json!([[b, a, bottom]]));
    }
    json!({"type": "MultiSurface", "lod": "1", "boundaries": faces})
}

fn disc(v: &mut Vertices, x: f64, y: f64, z: f64, d: f64) -> Value {
    let r = (d / 2.0).max(0.2);
    let ring: Vec<usize> = (0..12)
        .map(|k| {
            let a = f64::from(k) / 12.0 * std::f64::consts::TAU;
            v.add([x + r * a.cos(), y + r * a.sin(), z])
        })
        .collect();
    json!({"type": "MultiSurface", "lod": "1", "boundaries": [[ring]]})
}

fn post(v: &mut Vertices, x: f64, y: f64, base: f64, height: f64) -> Value {
    let rings = vec![vec![[x - 0.12, y - 0.12], [x + 0.12, y - 0.12], [x + 0.12, y + 0.12], [x - 0.12, y + 0.12], [x - 0.12, y - 0.12]]];
    let solid = prism(v, &rings, base, base + height.max(0.5));
    json!({"type": "MultiSurface", "lod": "1", "boundaries": solid["boundaries"][0].clone()})
}

/// The city model as CityJSON text, its coordinates in the system `epsg` names (when known).
pub fn cityjson(ex: &Extracted, dtm: Option<&Grid>, epsg: Option<u16>, title: &str) -> String {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut grow = |p: [f64; 3]| {
        for k in 0..3 {
            if p[k].is_finite() {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    };
    for l in &ex.layers {
        for f in &l.features {
            match &f.geom {
                Geom::Point(p) => grow(*p),
                Geom::Line(ps) => ps.iter().for_each(|p| grow(*p)),
                Geom::Polygon(rs) => rs.iter().flatten().for_each(|p| grow([p[0], p[1], f64::NAN])),
            }
        }
    }
    if let Some(g) = dtm {
        grow([g.left, g.top - g.h as f64 * g.cell, g.v.iter().copied().filter(|v| v.is_finite()).fold(f32::INFINITY, f32::min) as f64]);
        grow([g.left + g.w as f64 * g.cell, g.top, f64::NAN]);
    }
    let origin = lo.map(|v| if v.is_finite() { v.floor() } else { 0.0 });
    let mut v = Vertices { origin, index: HashMap::new(), list: Vec::new() };
    let mut objects = serde_json::Map::new();
    let ground_at = |x: f64, y: f64, fallback: f64| dtm.map(|g| f64::from(g.sample(x, y))).filter(|z| z.is_finite()).unwrap_or(fallback);
    // The terrain, at most a quarter of a million triangles.
    if let Some(g) = dtm.filter(|g| g.w > 1 && g.h > 1) {
        let step = (((g.w * g.h) as f64 / 125_000.0).sqrt().ceil() as usize).max(1);
        let mut tris: Vec<Value> = Vec::new();
        let mut r = 0;
        while r + step < g.h {
            let mut c = 0;
            while c + step < g.w {
                let corner = |cc: usize, rr: usize| {
                    let (x, y) = g.centre(cc, rr);
                    let z = g.at(cc, rr);
                    z.is_finite().then_some([x, y, f64::from(z)])
                };
                if let (Some(a), Some(b), Some(cn), Some(d)) =
                    (corner(c, r + step), corner(c + step, r + step), corner(c + step, r), corner(c, r))
                {
                    let (a, b, cn, d) = (v.add(a), v.add(b), v.add(cn), v.add(d));
                    tris.push(json!([[a, b, cn]]));
                    tris.push(json!([[a, cn, d]]));
                }
                c += step;
            }
            r += step;
        }
        if !tris.is_empty() {
            objects.insert(
                "terrain".into(),
                json!({"type": "TINRelief", "geometry": [{"type": "CompositeSurface", "lod": "1", "boundaries": tris}]}),
            );
        }
    }
    for l in &ex.layers {
        for (k, f) in l.features.iter().enumerate() {
            let id = format!("{}-{}", l.name.to_ascii_lowercase().replace(' ', "-"), k + 1);
            let a = &f.attrs;
            let obj = match (l.name, &f.geom) {
                (BUILDINGS, Geom::Polygon(rings)) => {
                    let (height, roof, ground) = (num(a.first()), num(a.get(1)), num(a.get(2)));
                    let c = rings.first().and_then(|r| r.first()).copied().unwrap_or([0.0, 0.0]);
                    let base = if ground.is_finite() { ground } else { ground_at(c[0], c[1], 0.0) };
                    let top = if roof.is_finite() { roof } else { base + height.max(3.0) };
                    json!({"type": "Building", "attributes": {"measuredHeight": height, "roofHeight": top, "groundHeight": base, "area": num(a.get(3)), "source": "KHGIS point cloud"},
                           "geometry": [prism(&mut v, rings, base, top.max(base + 0.5))]})
                }
                (ROADS, Geom::Polygon(rings)) => {
                    let surface: Vec<Value> = rings
                        .iter()
                        .map(|r| json!(open(r).iter().map(|p| v.add([p[0], p[1], ground_at(p[0], p[1], 0.0) + 0.02])).collect::<Vec<_>>()))
                        .collect();
                    json!({"type": "Road", "attributes": {"area": num(a.first())}, "geometry": [{"type": "MultiSurface", "lod": "1", "boundaries": [surface]}]})
                }
                (TREES, Geom::Point(p)) => {
                    let (height, d, base) = (num(a.first()), num(a.get(1)), num(a.get(3)));
                    let base = if base.is_finite() { base } else { p[2] - height };
                    json!({"type": "SolitaryVegetationObject", "attributes": {"height": height, "crownDiameter": d},
                           "geometry": [tree_shape(&mut v, p[0], p[1], base, height.max(1.0), if d.is_finite() { d } else { 3.0 })]})
                }
                (POLES, Geom::Point(p)) => json!({"type": "CityFurniture", "attributes": {"function": "pole", "height": num(a.first())},
                                                  "geometry": [post(&mut v, p[0], p[1], p[2], num(a.first()))]}),
                (MANHOLES, Geom::Point(p)) => {
                    json!({"type": "CityFurniture", "attributes": {"function": "manhole", "diameter": num(a.first())},
                                                     "geometry": [disc(&mut v, p[0], p[1], p[2] + 0.01, num(a.first()))]})
                }
                (CURBS | CENTRELINES, Geom::Line(ps)) => {
                    let ids: Vec<usize> = ps.iter().map(|p| v.add(*p)).collect();
                    let function = if l.name == CURBS { "curb" } else { "road centre line" };
                    let kind = if l.name == CURBS { "CityFurniture" } else { "Road" };
                    json!({"type": kind, "attributes": {"function": function, "length": num(a.first())},
                           "geometry": [{"type": "MultiLineString", "lod": "0", "boundaries": [ids]}]})
                }
                (CROWNS, _) => continue,
                _ => continue,
            };
            objects.insert(id, obj);
        }
    }
    let extent = if lo.iter().chain(&hi).all(|v| v.is_finite()) { json!([lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]) } else { Value::Null };
    let mut meta = json!({"title": title, "geographicalExtent": extent});
    if let Some(e) = epsg {
        meta["referenceSystem"] = json!(format!("https://www.opengis.net/def/crs/EPSG/0/{e}"));
    }
    let doc = json!({
        "type": "CityJSON",
        "version": "2.0",
        "transform": {"scale": [0.001, 0.001, 0.001], "translate": origin},
        "metadata": meta,
        "CityObjects": Value::Object(objects),
        "vertices": v.list,
    });
    serde_json::to_string(&doc).unwrap_or_default()
}
