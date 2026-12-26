//! The Presentation pane (pages with a preview, page tools and playback) and the Notebook pane
//! (text and command cells, run in place).

use std::collections::HashMap;

use egui::{Color32, Ui, vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{Tokens, semibold};
use rustgis_engine::cmd::notebook::{Cell, CellKind};
use rustgis_engine::cmd::slides;
use rustgis_engine::map::presentation::{Change, Show};

/// A notebook cell's image output in the pane.
pub enum NotebookImage {
    Shown(egui::TextureHandle),
    /// Not a PNG, or larger than the pane draws.
    Unreadable,
    /// Waiting for room in the image budget: its size as RGBA bytes.
    Waiting(usize),
}

/// State of these panes.
#[derive(Default)]
pub struct DocState {
    pub page: usize,
    /// The drawn page (or why it couldn't be drawn), by presentation, page and revision.
    pub preview: Option<(String, Result<egui::TextureHandle, String>)>,
    pub video_source: String,
    /// Playing: when the current page started (seconds), shown in the pane.
    pub playing: Option<f64>,
    /// Cell text being edited, by (notebook, cell), with the cell text it started from: saved
    /// when the field loses focus, and dropped if the cell changed underneath (undo, a command).
    pub edits: HashMap<(usize, usize), (String, String)>,
    /// Image outputs of notebook cells, by a hash of their base64 PNG.
    pub images: HashMap<u64, NotebookImage>,
    /// The hash of each (notebook, cell, image) at `image_revision`, so a payload is hashed once
    /// per change to the project rather than every frame.
    pub image_keys: HashMap<(usize, usize, usize), u64>,
    pub image_revision: u64,
    /// The revision whose unused textures were last dropped.
    pub image_pruned: u64,
    /// Keys the image hashes per run, so a notebook can't make two images collide on purpose.
    pub image_hasher: std::collections::hash_map::RandomState,
    pub message: Option<(String, bool)>,
    /// The page whose fields are being edited, and their text and duration.
    pub editing: Option<(usize, usize)>,
    pub title: String,
    pub body: String,
    pub notes: String,
    pub seconds: f64,
    /// The step shown of a page that changes.
    pub step: usize,
    /// The page last read again from what it is linked to, and the state of that then.
    pub linked: Option<String>,
    /// The presentation shown full screen.
    pub show: Option<crate::slideshow::Playing>,
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tl!(text)).font(semibold(12.5)));
    ui.add_space(2.0);
}

fn run(app: &mut RustGisApp, id: &str, p: Value) -> Option<Value> {
    match app.run(id, p) {
        Ok(v) => {
            app.docs.message = None;
            Some(v)
        }
        Err(e) => {
            app.docs.message = Some((e, true));
            None
        }
    }
}

fn message(app: &RustGisApp, ui: &mut Ui, t: &Tokens) {
    if let Some((m, err)) = &app.docs.message {
        let c = if *err { Color32::from_rgb(0xC0, 0x30, 0x30) } else { t.text_dim };
        ui.label(egui::RichText::new(m.as_str()).small().color(c));
    }
}

pub fn presentation(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    message(app, ui, t);
    if app.session.project.presentations.is_empty() {
        ui.label(egui::RichText::new(tl!("No presentations yet. Publish › New Presentation starts one.")).weak());
        if ui.button(tl!("New Presentation")).clicked() {
            let started = run(app, "presentation.new", Value::Null).is_some();
            // Its first page a cover: the map in view beside the title.
            if started
                && run(app, "presentation.coverPage", json!({"text": tl!("What it is about\n\nWho you are\nWhere you work")})).is_some()
            {
                run(app, "presentation.removePage", json!({"page": 1}));
            }
        }
        return;
    }
    let Ok(i) = rustgis_engine::cmd::presentation::index(&app.session, &Value::Null) else { return };
    let names: Vec<String> = app.session.project.presentations.iter().map(|r| r.name.clone()).collect();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("pres_pick")
            .selected_text(names.get(i).map_or("", |s| s.as_str()))
            .width(ui.available_width() - 70.0)
            .show_ui(ui, |ui| {
                for (j, n) in names.iter().enumerate() {
                    if ui.selectable_label(j == i, n.as_str()).clicked() {
                        let _ = app.run("presentation.activate", json!({"presentation": j}));
                        app.docs.page = 0;
                    }
                }
            })
            .response
            .on_hover_text(tl!("Presentation"));
        if ui.small_button(tl!("Delete")).clicked() {
            run(app, "presentation.remove", json!({"presentation": i}));
            app.docs.page = 0;
        }
    });
    // Borrowed, not cloned: pages can hold pictures of many megabytes.
    let Some(n) = app.session.project.presentations.get(i).map(|p| p.pages.len()) else { return };
    app.docs.page = app.docs.page.min(n.saturating_sub(1));
    // Playback: each page shows for its duration.
    if let Some(start) = app.docs.playing {
        let now = ui.input(|i| i.time);
        let page = app.session.project.presentations.get(i).and_then(|p| p.pages.get(app.docs.page));
        let secs = page.map_or(5.0, |p| p.seconds);
        let steps = page.and_then(|p| p.show.as_ref()).map_or(1, Show::steps);
        app.docs.step = (((now - start) / secs * steps as f64).max(0.0) as usize).min(steps - 1);
        if now - start >= secs {
            if app.docs.page + 1 < n {
                app.docs.page += 1;
                app.docs.step = 0;
                app.docs.playing = Some(now);
            } else {
                app.docs.playing = None;
            }
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    if n > 0 {
        preview(app, ui, i, t);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui.add_enabled(app.docs.page > 0, egui::Button::new("◀")).clicked() {
                app.docs.page -= 1;
                app.docs.step = 0;
            }
            ui.label(crate::i18n::fmt("Page {n} of {total}", &[("n", &(app.docs.page + 1).to_string()), ("total", &n.to_string())]));
            if ui.add_enabled(app.docs.page + 1 < n, egui::Button::new("▶")).clicked() {
                app.docs.page += 1;
                app.docs.step = 0;
            }
            let playing = app.docs.playing.is_some();
            if ui
                .add(egui::Button::new(egui::RichText::new(tl!("▶ Present")).color(t.on_accent)).fill(t.accent))
                .on_hover_text(tl!("Full screen, from this page. Keys: ← → pages, ↑ ↓ steps, P plays all, N notes, Esc ends"))
                .clicked()
            {
                let _ = app.run("ui.present", json!({"page": app.docs.page}));
            }
            if ui.button(if playing { tl!("Stop") } else { tl!("Play") }).clicked() {
                app.docs.playing = if playing { None } else { Some(ui.input(|i| i.time)) };
            }
            let still = app
                .session
                .project
                .presentations
                .get(i)
                .and_then(|p| p.pages.get(app.docs.page))
                .is_some_and(|p| !rustgis_engine::cmd::presentation::moves(p));
            if ui
                .add_enabled(still, egui::Button::new(tl!("Design")))
                .on_hover_text(tl!("Move, mask, blend and draw on this slide, as in an image editor"))
                .on_disabled_hover_text(tl!("This page moves as it shows: laid out to design, it would stand still"))
                .clicked()
                && let Err(e) = crate::layoutview::design::open_slide(app, i, app.docs.page)
            {
                app.docs.message = Some((e, true));
            }
        });
        changes(app, ui, i);
    }
    // The current page's text only, without its picture.
    let current = app.session.project.presentations.get(i).and_then(|p| p.pages.get(app.docs.page)).map(|p| {
        let body = match &p.kind {
            _ if matches!(p.show, Some(Show::Cover { .. })) => {
                p.show.as_ref().and_then(|s| if let Show::Cover { text, .. } = s { Some(text.clone()) } else { None })
            }
            rustgis_engine::map::presentation::PageKind::Blank { text, .. } if p.show.is_none() => Some(text.clone()),
            _ => None,
        };
        (p.title.clone(), p.notes.clone(), p.seconds, body)
    });
    if let Some((title, notes, seconds, body_now)) = current {
        let page = PageText { title, notes, seconds };
        let k = app.docs.page;
        heading(ui, "Page");
        // The text being typed lives in the pane's state (rebuilt each frame it would lose
        // keystrokes): it follows the page while a field isn't focused and is saved when it loses
        // focus.
        if app.docs.editing != Some((i, k)) {
            app.docs.editing = Some((i, k));
            (app.docs.title, app.docs.notes, app.docs.seconds) = (page.title.clone(), page.notes.clone(), page.seconds);
            app.docs.body = body_now.clone().unwrap_or_default();
        }
        // One text field: saved under `key` when it loses focus, refreshed from `now` otherwise.
        let field = |app: &mut RustGisApp, resp: egui::Response, key: &str, value: String, now: &str| -> Option<String> {
            if resp.lost_focus() {
                if value != now {
                    run(app, "presentation.updatePage", json!({"presentation": i, "page": k, key: value}));
                }
                None
            } else if !resp.has_focus() {
                Some(now.to_string())
            } else {
                None
            }
        };
        ui.horizontal(|ui| {
            let input_label = ui.label(tl!("Title"));
            let resp =
                ui.add(egui::TextEdit::singleline(&mut app.docs.title).desired_width(ui.available_width())).labelled_by(input_label.id);
            let v = app.docs.title.clone();
            if let Some(fresh) = field(app, resp, "title", v, &page.title) {
                app.docs.title = fresh;
            }
        });
        cover_look(app, ui, i, k);
        if let Some(text) = &body_now {
            let resp = ui.add(egui::TextEdit::multiline(&mut app.docs.body).desired_rows(3).desired_width(ui.available_width()));
            let v = app.docs.body.clone();
            if let Some(fresh) = field(app, resp, "text", v, text) {
                app.docs.body = fresh;
            }
        }
        let resp = ui.add(
            egui::TextEdit::multiline(&mut app.docs.notes)
                .hint_text(tl!("Speaker notes"))
                .desired_rows(2)
                .desired_width(ui.available_width()),
        );
        let v = app.docs.notes.clone();
        if let Some(fresh) = field(app, resp, "notes", v, &page.notes) {
            app.docs.notes = fresh;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let input_label = ui.label(tl!("Seconds"));
            let resp = ui
                .add(egui::DragValue::new(&mut app.docs.seconds).update_while_editing(false).range(0.5..=3600.0).speed(0.5))
                .labelled_by(input_label.id);
            if (resp.drag_stopped() || resp.lost_focus()) && !crate::widgets::escaped(&resp) && app.docs.seconds != page.seconds {
                let secs = app.docs.seconds;
                run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "seconds": secs}));
            } else if !resp.dragged() && !resp.has_focus() {
                app.docs.seconds = page.seconds;
            }
            if ui.add_enabled(k > 0, egui::Button::new(tl!("Move Up")).small()).clicked()
                && run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "moveTo": k - 1})).is_some()
            {
                app.docs.page = k - 1;
            }
            if ui.add_enabled(k + 1 < n, egui::Button::new(tl!("Move Down")).small()).clicked()
                && run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "moveTo": k + 1})).is_some()
            {
                app.docs.page = k + 1;
            }
            if ui.small_button(tl!("Delete")).clicked() {
                run(app, "presentation.removePage", json!({"presentation": i, "page": k}));
            }
        });
    }
    heading(ui, "Add a page");
    let at = (app.docs.page + 1).min(n);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Map")).on_hover_text(tl!("The map view as it is now")).clicked()
            && run(app, "presentation.mapPage", json!({"presentation": i, "at": at})).is_some()
        {
            app.docs.page = at;
        }
        more_pages(app, ui, i, at);
        if ui
            .button(tl!("Cover"))
            .on_hover_text(tl!(
                "A first page: the title and your name beside the map in view. Its colours go on through the pages after it"
            ))
            .clicked()
            && run(app, "presentation.coverPage", json!({"presentation": i})).is_some()
        {
            app.docs.page = 0;
        }
        if ui.button(tl!("Blank")).clicked()
            && run(app, "presentation.blankPage", json!({"presentation": i, "at": at, "title": "Title"})).is_some()
        {
            app.docs.page = at;
        }
        if ui.button(tl!("Design")).on_hover_text(tl!("An empty page to draw and place things on freely")).clicked()
            && run(app, "presentation.blankPage", json!({"presentation": i, "at": at, "title": tl!("Title")})).is_some()
            && let Err(e) = crate::layoutview::design::open_slide(app, i, at)
        {
            app.docs.message = Some((e, true));
        }
        if ui.button(tl!("Image…")).clicked() {
            let _ = app.run("ui.presentationPicture", Value::Null);
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.docs.video_source)
                .hint_text(tl!("Video file or URL"))
                .desired_width(ui.available_width() - 60.0),
        );
        if ui.button(tl!("Video")).clicked() {
            let source = app.docs.video_source.trim().to_string();
            if run(app, "presentation.videoPage", json!({"presentation": i, "source": source, "at": at})).is_some() {
                app.docs.video_source.clear();
                app.docs.page = at;
            }
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button(tl!("Export…")).clicked() {
            let _ = app.run("ui.exportPresentation", Value::Null);
        }
        if ui.button(tl!("Save As…")).clicked() {
            let _ = app.run("ui.saveItem", json!({"kind": "presentation"}));
        }
    });
}

/// Grounds and accents that go together, for a cover and the pages after it.
const COVERS: [(&str, [u8; 3], [u8; 3]); 8] = [
    ("Deep blue", [0x12, 0x2B, 0x45], [0xF2, 0xA5, 0x41]),
    ("Forest", [0x14, 0x3D, 0x32], [0x9B, 0xD1, 0x6B]),
    ("Earth", [0x4A, 0x2A, 0x18], [0xE8, 0xB0, 0x5C]),
    ("Plum", [0x3B, 0x1F, 0x4A], [0xF0, 0x7F, 0xA6]),
    ("Teal", [0x0B, 0x4A, 0x55], [0xFF, 0xD1, 0x66]),
    ("Graphite", [0x24, 0x2A, 0x33], [0x4F, 0xB3, 0xE8]),
    ("Crimson", [0x5A, 0x14, 0x20], [0xF6, 0xC1, 0x77]),
    ("Paper", [0xF6, 0xF1, 0xE7], [0xB5, 0x4A, 0x2C]),
];

/// A cover's layout and colours.
fn cover_look(app: &mut RustGisApp, ui: &mut Ui, i: usize, k: usize) {
    use rustgis_engine::map::presentation::{Cover, PageKind};
    let page = app.session.project.presentations.get(i).and_then(|p| p.pages.get(k));
    let Some((Some(Show::Cover { style, background, accent, .. }), words)) =
        page.map(|p| (p.show.clone(), matches!(p.kind, PageKind::Blank { .. })))
    else {
        return;
    };
    let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    ui.horizontal_wrapped(|ui| {
        if !words {
            for c in Cover::ALL {
                if ui.selectable_label(style == c, tl!(c.label())).clicked() {
                    run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "cover": c.code()}));
                }
            }
            ui.separator();
        }
        for (name, ground, bright) in COVERS {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(26.0, 18.0), egui::Sense::click());
            let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
            ui.painter().rect_filled(r, 4.0, rgb(ground));
            let low = egui::Rect::from_min_max(egui::pos2(r.min.x + 3.0, r.max.y - 6.0), egui::pos2(r.max.x - 3.0, r.max.y - 3.0));
            ui.painter().rect_filled(low, 1.0, rgb(bright));
            let on = [background.r(), background.g(), background.b()] == ground && [accent.r(), accent.g(), accent.b()] == bright;
            if on || resp.hovered() {
                ui.painter().rect_stroke(r.expand(1.5), 5.0, egui::Stroke::new(1.5, rgb(bright)), egui::StrokeKind::Outside);
            }
            if resp.on_hover_text(tl!(name)).clicked() {
                run(
                    app,
                    "presentation.updatePage",
                    json!({"presentation": i, "page": k, "background": hex(ground), "accent": hex(bright)}),
                );
            }
        }
    });
}

/// Reads a charts page again (`page`, or every one) from the Dashboard's cards it was made of.
/// Not a change to undo: the page only says what its data does.
pub(crate) fn refresh(app: &mut RustGisApp, i: usize, page: Option<usize>) {
    let n = app.session.project.presentations.get(i).map_or(0, |p| p.pages.len());
    for k in (0..n).filter(|k| page.is_none_or(|p| p == *k)) {
        let show = |app: &RustGisApp| app.session.project.presentations.get(i).and_then(|p| p.pages.get(k)).and_then(|p| p.show.clone());
        let Some(Show::Cards { link, cards, steps }) = show(app) else { continue };
        if link.is_null() {
            continue;
        }
        if let Some((c, s)) = crate::dashboard::read_again(app, &link)
            && (c != cards || s != steps)
            && let Some(p) = app.session.project.presentations.get_mut(i).and_then(|p| p.pages.get_mut(k))
        {
            p.show = Some(Show::Cards { cards: c, steps: s, link });
        }
    }
}

/// [`refresh`] of a page when something changed since it was last read.
pub(crate) fn follow(app: &mut RustGisApp, i: usize, page: usize) {
    let key = format!("{i}#{page}#{}#{}#{}", app.session.revision, app.ui.sheet.book.generation, crate::i18n::current().code());
    if app.docs.linked.as_ref() != Some(&key) {
        app.docs.linked = Some(key);
        refresh(app, i, Some(page));
    }
}

/// What can be put on a page beside the view: a change over time, charts, a layout.
fn more_pages(app: &mut RustGisApp, ui: &mut Ui, i: usize, at: usize) {
    let mut add: Option<(&str, Value)> = None;
    let mut card = None;
    ui.menu_button(tl!("Change over Time ▾"), |ui| {
        let map = app.session.map();
        let mut any = false;
        for s in slides::series(&slides::layer_names(map)) {
            let (from, to) = (s.layers.first().map_or("", |l| &l.0), s.layers.last().map_or("", |l| &l.0));
            any = true;
            if ui.button(format!("{} {from} – {to} ({})", s.name, s.layers.len())).clicked() {
                add = Some(("presentation.framesPage", json!({"presentation": i, "at": at, "series": s.name})));
                ui.close();
            }
        }
        if map.time.is_some() {
            any = true;
            if ui.button(tl!("The time slider's steps")).clicked() {
                add = Some(("presentation.framesPage", json!({"presentation": i, "at": at, "series": "time"})));
                ui.close();
            }
        }
        // Those shown now, the lowest first.
        let on: Vec<String> = map.layers.iter().filter(|l| l.visible).map(|l| l.name.clone()).collect();
        if on.len() > 1 && ui.button(tl!("The layers shown, one by one")).clicked() {
            add = Some(("presentation.framesPage", json!({"presentation": i, "at": at, "layers": on})));
            ui.close();
        }
        if !any {
            ui.label(egui::RichText::new(tl!("Layers named by year play in order: LULC 2015, LULC 2020")).small().weak());
        }
    })
    .response
    .on_hover_text(tl!("The map year by year, with the year over it"));
    ui.menu_button(tl!("Charts ▾"), |ui| {
        let all = crate::dashboard::offers(app);
        if all.is_empty() {
            ui.label(egui::RichText::new(tl!("Open a sheet in the Spreadsheet, or make a Dashboard, first.")).small().weak());
        }
        for o in all {
            if ui.button(&o.name).clicked() {
                card = Some(o);
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(tl!("The Dashboard, one of its cards, or a sheet: the page follows the data"));
    let layouts: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).collect();
    ui.add_enabled_ui(!layouts.is_empty(), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.menu_button(tl!("Map Layout ▾"), |ui| {
            for l in layouts {
                if ui.button(&l).clicked() {
                    add = Some(("presentation.layoutPage", json!({"presentation": i, "at": at, "layout": l})));
                    ui.close();
                }
            }
        });
    });
    let done = match (add, card) {
        (Some((id, p)), _) => run(app, id, p).is_some(),
        (_, Some(o)) => {
            let title = match o.cards.as_slice() {
                [one] => one.heading(),
                _ if app.ui.dash.cards.is_empty() => o.name.clone(),
                _ => app.ui.dash.title.clone(),
            };
            match crate::dashboard::to_slide(app, &o, &title, Some(at)) {
                Ok(()) => true,
                Err(e) => {
                    app.docs.message = Some((e, true));
                    false
                }
            }
        }
        _ => false,
    };
    if done {
        (app.docs.page, app.docs.step) = (at, 0);
    }
}

/// How a page changes: its step shown, how one gives way to the next, its legend.
fn changes(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let k = app.docs.page;
    let Some(show) = app.session.project.presentations.get(i).and_then(|p| p.pages.get(k)).and_then(|p| p.show.as_ref()) else { return };
    let n = show.steps();
    let labels: Vec<String> = match show {
        Show::Frames { frames, .. } => frames.iter().map(|f| f.label.clone()).collect(),
        Show::Cards { steps, .. } => steps.iter().map(|s| s.label.clone()).collect(),
        Show::Layout { .. } | Show::Cover { .. } => return,
        Show::Turning { on, round, .. } => {
            let (mut on, mut round) = (*on, *round);
            ui.horizontal(|ui| {
                let r =
                    ui.checkbox(&mut on, tl!("The chart turns")).on_hover_text(tl!("In the full-screen show, and in the slideshow file"));
                let s =
                    ui.add_enabled(on, egui::DragValue::new(&mut round).range(4.0..=120.0).suffix(" s")).on_hover_text(tl!("Once round"));
                if r.changed() || s.changed() {
                    run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "turns": on, "round": round}));
                }
            });
            return;
        }
    };
    let look = match show {
        Show::Frames { style, legend, layers, .. } => Some((*style, *legend, !layers.is_empty())),
        _ => None,
    };
    // The layer of the step shown, and all that take turns.
    let turns = match show {
        Show::Frames { layers, frames, .. } => {
            frames.get(app.docs.step.min(n - 1)).and_then(|f| f.show.first()).map(|l| (l.clone(), layers.clone()))
        }
        _ => None,
    };
    ui.horizontal_wrapped(|ui| {
        if n > 1 {
            app.docs.step = app.docs.step.min(n - 1);
            let r = ui.add(egui::Slider::new(&mut app.docs.step, 0..=n - 1).show_value(false));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Step")));
            ui.label(egui::RichText::new(labels.get(app.docs.step).map_or("", |l| l)).strong());
        }
        let Some((style, mut legend, layers)) = look else { return };
        let r = egui::ComboBox::from_id_salt("pres_change")
            .width(70.0)
            .selected_text(tl!(style.label()))
            .show_ui(ui, |ui| Change::ALL.into_iter().find(|c| ui.selectable_label(*c == style, tl!(c.label())).clicked()));
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Change")));
        if let Some(c) = r.inner.flatten() {
            run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "style": c.code()}));
        }
        if layers && ui.checkbox(&mut legend, tl!("Legend")).changed() {
            run(app, "presentation.updatePage", json!({"presentation": i, "page": k, "legend": legend}));
        }
        if let Some((of, all)) = turns
            && ui
                .button(tl!("Same Style"))
                .on_hover_text(tl!("Give every year's layer the style of the one shown, so only the change is seen"))
                .clicked()
            && let Some(style) = run(app, "layer.copyStyle", json!({"layer": of})).map(|v| v["style"].clone())
        {
            for l in all.iter().filter(|l| **l != of) {
                if run(app, "layer.pasteStyle", json!({"layer": l, "style": style})).is_none() {
                    break;
                }
            }
        }
    });
}

/// The current page's fields shown in the pane.
struct PageText {
    title: String,
    notes: String,
    seconds: f64,
}

/// Draws a step of a page as a texture.
pub(crate) fn drawn(
    app: &mut RustGisApp,
    ctx: &egui::Context,
    (i, k, step): (usize, usize, usize),
    dpi: f64,
) -> (String, Result<egui::TextureHandle, String>) {
    let s = &mut app.session;
    let drawn_at = rustgis_engine::render::rustgis_tiles::cache::generation();
    let (drawn, said) = rustgis_engine::render::shadows_said(|| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rustgis_engine::cmd::presentation::draw_step(s, i, k, step, dpi)))
            .unwrap_or_else(|payload| Err(crate::bug("the preview", payload.as_ref())))
    });
    crate::layoutview::say_frame_shadows(app, &said);
    // A bug's failure, said once as it's made (the pane draws it each frame), so Messages
    // keeps its details.
    if let Err(e) = &drawn
        && rustgis_engine::data::incident::named(e).is_some()
    {
        app.session.notify(e.clone(), true);
    }
    let tex = drawn.map(|pm| {
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        ctx.load_texture("presentation_preview", img, egui::TextureOptions::LINEAR)
    });
    (crate::layoutview::preview_key("", &said, drawn_at), tex)
}

fn preview(app: &mut RustGisApp, ui: &mut Ui, i: usize, t: &Tokens) {
    // In a tab of its own the page shows large: as wide as the tab allows, within half its
    // height, drawn sharp enough for it.
    let wide = ui.available_width() > 520.0;
    let fit = |ui: &Ui, aspect: f32| {
        let w = if wide {
            let room_h = (ui.ctx().content_rect().height() * 0.5).max(200.0);
            ui.available_width().min(960.0).min(room_h / aspect.max(0.01))
        } else {
            ui.available_width().min(320.0)
        };
        vec2(w, w * aspect)
    };
    let (page, step) = (app.docs.page, app.docs.step);
    follow(app, i, page);
    // Charts are drawn as they are, sharp at any size.
    if let Some(p) = app.session.project.presentations.get(i)
        && let Some(of) = p.pages.get(page)
        && let Some(Show::Cards { cards, steps, .. }) = &of.show
    {
        let size = fit(ui, (p.height / p.width.max(1.0)) as f32);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let at = steps.get(step);
        let cards = at.map_or(cards, |s| &s.cards);
        crate::slideshow::charts_page(&ui.painter_at(rect), rect, (p.width, p.height), &of.title, at.map_or("", |s| &s.label), cards);
        ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        return;
    }
    let dpi = if wide { 96.0 } else { 30.0 };
    let key = format!("{i}#{page}#{step}#{}#{dpi}", app.session.revision);
    if app.docs.preview.as_ref().is_none_or(|p| !crate::layoutview::preview_current(&p.0, &key)) {
        let (suffix, tex) = drawn(app, ui.ctx(), (i, page, step), dpi);
        app.docs.preview = Some((key + &suffix, tex));
    }
    if app.docs.preview.as_ref().is_some_and(|p| crate::layoutview::preview_waits(&p.0)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    let tex = match &app.docs.preview {
        Some((_, Ok(tex))) => tex,
        Some((_, Err(e))) => {
            ui.label(egui::RichText::new(e.as_str()).small().color(Color32::from_rgb(0xC0, 0x30, 0x30)));
            return;
        }
        None => return,
    };
    let size = tex.size_vec2();
    let size = fit(ui, size.y / size.x.max(1.0));
    let id = tex.id();
    egui::Frame::NONE.stroke(egui::Stroke::new(1.0, t.border)).show(ui, |ui| {
        ui.image((id, size));
    });
}

pub fn notebook(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    message(app, ui, t);
    if app.session.project.notebooks.is_empty() {
        // No notebook left to show the images of.
        app.docs.images.clear();
        ui.label(
            egui::RichText::new(tl!("No notebooks yet. Analyze › New Notebook starts one, or Add and Open Notebook opens one.")).weak(),
        );
        if ui.button(tl!("New Notebook")).clicked() {
            run(app, "notebook.new", Value::Null);
        }
        return;
    }
    let Ok(i) = rustgis_engine::cmd::notebook::index(&app.session, &Value::Null) else { return };
    let names: Vec<String> = app.session.project.notebooks.iter().map(|r| r.name.clone()).collect();
    // A Python (or other language) notebook from Jupyter: its code cells are shown, not run.
    let language = app.session.project.notebooks.get(i).and_then(|nb| nb.language_label());
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("nb_pick")
            .selected_text(names.get(i).map_or("", |s| s.as_str()))
            .width(ui.available_width() - 130.0)
            .show_ui(ui, |ui| {
                for (j, n) in names.iter().enumerate() {
                    if ui.selectable_label(j == i, n.as_str()).clicked() {
                        let _ = app.run("notebook.activate", json!({"notebook": j}));
                    }
                }
            })
            .response
            .on_hover_text(tl!("Notebook"));
        if language.is_none() && ui.small_button(tl!("Run All")).clicked() {
            run(app, "notebook.run", json!({"notebook": i}));
            crate::doctabs::stay(app);
            app.map.invalidate();
        }
        if ui.small_button(tl!("Save As…")).clicked() {
            let _ = app.run("ui.saveItem", json!({"kind": "notebook"}));
        }
    });
    if let Some(lang) = &language {
        let hint =
            crate::i18n::fmt("{language} cells don't run here: open this notebook in Jupyter to run them.", &[("language", lang.as_str())]);
        ui.label(egui::RichText::new(hint).small().color(t.text_dim));
    }
    // One cell's shown fields are copied at a time (the commands below need the app), not the
    // whole notebook, nor the cell's Jupyter fields, which can hold megabytes of outputs.
    let n = app.session.project.notebooks.get(i).map_or(0, |nb| nb.cells.len());
    for k in 0..n {
        let (session, docs) = (&app.session, &mut app.docs);
        let Some(c) = session.project.notebooks.get(i).and_then(|nb| nb.cells.get(k)) else { break };
        let (images, hidden) = cell_images(docs, ui.ctx(), session.revision, (i, k), c);
        let cell = Cell { kind: c.kind, source: c.source.clone(), output: c.output.clone(), error: c.error, jupyter: None };
        egui::Frame::NONE.stroke(egui::Stroke::new(1.0, t.border)).corner_radius(4).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let kind = match (cell.kind, &language) {
                    (CellKind::Code, Some(lang)) => lang.clone(),
                    (CellKind::Code, None) => tl!("Commands").to_string(),
                    (CellKind::Markdown, _) => tl!("Text").to_string(),
                };
                ui.label(egui::RichText::new(kind).small().color(t.text_dim));
                if cell.kind == CellKind::Code && language.is_none() && ui.small_button(tl!("Run")).clicked() {
                    // Save an edit in progress first.
                    if let Some((text, _)) = app.docs.edits.remove(&(i, k)) {
                        run(app, "notebook.editCell", json!({"notebook": i, "cell": k, "source": text}));
                    }
                    run(app, "notebook.run", json!({"notebook": i, "cell": k}));
                    crate::doctabs::stay(app);
                    app.map.invalidate();
                }
                if ui.small_button(tl!("Delete")).clicked() {
                    // Other cells' typing is saved before the cells after this one move up.
                    app.docs.edits.remove(&(i, k));
                    let pending: Vec<_> = app.docs.edits.drain().collect();
                    for ((n, c), (text, _)) in pending {
                        run(app, "notebook.editCell", json!({"notebook": n, "cell": c, "source": text}));
                    }
                    run(app, "notebook.removeCell", json!({"notebook": i, "cell": k}));
                }
            });
            if app.docs.edits.get(&(i, k)).is_some_and(|(_, from)| *from != cell.source) {
                app.docs.edits.remove(&(i, k));
            }
            let mut text = app.docs.edits.get(&(i, k)).map_or_else(|| cell.source.clone(), |(t, _)| t.clone());
            // A text cell reads as formatted text until clicked; then it is edited as written.
            let open_id = egui::Id::unique(("notebook_text_open", i, k));
            let open = ui.ctx().data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
            if cell.kind == CellKind::Markdown && !open && !app.docs.edits.contains_key(&(i, k)) {
                let shown = egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(4, 2))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        markdown(ui, &text, t);
                    })
                    .response;
                let click = ui.interact(shown.rect, open_id.with("click"), egui::Sense::click()).on_hover_text(tl!("Click to edit"));
                if click.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
                if click.clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(open_id, true));
                    ui.ctx().memory_mut(|m| m.request_focus(open_id.with("edit")));
                }
                return;
            }
            let edit = egui::TextEdit::multiline(&mut text).desired_rows(2).desired_width(ui.available_width()).id(open_id.with("edit"));
            let edit = if cell.kind == CellKind::Code { edit.code_editor() } else { edit };
            let resp = ui.add(edit);
            if resp.changed() {
                app.docs.edits.insert((i, k), (text.clone(), cell.source.clone()));
            }
            if resp.lost_focus() {
                ui.ctx().data_mut(|d| d.insert_temp(open_id, false));
            }
            if resp.lost_focus()
                && let Some((text, _)) = app.docs.edits.remove(&(i, k))
                && text != cell.source
            {
                run(app, "notebook.editCell", json!({"notebook": i, "cell": k, "source": text}));
            }
            if let Some(out) = &cell.output {
                let c = if cell.error { Color32::from_rgb(0xC0, 0x30, 0x30) } else { t.text_dim };
                ui.label(egui::RichText::new(out.as_str()).small().monospace().color(c));
            }
            for tex in images {
                let size = tex.size_vec2();
                let w = size.x.min(ui.available_width()).max(1.0);
                ui.image((tex.id(), vec2(w, w * size.y / size.x.max(1.0))));
            }
            if hidden > 0 {
                let note = tl!("Some images aren't shown: the notebook's images use all the memory set aside for them.");
                ui.label(egui::RichText::new(note).small().color(t.text_dim));
            }
        });
        ui.add_space(4.0);
    }
    // Every cell has now named its images: after a change, or when some wait for room, drop the
    // textures of images not in this notebook (a closed one's, or another's: they decode again
    // when shown).
    let waiting = app.docs.images.values().any(|e| matches!(e, NotebookImage::Waiting(_)));
    if waiting || app.docs.image_pruned != app.session.revision {
        app.docs.image_pruned = app.session.revision;
        let live: std::collections::HashSet<u64> = app.docs.image_keys.values().copied().collect();
        let before = app.docs.images.len();
        app.docs.images.retain(|k, _| live.contains(k));
        // The waiting images try the freed room on the next frame.
        if app.docs.images.len() < before {
            ui.ctx().request_repaint();
        }
    }
    ui.horizontal(|ui| {
        let add = match &language {
            Some(lang) => crate::i18n::fmt("Add {language}", &[("language", lang.as_str())]),
            None => tl!("Add Commands").to_string(),
        };
        if ui.button(add).clicked() {
            run(app, "notebook.addCell", json!({"notebook": i, "kind": "code"}));
        }
        if ui.button(tl!("Add Text")).clicked() {
            run(app, "notebook.addCell", json!({"notebook": i, "kind": "markdown"}));
        }
    });
}

/// A text cell's Markdown, simply: `#` and `##` headings, `-` and `*` list items, `>` quotes,
/// and paragraphs (`code` in a monospace face).
fn markdown(ui: &mut Ui, text: &str, t: &Tokens) {
    if text.trim().is_empty() {
        ui.label(egui::RichText::new(tl!("Empty text: click to write")).italics().color(t.text_dim));
        return;
    }
    ui.spacing_mut().item_spacing.y = 3.0;
    for line in text.lines() {
        let l = line.trim_end();
        if let Some(h) = l.strip_prefix("# ") {
            ui.label(egui::RichText::new(h).size(20.0).strong());
        } else if let Some(h) = l.strip_prefix("## ") {
            ui.label(egui::RichText::new(h).size(16.5).strong());
        } else if let Some(h) = l.strip_prefix("### ") {
            ui.label(egui::RichText::new(h).size(14.0).strong());
        } else if let Some(item) = l.trim_start().strip_prefix("- ").or_else(|| l.trim_start().strip_prefix("* ")) {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.label("•");
                inline(ui, item);
            });
        } else if let Some(q) = l.strip_prefix("> ") {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(q).italics().color(t.text_dim));
            });
        } else if l.is_empty() {
            ui.add_space(4.0);
        } else {
            ui.horizontal_wrapped(|ui| inline(ui, l));
        }
    }
}

/// A line's words, its `code` in a monospace face and its **bold** in bold.
fn inline(ui: &mut Ui, line: &str) {
    ui.spacing_mut().item_spacing.x = 0.0;
    for (k, part) in line.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        if k % 2 == 1 {
            ui.label(egui::RichText::new(part).monospace());
            continue;
        }
        for (j, bit) in part.split("**").enumerate() {
            if !bit.is_empty() {
                ui.label(if j % 2 == 1 { egui::RichText::new(bit).strong() } else { egui::RichText::new(bit) });
            }
        }
    }
}

/// Longest side of a notebook image drawn, and the most image memory (RGBA) kept for them.
const MAX_IMAGE_SIDE: u32 = 4096;
const IMAGE_BUDGET: usize = 256 << 20;

/// The textures of a cell's PNG outputs, and how many are waiting for room in the budget.
fn cell_images(
    docs: &mut DocState,
    ctx: &egui::Context,
    revision: u64,
    at: (usize, usize),
    cell: &Cell,
) -> (Vec<egui::TextureHandle>, usize) {
    use std::hash::BuildHasher;
    if docs.image_revision != revision {
        docs.image_keys.clear();
        docs.image_revision = revision;
    }
    let max_side = ctx.input(|i| i.max_texture_side).min(MAX_IMAGE_SIDE as usize) as u32;
    let used = |docs: &DocState| -> usize {
        docs.images.values().map(|e| if let NotebookImage::Shown(t) = e { t.size()[0] * t.size()[1] * 4 } else { 0 }).sum()
    };
    let (mut out, mut hidden) = (Vec::new(), 0);
    for (j, png) in cell.images().iter().enumerate() {
        let key = *docs.image_keys.entry((at.0, at.1, j)).or_insert_with(|| docs.image_hasher.hash_one(png.as_ref()));
        let (bytes, png) = match docs.images.get(&key) {
            Some(NotebookImage::Shown(tex)) => {
                out.push(tex.clone());
                continue;
            }
            Some(NotebookImage::Unreadable) => continue,
            // Retried once something else frees room.
            Some(NotebookImage::Waiting(bytes)) => {
                if used(docs) + bytes > IMAGE_BUDGET {
                    hidden += 1;
                    continue;
                }
                (*bytes, png_bytes(png))
            }
            None => {
                // The header gives the size, so an image that can't fit isn't decoded.
                let png = png_bytes(png);
                let Some((w, h)) = png.as_deref().and_then(|p| png_dimensions(p, max_side)) else {
                    docs.images.insert(key, NotebookImage::Unreadable);
                    continue;
                };
                let bytes = w as usize * h as usize * 4;
                // Evicting happens after every cell has named its images (in `notebook`).
                if used(docs) + bytes > IMAGE_BUDGET {
                    docs.images.insert(key, NotebookImage::Waiting(bytes));
                    hidden += 1;
                    continue;
                }
                (bytes, png)
            }
        };
        let entry = match png.as_deref().and_then(|p| decode_png(p, max_side)) {
            Some(img) if img.width() * img.height() * 4 == bytes => {
                let tex = ctx.load_texture("notebook_image", img, egui::TextureOptions::LINEAR);
                out.push(tex.clone());
                NotebookImage::Shown(tex)
            }
            _ => NotebookImage::Unreadable,
        };
        docs.images.insert(key, entry);
    }
    (out, hidden)
}

/// A base64 PNG from a notebook file (hostile input) as bytes.
fn png_bytes(b64: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let clean: Vec<u8> = b64.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(clean).ok()
}

/// A PNG reader that refuses images over `max_side` pixels a side (at most `MAX_IMAGE_SIDE`).
fn png_reader(bytes: &[u8], max_side: u32) -> image::ImageReader<std::io::Cursor<&[u8]>> {
    let max_side = max_side.min(MAX_IMAGE_SIDE);
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(u64::from(max_side) * u64::from(max_side) * 8);
    reader.limits(limits);
    reader
}

/// The size a PNG's header gives, if within `max_side` pixels a side; nothing is decoded.
fn png_dimensions(png: &[u8], max_side: u32) -> Option<(u32, u32)> {
    let (w, h) = png_reader(png, max_side).into_dimensions().ok()?;
    (w <= max_side.min(MAX_IMAGE_SIDE) && h <= max_side.min(MAX_IMAGE_SIDE)).then_some((w, h))
}

/// A PNG from a notebook file (hostile input): `None` unless it decodes within `max_side`
/// pixels a side (at most `MAX_IMAGE_SIDE`, and what the GPU takes).
fn decode_png(png: &[u8], max_side: u32) -> Option<egui::ColorImage> {
    let img = png_reader(png, max_side).decode().ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Shared items (Publish › Share As › Jobs) with their Manage tools, and the data stores.
pub fn shares(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    message(app, ui, t);
    let items = app.session.project.shared.clone();
    if items.is_empty() {
        ui.label(
            egui::RichText::new(tl!("Nothing shared yet. Publish › Share As makes web maps, layers, styles, scenes and more.")).weak(),
        );
    }
    for it in items.iter().rev() {
        egui::Frame::NONE.stroke(egui::Stroke::new(1.0, t.border)).corner_radius(4).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let label = rustgis_engine::cmd::sharing::KINDS.iter().find(|k| k.0 == it.kind).map_or("File", |k| k.2);
            ui.label(egui::RichText::new(format!("{} · {}", it.name, tl!(label))).font(semibold(12.0)));
            ui.label(egui::RichText::new(&it.path).small().color(t.text_dim));
            let manage = match it.kind.as_str() {
                "webMap" => Some(("Save Web Map", "share.saveWebMap")),
                "webLayer" => Some(("Replace Web Layer", "share.replaceWebLayer")),
                "webScene" => Some(("Save Web Scene", "share.saveWebScene")),
                "linkChart" => Some(("Save Web Link Chart", "share.saveWebLinkChart")),
                _ => None,
            };
            if let Some((text, cmd)) = manage {
                let mut p = json!({"item": it.id});
                // A web layer is replaced from the selected layer.
                if cmd == "share.replaceWebLayer"
                    && let Some(l) = app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| !l.is_raster())
                {
                    p["layer"] = json!(l.name);
                }
                if ui.small_button(tl!(text)).clicked() {
                    run(app, cmd, p);
                }
            }
        });
        ui.add_space(4.0);
    }
    heading(ui, "Data Stores");
    let stores = app.session.project.data_stores.clone();
    for d in &stores {
        ui.horizontal(|ui| {
            ui.label(format!("{} — {}", d.name, d.path));
            if ui.small_button(tl!("Remove")).clicked() {
                run(app, "share.dataStore", json!({"remove": d.name}));
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    ui.horizontal(|ui| {
        if ui.button(tl!("Add Data Store…")).clicked()
            && let Some(dir) = crate::filedialog::FileDialog::new().pick_folder()
        {
            run(app, "share.dataStore", json!({"path": dir.display().to_string()}));
        }
        if !stores.is_empty()
            && ui.button(tl!("Upload File…")).clicked()
            && let Some(f) = crate::filedialog::FileDialog::new().pick_file()
        {
            run(app, "share.upload", json!({"path": f.display().to_string()}));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::new(1, 1).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        // Rewrite the header's size, and its checksum, so only the size is wrong.
        bytes[16..20].copy_from_slice(&w.to_be_bytes());
        bytes[20..24].copy_from_slice(&h.to_be_bytes());
        let crc = !bytes[12..29]
            .iter()
            .fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1))));
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    #[test]
    fn notebook_images_decode_within_limits() {
        use base64::Engine;
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        // A real 3000 x 1 image, so the side limit is what refuses it.
        let mut wide = Vec::new();
        image::RgbaImage::new(3000, 1).write_to(&mut std::io::Cursor::new(&mut wide), image::ImageFormat::Png).unwrap();
        assert!(png_bytes(&b64(&wide)).and_then(|p| decode_png(&p, MAX_IMAGE_SIDE)).is_some());
        let decode = |b64: &str, side| png_bytes(b64).and_then(|p| decode_png(&p, side));
        let dimensions = |b64: &str, side| png_bytes(b64).and_then(|p| png_dimensions(&p, side));
        let small = decode(&format!("{}\n", b64(&png(1, 1))), MAX_IMAGE_SIDE).expect("a small PNG decodes, line break and all");
        assert_eq!(small.size, [1, 1]);
        // A header claiming a huge image is refused before anything that size is allocated.
        assert!(decode(&b64(&png(100_000, 100_000)), MAX_IMAGE_SIDE).is_none());
        // Nor one over the GPU's largest texture.
        assert!(decode(&b64(&png(1, 1)), 2048).is_some());
        assert!(decode(&b64(&wide), 2048).is_none());
        assert!(decode("not base64!", MAX_IMAGE_SIDE).is_none());
        // The size is read from the header alone, and refused the same way.
        assert_eq!(dimensions(&b64(&png(1, 1)), MAX_IMAGE_SIDE), Some((1, 1)));
        assert_eq!(dimensions(&b64(&wide), 2048), None);
        assert_eq!(dimensions(&b64(&png(100_000, 100_000)), MAX_IMAGE_SIDE), None);
    }
}
