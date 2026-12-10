//! Geospatial-intelligence styles: the whole map dark and glowing at once, as command centres and
//! data-visualisation studios draw it (`map.geointStyle`). The Abyss basemap (deep navy, a teal
//! grid), each vector layer in neon colours with an outer glow and the screen blend (where points
//! and lines overlap they add up to brighter light), polygons as faint glass with bright edges,
//! and each elevation raster in the matching dark relief look (glowing contours, a hologram,
//! LiDAR heights or night vision). Each part is an ordinary setting, changed afterwards as any
//! other in Layer Styling.

use rustgis_data::GeometryType;
use rustgis_map::color::{CustomRamp, Ramp, RampKind};
use rustgis_map::effects::{Blend, DropShadow};
use rustgis_map::{Renderer, Rgba};
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("layer.spikes", "Spikes", "Style › 3D", spikes).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer"?: name|id (a point layer; default: the active one), "on"?: bool (default true; false: points lie on the map again), "field"?: a numeric field's name (its values are metres; default: a "z" field, else "height"), "height"?: metres (where there's no field), "factor"?: number (heights times this; default: a tenth of the tallest's reach over the layer's extent), "stem"?: bool (a line from the ground up to each; default true), "label"?: bool (each value written over it; default false), "tilt"?: bool (the map tilted to 55° to see them; default true)} → points raised above the ground in a tilted view by their values, on stems: data spikes. Answers the field, factor and tallest metres"##,
        ),
        C::new("layer.pointCloud", "3D Point Cloud", "Style › 3D", point_cloud).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer"?: name|id (a point layer with heights, as a LiDAR survey read from .las or .laz; default: the active one), "field"?: a numeric field (default: "z"), "factor"?: number (heights times this; default 1), "ramp"?: a colour ramp's name (default "Turbo"), "size"?: points (default 1.6), "tilt"?: bool (default true)} → the points as a 3D cloud: each at its height, coloured by it, small, on a dark map, tilted"##,
        ),
        C::new("layer.pulse", "Pulsing Glow", "Style › Effects", pulse).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer"?: name|id (a point layer; default: the active one), "on"?: bool (default true), "period"?: seconds 0.3..20 (one breath; default 2), "color"?: colour (default: each point's own)} → a glow breathing round each point on the map view (not in exports), each a little out of step with its neighbours"##,
        ),
        C::new("map.geointStyle", "Geo-Intelligence Style", "Style › Drawing", geoint_style).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"theme"?: "neon" (default: cyan, gold, magenta, blue and lime, as a city's data at night)|"hologram" (mint, sky blue, lime and yellow)|"gold" (gold and amber, as glowing contours)|"night-vision" (greens, as through night-vision goggles), "layers"?: [names] (default: every layer shown), "glow"?: points 0..30 (the glow's spread; default 4; 0: none), "tilt"?: bool (the map tilted to 55° to see it in 3D; default false), "basemap"?: bool (the Abyss basemap; default true)} → the map dark and glowing: each vector layer in the theme's colours (classes each its own) with an outer glow, points and lines blended to add up where they overlap, polygons faint with bright edges; each one-band raster in the theme's relief look (neon-gold, hologram, lidar-turbo or night-vision). Answers each layer styled. "spikes"?: a numeric field (point layers holding it raised on stems by it, tilted), "pulse"?: bool (points breathe with a glow)"##,
        ),
    ]
}

/// The point layer `p` names (or the active one).
fn point_layer(s: &Session, p: &Value) -> Result<u32, String> {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.is_raster() || l.geometry_type() != GeometryType::Point {
        return Err(format!("'{}' is not a point layer", l.name));
    }
    Ok(id)
}

fn spikes(s: &mut Session, p: &Value) -> CmdResult {
    let id = point_layer(s, p)?;
    if b(p, "on") == Some(false) {
        s.map_mut().layer_mut(id).ok_or("no such layer")?.spikes = None;
        return Ok(json!({"layer": id, "spikes": false}));
    }
    let l = s.map().layer(id).ok_or("no such layer")?;
    let field = ps(p, "field").map(str::to_string);
    let mut x = rustgis_map::effects::Spikes { field: field.clone(), ..Default::default() };
    let col = x.column(&l.dataset);
    if let Some(f) = &field
        && col.is_none()
    {
        return Err(format!("no field '{f}' in '{}'", l.name));
    }
    if let Some(i) = col
        && !l.dataset.fields.get(i).is_some_and(|f| f.ty.is_numeric())
    {
        return Err(format!("'{}' isn't numeric", l.dataset.fields.get(i).map_or("", |f| f.name.as_str())));
    }
    x.height = match p.get("height") {
        None | Some(Value::Null) => 0.0,
        Some(_) => f(p, "height").filter(|h| h.is_finite() && h.abs() <= 1e7).ok_or("height is metres, to 10,000 km")?,
    };
    // The tallest, for a factor that makes it a tenth of the layer's breadth.
    let tallest = col.map_or(x.height.abs(), |i| {
        (0..l.dataset.features.len())
            .filter_map(|r| l.dataset.value(r, i).as_f64())
            .filter(|v| v.is_finite())
            .fold(0.0_f64, |a, v| a.max(v.abs()))
    });
    x.factor = match p.get("factor") {
        None | Some(Value::Null) => {
            let e = l.dataset.extent();
            let breadth = s
                .map()
                .to_map(rustgis_geom::Coord::new(e.min_x, e.min_y))
                .zip(s.map().to_map(rustgis_geom::Coord::new(e.max_x, e.max_y)))
                .map_or(0.0, |(a, b)| (b.x - a.x).abs().max((b.y - a.y).abs()));
            // Map units are about metres (Web Mercator); each map's own close enough for a start.
            if tallest > 0.0 && breadth > 0.0 {
                (breadth * 0.1 / tallest).clamp(1e-6, rustgis_map::effects::Spikes::MAX_FACTOR)
            } else {
                1.0
            }
        }
        Some(_) => {
            f(p, "factor").filter(|k| (0.0..=rustgis_map::effects::Spikes::MAX_FACTOR).contains(k)).ok_or("factor is 0 to 100,000")?
        }
    };
    x.stem = b(p, "stem").unwrap_or(true);
    x.label = b(p, "label").unwrap_or(false);
    let field_used = col.and_then(|i| l.dataset.fields.get(i)).map(|f| f.name.clone());
    let factor = x.factor;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    // Upright markers keep the normal blend's order far to near.
    l.blend = rustgis_map::effects::Blend::Normal;
    l.spikes = Some(x);
    if b(p, "tilt").unwrap_or(true) && s.map().camera.pitch < 20.0 {
        s.map_mut().camera.set_pitch(55.0);
    }
    Ok(json!({"layer": id, "field": field_used, "factor": factor, "tallest": tallest}))
}

fn point_cloud(s: &mut Session, p: &Value) -> CmdResult {
    let id = point_layer(s, p)?;
    let field = ps(p, "field").unwrap_or("z").to_string();
    let l = s.map().layer(id).ok_or("no such layer")?;
    let name = l
        .dataset
        .field_index(&field)
        .or_else(|| l.dataset.field_index(&field.to_uppercase()))
        .and_then(|i| l.dataset.fields.get(i))
        .map(|f| f.name.clone())
        .ok_or_else(|| format!("no height field '{field}' in '{}' (a LiDAR survey's is \"z\")", l.name))?;
    let ramp = ps(p, "ramp").unwrap_or("Turbo");
    s.run("layer.symbology", &json!({"layer": id, "type": "graduated", "field": name, "classes": 12, "method": "quantile", "ramp": ramp}))?;
    let size = match p.get("size") {
        None | Some(Value::Null) => 1.6,
        Some(_) => f(p, "size").filter(|v| (0.2..=20.0).contains(v)).ok_or("size is 0.2 to 20 points")?,
    } as f32;
    if let Some(l) = s.map_mut().layer_mut(id) {
        l.renderer.map_symbols(|sym| {
            sym.size = size;
            sym.stroke_width = 0.0;
        });
        l.draw_extras.glow = None;
    }
    let factor = match p.get("factor") {
        None | Some(Value::Null) => 1.0,
        Some(_) => {
            f(p, "factor").filter(|k| (0.0..=rustgis_map::effects::Spikes::MAX_FACTOR).contains(k)).ok_or("factor is 0 to 100,000")?
        }
    };
    s.run("layer.spikes", &json!({"layer": id, "field": name, "factor": factor, "stem": false, "tilt": b(p, "tilt").unwrap_or(true)}))?;
    s.run("map.basemap", &json!({"name": "abyss", "keepTiles": true}))?;
    Ok(json!({"layer": id, "field": name, "ramp": ramp}))
}

fn pulse(s: &mut Session, p: &Value) -> CmdResult {
    let id = point_layer(s, p)?;
    let on = b(p, "on").unwrap_or(true);
    let period = match p.get("period") {
        None | Some(Value::Null) => 2.0,
        Some(_) => f(p, "period").filter(|v| rustgis_map::effects::GlowPulse::PERIODS.contains(v)).ok_or("period is 0.3 to 20 seconds")?,
    };
    let color = s.get_color(p, "color")?;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    l.pulse = on.then_some(rustgis_map::effects::GlowPulse { period, color });
    Ok(json!({"layer": id, "pulse": on, "period": period}))
}

/// A theme's colours, the relief look its rasters take, and its labels' colour.
fn theme(name: &str) -> Option<(&'static [&'static str], &'static str, &'static str)> {
    Some(match name.trim().to_ascii_lowercase().replace([' ', '_'], "-").as_str() {
        "neon" | "city" | "neon-city" => (&["#22E4FF", "#FFC83D", "#FF2FB4", "#4D7CFF", "#9BFF6A", "#B46BFF"], "hologram", "#DDF8FF"),
        "hologram" | "holo" => (&["#5CFFC8", "#3DA9FF", "#C9FF4D", "#FFE45C", "#7A7BFF"], "hologram", "#E0FFF4"),
        "gold" | "neon-gold" => (&["#FFC83D", "#FFE28A", "#FF9F1C", "#F5D76E", "#FFB347"], "neon-gold", "#FFE9B0"),
        "night-vision" | "nightvision" | "nvg" => (&["#7CFF7C", "#3FD16A", "#B8FF9A", "#1FA84A"], "night-vision", "#C8FFC8"),
        _ => return None,
    })
}

fn geoint_style(s: &mut Session, p: &Value) -> CmdResult {
    let name = ps(p, "theme").unwrap_or("neon");
    let (colours, look, ink) = theme(name).ok_or_else(|| format!("no theme '{name}': neon, hologram, gold or night-vision"))?;
    let glow = match p.get("glow") {
        None | Some(Value::Null) => 4.0,
        Some(_) => f(p, "glow").filter(|g| (0.0..=30.0).contains(g)).ok_or("glow is points, 0 to 30")?,
    } as f32;
    let picked: Option<Vec<String>> =
        p.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect());
    let palette: Vec<Rgba> = colours.iter().filter_map(|c| Rgba::from_hex(c)).collect();
    let ramp = CustomRamp::new(&format!("GEOINT {name}"), RampKind::Qualitative, palette.iter().map(|c| (None, *c)).collect())?;
    if b(p, "basemap").unwrap_or(true) {
        s.run("map.basemap", &json!({"name": "abyss", "keepTiles": true}))?;
    }
    let targets: Vec<(u32, String, bool, usize)> = s
        .map()
        .layers
        .iter()
        .filter(|l| match &picked {
            Some(names) => names.iter().any(|n| n.eq_ignore_ascii_case(&l.name)),
            None => l.visible,
        })
        .map(|l| (l.id, l.name.clone(), l.is_raster(), l.raster.as_ref().and_then(|r| r.data.as_ref()).map_or(0, |d| d.band_count())))
        .collect();
    if let Some(names) = &picked
        && let Some(missing) = names.iter().find(|n| !targets.iter().any(|t| t.1.eq_ignore_ascii_case(n)))
    {
        return Err(format!("no layer '{missing}'"));
    }
    let ink = Rgba::from_hex(ink).unwrap_or(Rgba::rgb(0xFF, 0xFF, 0xFF));
    let mut styled = Vec::new();
    let mut k = 0usize;
    for (id, layer, raster, bands) in targets {
        if raster {
            // An elevation (one band) takes the theme's relief look; an image keeps its colours.
            if bands == 1 {
                s.run("raster.reliefLook", &json!({"layer": id, "look": look}))?;
                styled.push(json!({"layer": layer, "look": look}));
            }
            continue;
        }
        let colour = palette[k % palette.len()];
        k += 1;
        let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
        let g = l.geometry_type();
        let classed = matches!(l.renderer, Renderer::Unique { .. } | Renderer::Graduated { .. });
        if classed {
            l.renderer.apply_ramp(Ramp::Custom(Box::new(ramp.clone())), g);
        }
        l.renderer.map_symbols(|sym| {
            // A class keeps the colour the theme gave it; one symbol takes the layer's colour.
            let c = if !classed {
                colour
            } else if g == GeometryType::Polyline {
                sym.stroke
            } else {
                sym.fill
            };
            match g {
                GeometryType::Polyline => {
                    sym.fill = c;
                    sym.stroke = c;
                    sym.stroke_width = sym.stroke_width.max(0.9);
                }
                GeometryType::Polygon => {
                    sym.fill = c.with_alpha(34);
                    sym.stroke = c;
                    sym.stroke_width = sym.stroke_width.clamp(0.6, 1.2);
                }
                _ => {
                    sym.fill = c.with_alpha(215);
                    sym.stroke = c.with_alpha(255);
                    sym.stroke_width = 0.4;
                }
            }
        });
        // Overlapping points and lines add up to brighter light, as glowing data does.
        l.blend = if g == GeometryType::Polygon { Blend::Normal } else { Blend::Screen };
        l.draw_extras.glow = (glow > 0.0).then(|| {
            let c = if classed { Rgba::new(0xFF, 0xFF, 0xFF, 110) } else { colour.with_alpha(170) };
            DropShadow { color: c, offset_x: 0.0, offset_y: 0.0, blur: glow }.clamped()
        });
        // Its labels light on the dark: the theme's ink with a dark halo.
        for class in std::iter::once(&mut l.labels.default).chain(l.labels.classes.iter_mut()) {
            class.color = ink;
            class.halo = true;
            class.halo_color = Some(Rgba::new(0x03, 0x07, 0x10, 220));
        }
        styled.push(json!({"layer": layer, "colour": if classed { Value::Null } else { json!(colour.hex()) }, "classed": classed}));
    }
    if b(p, "tilt").unwrap_or(false) {
        s.map_mut().camera.set_pitch(55.0);
    }
    // Points raised on stems by a field, and breathing with a glow.
    let points: Vec<u32> = s
        .map()
        .layers
        .iter()
        .filter(|l| !l.is_raster() && l.geometry_type() == GeometryType::Point)
        .filter(|l| styled.iter().any(|v| v["layer"] == l.name))
        .map(|l| l.id)
        .collect();
    if let Some(field) = ps(p, "spikes") {
        let mut raised = 0;
        for id in &points {
            if s.map().layer(*id).is_some_and(|l| l.dataset.field_index(field).is_some()) {
                s.run("layer.spikes", &json!({"layer": id, "field": field, "label": true}))?;
                raised += 1;
            }
        }
        if raised == 0 {
            return Err(format!("no point layer styled has a field '{field}' to raise by"));
        }
    }
    if b(p, "pulse").unwrap_or(false) {
        for id in &points {
            s.run("layer.pulse", &json!({"layer": id}))?;
        }
    }
    Ok(json!({"theme": name, "styled": styled}))
}
