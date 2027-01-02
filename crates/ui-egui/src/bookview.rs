//! The Map Book tab: a book of layouts lying open, turned page by page as a real one, or all its
//! pages side by side to put in order; made whole as an atlas, and exported to print.

use std::collections::HashMap;

use egui::{Color32, Key, Mesh, Modifiers, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureId, Ui, pos2, vec2};
use rustgis_engine::cmd::book::{COVERS, KINDS};
use rustgis_engine::map::book::{Book, Part};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::Tokens;

/// How long a page takes to turn, in seconds.
const TURN: f32 = 0.75;
/// The small pictures of the pages side by side, in dots an inch.
const SMALL: f64 = 26.0;
/// Pages kept drawn sharp.
const KEPT: usize = 14;

/// A page drawn.
struct Drawn {
    tex: Result<TextureHandle, String>,
    /// The project's revision it was drawn at, and in how many dots an inch.
    at: u64,
    dpi: f64,
    /// What it shows was still on its way (tiles, shadows), and what had landed then.
    waits: Option<(u64, u64)>,
}

/// A page being turned: from the opening shown, on (or back), and how far: 0 flat on its side,
/// 1 over on the other.
struct Turn {
    on: bool,
    t: f32,
    /// Held by the pointer, whose way over the page it follows, from where it was taken.
    held: Option<f32>,
    /// Let go too early: it falls back.
    back: bool,
}

/// The words and choices of an atlas to make.
#[derive(Clone)]
struct Make {
    title: String,
    subtitle: String,
    author: String,
    layer: String,
    field: String,
    cover: &'static str,
    page: &'static str,
    across: bool,
    accent: Color32,
}

#[derive(Default)]
pub struct State {
    /// The opening shown, or in a narrow window the page.
    at: usize,
    of: Option<usize>,
    single: bool,
    turn: Option<Turn>,
    sharp: HashMap<usize, Drawn>,
    small: HashMap<usize, Drawn>,
    /// All pages side by side.
    grid: bool,
    pick: Option<usize>,
    /// The page dragged to another place.
    drag: Option<usize>,
    make: Option<Make>,
    /// The title typed for a page.
    title: Option<(usize, String)>,
    zoom: f32,
    pan: egui::Vec2,
    /// Where the page of a picture being picked goes.
    pub(crate) picture: Option<Value>,
}

impl State {
    fn forget(&mut self) {
        self.sharp.clear();
        self.small.clear();
        self.turn = None;
        self.pick = None;
    }
}

fn say(app: &mut RustGisApp, done: Result<Value, String>) -> Option<Value> {
    match done {
        Ok(v) => Some(v),
        Err(e) => {
            app.session.notify(e, true);
            None
        }
    }
}

fn run(app: &mut RustGisApp, id: &str, p: Value) -> Option<Value> {
    let done = app.run_by_user(id, p);
    // (A page's layout isn't opened in the book's place.)
    crate::doctabs::stay(app);
    say(app, done)
}

/// The arrow keys turn the page.
pub(crate) fn keys(app: &mut RustGisApp, ctx: &egui::Context) {
    if !crate::doctabs::works(app, crate::doctabs::Doc::Book) || ctx.text_edit_focused() || app.ui.book.grid {
        return;
    }
    let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if pressed(Key::ArrowRight) || pressed(Key::PageDown) {
        turn(app, true);
    } else if pressed(Key::ArrowLeft) || pressed(Key::PageUp) {
        turn(app, false);
    } else if pressed(Key::Home) {
        go(app, 0);
    } else if pressed(Key::End) {
        go(app, usize::MAX);
    }
}

fn shown(app: &RustGisApp) -> Option<(usize, &Book)> {
    let i = rustgis_engine::cmd::book::shown(&app.session)?;
    Some((i, app.session.project.books.get(i)?))
}

/// The last place to be turned to.
fn last(app: &RustGisApp) -> usize {
    shown(app).map_or(0, |(_, b)| if app.ui.book.single { b.pages.len().saturating_sub(1) } else { b.openings().saturating_sub(1) })
}

fn turn(app: &mut RustGisApp, on: bool) {
    let last = last(app);
    let st = &mut app.ui.book;
    // A page still turning lands at once.
    if let Some(t) = st.turn.take()
        && !t.back
    {
        st.at = if t.on { st.at + 1 } else { st.at.saturating_sub(1) };
    }
    if if on { st.at < last } else { st.at > 0 } {
        st.turn = Some(Turn { on, t: 0.0, held: None, back: false });
    }
}

fn go(app: &mut RustGisApp, at: usize) {
    let last = last(app);
    let st = &mut app.ui.book;
    st.turn = None;
    st.at = at.min(last);
}

/// Shows page `k`.
fn go_page(app: &mut RustGisApp, k: usize) {
    let at = if app.ui.book.single { k } else { k.div_ceil(2) };
    go(app, at);
}

/// Opens page `k`'s layout, to change it with everything a layout has.
fn edit(app: &mut RustGisApp, k: usize) {
    let Some(page) = shown(app).and_then(|(_, b)| b.pages.get(k).cloned()) else { return };
    let Some(li) = app.session.project.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&page.layout)) else {
        app.session.notify(tl!("A blank page has nothing to change: add a page of another kind in its place").to_string(), false);
        return;
    };
    if let Some(row) = page.row {
        let done = app.run("layout.seriesPage", json!({"layout": li, "page": row}));
        say(app, done);
    }
    let done = app.run("layout.activate", json!({"layout": li}));
    if say(app, done).is_some() {
        app.ui.doc_tabs.active = None;
    }
}

pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        let Some((i, n)) = shown(app).map(|(i, b)| (i, b.pages.len())) else {
            egui::Frame::NONE.inner_margin(egui::Margin::same(18)).show(ui, |ui| start(app, ui, &t));
            make_window(app, ui.ctx());
            return;
        };
        if app.ui.book.of != Some(i) {
            app.ui.book.forget();
            app.ui.book.of = Some(i);
            app.ui.book.at = 0;
        }
        if app.ui.book.zoom < 1.0 {
            app.ui.book.zoom = 1.0;
        }
        let narrow = ui.available_width() < 560.0 && ui.available_height() > ui.available_width();
        if narrow != app.ui.book.single {
            // The same page in view, one or two at a time.
            let page = if app.ui.book.single { app.ui.book.at } else { (2 * app.ui.book.at).saturating_sub(1) };
            app.ui.book.single = narrow;
            go_page(app, page);
        }
        app.ui.book.at = app.ui.book.at.min(last(app));
        app.ui.book.sharp.retain(|k, _| *k < n);
        app.ui.book.small.retain(|k, _| *k < n);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(6.0, 1.0);
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            ui.spacing_mut().interact_size.y = 18.0;
            bar(app, ui, i);
            if app.ui.book.grid {
                pages(app, ui, i, &t);
            } else {
                open_book(app, ui, i, &t);
            }
        });
        make_window(app, ui.ctx());
    });
}

/// With no book yet: what one is, and how to begin.
fn start(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.label(egui::RichText::new(tl!("Map Book")).size(20.0).strong());
    ui.label(egui::RichText::new(tl!("An atlas of your maps, to turn page by page and print as a real book.")).color(t.text_dim));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Make an Atlas…")).clicked() {
            app.ui.book.make = Some(proposal(app));
        }
        if ui.button(tl!("Empty Book")).clicked() {
            run(app, "book.new", json!({}));
            for kind in ["cover", "title", "contents", "back"] {
                run(app, "book.addPage", json!({"kind": kind}));
            }
        }
    });
}

/// What an atlas of the active map would be: a page for each area of its best layer.
fn proposal(app: &RustGisApp) -> Make {
    let map = app.session.map();
    let areas = |l: &&rustgis_engine::map::Layer| {
        !l.is_raster()
            && l.visible
            && l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polygon
            && (2..=400).contains(&l.dataset.features.len())
    };
    // The active layer if it has areas, else the one with the most pages worth making.
    let layer = app
        .session
        .active_layer
        .and_then(|id| map.layer(id))
        .filter(areas)
        .or_else(|| map.layers.iter().filter(areas).min_by_key(|l| l.dataset.features.len().abs_diff(25)));
    let accent = Book::default().accent;
    Make {
        title: app.session.project.name.clone(),
        subtitle: String::new(),
        author: String::new(),
        layer: layer.map(|l| l.name.clone()).unwrap_or_default(),
        field: layer.map(name_field).unwrap_or_default(),
        cover: "band",
        page: "a4",
        across: false,
        accent: Color32::from_rgb(accent.0[0], accent.0[1], accent.0[2]),
    }
}

/// The field a layer's features are named by: its labels', else one that says it is a name.
fn name_field(l: &rustgis_engine::map::Layer) -> String {
    let fields = &l.dataset.fields;
    let label = &l.labels.default.field;
    if fields.iter().any(|f| f.name == *label) {
        return label.clone();
    }
    let named = |f: &&rustgis_engine::data::Field| f.name.to_ascii_lowercase().contains("name");
    fields.iter().find(named).or(fields.first()).map(|f| f.name.clone()).unwrap_or_default()
}

fn make_window(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(mut m) = app.ui.book.make.clone() else { return };
    let (mut open, mut go) = (true, false);
    let layers: Vec<(String, Vec<String>, usize)> = app
        .session
        .map()
        .layers
        .iter()
        .filter(|l| !l.is_raster() && !l.dataset.features.is_empty())
        .map(|l| (l.name.clone(), l.dataset.fields.iter().map(|f| f.name.clone()).collect(), l.dataset.features.len()))
        .collect();
    egui::Window::new(tl!("Make an Atlas"))
        .id(egui::Id::unique("book_make"))
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_max_width(330.0);
            egui::Grid::new("book_make_grid").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
                for (name, text) in [(tl!("Title"), &mut m.title), (tl!("Subtitle"), &mut m.subtitle), (tl!("Author"), &mut m.author)] {
                    ui.label(name);
                    ui.add(egui::TextEdit::singleline(text).desired_width(210.0));
                    ui.end_row();
                }
                ui.label(tl!("A page for each of")).on_hover_text(tl!("Every feature gets a page: its map, where it is and its facts"));
                let none = tl!("(none)");
                egui::ComboBox::from_id_salt("book_layer")
                    .width(210.0)
                    .selected_text(if m.layer.is_empty() { none } else { &m.layer })
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(m.layer.is_empty(), none).clicked() {
                            m.layer.clear();
                        }
                        for (name, _, n) in &layers {
                            if ui.selectable_label(*name == m.layer, format!("{name} ({n})")).clicked() {
                                m.layer.clone_from(name);
                                m.field = app.session.map().layer_by_name(name).map(name_field).unwrap_or_default();
                            }
                        }
                    });
                ui.end_row();
                if let Some((_, fields, _)) = layers.iter().find(|l| l.0 == m.layer) {
                    ui.label(tl!("Named by"));
                    egui::ComboBox::from_id_salt("book_field").width(210.0).selected_text(&m.field).show_ui(ui, |ui| {
                        for f in fields {
                            if ui.selectable_label(*f == m.field, f).clicked() {
                                m.field.clone_from(f);
                            }
                        }
                    });
                    ui.end_row();
                }
                ui.label(tl!("Cover"));
                egui::ComboBox::from_id_salt("book_cover")
                    .width(210.0)
                    .selected_text(COVERS.iter().find(|c| c.0 == m.cover).map_or("", |c| tl!(c.1)))
                    .show_ui(ui, |ui| {
                        for (code, name) in COVERS {
                            ui.selectable_value(&mut m.cover, code, tl!(name));
                        }
                    });
                ui.end_row();
                ui.label(tl!("Page Size"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("book_page").width(92.0).selected_text(size_name(m.page)).show_ui(ui, |ui| {
                        for code in ["a5", "a4", "a3", "letter", "square"] {
                            ui.selectable_value(&mut m.page, code, size_name(code));
                        }
                    });
                    ui.add_enabled(m.page != "square", egui::Checkbox::new(&mut m.across, tl!("Landscape")));
                });
                ui.end_row();
                ui.label(tl!("Color"));
                crate::widgets::color_button(ui, &mut m.accent);
                ui.end_row();
            });
            ui.add_space(4.0);
            go = ui.button(tl!("Make")).clicked();
        });
    app.ui.book.make = open.then(|| m.clone());
    if go {
        app.ui.book.make = None;
        if matches!(m.cover, "planet" | "mist") {
            crate::layoutview::design::with_ground(app);
        }
        let c = m.accent;
        let mut p = json!({
            "title": m.title, "subtitle": m.subtitle, "author": m.author, "cover": m.cover, "page": m.page,
            "orientation": if m.across { "landscape" } else { "portrait" },
            "accent": format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()),
        });
        if !m.layer.is_empty() {
            p["layer"] = json!(m.layer);
            p["nameField"] = json!(m.field);
        }
        if run(app, "book.make", p).is_some() {
            app.ui.book.of = None;
            app.ui.book.grid = false;
        }
    }
}

fn size_name(code: &str) -> &'static str {
    match code {
        "a5" => "A5",
        "a3" => "A3",
        "letter" => "Letter",
        "square" => tl!("Square"),
        _ => "A4",
    }
}

/// The pages of the opening shown.
fn in_view(app: &RustGisApp) -> Vec<usize> {
    let Some((_, b)) = shown(app) else { return Vec::new() };
    let st = &app.ui.book;
    if st.grid {
        return st.pick.into_iter().collect();
    }
    if st.single {
        return Some(st.at).filter(|k| *k < b.pages.len()).into_iter().collect();
    }
    let (l, r) = b.opening(st.at);
    l.into_iter().chain(r).collect()
}

fn bar(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let names: Vec<String> = app.session.project.books.iter().map(|b| b.name.clone()).collect();
    ui.horizontal_wrapped(|ui| {
        let name = names.get(i).cloned().unwrap_or_default();
        let short: String = if name.chars().count() > 22 { name.chars().take(20).chain(['…']).collect() } else { name };
        ui.menu_button(egui::RichText::new(format!("{short} ▾")).strong(), |ui| {
            for (k, n) in names.iter().enumerate() {
                if ui.selectable_label(k == i, n).clicked() {
                    run(app, "book.activate", json!({"book": k}));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(tl!("Make an Atlas…")).clicked() {
                app.ui.book.make = Some(proposal(app));
                ui.close();
            }
            if ui.button(tl!("New Empty Book")).clicked() {
                run(app, "book.new", json!({}));
                ui.close();
            }
            if ui.button(tl!("Delete This Book")).clicked() {
                run(app, "book.remove", json!({"book": i}));
                app.ui.book.of = None;
                ui.close();
            }
        });
        let grid = app.ui.book.grid;
        if ui.selectable_label(!grid, tl!("Book")).clicked() {
            app.ui.book.grid = false;
        }
        if ui.selectable_label(grid, tl!("Pages")).on_hover_text(tl!("All pages, to put in order by dragging")).clicked() {
            app.ui.book.grid = true;
        }
        ui.menu_button(tl!("Add ▾"), |ui| add_menu(app, ui, i));
        let pages = in_view(app);
        ui.add_enabled_ui(!pages.is_empty(), |ui| {
            ui.menu_button(tl!("Page ▾"), |ui| {
                let one = pages.len() == 1;
                for k in &pages {
                    if one {
                        page_menu(app, ui, i, *k);
                    } else {
                        ui.menu_button(crate::i18n::fmt(tl!("Page {n}"), &[("n", &(k + 1).to_string())]), |ui| page_menu(app, ui, i, *k));
                    }
                }
            });
        });
        ui.menu_button(tl!("Look ▾"), |ui| look_menu(app, ui, i));
        ui.menu_button(tl!("Export ▾"), |ui| export_menu(app, ui, i));
        if app.ui.book.grid {
            return;
        }
        ui.separator();
        // (The pages are others once the view has just been changed.)
        let pages = in_view(app);
        let n = app.session.project.books.get(i).map_or(0, |b| b.pages.len());
        let (at, end) = (app.ui.book.at, last(app));
        if ui.add_enabled(at > 0, egui::Button::new("◀")).clicked() {
            turn(app, false);
        }
        let mut page = pages.first().map_or(0, |k| k + 1);
        let was = page;
        ui.add(egui::DragValue::new(&mut page).range(1..=n.max(1)).speed(0.15));
        ui.label(format!("/ {n}"));
        if page != was && was > 0 {
            go_page(app, page - 1);
        }
        if ui.add_enabled(at < end, egui::Button::new("▶")).clicked() {
            turn(app, true);
        }
        let z = app.ui.book.zoom;
        if ui.add_enabled(z > 1.0, egui::Button::new("−")).on_hover_text(tl!("Zoom Out")).clicked() {
            zoom_to(app, z / 1.4);
        }
        if ui.add_enabled(z < 5.0, egui::Button::new("+")).on_hover_text(tl!("Zoom In")).clicked() {
            zoom_to(app, z * 1.4);
        }
    });
}

fn zoom_to(app: &mut RustGisApp, z: f32) {
    let st = &mut app.ui.book;
    let z = if z < 1.08 { 1.0 } else { z.min(5.0) };
    st.pan *= z / st.zoom.max(0.1);
    if z == 1.0 {
        st.pan = egui::Vec2::ZERO;
    }
    st.zoom = z;
}

/// Where a page added goes: after the one picked, or those in view (never before the cover).
fn after_view(app: &RustGisApp) -> Option<usize> {
    let k = in_view(app).last().map(|k| k + 1)?;
    let n = shown(app).map_or(0, |(_, b)| b.pages.len());
    (k < n).then_some(k)
}

fn add_menu(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let mut done = None;
    for (code, name) in KINDS {
        if !ui.button(tl!(name)).clicked() {
            continue;
        }
        ui.close();
        let mut p = json!({"book": i, "kind": code});
        if !matches!(code, "cover" | "back" | "title" | "contents")
            && let Some(at) = after_view(app)
        {
            p["at"] = json!(at);
        }
        if code == "picture" {
            app.ui.book.pick = p["at"].as_u64().and_then(|v| usize::try_from(v).ok());
            add_picture(app, p);
            continue;
        }
        done = run(app, "book.addPage", p);
    }
    let used: Vec<String> =
        app.session.project.books.get(i).map(|b| b.pages.iter().map(|p| p.layout.clone()).collect()).unwrap_or_default();
    let free: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).filter(|n| !used.contains(n)).collect();
    if !free.is_empty() {
        ui.separator();
        ui.menu_button(tl!("From Layouts"), |ui| {
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for n in &free {
                    if ui.button(n).clicked() {
                        done = run(app, "book.addLayouts", json!({"book": i, "layouts": [n], "at": after_view(app)}));
                        ui.close();
                    }
                }
                if free.len() > 1 && ui.button(tl!("All of Them")).clicked() {
                    done = run(app, "book.addLayouts", json!({"book": i, "layouts": free, "at": after_view(app)}));
                    ui.close();
                }
            });
        });
    }
    if let Some(k) = done.and_then(|v| v["page"].as_u64()).and_then(|v| usize::try_from(v).ok()) {
        app.ui.book.pick = Some(k);
        go_page(app, k);
    }
}

fn add_picture(app: &mut RustGisApp, p: Value) {
    if let Some(open) = &app.services.open_async {
        app.ui.pending_layout_picture = false;
        app.ui.pending_picture = None;
        app.ui.pending_open = Some("book.addPage");
        app.ui.book.picture = Some(p);
        if let Some(snapshot) = &app.services.open_options {
            snapshot(&app.ui);
        }
        open("picture");
    } else if let Some(path) = crate::dialogs::pick_open(&["png", "jpg", "jpeg"], tl!("Pictures")) {
        let mut p = p;
        p["path"] = json!(path);
        run(app, "book.addPage", p);
    }
}

fn page_menu(app: &mut RustGisApp, ui: &mut Ui, i: usize, k: usize) {
    let Some(page) = app.session.project.books.get(i).and_then(|b| b.pages.get(k)).cloned() else { return };
    if ui
        .add_enabled(!page.layout.is_empty(), egui::Button::new(tl!("Edit Page")))
        .on_hover_text(tl!("Opens it as a layout: every layout and Design tool works on it"))
        .clicked()
    {
        edit(app, k);
        ui.close();
    }
    let st = &mut app.ui.book;
    if st.title.as_ref().is_none_or(|(of, _)| *of != k) {
        st.title = Some((k, page.title.clone()));
    }
    if let Some((_, text)) = &mut st.title {
        let r = ui.add(egui::TextEdit::singleline(text).hint_text(tl!("Name in the contents")).desired_width(170.0));
        let text = text.clone();
        if r.lost_focus() && text != page.title {
            run(app, "book.setPage", json!({"book": i, "page": k, "title": text}));
        }
    }
    let (mut chapter, mut plain) = (page.chapter, !page.plain);
    if ui.checkbox(&mut chapter, tl!("Starts a chapter")).changed() {
        run(app, "book.setPage", json!({"book": i, "page": k, "chapter": chapter}));
    }
    if ui.checkbox(&mut plain, tl!("Number and heading")).changed() {
        run(app, "book.setPage", json!({"book": i, "page": k, "plain": !plain}));
    }
    ui.separator();
    if ui.button(tl!("Duplicate")).clicked() {
        run(app, "book.duplicatePage", json!({"book": i, "page": k}));
        ui.close();
    }
    if ui.add_enabled(k > 0, egui::Button::new(tl!("Move Earlier"))).clicked() {
        run(app, "book.movePage", json!({"book": i, "page": k, "to": k.saturating_sub(1)}));
        ui.close();
    }
    if ui.button(tl!("Move Later")).clicked() {
        run(app, "book.movePage", json!({"book": i, "page": k, "to": k + 1}));
        ui.close();
    }
    if ui.button(tl!("Remove Page")).clicked() {
        run(app, "book.removePage", json!({"book": i, "page": k}));
        app.ui.book.pick = None;
        ui.close();
    }
}

fn look_menu(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let Some(b) = app.session.project.books.get(i) else { return };
    let (mut numbers, mut heads, accent, name) = (b.numbers, b.heads, b.accent, b.name.clone());
    let id = ui.scope_id().with("book_name");
    let mut typed: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_else(|| name.clone());
    let r = ui.add(egui::TextEdit::singleline(&mut typed).hint_text(tl!("Name")).desired_width(170.0));
    if r.lost_focus() && typed != name {
        run(app, "book.set", json!({"book": i, "name": typed}));
        ui.data_mut(|d| d.remove::<String>(id));
    } else if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, typed));
    }
    if ui.checkbox(&mut numbers, tl!("Page numbers")).changed() {
        run(app, "book.set", json!({"book": i, "numbers": numbers}));
    }
    if ui
        .checkbox(&mut heads, tl!("Running heads"))
        .on_hover_text(tl!("The book's name over left pages, the chapter's over right ones"))
        .changed()
    {
        run(app, "book.set", json!({"book": i, "heads": heads}));
    }
    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(180.0);
        for [r, g, b] in
            [[0x1B, 0x4D, 0x6B], [0x3B, 0x2F, 0x86], [0x1F, 0x6B, 0x4A], [0x8A, 0x2B, 0x2B], [0xA8, 0x5A, 0x1C], [0x2B, 0x2F, 0x36]]
        {
            let c = Color32::from_rgb(r, g, b);
            let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
            ui.painter().rect_filled(rect, 4.0, c);
            if accent.0[..3] == [r, g, b] {
                ui.painter().rect_stroke(rect, 4.0, Stroke::new(2.0, Color32::from_rgb(0xF2, 0xB1, 0x41)), StrokeKind::Inside);
            }
            if resp.on_hover_text(tl!("The colour of the book's titles, bands and numbers")).clicked() {
                run(app, "book.set", json!({"book": i, "accent": format!("#{r:02X}{g:02X}{b:02X}")}));
            }
        }
    });
}

fn export_menu(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    for (label, tip, ext, arrange) in [
        (tl!("PDF, Page by Page"), tl!("One page a sheet: for a print shop, or to read"), "pdf", "pages"),
        (tl!("PDF, Facing Pages"), tl!("Two pages a sheet, as the book lies open"), "pdf", "spreads"),
        (
            tl!("PDF Booklet to Fold"),
            tl!("Print on both sides, flip on the short edge, then fold and staple: the pages come in order"),
            "pdf",
            "booklet",
        ),
        (tl!("Web Page to Turn"), tl!("One file that opens in any browser, on a phone too, and turns like a book"), "html", "pages"),
    ] {
        if !ui.button(label).on_hover_text(tip).clicked() {
            continue;
        }
        ui.close();
        let name = app.session.project.books.get(i).map(|b| b.name.clone()).unwrap_or_default();
        let file = if arrange == "pages" { format!("{name}.{ext}") } else { format!("{name} {arrange}.{ext}") };
        let p = json!({"book": i, "arrange": arrange});
        let done = if app.services.download.is_some() {
            app.run_offering("book.export", &file, p, None)
        } else if let Some(path) = crate::dialogs::pick_save(&file, &[ext], if ext == "pdf" { "PDF" } else { "HTML" }) {
            let mut p = p;
            p["path"] = json!(path);
            app.run("book.export", p)
        } else {
            continue;
        };
        crate::doctabs::stay(app);
        say(app, done);
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing pages

/// Whether a page drawn is still what it shows.
fn fresh(d: &Drawn, at: u64) -> bool {
    d.at == at && d.waits.is_none_or(|w| w == crate::layoutview::landings())
}

fn render(app: &mut RustGisApp, ctx: &egui::Context, i: usize, k: usize, dpi: f64) -> Drawn {
    let landed = crate::layoutview::landings();
    let s = &mut app.session;
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rustgis_engine::cmd::book::draw_page(s, i, k, dpi)))
        .unwrap_or_else(|payload| Err(crate::bug("the page", payload.as_ref())));
    let at = app.session.revision;
    let (tex, waits) = match drawn {
        Ok((pm, waits)) => {
            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            (Ok(ctx.load_texture("book_page", img, egui::TextureOptions::LINEAR)), waits)
        }
        Err(e) => (Err(e), false),
    };
    Drawn { tex, at, dpi, waits: waits.then_some(landed) }
}

/// Draws the one page most in need, sharp for those of `near` (the first first), and says
/// whether more are.
fn catch_up(app: &mut RustGisApp, ctx: &egui::Context, i: usize, near: &[usize], dpi: f64) {
    let at = app.session.revision;
    let st = &app.ui.book;
    let stale = |k: &&usize| st.sharp.get(k).is_none_or(|d| !fresh(d, at) || d.dpi < dpi * 0.85);
    let next = near.iter().find(stale).copied();
    let waiting = near.iter().any(|k| st.sharp.get(k).is_some_and(|d| d.waits.is_some()));
    if let Some(k) = next {
        let d = render(app, ctx, i, k, dpi);
        let st = &mut app.ui.book;
        st.sharp.insert(k, d);
        if st.sharp.len() > KEPT {
            // The page farthest from those in view goes.
            let of = near.first().copied().unwrap_or(0);
            if let Some(far) = st.sharp.keys().copied().max_by_key(|k| k.abs_diff(of)) {
                st.sharp.remove(&far);
            }
        }
        ctx.request_repaint();
    } else if waiting {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
}

/// A page's picture: sharp, or small until then.
fn texture(app: &RustGisApp, k: Option<usize>) -> Option<TextureId> {
    let k = k?;
    let st = &app.ui.book;
    [st.sharp.get(&k), st.small.get(&k)].into_iter().flatten().find_map(|d| d.tex.as_ref().ok().map(TextureHandle::id))
}

// ---------------------------------------------------------------------------------------------
// The book lying open

/// A page's size on the screen and where the spine is: from its top.
#[derive(Clone, Copy)]
struct Spread {
    spine: Pos2,
    w: f32,
    h: f32,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A sheet of paper hinged at the spine, seen from above a little in front: `t` 0 lies on the
/// right, 1 on the left, in between it bends over. `front` is what its right side shows and
/// `back` its other.
fn leaf(p: &egui::Painter, at: Spread, t: f32, front: Option<TextureId>, back: Option<TextureId>, blank: Color32) {
    const STRIPS: usize = 56;
    let gone = if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        ease(t)
    };
    // How far along each edge is: closer together near the fold, where the paper bends most.
    let along = |s: usize| (s as f32 / STRIPS as f32).powf(1.7);
    // Out of the fold it rises, then comes down and lies flat.
    let rise = |d: f32| 1.05 * (-d / 0.075).exp() - 0.10 * (-(d - 0.45).powi(2) / 0.06).exp();
    // The free edge goes first, the fold's after: the sheet bends.
    let angle = |d: f32| {
        let over = if t <= 0.0 || t >= 1.0 { gone } else { ease(t * 1.45 - 0.45 * (1.0 - d)) };
        std::f32::consts::PI * over + rise(d) * (1.0 - 2.0 * over)
    };
    let (mut x, mut z) = (0.0f32, 0.0f32);
    // Each edge: across, how high, and how the paper stands there.
    let mut edges: Vec<(f32, f32, f32)> = vec![(0.0, 0.0, angle(0.0))];
    for s in 0..STRIPS {
        let (a, b) = (along(s), along(s + 1));
        let mid = angle((a + b) / 2.0);
        x += mid.cos() * (b - a) * at.w;
        z += mid.sin() * (b - a) * at.w;
        edges.push((x, z, angle(b)));
    }
    // Lit from above; dark in the fold and where it stands up.
    let lit = |s: usize, stands: f32| {
        let d = along(s);
        let fold = 0.40 * (-d / 0.045).exp() + 0.10 * (-d / 0.16).exp();
        let up = if t <= 0.0 || t >= 1.0 { 0.0 } else { 0.30 * (stands.sin().abs() - rise(d).sin().abs()).max(0.0) };
        ((1.0 - fold - up).clamp(0.2, 1.0) * 255.0) as u8
    };
    for s in 0..STRIPS {
        let (Some(a), Some(b)) = (edges.get(s), edges.get(s + 1)) else { continue };
        let right = b.0 >= a.0;
        let tex = if right { front } else { back };
        let (u0, u1) = (along(s), along(s + 1));
        // (The left page's picture reads towards the spine.)
        let (u0, u1) = if right { (u0, u1) } else { (1.0 - u0, 1.0 - u1) };
        let tint = |lit: u8| {
            if tex.is_some() {
                return Color32::from_gray(lit);
            }
            let f = |c: u8| (u16::from(c) * u16::from(lit) / 255) as u8;
            Color32::from_rgb(f(blank.r()), f(blank.g()), f(blank.b()))
        };
        let (c0, c1) = (tint(lit(s, a.2)), tint(lit(s + 1, b.2)));
        let mut m = Mesh::with_texture(tex.unwrap_or_default());
        let (ax, at0, ab) = near(at, a.0, a.1);
        let (bx, bt, bb) = near(at, b.0, b.1);
        let uv = |u: f32, v: f32| if tex.is_some() { pos2(u, v) } else { egui::epaint::WHITE_UV };
        for (pos, uv, color) in [
            (pos2(ax, at0), uv(u0, 0.0), c0),
            (pos2(bx, bt), uv(u1, 0.0), c1),
            (pos2(bx, bb), uv(u1, 1.0), c1),
            (pos2(ax, ab), uv(u0, 1.0), c0),
        ] {
            m.vertices.push(egui::epaint::Vertex { pos, uv, color });
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(Shape::mesh(m));
    }
}

/// Where a point of the paper `x` from the spine and `z` high shows, and the top and bottom of
/// the page there: higher is nearer, so larger, and a little up the screen.
fn near(at: Spread, x: f32, z: f32) -> (f32, f32, f32) {
    let up = z / at.w;
    let k = 1.0 + 0.16 * up;
    let mid = at.spine.y + at.h / 2.0 - at.h * 0.05 * up;
    (at.spine.x + x * k, mid - at.h / 2.0 * k, mid + at.h / 2.0 * k)
}

/// The edges of the pages under one side, a line each few, and the cover's board round them.
fn block(p: &egui::Painter, at: Spread, side: f32, share: f32, thick: f32, board: Color32) {
    let deep = thick * share;
    let far = |x: f32| at.spine.x + side * x;
    let rect = |x: f32, y: f32| Rect::from_two_pos(pos2(at.spine.x, at.spine.y - y), pos2(far(at.w + x), at.spine.y + at.h + y));
    p.rect_filled(rect(deep + 4.0, 4.0), 2.0, board);
    let mut x = deep;
    while x > 0.0 {
        let shade = if (x as i32) % 2 == 0 { 0xE9 } else { 0xC9 };
        p.rect_filled(rect(x, x * 0.12), 0.0, Color32::from_gray(shade));
        x -= 1.0;
    }
}

fn open_book(app: &mut RustGisApp, ui: &mut Ui, i: usize, t: &Tokens) {
    let room = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(room, Sense::click_and_drag());
    let p = ui.painter_at(room);
    p.rect_filled(
        room,
        4.0,
        if ui.visuals().dark_mode { Color32::from_rgb(0x23, 0x28, 0x2D) } else { Color32::from_rgb(0xC9, 0xD2, 0xDC) },
    );
    let Some(book) = app.session.project.books.get(i).cloned() else { return };
    let n = book.pages.len();
    if n == 0 {
        p.text(
            room.center(),
            egui::Align2::CENTER_CENTER,
            tl!("Add pages with the Add menu"),
            egui::FontId::proportional(14.0),
            t.text_dim,
        );
        return;
    }
    let single = app.ui.book.single;
    let across = if single { 1.0 } else { 2.0 };
    let ratio = (book.width / book.height) as f32;
    let fit = ((room.height() - 34.0).max(60.0)).min((room.width() - 44.0).max(60.0) / across / ratio);
    let zoom = app.ui.book.zoom;
    let h = fit * zoom;
    let w = h * ratio;

    interact(app, ui, &resp, room, w, single);

    // The turning page goes on by itself once let go.
    let dt = ui.input(|x| x.stable_dt).min(0.05);
    let mut landed = None;
    if let Some(turn) = &mut app.ui.book.turn {
        if turn.held.is_none() {
            turn.t += if turn.back { -dt } else { dt } / TURN;
            if turn.t >= 1.0 {
                landed = Some(turn.on);
            } else if turn.t <= 0.0 && turn.back {
                app.ui.book.turn = None;
            }
        }
        ui.ctx().request_repaint();
    }
    if let Some(on) = landed {
        let end = last(app);
        let st = &mut app.ui.book;
        st.turn = None;
        st.at = if on { (st.at + 1).min(end) } else { st.at.saturating_sub(1) };
    }

    let at = app.ui.book.at;
    let turning = app.ui.book.turn.as_ref().map(|x| (x.on, x.t.clamp(0.0, 0.999)));
    // What lies on each side, what the turning page shows, and the opening it goes to.
    let pages = |k: usize| if single { (None, Some(k).filter(|k| *k < n)) } else { book.opening(k) };
    let (left, right) = pages(at);
    let (under_left, under_right, front, back, ahead) = match turning {
        None => (left, right, None, None, at),
        Some((true, _)) => {
            let (l, r) = pages(at + 1);
            (left, r, right, l, at + 1)
        }
        Some((false, _)) => {
            let (l, r) = pages(at.saturating_sub(1));
            (l, right, r, left, at.saturating_sub(1))
        }
    };

    // Closed, the book lies in the middle: its cover alone on the right, or the back on the left.
    let lean = |k: usize| {
        if single {
            return -0.5;
        }
        match pages(k) {
            (None, Some(_)) => -0.5,
            (Some(_), None) => 0.5,
            _ => 0.0,
        }
    };
    let gone = turning.map_or(0.0, |x| ease(x.1));
    let shift = lean(at) + (lean(ahead) - lean(at)) * gone;
    let mid = room.center() + app.ui.book.pan;
    let spread = Spread { spine: pos2(mid.x + shift * w, mid.y - h / 2.0), w, h };

    let board = {
        let c = book.accent.0;
        Color32::from_rgb(c[0] / 2 + 16, c[1] / 2 + 16, c[2] / 2 + 16)
    };
    let place = |k: usize| k as f32 / last(app).max(1) as f32;
    let read = place(at) + (place(ahead) - place(at)) * gone;
    let thick = (n as f32 * 0.14).clamp(2.0, 13.0);
    // A shadow on the table.
    if under_left.is_some() || under_right.is_some() {
        let x0 = if under_left.is_some() { spread.spine.x - w } else { spread.spine.x };
        let x1 = if under_right.is_some() { spread.spine.x + w } else { spread.spine.x };
        for k in 1..7 {
            let g = k as f32 * 3.0;
            p.rect_filled(
                Rect::from_min_max(pos2(x0 - g, spread.spine.y - g + 6.0), pos2(x1 + g, spread.spine.y + h + g + 6.0)),
                g + 3.0,
                Color32::from_black_alpha(9),
            );
        }
    }
    let paper = Color32::WHITE;
    let tex = |k: Option<usize>| texture(app, k);
    if under_left.is_some() {
        block(&p, spread, -1.0, read, thick, board);
        leaf(&p, spread, 1.0, None, tex(under_left), paper);
    }
    if under_right.is_some() {
        block(&p, spread, 1.0, 1.0 - read, thick, board);
        leaf(&p, spread, 0.0, tex(under_right), None, paper);
    }
    if let Some((on, t)) = turning {
        let t = if on { t } else { 1.0 - t };
        // Its shadow, on the side it is over.
        let over = (t * std::f32::consts::PI).cos();
        let dark = Color32::from_black_alpha(((1.0 - over.abs()) * 70.0) as u8);
        let reach = spread.spine.x + over * w;
        if (over >= 0.0 && under_right.is_some()) || (over < 0.0 && under_left.is_some()) {
            p.rect_filled(Rect::from_two_pos(spread.spine, pos2(reach + over.signum() * 14.0, spread.spine.y + h)), 0.0, dark);
        }
        leaf(&p, spread, t.clamp(0.001, 0.999), tex(front), tex(back), paper);
    }
    let failed = [left, right].into_iter().flatten().find_map(|k| app.ui.book.sharp.get(&k).and_then(|d| d.tex.as_ref().err().cloned()));
    if let Some(e) = failed {
        p.text(
            room.left_bottom() + vec2(8.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            e,
            egui::FontId::proportional(12.0),
            Color32::from_rgb(0xC0, 0x30, 0x30),
        );
    }

    // Pages are drawn between turns, those in view first, then the ones a turn away.
    let dpi = (f64::from(h * ui.ctx().pixels_per_point()) / (book.height / 25.4)).clamp(30.0, 260.0);
    let mut near: Vec<usize> = [left, right].into_iter().flatten().collect();
    let settled = near.iter().all(|k| app.ui.book.sharp.contains_key(k));
    if turning.is_none() || !settled {
        let of = |k: usize| {
            let (a, b) = pages(k);
            a.into_iter().chain(b)
        };
        if zoom <= 1.0 {
            near.extend(of(at + 1));
            if at > 0 {
                near.extend(of(at - 1));
            }
        }
        catch_up(app, ui.ctx(), i, &near, dpi);
    }
}

/// Turns pages by a drag from their edge, a click on a side or a swipe; zoomed in, a drag moves
/// the book.
fn interact(app: &mut RustGisApp, ui: &Ui, resp: &egui::Response, room: Rect, w: f32, single: bool) {
    let end = last(app);
    let (wheel, pinch) = ui.input(|x| (if x.modifiers.command { 0.0 } else { x.smooth_scroll_delta.y }, x.zoom_delta()));
    if resp.hovered() && (pinch - 1.0).abs() > 0.001 {
        let z = app.ui.book.zoom * pinch;
        let st = &mut app.ui.book;
        st.zoom = z.clamp(1.0, 5.0);
        if st.zoom == 1.0 {
            st.pan = egui::Vec2::ZERO;
        }
    }
    if app.ui.book.zoom > 1.0 {
        if resp.dragged() {
            app.ui.book.pan += resp.drag_delta();
        }
        if resp.hovered() {
            app.ui.book.pan.y += wheel;
        }
        if resp.double_clicked() {
            zoom_to(app, 1.0);
        }
        return;
    }
    let st = &mut app.ui.book;
    if resp.drag_started()
        && let Some(at) = ui.input(|x| x.pointer.press_origin())
    {
        // A swipe on a phone turns whichever way it goes; the side taken, elsewhere.
        let on = if single { resp.drag_delta().x < 0.0 } else { at.x > room.center().x };
        if if on { st.at < end } else { st.at > 0 } {
            st.turn = Some(Turn { on, t: 0.0, held: Some(at.x), back: false });
        }
    }
    let x = ui.input(|x| x.pointer.latest_pos()).map(|p| p.x);
    if let Some(turn) = &mut st.turn
        && let Some(from) = turn.held
    {
        if let Some(x) = x {
            turn.t = ((if turn.on { from - x } else { x - from }) / (w * if single { 1.1 } else { 1.9 }).max(1.0)).clamp(0.0, 0.98);
        }
        if resp.drag_stopped() || !ui.input(|x| x.pointer.any_down()) {
            turn.held = None;
            turn.back = turn.t < 0.12;
        }
    }
    if resp.clicked()
        && let Some(at) = resp.interact_pointer_pos()
    {
        turn(app, at.x > room.center().x);
    }
}

// ---------------------------------------------------------------------------------------------
// All pages side by side

fn pages(app: &mut RustGisApp, ui: &mut Ui, i: usize, t: &Tokens) {
    let Some(book) = app.session.project.books.get(i).cloned() else { return };
    let n = book.pages.len();
    let high = if ui.available_width() < 560.0 { 112.0 } else { 150.0 };
    let size = vec2((high * book.width / book.height) as f32, high as f32);
    let (mut moved, mut open, mut wanted) = (None, None, None);
    let revision = app.session.revision;
    egui::ScrollArea::vertical().id_salt("book_pages").auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
            // The openings, two pages together.
            for o in 0..book.openings() {
                let (a, b) = book.opening(o);
                let two = [a, b];
                let count = two.iter().flatten().count() as f32;
                let (rect, _) = ui.allocate_exact_size(vec2(size.x * count, size.y + 16.0), Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                for (c, k) in two.into_iter().flatten().enumerate() {
                    let r = Rect::from_min_size(rect.min + vec2(size.x * c as f32, 0.0), size);
                    let resp = ui.interact(r, ui.scope_id().with(("book_page", k)), Sense::click_and_drag());
                    let p = ui.painter();
                    p.rect_filled(r, 0.0, Color32::WHITE);
                    if let Some(tex) = app.ui.book.small.get(&k).or_else(|| app.ui.book.sharp.get(&k)).and_then(|d| d.tex.as_ref().ok()) {
                        p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    if app.ui.book.small.get(&k).is_none_or(|d| !fresh(d, revision)) {
                        wanted = wanted.or(Some(k));
                    }
                    let picked = app.ui.book.pick == Some(k);
                    let line = if picked { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.border) };
                    p.rect_stroke(r, 0.0, line, StrokeKind::Inside);
                    let title = book.pages.get(k).map(|x| x.title.as_str()).unwrap_or_default();
                    let name: String = if title.is_empty() { (k + 1).to_string() } else { format!("{}  {title}", k + 1) };
                    let galley = {
                        let mut job = egui::text::LayoutJob::single_section(
                            name,
                            egui::TextFormat::simple(egui::FontId::proportional(10.5), t.text_dim),
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 4.0);
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    p.galley(pos2(r.min.x + 2.0, r.max.y + 2.0), galley, t.text_dim);
                    if resp.clicked() || resp.secondary_clicked() || resp.drag_started() {
                        app.ui.book.pick = Some(k);
                    }
                    if resp.double_clicked() {
                        open = Some(k);
                    }
                    if resp.drag_started() {
                        app.ui.book.drag = Some(k);
                    }
                    if let Some(from) = app.ui.book.drag
                        && let Some(at) = ui.input(|x| x.pointer.latest_pos())
                        && r.expand(5.0).contains(at)
                        && from != k
                    {
                        let after = at.x > r.center().x;
                        let x = if after { r.max.x } else { r.min.x };
                        ui.painter().vline(x, r.y_range(), Stroke::new(3.0, t.accent));
                        if ui.input(|x| x.pointer.any_released()) {
                            let to = k + usize::from(after);
                            // Taken out from before it, its place moves up one.
                            moved = Some((from, if from < to { to - 1 } else { to }));
                        }
                    }
                    resp.context_menu(|ui| page_menu(app, ui, i, k));
                }
            }
        });
        ui.add_space(12.0);
    });
    if ui.input(|x| !x.pointer.any_down()) {
        app.ui.book.drag = None;
    }
    if let Some((from, to)) = moved.filter(|(a, b)| a != b) {
        run(app, "book.movePage", json!({"book": i, "page": from, "to": to}));
        app.ui.book.pick = Some(to.min(n.saturating_sub(1)));
    }
    if let Some(k) = open {
        go_page(app, k);
        app.ui.book.grid = false;
    }
    if let Some(k) = wanted {
        let d = render(app, ui.ctx(), i, k, SMALL);
        app.ui.book.small.insert(k, d);
        ui.ctx().request_repaint();
    }
}

/// Whether layout `name` is only a page of a book: it has no tab of its own unless open.
pub(crate) fn bound(books: &[Book], name: &str) -> bool {
    books.iter().flat_map(|b| &b.pages).any(|p| p.layout == name)
}

/// The book page a layout in view is, to go back to: its book and the page.
pub(crate) fn page_of(app: &RustGisApp) -> Option<(usize, usize)> {
    let l = app.session.project.layouts.get(app.session.active_layout?)?;
    let row = l.series.as_ref().map(|s| s.page);
    app.session.project.books.iter().enumerate().find_map(|(i, b)| {
        let k = b.pages.iter().position(|p| p.layout == l.name && p.part != Part::Right && (p.row.is_none() || p.row == row))?;
        Some((i, k))
    })
}

/// Shows the book again, open at the page that was being changed.
pub(crate) fn back(app: &mut RustGisApp, (i, k): (usize, usize)) {
    let done = app.run("layout.close", Value::Null);
    say(app, done);
    crate::doctabs::open(app, crate::doctabs::Doc::Book);
    run(app, "book.activate", json!({"book": i}));
    if app.ui.book.of != Some(i) {
        app.ui.book.forget();
        app.ui.book.of = Some(i);
    }
    go_page(app, k);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_is_turned_changed_and_gone_back_to() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        run(&mut app, "book.new", json!({"name": "Rivers"}));
        for kind in ["cover", "title", "map", "text", "back"] {
            assert!(run(&mut app, "book.addPage", json!({"kind": kind})).is_some(), "{kind}");
        }
        crate::doctabs::open(&mut app, crate::doctabs::Doc::Book);
        assert_eq!((last(&app), in_view(&app)), (2, vec![0]));
        // A turn begun before the last has landed lands it.
        turn(&mut app, true);
        turn(&mut app, true);
        assert_eq!((app.ui.book.at, in_view(&app)), (1, vec![1, 2]));
        go_page(&mut app, 3);
        assert_eq!(in_view(&app), vec![3, 4]);
        turn(&mut app, true);
        assert!(app.ui.book.turn.is_none(), "the end");
        // A page opened as a layout, and back at the same page.
        edit(&mut app, 2);
        let at = page_of(&app).unwrap();
        assert_eq!((at, app.ui.doc_tabs.active.is_none()), ((0, 2), true));
        back(&mut app, at);
        assert!(app.session.active_layout.is_none() && in_view(&app) == [1, 2]);
        // Its pages have no tabs of their own.
        assert!(crate::tabgroups::all(&app).iter().all(|t| !matches!(t, crate::tabgroups::Tab::Layout(..))));
    }
}
