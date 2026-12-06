//! Planting points: a rice field's hills, an orchard's or a plantation's trees, in rows at a
//! spacing inside polygons, so a whole paddy or cashew farm grows from its outline as 3D models
//! (`layer.model`).
//!
//! Spacing is in metres on the ground: a layer held in a projected system is planted in its own
//! units; one in longitude/latitude around each polygon's middle (a local equirectangular plane,
//! close within a field's few kilometres).

use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value as Attr};
use rustgis_geom::Coord;
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// The most points one run plants.
pub(crate) const MAX_POINTS: usize = 2_000_000;

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("analysis.plantingPoints", "Planting Points", "Analyze › Workflows", planting)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": polygons (fields, orchards, plantations), "spacing"?: metres between plants in a row (0.1 to 1,000; 0.25 by default, a rice hill's), "rowSpacing"?: metres between rows (the spacing by default), "density"?: plants per hectare (in place of the spacings: 100 a hectare is 10 m by 10 m), "countField"?: a numeric field of how many plants each polygon holds (a farm of 1 ha and 40 trees: 40; its spacing from its area), "densityField"?: a numeric field of each polygon's plants per hectare, "angle"?: degrees the rows run, clockwise from north (90 by default: east–west; "auto": along each polygon's longest side), "stagger"?: bool (every other row shifted half a spacing, as triangular planting), "jitter"?: 0 to 0.5 of a spacing at random, "seed"?: number, "model"?: a model for the new layer (rice, cashew, mango, sugarPalm, coconut, cassava, bokChoy…), "growth"?: its growth (a rice stage, a cashew's age…), "growthRange"?: [lowest, highest] growth, each plant its own at random (cashews 3 to 10 years old; kept in a growth field), "variety"?: 1 to 64 different trees of the model, each grown, turned and sized its own way (layer.model's variety), "planted"?: when the plants went in, a date or year (2018, "2018-06-01"), or [from, to] each plant its own at random (kept in a planted date field; the trees then grow with the map's time slider, layer.model's plantedField), "like"?: a point layer whose 3D model the new points take (an imported one too: Rupa 3D Studio's), "likeModel"?: the name of one of that layer's own models (layer.modelImport with add), "name"?: the new layer's} → the new point layer and how many points"#),
    ]
}

/// A local plane around `o` in metres, for longitude/latitude.
struct Plane {
    o: Coord,
    kx: f64,
    ky: f64,
}

impl Plane {
    fn to(&self, c: Coord) -> (f64, f64) {
        ((c.x - self.o.x) * self.kx, (c.y - self.o.y) * self.ky)
    }
    fn back(&self, x: f64, y: f64) -> Coord {
        Coord::new(self.o.x + x / self.kx, self.o.y + y / self.ky)
    }
}

/// Whether `(x, y)` is inside `rings` (the first the outside, the rest holes), even–odd.
fn inside(rings: &[Vec<(f64, f64)>], x: f64, y: f64) -> bool {
    let mut odd = false;
    for r in rings {
        let n = r.len();
        for i in 0..n {
            let (Some(&a), Some(&b)) = (r.get(i), r.get((i + 1) % n)) else { continue };
            if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                odd = !odd;
            }
        }
    }
    odd
}

/// The way along a polygon's longest side, in degrees clockwise from north.
fn longest_side(rings: &[Vec<(f64, f64)>]) -> f64 {
    let Some(outer) = rings.first() else { return 90.0 };
    let n = outer.len();
    let best = (0..n)
        .filter_map(|i| Some((*outer.get(i)?, *outer.get((i + 1) % n)?)))
        .map(|(a, b)| (b.0 - a.0, b.1 - a.1))
        .max_by(|p, q| p.0.hypot(p.1).total_cmp(&q.0.hypot(q.1)));
    // A row runs both ways: from 0 up to 180.
    best.map_or(90.0, |(dx, dy)| dx.atan2(dy).to_degrees().rem_euclid(180.0))
}

/// The area of `rings` (the first the outside, the rest holes), in the plane's square units.
fn ring_area(rings: &[Vec<(f64, f64)>]) -> f64 {
    let a = |r: &Vec<(f64, f64)>| {
        let n = r.len();
        (0..n).filter_map(|i| Some((*r.get(i)?, *r.get((i + 1) % n)?))).map(|(p, q)| p.0 * q.1 - q.0 * p.1).sum::<f64>().abs() / 2.0
    };
    let mut it = rings.iter();
    it.next().map_or(0.0, a) - it.map(a).sum::<f64>()
}

/// Mulberry32, so a seed plants the same jitter.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// `analysis.plantingPoints`: points in rows at a spacing inside each polygon kept by the
/// selection and definition query, as a new point layer (its polygon, row and place in the row),
/// ready to stand as plants. Past [`MAX_POINTS`] the run is refused, with the way out (a wider
/// spacing, fewer polygons); it looks at Cancel as it plants.
fn planting(s: &mut Session, p: &Value) -> CmdResult {
    // The model of another layer, checked before anything is planted.
    let like = match p.get("like").filter(|v| !v.is_null()) {
        Some(v) => {
            let lid = s.layer_id(&json!({"layer": v}))?;
            let mut m = s.map().layer(lid).and_then(|l| l.model.clone()).ok_or("like names a layer without 3D models")?;
            // One of its models of one's own, by name, for every point.
            if let Some(n) = ps(p, "likeModel") {
                let own = m.mesh_named(n).cloned().ok_or_else(|| format!("the layer has no model named '{n}'"))?;
                m.mesh = Some(own);
            }
            // Its own fields aren't the new layer's: one model, height and growth for every point.
            Some(rustgis_map::models::PointModel {
                kind_field: None,
                height_field: None,
                rotation_field: None,
                growth_field: None,
                meshes: Vec::new(),
                ..m
            })
        }
        None => None,
    };
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polygon {
        return Err("plants are set out inside polygons (fields, orchards)".into());
    }
    let num = |k: &str, lo: f64, hi: f64, d: f64| -> Result<f64, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(v) => v.as_f64().filter(|x| x.is_finite() && (lo..=hi).contains(x)).ok_or_else(|| format!("{k} is {lo} to {hi}")),
        }
    };
    let density = match p.get("density") {
        None | Some(Value::Null) => None,
        Some(_) => Some(num("density", 0.01, 1_000_000.0, 100.0)?),
    };
    let by_density = density.map(|d| 100.0 / d.sqrt());
    let spacing = match by_density {
        Some(s) => s,
        None => num("spacing", 0.1, 1000.0, 0.25)?,
    };
    let row_spacing = match by_density {
        Some(s) => s,
        None => num("rowSpacing", 0.1, 1000.0, spacing)?,
    };
    // Each polygon's own count or density, from a field.
    let count_field = match ps(p, "countField") {
        Some(n) => Some((l.dataset.field_index(n).ok_or_else(|| format!("no field named '{n}'"))?, false)),
        None => match ps(p, "densityField") {
            Some(n) => Some((l.dataset.field_index(n).ok_or_else(|| format!("no field named '{n}'"))?, true)),
            None => None,
        },
    };
    let growth_range = match p.get("growthRange") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let r = v.as_array().filter(|a| a.len() == 2).and_then(|a| Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
            match r {
                Some((a, b)) if a.is_finite() && b.is_finite() && (0.0..=200.0).contains(&a) && (0.0..=200.0).contains(&b) => {
                    Some((a.min(b), a.max(b)))
                }
                _ => return Err("growthRange is [lowest, highest], 0 to 200".into()),
            }
        }
    };
    let variety = match p.get("variety") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .filter(|n| (1..=u64::from(rustgis_map::models::MAX_VARIETY)).contains(n))
                .ok_or("variety is 1 to 64 different trees")?,
        ),
    };
    let planted = planted_range(p.get("planted"))?;
    let jitter = num("jitter", 0.0, 0.5, 0.0)?;
    let auto = matches!(p.get("angle"), Some(Value::String(a)) if a.eq_ignore_ascii_case("auto"));
    let angle = if auto { 0.0 } else { num("angle", -360.0, 360.0, 90.0)? };
    let stagger = b(p, "stagger").unwrap_or(false);
    let seed = f(p, "seed").map_or(42, |v| v.clamp(0.0, f64::from(u32::MAX)) as u32);
    let name = super::workflows::out_name(p, format!("{} planting", l.name))?;
    let resolved = l.resolve_rows(&l.dataset, rustgis_map::rows::Policy::SelectionAndQuery, None)?;
    let rows: Vec<usize> = match resolved.rows {
        rustgis_map::rows::Rows::All => (0..l.dataset.features.len()).collect(),
        rustgis_map::rows::Rows::Subset(rows) => rows,
    };
    let system = (l.dataset.coord_crs(), l.dataset.crs);
    let own = rustgis_analysis::works_in(system.0);
    let polygons = if own { std::borrow::Cow::Borrowed(&l.dataset) } else { l.dataset.in_lonlat_leaving_out()?.0 };
    let mut fields =
        vec![Field::new("polygon", FieldType::Integer), Field::new("row", FieldType::Integer), Field::new("plant", FieldType::Integer)];
    if growth_range.is_some() {
        fields.push(Field::new("growth", FieldType::Double));
    }
    if planted.is_some() {
        fields.push(Field::new("planted", FieldType::Date));
    }
    let mut ds = Dataset::new(name, GeometryType::Point, fields);
    let mut no_count = 0usize;
    let mut rng = Rng(seed);
    let mut unusable = 0usize;
    for &r in &rows {
        let Some(g) = polygons.features.row(r).and_then(|f| f.geometry()) else { continue };
        let polys: Vec<&Vec<Vec<Coord>>> = match g {
            Geometry::Polygon(p) => p.iter().collect(),
            _ => continue,
        };
        for poly in polys {
            let pts: Vec<Coord> = poly.iter().flatten().copied().filter(|c| c.is_finite()).collect();
            if pts.len() < 3 {
                unusable += 1;
                continue;
            }
            let n = pts.len() as f64;
            let mid = Coord::new(pts.iter().map(|c| c.x).sum::<f64>() / n, pts.iter().map(|c| c.y).sum::<f64>() / n);
            let plane = if own {
                Plane { o: mid, kx: 1.0, ky: 1.0 }
            } else {
                let k = 111_320.0;
                Plane { o: mid, kx: k * mid.y.to_radians().cos().max(1e-6), ky: k }
            };
            let rings: Vec<Vec<(f64, f64)>> = poly.iter().map(|ring| ring.iter().map(|c| plane.to(*c)).collect()).collect();
            // This polygon's spacing: from its own count or density, else the run's.
            let (spacing, row_spacing) = match count_field {
                None => (spacing, row_spacing),
                Some((fi, per_ha)) => {
                    let n = l.dataset.value(r, fi).as_f64().filter(|v| v.is_finite() && *v > 0.0);
                    let area = ring_area(&rings);
                    match n {
                        Some(n) if area > 0.0 => {
                            let s = if per_ha { 100.0 / n.sqrt() } else { (area / n).sqrt() };
                            let s = s.clamp(0.1, 1000.0);
                            (s, s)
                        }
                        _ => {
                            no_count += 1;
                            continue;
                        }
                    }
                }
            };
            // In the rows' frame: u along a row, v across the rows.
            let a = if auto { longest_side(&rings) } else { angle }.to_radians();
            let (eu, ev) = ((a.sin(), a.cos()), (a.cos(), -a.sin()));
            let frame: Vec<Vec<(f64, f64)>> =
                rings.iter().map(|r| r.iter().map(|&(x, y)| (x * eu.0 + y * eu.1, x * ev.0 + y * ev.1)).collect()).collect();
            let (mut u0, mut u1, mut v0, mut v1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for &(u, v) in frame.iter().flatten() {
                (u0, u1, v0, v1) = (u0.min(u), u1.max(u), v0.min(v), v1.max(v));
            }
            if !(u1 > u0 && v1 > v0 && (u1 - u0).is_finite() && (v1 - v0).is_finite()) {
                unusable += 1;
                continue;
            }
            // Refused before planting when even the bounding box holds too many.
            let room = ((u1 - u0) / spacing + 1.0) * ((v1 - v0) / row_spacing + 1.0);
            if room > (MAX_POINTS * 4) as f64 {
                return Err(format!(
                    "a polygon of {} would take more than {MAX_POINTS} plants at {spacing} m by {row_spacing} m; plant a wider spacing or fewer polygons",
                    l.name
                ));
            }
            let mut row = 0i64;
            let mut v = v0 + row_spacing / 2.0;
            while v < v1 {
                let shift = if stagger && row % 2 == 1 { spacing / 2.0 } else { 0.0 };
                let mut k = 0i64;
                let mut u = u0 + spacing / 2.0 + shift;
                while u < u1 {
                    let (ju, jv) = if jitter > 0.0 {
                        ((rng.next() - 0.5) * 2.0 * jitter * spacing, (rng.next() - 0.5) * 2.0 * jitter * row_spacing)
                    } else {
                        (0.0, 0.0)
                    };
                    let (pu, pv) = (u + ju, v + jv);
                    if inside(&frame, pu, pv) {
                        if ds.features.len() >= MAX_POINTS {
                            return Err(format!("that would plant more than {MAX_POINTS} points; plant a wider spacing or fewer polygons"));
                        }
                        if ds.features.len().is_multiple_of(4096) {
                            rustgis_data::progress::check().map_err(|e| e.to_string())?;
                        }
                        let (x, y) = (pu * eu.0 + pv * ev.0, pu * eu.1 + pv * ev.1);
                        let mut attrs = vec![Attr::Int(r as i64), Attr::Int(row), Attr::Int(k)];
                        if let Some((a, b)) = growth_range {
                            attrs.push(Attr::Float(((a + (b - a) * rng.next()) * 10.0).round() / 10.0));
                        }
                        if let Some((a, b)) = planted {
                            let d = a + ((b - a + 1) as f64 * rng.next()).floor() as i64;
                            attrs.push(rustgis_data::Date::from_days(d.min(b)).map_or(Attr::Null, Attr::Date));
                        }
                        ds.push(Some(Geometry::Point(plane.back(x, y))), attrs);
                    }
                    k += 1;
                    u += spacing;
                }
                row += 1;
                v += row_spacing;
            }
        }
    }
    rustgis_data::progress::check().map_err(|e| e.to_string())?;
    let n = ds.features.len();
    if own {
        (ds.held_in, ds.crs) = system;
    } else {
        super::workflows::hold_as(s, &mut ds, system)?;
    }
    if no_count > 0 {
        let source = s.map().layer(id).map(|l| l.name.clone()).unwrap_or_default();
        s.say(rustgis_data::loss::Note::loss(
            rustgis_data::loss::LossCode::DroppedFeature,
            format!("{}: {no_count} polygon(s) of {source} have no count of plants (or no area), so nothing is planted in them", ds.name),
        ));
    }
    if unusable > 0 {
        let source = s.map().layer(id).map(|l| l.name.clone()).unwrap_or_default();
        s.say(rustgis_data::loss::Note::loss(
            rustgis_data::loss::LossCode::DroppedFeature,
            format!("{}: {unusable} polygon(s) of {source} have no area, so nothing is planted in them", ds.name),
        ));
    }
    let nid = super::layer::add_dataset(s, ds);
    let model = ps(p, "model");
    if let Some(m) = model {
        let mut mp = json!({"layer": nid, "model": m});
        if let Some(g) = p.get("growth").filter(|g| !g.is_null()) {
            mp["growth"] = g.clone();
        }
        if growth_range.is_some() {
            mp["growthField"] = json!("growth");
        }
        if let Some(v) = variety {
            mp["variety"] = json!(v);
        }
        if planted.is_some() {
            mp["plantedField"] = json!("planted");
        }
        s.run("layer.model", &mp)?;
    }
    if let Some(m) = like
        && let Some(l) = s.map_mut().layer_mut(nid)
    {
        l.model = Some(m);
    }
    Ok(json!({"layer": nid, "points": n, "model": model}))
}

/// The first and last day (days from 1970) of a planting: one date, a year (its whole year) or a
/// [from, to] of either.
fn planted_range(v: Option<&Value>) -> Result<Option<(i64, i64)>, String> {
    const BAD: &str = "planted is a date or year (2018, \"2018-06-01\"), or [from, to] of them";
    let one = |v: &Value| -> Option<(i64, i64)> {
        let year = |y: i64| {
            let a = rustgis_data::Date::from_ymd(y, 1, 1)?;
            let b = rustgis_data::Date::from_ymd(y, 12, 31)?;
            Some((i64::from(a.days()), i64::from(b.days())))
        };
        match v {
            Value::Number(n) => n.as_i64().filter(|y| (1000..=3000).contains(y)).and_then(year),
            Value::String(t) => {
                let t = t.trim();
                match t.parse::<i64>() {
                    Ok(y) if (1000..=3000).contains(&y) => year(y),
                    Ok(_) => None,
                    Err(_) => rustgis_data::Date::parse(t).map(|d| (i64::from(d.days()), i64::from(d.days()))),
                }
            }
            _ => None,
        }
    };
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) => match a.as_slice() {
            [x, y] => {
                let (a, b) = (one(x).ok_or(BAD)?, one(y).ok_or(BAD)?);
                Ok(Some((a.0.min(b.0), a.1.max(b.1))))
            }
            _ => Err(BAD.into()),
        },
        Some(v) => one(v).map(Some).ok_or_else(|| BAD.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three farms: a hectare of 40 trees, 4 ha of 400 and a small one of none.
    fn farms() -> Session {
        let mut s = Session::new(crate::Project::default());
        let farm = |x: f64, w: f64, n: i64| {
            let (dx, dy) = (w / (111_320.0 * 11.55_f64.to_radians().cos()), w / 111_320.0);
            json!({"type": "Feature", "properties": {"trees": n}, "geometry": {"type": "Polygon", "coordinates": [[[104.9 + x, 11.55], [104.9 + x + dx, 11.55], [104.9 + x + dx, 11.55 + dy], [104.9 + x, 11.55 + dy], [104.9 + x, 11.55]]]}})
        };
        let fc = json!({"type": "FeatureCollection", "features": [farm(0.0, 100.0, 40), farm(0.01, 200.0, 400), farm(0.02, 50.0, 0)]});
        s.run("layer.addDataText", &json!({"fileName": "farms.geojson", "text": fc.to_string(), "name": "Farms"})).unwrap();
        s
    }

    /// Farms of different sizes, each with its own count of trees: a hectare of 40 cashews
    /// grows about 40, of ten different builds, each of its own age.
    #[test]
    fn farms_fill_with_their_own_counts_of_different_trees() {
        let mut s = farms();
        let mark = s.notice_mark();
        let out = s
            .run(
                "analysis.plantingPoints",
                &json!({"layer": "Farms", "countField": "trees", "model": "cashew", "growthRange": [3, 10], "variety": 10}),
            )
            .unwrap();
        let id = out["layer"].as_u64().unwrap() as u32;
        let l = s.map().layer(id).unwrap();
        let per = |farm: i64| (0..l.dataset.features.len()).filter(|&r| l.dataset.value(r, 0).as_f64() == Some(farm as f64)).count();
        let (a, b) = (per(0), per(1));
        assert!((30..=50).contains(&a), "about 40 on the hectare: {a}");
        assert!((340..=440).contains(&b), "about 400 on 4 ha: {b}");
        assert_eq!(per(2), 0, "a farm of no trees");
        assert!(s.notices_since(mark).iter().any(|n| n.text.contains("no count of plants")), "and it says so");
        let gi = l.dataset.field_index("growth").unwrap();
        assert!((0..l.dataset.features.len()).all(|r| l.dataset.value(r, gi).as_f64().is_some_and(|g| (3.0..=10.0).contains(&g))));
        let m = l.model.as_ref().unwrap();
        assert_eq!((m.variety, m.growth_field.as_deref()), (Some(10), Some("growth")));
        let kinds: std::collections::BTreeSet<u32> = (0..200).map(|r| m.variant(r).0).collect();
        assert_eq!(kinds.len(), 10, "ten different trees");
        // A density in place of a spacing: 100 a hectare.
        let out = s.run("analysis.plantingPoints", &json!({"layer": "Farms", "density": 100})).unwrap();
        let n = out["points"].as_u64().unwrap();
        assert!((450..=560).contains(&n), "about 525 on 5.25 ha: {n}");
        assert!(s.run("analysis.plantingPoints", &json!({"layer": "Farms", "variety": 99})).is_err());
        assert!(s.run("analysis.plantingPoints", &json!({"layer": "Farms", "growthRange": [5]})).is_err());
    }

    #[test]
    fn farms_planted_over_years_grow_with_the_slider() {
        let mut s = farms();
        let out = s
            .run("analysis.plantingPoints", &json!({"layer": "Farms", "countField": "trees", "model": "cashew", "planted": [2015, 2020]}))
            .unwrap();
        let id = out["layer"].as_u64().unwrap() as u32;
        let l = s.map().layer(id).unwrap();
        let pi = l.dataset.field_index("planted").unwrap();
        let (lo, hi) = (rustgis_data::Date::from_ymd(2015, 1, 1).unwrap(), rustgis_data::Date::from_ymd(2020, 12, 31).unwrap());
        let mut years = std::collections::BTreeSet::new();
        for r in 0..l.dataset.features.len() {
            match l.dataset.value(r, pi) {
                Attr::Date(d) => {
                    assert!(d.days() >= lo.days() && d.days() <= hi.days());
                    years.insert(d.ymd().0);
                }
                v => panic!("{v:?}"),
            }
        }
        assert!(years.len() > 3, "{years:?}");
        assert_eq!(l.model.as_ref().unwrap().planted_field.as_deref(), Some("planted"));
        assert!(s.run("analysis.plantingPoints", &json!({"layer": "Farms", "planted": "soon"})).is_err());
        assert!(s.run("analysis.plantingPoints", &json!({"layer": "Farms", "planted": [2015]})).is_err());
    }

    #[test]
    fn inside_keeps_out_of_holes() {
        let rings = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], vec![(4.0, 4.0), (6.0, 4.0), (6.0, 6.0), (4.0, 6.0)]];
        assert!(inside(&rings, 1.0, 1.0));
        assert!(!inside(&rings, 5.0, 5.0), "in the hole");
        assert!(!inside(&rings, 11.0, 5.0));
        assert!((longest_side(&[vec![(0.0, 0.0), (10.0, 0.0), (10.0, 2.0), (0.0, 2.0)]]) - 90.0).abs() < 1e-9, "east");
    }
}
