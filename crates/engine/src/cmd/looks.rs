//! Whole looks made of what a user sets by hand: a map worked in cross-stitch (`map.sampler`) and
//! its hoop (`layout.hoop`), light and shade on symbols (`layer.lightShade`), and shaded terrain
//! blended into satellite imagery (`map.terrainBlend`).

use rustgis_data::GeometryType;
use rustgis_map::view::{Sampler, Threads};
use rustgis_map::{Marker, Renderer};
use serde_json::{Value, json};

use super::layer::show_fill;
use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("map.sampler", "Cross-Stitch Sampler", "View › Effects", sampler).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"on"?: bool (default true; false: the map as it was), "size"?: 2.5..24 (a stitch across, points; default 5), "cloth"?: "#RRGGBB" (default #F6F0E2; blank and white parts of the map are left as bare cloth), "threads"?: "cotton" (default: the nearest of 66 cotton threads)|"heritage" (20 muted plant dyes, as old samplers)|"map" (the map's own colours)|"red"|"blue"|"black" (one thread in four shades: redwork, bluework, blackwork)} → the whole map worked in crossed threads on an even cloth, its labels over it; on screen, in layouts and in exports. A key left out is kept"##,
        ),
        C::new("layout.hoop", "Embroidery Hoop", "Publish › Layout", hoop).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layout"?, "element"?: map frame id (default: the first; it is made round), "color"?: "#RRGGBB" (the wood; default #D9B27C), "width"?: mm (the ring's; default 4% of the frame)} → a wooden hoop with its screw round a map frame, as a group"##,
        ),
        C::new("layer.lightShade", "Light and Shade", "Style › Drawing", light_shade).roles(&[]).effects(crate::policy::Effects::NONE).when(super::need_feature_layer).params(
            r##"{"layer"?, "style": "gloss" (a sheen from the light's side and a soft shadow round the layer)|"scales" (a sheen, a dark foot and an inner shade, so neighbours lie over each other as scales; points become glossy hexagons)|"innerShadow"|"innerGlow"|"rim" (a dark edge with a glow inside it)|"none" (plain fills or circles again), "light"?: degrees clockwise from north the light comes from (default 0; polygons), "strength"?: 0..100 (default 55; polygons), "size"?: points (points: how large; default: as they are, small ones made 18)} (polygons keep their classes' colours; points take "scales" and "none")"##,
        ),
        C::new("map.terrainBlend", "Terrain Blend", "Home › Add", terrain_blend).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Network)).params(
            r##"{"style": "chiffon" (pale relief tinted by the land's own colours)|"bumpify" (imagery with the terrain's shade multiplied in, so the land stands up)|"warRoom" (dark, bright-edged terrain with deep colours)|"none" (both layers taken off), "strength"?: 0..1 (the relief's opacity; default 1, bumpify 0.85)} → Esri's World Imagery with World Hillshade blended over it as the basemap, two tile layers whose blending and colours are changed as any other's"##,
        ),
    ]
}

fn sampler(s: &mut Session, p: &Value) -> CmdResult {
    if b(p, "on") == Some(false) {
        s.map_mut().view.effects.sampler = None;
        return Ok(json!({"on": false}));
    }
    let mut now: Sampler = s.map().view.effects.sampler.clone().unwrap_or_default();
    if let Some(v) = p.get("size").filter(|v| !v.is_null()) {
        let (lo, hi) = Sampler::SIZES;
        now.size = v.as_f64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("size is {lo} to {hi} points"))?;
    }
    if let Some(c) = s.get_color(p, "cloth")? {
        now.cloth = c.with_alpha(255);
    }
    if let Some(t) = ps(p, "threads") {
        now.threads = Threads::from_id(t).ok_or_else(|| {
            let all: Vec<&str> = Threads::ALL.iter().map(|t| t.1).collect();
            format!("unknown threads '{t}' ({})", all.join(", "))
        })?;
    }
    let out = json!({"on": true, "size": now.size, "cloth": now.cloth.hex(), "threads": now.threads.id()});
    s.map_mut().view.effects.sampler = Some(now);
    Ok(out)
}

fn hoop(s: &mut Session, p: &Value) -> CmdResult {
    use rustgis_map::layout::{ElementKind, FrameShape};
    let i = super::layout::index(s, p)?;
    let wood = s.get_color(p, "color")?.unwrap_or(rustgis_map::Rgba::rgb(0xD9, 0xB2, 0x7C));
    let want = super::uint(p, "element");
    let page = s.project.layouts.get_mut(i).ok_or("open a layout first")?;
    let frame = page
        .elements
        .iter_mut()
        .find(|e| matches!(e.kind, ElementKind::MapFrame { .. }) && want.is_none_or(|w| u64::from(e.id) == w))
        .ok_or("a hoop goes round a map frame: add one to the page first")?;
    if frame.locked {
        return Err("the map frame is locked".into());
    }
    // Round, about the same middle.
    let side = frame.w.min(frame.h);
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    (frame.x, frame.y, frame.w, frame.h) = (cx - side / 2.0, cy - side / 2.0, side, side);
    if let ElementKind::MapFrame { shape, .. } = &mut frame.kind {
        *shape = FrameShape::Circle;
    }
    let map = frame.id;
    let width = f(p, "width").filter(|w| w.is_finite()).unwrap_or(side * 0.04).clamp(0.5, side / 4.0);
    let circle = |r: f64| -> Vec<Value> {
        let k = 0.552_284_75 * r;
        [(0.0, -r, -k, 0.0), (r, 0.0, 0.0, -k), (0.0, r, k, 0.0), (-r, 0.0, 0.0, k)]
            .iter()
            .map(|(x, y, ix, iy)| json!({"x": cx + x, "y": cy + y, "in": [cx + x + ix, cy + y + iy], "out": [cx + x - ix, cy + y - iy]}))
            .collect()
    };
    let to = |by: f64| {
        wood.lerp(if by < 0.0 { rustgis_map::Rgba::rgb(58, 32, 12) } else { rustgis_map::Rgba::rgb(255, 250, 238) }, by.abs()).hex()
    };
    let pt = 72.0 / 25.4;
    let ring = |name: &str, r: f64, w: f64| {
        // One stroke over another, each narrower and lighter: a round moulding.
        json!({"layout": i, "nodes": circle(r), "closed": true, "fill": null, "name": name, "strokes": [
            {"color": to(-0.52), "width": w * pt}, {"color": to(-0.18), "width": w * 0.88 * pt}, {"color": to(0.0), "width": w * 0.62 * pt},
            {"color": to(0.28), "width": w * 0.30 * pt}, {"color": to(0.52), "width": w * 0.09 * pt},
        ], "shadow": {"color": "#00000066", "x": 0.6, "y": 1.6, "blur": 4}})
    };
    let mut made = vec![json!(map)];
    let mut add = |s: &mut Session, v: Value| -> Result<(), String> {
        made.push(s.run("layout.addPath", &v)?["element"].clone());
        Ok(())
    };
    let r = side / 2.0;
    add(s, ring("Hoop, inner ring", r + width * 0.14, width * 0.48))?;
    add(s, ring("Hoop, outer ring", r + width * 0.84, width))?;
    // The screw across the gap at the top: two lugs, the bolt and its head.
    let top = cy - r - width * 1.36;
    let brass = |x: f64, y: f64, w: f64, h: f64, name: &str| {
        json!({"layout": i, "shape": "rectangle", "x": x, "y": y, "w": w, "h": h, "fill": "#C9A23F", "name": name,
            "fills": [{"pattern": "gradient", "color": "#F6E3A0", "color2": "#8A6416", "from": [0.5, 0.0], "to": [0.5, 1.0]}],
            "strokes": [{"color": "#6B4C10", "width": 0.35}], "shadow": {"color": "#00000055", "x": 0.4, "y": 1.0, "blur": 2}})
    };
    let u = width;
    add(s, brass(cx - u * 1.15, top - u * 0.42, u * 2.5, u * 0.26, "Hoop, bolt"))?;
    add(s, brass(cx - u * 0.72, top - u * 0.72, u * 0.5, u * 1.25, "Hoop, lug"))?;
    add(s, brass(cx + u * 0.22, top - u * 0.72, u * 0.5, u * 1.25, "Hoop, lug"))?;
    add(s, brass(cx + u * 1.2, top - u * 0.66, u * 0.36, u * 0.74, "Hoop, screw head"))?;
    s.run("layout.group", &json!({"layout": i, "elements": made}))?;
    Ok(json!({"element": map, "elements": made}))
}

fn light_shade(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let style = ps(p, "style").ok_or("style is gloss, scales, innerShadow, innerGlow, rim or none")?.to_string();
    if !["gloss", "scales", "innerShadow", "innerGlow", "rim", "none"].contains(&style.as_str()) {
        return Err(format!("unknown style '{style}' (gloss, scales, innerShadow, innerGlow, rim, none)"));
    }
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.is_raster() || l.graphics {
        return Err("light and shade go on a point or polygon layer".into());
    }
    match l.geometry_type() {
        GeometryType::Point => {
            if !matches!(style.as_str(), "scales" | "none") {
                return Err("points take \"scales\" (glossy hexagons) or \"none\"; for glass balls use layer.orbs".into());
            }
            let size = match p.get("size").filter(|v| !v.is_null()) {
                Some(v) => Some(v.as_f64().filter(|v| (1.0..=80.0).contains(v)).ok_or("size is 1 to 80 points")? as f32),
                None => None,
            };
            let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
            l.line_strokes.clear();
            let small = l.renderer.base_symbol().size < 10.0;
            l.renderer.map_symbols(|y| {
                if style == "none" {
                    if y.marker == Marker::Scale {
                        y.marker = Marker::Circle;
                    }
                    return;
                }
                y.marker = Marker::Scale;
                if y.fill.a() == 0 {
                    y.fill = y.stroke;
                }
                y.fill = y.fill.with_alpha(255);
                match size {
                    Some(v) => y.size = v,
                    // Every size by the same share, so graduated sizes stay so.
                    None if small => y.size = (y.size * 2.2).max(14.0),
                    None => {}
                }
            });
            return Ok(json!({"layer": id, "style": style}));
        }
        GeometryType::Polygon => {}
        _ => return Err("light and shade go on a point or polygon layer".into()),
    }
    let light = f(p, "light").unwrap_or(0.0);
    let strength = f(p, "strength").unwrap_or(55.0);
    if !light.is_finite() || !(0.0..=100.0).contains(&strength) {
        return Err("light is a direction in degrees, and strength 0 to 100".into());
    }
    {
        let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
        l.no_fill = None;
        l.hidden_fills = None;
        if let Renderer::Unique { class_fills, other_fills, .. } = &mut l.renderer {
            class_fills.clear();
            other_fills.clear();
        } else if let Renderer::Graduated { class_fills, .. } = &mut l.renderer {
            class_fills.clear();
        }
        l.renderer.map_symbols(show_fill);
        l.draw_extras.glow = None;
    }
    let clear = |rgb: &str, share: f64| format!("#{rgb}{:02X}", (255.0 * share * strength / 55.0).round().clamp(0.0, 255.0) as u8);
    let (sin, cos) = light.to_radians().sin_cos();
    // Across the feature's box: from the light's side as far as `reach` of the way.
    let across = |from: f64, to: f64| {
        let at = |t: f64| json!([0.5 + sin * (0.5 - t), 0.5 - cos * (0.5 - t)]);
        (at(from), at(to))
    };
    let gradient = |rgb: &str, a: f64, z: f64, (from, to): (Value, Value)| json!({"pattern": "gradient", "color": clear(rgb, a), "color2": clear(rgb, z), "from": from, "to": to});
    let edge = |rgb: &str, a: f64, fade: f64| json!({"color": clear(rgb, a), "fade": fade});
    let fills = match style.as_str() {
        "none" => json!([]),
        "gloss" => json!([{"color": null}, gradient("FFFFFF", 0.62, 0.0, across(0.0, 0.72)), edge("FFFFFF", 0.35, 1.6)]),
        "scales" => json!([
            {"color": null}, gradient("000000", 0.0, 0.42, across(0.45, 1.0)), gradient("FFFFFF", 0.55, 0.0, across(0.02, 0.6)), edge("000000", 0.38, 4.0),
        ]),
        "innerShadow" => json!([{"color": null}, edge("000000", 0.5, 9.0)]),
        "innerGlow" => json!([{"color": null}, edge("FFFFFF", 0.75, 9.0)]),
        _ => json!([{"color": null}, edge("FFFFFF", 0.72, 9.0), edge("000000", 0.6, 2.2)]),
    };
    s.run("layer.fillLayers", &json!({"layer": id, "fills": fills}))?;
    if style == "gloss" {
        s.run("layer.glow", &json!({"layer": id, "color": clear("000000", 0.45), "spread": 6}))?;
    }
    if style != "none" {
        s.run("layer.outline", &json!({"layer": id, "color": "#00000040", "width": 0.4}))?;
    }
    Ok(json!({"layer": id, "style": style}))
}

const IMAGERY: (&str, &str) =
    ("Terrain blend: imagery", "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}");
const HILLSHADE: (&str, &str) =
    ("Terrain blend: relief", "https://server.arcgisonline.com/ArcGIS/rest/services/Elevation/World_Hillshade/MapServer/tile/{z}/{y}/{x}");

fn terrain_blend(s: &mut Session, p: &Value) -> CmdResult {
    let style = ps(p, "style").ok_or("style is chiffon, bumpify, warRoom or none")?.to_string();
    let had = |s: &Session, n: &str| s.map().tiles.iter().any(|t| t.name == n);
    // The imagery's colours, how the relief is blended, and its own.
    let (image, blend, own, usual) = match style.as_str() {
        "none" => {
            for (n, _) in [HILLSHADE, IMAGERY] {
                if had(s, n) {
                    s.run("map.removeTiles", &json!({"name": n}))?;
                }
            }
            return Ok(json!({"style": "none"}));
        }
        "chiffon" => (
            json!({"brightness": 0.12, "contrast": 0.12, "saturation": 0.05, "hue": 0}),
            "luminosity",
            json!({"brightness": -0.13, "contrast": 0, "invert": false}),
            1.0,
        ),
        "bumpify" => (
            json!({"brightness": 0.24, "contrast": 0.12, "saturation": -0.05, "hue": 0}),
            "multiply",
            json!({"brightness": 0, "contrast": 0.3, "invert": false}),
            0.85,
        ),
        "warRoom" => (
            json!({"brightness": 0.1, "contrast": 0.12, "saturation": 0.5, "hue": 25}),
            "luminosity",
            json!({"brightness": -0.27, "contrast": 0.12, "invert": true}),
            1.0,
        ),
        o => return Err(format!("unknown style '{o}' (chiffon, bumpify, warRoom, none)")),
    };
    let strength = f(p, "strength").unwrap_or(usual);
    if !(0.0..=1.0).contains(&strength) {
        return Err("strength is 0 to 1".into());
    }
    let credit = "Esri, Maxar, Earthstar Geographics, USGS, NASA and the GIS User Community";
    for ((n, url), first) in [(IMAGERY, true), (HILLSHADE, false)] {
        if !had(s, n) {
            s.run("map.addTiles", &json!({"url": url, "name": n, "kind": "raster", "maxZoom": if first { 19 } else { 15 }, "attribution": credit, "replace": first}))?;
        }
    }
    let with = |n: &str, own: &Value, more: Value| {
        let mut v = own.clone();
        v["name"] = json!(n);
        for (k, x) in more.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        v
    };
    s.run("map.setTiles", &with(IMAGERY.0, &image, json!({"visible": true})))?;
    s.run("map.setTiles", &with(HILLSHADE.0, &own, json!({"visible": true, "blend": blend, "opacity": strength})))?;
    // The relief over the imagery, whichever came first.
    let place = |s: &Session, n: &str| s.map().tiles.iter().position(|t| t.name == n);
    Ok(json!({"style": style, "imagery": place(s, IMAGERY.0), "relief": place(s, HILLSHADE.0)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> Session {
        Session::new(crate::sample::world_project())
    }

    #[test]
    fn a_sampler_is_set_kept_and_taken_off() {
        let mut s = world();
        assert_eq!(s.run("map.sampler", &json!({"size": 7, "threads": "heritage"})).unwrap()["cloth"], "#F6F0E2");
        s.run("map.sampler", &json!({"cloth": "#DDE6EE"})).unwrap();
        let now = s.map().view.effects.sampler.clone().unwrap();
        assert_eq!((now.size, now.threads), (7.0, Threads::Heritage));
        assert!(s.run("map.sampler", &json!({"size": 90})).is_err() && s.run("map.sampler", &json!({"threads": "gold"})).is_err());
        s.run("map.sampler", &json!({"on": false})).unwrap();
        assert!(s.map().view.effects.is_none());
    }

    #[test]
    fn light_and_shade_go_on_polygons_and_points_and_come_off() {
        let mut s = world();
        for style in ["gloss", "scales", "innerShadow", "innerGlow", "rim"] {
            s.run("layer.lightShade", &json!({"layer": "Countries", "style": style})).unwrap();
            let l = s.map().layer_by_name("Countries").unwrap();
            assert!(l.fill_layers.len() > 1 && l.fill_layers[0].color.is_none(), "{style}: its own colours are under it");
        }
        s.run("layer.lightShade", &json!({"layer": "Countries", "style": "none"})).unwrap();
        assert!(s.map().layer_by_name("Countries").unwrap().fill_layers.is_empty());
        s.run("layer.lightShade", &json!({"layer": "Cities", "style": "scales"})).unwrap();
        assert!(s.map().layer_by_name("Cities").unwrap().renderer.has_scales());
        assert!(s.run("layer.lightShade", &json!({"layer": "Cities", "style": "gloss"})).is_err());
    }

    #[test]
    fn a_hoop_goes_round_a_map_frame() {
        let mut s = world();
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        assert!(s.run("layout.hoop", &json!({})).is_err());
        s.run("layout.addFrame", &json!({"x": 20, "y": 20, "w": 120, "h": 90})).unwrap();
        let out = s.run("layout.hoop", &json!({})).unwrap();
        let page = &s.project.layouts[0];
        let frame = page.elements.iter().find(|e| json!(e.id) == out["element"]).unwrap();
        assert!((frame.w - 90.0).abs() < 1e-9 && (frame.x - 35.0).abs() < 1e-9);
        assert_eq!(page.elements.iter().filter(|e| e.group.is_some() && e.group == frame.group).count(), 7);
    }

    #[test]
    fn borders_and_scale_bars_come_in_their_own_colours_until_others_are_chosen() {
        use rustgis_map::Rgba;
        use rustgis_map::layout::ElementKind;
        let mut s = world();
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        let frame = s.run("layout.addFrame", &json!({"x": 20, "y": 20, "w": 120, "h": 90})).unwrap()["element"].clone();
        let border = |s: &Session| s.project.layouts[0].elements[0].look.as_ref().unwrap().border.unwrap();
        s.run("layout.look", &json!({"element": frame, "border": "leaves"})).unwrap();
        let green = border(&s).color;
        s.run("layout.look", &json!({"element": frame, "border": "rounded"})).unwrap();
        assert!(border(&s).color != green && border(&s).color.b() > 150);
        s.run("layout.look", &json!({"element": frame, "border": {"color": "#AA0000"}})).unwrap();
        s.run("layout.look", &json!({"element": frame, "border": "ornate"})).unwrap();
        assert_eq!(border(&s).color, Rgba::rgb(0xAA, 0, 0), "a colour chosen stays");
        let bar =
            s.run("layout.addElement", &json!({"kind": "scaleBar", "frame": frame, "style": "capsule", "units": "NM"})).unwrap()["element"]
                .clone();
        let ink = |s: &Session| match &s.project.layouts[0].elements[1].kind {
            ElementKind::ScaleBar { color, .. } => *color,
            _ => Rgba::TRANSPARENT,
        };
        assert!(ink(&s).b() > 150, "{:?}", ink(&s));
        s.run("layout.update", &json!({"element": bar, "style": "alternating"})).unwrap();
        assert_eq!(ink(&s), Rgba::rgb(0x22, 0x22, 0x22));
        assert!(s.run("layout.update", &json!({"element": bar, "style": "zigzag"})).unwrap_err().contains("ridge"));
    }

    #[test]
    fn terrain_is_blended_over_imagery() {
        let mut s = world();
        for style in ["chiffon", "bumpify", "warRoom"] {
            s.run("map.terrainBlend", &json!({"style": style})).unwrap();
            assert_eq!(s.map().tiles.iter().filter(|t| t.name.starts_with("Terrain blend")).count(), 2);
        }
        s.run("map.terrainBlend", &json!({"style": "none"})).unwrap();
        assert!(!s.map().tiles.iter().any(|t| t.name.starts_with("Terrain blend")));
    }
}
