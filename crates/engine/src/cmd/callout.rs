//! Glass styles: points as glassy orbs (`layer.orbs`), and callouts, a shaded see-through ring
//! round a place so it stands out of the map without hiding it: round a layer's polygons
//! (`layer.callout`), drawn on the map (`graphics.callout`) or on a page (`layout.callout`).
//!
//! Made of what a user sets by hand (a marker, an outline, a fading fill, a glow and a shadow), so
//! each part can be changed after, and Undo and saving take them as they take those.

use rustgis_data::GeometryType;
use rustgis_map::effects::DropShadow;
use rustgis_map::fills::{FillLayer, FillPattern};
use rustgis_map::{Marker, Renderer, Rgba};
use serde_json::{Value, json};

use super::layer::show_fill;
use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// The ready colours of the orbs: name and colour.
pub const ORB_COLORS: [(&str, &str); 10] = [
    ("Blue", "#1F6FD6"),
    ("Sky", "#0EA5C6"),
    ("Green", "#22A652"),
    ("Lime", "#8BBF1F"),
    ("Amber", "#F59E0B"),
    ("Orange", "#F0662A"),
    ("Red", "#E0303A"),
    ("Pink", "#E84393"),
    ("Violet", "#8250DF"),
    ("Slate", "#51617A"),
];

/// The orbs' size where the layer's points are smaller (points): what their light shows from.
const ORB_SIZE: f32 = 18.0;

/// A callout's look: its word, its name, its ring and what is round and in it.
pub struct Callout {
    pub id: &'static str,
    pub name: &'static str,
    /// Its line's colour and width (points).
    ring: ([u8; 4], f32),
    /// The band just inside its line: colour and width (points).
    band: ([u8; 4], f32),
    /// The shade spreading from it on both sides, and the shadow it throws: opacity, then points.
    glow: (u8, f32),
    shadow: (u8, f32, f32),
}

impl Callout {
    pub const ALL: [Callout; 4] = [
        Callout {
            id: "ring",
            name: "Shaded ring",
            ring: ([255, 255, 255, 255], 2.2),
            band: ([255, 255, 255, 150], 7.0),
            glow: (120, 12.0),
            shadow: (120, 4.0, 9.0),
        },
        Callout {
            id: "lens",
            name: "Lens",
            ring: ([255, 255, 255, 235], 1.6),
            band: ([255, 255, 255, 215], 26.0),
            glow: (90, 9.0),
            shadow: (150, 6.0, 14.0),
        },
        Callout {
            id: "hollow",
            name: "Sunken",
            ring: ([255, 255, 255, 230], 1.4),
            band: ([0, 0, 0, 135], 18.0),
            glow: (0, 0.0),
            shadow: (70, 1.5, 4.0),
        },
        Callout {
            id: "soft",
            name: "Soft shade",
            ring: ([0, 0, 0, 70], 0.8),
            band: ([0, 0, 0, 110], 14.0),
            glow: (130, 16.0),
            shadow: (0, 0.0, 0.0),
        },
    ];

    pub fn from_id(id: &str) -> Option<&'static Callout> {
        const ALL: &[Callout] = &Callout::ALL;
        ALL.iter().find(|c| c.id.eq_ignore_ascii_case(id.trim()))
    }

    /// Its line's own colour.
    pub fn ring_color(&self) -> Rgba {
        Rgba(self.ring.0)
    }

    /// Its band's own colour, at the edge.
    pub fn band_color(&self) -> Rgba {
        Rgba(self.band.0)
    }

    /// How dark its shade is, 0 to 255.
    pub fn shades(&self) -> f32 {
        f32::from(self.glow.0.max(self.shadow.0))
    }

    /// Its line, its band, its glow and its shadow, `scale` times as large; its light parts in
    /// `color` where one is given.
    fn parts(&self, color: Option<Rgba>, scale: f32) -> ((Rgba, f32), FillLayer, Option<DropShadow>, Option<DropShadow>) {
        let tinted = |c: [u8; 4]| match color.filter(|_| c[0] > 0) {
            Some(to) => to.with_alpha(c[3]),
            None => Rgba(c),
        };
        let dark = |a: u8, x: f32, blur: f32| {
            (a > 0).then(|| {
                DropShadow { color: Rgba::new(0, 0, 0, a), offset_x: x * 0.6 * scale, offset_y: x * scale, blur: blur * scale }.clamped()
            })
        };
        let band = FillLayer { color: Some(tinted(self.band.0)), pattern: FillPattern::Solid, fade: Some(self.band.1 * scale) }.clamped();
        (
            (tinted(self.ring.0), self.ring.1 * scale),
            band,
            dark(self.glow.0, 0.0, self.glow.1),
            dark(self.shadow.0, self.shadow.1, self.shadow.2),
        )
    }
}

/// The callout a polygon layer has, if it is one: its style, its light parts' colour (`None`: the
/// style's own) and its size.
pub fn of(l: &rustgis_map::Layer) -> Option<(&'static Callout, Option<Rgba>, f32)> {
    let [band] = l.fill_layers.as_slice() else { return None };
    let (ink, reach) = (band.color?, band.fade?);
    const ALL: &[Callout] = &Callout::ALL;
    ALL.iter().find_map(|c| {
        let size = reach / c.band.1;
        let color = (c.band.0[0] > 0 && [ink.r(), ink.g(), ink.b()] != [255; 3]).then(|| ink.with_alpha(255));
        let (_, made, glow, shadow) = c.parts(color, size);
        let near = |a: Option<DropShadow>, b: Option<DropShadow>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => a.color == b.color && (a.blur - b.blur).abs() < 0.1 && (a.offset_y - b.offset_y).abs() < 0.1,
            _ => false,
        };
        (made.color == band.color && near(glow, l.draw_extras.glow) && near(shadow, l.shadow)).then_some((c, color, size))
    })
}

pub fn commands() -> Vec<C> {
    vec![
        C::new("layer.orbs", "Glassy Orbs", "Style › Drawing", orbs).roles(&[]).effects(crate::policy::Effects::NONE).when(super::need_feature_layer).params(
            r##"{"layer"?, "on"?: bool (default true: the points as balls of coloured glass, with their reflections and a see-through shadow; false: circles again), "color"?: "#RRGGBB" (every orb's; default: each symbol's or class's own fill), "size"?: points (default: as they are, small ones made 18)}"##,
        ),
        C::new("layer.callout", "Callout", "Style › Drawing", callout).roles(&[]).effects(crate::policy::Effects::NONE).when(super::need_feature_layer).params(
            r##"{"layer"? (polygons, or callouts drawn on the map), "style"?: "ring" (default: a shaded ring, white inside)|"lens" (glass, lit at its edge)|"hollow" (sunk into the map)|"soft" (shade alone)|"none" (each polygon see-through with a shaded ring round it; none: its fill again), "color"?: "#RRGGBB" (its ring's), "size"?: 0.3 to 4 (how large its ring and shade are, of the usual)}"##,
        ),
        C::new("graphics.callout", "Draw Callout", "Edit › Graphics", drawn).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"shape"?: "circle" (default)|"ellipse"|"rectangle" (its corners round)|"polygon"|"lasso", "points": [[lon, lat], …] (as graphics.add's), "style"?: "ring"|"lens"|"hollow"|"soft" (as layer.callout's; default: as the last ones drawn; the callouts drawn share one layer of their style), "color"?: "#RRGGBB", "size"?: 0.3 to 4, "frame"?: "mercator"|"view" (as graphics.add's)}"##,
        ),
        C::new("layout.callout", "Callout", "Layout › Design", on_page).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layout"?, "shape"?: "circle" (default)|"ellipse"|"rectangle" (its corners round), "x"?, "y"?, "w"?, "h"?: mm (default: in the middle of the page), "style"?: "ring"|"lens"|"hollow"|"soft" (as layer.callout's), "color"?: "#RRGGBB", "size"?: 0.3 to 4, "blend"?: a blend mode, as layout.look's (softLight mixes it into the map)} → the element, a drawn path to reshape"##,
        ),
    ]
}

/// The style, colour and size a callout command asks for.
fn asked(s: &Session, p: &Value) -> Result<(&'static Callout, Option<Rgba>, f32), String> {
    let word = ps(p, "style").unwrap_or("ring");
    let c = Callout::from_id(word).ok_or_else(|| format!("unknown callout '{word}' ({}, none)", Callout::ALL.map(|c| c.id).join(", ")))?;
    let size = match p.get("size") {
        None | Some(Value::Null) => 1.0,
        Some(v) => v.as_f64().filter(|v| (0.3..=4.0).contains(v)).ok_or("size is 0.3 to 4")? as f32,
    };
    Ok((c, s.get_color(p, "color")?, size))
}

fn orbs(s: &mut Session, p: &Value) -> CmdResult {
    let on = b(p, "on").unwrap_or(true);
    let color = s.get_color(p, "color")?;
    let size = f(p, "size").filter(|v| v.is_finite()).map(|v| v.clamp(1.0, 80.0) as f32);
    let id = s.layer_id(p)?;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Point || l.graphics {
        return Err("orbs are for point layers".into());
    }
    if on {
        // Stacked marks would be drawn in the orbs' place.
        l.line_strokes.clear();
        match &mut l.renderer {
            Renderer::Unique { class_strokes, other_strokes, .. } => {
                class_strokes.clear();
                other_strokes.clear();
            }
            Renderer::Graduated { class_strokes, .. } => class_strokes.clear(),
            _ => {}
        }
    }
    // Sizes told apart (by class or by value) stay in proportion.
    let mut least = f32::MAX;
    l.renderer.map_symbols(|y| least = least.min(y.size.max(0.1)));
    let by_size = matches!(l.renderer, Renderer::Graduated { .. } | Renderer::Proportional { .. });
    let grow = if by_size { (10.0 / least).max(1.0) } else { 1.0 };
    l.renderer.map_symbols(|y| {
        if !on {
            if y.marker == Marker::Orb {
                y.marker = Marker::Circle;
            }
            return;
        }
        y.marker = Marker::Orb;
        show_fill(y);
        if let Some(c) = color {
            y.fill = c;
        }
        y.size = match size {
            Some(v) => v,
            None if by_size => (y.size * grow).min(80.0),
            None => y.size.max(ORB_SIZE),
        };
    });
    Ok(json!({"layer": id, "orbs": on}))
}

fn callout(s: &mut Session, p: &Value) -> CmdResult {
    let none = ps(p, "style").is_some_and(|v| v.trim().eq_ignore_ascii_case("none"));
    let asked = if none { None } else { Some(asked(s, p)?) };
    let id = s.layer_id(p)?;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    if l.is_raster() || !(l.has_geometry(GeometryType::Polygon) || (l.graphics && !l.fill_layers.is_empty())) {
        return Err("callouts are for polygon layers; draw one on the map with graphics.callout".into());
    }
    if l.graphics {
        // Callouts drawn on the map: each keeps its line in its own row.
        let look = asked.map(|(c, color, size)| (c, c.parts(color, size)));
        l.fill_layers = look.iter().map(|(_, p)| p.1).collect();
        l.shadow = look.as_ref().and_then(|(_, p)| p.3);
        l.draw_extras.glow = look.as_ref().and_then(|(_, p)| p.2);
        if let Some((_, ((ink, width), ..))) = &look {
            let at = (l.dataset.field_index("outline"), l.dataset.field_index("width"));
            for row in 0..l.dataset.features.len() {
                if let Some(i) = at.0 {
                    l.dataset.features.set_value(row, i, rustgis_data::Value::Text(ink.hex8()));
                }
                if let Some(i) = at.1 {
                    l.dataset.features.set_value(row, i, rustgis_data::Value::Float(f64::from(*width)));
                }
            }
        }
        l.touch_geometry();
        return Ok(json!({"layer": id, "style": look.map_or("none", |(c, _)| c.id)}));
    }
    l.no_fill = None;
    l.hidden_fills = None;
    if let Renderer::Unique { class_fills, other_fills, .. } = &mut l.renderer {
        class_fills.clear();
        other_fills.clear();
    } else if let Renderer::Graduated { class_fills, .. } = &mut l.renderer {
        class_fills.clear();
    }
    let Some((c, color, size)) = asked else {
        l.fill_layers.clear();
        (l.shadow, l.draw_extras.glow) = (None, None);
        l.renderer.map_symbols(|y| {
            show_fill(y);
            y.fill = y.fill.with_alpha(255);
        });
        return Ok(json!({"layer": id, "style": "none"}));
    };
    let ((ink, width), band, glow, shadow) = c.parts(color, size);
    // The fill's colour is kept under the band, unseen: `none` brings it back.
    l.fill_layers = vec![band];
    l.renderer.map_symbols(|y| (y.stroke, y.stroke_width) = (ink, width));
    l.outline_dash = None;
    (l.shadow, l.draw_extras.glow) = (shadow, glow);
    Ok(json!({"layer": id, "style": c.id}))
}

fn drawn(s: &mut Session, p: &Value) -> CmdResult {
    // With nothing said, as the last ones drawn are.
    let said = ["style", "color", "size"].iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()));
    let map = s.map();
    let last = map.layers.iter().find(|l| Some(l.id) == s.active_layer && l.graphics).into_iter().chain(&map.layers);
    let last = last.filter(|l| l.graphics && !said).find_map(of);
    let (c, color, size) = match last {
        Some(kept) => kept,
        None => asked(s, p)?,
    };
    let shape = ps(p, "shape").unwrap_or("circle").trim().to_ascii_lowercase();
    if !["circle", "ellipse", "rectangle", "polygon", "lasso"].contains(&shape.as_str()) {
        return Err(format!("unknown shape '{shape}' (circle, ellipse, rectangle, polygon, lasso)"));
    }
    let ((ink, width), band, glow, shadow) = c.parts(color, size);
    let area = super::graphics::callout_shape(s, p, &shape)?;
    // Callouts of one style share a layer: a layer's shade is all its graphics'.
    let name = format!("Callouts ({})", c.name);
    let found = s
        .map()
        .layers
        .iter()
        .find(|l| l.graphics && of(l).is_some_and(|(o, tint, large)| std::ptr::eq(o, c) && tint == color && (large - size).abs() < 0.01))
        .map(|l| l.id);
    let id = match found {
        Some(id) => id,
        None => super::graphics::new_layer(s, &name),
    };
    if let Some(l) = s.map_mut().layer_mut(id) {
        (l.shadow, l.draw_extras.glow) = (shadow, glow);
        l.fill_layers = vec![band];
    }
    let row = super::graphics::push_area(s, id, area, (ink, width))?;
    Ok(json!({"layer": id, "row": row, "style": c.id}))
}

fn on_page(s: &mut Session, p: &Value) -> CmdResult {
    let (c, color, size) = asked(s, p)?;
    let i = super::layout::index(s, p)?;
    let page = s.project.layouts.get(i).ok_or("open a layout first")?;
    let side = page.width.min(page.height) * 0.3;
    let shape = ps(p, "shape").unwrap_or("circle").trim().to_ascii_lowercase();
    let tall = match shape.as_str() {
        "circle" => side,
        "ellipse" | "rectangle" => side * 0.7,
        o => return Err(format!("unknown shape '{o}' (circle, ellipse, rectangle)")),
    };
    let mm = |k: &str, d: f64| f(p, k).filter(|v| v.is_finite()).unwrap_or(d);
    let w = mm("w", side).clamp(2.0, 5000.0);
    let h = if shape == "circle" { mm("h", w) } else { mm("h", if p.get("w").is_some_and(|v| !v.is_null()) { w * 0.7 } else { tall }) };
    let h = h.clamp(2.0, 5000.0);
    let (x, y) = (mm("x", (page.width - w) / 2.0), mm("y", (page.height - h) / 2.0));
    // Each corner turned in a quarter circle: the whole side for an ellipse.
    let (rx, ry) = if shape == "rectangle" { (w.min(h) * 0.16, w.min(h) * 0.16) } else { (w / 2.0, h / 2.0) };
    let k = 0.552_284_75;
    let node = |at: (f64, f64), into: (f64, f64), out: (f64, f64)| json!({"x": x + at.0, "y": y + at.1, "in": [x + at.0 + into.0, y + at.1 + into.1], "out": [x + at.0 + out.0, y + at.1 + out.1]});
    let still = (0.0, 0.0);
    let mut nodes = Vec::new();
    let sides: [((f64, f64), (f64, f64), (f64, f64), (f64, f64)); 4] = [
        ((rx, 0.0), (-rx * k, 0.0), (w - rx, 0.0), (rx * k, 0.0)),
        ((w, ry), (0.0, -ry * k), (w, h - ry), (0.0, ry * k)),
        ((w - rx, h), (rx * k, 0.0), (rx, h), (-rx * k, 0.0)),
        ((0.0, h - ry), (0.0, ry * k), (0.0, ry), (0.0, -ry * k)),
    ];
    for (from, into, to, out) in sides {
        if (from.0 - to.0).hypot(from.1 - to.1) < 1e-6 {
            nodes.push(node(from, into, out));
        } else {
            nodes.push(node(from, into, still));
            nodes.push(node(to, still, out));
        }
    }
    let ((ink, width), band, glow, shadow) = c.parts(color, size);
    let soft = |d: Option<DropShadow>| d.map(|d| json!({"color": d.color.hex8(), "x": d.offset_x, "y": d.offset_y, "blur": d.blur}));
    let blend = p.get("blend").cloned().unwrap_or(Value::Null);
    let made = s.run(
        "layout.addPath",
        &json!({"layout": i, "nodes": nodes, "closed": true, "fill": null, "name": "Callout",
            "fills": [{"color": band.color.map(|c| c.hex8()), "fade": band.fade}],
            "strokes": [{"color": ink.hex8(), "width": width}]}),
    )?;
    s.run("layout.look", &json!({"layout": i, "element": made["element"], "glow": soft(glow), "shadow": soft(shadow), "blend": blend}))?;
    Ok(json!({"element": made["element"], "style": c.id}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> Session {
        Session::new(crate::sample::world_project())
    }

    #[test]
    fn points_become_orbs_in_their_own_colours_and_circles_again() {
        let mut s = world();
        s.run("layer.symbology", &json!({"layer": "Cities", "type": "single"})).unwrap();
        s.run("layer.orbs", &json!({"layer": "Cities", "color": "#1F6FD6"})).unwrap();
        let y = s.map().layer_by_name("Cities").unwrap().renderer.base_symbol();
        assert_eq!((y.marker, y.fill), (Marker::Orb, Rgba::rgb(0x1F, 0x6F, 0xD6)));
        assert!(y.size >= ORB_SIZE);
        let v = serde_json::to_value(&s.project).unwrap();
        assert!(v["requires"].as_array().is_some_and(|r| r.contains(&json!("glass-styles"))), "{}", v["requires"]);
        // By size, each class keeps its step, and its colour.
        s.run("layer.symbology", &json!({"layer": "Cities", "type": "graduated", "field": "pop_max", "classes": 4})).unwrap();
        s.run("layer.orbs", &json!({"layer": "Cities"})).unwrap();
        let Renderer::Graduated { symbols, .. } = &s.map().layer_by_name("Cities").unwrap().renderer else { panic!() };
        assert!(symbols.iter().all(|y| y.marker == Marker::Orb && y.size >= 9.9));
        assert!(symbols.windows(2).all(|w| w[0].fill != w[1].fill));
        s.run("layer.orbs", &json!({"layer": "Cities", "on": false})).unwrap();
        assert!(!s.map().layer_by_name("Cities").unwrap().renderer.has_orbs());
        // The marker command knows it by name too.
        s.run("layer.marker", &json!({"layer": "Cities", "shape": "orb"})).unwrap();
        assert!(s.map().layer_by_name("Cities").unwrap().renderer.has_orbs());
        assert!(s.run("layer.orbs", &json!({"layer": "Countries"})).unwrap_err().contains("point"));
    }

    #[test]
    fn callouts_are_put_round_polygons_drawn_on_the_map_and_set_on_a_page() {
        let mut s = world();
        for c in &Callout::ALL {
            s.run("layer.callout", &json!({"layer": "Countries", "style": c.id, "size": 1.5})).unwrap();
            let l = s.map().layer_by_name("Countries").unwrap();
            assert_eq!(l.fill_layers.len(), 1, "{}", c.id);
            assert!(l.shadow.is_some() || l.draw_extras.glow.is_some());
        }
        s.run("layer.callout", &json!({"layer": "Countries", "style": "none"})).unwrap();
        let l = s.map().layer_by_name("Countries").unwrap();
        assert!(l.fill_layers.is_empty() && l.shadow.is_none() && l.draw_extras.glow.is_none());
        assert!(l.renderer.base_symbol().fill.a() == 255);
        assert!(s.run("layer.callout", &json!({"layer": "Countries", "style": "x"})).unwrap_err().contains("ring"));
        // Two of one style share a layer, another style has its own.
        let add = |s: &mut Session, shape: &str, style: &str| {
            s.run("graphics.callout", &json!({"shape": shape, "style": style, "points": [[100, 10], [106, 15]]})).unwrap()
        };
        let (a, b, c) = (add(&mut s, "circle", "ring"), add(&mut s, "rectangle", "ring"), add(&mut s, "ellipse", "lens"));
        assert_eq!((a["layer"] == b["layer"], a["layer"] == c["layer"]), (true, false));
        // On a page, a path with its shade.
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        for (shape, nodes) in [("circle", 4), ("rectangle", 8)] {
            let v = s.run("layout.callout", &json!({"shape": shape, "x": 20, "y": 30, "w": 60, "blend": "softLight"})).unwrap();
            let id = v["element"].as_u64().unwrap() as u32;
            let e = s.project.layouts[0].element(id).unwrap();
            let rustgis_map::layout::ElementKind::Path(path) = &e.kind else { panic!() };
            assert_eq!(path.nodes.len(), nodes);
            assert!((e.x - 20.0).abs() < 0.01 && (e.w - 60.0).abs() < 0.01, "{} {}", e.x, e.w);
            assert!(e.look.as_ref().is_some_and(|l| l.glow.is_some() && l.shadow.is_some()));
        }
    }
}
