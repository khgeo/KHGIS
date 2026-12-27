//! What Export Features asks beside the format: the file's name and coordinate system, which
//! features and fields go in it, their shape, how a CSV is written, and whether the file is added
//! to the map. And Filter…, a layer's definition query written in the Expression Builder.

use egui::{Id, Ui};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::exprbuilder::{self, Step};
use crate::theme::Tokens;

/// The keys of `ui.exportLayer` handed to `share.exportLayer` as they are.
pub(crate) const PASSED: [&str; 12] =
    ["mode", "tableName", "crs", "selected", "filter", "extent", "fields", "aliases", "geometry", "nameField", "separator", "forExcel"];

/// The formats written in the coordinate system asked for; the others are longitude/latitude.
const WITH_CRS: [&str; 7] = ["gpkg", "parquet", "shp", "fgb", "csv", "dwg", "dxf"];

const FEATURES: [(&str, &str); 3] = [("all", "All features"), ("selected", "Selected features"), ("view", "Features on the map now")];
const SHAPES: [(&str, &str); 4] =
    [("asIs", "As they are"), ("points", "A point in each"), ("none", "None, the table alone"), ("wkt", "As text (WKT)")];
const SEPARATORS: [(&str, &str); 4] = [("comma", "Comma ,"), ("semicolon", "Semicolon ;"), ("tab", "Tab"), ("pipe", "Pipe |")];

/// The options as they are set in the dialog.
#[derive(Clone, Default)]
pub struct Form {
    /// The file's name, without its extension.
    pub name: String,
    crs: String,
    features: &'static str,
    filter: String,
    /// The layer's fields, each with whether it is written.
    fields: Vec<(String, bool)>,
    aliases: bool,
    shape: &'static str,
    name_field: String,
    separator: &'static str,
    excel: bool,
    pub add: bool,
}

impl Form {
    /// For layer `l`: its selected features, when it has any.
    pub(crate) fn of(l: &rustgis_engine::map::Layer) -> Form {
        Form {
            name: l.name.clone(),
            features: if l.selection.is_empty() { "all" } else { "selected" },
            fields: l.dataset.fields.iter().map(|f| (f.name.clone(), true)).collect(),
            shape: "asIs",
            separator: "comma",
            excel: true,
            ..Form::default()
        }
    }

    /// The options, as `ui.exportLayer` takes them, for a file of type `ext`: only those set to
    /// other than what is written anyway.
    pub(crate) fn params(&self, ext: &str, p: &mut Value) {
        if !self.name.trim().is_empty() {
            p["fileName"] = json!(self.name.trim());
        }
        if WITH_CRS.contains(&ext) && !self.crs.trim().is_empty() {
            p["crs"] = json!(self.crs.trim());
        }
        match self.features {
            "selected" => p["selected"] = json!(true),
            "view" => p["extent"] = json!("view"),
            _ => {}
        }
        if !self.filter.trim().is_empty() {
            p["filter"] = json!(self.filter.trim());
        }
        // A drawing holds shapes, not a table.
        if !matches!(ext, "dwg" | "dxf") {
            if self.fields.iter().any(|(_, on)| !on) {
                let kept: Vec<&str> = self.fields.iter().filter(|(_, on)| *on).map(|(n, _)| n.as_str()).collect();
                p["fields"] = json!(kept);
            }
            if self.aliases {
                p["aliases"] = json!(true);
            }
        }
        if shapes(ext).any(|(s, _)| s == self.shape) && self.shape != "asIs" {
            p["geometry"] = json!(self.shape);
        }
        if matches!(ext, "kml" | "kmz" | "gpx") && !self.name_field.is_empty() {
            p["nameField"] = json!(self.name_field);
        }
        if ext == "csv" {
            if self.separator != "comma" {
                p["separator"] = json!(self.separator);
            }
            if self.excel {
                p["forExcel"] = json!(true);
            }
        }
        if self.add {
            p["addToMap"] = json!(true);
        }
    }
}

fn shapes(ext: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let table = matches!(ext, "csv" | "geojson" | "parquet" | "gpkg");
    let csv = ext == "csv";
    SHAPES.into_iter().filter(move |(s, _)| (*s != "none" || table) && (*s != "wkt" || csv))
}

/// A drop-down of `choices` (value, label) for `on`, `label`ed beside it.
fn choice(ui: &mut Ui, label: &str, on: &mut &'static str, choices: impl Iterator<Item = (&'static str, String)>) {
    let choices: Vec<(&'static str, String)> = choices.collect();
    // What was chosen for another format, this one hasn't.
    if !choices.iter().any(|(v, _)| v == on)
        && let Some((v, _)) = choices.first()
    {
        *on = v;
    }
    let l = ui.label(tl_raw!(label));
    let shown = choices.iter().find(|(v, _)| v == on).map(|(_, l)| l.clone()).unwrap_or_default();
    egui::ComboBox::from_id_salt(("export_choice", label))
        .selected_text(shown)
        .width(220.0)
        .show_ui(ui, |ui| {
            for (v, label) in choices {
                ui.selectable_value(on, v, label);
            }
        })
        .response
        .labelled_by(l.id);
    ui.end_row();
}

/// The rows of the dialog's grid under Format, for a file of type `ext`; `existing` when it goes
/// into a file that is there already.
pub(crate) fn rows(app: &mut RustGisApp, ui: &mut Ui, ext: &str, existing: bool) {
    let recent = app.ui.recent_crs.clone();
    let (map, form) = (app.session.map(), &mut app.dialogs.export);
    let Some(l) = app.dialogs.export_layer.and_then(|(id, _)| map.layer(id)) else { return };
    if !existing {
        let r = ui.label(tl!("File name"));
        ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(220.0)).labelled_by(r.id);
        ui.end_row();
    }
    if WITH_CRS.contains(&ext) {
        let r = ui.label(tl!("Coordinate system"));
        // Blank writes what the format takes by itself: the hint says which.
        let own = if ext == "csv" { "EPSG:4326".into() } else { l.dataset.coord_crs().label() };
        let t = Tokens::get(ui.ctx());
        let (e, _) = crate::crspicker::crs_box(ui, "exportLayer", &mut form.crs, &recent, crate::crspicker::Offer::All, 220.0, &own, &t);
        e.labelled_by(r.id);
        ui.end_row();
    }
    let (all, selected) = (l.dataset.features.len(), l.selection.len());
    let counted = |v: &str, label: &str| match v {
        "all" if l.definition_query.is_some() => tl!("Features the layer's filter shows").to_string(),
        "all" if !l.is_streamed() => format!("{} ({all})", tl_raw!(label)),
        "selected" => format!("{} ({selected})", tl_raw!(label)),
        _ => tl_raw!(label).to_string(),
    };
    let offered = FEATURES.into_iter().filter(|(v, _)| *v != "selected" || selected > 0);
    choice(ui, "Features", &mut form.features, offered.map(|(v, label)| (v, counted(v, label))));
    let r = ui.label(tl!("Filter"));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let id = Id::unique("export_filter");
        crate::exprcomplete::expr_edit(ui, id, &mut form.filter, Some(&l.dataset), |edit| {
            edit.hint_text(tl!("Expression")).desired_width(194.0)
        })
        .labelled_by(r.id);
        if let Some(text) = exprbuilder::button(ui, id, &form.filter, Some(&l.dataset)) {
            form.filter = text;
        }
    });
    ui.end_row();
    if !matches!(ext, "dwg" | "dxf") && !form.fields.is_empty() {
        fields(ui, form);
    }
    if !matches!(ext, "dwg" | "dxf") {
        choice(ui, "Shapes", &mut form.shape, shapes(ext).map(|(v, label)| (v, tl_raw!(label).to_string())));
    }
    match ext {
        "csv" => {
            choice(ui, "Separator", &mut form.separator, SEPARATORS.into_iter().map(|(v, label)| (v, tl_raw!(label).to_string())));
            ui.label("");
            ui.checkbox(&mut form.excel, tl!("Khmer text opens in Excel"));
            ui.end_row();
        }
        "kml" | "kmz" | "gpx" => {
            let r = ui.label(tl!("Name places by"));
            let own = rustgis_engine::data::io::name_field(&l.dataset).and_then(|i| l.dataset.fields.get(i)).map(|f| f.name.clone());
            let shown = if form.name_field.is_empty() { own.unwrap_or_else(|| tl!("(none)").to_string()) } else { form.name_field.clone() };
            egui::ComboBox::from_id_salt("export_name_field")
                .selected_text(shown)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for f in &l.dataset.fields {
                        ui.selectable_value(&mut form.name_field, f.name.clone(), &f.name);
                    }
                })
                .response
                .labelled_by(r.id);
            ui.end_row();
        }
        _ => {}
    }
}

/// The Fields row: how many are written, and a menu with a tick for each.
fn fields(ui: &mut Ui, form: &mut Form) {
    let r = ui.label(tl!("Fields"));
    let (on, n) = (form.fields.iter().filter(|(_, on)| *on).count(), form.fields.len());
    let shown = if on == n {
        crate::i18n::fmt("All {n} fields", &[("n", &n.to_string())])
    } else {
        crate::i18n::fmt("{count} of {n} fields", &[("count", &on.to_string()), ("n", &n.to_string())])
    };
    egui::ComboBox::from_id_salt("export_fields")
        .selected_text(shown)
        .width(220.0)
        .height(260.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.horizontal(|ui| {
                for (label, to) in [("All", true), ("None", false)] {
                    if ui.small_button(tl!(label)).clicked() {
                        form.fields.iter_mut().for_each(|(_, on)| *on = to);
                    }
                }
            });
            for (name, on) in &mut form.fields {
                ui.checkbox(on, name.as_str());
            }
            ui.separator();
            ui.checkbox(&mut form.aliases, tl!("Use the display names"));
        })
        .response
        .labelled_by(r.id);
    ui.end_row();
}

/// The file `ui.exportLayer` offers: the name given in the dialog, else `suggested`.
pub(crate) fn file_name(p: &Value, suggested: String, ext: &str) -> String {
    let Some(name) = p.get("fileName").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) else { return suggested };
    let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let end = format!(".{ext}");
    if name.to_lowercase().ends_with(&end) { name } else { format!("{name}{end}") }
}

/// `args` with the options `p` gives.
pub(crate) fn pass(p: &Value, args: &mut Value) {
    for key in PASSED {
        if let Some(v) = p.get(key) {
            args[key] = v.clone();
        }
    }
}

/// A layer whose filter is being written: its id and instance, and whether the builder has yet to
/// open for it.
pub struct Filtering {
    layer: u32,
    instance: u64,
    opening: bool,
}

/// Opens the filter of the layer `p` names (the active one) in the Expression Builder
/// (`ui.layerFilter`).
pub(crate) fn filter(app: &mut RustGisApp, p: &Value) -> Result<(), String> {
    let layer = app.session.layer_id(p)?;
    let l = app.session.map().layer(layer).filter(|l| !l.is_raster()).ok_or_else(|| tl!("Select a feature layer first").to_string())?;
    app.ui.filtering = Some(Filtering { layer, instance: l.instance_id(), opening: true });
    Ok(())
}

fn filter_id() -> Id {
    Id::unique("layer_filter")
}

/// Draws the filter being written, and sets it with OK: called every frame.
pub(crate) fn filter_window(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(f) = &mut app.ui.filtering else { return };
    let (id, instance, opening) = (f.layer, f.instance, std::mem::take(&mut f.opening));
    let step = match app.session.map().layer(id).filter(|l| l.instance_id() == instance) {
        Some(l) if opening => {
            exprbuilder::open(ctx, filter_id(), l.definition_query.as_deref().unwrap_or_default(), Some(l.name.clone()));
            Step::Open
        }
        Some(l) => exprbuilder::step(ctx, filter_id(), ctx.cumulative_pass_nr(), Some(&l.dataset)),
        None => Step::Closed,
    };
    if matches!(step, Step::Open) {
        return;
    }
    app.ui.filtering = None;
    if let Step::Done(Some(text)) = step {
        set_filter(app, id, &text);
    }
}

/// Gives layer `id` the filter `text`, or none when it is empty.
pub(crate) fn set_filter(app: &mut RustGisApp, id: u32, text: &str) {
    if let Err(e) = app.run_by_user("layer.definitionQuery", json!({"layer": id, "where": text})) {
        app.session.notify(e, true);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use crate::RustGisApp;

    type Files = Arc<Mutex<Vec<(String, Arc<Vec<u8>>)>>>;

    fn web() -> (RustGisApp, Files) {
        let files = Files::default();
        let taken = files.clone();
        let download = move |name: &str, bytes: Arc<Vec<u8>>| {
            taken.lock().unwrap().push((name.to_string(), bytes));
            Ok(())
        };
        let mut app = RustGisApp::with_sample().with_services(crate::Services { download: Some(Box::new(download)), ..Default::default() });
        let city = |x: f64, name: &str, pop: i64| json!({"type": "Feature", "properties": {"name": name, "code": "k", "pop_max": pop}, "geometry": {"type": "Point", "coordinates": [x, 11.5]}});
        let towns = json!({"type": "FeatureCollection", "features": [city(104.9, "ភ្នំពេញ", 9_000_000), city(103.8, "Siem Reap", 200_000), city(105.0, "Big", 6_000_000)]});
        app.run("layer.addDataText", json!({"fileName": "t.geojson", "text": towns.to_string(), "name": "Towns"})).unwrap();
        app.session.active_layer = app.session.map().layer_by_name("Towns").map(|l| l.id);
        (app, files)
    }

    fn shown(app: RustGisApp) -> egui_kittest::Harness<'static, RustGisApp> {
        egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_max_steps(64).build_ui_state(
            |ui, app: &mut RustGisApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        )
    }

    /// The options set in the dialog reach the file, and the file is added to the map.
    #[test]
    fn export_features_writes_what_is_picked_and_adds_it() {
        let (mut app, files) = web();
        app.run("ui.exportLayer", json!({})).unwrap();
        app.dialogs.mode = "csv";
        let form = &mut app.dialogs.export;
        form.name = "big / cities".into();
        form.filter = "pop_max > 5000000".into();
        form.add = true;
        for (name, on) in &mut form.fields {
            *on = matches!(name.as_str(), "name" | "pop_max");
        }
        let layers = app.session.map().layers.len();
        let mut h = shown(app);
        h.run_steps(4);
        h.get_by_label("Download").click();
        h.run_steps(4);
        assert_eq!(h.state().dialogs.error, None);
        let (name, bytes) = files.lock().unwrap().pop().expect("a file");
        assert_eq!(name, "big _ cities.csv");
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.starts_with("\u{feff}longitude,latitude,name,pop_max"), "{}", text.lines().next().unwrap());
        assert!(text.contains("ភ្នំពេញ") && text.lines().count() == 3, "{text}");
        assert_eq!(h.state().session.map().layers.len(), layers + 1, "added to the map");
    }

    /// Filter… opens the builder on the layer's filter, and OK sets what is written there.
    #[test]
    fn a_layers_filter_is_written_in_the_builder() {
        let (mut app, _) = web();
        let id = app.session.active_layer.unwrap();
        app.run("ui.layerFilter", json!({"layer": id})).unwrap();
        let mut h = shown(app);
        h.run_steps(4);
        h.event(egui::Event::Text("pop_max > 5000000".into()));
        h.run_steps(4);
        h.get_by_label("OK").click();
        h.run_steps(4);
        let filter = |h: &egui_kittest::Harness<'_, RustGisApp>| h.state().session.map().layer(id).unwrap().definition_query.clone();
        assert_eq!(filter(&h).as_deref(), Some("pop_max > 5000000"));
        assert!(h.state().ui.filtering.is_none());
        super::set_filter(h.state_mut(), id, "");
        assert_eq!(filter(&h), None);
    }
}
