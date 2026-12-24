//! The Form document tab ([`crate::doctabs::Doc::Form`]): forms for a layer's or table's records,
//! as Microsoft Access has them. **Design** lays out the fields, sections, notes and linked
//! records; **Fill In** goes through the records one at a time, with search, New and Delete. A
//! household's members, a parcel's plots or a village's wells are filled in under their record.
//! The forms are kept with the project; the records are the layer's, saved by `form.save`.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{RichText, Ui, vec2};
use rustgis_engine::cmd::forms::{next_like, next_number};
use rustgis_engine::data::{Dataset, FieldType, Value as Cell};
use rustgis_engine::map::design::DomainKind;
use rustgis_engine::xpath;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::theme::Tokens;
use crate::{RustGisApp, Slot};

/// The project's setting key for the forms.
pub(crate) const KEY: &str = "forms";
/// The most records a list of linked ones shows.
const MAX_LINKED: usize = 200;
/// A list longer than this has a search, and this many of it are shown at once.
const LONG_LIST: usize = 12;
const MOST_LISTED: usize = 300;

/// How a field is filled in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fill {
    /// As its type asks: text, a number, a date, yes or no, or its layer's list of values.
    #[default]
    Auto,
    LongText,
    /// One of a list.
    Choices,
    Photo,
    /// The next number after the greatest, for a new record.
    Number,
    /// Several of a list.
    Multiple,
    /// Worked out from the other answers.
    Calculated,
    /// A second place: its latitude and longitude, as text.
    Position,
}

impl Fill {
    const ALL: [Fill; 8] =
        [Fill::Auto, Fill::LongText, Fill::Choices, Fill::Multiple, Fill::Photo, Fill::Number, Fill::Calculated, Fill::Position];

    fn label(self) -> &'static str {
        match self {
            Fill::Auto => "By its type",
            Fill::LongText => "Long text",
            Fill::Choices => "Choices",
            Fill::Photo => "Photo",
            Fill::Number => "Next number",
            Fill::Multiple => "Several choices",
            Fill::Calculated => "Calculated",
            Fill::Position => "GPS position",
        }
    }
}

/// A field on a form.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FieldItem {
    pub field: String,
    /// Its label; empty, the field's name. The second is a line under it (another language).
    pub label: String,
    pub second: String,
    pub fill: Fill,
    pub choices: Vec<String>,
    pub required: bool,
    pub hint: String,
    /// Shown only when this field holds this value.
    pub when: String,
    pub is: String,
    /// The form's list its choices are in ([`Form::lists`]); empty, `choices`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub list: String,
    /// The rules below are XLSForm expressions ([`xpath`]). When it is asked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub relevant: String,
    /// What an answer may be, and what is said of another.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub constraint: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// Which of the list's choices are offered.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filter: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub calc: String,
    /// What a new record starts with.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub default: String,
    /// Kept, not shown.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// A choice of a list: what is kept, what is shown, and what a filter looks at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub second: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub more: BTreeMap<String, String>,
}

impl Choice {
    fn shown(&self) -> String {
        match (self.label.is_empty(), self.second.is_empty()) {
            (true, _) => self.name.clone(),
            (false, true) => self.label.clone(),
            (false, false) => format!("{} {}", self.label, self.second),
        }
    }
}

/// Records of another layer or table that belong to this one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Linked {
    pub title: String,
    pub source: Source,
    /// Their field that holds this record's `parent` field.
    pub key: String,
    pub parent: String,
    /// What the form's rules call them, and when they are asked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub relevant: String,
}

/// What a form holds, top to bottom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    Section(String),
    Note(String),
    Field(FieldItem),
    Linked(Linked),
    /// A note shown when its rule says, with answers in it (`${name}`).
    Told {
        text: String,
        relevant: String,
    },
}

/// A layer of the map in view, or a table of the project, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub name: String,
    pub table: bool,
}

impl Source {
    /// It as a command's parameters name it.
    pub(crate) fn params(&self) -> Value {
        if self.table { json!({"table": self.name}) } else { json!({"layer": self.name}) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    pub name: String,
    pub source: Source,
    pub items: Vec<Item>,
    /// Two fields side by side where there is room.
    pub two: bool,
    /// The lists its fields choose from, by name.
    #[serde(skip_serializing_if = "none_in")]
    pub lists: Arc<BTreeMap<String, Vec<Choice>>>,
    /// What the place on the map is called.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// The question that asks for it in the form it came from: KoBo's answers name it so.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub gps: String,
    /// Made from an XLSForm: its own rules say what a new record starts with.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
}

fn none_in(l: &Arc<BTreeMap<String, Vec<Choice>>>) -> bool {
    l.is_empty()
}

/// A record being filled in: its values as typed, by field.
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    /// The record's id; none, a new one.
    id: Option<u64>,
    values: BTreeMap<String, String>,
    was: BTreeMap<String, String>,
    /// A place given (longitude, latitude), to be saved.
    place: Option<(f64, f64)>,
    error: Option<String>,
    /// The field the error is about.
    wrong: String,
}

impl Draft {
    fn changed(&self) -> bool {
        self.values != self.was || self.place.is_some()
    }
}

/// A linked record being filled in: its place among the form's items, and its values.
struct Under {
    item: usize,
    draft: Draft,
}

/// The records found: for which form, project change and search.
type Found = ((usize, u64, u64, String), Vec<usize>);

#[derive(Default)]
pub struct State {
    pub forms: Vec<Form>,
    active: usize,
    design: bool,
    /// The records summed up and checked, in the form's place.
    pub(crate) summary: bool,
    /// They are cleaned, in the form's place.
    pub(crate) clean: bool,
    pub(crate) cleaning: crate::surveyclean::State,
    pub(crate) summed: crate::surveysummary::State,
    /// What importing a form or its answers left out.
    pub(crate) notes: Vec<String>,
    /// Why a form or its answers couldn't be read: said over the form until closed.
    pub(crate) failed: String,
    /// The item being set up.
    item: Option<usize>,
    draft: Option<Draft>,
    under: Option<Under>,
    search: String,
    found: Option<Found>,
    /// The one feature selected on the map when last looked: another one selected is shown.
    picked: Option<usize>,
    /// The record is shown from its top: one just begun.
    top: bool,
    /// The form is up in the phone's sheet, in place of the labs.
    pub on_phone: bool,
    /// Delete was asked for: a second click does it.
    deleting: bool,
    removing: bool,
    /// The field that stopped a save is to be scrolled to.
    to_wrong: bool,
    /// Undo Changes was clicked on a new record: a second click lets it go.
    undoing: bool,
    /// A photo on its way: whether for the linked record, and its field.
    photo: Option<(bool, String, Slot<Result<String, String>>)>,
    pictures: BTreeMap<u64, Result<egui::TextureHandle, String>>,
    /// An item dragged to its place in the design.
    dragged: Option<usize>,
    new_field: (String, usize),
}

pub(crate) fn data<'a>(app: &'a RustGisApp, s: &Source) -> Option<&'a Dataset> {
    if s.table {
        app.session.project.tables.iter().find(|t| t.name.eq_ignore_ascii_case(&s.name)).map(|t| &t.dataset)
    } else {
        app.session.map().layer_by_name(&s.name).filter(|l| !l.is_raster()).map(|l| &l.dataset)
    }
}

/// A cell as a box holds it: a blank for none.
pub(crate) fn text_of(v: &Cell) -> String {
    match v {
        Cell::Null => String::new(),
        // As many digits as it has: a cell's text is rounded.
        Cell::Float(f) => f.to_string(),
        Cell::Bool(b) => b.to_string(),
        v => v.to_string(),
    }
}

pub(crate) fn type_of(ds: &Dataset, field: &str) -> Option<FieldType> {
    ds.field_index(field).and_then(|i| ds.fields.get(i)).map(|f| f.ty)
}

/// A form for all of `source`'s fields, each filled in as its name and type suggest.
fn form_for(app: &RustGisApp, source: Source) -> Option<Form> {
    let ds = data(app, &source)?;
    let items = ds
        .fields
        .iter()
        .map(|f| {
            let n = f.name.to_lowercase();
            let fill = match f.ty {
                FieldType::Text if ["photo", "picture", "image"].iter().any(|k| n.contains(k)) => Fill::Photo,
                FieldType::Text if ["note", "remark", "comment", "descript"].iter().any(|k| n.contains(k)) => Fill::LongText,
                _ => Fill::Auto,
            };
            let label = f.alias.clone().unwrap_or_default();
            Item::Field(FieldItem { field: f.name.clone(), label, fill, ..FieldItem::default() })
        })
        .collect();
    Some(Form { name: source.name.clone(), source, items, two: true, ..Form::default() })
}

/// The household survey: its layer and table, and a form for each.
fn sample(app: &mut RustGisApp) -> Result<(), String> {
    let made = app.run("form.sample", json!({}))?;
    let name = |k: &str| made[k].as_str().unwrap_or_default().to_string();
    let homes = Source { name: name("layer"), table: false };
    let people = Source { name: name("table"), table: true };
    let field = |field: &str, label: &str, second: &str| FieldItem {
        field: field.into(),
        label: label.into(),
        second: second.into(),
        ..FieldItem::default()
    };
    let choices = |f: FieldItem, list: &[&str]| {
        Item::Field(FieldItem { fill: Fill::Choices, choices: list.iter().map(|c| c.to_string()).collect(), ..f })
    };
    let survey = Form {
        name: homes.name.clone(),
        source: homes,
        two: true,
        items: vec![
            Item::Section("Household គ្រួសារ".into()),
            Item::Field(FieldItem {
                fill: Fill::Number, required: true, ..field("hh_id", "Household ID", "លេខសម្គាល់គ្រួសារ")
            }),
            Item::Field(field("visit_date", "Date of visit", "ថ្ងៃចុះសម្ភាស")),
            Item::Field(FieldItem { required: true, ..field("head_name", "Head of household", "មេគ្រួសារ") }),
            choices(field("sex", "Sex", "ភេទ"), &["Female", "Male"]),
            Item::Field(field("village", "Village", "ភូមិ")),
            Item::Field(field("commune", "Commune", "ឃុំ/សង្កាត់")),
            Item::Section("Living conditions លក្ខខណ្ឌរស់នៅ".into()),
            choices(field("water", "Main water source", "ប្រភពទឹកចម្បង"), &["Piped", "Well", "Rain water", "Pond or river", "Bought"]),
            Item::Field(field("toilet", "Has a toilet", "មានបង្គន់")),
            Item::Field(field("land_ha", "Farm land (ha)", "ដីកសិកម្ម (ហិកតា)")),
            Item::Field(FieldItem { fill: Fill::Photo, ..field("photo", "Photo", "រូបថត") }),
            Item::Field(FieldItem { fill: Fill::LongText, ..field("notes", "Notes", "កំណត់ចំណាំ") }),
            Item::Linked(Linked {
                title: "Members សមាជិក".into(),
                source: people.clone(),
                key: "hh_id".into(),
                parent: "hh_id".into(),
                ..Linked::default()
            }),
        ],
        ..Form::default()
    };
    let member = Form {
        name: people.name.clone(),
        source: people,
        two: true,
        items: vec![
            Item::Field(FieldItem { required: true, ..field("name", "Name", "ឈ្មោះ") }),
            choices(field("sex", "Sex", "ភេទ"), &["Female", "Male"]),
            Item::Field(field("age", "Age", "អាយុ")),
            choices(
                field("relation", "Relation to the head", "ត្រូវជាអ្វីនឹងមេគ្រួសារ"),
                &["Head", "Spouse", "Child", "Parent", "Grandchild", "Other"],
            ),
            Item::Field(field("at_school", "Goes to school", "កំពុងរៀន")),
        ],
        ..Form::default()
    };
    let st = &mut app.ui.forms;
    st.forms.push(survey);
    let at = st.forms.len() - 1;
    st.forms.push(member);
    show_form(app, at);
    Ok(())
}

#[cfg(test)]
pub(crate) fn sample_for_tests(app: &mut RustGisApp) {
    sample(app).unwrap();
}

/// The first record, `v` typed in its `field`.
#[cfg(test)]
pub(crate) fn type_for_tests(app: &mut RustGisApp, field: &str, v: &str) {
    let form = app.ui.forms.forms[0].clone();
    go(app, &form, 0);
    set_value(app.ui.forms.draft.as_mut().unwrap(), field, v.into());
}

/// Shows form `i`, at its first record.
fn show_form(app: &mut RustGisApp, i: usize) {
    let st = &mut app.ui.forms;
    st.active = i;
    st.item = None;
    st.draft = None;
    st.under = None;
    st.deleting = false;
    st.removing = false;
    st.picked = None;
    st.search.clear();
    st.found = None;
    st.notes.clear();
    st.failed.clear();
    st.cleaning = Default::default();
}

/// Shows the form of `source`, if there is one, its records to be cleaned.
pub(crate) fn open_clean(app: &mut RustGisApp, source: &Source) {
    let Some(at) = app.ui.forms.forms.iter().position(|f| f.source == *source) else { return };
    if !settled(app) {
        return;
    }
    if at != app.ui.forms.active {
        show_form(app, at);
    }
    app.ui.forms.open_clean();
}

/// The rows the search finds, in the layer's order: those with a value holding its text.
fn rows(app: &mut RustGisApp, form: &Form) -> Vec<usize> {
    let st = &app.ui.forms;
    let key = (st.active, app.session.opened, app.session.revision, st.search.trim().to_lowercase());
    if let Some((k, r)) = &st.found
        && *k == key
    {
        return r.clone();
    }
    let found: Vec<usize> = data(app, &form.source).map_or_else(Vec::new, |ds| {
        let hit = |v: &Cell| {
            let t = v.to_string();
            t.len() < 5_000 && t.to_lowercase().contains(&key.3)
        };
        ds.features.rows().enumerate().filter(|(_, r)| key.3.is_empty() || r.values().any(hit)).map(|(i, _)| i).collect()
    });
    app.ui.forms.found = Some((key, found.clone()));
    found
}

/// The draft of row `row`: every field of the layer, as text.
pub(crate) fn draft_of(ds: &Dataset, row: usize) -> Option<Draft> {
    let r = ds.features.row(row)?;
    let was: BTreeMap<String, String> = ds.fields.iter().zip(r.values()).map(|(f, v)| (f.name.clone(), text_of(v))).collect();
    Some(Draft { id: Some(r.id()), values: was.clone(), was, ..Draft::default() })
}

pub(crate) fn row_of(ds: &Dataset, id: u64) -> Option<usize> {
    ds.features.rows().position(|r| r.id() == id)
}

/// A new record's draft: the next numbers, today's date in the first date field.
fn blank(app: &RustGisApp, form: &Form, under: bool) -> Draft {
    let mut d = Draft::default();
    if let Some(ds) = data(app, &form.source) {
        d.values = ds.fields.iter().map(|f| (f.name.clone(), String::new())).collect();
        let mut dated = form.imported;
        for i in &form.items {
            let Item::Field(f) = i else { continue };
            let ty = type_of(ds, &f.field);
            let start = if f.fill == Fill::Number {
                if f.default.is_empty() { next_number(ds, &f.field) } else { next_like(ds, &f.field, &f.default) }
            } else if f.default == "username" {
                rustgis_engine::cmd::combine::memory(&app.session.project).who
            } else if f.default.contains('(') || f.default.contains("${") {
                Asked::new(app, form, &d, under).eval(&f.default).map_or_else(|_| f.default.clone(), |v| v.text())
            } else if !f.default.is_empty() {
                if ty == Some(FieldType::Boolean) {
                    (f.default.eq_ignore_ascii_case("ok") || f.default == "true").to_string()
                } else {
                    f.default.clone()
                }
            } else if ty == Some(FieldType::Date) && !dated && f.fill == Fill::Auto {
                dated = true;
                crate::document::today()
            } else {
                continue;
            };
            set_value(&mut d, &f.field, start);
        }
        work_out(app, form, &mut d, under, true);
    }
    d.was = d.values.clone();
    d
}

/// A record's answers, as its form's rules ask for them.
pub(crate) struct Asked<'a> {
    app: &'a RustGisApp,
    form: &'a Form,
    d: &'a Draft,
    /// The record this one is linked under.
    over: Option<&'a Draft>,
    /// The answer being checked, and the choice being looked at.
    dot: &'a str,
    choice: Option<&'a Choice>,
}

impl<'a> Asked<'a> {
    /// `d`'s answers; `under`, with those of the record being filled in, which it is linked to.
    pub(crate) fn new(app: &'a RustGisApp, form: &'a Form, d: &'a Draft, under: bool) -> Self {
        Asked { app, form, d, over: if under { app.ui.forms.draft.as_ref() } else { None }, dot: "", choice: None }
    }

    fn eval(&self, rule: &str) -> Result<xpath::Val, String> {
        xpath::eval(rule, self)
    }

    /// Whether what `rule` is of is asked: a rule that can't be told hides nothing.
    pub(crate) fn asks(&self, rule: &str) -> bool {
        rule.is_empty() || self.eval(rule).map_or(true, |v| v.truth())
    }

    /// Whether a field is shown.
    pub(crate) fn field(&self, f: &FieldItem) -> bool {
        (f.when.is_empty() || value(self.d, &f.when).trim().eq_ignore_ascii_case(f.is.trim())) && self.asks(&f.relevant)
    }

    /// Whether `answer` is one `f` allows.
    pub(crate) fn allows(&self, f: &FieldItem, answer: &str) -> bool {
        let of = Asked { dot: answer, ..*self };
        answer.trim().is_empty() || of.asks(&f.constraint)
    }

    /// What of `answer` isn't among the choices offered for `f`; none where it has no list.
    pub(crate) fn not_offered(&self, f: &FieldItem, answer: &str) -> Option<String> {
        if answer.trim().is_empty() || !matches!(f.fill, Fill::Choices | Fill::Multiple) {
            return None;
        }
        let list = self.form.lists.get(&f.list).filter(|_| !f.list.is_empty());
        let has = |v: &str| match list {
            Some(l) => l.iter().any(|c| c.name == v && Asked { choice: Some(c), ..*self }.asks(&f.filter)),
            None => f.choices.is_empty() || f.choices.iter().any(|c| c == v),
        };
        if f.fill == Fill::Choices {
            return (!has(answer)).then(|| answer.to_string());
        }
        let each: Vec<&str> =
            if answer.contains(';') || list.is_none() { answer.split(';').collect() } else { answer.split_whitespace().collect() };
        each.into_iter().map(str::trim).find(|v| !v.is_empty() && !has(v)).map(str::to_string)
    }

    /// `text` with the answers it names in their places.
    fn told(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once("${") {
            out.push_str(before);
            let Some((name, after)) = after.split_once('}') else {
                rest = after;
                break;
            };
            let v = xpath::Answers::get(self, name.trim()).and_then(|v| v.into_iter().next()).unwrap_or_default();
            let of = self.form.items.iter().find_map(|i| match i {
                Item::Field(f) if f.field.eq_ignore_ascii_case(name.trim()) => Some(f),
                _ => None,
            });
            let v = of.map_or_else(|| v.clone(), |f| shown_value(self.form, f, &v));
            out.push_str(if v.trim().is_empty() { "…" } else { &v });
            rest = after;
        }
        out.push_str(rest);
        out
    }

    /// The choices offered for `f`, as (value, name).
    pub(crate) fn choices(&self, f: &FieldItem) -> Vec<(String, String)> {
        let list = self.form.lists.get(&f.list).map(Vec::as_slice).unwrap_or_default();
        list.iter().filter(|c| Asked { choice: Some(c), ..*self }.asks(&f.filter)).map(|c| (c.name.clone(), c.shown())).collect()
    }
}

impl xpath::Answers for Asked<'_> {
    fn get(&self, name: &str) -> Option<Vec<String>> {
        if name == "." {
            return Some(vec![self.dot.to_string()]);
        }
        let own = |d: &Draft| d.values.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| vec![v.trim().to_string()]);
        if let Some(v) = own(self.d).or_else(|| self.over.and_then(own)) {
            return Some(v);
        }
        // The linked records': an answer from each.
        self.form.items.iter().find_map(|i| {
            let Item::Linked(l) = i else { return None };
            let ds = data(self.app, &l.source)?;
            let (key, at) = (ds.field_index(&l.key)?, ds.field_index(name));
            if at.is_none() && !l.name.eq_ignore_ascii_case(name) {
                return None;
            }
            let parent = value(self.d, &l.parent);
            let rows = ds.features.rows().filter(|r| !parent.is_empty() && text_of(r.value(key)) == parent);
            Some(rows.map(|r| at.map_or_else(|| "1".to_string(), |i| text_of(r.value(i)))).collect())
        })
    }

    fn choice(&self, name: &str) -> Option<String> {
        let c = self.choice?;
        match name {
            "name" => Some(c.name.clone()),
            "label" => Some(c.label.clone()),
            // A column this choice leaves blank is blank.
            n => Some(c.more.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.clone()).unwrap_or_default()),
        }
    }

    fn now(&self) -> String {
        crate::document::now()
    }
}

/// An answer as it is read: a choice's name, not what is kept for it.
pub(crate) fn shown_value(form: &Form, f: &FieldItem, v: &str) -> String {
    let Some(list) = form.lists.get(&f.list) else { return v.to_string() };
    let name = |v: &str| list.iter().find(|c| c.name == v).map_or_else(|| v.to_string(), Choice::shown);
    if f.fill == Fill::Multiple { v.split_whitespace().map(name).collect::<Vec<_>>().join(", ") } else { name(v) }
}

/// Works out what is calculated. What follows the clock is only worked out at the `last`: when a
/// record is begun or saved.
fn work_out(app: &RustGisApp, form: &Form, d: &mut Draft, under: bool, last: bool) {
    for i in &form.items {
        let Item::Field(f) = i else { continue };
        if f.calc.is_empty() || !last && (f.calc.contains("now()") || f.calc.contains("today()")) {
            continue;
        }
        let was = value(d, &f.field);
        // One typed over (a field that isn't Calculated) stays as typed.
        if f.fill != Fill::Calculated && !was.is_empty() {
            continue;
        }
        let ask = Asked { dot: &was, ..Asked::new(app, form, d, under) };
        let Ok(v) = ask.eval(&f.calc) else { continue };
        let v = if ask.field(f) { v.text() } else { String::new() };
        let same = v == was || matches!((v.parse::<f64>(), was.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() <= 1e-9 * a.abs().max(1.0));
        if !same {
            set_value(d, &f.field, v);
        }
    }
}

/// The value typed for `field`, whatever its name's case.
pub(crate) fn value(d: &Draft, field: &str) -> String {
    d.values.iter().find(|(k, _)| k.eq_ignore_ascii_case(field)).map(|(_, v)| v.clone()).unwrap_or_default()
}

fn set_value(d: &mut Draft, field: &str, v: String) {
    if let Some((_, x)) = d.values.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(field)) {
        *x = v;
    }
}

pub(crate) fn label_of(f: &FieldItem) -> &str {
    if f.label.trim().is_empty() { &f.field } else { &f.label }
}

/// The links of `form`, as the commands take them.
pub(crate) fn links(form: &Form) -> Value {
    let all = form.items.iter().filter_map(|i| match i {
        Item::Linked(l) if !l.source.name.is_empty() && !l.key.is_empty() && !l.parent.is_empty() => {
            let mut p = l.source.params();
            p["key"] = json!(l.key);
            p["parentKey"] = json!(l.parent);
            Some(p)
        }
        _ => None,
    });
    Value::Array(all.collect())
}

/// Saves a draft of `form`, its required fields checked; the id it has. `more` are values the
/// form doesn't show (a linked record's key).
fn save(app: &mut RustGisApp, form: &Form, d: &Draft, more: &[(String, String)]) -> Result<u64, (String, String)> {
    let plain = |e: String| (e, String::new());
    let under = !more.is_empty();
    let mut d = d.clone();
    work_out(app, form, &mut d, under, true);
    for i in &form.items {
        let Item::Field(f) = i else { continue };
        let ask = Asked::new(app, form, &d, under);
        let answer = value(&d, &f.field);
        if !ask.field(f) {
            // Not asked, by its rule: an answer from before it wasn't is no answer.
            if !f.relevant.is_empty() && !answer.is_empty() {
                set_value(&mut d, &f.field, String::new());
            }
            continue;
        }
        if f.required && !f.hidden && f.fill != Fill::Calculated && answer.trim().is_empty() {
            return Err((crate::i18n::fmt("{field} is needed", &[("field", label_of(f))]), f.field.clone()));
        }
        if !ask.allows(f, &answer) {
            let why = if f.message.is_empty() {
                crate::i18n::fmt("{field}: this answer isn't allowed", &[("field", label_of(f))])
            } else {
                format!("{}: {}", label_of(f), f.message)
            };
            return Err((why, f.field.clone()));
        }
    }
    let ds = data(app, &form.source).ok_or_else(|| plain(tl!("The form's layer isn't in the map.").to_string()))?;
    let row = match d.id {
        Some(id) => Some(row_of(ds, id).ok_or_else(|| plain(tl!("This record is gone.").to_string()))?),
        None => None,
    };
    let mut attrs = Map::new();
    for f in &ds.fields {
        let typed = d.values.get(&f.name).map(String::as_str).unwrap_or_default();
        if d.id.is_some() && d.was.get(&f.name).map(String::as_str) == Some(typed) {
            continue;
        }
        let t = typed.trim();
        let v = match f.ty {
            _ if t.is_empty() => Value::Null,
            FieldType::Integer | FieldType::Double => {
                let n = t.replace(',', ".");
                let whole = f.ty == FieldType::Integer;
                if n.parse::<f64>().is_err() || whole && n.parse::<i64>().is_err() {
                    let text = if whole { "{field} takes a whole number" } else { "{field} takes a number" };
                    return Err((crate::i18n::fmt(text, &[("field", f.display())]), f.name.clone()));
                }
                json!(n)
            }
            FieldType::Boolean => json!(t == "true"),
            _ => json!(typed),
        };
        if d.id.is_some() || !v.is_null() {
            attrs.insert(f.name.clone(), v);
        }
    }
    for (k, v) in more {
        attrs.insert(k.clone(), json!(v));
    }
    let mut p = form.source.params();
    if let Some(row) = row {
        p["row"] = json!(row);
        p["linked"] = links(form);
    }
    p["attributes"] = Value::Object(attrs);
    if let Some((x, y)) = d.place {
        p["geometry"] = json!({"type": "Point", "coordinates": [x, y]});
    }
    if !app.session.map().editing.settings.enabled {
        app.run("edit.enable", json!({"on": true})).map_err(plain)?;
    }
    let made = app.run_by_user("form.save", p).map_err(plain)?;
    app.map.invalidate();
    let row = made["row"].as_u64().and_then(|r| usize::try_from(r).ok());
    row.and_then(|r| data(app, &form.source)?.features.row(r).map(|r| r.id())).ok_or_else(|| plain(tl!("This record is gone.").to_string()))
}

/// Saves the record shown if it was changed, its linked one first; whether all is saved. What
/// stops it is said on the form.
pub(crate) fn settle(app: &mut RustGisApp, form: &Form) -> bool {
    if !settle_under(app, form) {
        return false;
    }
    let Some(mut d) = app.ui.forms.draft.take() else { return true };
    if !d.changed() {
        app.ui.forms.draft = Some(d);
        return true;
    }
    match save(app, form, &d, &[]) {
        Ok(id) => {
            app.ui.forms.draft = data(app, &form.source).and_then(|ds| draft_of(ds, row_of(ds, id)?));
            true
        }
        Err((e, field)) => {
            // Said where it is: at its field, scrolled to, or over the form.
            (app.ui.forms.top, app.ui.forms.to_wrong) = (field.is_empty(), !field.is_empty());
            (d.error, d.wrong) = (Some(e), field);
            app.ui.forms.draft = Some(d);
            false
        }
    }
}

/// The form linked records are filled in with: one made for their table, else all its fields but
/// the key.
pub(crate) fn under_form(app: &RustGisApp, l: &Linked) -> Form {
    let made = app.ui.forms.forms.iter().find(|f| f.source == l.source).cloned();
    let mut form = made.or_else(|| form_for(app, l.source.clone())).unwrap_or_default();
    form.items.retain(|i| match i {
        Item::Field(f) => !f.field.eq_ignore_ascii_case(&l.key),
        Item::Linked(_) => false,
        _ => true,
    });
    form
}

/// Saves the linked record being filled in, if there is one.
fn settle_under(app: &mut RustGisApp, form: &Form) -> bool {
    let Some(mut u) = app.ui.forms.under.take() else { return true };
    let Some(Item::Linked(l)) = form.items.get(u.item).cloned() else { return true };
    if !u.draft.changed() && u.draft.id.is_some() {
        return true;
    }
    // One opened by Add and left empty isn't added.
    if u.draft.id.is_none() && !u.draft.changed() {
        return true;
    }
    let parent = app.ui.forms.draft.as_ref().map(|d| value(d, &l.parent)).unwrap_or_default();
    let sub = under_form(app, &l);
    match save(app, &sub, &u.draft, &[(l.key.clone(), parent)]) {
        Ok(_) => true,
        Err((e, field)) => {
            app.ui.forms.to_wrong = !field.is_empty();
            (u.draft.error, u.draft.wrong) = (Some(e), field);
            app.ui.forms.under = Some(u);
            false
        }
    }
}

/// Shows row `row`, what was being filled in saved first; its feature is selected on the map,
/// which moves to it.
pub(crate) fn go(app: &mut RustGisApp, form: &Form, row: usize) {
    if !settle(app, form) {
        return;
    }
    app.ui.forms.deleting = false;
    app.ui.forms.draft = data(app, &form.source).and_then(|ds| draft_of(ds, row));
    if form.source.table {
        return;
    }
    let Some(l) = app.session.map().layer_by_name(&form.source.name) else { return };
    let (id, at) = (l.id, place_of(app, &form.source, row));
    rustgis_engine::cmd::select::clear(&mut app.session);
    rustgis_engine::cmd::select::set(&mut app.session, id, vec![row], rustgis_engine::cmd::select::Mode::New);
    app.session.revision = app.session.revision.wrapping_add(1);
    if let Some((x, y)) = at {
        let map = app.session.map_mut();
        if let Some(c) = map.to_map(rustgis_engine::geom::Coord::new(x, y)) {
            map.camera.center = c;
        }
    }
    app.map.invalidate();
}

/// Where row `row` is, in longitude and latitude: the middle of its shape.
pub(crate) fn place_of(app: &RustGisApp, s: &Source, row: usize) -> Option<(f64, f64)> {
    let ds = data(app, s)?;
    let e = ds.geometry_to_lonlat(ds.features.geometry(row)?).ok()?.extent();
    let c = ((e.min_x + e.max_x) / 2.0, (e.min_y + e.max_y) / 2.0);
    (c.0.is_finite() && c.1.is_finite()).then_some(c)
}

/// The project's setting: the forms, none when there are none.
pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let forms = &app.ui.forms.forms;
    (!forms.is_empty()).then(|| json!({"forms": forms}))
}

/// Keeps the forms with the project (when saved).
pub fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) if settings.get(KEY) != Some(&v) => {
            settings.insert(KEY.to_string(), v);
        }
        Some(_) => {}
    }
}

/// The forms the project now open kept.
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY);
    let forms = v.and_then(|v| serde_json::from_value::<Vec<Form>>(v["forms"].clone()).ok()).unwrap_or_default();
    app.ui.forms = State { forms, ..State::default() };
    app.ui.survey = Default::default();
    // Kept back as this version writes it: an older project's isn't taken for a change.
    keep_in_project(app);
    app.ui.doc_tabs.forget_unsaved();
}

// ---------------------------------------------------------------------------------------------
// Drawing.

/// The Form tab.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.canvas).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            header(app, ui);
            left_out(app, ui, &t);
            if crate::surveyshare::up(app) {
                crate::surveyshare::show(app, ui, &t);
                return;
            }
            let i = app.ui.forms.active;
            let Some(form) = app.ui.forms.forms.get(i).cloned() else {
                start(app, ui, &t);
                return;
            };
            if app.ui.forms.design {
                design(app, ui, &t, i, form);
            } else if app.ui.forms.clean {
                crate::surveyclean::show(app, ui, &t, &form);
            } else if app.ui.forms.summary {
                crate::surveysummary::show(app, ui, &t, &form);
            } else {
                fill(app, ui, &t, &form);
            }
        });
    });
}

/// Row `row` of `form`'s records, to fill in, its field `wrong` marked.
pub(crate) fn open_record(app: &mut RustGisApp, form: &Form, row: usize, wrong: &str) {
    (app.ui.forms.summary, app.ui.forms.clean) = (false, false);
    app.ui.forms.search.clear();
    app.ui.forms.found = None;
    app.ui.forms.top = true;
    go(app, form, row);
    if let Some(d) = &mut app.ui.forms.draft {
        d.wrong = wrong.to_string();
    }
}

/// With no form yet: what one is, and how to make it.
fn start(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.add_space(16.0);
    ui.label(RichText::new(tl!("No form yet")).size(16.0).strong());
    ui.label(RichText::new(tl!("A form shows a layer's or table's records one at a time, to look through and fill in.")).color(t.text_dim));
    ui.add_space(6.0);
    if ui.button(tl!("Household Survey (sample)")).clicked()
        && let Err(e) = sample(app)
    {
        app.session.notify(e, true);
    }
    if ui.button(tl!("KoBo Form (XLSForm)…")).on_hover_text(tl!("A form designed in KoBoToolbox or ODK: its Excel file")).clicked() {
        pick_form(app);
    }
    source_buttons(app, ui);
}

/// Asks for an XLSForm.
fn pick_form(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        open("xlsform");
    } else if let Some(path) = crate::dialogs::pick_open(&["xlsx", "xls", "xml"], "XLSForm") {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                import(app, &name, &bytes);
            }
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// Makes the forms of an XLSForm, and shows the first; what was left out is listed over it.
pub(crate) fn import(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    use base64::Engine;
    app.ui.forms.failed.clear();
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    let made = app.run_by_user("form.import", json!({"data": data, "fileName": name})).and_then(|r| {
        let forms: Vec<Form> = serde_json::from_value(r["forms"].clone()).map_err(|e| e.to_string())?;
        Ok((r, forms))
    });
    match made {
        Ok((r, forms)) => {
            let at = app.ui.forms.forms.len();
            app.ui.forms.forms.extend(forms);
            show_form(app, at);
            (app.ui.forms.design, app.ui.forms.summary, app.ui.forms.clean) = (false, false, false);
            app.ui.forms.notes = r["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            if r["answers"] == true {
                // The file is the answers: into the form made from them.
                let notes = std::mem::take(&mut app.ui.forms.notes);
                crate::surveyshare::answers(app, name, bytes);
                app.ui.forms.notes.splice(0..0, notes);
                return;
            }
            let n = r["questions"].as_u64().unwrap_or(0).to_string();
            app.session.notify(
                crate::i18n::fmt("{name}: {n} questions ready to fill in", &[("name", r["name"].as_str().unwrap_or_default()), ("n", &n)]),
                false,
            );
        }
        Err(e) => app.ui.forms.failed = format!("{name}: {e}"),
    }
}

/// What importing the form left out, until closed.
fn left_out(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    if !app.ui.forms.failed.is_empty() {
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            close = ui.small_button("✕").clicked();
            ui.colored_label(t.red, &app.ui.forms.failed);
        });
        if close {
            app.ui.forms.failed.clear();
        }
    }
    if app.ui.forms.notes.is_empty() {
        return;
    }
    let mut close = false;
    ui.horizontal(|ui| {
        close = ui.small_button("✕").clicked();
        let n = app.ui.forms.notes.len().to_string();
        let title = RichText::new(crate::i18n::fmt("Left out or not as in KoBo ({n})", &[("n", &n)])).color(t.amber);
        egui::CollapsingHeader::new(title).id_salt("form_left_out").show(ui, |ui| {
            for n in &app.ui.forms.notes {
                ui.label(RichText::new(n).size(12.0));
            }
        });
    });
    if close {
        app.ui.forms.notes.clear();
    }
}

/// The map's feature layers and the project's tables.
pub(crate) fn sources(app: &RustGisApp) -> Vec<Source> {
    let layers = app.session.map().layers.iter().filter(|l| !l.is_raster()).map(|l| Source { name: l.name.clone(), table: false });
    layers.chain(app.session.project.tables.iter().map(|t| Source { name: t.name.clone(), table: true })).collect()
}

/// A button for each layer and table a form can be made for.
fn source_buttons(app: &mut RustGisApp, ui: &mut Ui) {
    for s in sources(app) {
        if ui.button(crate::i18n::fmt("For {name}", &[("name", &s.name)])).clicked() {
            if let Some(form) = form_for(app, s) {
                app.ui.forms.forms.push(form);
                let at = app.ui.forms.forms.len() - 1;
                show_form(app, at);
            }
            ui.close();
        }
    }
}

fn header(app: &mut RustGisApp, ui: &mut Ui) {
    let phone = app.ui.forms.on_phone;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        if phone && ui.button("✕").on_hover_text(tl!("Close the form")).clicked() {
            let st = &app.ui.forms;
            let now = st.forms.get(st.active).cloned().unwrap_or_default();
            // What can't be saved stays up, said at its field.
            if settle(app, &now) {
                app.ui.forms.on_phone = false;
            }
        }
        let names: Vec<String> = app.ui.forms.forms.iter().map(|f| f.name.clone()).collect();
        let now = app.ui.forms.active;
        if !names.is_empty() {
            let mut pick = None;
            egui::ComboBox::from_id_salt("form_pick")
                .selected_text(names.get(now).cloned().unwrap_or_default())
                .width(if phone { 110.0 } else { 170.0 })
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        if ui.selectable_label(i == now, n).clicked() {
                            pick = Some(i);
                        }
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Form")));
            if let Some(i) = pick.filter(|i| *i != now)
                && let Some(form) = app.ui.forms.forms.get(now).cloned()
                && settle(app, &form)
            {
                show_form(app, i);
            }
            let all = [
                ((false, false, false), tl!("Fill In")),
                ((true, false, false), tl!("Design")),
                ((false, true, false), tl!("Summary")),
                ((false, false, true), tl!("Clean")),
            ];
            for (at, label) in all {
                let is = (app.ui.forms.design, app.ui.forms.summary, app.ui.forms.clean);
                if ui.selectable_label(is == at, label).clicked() && is != at {
                    let form = app.ui.forms.forms.get(now).cloned().unwrap_or_default();
                    if settle(app, &form) {
                        (app.ui.forms.design, app.ui.forms.summary, app.ui.forms.clean) = at;
                        app.ui.forms.item = None;
                    }
                }
            }
        }
        ui.menu_button(if phone { tl!("More ▾") } else { tl!("New Form ▾") }, |ui| {
            if phone {
                crate::surveyshare::menu(app, ui);
                ui.separator();
                ui.label(RichText::new(tl!("New Form")).size(12.0));
            }
            if ui.button(tl!("Household Survey (sample)")).clicked() {
                if let Err(e) = sample(app) {
                    app.session.notify(e, true);
                }
                ui.close();
            }
            ui.separator();
            if ui.button(tl!("KoBo Form (XLSForm)…")).on_hover_text(tl!("A form designed in KoBoToolbox or ODK: its Excel file")).clicked()
            {
                pick_form(app);
                ui.close();
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| source_buttons(app, ui));
        });
        if !phone {
            ui.menu_button(tl!("Share ▾"), |ui| crate::surveyshare::menu(app, ui));
        }
    });
    ui.separator();
}

/// The forms in the phone's sheet, in place of the labs until closed.
pub(crate) fn phone(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    header(app, ui);
    left_out(app, ui, &t);
    if crate::surveyshare::up(app) {
        crate::surveyshare::show(app, ui, &t);
        return;
    }
    let i = app.ui.forms.active;
    match app.ui.forms.forms.get(i).cloned() {
        None => {
            egui::ScrollArea::vertical().id_salt("form_start").show(ui, |ui| start(app, ui, &t));
        }
        Some(form) if app.ui.forms.design => design(app, ui, &t, i, form),
        Some(form) if app.ui.forms.clean => crate::surveyclean::show(app, ui, &t, &form),
        Some(form) if app.ui.forms.summary => crate::surveysummary::show(app, ui, &t, &form),
        Some(form) => fill(app, ui, &t, &form),
    }
}

/// The one feature selected in the maps' layers, if just one is: its layer and row.
fn selected_one(app: &RustGisApp) -> Option<(String, usize)> {
    let mut all = app.session.map().layers.iter().filter(|l| !l.is_raster() && !l.selection.is_empty());
    match (all.next(), all.next()) {
        (Some(l), None) => match l.selection[..] {
            [row] => Some((l.name.clone(), row)),
            _ => None,
        },
        _ => None,
    }
}

/// The feature selected on the phone's map that a form can be opened for: not while one is up.
pub fn offered(app: &RustGisApp) -> Option<(String, usize)> {
    if app.ui.forms.on_phone { None } else { selected_one(app) }
}

/// Opens the form at row `row` of `layer`, in the Form tab or a phone's sheet: the layer's form,
/// one made for it if it has none.
pub fn open_for(app: &mut RustGisApp, layer: &str, row: usize) {
    if app.chrome.is_some() {
        app.ui.forms.on_phone = true;
    } else {
        crate::doctabs::open(app, crate::doctabs::Doc::Form);
    }
    let st = &app.ui.forms;
    if let Some(now) = st.forms.get(st.active).cloned()
        && !settle(app, &now)
    {
        return;
    }
    let source = Source { name: layer.to_string(), table: false };
    let at = match app.ui.forms.forms.iter().position(|f| f.source == source) {
        Some(i) => i,
        None => {
            let Some(form) = form_for(app, source.clone()) else { return };
            app.ui.forms.forms.push(form);
            app.ui.forms.forms.len() - 1
        }
    };
    show_form(app, at);
    (app.ui.forms.design, app.ui.forms.summary, app.ui.forms.clean) = (false, false, false);
    app.ui.forms.draft = data(app, &source).and_then(|ds| draft_of(ds, row));
    app.ui.forms.picked = Some(row);
}

/// Saves what is being filled in; whether all of it is.
pub(crate) fn settled(app: &mut RustGisApp) -> bool {
    let st = &app.ui.forms;
    let now = st.forms.get(st.active).cloned();
    now.is_none_or(|f| settle(app, &f))
}

/// The record shown as it is now, when nothing in it is being changed: an Undo or a survey
/// combined may have changed or taken it.
fn reread(app: &mut RustGisApp, form: &Form) {
    let Some(d) = app.ui.forms.draft.as_ref().filter(|d| !d.changed()) else { return };
    let Some(id) = d.id else { return };
    let now = data(app, &form.source).and_then(|ds| draft_of(ds, row_of(ds, id)?));
    if now.as_ref().map(|n| &n.values) != Some(&d.values) {
        app.ui.forms.draft = now;
    }
}

/// Another feature of the form's layer selected on the map is shown, the record before it saved.
/// One not saved yet stays.
fn follow_map(app: &mut RustGisApp, form: &Form) {
    if form.source.table {
        return;
    }
    let one = selected_one(app).filter(|(l, _)| l.eq_ignore_ascii_case(&form.source.name)).map(|(_, r)| r);
    if one.is_some() && app.ui.forms.on_phone {
        // The form shows it: its pop-up would only cover a phone's map.
        app.map.popup = None;
    }
    if one == app.ui.forms.picked {
        return;
    }
    app.ui.forms.picked = one;
    let Some(row) = one else { return };
    let id = data(app, &form.source).and_then(|ds| ds.features.row(row)).map(|r| r.id());
    let shown = app.ui.forms.draft.as_ref();
    if shown.is_some_and(|d| d.id.is_none() || d.id == id) || !settle(app, form) {
        return;
    }
    app.ui.forms.deleting = false;
    app.ui.forms.draft = data(app, &form.source).and_then(|ds| draft_of(ds, row));
}

impl State {
    /// Turns to the summary of the records.
    pub(crate) fn open_summary(&mut self) {
        (self.design, self.summary, self.clean) = (false, true, false);
    }

    /// Turns to cleaning the records.
    pub(crate) fn open_clean(&mut self) {
        (self.design, self.summary, self.clean) = (false, false, true);
    }

    /// The form shown, by its place among them.
    pub(crate) fn shown(&self) -> usize {
        self.active
    }

    /// The name of the form shown, if there is one.
    pub(crate) fn shown_name(&self) -> Option<String> {
        self.forms.get(self.active).map(|f| f.name.clone())
    }
}

/// Fill In: the records' bar, then the record.
fn fill(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form) {
    if data(app, &form.source).is_none() {
        ui.label(RichText::new(crate::i18n::fmt("{name} isn't in the map in view.", &[("name", &form.source.name)])).color(t.amber));
        // The map that holds it, a press away.
        let maps = &app.session.project.maps;
        let there = maps.iter().find(|m| !form.source.table && m.layers.iter().any(|l| l.name == form.source.name)).map(|m| m.name.clone());
        match there {
            Some(m) => {
                if ui.button(crate::i18n::fmt("Open {name}", &[("name", &m)])).clicked() {
                    app.run("map.activate", json!({"name": m})).ok();
                    crate::doctabs::stay(app);
                }
            }
            None => {
                ui.label(tl!("Open its map, or choose another layer under Design."));
            }
        }
        return;
    }
    take_photo(app);
    reread(app, form);
    follow_map(app, form);
    let found = rows(app, form);
    if app.ui.forms.draft.is_none()
        && let Some(r) = found.first()
    {
        go(app, form, *r);
    }
    bar(app, ui, t, form, &found);
    let Some(mut d) = app.ui.forms.draft.take() else {
        ui.add_space(10.0);
        ui.label(if app.ui.forms.search.trim().is_empty() { tl!("No records yet: click New.") } else { tl!("Nothing found.") });
        return;
    };
    let mut area = egui::ScrollArea::vertical().id_salt("form_fill").auto_shrink([false, false]);
    if std::mem::take(&mut app.ui.forms.top) {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(ui, |ui| {
        // Clear of the scroll bar.
        ui.set_max_width((ui.available_width() - 10.0).min(820.0));
        if let Some(e) = d.error.as_ref().filter(|_| d.wrong.is_empty()) {
            ui.colored_label(t.red, e);
        }
        record(app, ui, t, form, &mut d, false);
        if !form.source.table {
            place(app, ui, form, &mut d);
        }
        // Linked records are drawn with the draft in its place, as they save by it.
        app.ui.forms.draft = Some(d);
        for (i, item) in form.items.iter().enumerate() {
            if let Item::Linked(l) = item
                && app.ui.forms.draft.as_ref().is_none_or(|d| Asked::new(app, form, d, false).asks(&l.relevant))
            {
                linked(app, ui, t, form, i, l);
            }
        }
        ui.add_space(20.0);
    });
}

/// The records' bar: which one of how many, back and on, search, New and Delete.
fn bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, found: &[usize]) {
    let id = app.ui.forms.draft.as_ref().and_then(|d| d.id);
    let row = id.and_then(|id| row_of(data(app, &form.source)?, id));
    let at = row.and_then(|r| found.iter().position(|x| *x == r));
    let mut to = None;
    let phone = app.ui.forms.on_phone;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let last = found.len().saturating_sub(1);
        let some = !found.is_empty();
        for (label, tip, on, target) in
            [("⏮", "First record", at != Some(0), 0), ("◀", "Previous record", at != Some(0), at.map_or(last, |a| a.saturating_sub(1)))]
        {
            if ui.add_enabled(some && on, egui::Button::new(label)).on_hover_text(tl!(tip)).clicked() {
                to = Some(target);
            }
        }
        let n = found.len().to_string();
        let which = match (at, id) {
            (Some(a), _) => crate::i18n::fmt("{i} of {n}", &[("i", &(a + 1).to_string()), ("n", &n)]),
            (None, None) if app.ui.forms.draft.is_some() => tl!("New record").to_string(),
            _ => crate::i18n::fmt("{n} records", &[("n", &n)]),
        };
        ui.label(which);
        for (label, tip, target) in [("▶", "Next record", at.map_or(0, |a| (a + 1).min(last))), ("⏭", "Last record", last)] {
            if ui.add_enabled(some && at != Some(last), egui::Button::new(label)).on_hover_text(tl!(tip)).clicked() {
                to = Some(target);
            }
        }
        let r = ui.add(egui::TextEdit::singleline(&mut app.ui.forms.search).hint_text(tl!("Search")).desired_width(if phone {
            80.0
        } else {
            130.0
        }));
        if r.changed() {
            // The first one found is shown once the search rests on it (Enter), not at each letter.
            app.ui.forms.found = None;
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let found = rows(app, form);
            if let Some(r) = found.first() {
                go(app, form, *r);
            }
        }
        if ui.button(tl!("New")).on_hover_text(tl!("A new record")).clicked() && settle(app, form) {
            let mut d = blank(app, form, false);
            if let Some((x, y)) = app.position.map(|p| (p.lon, p.lat)).filter(|_| !form.source.table) {
                d.place = Some((x, y));
            }
            app.ui.forms.draft = Some(d);
            app.ui.forms.deleting = false;
            app.ui.forms.top = true;
        }
        let changed = app.ui.forms.draft.as_ref().is_some_and(Draft::changed) || app.ui.forms.under.is_some();
        if ui.add_enabled(changed, egui::Button::new(RichText::new(tl!("Save")).strong())).clicked() {
            settle(app, form);
        }
        // A whole new record is not let go by one click.
        let fresh = id.is_none();
        let sure = app.ui.forms.undoing && changed;
        app.ui.forms.undoing = sure;
        let text = if sure { RichText::new(tl!("Discard It")).color(t.red) } else { RichText::new(tl!("Undo Changes")) };
        let undo = changed && ui.button(text).clicked();
        if sure && ui.button(tl!("Keep")).clicked() {
            app.ui.forms.undoing = false;
        }
        if undo && fresh && !sure {
            app.ui.forms.undoing = true;
        } else if undo {
            app.ui.forms.undoing = false;
            app.ui.forms.under = None;
            if let Some(d) = &mut app.ui.forms.draft {
                (d.values, d.place, d.error) = (d.was.clone(), None, None);
                d.wrong.clear();
            }
        }
        if let Some(row) = row {
            let sure = app.ui.forms.deleting;
            let text = if sure { RichText::new(tl!("Delete It")).color(t.red) } else { RichText::new(tl!("Delete")) };
            if ui.button(text).on_hover_text(tl!("This record, with those linked to it (Undo brings them back)")).clicked() {
                if sure {
                    delete(app, form, row, at, found);
                } else {
                    app.ui.forms.deleting = true;
                }
            }
            if sure && ui.button(tl!("Keep")).clicked() {
                app.ui.forms.deleting = false;
            }
            if !phone && !form.source.table && ui.button(tl!("Show on Map")).clicked() && settle(app, form) {
                crate::doctabs::leave(app);
                app.session.active_layout = None;
                let _ = app.run("select.zoomTo", Value::Null);
            }
        }
    });
    ui.separator();
    if let Some(r) = to.and_then(|i| found.get(i)) {
        go(app, form, *r);
    }
}

fn delete(app: &mut RustGisApp, form: &Form, row: usize, at: Option<usize>, found: &[usize]) {
    let mut p = form.source.params();
    p["row"] = json!(row);
    p["linked"] = links(form);
    app.ui.forms.deleting = false;
    match app.run_by_user("form.delete", p) {
        Ok(_) => {
            app.ui.forms.draft = None;
            app.ui.forms.under = None;
            app.map.invalidate();
            // The one after it (moved up a row), else the one before.
            let next = at.and_then(|a| found.get(a + 1).map(|r| r - 1).or_else(|| found.get(a.checked_sub(1)?).copied()));
            if let Some(r) = next {
                go(app, form, r);
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The record's fields, sections and notes; `under` for a linked record's.
fn record(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, d: &mut Draft, under: bool) {
    let two = form.two && ui.available_width() > 520.0;
    let gap = 14.0;
    let wide = if two { (ui.available_width() - gap) / 2.0 } else { ui.available_width() };
    // Fields side by side go two a row; a section, a note or a wide field takes a row of its own.
    let mut pair: Vec<&FieldItem> = Vec::new();
    let flush = |app: &mut RustGisApp, ui: &mut Ui, pair: &mut Vec<&FieldItem>, d: &mut Draft| {
        if pair.is_empty() {
            return;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for f in pair.drain(..) {
                ui.allocate_ui_with_layout(vec2(wide, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(wide);
                    field(app, ui, t, form, f, d, under);
                });
            }
        });
        ui.add_space(5.0);
    };
    work_out(app, form, d, under, false);
    // What is asked now, and the notes with their answers.
    let ask = Asked::new(app, form, d, under);
    let mut show: Vec<bool> = form
        .items
        .iter()
        .map(|i| match i {
            Item::Field(f) => !f.hidden && ask.field(f),
            Item::Told { relevant, .. } => ask.asks(relevant),
            _ => true,
        })
        .collect();
    let told: Vec<Option<String>> =
        form.items.iter().map(|i| if let Item::Told { text, .. } = i { Some(ask.told(text)) } else { None }).collect();
    // A section with questions, none of them asked, is not shown.
    for (i, item) in form.items.iter().enumerate() {
        if !matches!(item, Item::Section(_)) {
            continue;
        }
        let after = form.items.iter().zip(&show).skip(i + 1).take_while(|(i, _)| !matches!(i, Item::Section(_) | Item::Linked(_)));
        let (mut any, mut asked) = (false, false);
        for (_, s) in after {
            (any, asked) = (true, asked || *s);
        }
        if let Some(s) = show.get_mut(i) {
            *s = asked || !any;
        }
    }
    for ((item, show), told) in form.items.iter().zip(show).zip(told) {
        if !show {
            continue;
        }
        match item {
            Item::Field(f) => {
                let alone = !two || matches!(f.fill, Fill::LongText | Fill::Photo | Fill::Multiple);
                if alone {
                    flush(app, ui, &mut pair, d);
                }
                pair.push(f);
                if alone || pair.len() == 2 {
                    flush(app, ui, &mut pair, d);
                }
            }
            Item::Section(s) => {
                flush(app, ui, &mut pair, d);
                ui.add_space(6.0);
                ui.label(RichText::new(s).size(15.0).strong().color(t.accent));
                ui.separator();
            }
            Item::Note(s) => {
                flush(app, ui, &mut pair, d);
                ui.label(RichText::new(s).color(t.text_dim));
            }
            Item::Told { .. } => {
                flush(app, ui, &mut pair, d);
                ui.label(RichText::new(told.unwrap_or_default()).color(t.text_dim));
            }
            Item::Linked(_) => {}
        }
    }
    flush(app, ui, &mut pair, d);
}

/// The list a field is picked from: the form's, else its layer's data design's, as (value, name).
fn list_of(app: &RustGisApp, form: &Form, f: &FieldItem, d: &Draft, under: bool) -> Vec<(String, String)> {
    let s = &form.source;
    if !f.list.is_empty() && matches!(f.fill, Fill::Choices | Fill::Multiple) {
        return Asked::new(app, form, d, under).choices(f);
    }
    if matches!(f.fill, Fill::Choices | Fill::Multiple) {
        return f.choices.iter().map(|c| (c.clone(), c.clone())).collect();
    }
    if s.table || f.fill != Fill::Auto {
        return Vec::new();
    }
    match app.session.map().layer_by_name(&s.name).and_then(|l| l.design.domain(&f.field)).map(|d| &d.kind) {
        Some(DomainKind::Coded(codes)) => {
            codes.iter().map(|(v, n)| (text_of(v), if n.is_empty() { text_of(v) } else { n.clone() })).collect()
        }
        _ => Vec::new(),
    }
}

/// One field: its label, then its box.
fn field(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, f: &FieldItem, d: &mut Draft, under: bool) {
    let ty = data(app, &form.source).and_then(|ds| type_of(ds, &f.field));
    let wrong = !d.wrong.is_empty() && d.wrong.eq_ignore_ascii_case(&f.field);
    let named = label_of(f);
    let named = if named.contains("${") { Asked::new(app, form, d, under).told(named) } else { named.to_string() };
    let label = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let text = RichText::new(named).strong();
            let r = ui.label(if wrong { text.color(t.red) } else { text });
            if f.required {
                ui.label(RichText::new("*").color(t.red)).on_hover_text(tl!("Needed"));
            }
            if !f.second.is_empty() {
                ui.label(RichText::new(&f.second).size(12.0).color(t.text_dim));
            }
            r
        })
        .inner;
    if wrong {
        if std::mem::take(&mut app.ui.forms.to_wrong) {
            label.scroll_to_me(Some(egui::Align::Center));
        }
        if let Some(e) = &d.error {
            ui.colored_label(t.red, e);
        }
    }
    let Some(ty) = ty else {
        ui.label(RichText::new(crate::i18n::fmt("There is no field {field}", &[("field", &f.field)])).color(t.amber));
        return;
    };
    let was = value(d, &f.field);
    let mut now = was.clone();
    let wide = ui.available_width();
    // Its own: what is shown over it comes and goes (an error, another question) while it is typed in.
    let typing = ("form_field", under, &f.field);
    let list = list_of(app, form, f, d, under);
    let boxed = matches!(f.fill, Fill::Auto | Fill::LongText | Fill::Number) && list.is_empty() && ty != FieldType::Boolean;
    if !f.hint.is_empty() && !boxed {
        ui.label(RichText::new(&f.hint).size(11.5).color(t.text_dim));
    }
    // One its list no longer offers (another province was picked) is no answer.
    if !f.filter.is_empty() && f.fill == Fill::Choices && !now.is_empty() && !list.iter().any(|(v, _)| *v == now) {
        now.clear();
    }
    if f.fill == Fill::Calculated {
        ui.label(if now.is_empty() { "–" } else { now.as_str() });
    } else if f.fill == Fill::Multiple {
        choose_many(ui, &list, &mut now);
    } else if !list.is_empty() {
        choose(ui, &list, &mut now, f);
    } else if !f.list.is_empty() {
        // Its list hangs on an answer not given yet.
        ui.label(RichText::new(tl!("No choices yet: answer the question before it.")).size(12.0).color(t.text_dim));
        now.clear();
    } else if f.fill == Fill::Position {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut now).id_salt(typing).desired_width((wide - 130.0).max(60.0)).hint_text("11.5564 104.9282"),
            )
            .labelled_by(label.id);
            if ui.button(tl!("My GPS Position")).clicked() {
                match app.position.map(|p| (p.lon, p.lat)) {
                    Some((x, y)) => now = format!("{y:.6} {x:.6}"),
                    None => {
                        app.locate = true;
                        app.session.notify(tl!("Finding your position: click again in a moment.").to_string(), false);
                    }
                }
            }
        });
    } else if f.fill == Fill::Photo {
        photo(app, ui, t, &mut now, &f.field, under);
    } else if f.fill == Fill::LongText {
        ui.add(egui::TextEdit::multiline(&mut now).id_salt(typing).desired_rows(3).desired_width(wide).hint_text(f.hint.as_str()))
            .labelled_by(label.id);
    } else if ty == FieldType::Boolean {
        choose(ui, &[("true".into(), tl!("Yes").to_string()), ("false".into(), tl!("No").to_string())], &mut now, f);
    } else {
        ui.horizontal(|ui| {
            let date = matches!(ty, FieldType::Date | FieldType::DateTime);
            let hint = match ty {
                _ if !f.hint.is_empty() => f.hint.clone(),
                FieldType::Date => tl!("year-month-day").to_string(),
                FieldType::Integer => tl!("whole number").to_string(),
                FieldType::Double => tl!("number").to_string(),
                _ => String::new(),
            };
            let room = if date { wide - 66.0 } else { wide };
            ui.add(egui::TextEdit::singleline(&mut now).id_salt(typing).desired_width(room.max(60.0)).hint_text(hint))
                .labelled_by(label.id);
            if date && ui.button(tl!("Today")).clicked() {
                now = crate::document::today();
                if ty == FieldType::DateTime {
                    now.push_str("T00:00:00");
                }
            }
        });
    }
    if now != was {
        set_value(d, &f.field, now);
        if wrong {
            (d.error, d.wrong) = (None, String::new());
        }
    }
}

/// A value picked from a list: buttons for a few, a drop-down for more. The one picked, clicked
/// again, is let go.
fn choose(ui: &mut Ui, list: &[(String, String)], now: &mut String, f: &FieldItem) {
    if list.len() <= 5 {
        ui.horizontal_wrapped(|ui| {
            for (v, n) in list {
                let on = *v == *now;
                if ui.selectable_label(on, n).clicked() {
                    *now = if on { String::new() } else { v.clone() };
                }
            }
            // A value from before that isn't in the list is shown, not hidden.
            if !now.is_empty() && !list.iter().any(|(v, _)| v == now) {
                let _ = ui.selectable_label(true, now.as_str());
            }
        });
        return;
    }
    let shown = list.iter().find(|(v, _)| v == now).map_or_else(|| now.clone(), |(_, n)| n.clone());
    let long = list.len() > LONG_LIST;
    let key = ui.make_persistent_id(("form_list_search", &f.field));
    let made = egui::ComboBox::from_id_salt(("form_list", &f.field))
        .selected_text(shown)
        .width(ui.available_width().min(260.0))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut find = String::new();
            if long {
                find = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
                let r = ui.add(egui::TextEdit::singleline(&mut find).hint_text(tl!("Search")).desired_width(220.0));
                if r.changed() {
                    ui.data_mut(|d| d.insert_temp(key, find.clone()));
                }
            }
            let find = find.trim().to_lowercase();
            let mut pick = None;
            if find.is_empty() && ui.selectable_label(now.is_empty(), "–").clicked() {
                pick = Some(String::new());
            }
            for (v, n) in list.iter().filter(|(_, n)| find.is_empty() || n.to_lowercase().contains(&find)).take(MOST_LISTED) {
                if ui.selectable_label(v == now, n).clicked() {
                    pick = Some(v.clone());
                }
            }
            if let Some(v) = pick {
                *now = v;
                ui.data_mut(|d| d.remove::<String>(key));
                ui.close();
            }
        });
    made.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label_of(f)));
}

/// Several values picked from a list, kept one after another: between spaces, as a KoBo form keeps
/// them, or between semicolons where a value has a space in it.
fn choose_many(ui: &mut Ui, list: &[(String, String)], now: &mut String) {
    let spaced = list.iter().any(|(v, _)| v.contains(' '));
    let mut all: Vec<String> = if spaced {
        now.split(';').map(str::trim).map(str::to_string).collect()
    } else {
        now.split_whitespace().map(str::to_string).collect()
    };
    all.retain(|v| !v.is_empty());
    let mut turned = false;
    ui.horizontal_wrapped(|ui| {
        for (v, n) in list {
            let at = all.iter().position(|x| x == v);
            let mut on = at.is_some();
            if ui.checkbox(&mut on, n).changed() {
                turned = true;
                match at {
                    Some(i) => {
                        all.remove(i);
                    }
                    None => all.push(v.clone()),
                }
            }
        }
    });
    if turned {
        // In the list's order; one from before that isn't in it stays, last.
        all.sort_by_key(|v| list.iter().position(|(x, _)| x == v).unwrap_or(usize::MAX));
        *now = all.join(if spaced { "; " } else { " " });
    }
}

/// A photo field: the picture, and taking or choosing one.
fn photo(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, now: &mut String, field: &str, under: bool) {
    if crate::mapview::is_picture(now) {
        match picture(app, ui.ctx(), now) {
            Ok(tex) => {
                ui.add(egui::Image::new(&tex).max_size(vec2(ui.available_width().min(320.0), 220.0)));
            }
            Err(e) => {
                ui.label(RichText::new(e).color(t.amber));
            }
        }
    } else if now.starts_with("https://") {
        // KoBo's own copy, for who is signed in there.
        ui.hyperlink_to(tl!("Open the photo in KoBo"), now.as_str());
    } else if !now.is_empty() {
        ui.label(RichText::new(now.as_str()).small());
    }
    ui.horizontal(|ui| {
        let waiting = app.ui.forms.photo.is_some();
        if app.services.pick_photo.is_some() {
            if ui.add_enabled(!waiting, egui::Button::new(tl!("Take or Choose a Photo"))).clicked()
                && let Some(pick) = &app.services.pick_photo
            {
                let slot: Slot<Result<String, String>> = Default::default();
                pick(slot.clone());
                app.ui.forms.photo = Some((under, field.to_string(), slot));
            }
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            if ui.button(tl!("Choose File…")).clicked()
                && let Some(path) = crate::dialogs::pick_open(&["jpg", "jpeg", "png"], tl!("Pictures"))
            {
                *now = path;
            }
        }
        if !now.is_empty() && ui.button(tl!("Remove")).clicked() {
            now.clear();
        }
    });
}

/// Puts a photo that has arrived in its field.
fn take_photo(app: &mut RustGisApp) {
    let Some((_, _, slot)) = &app.ui.forms.photo else { return };
    let Some(got) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let Some((under, field, _)) = app.ui.forms.photo.take() else { return };
    match got {
        Ok(p) => {
            let st = &mut app.ui.forms;
            let d = if under { st.under.as_mut().map(|u| &mut u.draft) } else { st.draft.as_mut() };
            if let Some(d) = d {
                set_value(d, &field, p);
            }
        }
        // Closing the chooser isn't an error to say.
        Err(e) if e.is_empty() => {}
        Err(e) => app.session.notify(e, true),
    }
}

/// A photo's texture, the last few kept.
fn picture(app: &mut RustGisApp, ctx: &egui::Context, value: &str) -> Result<egui::TextureHandle, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    let key = h.finish();
    if let Some(p) = app.ui.forms.pictures.get(&key) {
        return p.clone();
    }
    if app.ui.forms.pictures.len() >= 12 {
        app.ui.forms.pictures.clear();
    }
    let made = crate::mapview::picture_of(ctx, value);
    app.ui.forms.pictures.insert(key, made.clone());
    made
}

/// The record's place on the map: a point's can be set here; a line's or area's is drawn on it.
fn place(app: &mut RustGisApp, ui: &mut Ui, form: &Form, d: &mut Draft) {
    let Some(l) = app.session.map().layer_by_name(&form.source.name) else { return };
    let kind = l.geometry_type();
    let point = matches!(kind, rustgis_engine::data::GeometryType::Point);
    if !point && d.id.is_some() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    if !point {
        ui.label(RichText::new(tl!("A new line or area is drawn on the map first (Edit, Create), then filled in here.")).color(t.amber));
        return;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(if form.place.is_empty() { tl!("Place") } else { form.place.as_str() }).strong());
    ui.horizontal_wrapped(|ui| {
        let row = d.id.and_then(|id| row_of(data(app, &form.source)?, id));
        let at = d.place.or_else(|| place_of(app, &form.source, row?));
        ui.label(at.map_or_else(|| tl!("Not set").to_string(), |(x, y)| format!("{y:.5}, {x:.5}")));
        let gps = app.position.map(|p| (p.lon, p.lat));
        if ui.button(tl!("My GPS Position")).clicked() {
            match gps {
                Some(p) => d.place = Some(p),
                None => {
                    // Asked for: the next click has it.
                    app.locate = true;
                    app.session.notify(tl!("Finding your position: click again in a moment.").to_string(), false);
                }
            }
        }
        if ui.button(tl!("Middle of the Map")).on_hover_text(tl!("Move the map there first")).clicked() {
            let c = app.session.map().center_lonlat();
            d.place = Some((c.x, c.y));
        }
    });
}

/// Linked records: a small table with Edit and Delete, and the one being filled in under it.
fn linked(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, item: usize, l: &Linked) {
    ui.add_space(8.0);
    let title = if l.title.trim().is_empty() { l.source.name.as_str() } else { l.title.as_str() };
    let (parent, saved) = match &app.ui.forms.draft {
        Some(d) => (value(d, &l.parent), d.id.is_some()),
        None => return,
    };
    let sub = under_form(app, l);
    let mut shown: Vec<(usize, u64, Vec<String>)> = Vec::new();
    let fields: Vec<&FieldItem> = sub.items.iter().filter_map(|i| if let Item::Field(f) = i { Some(f) } else { None }).collect();
    let columns: Vec<&FieldItem> = fields
        .iter()
        .copied()
        .filter(|f| f.fill != Fill::Photo && !f.hidden)
        .take(if ui.available_width() > 520.0 { 6 } else { 3 })
        .collect();
    let mut count = 0;
    match data(app, &l.source).and_then(|ds| Some((ds, ds.field_index(&l.key)?))) {
        None => {
            ui.label(
                RichText::new(crate::i18n::fmt("{title}: its table or key field isn't there. Set it under Design.", &[("title", title)]))
                    .color(t.amber),
            );
            return;
        }
        Some((ds, k)) => {
            if !parent.trim().is_empty() {
                for (r, row) in ds.features.rows().enumerate().filter(|(_, r)| text_of(r.value(k)) == parent) {
                    count += 1;
                    if shown.len() < MAX_LINKED {
                        let cells = columns
                            .iter()
                            .map(|f| ds.field_index(&f.field).map_or_else(String::new, |i| shown_value(&sub, f, &said(row.value(i)))))
                            .collect();
                        shown.push((r, row.id(), cells));
                    }
                }
            }
        }
    }
    ui.label(RichText::new(format!("{title} ({count})")).size(15.0).strong().color(t.accent));
    ui.separator();
    let (mut edit, mut gone) = (None, None);
    let open = app.ui.forms.under.as_ref().filter(|u| u.item == item).and_then(|u| u.draft.id);
    // Swiped by finger: a bar over the rows would hide them.
    let bars = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
    egui::ScrollArea::horizontal().id_salt(("form_linked", item)).scroll_bar_visibility(bars).show(ui, |ui| {
        egui::Grid::new(("form_linked_grid", item)).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
            if !shown.is_empty() {
                for f in &columns {
                    ui.label(RichText::new(label_of(f)).small().color(t.text_dim));
                }
                ui.end_row();
            }
            for (r, id, cells) in &shown {
                for c in cells {
                    let c: String = c.chars().take(40).collect();
                    ui.label(if open == Some(*id) { RichText::new(c).strong() } else { RichText::new(c) });
                }
                if ui.small_button(tl!("Edit")).clicked() {
                    edit = Some(*r);
                }
                if ui.small_button("✕").on_hover_text(tl!("Delete (Undo brings it back)")).clicked() {
                    gone = Some(*r);
                }
                ui.end_row();
            }
        });
    });
    if count > shown.len() {
        ui.label(RichText::new(format!("… +{}", count - shown.len())).small());
    }
    if let Some(r) = gone {
        app.ui.forms.under = None;
        let mut p = l.source.params();
        p["row"] = json!(r);
        if let Err(e) = app.run_by_user("form.delete", p) {
            app.session.notify(e, true);
        }
        return;
    }
    if let Some(r) = edit
        && settle_under(app, form)
    {
        let draft = data(app, &l.source).and_then(|ds| draft_of(ds, r));
        app.ui.forms.under = draft.map(|draft| Under { item, draft });
    }
    if let Some(mut u) = app.ui.forms.under.take() {
        if u.item != item {
            app.ui.forms.under = Some(u);
        } else {
            let (mut done, mut cancel) = (false, false);
            egui::Frame::NONE
                .fill(t.pane)
                .stroke(egui::Stroke::new(1.0, t.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    if let Some(e) = u.draft.error.as_ref().filter(|_| u.draft.wrong.is_empty()) {
                        ui.colored_label(t.red, e);
                    }
                    ui.push_id("under", |ui| record(app, ui, t, &sub, &mut u.draft, true));
                    ui.horizontal(|ui| {
                        done = ui.button(RichText::new(tl!("Done")).strong()).clicked();
                        cancel = ui.button(tl!("Cancel")).clicked();
                    });
                });
            if !cancel {
                app.ui.forms.under = Some(u);
            }
            if done {
                settle_under(app, form);
            }
        }
    }
    if ui.button(crate::i18n::fmt("Add to {title}", &[("title", title)])).clicked() {
        // Linked by the record's key: it is saved first, so there is one.
        if !saved || app.ui.forms.draft.as_ref().is_some_and(Draft::changed) {
            if !settle(app, form) {
                return;
            }
        } else if !settle_under(app, form) {
            return;
        }
        let key = app.ui.forms.draft.as_ref().map(|d| value(d, &l.parent)).unwrap_or_default();
        if key.trim().is_empty() {
            app.session.notify(crate::i18n::fmt("Fill in {field} first: it links them", &[("field", &l.parent)]), true);
            return;
        }
        app.ui.forms.under = Some(Under { item, draft: blank(app, &sub, true) });
    }
}

/// A cell as a list shows it.
fn said(v: &Cell) -> String {
    match v {
        Cell::Bool(true) => tl!("Yes").to_string(),
        Cell::Bool(false) => tl!("No").to_string(),
        v => text_of(v),
    }
}

// ---------------------------------------------------------------------------------------------
// Design.

/// Design: the form's items, dragged into order, and the chosen one's settings.
fn design(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, i: usize, mut form: Form) {
    let was = form.clone();
    let mut remove = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let l = ui.label(tl!("Name"));
        ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(150.0)).labelled_by(l.id);
        ui.label(tl!("Records of"));
        source_pick(app, ui, "form_source", &mut form.source);
        ui.checkbox(&mut form.two, tl!("Two columns"));
        let sure = app.ui.forms.removing;
        let text = if sure { RichText::new(tl!("Delete It")).color(t.red) } else { RichText::new(tl!("Delete Form")) };
        if ui.button(text).on_hover_text(tl!("Only the form: its records stay in their layer")).clicked() {
            remove = sure;
            app.ui.forms.removing = !sure;
        }
        if sure && ui.button(tl!("Keep")).clicked() {
            app.ui.forms.removing = false;
        }
    });
    if remove {
        app.ui.forms.forms.remove(i);
        show_form(app, 0);
        return;
    }
    add_menu(app, ui, &mut form);
    ui.separator();
    let wide = ui.available_width() > 620.0;
    if wide {
        ui.columns(2, |c| {
            if let [a, b] = c {
                items(app, a, t, &mut form);
                settings(app, b, t, &mut form);
            }
        });
    } else {
        egui::ScrollArea::vertical().id_salt("form_design").show(ui, |ui| {
            items(app, ui, t, &mut form);
            ui.separator();
            settings(app, ui, t, &mut form);
        });
    }
    if form != was {
        if form.source != was.source {
            app.ui.forms.draft = None;
        }
        if let Some(f) = app.ui.forms.forms.get_mut(i) {
            *f = form;
        }
    }
}

fn source_pick(app: &RustGisApp, ui: &mut Ui, id: &str, s: &mut Source) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(s.name.as_str())
        .width(150.0)
        .show_ui(ui, |ui| {
            for o in sources(app) {
                let name = if o.table { crate::i18n::fmt("{name} (table)", &[("name", &o.name)]) } else { o.name.clone() };
                ui.selectable_value(s, o, name);
            }
        })
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Records of")));
}

/// Add ▾: a field not on the form yet, a new one, a section, a note, linked records.
fn add_menu(app: &mut RustGisApp, ui: &mut Ui, form: &mut Form) {
    let fields: Vec<String> = data(app, &form.source).map(|d| d.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
    let has = |n: &str| form.items.iter().any(|i| matches!(i, Item::Field(f) if f.field.eq_ignore_ascii_case(n)));
    let left: Vec<String> = fields.into_iter().filter(|n| !has(n)).collect();
    let mut add = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        ui.menu_button(tl!("Add Field ▾"), |ui| {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for n in &left {
                    if ui.button(n).clicked() {
                        add = Some(Item::Field(FieldItem { field: n.clone(), ..FieldItem::default() }));
                        ui.close();
                    }
                }
            });
            if left.is_empty() {
                ui.label(tl!("All its fields are on the form."));
            }
        });
        let kinds = [("Text", "text"), ("Number", "double"), ("Whole Number", "long"), ("Date", "date"), ("Yes or No", "boolean")];
        ui.menu_button(tl!("New Field ▾"), |ui| {
            let (name, kind) = &mut app.ui.forms.new_field;
            let l = ui.label(tl!("Name (letters, digits and _)"));
            ui.add(egui::TextEdit::singleline(name).desired_width(160.0)).labelled_by(l.id);
            for (k, (label, _)) in kinds.iter().enumerate() {
                ui.radio_value(kind, k, tl!(*label));
            }
            let (name, ty) = (name.trim().to_string(), kinds.get(*kind).map_or("text", |k| k.1));
            if ui.add_enabled(!name.is_empty(), egui::Button::new(tl!("Add"))).clicked() {
                let mut p = form.source.params();
                p["name"] = json!(name);
                p["type"] = json!(ty);
                match app.run_by_user("edit.addField", p) {
                    Ok(_) => {
                        add = Some(Item::Field(FieldItem { field: name, ..FieldItem::default() }));
                        app.ui.forms.new_field.0.clear();
                        app.ui.forms.draft = None;
                    }
                    Err(e) => app.session.notify(e, true),
                }
                ui.close();
            }
        });
        if ui.button(tl!("Section")).clicked() {
            add = Some(Item::Section(tl!("Section").to_string()));
        }
        if ui.button(tl!("Note")).clicked() {
            add = Some(Item::Note(tl!("Note").to_string()));
        }
        if ui
            .button(tl!("Linked Records"))
            .on_hover_text(tl!("Records of another table that belong to this one, as a household's members"))
            .clicked()
        {
            add = Some(Item::Linked(Linked::default()));
        }
    });
    if let Some(item) = add {
        // After the one chosen, else at the end.
        let at = app.ui.forms.item.map_or(form.items.len(), |i| (i + 1).min(form.items.len()));
        form.items.insert(at, item);
        app.ui.forms.item = Some(at);
    }
}

fn item_name(i: &Item) -> String {
    match i {
        Item::Section(s) => s.clone(),
        Item::Note(s) | Item::Told { text: s, .. } => s.chars().take(60).collect(),
        Item::Field(f) => label_of(f).to_string(),
        Item::Linked(l) => {
            let n = if l.title.is_empty() { &l.source.name } else { &l.title };
            crate::i18n::fmt("Linked: {name}", &[("name", n)])
        }
    }
}

/// The items top to bottom: ≡ drags one to its place, a click sets it up.
fn items(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &mut Form) {
    let mut rects = Vec::new();
    let mut remove = None;
    egui::ScrollArea::vertical().id_salt("form_items").show(ui, |ui| {
        for (i, item) in form.items.iter().enumerate() {
            let r = ui.horizontal(|ui| {
                let grip =
                    ui.add(egui::Label::new(RichText::new("≡").size(16.0).color(t.text_dim)).selectable(false).sense(egui::Sense::drag()));
                if grip.hovered() || grip.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if grip.drag_started() {
                    app.ui.forms.dragged = Some(i);
                    app.ui.forms.item = Some(i);
                }
                let text = RichText::new(item_name(item));
                let text = if matches!(item, Item::Section(_)) { text.strong().color(t.accent) } else { text };
                if ui.selectable_label(app.ui.forms.item == Some(i), text).clicked() {
                    app.ui.forms.item = Some(i);
                }
                if let Item::Field(f) = item {
                    if f.required {
                        ui.label(RichText::new("*").color(t.red));
                    }
                    ui.label(RichText::new(&f.field).small().color(t.text_dim));
                }
                if ui.small_button("✕").on_hover_text(tl!("Take off the form (the field and its values stay)")).clicked() {
                    remove = Some(i);
                }
            });
            rects.push(r.response.rect);
        }
    });
    if let Some(i) = remove {
        form.items.remove(i);
        app.ui.forms.item = None;
        return;
    }
    // Dragged past the middle of another, it takes its place.
    if let Some(from) = app.ui.forms.dragged {
        if !ui.input(|i| i.pointer.primary_down()) {
            app.ui.forms.dragged = None;
        } else if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let to = rects.iter().filter(|r| r.center().y < p.y).count();
            let to = if to > from { to - 1 } else { to };
            if to != from && from < form.items.len() && to < form.items.len() {
                let item = form.items.remove(from);
                form.items.insert(to, item);
                app.ui.forms.dragged = Some(to);
                app.ui.forms.item = Some(to);
            }
        }
    }
}

/// The chosen item's settings.
fn settings(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &mut Form) {
    let source = form.source.clone();
    let names: Vec<String> = data(app, &source).map(|d| d.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
    let at = app.ui.forms.item;
    let Some(item) = at.and_then(|i| form.items.get_mut(i)) else {
        ui.label(RichText::new(tl!("Click an item to set it up; drag ≡ to move it.")).color(t.text_dim));
        return;
    };
    let line = |ui: &mut Ui, label: &str, v: &mut String| {
        let l = ui.label(label);
        ui.add(egui::TextEdit::singleline(v).desired_width(220.0)).labelled_by(l.id);
        ui.end_row();
    };
    let pick = |ui: &mut Ui, id: (&str, Option<usize>), name: &str, names: &[String], v: &mut String, none: bool| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(v.as_str())
            .width(150.0)
            .show_ui(ui, |ui| {
                if none {
                    ui.selectable_value(v, String::new(), tl!("Always"));
                }
                for n in names {
                    ui.selectable_value(v, n.clone(), n);
                }
            })
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name));
    };
    egui::Grid::new(("form_item", at)).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| match item {
        Item::Section(s) => line(ui, tl!("Title"), s),
        Item::Told { text, relevant } => {
            let l = ui.label(tl!("Note"));
            ui.add(egui::TextEdit::multiline(text).desired_rows(3).desired_width(220.0)).labelled_by(l.id);
            ui.end_row();
            line(ui, tl!("Show when"), relevant);
        }
        Item::Note(s) => {
            let l = ui.label(tl!("Note"));
            ui.add(egui::TextEdit::multiline(s).desired_rows(3).desired_width(220.0)).labelled_by(l.id);
            ui.end_row();
        }
        Item::Field(f) => {
            line(ui, tl!("Label"), &mut f.label);
            line(ui, tl!("Second label"), &mut f.second);
            ui.label(tl!("Fill in"));
            egui::ComboBox::from_id_salt(("form_fill_as", at))
                .selected_text(tl!(f.fill.label()))
                .width(150.0)
                .show_ui(ui, |ui| {
                    for k in Fill::ALL {
                        ui.selectable_value(&mut f.fill, k, tl!(k.label()));
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Fill in")));
            ui.end_row();
            if !f.list.is_empty() {
                ui.label(tl!("Choices"));
                let n = form.lists.get(&f.list).map_or(0, Vec::len).to_string();
                ui.label(crate::i18n::fmt("{list} ({n})", &[("list", &f.list), ("n", &n)]));
                ui.end_row();
            } else if matches!(f.fill, Fill::Choices | Fill::Multiple) {
                let l = ui.label(tl!("Choices")).on_hover_text(tl!("One a line"));
                // Kept as typed while it has the keyboard: a line being started is empty.
                let key = egui::Id::unique(("form_choices", at));
                let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| f.choices.join("\n"));
                let r = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(4).desired_width(220.0)).labelled_by(l.id);
                if r.changed() {
                    f.choices = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).take(500).collect();
                }
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(key, text));
                } else {
                    ui.data_mut(|d| d.remove::<String>(key));
                }
                ui.end_row();
            }
            line(ui, tl!("Hint"), &mut f.hint);
            ui.label("");
            ui.checkbox(&mut f.required, tl!("Needed"));
            ui.end_row();
            ui.label(tl!("Show when"));
            pick(ui, ("form_when", at), tl!("Show when"), &names, &mut f.when, true);
            ui.end_row();
            if !f.when.is_empty() {
                line(ui, tl!("is"), &mut f.is);
            }
            if f.fill == Fill::Calculated {
                line(ui, tl!("Calculation"), &mut f.calc);
            }
            let l = ui.label(tl!("Asked if")).on_hover_text(tl!("A rule as in KoBo: ${age} >= 15 and selected(${work}, 'farm')"));
            ui.add(egui::TextEdit::singleline(&mut f.relevant).desired_width(220.0).hint_text("${age} >= 15")).labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tl!("Allowed if")).on_hover_text(tl!("What the answer may be; . is the answer"));
            ui.add(egui::TextEdit::singleline(&mut f.constraint).desired_width(220.0).hint_text(". >= 0 and . <= 120")).labelled_by(l.id);
            ui.end_row();
            if !f.constraint.is_empty() {
                line(ui, tl!("Else say"), &mut f.message);
            }
            for rule in [&f.relevant, &f.constraint, &f.calc] {
                if !rule.is_empty()
                    && let Err(e) = xpath::names(rule)
                {
                    ui.label("");
                    ui.label(RichText::new(e).color(t.amber));
                    ui.end_row();
                }
            }
        }
        Item::Linked(l) => {
            line(ui, tl!("Title"), &mut l.title);
            ui.label(tl!("Records of"));
            source_pick(app, ui, "form_linked_source", &mut l.source);
            ui.end_row();
            let theirs: Vec<String> = data(app, &l.source).map(|d| d.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
            ui.label(tl!("Their key field"));
            pick(ui, ("form_key", at), tl!("Their key field"), &theirs, &mut l.key, false);
            ui.end_row();
            ui.label(tl!("This form's field"));
            pick(ui, ("form_parent", at), tl!("This form's field"), &names, &mut l.parent, false);
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_engine::cmd::forms::next_after;

    #[test]
    fn the_next_number_keeps_its_form() {
        assert_eq!(next_after("HH-009").as_deref(), Some("HH-010"));
        assert_eq!(next_after("99").as_deref(), Some("100"));
        assert_eq!((next_after("ខេត្ត7").as_deref(), next_after("none")), (Some("ខេត្ត8"), None));
    }

    /// The survey filled in as a person does: looked through, changed, a household added with a
    /// member, and one deleted.
    #[test]
    fn a_survey_is_filled_in() {
        let mut app = RustGisApp::with_sample();
        sample(&mut app).unwrap();
        let form = app.ui.forms.forms[0].clone();
        let people = app.ui.forms.forms[1].source.clone();
        let count = |app: &RustGisApp, s: &Source| data(app, s).unwrap().features.len();
        let set = |app: &mut RustGisApp, field: &str, v: &str| set_value(app.ui.forms.draft.as_mut().unwrap(), field, v.into());
        go(&mut app, &form, 0);
        assert_eq!(value(app.ui.forms.draft.as_ref().unwrap(), "hh_id"), "HH-001");
        // Changed, then on to the next: it is saved on the way.
        set(&mut app, "land_ha", "2,5");
        go(&mut app, &form, 1);
        let ds = data(&app, &form.source).unwrap();
        assert_eq!(text_of(ds.features.value(0, ds.field_index("land_ha").unwrap())), "2.5");
        assert_eq!(value(app.ui.forms.draft.as_ref().unwrap(), "hh_id"), "HH-002");
        // A mistake keeps it here, said at its field.
        set(&mut app, "land_ha", "much");
        go(&mut app, &form, 2);
        let d = app.ui.forms.draft.as_ref().unwrap();
        assert_eq!((value(d, "hh_id").as_str(), d.wrong.as_str(), d.error.is_some()), ("HH-002", "land_ha", true));
        set(&mut app, "land_ha", "1");
        set(&mut app, "head_name", "");
        assert!(!settle(&mut app, &form), "a needed field is empty");
        set(&mut app, "head_name", "Example 2");
        assert!(settle(&mut app, &form));
        // A new household: its number follows, and it needs a place.
        app.ui.forms.draft = Some(blank(&app, &form, false));
        assert_eq!(value(app.ui.forms.draft.as_ref().unwrap(), "hh_id"), "HH-004");
        set(&mut app, "head_name", "New");
        assert!(!settle(&mut app, &form), "no place yet");
        app.ui.forms.draft.as_mut().unwrap().place = Some((104.5, 11.4));
        assert!(settle(&mut app, &form));
        assert_eq!(count(&app, &form.source), 4);
        // A member of it, linked by its key.
        let at = form.items.iter().position(|i| matches!(i, Item::Linked(_))).unwrap();
        let Item::Linked(l) = form.items[at].clone() else { panic!("linked") };
        let mut draft = blank(&app, &under_form(&app, &l), true);
        set_value(&mut draft, "name", "Baby".into());
        set_value(&mut draft, "age", "1".into());
        app.ui.forms.under = Some(Under { item: at, draft });
        assert!(settle(&mut app, &form));
        let ds = data(&app, &people).unwrap();
        assert_eq!(text_of(ds.features.value(5, ds.field_index("hh_id").unwrap())), "HH-004");
        // A yes is the choice Yes, not a word beside it.
        let ds = data(&app, &form.source).unwrap();
        assert_eq!(draft_of(ds, 0).unwrap().values["toilet"], "true");
        // Another household tapped on the map is shown; a record not saved yet stays.
        follow_map(&mut app, &form);
        rustgis_engine::cmd::select::clear(&mut app.session);
        let id = app.session.map().layer_by_name(&form.source.name).unwrap().id;
        rustgis_engine::cmd::select::set(&mut app.session, id, vec![1], rustgis_engine::cmd::select::Mode::New);
        assert_eq!(offered(&app), Some((form.source.name.clone(), 1)));
        follow_map(&mut app, &form);
        assert_eq!(value(app.ui.forms.draft.as_ref().unwrap(), "hh_id"), "HH-002");
        open_for(&mut app, &form.source.name, 2);
        assert_eq!(value(app.ui.forms.draft.as_ref().unwrap(), "hh_id"), "HH-003");
        assert!(crate::doctabs::shows(&app, crate::doctabs::Doc::Form));
        app.ui.forms.on_phone = true;
        assert!(offered(&app).is_none(), "its form is up");
        app.ui.forms.on_phone = false;
        // Searched for, then deleted with its member.
        app.ui.forms.search = "new".into();
        let found = rows(&mut app, &form);
        assert_eq!(found, [3]);
        delete(&mut app, &form, 3, Some(0), &found);
        assert_eq!((count(&app, &form.source), count(&app, &people)), (3, 5));
        // Kept with the project.
        keep_in_project(&mut app);
        let before = app.ui.forms.forms.clone();
        follow_project(&mut app);
        assert_eq!(app.ui.forms.forms, before);
    }

    /// A form from KoBo is filled in by its own rules: what is asked, allowed, offered and worked
    /// out.
    #[test]
    fn a_kobo_form_is_filled_in() {
        use egui_kittest::kittest::Queryable;
        let mut app = RustGisApp::with_sample();
        let survey: &[&[&str]] = &[
            &["type", "name", "label", "required", "relevant", "constraint", "constraint_message", "choice_filter", "calculation"],
            &["today", "day", "", "", "", "", "", "", ""],
            &["select_one prov", "province", "Province", "true", "", "", "", "", ""],
            &["select_one dist", "district", "District", "", "", "", "", "prov=${province}", ""],
            &["integer", "age", "Age", "true", "", ". &gt;= 15", "Adults only", "", ""],
            &["select_multiple crop", "crops", "Crops", "", "${age} &gt; 20", "", "", "", ""],
            &["begin_repeat", "member", "Members of ${province}", "", "", "", "", "", ""],
            &["integer", "m_age", "Age", "", "", "", "", "", ""],
            &["calculate", "older", "", "", "", "", "", "", "${m_age} - ${age}"],
            &["end_repeat", "", "", "", "", "", "", "", ""],
            &["calculate", "total", "", "", "", "", "", "", "sum(${m_age}) + count(${member})"],
        ];
        let choices: &[&[&str]] = &[
            &["list_name", "name", "label", "prov"],
            &["prov", "p1", "Kampot", ""],
            &["prov", "p2", "Takeo", ""],
            &["dist", "d1", "Chhouk", "p1"],
            &["dist", "d2", "Bati", "p2"],
            &["crop", "rice", "Rice", ""],
            &["crop", "corn", "Corn", ""],
        ];
        let file = rustgis_engine::data::sheets::xlsx(&[("survey", survey), ("choices", choices)]);
        app.open_picked(&format!("{}Farms.xlsx", crate::XLSFORM_PICK), &file).unwrap();
        let form = app.ui.forms.forms[0].clone();
        assert_eq!((form.name.as_str(), form.source.table, app.ui.forms.forms.len()), ("Farms", true, 2));
        let set = |app: &mut RustGisApp, field: &str, v: &str| set_value(app.ui.forms.draft.as_mut().unwrap(), field, v.into());
        let get = |app: &RustGisApp, field: &str| value(app.ui.forms.draft.as_ref().unwrap(), field);
        let field =
            |n: &str| form.items.iter().find_map(|i| if let Item::Field(f) = i { Some(f).filter(|f| f.field == n) } else { None }).unwrap();
        app.ui.forms.draft = Some(blank(&app, &form, false));
        assert_eq!((get(&app, "record_id").as_str(), get(&app, "day").len()), ("R-001", 10));
        // Answers picked for a form are one, filled in and summed up.
        let main: &[&[&str]] = &[&["kind", "_id", "_uuid"], &["a", "1", "x"], &["a", "2", "y"], &["b", "3", "z"], &["b", "4", "w"]];
        let answers = rustgis_engine::data::sheets::xlsx(&[("Data", main)]);
        app.open_picked(&format!("{}Data_2024.xlsx", crate::XLSFORM_PICK), &answers).unwrap();
        assert_eq!((app.ui.forms.failed.as_str(), app.ui.forms.summary, app.ui.forms.forms.len()), ("", true, 3));
        assert_eq!(data(&app, &app.ui.forms.forms[2].source).unwrap().features.len(), 4);
        app.ui.forms.forms.pop();
        (app.ui.forms.active, app.ui.forms.summary) = (0, false);
        app.ui.forms.draft = Some(blank(&app, &form, false));
        // What isn't a form is said over the form, which stays.
        app.open_picked(&format!("{}x.xlsx", crate::XLSFORM_PICK), b"nothing").unwrap();
        assert!(app.ui.forms.failed.starts_with("x.xlsx: ") && app.ui.forms.forms.len() == 2);
        app.ui.forms.failed.clear();
        // The districts of the province picked.
        let offered = |app: &RustGisApp| {
            list_of(app, &form, field("district"), app.ui.forms.draft.as_ref().unwrap(), false).into_iter().map(|c| c.1).collect::<Vec<_>>()
        };
        assert!(offered(&app).is_empty());
        set(&mut app, "province", "p2");
        assert_eq!(offered(&app), ["Bati"]);
        set(&mut app, "district", "d2");
        // Too young, said in the form's words.
        set(&mut app, "age", "12");
        assert!(!settle(&mut app, &form));
        assert!(app.ui.forms.draft.as_ref().unwrap().error.as_ref().unwrap().contains("Adults only"));
        // Crops are asked over 20, and are no answer when they aren't.
        set(&mut app, "age", "30");
        set(&mut app, "crops", "rice corn");
        assert!(Asked::new(&app, &form, app.ui.forms.draft.as_ref().unwrap(), false).field(field("crops")));
        assert!(settle(&mut app, &form));
        assert_eq!((get(&app, "crops").as_str(), get(&app, "total").as_str()), ("rice corn", "0"));
        assert_eq!(shown_value(&form, field("crops"), "rice corn"), "Rice, Corn");
        set(&mut app, "age", "18");
        assert!(settle(&mut app, &form));
        assert_eq!(get(&app, "crops"), "");
        // Members, each worked out from its household; the household's total from them.
        let item = form.items.iter().position(|i| matches!(i, Item::Linked(_))).unwrap();
        let Item::Linked(l) = form.items[item].clone() else { panic!("linked") };
        for age in ["40", "7"] {
            let mut draft = blank(&app, &under_form(&app, &l), true);
            set_value(&mut draft, "m_age", age.into());
            app.ui.forms.under = Some(Under { item, draft });
            assert!(settle(&mut app, &form));
        }
        let ds = data(&app, &l.source).unwrap();
        assert_eq!(text_of(ds.features.value(0, ds.field_index("older").unwrap())), "22");
        let mut d = app.ui.forms.draft.clone().unwrap();
        work_out(&app, &form, &mut d, false, false);
        assert_eq!(value(&d, "total"), "49");
        assert_eq!(Asked::new(&app, &form, &d, false).told("In ${province}."), "In Takeo.");
        // The next one's number follows. The forms are kept with the project as they are.
        assert_eq!(value(&blank(&app, &form, false), "record_id"), "R-002");
        keep_in_project(&mut app);
        let before = app.ui.forms.forms.clone();
        follow_project(&mut app);
        assert_eq!(app.ui.forms.forms, before);
        // Its answers from KoBo, beside those filled in here.
        let main: &[&[&str]] = &[&["province", "district", "age", "crops", "_id", "_index"], &["p1", "d1", "50", "corn", "9001", "1"]];
        let member: &[&[&str]] = &[&["m_age", "_parent_index"], &["12", "1"]];
        let file = rustgis_engine::data::sheets::xlsx(&[("Farms", main), ("member", member)]);
        app.open_picked(&format!("{}Farms.xlsx", crate::ANSWERS_PICK), &file).unwrap();
        assert_eq!(app.ui.forms.failed, "");
        assert!(app.ui.forms.summary, "summed up at once");
        app.ui.forms.summary = false;
        assert_eq!((data(&app, &form.source).unwrap().features.len(), data(&app, &l.source).unwrap().features.len()), (2, 3));
        assert_eq!(value(&blank(&app, &form, false), "record_id"), "R-002");
        app.ui.forms.draft = None;
        // It draws, filled in, designed and summed up.
        for width in [1000.0, 380.0] {
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(width, 760.0)).build_ui_state(
                move |ui, app: &mut RustGisApp| {
                    if !fonts {
                        crate::theme::install_fonts(ui.ctx(), &[], None);
                        fonts = true;
                        return;
                    }
                    for f in app.ui.forms.forms.iter_mut().flat_map(|f| &mut f.items) {
                        if let Item::Field(f) = f {
                            f.second.retain(|c| c.is_ascii());
                        }
                    }
                    show(app, ui);
                },
                app,
            );
            h.run_steps(4);
            assert_eq!(value(h.state().ui.forms.draft.as_ref().unwrap(), "record_id"), "R-001");
            h.state_mut().ui.forms.design = true;
            for i in 0..form.items.len() {
                h.state_mut().ui.forms.item = Some(i);
                h.run_steps(2);
            }
            (h.state_mut().ui.forms.design, h.state_mut().ui.forms.summary) = (false, true);
            h.run_steps(3);
            h.state_mut().ui.forms.summary = false;
            // Typed over after a mistake was said: what is typed goes on when the error line goes.
            let d = h.state_mut().ui.forms.draft.as_mut().unwrap();
            (d.error, d.wrong) = (Some("Adults only".into()), "age".into());
            h.run_steps(2);
            let age = |h: &egui_kittest::Harness<'_, RustGisApp>| value(h.state().ui.forms.draft.as_ref().unwrap(), "age");
            h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Age").click();
            h.run_steps(2);
            let was = age(&h);
            h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Age").type_text("4");
            h.run_steps(2);
            assert!(h.state().ui.forms.draft.as_ref().unwrap().error.is_none());
            h.event(egui::Event::Text("5".into()));
            h.run_steps(2);
            assert_eq!(age(&h).len(), was.len() + 2, "{was} then {}", age(&h));
            h.state_mut().ui.forms.draft = None;
            app = std::mem::replace(h.state_mut(), RustGisApp::with_sample());
        }
    }

    /// Both views draw, wide and narrow, with every kind of item.
    #[test]
    fn the_tab_draws() {
        for width in [1000.0, 380.0] {
            let mut app = RustGisApp::with_sample();
            sample(&mut app).unwrap();
            app.ui.forms.on_phone = width < 500.0;
            app.ui.forms.forms[0].items.push(Item::Note("Thank them.".into()));
            // The tests' fonts have no Khmer: its labels without it.
            let plain = |t: &mut String| t.retain(|c| c.is_ascii());
            for i in app.ui.forms.forms.iter_mut().flat_map(|f| &mut f.items) {
                match i {
                    Item::Section(t) => plain(t),
                    Item::Field(f) => plain(&mut f.second),
                    Item::Linked(l) => plain(&mut l.title),
                    _ => {}
                }
            }
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(width, 760.0)).build_ui_state(
                move |ui, app: &mut RustGisApp| {
                    if !fonts {
                        crate::theme::install_fonts(ui.ctx(), &[], None);
                        fonts = true;
                        return;
                    }
                    if app.ui.forms.on_phone { phone(app, ui) } else { show(app, ui) }
                },
                app,
            );
            h.run_steps(4);
            assert_eq!(value(h.state().ui.forms.draft.as_ref().unwrap(), "hh_id"), "HH-001");
            let item = h.state().ui.forms.forms[0].items.iter().position(|i| matches!(i, Item::Linked(_))).unwrap();
            let l = h.state().ui.forms.forms[0].items[item].clone();
            let Item::Linked(l) = l else { panic!("linked") };
            let sub = under_form(h.state(), &l);
            let draft = blank(h.state(), &sub, true);
            h.state_mut().ui.forms.under = Some(Under { item, draft });
            h.run_steps(2);
            assert!(h.state().ui.forms.under.is_some());
            h.state_mut().ui.forms.under = None;
            h.state_mut().ui.forms.design = true;
            for i in 0..h.state().ui.forms.forms[0].items.len() {
                h.state_mut().ui.forms.item = Some(i);
                h.run_steps(2);
            }
        }
    }
}
