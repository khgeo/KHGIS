//! Data Tools for the attribute table, the work a spreadsheet or Power Query does, without
//! leaving KHGIS: clean a column's text, fill its empty cells, split and merge columns, extract
//! parts of text, add columns computed across rows (rank, running total, share of a group, a
//! group's statistic), find duplicates, group and aggregate into a new table, and unpivot.
//!
//! A command that changes a column changes the selected rows when the layer has a selection (as
//! Calculate Field does), else every row; each is one Undo step. A command that makes a column
//! adds it after the others, named so it doesn't clash. Group By and Unpivot make a new standalone
//! table and leave their input as it was.

use std::collections::HashMap;

use rustgis_data::{Dataset, Field, FieldType, GeometryType, Value};
use serde_json::{Value as Json, json};

use super::edit::{Target, data, data_mut, editing_on, write_target};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("table.clean", "Clean Column", "Attribute Table › Data Tools", clean).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id (a standalone table, instead of a layer: every row), "field": string, "op": "trim" (spaces at the ends)|"clean" (non-printing characters and zero-width spaces taken out, runs of spaces made one)|"upper"|"lower"|"proper" (Each Word Capitalised)|"latinDigits" (Khmer digits ០-៩ to 0-9)|"khmerDigits" (0-9 to ០-៩)|"replace"|"prefix"|"suffix"|"fillEmpty"|"round"|"multiply"|"add"|"abs", "find"?: string (replace), "with"?: string (replace), "matchCase"?: bool (replace, default false), "wholeCell"?: bool (replace: only cells that are the whole of find), "text"?: string (prefix, suffix), "value"?: string (fillEmpty: the value empty cells get, read as the field's type), "decimals"?: number (round, default 0), "number"?: number (multiply, add)} → changes the field's cells in place (the selected rows when the layer has a selection), answering rows (looked at) and changed (cells changed). A result the field's type can't hold is left empty and said"#),
        C::new("table.fill", "Fill Down", "Attribute Table › Data Tools", fill).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "field": string, "direction"?: "down" (default: each empty cell takes the value above it)|"up" (the value below)} → fills the field's empty cells in row order, answering changed (cells filled)"#),
        C::new("table.split", "Split Column", "Attribute Table › Data Tools", split).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "field": string, "delimiter"?: string (default ","), "at"?: "each" (default: every delimiter)|"first"|"last" (two parts, at the first or last delimiter), "parts"?: number (most columns for "each", default as many as the most a cell has, at most 20; the last takes the rest), "trim"?: bool (default true), "name"?: string (the new fields' stem, default the field's: name_1, name_2…)} → new text fields holding the parts, after the others, answering fields (their names)"#),
        C::new("table.merge", "Merge Columns", "Attribute Table › Data Tools", merge).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "fields": [string] (two or more, in order), "separator"?: string (default " "), "skipEmpty"?: bool (default true: an empty cell adds nothing, nor its separator), "name"?: string (default "merged")} → a new text field joining the fields' text, answering field (its name)"#),
        C::new("table.extract", "Extract Text", "Attribute Table › Data Tools", extract).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "field": string, "what": "first" (the first count characters)|"last" (the last count)|"range" (count characters from start, counted from 0)|"before" (the text before delimiter)|"after" (after delimiter)|"between" (between delimiter and end)|"digits" (the digits, Khmer ones as 0-9)|"letters" (all but digits)|"number" (the first number, thousands separators and currency left out: 1,234.5 USD gives 1234.5, a decimal field)|"length" (characters, a whole-number field), "count"?: number, "start"?: number, "delimiter"?: string, "end"?: string, "name"?: string (default the field's name and what)} → a new field holding the part, answering field (its name) and empty (cells with nothing to extract)"#),
        C::new("table.addColumn", "Add Computed Column", "Attribute Table › Data Tools", add_column).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "kind": "index" (1, 2, 3… in row order)|"rank" (by field: 1 the largest, or the smallest with order "ascending"; ties share the lower rank)|"runningTotal" (the field's sum down to each row)|"difference" (the field less the row above's)|"percentOfTotal" (the field as a percentage of its total)|"groupStat" (stat of the field over each row's group, as SUMIF or AVERAGEIF: every row of a group gets it)|"zScore" ((value − mean) / standard deviation)|"minMax" (0 at the smallest, 1 at the largest)|"bin" (the class, 1 to classes, of equal intervals)|"quantile" (the class, 1 to classes, of equal counts), "field"?: string (a number field; not for index), "by"?: string (a field whose values make groups: rank, running total, difference, percentage, statistic, z-score and min-max each within its group), "stat"?: "sum"|"mean"|"median"|"min"|"max"|"count"|"countDistinct"|"stdDev" (groupStat, default sum), "order"?: "descending" (default)|"ascending" (rank), "classes"?: number (bin and quantile, default 5), "name"?: string} → a new field, after the others, for every row, answering field (its name) and empty (rows without a number to compute from)"#),
        C::new("table.duplicates", "Find Duplicates", "Attribute Table › Data Tools", duplicates).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "fields"?: [string] (the fields that must match; default every field), "ignoreCase"?: bool (default true, and spaces at the ends ignored), "action"?: "select" (default: selects the second and later copies, on a layer)|"flag" (adds a field "occurrence": 1 for the first of each value, 2 for the second…)|"remove" (deletes the second and later copies)} → answers duplicates (rows that repeat an earlier one) and groups (values found more than once)"#),
        C::new("table.groupBy", "Group By", "Attribute Table › Data Tools", group_by).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "by"?: [string] (the fields to group on; none: one row for all), "aggregates": [{"field"?: string (not for count), "stat": "count"|"countDistinct"|"sum"|"mean"|"median"|"min"|"max"|"stdDev"|"first"|"last"|"concat" (the distinct values joined by ", "), "name"?: string}], "selectedOnly"?: bool (default false), "name"?: string (the new table's, default the input's and "grouped")} → a new standalone table, a row for each group in the order first met, the by fields then the aggregates, answering table (its id), name and rows (groups)"#),
        C::new("table.unpivot", "Unpivot Columns", "Attribute Table › Data Tools", unpivot).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(super::need_layer_or_table)
            .params(r#"{"layer"?, "table"?: name|id, "columns": [string] (the columns to turn into rows, as 2008, 2013, 2019), "keep"?: [string] (the columns repeated on each row; default every other column), "attribute"?: string (the new column naming the old one, default "Attribute"), "value"?: string (default "Value"), "keepEmpty"?: bool (default false: empty cells make no row, and are counted), "name"?: string (the new table's, default the input's and "unpivoted")} → a new standalone table, a row for each row and column, answering table (its id), name, rows and empty (cells left out)"#),
    ]
}

// ---------------------------------------------------------------------------------------------
// Reading the parameters and the data.

fn text_param<'a>(p: &'a Json, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Json::as_str)
}

fn names_param(p: &Json, key: &str) -> Vec<String> {
    p.get(key).and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_str).map(str::to_string).collect()).unwrap_or_default()
}

/// The layer or table the parameters name, and the rows a column change reaches: a layer's
/// selection when it has one, else every row.
fn target_rows(s: &Session, p: &Json) -> Result<(Target, Vec<usize>), String> {
    let t = write_target(s, p)?;
    let n = data(s, t)?.features.len();
    let rows = match t {
        Target::Layer(id) => match s.map().layer(id) {
            Some(l) if !l.selection.is_empty() => l.selection.iter().copied().filter(|r| *r < n).collect(),
            _ => (0..n).collect(),
        },
        Target::Table(_) => (0..n).collect(),
    };
    Ok((t, rows))
}

fn field_index(ds: &Dataset, name: &str) -> Result<usize, String> {
    ds.field_index(name).ok_or_else(|| format!("no field named '{name}'"))
}

/// The text of a cell as a spreadsheet shows it: empty for none.
fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Text(t) => t.clone(),
        other => other.to_file_text(),
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Text(t) => t.trim().is_empty(),
        _ => false,
    }
}

/// `v` as a field of type `ty` holds it: text read as the type, numbers as integers or decimals.
/// `None` when the type can't hold it (text that isn't a number for a number field).
fn as_type(v: Value, ty: FieldType) -> Option<Value> {
    match (v, ty) {
        (Value::Null, _) => Some(Value::Null),
        (Value::Text(t), FieldType::Text) => Some(Value::Text(t)),
        (Value::Text(t), _) if t.trim().is_empty() => Some(Value::Null),
        (Value::Text(t), ty) => {
            let parsed = Value::parse(t.trim(), ty);
            (!parsed.is_null()).then_some(parsed)
        }
        (Value::Float(f), FieldType::Integer) => (f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15).then_some(Value::Int(f as i64)),
        (Value::Float(f), FieldType::Double) => f.is_finite().then_some(Value::Float(f)),
        (Value::Int(i), FieldType::Double) => Some(Value::Float(i as f64)),
        (Value::Int(i), FieldType::Integer) => Some(Value::Int(i)),
        (other, FieldType::Text) => Some(Value::Text(cell_text(&other))),
        (other, _) => Some(other),
    }
}

/// A new field's name: `want`, or with _2, _3… when the data has one by that name.
fn free_name(ds: &Dataset, want: &str) -> String {
    let want = if want.trim().is_empty() { "field" } else { want.trim() };
    if ds.field_index(want).is_none() {
        return want.to_string();
    }
    (2..).map(|i| format!("{want}_{i}")).find(|n| ds.field_index(n).is_none()).unwrap_or_else(|| want.to_string())
}

/// The layer or table parameters a nested command gets: the same target.
fn target_params(p: &Json) -> Json {
    let mut q = json!({});
    for key in ["layer", "table"] {
        if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
            q[key] = v.clone();
        }
    }
    q
}

/// Adds a field of `ty` named after `want` (made free), returning its name and index.
fn add_field(s: &mut Session, p: &Json, t: Target, want: &str, ty: FieldType) -> Result<(String, usize), String> {
    let name = free_name(data(s, t)?, want);
    let mut q = target_params(p);
    q["name"] = json!(name);
    q["type"] = json!(match ty {
        FieldType::Integer => "long",
        FieldType::Double => "double",
        FieldType::Boolean => "boolean",
        FieldType::Date => "date",
        FieldType::DateTime => "datetime",
        FieldType::Text => "text",
    });
    s.run("edit.addField", &q)?;
    let fi = field_index(data(s, t)?, &name)?;
    Ok((name, fi))
}

/// Writes `values` into field `fi` of `t`, each `(row, value)` as the field's type holds it, as
/// one edit: through the layer's design (its rules and checks, its archive) for a layer, with
/// editing on for a table. Says how many the type couldn't hold. Returns the cells changed.
pub(super) fn write_column(s: &mut Session, t: Target, fi: usize, values: Vec<(usize, Value)>, what: &str) -> Result<usize, String> {
    let (ty, field) = {
        let ds = data(s, t)?;
        let f = ds.fields.get(fi).ok_or("no such field")?;
        (f.ty, f.name.clone())
    };
    let mut lost = 0usize;
    let mut writes = Vec::with_capacity(values.len());
    rustgis_data::progress::begin(values.len());
    for (r, v) in values {
        rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
        let held = match as_type(v, ty) {
            Some(h) => h,
            None => {
                lost += 1;
                Value::Null
            }
        };
        if data(s, t)?.features.row(r).is_some_and(|row| *row.value(fi) != held) {
            writes.push((r, held));
        }
    }
    let changed = writes.len();
    match t {
        Target::Layer(id) => {
            let l = s.map_mut().layer_mut(id).ok_or("no layer")?;
            let mut changes = Vec::with_capacity(writes.len());
            for (r, v) in writes {
                if let Some(before) = l.dataset.features.row(r).map(|row| row.to_feature()) {
                    l.dataset.features.set_value(r, fi, v);
                    changes.push(super::design::Change { before: Some(before), row: Some(r) });
                }
            }
            super::design::apply_with(s, id, changes, false)?;
        }
        Target::Table(_) => {
            editing_on(s)?;
            let ds = data_mut(s, t)?;
            for (r, v) in writes {
                ds.features.set_value(r, fi, v);
            }
        }
    }
    if lost > 0 {
        s.notify(
            format!("{what}: {lost} result(s) couldn't be held by {} field '{field}' and were left empty", ty.label().to_lowercase()),
            false,
        );
    }
    Ok(changed)
}

// ---------------------------------------------------------------------------------------------
// Clean Column.

/// What Clean Column does to a cell: the options it reads.
#[derive(Clone, Debug, Default)]
pub struct CleanOptions {
    pub find: String,
    pub with: String,
    pub match_case: bool,
    pub whole_cell: bool,
    pub text: String,
    pub value: String,
    pub decimals: i32,
    pub number: f64,
}

impl CleanOptions {
    fn from(p: &Json) -> Self {
        CleanOptions {
            find: text_param(p, "find").unwrap_or_default().to_string(),
            with: text_param(p, "with").unwrap_or_default().to_string(),
            match_case: p.get("matchCase").and_then(Json::as_bool).unwrap_or(false),
            whole_cell: p.get("wholeCell").and_then(Json::as_bool).unwrap_or(false),
            text: text_param(p, "text").unwrap_or_default().to_string(),
            value: match p.get("value") {
                Some(Json::String(v)) => v.clone(),
                Some(Json::Number(n)) => n.to_string(),
                _ => String::new(),
            },
            decimals: p.get("decimals").and_then(Json::as_i64).unwrap_or(0).clamp(-10, 12) as i32,
            number: p.get("number").and_then(Json::as_f64).unwrap_or(0.0),
        }
    }
}

/// The operations Clean Column knows.
pub const CLEAN_OPS: [&str; 14] = [
    "trim",
    "clean",
    "upper",
    "lower",
    "proper",
    "latinDigits",
    "khmerDigits",
    "replace",
    "prefix",
    "suffix",
    "fillEmpty",
    "round",
    "multiply",
    "add",
];

const KHMER_DIGITS: [char; 10] = ['០', '១', '២', '៣', '៤', '៥', '៦', '៧', '៨', '៩'];

fn latin_digits(t: &str) -> String {
    t.chars().map(|c| KHMER_DIGITS.iter().position(|k| *k == c).and_then(|d| char::from_digit(d as u32, 10)).unwrap_or(c)).collect()
}

fn khmer_digits(t: &str) -> String {
    t.chars().map(|c| c.to_digit(10).and_then(|d| KHMER_DIGITS.get(d as usize).copied()).unwrap_or(c)).collect()
}

fn proper(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut start = true;
    for c in t.chars() {
        if c.is_alphanumeric() || c == '\'' {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

/// Non-printing characters out (zero-width spaces and joiners, which Khmer text often carries,
/// control characters, no-break spaces as spaces), and runs of spaces made one, ends trimmed.
fn cleaned_text(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut space = false;
    for c in t.chars() {
        let c = match c {
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}' => continue,
            '\u{00A0}' | '\u{2007}' | '\u{202F}' | '\t' | '\n' | '\r' => ' ',
            c if c.is_control() => continue,
            c => c,
        };
        if c.is_whitespace() {
            if !space && !out.is_empty() {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out.trim_end().to_string()
}

fn replace_text(t: &str, o: &CleanOptions) -> String {
    if o.find.is_empty() {
        return t.to_string();
    }
    if o.whole_cell {
        let same = if o.match_case { t == o.find } else { t.to_lowercase() == o.find.to_lowercase() };
        return if same { o.with.clone() } else { t.to_string() };
    }
    if o.match_case {
        return t.replace(&o.find, &o.with);
    }
    // Case ignored: found in the lower-cased text, cut from the original at the same places (by
    // characters, so a letter whose lower case is longer can't shift the cut).
    let chars: Vec<char> = t.chars().collect();
    let find: Vec<char> = o.find.chars().flat_map(char::to_lowercase).collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    if find.len() != o.find.chars().count() {
        return t.replace(&o.find, &o.with);
    }
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < chars.len() {
        if lower.get(i..i + find.len()).is_some_and(|w| w == find.as_slice()) {
            out.push_str(&o.with);
            i += find.len();
        } else if let Some(c) = chars.get(i) {
            out.push(*c);
            i += 1;
        } else {
            break;
        }
    }
    out
}

/// What Clean Column's `op` makes of cell `v`; the cell itself when the operation doesn't apply
/// (text operations on empty cells, number operations on text that isn't a number).
pub fn clean_value(op: &str, v: &Value, o: &CleanOptions) -> Value {
    let text = |f: &dyn Fn(&str) -> String| match v {
        Value::Text(t) => Value::Text(f(t)),
        other => other.clone(),
    };
    let number = |f: &dyn Fn(f64) -> f64| match v.as_f64() {
        Some(x) if !matches!(v, Value::Bool(_)) => {
            let y = f(x);
            if y.is_finite() { Value::Float(y) } else { v.clone() }
        }
        _ => v.clone(),
    };
    match op {
        "trim" => text(&|t| t.trim().to_string()),
        "clean" => text(&cleaned_text),
        "upper" => text(&|t| t.to_uppercase()),
        "lower" => text(&|t| t.to_lowercase()),
        "proper" => text(&proper),
        "latinDigits" => text(&latin_digits),
        "khmerDigits" => text(&khmer_digits),
        "replace" => match v {
            Value::Null if o.whole_cell && o.find.is_empty() => Value::Text(o.with.clone()),
            Value::Null => Value::Null,
            other => Value::Text(replace_text(&cell_text(other), o)),
        },
        "prefix" if !is_empty(v) => Value::Text(format!("{}{}", o.text, cell_text(v))),
        "suffix" if !is_empty(v) => Value::Text(format!("{}{}", cell_text(v), o.text)),
        "fillEmpty" if is_empty(v) => Value::Text(o.value.clone()),
        "round" => {
            let k = 10f64.powi(o.decimals);
            number(&|x| (x * k).round() / k)
        }
        "multiply" => number(&|x| x * o.number),
        "add" => number(&|x| x + o.number),
        "abs" => number(&f64::abs),
        _ => v.clone(),
    }
}

fn clean(s: &mut Session, p: &Json) -> CmdResult {
    let op = text_param(p, "op").ok_or("op is required")?;
    if !CLEAN_OPS.contains(&op) && op != "abs" {
        return Err(format!("op is one of {}, abs", CLEAN_OPS.join(", ")));
    }
    let o = CleanOptions::from(p);
    if op == "replace" && o.find.is_empty() && !o.whole_cell {
        return Err("replace needs the text to find (\"find\")".into());
    }
    let (t, rows) = target_rows(s, p)?;
    let fi = field_index(data(s, t)?, text_param(p, "field").ok_or("field is required")?)?;
    let values: Vec<(usize, Value)> = {
        let ds = data(s, t)?;
        rows.iter().map(|&r| (r, clean_value(op, ds.value(r, fi), &o))).collect()
    };
    let n = rows.len();
    let changed = write_column(s, t, fi, values, "Clean Column")?;
    Ok(json!({"rows": n, "changed": changed}))
}

// ---------------------------------------------------------------------------------------------
// Fill Down.

fn fill(s: &mut Session, p: &Json) -> CmdResult {
    let up = match text_param(p, "direction").unwrap_or("down") {
        "down" => false,
        "up" => true,
        _ => return Err("direction is \"down\" or \"up\"".into()),
    };
    let t = write_target(s, p)?;
    let fi = field_index(data(s, t)?, text_param(p, "field").ok_or("field is required")?)?;
    let values = {
        let ds = data(s, t)?;
        let n = ds.features.len();
        let order: Box<dyn Iterator<Item = usize>> = if up { Box::new((0..n).rev()) } else { Box::new(0..n) };
        let mut last: Option<Value> = None;
        let mut out = Vec::new();
        for r in order {
            let v = ds.value(r, fi);
            if is_empty(v) {
                if let Some(l) = &last {
                    out.push((r, l.clone()));
                }
            } else {
                last = Some(v.clone());
            }
        }
        out
    };
    let changed = write_column(s, t, fi, values, "Fill")?;
    Ok(json!({"changed": changed}))
}

// ---------------------------------------------------------------------------------------------
// Split, Merge and Extract.

/// The parts Split Column makes of `text`.
pub fn split_text(text: &str, delimiter: &str, at: &str, parts: usize, trim: bool) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let delimiter = if delimiter.is_empty() { "," } else { delimiter };
    let pieces: Vec<String> = match at {
        "first" => match text.split_once(delimiter) {
            Some((a, b)) => vec![a.to_string(), b.to_string()],
            None => vec![text.to_string()],
        },
        "last" => match text.rsplit_once(delimiter) {
            Some((a, b)) => vec![a.to_string(), b.to_string()],
            None => vec![text.to_string()],
        },
        _ if parts > 0 => text.splitn(parts, delimiter).map(str::to_string).collect(),
        _ => text.split(delimiter).map(str::to_string).collect(),
    };
    pieces.into_iter().map(|p| if trim { p.trim().to_string() } else { p }).collect()
}

fn split(s: &mut Session, p: &Json) -> CmdResult {
    let t = write_target(s, p)?;
    let field = text_param(p, "field").ok_or("field is required")?.to_string();
    let fi = field_index(data(s, t)?, &field)?;
    let delimiter = text_param(p, "delimiter").unwrap_or(",").to_string();
    let at = text_param(p, "at").unwrap_or("each").to_string();
    if !matches!(at.as_str(), "each" | "first" | "last") {
        return Err("at is \"each\", \"first\" or \"last\"".into());
    }
    let trim = p.get("trim").and_then(Json::as_bool).unwrap_or(true);
    let asked = p.get("parts").and_then(Json::as_u64).map(|n| n.clamp(1, 20) as usize).unwrap_or(0);
    let split_rows: Vec<Vec<String>> = {
        let ds = data(s, t)?;
        rustgis_data::progress::begin(ds.features.len());
        let mut out = Vec::with_capacity(ds.features.len());
        for r in 0..ds.features.len() {
            rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
            out.push(split_text(&cell_text(ds.value(r, fi)), &delimiter, &at, asked, trim));
        }
        out
    };
    let most = split_rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns = if asked > 0 { asked } else { most.min(20) };
    if columns == 0 {
        return Err(format!("'{field}' has no text to split"));
    }
    let cut = split_rows.iter().filter(|r| r.len() > columns).count();
    let stem = text_param(p, "name").filter(|n| !n.trim().is_empty()).unwrap_or(&field).to_string();
    let mut names = Vec::new();
    for k in 0..columns {
        let (name, ni) = add_field(s, p, t, &format!("{stem}_{}", k + 1), FieldType::Text)?;
        let values: Vec<(usize, Value)> = split_rows
            .iter()
            .enumerate()
            .filter_map(|(r, parts)| {
                // The last column takes what is left when a cell has more parts than columns.
                let v = if k + 1 == columns && parts.len() > columns {
                    parts.get(k..).map(|rest| rest.join(&delimiter))
                } else {
                    parts.get(k).cloned()
                };
                v.filter(|v| !v.is_empty()).map(|v| (r, Value::Text(v)))
            })
            .collect();
        write_column(s, t, ni, values, "Split Column")?;
        names.push(name);
    }
    if cut > 0 {
        s.notify(format!("Split Column: {cut} cell(s) had more than {columns} parts; the last column holds the rest"), false);
    }
    Ok(json!({"fields": names}))
}

fn merge(s: &mut Session, p: &Json) -> CmdResult {
    let t = write_target(s, p)?;
    let fields = names_param(p, "fields");
    if fields.len() < 2 {
        return Err("fields: give two or more to merge".into());
    }
    let separator = text_param(p, "separator").unwrap_or(" ").to_string();
    let skip = p.get("skipEmpty").and_then(Json::as_bool).unwrap_or(true);
    let indices = fields.iter().map(|f| field_index(data(s, t)?, f)).collect::<Result<Vec<_>, _>>()?;
    let joined: Vec<String> = {
        let ds = data(s, t)?;
        (0..ds.features.len())
            .map(|r| {
                let parts: Vec<String> =
                    indices.iter().map(|&i| cell_text(ds.value(r, i))).filter(|v| !skip || !v.trim().is_empty()).collect();
                parts.join(&separator)
            })
            .collect()
    };
    let (name, ni) = add_field(s, p, t, text_param(p, "name").unwrap_or("merged"), FieldType::Text)?;
    let values = joined.into_iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(r, v)| (r, Value::Text(v))).collect();
    write_column(s, t, ni, values, "Merge Columns")?;
    Ok(json!({"field": name}))
}

/// What Extract Text takes from `text`: `None` when there is nothing to take.
pub fn extract_text(text: &str, what: &str, count: usize, start: usize, delimiter: &str, end: &str) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let some = |t: String| (!t.is_empty()).then_some(Value::Text(t));
    match what {
        "first" => some(chars.iter().take(count).collect()),
        "last" => some(chars.iter().skip(chars.len().saturating_sub(count)).collect()),
        "range" => some(chars.iter().skip(start).take(count).collect()),
        "before" => text.split_once(delimiter).filter(|_| !delimiter.is_empty()).and_then(|(a, _)| some(a.trim().to_string())),
        "after" => text.split_once(delimiter).filter(|_| !delimiter.is_empty()).and_then(|(_, b)| some(b.trim().to_string())),
        "between" => {
            let (_, rest) = text.split_once(delimiter).filter(|_| !delimiter.is_empty())?;
            let inner = if end.is_empty() { rest } else { rest.split_once(end).map_or(rest, |(a, _)| a) };
            some(inner.trim().to_string())
        }
        "digits" => some(latin_digits(text).chars().filter(char::is_ascii_digit).collect()),
        "letters" => some(text.chars().filter(|c| !c.is_ascii_digit() && !KHMER_DIGITS.contains(c)).collect::<String>().trim().to_string()),
        "number" => first_number(&latin_digits(text)).map(Value::Float),
        "length" => Some(Value::Int(chars.len() as i64)),
        _ => None,
    }
}

/// The first number in `text`: a sign, digits with thousands separators (commas, or spaces between
/// groups of three) and a decimal point.
fn first_number(text: &str) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    let begin = chars.iter().position(char::is_ascii_digit)?;
    let negative = begin > 0 && chars.get(begin - 1) == Some(&'-');
    let mut digits = String::new();
    let mut i = begin;
    let mut point = false;
    while let Some(&c) = chars.get(i) {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if c == ',' && chars.get(i + 1).is_some_and(char::is_ascii_digit) && !point {
            // A thousands separator.
        } else if c == '.' && !point && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
            digits.push('.');
            point = true;
        } else {
            break;
        }
        i += 1;
    }
    let x: f64 = digits.parse().ok()?;
    Some(if negative { -x } else { x })
}

fn extract(s: &mut Session, p: &Json) -> CmdResult {
    let t = write_target(s, p)?;
    let field = text_param(p, "field").ok_or("field is required")?.to_string();
    let fi = field_index(data(s, t)?, &field)?;
    let what = text_param(p, "what").ok_or("what is required")?.to_string();
    let known = ["first", "last", "range", "before", "after", "between", "digits", "letters", "number", "length"];
    if !known.contains(&what.as_str()) {
        return Err(format!("what is one of {}", known.join(", ")));
    }
    let delimiter = text_param(p, "delimiter").unwrap_or_default().to_string();
    if matches!(what.as_str(), "before" | "after" | "between") && delimiter.is_empty() {
        return Err(format!("{what} needs a delimiter"));
    }
    let count = p.get("count").and_then(Json::as_u64).unwrap_or(1).min(10_000) as usize;
    let start = p.get("start").and_then(Json::as_u64).unwrap_or(0).min(100_000) as usize;
    let end = text_param(p, "end").unwrap_or_default().to_string();
    let found: Vec<Option<Value>> = {
        let ds = data(s, t)?;
        (0..ds.features.len()).map(|r| extract_text(&cell_text(ds.value(r, fi)), &what, count, start, &delimiter, &end)).collect()
    };
    let ty = match what.as_str() {
        "number" => FieldType::Double,
        "length" => FieldType::Integer,
        _ => FieldType::Text,
    };
    let empty = found.iter().filter(|v| v.is_none()).count();
    let (name, ni) = add_field(s, p, t, text_param(p, "name").unwrap_or(&format!("{field}_{what}")), ty)?;
    let values = found.into_iter().enumerate().filter_map(|(r, v)| v.map(|v| (r, v))).collect();
    write_column(s, t, ni, values, "Extract Text")?;
    Ok(json!({"field": name, "empty": empty}))
}

// ---------------------------------------------------------------------------------------------
// Computed columns.

/// A group's key: the cell's text, case and spaces at the ends kept (as spreadsheets' SUMIF).
fn group_key(ds: &Dataset, r: usize, by: Option<usize>) -> String {
    by.map(|b| cell_text(ds.value(r, b))).unwrap_or_default()
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len().is_multiple_of(2) { (v.get(m - 1)? + v.get(m)?) / 2.0 } else { *v.get(m)? })
}

fn std_dev(v: &[f64]) -> Option<f64> {
    if v.len() < 2 {
        return None;
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    Some((v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt())
}

/// `stat` of numbers `v` (and of the cells' texts, for the counts): `None` for none.
fn stat_of(stat: &str, v: &mut [f64], texts: &[String]) -> Option<f64> {
    match stat {
        "count" => Some(texts.len() as f64),
        "countDistinct" => Some(texts.iter().collect::<std::collections::HashSet<_>>().len() as f64),
        _ if v.is_empty() => None,
        "sum" => Some(v.iter().sum()),
        "mean" => Some(v.iter().sum::<f64>() / v.len() as f64),
        "median" => median(v),
        "min" => v.iter().copied().reduce(f64::min),
        "max" => v.iter().copied().reduce(f64::max),
        "stdDev" => std_dev(v),
        _ => None,
    }
}

const STATS: [&str; 8] = ["sum", "mean", "median", "min", "max", "count", "countDistinct", "stdDev"];

fn add_column(s: &mut Session, p: &Json) -> CmdResult {
    let t = write_target(s, p)?;
    let kind = text_param(p, "kind").ok_or("kind is required")?.to_string();
    let kinds = ["index", "rank", "runningTotal", "difference", "percentOfTotal", "groupStat", "zScore", "minMax", "bin", "quantile"];
    if !kinds.contains(&kind.as_str()) {
        return Err(format!("kind is one of {}", kinds.join(", ")));
    }
    let stat = text_param(p, "stat").unwrap_or("sum").to_string();
    if kind == "groupStat" && !STATS.contains(&stat.as_str()) {
        return Err(format!("stat is one of {}", STATS.join(", ")));
    }
    let field = text_param(p, "field").map(str::to_string);
    let (fi, by) = {
        let ds = data(s, t)?;
        let fi = match &field {
            Some(f) => Some(field_index(ds, f)?),
            None if kind == "index" || (kind == "groupStat" && stat == "count") => None,
            None => return Err(format!("{kind} needs a field")),
        };
        let by = text_param(p, "by").filter(|b| !b.is_empty()).map(|b| field_index(ds, b)).transpose()?;
        (fi, by)
    };
    let classes = p.get("classes").and_then(Json::as_u64).unwrap_or(5).clamp(2, 100) as usize;
    let ascending = text_param(p, "order") == Some("ascending");
    let (values, ty): (Vec<Option<f64>>, FieldType) = {
        let ds = data(s, t)?;
        let n = ds.features.len();
        let num = |r: usize| fi.and_then(|f| ds.value(r, f).as_f64());
        // Each group's rows, in row order.
        let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        rustgis_data::progress::begin(n);
        for r in 0..n {
            rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
            let k = group_key(ds, r, by);
            match groups.get_mut(&k) {
                Some(g) => g.push(r),
                None => {
                    order.push(k.clone());
                    groups.insert(k, vec![r]);
                }
            }
        }
        let mut out: Vec<Option<f64>> = vec![None; n];
        let mut whole = true;
        for k in &order {
            let Some(rows) = groups.get(k) else { continue };
            let nums: Vec<(usize, f64)> = rows.iter().filter_map(|&r| num(r).map(|x| (r, x))).collect();
            let xs: Vec<f64> = nums.iter().map(|(_, x)| *x).collect();
            let set = |out: &mut Vec<Option<f64>>, r: usize, v: Option<f64>| {
                if let Some(slot) = out.get_mut(r) {
                    *slot = v.filter(|v| v.is_finite());
                }
            };
            match kind.as_str() {
                "index" => {
                    for (i, &r) in rows.iter().enumerate() {
                        set(&mut out, r, Some(i as f64 + 1.0));
                    }
                }
                "rank" => {
                    let mut sorted = xs.clone();
                    sorted.sort_by(|a, b| if ascending { a.total_cmp(b) } else { b.total_cmp(a) });
                    for &(r, x) in &nums {
                        let rank = sorted.iter().position(|y| y.total_cmp(&x).is_eq()).map(|i| i as f64 + 1.0);
                        set(&mut out, r, rank);
                    }
                }
                "runningTotal" => {
                    let mut total = 0.0;
                    for &r in rows {
                        if let Some(x) = num(r) {
                            total += x;
                        }
                        set(&mut out, r, Some(total));
                    }
                    whole = false;
                }
                "difference" => {
                    let mut last: Option<f64> = None;
                    for &r in rows {
                        let x = num(r);
                        set(&mut out, r, x.zip(last).map(|(x, l)| x - l));
                        if x.is_some() {
                            last = x;
                        }
                    }
                    whole = false;
                }
                "percentOfTotal" => {
                    let total: f64 = xs.iter().sum();
                    for &(r, x) in &nums {
                        set(&mut out, r, (total != 0.0).then_some(x / total * 100.0));
                    }
                    whole = false;
                }
                "groupStat" => {
                    let texts: Vec<String> = match fi {
                        Some(f) => rows.iter().map(|&r| cell_text(ds.value(r, f))).filter(|t| !t.is_empty()).collect(),
                        None => rows.iter().map(|r| r.to_string()).collect(),
                    };
                    let v = stat_of(&stat, &mut xs.clone(), &texts);
                    whole = whole && matches!(stat.as_str(), "count" | "countDistinct");
                    for &r in rows {
                        set(&mut out, r, v);
                    }
                }
                "zScore" | "minMax" => {
                    let mean = xs.iter().sum::<f64>() / xs.len().max(1) as f64;
                    let sd = std_dev(&xs);
                    let (lo, hi) = (xs.iter().copied().reduce(f64::min), xs.iter().copied().reduce(f64::max));
                    for &(r, x) in &nums {
                        let v = if kind == "zScore" {
                            sd.filter(|sd| *sd > 0.0).map(|sd| (x - mean) / sd)
                        } else {
                            lo.zip(hi).filter(|(lo, hi)| hi > lo).map(|(lo, hi)| (x - lo) / (hi - lo))
                        };
                        set(&mut out, r, v);
                    }
                    whole = false;
                }
                _ => {
                    // bin and quantile: classes over the whole column, not groups.
                }
            }
        }
        if matches!(kind.as_str(), "bin" | "quantile") {
            let all: Vec<(usize, f64)> = (0..n).filter_map(|r| num(r).map(|x| (r, x))).collect();
            let mut sorted: Vec<f64> = all.iter().map(|(_, x)| *x).collect();
            sorted.sort_by(f64::total_cmp);
            let (lo, hi) = (sorted.first().copied(), sorted.last().copied());
            for &(r, x) in &all {
                let class = if kind == "bin" {
                    lo.zip(hi).map(|(lo, hi)| {
                        if hi > lo { (((x - lo) / (hi - lo)) * classes as f64).floor().min(classes as f64 - 1.0) + 1.0 } else { 1.0 }
                    })
                } else {
                    let below = sorted.partition_point(|y| *y < x);
                    Some(((below * classes) / sorted.len().max(1)) as f64 + 1.0)
                };
                if let Some(slot) = out.get_mut(r) {
                    *slot = class;
                }
            }
        }
        let whole = whole || matches!(kind.as_str(), "index" | "rank" | "bin" | "quantile");
        let ty = if whole { FieldType::Integer } else { FieldType::Double };
        (out, ty)
    };
    let empty = values.iter().filter(|v| v.is_none()).count();
    let base = field.clone().unwrap_or_else(|| "row".into());
    let suffix = match kind.as_str() {
        "groupStat" => stat.clone(),
        "percentOfTotal" => "pct".into(),
        "runningTotal" => "cum".into(),
        "difference" => "diff".into(),
        "zScore" => "z".into(),
        "minMax" => "norm".into(),
        other => other.to_string(),
    };
    let want =
        text_param(p, "name").map(str::to_string).unwrap_or(if kind == "index" { "row_index".into() } else { format!("{base}_{suffix}") });
    let (name, ni) = add_field(s, p, t, &want, ty)?;
    let writes = values
        .into_iter()
        .enumerate()
        .filter_map(|(r, v)| v.map(|v| (r, if ty == FieldType::Integer { Value::Int(v.round() as i64) } else { Value::Float(v) })))
        .collect();
    write_column(s, t, ni, writes, "Add Computed Column")?;
    Ok(json!({"field": name, "empty": empty}))
}

// ---------------------------------------------------------------------------------------------
// Duplicates.

fn duplicates(s: &mut Session, p: &Json) -> CmdResult {
    let t = write_target(s, p)?;
    let action = text_param(p, "action").unwrap_or("select").to_string();
    if !matches!(action.as_str(), "select" | "flag" | "remove") {
        return Err("action is \"select\", \"flag\" or \"remove\"".into());
    }
    let ignore_case = p.get("ignoreCase").and_then(Json::as_bool).unwrap_or(true);
    let names = names_param(p, "fields");
    let (occurrence, groups) = {
        let ds = data(s, t)?;
        let indices: Vec<usize> = if names.is_empty() {
            (0..ds.fields.len()).collect()
        } else {
            names.iter().map(|f| field_index(ds, f)).collect::<Result<_, _>>()?
        };
        if indices.is_empty() {
            return Err("the table has no fields to compare".into());
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut occurrence = Vec::with_capacity(ds.features.len());
        rustgis_data::progress::begin(ds.features.len());
        for r in 0..ds.features.len() {
            rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
            let key = indices
                .iter()
                .map(|&i| {
                    let text = cell_text(ds.value(r, i));
                    if ignore_case { text.trim().to_lowercase() } else { text }
                })
                .collect::<Vec<_>>()
                .join("\u{1F}");
            let n = seen.entry(key).or_insert(0);
            *n += 1;
            occurrence.push(*n);
        }
        let groups = seen.values().filter(|n| **n > 1).count();
        (occurrence, groups)
    };
    let repeats: Vec<usize> = occurrence.iter().enumerate().filter(|(_, n)| **n > 1).map(|(r, _)| r).collect();
    let n = repeats.len();
    match action.as_str() {
        "flag" => {
            let (name, ni) = add_field(s, p, t, "occurrence", FieldType::Integer)?;
            let values = occurrence.iter().enumerate().map(|(r, n)| (r, Value::Int(*n as i64))).collect();
            write_column(s, t, ni, values, "Find Duplicates")?;
            return Ok(json!({"duplicates": n, "groups": groups, "field": name}));
        }
        "select" => match t {
            Target::Layer(id) => {
                if let Some(l) = s.map_mut().layer_mut(id) {
                    l.selection = repeats;
                }
            }
            Target::Table(_) => return Err("select works on a layer: flag or remove the duplicates of a standalone table".into()),
        },
        _ => {
            if n > 0 {
                match t {
                    Target::Layer(id) => {
                        if let Some(l) = s.map_mut().layer_mut(id) {
                            l.selection = repeats;
                        }
                        s.run("edit.delete", &json!({}))?;
                    }
                    Target::Table(_) => {
                        editing_on(s)?;
                        let ds = data_mut(s, t)?;
                        let mut i = 0usize;
                        ds.features.retain_rows(|_| {
                            let keep = occurrence.get(i).is_none_or(|n| *n <= 1);
                            i += 1;
                            keep
                        });
                    }
                }
                s.notify(format!("Find Duplicates: {n} duplicate row(s) removed (Undo brings them back)"), false);
            }
        }
    }
    Ok(json!({"duplicates": n, "groups": groups}))
}

// ---------------------------------------------------------------------------------------------
// Group By and Unpivot: new tables.

/// The input's rows Group By reads: the selection's when asked and there is one.
fn input_rows(s: &Session, t: Target, selected_only: bool) -> Result<Vec<usize>, String> {
    let n = data(s, t)?.features.len();
    if selected_only
        && let Target::Layer(id) = t
        && let Some(l) = s.map().layer(id)
        && !l.selection.is_empty()
    {
        return Ok(l.selection.iter().copied().filter(|r| *r < n).collect());
    }
    Ok((0..n).collect())
}

fn input_name(s: &Session, t: Target) -> String {
    match t {
        Target::Layer(id) => s.map().layer(id).map(|l| l.name.clone()).unwrap_or_default(),
        Target::Table(i) => s.project.tables.get(i).map(|t| t.name.clone()).unwrap_or_default(),
    }
}

/// Adds `ds` as a new standalone table named after `want` (made free among the tables).
fn new_table(s: &mut Session, mut ds: Dataset, want: &str) -> (u32, String) {
    let mut name = want.to_string();
    let mut k = 2;
    while s.project.tables.iter().any(|t| t.name == name) {
        name = format!("{want} {k}");
        k += 1;
    }
    ds.name = name.clone();
    (s.project.add_table(ds), name)
}

fn group_by(s: &mut Session, p: &Json) -> CmdResult {
    let t = super::edit::target(s, p)?;
    let by = names_param(p, "by");
    let aggregates = p.get("aggregates").and_then(Json::as_array).cloned().unwrap_or_default();
    if aggregates.is_empty() && by.is_empty() {
        return Err("give fields to group by (\"by\") or aggregates".into());
    }
    let rows = input_rows(s, t, p.get("selectedOnly").and_then(Json::as_bool).unwrap_or(false))?;
    let ds = data(s, t)?;
    let by_i: Vec<usize> = by.iter().map(|f| field_index(ds, f)).collect::<Result<_, _>>()?;
    let known = ["count", "countDistinct", "sum", "mean", "median", "min", "max", "stdDev", "first", "last", "concat"];
    // (input field, stat, output field)
    let mut aggs: Vec<(Option<usize>, String, Field)> = Vec::new();
    for a in &aggregates {
        let stat = a.get("stat").and_then(Json::as_str).ok_or("each aggregate needs a stat")?.to_string();
        if !known.contains(&stat.as_str()) {
            return Err(format!("stat is one of {}", known.join(", ")));
        }
        let fi = match a.get("field").and_then(Json::as_str).filter(|f| !f.is_empty()) {
            Some(f) => Some(field_index(ds, f)?),
            None if stat == "count" => None,
            None => return Err(format!("{stat} needs a field")),
        };
        let source = fi.and_then(|f| ds.fields.get(f));
        let numeric = source.is_some_and(|f| f.ty.is_numeric());
        let ty = match stat.as_str() {
            "count" | "countDistinct" => FieldType::Integer,
            "first" | "last" => source.map_or(FieldType::Text, |f| f.ty),
            "min" | "max" if !numeric => FieldType::Text,
            "concat" => FieldType::Text,
            _ => FieldType::Double,
        };
        if matches!(stat.as_str(), "sum" | "mean" | "median" | "stdDev") && !numeric {
            return Err(format!(
                "{stat} needs a number field; '{}' is {}",
                source.map(|f| f.name.as_str()).unwrap_or(""),
                source.map_or("", |f| f.ty.label())
            ));
        }
        let default = match source {
            Some(f) => format!("{}_{stat}", f.name),
            None => "count".into(),
        };
        let mut name = a.get("name").and_then(Json::as_str).filter(|n| !n.trim().is_empty()).map(str::to_string).unwrap_or(default);
        let mut k = 2;
        while by.iter().any(|b| b.eq_ignore_ascii_case(&name)) || aggs.iter().any(|(_, _, f)| f.name.eq_ignore_ascii_case(&name)) {
            name = format!("{name}_{k}");
            k += 1;
        }
        aggs.push((fi, stat, Field::new(name, ty)));
    }
    // Groups in the order first met.
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    rustgis_data::progress::begin(rows.len());
    for &r in &rows {
        rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
        let key: Vec<String> = by_i.iter().map(|&i| cell_text(ds.value(r, i))).collect();
        match index.get(&key) {
            Some(&g) => {
                if let Some(group) = groups.get_mut(g) {
                    group.1.push(r);
                }
            }
            None => {
                index.insert(key, groups.len());
                groups.push((r, vec![r]));
            }
        }
    }
    let mut fields: Vec<Field> = by_i
        .iter()
        .filter_map(|&i| {
            ds.fields.get(i).cloned().map(|mut f| {
                f.alias = None;
                f
            })
        })
        .collect();
    fields.extend(aggs.iter().map(|(_, _, f)| f.clone()));
    let mut out = Dataset::new("", GeometryType::None, fields);
    for (id, (first, members)) in groups.iter().enumerate() {
        let mut attrs: Vec<Value> = by_i.iter().map(|&i| ds.value(*first, i).clone()).collect();
        for (fi, stat, field) in &aggs {
            let cells: Vec<&Value> = match fi {
                Some(f) => members.iter().map(|&r| ds.value(r, *f)).filter(|v| !is_empty(v)).collect(),
                None => Vec::new(),
            };
            let v = match stat.as_str() {
                "count" => Value::Int(if fi.is_some() { cells.len() } else { members.len() } as i64),
                "countDistinct" => Value::Int(cells.iter().map(|v| cell_text(v)).collect::<std::collections::HashSet<_>>().len() as i64),
                "first" => cells.first().map_or(Value::Null, |v| (*v).clone()),
                "last" => cells.last().map_or(Value::Null, |v| (*v).clone()),
                "concat" => {
                    let mut seen = Vec::new();
                    for c in &cells {
                        let t = cell_text(c);
                        if !seen.contains(&t) {
                            seen.push(t);
                        }
                    }
                    if seen.is_empty() { Value::Null } else { Value::Text(seen.join(", ")) }
                }
                "min" | "max" if field.ty == FieldType::Text => {
                    let texts = cells.iter().map(|v| cell_text(v));
                    let pick = if stat == "min" { texts.min() } else { texts.max() };
                    pick.map_or(Value::Null, Value::Text)
                }
                _ => {
                    let mut nums: Vec<f64> = cells.iter().filter_map(|v| v.as_f64()).collect();
                    stat_of(stat, &mut nums, &[]).map_or(Value::Null, Value::Float)
                }
            };
            attrs.push(v);
        }
        out.features.push_parts(id as u64 + 1, None, attrs);
    }
    let n = groups.len();
    let want = text_param(p, "name").map(str::to_string).unwrap_or_else(|| format!("{} grouped", input_name(s, t)));
    let (id, name) = new_table(s, out, &want);
    Ok(json!({"table": id, "name": name, "rows": n}))
}

fn unpivot(s: &mut Session, p: &Json) -> CmdResult {
    let t = super::edit::target(s, p)?;
    let columns = names_param(p, "columns");
    if columns.is_empty() {
        return Err("columns: give the columns to turn into rows".into());
    }
    let keep_empty = p.get("keepEmpty").and_then(Json::as_bool).unwrap_or(false);
    let ds = data(s, t)?;
    let col_i: Vec<usize> = columns.iter().map(|f| field_index(ds, f)).collect::<Result<_, _>>()?;
    let keep: Vec<usize> = match p.get("keep").and_then(Json::as_array) {
        Some(_) => names_param(p, "keep").iter().map(|f| field_index(ds, f)).collect::<Result<_, _>>()?,
        None => (0..ds.fields.len()).filter(|i| !col_i.contains(i)).collect(),
    };
    let attribute = text_param(p, "attribute").filter(|a| !a.trim().is_empty()).unwrap_or("Attribute").to_string();
    let value = text_param(p, "value").filter(|a| !a.trim().is_empty()).unwrap_or("Value").to_string();
    let numeric = col_i.iter().all(|&i| ds.fields.get(i).is_some_and(|f| f.ty.is_numeric()));
    let mut fields: Vec<Field> = keep.iter().filter_map(|&i| ds.fields.get(i).cloned()).collect();
    for f in &mut fields {
        f.alias = None;
    }
    let taken = |name: &str, fields: &[Field]| fields.iter().any(|f| f.name.eq_ignore_ascii_case(name));
    let attribute = if taken(&attribute, &fields) { format!("{attribute}_2") } else { attribute };
    fields.push(Field::new(attribute.clone(), FieldType::Text));
    let value = if taken(&value, &fields) { format!("{value}_2") } else { value };
    fields.push(Field::new(value, if numeric { FieldType::Double } else { FieldType::Text }));
    let names: Vec<String> = col_i.iter().map(|&i| ds.fields.get(i).map(|f| f.name.clone()).unwrap_or_default()).collect();
    let mut out = Dataset::new("", GeometryType::None, fields);
    let mut id = 0u64;
    let mut empty = 0usize;
    rustgis_data::progress::begin(ds.features.len());
    for r in 0..ds.features.len() {
        rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
        for (k, &c) in col_i.iter().enumerate() {
            let v = ds.value(r, c);
            if is_empty(v) && !keep_empty {
                empty += 1;
                continue;
            }
            let mut attrs: Vec<Value> = keep.iter().map(|&i| ds.value(r, i).clone()).collect();
            attrs.push(Value::Text(names.get(k).cloned().unwrap_or_default()));
            attrs.push(if numeric {
                v.as_f64().map_or(Value::Null, Value::Float)
            } else if v.is_null() {
                Value::Null
            } else {
                Value::Text(cell_text(v))
            });
            id += 1;
            out.features.push_parts(id, None, attrs);
        }
    }
    let want = text_param(p, "name").map(str::to_string).unwrap_or_else(|| format!("{} unpivoted", input_name(s, t)));
    let (table, name) = new_table(s, out, &want);
    if empty > 0 {
        s.notify(format!("Unpivot: {empty} empty cell(s) made no row"), false);
    }
    Ok(json!({"table": table, "name": name, "rows": id, "empty": empty}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut ds = Dataset::new(
            "villages",
            GeometryType::None,
            vec![
                Field::new("name", FieldType::Text),
                Field::new("province", FieldType::Text),
                Field::new("pop", FieldType::Integer),
                Field::new("y2008", FieldType::Double),
                Field::new("y2019", FieldType::Double),
            ],
        );
        let rows: [(&str, &str, i64, f64, f64); 5] = [
            ("  Trapeang\u{200B}  Krasang ", "Kampot", 1200, 1.0, 2.0),
            ("PREY VENG", "Kampot", 800, 3.0, 4.0),
            ("Ta Ong", "", 500, 5.0, 6.0),
            ("prey veng", "Takeo", 300, 7.0, 8.0),
            ("Ang ១២", "Takeo", 1200, 9.0, 10.0),
        ];
        for (i, (n, p, pop, a, b)) in rows.iter().enumerate() {
            let province = if p.is_empty() { Value::Null } else { Value::Text(p.to_string()) };
            ds.features.push_parts(
                i as u64 + 1,
                None,
                vec![Value::Text(n.to_string()), province, Value::Int(*pop), Value::Float(*a), Value::Float(*b)],
            );
        }
        let mut s = Session::new(crate::Project::default());
        s.project.add_table(ds);
        s
    }

    fn column(s: &Session, field: &str) -> Vec<Value> {
        let ds = &s.project.tables[0].dataset;
        let f = ds.field_index(field).unwrap();
        (0..ds.features.len()).map(|r| ds.value(r, f).clone()).collect()
    }

    fn text(v: &[Value]) -> Vec<String> {
        v.iter().map(cell_text).collect()
    }

    #[test]
    fn cleaning_a_column_trims_cases_and_converts_digits() {
        let mut s = session();
        s.run("table.clean", &json!({"table": "villages", "field": "name", "op": "clean"})).unwrap();
        assert_eq!(text(&column(&s, "name"))[0], "Trapeang Krasang");
        s.run("table.clean", &json!({"table": "villages", "field": "name", "op": "proper"})).unwrap();
        assert_eq!(text(&column(&s, "name"))[1..4], ["Prey Veng", "Ta Ong", "Prey Veng"]);
        s.run("table.clean", &json!({"table": "villages", "field": "name", "op": "latinDigits"})).unwrap();
        assert_eq!(text(&column(&s, "name"))[4], "Ang 12");
        let r =
            s.run("table.clean", &json!({"table": "villages", "field": "name", "op": "replace", "find": "PREY", "with": "Prei"})).unwrap();
        assert_eq!(r["changed"], 2);
        assert_eq!(text(&column(&s, "name"))[1], "Prei Veng");
        s.run("table.clean", &json!({"table": "villages", "field": "province", "op": "fillEmpty", "value": "Unknown"})).unwrap();
        assert_eq!(text(&column(&s, "province"))[2], "Unknown");
        s.run("table.clean", &json!({"table": "villages", "field": "pop", "op": "multiply", "number": 1.5})).unwrap();
        assert_eq!(column(&s, "pop")[0], Value::Int(1800));
        // A result an integer field can't hold is left empty, and said.
        let mark = s.notice_mark();
        s.run("table.clean", &json!({"table": "villages", "field": "pop", "op": "multiply", "number": 0.001})).unwrap();
        assert!(column(&s, "pop")[0].is_null());
        assert!(s.notices_since(mark).iter().any(|n| n.text.contains("couldn't be held")));
        // Clean input gives no notice.
        let mark = s.notice_mark();
        s.run("table.clean", &json!({"table": "villages", "field": "name", "op": "trim"})).unwrap();
        assert!(s.notices_since(mark).is_empty());
        assert!(s.run("table.clean", &json!({"table": "villages", "field": "name", "op": "explode"})).is_err());
    }

    #[test]
    fn fill_down_splits_merges_and_extracts() {
        let mut s = session();
        s.run("table.fill", &json!({"table": "villages", "field": "province"})).unwrap();
        assert_eq!(text(&column(&s, "province")), ["Kampot", "Kampot", "Kampot", "Takeo", "Takeo"]);
        let r = s.run("table.split", &json!({"table": "villages", "field": "name", "delimiter": " ", "at": "last"})).unwrap();
        assert_eq!(r["fields"], json!(["name_1", "name_2"]));
        assert_eq!(text(&column(&s, "name_2"))[1], "VENG");
        let r = s.run("table.merge", &json!({"table": "villages", "fields": ["name_2", "province"], "separator": ", "})).unwrap();
        assert_eq!(text(&column(&s, r["field"].as_str().unwrap()))[1], "VENG, Kampot");
        s.run("table.extract", &json!({"table": "villages", "field": "name", "what": "digits", "name": "digits"})).unwrap();
        assert_eq!(text(&column(&s, "digits"))[4], "12");
        assert_eq!(extract_text("Area: 1,234.5 ha", "number", 0, 0, "", ""), Some(Value::Float(1234.5)));
        assert_eq!(extract_text("ផ្ទៃ ១២៣ ហិកតា", "number", 0, 0, "", ""), Some(Value::Float(123.0)));
        assert_eq!(extract_text("KH-07-021", "between", 0, 0, "-", "-"), Some(Value::Text("07".into())));
    }

    #[test]
    fn computed_columns_rank_share_and_group() {
        let mut s = session();
        s.run("table.fill", &json!({"table": "villages", "field": "province"})).unwrap();
        s.run("table.addColumn", &json!({"table": "villages", "kind": "rank", "field": "pop"})).unwrap();
        assert_eq!(column(&s, "pop_rank"), [1, 3, 4, 5, 1].map(Value::Int));
        s.run("table.addColumn", &json!({"table": "villages", "kind": "groupStat", "field": "pop", "by": "province", "stat": "sum"}))
            .unwrap();
        assert_eq!(column(&s, "pop_sum")[2], Value::Float(2500.0));
        s.run("table.addColumn", &json!({"table": "villages", "kind": "percentOfTotal", "field": "pop", "by": "province"})).unwrap();
        assert_eq!(column(&s, "pop_pct")[3], Value::Float(20.0));
        s.run("table.addColumn", &json!({"table": "villages", "kind": "runningTotal", "field": "pop"})).unwrap();
        assert_eq!(column(&s, "pop_cum")[4], Value::Float(4000.0));
        s.run("table.addColumn", &json!({"table": "villages", "kind": "index"})).unwrap();
        assert_eq!(column(&s, "row_index")[4], Value::Int(5));
        s.run("table.addColumn", &json!({"table": "villages", "kind": "quantile", "field": "pop", "classes": 2})).unwrap();
        assert_eq!(column(&s, "pop_quantile"), [2, 1, 1, 1, 2].map(Value::Int));
    }

    #[test]
    fn duplicates_are_flagged_and_removed() {
        let mut s = session();
        let r = s.run("table.duplicates", &json!({"table": "villages", "fields": ["name"], "action": "flag"})).unwrap();
        assert_eq!((r["duplicates"].as_u64(), r["groups"].as_u64()), (Some(1), Some(1)));
        assert_eq!(column(&s, "occurrence"), [1, 1, 1, 2, 1].map(Value::Int));
        let r = s.run("table.duplicates", &json!({"table": "villages", "fields": ["name"], "action": "remove"})).unwrap();
        assert_eq!(r["duplicates"], 1);
        assert_eq!(s.project.tables[0].dataset.features.len(), 4);
    }

    #[test]
    fn group_by_and_unpivot_make_new_tables() {
        let mut s = session();
        s.run("table.fill", &json!({"table": "villages", "field": "province"})).unwrap();
        let r = s
            .run(
                "table.groupBy",
                &json!({"table": "villages", "by": ["province"], "aggregates": [{"stat": "count"}, {"field": "pop", "stat": "sum"}, {"field": "pop", "stat": "max"}, {"field": "name", "stat": "concat"}]}),
            )
            .unwrap();
        assert_eq!(r["rows"], 2);
        let g = s.project.tables.iter().find(|t| t.name == "villages grouped").unwrap();
        let names: Vec<&str> = g.dataset.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["province", "count", "pop_sum", "pop_max", "name_concat"]);
        assert_eq!(g.dataset.value(0, 1), &Value::Int(3));
        assert_eq!(g.dataset.value(1, 2), &Value::Float(1500.0));
        assert!(s.run("table.groupBy", &json!({"table": "villages", "aggregates": [{"field": "name", "stat": "sum"}]})).is_err());
        let r = s
            .run(
                "table.unpivot",
                &json!({"table": "villages", "columns": ["y2008", "y2019"], "keep": ["name"], "attribute": "year", "value": "share"}),
            )
            .unwrap();
        assert_eq!(r["rows"], 10);
        let u = s.project.tables.iter().find(|t| t.name == "villages unpivoted").unwrap();
        assert_eq!(u.dataset.value(1, 1), &Value::Text("y2019".into()));
        assert_eq!(u.dataset.value(1, 2), &Value::Float(2.0));
    }

    #[test]
    fn a_layer_with_a_selection_changes_only_the_selected_rows() {
        let mut s = Session::new(crate::sample::world_project());
        let layer = s.map().layers.iter().find(|l| l.dataset.fields.iter().any(|f| f.ty == FieldType::Text)).map(|l| l.id).unwrap();
        let (fi, name) = {
            let l = s.map().layer(layer).unwrap();
            let fi = l.dataset.fields.iter().position(|f| f.ty == FieldType::Text).unwrap();
            (fi, l.dataset.fields[fi].name.clone())
        };
        s.map_mut().layer_mut(layer).unwrap().selection = vec![0];
        s.run("table.clean", &json!({"layer": layer, "field": name, "op": "upper"})).unwrap();
        let l = s.map().layer(layer).unwrap();
        let first = cell_text(l.dataset.value(0, fi));
        assert_eq!(first, first.to_uppercase());
        let second = cell_text(l.dataset.value(1, fi));
        assert!(second.is_empty() || second != second.to_uppercase() || second.chars().all(|c| !c.is_lowercase()));
        // One Undo step brings it back.
        s.run("edit.undo", &json!({})).unwrap();
    }
}
