//! Site Planner: a TestFit-style test fit of a site drawn or picked on the map, as land lots (a
//! ring road, streets, blocks, numbered lots, a 3D house and a tree on each) or as a car park
//! (aisles, stalls at an angle, accessible and EV stalls by the entrance, parked cars), with the
//! counts by parcel. Run again, it replaces its layers, so a site edited on the map is planned
//! afresh (the Site Planner panel does it as the site changes).
//!
//! The geometry is [`rustgis_analysis::siteplan`]'s, in metres: a layer in a projected system is
//! planned in its own units; one in longitude/latitude on a local plane around the site's middle
//! (close within a site's few kilometres). Each feature's polygon (each part of a multipart one) is
//! a parcel, planned on its own; the selection and definition query pick which.

use rustgis_analysis::siteplan::{self, LotsParams, ParkParams, Poly};
use rustgis_data::{Dataset, Date, Field, FieldType, Geometry, GeometryType, Value as Attr};
use rustgis_geom::Coord;
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// The largest parcel planned as lots, and as a car park (square metres): past these the plan
/// would take many seconds (a district's worth of lots); a smaller site is planned instead.
const MAX_LOTS_AREA: f64 = 4_000_000.0;
const MAX_PARKING_AREA: f64 = 1_000_000.0;
/// The most parcels one run plans.
const MAX_PARCELS: usize = 200;

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("site.plan", "Site Planner", "Analyze › Workflows", plan)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": polygons (the site: each polygon a parcel; the selection, if any, picks which), "mode"?: "lots"|"parking" (lots by default), "road"?: metres (a road's width with its sidewalks; 8), "lotWidth"?: metres along the street (10), "lotDepth"?: metres from the street (20), "blockLots"?: lots along a block before a cross street (10), "ringRoad"?: bool (a road all round inside the edge; true), "angle"?: degrees clockwise from north the streets run, or "auto" (the site's longest side), "setback"?: metres a house stands back from its street (3), "houseWidth"?: metres (7), "houseDepth"?: metres (11), "houseType"?: "villa"|"house"|"shophouse"|"stilt house" (villa), "floors"?: 1 to 10 (2), "trees"?: bool (a tree by each house; true), "stallWidth"?: metres (2.5), "stallLength"?: metres (5), "stallAngle"?: 90|60|45 (90), "aisle"?: metres (6 at 90°, 5 at 60°, 4 at 45°), "edge"?: metres of planting along the site's edge (1.5), "orientation"?: degrees the aisles run, or "auto" (the way that holds the most stalls), "entrance"?: [lon, lat] or [x, y] in the layer's system (accessible and EV stalls nearest it; the middle of the longest side), "accessible"?: stalls (one for each 25), "ev"?: share of stalls with EV charging, 0 to 1 (0.05), "cars"?: share of stalls with a parked car, 0 to 1 (0.6), "seed"?: number, "name"?: the new layers' first word (the site's name)} → the layers made and the counts by parcel"#),
    ]
}

/// A local plane around `o` in metres (longitude/latitude), or the layer's own units.
struct Plane {
    o: Coord,
    kx: f64,
    ky: f64,
}

impl Plane {
    fn to(&self, c: Coord) -> [f64; 2] {
        [(c.x - self.o.x) * self.kx, (c.y - self.o.y) * self.ky]
    }
    fn back(&self, p: [f64; 2]) -> Coord {
        Coord::new(self.o.x + p[0] / self.kx, self.o.y + p[1] / self.ky)
    }
    fn poly(&self, p: &[siteplan::Ring]) -> Vec<Vec<Coord>> {
        p.iter()
            .map(|r| {
                let mut ring: Vec<Coord> = r.iter().map(|q| self.back(*q)).collect();
                if let (Some(a), Some(z)) = (ring.first().copied(), ring.last().copied())
                    && a != z
                {
                    ring.push(a);
                }
                ring
            })
            .collect()
    }
}

/// Mulberry32, so a seed parks the same cars.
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

fn area(polys: &[Poly]) -> f64 {
    polys
        .iter()
        .map(|p| {
            p.iter()
                .enumerate()
                .map(|(i, r)| {
                    let n = r.len();
                    let a2: f64 = (0..n).map(|k| r[k][0] * r[(k + 1) % n][1] - r[(k + 1) % n][0] * r[k][1]).sum();
                    if i == 0 { a2.abs() / 2.0 } else { -a2.abs() / 2.0 }
                })
                .sum::<f64>()
        })
        .sum()
}

/// The build-up animation's day for step `n` (the time slider shows the plan growing).
fn day(n: i64) -> Attr {
    Date::from_ymd(2026, 1, 1).and_then(|d| Date::from_days(i64::from(d.days()) + n)).map_or(Attr::Null, Attr::Date)
}

/// `site.plan`: plans each parcel of the site layer as lots or as a car park, replacing the
/// layers an earlier plan of the same name made, and answers the counts by parcel. Runs on the
/// UI thread so the plan follows the site as it is edited: its work is bounded by
/// [`MAX_LOTS_AREA`], [`MAX_PARKING_AREA`] and [`MAX_PARCELS`] (a plan of a hectare takes a few
/// milliseconds), and it looks at Cancel between parcels.
fn plan(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polygon {
        return Err("a site is a polygon layer: draw the site's outline, or pick a parcel layer".into());
    }
    let parking = match ps(p, "mode").unwrap_or("lots") {
        "lots" => false,
        "parking" => true,
        m => return Err(format!("mode is lots or parking, not {m}")),
    };
    let num = |k: &str, lo: f64, hi: f64, d: f64| -> Result<f64, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(v) => v.as_f64().filter(|x| x.is_finite() && (lo..=hi).contains(x)).ok_or_else(|| format!("{k} is {lo} to {hi}")),
        }
    };
    let auto = |k: &str| -> Result<Option<f64>, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(a)) if a.eq_ignore_ascii_case("auto") => Ok(None),
            Some(v) => {
                v.as_f64().filter(|x| x.is_finite()).map(|x| Some(x.rem_euclid(180.0))).ok_or_else(|| format!("{k} is degrees or \"auto\""))
            }
        }
    };
    let prefix = super::workflows::out_name(p, l.name.clone())?;
    let house_type = ps(p, "houseType").unwrap_or("villa").to_string();
    let floors = num("floors", 1.0, 10.0, 2.0)?.round();
    let trees = b(p, "trees").unwrap_or(true);
    let cars_share = num("cars", 0.0, 1.0, 0.6)?;
    let seed = f(p, "seed").map_or(7, |v| v.clamp(0.0, f64::from(u32::MAX)) as u32);
    let lots_p = LotsParams {
        road: num("road", 2.0, 60.0, 8.0)?,
        lot_width: num("lotWidth", 3.0, 500.0, 10.0)?,
        lot_depth: num("lotDepth", 5.0, 500.0, 20.0)?,
        block_lots: num("blockLots", 1.0, 200.0, 10.0)? as usize,
        ring_road: b(p, "ringRoad").unwrap_or(true),
        angle: auto("angle")?,
        setback: num("setback", 0.0, 100.0, 3.0)?,
        house_width: num("houseWidth", 3.0, 200.0, 7.0)?,
        house_depth: num("houseDepth", 3.0, 200.0, 11.0)?,
    };
    let stall_angle = num("stallAngle", 30.0, 90.0, 90.0)?;
    let default_aisle = if stall_angle >= 75.0 {
        6.0
    } else if stall_angle >= 52.0 {
        5.0
    } else {
        4.0
    };
    let mut park_p = ParkParams {
        stall_width: num("stallWidth", 1.5, 6.0, 2.5)?,
        stall_length: num("stallLength", 3.0, 20.0, 5.0)?,
        aisle: num("aisle", 2.5, 20.0, default_aisle)?,
        stall_angle,
        setback: num("edge", 0.0, 50.0, 1.5)?,
        orientation: auto("orientation")?,
        entrance: None,
        accessible: match p.get("accessible") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_u64().filter(|n| *n <= 100_000).ok_or("accessible is a number of stalls")? as usize),
        },
        ev_share: num("ev", 0.0, 1.0, 0.05)?,
    };
    // The parcels, in the plane.
    let resolved = l.resolve_rows(&l.dataset, rustgis_map::rows::Policy::SelectionAndQuery, None)?;
    let rows: Vec<usize> = match resolved.rows {
        rustgis_map::rows::Rows::All => (0..l.dataset.features.len()).collect(),
        rustgis_map::rows::Rows::Subset(rows) => rows,
    };
    let system = (l.dataset.coord_crs(), l.dataset.crs);
    let own = rustgis_analysis::works_in(system.0);
    let polygons = if own { std::borrow::Cow::Borrowed(&l.dataset) } else { l.dataset.in_lonlat_leaving_out()?.0 };
    let mut parts: Vec<Vec<Vec<Coord>>> = Vec::new();
    for &r in &rows {
        if let Some(Geometry::Polygon(ps)) = polygons.features.row(r).and_then(|f| f.geometry()) {
            parts.extend(ps.iter().filter(|p| p.first().is_some_and(|r| r.len() >= 3)).cloned());
        }
    }
    if parts.is_empty() {
        return Err("the site layer has no polygon to plan: draw the site's outline first".into());
    }
    if parts.len() > MAX_PARCELS {
        return Err(format!("{} parcels are more than {MAX_PARCELS} planned at once: select the parcels to plan", parts.len()));
    }
    let all: Vec<Coord> = parts.iter().flatten().flatten().copied().filter(|c| c.is_finite()).collect();
    let n = all.len().max(1) as f64;
    let mid = Coord::new(all.iter().map(|c| c.x).sum::<f64>() / n, all.iter().map(|c| c.y).sum::<f64>() / n);
    let plane = if own {
        Plane { o: mid, kx: 1.0, ky: 1.0 }
    } else {
        let k = 111_320.0;
        Plane { o: mid, kx: k * mid.y.to_radians().cos().max(1e-6), ky: k }
    };
    if let Some(e) = p.get("entrance").and_then(Value::as_array) {
        let (Some(x), Some(y)) = (e.first().and_then(Value::as_f64), e.get(1).and_then(Value::as_f64)) else {
            return Err("entrance is [x, y]".into());
        };
        park_p.entrance = Some(plane.to(Coord::new(x, y)));
    }
    let sites: Vec<Vec<Poly>> =
        parts.iter().map(|poly| vec![poly.iter().map(|r| r.iter().map(|c| plane.to(*c)).collect()).collect()]).collect();
    let cap = if parking { MAX_PARKING_AREA } else { MAX_LOTS_AREA };
    if let Some(big) = sites.iter().map(Vec::as_slice).map(area).find(|a| *a > cap) {
        return Err(format!(
            "a parcel of {:.0} ha is more than the {:.0} ha planned at once as {}: draw a smaller site, or split it into parcels",
            big / 10_000.0,
            cap / 10_000.0,
            if parking { "a car park" } else { "lots" }
        ));
    }
    let mut made: Vec<Dataset> = Vec::new();
    let mut counts = Vec::new();
    let named = |what: &str| format!("{prefix} {what}");
    if parking {
        let mut drive = Dataset::new(
            named("drive"),
            GeometryType::Polygon,
            vec![Field::new("parcel", FieldType::Integer), Field::new("built", FieldType::Date)],
        );
        let mut green = Dataset::new(
            named("planting"),
            GeometryType::Polygon,
            vec![Field::new("parcel", FieldType::Integer), Field::new("built", FieldType::Date)],
        );
        let mut stalls = Dataset::new(
            named("stalls"),
            GeometryType::Polygon,
            vec![
                Field::new("parcel", FieldType::Integer),
                Field::new("stall", FieldType::Integer),
                Field::new("kind", FieldType::Text),
                Field::new("heading", FieldType::Double),
                Field::new("built", FieldType::Date),
            ],
        );
        let mut cars = Dataset::new(
            named("cars"),
            GeometryType::Point,
            vec![Field::new("parcel", FieldType::Integer), Field::new("heading", FieldType::Double), Field::new("built", FieldType::Date)],
        );
        let mut rng = Rng(seed);
        for (i, site) in sites.iter().enumerate() {
            rustgis_data::progress::check().map_err(|e| e.to_string())?;
            let parcel = i as i64 + 1;
            let pl = siteplan::plan_parking(site, &park_p);
            for q in &pl.drive {
                drive.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(0)]);
            }
            for q in &pl.landscape {
                green.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(0)]);
            }
            let step = (pl.stalls.len() / 20).max(1);
            let mut by_kind = [0usize; 3];
            for (k, st) in pl.stalls.iter().enumerate() {
                let built = day(1 + (k / step) as i64);
                by_kind[st.kind as usize] += 1;
                stalls.push(
                    Some(Geometry::Polygon(vec![plane.poly(std::slice::from_ref(&st.ring))])),
                    vec![Attr::Int(parcel), Attr::Int(k as i64 + 1), Attr::Text(st.kind.name().into()), Attr::Float(st.heading), built],
                );
                if st.kind == siteplan::StallKind::Standard && rng.next() < cars_share {
                    cars.push(
                        Some(Geometry::Point(plane.back(st.center))),
                        vec![Attr::Int(parcel), Attr::Float(st.heading), day(22 + (k / step) as i64)],
                    );
                }
            }
            counts.push(json!({
                "parcel": parcel, "stalls": pl.stalls.len(), "standard": by_kind[0], "accessible": by_kind[1], "ev": by_kind[2],
                "orientation": pl.orientation, "area": area(site),
            }));
        }
        made.extend([green, drive, stalls, cars]);
    } else {
        let mut roads = Dataset::new(
            named("roads"),
            GeometryType::Polygon,
            vec![Field::new("parcel", FieldType::Integer), Field::new("built", FieldType::Date)],
        );
        let mut open = Dataset::new(
            named("green"),
            GeometryType::Polygon,
            vec![Field::new("parcel", FieldType::Integer), Field::new("built", FieldType::Date)],
        );
        let mut lots = Dataset::new(
            named("lots"),
            GeometryType::Polygon,
            vec![
                Field::new("parcel", FieldType::Integer),
                Field::new("lot", FieldType::Integer),
                Field::new("block", FieldType::Integer),
                Field::new("area_m2", FieldType::Double),
                Field::new("whole", FieldType::Boolean),
                Field::new("built", FieldType::Date),
            ],
        );
        let mut houses = Dataset::new(
            named("houses"),
            GeometryType::Polygon,
            vec![
                Field::new("parcel", FieldType::Integer),
                Field::new("lot", FieldType::Integer),
                Field::new("type", FieldType::Text),
                Field::new("floors", FieldType::Integer),
                Field::new("built", FieldType::Date),
            ],
        );
        let mut tree_pts = Dataset::new(
            named("trees"),
            GeometryType::Point,
            vec![Field::new("parcel", FieldType::Integer), Field::new("built", FieldType::Date)],
        );
        let mut numbered = 0i64;
        for (i, site) in sites.iter().enumerate() {
            rustgis_data::progress::check().map_err(|e| e.to_string())?;
            let parcel = i as i64 + 1;
            let pl = siteplan::plan_lots(site, &lots_p);
            let blocks = pl.blocks.max(1) as i64;
            for q in &pl.roads {
                roads.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(0)]);
            }
            for q in &pl.open {
                open.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Int(parcel), day(1)]);
            }
            let first = numbered;
            for lot in &pl.lots {
                numbered += 1;
                lots.push(
                    Some(Geometry::Polygon(vec![plane.poly(&lot.poly)])),
                    vec![
                        Attr::Int(parcel),
                        Attr::Int(numbered),
                        Attr::Int(lot.block as i64 + 1),
                        Attr::Float((lot.area * 10.0).round() / 10.0),
                        Attr::Bool(lot.whole),
                        day(1 + lot.block as i64),
                    ],
                );
            }
            for h in &pl.houses {
                let block = pl.lots.get(h.lot).map_or(0, |l| l.block as i64);
                houses.push(
                    Some(Geometry::Polygon(vec![plane.poly(std::slice::from_ref(&h.ring))])),
                    vec![
                        Attr::Int(parcel),
                        Attr::Int(first + h.lot as i64 + 1),
                        Attr::Text(house_type.clone()),
                        Attr::Int(floors as i64),
                        day(1 + blocks + block),
                    ],
                );
            }
            if trees {
                for t in &pl.trees {
                    tree_pts.push(Some(Geometry::Point(plane.back(*t))), vec![Attr::Int(parcel), day(1 + 2 * blocks)]);
                }
            }
            let (site_a, roads_a, open_a) = (area(site), area(&pl.roads), area(&pl.open));
            let lots_a: f64 = pl.lots.iter().map(|l| l.area).sum();
            counts.push(json!({
                "parcel": parcel, "lots": pl.lots.len(), "houses": pl.houses.len(), "blocks": pl.blocks, "angle": pl.angle,
                "area": site_a, "lotArea": lots_a, "roadArea": roads_a, "greenArea": open_a,
                "averageLot": if pl.lots.is_empty() { 0.0 } else { lots_a / pl.lots.len() as f64 },
            }));
        }
        let mut out = vec![roads, open, lots, houses];
        if trees {
            out.push(tree_pts);
        }
        made.extend(out);
    }
    // An earlier plan's layers give way to this one's.
    let names: Vec<String> = made.iter().map(|d| d.name.clone()).collect();
    let mut old: Vec<String> = names.clone();
    old.extend(["roads", "green", "lots", "houses", "trees", "drive", "planting", "stalls", "cars"].iter().map(|w| named(w)));
    old.sort();
    old.dedup();
    for name in &old {
        if s.map().layer_by_name(name).is_some() {
            s.run("layer.remove", &json!({"layer": name}))?;
        }
    }
    // The site an outline over its plan.
    let _ = s.run("layer.noFill", &json!({"layer": id}));
    let mut layers = Vec::new();
    for mut ds in made {
        if own {
            (ds.held_in, ds.crs) = system;
        } else {
            super::workflows::hold_as(s, &mut ds, system)?;
        }
        let name = ds.name.clone();
        let nid = super::layer::add_dataset(s, ds);
        style(s, nid, &name, &prefix)?;
        layers.push(name);
    }
    let total = |k: &str| counts.iter().map(|c| c[k].as_u64().unwrap_or(0)).sum::<u64>();
    let totals = if parking {
        json!({"stalls": total("stalls"), "standard": total("standard"), "accessible": total("accessible"), "ev": total("ev")})
    } else {
        json!({"lots": total("lots"), "houses": total("houses"), "blocks": total("blocks")})
    };
    Ok(json!({"mode": if parking { "parking" } else { "lots" }, "parcels": counts, "totals": totals, "layers": layers}))
}

/// Each layer's look: grey roads and drive, green lots and planting, 3D houses with roofs, trees,
/// white stall lines (accessible blue, EV green) and parked cars.
fn style(s: &mut Session, id: u32, name: &str, prefix: &str) -> Result<(), String> {
    let what = name.strip_prefix(prefix).map(str::trim).unwrap_or(name);
    let l = json!(id);
    match what {
        "roads" | "drive" => {
            s.run("layer.color", &json!({"layer": l, "color": if what == "roads" { "#4B5058FF" } else { "#5B6068FF" }}))?;
            s.run("layer.outline", &json!({"layer": l, "color": "#C9D6C0", "width": 0.6}))?;
        }
        "green" | "planting" => {
            s.run("layer.color", &json!({"layer": l, "color": "#8FBF75FF"}))?;
            s.run("layer.outline", &json!({"layer": l, "color": "#D9EBCB", "width": 0.6}))?;
        }
        "lots" => {
            s.run("layer.color", &json!({"layer": l, "color": "#5E8E4CFF"}))?;
            s.run("layer.outline", &json!({"layer": l, "color": "#D9EBCB", "width": 0.9}))?;
        }
        "houses" => {
            s.run("layer.color", &json!({"layer": l, "color": "#F4F1EAFF"}))?;
            s.run("layer.outline", &json!({"layer": l, "color": "#8C8C8C", "width": 0.4}))?;
            s.run("layer.buildingTypes", &json!({"layer": l, "field": "type"}))?;
            s.run("layer.floors", &json!({"layer": l, "field": "floors", "floorHeight": 3.2}))?;
        }
        "trees" => {
            s.run("layer.model", &json!({"layer": l, "model": "tree", "height": 6}))?;
        }
        "stalls" => {
            s.run("layer.color", &json!({"layer": l, "color": "#00000000"}))?;
            s.run("layer.outline", &json!({"layer": l, "color": "#FFFFFF", "width": 0.8}))?;
            s.run("layer.symbology", &json!({"layer": l, "type": "unique", "field": "kind"}))?;
            for (v, c) in [("standard", "#00000000"), ("accessible", "#2F80EDFF"), ("ev", "#27AE60FF")] {
                // A kind the plan has none of has no class.
                let _ = s.run("layer.classStyle", &json!({"layer": l, "value": v, "color": c, "outline": "#FFFFFF", "outlineWidth": 0.8}));
            }
        }
        "cars" => {
            s.run("layer.model", &json!({"layer": l, "model": "car", "rotationField": "heading"}))?;
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(s: &mut Session) {
        // About 200 m × 120 m near Phnom Penh.
        let fc = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {"name": "A"}, "geometry": {"type": "Polygon", "coordinates": [[[104.90, 11.55], [104.90184, 11.55], [104.90184, 11.55108], [104.90, 11.55108], [104.90, 11.55]]]}}]});
        s.run("layer.addDataText", &json!({"fileName": "site.geojson", "text": fc.to_string(), "name": "Site"})).unwrap();
    }

    #[test]
    fn a_site_plans_as_lots_and_again_as_a_car_park_replacing_its_layers() {
        let mut s = Session::new(crate::Project::default());
        site(&mut s);
        let r = s.run("site.plan", &json!({"layer": "Site"})).unwrap();
        let lots = r["totals"]["lots"].as_u64().unwrap();
        assert!(lots >= 60, "{r}");
        assert!(r["totals"]["houses"].as_u64().unwrap() >= lots * 8 / 10, "{r}");
        for n in ["Site roads", "Site lots", "Site houses", "Site trees", "Site green"] {
            assert!(s.map().layer_by_name(n).is_some(), "{n}: {r}");
        }
        // Planned again, the layers are replaced, not doubled.
        let before = s.map().layers.len();
        s.run("site.plan", &json!({"layer": "Site", "lotWidth": 12})).unwrap();
        assert_eq!(s.map().layers.len(), before);
        // As a car park: the lots' layers give way to stalls.
        let r = s.run("site.plan", &json!({"layer": "Site", "mode": "parking", "cars": 1.0})).unwrap();
        assert!(r["totals"]["stalls"].as_u64().unwrap() >= 300, "{r}");
        assert!(r["totals"]["accessible"].as_u64().unwrap() >= 1);
        assert!(s.map().layer_by_name("Site lots").is_none() && s.map().layer_by_name("Site stalls").is_some());
        assert!(s.map().layer_by_name("Site cars").is_some_and(|l| !l.dataset.features.is_empty()));
        // Junk and refusals.
        assert!(s.run("site.plan", &json!({"layer": "Site", "mode": "zoo"})).is_err());
        assert!(s.run("site.plan", &json!({"layer": "Site", "lotWidth": -3})).is_err());
        assert!(s.run("site.plan", &json!({"layer": "Site cars"})).is_err(), "points are no site");
    }
}
