//! Duplicate, Delete and Arrange, from the Format pane and the element's menu.

use crate::RustGisApp;
use egui::Ui;
use rustgis_engine::map::layout::{Arrange, ElementKind, Layout};
use serde_json::json;

/// Duplicate and Delete, under the properties: a locked element can be copied (the copy isn't
/// locked) but not deleted, nor a frame with a locked surround. Then the drawing order: Bring to
/// Front, Bring Forward, Send Backward, Send to Back.
pub(super) fn element_actions(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, id: u32) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button(tl!("Duplicate")).on_hover_text(tl!("Copy this element (Ctrl+D, ⌘D on a Mac)")).clicked() {
            duplicate_element(app, li, id);
        }
        if ui
            .add_enabled(layout.locked_in_removal(id).is_none(), egui::Button::new(tl!("Delete Element")))
            .on_hover_text(tl!("Delete (or Backspace)"))
            .on_disabled_hover_text(locked_delete())
            .clicked()
        {
            delete_element(app, li, id);
        }
    });
    // The drawing order, two buttons to a row (front and back, a step forward and back): a legend
    // brought to the front is drawn over the map frame under it.
    ui.label(egui::RichText::new(tl!("Arrange")).small().weak());
    egui::Grid::new(("layout_arrange", id)).num_columns(2).spacing(egui::vec2(6.0, 4.0)).show(ui, |ui| {
        for (k, to) in [Arrange::Front, Arrange::Back, Arrange::Forward, Arrange::Backward].into_iter().enumerate() {
            let b = egui::Button::new(tl!(to.label())).min_size(egui::vec2(124.0, 0.0));
            if ui.add_enabled(can_arrange(layout, id, to), b).on_hover_text(tl!(arrange_tip(to))).clicked() {
                arrange_element(app, li, id, to);
            }
            if k % 2 == 1 {
                ui.end_row();
            }
        }
    });
}

/// Copies an element and selects the copy (the Format pane's Duplicate and the right-click menu's).
fn duplicate_element(app: &mut RustGisApp, li: usize, id: u32) {
    if let Ok(v) = app.run("layout.duplicateElement", json!({"layout": li, "element": id})) {
        app.layout.choose_made(&v);
    }
}

/// Deletes an element (the Format pane's Delete Element and the right-click menu's). The caller
/// offers it only where [`Layout::locked_in_removal`] allows it; the command refuses otherwise.
fn delete_element(app: &mut RustGisApp, li: usize, id: u32) {
    let _ = app.run("layout.removeElement", json!({"layout": li, "element": id}));
    app.layout.selected = None;
}

/// Moves an element in the drawing order (the Format pane's buttons and the right-click menu's).
fn arrange_element(app: &mut RustGisApp, li: usize, id: u32, to: Arrange) {
    let _ = app.run("layout.arrange", json!({"layout": li, "element": id, "to": to.code()}));
}

/// Whether the step `to` in the drawing order moves element `id`: not one it can't take (already
/// on top, or at the bottom), and not a locked element's.
fn can_arrange(layout: &Layout, id: u32, to: Arrange) -> bool {
    let Some((at, n)) = layout.draw_order(id) else { return false };
    let locked = layout.element(id).is_some_and(|e| e.locked);
    let step = match to {
        Arrange::Front | Arrange::Forward => at + 1 < n,
        Arrange::Backward | Arrange::Back => at > 0,
    };
    step && !locked
}

/// What an arrange step does, for its tooltip.
fn arrange_tip(to: Arrange) -> &'static str {
    match to {
        Arrange::Front => "Draw it over every other element",
        Arrange::Forward => "Draw it over the element above it",
        Arrange::Backward => "Draw it under the element below it",
        Arrange::Back => "Draw it under every other element",
    }
}

/// The menu right-clicking element `id` opens: Duplicate and Delete (with their keys), the four
/// drawing-order steps, and for a map frame Zoom Frame. The rules are the Format pane's: a locked
/// element can be duplicated but not deleted, and an arrange step it can't take is greyed. Each
/// row runs the command the pane's button runs, so one Undo takes it back.
pub(super) fn element_menu(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, id: u32) {
    use crate::widgets::{menu_row, shortcut_text};
    let duplicate = shortcut_text(ui.ctx(), app, "layout.duplicateElement");
    if menu_row(ui, "", tl!("Duplicate"), &duplicate, true).on_hover_text(tl!("Copy this element")).clicked() {
        duplicate_element(app, li, id);
        ui.close();
    }
    if rustgis_engine::cmd::layout::pages_of(&app.session, li).len() > 1
        && menu_row(ui, "", tl!("Repeat on All Pages"), "", true)
            .on_hover_text(tl!("Put the selected items at the same place on every page; again after a change brings the pages up to date"))
            .clicked()
    {
        let ids = app.layout.chosen();
        super::pages::repeat(app, li, &ids);
        ui.close();
    }
    let delete = shortcut_text(ui.ctx(), app, "edit.delete");
    let chosen = app.layout.chosen();
    let can_delete = chosen.iter().all(|id| layout.locked_in_removal(*id).is_none());
    if menu_row(ui, "", tl!("Delete Element"), &delete, can_delete).on_disabled_hover_text(locked_delete()).clicked() {
        if chosen.len() > 1 {
            let _ = app.run("layout.removeElements", json!({"layout": li, "elements": chosen}));
            app.layout.choose(Vec::new());
        } else {
            delete_element(app, li, id);
        }
        ui.close();
    }
    // The items under where it was opened, each to pick (QGIS's Alt-click, in a menu): the one
    // selected may be on top of the others.
    let under = app.layout.menu_at.map(|(x, y)| layout.hits(x, y)).unwrap_or_default();
    if under.len() > 1 {
        ui.separator();
        ui.menu_button(tl!("Select Item Here"), |ui| {
            for e in under.iter().filter_map(|id| layout.element(*id)) {
                let name = if e.name.trim().is_empty() { tl!(e.kind.label()).to_string() } else { e.name.clone() };
                if ui.selectable_label(e.id == id, name).clicked() {
                    app.layout.selected = Some(e.id);
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    super::symbols::arranging(app, ui, li);
    ui.separator();
    for to in Arrange::ALL {
        if menu_row(ui, "", tl!(to.label()), "", can_arrange(layout, id, to)).on_hover_text(tl!(arrange_tip(to))).clicked() {
            arrange_element(app, li, id, to);
            ui.close();
        }
    }
    if layout.element(id).is_some_and(|e| matches!(e.kind, ElementKind::MapFrame { .. })) {
        ui.separator();
        // As double-clicking the frame does: its map follows the map view.
        let tip = tl!("Show the map view's extent in this frame");
        if menu_row(ui, "", tl!("Zoom Frame"), "", true).on_hover_text(tip).clicked() {
            let _ = app.run("layout.frameZoom", json!({"layout": li, "element": id, "to": "view"}));
            ui.close();
        }
    }
}

/// Why a locked element, or a frame with a locked surround, isn't deleted.
pub(crate) fn locked_delete() -> &'static str {
    tl!("It is locked, or one of its surrounds is: unlock it first")
}
