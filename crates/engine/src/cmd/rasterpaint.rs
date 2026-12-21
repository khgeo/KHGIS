//! Raster Paint: a brush stroke on a raster layer, as an image editor's brushes. Paint sets the
//! pixels under the brush to a value (a land-cover class, an elevation), Erase makes them
//! no-data, Blur smooths them (a DEM's noise) and Sharpen brings their detail out (a Sentinel-2
//! scene). Each stroke is one command and so one undo step. With `into`, the first stroke copies
//! the layer to a new one and paints there, leaving the original as it was.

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
            .params(r#"{"layer": raster layer, "stroke": [[lon, lat], ...] (the brush's path; one point for a dab), "tool"?: "paint" (default)|"erase"|"blur"|"sharpen", "radius"?: metres on the ground, "radiusPixels"?: the raster's pixels (in place of radius), "value"?: n (paint: the value set), "band"?: n from 1 (only this band; default all), "strength"?: 0..1 (default 1 for paint, 0.5 for blur and sharpen), "hardness"?: 0..1 (how much of the brush is at full strength before it fades to its edge; default 1 for paint and erase, 0.3 for blur and sharpen), "into"?: a layer name (copied from layer on the first stroke and painted there; the original stays as it was)} → {"layer": the layer painted, "pixels": n changed, "created": whether into was made}"#),
    ]
}

fn paint_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), ps(p, "layer"))
}

/// The most points a stroke keeps, and the largest window of pixels a stroke may touch.
const MOST_POINTS: usize = 20_000;
const MOST_PIXELS: u64 = 25_000_000;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Paint,
    Erase,
    Blur,
    Sharpen,
}

fn paint(s: &mut Session, p: &Value) -> CmdResult {
    let layer = ps(p, "layer").ok_or("layer is required")?.to_string();
    let tool = match ps(p, "tool").unwrap_or("paint") {
        "paint" => Tool::Paint,
        "erase" => Tool::Erase,
        "blur" => Tool::Blur,
        "sharpen" => Tool::Sharpen,
        o => return Err(format!("unknown tool '{o}': paint, erase, blur or sharpen")),
    };
    let stroke: Vec<Coord> = p
        .get("stroke")
        .and_then(Value::as_array)
        .ok_or("stroke is required: [[lon, lat], ...]")?
        .iter()
        .take(MOST_POINTS)
        .map(|v| {
            let a = v.as_array().ok_or("each stroke point is [lon, lat]")?;
            let x = a.first().and_then(Value::as_f64).ok_or("each stroke point is [lon, lat]")?;
            let y = a.get(1).and_then(Value::as_f64).ok_or("each stroke point is [lon, lat]")?;
            if !x.is_finite() || !y.is_finite() {
                return Err("each stroke point is [lon, lat]".to_string());
            }
            Ok(Coord::new(x, y))
        })
        .collect::<Result<_, String>>()?;
    if stroke.is_empty() {
        return Err("the stroke has no points".into());
    }
    let soft = matches!(tool, Tool::Blur | Tool::Sharpen);
    let strength = f(p, "strength").unwrap_or(if soft { 0.5 } else { 1.0 }).clamp(0.0, 1.0);
    let hardness = f(p, "hardness").unwrap_or(if soft { 0.3 } else { 1.0 }).clamp(0.0, 1.0);
    let value = f(p, "value");
    if tool == Tool::Paint && value.is_none_or(|v| !v.is_finite()) {
        return Err("value is required to paint (the value the brush sets)".into());
    }

    // Where it paints: into a copy (made on the first stroke), else the layer itself.
    let into = ps(p, "into").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let into = match into {
        Some(n) => Some(super::within("into", "the copy's name", &n, 200)?),
        None => None,
    };
    let exists = |s: &Session, n: &str| s.map().layer_by_name(n).is_some_and(|l| l.raster.is_some());
    let (target, create) = match &into {
        Some(n) if exists(s, n) => (n.clone(), false),
        Some(n) => (n.clone(), true),
        None => (layer.clone(), false),
    };
    let r = super::imagery::raster_named(s, if create { &layer } else { &target })?;
    r.require_coordinates()?;
    if r.overview.is_some() && !create {
        return Err(format!(
            "{} is read at a reduced resolution ({} × {} of the file); paint a copy of it (into) to keep the edit",
            r.name, r.width, r.height
        ));
    }
    let only = match p.get("band") {
        None => None,
        Some(_) => Some(
            uint(p, "band")
                .filter(|b| *b >= 1 && *b <= r.band_count() as u64)
                .ok_or_else(|| format!("{} has bands 1 to {}", r.name, r.band_count()))? as usize
                - 1,
        ),
    };

    // The stroke on the raster's grid, and the brush's radius in its pixels.
    let tr = r.transformer();
    let pts: Vec<(f64, f64)> = stroke.iter().filter_map(|c| tr.from_lonlat(*c).map(|w| r.transform.to_pixel(w))).collect();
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

    // The window the brush covers, and blur's reach past it.
    let reach = if soft { (radius * 0.25).round().clamp(1.0, 12.0) as i64 } else { 0 };
    let (mut c0, mut r0, mut c1, mut r1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in &pts {
        (c0, r0, c1, r1) = (c0.min(x - radius), r0.min(y - radius), c1.max(x + radius), r1.max(y + radius));
    }
    let (w, h) = (i64::from(r.width), i64::from(r.height));
    let cols = (c0.floor() as i64).max(0)..(c1.ceil() as i64 + 1).min(w);
    let rows = (r0.floor() as i64).max(0)..(r1.ceil() as i64 + 1).min(h);
    if cols.is_empty() || rows.is_empty() {
        return Err("the stroke is outside the raster".into());
    }
    let window = (cols.end - cols.start) as u64 * (rows.end - rows.start) as u64;
    if window > MOST_PIXELS {
        return Err("the brush covers too many pixels at once; make it smaller or zoom in".into());
    }

    let path = densified(&pts, (radius / 3.0).max(0.5));
    // Each dab visits the square round it: a long stroke with a wide brush is refused, not slow.
    if path.len() as f64 * (2.0 * radius + 1.0).powi(2) > 4.0e8 {
        return Err("the stroke is too long for a brush this wide; paint in shorter strokes".into());
    }
    // Each pixel's share of the brush: 1 in its core, fading to 0 at its edge.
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

    let nodata = r.nodata.map(|v| v as f32);
    let is_data = |v: f32| v.is_finite() && nodata.is_none_or(|n| v != n);
    let (lo, hi, whole) = type_range(&r.data_type);
    let mut bands = super::imagery::copied(&r)?;
    let mut changed = 0usize;
    let erase_to = nodata.unwrap_or(NODATA);
    for (bi, band) in bands.iter_mut().enumerate() {
        if only.is_some_and(|o| o != bi) {
            continue;
        }
        let blurred = if soft { Some(blur(band, r.width as usize, &cols, &rows, reach, &is_data)) } else { None };
        for row in rows.clone() {
            for col in cols.clone() {
                let wi = (row - rows.start) as usize * ww + (col - cols.start) as usize;
                let share = weight.get(wi).copied().unwrap_or(0.0);
                if share <= 0.0 {
                    continue;
                }
                let Some(v) = band.get_mut((row * w + col) as usize) else { continue };
                let k = share * strength as f32;
                let new = match tool {
                    Tool::Erase if share >= 0.5 => erase_to,
                    Tool::Erase => continue,
                    Tool::Paint => {
                        let to = value.unwrap_or(0.0) as f32;
                        if !is_data(*v) || k >= 0.999 { to } else { *v + k * (to - *v) }
                    }
                    Tool::Blur | Tool::Sharpen => {
                        if !is_data(*v) {
                            continue;
                        }
                        let b = blurred.as_ref().and_then(|b| b.get(wi)).copied().unwrap_or(*v);
                        if tool == Tool::Blur { *v + k * (b - *v) } else { *v + k * 1.5 * (*v - b) }
                    }
                };
                let new = if tool == Tool::Erase { new } else { fit(new, lo, hi, whole) };
                if new != *v && !(new.is_nan() && v.is_nan()) {
                    *v = new;
                    changed += 1;
                }
            }
        }
    }
    if changed == 0 && !create {
        return Ok(json!({"layer": target, "pixels": 0, "created": false}));
    }
    let nodata_out = if tool == Tool::Erase && r.nodata.is_none() { Some(f64::from(NODATA)) } else { r.nodata };
    let name = if create { target.clone() } else { r.name.clone() };
    let mut out = Raster::new(name, r.width, r.height, bands, r.transform, r.crs, nodata_out, r.color.clone(), r.data_type.clone())
        .map_err(|e| e.to_string())?;
    out.bands.iter_mut().zip(&r.bands).for_each(|(o, i)| {
        o.name = i.name.clone();
        o.wavelength = i.wavelength;
        o.classes = i.classes.clone();
    });
    out.keep_rounded_mark(&r);
    if create {
        let style = s.map().layer_by_name(&layer).and_then(|l| l.raster.as_ref()).map(|l| l.style.clone());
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
}
