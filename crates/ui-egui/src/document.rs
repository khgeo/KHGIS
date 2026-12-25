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
    Summary,
    Numbered,
    /// A paper's parts.
    Authors,
    Abstract,
    Keywords,
    Equation,
    References,
}

impl Kind {
    /// The parts of a research paper.
    pub const PAPER: [Kind; 5] = [Kind::Authors, Kind::Abstract, Kind::Keywords, Kind::Equation, Kind::References];

    pub const ALL: [Kind; 12] = [
        Kind::Title,
        Kind::Heading,
        Kind::Text,
        Kind::Bullets,
        Kind::Numbered,
        Kind::Summary,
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
            Kind::Summary => "Summary Text",
            Kind::Numbered => "Numbered List",
            Kind::Authors => "Authors",
            Kind::Abstract => "Abstract",
            Kind::Keywords => "Keywords",
            Kind::Equation => "Equation",
            Kind::References => "References",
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
    /// Only the features this expression is true of (a table, statistics, a chart, a summary).
    #[serde(default)]
    pub filter: String,
    /// A text block's own font, size, weight, colour and alignment (none: its style's).
    #[serde(default, skip_serializing_if = "Look::is_plain")]
    pub look: Look,
    /// A Map Picture's map, by name (none: the map shown), and whether its legend is drawn
    /// beside it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub map: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legend: bool,
    /// The legend's columns (0: as many as fill the map's height, or its width when below), its
    /// place under the map rather than beside it, and its text size in points (0: 9).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub legend_columns: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legend_below: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub legend_text: f32,
    /// What cross references call it by (none: none yet), and a figure's width in millimetres (0:
    /// as wide as the text), in a paper.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
    #[serde(default, skip_serializing_if = "no_width")]
    pub wide: f64,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// How a text block's letters look, over its style: a font (an installed family by name, or
/// `Monospace`; none: the interface's), a size in points (0: the style's), bold, italic, a colour
/// and an alignment (0 its style's: left, or justified in a paper; 1 centred, 2 right, 3 justified,
/// 4 left).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "is_left")]
    pub align: u8,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
fn is_left(v: &u8) -> bool {
    *v == 0
}

impl Look {
    /// How a block of `kind` is set: 0 left, 1 centred, 2 right, 3 justified.
    pub(crate) fn set(&self, kind: Kind, paper: bool) -> u8 {
        match self.align {
            0 if paper && matches!(kind, Kind::Title | Kind::Authors) => 1,
            0 if paper && matches!(kind, Kind::Text | Kind::Abstract | Kind::Bullets | Kind::Numbered) => 3,
            a @ 1..=3 => a,
            _ => 0,
        }
    }

    pub fn is_plain(&self) -> bool {
        *self == Look::default()
    }
}

/// The egui family of a block's font: an installed family by name (loaded when first asked for),
/// or monospace; none for the interface's.
fn font_family(ctx: &egui::Context, name: &str, bold: bool, italic: bool) -> Option<egui::FontFamily> {
    if name.is_empty() {
        return None;
    }
    if name == MONOSPACE {
        return Some(egui::FontFamily::Monospace);
    }
    let fams = rustgis_engine::render::families::installed_now()?;
    let i = fams.iter().position(|f| f.name.eq_ignore_ascii_case(name))?;
    crate::labelfonts::family(ctx, u16::try_from(i).ok(), bold, italic).map(|(f, _)| f)
}

/// Whether the interface face has a heavier face of its own (a computer's system font does; the
/// browser's built-in one doesn't).
fn has_semibold() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| {
        let f = rustgis_engine::render::fonts::ui_fonts();
        f.semibold != f.regular
    })
}

/// The font name of the monospace face.
const MONOSPACE: &str = "Monospace";

/// A text style's size in points as printed, when its look gives none.
fn style_pt(b: &Block) -> f32 {
    match b.kind {
        Kind::Title => 20.0,
        Kind::Heading if b.level <= 1 => 14.0,
        Kind::Heading => 12.0,
        _ => 10.0,
    }
}

fn no_width(w: &f64) -> bool {
    *w <= 0.0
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
            filter: String::new(),
            look: Look::default(),
            map: String::new(),
            legend: false,
            legend_columns: 0,
            legend_below: false,
            legend_text: 0.0,
            tag: String::new(),
            wide: 0.0,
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
    /// Set as a research paper, and its references.
    pub paper_look: crate::paper::Paper,
    pub(crate) panel: crate::paper::Panel,
    /// Where the cursor was last: the block, its list item, and the letter.
    pub(crate) cursor: (usize, usize, usize),
    /// Equations drawn, by what is typed.
    equations: std::collections::HashMap<String, Result<egui::TextureHandle, String>>,
    preview: bool,
    /// The pages drawn, and what they were drawn from.
    pages: Vec<egui::TextureHandle>,
    drawn: String,
    drawn_at: f64,
    /// Map pictures as textures, by block and picture.
    thumbs: std::collections::HashMap<(usize, usize), egui::TextureHandle>,
    pub atlas: Atlas,
    /// The feature an automatic report is making a section of.
    current: Option<usize>,
    /// The layer the empty document offers to start a report of.
    start_layer: Option<String>,
    /// The block the cursor is in (the Style box changes it), the data block whose settings
    /// are open, and a text box to put the cursor in.
    focused: Option<usize>,
    selected: Option<usize>,
    focus_req: Option<(usize, usize)>,
    scroll_to: Option<usize>,
    /// The page's zoom (none: fitted to the width), and the zoom it was drawn at.
    zoom: Option<f32>,
    shown_zoom: f32,
    run: Option<Run>,
    /// The document's own Undo and Redo: earlier states (a burst of typing is one), later ones,
    /// the state last seen, and when it was looked at and last changed.
    history: Vec<String>,
    future: Vec<String>,
    last: String,
    checked_at: f64,
    changed_at: f64,
    /// The rulers along the page's top and left edges.
    pub rulers: bool,
    /// The file picked goes in after the cursor, not in the document's place.
    pub(crate) inserting: bool,
    /// Charts drawn of the data as they are now, by what they are of and how: the data's state,
    /// then the picture and its size (empty when they can't be drawn).
    live: std::collections::HashMap<String, (String, String, (u32, u32))>,
}

impl Default for State {
    fn default() -> Self {
        State {
            title: String::new(),
            paper: Paper::A4,
            landscape: false,
            blocks: Vec::new(),
            paper_look: Default::default(),
            panel: Default::default(),
            cursor: (usize::MAX, 0, 0),
            equations: Default::default(),
            preview: false,
            pages: Vec::new(),
            drawn: String::new(),
            drawn_at: 0.0,
            thumbs: Default::default(),
            atlas: Atlas::default(),
            current: None,
            start_layer: None,
            focused: None,
            selected: None,
            focus_req: None,
            scroll_to: None,
            zoom: None,
            shown_zoom: 1.0,
            run: None,
            history: Vec::new(),
            future: Vec::new(),
            last: String::new(),
            checked_at: f64::NEG_INFINITY,
            changed_at: f64::NEG_INFINITY,
            rulers: true,
            inserting: false,
            live: Default::default(),
        }
    }
}

impl State {
    /// Puts the cursor in block `i`.
    pub(crate) fn focus_block(&mut self, i: usize) {
        self.focus_req = Some((i, 0));
    }

    /// Shows block `i`: the cursor in its text, or its settings open.
    pub(crate) fn go_to(&mut self, i: usize) {
        self.scroll_to = Some(i);
        if self.blocks.get(i).is_some_and(|b| is_text(b.kind)) {
            self.focus_req = Some((i, 0));
        } else {
            self.selected = Some(i);
        }
    }

    /// The place after the block the cursor was last in, else the end.
    pub(crate) fn after_cursor(&self) -> usize {
        let i = self.focused.or(self.selected).unwrap_or(self.cursor.0);
        if i < self.blocks.len() { i + 1 } else { self.blocks.len() }
    }

    fn page_mm(&self) -> (f64, f64) {
        let (w, h) = self.paper.size();
        if self.landscape { (h, w) } else { (w, h) }
    }

    fn key(&self) -> String {
        serde_json::to_string(&(&self.title, self.paper, self.landscape, &self.blocks, &self.atlas, &self.paper_look)).unwrap_or_default()
    }

    /// Notes a change for Undo, looked at a few times a second: typing with less than a second
    /// between keys is one step.
    fn track(&mut self, now: f64) {
        if now - self.checked_at < 0.3 {
            return;
        }
        self.checked_at = now;
        let k = self.key();
        if k == self.last {
            return;
        }
        if now - self.changed_at > 1.0 && !self.last.is_empty() {
            self.history.push(std::mem::take(&mut self.last));
            if self.history.len() > UNDO_MAX {
                self.history.remove(0);
            }
        }
        self.future.clear();
        self.last = k;
        self.changed_at = now;
    }

    fn restore(&mut self, k: &str) {
        type Kept = (String, Paper, bool, Vec<Block>, Atlas, crate::paper::Paper);
        if let Ok((title, paper, landscape, blocks, atlas, look)) = serde_json::from_str::<Kept>(k) {
            (self.title, self.paper, self.landscape, self.blocks, self.atlas) = (title, paper, landscape, blocks, atlas);
            self.paper_look = look;
            self.selected = None;
            self.focused = None;
            self.thumbs.clear();
        }
    }

    pub(crate) fn can_undo(&self, redo: bool) -> bool {
        if redo { !self.future.is_empty() } else { !self.history.is_empty() || (self.key() != self.last && !self.last.is_empty()) }
    }

    /// Undoes (or redoes) the last change to the document; whether there was one.
    pub(crate) fn undo(&mut self, redo: bool) -> bool {
        // What was typed since it was last looked at is a step of its own.
        let now = self.key();
        if now != self.last && !self.last.is_empty() {
            self.history.push(std::mem::replace(&mut self.last, now.clone()));
            self.future.clear();
        }
        let (from, to) = if redo { (&mut self.future, &mut self.history) } else { (&mut self.history, &mut self.future) };
        let Some(k) = from.pop() else { return false };
        to.push(now);
        self.restore(&k);
        self.last = k;
        // Not taken for a new change once restored.
        self.changed_at = f64::NEG_INFINITY;
        true
    }
}

/// Ctrl+Z and Ctrl+Y (Ctrl+Shift+Z) while the Document is shown: its own Undo and Redo, in a text
/// box too (a box's own undo would only know its own text), taken before the app's shortcuts.
pub fn shortcuts(app: &mut RustGisApp, ctx: &egui::Context) {
    if !crate::doctabs::works(app, crate::doctabs::Doc::Document) {
        return;
    }
    let cmd = egui::Modifiers::COMMAND;
    let (undo, redo) = ctx.input_mut(|i| {
        let redo = i.consume_key(cmd | egui::Modifiers::SHIFT, egui::Key::Z) || i.consume_key(cmd, egui::Key::Y);
        (!redo && i.consume_key(cmd, egui::Key::Z), redo)
    });
    if undo || redo {
        app.ui.document.undo(redo);
        // The box being typed in shows the text put back, not its own.
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }
}

/// Steps the document can undo.
const UNDO_MAX: usize = 60;

/// Rows of a layer table at most.
const MAX_ROWS: usize = 500;

fn layer_names(app: &RustGisApp) -> Vec<String> {
    dashboard::all_layer_names(app)
        .into_iter()
        .filter(|n| dashboard::layer_named(app, n).is_some_and(|l| !l.dataset.fields.is_empty()))
        .collect()
}

fn field_names(app: &RustGisApp, layer: &str) -> Vec<String> {
    dashboard::layer_named(app, layer).map(|l| l.dataset.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default()
}

/// A table's header and rows, from its layer or Spreadsheet range.
pub(crate) fn table_rows(app: &mut RustGisApp, b: &Block) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    if b.layer.is_empty() {
        let mut rows = app.ui.sheet.book.range_rows(&b.range)?;
        if rows.is_empty() {
            return Err(tl!("The range is empty.").to_string());
        }
        let head = rows.remove(0);
        return Ok((head, rows));
    }
    let l =
        dashboard::layer_named(app, &b.layer).ok_or_else(|| crate::i18n::fmt("{name} is no longer in the map.", &[("name", &b.layer)]))?;
    let ds = &l.dataset;
    let wanted: Vec<&str> = b.field.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let cols: Vec<usize> = if wanted.is_empty() {
        (0..ds.fields.len().min(8)).collect()
    } else {
        wanted.iter().filter_map(|w| ds.fields.iter().position(|f| f.name == *w)).collect()
    };
    let head = cols.iter().filter_map(|i| ds.fields.get(*i)).map(|f| f.name.clone()).collect();
    let keep: Box<dyn Fn(usize) -> bool> = if b.filter.trim().is_empty() {
        Box::new(|_| true)
    } else {
        let e = rustgis_engine::data::query::parse_fields(b.filter.trim(), ds)
            .map_err(|e| crate::i18n::fmt("The filter: {e}", &[("e", &e)]))?;
        Box::new(move |r| rustgis_engine::data::query::eval(&e, ds, r))
    };
    let rows = (0..ds.features.len())
        .filter(|r| keep(*r))
        .take(b.rows.clamp(1, MAX_ROWS))
        .map(|r| cols.iter().map(|c| ds.features.value(r, *c).to_string()).collect())
        .collect();
    Ok((head, rows))
}

/// Statistics lines of a field: count, sum, average, minimum and maximum.
pub(crate) fn stats_lines(app: &mut RustGisApp, b: &Block) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for s in [Stat::Count, Stat::Sum, Stat::Mean, Stat::Min, Stat::Max] {
        if s != Stat::Count && b.field.is_empty() {
            continue;
        }
        let card = Card { field: b.field.clone(), stat: s, filter: b.filter.clone(), ..Card::new(dashboard::Kind::Number, &b.layer) };
        let n = dashboard::card_number(app, &card)?;
        out.push(format!("{}: {}", tl!(s.label()), dashboard::nice(n)));
    }
    Ok(out)
}

/// A Chart block's source in the Spreadsheet: `sheet:` and a PivotTable's sheet, or a range.
const SHEET_SOURCE: &str = "sheet:";

fn chart_card(b: &Block) -> Card {
    if let Some(src) = b.layer.strip_prefix(SHEET_SOURCE) {
        return Card { sheet: src.to_string(), top: b.rows.clamp(2, 50), ..Card::new(dashboard::Kind::Bar, "") };
    }
    Card {
        field: b.field.clone(),
        group: b.group.clone(),
        stat: b.stat,
        top: b.rows.clamp(2, 50),
        filter: b.filter.clone(),
        ..Card::new(dashboard::Kind::Bar, &b.layer)
    }
}

fn chart_title(b: &Block) -> String {
    if !b.text.trim().is_empty() { b.text.clone() } else { chart_card(b).heading() }
}

/// The document as the report renderer draws it: its data read now; what can't be read said in
/// its place.
pub(crate) fn to_report(app: &mut RustGisApp) -> RDoc {
    draw_live(app, true);
    let st = &app.ui.document;
    let (width, height) = st.page_mm();
    let title = fill(&st.title, &context(app));
    let blocks = resolved_blocks(app);
    if app.ui.document.paper_look.on {
        return crate::paper::to_doc(app, &blocks, title, (width, height));
    }
    let mut out = Vec::new();
    let warn = |e: String| RBlock::Text(format!("⚠ {e}"));
    for b in &blocks {
        if is_text(b.kind) && !is_list(b.kind) && !b.look.is_plain() {
            // A look of its own: printed as it is set, its style's size and weight unless given.
            let l = &b.look;
            let heading = matches!(b.kind, Kind::Title | Kind::Heading);
            let default = if b.kind == Kind::Heading && b.level <= 1 { [0x3B, 0x82, 0xC4] } else { [0x22, 0x22, 0x22] };
            let c = l.color.unwrap_or(default);
            out.push(RBlock::Styled {
                text: keep_spaces(&b.text),
                pt: if l.size > 0.0 { l.size } else { style_pt(b) },
                bold: l.bold || heading,
                color: rustgis_engine::map::Rgba::rgb(c[0], c[1], c[2]),
                align: l.set(b.kind, false),
            });
            continue;
        }
        match b.kind {
            Kind::Title => out.push(RBlock::Title(keep_spaces(&b.text))),
            Kind::Heading => out.push(RBlock::Heading { level: b.level.saturating_sub(1).min(1), text: keep_spaces(&b.text) }),
            Kind::Text => out.push(RBlock::Text(keep_spaces(&b.text))),
            Kind::Bullets => {
                let items: Vec<String> = b.text.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("•  {}", l.trim())).collect();
                out.push(RBlock::Text(items.join("\n")));
            }
            Kind::Numbered => {
                let items: Vec<String> =
                    b.text.lines().filter(|l| !l.trim().is_empty()).enumerate().map(|(n, l)| format!("{}.  {}", n + 1, l.trim())).collect();
                out.push(RBlock::Text(items.join("\n")));
            }
            Kind::Authors | Kind::Abstract | Kind::Keywords => out.push(RBlock::Text(keep_spaces(&b.text))),
            Kind::Equation => out.push(RBlock::Equation { typed: b.text.clone(), number: String::new(), pt: 11.0 }),
            // (Only a paper lists them.)
            Kind::References => {}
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
            Kind::Summary => match narrative(app, b) {
                Ok(text) => out.push(RBlock::Text(text)),
                Err(e) => out.push(warn(e)),
            },
        }
    }
    RDoc { title, width, height, blocks: out, paper: None }
}

/// Text with its indents and runs of spaces kept as typed when printed: a tab is four spaces, and
/// a space at a line's start or after another one doesn't break (the printed lines are wrapped
/// at single spaces only).
pub(crate) fn keep_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut after_space = true;
    for c in s.chars() {
        match c {
            '\n' => {
                out.push('\n');
                after_space = true;
            }
            '\t' => {
                out.push_str("\u{a0}\u{a0}\u{a0}\u{a0}");
                after_space = true;
            }
            ' ' if after_space => out.push('\u{a0}'),
            ' ' => {
                out.push(' ');
                after_space = true;
            }
            c => {
                out.push(c);
                after_space = false;
            }
        }
    }
    out
}

/// A Map block's source that is a layout's page rather than a map: this, then the layout's name.
const LAYOUT_SOURCE: &str = "layout:";
/// A Map block's source that is a picture put in as it is: a file, a chart.
pub(crate) const FILE_SOURCE: &str = "file:";

/// A Map block's source that is a chart drawn again as its data changes: this, then `sheet:` or
/// `layer:` and a name; `field` has how it is drawn (`chart.plot`'s parameters).
pub(crate) const PLOT_SOURCE: &str = "plot:";

/// What a block's chart is of.
pub(crate) fn plot_of(b: &Block) -> Option<crate::tablemap::From> {
    let of = b.map.strip_prefix(PLOT_SOURCE)?;
    match of.split_once(':')? {
        ("sheet", n) => Some(crate::tablemap::From::Sheet(n.to_string())),
        (_, n) => Some(crate::tablemap::From::Layer(n.to_string())),
    }
}

/// A block of a chart of `from`, drawn as `spec` has it.
pub(crate) fn plot_block(from: &crate::tablemap::From, spec: &serde_json::Value) -> Block {
    use crate::tablemap::From;
    let map = match from {
        From::Sheet(n) => format!("{PLOT_SOURCE}sheet:{n}"),
        From::Layer(n) | From::Table(n) => format!("{PLOT_SOURCE}layer:{n}"),
    };
    Block { map, field: spec.to_string(), ..Block::new(Kind::Map) }
}

fn live_key(b: &Block) -> String {
    format!("{}|{}", b.map, b.field)
}

/// Draws the document's charts whose data changed since they were last drawn: all of them, or
/// one, more to come.
fn draw_live(app: &mut RustGisApp, all: bool) -> bool {
    use crate::tablemap::From;
    let charts: Vec<(String, From, String)> =
        app.ui.document.blocks.iter().filter_map(|b| Some((live_key(b), plot_of(b)?, b.field.clone()))).collect();
    for (key, from, field) in charts {
        let state = match &from {
            From::Sheet(_) => format!("s{}", app.ui.sheet.book.generation),
            From::Layer(n) | From::Table(n) => {
                let l = dashboard::layer_named(app, n).map_or((0, 0), |l| (l.dataset.features.len(), l.geometry_rev));
                format!("{l:?} {}", app.session.revision)
            }
        };
        if app.ui.document.live.get(&key).is_some_and(|l| l.0 == state) {
            continue;
        }
        let spec: serde_json::Value = serde_json::from_str(&field).unwrap_or_default();
        let (image, size) = crate::plotsend::redrawn(app, &from, &spec).unwrap_or_default();
        app.ui.document.live.insert(key, (state, image, size));
        if !all {
            return true;
        }
    }
    false
}

/// A block's picture and size: a chart's as its data are now.
fn picture_of<'a>(st: &'a State, b: &'a Block) -> (&'a str, (u32, u32)) {
    if b.map.starts_with(PLOT_SOURCE)
        && let Some((_, image, size)) = st.live.get(&live_key(b))
        && !image.is_empty()
    {
        return (image, *size);
    }
    (&b.image, b.size)
}

/// Shows what a block's data are of: its sheet in the Spreadsheet, or its layer's rows.
fn open_data(app: &mut RustGisApp, b: &Block) {
    use crate::tablemap::From;
    let from = plot_of(b).or_else(|| {
        if !b.layer.is_empty() {
            return Some(b.layer.strip_prefix(SHEET_SOURCE).map_or_else(|| From::Layer(b.layer.clone()), |s| From::Sheet(sheet_name(s))));
        }
        (!b.range.is_empty()).then(|| From::Sheet(sheet_name(&b.range)))
    });
    match from {
        Some(From::Sheet(n)) => {
            let book = &mut app.ui.sheet.book;
            if let Some(i) = book.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(&n)) {
                book.active = i;
            }
            crate::doctabs::open(app, crate::doctabs::Doc::Spreadsheet);
        }
        Some(From::Layer(n) | From::Table(n)) => {
            let r = app.run("table.open", json!({"layer": n}));
            if let Err(e) = r {
                app.session.notify(e, true);
            }
        }
        None => {}
    }
}

/// The sheet of a range: `'Class shares'!A1:C5`.
fn sheet_name(range: &str) -> String {
    range.rsplit_once('!').map_or(range, |r| r.0).trim_matches('\'').to_string()
}

/// The active map's view as a picture for a Map block.
fn capture(app: &mut RustGisApp, i: usize) {
    // The block's map, drawn as the map shown for a moment; its legend beside it when asked.
    let (name, legend, look) = app
        .ui
        .document
        .blocks
        .get(i)
        .map(|b| (b.map.clone(), b.legend, (b.legend_columns, b.legend_below, b.legend_text)))
        .unwrap_or_default();
    if name.starts_with(FILE_SOURCE) || name.starts_with(PLOT_SOURCE) {
        return;
    }
    // As sharp as journals ask, for a paper.
    let dpi: f64 = if app.ui.document.paper_look.on { 300.0 } else { 120.0 };
    // A layout's page, already laid out with its own legend, scale and grid.
    if let Some(layout) = name.strip_prefix(LAYOUT_SOURCE) {
        let Some(li) = app.session.project.layouts.iter().position(|l| l.name == layout) else {
            app.session.notify(crate::i18n::fmt("No layout is named {name}", &[("name", layout)]), true);
            return;
        };
        match rustgis_engine::cmd::layout::layout_png(&mut app.session, li, dpi.max(150.0), None) {
            Ok(png) => {
                let size = image::load_from_memory(&png).map(|im| (im.width(), im.height())).unwrap_or((800, 600));
                if let Some(b) = app.ui.document.blocks.get_mut(i) {
                    b.image = base64::engine::general_purpose::STANDARD.encode(&png);
                    b.size = size;
                }
            }
            Err(e) => app.session.notify(e, true),
        }
        return;
    }
    let shown = app.session.project.active_map;
    let target = if name.is_empty() { shown } else { app.session.project.maps.iter().position(|m| m.name == name).unwrap_or(shown) };
    app.session.project.active_map = target;
    let png = rustgis_engine::cmd::share::map_png_fitted(&mut app.session, dpi);
    let png = match png {
        Ok(png) if legend => match with_legend(app, target, &png, look, dpi) {
            Ok(both) => Ok(both),
            Err(e) => {
                app.session.notify(crate::i18n::fmt("The map's legend isn't drawn: {e}", &[("e", &e)]), false);
                Ok(png)
            }
        },
        other => other,
    };
    app.session.project.active_map = shown;
    match png {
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

/// The map picture `png` with the legend of map `m` beside it, on white, as one picture.
fn with_legend(app: &mut RustGisApp, m: usize, png: &[u8], (columns, below, text): (u8, bool, f32), dpi: f64) -> Result<Vec<u8>, String> {
    use rustgis_engine::map::layout::{ElementKind, Layout};
    let map_img = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgba8();
    let mm = |px: u32| f64::from(px) / dpi * 25.4;
    let (map_w, map_h) = (mm(map_img.width()), mm(map_img.height()));
    let map = app.session.project.maps.get(m).ok_or("no map")?;
    let (name, c) = (map.name.clone(), map.camera.center);
    let frame = serde_json::json!({"MapFrame": {"map": name, "center": {"x": c.x, "y": c.y}, "scale": 1_000_000}});
    let frame = serde_json::from_value::<ElementKind>(frame).map_err(|e| e.to_string())?;
    // Its box: beside the map as tall as the map, or under it as wide; with columns set, as long
    // as they need. Auto: columns added until the rows fit the map's height (or a column every
    // 45 mm of its width, below it).
    let (bw, bh) = match (below, columns) {
        (false, 0) => (400.0, map_h.max(40.0)),
        (false, _) => (400.0, 1000.0),
        (true, _) => (map_w.max(60.0), 1000.0),
    };
    let cols = match (below, columns) {
        (true, 0) => ((map_w / 45.0).floor() as usize).clamp(1, 8),
        (_, 0) => 1,
        (_, n) => usize::from(n).min(12),
    };
    let fit = if !below && columns == 0 { "adjustColumns" } else { "manual" };
    let size = if text > 0.0 { f64::from(text) } else { 9.0 };
    let mut l = Layout::new("Legend", bw + 4.0, bh + 4.0);
    let frame = l.add("Frame", (0.0, 0.0, bw + 4.0, bh + 4.0), frame);
    // Only the legend is painted; the hidden frame gives it its map.
    if let Some(e) = l.elements.first_mut() {
        e.visible = false;
    }
    let legend = serde_json::json!({"Legend": {"frame": frame, "title": tl!("Legend"), "all_classes": true,
        "columns": cols, "fit": fit, "text_size": size}});
    let legend = serde_json::from_value::<ElementKind>(legend).map_err(|e| e.to_string())?;
    l.add("Legend", (2.0, 2.0, bw, bh), legend);
    let info = rustgis_engine::render::layout::PageInfo { page: 1, pages: 1, page_name: String::new() };
    let pm = rustgis_engine::render::layout::render(&l, &mut app.session.project.maps, dpi, &info)?;
    let legend = image::RgbaImage::from_raw(pm.width(), pm.height(), pm.data().to_vec()).ok_or("legend image")?;
    // Cut to what is drawn: the white round it left out.
    let (mut x1, mut y1) = (0u32, 0u32);
    for (x, y, p) in legend.enumerate_pixels() {
        if p[3] > 0 && (p[0] < 245 || p[1] < 245 || p[2] < 245) {
            (x1, y1) = (x1.max(x), y1.max(y));
        }
    }
    if x1 == 0 || y1 == 0 {
        return Err("the legend is empty".into());
    }
    let legend = image::imageops::crop_imm(&legend, 0, 0, (x1 + 8).min(legend.width()), (y1 + 8).min(legend.height())).to_image();
    let map = map_img;
    let gap = 16;
    let (w, h) = if below {
        (map.width().max(legend.width()), map.height() + gap + legend.height())
    } else {
        (map.width() + gap + legend.width(), map.height().max(legend.height()))
    };
    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut out, &map, 0, 0);
    if below {
        image::imageops::overlay(&mut out, &legend, 0, i64::from(map.height() + gap));
    } else {
        image::imageops::overlay(&mut out, &legend, i64::from(map.width() + gap), 0);
    }
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(out)
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The Document, filling `ui`: its blocks to edit, and beside them the pages as they print.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let now = ui.input(|i| i.time);
    app.ui.document.track(now);
    egui::Frame::NONE.fill(t.canvas).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        if app.ui.document.run.is_some() {
            step(app);
            ui.ctx().request_repaint();
        }
        // The room there is, whatever the toolbar's rows ask for.
        let room = ui.max_rect();
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.set_max_width(room.width() - 20.0);
            toolbar(app, ui);
            atlas_bar(app, ui, &t);
        });
        let avail = ui.available_rect_before_wrap().intersect(room);
        let side = if app.ui.document.preview { (avail.width() * 0.38).clamp(220.0, 520.0) } else { 0.0 };
        let left = Rect::from_min_max(avail.min, pos2(avail.max.x - side, avail.max.y));
        let mut edit = ui.new_child(egui::UiBuilder::new().max_rect(left));
        egui::ScrollArea::both().id_salt("document_blocks").auto_shrink([false, false]).show(&mut edit, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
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
    crate::paper::windows(app, ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        ui.menu_button(tl!("Open ▾"), |ui| {
            if ui
                .button(tl!("Open a File…"))
                .on_hover_text(tl!(
                    "Word (.docx), OpenDocument, Markdown, a web page, rich or plain text, to go on writing here; its tables become sheets"
                ))
                .clicked()
            {
                crate::docread::pick(app, false);
                ui.close();
            }
            if ui.button(tl!("Put a File in Here…")).on_hover_text(tl!("Its text after the cursor")).clicked() {
                crate::docread::pick(app, true);
                ui.close();
            }
            if ui.button(tl!("New")).on_hover_text(tl!("An empty document in this one's place")).clicked() {
                let st = &mut app.ui.document;
                st.blocks.clear();
                st.title.clear();
                st.selected = None;
                st.focused = None;
                ui.close();
            }
        });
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
        style_menu(app, ui);
        look_bar(app, ui);
        ui.menu_button(tl!("Insert ▾"), |ui| {
            if ui.button(tl!("Picture File…")).on_hover_text(tl!("A PNG or JPEG as a figure")).clicked() {
                crate::paper::pick_figure(app);
                ui.close();
            }
            for (n, k) in Kind::ALL.into_iter().chain(Kind::PAPER).enumerate() {
                if n == Kind::ALL.len() {
                    ui.separator();
                }
                if ui.button(tl!(k.label())).clicked() {
                    let after = app.ui.document.focused.or(app.ui.document.selected);
                    add(app, k, after);
                    let at = after.map_or(app.ui.document.blocks.len().saturating_sub(1), |i| i + 1);
                    if is_text(k) {
                        app.ui.document.focus_req = Some((at, 0));
                    } else {
                        app.ui.document.selected = Some(at);
                    }
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(tl!("Insert after the cursor: text, a table, a chart, a map…"));
        crate::paper::toolbar(app, ui);
        if ui.button(tl!("Outline")).on_hover_text(tl!("A title, headings, a table, a chart and a map of the active layer")).clicked() {
            outline(app);
        }
        ui.separator();
        ui.menu_button(tl!("Export ▾"), |ui| {
            use crate::docread::{Format, export};
            if ui.button("PDF").clicked() {
                export_pdf(app);
                ui.close();
            }
            if ui.button("Word (.docx)").on_hover_text(tl!("A .docx with headings, lists and tables to edit in Word")).clicked() {
                export_docx(app);
                ui.close();
            }
            for (f, name) in
                [(Format::Html, tl!("Web page (.html)")), (Format::Markdown, "Markdown (.md)"), (Format::Text, tl!("Plain text (.txt)"))]
            {
                if ui.button(name).clicked() {
                    export(app, f);
                    ui.close();
                }
            }
        });
        ui.separator();
        zoom_bar(app, ui);
        let st = &mut app.ui.document;
        ui.toggle_value(&mut st.rulers, tl!("Rulers")).on_hover_text(tl!("Rulers along the page's edges, in centimetres"));
        ui.toggle_value(&mut st.preview, tl!("Preview"));
    });
}

/// Adds a block of `kind` (after block `after`, else at the end), its layer the active one.
fn add(app: &mut RustGisApp, kind: Kind, after: Option<usize>) {
    let mut b = Block::new(kind);
    let active = report_layer(app).and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
    if matches!(kind, Kind::Table | Kind::Stats | Kind::Chart | Kind::Summary) {
        b.layer = active.clone().unwrap_or_default();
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

/// The layer a report reads: the active one, else the first with attributes and features
/// (areas first: provinces, districts, communes), else any with attributes.
fn report_layer(app: &RustGisApp) -> Option<u32> {
    let has = |l: &&rustgis_engine::map::Layer| !l.dataset.fields.is_empty();
    let map = app.session.map();
    if let Some(l) = app.session.active_layer.and_then(|id| map.layer(id)).filter(|l| has(l)) {
        return Some(l.id);
    }
    let full = |l: &&rustgis_engine::map::Layer| has(l) && !l.dataset.features.is_empty();
    map.layers
        .iter()
        .filter(full)
        .find(|l| l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polygon)
        .or_else(|| map.layers.iter().find(full))
        .or_else(|| map.layers.iter().find(has))
        .map(|l| l.id)
}

/// A blank report: a title, headings and paragraphs to write in.
fn blank(app: &mut RustGisApp) {
    let st = &mut app.ui.document;
    let title = if st.title.trim().is_empty() { tl!("Report").to_string() } else { st.title.clone() };
    st.blocks.extend([
        Block { text: title, ..Block::new(Kind::Title) },
        Block { text: tl!("Introduction").to_string(), ..Block::new(Kind::Heading) },
        Block { text: tl!("Write the purpose of this report here.").to_string(), ..Block::new(Kind::Text) },
        Block { text: tl!("Findings").to_string(), ..Block::new(Kind::Heading) },
        Block::new(Kind::Bullets),
        Block { text: tl!("Conclusion").to_string(), ..Block::new(Kind::Heading) },
        Block::new(Kind::Text),
    ]);
}

/// A first draft for the active layer: its name as the title, an introduction to write, its
/// statistics, a chart, a table and a map picture.
fn outline(app: &mut RustGisApp) {
    let id = app
        .ui
        .document
        .start_layer
        .clone()
        .and_then(|n| app.session.map().layers.iter().find(|l| l.name == n).map(|l| l.id))
        .or_else(|| report_layer(app));
    let Some(l) = id.and_then(|id| app.session.map().layer(id)) else {
        // No layer with attributes: a blank report to write in.
        blank(app);
        return;
    };
    let name = l.name.clone();
    let num = l
        .dataset
        .fields
        .iter()
        .find(|f| f.ty.is_numeric() && !f.name.eq_ignore_ascii_case("id") && !f.name.eq_ignore_ascii_case("fid"))
        .map(|f| f.name.clone());
    let text = dashboard::grouping_field(&l.dataset);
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
        ui.add_space(8.0);
        let layers = layer_names(app);
        if app.ui.document.start_layer.as_ref().is_none_or(|n| !layers.contains(n)) {
            app.ui.document.start_layer = report_layer(app).and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
        }
        ui.horizontal_wrapped(|ui| {
            if !layers.is_empty() {
                let mut pick = app.ui.document.start_layer.clone().unwrap_or_default();
                if ui
                    .button(RichText::new(tl!("Start a Report of")).strong())
                    .on_hover_text(tl!("A title, a summary, statistics, a chart, a map and a table of the layer"))
                    .clicked()
                {
                    outline(app);
                }
                layer_combo(ui, "doc_start_layer", &mut pick, &layers, false);
                app.ui.document.start_layer = (!pick.is_empty()).then_some(pick);
                ui.label(tl!("or"));
            }
            if ui
                .button(tl!("New Research Paper"))
                .on_hover_text(tl!("A title, authors, an abstract, and the sections most journals ask for"))
                .clicked()
            {
                crate::paper::start(app);
            }
            if ui
                .button(tl!("Open a File…"))
                .on_hover_text(tl!(
                    "Word (.docx), OpenDocument, Markdown, a web page, rich or plain text, to go on writing here; its tables become sheets"
                ))
                .clicked()
            {
                crate::docread::pick(app, false);
            }
            if ui.button(tl!("Blank Report")).on_hover_text(tl!("A title, headings and paragraphs to write in")).clicked() {
                blank(app);
            }
        });
        return;
    }
    page(app, ui);
}

/// Kinds that are written on the page (the rest show their data, and settings when picked).
pub(crate) fn is_text(k: Kind) -> bool {
    matches!(k, Kind::Title | Kind::Heading | Kind::Text | Kind::Authors | Kind::Abstract | Kind::Keywords) || is_list(k)
}

/// Kinds of a line an item.
pub(crate) fn is_list(k: Kind) -> bool {
    matches!(k, Kind::Bullets | Kind::Numbered)
}

/// The id of block `i`'s text box (`line`: a list item's).
fn text_id(i: usize, line: usize) -> egui::Id {
    egui::Id::unique(("document_text", i, line))
}

/// What the page asks of the blocks after it is drawn.
enum PageAct {
    /// A new paragraph after block `i`, the cursor in it.
    NewAfter(usize),
    /// Block `i` (empty) removed, the cursor at the end of the one before.
    Remove(usize),
    /// A new list item after item `line` of block `i`.
    NewItem(usize, usize),
    /// List item `line` of block `i` (empty) removed.
    RemoveItem(usize, usize),
    Move(usize, i8),
    Delete(usize),
    Insert(usize, Kind),
    /// A new paragraph at the end (a click below the last block).
    Append,
}

/// The document written on its page, as in a word processor: click to write, Enter for a new
/// paragraph (Shift+Enter for a new line), Backspace in an empty one to remove it; tables,
/// charts and maps shown on the page, their settings when clicked.
fn page(app: &mut RustGisApp, ui: &mut Ui) {
    let (pw, ph) = app.ui.document.page_mm();
    let px_mm = 3.78f32; // pixels a millimetre at 100%
    let avail = ui.available_width();
    let fit = ((avail - 48.0) / (pw as f32 * px_mm)).clamp(0.3, 1.25);
    // Ctrl+wheel (or a pinch) over the page zooms it, as in a word processor.
    let pinch = ui.input(|i| i.zoom_delta());
    if (pinch - 1.0).abs() > 1e-3 && ui.rect_contains_pointer(ui.max_rect()) {
        let z = app.ui.document.zoom.unwrap_or(fit);
        app.ui.document.zoom = Some((z * pinch).clamp(MIN_ZOOM, MAX_ZOOM));
    }
    let zoom = app.ui.document.zoom.unwrap_or(fit);
    app.ui.document.shown_zoom = zoom;
    let page_w = pw as f32 * px_mm * zoom;
    let margin = if app.ui.document.paper_look.on { crate::paper::MARGIN as f32 } else { 20.0 } * px_mm * zoom;
    let content_w = page_w - 2.0 * margin;
    let mut act: Option<PageAct> = None;
    let rulers = app.ui.document.rulers;
    ui.add_space(if rulers { 28.0 } else { 16.0 });
    let top = ui.cursor().min.y;
    let x0 = ui.max_rect().min.x + ((avail - page_w) / 2.0).max(if rulers { 30.0 } else { 12.0 });
    // The paper and its shadow, drawn under the blocks once their height is known.
    let shadow = ui.painter().add(egui::Shape::Noop);
    let paper = ui.painter().add(egui::Shape::Noop);
    let area = Rect::from_min_size(pos2(x0 + margin, top + margin), vec2(content_w, f32::MAX / 4.0));
    let mut pg = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
    // The page reads as paper whatever the theme.
    *pg.visuals_mut() = egui::Visuals::light();
    pg.set_width(content_w);
    let lt = Tokens::light();
    let n = app.ui.document.blocks.len();
    if draw_live(app, false) {
        ui.ctx().request_repaint();
    }
    // A paper's citations and numbers, worked out afresh: they follow what is typed.
    let written = if app.ui.document.paper_look.on {
        let blocks = filled_blocks(app, false);
        crate::paper::written(&app.ui.document.paper_look, &blocks, crate::paper::For::Print)
    } else {
        Default::default()
    };
    for i in 0..n {
        let Some(mut b) = app.ui.document.blocks.get(i).cloned() else { continue };
        let y = pg.cursor().min.y;
        if is_text(b.kind) {
            text_block(app, &mut pg, i, &mut b, (zoom, content_w), &written, &mut act);
        } else {
            data_block(app, &mut pg, &lt, i, &mut b, (zoom, content_w), &written, &mut act);
        }
        let rect = Rect::from_min_max(pos2(area.min.x, y), pos2(area.max.x, pg.cursor().min.y));
        if app.ui.document.scroll_to == Some(i) {
            app.ui.document.scroll_to = None;
            pg.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        handle(&mut pg, i, rect, margin, &mut act);
        if app.ui.document.blocks.get(i) != Some(&b)
            && let Some(slot) = app.ui.document.blocks.get_mut(i)
        {
            *slot = b;
        }
    }
    // Below the last block, to the page's foot: a click writes on.
    let foot = top + ph as f32 * px_mm * zoom - margin;
    let rest = (foot - pg.cursor().min.y).max(40.0);
    let (_, resp) = pg.allocate_exact_size(vec2(content_w, rest), egui::Sense::click());
    if resp.hover_pos().is_some() {
        pg.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    if resp.clicked() {
        act = Some(PageAct::Append);
    }
    let page_rect = Rect::from_min_max(pos2(x0, top), pos2(x0 + page_w, pg.min_rect().max.y + margin));
    ui.painter().set(shadow, egui::Shape::rect_filled(page_rect.translate(vec2(0.0, 3.0)).expand(1.5), 2.0, Color32::from_black_alpha(35)));
    ui.painter().set(paper, egui::Shape::rect_filled(page_rect, 0.0, Color32::WHITE));
    ui.painter().rect_stroke(page_rect, 0.0, Stroke::new(1.0, Color32::from_gray(205)), egui::StrokeKind::Outside);
    if rulers {
        let view = ui.clip_rect();
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| view.contains(*p) && page_rect.contains(*p));
        draw_rulers(ui.painter(), page_rect, px_mm * zoom, margin, view, Tokens::get(ui.ctx()).canvas, pointer);
    }
    // The room the page takes, so the area scrolls to all of it (sideways too when zoomed in).
    ui.allocate_rect(
        Rect::from_min_max(pos2(ui.max_rect().min.x, top), pos2(x0 + page_w + 12.0, page_rect.max.y + 24.0)),
        egui::Sense::hover(),
    );
    if let Some(a) = act {
        page_act(app, a);
    }
}

/// Rulers along the page's top and left edges, in millimetres with the centimetres numbered, the
/// margins shaded, as a word processor's.
///
/// They stay at the view's top and left edges as the page scrolls under them (their marks still
/// follow the page), and mark where the pointer is.
fn draw_rulers(p: &egui::Painter, page: Rect, k: f32, margin: f32, view: Rect, bg: Color32, pointer: Option<egui::Pos2>) {
    let band = 16.0;
    let gap = 4.0;
    let paper = Color32::from_gray(250);
    let shade = Color32::from_gray(214);
    let ink = Color32::from_gray(95);
    let font = egui::FontId::proportional(9.5);
    let p = p.with_clip_rect(view);
    let y0 = (page.min.y - gap - band).max(view.min.y + 2.0);
    let x0 = (page.min.x - gap - band).max(view.min.x + 2.0);
    let top = Rect::from_min_max(pos2(page.min.x, y0), pos2(page.max.x, y0 + band));
    let left = Rect::from_min_max(pos2(x0, page.min.y), pos2(x0 + band, page.max.y));
    // What scrolls under a ruler kept at the edge is covered, as in a word processor.
    if y0 > page.min.y - gap - band {
        p.rect_filled(Rect::from_min_max(pos2(view.min.x, view.min.y), pos2(view.max.x, y0 + band + gap)), 0.0, bg);
    }
    if x0 > page.min.x - gap - band {
        p.rect_filled(Rect::from_min_max(pos2(view.min.x, view.min.y), pos2(x0 + band + gap, view.max.y)), 0.0, bg);
    }
    // The side ruler first: the top one, kept in view, covers it where they meet.
    for (r, across) in [(left, false), (top, true)] {
        p.rect_filled(r, 2.0, paper);
        let (lo, hi) = if across { (r.min.x, r.max.x) } else { (r.min.y, r.max.y) };
        let shade_at = |a: f32, b: f32| {
            let s = if across {
                Rect::from_min_max(pos2(a, r.min.y), pos2(b, r.max.y))
            } else {
                Rect::from_min_max(pos2(r.min.x, a), pos2(r.max.x, b))
            };
            p.rect_filled(s, 0.0, shade);
        };
        shade_at(lo, (lo + margin).min(hi));
        // The foot's margin on the side ruler only where the page is one page tall or less.
        if across || hi - lo <= 297.0 * k + 1.0 {
            shade_at((hi - margin).max(lo), hi);
        }
        p.rect_stroke(r, 2.0, Stroke::new(1.0, Color32::from_gray(200)), egui::StrokeKind::Inside);
        // Millimetre ticks only when they are far enough apart to see.
        let every = if k >= 2.5 {
            1
        } else if k >= 0.8 {
            5
        } else {
            10
        };
        let mm = ((hi - lo) / k).floor().max(0.0) as i32;
        for m in (0..=mm).filter(|m| m % every == 0) {
            let at = lo + m as f32 * k;
            let len = if m % 10 == 0 {
                6.0
            } else if m % 5 == 0 {
                4.0
            } else {
                2.0
            };
            if across {
                p.vline(at, r.max.y - len..=r.max.y, Stroke::new(1.0, ink));
            } else {
                p.hline(r.max.x - len..=r.max.x, at, Stroke::new(1.0, ink));
            }
            if m % 10 == 0 && m > 0 && (k >= 1.2 || m % 50 == 0) {
                let label = (m / 10).to_string();
                if across {
                    p.text(pos2(at, r.min.y + 1.0), egui::Align2::CENTER_TOP, label, font.clone(), ink);
                } else {
                    p.text(pos2(r.min.x + 2.0, at), egui::Align2::LEFT_CENTER, label, font.clone(), ink);
                }
            }
        }
    }
    p.rect_filled(Rect::from_min_size(pos2(x0, y0), vec2(band, band)), 0.0, bg);
    mark_pointer(&p, page, view, pointer);
}

/// Where the pointer is, marked on both rulers.
fn mark_pointer(p: &egui::Painter, page: Rect, view: Rect, pointer: Option<egui::Pos2>) {
    let Some(q) = pointer else { return };
    let band = 16.0;
    let gap = 4.0;
    let y0 = (page.min.y - gap - band).max(view.min.y + 2.0);
    let x0 = (page.min.x - gap - band).max(view.min.x + 2.0);
    let accent = Color32::from_rgb(0x3B, 0x82, 0xC4);
    let p = p.with_clip_rect(view);
    p.vline(q.x, y0..=y0 + band, egui::Stroke::new(1.5, accent));
    p.hline(x0..=x0 + band, q.y, egui::Stroke::new(1.5, accent));
}

/// The page's zoom, at least and at most.
const MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 3.0;

/// Zoom out, the zoom shown (a click fits the page to the width), zoom in.
fn zoom_bar(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.document;
    let z = st.shown_zoom.max(MIN_ZOOM);
    if ui.small_button("−").on_hover_text(tl!("Zoom Out (Ctrl+wheel)")).clicked() {
        st.zoom = Some((z / 1.15).max(MIN_ZOOM));
    }
    let label = format!("{:.0}%", z * 100.0);
    if ui.small_button(label).on_hover_text(tl!("Fit the page to the width")).clicked() {
        st.zoom = None;
    }
    if ui.small_button("+").on_hover_text(tl!("Zoom In (Ctrl+wheel)")).clicked() {
        st.zoom = Some((z * 1.15).min(MAX_ZOOM));
    }
}

/// A title, heading, paragraph or list written on the page.
fn text_block(
    app: &mut RustGisApp,
    ui: &mut Ui,
    i: usize,
    b: &mut Block,
    (zoom, width): (f32, f32),
    written: &crate::paper::Written,
    act: &mut Option<PageAct>,
) {
    let paper = app.ui.document.paper_look.on;
    let pt = app.ui.document.paper_look.pt * 1.33;
    let ink = if paper { Color32::BLACK } else { Color32::from_gray(30) };
    let accent = Color32::from_rgb(0x3B, 0x82, 0xC4);
    let (size, color, gap) = match b.kind {
        Kind::Title if paper => (pt + 6.6, ink, 8.0),
        Kind::Heading if paper => (if b.level <= 1 { pt + 1.33 } else { pt }, ink, 9.0),
        _ if paper => (pt, ink, 5.0),
        Kind::Title => (26.0, ink, 10.0),
        Kind::Heading if b.level <= 1 => (19.0, accent, 12.0),
        Kind::Heading => (15.5, ink, 8.0),
        _ => (13.0, ink, 4.0),
    };
    // The block's own look over its style's.
    let look = b.look.clone();
    let size = if look.size > 0.0 { look.size * 1.33 } else { size };
    let color = look.color.map_or(color, |c| Color32::from_rgb(c[0], c[1], c[2]));
    let bold = look.bold || matches!(b.kind, Kind::Title | Kind::Heading);
    let family = if paper {
        Some(crate::paper::face(ui.ctx(), bold || matches!(b.kind, Kind::Title | Kind::Heading), look.italic).0)
    } else {
        font_family(ui.ctx(), &look.font, bold, look.italic)
    };
    // Bold where the face has no bold of its own (the browser's built-in one): the text drawn
    // again a little to the right, as a word processor makes a bold it lacks.
    let faux_bold = bold && family.is_none() && !has_semibold();
    let font = match family {
        Some(family) => egui::FontId::new(size * zoom, family),
        None if bold => crate::theme::semibold(size * zoom),
        None => egui::FontId::proportional(size * zoom),
    };
    let embolden = move |ui: &Ui, out: &egui::text_edit::TextEditOutput, text: &str| {
        if faux_bold && !text.is_empty() {
            let dx = (size * zoom * 0.045).clamp(0.5, 2.5);
            ui.painter_at(out.response.rect.expand(dx)).galley(out.galley_pos + vec2(dx, 0.0), out.galley.clone(), color);
        }
    };
    let set = look.set(b.kind, paper);
    let align = match set {
        1 => egui::Align::Center,
        2 => egui::Align::Max,
        _ => egui::Align::Min,
    };
    // Laid out here where the box's own font can't give the look: slanted, justified, and in a
    // paper its citations and cross references told from its words.
    let own = look.italic || set == 3 || paper || b.text.chars().any(rustgis_engine::render::khmer::is_khmer);
    let (lean, own_font) = (look.italic, font.clone());
    let mut laid = move |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = egui::text::LayoutJob { halign: align, ..Default::default() };
        let f = |c: Color32| egui::TextFormat { font_id: own_font.clone(), color: c, italics: lean, ..Default::default() };
        let mut rest = buf.as_str();
        while let Some(i) = rest.find("[@").filter(|_| paper) {
            let to = rest.get(i..).and_then(|r| r.find(']')).map_or(rest.len(), |k| i + k + 1);
            job.append(rest.get(..i).unwrap_or_default(), 0.0, f(color));
            job.append(rest.get(i..to).unwrap_or_default(), 0.0, f(Color32::from_rgb(0x1F, 0x6F, 0xB2)));
            rest = rest.get(to..).unwrap_or_default();
        }
        if !rest.is_empty() || job.is_empty() {
            job.append(rest, 0.0, f(color));
        }
        job.wrap.max_width = wrap;
        crate::paper::set_lines(ui.ctx(), job, wrap, set == 3)
    };
    ui.add_space(gap * zoom);
    let want = app.ui.document.focus_req.filter(|(j, _)| *j == i);
    if want.is_some() {
        app.ui.document.focus_req = None;
    }
    if paper {
        let number = written.number.get(i).map_or("", String::as_str);
        let label = |ui: &mut Ui, t: &str| {
            let (f, _) = crate::paper::face(ui.ctx(), true, false);
            ui.label(RichText::new(t).font(egui::FontId::new(size * zoom, f)).color(ink));
        };
        match b.kind {
            Kind::Abstract => label(ui, "Abstract"),
            Kind::Keywords => label(ui, "Keywords:"),
            _ => {}
        }
        // Its citations, numbers and marks as they print, until the cursor is in it.
        let typed = b.text.as_str();
        let shown = written.text.get(i).map_or("", String::as_str);
        let writing = want.is_some() || (0..typed.split('\n').count().min(200)).any(|l| ui.memory(|m| m.has_focus(text_id(i, l))));
        if !writing && !typed.trim().is_empty() && (shown != typed || !number.is_empty()) {
            use rustgis_engine::map::markup::{BOLD, ITALIC};
            let mut marks = String::new();
            if bold {
                marks.push(BOLD);
            }
            if look.italic || (b.kind == Kind::Heading && b.level > 1) {
                marks.push(ITALIC);
            }
            let n = if number.is_empty() { String::new() } else { format!("{number}.\u{a0}") };
            let lines: Vec<String> = if is_list(b.kind) {
                let sign = |k: usize| if b.kind == Kind::Bullets { "•".to_string() } else { format!("{}.", k + 1) };
                shown.lines().enumerate().map(|(k, l)| format!("   {}\u{a0}\u{a0}{l}", sign(k))).collect()
            } else {
                vec![format!("{marks}{n}{shown}{marks}")]
            };
            let mut clicked = None;
            for (l, t) in lines.iter().enumerate() {
                let mut job = crate::paper::job(ui, t, size * zoom, color, set);
                if set == 3 {
                    // Out of sight, only its height is wanted.
                    job.justify = false;
                    job.wrap.max_width = width;
                    let high = crate::paper::set_lines(ui.ctx(), job.clone(), width, false).size().y;
                    let room = Rect::from_min_size(ui.cursor().min, vec2(width, high));
                    if !ui.is_rect_visible(room) {
                        ui.allocate_exact_size(room.size(), egui::Sense::hover());
                        continue;
                    }
                }
                let r = ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(align), |ui| {
                    // (A label would set the lines its own way.)
                    let shown: egui::WidgetText = crate::paper::set_lines(ui.ctx(), job, width, set == 3).into();
                    ui.add(egui::Label::new(shown).sense(egui::Sense::click()).selectable(false))
                });
                let r = r.inner.on_hover_cursor(egui::CursorIcon::Text);
                if r.clicked() {
                    clicked = Some(l);
                }
            }
            if let Some(l) = clicked {
                app.ui.document.focus_req = Some((i, l));
                app.ui.document.selected = None;
                ui.ctx().request_repaint();
            }
            return;
        }
    }
    let focus_here = |ui: &Ui, id: egui::Id, out: &mut egui::text_edit::TextEditOutput, line: usize| {
        if want == Some((i, line)) {
            out.response.request_focus();
            let n = out.galley.text().chars().count();
            out.state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
            out.state.clone().store(ui.ctx(), id);
        }
    };
    // Enter (without Shift) makes a new paragraph or item: taken before the box sees it, so the
    // boxes can be multi-line ones, which take Tab as a tab.
    let enter = |ui: &Ui, id: egui::Id| {
        ui.memory(|m| m.has_focus(id)) && ui.input_mut(|inp| inp.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    };
    let backspace = |ui: &Ui, id: egui::Id| ui.memory(|m| m.has_focus(id)) && ui.input(|inp| inp.key_pressed(egui::Key::Backspace));
    match b.kind {
        Kind::Bullets | Kind::Numbered => {
            let numbered = b.kind == Kind::Numbered;
            let mut items: Vec<String> = b.text.split('\n').map(str::to_string).collect();
            if items.is_empty() {
                items.push(String::new());
            }
            for (line, item) in items.iter_mut().enumerate() {
                let id = text_id(i, line);
                let was_empty = item.is_empty();
                let pressed_enter = enter(ui, id);
                let pressed_back = backspace(ui, id) && was_empty;
                ui.horizontal(|ui| {
                    ui.add_space(10.0 * zoom);
                    let sign = if numbered { format!("{}.", line + 1) } else { "•".to_string() };
                    ui.label(egui::RichText::new(sign).font(font.clone()).color(ink));
                    let edit = egui::TextEdit::multiline(item).desired_rows(1).lock_focus(true);
                    let edit = if own { edit.layouter(&mut laid) } else { edit };
                    let mut out = edit
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .font(font.clone())
                        .text_color(color)
                        .hint_text(tl!("List item"))
                        .desired_width((width - 30.0 * zoom).max(40.0))
                        .show(ui);
                    focus_here(ui, id, &mut out, line);
                    embolden(ui, &out, item);
                    if out.response.has_focus() {
                        app.ui.document.focused = Some(i);
                        if let Some(c) = out.cursor_range {
                            app.ui.document.cursor = (i, line, c.primary.index.0);
                        }
                    }
                });
                if pressed_enter {
                    *act = Some(PageAct::NewItem(i, line));
                } else if pressed_back {
                    *act = Some(PageAct::RemoveItem(i, line));
                }
            }
            b.text = items.join("\n");
        }
        _ => {
            let id = text_id(i, 0);
            let was_empty = b.text.is_empty();
            let pressed_enter = enter(ui, id);
            let pressed_back = backspace(ui, id) && was_empty;
            let hint = match b.kind {
                Kind::Title => tl!("Title"),
                Kind::Heading => tl!("Heading"),
                Kind::Authors => tl!("Authors, then (Shift+Enter) where they are from"),
                Kind::Abstract => tl!("What was asked, what was done, what was found, and what it means"),
                Kind::Keywords => tl!("four to six, with commas between"),
                _ => tl!("Write here"),
            };
            let edit =
                egui::TextEdit::multiline(&mut b.text).desired_rows(1).lock_focus(true).align(egui::Align2([align, egui::Align::Min]));
            let edit = if own { edit.layouter(&mut laid) } else { edit };
            let mut out = edit.id(id).frame(egui::Frame::NONE).font(font).text_color(color).hint_text(hint).desired_width(width).show(ui);
            focus_here(ui, id, &mut out, 0);
            embolden(ui, &out, &b.text);
            if out.response.has_focus() {
                app.ui.document.focused = Some(i);
                app.ui.document.selected = None;
                if let Some(c) = out.cursor_range {
                    app.ui.document.cursor = (i, 0, c.primary.index.0);
                }
            }
            if b.kind == Kind::Title && !paper {
                let r = out.response.rect;
                ui.painter().hline(r.x_range(), r.max.y + 3.0, Stroke::new(1.5, accent));
                ui.add_space(6.0 * zoom);
            }
            if pressed_enter {
                *act = Some(PageAct::NewAfter(i));
            } else if pressed_back && i > 0 {
                *act = Some(PageAct::Remove(i));
            }
        }
    }
}

/// A table, chart, statistics, summary, map, layout page or page break on the page: shown, and
/// its settings when clicked.
#[expect(clippy::too_many_arguments, reason = "a block is drawn from the page, its place on it, and what the page works out")]
fn data_block(
    app: &mut RustGisApp,
    ui: &mut Ui,
    t: &Tokens,
    i: usize,
    b: &mut Block,
    (zoom, content_w): (f32, f32),
    written: &crate::paper::Written,
    act: &mut Option<PageAct>,
) {
    let paper = app.ui.document.paper_look.on;
    let pt = app.ui.document.paper_look.pt * 1.33 * zoom;
    // A figure's or table's title, numbered: over a table, under a figure.
    let title = (paper && matches!(b.kind, Kind::Table | Kind::Chart | Kind::Map)).then(|| {
        let of = |v: &[String]| v.get(i).cloned().unwrap_or_default();
        crate::paper::caption(&of(&written.number), &of(&written.text))
    });
    let titled = |ui: &mut Ui| {
        if let Some(t) = &title {
            let job = crate::paper::job(ui, t, pt * 0.84, Color32::BLACK, 0);
            ui.label(job);
        }
    };
    ui.add_space(6.0);
    let picked = app.ui.document.selected == Some(i);
    let resp = egui::Frame::NONE
        .stroke(if picked { Stroke::new(1.5, Color32::from_rgb(0x3B, 0x82, 0xC4)) } else { Stroke::NONE })
        .inner_margin(egui::Margin::same(if picked { 6 } else { 0 }))
        .corner_radius(4.0)
        .show(ui, |ui| {
            ui.set_width(content_w - if picked { 12.0 } else { 0.0 });
            if picked {
                if paper && b.kind == Kind::Table {
                    let r =
                        ui.add(egui::TextEdit::singleline(&mut b.text).hint_text(tl!("Title of the table")).desired_width(f32::INFINITY));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Title of the table")));
                }
                block_editor(app, ui, t, i, b);
                if paper && matches!(b.kind, Kind::Map | Kind::Chart) {
                    ui.horizontal(|ui| {
                        ui.label(tl!("Width"));
                        for (w, name, tip) in [(85.0, "85 mm", "One column of a journal's page"), (0.0, "Full", "As wide as the text")] {
                            if ui.selectable_label((b.wide - w).abs() < 0.1, tl!(name)).on_hover_text(tl!(tip)).clicked() {
                                b.wide = w;
                            }
                        }
                        ui.add(egui::DragValue::new(&mut b.wide).range(0.0..=250.0).suffix(" mm"));
                    });
                }
                ui.horizontal(|ui| {
                    if ui.small_button(tl!("Done")).clicked() {
                        app.ui.document.selected = None;
                    }
                    if ui.small_button(tl!("Remove")).clicked() {
                        *act = Some(PageAct::Delete(i));
                    }
                    if (b.kind == Kind::Table || b.kind == Kind::Chart || plot_of(b).is_some())
                        && ui
                            .small_button(tl!("Open the Data"))
                            .on_hover_text(tl!("The sheet or layer it is drawn from: a change there shows here"))
                            .clicked()
                    {
                        open_data(app, b);
                    }
                });
            } else {
                if b.kind == Kind::Table {
                    titled(ui);
                }
                match b.kind {
                    Kind::Equation => equation_view(app, ui, b, content_w, pt, written.number.get(i).filter(|_| paper)),
                    Kind::References => references_view(ui, b, written, pt),
                    _ => data_view(app, ui, t, i, b, content_w),
                }
                if b.kind != Kind::Table {
                    titled(ui);
                }
            }
        })
        .response;
    if !picked {
        let r = ui.interact(resp.rect, egui::Id::unique(("document_pick", i)), egui::Sense::click());
        if r.hovered() {
            ui.painter().rect_stroke(
                resp.rect.expand(2.0),
                3.0,
                Stroke::new(1.0, Color32::from_rgb(0x9C, 0xC3, 0xE6)),
                egui::StrokeKind::Outside,
            );
        }
        if r.on_hover_text(tl!("Click to change it")).clicked() {
            app.ui.document.selected = Some(i);
            app.ui.document.focused = Some(i);
        }
    }
    ui.add_space(6.0);
}

/// An equation, its number at the right.
fn equation_view(app: &mut RustGisApp, ui: &mut Ui, b: &Block, content_w: f32, pt: f32, number: Option<&String>) {
    let px = pt * ui.ctx().pixels_per_point();
    let key = format!("{px:.1}|{}", b.text);
    let kept = &mut app.ui.document.equations;
    if kept.len() > 200 {
        kept.clear();
    }
    let made = kept.entry(key).or_insert_with(|| {
        let pm = rustgis_engine::render::equation::picture(&b.text, px, rustgis_engine::map::Rgba::rgb(0, 0, 0))?;
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        Ok(ui.ctx().load_texture("document_equation", img, egui::TextureOptions::LINEAR))
    });
    match made {
        Ok(tex) => {
            let size = tex.size_vec2() / ui.ctx().pixels_per_point();
            let size = size * ((content_w - 60.0) / size.x.max(1.0)).min(1.0);
            let (r, _) = ui.allocate_exact_size(vec2(content_w, size.y + 6.0), egui::Sense::hover());
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(tex.id(), Rect::from_center_size(r.center(), size), uv, Color32::WHITE);
            if let Some(n) = number {
                let (f, _) = crate::paper::face(ui.ctx(), false, false);
                ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, n, egui::FontId::new(pt, f), Color32::BLACK);
            }
        }
        Err(e) => {
            let said = if b.text.trim().is_empty() { tl!("An equation: click to write it").to_string() } else { format!("⚠ {e}") };
            ui.label(RichText::new(said).color(Color32::from_rgb(0xB0, 0x5A, 0x00)));
        }
    }
}

/// The list of the works cited, as it prints.
fn references_view(ui: &mut Ui, b: &Block, written: &crate::paper::Written, pt: f32) {
    use rustgis_engine::map::markup::BOLD;
    let head = if b.text.trim().is_empty() { "References" } else { b.text.trim() };
    let job = crate::paper::job(ui, &format!("{BOLD}{head}{BOLD}"), pt * 1.08, Color32::BLACK, 0);
    ui.label(job);
    if written.list.is_empty() {
        ui.label(RichText::new(tl!("The works you cite are listed here: Paper, References…, then Cite.")).color(Color32::from_gray(120)));
    }
    for (label, entry) in &written.list {
        ui.horizontal_top(|ui| {
            let room = pt * 2.0;
            if let Some(l) = label {
                let (f, _) = crate::paper::face(ui.ctx(), false, false);
                ui.add_sized(
                    vec2(room, pt),
                    egui::Label::new(RichText::new(l).font(egui::FontId::new(pt * 0.92, f)).color(Color32::BLACK)),
                );
            }
            ui.vertical(|ui| {
                let job = crate::paper::job(ui, entry, pt * 0.92, Color32::BLACK, 0);
                ui.label(job);
            });
        });
    }
}

/// A data block as it prints, small.
fn data_view(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, i: usize, b: &Block, content_w: f32) {
    let ctx = context(app);
    // (Its picture isn't copied: a page has many, large.)
    let shown = Block { text: fill(&b.text, &ctx), filter: fill(&b.filter, &ctx), range: fill(&b.range, &ctx), ..light(b) };
    let note = |ui: &mut Ui, e: String| {
        ui.label(RichText::new(format!("⚠ {e}")).color(Color32::from_rgb(0xB0, 0x5A, 0x00)));
    };
    match b.kind {
        Kind::Table => match table_rows(app, &shown) {
            Ok((head, rows)) => page_table(app, ui, &head, &rows, content_w),
            Err(e) => note(ui, e),
        },
        Kind::Stats => match stats_lines(app, &shown) {
            Ok(lines) => {
                for l in lines {
                    ui.label(RichText::new(l).color(Color32::from_gray(40)));
                }
            }
            Err(e) => note(ui, e),
        },
        Kind::Chart => match dashboard::card_bars(app, &chart_card(&shown)) {
            Ok(bars) => {
                if !app.ui.document.paper_look.on {
                    ui.label(RichText::new(chart_title(&shown)).strong().color(Color32::from_gray(40)));
                }
                mini_bars(ui, t, &bars, content_w);
            }
            Err(e) => note(ui, e),
        },
        Kind::Summary => match narrative(app, &shown) {
            Ok(text) => {
                ui.label(RichText::new(text).size(13.0).color(Color32::from_gray(30)));
            }
            Err(e) => note(ui, e),
        },
        Kind::Map => {
            let (none, size) = {
                let p = picture_of(&app.ui.document, b);
                (p.0.is_empty(), p.1)
            };
            if none {
                note(ui, tl!("No map picture yet: Capture the Map.").to_string());
            } else {
                let paper = app.ui.document.paper_look.on;
                let page = app.ui.document.page_mm().0 as f32 - 2.0 * crate::paper::MARGIN as f32;
                let w = if paper && b.wide > 0.0 { content_w * (b.wide as f32 / page).min(1.0) } else { content_w };
                let h = w * size.1.max(1) as f32 / size.0.max(1) as f32;
                if let Some(tex) = thumb(app, ui, i, b) {
                    ui.vertical_centered(|ui| ui.add(egui::Image::new((tex.id(), vec2(w, h)))));
                }
                if !shown.text.trim().is_empty() && !paper {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(&shown.text).italics().size(11.5).color(Color32::from_gray(100)));
                    });
                }
            }
        }
        Kind::Layout => {
            let (r, _) = ui.allocate_exact_size(vec2(content_w, 60.0), egui::Sense::hover());
            ui.painter().rect(r, 4.0, Color32::from_gray(245), Stroke::new(1.0, Color32::from_gray(200)), egui::StrokeKind::Inside);
            let label = if b.layout.is_empty() {
                tl!("Pick a layout.").to_string()
            } else {
                crate::i18n::fmt("Layout page: {name}", &[("name", &b.layout)])
            };
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.0), Color32::from_gray(90));
        }
        Kind::PageBreak => {
            let (r, _) = ui.allocate_exact_size(vec2(content_w, 18.0), egui::Sense::hover());
            let y = r.center().y;
            let mut x = r.min.x;
            while x < r.max.x {
                ui.painter().hline(x..=(x + 6.0).min(r.max.x), y, Stroke::new(1.0, Color32::from_gray(150)));
                x += 10.0;
            }
            let g = ui.painter().layout_no_wrap(tl!("Page Break").to_string(), egui::FontId::proportional(10.5), Color32::from_gray(120));
            let gr = Rect::from_center_size(r.center(), g.size() + vec2(10.0, 2.0));
            ui.painter().rect_filled(gr, 2.0, Color32::WHITE);
            ui.painter().galley(gr.min + vec2(5.0, 1.0), g, Color32::from_gray(120));
        }
        _ => {}
    }
}

/// A block without its picture.
fn light(b: &Block) -> Block {
    Block {
        kind: b.kind,
        text: b.text.clone(),
        level: b.level,
        layer: b.layer.clone(),
        range: b.range.clone(),
        field: b.field.clone(),
        group: b.group.clone(),
        stat: b.stat,
        rows: b.rows,
        image: String::new(),
        size: b.size,
        layout: b.layout.clone(),
        filter: b.filter.clone(),
        look: b.look.clone(),
        map: b.map.clone(),
        legend: b.legend,
        legend_columns: b.legend_columns,
        legend_below: b.legend_below,
        legend_text: b.legend_text,
        tag: b.tag.clone(),
        wide: b.wide,
    }
}

/// Rows of a table shown on the page as it is written; all of them print.
const SHOWN_ROWS: usize = 60;

/// A table as it prints: as wide as the text, its words wrapped in their columns, ruled as
/// journals have it in a paper, shaded otherwise.
fn page_table(app: &RustGisApp, ui: &mut Ui, head: &[String], rows: &[Vec<String>], width: f32) {
    let paper = app.ui.document.paper_look.on;
    let zoom = app.ui.document.shown_zoom;
    let px = if paper { (app.ui.document.paper_look.pt - 2.0).max(7.0) * 1.33 } else { 12.0 } * zoom;
    let (right, shares) = crate::paper::columns(head, rows);
    let all: f64 = shares.iter().sum::<f64>().max(1e-6);
    let widths: Vec<f32> = shares.iter().map(|s| width * (s / all) as f32).collect();
    let pad = 4.5 * zoom;
    let ink = if paper { Color32::BLACK } else { Color32::from_gray(35) };
    let line = |ui: &Ui, y: f32, x: egui::Rangef, wide: f32, c: Color32| {
        ui.painter().hline(x, y, Stroke::new((wide * zoom).max(0.7), c));
    };
    let shown = rows.len().min(SHOWN_ROWS);
    for (k, row) in std::iter::once(head).chain(rows.iter().take(shown).map(Vec::as_slice)).enumerate() {
        let top = k == 0;
        let cells: Vec<std::sync::Arc<egui::Galley>> = widths
            .iter()
            .enumerate()
            .map(|(c, w)| {
                let t = crate::paper::cell_text(row.get(c).map_or("", String::as_str));
                let bold = rustgis_engine::map::markup::BOLD;
                let t = if top { format!("{bold}{t}{bold}") } else { t };
                let mut job = if paper {
                    crate::paper::job(ui, &t, px, ink, 0)
                } else {
                    let font = if top { crate::theme::semibold(px) } else { egui::FontId::proportional(px) };
                    egui::text::LayoutJob::simple(t.replace(bold, ""), font, ink, *w)
                };
                let room = (w - 2.0 * pad).max(8.0);
                job.wrap.max_width = room;
                if right.get(c).copied().unwrap_or(false) {
                    job.halign = egui::Align::RIGHT;
                }
                crate::paper::set_lines(ui.ctx(), job, room, false)
            })
            .collect();
        let high = cells.iter().map(|g| g.size().y).fold(px, f32::max) + pad * if paper { 0.9 } else { 1.3 };
        let old = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        let (r, _) = ui.allocate_exact_size(vec2(width, high), egui::Sense::hover());
        ui.spacing_mut().item_spacing.y = old;
        if !ui.is_rect_visible(r) {
            continue;
        }
        if !paper && (top || k % 2 == 0) {
            ui.painter().rect_filled(r, 0.0, if top { Color32::from_rgb(0xE3, 0xEC, 0xF5) } else { Color32::from_rgb(0xF6, 0xF9, 0xFC) });
        }
        let mut x = r.min.x;
        for (g, (c, w)) in cells.into_iter().zip(widths.iter().enumerate()) {
            let y = r.center().y - g.size().y / 2.0;
            let at = if right.get(c).copied().unwrap_or(false) { x + w - pad } else { x + pad };
            ui.painter().galley(pos2(at, y), g, ink);
            x += w;
        }
        let edge = if paper { Color32::BLACK } else { Color32::from_rgb(0x9D, 0xB4, 0xCB) };
        if top {
            line(ui, r.min.y, r.x_range(), 1.3, edge);
            line(ui, r.max.y, r.x_range(), 0.7, edge);
        }
        if k == shown {
            line(ui, r.max.y, r.x_range(), 1.3, edge);
        }
    }
    if rows.len() > shown {
        let more = crate::i18n::fmt("and {n} more rows", &[("n", &(rows.len() - shown).to_string())]);
        ui.label(RichText::new(more).size(11.0).color(Color32::from_gray(110)));
    }
}

/// A map picture as a texture.
fn thumb(app: &mut RustGisApp, ui: &Ui, i: usize, b: &Block) -> Option<egui::TextureHandle> {
    let key = (i, picture_of(&app.ui.document, b).0.len());
    if !app.ui.document.thumbs.contains_key(&key)
        && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(picture_of(&app.ui.document, b).0)
        && let Ok(im) = image::load_from_memory(&bytes)
    {
        let im = im.thumbnail(1400, 1400).to_rgba8();
        let img = egui::ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw());
        let tex = ui.ctx().load_texture(format!("doc_map_{i}"), img, egui::TextureOptions::LINEAR);
        app.ui.document.thumbs.insert(key, tex);
    }
    app.ui.document.thumbs.get(&key).cloned()
}

/// A block's handle in the margin, shown on hover: move, remove, insert below.
fn handle(ui: &mut Ui, i: usize, rect: Rect, margin: f32, act: &mut Option<PageAct>) {
    // Faint until the pointer is on the block, so the menu keeps its button while open.
    let hovered = ui.rect_contains_pointer(rect.expand2(vec2(margin, 0.0)));
    let r = Rect::from_min_size(pos2(rect.min.x - margin + 4.0, rect.min.y + 2.0), vec2(20.0, 20.0));
    let ink = Color32::from_gray(if hovered { 90 } else { 225 });
    // In a child of its own: placed with `put`, it would move the page's cursor back up to it,
    // and the next block would be written over this one.
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    let resp = child
        .add_sized(r.size(), egui::Button::new(RichText::new("⋮").size(14.0).color(ink)).frame(false))
        .on_hover_text(tl!("Move, remove, or add below"));
    egui::Popup::menu(&resp).show(|ui| {
        if ui.button(tl!("Move Up")).clicked() {
            *act = Some(PageAct::Move(i, -1));
        }
        if ui.button(tl!("Move Down")).clicked() {
            *act = Some(PageAct::Move(i, 1));
        }
        if ui.button(tl!("Remove")).clicked() {
            *act = Some(PageAct::Delete(i));
        }
        ui.separator();
        ui.label(RichText::new(tl!("Add below")).size(11.0).weak());
        for k in Kind::ALL.into_iter().chain(Kind::PAPER) {
            if ui.button(tl!(k.label())).clicked() {
                *act = Some(PageAct::Insert(i, k));
            }
        }
    });
}

fn page_act(app: &mut RustGisApp, a: PageAct) {
    let st = &mut app.ui.document;
    match a {
        PageAct::NewAfter(i) => {
            let at = (i + 1).min(st.blocks.len());
            st.blocks.insert(at, Block::new(Kind::Text));
            st.focus_req = Some((at, 0));
        }
        PageAct::Remove(i) => {
            if i < st.blocks.len() && i > 0 {
                st.blocks.remove(i);
                let prev = (0..i).rev().find(|j| st.blocks.get(*j).is_some_and(|b| is_text(b.kind)));
                st.focus_req = prev.map(|j| {
                    (j, st.blocks.get(j).map_or(0, |b| if is_list(b.kind) { b.text.split('\n').count().saturating_sub(1) } else { 0 }))
                });
            }
        }
        PageAct::NewItem(i, line) => {
            if let Some(b) = st.blocks.get_mut(i) {
                let mut items: Vec<String> = b.text.split('\n').map(str::to_string).collect();
                // Enter on an empty last item ends the list: a paragraph follows.
                if items.get(line).is_some_and(String::is_empty) && line + 1 == items.len() && items.len() > 1 {
                    items.pop();
                    b.text = items.join("\n");
                    let at = (i + 1).min(st.blocks.len());
                    st.blocks.insert(at, Block::new(Kind::Text));
                    st.focus_req = Some((at, 0));
                    return;
                }
                items.insert((line + 1).min(items.len()), String::new());
                b.text = items.join("\n");
                st.focus_req = Some((i, line + 1));
            }
        }
        PageAct::RemoveItem(i, line) => {
            if let Some(b) = st.blocks.get_mut(i) {
                let mut items: Vec<String> = b.text.split('\n').map(str::to_string).collect();
                if items.len() > 1 && line < items.len() {
                    items.remove(line);
                    b.text = items.join("\n");
                    st.focus_req = Some((i, line.saturating_sub(1)));
                } else if i > 0 {
                    st.blocks.remove(i);
                    st.focus_req = Some((i - 1, 0));
                }
            }
        }
        PageAct::Move(i, d) => {
            if d < 0 && i > 0 && i < st.blocks.len() {
                st.blocks.swap(i, i - 1);
            } else if d > 0 && i + 1 < st.blocks.len() {
                st.blocks.swap(i, i + 1);
            }
        }
        PageAct::Delete(i) => {
            if i < st.blocks.len() {
                st.blocks.remove(i);
                st.selected = None;
            }
        }
        PageAct::Insert(i, k) => {
            add(app, k, Some(i));
            let at = i + 1;
            if is_text(k) {
                app.ui.document.focus_req = Some((at, 0));
            } else {
                app.ui.document.selected = Some(at);
            }
        }
        PageAct::Append => {
            let last_text = st.blocks.last().is_some_and(|b| b.kind == Kind::Text && b.text.is_empty());
            if !last_text {
                st.blocks.push(Block::new(Kind::Text));
            }
            st.focus_req = Some((st.blocks.len() - 1, 0));
            st.selected = None;
        }
    }
}

/// The style of the block being written in: Title, Heading 1 or 2, Paragraph or Bullet List.
fn style_menu(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.document;
    let focused = st.focused.filter(|i| st.blocks.get(*i).is_some_and(|b| is_text(b.kind)));
    let label = |b: &Block| match b.kind {
        Kind::Title => tl!("Title").to_string(),
        Kind::Heading if b.level <= 1 => tl!("Heading 1").to_string(),
        Kind::Heading => tl!("Heading 2").to_string(),
        Kind::Bullets | Kind::Numbered | Kind::Authors | Kind::Abstract | Kind::Keywords => tl!(b.kind.label()).to_string(),
        _ => tl!("Paragraph").to_string(),
    };
    let now = focused.and_then(|i| st.blocks.get(i)).map_or_else(|| tl!("Style").to_string(), label);
    ui.add_enabled_ui(focused.is_some(), |ui| {
        egui::ComboBox::from_id_salt("doc_style")
            .selected_text(now)
            .width(110.0)
            .show_ui(ui, |ui| {
                for (kind, level, name) in [
                    (Kind::Title, 1, tl!("Title")),
                    (Kind::Heading, 1, tl!("Heading 1")),
                    (Kind::Heading, 2, tl!("Heading 2")),
                    (Kind::Text, 1, tl!("Paragraph")),
                    (Kind::Bullets, 1, tl!("Bullet List")),
                    (Kind::Numbered, 1, tl!("Numbered List")),
                    (Kind::Authors, 1, tl!("Authors")),
                    (Kind::Abstract, 1, tl!("Abstract")),
                    (Kind::Keywords, 1, tl!("Keywords")),
                ] {
                    if ui.button(name).clicked()
                        && let Some(i) = focused
                        && let Some(b) = st.blocks.get_mut(i)
                    {
                        b.kind = kind;
                        b.level = level;
                        st.focus_req = Some((i, 0));
                    }
                }
            })
            .response
            .on_hover_text(tl!("The style of the text the cursor is in"));
    });
}

/// The font, size, bold, italic, colour and alignment of the text block the cursor is in.
fn look_bar(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.document;
    let focused = st.focused.filter(|i| st.blocks.get(*i).is_some_and(|b| is_text(b.kind)));
    let Some(i) = focused else { return };
    let Some((kind, mut look)) = st.blocks.get(i).map(|b| (b.kind, b.look.clone())) else { return };
    let paper = st.paper_look.on;
    let before = look.clone();
    {
        // In the toolbar's own rows, so it goes on in the next where there is no room.
        ui.spacing_mut().item_spacing.x = 3.0;
        let default = tl!("Default font").to_string();
        let shown = if look.font.is_empty() { default.clone() } else { look.font.clone() };
        egui::ComboBox::from_id_salt("doc_font")
            .selected_text(shown)
            .width(120.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut look.font, String::new(), default.as_str());
                ui.selectable_value(&mut look.font, MONOSPACE.to_string(), MONOSPACE);
                // In the browser the computer's fonts (Times New Roman, Khmer OS and the rest) are
                // listed once the browser is allowed to.
                crate::computerfonts::button(ui);
                if let Some(fams) = rustgis_engine::render::families::installed_now() {
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for f in fams.iter().take(500) {
                            ui.selectable_value(&mut look.font, f.name.clone(), f.name.as_str());
                        }
                    });
                }
            })
            .response
            .on_hover_text(tl!("Font"));
        let size_text = if look.size > 0.0 { format!("{}", look.size) } else { tl!("Size").to_string() };
        egui::ComboBox::from_id_salt("doc_size")
            .selected_text(size_text)
            .width(48.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut look.size, 0.0, tl!("Default"));
                for pt in [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 48.0, 60.0, 72.0] {
                    ui.selectable_value(&mut look.size, pt, format!("{pt}"));
                }
            })
            .response
            .on_hover_text(tl!("Size (points)"));
        ui.toggle_value(&mut look.bold, RichText::new("B").strong()).on_hover_text(tl!("Bold"));
        ui.toggle_value(&mut look.italic, RichText::new("I").italics()).on_hover_text(tl!("Italic"));
        let ink = look.color.map_or(ui.visuals().text_color(), |c| Color32::from_rgb(c[0], c[1], c[2]));
        ui.menu_button(RichText::new("A ▾").color(ink), |ui| {
            ui.horizontal(|ui| {
                if ui.small_button("✕").on_hover_text(tl!("The style's colour")).clicked() {
                    look.color = None;
                    ui.close();
                }
                for c in TEXT_COLORS {
                    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::click());
                    ui.painter().rect(
                        r,
                        2.0,
                        Color32::from_rgb(c[0], c[1], c[2]),
                        Stroke::new(1.0, Color32::GRAY),
                        egui::StrokeKind::Inside,
                    );
                    if resp.clicked() {
                        look.color = Some(c);
                        ui.close();
                    }
                }
            });
        })
        .response
        .on_hover_text(tl!("Text Colour"));
        for (a, tip) in [(0u8, "Align Left"), (1, "Centre"), (2, "Align Right"), (3, "Justify")] {
            // Three lines of text, set as the button sets them.
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), egui::Sense::click());
            let on = look.set(kind, paper) == a;
            if on || resp.hovered() {
                let fill = if on { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.hovered.bg_fill };
                ui.painter().rect_filled(r, 3.0, fill);
            }
            let ink = ui.visuals().text_color();
            let short = if a == 3 { 14.0 } else { 9.0 };
            for (k, w) in [(0, 14.0), (1, short), (2, 14.0), (3, short)] {
                let y = r.min.y + 5.0 + k as f32 * 4.0;
                let x0 = match a {
                    1 => r.center().x - w / 2.0,
                    2 => r.max.x - 5.0 - w,
                    _ => r.min.x + 5.0,
                };
                ui.painter().hline(x0..=x0 + w, y, Stroke::new(1.5, ink));
            }
            if resp.on_hover_text(tl!(tip)).clicked() {
                // Told only where it isn't the style's own.
                look.align = 0;
                if look.set(kind, paper) != a {
                    look.align = if a == 0 { 4 } else { a };
                }
            }
        }
        ui.spacing_mut().item_spacing.x = 6.0;
    }
    if look != before
        && let Some(b) = app.ui.document.blocks.get_mut(i)
    {
        b.look = look;
        app.ui.document.focus_req = Some((i, 0));
    }
}

/// The text colours offered.
const TEXT_COLORS: [[u8; 3]; 10] = [
    [0x22, 0x22, 0x22],
    [0x59, 0x59, 0x59],
    [0x3B, 0x82, 0xC4],
    [0x1F, 0x4E, 0x79],
    [0xC0, 0x00, 0x00],
    [0xE6, 0x73, 0x00],
    [0x00, 0x80, 0x00],
    [0x70, 0x30, 0xA0],
    [0x8B, 0x5A, 0x2B],
    [0xFF, 0xFF, 0xFF],
];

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
        Kind::Authors | Kind::Abstract | Kind::Keywords => {}
        Kind::References => {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut b.text).hint_text("References").desired_width(160.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Heading")));
                if ui.button(tl!("References…")).clicked() {
                    app.ui.document.panel.open = true;
                    app.ui.document.paper_look.on = true;
                }
            });
        }
        Kind::Equation => {
            use rustgis_engine::map::equation::{READY, read};
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(id("equation")).selected_text(tl!("Ready ones")).width(150.0).height(320.0).show_ui(
                    ui,
                    |ui| {
                        for (name, typed, about) in READY {
                            if ui.selectable_label(b.text == typed, name).on_hover_text(about).clicked() {
                                b.text = typed.to_string();
                            }
                        }
                    },
                );
                if let Some((_, _, about)) = READY.iter().find(|r| r.1 == b.text) {
                    ui.label(RichText::new(*about).small().color(t.text_dim));
                }
            });
            let r = ui.add(
                egui::TextEdit::multiline(&mut b.text)
                    .font(egui::TextStyle::Monospace)
                    .hint_text(r"y = \frac{a}{b} + \sqrt{x_i^2}")
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Equation")));
            r.on_hover_text(tl!("As in LaTeX: \\frac{a}{b}, x_i, x^2, \\sqrt{x}, \\sum_{i=1}^{n}, \\alpha, \\bar{x}, \\times"));
            if !b.text.trim().is_empty() && read(&b.text).is_err() {
                equation_view(app, ui, b, 300.0, 16.0, None);
            } else {
                let w = ui.available_width();
                equation_view(app, ui, b, w, 18.0, None);
            }
        }
        Kind::Bullets | Kind::Numbered => {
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
            if !b.layer.is_empty() {
                filter_row(ui, &id("filter"), &mut b.filter);
            }
            let shown = Block { filter: fill(&b.filter, &context(app)), range: fill(&b.range, &context(app)), ..b.clone() };
            match table_rows(app, &shown) {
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
            filter_row(ui, &id("filter"), &mut b.filter);
            let shown = Block { filter: fill(&b.filter, &context(app)), ..b.clone() };
            match stats_lines(app, &shown) {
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
            let pivots: Vec<String> = app.ui.sheet.book.sheets.iter().filter(|s| s.pivot.is_some()).map(|s| s.name.clone()).collect();
            let from_sheet = b.layer.starts_with(SHEET_SOURCE);
            ui.horizontal_wrapped(|ui| {
                let shown = match b.layer.strip_prefix(SHEET_SOURCE) {
                    Some(src) => crate::i18n::fmt("{source} (Spreadsheet)", &[("source", src)]),
                    None => b.layer.clone(),
                };
                egui::ComboBox::from_id_salt(id("layer")).selected_text(shown).width(170.0).show_ui(ui, |ui| {
                    for l in &layers {
                        ui.selectable_value(&mut b.layer, l.clone(), l.as_str());
                    }
                    if !pivots.is_empty() {
                        ui.separator();
                    }
                    for p in &pivots {
                        let v = format!("{SHEET_SOURCE}{p}");
                        ui.selectable_value(&mut b.layer, v, crate::i18n::fmt("{source} (Spreadsheet)", &[("source", p)]))
                            .on_hover_text(tl!("A PivotTable: its chart follows its slicers"));
                    }
                    if ui
                        .selectable_label(from_sheet && !pivots.iter().any(|p| b.layer.ends_with(p.as_str())), tl!("Spreadsheet range"))
                        .clicked()
                    {
                        b.layer = format!("{SHEET_SOURCE}Sheet1!A1:B10");
                    }
                });
                if from_sheet {
                    let mut src = b.layer.strip_prefix(SHEET_SOURCE).unwrap_or_default().to_string();
                    if ui
                        .add(egui::TextEdit::singleline(&mut src).desired_width(140.0))
                        .on_hover_text(tl!("A PivotTable's sheet, or a range of names and numbers"))
                        .changed()
                    {
                        b.layer = format!("{SHEET_SOURCE}{src}");
                    }
                    ui.label(tl!("Bars"));
                    ui.add(egui::DragValue::new(&mut b.rows).range(2..=50));
                    return;
                }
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
            filter_row(ui, &id("filter"), &mut b.filter);
            let shown = Block { filter: fill(&b.filter, &context(app)), ..b.clone() };
            match dashboard::card_bars(app, &chart_card(&shown)) {
                Ok(bars) => {
                    let w = ui.available_width();
                    mini_bars(ui, t, &bars, w);
                }
                Err(e) => {
                    ui.label(RichText::new(e).color(t.text_dim));
                }
            }
        }
        Kind::Map if b.map.starts_with(PLOT_SOURCE) => {
            use rustgis_engine::render::plots::{PALETTES, PlotKind};
            ui.add(egui::TextEdit::singleline(&mut b.text).hint_text(tl!("Caption")).desired_width(f32::INFINITY));
            let mut spec: serde_json::Value = serde_json::from_str(&b.field).unwrap_or_default();
            let kind = spec["kind"].as_str().and_then(PlotKind::parse);
            ui.horizontal_wrapped(|ui| {
                ui.label(tl!("Chart"));
                egui::ComboBox::from_id_salt(id("plot_kind"))
                    .selected_text(kind.map_or("", |k| tl!(k.name())))
                    .width(150.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        // Those its columns can be drawn as.
                        let fits = |k: &PlotKind| k.roles().iter().all(|(r, needed, _)| !needed || !spec[r.name()].is_null());
                        let kinds: Vec<PlotKind> = PlotKind::all().filter(fits).collect();
                        for k in kinds {
                            if ui.selectable_label(kind == Some(k), tl!(k.name())).on_hover_text(tl!(k.what())).clicked() {
                                spec["kind"] = json!(k.id());
                            }
                        }
                    });
                ui.label(tl!("Colours"));
                let now = spec["palette"].as_str().unwrap_or("gallery").to_string();
                egui::ComboBox::from_id_salt(id("plot_palette")).selected_text(now.as_str()).width(90.0).show_ui(ui, |ui| {
                    for (n, _) in PALETTES {
                        if ui.selectable_label(now == n, n).clicked() {
                            spec["palette"] = json!(n);
                        }
                    }
                });
                if let Some(from) = plot_of(b) {
                    let (crate::tablemap::From::Sheet(n) | crate::tablemap::From::Layer(n) | crate::tablemap::From::Table(n)) = from;
                    ui.label(RichText::new(crate::i18n::fmt("Drawn from {name}", &[("name", &n)])).small().color(t.text_dim));
                }
            });
            let size = picture_of(&app.ui.document, b).1;
            if let Some(tex) = thumb(app, ui, i, b) {
                let w = ui.available_width();
                let r = ui
                    .add(egui::Image::new((tex.id(), vec2(w, w * size.1.max(1) as f32 / size.0.max(1) as f32))).sense(egui::Sense::drag()));
                if kind.is_some_and(PlotKind::is_3d) {
                    crate::plotsend::rotate(&r.on_hover_cursor(egui::CursorIcon::Grab), &mut spec);
                }
            }
            if serde_json::from_str(&b.field).ok().as_ref() != Some(&spec) {
                b.field = spec.to_string();
            }
        }
        Kind::Map if b.map == FILE_SOURCE => {
            ui.add(egui::TextEdit::singleline(&mut b.text).hint_text(tl!("Caption")).desired_width(f32::INFINITY));
            if let Some(tex) = thumb(app, ui, i, b) {
                let w = ui.available_width().min(420.0);
                ui.add(egui::Image::new((tex.id(), vec2(w, w * b.size.1.max(1) as f32 / b.size.0.max(1) as f32))));
            }
        }
        Kind::Map => {
            let maps: Vec<String> = app.session.project.maps.iter().map(|m| m.name.clone()).collect();
            let layouts: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).collect();
            let before = (b.map.clone(), b.legend, b.legend_columns, b.legend_below, b.legend_text);
            ui.horizontal(|ui| {
                if maps.len() > 1 || !layouts.is_empty() {
                    let shown = match b.map.strip_prefix(LAYOUT_SOURCE) {
                        _ if b.map.is_empty() => tl!("The map shown").to_string(),
                        Some(l) => crate::i18n::fmt("Layout: {name}", &[("name", l)]),
                        None => b.map.clone(),
                    };
                    egui::ComboBox::from_id_salt(("doc_map_of", i)).selected_text(shown).width(150.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut b.map, String::new(), tl!("The map shown"));
                        for m in &maps {
                            ui.selectable_value(&mut b.map, m.clone(), m.as_str());
                        }
                        if !layouts.is_empty() {
                            ui.separator();
                            ui.label(egui::RichText::new(tl!("Layouts")).small().weak());
                            for l in &layouts {
                                let label = crate::i18n::fmt("Layout: {name}", &[("name", l)]);
                                ui.selectable_value(&mut b.map, format!("{LAYOUT_SOURCE}{l}"), label)
                                    .on_hover_text(tl!("The layout's page as designed, with its legend, scale and grid"));
                            }
                        }
                    });
                }
                let from_layout = b.map.starts_with(LAYOUT_SOURCE);
                if !from_layout {
                    ui.checkbox(&mut b.legend, tl!("Legend")).on_hover_text(tl!("The map's legend beside the picture"));
                }
                if b.legend && !from_layout {
                    let cols = if b.legend_columns == 0 { tl!("Auto").to_string() } else { b.legend_columns.to_string() };
                    ui.label(tl!("Columns"));
                    egui::ComboBox::from_id_salt(("doc_legend_cols", i)).selected_text(cols).width(54.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut b.legend_columns, 0, tl!("Auto"))
                            .on_hover_text(tl!("As many as fill the map's height (or its width, below it)"));
                        for n in 1..=8u8 {
                            ui.selectable_value(&mut b.legend_columns, n, n.to_string());
                        }
                    });
                    ui.selectable_value(&mut b.legend_below, false, tl!("Beside"));
                    ui.selectable_value(&mut b.legend_below, true, tl!("Below"));
                    let pt = if b.legend_text > 0.0 { format!("{} pt", b.legend_text) } else { "9 pt".to_string() };
                    egui::ComboBox::from_id_salt(("doc_legend_pt", i))
                        .selected_text(pt)
                        .width(54.0)
                        .show_ui(ui, |ui| {
                            for p in [6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 14.0] {
                                ui.selectable_value(&mut b.legend_text, if p == 9.0 { 0.0 } else { p }, format!("{p} pt"));
                            }
                        })
                        .response
                        .on_hover_text(tl!("The legend's text size"));
                }
            });
            // A picture already taken is taken again with its new map or legend settings.
            if (!b.image.is_empty() || (b.map.starts_with(LAYOUT_SOURCE) && b.map != before.0))
                && before != (b.map.clone(), b.legend, b.legend_columns, b.legend_below, b.legend_text)
            {
                if let Some(nb) = app.ui.document.blocks.get_mut(i) {
                    (nb.map, nb.legend) = (b.map.clone(), b.legend);
                    (nb.legend_columns, nb.legend_below, nb.legend_text) = (b.legend_columns, b.legend_below, b.legend_text);
                }
                capture(app, i);
                if let Some(nb) = app.ui.document.blocks.get(i) {
                    b.image = nb.image.clone();
                    b.size = nb.size;
                }
            }
            ui.horizontal(|ui| {
                let (take, about) = if b.map.starts_with(LAYOUT_SOURCE) {
                    (tl!("Capture the Layout"), tl!("The layout's page as it is now"))
                } else {
                    (tl!("Capture the Map"), tl!("The map as it is in view now"))
                };
                if ui.button(take).on_hover_text(about).clicked() {
                    // Captured with these settings.
                    if let Some(nb) = app.ui.document.blocks.get_mut(i) {
                        (nb.map, nb.legend) = (b.map.clone(), b.legend);
                        (nb.legend_columns, nb.legend_below, nb.legend_text) = (b.legend_columns, b.legend_below, b.legend_text);
                    }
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
        Kind::Summary => {
            let layers = layer_names(app);
            let fields = field_names(app, &b.layer);
            ui.horizontal_wrapped(|ui| {
                layer_combo(ui, &id("layer"), &mut b.layer, &layers, false);
                ui.label(tl!("Field"));
                field_combo(ui, &id("field"), &mut b.field, &fields, Some(tl!("(count only)")));
                ui.label(tl!("By"));
                field_combo(ui, &id("group"), &mut b.group, &fields, Some("–"));
            });
            ui.add(
                egui::TextEdit::singleline(&mut b.text)
                    .hint_text(tl!("What the features are called (the layer's name)"))
                    .desired_width(f32::INFINITY),
            );
            filter_row(ui, &id("filter"), &mut b.filter);
            let shown = Block { text: fill(&b.text, &context(app)), filter: fill(&b.filter, &context(app)), ..b.clone() };
            match narrative(app, &shown) {
                Ok(text) => {
                    ui.label(RichText::new(text).color(t.text));
                }
                Err(e) => {
                    ui.label(RichText::new(e).color(t.text_dim));
                }
            }
        }
        Kind::PageBreak => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), egui::Sense::hover());
            ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, t.text_dim));
        }
    }
}

/// A block's filter: an expression the features it reads are true of.
fn filter_row(ui: &mut Ui, id: &str, filter: &mut String) {
    ui.horizontal(|ui| {
        ui.label(tl!("Filter"));
        ui.add(egui::TextEdit::singleline(filter).id_salt(id).hint_text("ProvGis = '{ProvGis}'").desired_width(f32::INFINITY))
            .on_hover_text(tl!("Only the features this expression is true of"));
    });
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

fn mini_bars(ui: &mut Ui, t: &Tokens, bars: &[(String, f64)], width: f32) {
    let max = bars.iter().map(|b| b.1).fold(0.0f64, f64::max).max(f64::MIN_POSITIVE);
    // The page's width, not what the row left: the bars as long as the page allows.
    let w = width.clamp(240.0, 560.0);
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

pub(crate) fn file_name(app: &RustGisApp, ext: &str) -> String {
    let t = app.ui.document.title.trim();
    let base = if t.is_empty() { "Document" } else { t };
    format!("{}.{ext}", base.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], " "))
}

pub(crate) fn save(app: &mut RustGisApp, name: &str, ext: &str, label: &str, bytes: Vec<u8>) {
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
    let title = fill(&app.ui.document.title, &context(app));
    let pages = pdf_pages(app)?;
    Ok(rustgis_engine::render::pdf::write(&pages, &title))
}

/// The document's PDF pages.
fn pdf_pages(app: &mut RustGisApp) -> Result<Vec<rustgis_engine::render::pdf::Page>, String> {
    let doc = to_report(app);
    let pages = rustgis_engine::render::report::paginate(&doc);
    let mut out = Vec::with_capacity(pages.len());
    for n in 0..pages.len() {
        let p = &mut app.session.project;
        let (page, _) = rustgis_engine::render::report::pdf_page(&doc, &pages, n, 150.0, &p.layouts, &mut p.maps)?;
        out.push(page);
    }
    Ok(out)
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
        Kind::Summary => match narrative(app, b) {
            Ok(text) => Part::Lines(vec![text]),
            Err(e) => Part::Missing(e),
        },
        Kind::Chart if app.ui.document.paper_look.on => {
            let card = chart_card(b);
            let measured =
                if card.field.is_empty() { tl!("Count").to_string() } else { format!("{} of {}", card.stat.label(), card.field) };
            match dashboard::card_bars(app, &card).and_then(|bars| crate::paper::bars_picture(b, &bars, &measured)) {
                Ok((png, w, h)) => Part::Picture(png, w, h),
                Err(e) => Part::Missing(e),
            }
        }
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
    let doc = RDoc { title: String::new(), width: w, height: h, blocks: vec![block], paper: None };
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

// ---------------------------------------------------------------------------------------------
// Automatic reports: placeholders, written summaries, and one section a feature (an atlas).

/// A report made for each feature of a layer: a section (or a file) a province, a district…
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Atlas {
    pub on: bool,
    /// The layer whose features the report goes through.
    pub layer: String,
    /// The field naming each feature (its section, its file).
    pub name: String,
    /// Only the selected features.
    #[serde(default)]
    pub selected: bool,
    /// A file a feature (in a .zip), not one file.
    #[serde(default)]
    pub split: bool,
    /// Word files, not PDF.
    #[serde(default)]
    pub word: bool,
}

/// An automatic report being made, a feature a frame (the window stays free, Cancel stops it).
pub struct Run {
    rows: Vec<usize>,
    next: usize,
    pages: Vec<rustgis_engine::render::pdf::Page>,
    word: Option<crate::docx::Writer>,
    files: Vec<(String, Vec<u8>)>,
    /// What the run changes, put back when it ends: the view, the selections, the map pictures.
    camera: rustgis_engine::map::Camera,
    selections: Vec<(u32, Vec<usize>)>,
    pictures: Vec<(usize, String, (u32, u32))>,
}

/// How far this device's clock is ahead of UTC, in minutes: told by the browser; UTC elsewhere.
static AHEAD: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Tells how far this device's clock is ahead of UTC, in minutes (Cambodia: 420).
pub fn set_clock_ahead(minutes: i64) {
    AHEAD.store(minutes.clamp(-1440, 1440), std::sync::atomic::Ordering::Relaxed);
}

/// The seconds since 1970 by this device's clock.
fn clock() -> u64 {
    let secs = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    secs.saturating_add_signed(AHEAD.load(std::sync::atomic::Ordering::Relaxed) * 60)
}

/// The date and time now, as 2026-12-20T08:30:00.
pub(crate) fn now() -> String {
    let s = clock() % 86_400;
    format!("{}T{:02}:{:02}:{:02}", today(), s / 3600, s / 60 % 60, s % 60)
}

/// Today's date, as 2026-12-20 (from this device's clock).
pub(crate) fn today() -> String {
    let secs = clock();
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The words a placeholder stands for: `{date}`, and in an automatic report the feature's
/// fields (`{PROVINCE}`) and `{name}`, its name. The preview shows the first feature's.
fn context(app: &RustGisApp) -> Vec<(String, String)> {
    let mut ctx = vec![("date".to_string(), today())];
    let st = &app.ui.document;
    if !st.atlas.on {
        return ctx;
    }
    let Some(l) = app.session.map().layers.iter().find(|l| l.name == st.atlas.layer) else { return ctx };
    let row = st.current.or_else(|| atlas_rows(app).first().copied());
    let Some(row) = row.filter(|r| *r < l.dataset.features.len()) else { return ctx };
    for (i, f) in l.dataset.fields.iter().enumerate() {
        let v = l.dataset.features.value(row, i).to_string();
        if f.name == st.atlas.name {
            ctx.push(("name".to_string(), v.clone()));
        }
        ctx.push((f.name.clone(), v));
    }
    ctx
}

/// `s` with its placeholders filled in.
fn fill(s: &str, ctx: &[(String, String)]) -> String {
    if !s.contains('{') {
        return s.to_string();
    }
    let mut out = s.to_string();
    for (k, v) in ctx {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// The blocks with their placeholders filled in (text, captions, filters, ranges), and their
/// charts as last drawn.
pub(crate) fn resolved_blocks(app: &RustGisApp) -> Vec<Block> {
    filled_blocks(app, true)
}

fn filled_blocks(app: &RustGisApp, pictures: bool) -> Vec<Block> {
    let ctx = context(app);
    let st = &app.ui.document;
    st.blocks
        .iter()
        .map(|b| {
            let mut one = Block { text: fill(&b.text, &ctx), filter: fill(&b.filter, &ctx), range: fill(&b.range, &ctx), ..light(b) };
            if pictures {
                let (image, size) = picture_of(st, b);
                (one.image, one.size) = (image.to_string(), size);
            }
            one
        })
        .collect()
}

/// Draws the charts whose data changed, before the document is written to a file.
pub(crate) fn ready(app: &mut RustGisApp) {
    draw_live(app, true);
}

/// The features an automatic report goes through: the selected ones, or all.
fn atlas_rows(app: &RustGisApp) -> Vec<usize> {
    let a = &app.ui.document.atlas;
    let Some(l) = app.session.map().layers.iter().find(|l| l.name == a.layer) else { return Vec::new() };
    let mut rows: Vec<usize> = if a.selected { l.selection.clone() } else { (0..l.dataset.features.len()).collect() };
    rows.truncate(MAX_SECTIONS);
    rows
}

/// Features an automatic report goes through at most.
const MAX_SECTIONS: usize = 2000;

/// A summary written from the data: how many features, the field's total, average and range,
/// and the largest groups with their shares.
pub(crate) fn narrative(app: &mut RustGisApp, b: &Block) -> Result<String, String> {
    let base =
        Card { field: b.field.clone(), group: b.group.clone(), filter: b.filter.clone(), ..Card::new(dashboard::Kind::Number, &b.layer) };
    let n = dashboard::card_number(app, &Card { stat: Stat::Count, ..base.clone() })?;
    let what = if b.text.trim().is_empty() { b.layer.clone() } else { b.text.trim().to_string() };
    let mut s = crate::i18n::fmt("{what} has {n} features.", &[("what", &what), ("n", &dashboard::nice(n))]);
    if !b.field.is_empty() && n > 0.0 {
        let get = |app: &mut RustGisApp, stat| dashboard::card_number(app, &Card { stat, ..base.clone() });
        let (sum, mean, lo, hi) = (get(app, Stat::Sum)?, get(app, Stat::Mean)?, get(app, Stat::Min)?, get(app, Stat::Max)?);
        s.push(' ');
        s.push_str(&crate::i18n::fmt(
            "The total {field} is {sum}, an average of {mean}, from {min} to {max}.",
            &[
                ("field", &b.field),
                ("sum", &dashboard::nice(sum)),
                ("mean", &dashboard::nice(mean)),
                ("min", &dashboard::nice(lo)),
                ("max", &dashboard::nice(hi)),
            ],
        ));
    }
    if !b.group.is_empty() {
        let stat = if b.field.is_empty() { Stat::Count } else { Stat::Sum };
        let bars = dashboard::card_bars(app, &Card { kind: dashboard::Kind::Bar, stat, top: 50, ..base.clone() })?;
        let total: f64 = bars.iter().map(|x| x.1).sum();
        if let Some((top, v)) = bars.first()
            && total > 0.0
        {
            let pct = format!("{:.1}", v / total * 100.0);
            s.push(' ');
            s.push_str(&crate::i18n::fmt(
                "The largest {group} is {top} with {value} ({pct}% of the total).",
                &[("group", &b.group), ("top", top), ("value", &dashboard::nice(*v)), ("pct", &pct)],
            ));
            let next: Vec<&str> = bars.iter().skip(1).take(2).map(|x| x.0.as_str()).filter(|x| *x != tl!("Other")).collect();
            if !next.is_empty() {
                s.push(' ');
                s.push_str(&crate::i18n::fmt("Next come {names}.", &[("names", &next.join(", "))]));
            }
        }
    }
    Ok(s)
}

/// Starts an automatic report: a section (or a file) for each feature.
fn start(app: &mut RustGisApp) {
    let rows = atlas_rows(app);
    if rows.is_empty() {
        let e = if app.ui.document.atlas.selected {
            tl!("No features are selected in that layer.")
        } else {
            tl!("Pick a layer with features.")
        };
        return app.session.notify(e.to_string(), true);
    }
    let selections = app.session.map().layers.iter().map(|l| (l.id, l.selection.clone())).collect();
    let pictures =
        app.ui.document.blocks.iter().enumerate().filter(|(_, b)| b.kind == Kind::Map).map(|(i, b)| (i, b.image.clone(), b.size)).collect();
    let word = app.ui.document.atlas.word && !app.ui.document.atlas.split;
    app.ui.document.run = Some(Run {
        rows,
        next: 0,
        pages: Vec::new(),
        word: word.then(crate::docx::Writer::default),
        files: Vec::new(),
        camera: app.session.map().camera,
        selections,
        pictures,
    });
}

/// Makes the next feature's section: the feature selected and zoomed to, the map pictures taken
/// again, the document drawn with its fields filled in.
fn step(app: &mut RustGisApp) {
    let Some(mut run) = app.ui.document.run.take() else { return };
    let Some(&row) = run.rows.get(run.next) else { return finish(app, run, false) };
    let atlas = app.ui.document.atlas.clone();
    let Some(layer_id) = app.session.map().layers.iter().find(|l| l.name == atlas.layer).map(|l| l.id) else {
        app.session.notify(crate::i18n::fmt("{name} is no longer in the map.", &[("name", &atlas.layer)]), true);
        return finish(app, run, true);
    };
    for l in &mut app.session.map_mut().layers {
        l.selection = if l.id == layer_id { vec![row] } else { Vec::new() };
    }
    let _ = app.run("select.zoomTo", json!({}));
    app.ui.document.current = Some(row);
    let maps: Vec<usize> = app.ui.document.blocks.iter().enumerate().filter(|(_, b)| b.kind == Kind::Map).map(|(i, _)| i).collect();
    for i in maps {
        capture(app, i);
    }
    let name = context(app).into_iter().find(|(k, _)| k == "name").map(|(_, v)| v).unwrap_or_else(|| format!("{}", row + 1));
    let made = if atlas.split {
        let file = format!(
            "{:03} {}.{}",
            run.next + 1,
            name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], " "),
            if atlas.word { "docx" } else { "pdf" }
        );
        let bytes = if atlas.word { crate::docx::document(app) } else { pdf_bytes(app) };
        bytes.map(|b| run.files.push((file, b)))
    } else if let Some(w) = run.word.as_mut() {
        if run.next > 0 {
            w.page_break();
        }
        let blocks = resolved_blocks(app);
        w.add(app, &blocks);
        Ok(())
    } else {
        pdf_pages(app).map(|p| run.pages.extend(p))
    };
    if let Err(e) = made {
        app.session.notify(crate::i18n::fmt("{name}: {e}", &[("name", &name), ("e", &e)]), true);
    }
    run.next += 1;
    app.ui.document.run = Some(run);
}

/// Ends the run: what it made saved (unless cancelled), and the view, selections and map
/// pictures put back.
fn finish(app: &mut RustGisApp, run: Run, cancelled: bool) {
    let Run { rows, next, pages, word, files, camera, selections, pictures } = run;
    app.session.map_mut().camera = camera;
    for l in &mut app.session.map_mut().layers {
        if let Some((_, sel)) = selections.iter().find(|(id, _)| *id == l.id) {
            l.selection = sel.clone();
        }
    }
    for (i, image, size) in pictures {
        if let Some(b) = app.ui.document.blocks.get_mut(i) {
            b.image = image;
            b.size = size;
        }
    }
    app.ui.document.current = None;
    if cancelled || next == 0 {
        return;
    }
    let made = next.min(rows.len()).to_string();
    let title = app.ui.document.title.clone();
    if !files.is_empty() {
        match rustgis_engine::data::zip::write(&files) {
            Ok(zip) => {
                let name = file_name(app, "zip");
                save(app, &name, "zip", "Zip", zip);
            }
            Err(e) => app.session.notify(e, true),
        }
    } else if let Some(w) = word {
        match w.finish(app) {
            Ok(bytes) => {
                let name = file_name(app, "docx");
                save(app, &name, "docx", "Word", bytes);
            }
            Err(e) => app.session.notify(e, true),
        }
    } else if !pages.is_empty() {
        let bytes = rustgis_engine::render::pdf::write(&pages, &title);
        let name = file_name(app, "pdf");
        save(app, &name, "pdf", "PDF", bytes);
    }
    app.session.notify(crate::i18n::fmt("The report was made for {n} features.", &[("n", &made)]), false);
}

/// The automatic report's settings, and while one is made, its progress and Cancel.
fn atlas_bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    if let Some(run) = &app.ui.document.run {
        let (done, all) = (run.next, run.rows.len());
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.add(
                egui::ProgressBar::new(done as f32 / all.max(1) as f32)
                    .desired_width(260.0)
                    .text(crate::i18n::fmt("{done} of {all} features", &[("done", &done.to_string()), ("all", &all.to_string())])),
            );
            cancel = ui.button(tl!("Cancel")).clicked();
        });
        if cancel && let Some(run) = app.ui.document.run.take() {
            finish(app, run, true);
        }
        return;
    }
    let layers = layer_names(app);
    let default_layer = report_layer(app).and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
    let atlas_layer = if app.ui.document.atlas.layer.is_empty() {
        default_layer.clone().unwrap_or_default()
    } else {
        app.ui.document.atlas.layer.clone()
    };
    let fields = field_names(app, &atlas_layer);
    // The name field: a text field with "name" in it, else the first text field.
    let default_name = app.session.map().layers.iter().find(|l| l.name == atlas_layer).and_then(|l| {
        let text: Vec<&str> = l.dataset.fields.iter().filter(|f| !f.ty.is_numeric()).map(|f| f.name.as_str()).collect();
        text.iter().find(|n| n.to_ascii_lowercase().contains("name")).or(text.first()).map(|n| n.to_string())
    });
    let a = &mut app.ui.document.atlas;
    let mut go = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let was = a.on;
        ui.checkbox(&mut a.on, tl!("A report for each feature of"))
            .on_hover_text(tl!("Each feature in turn: its section, the map zoomed to it, its fields in {FIELD} and {name}"));
        if !a.on {
            return;
        }
        if !was && a.layer.is_empty() {
            a.layer = default_layer.clone().unwrap_or_default();
        }
        if a.name.is_empty() || !fields.contains(&a.name) {
            a.name = default_name.clone().unwrap_or_default();
        }
        layer_combo(ui, "doc_atlas_layer", &mut a.layer, &layers, false);
        ui.label(tl!("named by"));
        field_combo(ui, "doc_atlas_name", &mut a.name, &fields, None);
        ui.checkbox(&mut a.selected, tl!("Selected only"));
        ui.checkbox(&mut a.split, tl!("A file each")).on_hover_text(tl!("A file for each feature, in a .zip"));
        egui::ComboBox::from_id_salt("doc_atlas_format").selected_text(if a.word { "Word" } else { "PDF" }).width(64.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut a.word, false, "PDF");
            ui.selectable_value(&mut a.word, true, "Word");
        });
        go = ui.button(RichText::new(tl!("Make the Reports")).strong()).clicked();
    });
    if a.on {
        ui.label(
            RichText::new(tl!("In any text or filter, {name}, {date} and {FIELD} stand for the feature's values."))
                .size(11.0)
                .color(t.text_dim),
        );
    }
    if go {
        start(app);
    }
}

/// The project's setting key for the Document.
pub(crate) const KEY: &str = "document";

/// Keeps the Document with the project (when saved); an empty one isn't kept.
pub fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) => {
            if settings.get(KEY) != Some(&v) {
                settings.insert(KEY.to_string(), v);
            }
        }
    }
}

/// What the project keeps of it when saved (none when empty).
pub(crate) fn kept(app: &RustGisApp) -> Option<serde_json::Value> {
    let st = &app.ui.document;
    if st.blocks.is_empty() && st.title.trim().is_empty() {
        return None;
    }
    // Its charts as last drawn: a version that can't draw them shows them so.
    let blocks: Vec<Block> = st
        .blocks
        .iter()
        .map(|b| {
            let (image, size) = picture_of(st, b);
            Block { image: image.to_string(), size, ..light(b) }
        })
        .collect();
    Some(
        json!({"title": st.title, "paper": st.paper, "landscape": st.landscape, "blocks": blocks, "atlas": st.atlas, "look": st.paper_look}),
    )
}

/// The Document the project now open kept (an empty one if none).
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let blocks = serde_json::from_value::<Vec<Block>>(v["blocks"].clone()).unwrap_or_default();
    let paper = serde_json::from_value::<Paper>(v["paper"].clone()).unwrap_or(Paper::A4);
    let atlas = serde_json::from_value::<Atlas>(v["atlas"].clone()).unwrap_or_default();
    app.ui.document = State {
        title: v["title"].as_str().unwrap_or_default().to_string(),
        paper,
        landscape: v["landscape"].as_bool().unwrap_or(false),
        blocks,
        atlas,
        paper_look: serde_json::from_value(v["look"].clone()).unwrap_or_default(),
        ..State::default()
    };
    // Kept back as this version writes it: an older project's isn't taken for a change.
    keep_in_project(app);
    app.ui.doc_tabs.forget_unsaved();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_document_undoes_its_own_changes_and_keeps_indents() {
        let mut st = State::default();
        st.track(0.0);
        st.blocks.push(Block { text: "first".into(), ..Block::new(Kind::Text) });
        st.track(2.0);
        st.blocks[0].text = "first, changed".into();
        st.track(4.0);
        assert!(st.can_undo(false));
        assert!(st.undo(false));
        assert_eq!(st.blocks[0].text, "first");
        assert!(st.undo(false));
        assert!(st.blocks.is_empty());
        assert!(st.undo(true));
        assert_eq!(st.blocks.len(), 1);
        assert_eq!(keep_spaces("\tA  b"), "\u{a0}\u{a0}\u{a0}\u{a0}A \u{a0}b");
    }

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
        // A report for each feature: placeholders filled in, a section each.
        let layer = app
            .session
            .map()
            .layers
            .iter()
            .find(|l| l.id == id.unwrap_or(0))
            .map(|l| (l.name.clone(), l.dataset.fields.first().map(|f| f.name.clone()).unwrap_or_default(), l.dataset.features.len()));
        let (layer, field, n) = layer.unwrap_or_default();
        app.ui.document.blocks.push(Block { text: format!("Area: {{{field}}} on {{date}}"), ..Block::new(Kind::Heading) });
        app.ui.document.blocks.push(Block { layer: layer.clone(), ..Block::new(Kind::Summary) });
        app.ui.document.atlas = Atlas { on: true, layer: layer.clone(), name: field.clone(), ..Atlas::default() };
        let filled = resolved_blocks(&app);
        assert!(filled.iter().any(|b| b.text.starts_with("Area: ") && !b.text.contains('{')), "{filled:?}");
        let doc = to_report(&mut app);
        assert!(doc.blocks.iter().any(|b| matches!(b, RBlock::Text(t) if t.contains(&dashboard::nice(n as f64)))), "{:?}", doc.blocks);
        app.ui.document.atlas.selected = true;
        for l in &mut app.session.map_mut().layers {
            if l.name == layer {
                l.selection = vec![0, 1];
            }
        }
        start(&mut app);
        while app.ui.document.run.is_some() {
            step(&mut app);
        }
        assert!(
            app.session.map().layers.iter().find(|l| l.name == layer).is_some_and(|l| l.selection == vec![0, 1]),
            "the selection is put back"
        );
        assert!(app.ui.document.current.is_none());
        keep_in_project(&mut app);
        let blocks = app.ui.document.blocks.clone();
        app.ui.document = State::default();
        follow_project(&mut app);
        assert_eq!(app.ui.document.blocks, blocks);
        assert!(app.ui.document.atlas.on);
        assert_eq!(today().len(), 10);
        assert_eq!(fill("{a} and {b}", &[("a".into(), "1".into())]), "1 and {b}");
    }

    #[test]
    fn a_map_picture_can_be_a_layouts_page() {
        let mut app = RustGisApp::with_sample();
        let mut l = rustgis_engine::map::layout::Layout::new("Poster", 120.0, 80.0);
        let (name, c) = (app.session.map().name.clone(), app.session.map().camera.center);
        let frame = serde_json::json!({"MapFrame": {"map": name, "center": {"x": c.x, "y": c.y}, "scale": 5_000_000}});
        let frame = serde_json::from_value::<rustgis_engine::map::layout::ElementKind>(frame);
        assert!(frame.is_ok(), "{frame:?}");
        if let Ok(frame) = frame {
            l.add("Frame", (5.0, 5.0, 110.0, 70.0), frame);
        }
        app.session.project.layouts.push(l);
        app.ui.document.blocks = vec![Block { map: format!("{LAYOUT_SOURCE}Poster"), ..Block::new(Kind::Map) }];
        capture(&mut app, 0);
        let (w, h) = app.ui.document.blocks[0].size;
        // 120 x 80 mm at 150 dpi.
        assert!(w > 600 && h > 400 && w > h, "{w} x {h}");
        app.ui.document.blocks[0].map = format!("{LAYOUT_SOURCE}Nothing");
        app.ui.document.blocks[0].image.clear();
        capture(&mut app, 0);
        assert!(app.ui.document.blocks[0].image.is_empty());
    }

    #[test]
    fn a_map_picture_takes_its_legend_and_a_chart_reads_a_pivot() {
        let mut app = RustGisApp::with_sample();
        app.ui.document.blocks = vec![Block::new(Kind::Map)];
        capture(&mut app, 0);
        let plain = app.ui.document.blocks[0].size;
        assert!(plain.0 > 0, "captured");
        app.ui.document.blocks[0].legend = true;
        capture(&mut app, 0);
        let with = app.ui.document.blocks[0].size;
        assert!(with.0 > plain.0, "the legend beside the map: {plain:?} then {with:?}");
        assert_eq!(with.1.max(plain.1), with.1);
        app.ui.document.blocks[0].legend_below = true;
        app.ui.document.blocks[0].legend_columns = 3;
        capture(&mut app, 0);
        let under = app.ui.document.blocks[0].size;
        assert!(under.1 > plain.1, "the legend under the map: {plain:?} then {under:?}");
        // A chart of a PivotTable.
        let rows: Vec<Vec<String>> =
            [["Province", "Pop"], ["A", "1"], ["B", "3"]].iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect();
        app.ui.sheet.book.edit_sheets(|sheets, _| *sheets = vec![crate::sheet::Sheet::from_rows("Data", &rows)]);
        let at = crate::pivot::insert(&mut app.ui.sheet.book, 0).unwrap_or(0);
        let name = app.ui.sheet.book.sheets[at].name.clone();
        let chart = Block { layer: format!("{SHEET_SOURCE}{name}"), ..Block::new(Kind::Chart) };
        let bars = dashboard::card_bars(&mut app, &chart_card(&chart)).unwrap_or_default();
        assert_eq!(bars.len(), 2, "{bars:?}");
    }
}
