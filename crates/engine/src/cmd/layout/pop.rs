//! `layout.outOfFrame`: a map frame finished as a printed map whose land runs out over its border:
//! the paper, the border with its degrees, a fine grid, and the layer let out with sea about it.

use rustgis_data::GeometryType;
use rustgis_geom::Extent;
use rustgis_map::layout::{ElementKind, FrameShape, LookMask};
use serde_json::{Value, json};

use super::*;

/// The sheet of paper's grain over the page.
const SHEET: &str = "Paper Texture";
/// The layer added over Cambodia where the map has no land of its own.
const LAND: &str = "Cambodia (land)";

/// A finished look: the page, the border, the grid, the paper's grain, and the land's shadow.
struct Style {
    id: &'static str,
    page: &'static str,
    border: fn() -> Value,
    grid: Option<(&'static str, f64)>,
    /// The texture over the whole page.
    sheet: Option<(&'static str, f64, f64)>,
    look: fn() -> Value,
}

const STYLES: [Style; 6] = [
    Style {
        id: "atlas",
        page: "#FFFFFF",
        border: || json!({"kind": "atlas", "color": "#141414", "paper": "#FFFFFF", "degrees": true}),
        grid: Some(("#2C5A7859", 0.3)),
        sheet: Some(("folded", 50.0, 60.0)),
        look: || json!({"shadow": false, "adjust": false, "glow": false}),
    },
    Style {
        id: "parchment",
        page: "#EADBB8",
        border: || json!({"kind": "double", "color": "#5A3A1C", "paper": "#F3E8CC", "degrees": true}),
        grid: Some(("#6B4A2A55", 0.3)),
        sheet: Some(("worn", 42.0, 70.0)),
        look: || json!({"shadow": {"color": "#3A240E90", "x": 1.5, "y": 2, "blur": 7}, "adjust": {"brightness": 4, "contrast": -4, "saturation": -20, "tint": "#B0865055"}, "glow": false}),
    },
    Style {
        id: "chart",
        page: "#FBFAF5",
        border: || json!({"kind": "checker", "color": "#1C2A36", "paper": "#FFFFFF", "degrees": true}),
        grid: Some(("#1C2A3650", 0.25)),
        sheet: Some(("paper", 60.0, 45.0)),
        look: || json!({"shadow": false, "adjust": false, "glow": false}),
    },
    Style {
        id: "clean",
        page: "#FFFFFF",
        border: || json!({"kind": "fine", "color": "#33404C", "paper": "#FFFFFF", "degrees": false, "width": 2.2}),
        grid: None,
        sheet: None,
        look: || json!({"shadow": {"color": "#00000070", "x": 2, "y": 3, "blur": 9}, "adjust": false, "glow": false}),
    },
    Style {
        id: "night",
        page: "#10161F",
        border: || json!({"kind": "double", "color": "#D9B35A", "paper": "#10161F", "degrees": true}),
        grid: Some(("#FFFFFF24", 0.25)),
        sheet: None,
        look: || json!({"glow": {"color": "#D9B35A90", "blur": 12}, "shadow": false, "adjust": {"brightness": -22, "contrast": 8, "saturation": -10}}),
    },
    Style {
        id: "bold",
        page: "#E9EDF0",
        border: || json!({"kind": "band", "color": "#FFFFFF", "paper": "#8A96A0", "degrees": false, "width": 7}),
        grid: None,
        sheet: None,
        look: || json!({"shadow": {"color": "#00000098", "x": 4, "y": 5, "blur": 14}, "adjust": false, "glow": false}),
    },
];

/// The styles' ids, in the order a gallery shows them.
pub fn style_ids() -> [&'static str; 6] {
    STYLES.each_ref().map(|s| s.id)
}

/// A frame's ground, as its corners and sides show it, in degrees.
fn frame_extent(map: &rustgis_map::Map, e: &rustgis_map::layout::Element) -> Option<Extent> {
    let ElementKind::MapFrame { center, scale, bearing, pitch, .. } = &e.kind else { return None };
    let cam = rustgis_map::layout::frame_camera(map, *center, *scale, *bearing, *pitch);
    let (w, h) = (e.w * rustgis_map::layout::PT_PER_MM, e.h * rustgis_map::layout::PT_PER_MM);
    let mut out = Extent::EMPTY;
    for i in 0..=4 {
        for j in 0..=4 {
            let at = cam.to_map(w * f64::from(i) / 4.0, h * f64::from(j) / 4.0, w, h);
            if let Some(c) = map.to_lonlat(at).filter(|c| c.x.is_finite() && c.y.is_finite()) {
                out.expand(c);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

fn wide(e: &Extent) -> f64 {
    (e.max_x - e.min_x).max(0.0)
}

fn tall(e: &Extent) -> f64 {
    (e.max_y - e.min_y).max(0.0)
}

/// The polygon layer whose land suits a frame that shows `seen`: of those about its middle and not
/// far larger, the largest; one seen before one that isn't.
fn land_of(map: &rustgis_map::Map, seen: &Extent) -> Option<String> {
    let mid = ((seen.min_x + seen.max_x) / 2.0, (seen.min_y + seen.max_y) / 2.0);
    let size = |e: &Extent| wide(e).max(tall(e));
    map.layers
        .iter()
        .filter(|l| !l.is_raster() && !l.graphics && l.has_geometry(GeometryType::Polygon))
        .map(|l| (l, l.extent()))
        .filter(|(_, e)| {
            let about = e.min_x <= mid.0 && mid.0 <= e.max_x && e.min_y <= mid.1 && mid.1 <= e.max_y;
            about && size(e) >= size(seen) * 0.25
        })
        .map(|(l, e)| {
            let far = size(&e) > size(seen) * 4.0;
            (l, (!far, l.visible, if far { -size(&e) } else { size(&e) }))
        })
        .max_by(|a, b| (a.1.0, a.1.1).cmp(&(b.1.0, b.1.1)).then(a.1.2.total_cmp(&b.1.2)))
        .map(|(l, _)| l.name.clone())
}

pub(in crate::cmd::layout) fn out_of_frame(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let layout = s.project.layouts.get(li).ok_or("open a layout first")?;
    let id = match p.get("element").filter(|v| !v.is_null()) {
        Some(v) => v.as_u64().and_then(|v| u32::try_from(v).ok()).ok_or("element is a map frame's id")?,
        None => layout.main_frame().ok_or("add a map frame to the page first")?,
    };
    let e = layout.element(id).ok_or_else(|| format!("no element {id}"))?;
    unlocked(layout, id)?;
    let ElementKind::MapFrame { map, pitch, shape, .. } = &e.kind else {
        return Err(format!("'{}' isn't a map frame", e.name));
    };
    let asked = ps(p, "style").unwrap_or("atlas").trim().to_ascii_lowercase();
    let sheet = layout.elements.iter().find(|x| x.name == SHEET && matches!(x.kind, ElementKind::Rectangle { .. })).map(|x| x.id);
    if asked == "none" {
        if let Some(sheet) = sheet {
            s.run("layout.update", &json!({"layout": li, "element": sheet, "locked": false}))?;
            s.run("layout.removeElement", &json!({"layout": li, "element": sheet}))?;
        }
        s.run(
            "layout.look",
            &json!({"layout": li, "element": id, "popOut": false, "border": false, "shadow": false, "glow": false, "adjust": false}),
        )?;
        s.run("layout.page", &json!({"layout": li, "color": "#FFFFFF"}))?;
        return Ok(json!({"element": id, "style": "none"}));
    }
    let style =
        STYLES.iter().find(|x| x.id == asked).ok_or_else(|| format!("unknown style '{asked}' ({}, none)", style_ids().join(", ")))?;
    if *pitch != 0.0 {
        return Err("a tilted map can't pop out of its frame: set its pitch to 0 first".into());
    }
    let buffer = match p.get("buffer").filter(|v| !v.is_null()) {
        None => e.look.as_ref().and_then(|l| l.pop_out.as_ref()).and_then(|m| m.layer.as_ref()).map_or(4.0, |l| l.grow),
        Some(v) => v.as_f64().filter(|v| (0.0..=LookMask::LAYER_REACH).contains(v)).ok_or("buffer is 0 to 25 mm")?,
    };
    let round = matches!(shape, FrameShape::Circle | FrameShape::Ellipse | FrameShape::Polygon(_));
    let name = map.clone();
    let mi = s.project.maps.iter().position(|m| m.name.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("no map '{name}'"))?;
    let map = &s.project.maps[mi];
    let seen = frame_extent(map, e).ok_or("the frame's map can't be placed on the Earth")?;
    // The land: the layer named, the one it has, the one that suits, else Cambodia's own.
    let had = e.look.as_ref().and_then(|l| l.pop_out.as_ref()).and_then(|m| m.layer.as_ref()).map(|l| l.name.clone());
    let land = match ps(p, "layer") {
        Some(n) => Some(map.layer_by_name(n).ok_or_else(|| format!("no layer '{n}'"))?.name.clone()),
        None => had.filter(|n| map.layer_by_name(n).is_some()).or_else(|| land_of(map, &seen)),
    };
    let land = match land {
        Some(n) => n,
        None => {
            let mid = ((seen.min_x + seen.max_x) / 2.0, (seen.min_y + seen.max_y) / 2.0);
            if !((102.0..108.0).contains(&mid.0) && (10.0..15.0).contains(&mid.1)) {
                return Err("no polygon layer of land covers this map: add one (a country, provinces, an island), or drag round the land with Pop Out".into());
            }
            let active = s.project.active_map;
            s.project.active_map = mi;
            let added = s
                .run("layer.addDataText", &json!({"fileName": "land.geojson", "text": crate::sample::CAMBODIA_PROVINCES, "name": LAND}))
                .and_then(|_| s.run("layer.visibility", &json!({"layer": LAND, "visible": false})));
            s.project.active_map = active;
            added?;
            LAND.to_string()
        }
    };
    let (pw, ph) = s.project.layouts.get(li).map_or((297.0, 210.0), |l| (l.width, l.height));
    let mut border = (style.border)();
    if border.get("width").is_none() {
        // An atlas's border is about a fiftieth of its page.
        border["width"] = json!(((pw.min(ph) * 0.034) * 10.0).round() / 10.0);
    }
    let line = border["width"].as_f64().unwrap_or(6.0);
    if b(p, "room") != Some(false)
        && let Some(e) = s.project.layouts.get(li).and_then(|l| l.element(id))
    {
        // Room for the border and what runs out past it.
        let room = line + buffer + pw.min(ph) * 0.045;
        let (x0, y0) = (e.x.max(room), e.y.max(room));
        let (x1, y1) = ((e.x + e.w).min(pw - room), (e.y + e.h).min(ph - room));
        if x1 - x0 > pw * 0.2 && y1 - y0 > ph * 0.2 {
            s.run("layout.update", &json!({"layout": li, "element": id, "x": x0, "y": y0, "w": x1 - x0, "h": y1 - y0}))?;
        }
    }
    if b(p, "zoom") != Some(false) {
        let extent = s.project.maps[mi].layer_by_name(&land).map(|l| l.extent()).unwrap_or(Extent::EMPTY);
        // One far larger than what the frame shows (every country of the world) keeps its view.
        if !extent.is_empty() && wide(&extent).max(tall(&extent)) <= wide(&seen).max(tall(&seen)) * 4.0 {
            s.run("layout.frameZoom", &json!({"layout": li, "element": id, "to": "layer", "layer": land}))?;
            // Past the frame by about a twentieth on the sides it fills.
            let map = &s.project.maps[mi];
            let e = s.project.layouts.get(li).and_then(|l| l.element(id)).ok_or("no frame")?;
            if let Some(now) = frame_extent(map, e) {
                let fills = (wide(&extent) / wide(&now).max(1e-9)).max(tall(&extent) / tall(&now).max(1e-9));
                if let Some(ElementKind::MapFrame { scale, .. }) =
                    s.project.layouts.get_mut(li).and_then(|l| l.element_mut(id)).map(|e| &mut e.kind)
                {
                    *scale = (*scale * fills / 1.12).clamp(rustgis_map::layout::MIN_FRAME_SCALE, rustgis_map::layout::MAX_FRAME_SCALE);
                }
            }
        }
    }
    let mut look = (style.look)();
    look["layout"] = json!(li);
    look["element"] = json!(id);
    look["border"] = if round && style.id == "chart" { json!("double") } else { border };
    let out = json!({"layer": {"name": land, "grow": buffer}, "feather": 0});
    look["popOut"] = out;
    s.run("layout.look", &look)?;
    // The frame's own thin line goes, its border being drawn round it.
    s.run("layout.update", &json!({"layout": li, "element": id, "border": {"width": 0}}))?;
    match style.grid {
        Some((color, width)) => {
            let e = s.project.layouts.get(li).and_then(|l| l.element(id)).ok_or("no frame")?;
            let across = frame_extent(&s.project.maps[mi], e).map_or(5.0, |x| wide(&x));
            // About thirty lines across, on whole parts of a degree.
            const STEPS: [f64; 13] =
                [10.0, 5.0, 2.0, 1.0, 0.5, 0.25, 1.0 / 6.0, 1.0 / 12.0, 1.0 / 30.0, 1.0 / 60.0, 1.0 / 120.0, 1.0 / 360.0, 1.0 / 720.0];
            let step = STEPS.iter().copied().find(|s| across / s >= 20.0).unwrap_or(1.0 / 720.0);
            let grid = super::frame::grid_params(
                &json!({"type": "graticule", "step": step, "style": "lines", "color": color, "width": width, "labels": false}),
                Grid::default(),
            )?;
            if let Some(ElementKind::MapFrame { grid: g, .. }) =
                s.project.layouts.get_mut(li).and_then(|l| l.element_mut(id)).map(|e| &mut e.kind)
            {
                *g = Some(grid);
            }
        }
        None => {
            if let Some(ElementKind::MapFrame { grid: g, .. }) =
                s.project.layouts.get_mut(li).and_then(|l| l.element_mut(id)).map(|e| &mut e.kind)
            {
                *g = None;
            }
        }
    }
    s.run("layout.page", &json!({"layout": li, "color": style.page}))?;
    if let Some(sheet) = sheet {
        s.run("layout.update", &json!({"layout": li, "element": sheet, "locked": false}))?;
        s.run("layout.removeElement", &json!({"layout": li, "element": sheet}))?;
    }
    if let Some((kind, strength, size)) = style.sheet {
        let l = s.project.layouts.get_mut(li).ok_or("no layout")?;
        let white = Rgba::rgb(0xFF, 0xFF, 0xFF);
        let sheet =
            l.add(SHEET, (0.0, 0.0, pw, ph), ElementKind::Rectangle { fill: white, outline: white, width: 0.0, radius: 0.0, dash: None });
        s.run(
            "layout.look",
            &json!({"layout": li, "element": sheet, "blend": "multiply", "texture": {"kind": kind, "strength": strength, "size": size}}),
        )?;
        s.run("layout.update", &json!({"layout": li, "element": sheet, "locked": true}))?;
    }
    Ok(json!({"layout": li, "element": id, "layer": land, "style": style.id}))
}

/// What the names of a cover's items begin with, so a cover made again takes their place.
const COVER: &str = "Cover: ";

/// The styles of a cover.
pub const COVERS: [(&str, &str); 3] = [("planet", "From Space"), ("letters", "Map in Letters"), ("mist", "Mist")];

/// A page text's line, in its size.
pub(crate) const LINE: f64 = 1.62;

/// The largest size (points) at which the lines of `text` fit `w` × `h` mm.
fn title_size(text: &str, w: f64, h: f64) -> f64 {
    let lines: Vec<&str> = text.lines().collect();
    let widest = lines.iter().map(|l| rustgis_render::text_width(l, 100.0, true)).fold(1.0f32, f32::max);
    let by_width = w * rustgis_map::layout::PT_PER_MM / f64::from(widest) * 100.0;
    let by_height = h * rustgis_map::layout::PT_PER_MM / (lines.len().max(1) as f64 * LINE);
    (by_width.min(by_height)).clamp(8.0, 400.0)
}

pub(in crate::cmd::layout) fn cover(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let style = ps(p, "style").unwrap_or("planet").trim().to_ascii_lowercase();
    if style != "none" && !COVERS.iter().any(|c| c.0 == style) {
        return Err(format!("unknown cover '{style}' ({}, none)", COVERS.map(|c| c.0).join(", ")));
    }
    let text = |k: &str, most: usize| crate::cmd::within(k, "a cover's text", ps(p, k).unwrap_or("").trim(), most);
    let (title, subtitle, note) = (text("title", 200)?, text("subtitle", 400)?, text("note", 400)?);
    let ink = match ps(p, "color") {
        Some(_) => Some(color(p, "color", Rgba::rgb(0xFB, 0xD7, 0x2B))?),
        None => None,
    };
    let sink = match p.get("sink").filter(|v| !v.is_null()) {
        None => 55.0,
        Some(v) => v.as_f64().filter(|v| (0.0..=100.0).contains(v)).ok_or("sink is 0 to 100")?,
    };
    let layout = s.project.layouts.get_mut(li).ok_or("open a layout first")?;
    // The last title is kept where none is given.
    let was = layout.elements.iter().find(|e| e.name == format!("{COVER}Title")).and_then(|e| match &e.kind {
        ElementKind::Text { text, .. } => Some(text.clone()),
        _ => None,
    });
    layout.elements.retain(|e| !e.name.starts_with(COVER));
    let (w, h) = (layout.width, layout.height);
    if style == "none" {
        if let Some(e) = layout.main_frame().and_then(|id| layout.element_mut(id)) {
            e.look = None;
        }
        return Ok(json!({"layout": li, "style": "none"}));
    }
    let title = if title.is_empty() { was.unwrap_or_else(|| "MAP\nTITLE".to_string()) } else { title };
    let frame = match layout.main_frame() {
        Some(id) => id,
        None => {
            s.run("layout.addFrame", &json!({"layout": li, "x": 0, "y": 0, "w": w, "h": h}))?;
            s.project.layouts.get(li).and_then(Layout::main_frame).ok_or("no map frame was made")?
        }
    };
    unlocked(s.project.layouts.get(li).ok_or("no layout")?, frame)?;
    // The map over the whole page (its scale kept to what it shows across), under everything.
    let old = s.project.layouts.get(li).and_then(|l| l.element(frame)).map_or(w, |e| e.w.max(1.0));
    s.run("layout.update", &json!({"layout": li, "element": frame, "x": 0, "y": 0, "w": w, "h": h, "border": {"width": 0}}))?;
    if let Some(ElementKind::MapFrame { scale, grid, .. }) =
        s.project.layouts.get_mut(li).and_then(|l| l.element_mut(frame)).map(|e| &mut e.kind)
    {
        *scale = (*scale * old / w).clamp(rustgis_map::layout::MIN_FRAME_SCALE, rustgis_map::layout::MAX_FRAME_SCALE);
        *grid = None;
    }
    s.run("layout.look", &json!({"layout": li, "element": frame, "reset": true}))?;
    s.run("layout.arrange", &json!({"layout": li, "element": frame, "to": "back"}))?;
    let mut items = Vec::new();
    let clear = Rgba([0xFF, 0xFF, 0xFF, 0]);
    let mut add =
        |s: &mut Session, name: &str, at: (f64, f64, f64, f64), kind: ElementKind, look: Value, lock: bool| -> Result<u32, String> {
            let l = s.project.layouts.get_mut(li).ok_or("no layout")?;
            let id = l.add(format!("{COVER}{name}"), at, kind);
            let mut look = look;
            (look["layout"], look["element"]) = (json!(li), json!(id));
            s.run("layout.look", &look)?;
            if lock {
                s.run("layout.update", &json!({"layout": li, "element": id, "locked": true}))?;
            }
            items.push(id);
            Ok(id)
        };
    let sheet = || ElementKind::Rectangle { fill: clear, outline: clear, width: 0.0, radius: 0.0, dash: None };
    let words = |t: &str, size: f64, c: Rgba, bold: bool, align: TextAlign, spacing: f64| {
        let mut k = ElementKind::text(t, size, c, bold);
        if let ElementKind::Text { align: a, line_spacing, .. } = &mut k {
            *a = align;
            *line_spacing = spacing;
        }
        k
    };
    let page = (0.0, 0.0, w, h);
    let m = w * 0.05;
    let small = (w.min(h) * 0.085).clamp(9.0, 60.0);
    let shade = json!({"shadow": {"color": "#000000A8", "x": 1.5, "y": 2, "blur": 7}});
    let main = match style.as_str() {
        "planet" => {
            let ink = ink.unwrap_or(Rgba::rgb(0xFB, 0xD7, 0x2B));
            s.run("layout.look", &json!({"layout": li, "element": frame, "adjust": {"saturation": 28, "contrast": 14}}))?;
            add(s, "Sparks", page, sheet(), json!({"light": {"kind": "sparks", "strength": 75, "size": 35}, "blend": "screen"}), true)?;
            add(
                s,
                "Planet's Edge",
                page,
                sheet(),
                json!({"light": {"kind": "atmosphere", "strength": 85, "size": 45, "angle": 285}}),
                true,
            )?;
            let (tw, th) = (w - 2.0 * m, h * 0.56);
            let size = title_size(&title, tw, th);
            let lines = title.lines().count().max(1) as f64;
            let high = size * lines * LINE / rustgis_map::layout::PT_PER_MM;
            let top = h * 0.10;
            let id = add(
                s,
                "Title",
                (m, top, tw, high),
                words(&title, size, ink, true, TextAlign::Left, 1.0),
                json!({"shadow": {"color": "#062018C8", "x": 6, "y": 9, "blur": 20}, "bevel": {"depth": 1.6, "strength": 60, "angle": 315}, "sink": sink}),
                false,
            )?;
            if !subtitle.is_empty() {
                add(
                    s,
                    "Subtitle",
                    (m, top + high + h * 0.03, w * 0.5, h * 0.2),
                    words(&subtitle, small, ink, true, TextAlign::Left, 1.0),
                    shade.clone(),
                    false,
                )?;
            }
            let star = h * 0.16;
            add(
                s,
                "Flare",
                (m + tw * 0.13 - star / 2.0, top + size * 0.08 - star / 2.0, star, star),
                sheet(),
                json!({"light": {"kind": "flare", "strength": 85, "size": 40}, "blend": "screen"}),
                false,
            )?;
            id
        }
        "letters" => {
            let ink = ink.unwrap_or(Rgba::rgb(0x14, 0x24, 0x30));
            s.run("layout.page", &json!({"layout": li, "color": "#F4EEE1"}))?;
            let (tw, th) = (w - 2.0 * m, h * 0.68);
            let size = title_size(&title, tw, th);
            let high = size * title.lines().count().max(1) as f64 * LINE / rustgis_map::layout::PT_PER_MM;
            let id = add(
                s,
                "Title",
                (m, h * 0.09, tw, high),
                words(&title, size, ink, true, TextAlign::Center, 1.0),
                json!({"shadow": {"color": "#00000060", "x": 3, "y": 4, "blur": 12}}),
                false,
            )?;
            // The map over the letters, showing only where they are.
            s.run("layout.arrange", &json!({"layout": li, "element": frame, "to": "front"}))?;
            s.run("layout.look", &json!({"layout": li, "element": frame, "clip": true, "adjust": {"saturation": 20, "contrast": 12}, "innerShadow": {"color": "#00000078", "x": 1.5, "y": 2, "blur": 6}}))?;
            if !subtitle.is_empty() {
                add(
                    s,
                    "Subtitle",
                    (m, h * 0.09 + high + h * 0.03, tw, h * 0.16),
                    words(&subtitle, small, ink, false, TextAlign::Center, 1.0),
                    json!({}),
                    false,
                )?;
            }
            add(
                s,
                "Paper",
                page,
                ElementKind::Rectangle { fill: Rgba::rgb(0xFF, 0xFF, 0xFF), outline: clear, width: 0.0, radius: 0.0, dash: None },
                json!({"blend": "multiply", "texture": {"kind": "paper", "strength": 55, "size": 45}}),
                true,
            )?;
            id
        }
        _ => {
            let ink = ink.unwrap_or(Rgba::rgb(0xFF, 0xFF, 0xFF));
            s.run("layout.look", &json!({"layout": li, "element": frame, "adjust": {"contrast": 10, "warmth": -12}}))?;
            let white = Rgba::rgb(0xFF, 0xFF, 0xFF);
            add(
                s,
                "Mist",
                (0.0, h * 0.5, w, h * 0.5),
                ElementKind::Rectangle { fill: white, outline: clear, width: 0.0, radius: 0.0, dash: None },
                json!({"mask": {"marks": [{"shape": "rectangle", "x": -60, "y": h * 0.78, "w": w + 120.0, "h": h}], "feather": 38}}),
                true,
            )?;
            add(
                s,
                "Dark Corners",
                page,
                sheet(),
                json!({"light": {"kind": "vignette", "strength": 55, "size": 45}, "blend": "multiply"}),
                true,
            )?;
            let (tw, th) = (w - 2.0 * m, h * 0.5);
            let size = title_size(&title, tw, th);
            let high = size * title.lines().count().max(1) as f64 * LINE / rustgis_map::layout::PT_PER_MM;
            let id = add(
                s,
                "Title",
                (m, h * 0.14, tw, high),
                words(&title, size, ink, true, TextAlign::Center, 1.0),
                json!({"shadow": {"color": "#00000078", "x": 2, "y": 5, "blur": 18}, "sink": sink}),
                false,
            )?;
            if !subtitle.is_empty() {
                add(
                    s,
                    "Subtitle",
                    (m, h * 0.84, tw, h * 0.12),
                    words(&subtitle, small, Rgba::rgb(0x1E, 0x2C, 0x38), true, TextAlign::Center, 1.0),
                    json!({}),
                    false,
                )?;
            }
            id
        }
    };
    if !note.is_empty() {
        let c = if style == "letters" { Rgba::rgb(0x14, 0x24, 0x30) } else { Rgba::rgb(0xFF, 0xFF, 0xFF) };
        let look = if style == "letters" { json!({}) } else { shade };
        let at = if style == "planet" { (w * 0.62, h * 0.05, w * 0.34, h * 0.2) } else { (w * 0.62, h * 0.93, w * 0.35, h * 0.06) };
        add(s, "Note", at, words(&note, small * 0.62, c, true, TextAlign::Right, 1.0), look, false)?;
    }
    Ok(json!({"layout": li, "style": style, "element": main, "frame": frame, "items": items}))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use serde_json::json;

    #[test]
    fn a_cover_is_made_changed_and_taken_off() {
        let mut s = Session::new(crate::Project::default());
        s.run("layout.new", &json!({"template": "blank"})).unwrap();
        s.run("layout.addFrame", &json!({"x": 0, "y": 0, "w": 100, "h": 100})).unwrap();
        for (style, _) in super::COVERS {
            s.run("layout.cover", &json!({"style": style, "title": "Atlas", "note": "Phnom Penh"})).unwrap();
            let names: Vec<&str> = s.project.layouts[0].elements.iter().map(|e| e.name.as_str()).collect();
            assert_eq!(names.iter().filter(|n| **n == "Cover: Title").count(), 1, "{style}: {names:?}");
        }
        s.run("layout.cover", &json!({"style": "none"})).unwrap();
        assert!(s.project.layouts[0].elements.iter().all(|e| !e.name.starts_with("Cover: ")));
        assert!(s.run("layout.cover", &json!({"style": "x"})).is_err());
    }

    #[test]
    fn the_land_runs_out_of_its_frame_and_back() {
        let mut s = Session::new(crate::Project::default());
        let land = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {}, "geometry":
            {"type": "Polygon", "coordinates": [[[103, 10], [107, 10], [107, 15], [103, 15], [103, 10]]]}}]});
        let dir = std::env::temp_dir().join(format!("khgis-pop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shore.geojson");
        std::fs::write(&path, land.to_string()).unwrap();
        s.run("layer.addData", &json!({"path": path.display().to_string()})).unwrap();
        s.run("layout.new", &json!({"template": "blank"})).unwrap();
        s.run("layout.addFrame", &json!({"x": 15, "y": 15, "w": 150, "h": 150})).unwrap();
        for style in super::style_ids() {
            s.run("layout.outOfFrame", &json!({"style": style, "layer": "shore"})).unwrap();
        }
        let look = |s: &Session| {
            s.project.layouts[0]
                .elements
                .iter()
                .find(|e| matches!(e.kind, rustgis_map::layout::ElementKind::MapFrame { .. }))
                .and_then(|e| e.look.clone())
        };
        s.run("layout.outOfFrame", &json!({"style": "atlas", "layer": "shore"})).unwrap();
        assert!(look(&s).is_some_and(|l| l.border.is_some() && l.pop_out.is_some()));
        s.run("layout.outOfFrame", &json!({"style": "none"})).unwrap();
        assert!(look(&s).is_none_or(|l| l.border.is_none() && l.pop_out.is_none()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
