//! The ribbon's tools in the QGIS-style menus: what the ribbon has and the QGIS layout's menu bar
//! lacked, each in the menu QGIS users look in (Project, Edit, View, Layer, Raster, Processing,
//! Settings, Help, and the layout designer's). A tool added to the ribbon goes in these too.

use egui::Ui;
use serde_json::{Value, json};

use crate::RightPane;
use crate::RustGisApp;
use crate::widgets::{menu_item, menu_row, submenu_row};

/// A menu row with a check mark that runs `id` with `params`.
fn check(ui: &mut Ui, app: &mut RustGisApp, on: bool, label: &str, id: &str, params: Value) {
    let mut checked = on;
    let resp = ui.add_enabled(crate::widgets::enabled(app, id), egui::Checkbox::new(&mut checked, tl!(label)));
    if resp.clicked() {
        let _ = app.run_by_user(id, params);
        ui.close();
    }
}

/// A row that runs `id` with `params`, chosen (a dot) when `on`.
fn choice(ui: &mut Ui, app: &mut RustGisApp, on: bool, label: &str, id: &str, params: Value) {
    if menu_row(ui, if on { "single" } else { "" }, label, "", true).clicked() {
        let _ = app.run_by_user(id, params);
        ui.close();
    }
}

fn pane_on(app: &RustGisApp, pane: RightPane) -> bool {
    app.ui.right_open.contains(&pane)
}

// ---------------------------------------------------------------- Project

/// Project menu: reports, presentations, notebooks, the thumbnail and imported layouts.
pub(crate) fn project(app: &mut RustGisApp, ui: &mut Ui) {
    submenu_row(ui, "new_layout", tl!("Publication Layout"), |ui| crate::ribbon::publication_menu(app, ui));
    menu_item(ui, app, "new_layout", "Layout Wizard…", "ui.dialog", json!({"name": "publicationWizard"}));
    menu_item(ui, app, "open", "Import Layout…", "ui.importLayout", Value::Null);
    submenu_row(ui, "table", tl!("Reports"), |ui| reports(app, ui));
    submenu_row(ui, "web_map", tl!("Presentations"), |ui| presentations(app, ui));
    menu_item(ui, app, "python", "New Notebook", "ui.newNotebook", Value::Null);
    submenu_row(ui, "export_map", tl!("Thumbnail"), |ui| {
        let p = app.session.project.thumbnail.is_some();
        check(ui, app, p, "Create Thumbnail (Project, From the View)", "project.thumbnail", json!({"create": true}));
        menu_item(ui, app, "open", "Import Thumbnail…", "ui.importThumbnail", Value::Null);
        let m = app.session.map().thumbnail.is_some();
        check(ui, app, m, "Map Thumbnail (From the View)", "map.thumbnail", json!({"create": true}));
    });
}

/// Project › Import/Export: what the ribbon's Share tab exports besides maps and layers.
pub(crate) fn exports(app: &mut RustGisApp, ui: &mut Ui) {
    menu_item(ui, app, "copy", "Capture Map to Clipboard", "ui.captureMap", Value::Null);
    menu_item(ui, app, "print", "Export Report…", "ui.exportReport", Value::Null);
    menu_item(ui, app, "web_map", "Export Presentation…", "ui.exportPresentation", Value::Null);
    menu_item(ui, app, "export", "Export Animation Frames…", "ui.exportAnimation", Value::Null);
}

fn reports(app: &mut RustGisApp, ui: &mut Ui) {
    menu_item(ui, app, "table", "New Report", "ui.newReport", Value::Null);
    let on = pane_on(app, RightPane::Report);
    check(ui, app, on, "Report Pane", "ui.pane.report", Value::Null);
    ui.separator();
    submenu_row(ui, "new_layout", tl!("Report Section"), |ui| {
        menu_item(ui, app, "new_layout", "Supplemental Page", "report.supplementalPage", Value::Null);
        menu_item(ui, app, "new_layout", "Supplemental Page After", "report.supplementalPage", json!({"title": "Notes", "end": true}));
        menu_item(ui, app, "new_layout", "New Template (a layout page)", "report.newTemplate", Value::Null);
        let layouts: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).collect();
        submenu_row(ui, "", tl!("Existing Template"), |ui| {
            for l in layouts {
                menu_item(ui, app, "", &l, "report.existingTemplate", json!({"layout": l}));
            }
            menu_item(ui, app, "open", "Layout File…", "ui.reportLayoutFile", Value::Null);
        });
        let active = rustgis_engine::cmd::report::index(&app.session, &Value::Null).ok();
        let others: Vec<String> =
            app.session.project.reports.iter().enumerate().filter(|(j, _)| Some(*j) != active).map(|(_, r)| r.name.clone()).collect();
        submenu_row(ui, "", tl!("Related Report"), |ui| {
            if others.is_empty() {
                ui.label(egui::RichText::new(tl!("No other reports")).weak());
            }
            for o in others {
                menu_item(ui, app, "", &o, "report.relatedReport", json!({"related": o}));
            }
        });
        let rels: Vec<String> =
            app.session.project.maps.iter().flat_map(|m| m.editing.relationships.iter().map(|r| r.name.clone())).collect();
        submenu_row(ui, "", tl!("Subreport"), |ui| {
            if rels.is_empty() {
                ui.label(egui::RichText::new(tl!("No relationships (Data Design › Relationships)")).weak());
            }
            for r in rels {
                menu_item(ui, app, "", &r, "report.subreport", json!({"relationship": r}));
            }
        });
    });
    submenu_row(ui, "field", tl!("Report Data"), |ui| {
        let fields: Vec<String> = rustgis_engine::cmd::report::index(&app.session, &Value::Null)
            .ok()
            .and_then(|i| rustgis_engine::cmd::report::layer_of(&app.session, i).ok())
            .map(|l| l.dataset.fields.iter().map(|f| f.name.clone()).collect())
            .unwrap_or_default();
        if fields.is_empty() {
            ui.label(egui::RichText::new(tl!("Make a report first (New Report)")).weak());
        }
        let field_menu = |ui: &mut Ui, app: &mut RustGisApp, label: &str, id: &str, key: &str| {
            submenu_row(ui, "", tl!(label), |ui| {
                for f in &fields {
                    menu_item(ui, app, "", f, id, json!({key: f}));
                }
            });
        };
        field_menu(ui, app, "Field", "report.field", "field");
        menu_item(ui, app, "field", "Autofill Fields", "report.autofill", Value::Null);
        submenu_row(ui, "", tl!("Statistics"), |ui| {
            for f in &fields {
                submenu_row(ui, "", f.as_str(), |ui| {
                    for k in ["count", "sum", "mean", "min", "max"] {
                        menu_item(ui, app, "", k, "report.statistics", json!({"field": f, "kind": k}));
                    }
                });
            }
        });
        field_menu(ui, app, "Group", "report.group", "field");
        field_menu(ui, app, "Attachments", "report.attachments", "field");
        field_menu(ui, app, "Dynamic Picture", "report.dynamicPicture", "field");
        field_menu(ui, app, "Chart Frame", "report.chart", "category");
    });
    ui.separator();
    menu_item(ui, app, "print", "Export Report…", "ui.exportReport", Value::Null);
    menu_item(ui, app, "save_as", "Save As Report File…", "ui.saveItem", json!({"kind": "report"}));
    menu_item(ui, app, "save_as", "Save As Report Template…", "ui.saveItem", json!({"kind": "reportTemplate"}));
}

fn presentations(app: &mut RustGisApp, ui: &mut Ui) {
    menu_item(ui, app, "web_map", "New Presentation", "ui.newPresentation", Value::Null);
    let on = pane_on(app, RightPane::Presentation);
    check(ui, app, on, "Presentation Pane", "ui.pane.presentation", Value::Null);
    ui.separator();
    menu_item(ui, app, "web_map", "Add Page: Map (the current view)", "presentation.mapPage", Value::Null);
    menu_item(ui, app, "new_layout", "Add Page: Blank", "presentation.blankPage", json!({"title": "Title"}));
    menu_item(ui, app, "picture", "Add Page: Image…", "ui.presentationPicture", Value::Null);
    menu_item(ui, app, "export_map", "Add Page: Video…", "ui.presentationVideo", Value::Null);
    ui.separator();
    menu_item(ui, app, "web_map", "Export Presentation…", "ui.exportPresentation", Value::Null);
    menu_item(ui, app, "save_as", "Save As Presentation File…", "ui.saveItem", json!({"kind": "presentation"}));
}

// ---------------------------------------------------------------- Edit

/// Edit menu: the ribbon's Edit tab tools.
pub(crate) fn edit(app: &mut RustGisApp, ui: &mut Ui) {
    submenu_row(ui, "rotate", tl!("Transform Selected"), |ui| {
        menu_item(ui, app, "", "Flip Line", "edit.flip", Value::Null);
        menu_item(ui, app, "", "Rotate 90°", "edit.rotate", json!({"angle": 90}));
        menu_item(ui, app, "", "Scale ×2", "edit.scale", json!({"factor": 2}));
        menu_item(ui, app, "", "Scale ×½", "edit.scale", json!({"factor": 0.5}));
    });
    let shared = app.map.move_shared_vertices;
    check(ui, app, shared, "Move Shared Vertices", "ui.moveSharedVertices", Value::Null);
    let trace = app.map.trace_edges;
    check(ui, app, trace, "Trace Edges While Drawing", "ui.traceEdges", Value::Null);
    submenu_row(ui, "relief", tl!("New Features' Elevation (Z)"), |ui| {
        let none = matches!(app.session.map().editing.settings.elevation, rustgis_engine::map::design::Elevation::None);
        choice(ui, app, none, tl!("None"), "edit.elevation", json!({"mode": "none"}));
        menu_item(ui, app, "relief", "Constant…", "ui.pane.editing", Value::Null);
        let rasters: Vec<String> = app.session.map().layers.iter().filter(|l| l.is_raster()).map(|l| l.name.clone()).collect();
        for r in rasters {
            let label = crate::i18n::fmt("Surface: {layer}", &[("layer", &r)]);
            choice(ui, app, false, &label, "edit.elevation", json!({"mode": "surface", "surface": r}));
        }
    });
    submenu_row(ui, "dynamic_text", tl!("Dynamic Text on the Map"), |ui| {
        for &(token, what) in rustgis_engine::map::graphics::TOKENS {
            if menu_row(ui, "", &format!("{}  {token}", tl!(what)), "", true).clicked() {
                app.map.cancel_sketch();
                let _ = app.run("ui.dynamicText", json!({"text": token}));
                ui.close();
            }
        }
    });
}

// ---------------------------------------------------------------- View

/// View menu: navigation, display, animation and the workspace.
pub(crate) fn view(app: &mut RustGisApp, ui: &mut Ui) {
    let v = app.session.map().view.clone();
    submenu_row(ui, "explore", tl!("Navigation"), |ui| {
        menu_item(ui, app, "zoom_world", "Zoom to the World", "map.zoomWorld", Value::Null);
        check(ui, app, v.navigator, "Navigator (Compass, Zoom Slider, Pan Pad)", "map.navigator", Value::Null);
        let mag = app.map.magnifier;
        check(ui, app, mag, "Magnifier", "ui.magnifier", Value::Null);
        ui.separator();
        let fp = v.first_person;
        choice(ui, app, !fp, tl!("Planar Navigation"), "map.navigation", json!({"mode": "planar"}));
        choice(ui, app, fp, tl!("First-Person Navigation (W A S D)"), "map.navigation", json!({"mode": "firstPerson"}));
        ui.separator();
        let mode = app.session.map().popup_mode;
        submenu_row(ui, "popup", tl!("Identify"), |ui| {
            for m in rustgis_engine::map::PopupMode::ALL {
                choice(ui, app, mode == m, tl!(m.label()), "map.popupMode", json!({"mode": m.code()}));
            }
        });
        let link = app.session.project.link_views;
        check(ui, app, link, "Link Views (Maps Move Together)", "view.linkViews", Value::Null);
        let cursors = app.ws.link_cursors;
        check(ui, app, cursors, "Link Cursors", "ui.linkCursors", Value::Null);
    });
    submenu_row(ui, "map", tl!("Display"), |ui| {
        let gpu = app.map.gpu_enabled;
        check(ui, app, gpu, "GPU Rendering (Beta)", "ui.map.gpu", Value::Null);
        check(
            ui,
            app,
            v.fast,
            "Speed Display (No Antialiasing)",
            "map.displayType",
            json!({"mode": if v.fast { "quality" } else { "speed" }}),
        );
        check(ui, app, v.wireframe, "Wireframe", "map.drawingMode", json!({"mode": if v.wireframe { "standard" } else { "wireframe" }}));
        let on = v.terrain.is_some();
        let dem =
            app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| l.raster.is_some()).map(|l| l.name.clone());
        let p = match (on, dem) {
            (true, _) => json!({"off": true}),
            (false, Some(layer)) => json!({"layer": layer}),
            (false, None) => json!({}),
        };
        check(ui, app, on, "Terrain (Drape Over the Active DEM)", "map.terrain", p);
        submenu_row(ui, "eye", tl!("Color Vision"), |ui| {
            for c in rustgis_engine::map::view::ColorVision::ALL {
                choice(ui, app, v.color_vision == c, tl!(c.label()), "map.colorVision", json!({"mode": c.code()}));
            }
        });
        submenu_row(ui, "scale_range", tl!("View Clipping"), |ui| {
            let clip = v.clip_distance;
            choice(ui, app, clip.is_none(), tl!("None"), "map.clipping", json!({"mode": "none"}));
            for km in [100.0, 500.0, 1000.0, 3000.0] {
                let label = crate::measure_units::distance(km * 1000.0, app.ui.measurement_imperial);
                choice(ui, app, clip == Some(km * 1000.0), &label, "map.clipping", json!({"mode": "distance", "distance": km * 1000.0}));
            }
        });
        submenu_row(ui, "globe_view", tl!("Worldview"), |ui| crate::ribbon::worldview_choices(ui, app));
    });
    let on = app.ws.motion.on;
    check(ui, app, on, "Motion Studio (After Effects Style)", "ui.motionStudio", Value::Null);
    submenu_row(ui, "run", tl!("Animation"), |ui| {
        let n = app.session.map().animation.len();
        menu_item(ui, app, "bookmark", &crate::i18n::fmt("Add Keyframe ({n})", &[("n", &n.to_string())]), "animation.add", Value::Null);
        menu_item(ui, app, "delete", "Remove Last Keyframe", "animation.remove", Value::Null);
        let playing = app.ws.playing.is_some();
        check(ui, app, playing, "Play", "ui.animationPlay", Value::Null);
        menu_item(ui, app, "export", "Export Frames…", "ui.exportAnimation", Value::Null);
    });
    let catalog = app.ws.catalog_view;
    check(ui, app, catalog, "Browser View (Project Items in Place of the Map)", "ui.catalogView", Value::Null);
    let popups = app.ws.item_popups;
    check(ui, app, popups, "Item Pop-ups", "ui.itemPopups", Value::Null);
}

/// View › Panels: the ribbon's panes the dock list lacked.
pub(crate) fn panels(app: &mut RustGisApp, ui: &mut Ui) {
    for (pane, label, id) in [
        (RightPane::Annotation, "Annotate", "ui.pane.annotation"),
        (RightPane::Infographics, "Infographics", "ui.pane.infographics"),
        (RightPane::Profile, "Elevation Profile", "ui.pane.profile"),
        (RightPane::TimeSeries, "Time Series", "ui.pane.timeSeries"),
        (RightPane::Jobs, "Workflow Manager", "ui.pane.jobs"),
        (RightPane::Shares, "Shares (Jobs)", "ui.pane.shares"),
        (RightPane::Report, "Report", "ui.pane.report"),
        (RightPane::Presentation, "Presentation", "ui.pane.presentation"),
        (RightPane::Design, "Data Design (Subtypes, Relationships)", "ui.pane.design"),
        (RightPane::Diagnostics, "Diagnostic Monitor", "ui.pane.diagnostics"),
    ] {
        let on = pane_on(app, pane);
        check(ui, app, on, label, id, Value::Null);
    }
}

// ---------------------------------------------------------------- Layer

/// Layer › Add Layer: what the ribbon's Add Data menu has besides.
pub(crate) fn add_layer(app: &mut RustGisApp, ui: &mut Ui) {
    menu_item(ui, app, "add_data", "Add CAD Drawing (DWG, DXF)…", "ui.addDxf", Value::Null);
    submenu_row(ui, "add_data", tl!("Sample Data"), |ui| crate::ribbon::sample_data_gallery(ui, app));
    submenu_row(ui, "add_data", tl!("New Layer From Template"), |ui| crate::ribbon::layer_templates_gallery(ui, app));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let ask = app.ui.ask_layers;
        check(ui, app, ask, "Ask Which Layers to Add", "ui.askLayers", json!({"on": !ask}));
    }
}

/// Layer menu: the ribbon's Layer tabs' tools for the selected layer.
pub(crate) fn layer(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(layer) = meta(app) else { return };
    check(ui, app, layer.visible, "Visible", "layer.visibility", Value::Null);
    menu_item(ui, app, "copy_path", "Copy Layer Path", "ui.copyPath", Value::Null);
    #[cfg(not(target_arch = "wasm32"))]
    if app.session.active_layer.and_then(|id| app.session.map().layer(id)).is_some_and(crate::reloaddata::supported) {
        menu_item(ui, app, "reload", "Reload Data", "ui.reloadData", Value::Null);
    }
    submenu_row(ui, "contrast", tl!("Drawing"), |ui| {
        check(
            ui,
            app,
            layer.swiped,
            "Swipe (Compare With What's Beneath)",
            "layer.swipe",
            if layer.swiped { json!({"off": true}) } else { json!({"position": 0.5}) },
        );
        menu_item(ui, app, "up", "Raise Drawing Priority", "layer.priority", json!({"value": layer.priority + 1}));
        if layer.polygon {
            if layer.no_fill {
                menu_item(ui, app, "single", "Restore Fill", "layer.restoreFill", Value::Null);
            } else {
                menu_item(ui, app, "single", "No Fill (Outlines Only)", "layer.noFill", Value::Null);
            }
        }
        submenu_row(ui, "filter", tl!("Display Filters"), |ui| {
            let input_label =
                ui.label(egui::RichText::new(tl!("Below 1:5,000,000 show everything; beyond it only what matches:")).small().weak());
            let id = egui::Id::unique("qgis_display_filters_where");
            let data = app.session.active_layer.and_then(|i| app.session.map().layer(i)).map(|l| &l.dataset);
            crate::exprcomplete::expr_edit(ui, id, &mut app.forms.expression, data, |e| {
                e.hint_text("pop_max > 1000000").desired_width(220.0)
            })
            .labelled_by(input_label.id);
            if ui.button(tl!("Set Filter")).clicked() {
                let w = app.forms.expression.trim().to_string();
                let _ = app.run("layer.displayFilters", json!({"filters": [{"name": "Small scales", "maxScale": 5_000_000, "where": w}]}));
                ui.close();
            }
            if ui.button(tl!("Clear Filters")).clicked() {
                let _ = app.run("layer.displayFilters", json!({"filters": []}));
                ui.close();
            }
        });
    });
    submenu_row(ui, "symbology", tl!("Styles"), |ui| {
        let styles: Vec<(String, String)> =
            app.session.project.styles.iter().map(|t| (t.name.clone(), t.geometry.label().to_string())).collect();
        if styles.is_empty() {
            ui.label(egui::RichText::new(tl!("No styles yet")).weak());
        }
        for (n, g) in styles {
            menu_item(ui, app, "symbology", &format!("{n} ({})", tl!(&g)), "style.apply", json!({"name": n}));
        }
        ui.separator();
        menu_item(ui, app, "symbology", "New Style From Layer", "style.new", Value::Null);
        menu_item(ui, app, "open", "Add Style File…", "ui.openItem", json!({"kind": "styles"}));
    });
    submenu_row(ui, "history", tl!("Data"), |ui| {
        check(ui, app, layer.archived, "Archive (Keep Every Edit)", "data.archive", json!({"on": !layer.archived}));
        let rels: Vec<String> = app.session.map().editing.relationships.iter().map(|r| r.name.clone()).collect();
        submenu_row(ui, "select_loc", tl!("Select Related Rows"), |ui| {
            if rels.is_empty() {
                ui.label(egui::RichText::new(tl!("No relationships yet")).weak());
            }
            for r in rels {
                menu_item(ui, app, "select_loc", &r, "data.related", json!({"name": r}));
            }
        });
        menu_item(ui, app, "unique", "Subtypes and Relationships…", "ui.pane.design", Value::Null);
    });
}

/// What [`layer`] needs to know of the selected layer, copied so the app can be changed.
struct LayerMeta {
    visible: bool,
    swiped: bool,
    priority: i32,
    polygon: bool,
    no_fill: bool,
    archived: bool,
}

fn meta(app: &RustGisApp) -> Option<LayerMeta> {
    let m = app.session.map();
    let l = app.session.active_layer.and_then(|id| m.layer(id))?;
    Some(LayerMeta {
        visible: l.visible,
        swiped: m.swipe.is_some_and(|(id, _)| id == l.id),
        priority: l.priority,
        polygon: l.geometry_type() == rustgis_engine::data::GeometryType::Polygon,
        no_fill: l.no_fill.is_some(),
        archived: l.design.archive.is_some(),
    })
}

// ---------------------------------------------------------------- Raster

/// Raster menu: the ribbon's raster tools the Processing algorithms leave out.
pub(crate) fn raster(app: &mut RustGisApp, ui: &mut Ui) {
    let painting = app.ui.raster_paint.on;
    if ui
        .button(if painting { tl!("Stop Raster Paint") } else { tl!("Raster Paint…") })
        .on_hover_text(tl!("Brushes on the map for the chosen raster: paint a value, erase, blur, sharpen"))
        .clicked()
    {
        crate::rasterpaint::toggle(app);
        ui.close();
    }
    submenu_row(ui, "polygon_layer", tl!("Raster to Vector"), |ui| vectorize_menu(app, ui));
    menu_item(ui, app, "relief", "Landscape Sketch…", "ui.mapCrafts", json!({"tab": "landscape"}));
    submenu_row(ui, "relief", tl!("Raster Analysis"), |ui| {
        menu_item(ui, app, "relief", "Raster Functions", "ui.pane.workflows", json!({"section": "rasterFunctions"}));
        menu_item(ui, app, "relief", "Suitability Modeler", "ui.pane.workflows", json!({"section": "suitability"}));
        menu_item(ui, app, "relief", "Viewshed and Visibility", "ui.pane.workflows", json!({"section": "visibility"}));
        menu_item(ui, app, "relief", "Interpolation", "ui.pane.workflows", json!({"section": "interpolate"}));
    });
    let rotation =
        app.session.active_layer.and_then(|id| app.session.map().layer(id)).and_then(|l| l.raster.as_ref().map(|r| r.style.rotation));
    if let Some(rotation) = rotation {
        ui.horizontal(|ui| {
            let mut a = rotation;
            let r = ui.add(egui::DragValue::new(&mut a).update_while_editing(false).range(0.0..=359.0).speed(1.0).suffix("°"));
            ui.label(tl!("Rotation"));
            if (r.drag_stopped() || (r.changed() && !r.dragged())) && a != rotation {
                let _ = app.run("raster.rotation", json!({"angle": a}));
            }
        });
        menu_item(ui, app, "export_layer", "Export Raster…", "ui.exportRaster", Value::Null);
    }
    ui.separator();
}

/// The Geometry Tools menu's settings, kept while the app runs.
#[derive(Clone)]
struct GeometryOpts {
    size: f64,
    hexagon: bool,
    count: u32,
    per_feature: bool,
    every: f64,
    iterations: u32,
}

impl Default for GeometryOpts {
    fn default() -> Self {
        GeometryOpts { size: 1000.0, hexagon: false, count: 100, per_feature: false, every: 100.0, iterations: 2 }
    }
}

/// Vector › Geometry Tools: a grid over the layer chosen in the Layers panel, Thiessen polygons
/// of its points, random points in its polygons, its multipart features split, its lines
/// densified or smoothed.
pub(crate) fn geometry_tools(app: &mut RustGisApp, ui: &mut Ui) {
    submenu_row(ui, "polygon_layer", tl!("Geometry Tools"), |ui| {
        ui.set_min_width(290.0);
        let layer = app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| !l.is_raster()).map(|l| l.name.clone());
        let Some(layer) = layer else {
            ui.label(egui::RichText::new(tl!("Select a vector layer in the Layers panel first.")).weak());
            return;
        };
        let id = egui::Id::unique("qgis_geometry_tools_options");
        let mut o: GeometryOpts = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
        ui.label(egui::RichText::new(crate::i18n::fmt("Layer: {name}", &[("name", &layer)])).strong());
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tl!("Cell size"));
            ui.add(egui::DragValue::new(&mut o.size).range(1.0..=1_000_000.0).speed(10.0).suffix(" m"));
            ui.checkbox(&mut o.hexagon, tl!("Hexagons"));
        });
        let shape = if o.hexagon { "hexagon" } else { "square" };
        menu_item(
            ui,
            app,
            "polygon_layer",
            "Create Grid Over the Layer",
            "analysis.grid",
            json!({"layer": layer, "size": o.size, "shape": shape}),
        );
        menu_item(ui, app, "polygon_layer", "Thiessen (Voronoi) Polygons", "analysis.voronoi", json!({"layer": layer}));
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tl!("Points"));
            ui.add(egui::DragValue::new(&mut o.count).range(1..=100_000));
            ui.checkbox(&mut o.per_feature, tl!("In each polygon"));
        });
        menu_item(
            ui,
            app,
            "point_layer",
            "Random Points in the Polygons",
            "analysis.randomPoints",
            json!({"layer": layer, "count": o.count, "perFeature": o.per_feature}),
        );
        ui.separator();
        menu_item(ui, app, "polygon_layer", "Multipart To Singlepart", "analysis.singleparts", json!({"layer": layer}));
        ui.horizontal(|ui| {
            ui.label(tl!("A vertex every"));
            ui.add(egui::DragValue::new(&mut o.every).range(0.1..=1_000_000.0).speed(5.0).suffix(" m"));
        });
        menu_item(ui, app, "line_layer", "Densify", "analysis.densify", json!({"layer": layer, "every": o.every}));
        ui.horizontal(|ui| {
            ui.label(tl!("Smoothing"));
            ui.add(egui::DragValue::new(&mut o.iterations).range(1..=5));
        });
        menu_item(
            ui,
            app,
            "line_layer",
            "Smooth Lines and Polygons",
            "analysis.smooth",
            json!({"layer": layer, "iterations": o.iterations}),
        );
        ui.ctx().data_mut(|d| d.insert_temp(id, o));
    });
}

/// The Raster to Vector menu's settings, kept while the app runs.
#[derive(Clone)]
struct VectorizeOpts {
    min_pixels: u32,
    use_threshold: bool,
    threshold: f64,
    dark: bool,
    simplify: f64,
    min_length: f64,
    every: u32,
}

impl Default for VectorizeOpts {
    fn default() -> Self {
        VectorizeOpts { min_pixels: 4, use_threshold: false, threshold: 128.0, dark: false, simplify: 0.8, min_length: 3.0, every: 1 }
    }
}

/// Raster to Vector: the raster chosen in the Layers panel as polygons (its regions), lines along
/// the middle of its line work (a scanned map's roads, rivers, boundaries), points or contours.
fn vectorize_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(290.0);
    let layer = app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| l.is_raster()).map(|l| l.name.clone());
    let Some(layer) = layer else {
        ui.label(egui::RichText::new(tl!("Select a raster in the Layers panel first.")).weak());
        return;
    };
    let id = egui::Id::unique("qgis_vectorize_options");
    let mut o: VectorizeOpts = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
    ui.label(egui::RichText::new(crate::i18n::fmt("Raster: {name}", &[("name", &layer)])).strong());
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tl!("Smallest region"));
        ui.add(egui::DragValue::new(&mut o.min_pixels).range(1..=100_000).suffix(tl!(" px")));
    });
    menu_item(ui, app, "polygon_layer", "Raster to Polygons", "raster.toPolygons", json!({"layer": layer, "minPixels": o.min_pixels}));
    ui.separator();
    ui.horizontal(|ui| {
        ui.checkbox(&mut o.use_threshold, tl!("Threshold"));
        ui.add_enabled(o.use_threshold, egui::DragValue::new(&mut o.threshold).speed(1.0));
    })
    .response
    .on_hover_text(tl!("Cells at or above it are line work; off: every cell that isn't 0"));
    ui.checkbox(&mut o.dark, tl!("Dark lines on a light scan"));
    ui.horizontal(|ui| {
        ui.label(tl!("Smooth"));
        ui.add(egui::DragValue::new(&mut o.simplify).range(0.0..=50.0).speed(0.1).suffix(tl!(" px")));
        ui.label(tl!("Shortest"));
        ui.add(egui::DragValue::new(&mut o.min_length).range(0.0..=10_000.0).speed(1.0).suffix(tl!(" px")));
    });
    let mut lines = json!({"layer": layer, "simplify": o.simplify, "minLength": o.min_length});
    if o.dark {
        // Dark ink: the cells at or below the threshold (half way, if none is set).
        lines["threshold"] = json!(if o.use_threshold { o.threshold } else { 128.0 });
        lines["below"] = json!(true);
    } else if o.use_threshold {
        lines["threshold"] = json!(o.threshold);
    }
    menu_item(ui, app, "line_layer", "Raster to Lines (Centerline)", "raster.toLines", lines);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tl!("One cell in"));
        ui.add(egui::DragValue::new(&mut o.every).range(1..=1000));
    });
    menu_item(ui, app, "point_layer", "Raster to Points", "raster.toPoints", json!({"layer": layer, "every": o.every}));
    menu_item(ui, app, "relief", "Contours", "raster.contours", json!({"layer": layer}));
    ui.ctx().data_mut(|d| d.insert_temp(id, o));
}

// ---------------------------------------------------------------- Processing

/// Processing menu: the environments, tasks and jobs.
pub(crate) fn processing(app: &mut RustGisApp, ui: &mut Ui) {
    menu_item(ui, app, "environments", "Environments (Extent, Mask, Cell Size)", "ui.pane.workflows", json!({"section": "environments"}));
    submenu_row(ui, "run", tl!("Tasks"), |ui| {
        let on = pane_on(app, RightPane::Tasks);
        check(ui, app, on, "Tasks Pane", "ui.pane.tasks", Value::Null);
        let record = if app.ws.recording.is_some() { "Stop Recording" } else { "Record Task" };
        menu_item(ui, app, "edit", record, "ui.taskRecord", json!({}));
        menu_item(ui, app, "history", "New Task From History", "task.new", json!({"name": "Workflow", "fromHistory": true}));
        menu_item(ui, app, "open", "Import Task…", "ui.openItem", json!({"kind": "task"}));
    });
    let jobs = pane_on(app, RightPane::Jobs);
    check(ui, app, jobs, "Workflow Manager", "ui.pane.jobs", Value::Null);
}

// ---------------------------------------------------------------- Settings and Help

/// Settings menu: the ribbon's Settings tab.
pub(crate) fn settings(app: &mut RustGisApp, ui: &mut Ui) {
    submenu_row(ui, "measure", tl!("Measurement Units"), |ui| {
        for (imperial, units, label) in [(false, "metric", "Metric"), (true, "imperial", "Imperial")] {
            choice(ui, app, app.ui.measurement_imperial == imperial, tl!(label), "ui.measurementUnits", json!({"units": units}));
        }
    });
    submenu_row(ui, "dark", tl!("Theme"), |ui| crate::ribbon::theme_choices(ui, app));
    submenu_row(ui, "zoom_full", tl!("Interface Scale"), |ui| crate::ribbon::scale_choices(ui, app));
    submenu_row(ui, "settings", tl!("Threads"), |ui| crate::ribbon::threads_choices(ui, app));
    submenu_row(ui, "save", tl!("Autosave"), |ui| crate::ribbon::autosave_choices(ui, app));
    let grids = app.ui.download_grids;
    check(ui, app, grids, "Download Datum Grids", "ui.datumGrids", json!({"on": !grids}));
    let sharp = app.ui.sharp_tiles;
    check(ui, app, sharp, "Sharp Tiles on HiDPI Displays", "ui.sharpTiles", json!({"on": !sharp}));
}

/// Settings › Interface: the phone's touch interface, where the shell has one.
pub(crate) fn interface(app: &mut RustGisApp, ui: &mut Ui) {
    if app.touch.is_some() {
        menu_item(ui, app, "phone", "Mobile (Touch) Interface", "ui.touchInterface", Value::Null);
    }
}

/// Help menu: the ribbon's Help tab.
pub(crate) fn help(app: &mut RustGisApp, ui: &mut Ui) {
    menu_item(ui, app, "search", "Command Search", "ui.commandSearch", Value::Null);
    let diag = pane_on(app, RightPane::Diagnostics);
    check(ui, app, diag, "Diagnostic Monitor", "ui.pane.diagnostics", Value::Null);
    menu_item(ui, app, "message_log", "Report a Problem…", "ui.reportProblem", Value::Null);
}

/// View › Spatial Bookmarks: remove one.
pub(crate) fn bookmarks(app: &mut RustGisApp, ui: &mut Ui) {
    let names: Vec<String> = app.session.map().bookmarks.iter().map(|b| b.name.clone()).collect();
    if names.is_empty() {
        return;
    }
    submenu_row(ui, "bookmark", tl!("Go to Bookmark"), |ui| {
        for n in &names {
            menu_item(ui, app, "bookmark", n, "bookmark.go", json!({"name": n}));
        }
    });
    submenu_row(ui, "delete", tl!("Remove Bookmark"), |ui| {
        for n in &names {
            menu_item(ui, app, "delete", n, "bookmark.remove", json!({"name": n}));
        }
    });
}

// ---------------------------------------------------------------- Layout designer

/// The layout designer's Add Item menu: the topographic sheet margin and its parts.
pub(crate) fn layout_topographic(app: &mut RustGisApp, ui: &mut Ui, li: usize) {
    let lang = if crate::khdata::khmer() { "km" } else { "en" };
    let key = egui::Id::unique("qgis-topo-sheet");
    let mut sheet: String = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    let mut label: String = ui.data(|d| d.get_temp(key.with("label"))).unwrap_or_default();
    submenu_row(ui, "legend", tl!("Topographic Sheet"), |ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Sheet number"));
            ui.add(egui::TextEdit::singleline(&mut sheet).hint_text("5933").desired_width(80.0));
        });
        if menu_row(ui, "legend", tl!("Lay Out the Margin"), "", true).clicked() {
            let mut p = json!({"layout": li, "lang": lang});
            if !sheet.trim().is_empty() {
                p["sheet"] = json!(sheet.trim());
            }
            run(app, "layout.topoSheet", p);
            ui.close();
        }
        if menu_row(ui, "north_arrow", tl!("Add Declination Diagram"), "", true).clicked() {
            run(app, "layout.declination", json!({"layout": li, "lang": lang}));
            ui.close();
        }
        if menu_row(ui, "graticule", tl!("Add Sheet Index"), "", !sheet.trim().is_empty()).clicked() {
            run(app, "layout.sheetIndex", json!({"layout": li, "center": sheet.trim(), "lang": lang}));
            ui.close();
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tl!("Label"));
            ui.add(egui::TextEdit::singleline(&mut label).desired_width(120.0));
        });
        let ok = !label.trim().is_empty();
        for (name, symbol) in [
            ("Legend Item: Road", json!({"kind": "line", "color": "#C0392B", "width": 0.8, "casing": "#000000"})),
            ("Legend Item: Track", json!({"kind": "line", "color": "#000000", "width": 0.35, "dash": [1.5, 1.0]})),
            ("Legend Item: River", json!({"kind": "line", "color": "#2E86C1", "width": 0.5})),
            ("Legend Item: Area", json!({"kind": "fill", "color": "#B9DDA8", "outline": "#4D7A3A"})),
            ("Legend Item: Point", json!({"kind": "point", "color": "#000000"})),
        ] {
            if menu_row(ui, "legend", tl!(name), "", ok).clicked() {
                run(app, "layout.legendItem", json!({"layout": li, "label": label.trim(), "symbol": symbol}));
                label.clear();
            }
        }
    });
    ui.data_mut(|d| {
        d.insert_temp(key, sheet);
        d.insert_temp(key.with("label"), label);
    });
}

/// The layout designer's Layout menu: the ribbon's Publish tab extras.
pub(crate) fn layout_extras(app: &mut RustGisApp, ui: &mut Ui, li: usize) {
    menu_item(ui, app, "copy", "Capture Layout to Clipboard", "ui.captureLayout", Value::Null);
    menu_item(ui, app, "redo", "Refresh Map Series", "layout.seriesRefresh", json!({"layout": li}));
}

fn run(app: &mut RustGisApp, id: &str, p: Value) {
    if let Err(e) = app.run(id, p) {
        app.session.notify(e, true);
    }
}
