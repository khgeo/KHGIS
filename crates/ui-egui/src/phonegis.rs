//! The GIS lab on a phone (KHGIS Lite): data, the attribute table, geoprocessing tools with the
//! desktop's own forms, exercises that open each tool filled in, the map, and saving.

use egui::{RichText, Ui, Vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::phonelabs::{Want, big, chips, field_pick, fields, heading, layer_pick, layout_buttons, log, note, save_common};

/// Analysis, then the map made of it: the cartography steps (Symbols to Check) are the
/// cartography course's.
/// The basemap is chosen with the map's own Basemap button, in every lab.
/// The steps, as their chips say them, in their order: each with its step's number (the Map
/// Gallery, added after the others, comes fifth).
const STEPS: [(usize, &str); 10] = [
    (0, "1 Data"),
    (1, "2 Table"),
    (2, "3 Tools"),
    (3, "4 Exercises"),
    (9, "5 Map Gallery"),
    (4, "6 Symbols"),
    (5, "7 Labels"),
    (6, "8 Layout"),
    (7, "9 Check"),
    (8, "10 Save"),
];
/// The Symbols step's place in [`STEPS`].
pub(crate) const SYMBOLS: usize = 4;

/// The lab's choices.
#[derive(Default)]
pub struct State {
    pub step: usize,
    pub layer: String,
    pub field: String,
    pub query: String,
    /// The tool finder over every tool, in place of the course's list.
    pub all: bool,
    pub exercise: usize,
    pub log: Vec<(bool, String)>,
    /// The table cell being edited: its row and field.
    pub cell: Option<(usize, String)>,
    pub value: String,
    /// Add Field: its name and type (0 text, 1 whole number, 2 decimal, 3 date).
    pub new_field: String,
    pub new_type: usize,
    /// The field calculator: the field it fills and its expression.
    pub calc_field: String,
    pub expression: String,
    /// The field Delete Field takes away, once tapped a second time.
    pub doomed: String,
    pub confirm: bool,
    /// The table's order: a field and whether it goes from the largest down.
    pub sort: Option<(String, bool)>,
    /// The Map Gallery: the book's map types, one tap each.
    pub maps: crate::phonemaps::Gallery,
}

fn gis_log(app: &mut RustGisApp) -> &mut Vec<(bool, String)> {
    &mut app.ui.phone.gis.log
}

pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let items: Vec<(usize, &str)> = STEPS.iter().map(|(i, n)| (*i, tl!(n))).collect();
    if let Some(s) = chips(ui, &items, app.ui.phone.gis.step, true) {
        app.ui.phone.gis.step = s;
    }
    let step = app.ui.phone.gis.step;
    egui::ScrollArea::vertical().id_salt("phone_gis").auto_shrink([false, true]).show(ui, |ui| {
        match step {
            0 => crate::phonelabs::data_step(app, ui),
            1 => table(app, ui),
            2 => tools(app, ui),
            3 => exercises(app, ui),
            4 => {
                carto_layer(app);
                crate::phonelabs::symbols(app, ui);
            }
            5 => {
                carto_layer(app);
                crate::phonelabs::labels(app, ui);
            }
            6 => crate::phonelabs::layout(app, ui, crate::phonelabs::LayoutLab::Gis),
            7 => crate::phonelabs::check(app, ui),
            9 => crate::phonemaps::step(app, ui),
            _ => save(app, ui),
        }
        ui.add_space(6.0);
        log(ui, &app.ui.phone.gis.log);
    });
}

fn table(app: &mut RustGisApp, ui: &mut Ui) {
    heading(ui, tl!("Layer"));
    let mut layer = std::mem::take(&mut app.ui.phone.gis.layer);
    layer_pick(app, ui, &mut layer, Want::Vector);
    app.ui.phone.gis.layer = layer.clone();
    layer_table(app, ui, &layer);
}

/// The rows of a layer in the table's order: by the sort field (numbers as numbers), else as
/// stored.
fn sorted_rows(ds: &rustgis_engine::data::Dataset, sort: Option<&(String, bool)>) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..ds.features.len()).collect();
    if let Some((field, down)) = sort
        && let Some(k) = ds.fields.iter().position(|f| &f.name == field)
    {
        rows.sort_by(|&a, &b| {
            let (va, vb) = (ds.value(a, k), ds.value(b, k));
            let o = match (va.as_f64(), vb.as_f64()) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                _ => va.to_string().cmp(&vb.to_string()),
            };
            if *down { o.reverse() } else { o }
        });
    }
    rows
}

/// A layer's attribute table, as the GIS lab shows it: the rows (tap a heading to sort, a cell to
/// select its feature and change its value), editing, statistics, selecting by attributes,
/// zooming to the selection, and the table sent as CSV.
pub(crate) fn layer_table(app: &mut RustGisApp, ui: &mut Ui, layer: &str) {
    let layer = layer.to_string();
    let Some(l) = app.session.map().layer_by_name(&layer) else { return };
    let ds = &l.dataset;
    let n = ds.features.len();
    note(
        ui,
        &crate::i18n::fmt(
            "{n} features, {f} fields, {kind}",
            &[("n", &n.to_string()), ("f", &ds.fields.len().to_string()), ("kind", tl!(l.geometry_type().label()))],
        ),
    );
    // The first rows: a phone shows a few columns at a time, scrolled sideways.
    let shown = n.min(50);
    let names: Vec<String> = ds.fields.iter().map(|f| f.name.clone()).collect();
    let order = sorted_rows(ds, app.ui.phone.gis.sort.as_ref());
    let selected_rows: Vec<usize> = l.selection.to_vec();
    let rows: Vec<(usize, Vec<String>)> = order
        .iter()
        .take(shown)
        .map(|&r| (r, (0..names.len()).map(|k| ds.value(r, k).to_string().chars().take(28).collect()).collect()))
        .collect();
    // At least the headings and about five rows, even low in the panel, where the room left is
    // small (a scroll area would shrink to its 64-point least there).
    // Swiped by finger: bars over the cells would hide them.
    egui::ScrollArea::both()
        .id_salt(("phone_gis_table", &layer))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .min_scrolled_height(200.0)
        .max_height(300.0)
        .show(ui, |ui| {
            egui::Grid::new(("phone_gis_rows", &layer)).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("#").strong());
                // A heading tapped sorts by it; tapped again, the other way.
                for name in &names {
                    let mark = match &app.ui.phone.gis.sort {
                        Some((f, down)) if f == name => {
                            if *down {
                                " ▼"
                            } else {
                                " ▲"
                            }
                        }
                        _ => "",
                    };
                    if ui.add(egui::Button::new(RichText::new(format!("{name}{mark}")).strong()).frame(false)).clicked() {
                        let s = &mut app.ui.phone.gis.sort;
                        *s = match s.take() {
                            Some((f, false)) if &f == name => Some((f, true)),
                            Some((f, true)) if &f == name => None,
                            _ => Some((name.clone(), false)),
                        };
                    }
                }
                ui.end_row();
                // A cell tapped selects its feature on the map and opens for editing below.
                for (r, row) in &rows {
                    let r = *r;
                    let picked = selected_rows.contains(&r);
                    ui.label(RichText::new((r + 1).to_string()).weak().strong().color(if picked {
                        egui::Color32::from_rgb(0x00, 0xA0, 0xE0)
                    } else {
                        ui.visuals().weak_text_color()
                    }));
                    for (k, v) in row.iter().enumerate() {
                        let on = app.ui.phone.gis.cell.as_ref().is_some_and(|(cr, cf)| *cr == r && Some(cf) == names.get(k));
                        if ui.selectable_label(on || picked, v).clicked()
                            && let Some(name) = names.get(k)
                        {
                            let _ = app.run("select.rows", json!({"layer": layer, "rows": [r]}));
                            app.ui.phone.gis.cell = Some((r, name.clone()));
                            app.ui.phone.gis.value = app
                                .session
                                .map()
                                .layer_by_name(&layer)
                                .map(|l| l.dataset.value(r, k))
                                .filter(|v| !v.is_null())
                                .map(ToString::to_string)
                                .unwrap_or_default();
                        }
                    }
                    ui.end_row();
                }
            });
        });
    if n > shown {
        note(ui, &crate::i18n::fmt("The first {shown} of {n} rows.", &[("shown", &shown.to_string()), ("n", &n.to_string())]));
    }
    edit_table(app, ui, &layer);
    heading(ui, tl!("Statistics of a field"));
    let numeric = fields(app, &layer, true);
    let mut f = std::mem::take(&mut app.ui.phone.gis.field);
    field_pick(ui, &numeric, &mut f);
    app.ui.phone.gis.field = f.clone();
    if let Some(l) = app.session.map().layer_by_name(&layer)
        && let Some(k) = l.dataset.fields.iter().position(|x| x.name == f)
    {
        let vals: Vec<f64> =
            (0..l.dataset.features.len()).filter_map(|r| l.dataset.value(r, k).as_f64()).filter(|v| v.is_finite()).collect();
        if let Some(s) = stats(&vals) {
            egui::Grid::new("phone_gis_stats").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                for (label, v) in [
                    (tl!("Count"), s[0]),
                    (tl!("Sum"), s[1]),
                    (tl!("Mean"), s[2]),
                    (tl!("Minimum"), s[3]),
                    (tl!("Maximum"), s[4]),
                    (tl!("Standard deviation"), s[5]),
                ] {
                    ui.label(label);
                    ui.label(RichText::new(pretty(v)).strong());
                    ui.end_row();
                }
            });
        }
    }
    heading(ui, tl!("Select by attributes"));
    note(ui, tl!("A condition on the fields, as pop_est > 100000000 or continent = 'Asia'."));
    ui.add(
        egui::TextEdit::singleline(&mut app.ui.phone.gis.query)
            .desired_width(ui.available_width().min(360.0))
            .hint_text("pop_est > 100000000"),
    );
    let q = app.ui.phone.gis.query.trim().to_string();
    if big(ui, tl!("Select"), true, !q.is_empty()) {
        let p = json!({"layer": layer, "where": q, "mode": "new"});
        if crate::phonelabs::run(app, gis_log, "select.byAttributes", p).is_some() {
            let n = app.session.map().layer_by_name(&layer).map_or(0, |l| l.selection.len());
            app.ui.phone.gis.log.push((true, crate::i18n::fmt("{n} selected", &[("n", &n.to_string())])));
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new(tl!("Zoom to Layer")).min_size(Vec2::new(TALL2, TALL2))).clicked() {
            let _ = app.run("layer.zoomTo", json!({"layer": layer}));
        }
        let any = app.session.map().layer_by_name(&layer).is_some_and(|l| !l.selection.is_empty());
        if ui.add_enabled(any, egui::Button::new(tl!("Zoom to Selected")).min_size(Vec2::new(TALL2, TALL2))).clicked() {
            let _ = app.run("select.zoomTo", Value::Null);
        }
        if ui.add(egui::Button::new(tl!("Clear Selection")).min_size(Vec2::new(TALL2, TALL2))).clicked() {
            let _ = app.run("select.clear", Value::Null);
        }
        if ui.add(egui::Button::new(tl!("Send as CSV")).min_size(Vec2::new(TALL2, TALL2))).clicked() {
            share_csv(app, &layer);
        }
    });
}

/// A layer's table as CSV (with each feature's centre as lon and lat), through the phone's share
/// sheet, or downloaded.
fn share_csv(app: &mut RustGisApp, layer: &str) {
    let Some(l) = app.session.map().layer_by_name(layer) else { return };
    let ds = &l.dataset;
    let mut header: Vec<&str> = ds.fields.iter().map(|f| f.name.as_str()).collect();
    header.extend(["centre_lon", "centre_lat"]);
    let rows: Vec<Vec<String>> = (0..ds.features.len())
        .map(|r| {
            let mut row: Vec<String> = (0..ds.fields.len())
                .map(|k| {
                    let v = ds.value(r, k);
                    if v.is_null() { String::new() } else { v.to_string() }
                })
                .collect();
            let c = l.lonlat_cache().get(r).and_then(Option::as_ref).or(ds.features.geometry(r)).map(|g| g.extent().center());
            row.extend(c.map_or([String::new(), String::new()], |c| [format!("{:.7}", c.x), format!("{:.7}", c.y)]));
            row
        })
        .collect();
    // A byte-order mark, so Excel reads Khmer as UTF-8.
    let text = format!("\u{feff}{}", crate::rstools::csv(&header, &rows));
    let file = format!("{}.csv", rustgis_engine::qgispkg::title_file(layer));
    let bytes = std::sync::Arc::new(text.into_bytes());
    let shared = matches!(app.services.share_file.as_ref().map(|s| s(&file, bytes.clone())), Some(Ok(())));
    if !shared {
        app.download_bytes(&file, (*bytes).clone());
    }
}

const TALL2: f32 = 22.0;

/// Editing the table: a tapped cell's value, Add Field, the field calculator, Calculate Geometry,
/// Delete Field, deleting the selected features, and Undo.
fn edit_table(app: &mut RustGisApp, ui: &mut Ui, layer: &str) {
    heading(ui, tl!("Edit the Table"));
    let all = fields(app, layer, false);
    // The tapped cell.
    match app.ui.phone.gis.cell.clone() {
        Some((row, field)) if all.contains(&field) => {
            note(ui, &crate::i18n::fmt("Row {row}, field {field}:", &[("row", &(row + 1).to_string()), ("field", &field)]));
            ui.add(egui::TextEdit::singleline(&mut app.ui.phone.gis.value).desired_width(ui.available_width().min(360.0)));
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::Button::new(tl!("Set Value")).min_size(Vec2::new(TALL2 * 2.0, TALL2))).clicked() {
                    let text = app.ui.phone.gis.value.trim().to_string();
                    let value = if text.is_empty() { Value::Null } else { Value::String(text) };
                    let p = json!({"layer": layer, "row": row, "field": field, "value": value});
                    if crate::phonelabs::run(app, gis_log, "edit.setValue", p).is_some() {
                        app.ui.phone.gis.log.push((true, tl!("Value set").to_string()));
                    }
                }
                if ui.add(egui::Button::new(tl!("Close")).min_size(Vec2::new(TALL2 * 2.0, TALL2))).clicked() {
                    app.ui.phone.gis.cell = None;
                }
            });
        }
        _ => note(ui, tl!("Tap a cell of the table to change its value.")),
    }

    // Add Field.
    ui.add_space(4.0);
    ui.label(RichText::new(tl!("Add Field")).strong());
    ui.add(
        egui::TextEdit::singleline(&mut app.ui.phone.gis.new_field)
            .desired_width(ui.available_width().min(360.0))
            .hint_text(tl!("New field's name, as density")),
    );
    let types = [(0, tl!("Text")), (1, tl!("Whole Number")), (2, tl!("Decimal")), (3, tl!("Date"))];
    if let Some(t) = chips(ui, &types, app.ui.phone.gis.new_type, false) {
        app.ui.phone.gis.new_type = t;
    }
    let name = app.ui.phone.gis.new_field.trim().to_string();
    if big(ui, tl!("Add Field"), false, !name.is_empty()) {
        let ty = ["text", "integer", "double", "date"][app.ui.phone.gis.new_type.min(3)];
        if crate::phonelabs::run(app, gis_log, "edit.addField", json!({"layer": layer, "name": name, "type": ty})).is_some() {
            app.ui.phone.gis.log.push((true, crate::i18n::fmt("Field {name} added", &[("name", &name)])));
            app.ui.phone.gis.calc_field = name;
            app.ui.phone.gis.new_field.clear();
        }
    }

    // The field calculator.
    ui.add_space(4.0);
    ui.label(RichText::new(tl!("Field Calculator")).strong());
    note(ui, tl!("Fills a field with an expression for every feature, or only the selected ones."));
    let mut target = std::mem::take(&mut app.ui.phone.gis.calc_field);
    field_pick(ui, &all, &mut target);
    app.ui.phone.gis.calc_field = target.clone();
    ui.add(
        egui::TextEdit::multiline(&mut app.ui.phone.gis.expression)
            .desired_rows(2)
            .desired_width(ui.available_width().min(360.0))
            .hint_text("TOTPOP / $area * 1000000"),
    );
    // Fields and operators a finger can add to the expression.
    let mut pieces: Vec<String> = all.iter().map(|f| format!("\"{f}\"")).collect();
    pieces.extend(["+", "-", "*", "/", "(", ")", "round(", "$area", "$length", "concat("].map(str::to_string));
    egui::ScrollArea::horizontal()
        .id_salt("phone_gis_calc_pieces")
        // Swiped by finger: a bar over the chips would hide them.
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for piece in &pieces {
                    if ui.add(egui::Button::new(piece.as_str()).min_size(Vec2::new(TALL2, TALL2))).clicked() {
                        let e = &mut app.ui.phone.gis.expression;
                        if !e.is_empty() && !e.ends_with([' ', '(']) {
                            e.push(' ');
                        }
                        e.push_str(piece);
                    }
                }
            });
        });
    note(ui, tl!("Examples: \"TOTPOP\" / \"AREA\", round(\"T_LIT15\", 0), \"MALES\" + \"FEMALES\", concat(\"NAME\", ' village')."));
    let selected = app.session.map().layer_by_name(layer).map_or(0, |l| l.selection.len());
    if selected > 0 {
        note(ui, &crate::i18n::fmt("Only the {n} selected features are calculated.", &[("n", &selected.to_string())]));
    }
    let expr = app.ui.phone.gis.expression.trim().to_string();
    if big(ui, tl!("Calculate"), true, !target.is_empty() && !expr.is_empty()) {
        let p = json!({"layer": layer, "field": target, "expression": expr});
        if let Some(r) = crate::phonelabs::run(app, gis_log, "edit.calculateField", p) {
            let n = r.get("rows").and_then(Value::as_u64).unwrap_or(0);
            app.ui.phone.gis.log.push((true, crate::i18n::fmt("{n} rows calculated", &[("n", &n.to_string())])));
        }
    }

    // Calculate Geometry: each a new field (or the one already there, overwritten).
    let kind = app.session.map().layer_by_name(layer).map(|l| l.geometry_type());
    let props: &[(&str, &str, &str, &str)] = match kind {
        Some(rustgis_engine::data::GeometryType::Polygon) => &[
            ("area", "km2", "area_km2", "Area (km²)"),
            ("area", "ha", "area_ha", "Area (ha)"),
            ("perimeter", "km", "perim_km", "Perimeter (km)"),
        ],
        Some(rustgis_engine::data::GeometryType::Polyline) => {
            &[("length", "km", "length_km", "Length (km)"), ("length", "m", "length_m", "Length (m)")]
        }
        Some(rustgis_engine::data::GeometryType::Point) => &[("x", "deg", "lon", "Longitude"), ("y", "deg", "lat", "Latitude")],
        _ => &[],
    };
    if !props.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tl!("Calculate Geometry")).strong());
        ui.horizontal_wrapped(|ui| {
            for (property, unit, field, label) in props {
                if ui.add(egui::Button::new(tl!(label)).min_size(Vec2::new(TALL2 * 2.0, TALL2))).clicked() {
                    let exists = all.iter().any(|f| f.eq_ignore_ascii_case(field));
                    let p = json!({"layer": layer, "field": field, "create": !exists, "overwrite": exists, "property": property,
                        "unit": unit, "scope": "all"});
                    if crate::phonelabs::run(app, gis_log, "edit.calculateGeometry", p).is_some() {
                        app.ui.phone.gis.log.push((true, crate::i18n::fmt("Field {name} calculated", &[("name", field)])));
                    }
                }
            }
        });
    }

    // Delete Field, on a second tap.
    ui.add_space(4.0);
    ui.label(RichText::new(tl!("Delete Field")).strong());
    let mut doomed = std::mem::take(&mut app.ui.phone.gis.doomed);
    if field_pick(ui, &all, &mut doomed) {
        app.ui.phone.gis.confirm = false;
    }
    app.ui.phone.gis.doomed = doomed.clone();
    let confirm = app.ui.phone.gis.confirm;
    let label =
        if confirm { crate::i18n::fmt("Tap again to delete {name}", &[("name", &doomed)]) } else { tl!("Delete Field").to_string() };
    if big(ui, &label, false, !doomed.is_empty()) {
        if confirm {
            if crate::phonelabs::run(app, gis_log, "edit.deleteField", json!({"layer": layer, "field": doomed})).is_some() {
                app.ui.phone.gis.log.push((true, crate::i18n::fmt("Field {name} deleted", &[("name", &doomed)])));
                app.ui.phone.gis.doomed.clear();
            }
            app.ui.phone.gis.confirm = false;
        } else {
            app.ui.phone.gis.confirm = true;
        }
    }
    ui.horizontal_wrapped(|ui| {
        if selected > 0
            && ui
                .add(
                    egui::Button::new(crate::i18n::fmt("Delete {n} Selected Features", &[("n", &selected.to_string())]))
                        .min_size(Vec2::new(TALL2, TALL2)),
                )
                .clicked()
            && crate::phonelabs::run(app, gis_log, "edit.delete", Value::Null).is_some()
        {
            app.ui.phone.gis.cell = None;
        }
        if ui.add(egui::Button::new(tl!("Undo")).min_size(Vec2::new(TALL2 * 2.0, TALL2))).clicked() {
            let _ = crate::phonelabs::run(app, gis_log, "edit.undo", Value::Null);
        }
    });
}

/// Count, sum, mean, min, max and standard deviation; none for no values.
pub(crate) fn stats(v: &[f64]) -> Option<[f64; 6]> {
    if v.is_empty() {
        return None;
    }
    let n = v.len() as f64;
    let sum: f64 = v.iter().sum();
    let mean = sum / n;
    let min = v.iter().copied().fold(f64::INFINITY, f64::min);
    let max = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    Some([n, sum, mean, min, max, var.sqrt()])
}

fn pretty(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else if v.abs() >= 1000.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.4}")
    }
}

/// The course's tools, by kind.
const GROUPS: [(&str, &[&str]); 6] = [
    ("Proximity", &["buffer", "near"]),
    ("Overlay", &["clip", "intersect", "union", "erase", "dissolve", "spatialJoin"]),
    ("Selection", &["selectByAttributes", "selectByLocation"]),
    ("Statistics", &["countPoints", "summaryStatistics", "calculateGeometry", "zonalStats"]),
    ("Surfaces", &["kernelDensity", "idwInterpolation"]),
    ("Geometry", &["convexHull", "featureToPoint", "simplify"]),
];

fn tools(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    if app.gp.tool.is_some() || app.ui.phone.gis.all {
        if big(ui, tl!("Back to the Course's Tools"), false, true) {
            app.gp.tool = None;
            app.ui.phone.gis.all = false;
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 34.0;
            crate::panes::geoprocessing(app, ui, &t);
        });
        return;
    }
    note(ui, tl!("Tap a tool: its form opens here. Results are added to the map as new layers."));
    for (group, ids) in GROUPS {
        heading(ui, tl!(group));
        for id in ids {
            let Some(spec) = rustgis_engine::analysis::tool(id) else { continue };
            let text = RichText::new(tl!(spec.name)).size(13.0);
            let b = egui::Button::new(text).min_size(Vec2::new(ui.available_width().min(360.0), TALL2));
            if ui.add(b).on_hover_text(tl!(spec.summary)).clicked() {
                app.gp.open(Some(spec.id), &app.session);
            }
            ui.label(RichText::new(tl!(spec.summary)).size(11.0).weak());
        }
    }
    ui.add_space(6.0);
    if big(ui, tl!("Find Any Tool"), false, true) {
        app.ui.phone.gis.all = true;
    }
}

/// An exercise: title, what to find out, its steps (what to do, and a tool to open filled in).
struct Exercise {
    title: &'static str,
    goal: &'static str,
    steps: &'static [(&'static str, Option<(&'static str, &'static str)>)],
    question: &'static str,
    /// On the built-in census and protected areas of Cambodia, not the World Atlas.
    cambodia: bool,
}

/// The built-in Cambodian layers the Cambodia exercises use, added in English so the tools' forms
/// find them by name.
const CAMBODIA_LAYERS: [(&str, &str, &str); 4] = [
    ("Census 2008 - Provinces", "khgis.census", r#"{"level": "province", "lang": "en"}"#),
    ("Census 2008 - Districts", "khgis.census", r#"{"level": "district", "field": "T_LIT15", "lang": "en"}"#),
    ("Census 2008 - Villages", "khgis.census", r#"{"level": "village", "lang": "en"}"#),
    ("Protected Areas 2018", "khgis.protectedAreas", r#"{"lang": "en"}"#),
];

const EXERCISES: [Exercise; 9] = [
    Exercise {
        title: "Cities near rivers",
        goal: "Which of the world's cities lie within 50 km of a major river?",
        steps: &[
            (
                "Buffer the rivers by 50 km.",
                Some((
                    "buffer",
                    r#"{"input": "Rivers", "distance": 50, "units": "Kilometers", "dissolve": "All", "output": "Rivers 50 km"}"#,
                )),
            ),
            ("Select the cities in the buffer.", Some(("selectByLocation", r#"{"input": "Cities", "select": "Rivers 50 km"}"#))),
            ("Count the selected cities in 2 Table.", None),
        ],
        question: "How many cities are within 50 km of a river? What share of all cities is that?",
        cambodia: false,
    },
    Exercise {
        title: "Population by continent",
        goal: "How many people live on each continent?",
        steps: &[
            (
                "Sum the population of the countries by continent.",
                Some(("summaryStatistics", r#"{"input": "Countries", "field": "pop_est", "case": "continent"}"#)),
            ),
            ("Read the new table's sums.", None),
        ],
        question: "Which continent has the most people, and how many?",
        cambodia: false,
    },
    Exercise {
        title: "Cities per country",
        goal: "Which countries have the most cities in the sample?",
        steps: &[
            (
                "Count the cities in each country.",
                Some(("countPoints", r#"{"polygons": "Countries", "points": "Cities", "output": "Cities per country"}"#)),
            ),
            ("Map the count as graduated colours in 5 Symbols.", None),
        ],
        question: "Which three countries have the most cities?",
        cambodia: false,
    },
    Exercise {
        title: "Each city's country",
        goal: "Give every city its country's income group.",
        steps: &[
            (
                "Join the countries' fields to the cities in them.",
                Some(("spatialJoin", r#"{"target": "Cities", "join": "Countries", "output": "Cities with country"}"#)),
            ),
            ("Map the cities by the joined income group in 5 Symbols (categories).", None),
        ],
        question: "Are most capital cities in high- or low-income countries?",
        cambodia: false,
    },
    Exercise {
        title: "Where cities crowd",
        goal: "A heat map of the world's cities.",
        steps: &[
            ("Make a density surface of the cities.", Some(("kernelDensity", r#"{"input": "Cities", "output": "City density"}"#))),
            ("Compare it with the countries' population in 2 Table.", None),
        ],
        question: "Which regions have the densest cities?",
        cambodia: false,
    },
    Exercise {
        title: "People in protected areas",
        goal: "How many people lived in each protected area in 2008?",
        steps: &[
            (
                "Join each village to the protected area it lies in.",
                Some((
                    "spatialJoin",
                    r#"{"target": "Census 2008 - Villages", "join": "Protected Areas 2018", "output": "Villages in protected areas"}"#,
                )),
            ),
            (
                "Sum the villages' population by protected area.",
                Some(("summaryStatistics", r#"{"input": "Villages in protected areas", "field": "TOTPOP", "case": "Name_E"}"#)),
            ),
            ("Read the sums in the new table.", None),
        ],
        question: "Which protected area had the most people living in it? Which type of protected area holds more villages?",
        cambodia: true,
    },
    Exercise {
        title: "Villages add up to provinces",
        goal: "Do the villages' populations add up to each province's?",
        steps: &[
            (
                "Sum the villages' population by province code.",
                Some(("summaryStatistics", r#"{"input": "Census 2008 - Villages", "field": "TOTPOP", "case": "PROV_CODE"}"#)),
            ),
            ("Compare the sums with TOTPOP of Census 2008 - Provinces in 2 Table.", None),
        ],
        question: "Which province has the most people? Do the sums match the provinces' totals?",
        cambodia: true,
    },
    Exercise {
        title: "Where literacy is low",
        goal: "Which districts had a literacy rate under 70% in 2008?",
        steps: &[
            ("In 2 Table, choose Census 2008 - Districts and select T_LIT15 < 70.", None),
            ("Look at T_LIT15 with Statistics of a field, then map the districts in 5 Symbols (graduated colours).", None),
        ],
        question: "How many districts are under 70%? Are they near the borders or the cities?",
        cambodia: true,
    },
    Exercise {
        title: "Density by hand",
        goal: "Work out population density yourself with the field calculator.",
        steps: &[
            ("In 2 Table, choose Census 2008 - Provinces and add a decimal field named my_density.", None),
            ("Calculate my_density as \"TOTPOP\" / \"AREA\" (AREA is in km²).", None),
            ("Compare it with the census's own DENSITY field.", None),
        ],
        question: "Which province is the densest? Does your density match the census's?",
        cambodia: true,
    },
];

/// The Cambodia workflows (khgis.recipe) and the tools each chains.
const WORKFLOWS: [(&str, &str, &str, f64); 4] = [
    ("floodExposure", "Flood exposure", "Buffer the rivers and water, then select the villages inside.", 1.0),
    ("schoolAccess", "School access", "Buffer the schools, then select the villages outside (inverted).", 3.0),
    ("healthAccess", "Health access", "Buffer the health facilities, then select the villages outside.", 5.0),
    ("districtSchools", "Schools per district", "Count the schools in each district, then map the count.", 0.0),
];

fn exercises(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("Each exercise asks a question of the data. Tap Open Tool: its form opens filled in, ready to run."));
    let items: Vec<(usize, &str)> = EXERCISES.iter().enumerate().map(|(i, e)| (i, tl!(e.title))).collect();
    if let Some(i) = chips(ui, &items, app.ui.phone.gis.exercise, false) {
        app.ui.phone.gis.exercise = i;
    }
    let Some(e) = EXERCISES.get(app.ui.phone.gis.exercise) else { return };
    if e.cambodia {
        let missing: Vec<_> = CAMBODIA_LAYERS.iter().filter(|(name, _, _)| app.session.map().layer_by_name(name).is_none()).collect();
        if !missing.is_empty() {
            note(ui, tl!("This exercise uses the built-in census of 2008 and protected areas of Cambodia."));
            if big(ui, tl!("Add the Census and Protected Areas"), true, true) {
                for (_, id, p) in missing {
                    if let Ok(p) = serde_json::from_str::<Value>(p) {
                        let _ = crate::phonelabs::run(app, gis_log, id, p);
                    }
                }
                let _ = app.run("map.zoomToExtent", json!({"extent": crate::CAMBODIA_VIEW}));
            }
        }
    } else if !crate::phonelabs::world_missing(app).is_empty() {
        note(ui, tl!("These exercises use the World Atlas layers (Countries, Cities, Rivers, Lakes)."));
        if big(ui, tl!("Add the World Atlas Layers"), true, true) {
            crate::phonelabs::add_world(app);
        }
    }
    heading(ui, tl!(e.goal));
    for (i, (what, tool)) in e.steps.iter().enumerate() {
        ui.label(RichText::new(format!("{}. {}", crate::phonelabs::numerals(&(i + 1).to_string()), tl!(what))).size(12.5));
        if let Some((id, values)) = tool
            && let Some(spec) = rustgis_engine::analysis::tool(id)
            && ui
                .add(
                    egui::Button::new(crate::i18n::fmt("Open Tool: {tool}", &[("tool", tl!(spec.name))]))
                        .min_size(Vec2::new(TALL2 * 4.0, TALL2)),
                )
                .clicked()
        {
            app.gp.open(Some(spec.id), &app.session);
            if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(values) {
                app.gp.fill(&m);
            }
            app.ui.phone.gis.step = 2;
        }
    }
    ui.add_space(4.0);
    ui.label(RichText::new(format!("? {}", tl!(e.question))).size(12.5).italics());
    heading(ui, tl!("Cambodia: one-tap workflows"));
    note(
        ui,
        tl!(
            "Load a province in 1 Data first (with its villages and the theme the workflow needs). Each runs the tools named, then maps the result."
        ),
    );
    for (id, title, how, km) in WORKFLOWS {
        if big(ui, tl!(title), false, true) {
            match app.run("khgis.recipe", json!({"id": id, "distance": km, "lang": crate::khdata::lang()})) {
                Ok(v) => app.ui.phone.gis.log.push((true, v["summary"].as_str().unwrap_or_default().to_string())),
                Err(err) => app.ui.phone.gis.log.push((false, err)),
            }
            app.map.invalidate();
        }
        ui.label(RichText::new(tl!(how)).size(11.0).weak());
    }
}

/// The cartography steps start on the layer the analysis steps were on.
fn carto_layer(app: &mut RustGisApp) {
    if app.ui.phone.carto.layer.is_empty() || app.session.map().layer_by_name(&app.ui.phone.carto.layer).is_none() {
        app.ui.phone.carto.layer = app.ui.phone.gis.layer.clone();
    }
}

fn save(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("Saved to the phone's downloads, to share or hand in."));
    heading(ui, tl!("A layer as a file"));
    let mut layer = std::mem::take(&mut app.ui.phone.gis.layer);
    layer_pick(app, ui, &mut layer, Want::Vector);
    app.ui.phone.gis.layer = layer.clone();
    let formats = [("geojson", "GeoJSON"), ("shp", "Shapefile (zip)"), ("kml", "KML (Google Earth)"), ("csv", "CSV")];
    if !layer.is_empty()
        && let Some(f) = chips(ui, &formats, "", false)
    {
        crate::phonelabs::run(app, gis_log, "ui.exportLayer", json!({"layer": layer, "format": f}));
    }
    layout_buttons(app, ui, true);
    save_common(app, ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_exercise_tool_is_a_tool_and_its_values_its_parameters() {
        for e in &EXERCISES {
            for (_, tool) in e.steps {
                let Some((id, values)) = tool else { continue };
                let spec = rustgis_engine::analysis::tool(id).unwrap_or_else(|| panic!("{id} is a tool"));
                let v: Value = serde_json::from_str(values).unwrap();
                for k in v.as_object().unwrap().keys() {
                    assert!(spec.params.iter().any(|p| p.name == k), "{id} has no parameter {k}");
                }
            }
        }
        for (_, ids) in GROUPS {
            for id in ids {
                assert!(rustgis_engine::analysis::tool(id).is_some(), "{id} is a tool");
            }
        }
    }

    #[test]
    fn the_table_is_edited_on_a_phone() {
        let mut app = RustGisApp::with_sample();
        let layer = app
            .session
            .map()
            .layers
            .iter()
            .find(|l| l.geometry_type() == rustgis_engine::data::GeometryType::Polygon)
            .map(|l| l.name.clone())
            .expect("a polygon layer");
        let ctx = egui::Context::default();
        let draw = |app: &mut RustGisApp| {
            ctx.run_ui(egui::RawInput::default(), |ui| edit_table(app, ui, &layer)).textures_delta.clear();
        };
        draw(&mut app);
        // The commands its buttons run: add a field, calculate it and the area, set a cell, delete.
        for (id, p) in [
            ("edit.addField", json!({"layer": layer, "name": "twice", "type": "double"})),
            ("edit.calculateField", json!({"layer": layer, "field": "twice", "expression": "2 * 3"})),
            (
                "edit.calculateGeometry",
                json!({"layer": layer, "field": "area_km2", "create": true, "overwrite": false,
                "property": "area", "unit": "km2", "scope": "all"}),
            ),
            ("edit.setValue", json!({"layer": layer, "row": 0, "field": "twice", "value": "7.5"})),
        ] {
            app.run(id, p.clone()).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        }
        let l = app.session.map().layer_by_name(&layer).unwrap();
        let k = l.dataset.fields.iter().position(|f| f.name == "twice").unwrap();
        assert_eq!(l.dataset.value(0, k).as_f64(), Some(7.5));
        assert_eq!(l.dataset.value(1, k).as_f64(), Some(6.0));
        let a = l.dataset.fields.iter().position(|f| f.name == "area_km2").unwrap();
        assert!(l.dataset.value(0, a).as_f64().is_some_and(|v| v > 0.0));
        app.ui.phone.gis.cell = Some((0, "twice".into()));
        app.ui.phone.gis.doomed = "twice".into();
        app.ui.phone.gis.confirm = true;
        draw(&mut app);
        app.run("edit.deleteField", json!({"layer": layer, "field": "twice"})).unwrap();
        assert!(!app.session.map().layer_by_name(&layer).unwrap().dataset.fields.iter().any(|f| f.name == "twice"));
        // A cell of a deleted field no longer opens.
        draw(&mut app);
    }

    #[test]
    fn statistics_of_a_field() {
        let s = stats(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
        assert_eq!(s, [8.0, 40.0, 5.0, 2.0, 9.0, 2.0]);
        assert!(stats(&[]).is_none());
    }
}
