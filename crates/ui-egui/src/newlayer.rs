//! Layer › Create Layer: an empty layer of the shape, coordinate system and fields asked for, in
//! the project or as a file of its own, ready to be drawn in.

use egui::{RichText, Ui, vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::Tokens;

/// What is typed in the New Layer window.
pub struct State {
    open: bool,
    name: String,
    /// `""` for the project, else a file's ending.
    format: &'static str,
    geometry: &'static str,
    crs: String,
    fields: Vec<(String, &'static str, String)>,
    /// (In the browser) the file is saved when the layer is made.
    save: bool,
    said: String,
}

impl Default for State {
    fn default() -> Self {
        State {
            open: false,
            name: String::new(),
            format: "",
            geometry: "polygon",
            crs: String::new(),
            fields: Vec::new(),
            save: true,
            said: String::new(),
        }
    }
}

/// Whether a file with nothing drawn in it yet keeps the layer's fields and kind of shape. The
/// others are written once there is something to write, with Save As.
fn holds_empty(format: &str, table: bool) -> bool {
    matches!(format, "shp" | "gpkg") || (table && format == "csv")
}

/// The formats a new layer is kept in, by the ending of its file.
const FORMATS: [(&str, &str); 9] = [
    ("", "In This Project"),
    ("shp", "Shapefile (.shp)"),
    ("gpkg", "GeoPackage (.gpkg)"),
    ("geojson", "GeoJSON (.geojson)"),
    ("parquet", "GeoParquet (.parquet)"),
    ("fgb", "FlatGeobuf (.fgb)"),
    ("kml", "KML (.kml)"),
    ("gpx", "GPX (.gpx)"),
    ("csv", "CSV (.csv)"),
];

const SHAPES: [(&str, &str); 4] = [("point", "Points"), ("line", "Lines"), ("polygon", "Polygons"), ("none", "No Shapes (a Table)")];

const TYPES: [(&str, &str); 6] = [
    ("text", "Text"),
    ("integer", "Whole Number"),
    ("double", "Decimal Number"),
    ("date", "Date"),
    ("datetime", "Date and Time"),
    ("boolean", "Yes or No"),
];

/// Fields often wanted together.
const SETS: [(&str, &[(&str, &str, &str)]); 5] = [
    ("Name and Notes", &[("name", "text", "Name"), ("notes", "text", "Notes")]),
    (
        "Rice Fields",
        &[
            ("plot_id", "text", "Plot"),
            ("farmer", "text", "Farmer"),
            ("variety", "text", "Variety"),
            ("planted", "date", "Planted"),
            ("area_ha", "double", "Area (ha)"),
        ],
    ),
    ("Training Areas", &[("class", "text", "Class"), ("class_id", "integer", "Class number"), ("source", "text", "Seen in")]),
    (
        "Field Visit",
        &[("visited", "date", "Date"), ("observer", "text", "Observer"), ("what", "text", "What was seen"), ("photo", "text", "Photo")],
    ),
    (
        "Land Use Parcels",
        &[
            ("parcel_no", "text", "Parcel"),
            ("land_use", "text", "Land use"),
            ("owner_type", "text", "Kind of owner"),
            ("area_m2", "double", "Area (m²)"),
        ],
    ),
];

/// The formats this app can write: the browser has neither SQLite nor temporary files.
fn formats(app: &RustGisApp) -> impl Iterator<Item = &'static (&'static str, &'static str)> + use<> {
    let web = app.services.download.is_some();
    FORMATS.iter().filter(move |f| !(web && matches!(f.0, "gpkg" | "fgb")))
}

/// The rows of Layer › Create Layer.
pub(crate) fn menu(app: &mut RustGisApp, ui: &mut Ui) {
    let all: Vec<_> = formats(app).copied().collect();
    for (ext, label) in all {
        let text = if ext.is_empty() {
            tl!("New Layer in This Project…").to_string()
        } else {
            crate::i18n::fmt("New {format}…", &[("format", label)])
        };
        if ui.button(text).clicked() {
            open(app, ext);
            ui.close();
        }
        if ext.is_empty() {
            ui.separator();
        }
    }
}

pub(crate) fn open(app: &mut RustGisApp, format: &'static str) {
    let crs = app
        .session
        .project
        .coordinate_system
        .map_or_else(|| "EPSG:4326".to_string(), |c| if c.epsg() == 0 { c.label() } else { format!("EPSG:{}", c.epsg()) });
    let st = &mut app.ui.new_layer;
    st.open = true;
    st.format = format;
    st.said.clear();
    // Longitude and latitude, which these hold alone.
    st.crs = if matches!(format, "kml" | "gpx" | "geojson") { "EPSG:4326".into() } else { crs };
    if st.fields.is_empty() {
        st.fields = SETS[0].1.iter().map(|f| (f.0.to_string(), f.1, f.2.to_string())).collect();
    }
}

/// The New Layer window.
pub(crate) fn window(app: &mut RustGisApp, ctx: &egui::Context) {
    if !app.ui.new_layer.open {
        return;
    }
    let mut open = true;
    egui::Window::new(tl!("New Layer"))
        .id(egui::Id::unique("new_layer"))
        .open(&mut open)
        .collapsible(false)
        .default_width(430.0)
        .default_pos(ctx.content_rect().center() - vec2(215.0, 240.0))
        .show(ctx, |ui| body(app, ui));
    app.ui.new_layer.open &= open;
}

fn body(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let all: Vec<_> = formats(app).copied().collect();
    let recent = app.ui.recent_crs.clone();
    let web = app.services.download.is_some();
    let mut make = false;
    let st = &mut app.ui.new_layer;
    egui::Grid::new("new_layer_grid").num_columns(2).spacing(vec2(10.0, 7.0)).show(ui, |ui| {
        let l = ui.label(tl!("Name"));
        ui.add(egui::TextEdit::singleline(&mut st.name).hint_text(tl!("Rice fields 2026")).desired_width(270.0)).labelled_by(l.id);
        ui.end_row();
        ui.label(tl!("Kept as"));
        let now = all.iter().find(|f| f.0 == st.format).map_or("", |f| f.1);
        egui::ComboBox::from_id_salt("new_layer_format").selected_text(tl!(now)).width(200.0).show_ui(ui, |ui| {
            for (ext, label) in &all {
                ui.selectable_value(&mut st.format, ext, tl!(label));
            }
        });
        ui.end_row();
        ui.label(tl!("Shapes"));
        ui.horizontal(|ui| {
            for (id, label) in SHAPES {
                // Some files hold shapes alone.
                let can = id != "none" || !matches!(st.format, "shp" | "fgb" | "kml" | "gpx");
                if ui.add_enabled(can, egui::Button::selectable(st.geometry == id, tl!(label))).clicked() {
                    st.geometry = id;
                }
            }
        });
        ui.end_row();
        if st.geometry != "none" {
            ui.label(tl!("Coordinate system"));
            if matches!(st.format, "kml" | "gpx") {
                ui.label(RichText::new("WGS 84 (EPSG:4326)").color(t.text_dim));
            } else {
                ui.vertical(|ui| {
                    crate::crspicker::crs_box(ui, "newLayer", &mut st.crs, &recent, crate::crspicker::Offer::All, 270.0, "EPSG:32648", &t);
                    ui.horizontal(|ui| {
                        for (code, name) in [
                            ("EPSG:4326", "WGS 84"),
                            ("EPSG:32648", "UTM 48N"),
                            ("EPSG:32647", "UTM 47N"),
                            ("EPSG:3148", "Indian 1960 / 48N"),
                        ] {
                            if ui.add(egui::Button::selectable(st.crs == code, RichText::new(name).small()).small()).clicked() {
                                st.crs = code.to_string();
                            }
                        }
                    });
                });
            }
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!("Fields")).strong());
        ui.menu_button(tl!("Ready Sets ▾"), |ui| {
            for (name, set) in SETS {
                if ui.button(tl!(name)).clicked() {
                    st.fields = set.iter().map(|f| (f.0.to_string(), f.1, f.2.to_string())).collect();
                    ui.close();
                }
            }
        });
        if ui.small_button("+").on_hover_text(tl!("Add a field")).clicked() {
            st.fields.push((String::new(), "text", String::new()));
        }
    });
    let mut gone = None;
    let mut up = None;
    egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
        egui::Grid::new("new_layer_fields").num_columns(4).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
            for (i, (name, kind, alias)) in st.fields.iter_mut().enumerate() {
                // A Shapefile's field names are ten letters at most.
                let long = st.format == "shp" && name.len() > 10;
                let edit = egui::TextEdit::singleline(name).hint_text(tl!("name"));
                let r = ui.add_sized(vec2(120.0, 20.0), if long { edit.text_color(t.red) } else { edit });
                if long {
                    r.on_hover_text(tl!("A Shapefile keeps the first 10 letters of a field's name"));
                }
                let label = TYPES.iter().find(|x| x.0 == *kind).map_or("", |x| x.1);
                egui::ComboBox::from_id_salt(("new_layer_type", i)).selected_text(tl!(label)).width(120.0).show_ui(ui, |ui| {
                    for (id, label) in TYPES {
                        ui.selectable_value(kind, id, tl!(label));
                    }
                });
                ui.add_sized(vec2(120.0, 20.0), egui::TextEdit::singleline(alias).hint_text(tl!("shown as")));
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("▲").small()).clicked() {
                        up = Some(i);
                    }
                    if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                        gone = Some(i);
                    }
                });
                ui.end_row();
            }
        });
    });
    if let Some(i) = gone {
        st.fields.remove(i);
    } else if let Some(i) = up {
        st.fields.swap(i, i - 1);
    }
    if !st.format.is_empty() && !holds_empty(st.format, st.geometry == "none") {
        ui.label(RichText::new(tl!("Draw first: Layer, Save As… then writes the file")).small().color(t.text_dim));
    } else if web && !st.format.is_empty() {
        ui.checkbox(&mut st.save, tl!("Download the empty file now"))
            .on_hover_text(tl!("The layer is drawn in here either way: Layer, Save As… writes the file with what you drew"));
    }
    if !st.said.is_empty() {
        ui.label(RichText::new(&st.said).color(t.red));
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let ready = !st.name.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new(RichText::new(tl!("Create")).color(t.on_accent)).fill(t.accent)).clicked() {
            make = true;
        }
        if ui.button(tl!("Cancel")).clicked() {
            st.open = false;
        }
    });
    if make {
        match create(app) {
            Ok(()) => app.ui.new_layer.open = false,
            Err(e) => app.ui.new_layer.said = e,
        }
    }
}

/// Makes the layer, writes its file where it has one, and turns editing on.
fn create(app: &mut RustGisApp) -> Result<(), String> {
    let st = &app.ui.new_layer;
    let fields: Vec<Value> = st
        .fields
        .iter()
        .filter(|f| !f.0.trim().is_empty())
        .map(|(n, k, a)| json!({"name": n.trim(), "type": k, "alias": a.trim()}))
        .collect();
    let (name, format, geometry, save) = (st.name.trim().to_string(), st.format, st.geometry, st.save);
    let crs = if matches!(format, "kml" | "gpx") { "EPSG:4326".to_string() } else { st.crs.trim().to_string() };
    let made = app.run("layer.create", json!({"name": name, "geometry": geometry, "crs": crs, "fields": fields}))?;
    let table = geometry == "none";
    if !format.is_empty() && holds_empty(format, table) {
        let (command, key) = if table { ("share.exportTable", "table") } else { ("share.exportLayer", "layer") };
        let id = made[key].clone();
        if app.services.download.is_some() {
            if save {
                app.run(if table { "ui.exportTable" } else { "ui.exportLayer" }, json!({key: id, "format": format}))?;
            }
        } else if let Some(path) = crate::dialogs::pick_save(&format!("{name}.{format}"), &[format], tl!("New Layer")) {
            app.run(command, json!({key: id, "path": path}))?;
            // The file's own layer in the first one's place.
            let add = if format == "gpkg" { "gpkg.addLayer" } else { "layer.addData" };
            if !table && app.run(add, json!({"path": path, "name": name})).is_ok() {
                let _ = app.run("layer.remove", json!({"layer": id}));
            }
        }
    }
    if !table && !app.session.map().editing.settings.enabled {
        let _ = app.run("edit.enable", Value::Null);
    }
    app.session.notify(crate::i18n::fmt("{name} is ready: draw in it with the drawing tools", &[("name", &name)]), false);
    Ok(())
}
