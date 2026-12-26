//! The Design tab of a layout's right pane, for working on the page as in an image editor: every
//! item a layer, dragged into order, with its blending and opacity, its effects, its colours
//! adjusted, a mask that hides parts of it without losing them, a map let out past its frame,
//! and the history of what was done. And its tools on the page: Lasso, box and ellipse masks, an
//! eraser and its undoing brush, a magic eraser for pictures, and Pop Out.

use super::*;
use egui::PointerButton;
use rustgis_engine::map::Rgba;
use rustgis_engine::map::effects::Blend;
use rustgis_engine::map::layout::{Adjust, Element, Look, LookMask};

/// The tools: icon, name, tip and the tool's word.
pub(crate) const TOOLS: [(&str, &str, &str); 9] = [
    ("g_lasso", "Lasso Mask (drag round what to keep of the item chosen; Alt takes away)", "maskLasso"),
    ("g_rect", "Box Mask (drag a box round what to keep; Alt takes away)", "maskRect"),
    ("g_ellipse", "Ellipse Mask (drag its box; Alt takes away)", "maskEllipse"),
    ("erase", "Eraser (hides what you paint over; nothing is lost)", "maskHide"),
    ("restore_fill", "Restore Brush (paints back what was hidden)", "maskShow"),
    ("no_fill", "Magic Eraser (click a colour in a picture to clear it)", "magicErase"),
    ("landscape_3d", "Pop Out (drag round where the map runs out of its frame)", "popLasso"),
    ("g_brush", "Pop Out Brush (paint the map out past its frame)", "popShow"),
    ("minus", "Pop In Brush (paint it back in)", "popHide"),
];

/// What the Design tab is set to, kept while the program runs.
#[derive(Debug)]
pub struct DesignForm {
    pub shown: bool,
    /// The eraser's and brushes' width (mm).
    width: f64,
    /// How near a colour the Magic Eraser takes for the same, and whether it clears it everywhere.
    tolerance: f64,
    everywhere: bool,
    /// The layer row dragged.
    dragged: Option<u32>,
}

impl Default for DesignForm {
    fn default() -> Self {
        DesignForm { shown: false, width: 6.0, tolerance: 12.0, everywhere: false, dragged: None }
    }
}

/// Whether `tool` is one of the Design tab's.
pub(super) fn is_tool(tool: &str) -> bool {
    TOOLS.iter().any(|t| t.2 == tool)
}

/// Opens the right pane on the Design tab.
pub(crate) fn open(app: &mut RustGisApp) {
    app.layout.auto.shown = false;
    app.layout.design.shown = true;
    if app.ui.right != Some(crate::RightPane::Format) {
        let _ = app.run_by_user("ui.pane.format", Value::Null);
    }
}

fn is_frame(e: &Element) -> bool {
    matches!(e.kind, ElementKind::MapFrame { .. })
}

/// The item a tool works on: the one chosen, else the uppermost under `p` (mm); for Pop Out, a
/// map frame, the page's main one if none is chosen.
fn target(app: &RustGisApp, layout: &Layout, tool: &str, p: Option<(f64, f64)>) -> Option<u32> {
    let chosen = app.layout.selected.and_then(|id| layout.element(id));
    if tool.starts_with("pop") {
        return chosen.filter(|e| is_frame(e)).map(|e| e.id).or_else(|| layout.main_frame());
    }
    let fits = |e: &&Element| tool != "magicErase" || matches!(e.kind, ElementKind::Picture { .. });
    chosen.filter(fits).map(|e| e.id).or_else(|| {
        let (x, y) = p?;
        let on = |e: &&Element| e.visible && x >= e.x && x <= e.x + e.w && y >= e.y && y <= e.y + e.h;
        layout.elements.iter().rev().filter(on).find(fits).map(|e| e.id)
    })
}

fn say(app: &mut RustGisApp, r: Result<Value, String>) {
    if let Err(e) = r {
        app.session.notify(e, true);
    }
}

/// A tool on the page: what the pointer does with it.
pub(super) fn tool(app: &mut RustGisApp, ui: &mut Ui, resp: &egui::Response, li: usize, page: Rect, s: f32, tool: &str) {
    let at = resp.interact_pointer_pos().map(|p| to_mm(page, s, p));
    let origin = ui.input(|i| i.pointer.press_origin()).map(|p| to_mm(page, s, p));
    let brush = matches!(tool, "maskHide" | "maskShow" | "popShow" | "popHide");
    if tool == "magicErase" {
        if resp.clicked()
            && let Some(p) = at
        {
            let Some(id) = shown_layout(app, li).and_then(|l| target(app, &l, tool, Some(p))) else {
                app.session.notify(tl!("Click a picture: the Magic Eraser clears a colour of one"), true);
                return;
            };
            let form = &app.layout.design;
            let q = json!({"layout": li, "element": id, "x": p.0, "y": p.1, "tolerance": form.tolerance, "everywhere": form.everywhere});
            let done = app.run_by_user("layout.eraseColor", q);
            say(app, done);
            app.layout.choose(vec![id]);
        }
        return;
    }
    if resp.drag_started_by(PointerButton::Primary) {
        app.layout.sketch.clear();
        app.layout.sketch.extend(origin);
    }
    if resp.dragged()
        && let Some(p) = at
    {
        let sketch = &mut app.layout.sketch;
        if matches!(tool, "maskRect" | "maskEllipse") {
            if let Some(&start) = sketch.first() {
                let square = ui.input(|i| i.modifiers.shift);
                let d = (p.0 - start.0).abs().max((p.1 - start.1).abs());
                let to = if square { (start.0 + d * (p.0 - start.0).signum(), start.1 + d * (p.1 - start.1).signum()) } else { p };
                sketch.truncate(1);
                sketch.push(to);
            }
        } else if sketch.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) > 0.4) && sketch.len() < 20_000 {
            sketch.push(p);
        }
    }
    let dab = brush && resp.clicked();
    if dab {
        app.layout.sketch.clear();
        app.layout.sketch.extend(at);
    }
    if !(resp.drag_stopped() || dab) {
        return;
    }
    let pts = std::mem::take(&mut app.layout.sketch);
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let points: Vec<[f64; 2]> = pts.iter().map(|p| [round(p.0), round(p.1)]).collect();
    let away = ui.input(|i| i.modifiers.alt);
    let mark = match (tool, pts.as_slice()) {
        ("maskRect" | "maskEllipse", [a, b]) if (a.0 - b.0).abs() >= 1.0 && (a.1 - b.1).abs() >= 1.0 => json!({
            "shape": if tool == "maskRect" { "rectangle" } else { "ellipse" },
            "x": round(a.0.min(b.0)), "y": round(a.1.min(b.1)), "w": round((a.0 - b.0).abs()), "h": round((a.1 - b.1).abs()), "hide": away,
        }),
        ("maskLasso" | "popLasso", p) if p.len() > 2 => json!({"points": points, "hide": away}),
        _ if brush && !points.is_empty() => {
            json!({"points": points, "width": app.layout.design.width, "hide": matches!(tool, "maskHide" | "popHide")})
        }
        _ => return,
    };
    let Some(layout) = shown_layout(app, li) else { return };
    let Some(id) = target(app, &layout, tool, pts.first().copied()) else {
        app.session.notify(tl!("Choose an item first: the mask is drawn on it"), true);
        return;
    };
    let key = if tool.starts_with("pop") { "popOut" } else { "mask" };
    let has = layout
        .element(id)
        .and_then(|e| e.look.as_ref())
        .is_some_and(|l| if key == "mask" { l.mask.is_some() } else { l.pop_out.is_some() });
    // Painting back what was never hidden, or in what never came out, changes nothing.
    if !has && matches!(tool, "maskShow" | "popHide") {
        app.session.notify(tl!("Nothing is hidden there yet"), true);
        return;
    }
    let done = app.run_by_user("layout.look", json!({"layout": li, "element": id, key: {"add": [mark]}}));
    say(app, done);
    app.layout.choose(vec![id]);
}

/// The tool's shape or stroke so far, and the brush's ring round the pointer.
pub(super) fn overlay(app: &RustGisApp, painter: &egui::Painter, page: Rect, s: f32, pointer: Option<Pos2>) {
    let Some(tool) = app.layout.tool.filter(|t| is_tool(t)) else { return };
    let accent = Color32::from_rgb(0xE0, 0x3E, 0x8C);
    let line = Stroke::new(1.6, accent);
    let pts: Vec<Pos2> = app.layout.sketch.iter().map(|p| to_screen(page, s, *p)).collect();
    let wide = (app.layout.design.width * f64::from(s)) as f32;
    match (tool, pts.as_slice()) {
        ("maskRect", [a, b]) => {
            painter.rect_stroke(Rect::from_two_pos(*a, *b), CornerRadius::ZERO, line, egui::StrokeKind::Middle);
        }
        ("maskEllipse", [a, b]) => {
            let r = Rect::from_two_pos(*a, *b);
            painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() / 2.0, line));
        }
        ("maskLasso" | "popLasso", p) if p.len() > 1 => {
            painter.add(egui::Shape::closed_line(p.to_vec(), line));
        }
        ("maskHide" | "maskShow" | "popShow" | "popHide", p) => {
            if p.len() > 1 {
                painter.add(egui::Shape::line(p.to_vec(), Stroke::new(wide, accent.gamma_multiply(0.35))));
            }
            if let Some(at) = pointer {
                painter.circle_stroke(at, wide / 2.0, Stroke::new(2.5, Color32::WHITE));
                painter.circle_stroke(at, wide / 2.0, Stroke::new(1.0, accent));
            }
        }
        _ => {}
    }
}

/// What the mouse does with `tool`, for the line under the page.
pub(super) fn hint(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "maskLasso" | "maskRect" | "maskEllipse" => {
            tl!("Drag round what to keep of the item chosen; Alt takes it away; Esc to stop. The Design tab undoes or removes the mask")
        }
        "maskHide" | "maskShow" => tl!("Drag to paint; the brush's width is in the Design tab; Esc to stop"),
        "magicErase" => tl!("Click a colour in a picture to clear it; Esc to stop"),
        "popLasso" => tl!("Drag round where the map runs out of its frame; Alt takes it away; Esc to stop"),
        "popShow" | "popHide" => tl!("Paint along the frame's edge to let the map out or back in; Esc to stop"),
        _ => return None,
    })
}

/// Opens page `k` of presentation `i` on the Design tab, its items laid out if they aren't yet.
pub(crate) fn open_slide(app: &mut RustGisApp, i: usize, k: usize) -> Result<(), String> {
    let made = app.run_by_user("presentation.designPage", json!({"presentation": i, "page": k}))?;
    app.run("layout.activate", json!({"layout": made["layout"]}))?;
    app.docs.page = k;
    app.docs.playing = None;
    crate::doctabs::leave(app);
    app.layout.choose(Vec::new());
    open(app);
    Ok(())
}

/// The presentation's page that shows the layout: it, and the page.
fn slide_of(app: &RustGisApp, li: usize) -> Option<(usize, usize)> {
    use rustgis_engine::map::presentation::Show;
    let name = &app.session.project.layouts.get(li)?.name;
    let all = &app.session.project.presentations;
    // The one open first: a layout can be a page of several.
    let first = app.session.active_presentation;
    let order = first.into_iter().chain((0..all.len()).filter(|i| Some(*i) != first));
    order.into_iter().find_map(|i| {
        let shows = |p: &rustgis_engine::map::presentation::Page| matches!(&p.show, Some(Show::Layout { layout }) if layout.eq_ignore_ascii_case(name));
        let pages = &all.get(i)?.pages;
        // The page it was opened from, where it still shows it.
        let here = Some(app.docs.page).filter(|k| pages.get(*k).is_some_and(shows));
        here.or_else(|| pages.iter().position(shows)).map(|k| (i, k))
    })
}

/// Over the tabs of a layout that is a slide: back to the slides, the slides before and after, a
/// new one, and the show.
pub(super) fn slide_bar(app: &mut RustGisApp, ui: &mut Ui, li: usize, t: &Tokens) {
    let Some((i, k)) = slide_of(app, li) else { return };
    let pages = app.session.project.presentations.get(i).map_or(&[][..], |p| &p.pages);
    let n = pages.len();
    // One that moves can't be laid out as items.
    let still = |k: Option<usize>| k.filter(|k| pages.get(*k).is_some_and(|p| !rustgis_engine::cmd::presentation::moves(p)));
    let (before, after) = (still(k.checked_sub(1)), still(Some(k + 1)));
    let mut go = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if ui.small_button(tl!("Slides")).on_hover_text(tl!("Back to the presentation")).clicked() {
            let _ = app.run("presentation.activate", json!({"presentation": i}));
            app.docs.page = k;
            crate::doctabs::open(app, crate::doctabs::Doc::Presentation);
        }
        for (icon, to, tip) in [("◀", before, tl!("Design the slide before")), ("▶", after, tl!("Design the slide after"))] {
            if ui.add_enabled(to.is_some(), egui::Button::new(icon).small()).on_hover_text(tip).clicked() {
                go = to;
            }
        }
        let at = [("n", (k + 1).to_string()), ("total", n.to_string())];
        ui.label(
            egui::RichText::new(crate::i18n::fmt("Slide {n} of {total}", &[(at[0].0, &at[0].1), (at[1].0, &at[1].1)]))
                .small()
                .color(t.text_dim),
        );
        if ui.small_button("+").on_hover_text(tl!("New slide after this one")).clicked() {
            match app.run_by_user("presentation.blankPage", json!({"presentation": i, "at": k + 1, "title": tl!("Title")})) {
                Ok(_) => go = Some(k + 1),
                Err(e) => app.session.notify(e, true),
            }
        }
        if ui.small_button(tl!("Present")).clicked() {
            let r = app.run("ui.present", json!({"presentation": i, "page": k}));
            say(app, r);
        }
    });
    ui.separator();
    if let Some(k) = go
        && let Err(e) = open_slide(app, i, k)
    {
        app.session.notify(e, true);
    }
}

/// The Design tab.
pub(super) fn panel(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, t: &Tokens) {
    tools(app, ui, t);
    ui.add_space(4.0);
    let chosen: Vec<u32> = app.layout.chosen().into_iter().filter(|id| layout.element(*id).is_some()).collect();
    let first = chosen.first().and_then(|id| layout.element(*id));
    let look = first.and_then(|e| e.look.as_deref()).cloned().unwrap_or_default();
    let open = first.is_some_and(|e| !e.locked);
    let set = |app: &mut RustGisApp, mut p: Value| {
        (p["layout"], p["elements"]) = (json!(li), json!(chosen));
        let done = app.run_by_user("layout.look", p);
        say(app, done);
    };
    // Blending and opacity over the layers, as image editors have them.
    ui.add_enabled_ui(open, |ui| {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("design_blend")
                .selected_text(tl!(look.blend.label()))
                .width(112.0)
                .show_ui(ui, |ui| {
                    for b in Blend::ALL {
                        if ui.selectable_label(b == look.blend, tl!(b.label())).clicked() && b != look.blend {
                            set(app, json!({"blend": b.code()}));
                        }
                    }
                })
                .response
                .on_hover_text(tl!("How it mixes with what is under it"));
            if let Some(v) = slide(ui, "opacity", f64::from(look.opacity) * 100.0, 0.0..=100.0, "%", tl!("Opacity")) {
                set(app, json!({"opacity": v / 100.0}));
            }
        });
    });
    layers(app, ui, layout, li, t);
    actions(app, ui, layout, li, &chosen);
    let Some(e) = first else {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tl!("Choose a layer to change how it looks.")).small().color(t.text_dim));
        history(app, ui, t);
        return;
    };
    ui.add_enabled_ui(open, |ui| {
        section(ui, "Effects", true, |ui| effects(app, ui, &look, &set));
        section(ui, "Adjust Colours", !look.adjust.is_default(), |ui| adjust(app, ui, &look.adjust, &set));
        section(ui, "Mask", look.mask.is_some(), |ui| mask(app, ui, layout, e, look.mask.as_ref(), "mask", &set, t));
        if is_frame(e) {
            section(ui, "Pop Out of the Frame", true, |ui| mask(app, ui, layout, e, look.pop_out.as_ref(), "popOut", &set, t));
        }
    });
    history(app, ui, t);
}

fn section(ui: &mut Ui, title: &'static str, open: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!(title)).font(semibold(12.5)))
        .id_salt(("design", title))
        .default_open(open)
        .show(ui, |ui| add(ui));
}

/// A small slider with its value beside it: the new value once it is let go or typed.
fn slide(ui: &mut Ui, id: &str, value: f64, range: std::ops::RangeInclusive<f64>, unit: &str, tip: &str) -> Option<f64> {
    let id = ui.scope_id().with(id);
    // While it is dragged, the value under the pointer.
    let mut v = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(value);
    let slider = ui.add(egui::Slider::new(&mut v, range.clone()).show_value(false)).on_hover_text(tip);
    let typed =
        ui.add(egui::DragValue::new(&mut v).range(range).max_decimals(0).suffix(unit).update_while_editing(false)).on_hover_text(tip);
    for r in [&slider, &typed] {
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tip));
    }
    let moving = slider.dragged() || typed.dragged() || typed.has_focus();
    if moving {
        ui.data_mut(|d| d.insert_temp(id, v));
        return None;
    }
    ui.data_mut(|d| d.remove::<f64>(id));
    ((v - value).abs() > 1e-3).then_some(v)
}

/// The tools in a row, and what the one in the hand is set to.
fn tools(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let hand = app.layout.in_hand();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
        if crate::qgislayout::tbtn(ui, "select_item", "Select/Move Item", true, hand == PageTool::Select) {
            take_up(app, PageTool::Select);
        }
        for (icon, tip, tool) in TOOLS {
            let on = hand == PageTool::Draw(tool);
            if crate::qgislayout::tbtn(ui, icon, tip, true, on) {
                take_up(app, if on { PageTool::Select } else { PageTool::Draw(tool) });
            }
        }
    });
    let form = &mut app.layout.design;
    match hand {
        PageTool::Draw("maskHide" | "maskShow" | "popShow" | "popHide") => {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tl!("Width")).small().color(t.text_dim));
                ui.add(egui::Slider::new(&mut form.width, 0.5..=60.0).logarithmic(true).max_decimals(1).suffix(" mm"));
            });
        }
        PageTool::Draw("magicErase") => {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tl!("Tolerance")).small().color(t.text_dim));
                ui.add(egui::DragValue::new(&mut form.tolerance).range(0.0..=100.0).speed(0.5).max_decimals(0));
                ui.checkbox(&mut form.everywhere, tl!("Everywhere"))
                    .on_hover_text(tl!("Clears the colour in the whole picture, not only where it joins on"));
            });
        }
        _ => {}
    }
}

/// Every item as a layer, the top one first: shown or not, locked or not, with marks for its
/// effects and mask; dragged up or down into its place.
fn layers(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, t: &Tokens) {
    const ROW: f32 = 22.0;
    let chosen = app.layout.chosen();
    let frame = egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(4).inner_margin(egui::Margin::same(3));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt(("design_layers", li)).max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let top = ui.cursor().min;
            for e in layout.elements.iter().rev() {
                let on = chosen.contains(&e.id);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (icon, state, off, tip) in [
                        ("eye", e.visible, "Show this item", json!({"visible": !e.visible})),
                        (if e.locked { "lock" } else { "unlock" }, e.locked, "Lock Item", json!({"locked": !e.locked})),
                    ]
                    .map(|(i, s, tip, q)| (i, s, q, tip))
                    {
                        let (r, resp) = ui.allocate_exact_size(vec2(18.0, ROW), Sense::click());
                        let ink = if state { t.icon } else { t.text_disabled };
                        crate::icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(15.0, 15.0)), icon, ink, t.accent);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, state, tl!(tip)));
                        if resp.on_hover_text(tl!(tip)).clicked() {
                            let mut q = off;
                            (q["layout"], q["element"]) = (json!(li), json!(e.id));
                            let done = app.run_by_user("layout.update", q);
                            say(app, done);
                        }
                    }
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click_and_drag());
                    if on || app.layout.design.dragged == Some(e.id) {
                        ui.painter().rect_filled(r, 3.0, t.checked);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 3.0, t.hover);
                    }
                    let mut x = r.min.x + if e.group.is_some() { 12.0 } else { 3.0 };
                    let ir = Rect::from_min_size(pos2(x, r.center().y - 8.0), vec2(16.0, 16.0));
                    crate::icons::paint(ui.painter(), ir, items::kind_icon(&e.kind), t.icon, t.accent);
                    x += 21.0;
                    let name = if e.name.trim().is_empty() { tl!(e.kind.label()).to_string() } else { e.name.clone() };
                    let ink = if e.visible { t.text } else { t.text_dim };
                    // Marks for what its look has, at the row's end.
                    let look = e.look.as_deref();
                    let marks = [
                        (look.is_some_and(|l| l.mask.is_some() || l.pop_out.is_some()), "◐"),
                        (
                            look.is_some_and(|l| l.shadow.is_some() || l.glow.is_some() || l.outline.is_some() || !l.adjust.is_default()),
                            "fx",
                        ),
                    ];
                    let mut end = r.max.x - 4.0;
                    for (_, m) in marks.iter().filter(|m| m.0) {
                        let g = ui.painter().layout_no_wrap((*m).to_string(), regular(11.0), t.accent_text);
                        end -= g.size().x;
                        ui.painter().galley(pos2(end, r.center().y - g.size().y / 2.0), g, t.accent_text);
                        end -= 5.0;
                    }
                    let clip = Rect::from_min_max(pos2(x, r.min.y), pos2(end, r.max.y));
                    ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).text(
                        pos2(x, r.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        regular(12.5),
                        ink,
                    );
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &name));
                    if resp.clicked() {
                        if ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl) {
                            app.layout.toggle(e.id);
                        } else {
                            app.layout.choose(vec![e.id]);
                        }
                    }
                    if resp.drag_started() && !e.locked {
                        app.layout.design.dragged = Some(e.id);
                    }
                });
            }
            // Where the row dragged would go, and its move once it is let go.
            if let Some(id) = app.layout.design.dragged {
                let n = layout.elements.len();
                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                    let gap = (((p.y - top.y) / ROW).round().max(0.0) as usize).min(n);
                    let y = top.y + gap as f32 * ROW;
                    ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(2.0, t.accent));
                    if ui.input(|i| i.pointer.any_released()) {
                        app.layout.design.dragged = None;
                        let with = layout.group_of(id);
                        let above = layout.elements.iter().rev().take(gap).filter(|e| !with.contains(&e.id)).count();
                        let to = n - with.len() - above;
                        // Where it is already: nothing to do.
                        let now = layout.elements.iter().take_while(|e| !with.contains(&e.id)).count();
                        if to != now {
                            let done = app.run_by_user("layout.arrange", json!({"layout": li, "element": id, "to": to}));
                            say(app, done);
                        }
                    }
                } else {
                    app.layout.design.dragged = None;
                }
                ui.ctx().request_repaint();
            }
        });
    });
}

/// The buttons under the layers.
fn actions(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, chosen: &[u32]) {
    let grouped = chosen.iter().filter_map(|id| layout.element(*id)).any(|e| e.group.is_some());
    let any = !chosen.is_empty();
    let one = json!(chosen.first());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
        for (icon, tip, on, id, p) in [
            ("add_group", "Group", chosen.len() > 1, "layout.group", json!({"elements": chosen})),
            ("explode_layers", "Ungroup", grouped, "layout.ungroup", json!({"elements": chosen})),
            ("duplicate", "Duplicate Item", any, "layout.duplicateElement", json!({"element": one})),
            ("raise", "Raise Selected Items", any, "layout.arrange", json!({"element": one, "to": "forward"})),
            ("lower", "Lower Selected Items", any, "layout.arrange", json!({"element": one, "to": "backward"})),
            ("copy", "Copy Look (paste it on other layers)", any, "", json!("copy")),
            ("paste", "Paste Look", any, "", json!("paste")),
            ("delete", "Delete Item", any, "layout.removeElements", json!({"elements": chosen})),
        ] {
            let from = egui::Id::unique("design_look_copied");
            let copied = ui.data(|d| d.get_temp::<u32>(from)).filter(|id| layout.element(*id).is_some());
            let on = on && (icon != "paste" || copied.is_some());
            if !crate::qgislayout::tbtn(ui, icon, tip, on, false) {
                continue;
            }
            if icon == "copy" {
                if let Some(id) = chosen.first() {
                    ui.data_mut(|d| d.insert_temp(from, *id));
                }
                continue;
            }
            let (id, mut p) = if icon == "paste" { ("layout.look", json!({"elements": chosen, "from": copied})) } else { (id, p) };
            p["layout"] = json!(li);
            match app.run_by_user(id, p) {
                Ok(v) if id == "layout.duplicateElement" => app.layout.choose_made(&v),
                Ok(_) if id == "layout.removeElements" => app.layout.choose(Vec::new()),
                Ok(_) => {}
                Err(e) => app.session.notify(e, true),
            }
        }
    });
}

/// A shadow, a glow and an outline, each a tick with its colour and numbers.
fn effects(app: &mut RustGisApp, ui: &mut Ui, look: &Look, set: &dyn Fn(&mut RustGisApp, Value)) {
    use super::format::paths::settled;
    egui::Grid::new("design_effects").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        let row = |app: &mut RustGisApp,
                   ui: &mut Ui,
                   key: &str,
                   label: &str,
                   on: Option<Rgba>,
                   more: &mut dyn FnMut(&mut RustGisApp, &mut Ui)| {
            let mut ticked = on.is_some();
            if ui.checkbox(&mut ticked, label).changed() {
                set(app, json!({key: ticked}));
            }
            ui.horizontal(|ui| {
                let Some(color) = on else { return };
                let mut c = crate::theme::c32(color);
                let resp = crate::widgets::color_button(ui, &mut c);
                if resp.changed() {
                    crate::widgets::one_step_per_press(app, &resp);
                    set(app, json!({key: {"color": crate::theme::rgba(c).hex()}}));
                }
                more(app, ui);
            });
            ui.end_row();
        };
        let soft = f64::from(Look::MAX_SOFT);
        row(app, ui, "shadow", tl!("Shadow"), look.shadow.map(|s| s.color), &mut |app, ui| {
            let Some(s) = look.shadow else { return };
            for (k, sign, v, range) in
                [("x", "→", s.offset_x, -50.0..=50.0), ("y", "↓", s.offset_y, -50.0..=50.0), ("blur", "~", s.blur, 0.0..=soft)]
            {
                if let Some(v) = settled(ui, f64::from(v), range, (sign, "")) {
                    set(app, json!({"shadow": {k: v}}));
                }
            }
        });
        row(app, ui, "glow", tl!("Glow"), look.glow.map(|s| s.color), &mut |app, ui| {
            if let Some(v) = look.glow.and_then(|s| settled(ui, f64::from(s.blur), 0.0..=soft, ("~", " pt"))) {
                set(app, json!({"glow": {"blur": v}}));
            }
        });
        row(app, ui, "outline", tl!("Outline"), look.outline.map(|o| o.color), &mut |app, ui| {
            if let Some(v) = look.outline.and_then(|o| settled(ui, o.width, 0.1..=Look::MAX_OUTLINE, ("", " pt"))) {
                set(app, json!({"outline": {"width": v}}));
            }
        });
    });
}

/// Looks to start from, then each adjustment.
fn adjust(app: &mut RustGisApp, ui: &mut Ui, a: &Adjust, set: &dyn Fn(&mut RustGisApp, Value)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        if ui.add(egui::Button::selectable(a.is_default(), tl!("None")).small()).clicked() {
            set(app, json!({"adjust": false}));
        }
        for (code, name, preset) in Adjust::PRESETS {
            if ui.add(egui::Button::selectable(*a == preset, tl!(name)).small()).clicked() {
                set(app, json!({"adjust": code}));
            }
        }
    });
    ui.add_space(3.0);
    egui::Grid::new("design_adjust").num_columns(2).spacing(vec2(8.0, 3.0)).show(ui, |ui| {
        for (key, label, v, range, unit) in [
            ("brightness", "Brightness", a.brightness, -100.0..=100.0, ""),
            ("contrast", "Contrast", a.contrast, -100.0..=100.0, ""),
            ("saturation", "Saturation", a.saturation, -100.0..=100.0, ""),
            ("warmth", "Warmth", a.warmth, -100.0..=100.0, ""),
            ("hue", "Hue", a.hue, -180.0..=180.0, "°"),
            ("blur", "Blur", a.blur, 0.0..=Adjust::MAX_BLUR, " pt"),
        ] {
            ui.label(tl!(label));
            ui.horizontal(|ui| {
                if let Some(v) = slide(ui, key, v, range, unit, tl!(label)) {
                    set(app, json!({"adjust": {key: v}}));
                }
            });
            ui.end_row();
        }
        let mut on = a.tint.is_some();
        if ui.checkbox(&mut on, tl!("Tint")).changed() {
            set(app, json!({"adjust": {"tint": if on { json!("#B08650B4") } else { Value::Null }}}));
        }
        if let Some(tint) = a.tint {
            let mut c = crate::theme::c32(tint);
            let resp = crate::widgets::color_button(ui, &mut c);
            if resp.changed() {
                crate::widgets::one_step_per_press(app, &resp);
                set(app, json!({"adjust": {"tint": crate::theme::rgba(c).hex()}}));
            }
        }
        ui.end_row();
    });
}

/// A mask, or where a frame's map pops out (`key`): the layer whose shapes it takes, its soft
/// edge, and its shapes taken back or away.
fn mask(
    app: &mut RustGisApp,
    ui: &mut Ui,
    layout: &Layout,
    e: &Element,
    m: Option<&LookMask>,
    key: &str,
    set: &dyn Fn(&mut RustGisApp, Value),
    t: &Tokens,
) {
    use super::format::paths::settled;
    let pop = key == "popOut";
    if m.is_none() {
        let say = if pop {
            tl!("Drag round land at the frame's edge with Pop Out, or let a whole layer out:")
        } else {
            tl!("Draw what to keep with a mask tool above, or take a map layer's shapes:")
        };
        ui.label(egui::RichText::new(say).small().color(t.text_dim));
    }
    let on_layer = m.and_then(|m| m.layer.as_ref());
    // The layers of the map the shapes are read from.
    let frame = on_layer.and_then(|l| l.frame).or_else(|| is_frame(e).then_some(e.id)).or_else(|| layout.first_frame());
    let map = frame.and_then(|id| layout.element(id)).and_then(|f| match &f.kind {
        ElementKind::MapFrame { map, .. } => app.session.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(map)),
        _ => None,
    });
    let names: Vec<String> = map.into_iter().flat_map(|m| &m.layers).filter(|l| !l.is_raster()).map(|l| l.name.clone()).collect();
    egui::Grid::new(("design_mask", key)).num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        let label = ui.label(tl!("Layer"));
        egui::ComboBox::from_id_salt(("design_mask_layer", key))
            .selected_text(on_layer.map_or(tl!("None"), |l| l.name.as_str()))
            .width(150.0)
            .show_ui(ui, |ui| {
                if ui.selectable_label(on_layer.is_none(), tl!("None")).clicked() && on_layer.is_some() {
                    set(app, json!({key: {"layer": null}}));
                }
                for n in &names {
                    let on = on_layer.is_some_and(|l| l.name == *n);
                    if ui.selectable_label(on, n).clicked() && !on {
                        set(app, json!({key: {"layer": n}}));
                    }
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();
        if let Some(l) = on_layer {
            ui.label(tl!("Grow")).on_hover_text(tl!("How far round the layer's shapes it reaches: sea along a coast"));
            if let Some(v) = settled(ui, l.grow, 0.0..=LookMask::LAYER_REACH, ("", " mm")) {
                set(app, json!({key: {"layer": {"grow": v}}}));
            }
            ui.end_row();
        }
        let Some(m) = m else { return };
        ui.label(tl!("Soft edge"));
        ui.horizontal(|ui| {
            if let Some(v) = settled(ui, m.feather, 0.0..=LookMask::MAX_FEATHER, ("", " mm")) {
                set(app, json!({key: {"feather": v}}));
            }
            let mut invert = m.invert;
            if !pop && ui.checkbox(&mut invert, tl!("Invert")).on_hover_text(tl!("Hides what it shows, and shows what it hides")).changed()
            {
                set(app, json!({key: {"invert": invert}}));
            }
        });
        ui.end_row();
    });
    let Some(m) = m else { return };
    ui.horizontal(|ui| {
        if ui.add_enabled(!m.marks.is_empty(), egui::Button::new(tl!("Undo Last Shape")).small()).clicked() {
            set(app, json!({key: {"undo": 1}}));
        }
        if ui.add(egui::Button::new(tl!("Remove")).small()).clicked() {
            set(app, json!({key: false}));
        }
    });
}

/// What was done, the latest first: a click goes back to just after it.
fn history(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    section(ui, "History", false, |ui| {
        let done: Vec<&'static str> = app.session.undo_labels().collect();
        let undone: Vec<&'static str> = app.session.redo_labels().take(5).collect();
        let mut go: Option<(&str, usize)> = None;
        for (i, l) in undone.iter().enumerate().rev() {
            if ui.selectable_label(false, egui::RichText::new(tl!(*l)).color(t.text_dim)).clicked() {
                go = Some(("edit.redo", i + 1));
            }
        }
        for (i, l) in done.iter().rev().take(12).enumerate() {
            if ui.selectable_label(i == 0, tl!(*l)).clicked() {
                go = Some(("edit.undo", i));
            }
        }
        if done.is_empty() && undone.is_empty() {
            ui.label(egui::RichText::new(tl!("Nothing done yet")).small().color(t.text_dim));
        }
        if let Some((id, n)) = go {
            for _ in 0..n {
                let _ = app.run_by_user(id, Value::Null);
            }
        }
    });
}
