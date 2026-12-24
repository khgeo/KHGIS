//! The Statistics document tab ([`crate::doctabs::Doc::Statistics`]): pick a layer or a sheet, a
//! question (do groups differ, what goes with what, where are the hot spots), its columns, and
//! run it: what it found is said in plain words, with its tables and a chart, to send to the
//! layout, the Document, a slide, the Dashboard, the Spreadsheet, or a coloured layer.

use egui::{RichText, Ui, vec2};
use rustgis_engine::cmd::statistics::{Need, TESTS, Test};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::plotsend::{self, Piece};
use crate::tablemap::From;
use crate::theme::Tokens;

/// A column that can be asked about.
#[derive(Clone, Debug, PartialEq)]
struct Column {
    name: String,
    /// Its alias, or its name.
    said: String,
    numeric: bool,
    /// How many different values, as far as counted (at most 61).
    kinds: usize,
    time: bool,
}

/// An answer kept on show.
struct Answer {
    from: From,
    title: String,
    /// The question, by its columns.
    asked: String,
    params: Value,
    v: Value,
    /// The chart drawn, by what it was drawn for.
    tex: Option<(String, Result<egui::TextureHandle, String>)>,
    open: bool,
    /// Small enough to keep with the project.
    small: bool,
}

pub struct State {
    from: Option<From>,
    test: &'static str,
    y: String,
    by: String,
    x: String,
    fields: Vec<String>,
    mu: f64,
    k: usize,
    near: &'static str,
    nearest: usize,
    reach: f64,
    method: &'static str,
    selected: bool,
    /// The classes' mapped areas, as `Forest 1200; Rice 800`.
    areas: String,
    columns: Vec<Column>,
    /// The sheet's rows of totals, left out.
    totals: usize,
    /// The data the columns were read from.
    at: String,
    answers: Vec<Answer>,
    error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            from: None,
            test: "summary",
            y: String::new(),
            by: String::new(),
            x: String::new(),
            fields: Vec::new(),
            mu: 0.0,
            k: 3,
            near: "",
            nearest: 8,
            reach: 5000.0,
            method: "pearson",
            selected: false,
            areas: String::new(),
            columns: Vec::new(),
            totals: 0,
            at: String::new(),
            answers: Vec::new(),
            error: None,
        }
    }
}

const NEAR: [(&str, &str); 4] =
    [("", "Automatic"), ("touching", "Areas that touch"), ("nearest", "The nearest"), ("distance", "Within a distance")];
const METHODS: [(&str, &str); 3] = [("pearson", "Pearson"), ("spearman", "Spearman (ranks)"), ("kendall", "Kendall (ranks)")];

fn test_of(id: &str) -> &'static Test {
    TESTS.iter().find(|t| t.id == id).unwrap_or(&TESTS[0])
}

/// The columns of `from`.
fn columns(app: &mut RustGisApp, from: &From) -> Vec<Column> {
    let read = |l: &rustgis_engine::map::Layer| -> Vec<Column> {
        let ds = &l.dataset;
        ds.fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let mut seen = std::collections::HashSet::new();
                for v in ds.features.column(i).filter(|v| !v.is_null()).take(20_000) {
                    seen.insert(v.to_string());
                    if seen.len() > 60 {
                        break;
                    }
                }
                let low = f.name.to_lowercase();
                let time = ["year", "date", "month", "ឆ្នាំ", "ខែ"].iter().any(|w| low.contains(w));
                Column {
                    name: f.name.clone(),
                    said: f.alias.clone().filter(|a| !a.trim().is_empty()).unwrap_or_else(|| f.name.clone()),
                    numeric: f.ty.is_numeric(),
                    kinds: seen.len(),
                    time,
                }
            })
            .collect()
    };
    match from {
        From::Sheet(n) => plotsend::sheet_layer(app, n).map(|l| read(&l)).unwrap_or_default(),
        From::Layer(n) | From::Table(n) => crate::dashboard::layer_named(app, n).map(read).unwrap_or_default(),
    }
}

/// Puts columns that suit the test where none, or one that is gone, is picked.
fn fill(st: &mut State) {
    let has = |st: &State, n: &str, numeric: Option<bool>| st.columns.iter().any(|c| c.name == n && numeric.is_none_or(|k| c.numeric == k));
    // An identifier isn't a measure.
    let id = |c: &Column| matches!(c.name.to_lowercase().as_str(), "id" | "fid" | "objectid" | "no" | "code" | "pcode" | "gid");
    let measures: Vec<String> =
        st.columns.iter().filter(|c| c.numeric && !c.time && !id(c) && c.kinds > 2).map(|c| c.name.clone()).collect();
    let any: Vec<String> = st.columns.iter().filter(|c| c.numeric).map(|c| c.name.clone()).collect();
    let groups: Vec<String> =
        st.columns.iter().filter(|c| (2..=40).contains(&c.kinds) && (!c.numeric || c.kinds <= 12)).map(|c| c.name.clone()).collect();
    let two = st.columns.iter().find(|c| c.kinds == 2).map(|c| c.name.clone());
    let logistic = st.test == "logistic";
    if !has(st, &st.y, if logistic { None } else { Some(true) }) || logistic && st.columns.iter().any(|c| c.name == st.y && c.kinds != 2) {
        st.y = if logistic { two.clone().unwrap_or_default() } else { measures.first().or(any.first()).cloned().unwrap_or_default() };
    }
    if st.test == "accuracy" && !(groups.contains(&st.by) && st.by != st.x && groups.contains(&st.x)) {
        // The true class goes by a name that says so, of columns with alike values.
        let truth = groups.iter().find(|g| {
            let g = g.to_lowercase();
            ["ref", "truth", "true", "actual", "observed", "ground", "field"].iter().any(|w| g.contains(w))
        });
        if let Some(truth) = truth.cloned() {
            st.by = groups.iter().find(|g| **g != truth).cloned().unwrap_or_default();
            st.x = truth;
        }
    }
    if !has(st, &st.by, None) {
        let pick = if matches!(st.test, "ttest" | "mannwhitney") { two } else { None };
        st.by = pick.or_else(|| groups.first().cloned()).unwrap_or_default();
    }
    let x_ok = match st.test {
        "trend" => st.columns.iter().any(|c| c.name == st.x && c.time),
        "chisquare" | "accuracy" => st.x != st.by && groups.contains(&st.x),
        _ => st.x != st.y && has(st, &st.x, Some(true)),
    };
    if !x_ok {
        st.x = match st.test {
            "trend" => {
                st.columns.iter().find(|c| c.time).or(st.columns.iter().find(|c| c.numeric && c.name != st.y)).map(|c| c.name.clone())
            }
            "chisquare" | "accuracy" => groups.iter().find(|g| **g != st.by).cloned(),
            _ => measures.iter().find(|m| **m != st.y).cloned(),
        }
        .unwrap_or_default();
    }
    let known: Vec<String> = st.fields.iter().filter(|f| has(st, f, Some(true))).cloned().collect();
    st.fields = if known.is_empty() {
        measures.into_iter().filter(|m| *m != st.y || !matches!(st.test, "linear")).take(4).collect()
    } else {
        known
    };
}

/// The parameters the choices make, without a sheet's rows.
fn params(st: &State) -> Value {
    let t = test_of(st.test);
    let mut p = json!({"test": st.test});
    for n in t.needs {
        match n {
            Need::Y => p["y"] = json!(st.y),
            Need::By => p["by"] = json!(st.by),
            Need::X => p["x"] = json!(st.x),
            Need::Fields => {
                p["fields"] = json!(st.fields.iter().filter(|f| !(t.needs.contains(&Need::Y) && **f == st.y)).collect::<Vec<_>>())
            }
            Need::Mu => p["mu"] = json!(st.mu),
            Need::K => p["k"] = json!(st.k),
            Need::Near => {
                if !st.near.is_empty() {
                    p["neighbours"] = json!(st.near);
                }
                p["nearest"] = json!(st.nearest);
                p["reach"] = json!(st.reach);
            }
        }
    }
    if st.test == "correlation" {
        p["method"] = json!(st.method);
    }
    if st.test == "accuracy" && !st.areas.trim().is_empty() {
        p["areas"] = areas(&st.areas);
    }
    if st.selected {
        p["selected"] = json!(true);
    }
    p
}

/// `Forest 1200; Rice 800.5` as classes and their hectares (one written wrong as it is, for the
/// test to say so).
fn areas(text: &str) -> Value {
    let one = |part: &str| {
        let part = part.trim();
        let (name, n) = part.rsplit_once([' ', '=', ':', '\t']).unwrap_or((part, ""));
        let n = n.replace(',', "");
        (!part.is_empty()).then(|| {
            let v = n.parse::<f64>().map_or_else(|_| json!(n), |n| json!(n));
            (name.trim().trim_end_matches(['=', ':']).trim().to_string(), v)
        })
    };
    Value::Object(text.split([';', '\n']).filter_map(one).collect())
}

/// `p` with its data: the layer, or the sheet's rows (only the columns asked about).
fn with_data(app: &mut RustGisApp, from: &From, p: &Value) -> Value {
    let mut p = p.clone();
    match from {
        From::Layer(n) | From::Table(n) => p["layer"] = json!(n),
        From::Sheet(n) => {
            let r = plotsend::counted(app, n).0;
            let asked: Vec<&str> = ["y", "by", "x"]
                .iter()
                .filter_map(|k| p[*k].as_str())
                .chain(p["fields"].as_array().into_iter().flatten().filter_map(Value::as_str))
                .collect();
            let keep: Vec<usize> = r.heads.iter().enumerate().filter(|(_, h)| asked.contains(&h.as_str())).map(|(i, _)| i).collect();
            let of = |row: &Vec<String>| keep.iter().map(|i| row.get(*i).cloned().unwrap_or_default()).collect::<Vec<_>>();
            p["table"] = json!({"name": n, "heads": of(&r.heads), "rows": r.rows.iter().map(of).collect::<Vec<_>>()});
        }
    }
    p
}

/// What was found, in the language shown.
fn finding(v: &Value) -> String {
    let said = v["say"].as_array().into_iter().flatten().filter_map(|s| {
        let with: Vec<(&str, &str)> = s[1].as_object()?.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))).collect();
        Some(crate::i18n::fmt(s[0].as_str()?, &with))
    });
    said.collect::<Vec<_>>().join(" ")
}

/// A result as something to put elsewhere.
pub(crate) fn piece(from: &From, title: &str, asked: &str, v: &Value) -> Piece {
    let row = |v: &Value| v.as_array().into_iter().flatten().map(|c| tl!(c.as_str().unwrap_or("")).to_string()).collect::<Vec<_>>();
    let table = |t: &Value| {
        let rows = std::iter::once(row(&t["heads"])).chain(t["rows"].as_array().into_iter().flatten().map(row)).collect();
        (tl!(t["title"].as_str().unwrap_or("")).to_string(), rows)
    };
    Piece {
        from: from.clone(),
        title: if asked.is_empty() { title.to_string() } else { format!("{title}: {asked}") },
        caption: finding(v),
        chart: v["chart"].is_object().then(|| v["chart"].clone()),
        tables: v["tables"].as_array().into_iter().flatten().map(table).collect(),
    }
}

/// Puts a map's accuracy, assessed elsewhere (LEE RS Lab), among the results, in place of an
/// earlier one of the same map and points.
pub(crate) fn add_accuracy(app: &mut RustGisApp, map: &str, reference: &str, v: &Value) {
    if !v["tables"].is_array() {
        return;
    }
    let asked = format!("{map}, {reference}");
    let answer = Answer {
        small: v.to_string().len() <= MOST,
        from: From::Layer(reference.to_string()),
        title: tl!(test_of("accuracy").name).to_string(),
        asked,
        params: Value::Null,
        v: v.clone(),
        tex: None,
        open: true,
    };
    let list = &mut app.ui.stats.answers;
    list.retain(|a| a.title != answer.title || a.asked != answer.asked);
    list.insert(0, answer);
    list.truncate(30);
}

pub(crate) fn run(app: &mut RustGisApp) {
    let Some(from) = app.ui.stats.from.clone() else { return };
    let p = params(&app.ui.stats);
    let asked = with_data(app, &from, &p);
    match app.session.run("stats.run", &asked) {
        Ok(v) => {
            let mut said: Vec<String> = ["y", "x"].iter().filter_map(|k| p[*k].as_str()).map(str::to_string).collect();
            said.extend(p["fields"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
            let mut q = said.join(", ");
            let st_test = app.ui.stats.test;
            if let Some(by) = p["by"].as_str() {
                q = if q.is_empty() {
                    by.to_string()
                } else if st_test == "accuracy" {
                    format!("{by}, {q}")
                } else {
                    crate::i18n::fmt("{what} by {group}", &[("what", &q), ("group", by)])
                };
            }
            let st = &mut app.ui.stats;
            st.error = None;
            for a in &mut st.answers {
                a.open = false;
            }
            let small = v.to_string().len() <= MOST;
            st.answers.insert(
                0,
                Answer { small, from, title: tl!(test_of(st.test).name).to_string(), asked: q, params: p, v, tex: None, open: true },
            );
            st.answers.truncate(30);
        }
        Err(e) => app.ui.stats.error = Some(e),
    }
}

/// A field's name, in a column of its own.
fn caption(ui: &mut Ui, text: &str) -> egui::Response {
    let left = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(96.0, 18.0), left, |ui| {
        ui.set_min_width(96.0);
        ui.add(egui::Label::new(tl!(text)).truncate())
    })
    .inner
}

fn combo(ui: &mut Ui, id: &str, label: &str, now: &mut String, names: &[String], said: &dyn Fn(&str) -> String) {
    ui.horizontal(|ui| {
        caption(ui, label);
        let r = egui::ComboBox::from_id_salt(id)
            .width(170.0)
            .selected_text(if now.is_empty() { tl!("(pick a column)").to_string() } else { said(now) })
            .show_ui(ui, |ui| {
                for n in names {
                    if ui.selectable_label(now == n, said(n)).clicked() {
                        *now = n.clone();
                    }
                }
            });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!(label)));
    });
}

/// The question and its columns.
fn ask(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let sources = plotsend::sources(app);
    let st = &mut app.ui.stats;
    if st.from.as_ref().is_none_or(|f| !sources.contains(f)) {
        st.from = sources.first().cloned();
    }
    let Some(from) = st.from.clone() else {
        ui.label(tl!("Add a layer, or open a sheet in the Spreadsheet, first."));
        return;
    };
    let name = |f: &From| match f {
        From::Sheet(n) => crate::i18n::fmt("Sheet: {name}", &[("name", n)]),
        From::Layer(n) | From::Table(n) => crate::i18n::fmt("Layer: {name}", &[("name", n)]),
    };
    ui.horizontal(|ui| {
        caption(ui, "Data");
        let r = egui::ComboBox::from_id_salt("stats_from").width(170.0).selected_text(name(&from)).show_ui(ui, |ui| {
            for s in &sources {
                if ui.selectable_label(*s == from, name(s)).clicked() {
                    st.from = Some(s.clone());
                }
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Data")));
    });
    let from = app.ui.stats.from.clone().unwrap_or(from);
    let at = format!("{from:?}#{}#{}", app.session.revision, app.ui.sheet.book.generation);
    if app.ui.stats.at != at {
        let c = columns(app, &from);
        let totals = if let From::Sheet(n) = &from { plotsend::counted(app, n).1 } else { 0 };
        let st = &mut app.ui.stats;
        (st.columns, st.at, st.totals) = (c, at, totals);
        fill(st);
    }
    let st = &mut app.ui.stats;
    if st.totals > 0 {
        let n = st.totals.to_string();
        ui.label(RichText::new(crate::i18n::fmt("Rows of totals left out: {n}", &[("n", &n)])).small().color(t.text_dim));
    }
    ui.spacing_mut().button_padding = vec2(6.0, 1.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().interact_size.y = 18.0;
    // The questions, by what they are for.
    let mut group = "";
    let on_map = matches!(from, From::Layer(_));
    for test in TESTS {
        if test.group != group {
            group = test.group;
            ui.add_space(4.0);
            ui.label(RichText::new(tl!(group)).small().strong().color(t.text_dim));
        }
        let can = on_map || test.group != "On the Map";
        let r = ui.add_enabled(can, egui::Button::selectable(st.test == test.id, tl!(test.name)));
        if r.on_hover_text(tl!(test.what))
            .on_disabled_hover_text(tl!("This needs places: put the sheet on the map first (To Map), then pick the layer"))
            .clicked()
        {
            st.test = test.id;
            st.error = None;
            fill(st);
        }
    }
}

/// The columns the question needs, and Run.
fn needs(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let Some(from) = app.ui.stats.from.clone() else { return };
    let st = &mut app.ui.stats;
    let test = test_of(st.test);
    ui.label(RichText::new(tl!(test.name)).strong().size(15.0));
    ui.label(RichText::new(tl!(test.what)).color(t.text_dim));
    ui.add_space(4.0);
    let numbers: Vec<String> = st.columns.iter().filter(|c| c.numeric).map(|c| c.name.clone()).collect();
    let groups: Vec<String> = st.columns.iter().filter(|c| (2..=60).contains(&c.kinds)).map(|c| c.name.clone()).collect();
    let two: Vec<String> = st.columns.iter().filter(|c| c.kinds == 2).map(|c| c.name.clone()).collect();
    let all: Vec<String> = st.columns.iter().map(|c| c.name.clone()).collect();
    let names: Vec<(String, String)> = st.columns.iter().map(|c| (c.name.clone(), c.said.clone())).collect();
    let said = |n: &str| names.iter().find(|c| c.0 == n).map_or_else(|| n.to_string(), |c| c.1.clone());
    for n in test.needs {
        match n {
            Need::Y => match st.test {
                "logistic" => combo(ui, "stats_y", "Yes or no", &mut st.y, &two, &said),
                "paired" => combo(ui, "stats_y", "Before", &mut st.y, &numbers, &said),
                "linear" => combo(ui, "stats_y", "To explain", &mut st.y, &numbers, &said),
                _ => combo(ui, "stats_y", "Values", &mut st.y, &numbers, &said),
            },
            Need::By => combo(
                ui,
                "stats_by",
                match st.test {
                    "chisquare" => "Category",
                    "accuracy" => "On the map",
                    _ => "Groups",
                },
                &mut st.by,
                &groups,
                &said,
            ),
            Need::X => match st.test {
                "trend" => combo(ui, "stats_x", "Time", &mut st.x, &all, &said),
                "chisquare" => combo(ui, "stats_x", "With", &mut st.x, &groups, &said),
                "accuracy" => combo(ui, "stats_x", "In truth", &mut st.x, &groups, &said),
                _ => combo(ui, "stats_x", "After", &mut st.x, &numbers, &said),
            },
            Need::Fields => {
                ui.horizontal_wrapped(|ui| {
                    caption(ui, if matches!(st.test, "linear" | "logistic") { "By" } else { "Columns" });
                    for n in numbers.iter().filter(|n| !(test.needs.contains(&Need::Y) && **n == st.y)) {
                        let mut on = st.fields.contains(n);
                        if ui.toggle_value(&mut on, said(n)).changed() {
                            if on {
                                st.fields.push(n.clone());
                            } else {
                                st.fields.retain(|f| f != n);
                            }
                        }
                    }
                });
            }
            Need::Mu => {
                ui.horizontal(|ui| {
                    let l = caption(ui, "Against");
                    ui.add(egui::DragValue::new(&mut st.mu).speed(0.1)).labelled_by(l.id);
                });
            }
            Need::K => {
                ui.horizontal(|ui| {
                    let l = caption(ui, "How many groups");
                    ui.add(egui::DragValue::new(&mut st.k).range(2..=12)).labelled_by(l.id);
                });
            }
            Need::Near => {
                ui.horizontal(|ui| {
                    caption(ui, "Neighbours");
                    let now = NEAR.iter().find(|n| n.0 == st.near).map_or("Automatic", |n| n.1);
                    let r = egui::ComboBox::from_id_salt("stats_near").width(140.0).selected_text(tl!(now)).show_ui(ui, |ui| {
                        for (id, name) in NEAR {
                            ui.selectable_value(&mut st.near, id, tl!(name));
                        }
                    });
                    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Neighbours")));
                    if st.near == "nearest" {
                        let r = ui.add(egui::DragValue::new(&mut st.nearest).range(1..=50));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!("How many")));
                    }
                    if st.near == "distance" {
                        let r = ui.add(egui::DragValue::new(&mut st.reach).range(1.0..=1e6).speed(50.0).suffix(" m"));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!("Distance")));
                    }
                });
            }
        }
    }
    if st.test == "correlation" {
        ui.horizontal(|ui| {
            caption(ui, "Method");
            for (id, name) in METHODS {
                ui.selectable_value(&mut st.method, id, tl!(name));
            }
        });
    }
    if st.test == "accuracy" {
        ui.horizontal(|ui| {
            let l = caption(ui, "Areas (ha)");
            let r = ui.add(egui::TextEdit::singleline(&mut st.areas).hint_text("Forest 1200; Rice 800").desired_width(170.0));
            r.labelled_by(l.id)
                .on_hover_text(tl!("Each class's area on the map: the accuracy is weighted by it and the true areas are estimated"));
        });
    }
    if let From::Layer(n) = &from {
        let any = app.session.map().layers.iter().any(|l| l.name == *n && !l.selection.is_empty());
        st.selected &= any;
        ui.add_enabled(any, egui::Checkbox::new(&mut st.selected, tl!("Selected only")));
    } else {
        st.selected = false;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let run_it = egui::Button::new(RichText::new(tl!("▶ Run")).color(t.on_accent)).fill(t.accent);
        if ui.add(run_it).clicked() {
            run(app);
        }
        if !app.ui.stats.answers.is_empty() && ui.button(tl!("Clear Results")).clicked() {
            app.ui.stats.answers.clear();
        }
    });
    if let Some(e) = &app.ui.stats.error {
        ui.colored_label(t.red, e);
    }
}

/// A result: what was found, its chart and tables, and where to send them.
fn answer(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, i: usize) -> bool {
    let mut keep = true;
    let mut map_it = false;
    let Some(mut a) = app.ui.stats.answers.get_mut(i).map(|a| {
        std::mem::replace(
            a,
            Answer {
                from: a.from.clone(),
                title: String::new(),
                asked: String::new(),
                params: Value::Null,
                v: Value::Null,
                tex: None,
                open: false,
                small: false,
            },
        )
    }) else {
        return true;
    };
    egui::Frame::NONE.fill(t.pane).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(8).inner_margin(egui::Margin::same(12)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui.selectable_label(false, if a.open { "▾" } else { "▸" }).on_hover_text(tl!("Show or fold")).clicked() {
                    a.open = !a.open;
                }
                ui.label(RichText::new(&a.title).strong());
                ui.add(egui::Label::new(RichText::new(&a.asked).color(t.text_dim)).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                        keep = false;
                    }
                });
            });
            let said = finding(&a.v);
            ui.label(RichText::new(&said).size(14.0));
            if !a.open {
                return;
            }
            ui.add_space(4.0);
            if a.v["chart"].is_object() {
                let w = ui.available_width().clamp(200.0, 560.0);
                let h = (w * 0.62).round();
                let key = format!("{w}#{}#{}", app.session.revision, app.ui.sheet.book.generation);
                if a.tex.as_ref().is_none_or(|x| x.0 != key) {
                    let img = plotsend::picture(app, &a.from, &a.v["chart"], (w, h), ui.ctx().pixels_per_point());
                    a.tex = Some((key, img.map(|i| ui.ctx().load_texture("stats_chart", i, egui::TextureOptions::LINEAR))));
                }
                match a.tex.as_ref().map(|x| &x.1) {
                    Some(Ok(tex)) => {
                        ui.image((tex.id(), vec2(w, h)));
                    }
                    Some(Err(e)) => {
                        ui.colored_label(t.text_dim, e);
                    }
                    None => {}
                }
            }
            for (k, table) in a.v["tables"].as_array().into_iter().flatten().enumerate() {
                ui.add_space(4.0);
                ui.label(RichText::new(tl!(table["title"].as_str().unwrap_or(""))).small().strong().color(t.text_dim));
                let row = |v: &Value| v.as_array().into_iter().flatten().map(|c| c.as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
                egui::ScrollArea::horizontal().id_salt(("stats_table", i, k)).show(ui, |ui| {
                    egui::Grid::new(("stats_grid", i, k)).striped(true).spacing(vec2(14.0, 3.0)).show(ui, |ui| {
                        for h in row(&table["heads"]) {
                            ui.label(RichText::new(tl!(&h)).small().strong());
                        }
                        ui.end_row();
                        for r in table["rows"].as_array().into_iter().flatten().take(60) {
                            for c in row(r) {
                                ui.label(tl!(&c));
                            }
                            ui.end_row();
                        }
                    });
                });
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if a.v["toLayer"] == true && matches!(a.from, From::Layer(_)) {
                    let b = egui::Button::new(RichText::new(tl!("Show on the Map")).color(t.on_accent)).fill(t.accent).small();
                    map_it = ui.add(b).on_hover_text(tl!("A new layer with what each feature got, coloured by it")).clicked();
                }
                let piece = || piece(&a.from, &a.title, &a.asked, &a.v);
                plotsend::buttons(app, ui, &piece);
                if ui.small_button(tl!("Copy")).on_hover_text(tl!("What was found, as text")).clicked() {
                    ui.ctx().copy_text(said.clone());
                }
            });
        },
    );
    if map_it {
        let p = with_data(app, &a.from, &a.params);
        match app.run("stats.toLayer", p) {
            Ok(_) => crate::doctabs::leave(app),
            Err(e) => app.session.notify(e, true),
        }
    }
    if let Some(slot) = app.ui.stats.answers.get_mut(i) {
        *slot = a;
    }
    keep
}

/// The project's setting key for the results.
pub(crate) const KEY: &str = "statistics";

/// The largest result kept with the project, as text.
const MOST: usize = 2 << 20;

/// What the project keeps of the results when it is saved (none when there are none).
pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let one = |a: &Answer| {
        let (kind, name) = match &a.from {
            From::Sheet(n) => ("sheet", n),
            From::Layer(n) => ("layer", n),
            From::Table(n) => ("table", n),
        };
        json!({"from": kind, "name": name, "title": a.title, "asked": a.asked, "params": a.params, "result": a.v})
    };
    let all: Vec<Value> = app.ui.stats.answers.iter().filter(|a| a.small).map(one).collect();
    (!all.is_empty()).then(|| json!({"answers": all}))
}

/// Keeps the results with the project (when saved).
pub fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) => {
            settings.insert(KEY.to_string(), v);
        }
    }
}

/// The results the project now open kept.
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let text = |a: &Value, k: &str| a[k].as_str().unwrap_or_default().to_string();
    let answers = v["answers"].as_array().into_iter().flatten().take(30).map(|a| {
        let name = text(a, "name");
        let from = match a["from"].as_str() {
            Some("sheet") => From::Sheet(name),
            Some("table") => From::Table(name),
            _ => From::Layer(name),
        };
        Answer {
            from,
            title: text(a, "title"),
            asked: text(a, "asked"),
            params: a["params"].clone(),
            v: a["result"].clone(),
            tex: None,
            open: false,
            small: true,
        }
    });
    app.ui.stats = State { answers: answers.collect(), ..State::default() };
}

/// Each result in a line: the test, what was asked of what, and what was found.
pub(crate) fn findings(app: &RustGisApp) -> Vec<String> {
    let one = |a: &Answer| {
        let (From::Sheet(n) | From::Layer(n) | From::Table(n)) = &a.from;
        format!("{} ({}; {n}): {}", a.title, a.asked, finding(&a.v))
    };
    app.ui.stats.answers.iter().rev().map(one).collect()
}

/// The Statistics tab, filling `ui`.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.canvas).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        let wide = ui.available_width() > 620.0;
        let rect = ui.available_rect_before_wrap();
        let side = if wide { 290.0 } else { 0.0 };
        if wide {
            let r = egui::Rect::from_min_max(rect.min, egui::pos2(rect.min.x + side, rect.max.y));
            let mut left = ui.new_child(egui::UiBuilder::new().max_rect(r));
            left.painter().rect_filled(r, 0.0, t.pane);
            left.painter().line_segment([r.right_top(), r.right_bottom()], egui::Stroke::new(1.0, t.border));
            egui::ScrollArea::vertical().id_salt("stats_ask").auto_shrink([false, false]).show(&mut left, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::same(10)).show(ui, |ui| ask(app, ui, &t));
            });
        }
        let r = egui::Rect::from_min_max(egui::pos2(rect.min.x + side, rect.min.y), rect.max);
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(r));
        egui::ScrollArea::vertical().id_salt("stats_answers").auto_shrink([false, false]).show(&mut right, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                if !wide {
                    egui::CollapsingHeader::new(tl!("Data and Test")).default_open(true).show(ui, |ui| ask(app, ui, &t));
                }
                needs(app, ui, &t);
                ui.add_space(8.0);
                let mut gone = Vec::new();
                for i in 0..app.ui.stats.answers.len() {
                    if !answer(app, ui, &t, i) {
                        gone.push(i);
                    }
                    ui.add_space(8.0);
                }
                for i in gone.into_iter().rev() {
                    app.ui.stats.answers.remove(i);
                }
            });
        });
        ui.allocate_rect(rect, egui::Sense::hover());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_asked_and_its_answer_sent_everywhere() {
        let mut app = RustGisApp::with_sample();
        let mut csv = "Province,Crop,Year,Yield\n".to_string();
        for i in 0..40 {
            let crop = if i % 2 == 0 { "Rice" } else { "Maize" };
            csv += &format!(
                "{},{crop},{},{}\n",
                ["Takeo", "Kandal"][i % 4 / 2],
                2015 + i / 5,
                3.0 + (i % 5) as f64 * 0.1 + if i % 2 == 0 { 0.0 } else { 1.0 }
            );
        }
        crate::sheetview::open_file(&mut app, "yields.csv", csv.as_bytes());
        app.ui.stats.from = Some(From::Sheet("yields".into()));
        app.ui.stats.test = "ttest";
        let from = From::Sheet("yields".into());
        app.ui.stats.columns = columns(&mut app, &from);
        fill(&mut app.ui.stats);
        app.ui.stats.by = "Crop".into();
        assert_eq!(app.ui.stats.y, "Yield");
        run(&mut app);
        assert_eq!(app.ui.stats.error, None);
        let said = finding(&app.ui.stats.answers[0].v);
        assert!(said.starts_with("The mean Yield of Maize is higher than that of Rice"), "{said}");
        // It draws, wide and narrow.
        for width in [1100.0, 420.0] {
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(width, 800.0)).build_ui_state(
                move |ui, app: &mut RustGisApp| {
                    if !fonts {
                        crate::theme::install_fonts(ui.ctx(), &[], None);
                        fonts = true;
                        return;
                    }
                    show(app, ui);
                },
                app,
            );
            h.run_steps(3);
            app = std::mem::replace(h.state_mut(), RustGisApp::with_sample());
        }
        assert!(app.ui.stats.answers[0].tex.as_ref().is_some_and(|t| t.1.is_ok()));
        let a = &app.ui.stats.answers[0];
        let piece = Piece {
            from: from.clone(),
            title: "Yield by Crop".into(),
            caption: said,
            chart: Some(a.v["chart"].clone()),
            tables: vec![("Groups".into(), vec![vec!["a".into(), "b".into()], vec!["1".into(), "=2".into()]])],
        };
        plotsend::send_all_for_tests(&mut app, &piece);
        assert_eq!(app.session.project.layouts.len(), 1);
        assert_eq!(app.session.project.presentations.len(), 1);
        assert_eq!(app.ui.dash.cards.last().map(|c| c.kind), Some(crate::dashboard::Kind::Plot));
        assert!(app.ui.document.blocks.len() >= 5);
        assert_eq!(app.ui.sheet.book.range_rows("'Yield by Crop'!A5:B6").unwrap(), vec![vec!["a", "b"], vec!["1", " =2"]]);
        // Every test finds columns of the layer to begin with.
        let id = app.session.map().layers.iter().find(|l| !l.is_raster()).map(|l| l.name.clone()).unwrap();
        app.ui.stats.columns = columns(&mut app, &From::Layer(id));
        assert_eq!(areas("Dense forest 1,200; Rice = 80.5"), json!({"Dense forest": 1200.0, "Rice": 80.5}));
        for t in TESTS {
            app.ui.stats.test = t.id;
            fill(&mut app.ui.stats);
            assert!(params(&app.ui.stats)["test"] == t.id);
        }
    }
}
