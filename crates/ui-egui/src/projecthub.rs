//! The Project Contents tab ([`crate::doctabs::Doc::Contents`]): all that one project file holds,
//! from maps and data to results, the paper and its references, and files put with them (a
//! questionnaire, photos, a script); what still lies outside it; what is said of the research; how
//! the results were made; and what is missing before it is shared.

use base64::Engine as _;
use egui::{Color32, RichText, Ui, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::doctabs::{self, Doc};
use crate::document::{Block, Kind};
use crate::i18n::fmt;
use crate::theme::Tokens;

/// The project's setting key.
const KEY: &str = "research";
/// The largest file kept, and all of them together.
const MOST_FILE: usize = 40 << 20;
const MOST_ALL: usize = 150 << 20;

/// What is said of the research.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    pub title: String,
    pub authors: String,
    pub summary: String,
    pub keywords: String,
    pub sources: String,
    pub licence: String,
    pub contact: String,
    /// Its DOI, once a repository gave one, and its version.
    pub doi: String,
    pub version: String,
}

/// A file put with the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub name: String,
    pub note: String,
    /// Its bytes, in base64.
    pub data: String,
}

impl File {
    fn size(&self) -> usize {
        self.data.len() / 4 * 3
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(&self.data).unwrap_or_default()
    }
}

#[derive(Default)]
pub struct State {
    pub about: About,
    pub files: Vec<File>,
    pub pack: crate::datapackage::Pack,
    pub(crate) packed: crate::datapackage::Kept,
    find: String,
    /// Changes made, and those the project has (its files are too large to compare every second).
    changes: u64,
    kept: u64,
}

impl State {
    /// Something of it was changed.
    pub(crate) fn touch(&mut self) {
        self.changes += 1;
    }
}

/// Whether what is here changed since the project was saved.
pub(crate) fn unsaved(app: &RustGisApp) -> bool {
    app.ui.hub.changes != app.ui.hub.kept
}

/// Keeps it with the project (when saved).
pub fn keep_in_project(app: &mut RustGisApp) {
    if !unsaved(app) {
        return;
    }
    let st = &app.ui.hub;
    let empty = st.about == About::default() && st.files.is_empty() && st.pack == crate::datapackage::Pack::default();
    let v = json!({"about": st.about, "files": st.files, "pack": st.pack});
    let settings = &mut app.session.project.tool_settings;
    if empty {
        settings.remove(KEY);
    } else {
        settings.insert(KEY.to_string(), v);
    }
    app.ui.hub.kept = app.ui.hub.changes;
}

/// What the project now open keeps of it.
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    app.ui.hub = State {
        about: serde_json::from_value(v["about"].clone()).unwrap_or_default(),
        files: serde_json::from_value(v["files"].clone()).unwrap_or_default(),
        pack: serde_json::from_value(v["pack"].clone()).unwrap_or_default(),
        ..State::default()
    };
}

/// Puts a file with the project; one of its name takes its place.
pub(crate) fn attach(app: &mut RustGisApp, path: &str, bytes: &[u8]) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
    let st = &mut app.ui.hub;
    let all: usize = st.files.iter().filter(|f| f.name != name).map(File::size).sum();
    if bytes.len() > MOST_FILE || all + bytes.len() > MOST_ALL {
        let text = fmt("{name} is too large to keep in the project: 40 MB a file, 150 MB together", &[("name", &name)]);
        app.session.notify(text, true);
        return;
    }
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    match st.files.iter_mut().find(|f| f.name == name) {
        Some(f) => f.data = data,
        None => st.files.push(File { name, note: String::new(), data }),
    }
    st.changes += 1;
}

fn pick(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        open("attach");
    } else if let Some(path) = crate::dialogs::pick_open(&["*"], tl!("Any file")) {
        match std::fs::read(&path) {
            Ok(bytes) => attach(app, &path, &bytes),
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// Where a thing is.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    Inside,
    /// A file on this computer.
    Linked(String),
    /// Read from the web as it is drawn.
    Web,
}

/// What a click on a thing opens.
#[derive(Clone)]
enum Go {
    Map(String),
    Layout(String),
    Doc(Doc),
    None,
}

/// One thing the project holds.
struct Item {
    kind: &'static str,
    name: String,
    about: String,
    place: Place,
    go: Go,
}

fn items(app: &RustGisApp) -> Vec<Item> {
    let p = &app.session.project;
    let mut out: Vec<Item> = Vec::new();
    let n = |n: usize| rustgis_engine::render::plots::grouped(n);
    for m in &p.maps {
        let go = Go::Map(m.name.clone());
        let about = fmt("{n} layers", &[("n", &n(m.layers.len()))]);
        out.push(Item { kind: "Map", name: m.name.clone(), about, place: Place::Inside, go: go.clone() });
        for l in &m.layers {
            let web = |a: Option<&str>| a.is_some_and(|a| a.contains("://"));
            let place = if let Some(f) = l.linked_file() {
                Place::Linked(f.to_string())
            } else if l.is_streamed() || l.raster.as_ref().is_some_and(|r| r.embedded.is_none() && web(r.path.as_deref())) {
                Place::Web
            } else {
                Place::Inside
            };
            let about = if l.is_raster() {
                tl!("Raster").to_string()
            } else {
                l.feature_count().map(|c| fmt("{n} features", &[("n", &n(c as usize))])).unwrap_or_default()
            };
            out.push(Item { kind: "Layer", name: l.name.clone(), about, place, go: go.clone() });
        }
        for t in &m.tiles {
            let place = t.archive_file().map_or(Place::Web, |f| Place::Linked(f.to_string()));
            out.push(Item { kind: "Tiles", name: t.name.clone(), about: t.attribution.clone(), place, go: go.clone() });
        }
    }
    let mut add = |kind, name: String, about: String, go| out.push(Item { kind, name, about, place: Place::Inside, go });
    for t in &p.tables {
        add("Table", t.name.clone(), fmt("{n} rows", &[("n", &n(t.features.len()))]), Go::None);
    }
    for l in &p.layouts {
        add("Layout", l.name.clone(), format!("{:.0} × {:.0} mm", l.width, l.height), Go::Layout(l.name.clone()));
    }
    for s in app.ui.sheet.book.sheets.iter().filter(|s| !s.cells.is_empty()) {
        add("Sheet", s.name.clone(), fmt("{n} cells", &[("n", &n(s.cells.len()))]), Go::Doc(Doc::Spreadsheet));
    }
    if !app.ui.plan.tasks.is_empty() {
        let k = app.ui.plan.tasks.iter().filter(|t| !t.phase).count();
        add("Plan", tl!("Project Plan").to_string(), fmt("{n} tasks", &[("n", &n(k))]), Go::Doc(Doc::Plan));
    }
    for b in &app.session.project.books {
        add("Map Book", b.name.clone(), fmt("{n} pages", &[("n", &n(b.pages.len()))]), Go::Doc(Doc::Book));
    }
    for m in &app.ui.metro.maps {
        let name = if m.title.trim().is_empty() { m.name.clone() } else { m.title.clone() };
        add("Metro Map", name, fmt("{n} stations", &[("n", &n(m.stations.len()))]), Go::Doc(Doc::Metro));
    }
    for m in &app.ui.model3d.models {
        add("3D Model", m.name.clone(), fmt("{n} faces", &[("n", &n(m.faces()))]), Go::Doc(Doc::Model3d));
    }
    if !app.ui.dash.cards.is_empty() {
        let about = fmt("{n} cards", &[("n", &n(app.ui.dash.cards.len()))]);
        add("Dashboard", app.ui.dash.title.clone(), about, Go::Doc(Doc::Dashboard));
    }
    let results = crate::statistics::findings(app);
    if !results.is_empty() {
        add("Statistics", tl!("Results").to_string(), fmt("{n} results", &[("n", &n(results.len()))]), Go::Doc(Doc::Statistics));
    }
    let d = &app.ui.document;
    if !d.blocks.is_empty() {
        let title = d.blocks.iter().find(|b| b.kind == Kind::Title).map(|b| b.text.clone()).unwrap_or_default();
        let name = if title.trim().is_empty() { d.title.clone() } else { title };
        add("Document", name, fmt("{n} references", &[("n", &n(d.paper_look.refs.len()))]), Go::Doc(Doc::Document));
    }
    for f in &app.ui.forms.forms {
        add("Form", f.name.clone(), String::new(), Go::Doc(Doc::Form));
    }
    for x in &p.presentations {
        add("Presentation", x.name.clone(), fmt("{n} pages", &[("n", &n(x.pages.len()))]), Go::Doc(Doc::Presentation));
    }
    for x in &p.reports {
        add("Report", x.name.clone(), x.layer.clone(), Go::Doc(Doc::Report));
    }
    for x in &p.notebooks {
        add("Notebook", x.name.clone(), String::new(), Go::Doc(Doc::Notebook));
    }
    for x in &p.models {
        add("Model", x.name.clone(), String::new(), Go::None);
    }
    out
}

/// Something to put right before the project is shared.
struct Point {
    done: bool,
    text: &'static str,
    more: String,
}

fn points(app: &RustGisApp, items: &[Item], data: &[crate::datapackage::Thing]) -> Vec<Point> {
    let a = &app.ui.hub.about;
    let p = &app.session.project;
    let outside: Vec<&str> = items.iter().filter(|i| matches!(i.place, Place::Linked(_))).map(|i| i.name.as_str()).collect();
    let layers = || p.maps.iter().flat_map(|m| &m.layers);
    let unplaced: Vec<&str> = layers().filter(|l| l.dataset.crs_incomplete).map(|l| l.name.as_str()).collect();
    let few = |v: &[&str]| v.iter().take(4).copied().collect::<Vec<_>>().join(", ");
    let paper = app.ui.document.paper_look.on;
    let faults = if paper { crate::paper::check(app).iter().filter(|f| f.grave).count() } else { 0 };
    let results = !crate::statistics::findings(app).is_empty();
    let point = |done: bool, text: &'static str, more: String| Point { done, text, more: if done { String::new() } else { more } };
    let mut out = vec![
        point(!a.title.trim().is_empty() && !a.authors.trim().is_empty(), "A title and the authors", String::new()),
        point(!a.summary.trim().is_empty(), "What was asked and how, in a few lines", String::new()),
        point(!a.sources.trim().is_empty(), "Where the data are from, with their dates", String::new()),
        point(!a.licence.trim().is_empty(), "A licence, so others know what they may do with it", "CC BY 4.0".into()),
        point(outside.is_empty(), "All the data are in the file", few(&outside)),
        point(unplaced.is_empty(), "Every layer's coordinate system is known", few(&unplaced)),
    ];
    if !data.is_empty() {
        let (n, bare, people) = crate::datapackage::left(&app.ui.hub.pack, data);
        let few = few(&people.iter().map(String::as_str).collect::<Vec<_>>());
        out.push(point(people.is_empty(), "No column that may name people is packed", few));
        let said = fmt("{n} of {all} are: Data Package, below", &[("n", &(n - bare).to_string()), ("all", &n.to_string())]);
        out.push(point(bare == 0, "Every column of the data is described", said));
    }
    if results || !p.gp_history.is_empty() {
        // Its own part, or a paper's methods.
        let methods = |b: &crate::document::Block| {
            b.kind == crate::document::Kind::Heading && (b.text.to_lowercase().contains("method") || b.text.contains("វិធីសាស្ត្រ"))
        };
        let told = app.ui.document.blocks.iter().any(|b| b.text.starts_with(tl!("How the results were made")) || methods(b));
        out.push(point(told, "The Document says how the results were made", String::new()));
    }
    out.push(point(!unsaved_all(app), "Everything is saved", String::new()));
    if paper {
        out.push(point(
            faults == 0,
            "The paper has nothing that must be put right",
            fmt("{n} to put right: Paper, Check the Paper", &[("n", &faults.to_string())]),
        ));
    }
    out
}

fn unsaved_all(app: &RustGisApp) -> bool {
    app.unsaved()
}

/// What was done to the data and what was found, in order.
pub(crate) fn record(app: &RustGisApp) -> Vec<String> {
    let done = app.session.project.gp_history.iter().filter(|g| g.ok).map(|g| {
        let made = if g.outputs.is_empty() { String::new() } else { format!(" → {}", g.outputs.join(", ")) };
        // Its settings, shortly.
        let set: Vec<String> = g
            .params
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| !v.is_null() && !v.is_object() && v.as_array().is_none_or(|a| a.len() < 6))
            .map(|(k, v)| format!("{k} = {}", v.as_str().map_or_else(|| v.to_string(), str::to_string)))
            .filter(|t| t.len() < 80)
            .take(6)
            .collect();
        let set = if set.is_empty() { String::new() } else { format!(" ({})", set.join(", ")) };
        format!("{}{set}{made}", g.tool)
    });
    done.chain(crate::statistics::findings(app)).collect()
}

/// Puts the record in the Document, before the references, in place of an earlier one.
fn tell(app: &mut RustGisApp, record: &[String]) {
    let head = tl!("How the results were made").to_string();
    let version = format!("KHGIS {}", env!("CARGO_PKG_VERSION"));
    let st = &mut app.ui.document;
    if let Some(i) = st.blocks.iter().position(|b| b.kind == Kind::Heading && b.text == head) {
        let old = 1 + st
            .blocks
            .get(i + 1..)
            .unwrap_or_default()
            .iter()
            .take(2)
            .take_while(|b| matches!(b.kind, Kind::Text | Kind::Numbered))
            .count();
        st.blocks.drain(i..i + old);
    }
    let at = st.blocks.iter().rposition(|b| b.kind == Kind::References).unwrap_or(st.blocks.len());
    // (A sign that would make a part of it a citation or italics stays as it is.)
    let lines: Vec<String> = record.iter().map(|r| r.replace('\n', " ").replace('*', "×")).collect();
    let said = fmt("The steps below were run in {app}, in this order.", &[("app", &version)]);
    let new = [
        Block { text: head, ..Block::new(Kind::Heading) },
        Block { text: said, ..Block::new(Kind::Text) },
        Block { text: lines.join("\n"), ..Block::new(Kind::Numbered) },
    ];
    st.blocks.splice(at..at, new);
    st.go_to(at);
    doctabs::open(app, Doc::Document);
}

/// Saves the project as one file with its data in it.
fn save(app: &mut RustGisApp) {
    if app.services.download.is_some() || app.services.save_project.is_some() {
        let _ = app.run("ui.save", Value::Null).map_err(|e| app.session.notify(e, true));
        return;
    }
    let name = format!("{}.rgispkg", app.session.project.name);
    if let Some(path) = crate::dialogs::pick_save(&name, &["rgispkg"], tl!("One file with all its data")) {
        let _ = app.run("project.package", json!({"path": path})).map_err(|e| app.session.notify(e, true));
    }
}

fn size(n: usize) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / f64::from(1 << 20)) } else { format!("{:.0} KB", (n as f64 / 1024.0).max(1.0)) }
}

/// The Project Contents tab, filling `ui`.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let items = items(app);
    let data = crate::datapackage::things(app);
    egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::vertical().id_salt("project_contents").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(980.0));
                ui.spacing_mut().button_padding = vec2(6.0, 2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&app.session.project.name).size(16.0).strong());
                    let r = ui.button(tl!("Save as One File"));
                    if r.on_hover_text(tl!("The maps, data, sheets, results, paper, slides and files below, in one project file")).clicked()
                    {
                        save(app);
                    }
                });
                let outside = items.iter().filter(|i| i.place != Place::Inside).count();
                let said = if outside == 0 {
                    tl!("All of it is in the project file.").to_string()
                } else {
                    fmt("{n} of these are read from elsewhere: marked below.", &[("n", &outside.to_string())])
                };
                ui.label(RichText::new(said).small().color(t.text_dim));
                ui.add_space(4.0);
                plan(app, ui, &t);
                ready(app, ui, &t, &items, &data);
                contents(app, ui, &t, &items);
                files(app, ui, &t);
                about(app, ui);
                section(ui, "package", tl!("Data Package"), false, |ui| crate::datapackage::panel(app, ui, &t));
                history(app, ui, &t);
            });
        });
    });
}

fn section(ui: &mut Ui, id: &str, name: &str, open: bool, inside: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(name).strong()).id_salt(("hub", id)).default_open(open).show(ui, inside);
}

/// How the plan stands, and the way to it.
fn plan(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    section(ui, "plan", tl!("Project Plan"), true, |ui| {
        ui.horizontal_wrapped(|ui| {
            let s = crate::plan::standing(app);
            if ui.button(tl!(if s.is_some() { "Open the Plan" } else { "Make a Plan" })).clicked() {
                doctabs::open(app, Doc::Plan);
            }
            let Some(s) = s else {
                ui.label(RichText::new(tl!("Tasks on a timeline, with who does them and how far they are")).small().color(t.text_dim));
                return;
            };
            ui.add(egui::ProgressBar::new(s.percent as f32 / 100.0).desired_width(120.0).desired_height(8.0));
            ui.label(RichText::new(format!("{:.0}%", s.percent)).small().strong());
            if !s.late.is_empty() {
                let n = fmt("{n} late", &[("n", &s.late.len().to_string())]);
                ui.label(RichText::new(n).small().color(t.red)).on_hover_text(s.late.join("\n"));
            }
            for (name, end) in s.next.iter().take(3) {
                ui.label(RichText::new(format!("{name} ({})", crate::plan::said(*end))).small().color(t.text_dim));
            }
        });
    });
}

fn ready(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, items: &[Item], data: &[crate::datapackage::Thing]) {
    let all = points(app, items, data);
    let done = all.iter().filter(|p| p.done).count();
    let name = format!("{} {done}/{}", tl!("Ready to Share"), all.len());
    let mut plan = false;
    section(ui, "ready", &name, true, |ui| {
        if done < all.len() {
            plan = ui.small_button(tl!("Put What Is Missing in the Plan")).clicked();
        }
        for p in &all {
            let (sign, c) =
                if p.done { ("✔", Color32::from_rgb(0x2E, 0x7D, 0x32)) } else { ("○", Color32::from_rgb(0xB2, 0x6A, 0x00)) };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(sign).color(c));
                ui.label(tl!(p.text));
                if !p.more.is_empty() {
                    ui.label(RichText::new(&p.more).small().color(t.text_dim));
                }
            });
        }
    });
    if plan {
        let names: Vec<String> = all.iter().filter(|p| !p.done).map(|p| tl!(p.text).to_string()).collect();
        crate::plan::add_named(app, tl!("Before sharing"), &names);
        doctabs::open(app, Doc::Plan);
    }
}

fn contents(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, items: &[Item]) {
    let name = format!("{} {}", tl!("In This Project"), items.len());
    let mut go = Go::None;
    section(ui, "contents", &name, true, |ui| {
        if items.len() > 12 {
            let r = ui.add(egui::TextEdit::singleline(&mut app.ui.hub.find).hint_text(tl!("Find by name")).desired_width(220.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Find by name")));
        }
        let find = app.ui.hub.find.to_lowercase();
        egui::Grid::new("hub_items").num_columns(4).striped(true).spacing(vec2(14.0, 3.0)).show(ui, |ui| {
            for i in items.iter().filter(|i| find.is_empty() || i.name.to_lowercase().contains(&find)) {
                ui.label(RichText::new(tl!(i.kind)).small().color(t.text_dim));
                let name = if i.name.trim().is_empty() { tl!(i.kind).to_string() } else { i.name.chars().take(60).collect() };
                if matches!(i.go, Go::None) {
                    ui.label(name);
                } else if ui
                    .add(egui::Label::new(RichText::new(name).color(t.accent)).sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    go = i.go.clone();
                }
                ui.label(RichText::new(i.about.chars().take(50).collect::<String>()).small());
                match &i.place {
                    Place::Inside => ui.label(RichText::new(tl!("In the file")).small().color(Color32::from_rgb(0x2E, 0x7D, 0x32))),
                    Place::Web => ui
                        .label(RichText::new(tl!("From the web")).small().color(t.text_dim))
                        .on_hover_text(tl!("Read from its address as it is drawn: it needs the internet")),
                    Place::Linked(f) => {
                        ui.label(RichText::new(tl!("Linked file")).small().color(Color32::from_rgb(0xB2, 0x6A, 0x00))).on_hover_text(f)
                    }
                };
                ui.end_row();
            }
        });
    });
    match go {
        Go::Map(n) => crate::tabgroups::show(app, &crate::tabgroups::Tab::Map(0, n)),
        Go::Layout(n) => crate::tabgroups::show(app, &crate::tabgroups::Tab::Layout(0, n)),
        Go::Doc(d) => doctabs::open(app, d),
        Go::None => {}
    }
}

fn files(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let all: usize = app.ui.hub.files.iter().map(File::size).sum();
    let name = format!("{} {}", tl!("Files"), app.ui.hub.files.len());
    let (mut remove, mut open) = (None, None);
    section(ui, "files", &name, true, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tl!("Add a File…")).clicked() {
                pick(app);
            }
            let said = if app.ui.hub.files.is_empty() {
                tl!("A questionnaire, a permit, photos, an article, a script: kept in the project file").to_string()
            } else {
                size(all)
            };
            ui.label(RichText::new(said).small().color(t.text_dim));
        });
        let st = &mut app.ui.hub;
        egui::Grid::new("hub_files").num_columns(4).striped(true).spacing(vec2(14.0, 3.0)).show(ui, |ui| {
            for (i, f) in st.files.iter_mut().enumerate() {
                ui.label(&f.name);
                ui.label(RichText::new(size(f.size())).small());
                let r = ui.add(egui::TextEdit::singleline(&mut f.note).hint_text(tl!("What it is")).desired_width(240.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("What it is")));
                if r.changed() {
                    st.changes += 1;
                }
                ui.horizontal(|ui| {
                    if ui.small_button(tl!("Save…")).on_hover_text(tl!("A copy on this device")).clicked() {
                        open = Some(i);
                    }
                    if ui.small_button("×").on_hover_text(tl!("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
                ui.end_row();
            }
        });
    });
    if let Some(f) = open.and_then(|i| app.ui.hub.files.get(i).cloned()) {
        let bytes = f.bytes();
        let ending = f.name.rsplit_once('.').map_or("", |e| e.1).to_string();
        crate::document::save(app, &f.name, &ending, &f.name, bytes);
    }
    if let Some(i) = remove {
        app.ui.hub.files.remove(i);
        app.ui.hub.changes += 1;
    }
}

fn about(app: &mut RustGisApp, ui: &mut Ui) {
    let mut a = app.ui.hub.about.clone();
    section(ui, "about", tl!("About the Research"), true, |ui| {
        egui::Grid::new("hub_about").num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
            for (name, hint, rows, v) in [
                ("Title", "", 1, &mut a.title),
                ("Authors", "", 1, &mut a.authors),
                ("Summary", "What was asked, where, when and how", 3, &mut a.summary),
                ("Keywords", "", 1, &mut a.keywords),
                ("Data sources", "Each with its owner, date and address", 2, &mut a.sources),
                ("Licence", "CC BY 4.0", 1, &mut a.licence),
                ("Contact", "", 1, &mut a.contact),
                ("Version", "1.0", 1, &mut a.version),
                ("DOI", "10.5281/zenodo.1234567", 1, &mut a.doi),
            ] {
                ui.label(tl!(name));
                let w = (ui.available_width() - 10.0).clamp(160.0, 560.0);
                let hint = if hint.is_empty() { "" } else { tl!(hint) };
                let r = ui.add(egui::TextEdit::multiline(v).hint_text(hint).desired_rows(rows).desired_width(w));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!(name)));
                ui.end_row();
            }
        });
        let d = &app.ui.document;
        let of = |k: Kind| d.blocks.iter().find(|b| b.kind == k).map(|b| b.text.trim().to_string()).filter(|t| !t.is_empty());
        if let Some(title) = of(Kind::Title)
            && ui.small_button(tl!("Take from the Document")).on_hover_text(tl!("Its title, authors, abstract and keywords")).clicked()
        {
            a.title = title;
            for (k, v) in [(Kind::Authors, &mut a.authors), (Kind::Abstract, &mut a.summary), (Kind::Keywords, &mut a.keywords)] {
                if let Some(t) = of(k) {
                    *v = t;
                }
            }
        }
    });
    if a != app.ui.hub.about {
        app.ui.hub.about = a;
        app.ui.hub.changes += 1;
    }
}

fn history(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let all = record(app);
    let name = format!("{} {}", tl!("How the Results Were Made"), all.len());
    let mut put = false;
    section(ui, "history", &name, false, |ui| {
        if all.is_empty() {
            ui.label(RichText::new(tl!("The tools and statistics you run are listed here, in order.")).small().color(t.text_dim));
            return;
        }
        put = ui.button(tl!("Put in the Document")).on_hover_text(tl!("As a numbered list, so others can do the same again")).clicked();
        for (i, l) in all.iter().enumerate() {
            ui.label(RichText::new(format!("{}. {l}", i + 1)).small());
        }
    });
    if put {
        tell(app, &all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_keeps_all_of_it_and_says_what_is_missing() {
        let mut app = RustGisApp::with_sample();
        crate::document::keep_in_project(&mut app);
        assert!(!unsaved(&app));
        attach(&mut app, "/home/x/survey form.pdf", b"%PDF-1.7 made up");
        attach(&mut app, "survey form.pdf", b"%PDF-1.7 newer");
        app.ui.hub.about.licence = "CC BY 4.0".into();
        assert!(unsaved(&app) && app.ui.hub.files.len() == 1);
        let list = items(&app);
        assert!(list.iter().any(|i| i.kind == "Map") && list.iter().any(|i| i.kind == "Layer"));
        let data = crate::datapackage::things(&mut app);
        let left = points(&app, &list, &data);
        assert!(
            left.iter().any(|p| !p.done && p.text.starts_with("A title")) && left.iter().any(|p| p.done && p.text.starts_with("A licence"))
        );
        keep_in_project(&mut app);
        assert!(!unsaved(&app));
        let files = app.ui.hub.files.clone();
        app.ui.hub = State::default();
        follow_project(&mut app);
        assert_eq!(app.ui.hub.files, files);
        assert_eq!(app.ui.hub.about.licence, "CC BY 4.0");
        // The record stands once in the Document, however often it is put there.
        for _ in 0..2 {
            tell(&mut app, &["Buffer (distance = 500) → Buffer".to_string()]);
        }
        assert_eq!(app.ui.document.blocks.len(), 3);
    }
}
