//! A drawing as the elements of a page layout: each line, mark and name its own, a station's
//! together, to change there or to write as PNG, SVG or PDF.

use rustgis_map::Rgba;
use rustgis_map::layout::{
    DrawnPath, ElementKind, FontFamily, LINE_SPACING, Layout, PathNode, PathStroke, TextAlign, TextCase, TextVAlign,
};
use rustgis_map::symbology::{Dash, LineCap};

use super::{Align, Drawing, Metro, Of, Part, Pen};

/// The most elements a page takes with each mark its own; past it, marks alike are one shape.
const MOST: usize = 460;
const MM: f64 = 72.0 / 25.4;

/// `d` on a page of its own, a margin round it. `m` gives the elements' names.
pub fn page(m: &Metro, d: &Drawing, margin: f64) -> Layout {
    let [x0, y0, x1, y1] = d.bounds;
    let name = [&m.title, &m.name].into_iter().find(|n| !n.trim().is_empty()).map_or("Metro Map", |n| n.trim());
    let mut l = Layout::new(name, (x1 - x0 + 2.0 * margin).max(10.0), (y1 - y0 + 2.0 * margin).max(10.0));
    l.paper = (d.paper != Rgba::rgb(0xFF, 0xFF, 0xFF)).then_some(d.paper);
    fill(&mut l, m, d, [margin - x0, margin - y0], 1.0);
    l
}

/// Adds `d` to a page, `k` times as large and then moved by `by` millimetres; the elements made.
pub fn fill(l: &mut Layout, m: &Metro, d: &Drawing, by: [f64; 2], k: f64) -> Vec<u32> {
    let joined = d.parts.len() + l.elements.len() > MOST;
    let to = |p: [f64; 2]| [p[0] * k + by[0], p[1] * k + by[1]];
    let moved = |n: &PathNode| {
        let [x, y] = to([n.x, n.y]);
        PathNode { x, y, handle_in: n.handle_in.map(to), handle_out: n.handle_out.map(to) }
    };
    // Shapes, then the words over them.
    let mut made: Vec<(Of, (f64, f64, f64, f64), ElementKind)> = Vec::new();
    let mut alike: Vec<(Of, Vec<Vec<PathNode>>, bool, Option<Rgba>, &[Pen], bool)> = Vec::new();
    let mut words = Vec::new();
    for p in &d.parts {
        match p {
            Part::Path { of, nodes, closed, fill, pens, flat } => {
                let nodes: Vec<PathNode> = nodes.iter().map(moved).collect();
                let mark = matches!(of, Of::Station(_));
                let same = alike
                    .iter_mut()
                    .find(|a| joined && mark && *closed && matches!(a.0, Of::Station(_)) && a.2 && a.3 == *fill && a.4 == pens.as_slice());
                match same {
                    Some(a) => a.1.push(nodes),
                    None => alike.push((*of, vec![nodes], *closed, *fill, pens, *flat)),
                }
            }
            Part::Text { of, text, mid, size, pt, align, bold, color, angle } => {
                let mid = to(*mid);
                // (A little wider than measured, so nothing is cut; that room is behind the words.)
                let (w, h) = (size[0] * k + 1.0, size[1] * k);
                let (align, off) = match align {
                    Align::Left => (TextAlign::Left, 0.5),
                    Align::Center => (TextAlign::Center, 0.0),
                    Align::Right => (TextAlign::Right, -0.5),
                };
                let a = angle.to_radians();
                let at = (mid[0] + off * a.cos() - w / 2.0, mid[1] + off * a.sin() - h / 2.0, w, h);
                let kind = ElementKind::Text {
                    text: text.clone(),
                    size: pt * k,
                    color: *color,
                    bold: *bold,
                    italic: false,
                    align,
                    letter_spacing: 0.0,
                    font: FontFamily::Sans,
                    font_name: None,
                    rotation: if angle.abs() < 0.01 { 0.0 } else { *angle },
                    wrap: false,
                    valign: TextVAlign::Middle,
                    line_spacing: LINE_SPACING,
                    case: TextCase::None,
                };
                words.push((*of, at, kind));
            }
        }
    }
    for (of, outlines, closed, fill, pens, flat) in alike {
        let all: Vec<&[PathNode]> = outlines.iter().map(Vec::as_slice).collect();
        let Some((rect, fit)) = DrawnPath::outlines_from_page(&all) else { continue };
        let mut fit = fit.into_iter();
        let nodes = fit.next().unwrap_or_default();
        let strokes = pens.iter().map(|p| {
            let dash = Dash::new(&p.dash.iter().map(|v| (v * k * MM) as f32).collect::<Vec<_>>());
            let cap = if flat || dash.is_some() { LineCap::Butt } else { LineCap::Round };
            PathStroke { dash, cap, ..PathStroke::solid(p.color, p.width * k * MM) }
        });
        let path = DrawnPath {
            nodes,
            closed,
            fill: fill.unwrap_or(Rgba::TRANSPARENT),
            strokes: strokes.collect(),
            fills: Vec::new(),
            rings: fit.collect(),
            effects: Default::default(),
        };
        made.push((of, rect, ElementKind::Path(path)));
    }
    made.extend(words);
    let name = |of: Of| {
        let (own, or) = match of {
            Of::Area(i) => (m.areas.get(i).map(|a| &a.name), "Area"),
            Of::Line(i) => (m.lines.get(i).map(|l| &l.name), "Line"),
            Of::Station(s) => (m.station(s).map(|s| &s.name), "Station"),
            Of::Title => (None, "Title"),
            Of::Key => (None, "Key"),
        };
        own.map(|n| n.trim()).filter(|n| !n.is_empty()).unwrap_or(or).to_string()
    };
    let mut groups: std::collections::HashMap<Of, u32> = std::collections::HashMap::new();
    let mut ids = Vec::new();
    for (of, rect, kind) in made {
        let id = l.add(name(of), rect, kind);
        ids.push(id);
        // What is of one station, or the key, moves together.
        if matches!(of, Of::Station(_) | Of::Key) && !(joined && matches!(of, Of::Station(_))) {
            let group = groups.get(&of).copied().unwrap_or_else(|| l.new_group());
            groups.insert(of, group);
            if let Some(e) = l.element_mut(id) {
                e.group = Some(group);
            }
        }
    }
    ids
}
