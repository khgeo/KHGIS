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
    vec![C::new("map.geointStyle", "Geo-Intelligence Style", "Style › Drawing", geoint_style).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r##"{"theme"?: "neon" (default: cyan, gold, magenta, blue and lime, as a city's data at night)|"hologram" (mint, sky blue, lime and yellow)|"gold" (gold and amber, as glowing contours)|"night-vision" (greens, as through night-vision goggles), "layers"?: [names] (default: every layer shown), "glow"?: points 0..30 (the glow's spread; default 4; 0: none), "tilt"?: bool (the map tilted to 55° to see it in 3D; default false), "basemap"?: bool (the Abyss basemap; default true)} → the map dark and glowing: each vector layer in the theme's colours (classes each its own) with an outer glow, points and lines blended to add up where they overlap, polygons faint with bright edges; each one-band raster in the theme's relief look (neon-gold, hologram, lidar-turbo or night-vision). Answers each layer styled"##,
    )]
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
    Ok(json!({"theme": name, "styled": styled}))
}
