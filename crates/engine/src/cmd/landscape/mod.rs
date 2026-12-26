//! `raster.landscapeSketch`: an elevation raster drawn as an ink landscape in the spirit of Erwin
//! Raisz's landform maps. The drawing is an ordinary line layer (its strokes classed by the pen's
//! weight), so its colours and widths are changed in Layer Styling and it saves and exports as any
//! other; [`draw`] is the pen.

mod draw;
mod story;

use std::collections::HashSet;

use rustgis_data::raster::Crs;
use rustgis_data::{Geometry, GeometryType};
use rustgis_geom::{Coord, Extent, lonlat_to_merc, merc_to_lonlat};
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("raster.landscapeSketch", "Landscape Sketch (Raisz)", "Analyze › Raster", sketch).inputs(inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer": elevation raster, "extent"?: "view" (default: the part the map shows)|"layer" (all of it)|[west, south, east, north] degrees, "detail"?: "fine"|"medium" (default)|"bold" (how many strokes: about 280, 180 or 110 across the longer side), "height"?: 0..4 (how tall mountains stand; default 1), "light"?: degrees clockwise from north the light comes from (default 300, the north-west), "ink"?: #RRGGBB (default #201A14), "sea"?: bool (ground at 0 or below is water, its shores ruled; default true), "water"?: polygon layer | null (lakes and rivers drawn as water; default: the first shown one named as water), "borders"?: polygon or line layer (its lines copied over the drawing as a red dot-and-dash line that clears the ink round it), "paper"?: bool (a cream paper basemap in place of the basemap, and the raster and polygon layers shown hidden, to be shown again as wanted; default true), "name"?: output layer} → a line layer of pen strokes seen from the south and above at once, as Erwin Raisz's landform maps: outlines of mountains, strokes down their slopes heavier away from the light, dots on low hills, and lines on the water; fields kind (outline, slope, dot, shore, water) and stroke (Heavy, Medium, Fine, Water), classed by stroke. Draw it again for another extent or scale"##,
        ),
        C::new("map.storybook", "Storybook Map", "Analyze › Raster", storybook).inputs(story_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"dem"?: elevation raster (mountains and hills stand where its ground is rugged), "mountains"?: polygon layer (or stand in its polygons), "forests"?: polygon layer (trees; default: the first shown one named as forest), "land"?: polygon layer (what is outside it is sea), "water"?: polygon layer | null (default: the first shown one named as water), "rivers"?: line layer, "borders"?: polygon or line layer, "extent"?: "view" (default)|"layer" (all the dem, land, mountains or forests)|[west, south, east, north] degrees, "size"?: 0.3..4 (of the mountains and trees; default 1), "detail"?: "fine"|"medium" (default)|"bold", "ink"?: #RRGGBB (default #2B2118), "sea"?: bool (the dem's ground at 0 or below is water; default true), "paper"?: bool (a parchment basemap in place of the basemap, and the raster and polygon layers shown hidden; default true), "name"?: output layer} → a line layer in ink, as the maps in the front of adventure stories: mountains drawn one by one in ranges, hills, trees, rivers going behind them, and ruled shores; fields kind and stroke, classed by stroke. At least one of dem, mountains, forests, land and water is needed"##,
        ),
    ]
}

/// The paper, the ink, and a border's red.
const PAPER: &str = "#F3EAD3";
const INK: &str = "#201A14";
const BORDER: &str = "#A8322A";
/// The storybook's parchment, ink and red.
const PARCHMENT: &str = "#EFE2C2";
const STORY_INK: &str = "#2B2118";
const STORY_RED: &str = "#A33B2A";

/// Cells between strokes.
const GAP: f32 = 5.0;

fn inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let mut names = vec![super::imagery::raster_name(p)?];
    names.extend(ps(p, "borders"));
    match p.get("water") {
        Some(_) => names.extend(ps(p, "water")),
        None => names.extend(water_layer(input.map())),
    }
    super::Inputs::named(input.map(), names)
}

fn story_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let mut names: Vec<&str> =
        ["dem", "mountains", "forests", "land", "water", "rivers", "borders"].iter().filter_map(|k| ps(p, k)).collect();
    if p.get("water").is_none() {
        names.extend(water_layer(input.map()));
    }
    if p.get("forests").is_none() {
        names.extend(forest_layer(input.map()));
    }
    super::Inputs::named(input.map(), names)
}

/// The first polygon layer shown whose name says forest.
fn forest_layer(m: &rustgis_map::Map) -> Option<&str> {
    let says = |n: &str| n.to_lowercase().contains("forest") || n.contains("ព្រៃ");
    m.layers
        .iter()
        .find(|l| l.visible && !l.is_raster() && l.geometry_type() == GeometryType::Polygon && says(&l.name))
        .map(|l| l.name.as_str())
}

/// The first polygon layer shown whose name says water.
fn water_layer(m: &rustgis_map::Map) -> Option<&str> {
    m.layers
        .iter()
        .find(|l| {
            l.visible
                && !l.is_raster()
                && l.geometry_type() == GeometryType::Polygon
                && super::topo::detect_role(&l.name, &[], GeometryType::Polygon) == "water_area"
        })
        .map(|l| l.name.as_str())
}

/// The rings or lines of a layer, in Web Mercator.
fn rings(s: &Session, name: &str, polygons_only: bool) -> Result<Vec<Vec<Vec<Coord>>>, String> {
    let l = s.map().layer_by_name(name).ok_or_else(|| format!("no layer '{name}'"))?;
    let merc = Crs::from_epsg(3857).ok_or("Web Mercator isn't known here")?;
    let to = l.dataset.coord_crs().to(merc)?;
    let mut out = Vec::new();
    for row in 0..l.dataset.features.len() {
        match l.dataset.features.geometry(row).map(|g| to.geometry(g)) {
            Some(Geometry::Polygon(parts)) => out.push(parts.into_iter().flatten().collect()),
            Some(Geometry::Line(parts)) if !polygons_only => out.push(parts),
            Some(_) => return Err(format!("{name} is not a {} layer", if polygons_only { "polygon" } else { "polygon or line" })),
            None => {}
        }
    }
    Ok(out)
}

/// The cells whose centres are in the rings (even and odd), `place` giving a point's cell.
fn fill(cells: &mut [bool], w: usize, h: usize, rings: &[Vec<Coord>], place: &dyn Fn(Coord) -> (f64, f64)) {
    let mut cross: Vec<Vec<f64>> = vec![Vec::new(); h];
    for ring in rings {
        for e in ring.windows(2) {
            let (a, c) = (place(e[0]), place(e[1]));
            let (top, low) = if a.1 < c.1 { (a, c) } else { (c, a) };
            if !(low.1 - top.1).is_normal() {
                continue;
            }
            let from = (top.1 - 0.5).ceil().max(0.0) as usize;
            let to = (low.1 - 0.5).ceil().clamp(0.0, h as f64) as usize;
            for (y, row) in cross.iter_mut().enumerate().take(to).skip(from) {
                let t = (y as f64 + 0.5 - top.1) / (low.1 - top.1);
                row.push(top.0 + (low.0 - top.0) * t);
            }
        }
    }
    for (y, row) in cross.iter_mut().enumerate() {
        row.sort_by(f64::total_cmp);
        for pair in row.as_chunks::<2>().0 {
            let from = (pair[0] - 0.5).ceil().clamp(0.0, w as f64) as usize;
            let to = (pair[1] - 0.5).ceil().clamp(0.0, w as f64) as usize;
            if from < to {
                cells[y * w + from..y * w + to].fill(true);
            }
        }
    }
}

/// Takes pools smaller than `least` cells out: a height of 0 here and there is noise, not sea.
fn without_specks(water: &mut [bool], w: usize, h: usize, least: usize) {
    let mut seen = vec![false; w * h];
    let mut pool = Vec::new();
    for start in 0..w * h {
        if !water[start] || seen[start] {
            continue;
        }
        pool.clear();
        pool.push(start);
        seen[start] = true;
        let mut k = 0;
        while k < pool.len() {
            let i = pool[k];
            k += 1;
            let (x, y) = (i % w, i / w);
            let near = [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)];
            for (ok, j) in near {
                if ok && water[j] && !seen[j] {
                    seen[j] = true;
                    pool.push(j);
                }
            }
        }
        if pool.len() < least {
            for i in &pool {
                water[*i] = false;
            }
        }
    }
}

fn round(c: Coord) -> [f64; 2] {
    [(c.x * 1e6).round() / 1e6, (c.y * 1e6).round() / 1e6]
}

/// The part of the world drawn: a grid of `w` × `h` square cells in Web Mercator.
struct Sheet {
    part: Extent,
    /// Its west edge and its north edge, and a cell's side.
    west: f64,
    north: f64,
    cell: f64,
    /// Cells along the longer side of the part asked for.
    cells: f64,
    w: usize,
    h: usize,
}

impl Sheet {
    /// The part of `whole` asked for, with up to `more` cells to its south (within `whole`),
    /// whose mountains stand up into it.
    fn new(s: &Session, p: &Value, whole: Extent, more: f64, of: &str) -> Result<Sheet, String> {
        let asked = match p.get("extent") {
            None | Some(Value::Null) => super::workspace::view_extent(s),
            Some(Value::String(t)) if t.eq_ignore_ascii_case("view") => super::workspace::view_extent(s),
            Some(Value::String(t)) if t.eq_ignore_ascii_case("layer") => whole,
            Some(v) => {
                let n: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                match n[..] {
                    [x0, y0, x1, y1] if x0 < x1 && y0 < y1 => Extent { min_x: x0, min_y: y0, max_x: x1, max_y: y1 },
                    _ => return Err("extent is \"view\", \"layer\" or [west, south, east, north]".into()),
                }
            }
        };
        let cells = match ps(p, "detail").unwrap_or("medium") {
            "fine" => 1400.0,
            "medium" => 900.0,
            "bold" => 550.0,
            _ => return Err("detail is fine, medium or bold".into()),
        };
        let part = Extent {
            min_x: asked.min_x.max(whole.min_x),
            min_y: asked.min_y.max(whole.min_y),
            max_x: asked.max_x.min(whole.max_x),
            max_y: asked.max_y.min(whole.max_y),
        };
        if part.min_x >= part.max_x || part.min_y >= part.max_y {
            return Err(format!("the map doesn't show {of}: zoom to it, or give \"extent\": \"layer\""));
        }
        let (lo, hi) = (lonlat_to_merc(Coord::new(part.min_x, part.min_y)), lonlat_to_merc(Coord::new(part.max_x, part.max_y)));
        let cell = (hi.x - lo.x).max(hi.y - lo.y) / cells;
        let south = lonlat_to_merc(Coord::new(part.min_x, whole.min_y)).y.max(lo.y - more * cell);
        let (w, h) = (((hi.x - lo.x) / cell).round() as usize, ((hi.y - south) / cell).round() as usize);
        if w < 40 || h < 40 {
            return Err("the part to draw is too narrow".into());
        }
        Ok(Sheet { part, west: lo.x, north: hi.y, cell, cells, w, h })
    }

    /// Where a place in Web Mercator is, in cells.
    fn place(&self, c: Coord) -> (f64, f64) {
        ((c.x - self.west) / self.cell, (self.north - c.y) / self.cell)
    }

    /// The heights of `r` at the cells' middles.
    fn heights(&self, r: &rustgis_data::raster::Raster) -> Result<Vec<f32>, String> {
        let mut z = vec![f32::NAN; self.w * self.h];
        for (y, row) in z.chunks_exact_mut(self.w).enumerate() {
            for (x, v) in row.iter_mut().enumerate() {
                let at = Coord::new(self.west + (x as f64 + 0.5) * self.cell, self.north - (y as f64 + 0.5) * self.cell);
                *v = rustgis_render::terrain::dem_height(r, at).map_or(f32::NAN, |v| v as f32);
            }
            if y % 32 == 0 && rustgis_analysis::control::stop_requested() {
                return Err(rustgis_analysis::control::CANCELLED.to_string());
            }
        }
        if !z.iter().any(|v| v.is_finite()) {
            return Err(format!("{} has no heights here", r.name));
        }
        Ok(z)
    }

    /// The cells in a layer's polygons. Each feature by itself: where two overlap is in both.
    fn cover(&self, shapes: &[Vec<Vec<Coord>>]) -> Vec<bool> {
        let (w, h) = (self.w, self.h);
        let mut all = vec![false; w * h];
        for rings in shapes {
            let (mut top, mut low, mut left, mut right) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for c in rings.iter().flatten() {
                let (x, y) = self.place(*c);
                (top, low, left, right) = (top.min(y), low.max(y), left.min(x), right.max(x));
            }
            if low < 0.0 || top > h as f64 || right < 0.0 || left > w as f64 {
                continue;
            }
            // Its own rows alone.
            let from = (top.max(0.0) as usize).min(h - 1);
            let rows = (low.ceil().max(0.0) as usize).min(h).max(from + 1) - from;
            let mut one = vec![false; w * rows];
            fill(&mut one, w, rows, rings, &|c| {
                let (x, y) = self.place(c);
                (x, y - from as f64)
            });
            for (a, o) in all[from * w..].iter_mut().zip(one) {
                *a |= o;
            }
        }
        all
    }

    /// Adds the strokes as a layer in `ink`, classed by the pen's weight: its id and name.
    fn publish(&self, s: &mut Session, name: &str, strokes: &[draw::Stroke], ink: &str) -> Result<(u32, String), String> {
        // A feature a kind and weight: a handful of rows, not a row a stroke.
        let at = |p: &(f32, f32)| {
            round(merc_to_lonlat(Coord::new(
                self.west + (f64::from(p.0) + 0.5) * self.cell,
                self.north - (f64::from(p.1) + 0.5) * self.cell,
            )))
        };
        let mut features = Vec::new();
        for kind in draw::Kind::ALL {
            for weight in 1..=4u8 {
                let lines: Vec<Vec<[f64; 2]>> =
                    strokes.iter().filter(|k| k.kind == kind && k.weight == weight).map(|k| k.line.iter().map(at).collect()).collect();
                if lines.is_empty() {
                    continue;
                }
                let stroke = match (kind, weight) {
                    (draw::Kind::Water, _) => "Water",
                    (_, 1) => "Fine",
                    (_, 2) => "Medium",
                    _ => "Heavy",
                };
                features.push(json!({"type": "Feature", "properties": {"kind": kind.code(), "stroke": stroke, "strokes": lines.len()}, "geometry": {"type": "MultiLineString", "coordinates": lines}}));
            }
        }
        let made = add(s, name, features)?;
        // Widths go with the drawing: set for the scale it fills a page at, growing as the map does.
        let px = 1080.0 / self.cells;
        let pt = px * 0.75 * f64::from(GAP);
        let scale = rustgis_geom::scale_denominator(self.cell / px, (self.part.min_y + self.part.max_y) / 2.0).clamp(1.0, 1e9);
        s.run("layer.symbology", &json!({"layer": made.0, "type": "unique", "field": "stroke"}))?;
        for (class, share) in [("Heavy", 0.26), ("Medium", 0.17), ("Fine", 0.11), ("Water", 0.10)] {
            if !features_have(s, made.0, class) {
                continue;
            }
            s.run(
                "layer.classStyle",
                &json!({"layer": made.0, "value": class, "color": ink, "outlineWidth": (pt * share * 100.0).round() / 100.0}),
            )?;
        }
        s.run("layer.referenceScale", &json!({"layer": made.0, "scale": scale.round()}))?;
        // Over the fills and pictures, under the lines and places.
        under_marks(s, made.0)?;
        Ok(made)
    }
}

/// Whether a drawing has strokes of a class.
fn features_have(s: &Session, id: u32, class: &str) -> bool {
    s.map().layer(id).is_some_and(|l| match &l.renderer {
        rustgis_map::Renderer::Unique { classes, .. } => classes.iter().any(|c| c.0 == class),
        _ => false,
    })
}

/// The ink asked for, else `d`.
fn ink(p: &Value, d: &str) -> Result<String, String> {
    let ink = ps(p, "ink").unwrap_or(d);
    rustgis_map::Rgba::from_hex(ink).ok_or("ink is #RRGGBB")?;
    Ok(ink.to_string())
}

/// The water layer asked for, else the first shown one named so; none with null.
fn asked_water(s: &Session, p: &Value) -> Result<Option<String>, String> {
    Ok(match p.get("water") {
        Some(Value::Null) => None,
        Some(_) => Some(ps(p, "water").ok_or("water is a polygon layer's name")?.to_string()),
        None => water_layer(s.map()).map(str::to_string),
    })
}

/// The paper in place of the basemap, and the pictures and filled areas that would cover it hidden.
fn on_paper(s: &mut Session, p: &Value, color: &str) -> Result<(), String> {
    if b(p, "paper").unwrap_or(true) {
        s.run("map.basemap", &json!({"name": "blank", "color": color}))?;
        let covers = |l: &&rustgis_map::Layer| l.visible && !l.graphics && (l.is_raster() || l.geometry_type() == GeometryType::Polygon);
        let ids: Vec<u32> = s.map().layers.iter().filter(covers).map(|l| l.id).collect();
        if !ids.is_empty() {
            s.run("layer.visibility", &json!({"layer": ids, "visible": false}))?;
        }
    }
    Ok(())
}

/// A layer's lines copied over the drawing as a dot-and-dash line that clears the ink round it.
fn draw_borders(
    s: &mut Session,
    name: &str,
    from: &str,
    lines: Vec<Vec<Vec<Coord>>>,
    paper: &str,
    color: &str,
) -> Result<Option<String>, String> {
    let lines = once(lines);
    if lines.is_empty() {
        return Ok(None);
    }
    let coords: Vec<Vec<[f64; 2]>> = lines.iter().map(|l| l.iter().map(|c| round(merc_to_lonlat(*c))).collect()).collect();
    let features =
        vec![json!({"type": "Feature", "properties": {"name": from}, "geometry": {"type": "MultiLineString", "coordinates": coords}})];
    let (line, made) = add(s, &format!("{name} borders"), features)?;
    s.run(
        "layer.lineStrokes",
        &json!({"layer": line, "strokes": [
            {"color": paper, "width": 6.0, "cap": "round", "join": "round"},
            {"color": color, "width": 1.5, "cap": "flat", "join": "round", "dash": [9.0, 3.0, 1.5, 3.0]},
        ]}),
    )?;
    under_marks(s, line)?;
    Ok(Some(made))
}

fn sketch(s: &mut Session, p: &Value) -> CmdResult {
    let r = super::imagery::raster(s, p)?;
    r.require_coordinates()?;
    let height = f(p, "height").unwrap_or(1.0);
    let light = f(p, "light").unwrap_or(300.0);
    if !(0.0..=4.0).contains(&height) || !light.is_finite() {
        return Err("height is from 0 to 4, and light a direction in degrees".into());
    }
    let ink = ink(p, INK)?;
    let name = super::imagery::name(p, format!("{} sketch", r.name))?;
    let borders = match ps(p, "borders") {
        Some(n) => Some((n.to_string(), rings(s, n, false)?)),
        None => None,
    };
    let lakes = asked_water(s, p)?;
    let sheet = Sheet::new(s, p, r.extent(), 40.0, &r.name)?;
    let (w, h) = (sheet.w, sheet.h);
    let z = sheet.heights(&r)?;
    let mut water = vec![false; w * h];
    if b(p, "sea").unwrap_or(true) {
        for (wet, v) in water.iter_mut().zip(&z) {
            *wet = *v <= 0.0;
        }
        without_specks(&mut water, w, h, (GAP * GAP * 8.0) as usize);
    }
    if let Some(n) = &lakes {
        for (wet, o) in water.iter_mut().zip(sheet.cover(&rings(s, n, true)?)) {
            *wet |= o;
        }
    }
    let strokes = draw::draw(&draw::Ground { w, h, z: &z, water: &water, gap: GAP, height: height as f32, light: light as f32 });
    if strokes.is_empty() {
        return Err(format!("{} is level here: there is nothing to draw", r.name));
    }
    let (id, made) = sheet.publish(s, &name, &strokes, &ink)?;
    on_paper(s, p, PAPER)?;
    let mut out = json!({"layer": id, "name": made, "strokes": strokes.len(), "water": lakes});
    if let Some((from, lines)) = borders {
        out["borders"] = json!(draw_borders(s, &name, &from, lines, PAPER, BORDER)?);
    }
    s.active_layer = Some(id);
    Ok(out)
}

/// How rugged the ground round each cell is, 0 level to 1: how far its highest and lowest places
/// near by are apart, against the most rugged here (or 150 m, where nothing is).
fn ruggedness(z: &[f32], w: usize, h: usize) -> Vec<f32> {
    let side = GAP as usize;
    let (bw, bh) = (w.div_ceil(side), h.div_ceil(side));
    let mut span = vec![(f32::MAX, f32::MIN); bw * bh];
    for (i, v) in z.iter().enumerate().filter(|v| v.1.is_finite()) {
        let b = &mut span[i / w / side * bw + i % w / side];
        *b = (b.0.min(*v), b.1.max(*v));
    }
    let near: Vec<f32> = (0..bw * bh)
        .map(|i| {
            let (x, y) = (i % bw, i / bw);
            let mut s = (f32::MAX, f32::MIN);
            for yy in y.saturating_sub(1)..(y + 2).min(bh) {
                for xx in x.saturating_sub(1)..(x + 2).min(bw) {
                    let b = span[yy * bw + xx];
                    s = (s.0.min(b.0), s.1.max(b.1));
                }
            }
            (s.1 - s.0).max(0.0)
        })
        .collect();
    let mut order: Vec<f32> = near.iter().copied().filter(|v| v.is_finite()).collect();
    order.sort_by(f32::total_cmp);
    let most = order.get(order.len().saturating_sub(1) * 97 / 100).copied().unwrap_or(0.0).max(150.0);
    (0..w * h).map(|i| (near[i / w / side * bw + i % w / side] / most).clamp(0.0, 1.0)).collect()
}

fn storybook(s: &mut Session, p: &Value) -> CmdResult {
    let dem = match ps(p, "dem") {
        Some(n) => Some(super::imagery::raster_named(s, n)?),
        None => None,
    };
    if let Some(r) = &dem {
        r.require_coordinates()?;
    }
    let size = f(p, "size").unwrap_or(1.0);
    if !(0.3..=4.0).contains(&size) {
        return Err("size is from 0.3 to 4".into());
    }
    let ink = ink(p, STORY_INK)?;
    let shapes = |k: &str, own: Option<String>, only: bool| -> Result<Option<Vec<Vec<Vec<Coord>>>>, String> {
        ps(p, k).map(str::to_string).or(own).map(|n| rings(s, &n, only)).transpose()
    };
    let own = if p.get("forests").is_some() { None } else { forest_layer(s.map()).map(str::to_string) };
    let forests = shapes("forests", own, true)?;
    let (mountains, land) = (shapes("mountains", None, true)?, shapes("land", None, true)?);
    let lakes = shapes("water", asked_water(s, p)?, true)?;
    let (rivers, borders) = (shapes("rivers", None, false)?, shapes("borders", None, false)?);
    if dem.is_none() && [&mountains, &forests, &land, &lakes].iter().all(|l| l.is_none()) {
        return Err("a storybook map needs a dem, or a mountains, forests, land or water layer".into());
    }
    // Everything that says where there is something to draw.
    let mut whole = dem.as_ref().map(|r| r.extent());
    if whole.is_none() {
        let mut all = Extent::EMPTY;
        for c in [&land, &mountains, &forests, &lakes].into_iter().flatten().flatten().flatten().flatten() {
            all.expand(merc_to_lonlat(*c));
        }
        // With no land given all is land, as far as is seen.
        whole = Some(match (&land, p.get("extent").and_then(Value::as_str)) {
            (_, Some("layer")) => all,
            _ => Extent { min_x: -180.0, min_y: -85.0, max_x: 180.0, max_y: 85.0 },
        });
    }
    let sheet = Sheet::new(s, p, whole.unwrap_or(Extent::EMPTY), 12.0, "the layers")?;
    let (w, h) = (sheet.w, sheet.h);
    let mut water = vec![false; w * h];
    let mut rise = vec![0f32; w * h];
    let mut level = vec![0f32; w * h];
    if let Some(r) = &dem {
        let z = sheet.heights(r)?;
        if b(p, "sea").unwrap_or(true) {
            for (wet, v) in water.iter_mut().zip(&z) {
                *wet = *v <= 0.0;
            }
            without_specks(&mut water, w, h, (GAP * GAP * 8.0) as usize);
        }
        rise = ruggedness(&z, w, h);
        for (l, z) in level.iter_mut().zip(&z).filter(|v| !v.1.is_finite()) {
            *l = *z;
        }
    }
    if let Some(l) = &land {
        for (wet, on) in water.iter_mut().zip(sheet.cover(l)) {
            *wet |= !on;
        }
    }
    if let Some(l) = &lakes {
        for (wet, on) in water.iter_mut().zip(sheet.cover(l)) {
            *wet |= on;
        }
    }
    if let Some(l) = &mountains {
        for (i, on) in sheet.cover(l).into_iter().enumerate().filter(|c| c.1) {
            rise[i] = rise[i].max(if on { 0.62 } else { 0.0 });
        }
    }
    let forest = forests.as_ref().map_or_else(|| vec![false; w * h], |l| sheet.cover(l));
    let rivers: Vec<Vec<(f32, f32)>> = rivers
        .into_iter()
        .flatten()
        .flatten()
        .map(|l| l.into_iter().map(|c| sheet.place(c)).map(|(x, y)| (x as f32 - 0.5, y as f32 - 0.5)).collect::<Vec<_>>())
        .filter(|l: &Vec<(f32, f32)>| l.iter().any(|p| p.0 >= 0.0 && p.1 >= 0.0 && p.0 < w as f32 && p.1 < h as f32))
        .collect();
    let mut strokes =
        story::draw(&story::Land { w, h, rise: &rise, forest: &forest, water: &water, rivers: &rivers, gap: GAP, size: size as f32 });
    strokes.extend(draw::water(&draw::Ground { w, h, z: &level, water: &water, gap: GAP, height: 0.0, light: 300.0 }));
    if strokes.is_empty() {
        return Err("there is nothing to draw here: no rugged ground, forest or water".into());
    }
    let name = super::imagery::name(p, "Storybook map".into())?;
    let (id, made) = sheet.publish(s, &name, &strokes, &ink)?;
    on_paper(s, p, PARCHMENT)?;
    let mut out = json!({"layer": id, "name": made, "strokes": strokes.len()});
    if let Some(lines) = borders {
        out["borders"] = json!(draw_borders(s, &name, ps(p, "borders").unwrap_or_default(), lines, PARCHMENT, STORY_RED)?);
    }
    s.active_layer = Some(id);
    Ok(out)
}

/// Adds a layer of `features` in longitude and latitude: its id and name.
fn add(s: &mut Session, name: &str, features: Vec<Value>) -> Result<(u32, String), String> {
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    s.run("layer.addDataText", &json!({"fileName": format!("{name}.geojson"), "text": text, "name": name}))?;
    let l = s.active_layer.and_then(|id| s.map().layer(id)).ok_or("the drawing could not be added")?;
    Ok((l.id, l.name.clone()))
}

/// Whether a layer is a drawing made here: its lines classed by their stroke.
fn is_drawing(l: &rustgis_map::Layer) -> bool {
    l.dataset.fields.iter().any(|f| f.name == "stroke") && l.dataset.fields.iter().any(|f| f.name == "strokes")
}

/// Moves a layer over the first polygon or raster layer, so points and lines stay on top.
fn under_marks(s: &mut Session, id: u32) -> Result<(), String> {
    let at = s
        .map()
        .layers
        .iter()
        .filter(|l| l.id != id)
        .take_while(|l| !l.is_raster() && l.geometry_type() != GeometryType::Polygon && !is_drawing(l))
        .count();
    s.run("layer.move", &json!({"layer": id, "to": at})).map(|_| ())
}

/// The lines with each stretch once: a border two provinces share is one line, not two whose
/// dashes fill each other's gaps.
fn once(shapes: Vec<Vec<Vec<Coord>>>) -> Vec<Vec<Coord>> {
    let key = |c: Coord| ((c.x * 10.0).round() as i64, (c.y * 10.0).round() as i64);
    let mut seen = HashSet::new();
    let mut out: Vec<Vec<Coord>> = Vec::new();
    for line in shapes.into_iter().flatten() {
        let mut run: Vec<Coord> = Vec::new();
        for e in line.windows(2) {
            let (a, c) = (key(e[0]), key(e[1]));
            if a == c {
                continue;
            }
            if seen.insert(if a < c { (a, c) } else { (c, a) }) {
                if run.is_empty() {
                    run.push(e[0]);
                }
                run.push(e[1]);
            } else if !run.is_empty() {
                out.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_is_filled_by_its_rings_and_specks_are_not_sea() {
        let mut cells = vec![false; 100];
        let ring = |a: f64, b: f64| vec![Coord::new(a, a), Coord::new(b, a), Coord::new(b, b), Coord::new(a, b), Coord::new(a, a)];
        fill(&mut cells, 10, 10, &[ring(1.0, 9.0), ring(4.0, 6.0)], &|c| (c.x, c.y));
        assert_eq!(cells.iter().filter(|c| **c).count(), 64 - 4);
        cells[0] = true;
        without_specks(&mut cells, 10, 10, 5);
        assert!(!cells[0] && cells[11]);
    }

    #[test]
    fn a_border_two_places_share_is_drawn_once() {
        let c = Coord::new;
        let left = vec![c(0.0, 0.0), c(5.0, 0.0), c(5.0, 5.0), c(0.0, 0.0)];
        let right = vec![c(5.0, 5.0), c(5.0, 0.0), c(9.0, 0.0), c(5.0, 5.0)];
        let lines = once(vec![vec![left], vec![right]]);
        assert_eq!(lines.iter().map(|l| l.len() - 1).sum::<usize>(), 5);
    }
}
