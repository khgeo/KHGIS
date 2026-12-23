//! Cleaning a survey, in the form's place: what is to be looked at again and put right (here, on
//! the map or in the spreadsheet), one answer spelt in several ways, a second entry or a list to
//! compare with, and what was changed since the answers were collected, over `form.keep`,
//! `form.fix`, `form.entries` and `form.changes`.

use std::collections::{BTreeMap, HashMap};

use egui::{RichText, Ui};
use rustgis_engine::cmd::clean::{self, Change, PLACED, What, mark};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::formview::{self, Asked, FieldItem, Fill, Form, Item, Source, label_of, shown_value};
use crate::i18n::fmt;
use crate::surveysummary::{self, Check, Wrong};
use crate::theme::Tokens;

/// The most lines shown of a list.
const MAX_LINES: usize = 150;
/// A choice list longer than this is searched.
const LONG_LIST: usize = 12;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Check,
    Spelling,
    Compare,
    Changes,
}

/// One answer spelt in several ways: the field, and each way with how many gave it.
#[derive(Clone)]
struct Spelt {
    field: String,
    label: String,
    ways: Vec<(String, usize)>,
}

/// What a second entry is read from.
enum With {
    File(String, String),
    Source(Source),
}

struct Compared {
    with: With,
    by: String,
    /// The project's state it was told at.
    at: (u64, u64),
    report: Result<Value, String>,
}

/// The project's state something was worked out at: the form shown, and which change it is.
type At = (usize, u64, u64);

#[derive(Default)]
pub struct State {
    part: Part,
    /// Only what is wrong in one way.
    only: Option<Wrong>,
    /// What is typed in the place of an answer, by its mark.
    typed: HashMap<String, String>,
    spelt: Option<(At, Vec<Spelt>)>,
    /// The way picked to spell each, where it isn't the most usual.
    way: HashMap<String, String>,
    compared: Option<Compared>,
    changed: Option<(At, Option<(Vec<Change>, usize)>)>,
    /// Deleting the blank records was asked for: a second click does it.
    deleting: bool,
}

fn at(app: &RustGisApp) -> At {
    (app.ui.forms.shown(), app.session.opened, app.session.revision)
}

fn field_of<'a>(form: &'a Form, name: &str) -> Option<&'a FieldItem> {
    form.items.iter().find_map(|i| match i {
        Item::Field(f) if f.field.eq_ignore_ascii_case(name) => Some(f),
        _ => None,
    })
}

/// What a field is called on the form; a place on the map as the form calls it.
fn title(form: &Form, field: &str) -> String {
    if field == PLACED {
        return if form.place.is_empty() { tl!("Place on the map").to_string() } else { form.place.clone() };
    }
    field_of(form, field).map_or_else(|| field.to_string(), |f| label_of(f).to_string())
}

fn answer(form: &Form, field: &str, v: &str) -> String {
    let v = field_of(form, field).map_or_else(|| v.to_string(), |f| shown_value(form, f, v));
    if v.trim().is_empty() { "–".to_string() } else { v.chars().take(80).collect() }
}

fn key_of(form: &Form) -> String {
    crate::surveyshare::number_of(form).unwrap_or_default().to_string()
}

fn link_of(form: &Form) -> crate::sheet::Link {
    crate::sheet::Link { table: form.source.table, name: form.source.name.clone() }
}

fn kept(app: &RustGisApp, form: &Form) -> bool {
    clean::kept(&app.session.project, form.source.table, &form.source.name).is_some()
}

/// Keeps the answers as they are now, or the new ones beside those kept.
pub(crate) fn keep(app: &mut RustGisApp, form: &Form) -> Result<(), String> {
    let mut p = form.source.params();
    p["key"] = json!(key_of(form));
    app.run_by_user("form.keep", p).map(|_| ())
}

/// Changes the records by `p`, what was collected kept first; the sheets that show them follow.
fn change(app: &mut RustGisApp, form: &Form, p: Value) -> bool {
    let made = (|| {
        if !formview::settled(app) {
            return Err(tl!("Save the record being filled in first.").to_string());
        }
        if !kept(app, form) {
            keep(app, form)?;
        }
        if !app.session.map().editing.settings.enabled {
            app.run("edit.enable", json!({"on": true}))?;
        }
        let sheets = crate::sheetview::in_step(app, &link_of(form));
        let mut q = form.source.params();
        if let (Some(q), Value::Object(p)) = (q.as_object_mut(), p) {
            q.extend(p);
        }
        q["linked"] = formview::links(form);
        app.run_by_user("form.fix", q)?;
        crate::sheetview::follow(app, sheets);
        app.map.invalidate();
        Ok(())
    })();
    match made {
        Ok(()) => true,
        Err(e) => {
            app.session.notify(e, true);
            false
        }
    }
}

/// Notes that what `mark` names is right as it is, or (with `undo`) is to be looked at again.
fn settle(app: &mut RustGisApp, form: &Form, mark: &str, undo: bool) {
    let mut p = form.source.params();
    p["mark"] = json!(mark);
    if undo {
        p["undo"] = json!(true);
    }
    if let Err(e) = app.run_by_user("form.settle", p) {
        app.session.notify(e, true);
    }
}

/// The map in view, on a phone the one over the form.
fn to_map(app: &mut RustGisApp) {
    if app.chrome.is_none() {
        app.ui.doc_tabs.active = None;
    }
}

/// The form of a layer's or table's records, to clean them: from the spreadsheet.
pub(crate) fn open(app: &mut RustGisApp, table: bool, name: &str) {
    formview::open_clean(app, &Source { name: name.to_string(), table });
    crate::doctabs::open(app, crate::doctabs::Doc::Form);
}

/// The cells of a layer or table being cleaned: row, field, whether it was changed since it was
/// collected (else it is to be looked at), and what is said of it. None where it isn't cleaned, or
/// isn't the form shown.
pub(crate) fn cells(app: &mut RustGisApp, table: bool, name: &str) -> Vec<(usize, String, bool, String)> {
    let Some(form) = app.ui.forms.forms.get(app.ui.forms.shown()).cloned() else { return Vec::new() };
    if form.source.table != table || !form.source.name.eq_ignore_ascii_case(name) || !kept(app, &form) {
        return Vec::new();
    }
    let key = key_of(&form);
    let mut out = Vec::new();
    if let Some((all, _)) = changed(app, &form) {
        for c in &all {
            if let Some(row) = c.row.filter(|_| c.field != PLACED) {
                out.push((row, c.field.clone(), true, fmt("As collected: {value}", &[("value", &answer(&form, &c.field, &c.was))])));
            }
        }
    }
    if let Some(s) = surveysummary::checked(app, &form) {
        // What is still wrong is said over what was changed.
        out.extend(s.checks.iter().filter(|c| c.row != usize::MAX).map(|c| {
            let field = if c.field.is_empty() { key.clone() } else { c.field.clone() };
            (c.row, field, false, c.what.clone())
        }));
    }
    out
}

/// What was changed since the answers were kept; none when they aren't.
fn changed(app: &mut RustGisApp, form: &Form) -> Option<(Vec<Change>, usize)> {
    let now = at(app);
    if app.ui.forms.cleaning.changed.as_ref().is_none_or(|c| c.0 != now) {
        let key = key_of(form);
        let made = formview::data(app, &form.source)
            .and_then(|ds| clean::changes(&app.session.project, ds, form.source.table, &form.source.name, &key));
        app.ui.forms.cleaning.changed = Some((now, made));
    }
    app.ui.forms.cleaning.changed.as_ref().and_then(|c| c.1.clone())
}

fn spelling_mark(s: &Spelt) -> String {
    let mut all: Vec<&str> = s.ways.iter().map(|w| w.0.as_str()).collect();
    all.sort_unstable();
    mark(&["", &s.field, "spelling", &all.join("\u{1e}")])
}

/// Text answers that look like one, spelt in several ways.
fn spelt(app: &mut RustGisApp, form: &Form) -> Vec<Spelt> {
    let now = at(app);
    if let Some((k, s)) = &app.ui.forms.cleaning.spelt
        && *k == now
    {
        return s.clone();
    }
    let key = key_of(form);
    let mut out = Vec::new();
    if let Some(ds) = formview::data(app, &form.source) {
        let right = clean::notes(&app.session.project, form.source.table, &form.source.name).right;
        for i in &form.items {
            let Item::Field(f) = i else { continue };
            // A list's answers are spelt as in it; those that aren't are told by the checks.
            if f.fill != Fill::Auto || f.hidden || f.field.eq_ignore_ascii_case(&key) {
                continue;
            }
            let Some(c) = ds.field_index(&f.field) else { continue };
            if formview::type_of(ds, &f.field) != Some(rustgis_engine::data::FieldType::Text) {
                continue;
            }
            let mut all: BTreeMap<String, usize> = BTreeMap::new();
            for v in ds.features.column(c).map(formview::text_of).filter(|t| !t.trim().is_empty() && t.len() < 200) {
                *all.entry(v).or_default() += 1;
            }
            for ways in clean::alike(&all) {
                let s = Spelt { field: f.field.clone(), label: label_of(f).to_string(), ways };
                if !right.contains(&spelling_mark(&s)) {
                    out.push(s);
                }
            }
        }
    }
    app.ui.forms.cleaning.spelt = Some((now, out.clone()));
    out
}

// ---------------------------------------------------------------------------------------------
// Drawing.

pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form) {
    let Some((checks, left)) = surveysummary::checked(app, form).map(|s| (s.checks.clone(), s.left.clone())) else {
        ui.label(RichText::new(fmt("{name} isn't in the map in view.", &[("name", &form.source.name)])).color(t.amber));
        return;
    };
    let ways = spelt(app, form);
    let made = changed(app, form);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        let n = |k: &str, n: usize| fmt(k, &[("n", &n.to_string())]);
        let done = made.as_ref().map_or(0, |c| c.0.len());
        for (part, label) in [
            (Part::Check, n("To Check ({n})", checks.len())),
            (Part::Spelling, n("Spelling ({n})", ways.len())),
            (Part::Compare, tl!("Compare").to_string()),
            (Part::Changes, n("Changes ({n})", done)),
        ] {
            if ui.selectable_label(app.ui.forms.cleaning.part == part, label).clicked() {
                app.ui.forms.cleaning.part = part;
                app.ui.forms.cleaning.deleting = false;
            }
        }
        if made.is_none() {
            let tip =
                tl!("Keeps a copy of the answers as collected, so that every change, made anywhere, is listed. The first fix does it too");
            if ui.button(tl!("Start Cleaning")).on_hover_text(tip).clicked()
                && let Err(e) = keep(app, form)
            {
                app.session.notify(e, true);
            }
        }
    });
    ui.add_space(4.0);
    let part = app.ui.forms.cleaning.part;
    let id = match part {
        Part::Check => "clean_check",
        Part::Spelling => "clean_spelling",
        Part::Compare => "clean_compare",
        Part::Changes => "clean_changes",
    };
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 10.0).min(820.0));
        ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        match part {
            Part::Check => check(app, ui, t, form, &checks, &left),
            Part::Spelling => spelling(app, ui, t, form, &ways),
            Part::Compare => compare(app, ui, t, form),
            Part::Changes => changes(app, ui, t, form, made.as_ref()),
        }
        ui.add_space(20.0);
    });
}

fn more(ui: &mut Ui, n: usize) {
    if n > MAX_LINES {
        ui.label(format!("… +{}", n - MAX_LINES));
    }
}

/// To the record on the map and in the spreadsheet.
fn ways_to(app: &mut RustGisApp, ui: &mut Ui, form: &Form, row: usize, field: &str) {
    let placed = !form.source.table && formview::place_of(app, &form.source, row).is_some();
    if placed && ui.button(tl!("Map")).on_hover_text(tl!("Selected on the map, to look at or move")).clicked() {
        formview::go(app, form, row);
        to_map(app);
    }
    if app.chrome.is_none() && ui.button(tl!("Sheet")).on_hover_text(tl!("Its cell in the spreadsheet")).clicked() {
        crate::sheetview::open_at(app, link_of(form), row, field);
    }
}

/// The box an answer is put right in: a list where it has one.
fn put(app: &RustGisApp, ui: &mut Ui, form: &Form, f: &FieldItem, row: usize, id: &str, now: &mut String) {
    let draft = formview::data(app, &form.source).and_then(|ds| formview::draft_of(ds, row));
    let list: Vec<(String, String)> = match (f.fill, &draft) {
        (Fill::Choices, Some(d)) if !f.list.is_empty() => Asked::new(app, form, d, false).choices(f),
        (Fill::Choices, _) => f.choices.iter().map(|c| (c.clone(), c.clone())).collect(),
        _ => Vec::new(),
    };
    if list.is_empty() {
        let r = ui.add(egui::TextEdit::singleline(now).id_salt(("clean_put", id)).desired_width(130.0));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label_of(f)));
        return;
    }
    let shown = list.iter().find(|(v, _)| v == now).map_or_else(|| now.clone(), |(_, n)| n.clone());
    let key = ui.make_persistent_id(("clean_find", id));
    egui::ComboBox::from_id_salt(("clean_pick", id))
        .selected_text(shown)
        .width(130.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut find = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
            if list.len() > LONG_LIST
                && ui.add(egui::TextEdit::singleline(&mut find).hint_text(tl!("Search")).desired_width(200.0)).changed()
            {
                ui.data_mut(|d| d.insert_temp(key, find.clone()));
            }
            let find = find.trim().to_lowercase();
            for (v, n) in list.iter().filter(|(_, n)| find.is_empty() || n.to_lowercase().contains(&find)).take(300) {
                if ui.selectable_label(v == now, n).clicked() {
                    now.clone_from(v);
                    ui.data_mut(|d| d.remove::<String>(key));
                    ui.close();
                }
            }
        })
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label_of(f)));
}

/// What is to be looked at again.
fn check(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, all: &[Check], left: &[Check]) {
    let only = app.ui.forms.cleaning.only.filter(|k| all.iter().any(|c| c.kind == *k));
    let shown: Vec<&Check> = all.iter().filter(|c| only.is_none_or(|k| c.kind == k)).collect();
    if all.is_empty() {
        ui.label(RichText::new(tl!("Nothing is missing or looks wrong.")).color(t.text_dim));
    } else {
        ui.horizontal_wrapped(|ui| {
            let count = |k: Wrong| all.iter().filter(|c| c.kind == k).count();
            let named = |k: Option<Wrong>| match k {
                None => tl!("All").to_string(),
                Some(k) => format!("{} ({})", tl!(k.label()), count(k)),
            };
            egui::ComboBox::from_id_salt("clean_only")
                .selected_text(named(only))
                .width(150.0)
                .show_ui(ui, |ui| {
                    for k in std::iter::once(None).chain(Wrong::ALL.into_iter().filter(|k| count(*k) > 0).map(Some)) {
                        if ui.selectable_label(k == only, named(k)).clicked() {
                            app.ui.forms.cleaning.only = k;
                            app.ui.forms.cleaning.deleting = false;
                        }
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("What is wrong")));
            if !form.source.table && ui.button(tl!("All on Map")).on_hover_text(tl!("Selects these records on the map")).clicked() {
                on_map(app, form, &shown);
            }
            if ui.button(tl!("Copy")).on_hover_text(tl!("To paste in a spreadsheet")).clicked() {
                ui.ctx().copy_text(shown.iter().map(|c| format!("{}\t{}", c.key, c.what)).collect::<Vec<_>>().join("\n"));
            }
            let blank: Vec<usize> = all.iter().filter(|c| c.kind == Wrong::Blank).map(|c| c.row).collect();
            if !blank.is_empty() {
                let n = blank.len().to_string();
                let sure = app.ui.forms.cleaning.deleting;
                let text = if sure { fmt("Delete {n}: sure?", &[("n", &n)]) } else { fmt("Delete {n} Blank Records", &[("n", &n)]) };
                let text = RichText::new(text).color(if sure { t.red } else { t.text });
                if ui.button(text).on_hover_text(tl!("They stay in the answers as collected, and can be put back")).clicked() {
                    if sure {
                        change(app, form, json!({"delete": blank}));
                    }
                    app.ui.forms.cleaning.deleting = !sure;
                }
            }
        });
    }
    for c in shown.iter().take(MAX_LINES) {
        line(app, ui, t, form, c);
    }
    more(ui, shown.len());
    if !left.is_empty() {
        ui.add_space(8.0);
        let title = fmt("Left as they are ({n})", &[("n", &left.len().to_string())]);
        egui::CollapsingHeader::new(title).id_salt("clean_left").show(ui, |ui| {
            for c in left.iter().take(MAX_LINES) {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("↺").on_hover_text(tl!("Check it again")).clicked() {
                        settle(app, form, &c.mark(), true);
                    }
                    ui.label(&c.key);
                    ui.label(RichText::new(&c.what).color(t.text_dim));
                });
            }
            more(ui, left.len());
        });
    }
}

/// The records of `all` selected on the map, which goes to them.
fn on_map(app: &mut RustGisApp, form: &Form, all: &[&Check]) {
    let mut rows: Vec<usize> =
        all.iter().map(|c| c.row).filter(|r| *r != usize::MAX && formview::place_of(app, &form.source, *r).is_some()).collect();
    rows.sort_unstable();
    rows.dedup();
    if rows.is_empty() {
        app.session.notify(tl!("None of them has a place on the map.").to_string(), true);
        return;
    }
    if !formview::settled(app) {
        return;
    }
    let _ = app.run("select.clear", Value::Null);
    let made = app.run("select.rows", json!({"layer": form.source.name, "rows": rows})).and_then(|_| app.run("select.zoomTo", json!({})));
    app.map.invalidate();
    match made {
        Ok(_) => to_map(app),
        Err(e) => app.session.notify(e, true),
    }
}

/// One thing to look at: the record, what is wrong, and what can be done about it.
fn line(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, c: &Check) {
    let mark = c.mark();
    ui.push_id(&mark, |ui| {
        ui.horizontal_wrapped(|ui| {
            if c.row != usize::MAX && ui.link(&c.key).on_hover_text(tl!("Open the record")).clicked() {
                formview::open_record(app, form, c.row, &c.field);
            }
            ui.label(RichText::new(&c.what).color(if c.kind == Wrong::Blank { t.text_dim } else { t.text }));
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_space(12.0);
            let field = field_of(form, &c.field).filter(|f| f.fill != Fill::Calculated && c.row != usize::MAX);
            if let Some(f) = field {
                let mut now = app.ui.forms.cleaning.typed.get(&mark).cloned().unwrap_or_else(|| c.value.clone());
                put(app, ui, form, f, c.row, &mark, &mut now);
                if now != c.value && ui.button(tl!("Set")).clicked() {
                    let v = if now.trim().is_empty() { Value::Null } else { json!(now.trim()) };
                    if change(app, form, json!({"values": [{"row": c.row, "field": f.field, "value": v}]})) {
                        app.ui.forms.cleaning.typed.remove(&mark);
                        return;
                    }
                }
                if now == c.value {
                    app.ui.forms.cleaning.typed.remove(&mark);
                } else {
                    app.ui.forms.cleaning.typed.insert(mark.clone(), now);
                }
            }
            if ui.button(tl!("It's Right")).on_hover_text(tl!("Leave it as it is, and don't ask again")).clicked() {
                settle(app, form, &mark, false);
            }
            if c.row != usize::MAX {
                let field = if c.field.is_empty() { key_of(form) } else { c.field.clone() };
                ways_to(app, ui, form, c.row, &field);
            }
        });
    });
}

fn spelling(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, all: &[Spelt]) {
    if all.is_empty() {
        ui.label(RichText::new(tl!("No answer looks spelt in several ways.")).color(t.text_dim));
    }
    for s in all.iter().take(MAX_LINES) {
        let id = spelling_mark(s);
        ui.push_id(&id, |ui| {
            ui.label(RichText::new(&s.label).strong());
            let first = s.ways.first().map(|w| w.0.clone()).unwrap_or_default();
            let mut way = app.ui.forms.cleaning.way.get(&id).cloned().unwrap_or(first);
            ui.horizontal_wrapped(|ui| {
                for (w, n) in &s.ways {
                    if ui.selectable_label(way == *w, format!("{w} ({n})")).clicked() {
                        way.clone_from(w);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                let r = ui.add(egui::TextEdit::singleline(&mut way).id_salt("way").desired_width(180.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Spelt")));
                let ok = !way.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(tl!("Use for All"))).clicked() {
                    respell(app, form, s, way.trim());
                }
                if ui.button(tl!("Not the Same")).on_hover_text(tl!("They are different answers: don't ask again")).clicked() {
                    settle(app, form, &id, false);
                }
            });
            app.ui.forms.cleaning.way.insert(id.clone(), way);
            ui.add_space(6.0);
        });
    }
    more(ui, all.len());
}

/// Spells every answer of `s` one way.
fn respell(app: &mut RustGisApp, form: &Form, s: &Spelt, way: &str) {
    let Some(ds) = formview::data(app, &form.source) else { return };
    let Some(c) = ds.field_index(&s.field) else { return };
    let values: Vec<Value> = ds
        .features
        .column(c)
        .map(formview::text_of)
        .enumerate()
        .filter(|(_, v)| v != way && s.ways.iter().any(|w| w.0 == *v))
        .map(|(row, _)| json!({"row": row, "field": s.field, "value": way}))
        .collect();
    let n = values.len().to_string();
    if change(app, form, json!({"values": values})) {
        app.session.notify(fmt("{n} answers are now {way}", &[("n", &n), ("way", way)]), false);
    }
}

// Comparing.

/// Asks for a file of the same records entered again.
fn pick(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        open("entries");
    } else if let Some(path) = crate::dialogs::pick_open(&["xlsx", "xls", "csv"], tl!("Second entry, or a list")) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                picked(app, &name, &bytes);
            }
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// A file picked to compare the form shown with.
pub(crate) fn picked(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    ask(app, With::File(name.to_string(), data), String::new());
}

fn ask(app: &mut RustGisApp, with: With, by: String) {
    let Some(form) = app.ui.forms.forms.get(app.ui.forms.shown()).cloned() else { return };
    let mut p = json!({"form": form});
    match &with {
        With::File(name, data) => (p["fileName"], p["data"]) = (json!(name), json!(data)),
        With::Source(s) => p["with"] = s.params(),
    }
    if !by.is_empty() {
        p["by"] = json!(by);
    }
    let report = app.run("form.entries", p);
    let at = (app.session.opened, app.session.revision);
    let by = report.as_ref().ok().and_then(|r| r["by"].as_str()).map_or(by, str::to_string);
    app.ui.forms.cleaning.compared = Some(Compared { with, by, at, report });
}

fn n(v: &Value) -> String {
    v.as_u64().unwrap_or(0).to_string()
}

fn compare(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form) {
    ui.horizontal_wrapped(|ui| {
        let tip = tl!("The same records entered a second time (EpiData, Epi Info, Excel), or a list to check them by");
        if ui.button(tl!("File (Excel or CSV)…")).on_hover_text(tip).clicked() {
            pick(app);
        }
        let own = clean::notes(&app.session.project, form.source.table, &form.source.name).kept;
        let all: Vec<Source> = formview::sources(app).into_iter().filter(|s| *s != form.source && s.name != own).collect();
        if !all.is_empty() {
            ui.menu_button(tl!("Layer or Table ▾"), |ui| {
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for s in all {
                        if ui.button(&s.name).clicked() {
                            ask(app, With::Source(s), String::new());
                            ui.close();
                        }
                    }
                });
            });
        }
    });
    // Told again when the project changed since: a value taken, an Undo.
    let now = (app.session.opened, app.session.revision);
    if app.ui.forms.cleaning.compared.as_ref().is_some_and(|c| c.at != now)
        && let Some(c) = app.ui.forms.cleaning.compared.take()
    {
        ask(app, c.with, c.by);
    }
    let Some(c) = app.ui.forms.cleaning.compared.take() else {
        ui.add_space(6.0);
        let text = tl!(
            "Compare with a second entry of the same records, or with an official list. Each value that differs is shown beside the other, to keep or take."
        );
        ui.label(RichText::new(text).color(t.text_dim));
        return;
    };
    let (mut by, mut close) = (c.by.clone(), false);
    let name = match &c.with {
        With::File(n, _) => n.clone(),
        With::Source(s) => s.name.clone(),
    };
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        close = ui.small_button("✕").on_hover_text(tl!("Close")).clicked();
        ui.label(RichText::new(&name).strong());
        if let Ok(r) = &c.report {
            ui.label(tl!("matched by"));
            egui::ComboBox::from_id_salt("clean_by")
                .selected_text(title(form, &by))
                .width(130.0)
                .show_ui(ui, |ui| {
                    for f in r["may"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                        ui.selectable_value(&mut by, f.to_string(), title(form, f));
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("matched by")));
        }
    });
    match &c.report {
        Err(e) => {
            ui.colored_label(t.red, e);
        }
        Ok(r) => report(app, ui, t, form, r, &name),
    }
    if close {
        return;
    }
    if by != c.by {
        ask(app, c.with, by);
    } else if app.ui.forms.cleaning.compared.is_none() {
        app.ui.forms.cleaning.compared = Some(c);
    }
}

/// How a second entry compares, and each value that differs.
fn report(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, r: &Value, with: &str) {
    let (compared, same) = (r["compared"].as_u64().unwrap_or(0), r["same"].as_u64().unwrap_or(0));
    let share = if compared == 0 { 100.0 } else { same as f64 * 100.0 / compared as f64 };
    ui.label(fmt(
        "{both} records in both. {same}% of their values are the same.",
        &[("both", &n(&r["both"])), ("same", &format!("{share:.1}"))],
    ));
    if r["twice"].as_u64().unwrap_or(0) > 0 {
        ui.label(RichText::new(fmt("{n} are there twice: the first is compared.", &[("n", &n(&r["twice"]))])).color(t.amber));
    }
    let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    let of = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let right = clean::notes(&app.session.project, form.source.table, &form.source.name).right;
    let named = |d: &Value| mark(&[&of(d, "record"), &of(d, "field"), "entry", &of(d, "mine"), &of(d, "theirs")]);
    let all: Vec<Value> = list("differ").into_iter().filter(|d| !right.contains(&named(d))).collect();
    ui.add_space(6.0);
    ui.label(RichText::new(fmt("Different ({n})", &[("n", &all.len().to_string())])).size(15.0).strong().color(t.accent));
    let mut last = String::new();
    for d in all.iter().take(MAX_LINES) {
        let (record, field) = (of(d, "record"), of(d, "field"));
        let Some(row) = d["row"].as_u64().and_then(|r| usize::try_from(r).ok()) else { continue };
        ui.push_id((&record, &field), |ui| {
            if last != record {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.link(&record).on_hover_text(tl!("Open the record")).clicked() {
                        formview::open_record(app, form, row, &field);
                    }
                    ways_to(app, ui, form, row, &field);
                });
                last.clone_from(&record);
            }
            ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(title(form, &field)).color(t.text_dim));
                let (mine, theirs) = (of(d, "mine"), of(d, "theirs"));
                if ui.button(answer(form, &field, &mine)).on_hover_text(tl!("Keep this one, as it is here")).clicked() {
                    settle(app, form, &named(d), false);
                }
                if ui.button(answer(form, &field, &theirs)).on_hover_text(fmt("Take this one, from {file}", &[("file", with)])).clicked() {
                    let v = if theirs.is_empty() { Value::Null } else { json!(theirs) };
                    change(app, form, json!({"values": [{"row": row, "field": field, "value": v}]}));
                }
            });
        });
    }
    more(ui, all.len());
    for (k, label) in [("onlyHere", "Only here ({n})"), ("onlyThere", "Only in the other ({n})")] {
        let some = list(k);
        if some.is_empty() {
            continue;
        }
        egui::CollapsingHeader::new(fmt(label, &[("n", &n(&r[format!("{k}Count")]))])).id_salt(k).show(ui, |ui| {
            for d in some.iter().take(MAX_LINES) {
                match d["row"].as_u64().and_then(|r| usize::try_from(r).ok()) {
                    Some(row) => {
                        if ui.link(of(d, "record")).clicked() {
                            formview::open_record(app, form, row, "");
                        }
                    }
                    None => {
                        ui.label(d.as_str().unwrap_or_default());
                    }
                }
            }
            more(ui, some.len());
        });
    }
}

// The changes.

fn changes(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, form: &Form, made: Option<&(Vec<Change>, usize)>) {
    let Some((all, new)) = made else {
        let text = tl!(
            "Click Start Cleaning to keep the answers as collected. Every change after that is listed here, whether made in the form, on the map or in the spreadsheet."
        );
        ui.label(RichText::new(text).color(t.text_dim));
        return;
    };
    let notes = clean::notes(&app.session.project, form.source.table, &form.source.name);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(fmt("As collected: {name}", &[("name", &notes.kept)])).size(12.0).color(t.text_dim));
        if app.chrome.is_none()
            && ui.button(tl!("Log to Spreadsheet")).on_hover_text(tl!("This list as a table, to send or print")).clicked()
        {
            log(app, form);
        }
        if *new > 0 {
            let text = fmt("Keep {n} New Records", &[("n", &new.to_string())]);
            let tip = tl!("Records made since: keep them as collected too");
            if ui.button(text).on_hover_text(tip).clicked()
                && let Err(e) = keep(app, form)
            {
                app.session.notify(e, true);
            }
        }
    });
    if all.is_empty() {
        ui.label(RichText::new(tl!("Nothing was changed yet.")).color(t.text_dim));
    }
    for c in all.iter().take(MAX_LINES) {
        let id = mark(&[&c.key, &c.field]);
        ui.push_id((&id, c.of), |ui| {
            ui.horizontal_wrapped(|ui| {
                match c.row {
                    Some(row) => {
                        if ui.link(&c.key).on_hover_text(tl!("Open the record")).clicked() {
                            formview::open_record(app, form, row, &c.field);
                        }
                    }
                    None => {
                        ui.label(&c.key);
                    }
                }
                if c.what == What::Deleted {
                    ui.label(RichText::new(tl!("Deleted")).color(t.red));
                    ui.label(RichText::new(c.was.chars().take(80).collect::<String>()).color(t.text_dim));
                } else {
                    ui.label(RichText::new(title(form, &c.field)).color(t.text_dim));
                    ui.label(format!("{} → {}", answer(form, &c.field, &c.was), answer(form, &c.field, &c.now)));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                let was = notes.why.get(&id).cloned().unwrap_or_default();
                let mut why = app.ui.forms.cleaning.typed.get(&id).cloned().unwrap_or_else(|| was.clone());
                let r = ui.add(egui::TextEdit::singleline(&mut why).id_salt("why").hint_text(tl!("Why")).desired_width(180.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Why")));
                if r.changed() {
                    app.ui.forms.cleaning.typed.insert(id.clone(), why.clone());
                }
                if r.lost_focus() && why != was {
                    let mut p = form.source.params();
                    (p["mark"], p["text"]) = (json!(id), json!(why));
                    match app.run_by_user("form.settle", p) {
                        Ok(_) => {
                            app.ui.forms.cleaning.typed.remove(&id);
                        }
                        Err(e) => app.session.notify(e, true),
                    }
                }
                if ui.button(tl!("Put Back")).on_hover_text(tl!("As it was collected")).clicked() {
                    let p = match (c.what, c.row) {
                        (What::Deleted, _) | (_, None) => json!({"restore": [c.of]}),
                        (_, Some(row)) if c.field == PLACED => json!({"places": [{"row": row, "of": c.of}]}),
                        (_, Some(row)) => {
                            let v = if c.was.is_empty() { Value::Null } else { json!(c.was) };
                            json!({"values": [{"row": row, "field": c.field, "value": v}]})
                        }
                    };
                    change(app, form, p);
                }
            });
        });
    }
    more(ui, all.len());
}

/// The changes as a table of the project, in the Spreadsheet.
fn log(app: &mut RustGisApp, form: &Form) {
    let mut p = form.source.params();
    (p["key"], p["save"]) = (json!(key_of(form)), json!(true));
    match app.run_by_user("form.changes", p) {
        Ok(r) => {
            if let Some(name) = r["table"].as_str() {
                crate::sheetview::open_linked(app, crate::sheet::Link { table: true, name: name.to_string() });
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn survey() -> (RustGisApp, Form) {
        let mut app = RustGisApp::with_sample();
        formview::sample_for_tests(&mut app);
        for (i, v) in ["Trapeang", "Trapeang", "Trapeang", "trapeang", "Trapaeng"].iter().enumerate() {
            let place = json!({"type": "Point", "coordinates": [104.5 + i.min(3) as f64 * 0.001, 11.45]});
            let a = json!({"hh_id": format!("HH-10{i}"), "head_name": "A", "village": v, "land_ha": 1.0});
            app.run("form.save", json!({"layer": "Households", "attributes": a, "geometry": place})).unwrap();
        }
        let form = app.ui.forms.forms[0].clone();
        (app, form)
    }

    #[test]
    fn a_survey_is_cleaned() {
        let (mut app, form) = survey();
        assert!(changed(&mut app, &form).is_none() && cells(&mut app, false, "Households").is_empty());
        // One village spelt three ways; the first fix keeps what was collected.
        let all = spelt(&mut app, &form);
        let of: Vec<&Spelt> = all.iter().filter(|s| s.field == "village").collect();
        assert_eq!((of.len(), of[0].ways.len()), (1, 2), "a short word's letters are its own");
        respell(&mut app, &form, of[0], "Trapeang");
        let (made, new) = changed(&mut app, &form).unwrap();
        assert_eq!((made.len(), new, made[0].was.as_str()), (1, 0, "trapeang"));
        // The spreadsheet follows, and marks the cell.
        crate::sheetview::open_at(&mut app, link_of(&form), 0, "village");
        assert_eq!(crate::sheetview::in_step(&mut app, &link_of(&form)), [0]);
        assert!(change(&mut app, &form, json!({"values": [{"row": 0, "field": "village", "value": "Prey"}]})));
        assert_eq!(crate::sheetview::in_step(&mut app, &link_of(&form)), [0]);
        assert!(cells(&mut app, false, "Households").iter().any(|c| c.0 == 0 && c.1 == "village" && c.2));
        // A check left as it is isn't asked again, until it is.
        let checks = surveysummary::checked(&mut app, &form).unwrap().checks.clone();
        let c = checks.first().expect("something to check").clone();
        settle(&mut app, &form, &c.mark(), false);
        let s = surveysummary::checked(&mut app, &form).unwrap();
        assert_eq!((s.checks.len(), s.left.len()), (checks.len() - 1, 1));
        settle(&mut app, &form, &c.mark(), true);
        assert_eq!(surveysummary::checked(&mut app, &form).unwrap().checks.len(), checks.len());
        // A second entry, one value of it taken.
        picked(&mut app, "second.csv", b"hh_id,land_ha\nHH-100,3\nHH-101,1\n");
        let r = app.ui.forms.cleaning.compared.as_ref().unwrap().report.clone().unwrap();
        assert_eq!((r["both"].as_u64(), r["differCount"].as_u64()), (Some(2), Some(1)));
        // It draws, in each of its parts, wide and narrow.
        app.ui.forms.open_clean();
        for width in [1000.0, 380.0] {
            for part in [Part::Check, Part::Spelling, Part::Compare, Part::Changes] {
                app.ui.forms.cleaning.part = part;
                let mut fonts = false;
                let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(width, 760.0)).build_ui_state(
                    move |ui, app: &mut RustGisApp| {
                        if !fonts {
                            crate::theme::install_fonts(ui.ctx(), &[], None);
                            fonts = true;
                            return;
                        }
                        formview::show(app, ui);
                    },
                    app,
                );
                h.run_steps(4);
                match part {
                    Part::Changes => assert!(h.query_all_by_label("Put Back").count() == 2),
                    Part::Compare => assert!(h.query_by_label_contains("records in both").is_some()),
                    _ => {}
                }
                app = std::mem::replace(h.state_mut(), RustGisApp::with_sample());
            }
        }
    }
}
