//! The GIS lab on a phone (KHGIS Lite): data, the attribute table, geoprocessing tools with the
//! desktop's own forms, exercises that open each tool filled in, the map, and saving.

use egui::{RichText, Ui, Vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::phonelabs::{Want, big, chips, field_pick, fields, heading, layer_pick, layout_buttons, log, note, save_common, steps};

const STEPS: [&str; 6] = ["1 Data", "2 Table", "3 Tools", "4 Exercises", "5 Map", "6 Save"];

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
}

fn gis_log(app: &mut RustGisApp) -> &mut Vec<(bool, String)> {
    &mut app.ui.phone.gis.log
}

pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let mut step = app.ui.phone.gis.step;
    steps(ui, &STEPS, &mut step);
    app.ui.phone.gis.step = step;
    egui::ScrollArea::vertical().id_salt("phone_gis").auto_shrink([false, true]).show(ui, |ui| {
        match step {
            0 => crate::phonelabs::data_step(app, ui),
            1 => table(app, ui),
            2 => tools(app, ui),
            3 => exercises(app, ui),
            4 => map(app, ui),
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
    let rows: Vec<Vec<String>> =
        (0..shown).map(|r| (0..names.len()).map(|k| ds.value(r, k).to_string().chars().take(28).collect()).collect()).collect();
    egui::ScrollArea::both().id_salt("phone_gis_table").max_height(240.0).show(ui, |ui| {
        egui::Grid::new("phone_gis_rows").striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
            for name in &names {
                ui.label(RichText::new(name).strong());
            }
            ui.end_row();
            for row in &rows {
                for v in row {
                    ui.label(v);
                }
                ui.end_row();
            }
        });
    });
    if n > shown {
        note(ui, &crate::i18n::fmt("The first {shown} of {n} rows.", &[("shown", &shown.to_string()), ("n", &n.to_string())]));
    }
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
        if ui.add(egui::Button::new(tl!("Clear Selection")).min_size(Vec2::new(TALL2, TALL2))).clicked() {
            let _ = app.run("select.clear", Value::Null);
        }
    });
}

const TALL2: f32 = 38.0;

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
            let text = RichText::new(tl!(spec.name)).size(16.0);
            let b = egui::Button::new(text).min_size(Vec2::new(ui.available_width().min(360.0), TALL2));
            if ui.add(b).on_hover_text(tl!(spec.summary)).clicked() {
                app.gp.open(Some(spec.id), &app.session);
            }
            ui.label(RichText::new(tl!(spec.summary)).size(12.5).weak());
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
}

const EXERCISES: [Exercise; 5] = [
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
    },
    Exercise {
        title: "Cities per country",
        goal: "Which countries have the most cities in the sample?",
        steps: &[
            (
                "Count the cities in each country.",
                Some(("countPoints", r#"{"polygons": "Countries", "points": "Cities", "output": "Cities per country"}"#)),
            ),
            ("Map the count as graduated colours in 5 Map.", None),
        ],
        question: "Which three countries have the most cities?",
    },
    Exercise {
        title: "Each city's country",
        goal: "Give every city its country's income group.",
        steps: &[
            (
                "Join the countries' fields to the cities in them.",
                Some(("spatialJoin", r#"{"target": "Cities", "join": "Countries", "output": "Cities with country"}"#)),
            ),
            ("Map the cities by the joined income group in 5 Map (categories).", None),
        ],
        question: "Are most capital cities in high- or low-income countries?",
    },
    Exercise {
        title: "Where cities crowd",
        goal: "A heat map of the world's cities.",
        steps: &[
            ("Make a density surface of the cities.", Some(("kernelDensity", r#"{"input": "Cities", "output": "City density"}"#))),
            ("Compare it with the countries' population in 2 Table.", None),
        ],
        question: "Which regions have the densest cities?",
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
    if !crate::phonelabs::world_missing(app).is_empty() {
        note(ui, tl!("These exercises use the World Atlas layers (Countries, Cities, Rivers, Lakes)."));
        if big(ui, tl!("Add the World Atlas Layers"), true, true) {
            crate::phonelabs::add_world(app);
        }
    }
    heading(ui, tl!(e.goal));
    for (i, (what, tool)) in e.steps.iter().enumerate() {
        ui.label(RichText::new(format!("{}. {}", crate::phonelabs::numerals(&(i + 1).to_string()), tl!(what))).size(15.0));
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
    ui.label(RichText::new(format!("? {}", tl!(e.question))).size(15.0).italics());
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
        ui.label(RichText::new(tl!(how)).size(12.5).weak());
    }
}

fn map(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("Style the result, then make a quick map layout. The Cartography lab has every option."));
    crate::phonelabs::symbols(app, ui);
    ui.add_space(8.0);
    heading(ui, tl!("Map layout"));
    if big(ui, tl!("Quick Map Layout"), true, true) {
        crate::phonelabs::run(app, gis_log, "khgis.autoLayout", json!({"lang": crate::khdata::lang()}));
    }
    layout_buttons(app, ui, false);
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
    fn statistics_of_a_field() {
        let s = stats(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
        assert_eq!(s, [8.0, 40.0, 5.0, 2.0, 9.0, 2.0]);
        assert!(stats(&[]).is_none());
    }
}
