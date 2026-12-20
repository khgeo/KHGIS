//! The Document tab ([`crate::doctabs::Doc::Document`]): a report written as blocks (a title,
//! headings, paragraphs, bullet lists, tables, statistics, charts, map pictures and layout pages),
//! their data read from the project's layers and the Spreadsheet when the document is shown or
//! exported, so a document stays up to date with the data. It exports as PDF (drawn as the
//! Report pane draws its pages, so the preview is the PDF) and as Word (.docx, with real
//! headings, lists and tables to edit there). It is kept with the project.

use base64::Engine as _;
use egui::{Color32, Rect, RichText, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::report::{Block as RBlock, Doc as RDoc};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::RustGisApp;
use crate::dashboard::{self, Card, Stat};
use crate::theme::Tokens;

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Title,
    Heading,
    Text,
    Bullets,
    Table,
    Stats,
    Chart,
    Map,
    Layout,
    PageBreak,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Title,
        Kind::Heading,
        Kind::Text,
        Kind::Bullets,
        Kind::Table,
        Kind::Stats,
        Kind::Chart,
        Kind::Map,
        Kind::Layout,
        Kind::PageBreak,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Title => "Title",
            Kind::Heading => "Heading",
            Kind::Text => "Paragraph",
            Kind::Bullets => "Bullet List",
            Kind::Table => "Table",
            Kind::Stats => "Statistics",
            Kind::Chart => "Chart",
            Kind::Map => "Map Picture",
            Kind::Layout => "Layout Page",
            Kind::PageBreak => "Page Break",
        }
    }
}

/// A block of the document: its text, or where its data comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub kind: Kind,
    /// A title's, heading's or paragraph's text, a list's items (a line each), a picture's caption.
    #[serde(default)]
    pub text: String,
    /// A heading's level: 1 or 2.
    #[serde(default = "one")]
    pub level: u8,
    /// The layer a table, statistics or chart reads (a table: none for a Spreadsheet range).
    #[serde(default)]
    pub layer: String,
    /// A table's Spreadsheet range, as `Sheet1!A1:D10`.
    #[serde(default)]
    pub range: String,
    /// A chart's or statistics' field; a layer table's fields, by commas (none: the first eight).
    #[serde(default)]
    pub field: String,
    /// A chart's bars, named by this field.
    #[serde(default)]
    pub group: String,
    #[serde(default = "count")]
    pub stat: Stat,
    /// A layer table's rows, a chart's bars, at most.
    #[serde(default = "twenty")]
    pub rows: usize,
    /// A map picture (PNG, base64) and its size in pixels.
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub size: (u32, u32),
    /// A layout page's layout, by name.
    #[serde(default)]
    pub layout: String,
}

fn one() -> u8 {
    1
}
fn count() -> Stat {
    Stat::Count
}
fn twenty() -> usize {
    20
}

impl Block {
    pub fn new(kind: Kind) -> Block {
        Block {
            kind,
            text: String::new(),
            level: 1,
            layer: String::new(),
            range: String::new(),
            field: String::new(),
            group: String::new(),
            stat: Stat::Count,
            rows: 20,
            image: String::new(),
            size: (0, 0),
            layout: String::new(),
        }
    }
}

/// Page sizes, in millimetres, portrait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    A4,
    Letter,
}

impl Paper {
    fn size(self) -> (f64, f64) {
        match self {
            Paper::A4 => (210.0, 297.0),
            Paper::Letter => (215.9, 279.4),
        }
    }
}

/// The Document: its title, page, blocks and what the preview last drew.
pub struct State {
    pub title: String,
    pub paper: Paper,
    pub landscape: bool,
    pub blocks: Vec<Block>,
    preview: bool,
    /// The pages drawn, and what they were drawn from.
    pages: Vec<egui::TextureHandle>,
    drawn: String,
    drawn_at: f64,
    /// Map pictures as textures, by block and picture.
    thumbs: std::collections::HashMap<(usize, usize), egui::TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        State {
            title: String::new(),
            paper: Paper::A4,
            landscape: false,
            blocks: Vec::new(),
            preview: true,
            pages: Vec::new(),
            drawn: String::new(),
            drawn_at: 0.0,
            thumbs: Default::default(),
        }
    }
}

impl State {
    fn page_mm(&self) -> (f64, f64) {
        let (w, h) = self.paper.size();
        if self.landscape { (h, w) } else { (w, h) }
    }

    fn key(&self) -> String {
        serde_json::to_string(&(&self.title, self.paper, self.landscape, &self.blocks)).unwrap_or_default()
    }
}

/// Rows of a layer table at most.
const MAX_ROWS: usize = 500;

fn layer_names(app: &RustGisApp) -> Vec<String> {
    app.session.map().layers.iter().filter(|l| !l.dataset.fields.is_empty()).map(|l| l.name.clone()).collect()
}

fn field_names(app: &RustGisApp, layer: &str) -> Vec<String> {
    app.session
        .map()
        .layers
        .iter()
        .find(|l| l.name == layer)
        .map(|l| l.dataset.fields.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default()
}

/// A table's header and rows, from its layer or Spreadsheet range.
fn table_rows(app: &mut RustGisApp, b: &Block) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    if b.layer.is_empty() {
        let mut rows = app.ui.sheet.book.range_rows(&b.range)?;
        if rows.is_empty() {
            return Err(tl!("The range is empty.").to_string());
        }
        let head = rows.remove(0);
        return Ok((head, rows));
    }
    let l = app
        .session
        .map()
        .layers
        .iter()
        .find(|l| l.name == b.layer)
        .ok_or_else(|| crate::i18n::fmt("{name} is no longer in the map.", &[("name", &b.layer)]))?;
    let ds = &l.dataset;
    let wanted: Vec<&str> = b.field.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let cols: Vec<usize> = if wanted.is_empty() {
        (0..ds.fields.len().min(8)).collect()
    } else {
        wanted.iter().filter_map(|w| ds.fields.iter().position(|f| f.name == *w)).collect()
    };
    let head = cols.iter().filter_map(|i| ds.fields.get(*i)).map(|f| f.name.clone()).collect();
    let n = ds.features.len().min(b.rows.clamp(1, MAX_ROWS));
    let rows = (0..n).map(|r| cols.iter().map(|c| ds.features.value(r, *c).to_string()).collect()).collect();
    Ok((head, rows))
}

/// Statistics lines of a field: count, sum, average, minimum and maximum.
fn stats_lines(app: &mut RustGisApp, b: &Block) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for s in [Stat::Count, Stat::Sum, Stat::Mean, Stat::Min, Stat::Max] {
        if s != Stat::Count && b.field.is_empty() {
            continue;
        }
        let card = Card { field: b.field.clone(), stat: s, ..Card::new(dashboard::Kind::Number, &b.layer) };
        let n = dashboard::card_number(app, &card)?;
        out.push(format!("{}: {}", tl!(s.label()), dashboard::nice(n)));
    }
    Ok(out)
}

fn chart_card(b: &Block) -> Card {
    Card {
        field: b.field.clone(),
        group: b.group.clone(),
        stat: b.stat,
        top: b.rows.clamp(2, 50),
        ..Card::new(dashboard::Kind::Bar, &b.layer)
    }
}

fn chart_title(b: &Block) -> String {
    if !b.text.trim().is_empty() { b.text.clone() } else { chart_card(b).heading() }
}

/// The document as the report renderer draws it: its data read now; what can't be read said in
/// its place.
pub(crate) fn to_report(app: &mut RustGisApp) -> RDoc {
    let st = &app.ui.document;
    let (width, height) = st.page_mm();
    let title = st.title.clone();
    let blocks = st.blocks.clone();
    let mut out = Vec::new();
    let warn = |e: String| RBlock::Text(format!("⚠ {e}"));
    for b in &blocks {
        match b.kind {
            Kind::Title => out.push(RBlock::Title(b.text.clone())),
            Kind::Heading => out.push(RBlock::Heading { level: b.level.saturating_sub(1).min(1), text: b.text.clone() }),
            Kind::Text => out.push(RBlock::Text(b.text.clone())),
            Kind::Bullets => {
                let items: Vec<String> = b.text.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("•  {}", l.trim())).collect();
                out.push(RBlock::Text(items.join("\n")));
            }
            Kind::Table => match table_rows(app, b) {
                Ok((head, rows)) => {
                    out.push(RBlock::Columns(head));
                    out.extend(rows.into_iter().map(RBlock::Row));
                }
                Err(e) => out.push(warn(e)),
            },
            Kind::Stats => match stats_lines(app, b) {
                Ok(lines) => out.push(RBlock::Stats(lines)),
                Err(e) => out.push(warn(e)),
            },
            Kind::Chart => match dashboard::card_bars(app, &chart_card(b)) {
                Ok(bars) => out.push(RBlock::Chart { title: chart_title(b), bars }),
                Err(e) => out.push(warn(e)),
            },
            Kind::Map => {
                if b.image.is_empty() {
                    out.push(warn(tl!("No map picture yet: Capture the Map.").to_string()));
                } else {
                    out.push(RBlock::Picture { image: b.image.clone(), width: b.size.0, height: b.size.1 });
                    if !b.text.trim().is_empty() {
                        out.push(RBlock::Text(b.text.clone()));
                    }
                }
            }
            Kind::Layout => match app.session.project.layouts.iter().position(|l| l.name == b.layout) {
                Some(i) => out.push(RBlock::Layout(i)),
                None => out.push(warn(tl!("Pick a layout.").to_string())),
            },
            Kind::PageBreak => out.push(RBlock::PageBreak),
        }
    }
    RDoc { title, width, height, blocks: out }
}

/// The active map's view as a picture for a Map block.
fn capture(app: &mut RustGisApp, i: usize) {
    match rustgis_engine::cmd::share::map_png_fitted(&mut app.session, 120.0) {
        Ok(png) => {
            let size = image::load_from_memory(&png).map(|im| (im.width(), im.height())).unwrap_or((800, 600));
            if let Some(b) = app.ui.document.blocks.get_mut(i) {
                b.image = base64::engine::general_purpose::STANDARD.encode(&png);
                b.size = size;
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The Document, filling `ui`: its blocks to edit, and beside them the pages as they print.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.canvas).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| toolbar(app, ui));
        let avail = ui.available_rect_before_wrap();
        let side = if app.ui.document.preview { (avail.width() * 0.38).clamp(220.0, 520.0) } else { 0.0 };
        let left = Rect::from_min_max(avail.min, pos2(avail.max.x - side, avail.max.y));
        let mut edit = ui.new_child(egui::UiBuilder::new().max_rect(left));
        egui::ScrollArea::vertical().id_salt("document_blocks").auto_shrink([false, false]).show(&mut edit, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
                ui.set_max_width(820.0f32.min(ui.available_width()));
                blocks(app, ui, &t);
            });
        });
        if side > 0.0 {
            let r = Rect::from_min_max(pos2(left.max.x, avail.min.y), avail.max);
            let mut p = ui.new_child(egui::UiBuilder::new().max_rect(r));
            egui::Frame::NONE.fill(t.ribbon).stroke(Stroke::new(1.0, t.border)).show(&mut p, |ui| {
                ui.set_min_size(ui.available_size());
                preview(app, ui);
            });
        }
        ui.allocate_rect(avail, egui::Sense::hover());
    });
}

fn toolbar(app: &mut RustGisApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let st = &mut app.ui.document;
        ui.add(egui::TextEdit::singleline(&mut st.title).hint_text(tl!("Document name")).desired_width(180.0));
        egui::ComboBox::from_id_salt("doc_paper").selected_text(if st.paper == Paper::A4 { "A4" } else { "Letter" }).width(70.0).show_ui(
            ui,
            |ui| {
                ui.selectable_value(&mut st.paper, Paper::A4, "A4");
                ui.selectable_value(&mut st.paper, Paper::Letter, "Letter");
            },
        );
        ui.checkbox(&mut st.landscape, tl!("Landscape"));
        ui.separator();
        ui.menu_button(tl!("Add ▾"), |ui| {
            for k in Kind::ALL {
                if ui.button(tl!(k.label())).clicked() {
                    add(app, k, None);
                    ui.close();
                }
            }
        });
        if ui.button(tl!("Outline")).on_hover_text(tl!("A title, headings, a table, a chart and a map of the active layer")).clicked() {
            outline(app);
        }
        ui.separator();
        if ui.button(tl!("Export PDF")).clicked() {
            export_pdf(app);
        }
        if ui.button(tl!("Export Word")).on_hover_text(tl!("A .docx with headings, lists and tables to edit in Word")).clicked() {
            export_docx(app);
        }
        let st = &mut app.ui.document;
        ui.toggle_value(&mut st.preview, tl!("Preview"));
    });
}

/// Adds a block of `kind` (after block `after`, else at the end), its layer the active one.
fn add(app: &mut RustGisApp, kind: Kind, after: Option<usize>) {
    let mut b = Block::new(kind);
    let active = app.session.active_layer.and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
    if matches!(kind, Kind::Table | Kind::Stats | Kind::Chart) {
        b.layer = active.clone().or_else(|| layer_names(app).first().cloned()).unwrap_or_default();
    }
    if kind == Kind::Layout {
        b.layout = app.session.project.layouts.first().map(|l| l.name.clone()).unwrap_or_default();
    }
    let blocks = &mut app.ui.document.blocks;
    let at = after.map_or(blocks.len(), |i| (i + 1).min(blocks.len()));
    blocks.insert(at, b);
    if kind == Kind::Map {
        capture(app, at);
    }
}

/// A first draft for the active layer: its name as the title, an introduction to write, its
/// statistics, a chart, a table and a map picture.
fn outline(app: &mut RustGisApp) {
    let Some(l) = app.session.active_layer.and_then(|id| app.session.map().layer(id)) else {
        return app.session.notify(tl!("Select a layer in the Layers pane first.").to_string(), true);
    };
    let name = l.name.clone();
    let num = l
        .dataset
        .fields
        .iter()
        .find(|f| f.ty.is_numeric() && !f.name.eq_ignore_ascii_case("id") && !f.name.eq_ignore_ascii_case("fid"))
        .map(|f| f.name.clone());
    let text = l.dataset.fields.iter().find(|f| !f.ty.is_numeric()).map(|f| f.name.clone());
    let st = &mut app.ui.document;
    if st.title.trim().is_empty() {
        st.title = name.clone();
    }
    let mut v = vec![
        Block { text: name.clone(), ..Block::new(Kind::Title) },
        Block { text: tl!("Introduction").to_string(), ..Block::new(Kind::Heading) },
        Block { text: tl!("Write the purpose of this report here.").to_string(), ..Block::new(Kind::Text) },
        Block { text: tl!("Summary").to_string(), ..Block::new(Kind::Heading) },
        Block { layer: name.clone(), field: num.clone().unwrap_or_default(), ..Block::new(Kind::Stats) },
    ];
    if let Some(g) = &text {
        v.push(Block {
            layer: name.clone(),
            group: g.clone(),
            field: num.clone().unwrap_or_default(),
            stat: if num.is_some() { Stat::Sum } else { Stat::Count },
            rows: 12,
            ..Block::new(Kind::Chart)
        });
    }
    v.push(Block { text: tl!("Map").to_string(), ..Block::new(Kind::Heading) });
    let map_at = st.blocks.len() + v.len();
    v.push(Block { text: name.clone(), ..Block::new(Kind::Map) });
    v.push(Block { text: tl!("Data").to_string(), ..Block::new(Kind::Heading) });
    v.push(Block { layer: name, rows: 20, ..Block::new(Kind::Table) });
    st.blocks.extend(v);
    capture(app, map_at);
}

fn blocks(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    if app.ui.document.blocks.is_empty() {
        ui.add_space(24.0);
        ui.label(RichText::new(tl!("An empty document.")).size(15.0).color(t.text_dim));
        ui.label(RichText::new(tl!("Add blocks, or Outline for the active layer.")).color(t.text_dim));
        return;
    }
    let mut act: Option<(usize, i8)> = None;
    let n = app.ui.document.blocks.len();
    for i in 0..n {
        let Some(mut b) = app.ui.document.blocks.get(i).cloned() else { continue };
        egui::Frame::NONE
            .fill(t.pane)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tl!(b.kind.label())).size(11.0).color(t.text_dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                        if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                            act = Some((i, 9));
                        }
                        if ui.small_button("▼").on_hover_text(tl!("Move Down")).clicked() {
                            act = Some((i, 1));
                        }
                        if ui.small_button("▲").on_hover_text(tl!("Move Up")).clicked() {
                            act = Some((i, -1));
                        }
                        ui.menu_button("＋", |ui| {
                            for k in Kind::ALL {
                                if ui.button(tl!(k.label())).clicked() {
                                    act = Some((i, 20 + Kind::ALL.iter().position(|x| *x == k).unwrap_or(0) as i8));
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(tl!("Add a block below"));
                    });
                });
                block_editor(app, ui, t, i, &mut b);
            });
        if app.ui.document.blocks.get(i) != Some(&b)
            && let Some(slot) = app.ui.document.blocks.get_mut(i)
        {
            *slot = b;
        }
        ui.add_space(6.0);
    }
    if let Some((i, a)) = act {
        let blocks = &mut app.ui.document.blocks;
        match a {
            -1 if i > 0 => blocks.swap(i, i - 1),
            1 if i + 1 < blocks.len() => blocks.swap(i, i + 1),
            9 if i < blocks.len() => {
                blocks.remove(i);
            }
            k if k >= 20 => {
                if let Some(kind) = Kind::ALL.get((k - 20) as usize) {
                    add(app, *kind, Some(i));
                }
            }
            _ => {}
        }
    }
}

fn layer_combo(ui: &mut Ui, id: &str, value: &mut String, layers: &[String], sheet: bool) {
    let shown = if value.is_empty() && sheet { tl!("Spreadsheet range").to_string() } else { value.clone() };
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(170.0).show_ui(ui, |ui| {
        if sheet {
            ui.selectable_value(value, String::new(), tl!("Spreadsheet range"));
        }
        for l in layers {
            ui.selectable_value(value, l.clone(), l.as_str());
        }
    });
}

fn field_combo(ui: &mut Ui, id: &str, value: &mut String, fields: &[String], none: Option<&str>) {
    let shown = if value.is_empty() { none.unwrap_or("").to_string() } else { value.clone() };
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(150.0).show_ui(ui, |ui| {
        if let Some(n) = none {
            ui.selectable_value(value, String::new(), n);
        }
        for f in fields {
            ui.selectable_value(value, f.clone(), f.as_str());
        }
    });
}

fn block_editor(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, i: usize, b: &mut Block) {
    let id = |k: &str| format!("doc_{k}_{i}");
    match b.kind {
        Kind::Title => {
            ui.add(
                egui::TextEdit::singleline(&mut b.text)
                    .hint_text(tl!("Title"))
                    .font(egui::FontId::proportional(22.0))
                    .desired_width(f32::INFINITY),
            );
        }
        Kind::Heading => {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut b.level, 1, "H1");
                ui.selectable_value(&mut b.level, 2, "H2");
                let size = if b.level <= 1 { 17.0 } else { 14.5 };
                ui.add(
                    egui::TextEdit::singleline(&mut b.text)
                        .hint_text(tl!("Heading"))
                        .font(egui::FontId::proportional(size))
                        .desired_width(f32::INFINITY),
                );
            });
        }
        Kind::Text => {
            ui.add(egui::TextEdit::multiline(&mut b.text).hint_text(tl!("Write here")).desired_rows(3).desired_width(f32::INFINITY));
        }
        Kind::Bullets => {
            ui.add(egui::TextEdit::multiline(&mut b.text).hint_text(tl!("One item a line")).desired_rows(3).desired_width(f32::INFINITY));
        }
        Kind::Table => {
            let layers = layer_names(app);
            ui.horizontal_wrapped(|ui| {
                layer_combo(ui, &id("layer"), &mut b.layer, &layers, true);
                if b.layer.is_empty() {
                    ui.add(egui::TextEdit::singleline(&mut b.range).hint_text("Sheet1!A1:D10").desired_width(130.0));
                } else {
                    ui.label(tl!("Fields"));
                    ui.add(egui::TextEdit::singleline(&mut b.field).hint_text(tl!("the first eight")).desired_width(160.0))
                        .on_hover_text(tl!("Field names, separated by commas"));
                    ui.label(tl!("Rows"));
                    ui.add(egui::DragValue::new(&mut b.rows).range(1..=MAX_ROWS));
                }
            });
            match table_rows(app, b) {
                Ok((head, rows)) => mini_table(ui, t, &head, &rows),
                Err(e) => {
                    ui.label(RichText::new(e).color(t.text_dim));
                }
            }
        }
        Kind::Stats => {
            let layers = layer_names(app);
            let fields = field_names(app, &b.layer);
            ui.horizontal_wrapped(|ui| {
                layer_combo(ui, &id("layer"), &mut b.layer, &layers, false);
                ui.label(tl!("Field"));
                field_combo(ui, &id("field"), &mut b.field, &fields, Some(tl!("(count only)")));
            });
            match stats_lines(app, b) {
                Ok(lines) => {
                    ui.label(RichText::new(lines.join("    ")).color(t.text));
                }
                Err(e) => {
                    ui.label(RichText::new(e).color(t.text_dim));
                }
            }
        }
        Kind::Chart => {
            let layers = layer_names(app);
            let fields = field_names(app, &b.layer);
            ui.horizontal_wrapped(|ui| {
                layer_combo(ui, &id("layer"), &mut b.layer, &layers, false);
                ui.label(tl!("By"));
                field_combo(ui, &id("group"), &mut b.group, &fields, Some(tl!("(classes of the field)")));
                egui::ComboBox::from_id_salt(id("stat")).selected_text(tl!(b.stat.label())).width(90.0).show_ui(ui, |ui| {
                    for s in Stat::ALL {
                        ui.selectable_value(&mut b.stat, s, tl!(s.label()));
                    }
                });
                ui.label(tl!("of"));
                field_combo(ui, &id("field"), &mut b.field, &fields, Some("–"));
                ui.label(tl!("Bars"));
                ui.add(egui::DragValue::new(&mut b.rows).range(2..=50));
            });
            let hint = chart_title(b);
            ui.add(egui::TextEdit::singleline(&mut b.text).hint_text(hint).desired_width(f32::INFINITY));
            match dashboard::card_bars(app, &chart_card(b)) {
                Ok(bars) => mini_bars(ui, t, &bars),
                Err(e) => {
                    ui.label(RichText::new(e).color(t.text_dim));
                }
            }
        }
        Kind::Map => {
            ui.horizontal(|ui| {
                if ui.button(tl!("Capture the Map")).on_hover_text(tl!("The map as it is in view now")).clicked() {
                    capture(app, i);
                    if let Some(nb) = app.ui.document.blocks.get(i) {
                        b.image = nb.image.clone();
                        b.size = nb.size;
                    }
                }
                ui.add(egui::TextEdit::singleline(&mut b.text).hint_text(tl!("Caption")).desired_width(f32::INFINITY));
            });
            if !b.image.is_empty() {
                let w = ui.available_width().min(420.0);
                let h = w * b.size.1.max(1) as f32 / b.size.0.max(1) as f32;
                let key = (i, b.image.len());
                if !app.ui.document.thumbs.contains_key(&key)
                    && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&b.image)
                    && let Ok(im) = image::load_from_memory(&bytes)
                {
                    let im = im.thumbnail(640, 640).to_rgba8();
                    let img = egui::ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw());
                    let tex = ui.ctx().load_texture(format!("doc_map_{i}"), img, egui::TextureOptions::LINEAR);
                    app.ui.document.thumbs.insert(key, tex);
                }
                if let Some(tex) = app.ui.document.thumbs.get(&key) {
                    ui.add(egui::Image::new((tex.id(), vec2(w, h))));
                }
            }
        }
        Kind::Layout => {
            let names: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).collect();
            ui.horizontal(|ui| {
                ui.label(tl!("Layout"));
                field_combo(ui, &id("layout"), &mut b.layout, &names, None);
                if names.is_empty() {
                    ui.label(RichText::new(tl!("The project has no layouts.")).color(t.text_dim));
                }
            });
        }
        Kind::PageBreak => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), egui::Sense::hover());
            ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, t.text_dim));
        }
    }
}

fn mini_table(ui: &mut Ui, t: &Tokens, head: &[String], rows: &[Vec<String>]) {
    egui::ScrollArea::horizontal().id_salt(ui.next_auto_id()).show(ui, |ui| {
        egui::Grid::new(ui.next_auto_id()).striped(true).spacing(vec2(12.0, 2.0)).show(ui, |ui| {
            for h in head {
                ui.label(RichText::new(h).strong().size(12.0));
            }
            ui.end_row();
            for r in rows.iter().take(5) {
                for c in r {
                    ui.label(RichText::new(c).size(12.0));
                }
                ui.end_row();
            }
        });
    });
    if rows.len() > 5 {
        ui.label(
            RichText::new(crate::i18n::fmt("and {n} more rows", &[("n", &(rows.len() - 5).to_string())])).size(11.0).color(t.text_dim),
        );
    }
}

fn mini_bars(ui: &mut Ui, t: &Tokens, bars: &[(String, f64)]) {
    let max = bars.iter().map(|b| b.1).fold(0.0f64, f64::max).max(f64::MIN_POSITIVE);
    let w = ui.available_width().min(520.0);
    for (name, v) in bars.iter().take(8) {
        let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), egui::Sense::hover());
        let label_w = 120.0;
        ui.painter().with_clip_rect(Rect::from_min_size(r.min, vec2(label_w - 6.0, r.height()))).text(
            pos2(r.min.x, r.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(11.0),
            t.text_dim,
        );
        let bw = ((v / max).max(0.0) as f32) * (w - label_w - 70.0);
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(r.min.x + label_w, r.min.y + 3.0), vec2(bw.max(1.0), 10.0)),
            2.0,
            Color32::from_rgb(59, 130, 196),
        );
        ui.painter().text(
            pos2(r.min.x + label_w + bw + 4.0, r.center().y),
            egui::Align2::LEFT_CENTER,
            dashboard::nice(*v),
            egui::FontId::proportional(11.0),
            t.text,
        );
    }
}

/// Most pages the preview draws.
const PREVIEW_PAGES: usize = 30;

/// The pages as they print, drawn again a moment after the document changes.
fn preview(app: &mut RustGisApp, ui: &mut Ui) {
    let now = ui.input(|i| i.time);
    let key = app.ui.document.key();
    let data_changed = now - app.ui.document.drawn_at > 3.0;
    if (key != app.ui.document.drawn || data_changed) && now - app.ui.document.drawn_at > 0.4 {
        let doc = to_report(app);
        let pages = rustgis_engine::render::report::paginate(&doc);
        let mut tex = Vec::new();
        for n in 0..pages.len().min(PREVIEW_PAGES) {
            let p = &mut app.session.project;
            if let Ok((pm, _, _)) = rustgis_engine::render::report::draw_page(&doc, &pages, n, 48.0, &p.layouts, &mut p.maps) {
                let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                tex.push(ui.ctx().load_texture(format!("document_page_{n}"), img, egui::TextureOptions::LINEAR));
            }
        }
        let st = &mut app.ui.document;
        st.pages = tex;
        st.drawn = key;
        st.drawn_at = now;
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    let pages = app.ui.document.pages.clone();
    egui::ScrollArea::vertical().id_salt("document_preview").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(10.0);
        let w = (ui.available_width() - 24.0).max(60.0);
        for (n, tex) in pages.iter().enumerate() {
            let s = tex.size_vec2();
            let h = w * s.y / s.x.max(1.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let r = ui.add(egui::Image::new((tex.id(), vec2(w, h)))).rect;
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(170)), egui::StrokeKind::Outside);
            });
            ui.label(RichText::new(crate::i18n::fmt("Page {n}", &[("n", &(n + 1).to_string())])).size(10.5).color(Color32::GRAY));
            ui.add_space(8.0);
        }
    });
}

fn file_name(app: &RustGisApp, ext: &str) -> String {
    let t = app.ui.document.title.trim();
    let base = if t.is_empty() { "Document" } else { t };
    format!("{}.{ext}", base.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], " "))
}

fn save(app: &mut RustGisApp, name: &str, ext: &str, label: &str, bytes: Vec<u8>) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (ext, label);
        app.download_bytes(name, bytes);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = crate::dialogs::pick_save(name, &[ext], label) {
        match rustgis_engine::data::io::write_atomic(std::path::Path::new(&path), &bytes) {
            Ok(()) => app.session.notify(crate::i18n::fmt("Saved {name}", &[("name", &path)]), false),
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// The PDF of the document, its pages as the preview draws them.
pub(crate) fn pdf_bytes(app: &mut RustGisApp) -> Result<Vec<u8>, String> {
    let doc = to_report(app);
    let pages = rustgis_engine::render::report::paginate(&doc);
    let mut out = Vec::with_capacity(pages.len());
    for n in 0..pages.len() {
        let p = &mut app.session.project;
        let (page, _) = rustgis_engine::render::report::pdf_page(&doc, &pages, n, 150.0, &p.layouts, &mut p.maps)?;
        out.push(page);
    }
    Ok(rustgis_engine::render::pdf::write(&out, &doc.title))
}

fn export_pdf(app: &mut RustGisApp) {
    match pdf_bytes(app) {
        Ok(bytes) => {
            let name = file_name(app, "pdf");
            save(app, &name, "pdf", "PDF", bytes);
        }
        Err(e) => app.session.notify(e, true),
    }
}

fn export_docx(app: &mut RustGisApp) {
    match crate::docx::document(app) {
        Ok(bytes) => {
            let name = file_name(app, "docx");
            save(app, &name, "docx", "Word", bytes);
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// What a Word document needs of a block that isn't text: its table, its lines, or its picture
/// (a chart or layout page drawn as the PDF draws it), worked out now.
pub(crate) enum Part {
    Table(Vec<String>, Vec<Vec<String>>),
    Lines(Vec<String>),
    /// PNG bytes and the picture's width and height in millimetres.
    Picture(Vec<u8>, f64, f64),
    Missing(String),
}

/// Block `b`'s part for a Word document.
pub(crate) fn part(app: &mut RustGisApp, b: &Block, content_w: f64) -> Option<Part> {
    Some(match b.kind {
        Kind::Table => match table_rows(app, b) {
            Ok((h, r)) => Part::Table(h, r),
            Err(e) => Part::Missing(e),
        },
        Kind::Stats => match stats_lines(app, b) {
            Ok(l) => Part::Lines(l),
            Err(e) => Part::Missing(e),
        },
        Kind::Chart => match dashboard::card_bars(app, &chart_card(b)) {
            Ok(bars) => match block_picture(app, RBlock::Chart { title: chart_title(b), bars }) {
                Ok((png, w, h)) => Part::Picture(png, w, h),
                Err(e) => Part::Missing(e),
            },
            Err(e) => Part::Missing(e),
        },
        Kind::Map => {
            if b.image.is_empty() {
                Part::Missing(tl!("No map picture yet: Capture the Map.").to_string())
            } else {
                let png = base64::engine::general_purpose::STANDARD.decode(&b.image).map_err(|e| e.to_string()).ok()?;
                let w = content_w;
                Part::Picture(png, w, w * f64::from(b.size.1.max(1)) / f64::from(b.size.0.max(1)))
            }
        }
        Kind::Layout => match app.session.project.layouts.iter().position(|l| l.name == b.layout) {
            Some(li) => match block_picture(app, RBlock::Layout(li)) {
                Ok((png, w, h)) => {
                    // As wide as the text, keeping its shape.
                    Part::Picture(png, content_w, content_w * h / w.max(1.0))
                }
                Err(e) => Part::Missing(e),
            },
            None => Part::Missing(tl!("Pick a layout.").to_string()),
        },
        _ => return None,
    })
}

/// Margin of the report pages, as the report renderer draws them, in millimetres.
const PAGE_MARGIN: f64 = 15.0;

/// A chart or layout page drawn by the report renderer, as PNG with its size in millimetres: a
/// chart cut out of the page it is drawn on.
fn block_picture(app: &mut RustGisApp, block: RBlock) -> Result<(Vec<u8>, f64, f64), String> {
    let (w, h) = app.ui.document.page_mm();
    let layout = matches!(block, RBlock::Layout(_));
    let doc = RDoc { title: String::new(), width: w, height: h, blocks: vec![block] };
    let pages = rustgis_engine::render::report::paginate(&doc);
    let dpi = 150.0;
    let p = &mut app.session.project;
    let (pm, wmm, hmm) = rustgis_engine::render::report::draw_page(&doc, &pages, 0, dpi, &p.layouts, &mut p.maps)?;
    let png = pm.encode_png().map_err(|e| e.to_string())?;
    if layout {
        return Ok((png, wmm, hmm));
    }
    let Some(rustgis_engine::render::report::Page::Flow(placed)) = pages.first() else { return Err("no chart drawn".into()) };
    let Some(it) = placed.first() else { return Err("no chart drawn".into()) };
    let im = image::load_from_memory(&png).map_err(|e| e.to_string())?;
    let k = f64::from(pm.width()) / wmm;
    let (x, y) = ((PAGE_MARGIN * k).max(0.0) as u32, (it.y * k).max(0.0) as u32);
    let cw = (((wmm - 2.0 * PAGE_MARGIN) * k) as u32).min(im.width().saturating_sub(x));
    let ch = ((it.h * k) as u32).min(im.height().saturating_sub(y));
    let cut = im.crop_imm(x, y, cw.max(1), ch.max(1));
    let mut out = std::io::Cursor::new(Vec::new());
    cut.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok((out.into_inner(), wmm - 2.0 * PAGE_MARGIN, it.h))
}

impl State {
    /// The page size in millimetres (portrait or landscape).
    pub(crate) fn page(&self) -> (f64, f64) {
        self.page_mm()
    }
}

/// The project's setting key for the Document.
const KEY: &str = "document";

/// Keeps the Document with the project (when saved); an empty one isn't kept.
pub fn keep_in_project(app: &mut RustGisApp) {
    let st = &app.ui.document;
    let settings = &mut app.session.project.tool_settings;
    if st.blocks.is_empty() && st.title.trim().is_empty() {
        settings.remove(KEY);
        return;
    }
    let v = json!({"title": st.title, "paper": st.paper, "landscape": st.landscape, "blocks": st.blocks});
    if settings.get(KEY) != Some(&v) {
        settings.insert(KEY.to_string(), v);
    }
}

/// The Document the project now open kept (an empty one if none).
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let blocks = serde_json::from_value::<Vec<Block>>(v["blocks"].clone()).unwrap_or_default();
    let paper = serde_json::from_value::<Paper>(v["paper"].clone()).unwrap_or(Paper::A4);
    app.ui.document = State {
        title: v["title"].as_str().unwrap_or_default().to_string(),
        paper,
        landscape: v["landscape"].as_bool().unwrap_or(false),
        blocks,
        ..State::default()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_exports_as_pdf_and_word() {
        let mut app = RustGisApp::with_sample();
        let id = app.session.map().layers.iter().find(|l| !l.dataset.fields.is_empty() && !l.dataset.features.is_empty()).map(|l| l.id);
        app.session.active_layer = id;
        outline(&mut app);
        app.ui.document.blocks.push(Block { text: "a\nb".into(), ..Block::new(Kind::Bullets) });
        app.ui.document.blocks.push(Block::new(Kind::PageBreak));
        app.ui.sheet.book.set(vec![((0, 0), "Name".into()), ((1, 0), "Area".into()), ((0, 1), "Kandal".into()), ((1, 1), "3568".into())]);
        app.ui.document.blocks.push(Block { range: "Sheet1!A1:B2".into(), ..Block::new(Kind::Table) });
        let doc = to_report(&mut app);
        assert!(matches!(doc.blocks.first(), Some(RBlock::Title(_))));
        assert!(doc.blocks.iter().any(|b| matches!(b, RBlock::Chart { .. } | RBlock::Stats(_))));
        assert!(doc.blocks.iter().any(|b| matches!(b, RBlock::Row(r) if r.first().is_some_and(|c| c == "Kandal"))));
        assert!(!doc.blocks.iter().any(|b| matches!(b, RBlock::Text(t) if t.starts_with('⚠') && !t.contains("map"))), "{:?}", doc.blocks);
        let pdf = pdf_bytes(&mut app).unwrap_or_default();
        assert!(pdf.starts_with(b"%PDF"));
        let docx = crate::docx::document(&mut app).unwrap_or_default();
        assert!(docx.starts_with(b"PK"));
        keep_in_project(&mut app);
        let blocks = app.ui.document.blocks.clone();
        app.ui.document = State::default();
        follow_project(&mut app);
        assert_eq!(app.ui.document.blocks, blocks);
    }
}
