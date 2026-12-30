//! The QGIS layout's print layout designer. While a layout is open the map's menus and toolbars
//! give way to the layout's own, as QGIS's Layout window has them: a menu bar (Layout, Edit,
//! View, Add Item, Atlas) headed by the layout's name and a way back to the map, and toolbars to
//! add items, arrange them and export. Item properties are in the Format pane on the right.

use egui::{CornerRadius, Sense, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::layoutview::{PageTool, design, take_up};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{enabled, menu_item, menu_row, submenu_row};

/// Adds an element of kind `p` to the open layout, for the selected map frame (or the first).
pub(crate) fn add(app: &mut RustGisApp, mut p: Value) {
    let Some(li) = app.session.active_layout else { return };
    take_up(app, PageTool::Select);
    p["layout"] = json!(li);
    if let Some(f) = crate::ribbon::layout_frame(app) {
        p["frame"] = json!(f);
    }
    match app.run_by_user("layout.addElement", p) {
        Ok(v) => app.layout.selected = v["element"].as_u64().map(|v| v as u32),
        Err(e) => app.session.notify(e, true),
    }
}

fn add_frame(app: &mut RustGisApp, shape: &str) {
    let Some(li) = app.session.active_layout else { return };
    take_up(app, PageTool::Select);
    if let Ok(v) = app.run_by_user("layout.addFrame", json!({"layout": li, "shape": shape})) {
        app.layout.selected = v["element"].as_u64().map(|v| v as u32);
    }
}

/// The selected element's arrangement or deletion.
fn on_selected(app: &mut RustGisApp, id: &str, extra: Value) {
    let (Some(li), Some(el)) = (app.session.active_layout, app.layout.selected) else { return };
    let mut p = json!({"layout": li, "element": el});
    if let (Some(o), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    if id == "layout.removeElement" {
        let all = app.layout.chosen();
        let done = if all.len() > 1 {
            app.run_by_user("layout.removeElements", json!({"layout": li, "elements": all})).is_ok()
        } else {
            app.run_by_user(id, p).is_ok()
        };
        if done {
            app.layout.choose(Vec::new());
        }
    } else if let Ok(v) = app.run_by_user(id, p)
        && id == "layout.duplicateElement"
    {
        app.layout.choose_made(&v);
    }
}

/// The items one can add: (icon, label, what to add).
const ITEMS: &[(&str, &str, &str)] = &[
    ("label_item", "Add Label", "text"),
    ("dynamic_text", "Add Dynamic Text (page, date, scale…)", "dynamicText"),
    ("legend", "Add Legend", "legend"),
    ("scale_bar", "Add Scale Bar", "scaleBar"),
    ("north_arrow", "Add North Arrow", "northArrow"),
    ("g_rect", "Add Rectangle", "rectangle"),
    ("g_ellipse", "Add Ellipse", "ellipse"),
    ("g_arrow", "Add Arrow", "arrow"),
    ("attribute_table", "Add Attribute Table", "table"),
    ("chart", "Add Chart", "chart"),
    ("colorbar", "Add Color Bar", "colorbar"),
];

/// The drawing tools: icon, name, tip and tool.
pub(crate) const DRAW_TOOLS: &[(&str, &str, &str, &str)] = &[
    ("g_pen", "Pen", "Pen (click for corners, drag for curves)", "pen"),
    ("g_freehand", "Pencil", "Pencil (draw freehand; it comes back smooth)", "pencil"),
    ("g_brush", "Brush", "Brush (paint a stroke, as ink, a nib or a dry brush)", "brush"),
    ("g_polygon", "Polygon", "Polygon (drag its box)", "polygonShape"),
    ("g_star", "Star", "Star (drag its box)", "star"),
    ("g_swatch", "Swatch", "Swatch (drag its box; a pattern from its Format pane)", "rectangleShape"),
];

/// The menu bar while a layout is open.
pub fn menu_bar(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let name =
        app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)).map(|l| l.title().to_string()).unwrap_or_default();
    egui::Panel::top("qgis_layout_menu_bar")
        .exact_size(30.0)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t.header).inner_margin(egui::Margin { left: 6, right: 8, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            ui.horizontal_centered(|ui| {
                // A book's page goes back to its book.
                if let Some(at) = crate::bookview::page_of(app)
                    && ui
                        .add(
                            egui::Button::new(egui::RichText::new(format!("← {}", tl!("Back to Book"))).color(t.on_accent))
                                .fill(t.accent)
                                .corner_radius(11),
                        )
                        .clicked()
                {
                    crate::bookview::back(app, at);
                }
                // Back to the map, then the layout's name: which window this is, at a glance.
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(format!("← {}", tl!("Back to Map"))).color(t.on_accent))
                            .fill(t.accent)
                            .corner_radius(11),
                    )
                    .on_hover_text(tl!("Close the layout and show the map"))
                    .clicked()
                {
                    let _ = app.run_by_user("layout.close", Value::Null);
                }
                ui.add_space(6.0);
                let badge = format!("{}: {name}", tl!("Print Layout"));
                ui.label(egui::RichText::new(badge).font(semibold(13.0)).color(t.accent_text));
                ui.add_space(10.0);
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button(tl!("Layout"), |ui| layout_menu(app, ui));
                    ui.menu_button(tl!("Edit"), |ui| edit_menu(app, ui));
                    ui.menu_button(tl!("View"), |ui| view_menu(app, ui));
                    ui.menu_button(tl!("Pages"), |ui| {
                        if let Some(li) = app.session.active_layout {
                            crate::layoutview::pages::menu(app, ui, li);
                        }
                    });
                    ui.menu_button(tl!("Add Item"), |ui| add_menu(app, ui));
                    ui.menu_button(tl!("Atlas"), |ui| atlas_menu(app, ui));
                });
            });
            let _ = full;
        });
}

fn layout_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(250.0);
    menu_item(ui, app, "new_layout", "New Layout", "layout.new", json!({"template": "blank"}));
    if menu_row(ui, "auto_layout", tl!("Auto Layout…"), "", true).clicked() {
        open_auto_layout(app);
        ui.close();
    }
    submenu_row(ui, "page_setup", tl!("Page Size"), |ui| {
        let Some(li) = app.session.active_layout else { return };
        crate::layoutview::pages::sizes(app, ui, li);
    });
    ui.separator();
    menu_item(ui, app, "export_image", "Export as Image (PNG)…", "ui.exportLayout", json!({"format": "png"}));
    menu_item(ui, app, "export_image", "Export as SVG…", "ui.exportLayout", json!({"format": "svg"}));
    menu_item(ui, app, "export", "Export as PDF…", "ui.exportLayout", json!({"format": "pdf"}));
    menu_item(ui, app, "print", "Print…", "ui.printLayout", Value::Null);
    menu_item(ui, app, "save_layout", "Save Layout File…", "ui.saveLayout", Value::Null);
    menu_item(ui, app, "open", "Import Layout…", "ui.importLayout", Value::Null);
    if let Some(li) = app.session.active_layout {
        crate::qgismore::layout_extras(app, ui, li);
    }
    ui.separator();
    menu_item(ui, app, "close", "Close Layout (Back to Map)", "layout.close", Value::Null);
}

fn edit_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(230.0);
    menu_item(ui, app, "undo", "Undo", "edit.undo", Value::Null);
    menu_item(ui, app, "redo", "Redo", "edit.redo", Value::Null);
    ui.separator();
    let sel = app.layout.selected.is_some();
    for (label, id, extra) in [
        ("Duplicate Item", "layout.duplicateElement", json!({})),
        ("Delete Item", "layout.removeElement", json!({})),
        ("Raise to Top", "layout.arrange", json!({"to": "front"})),
        ("Raise", "layout.arrange", json!({"to": "forward"})),
        ("Lower", "layout.arrange", json!({"to": "backward"})),
        ("Lower to Bottom", "layout.arrange", json!({"to": "back"})),
    ] {
        if menu_row(ui, "", tl!(label), "", sel).clicked() {
            on_selected(app, id, extra);
            ui.close();
        }
    }
    ui.separator();
    // Two or more selected (Shift- or Ctrl-click, or a box on the page): lined up or spread out.
    let many = app.layout.chosen().len() > 1;
    for (label, to) in [
        ("Align Left", "left"),
        ("Align Centre", "center"),
        ("Align Right", "right"),
        ("Align Top", "top"),
        ("Align Middle", "middle"),
        ("Align Bottom", "bottom"),
        ("Distribute Horizontally", "distributeH"),
        ("Distribute Vertically", "distributeV"),
    ] {
        if menu_row(ui, "", tl!(label), "", many).clicked() {
            if let Some(li) = app.session.active_layout {
                let all = app.layout.chosen();
                let _ = app.run_by_user("layout.align", json!({"layout": li, "elements": all, "to": to}));
            }
            ui.close();
        }
    }
    ui.separator();
    if let Some(li) = app.session.active_layout {
        crate::layoutview::arranging(app, ui, li);
    }
    ui.separator();
    if menu_row(ui, "", tl!("Select All"), "", true).clicked() {
        if let Some(li) = app.session.active_layout {
            let all: Vec<u32> =
                app.session.project.layouts.get(li).map(|l| l.elements.iter().rev().map(|e| e.id).collect()).unwrap_or_default();
            app.layout.choose(all);
        }
        ui.close();
    }
}

/// Add Item ▸ Legend Kit: a whole topographic legend, or one row after another, each a label, a
/// dotted leader and a symbol. The menu stays open, so rows can be added one by one.
fn legend_kit(app: &mut RustGisApp, ui: &mut Ui) {
    use rustgis_engine::cmd::layout::{legend_looks, map_signs, sign_sets};
    ui.set_min_width(220.0);
    let Some(li) = app.session.active_layout else { return };
    let key = egui::Id::unique("legend_kit_form");
    let (mut label, mut columns) = ui.data(|d| d.get_temp::<(String, usize)>(key)).unwrap_or((String::new(), 3));
    let lang_key = egui::Id::unique("legend_kit_signs");
    let mut sign_lang = ui.data(|d| d.get_temp::<&'static str>(lang_key)).unwrap_or("both");
    let khmer = crate::khdata::khmer();
    let lang = if khmer { "km" } else { "en" };
    let add = |app: &mut RustGisApp, mut p: Value| {
        (p["layout"], p["lang"]) = (json!(li), json!(lang));
        match app.run_by_user("layout.legendKit", p) {
            Ok(v) => app.layout.choose_made(&v),
            Err(e) => app.session.notify(e, true),
        }
    };
    ui.horizontal(|ui| {
        ui.label(tl!("Columns"));
        ui.add(egui::DragValue::new(&mut columns).range(1..=6));
        if ui.button(tl!("Whole Legend")).on_hover_text(tl!("Every row of a topographic legend, to edit or delete")).clicked() {
            // Columns as wide as the page lets them be, up to 70 mm each.
            let pw = app.session.project.layouts.get(li).map_or(210.0, |l| l.width);
            let n = columns as f64;
            let w = ((pw - 30.0 - 6.0 * (n - 1.0)) / n).clamp(30.0, 70.0);
            add(app, json!({"columns": columns, "w": w}));
            ui.close();
        }
    });
    // Drawn signs: the whole sheet, a set, or one after another.
    let name = |en: &str, km: &str| if khmer { km } else { en }.lines().next().unwrap_or_default().to_string();
    ui.menu_button(tl!("Drawn Map Signs"), |ui| {
        ui.set_min_width(220.0);
        ui.horizontal(|ui| {
            for (l, code) in [("ខ្មែរ + English", "both"), ("ខ្មែរ", "km"), ("English", "en")] {
                ui.selectable_value(&mut sign_lang, code, l);
            }
        });
        let signs = |app: &mut RustGisApp, of: Value| match app
            .run_by_user("layout.legendKit", json!({"layout": li, "signs": of, "lang": sign_lang}))
        {
            Ok(v) => app.layout.choose_made(&v),
            Err(e) => app.session.notify(e, true),
        };
        if ui.button(tl!("Whole Sheet")).on_hover_text(tl!("Every sign, in columns that fit the page")).clicked() {
            signs(app, json!("all"));
            ui.close();
        }
        if ui.button(tl!("Boundaries, Water and Along a River")).clicked() {
            signs(app, json!(["boundaries", "water", "riverside"]));
            ui.close();
        }
        ui.separator();
        for set in sign_sets() {
            ui.menu_button(name(&set.en, &set.km), |ui| {
                ui.set_min_width(200.0);
                if ui.button(tl!("The Whole Set")).clicked() {
                    signs(app, json!([set.id]));
                    ui.close();
                }
                ui.separator();
                for sign in map_signs().iter().filter(|s| s.set == set.id) {
                    if ui.selectable_label(false, name(&sign.en, &sign.km)).on_hover_text(tl!("Add this row under the last")).clicked() {
                        signs(app, json!([sign.id]));
                    }
                }
            });
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tl!("Label"));
        ui.add(egui::TextEdit::singleline(&mut label).hint_text(tl!("the look's name")).desired_width(130.0));
    });
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        for l in legend_looks() {
            let name = if khmer { l.khmer } else { l.label };
            if ui.selectable_label(false, name).on_hover_text(tl!("Add this row under the last")).clicked() {
                let mut row = json!({"look": l.id});
                if !label.trim().is_empty() {
                    row["label"] = json!(label.trim());
                }
                add(app, json!({"rows": [row]}));
                label.clear();
            }
        }
    });
    ui.data_mut(|d| {
        d.insert_temp(key, (label, columns));
        d.insert_temp(lang_key, sign_lang);
    });
}

fn view_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(260.0);
    let mut nav = app.layout.in_hand() == PageTool::Content;
    if ui.checkbox(&mut nav, tl!("Pan and Zoom the Map in Frames")).clicked() {
        take_up(app, if nav { PageTool::Content } else { PageTool::Select });
        ui.close();
    }
    let mut wall = crate::layoutview::wall::wanted(app);
    if ui.checkbox(&mut wall, tl!("Gallery (Layouts on the Wall at True Size)")).clicked() {
        let _ = app.run_by_user("ui.layoutGallery", json!({"on": wall}));
        ui.close();
    }
    let mut snap = !app.layout.no_snap;
    if ui.checkbox(&mut snap, tl!("Snap to Guides and Items")).clicked() {
        app.layout.no_snap = !snap;
        ui.close();
    }
    let mut rulers = !app.layout.no_rulers;
    if ui.checkbox(&mut rulers, tl!("Rulers")).clicked() {
        app.layout.no_rulers = !rulers;
        ui.close();
    }
    if let Some(li) = app.session.active_layout {
        menu_item(ui, app, "delete", "Clear Guides", "layout.guides", json!({"layout": li, "clear": true}));
    }
    ui.separator();
    menu_item(ui, app, "pane_right", "Item Properties", "ui.pane.format", Value::Null);
}

fn add_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(230.0);
    submenu_row(ui, "map", tl!("Add Map"), |ui| {
        for (shape, label) in [("rectangle", "Rectangle"), ("circle", "Circle"), ("ellipse", "Ellipse")] {
            if menu_row(ui, "", tl!(label), "", true).clicked() {
                add_frame(app, shape);
                ui.close();
            }
        }
        for (shape, label) in [("polygon", "Polygon (draw)"), ("lasso", "Lasso (draw)")] {
            if menu_row(ui, "", tl!(label), "", true).clicked() {
                let _ = app.run_by_user("ui.layoutTool", json!({"shape": shape}));
                ui.close();
            }
        }
    });
    submenu_row(ui, "g_pen", tl!("Draw"), |ui| {
        for (icon, name, tip, tool) in DRAW_TOOLS {
            let on = app.layout.tool == Some(*tool);
            if crate::widgets::selectable_menu_row(ui, icon, tl!(*name), on).on_hover_text(tl!(*tip)).clicked() {
                let _ = app.run_by_user("ui.layoutTool", json!({"shape": tool}));
                ui.close();
            }
        }
    });
    submenu_row(ui, "legend", tl!("Legend Kit"), |ui| legend_kit(app, ui));
    submenu_row(ui, "g_star", tl!("My Symbols"), |ui| crate::layoutview::symbols_menu(app, ui));
    for (icon, label, kind) in ITEMS {
        if menu_row(ui, icon, tl!(*label), "", true).clicked() {
            add(app, json!({"kind": kind}));
            ui.close();
        }
    }
    submenu_row(ui, "table", tl!("Add from Spreadsheet"), |ui| crate::sheetlayout::add_menu(app, ui));
    menu_item(ui, app, "picture", "Add Picture…", "ui.layoutPicture", Value::Null);
    if let Some(li) = app.session.active_layout {
        crate::qgismore::layout_topographic(app, ui, li);
    }
    if menu_row(ui, "explode_layers", tl!("Add Exploded Layers"), "", true).clicked() {
        if let Some(li) = app.session.active_layout
            && let Err(e) = app.run("layout.addExploded", json!({"layout": li}))
        {
            app.session.notify(e, true);
        }
        ui.close();
    }
    ui.separator();
    if menu_row(ui, "", tl!("Add Map Grid"), "", true).clicked() {
        add(app, json!({"kind": "grid"}));
        ui.close();
    }
    if menu_row(ui, "", tl!("Add Neatline"), "", true).clicked() {
        add(app, json!({"kind": "rectangle"}));
        ui.close();
    }
}

fn atlas_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(250.0);
    let Some(li) = app.session.active_layout else { return };
    submenu_row(ui, "atlas", tl!("Generate an Atlas From Layer"), |ui| {
        let layers: Vec<String> = app.session.map().layers.iter().filter(|l| !l.is_raster()).map(|l| l.name.clone()).collect();
        if layers.is_empty() {
            ui.label(egui::RichText::new(tl!("No vector layers")).weak());
        }
        for n in layers {
            if menu_row(ui, "", &n, "", true).clicked() {
                let mut p = json!({"layout": li, "layer": n});
                if let Some(f) = crate::ribbon::layout_frame(app) {
                    p["frame"] = json!(f);
                }
                let _ = app.run_by_user("layout.series", p);
                ui.close();
            }
        }
    });
    menu_item(ui, app, "prev_extent", "Previous Feature", "layout.seriesPage", json!({"layout": li, "page": "previous"}));
    menu_item(ui, app, "next_extent", "Next Feature", "layout.seriesPage", json!({"layout": li, "page": "next"}));
    menu_item(ui, app, "close", "Turn Atlas Off", "layout.series", json!({"layout": li, "off": true}));
}

/// A toolbar button that does `act` (enabled when `on`).
pub(crate) fn tbtn(ui: &mut Ui, icon: &str, tip: &str, on: bool, checked: bool) -> bool {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let tip = tl!(tip).to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &tip));
    if checked {
        ui.painter().rect_filled(r, CornerRadius::same(4), t.checked);
        ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if on && resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(4), t.hover);
    }
    crate::icons::paint(ui.painter(), r.shrink(4.0), icon, if on { t.icon } else { t.text_disabled }, t.accent);
    resp.on_hover_text(tip).clicked() && on
}

fn sep(ui: &mut Ui, t: &Tokens) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 22.0), Sense::hover());
    ui.painter().line_segment([pos2(r.center().x, r.min.y + 3.0), pos2(r.center().x, r.max.y - 3.0)], Stroke::new(1.0, t.border_strong));
}

/// The selected item's lock: (layout, element, locked).
fn selected_lock(app: &RustGisApp) -> Option<(usize, u32, bool)> {
    let (li, el) = (app.session.active_layout?, app.layout.selected?);
    let l = app.session.project.layouts.get(li)?;
    l.elements.iter().find(|e| e.id == el).map(|e| (li, el, e.locked))
}

/// The toolbars while a layout is open, as QGIS's Layout window has them: the Layout toolbar
/// (save, export, print, undo), the Navigation toolbar (the page's zoom) and the Actions
/// toolbar (the selected item's order, lock, copy and deletion) along the top, and the Toolbox
/// (select, move content and every item to add) down the left.
pub fn toolbars(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::top("qgis_layout_toolbars")
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin { left: 6, right: 6, top: 2, bottom: 2 }))
        .show(ui, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment([pos2(r.min.x - 6.0, r.max.y + 2.0), pos2(r.max.x + 6.0, r.max.y + 2.0)], Stroke::new(1.0, t.border));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
                // The Layout toolbar.
                for (icon, tip, id) in [
                    ("save", "Save Project", "ui.save"),
                    ("save_layout", "Save as Template (layout file)", "ui.saveLayout"),
                    ("print", "Print Layout", "ui.printLayout"),
                    ("export_image", "Export as Image (PNG)…", "ui.exportLayout"),
                    ("export_image", "Export as SVG…", "ui.exportLayout"),
                    ("export", "Export as PDF…", "ui.exportLayout"),
                    ("undo", "Undo", "edit.undo"),
                    ("redo", "Redo", "edit.redo"),
                ] {
                    if tbtn(ui, icon, tip, enabled(app, id), false) {
                        let p = match tip {
                            "Export as Image (PNG)…" => json!({"format": "png"}),
                            "Export as SVG…" => json!({"format": "svg"}),
                            "Export as PDF…" => json!({"format": "pdf"}),
                            _ => Value::Null,
                        };
                        let _ = app.run_by_user(id, p);
                    }
                }
                sep(ui, &t);
                // The Navigation toolbar: the page's zoom.
                if tbtn(ui, "zoom_full", "Zoom Full", true, false) {
                    app.layout.zoom_full();
                }
                if tbtn(ui, "zoom_in", "Zoom In", true, false) {
                    app.layout.zoom_by(1.25);
                }
                if tbtn(ui, "zoom_out", "Zoom Out", true, false) {
                    app.layout.zoom_by(0.8);
                }
                let wall = crate::layoutview::wall::wanted(app);
                if tbtn(ui, "gallery", "Gallery (Layouts on the Wall at True Size)", true, wall) {
                    let _ = app.run_by_user("ui.layoutGallery", json!({"on": !wall}));
                }
                if tbtn(ui, "zoom_actual", "Zoom to 100%", true, false) {
                    app.layout.zoom_actual();
                }
                // The selected items filling the view.
                let chosen = app.layout.chosen();
                if tbtn(ui, "zoom_sel", "Zoom to Selected Items", !chosen.is_empty(), false)
                    && let Some(layout) = app.session.active_layout.and_then(|li| app.session.project.layouts.get(li)).cloned()
                {
                    let boxes: Vec<(f64, f64, f64, f64)> = chosen.iter().filter_map(|id| layout.element(*id)).map(|e| e.bounds()).collect();
                    if let Some(first) = boxes.first() {
                        let (x0, y0, x1, y1) =
                            boxes.iter().fold((first.0, first.1, first.0 + first.2, first.1 + first.3), |(a, b, c, d), e| {
                                (a.min(e.0), b.min(e.1), c.max(e.0 + e.2), d.max(e.1 + e.3))
                            });
                        app.layout.zoom_to_box(&layout, (x0, y0, x1 - x0, y1 - y0));
                    }
                }
                sep(ui, &t);
                // The Actions toolbar: the selected item.
                let sel = app.layout.selected.is_some();
                for (icon, tip, id, extra) in [
                    ("raise", "Raise Selected Items", "layout.arrange", json!({"to": "forward"})),
                    ("lower", "Lower Selected Items", "layout.arrange", json!({"to": "backward"})),
                    ("bring_front", "Bring Selected Items to Front", "layout.arrange", json!({"to": "front"})),
                    ("send_back", "Send Selected Items to Back", "layout.arrange", json!({"to": "back"})),
                    ("duplicate", "Duplicate Item", "layout.duplicateElement", json!({})),
                ] {
                    if tbtn(ui, icon, tip, sel, false) {
                        on_selected(app, id, extra);
                    }
                }
                let lock = selected_lock(app);
                let locked = lock.is_some_and(|l| l.2);
                if tbtn(
                    ui,
                    if locked { "lock" } else { "unlock" },
                    if locked { "Unlock Item" } else { "Lock Item" },
                    lock.is_some(),
                    locked,
                ) && let Some((li, el, locked)) = lock
                {
                    let _ = app.run_by_user("layout.update", json!({"layout": li, "element": el, "locked": !locked}));
                }
                if tbtn(ui, "delete", "Delete Item", sel && !locked, false) {
                    on_selected(app, "layout.removeElement", json!({}));
                }
                sep(ui, &t);
                let props = app.ui.right == Some(crate::RightPane::Format);
                if tbtn(ui, "pane_right", "Items and Item Properties", true, props) {
                    let _ = app.run_by_user("ui.pane.format", Value::Null);
                }
                // A hint of what the mouse does, at the end of the row.
                let hint = match app.layout.in_hand() {
                    PageTool::Select => tl!("Click an item to select it, drag to move it; its properties are on the right"),
                    PageTool::Content => tl!("Drag in a map frame to pan its map, wheel to zoom it"),
                    PageTool::Pan => tl!("Drag to move the page, wheel to zoom it"),
                    PageTool::Zoom => tl!("Drag a box to zoom to it, click to zoom in, Alt-click out"),
                    PageTool::Draw(tool) => DRAW_TOOLS
                        .iter()
                        .find(|t| t.3 == tool)
                        .map(|t| t.2)
                        .or_else(|| design::TOOLS.iter().find(|t| t.2 == tool).map(|t| t.1))
                        .map_or("", |t| tl!(t)),
                };
                ui.add_space(10.0);
                ui.label(egui::RichText::new(hint).font(regular(11.5)).color(t.text_dim));
            });
        });
    // The Toolbox down the left, as QGIS's.
    egui::Panel::left("qgis_layout_toolbox")
        .exact_size(36.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin { left: 4, right: 4, top: 6, bottom: 6 }))
        .show(ui, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment([pos2(r.max.x + 4.0, r.min.y - 6.0), pos2(r.max.x + 4.0, r.max.y + 6.0)], Stroke::new(1.0, t.border));
            egui::ScrollArea::vertical().id_salt("qgis_layout_toolbox_scroll").show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                let hand = app.layout.in_hand();
                // QGIS's toolbox: the page's Pan and Zoom, then Select/Move Item and Move Item Content.
                if tbtn(
                    ui,
                    "explore",
                    "Pan Layout (drag the page; Space or the middle button pans with any tool)",
                    true,
                    hand == PageTool::Pan,
                ) {
                    take_up(app, PageTool::Pan);
                }
                if tbtn(ui, "zoom_box", "Zoom (drag a box to zoom to it; click to zoom in, Alt-click out)", true, hand == PageTool::Zoom) {
                    take_up(app, PageTool::Zoom);
                }
                if tbtn(ui, "select_item", "Select/Move Item", true, hand == PageTool::Select) {
                    take_up(app, PageTool::Select);
                }
                if tbtn(ui, "move_content", "Move Item Content (pan and zoom the map in a frame)", true, hand == PageTool::Content) {
                    take_up(app, PageTool::Content);
                }
                vsep(ui, &t);
                // A finished layout in one of several styles, in the right pane's Auto Layout tab.
                let auto = app.layout.auto.shown && app.ui.right == Some(crate::RightPane::Format);
                if tbtn(ui, "auto_layout", "Auto Layout (finished layouts in several styles)", true, auto) {
                    open_auto_layout(app);
                }
                vsep(ui, &t);
                if tbtn(ui, "map", "Add Map", true, false) {
                    add_frame(app, "rectangle");
                }
                if tbtn(ui, "picture", "Add Picture…", true, false) {
                    take_up(app, PageTool::Select);
                    let _ = app.run_by_user("ui.layoutPicture", Value::Null);
                }
                for (icon, tip, kind) in ITEMS {
                    if tbtn(ui, icon, tip, true, false) {
                        add(app, json!({"kind": kind}));
                    }
                }
                vsep(ui, &t);
                // Drawing, as an illustration program does.
                for (icon, _, tip, tool) in DRAW_TOOLS {
                    let on = hand == PageTool::Draw(tool);
                    if tbtn(ui, icon, tip, true, on) {
                        let shape = if on { Value::Null } else { json!(tool) };
                        let _ = app.run_by_user("ui.layoutTool", json!({"shape": shape}));
                    }
                }
                vsep(ui, &t);
                // Masks and erasers, as an image editor's; the Design tab opens beside them.
                for (icon, tip, tool) in design::TOOLS {
                    let on = hand == PageTool::Draw(tool);
                    if tbtn(ui, icon, tip, true, on) {
                        take_up(app, if on { PageTool::Select } else { PageTool::Draw(tool) });
                        if !on {
                            design::open(app);
                        }
                    }
                }
            });
        });
}

/// Opens the right pane on its Auto Layout tab.
fn open_auto_layout(app: &mut RustGisApp) {
    (app.layout.auto.shown, app.layout.design.shown) = (true, false);
    if app.ui.right != Some(crate::RightPane::Format) {
        let _ = app.run_by_user("ui.pane.format", Value::Null);
    }
}

/// A separator across the Toolbox.
fn vsep(ui: &mut Ui, t: &Tokens) {
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 9.0), Sense::hover());
    ui.painter().line_segment([pos2(r.min.x + 3.0, r.center().y), pos2(r.max.x - 3.0, r.center().y)], Stroke::new(1.0, t.border_strong));
}
