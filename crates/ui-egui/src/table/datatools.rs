//! The attribute table's Data Tools window: a spreadsheet's and Power Query's column work on the
//! table shown — Clean, Split & Merge, Extract, Add Column, Conditional Column, Duplicates, Group
//! By, Unpivot and Pivot — each previewed on the first rows before it runs, each one Undo step.

use egui::{RichText, Ui};
use rustgis_engine::cmd::tabletools::{self, CleanOptions};
use rustgis_engine::data::{Dataset, FieldType, Value};
use serde_json::{Value as Json, json};

use super::ViewKey;
use crate::RustGisApp;

/// The window's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tab {
    #[default]
    Clean,
    Split,
    Extract,
    Column,
    Conditional,
    Duplicates,
    Group,
    Unpivot,
}

const TABS: [(Tab, &str); 8] = [
    (Tab::Clean, "Clean"),
    (Tab::Split, "Split & Merge"),
    (Tab::Extract, "Extract"),
    (Tab::Column, "Add Column"),
    (Tab::Conditional, "Conditional Column"),
    (Tab::Duplicates, "Duplicates"),
    (Tab::Group, "Group By"),
    (Tab::Unpivot, "Unpivot"),
];

/// One rule of a Conditional Column: if `field` `op` `value` then `output`.
#[derive(Clone, Debug)]
pub struct Rule {
    pub field: String,
    pub op: usize,
    pub value: String,
    pub output: String,
}

/// The window's choices, kept while the table stays open.
#[derive(Clone, Debug)]
pub struct State {
    pub open: bool,
    pub tab: Tab,
    /// The table the choices are for: they reset for another.
    view: Option<ViewKey>,
    pub field: String,
    pub op: usize,
    pub find: String,
    pub with: String,
    pub match_case: bool,
    pub whole_cell: bool,
    pub text: String,
    pub number: f64,
    pub decimals: i32,
    pub delimiter: String,
    pub at: usize,
    pub merge: Vec<String>,
    pub separator: String,
    pub what: usize,
    pub count: usize,
    pub start: usize,
    pub end: String,
    pub name: String,
    pub kind: usize,
    pub by: String,
    pub stat: usize,
    pub ascending: bool,
    pub classes: usize,
    pub rules: Vec<Rule>,
    pub otherwise: String,
    pub numeric_output: bool,
    pub keys: Vec<String>,
    pub ignore_case: bool,
    pub group_by: Vec<String>,
    pub aggregates: Vec<(String, usize)>,
    pub selected_only: bool,
    pub columns: Vec<String>,
    pub attribute: String,
    pub value_name: String,
    /// The last run's answer: (ok, message).
    pub said: Option<(bool, String)>,
    /// The layer the tools act on, when not the attribute table's (a Spreadsheet sheet's
    /// linked layer).
    pub layer: Option<u32>,
    /// How many changes the tools have made: a sheet showing the data loads it again after one.
    pub runs: u64,
}

impl Default for State {
    fn default() -> Self {
        State {
            open: false,
            tab: Tab::Clean,
            view: None,
            layer: None,
            runs: 0,
            field: String::new(),
            op: 0,
            find: String::new(),
            with: String::new(),
            match_case: false,
            whole_cell: false,
            text: String::new(),
            number: 1.0,
            decimals: 0,
            delimiter: ",".into(),
            at: 0,
            merge: Vec::new(),
            separator: " ".into(),
            what: 0,
            count: 3,
            start: 0,
            end: String::new(),
            name: String::new(),
            kind: 0,
            by: String::new(),
            stat: 0,
            ascending: false,
            classes: 5,
            rules: vec![Rule { field: String::new(), op: 0, value: String::new(), output: String::new() }],
            otherwise: String::new(),
            numeric_output: false,
            keys: Vec::new(),
            ignore_case: true,
            group_by: Vec::new(),
            aggregates: vec![(String::new(), 0)],
            selected_only: false,
            columns: Vec::new(),
            attribute: "Attribute".into(),
            value_name: "Value".into(),
            said: None,
        }
    }
}

/// Clean's operations: (op, label, what it needs).
const CLEAN: [(&str, &str); 15] = [
    ("trim", "Trim spaces at the ends"),
    ("clean", "Clean: non-printing characters, zero-width spaces, double spaces"),
    ("upper", "UPPER CASE"),
    ("lower", "lower case"),
    ("proper", "Proper Case"),
    ("latinDigits", "Khmer digits to 0-9"),
    ("khmerDigits", "0-9 to Khmer digits"),
    ("replace", "Replace values"),
    ("prefix", "Add a prefix"),
    ("suffix", "Add a suffix"),
    ("fillEmpty", "Fill empty cells with a value"),
    ("round", "Round"),
    ("multiply", "Multiply by"),
    ("add", "Add a number"),
    ("abs", "Absolute value"),
];

const EXTRACT: [(&str, &str); 10] = [
    ("first", "First characters"),
    ("last", "Last characters"),
    ("range", "Characters from a position"),
    ("before", "Text before a delimiter"),
    ("after", "Text after a delimiter"),
    ("between", "Text between delimiters"),
    ("digits", "Digits only"),
    ("letters", "Without digits"),
    ("number", "The first number (as a decimal field)"),
    ("length", "Length"),
];

const KINDS: [(&str, &str); 10] = [
    ("rank", "Rank"),
    ("runningTotal", "Running total"),
    ("percentOfTotal", "Percentage of total"),
    ("groupStat", "Group statistic (as SUMIF, AVERAGEIF)"),
    ("difference", "Difference from the row above"),
    ("zScore", "Z-score"),
    ("minMax", "Scaled 0 to 1"),
    ("bin", "Equal-interval class"),
    ("quantile", "Quantile class"),
    ("index", "Row number"),
];

const STATS: [(&str, &str); 8] = [
    ("sum", "Sum"),
    ("mean", "Mean"),
    ("median", "Median"),
    ("min", "Minimum"),
    ("max", "Maximum"),
    ("count", "Count"),
    ("countDistinct", "Count distinct"),
    ("stdDev", "Standard deviation"),
];

const AGGREGATES: [(&str, &str); 11] = [
    ("count", "Count rows"),
    ("sum", "Sum"),
    ("mean", "Mean"),
    ("median", "Median"),
    ("min", "Minimum"),
    ("max", "Maximum"),
    ("countDistinct", "Count distinct"),
    ("stdDev", "Standard deviation"),
    ("first", "First"),
    ("last", "Last"),
    ("concat", "List the distinct values"),
];

/// Conditional Column's comparisons: (label, SQL template with {f} and {v}).
const CONDITIONS: [(&str, &str); 10] = [
    ("equals", "{f} = {v}"),
    ("does not equal", "{f} <> {v}"),
    ("is greater than", "{f} > {v}"),
    ("is at least", "{f} >= {v}"),
    ("is less than", "{f} < {v}"),
    ("is at most", "{f} <= {v}"),
    ("contains", "{f} LIKE {like}"),
    ("begins with", "{f} LIKE {begins}"),
    ("is empty", "{f} IS NULL"),
    ("is not empty", "{f} IS NOT NULL"),
];

/// Opens the window on `field` of the table shown (or as it was).
pub fn open(st: &mut State, field: Option<&str>, tab: Option<Tab>) {
    st.open = true;
    if let Some(f) = field {
        st.field = f.to_string();
    }
    if let Some(t) = tab {
        st.tab = t;
    }
    st.said = None;
}

/// The target parameters for the table shown.
fn target(key: ViewKey, app: &RustGisApp) -> Json {
    match key {
        ViewKey::Layer(_) => app.table.tools.layer.or(app.session.table_layer).map_or(json!({}), |id| json!({"layer": id})),
        ViewKey::Table(id) => json!({"table": id}),
    }
}

/// A combo box of `fields` (an empty choice reads "none").
fn field_combo(ui: &mut Ui, id: &str, label: &str, fields: &[String], value: &mut String) {
    let shown = if value.is_empty() { tl!("(choose)").to_string() } else { value.clone() };
    egui::ComboBox::new(id, tl!(label)).selected_text(shown).width(180.0).height(320.0).show_ui(ui, |ui| {
        for f in fields {
            ui.selectable_value(value, f.clone(), f);
        }
    });
}

/// A combo box of labelled choices.
fn choice_combo(ui: &mut Ui, id: &str, label: &str, choices: &[(&str, &str)], value: &mut usize) {
    let shown = choices.get(*value).map_or("", |c| c.1);
    egui::ComboBox::new(id, tl!(label)).selected_text(tl!(shown)).width(260.0).show_ui(ui, |ui| {
        for (i, (_, l)) in choices.iter().enumerate() {
            ui.selectable_value(value, i, tl!(l));
        }
    });
}

/// Checkboxes for several fields, kept in the table's order.
fn fields_checks(ui: &mut Ui, id: &str, fields: &[String], chosen: &mut Vec<String>) {
    egui::ScrollArea::vertical().id_salt(id).max_height(120.0).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for f in fields {
                let mut on = chosen.contains(f);
                if ui.checkbox(&mut on, f).changed() {
                    if on {
                        chosen.push(f.clone());
                    } else {
                        chosen.retain(|c| c != f);
                    }
                }
            }
        });
    });
    chosen.sort_by_key(|c| fields.iter().position(|f| f == c));
}

/// The first rows' cells of `field` that hold something: (row, value), at most `n`.
fn sample(ds: &Dataset, field: &str, n: usize) -> Vec<(usize, Value)> {
    let Some(fi) = ds.field_index(field) else { return Vec::new() };
    (0..ds.features.len()).map(|r| (r, ds.value(r, fi).clone())).filter(|(_, v)| !v.is_null()).take(n).collect()
}

fn shown(v: &Value) -> String {
    match v {
        Value::Null => "∅".into(),
        other => other.to_string(),
    }
}

/// The before-and-after preview grid.
fn preview(ui: &mut Ui, rows: &[(String, String)]) {
    if rows.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(tl!("Preview of the first rows")).small().weak());
    egui::Grid::new("datatools_preview").striped(true).num_columns(2).spacing([16.0, 2.0]).show(ui, |ui| {
        ui.label(RichText::new(tl!("Before")).strong());
        ui.label(RichText::new(tl!("After")).strong());
        ui.end_row();
        for (a, b) in rows {
            ui.label(a);
            ui.label(if a == b { RichText::new(b).weak() } else { RichText::new(b).color(ui.visuals().hyperlink_color) });
            ui.end_row();
        }
    });
}

/// The SQL literal for `text`: a number as it is, else quoted.
fn literal(text: &str, numeric_field: bool) -> String {
    let t = text.trim();
    if numeric_field && t.parse::<f64>().is_ok() { t.to_string() } else { format!("'{}'", t.replace('\'', "''")) }
}

/// Conditional Column's rules as a CASE expression.
pub fn conditional_expression(rules: &[Rule], otherwise: &str, numeric_output: bool, numeric: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut parts = Vec::new();
    for r in rules.iter().filter(|r| !r.field.is_empty()) {
        let (_, template) = CONDITIONS.get(r.op)?;
        let f = format!("\"{}\"", r.field.replace('"', "\"\""));
        let v = r.value.trim();
        let condition = template
            .replace("{f}", &f)
            .replace("{v}", &literal(v, numeric(&r.field)))
            .replace("{like}", &format!("'%{}%'", v.replace('\'', "''")))
            .replace("{begins}", &format!("'{}%'", v.replace('\'', "''")));
        parts.push(format!("WHEN {condition} THEN {}", literal(&r.output, numeric_output)));
    }
    if parts.is_empty() {
        return None;
    }
    let otherwise = if otherwise.trim().is_empty() { "NULL".to_string() } else { literal(otherwise, numeric_output) };
    Some(format!("CASE {} ELSE {otherwise} END", parts.join(" ")))
}

/// Runs a Data Tools command on the table shown; says what happened in the window. A new table
/// (Group By, Unpivot) opens in place of the input.
fn run(app: &mut RustGisApp, key: ViewKey, id: &str, mut p: Json) {
    if let (Json::Object(m), Json::Object(t)) = (&mut p, target(key, app)) {
        m.extend(t);
    }
    let said = match app.run_by_user(id, p) {
        Ok(r) => {
            if let Some(table) = r.get("table").and_then(Json::as_u64) {
                app.session.table_layer = None;
                app.session.table_standalone = u32::try_from(table).ok();
            }
            app.map.invalidate();
            app.table.tools.runs += 1;
            (true, summary(id, &r))
        }
        Err(e) => (false, e),
    };
    app.table.tools.said = Some(said);
}

/// What a command's answer says, in a line.
fn summary(id: &str, r: &Json) -> String {
    let n = |k: &str| r.get(k).and_then(Json::as_u64).unwrap_or(0).to_string();
    let name = |k: &str| r.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    match id {
        "table.clean" => crate::i18n::fmt("{n} cells changed", &[("n", &n("changed"))]),
        "table.fill" => crate::i18n::fmt("{n} empty cells filled", &[("n", &n("changed"))]),
        "table.split" => {
            crate::i18n::fmt("New fields: {fields}", &[("fields", &r.get("fields").map(|f| f.to_string()).unwrap_or_default())])
        }
        "table.duplicates" => crate::i18n::fmt("{n} duplicate rows in {g} groups", &[("n", &n("duplicates")), ("g", &n("groups"))]),
        "table.groupBy" | "table.unpivot" => crate::i18n::fmt("New table {name}: {n} rows", &[("name", &name("name")), ("n", &n("rows"))]),
        _ => crate::i18n::fmt("New field {name}", &[("name", &name("field"))]),
    }
}

/// Opens the tools, or folds them away when open (the table's Tools button).
pub fn toggle(st: &mut State) {
    if st.open {
        st.open = false;
    } else {
        open(st, None, None);
    }
}

/// The tools, while open, as a strip under the header of the table they act on (not a window
/// over the others): its tabs, the one chosen, what the last change did, and ✕ to fold it away.
pub fn strip(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey) {
    if !app.table.tools.open {
        return;
    }
    let ds_fields: Vec<(String, FieldType)> =
        dataset(app, key).map(|d| d.fields.iter().map(|f| (f.name.clone(), f.ty)).collect()).unwrap_or_default();
    if app.table.tools.view != Some(key) {
        let open = app.table.tools.open;
        let layer = app.table.tools.layer;
        let field = std::mem::take(&mut app.table.tools.field);
        let tab = app.table.tools.tab;
        let runs = app.table.tools.runs;
        app.table.tools = State { open, tab, layer, runs, view: Some(key), ..State::default() };
        if ds_fields.iter().any(|(f, _)| *f == field) {
            app.table.tools.field = field;
        }
    }
    let fields: Vec<String> = ds_fields.iter().map(|(f, _)| f.clone()).collect();
    let numbers: Vec<String> = ds_fields.iter().filter(|(_, t)| t.is_numeric()).map(|(f, _)| f.clone()).collect();
    let t = crate::theme::Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.pane).stroke(egui::Stroke::new(1.0, t.border)).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
            ui.label(RichText::new(tl!("Data Tools")).strong().size(12.0));
            ui.separator();
            for (tab, label) in TABS {
                ui.selectable_value(&mut app.table.tools.tab, tab, RichText::new(tl!(label)).size(12.0));
            }
            ui.separator();
            use crate::tablemap::{From, Which};
            let own = match key {
                ViewKey::Layer(_) => app
                    .table
                    .tools
                    .layer
                    .or(app.session.table_layer)
                    .and_then(|id| app.session.map().layer(id))
                    .map(|l| From::Layer(l.name.clone())),
                ViewKey::Table(id) => app.session.project.table(id).map(|t| From::Table(t.name.clone())),
            };
            for (which, label, tip) in [
                (Which::Join, tl!("Join"), tl!("Brings the columns of an Excel sheet or another table, by a name or code both have")),
                (Which::ToMap, tl!("To Map"), tl!("Points, lines and polygons from the coordinates in the rows")),
            ] {
                if ui.button(RichText::new(label).size(12.0)).on_hover_text(tip).clicked()
                    && let Some(own) = own.clone()
                {
                    crate::tablemap::toggle(app, which, own);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✕").on_hover_text(tl!("Fold the tools away")).clicked() {
                    app.table.tools.open = false;
                }
            });
        });
        egui::ScrollArea::vertical().id_salt(("data_tools_strip", app.table.tools.layer)).max_height(150.0).show(ui, |ui| {
            match app.table.tools.tab {
                Tab::Clean => clean_tab(app, ui, key, &fields),
                Tab::Split => split_tab(app, ui, key, &fields),
                Tab::Extract => extract_tab(app, ui, key, &fields),
                Tab::Column => column_tab(app, ui, key, &fields, &numbers),
                Tab::Conditional => conditional_tab(app, ui, key, &fields, &numbers),
                Tab::Duplicates => duplicates_tab(app, ui, key, &fields),
                Tab::Group => group_tab(app, ui, key, &fields),
                Tab::Unpivot => unpivot_tab(app, ui, key, &fields),
            }
        });
        let said = app.table.tools.said.clone();
        ui.horizontal(|ui| {
            if let Some((ok, said)) = said {
                let colour = if ok { ui.visuals().text_color() } else { ui.visuals().error_fg_color };
                ui.label(RichText::new(said).size(11.5).color(colour));
                ui.add_space(8.0);
            }
            ui.label(RichText::new(tl!("Undo (Ctrl+Z) takes each change back. With rows selected, only they change.")).small().weak());
        });
    });
}

/// The data of the table shown.
fn dataset(app: &RustGisApp, key: ViewKey) -> Option<&Dataset> {
    match key {
        ViewKey::Layer(_) => {
            app.table.tools.layer.or(app.session.table_layer).and_then(|id| app.session.map().layer(id)).map(|l| &l.dataset)
        }
        ViewKey::Table(id) => app.session.project.table(id).map(|t| &t.dataset),
    }
}

fn clean_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String]) {
    let st = &mut app.table.tools;
    field_combo(ui, "dt_clean_field", "Column", fields, &mut st.field);
    choice_combo(ui, "dt_clean_op", "Operation", &CLEAN, &mut st.op);
    let op = CLEAN.get(st.op).map_or("trim", |c| c.0);
    match op {
        "replace" => {
            ui.horizontal(|ui| {
                ui.label(tl!("Find"));
                ui.text_edit_singleline(&mut st.find);
                ui.label(tl!("Replace with"));
                ui.text_edit_singleline(&mut st.with);
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.match_case, tl!("Match case"));
                ui.checkbox(&mut st.whole_cell, tl!("Match the whole cell"));
            });
        }
        "prefix" | "suffix" | "fillEmpty" => {
            ui.horizontal(|ui| {
                ui.label(if op == "fillEmpty" { tl!("Value") } else { tl!("Text") });
                ui.text_edit_singleline(&mut st.text);
            });
        }
        "round" => {
            ui.add(egui::Slider::new(&mut st.decimals, -3..=8).text(tl!("decimals")));
        }
        "multiply" | "add" => {
            ui.add(egui::DragValue::new(&mut st.number).speed(0.1).prefix(if op == "add" { "+ " } else { "× " }));
        }
        _ => {}
    }
    let o = CleanOptions {
        find: st.find.clone(),
        with: st.with.clone(),
        match_case: st.match_case,
        whole_cell: st.whole_cell,
        text: st.text.clone(),
        value: st.text.clone(),
        decimals: st.decimals,
        number: st.number,
    };
    let field = st.field.clone();
    let rows: Vec<(String, String)> = dataset(app, key)
        .map(|ds| sample(ds, &field, 6))
        .unwrap_or_default()
        .iter()
        .map(|(_, v)| (shown(v), shown(&tabletools::clean_value(op, v, &o))))
        .collect();
    preview(ui, &rows);
    ui.horizontal(|ui| {
        if ui.add_enabled(!field.is_empty(), egui::Button::new(tl!("Apply"))).clicked() {
            let p = json!({"field": field, "op": op, "find": o.find, "with": o.with, "matchCase": o.match_case, "wholeCell": o.whole_cell,
                "text": o.text, "value": o.value, "decimals": o.decimals, "number": o.number});
            run(app, key, "table.clean", p);
        }
        if ui
            .add_enabled(!field.is_empty(), egui::Button::new(tl!("Fill Down")))
            .on_hover_text(tl!("Each empty cell takes the value above it."))
            .clicked()
        {
            run(app, key, "table.fill", json!({"field": field, "direction": "down"}));
        }
        if ui.add_enabled(!field.is_empty(), egui::Button::new(tl!("Fill Up"))).clicked() {
            run(app, key, "table.fill", json!({"field": field, "direction": "up"}));
        }
    });
}

fn split_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String]) {
    ui.label(RichText::new(tl!("Split Column")).strong());
    let st = &mut app.table.tools;
    field_combo(ui, "dt_split_field", "Column", fields, &mut st.field);
    ui.horizontal(|ui| {
        ui.label(tl!("Delimiter"));
        ui.add(egui::TextEdit::singleline(&mut st.delimiter).desired_width(60.0));
        for (d, l) in [(",", ","), (";", ";"), (" ", tl!("space")), ("-", "-"), ("/", "/"), ("|", "|")] {
            if ui.small_button(l).clicked() {
                st.delimiter = d.to_string();
            }
        }
    });
    let ats = [("each", "At each delimiter"), ("first", "At the first delimiter"), ("last", "At the last delimiter")];
    choice_combo(ui, "dt_split_at", "Split", &ats, &mut st.at);
    let (field, delimiter, at) = (st.field.clone(), st.delimiter.clone(), ats.get(st.at).map_or("each", |a| a.0));
    let rows: Vec<(String, String)> = dataset(app, key)
        .map(|ds| sample(ds, &field, 5))
        .unwrap_or_default()
        .iter()
        .map(|(_, v)| (shown(v), tabletools::split_text(&v.to_string(), &delimiter, at, 0, true).join("  |  ")))
        .collect();
    preview(ui, &rows);
    if ui.add_enabled(!field.is_empty(), egui::Button::new(tl!("Split into New Columns"))).clicked() {
        run(app, key, "table.split", json!({"field": field, "delimiter": delimiter, "at": at}));
    }
    ui.separator();
    ui.label(RichText::new(tl!("Merge Columns")).strong());
    let st = &mut app.table.tools;
    fields_checks(ui, "dt_merge", fields, &mut st.merge);
    ui.horizontal(|ui| {
        ui.label(tl!("Separator"));
        ui.add(egui::TextEdit::singleline(&mut st.separator).desired_width(60.0));
        ui.label(tl!("New column"));
        ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(140.0).hint_text("merged"));
    });
    let (merge, separator, name) = (st.merge.clone(), st.separator.clone(), st.name.clone());
    if ui.add_enabled(merge.len() >= 2, egui::Button::new(tl!("Merge into a New Column"))).clicked() {
        let mut p = json!({"fields": merge, "separator": separator});
        if !name.trim().is_empty() {
            p["name"] = json!(name);
        }
        run(app, key, "table.merge", p);
    }
}

fn extract_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String]) {
    let st = &mut app.table.tools;
    field_combo(ui, "dt_extract_field", "Column", fields, &mut st.field);
    choice_combo(ui, "dt_extract_what", "Extract", &EXTRACT, &mut st.what);
    let what = EXTRACT.get(st.what).map_or("first", |e| e.0);
    match what {
        "first" | "last" => {
            ui.add(egui::DragValue::new(&mut st.count).range(1..=1000).prefix(format!("{} ", tl!("characters:"))));
        }
        "range" => {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut st.start).range(0..=10_000).prefix(format!("{} ", tl!("from:"))));
                ui.add(egui::DragValue::new(&mut st.count).range(1..=1000).prefix(format!("{} ", tl!("characters:"))));
            });
        }
        "before" | "after" | "between" => {
            ui.horizontal(|ui| {
                ui.label(tl!("Delimiter"));
                ui.add(egui::TextEdit::singleline(&mut st.delimiter).desired_width(60.0));
                if what == "between" {
                    ui.label(tl!("and"));
                    ui.add(egui::TextEdit::singleline(&mut st.end).desired_width(60.0));
                }
            });
        }
        _ => {}
    }
    let (field, count, start, delimiter, end) = (st.field.clone(), st.count, st.start, st.delimiter.clone(), st.end.clone());
    let rows: Vec<(String, String)> = dataset(app, key)
        .map(|ds| sample(ds, &field, 6))
        .unwrap_or_default()
        .iter()
        .map(|(_, v)| {
            (shown(v), tabletools::extract_text(&v.to_string(), what, count, start, &delimiter, &end).map_or("∅".into(), |x| shown(&x)))
        })
        .collect();
    preview(ui, &rows);
    if ui.add_enabled(!field.is_empty(), egui::Button::new(tl!("Extract into a New Column"))).clicked() {
        run(
            app,
            key,
            "table.extract",
            json!({"field": field, "what": what, "count": count, "start": start, "delimiter": delimiter, "end": end}),
        );
    }
}

fn column_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String], numbers: &[String]) {
    let st = &mut app.table.tools;
    choice_combo(ui, "dt_kind", "Column", &KINDS, &mut st.kind);
    let kind = KINDS.get(st.kind).map_or("rank", |k| k.0);
    if kind == "groupStat" {
        choice_combo(ui, "dt_stat", "Statistic", &STATS, &mut st.stat);
    }
    let stat = STATS.get(st.stat).map_or("sum", |s| s.0);
    if kind != "index" {
        let pool = if kind == "groupStat" && matches!(stat, "count" | "countDistinct") { fields } else { numbers };
        field_combo(ui, "dt_kind_field", "Of the number field", pool, &mut st.field);
    }
    if !matches!(kind, "index" | "bin" | "quantile") {
        let mut by = st.by.clone();
        let mut options = vec![String::new()];
        options.extend(fields.iter().cloned());
        egui::ComboBox::new("dt_by", tl!("Within groups of"))
            .selected_text(if by.is_empty() { tl!("(the whole table)").to_string() } else { by.clone() })
            .show_ui(ui, |ui| {
                for f in &options {
                    ui.selectable_value(&mut by, f.clone(), if f.is_empty() { tl!("(the whole table)") } else { f });
                }
            });
        st.by = by;
    }
    match kind {
        "rank" => {
            ui.checkbox(&mut st.ascending, tl!("Rank 1 is the smallest"));
        }
        "bin" | "quantile" => {
            ui.add(egui::Slider::new(&mut st.classes, 2..=20).text(tl!("classes")));
        }
        _ => {}
    }
    ui.horizontal(|ui| {
        ui.label(tl!("New column"));
        ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(160.0).hint_text(tl!("named for you")));
    });
    let ready = kind == "index" || !st.field.is_empty();
    let mut p = json!({"kind": kind, "classes": st.classes, "order": if st.ascending { "ascending" } else { "descending" }, "stat": stat});
    if kind != "index" && !st.field.is_empty() {
        p["field"] = json!(st.field);
    }
    if !st.by.is_empty() {
        p["by"] = json!(st.by);
    }
    if !st.name.trim().is_empty() {
        p["name"] = json!(st.name.trim());
    }
    if ui.add_enabled(ready, egui::Button::new(tl!("Add Column"))).clicked() {
        run(app, key, "table.addColumn", p);
    }
}

fn conditional_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String], numbers: &[String]) {
    ui.label(
        RichText::new(tl!(
            "A new column whose value depends on others, as IF in a spreadsheet: the first rule that holds gives the value."
        ))
        .small(),
    );
    let st = &mut app.table.tools;
    let mut remove = None;
    for (i, rule) in st.rules.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(if i == 0 { tl!("If") } else { tl!("Else if") });
            field_combo(ui, &format!("dt_rule_field_{i}"), "", fields, &mut rule.field);
            egui::ComboBox::new(format!("dt_rule_op_{i}"), "").selected_text(tl!(CONDITIONS.get(rule.op).map_or("", |c| c.0))).show_ui(
                ui,
                |ui| {
                    for (k, (label, _)) in CONDITIONS.iter().enumerate() {
                        ui.selectable_value(&mut rule.op, k, tl!(label));
                    }
                },
            );
            if rule.op < 8 {
                ui.add(egui::TextEdit::singleline(&mut rule.value).desired_width(90.0));
            }
            ui.label(tl!("then"));
            ui.add(egui::TextEdit::singleline(&mut rule.output).desired_width(100.0));
            if i > 0 && ui.small_button("×").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        st.rules.remove(i);
    }
    if ui.small_button(tl!("Add a Rule")).clicked() {
        st.rules.push(Rule { field: String::new(), op: 0, value: String::new(), output: String::new() });
    }
    ui.horizontal(|ui| {
        ui.label(tl!("Otherwise"));
        ui.add(egui::TextEdit::singleline(&mut st.otherwise).desired_width(120.0));
        ui.checkbox(&mut st.numeric_output, tl!("The values are numbers"));
    });
    ui.horizontal(|ui| {
        ui.label(tl!("New column"));
        ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(160.0).hint_text("class"));
    });
    let expression = conditional_expression(&st.rules, &st.otherwise, st.numeric_output, &|f| numbers.iter().any(|n| n == f));
    if let Some(e) = &expression {
        ui.label(RichText::new(e).monospace().small().weak());
    }
    let name = if st.name.trim().is_empty() { "class".to_string() } else { st.name.trim().to_string() };
    let numeric = st.numeric_output;
    if ui.add_enabled(expression.is_some(), egui::Button::new(tl!("Add Column"))).clicked()
        && let Some(e) = expression
    {
        let taken = dataset(app, key).is_some_and(|ds| ds.field_index(&name).is_some());
        let mut steps = Vec::new();
        if !taken {
            steps.push(("edit.addField", json!({"name": name, "type": if numeric { "double" } else { "text" }})));
        }
        steps.push(("edit.calculateField", json!({"field": name, "expression": e})));
        for (id, p) in steps {
            run(app, key, id, p);
            if app.table.tools.said.as_ref().is_some_and(|s| !s.0) {
                return;
            }
        }
        app.table.tools.said = Some((true, crate::i18n::fmt("Column {name} filled", &[("name", &name)])));
    }
}

fn duplicates_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String]) {
    ui.label(RichText::new(tl!("Rows that repeat an earlier row in the columns ticked (none ticked: every column).")).small());
    let st = &mut app.table.tools;
    fields_checks(ui, "dt_dup", fields, &mut st.keys);
    ui.checkbox(&mut st.ignore_case, tl!("Ignore case and spaces at the ends"));
    let p = json!({"fields": st.keys, "ignoreCase": st.ignore_case});
    let layer = matches!(key, ViewKey::Layer(_));
    ui.horizontal(|ui| {
        if layer && ui.button(tl!("Select Duplicates")).clicked() {
            let mut q = p.clone();
            q["action"] = json!("select");
            run(app, key, "table.duplicates", q);
        }
        if ui.button(tl!("Flag Occurrences")).on_hover_text(tl!("A new column: 1 for the first of each value, 2 for the second…")).clicked()
        {
            let mut q = p.clone();
            q["action"] = json!("flag");
            run(app, key, "table.duplicates", q);
        }
        if ui.button(tl!("Remove Duplicates")).on_hover_text(tl!("Deletes the second and later copies; Undo brings them back.")).clicked() {
            let mut q = p.clone();
            q["action"] = json!("remove");
            run(app, key, "table.duplicates", q);
        }
    });
}

fn group_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String]) {
    ui.label(RichText::new(tl!("A new table with a row for each group, as a pivot table's rows or Power Query's Group By.")).small());
    let st = &mut app.table.tools;
    ui.label(tl!("Group by"));
    fields_checks(ui, "dt_group", fields, &mut st.group_by);
    ui.label(tl!("Aggregates"));
    let mut remove = None;
    for (i, (field, stat)) in st.aggregates.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            egui::ComboBox::new(format!("dt_agg_stat_{i}"), "").selected_text(tl!(AGGREGATES.get(*stat).map_or("", |a| a.1))).show_ui(
                ui,
                |ui| {
                    for (k, (_, label)) in AGGREGATES.iter().enumerate() {
                        ui.selectable_value(stat, k, tl!(label));
                    }
                },
            );
            if *stat != 0 {
                ui.label(tl!("of"));
                field_combo(ui, &format!("dt_agg_field_{i}"), "", fields, field);
            }
            if i > 0 && ui.small_button("×").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        st.aggregates.remove(i);
    }
    if ui.small_button(tl!("Add an Aggregate")).clicked() {
        st.aggregates.push((String::new(), 1));
    }
    if matches!(key, ViewKey::Layer(_)) {
        ui.checkbox(&mut st.selected_only, tl!("Only the selected rows"));
    }
    let aggregates: Vec<Json> = st
        .aggregates
        .iter()
        .filter(|(f, s)| *s == 0 || !f.is_empty())
        .map(|(f, s)| {
            let stat = AGGREGATES.get(*s).map_or("count", |a| a.0);
            if *s == 0 { json!({"stat": stat}) } else { json!({"field": f, "stat": stat}) }
        })
        .collect();
    let p = json!({"by": st.group_by, "aggregates": aggregates, "selectedOnly": st.selected_only});
    if ui.add_enabled(!aggregates.is_empty(), egui::Button::new(tl!("Make the Grouped Table"))).clicked() {
        run(app, key, "table.groupBy", p);
    }
    ui.separator();
    if ui
        .button(tl!("Pivot Table…"))
        .on_hover_text(tl!("Groups down and across, as a spreadsheet's pivot table: the Pivot Table tool."))
        .clicked()
        && let Some(spec) = rustgis_engine::analysis::tool("pivotTable")
    {
        app.gp.open(Some(spec.id), &app.session);
    }
}

fn unpivot_tab(app: &mut RustGisApp, ui: &mut Ui, key: ViewKey, fields: &[String]) {
    ui.label(RichText::new(tl!("Turns columns into rows, as Power Query's Unpivot: a column per year becomes a row per year.")).small());
    let st = &mut app.table.tools;
    ui.label(tl!("Columns to turn into rows"));
    fields_checks(ui, "dt_unpivot", fields, &mut st.columns);
    ui.horizontal(|ui| {
        ui.label(tl!("Name column"));
        ui.add(egui::TextEdit::singleline(&mut st.attribute).desired_width(100.0));
        ui.label(tl!("Value column"));
        ui.add(egui::TextEdit::singleline(&mut st.value_name).desired_width(100.0));
    });
    let p = json!({"columns": st.columns, "attribute": st.attribute, "value": st.value_name});
    if ui.add_enabled(!st.columns.is_empty(), egui::Button::new(tl!("Make the Unpivoted Table"))).clicked() {
        run(app, key, "table.unpivot", p);
    }
}

/// The spreadsheet-style summary of a numeric column over the rows given: count, sum, average,
/// minimum and maximum, as a spreadsheet's status bar shows for the cells selected. `None` when
/// the column holds no numbers there.
pub fn quick_sum(ds: &Dataset, field: usize, rows: &[usize]) -> Option<String> {
    let mut n = 0usize;
    let mut sum = 0.0;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &r in rows.iter().take(200_000) {
        if let Some(x) = ds.value(r, field).as_f64() {
            n += 1;
            sum += x;
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    (n > 0).then(|| {
        let f = |x: f64| {
            if x.fract() == 0.0 && x.abs() < 1e15 {
                format!("{x:.0}")
            } else {
                format!("{x:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
            }
        };
        crate::i18n::fmt(
            "Count {n}, Sum {sum}, Average {mean}, Min {min}, Max {max}",
            &[("n", &n.to_string()), ("sum", &f(sum)), ("mean", &f(sum / n as f64)), ("min", &f(lo)), ("max", &f(hi))],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conditional_column_is_a_case_expression() {
        let rules = vec![
            Rule { field: "pop".into(), op: 2, value: "1000".into(), output: "large".into() },
            Rule { field: "name".into(), op: 6, value: "Prey".into(), output: "forest".into() },
        ];
        let e = conditional_expression(&rules, "small", false, &|f| f == "pop").unwrap();
        assert_eq!(e, "CASE WHEN \"pop\" > 1000 THEN 'large' WHEN \"name\" LIKE '%Prey%' THEN 'forest' ELSE 'small' END");
        let ds = rustgis_engine::data::Dataset::new(
            "t",
            rustgis_engine::data::GeometryType::None,
            vec![rustgis_engine::data::Field::new("pop", FieldType::Integer), rustgis_engine::data::Field::new("name", FieldType::Text)],
        );
        rustgis_engine::cmd::edit::check_calculation(&e, &ds).unwrap();
        assert!(conditional_expression(&[], "", false, &|_| false).is_none());
    }
}
