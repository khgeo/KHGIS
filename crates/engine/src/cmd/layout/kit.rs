//! The legend kit and arranging: ready-made legend rows (`layout.legendKit`), groups
//! (`layout.group`, `layout.ungroup`), shapes joined and cut (`layout.combine`), a path's style
//! put on others (`layout.copyStyle`), and items placed from their saved form
//! (`layout.addItems`, a symbol of the user's own).

use rustgis_analysis::shapes::Combine;
use rustgis_map::layout::{DrawnPath, Element, ElementKind, PathNode, PathStroke};
use serde_json::{Value, json};

use super::*;

/// The most elements a layout keeps when it is read back.
const MOST_ELEMENTS: usize = 500;

/// A ready-made look for a legend row or a drawn path, after a topographic map's.
pub struct LegendLook {
    /// Its name in commands.
    pub id: &'static str,
    pub label: &'static str,
    pub khmer: &'static str,
    /// An area's swatch: the fill under its `fills`. `None` for a line.
    pub fill: Option<&'static str>,
    pub fills: Value,
    /// A line's strokes, first under last.
    pub strokes: Value,
    /// In the whole legend `layout.legendKit` draws when it isn't told its rows.
    pub standard: bool,
}

/// The looks, lines first.
pub fn legend_looks() -> Vec<LegendLook> {
    let line = |id, label, khmer, standard, strokes| LegendLook { id, label, khmer, fill: None, fills: json!([]), strokes, standard };
    let area = |id, label, khmer, standard, fill, fills| LegendLook {
        id,
        label,
        khmer,
        fill: Some(fill),
        fills,
        strokes: json!([{"color": "#444444", "width": 0.5}]),
        standard,
    };
    let dots = |color: &str, ch: Option<&str>, size: f64, spacing: [f64; 2], shift: f64| {
        let mut f = json!({"color": color, "pattern": "dots", "size": size, "spacing": spacing, "displacement": [shift, 0.0]});
        if let Some(c) = ch {
            f["char"] = json!(c);
        }
        f
    };
    let hatch = |color: &str, angle: f64, spacing: f64, width: f64| json!({"color": color, "pattern": "hatch", "angle": angle, "spacing": spacing, "width": width});
    vec![
        line("plain", "Plain line", "បន្ទាត់ធម្មតា", false, json!([{"color": "#222222", "width": 1.0}])),
        line(
            "road",
            "Road, cased",
            "ផ្លូវជាតិ",
            true,
            json!([{"color": "#1A1A1A", "width": 5.0, "cap": "flat"}, {"color": "#E8743B", "width": 3.4, "cap": "flat"}]),
        ),
        line(
            "minorRoad",
            "Road, double line",
            "ផ្លូវខេត្ត",
            true,
            json!([{"color": "#1A1A1A", "width": 4.0, "cap": "flat"}, {"color": "#FFFFFF", "width": 2.6, "cap": "flat"}]),
        ),
        line("railway", "Railway", "ផ្លូវអយស្ម័យយាន", true, json!([{"color": "#1A1A1A", "width": 1.2, "cap": "flat", "ticks": [3.0, 2.2]}])),
        line("track", "Track, dashed", "ផ្លូវលំ", true, json!([{"color": "#1A1A1A", "width": 1.0, "dash": [4.0, 3.0], "cap": "flat"}])),
        line(
            "boundary",
            "Boundary",
            "ព្រំប្រទល់",
            true,
            json!([{"color": "#5A3D8A", "width": 1.2, "dash": [8.0, 2.5, 1.5, 2.5], "cap": "flat"}]),
        ),
        line("river", "River", "ទន្លេ ស្ទឹង", true, json!([{"color": "#3C7FC4", "width": 2.0}])),
        line("arrow", "Arrow", "ព្រួញ", false, json!([{"color": "#222222", "width": 1.5, "head": "end"}])),
        area("rice", "Rice field", "វាលស្រែ", true, "#FFFFFF", json!([dots("#2E7D32", Some("ψ"), 6.0, [9.0, 8.0], 4.5)])),
        area(
            "floodedRice",
            "Rice field, flooded",
            "វាលស្រែលិចទឹក",
            true,
            "#E4F1FB",
            json!([hatch("#7FB3E0", 0.0, 5.0, 0.6), dots("#2E7D32", Some("ψ"), 6.0, [9.0, 8.0], 4.5)]),
        ),
        area("crops", "Field crops", "ដំណាំចម្ការ", true, "#FFF8EC", json!([dots("#C98A4B", Some("ˇ"), 7.0, [8.0, 7.0], 4.0)])),
        area("orchard", "Orchard", "ចម្ការឈើហូបផ្លែ", true, "#FFFFFF", json!([dots("#2E8B3A", None, 3.2, [7.0, 7.0], 0.0)])),
        area("plantation", "Plantation", "ចម្ការដំណាំ", true, "#E9F5E1", json!([dots("#1F6F2B", None, 2.4, [5.0, 5.0], 2.5)])),
        area("trees", "Scattered trees", "ដើមឈើរាយប៉ាយ", true, "#FFFFFF", json!([dots("#2E7D32", Some("♣"), 6.0, [11.0, 10.0], 5.5)])),
        area("forest", "Dense forest", "ព្រៃក្រាស់", true, "#7DB46C", json!([])),
        area("openForest", "Open forest", "ព្រៃស្តើង", true, "#C9E3B5", json!([dots("#4E8F3A", None, 2.0, [7.0, 6.0], 3.5)])),
        area("grass", "Grassland", "វាលស្មៅ", true, "#F6FAEE", json!([dots("#7BAA4F", Some("ᵥ"), 6.0, [8.0, 7.0], 4.0)])),
        area("marsh", "Marsh", "ទំនាបបឹង", true, "#FFFFFF", json!([dots("#3C7FC4", Some("―"), 6.0, [8.0, 5.0], 4.0)])),
        area("floodedForest", "Flooded forest", "ព្រៃលិចទឹក", true, "#8CC6A3", json!([dots("#2A6FB0", Some("―"), 6.0, [8.0, 5.0], 4.0)])),
        area("water", "Water", "ទឹក", true, "#A9CBEA", json!([])),
        area("builtUp", "Built-up area", "តំបន់ទីប្រជុំជន", true, "#E9A07E", json!([])),
        area("sand", "Sand", "វាលខ្សាច់", true, "#F5E6CF", json!([dots("#B08A5A", None, 0.9, [3.0, 3.0], 1.5)])),
        area("hatched", "Hatched", "បន្ទាត់ទ្រេត", false, "#FFFFFF", json!([hatch("#555555", 45.0, 5.0, 0.7)])),
        area(
            "crossHatched",
            "Cross-hatched",
            "បន្ទាត់ទ្រេតឆ្លង",
            false,
            "#FFFFFF",
            json!([hatch("#555555", 45.0, 5.0, 0.6), hatch("#555555", -45.0, 5.0, 0.6)]),
        ),
        area(
            "gradient",
            "Gradient, light to dark",
            "ពណ៌ជម្រាល",
            false,
            "#E8F1FA",
            json!([{"color": "#E8F1FA", "pattern": "gradient", "color2": "#2C6DA8"}]),
        ),
        area(
            "glow",
            "Glow from the edge",
            "ពន្លឺពីគែម",
            false,
            "#FFFFFF",
            json!([{"color": "#2C6DA8", "pattern": "shapeburst", "color2": "#FFFFFF"}]),
        ),
    ]
}

/// Refused when `more` elements would take the layout past what is read back.
pub(in crate::cmd::layout) fn room(l: &Layout, more: usize) -> Result<(), String> {
    if l.elements.len() + more > MOST_ELEMENTS {
        return Err(format!(
            "a layout keeps at most {MOST_ELEMENTS} elements: this one has {}, and {more} more were asked for",
            l.elements.len()
        ));
    }
    Ok(())
}

/// The elements `ids` name, each in the layout; none locked.
fn known(l: &Layout, ids: &[u32]) -> Result<(), String> {
    for id in ids {
        if l.element(*id).is_none() {
            return Err(format!("no element {id}"));
        }
        unlocked(l, *id)?;
    }
    Ok(())
}

pub(in crate::cmd::layout) fn group(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    let l = active(s, p)?;
    // An element of another group brings that group in whole.
    let mut all: Vec<u32> = Vec::new();
    for id in &ids {
        if l.element(*id).is_none() {
            return Err(format!("no element {id}"));
        }
        all.extend(l.group_of(*id));
    }
    all.sort_unstable();
    all.dedup();
    if all.len() < 2 {
        return Err("group two or more elements".into());
    }
    let g = l.new_group();
    for e in l.elements.iter_mut().filter(|e| all.contains(&e.id)) {
        e.group = Some(g);
    }
    Ok(json!({"group": g, "elements": all}))
}

pub(in crate::cmd::layout) fn ungroup(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    let l = active(s, p)?;
    let groups: Vec<u32> = ids.iter().filter_map(|id| l.element(*id)?.group).collect();
    if groups.is_empty() {
        return Err("none of these elements is in a group".into());
    }
    let mut freed = Vec::new();
    for e in l.elements.iter_mut().filter(|e| e.group.is_some_and(|g| groups.contains(&g))) {
        e.group = None;
        freed.push(e.id);
    }
    Ok(json!({"elements": freed}))
}

/// The copy of a whole group, `dx`, `dy` mm from it, as a group of its own.
pub(in crate::cmd::layout) fn duplicate_group(s: &mut Session, li: usize, id: u32, (dx, dy): (f64, f64)) -> CmdResult {
    let l = s.project.layouts.get_mut(li).ok_or("open a layout first")?;
    let all: Vec<Element> = l.group_of(id).into_iter().filter_map(|id| l.element(id).cloned()).collect();
    room(l, all.len())?;
    let g = l.new_group();
    let (mut ids, mut copy) = (Vec::new(), None);
    for e in all {
        let new = l.add(e.name.clone(), (e.x + dx, e.y + dy, e.w, e.h), e.kind);
        if let Some(c) = l.element_mut(new) {
            (c.visible, c.background, c.group) = (e.visible, e.background, Some(g));
        }
        if e.id == id {
            copy = Some((new, e.name));
        }
        ids.push(new);
    }
    l.fit_profiles();
    for id in &ids {
        say_text_fit(s, li, *id, false);
    }
    let (copy, name) = copy.ok_or("no such element")?;
    Ok(json!({"element": copy, "name": name, "elements": ids}))
}

/// An element's outlines on the page (mm), as points: a drawn path's, a rectangle's or an
/// ellipse's.
fn outlines(e: &Element) -> Result<Vec<Vec<(f64, f64)>>, String> {
    let bx = (e.x, e.y, e.w, e.h);
    match &e.kind {
        ElementKind::Path(p) if p.nodes.len() > 2 => {
            let mut all = p.flat_rings(bx);
            all.insert(0, p.flattened(bx));
            Ok(all)
        }
        ElementKind::Rectangle { radius, .. } => {
            let r = radius.clamp(0.0, e.w.min(e.h) / 2.0);
            // Each corner square, or a quarter circle cut into short pieces.
            let corners = [
                (e.x + e.w - r, e.y + r, -90.0),
                (e.x + e.w - r, e.y + e.h - r, 0.0),
                (e.x + r, e.y + e.h - r, 90.0),
                (e.x + r, e.y + r, 180.0),
            ];
            let steps = if r > 0.0 { 8 } else { 0 };
            Ok(vec![
                corners
                    .iter()
                    .flat_map(|(cx, cy, from)| {
                        (0..=steps).map(move |k| {
                            let a = (from + 90.0 * f64::from(k) / f64::from(steps.max(1))).to_radians();
                            (cx + r * a.cos(), cy + r * a.sin())
                        })
                    })
                    .collect(),
            ])
        }
        ElementKind::Ellipse { .. } => Ok(vec![
            (0..96)
                .map(|k| {
                    let a = std::f64::consts::TAU * f64::from(k) / 96.0;
                    (e.x + e.w / 2.0 * (1.0 + a.cos()), e.y + e.h / 2.0 * (1.0 + a.sin()))
                })
                .collect(),
        ]),
        ElementKind::Path(_) => Err(format!("'{}' is a line: only shapes that enclose an area combine", e.name)),
        _ => Err(format!("'{}' isn't a drawn shape, a rectangle or an ellipse", e.name)),
    }
}

pub(in crate::cmd::layout) fn combine(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    let how = ps(p, "how").and_then(Combine::from_code).ok_or("how is union, subtract, intersect or exclude")?;
    let l = active(s, p)?;
    known(l, &ids)?;
    // The lowest first: it is the one cut, and its look the result's.
    let mut of: Vec<Element> = l.elements.iter().filter(|e| ids.contains(&e.id)).cloned().collect();
    if of.len() < 2 {
        return Err("combine two or more shapes".into());
    }
    let shapes = of.iter().map(outlines).collect::<Result<Vec<_>, _>>()?;
    let left = rustgis_analysis::shapes::combine(&shapes, how);
    // The curves were cut into short pieces: those on a line are let go.
    let left: Vec<Vec<PathNode>> = left
        .iter()
        .map(|o| {
            let mut closed = o.clone();
            closed.extend(o.first().copied());
            let mut thin = DrawnPath::thinned(&closed, 0.01);
            thin.pop();
            thin.into_iter().map(|(x, y)| PathNode::corner(x, y)).collect::<Vec<_>>()
        })
        .filter(|o| o.len() > 2)
        .collect();
    if left.is_empty() {
        return Err("nothing is left of the shapes combined that way".into());
    }
    if left.iter().map(Vec::len).sum::<usize>() > rustgis_map::layout::MAX_PATH_NODES {
        return Err("the shapes are too detailed to combine".into());
    }
    let refs: Vec<&[PathNode]> = left.iter().map(Vec::as_slice).collect();
    let (rect, fit) = DrawnPath::outlines_from_page(&refs).ok_or("the shapes aren't on the page")?;
    let mut fit = fit.into_iter();
    let nodes = fit.next().unwrap_or_default();
    let rings: Vec<Vec<PathNode>> = fit.collect();
    let parts = rings.len() + 1;
    let base = of.remove(0);
    let (fill, strokes, fills, effects) = match base.kind {
        ElementKind::Path(p) => (p.fill, p.strokes, p.fills, p.effects),
        ElementKind::Rectangle { fill, outline, width, dash, .. } | ElementKind::Ellipse { fill, outline, width, dash } => {
            (fill, vec![PathStroke { dash, ..PathStroke::solid(outline, width) }], Vec::new(), Default::default())
        }
        _ => return Err("the lowest isn't a shape".into()),
    };
    if let Some(e) = l.element_mut(base.id) {
        (e.x, e.y, e.w, e.h) = rect;
        e.kind = ElementKind::Path(DrawnPath { nodes, closed: true, fill, strokes, fills, rings, effects });
    }
    for e in &of {
        l.remove(e.id);
    }
    Ok(json!({"element": base.id, "outlines": parts}))
}

pub(in crate::cmd::layout) fn copy_style(s: &mut Session, p: &Value) -> CmdResult {
    let ids = element_ids(p)?;
    let from = p.get("from").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or("from is an element's id")?;
    let l = active(s, p)?;
    let ElementKind::Path(style) = l.element(from).map(|e| e.kind.clone()).ok_or_else(|| format!("no element {from}"))? else {
        return Err("the style is taken from a drawn path".into());
    };
    let ids: Vec<u32> = ids.into_iter().filter(|id| *id != from).collect();
    known(l, &ids)?;
    let (mut styled, mut other) = (0usize, 0usize);
    for id in ids {
        match l.element_mut(id).map(|e| &mut e.kind) {
            Some(ElementKind::Path(to)) => {
                to.effects = style.effects;
                (to.fill, to.fills, to.strokes) = (style.fill, style.fills.clone(), style.strokes.clone());
                styled += 1;
            }
            _ => other += 1,
        }
    }
    if styled == 0 {
        return Err("choose another drawn path to put the style on".into());
    }
    if other > 0 {
        s.notify(format!("Copy Style: {other} element(s) that aren't drawn paths were left as they were"), false);
    }
    Ok(json!({"styled": styled, "left": other}))
}

/// Whether an element can be kept as a symbol: drawings and words, nothing tied to a map.
pub fn symbol_kind(k: &ElementKind) -> bool {
    matches!(
        k,
        ElementKind::Path(_)
            | ElementKind::Text { .. }
            | ElementKind::Line { .. }
            | ElementKind::Rectangle { .. }
            | ElementKind::Ellipse { .. }
    )
}

pub(in crate::cmd::layout) fn add_items(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    let list = p.get("items").and_then(Value::as_array).ok_or("items is a list of saved elements")?;
    if list.is_empty() || list.len() > 200 {
        return Err("items is a list of 1 to 200 saved elements".into());
    }
    let mut read = Vec::with_capacity(list.len());
    for (i, v) in list.iter().enumerate() {
        let e: Element = serde_json::from_value(v.clone()).map_err(|e| format!("item {}: {e}", i + 1))?;
        if !symbol_kind(&e.kind) {
            return Err(format!("item {}: only drawings, lines, shapes and texts can be placed", i + 1));
        }
        read.push(e);
    }
    // Brought into range as a layout read from a file is.
    let mut hold = Layout::new("items", 210.0, 297.0);
    hold.elements = read;
    hold.clamp();
    let l = s.project.layouts.get(li).ok_or("open a layout first")?;
    room(l, hold.elements.len())?;
    let (x0, y0, x1, y1) = hold
        .elements
        .iter()
        .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, e| (a.0.min(e.x), a.1.min(e.y), a.2.max(e.x + e.w), a.3.max(e.y + e.h)));
    // Its top-left corner where asked, else in the middle of the page.
    let at = |k: &str, middle: f64| match p.get(k).filter(|v| !v.is_null()) {
        None => Ok(middle),
        Some(v) => v.as_f64().filter(|v| v.is_finite() && v.abs() <= 5000.0).ok_or_else(|| format!("{k} is a place on the page in mm")),
    };
    let (dx, dy) = (at("x", (l.width - (x1 - x0)) / 2.0)? - x0, at("y", (l.height - (y1 - y0)) / 2.0)? - y0);
    let l = s.project.layouts.get_mut(li).ok_or("open a layout first")?;
    let g = (hold.elements.len() > 1).then(|| l.new_group());
    let mut ids = Vec::new();
    for e in hold.elements {
        let id = l.add(e.name, (e.x + dx, e.y + dy, e.w, e.h), e.kind);
        if let Some(n) = l.element_mut(id) {
            (n.background, n.group) = (e.background, g);
        }
        ids.push(id);
    }
    Ok(json!({"element": ids.first(), "elements": ids}))
}

/// One row of a legend: its words and its symbol's fill, fills and strokes.
struct Row {
    label: String,
    symbol: Value,
}

/// The rows asked for: each a look's id, or its own label, look, fill, fills and strokes.
fn rows_of(p: &Value, khmer: bool) -> Result<Vec<Row>, String> {
    let looks = legend_looks();
    let words = |l: &LegendLook| if khmer { l.khmer } else { l.label }.to_string();
    let symbol = |l: &LegendLook| json!({"fill": l.fill, "fills": l.fills, "strokes": l.strokes, "area": l.fill.is_some()});
    let Some(list) = p.get("rows").filter(|v| !v.is_null()) else {
        return Ok(looks.iter().filter(|l| l.standard).map(|l| Row { label: words(l), symbol: symbol(l) }).collect());
    };
    let list = list.as_array().ok_or("rows is a list of looks or {label, look, fill, fills, strokes}")?;
    if list.is_empty() || list.len() > 100 {
        return Err("rows is a list of 1 to 100 rows".into());
    }
    let find = |id: &str| {
        looks
            .iter()
            .find(|l| l.id.eq_ignore_ascii_case(id.trim()))
            .ok_or_else(|| format!("no look '{id}': {}", looks.iter().map(|l| l.id).collect::<Vec<_>>().join(", ")))
    };
    list.iter()
        .enumerate()
        .map(|(i, v)| {
            if let Some(id) = v.as_str() {
                let l = find(id)?;
                return Ok(Row { label: words(l), symbol: symbol(l) });
            }
            if !v.is_object() {
                return Err(format!("row {}: a look's name or {{label, look, fill, fills, strokes}}", i + 1));
            }
            let look = ps(v, "look").map(find).transpose()?;
            let mut sym = look
                .map_or_else(|| json!({"fill": null, "fills": [], "strokes": [{"color": "#222222", "width": 1.0}], "area": false}), symbol);
            for k in ["fill", "fills", "strokes"] {
                if let Some(x) = v.get(k).filter(|x| !x.is_null()) {
                    sym[k] = x.clone();
                    if k != "strokes" {
                        sym["area"] = json!(true);
                    }
                }
            }
            let label = ps(v, "label").map(str::trim).filter(|l| !l.is_empty()).map(|l| l.chars().take(200).collect());
            let label = label.or_else(|| look.map(words)).ok_or_else(|| format!("row {}: a label or a look is needed", i + 1))?;
            Ok(Row { label, symbol: sym })
        })
        .collect()
}

pub(super) const ROW_LABEL: &str = "Legend row: label";

pub(in crate::cmd::layout) fn legend_kit(s: &mut Session, p: &Value) -> CmdResult {
    let li = index(s, p)?;
    if p.get("signs").is_some_and(|v| !v.is_null()) {
        return super::signs::sign_rows(s, p, li);
    }
    let rows = rows_of(p, ps(p, "lang") == Some("km"))?;
    let num = |k: &str, d: f64, lo: f64, hi: f64| match p.get(k).filter(|v| !v.is_null()) {
        None => Ok(d),
        Some(v) => v.as_f64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("{k} is {lo} to {hi}")),
    };
    let size = num("size", 9.0, 5.0, 24.0)?;
    let w = num("w", 70.0, 30.0, 300.0)?;
    let columns = num("columns", 1.0, 1.0, 6.0)?.round() as usize;
    let l = s.project.layouts.get(li).ok_or("open a layout first")?;
    room(l, rows.len() * 3)?;
    let (row_h, swatch, gap) = ((size * 0.3528 * 2.0).max(6.0), (w * 0.22).clamp(12.0, 30.0), 6.0);
    let per = rows.len().div_ceil(columns);
    // Where given; else under the page's last row, a new column started when that is off the page.
    let placed: Vec<(f64, f64, f64, f64)> =
        l.elements.iter().filter(|e| e.name == ROW_LABEL).map(|e| (e.x, e.y, e.x + e.w + swatch + 2.0, e.y + e.h)).collect();
    let (dx, dy) = match placed.last() {
        None => (15.0, 15.0),
        Some((x, _, right, bottom)) if bottom + per as f64 * row_h > l.height - 10.0 => {
            let top = placed.iter().filter(|r| (r.0 - x).abs() < 0.5).map(|r| r.1).fold(f64::MAX, f64::min);
            (right + gap, top)
        }
        Some((x, _, _, bottom)) => (*x, *bottom),
    };
    let (x, y) = (num("x", dx, -5000.0, 5000.0)?, num("y", dy, -5000.0, 5000.0)?);
    let (pw, ph) = (l.width, l.height);
    let (mut ids, mut long) = (Vec::new(), 0usize);
    let label_w = w - swatch - 2.0;
    for (i, row) in rows.iter().enumerate() {
        let (rx, ry) = (x + (i / per) as f64 * (w + gap), y + (i % per) as f64 * row_h);
        let group = s.project.layouts.get(li).map(Layout::new_group);
        let mut row_ids = Vec::with_capacity(3);
        let mut keep = |s: &mut Session, r: CmdResult, name: &str| -> Result<(), String> {
            let id = r?.get("element").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or("a row's part wasn't added")?;
            if let Some(e) = s.project.layouts.get_mut(li).and_then(|l| l.element_mut(id)) {
                (e.name, e.group) = (name.to_string(), group);
            }
            row_ids.push(id);
            Ok(())
        };
        let label = json!({"layout": li, "kind": "text", "text": row.label, "size": size, "valign": "middle", "x": rx, "y": ry, "w": label_w, "h": row_h});
        let r = add_element(s, &label);
        keep(s, r, ROW_LABEL)?;
        // The dotted leader, from the label's last letter to the symbol.
        let words = crate::render::report::width_mm(&row.label, size as f32, false);
        long += usize::from(words > label_w);
        let (from, to, ly) = (rx + words + 1.5, rx + label_w, ry + row_h / 2.0 + size * 0.3528 * 0.3);
        if to - from > 3.0 {
            let r = add_path(
                s,
                &json!({"layout": li, "nodes": [[from, ly], [to, ly]], "color": "#333333", "width": 0.6, "dash": [0.6, 1.8], "cap": "flat"}),
            );
            keep(s, r, "Legend row: leader")?;
        }
        let (sx, sy, sh) = (rx + w - swatch, ry + row_h * 0.12, row_h * 0.76);
        let mut q = json!({"layout": li, "strokes": row.symbol["strokes"]});
        if row.symbol["area"] == json!(true) {
            (q["shape"], q["x"], q["y"], q["w"], q["h"]) = (json!("rectangle"), json!(sx), json!(sy), json!(swatch), json!(sh));
            (q["fill"], q["fills"]) = (row.symbol["fill"].clone(), row.symbol["fills"].clone());
        } else {
            let mid = ry + row_h / 2.0;
            q["nodes"] = json!([[sx, mid], [sx + swatch, mid]]);
        }
        let r = add_path(s, &q);
        keep(s, r, "Legend row: symbol")?;
        ids.extend(row_ids);
    }
    if long > 0 {
        s.notify(format!("Legend Kit: {long} label(s) are longer than their column and run into the symbol: give a wider column (w) or smaller text (size)"), false);
    }
    let (right, bottom) = (x + columns.min(rows.len().div_ceil(per)) as f64 * (w + gap) - gap, y + per as f64 * row_h);
    if x < 0.0 || y < 0.0 || right > pw || bottom > ph {
        s.notify("Legend Kit: some rows run past the page's edge".to_string(), false);
    }
    Ok(json!({"rows": rows.len(), "element": ids.first(), "elements": ids}))
}

#[cfg(test)]
mod tests {
    use rustgis_map::layout::ElementKind;
    use serde_json::{Value, json};

    use crate::{Project, Session};

    fn page() -> Session {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"name": "L", "template": "blank", "page": "a4", "orientation": "portrait"})).unwrap();
        s
    }

    fn id(v: &Value) -> u32 {
        v["element"].as_u64().unwrap() as u32
    }

    #[test]
    fn a_whole_legend_and_rows_under_it() {
        let mut s = page();
        let r = s.run("layout.legendKit", &json!({"columns": 2, "lang": "km"})).unwrap();
        let rows = r["rows"].as_u64().unwrap() as usize;
        assert_eq!(rows, super::legend_looks().iter().filter(|l| l.standard).count());
        let l = &s.project.layouts[0];
        let labels: Vec<_> = l.elements.iter().filter(|e| e.name == super::ROW_LABEL).collect();
        assert_eq!(labels.len(), rows);
        // Two columns, each row a group whose symbol ends its row.
        let mut xs: Vec<i64> = labels.iter().map(|e| (e.x * 10.0) as i64).collect();
        xs.dedup();
        assert_eq!(xs.len(), 2);
        assert!(l.group_of(labels[0].id).len() >= 2);
        let last = labels.last().map(|e| (e.x, e.y + e.h)).unwrap();
        // One more row, the user's own, goes under the last.
        let r = s.run("layout.legendKit", &json!({"rows": [{"label": "Pagoda land", "fill": "#FFE08A"}]})).unwrap();
        let e = s.project.layouts[0].element(id(&r)).unwrap();
        assert!((e.x - last.0).abs() < 1e-6 && (e.y - last.1).abs() < 1e-6);
        assert!(s.run("layout.legendKit", &json!({"rows": ["nothing"]})).unwrap_err().contains("rice"));
        assert!(s.run("layout.legendKit", &json!({"rows": [{"fill": "#FFFFFF"}]})).is_err());
    }

    #[test]
    fn groups_are_copied_arranged_and_let_go() {
        let mut s = page();
        let add = |s: &mut Session, x: f64| {
            id(&s.run("layout.addPath", &json!({"shape": "rectangle", "x": x, "y": 10, "w": 10, "h": 10})).unwrap())
        };
        let (a, b, c) = (add(&mut s, 10.0), add(&mut s, 30.0), add(&mut s, 50.0));
        s.run("layout.group", &json!({"elements": [a, b]})).unwrap();
        assert_eq!(s.project.layouts[0].group_of(b), vec![a, b]);
        // To the front, both keep their order over the third.
        s.run("layout.arrange", &json!({"element": a, "to": "front"})).unwrap();
        let order = |s: &Session| s.project.layouts[0].elements.iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(order(&s), vec![c, a, b]);
        s.run("layout.arrange", &json!({"element": b, "to": "back"})).unwrap();
        assert_eq!(order(&s), vec![a, b, c]);
        let r = s.run("layout.duplicateElement", &json!({"element": b})).unwrap();
        assert_eq!(r["elements"].as_array().unwrap().len(), 2);
        let l = &s.project.layouts[0];
        assert_ne!(l.element(id(&r)).unwrap().group, l.element(b).unwrap().group);
        s.run("layout.ungroup", &json!({"elements": [a]})).unwrap();
        assert_eq!(s.project.layouts[0].group_of(b), vec![b]);
        assert!(s.run("layout.ungroup", &json!({"elements": [a]})).is_err());
        assert!(s.run("layout.group", &json!({"elements": [a]})).is_err());
    }

    #[test]
    fn shapes_are_cut_and_styled_and_saved_items_placed() {
        let mut s = page();
        let big =
            id(&s.run("layout.addPath", &json!({"shape": "rectangle", "x": 10, "y": 10, "w": 40, "h": 40, "fill": "#FF0000"})).unwrap());
        let hole = id(&s.run("layout.addElement", &json!({"kind": "ellipse", "x": 20, "y": 20, "w": 20, "h": 20})).unwrap());
        let r = s.run("layout.combine", &json!({"elements": [hole, big], "how": "subtract"})).unwrap();
        assert_eq!((id(&r), r["outlines"].as_u64()), (big, Some(2)));
        let l = &s.project.layouts[0];
        assert!(l.element(hole).is_none());
        let ElementKind::Path(path) = &l.element(big).unwrap().kind else { panic!("not a path") };
        assert_eq!(path.rings.len(), 1);
        // The page shows the hole, and red round it.
        let page = crate::render::layout::render(&s.project.layouts[0], &mut s.project.maps, 96.0, &Default::default()).unwrap();
        let at = |x: f64, y: f64| page.pixel((x / 25.4 * 96.0) as u32, (y / 25.4 * 96.0) as u32).unwrap();
        assert!(at(30.0, 30.0).green() > 200, "the hole");
        assert!(at(14.0, 14.0).green() < 60 && at(14.0, 14.0).red() > 200, "the shape");
        // Its style on another; a text has none to take.
        let to = id(&s.run("layout.addPath", &json!({"shape": "star", "x": 80, "y": 10, "w": 20, "h": 20})).unwrap());
        s.run("layout.copyStyle", &json!({"from": big, "elements": [to]})).unwrap();
        let ElementKind::Path(p) = &s.project.layouts[0].element(to).unwrap().kind else { panic!("not a path") };
        assert_eq!(p.fill.0, [255, 0, 0, 255]);
        // Kept as it is saved, and placed again as a group.
        let items: Vec<Value> = s.project.layouts[0].elements.iter().map(|e| serde_json::to_value(e).unwrap()).collect();
        let r = s.run("layout.addItems", &json!({"items": items, "x": 100, "y": 100})).unwrap();
        let l = &s.project.layouts[0];
        assert_eq!(l.group_of(id(&r)).len(), 2);
        let e = l.element(id(&r)).unwrap();
        assert!((e.x - 100.0).abs() < 1e-6 && (e.y - 100.0).abs() < 1e-6);
        assert!(s.run("layout.addItems", &json!({"items": [{"id": 1}]})).is_err());
        let apart = json!({"elements": [big, to], "how": "intersect"});
        assert!(s.run("layout.combine", &apart).unwrap_err().contains("nothing is left"));
    }
}
