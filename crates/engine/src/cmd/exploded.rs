//! Exploded layer diagrams on a layout: a map frame's layers stacked apart on slabs around the
//! frame's centre, the whole map at the bottom ([`rustgis_map::layout::Exploded`]).

use rustgis_map::layout::{
    EXPLODED_RADII, EXPLODED_SPACINGS, EXPLODED_TILTS, ElementKind, Exploded, Layout, MAX_SLAB_NAME, MAX_SLABS, Slab, SlabShape,
};
use rustgis_map::{Map, Rgba};
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec as C, Session};

/// The keys of a diagram's own that both commands read.
const OWN_KEYS: &[&str] =
    &["frame", "radius", "layers", "slabs", "shape", "spacing", "tilt", "rotation", "composite", "imagery", "guides", "labels", "color"];

const ADD_PARAMS: &str = r##"{"layout"?: name|index, "frame"?: id (the map frame whose map and centre it shows; default the first), "x"?: mm, "y"?: mm, "w"?: mm, "h"?: mm (its box; default a tall box at the page's right), "radius"?: metres|null (from the centre to the slabs' edge, 10 to 2,000,000; default, or null: half the frame's narrower side on the ground), "layers"?: [layer names] (one slab each, top first), "slabs"?: [{"name": string, "layers": [layer names]}] (slabs of several layers each, top first; at most 11, or 12 without the whole map; default, with neither: one for each layer the frame's map shows), "shape"?: "circle" (default)|"square", "spacing"?: 0 to 1.5 (the gap between slabs, a share of their width; default 0.45), "tilt"?: degrees, 10 to 90 (how far the view looks down: 90 straight down; default 40), "rotation"?: degrees (the slabs turned clockwise; default 0), "composite"?: bool (the whole map as the last slab, with its basemap; default true), "imagery"?: bool (aerial imagery under the whole map's slab; default false), "guides"?: bool (dashed lines down through the slabs' edges; default true), "labels"?: bool (each slab's number and name beside it, and a caption; default true), "color"?: "#RRGGBB" (the guides' and labels' ink; default #222222)} → an exploded layer diagram on a white background: the frame's map around its centre, each slab a layer (or several) on white, stacked apart in an oblique view, the whole map under them, as a site is drawn layer by layer; answers element (its id). It follows its frame: moved or zoomed, the frame's new centre and map are drawn"##;
const SET_PARAMS: &str = r##"{"layout"?: name|index, "element": id (an exploded layer diagram), "frame"?, "radius"?, "layers"?, "slabs"?, "shape"?, "spacing"?, "tilt"?, "rotation"?, "composite"?, "imagery"?, "guides"?, "labels"?, "color"?: (as layout.addExploded; "layers" or "slabs" as [] go back to one slab for each layer shown, "color" null to the default ink)} → the diagram changed; what was held to its range is said. layout.update moves, sizes, names, hides or locks it"##;

pub fn commands() -> Vec<C> {
    vec![
        C::new("layout.addExploded", "Exploded Layers", "Layout › Insert", add_exploded)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(ADD_PARAMS),
        C::new("layout.setExploded", "Exploded Layers Options", "Layout › Insert", set_exploded)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(SET_PARAMS),
    ]
}

/// The map a layout's frame `frame` shows.
fn frame_map<'a>(s: &'a Session, l: &Layout, frame: u32) -> Result<&'a Map, String> {
    let e = l.element(frame).ok_or_else(|| format!("no element {frame}"))?;
    let ElementKind::MapFrame { map, .. } = &e.kind else { return Err(format!("element {frame} isn't a map frame")) };
    s.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(map)).ok_or_else(|| format!("no map '{map}'"))
}

/// A number given as `k`, finite.
fn number(p: &Value, k: &str) -> Result<Option<f64>, String> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| format!("{k} is a number")),
    }
}

fn flag(p: &Value, k: &str) -> Result<Option<bool>, String> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("{k} is true or false")),
    }
}

/// The layer of `map` named `n` (any case), as the map spells it.
fn layer_name(map: &Map, n: &Value) -> Result<String, String> {
    let n = n.as_str().ok_or("a layer is named by a string")?;
    map.layer_by_name(n)
        .map(|l| l.name.clone())
        .ok_or_else(|| format!("no layer '{}' in {}", n.trim().chars().take(80).collect::<String>(), map.name))
}

/// The diagram `base` with the options of `p`, its layers looked up in `map`, and what was held
/// to its range.
fn options(p: &Value, map: &Map, mut x: Exploded) -> Result<(Exploded, Vec<String>), String> {
    let mut held = Vec::new();
    let mut within = |k: &str, (lo, hi): (f64, f64), v: f64| {
        let kept = v.clamp(lo, hi);
        if kept != v {
            held.push(format!("{k} {v} held to {kept} ({lo} to {hi})"));
        }
        kept
    };
    match p.get("radius") {
        None => {}
        Some(Value::Null) => x.radius = None,
        Some(_) => {
            let r = number(p, "radius")?.ok_or("radius is a number of metres, or null")?;
            if r <= 0.0 {
                return Err("radius is above 0 metres".into());
            }
            x.radius = Some(within("radius", EXPLODED_RADII, r));
        }
    }
    if let Some(v) = number(p, "spacing")? {
        x.spacing = within("spacing", EXPLODED_SPACINGS, v);
    }
    if let Some(v) = number(p, "tilt")? {
        x.tilt = within("tilt", EXPLODED_TILTS, v);
    }
    if let Some(v) = number(p, "rotation")? {
        let r = v.rem_euclid(360.0);
        x.rotation = if r > 180.0 { r - 360.0 } else { r };
    }
    if let Some(v) = p.get("shape").filter(|v| !v.is_null()) {
        let name = v.as_str().ok_or("shape is \"circle\" or \"square\"")?;
        x.shape = SlabShape::from_name(name)
            .ok_or_else(|| format!("unknown shape '{}' (circle or square)", name.chars().take(40).collect::<String>()))?;
    }
    for (k, v) in [("composite", &mut x.composite), ("imagery", &mut x.imagery), ("guides", &mut x.guides), ("labels", &mut x.labels)] {
        if let Some(b) = flag(p, k)? {
            *v = b;
        }
    }
    match p.get("color") {
        None => {}
        Some(Value::Null) => x.color = None,
        Some(v) => {
            let hex = v.as_str().ok_or("color is \"#RRGGBB\"")?;
            x.color =
                Some(Rgba::from_hex(hex).ok_or_else(|| format!("color '{}' isn't #RRGGBB", hex.chars().take(20).collect::<String>()))?);
        }
    }
    if p.get("layers").is_some_and(|v| !v.is_null()) && p.get("slabs").is_some_and(|v| !v.is_null()) {
        return Err("give layers (one slab each) or slabs, not both".into());
    }
    let room = MAX_SLABS - usize::from(x.composite);
    if let Some(v) = p.get("layers").filter(|v| !v.is_null()) {
        let list = v.as_array().ok_or("layers is a list of layer names")?;
        if list.len() > room {
            return Err(format!("{} layers: a diagram stacks at most {room} slabs over the whole map", list.len()));
        }
        x.slabs = list
            .iter()
            .map(|n| layer_name(map, n).map(|name| Slab { name: name.clone(), layers: vec![name] }))
            .collect::<Result<_, _>>()?;
    }
    if let Some(v) = p.get("slabs").filter(|v| !v.is_null()) {
        let list = v.as_array().ok_or("slabs is a list of {\"name\", \"layers\"}")?;
        if list.len() > room {
            return Err(format!("{} slabs: a diagram stacks at most {room} over the whole map", list.len()));
        }
        let mut slabs = Vec::new();
        for (i, s) in list.iter().enumerate() {
            let layers = s.get("layers").and_then(Value::as_array).ok_or_else(|| format!("slab {} has no list of layers", i + 1))?;
            if layers.is_empty() {
                return Err(format!("slab {} has no layers", i + 1));
            }
            let layers: Vec<String> = layers.iter().map(|n| layer_name(map, n)).collect::<Result<_, _>>()?;
            let name = match s.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => crate::cmd::within("name", "a slab's name", n, MAX_SLAB_NAME)?.replace(['\n', '\r'], " "),
                None => layers.join(", ").chars().take(MAX_SLAB_NAME).collect(),
            };
            slabs.push(Slab { name, layers });
        }
        x.slabs = slabs;
    }
    // The whole map turned on with as many slabs as there is room for without it.
    if x.composite && x.slabs.len() > MAX_SLABS - 1 {
        return Err(format!("{} slabs leave no room for the whole map: give at most {} or composite false", x.slabs.len(), MAX_SLABS - 1));
    }
    Ok((x, held))
}

fn say_held(s: &mut Session, what: &str, held: Vec<String>) {
    if !held.is_empty() {
        s.notify(format!("{what}: {}", held.join("; ")), false);
    }
}

/// Refuses a key neither command reads, besides `extra`.
fn only_keys(p: &Value, extra: &[&str], cmd: &str) -> Result<(), String> {
    if let Some(k) = p.as_object().and_then(|o| o.keys().find(|k| !OWN_KEYS.contains(&k.as_str()) && !extra.contains(&k.as_str()))) {
        let shown: String = k.chars().take(40).map(|c| if c.is_control() { '?' } else { c }).collect();
        return Err(format!("{cmd} takes no \"{shown}\""));
    }
    Ok(())
}

/// `layout.addExploded`.
fn add_exploded(s: &mut Session, p: &Value) -> CmdResult {
    only_keys(p, &["layout", "x", "y", "w", "h"], "layout.addExploded")?;
    let li = super::layout::index(s, p)?;
    let l = s.project.layouts.get(li).ok_or("no layout")?;
    let frame = match p.get("frame").filter(|v| !v.is_null()) {
        Some(v) => {
            let id = v.as_u64().and_then(|v| u32::try_from(v).ok()).ok_or("frame is an element id")?;
            frame_map(s, l, id)?;
            id
        }
        None => l.first_frame().ok_or("add a map frame first: the diagram shows a frame's map around its centre")?,
    };
    let map = frame_map(s, l, frame)?;
    let (x, held) = options(p, map, Exploded::new(frame))?;
    let (pw, ph) = (l.width, l.height);
    let w0 = (pw * 0.42).clamp(20.0, 160.0);
    let h0 = (ph - 20.0).clamp(20.0, w0 * 1.5);
    let at = |k: &str, d: f64| number(p, k).map(|v| v.unwrap_or(d));
    let w = at("w", w0)?;
    let h = at("h", h0)?;
    if w <= 0.0 || h <= 0.0 {
        return Err("w and h are above 0 mm".into());
    }
    let rect = (at("x", (pw - w - 10.0).max(0.0))?, at("y", ((ph - h) / 2.0).max(0.0))?, w, h);
    let l = s.project.layouts.get_mut(li).ok_or("no layout")?;
    let id = l.add("Exploded Layers", rect, ElementKind::Exploded(x));
    // On white, so a diagram over its frame reads; its properties take the background away.
    if let (Some(e), Ok(b)) = (l.element_mut(id), serde_json::from_value::<rustgis_map::layout::Background>(json!({}))) {
        e.background = Some(b);
    }
    say_held(s, "Exploded Layers", held);
    Ok(json!({"element": id}))
}

/// `layout.setExploded`.
fn set_exploded(s: &mut Session, p: &Value) -> CmdResult {
    only_keys(p, &["layout", "element"], "layout.setExploded")?;
    let li = super::layout::index(s, p)?;
    let id =
        p.get("element").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or("element is an exploded layer diagram's id")?;
    let l = s.project.layouts.get(li).ok_or("no layout")?;
    let e = l.element(id).ok_or_else(|| format!("no element {id}"))?;
    if e.locked {
        return Err(format!("element {id} is locked: unlock it first"));
    }
    let ElementKind::Exploded(current) = &e.kind else { return Err(format!("element {id} isn't an exploded layer diagram")) };
    let mut base = current.clone();
    if let Some(v) = p.get("frame").filter(|v| !v.is_null()) {
        base.frame = v.as_u64().and_then(|v| u32::try_from(v).ok()).ok_or("frame is an element id")?;
        // Another map's layers aren't this one's.
        base.slabs.clear();
    }
    let map = frame_map(s, l, base.frame)?;
    let (x, held) = options(p, map, base)?;
    let l = s.project.layouts.get_mut(li).ok_or("no layout")?;
    if let Some(e) = l.element_mut(id) {
        e.kind = ElementKind::Exploded(x);
    }
    say_held(s, "Exploded Layers Options", held);
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> (Session, String) {
        let mut s = Session::new(crate::sample::cambodia_project(true));
        s.run("layout.new", &json!({"name": "Site", "template": "map"})).unwrap();
        let names: Vec<String> = s.project.maps.first().map(|m| m.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
        (s, names.first().cloned().unwrap_or_default())
    }

    #[test]
    fn a_diagram_is_added_changed_and_refuses_what_it_cannot_draw() {
        let (mut s, layer) = session();
        let r = s.run("layout.addExploded", &json!({"layers": [layer], "tilt": 120, "radius": 5000})).unwrap();
        let id = r["element"].as_u64().unwrap() as u32;
        let l = s.project.layouts.last().unwrap();
        let ElementKind::Exploded(x) = &l.element(id).unwrap().kind else { panic!("not a diagram") };
        assert_eq!(x.tilt, 90.0);
        assert_eq!(x.slabs.len(), 1);
        assert_eq!(x.radius, Some(5000.0));
        assert!(s.notices_since(0).iter().any(|n| n.text.contains("tilt 120 held to 90")));
        s.run("layout.setExploded", &json!({"element": id, "shape": "square", "rotation": 270, "layers": [], "color": "#336699"})).unwrap();
        let l = s.project.layouts.last().unwrap();
        let ElementKind::Exploded(x) = &l.element(id).unwrap().kind else { panic!("not a diagram") };
        assert_eq!((x.shape, x.rotation, x.slabs.len()), (SlabShape::Square, -90.0, 0));
        assert!(s.run("layout.setExploded", &json!({"element": id, "layers": ["No Such Layer"]})).is_err());
        assert!(s.run("layout.setExploded", &json!({"element": id, "shape": "hexagon"})).is_err());
        assert!(s.run("layout.addExploded", &json!({"bogus": 1})).is_err());
        assert!(s.run("layout.setExploded", &json!({"element": 1, "tilt": 30})).is_err(), "a map frame isn't a diagram");
    }

    #[test]
    fn a_diagram_draws_its_slabs_on_the_page() {
        let (mut s, _) = session();
        s.run("layout.addExploded", &json!({"x": 10, "y": 10, "w": 100, "h": 140, "radius": 2000000})).unwrap();
        let li = s.project.layouts.len() - 1;
        let l = s.project.layouts.get(li).unwrap().clone();
        let pm = rustgis_render::layout::render(&l, &mut s.project.maps, 48.0, &Default::default()).unwrap();
        // The diagram's box is no longer blank paper.
        let k = pm.width() as f64 / l.width;
        let (x0, y0, x1, y1) = ((12.0 * k) as u32, (12.0 * k) as u32, (108.0 * k) as u32, (148.0 * k) as u32);
        let inked = (y0..y1)
            .step_by(2)
            .flat_map(|y| (x0..x1).step_by(2).map(move |x| (x, y)))
            .filter(|&(x, y)| pm.pixel(x, y).is_some_and(|c| c.red() < 230))
            .count();
        assert!(inked > 200, "the slabs are drawn: {inked}");
    }
}
