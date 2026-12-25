//! The Metro Map tab ([`crate::doctabs::Doc::Metro`]): draws maps in the style of a metro's
//! ([`rustgis_engine::render::metro`]): stations are put on a grid and joined by coloured lines
//! that keep to straight and 45 degree ways and run side by side; rivers and parks go under them.
//! A map is drawn by hand, or made from a list or a sheet, as an infographic of a course, a
//! workflow or a timeline. It goes to a layout (as items to edit), the Document, a slide or a file.

use egui::{Align2, Color32, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::Rgba;
use rustgis_engine::render::metro::{self, Align, Area, AreaKind, Drawing, Look, Mark, Metro, Names, Of, Part, Side, list, place};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::theme::Tokens;

/// The project's setting key.
pub(crate) const KEY: &str = "metroMaps";
const MOST_MAPS: usize = 30;
const UNDO: usize = 100;
/// The side panel's width, and the least the drawing keeps beside it.
const PANEL: f32 = 216.0;
const BESIDE: f32 = 380.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Move,
    Line,
    River,
    Park,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pick {
    Station(u32),
    Line(usize),
    Area(usize),
    /// A corner of an area.
    Corner(usize, usize),
    Key,
}

#[derive(Default)]
pub struct State {
    pub maps: Vec<Metro>,
    pub at: usize,
    settled: Vec<Metro>,
    changed: Option<f64>,
    undo: Vec<(Vec<Metro>, usize)>,
    redo: Vec<(Vec<Metro>, usize)>,
    tool: Tool,
    pick: Option<Pick>,
    /// The line being drawn, and whether it grows from its start.
    line: Option<usize>,
    front: bool,
    /// The river or park being drawn.
    area: Option<usize>,
    /// Millimetres at the drawing's corner, and points to a millimetre; none: all of it fits.
    view: Option<(Pos2, f32)>,
    drag: Option<Pick>,
    /// Set out as last seen.
    drawn: Option<(Metro, Drawing)>,
    /// The list open to edit, and what was wrong with it.
    list: Option<String>,
    wrong: Option<String>,
    /// The name field takes the keyboard.
    name_it: bool,
}

impl State {
    pub(crate) fn can_undo(&self, redo: bool) -> bool {
        if redo { !self.redo.is_empty() } else { !self.undo.is_empty() || self.maps != self.settled }
    }

    pub(crate) fn undo(&mut self, redo: bool) {
        self.settle();
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some((maps, at)) = from.pop() {
            to.push((std::mem::replace(&mut self.maps, maps), self.at));
            self.at = at;
            self.settled = self.maps.clone();
            self.rest();
        }
    }

    fn settle(&mut self) {
        self.changed = None;
        if self.maps != self.settled {
            self.undo.push((std::mem::replace(&mut self.settled, self.maps.clone()), self.at));
            if self.undo.len() > UNDO {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    /// Nothing picked or half drawn, after the map changed under them.
    fn rest(&mut self) {
        (self.pick, self.line, self.area, self.drag, self.front) = (None, None, None, None, false);
        self.at = self.at.min(self.maps.len().saturating_sub(1));
    }

    fn map(&self) -> Option<&Metro> {
        self.maps.get(self.at)
    }

    fn map_mut(&mut self) -> Option<&mut Metro> {
        self.maps.get_mut(self.at)
    }

    /// Ends what is being drawn; a river of one point, or a line of one station, goes.
    fn finish(&mut self) {
        let (line, area) = (self.line.take(), self.area.take());
        self.front = false;
        if let Some(m) = self.map_mut() {
            if let Some(i) = area
                && m.areas.get(i).is_some_and(|a| a.points.len() < if a.kind == AreaKind::Park { 3 } else { 2 })
            {
                m.areas.remove(i);
            }
            if let Some(i) = line
                && m.lines.get(i).is_some_and(|l| l.stops.is_empty())
            {
                m.lines.remove(i);
                self.pick = None;
            }
        }
        if let Some(i) = area {
            self.pick = self.map().filter(|m| i < m.areas.len()).map(|_| Pick::Area(i));
        }
    }

    fn drawing(&mut self) -> Option<Drawing> {
        let m = self.maps.get(self.at)?;
        if let Some((was, d)) = &self.drawn
            && was == m
        {
            return Some(d.clone());
        }
        let d = metro::draw(m);
        self.drawn = Some((m.clone(), d.clone()));
        Some(d)
    }

    fn add(&mut self, m: Metro) {
        if self.maps.len() < MOST_MAPS {
            self.finish();
            self.maps.push(m);
            self.at = self.maps.len() - 1;
            self.view = None;
            self.tool = Tool::Move;
            self.rest();
        }
    }
}

fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), c.a())
}

fn rgba(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba::new(r, g, b, a)
}

// -------------------------------------------------------------------------------- the project's

pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let s = &app.ui.metro;
    (!s.maps.is_empty()).then(|| json!({"maps": s.maps}))
}

pub fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) => {
            settings.insert(KEY.to_string(), v);
        }
    }
}

pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let maps = v["maps"].as_array().into_iter().flatten().filter_map(|m| serde_json::from_value::<Metro>(m.clone()).ok());
    let maps: Vec<Metro> = maps
        .take(MOST_MAPS)
        .map(|mut m| {
            m.clamp();
            m
        })
        .collect();
    app.ui.metro = State { settled: maps.clone(), maps, ..State::default() };
}

// ------------------------------------------------------------------------------- what goes out

fn title(m: &Metro) -> String {
    [&m.title, &m.name].into_iter().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or(tl!("Metro Map")).to_string()
}

/// The map on a page of its own.
fn page(app: &mut RustGisApp) -> Option<rustgis_engine::map::layout::Layout> {
    let d = app.ui.metro.drawing()?;
    app.ui.metro.map().map(|m| metro::page(m, &d, 5.0))
}

/// The map as a file: `png`, `svg` or `pdf`.
pub(crate) fn bytes(app: &mut RustGisApp, format: &str) -> Result<Vec<u8>, String> {
    use rustgis_engine::render::{layout, pdf, svg};
    let l = page(app).ok_or(tl!("There is no metro map yet."))?;
    let info = Default::default();
    match format {
        "svg" => Ok(svg::layout_svg(&l, &mut [], 150.0, &info)?.0.into_bytes()),
        "pdf" => {
            let (d, _) = layout::render_drawing(&l, &mut [], 150.0, &info)?;
            Ok(pdf::write(&[pdf::Page::drawing(d, l.width, l.height)], &l.name))
        }
        _ => layout::render(&l, &mut [], 250.0, &info)?.encode_png().map_err(|e| e.to_string()),
    }
}

/// The picture (base64) and its size.
fn picture(app: &mut RustGisApp) -> Result<(String, u32, u32), String> {
    use base64::Engine as _;
    let png = bytes(app, "png")?;
    // (Its header holds its size.)
    let side = |at: usize| png.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(1, u32::from_be_bytes);
    Ok((base64::engine::general_purpose::STANDARD.encode(&png), side(16), side(20)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum To {
    Page,
    Layout,
    Document,
    Slide,
    Sheet,
}

fn send(app: &mut RustGisApp, to: To) -> Result<(), String> {
    let name = app.ui.metro.map().map(title).ok_or(tl!("There is no metro map yet."))?;
    match to {
        To::Page => {
            let l = page(app).ok_or(tl!("There is no metro map yet."))?;
            app.run("layout.import", json!({"text": serde_json::to_string(&l).map_err(|e| e.to_string())?}))?;
            let last = app.session.project.layouts.len().saturating_sub(1);
            app.run("layout.activate", json!({"layout": last}))?;
            crate::doctabs::leave(app);
        }
        To::Layout => {
            let (image, w, h) = picture(app)?;
            crate::plotsend::image_to_layout(app, image, f64::from(h) / f64::from(w.max(1)))?;
        }
        To::Document => {
            let (image, w, h) = picture(app)?;
            use crate::document::{Block, FILE_SOURCE, Kind};
            let blocks = [
                Block { text: name, level: 2, ..Block::new(Kind::Heading) },
                Block { image, size: (w, h), map: FILE_SOURCE.into(), ..Block::new(Kind::Map) },
            ];
            app.ui.document.blocks.extend(blocks);
            crate::doctabs::open(app, crate::doctabs::Doc::Document);
        }
        To::Slide => {
            let (image, _, _) = picture(app)?;
            if app.session.project.presentations.is_empty() {
                app.run("presentation.new", json!({}))?;
            }
            let added = app.run("presentation.imagePage", json!({"title": name, "image": image}))?;
            if let Some(k) = added["page"].as_u64().and_then(|k| usize::try_from(k).ok()) {
                (app.docs.page, app.docs.step) = (k, 0);
            }
            crate::doctabs::open(app, crate::doctabs::Doc::Presentation);
        }
        To::Sheet => {
            let rows = app.ui.metro.map().map(list::to_rows).unwrap_or_default();
            let book = &mut app.ui.sheet.book;
            let clean: String = name.chars().map(|c| if "!:'[]*?/\\".contains(c) { ' ' } else { c }).take(24).collect();
            let mut sheet = clean.trim().to_string();
            let mut n = 1;
            while book.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&sheet)) {
                n += 1;
                sheet = format!("{} {n}", clean.trim());
            }
            let new = crate::sheet::Sheet::from_rows(&sheet, &rows);
            book.edit_sheets(|sheets, active| {
                sheets.push(new);
                *active = sheets.len() - 1;
            });
            crate::doctabs::open(app, crate::doctabs::Doc::Spreadsheet);
        }
    }
    Ok(())
}

fn save(app: &mut RustGisApp, format: &str) {
    let Some(name) = app.ui.metro.map().map(title) else { return };
    match bytes(app, format) {
        Ok(b) => crate::document::save(app, &format!("{}.{format}", name.replace(['/', '\\', ':'], " ")), format, tl!("Metro Map"), b),
        Err(e) => app.session.notify(e, true),
    }
}

/// A map from the sheet shown in the Spreadsheet.
fn from_sheet(app: &mut RustGisApp) -> Result<(), String> {
    let book = &mut app.ui.sheet.book;
    let at = book.active;
    let rows: Vec<Vec<String>> = book.rows(at).into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    if rows.is_empty() {
        return Err(tl!("The Spreadsheet's sheet is empty: put a line and a station in each row.").to_string());
    }
    let name = book.sheets.get(at).map(|s| s.name.clone()).unwrap_or_default();
    let mut m = list::from_rows(&rows)?;
    (m.title, m.name, m.ends, m.key) = (name.clone(), name, true, false);
    app.ui.metro.add(m);
    Ok(())
}

// -------------------------------------------------------------------------------------- the keys

/// The tab's keys, taken before the map's: Delete, Escape, Enter and the arrows.
pub(crate) fn keys(app: &mut RustGisApp, ctx: &egui::Context) {
    if !crate::doctabs::works(app, crate::doctabs::Doc::Metro) || ctx.text_edit_focused() {
        return;
    }
    let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let st = &mut app.ui.metro;
    if pressed(Key::Delete) || pressed(Key::Backspace) {
        remove(st);
    }
    if pressed(Key::Escape) || (st.tool != Tool::Move && pressed(Key::Enter)) {
        if st.line.is_none() && st.area.is_none() {
            (st.tool, st.pick) = (Tool::Move, None);
        }
        st.finish();
    }
    if let Some(Pick::Station(id)) = st.pick {
        for (k, d) in
            [(Key::ArrowLeft, [-0.5, 0.0]), (Key::ArrowRight, [0.5, 0.0]), (Key::ArrowUp, [0.0, -0.5]), (Key::ArrowDown, [0.0, 0.5])]
        {
            if pressed(k)
                && let Some(s) = st.map_mut().and_then(|m| m.station_mut(id))
            {
                s.at = [s.at[0] + d[0], s.at[1] + d[1]];
            }
        }
    }
}

/// Takes away what is picked.
fn remove(st: &mut State) {
    let Some(pick) = st.pick.take() else { return };
    (st.line, st.area) = (None, None);
    let Some(m) = st.map_mut() else { return };
    match pick {
        Pick::Station(id) => m.remove_station(id),
        Pick::Line(i) => m.remove_line(i),
        Pick::Area(i) if i < m.areas.len() => {
            m.areas.remove(i);
        }
        Pick::Corner(i, k) => {
            let least = if m.areas.get(i).is_some_and(|a| a.kind == AreaKind::Park) { 3 } else { 2 };
            if let Some(a) = m.areas.get_mut(i).filter(|a| a.points.len() > least && k < a.points.len()) {
                a.points.remove(k);
            }
        }
        Pick::Key => m.key = false,
        Pick::Area(_) => {}
    }
}

// -------------------------------------------------------------------------------------- the tab

pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(6.0, 1.0);
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            ui.spacing_mut().interact_size.y = 18.0;
            if app.ui.metro.maps.is_empty() && app.ui.metro.list.is_none() {
                start(app, ui, &t);
                return;
            }
            bar(app, ui);
            let room = ui.available_size();
            // On a phone the panel is under the drawing.
            let beside = room.x > PANEL + BESIDE;
            let whole = Rect::from_min_size(ui.cursor().min, room);
            let (canvas, panel) = if beside {
                let x = whole.max.x - PANEL;
                (Rect::from_min_max(whole.min, pos2(x - 6.0, whole.max.y)), Rect::from_min_max(pos2(x, whole.min.y), whole.max))
            } else {
                let y = whole.max.y - (room.y * 0.36).clamp(110.0, 260.0);
                (Rect::from_min_max(whole.min, pos2(whole.max.x, y - 4.0)), Rect::from_min_max(pos2(whole.min.x, y), whole.max))
            };
            draw(app, ui, &t, canvas);
            let mut side = ui.new_child(egui::UiBuilder::new().max_rect(panel).id_salt("metro_panel"));
            side.set_clip_rect(panel.expand(2.0));
            egui::ScrollArea::vertical().id_salt("metro_panel_scroll").auto_shrink([false, false]).show(&mut side, |ui| {
                if app.ui.metro.list.is_some() {
                    list_editor(app, ui, &t);
                } else {
                    settings(app, ui, &t);
                }
            });
            ui.allocate_rect(whole, Sense::hover());
        });
    });
    after(app, ui);
}

/// Makes a change one that can be undone once it is over.
fn after(app: &mut RustGisApp, ui: &Ui) {
    let st = &mut app.ui.metro;
    if st.maps == st.settled {
        st.changed = None;
        return;
    }
    let (now, busy) = ui.input(|i| (i.time, i.pointer.any_down()));
    let since = *st.changed.get_or_insert(now);
    if !busy && now - since > 0.6 {
        st.settle();
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
}

/// The ways to make a map.
fn makers(app: &mut RustGisApp, ui: &mut Ui) {
    if ui.button(tl!("Empty: Draw It")).on_hover_text(tl!("Click to put stations; a line joins them")).clicked() {
        app.ui.metro.add(Metro { name: tl!("Metro Map").to_string(), ..Metro::default() });
        app.ui.metro.tool = Tool::Line;
        ui.close();
    }
    if ui.button(tl!("From a List…")).on_hover_text(tl!("One row for each line: Name: A > B > C")).clicked() {
        app.ui.metro.add(Metro { name: tl!("Metro Map").to_string(), ends: true, key: false, ..Metro::default() });
        app.ui.metro.list = Some(String::new());
        ui.close();
    }
    if ui.button(tl!("From the Spreadsheet")).on_hover_text(tl!("Its sheet in view: a line and a station in each row")).clicked() {
        if let Err(e) = from_sheet(app) {
            app.session.notify(e, true);
        }
        ui.close();
    }
    for (i, (name, _)) in list::SAMPLES.iter().enumerate() {
        if ui.button(tl!(name)).on_hover_text(tl!("A ready one to change")).clicked() {
            if let Some(m) = list::sample(i) {
                app.ui.metro.add(m);
            }
            ui.close();
        }
    }
}

fn start(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.add_space(10.0);
    ui.label(RichText::new(tl!("Metro Map")).size(16.0).strong());
    ui.label(RichText::new(tl!("A network, a course, a workflow or a timeline drawn as a metro map")).color(t.text_dim));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| makers(app, ui));
}

fn bar(app: &mut RustGisApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let st = &mut app.ui.metro;
        let names: Vec<String> = st.maps.iter().map(title).collect();
        if names.len() > 1 {
            let now = names.get(st.at).cloned().unwrap_or_default();
            let mut at = st.at;
            let r = egui::ComboBox::from_id_salt("metro_which").width(120.0).truncate().selected_text(now).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut at, i, n);
                }
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Metro Map")));
            if at != st.at {
                st.finish();
                st.rest();
                (st.at, st.view, st.list) = (at, None, None);
            }
        }
        ui.menu_button("+", |ui| {
            ui.set_min_width(170.0);
            makers(app, ui);
        })
        .response
        .on_hover_text(tl!("New Metro Map"));
        ui.separator();
        let st = &mut app.ui.metro;
        for (tool, name, tip) in [
            (Tool::Move, "Move", "Drag a station; drag the page to move about; double-click a line to add a station on it"),
            (Tool::Line, "Line", "Click to add stations one after another, or click one to go through it. Enter ends the line"),
            (Tool::River, "River", "Click along it; Enter ends it"),
            (Tool::Park, "Park", "Click its corners; Enter ends it"),
        ] {
            if ui.selectable_label(st.tool == tool, tl!(name)).on_hover_text(tl!(tip)).clicked() {
                st.finish();
                st.tool = tool;
                // The picked line goes on.
                if let (Tool::Line, Some(Pick::Line(i))) = (tool, st.pick) {
                    st.line = Some(i);
                }
            }
        }
        ui.separator();
        for (sign, tip, redo) in [("↶", "Undo", false), ("↷", "Redo", true)] {
            if ui.add_enabled(st.can_undo(redo), egui::Button::new(sign)).on_hover_text(tl!(tip)).clicked() {
                st.undo(redo);
            }
        }
        if ui.button("⛶").on_hover_text(tl!("Show All")).clicked() {
            st.view = None;
        }
        ui.separator();
        if let Some(m) = st.map_mut() {
            for (look, name) in Look::ALL {
                ui.selectable_value(&mut m.look, look, tl!(name));
            }
        }
        ui.separator();
        let open = st.list.is_some();
        if ui.selectable_label(open, tl!("List")).on_hover_text(tl!("The lines and stations as text")).clicked() {
            st.finish();
            st.wrong = None;
            st.list = if open { None } else { st.map().map(list::to_text) };
        }
        ui.menu_button(tl!("Send to ▾"), |ui| {
            for (to, name, tip) in [
                (To::Page, "New Layout", "A page of its own, each line and name an item to edit"),
                (To::Layout, "Map Layout", "As a picture on the layout"),
                (To::Document, "Document", "A picture at the end of the Document"),
                (To::Slide, "Slide", "A page of the presentation"),
                (To::Sheet, "Spreadsheet", "Its lines and stations as a table"),
            ] {
                if ui.button(tl!(name)).on_hover_text(tl!(tip)).clicked() {
                    if let Err(e) = send(app, to) {
                        app.session.notify(e, true);
                    }
                    ui.close();
                }
            }
            ui.separator();
            for (format, name) in [("svg", "SVG (vector)"), ("pdf", "PDF"), ("png", "PNG image")] {
                if ui.button(tl!(name)).clicked() {
                    save(app, format);
                    ui.close();
                }
            }
        });
        ui.menu_button("…", |ui| {
            let st = &mut app.ui.metro;
            if ui.button(tl!("Arrange Again")).on_hover_text(tl!("New places for all stations, in rows")).clicked() {
                if let Some(m) = st.map_mut() {
                    place::arrange(m);
                    place::untangle(m);
                }
                st.rest();
                st.view = None;
                ui.close();
            }
            if ui.button(tl!("Untangle Lines")).on_hover_text(tl!("Puts lines side by side in the order that crosses least")).clicked() {
                if let Some(m) = st.map_mut() {
                    place::untangle(m);
                }
                st.rest();
                ui.close();
            }
            if ui.button(tl!("Duplicate")).clicked() {
                if let Some(m) = st.map().cloned() {
                    st.add(m);
                }
                ui.close();
            }
            if ui.button(tl!("Delete This Map")).clicked() {
                if st.at < st.maps.len() {
                    st.maps.remove(st.at);
                }
                st.rest();
                (st.view, st.list) = (None, None);
                ui.close();
            }
        })
        .response
        .on_hover_text(tl!("More"));
    });
}

// ------------------------------------------------------------------------------------ the panel

fn list_editor(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let st = &mut app.ui.metro;
    let Some(mut text) = st.list.take() else { return };
    ui.label(
        RichText::new(tl!("Name: A > B > C, a row for each line. The same station on two lines joins them.")).small().color(t.text_dim),
    );
    let hint = "Red #E05A2B: Market > River > School\nBlue: Park > River > Temple";
    let r = ui.add(egui::TextEdit::multiline(&mut text).hint_text(hint).desired_width(f32::INFINITY).desired_rows(14));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, tl!("List")));
    let mut open = true;
    ui.horizontal(|ui| {
        if ui.button(RichText::new(tl!("Apply")).strong()).clicked() {
            match list::from_text(&text) {
                Ok(new) => {
                    let first = st.map().is_none_or(|m| m.stations.is_empty());
                    if let Some(m) = st.map_mut() {
                        *m = list::follow(m, new);
                    }
                    st.rest();
                    if first {
                        st.view = None;
                    }
                    st.wrong = None;
                    text = st.map().map(list::to_text).unwrap_or_default();
                }
                Err(e) => st.wrong = Some(tl_raw!(e.as_str()).to_string()),
            }
        }
        if ui.button(tl!("Close")).clicked() {
            open = false;
        }
    });
    if let Some(e) = &st.wrong {
        ui.label(RichText::new(e).small().color(t.red));
    }
    if open {
        st.list = Some(text);
    }
}

/// A setting's name, in a column of its own.
fn caption(ui: &mut Ui, name: &str) {
    ui.allocate_ui_with_layout(vec2(58.0, 16.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(58.0);
        ui.add(egui::Label::new(RichText::new(name).small()).truncate());
    });
}

/// A field with its name.
fn field(ui: &mut Ui, name: &str, text: &mut String) -> egui::Response {
    ui.horizontal(|ui| {
        caption(ui, name);
        let r = ui.add(egui::TextEdit::singleline(text).desired_width(ui.available_width() - 4.0));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
        r
    })
    .inner
}

fn choice<T: PartialEq + Copy>(ui: &mut Ui, name: &'static str, now: &mut T, all: &[(T, &'static str)]) {
    ui.horizontal(|ui| {
        caption(ui, tl!(name));
        let shown = all.iter().find(|a| a.0 == *now).map_or("", |a| a.1);
        let r = egui::ComboBox::from_id_salt(name).width(ui.available_width() - 8.0).selected_text(tl!(shown)).show_ui(ui, |ui| {
            for (v, label) in all {
                ui.selectable_value(now, *v, tl!(label));
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!(name)));
    });
}

fn paint(ui: &mut Ui, c: &mut Rgba) {
    ui.spacing_mut().interact_size.x = 20.0;
    let mut now = color(*c);
    if crate::widgets::color_button(ui, &mut now).changed() || now != color(*c) {
        *c = rgba(now).with_alpha(255);
    }
}

fn settings(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let st = &mut app.ui.metro;
    let (pick, at) = (st.pick, st.at);
    let name_it = std::mem::take(&mut st.name_it);
    let mut gone = false;
    let mut to_line: Option<usize> = None;
    let Some(m) = st.maps.get_mut(at) else { return };
    // What is picked first.
    match pick {
        Some(Pick::Station(id)) => {
            let calls = m.lines_at(id);
            let Some(s) = m.station_mut(id) else { return };
            ui.label(RichText::new(tl!("Station")).strong());
            let r = field(ui, tl!("Name"), &mut s.name);
            if name_it {
                r.request_focus();
            }
            field(ui, tl!("Second"), &mut s.name2);
            choice(ui, "Name side", &mut s.side, &Side::ALL);
            choice(ui, "Mark", &mut s.mark, &Mark::ALL);
            ui.horizontal_wrapped(|ui| {
                for i in calls {
                    let Some(l) = m.lines.get(i) else { continue };
                    let name = if l.name.trim().is_empty() { m.badge(i) } else { l.name.clone() };
                    let chip = egui::Button::new(RichText::new(format!("{name} ✕")).small().color(Color32::WHITE)).fill(color(l.color));
                    if ui.add(chip).on_hover_text(tl!("Take it off this line")).clicked()
                        && let Some(l) = m.lines.get_mut(i)
                    {
                        l.stops.retain(|s| *s != id);
                        l.stops.dedup();
                    }
                }
                gone = ui.small_button(tl!("Delete")).clicked();
            });
            ui.separator();
        }
        Some(Pick::Area(i) | Pick::Corner(i, _)) => {
            if let Some(a) = m.areas.get_mut(i) {
                let river = a.kind == AreaKind::River;
                ui.label(RichText::new(if river { tl!("River") } else { tl!("Park") }).strong());
                field(ui, tl!("Name"), &mut a.name);
                ui.horizontal(|ui| {
                    if river {
                        ui.label(RichText::new(tl!("Width")).small());
                        let r = ui.add(egui::DragValue::new(&mut a.width).range(0.1..=6.0).speed(0.02));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!("Width")));
                    }
                    let usual = if river { Rgba::rgb(0xCF, 0xE3, 0xF2) } else { Rgba::rgb(0xE1, 0xEE, 0xD6) };
                    let mut c = a.color.unwrap_or(usual);
                    let was = c;
                    paint(ui, &mut c);
                    if c != was {
                        a.color = Some(c);
                    }
                    if ui.small_button(tl!("Delete")).clicked() {
                        st.pick = Some(Pick::Area(i));
                        gone = true;
                    }
                });
                ui.separator();
            }
        }
        _ => {}
    }
    if gone {
        remove(st);
        return;
    }
    let Some(m) = st.maps.get_mut(at) else { return };
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!("Lines")).strong());
        if ui.small_button("+").on_hover_text(tl!("New line: then click its stations")).clicked() {
            to_line = m.add_line("");
        }
    });
    let mut act: Option<(usize, &str)> = None;
    let mut chosen = None;
    let badges: Vec<String> = (0..m.lines.len()).map(|i| m.badge(i)).collect();
    for (i, l) in m.lines.iter_mut().enumerate() {
        ui.push_id(("metro_line", i), |ui| {
            ui.horizontal(|ui| {
                paint(ui, &mut l.color);
                if ui.selectable_label(pick == Some(Pick::Line(i)), "…").on_hover_text(tl!("Its settings")).clicked() {
                    chosen = Some(i);
                }
                let hint = fmt("Line {n}", &[("n", badges.get(i).map_or("", String::as_str))]);
                let r = ui.add_sized(vec2(ui.available_width() - 2.0, 18.0), egui::TextEdit::singleline(&mut l.name).hint_text(hint));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Name")));
                if r.gained_focus() {
                    chosen = Some(i);
                }
            });
            if pick != Some(Pick::Line(i)) {
                return;
            }
            field(ui, tl!("Second"), &mut l.name2);
            field(ui, tl!("Badge"), &mut l.badge);
            choice(ui, "Drawn", &mut l.stroke, &metro::Stroke::ALL);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut l.ring, tl!("Ring")).on_hover_text(tl!("Back to its first station from its last"));
                for (sign, tip, what) in [("↑", "Up", "up"), ("↓", "Down", "down")] {
                    if ui.small_button(sign).on_hover_text(tl!(tip)).clicked() {
                        act = Some((i, what));
                    }
                }
                if ui.small_button(tl!("+ Stations")).on_hover_text(tl!("Click where they go, after its last one")).clicked() {
                    act = Some((i, "more"));
                }
                if ui.small_button(tl!("Delete")).clicked() {
                    act = Some((i, "remove"));
                }
            });
        });
    }
    if let Some(i) = chosen {
        st.pick = Some(Pick::Line(i));
    }
    match act {
        Some((i, "up")) if i > 0 => {
            m.lines.swap(i, i - 1);
            st.pick = Some(Pick::Line(i - 1));
        }
        Some((i, "down")) if i + 1 < m.lines.len() => {
            m.lines.swap(i, i + 1);
            st.pick = Some(Pick::Line(i + 1));
        }
        Some((i, "more")) => to_line = Some(i),
        Some((_, "remove")) => {
            remove(st);
            return;
        }
        _ => {}
    }
    if let Some(i) = to_line {
        st.finish();
        (st.tool, st.line, st.pick) = (Tool::Line, Some(i), Some(Pick::Line(i)));
    }
    let Some(m) = st.maps.get_mut(at) else { return };
    ui.separator();
    ui.label(RichText::new(tl!("Map")).strong());
    field(ui, tl!("Title"), &mut m.title);
    field(ui, tl!("Under it"), &mut m.subtitle);
    choice(ui, "Names", &mut m.names, &[(Names::Both, "Both"), (Names::First, "First"), (Names::Second, "Second")]);
    ui.horizontal(|ui| {
        for (name, v, range) in [("Text", &mut m.size, 4.0..=24.0), ("Spacing", &mut m.cell, 6.0..=40.0)] {
            ui.label(RichText::new(tl!(name)).small());
            let r = ui.add(egui::DragValue::new(v).range(range).speed(0.1).max_decimals(1));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!(name)));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut m.ends, tl!("Names at the starts"));
        ui.checkbox(&mut m.key, tl!("Legend"));
    });
    let n = fmt("{s} stations, {l} lines", &[("s", &m.stations.len().to_string()), ("l", &m.lines.len().to_string())]);
    ui.label(RichText::new(n).small().color(t.text_dim));
}

// ---------------------------------------------------------------------------------- the drawing

/// A path's nodes as points, its curves in short pieces.
fn flat(nodes: &[rustgis_engine::map::layout::PathNode], closed: bool, to: &dyn Fn([f64; 2]) -> Pos2) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::new();
    let mut push = |p: Pos2| {
        if out.last().is_none_or(|l| l.distance(p) > 0.05) {
            out.push(p);
        }
    };
    let n = nodes.len();
    for i in 0..n {
        let Some(a) = nodes.get(i) else { continue };
        push(to([a.x, a.y]));
        let Some(b) = nodes.get(if i + 1 < n {
            i + 1
        } else if closed {
            0
        } else {
            break;
        }) else {
            continue;
        };
        if a.handle_out.is_none() && b.handle_in.is_none() {
            continue;
        }
        let (p, q) = (a.handle_out.unwrap_or([a.x, a.y]), b.handle_in.unwrap_or([b.x, b.y]));
        for k in 1..=8 {
            let (t, u) = (f64::from(k) / 8.0, 1.0 - f64::from(k) / 8.0);
            let mix = |a: f64, p: f64, q: f64, b: f64| u * u * u * a + 3.0 * u * u * t * p + 3.0 * u * t * t * q + t * t * t * b;
            push(to([mix(a.x, p[0], q[0], b.x), mix(a.y, p[1], q[1], b.y)]));
        }
    }
    out
}

/// Paints a drawing's parts.
fn parts(p: &egui::Painter, d: &Drawing, to: &dyn Fn([f64; 2]) -> Pos2, zoom: f32) {
    for part in &d.parts {
        match part {
            Part::Path { of, nodes, closed, fill, pens, flat: ends } => {
                let mut pts = flat(nodes, *closed, to);
                if *closed && pts.len() > 2 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.distance(*b) < 0.1) {
                    pts.pop();
                }
                if let Some(f) = fill {
                    if matches!(of, Of::Area(_)) {
                        // A park's corners can go in.
                        let ring: Vec<(f64, f64)> = pts.iter().map(|p| (f64::from(p.x), f64::from(p.y))).collect();
                        let mut mesh = egui::Mesh::default();
                        pts.iter().for_each(|p| mesh.colored_vertex(*p, color(*f)));
                        for [a, b, c] in rustgis_engine::geom::triangulate::triangulate(&ring, &[]).unwrap_or_default() {
                            mesh.add_triangle(a as u32, b as u32, c as u32);
                        }
                        p.add(mesh);
                    } else {
                        p.add(egui::Shape::convex_polygon(pts.clone(), color(*f), Stroke::NONE));
                    }
                }
                for pen in pens {
                    let stroke = Stroke::new((pen.width as f32 * zoom).max(0.6), color(pen.color));
                    if let [on, off] = pen.dash.as_slice() {
                        p.extend(egui::Shape::dashed_line(&pts, stroke, *on as f32 * zoom, *off as f32 * zoom));
                    } else if *closed {
                        p.add(egui::Shape::closed_line(pts.clone(), stroke));
                    } else {
                        if !ends {
                            for e in [pts.first(), pts.last()].into_iter().flatten() {
                                p.circle_filled(*e, stroke.width / 2.0, stroke.color);
                            }
                        }
                        p.add(egui::Shape::line(pts.clone(), stroke));
                    }
                }
            }
            Part::Text { text, mid, size, pt, align, bold, color: c, angle, .. } => {
                let px = (*pt * 25.4 / 72.0) as f32 * zoom;
                if px < 2.0 {
                    continue;
                }
                let font = if *bold { crate::theme::semibold(px) } else { FontId::proportional(px) };
                let mut job = egui::text::LayoutJob::simple(text.clone(), font, color(*c), f32::INFINITY);
                let (halign, anchor, off) = match align {
                    Align::Left => (egui::Align::LEFT, Align2::LEFT_CENTER, -0.5),
                    Align::Center => (egui::Align::Center, Align2::CENTER_CENTER, 0.0),
                    Align::Right => (egui::Align::RIGHT, Align2::RIGHT_CENTER, 0.5),
                };
                job.halign = halign;
                let galley = p.layout_job(job);
                let a = angle.to_radians();
                let at = to([mid[0] + size[0] * off * a.cos(), mid[1] + size[0] * off * a.sin()]);
                // The galley's own box starts left of its origin where it is not set to the left.
                let r = anchor.anchor_size(at, galley.size());
                let origin = r.min - galley.rect.min.to_vec2();
                if angle.abs() < 0.01 {
                    p.galley(origin, galley, color(*c));
                } else {
                    let rot = egui::emath::Rot2::from_angle(a as f32);
                    let turned = at + rot * (origin - at);
                    p.add(egui::epaint::TextShape::new(turned, galley, color(*c)).with_angle(a as f32));
                }
            }
        }
    }
}

/// What is at `p` (millimetres), `near` as far off as it may be.
fn under(m: &Metro, d: &Drawing, p: [f64; 2], near: f64) -> Option<Pick> {
    let far = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    let station = d.stations.iter().map(|s| (s.0, far(s.1) - s.2)).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((id, _)) = station.filter(|s| s.1 < near) {
        return Some(Pick::Station(id));
    }
    let line = d.tracks.iter().enumerate().filter_map(|(i, t)| {
        let near = t.windows(2).filter_map(|w| Some(metro::route::off(p, w.first()?.0, w.get(1)?.0))).fold(f64::MAX, f64::min);
        (near < f64::MAX).then_some((i, near))
    });
    if let Some((i, _)) = line.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|l| l.1 < d.line_width / 2.0 + near * 0.6) {
        return Some(Pick::Line(i));
    }
    // A name is its station's.
    for part in d.parts.iter().rev() {
        if let Part::Text { of: Of::Station(id), mid, size, angle, .. } = part {
            let a = angle.to_radians();
            let q = [p[0] - mid[0], p[1] - mid[1]];
            let own = [q[0] * a.cos() + q[1] * a.sin(), q[1] * a.cos() - q[0] * a.sin()];
            if own[0].abs() < size[0] / 2.0 && own[1].abs() < size[1] / 2.0 {
                return Some(Pick::Station(*id));
            }
        }
    }
    if d.key.is_some_and(|k| p[0] > k[0] && p[0] < k[2] && p[1] > k[1] && p[1] < k[3]) {
        return Some(Pick::Key);
    }
    let cell = [p[0] / m.cell, p[1] / m.cell];
    (0..m.areas.len()).rev().find(|i| m.areas.get(*i).is_some_and(|a| holds(a, cell))).map(Pick::Area)
}

fn holds(a: &Area, p: [f64; 2]) -> bool {
    let pairs = |closed: bool| {
        let n = a.points.len();
        (0..n).filter(move |i| closed || i + 1 < n).filter_map(move |i| Some((*a.points.get(i)?, *a.points.get((i + 1) % n)?)))
    };
    match a.kind {
        AreaKind::River => pairs(false).any(|(u, v)| metro::route::off(p, u, v) < a.width / 2.0),
        AreaKind::Park => {
            pairs(true)
                .filter(|(u, v)| (u[1] > p[1]) != (v[1] > p[1]) && p[0] < (v[0] - u[0]) * (p[1] - u[1]) / (v[1] - u[1]) + u[0])
                .count()
                % 2
                == 1
        }
    }
}

/// Puts a station on line `i` at `p` (cells), between the two stops it is between; on the other
/// lines that run there too.
fn insert_on(m: &mut Metro, d: &Drawing, i: usize, p: [f64; 2]) -> Option<u32> {
    let mm = p.map(|v| v * m.cell);
    let track = d.tracks.get(i)?;
    let (_, leg) = track
        .windows(2)
        .filter_map(|w| Some((metro::route::off(mm, w.first()?.0, w.get(1)?.0), w.first()?.1)))
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    let stops = &m.lines.get(i)?.stops;
    let (a, b) = (*stops.get(leg)?, *stops.get((leg + 1) % stops.len())?);
    let id = m.add_station("", p)?;
    for l in &mut m.lines {
        let n = l.stops.len();
        let at = (0..n).find(|k| {
            let next = if k + 1 < n {
                l.stops.get(k + 1)
            } else if l.ring {
                l.stops.first()
            } else {
                None
            };
            next.is_some_and(|q| l.stops.get(*k).is_some_and(|p| (*p, *q) == (a, b) || (*p, *q) == (b, a)))
        });
        if let Some(k) = at {
            l.stops.insert(k + 1, id);
        }
    }
    Some(id)
}

/// A place on the grid, half a cell fine.
fn grid(p: [f64; 2]) -> [f64; 2] {
    p.map(|v| (v * 2.0).round() / 2.0)
}

fn draw(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, rect: Rect) {
    let resp = ui.interact(rect, egui::Id::unique("metro_canvas"), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Metro Map")));
    let p = ui.painter_at(rect);
    let st = &mut app.ui.metro;
    let Some(d) = st.drawing() else {
        p.rect_filled(rect, 4.0, Color32::WHITE);
        return;
    };
    p.rect_filled(rect, 4.0, color(d.paper));
    p.rect_stroke(rect, 4.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    // The view: all of it, until moved.
    let empty = st.map().is_none_or(Metro::is_empty);
    let cell = st.map().map_or(12.0, |m| m.cell);
    let fit = || {
        let b = if empty { [-cell, -cell, cell * 18.0, cell * 10.0] } else { d.bounds };
        let (w, h) = ((b[2] - b[0]) as f32, (b[3] - b[1]) as f32);
        let z = ((rect.width() - 24.0) / w.max(1.0)).min((rect.height() - 24.0) / h.max(1.0)).clamp(0.05, 8.0);
        let mid = pos2((b[0] + b[2]) as f32 / 2.0, (b[1] + b[3]) as f32 / 2.0);
        (mid - rect.size() / 2.0 / z, z)
    };
    let (mut from, mut zoom) = st.view.unwrap_or_else(fit);
    // While something is held or half drawn the view stays, though the map grows.
    if st.drag.is_some() || st.line.is_some() || st.area.is_some() {
        st.view = Some((from, zoom));
    }
    if let Some(h) = resp.hover_pos() {
        let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let k = pinch * (wheel * 0.004).exp();
        if (k - 1.0).abs() > 1e-4 {
            let was = from + (h - rect.min) / zoom;
            zoom = (zoom * k).clamp(0.1, 60.0);
            from = was - (h - rect.min) / zoom;
            st.view = Some((from, zoom));
        }
    }
    let to = |q: [f64; 2]| rect.min + (pos2(q[0] as f32, q[1] as f32) - from) * zoom;
    let back = |q: Pos2| {
        let v = from + (q - rect.min) / zoom;
        [f64::from(v.x), f64::from(v.y)]
    };
    let step = cell as f32 * zoom;
    // The grid, faint.
    if step > 9.0 {
        let dot = color(if d.paper == Rgba::rgb(0xFF, 0xFF, 0xFF) { Rgba::rgb(0xD5, 0xDC, 0xE2) } else { Rgba::rgb(0x33, 0x42, 0x50) });
        let (a, b) = (back(rect.min), back(rect.max));
        for i in (a[0] / cell).ceil() as i64..=(b[0] / cell).floor() as i64 {
            for j in (a[1] / cell).ceil() as i64..=(b[1] / cell).floor() as i64 {
                p.circle_filled(to([i as f64 * cell, j as f64 * cell]), 0.9, dot);
            }
        }
    }
    parts(&p, &d, &to, zoom);
    marks(&p, st, &d, t, &to, zoom);
    // The pointer.
    let near = f64::from(9.0 / zoom);
    let Some(at) = resp.interact_pointer_pos().or(resp.hover_pos()) else { return };
    let mm = back(at);
    let spot = grid([mm[0] / cell, mm[1] / cell]);
    let hit = st.map().and_then(|m| under(m, &d, mm, near));
    let corner = match st.pick {
        Some(Pick::Area(i) | Pick::Corner(i, _)) => st
            .map()
            .and_then(|m| m.areas.get(i))
            .and_then(|a| a.points.iter().position(|c| to([c[0] * cell, c[1] * cell]).distance(at) < 8.0).map(|k| Pick::Corner(i, k))),
        _ => None,
    };
    if st.tool == Tool::Move {
        moving(st, ui, &resp, &d, (hit, corner), spot, cell, (from, zoom));
        return;
    }
    // Drawing: where it would go.
    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    let here = match (st.tool, hit) {
        (Tool::Line, Some(Pick::Station(id))) => st.map().and_then(|m| m.station(id)).map_or(spot, |s| s.at),
        _ => spot,
    };
    let ghost = |c: Color32, last: Option<[f64; 2]>| {
        let q = to(here.map(|v| v * cell));
        if let Some(l) = last {
            p.extend(egui::Shape::dashed_line(&[to(l.map(|v| v * cell)), q], Stroke::new(2.0, c), 6.0, 4.0));
        }
        p.circle_stroke(q, 6.0, Stroke::new(2.0, c));
    };
    if st.tool == Tool::Line {
        let line = st.line.and_then(|i| st.map().and_then(|m| m.lines.get(i)));
        let last =
            line.and_then(|l| if st.front { l.stops.first() } else { l.stops.last() }).and_then(|s| st.map()?.station(*s)).map(|s| s.at);
        ghost(line.map_or(t.accent, |l| color(l.color)), last);
    } else {
        ghost(t.accent, st.area.and_then(|i| st.map()?.areas.get(i)?.points.last().copied()));
    }
    // A dragged page still moves.
    if resp.dragged() && resp.drag_delta() != egui::Vec2::ZERO {
        st.view = Some((from - resp.drag_delta() / zoom, zoom));
    }
    if resp.double_clicked() || resp.secondary_clicked() {
        st.finish();
    } else if resp.clicked() {
        // The page stays where it is from the first station on.
        st.view = Some((from, zoom));
        if st.tool == Tool::Line {
            call_at(st, &d, hit, spot);
        } else {
            let kind = if st.tool == Tool::River { AreaKind::River } else { AreaKind::Park };
            let open = st.area;
            if let Some(m) = st.map_mut() {
                match open.filter(|i| *i < m.areas.len()) {
                    Some(i) => {
                        if let Some(a) = m.areas.get_mut(i).filter(|a| a.points.len() < 200) {
                            a.points.push(spot);
                        }
                    }
                    None if m.areas.len() < metro::MOST_AREAS => {
                        m.areas.push(Area { kind, name: String::new(), points: vec![spot], width: 0.8, color: None });
                        st.area = Some(m.areas.len() - 1);
                    }
                    None => {}
                }
            }
        }
    }
}

/// A click with the Line tool: the next station of the line, new or one there is.
fn call_at(st: &mut State, d: &Drawing, hit: Option<Pick>, spot: [f64; 2]) {
    let (now, front) = (st.line, st.front);
    let Some(m) = st.map_mut() else { return };
    let i = match now.filter(|i| *i < m.lines.len()) {
        Some(i) => i,
        None => {
            // From an end of a line, that line goes on.
            let end = match hit {
                Some(Pick::Station(id)) if m.lines_at(id).len() == 1 => m
                    .lines
                    .iter()
                    .position(|l| !l.ring && l.stops.len() > 1 && (l.stops.first() == Some(&id) || l.stops.last() == Some(&id)))
                    .map(|i| (i, id)),
                _ => None,
            };
            if let Some((i, id)) = end {
                let first = m.lines.get(i).is_some_and(|l| l.stops.first() == Some(&id));
                (st.line, st.front, st.pick) = (Some(i), first, Some(Pick::Line(i)));
                return;
            }
            let Some(i) = m.add_line("") else { return };
            i
        }
    };
    let id = match hit {
        Some(Pick::Station(id)) => Some(id),
        // On another line: they meet there.
        Some(Pick::Line(k)) if k != i => insert_on(m, d, k, spot),
        _ => m.add_station("", spot),
    };
    let Some(id) = id else { return };
    let Some(l) = m.lines.get_mut(i) else { return };
    let (end, other) =
        if front { (l.stops.first().copied(), l.stops.last().copied()) } else { (l.stops.last().copied(), l.stops.first().copied()) };
    if end == Some(id) {
        // Its end again: done.
        st.finish();
        return;
    }
    if other == Some(id) && l.stops.len() > 2 {
        l.ring = true;
        st.finish();
        return;
    }
    if front {
        l.stops.insert(0, id);
    } else {
        l.stops.push(id);
    }
    (st.line, st.pick, st.name_it) = (Some(i), Some(Pick::Station(id)), true);
}

/// The Move tool: picks, drags, and pans.
fn moving(
    st: &mut State,
    ui: &Ui,
    resp: &egui::Response,
    d: &Drawing,
    (hit, corner): (Option<Pick>, Option<Pick>),
    spot: [f64; 2],
    cell: f64,
    (from, zoom): (Pos2, f32),
) {
    let on = corner.or(hit);
    if resp.double_clicked() {
        if let Some(Pick::Line(i)) = hit
            && let Some(id) = st.map_mut().and_then(|m| insert_on(m, d, i, spot))
        {
            (st.pick, st.name_it) = (Some(Pick::Station(id)), true);
        } else if let Some(Pick::Station(_)) = hit {
            st.name_it = true;
        }
        return;
    }
    if resp.drag_started() {
        // (Where it was pressed, not where the pointer is once it counts as a drag.)
        st.drag = on.filter(|p| !matches!(p, Pick::Line(_)));
        if st.drag.is_some() {
            st.pick = st.drag;
            st.view = Some((from, zoom));
        }
    }
    let by = resp.drag_delta() / zoom / cell as f32;
    let by = [f64::from(by.x), f64::from(by.y)];
    match (resp.dragged(), st.drag) {
        (true, None) => {
            if resp.drag_delta() != egui::Vec2::ZERO {
                st.view = Some((from - resp.drag_delta() / zoom, zoom));
            }
        }
        (true, Some(Pick::Station(id))) => {
            if let Some(s) = st.map_mut().and_then(|m| m.station_mut(id)) {
                s.at = spot;
            }
        }
        (true, Some(Pick::Corner(i, k))) => {
            if let Some(c) = st.map_mut().and_then(|m| m.areas.get_mut(i)).and_then(|a| a.points.get_mut(k)) {
                *c = spot;
            }
        }
        (true, Some(Pick::Area(i))) => {
            if let Some(a) = st.map_mut().and_then(|m| m.areas.get_mut(i)) {
                a.points.iter_mut().for_each(|p| *p = [p[0] + by[0], p[1] + by[1]]);
            }
        }
        (true, Some(Pick::Key)) => {
            if let (Some(m), Some(k)) = (st.map_mut(), d.key) {
                m.key_at = Some([k[0] / cell + by[0], k[1] / cell + by[1]]);
            }
        }
        _ => {}
    }
    if resp.drag_stopped() {
        if let Some(Pick::Area(i)) = st.drag
            && let Some(a) = st.map_mut().and_then(|m| m.areas.get_mut(i))
        {
            a.points.iter_mut().for_each(|p| *p = grid(*p));
        }
        st.drag = None;
    }
    if resp.clicked() {
        st.pick = on;
    }
    if on.is_some() && !resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// Shows what is picked.
fn marks(p: &egui::Painter, st: &State, d: &Drawing, t: &Tokens, to: &dyn Fn([f64; 2]) -> Pos2, zoom: f32) {
    let Some(m) = st.map() else { return };
    let halo = Stroke::new(2.0, t.accent);
    // Bends are seen only here.
    for s in m.stations.iter().filter(|s| s.mark == Mark::Bend) {
        p.circle_stroke(to(s.at.map(|v| v * m.cell)), 3.0, Stroke::new(1.0, t.text_dim));
    }
    match st.pick {
        Some(Pick::Station(id)) => {
            for (_, at, r) in d.stations.iter().filter(|s| s.0 == id) {
                p.circle_stroke(to(*at), *r as f32 * zoom + 4.0, halo);
            }
        }
        Some(Pick::Line(i)) => {
            for (at, _) in d.tracks.get(i).into_iter().flat_map(|l| [l.first(), l.last()]).flatten() {
                p.circle_stroke(to(*at), 8.0, halo);
            }
        }
        Some(Pick::Area(i) | Pick::Corner(i, _)) => {
            for c in m.areas.get(i).into_iter().flat_map(|a| &a.points) {
                let r = Rect::from_center_size(to(c.map(|v| v * m.cell)), vec2(8.0, 8.0));
                p.rect(r, 1.0, Color32::WHITE, halo, egui::StrokeKind::Middle);
            }
        }
        Some(Pick::Key) => {
            if let Some([a, b, c, e]) = d.key {
                p.rect_stroke(Rect::from_min_max(to([a, b]), to([c, e])).expand(4.0), 2.0, halo, egui::StrokeKind::Middle);
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests;
