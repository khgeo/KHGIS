//! Drawn paths on a layout: `layout.addPath` and `layout.setPath`, the Pen, Pencil, Polygon and
//! Star tools' commands. Nodes are given on the page (mm) and kept in the element's box.

use rustgis_map::effects::{Blend, DropShadow};
use rustgis_map::layout::{DrawnPath, ElementKind, PathBrush, PathEffects, PathNode, PathStroke};
use rustgis_map::symbology::{LineCap, LineJoin};
use serde_json::{Value, json};

use super::*;

fn pair(v: &Value) -> Option<[f64; 2]> {
    let a = v.as_array()?;
    match (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64)) {
        (Some(x), Some(y)) if a.len() == 2 && x.is_finite() && y.is_finite() && x.abs() <= 5000.0 && y.abs() <= 5000.0 => Some([x, y]),
        _ => None,
    }
}

/// The nodes `nodes` gives, on the page: each [x, y] or {"x", "y", "in"?: [x, y], "out"?: [x, y]}.
fn page_nodes(p: &Value) -> Result<Option<Vec<PathNode>>, String> {
    let bad = || {
        "nodes is a list of [x, y] or {\"x\", \"y\", \"in\"?: [x, y], \"out\"?: [x, y]} in millimetres on the page, up to 5000".to_string()
    };
    let Some(list) = p.get("nodes").filter(|v| !v.is_null()) else { return Ok(None) };
    let list = list.as_array().ok_or_else(bad)?;
    if list.len() > rustgis_map::layout::MAX_PATH_NODES {
        return Err(format!("a path has at most {} nodes", rustgis_map::layout::MAX_PATH_NODES));
    }
    let nodes = list
        .iter()
        .map(|v| {
            if let Some([x, y]) = pair(v) {
                return Ok(PathNode::corner(x, y));
            }
            let o = v.as_object().ok_or_else(bad)?;
            let num = |k: &str| o.get(k).and_then(Value::as_f64).filter(|n| n.is_finite() && n.abs() <= 5000.0);
            let handle = |k: &str| match o.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(h) => pair(h).map(Some).ok_or_else(bad),
            };
            Ok(PathNode {
                x: num("x").ok_or_else(bad)?,
                y: num("y").ok_or_else(bad)?,
                handle_in: handle("in")?,
                handle_out: handle("out")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Some(nodes))
}

/// One stroke from `o`: its color, width, dash, cap, join, head and ticks, `base`'s where not given.
fn stroke_of(o: &Value, base: &PathStroke) -> Result<PathStroke, String> {
    let cap = match o.get("cap").filter(|v| !v.is_null()) {
        Some(v) => v.as_str().and_then(LineCap::from_code).ok_or("cap is round, flat or square")?,
        None => base.cap,
    };
    let join = match o.get("join").filter(|v| !v.is_null()) {
        Some(v) => v.as_str().and_then(LineJoin::from_code).ok_or("join is round, miter or bevel")?,
        None => base.join,
    };
    let ticks = match o.get("ticks") {
        None => base.ticks,
        Some(Value::Null) => None,
        Some(v) => Some(pair(v).filter(|t| t[0] > 0.0 && t[1] > 0.0).ok_or("ticks is [spacing, length] in millimetres, or null")?),
    };
    let brush = match o.get("brush") {
        None => base.brush,
        Some(Value::Null) => None,
        Some(v) => Some(v.as_str().and_then(PathBrush::from_code).ok_or("brush is nib, taper, grow or dry, or null for a plain line")?),
    };
    Ok(PathStroke {
        brush,
        color: color(o, "color", base.color)?,
        width: shape_width(o, base.width)?.clamp(0.0, 50.0),
        dash: element_dash(o)?.unwrap_or(base.dash),
        cap,
        join,
        head: line_head(o, base.head)?,
        ticks,
    })
}

/// The strokes `p` gives: a list in `strokes` (each over the one in its place before), or one from
/// its own color, width, dash, cap, join, head and ticks over `base`'s first. None given: `None`.
fn strokes_of(p: &Value, base: &[PathStroke]) -> Result<Option<Vec<PathStroke>>, String> {
    let fallback = base.first().cloned().unwrap_or_else(|| PathStroke::solid(Rgba::rgb(0x22, 0x22, 0x22), 1.0));
    if let Some(list) = p.get("strokes").filter(|v| !v.is_null()) {
        let list = list.as_array().ok_or("strokes is a list of {color, width, dash, cap, join, head, ticks}")?;
        if list.len() > rustgis_map::layout::MAX_PATH_STROKES {
            return Err(format!("a path has at most {} strokes", rustgis_map::layout::MAX_PATH_STROKES));
        }
        // Each stroke not given in full keeps what the stroke in its place had.
        return list
            .iter()
            .enumerate()
            .map(|(k, o)| stroke_of(o, base.get(k).unwrap_or(&fallback)))
            .collect::<Result<Vec<_>, _>>()
            .map(Some);
    }
    let own = ["color", "width", "dash", "cap", "join", "head", "ticks", "brush"];
    if own.iter().any(|k| p.get(k).is_some()) {
        let mut all = base.to_vec();
        let first = stroke_of(p, &fallback)?;
        match all.first_mut() {
            Some(f) => *f = first,
            None => all.push(first),
        }
        return Ok(Some(all));
    }
    Ok(None)
}

/// The fills over a path's own that `fills` gives (as `layer.fillLayers` takes them; images
/// aside), if given.
fn fills_of(p: &Value) -> Result<Option<Vec<rustgis_map::fills::FillLayer>>, String> {
    let Some(list) = p.get("fills").filter(|v| !v.is_null()) else { return Ok(None) };
    let list = list.as_array().ok_or("fills is a list of fills, as layer.fillLayers takes them")?;
    if list.len() > rustgis_map::fills::MAX_FILLS {
        return Err(format!("at most {} fills", rustgis_map::fills::MAX_FILLS));
    }
    let mut new = Vec::new();
    let fills = crate::cmd::layer::parse_fills(list, &mut new)?;
    if !new.is_empty() {
        return Err("a drawn path's markers are shapes or characters, not images".into());
    }
    Ok(Some(fills))
}

/// A shadow or glow from `v`: true for the usual one, null or false for none, or its color, x, y
/// and blur over `base`'s.
pub(super) fn soft_of(k: &str, v: &Value, base: DropShadow) -> Result<Option<DropShadow>, String> {
    let bad = || format!("{k} is true, null, or {{color, x, y, blur}} (points)");
    match v {
        Value::Null | Value::Bool(false) => Ok(None),
        Value::Bool(true) => Ok(Some(base)),
        Value::Object(_) => {
            let num = |k: &str, d: f32| match v.get(k).filter(|v| !v.is_null()) {
                None => Ok(d),
                Some(n) => n.as_f64().filter(|n| n.is_finite()).map(|n| n.clamp(-1e6, 1e6) as f32).ok_or_else(bad),
            };
            Ok(Some(DropShadow {
                color: color(v, "color", base.color)?,
                offset_x: num("x", base.offset_x)?,
                offset_y: num("y", base.offset_y)?,
                blur: num("blur", base.blur)?,
            }))
        }
        _ => Err(bad()),
    }
}

/// The effects `p` gives over `base`: opacity, blend, shadow and glow.
fn effects_of(p: &Value, base: PathEffects) -> Result<PathEffects, String> {
    let mut fx = base;
    if let Some(v) = p.get("opacity").filter(|v| !v.is_null()) {
        fx.opacity = v.as_f64().filter(|v| (0.0..=1.0).contains(v)).ok_or("opacity is 0 to 1")? as f32;
    }
    if let Some(v) = p.get("blend").filter(|v| !v.is_null()) {
        fx.blend =
            v.as_str().and_then(Blend::from_code).ok_or("blend is normal, multiply, screen, overlay, darken, lighten, difference, softLight, hardLight, colorDodge, colorBurn, color or luminosity")?;
    }
    if let Some(v) = p.get("shadow") {
        fx.shadow = soft_of("shadow", v, base.shadow.unwrap_or_else(DropShadow::standard))?;
    }
    if let Some(v) = p.get("glow") {
        let usual = DropShadow { color: Rgba::rgb(0xFF, 0xD5, 0x4A), offset_x: 0.0, offset_y: 0.0, blur: 8.0 };
        fx.glow = soft_of("glow", v, base.glow.unwrap_or(usual))?;
    }
    Ok(fx.clamped())
}

fn fill_of(p: &Value, base: Rgba) -> Result<Rgba, String> {
    match p.get("fill") {
        Some(Value::Null) => Ok(Rgba::TRANSPARENT),
        _ => color(p, "fill", base),
    }
}

pub(in crate::cmd::layout) fn add_path(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let l = s.project.layouts.get(i).ok_or("open a layout first")?;
    let (pw, ph) = (l.width, l.height);
    let closed_given = p.get("closed").and_then(Value::as_bool);
    let (rect, nodes, closed) = match ps(p, "shape") {
        Some("rectangle") => {
            let d = (pw.min(ph) * 0.2).max(10.0);
            let rect = place(p, l, ((pw - d) / 2.0, (ph - d * 0.6) / 2.0, d, d * 0.6))?;
            let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y)| PathNode::corner(x, y)).to_vec();
            (rect, corners, true)
        }
        Some(shape @ ("polygon" | "star")) => {
            let sides = super::super::uint(p, "sides").unwrap_or(if shape == "star" { 5 } else { 6 });
            if !(3..=64).contains(&sides) {
                return Err("sides is 3 to 64".into());
            }
            let inner = if shape == "star" { Some(f(p, "inner").unwrap_or(0.45).clamp(0.05, 1.0)) } else { None };
            let d = (pw.min(ph) * 0.2).max(10.0);
            let rect = place(p, l, ((pw - d) / 2.0, (ph - d) / 2.0, d, d))?;
            // Its own box, which a regular shape needn't fill: the selection fits what is seen.
            let nodes: Vec<PathNode> = DrawnPath::regular(sides as usize, inner)
                .into_iter()
                .map(|n| PathNode::corner(rect.0 + n.x * rect.2, rect.1 + n.y * rect.3))
                .collect();
            let (rect, nodes) = DrawnPath::from_page(&nodes).ok_or("the shape isn't on the page")?;
            (rect, nodes, true)
        }
        Some(o) => return Err(format!("unknown shape '{o}': rectangle, polygon or star, or nodes for a path")),
        None => {
            let nodes = page_nodes(p)?.ok_or("nodes is required (or a shape)")?;
            if nodes.len() < 2 {
                return Err("a path needs at least two nodes".into());
            }
            let (rect, fit) = DrawnPath::from_page(&nodes).ok_or("the nodes aren't on the page")?;
            (rect, fit, closed_given.unwrap_or(false))
        }
    };
    let closed = closed_given.unwrap_or(closed);
    let strokes = strokes_of(p, &[])?.unwrap_or_else(|| vec![PathStroke::solid(Rgba::rgb(0x22, 0x22, 0x22), 1.0)]);
    let fill = fill_of(p, if closed { Rgba::new(0xE8, 0xF0, 0xF8, 0xFF) } else { Rgba::TRANSPARENT })?;
    let fills = fills_of(p)?.unwrap_or_default();
    let path = DrawnPath { nodes, closed, fill, strokes, fills, rings: Vec::new(), effects: effects_of(p, PathEffects::default())? };
    let name = ps(p, "name").map(str::trim).filter(|n| !n.is_empty()).map_or_else(
        || match ps(p, "shape") {
            Some("star") => "Star".to_string(),
            Some("rectangle") => "Swatch".to_string(),
            Some(_) => "Polygon".to_string(),
            None => "Path".to_string(),
        },
        |n| n.chars().take(200).collect(),
    );
    let l = s.project.layouts.get_mut(i).ok_or("open a layout first")?;
    let id = l.add(&name, rect, ElementKind::Path(path));
    Ok(json!({"element": id}))
}

pub(in crate::cmd::layout) fn set_path(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let id = p.get("element").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or("element is required")?;
    let l = s.project.layouts.get(i).ok_or("open a layout first")?;
    let e = l.element(id).ok_or_else(|| format!("no element {id}"))?;
    let ElementKind::Path(path) = &e.kind else { return Err(format!("'{}' isn't a drawn path", e.name)) };
    unlocked(l, id)?;
    let mut path = path.clone();
    let mut rect = (e.x, e.y, e.w, e.h);
    if let Some(nodes) = page_nodes(p)? {
        if nodes.len() < 2 {
            return Err("a path needs at least two nodes".into());
        }
        // Its holes and separate parts stay where they are on the page.
        let rings = path.rings_on_page(rect);
        let outlines: Vec<&[PathNode]> = std::iter::once(nodes.as_slice()).chain(rings.iter().map(Vec::as_slice)).collect();
        let (r, fit) = DrawnPath::outlines_from_page(&outlines).ok_or("the nodes aren't on the page")?;
        rect = r;
        let mut fit = fit.into_iter();
        path.nodes = fit.next().unwrap_or_default();
        path.rings = fit.collect();
    }
    if let Some(c) = p.get("closed").filter(|v| !v.is_null()) {
        path.closed = c.as_bool().ok_or("closed is true or false")?;
    }
    if p.get("fill").is_some() {
        path.fill = fill_of(p, path.fill)?;
    }
    if let Some(strokes) = strokes_of(p, &path.strokes)? {
        path.strokes = strokes;
    }
    if let Some(fills) = fills_of(p)? {
        path.fills = fills;
    }
    path.effects = effects_of(p, path.effects)?;
    let l = s.project.layouts.get_mut(i).ok_or("open a layout first")?;
    if let Some(e) = l.element_mut(id) {
        (e.x, e.y, e.w, e.h) = rect;
        e.kind = ElementKind::Path(path);
    }
    Ok(json!({"element": id}))
}

#[cfg(test)]
mod tests {
    use rustgis_map::layout::{ElementKind, LineHead};
    use serde_json::json;

    use crate::{Project, Session};

    #[test]
    fn paths_are_added_shaped_and_changed() {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        // A curved road: an orange stroke over a black casing.
        let r = s
            .run(
                "layout.addPath",
                &json!({"layout": 0, "nodes": [[20, 30], {"x": 60, "y": 30, "in": [50, 10]}, [80, 50]], "strokes": [
                    {"color": "#000000", "width": 4},
                    {"color": "#E8743B", "width": 2.5, "cap": "flat"}
                ]}),
            )
            .unwrap();
        let id = r["element"].as_u64().unwrap() as u32;
        let e = s.project.layouts[0].element(id).unwrap().clone();
        assert_eq!((e.x, e.y, e.w, e.h), (20.0, 10.0, 60.0, 40.0));
        let ElementKind::Path(p) = &e.kind else { panic!("not a path") };
        assert_eq!(p.strokes.len(), 2);
        assert!(!p.closed && p.nodes[1].handle_in.is_some());
        // Its first stroke made an arrow and ticked as a railway; then moved by its nodes.
        s.run("layout.setPath", &json!({"layout": 0, "element": id, "head": "end", "ticks": [3, 2]})).unwrap();
        s.run("layout.setPath", &json!({"layout": 0, "element": id, "nodes": [[0, 0], [10, 10]], "closed": false})).unwrap();
        let e = s.project.layouts[0].element(id).unwrap().clone();
        assert_eq!((e.x, e.y, e.w, e.h), (0.0, 0.0, 10.0, 10.0));
        let ElementKind::Path(p) = &e.kind else { panic!("not a path") };
        assert_eq!(p.strokes[0].head, LineHead::End);
        assert_eq!(p.strokes[0].ticks, Some([3.0, 2.0]));
        // A star, closed and filled.
        let r = s.run("layout.addPath", &json!({"layout": 0, "shape": "star", "sides": 5, "x": 10, "y": 10, "w": 20, "h": 20})).unwrap();
        let ElementKind::Path(p) = &s.project.layouts[0].element(r["element"].as_u64().unwrap() as u32).unwrap().kind else { panic!() };
        assert!(p.closed && p.nodes.len() == 10);
        // A rice-paddy swatch: a rectangle with a character on a grid over white.
        let r = s
            .run(
                "layout.addPath",
                &json!({"layout": 0, "shape": "rectangle", "x": 100, "y": 10, "w": 20, "h": 10, "fill": "#FFFFFF",
                    "fills": [{"color": "#2E7D32", "pattern": "dots", "char": "ψ", "size": 5, "spacing": [6, 5]}, {"color": "#3C7FC4", "pattern": "hatch", "angle": 0, "spacing": 4}]}),
            )
            .unwrap();
        let ElementKind::Path(p) = &s.project.layouts[0].element(r["element"].as_u64().unwrap() as u32).unwrap().kind else { panic!() };
        assert_eq!((p.nodes.len(), p.fills.len()), (4, 2));
        assert!(
            s.run("layout.addPath", &json!({"layout": 0, "shape": "rectangle", "fills": [{"pattern": "dots", "image": "aGk="}]})).is_err()
        );
        // The page draws it.
        let page = crate::render::layout::render(&s.project.layouts[0], &mut s.project.maps, 96.0, &Default::default()).unwrap();
        // Something dark drawn where the first path ran (0, 0 to 10, 10 mm): its middle.
        let k = 96.0 / 25.4;
        let px = page.pixel((5.0 * k) as u32, (5.0 * k) as u32).unwrap();
        assert!(px.blue() < 120, "{px:?}");
        assert!(s.run("layout.addPath", &json!({"layout": 0, "nodes": [[1, 1]]})).is_err());
        assert!(s.run("layout.setPath", &json!({"layout": 0, "element": 999})).is_err());
    }
}
