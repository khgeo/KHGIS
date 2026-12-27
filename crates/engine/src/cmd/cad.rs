//! A CAD program's work: layers saved as an AutoCAD drawing, and features drawn with its tools
//! (offset, mirror, array, fillet, chamfer, trim, extend, dimensions). Lengths are measured flat
//! on the layer's own grid when it is held in one (UTM, a national grid), else on the map's when
//! it is on one, else on the UTM zone at the place.

use rustgis_analysis::drafting::{self, Corner};
use rustgis_data::cad::{CadItem, CadLabel, CadLayer};
use rustgis_data::raster::{Crs, Reprojection};
use rustgis_data::{Dataset, Geometry, GeometryType};
use rustgis_geom::{Coord, Extent};
use serde_json::{Value, json};

use super::design::{Change, OwnGrid, apply_with, held_places, need_editable, need_editable_selection};
use super::exports::{Work, Wrote};
use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

type Line = Vec<Coord>;

/// The tools used on the map (`Tool::Cad`): (tool, tool code, label).
pub const CAD_TOOLS: &[(&str, &str, &str)] = &[
    ("offset", "cadOffset", "Offset Lines"),
    ("mirror", "cadMirror", "Mirror"),
    ("array", "cadArray", "Array"),
    ("fillet", "cadFillet", "Fillet"),
    ("chamfer", "cadChamfer", "Chamfer"),
    ("trim", "cadTrim", "Trim Lines"),
    ("extend", "cadExtend", "Extend Lines"),
    ("dimension", "cadDimension", "Dimension"),
];

/// The layer dimensions are drawn in.
pub const DIMENSIONS: &str = "Dimensions";

/// The most copies an array makes.
const MAX_COPIES: usize = 10_000;
/// The most features looked at for one to trim at or extend to.
const MAX_NEAR: usize = 20_000;

pub fn commands() -> Vec<C> {
    let none = crate::policy::Effects::NONE;
    vec![
        C::new("share.exportCad", "Export CAD Drawing", "Publish › Output", |s, p| super::exports::write_here(s, p, "share.exportCad")).roles(&[]).effects(none.with(crate::policy::Effect::Files))
            .view()
            .params(r#"{"path": "*.dxf|*.dwg", "layers"?: [name|id] (default: every feature layer shown), "crs"?: "the drawing's coordinate system, EPSG:… (default: the map's when it is in metres, else the UTM zone of the features)", "labels"?: "bool: labels as text, on layers of their own (default true)", "fills"?: "bool: polygons filled as on the map (default false: outlines)", "textHeight"?: "in the drawing's units (default: as large as on the map now)"} A field named z, elevation, elev, alt or contour gives each feature its height"#),
        C::new("edit.offset", "Offset", "Edit › CAD", offset).roles(&[]).effects(none)
            .when(need_editable_selection)
            .params(r#"{"distance": number, "side"?: "left"|"right" (of a line's direction)|"out"|"in" (of a polygon)|"both", "towards"?: [lon, lat] (the side that place is on), "copies"?: number (each a distance further; default 1), "keep"?: "bool (default true); false moves the feature there instead of copying it", "units"?: "Meters"|"Feet"|"Kilometers"|"Miles"}"#),
        C::new("edit.mirror", "Mirror", "Edit › CAD", mirror).roles(&[]).effects(none)
            .when(need_editable_selection)
            .params(r#"{"from": [lon, lat], "to": [lon, lat] (the line they are mirrored over), "keep"?: "bool: the originals stay (default true)"}"#),
        C::new("edit.array", "Array", "Edit › CAD", array).roles(&[]).effects(none)
            .when(need_editable_selection)
            .params(r#"{"rows"?: number, "columns"?: number, "dx"?: metres between columns (east), "dy"?: metres between rows (north), "turn"?: degrees the grid is turned, anticlockwise, "count"?: how many go round a place instead, "center"?: [lon, lat] (that place), "sweep"?: degrees the copies go round (default 360), "rotate"?: "bool: each turned with it (default true)"}; the originals are the first"#),
        C::new("edit.fillet", "Fillet", "Edit › CAD", |s, p| corner(s, p, true)).roles(&[]).effects(none)
            .when(need_editable)
            .params(r#"{"radius": number (0: a sharp corner), "at"?: [lon, lat] (the corner nearest it, of the layer's line or polygon there; default: every corner of those selected), "layer"?, "units"?}; two lines selected are made one, met at that corner"#),
        C::new("edit.chamfer", "Chamfer", "Edit › CAD", |s, p| corner(s, p, false)).roles(&[]).effects(none)
            .when(need_editable)
            .params(r#"{"distance": number (from the corner, along both sides), "at"?: [lon, lat] (the corner nearest it; default: every corner of those selected), "layer"?, "units"?}; two lines selected are made one, met at that corner"#),
        C::new("edit.trim", "Trim", "Edit › CAD", |s, p| to_others(s, p, true)).roles(&[]).effects(none)
            .when(need_editable)
            .params(r#"{"at": [lon, lat] (on the stretch of the line to take out), "layer"?} cuts the line there back to the lines and outlines shown that cross it"#),
        C::new("edit.extend", "Extend", "Edit › CAD", |s, p| to_others(s, p, false)).roles(&[]).effects(none)
            .when(need_editable)
            .params(r#"{"at": [lon, lat] (by the end of the line to carry on), "layer"?} carries it on to the first line or outline shown ahead of it"#),
        C::new("edit.dimension", "Dimension", "Edit › CAD", dimension).roles(&[]).effects(none)
            .params(r#"{"from": [lon, lat], "to": [lon, lat], "through"?: [lon, lat] (where its line goes), "kind"?: "aligned" (default)|"horizontal"|"vertical", "tick"?: metres} draws it in the layer Dimensions, made when there is none"#),
    ]
}

fn point(p: &Value, key: &str) -> Result<Option<Coord>, String> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let c = v.as_array().and_then(|a| Some(Coord::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    c.filter(|c| c.is_finite() && c.y.abs() <= 90.0).map(Some).ok_or_else(|| format!("{key} is [lon, lat]"))
}

fn need_point(p: &Value, key: &str) -> Result<Coord, String> {
    point(p, key)?.ok_or_else(|| format!("{key} is [lon, lat]"))
}

/// The UTM zone a place is in.
fn utm(c: Coord) -> Result<Crs, String> {
    let zone = rustgis_geom::utm::utm_zone(c).ok_or("these places are too near a pole to be drawn flat")?;
    Crs::parse(&format!("EPSG:{}", if c.y < 0.0 { 32700 } else { 32600 } + u32::from(zone)))
}

/// The map's grid, when it is on one in metres.
fn map_grid(s: &Session) -> Option<Crs> {
    super::share::map_crs(s.map()).ok().filter(|c| rustgis_analysis::works_in(*c) && (c.unit_and_axes().0 - 1.0).abs() < 1e-9)
}

/// The flat plane an edit of a layer is worked out on.
struct Plane {
    /// The layer's own grid: its features are read and written as they are stored.
    own: Option<OwnGrid>,
    /// From longitude and latitude to the plane, and back.
    to: Reprojection,
    back: Reprojection,
    unit_m: f64,
}

impl Plane {
    fn of(s: &Session, id: u32, near: Option<Coord>) -> Result<Plane, String> {
        let l = s.map().layer(id).ok_or("no such layer")?;
        if let Some(grid) = OwnGrid::of(l) {
            return Ok(Plane {
                own: Some(grid),
                to: l.dataset.shown_from_lonlat()?,
                back: l.dataset.shown_conversion()?,
                unit_m: grid.unit_m,
            });
        }
        let at = near
            .or_else(|| {
                let row = *l.selection.first()?;
                let e = l.dataset.shown_conversion().ok()?.geometry(l.dataset.features.geometry(row)?).extent();
                Some(e.center())
            })
            .ok_or("nothing selected has a shape")?;
        let crs = map_grid(s).map_or_else(|| utm(at), Ok)?;
        Ok(Plane { own: None, to: Crs::LonLat.to(crs)?, back: crs.to(Crs::LonLat)?, unit_m: 1.0 })
    }

    fn place(&self, c: Coord) -> Result<Coord, String> {
        self.to.point(c).ok_or_else(|| "a place given is off the plane it is drawn on".into())
    }

    /// Row `row` of layer `id` on the plane.
    fn shape(&self, s: &Session, id: u32, row: usize) -> Option<Geometry> {
        let ds = &s.map().layer(id)?.dataset;
        let g = ds.features.geometry(row)?;
        if self.own.is_some() {
            return Some(g.clone());
        }
        self.to.whole_geometry(&*Dataset::converted_to_lonlat(&ds.shown_conversion().ok()?, g)?)
    }

    /// A shape on the plane in layer `id`'s own coordinates: what it kept of `was` as it was stored.
    fn stored(&self, s: &Session, id: u32, g: &Geometry, was: Option<usize>) -> Result<Geometry, String> {
        super::edit::validate(g)?;
        if self.own.is_some() {
            return Ok(g.clone());
        }
        let lost = "part of the result is off the map";
        let g = self.back.whole_geometry(g).ok_or(lost)?;
        let ds = &s.map().layer(id).ok_or("no such layer")?.dataset;
        let before = match was.and_then(|r| ds.features.geometry(r)) {
            Some(b) => Some(Dataset::converted_to_lonlat(&ds.shown_conversion()?, b).ok_or(lost)?.into_owned()),
            None => None,
        };
        // A place that came through both conversions unmoved is the one it was.
        let mut kept = std::collections::HashMap::new();
        let key = |c: Coord| ((c.x * 1e9).round() as i64, (c.y * 1e9).round() as i64);
        if let Some(b) = &before {
            b.for_each_coord(|c| {
                kept.insert(key(c), c);
            });
        }
        let g = g.map_coords(&|c| kept.get(&key(c)).copied().unwrap_or(c));
        let originals: Vec<&Geometry> = was.and_then(|r| ds.features.geometry(r)).into_iter().collect();
        let held = held_places(s, id, &originals, &[&g]);
        ds.edit_from_lonlat(g, &held)
    }

    /// A step in metres east and north, on the plane.
    fn step(&self, e: f64, n: f64) -> Coord {
        self.own.map_or(Coord::new(e, n), |g| g.step(e, n))
    }
}

/// What an edit does to a layer: shapes put on rows, features added with another's values, and
/// rows taken out, all on the plane.
#[derive(Default)]
struct Edit {
    put: Vec<(usize, Geometry)>,
    add: Vec<(usize, Geometry)>,
    gone: Vec<usize>,
}

/// Makes the edit as one step, and selects what it made or changed.
fn make(s: &mut Session, id: u32, plane: &Plane, mut e: Edit) -> Result<Vec<usize>, String> {
    let put: Vec<(usize, Geometry)> =
        e.put.iter().map(|(r, g)| Ok((*r, plane.stored(s, id, g, Some(*r))?))).collect::<Result<_, String>>()?;
    let add: Vec<(usize, Geometry)> =
        e.add.iter().map(|(r, g)| Ok((*r, plane.stored(s, id, g, Some(*r))?))).collect::<Result<_, String>>()?;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    let mut changes = Vec::new();
    let mut rows = Vec::new();
    e.gone.sort_unstable();
    e.gone.dedup();
    let after = |row: usize| row - e.gone.iter().filter(|g| **g < row).count();
    for (row, g) in put {
        let before = l.dataset.features.row(row).ok_or("no such row")?.to_feature();
        l.dataset.features.set_geometry(row, Some(g));
        changes.push(Change { before: Some(before), row: Some(after(row)) });
        rows.push(after(row));
    }
    for (from, g) in add {
        let attrs = l.dataset.features.row(from).ok_or("no such row")?.values().cloned().collect();
        l.dataset.push(Some(g), attrs);
        let row = after(l.dataset.features.len() - 1);
        changes.push(Change { before: None, row: Some(row) });
        rows.push(row);
    }
    for r in e.gone.iter().rev() {
        changes.push(Change { before: l.dataset.features.remove_row(*r), row: None });
    }
    l.selection.clone_from(&rows);
    l.touch_geometry();
    // Added ones carry the values of the feature they came from.
    apply_with(s, id, changes, false)?;
    Ok(rows)
}

/// The one layer with a selection, and the rows selected.
fn selected(s: &Session) -> Result<(u32, Vec<usize>), String> {
    let mut with = s.map().layers.iter().filter(|l| !l.selection.is_empty() && !l.is_raster());
    let (Some(l), None) = (with.next(), with.next()) else { return Err("select features of one layer".into()) };
    if l.dataset.windowed {
        return Err(format!("'{}' is read in place: load it into the project to edit it", l.name));
    }
    let mut rows = l.selection.clone();
    rows.sort_unstable();
    rows.dedup();
    Ok((l.id, rows))
}

fn metres(p: &Value, key: &str) -> Result<f64, String> {
    let unit = super::design::distance_unit_metres(p)?;
    let v = f(p, key).ok_or_else(|| format!("{key} is required"))? * unit;
    if v.is_finite() && v.abs() < 1e7 { Ok(v) } else { Err(format!("{key} is too large")) }
}

fn inside(rings: &[Line], p: Coord) -> bool {
    let mut odd = false;
    for r in rings {
        for (a, b) in r.iter().zip(r.iter().skip(1)) {
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                odd = !odd;
            }
        }
    }
    odd
}

/// A shape moved over by `d`: a line's left, or a polygon's outside (its holes then smaller).
fn moved_over(g: &Geometry, d: f64) -> Option<Geometry> {
    match g {
        Geometry::Line(parts) => {
            let closed = |l: &Line| l.len() > 3 && l.first() == l.last();
            let out: Vec<Line> = parts.iter().flat_map(|l| drafting::offset(l, d, closed(l))).collect();
            (!out.is_empty()).then_some(Geometry::Line(out))
        }
        Geometry::Polygon(parts) => {
            let mut out = Vec::new();
            for rings in parts {
                let Some((outer, holes)) = rings.split_first() else { continue };
                let holes: Vec<Line> = holes.iter().flat_map(|h| drafting::grow(h, -d)).collect();
                for o in drafting::grow(outer, d) {
                    let within = |h: &&Line| h.first().is_some_and(|c| inside(std::slice::from_ref(&o), *c));
                    let mine: Vec<Line> = holes.iter().filter(within).cloned().collect();
                    out.push([vec![o], mine].concat());
                }
            }
            (!out.is_empty()).then_some(Geometry::Polygon(out))
        }
        _ => None,
    }
}

fn offset(s: &mut Session, p: &Value) -> CmdResult {
    let (id, rows) = selected(s)?;
    let plane = Plane::of(s, id, None)?;
    let d = metres(p, "distance")? / plane.unit_m;
    if d <= 0.0 {
        return Err("distance must be above zero: the side says which way".into());
    }
    let towards = point(p, "towards")?.map(|c| plane.place(c)).transpose()?;
    let copies = f(p, "copies").unwrap_or(1.0).round().clamp(1.0, 1000.0) as usize;
    let keep = b(p, "keep").unwrap_or(true);
    let side = ps(p, "side").map(str::to_ascii_lowercase);
    let mut e = Edit::default();
    let mut left = 0usize;
    for r in rows {
        let Some(g) = plane.shape(s, id, r) else { continue };
        let ways: Vec<f64> = match (side.as_deref(), towards, &g) {
            (Some("both"), ..) => vec![1.0, -1.0],
            (Some("left" | "out"), ..) => vec![1.0],
            (Some("right" | "in"), ..) => vec![-1.0],
            (Some(o), ..) => return Err(format!("side is left, right, in, out or both, not '{o}'")),
            (None, Some(c), Geometry::Polygon(parts)) => vec![if parts.iter().any(|r| inside(r, c)) { -1.0 } else { 1.0 }],
            (None, Some(c), Geometry::Line(parts)) => {
                let near = parts.iter().min_by(|a, b| drafting::off(c, a).total_cmp(&drafting::off(c, b)));
                vec![if near.is_some_and(|l| drafting::is_left(l, c)) { 1.0 } else { -1.0 }]
            }
            // Which side isn't said: a polygon larger, a line to its left.
            _ => vec![1.0],
        };
        let mut made: Vec<Geometry> = Vec::new();
        for way in ways {
            made.extend((1..=copies).filter_map(|n| moved_over(&g, way * d * n as f64)));
        }
        if made.is_empty() {
            left += 1;
        }
        let mut made = made.into_iter();
        if !keep && let Some(first) = made.next() {
            e.put.push((r, first));
        }
        e.add.extend(made.map(|g| (r, g)));
    }
    if e.put.is_empty() && e.add.is_empty() {
        return Err("nothing would be left of it: give a shorter distance, and lines or polygons".into());
    }
    let rows = make(s, id, &plane, e)?;
    if left > 0 {
        s.warn(format!("{left} of the features left nothing at that distance"));
    }
    Ok(json!({"rows": rows}))
}

/// A shape with every place moved by `to`; `flipped` where that turns it over, so its outlines
/// go round the same way as before.
fn carried(g: &Geometry, flipped: bool, to: impl Fn(Coord) -> Coord) -> Geometry {
    match g.map_coords(&to) {
        Geometry::Polygon(mut parts) if flipped => {
            parts.iter_mut().flatten().for_each(|r| r.reverse());
            Geometry::Polygon(parts)
        }
        g => g,
    }
}

fn mirror(s: &mut Session, p: &Value) -> CmdResult {
    let (id, rows) = selected(s)?;
    let (from, to) = (need_point(p, "from")?, need_point(p, "to")?);
    let plane = Plane::of(s, id, Some(from))?;
    let (a, c) = (plane.place(from)?, plane.place(to)?);
    let (dx, dy) = (c.x - a.x, c.y - a.y);
    let long = dx * dx + dy * dy;
    if long <= 0.0 {
        return Err("the mirror line needs two places".into());
    }
    let over = |q: Coord| {
        let t = ((q.x - a.x) * dx + (q.y - a.y) * dy) / long;
        Coord::new(2.0 * (a.x + t * dx) - q.x, 2.0 * (a.y + t * dy) - q.y)
    };
    let made: Vec<(usize, Geometry)> = rows.iter().filter_map(|r| Some((*r, carried(&plane.shape(s, id, *r)?, true, over)))).collect();
    let keep = b(p, "keep").unwrap_or(true);
    let e = if keep { Edit { add: made, ..Edit::default() } } else { Edit { put: made, ..Edit::default() } };
    let rows = make(s, id, &plane, e)?;
    Ok(json!({"rows": rows}))
}

fn array(s: &mut Session, p: &Value) -> CmdResult {
    let (id, rows) = selected(s)?;
    let center = point(p, "center")?;
    let plane = Plane::of(s, id, center)?;
    let shapes: Vec<(usize, Geometry)> = rows.iter().filter_map(|r| Some((*r, plane.shape(s, id, *r)?))).collect();
    let whole = |key: &str| f(p, key).map_or(1, |n| n.round().clamp(1.0, 100_000.0) as usize);
    let mut add = Vec::new();
    let too_many = || format!("at most {MAX_COPIES} copies at once");
    if let Some(c) = center {
        let n = whole("count");
        if n < 2 {
            return Err("count is how many there will be, 2 or more".into());
        }
        if n * shapes.len() > MAX_COPIES {
            return Err(too_many());
        }
        let c = plane.place(c)?;
        let sweep = f(p, "sweep").unwrap_or(360.0).clamp(-360.0, 360.0);
        // Round a whole circle the last would lie on the first.
        let each = sweep / if sweep.abs() >= 360.0 { n } else { n - 1 } as f64;
        let turn = b(p, "rotate").unwrap_or(true);
        for i in 1..n {
            let (sin, cos) = (each * i as f64).to_radians().sin_cos();
            let round = |q: Coord| Coord::new(c.x + (q.x - c.x) * cos - (q.y - c.y) * sin, c.y + (q.x - c.x) * sin + (q.y - c.y) * cos);
            for (r, g) in &shapes {
                let to = if turn {
                    carried(g, false, round)
                } else {
                    let m = g.extent().center();
                    let at = round(m);
                    carried(g, false, |q| Coord::new(q.x + at.x - m.x, q.y + at.y - m.y))
                };
                add.push((*r, to));
            }
        }
    } else {
        let (n, m) = (whole("rows"), whole("columns"));
        if n * m < 2 {
            return Err("give rows and columns, or a count and a center".into());
        }
        if n.saturating_mul(m).saturating_mul(shapes.len()) > MAX_COPIES {
            return Err(too_many());
        }
        let (dx, dy) = (f(p, "dx").unwrap_or(0.0), f(p, "dy").unwrap_or(0.0));
        if (m > 1 && dx == 0.0) || (n > 1 && dy == 0.0) || !dx.is_finite() || !dy.is_finite() {
            return Err("dx and dy are the metres between columns and rows".into());
        }
        let (sin, cos) = f(p, "turn").unwrap_or(0.0).to_radians().sin_cos();
        for i in 0..n {
            for j in (0..m).filter(|j| i + j > 0) {
                let (x, y) = (dx * j as f64, dy * i as f64);
                let d = plane.step(x * cos - y * sin, x * sin + y * cos);
                add.extend(shapes.iter().map(|(r, g)| (*r, carried(g, false, |q| Coord::new(q.x + d.x, q.y + d.y)))));
            }
        }
    }
    let made = add.len();
    make(s, id, &plane, Edit { add, ..Edit::default() })?;
    Ok(json!({"added": made}))
}

/// Each line of a shape: a line's parts, or a polygon's outlines.
fn lines_of(g: &Geometry) -> Vec<&Line> {
    match g {
        Geometry::Line(parts) => parts.iter().collect(),
        Geometry::Polygon(parts) => parts.iter().flatten().collect(),
        _ => Vec::new(),
    }
}

/// The line or polygon of layer `id` nearest a place, within some pixels of it: its row.
fn nearest(s: &Session, id: u32, plane: &Plane, at: Coord) -> Result<usize, String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    // On the page, a finger's width; at least a metre, for a script with no page in mind.
    let reach = (s.map().ground_res() * 14.0).max(1.0);
    let pad = reach / 90_000.0;
    let wide = pad / at.y.to_radians().cos().max(0.05);
    let near = Extent { min_x: at.x - wide, min_y: at.y - pad, max_x: at.x + wide, max_y: at.y + pad };
    let c = plane.place(at)?;
    l.rows_touching(&l.dataset.extent_from_lonlat(&near))
        .into_iter()
        .filter_map(|r| {
            let g = plane.shape(s, id, r)?;
            let d = lines_of(&g).into_iter().map(|l| drafting::off(c, l)).fold(f64::INFINITY, f64::min);
            // A selected one is taken before another as near.
            Some((d - if l.selection.contains(&r) { reach / plane.unit_m * 0.3 } else { 0.0 }, d, r))
        })
        .filter(|(_, d, _)| *d <= reach / plane.unit_m)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(.., r)| r)
        .ok_or_else(|| format!("no line or outline of '{}' is there", l.name))
}

fn edited_layer(s: &Session, p: &Value) -> Result<u32, String> {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.is_raster() || !matches!(l.geometry_type(), GeometryType::Polyline | GeometryType::Polygon) {
        return Err(format!("'{}' isn't a line or polygon layer", l.name));
    }
    if l.dataset.windowed {
        return Err(format!("'{}' is read in place: load it into the project to edit it", l.name));
    }
    Ok(id)
}

fn corner(s: &mut Session, p: &Value, round: bool) -> CmdResult {
    let size_m = metres(p, if round { "radius" } else { "distance" })?;
    if size_m < 0.0 || (!round && size_m == 0.0) {
        return Err(if round { "radius can't be below zero" } else { "distance must be above zero" }.into());
    }
    let at = point(p, "at")?;
    let (id, rows) = match at {
        Some(_) => (edited_layer(s, p)?, Vec::new()),
        None => selected(s)?,
    };
    let plane = Plane::of(s, id, at)?;
    let size = size_m / plane.unit_m;
    let how = if round { Corner::Round(size) } else { Corner::Cut(size) };
    let sharp = round && size == 0.0;
    if let Some(at) = at {
        let row = nearest(s, id, &plane, at)?;
        let c = plane.place(at)?;
        let mut g = plane.shape(s, id, row).ok_or("the feature has no shape")?;
        let all: Vec<&mut Line> = match &mut g {
            Geometry::Line(parts) => parts.iter_mut().collect(),
            Geometry::Polygon(parts) => parts.iter_mut().flatten().collect(),
            _ => Vec::new(),
        };
        let line = all.into_iter().min_by(|a, b| drafting::off(c, a).total_cmp(&drafting::off(c, b))).ok_or("the feature has no line")?;
        let closed = line.len() > 3 && line.first() == line.last();
        let i = drafting::nearest_corner(line, closed, c).ok_or("the line has no corner")?;
        let (new, n) = drafting::corners(line, closed, how, Some(i));
        if n == 0 {
            return Err("the sides at that corner are too short for it: give a smaller size".into());
        }
        *line = new;
        make(s, id, &plane, Edit { put: vec![(row, g)], ..Edit::default() })?;
        return Ok(json!({"row": row, "corners": 1}));
    }
    // Two lines: made one.
    if let [a, b] = rows.as_slice()
        && let (Some(Geometry::Line(x)), Some(Geometry::Line(y))) = (plane.shape(s, id, *a), plane.shape(s, id, *b))
        && let ([x], [y]) = (x.as_slice(), y.as_slice())
    {
        let joined = drafting::join(x, y, (!sharp).then_some(how))
            .ok_or("the two lines don't meet there: they lie side by side, or are too short for that size")?;
        let rows = make(s, id, &plane, Edit { put: vec![(*a, Geometry::Line(vec![joined]))], gone: vec![*b], ..Edit::default() })?;
        return Ok(json!({"rows": rows, "corners": 1}));
    }
    if sharp {
        return Err("a radius of zero joins two lines: select two of one layer".into());
    }
    let mut e = Edit::default();
    let mut done = 0;
    let mut all = 0;
    for r in rows {
        let Some(mut g) = plane.shape(s, id, r) else { continue };
        let mut mine = 0;
        let mut each = |line: &mut Line| {
            let closed = line.len() > 3 && line.first() == line.last();
            all += line.len().saturating_sub(if closed { 1 } else { 2 });
            let (new, n) = drafting::corners(line, closed, how, None);
            *line = new;
            mine += n;
        };
        match &mut g {
            Geometry::Line(parts) => parts.iter_mut().for_each(&mut each),
            Geometry::Polygon(parts) => parts.iter_mut().flatten().for_each(&mut each),
            _ => {}
        }
        if mine > 0 {
            done += mine;
            e.put.push((r, g));
        }
    }
    if done == 0 {
        return Err("no corner of the selected features has sides long enough for it: give a smaller size".into());
    }
    make(s, id, &plane, e)?;
    if done < all {
        s.warn(format!("{} corners were left as they were: their sides are too short for it", all - done));
    }
    Ok(json!({"corners": done}))
}

/// Every line and outline shown within a box, on the plane, but one feature's.
fn others(s: &Session, plane: &Plane, within: &Extent, but: (u32, usize)) -> Vec<Line> {
    let mut out = Vec::new();
    let mut seen = 0;
    for l in s.map().layers.iter().filter(|l| l.visible && !l.is_raster() && l.name != DIMENSIONS) {
        if !matches!(l.geometry_type(), GeometryType::Polyline | GeometryType::Polygon) {
            continue;
        }
        let shown = l.query_rows(&l.dataset);
        // In the plane's own system the shapes are read as they are.
        let same = plane.own.is_some_and(|g| g.crs == l.dataset.coord_crs());
        let Ok(to) = l.dataset.shown_conversion() else { continue };
        for r in l.rows_touching(&l.dataset.extent_from_lonlat(within)) {
            if (l.id, r) == but || shown.as_ref().is_some_and(|q| q.get(r) == Some(&false)) {
                continue;
            }
            seen += 1;
            if seen > MAX_NEAR {
                return out;
            }
            let Some(g) = l.dataset.features.geometry(r) else { continue };
            let g = if same { g.clone() } else { plane.to.geometry(&to.geometry(g)) };
            out.extend(lines_of(&g).into_iter().cloned());
        }
    }
    out
}

fn to_others(s: &mut Session, p: &Value, trim: bool) -> CmdResult {
    let at = need_point(p, "at")?;
    let id = edited_layer(s, p)?;
    if s.map().layer(id).is_some_and(|l| l.geometry_type() != GeometryType::Polyline) {
        return Err("only lines are trimmed and extended: Cut Polygon and Reshape change polygons".into());
    }
    let plane = Plane::of(s, id, Some(at))?;
    let row = nearest(s, id, &plane, at)?;
    let c = plane.place(at)?;
    let Some(Geometry::Line(mut parts)) = plane.shape(s, id, row) else { return Err("the feature has no line".into()) };
    let i = (0..parts.len())
        .min_by(|a, b| {
            let d = |i: &usize| parts.get(*i).map_or(f64::INFINITY, |l| drafting::off(c, l));
            d(a).total_cmp(&d(b))
        })
        .ok_or("the feature has no line")?;
    let line = parts.remove(i);
    // How far ahead a line is looked for: twice its length, and at least what is on the screen.
    let long: f64 = line.iter().zip(line.iter().skip(1)).map(|(a, b)| (a.x - b.x).hypot(a.y - b.y)).sum();
    let far = (long * 2.0).max(s.map().ground_res() * 3000.0 / plane.unit_m).min(100_000.0 / plane.unit_m);
    let mut e = Geometry::Line(vec![line.clone()]).extent();
    if !trim {
        e = Extent { min_x: e.min_x - far, min_y: e.min_y - far, max_x: e.max_x + far, max_y: e.max_y + far };
    }
    let near = others(s, &plane, &plane.back.extent(&e), (id, row));
    let made: Vec<Line> = if trim { drafting::trim(&line, c, &near)? } else { vec![drafting::extend(&line, c, &near, far)?] };
    for (k, l) in made.into_iter().enumerate() {
        parts.insert(i + k, l);
    }
    if parts.is_empty() {
        return Err("nothing would be left of the line: delete it instead".into());
    }
    make(s, id, &plane, Edit { put: vec![(row, Geometry::Line(parts))], ..Edit::default() })?;
    Ok(json!({"row": row}))
}

/// A length as a dimension says it: to the centimetre, without zeros it doesn't need.
fn said(m: f64) -> String {
    let t = format!("{m:.2}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    format!("{} m", if t.is_empty() { "0" } else { t })
}

fn dimension(s: &mut Session, p: &Value) -> CmdResult {
    let (from, to) = (need_point(p, "from")?, need_point(p, "to")?);
    let turn = match ps(p, "kind").unwrap_or("aligned").to_ascii_lowercase().as_str() {
        "aligned" => None,
        "horizontal" => Some(0.0),
        "vertical" => Some(std::f64::consts::FRAC_PI_2),
        o => return Err(format!("kind is aligned, horizontal or vertical, not '{o}'")),
    };
    let tick = f(p, "tick").filter(|t| *t > 0.0 && t.is_finite()).unwrap_or_else(|| s.map().ground_res() * 9.0);
    let there = s.map().layers.iter().find(|l| l.name == DIMENSIONS && l.geometry_type() == GeometryType::Polyline && !l.dataset.windowed);
    let id = match there.map(|l| l.id) {
        Some(id) => id,
        None => {
            let fields =
                json!([{"name": "text", "type": "text", "alias": "Text"}, {"name": "length_m", "type": "double", "alias": "Length (m)"}]);
            let made = super::items::create_layer(s, &json!({"name": DIMENSIONS, "geometry": "line", "fields": fields}))?;
            let id = made["layer"].as_u64().and_then(|i| u32::try_from(i).ok()).ok_or("no layer was made")?;
            let ink = rustgis_map::Rgba::rgb(0xC6, 0x28, 0x28);
            if let Some(l) = s.map_mut().layer_mut(id) {
                let symbol = rustgis_map::Symbol { stroke: ink, stroke_width: 1.0, ..l.renderer.base_symbol() };
                l.renderer = rustgis_map::Renderer::Single(symbol);
                l.labels.enabled = true;
                let c = &mut l.labels.default;
                (c.field, c.color, c.placement, c.show_all) = ("text".into(), ink, rustgis_map::LabelPlacement::Parallel, true);
                // Above its line, not across it.
                c.line_offset = 2.0;
            }
            id
        }
    };
    let plane = Plane::of(s, id, Some(from))?;
    let (a, c) = (plane.place(from)?, plane.place(to)?);
    let through = match point(p, "through")? {
        Some(t) => plane.place(t)?,
        None => a,
    };
    let (lines, long) = drafting::dimension(a, c, through, turn, tick / plane.unit_m).ok_or("a dimension needs two places apart")?;
    let long = long * plane.unit_m;
    let g = plane.stored(s, id, &Geometry::Line(lines), None)?;
    s.map_mut().editing.settings.enabled = true;
    let attributes = json!({"text": said(long), "length_m": (long * 1000.0).round() / 1000.0});
    let row = super::edit::add_feature_own(s, id, &json!({"attributes": attributes}), g)?["row"].clone();
    Ok(json!({"layer": id, "row": row, "length": long}))
}

/// A field that gives features their height.
fn height_field(ds: &Dataset) -> Option<usize> {
    ["z", "elevation", "elev", "contour", "alt", "altitude"]
        .iter()
        .find_map(|n| ds.fields.iter().position(|f| f.name.eq_ignore_ascii_case(n)))
}

/// The feature layers `p` names, or those shown, from the bottom of the map up.
fn layers_for(s: &Session, p: &Value) -> Result<Vec<rustgis_map::Layer>, String> {
    let picked: Option<Vec<u32>> = match p.get("layers").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let list = v.as_array().ok_or("layers is a list of layers")?;
            Some(list.iter().map(|l| s.layer_id(&json!({"layer": l}))).collect::<Result<_, _>>()?)
        }
    };
    let out: Vec<rustgis_map::Layer> = s
        .map()
        .layers
        .iter()
        .rev()
        .filter(|l| !l.is_raster() && (l.graphics || l.geometry_type() != GeometryType::None))
        .filter(|l| picked.as_ref().map_or(l.visible, |ids| ids.contains(&l.id)))
        .cloned()
        .collect();
    if out.is_empty() { Err("no feature layer to save: show one, or name it in \"layers\"".into()) } else { Ok(out) }
}

pub(crate) fn export_work(s: &Session, p: &Value) -> Result<Work, String> {
    drawing_work(s, p, layers_for(s, p)?)
}

/// `share.exportLayer` to a drawing: that layer alone.
pub(super) fn layer_work(s: &Session, p: &Value) -> Result<Work, String> {
    let l = s.map().layer(s.layer_id(p)?).ok_or("no layer")?;
    if l.is_raster() {
        return Err("a raster can't go in a drawing: export features".into());
    }
    let path = ps(p, "path").unwrap_or_default();
    let Some(pick) = super::exportpick::read(s, p, l, "dxf")? else { return drawing_work(s, p, vec![l.clone()]) };
    let (l, _) = pick.of(l, path, None, s.download_room()?)?;
    drawing_work(s, p, vec![l])
}

fn drawing_work(s: &Session, p: &Value, layers: Vec<rustgis_map::Layer>) -> Result<Work, String> {
    let path = ps(p, "path").ok_or("path is required")?.to_string();
    let ext = std::path::Path::new(&path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !rustgis_data::cad::is_written(&ext) {
        return Err(format!("{path}: a CAD drawing is a .dxf or .dwg file"));
    }
    let asked = ps(p, "crs").map(str::trim).filter(|c| !c.is_empty()).map(Crs::parse).transpose()?;
    let own = layers.first().map(|l| l.dataset.coord_crs()).filter(|c| layers.len() == 1 && rustgis_analysis::works_in(*c));
    let crs = asked.or(own).or_else(|| map_grid(s)).or(s.project.coordinate_system.filter(|c| rustgis_analysis::works_in(*c)));
    let (labels, fills) = (b(p, "labels").unwrap_or(true), b(p, "fills").unwrap_or(false));
    let text = f(p, "textHeight").filter(|h| h.is_finite() && *h > 0.0);
    // A label's height on the ground, for one of so many points on the map now.
    let per_point = s.map().ground_res() * 1.33 * 0.72;
    let scale = s.map().scale();
    let download = s.download_room()?;
    Ok(Box::new(move || {
        let mut notes = rustgis_data::loss::Notes::new();
        let mut read: Vec<rustgis_map::Layer> = Vec::new();
        let mut all = Extent::EMPTY;
        for mut l in layers {
            if l.is_streamed() {
                let (ds, lost) = match download {
                    Some(room) => super::exports::read_for_download(&l, room)?,
                    None => l.load_all_counted()?,
                };
                notes.extend(super::share::read_notes(&path, &l.name, &lost));
                l.dataset = ds;
            }
            let lonlat = l.dataset.lonlat_conversion()?;
            all = all.union(&lonlat.extent(&l.dataset.extent()));
            read.push(l);
        }
        let crs = match crs {
            Some(c) => c,
            None => utm(all.center())?,
        };
        let unit_m = if crs.is_geographic() || crs == Crs::LonLat { 111_320.0 } else { crs.unit_and_axes().0 };
        let (mut made, mut features, mut lost) = (Vec::new(), 0usize, 0usize);
        for l in &read {
            let ds = &l.dataset;
            let to = ds.coord_crs().to(crs)?;
            let shown = l.visible_rows();
            let styler = l.styler(Some(scale));
            let height = height_field(ds);
            let with_labels = labels && l.labels.enabled;
            let matcher = with_labels.then(|| rustgis_map::LabelMatcher::with_env(&l.labels, ds, Default::default()));
            let exprs: Vec<_> = l.labels.in_order().map(|c| rustgis_map::label_by::LabelExprs::new(&c.by, ds, Some(scale))).collect();
            let mut items = Vec::new();
            for row in 0..ds.features.len() {
                if shown.get(row) == Some(&false) {
                    continue;
                }
                let Some(g) = ds.features.geometry(row) else { continue };
                let Some(shape) = to.whole_geometry(g) else {
                    lost += 1;
                    continue;
                };
                let symbol = styler.symbol(row);
                let area = g.kind() == GeometryType::Polygon;
                let outlined = symbol.stroke.a() > 0 && symbol.stroke_width > 0.0;
                let line = if area && outlined || g.kind() == GeometryType::Polyline { symbol.stroke } else { symbol.fill };
                let labelled = matcher.as_ref().and_then(|m| {
                    let (i, class) = m.classes_of(ds, row).find(|(_, c)| c.visible)?;
                    let e = exprs.get(i).and_then(Option::as_ref);
                    let text_of = match e.and_then(|e| e.text(ds, row)) {
                        Some(t) => t?,
                        None => Some(ds.value(row, ds.field_index(&class.field)?)).filter(|v| !v.is_null())?.to_string(),
                    };
                    let size = f64::from(e.and_then(|e| e.size(ds, row)).unwrap_or(class.size));
                    Some((text_of, size))
                });
                // A text graphic says its own.
                let written = || {
                    let value = |n: &str| Some(ds.value(row, ds.field_index(n)?));
                    let t = value("text").filter(|v| l.graphics && labels && !v.is_null())?.to_string();
                    Some((t, value("font_size").and_then(|v| v.as_f64()).unwrap_or(12.0)))
                };
                let label = labelled.or_else(written).and_then(|(t, size)| {
                    let high = text.unwrap_or_else(|| tidy(size * per_point / unit_m));
                    let (at, turn) = label_place(&shape, high)?;
                    Some(CadLabel { text: t, at, height: high, turn })
                });
                items.push(CadItem {
                    z: height.and_then(|h| ds.value(row, h).as_f64()).filter(|z| z.is_finite()).unwrap_or(0.0),
                    color: Some(solid(line)),
                    fill: (fills && area && symbol.fill.a() > 0).then(|| solid(symbol.fill)),
                    label,
                    shape,
                });
            }
            features += items.len();
            // The layer's colour: what most of it is drawn in, its first feature's here.
            let color = items.first().and_then(|i| i.color).unwrap_or([0, 0, 0]);
            made.push(CadLayer { name: l.name.clone(), color, items });
        }
        if features == 0 {
            return Err(format!("{path}: the layers have no features to draw"));
        }
        let metres = (unit_m - 1.0).abs() < 1e-9;
        let bytes = rustgis_data::cad::write(&made, ext == "dwg", metres).map_err(|e| e.to_string())?;
        if let Some(room) = download
            && bytes.len() > room.bytes
        {
            return Err(room.refusal(&path));
        }
        let held = super::exports::place(download.is_some(), &path, bytes)?;
        if lost > 0 {
            notes.push(rustgis_data::loss::Note::loss(
                rustgis_data::loss::LossCode::DroppedFeature,
                format!("{path}: {lost} feature(s) have a place {} can't hold, so were left out", crs.label()),
            ));
        }
        notes.push(format!("Exported {path}"));
        Ok(Wrote {
            answer: json!({"path": path, "layers": made.len(), "features": features, "crs": crs.label()}),
            diagnostics: Vec::new(),
            refused_notes: Vec::new(),
            notes,
            written_path: Some(path),
            download: held,
            then: None,
            #[cfg(not(target_arch = "wasm32"))]
            owner: None,
            #[cfg(not(target_arch = "wasm32"))]
            crs_used: Vec::new(),
        })
    }))
}

/// A length to two figures: 3.4, not 3.41173740393796.
fn tidy(v: f64) -> f64 {
    let k = 10f64.powf(1.0 - v.abs().log10().floor());
    if v > 0.0 && k.is_finite() { (v * k).round() / k } else { v }
}

/// A colour without what shows through it: over white paper.
fn solid(c: rustgis_map::Rgba) -> [u8; 3] {
    let a = f32::from(c.a()) / 255.0;
    let over = |v: u8| (f32::from(v) * a + 255.0 * (1.0 - a)).round() as u8;
    [over(c.r()), over(c.g()), over(c.b())]
}

/// Where a feature's label goes, and its turn: above a point, along the middle of a line, in the
/// middle of a polygon.
fn label_place(g: &Geometry, high: f64) -> Option<(Coord, f64)> {
    match g {
        Geometry::Line(parts) => {
            let long = |l: &Line| l.iter().zip(l.iter().skip(1)).map(|(a, b)| (a.x - b.x).hypot(a.y - b.y)).sum::<f64>();
            let line = parts.iter().max_by(|a, b| long(a).total_cmp(&long(b)))?;
            let mut left = long(line) / 2.0;
            for (a, b) in line.iter().zip(line.iter().skip(1)) {
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let l = dx.hypot(dy);
                if l > 0.0 && l >= left {
                    let mut turn = dy.atan2(dx);
                    // Read from below or the right, never upside down.
                    if turn > std::f64::consts::FRAC_PI_2 + 1e-9 || turn <= -std::f64::consts::FRAC_PI_2 + 1e-9 {
                        turn += std::f64::consts::PI;
                    }
                    let up = high * 0.8;
                    let at = Coord::new(a.x + dx * left / l - turn.sin() * up, a.y + dy * left / l + turn.cos() * up);
                    return Some((at, turn.to_degrees()));
                }
                left -= l;
            }
            None
        }
        Geometry::Polygon(_) => Some((g.label_point()?, 0.0)),
        _ => {
            let c = g.label_point()?;
            Some((Coord::new(c.x, c.y + high * 1.1), 0.0))
        }
    }
}

/// Draws a drawing's layers as it does: in its own colours (its white, for a black screen, in
/// black), its texts written out as tall as they are on the ground, at their angle.
pub(super) fn dress(s: &mut Session, added: &Value) {
    let ids: Vec<u32> = added["layers"].as_array().into_iter().flatten().filter_map(|v| u32::try_from(v.as_u64()?).ok()).collect();
    for id in ids {
        let Some(l) = s.map_mut().layer_mut(id) else { continue };
        if l.dataset.field_index("rgb").is_none() {
            continue;
        }
        let ink = "CASE WHEN rgb = '#ffffff' THEN '#202020' ELSE rgb END".to_string();
        l.symbol_by.stroke = Some(ink.clone());
        match l.geometry_type() {
            GeometryType::Point => {
                l.symbol_by.fill = Some(ink.clone());
                // A text is its words, not a dot where it begins.
                l.symbol_by.size = Some("CASE WHEN text IS NULL THEN 4 ELSE 0 END".into());
                let mut heights: Vec<f64> = l
                    .dataset
                    .field_index("height")
                    .map(|f| (0..l.dataset.features.len()).filter_map(|r| l.dataset.value(r, f).as_f64()).filter(|h| *h > 0.0).collect())
                    .unwrap_or_default();
                heights.sort_by(f64::total_cmp);
                l.labels.enabled = true;
                let c = &mut l.labels.default;
                (c.field, c.placement, c.halo) = ("text".into(), rustgis_map::LabelPlacement::Center, false);
                c.show_all = true;
                c.by.color = Some(ink);
                c.by.angle = Some("CASE WHEN rotation IS NULL THEN 0 ELSE 0 - rotation END".into());
                if let Some(mid) = heights.get(heights.len() / 2).copied()
                    && rustgis_analysis::works_in(l.dataset.coord_crs())
                {
                    // Ten points, 2.54 mm of capitals, for the middling text at the scale it has them.
                    let unit = l.dataset.coord_crs().unit_and_axes().0;
                    l.reference_scale = Some((mid * unit / 0.002_54).clamp(1.0, 1e8));
                    c.by.size = Some(format!("CASE WHEN height IS NULL THEN 10 ELSE height * {} END", 10.0 / mid));
                }
                // Each text from the place of it its point is, as far as the drawing has them.
                let used: std::collections::BTreeSet<String> = l
                    .dataset
                    .field_index("align")
                    .map(|f| (0..l.dataset.features.len()).map(|r| l.dataset.value(r, f).to_string()).collect())
                    .unwrap_or_default();
                use rustgis_map::LabelPlacement as At;
                let places = [
                    ("left", At::AboveRight),
                    ("center", At::Above),
                    ("right", At::AboveLeft),
                    ("middle left", At::Right),
                    ("middle right", At::Left),
                    ("top left", At::BelowRight),
                    ("top center", At::Below),
                    ("top right", At::BelowLeft),
                ];
                let classes = places.into_iter().filter(|(a, _)| used.contains(*a)).map(|(a, placement)| rustgis_map::LabelClass {
                    name: a.to_string(),
                    where_: Some(format!("align = '{a}'")),
                    placement,
                    ..l.labels.default.clone()
                });
                l.labels.classes = classes.collect();
                l.labels.default.where_ = Some("align IS NULL OR align = 'middle center'".into());
            }
            GeometryType::Polyline => {
                l.renderer = rustgis_map::Renderer::Single(rustgis_map::Symbol { stroke_width: 1.0, ..l.renderer.base_symbol() });
            }
            GeometryType::Polygon => {
                l.symbol_by.fill = Some("CASE WHEN rgb = '#ffffff' THEN '#20202030' ELSE rgb || '99' END".into());
            }
            GeometryType::None => {}
        }
    }
}

/// The grid a line begun at `at` is measured on: the map's in metres, else its UTM zone.
fn grid_at(s: &Session, at: Coord) -> Option<(Reprojection, Reprojection)> {
    let crs = map_grid(s).or_else(|| utm(at).ok())?;
    Some((Crs::LonLat.to(crs).ok()?, crs.to(Crs::LonLat).ok()?))
}

/// The length of a line from one place to another in metres, and its direction in degrees:
/// anticlockwise from east, as CAD programs give it.
pub fn length_and_turn(s: &Session, a: Coord, b: Coord) -> Option<(f64, f64)> {
    let (to, _) = grid_at(s, a)?;
    let (p, q) = (to.point(a)?, to.point(b)?);
    let (dx, dy) = (q.x - p.x, q.y - p.y);
    // To a billionth of a degree: a level line is at 0, not a hair under 360.
    let turn = (dy.atan2(dx).to_degrees() * 1e9).round() / 1e9;
    Some((dx.hypot(dy), turn.rem_euclid(360.0) + 0.0))
}

/// Where a place typed as a CAD program takes it is, from the place before: `25` (that far the way
/// `towards` lies), `25<90` (that far at an angle, anticlockwise from east), `@10,5` (so far east
/// and north) or `489100,1276700` (a place on the grid).
pub fn typed_place(s: &Session, from: Coord, towards: Coord, text: &str) -> Option<Coord> {
    let t = text.trim().replace(' ', "");
    let (to, back) = grid_at(s, from)?;
    let p = to.point(from)?;
    let num = |v: &str| v.parse::<f64>().ok().filter(|v| v.is_finite());
    let polar = |l: f64, turn: f64| Coord::new(p.x + l * turn.to_radians().cos(), p.y + l * turn.to_radians().sin());
    let q = if let Some((l, a)) = t.trim_start_matches('@').split_once('<') {
        polar(num(l)?, num(a)?)
    } else if let Some((x, y)) = t.trim_start_matches('@').split_once(',') {
        let (x, y) = (num(x)?, num(y)?);
        if t.starts_with('@') { Coord::new(p.x + x, p.y + y) } else { Coord::new(x, y) }
    } else {
        polar(num(&t)?, length_and_turn(s, from, towards)?.1)
    };
    back.point(q)
}

/// `towards` turned about `from` to the nearest eighth of a circle: level, upright or half way.
pub fn squared(s: &Session, from: Coord, towards: Coord) -> Coord {
    let on = || {
        let (l, turn) = length_and_turn(s, from, towards)?;
        // As far as the pointer is along the line it is turned to.
        let to = (turn / 45.0).round() * 45.0;
        typed_place(s, from, towards, &format!("{}<{to}", l * (turn - to).to_radians().cos()))
    };
    on().unwrap_or(towards)
}

/// A drawing's likely coordinate system, to start a choice with: the one it gives, else a guess by
/// where its coordinates lie.
pub fn suggested_crs(name: &str, bytes: &[u8]) -> Option<String> {
    let dxf = rustgis_data::cad::as_dxf(name, bytes).ok()?;
    rustgis_data::cad::declared_crs(&dxf).or_else(|| rustgis_data::cad::likely_crs(&dxf).map(str::to_string))
}
