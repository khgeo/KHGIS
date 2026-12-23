//! The answers collected with KoBoToolbox (or ODK), put into the form they were asked with: its
//! download as a workbook or a `.csv`, headed by the questions' names or by their labels, the
//! repeated groups' answers each under their record.
//!
//! A record keeps the number KoBo gave it (`K123456`), so a download taken again next month adds
//! only what is new.

use std::collections::{BTreeSet, HashMap};

use rustgis_data::{Coord, Dataset, Field, FieldType, Geometry, Value, sheets};
use serde_json::{Value as Json, json};

use super::edit::{Target, data, data_mut, editing_on, typed};
use super::forms::next_like;
use super::ps;
use super::xlsform::norm;
use crate::{CmdResult, CommandSpec as C, Session};

/// The largest download read.
const MAX_BYTES: usize = 200 << 20;
/// The most answers not in their list said one by one.
const MAX_SAID: usize = 40;

pub fn commands() -> Vec<C> {
    vec![C::new("form.answers", "Add Answers from KoBo", "Form", add).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r#"{"data": base64 of the answers as KoBoToolbox saves them (.xlsx, .xls or .csv), "fileName"?: string, "form": the form they were asked with, as form.import gives it, "linked"?: [the forms of its repeated groups]} → how many records were added, how many were here already, and the columns left out"#,
    )]
}

type Table = rustgis_data::xform::Table;

struct Sheet {
    name: String,
    heads: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Sheet {
    /// The column headed `name`, whatever group is written before it.
    fn at(&self, name: &str) -> Option<usize> {
        self.heads
            .iter()
            .position(|h| h.eq_ignore_ascii_case(name))
            .or_else(|| self.heads.iter().position(|h| last(h).eq_ignore_ascii_case(name)))
    }
}

fn last(head: &str) -> &str {
    head.rsplit('/').next().unwrap_or(head).trim()
}

fn read(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let sheet = |name: String, (heads, rows): (Vec<String>, Vec<Vec<String>>)| Sheet {
        name,
        heads: heads.iter().map(|h| h.trim().to_string()).collect(),
        rows,
    };
    if !(bytes.starts_with(b"PK") || bytes.starts_with(&[0xD0, 0xCF])) {
        return Ok(vec![sheet(String::new(), sheets::table_csv(bytes).map_err(|e| e.to_string())?)]);
    }
    let mut out = Vec::new();
    for n in sheets::sheet_names(bytes).map_err(|e| e.to_string())? {
        let t = sheets::table(bytes, &n).map_err(|e| e.to_string())?;
        out.push(sheet(n, t));
    }
    Ok(out)
}

/// A question of a form, and where its answers are.
struct Question {
    field: usize,
    ty: FieldType,
    name: String,
    labels: Vec<String>,
    /// Its choices: what is kept for each, by its name and by its labels.
    choices: Option<HashMap<String, String>>,
    several: bool,
    column: Option<usize>,
    /// Columns headed the same, from another version of the form: the first with an answer is it.
    also: Vec<usize>,
    photo: bool,
    /// A column for each choice of one that takes several (`work/farm`: 1 or 0).
    each: Vec<(usize, String)>,
}

/// Columns KoBo adds to every download.
const MARKS: [&str; 5] = ["_id", "_uuid", "_submission_time", "_index", "__version__"];
/// The most different answers a question picked from a list has, when its list is told from them.
const MOST_CHOICES: usize = 40;

/// The form a KoBo download was asked with, told from the answers alone, as the survey and choices
/// sheets of an XLSForm; none for a file that isn't one. What the answers can't tell (when a
/// question is asked, what it allows) is left out.
pub(super) fn as_form(bytes: &[u8]) -> Result<Option<(Table, Table)>, String> {
    let sheets = read(bytes)?;
    let marked = |s: &Sheet| MARKS.iter().filter(|m| s.at(m).is_some()).count() >= 2;
    let Some(main) = sheets.iter().find(|s| marked(s) && s.at("_parent_index").is_none()) else { return Ok(None) };
    let (mut rows, mut choices) = (Vec::new(), Vec::new());
    asked(main, true, &mut rows, &mut choices);
    for s in sheets.iter().filter(|s| s.at("_parent_index").is_some()) {
        let table = s.at("_parent_table_name").and_then(|i| s.rows.first()?.get(i)).map_or("", |t| t.trim());
        if !table.is_empty() && !main.name.is_empty() && table != main.name {
            continue;
        }
        rows.push(vec!["begin_repeat".into(), s.name.clone(), s.name.clone()]);
        asked(s, false, &mut rows, &mut choices);
        rows.push(vec!["end_repeat".into(), String::new(), String::new()]);
    }
    let heads = |h: [&str; 3]| h.map(str::to_string).to_vec();
    Ok(Some(((heads(["type", "name", "label"]), rows), (heads(["list_name", "name", "label"]), choices))))
}

/// The questions of one sheet of answers.
fn asked(sheet: &Sheet, main: bool, rows: &mut Vec<Vec<String>>, choices: &mut Vec<Vec<String>>) {
    let has = |h: &str| sheet.heads.iter().any(|x| x == h);
    let gps = sheet.heads.iter().find_map(|h| h.strip_suffix("_latitude")).map(|b| last_of(b).trim_start_matches('_').to_string());
    let mut seen = BTreeSet::new();
    let mut placed = !main;
    for (i, h) in sheet.heads.iter().enumerate() {
        let name = last_of(h);
        if h.is_empty() || name.starts_with('_') || h.starts_with('_') || !seen.insert(h.clone()) {
            continue;
        }
        if h.strip_suffix("_URL").is_some_and(has) {
            continue;
        }
        // The columns headed so, one for each version of the form.
        let same: Vec<usize> = sheet.heads.iter().enumerate().skip(i).filter(|(_, x)| *x == h).map(|(i, _)| i).collect();
        let answers: Vec<&str> =
            sheet.rows.iter().filter_map(|r| same.iter().filter_map(|i| r.get(*i)).map(|t| t.trim()).find(|t| !t.is_empty())).collect();
        let ticks = |all: &[&str]| all.iter().all(|t| matches!(*t, "0" | "1" | "0.0" | "1.0"));
        if h.rsplit_once('/').is_some_and(|(of, _)| has(of)) && ticks(&answers) {
            continue;
        }
        let kept: String = name.chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200d}' | '\u{feff}')).collect();
        let kept: String = kept.chars().map(|c| if c.is_whitespace() || c == '/' { '_' } else { c }).take(60).collect();
        let mut add = |kind: String| rows.push(vec![kind, kept.clone(), name.to_string()]);
        if gps.as_deref() == Some(name) {
            add("geopoint".into());
            placed = true;
            continue;
        }
        if answers.is_empty() {
            continue;
        }
        if has(&format!("{h}_URL")) {
            add("image".into());
            continue;
        }
        let each: Vec<&str> = sheet.heads.iter().filter_map(|x| x.strip_prefix(h.as_str())?.strip_prefix('/')).collect();
        if !each.is_empty() {
            let list = format!("list_{}", rows.len() + 1);
            for c in each {
                // Kept one after another between spaces: none in a name.
                choices.push(vec![list.clone(), c.split_whitespace().collect::<Vec<_>>().join("_"), c.to_string()]);
            }
            rows.push(vec![format!("select_multiple {list}"), kept.clone(), name.to_string()]);
            continue;
        }
        let kind = kind_of(name, &answers);
        let different: BTreeSet<&str> = answers.iter().copied().collect();
        if kind == "text"
            && different.len() <= MOST_CHOICES
            && different.len() * 2 <= answers.len()
            && different.iter().all(|t| t.chars().count() <= 120)
        {
            let list = format!("list_{}", rows.len() + 1);
            // In the order they come, the most usual ones first.
            let mut by: Vec<(usize, &str)> = different.iter().map(|d| (answers.iter().filter(|a| *a == d).count(), *d)).collect();
            by.sort_by_key(|a| std::cmp::Reverse(a.0));
            choices.extend(by.into_iter().map(|(_, c)| vec![list.clone(), c.to_string(), c.to_string()]));
            rows.push(vec![format!("select_one {list}"), kept.clone(), name.to_string()]);
        } else {
            rows.push(vec![kind.to_string(), kept.clone(), name.to_string()]);
        }
    }
    if let Some(g) = gps.filter(|_| !placed) {
        rows.push(vec!["geopoint".into(), g.clone(), g]);
    }
}

/// A heading without its groups' names, where it is of names: a label may have a `/` of its own.
fn last_of(head: &str) -> &str {
    if head.is_ascii() && !head.contains(' ') { last(head) } else { head.trim() }
}

/// The type of question `answers` are of.
fn kind_of(name: &str, answers: &[&str]) -> &'static str {
    if matches!(name, "start" | "end") {
        return if name == "start" { "start" } else { "end" };
    }
    let all = |f: &dyn Fn(&str) -> bool| answers.iter().all(|t| f(t));
    // A phone number or a code begins with a nought: text.
    let plain = |t: &str| !(t.len() > 1 && t.starts_with('0') && !t.starts_with("0."));
    let is = |t: &str, ty| typed(json!(t), ty).is_ok_and(|v| !v.is_null());
    if all(&|t| plain(t) && t.parse::<i64>().is_ok()) {
        "integer"
    } else if all(&|t| plain(t) && t.parse::<f64>().is_ok_and(f64::is_finite)) {
        "decimal"
    } else if all(&|t| t.len() == 10 && is(t, FieldType::Date)) {
        "date"
    } else if all(&|t| t.len() > 10 && t.get(..19).is_some_and(|t| is(t, FieldType::DateTime))) {
        "datetime"
    } else {
        "text"
    }
}

/// `form`'s questions that `ds` has the fields of, but the record's number.
fn questions(form: &Json, ds: &Dataset, key: &str) -> Vec<Question> {
    let text = |v: &Json| v.as_str().unwrap_or_default().to_string();
    form["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let f = i.get("Field")?;
            let name = text(&f["field"]);
            let field = ds.field_index(&name).filter(|_| !name.eq_ignore_ascii_case(key))?;
            let list = form["lists"].get(f["list"].as_str().unwrap_or_default()).and_then(Json::as_array);
            let choices = list.map(|l| {
                let mut all = HashMap::new();
                // Names last: a name is itself even where it is another's label.
                for c in l {
                    let (a, b) = (text(&c["label"]), text(&c["second"]));
                    for t in [&a, &b].into_iter().filter(|t| !t.is_empty()) {
                        all.entry(norm(t)).or_insert_with(|| text(&c["name"]));
                    }
                }
                for c in l {
                    all.insert(norm(&text(&c["name"])), text(&c["name"]));
                }
                all
            });
            Some(Question {
                field,
                ty: ds.fields.get(field)?.ty,
                name,
                labels: [&f["label"], &f["second"]].into_iter().map(|l| norm(&text(l))).filter(|l| !l.is_empty()).collect(),
                choices,
                several: f["fill"] == "Multiple",
                column: None,
                also: Vec::new(),
                photo: f["fill"] == "Photo",
                each: Vec::new(),
            })
        })
        .collect()
}

/// Finds each question's column by its name, else by its label; the headings left over.
fn columns(sheet: &Sheet, all: &mut [Question]) -> Vec<String> {
    let mut used = vec![false; sheet.heads.len()];
    let heads: Vec<(String, String)> = sheet.heads.iter().map(|h| (norm(h), norm(last(h)))).collect();
    let rules: [&dyn Fn(&Question, usize) -> bool; 4] = [
        &|q, i| sheet.heads.get(i).is_some_and(|h| h.eq_ignore_ascii_case(&q.name)),
        &|q, i| sheet.heads.get(i).is_some_and(|h| last(h).eq_ignore_ascii_case(&q.name)),
        &|q, i| heads.get(i).is_some_and(|h| q.labels.contains(&h.0)),
        &|q, i| heads.get(i).is_some_and(|h| q.labels.contains(&h.1)),
    ];
    for rule in rules {
        for q in all.iter_mut().filter(|q| q.column.is_none()) {
            if let Some(i) = (0..used.len()).find(|i| used.get(*i) == Some(&false) && rule(q, *i)) {
                q.column = Some(i);
                if let Some(u) = used.get_mut(i) {
                    *u = true;
                }
            }
        }
    }
    for q in all.iter_mut() {
        let Some(own) = q.column.and_then(|c| sheet.heads.get(c)) else { continue };
        let url = format!("{own}_URL");
        let mut links = Vec::new();
        for (i, h) in sheet.heads.iter().enumerate() {
            let link = q.photo && h.eq_ignore_ascii_case(&url);
            if used.get(i) == Some(&false) && (h == own || link) {
                if link {
                    links.push(i)
                } else {
                    q.also.push(i)
                }
                if let Some(u) = used.get_mut(i) {
                    *u = true;
                }
            }
        }
        // A photo is found by its address; its file's name alone shows nothing.
        if !links.is_empty() {
            q.also.extend(q.column.take());
            links.append(&mut q.also);
            q.also = links;
        }
    }
    for q in all.iter_mut().filter(|q| q.several) {
        let Some(choices) = &q.choices else { continue };
        for (i, h) in sheet.heads.iter().enumerate() {
            let Some((of, one)) = h.rsplit_once('/').filter(|_| used.get(i) == Some(&false)) else { continue };
            let mine = last(of).eq_ignore_ascii_case(&q.name) || q.labels.contains(&norm(of)) || q.labels.contains(&norm(last(of)));
            if let Some(name) = choices.get(&norm(one)).filter(|_| mine) {
                q.each.push((i, name.clone()));
                if let Some(u) = used.get_mut(i) {
                    *u = true;
                }
            }
        }
    }
    let left = sheet.heads.iter().zip(&used).filter(|(h, u)| !**u && !h.is_empty() && !last(h).starts_with('_') && !h.starts_with('_'));
    left.map(|(h, _)| h.clone()).collect()
}

/// `q`'s answer in `row`, as its field keeps it; what isn't in its list is kept as it is, and said.
fn answer(q: &Question, row: &[String], odd: &mut BTreeSet<String>) -> Value {
    let cell = |i: usize| row.get(i).map_or("", |t| t.trim());
    let text = q.column.iter().chain(&q.also).map(|i| cell(*i)).find(|t| !t.is_empty()).unwrap_or_default();
    let yes = |t: &str| matches!(t.to_lowercase().as_str(), "1" | "1.0" | "true" | "yes" | "ok");
    if let Some(choices) = &q.choices {
        if q.several {
            let names: Option<Vec<&String>> = text.split_whitespace().map(|t| choices.get(&norm(t))).collect();
            let ticked: Vec<&str> = q.each.iter().filter(|(i, _)| yes(cell(*i))).map(|(_, n)| n.as_str()).collect();
            return match names {
                Some(n) if !n.is_empty() => Value::Text(n.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(" ")),
                _ if !ticked.is_empty() => Value::Text(ticked.join(" ")),
                _ if text.is_empty() => Value::Null,
                _ => match choices.get(&norm(text)) {
                    Some(n) => Value::Text(n.clone()),
                    None => {
                        odd.insert(format!("{}: {text}", q.name));
                        Value::Text(text.to_string())
                    }
                },
            };
        }
        if text.is_empty() {
            return Value::Null;
        }
        return match choices.get(&norm(text)) {
            Some(n) => Value::Text(n.clone()),
            None => {
                odd.insert(format!("{}: {text}", q.name));
                Value::Text(text.to_string())
            }
        };
    }
    if text.is_empty() {
        return Value::Null;
    }
    // 2023-05-01T08:12:09.000+07:00: the time as it was on the phone.
    let text = match q.ty {
        FieldType::Boolean => {
            if yes(text) {
                "true"
            } else {
                "false"
            }
        }
        FieldType::Date => text.get(..10).unwrap_or(text),
        FieldType::DateTime => text.get(..19).unwrap_or(text),
        _ => text,
    };
    typed(json!(text), q.ty).ok().filter(|v| !v.is_null()).unwrap_or_else(|| {
        odd.insert(format!("{}: {text}", q.name));
        Value::Null
    })
}

/// Where the record's place is: its latitude's and longitude's columns, or the one with both.
enum Place {
    Two(usize, usize),
    One(usize),
}

fn place_columns(sheet: &Sheet, form: &Json, all: &[Question]) -> Option<Place> {
    let of = |t: &str| norm(form[t].as_str().unwrap_or_default());
    let (gps, label) = (of("gps"), of("place"));
    let other = |h: &str| all.iter().any(|q| norm(&q.name) == h || q.labels.iter().any(|l| l == h));
    let mut found = None;
    for (i, h) in sheet.heads.iter().enumerate() {
        // _Q1_GPS_latitude, group/_Q1_GPS_latitude, _group/Q1_GPS_latitude
        let Some(base) = h.strip_suffix("_latitude") else { continue };
        let Some(lon) = sheet.heads.iter().position(|x| x.strip_suffix("_longitude") == Some(base)) else { continue };
        let of = norm(last(base).trim_start_matches('_'));
        let whole = norm(base.trim_start_matches('_'));
        if of == gps || whole == label || of == label {
            return Some(Place::Two(i, lon));
        }
        if found.is_none() && !other(&of) && !other(&whole) {
            found = Some(Place::Two(i, lon));
        }
    }
    let one = || sheet.heads.iter().position(|h| (!gps.is_empty() && norm(last(h)) == gps) || (!label.is_empty() && norm(h) == label));
    found.or_else(|| one().map(Place::One))
}

fn place(p: &Place, row: &[String]) -> Option<Geometry> {
    let n = |t: &str| t.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let (lat, lon) = match p {
        Place::Two(a, b) => (n(row.get(*a)?)?, n(row.get(*b)?)?),
        Place::One(i) => {
            let mut all = row.get(*i)?.split_whitespace();
            (n(all.next()?)?, n(all.next()?)?)
        }
    };
    (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0)).then_some(Geometry::Point(Coord { x: lon, y: lat }))
}

/// The layer or table a form is of.
fn target(s: &Session, form: &Json) -> Result<Target, String> {
    let name = form["source"]["name"].as_str().ok_or("the form names no layer or table")?;
    let found = if form["source"]["table"] == true {
        s.project.tables.iter().position(|t| t.name.eq_ignore_ascii_case(name)).map(Target::Table)
    } else {
        s.map().layer_by_name(name).filter(|l| !l.is_raster()).map(|l| Target::Layer(l.id))
    };
    found.ok_or_else(|| format!("'{name}' isn't in this project"))
}

/// The field that numbers a form's records.
fn key_of(form: &Json) -> Option<&str> {
    let items = form["items"].as_array()?;
    items.iter().filter_map(|i| i.get("Field")).find(|f| f["fill"] == "Number").and_then(|f| f["field"].as_str())
}

/// The sheet of a repeated group's answers: the one of its name or its title, else the only one.
fn sheet_of<'a>(sheets: &[&'a Sheet], link: &Json, groups: usize) -> Option<&'a Sheet> {
    let (name, title) = (norm(link["name"].as_str().unwrap_or_default()), norm(link["title"].as_str().unwrap_or_default()));
    // A sheet's name is cut at 31 characters.
    let is = |s: &Sheet, of: &str| {
        let n = norm(&s.name);
        !of.is_empty() && !n.is_empty() && (n == of || of.starts_with(&n))
    };
    let found = sheets.iter().find(|s| is(s, &name)).or_else(|| sheets.iter().find(|s| is(s, &title)));
    found.or(if groups == 1 && sheets.len() == 1 { sheets.first() } else { None }).copied()
}

fn cells(fields: &[Field], all: &[Question], row: &[String], odd: &mut BTreeSet<String>) -> Vec<Value> {
    let mut out = vec![Value::Null; fields.len()];
    for q in all {
        if let Some(c) = out.get_mut(q.field) {
            *c = answer(q, row, odd);
        }
    }
    out
}

fn add(s: &mut Session, p: &Json) -> CmdResult {
    use base64::Engine;
    editing_on(s)?;
    let given = ps(p, "data").ok_or("data is required")?;
    if given.len() / 4 * 3 > MAX_BYTES {
        return Err("the file is too large".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(given.as_bytes()).map_err(|e| format!("data: {e}"))?;
    let form = p.get("form").filter(|f| f.is_object()).ok_or("form is required")?;
    let to = target(s, form)?;
    let key = key_of(form).ok_or("the form has no field that numbers its records")?.to_string();
    let sheets = read(&bytes)?;
    drop(bytes);
    if sheets.iter().any(|s| s.name.eq_ignore_ascii_case("survey") && s.at("type").is_some()) {
        return Err("this is the form, not its answers. In KoBoToolbox: Data, Downloads, XLS".into());
    }
    let (under, main): (Vec<&Sheet>, Vec<&Sheet>) = sheets.iter().partition(|s| s.at("_parent_index").is_some());
    let main = *main.first().ok_or("the file has no sheet of records")?;

    let ds = data(s, to)?;
    let fields = ds.fields.clone();
    let k = ds.field_index(&key).ok_or_else(|| format!("no field named '{key}'"))?;
    let mut all = questions(form, ds, &key);
    let mut left = columns(main, &mut all);
    if all.iter().all(|q| q.column.is_none() && q.also.is_empty() && q.each.is_empty()) {
        return Err("none of this file's columns is a question of this form: choose the form it was asked with".into());
    }
    let spot = if matches!(to, Target::Layer(_)) { place_columns(main, form, &all) } else { None };
    if spot.is_some() && ds.coord_crs() != Dataset::new("", rustgis_data::GeometryType::Point, Vec::new()).coord_crs() {
        return Err("the form's layer isn't kept in latitude and longitude".into());
    }
    if let Some(p) = &spot {
        // The place's own columns aren't left out.
        let used: Vec<&String> = match p {
            Place::Two(a, b) => [*a, *b].iter().filter_map(|i| main.heads.get(*i)).collect(),
            Place::One(i) => main.heads.get(*i).into_iter().collect(),
        };
        let gps = [form["gps"].as_str(), form["place"].as_str()].map(|t| norm(t.unwrap_or_default()));
        let bare = |h: &str| {
            ["_latitude", "_longitude", "_altitude", "_precision"]
                .iter()
                .find_map(|e| h.strip_suffix(e))
                .unwrap_or(h)
                .trim_start_matches('_')
                .to_string()
        };
        left.retain(|h| !used.contains(&h) && !gps.iter().any(|g| !g.is_empty() && (norm(&bare(h)) == *g || norm(last(&bare(h))) == *g)));
    }
    let (id, uuid, own, index) = (main.at("_id"), main.at("_uuid").or_else(|| main.at("instanceID")), main.at(&key), main.at("_index"));
    let mut here: BTreeSet<String> = ds.features.column(k).map(|v| v.to_string()).collect();
    let mut odd = BTreeSet::new();
    let (mut added, mut already, mut placeless, mut linked) = (0, 0, 0, 0);
    let mut numbers: HashMap<String, String> = HashMap::new();
    for (n, row) in main.rows.iter().enumerate() {
        let cell = |i: Option<usize>| i.and_then(|i| row.get(i)).map(|t| t.trim()).filter(|t| !t.is_empty());
        let number = cell(id).map(|t| format!("K{t}")).or_else(|| cell(uuid).or(cell(own)).map(str::to_string));
        let number = number.unwrap_or_else(|| data(s, to).map(|ds| next_like(ds, &key, "R-001")).unwrap_or_default());
        if !here.insert(number.clone()) {
            already += 1;
            continue;
        }
        let mut values = cells(&fields, &all, row, &mut odd);
        if let (Some(c), Some(f)) = (values.get_mut(k), fields.get(k)) {
            *c = typed(json!(number), f.ty)?;
        }
        let at = spot.as_ref().and_then(|p| place(p, row));
        placeless += usize::from(spot.is_some() && at.is_none());
        data_mut(s, to)?.push(at, values);
        numbers.insert(cell(index).map_or_else(|| (n + 1).to_string(), str::to_string), number);
        added += 1;
    }

    let links: Vec<&Json> = form["items"].as_array().into_iter().flatten().filter_map(|i| i.get("Linked")).collect();
    let mut taken = Vec::new();
    for l in &links {
        let source = &l["source"]["name"];
        let Some(sub) = p.get("linked").and_then(Json::as_array).into_iter().flatten().find(|f| &f["source"]["name"] == source) else {
            continue;
        };
        let Some(sheet) = sheet_of(&under, l, links.len()) else { continue };
        taken.push(sheet.name.clone());
        let to = target(s, sub)?;
        let ds = data(s, to)?;
        let fields = ds.fields.clone();
        let key = l["key"].as_str().unwrap_or_default();
        let k = ds.field_index(key).ok_or_else(|| format!("no field named '{key}'"))?;
        let mut all = questions(sub, ds, key);
        left.extend(columns(sheet, &mut all).into_iter().map(|h| format!("{}: {h}", sheet.name)));
        let (parent, table) = (sheet.at("_parent_index"), sheet.at("_parent_table_name"));
        for row in &sheet.rows {
            let cell = |i: Option<usize>| i.and_then(|i| row.get(i)).map_or("", |t| t.trim());
            // One of a record here already, or under another repeated group.
            if !cell(table).is_empty() && !main.name.is_empty() && cell(table) != main.name {
                continue;
            }
            let Some(number) = numbers.get(cell(parent)) else { continue };
            let mut values = cells(&fields, &all, row, &mut odd);
            if let (Some(c), Some(f)) = (values.get_mut(k), fields.get(k)) {
                *c = typed(json!(number), f.ty)?;
            }
            data_mut(s, to)?.push(None, values);
            linked += 1;
        }
    }
    left.extend(under.iter().filter(|s| !taken.contains(&s.name)).map(|s| format!("{}: the whole sheet", s.name)));
    if let Target::Layer(id) = to
        && let Some(l) = s.map_mut().layer_mut(id)
    {
        l.selection.clear();
        l.touch_geometry();
    }
    let n = odd.len();
    let odd: Vec<String> = odd.into_iter().take(MAX_SAID).collect();
    Ok(json!({"added": added, "already": already, "linked": linked, "noPlace": placeless, "left": left, "odd": odd, "oddCount": n}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn coded(sheets: &[(&str, &[&[&str]])]) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(rustgis_data::sheets::xlsx(sheets))
    }

    /// A health facilities form as the one in use: Khmer labels, a place, choices by a rule, one
    /// that takes several, and a repeated group.
    fn session() -> (Session, Json) {
        let survey: &[&[&str]] = &[
            &["type", "name", "label"],
            &["start", "start", ""],
            &["geopoint", "Q1_GPS", "ចាប់យកទីតាំង\u{200b} GPS"],
            &["select_one k", "Q2_TypeHF", "ប្រភេទ"],
            &["select_multiple v", "services", "សេវា"],
            &["text", "Q6_Name", "ឈ្មោះទីតាំង"],
            &["integer", "beds", "Beds"],
            &["begin_repeat", "staff", "Staff"],
            &["text", "s_name", "Name"],
            &["end_repeat", "", ""],
        ];
        let choices: &[&[&str]] = &[
            &["list_name", "name", "label"],
            &["k", "public", "សាធារណៈ"],
            &["k", "private", "ឯកជន"],
            &["v", "birth", "សម្រាល"],
            &["v", "lab", "ពិសោធន៍ ឈាម"],
        ];
        let mut s = Session::new(Project::default());
        let r = s
            .run(
                "form.import",
                &json!({"data": coded(&[("survey", survey), ("choices", choices), ("settings", &[])]), "fileName": "HF.xlsx"}),
            )
            .unwrap();
        let forms = r["forms"].as_array().unwrap().clone();
        (s, json!({"form": forms[0], "linked": [forms[1]]}))
    }

    fn at(s: &Session, row: usize, field: &str) -> String {
        let d = &s.map().layer_by_name("HF").unwrap().dataset;
        d.features.value(row, d.field_index(field).unwrap()).to_string()
    }

    #[test]
    fn a_kobo_download_fills_the_form() {
        let (mut s, forms) = session();
        // By the questions' names, a group's before them.
        let main: &[&[&str]] = &[
            &[
                "start",
                "Q1_GPS",
                "_Q1_GPS_latitude",
                "_Q1_GPS_longitude",
                "_Q1_GPS_altitude",
                "_Q1_GPS_precision",
                "g/Q2_TypeHF",
                "services",
                "services/birth",
                "services/lab",
                "Q6_Name",
                "beds",
                "extra",
                "_id",
                "_uuid",
                "_submission_time",
                "_index",
            ],
            &[
                "2023-05-01T08:12:09.000+07:00",
                "13.1 103.2 0 5",
                "13.1",
                "103.2",
                "0",
                "5",
                "public",
                "birth lab",
                "1",
                "1",
                "HC Sangke",
                "12",
                "x",
                "501",
                "u1",
                "2023-05-01T09:00:00",
                "1",
            ],
            &[
                "2023-05-02T08:12:09.000+07:00",
                "",
                "",
                "",
                "",
                "",
                "clinic",
                "",
                "",
                "",
                "Clinic A",
                "many",
                "",
                "502",
                "u2",
                "2023-05-02T09:00:00",
                "2",
            ],
        ];
        let staff: &[&[&str]] = &[
            &["s_name", "_index", "_parent_table_name", "_parent_index"],
            &["Sok", "1", "HF 2023", "1"],
            &["Chan", "2", "HF 2023", "1"],
            &["Lost", "3", "HF 2023", "9"],
        ];
        let mut p = forms.clone();
        p["data"] = json!(coded(&[("HF 2023", main), ("staff", staff)]));
        let r = s.run("form.answers", &p).unwrap();
        assert_eq!((&r["added"], &r["already"], &r["linked"], &r["noPlace"]), (&json!(2), &json!(0), &json!(2), &json!(1)));
        // One step to undo.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.map().layer_by_name("HF").unwrap().dataset.features.len() + s.project.tables[0].dataset.features.len(), 0);
        assert_eq!(s.run("form.answers", &p).unwrap()["added"], 2);
        assert_eq!(r["left"], json!(["extra"]));
        assert_eq!(r["odd"], json!(["Q2_TypeHF: clinic", "beds: many"]));
        let row = |s: &Session, r| ["record_id", "start", "Q2_TypeHF", "services", "Q6_Name", "beds"].map(|f| at(s, r, f));
        assert_eq!(row(&s, 0).map(|t| t.replace(' ', "T"))[..3], ["K501", "2023-05-01T08:12:09", "public"]);
        assert_eq!(row(&s, 0)[3..], ["birth lab", "HC Sangke", "12"]);
        let l = s.map().layer_by_name("HF").unwrap();
        assert_eq!(l.dataset.features.geometry(0), Some(&Geometry::Point(Coord { x: 103.2, y: 13.1 })));
        assert!(l.dataset.features.geometry(1).is_none());
        let t = &s.project.tables[0].dataset;
        assert_eq!((t.features.len(), t.features.value(1, 0).to_string()), (2, "K501".to_string()));
        // Next month's download holds these too: only what is new is added.
        let r = s.run("form.answers", &p).unwrap();
        assert_eq!((&r["added"], &r["already"], &r["linked"]), (&json!(0), &json!(2), &json!(0)));
        // A record filled in here takes the next of its own numbers, not of KoBo's.
        let d = &s.map().layer_by_name("HF").unwrap().dataset;
        assert_eq!(next_like(d, "record_id", "R-001"), "R-001");
    }

    /// A download with no form: one is made from it, its columns repeated by a second version of the
    /// form put together, its photos by their address.
    #[test]
    fn a_form_is_told_from_the_answers() {
        let main: &[&[&str]] = &[
            &[
                "start",
                "ទីតាំង GPS",
                "_ទីតាំង GPS_latitude",
                "_ទីតាំង GPS_longitude",
                "ប្រភេទ/មូលដ្ឋាន",
                "ឈ្មោះ",
                "រូប 1",
                "រូប 1_URL",
                "ទូរសព្ទ",
                "beds",
                "ប្រភេទ/មូលដ្ឋាន",
                "សេវា",
                "សេវា/ពិនិត្យ ឈាម",
                "សេវា/សម្រាល",
                "ទទេ",
                "_id",
                "_uuid",
                "_index",
            ],
            &[
                "2024-02-25T15:33:47",
                "12.9 104.5 2 8",
                "12.9",
                "104.5",
                "សាធារណៈ",
                "A",
                "IMG_1.jpg",
                "https://x.org/1.jpg",
                "012794349x",
                "4",
                "",
                "ពិនិត្យ ឈាម សម្រាល",
                "1",
                "1",
                "",
                "11",
                "a",
                "1",
            ],
            &["2024-02-26T15:33:47", "12.8 104.6 2 8", "12.8", "104.6", "ឯកជន", "B", "", "", "", "7", "", "", "", "", "", "12", "b", "2"],
            &["2024-02-27T15:33:47", "", "", "", "", "C", "", "", "", "", "សាធារណៈ", "សម្រាល", "0", "1", "", "13", "c", "3"],
            &["2024-02-27T15:33:47", "", "", "", "", "D", "", "", "", "", "ឯកជន", "", "", "", "", "14", "d", "4"],
        ];
        let staff: &[&[&str]] = &[&["Name", "_index", "_parent_table_name", "_parent_index"], &["Sok", "1", "HF", "3"]];
        let file = coded(&[("HF", main), ("staff", staff)]);
        let mut s = Session::new(Project::default());
        let r = s.run("form.import", &json!({"data": file, "fileName": "Health_2024.xlsx"})).unwrap();
        assert_eq!((&r["name"], &r["layer"], &r["answers"]), (&json!("Health 2024"), &json!(true), &json!(true)));
        let l = s.map().layer_by_name("Health 2024").unwrap();
        let fields: Vec<_> = l.dataset.fields.iter().map(|f| (f.name.as_str(), f.ty)).collect();
        use FieldType::{DateTime, Integer, Text};
        assert_eq!(
            fields,
            [
                ("record_id", Text),
                ("start", DateTime),
                ("ប្រភេទ_មូលដ្ឋាន", Text),
                ("ឈ្មោះ", Text),
                ("រូប_1", Text),
                ("ទូរសព្ទ", Text),
                ("beds", Integer),
                ("សេវា", Text)
            ]
        );
        assert_eq!(r["notes"].as_array().unwrap().len(), 1, "{}", r["notes"]);
        let f = &r["forms"];
        let a = s.run("form.answers", &json!({"data": file, "form": f[0], "linked": [f[1]]})).unwrap();
        assert_eq!((&a["added"], &a["linked"], &a["odd"], &a["left"]), (&json!(4), &json!(1), &json!([]), &json!(["ទទេ"])));
        let d = &s.map().layer_by_name("Health 2024").unwrap().dataset;
        let at = |r: usize, f: &str| d.features.value(r, d.field_index(f).unwrap()).to_string();
        assert_eq!((0..4).map(|r| at(r, "ប្រភេទ_មូលដ្ឋាន")).collect::<Vec<_>>(), ["សាធារណៈ", "ឯកជន", "សាធារណៈ", "ឯកជន"]);
        assert_eq!((at(0, "រូប_1"), at(0, "សេវា"), at(2, "សេវា")), ("https://x.org/1.jpg".into(), "ពិនិត្យ_ឈាម សម្រាល".into(), "សម្រាល".into()));
        assert_eq!(s.project.tables[0].dataset.features.value(0, 0).to_string(), "K13");
        assert!(d.features.geometry(1).is_some() && d.features.geometry(2).is_none());
    }

    #[test]
    fn labels_head_a_download_too_and_csv_is_read() {
        use base64::Engine;
        let (mut s, forms) = session();
        // By the labels, as KoBo's CSV writes them, one of its choices' names with a space in it.
        let csv = "\u{feff}\"ចាប់យកទីតាំង\u{200b} GPS\";\"_ចាប់យកទីតាំង\u{200b} GPS_latitude\";\"_ចាប់យកទីតាំង\u{200b} GPS_longitude\";\"ប្រភេទ\";\"សេវា\";\"សេវា/សម្រាល\";\"សេវា/ពិសោធន៍ ឈាម\";\"ឈ្មោះទីតាំង\";\"_id\"\n\
            \"12.0 105.0 0 0\";\"12.0\";\"105.0\";\"ឯកជន\";\"ពិសោធន៍ ឈាម\";\"0\";\"1\";\"មន្ទីរ; ក\";\"77\"\n";
        let mut p = forms;
        p["data"] = json!(base64::engine::general_purpose::STANDARD.encode(csv));
        let r = s.run("form.answers", &p).unwrap();
        assert_eq!((&r["added"], &r["left"], &r["odd"]), (&json!(1), &json!([]), &json!([])));
        assert_eq!(["record_id", "Q2_TypeHF", "services", "Q6_Name"].map(|f| at(&s, 0, f)), ["K77", "private", "lab", "មន្ទីរ; ក"]);
        assert!(s.map().layer_by_name("HF").unwrap().dataset.features.geometry(0).is_some());
        // Another form's answers, or the form itself, are refused.
        p["data"] = json!(coded(&[("S", &[&["a", "b"], &["1", "2"]])]));
        assert!(s.run("form.answers", &p).unwrap_err().contains("none of this file's columns"));
        p["data"] = json!(coded(&[("survey", &[&["type", "name"], &["text", "x"]])]));
        assert!(s.run("form.answers", &p).unwrap_err().contains("this is the form"));
    }
}
