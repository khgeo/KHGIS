//! Raster Paint: a brush stroke on a raster layer, as an image editor's brushes. Paint sets the
//! pixels under the brush to a value (a land-cover class, an elevation), Erase makes them
//! no-data, Blur smooths them (a DEM's noise) and Sharpen brings their detail out (a Sentinel-2
//! scene). Each stroke is one command and so one undo step. With `into`, the first stroke copies
//! the layer to a new one and paints there, leaving the original as it was.

use std::ops::Range;
use std::sync::Arc;

use rustgis_analysis::rasterops::NODATA;
use rustgis_data::raster::Raster;
use rustgis_geom::Coord;
use serde_json::{Value, json};

use super::{f, ps, uint};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("raster.paint", "Raster Paint Stroke", "Imagery › Imagery Tools", paint)
            .inputs(paint_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster layer, "stroke": [[lon, lat], ...] (the brush's path; one point for a dab), "tool"?: "paint" (default)|"erase"|"blur"|"sharpen"|"heal" (filled from round the brush)|"clone" (copied from source or from)|"content" (content-aware: filled with patches of what is round it)|"dodge" (lighter)|"burn" (darker)|"sponge" (less colour in the red, green and blue bands shown; value 1: more), "radius"?: metres on the ground, "radiusPixels"?: the raster's pixels (in place of radius), "value"?: n (paint: the value set; sponge: 1 for more colour), "add"?: true (paint: value added to the pixels, a negative one lowering them, in place of set), "source"?: [lon, lat] (clone: where the copy is taken from, for the stroke's first point or anchor), "anchor"?: [lon, lat] (clone: the point source stands for; default the stroke's first point), "from"?: raster layer (clone: copied from the same place in this layer, another date say), "band"?: n from 1 (only this band; default all), "strength"?: 0..1 (default 1 for paint, heal and clone, 0.5 for blur and sharpen), "hardness"?: 0..1 (how much of the brush is at full strength before it fades to its edge), "into"?: a layer name (copied from layer on the first stroke and painted there; the original stays as it was)} → the layer painted, the pixels changed, and whether into was made"#),
        C::new("raster.patch", "Raster Patch", "Imagery › Imagery Tools", patch)
            .inputs(paint_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster layer, "polygon": [[lon, lat], ...] (the area to patch), "method"?: "content" (default: content-aware, patches of what is round it)|"heal" (a smooth fill from its edge), "from"?: raster layer (the same place in this layer, another date say), "source"?: [lon, lat] (the area is taken from here, the polygon's first point standing for it), "band"?: n from 1, "into"?: a layer name (as raster.paint's)} → the area filled from round it (without from or source), or copied: the layer patched, the pixels changed, and whether into was made"#),
        C::new("raster.retouch", "Retouch (Smooth DEM, Sharpen, Dehaze)", "Imagery › Imagery Tools", |s, p| {
            super::workflows::made_or_ran(s, p, "raster.retouch")
        })
        .inputs(paint_inputs)
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .params(r#"{"layer": raster, "method": "smoothDem" (an elevation model smoothed, its ridges and valleys kept)|"sharpen" (an image's detail brought out; it adds none)|"dehaze" (each band's darkest values, its haze, subtracted), "size"?: 3..31 cells (smoothDem: the window its slopes are averaged over; default 11), "angle"?: degrees (smoothDem: slopes further apart than this aren't averaged together; default 15), "iterations"?: 1..50 (smoothDem; default 3), "radius"?: cells (sharpen: 1..100, default 2), "amount"?: 0..5 (sharpen; default 1), "percentile"?: 0..50 (dehaze: the dark value's; default 1), "band"?: n from 1 (default all), "name"?: output, "ran"?: (internal)} → a new layer"#),
        C::new("raster.fillVoids", "Fill Voids and Spikes", "Imagery › Imagery Tools", |s, p| super::workflows::made_or_ran(s, p, "raster.fillVoids"))
            .inputs(paint_inputs)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster (a DEM, say), "voids"?: true (default: fill the holes of no-data inside it from round them) or false, "maxVoid"?: pixels (larger holes are left; default 10000), "spikes"?: n (a cell further than this from the median of its neighbours takes that median: spikes and pits; default off), "band"?: n from 1 (default all), "name"?: output, "ran"?: (internal)} → a new layer, and how many cells were filled and taken out"#),
    ]
}

fn paint_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [ps(p, "layer"), ps(p, "from")].into_iter().flatten())
}

/// The most points a stroke keeps, and the largest window of pixels a stroke may touch.
const MOST_POINTS: usize = 20_000;
const MOST_PIXELS: u64 = 25_000_000;
/// The largest window a heal fills at once (its margin included).
const MOST_HEAL: u64 = 4_000_000;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Paint,
    Erase,
    Blur,
    Sharpen,
    Heal,
    Clone,
    Dodge,
    Burn,
    Sponge,
    Content,
}

/// Where Clone and Patch copy from: the same raster, so many columns and rows away, or another
/// raster at the same place.
enum Source {
    Offset(f64, f64),
    Layer(Arc<Raster>),
}

/// The pixels an edit covers: columns and rows of the raster, and each one's share of the edit.
struct Window {
    cols: Range<i64>,
    rows: Range<i64>,
    weight: Vec<f32>,
}

impl Window {
    fn width(&self) -> usize {
        (self.cols.end - self.cols.start) as usize
    }
}

/// What an edit is: its tool, value, strength, band, clone source.
struct Edit {
    tool: Tool,
    value: f32,
    strength: f32,
    only: Option<usize>,
    source: Option<Source>,
    /// The bands shown as red, green and blue (Sponge's).
    rgb: [usize; 3],
    /// Paint adds its value rather than setting it.
    add: bool,
}

fn points(p: &Value, key: &str) -> Result<Vec<Coord>, String> {
    let bad = || format!("each {key} point is [lon, lat]");
    p.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is required: [[lon, lat], ...]"))?
        .iter()
        .take(MOST_POINTS)
        .map(|v| {
            let a = v.as_array().ok_or_else(bad)?;
            let x = a.first().and_then(Value::as_f64).ok_or_else(bad)?;
            let y = a.get(1).and_then(Value::as_f64).ok_or_else(bad)?;
            if !x.is_finite() || !y.is_finite() {
                return Err(bad());
            }
            Ok(Coord::new(x, y))
        })
        .collect()
}

fn lonlat(p: &Value, key: &str) -> Result<Option<Coord>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let a = v.as_array().ok_or_else(|| format!("{key} is [lon, lat]"))?;
            match (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64)) {
                (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok(Some(Coord::new(x, y))),
                _ => Err(format!("{key} is [lon, lat]")),
            }
        }
    }
}

/// Where an edit goes: into a copy (made now, from `layer`) or the layer itself; and the raster
/// it starts from.
fn target(s: &Session, p: &Value, layer: &str) -> Result<(String, bool, Arc<Raster>), String> {
    let into = match ps(p, "into").map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => Some(super::within("into", "the copy's name", n, 200)?),
        None => None,
    };
    let exists = |n: &str| s.map().layer_by_name(n).is_some_and(|l| l.raster.is_some());
    let (target, create) = match into {
        Some(n) if exists(&n) => (n, false),
        Some(n) => (n, true),
        None => (layer.to_string(), false),
    };
    let r = super::imagery::raster_named(s, if create { layer } else { &target })?;
    r.require_coordinates()?;
    if r.overview.is_some() && !create {
        return Err(format!(
            "{} is read at a reduced resolution ({} × {} of the file); paint a copy of it (into) to keep the edit",
            r.name, r.width, r.height
        ));
    }
    Ok((target, create, r))
}

fn band_of(p: &Value, r: &Raster) -> Result<Option<usize>, String> {
    match p.get("band") {
        None | Some(Value::Null) => Ok(None),
        Some(_) => Ok(Some(
            uint(p, "band")
                .filter(|b| *b >= 1 && *b <= r.band_count() as u64)
                .ok_or_else(|| format!("{} has bands 1 to {}", r.name, r.band_count()))? as usize
                - 1,
        )),
    }
}

/// `c` on `r`'s grid, as column and row.
fn pixel(r: &Raster, c: Coord) -> Option<(f64, f64)> {
    r.transformer().from_lonlat(c).map(|w| r.transform.to_pixel(w))
}

/// Clone's and Patch's source: another layer, or an offset from `anchor` to `source`.
fn source_of(s: &Session, p: &Value, r: &Raster, anchor: Option<Coord>) -> Result<Option<Source>, String> {
    if let Some(from) = ps(p, "from") {
        let src = super::imagery::raster_named(s, from)?;
        src.require_coordinates()?;
        return Ok(Some(Source::Layer(src)));
    }
    let Some(src) = lonlat(p, "source")? else { return Ok(None) };
    let anchor = lonlat(p, "anchor")?.or(anchor).ok_or("source needs a point it stands for")?;
    let (a, b) = (pixel(r, anchor), pixel(r, src));
    match (a, b) {
        (Some(a), Some(b)) => Ok(Some(Source::Offset((b.0 - a.0).round(), (b.1 - a.1).round()))),
        _ => Err("the source is outside what the raster's coordinate system covers".into()),
    }
}

fn paint(s: &mut Session, p: &Value) -> CmdResult {
    let layer = ps(p, "layer").ok_or("layer is required")?.to_string();
    let tool = match ps(p, "tool").unwrap_or("paint") {
        "paint" => Tool::Paint,
        "erase" => Tool::Erase,
        "blur" => Tool::Blur,
        "sharpen" => Tool::Sharpen,
        "heal" => Tool::Heal,
        "clone" => Tool::Clone,
        "dodge" => Tool::Dodge,
        "burn" => Tool::Burn,
        "sponge" => Tool::Sponge,
        "content" => Tool::Content,
        o => return Err(format!("unknown tool '{o}': paint, erase, blur, sharpen, heal, clone, content, dodge, burn or sponge")),
    };
    let stroke = points(p, "stroke")?;
    if stroke.is_empty() {
        return Err("the stroke has no points".into());
    }
    let soft = matches!(tool, Tool::Blur | Tool::Sharpen | Tool::Dodge | Tool::Burn | Tool::Sponge);
    let strength = f(p, "strength").unwrap_or(if soft { 0.5 } else { 1.0 }).clamp(0.0, 1.0);
    let hardness = f(p, "hardness").unwrap_or(match tool {
        Tool::Blur | Tool::Sharpen | Tool::Dodge | Tool::Burn | Tool::Sponge => 0.3,
        Tool::Heal | Tool::Clone | Tool::Content => 0.6,
        _ => 1.0,
    });
    let hardness = hardness.clamp(0.0, 1.0);
    let value = f(p, "value");
    if tool == Tool::Paint && value.is_none_or(|v| !v.is_finite()) {
        return Err("value is required to paint (the value the brush sets)".into());
    }
    let (target, create, r) = target(s, p, &layer)?;
    let only = band_of(p, &r)?;
    let source = if tool == Tool::Clone {
        Some(source_of(s, p, &r, stroke.first().copied())?.ok_or("clone needs a source (a point) or from (a layer)")?)
    } else {
        None
    };

    // The stroke on the raster's grid, and the brush's radius in its pixels.
    let pts: Vec<(f64, f64)> = stroke.iter().filter_map(|c| pixel(&r, *c)).collect();
    let first = *pts.first().ok_or("the stroke is outside what the raster's coordinate system covers")?;
    let radius = match (f(p, "radiusPixels"), f(p, "radius")) {
        (Some(px), _) => px,
        (None, Some(m)) => m / pixel_metres(&r, first).ok_or("the raster's pixel size can't be measured there")?,
        (None, None) => return Err("radius (metres) or radiusPixels is required".into()),
    };
    if !radius.is_finite() || radius <= 0.0 {
        return Err("the radius is more than 0".into());
    }
    let radius = radius.clamp(0.5, 100_000.0);
    let win = brush_window(&r, &pts, radius, hardness)?;
    // Sponge works on the colour the layer shows: its red, green and blue bands.
    let rgb = s.map().layer_by_name(&layer).and_then(|l| l.raster.as_ref()).map(|l| match l.style.renderer {
        rustgis_map::RasterRenderer::Rgb { red, green, blue } => [red, green, blue],
        _ => [0, 1, 2],
    });
    let rgb = rgb.unwrap_or([0, 1, 2]);
    if tool == Tool::Sponge && rgb.iter().any(|b| *b >= r.band_count()) {
        return Err(format!("{} has no red, green and blue bands for the sponge", r.name));
    }
    let add = p.get("add").and_then(Value::as_bool).unwrap_or(false);
    let edit = Edit { tool, value: value.unwrap_or(0.0) as f32, strength: strength as f32, only, source, rgb, add };
    apply(s, &layer, target, create, &r, &win, &edit)
}

/// The pixels a brush along `pts` covers, each its share: 1 in the brush's core (`hardness` of
/// its radius), fading to 0 at its edge.
fn brush_window(r: &Raster, pts: &[(f64, f64)], radius: f64, hardness: f64) -> Result<Window, String> {
    let (mut c0, mut r0, mut c1, mut r1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in pts {
        (c0, r0, c1, r1) = (c0.min(x - radius), r0.min(y - radius), c1.max(x + radius), r1.max(y + radius));
    }
    let (w, h) = (i64::from(r.width), i64::from(r.height));
    let cols = (c0.floor() as i64).max(0)..(c1.ceil() as i64 + 1).min(w);
    let rows = (r0.floor() as i64).max(0)..(r1.ceil() as i64 + 1).min(h);
    if cols.is_empty() || rows.is_empty() {
        return Err("the stroke is outside the raster".into());
    }
    if (cols.end - cols.start) as u64 * (rows.end - rows.start) as u64 > MOST_PIXELS {
        return Err("the brush covers too many pixels at once; make it smaller or zoom in".into());
    }
    let path = densified(pts, (radius / 3.0).max(0.5));
    // Each dab visits the square round it: a long stroke with a wide brush is refused, not slow.
    if path.len() as f64 * (2.0 * radius + 1.0).powi(2) > 4.0e8 {
        return Err("the stroke is too long for a brush this wide; paint in shorter strokes".into());
    }
    let ww = (cols.end - cols.start) as usize;
    let mut weight = vec![0.0f32; ww * (rows.end - rows.start) as usize];
    let core = radius * hardness;
    for (x, y) in &path {
        let (xa, xb) = (((x - radius).floor() as i64).max(cols.start), ((x + radius).ceil() as i64).min(cols.end - 1));
        let (ya, yb) = (((y - radius).floor() as i64).max(rows.start), ((y + radius).ceil() as i64).min(rows.end - 1));
        for row in ya..=yb {
            for col in xa..=xb {
                let d = ((col as f64 + 0.5 - x).powi(2) + (row as f64 + 0.5 - y).powi(2)).sqrt();
                if d > radius {
                    continue;
                }
                let share = if d <= core || radius <= core { 1.0 } else { (radius - d) / (radius - core) };
                let i = (row - rows.start) as usize * ww + (col - cols.start) as usize;
                if let Some(wt) = weight.get_mut(i) {
                    *wt = wt.max(share as f32);
                }
            }
        }
    }
    Ok(Window { cols, rows, weight })
}

fn patch(s: &mut Session, p: &Value) -> CmdResult {
    let layer = ps(p, "layer").ok_or("layer is required")?.to_string();
    let ring = points(p, "polygon")?;
    if ring.len() < 3 {
        return Err("the polygon needs at least three points".into());
    }
    let (target, create, r) = target(s, p, &layer)?;
    let only = band_of(p, &r)?;
    let source = source_of(s, p, &r, ring.first().copied())?;
    let tool = match (&source, ps(p, "method")) {
        (Some(_), _) => Tool::Clone,
        (None, None | Some("content")) => Tool::Content,
        (None, Some("heal")) => Tool::Heal,
        (None, Some(o)) => return Err(format!("unknown method '{o}': content or heal")),
    };
    let px: Vec<(f64, f64)> = ring.iter().filter_map(|c| pixel(&r, *c)).collect();
    if px.len() < 3 {
        return Err("the polygon is outside what the raster's coordinate system covers".into());
    }
    let (mut c0, mut r0, mut c1, mut r1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in &px {
        (c0, r0, c1, r1) = (c0.min(*x), r0.min(*y), c1.max(*x), r1.max(*y));
    }
    let (w, h) = (i64::from(r.width), i64::from(r.height));
    let cols = (c0.floor() as i64).max(0)..(c1.ceil() as i64 + 1).min(w);
    let rows = (r0.floor() as i64).max(0)..(r1.ceil() as i64 + 1).min(h);
    if cols.is_empty() || rows.is_empty() {
        return Err("the polygon is outside the raster".into());
    }
    if (cols.end - cols.start) as u64 * (rows.end - rows.start) as u64 > MOST_PIXELS {
        return Err("the polygon covers too many pixels at once; patch a smaller area".into());
    }
    let ww = (cols.end - cols.start) as usize;
    let mut weight = vec![0.0f32; ww * (rows.end - rows.start) as usize];
    for row in rows.clone() {
        for col in cols.clone() {
            if inside(&px, col as f64 + 0.5, row as f64 + 0.5)
                && let Some(wt) = weight.get_mut((row - rows.start) as usize * ww + (col - cols.start) as usize)
            {
                *wt = 1.0;
            }
        }
    }
    if !weight.iter().any(|w| *w > 0.0) {
        return Err("no pixel centres fall in the polygon".into());
    }
    let win = Window { cols, rows, weight };
    apply(s, &layer, target, create, &r, &win, &Edit { tool, value: 0.0, strength: 1.0, only, source, rgb: [0, 1, 2], add: false })
}

/// Whether (`x`, `y`) is inside the ring (even-odd).
fn inside(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut odd = false;
    let n = ring.len();
    for i in 0..n {
        let (Some(a), Some(b)) = (ring.get(i), ring.get((i + n - 1) % n)) else { continue };
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

/// Applies `e` to `r`'s pixels in `win`, and keeps them: in `target`, made now as a copy of
/// `layer` when `create`.
fn apply(s: &mut Session, layer: &str, target: String, create: bool, r: &Raster, win: &Window, e: &Edit) -> CmdResult {
    let nodata = r.nodata.map(|v| v as f32);
    let is_data = |v: f32| v.is_finite() && nodata.is_none_or(|n| v != n);
    let (lo, hi, whole) = type_range(&r.data_type);
    let w = i64::from(r.width);
    let ww = win.width();
    let mut bands = super::imagery::copied(r)?;
    let mut changed = 0usize;
    let erase_to = nodata.unwrap_or(NODATA);
    // Content-aware fill works on every band at once.
    let content = if e.tool == Tool::Content { Some(content_filled(r, win, &is_data)?) } else { None };
    for (bi, band) in bands.iter_mut().enumerate() {
        if e.only.is_some_and(|o| o != bi) || (e.tool == Tool::Sponge && !e.rgb.contains(&bi)) {
            continue;
        }
        // Dodge and Burn move towards the band's lightest and darkest values.
        let (band_lo, band_hi) = r.bands.get(bi).map_or((lo, hi), |b| (b.stats.min as f32, b.stats.max as f32));
        let helper = match e.tool {
            Tool::Blur | Tool::Sharpen => {
                let reach = ((ww.max((win.rows.end - win.rows.start) as usize) as f64) * 0.12).round().clamp(1.0, 12.0) as i64;
                Some(blur(band, r.width as usize, &win.cols, &win.rows, reach, &is_data))
            }
            Tool::Heal => Some(healed(band, r.width as usize, win, &is_data)?),
            Tool::Content => content.as_ref().and_then(|c| c.get(bi)).cloned(),
            _ => None,
        };
        for row in win.rows.clone() {
            for col in win.cols.clone() {
                let wi = (row - win.rows.start) as usize * ww + (col - win.cols.start) as usize;
                let share = win.weight.get(wi).copied().unwrap_or(0.0);
                if share <= 0.0 {
                    continue;
                }
                let at = (row * w + col) as usize;
                let Some(v) = band.get(at).copied() else { continue };
                let k = share * e.strength;
                let toward = |to: f32| if !is_data(v) || k >= 0.999 { to } else { v + k * (to - v) };
                let new = match e.tool {
                    Tool::Erase if share >= 0.5 => erase_to,
                    Tool::Erase => continue,
                    Tool::Paint if e.add => {
                        if !is_data(v) {
                            continue;
                        }
                        v + k * e.value
                    }
                    Tool::Paint => toward(e.value),
                    Tool::Blur | Tool::Sharpen if !is_data(v) => continue,
                    Tool::Blur | Tool::Sharpen | Tool::Heal | Tool::Content => {
                        let Some(b) = helper.as_ref().and_then(|b| b.get(wi)).copied().filter(|b| b.is_finite()) else { continue };
                        match e.tool {
                            Tool::Blur => v + k * (b - v),
                            Tool::Sharpen => v + k * 1.5 * (v - b),
                            _ => toward(b),
                        }
                    }
                    Tool::Clone => {
                        let Some(src) = cloned(r, e.source.as_ref(), bi, col, row) else { continue };
                        toward(src)
                    }
                    Tool::Dodge | Tool::Burn | Tool::Sponge if !is_data(v) => continue,
                    Tool::Dodge => v + k * 0.3 * (band_hi - v).max(0.0),
                    Tool::Burn => v - k * 0.3 * (v - band_lo).max(0.0),
                    Tool::Sponge => {
                        // The pixel's grey: the mean of its red, green and blue as read.
                        let grey =
                            e.rgb.iter().filter_map(|b| r.bands.get(*b)?.data.get(at).copied().filter(|x| is_data(*x))).collect::<Vec<_>>();
                        if grey.len() < 3 {
                            continue;
                        }
                        let mean = grey.iter().sum::<f32>() / 3.0;
                        if e.value > 0.0 { v + k * 0.5 * (v - mean) } else { v + k * 0.5 * (mean - v) }
                    }
                };
                let new = if e.tool == Tool::Erase { new } else { fit(new, lo, hi, whole) };
                if let Some(o) = band.get_mut(at)
                    && new != *o
                    && !(new.is_nan() && o.is_nan())
                {
                    *o = new;
                    changed += 1;
                }
            }
        }
    }
    if changed == 0 && !create {
        return Ok(json!({"layer": target, "pixels": 0, "created": false}));
    }
    let nodata_out = if e.tool == Tool::Erase && r.nodata.is_none() { Some(f64::from(NODATA)) } else { r.nodata };
    let name = if create { target.clone() } else { r.name.clone() };
    let mut out = Raster::new(name, r.width, r.height, bands, r.transform, r.crs, nodata_out, r.color.clone(), r.data_type.clone())
        .map_err(|e| e.to_string())?;
    out.bands.iter_mut().zip(&r.bands).for_each(|(o, i)| {
        o.name = i.name.clone();
        o.wavelength = i.wavelength;
        o.classes = i.classes.clone();
    });
    out.keep_rounded_mark(r);
    if create {
        let style = s.map().layer_by_name(layer).and_then(|l| l.raster.as_ref()).map(|l| l.style.clone());
        let mut new = super::imagery::layer_of(out)?;
        if let Some(style) = style {
            new.style = style;
        }
        super::raster::add_raster_after(s, &target, new, Some(false))?;
        if r.overview.is_some() {
            s.notify(
                format!(
                    "{target} keeps {layer} at the resolution it is read at ({} × {} pixels), not the file's full resolution",
                    r.width, r.height
                ),
                false,
            );
        }
        // The copy may have been named apart from a layer of that name that isn't a raster.
        let made = s.active_layer.and_then(|id| s.map().layer(id)).map(|l| l.name.clone()).unwrap_or(target);
        return Ok(json!({"layer": made, "pixels": changed, "created": true}));
    }
    super::imagery::replace(s, &target, out)?;
    Ok(json!({"layer": target, "pixels": changed, "created": false}))
}

/// The value Clone copies to (`col`, `row`) of band `bi`: from the same raster so far away, or
/// from the same place in another (its nearest pixel; its last band for a band it hasn't).
fn cloned(r: &Raster, source: Option<&Source>, bi: usize, col: i64, row: i64) -> Option<f32> {
    match source? {
        Source::Offset(dc, dr) => {
            let (c, rr) = (col + *dc as i64, row + *dr as i64);
            if c < 0 || rr < 0 || c >= i64::from(r.width) || rr >= i64::from(r.height) {
                return None;
            }
            let v = *r.bands.get(bi)?.data.get((rr * i64::from(r.width) + c) as usize)?;
            r.is_valid(v).then_some(v)
        }
        Source::Layer(src) => {
            let ll = r.transformer().to_lonlat(r.transform.to_world(col as f64 + 0.5, row as f64 + 0.5))?;
            let (c, rr) = pixel(src, ll)?;
            if c < 0.0 || rr < 0.0 || c >= f64::from(src.width) || rr >= f64::from(src.height) {
                return None;
            }
            let band = src.bands.get(bi).or_else(|| src.bands.last())?;
            let v = *band.data.get(rr as usize * src.width as usize + c as usize)?;
            src.is_valid(v).then_some(v)
        }
    }
}

/// The largest hole content-aware fill takes at once.
const MOST_CONTENT: usize = 100_000;

/// The window's pixels filled content-aware, every band at once (a margin past the window as
/// what it copies from): each band's, one per window pixel.
fn content_filled(r: &Raster, win: &Window, is_data: &dyn Fn(f32) -> bool) -> Result<Vec<Vec<f32>>, String> {
    let width = r.width as usize;
    let (ww, wh) = (win.width() as i64, win.rows.end - win.rows.start);
    let margin = ww.max(wh).clamp(16, 150);
    let (xa, xb) = ((win.cols.start - margin).max(0), (win.cols.end + margin).min(i64::from(r.width)));
    let (ya, yb) = ((win.rows.start - margin).max(0), (win.rows.end + margin).min(i64::from(r.height)));
    let (mw, mh) = ((xb - xa) as usize, (yb - ya) as usize);
    if mw as u64 * mh as u64 > MOST_HEAL {
        return Err("the area is too large to fill at once; fill it in smaller pieces".into());
    }
    let mut unknown = vec![false; mw * mh];
    for y in 0..mh {
        for x in 0..mw {
            let (col, row) = (xa + x as i64, ya + y as i64);
            if win.cols.contains(&col) && win.rows.contains(&row) {
                let wi = (row - win.rows.start) as usize * win.width() + (col - win.cols.start) as usize;
                unknown[y * mw + x] = win.weight.get(wi).is_some_and(|w| *w > 0.0);
            }
        }
    }
    if unknown.iter().filter(|u| **u).count() > MOST_CONTENT {
        return Err(format!(
            "the area is too large to fill content-aware at once (more than {MOST_CONTENT} pixels); fill it in smaller pieces"
        ));
    }
    let mut bands: Vec<Vec<f32>> = r
        .bands
        .iter()
        .map(|b| {
            let mut v = Vec::with_capacity(mw * mh);
            for y in 0..mh {
                for x in 0..mw {
                    v.push(b.data.get((ya as usize + y) * width + xa as usize + x).copied().unwrap_or(f32::NAN));
                }
            }
            v
        })
        .collect();
    // A single band of measures (a DEM) is copied by its shape; classes and pictures by value.
    let relative = r.bands.len() == 1 && r.bands.first().is_some_and(|b| b.classes.is_empty() && b.stats.categories.is_none());
    let settings = rustgis_analysis::contentfill::Settings { radius: 4, relative };
    let filled = rustgis_analysis::contentfill::fill(&mut bands, mw, mh, &unknown, is_data, settings).map_err(String::from)?;
    if filled == 0 {
        return Err("there is nothing round the area whole enough to fill it from; try Heal".into());
    }
    Ok(bands
        .iter()
        .map(|b| {
            let mut out = Vec::with_capacity(win.weight.len());
            for row in win.rows.clone() {
                for col in win.cols.clone() {
                    out.push(b.get((row - ya) as usize * mw + (col - xa) as usize).copied().unwrap_or(f32::NAN));
                }
            }
            out
        })
        .collect())
}

/// The window's pixels filled from round them (a margin past the window as context): one per
/// window pixel.
fn healed(band: &[f32], width: usize, win: &Window, is_data: &dyn Fn(f32) -> bool) -> Result<Vec<f32>, String> {
    let height = (band.len() / width.max(1)) as i64;
    let (ww, wh) = (win.width() as i64, win.rows.end - win.rows.start);
    let margin = (ww.max(wh) / 2).clamp(4, 64);
    let (xa, xb) = ((win.cols.start - margin).max(0), (win.cols.end + margin).min(width as i64));
    let (ya, yb) = ((win.rows.start - margin).max(0), (win.rows.end + margin).min(height));
    let (mw, mh) = ((xb - xa) as usize, (yb - ya) as usize);
    if mw as u64 * mh as u64 > MOST_HEAL {
        return Err("the area is too large to heal at once; heal it in smaller pieces".into());
    }
    let mut vals = vec![0.0f32; mw * mh];
    let mut unknown = vec![false; mw * mh];
    for y in 0..mh {
        for x in 0..mw {
            let (col, row) = (xa + x as i64, ya + y as i64);
            vals[y * mw + x] = band.get(row as usize * width + col as usize).copied().unwrap_or(f32::NAN);
            if win.cols.contains(&col) && win.rows.contains(&row) {
                let wi = (row - win.rows.start) as usize * win.width() + (col - win.cols.start) as usize;
                unknown[y * mw + x] = win.weight.get(wi).is_some_and(|w| *w > 0.0);
            }
        }
    }
    let filled = rustgis_analysis::inpaint::fill(&mut vals, mw, mh, &unknown, is_data).map_err(String::from)?;
    if filled == 0 {
        return Err("there is nothing round the area to heal it from".into());
    }
    let mut out = Vec::with_capacity(win.weight.len());
    for row in win.rows.clone() {
        for col in win.cols.clone() {
            out.push(vals.get((row - ya) as usize * mw + (col - xa) as usize).copied().unwrap_or(f32::NAN));
        }
    }
    Ok(out)
}

/// Retouch: what it reads of the session, and the work that makes the new layer.
pub(crate) fn retouch_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = super::imagery::raster(s, p)?;
    r.require_coordinates()?;
    let method = ps(p, "method").ok_or("method is required: smoothDem, sharpen or dehaze")?.to_string();
    let int = |k: &str, d: u64, range: std::ops::RangeInclusive<u64>| -> Result<u64, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(_) => uint(p, k).filter(|v| range.contains(v)).ok_or_else(|| format!("{k} is {} to {}", range.start(), range.end())),
        }
    };
    let num = |k: &str, d: f64, lo: f64, hi: f64| -> Result<f64, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(_) => f(p, k).filter(|v| v.is_finite() && (lo..=hi).contains(v)).ok_or_else(|| format!("{k} is {lo} to {hi}")),
        }
    };
    let suffix = match method.as_str() {
        "smoothDem" => "smoothed",
        "sharpen" => "sharpened",
        "dehaze" => "dehazed",
        o => return Err(format!("unknown method '{o}': smoothDem, sharpen or dehaze")),
    };
    let size = int("size", 11, 3..=31)? as usize;
    let angle = num("angle", 15.0, 1.0, 90.0)?;
    let iterations = int("iterations", 3, 1..=50)? as usize;
    let radius = int("radius", 2, 1..=100)? as usize;
    let amount = num("amount", 1.0, 0.0, 5.0)? as f32;
    let percentile = num("percentile", 1.0, 0.0, 50.0)?;
    let only = band_of(p, &r)?;
    // A cell's ground size, for the slopes: measured at the raster's middle.
    let cell = if method == "smoothDem" {
        let mid = (f64::from(r.width) / 2.0, f64::from(r.height) / 2.0);
        Some(cell_metres(&r, mid).ok_or("the raster's cell size can't be measured")?)
    } else {
        None
    };
    let out = super::imagery::name(p, format!("{}_{suffix}", r.name))?;
    let layer = ps(p, "layer").unwrap_or_default();
    let style = s.map().layer_by_name(layer).and_then(|l| l.raster.as_ref()).map(|l| l.style.clone());
    Ok(Box::new(move || {
        let nodata = r.nodata.map(|v| v as f32);
        let is_data = |v: f32| v.is_finite() && nodata.is_none_or(|n| v != n);
        let (lo, hi, whole) = type_range(&r.data_type);
        let (w, h) = (r.width as usize, r.height as usize);
        let mut bands = super::imagery::copied(&r)?;
        let (mut clamped, mut darks) = (0usize, Vec::new());
        for (bi, band) in bands.iter_mut().enumerate() {
            if only.is_some_and(|o| o != bi) {
                continue;
            }
            let new = match (method.as_str(), cell) {
                ("smoothDem", Some(c)) => {
                    rustgis_analysis::retouch::smooth_dem(band, w, h, c, (size, angle, iterations), &is_data).map_err(String::from)?
                }
                ("sharpen", _) => rustgis_analysis::retouch::sharpen(band, w, h, radius, amount, &is_data).map_err(String::from)?,
                _ => {
                    let Some(dark) = rustgis_analysis::retouch::dark_value(band, percentile, &is_data) else { continue };
                    darks.push(json!({"band": bi + 1, "dark": dark}));
                    band.iter().map(|v| if is_data(*v) { v - dark } else { *v }).collect()
                }
            };
            for (o, v) in band.iter_mut().zip(new) {
                if is_data(*o) {
                    let kept = fit(v, lo, hi, whole);
                    if (kept - v).abs() > if whole { 0.5 } else { 0.0 } {
                        clamped += 1;
                    }
                    *o = kept;
                }
            }
        }
        let mut res =
            Raster::new(out.clone(), r.width, r.height, bands, r.transform, r.crs, r.nodata, r.color.clone(), r.data_type.clone())
                .map_err(|e| e.to_string())?;
        res.bands.iter_mut().zip(&r.bands).for_each(|(o, i)| {
            o.name = i.name.clone();
            o.wavelength = i.wavelength;
            o.classes = i.classes.clone();
        });
        res.keep_rounded_mark(&r);
        let mut layer = super::imagery::layer_of(res)?;
        if let Some(style) = style {
            layer.style = style;
        }
        let mut notes = Vec::new();
        if clamped > 0 {
            notes.push(format!("{out}: {clamped} values went past what its {} pixels hold and were kept at the nearest", r.data_type));
        }
        let extra = json!({"method": method, "clamped": clamped, "darkValues": darks});
        Ok(super::workflows::made_layer(out, layer, Some(extra), Some(super::workflows::notices(notes))))
    }))
}

/// A cell's ground width and height at `at` (column, row), in metres, measured on the sphere.
fn cell_metres(r: &Raster, (c, row): (f64, f64)) -> Option<(f64, f64)> {
    let tr = r.transformer();
    let ll = |c: f64, row: f64| tr.to_lonlat(r.transform.to_world(c, row));
    let (a, b, d) = (ll(c, row)?, ll(c + 1.0, row)?, ll(c, row + 1.0)?);
    let metres = |p: Coord, q: Coord| {
        let k = 111_320.0;
        let dx = (q.x - p.x) * k * ((p.y + q.y) / 2.0).to_radians().cos();
        let dy = (q.y - p.y) * k;
        (dx * dx + dy * dy).sqrt()
    };
    let (x, y) = (metres(a, b), metres(a, d));
    (x.is_finite() && y.is_finite() && x > 0.0 && y > 0.0).then_some((x, y))
}

/// Fill Voids and Spikes: what it reads of the session, and the work that makes the new layer.
pub(crate) fn fill_work(s: &Session, p: &Value) -> Result<super::workflows::Work, String> {
    let r = super::imagery::raster(s, p)?;
    r.require_coordinates()?;
    let voids = match p.get("voids") {
        None | Some(Value::Null) => true,
        Some(v) => v.as_bool().ok_or("voids is true or false")?,
    };
    let most = match p.get("maxVoid") {
        None | Some(Value::Null) => 10_000,
        Some(_) => uint(p, "maxVoid").filter(|n| (1..=100_000_000).contains(n)).ok_or("maxVoid is 1 or more pixels")? as usize,
    };
    let spikes = match p.get("spikes") {
        None | Some(Value::Null) => None,
        Some(_) => Some(f(p, "spikes").filter(|t| t.is_finite() && *t > 0.0).ok_or("spikes is a difference more than 0")? as f32),
    };
    if !voids && spikes.is_none() {
        return Err("nothing to do: give voids or spikes".into());
    }
    let only = band_of(p, &r)?;
    let out = super::imagery::name(p, format!("{}_filled", r.name))?;
    let layer = ps(p, "layer").unwrap_or_default();
    let style = s.map().layer_by_name(layer).and_then(|l| l.raster.as_ref()).map(|l| l.style.clone());
    Ok(Box::new(move || {
        let nodata = r.nodata.map(|v| v as f32);
        let is_data = |v: f32| v.is_finite() && nodata.is_none_or(|n| v != n);
        let (w, h) = (r.width as usize, r.height as usize);
        let mut bands = super::imagery::copied(&r)?;
        let (mut filled, mut despiked, mut large, mut edge) = (0usize, 0usize, 0usize, 0usize);
        for (bi, band) in bands.iter_mut().enumerate() {
            if only.is_some_and(|o| o != bi) {
                continue;
            }
            if let Some(t) = spikes {
                despiked += rustgis_analysis::inpaint::despike(band, w, h, t, &is_data).map_err(String::from)?;
            }
            if voids {
                let (holes, l, e) = rustgis_analysis::inpaint::voids(band, w, h, most, &is_data).map_err(String::from)?;
                (large, edge) = (large.max(l), edge.max(e));
                filled += rustgis_analysis::inpaint::fill(band, w, h, &holes, &is_data).map_err(String::from)?;
            }
        }
        let mut res =
            Raster::new(out.clone(), r.width, r.height, bands, r.transform, r.crs, r.nodata, r.color.clone(), r.data_type.clone())
                .map_err(|e| e.to_string())?;
        res.bands.iter_mut().zip(&r.bands).for_each(|(o, i)| {
            o.name = i.name.clone();
            o.wavelength = i.wavelength;
            o.classes = i.classes.clone();
        });
        res.keep_rounded_mark(&r);
        let mut layer = super::imagery::layer_of(res)?;
        if let Some(style) = style {
            layer.style = style;
        }
        let mut notes = Vec::new();
        if large > 0 {
            notes.push(format!("{out}: {large} holes larger than {most} pixels were left as no-data"));
        }
        if edge > 0 {
            notes.push(format!("{out}: {edge} areas of no-data at the raster's edge were left (its border, not voids)"));
        }
        let extra = json!({"filled": filled, "spikes": despiked, "largeVoidsLeft": large, "edgeAreasLeft": edge});
        Ok(super::workflows::made_layer(out, layer, Some(extra), Some(super::workflows::notices(notes))))
    }))
}

/// The ground size of one of `r`'s pixels at `at` (column, row), in metres: the mean of its
/// width and height, measured on the sphere.
fn pixel_metres(r: &Raster, (c, row): (f64, f64)) -> Option<f64> {
    let tr = r.transformer();
    let ll = |c: f64, row: f64| tr.to_lonlat(r.transform.to_world(c, row));
    let (a, b, d) = (ll(c, row)?, ll(c + 1.0, row)?, ll(c, row + 1.0)?);
    let metres = |p: Coord, q: Coord| {
        let k = 111_320.0;
        let dx = (q.x - p.x) * k * ((p.y + q.y) / 2.0).to_radians().cos();
        let dy = (q.y - p.y) * k;
        (dx * dx + dy * dy).sqrt()
    };
    let m = (metres(a, b) * metres(a, d)).sqrt();
    (m.is_finite() && m > 0.0).then_some(m)
}

/// The path with points added so none is more than `step` pixels from the next.
fn densified(pts: &[(f64, f64)], step: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(pts.len());
    for (i, p) in pts.iter().enumerate() {
        if let Some(q) = i.checked_sub(1).and_then(|j| pts.get(j)) {
            let d = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            let n = ((d / step).ceil() as usize).min(10_000);
            if out.len() + n > 2_000_000 {
                break;
            }
            for k in 1..n {
                let t = k as f64 / n as f64;
                out.push((q.0 + t * (p.0 - q.0), q.1 + t * (p.1 - q.1)));
            }
        }
        out.push(*p);
    }
    out
}

/// The range a pixel type holds, and whether it holds whole numbers only.
fn type_range(data_type: &str) -> (f32, f32, bool) {
    match data_type {
        "Byte" | "UInt8" => (0.0, 255.0, true),
        "Int8" => (-128.0, 127.0, true),
        "UInt16" => (0.0, 65535.0, true),
        "Int16" => (-32768.0, 32767.0, true),
        "UInt32" => (0.0, 4_294_967_295.0, true),
        "Int32" => (-2_147_483_648.0, 2_147_483_647.0, true),
        _ => (f32::MIN, f32::MAX, false),
    }
}

/// `v` kept within its pixel type: rounded for whole-number types.
fn fit(v: f32, lo: f32, hi: f32, whole: bool) -> f32 {
    let v = v.clamp(lo, hi);
    if whole { v.round() } else { v }
}

/// The band smoothed over the window (columns `cols`, rows `rows`): a box `reach` pixels each
/// way, taken twice (near a Gaussian), over the pixels that hold data only; one per window pixel.
fn blur(
    band: &[f32],
    width: usize,
    cols: &std::ops::Range<i64>,
    rows: &std::ops::Range<i64>,
    reach: i64,
    is_data: &dyn Fn(f32) -> bool,
) -> Vec<f32> {
    let height = (band.len() / width.max(1)) as i64;
    let width_i = width as i64;
    // The window and its margin, as far as the band goes.
    let (xa, xb) = ((cols.start - 2 * reach).max(0), (cols.end + 2 * reach).min(width_i));
    let (ya, yb) = ((rows.start - 2 * reach).max(0), (rows.end + 2 * reach).min(height));
    let (mw, mh) = ((xb - xa) as usize, (yb - ya) as usize);
    let mut val = vec![0.0f32; mw * mh];
    let mut has = vec![0.0f32; mw * mh];
    for y in 0..mh {
        for x in 0..mw {
            let v = band.get((ya as usize + y) * width + xa as usize + x).copied().unwrap_or(f32::NAN);
            if is_data(v) {
                val[y * mw + x] = v;
                has[y * mw + x] = 1.0;
            }
        }
    }
    let r = reach.max(1) as usize;
    for _ in 0..2 {
        val = box_pass(&val, mw, mh, r, true);
        has = box_pass(&has, mw, mh, r, true);
        val = box_pass(&val, mw, mh, r, false);
        has = box_pass(&has, mw, mh, r, false);
        // Back to means, so the second pass weighs them evenly.
        for (v, h) in val.iter_mut().zip(has.iter_mut()) {
            if *h > 0.0 {
                *v /= *h;
                *h = 1.0;
            }
        }
    }
    let ww = (cols.end - cols.start) as usize;
    let mut out = Vec::with_capacity(ww * (rows.end - rows.start) as usize);
    for row in rows.clone() {
        for col in cols.clone() {
            let i = (row - ya) as usize * mw + (col - xa) as usize;
            let orig = band.get(row as usize * width + col as usize).copied().unwrap_or(0.0);
            out.push(if has.get(i).copied().unwrap_or(0.0) > 0.0 { val.get(i).copied().unwrap_or(orig) } else { orig });
        }
    }
    out
}

/// A running sum `r` pixels each way along rows (`across`) or columns.
fn box_pass(src: &[f32], w: usize, h: usize, r: usize, across: bool) -> Vec<f32> {
    let mut out = vec![0.0f32; src.len()];
    let (lines, len) = if across { (h, w) } else { (w, h) };
    let at = |line: usize, k: usize| if across { line * w + k } else { k * w + line };
    let mut sums = vec![0.0f64; len + 1];
    for line in 0..lines {
        for k in 0..len {
            sums[k + 1] = sums[k] + f64::from(src.get(at(line, k)).copied().unwrap_or(0.0));
        }
        for k in 0..len {
            let (a, b) = (k.saturating_sub(r), (k + r + 1).min(len));
            if let Some(o) = out.get_mut(at(line, k)) {
                *o = (sums[b] - sums[a]) as f32;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use rustgis_data::raster::{ColorHint, Crs, GeoTransform, Raster};
    use serde_json::json;

    use crate::Session;

    fn session(values: Vec<f32>, data_type: &str) -> Session {
        let mut s = Session::new(crate::Project::default());
        let gt = GeoTransform { origin_x: 0.0, origin_y: 0.02, pixel_width: 0.001, pixel_height: -0.001 };
        let r = Raster::new("dem", 20, 20, vec![values], gt, Crs::LonLat, Some(-9999.0), ColorHint::Gray, data_type).unwrap();
        s.map_mut().add_raster("dem", rustgis_map::raster::RasterLayer::from_path(r, "dem.tif"));
        s
    }

    fn value(s: &Session, layer: &str, col: usize, row: usize) -> f32 {
        let l = s.map().layer_by_name(layer).unwrap();
        l.raster.as_ref().unwrap().data.as_ref().unwrap().bands[0].data[row * 20 + col]
    }

    #[test]
    fn paint_sets_a_class_and_erase_makes_no_data() {
        let mut s = session(vec![1.0; 400], "Byte");
        let r = s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 2, "value": 7})).unwrap();
        assert!(r["pixels"].as_u64().unwrap() >= 9, "{r}");
        assert_eq!(value(&s, "dem", 10, 10), 7.0);
        assert_eq!(value(&s, "dem", 2, 2), 1.0, "far from the brush");
        s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 1, "tool": "erase"})).unwrap();
        assert_eq!(value(&s, "dem", 10, 10), -9999.0);
        // A line drags the brush along it.
        s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0025, 0.0175], [0.0175, 0.0175]], "radiusPixels": 1, "value": 3}))
            .unwrap();
        assert_eq!(value(&s, "dem", 9, 2), 3.0);
        assert!(s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.5, 0.5]], "radiusPixels": 1, "value": 3})).is_err());
        assert!(
            s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.01, 0.01]], "radiusPixels": 1})).is_err(),
            "paint needs a value"
        );
    }

    #[test]
    fn blur_smooths_a_spike_and_sharpen_raises_it_in_a_copy() {
        let mut v = vec![100.0f32; 400];
        v[10 * 20 + 10] = 200.0;
        let mut s = session(v, "Float32");
        let r = s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 4, "tool": "blur", "strength": 1, "into": "dem edited"})).unwrap();
        assert_eq!(r["created"], json!(true));
        assert!(value(&s, "dem edited", 10, 10) < 190.0, "smoothed: {}", value(&s, "dem edited", 10, 10));
        assert_eq!(value(&s, "dem", 10, 10), 200.0, "the original stays");
        let r = s
            .run(
                "raster.paint",
                &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 4, "tool": "sharpen", "into": "dem edited"}),
            )
            .unwrap();
        assert_eq!(r["created"], json!(false));
        let mut s = session(
            {
                let mut v = vec![100.0f32; 400];
                v[10 * 20 + 10] = 120.0;
                v
            },
            "Byte",
        );
        s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 4, "tool": "sharpen", "strength": 1}))
            .unwrap();
        let peak = value(&s, "dem", 10, 10);
        assert!(peak > 120.0 && peak <= 255.0 && peak.fract() == 0.0, "{peak}");
        // Measured on the ground: 0.001 degrees is about 111 m here.
        let r = s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radius": 250, "value": 9})).unwrap();
        assert!(r["pixels"].as_u64().unwrap() >= 9, "{r}");
    }

    #[test]
    fn heal_clone_patch_and_fill_voids() {
        // A slope, east-west, with a pit in it.
        let mut v: Vec<f32> = (0..400).map(|i| (i % 20) as f32 * 10.0).collect();
        v[10 * 20 + 10] = -500.0;
        let mut s = session(v.clone(), "Float32");
        s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 2, "tool": "heal", "hardness": 1}))
            .unwrap();
        let healed = value(&s, "dem", 10, 10);
        assert!((healed - 100.0).abs() < 20.0, "healed to the slope: {healed}");
        // Clone: the pixel 5 columns west copied here.
        let mut s = session(v.clone(), "Float32");
        let r = s
            .run(
                "raster.paint",
                &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 1, "tool": "clone", "source": [0.0055, 0.0095], "hardness": 1}),
            )
            .unwrap();
        assert!(r["pixels"].as_u64().unwrap() > 0, "{r}");
        assert_eq!(value(&s, "dem", 10, 10), 50.0);
        assert!(s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 1, "tool": "clone"})).is_err());
        // Patch: a square healed, then one copied from another layer at the same place.
        let mut s = session(v.clone(), "Float32");
        let square = json!([[0.008, 0.008], [0.013, 0.008], [0.013, 0.012], [0.008, 0.012]]);
        s.run("raster.patch", &json!({"layer": "dem", "polygon": square, "method": "heal"})).unwrap();
        assert!((value(&s, "dem", 10, 10) - 100.0).abs() < 20.0);
        let gt = GeoTransform { origin_x: 0.0, origin_y: 0.02, pixel_width: 0.001, pixel_height: -0.001 };
        let other = Raster::new("later", 20, 20, vec![vec![7.0; 400]], gt, Crs::LonLat, None, ColorHint::Gray, "Float32").unwrap();
        s.map_mut().add_raster("later", rustgis_map::raster::RasterLayer::from_path(other, "later.tif"));
        s.run("raster.patch", &json!({"layer": "dem", "polygon": square, "from": "later"})).unwrap();
        assert_eq!(value(&s, "dem", 10, 10), 7.0);
        assert_eq!(value(&s, "dem", 2, 2), 20.0, "outside the polygon");
        // Fill Voids and Spikes: a hole inside filled, the pit taken out, into a new layer.
        let mut w = v.clone();
        w[5 * 20 + 5] = -9999.0;
        w[5 * 20 + 6] = -9999.0;
        let mut s = session(w, "Float32");
        let r = s.run("raster.fillVoids", &json!({"layer": "dem", "spikes": 50})).unwrap();
        assert_eq!(r["filled"], json!(2), "{r}");
        assert_eq!(r["spikes"], json!(1), "{r}");
        assert!((value(&s, "dem_filled", 5, 5) - 50.0).abs() < 15.0);
        assert!((value(&s, "dem_filled", 10, 10) - 100.0).abs() < 1.0);
        assert_eq!(value(&s, "dem", 5, 5), -9999.0, "the original stays");
        assert!(s.run("raster.fillVoids", &json!({"layer": "dem", "voids": false})).is_err());
    }

    #[test]
    fn retouch_and_the_look_brushes() {
        let v: Vec<f32> = (0..400).map(|i| (i % 20) as f32 * 10.0 + if i % 3 == 0 { 3.0 } else { 0.0 }).collect();
        let mut s = session(v, "Float32");
        let r = s.run("raster.retouch", &json!({"layer": "dem", "method": "smoothDem", "size": 5})).unwrap();
        assert_eq!(r["method"], json!("smoothDem"), "{r}");
        assert!(s.map().layer_by_name("dem_smoothed").is_some());
        s.run("raster.retouch", &json!({"layer": "dem", "method": "sharpen"})).unwrap();
        let r = s.run("raster.retouch", &json!({"layer": "dem", "method": "dehaze", "percentile": 0})).unwrap();
        assert_eq!(r["darkValues"][0]["dark"], json!(0.0), "{r}");
        assert!(s.run("raster.retouch", &json!({"layer": "dem", "method": "magic"})).is_err());
        // Dodge lightens towards the band's top; burn darkens towards its bottom.
        let before = value(&s, "dem", 10, 10);
        s.run(
            "raster.paint",
            &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 2, "tool": "dodge", "strength": 1, "hardness": 1}),
        )
        .unwrap();
        assert!(value(&s, "dem", 10, 10) > before);
        s.run(
            "raster.paint",
            &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 2, "tool": "burn", "strength": 1, "hardness": 1}),
        )
        .unwrap();
        // The sponge needs red, green and blue.
        assert!(
            s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 2, "tool": "sponge"})).is_err()
        );
        let mut s = Session::new(crate::Project::default());
        let gt = GeoTransform { origin_x: 0.0, origin_y: 0.02, pixel_width: 0.001, pixel_height: -0.001 };
        let rgb = Raster::new(
            "rgb",
            20,
            20,
            vec![vec![200.0; 400], vec![100.0; 400], vec![50.0; 400]],
            gt,
            Crs::LonLat,
            None,
            ColorHint::Rgb { alpha: false },
            "Byte",
        )
        .unwrap();
        s.map_mut().add_raster("rgb", rustgis_map::raster::RasterLayer::from_path(rgb, "rgb.tif"));
        s.run(
            "raster.paint",
            &json!({"layer": "rgb", "stroke": [[0.0105, 0.0095]], "radiusPixels": 2, "tool": "sponge", "strength": 1, "hardness": 1}),
        )
        .unwrap();
        let l = s.map().layer_by_name("rgb").unwrap();
        let red = l.raster.as_ref().unwrap().data.as_ref().unwrap().bands[0].data[10 * 20 + 10];
        assert!(red < 200.0 && red > 116.0, "less colour: {red}");
    }

    #[test]
    fn content_aware_patch_and_raise() {
        let v: Vec<f32> = (0..400).map(|i| (i % 20) as f32 * 10.3 + if (i / 20) % 2 == 0 { 0.0 } else { 4.1 }).collect();
        let mut s = session(v, "Float32");
        let square = json!([[0.0101, 0.0091], [0.0109, 0.0091], [0.0109, 0.0099], [0.0101, 0.0099]]);
        // A spike there first, for the fill to take out.
        s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0105, 0.0095]], "radiusPixels": 0.5, "value": 999})).unwrap();
        assert_eq!(value(&s, "dem", 10, 10), 999.0);
        let r = s.run("raster.patch", &json!({"layer": "dem", "polygon": square, "method": "content"})).unwrap();
        assert!(r["pixels"].as_u64().unwrap() > 0, "{r}");
        assert!((value(&s, "dem", 10, 10) - 100.0).abs() < 25.0, "{}", value(&s, "dem", 10, 10));
        assert!(s.run("raster.patch", &json!({"layer": "dem", "polygon": square, "method": "magic"})).is_err());
        // Raise by 5 under the brush.
        let before = value(&s, "dem", 3, 3);
        s.run("raster.paint", &json!({"layer": "dem", "stroke": [[0.0035, 0.0165]], "radiusPixels": 1, "value": 5, "add": true})).unwrap();
        assert_eq!(value(&s, "dem", 3, 3), before + 5.0);
    }
}
