//! Map views: two to four project maps at once, side by side or in a grid (View › Map Views),
//! each moved and zoomed in its own view and, while View › Link Views is on, following the others
//! as its link says: with them, at its own scale, or as a location map showing their extent.
//!
//! A view can also show only some of its map's layers (and tile layers), so one map can fill all
//! four: imagery in one, the true-colour image in another, NDVI and MNDWI in the others (LEE RS
//! Lab › Compare in 4 views). Views of one map move together. The view worked in is the active
//! one: its map is the active map, shown with the map's own layers (the Layers panel's ticks); a
//! click in another view makes it the active one, its layers becoming the map's.

use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::{Camera, Globe, Projection, ViewLink};
use rustgis_engine::render::View;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{Tokens, c32, semibold};

/// The Map Views menu (the map tabs' Map Views button, View › Map Views, the ribbon): one to
/// four views and how they're arranged, then Link Views and Link Cursors.
pub(crate) fn menu(ui: &mut Ui, app: &mut RustGisApp) {
    ui.set_min_width(crate::widgets::MENU_MIN_W);
    let n = slots(app).len().max(1);
    let arrange = app.ws.view_arrange;
    for (label, count, how) in [
        ("One map", 1, Arrange::Auto),
        ("Two, side by side", 2, Arrange::Columns),
        ("Two, one above the other", 2, Arrange::Rows),
        ("Two, wiped by a line you drag", 2, Arrange::Wipe),
        ("Three", 3, Arrange::Auto),
        ("Four, in a grid", 4, Arrange::Auto),
    ] {
        let on = n == count && (count != 2 || arrange == how || (how == Arrange::Columns && arrange == Arrange::Auto));
        if ui
            .selectable_label(on, tl!(label))
            .on_hover_text(tl!(
                "Missing maps are made as copies of this one. Each view's header picks its map, its layers, its link, and 3D."
            ))
            .clicked()
        {
            let _ = app.run("ui.mapViews", json!({"count": count, "arrange": how.name()}));
            ui.close();
        }
    }
    ui.separator();
    let mut linked = app.session.project.link_views;
    if ui.checkbox(&mut linked, tl!("Link Views")).on_hover_text(tl!("The views move and zoom together")).changed() {
        let _ = app.run("view.linkViews", json!({"on": linked}));
    }
    let mut cursors = app.ws.link_cursors;
    if ui.checkbox(&mut cursors, tl!("Link Cursors")).on_hover_text(tl!("Mark the pointer's place on the other views")).changed() {
        let _ = app.run("ui.linkCursors", Value::Null);
    }
}

/// The height of a view's header strip, above its map.
const HEADER_H: f32 = 32.0;

/// The most maps shown at once.
pub const MAX_VIEWS: usize = 4;

/// How the views share the map's room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrange {
    /// Two side by side, three as one large and two stacked beside it, four in a 2 × 2 grid.
    #[default]
    Auto,
    /// Side by side.
    Columns,
    /// One above the other.
    Rows,
    /// Two over the same place, either side of a line that is dragged across.
    Wipe,
    /// The same, above and below a line that is dragged up and down.
    WipeDown,
}

impl Arrange {
    fn parse(s: &str) -> Option<Arrange> {
        Some(match s.to_ascii_lowercase().as_str() {
            "auto" | "grid" => Arrange::Auto,
            "columns" | "side" | "sidebyside" | "side by side" => Arrange::Columns,
            "rows" | "stacked" => Arrange::Rows,
            "wipe" | "swipe" => Arrange::Wipe,
            "wipedown" | "wipe down" => Arrange::WipeDown,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Arrange::Auto => "auto",
            Arrange::Columns => "columns",
            Arrange::Rows => "rows",
            Arrange::Wipe => "wipe",
            Arrange::WipeDown => "wipeDown",
        }
    }
    /// Views over each other with a line between, while there are two.
    fn wipes(self, n: usize) -> bool {
        n == 2 && matches!(self, Arrange::Wipe | Arrange::WipeDown)
    }
}

/// A view: its map, by name, and the layers it shows (map and tile layers, by name), or none for
/// the map as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewSpec {
    pub map: String,
    pub layers: Option<Vec<String>>,
    /// Where it looks, when it moves by itself though another view shows the same map (else it
    /// moves with that map). The view worked in has none: it looks where its map does.
    pub camera: Option<Camera>,
    /// What its header calls it, in place of its map's name.
    pub title: String,
    /// The Earth Engine script's map it shows (its number there).
    pub script: Option<u64>,
}

impl ViewSpec {
    pub fn of(map: &str) -> ViewSpec {
        ViewSpec { map: map.to_string(), ..ViewSpec::default() }
    }
}

/// The views shown, as (map index, layers) in view order, while there are two or more: views of a
/// deleted or renamed map are dropped, and the active map, if in none, takes the active view.
pub(crate) fn slots(app: &mut RustGisApp) -> Vec<(usize, Option<Vec<String>>)> {
    let maps = &app.session.project.maps;
    let find = |v: &ViewSpec| maps.iter().position(|m| m.name.eq_ignore_ascii_case(&v.map));
    let mut out: Vec<(usize, ViewSpec)> = app.ws.views.iter().filter_map(|v| Some((find(v)?, v.clone()))).collect();
    out.truncate(MAX_VIEWS);
    if out.len() < 2 {
        return Vec::new();
    }
    let active = app.session.project.active_map;
    let mut k = app.ws.active_view.min(out.len() - 1);
    if out[k].0 != active {
        match out.iter().position(|s| s.0 == active) {
            Some(j) => k = j,
            None => out[k] = (active, ViewSpec::default()),
        }
    }
    for (i, v) in &mut out {
        v.map.clone_from(&maps[*i].name);
    }
    out[k].1.camera = None;
    let shown = out.iter().map(|(i, v)| (*i, v.layers.clone())).collect();
    app.ws.views = out.into_iter().map(|(_, v)| v).collect();
    app.ws.active_view = k;
    shown
}

/// The names of the layers and tile layers map `m` shows now.
fn shown_names(m: &rustgis_engine::map::Map) -> Vec<String> {
    m.layers
        .iter()
        .filter(|l| l.visible)
        .map(|l| l.name.clone())
        .chain(m.tiles.iter().filter(|t| t.visible).map(|t| t.name.clone()))
        .collect()
}

/// Shows on the active map just the layers and tile layers `names` (by the commands, so Undo and
/// the Layers panel follow).
fn apply_shown(app: &mut RustGisApp, names: &[String]) {
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    let m = app.session.map();
    let show: Vec<u32> = m.layers.iter().filter(|l| !l.visible && has(&l.name)).map(|l| l.id).collect();
    let hide: Vec<u32> = m.layers.iter().filter(|l| l.visible && !has(&l.name)).map(|l| l.id).collect();
    let tiles: Vec<(usize, bool)> =
        m.tiles.iter().enumerate().filter(|(_, t)| t.visible != has(&t.name)).map(|(i, t)| (i, has(&t.name))).collect();
    for (ids, on) in [(show, true), (hide, false)] {
        if !ids.is_empty() {
            let _ = app.run("layer.visibility", json!({"layer": ids, "visible": on}));
        }
    }
    for (i, on) in tiles {
        let _ = app.run("map.setTiles", json!({"index": i, "visible": on}));
    }
}

/// Makes view `k` the one worked in: the view left keeps showing what the map shows now, and
/// view `k`'s map becomes the active map, showing its layers.
pub(crate) fn activate_view(app: &mut RustGisApp, k: usize) {
    let slots = slots(app);
    let (Some(&(to, ref layers)), Some(&(from, _))) = (slots.get(k), slots.get(app.ws.active_view)) else { return };
    if k == app.ws.active_view {
        return;
    }
    let layers = layers.clone();
    let shared = slots.iter().filter(|s| s.0 == from).count() > 1;
    if let Some(v) = app.ws.views.get_mut(app.ws.active_view)
        && (shared || v.layers.is_some())
    {
        v.layers = app.session.project.maps.get(from).map(shown_names);
    }
    if to != from {
        let name = app.session.project.maps[to].name.clone();
        let _ = app.run("map.activate", json!({"name": name}));
    } else if let Some(c) = app.ws.views[k].camera.take() {
        // Each stays where it looks.
        let m = app.session.map_mut();
        app.ws.views[app.ws.active_view].camera = Some(std::mem::replace(&mut m.camera, c));
    }
    app.ws.active_view = k;
    if let Some(names) = layers {
        apply_shown(app, &names);
    }
}

/// Runs `f` on map `m` with only the layers and tile layers `names` visible (all as they are for
/// none), then puts their visibility back.
fn with_layers<R>(m: &mut rustgis_engine::map::Map, names: Option<&[String]>, f: impl FnOnce(&mut rustgis_engine::map::Map) -> R) -> R {
    let Some(names) = names else { return f(m) };
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    let layers: Vec<bool> = m.layers.iter().map(|l| l.visible).collect();
    let tiles: Vec<bool> = m.tiles.iter().map(|t| t.visible).collect();
    for l in &mut m.layers {
        l.visible = has(&l.name);
    }
    for t in &mut m.tiles {
        t.visible = has(&t.name);
    }
    let out = f(m);
    for (l, v) in m.layers.iter_mut().zip(layers) {
        l.visible = v;
    }
    for (t, v) in m.tiles.iter_mut().zip(tiles) {
        t.visible = v;
    }
    out
}

/// The views' rectangles in `full`, a gap between them.
pub(crate) fn rects(full: Rect, n: usize, arrange: Arrange) -> Vec<Rect> {
    const GAP: f32 = 2.0;
    let cols = |k: usize| -> Vec<Rect> {
        let w = (full.width() - GAP * (k as f32 - 1.0)) / k as f32;
        (0..k).map(|i| Rect::from_min_size(pos2(full.min.x + i as f32 * (w + GAP), full.min.y), vec2(w, full.height()))).collect()
    };
    let rows = |r: Rect, k: usize| -> Vec<Rect> {
        let h = (r.height() - GAP * (k as f32 - 1.0)) / k as f32;
        (0..k).map(|i| Rect::from_min_size(pos2(r.min.x, r.min.y + i as f32 * (h + GAP)), vec2(r.width(), h))).collect()
    };
    match (arrange, n) {
        (_, 0 | 1) => vec![full],
        (Arrange::Columns, _) => cols(n),
        (Arrange::Rows, _) => rows(full, n),
        (Arrange::Wipe | Arrange::WipeDown, 2) => vec![full, full],
        (_, 2) => cols(2),
        (_, 3) => {
            let halves = cols(2);
            let mut out = vec![halves[0]];
            out.extend(rows(halves[1], 2));
            out
        }
        (_, _) => {
            let halves = cols(2);
            let (l, r) = (rows(halves[0], 2), rows(halves[1], 2));
            vec![l[0], r[0], l[1], r[1]]
        }
    }
}

/// Shows the map views when two or more maps are in them; false shows the one map as ever.
pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) -> bool {
    let slots = slots(app);
    if slots.is_empty() {
        app.map.side_pointer = None;
        return false;
    }
    let active = app.session.project.active_map;
    let av = app.ws.active_view;
    // Linked, the others follow the active map as it moves.
    if app.session.project.link_views {
        let c = app.session.map().camera;
        let now = (active, [c.center.x, c.center.y, c.res]);
        if app.map.linked_from != Some(now) {
            app.session.sync_views_from(active);
            app.map.linked_from = Some(now);
        }
    }
    let full = ui.available_rect_before_wrap();
    // Each view: its header strip on top, its map below it, so the header never covers the
    // map's own controls (north arrow, map style, zoom buttons).
    let wipe = app.ws.view_arrange.wipes(slots.len());
    let whole = rects(full, slots.len(), app.ws.view_arrange);
    // Wiped, both have the whole room: their headers share the strip above it.
    let tops = if wipe { rects(full, 2, Arrange::Columns) } else { whole.clone() };
    let heads: Vec<Rect> = tops.iter().map(|r| Rect::from_min_size(r.min, vec2(r.width(), HEADER_H.min(r.height())))).collect();
    let rects: Vec<Rect> = whole.iter().map(|r| Rect::from_min_max(pos2(r.min.x, (r.min.y + HEADER_H).min(r.max.y)), r.max)).collect();
    let hovered = ui.ctx().pointer_hover_pos();
    if wipe || !hovered.is_some_and(|p| rects.iter().enumerate().any(|(k, r)| k != av && r.contains(p))) {
        app.map.side_pointer = None;
    }
    let mut clicked = None;
    for (k, ((i, layers), &r)) in slots.iter().zip(&rects).enumerate() {
        if k != av && !wipe && on_own_camera(app, k, *i, |app, own| side_view(app, ui, k, *i, layers.as_deref(), r, own, t)) {
            clicked = Some((k, app.map.side_pointer.filter(|s| s.0 == k).map(|s| s.1)));
        }
    }
    let k = av;
    let mut main = ui.new_child(egui::UiBuilder::new().max_rect(rects[k]));
    let looked = app.session.map().camera;
    crate::mapview::main_view(app, &mut main, t);
    // The views beside it were drawn before it moved: they follow in the next frame.
    if app.session.map().camera != looked {
        ui.ctx().request_repaint();
    }
    let r = rects[k];
    // Another view's pointer, on the active map.
    if app.ws.link_cursors
        && let Some((from, c)) = app.map.side_pointer
        && from != k
    {
        cursor(ui, app, active, r, c);
    }
    for (k, ((i, layers), &h)) in slots.iter().zip(&heads).enumerate() {
        header(app, ui, k, *i, layers.as_deref(), k == av, h, t);
    }
    if !wipe {
        ui.painter().rect_stroke(whole[k].shrink(1.0), 0.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    ui.allocate_rect(full, Sense::hover());
    // A view clicked is worked in from the next frame; a script following clicks hears of this one.
    if let Some((k, at)) = clicked {
        activate_view(app, k);
        if let Some(c) = at {
            crate::geecode::map_click(app, c, k);
        }
        ui.ctx().request_repaint();
    }
    true
}

/// Runs `f` with map `map` looking where view `slot` does, when that view moves by itself (`f` is
/// told whether it does); where it then looks is the view's, and the map looks where it did.
fn on_own_camera<R>(app: &mut RustGisApp, slot: usize, map: usize, f: impl FnOnce(&mut RustGisApp, bool) -> R) -> R {
    let own = app.ws.views.get(slot).and_then(|v| v.camera);
    let Some(c) = own else { return f(app, false) };
    let Some(was) = app.session.project.maps.get_mut(map).map(|m| std::mem::replace(&mut m.camera, c)) else { return f(app, false) };
    let out = f(app, true);
    if let Some(m) = app.session.project.maps.get_mut(map) {
        let now = std::mem::replace(&mut m.camera, was);
        if let Some(v) = app.ws.views.get_mut(slot) {
            v.camera = Some(now);
        }
    }
    out
}

/// Runs `f` with view `slot` as the map looks there: that of the view worked in, or its own.
pub(crate) fn in_view<R>(app: &mut RustGisApp, slot: usize, f: impl FnOnce(&mut RustGisApp) -> R) -> R {
    let map = app.session.project.active_map;
    on_own_camera(app, slot, map, |app, _| f(app))
}

/// Wiped views: the other view drawn over its side of the line, and the line, which is dragged.
/// Called while the active map is drawn, under its controls.
pub(crate) fn wipe_over(app: &mut RustGisApp, ui: &mut Ui, rect: Rect, t: &Tokens) {
    if !app.ws.view_arrange.wipes(app.ws.views.len()) {
        return;
    }
    let slots = slots(app);
    let slot = 1 - app.ws.active_view.min(1);
    let Some((other, layers)) = slots.get(slot).cloned() else { return };
    let across = app.ws.view_arrange == Arrange::Wipe;
    let at = app.ws.wipe_at.unwrap_or(0.5).clamp(0.0, 1.0);
    let (x, y) = (egui::lerp(rect.x_range(), at), egui::lerp(rect.y_range(), at));
    let side = match (across, slot) {
        (true, 0) => rect.with_max_x(x),
        (true, _) => rect.with_min_x(x),
        (false, 0) => rect.with_max_y(y),
        (false, _) => rect.with_min_y(y),
    };
    // It looks where the active map does, if the two are drawn alike.
    let c = app.session.map().camera;
    let like = app.session.project.maps.get(other).is_some_and(|m| m.projection == app.session.map().projection);
    let was = app.session.project.maps[other].camera;
    if like {
        app.session.project.maps[other].camera = c;
    }
    let mut over = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    over.set_clip_rect(side.intersect(ui.clip_rect()));
    draw(app, &mut over, slot, other, layers.as_deref(), rect);
    app.session.project.maps[other].camera = was;
    // The line, with a handle in its middle.
    let grip = if across { pos2(x, rect.center().y) } else { pos2(rect.center().x, y) };
    let line = if across { [pos2(x, rect.min.y), pos2(x, rect.max.y)] } else { [pos2(rect.min.x, y), pos2(rect.max.x, y)] };
    let near = Rect::from_two_pos(line[0], line[1]).expand(5.0).union(Rect::from_center_size(grip, vec2(26.0, 26.0))).intersect(rect);
    let near = if across { near.with_min_x(x - 7.0).with_max_x(x + 7.0) } else { near.with_min_y(y - 7.0).with_max_y(y + 7.0) };
    let icon = if across { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical };
    let r = ui.interact(near, ui.scope_id().with("map_wipe"), Sense::drag()).on_hover_cursor(icon);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Wipe")));
    if r.dragged()
        && let Some(p) = r.interact_pointer_pos()
    {
        let to = if across { (p.x - rect.min.x) / rect.width() } else { (p.y - rect.min.y) / rect.height() };
        app.ws.wipe_at = Some(to.clamp(0.0, 1.0));
        ui.ctx().request_repaint();
    }
    let p = ui.painter_at(rect);
    p.line_segment(line, Stroke::new(4.0, Color32::from_black_alpha(70)));
    p.line_segment(line, Stroke::new(2.0, Color32::WHITE));
    p.circle(
        grip,
        11.0,
        if r.hovered() || r.dragged() { t.accent } else { Color32::WHITE },
        Stroke::new(1.0, Color32::from_black_alpha(90)),
    );
    let ink = if r.hovered() || r.dragged() { t.on_accent } else { Color32::from_gray(70) };
    for d in [-1.0f32, 1.0] {
        let v = |a: f32, b: f32| if across { grip + vec2(a, b) } else { grip + vec2(b, a) };
        p.line_segment([v(d * 3.0, -4.0), v(d * 7.0, 0.0)], Stroke::new(1.5, ink));
        p.line_segment([v(d * 7.0, 0.0), v(d * 3.0, 4.0)], Stroke::new(1.5, ink));
    }
}

/// The view under screen point `p` of the active map drawn in `rect`: the wiped view on the far
/// side of the line, else the view worked in.
pub(crate) fn view_at(app: &RustGisApp, rect: Rect, p: egui::Pos2) -> usize {
    let av = app.ws.active_view;
    if !app.ws.view_arrange.wipes(app.ws.views.len()) {
        return av;
    }
    let at = app.ws.wipe_at.unwrap_or(0.5);
    let past = match app.ws.view_arrange {
        Arrange::Wipe => (p.x - rect.min.x) / rect.width() > at,
        _ => (p.y - rect.min.y) / rect.height() > at,
    };
    usize::from(past)
}

/// Whether the views of the active map move together.
fn together(app: &RustGisApp) -> bool {
    app.ws.views.iter().all(|v| v.camera.is_none())
}

/// Makes the views of one map move together, or each by itself.
pub(crate) fn link_same(app: &mut RustGisApp, on: bool) {
    let maps = &app.session.project.maps;
    let own: Vec<Option<Camera>> = app
        .ws
        .views
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let shared = app.ws.views.iter().enumerate().any(|(j, o)| j != k && o.map == v.map);
            let m = maps.iter().find(|m| m.name == v.map)?;
            (!on && shared && k != app.ws.active_view).then(|| v.camera.unwrap_or(m.camera))
        })
        .collect();
    for (v, c) in app.ws.views.iter_mut().zip(own) {
        v.camera = c;
    }
}

/// A map other than the active one, in view `slot`: drawn at its own camera, moved by dragging,
/// zoomed by scrolling or a double click; whether it was
/// clicked (it is then worked in).
#[expect(clippy::too_many_arguments, reason = "what a view is drawn with")]
fn side_view(
    app: &mut RustGisApp,
    ui: &mut Ui,
    slot: usize,
    other: usize,
    layers: Option<&[String]>,
    rect: Rect,
    alone: bool,
    t: &Tokens,
) -> bool {
    let (w, h) = (rect.width() as f64, rect.height() as f64);
    if w < 4.0 || h < 4.0 {
        return false;
    }
    let resp = ui.interact(rect, ui.scope_id().with(("map_view", slot)), Sense::click_and_drag());
    let local = |p: egui::Pos2| ((p.x - rect.min.x) as f64, (p.y - rect.min.y) as f64);
    let mut moved = false;
    if let Some(m) = app.session.project.maps.get_mut(other) {
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let d = resp.drag_delta();
            let to = local(p);
            if m.projection == Projection::Globe {
                m.camera.pan_px(f64::from(d.x), f64::from(d.y));
            } else {
                m.camera.drag_px((to.0 - f64::from(d.x), to.1 - f64::from(d.y)), to, w, h);
            }
            moved = d != egui::Vec2::ZERO;
        }
        if let Some(p) = resp.hover_pos() {
            let (x, y) = local(p);
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            let factor = if resp.double_clicked() { 2.0 } else { 1.0015f64.powf(f64::from(scroll)) };
            if factor != 1.0 {
                if m.projection == Projection::Globe {
                    Globe::zoom_at(&mut m.camera, factor, x, y, w, h);
                } else {
                    m.camera.zoom_at(factor, x, y, w, h);
                }
                moved = true;
            }
            app.map.side_pointer = m.camera.try_to_map(x, y, w, h).and_then(|mc| m.to_lonlat(mc)).map(|c| (slot, c));
        }
    }
    if moved {
        if app.session.project.link_views && !alone {
            app.session.sync_views_from(other);
            let a = app.session.map().camera;
            app.map.linked_from = Some((app.session.project.active_map, [a.center.x, a.center.y, a.res]));
        }
        ui.ctx().request_repaint();
    }
    draw(app, ui, slot, other, layers, rect);
    // Over a location map, the active map's extent.
    let active = app.session.project.active_map;
    if other != active && app.session.project.maps.get(other).is_some_and(|m| m.link == ViewLink::Locator) {
        extent_box(app, ui, active, other, rect, t);
    }
    if app.ws.link_cursors {
        let from = match app.map.side_pointer {
            Some((k, c)) if k != slot => Some(c),
            Some(_) => None,
            None => app.map.pointer_lonlat,
        };
        if let Some(c) = from {
            cursor(ui, app, other, rect, c);
        }
    }
    resp.clicked() && !resp.double_clicked()
}

/// Draws map `other` into `rect`: on the graphics card when it can, else a picture, each kept
/// until the map, the project or the view changes.
fn draw(app: &mut RustGisApp, ui: &mut Ui, slot: usize, other: usize, layers: Option<&[String]>, rect: Rect) {
    let (w, h) = (rect.width() as f64, rect.height() as f64);
    let ppp = ui.ctx().pixels_per_point();
    let revision = app.session.revision;
    let Some(m) = app.session.project.maps.get_mut(other) else { return };
    let view = View { width: w, height: h, pixels_per_point: ppp as f64, camera: m.camera, sky: true };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, c32(m.palette().0));
    let mut key = [
        other as f64,
        revision as f64,
        m.camera.center.x,
        m.camera.center.y,
        m.camera.res,
        m.camera.bearing,
        m.camera.pitch,
        w,
        h,
        f64::from(ppp),
        // What it shows.
        layers.map_or(-1.0, |l| {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            l.hash(&mut hs);
            (hs.finish() % (1 << 50)) as f64
        }),
        // Tiles, and data read in place, that came since: drawn as they come, a few times a second.
        if crate::mapview::fetches_tiles(m) || layers.is_some_and(|_| !m.tiles.is_empty()) {
            rustgis_engine::render::rustgis_tiles::cache::generation() as f64
        } else {
            0.0
        },
        rustgis_engine::map::source::generation() as f64,
    ];
    const GAP: f64 = 0.3;
    let time = ui.input(|i| i.time);
    let drawn = app.map.split_gpu[slot].as_ref().map(|s| s.0).or(app.map.split[slot].as_ref().map(|s| s.0));
    if let Some(k) = drawn
        && k != key
        && k[..11] == key[..11]
        && time - app.map.split_at[slot] < GAP
    {
        key = k;
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(GAP));
    }
    if drawn != Some(key) {
        app.map.split_at[slot] = time;
    }
    let gpu_ok = app.map.gpu_enabled
        && !m.projection.is_globe()
        && m.camera.bearing == 0.0
        && m.camera.pitch == 0.0
        && m.view.effects.is_none()
        && m.view.color_vision == rustgis_engine::map::view::ColorVision::Normal;
    let mut rendered_gpu = gpu_ok && app.map.split_gpu[slot].as_ref().is_some_and(|(k, _, _)| *k == key);
    if gpu_ok && !rendered_gpu {
        if app.map.gpu_renderer.is_none()
            && let Some(rs) = &app.map.render_state
        {
            app.map.gpu_renderer = Some(std::sync::Arc::new(crate::mapgpu::GpuMapRenderer::new(rs)));
        }
        if let (Some(r), Some(rs)) = (&app.map.gpu_renderer, &app.map.render_state)
            && let Some(rustgis_engine::render::RenderOutput::Gpu(scene)) =
                with_layers(m, layers, |m| rustgis_engine::render::render_backend(m, &view, rustgis_engine::render::Backend::Gpu))
        {
            // None = the scene exceeds the device's limits: the CPU path below renders it.
            if let Some(bufs) = crate::mapgpu::SceneBuffers::from_scene(&rs.device, &rs.queue, r, &scene, m.camera, [w, h], ppp) {
                app.map.split_gpu[slot] = Some((key, std::sync::Arc::new(bufs), scene.labels));
                rendered_gpu = true;
            }
        }
    }
    if !rendered_gpu {
        app.map.split_gpu[slot] = None;
        if app.map.split[slot].as_ref().is_none_or(|(k, _, _)| *k != key)
            && let Some(r) = with_layers(m, layers, |m| rustgis_engine::render::render(m, &view))
        {
            let img = egui::ColorImage::from_rgba_premultiplied([r.pixmap.width() as usize, r.pixmap.height() as usize], r.pixmap.data());
            match app.map.split[slot].take() {
                Some((_, mut tex, _)) => {
                    tex.set(img, egui::TextureOptions::LINEAR);
                    app.map.split[slot] = Some((key, tex, r.labels));
                }
                None => {
                    let tex = ui.ctx().load_texture(format!("map_view_{slot}"), img, egui::TextureOptions::LINEAR);
                    app.map.split[slot] = Some((key, tex, r.labels));
                }
            }
        }
    }
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let (Some((_, bufs, labels)), Some(gr)) = (&app.map.split_gpu[slot], &app.map.gpu_renderer) {
        painter.add(egui_wgpu::Callback::new_paint_callback(
            rect,
            crate::mapgpu::SceneCallback {
                renderer: gr.clone(),
                buffers: bufs.clone(),
                target: app.map.gpu_target_split[slot].clone(),
                uv: whole,
                live: None,
                repaint: None,
            },
        ));
        for l in labels {
            crate::mapview::draw_label(&painter, l, pos2(rect.min.x + l.x, rect.min.y + l.y));
        }
    } else if let Some((_, tex, labels)) = &app.map.split[slot] {
        painter.image(tex.id(), rect, whole, Color32::WHITE);
        for l in labels {
            crate::mapview::draw_label(&painter, l, pos2(rect.min.x + l.x, rect.min.y + l.y));
        }
    }
    if let Some(m) = app.session.project.maps.get(other) {
        crate::mapview::earth_names(m, &painter, rect, m.camera);
    }
}

/// A red cross at longitude/latitude `c` on map `map` drawn in `rect` (linked cursors).
fn cursor(ui: &Ui, app: &RustGisApp, map: usize, rect: Rect, c: rustgis_engine::geom::Coord) {
    let Some(m) = app.session.project.maps.get(map) else { return };
    let Some(mc) = m.to_map(c) else { return };
    let Some((x, y)) = m.camera.try_to_screen(mc, rect.width() as f64, rect.height() as f64) else { return };
    let p = pos2(rect.min.x + x as f32, rect.min.y + y as f32);
    if rect.contains(p) {
        let red = Color32::from_rgb(0xE0, 0x30, 0x30);
        let painter = ui.painter_at(rect);
        painter.line_segment([p - vec2(10.0, 0.0), p + vec2(10.0, 0.0)], Stroke::new(1.5, red));
        painter.line_segment([p - vec2(0.0, 10.0), p + vec2(0.0, 10.0)], Stroke::new(1.5, red));
    }
}

/// The extent map `of` shows (in its view), outlined on location map `on` drawn in `rect`.
fn extent_box(app: &RustGisApp, ui: &Ui, of: usize, on: usize, rect: Rect, t: &Tokens) {
    let maps = &app.session.project.maps;
    let (Some(a), Some(b)) = (maps.get(of), maps.get(on)) else { return };
    let (vw, vh) = app.session.view_size;
    if vw < 4.0 || vh < 4.0 {
        return;
    }
    // Its edges, a few points along each so a turned or curved outline stays true.
    let mut pts = Vec::new();
    for (x0, y0, x1, y1) in [(0.0, 0.0, vw, 0.0), (vw, 0.0, vw, vh), (vw, vh, 0.0, vh), (0.0, vh, 0.0, 0.0)] {
        for s in 0..8 {
            let f = f64::from(s) / 8.0;
            let Some(mc) = a.camera.try_to_map(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f, vw, vh) else { continue };
            let Some(p) = a.to_lonlat(mc).and_then(|c| b.to_map(c)) else { continue };
            let (x, y) = b.camera.to_screen(p, rect.width() as f64, rect.height() as f64);
            pts.push(pos2(rect.min.x + x as f32, rect.min.y + y as f32));
        }
    }
    if pts.len() < 3 {
        return;
    }
    let painter = ui.painter_at(rect);
    let red = Color32::from_rgb(0xE0, 0x30, 0x30);
    let bb = Rect::from_points(&pts);
    // Too small to see: a marker in its place.
    if bb.width() < 6.0 && bb.height() < 6.0 {
        painter.circle_stroke(bb.center(), 6.0, Stroke::new(2.0, red));
        return;
    }
    painter.add(egui::Shape::convex_polygon(pts.clone(), red.gamma_multiply(0.12), Stroke::NONE));
    pts.push(pts[0]);
    painter.add(egui::Shape::line(pts, Stroke::new(2.0, red)));
    let _ = t;
}

/// The links a view can have, with their names shown.
const LINKS: [(ViewLink, &str, &str); 4] = [
    (ViewLink::Full, "Linked", "Moves and zooms with the other views."),
    (ViewLink::Centre, "Move only", "Moves with the other views at its own scale."),
    (ViewLink::Locator, "Location map", "Moves with the other views, zoomed out, showing the active map's extent."),
    (ViewLink::Off, "Not linked", "Stays where it is."),
];

/// A view's header strip over its map: its map (another can be picked), the layers it shows, its
/// link, 3D (tilted) and a close button.
#[expect(clippy::too_many_arguments, reason = "a view is drawn from its slot, map, layers and place")]
fn header(app: &mut RustGisApp, ui: &mut Ui, slot: usize, map: usize, layers: Option<&[String]>, worked_in: bool, rect: Rect, t: &Tokens) {
    let title = app.ws.views.get(slot).map(|v| v.title.clone()).unwrap_or_default();
    let same = app.ws.views.iter().enumerate().any(|(k, v)| k != slot && app.ws.views.get(slot).is_some_and(|o| o.map == v.map));
    let wipe = app.ws.view_arrange.wipes(app.ws.views.len());
    let Some(m) = app.session.project.maps.get(map) else { return };
    let (name, link, pitch) = (m.name.clone(), m.link, m.camera.pitch);
    let names: Vec<String> = app.session.project.maps.iter().map(|m| m.name.clone()).collect();
    // The layers it can show: the map's, then its tile layers; and what it shows now.
    let all: Vec<String> = m.layers.iter().map(|l| l.name.clone()).chain(m.tiles.iter().map(|t| t.name.clone())).collect();
    let shown: Vec<String> = if worked_in { shown_names(m) } else { layers.map_or_else(|| shown_names(m), <[String]>::to_vec) };
    // The strip: the pane's colour, tinted for the view worked in, a line under it.
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, if worked_in { t.accent.gamma_multiply(0.12) } else { t.pane });
    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, t.border));
    let at = Rect::from_min_max(rect.min + vec2(6.0, 2.0), rect.max - vec2(6.0, 2.0));
    // Closing and 3D at its right end, where a narrow view keeps them.
    let mut close = false;
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::right_to_left(egui::Align::Center)));
    right.set_clip_rect(rect);
    right.spacing_mut().item_spacing.x = 4.0;
    {
        let ui = &mut right;
        if ui.small_button("×").on_hover_text(tl!("Close this view")).clicked() {
            close = true;
        }
        if ui.selectable_label(pitch > 0.0, "3D").on_hover_text(tl!("Tilt this view to see it in 3D (and back to flat)")).clicked() {
            on_own_camera(app, slot, map, |app, _| {
                if let Some(m) = app.session.project.maps.get_mut(map) {
                    let to = if m.camera.pitch > 0.0 { 0.0 } else { 55.0 };
                    m.camera.set_pitch(to);
                }
            });
        }
    }
    let at = at.with_max_x((right.min_rect().min.x - 4.0).max(at.min.x));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.set_clip_rect(at.intersect(rect));
    let mut pick: Option<Option<Vec<String>>> = None;
    egui::Frame::NONE.show(&mut child, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if !title.is_empty() {
                // Room is kept for the buttons after it.
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - 150.0).max(60.0));
                    ui.add(egui::Label::new(egui::RichText::new(&title).font(semibold(12.5))).truncate()).on_hover_text(&title);
                });
            } else {
                egui::ComboBox::from_id_salt(("map_view_map", slot))
                    .selected_text(egui::RichText::new(&name).font(semibold(12.0)))
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for n in &names {
                            if ui.selectable_label(n.eq_ignore_ascii_case(&name), n).clicked() && !n.eq_ignore_ascii_case(&name) {
                                put_map(app, slot, n);
                            }
                        }
                    })
                    .response
                    .on_hover_text(tl!("The map in this view"));
            }
            // The layers shown: one picked shows it alone; ticks show several.
            let one = match shown.as_slice() {
                _ if !title.is_empty() => tl!("Layers").to_string(),
                [one] => one.clone(),
                _ if layers.is_none() || worked_in => tl!("All layers").to_string(),
                _ => crate::i18n::fmt("{n} layers", &[("n", &shown.len().to_string())]),
            };
            let button = ui.button(format!("{one} ▼")).on_hover_text(tl!("The layers this view shows"));
            egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.set_min_width(200.0);
                ui.label(egui::RichText::new(tl!("Show only")).small().weak());
                egui::ScrollArea::vertical().max_height(260.0).id_salt(("map_view_only", slot)).show(ui, |ui| {
                    for n in &all {
                        if ui.selectable_label(shown.len() == 1 && shown[0] == *n, n).clicked() {
                            pick = Some(Some(vec![n.clone()]));
                        }
                    }
                });
                ui.separator();
                ui.label(egui::RichText::new(tl!("Or several")).small().weak());
                egui::ScrollArea::vertical().max_height(260.0).id_salt(("map_view_ticks", slot)).show(ui, |ui| {
                    for n in &all {
                        let mut on = shown.contains(n);
                        if ui.checkbox(&mut on, n).changed() {
                            let mut next = shown.clone();
                            if on {
                                next.push(n.clone());
                            } else {
                                next.retain(|x| x != n);
                            }
                            pick = Some(Some(next));
                        }
                    }
                });
                if !worked_in {
                    ui.separator();
                    if ui.selectable_label(layers.is_none(), tl!("As the map shows them")).clicked() {
                        pick = Some(None);
                    }
                }
            });
            if same {
                // Views of one map: together, or each by itself.
                let mut on = together(app);
                if !wipe && ui.checkbox(&mut on, tl!("Linked")).on_hover_text(tl!("The views of this map move and zoom together")).changed()
                {
                    link_same(app, on);
                }
            } else {
                let shown_link = LINKS.iter().find(|l| l.0 == link).map_or("", |l| l.1);
                let linked = app.session.project.link_views;
                let label = if linked { tl!(shown_link).to_string() } else { tl!("Not linked").to_string() };
                egui::ComboBox::from_id_salt(("map_view_link", slot))
                    .selected_text(label)
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for (l, n, tip) in LINKS {
                            if ui.selectable_label(linked && l == link, tl!(n)).on_hover_text(tl!(tip)).clicked() {
                                let _ = app.run("view.linkViews", json!({"map": name, "mode": l.name(), "on": true}));
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(!linked, tl!("Unlink all views")).clicked() {
                            let _ = app.run("view.linkViews", json!({"on": false}));
                        }
                    })
                    .response
                    .on_hover_text(tl!("How this view follows the others"));
            }
        });
    });
    if let Some(next) = pick {
        if worked_in {
            // The view worked in shows what the map shows: its layers change.
            apply_shown(app, &next.unwrap_or_default());
        } else if let Some(v) = app.ws.views.get_mut(slot) {
            v.layers = next;
        }
    }
    if close {
        // Closing the view worked in: the one beside it is worked in first, so what is left is
        // what that view showed.
        if slot == app.ws.active_view {
            activate_view(app, if slot == 0 { 1 } else { slot - 1 });
        }
        let mut views = app.ws.views.clone();
        if slot < views.len() {
            views.remove(slot);
        }
        let keep = app.ws.active_view;
        let _ = set_views(app, views, Some(if keep > slot { keep - 1 } else { keep }));
    }
}

/// Shows map `name` in view `slot` (all its layers); in the view worked in, it becomes the active map.
fn put_map(app: &mut RustGisApp, slot: usize, name: &str) {
    let Some(v) = app.ws.views.get_mut(slot) else { return };
    *v = ViewSpec::of(name);
    if slot == app.ws.active_view {
        let _ = app.run("map.activate", json!({"name": name}));
    }
}

/// Shows `views` (fewer than two: one map, as ever), keeping the view worked in where it can.
fn set_views(app: &mut RustGisApp, views: Vec<ViewSpec>, worked_in: Option<usize>) -> Result<(), String> {
    if views.len() > MAX_VIEWS {
        return Err(format!("at most {MAX_VIEWS} map views"));
    }
    let active = app.session.project.maps.get(app.session.project.active_map).map(|m| m.name.clone()).unwrap_or_default();
    if views.len() < 2 {
        app.ws.views = Vec::new();
        app.ws.active_view = 0;
        return Ok(());
    }
    // The view asked for is worked in; else the active map's, else the first.
    let k = match worked_in {
        Some(k) => k.min(views.len() - 1),
        None => views.iter().position(|v| v.map.eq_ignore_ascii_case(&active)).unwrap_or(0),
    };
    if !views[k].map.eq_ignore_ascii_case(&active) {
        app.run("map.activate", json!({"name": views[k].map}))?;
    }
    let layers = views[k].layers.clone();
    let mut views = views;
    // A closed view leaves the map looking where the one now worked in does.
    if let Some(c) = views[k].camera.take() {
        app.session.map_mut().camera = c;
    }
    app.ws.views = views;
    app.ws.active_view = k;
    if let Some(names) = layers {
        apply_shown(app, &names);
    }
    app.map.linked_from = None;
    Ok(())
}

/// The `ui.mapViews` parameters that show views of the active map, each with only the layers
/// it names: how a tool sets up a comparison (LEE RS Lab's imagery, true colour, NDVI and MNDWI;
/// layers picked in the Layers panel). `worked_in` is the view whose layers the map then shows.
pub(crate) fn compare_params(views: &[Vec<String>], worked_in: usize) -> Value {
    let views: Vec<Value> = views.iter().map(|l| json!({"layers": l})).collect();
    json!({"views": views, "active": worked_in, "arrange": "auto"})
}

/// What `ui.mapViews` answers: the views (map and layers), the view worked in, the arrangement.
fn listing(app: &mut RustGisApp) -> Value {
    let shown = slots(app);
    let views: Vec<Value> = shown.iter().map(|(i, l)| json!({"map": app.session.project.maps[*i].name, "layers": l})).collect();
    let names: Vec<&Value> = views.iter().map(|v| &v["map"]).collect();
    json!({"maps": names, "views": views, "active": app.ws.active_view, "arrange": app.ws.view_arrange.name(), "linked": app.session.project.link_views})
}

/// `ui.mapViews`: shows `count` maps (1 to 4) in views, the `maps` named, or `views`, each a map
/// and the layers it shows; `count` fills the views with those shown, then the project's other
/// maps, then copies of the active map. `arrange`: auto (2 side by side, 3 as one large and two,
/// 4 in a grid), columns or rows.
pub(crate) fn command(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    if let Some(a) = p.get("arrange").and_then(Value::as_str) {
        app.ws.view_arrange = Arrange::parse(a).ok_or_else(|| format!("no arrangement '{a}': auto, columns, rows, wipe or wipeDown"))?;
    }
    if let Some(at) = p.get("at").and_then(Value::as_f64) {
        app.ws.wipe_at = Some((at as f32).clamp(0.0, 1.0));
    }
    let maps = &app.session.project.maps;
    let active = maps[app.session.project.active_map].name.clone();
    let find =
        |n: &str| maps.iter().find(|m| m.name.eq_ignore_ascii_case(n)).map(|m| m.name.clone()).ok_or_else(|| format!("no map '{n}'"));
    if let Some(list) = p.get("views").and_then(Value::as_array) {
        let mut views = Vec::new();
        for v in list {
            let map = match v.get("map").and_then(Value::as_str) {
                Some(n) => find(n)?,
                None => active.clone(),
            };
            let layers =
                v.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect());
            let title = v.get("title").and_then(Value::as_str).unwrap_or_default().to_string();
            views.push(ViewSpec { map, layers, title, ..ViewSpec::default() });
        }
        let worked_in = p.get("active").and_then(Value::as_u64).map(|k| k as usize);
        set_views(app, views, worked_in)?;
    } else if let Some(list) = p.get("maps").and_then(Value::as_array) {
        let mut views: Vec<ViewSpec> = Vec::new();
        for n in list.iter().filter_map(Value::as_str) {
            let m = find(n)?;
            if !views.iter().any(|v| v.map == m) {
                views.push(ViewSpec::of(&m));
            }
        }
        set_views(app, views, None)?;
    } else if p.get("count").is_some() || ["arrange", "at", "together"].iter().all(|k| p.get(*k).is_none()) {
        let count = p.get("count").and_then(Value::as_u64).unwrap_or(2) as usize;
        if !(1..=MAX_VIEWS).contains(&count) {
            return Err(format!("count is 1 to {MAX_VIEWS}"));
        }
        if count == 1 {
            set_views(app, Vec::new(), None)?;
            return Ok(listing(app));
        }
        let shown = slots(app);
        let mut views: Vec<ViewSpec> = shown.iter().zip(&app.ws.views).map(|(_, v)| v.clone()).collect();
        if views.is_empty() {
            views.push(ViewSpec::of(&active));
        }
        // Fewer: the view worked in stays.
        while views.len() > count {
            let keep = app.ws.active_view;
            let drop = (0..views.len()).rev().find(|&i| i != keep).unwrap_or(views.len() - 1);
            views.remove(drop);
        }
        for m in &app.session.project.maps {
            if views.len() >= count {
                break;
            }
            if !views.iter().any(|v| v.map.eq_ignore_ascii_case(&m.name)) {
                views.push(ViewSpec::of(&m.name));
            }
        }
        // Then copies of the active map, to change (its layers, its basemap) view by view.
        while views.len() < count {
            let made = app.run("map.duplicate", json!({"map": active}))?;
            let n = made.get("name").and_then(Value::as_str).map(str::to_string).ok_or("no map made")?;
            views.push(ViewSpec::of(&n));
            app.run("map.activate", json!({"name": active}))?;
        }
        set_views(app, views, None)?;
    }
    // Whether the views of one map move together (as they do unless said otherwise).
    if let Some(on) = p.get("together").and_then(Value::as_bool) {
        link_same(app, on);
    }
    Ok(listing(app))
}
