//! A survey form designed for KoBoToolbox or ODK (an XLSForm: a workbook of questions, choices and
//! settings) made ready to fill in here: a point layer (or a table, where it asks for no place) for
//! its records, a table for each repeated group, and the forms the Form tab shows.
//!
//! What a form here can't ask is said, never passed over silently.

use std::collections::{BTreeMap, BTreeSet};

use rustgis_data::{Dataset, Field, FieldType, GeometryType, sheets};
use serde_json::{Value as Json, json};

use super::ps;
use crate::{CmdResult, CommandSpec as C, Session, xpath};

/// The largest workbook read: a form's holds text alone.
const MAX_BYTES: usize = 32 << 20;
/// The most questions a form has.
const MAX_QUESTIONS: usize = 3000;

pub fn commands() -> Vec<C> {
    vec![C::new("form.import", "Import KoBo Form (XLSForm)", "Form", import).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r#"{"data": base64 of a survey form as KoBoToolbox and ODK save it: an XLSForm workbook (.xlsx or .xls) or an XForm (.xml), "fileName"?: string} → a layer or table for its records, a table for each repeated group, their forms, and what was left out"#,
    )]
}

/// A sheet's rows by their headings' names, lower case.
struct Sheet {
    heads: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Sheet {
    fn of((heads, rows): rustgis_data::xform::Table) -> Option<Sheet> {
        (!heads.is_empty()).then(|| Sheet { heads: heads.iter().map(|h| h.trim().to_string()).collect(), rows })
    }

    fn read(bytes: &[u8], name: &str) -> Result<Option<Sheet>, String> {
        let all = sheets::sheet_names(bytes).map_err(|e| e.to_string())?;
        let Some(name) = all.iter().find(|n| n.trim().eq_ignore_ascii_case(name)) else { return Ok(None) };
        // KoBoToolbox leaves a form's settings sheet empty.
        Ok(Sheet::of(sheets::table(bytes, name).map_err(|e| e.to_string())?))
    }

    fn at(&self, names: &[&str]) -> Option<usize> {
        names.iter().find_map(|n| self.heads.iter().position(|h| h.eq_ignore_ascii_case(n)))
    }

    fn cell<'a>(&self, row: &'a [String], names: &[&str]) -> &'a str {
        self.at(names).and_then(|i| row.get(i)).map_or("", |t| t.trim())
    }

    /// The languages its `label::…` columns name, in their order.
    fn languages(&self) -> Vec<String> {
        self.heads.iter().filter_map(|h| language(h, "label")).filter(|l| !l.is_empty()).collect()
    }

    /// `what` (`label`, `hint`) in `lang`, or in none.
    fn said(&self, row: &[String], what: &str, lang: Option<&str>) -> String {
        let at = self.heads.iter().position(|h| language(h, what).as_deref() == Some(lang.unwrap_or_default()));
        plain(at.and_then(|i| row.get(i)).map_or("", |t| t.trim()))
    }
}

/// The language a heading is in: `label::ខ្មែរ (km)`, `label:en`; empty for a bare `label`.
fn language(head: &str, what: &str) -> Option<String> {
    let rest = head.get(..what.len()).filter(|h| h.eq_ignore_ascii_case(what)).and_then(|_| head.get(what.len()..))?.trim_start();
    if rest.is_empty() {
        return Some(String::new());
    }
    rest.strip_prefix("::").or_else(|| rest.strip_prefix(':')).map(|l| l.trim().to_string())
}

/// The text of a label or a heading to compare: without its marks, spaces and case.
pub(super) fn norm(text: &str) -> String {
    let t: String = plain(text).chars().filter(|c| !matches!(c, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}')).collect();
    t.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A label without its marks: `**bold**`, `<span style="…">`, `# heading`.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        // `< 5` is no tag.
        let is_tag = tag[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match tag.find('>').filter(|_| is_tag) {
            Some(end) => rest = &tag[end + 1..],
            None => {
                out.push('<');
                rest = &tag[1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace("__", "");
    out.lines().map(|l| l.trim_start_matches('#').trim()).collect::<Vec<_>>().join("\n").trim().to_string()
}

fn yes(t: &str) -> bool {
    matches!(t.to_ascii_lowercase().as_str(), "yes" | "true" | "true()" | "1")
}

/// Records of one kind: the survey's, or a repeated group's.
struct Records {
    title: String,
    fields: Vec<Field>,
    items: Vec<Json>,
    lists: BTreeSet<String>,
    /// The lists asked with "or other": the language it is said in is the form's second too.
    other: BTreeSet<String>,
    place: bool,
}

impl Records {
    fn new(title: String) -> Self {
        Records { title, fields: Vec::new(), items: Vec::new(), lists: BTreeSet::new(), other: BTreeSet::new(), place: false }
    }
}

/// An open group: when it is asked, and whether it repeats (or is inside a repeated one that is
/// left out).
struct Group {
    relevant: String,
    repeats: bool,
    left: bool,
}

struct Reading {
    main: Records,
    repeats: Vec<Records>,
    /// The repeated group being read, by its place.
    inside: Option<usize>,
    groups: Vec<Group>,
    langs: (Option<String>, Option<String>),
    notes: Vec<String>,
}

impl Reading {
    fn now(&mut self) -> &mut Records {
        match self.inside.and_then(|i| self.repeats.get_mut(i)) {
            Some(r) => r,
            None => &mut self.main,
        }
    }

    fn note(&mut self, n: String) {
        if self.notes.len() < 100 && !self.notes.contains(&n) {
            self.notes.push(n);
        }
    }

    /// `rule` if it can be read; else none, and said.
    fn rule(&mut self, of: &str, rule: &str) -> String {
        if rule.is_empty() {
            return String::new();
        }
        match xpath::names(rule) {
            Ok(_) => rule.to_string(),
            Err(e) => {
                self.note(format!("{of}: a rule was left out ({e}): {rule}"));
                String::new()
            }
        }
    }

    /// When a question is asked: its own rule and its groups'.
    fn relevant(&self, own: String) -> String {
        let all: Vec<&str> = self.groups.iter().map(|g| g.relevant.as_str()).chain([own.as_str()]).filter(|r| !r.is_empty()).collect();
        match all[..] {
            [] => String::new(),
            [one] => one.to_string(),
            _ => all.iter().map(|r| format!("({r})")).collect::<Vec<_>>().join(" and "),
        }
    }
}

/// `name` made one a field may have, and not `taken`.
fn field_name(name: &str, taken: &[Field]) -> String {
    let base: String = name.chars().map(|c| if c.is_whitespace() || c == '/' { '_' } else { c }).take(60).collect();
    let base = if base.is_empty() { format!("q{}", taken.len() + 1) } else { base };
    let used = |n: &str| taken.iter().any(|f| f.name.eq_ignore_ascii_case(n));
    let mut out = base.clone();
    let mut n = 2;
    while used(&out) {
        out = format!("{base}_{n}");
        n += 1;
    }
    out
}

fn import(s: &mut Session, p: &Json) -> CmdResult {
    use base64::Engine;
    let data = ps(p, "data").ok_or("data is required")?;
    if data.len() / 4 * 3 > MAX_BYTES {
        return Err("the workbook is too large for a form".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.as_bytes()).map_err(|e| format!("data: {e}"))?;
    // The form as XML is set out as the workbook it was made from.
    let start = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let (survey, listed, settings) = if start.trim_ascii_start().starts_with(b"<") {
        let x = rustgis_data::xform::read(&String::from_utf8_lossy(start)).map_err(|e| e.to_string())?;
        (Sheet::of(x.survey), Sheet::of(x.choices), Sheet::of(x.settings))
    } else if bytes.starts_with(b"PK") || bytes.starts_with(&[0xD0, 0xCF]) {
        (Sheet::read(&bytes, "survey")?, Sheet::read(&bytes, "choices")?, Sheet::read(&bytes, "settings")?)
    } else {
        (None, None, None)
    };
    let mut survey = survey.filter(|s| s.at(&["type"]).is_some());
    // Answers given for the form they were asked with: one is told from them.
    let mut listed = listed;
    let told = survey.is_none();
    if told && let Some((asked, lists)) = super::answers::as_form(&bytes)? {
        (survey, listed) = (Sheet::of(asked), Sheet::of(lists));
    }
    let survey = survey.ok_or("this isn't a form: it has no 'survey' sheet with a 'type' column. In KoBoToolbox: Form, ⋮, Download XLS. For the answers: Share, Answers from KoBo")?;
    if survey.rows.len() > MAX_QUESTIONS {
        return Err(format!("the form has more than {MAX_QUESTIONS} questions"));
    }
    let setting = |k: &[&str]| settings.as_ref().and_then(|s| Some(s.cell(s.rows.first()?, k).to_string())).filter(|t| !t.is_empty());
    let file = ps(p, "fileName").map(|f| f.rsplit_once('.').map_or(f, |(stem, _)| stem).to_string());
    let title =
        setting(&["form_title", "title"]).or(file).or_else(|| setting(&["form_id", "id_string"])).unwrap_or_else(|| "Survey".into());
    let title: String = title.replace(['\n', '\r', '_'], " ").trim().chars().take(80).collect();
    let langs = languages(&survey, setting(&["default_language"]).as_deref());
    let choices = choices(listed, &langs);

    let mut r =
        Reading { main: Records::new(title.clone()), repeats: Vec::new(), inside: None, groups: Vec::new(), langs, notes: Vec::new() };
    // Each record's own number: what the repeated groups' are found by, and copies combined by.
    let taken: Vec<Field> = survey.rows.iter().map(|q| Field::new(survey.cell(q, &["name"]), FieldType::Text)).collect();
    let key = field_name("record_id", &taken);
    r.main.fields.push(Field::new(&key, FieldType::Text));
    r.main.items.push(
        json!({"Field": {"field": key, "label": "Record", "second": "លេខកំណត់ត្រា", "fill": "Number", "default": "R-001", "required": true}}),
    );
    for row in &survey.rows {
        question(&mut r, &survey, row, &key, &choices);
    }
    if !r.groups.is_empty() {
        r.note(format!("{} group(s) have no end", r.groups.len()));
    }
    if r.main.fields.len() < 2 && r.repeats.is_empty() {
        return Err("the form asks no question that can be filled in here".into());
    }
    if told {
        r.note("Made from the answers: when a question is asked, and what it allows, is not in them".into());
    }
    let mut made = make(s, r, &key, &choices)?;
    made["answers"] = json!(told);
    Ok(made)
}

/// The two languages shown: the form's own first (else English, else the first), and another,
/// Khmer before the rest.
fn languages(survey: &Sheet, own: Option<&str>) -> (Option<String>, Option<String>) {
    let all = survey.languages();
    let bare = survey.at(&["label"]).is_some();
    let like = |l: &str, w: &[&str]| w.iter().any(|w| l.to_lowercase().contains(w));
    let first = own
        .and_then(|o| all.iter().find(|l| l.eq_ignore_ascii_case(o) || l.to_lowercase().starts_with(&o.to_lowercase())))
        .or_else(|| if bare { None } else { all.iter().find(|l| like(l, &["english", "(en)"])).or(all.first()) })
        .cloned();
    let rest: Vec<&String> = all.iter().filter(|l| Some(*l) != first.as_ref()).collect();
    let second = rest.iter().find(|l| like(l, &["khmer", "ខ្មែរ", "(km)", "(kh)"])).or(rest.first()).map(|l| (*l).clone());
    (first, second)
}

fn labels(sheet: &Sheet, row: &[String], what: &str, langs: &(Option<String>, Option<String>)) -> (String, String) {
    let mut first = sheet.said(row, what, langs.0.as_deref());
    let mut second = langs.1.as_deref().map(|l| sheet.said(row, what, Some(l))).unwrap_or_default();
    if first.is_empty() {
        first = std::mem::take(&mut second);
    }
    if first.is_empty() && langs.0.is_some() {
        first = sheet.said(row, what, None);
    }
    if second == first {
        second.clear();
    }
    (first, second)
}

/// The lists of choices, each choice as the forms keep it.
fn choices(sheet: Option<Sheet>, langs: &(Option<String>, Option<String>)) -> BTreeMap<String, Vec<Json>> {
    let mut out: BTreeMap<String, Vec<Json>> = BTreeMap::new();
    let Some(sheet) = sheet else { return out };
    // The columns a choice_filter looks at.
    let more: Vec<(usize, &String)> = sheet
        .heads
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            let h = h.to_lowercase();
            !h.is_empty()
                && !h.starts_with('$')
                && !["list_name", "list name", "name", "value", "order"].contains(&h.as_str())
                && !["label", "media", "image", "audio", "video"].iter().any(|w| h.starts_with(w))
        })
        .collect();
    for row in &sheet.rows {
        let (list, name) = (sheet.cell(row, &["list_name", "list name"]), sheet.cell(row, &["name", "value"]));
        if list.is_empty() || name.is_empty() {
            continue;
        }
        let (label, second) = labels(&sheet, row, "label", langs);
        let mut c = json!({"name": name});
        if !label.is_empty() {
            c["label"] = json!(label);
        }
        if !second.is_empty() {
            c["second"] = json!(second);
        }
        let more: BTreeMap<&str, &str> =
            more.iter().filter_map(|(i, h)| Some((h.as_str(), row.get(*i)?.trim()))).filter(|(_, v)| !v.is_empty()).collect();
        if !more.is_empty() {
            c["more"] = json!(more);
        }
        out.entry(list.to_string()).or_default().push(c);
    }
    out
}

/// Takes in one row of the survey sheet.
fn question(r: &mut Reading, sheet: &Sheet, row: &[String], key: &str, choices: &BTreeMap<String, Vec<Json>>) {
    let kind = sheet.cell(row, &["type"]).split_whitespace().collect::<Vec<_>>().join(" ");
    if kind.is_empty() || kind.starts_with('#') || yes(sheet.cell(row, &["disabled"])) {
        return;
    }
    let (word, rest) = kind.split_once(' ').unwrap_or((kind.as_str(), ""));
    let word = word.to_lowercase().replace("select1", "select_one");
    let (word, rest) = match (word.as_str(), rest.split_once(' ').unwrap_or((rest, ""))) {
        // `end group`; `end` alone is the time a record was finished.
        ("begin" | "end", (what, _)) if !what.is_empty() => (format!("{word}_{}", what.to_lowercase()), ""),
        ("select", ("one", list)) => ("select_one".to_string(), list),
        ("select", ("multiple" | "all", list)) => ("select_multiple".to_string(), list),
        _ => (word.clone(), rest),
    };
    let name = sheet.cell(row, &["name", "$autoname"]).to_string();
    let (label, second) = labels(sheet, row, "label", &r.langs);
    let of = if label.is_empty() { name.clone() } else { label.chars().take(60).collect() };

    if word.starts_with("end_") {
        if let Some(g) = r.groups.pop()
            && g.repeats
        {
            r.inside = None;
        }
        return;
    }
    let left = r.groups.last().is_some_and(|g| g.left);
    if word.starts_with("begin_") {
        let own = r.rule(&of, sheet.cell(row, &["relevant", "relevance"]));
        match word.as_str() {
            "begin_repeat" if r.inside.is_some() || left => {
                r.note(format!("{of}: a repeated group inside another isn't filled in here"));
                r.groups.push(Group { relevant: String::new(), repeats: false, left: true });
            }
            "begin_repeat" => {
                let relevant = r.relevant(own);
                let title = if label.is_empty() { name.clone() } else { label.clone() };
                let shown = [title.as_str(), second.as_str()].join(" ").trim().to_string();
                r.main.items.push(json!({"Linked": {"title": shown, "source": {"name": "", "table": true}, "key": key, "parent": key,
                    "name": name, "relevant": relevant, "at": r.repeats.len()}}));
                let mut one = Records::new(format!("{} {}", r.main.title, title.lines().next().unwrap_or_default()).trim().to_string());
                one.fields.push(Field::new(key, FieldType::Text));
                r.repeats.push(one);
                r.inside = Some(r.repeats.len() - 1);
                r.groups.push(Group { relevant: String::new(), repeats: true, left: false });
            }
            _ => {
                if matches!(word.as_str(), "begin_kobomatrix" | "begin_score" | "begin_rank") {
                    r.note(format!("{of}: a {} is asked one question at a time", word.trim_start_matches("begin_")));
                }
                r.groups.push(Group { relevant: own, repeats: false, left });
                let shown = [label.as_str(), second.as_str()].join(" ").trim().to_string();
                if !shown.is_empty() && !left {
                    r.now().items.push(json!({"Section": shown}));
                }
            }
        }
        return;
    }
    if left {
        return;
    }
    let relevant = r.rule(&of, sheet.cell(row, &["relevant", "relevance"]));
    let relevant = r.relevant(relevant);
    if word == "note" {
        let text = [label.as_str(), second.as_str()].join("\n").trim().to_string();
        if !text.is_empty() {
            r.now().items.push(json!({"Told": {"text": text, "relevant": relevant}}));
        }
        return;
    }
    let list = rest.split_whitespace().next().unwrap_or_default().to_string();
    let appearance = sheet.cell(row, &["appearance"]).to_lowercase();
    let default = sheet.cell(row, &["default"]).to_string();
    let mut f = json!({"label": label, "second": second});
    let ty = match word.as_str() {
        "text" | "barcode" => {
            if appearance.contains("multiline") {
                f["fill"] = json!("LongText");
            }
            FieldType::Text
        }
        "integer" | "int" => FieldType::Integer,
        "decimal" => FieldType::Double,
        "range" => {
            if sheet.cell(row, &["parameters"]).contains('.') {
                FieldType::Double
            } else {
                FieldType::Integer
            }
        }
        "date" => FieldType::Date,
        "datetime" => FieldType::DateTime,
        "time" => {
            f["hint"] = json!("08:30");
            FieldType::Text
        }
        "acknowledge" | "trigger" => FieldType::Boolean,
        "select_one" | "select_multiple" | "rank" | "score__row" | "rank__level" => {
            if choices.contains_key(&list) {
                f["fill"] = json!(if matches!(word.as_str(), "select_multiple" | "rank") { "Multiple" } else { "Choices" });
                f["list"] = json!(list);
                r.now().lists.insert(list.clone());
            } else {
                r.note(format!("{of}: its list of choices '{list}' isn't in the form, so it is typed"));
            }
            FieldType::Text
        }
        "image" | "photo" => {
            f["fill"] = json!("Photo");
            FieldType::Text
        }
        "calculate" => {
            f["fill"] = json!("Calculated");
            FieldType::Text
        }
        "hidden" => {
            f["hidden"] = json!(true);
            FieldType::Text
        }
        "start" | "end" => {
            (f["hidden"], f["fill"], f["calc"]) =
                (json!(true), json!("Calculated"), json!(if word == "start" { "once(now())" } else { "now()" }));
            FieldType::DateTime
        }
        "today" => {
            (f["hidden"], f["fill"], f["calc"]) = (json!(true), json!("Calculated"), json!("once(today())"));
            FieldType::Date
        }
        "username" => {
            (f["hidden"], f["default"]) = (json!(true), json!("username"));
            FieldType::Text
        }
        "geopoint" if r.inside.is_none() && !r.main.place => {
            r.main.place = true;
            let shown = [label, second].join(" ").trim().to_string();
            r.main.items.push(json!({"Place": shown, "gps": name}));
            return;
        }
        "geopoint" => {
            f["fill"] = json!("Position");
            FieldType::Text
        }
        "deviceid" | "phonenumber" | "email" | "simserial" | "subscriberid" | "audit" | "start-geopoint" | "background-audio" => return,
        other => {
            r.note(format!("{of}: a question of type '{other}' isn't filled in here"));
            return;
        }
    };
    let made = field_name(&name, &r.now().fields);
    if made != name && !name.is_empty() {
        r.note(format!("{of}: kept in the field {made}"));
    }
    if !name.is_empty() && f["fill"] == "Calculated" && label.is_empty() {
        f["hidden"] = json!(true);
    }
    f["field"] = json!(made);
    f["relevant"] = json!(relevant);
    f["required"] = json!(yes(sheet.cell(row, &["required"])));
    let hint = labels(sheet, row, "hint", &r.langs).0;
    if !hint.is_empty() {
        f["hint"] = json!(hint);
    }
    let constraint = r.rule(&of, sheet.cell(row, &["constraint"]));
    if !constraint.is_empty() {
        f["constraint"] = json!(constraint);
        f["message"] = json!(labels(sheet, row, "constraint_message", &r.langs).0);
    }
    let filter = r.rule(&of, sheet.cell(row, &["choice_filter"]));
    if !filter.is_empty() {
        f["filter"] = json!(filter);
    }
    if f["calc"].is_null() {
        let calc = r.rule(&of, sheet.cell(row, &["calculation"]));
        if !calc.is_empty() {
            f["calc"] = json!(calc);
        }
    }
    if !default.is_empty() {
        f["default"] = json!(default);
    }
    let made_name = made.clone();
    let one = r.now();
    one.fields.push(Field {
        name: made,
        ty,
        alias: (!label.is_empty()).then(|| label.lines().next().unwrap_or_default().chars().take(120).collect()),
    });
    let (field, asked) = (made_name, f["relevant"].as_str().unwrap_or_default().to_string());
    one.items.push(json!({"Field": f}));
    // `or_other`: the last choice, and what it is.
    if rest.split_whitespace().any(|w| w == "or_other") && one.lists.contains(&list) {
        one.other.insert(list);
        let name = field_name(&format!("{field}_other"), &one.fields);
        let picked = format!("selected(${{{field}}}, 'other')");
        let relevant = if asked.is_empty() { picked } else { format!("({asked}) and {picked}") };
        one.fields.push(Field::new(&name, FieldType::Text));
        one.items.push(json!({"Field": {"field": name, "label": "Specify other", "second": "សូមបញ្ជាក់", "relevant": relevant}}));
    }
}

/// A name no layer or table has yet.
fn free_name(s: &Session, name: &str) -> String {
    let used = |n: &str| s.map().layer_by_name(n).is_some() || s.project.tables.iter().any(|t| t.name.eq_ignore_ascii_case(n));
    let mut out = name.to_string();
    let mut n = 2;
    while used(&out) {
        out = format!("{name} ({n})");
        n += 1;
    }
    out
}

/// The layer, the tables and the forms.
fn make(s: &mut Session, r: Reading, key: &str, choices: &BTreeMap<String, Vec<Json>>) -> CmdResult {
    let Reading { main, repeats, notes, .. } = r;
    let lists = |of: &BTreeSet<String>, other: &BTreeSet<String>| -> Json {
        let all = of.iter().filter_map(|l| {
            let mut list = choices.get(l)?.clone();
            if other.contains(l) && !list.iter().any(|c| c["name"] == "other") {
                list.push(json!({"name": "other", "label": "Other", "second": "ផ្សេងៗ"}));
            }
            Some((l.clone(), json!(list)))
        });
        all.collect::<serde_json::Map<_, _>>().into()
    };
    let mut names = Vec::new();
    let mut forms = Vec::new();
    for one in &repeats {
        let name = free_name(s, &one.title.chars().take(90).collect::<String>());
        s.project.add_table(Dataset::new(name.clone(), GeometryType::None, one.fields.clone()));
        forms.push(json!({"name": name, "source": {"name": name, "table": true}, "items": one.items, "two": true, "lists": lists(&one.lists, &one.other), "imported": true}));
        names.push(name);
    }
    let name = free_name(s, &main.title);
    let kind = if main.place { GeometryType::Point } else { GeometryType::None };
    let ds = Dataset::new(name.clone(), kind, main.fields.clone());
    let id = if main.place { super::layer::add_dataset(s, ds) } else { s.project.add_table(ds) };
    // The name it was given: a map shows `Health_Facilities` as `Health Facilities`.
    let name = if main.place { s.map().layer(id).map(|l| l.name.clone()) } else { None }.unwrap_or(name);
    let mut items = main.items;
    let (mut place, mut gps) = (String::new(), String::new());
    items.retain(|i| match i.get("Place").and_then(Json::as_str) {
        Some(p) => {
            place = p.to_string();
            gps = i["gps"].as_str().unwrap_or_default().to_string();
            false
        }
        None => true,
    });
    for i in &mut items {
        let Some(l) = i.get_mut("Linked").and_then(Json::as_object_mut) else { continue };
        let at = l.remove("at").and_then(|a| a.as_u64()).and_then(|a| usize::try_from(a).ok());
        if let Some(n) = at.and_then(|a| names.get(a)) {
            l.insert("source".into(), json!({"name": n, "table": true}));
        }
    }
    let count = main.fields.len() - 1 + repeats.iter().map(|r| r.fields.len() - 1).sum::<usize>();
    forms.insert(
        0,
        json!({"name": name, "source": {"name": name, "table": !main.place}, "items": items, "two": true, "lists": lists(&main.lists, &main.other), "place": place, "gps": gps, "imported": true}),
    );
    Ok(json!({"name": name, "layer": main.place, "tables": names, "key": key, "questions": count, "forms": forms, "notes": notes}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn given(sheets: &[(&str, &[&[&str]])]) -> Json {
        use base64::Engine;
        json!({"data": base64::engine::general_purpose::STANDARD.encode(rustgis_data::sheets::xlsx(sheets)), "fileName": "form.xlsx"})
    }

    #[test]
    fn a_kobo_form_is_made_ready() {
        let survey: &[&[&str]] = &[
            &[
                "type",
                "name",
                "label::English (en)",
                "label::ខ្មែរ (km)",
                "required",
                "relevant",
                "constraint",
                "constraint_message::English (en)",
                "choice_filter",
                "calculation",
            ],
            &["start", "start", "", "", "", "", "", "", "", ""],
            &["end", "end", "", "", "", "", "", "", "", ""],
            &["begin_group", "g1", "Place", "ទីកន្លែង", "", "", "", "", "", ""],
            &["select_one prov", "province", "**Province**", "ខេត្ត", "true", "", "", "", "", ""],
            &["select_one dist", "district", "District", "ស្រុក", "", "${province} != ''", "", "", "prov=${province}", ""],
            &["geopoint", "gps", "GPS", "", "", "", "", "", "", ""],
            &["end_group", "", "", "", "", "", "", "", "", ""],
            &["begin_group", "g2", "Farm", "", "", "${district} = '0101'", "", "", "", ""],
            &["integer", "age", "Age", "អាយុ", "yes", "", ". &gt;= 15", "Adults only", "", ""],
            &["select_multiple crop", "crops", "Crops", "", "", "${age} &gt; 20", "", "", "", ""],
            &["end_group", "", "", "", "", "", "", "", "", ""],
            &["begin_repeat", "member", "Members", "", "", "", "", "", "", ""],
            &["text", "name", "Name", "", "", "", "", "", "", ""],
            &["begin_repeat", "tooth", "Teeth", "", "", "", "", "", "", ""],
            &["text", "tooth_name", "Tooth", "", "", "", "", "", "", ""],
            &["end_repeat", "", "", "", "", "", "", "", "", ""],
            &["integer", "m_age", "Age", "", "", "", "", "", "", ""],
            &["end_repeat", "", "", "", "", "", "", "", "", ""],
            &["calculate", "total", "", "", "", "", "", "", "", "sum(${m_age})"],
            &["calculate", "odd", "", "", "", "", "", "", "", "pulldata('a','b','c','d')"],
            &["audio", "voice", "Voice", "", "", "", "", "", "", ""],
            &["note", "bye", "Thank you", "អរគុណ", "", "", "", "", "", ""],
        ];
        let choices: &[&[&str]] = &[
            &["list_name", "name", "label::English (en)", "label::ខ្មែរ (km)", "prov"],
            &["prov", "p01", "Banteay Meanchey", "បន្ទាយមានជ័យ", ""],
            &["dist", "d0102", "Mongkol Borei", "", "p01"],
            &["crop", "rice", "Rice", "ស្រូវ", ""],
        ];
        let settings: &[&[&str]] = &[&["form_title", "default_language"], &["Farm Survey", "English (en)"]];
        let mut s = Session::new(Project::default());
        let r = s.run("form.import", &given(&[("survey", survey), ("choices", choices), ("settings", settings)])).unwrap();
        assert_eq!((&r["name"], &r["layer"], &r["tables"]), (&json!("Farm Survey"), &json!(true), &json!(["Farm Survey Members"])));
        let l = s.map().layer_by_name("Farm Survey").unwrap();
        assert_eq!(l.geometry_type(), GeometryType::Point);
        let names: Vec<_> = l.dataset.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["record_id", "start", "end", "province", "district", "age", "crops", "total", "odd"]);
        assert_eq!(s.project.tables[0].dataset.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["record_id", "name", "m_age"]);
        let form = &r["forms"][0];
        let field = |n: &str| form["items"].as_array().unwrap().iter().map(|i| &i["Field"]).find(|f| f["field"] == n).unwrap().clone();
        let p = field("province");
        assert_eq!(
            (&p["label"], &p["second"], &p["list"], &p["required"]),
            (&json!("Province"), &json!("ខេត្ត"), &json!("prov"), &json!(true))
        );
        assert_eq!(field("district")["filter"], "prov=${province}");
        // A group's rule is its questions' too.
        let age = field("age");
        assert_eq!(
            (&age["relevant"], &age["constraint"], &age["message"]),
            (&json!("${district} = '0101'"), &json!(". >= 15"), &json!("Adults only"))
        );
        assert_eq!(field("crops")["relevant"], "(${district} = '0101') and (${age} > 20)");
        assert_eq!((&field("total")["hidden"], &field("total")["calc"]), (&json!(true), &json!("sum(${m_age})")));
        assert_eq!(form["lists"]["dist"][0]["more"], json!({"prov": "p01"}));
        assert_eq!(form["place"], "GPS");
        let linked = form["items"].as_array().unwrap().iter().find_map(|i| i.get("Linked")).unwrap();
        assert_eq!(
            (&linked["source"]["name"], &linked["name"], &linked["key"]),
            (&json!("Farm Survey Members"), &json!("member"), &json!("record_id"))
        );
        // What can't be asked is said.
        let notes = r["notes"].to_string();
        for part in ["pulldata", "audio", "Teeth"] {
            assert!(notes.contains(part), "{part}: {notes}");
        }
        // Undone in one step; imported twice, each keeps names of its own.
        s.run("edit.undo", &json!({})).unwrap();
        assert!(s.map().layer_by_name("Farm Survey").is_none() && s.project.tables.is_empty());
    }

    #[test]
    fn a_form_with_no_place_is_a_table_and_another_workbook_is_refused() {
        let mut s = Session::new(Project::default());
        let survey: &[&[&str]] = &[&["type", "name", "label"], &["text", "q", "Why?"], &["select_one gone", "x", "Which?"]];
        for name in ["form", "form (2)"] {
            let r = s.run("form.import", &given(&[("survey", survey)])).unwrap();
            assert_eq!((&r["name"], &r["layer"]), (&json!(name), &json!(false)));
            assert!(r["notes"][0].as_str().unwrap().contains("gone"));
        }
        let data: &[&[&str]] = &[&["a", "b"], &["1", "2"]];
        assert!(s.run("form.import", &given(&[("Sheet1", data)])).unwrap_err().contains("survey"));
        assert!(s.run("form.import", &json!({"data": "AAAA"})).is_err());
    }

    /// As KoBoToolbox saves a form of one language: the settings sheet is there, empty.
    #[test]
    fn an_empty_settings_sheet_is_no_settings() {
        let mut s = Session::new(Project::default());
        let survey: &[&[&str]] = &[&["type", "name", "label"], &["geopoint", "Q1_GPS", "ទីតាំង"], &["text", "q", "ឈ្មោះ"]];
        let r = s
            .run("form.import", &given(&[("survey", survey), ("choices", &[&["list_name", "name", "label"]]), ("settings", &[])]))
            .unwrap();
        assert_eq!((&r["name"], &r["layer"], &r["forms"][0]["gps"]), (&json!("form"), &json!(true), &json!("Q1_GPS")));
        // The form names the layer as the map does, whatever its file is called.
        for file in ["Health_Facilities_Mapping.xlsx", "hf__2023-05.v2_final.xlsx", "Health_Facilities_Mapping.xlsx", "ទម្រង់_១.xlsx"]
        {
            let mut p = given(&[("survey", survey), ("settings", &[])]);
            p["fileName"] = json!(file);
            let r = s.run("form.import", &p).unwrap();
            assert!(s.map().layer_by_name(r["forms"][0]["source"]["name"].as_str().unwrap()).is_some(), "{file}");
            assert_eq!(r["name"], r["forms"][0]["name"]);
        }
    }

    #[test]
    fn a_form_as_xml_is_read() {
        use base64::Engine;
        let xml = r#"<h:html xmlns="http://www.w3.org/2002/xforms" xmlns:h="http://www.w3.org/1999/xhtml"><h:head><h:title>Health Facilities</h:title><model>
            <instance><a id="a"><kind/><public/></a></instance>
            <instance id="k"><root><item><name>public</name><label>សាធារណៈ</label></item><item><name>private</name><label>ឯកជន</label></item></root></instance>
            <bind nodeset="/a/kind" type="string" required="false()"/><bind nodeset="/a/public" type="string" relevant=" /a/kind  = 'public'"/></model></h:head>
            <h:body><select1 ref="/a/kind"><label>ប្រភេទ</label><itemset nodeset="instance('k')/root/item"><value ref="name"/><label ref="label"/></itemset></select1>
            <input ref="/a/public"><label>ឈ្មោះ</label></input></h:body></h:html>"#;
        let mut s = Session::new(Project::default());
        let r = s.run("form.import", &json!({"data": base64::engine::general_purpose::STANDARD.encode(xml), "fileName": "x.xml"})).unwrap();
        let f = &r["forms"][0];
        assert_eq!((&r["name"], &r["questions"], &r["notes"]), (&json!("Health Facilities"), &json!(2), &json!([])));
        assert_eq!((&f["items"][1]["Field"]["label"], &f["items"][1]["Field"]["list"]), (&json!("ប្រភេទ"), &json!("k")));
        assert_eq!(f["items"][2]["Field"]["relevant"], "${kind} = 'public'");
        assert_eq!(f["lists"]["k"][1], json!({"name": "private", "label": "ឯកជន"}));
    }

    #[test]
    fn or_other_asks_what_it_is() {
        let mut s = Session::new(Project::default());
        let survey: &[&[&str]] = &[
            &["type", "name", "label", "relevant"],
            &["select_multiple roof or_other", "q", "Roof?", "${x} = 1"],
            &["integer", "x", "X", ""],
        ];
        let r = s
            .run("form.import", &given(&[("survey", survey), ("choices", &[&["list_name", "name", "label"], &["roof", "1", "Tin"]])]))
            .unwrap();
        let f = &r["forms"][0];
        assert_eq!(f["lists"]["roof"][1]["name"], "other");
        assert_eq!(
            (&f["items"][2]["Field"]["field"], &f["items"][2]["Field"]["relevant"]),
            (&json!("q_other"), &json!("(${x} = 1) and selected(${q}, 'other')"))
        );
        assert_eq!(r["answers"], false);
    }

    #[test]
    fn labels_lose_their_marks() {
        assert_eq!(plain("**How old** is <span style=\"color:red\">she</span>, < 5?"), "How old is she, < 5?");
        assert_eq!(language("Label :: Khmer", "label").as_deref(), Some("Khmer"));
        assert_eq!((language("label", "label").as_deref(), language("labels", "label")), (Some(""), None));
    }
}
