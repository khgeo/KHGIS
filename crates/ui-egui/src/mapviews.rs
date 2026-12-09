//! Map views: two to four project maps at once, side by side or in a grid (View › Map Views),
//! each moved and zoomed in its own view and, while View › Link Views is on, following the others
//! as its link says: with them, at its own scale, or as a location map showing their extent. The
//! active map is the one worked on (its tools, Layers and Contents); a click in another view makes
//! that map the active one.

use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::{Globe, Projection, ViewLink};
use rustgis_engine::render::View;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{Tokens, c32, semibold};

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
}

impl Arrange {
    fn parse(s: &str) -> Option<Arrange> {
        Some(match s.to_ascii_lowercase().as_str() {
            "auto" | "grid" => Arrange::Auto,
            "columns" | "side" | "sidebyside" | "side by side" => Arrange::Columns,
            "rows" | "stacked" => Arrange::Rows,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Arrange::Auto => "auto",
            Arrange::Columns => "columns",
            Arrange::Rows => "rows",
        }
    }
}

/// The maps shown, by index in view order, while there are two or more: names a deleted or
/// renamed map left are dropped, and the active map, if not among them, takes the first view.
pub(crate) fn slots(app: &mut RustGisApp) -> Vec<usize> {
    let maps = &app.session.project.maps;
    let mut out: Vec<usize> = Vec::new();
    for n in &app.ws.views {
        if let Some(i) = maps.iter().position(|m| m.name.eq_ignore_ascii_case(n))
            && !out.contains(&i)
        {
            out.push(i);
        }
    }
    out.truncate(MAX_VIEWS);
    if out.len() < 2 {
        return Vec::new();
    }
    let active = app.session.project.active_map;
    if !out.contains(&active) {
        out[0] = active;
        app.ws.views = out.iter().map(|&i| maps[i].name.clone()).collect();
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
        (Arrange::Auto, 2) => cols(2),
        (Arrange::Auto, 3) => {
            let halves = cols(2);
            let mut out = vec![halves[0]];
            out.extend(rows(halves[1], 2));
            out
        }
        (Arrange::Auto, _) => {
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
    let rects = rects(full, slots.len(), app.ws.view_arrange);
    let hovered = ui.ctx().pointer_hover_pos();
    if !hovered.is_some_and(|p| rects.iter().enumerate().any(|(k, r)| slots[k] != active && r.contains(p))) {
        app.map.side_pointer = None;
    }
    for (k, (&i, &r)) in slots.iter().zip(&rects).enumerate() {
        if i != active {
            side_view(app, ui, k, i, r, t);
        }
    }
    let Some(k) = slots.iter().position(|&i| i == active) else { return false };
    let mut main = ui.new_child(egui::UiBuilder::new().max_rect(rects[k]));
    crate::mapview::main_view(app, &mut main, t);
    let r = rects[k];
    // Another view's pointer, on the active map.
    if app.ws.link_cursors
        && let Some((from, c)) = app.map.side_pointer
        && from != k
    {
        cursor(ui, app, active, r, c);
    }
    for (k, (&i, &r)) in slots.iter().zip(&rects).enumerate() {
        header(app, ui, k, i, r, t);
    }
    ui.painter().rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    ui.allocate_rect(full, Sense::hover());
    true
}

/// A map other than the active one, in view `slot`: drawn at its own camera, moved by dragging,
/// zoomed by scrolling or a double click; a click makes it the active map.
fn side_view(app: &mut RustGisApp, ui: &mut Ui, slot: usize, other: usize, rect: Rect, t: &Tokens) {
    let (w, h) = (rect.width() as f64, rect.height() as f64);
    if w < 4.0 || h < 4.0 {
        return;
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
        if app.session.project.link_views {
            app.session.sync_views_from(other);
            let a = app.session.map().camera;
            app.map.linked_from = Some((app.session.project.active_map, [a.center.x, a.center.y, a.res]));
        }
        ui.ctx().request_repaint();
    }
    if resp.clicked() && !resp.double_clicked() {
        let name = app.session.project.maps[other].name.clone();
        let _ = app.run("map.activate", json!({"name": name}));
    }
    draw(app, ui, slot, other, rect);
    // Over a location map, the active map's extent.
    let active = app.session.project.active_map;
    if app.session.project.maps.get(other).is_some_and(|m| m.link == ViewLink::Locator) {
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
}

/// Draws map `other` into `rect`: on the graphics card when it can, else a picture, each kept
/// until the map, the project or the view changes.
fn draw(app: &mut RustGisApp, ui: &mut Ui, slot: usize, other: usize, rect: Rect) {
    let (w, h) = (rect.width() as f64, rect.height() as f64);
    let ppp = ui.ctx().pixels_per_point();
    let revision = app.session.revision;
    let Some(m) = app.session.project.maps.get_mut(other) else { return };
    let view = View { width: w, height: h, pixels_per_point: ppp as f64, camera: m.camera, sky: true };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, c32(m.palette().0));
    let key = [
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
    ];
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
                rustgis_engine::render::render_backend(m, &view, rustgis_engine::render::Backend::Gpu)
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
            && let Some(r) = rustgis_engine::render::render(m, &view)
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

/// A view's header at its top left: its map (another can be picked), its link, 3D (tilted) and
/// a close button.
fn header(app: &mut RustGisApp, ui: &mut Ui, slot: usize, map: usize, rect: Rect, t: &Tokens) {
    let Some(m) = app.session.project.maps.get(map) else { return };
    let (name, link, pitch) = (m.name.clone(), m.link, m.camera.pitch);
    let names: Vec<String> = app.session.project.maps.iter().map(|m| m.name.clone()).collect();
    let at = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2((rect.width() - 16.0).max(10.0), 30.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let mut close = false;
    egui::Frame::NONE
        .fill(t.pane.gamma_multiply(0.92))
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                egui::ComboBox::from_id_salt(("map_view_map", slot))
                    .selected_text(egui::RichText::new(&name).font(semibold(12.0)))
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for n in &names {
                            if ui.selectable_label(n.eq_ignore_ascii_case(&name), n).clicked() && !n.eq_ignore_ascii_case(&name) {
                                put_map(app, slot, n);
                            }
                        }
                    })
                    .response
                    .on_hover_text(tl!("The map in this view"));
                let shown = LINKS.iter().find(|l| l.0 == link).map_or("", |l| l.1);
                let linked = app.session.project.link_views;
                let label = if linked { tl!(shown).to_string() } else { tl!("Not linked").to_string() };
                egui::ComboBox::from_id_salt(("map_view_link", slot))
                    .selected_text(label)
                    .width(110.0)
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
                if ui.selectable_label(pitch > 0.0, "3D").on_hover_text(tl!("Tilt this view to see it in 3D (and back to flat)")).clicked()
                    && let Some(m) = app.session.project.maps.get_mut(map)
                {
                    let to = if m.camera.pitch > 0.0 { 0.0 } else { 55.0 };
                    m.camera.set_pitch(to);
                }
                if ui.small_button("✕").on_hover_text(tl!("Close this view")).clicked() {
                    close = true;
                }
            });
        });
    if close {
        let mut names: Vec<String> = app.ws.views.clone();
        names.retain(|n| !n.eq_ignore_ascii_case(&name));
        let _ = app.run("ui.mapViews", json!({"maps": names}));
    }
}

/// Shows map `name` in view `slot` (swapping places with it if it is in another view).
fn put_map(app: &mut RustGisApp, slot: usize, name: &str) {
    let mut views = app.ws.views.clone();
    if slot >= views.len() {
        return;
    }
    if let Some(j) = views.iter().position(|v| v.eq_ignore_ascii_case(name)) {
        views.swap(slot, j);
    } else {
        let was_active =
            app.session.project.maps.get(app.session.project.active_map).is_some_and(|m| m.name.eq_ignore_ascii_case(&views[slot]));
        views[slot] = name.to_string();
        if was_active {
            let _ = app.run("map.activate", json!({"name": name}));
        }
    }
    app.ws.views = views;
}

/// `ui.mapViews`: shows `count` maps (1 to 4) in views, or the `maps` named; `count` fills the
/// views with the maps shown, then the project's other maps, then copies of the active map.
/// `arrange`: auto (2 side by side, 3 as one large and two, 4 in a grid), columns or rows.
pub(crate) fn command(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    if let Some(a) = p.get("arrange").and_then(Value::as_str) {
        app.ws.view_arrange = Arrange::parse(a).ok_or_else(|| format!("no arrangement '{a}': auto, columns or rows"))?;
    }
    let maps = &app.session.project.maps;
    let active = maps[app.session.project.active_map].name.clone();
    if let Some(list) = p.get("maps").and_then(Value::as_array) {
        let mut views = Vec::new();
        for n in list.iter().filter_map(Value::as_str) {
            let m = maps.iter().find(|m| m.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("no map '{n}'"))?;
            if !views.contains(&m.name) {
                views.push(m.name.clone());
            }
        }
        if views.len() > MAX_VIEWS {
            return Err(format!("at most {MAX_VIEWS} map views"));
        }
        // The active map stays active when shown, else the first shown is.
        if let Some(first) = views.first().filter(|_| !views.iter().any(|v| v.eq_ignore_ascii_case(&active))).cloned() {
            app.run("map.activate", json!({"name": first}))?;
        }
        app.ws.views = if views.len() < 2 { Vec::new() } else { views };
    } else if p.get("count").is_some() || p.get("arrange").is_none() {
        let count = p.get("count").and_then(Value::as_u64).unwrap_or(2) as usize;
        if !(1..=MAX_VIEWS).contains(&count) {
            return Err(format!("count is 1 to {MAX_VIEWS}"));
        }
        let mut views: Vec<String> = slots(app).iter().map(|&i| app.session.project.maps[i].name.clone()).collect();
        if views.is_empty() {
            views.push(active.clone());
        }
        // Fewer: the active map stays.
        while views.len() > count {
            let drop = views.iter().rposition(|v| !v.eq_ignore_ascii_case(&active)).unwrap_or(views.len() - 1);
            views.remove(drop);
        }
        for m in &app.session.project.maps {
            if views.len() >= count {
                break;
            }
            if !views.iter().any(|v| v.eq_ignore_ascii_case(&m.name)) {
                views.push(m.name.clone());
            }
        }
        // Then copies of the active map, to change (its layers, its basemap) view by view.
        while views.len() < count {
            let made = app.run("map.duplicate", json!({"map": active}))?;
            let n = made.get("name").and_then(Value::as_str).map(str::to_string).ok_or("no map made")?;
            views.push(n);
            app.run("map.activate", json!({"name": active}))?;
        }
        app.ws.views = if views.len() < 2 { Vec::new() } else { views };
    }
    let shown = slots(app);
    app.map.linked_from = None;
    let names: Vec<String> = shown.iter().map(|&i| app.session.project.maps[i].name.clone()).collect();
    Ok(json!({"maps": names, "arrange": app.ws.view_arrange.name(), "linked": app.session.project.link_views}))
}
