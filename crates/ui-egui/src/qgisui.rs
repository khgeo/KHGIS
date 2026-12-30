//! The QGIS-style layout, KHGIS's default: a menu bar (Project, Edit, View, Layer, Settings,
//! Plugins, Vector, Raster, Processing, Cambodia, Help), icon toolbars, the Browser and Layers
//! docked one above the other on the left, the Processing Toolbox on the right and the status
//! bar along the bottom. Settings › Interface switches back to the ribbon.
//!
//! Every menu entry and toolbar button runs one of KHGIS's commands, so the two layouts offer
//! the same work; the ribbon still opens below the toolbars while a print layout is open, for its
//! layout tools, or whenever View › Toolbars › Ribbon is on.
//!
//! Also here: Plugins › QGIS Plugins & Tools, which connects the user's own QGIS so its
//! Processing algorithms — QGIS's and those of installed QGIS plugins — join the toolbox
//! (`rustgis_qgis`).

use std::collections::BTreeMap;

use egui::{CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::Tool;
use rustgis_engine::analysis::{ParamKind, ToolSpec};
use serde_json::{Value, json};

use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{enabled, menu_item, menu_row, scrolling, submenu_row};
use crate::{RightPane, RustGisApp, icons};

/// The preference naming the layout: `qgis` or `ribbon`.
pub const PREF: &str = "interface_style";
/// The preference naming the Python of the QGIS connected last.
pub const PYTHON_PREF: &str = "qgis_python";
/// The preference naming the web app's QGIS bridge service.
pub const SERVICE_PREF: &str = "qgis_service";

/// The toolbars, in the order they're drawn: (id, name).
pub const TOOLBARS: &[(&str, &str)] = &[
    ("project", "Project Toolbar"),
    ("navigation", "Map Navigation Toolbar"),
    ("attributes", "Attributes Toolbar"),
    ("digitizing", "Digitizing Toolbar"),
    ("data", "Data Source Manager Toolbar"),
    ("plugins", "Plugins Toolbar"),
];

/// The QGIS-style layout's own state.
pub struct State {
    /// The Browser dock shows (above the Layers dock).
    pub browser: bool,
    /// The Layers dock shows.
    pub layers: bool,
    /// Where each panel is docked, and how panels are tabbed and stacked.
    pub docks: crate::qgisdock::Docks,
    /// Toolbars hidden in View › Toolbars, by id.
    pub hidden: Vec<String>,
    /// The ribbon shows below the toolbars (View › Toolbars › Ribbon).
    pub ribbon: bool,
    /// Settings › Options… is open.
    pub options: bool,
    /// The Layer Styling panel's page: 0 Symbology, 1 Labels, 2 Information.
    pub styling_page: u8,
    /// Layer Styling's Live update: changes show on the map as they're made; off, they show
    /// when Apply is pressed.
    pub live: bool,
    /// With Live update off, the styled layer as the map last showed it: its id and a copy.
    pub staged: Option<(u32, Box<rustgis_engine::map::Layer>)>,
    /// Layer Styling's Copy Style: the style taken (as `layer.copyStyle` gives it) and its kind.
    pub copied_style: Option<(Value, String)>,
    /// Plugins › QGIS Plugins & Tools.
    pub bridge: Bridge,
    /// The project (`Session::opened`) whose maps were opened with editing off, as QGIS opens
    /// layers read-only until Toggle Editing.
    pub editing_off_for: Option<u64>,
    /// The toolbars' rows, as arranged by dragging (ids); their widths as last drawn; the one
    /// being dragged.
    pub rows: Vec<Vec<String>>,
    pub toolbar_widths: std::collections::HashMap<String, f32>,
    pub dragging: Option<String>,
    /// The Feature Attributes form (see `featureform`).
    pub form: crate::featureform::State,
    /// The Browser panel's folders and listings (see `qgisbrowser`).
    pub browse: crate::qgisbrowser::State,
    /// Save As GeoPackage for QGIS's file name being typed (the browser has no save dialog).
    pub gpkg_name: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            browser: true,
            layers: true,
            docks: Default::default(),
            hidden: Vec::new(),
            ribbon: false,
            options: false,
            styling_page: 0,
            live: true,
            staged: None,
            copied_style: None,
            bridge: Bridge::default(),
            editing_off_for: None,
            rows: Vec::new(),
            toolbar_widths: Default::default(),
            dragging: None,
            form: Default::default(),
            browse: Default::default(),
            gpkg_name: None,
        }
    }
}

/// The QGIS Plugins & Tools window.
#[derive(Default)]
pub struct Bridge {
    pub open: bool,
    /// The Python typed or picked (empty: look in the usual places).
    pub python: String,
    /// The web app's bridge service address.
    pub service: String,
    /// A QGIS plugin .zip to install.
    pub zip: String,
    /// Work running on a thread of its own: what it does, and its answer once it has one.
    busy: Option<(String, std::sync::Arc<std::sync::Mutex<Option<Result<Value, String>>>>)>,
    /// The last answer: connected, installed, or what went wrong.
    last: Option<Result<String, String>>,
}

/// Reads the layout's preferences: the QGIS layout unless the user picked the ribbon (or the
/// shell keeps the ribbon by default, as tests do).
pub fn load(app: &mut RustGisApp) {
    let load = |k: &str| app.services.load_pref.as_ref().and_then(|l| l(k));
    let style = load(PREF);
    app.ui.qgis_layout = match style.as_deref() {
        Some("ribbon") => false,
        Some("qgis") => true,
        _ => app.services.qgis_layout_default,
    };
    if let Some(h) = load("qgis_toolbars_hidden") {
        app.ui.qgis.hidden = h.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    }
    app.ui.qgis.rows = rows_from_pref(&load("qgis_toolbar_rows").unwrap_or_default());
    if let Some(p) = load(PYTHON_PREF).filter(|p| !p.is_empty()) {
        app.ui.qgis.bridge.python = p.clone();
        #[cfg(not(target_arch = "wasm32"))]
        rustgis_qgis::runner::choose(Some(std::path::PathBuf::from(p)));
    }
    if let Some(s) = load(SERVICE_PREF) {
        // The browser keeps no tool list between visits: the service connected last is
        // connected again.
        if !s.is_empty()
            && let Some(connect) = &app.services.qgis_connect
        {
            let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
            connect(s.clone(), slot.clone());
            app.ui.qgis.bridge.busy = Some(("connect".into(), slot));
        }
        app.ui.qgis.bridge.service = s;
    }
    // As set up for teaching: Layer Styling docked on the right (the Browser and the Layers are
    // tabbed together on the left, see `qgisdock`).
    if app.ui.qgis_layout && app.ui.right.is_none() {
        // LEE RS Lab is a tab beside it, a default tool for the remote sensing class.
        app.ui.open_right(RightPane::RsLab);
        app.ui.open_right(RightPane::Symbology);
    }
    app.ui.qgis.live = load("qgis_style_live").as_deref() != Some("off");
    let wall = load("layout_gallery");
    let room = load("command_room").as_deref() == Some("on");
    crate::layoutview::wall::load(app, wall.as_deref());
    crate::featureform::load(app);
    if room && app.chrome.is_none() {
        let _ = crate::commandroom::switch(app, &json!({"on": true}));
    }
}

/// `ui.interface {"style": "qgis" | "ribbon"}`: switches the layout (no style: the other one).
pub fn switch(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    let qgis = match p.get("style").and_then(Value::as_str) {
        Some("qgis") => true,
        Some("ribbon") => false,
        None => !app.ui.qgis_layout,
        Some(other) => return Err(format!("unknown interface style '{other}': use qgis or ribbon")),
    };
    app.ui.qgis_layout = qgis;
    if let Some(save) = &app.services.save_pref {
        save(PREF, if qgis { "qgis" } else { "ribbon" });
    }
    Ok(json!({"style": if qgis { "qgis" } else { "ribbon" }}))
}

/// `ui.qgisToolbar {"id"}`: shows or hides a toolbar; `{"id": "ribbon"}` the ribbon.
pub fn toggle_toolbar(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    let id = p.get("id").and_then(Value::as_str).ok_or("id is required")?;
    if id == "ribbon" {
        app.ui.qgis.ribbon = !app.ui.qgis.ribbon;
        return Ok(Value::Null);
    }
    if !TOOLBARS.iter().any(|(t, _)| *t == id) {
        return Err(format!("no toolbar '{id}'"));
    }
    let hidden = &mut app.ui.qgis.hidden;
    if hidden.iter().any(|h| h == id) {
        hidden.retain(|h| h != id);
    } else {
        hidden.push(id.to_string());
    }
    if let Some(save) = &app.services.save_pref {
        save("qgis_toolbars_hidden", &app.ui.qgis.hidden.join(","));
    }
    Ok(Value::Null)
}

/// The top of the window: the header (when it is the native title bar), the menu bar, the
/// toolbars, and the ribbon when it shows.
pub fn top(app: &mut RustGisApp, ui: &mut Ui) {
    // On macOS the header is the window's title bar: it stays, with the menus below it.
    if app.ui.titlebar.is_some() {
        crate::chrome::header(app, ui);
    }
    // A print layout open: its own menus and toolbars, as QGIS's Layout window has them.
    if app.session.active_layout.is_some() {
        crate::qgislayout::menu_bar(app, ui);
        crate::qgislayout::toolbars(app, ui);
    } else {
        menu_bar(app, ui);
        toolbars(app, ui);
    }
    if app.ui.qgis.ribbon {
        crate::ribbon::show(app, ui);
    }
}

pub(crate) fn menu_bar(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::top("qgis_menu_bar")
        .exact_size(28.0)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t.header).inner_margin(egui::Margin { left: 6, right: 8, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            // The locator on the right: Command Search, as QGIS's search bar.
            let w = 230.0_f32.min(full.width() * 0.3).max(26.0);
            let r = Rect::from_min_max(pos2(full.max.x - w, full.center().y - 10.0), pos2(full.max.x, full.center().y + 10.0));
            let resp = ui.interact(r, egui::Id::unique("qgis_locator"), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::same(4), if resp.hovered() { t.hover } else { t.input });
            ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            icons::paint(
                ui.painter(),
                Rect::from_center_size(pos2(r.min.x + 11.0, r.center().y), vec2(12.0, 12.0)),
                "search",
                t.text_dim,
                t.accent,
            );
            if w > 80.0 {
                let hint = if ui.ctx().os().is_mac() { "⌘K" } else { "Ctrl+K" };
                let label = format!("{}  ({hint})", tl!("Command Search"));
                ui.painter().with_clip_rect(r.shrink(2.0)).text(
                    pos2(r.min.x + 22.0, r.center().y),
                    egui::Align2::LEFT_CENTER,
                    label,
                    regular(11.5),
                    t.text_dim,
                );
            }
            if resp.on_hover_text(tl!("Command Search")).clicked() {
                app.ui.command_search = Some(String::new());
            }
            // The language switch, beside it: ខ្មែរ | EN.
            let sw = 96.0;
            let lr = Rect::from_min_max(pos2(r.min.x - 10.0 - sw, full.center().y - 11.0), pos2(r.min.x - 10.0, full.center().y + 11.0));
            if full.width() > 520.0 {
                lang_switch(app, ui, lr, &t);
            }
            let left = Rect::from_min_max(full.min, pos2(if full.width() > 520.0 { lr.min.x } else { r.min.x } - 8.0, full.max.y));
            let mut menus = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)));
            menus.set_clip_rect(left);
            if app.ui.titlebar.is_none() {
                let (lr, _) = menus.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                app.paint_logo(&menus, lr);
                menus.add_space(2.0);
            }
            egui::MenuBar::new().ui(&mut menus, |ui| {
                // Under the bar, never over it.
                let below = Some(ui.max_rect().bottom());
                ui.menu_button(tl!("Project"), |ui| scrolling(ui, below, |ui| project_menu(app, ui)));
                ui.menu_button(tl!("Edit"), |ui| scrolling(ui, below, |ui| edit_menu(app, ui)));
                ui.menu_button(tl!("View"), |ui| scrolling(ui, below, |ui| view_menu(app, ui)));
                ui.menu_button(tl!("Layer"), |ui| scrolling(ui, below, |ui| layer_menu(app, ui)));
                ui.menu_button(tl!("Settings"), |ui| scrolling(ui, below, |ui| settings_menu(app, ui)));
                ui.menu_button(tl!("Plugins"), |ui| scrolling(ui, below, |ui| plugins_menu(app, ui)));
                ui.menu_button(tl!("Vector"), |ui| scrolling(ui, below, |ui| tools_menu(app, ui, false)));
                ui.menu_button(tl!("Raster"), |ui| scrolling(ui, below, |ui| tools_menu(app, ui, true)));
                ui.menu_button(tl!("Web"), |ui| scrolling(ui, below, |ui| web_menu(app, ui)));
                ui.menu_button(tl!("Processing"), |ui| scrolling(ui, below, |ui| processing_menu(app, ui)));
                ui.menu_button(tl!("Cambodia"), |ui| scrolling(ui, below, |ui| cambodia_menu(app, ui)));
                ui.menu_button(tl!("Help"), |ui| scrolling(ui, below, |ui| help_menu(app, ui)));
            });
            ui.advance_cursor_after_rect(full);
        });
}

/// The ខ្មែរ | EN switch: the interface language in one click.
fn lang_switch(app: &mut RustGisApp, ui: &mut Ui, r: Rect, t: &Tokens) {
    let current = crate::i18n::current().code();
    ui.painter().rect_filled(r, CornerRadius::same(11), t.input);
    ui.painter().rect_stroke(r, CornerRadius::same(11), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let half = r.width() / 2.0;
    for (i, (code, label, tip)) in [("km", "ខ្មែរ", "ប្ដូរទៅភាសាខ្មែរ"), ("en", "EN", "Switch to English")].into_iter().enumerate()
    {
        let part = Rect::from_min_size(pos2(r.min.x + half * i as f32, r.min.y), vec2(half, r.height())).shrink(2.0);
        let resp = ui.interact(part, egui::Id::unique(("qgis_lang", code)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current == code, label));
        let on = current == code;
        if on {
            ui.painter().rect_filled(part, CornerRadius::same(9), t.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(part, CornerRadius::same(9), t.hover);
        }
        let font = if code == "km" { regular(12.5) } else { semibold(11.5) };
        // Khmer letters need the Khmer font, which loads after the first frames.
        let label = if code == "km" && !ui.fonts_mut(|f| f.has_glyphs(&font, label)) { "KH" } else { label };
        ui.painter().text(part.center(), egui::Align2::CENTER_CENTER, label, font, if on { t.on_accent } else { t.text_dim });
        if resp.on_hover_text(tip).clicked() && !on {
            let _ = app.run_by_user("ui.language", json!({"code": code}));
        }
    }
}

/// A menu row that sets the map tool, checked while it is the tool.
fn tool_item(ui: &mut Ui, app: &mut RustGisApp, icon: &str, label: &str, tool: Tool) {
    let on = app.session.tool == tool;
    let shortcut = crate::keymap::shortcut_text(ui.ctx(), app, "tool.set", &json!({"tool": tool.code()}));
    let allowed = !tool.edits() || app.session.map().editing.settings.enabled;
    let resp = menu_row(ui, icon, tl!(label), &shortcut, allowed);
    if on {
        let t = Tokens::get(ui.ctx());
        ui.painter().rect_stroke(
            resp.rect.expand2(vec2(4.0, 0.0)),
            CornerRadius::same(5),
            Stroke::new(1.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    if resp.clicked() {
        app.map.cancel_sketch();
        let _ = app.run_by_user("tool.set", json!({"tool": tool.code()}));
        ui.close();
    }
}

/// A menu row with a check mark that runs `id` (a toggle).
fn check_item(ui: &mut Ui, app: &mut RustGisApp, on: bool, label: &str, id: &str, params: Value) {
    let mut checked = on;
    let resp = ui.add_enabled(enabled(app, id), egui::Checkbox::new(&mut checked, tl!(label)));
    if resp.clicked() {
        let _ = app.run_by_user(id, params);
        ui.close();
    }
}

fn project_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(240.0);
    menu_item(ui, app, "new", "New", "project.new", Value::Null);
    menu_item(ui, app, "open", "Open…", "ui.open", Value::Null);
    if app.session.project.maps.len() > 1 || !app.session.project.layouts.is_empty() {
        menu_item(ui, app, "catalog", "Open From Catalog", "ui.pane.catalog", Value::Null);
    }
    ui.separator();
    menu_item(ui, app, "save", "Save", "ui.save", Value::Null);
    menu_item(ui, app, "save_as", "Save As…", "ui.saveAs", Value::Null);
    menu_item(ui, app, "folder", "Project Contents", "ui.projectContents", Value::Null);
    menu_item(ui, app, "calendar", "Project Plan", "ui.projectPlan", Value::Null);
    menu_item(ui, app, "atlas", "Map Book", "ui.mapBook", Value::Null);
    menu_item(ui, app, "metro_map", "Metro Map", "ui.metroMap", Value::Null);
    menu_item(ui, app, "m3_model", "3D Model", "ui.model3d", Value::Null);
    menu_item(ui, app, "crop_monitor", "Crop Monitor", "ui.cropMonitor", Value::Null);
    menu_item(ui, app, "package", "Save As GeoPackage for QGIS…", "ui.saveGpkgQgis", Value::Null);
    ui.separator();
    submenu_row(ui, "export", tl!("Import/Export"), |ui| {
        menu_item(ui, app, "export_map", "Export Map to Image…", "ui.exportMap", Value::Null);
        menu_item(ui, app, "export_pdf", "Export Map to PDF…", "ui.printMap", Value::Null);
        menu_item(ui, app, "export_layer", "Export Layer…", "ui.exportLayer", Value::Null);
        crate::cadtools::save_menu(app, ui);
        menu_item(ui, app, "bookmark_import", "Import Bookmarks…", "ui.openItem", json!({"kind": "bookmarks"}));
        menu_item(ui, app, "bookmark_export", "Export Bookmarks…", "ui.saveItem", json!({"kind": "bookmarks"}));
        ui.separator();
        crate::qgismore::exports(app, ui);
    });
    ui.separator();
    menu_item(ui, app, "new_map", "New Map View", "map.new", Value::Null);
    menu_item(ui, app, "new_layout", "New Print Layout", "layout.new", json!({"template": "blank"}));
    menu_item(ui, app, "new_layout", "Cambodia A4 Map Layout", "khgis.autoLayout", json!({"lang": lang()}));
    menu_item(ui, app, "new_layout", "Parcel Sheet (a Page per Parcel)", "layout.parcelSheet", json!({"lang": lang()}));
    crate::qgismore::project(app, ui);
    ui.separator();
    menu_item(ui, app, "crs", "Properties… (Coordinate System)", "ui.dialog", json!({"name": "coordinateSystem"}));
    menu_item(ui, app, "snapping", "Snapping Options", "edit.snapping", Value::Null);
    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.separator();
        if menu_row(ui, "close", tl!("Exit KHGIS"), "", true).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    }
}

fn edit_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(240.0);
    menu_item(ui, app, "undo", "Undo", "edit.undo", Value::Null);
    menu_item(ui, app, "redo", "Redo", "edit.redo", Value::Null);
    ui.separator();
    menu_item(ui, app, "cut", "Cut Features", "ui.cut", Value::Null);
    menu_item(ui, app, "copy", "Copy Features", "ui.copy", Value::Null);
    menu_item(ui, app, "paste", "Paste Features", "edit.paste", Value::Null);
    menu_item(ui, app, "paste", "Paste Features as New Layer", "edit.pasteSpecial", Value::Null);
    menu_item(ui, app, "delete", "Delete Selected", "edit.delete", Value::Null);
    ui.separator();
    submenu_row(ui, "select", tl!("Select"), |ui| {
        tool_item(ui, app, "select", "Select Features by Area or Single Click", Tool::Select);
        tool_item(ui, app, "select", "Select Features by Polygon", Tool::SelectPolygon);
        tool_item(ui, app, "select", "Select Features by Freehand", Tool::SelectLasso);
        tool_item(ui, app, "select", "Select Features by Radius", Tool::SelectRadius);
        ui.separator();
        menu_item(ui, app, "select_all", "Select All Features", "select.all", Value::Null);
        menu_item(ui, app, "select_invert", "Invert Feature Selection", "select.switch", Value::Null);
        menu_item(ui, app, "clear_sel", "Deselect Features from All Layers", "select.clear", Value::Null);
        menu_item(ui, app, "layer_from_selection", "New Layer From Selection", "select.layerFromSelection", Value::Null);
    });
    ui.separator();
    let editing = app.session.map().editing.settings.enabled;
    check_item(ui, app, editing, "Toggle Editing", "edit.enable", Value::Null);
    tool_item(ui, app, "point_tool", "Add Point Feature", Tool::CreatePoint);
    tool_item(ui, app, "line_tool", "Add Line Feature", Tool::CreateLine);
    tool_item(ui, app, "polygon_tool", "Add Polygon Feature", Tool::CreatePolygon);
    tool_item(ui, app, "vertices", "Vertex Tool", Tool::EditVertices);
    tool_item(ui, app, "split", "Split Features", Tool::CutPolygon);
    tool_item(ui, app, "edit", "Reshape Features", Tool::Reshape);
    menu_item(ui, app, "union", "Merge Selected Features", "edit.merge", Value::Null);
    crate::digitize::menu(app, ui);
    crate::cadtools::menu(app, ui);
    menu_item(ui, app, "split", "Multipart to Singleparts", "edit.explode", Value::Null);
    menu_item(ui, app, "history", "Edit Status", "ui.pane.editing", Value::Null);
    ui.separator();
    crate::qgismore::edit(app, ui);
}

fn view_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(250.0);
    tool_item(ui, app, "pan", "Pan Map", Tool::Explore);
    tool_item(ui, app, "identify", "Identify Features", Tool::Identify);
    tool_item(ui, app, "zoom_box", "Zoom In (Box)", Tool::ZoomIn);
    menu_item(ui, app, "zoom_in", "Zoom In", "map.zoomIn", Value::Null);
    menu_item(ui, app, "zoom_out", "Zoom Out", "map.zoomOut", Value::Null);
    ui.separator();
    menu_item(ui, app, "zoom_full", "Zoom Full", "map.zoomFull", Value::Null);
    menu_item(ui, app, "zoom_sel", "Zoom to Selection", "select.zoomTo", Value::Null);
    menu_item(ui, app, "zoom_layer", "Zoom to Layer", "layer.zoomTo", Value::Null);
    menu_item(ui, app, "prev_extent", "Zoom Last", "map.prevExtent", Value::Null);
    menu_item(ui, app, "next_extent", "Zoom Next", "map.nextExtent", Value::Null);
    menu_item(ui, app, "goto_xy", "Go to Coordinates…", "ui.dialog", json!({"name": "goToXY"}));
    ui.separator();
    tool_item(ui, app, "measure", "Measure Line", Tool::Measure);
    tool_item(ui, app, "measure_area", "Measure Area", Tool::MeasureArea);
    ui.separator();
    submenu_row(ui, "bookmark", tl!("Spatial Bookmarks"), |ui| {
        menu_item(ui, app, "bookmark_new", "New Spatial Bookmark…", "ui.dialog", json!({"name": "bookmark"}));
        menu_item(ui, app, "bookmark", "Show Spatial Bookmarks", "ui.pane.bookmarks", Value::Null);
        crate::qgismore::bookmarks(app, ui);
    });
    submenu_row(ui, "graticule", tl!("Decorations"), |ui| {
        let g = app.session.map().graticule;
        check_item(ui, app, g, "Grid (Graticule)", "map.graticule", Value::Null);
        menu_item(ui, app, "transparency", "Map Effects", "map.effects", Value::Null);
    });
    // Flat, globe (global scene) or local scene, and the celestial body the map is on.
    submenu_row(ui, "globe_view", tl!("Map View: 2D, Globe or Local Scene"), |ui| crate::ribbon::view_mode_menu(ui, app));
    submenu_row(ui, "graticule", tl!("Globe Options"), |ui| crate::globeopts::panel(app, ui));
    submenu_row(ui, "planet", tl!("Celestial Body"), |ui| crate::ribbon::body_menu(ui, app));
    submenu_row(ui, "pane_right", tl!("Map Views (2 to 4 Maps at Once)"), |ui| crate::mapviews::menu(ui, app));
    menu_item(ui, app, "relief", "Lifelike Styles: Roads, Rivers, Fields…", "ui.lifelike", json!({}));
    menu_item(ui, app, "relief", "Drawn and Stitched Maps…", "ui.mapCrafts", json!({}));
    menu_item(ui, app, "models_3d", "3D Models (Place Trees, Crops and Rupa 3D Models)", "ui.pane.models3d", Value::Null);
    menu_item(ui, app, "m3_model", "Command Room (the Map on a Table of Light)", "ui.commandRoom", Value::Null);
    menu_item(ui, app, "explode_layers", "Layer Explorer (Layers Stacked Apart)", "ui.layerExplorer", Value::Null);
    menu_item(ui, app, "explode_layers", "Layer Room (Layers as Sheets of Glass)", "ui.layerRoom", Value::Null);
    menu_item(ui, app, "gallery", "Gallery (Layouts on the Wall at True Size)", "ui.layoutGallery", Value::Null);
    menu_item(ui, app, "landscape_3d", "Open in Cambodia 3D (Landscape, Trees, Houses)", "ui.cambodia3d", json!({}));
    menu_item(ui, app, "time_slider", "Temporal Controller", "ui.timeSlider", Value::Null);
    crate::qgismore::view(app, ui);
    ui.separator();
    submenu_row(ui, "pane", tl!("Panels"), |ui| panels(app, ui));
    submenu_row(ui, "pane", tl!("Toolbars"), |ui| {
        for (id, name) in TOOLBARS {
            let on = !app.ui.qgis.hidden.iter().any(|h| h == id);
            check_item(ui, app, on, name, "ui.qgisToolbar", json!({"id": id}));
        }
        ui.separator();
        let on = app.ui.qgis.ribbon;
        check_item(ui, app, on, "Ribbon (every KHGIS tool)", "ui.qgisToolbar", json!({"id": "ribbon"}));
    });
    ui.separator();
    menu_item(ui, app, "update", "Refresh", "map.reloadWebLayers", json!({}));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let full = ui.ctx().input(|i| i.viewport().fullscreen).unwrap_or(false);
        if menu_row(ui, if full { "single" } else { "" }, tl!("Toggle Full Screen Mode"), "F11", true).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
            ui.close();
        }
    }
}

/// View › Panels: each dock, checked while it shows.
fn panels(app: &mut RustGisApp, ui: &mut Ui) {
    let browser = app.ui.qgis.browser;
    let layers = app.ui.qgis.layers;
    check_item(ui, app, layers, "Layers", "ui.pane.contents", Value::Null);
    check_item(ui, app, browser, "Browser", "ui.pane.catalog", Value::Null);
    let sources = app.ui.left == Some(crate::LeftPane::Sources);
    check_item(ui, app, sources, "Data Source Manager", "ui.pane.sources", Value::Null);
    ui.separator();
    for (pane, label, id) in [
        (RightPane::Geoprocessing, "Processing Toolbox", "ui.pane.geoprocessing"),
        (RightPane::Symbology, "Layer Styling", "ui.pane.symbology"),
        (RightPane::Labeling, "Labels", "ui.pane.labeling"),
        (RightPane::History, "Processing History", "ui.pane.history"),
        (RightPane::Bookmarks, "Spatial Bookmarks", "ui.pane.bookmarks"),
        (RightPane::RsLab, "LEE RS Lab", "ui.pane.rslab"),
        (RightPane::Console, "Console (Results and Charts)", "ui.pane.console"),
        (RightPane::Motion, "Motion Studio Properties", "ui.pane.motion"),
        (RightPane::Charts, "Chart Gallery", "ui.pane.charts"),
        (RightPane::PointClouds, "Point Cloud Studio", "ui.pane.pointClouds"),
        (RightPane::GeeLulc, "GEE LULC Toolkit", "ui.pane.geeLulc"),
        (RightPane::GeeCode, "Earth Engine Code", "ui.pane.geeCode"),
        (RightPane::SitePlanner, "Site Planner", "ui.pane.sitePlanner"),
        (RightPane::Models3d, "3D Models", "ui.pane.models3d"),
        (RightPane::Script, "Python Console (Scripts)", "ui.pane.script"),
        (RightPane::Notebook, "Notebook", "ui.pane.notebook"),
        (RightPane::Sql, "SQL", "ui.pane.sql"),
        (RightPane::LayerProperties, "Layer Properties", "ui.pane.layerProperties"),
        (RightPane::Editing, "Edits", "ui.pane.editing"),
        (RightPane::Directions, "Directions", "ui.pane.directions"),
        (RightPane::Assistant, "AI Assistant", "ui.pane.assistant"),
        (RightPane::DiagnosticLog, "Log Messages", "ui.pane.diagnosticLog"),
    ] {
        let on = app.ui.right_open.contains(&pane);
        check_item(ui, app, on, label, id, Value::Null);
    }
    crate::qgismore::panels(app, ui);
}

fn layer_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(260.0);
    menu_item(ui, app, "data_source", "Data Source Manager", "ui.pane.sources", Value::Null);
    submenu_row(ui, "add_data", tl!("Create Layer"), |ui| {
        crate::newlayer::menu(app, ui);
        ui.separator();
        submenu_row(ui, "add_data", tl!("New Layer From Template"), |ui| crate::ribbon::layer_templates_gallery(ui, app));
    });
    submenu_row(ui, "add_data", tl!("Add Layer"), |ui| {
        menu_item(ui, app, "add_data", "Add Vector or Raster Layer…", "ui.addData", Value::Null);
        menu_item(ui, app, "add_delimited", "Add Delimited Text Layer…", "ui.addDelimited", Value::Null);
        menu_item(ui, app, "web_data", "Add Layer From URL…", "ui.addUrl", Value::Null);
        menu_item(ui, app, "web_map", "Add WMS/WMTS, WFS or ArcGIS Layer…", "ui.addService", Value::Null);
        menu_item(ui, app, "basemap", "Add XYZ Tile Layer…", "ui.dialog", json!({"name": "addTiles"}));
        menu_item(ui, app, "add_gpkg", "Add GeoPackage Layer…", "ui.dialog", json!({"name": "gpkgAddLayer"}));
        menu_item(ui, app, "add_database", "Add Database Layer…", "ui.dialog", json!({"name": "addDatabase"}));
        menu_item(ui, app, "raster_layer", "Add Zarr Variable…", "ui.addZarr", Value::Null);
        menu_item(ui, app, "add_folder", "Add Folder…", "ui.addFolder", Value::Null);
        ui.separator();
        crate::qgismore::add_layer(app, ui);
    });
    menu_item(ui, app, "cambodia", "Add Cambodia Data…", "ui.dialog", json!({"name": "cambodia"}));
    ui.separator();
    menu_item(ui, app, "table", "Open Attribute Table", "table.open", Value::Null);
    let editing = app.session.map().editing.settings.enabled;
    check_item(ui, app, editing, "Toggle Editing", "edit.enable", Value::Null);
    menu_item(ui, app, "export_layer", "Save As…", "ui.exportLayer", Value::Null);
    menu_item(ui, app, "filter", "Filter…", "ui.layerFilter", Value::Null);
    menu_item(ui, app, "delete", "Remove Layer", "layer.remove", Value::Null);
    ui.separator();
    menu_item(ui, app, "calculate", "Field Calculator…", "ui.dialog", json!({"name": "calculateField"}));
    menu_item(ui, app, "field", "Add Field…", "ui.dialog", json!({"name": "addField"}));
    menu_item(ui, app, "symbology", "Layer Styling (Symbology)", "ui.pane.symbology", Value::Null);
    menu_item(ui, app, "label", "Labeling", "ui.pane.labeling", Value::Null);
    menu_item(ui, app, "layer_properties", "Layer Properties (Details)", "ui.pane.details", Value::Null);
    menu_item(ui, app, "zoom_layer", "Zoom to Layer", "layer.zoomTo", Value::Null);
    ui.separator();
    crate::qgismore::layer(app, ui);
}

fn settings_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(250.0);
    submenu_row(ui, "pane", tl!("Interface"), |ui| {
        let q = app.ui.qgis_layout;
        check_item(ui, app, q, "QGIS Layout (menus and toolbars)", "ui.interface", json!({"style": "qgis"}));
        check_item(ui, app, !q, "Ribbon Layout", "ui.interface", json!({"style": "ribbon"}));
        crate::qgismore::interface(app, ui);
    });
    crate::qgismore::settings(app, ui);
    submenu_row(ui, "globe_lang", tl!("Language"), |ui| {
        let current = app.chosen_lang().code();
        for (code, name) in [("en", "English"), ("km", "ខ្មែរ (Khmer)")] {
            let resp = menu_row(ui, if current == code { "single" } else { "" }, name, "", true);
            if resp.clicked() {
                let _ = app.run_by_user("ui.language", json!({"code": code}));
                ui.close();
            }
        }
        ui.separator();
        menu_item(ui, app, "globe_lang", "Other Languages…", "ui.qgisOptions", Value::Null);
    });
    submenu_row(ui, "dark", tl!("Theme"), |ui| {
        let dark = Tokens::get(ui.ctx()).dark;
        check_item(ui, app, !dark, "Light", "ui.theme", json!({"dark": false}));
        check_item(ui, app, dark, "Dark", "ui.theme", json!({"dark": true}));
    });
    let suppress = app.ui.qgis.form.suppress;
    if menu_row(ui, if suppress { "single" } else { "" }, tl!("Suppress Attribute Form After Feature Creation"), "", true)
        .on_hover_text(tl!("Off: drawing a feature opens a form to type its attributes (the class of a training area…)"))
        .clicked()
    {
        crate::featureform::set_suppress(app, !suppress);
        ui.close();
    }
    submenu_row(ui, "map", tl!("Start-up"), |ui| startup_menu(app, ui));
    let ask = app.ui.confirm_remove_layer;
    check_item(ui, app, ask, "Ask Before Removing Layers", "ui.confirmRemoveLayer", json!({"ask": !ask}));
    menu_item(ui, app, "command", "Keyboard Shortcuts…", "ui.customizeShortcuts", Value::Null);
    ui.separator();
    menu_item(ui, app, "settings", "Options…", "ui.qgisOptions", Value::Null);
}

/// Settings › Start-up: what KHGIS opens with, its basemap and where its map opens (`ui.startup`).
fn startup_menu(app: &mut RustGisApp, ui: &mut Ui) {
    use crate::StartWith;
    use rustgis_engine::render::rustgis_tiles::khgis_styles;
    ui.set_min_width(260.0);
    let run = |app: &mut RustGisApp, p: Value| {
        if let Err(e) = app.run_by_user("ui.startup", p) {
            app.session.notify(e, true);
        }
    };
    // One click: the map as it is now.
    if menu_row(ui, "zoom_full", tl!("Use This Map's View and Basemap"), "", true)
        .on_hover_text(tl!("KHGIS opens on the view and the basemap the map shows now"))
        .clicked()
    {
        run(app, json!({"extent": "view", "basemap": "view"}));
        ui.close();
    }
    if menu_row(ui, "refresh", tl!("Reset to KHGIS Defaults"), "", true)
        .on_hover_text(tl!("Cambodia, Google Satellite, on Cambodia's view"))
        .clicked()
    {
        run(app, json!({"project": "sample", "extent": crate::CAMBODIA_VIEW, "basemap": "default"}));
        ui.close();
    }
    ui.separator();
    let with = app.ui.start_with.clone();
    submenu_row(ui, "map", tl!("Start With"), |ui| {
        for (w, name) in [(StartWith::Sample, "Cambodia"), (StartWith::Blank, "Blank Map")] {
            if menu_row(ui, if with == w { "single" } else { "" }, tl!(name), "", true).clicked() {
                run(app, json!({"project": w.json()}));
                ui.close();
            }
        }
        if app.opens_files()
            && (app.ui.last_project.is_some() || with == StartWith::Last)
            && menu_row(ui, if with == StartWith::Last { "single" } else { "" }, tl!("Last Project"), "", true).clicked()
        {
            run(app, json!({"project": "last"}));
            ui.close();
        }
    });
    let basemap = app.ui.start_basemap.clone();
    let style_now = basemap.as_ref().and_then(|b| b.get("style")).and_then(Value::as_str).and_then(khgis_styles::parse);
    submenu_row(ui, "basemap", tl!("Basemap"), |ui| {
        let relief = basemap.as_ref().and_then(|b| b.get("tiles")).and_then(|t| t.get("id")).and_then(Value::as_str)
            == Some(rustgis_engine::sample::DEFAULT_BASEMAP_ID);
        if menu_row(ui, if relief { "single" } else { "" }, tl!("Google Satellite (default)"), "", true).clicked() {
            run(app, json!({"basemap": "default"}));
            ui.close();
        }
        ui.separator();
        for (id, name, lights, _) in khgis_styles::listed() {
            // A style with lights opens in the light chosen for it, else Day.
            let on = style_now.is_some_and(|s| s.0 == id);
            let shown =
                if on { basemap.as_ref().and_then(|b| b.get("style")).and_then(Value::as_str).and_then(khgis_styles::name) } else { None };
            let label = shown.unwrap_or_else(|| tl!(name).to_string());
            if menu_row(ui, if on { "single" } else { "" }, &label, "", true).clicked() {
                run(
                    app,
                    json!({"basemap": {"style": id, "light": if lights { Some(style_now.and_then(|s| s.1).unwrap_or("day")) } else { None }}}),
                );
                ui.close();
            }
        }
        ui.separator();
        for b in rustgis_engine::map::Basemap::ALL {
            let on = basemap.as_ref().and_then(|v| v.get("drawn")).and_then(Value::as_str) == Some(b.code());
            if menu_row(ui, if on { "single" } else { "" }, tl!(b.label()), "", true).clicked() {
                run(app, json!({"basemap": b.code()}));
                ui.close();
            }
        }
        ui.separator();
        if menu_row(ui, "", tl!("Use the Map's Basemap Now"), "", true).clicked() {
            run(app, json!({"basemap": "view"}));
            ui.close();
        }
        if menu_row(ui, if basemap.is_none() { "single" } else { "" }, tl!("The Project's Own"), "", true).clicked() {
            run(app, json!({"basemap": null}));
            ui.close();
        }
    });
    let extent = app.ui.start_extent;
    submenu_row(ui, "zoom_full", tl!("Extent"), |ui| {
        let cambodia = extent == Some(crate::CAMBODIA_VIEW);
        if menu_row(ui, if cambodia { "single" } else { "" }, tl!("Cambodia"), "", true).clicked() {
            run(app, json!({"extent": crate::CAMBODIA_VIEW}));
            ui.close();
        }
        if menu_row(ui, if extent.is_none() { "single" } else { "" }, tl!("Full Extent"), "", true).clicked() {
            run(app, json!({"extent": null}));
            ui.close();
        }
        if menu_row(ui, if extent.is_some() && !cambodia { "single" } else { "" }, tl!("Use Current View"), "", true).clicked() {
            run(app, json!({"extent": "view"}));
            ui.close();
        }
    });
}

fn plugins_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(260.0);
    menu_item(ui, app, "plugin", "Manage and Install Plugins…", "ui.plugins", json!({"open": true}));
    menu_item(ui, app, "plugin_add", "Install Plugin From File…", "ui.installPlugin", Value::Null);
    menu_item(ui, app, "extension", "Extensions…", "ui.extensions", json!({"open": true}));
    ui.separator();
    menu_item(ui, app, "geoprocessing", "QGIS Plugins & Tools…", "ui.qgisBridge", Value::Null);
    menu_item(ui, app, "python", "Python Console (Scripts)", "ui.pane.script", Value::Null);
    // Each enabled plugin: its panel, commands and tools.
    let lang = app.lang().code();
    let plugins: Vec<_> = rustgis_engine::plugins::list()
        .into_iter()
        .filter(|p| p.enabled && (p.manifest.panel.is_some() || !p.manifest.commands.is_empty() || !p.manifest.tools.is_empty()))
        .collect();
    if !plugins.is_empty() {
        ui.separator();
    }
    for p in plugins {
        let m = p.manifest.clone();
        let name = m.translate(lang, &m.name).to_string();
        submenu_row(ui, "plugin", &name, |ui| {
            if let Some(d) = &m.panel {
                menu_item(ui, app, "pane_right", m.translate(lang, &d.title), "ui.pane.plugin", json!({"id": m.id}));
            }
            for c in &m.commands {
                let icon = if icons::ALL.contains(&c.icon.as_str()) { c.icon.as_str() } else { "plugin" };
                let id = rustgis_engine::plugins::command_id(&m.id, &c.id);
                menu_item(ui, app, icon, &m.translate(lang, &c.label).replace('\n', " "), &id, Value::Null);
            }
            for tool in &m.tools {
                let id = rustgis_engine::plugins::command_id(&m.id, &tool.id);
                menu_item(ui, app, "toolbox", m.translate(lang, &tool.name), "ui.gp.open", json!({"tool": id}));
            }
        });
    }
}

/// Whether a tool works on rasters (its menu is Raster) rather than vectors (Vector).
fn is_raster_tool(t: &ToolSpec) -> bool {
    t.params.iter().any(|p| matches!(p.kind, ParamKind::RasterLayer | ParamKind::RasterLayers))
        || t.toolbox.contains("Raster")
        || t.toolbox.contains("GDAL")
}

/// The Vector or Raster menu: KHGIS's tools, then QGIS's (when QGIS is connected), as submenus
/// by toolbox, as QGIS groups its Vector and Raster menus.
fn tools_menu(app: &mut RustGisApp, ui: &mut Ui, raster: bool) {
    ui.set_min_width(240.0);
    let (mut own, mut qgis): (BTreeMap<String, Vec<&'static ToolSpec>>, BTreeMap<String, Vec<&'static ToolSpec>>) = Default::default();
    for t in rustgis_engine::analysis::tools() {
        if is_raster_tool(t) != raster || t.toolbox.starts_with("Test") {
            continue;
        }
        if let Some(rest) = t.toolbox.strip_prefix("QGIS › ") {
            qgis.entry(rest.to_string()).or_default().push(t);
        } else if t.toolbox.starts_with("GeoLibre") {
            continue;
        } else {
            own.entry(t.toolbox.to_string()).or_default().push(t);
        }
    }
    if own.is_empty() && qgis.is_empty() {
        ui.label(egui::RichText::new(tl!("No tools")).weak());
    }
    if raster {
        menu_item(ui, app, "satellite", "LEE RS Lab…", "ui.pane.rslab", Value::Null);
        menu_item(ui, app, "console", "Console (Results and Charts)", "ui.pane.console", Value::Null);
        menu_item(ui, app, "gee_lulc", "GEE LULC Toolkit (Google Earth Engine)…", "ui.pane.geeLulc", Value::Null);
        menu_item(ui, app, "gee_code", "Earth Engine Code (JavaScript)…", "ui.pane.geeCode", Value::Null);
        crate::qgismore::raster(app, ui);
    } else {
        menu_item(ui, app, "site_planner", "Build Streets from Lines…", "ui.lifelike", json!({}));
        menu_item(ui, app, "site_planner", "Site Planner: Land Lots and Car Parks…", "ui.pane.sitePlanner", Value::Null);
        crate::qgismore::geometry_tools(app, ui);
        ui.separator();
    }
    tree(app, ui, &own);
    if !qgis.is_empty() {
        ui.separator();
        submenu_row(ui, "toolbox", tl!("QGIS Processing"), |ui| tree(app, ui, &qgis));
    } else if !raster {
        ui.separator();
        menu_item(ui, app, "geoprocessing", "Connect QGIS for its Algorithms…", "ui.qgisBridge", Value::Null);
    }
    ui.separator();
    menu_item(ui, app, "toolbox", "Processing Toolbox", "ui.pane.geoprocessing", Value::Null);
}

/// Tools grouped by `A › B` toolbox paths, as nested submenus.
fn tree(app: &mut RustGisApp, ui: &mut Ui, groups: &BTreeMap<String, Vec<&'static ToolSpec>>) {
    let mut top: BTreeMap<&str, Vec<(&str, &Vec<&'static ToolSpec>)>> = BTreeMap::new();
    for (path, tools) in groups {
        let (a, b) = path.split_once(" › ").unwrap_or((path.as_str(), ""));
        top.entry(a).or_default().push((b, tools));
    }
    for (a, subs) in top {
        submenu_row(ui, "toolbox", tl!(a), |ui| {
            for (b, tools) in subs {
                let mut items = |ui: &mut Ui| {
                    egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                        for t in tools.iter() {
                            menu_item(ui, app, "tools", t.name, "ui.gp.open", json!({"tool": t.id}));
                        }
                    });
                };
                if b.is_empty() {
                    items(ui);
                } else {
                    submenu_row(ui, "toolbox", tl!(b), items);
                }
            }
        });
    }
}

fn web_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(240.0);
    menu_item(ui, app, "basemap", "Basemaps and XYZ Tiles…", "ui.dialog", json!({"name": "addTiles"}));
    menu_item(ui, app, "web_map", "WMS/WMTS, WFS and ArcGIS Services…", "ui.addService", Value::Null);
    menu_item(ui, app, "search", "Search Open Data…", "ui.searchOpenData", Value::Null);
    submenu_row(ui, "planet", tl!("Satellite Imagery (STAC)"), |ui| {
        menu_item(ui, app, "planet", "Sentinel-2 Explorer…", "ui.stac.sentinel2", Value::Null);
        menu_item(ui, app, "planet", "Planet Open Data…", "ui.stac.planet", Value::Null);
        menu_item(ui, app, "planet", "Portolan…", "ui.stac.portolan", Value::Null);
        menu_item(ui, app, "planet", "Vantor…", "ui.stac.vantor", Value::Null);
    });
    menu_item(ui, app, "osm", "OpenStreetMap…", "ui.dialog", json!({"name": "osm"}));
    menu_item(ui, app, "boundaries", "Administrative Boundaries…", "ui.dialog", json!({"name": "boundaries"}));
    menu_item(ui, app, "directions", "Directions", "ui.pane.directions", Value::Null);
    submenu_row(ui, "web_data", tl!("Open Data Portals"), |ui| crate::ribbon::web_data_menu(ui, app));
    menu_item(ui, app, "share", "Share…", "ui.share", Value::Null);
}

fn processing_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(240.0);
    menu_item(ui, app, "toolbox", "Toolbox", "ui.pane.geoprocessing", Value::Null);
    menu_item(ui, app, "modelbuilder", "Graphical Modeler…", "ui.modelBuilder", Value::Null);
    menu_item(ui, app, "history", "History…", "ui.pane.history", Value::Null);
    crate::qgismore::processing(app, ui);
    menu_item(ui, app, "python", "Scripts", "ui.pane.script", Value::Null);
    menu_item(ui, app, "run", "Tasks", "ui.pane.tasks", Value::Null);
    ui.separator();
    menu_item(ui, app, "geoprocessing", "QGIS Plugins & Tools…", "ui.qgisBridge", Value::Null);
}

fn cambodia_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(260.0);
    menu_item(ui, app, "cambodia", "Load a Province or District…", "ui.dialog", json!({"name": "cambodia"}));
    menu_item(ui, app, "new_layout", "A4 Map Layout (Khmer or English)", "khgis.autoLayout", json!({"lang": lang()}));
    menu_item(ui, app, "satellite", "LEE RS Lab (Satellite Imagery)", "ui.pane.rslab", Value::Null);
    menu_item(ui, app, "gee_lulc", "GEE LULC Toolkit (Google Earth Engine)", "ui.pane.geeLulc", Value::Null);
    menu_item(ui, app, "gee_code", "Earth Engine Code (JavaScript)", "ui.pane.geeCode", Value::Null);
    menu_item(ui, app, "site_planner", "Site Planner: Land Lots and Car Parks", "ui.pane.sitePlanner", Value::Null);
    menu_item(ui, app, "landscape_3d", "Open in Cambodia 3D", "ui.cambodia3d", json!({}));
    submenu_row(ui, "table", tl!("Built-in Data"), |ui| {
        menu_item(ui, app, "graduated", "Census 2008: Provinces", "khgis.census", json!({"level": "province", "lang": lang()}));
        menu_item(ui, app, "graduated", "Census 2008: Districts", "khgis.census", json!({"level": "district", "lang": lang()}));
        menu_item(ui, app, "graduated", "Census 2008: Communes", "khgis.census", json!({"level": "commune", "lang": lang()}));
        menu_item(ui, app, "proportional", "Census 2008: Villages", "khgis.census", json!({"level": "village", "lang": lang()}));
        ui.separator();
        menu_item(ui, app, "unique", "Protected Areas (2018)", "khgis.protectedAreas", json!({"lang": lang()}));
        menu_item(ui, app, "relief", "Geology of Cambodia (2006)", "khgis.geology", json!({"lang": lang()}));
    });
    ui.separator();
    submenu_row(ui, "symbology", tl!("Topographic Map Style"), |ui| {
        menu_item(ui, app, "symbology", "Swiss Colours", "map.topoStyle", json!({"palette": "swiss", "lang": lang()}));
        menu_item(ui, app, "symbology", "USGS-like Colours", "map.topoStyle", json!({"palette": "usgs", "lang": lang()}));
        menu_item(ui, app, "symbology", "Monochrome Print", "map.topoStyle", json!({"palette": "mono", "lang": lang()}));
    });
    submenu_row(ui, "symbology", tl!("Geo-Intelligence Style (Dark, Glowing)"), |ui| geoint_menu(ui, app));
    submenu_row(ui, "graticule", tl!("Topographic Sheet Index"), |ui| {
        menu_item(ui, app, "graticule", "1:250 000 (JOG)", "khgis.sheetIndex", json!({"series": "250k", "lang": lang()}));
        menu_item(ui, app, "graticule", "1:100 000", "khgis.sheetIndex", json!({"series": "100k", "lang": lang()}));
        menu_item(ui, app, "graticule", "1:50 000", "khgis.sheetIndex", json!({"series": "50k", "lang": lang()}));
    });
    submenu_row(ui, "relief", tl!("Geology Poster"), |ui| {
        for (style, label) in [
            ("california", "California 1977 (white sheet)"),
            ("british", "British 1969 (grey sheet, degree ticks)"),
            ("vintage", "Vintage Atlas (cream paper, sepia)"),
            ("chersky", "Chersky 2025 (smooth relief, rock symbols)"),
            ("usgs", "USGS Quad 3D (low sun, long shadows)"),
        ] {
            menu_item(ui, app, "relief", label, "khgis.geologyPoster", json!({"style": style, "lang": lang()}));
        }
        ui.separator();
        menu_item(
            ui,
            app,
            "relief",
            "Province Atlas (a page a province)",
            "khgis.geologyPoster",
            json!({"style": "california", "atlas": true, "lang": lang()}),
        );
        menu_item(ui, app, "relief", "Add Geology of Cambodia (2006)", "khgis.geology", json!({"lang": lang()}));
    });
    submenu_row(ui, "proportional", tl!("Bomb–Soil Dot Map"), |ui| {
        menu_item(ui, app, "proportional", "Download Data and Build the Map", "ui.bombSoil", json!({"lang": lang()}));
        menu_item(ui, app, "proportional", "Build From the Loaded Layers", "khgis.bombSoil", json!({"lang": lang()}));
        ui.separator();
        menu_item(ui, app, "run", "Play the Bombing, Month by Month", "ui.bombSoilPlay", json!({}));
        menu_item(ui, app, "time_pause", "Stop Playing (the Finished Map)", "ui.bombSoilPlay", json!({"stop": true}));
    });
    submenu_row(ui, "new_layout", tl!("Map Layout in a Classic Sheet Style"), |ui| {
        for (style, label) in [
            ("california", "California 1977 (white sheet)"),
            ("british", "British 1969 (grey sheet, degree ticks)"),
            ("vintage", "Vintage Atlas (cream paper, sepia)"),
            ("chersky", "Chersky 2025 (grey-cream paper, crosses)"),
            ("usgs", "USGS Quad 3D (pale sheet, floating map)"),
        ] {
            menu_item(ui, app, "new_layout", label, "khgis.autoLayout", json!({"preset": style, "lang": lang()}));
        }
    });
    // The layer chosen in the Layers panel, see-through outside the country.
    if app.session.active_layer.is_some() {
        menu_item(ui, app, "cambodia", "Show the Selected Layer Only Inside Cambodia", "khgis.insideCambodia", json!({"lang": lang()}));
    }
    // Contours of the raster chosen in the Layers panel.
    let raster = app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| l.is_raster()).map(|l| l.name.clone());
    if let Some(dem) = raster {
        menu_item(ui, app, "relief", "Contours From the Selected Raster", "raster.contours", json!({"layer": dem.clone()}));
        menu_item(ui, app, "relief", "Landscape Sketch…", "ui.mapCrafts", json!({"tab": "landscape"}));
        menu_item(ui, app, "relief", "Spot Heights From the Selected Raster", "raster.spotHeights", json!({"layer": dem.clone()}));
        menu_item(ui, app, "relief", "Detect Roads in the Selected Image", "raster.detectRoads", json!({"layer": dem}));
    }
    ui.separator();
    for (id, label) in [
        ("floodExposure", "Villages Exposed to Floods"),
        ("schoolAccess", "Villages Far From a School"),
        ("healthAccess", "Villages Far From Health Care"),
        ("districtSchools", "Schools per District"),
    ] {
        menu_item(ui, app, "run", label, "khgis.recipe", json!({"id": id, "distance": 3, "lang": lang()}));
    }
}

fn help_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(220.0);
    menu_item(ui, app, "help", "User Guide", "ui.learn", Value::Null);
    menu_item(ui, app, "command", "Keyboard Shortcuts", "ui.shortcuts", Value::Null);
    menu_item(ui, app, "message_log", "Log Messages", "ui.pane.diagnosticLog", Value::Null);
    crate::qgismore::help(app, ui);
    #[cfg(not(target_arch = "wasm32"))]
    menu_item(ui, app, "check_updates", "Check for Updates…", "ui.checkUpdate", Value::Null);
    ui.separator();
    menu_item(ui, app, "about", "About KHGIS", "ui.about", Value::Null);
}

pub(crate) fn lang() -> &'static str {
    if crate::i18n::current().code() == "km" { "km" } else { "en" }
}

/// A toolbar button: the icon, checked or disabled as the command is, its name on hover.
fn button(ui: &mut Ui, app: &mut RustGisApp, icon: &str, tip: &str, id: &str, params: Value, checked: bool) {
    button_when(ui, app, icon, tip, id, params, checked, true);
}

/// [`button`], greyed out unless `allowed` too.
#[expect(clippy::too_many_arguments, reason = "each argument is a separate setting of the one call")]
fn button_when(ui: &mut Ui, app: &mut RustGisApp, icon: &str, tip: &str, id: &str, params: Value, checked: bool, allowed: bool) {
    let t = Tokens::get(ui.ctx());
    let on = allowed && enabled(app, id);
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let tip = tl!(tip).to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &tip));
    if checked {
        ui.painter().rect_filled(r, CornerRadius::same(4), t.checked);
        ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if on && resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(4), if resp.is_pointer_button_down_on() { t.pressed } else { t.hover });
    }
    icons::paint(ui.painter(), r.shrink(4.0), icon, if on { t.icon } else { t.text_disabled }, t.accent);
    let shortcut = crate::keymap::shortcut_text(ui.ctx(), app, id, &params);
    let hover = if shortcut.is_empty() { tip } else { format!("{tip} ({shortcut})") };
    if resp.on_hover_text(hover).clicked() && on {
        if id == "tool.set" {
            app.map.cancel_sketch();
        }
        let _ = app.run_by_user(id, params);
    }
}

fn tool_button(ui: &mut Ui, app: &mut RustGisApp, icon: &str, tip: &str, tool: Tool) {
    let on = app.session.tool == tool;
    // Digitizing tools wait for Toggle Editing, as in QGIS.
    let allowed = !tool.edits() || app.session.map().editing.settings.enabled;
    button_when(ui, app, icon, tip, "tool.set", json!({"tool": tool.code()}), on, allowed);
}

/// A project just opened (or the first at start) opens with editing off, as QGIS's layers do:
/// Toggle Editing turns it on. Not a change to the project, so it isn't marked as one.
fn editing_off_at_open(app: &mut RustGisApp) {
    if app.ui.qgis.editing_off_for == Some(app.session.opened) {
        return;
    }
    app.ui.qgis.editing_off_for = Some(app.session.opened);
    for m in &mut app.session.project.maps {
        m.editing.settings.enabled = false;
    }
    if app.session.tool.edits() {
        app.session.tool = Tool::default();
    }
}

/// A toolbar's buttons.
fn contents(ui: &mut Ui, app: &mut RustGisApp, id: &str) {
    match id {
        "project" => {
            button(ui, app, "new", "New Project", "project.new", Value::Null, false);
            button(ui, app, "open", "Open Project", "ui.open", Value::Null, false);
            button(ui, app, "save", "Save Project", "ui.save", Value::Null, false);
            button(ui, app, "save_as", "Save Project As…", "ui.saveAs", Value::Null, false);
            button(ui, app, "new_layout", "New Print Layout", "layout.new", json!({"template": "blank"}), false);
            button(ui, app, "export_pdf", "Export Map to PDF", "ui.printMap", Value::Null, false);
        }
        "navigation" => {
            tool_button(ui, app, "pan", "Pan Map", Tool::Explore);
            tool_button(ui, app, "identify", "Identify Features", Tool::Identify);
            tool_button(ui, app, "zoom_box", "Zoom In (drag a box)", Tool::ZoomIn);
            button(ui, app, "zoom_in", "Zoom In", "map.zoomIn", Value::Null, false);
            button(ui, app, "zoom_out", "Zoom Out", "map.zoomOut", Value::Null, false);
            button(ui, app, "zoom_full", "Zoom Full", "map.zoomFull", Value::Null, false);
            button(ui, app, "zoom_sel", "Zoom to Selection", "select.zoomTo", Value::Null, false);
            button(ui, app, "zoom_layer", "Zoom to Layer", "layer.zoomTo", Value::Null, false);
            button(ui, app, "prev_extent", "Zoom Last", "map.prevExtent", Value::Null, false);
            button(ui, app, "next_extent", "Zoom Next", "map.nextExtent", Value::Null, false);
            // The globe (a global scene) and the local scene, each back to the flat map when on.
            let projection = app.session.map().projection.clone();
            let (globe, local) = (projection.is_globe(), projection.code().starts_with("local:"));
            let to = |on: bool, mode: &str| {
                if on { ("map.projection", json!({"type": "mercator"})) } else { ("map.viewMode", json!({"mode": mode})) }
            };
            let (id, params) = to(globe, "global");
            button(ui, app, "globe_view", "Globe: Global Scene (again for the flat map)", id, params, globe);
            let (id, params) = to(local, "local");
            button(ui, app, "local_scene", "Local Scene: flat, centred on the view (again for the flat map)", id, params, local);
            button(ui, app, "bookmark_new", "New Spatial Bookmark…", "ui.dialog", json!({"name": "bookmark"}), false);
            let b = app.ui.right == Some(RightPane::Bookmarks);
            button(ui, app, "bookmark", "Show Spatial Bookmarks", "ui.pane.bookmarks", Value::Null, b);
        }
        "attributes" => {
            tool_button(ui, app, "select", "Select Features by Area or Single Click", Tool::Select);
            tool_button(ui, app, "select_loc", "Select Features by Polygon", Tool::SelectPolygon);
            button(ui, app, "clear_sel", "Deselect Features from All Layers", "select.clear", Value::Null, false);
            button(ui, app, "table", "Open Attribute Table", "table.open", Value::Null, false);
            button(ui, app, "calculate", "Open Field Calculator", "ui.dialog", json!({"name": "calculateField"}), false);
            tool_button(ui, app, "measure", "Measure Line", Tool::Measure);
            tool_button(ui, app, "measure_area", "Measure Area", Tool::MeasureArea);
            let s = app.ui.right == Some(RightPane::Symbology);
            button(ui, app, "symbology", "Layer Styling", "ui.pane.symbology", Value::Null, s);
            let l = app.ui.right == Some(RightPane::Labeling);
            button(ui, app, "label", "Labels", "ui.pane.labeling", Value::Null, l);
        }
        "digitizing" => {
            let editing = app.session.map().editing.settings.enabled;
            button(ui, app, "edit", "Toggle Editing", "edit.enable", Value::Null, editing);
            tool_button(ui, app, "point_tool", "Add Point Feature", Tool::CreatePoint);
            tool_button(ui, app, "line_tool", "Add Line Feature", Tool::CreateLine);
            tool_button(ui, app, "polygon_tool", "Add Polygon Feature", Tool::CreatePolygon);
            crate::digitize::toolbar(app, ui);
            crate::cadtools::toolbar(app, ui);
            tool_button(ui, app, "vertices", "Vertex Tool", Tool::EditVertices);
            let typed = if crate::coordwindow::selected(app).is_some() { "feature" } else { "point" };
            let on = app.coords.open;
            button(ui, app, "goto_xy", "Create or Edit by Coordinates", "ui.coordinates", json!({"kind": typed}), on);
            button(ui, app, "delete", "Delete Selected", "edit.delete", Value::Null, false);
            button(ui, app, "cut", "Cut Features", "ui.cut", Value::Null, false);
            button(ui, app, "copy", "Copy Features", "ui.copy", Value::Null, false);
            button(ui, app, "paste", "Paste Features", "edit.paste", Value::Null, false);
            button(ui, app, "undo", "Undo", "edit.undo", Value::Null, false);
            button(ui, app, "redo", "Redo", "edit.redo", Value::Null, false);
        }
        "data" => {
            let s = app.ui.left == Some(crate::LeftPane::Sources);
            button(ui, app, "data_source", "Open Data Source Manager", "ui.pane.sources", Value::Null, s);
            button(ui, app, "add_data", "Add Vector or Raster Layer", "ui.addData", Value::Null, false);
            button(ui, app, "add_delimited", "Add Delimited Text Layer", "ui.addDelimited", Value::Null, false);
            button(ui, app, "web_map", "Add WMS/WMTS, WFS or ArcGIS Layer", "ui.addService", Value::Null, false);
            button(ui, app, "basemap", "Add XYZ Tile Layer", "ui.dialog", json!({"name": "addTiles"}), false);
            button(ui, app, "cambodia", "Add Cambodia Data", "ui.dialog", json!({"name": "cambodia"}), false);
            let lab = app.ui.right == Some(RightPane::RsLab);
            button(ui, app, "satellite", "LEE RS Lab", "ui.pane.rslab", Value::Null, lab);
            let console = app.ui.right_open.contains(&RightPane::Console);
            button(ui, app, "console", "Console: results, charts and the temporal signature", "ui.pane.console", Value::Null, console);
            let motion = app.ws.motion.on;
            button(ui, app, "motion", "Motion Studio: a video of the map, as After Effects", "ui.motionStudio", Value::Null, motion);
            let charts = app.ui.right == Some(RightPane::Charts);
            button(ui, app, "chart_gallery", "Chart Gallery: charts of the layer's attributes", "ui.pane.charts", Value::Null, charts);
            let on = crate::doctabs::shows(app, crate::doctabs::Doc::Statistics);
            let tip = "Statistics: tests, models, clusters and hot spots of a layer or a sheet";
            button(ui, app, "stats", tip, "ui.statistics", Value::Null, on);
            let clouds = app.ui.right == Some(RightPane::PointClouds);
            button(
                ui,
                app,
                "point_cloud",
                "Point Cloud Studio: classify clouds and extract roads, curbs, manholes, buildings and trees",
                "ui.pane.pointClouds",
                Value::Null,
                clouds,
            );
            let gee = app.ui.right == Some(RightPane::GeeLulc);
            button(ui, app, "gee_lulc", "GEE LULC Toolkit (Google Earth Engine)", "ui.pane.geeLulc", Value::Null, gee);
            let code = app.ui.right == Some(RightPane::GeeCode);
            button(ui, app, "gee_code", "Earth Engine Code (JavaScript)", "ui.pane.geeCode", Value::Null, code);
            let models = app.ui.right == Some(RightPane::Models3d);
            button(ui, app, "models_3d", "3D Models: place trees, crops and Rupa 3D models", "ui.pane.models3d", Value::Null, models);
            button(ui, app, "landscape_3d", "Open in Cambodia 3D", "ui.cambodia3d", json!({}), false);
            let exploring = app.ws.explode.open;
            button(
                ui,
                app,
                "explode_layers",
                "Layer Explorer: the map's layers stacked apart, to turn, tilt and spread",
                "ui.layerExplorer",
                Value::Null,
                exploring,
            );
        }
        "plugins" => {
            let tb = app.ui.right == Some(RightPane::Geoprocessing);
            button(ui, app, "toolbox", "Processing Toolbox", "ui.pane.geoprocessing", Value::Null, tb);
            button(ui, app, "modelbuilder", "Graphical Modeler", "ui.modelBuilder", Value::Null, app.mb.shown());
            let py = app.ui.right == Some(RightPane::Script);
            button(ui, app, "python", "Python Console (Scripts)", "ui.pane.script", Value::Null, py);
            button(ui, app, "plugin", "Manage and Install Plugins", "ui.plugins", json!({"open": true}), false);
            let q = app.ui.qgis.bridge.open;
            button(ui, app, "geoprocessing", "QGIS Plugins & Tools", "ui.qgisBridge", Value::Null, q);
            let ai = app.ui.right == Some(RightPane::Assistant);
            button(ui, app, "assistant", "AI Assistant", "ui.pane.assistant", Value::Null, ai);
        }
        _ => {}
    }
}

/// The toolbars' rows, as the user arranged them: every toolbar once, in rows (none empty).
fn arranged(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<Vec<String>> = Vec::new();
    for row in rows {
        let mut r: Vec<String> = Vec::new();
        for id in row {
            if TOOLBARS.iter().any(|(t, _)| t == id) && !seen.contains(id) {
                seen.push(id.clone());
                r.push(id.clone());
            }
        }
        if !r.is_empty() {
            out.push(r);
        }
    }
    let missing: Vec<String> = TOOLBARS.iter().filter(|(t, _)| !seen.iter().any(|x| x == t)).map(|(t, _)| t.to_string()).collect();
    if !missing.is_empty() {
        match out.last_mut() {
            Some(last) => last.extend(missing),
            None => out.push(missing),
        }
    }
    out
}

/// The rows as a preference: toolbars by `,`, rows by `;`.
fn rows_pref(rows: &[Vec<String>]) -> String {
    rows.iter().map(|r| r.join(",")).collect::<Vec<_>>().join(";")
}

fn rows_from_pref(text: &str) -> Vec<Vec<String>> {
    let rows: Vec<Vec<String>> =
        text.split(';').map(|r| r.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).collect();
    arranged(&rows)
}

/// Moves a toolbar: into row `row` before its `at`-th toolbar (both counted with the toolbar
/// still where it was), or into a row of its own put at `row` when `own_row`.
fn move_toolbar(rows: &mut Vec<Vec<String>>, id: &str, row: usize, at: usize, own_row: bool) {
    let (mut row, mut at) = (row, at);
    if let Some((r, i)) = rows.iter().enumerate().find_map(|(r, v)| v.iter().position(|x| x == id).map(|i| (r, i))) {
        if !own_row && r == row && i < at {
            at -= 1;
        }
        if let Some(v) = rows.get_mut(r) {
            v.remove(i);
        }
        if rows.get(r).is_some_and(Vec::is_empty) {
            rows.remove(r);
            if r < row {
                row -= 1;
            } else if r == row && !own_row {
                // Its own row, now gone: back where it was, a row of its own again.
                rows.insert(r.min(rows.len()), vec![id.to_string()]);
                return;
            }
        }
    }
    if own_row || row >= rows.len() {
        rows.insert(row.min(rows.len()), vec![id.to_string()]);
    } else if let Some(v) = rows.get_mut(row) {
        v.insert(at.min(v.len()), id.to_string());
    }
}

/// The toolbars' menu (right-click on them): each one shown or hidden, and their places reset.
fn toolbars_menu(app: &mut RustGisApp, ui: &mut Ui) {
    for (id, name) in TOOLBARS {
        let mut on = !app.ui.qgis.hidden.iter().any(|h| h == id);
        if ui.checkbox(&mut on, tl!(*name)).clicked() {
            let _ = toggle_toolbar(app, &json!({"id": id}));
        }
    }
    ui.separator();
    if ui.button(tl!("Reset Toolbar Positions")).clicked() {
        app.ui.qgis.rows = arranged(&[]);
        save_pref(app, "qgis_toolbar_rows", "");
        ui.close();
    }
}

fn save_pref(app: &RustGisApp, key: &str, value: &str) {
    if let Some(s) = &app.services.save_pref {
        s(key, value);
    }
}

/// A toolbar's start: a grip, as QGIS draws one, to drag the toolbar by.
fn grip(ui: &mut Ui, id: &str, t: &Tokens) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(10.0, 24.0), Sense::click_and_drag());
    let colour = if resp.hovered() || resp.dragged() { t.accent } else { t.border_strong };
    for i in 0..4 {
        let y = r.min.y + 5.0 + i as f32 * 4.5;
        ui.painter().circle_filled(pos2(r.center().x - 1.5, y), 1.0, colour);
        ui.painter().circle_filled(pos2(r.center().x + 1.5, y), 1.0, colour);
    }
    let name = TOOLBARS.iter().find(|(x, _)| *x == id).map_or("", |(_, n)| n);
    let tip = crate::i18n::fmt("{name}: drag to move it", &[("name", tl!(name))]);
    resp.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text(tip)
}

/// One toolbar: its grip and buttons, wrapping onto more lines only when it's wider than the room
/// left. The toolbar's rect and its grip's answer.
fn toolbar(ui: &mut Ui, app: &mut RustGisApp, id: &str, room: f32) -> (Rect, egui::Response) {
    let t = Tokens::get(ui.ctx());
    let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
    let inner = ui.allocate_ui_with_layout(vec2(room.max(60.0), 24.0), layout, |ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
        let g = grip(ui, id, &t);
        contents(ui, app, id);
        ui.add_space(6.0);
        g
    });
    (inner.response.rect, inner.inner)
}

/// The toolbars, as QGIS has them: in rows, each moved by dragging its grip (onto another row,
/// between two toolbars, or above or below the others for a row of its own). A row too long for
/// the window goes on over more lines, so no button is hidden. Right-click shows or hides them.
fn toolbars(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    if TOOLBARS.iter().all(|(id, _)| app.ui.qgis.hidden.iter().any(|h| h == id)) {
        return;
    }
    if app.ui.qgis.rows.is_empty() {
        app.ui.qgis.rows = arranged(&[]);
    }
    egui::Panel::top("qgis_toolbars")
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin { left: 4, right: 4, top: 2, bottom: 2 }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            // Right-click between the toolbars: the toolbars' menu (the buttons answer their own).
            ui.interact(full, ui.scope_id().with("toolbars_bg"), Sense::click()).context_menu(|ui| toolbars_menu(app, ui));
            let room = ui.available_width();
            let rows = app.ui.qgis.rows.clone();
            // The lines drawn: (row, its toolbars and their rects).
            let mut lines: Vec<(usize, Vec<(String, Rect)>)> = Vec::new();
            let mut released = false;
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for (ri, row) in rows.iter().enumerate() {
                let shown: Vec<&String> = row.iter().filter(|id| !app.ui.qgis.hidden.contains(id)).collect();
                let mut k = 0;
                while k < shown.len() {
                    // As many as fit on this line (their widths as last drawn), at least one.
                    let mut used = 0.0;
                    let mut end = k;
                    while let Some(id) = shown.get(end) {
                        let w = app.ui.qgis.toolbar_widths.get(id.as_str()).copied().unwrap_or(200.0);
                        if end > k && used + w > room {
                            break;
                        }
                        used += w + 2.0;
                        end += 1;
                    }
                    let mut placed = Vec::new();
                    ui.horizontal(|ui| {
                        for id in shown.get(k..end).unwrap_or_default() {
                            let left = room - (ui.cursor().min.x - full.min.x);
                            let (r, g) = toolbar(ui, app, id, left);
                            // Its width on one line; wrapped (no room left on this line), as wide as the
                            // line, so the next frame starts it on a line of its own.
                            let w = if r.height() <= 30.0 { r.width() } else { room + 1.0 };
                            app.ui.qgis.toolbar_widths.insert(id.to_string(), w);
                            if g.drag_started() {
                                app.ui.qgis.dragging = Some(id.to_string());
                            }
                            released |= g.drag_stopped();
                            g.context_menu(|ui| toolbars_menu(app, ui));
                            placed.push((id.to_string(), r));
                        }
                    });
                    lines.push((ri, placed));
                    k = end;
                }
            }
            let bottom = ui.min_rect().max.y + 2.0;
            ui.painter().line_segment([pos2(full.min.x - 4.0, bottom), pos2(full.max.x + 4.0, bottom)], Stroke::new(1.0, t.border));
            let Some(dragged) = app.ui.qgis.dragging.clone() else { return };
            let Some(at) = ui.ctx().pointer_latest_pos() else { return };
            let target = drop_target(&lines, at);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("toolbar_drag")));
            // Where it goes: a bar between toolbars, or a line above or below the rows for a row of
            // its own; the toolbar's name follows the pointer.
            match &target {
                Drop::Between { x, line, .. } => {
                    let r = lines.get(*line).map_or(full, |l| line_rect(&l.1));
                    painter.line_segment([pos2(*x, r.min.y), pos2(*x, r.max.y)], Stroke::new(3.0, t.accent));
                }
                Drop::OwnRow { y, .. } => {
                    painter.line_segment([pos2(full.min.x, *y), pos2(full.max.x, *y)], Stroke::new(3.0, t.accent));
                }
            }
            let name = TOOLBARS.iter().find(|(x, _)| *x == dragged).map_or("", |(_, n)| n);
            let galley = painter.layout_no_wrap(tl!(name).to_string(), egui::FontId::proportional(12.0), t.text);
            let tag = Rect::from_min_size(at + vec2(12.0, 10.0), galley.size() + vec2(12.0, 6.0));
            painter.rect(tag, 4.0, t.pane, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            painter.galley(tag.min + vec2(6.0, 3.0), galley, t.text);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if released || !ui.ctx().input(|i| i.pointer.any_down()) {
                app.ui.qgis.dragging = None;
                // The lines as drawn become the rows (as QGIS keeps toolbars where they were put),
                // so a drop lands where it shows; hidden toolbars keep a place in the last row.
                let mut rows: Vec<Vec<String>> = lines.iter().map(|l| l.1.iter().map(|(id, _)| id.clone()).collect()).collect();
                let hidden: Vec<String> = app.ui.qgis.rows.iter().flatten().filter(|id| app.ui.qgis.hidden.contains(id)).cloned().collect();
                if let Some(last) = rows.last_mut() {
                    last.extend(hidden);
                }
                let mut rows = arranged(&rows);
                match target {
                    Drop::Between { row, at, .. } => move_toolbar(&mut rows, &dragged, row, at, false),
                    Drop::OwnRow { row, .. } => move_toolbar(&mut rows, &dragged, row, 0, true),
                }
                save_pref(app, "qgis_toolbar_rows", &rows_pref(&rows));
                app.ui.qgis.rows = rows;
            }
        });
}

/// Where a dragged toolbar would go, counted in the lines drawn.
enum Drop {
    /// Into `row`, before its `at`-th toolbar (the bar drawn at `x` on drawn line `line`).
    Between { row: usize, at: usize, x: f32, line: usize },
    /// A row of its own, put at `row` (the line drawn at `y`).
    OwnRow { row: usize, y: f32 },
}

fn line_rect(placed: &[(String, Rect)]) -> Rect {
    placed.iter().fold(Rect::NOTHING, |a, (_, r)| a.union(*r))
}

fn drop_target(lines: &[(usize, Vec<(String, Rect)>)], at: egui::Pos2) -> Drop {
    if let Some(f) = lines.first().map(|l| line_rect(&l.1))
        && at.y < f.min.y - 2.0
    {
        return Drop::OwnRow { row: 0, y: f.min.y };
    }
    if let Some(l) = lines.last().map(|l| line_rect(&l.1))
        && at.y > l.max.y + 3.0
    {
        return Drop::OwnRow { row: lines.len(), y: l.max.y + 2.0 };
    }
    // The drawn line under the pointer (or nearest it).
    let gap = |r: Rect| {
        if at.y < r.min.y {
            r.min.y - at.y
        } else if at.y > r.max.y {
            at.y - r.max.y
        } else {
            0.0
        }
    };
    let li = lines.iter().enumerate().min_by(|a, b| gap(line_rect(&a.1.1)).total_cmp(&gap(line_rect(&b.1.1)))).map_or(0, |(i, _)| i);
    let Some((_, placed)) = lines.get(li) else { return Drop::OwnRow { row: 0, y: at.y } };
    // Its place on the line (the line drawn is the row it goes in): after those left of the pointer.
    let k = placed.iter().filter(|(_, r)| r.center().x < at.x).count();
    let x = match placed.get(k) {
        Some((_, r)) => r.min.x - 1.0,
        None => placed.last().map_or(at.x, |(_, r)| r.max.x + 1.0),
    };
    Drop::Between { row: li, at: k, x, line: li }
}

/// The docks on both sides of the map (see `qgisdock`): the rects of the left and right areas.
pub fn docks(app: &mut RustGisApp, ui: &mut Ui, frame: egui::Frame, t: &Tokens) -> [Option<Rect>; 2] {
    editing_off_at_open(app);
    crate::qgisdock::show(app, ui, frame, t)
}

/// The Layer Styling panel, as QGIS has it: the layer at the top, a strip of pages down the
/// left (Symbology, Labels, Information) and the page beside it.
pub fn layer_styling(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    // The layer, picked from the map's layers.
    use rustgis_engine::data::GeometryType;
    let layers: Vec<(u32, String, &'static str)> = app
        .session
        .map()
        .layers
        .iter()
        .map(|l| {
            let icon = if l.is_raster() {
                "raster_layer"
            } else {
                match l.geometry_type() {
                    GeometryType::Point => "point_layer",
                    GeometryType::Polyline => "line_layer",
                    _ => "polygon_layer",
                }
            };
            (l.id, l.name.clone(), icon)
        })
        .collect();
    let active = app.session.active_layer.and_then(|id| layers.iter().find(|l| l.0 == id)).cloned();
    // KHGIS: a basemap or other tile layer is styled here too, as QGIS styles an XYZ layer.
    let tiles: Vec<String> = app.session.map().tiles.iter().map(|t| t.name.clone()).collect();
    let tile = if active.is_none() { app.session.selected_tile() } else { None };
    egui::Frame::NONE.inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 6 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            let icon = active.as_ref().map_or(if tile.is_some() { "basemap" } else { "contents" }, |l| l.2);
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            icons::paint(ui.painter(), r, icon, t.icon, t.accent);
            let shown = active
                .as_ref()
                .map(|l| l.1.clone())
                .or_else(|| tile.and_then(|i| tiles.get(i).cloned()))
                .unwrap_or_else(|| tl!("Pick a layer").to_string());
            let combo = egui::ComboBox::from_id_salt("qgis_styling_layer").width(ui.available_width() - 4.0).selected_text(shown).show_ui(
                ui,
                |ui| {
                    for (id, name, _) in &layers {
                        if ui.selectable_label(Some(*id) == active.as_ref().map(|l| l.0), name).clicked() {
                            let _ = app.run_by_user("layer.select", json!({"layer": name}));
                        }
                    }
                    if !tiles.is_empty() && !layers.is_empty() {
                        ui.separator();
                    }
                    for (i, name) in tiles.iter().enumerate() {
                        if ui.selectable_label(tile == Some(i), name).clicked() {
                            let _ = app.run_by_user("map.selectTiles", json!({"index": i}));
                        }
                    }
                },
            );
            let name = tl!("Layer").to_string();
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
        });
    });
    let sep_y = ui.cursor().min.y;
    ui.painter().line_segment([pos2(ui.max_rect().min.x, sep_y), pos2(ui.max_rect().max.x, sep_y)], Stroke::new(1.0, t.border));
    let all = ui.available_rect_before_wrap();
    if let Some(i) = tile {
        let mut page = ui.new_child(egui::UiBuilder::new().max_rect(all).layout(egui::Layout::top_down(egui::Align::Min)));
        page.set_clip_rect(all.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().id_salt("qgis_styling_tiles").auto_shrink([false, false]).show(&mut page, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| tile_styling(app, ui, i, t));
        });
        ui.advance_cursor_after_rect(all);
        return;
    }
    // The foot: Live update, and Apply when it's off.
    let foot = Rect::from_min_max(pos2(all.min.x, all.max.y - 36.0), all.max);
    let rest = Rect::from_min_max(all.min, pos2(all.max.x, foot.min.y));
    styling_foot(app, ui, foot, active.as_ref().map(|l| (l.0, l.2 == "raster_layer")), t);
    // The page strip.
    let strip = Rect::from_min_size(rest.min, vec2(36.0, rest.height()));
    ui.painter().rect_filled(strip, 0.0, t.pane_header);
    ui.painter().line_segment([strip.right_top(), strip.right_bottom()], Stroke::new(1.0, t.border));
    // The pages, as QGIS orders them (a raster has no labels or diagrams); `styling_page` keeps
    // the page's number: 0 Symbology, 1 Labels, 2 Information, 3 Diagrams.
    let raster = active.as_ref().is_some_and(|l| l.2 == "raster_layer");
    let pages: &[(u8, &str, &str)] = if raster {
        &[(0, "symbology", "Symbology"), (2, "about", "Information")]
    } else {
        &[(0, "symbology", "Symbology"), (1, "label", "Labels"), (3, "chart", "Diagrams"), (2, "about", "Information")]
    };
    if !pages.iter().any(|p| p.0 == app.ui.qgis.styling_page) {
        app.ui.qgis.styling_page = 0;
    }
    for (row, &(i, icon, tip)) in pages.iter().enumerate() {
        let r = Rect::from_min_size(pos2(strip.min.x + 3.0, strip.min.y + 4.0 + 34.0 * row as f32), vec2(30.0, 30.0));
        let resp = ui.interact(r, egui::Id::unique(("qgis_styling_page", i)), Sense::click());
        let on = app.ui.qgis.styling_page == i;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, tl!(tip)));
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(4), t.checked);
            ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(4), t.hover);
        }
        icons::paint(ui.painter(), r.shrink(5.0), icon, t.icon, t.accent);
        if resp.on_hover_text(tl!(tip)).clicked() {
            app.ui.qgis.styling_page = i;
        }
    }
    // The page.
    let body = Rect::from_min_max(pos2(strip.max.x + 1.0, rest.min.y), rest.max);
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
    page.set_clip_rect(body.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt(("qgis_styling_scroll", app.ui.qgis.styling_page)).auto_shrink([false, false]).show(
        &mut page,
        |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| match app.ui.qgis.styling_page {
                1 => crate::labelpane::show(app, ui, t),
                2 => crate::panes::details_in(app, ui, t),
                3 => crate::panes::diagrams_in(app, ui, t),
                _ => crate::panes::symbology_in(app, ui, t),
            });
        },
    );
    ui.advance_cursor_after_rect(all);
}

/// KHGIS: Layer Styling for a tile layer (a basemap, XYZ, WMS…), as QGIS's for an XYZ layer:
/// Layer Rendering (opacity, blending, resampling) and Color Rendering (brightness, contrast,
/// saturation, hue, greyscale, invert). Each change is `map.setTiles`, so it undoes.
fn tile_styling(app: &mut RustGisApp, ui: &mut Ui, i: usize, t: &Tokens) {
    use rustgis_engine::map::effects::Blend;
    let Some(tl) = app.session.map().tiles.get(i).cloned() else { return };
    let set = |app: &mut RustGisApp, p: Value| {
        let mut p = p;
        if let Some(o) = p.as_object_mut() {
            o.insert("index".into(), json!(i));
        }
        if let Err(e) = app.run_by_user("map.setTiles", p) {
            app.session.notify(e, true);
        }
    };
    let heading = |ui: &mut Ui, text: &str| {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(text).strong());
        ui.separator();
    };
    heading(ui, tl!("Layer Rendering"));
    egui::Grid::new("qgis_tile_rendering").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tl!("Opacity"));
        let mut o = tl.opacity * 100.0;
        let r = ui.add(egui::Slider::new(&mut o, 0.0..=100.0).suffix(" %").integer());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Opacity")));
        if r.changed() {
            set(app, json!({"opacity": o / 100.0}));
        }
        ui.end_row();
        ui.label(tl!("Blending mode"));
        egui::ComboBox::from_id_salt("qgis_tile_blend").selected_text(tl_raw!(tl.blend.label())).show_ui(ui, |ui| {
            for b in Blend::ALL {
                if ui.selectable_label(b == tl.blend, tl_raw!(b.label())).clicked() {
                    set(app, json!({"blend": b.code()}));
                }
            }
        });
        ui.end_row();
        if !matches!(tl.kind, rustgis_engine::map::TileKind::Vector | rustgis_engine::map::TileKind::Style) {
            ui.label(tl!("Resampling"));
            let nearest = tl.resampling == rustgis_engine::map::raster::Resampling::Nearest;
            egui::ComboBox::from_id_salt("qgis_tile_resampling")
                .selected_text(if nearest { tl!("Nearest neighbour") } else { tl!("Bilinear") })
                .show_ui(ui, |ui| {
                    if ui.selectable_label(nearest, tl!("Nearest neighbour")).clicked() {
                        set(app, json!({"resampling": "nearest"}));
                    }
                    if ui.selectable_label(!nearest, tl!("Bilinear")).clicked() {
                        set(app, json!({"resampling": "bilinear"}));
                    }
                });
            ui.end_row();
        }
    });
    heading(ui, tl!("Color Rendering"));
    let a = tl.adjust;
    egui::Grid::new("qgis_tile_color").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        for (key, name, value, range, scale) in [
            ("brightness", tl!("Brightness"), a.brightness, -100.0..=100.0, 100.0),
            ("contrast", tl!("Contrast"), a.contrast, -100.0..=100.0, 100.0),
            ("saturation", tl!("Saturation"), a.saturation, -100.0..=100.0, 100.0),
            ("hue", tl!("Hue"), a.hue, -180.0..=180.0, 1.0),
        ] {
            ui.label(name);
            let mut v = value * scale;
            let r = ui.add(egui::Slider::new(&mut v, range).integer());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, name));
            if r.changed() {
                let mut p = serde_json::Map::new();
                p.insert(key.into(), json!(v / scale));
                set(app, Value::Object(p));
            }
            ui.end_row();
        }
    });
    let mut grey = a.grayscale;
    if ui.checkbox(&mut grey, tl!("Grayscale")).changed() {
        set(app, json!({"grayscale": grey}));
    }
    let mut invert = a.invert;
    if ui.checkbox(&mut invert, tl!("Invert colors")).on_hover_text(tl!("A dark basemap from a light one")).changed() {
        set(app, json!({"invert": invert}));
    }
    ui.add_space(6.0);
    if ui.add_enabled(!a.is_none() || tl.opacity < 1.0 || tl.blend != Blend::Normal, egui::Button::new(tl!("Reset"))).clicked() {
        set(
            app,
            json!({"opacity": 1.0, "blend": "normal", "brightness": 0, "contrast": 0, "saturation": 0, "hue": 0, "grayscale": false, "invert": false}),
        );
    }
    if !tl.attribution.trim().is_empty() {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(&tl.attribution).small().color(t.text_dim));
    }
}

/// Layer Styling's foot, as QGIS's: undo and redo, the Live update switch, and Apply (pressed
/// while Live update is off).
fn styling_foot(app: &mut RustGisApp, ui: &mut Ui, foot: Rect, layer: Option<(u32, bool)>, t: &Tokens) {
    ui.painter().rect_filled(foot, 0.0, t.pane_header);
    ui.painter().line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, t.border));
    let mut bar = ui
        .new_child(egui::UiBuilder::new().max_rect(foot.shrink2(vec2(10.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    // Rasters always update live: holding their style back would copy their pixels.
    let raster = layer.is_some_and(|l| l.1);
    for (icon, cmd, tip, can) in [
        ("undo", "edit.undo", tl!("Undo"), app.session.undo_label().is_some()),
        ("redo", "edit.redo", tl!("Redo"), app.session.redo_label().is_some()),
    ] {
        let resp = bar.add_enabled_ui(can, |ui| crate::widgets::icon_button(ui, icon, tip)).inner;
        if resp.clicked() {
            let _ = app.run_by_user(cmd, Value::Null);
            app.map.invalidate();
        }
    }
    bar.add_space(6.0);
    // What the rest of the row needs: when the pane is too narrow for the switch's words
    // (Khmer's run long), the switch goes without them (they stay in its tip) and then Apply
    // narrows, so nothing overlaps.
    let font = egui::TextStyle::Body.resolve(bar.style());
    let width = |text: &str| bar.painter().layout_no_wrap(text.to_string(), font.clone(), t.text).size().x;
    let room = bar.available_width();
    let others = 24.0 + 6.0 + width(tl!("Style")) + 18.0 + 10.0;
    let words = others + width(tl!("Live update")) + 6.0 + 80.0 <= room;
    let apply_w = if words || others + 80.0 <= room { 80.0 } else { 64.0 };
    let mut live = app.ui.qgis.live || raster;
    let label = if words { tl!("Live update") } else { "" };
    let resp = bar
        .add_enabled(!raster, egui::Checkbox::new(&mut live, label))
        .on_hover_text(tl!("On: the map shows each change at once. Off: change the style, then press Apply."))
        .on_disabled_hover_text(tl!("A raster's style always shows at once"));
    if resp.changed() {
        app.ui.qgis.live = live;
        if live {
            // Everything changed so far shows now.
            app.ui.qgis.staged = None;
            app.map.invalidate();
        }
        if let Some(save) = &app.services.save_pref {
            save("qgis_style_live", if live { "on" } else { "off" });
        }
    }
    // Live update off: the layer as the map shows it is kept, to draw the map with until Apply.
    if !app.ui.qgis.live && !raster {
        match (layer, &app.ui.qgis.staged) {
            (Some((id, _)), Some((staged, _))) if *staged == id => {}
            (Some((id, _)), _) => {
                app.ui.qgis.staged = app.session.map().layer(id).map(|l| (id, Box::new(l.clone())));
            }
            (None, _) => app.ui.qgis.staged = None,
        }
    } else {
        app.ui.qgis.staged = None;
    }
    bar.add_space(6.0);
    style_menu(app, &mut bar, layer);
    bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |bar| {
        let held = !app.ui.qgis.live && !raster;
        if crate::widgets::primary_button(bar, tl!("Apply"), held, vec2(apply_w, 26.0))
            .on_disabled_hover_text(tl!("Live update shows each change at once"))
            .clicked()
            && held
        {
            app.ui.qgis.staged = None;
            app.map.invalidate();
        }
    });
}

/// Layer Styling's Style menu, as QGIS's: Copy Style and Paste Style (onto a layer of the same
/// kind), Load Style… and Save Style… as a QGIS `.qml` file.
fn style_menu(app: &mut RustGisApp, ui: &mut Ui, layer: Option<(u32, bool)>) {
    let Some((id, raster)) = layer else {
        ui.add_enabled(false, egui::Button::new(tl!("Style")).small()).on_disabled_hover_text(tl!("Pick a layer to style"));
        return;
    };
    let kind = app.session.map().layer(id).map(|l| l.style_kind()).unwrap_or("");
    ui.menu_button(tl!("Style"), |ui| {
        if ui.button(tl!("Copy Style")).clicked() {
            match app.run("layer.copyStyle", json!({"layer": id})) {
                Ok(v) => {
                    // Quietly, as QGIS copies it: a message would cover the panel's foot.
                    app.ui.qgis.copied_style = Some((v["style"].clone(), v["kind"].as_str().unwrap_or("").to_string()));
                }
                Err(e) => app.session.notify(e, true),
            }
            ui.close();
        }
        let fits = app.ui.qgis.copied_style.as_ref().is_some_and(|(_, k)| k == kind);
        let paste = ui
            .add_enabled(fits, egui::Button::new(tl!("Paste Style")))
            .on_disabled_hover_text(tl!("Copy the style of a layer of the same kind first"));
        if paste.clicked() {
            if let Some((style, _)) = app.ui.qgis.copied_style.clone()
                && let Err(e) = app.run_by_user("layer.pasteStyle", json!({"layer": id, "style": style}))
            {
                app.session.notify(e, true);
            }
            app.map.invalidate();
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(!raster, egui::Button::new(tl!("Load Style…"))).on_hover_text(tl!("A QGIS layer style (.qml)")).clicked() {
            if let Err(e) = app.run("ui.openItem", json!({"kind": "qgisStyle"})) {
                app.session.notify(e, true);
            }
            ui.close();
        }
        if ui.add_enabled(!raster, egui::Button::new(tl!("Save Style…"))).on_hover_text(tl!("As a QGIS layer style (.qml)")).clicked() {
            if let Err(e) = app.run("ui.saveQml", json!({"layer": id})) {
                app.session.notify(e, true);
            }
            ui.close();
        }
    });
}

/// Swaps the styled layer's look with the copy kept while Live update is off, so the map draws
/// the style it showed last until Apply; called before the map is drawn and again after.
pub fn swap_staged(app: &mut RustGisApp) {
    if !app.ui.qgis_layout || app.ui.qgis.live {
        return;
    }
    let Some((id, kept)) = app.ui.qgis.staged.as_mut() else { return };
    let Some(l) = app.session.map_mut().layer_mut(*id) else {
        app.ui.qgis.staged = None;
        return;
    };
    let k = kept.as_mut();
    std::mem::swap(&mut l.renderer, &mut k.renderer);
    std::mem::swap(&mut l.labels, &mut k.labels);
    std::mem::swap(&mut l.transparency, &mut k.transparency);
    std::mem::swap(&mut l.min_scale, &mut k.min_scale);
    std::mem::swap(&mut l.max_scale, &mut k.max_scale);
    std::mem::swap(&mut l.blend, &mut k.blend);
    std::mem::swap(&mut l.mask, &mut k.mask);
    std::mem::swap(&mut l.display_filters, &mut k.display_filters);
    std::mem::swap(&mut l.hidden_classes, &mut k.hidden_classes);
    std::mem::swap(&mut l.aggregation, &mut k.aggregation);
    std::mem::swap(&mut l.extrusion, &mut k.extrusion);
    std::mem::swap(&mut l.line_strokes, &mut k.line_strokes);
    std::mem::swap(&mut l.fill_layers, &mut k.fill_layers);
    std::mem::swap(&mut l.no_fill, &mut k.no_fill);
    std::mem::swap(&mut l.stroke_levels, &mut k.stroke_levels);
    std::mem::swap(&mut l.marker_rotation, &mut k.marker_rotation);
    std::mem::swap(&mut l.diagram, &mut k.diagram);
    std::mem::swap(&mut l.symbol_by, &mut k.symbol_by);
    std::mem::swap(&mut l.reference_scale, &mut k.reference_scale);
}

/// `ui.saveGpkgQgis` (`{"file"?: text}`): Project › Save As GeoPackage for QGIS — the map's
/// layers, their styles and a QGIS project in one GeoPackage (`rustgis_engine::qgispkg`). The
/// desktop asks where; the browser asks for the file's name (the project inside refers to the
/// layers by it, so it is the name the file keeps), then downloads it; given `file`, it saves
/// under that name at once.
pub fn save_gpkg(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    let stem = rustgis_engine::qgispkg::title_file(&app.session.project.name);
    #[cfg(not(target_arch = "wasm32"))]
    let suggested = format!("{stem}.gpkg");
    #[cfg(not(target_arch = "wasm32"))]
    let (path, file) = {
        let Some(path) = crate::dialogs::pick_save(&suggested, &["gpkg"], tl!("GeoPackage for QGIS")) else { return Ok(Value::Null) };
        let file = std::path::Path::new(&path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or(suggested.clone());
        (path, file)
    };
    // The browser has no save dialog: the name is asked for first (`gpkg_name_window`), as the
    // project inside refers to the layers by it.
    #[cfg(target_arch = "wasm32")]
    let file = match p.get("file").and_then(Value::as_str).map(rustgis_engine::qgispkg::title_file_keep_spaces) {
        Some(f) if !f.trim().is_empty() => format!("{}.gpkg", f.trim().trim_end_matches(".gpkg")),
        _ => {
            app.ui.qgis.gpkg_name = Some(default_gpkg_name(&stem));
            return Ok(json!({"asking": "file name"}));
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let _ = p;
    let pkg = rustgis_engine::qgispkg::save(&app.session, &file)?;
    #[cfg(not(target_arch = "wasm32"))]
    std::fs::write(&path, &pkg.bytes).map_err(|e| format!("{path}: {e}"))?;
    #[cfg(target_arch = "wasm32")]
    {
        let download = app.services.download.as_ref().ok_or("this page can't download files")?;
        download(&file, pkg.bytes.into())?;
    }
    for n in pkg.notices {
        app.session.notify(n, false);
    }
    app.session.notify(
        crate::i18n::fmt(
            "Saved {file} for QGIS: its layers (class maps with their class values), styles and print layouts. In QGIS open it with Project › Open From › GeoPackage (or drag it into QGIS). Keep this name: the project inside finds its layers by it. If your browser saved it as \"name (1).gpkg\", or it was renamed, rename it back, or press Auto-Find in QGIS's Handle Unavailable Layers.",
            &[("file", &file)],
        ),
        false,
    );
    Ok(json!({"file": file}))
}

/// The name the browser offers for a GeoPackage for QGIS: the project's, or, for an untitled
/// one, with the date and time, so a second save doesn't download as "name (1).gpkg".
#[cfg(target_arch = "wasm32")]
fn default_gpkg_name(stem: &str) -> String {
    if stem.eq_ignore_ascii_case("untitled") || stem == "project" {
        let now = rustgis_engine::qgispkg::now_iso();
        let stamp: String = now.chars().filter(|c| c.is_ascii_digit()).take(12).collect();
        format!("{stem}_{}-{}", &stamp[..8.min(stamp.len())], stamp.get(8..).unwrap_or_default())
    } else {
        stem.to_string()
    }
}

/// Save As GeoPackage for QGIS's file name, asked for in the browser before it saves.
fn gpkg_name_window(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(mut name) = app.ui.qgis.gpkg_name.take() else { return };
    let mut open = true;
    let mut save = false;
    let mut cancel = false;
    egui::Window::new(tl!("Save As GeoPackage for QGIS"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.label(tl!("File name. The QGIS project inside finds its layers by this name, so keep it after downloading."));
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(320.0));
                ui.label(".gpkg");
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                r.request_focus();
            });
            ui.horizontal(|ui| {
                save |= ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tl!("Save"))).clicked();
                cancel = ui.button(tl!("Cancel")).clicked();
            });
        });
    if save && !name.trim().is_empty() {
        if let Err(e) = app.run("ui.saveGpkgQgis", json!({"file": name})) {
            app.session.notify(e, true);
        }
    } else if open && !cancel {
        app.ui.qgis.gpkg_name = Some(name);
    }
}

/// The windows the layout opens: Settings › Options… and Plugins › QGIS Plugins & Tools.
pub fn windows(app: &mut RustGisApp, ctx: &egui::Context) {
    gpkg_name_window(app, ctx);
    if app.ui.qgis.options {
        let mut open = true;
        egui::Window::new(tl!("Options"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(860.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| crate::ribbon::settings_tab(app, ui));
                });
                ui.separator();
                ui.label(egui::RichText::new(tl!("Settings › Interface switches between the QGIS layout and the ribbon.")).weak());
            });
        app.ui.qgis.options &= open;
    }
    bridge_window(app, ctx);
    crate::featureform::window(app, ctx);
}

/// Starts `work` on a thread of its own, its answer kept for the window (desktop only).
#[cfg(not(target_arch = "wasm32"))]
fn start(app: &mut RustGisApp, ctx: &egui::Context, what: &str, work: impl FnOnce() -> Result<Value, String> + Send + 'static) {
    let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
    let (out, ctx) = (slot.clone(), ctx.clone());
    let refused = out.clone();
    let spawned = std::thread::Builder::new().name("qgis-bridge".into()).spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("the QGIS bridge failed unexpectedly".into()));
        if let Ok(mut o) = out.lock() {
            *o = Some(r);
        }
        ctx.request_repaint();
    });
    if let Err(e) = spawned
        && let Ok(mut o) = refused.lock()
    {
        *o = Some(Err(format!("the QGIS bridge couldn't start: no thread ({e})")));
    }
    app.ui.qgis.bridge.busy = Some((what.to_string(), slot));
    app.ui.qgis.bridge.last = None;
}

fn bridge_window(app: &mut RustGisApp, ctx: &egui::Context) {
    // Work that finished: its answer.
    if let Some((what, slot)) = &app.ui.qgis.bridge.busy {
        let done = slot.lock().ok().and_then(|mut s| s.take());
        if let Some(r) = done {
            let what = what.clone();
            app.ui.qgis.bridge.busy = None;
            app.ui.qgis.bridge.last = Some(match r {
                Ok(v) if what == "connect" => {
                    let n = v.get("algorithms").and_then(Value::as_u64).unwrap_or(0);
                    let qgis = v.get("qgis").and_then(Value::as_str).unwrap_or("").to_string();
                    let text = crate::i18n::fmt(
                        "Connected QGIS {version}: {n} algorithms are in the Processing Toolbox under QGIS.",
                        &[("version", &qgis), ("n", &n.to_string())],
                    );
                    app.session.notify(text.clone(), false);
                    Ok(text)
                }
                Ok(v) if what == "install" => {
                    let name = v.get("title").and_then(Value::as_str).unwrap_or("").to_string();
                    let processing = v.get("processing").and_then(Value::as_bool).unwrap_or(false);
                    Ok(if processing {
                        crate::i18n::fmt("Installed {name}. Connect again to list its algorithms.", &[("name", &name)])
                    } else {
                        crate::i18n::fmt(
                            "Installed {name}. It has no Processing algorithms, so it works in QGIS itself but adds no tools to KHGIS.",
                            &[("name", &name)],
                        )
                    })
                }
                Ok(_) => Ok(tl!("Done").to_string()),
                Err(e) => Err(e),
            });
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
    if !app.ui.qgis.bridge.open {
        return;
    }
    let mut open = true;
    egui::Window::new(tl!("QGIS Plugins & Tools"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            bridge_contents(app, ui);
        });
    app.ui.qgis.bridge.open &= open;
}

fn bridge_contents(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    ui.label(tl!(
        "KHGIS runs the algorithms of your own QGIS: QGIS's Processing toolbox and every installed QGIS plugin that adds Processing algorithms. They appear in the Processing Toolbox under QGIS, and in the Vector and Raster menus. A plugin's own windows and dock panels stay in QGIS."
    ));
    let status = rustgis_qgis::status();
    let connected = status.get("connected").and_then(Value::as_bool).unwrap_or(false);
    ui.separator();
    if connected {
        let qgis = status.get("qgis").and_then(Value::as_str).unwrap_or("?");
        let n = status.get("algorithms").and_then(Value::as_u64).unwrap_or(0);
        ui.label(
            egui::RichText::new(crate::i18n::fmt("Connected: QGIS {version}, {n} algorithms", &[("version", qgis), ("n", &n.to_string())]))
                .color(t.green),
        );
    } else {
        ui.label(egui::RichText::new(tl!("QGIS isn't connected.")).color(t.text_dim));
    }
    let busy = app.ui.qgis.bridge.busy.is_some();
    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.horizontal(|ui| {
            ui.label(tl!("QGIS Python:"));
            ui.add(
                egui::TextEdit::singleline(&mut app.ui.qgis.bridge.python)
                    .hint_text(tl!("Found automatically (python-qgis.bat, QGIS.app/…/python3)"))
                    .desired_width(ui.available_width() - 90.0),
            );
            if ui.button(tl!("Browse…")).clicked()
                && let Some(p) = crate::filedialog::FileDialog::new().set_title(tl!("QGIS's Python")).pick_file()
            {
                app.ui.qgis.bridge.python = p.display().to_string();
            }
        });
        ui.horizontal(|ui| {
            let label = if connected { tl!("Reconnect (reload algorithms)") } else { tl!("Connect QGIS") };
            if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                let python = app.ui.qgis.bridge.python.trim().to_string();
                rustgis_qgis::runner::choose((!python.is_empty()).then(|| std::path::PathBuf::from(&python)));
                if let Some(save) = &app.services.save_pref {
                    save(PYTHON_PREF, &python);
                }
                start(app, ui.ctx(), "connect", rustgis_qgis::runner::connect);
            }
            if connected && ui.add_enabled(!busy, egui::Button::new(tl!("Disconnect"))).clicked() {
                rustgis_qgis::runner::disconnect();
                app.ui.qgis.bridge.last = None;
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        ui.label(tl!(
            "In the browser, QGIS runs as a KHGIS QGIS bridge service (packaging/qgis-bridge: a Docker image for Cloud Run or any server). Enter its address:"
        ));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.ui.qgis.bridge.service)
                    .hint_text("https://qgis-bridge-….run.app")
                    .desired_width(ui.available_width() - 110.0),
            );
            if ui.add_enabled(!busy && !app.ui.qgis.bridge.service.trim().is_empty(), egui::Button::new(tl!("Connect"))).clicked() {
                let url = app.ui.qgis.bridge.service.trim().trim_end_matches('/').to_string();
                if let Some(save) = &app.services.save_pref {
                    save(SERVICE_PREF, &url);
                }
                match &app.services.qgis_connect {
                    Some(connect) => {
                        let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
                        connect(url, slot.clone());
                        app.ui.qgis.bridge.busy = Some(("connect".into(), slot));
                    }
                    None => app.ui.qgis.bridge.last = Some(Err(tl!("This page can't reach a QGIS bridge service.").into())),
                }
            }
        });
    }
    if let Some((what, _)) = &app.ui.qgis.bridge.busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(if what == "connect" {
                tl!("Starting QGIS and loading its plugins… (this can take a minute)")
            } else {
                tl!("Working…")
            });
        });
    }
    match &app.ui.qgis.bridge.last {
        Some(Ok(text)) => {
            ui.label(egui::RichText::new(text).color(t.green));
        }
        Some(Err(e)) => {
            ui.label(egui::RichText::new(e).color(t.red));
        }
        None => {}
    }
    // The plugins QGIS loaded, with what each adds.
    let plugins = status.get("plugins").and_then(Value::as_array).cloned().unwrap_or_default();
    if connected {
        ui.separator();
        ui.label(egui::RichText::new(tl!("Installed QGIS plugins")).font(semibold(13.0)));
        if plugins.is_empty() {
            ui.label(egui::RichText::new(tl!("No plugins are installed in your QGIS profile.")).weak());
        }
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            egui::Grid::new("qgis_plugins").striped(true).num_columns(3).show(ui, |ui| {
                for p in &plugins {
                    let title = p.get("title").and_then(Value::as_str).unwrap_or("?");
                    let version = p.get("version").and_then(Value::as_str).unwrap_or("");
                    let processing = p.get("processing").and_then(Value::as_bool).unwrap_or(false);
                    let loaded = p.get("loaded").and_then(Value::as_bool).unwrap_or(false);
                    let error = p.get("error").and_then(Value::as_str);
                    ui.label(title).on_hover_text(p.get("description").and_then(Value::as_str).unwrap_or(""));
                    ui.label(egui::RichText::new(version).weak());
                    match (processing, loaded, error) {
                        (true, true, _) => ui.label(egui::RichText::new(tl!("Algorithms in the toolbox")).color(t.green)),
                        (true, false, Some(e)) => ui.label(egui::RichText::new(tl!("Failed to load")).color(t.red)).on_hover_text(e),
                        _ => ui.label(egui::RichText::new(tl!("Works in QGIS only (no Processing algorithms)")).weak()),
                    };
                    ui.end_row();
                }
            });
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.separator();
        ui.label(egui::RichText::new(tl!("Install a QGIS plugin")).font(semibold(13.0)));
        ui.label(egui::RichText::new(tl!(
            "A plugin .zip from plugins.qgis.org goes into your QGIS profile, where QGIS and KHGIS both find it. Plugins run Python code on this computer: install only those you trust."
        )).weak());
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.ui.qgis.bridge.zip).hint_text("plugin.zip").desired_width(ui.available_width() - 170.0),
            );
            if ui.button(tl!("Browse…")).clicked()
                && let Some(p) = crate::filedialog::FileDialog::new().add_filter("QGIS plugin", &["zip"]).pick_file()
            {
                app.ui.qgis.bridge.zip = p.display().to_string();
            }
            let zip = app.ui.qgis.bridge.zip.trim().to_string();
            if ui.add_enabled(!busy && !zip.is_empty(), egui::Button::new(tl!("Install"))).clicked() {
                start(app, ui.ctx(), "install", move || rustgis_qgis::runner::install_zip(std::path::Path::new(&zip)));
            }
        });
        if ui.link(tl!("Browse plugins.qgis.org")).clicked() {
            app.ui.open_url = Some("https://plugins.qgis.org/plugins/?sort=-downloads".into());
        }
    }
}

#[cfg(test)]
mod toolbar_tests {
    use super::*;

    /// A menu taller than the window stays under the menu bar and scrolls to its last row.
    #[test]
    fn a_tall_menu_scrolls_under_the_bar() {
        use egui_kittest::kittest::Queryable as _;
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.ui.qgis_layout = true;
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(1000.0, 460.0))
            .with_max_steps(64)
            .with_context_setup(|ctx| crate::theme::install_fonts(ctx, &[], None))
            .build_ui_state(|ui, app: &mut RustGisApp| menu_bar(app, ui), app);
        h.run_steps(3);
        h.get_by_label("View").click();
        h.run_steps(6);
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/view-menu.png")).unwrap();
        }
        assert!(h.get_by_label("Identify Features").rect().top() > 28.0, "under the bar");
        assert!(h.query_by_label("Refresh").is_none_or(|r| r.rect().top() > 460.0), "past the window's end");
        h.hover_at(egui::pos2(300.0, 300.0));
        for _ in 0..40 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                source: egui::MouseWheelSource::Wheel,
                delta: vec2(0.0, -60.0),
                phase: egui::TouchPhase::Move,
                modifiers: Default::default(),
            });
            h.step();
        }
        h.run_steps(6);
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/view-menu-end.png")).unwrap();
        }
        let last = h.get_by_label("Refresh").rect();
        assert!(last.bottom() < 460.0, "{last}");
        // In a taller window, more of it.
        h.set_size(vec2(1000.0, 800.0));
        h.run_steps(6);
        let menu = h.ctx.memory(|m| m.areas().visible_layer_ids().into_iter().find(|l| l.order == egui::Order::Foreground)).unwrap();
        let tall = h.ctx.memory(|m| m.area_rect(menu.id)).unwrap();
        assert!(tall.height() > 680.0 && tall.top() > 20.0 && tall.bottom() <= 800.0, "{tall}");
    }

    #[test]
    fn toolbars_move_between_rows_and_onto_rows_of_their_own() {
        let mut rows = arranged(&[]);
        assert_eq!(rows_pref(&rows), "project,navigation,attributes,digitizing,data,plugins");
        // Plugins onto a row of its own, below.
        move_toolbar(&mut rows, "plugins", 1, 0, true);
        assert_eq!(rows_pref(&rows), "project,navigation,attributes,digitizing,data;plugins");
        // Digitizing beside it, before it.
        move_toolbar(&mut rows, "digitizing", 1, 0, false);
        assert_eq!(rows_pref(&rows), "project,navigation,attributes,data;digitizing,plugins");
        // Project after navigation, in its own row (counted with it still there).
        move_toolbar(&mut rows, "project", 0, 2, false);
        assert_eq!(rows_pref(&rows), "navigation,project,attributes,data;digitizing,plugins");
        // Onto a row of its own above the others.
        move_toolbar(&mut rows, "data", 0, 0, true);
        assert_eq!(rows_pref(&rows), "data;navigation,project,attributes;digitizing,plugins");
        // A row emptied goes; a toolbar dropped back in its own row stays.
        move_toolbar(&mut rows, "data", 0, 1, false);
        assert_eq!(rows_pref(&rows), "data;navigation,project,attributes;digitizing,plugins");
        move_toolbar(&mut rows, "data", 1, 0, false);
        assert_eq!(rows_pref(&rows), "data,navigation,project,attributes;digitizing,plugins");
        // Saved and read back; unknown and repeated ids dropped, missing ones added.
        assert_eq!(rows_pref(&rows_from_pref(&rows_pref(&rows))), rows_pref(&rows));
        assert_eq!(rows_pref(&rows_from_pref("data,bogus;data,project")), "data;project,navigation,attributes,digitizing,plugins");
    }
}

/// Every tool of the QGIS layout's toolbars, Toolbox and menus: drawn with an icon of its own
/// (one KHGIS draws, not the plain square an unknown name gets), no two tools of the toolbars
/// sharing one, and running a command that exists.
#[cfg(test)]
mod tool_audit {
    /// The quoted strings after each `prefix` in `src`: up to `n` of them, in order, the first
    /// right after the prefix.
    fn calls(src: &str, prefix: &str, n: usize) -> Vec<Vec<String>> {
        // This test's own text isn't a tool.
        let src = src.split("mod tool_audit").next().unwrap_or(src);
        let mut out = Vec::new();
        let mut rest = src;
        while let Some(i) = rest.find(prefix) {
            rest = &rest[i + prefix.len()..];
            // The call, as far as its closing parenthesis (or a line's end, for a tuple).
            let end = rest.find(')').unwrap_or(rest.len()).min(400);
            let call = &rest[..end];
            // The first string: the prefix ends with its opening quote.
            let Some(first) = call.find('"') else { continue };
            let mut items = vec![call[..first].to_string()];
            let mut s = &call[first + 1..];
            while items.len() < n {
                let Some(a) = s.find('"') else { break };
                let Some(b) = s[a + 1..].find('"') else { break };
                items.push(s[a + 1..a + 1 + b].to_string());
                s = &s[a + 2 + b..];
            }
            out.push(items);
        }
        out
    }

    const SOURCES: [&str; 3] = [include_str!("qgisui.rs"), include_str!("qgislayout.rs"), include_str!("qgisbrowser.rs")];

    #[test]
    fn every_tool_has_its_own_icon_and_a_command() {
        let known = |icon: &str| drawn(icon) != drawn("__no_such_icon__");
        let mut toolbar: Vec<(String, String, String)> = Vec::new();
        for src in SOURCES {
            // Toolbar buttons (icon, label, command), tool buttons (icon, label) and the layout's
            // buttons (icon, label).
            // At a line's start, however deep (a toolbar's buttons may sit in a closure).
            for indent in ["\n        ", "\n            ", "\n                "] {
                for c in calls(src, &format!("{indent}button(ui, app, \""), 3) {
                    toolbar.push((c[0].clone(), c.get(1).cloned().unwrap_or_default(), c.get(2).cloned().unwrap_or_default()));
                }
            }
            for c in calls(src, "tool_button(ui, app, \"", 2) {
                toolbar.push((c[0].clone(), c.get(1).cloned().unwrap_or_default(), String::new()));
            }
            for c in calls(src, "tbtn(ui, \"", 2) {
                toolbar.push((c[0].clone(), c.get(1).cloned().unwrap_or_default(), String::new()));
            }
            for c in calls(src, "menu_item(ui, app, \"", 3) {
                assert!(c[0].is_empty() || known(&c[0]), "menu item {:?} draws no icon of its own: {}", c.get(1), c[0]);
                if let Some(cmd) = c.get(2) {
                    assert_command(cmd);
                }
            }
        }
        // The layout's tables of tools: ("icon", "Label", …).
        for c in calls(include_str!("qgislayout.rs"), "    (\"", 2) {
            if c.len() == 2 && c[1].starts_with(char::is_uppercase) {
                toolbar.push((c[0].clone(), c[1].clone(), String::new()));
            }
        }
        assert!(toolbar.len() > 50, "the audit found the tools: {}", toolbar.len());
        let mut by_icon: std::collections::HashMap<&str, Vec<&str>> = Default::default();
        for (icon, label, cmd) in &toolbar {
            assert!(known(icon), "{label}: its icon {icon} isn't drawn (an unknown name is a plain square)");
            if !cmd.is_empty() {
                assert_command(cmd);
            }
            let label = label.trim_end_matches('…');
            let list = by_icon.entry(icon).or_default();
            if !list.contains(&label) {
                list.push(label);
            }
        }
        // The same action under two names is fine; anything else shares an icon by mistake.
        let same = [
            ["Save", "Save Project"],
            ["Delete Selected", "Delete Item"],
            ["Print", "Print Layout"],
            ["Zoom to Selection", "Zoom to Selected Items"],
        ];
        let shared: Vec<String> = by_icon
            .iter()
            .filter(|(_, l)| l.len() > 1 && !same.iter().any(|s| l.iter().all(|x| s.contains(x))))
            .map(|(i, l)| format!("{i}: {l:?}"))
            .collect();
        assert!(shared.is_empty(), "tools sharing an icon:\n{}", shared.join("\n"));
    }

    /// What an icon draws, as text: the fallback's for a name KHGIS doesn't draw.
    fn drawn(icon: &str) -> String {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(24.0, 24.0));
            crate::icons::paint(ui.painter(), r, icon, egui::Color32::BLACK, egui::Color32::BLUE);
        });
        out.textures_delta.clear();
        format!("{:?}", out.shapes.iter().map(|s| &s.shape).collect::<Vec<_>>())
    }

    /// A command a tool runs: the engine's, or one the app runs itself (`ui.*`).
    fn assert_command(cmd: &str) {
        if !cmd.contains('.') {
            return;
        }
        let s = rustgis_engine::Session::new(rustgis_engine::Project::default());
        if s.registry.get(cmd).is_some() {
            return;
        }
        // The app's own commands, as Command Search lists them, or ones it handles by name.
        let listed = crate::chrome::UI_COMMANDS.iter().any(|(id, ..)| *id == cmd);
        let quoted = format!("\"{cmd}\" =>");
        let lib = include_str!("lib.rs");
        let arm = lib.contains(&quoted) || lib.contains(&format!("| \"{cmd}\"")) || lib.contains(&format!("\"{cmd}\" |"));
        let handled = cmd.starts_with("ui.") && (listed || arm);
        assert!(handled, "the tool runs {cmd}, which no command is");
    }
}

/// The Geo-Intelligence Style themes (`map.geointStyle`): the whole map dark and glowing, flat or
/// tilted to 3D. Also in the Layer Styling panel's Auto Style menu.
pub(crate) fn geoint_menu(ui: &mut Ui, app: &mut RustGisApp) {
    ui.set_min_width(240.0);
    for (theme, label) in [("neon", "Neon City"), ("hologram", "Hologram"), ("gold", "Gold Contours"), ("night-vision", "Night Vision")] {
        menu_item(ui, app, "symbology", label, "map.geointStyle", json!({"theme": theme}));
    }
    ui.separator();
    menu_item(ui, app, "globe_view", "Neon City, Tilted to 3D", "map.geointStyle", json!({"theme": "neon", "tilt": true}));
    menu_item(ui, app, "globe_view", "Hologram, Tilted to 3D", "map.geointStyle", json!({"theme": "hologram", "tilt": true}));
    ui.separator();
    // On the active point layer.
    let layer = app.session.active_layer;
    menu_item(
        ui,
        app,
        "extrusion_base",
        "Raise Points as 3D Spikes (Active Layer)",
        "layer.spikes",
        json!({"layer": layer, "label": true}),
    );
    menu_item(ui, app, "local_scene", "3D Point Cloud (LiDAR, Active Layer)", "layer.pointCloud", json!({"layer": layer}));
    let (raised, pulsing) =
        layer.and_then(|id| app.session.map().layer(id)).map_or((false, false), |l| (l.spikes.is_some(), l.pulse.is_some()));
    if pulsing {
        menu_item(ui, app, "close", "Stop the Pulsing Glow (Active Layer)", "layer.pulse", json!({"layer": layer, "on": false}));
    } else {
        menu_item(ui, app, "dark", "Pulsing Glow on Points (Active Layer)", "layer.pulse", json!({"layer": layer}));
    }
    if raised {
        menu_item(ui, app, "close", "Lay the Points Flat Again (Active Layer)", "layer.spikes", json!({"layer": layer, "on": false}));
    }
}
