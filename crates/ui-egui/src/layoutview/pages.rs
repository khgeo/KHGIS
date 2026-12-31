//! A layout's pages in its view: a narrow strip of small pictures beside the page (a small pill
//! while it is folded, on a phone, or where there is one page), and the pages before and after
//! drawn above and below the open one, to click or move to.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use super::*;
use crate::widgets::{menu_row, submenu_row};
use rustgis_engine::cmd::layout::pages_of;

/// The strip's width, points.
const STRIP: f32 = 92.0;
/// Between a page and the next, mm.
const GAP: f64 = 4.0;
/// A small picture's longer side, pixels.
const LONG: f64 = 560.0;
/// Small pictures kept.
const KEPT: usize = 40;

/// A page's small picture.
struct Thumb {
    texture: egui::TextureHandle,
    /// The page and the maps it was drawn from.
    of: u64,
    /// The project's revision it was last held against.
    revision: u64,
    /// Drawn without what was still on its way (tiles, reads): what had landed, to draw it again.
    waits: Option<(u64, u64)>,
    used: f64,
}

#[derive(Default)]
pub(crate) struct PagesView {
    thumbs: HashMap<u64, Thumb>,
    folded: bool,
    /// The page each layout was last left at, by its name.
    last: HashMap<String, u64>,
    /// The page being dragged in the strip.
    drag: Option<usize>,
    /// The page in view: the strip follows when it changes.
    seen: Option<usize>,
}

fn go(app: &mut RustGisApp, li: usize, id: &str, mut p: Value) {
    p["layout"] = json!(li);
    app.layout.choose(Vec::new());
    if let Err(e) = app.run_by_user(id, p) {
        app.session.notify(e, true);
    }
}

/// Opens layout `name` at the page it was left at.
pub(crate) fn open(app: &mut RustGisApp, name: &str) {
    let last = app.layout.pages.last.get(name).copied();
    let page = app.session.project.layouts.iter().position(|l| Some(l.instance_id()) == last && l.title() == name);
    let p = page.map_or_else(|| json!({"name": name}), |i| json!({"layout": i}));
    let _ = app.run("layout.activate", p);
}

/// The space the strip takes at the left of the view, and the rest for the page.
pub(super) fn split(app: &mut RustGisApp, ui: &Ui, li: usize) -> (Option<Rect>, Rect) {
    let area = ui.available_rect_before_wrap();
    if let Some(l) = app.session.project.layouts.get(li) {
        app.layout.pages.last.insert(l.title().to_string(), l.instance_id());
    }
    if pages_of(&app.session, li).len() < 2 || app.layout.pages.folded || app.chrome.is_some() || area.width() < 420.0 {
        return (None, area);
    }
    let x = area.min.x + STRIP;
    (Some(Rect::from_min_max(area.min, pos2(x, area.max.y))), Rect::from_min_max(pos2(x, area.min.y), area.max))
}

/// What page `li` is drawn from, in a number.
fn drawn_from(app: &RustGisApp, li: usize) -> u64 {
    struct To<'a>(&'a mut std::collections::hash_map::DefaultHasher);
    impl std::io::Write for To<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.write(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let p = &app.session.project;
    if let Some(l) = p.layouts.get(li) {
        let _ = serde_json::to_writer(To(&mut h), l);
        for m in p.maps.iter().filter(|m| l.elements.iter().any(|e| matches!(&e.kind, ElementKind::MapFrame { map, .. } if *map == m.name)))
        {
            let _ = serde_json::to_writer(To(&mut h), m);
        }
        let info = rustgis_engine::cmd::layout::page_info(&app.session, li, l.series.as_ref().map_or(0, |s| s.page));
        (info.page, info.pages, info.page_name).hash(&mut h);
    }
    h.finish()
}

/// Page `li`'s small picture, drawn when it has none or it changed: one page a frame, while
/// nothing is being dragged.
pub(super) fn thumb(app: &mut RustGisApp, ui: &Ui, li: usize, drew: &mut bool) -> Option<egui::TextureId> {
    let layout = app.session.project.layouts.get(li)?;
    let (id, w, h) = (layout.instance_id(), layout.width, layout.height);
    let (now, idle) = ui.input(|i| (i.time, !i.pointer.any_down()));
    let revision = app.session.revision;
    let have = app.layout.pages.thumbs.get_mut(&id).map(|t| {
        t.used = now;
        (t.texture.id(), t.revision == revision, t.of, t.waits)
    });
    let landed = landings();
    let stale = match have {
        None => true,
        Some((_, same, _, waits)) => !same || waits.is_some_and(|w| w != landed),
    };
    if !stale {
        return have.map(|x| x.0);
    }
    if *drew || !idle {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        return have.map(|x| x.0);
    }
    let of = drawn_from(app, li);
    if let Some((tex, _, was, waits)) = have
        && was == of
        && waits.is_none_or(|w| w == landed)
    {
        if let Some(t) = app.layout.pages.thumbs.get_mut(&id) {
            t.revision = revision;
        }
        return Some(tex);
    }
    *drew = true;
    let layout = app.session.project.layouts.get(li)?.clone();
    let info = rustgis_engine::cmd::layout::page_info(&app.session, li, layout.series.as_ref().map_or(0, |s| s.page));
    let dpi = (LONG / w.max(h).max(1.0) * 25.4).clamp(4.0, 150.0);
    let (drawn, said) = rustgis_engine::render::shadows_said(|| {
        rustgis_engine::render::layout::render_pending(&layout, &mut app.session.project.maps, dpi, &info)
    });
    let Ok((pm, pending)) = drawn else { return have.map(|x| x.0) };
    let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
    let texture = ui.ctx().load_texture("layout_thumb", img, egui::TextureOptions::LINEAR);
    let tex = texture.id();
    let waits = ((cfg!(target_arch = "wasm32") && pending.frames) || pending.legends || said.to_come).then_some(landed);
    let all = &mut app.layout.pages.thumbs;
    all.insert(id, Thumb { texture, of, revision, waits, used: now });
    if all.len() > KEPT
        && let Some(old) = all.iter().min_by(|a, b| a.1.used.total_cmp(&b.1.used)).map(|x| *x.0)
    {
        all.remove(&old);
    }
    ui.ctx().request_repaint();
    Some(tex)
}

/// The strip: each page small with its number; a click opens it, a drag moves it.
pub(super) fn strip(app: &mut RustGisApp, ui: &mut Ui, area: Rect, li: usize, t: &Tokens) {
    let all = pages_of(&app.session, li);
    ui.painter_at(area).rect_filled(area, 0.0, t.ribbon);
    ui.painter_at(area).line_segment([area.right_top(), area.right_bottom()], Stroke::new(1.0, t.border));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(6.0, 5.0))).id_salt("layout_pages"));
    let ui = &mut ui;
    ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
    ui.horizontal(|ui| {
        add_button(app, ui, li, true);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(egui::RichText::new("‹").size(14.0)).frame(false)).on_hover_text(tl!("Fold the pages")).clicked()
            {
                app.layout.pages.folded = true;
            }
        });
    });
    let follow = app.layout.pages.seen != Some(li);
    app.layout.pages.seen = Some(li);
    let mut drew = false;
    let mut tiles = Vec::new();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (k, i) in all.iter().enumerate() {
            let Some((w, h, name)) = app.session.project.layouts.get(*i).map(|l| (l.width, l.height, l.name.clone())) else { continue };
            let wide = (STRIP - 24.0).min(96.0 * (w / h.max(1.0)) as f32);
            let size = vec2(wide, wide * (h / w.max(1.0)) as f32);
            let (cell, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y + 18.0), Sense::hover());
            let r = Rect::from_min_size(pos2(cell.center().x - size.x / 2.0, cell.min.y + 2.0), size);
            let resp = ui.interact(cell, ui.scope_id().with(("page", k)), crate::widgets::reorder_sense(ui, true));
            let label = crate::i18n::fmt("Page {n}", &[("n", &(k + 1).to_string())]);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            tiles.push(cell);
            let here = *i == li;
            if here && follow {
                ui.scroll_to_rect(cell, None);
            }
            if ui.is_rect_visible(cell) {
                ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                if let Some(tex) = thumb(app, ui, *i, &mut drew) {
                    ui.painter().image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let line = match (here, resp.hovered()) {
                    (true, _) => Stroke::new(2.0, t.accent),
                    (_, true) => Stroke::new(1.0, t.accent),
                    _ => Stroke::new(1.0, t.border),
                };
                ui.painter().rect_stroke(r.expand(1.0), 1.0, line, egui::StrokeKind::Outside);
                let (font, ink) = if here { (semibold(11.0), t.accent_text) } else { (regular(11.0), t.text_dim) };
                ui.painter().text(pos2(r.center().x, r.max.y + 3.0), Align2::CENTER_TOP, k + 1, font, ink);
            }
            if crate::widgets::reorder_drag(ui, &resp, true) {
                app.layout.pages.drag = Some(k);
            }
            if resp.clicked() && !here {
                go(app, li, "layout.goToPage", json!({"page": k + 1}));
            }
            let resp = resp.on_hover_text(name);
            resp.context_menu(|ui| menu(app, ui, *i));
        }
        if let (Some(from), Some(p)) = (app.layout.pages.drag, ui.input(|i| i.pointer.latest_pos())) {
            let slot = tiles.iter().filter(|r| r.center().y < p.y).count();
            let to = if slot > from { slot - 1 } else { slot };
            if to != from {
                let y = tiles.get(slot).map_or_else(|| tiles.last().map_or(p.y, |r| r.max.y + 2.0), |r| r.min.y - 3.0);
                ui.painter().hline(area.x_range().shrink(6.0), y, Stroke::new(2.0, t.accent));
            }
            if ui.input(|i| !i.pointer.primary_down()) {
                app.layout.pages.drag = None;
                if to != from
                    && let Some(i) = all.get(from)
                {
                    go(app, *i, "layout.movePage", json!({"to": to + 1}));
                }
            }
        }
    });
}

/// The + of the strip and the pill: what the new page holds.
fn add_button(app: &mut RustGisApp, ui: &mut Ui, li: usize, framed: bool) {
    let text = egui::RichText::new(format!("+ {}", tl!("Page"))).size(12.0);
    let button = egui::Button::new(text).frame(framed);
    egui::containers::menu::MenuButton::from_button(button)
        .ui(ui, |ui| add_rows(app, ui, li))
        .0
        .on_hover_text(tl!("Add a page to this layout"));
}

fn add_rows(app: &mut RustGisApp, ui: &mut Ui, li: usize) {
    ui.set_min_width(170.0);
    for (icon, label, with) in
        [("new_layout", "Blank Page", "nothing"), ("map", "Page with the Map", "map"), ("copy", "Copy of This Page", "copy")]
    {
        if menu_row(ui, icon, tl!(label), "", true).clicked() {
            go(app, li, "layout.addPage", json!({"with": with}));
            ui.close();
        }
    }
}

/// The pill where there is no strip: the page's number, those beside it, and the +.
pub(super) fn pill(app: &mut RustGisApp, ui: &mut Ui, area: Rect, li: usize, t: &Tokens) {
    let all = pages_of(&app.session, li);
    let at = all.iter().position(|i| *i == li).unwrap_or(0);
    let many = all.len() > 1;
    let w = match (many, app.chrome.is_none() && app.layout.pages.folded) {
        (true, true) => 146.0,
        (true, false) => 130.0,
        _ => 68.0,
    };
    // (Under the gallery's keys, where they reach it.)
    let down = if app.layout.wall.on && area.width() < 900.0 { 44.0 } else { 24.0 };
    let r = Rect::from_min_size(pos2(area.max.x - w - 10.0, area.min.y + down), vec2(w, 26.0));
    ui.painter_at(area).rect_filled(r, CornerRadius::same(13), t.ribbon.gamma_multiply(0.95));
    ui.painter_at(area).rect_stroke(r, CornerRadius::same(13), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let inner = egui::UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 2.0))).id_salt("layout_pages_pill");
    let mut ui = ui.new_child(inner.layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().button_padding = vec2(4.0, 1.0);
    if many {
        let step = |app: &mut RustGisApp, ui: &mut Ui, text: &str, tip: &str, can: bool, to: usize| {
            if ui.add_enabled(can, egui::Button::new(egui::RichText::new(text).size(14.0)).frame(false)).on_hover_text(tip).clicked() {
                go(app, li, "layout.goToPage", json!({"page": to}));
            }
        };
        step(app, &mut ui, "‹", tl!("Previous Page"), at > 0, at);
        let here = egui::RichText::new(format!("{} / {}", at + 1, all.len())).font(semibold(12.0));
        ui.menu_button(here, |ui| menu(app, ui, li)).response.on_hover_text(tl!("This page"));
        step(app, &mut ui, "›", tl!("Next Page"), at + 1 < all.len(), at + 2);
        if app.chrome.is_none()
            && app.layout.pages.folded
            && ui.add(egui::Button::new(egui::RichText::new("☰").size(12.0)).frame(false)).on_hover_text(tl!("Show the pages")).clicked()
        {
            app.layout.pages.folded = false;
        }
    }
    add_button(app, &mut ui, li, false);
}

/// The pages before and after the open one, above and below it; a click opens one where it is,
/// and moving until one is in the middle of the view opens it too. True when it did.
pub(super) fn beside(app: &mut RustGisApp, ui: &mut Ui, resp: &egui::Response, area: Rect, li: usize, page: Rect, s: f32) -> bool {
    let all = pages_of(&app.session, li);
    if all.len() < 2 || app.chrome.is_some() {
        return false;
    }
    let Some(at) = all.iter().position(|i| *i == li) else { return false };
    let painter = ui.painter_at(area);
    let gap = GAP as f32 * s;
    let mut drew = false;
    let free = app.layout.drag.is_none() && app.layout.tool.is_none();
    for (step, start) in [(-1isize, page.min.y - gap), (1, page.max.y + gap)] {
        let (mut k, mut y) = (at, start);
        while let Some(next) = k.checked_add_signed(step).filter(|n| *n < all.len()) {
            k = next;
            let Some((w, h)) = app.session.project.layouts.get(all[k]).map(|l| (l.width as f32 * s, l.height as f32 * s)) else { break };
            let top = if step < 0 { y - h } else { y };
            let r = Rect::from_min_size(pos2(page.center().x - w / 2.0, top), vec2(w, h));
            y = if step < 0 { top - gap } else { top + h + gap };
            if !r.intersects(area) {
                break;
            }
            painter.rect_filled(r.translate(vec2(3.0, 4.0)), 2.0, Color32::from_black_alpha(50));
            painter.rect_filled(r, 0.0, Color32::WHITE);
            if let Some(tex) = thumb(app, ui, all[k], &mut drew) {
                painter.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            painter.rect_filled(r, 0.0, Color32::from_black_alpha(18));
            let clicked = resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| r.contains(p));
            if free && (clicked || r.contains(area.center())) {
                // Where it is, as large as it is.
                if let Some(l) = app.session.project.layouts.get(all[k]) {
                    let zoom = s / fit(area, l);
                    let name = l.name.clone();
                    app.layout.views.insert(name, (zoom, r.center() - area.center()));
                }
                go(app, li, "layout.goToPage", json!({"page": k + 1}));
                ui.ctx().request_repaint();
                return true;
            }
        }
    }
    false
}

/// Page Up and Page Down.
pub(super) fn keys(app: &mut RustGisApp, ui: &Ui, li: usize) {
    if ui.ctx().text_edit_focused() || app.layout.drag.is_some() {
        return;
    }
    let all = pages_of(&app.session, li);
    if all.len() < 2 {
        return;
    }
    let step = ui.input_mut(|i| {
        let none = egui::Modifiers::NONE;
        isize::from(i.consume_key(none, egui::Key::PageDown)) - isize::from(i.consume_key(none, egui::Key::PageUp))
    });
    let to = all.iter().position(|i| *i == li).and_then(|k| k.checked_add_signed(step));
    if step != 0
        && let Some(to) = to.filter(|k| *k < all.len())
    {
        go(app, li, "layout.goToPage", json!({"page": to + 1}));
    }
}

/// Everything done with page `li`: the strip's and the pill's menu, and Pages in the menu bar.
pub(crate) fn menu(app: &mut RustGisApp, ui: &mut Ui, li: usize) {
    ui.set_min_width(210.0);
    let all = pages_of(&app.session, li);
    let at = all.iter().position(|i| *i == li).unwrap_or(0);
    let many = all.len() > 1;
    submenu_row(ui, "new_layout", tl!("Add Page"), |ui| add_rows(app, ui, li));
    submenu_row(ui, "page_setup", tl!("Page Size"), |ui| sizes(app, ui, li));
    ui.separator();
    for (label, can, to) in [("Previous Page", at > 0, at), ("Next Page", at + 1 < all.len(), at + 2)] {
        if menu_row(ui, "", tl!(label), "", can).clicked() {
            go(app, li, "layout.goToPage", json!({"page": to}));
            ui.close();
        }
    }
    for (label, can, to) in [("Move Page Up", at > 0, at), ("Move Page Down", at + 1 < all.len(), at + 2)] {
        if menu_row(ui, "", tl!(label), "", can).clicked() {
            go(app, li, "layout.movePage", json!({"to": to}));
            ui.close();
        }
    }
    ui.separator();
    let chosen = app.layout.chosen();
    let here = app.session.active_layout == Some(li);
    if menu_row(ui, "", tl!("Repeat Selected on All Pages"), "", many && here && !chosen.is_empty())
        .on_hover_text(tl!("Put the selected items at the same place on every page; again after a change brings the pages up to date"))
        .clicked()
    {
        repeat(app, li, &chosen);
        ui.close();
    }
    submenu_row(ui, "", tl!("Page Numbers"), |ui| {
        ui.set_min_width(150.0);
        for (label, place) in [
            ("Bottom Centre", "bottom"),
            ("Bottom Left", "bottom-left"),
            ("Bottom Right", "bottom-right"),
            ("Top Centre", "top"),
            ("Top Left", "top-left"),
            ("Top Right", "top-right"),
        ] {
            if menu_row(ui, "", tl!(label), "", true).clicked() {
                go(app, li, "layout.pageNumbers", json!({"place": place}));
                ui.close();
            }
        }
        ui.separator();
        if menu_row(ui, "", tl!("No Page Numbers"), "", true).clicked() {
            go(app, li, "layout.pageNumbers", json!({"on": false}));
            ui.close();
        }
    });
    let mine = app.session.project.layouts.get(li).map(|l| l.title().to_string()).unwrap_or_default();
    let mut others: Vec<String> = Vec::new();
    for l in &app.session.project.layouts {
        if l.title() != mine && !others.iter().any(|n| n == l.title()) {
            others.push(l.title().to_string());
        }
    }
    if !others.is_empty() {
        submenu_row(ui, "", tl!("Add Another Layout as Pages"), |ui| {
            ui.set_min_width(150.0);
            for n in &others {
                if menu_row(ui, "", n, "", true).clicked() {
                    go(app, li, "layout.joinPages", json!({"add": n}));
                    ui.close();
                }
            }
        });
    }
    if menu_row(ui, "", tl!("Move Page to Its Own Tab"), "", many).clicked() {
        go(app, li, "layout.splitPage", json!({}));
        ui.close();
    }
    if menu_row(ui, "delete", tl!("Delete Page"), "", many).clicked() {
        go(app, li, "layout.removePage", json!({}));
        ui.close();
    }
}

/// Repeats elements on the layout's other pages.
pub(crate) fn repeat(app: &mut RustGisApp, li: usize, ids: &[u32]) {
    if let Err(e) = app.run_by_user("layout.repeatElement", json!({"layout": li, "elements": ids})) {
        app.session.notify(e, true);
    }
}

/// Page `li`'s sizes, and the way it lies.
pub(crate) fn sizes(app: &mut RustGisApp, ui: &mut Ui, li: usize) {
    let landscape = app.session.project.layouts.get(li).is_some_and(|l| l.width > l.height);
    for (id, label, _, _) in rustgis_engine::map::layout::PAGES {
        if menu_row(ui, "", tl!(*label), "", true).clicked() {
            let o = if landscape { "landscape" } else { "portrait" };
            wall::resize(app, li, json!({"page": id, "orientation": o}));
            ui.close();
        }
    }
    ui.separator();
    for (o, label) in [("portrait", "Portrait"), ("landscape", "Landscape")] {
        if menu_row(ui, "", tl!(label), "", true).clicked() {
            wall::resize(app, li, json!({"orientation": o}));
            ui.close();
        }
    }
}
