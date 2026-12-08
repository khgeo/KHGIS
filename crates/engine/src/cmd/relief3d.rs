//! 3D Relief (`map.relief3d`): a land cover map (or any raster or map) draped over a DEM as a
//! lit block cut to an area, like a printed 3D land cover poster, in one step: the DEM's light
//! drawn as neutral grey shaded relief (flat ground mid grey, shade darker, sunlit slopes lighter,
//! with cast shadows and the sky's light) and laid over the map with Overlay, so the map keeps
//! its colours on flat ground, darkens in shade and brightens on sunlit slopes; the terrain
//! raised and exaggerated to suit the area; thin dark walls; the paper behind it plain; the
//! other layers that would draw over the map hidden; and the view tilted onto it.

use serde_json::{Value, json};

use super::{f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// How tall the relief stands against the area's width once exaggerated, when no exaggeration is
/// given: about the share the sample 3D land cover posters show.
const RELIEF_SHARE: f64 = 0.08;

pub fn commands() -> Vec<C> {
    vec![C::new("map.relief3d", "3D Relief", "View › Scene", relief3d).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r##"{"dem"?: a DEM raster layer (heights in metres; default: the raster layer named like a DEM, SRTM, elevation or height), "layer"?: the raster layer to drape (default: the selected raster layer when it isn't the DEM, else the topmost other shown raster), "area"?: a polygon layer the block is cut to (default: the DEM's whole extent, a box), "exaggeration"?: 1..20 (default: the relief made about 8% of the area's width, at most 8), "walls"?: "#RRGGBB" (default #8C7B66, a soft soil brown), "depth"?: metres of wall below the lowest ground (default an eighth of the relief, at least 20), "shade"?: 0..1 (how dark the slopes turned from the sun are, default 0.6), "shadows"?: bool (shadows cast by the hills, default true), "strength"?: 0..1 (how strongly the light and shade show on the map: lower is softer and greyer, default 1), "paper"?: "#RRGGBB" | false (the plain background round the block, a blank basemap of that colour with any web tile basemap kept; default #F4F2EE; false leaves the basemap), "hideOthers"?: bool (hide the other shown layers, which would draw over the map, default true), "pitch"?: 20..80 degrees (default 50), "bearing"?: degrees (default 0, north up), "hideArea"?: bool (hide the area's own polygon layer, default true)}"##,
    ),
    C::new("map.relief3dShade", "3D Relief Shading", "View › Scene", relief_shade).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r##"{"layer"?: the 3D relief's lit DEM layer (default: the topmost one, drawn as neutral shaded relief), "walls"?: "#RRGGBB" (the block's walls), "shade"?: 0..1 (how dark the slopes turned from the sun are), "shadows"?: bool (shadows cast by the hills), "strength"?: 0..1 (how strongly the light and shade show on the map: lower is softer and greyer)} → the shading now: shade, shadows, strength, walls"##,
    )]
}

fn is_dem_name(n: &str) -> bool {
    let n = n.to_lowercase();
    ["dem", "srtm", "elev", "height", "dtm", "dsm", "alos", "copernicus glo", "relief", "terrain"].iter().any(|k| n.contains(k))
}

/// Whether a raster layer is drawn as classes (land cover: unique values or its own colour map),
/// not as a surface of heights.
fn classed(s: &Session, id: u32) -> bool {
    s.map().layer(id).and_then(|l| l.raster.as_ref()).is_some_and(|r| {
        matches!(r.style.renderer, rustgis_map::raster::RasterRenderer::UniqueValues { .. } | rustgis_map::raster::RasterRenderer::Colormap)
    })
}

fn raster_layer(s: &Session, name: &str) -> Result<u32, String> {
    let l = s.map().layer_by_name(name).ok_or_else(|| format!("no layer '{name}'"))?;
    if l.raster.is_none() {
        return Err(format!("'{name}' isn't a raster layer"));
    }
    Ok(l.id)
}

/// The DEM's height range (2nd to 98th percentile, metres) over `e` (longitude/latitude),
/// sampled on a 96 × 96 grid; `None` when nothing of it lies there.
fn relief_range(r: &rustgis_data::raster::Raster, e: &rustgis_geom::Extent) -> Option<f64> {
    const N: usize = 96;
    let mut v = Vec::with_capacity(N * N);
    for j in 0..N {
        for i in 0..N {
            let lon = e.min_x + (i as f64 + 0.5) / N as f64 * (e.max_x - e.min_x);
            let lat = e.min_y + (j as f64 + 0.5) / N as f64 * (e.max_y - e.min_y);
            let m = rustgis_geom::lonlat_to_merc(rustgis_geom::Coord { x: lon, y: lat });
            let Some(n) = r.transformer().from_merc(m) else { continue };
            let (px, py) = r.transform.to_pixel(n);
            if px < 0.0 || py < 0.0 || px >= f64::from(r.width) || py >= f64::from(r.height) {
                continue;
            }
            if let Some(h) =
                r.value(0, px as i64, py as i64).map(f64::from).filter(|h| h.is_finite() && Some(*h) != r.nodata && *h > -500.0)
            {
                v.push(h);
            }
        }
    }
    if v.len() < 16 {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    Some(at(0.98) - at(0.02))
}

/// Most cells across a DEM cut for 3D Relief: finer than a screen shows a province, few enough
/// to light and raise at once.
const CUT_SIDE: u32 = 3000;

/// Most cells in a DEM cut for 3D Relief: on the desktop a [`CUT_SIDE`] square; in the browser
/// as many as it works cast shadows and the sky's light out for, so they are drawn there too.
fn cut_cells() -> u64 {
    if cfg!(target_arch = "wasm32") { rustgis_map::shadow::MAX_BROWSER_CELLS as u64 } else { u64::from(CUT_SIDE) * u64::from(CUT_SIDE) }
}

/// `r` cut to `e` (longitude/latitude) with a 3% margin, at most [`CUT_SIDE`] cells across (each
/// cell then the mean of the cells it covers, sampled), when that's much smaller than `r`;
/// `None` when `r` is near that already, or doesn't reach `e`.
fn cut_to(r: &rustgis_data::raster::Raster, e: &rustgis_geom::Extent) -> Option<rustgis_data::raster::Raster> {
    let (mx, my) = ((e.max_x - e.min_x) * 0.03, (e.max_y - e.min_y) * 0.03);
    // The area's box in the DEM's cells, from points round its edge (a projected DEM's cells
    // aren't square to longitude/latitude).
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for k in 0..=32 {
        let t = f64::from(k) / 32.0;
        let (lx, ly) = (e.min_x - mx + t * (e.max_x - e.min_x + 2.0 * mx), e.min_y - my + t * (e.max_y - e.min_y + 2.0 * my));
        for (x, y) in [(lx, e.min_y - my), (lx, e.max_y + my), (e.min_x - mx, ly), (e.max_x + mx, ly)] {
            let n = r.transformer().from_lonlat(rustgis_geom::Coord { x, y })?;
            let (px, py) = r.transform.to_pixel(n);
            x0 = x0.min(px.floor() as i64);
            y0 = y0.min(py.floor() as i64);
            x1 = x1.max(px.ceil() as i64);
            y1 = y1.max(py.ceil() as i64);
        }
    }
    let (w, h) = (i64::from(r.width), i64::from(r.height));
    let (x0, y0, x1, y1) = (x0.clamp(0, w), y0.clamp(0, h), x1.clamp(0, w), y1.clamp(0, h));
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw < 2 || ch < 2 {
        return None;
    }
    // At most CUT_SIDE across and cut_cells() in all.
    let by_side = (cw.max(ch) as f64 / f64::from(CUT_SIDE)).ceil();
    let by_cells = ((cw * ch) as f64 / cut_cells() as f64).sqrt().ceil();
    let step = by_side.max(by_cells).max(1.0) as i64;
    // Near the whole DEM already, at a size the screen can use: kept as it is.
    if step == 1 && cw * ch * 10 >= w * h * 7 {
        return None;
    }
    let (ow, oh) = ((cw + step - 1) / step, (ch + step - 1) / step);
    let nodata = r.nodata.unwrap_or(-32768.0);
    // Up to 3 × 3 samples a cell: the mean of a block of up to hundreds of cells without reading
    // each (a country's DEM for a province).
    let k = step.min(3);
    let mut out = Vec::with_capacity((ow * oh) as usize);
    for j in 0..oh {
        for i in 0..ow {
            let (mut sum, mut n) = (0.0_f64, 0_u32);
            for b in 0..k {
                for a in 0..k {
                    let px = x0 + i * step + (a * step + step / 2) / k;
                    let py = y0 + j * step + (b * step + step / 2) / k;
                    if let Some(v) = r.value(0, px.min(x1 - 1), py.min(y1 - 1)) {
                        sum += f64::from(v);
                        n += 1;
                    }
                }
            }
            out.push(if n == 0 { nodata as f32 } else { (sum / f64::from(n)) as f32 });
        }
    }
    let t = &r.transform;
    let transform = rustgis_data::raster::GeoTransform {
        origin_x: t.origin_x + x0 as f64 * t.pixel_width,
        origin_y: t.origin_y + y0 as f64 * t.pixel_height,
        pixel_width: t.pixel_width * step as f64,
        pixel_height: t.pixel_height * step as f64,
    };
    rustgis_data::raster::Raster::new(
        format!("{} (3D relief)", r.name),
        u32::try_from(ow).ok()?,
        u32::try_from(oh).ok()?,
        vec![out],
        transform,
        r.crs,
        Some(nodata),
        r.color.clone(),
        "Float32",
    )
    .ok()
}

/// The exaggeration that makes relief `range` metres tall about [`RELIEF_SHARE`] of an area
/// `width` metres wide, to the half, from 1 to 20.
pub(crate) fn auto_exaggeration(width: f64, range: f64) -> f64 {
    if !(width > 0.0 && range.is_finite()) {
        return 2.0;
    }
    ((RELIEF_SHARE * width / range.max(1.0)) * 2.0).round() / 2.0
}

fn relief3d(s: &mut Session, p: &Value) -> CmdResult {
    let names: Vec<(u32, String, bool, bool)> =
        s.map().layers.iter().map(|l| (l.id, l.name.clone(), l.raster.is_some(), l.visible)).collect();
    let dem = match ps(p, "dem") {
        Some(n) => raster_layer(s, n)?,
        None => names
            .iter()
            .find(|(id, n, r, _)| *r && is_dem_name(n) && !classed(s, *id))
            .map(|(id, ..)| *id)
            .ok_or("give dem: a raster layer of heights in metres (no layer is named like a DEM)")?,
    };
    let drape = match ps(p, "layer") {
        Some(n) => {
            let id = raster_layer(s, n)?;
            if id == dem {
                return Err("the layer to drape is the DEM itself: give another layer".into());
            }
            Some(id)
        }
        // A land cover map (classes) first: it's what 3D Relief is for.
        None => names
            .iter()
            .find(|(id, _, r, v)| *id != dem && *r && *v && classed(s, *id))
            .map(|(id, ..)| *id)
            .or(s.active_layer)
            .filter(|a| *a != dem && names.iter().any(|(id, _, r, _)| id == a && *r))
            .or_else(|| names.iter().find(|(id, n, r, v)| *id != dem && *r && *v && !is_dem_name(n)).map(|(id, ..)| *id)),
    };
    // Given the other way round (the land cover as the DEM, the DEM as the map): swapped, and
    // said, rather than the classes lit as heights.
    let (dem, drape) = match drape {
        Some(d) if classed(s, dem) && !classed(s, d) => {
            let name = |id: u32| s.map().layer(id).map(|l| l.name.clone()).unwrap_or_default();
            s.notify(
                format!(
                    "3D Relief: '{}' is a map of classes, so it took '{}' as the DEM and draped '{}' over it.",
                    name(dem),
                    name(d),
                    name(dem)
                ),
                false,
            );
            (d, Some(dem))
        }
        _ if classed(s, dem) => {
            let n = s.map().layer(dem).map(|l| l.name.clone()).unwrap_or_default();
            return Err(format!("'{n}' is a map of classes (land cover), not heights: give dem, a DEM"));
        }
        other => (dem, other),
    };
    let area = match ps(p, "area") {
        Some(n) => {
            let l = s.map().layer_by_name(n).ok_or_else(|| format!("no layer '{n}'"))?;
            if l.raster.is_some() {
                return Err(format!("'{n}' is a raster: the area is a polygon layer"));
            }
            Some((l.id, l.name.clone(), l.extent()))
        }
        None => None,
    };
    let dem_layer = s.map().layer(dem).ok_or("no DEM")?;
    let mut dem_name = dem_layer.name.clone();
    let mut data = dem_layer
        .raster
        .as_ref()
        .and_then(|r| r.data.clone())
        .ok_or_else(|| format!("'{dem_name}' isn't read yet: try again in a moment"))?;
    // The area, else the draped map's extent (a land cover map of a province over a country's
    // DEM), else the DEM's.
    let drape_ext = drape.and_then(|d| s.map().layer(d)).map(|l| l.extent()).filter(|e| !e.is_empty());
    let ext = area.as_ref().map(|a| a.2).or(drape_ext).unwrap_or_else(|| data.extent());
    if ext.is_empty() {
        return Err("the area has no extent".into());
    }
    // A DEM much larger than the area (a country's for a province), or finer than the screen can
    // show, is lit and raised from a copy cut to the area: the light, the shadows and the 3D mesh
    // then work on a few million cells, not hundreds of millions.
    if let Some(cut) = cut_to(&data, &ext) {
        let name = format!("{dem_name} (3D relief)");
        if s.map().layer_by_name(&name).is_some() {
            s.run("layer.remove", &json!({"layer": name}))?;
        }
        let (cells, step) = (u64::from(cut.width) * u64::from(cut.height), cut.transform.pixel_width / data.transform.pixel_width);
        let tif = rustgis_data::raster::geotiff::write_all(&cut).map_err(|e| e.to_string())?;
        let file: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
        let layer = rustgis_map::raster::RasterLayer::from_written(cut, format!("{file}.tif"), tif);
        super::raster::add_raster_after(s, &name, layer, Some(false))?;
        s.run("layer.visibility", &json!({"layer": dem_name, "visible": false}))?;
        s.notify(
            format!(
                "3D Relief used {name}: {dem_name} cut to the area ({cells} cells{}), the whole DEM hidden.",
                if step > 1.01 { format!(", every {:.0} cells averaged into one", step.round()) } else { String::new() }
            ),
            false,
        );
        let l = s.map().layer_by_name(&name).ok_or("the cut DEM didn't land")?;
        data = l.raster.as_ref().and_then(|r| r.data.clone()).ok_or("the cut DEM didn't land")?;
        dem_name = name;
    }
    let dem = s.map().layer_by_name(&dem_name).map_or(dem, |l| l.id);

    let lat = ((ext.min_y + ext.max_y) / 2.0).to_radians().cos();
    let width = (ext.max_x - ext.min_x).max(ext.max_y - ext.min_y) * 111_320.0 * lat.max(0.1);
    let range = relief_range(&data, &ext);
    let exaggeration = match f(p, "exaggeration") {
        Some(e) if (1.0..=20.0).contains(&e) => e,
        Some(_) => return Err("exaggeration is from 1 to 20".into()),
        None => range.map_or(3.0, |r| auto_exaggeration(width, r).clamp(1.0, 8.0)),
    };
    let shade = f(p, "shade").unwrap_or(0.6).clamp(0.0, 1.0);
    let shadows = p.get("shadows").and_then(Value::as_bool).unwrap_or(true);
    let strength = f(p, "strength").unwrap_or(1.0).clamp(0.0, 1.0);
    let walls = ps(p, "walls").unwrap_or(WALLS);
    let depth = match f(p, "depth") {
        Some(d) if d > 0.0 => d.min(10_000.0),
        Some(_) => return Err("depth is metres, more than 0".into()),
        None => (range.unwrap_or(100.0) / 8.0).max(20.0),
    };
    let pitch = f(p, "pitch").unwrap_or(50.0).clamp(20.0, 80.0);
    let bearing = f(p, "bearing").unwrap_or(0.0);

    // The DEM's light on mid grey, laid over what's below it with Overlay: flat ground keeps the
    // land cover's own colours, the shade darkens them and sunlit slopes brighten them, as a
    // printed 3D land cover map's are.
    s.run(
        "raster.symbology",
        &json!({"layer": dem_name, "type": "shadedRelief", "grey": true, "neutral": true,
                "zFactor": exaggeration.clamp(3.0, 5.0), "terrain": 0.2, "ambient": 1.0 - shade,
                "shadow": if shadows { shade } else { 0.0 }, "shadowSoftness": 3, "sky": 0.6, "fill": 0.2,
                "flats": {"amount": 1, "size": 6}}),
    )?;
    s.run("layer.blend", &json!({"layer": dem_name, "mode": "overlay"}))?;
    s.run("layer.transparency", &json!({"layer": dem_name, "value": ((1.0 - strength) * 100.0).round()}))?;
    s.run("layer.visibility", &json!({"layer": dem_name, "visible": true}))?;
    let drape_name = drape.and_then(|d| s.map().layer(d).map(|l| l.name.clone()));
    if let Some(d) = drape {
        // Just above the draped layer, so nothing between them is lit and nothing above is.
        let m = s.map();
        if let (Some(i), Some(j)) = (m.layer_index(dem), m.layer_index(d))
            && m.group_of(dem).map(|g| g.id) == m.group_of(d).map(|g| g.id)
        {
            let to = if i < j { j - 1 } else { j };
            s.run("layer.move", &json!({"layer": dem_name, "to": to}))?;
        }
        s.run("layer.visibility", &json!({"layer": drape_name, "visible": true}))?;
    }
    // The other shown layers would draw over the map on the block (rivers, places, boundaries):
    // hidden, and said, so the poster shows the map alone; Undo or the Layers pane shows them.
    let mut hidden = Vec::new();
    if p.get("hideOthers").and_then(Value::as_bool).unwrap_or(true) {
        let keep = [Some(dem), drape];
        let others: Vec<String> = s
            .map()
            .layers
            .iter()
            .filter(|l| l.visible && !keep.contains(&Some(l.id)) && area.as_ref().is_none_or(|a| a.0 != l.id))
            .map(|l| l.name.clone())
            .collect();
        for n in others {
            s.run("layer.visibility", &json!({"layer": n, "visible": false}))?;
            hidden.push(n);
        }
    }
    let block = match &area {
        Some((_, n, _)) => json!({"shape": {"layer": n}, "walls": walls, "depth": depth}),
        None => json!({"walls": walls, "depth": depth}),
    };
    s.run("map.terrain", &json!({"layer": dem_name, "exaggeration": exaggeration, "block": block}))?;
    let hide = p.get("hideArea").and_then(Value::as_bool).unwrap_or(true);
    if let (Some((_, n, _)), true) = (&area, hide) {
        s.run("layer.visibility", &json!({"layer": n, "visible": false}))?;
    }
    match p.get("paper") {
        Some(Value::Bool(false)) => {}
        v => {
            let color = v.and_then(Value::as_str).unwrap_or("#F4F2EE");
            s.run("map.basemap", &json!({"name": "blank", "color": color, "keepTiles": true}))?;
        }
    }
    if !hidden.is_empty() {
        s.notify(
            format!(
                "3D Relief hid {} other layer{} drawn over the map ({}): show them in the Layers pane.",
                hidden.len(),
                if hidden.len() == 1 { "" } else { "s" },
                hidden.iter().take(5).cloned().collect::<Vec<_>>().join(", ") + if hidden.len() > 5 { ", …" } else { "" }
            ),
            false,
        );
    }
    // Framed on the area a little closer than its whole box (tilted, the far side shrinks), then
    // tilted and turned: the camera keeps its centre.
    let (cx, cy) = ((ext.min_x + ext.max_x) / 2.0, (ext.min_y + ext.max_y) / 2.0);
    let k = 0.42;
    let near = rustgis_geom::Extent::new(
        cx - (ext.max_x - ext.min_x) * k,
        cy - (ext.max_y - ext.min_y) * k,
        cx + (ext.max_x - ext.min_x) * k,
        cy + (ext.max_y - ext.min_y) * k,
    );
    s.zoom_to(&near);
    s.run("map.setPitch", &json!({"pitch": pitch}))?;
    s.run("map.setBearing", &json!({"bearing": bearing}))?;
    Ok(json!({"dem": dem_name, "exaggeration": exaggeration, "area": area.map(|a| a.1), "hidden": hidden}))
}

/// The block's walls when none is given: a soft soil brown, light enough not to read as a black
/// band under the map.
const WALLS: &str = "#8C7B66";

/// Whether a layer is a 3D relief's lit DEM: drawn as neutral shaded relief.
pub fn is_relief(l: &rustgis_map::Layer) -> bool {
    l.raster.as_ref().is_some_and(|r| matches!(r.style.renderer, rustgis_map::raster::RasterRenderer::ShadedRelief { neutral: true, .. }))
}

/// A 3D relief's shading, changed without cutting and lighting it again: how dark the shade is,
/// whether the hills cast shadows, and how strongly it shows (its transparency over the map).
fn relief_shade(s: &mut Session, p: &Value) -> CmdResult {
    // The walls first: they belong to the 3D view's block, not to a layer.
    if let Some(w) = ps(p, "walls") {
        let c = rustgis_map::Rgba::from_hex(w).ok_or_else(|| format!("walls is a colour like #8C7B66, not '{w}'"))?;
        let block = s
            .map_mut()
            .view
            .terrain
            .as_mut()
            .and_then(|t| t.block.as_mut())
            .ok_or("the map has no 3D block: make one with map.relief3d")?;
        block.walls = c;
    }
    let walls = s.map().view.terrain.as_ref().and_then(|t| t.block.as_ref()).map(|b| b.walls.hex());
    let shading = ["layer", "shade", "shadows", "strength"].iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()));
    let relief = s.map().layers.iter().rev().find(|l| is_relief(l)).map(|l| l.id);
    if !shading && relief.is_none() {
        return Ok(json!({"walls": walls}));
    }
    let id = match ps(p, "layer") {
        Some(n) => s.map().layer_by_name(n).map(|l| l.id).ok_or_else(|| format!("no layer '{n}'"))?,
        None => {
            s.map().layers.iter().rev().find(|l| is_relief(l)).map(|l| l.id).ok_or("no 3D relief on the map: make one with map.relief3d")?
        }
    };
    let (shade_in, shadows_in, strength_in) =
        (f(p, "shade").map(|x| x.clamp(0.0, 1.0)), p.get("shadows").and_then(Value::as_bool), f(p, "strength").map(|x| x.clamp(0.0, 1.0)));
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    let name = l.name.clone();
    let rl = l.raster.as_mut().ok_or_else(|| format!("{name} isn't a raster layer"))?;
    let rustgis_map::raster::RasterRenderer::ShadedRelief { shadow, ambient, .. } = &mut rl.style.renderer else {
        return Err(format!("{name} isn't drawn as shaded relief: choose the 3D relief's lit DEM"));
    };
    let shade = shade_in.unwrap_or_else(|| 1.0 - ambient.unwrap_or(0.4));
    let had_shadows = *shadow > 0.0;
    let shadows = shadows_in.unwrap_or(had_shadows);
    *ambient = Some(1.0 - shade);
    *shadow = if shadows { shade } else { 0.0 };
    if let Some(st) = strength_in {
        s.run("layer.transparency", &json!({"layer": name, "value": ((1.0 - st) * 100.0).round()}))?;
    }
    let strength = s.map().layer(id).map_or(1.0, |l| 1.0 - f64::from(l.transparency) / 100.0);
    Ok(json!({"layer": name, "shade": shade, "shadows": shadows, "strength": strength, "walls": walls}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exaggeration_makes_the_relief_a_share_of_the_width() {
        // A 40 km district with 300 m of relief: about 10×; flat ground stays within 20.
        assert!((auto_exaggeration(40_000.0, 300.0) - 10.5).abs() < 0.01);
        assert!((auto_exaggeration(10_000.0, 2.0).clamp(1.0, 20.0) - 20.0).abs() < 0.01);
        assert!((auto_exaggeration(0.0, 100.0) - 2.0).abs() < 0.01);
        assert!(is_dem_name("Cambodia_SRTM_DEM_30m") && !is_dem_name("LULC 2023"));
    }

    /// A 3D relief of a commune-like `w` × `h` DEM at 12 m (mountains along the north, a plain to
    /// the south) and its land cover, cut to an irregular outline.
    fn relief_session(w: u32, h: u32) -> Session {
        use rustgis_data::raster::{ColorHint, Crs, GeoTransform, Raster};
        let mut s = Session::new(crate::Project::default());
        let step = 0.000_108 * 1800.0 / f64::from(w);
        let gt = GeoTransform { origin_x: 104.55, origin_y: 12.35, pixel_width: step, pixel_height: -step };
        let mut dem = Vec::with_capacity((w * h) as usize);
        let mut lc = Vec::with_capacity((w * h) as usize);
        for j in 0..h {
            for i in 0..w {
                let (x, y) = (f64::from(i) / f64::from(w), f64::from(j) / f64::from(h));
                // Mountains along the north, a plain to the south, with ridges and gullies.
                let mount = 1200.0 * (-((y - 0.15) / 0.18).powi(2)).exp() * (0.55 + 0.45 * (x * 9.0).sin().abs());
                let rough = 25.0 * (x * 140.0).sin() * (y * 120.0).cos() + 12.0 * (x * 410.0 + y * 37.0).sin();
                let z = 60.0 + mount + rough * (0.3 + mount / 600.0);
                dem.push(z as f32);
                let class = if z > 220.0 {
                    10.0
                } else if (x * 57.0 + y * 31.0).sin() > 0.3 {
                    30.0
                } else {
                    40.0
                };
                lc.push(class);
            }
        }
        let r = Raster::new("DEM_all_Chieb", w, h, vec![dem], gt, Crs::LonLat, None, ColorHint::Gray, "Float32").unwrap();
        super::super::raster::add_overlay(&mut s, "DEM_all_Chieb", r, Some(true)).unwrap();
        let r = Raster::new("WorldCover", w, h, vec![lc], gt, Crs::LonLat, None, ColorHint::Gray, "Float32").unwrap();
        super::super::raster::add_overlay(&mut s, "WorldCover", r, Some(true)).unwrap();
        s.run("raster.uniqueValues", &json!({"layer": "WorldCover", "values": [[10, "#006400"], [30, "#ffff4c"], [40, "#f096ff"]]}))
            .unwrap();
        // An irregular commune outline inside the grid.
        let (x0, y0, x1, y1) = (104.56, 12.20, 104.74, 12.34);
        let mut ring = Vec::new();
        for k in 0..60 {
            let a = std::f64::consts::TAU * f64::from(k) / 60.0;
            let rr = 0.8 + 0.2 * (a * 5.0).sin();
            ring.push([(x0 + x1) / 2.0 + (x1 - x0) / 2.0 * rr * a.cos(), (y0 + y1) / 2.0 + (y1 - y0) / 2.0 * rr * a.sin()]);
        }
        ring.push(ring[0]);
        let gj = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {}, "geometry": {"type": "Polygon", "coordinates": [ring]}}]});
        s.run("layer.addDataText", &json!({"fileName": "aoi.geojson", "name": "AOI_Chieb", "text": gj.to_string()})).unwrap();
        s.run("map.relief3d", &json!({"dem": "DEM_all_Chieb", "layer": "WorldCover", "area": "AOI_Chieb", "bearing": -41.6})).unwrap();
        s
    }

    /// While a 3D relief turns, tilts or pans, its moving drape is one picture of the whole block:
    /// it covers every view of it, so it isn't drawn again a few degrees into a turn.
    #[test]
    fn a_3d_reliefs_moving_drape_holds_the_whole_block() {
        let mut s = relief_session(240, 190);
        let cam = s.map().camera;
        let view = |bearing: f64, pitch: f64| crate::render::View {
            width: 1200.0,
            height: 800.0,
            pixels_per_point: 1.0,
            camera: rustgis_map::Camera { bearing, pitch, ..cam },
            sky: true,
        };
        let band = crate::render::block_band(s.map(), &view(-41.6, cam.pitch), 4096.0).expect("a block's band");
        let turned = crate::render::block_band(s.map(), &view(120.0, 30.0), 4096.0).expect("still the block's band");
        assert_eq!(band.camera.center, turned.camera.center, "the same box however the view turns");
        assert!(band.width <= 2048.0 && band.height <= 2048.0 && band.camera.bearing == 0.0);
        let patches = crate::render::render_tilt_drape(s.map_mut(), &view(-41.6, cam.pitch), 0.3, 4096);
        assert_eq!(patches.len(), 1);
        assert!(patches[0].whole);
        // Flat, there's no block to hold.
        assert!(crate::render::block_band(s.map(), &view(0.0, 0.0), 4096.0).is_none());
        // The block, cut to the commune's outline: its ground and its walls round it.
        let g = crate::render::terrain::Ground::of(s.map(), &cam).unwrap();
        let block = g.block(s.map()).unwrap();
        let mid = rustgis_geom::Coord::new((block.x0 + block.x1) / 2.0, (block.y0 + block.y1) / 2.0);
        assert!(block.holds(mid));
        assert!(!block.holds(rustgis_geom::Coord::new(block.x0 + 1.0, block.y0 + 1.0)), "the box's corner is off the outline");
        let step = (block.x1 - block.x0) / 100.0;
        let sides = block.wall_line(step);
        assert!(sides.len() >= 60 && sides.iter().all(|(a, z)| (z.x - a.x).hypot(z.y - a.y) <= step * 1.001));
        // Anticlockwise: the ground on each side's left.
        let area2: f64 = sides.iter().map(|(a, z)| a.x * z.y - z.x * a.y).sum();
        assert!(area2 > 0.0);
    }

    /// Where a 3D relief's frames spend their time, for a commune-sized DEM at 12 m (about the
    /// RS Lab's Chieb): the settled frame, the moving drape, and the settled frame again once its
    /// cast shadows have landed. Run by hand with RUSTGIS_FRAME_TIMES=1 (and RAYON_NUM_THREADS=1
    /// for the browser's one thread); it asserts nothing.
    #[test]
    #[ignore = "a timing run, by hand"]
    fn relief3d_frame_times() {
        use std::time::Instant;
        let mut s = relief_session(1800, 1400);
        let cam = s.map().camera;
        let view = |bearing: f64| crate::render::View {
            width: 1400.0,
            height: 1000.0,
            pixels_per_point: 1.0,
            camera: rustgis_map::Camera { bearing, ..cam },
            sky: true,
        };
        let time = |what: &str, f: &mut dyn FnMut()| {
            let at = Instant::now();
            f();
            eprintln!("== {what}: {:.0} ms", at.elapsed().as_secs_f64() * 1000.0);
        };
        for (k, b) in [-41.6, -44.0, -47.0].into_iter().enumerate() {
            time(&format!("settled frame {k} at {b}"), &mut || {
                let _ = crate::render::render(s.map_mut(), &view(b));
            });
        }
        // Its cast shadows, a thread's work, have landed by now.
        std::thread::sleep(std::time::Duration::from_secs(3)); // test-wait: a timing run by hand, letting the cast shadows land
        time("settled frame with shadows", &mut || {
            let _ = crate::render::render(s.map_mut(), &view(-50.0));
        });
        for b in [-50.0, -60.0] {
            time(&format!("moving drape at {b}"), &mut || {
                let _ = crate::render::render_tilt_drape(s.map_mut(), &view(b), 0.3, 4096);
            });
        }
        s.run("map.relief3dShade", &json!({"shadows": false})).unwrap();
        time("settled frame without shadows", &mut || {
            let _ = crate::render::render(s.map_mut(), &view(-52.0));
        });
    }
}
