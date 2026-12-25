//! Drawing on the page, as an illustration program does: the Pen (click for corners, drag for
//! curves, click the first node to close, double-click or Enter to finish), the Pencil (drag
//! freehand; the line comes back smooth), and Polygon and Star (drag their box). With the Select
//! tool, a drawn path shows its nodes: drag a node or a curve handle, Alt-click a node to turn it
//! between a corner and a curve, double-click the path to add a node, Delete to remove the one
//! chosen.

use super::*;
use egui::{Key, PointerButton};
use rustgis_engine::map::layout::{DrawnPath, PathNode};

/// Which part of a node is held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Node,
    In,
    Out,
}

/// What drawing is under way.
#[derive(Default)]
pub(crate) struct DrawState {
    /// The Pen's nodes so far (mm on the page), and whether the last one's handle is being pulled.
    pen: Vec<PathNode>,
    pen_pull: bool,
    /// A path's nodes being moved (mm on the page), by element, until the drag ends.
    edit: Option<(u32, Vec<PathNode>)>,
    /// The node or handle held, by element.
    grab: Option<(u32, usize, Part)>,
    /// The brush chosen last, for the Brush tool.
    pub(crate) brush: Option<rustgis_engine::map::layout::PathBrush>,
    /// The node chosen, by element.
    pub(crate) node: Option<(u32, usize)>,
    /// The eyedropper's path and what it sets: "fill", or "stroke" and the stroke's place.
    pub(crate) pick: Option<(u32, &'static str, usize)>,
}

impl DrawState {
    pub(crate) fn clear(&mut self) {
        self.pen.clear();
        self.pen_pull = false;
        self.edit = None;
        self.grab = None;
    }
}

/// Whether `tool` is one of the drawing tools.
pub(super) fn is_drawing(tool: &str) -> bool {
    matches!(tool, "pen" | "pencil" | "polygonShape" | "star" | "rectangleShape" | "eyedrop" | "brush") || design::is_tool(tool)
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A node as `layout.addPath` takes it.
fn node_json(n: &PathNode) -> Value {
    if n.is_smooth() { json!({"x": n.x, "y": n.y, "in": n.handle_in, "out": n.handle_out}) } else { json!([n.x, n.y]) }
}

fn nodes_json(nodes: &[PathNode]) -> Value {
    Value::Array(nodes.iter().map(node_json).collect())
}

/// A drawing tool on the page: what the pointer does with it.
pub(super) fn tool(app: &mut RustGisApp, ui: &mut Ui, resp: &egui::Response, li: usize, page: Rect, s: f32, tool: &str) {
    let at = resp.interact_pointer_pos().map(|p| to_mm(page, s, p));
    let origin = ui.input(|i| i.pointer.press_origin()).map(|p| to_mm(page, s, p));
    let near = 8.0 / f64::from(s.max(0.01));
    if design::is_tool(tool) {
        design::tool(app, ui, resp, li, page, s, tool);
        return;
    }
    match tool {
        "pen" => {
            if ui.input(|i| i.key_pressed(Key::Enter)) && !ui.ctx().egui_wants_keyboard_input() {
                finish_pen(app, li, false);
                return;
            }
            if resp.double_clicked() {
                // The double-click's second click put a node where the first did.
                let pen = &mut app.layout.draw.pen;
                if pen.len() >= 2 && pen.get(pen.len() - 2).zip(pen.last()).is_some_and(|(a, b)| dist((a.x, a.y), (b.x, b.y)) < near) {
                    pen.pop();
                }
                finish_pen(app, li, false);
                return;
            }
            if resp.drag_started_by(PointerButton::Primary)
                && let Some(o) = origin
            {
                let st = &mut app.layout.draw;
                if st.pen.len() >= 2 && st.pen.first().is_some_and(|f| dist((f.x, f.y), o) < near) {
                    finish_pen(app, li, true);
                    return;
                }
                st.pen.push(PathNode::corner(o.0, o.1));
                st.pen_pull = true;
            }
            if app.layout.draw.pen_pull
                && resp.dragged()
                && let (Some(p), Some(n)) = (at, app.layout.draw.pen.last_mut())
            {
                n.handle_out = Some([p.0, p.1]);
                n.handle_in = Some([2.0 * n.x - p.0, 2.0 * n.y - p.1]);
            }
            if resp.drag_stopped() {
                app.layout.draw.pen_pull = false;
            }
            if resp.clicked()
                && let Some(p) = at
            {
                let st = &mut app.layout.draw;
                if st.pen.len() >= 2 && st.pen.first().is_some_and(|f| dist((f.x, f.y), p) < near) {
                    finish_pen(app, li, true);
                } else {
                    st.pen.push(PathNode::corner(p.0, p.1));
                }
            }
        }
        "eyedrop" => {
            if resp.clicked()
                && let Some(p) = at
            {
                eyedrop(app, li, p);
            }
        }
        "pencil" | "brush" => {
            if resp.drag_started_by(PointerButton::Primary) {
                app.layout.sketch.clear();
                if let Some(o) = origin {
                    app.layout.sketch.push(o);
                }
            }
            if resp.dragged()
                && let Some(p) = at
                && app.layout.sketch.last().is_none_or(|l| dist(*l, p) > 0.3)
                && app.layout.sketch.len() < 20_000
            {
                app.layout.sketch.push(p);
            }
            if resp.drag_stopped() {
                let pts = std::mem::take(&mut app.layout.sketch);
                if pts.len() < 2 {
                    return;
                }
                // Ended back near its start: a closed shape.
                let closed = tool == "pencil" && pts.len() > 4 && pts.first().zip(pts.last()).is_some_and(|(a, b)| dist(*a, *b) < 3.0);
                let pts = if closed { &pts[..pts.len() - 1] } else { &pts[..] };
                let nodes = DrawnPath::smooth_freehand(pts, 0.35, closed);
                let mut q = json!({"layout": li, "nodes": nodes_json(&nodes), "closed": closed, "name": "Freehand"});
                if tool == "brush" {
                    // The brush chosen last, else ink: a mark, not a shape, open and unfilled.
                    let brush = app.layout.draw.brush.unwrap_or(rustgis_engine::map::layout::PathBrush::Taper);
                    q["name"] = json!("Brush stroke");
                    (q["closed"], q["fill"]) = (json!(false), Value::Null);
                    q["strokes"] = json!([{"color": "#222222", "width": 5.0, "brush": brush.code()}]);
                }
                add(app, q);
            }
        }
        _ => {
            // Polygon, Star and Swatch: their box dragged (Shift: square).
            let shape = match tool {
                "star" => "star",
                "rectangleShape" => "rectangle",
                _ => "polygon",
            };
            if resp.drag_started_by(PointerButton::Primary) {
                app.layout.sketch.clear();
                if let Some(o) = origin {
                    app.layout.sketch.push(o);
                }
            }
            if resp.dragged()
                && let (Some(p), Some(&start)) = (at, app.layout.sketch.first())
            {
                let square = ui.input(|i| i.modifiers.shift);
                let p = if square {
                    let d = (p.0 - start.0).abs().max((p.1 - start.1).abs());
                    (start.0 + d * (p.0 - start.0).signum(), start.1 + d * (p.1 - start.1).signum())
                } else {
                    p
                };
                app.layout.sketch.truncate(1);
                app.layout.sketch.push(p);
            }
            if resp.drag_stopped() {
                let pts = std::mem::take(&mut app.layout.sketch);
                let (Some(a), Some(b)) = (pts.first(), pts.get(1)) else { return };
                let (x, y, w, h) = (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
                if w < 1.0 || h < 1.0 {
                    return;
                }
                add(app, json!({"layout": li, "shape": shape, "x": x, "y": y, "w": w, "h": h}));
                // Drawn: the pointer selects and moves it next.
                app.layout.tool = None;
            } else if resp.clicked()
                && let Some(p) = at
            {
                // A click: one of a usual size about it.
                add(app, json!({"layout": li, "shape": shape, "x": p.0 - 10.0, "y": p.1 - 10.0, "w": 20.0, "h": 20.0}));
                app.layout.tool = None;
            }
        }
    }
}

/// The colour an element shows most: a path's or shape's fill (its first stroke's or outline's
/// when it has none), a line's or text's colour, else its background's.
fn colour_of(e: &rustgis_engine::map::layout::Element) -> Option<rustgis_engine::map::Rgba> {
    let shown = |c: rustgis_engine::map::Rgba| (c.0[3] > 0).then_some(c);
    match &e.kind {
        ElementKind::Path(p) => {
            shown(p.fill).or_else(|| p.fills.iter().find_map(|f| f.color)).or_else(|| p.strokes.first().map(|s| s.color))
        }
        ElementKind::Rectangle { fill, outline, .. } | ElementKind::Ellipse { fill, outline, .. } => shown(*fill).or(Some(*outline)),
        ElementKind::Line { color, .. } | ElementKind::Text { color, .. } => Some(*color),
        _ => None,
    }
    .or_else(|| e.background.map(|b| b.fill))
}

/// The eyedropper's click at `p` (mm): the colour of the uppermost item there, other than the
/// path it is for, put in that path's fill or stroke.
fn eyedrop(app: &mut RustGisApp, li: usize, p: (f64, f64)) {
    let Some((id, what, i)) = app.layout.draw.pick else {
        app.layout.tool = None;
        return;
    };
    let Some(layout) = app.session.project.layouts.get(li) else { return };
    let found = layout.elements.iter().rev().filter(|e| e.id != id).find_map(|e| {
        let (x, y) = e.unturned(p.0, p.1);
        (x >= e.x && x <= e.x + e.w && y >= e.y && y <= e.y + e.h).then(|| colour_of(e)).flatten()
    });
    let strokes: Vec<Value> = match layout.element(id).map(|e| &e.kind) {
        Some(ElementKind::Path(path)) => path.strokes.iter().map(|s| json!({"color": s.color.hex(), "width": s.width})).collect(),
        _ => Vec::new(),
    };
    let Some(c) = found else {
        app.session.notify(tl!("No colour to take there: click a shape, a line or a text"), true);
        return;
    };
    let q = if what == "fill" {
        json!({"layout": li, "element": id, "fill": c.hex()})
    } else {
        // Only the colour of the one stroke changes; the rest of each stroke stays as it is.
        let mut all = strokes;
        match all.get_mut(i) {
            Some(o) => o["color"] = json!(c.hex()),
            None => return,
        }
        let all: Vec<Value> = all
            .into_iter()
            .map(|mut o| {
                if let Some(m) = o.as_object_mut() {
                    m.remove("width");
                }
                o
            })
            .collect();
        json!({"layout": li, "element": id, "strokes": all})
    };
    // A stroke's other settings are kept: setPath fills them from the stroke it had.
    if let Err(e) = app.run_by_user("layout.setPath", q) {
        app.session.notify(e, true);
    }
    app.layout.draw.pick = None;
    app.layout.tool = None;
    app.layout.selected = Some(id);
}

fn add(app: &mut RustGisApp, p: Value) {
    match app.run_by_user("layout.addPath", p) {
        Ok(v) => app.layout.selected = v["element"].as_u64().and_then(|v| u32::try_from(v).ok()),
        Err(e) => app.session.notify(e, true),
    }
}

/// Adds the Pen's path, open or `closed`, and starts the next.
pub(super) fn finish_pen(app: &mut RustGisApp, li: usize, closed: bool) {
    let nodes = std::mem::take(&mut app.layout.draw.pen);
    app.layout.draw.pen_pull = false;
    if nodes.len() < 2 {
        return;
    }
    add(app, json!({"layout": li, "nodes": nodes_json(&nodes), "closed": closed}));
}

/// The selected path's nodes on the page with the Select tool: dragged, turned, added, removed.
/// Whether the pointer was taken.
pub(super) fn nodes(app: &mut RustGisApp, ui: &mut Ui, resp: &egui::Response, layout: &Layout, li: usize, page: Rect, s: f32) -> bool {
    let Some(id) = app.layout.selected else { return false };
    let Some(e) = layout.element(id) else { return false };
    let ElementKind::Path(path) = &e.kind else { return false };
    if e.locked || e.rotation() != 0.0 || !app.layout.extra.is_empty() {
        return false;
    }
    let nodes = path.on_page((e.x, e.y, e.w, e.h));
    let st = &app.layout.draw;
    let live = st.edit.as_ref().filter(|(eid, _)| *eid == id).map_or_else(|| nodes.clone(), |(_, n)| n.clone());
    let reach = 7.0 / s.max(0.01);
    let hit = |p: Pos2| -> Option<(usize, Part)> {
        let m = to_mm(page, s, p);
        let close = |q: [f64; 2]| dist((q[0], q[1]), m) <= f64::from(reach);
        live.iter()
            .enumerate()
            .find_map(|(i, n)| {
                if n.handle_in.is_some_and(close) {
                    Some((i, Part::In))
                } else if n.handle_out.is_some_and(close) {
                    Some((i, Part::Out))
                } else {
                    None
                }
            })
            .or_else(|| live.iter().position(|n| close([n.x, n.y])).map(|i| (i, Part::Node)))
    };
    let commit = |app: &mut RustGisApp, nodes: &[PathNode]| {
        if let Err(err) = app.run_by_user("layout.setPath", json!({"layout": li, "element": id, "nodes": nodes_json(nodes)})) {
            app.session.notify(err, true);
        }
    };
    // Delete takes out the chosen node (a path keeps two).
    if let Some((nid, ni)) = app.layout.draw.node
        && nid == id
        && nodes.len() > 2
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Delete) || i.consume_key(egui::Modifiers::NONE, Key::Backspace))
    {
        let mut n = nodes.clone();
        if ni < n.len() {
            n.remove(ni);
            app.layout.draw.node = None;
            commit(app, &n);
            return true;
        }
    }
    let press = ui.input(|i| i.pointer.press_origin());
    if resp.drag_started_by(PointerButton::Primary)
        && let Some((i, part)) = press.and_then(hit)
    {
        let st = &mut app.layout.draw;
        st.grab = Some((id, i, part));
        st.edit = Some((id, live.clone()));
        st.node = Some((id, i));
        return true;
    }
    if let Some((gid, i, part)) = app.layout.draw.grab
        && gid == id
    {
        let alt = ui.input(|i| i.modifiers.alt);
        if let (Some(p), Some((_, edit))) = (resp.interact_pointer_pos().map(|p| to_mm(page, s, p)), app.layout.draw.edit.as_mut())
            && let Some(n) = edit.get_mut(i)
        {
            match part {
                Part::Node => {
                    let (dx, dy) = (p.0 - n.x, p.1 - n.y);
                    let shift = |h: Option<[f64; 2]>| h.map(|h| [h[0] + dx, h[1] + dy]);
                    (n.x, n.y, n.handle_in, n.handle_out) = (p.0, p.1, shift(n.handle_in), shift(n.handle_out));
                }
                // A handle pulled moves the other opposite it, keeping the curve smooth (Alt:
                // apart, a corner between two curves).
                Part::In => {
                    n.handle_in = Some([p.0, p.1]);
                    if !alt && n.handle_out.is_some() {
                        n.handle_out = Some([2.0 * n.x - p.0, 2.0 * n.y - p.1]);
                    }
                }
                Part::Out => {
                    n.handle_out = Some([p.0, p.1]);
                    if !alt && n.handle_in.is_some() {
                        n.handle_in = Some([2.0 * n.x - p.0, 2.0 * n.y - p.1]);
                    }
                }
            }
            ui.ctx().request_repaint();
        }
        if resp.drag_stopped() {
            let st = &mut app.layout.draw;
            st.grab = None;
            if let Some((_, edit)) = st.edit.take() {
                commit(app, &edit);
            }
        }
        return true;
    }
    if resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        // On a node: nothing more; on the path: a node added there.
        if hit(p).is_some() {
            return true;
        }
        let m = to_mm(page, s, p);
        if let Some(after) = segment_at(path, (e.x, e.y, e.w, e.h), m, f64::from(reach) * 1.5) {
            let mut n = nodes.clone();
            n.insert(after + 1, PathNode::corner(m.0, m.1));
            app.layout.draw.node = Some((id, after + 1));
            commit(app, &n);
            return true;
        }
        return false;
    }
    if resp.clicked()
        && let Some((i, part)) = resp.interact_pointer_pos().and_then(hit)
    {
        app.layout.draw.node = Some((id, i));
        // Alt-click: a corner made a curve (handles along its neighbours) or a curve a corner.
        if part == Part::Node && ui.input(|i| i.modifiers.alt) {
            let mut n = nodes.clone();
            let len = n.len();
            let closed = path.closed;
            let prev = if i > 0 {
                n.get(i - 1).copied()
            } else if closed {
                n.last().copied()
            } else {
                None
            };
            let next = if i + 1 < len {
                n.get(i + 1).copied()
            } else if closed {
                n.first().copied()
            } else {
                None
            };
            if let Some(node) = n.get_mut(i) {
                if node.is_smooth() {
                    (node.handle_in, node.handle_out) = (None, None);
                } else {
                    let (a, b) = (prev.map_or((node.x, node.y), |p| (p.x, p.y)), next.map_or((node.x, node.y), |p| (p.x, p.y)));
                    let (tx, ty) = ((b.0 - a.0) / 6.0, (b.1 - a.1) / 6.0);
                    node.handle_in = Some([node.x - tx, node.y - ty]);
                    node.handle_out = Some([node.x + tx, node.y + ty]);
                }
            }
            commit(app, &n);
        }
        return true;
    }
    false
}

/// The piece of `path` (in box `bx`) within `reach` of `m` (mm): the node it starts from.
fn segment_at(path: &DrawnPath, bx: (f64, f64, f64, f64), m: (f64, f64), reach: f64) -> Option<usize> {
    let n = path.nodes.len();
    let count = if path.closed && n > 2 { n } else { n.saturating_sub(1) };
    let mut best: Option<(f64, usize)> = None;
    for i in 0..count {
        // The one piece as a path of its own, cut into points.
        let (Some(a), Some(b)) = (path.nodes.get(i), path.nodes.get((i + 1) % n)) else { continue };
        let piece = DrawnPath {
            nodes: vec![*a, *b],
            closed: false,
            fill: path.fill,
            strokes: Vec::new(),
            fills: Vec::new(),
            rings: Vec::new(),
            effects: Default::default(),
        };
        let pts = piece.flattened(bx);
        for w in pts.windows(2) {
            let d = point_segment(m, w[0], w[1]);
            if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, i));
            }
        }
    }
    best.map(|(_, i)| i)
}

fn point_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// The Pen's path so far with its rubber band to the pointer, a Polygon's or Star's box, and the
/// selected path's nodes and handles.
pub(super) fn overlay(app: &RustGisApp, painter: &egui::Painter, layout: &Layout, page: Rect, s: f32, pointer: Option<Pos2>) {
    let accent = Color32::from_rgb(0x16, 0x7A, 0xD8);
    let on = |p: (f64, f64)| to_screen(page, s, p);
    let curve = |nodes: &[PathNode], closed: bool| -> Vec<Pos2> {
        let Some(((x, y, w, h), fit)) = DrawnPath::from_page(nodes) else { return Vec::new() };
        DrawnPath {
            nodes: fit,
            closed,
            fill: rustgis_engine::map::Rgba::TRANSPARENT,
            strokes: Vec::new(),
            fills: Vec::new(),
            rings: Vec::new(),
            effects: Default::default(),
        }
        .flattened((x, y, w, h))
        .into_iter()
        .map(on)
        .collect()
    };
    let st = &app.layout.draw;
    if app.layout.tool == Some("pen") && !st.pen.is_empty() {
        let mut pts = curve(&st.pen, false);
        if st.pen.len() == 1 {
            pts = st.pen.iter().map(|n| on((n.x, n.y))).collect();
        }
        if let (Some(p), false) = (pointer, st.pen_pull) {
            pts.push(p);
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.6, accent)));
        for n in &st.pen {
            handles(painter, n, on, accent);
            painter.rect_filled(Rect::from_center_size(on((n.x, n.y)), vec2(6.0, 6.0)), CornerRadius::ZERO, accent);
        }
    }
    if matches!(app.layout.tool, Some("polygonShape" | "star" | "rectangleShape"))
        && let (Some(a), Some(b)) = (app.layout.sketch.first(), app.layout.sketch.get(1))
    {
        painter.rect_stroke(Rect::from_two_pos(on(*a), on(*b)), CornerRadius::ZERO, Stroke::new(1.2, accent), egui::StrokeKind::Middle);
    }
    if matches!(app.layout.tool, Some("pencil" | "brush")) && app.layout.sketch.len() > 1 {
        painter.add(egui::Shape::line(app.layout.sketch.iter().map(|p| on(*p)).collect(), Stroke::new(1.6, accent)));
    }
    // The selected path's nodes.
    if app.layout.tool.is_none()
        && let Some(id) = app.layout.selected
        && let Some(e) = layout.element(id)
        && let ElementKind::Path(path) = &e.kind
        && !e.locked
        && e.rotation() == 0.0
    {
        let nodes = st.edit.as_ref().filter(|(eid, _)| *eid == id).map_or_else(|| path.on_page((e.x, e.y, e.w, e.h)), |(_, n)| n.clone());
        if st.edit.is_some() {
            painter.add(egui::Shape::line(curve(&nodes, path.closed), Stroke::new(1.4, accent)));
        }
        for (i, n) in nodes.iter().enumerate() {
            handles(painter, n, on, accent);
            let chosen = st.node == Some((id, i));
            let r = Rect::from_center_size(on((n.x, n.y)), vec2(7.0, 7.0));
            painter.rect_filled(r, CornerRadius::ZERO, if chosen { accent } else { Color32::WHITE });
            painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.2, accent), egui::StrokeKind::Middle);
        }
    }
}

/// A node's curve handles: a line to each and a dot at its end.
fn handles(painter: &egui::Painter, n: &PathNode, on: impl Fn((f64, f64)) -> Pos2, accent: Color32) {
    for h in [n.handle_in, n.handle_out].into_iter().flatten() {
        let (a, b) = (on((n.x, n.y)), on((h[0], h[1])));
        painter.line_segment([a, b], Stroke::new(1.0, accent));
        painter.circle_filled(b, 3.2, Color32::WHITE);
        painter.circle_stroke(b, 3.2, Stroke::new(1.2, accent));
    }
}
