//! A survey summed up and checked, in the form's place: how many records there are by village or by
//! who sent them, what is missing or looks wrong (a click opens the record), and what was answered.

use std::collections::{BTreeMap, HashMap};

use egui::{RichText, Ui, vec2};
use rustgis_engine::data::{Dataset, FieldType};

use crate::RustGisApp;
use crate::formview::{self, Asked, Draft, FieldItem, Fill, Form, Item, label_of, shown_value};
use crate::i18n::fmt;
use crate::theme::Tokens;

/// The most records read: a survey larger than this is summed up in the Dashboard.
const MAX_RECORDS: usize = 20_000;
/// The most lines shown of the groups and of the checks.
const MAX_LINES: usize = 300;
/// The fewest numbers a usual range is told from.
const FEWEST: usize = 8;
/// "By" who sent the record, beside the fields.
const SENDER: &str = "\u{1}sender";

#[derive(Default)]
pub struct State {
    by: String,
    /// What it was worked out for (form, project, its state, and by what) and what came out.
    made: Option<((usize, u64, u64, String), Summary)>,
}

#[derive(Default)]
pub(crate) struct Summary {
    records: usize,
    linked: Vec<(String, usize)>,
    first: String,
    last: String,
    groups: Vec<Group>,
    pub(crate) checks: Vec<Check>,
    /// Looked at and left as they are.
    pub(crate) left: Vec<Check>,
    answers: Vec<Answer>,
}

struct Group {
    name: String,
    records: usize,
    /// Of the questions asked, those with no answer.
    asked: usize,
    blank: usize,
    checks: usize,
    last: String,
}

/// What is looked at again, and what is wrong with it.
#[derive(Clone)]
pub(crate) struct Check {
    pub row: usize,
    pub key: String,
    pub field: String,
    pub what: String,
    pub kind: Wrong,
    /// The answer, or the place, it is about.
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Wrong {
    Missing,
    NotAllowed,
    Unusual,
    Number,
    Place,
    Blank,
    Linked,
}

impl Wrong {
    pub const ALL: [Wrong; 7] =
        [Wrong::Missing, Wrong::NotAllowed, Wrong::Unusual, Wrong::Number, Wrong::Place, Wrong::Linked, Wrong::Blank];

    pub fn label(self) -> &'static str {
        match self {
            Wrong::Missing => "No answer",
            Wrong::NotAllowed => "Not allowed",
            Wrong::Unusual => "Unusual",
            Wrong::Number => "Record number",
            Wrong::Place => "Place on the map",
            Wrong::Blank => "Nothing filled in",
            Wrong::Linked => "Linked records",
        }
    }
}

impl Check {
    /// Names it for the notes: another answer in its place is looked at again.
    pub fn mark(&self) -> String {
        rustgis_engine::cmd::clean::mark(&[&self.key, &self.field, &format!("{:?}", self.kind), &self.value])
    }
}

struct Answer {
    label: String,
    asked: usize,
    given: usize,
    of: Kind,
}

enum Kind {
    Choices(Vec<(String, usize)>),
    /// Least, middle, mean and greatest.
    Numbers([f64; 4]),
    Text,
}

fn fields(form: &Form) -> impl Iterator<Item = &FieldItem> {
    form.items.iter().filter_map(|i| if let Item::Field(f) = i { Some(f) } else { None })
}

/// The fields records are counted by: those picked from a list, and short texts.
fn by_fields<'a>(form: &'a Form, ds: &Dataset) -> Vec<&'a FieldItem> {
    fields(form)
        .filter(|f| match f.fill {
            Fill::Choices => true,
            Fill::Auto => matches!(formview::type_of(ds, &f.field), Some(FieldType::Text | FieldType::Date | FieldType::Boolean)),
            _ => false,
        })
        .collect()
}

/// The first field that names a place, from the smallest; else the first picked from a list.
fn usual_by(form: &Form, ds: &Dataset) -> String {
    let all = by_fields(form, ds);
    let is = |w: &str, whole: bool| {
        all.iter()
            .find(|f| {
                [f.field.to_lowercase(), label_of(f).to_lowercase()].iter().any(|t| if whole { t.trim() == w } else { t.contains(w) })
            })
            .map(|f| f.field.clone())
    };
    let words = ["village", "phum", "ភូមិ", "commune", "khum", "ឃុំ", "district", "ស្រុក", "province", "ខេត្ត"];
    // One called just that first: a district asked for each province is blank in the others.
    words
        .iter()
        .find_map(|w| is(w, true))
        .or_else(|| words.iter().find_map(|w| is(w, false)))
        .or_else(|| all.iter().find(|f| f.fill == Fill::Choices).or(all.first()).map(|f| f.field.clone()))
        .unwrap_or_default()
}

fn number(t: &str) -> Option<f64> {
    t.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

fn short(n: f64) -> String {
    let t = format!("{n:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The range most of `all` are in: three times the middle half's width past it on each side. None
/// for too few, or where half are the same.
fn usual(mut all: Vec<f64>) -> Option<(f64, f64)> {
    if all.len() < FEWEST {
        return None;
    }
    all.sort_by(f64::total_cmp);
    let at = |q: f64| all.get((q * (all.len() - 1) as f64).round() as usize).copied();
    let (a, b) = (at(0.25)?, at(0.75)?);
    let w = b - a;
    (w > 0.0).then_some((a - 3.0 * w, b + 3.0 * w))
}

/// How a value outside the usual is said.
fn unusual(label: &str, v: f64, all: &[f64]) -> String {
    let mut sorted = all.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.get(sorted.len() / 2).copied().unwrap_or_default();
    fmt("{field}: {value} is unusual (the middle one is {middle})", &[("field", label), ("value", &short(v)), ("middle", &short(middle))])
}

fn sum_up(app: &RustGisApp, form: &Form, by: &str) -> Summary {
    let Some(ds) = formview::data(app, &form.source) else { return Summary::default() };
    let mut out = Summary { records: ds.features.len(), ..Summary::default() };
    let key = crate::surveyshare::number_of(form).map(str::to_string).unwrap_or_default();
    let drafts: Vec<Draft> = (0..ds.features.len().min(MAX_RECORDS)).filter_map(|r| formview::draft_of(ds, r)).collect();
    let name = |r: usize, d: &Draft| {
        let k = formview::value(d, &key);
        if k.trim().is_empty() { fmt("Record {n}", &[("n", &(r + 1).to_string())]) } else { k }
    };
    let senders = if by == SENDER { crate::surveyshare::senders(app, form) } else { BTreeMap::new() };
    let by_field = fields(form).find(|f| f.field.eq_ignore_ascii_case(by));
    let day = fields(form).find(|f| {
        matches!(formview::type_of(ds, &f.field), Some(FieldType::Date | FieldType::DateTime)) && (f.hidden || f.fill == Fill::Auto)
    });
    let asked: Vec<&FieldItem> = fields(form).filter(|f| !f.hidden).collect();
    // For each question, whether each record was asked it, and its answer.
    let mut answers: Vec<Vec<Option<String>>> = vec![Vec::with_capacity(drafts.len()); asked.len()];
    let mut groups: HashMap<String, Group> = HashMap::new();
    let mut group_of: Vec<String> = Vec::with_capacity(drafts.len());
    // Sent with nothing in them.
    let mut blank = std::collections::BTreeSet::new();
    for (r, d) in drafts.iter().enumerate() {
        let ask = Asked::new(app, form, d, false);
        let group = match by_field {
            Some(f) => shown_value(form, f, &formview::value(d, &f.field)),
            None if by == SENDER => {
                senders.get(formview::value(d, &key).trim()).cloned().unwrap_or_else(|| tl!("Filled in here").to_string())
            }
            None => String::new(),
        };
        let date: String = day.map(|f| formview::value(d, &f.field)).unwrap_or_default().chars().take(10).collect();
        if !date.is_empty() {
            if out.first.is_empty() || date < out.first {
                out.first.clone_from(&date);
            }
            if date > out.last {
                out.last.clone_from(&date);
            }
        }
        let nothing = asked
            .iter()
            .all(|f| f.fill == Fill::Calculated || f.field.eq_ignore_ascii_case(&key) || formview::value(d, &f.field).trim().is_empty());
        if nothing && (form.source.table || formview::place_of(app, &form.source, r).is_none()) {
            blank.insert(r);
        }
        let g = groups.entry(group.clone()).or_insert_with(|| Group {
            name: if group.trim().is_empty() { tl!("(no answer)").to_string() } else { group.clone() },
            records: 0,
            asked: 0,
            blank: 0,
            checks: 0,
            last: String::new(),
        });
        group_of.push(group);
        g.records += 1;
        if date > g.last {
            g.last = date;
        }
        for (f, all) in asked.iter().zip(&mut answers) {
            if !ask.field(f) {
                all.push(None);
                continue;
            }
            let v = formview::value(d, &f.field);
            if f.fill != Fill::Calculated {
                g.asked += 1;
                g.blank += usize::from(v.trim().is_empty());
            }
            if v.trim().is_empty() && f.required {
                let what = fmt("{field} has no answer", &[("field", label_of(f))]);
                out.checks.push(Check {
                    row: r,
                    key: name(r, d),
                    field: f.field.clone(),
                    what,
                    kind: Wrong::Missing,
                    value: String::new(),
                });
            } else if !ask.allows(f, &v) {
                let mut what = fmt("{field}: {value} isn't allowed", &[("field", label_of(f)), ("value", &shown_value(form, f, &v))]);
                if !f.message.is_empty() {
                    what = format!("{what}. {}", f.message);
                }
                let (key, field) = (name(r, d), f.field.clone());
                out.checks.push(Check { row: r, key, field, what, kind: Wrong::NotAllowed, value: v.clone() });
            } else if let Some(odd) = ask.not_offered(f, &v) {
                let what =
                    fmt("{field}: {value} isn't one of its choices", &[("field", label_of(f)), ("value", &shown_value(form, f, &odd))]);
                let (key, field) = (name(r, d), f.field.clone());
                out.checks.push(Check { row: r, key, field, what, kind: Wrong::NotAllowed, value: v.clone() });
            }
            all.push(Some(v));
        }
    }
    for (f, all) in asked.iter().zip(&answers) {
        // A text all of whose answers are numbers (what is calculated is kept as text) is one too.
        let given: Vec<(usize, &String)> =
            all.iter().enumerate().filter_map(|(r, v)| Some((r, v.as_ref()?))).filter(|(_, v)| !v.trim().is_empty()).collect();
        let ty = formview::type_of(ds, &f.field);
        let maybe = matches!(ty, Some(FieldType::Integer | FieldType::Double)) || f.fill == Fill::Calculated;
        let numbers: Vec<(usize, f64)> =
            if maybe { given.iter().filter_map(|(r, v)| Some((*r, number(v)?))).collect() } else { Vec::new() };
        if !numbers.is_empty() && numbers.len() == given.len() {
            let just: Vec<f64> = numbers.iter().map(|(_, n)| *n).collect();
            if let Some((a, b)) = usual(just.clone()) {
                for (r, n) in numbers.iter().filter(|(_, n)| *n < a || *n > b) {
                    let Some(d) = drafts.get(*r) else { continue };
                    let (key, what, value) = (name(*r, d), unusual(label_of(f), *n, &just), formview::value(d, &f.field));
                    out.checks.push(Check { row: *r, key, field: f.field.clone(), what, kind: Wrong::Unusual, value });
                }
            }
        }
        if !f.field.eq_ignore_ascii_case(&key) && f.fill != Fill::Photo {
            let kind = kind_of(form, f, ty, &given, &numbers);
            out.answers.push(Answer { label: label_of(f).to_string(), asked: all.iter().flatten().count(), given: given.len(), of: kind });
        }
    }
    same_numbers(&mut out, &drafts, &key);
    if !form.source.table {
        places(app, form, &mut out, &drafts, &group_of, &name);
    }
    under(app, form, &mut out, &drafts, &name);
    out.checks.retain(|c| !blank.contains(&c.row));
    out.checks.sort_by_key(|c| c.row);
    // After what there is something to do about.
    for r in &blank {
        let Some(d) = drafts.get(*r) else { continue };
        let (what, value) = (tl!("Nothing was filled in").into(), String::new());
        out.checks.push(Check { row: *r, key: name(*r, d), field: String::new(), what, kind: Wrong::Blank, value });
    }
    let right = rustgis_engine::cmd::clean::notes(&app.session.project, form.source.table, &form.source.name).right;
    if !right.is_empty() {
        (out.left, out.checks) = std::mem::take(&mut out.checks).into_iter().partition(|c| right.contains(&c.mark()));
    }
    for c in &out.checks {
        if let Some(g) = group_of.get(c.row).and_then(|g| groups.get_mut(g)) {
            g.checks += 1;
        }
    }
    out.groups = groups.into_values().collect();
    out.groups.sort_by(|a, b| b.records.cmp(&a.records).then_with(|| a.name.cmp(&b.name)));
    out
}

fn kind_of(form: &Form, f: &FieldItem, ty: Option<FieldType>, given: &[(usize, &String)], numbers: &[(usize, f64)]) -> Kind {
    if matches!(f.fill, Fill::Choices | Fill::Multiple) || ty == Some(FieldType::Boolean) {
        let mut all: BTreeMap<String, usize> = BTreeMap::new();
        for (_, v) in given {
            let each: Vec<&str> = match f.fill {
                Fill::Multiple if v.contains(';') || f.list.is_empty() => v.split(';').map(str::trim).filter(|t| !t.is_empty()).collect(),
                Fill::Multiple => v.split_whitespace().collect(),
                _ => vec![v.as_str()],
            };
            for one in each {
                let n = match (ty, one) {
                    (Some(FieldType::Boolean), "true") => tl!("Yes").to_string(),
                    (Some(FieldType::Boolean), _) => tl!("No").to_string(),
                    _ => shown_value(form, f, one),
                };
                *all.entry(n).or_default() += 1;
            }
        }
        let mut all: Vec<_> = all.into_iter().collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.1));
        return Kind::Choices(all);
    }
    if numbers.is_empty() || numbers.len() != given.len() {
        return Kind::Text;
    }
    let mut all: Vec<f64> = numbers.iter().map(|(_, n)| *n).collect();
    all.sort_by(f64::total_cmp);
    let at = |i: usize| all.get(i).copied().unwrap_or_default();
    let n = all.len();
    let middle = if n % 2 == 1 { at(n / 2) } else { (at(n / 2 - 1) + at(n / 2)) / 2.0 };
    Kind::Numbers([at(0), middle, all.iter().sum::<f64>() / n as f64, at(n - 1)])
}

/// Two records of one number.
fn same_numbers(out: &mut Summary, drafts: &[Draft], key: &str) {
    if key.is_empty() {
        return;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (r, d) in drafts.iter().enumerate() {
        let k = formview::value(d, key).trim().to_string();
        if k.is_empty() {
            out.checks.push(Check {
                row: r,
                key: fmt("Record {n}", &[("n", &(r + 1).to_string())]),
                field: key.into(),
                what: tl!("It has no number").into(),
                kind: Wrong::Number,
                value: String::new(),
            });
        } else if seen.insert(k.clone(), r).is_some() {
            let (what, value) = (tl!("Another record has this number").into(), k.clone());
            out.checks.push(Check { row: r, key: k, field: key.into(), what, kind: Wrong::Number, value });
        }
    }
}

/// The kilometres from a place to the middle of `all` past which it is far from the others; none
/// where they are too few to tell.
fn far_from(all: &[(f64, f64)]) -> Option<Near> {
    let middle = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or_default()
    };
    let (cx, cy) = (middle(all.iter().map(|p| p.0).collect()), middle(all.iter().map(|p| p.1).collect()));
    let mut near = Near { middle: (cx, cy), most: 0.0 };
    near.most = usual(all.iter().map(|p| near.km(*p)).collect())?.1.max(5.0);
    Some(near)
}

/// The middle of some places, and how far from it they usually are.
struct Near {
    middle: (f64, f64),
    most: f64,
}

impl Near {
    /// Near enough to tell the far ones: a degree is 111 km, less across by the latitude.
    fn km(&self, p: (f64, f64)) -> f64 {
        let (cx, cy) = self.middle;
        ((p.0 - cx) * cy.to_radians().cos()).hypot(p.1 - cy) * 111.2
    }
}

/// Records with no place, on one spot, or far from all the others or from their own group's (a
/// province's, in a survey of several).
fn places(app: &RustGisApp, form: &Form, out: &mut Summary, drafts: &[Draft], group_of: &[String], name: &dyn Fn(usize, &Draft) -> String) {
    let at: Vec<Option<(f64, f64)>> = (0..drafts.len()).map(|r| formview::place_of(app, &form.source, r)).collect();
    let all = far_from(&at.iter().flatten().copied().collect::<Vec<_>>());
    let mut by: HashMap<&str, Vec<(f64, f64)>> = HashMap::new();
    for (p, g) in at.iter().zip(group_of) {
        if let Some(p) = p {
            by.entry(g).or_default().push(*p);
        }
    }
    let by: HashMap<&str, Near> =
        by.into_iter().filter(|(g, _)| !g.trim().is_empty()).filter_map(|(g, all)| Some((g, far_from(&all)?))).collect();
    let mut seen: HashMap<(i64, i64), usize> = HashMap::new();
    for (((r, d), p), g) in drafts.iter().enumerate().zip(&at).zip(group_of) {
        let what = match p {
            None => tl!("It has no place on the map").to_string(),
            Some(p) => {
                // To about a metre.
                let spot = ((p.0 * 1e5).round() as i64, (p.1 * 1e5).round() as i64);
                let other = seen.insert(spot, r).and_then(|o| Some(name(o, drafts.get(o)?)));
                let past = |f: &Near| Some(f.km(*p)).filter(|k| *k > f.most);
                if let Some(o) = other {
                    fmt("On the same spot as {other}", &[("other", &o)])
                } else if let Some(k) = all.as_ref().and_then(past) {
                    fmt("{km} km from the others", &[("km", &short(k.round()))])
                } else if let Some(k) = by.get(g.as_str()).and_then(past) {
                    fmt("{km} km from the others of {group}", &[("km", &short(k.round())), ("group", g)])
                } else {
                    continue;
                }
            }
        };
        let value = p.map(|(x, y)| format!("{x:.5} {y:.5}")).unwrap_or_default();
        out.checks.push(Check { row: r, key: name(r, d), field: String::new(), what, kind: Wrong::Place, value });
    }
}

/// The linked records: how many, those that belong to no record, and their unusual numbers.
fn under(app: &RustGisApp, form: &Form, out: &mut Summary, drafts: &[Draft], name: &dyn Fn(usize, &Draft) -> String) {
    for i in &form.items {
        let Item::Linked(l) = i else { continue };
        let Some(ds) = formview::data(app, &l.source) else { continue };
        let title = if l.title.trim().is_empty() { l.source.name.clone() } else { l.title.clone() };
        out.linked.push((title.clone(), ds.features.len()));
        let Some(k) = ds.field_index(&l.key) else { continue };
        let of: HashMap<String, usize> = drafts.iter().enumerate().map(|(r, d)| (formview::value(d, &l.parent), r)).collect();
        let parents: Vec<Option<usize>> = ds.features.column(k).map(|v| of.get(&formview::text_of(v)).copied()).collect();
        let lost = parents.iter().filter(|p| p.is_none()).count();
        if lost > 0 && drafts.len() < MAX_RECORDS {
            let what = fmt("{n} of {name} belong to no record here", &[("n", &lost.to_string()), ("name", &title)]);
            let (key, field, value) = (String::new(), title.clone(), lost.to_string());
            out.checks.push(Check { row: usize::MAX, key, field, what, kind: Wrong::Linked, value });
        }
        let sub = formview::under_form(app, l);
        for f in fields(&sub).filter(|f| !f.hidden) {
            if !matches!(formview::type_of(ds, &f.field), Some(FieldType::Integer | FieldType::Double)) {
                continue;
            }
            let Some(c) = ds.field_index(&f.field) else { continue };
            let all: Vec<(usize, f64)> =
                ds.features.column(c).enumerate().filter_map(|(r, v)| Some((r, number(&formview::text_of(v))?))).collect();
            let just: Vec<f64> = all.iter().map(|(_, n)| *n).collect();
            let Some((a, b)) = usual(just.clone()) else { continue };
            for (r, n) in all.iter().filter(|(_, n)| *n < a || *n > b) {
                let Some((row, d)) = parents.get(*r).copied().flatten().and_then(|p| Some((p, drafts.get(p)?))) else { continue };
                let label = format!("{title}, {}", label_of(f));
                let (key, value) = (name(row, d), format!("{} {}", f.field, short(*n)));
                out.checks.push(Check { row, key, field: String::new(), what: unusual(&label, *n, &just), kind: Wrong::Linked, value });
            }
        }
    }
}

/// A share as a bar with its percentage.
fn bar(ui: &mut Ui, t: &Tokens, part: usize, whole: usize) {
    let share = if whole == 0 { 0.0 } else { part as f32 / whole as f32 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (r, _) = ui.allocate_exact_size(vec2(70.0, 8.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 3.0, t.border);
        let mut full = r;
        full.set_width(r.width() * share.clamp(0.0, 1.0));
        ui.painter().rect_filled(full, 3.0, t.accent);
        ui.label(RichText::new(format!("{:.0}%", share * 100.0)).size(11.5).color(t.text_dim));
    });
}

/// The form shown summed up as it is now, by the field picked; what it is counted by, and the
/// fields it can be.
fn ready(app: &mut RustGisApp, form: &Form) -> Option<(String, Vec<(String, String)>)> {
    let ds = formview::data(app, &form.source)?;
    let mut by = app.ui.forms.summed.by.clone();
    let choices: Vec<(String, String)> = by_fields(form, ds).iter().map(|f| (f.field.clone(), label_of(f).to_string())).collect();
    if by != SENDER && !choices.iter().any(|c| c.0 == by) {
        by = usual_by(form, ds);
    }
    let at = (app.ui.forms.shown(), app.session.opened, app.session.revision, by.clone());
    if app.ui.forms.summed.made.as_ref().is_none_or(|m| m.0 != at) {
        let made = sum_up(app, form, &by);
        app.ui.forms.summed.made = Some((at, made));
    }
    Some((by, choices))
}

/// What is to be looked at again in the form shown, and what was left as it is.
pub(crate) fn checked<'a>(app: &'a mut RustGisApp, form: &Form) -> Option<&'a Summary> {
    ready(app, form)?;
    app.ui.forms.summed.made.as_ref().map(|m| &m.1)
}

pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form) {
    let Some((mut by, choices)) = ready(app, form) else {
        ui.label(RichText::new(fmt("{name} isn't in the map in view.", &[("name", &form.source.name)])).color(t.amber));
        return;
    };
    let Some((at, s)) = app.ui.forms.summed.made.take() else { return };
    let (mut open, mut clean) = (None, false);
    egui::ScrollArea::vertical().id_salt("survey_summary").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 10.0).min(820.0));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(fmt("{n} records", &[("n", &s.records.to_string())])).size(17.0).strong());
            for (title, n) in &s.linked {
                ui.label(format!("{title}: {n}"));
            }
            if !s.last.is_empty() {
                let days = if s.first == s.last { s.last.clone() } else { fmt("{from} to {to}", &[("from", &s.first), ("to", &s.last)]) };
                ui.label(RichText::new(days).color(t.text_dim));
            }
        });
        if s.records > MAX_RECORDS {
            ui.label(RichText::new(fmt("The first {n} are summed up.", &[("n", &MAX_RECORDS.to_string())])).color(t.amber));
        }
        ui.add_space(6.0);
        by = progress(ui, t, &s, &by, &choices);
        ui.add_space(10.0);
        (open, clean) = checks(ui, t, &s);
        ui.add_space(10.0);
        answers(ui, t, &s);
        ui.add_space(20.0);
    });
    app.ui.forms.summed.made = Some((at, s));
    app.ui.forms.summed.by = by;
    if clean {
        app.ui.forms.open_clean();
    }
    if let Some((row, field)) = open {
        formview::open_record(app, form, row, &field);
    }
}

fn head(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).size(15.0).strong().color(t.accent));
}

/// The records by a field, or by who sent them; the field picked.
fn progress(ui: &mut Ui, t: &Tokens, s: &Summary, by: &str, choices: &[(String, String)]) -> String {
    let mut by = by.to_string();
    ui.horizontal_wrapped(|ui| {
        head(ui, t, tl!("Progress by"));
        let named = |b: &str| {
            if b == SENDER {
                tl!("Who sent it").to_string()
            } else {
                choices.iter().find(|c| c.0 == b).map(|c| c.1.clone()).unwrap_or_default()
            }
        };
        egui::ComboBox::from_id_salt("survey_by")
            .selected_text(named(&by))
            .width(160.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut by, SENDER.to_string(), tl!("Who sent it"));
                for (f, l) in choices {
                    ui.selectable_value(&mut by, f.clone(), l);
                }
            })
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Progress by")));
        if ui.button(tl!("Copy")).on_hover_text(tl!("To paste in a spreadsheet")).clicked() {
            let mut text = [named(&by).as_str(), tl!("Records"), tl!("No answer (%)"), tl!("To check"), tl!("Last")].join("\t");
            for g in &s.groups {
                let blank = if g.asked == 0 { 0.0 } else { g.blank as f64 * 100.0 / g.asked as f64 };
                text.push_str(&format!("\n{}\t{}\t{blank:.1}\t{}\t{}", g.name, g.records, g.checks, g.last));
            }
            ui.ctx().copy_text(text);
        }
    });
    let bars = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
    egui::ScrollArea::horizontal().id_salt("survey_progress").scroll_bar_visibility(bars).show(ui, |ui| {
        egui::Grid::new("survey_progress_grid").striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
            for h in ["", tl!("Records"), "", tl!("No answer"), tl!("To check"), tl!("Last")] {
                ui.label(RichText::new(h).small().color(t.text_dim));
            }
            ui.end_row();
            for g in s.groups.iter().take(MAX_LINES) {
                ui.label(g.name.chars().take(40).collect::<String>());
                ui.label(RichText::new(g.records.to_string()).strong());
                bar(ui, t, g.records, s.records.min(MAX_RECORDS));
                let blank = if g.asked == 0 { 0.0 } else { g.blank as f32 * 100.0 / g.asked as f32 };
                ui.label(format!("{blank:.0}%"));
                ui.label(if g.checks > 0 { RichText::new(g.checks.to_string()).color(t.amber) } else { RichText::new("–") });
                ui.label(&g.last);
                ui.end_row();
            }
        });
    });
    if s.groups.len() > MAX_LINES {
        ui.label(format!("… +{}", s.groups.len() - MAX_LINES));
    }
    by
}

/// What to look at again; the record clicked, and whether cleaning was asked for.
fn checks(ui: &mut Ui, t: &Tokens, s: &Summary) -> (Option<(usize, String)>, bool) {
    let (mut open, mut clean) = (None, false);
    ui.horizontal_wrapped(|ui| {
        head(ui, t, &fmt("To check ({n})", &[("n", &s.checks.len().to_string())]));
        if !s.checks.is_empty() && ui.button(tl!("Copy")).on_hover_text(tl!("To paste in a spreadsheet")).clicked() {
            ui.ctx().copy_text(s.checks.iter().map(|c| format!("{}\t{}", c.key, c.what)).collect::<Vec<_>>().join("\n"));
        }
        if !s.checks.is_empty() {
            clean = ui.button(tl!("Clean")).on_hover_text(tl!("Fix them one by one, here, on the map or in the spreadsheet")).clicked();
        }
    });
    if s.checks.is_empty() {
        ui.label(RichText::new(tl!("Nothing is missing or looks wrong.")).color(t.text_dim));
    }
    for c in s.checks.iter().take(MAX_LINES) {
        ui.horizontal_wrapped(|ui| {
            if c.row != usize::MAX && ui.link(&c.key).on_hover_text(tl!("Open the record")).clicked() {
                open = Some((c.row, c.field.clone()));
            }
            ui.label(&c.what);
        });
    }
    if s.checks.len() > MAX_LINES {
        ui.label(format!("… +{}", s.checks.len() - MAX_LINES));
    }
    (open, clean)
}

fn answers(ui: &mut Ui, t: &Tokens, s: &Summary) {
    head(ui, t, tl!("Answers"));
    for (i, a) in s.answers.iter().enumerate() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&a.label).strong());
            let of = fmt("{n} of {asked} answered", &[("n", &a.given.to_string()), ("asked", &a.asked.to_string())]);
            ui.label(RichText::new(of).size(12.0).color(t.text_dim));
        });
        match &a.of {
            Kind::Text => {}
            Kind::Numbers([least, middle, mean, most]) => {
                ui.label(fmt(
                    "From {least} to {most}, middle {middle}, mean {mean}",
                    &[("least", &short(*least)), ("most", &short(*most)), ("middle", &short(*middle)), ("mean", &short(*mean))],
                ));
            }
            Kind::Choices(all) => {
                egui::Grid::new(("survey_answers", i)).spacing([12.0, 3.0]).show(ui, |ui| {
                    for (n, k) in all.iter().take(12) {
                        ui.label(n.chars().take(40).collect::<String>());
                        ui.label(k.to_string());
                        bar(ui, t, *k, a.given);
                        ui.end_row();
                    }
                });
                if all.len() > 12 {
                    ui.label(format!("… +{}", all.len() - 12));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// In a survey of far-apart provinces, a place is far from those of its own.
    #[test]
    fn a_place_in_another_province_is_told() {
        let mut app = RustGisApp::with_sample();
        formview::sample_for_tests(&mut app);
        for (g, x) in [("West", 103.0), ("East", 107.0)] {
            for i in 0..9 {
                let x = if g == "West" && i == 4 { 107.05 } else { x + f64::from(i) * 0.01 };
                let a = json!({"hh_id": format!("{g}-{i}"), "head_name": "A", "commune": g});
                let place = json!({"type": "Point", "coordinates": [x, 12.0 + f64::from(i) * 0.01]});
                app.run("form.save", json!({"layer": "Households", "attributes": a, "geometry": place})).unwrap();
            }
        }
        let form = app.ui.forms.forms[0].clone();
        let far: Vec<_> = sum_up(&app, &form, "commune").checks.into_iter().filter(|c| c.what.contains("km from")).collect();
        assert_eq!(far.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["West-4"]);
        assert!(far[0].what.ends_with("of West"), "{}", far[0].what);
    }

    #[test]
    fn a_survey_is_summed_up_and_checked() {
        let mut app = RustGisApp::with_sample();
        formview::sample_for_tests(&mut app);
        let mut add = |id: &str, village: &str, land: f64, x: f64, y: f64| {
            let place = json!({"type": "Point", "coordinates": [x, y]});
            let a = json!({"hh_id": id, "head_name": id, "village": village, "sex": "Male", "land_ha": land, "visit_date": "2026-12-20"});
            app.run("form.save", json!({"layer": "Households", "attributes": a, "geometry": place})).unwrap();
        };
        for i in 0..8 {
            add(&format!("HH-1{i}"), "Trapeang", 1.0 + f64::from(i) * 0.1, 104.50 + f64::from(i) * 0.001, 11.45);
        }
        // Too much land; the number of another; far away; on another's spot; no name.
        add("HH-30", "Trapeang", 90.0, 104.52, 11.45);
        add("HH-10", "Trapeang", 1.1, 104.521, 11.45);
        add("HH-31", "Trapeang", 1.1, 107.0, 13.5);
        add("HH-32", "Trapeang", 1.1, 104.50, 11.45);
        app.run("form.save", json!({"layer": "Households", "row": 0, "attributes": {"head_name": ""}})).unwrap();
        app.run("form.save", json!({"table": "Household members", "attributes": {"hh_id": "HH-99", "name": "Lost"}})).unwrap();
        // One sent empty is said once, whatever it lacks.
        let mut table = app.ui.forms.forms[1].clone();
        table.items.retain(|i| matches!(i, Item::Field(f) if f.field != "hh_id"));
        app.run("form.save", json!({"table": "Household members", "attributes": {"hh_id": "HH-001"}})).unwrap();
        let empty: Vec<_> = sum_up(&app, &table, "").checks.into_iter().map(|c| c.what).collect();
        assert_eq!(empty, ["Nothing was filled in"]);
        app.run("edit.undo", json!({})).unwrap();
        let form = app.ui.forms.forms[0].clone();
        let ds = formview::data(&app, &form.source).unwrap();
        assert_eq!(usual_by(&form, ds), "village");
        let s = sum_up(&app, &form, "village");
        assert_eq!((s.records, s.linked[0].1, s.first.as_str(), s.last.as_str()), (15, 6, "2026-12-01", "2026-12-20"));
        assert_eq!((s.groups[0].name.as_str(), s.groups[0].records, s.groups[1].records), ("Trapeang", 12, 3));
        let said = |key: &str, what: &str| s.checks.iter().any(|c| c.key == key && c.what.contains(what));
        assert!(said("HH-001", "no answer"));
        assert!(said("HH-30", "90 is unusual"));
        assert!(said("HH-10", "Another record"));
        assert!(said("HH-31", "km from the others"));
        assert!(said("HH-32", "same spot as HH-10"));
        assert!(said("", "1 of"));
        assert_eq!(s.checks.len(), 6, "{:?}", s.checks.iter().map(|c| format!("{} {}", c.key, c.what)).collect::<Vec<_>>());
        let sex = s.answers.iter().find(|a| a.label == "Sex").unwrap();
        let Kind::Choices(all) = &sex.of else { panic!("choices") };
        assert_eq!((all[0].clone(), sex.given), (("Male".to_string(), 13), 15));
        let land = s.answers.iter().find(|a| a.label.starts_with("Farm land")).unwrap();
        assert!(matches!(land.of, Kind::Numbers([least, .., most]) if least == 0.6 && most == 90.0));
        // A click opens the record.
        let c = s.checks.iter().find(|c| c.key == "HH-30").unwrap();
        formview::open_record(&mut app, &form, c.row, &c.field);
        assert!(!app.ui.forms.summary);
        assert_eq!(sum_up(&app, &form, SENDER).groups.len(), 1);
    }
}
