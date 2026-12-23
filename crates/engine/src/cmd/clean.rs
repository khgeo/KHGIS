//! Cleaning a survey's answers: the answers as they were collected are kept in a table beside
//! them, and what was changed since is told by comparing the two, wherever it was changed (the
//! form, the map, the table or the spreadsheet). What was looked at and is right as it is, and why
//! a value was changed, are kept with the project.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rustgis_data::{Coord, Dataset, Field, FieldType, Geometry, GeometryType, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::edit::{Target, data, data_mut, editing_on};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Project, Session};

/// Where a project keeps the notes on its cleaning.
pub const KEY: &str = "clean";
/// The place of a record in the table of the answers as collected.
const PLACE: [&str; 2] = ["_longitude", "_latitude"];
/// What a changed place is called among the fields.
pub const PLACED: &str = "\u{1}place";
/// The most records compared by likeness, for want of a number.
const MOST_ALIKE: usize = 2_000;

pub fn commands() -> Vec<C> {
    vec![
        C::new("form.keep", "Keep Answers as Collected", "Form", keep).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id, "key"?: the field that numbers its records} → a table of the records as they are now, to tell what is changed after; one kept before takes the records that are new since: its name, how many it holds and how many were added"#,
        ),
        C::new("form.changes", "Changes since Collected", "Form", tell).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id, "key"?: field, "save"?: true (the list as a table too, for the Spreadsheet)} → every value changed, record deleted and place moved since form.keep, each with its record, field, what it was and is, and why"#,
        ),
        C::new("form.settle", "Leave as It Is", "Form", settle).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id, "mark": what was looked at, "text"?: why (left out: right as it is), "undo"?: true (to look at it again)}"#,
        ),
        C::new("form.fix", "Fix Records", "Form", fix).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id, "values"?: [{"row", "field", "value"}], "delete"?: [rows], "restore"?: [rows of the table form.keep made: those records again as collected], "places"?: [{"row", "of": its row there}], "linked"?: as form.save's} → how many, in one step to undo"#,
        ),
    ]
}

/// What a project keeps of the cleaning of one layer or table.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// The table of the answers as collected.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kept: String,
    /// What was looked at and is right as it is.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub right: BTreeSet<String>,
    /// Why values were changed, by record and field.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub why: BTreeMap<String, String>,
}

fn place_of(table: bool, name: &str) -> String {
    format!("{}:{}", if table { "table" } else { "layer" }, name.to_lowercase())
}

/// The notes kept on the cleaning of a layer or table.
pub fn notes(p: &Project, table: bool, name: &str) -> Notes {
    let all = p.tool_settings.get(KEY).and_then(|v| v.get(place_of(table, name)));
    all.and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

fn note(p: &mut Project, table: bool, name: &str, n: &Notes) {
    let Ok(v) = serde_json::to_value(n) else { return };
    let all = p.tool_settings.entry(KEY.to_string()).or_insert_with(|| json!({}));
    if !all.is_object() {
        *all = json!({});
    }
    if let Some(o) = all.as_object_mut() {
        o.insert(place_of(table, name), v);
    }
}

/// Names a value of a record, for the notes.
pub fn mark(parts: &[&str]) -> String {
    parts.iter().map(|p| p.trim()).collect::<Vec<_>>().join("\u{1f}")
}

/// The layer or table named, always by name.
fn named(s: &Session, p: &Json) -> Result<(Target, bool, String), String> {
    if ["layer", "table"].iter().all(|k| p.get(k).is_none_or(Json::is_null)) {
        return Err("name the records' layer or table".into());
    }
    let t = super::edit::target(s, p)?;
    let (table, name) = match t {
        Target::Layer(id) => (false, s.map().layer(id).map(|l| l.name.clone()).ok_or("no layer")?),
        Target::Table(i) => (true, s.project.tables.get(i).map(|t| t.name.clone()).ok_or("no such table")?),
    };
    Ok((t, table, name))
}

fn kept_at(p: &Project, n: &Notes) -> Option<usize> {
    if n.kept.is_empty() { None } else { p.tables.iter().position(|t| t.name.eq_ignore_ascii_case(&n.kept)) }
}

/// The table of `name`'s answers as collected, if they are kept.
pub fn kept<'a>(p: &'a Project, table: bool, name: &str) -> Option<&'a Dataset> {
    let at = kept_at(p, &notes(p, table, name))?;
    p.tables.get(at).map(|t| &t.dataset)
}

fn lonlat(ds: &Dataset, row: usize) -> Option<(f64, f64)> {
    let e = ds.geometry_to_lonlat(ds.features.geometry(row)?).ok()?.extent();
    let c = ((e.min_x + e.max_x) / 2.0, (e.min_y + e.max_y) / 2.0);
    (c.0.is_finite() && c.1.is_finite()).then_some(c)
}

fn place_there(ds: &Dataset, row: usize) -> Option<(f64, f64)> {
    let at = |n: &str| match ds.features.row(row)?.value(ds.field_index(n)?) {
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f64),
        _ => None,
    };
    let [x, y] = PLACE;
    Some((at(x)?, at(y)?))
}

/// A value as compared: a number to eleven digits, as a file rounds the last.
fn said(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Float(f) => format!("{f:.11e}"),
        Value::Int(i) => format!("{:.11e}", *i as f64),
        v => v.to_string().trim().to_string(),
    }
}

/// A value as it is shown and typed.
fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Float(f) => f.to_string(),
        v => v.to_string(),
    }
}

/// Which record of `was` each of `now`'s is: by its number; those whose number was changed, or
/// that share one, by what else they hold.
fn pairs(was: &Dataset, now: &Dataset, key: &str) -> Vec<Option<usize>> {
    let fields: Vec<(usize, usize)> = was
        .fields
        .iter()
        .enumerate()
        .filter_map(|(i, f)| Some((i, now.field_index(&f.name)?)))
        .filter(|(i, _)| !is_place(was, *i))
        .collect();
    let rows = |ds: &Dataset, at: fn(&(usize, usize)) -> usize| -> Vec<Vec<String>> {
        ds.features.rows().map(|r| fields.iter().map(|f| said(r.value(at(f)))).collect()).collect()
    };
    let (a, b) = (rows(was, |f| f.0), rows(now, |f| f.1));
    let k = fields.iter().position(|(i, _)| was.fields.get(*i).is_some_and(|f| f.name.eq_ignore_ascii_case(key)));
    let mut out: Vec<Option<usize>> = vec![None; b.len()];
    let mut taken = vec![false; a.len()];
    // How much of what either holds is the same, but the number: none for too little to tell by.
    let alike = |x: &[String], y: &[String]| {
        let (mut same, mut all) = (0, 0);
        for (i, (x, y)) in x.iter().zip(y).enumerate() {
            if Some(i) != k && !(x.is_empty() && y.is_empty()) {
                all += 1;
                same += usize::from(x == y);
            }
        }
        (same, all)
    };
    let mut by: HashMap<&str, Vec<usize>> = HashMap::new();
    if let Some(k) = k {
        for (i, r) in a.iter().enumerate() {
            if let Some(v) = r.get(k).filter(|v| !v.is_empty()) {
                by.entry(v).or_default().push(i);
            }
        }
        for (j, r) in b.iter().enumerate() {
            let Some(all) = r.get(k).and_then(|v| by.get(v.as_str())) else { continue };
            // Of several with one number, the most alike.
            let best = all.iter().filter(|i| taken.get(**i) == Some(&false)).max_by_key(|i| a.get(**i).map_or(0, |x| alike(x, r).0));
            if let Some(i) = best {
                if let Some(o) = out.get_mut(j) {
                    *o = Some(*i);
                }
                if let Some(t) = taken.get_mut(*i) {
                    *t = true;
                }
            }
        }
    }
    let left: Vec<usize> = (0..b.len()).filter(|j| out.get(*j) == Some(&None)).collect();
    if left.len() > MOST_ALIKE || taken.iter().filter(|t| !**t).count() > MOST_ALIKE {
        return out;
    }
    for j in left {
        let Some(r) = b.get(j) else { continue };
        let best = a
            .iter()
            .enumerate()
            .filter(|(i, _)| taken.get(*i) == Some(&false))
            .map(|(i, x)| (i, alike(x, r)))
            .filter(|(_, (same, all))| *same >= 2 && *same * 10 >= *all * 6)
            .max_by_key(|(_, (same, _))| *same);
        if let Some((i, _)) = best {
            if let Some(o) = out.get_mut(j) {
                *o = Some(i);
            }
            if let Some(t) = taken.get_mut(i) {
                *t = true;
            }
        }
    }
    out
}

fn is_place(ds: &Dataset, field: usize) -> bool {
    ds.fields.get(field).is_some_and(|f| PLACE.contains(&f.name.as_str()))
}

/// What was done to a record since it was collected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Changed,
    Deleted,
}

/// One change since the answers were collected.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub what: What,
    /// The record's number as collected.
    pub key: String,
    /// The field; [`PLACED`] for its place on the map, blank for a record deleted.
    pub field: String,
    pub was: String,
    pub now: String,
    /// Its row now, and as collected.
    pub row: Option<usize>,
    pub of: usize,
}

/// What changed since the answers of a layer or table were kept; none when they aren't. With it,
/// how many records were made since.
pub fn changes(p: &Project, now: &Dataset, table: bool, name: &str, key: &str) -> Option<(Vec<Change>, usize)> {
    let was = kept(p, table, name)?;
    let pairs = pairs(was, now, key);
    let mut back: Vec<Option<usize>> = vec![None; was.features.len()];
    for (j, i) in pairs.iter().enumerate() {
        if let Some(b) = i.and_then(|i| back.get_mut(i)) {
            *b = Some(j);
        }
    }
    let k = was.field_index(key);
    let mut out = Vec::new();
    for (i, (r, j)) in was.features.rows().zip(&back).enumerate() {
        let number = k.map(|k| text(r.value(k))).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| format!("#{}", i + 1));
        let Some(n) = j.and_then(|j| now.features.row(j)) else {
            let held: Vec<String> = was
                .fields
                .iter()
                .enumerate()
                .filter(|(f, _)| Some(*f) != k && !is_place(was, *f))
                .map(|(f, _)| text(r.value(f)))
                .filter(|t| !t.trim().is_empty())
                .take(4)
                .collect();
            let (field, now) = (String::new(), String::new());
            out.push(Change { what: What::Deleted, key: number, field, was: held.join(", "), now, row: None, of: i });
            continue;
        };
        for (f, field) in was.fields.iter().enumerate().filter(|(f, _)| !is_place(was, *f)) {
            let Some(at) = now.field_index(&field.name) else { continue };
            let (a, b) = (r.value(f), n.value(at));
            if said(a) != said(b) {
                let field = field.name.clone();
                out.push(Change { what: What::Changed, key: number.clone(), field, was: text(a), now: text(b), row: *j, of: i });
            }
        }
        let (a, b) = (place_there(was, i), j.and_then(|j| lonlat(now, j)));
        let moved = match (a, b) {
            (Some(a), Some(b)) => (a.0 - b.0).abs() > 1e-6 || (a.1 - b.1).abs() > 1e-6,
            (a, b) => a.is_some() != b.is_some(),
        };
        if moved {
            let at = |p: Option<(f64, f64)>| p.map(|(x, y)| format!("{y:.6}, {x:.6}")).unwrap_or_default();
            let field = PLACED.to_string();
            out.push(Change { what: What::Changed, key: number.clone(), field, was: at(a), now: at(b), row: *j, of: i });
        }
    }
    Some((out, pairs.iter().filter(|p| p.is_none()).count()))
}

/// Row `row` of `ds` as the table of what was collected keeps it, by that table's fields.
fn copied(ds: &Dataset, row: usize, fields: &[Field]) -> Vec<Value> {
    let place = lonlat(ds, row);
    let r = ds.features.row(row);
    fields
        .iter()
        .map(|f| match PLACE.iter().position(|p| *p == f.name) {
            Some(0) => place.map_or(Value::Null, |p| Value::Float(p.0)),
            Some(_) => place.map_or(Value::Null, |p| Value::Float(p.1)),
            None => ds.field_index(&f.name).and_then(|i| Some(r?.value(i).clone())).unwrap_or(Value::Null),
        })
        .collect()
}

fn keep(s: &mut Session, p: &Json) -> CmdResult {
    let (t, table, name) = named(s, p)?;
    let key = ps(p, "key").unwrap_or_default();
    let mut n = notes(&s.project, table, &name);
    if let Some(at) = kept_at(&s.project, &n) {
        let ds = data(s, t)?;
        let was = data(s, Target::Table(at))?;
        let new: Vec<Vec<Value>> =
            pairs(was, ds, key).iter().enumerate().filter(|(_, p)| p.is_none()).map(|(row, _)| copied(ds, row, &was.fields)).collect();
        let added = new.len();
        if added > 0 {
            let was = data_mut(s, Target::Table(at))?;
            for r in new {
                was.push(None, r);
            }
        }
        return Ok(json!({"table": n.kept, "records": data(s, Target::Table(at))?.features.len(), "added": added}));
    }
    let ds = data(s, t)?;
    let mut fields = ds.fields.clone();
    if ds.geometry_type != GeometryType::None {
        fields.extend(PLACE.iter().filter(|f| ds.field_index(f).is_none()).map(|f| Field::new(*f, FieldType::Double)));
    }
    let base = format!("{name} (as collected)");
    let mut title = base.clone();
    let mut i = 1;
    while s.project.tables.iter().any(|t| t.name.eq_ignore_ascii_case(&title)) {
        i += 1;
        title = format!("{base} {i}");
    }
    let mut made = Dataset::new(&title, GeometryType::None, fields.clone());
    for row in 0..ds.features.len() {
        made.push(None, copied(ds, row, &fields));
    }
    let records = made.features.len();
    s.project.add_table(made);
    n.kept.clone_from(&title);
    note(&mut s.project, table, &name, &n);
    Ok(json!({"table": title, "records": records, "added": records}))
}

fn tell(s: &mut Session, p: &Json) -> CmdResult {
    let (t, table, name) = named(s, p)?;
    let key = ps(p, "key").unwrap_or_default();
    let ds = data(s, t)?;
    let (all, new) = changes(&s.project, ds, table, &name, key).ok_or("the answers as collected aren't kept: form.keep first")?;
    let n = notes(&s.project, table, &name);
    let label = |f: &str| match f {
        PLACED => "Place on the map".to_string(),
        "" => String::new(),
        f => ds.field_index(f).and_then(|i| ds.fields.get(i)).map_or_else(|| f.to_string(), |f| f.display().to_string()),
    };
    let what = |c: &Change| if c.what == What::Deleted { "Deleted" } else { "Changed" };
    let why = |c: &Change| n.why.get(&mark(&[&c.key, &c.field])).cloned().unwrap_or_default();
    let rows: Vec<[String; 7]> = all
        .iter()
        .map(|c| {
            let field = if c.field == PLACED { "" } else { &c.field };
            [c.key.clone(), what(c).into(), field.into(), label(&c.field), c.was.clone(), c.now.clone(), why(c)]
        })
        .collect();
    let mut out = json!({"new": new, "changes": rows.iter().map(|r| {
        let [key, what, field, label, was, now, why] = r;
        json!({"record": key, "what": what, "field": field, "label": label, "was": was, "now": now, "why": why})
    }).collect::<Vec<_>>()});
    if p.get("save") == Some(&json!(true)) {
        let title = format!("{name} (cleaning log)");
        let heads = ["record", "change", "field", "question", "as_collected", "now", "why"];
        let mut log = Dataset::new(&title, GeometryType::None, heads.iter().map(|h| Field::new(*h, FieldType::Text)).collect());
        for r in rows {
            log.push(None, r.into_iter().map(|t| if t.is_empty() { Value::Null } else { Value::Text(t) }).collect());
        }
        s.project.put_table(log);
        out["table"] = json!(title);
    }
    Ok(out)
}

fn settle(s: &mut Session, p: &Json) -> CmdResult {
    let (_, table, name) = named(s, p)?;
    let mark = ps(p, "mark").filter(|m| !m.is_empty()).ok_or("mark is required")?.to_string();
    let mut n = notes(&s.project, table, &name);
    let undo = p.get("undo") == Some(&json!(true));
    match ps(p, "text") {
        Some(t) if !undo && !t.trim().is_empty() => {
            n.why.insert(mark, t.trim().to_string());
        }
        Some(_) => {
            n.why.remove(&mark);
        }
        None if undo => {
            n.right.remove(&mark);
        }
        None => {
            n.right.insert(mark);
        }
    }
    note(&mut s.project, table, &name, &n);
    Ok(json!({"right": n.right.len(), "why": n.why.len()}))
}

fn number(v: Option<&Json>, len: usize) -> Result<usize, String> {
    let n = v.and_then(Json::as_u64).and_then(|r| usize::try_from(r).ok()).filter(|r| *r < len);
    n.ok_or_else(|| "no such record".to_string())
}

fn fix(s: &mut Session, p: &Json) -> CmdResult {
    editing_on(s)?;
    let (t, table, name) = named(s, p)?;
    let len = data(s, t)?.features.len();
    let list = |k: &str| p.get(k).and_then(Json::as_array).cloned().unwrap_or_default();
    let base = || {
        let mut q = json!({"linked": p.get("linked").cloned().unwrap_or(Json::Null)});
        q[if table { "table" } else { "layer" }] = json!(name);
        q
    };
    // Each record once, whatever number of its values change.
    let mut by: BTreeMap<usize, serde_json::Map<String, Json>> = BTreeMap::new();
    let mut fixed = 0;
    for v in list("values") {
        let field = ps(&v, "field").ok_or("a value needs its field")?.to_string();
        by.entry(number(v.get("row"), len)?).or_default().insert(field, v.get("value").cloned().unwrap_or(Json::Null));
        fixed += 1;
    }
    for (row, values) in by {
        let mut q = base();
        q["row"] = json!(row);
        q["attributes"] = Json::Object(values);
        super::forms::save(s, &q)?;
    }
    let there = |s: &Session| kept_at(&s.project, &notes(&s.project, table, &name)).ok_or("the answers as collected aren't kept");
    for v in list("places") {
        let row = number(v.get("row"), len)?;
        let was = data(s, Target::Table(there(s)?))?;
        let (x, y) = place_there(was, number(v.get("of"), was.features.len())?).ok_or("it had no place on the map")?;
        let mut q = base();
        q["row"] = json!(row);
        q["geometry"] = json!({"type": "Point", "coordinates": [x, y]});
        super::forms::save(s, &q)?;
        fixed += 1;
    }
    let mut rows = Vec::new();
    for v in list("delete") {
        rows.push(number(Some(&v), len)?);
    }
    rows.sort_unstable();
    rows.dedup();
    let deleted = rows.len();
    for row in rows.into_iter().rev() {
        let mut q = base();
        q["row"] = json!(row);
        super::forms::delete(s, &q)?;
    }
    let again = list("restore");
    let restored = again.len();
    for v in again {
        let was = data(s, Target::Table(there(s)?))?;
        let of = number(Some(&v), was.features.len())?;
        let place = place_there(was, of);
        let row = was.features.row(of).ok_or("no such record")?;
        let held: Vec<(String, Value)> = was.fields.iter().zip(row.values()).map(|(f, v)| (f.name.clone(), v.clone())).collect();
        let ds = data_mut(s, t)?;
        let mut cells = vec![Value::Null; ds.fields.len()];
        for (f, v) in held {
            if let Some(c) = ds.field_index(&f).and_then(|i| cells.get_mut(i)) {
                *c = v;
            }
        }
        // As answers with no place are put in: the record comes back whole, or not at all.
        let at = place.filter(|_| !table).map(|(x, y)| Geometry::Point(Coord { x, y }));
        if at.is_some() && ds.coord_crs() != Dataset::new("", GeometryType::Point, Vec::new()).coord_crs() {
            return Err("the layer isn't kept in latitude and longitude".into());
        }
        ds.push(at, cells);
    }
    if restored > 0
        && let Target::Layer(id) = t
        && let Some(l) = s.map_mut().layer_mut(id)
    {
        l.selection.clear();
        l.touch_geometry();
    }
    Ok(json!({"fixed": fixed, "deleted": deleted, "restored": restored}))
}

/// A text to compare spellings by: without case, spaces, marks and what isn't seen.
fn bare(t: &str) -> String {
    t.to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, '\u{17b6}'..='\u{17d3}')).collect()
}

/// Whether `a` and `b` differ by `most` letters at the most, put in, left out or typed for another.
pub fn near(a: &[char], b: &[char], most: usize) -> bool {
    if a.len().abs_diff(b.len()) > most {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = i;
        let mut left = i + 1;
        let mut next = vec![left];
        for (j, y) in b.iter().enumerate() {
            let up = row.get(j + 1).copied().unwrap_or(usize::MAX - 1);
            left = (before + usize::from(x != y)).min(up + 1).min(left + 1);
            before = up;
            next.push(left);
        }
        if next.iter().all(|n| *n > most) {
            return false;
        }
        row = next;
    }
    row.last().is_some_and(|n| *n <= most)
}

/// The most different answers compared with each other.
const MOST_SPELLINGS: usize = 1_500;

/// Answers that look like one answer spelt in several ways, the most usual first: those that
/// differ only by case, spaces and marks, and a rare one a letter or two from a usual one.
/// `all` are the different answers with how many gave each.
pub fn alike(all: &BTreeMap<String, usize>) -> Vec<Vec<(String, usize)>> {
    let mut by: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for (t, n) in all {
        let b = bare(t);
        if !b.is_empty() {
            by.entry(b).or_default().push((t.clone(), *n));
        }
    }
    let count = |v: &[(String, usize)]| v.iter().map(|x| x.1).sum::<usize>();
    let mut groups: Vec<(String, Vec<(String, usize)>)> = by.into_iter().collect();
    groups.sort_by_key(|g| std::cmp::Reverse(count(&g.1)));
    if groups.len() <= MOST_SPELLINGS {
        let digits = |t: &str| t.chars().filter(|c| c.is_numeric()).collect::<String>();
        let keys: Vec<(Vec<char>, String)> = groups.iter().map(|g| (g.0.chars().collect(), digits(&g.0))).collect();
        let mut into: Vec<Option<usize>> = vec![None; groups.len()];
        for (j, (b, bn)) in keys.iter().enumerate() {
            let rare = groups.get(j).map_or(0, |g| count(&g.1));
            // A letter or two in a short word makes another word.
            let most = if b.len() >= 10 { 2 } else { usize::from(b.len() >= 5) };
            if most == 0 {
                continue;
            }
            let usual = keys.iter().take(j).enumerate().find(|(i, (a, an))| {
                let n = groups.get(*i).map_or(0, |g| count(&g.1));
                into.get(*i) == Some(&None) && n >= 3 && rare * 3 <= n && an == bn && near(a, b, most)
            });
            if let (Some((i, _)), Some(o)) = (usual, into.get_mut(j)) {
                *o = Some(i);
            }
        }
        for (j, i) in into.iter().enumerate() {
            let Some(i) = i else { continue };
            let moved = groups.get_mut(j).map(|g| std::mem::take(&mut g.1)).unwrap_or_default();
            if let Some(g) = groups.get_mut(*i) {
                g.1.extend(moved);
            }
        }
    }
    let mut out: Vec<Vec<(String, usize)>> = groups.into_iter().map(|g| g.1).filter(|g| g.len() > 1).collect();
    for g in &mut out {
        g.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn survey() -> Session {
        let mut s = Session::new(Project::default());
        s.run("form.sample", &json!({})).unwrap();
        s.run("edit.enable", &json!({"on": true})).unwrap();
        s
    }

    fn list(s: &mut Session) -> Vec<Json> {
        let r = s.run("form.changes", &json!({"layer": "Households", "key": "hh_id"})).unwrap();
        r["changes"].as_array().unwrap().clone()
    }

    #[test]
    fn what_was_changed_anywhere_is_told_and_put_back() {
        let mut s = survey();
        let of = json!({"layer": "Households", "key": "hh_id"});
        assert!(s.run("form.changes", &of).is_err());
        let r = s.run("form.keep", &of).unwrap();
        assert_eq!((r["records"].as_u64(), r["table"].as_str()), (Some(3), Some("Households (as collected)")));
        assert!(list(&mut s).is_empty());
        // In the table, on the map, and its number too.
        s.run("edit.setValue", &json!({"layer": "Households", "row": 0, "field": "village", "value": "Trapeang"})).unwrap();
        let at = json!({"type": "Point", "coordinates": [104.6, 11.5]});
        s.run("edit.setGeometry", &json!({"layer": "Households", "row": 1, "geometry": at})).unwrap();
        s.run("edit.setValue", &json!({"layer": "Households", "row": 2, "field": "hh_id", "value": "HH-009"})).unwrap();
        let all = list(&mut s);
        let of_field: Vec<(&str, &str)> = all.iter().map(|c| (c["record"].as_str().unwrap(), c["field"].as_str().unwrap())).collect();
        assert_eq!(of_field, [("HH-001", "village"), ("HH-002", ""), ("HH-003", "hh_id")]);
        assert_eq!((all[0]["was"].as_str(), all[0]["now"].as_str()), (Some("Example village"), Some("Trapeang")));
        // Why, and the log as a table.
        let why = json!({"layer": "Households", "mark": mark(&["HH-001", "village"]), "text": "Asked again"});
        s.run("form.settle", &why).unwrap();
        s.run("form.changes", &json!({"layer": "Households", "key": "hh_id", "save": true})).unwrap();
        let log = s.project.tables.iter().find(|t| t.name == "Households (cleaning log)").unwrap();
        assert_eq!(log.dataset.features.value(0, 6).to_string(), "Asked again");
        // Put back, and one deleted with its members and brought back.
        let link = json!([{"table": "Household members", "key": "hh_id", "parentKey": "hh_id"}]);
        let values = json!([{"row": 0, "field": "village", "value": "Example village"}, {"row": 2, "field": "hh_id", "value": "HH-003"}]);
        s.run("form.fix", &json!({"layer": "Households", "values": values, "places": [{"row": 1, "of": 1}], "linked": link})).unwrap();
        assert!(list(&mut s).is_empty());
        s.run("form.fix", &json!({"layer": "Households", "delete": [0], "linked": link})).unwrap();
        assert_eq!(list(&mut s)[0]["what"], "Deleted");
        s.run("form.fix", &json!({"layer": "Households", "restore": [0]})).unwrap();
        assert!(list(&mut s).is_empty());
        // New ones since are taken in, and nothing else.
        let new = json!({"layer": "Households", "attributes": {"hh_id": "HH-010"}, "geometry": at});
        s.run("form.save", &new).unwrap();
        assert_eq!(s.run("form.keep", &of).unwrap()["added"], 1);
        assert_eq!(s.run("form.keep", &of).unwrap()["added"], 0);
    }

    #[test]
    fn a_wrong_value_changes_nothing() {
        let mut s = survey();
        let values = json!([{"row": 0, "field": "village", "value": "X"}, {"row": 1, "field": "land_ha", "value": "much"}]);
        assert!(s.run("form.fix", &json!({"layer": "Households", "values": values})).is_err());
        assert!(s.run("form.fix", &json!({"layer": "Households", "delete": [9]})).is_err());
        let ds = &s.map().layer_by_name("Households").unwrap().dataset;
        assert_eq!(ds.features.value(0, ds.field_index("village").unwrap()).to_string(), "Example village");
    }

    #[test]
    fn spellings_of_one_answer_are_told() {
        let of = |l: &[(&str, usize)]| alike(&l.iter().map(|(t, n)| (t.to_string(), *n)).collect());
        let g =
            of(&[("Trapeang Thma", 9), ("trapeang  thma", 1), ("Trapaeng Thma", 2), ("Prey Veng", 4), ("Village 1", 8), ("Village 2", 1)]);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].iter().map(|x| x.1).collect::<Vec<_>>(), [9, 2, 1]);
        // Short words, and two both usual, are their own.
        assert!(of(&[("Sok", 9), ("Sor", 1), ("Sokhan", 5), ("Sokham", 5)]).is_empty());
    }
}
