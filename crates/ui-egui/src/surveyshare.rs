//! Sending a survey filled in on this phone, and combining the copies sent back: the review the
//! Form tab and a phone's sheet show in the form's place, over `form.compare` and `form.combine`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use egui::{RichText, Ui};
use rustgis_engine::cmd::combine;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::formview::{self, Fill, Form, Item, Source};
use crate::i18n::fmt;
use crate::theme::Tokens;

/// The most differing values shown for a record.
const MAX_VALUES: usize = 12;

#[derive(Default)]
pub struct State {
    /// The copies picked: each file's name and text; the first is under review.
    files: VecDeque<(String, String)>,
    /// What `form.compare` said of the first.
    report: Option<Value>,
    /// The choices made otherwise than it makes them, by record.
    choices: BTreeMap<String, String>,
    /// Sending: the name being typed.
    sending: Option<String>,
}

/// Whether a review or the sending is up, in the form's place.
pub(crate) fn up(app: &RustGisApp) -> bool {
    let st = &app.ui.survey;
    st.report.is_some() || st.sending.is_some()
}

/// The two items of the forms' menu.
pub(crate) fn menu(app: &mut RustGisApp, ui: &mut Ui) {
    if ui.button(tl!("Send My Survey…")).on_hover_text(tl!("This project as a file, to combine with the others' in the office")).clicked()
    {
        start_sending(app);
        ui.close();
    }
    if ui.button(tl!("Combine Surveys…")).on_hover_text(tl!("The files sent from the phones, into this project")).clicked() {
        pick(app);
        ui.close();
    }
    if ui
        .button(tl!("Answers from KoBo…"))
        .on_hover_text(tl!("What was collected with this form in KoBoToolbox: Data, Downloads, XLS or CSV"))
        .clicked()
    {
        pick_answers(app);
        ui.close();
    }
}

/// Asks whose survey it is, once what is being filled in is saved: the file holds it too. What
/// can't be saved stays up, said at its field.
fn start_sending(app: &mut RustGisApp) {
    if formview::settled(app) {
        app.ui.survey.sending = Some(combine::memory(&app.session.project).who);
    } else {
        app.session.notify(tl!("Save the record being filled in first."), true);
    }
}

fn pick_answers(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        open("answers");
    } else if let Some(path) = crate::dialogs::pick_open(&["xlsx", "xls", "csv"], tl!("Answers from KoBo")) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                answers(app, &name, &bytes);
            }
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// Puts a KoBo download's answers in the form shown.
pub(crate) fn answers(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    use base64::Engine;
    app.ui.forms.failed.clear();
    let Some(form) = app.ui.forms.forms.get(app.ui.forms.shown()).cloned() else {
        app.ui.forms.failed = tl!("Open the form first (New Form, KoBo Form), then its answers.").to_string();
        return;
    };
    if !formview::settled(app) {
        app.session.notify(tl!("Save the record being filled in first."), true);
        return;
    }
    let linked: Vec<Form> =
        form.items.iter().filter_map(|i| if let Item::Linked(l) = i { Some(formview::under_form(app, l)) } else { None }).collect();
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    let p = json!({"data": data, "fileName": name, "form": form, "linked": linked});
    if !app.session.map().editing.settings.enabled
        && let Err(e) = app.run("edit.enable", json!({"on": true}))
    {
        app.ui.forms.failed = e;
        return;
    }
    match app.run_by_user("form.answers", p) {
        Ok(r) => {
            app.map.invalidate();
            // As they were collected, to tell what is cleaned after.
            if r["added"].as_u64().unwrap_or(0) > 0
                && let Err(e) = crate::surveyclean::keep(app, &form)
            {
                app.session.notify(e, true);
            }
            let mut text =
                fmt("{added} records added, {already} were here already", &[("added", &n(&r["added"])), ("already", &n(&r["already"]))]);
            if r["linked"].as_u64().unwrap_or(0) > 0 {
                text = format!("{text}. {}", fmt("{n} linked records", &[("n", &n(&r["linked"]))]));
            }
            let mut notes = Vec::new();
            if r["noPlace"].as_u64().unwrap_or(0) > 0 {
                notes.push(fmt("Records with no place: {n}", &[("n", &n(&r["noPlace"]))]));
            }
            let all = |k: &str| r[k].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
            notes.extend(all("left").into_iter().map(|h| fmt("Column left out: {name}", &[("name", &h)])));
            notes.extend(all("odd").into_iter().map(|h| fmt("Not an answer the form knows: {name}", &[("name", &h)])));
            app.ui.forms.notes = notes;
            app.ui.forms.open_summary();
            if !form.source.table && r["added"].as_u64().unwrap_or(0) > 0 {
                // Where they are; with none placed, the map stays as it is.
                let _ = app.run("layer.zoomTo", json!({"layer": form.source.name}));
            }
            app.session.notify(text, false);
        }
        Err(e) => app.ui.forms.failed = format!("{name}: {e}"),
    }
}

fn pick(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        open("survey");
        return;
    }
    if let Some(path) = crate::dialogs::pick_open(&["kgis", "rgis", "txt"], tl!("KHGIS project")) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                received(app, &name, bytes);
            }
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// A copy picked: reviewed now, or after those picked before it.
pub(crate) fn received(app: &mut RustGisApp, name: &str, bytes: Vec<u8>) {
    let Ok(text) = rustgis_engine::project::file_text(bytes) else {
        app.session.notify(fmt("{file} isn't a KHGIS project", &[("file", name)]), true);
        return;
    };
    app.ui.survey.files.push_back((name.to_string(), text));
    if app.ui.survey.report.is_none() {
        review_next(app);
    }
}

/// The parameters of `form.compare` and `form.combine` for the first copy.
fn params(app: &RustGisApp) -> Option<Value> {
    let (name, text) = app.ui.survey.files.front()?;
    Some(json!({"text": text, "fileName": name, "forms": specs(app)}))
}

/// The project's forms as the engine combines them, but those of records linked under another's.
fn specs(app: &RustGisApp) -> Vec<Value> {
    let forms = &app.ui.forms.forms;
    let at = |s: &Source| if s.table { json!({"table": s.name}) } else { json!({"layer": s.name}) };
    let under = |s: &Source| forms.iter().flat_map(|f| &f.items).any(|i| matches!(i, Item::Linked(l) if l.source == *s));
    let mut seen: Vec<&Source> = Vec::new();
    let mut list = Vec::new();
    for f in forms {
        if under(&f.source) || seen.contains(&&f.source) {
            continue;
        }
        seen.push(&f.source);
        let mut v = at(&f.source);
        if let Some(k) = number_of(f) {
            v["key"] = json!(k);
        }
        v["linked"] = f
            .items
            .iter()
            .filter_map(|i| if let Item::Linked(l) = i { Some(l) } else { None })
            .map(|l| {
                let mut v = at(&l.source);
                (v["key"], v["parentKey"]) = (json!(l.key), json!(l.parent));
                v
            })
            .collect();
        list.push(v);
    }
    list
}

/// Whose copy each record of `form` came from, by its number.
pub(crate) fn senders(app: &RustGisApp, form: &Form) -> BTreeMap<String, String> {
    let name = if form.source.table { "table" } else { "layer" };
    let one: Vec<Value> = specs(app).into_iter().filter(|f| f[name].as_str() == Some(form.source.name.as_str())).collect();
    combine::senders(&app.session, &json!(one))
}

/// The field that numbers a form's records: the one filled in with the next number, else the one
/// its linked records are found by.
pub(crate) fn number_of(f: &Form) -> Option<&str> {
    let number = f.items.iter().find_map(|i| match i {
        Item::Field(f) if f.fill == Fill::Number => Some(f.field.as_str()),
        _ => None,
    });
    number.or_else(|| f.items.iter().find_map(|i| if let Item::Linked(l) = i { Some(l.parent.as_str()) } else { None }))
}

/// Reviews the first copy waiting, passing over those that can't be read, which are said.
fn review_next(app: &mut RustGisApp) {
    app.ui.survey.report = None;
    app.ui.survey.choices.clear();
    if app.ui.forms.forms.is_empty() && !app.ui.survey.files.is_empty() {
        app.ui.survey.files.clear();
        app.session.notify(tl!("Open the survey's project here first: the files are combined into its forms."), true);
        return;
    }
    while let Some(p) = params(app) {
        match app.run("form.compare", p) {
            Ok(v) => {
                app.ui.survey.report = Some(v);
                return;
            }
            Err(e) => {
                let name = app.ui.survey.files.pop_front().map(|f| f.0).unwrap_or_default();
                app.session.notify(format!("{name}: {e}"), true);
            }
        }
    }
}

/// Sending or the review, in the form's place.
pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    if app.ui.survey.sending.is_some() {
        send_panel(app, ui, t);
    } else {
        review(app, ui, t);
    }
}

fn send_panel(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let Some(mut who) = app.ui.survey.sending.take() else { return };
    let (mut send, mut cancel) = (false, false);
    let l = ui.label(RichText::new(tl!("Your name")).strong());
    ui.add(egui::TextEdit::singleline(&mut who).desired_width(ui.available_width().min(260.0))).labelled_by(l.id);
    ui.label(RichText::new(tl!("The office sees whose survey it is by it.")).color(t.text_dim));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        send = ui.add_enabled(!who.trim().is_empty(), egui::Button::new(RichText::new(tl!("Send")).strong())).clicked();
        cancel = ui.button(tl!("Cancel")).clicked();
    });
    if send {
        if let Err(e) = self::send(app, who.trim()) {
            app.session.notify(e, true);
            app.ui.survey.sending = Some(who);
        }
    } else if !cancel {
        app.ui.survey.sending = Some(who);
    }
}

/// The project as a file named by its survey, who filled it in and the day.
fn file_for(app: &mut RustGisApp, who: &str) -> Result<(String, String), String> {
    let mut m = combine::memory(&app.session.project);
    if m.who != who {
        m.who = who.to_string();
        combine::remember(&mut app.session.project, &m);
    }
    formview::keep_in_project(app);
    let survey = app.ui.forms.shown_name().unwrap_or_else(|| app.session.project.name.clone());
    let stem = rustgis_engine::qgispkg::title_file(&format!("{survey} {who} {}", crate::document::today()));
    let (text, _) = app.session.project.saved_text(None)?;
    Ok((format!("{stem}.{}", rustgis_engine::project::EXTENSION), text))
}

fn send(app: &mut RustGisApp, who: &str) -> Result<(), String> {
    let (name, text) = file_for(app, who)?;
    // (Sent as text: phones share a file they know, and it opens the same.)
    let bytes = Arc::new(text.into_bytes());
    if matches!(app.services.share_file.as_ref().map(|s| s(&name, bytes.clone())), Some(Ok(()))) {
        return Ok(());
    }
    if app.services.download.is_some() {
        app.download_bytes(&name, bytes.to_vec());
        return Ok(());
    }
    if let Some(path) = crate::dialogs::pick_save(&name, &["kgis"], tl!("KHGIS project")) {
        let bytes = rustgis_engine::project::file_bytes(&path, String::from_utf8_lossy(&bytes).into_owned())?;
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn n(v: &Value) -> String {
    v.as_u64().unwrap_or(0).to_string()
}

fn review(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let Some(report) = app.ui.survey.report.take() else { return };
    let who = report["who"].as_str().unwrap_or_default().to_string();
    let forms = report["forms"].as_array().cloned().unwrap_or_default();
    let (mut go, mut skip) = (false, false);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(fmt("Survey from {who}", &[("who", &who)])).size(15.0).strong().color(t.accent));
        go = ui.add_enabled(!forms.is_empty(), egui::Button::new(RichText::new(tl!("Combine")).strong())).clicked();
        skip = ui.button(tl!("Leave It Out")).clicked();
        let more = app.ui.survey.files.len().saturating_sub(1);
        if more > 0 {
            ui.label(RichText::new(fmt("{n} more after it", &[("n", &more.to_string())])).color(t.text_dim));
        }
    });
    ui.separator();
    egui::ScrollArea::vertical().id_salt("survey_review").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 10.0).min(820.0));
        for f in &forms {
            let name = f["name"].as_str().unwrap_or_default();
            ui.label(RichText::new(name).strong());
            ui.label(fmt(
                "New: {new}. The same here: {same}. Combined before: {known}. To check: {differ}.",
                &[("new", &n(&f["new"])), ("same", &n(&f["same"])), ("known", &n(&f["known"])), ("differ", &n(&f["differing"]))],
            ));
            let extra: Vec<&str> = f["extraFields"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !extra.is_empty() {
                let text = fmt("Fields left out, as this project lacks them: {fields}", &[("fields", &extra.join(", "))]);
                ui.label(RichText::new(text).color(t.amber));
            }
            for d in f["differ"].as_array().into_iter().flatten() {
                record(app, ui, t, name, d, &who);
            }
            ui.add_space(8.0);
        }
        for l in report["left"].as_array().into_iter().flatten() {
            let text = match l["why"].as_str() {
                Some("missingHere") => "{name} isn't in this project.",
                Some("missingThere") => "{name} isn't in this file.",
                _ => "{name} is kept in another coordinate system in this file.",
            };
            ui.label(RichText::new(fmt(text, &[("name", l["name"].as_str().unwrap_or_default())])).color(t.amber));
        }
    });
    if go {
        match combine_first(app) {
            Ok(text) => {
                app.session.notify(text, false);
                app.ui.survey.files.pop_front();
                review_next(app);
            }
            Err(e) => {
                app.session.notify(e, true);
                app.ui.survey.report = Some(report);
            }
        }
    } else if skip {
        app.ui.survey.files.pop_front();
        review_next(app);
    } else {
        app.ui.survey.report = Some(report);
    }
}

/// Two records of one number: what differs, and which is kept.
fn record(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, of: &str, d: &Value, who: &str) {
    let id = d["id"].as_str().unwrap_or_default();
    egui::Frame::NONE.fill(t.pane).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(egui::Margin::same(8)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            let why = match (d["one"].as_bool(), d["other"].as_str()) {
                (Some(true), Some("")) => tl!("Changed here too").to_string(),
                (Some(true), Some(other)) => fmt("{who} changed it too", &[("who", other)]),
                (Some(true), None) => tl!("Changed").to_string(),
                _ => tl!("Two records with this number").to_string(),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(d["key"].as_str().unwrap_or_default()).strong());
                ui.label(RichText::new(why).color(t.text_dim));
            });
            let values: Vec<&Value> = d["values"].as_array().into_iter().flatten().collect();
            let bars = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
            egui::ScrollArea::horizontal().id_salt(("survey_values", id)).scroll_bar_visibility(bars).show(ui, |ui| {
                egui::Grid::new(("survey_grid", id)).striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                    ui.label("");
                    ui.label(RichText::new(tl!("Here")).small().color(t.text_dim));
                    ui.label(RichText::new(who).small().color(t.text_dim));
                    ui.end_row();
                    for v in values.iter().take(MAX_VALUES) {
                        // As the form says it: a question's label, a choice's name.
                        let form = app.ui.forms.forms.iter().find(|f| f.source.name.eq_ignore_ascii_case(of));
                        let field = form.and_then(|f| {
                            f.items.iter().find_map(|i| match i {
                                Item::Field(x) if v[3].as_str() == Some(x.field.as_str()) => Some((f, x)),
                                _ => None,
                            })
                        });
                        for (i, c) in v.as_array().into_iter().flatten().take(3).enumerate() {
                            let c = c.as_str().unwrap_or_default();
                            let c = match field {
                                Some((_, x)) if i == 0 => formview::label_of(x).to_string(),
                                Some((f, x)) => formview::shown_value(f, x, c),
                                None => c.to_string(),
                            };
                            let c = if c.is_empty() { "–".to_string() } else { c };
                            ui.label(if i == 0 { RichText::new(c).color(t.text_dim) } else { RichText::new(c) });
                        }
                        ui.end_row();
                    }
                    if d["moved"].as_bool() == Some(true) {
                        ui.label(RichText::new(tl!("Place")).color(t.text_dim));
                        ui.label("");
                        ui.label(tl!("elsewhere"));
                        ui.end_row();
                    }
                });
            });
            let now = app.ui.survey.choices.get(id).cloned().unwrap_or_else(|| d["choice"].as_str().unwrap_or("mine").to_string());
            ui.horizontal_wrapped(|ui| {
                for (v, label, tip) in [
                    ("both", tl!("Keep Both"), tl!("Two households: the one from the file gets the next number")),
                    ("theirs", tl!("Take the File's"), tl!("One household: as the file has it")),
                    ("mine", tl!("Keep This One"), tl!("One household: as it is here")),
                ] {
                    if ui.selectable_label(now == v, label).on_hover_text(tip).clicked() {
                        app.ui.survey.choices.insert(id.to_string(), v.to_string());
                    }
                }
            });
        },
    );
    ui.add_space(4.0);
}

/// Combines the first copy as reviewed; what was done.
fn combine_first(app: &mut RustGisApp) -> Result<String, String> {
    // What is being filled in is saved first, so it is compared with the copy too.
    if !formview::settled(app) {
        return Err(tl!("Save the record being filled in first.").to_string());
    }
    let mut p = params(app).ok_or("no file")?;
    p["choices"] = json!(app.ui.survey.choices);
    if !app.session.map().editing.settings.enabled {
        app.run("edit.enable", json!({"on": true}))?;
    }
    let r = app.run_by_user("form.combine", p)?;
    app.map.invalidate();
    let mut text = fmt(
        "From {who}: {added} added, {changed} changed, {kept} kept as here",
        &[
            ("who", r["who"].as_str().unwrap_or_default()),
            ("added", &n(&r["added"])),
            ("changed", &n(&r["changed"])),
            ("kept", &n(&r["kept"])),
        ],
    );
    let numbers: Vec<String> = r["renumbered"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| Some(format!("{} → {}", x[0].as_str()?, x[1].as_str()?)))
        .take(10)
        .collect();
    if !numbers.is_empty() {
        text.push_str(". ");
        text.push_str(&fmt("New numbers: {list}", &[("list", &numbers.join(", "))]));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy sent from a phone is picked in the office, reviewed and combined.
    #[test]
    fn a_survey_is_sent_and_combined() {
        let mut app = RustGisApp::with_sample();
        formview::sample_for_tests(&mut app);
        let homes = |app: &RustGisApp| app.session.map().layer_by_name("Households").unwrap().dataset.features.len();
        // The phone's: a household more, and one of the three changed.
        let (_, start) = file_for(&mut app, "Dara").unwrap();
        let place = json!({"type": "Point", "coordinates": [104.5, 11.4]});
        app.run("form.save", json!({"layer": "Households", "attributes": {"hh_id": "HH-004", "head_name": "Sok"}, "geometry": place}))
            .unwrap();
        app.run("form.save", json!({"layer": "Households", "row": 0, "attributes": {"land_ha": 5}})).unwrap();
        let (name, sent) = file_for(&mut app, "Dara").unwrap();
        assert!(name.starts_with("Households_Dara_") && name.ends_with(".kgis"), "{name}");
        // One still being typed is saved before it is sent.
        formview::type_for_tests(&mut app, "head_name", "Typed");
        start_sending(&mut app);
        assert!(app.ui.survey.sending.take().is_some());
        assert!(file_for(&mut app, "Dara").unwrap().1.contains("Typed"));
        formview::type_for_tests(&mut app, "head_name", "");
        start_sending(&mut app);
        assert!(app.ui.survey.sending.is_none(), "a needed field is empty");
        // The office's, as it was at the start.
        app.run("project.openText", json!({"text": start})).unwrap();
        formview::follow_project(&mut app);
        assert_eq!(homes(&app), 3);
        app.open_picked(&format!("{}{name}", crate::SURVEY_PICK), sent.as_bytes()).unwrap();
        app.open_picked(&format!("{}{name}", crate::SURVEY_PICK), sent.as_bytes()).unwrap();
        assert!(up(&app));
        let report = app.ui.survey.report.clone().unwrap();
        assert_eq!((&report["who"], &report["forms"][0]["new"], &report["forms"][0]["differing"]), (&json!("Dara"), &json!(1), &json!(1)));
        for width in [900.0, 380.0] {
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(width, 700.0)).build_ui_state(
                move |ui, app: &mut RustGisApp| {
                    if !fonts {
                        crate::theme::install_fonts(ui.ctx(), &[], None);
                        fonts = true;
                        return;
                    }
                    let t = Tokens::get(ui.ctx());
                    show(app, ui, &t);
                },
                app,
            );
            h.run_steps(4);
            assert!(up(h.state()));
            app = std::mem::replace(h.state_mut(), RustGisApp::with_sample());
        }
        let said = combine_first(&mut app).unwrap();
        assert!(said.contains("1 added, 1 changed"), "{said}");
        assert_eq!(homes(&app), 4);
        // The second file is the same: nothing new in it.
        app.ui.survey.files.pop_front();
        review_next(&mut app);
        assert_eq!(app.ui.survey.report.as_ref().unwrap()["forms"][0]["known"], 4);
    }
}
