//! QGIS's Items panel for the layout view: every item of the layout, with its visibility, lock,
//! kind's icon and name.

use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::layout::Layout;
use serde_json::json;

use crate::theme::{Tokens, regular, semibold};
use crate::{RustGisApp, icons};

/// The icon of an element's kind, in the Items list.
pub(super) fn kind_icon(k: &rustgis_engine::map::layout::ElementKind) -> &'static str {
    match k.label() {
        "Map Frame" => "map",
        "North Arrow" => "north_arrow",
        "Scale Bar" => "scale_bar",
        "Legend" => "legend",
        "Colorbar" => "colorbar",
        "Text" => "label_item",
        "Picture" => "picture",
        "Table Frame" => "attribute_table",
        "Chart Frame" => "chart",
        "Rectangle" => "g_rect",
        "Ellipse" => "g_ellipse",
        "Path" => "g_pen",
        _ => "g_line",
    }
}

/// QGIS's Items panel: every item of the layout, the top one first, with a switch to show it, a
/// lock, its kind's icon and its name; a click selects it.
pub(super) fn items_list(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, t: &Tokens) {
    ui.label(egui::RichText::new(tl!("Items")).font(semibold(13.0)));
    egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(4).inner_margin(egui::Margin::same(3)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt(("layout_items", li)).max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                if layout.elements.is_empty() {
                    ui.label(egui::RichText::new(tl!("No items yet: add them from the Toolbox on the left")).small().color(t.text_dim));
                }
                for e in layout.elements.iter().rev() {
                    let on = app.layout.chosen().contains(&e.id);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let mut visible = e.visible;
                        if ui.checkbox(&mut visible, "").on_hover_text(tl!("Show this item")).changed() {
                            let _ = app.run("layout.update", json!({"layout": li, "element": e.id, "visible": visible}));
                        }
                        let (lr, lresp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                        icons::paint(
                            ui.painter(),
                            lr.shrink(1.0),
                            if e.locked { "lock" } else { "unlock" },
                            if e.locked { t.icon } else { t.text_disabled },
                            t.accent,
                        );
                        let tip = if e.locked { tl!("Unlock Item") } else { tl!("Lock Item") };
                        lresp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, e.locked, tip));
                        if lresp.on_hover_text(tip).clicked() {
                            let _ = app.run("layout.update", json!({"layout": li, "element": e.id, "locked": !e.locked}));
                        }
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                        if on {
                            ui.painter().rect_filled(r, 3.0, t.checked);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(r, 3.0, t.hover);
                        }
                        let ir = Rect::from_min_size(pos2(r.min.x + 2.0, r.min.y + 2.0), vec2(16.0, 16.0));
                        icons::paint(ui.painter(), ir, kind_icon(&e.kind), t.icon, t.accent);
                        let name = if e.name.trim().is_empty() { tl!(e.kind.label()).to_string() } else { e.name.clone() };
                        ui.painter().text(
                            pos2(ir.max.x + 6.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            &name,
                            regular(12.5),
                            if e.visible { t.text } else { t.text_dim },
                        );
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &name));
                        if resp.clicked() {
                            // Chosen to be moved or changed: back from a drawing tool.
                            if matches!(app.layout.in_hand(), super::PageTool::Draw(_)) {
                                super::take_up(app, super::PageTool::Select);
                            }
                            // Shift- or Ctrl-click adds it to the selection, or takes it out.
                            if ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl) {
                                app.layout.toggle(e.id);
                            } else {
                                app.layout.choose(vec![e.id]);
                            }
                        }
                    });
                }
            });
        },
    );
}
