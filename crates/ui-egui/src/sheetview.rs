//! The Spreadsheet document tab ([`crate::doctabs::Doc::Spreadsheet`]): a grid of cells with a
//! formula bar, sheets along the bottom, and the selection's sum, average and count. A layer's
//! attributes load into a sheet; a sheet saves as a new layer (points where it has coordinate
//! columns) or as a CSV file. The workbook is kept with the project.
//!
//! Keys while the grid has focus: the arrows (Shift to select), Enter and Tab to move, typing or
//! F2 to edit, Delete to clear, Ctrl+C, Ctrl+X and Ctrl+V (with Excel and other spreadsheets
//! too, as tab-separated text), Ctrl+Z and Ctrl+Y, Ctrl+A.

use egui::{Align2, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::layout::CellsShow;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::doctabs::{self, Doc};
use crate::sheet::{self, Book, Pos, V};
use crate::theme::Tokens;

const ROW_H: f32 = 22.0;
const HEAD_H: f32 = 22.0;
const ROW_HEAD_W: f32 = 46.0;
const COL_W: f32 = 96.0;
const MAX_COLS: u32 = 16_384;
const MAX_ROWS: u32 = 1_048_576;

/// The text being typed into a cell, in the cell itself or the formula bar.
struct Edit {
    text: String,
    in_cell: bool,
    /// Just started: the box takes the focus, its cursor at the end.
    fresh: bool,
    /// Started by typing over the cell (Excel's Enter mode): the arrows end it and move, as
    /// Enter does. Started with F2 or a double-click, Left and Right move in the text.
    typed: bool,
}

/// A key or clipboard action on the grid, taken before the app's own shortcuts.
enum Act {
    Move(i32, i32, bool),
    Clear,
    EditCell,
    Type(String),
    Undo,
    Redo,
    Copy,
    Cut,
    Paste(String),
    All,
    Collapse,
    Find,
    /// To the edge of the data in a direction (Shift: selecting).
    Edge(i32, i32, bool),
    /// To A1, or (true) to the last filled cell.
    Corner(bool),
    /// To column A of the row.
    LineStart,
}

/// The rows Page Up and Page Down move.
const PAGE: i32 = 20;

/// Cells a survey's cleaning marks: whether changed since collected, and what is said of each.
type Marked = std::collections::HashMap<Pos, (bool, String)>;

/// The Spreadsheet's workbook and where the user is in it.
#[derive(Default)]
pub struct State {
    /// The sheets' tabs: whether some are out of sight at each side, and what they last followed.
    tabs_more: (bool, bool),
    tabs_at: (usize, usize),
    pub book: Book,
    /// The cells a survey's cleaning marks, for a sheet, its generation and the project's state.
    marked: Option<((usize, u64, u64, u64), std::rc::Rc<Marked>)>,
    /// Sheets renamed since the layouts' cells last looked: the old name and the new.
    pub(crate) renamed: Vec<(String, String)>,
    /// The active cell, and the selection's other corner.
    cur: Pos,
    end: Pos,
    edit: Option<Edit>,
    acts: Vec<Act>,
    /// The grid had the keyboard last frame.
    focused: bool,
    want_focus: bool,
    scroll_to: bool,
    /// Cells being selected by dragging.
    dragging: bool,
    /// A column's width being dragged: the column, its width and the pointer's x at the start.
    resize: Option<(u32, f32, f32)>,
    /// A row's height being dragged, the same way.
    resize_row: Option<(u32, f32, f32)>,
    /// The rows higher or lower than the rest, worked out for a sheet as it is.
    tall: Option<(TallKey, std::rc::Rc<Tall>)>,
    renaming: Option<(usize, String)>,
    /// The fill handle being dragged, and the far corner and direction (down) it would fill.
    fill_drag: bool,
    fill_to: Option<(Pos, bool)>,
    /// The cells last copied: their text on the clipboard, what they held and where, so pasting
    /// them here keeps their formulas, moved as spreadsheets move them.
    clip: Option<(String, Vec<Vec<String>>, Pos)>,
    /// The Data Tools of a sheet linked to a layer, acting on the layer itself.
    pub tools: crate::table::datatools::State,
    /// What a right-click menu was opened on, and the menu item chosen (done after the grid).
    target: Target,
    menu: Option<Menu>,
    /// The rows the filter shows: worked out for a sheet at a generation, with its last row.
    vis: Option<(usize, u64, u32, Option<Vec<u32>>)>,
    /// A filter's list open: its column, where, the text searched for, and its values.
    filter_pop: Option<FilterPop>,
    /// The PivotTable Fields panel hidden.
    hide_fields: bool,
    /// The PivotTable shown is built again before it is drawn.
    refresh_pivot: bool,
    /// Slicers' values, by source sheet and field, at a generation.
    slicer_values: std::collections::HashMap<(String, String), (u64, Vec<(String, usize)>)>,
    /// The number range of each conditional format, for a sheet at a generation.
    rule_spans: ((usize, u64), Vec<Option<(f64, f64)>>),
    /// The Find and Replace bar, when open.
    find: Option<Find>,
    /// What a Highlight rule compares with, and a drop-down list's values, as typed.
    rule_value: String,
    list_text: String,
}

/// Find and Replace: what is looked for, what replaces it, and whether case matters.
#[derive(Default)]
struct Find {
    text: String,
    with: String,
    case: bool,
    /// Its box takes the keyboard when it opens.
    fresh: bool,
}

/// What the rows' heights depend on: the sheet, its generation, its rows shown and what is set.
type TallKey = (usize, u64, u32, u64);

/// Rows of another height than [`ROW_H`]: their place among the rows shown, the room the ones
/// before them take beyond the usual, and their height; in order.
#[derive(Default)]
struct Tall(Vec<(u32, f32, f32)>);

impl Tall {
    /// Where the row shown at `d` begins, below the header.
    fn top(&self, d: u32) -> f32 {
        let i = self.0.partition_point(|t| t.0 < d);
        let more = i.checked_sub(1).and_then(|i| self.0.get(i)).map_or(0.0, |t| t.1 + t.2 - ROW_H);
        d as f32 * ROW_H + more
    }

    /// The row shown at `y` below the header.
    fn at(&self, y: f32) -> u32 {
        let i = self.0.partition_point(|t| t.0 as f32 * ROW_H + t.1 <= y);
        let Some(t) = i.checked_sub(1).and_then(|i| self.0.get(i)) else { return (y / ROW_H).floor().max(0.0) as u32 };
        let past = y - (t.0 as f32 * ROW_H + t.1 + t.2);
        if past < 0.0 { t.0 } else { t.0 + 1 + (past / ROW_H).floor() as u32 }
    }
}

/// The height of `lines` lines of a cell's text.
fn lines_h(lines: usize) -> f32 {
    ROW_H + lines.saturating_sub(1) as f32 * 16.0
}

/// A filter list's column that is a drop-down list's values instead.
const LIST_POP: u32 = u32::MAX;

/// Where a right-click landed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Target {
    #[default]
    Cell,
    Column,
    Row,
}

/// A right-click menu's item.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Menu {
    PasteValues,
    InsertRows(bool),
    InsertColumns(bool),
    DeleteRows,
    DeleteColumns,
    ClearContents,
    ClearFormat,
    Sort(bool),
    FilterBy,
    FilterToggle,
    ClearColumnFilter,
    ClearFilters,
    AutoFit,
    FitRows,
    Pivot,
    Chart(crate::dashboard::Kind),
    /// Onto a Map Layout, as a table or chart.
    Layout(CellsShow),
}

/// A filter's list of values.
struct FilterPop {
    col: u32,
    at: egui::Pos2,
    search: String,
    values: Vec<(String, usize)>,
    /// Opened this frame: the click that opened it doesn't close it.
    fresh: bool,
}

/// Rows in view with a filter on: display position ↔ sheet row.
struct Rows<'a> {
    vis: Option<&'a [u32]>,
    /// One past the last row the filter looked at; rows from here on all show.
    ext: u32,
}

impl Rows<'_> {
    /// The sheet row at display position `d`.
    fn row(&self, d: u32) -> u32 {
        match self.vis {
            None => d,
            Some(v) => v.get(d as usize).copied().unwrap_or_else(|| self.ext + d.saturating_sub(v.len() as u32)),
        }
    }

    /// Where sheet row `r` shows (a hidden row: where the next one shown is).
    fn disp(&self, r: u32) -> u32 {
        match self.vis {
            None => r,
            Some(v) if r >= self.ext => v.len() as u32 + (r - self.ext),
            Some(v) => v.partition_point(|x| *x < r) as u32,
        }
    }

    fn hidden(&self, r: u32) -> bool {
        self.vis.is_some_and(|v| r < self.ext && v.binary_search(&r).is_err())
    }
}

impl State {
    pub(crate) fn range(&self) -> (Pos, Pos) {
        ((self.cur.0.min(self.end.0), self.cur.1.min(self.end.1)), (self.cur.0.max(self.end.0), self.cur.1.max(self.end.1)))
    }

    fn select(&mut self, p: Pos) {
        self.cur = p;
        self.end = p;
    }
}

fn clamp(v: i64, max: u32) -> u32 {
    v.clamp(0, i64::from(max) - 1) as u32
}

/// Takes the grid's keys and clipboard events before the app's shortcuts see them, while the
/// grid has the keyboard (none while a text box has it: it keeps its own).
pub fn shortcuts(app: &mut RustGisApp, ctx: &egui::Context) {
    if !doctabs::works(app, Doc::Spreadsheet) || !app.ui.sheet.focused || ctx.text_edit_focused() {
        return;
    }
    let mut acts = Vec::new();
    ctx.input_mut(|i| {
        let cmd = Modifiers::COMMAND;
        // Ctrl+arrow: to the edge of the data, as Excel (Shift too: selecting to it).
        for (key, dc, dr) in [(Key::ArrowUp, 0, -1), (Key::ArrowDown, 0, 1), (Key::ArrowLeft, -1, 0), (Key::ArrowRight, 1, 0)] {
            if i.consume_key(cmd | Modifiers::SHIFT, key) {
                acts.push(Act::Edge(dc, dr, true));
            } else if i.consume_key(cmd, key) {
                acts.push(Act::Edge(dc, dr, false));
            }
        }
        for (key, dr) in [(Key::PageUp, -1), (Key::PageDown, 1)] {
            if i.consume_key(Modifiers::SHIFT, key) {
                acts.push(Act::Move(0, dr * PAGE, true));
            } else if i.consume_key(Modifiers::NONE, key) {
                acts.push(Act::Move(0, dr * PAGE, false));
            }
        }
        if i.consume_key(cmd, Key::Home) {
            acts.push(Act::Corner(false));
        } else if i.consume_key(cmd, Key::End) {
            acts.push(Act::Corner(true));
        } else if i.consume_key(Modifiers::NONE, Key::Home) {
            acts.push(Act::LineStart);
        }
        for (key, dc, dr) in [(Key::ArrowUp, 0, -1), (Key::ArrowDown, 0, 1), (Key::ArrowLeft, -1, 0), (Key::ArrowRight, 1, 0)] {
            if i.consume_key(Modifiers::SHIFT, key) {
                acts.push(Act::Move(dc, dr, true));
            } else if i.consume_key(Modifiers::NONE, key) {
                acts.push(Act::Move(dc, dr, false));
            }
        }
        for (key, d) in [(Key::Enter, (0, 1)), (Key::Tab, (1, 0))] {
            if i.consume_key(Modifiers::SHIFT, key) {
                acts.push(Act::Move(-d.0, -d.1, false));
            } else if i.consume_key(Modifiers::NONE, key) {
                acts.push(Act::Move(d.0, d.1, false));
            }
        }
        if i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace) {
            acts.push(Act::Clear);
        }
        if i.consume_key(Modifiers::NONE, Key::F2) {
            acts.push(Act::EditCell);
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            acts.push(Act::Collapse);
        }
        if i.consume_key(cmd | Modifiers::SHIFT, Key::Z) || i.consume_key(cmd, Key::Y) {
            acts.push(Act::Redo);
        } else if i.consume_key(cmd, Key::Z) {
            acts.push(Act::Undo);
        }
        if i.consume_key(cmd, Key::A) {
            acts.push(Act::All);
        }
        if i.consume_key(cmd, Key::F) || i.consume_key(cmd, Key::H) {
            acts.push(Act::Find);
        }
        let command = i.modifiers.command;
        i.events.retain(|e| match e {
            egui::Event::Copy => {
                acts.push(Act::Copy);
                false
            }
            egui::Event::Cut => {
                acts.push(Act::Cut);
                false
            }
            egui::Event::Paste(s) => {
                acts.push(Act::Paste(s.clone()));
                false
            }
            egui::Event::Text(s) if !command && !s.trim().is_empty() => {
                acts.push(Act::Type(s.clone()));
                false
            }
            _ => true,
        });
    });
    app.ui.sheet.acts.extend(acts);
}

/// Does the actions the shortcuts took.
fn act(app: &mut RustGisApp, ctx: &egui::Context) {
    let acts = std::mem::take(&mut app.ui.sheet.acts);
    for a in acts {
        let st = &mut app.ui.sheet;
        match a {
            Act::Move(dc, dr, extend) => {
                let from = if extend { st.end } else { st.cur };
                let mut p = (clamp(i64::from(from.0) + i64::from(dc), MAX_COLS), clamp(i64::from(from.1) + i64::from(dr), MAX_ROWS));
                // Over the rows a filter hides.
                if let Some((_, _, ext, Some(v))) = &st.vis {
                    let rows = Rows { vis: Some(v), ext: *ext };
                    while dr != 0 && rows.hidden(p.1) && p.1 > 0 && p.1 + 1 < MAX_ROWS {
                        p.1 = if dr > 0 { p.1 + 1 } else { p.1 - 1 };
                    }
                }
                if extend {
                    st.end = p;
                } else {
                    st.select(p);
                }
                st.scroll_to = true;
            }
            Act::Clear => clear(st),
            Act::EditCell => {
                let text = st.book.raw(st.cur).to_string();
                st.edit = Some(Edit { text, in_cell: true, fresh: true, typed: false });
            }
            Act::Type(s) => match &mut st.edit {
                // Typed before the cell's box had the keyboard: the letters after the first.
                Some(e) if e.typed && e.in_cell => e.text.push_str(&s),
                _ => st.edit = Some(Edit { text: s, in_cell: true, fresh: true, typed: true }),
            },
            Act::Undo => {
                st.book.undo();
            }
            Act::Redo => {
                st.book.redo();
            }
            Act::Copy | Act::Cut => {
                let (lo, hi) = st.range();
                let text = st.book.copy_text(lo, hi, false);
                let raws = (lo.1..=hi.1).map(|r| (lo.0..=hi.0).map(|c| st.book.raw((c, r)).to_string()).collect()).collect();
                st.clip = Some((text.clone(), raws, lo));
                ctx.copy_text(text);
                if matches!(a, Act::Cut) {
                    clear(st);
                }
            }
            Act::Paste(text) => paste(st, &text),
            Act::All => {
                let (c, r) = st.book.sheet().extent();
                st.cur = (0, 0);
                st.end = (c.saturating_sub(1), r.saturating_sub(1));
            }
            Act::Collapse => st.end = st.cur,
            Act::Edge(dc, dr, extend) => {
                let from = if extend { st.end } else { st.cur };
                let p = data_edge(st, from, dc, dr);
                if extend {
                    st.end = p;
                } else {
                    st.select(p);
                }
                st.scroll_to = true;
            }
            Act::Corner(last) => {
                let (c, r) = st.book.sheet().extent();
                st.select(if last { (c.saturating_sub(1), r.saturating_sub(1)) } else { (0, 0) });
                st.scroll_to = true;
            }
            Act::LineStart => {
                st.select((0, st.cur.1));
                st.scroll_to = true;
            }
            Act::Find => st.find = Some(Find { fresh: true, ..st.find.take().unwrap_or_default() }),
        }
    }
}

/// Where Ctrl+arrow goes from `from`: along a run of filled cells to its last one; from an
/// empty cell, or the end of a run, to the next filled cell, else the sheet's edge.
fn data_edge(st: &State, from: Pos, dc: i32, dr: i32) -> Pos {
    let (ext_c, ext_r) = st.book.sheet().extent();
    let filled = |p: Pos| !st.book.raw(p).is_empty();
    let step = |p: Pos| -> Option<Pos> {
        let c = i64::from(p.0) + i64::from(dc);
        let r = i64::from(p.1) + i64::from(dr);
        (c >= 0 && r >= 0 && c < i64::from(MAX_COLS) && r < i64::from(MAX_ROWS)).then_some((c as u32, r as u32))
    };
    let Some(next) = step(from) else { return from };
    let mut p = from;
    if filled(from) && filled(next) {
        // Along the run.
        while let Some(q) = step(p).filter(|q| filled(*q)) {
            p = q;
        }
        return p;
    }
    // To the next filled cell, within the data; past it, the far side of the data.
    p = next;
    loop {
        if filled(p) {
            return p;
        }
        let past = (dc > 0 && p.0 + 1 >= ext_c) || (dr > 0 && p.1 + 1 >= ext_r);
        match step(p) {
            Some(q) if !past => p = q,
            _ => return p,
        }
    }
}

fn clear(st: &mut State) {
    let (lo, hi) = st.range();
    let cells: Vec<(Pos, String)> = st
        .book
        .sheet()
        .cells
        .keys()
        .filter(|p| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1)
        .map(|p| (*p, String::new()))
        .collect();
    st.book.set(cells);
}

/// A number as a spreadsheet writes it with a sign, `12.5%`, `$1,234.50` or `1,200 ៛`: the number,
/// and how it looks.
fn written(t: &str) -> Option<(String, sheet::Fmt)> {
    let t = t.trim();
    let mut look = sheet::Fmt::default();
    let mut num = t;
    if let Some(n) = t.strip_suffix('%') {
        look.percent = true;
        num = n;
    } else {
        let (sign, rest) = num.strip_prefix('-').map_or(("", num), |r| ("-", r));
        let c = ['$', '€', '£', '¥', '៛', '฿', '₫'].into_iter().find(|c| rest.starts_with(*c) || rest.ends_with(*c))?;
        look.currency = Some(c.to_string());
        let bare = rest.trim_matches(c).trim();
        return number_look(bare, look).map(|(n, l)| (format!("{sign}{n}"), l));
    }
    number_look(num.trim(), look)
}

fn number_look(t: &str, mut look: sheet::Fmt) -> Option<(String, sheet::Fmt)> {
    let V::Num(n) = sheet::literal(t) else { return None };
    look.thousands = t.contains(',');
    look.dp = Some(t.split_once('.').map_or(0, |(_, d)| d.len().min(10) as u8));
    Some(((if look.percent { n / 100.0 } else { n }).to_string(), look))
}

/// Pastes tab-separated text at the active cell: the cells copied here keep their formulas,
/// their references moved by as far as they moved.
fn paste(st: &mut State, text: &str) {
    let ours = st.clip.as_ref().filter(|(t, _, _)| t.trim_end_matches(['\r', '\n']) == text.trim_end_matches(['\r', '\n']));
    let (rows, from) = match ours {
        Some((_, raws, from)) => (raws.clone(), Some(*from)),
        None => {
            let mut rows = sheet::parse_delimited(text, '\t');
            while rows.last().is_some_and(|r| r.iter().all(String::is_empty)) {
                rows.pop();
            }
            (rows, None)
        }
    };
    let at = st.cur;
    let mut cells = Vec::new();
    let mut looks = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let p = (at.0 + c as u32, at.1 + r as u32);
            if p.0 >= MAX_COLS || p.1 >= MAX_ROWS {
                continue;
            }
            // From another program: 12.5% and $1,200 are numbers, and look as they did.
            if let Some((n, look)) = from.is_none().then(|| written(v)).flatten() {
                cells.push((p, n));
                looks.push((p, look));
                continue;
            }
            let v = match (from, v.strip_prefix('=')) {
                (Some(f), Some(formula)) => {
                    let moved = sheet::move_refs(formula, i64::from(at.0) - i64::from(f.0), i64::from(at.1) - i64::from(f.1));
                    format!("={moved}")
                }
                _ => v.clone(),
            };
            cells.push((p, v));
        }
    }
    let (w, h) = (rows.iter().map(Vec::len).max().unwrap_or(1).max(1), rows.len().max(1));
    st.book.set(cells);
    if !looks.is_empty() {
        st.book.edit_sheet(|sh| {
            for (p, l) in looks {
                let old = sh.fmt.get(&p).cloned().unwrap_or_default();
                sh.fmt.insert(p, sheet::Fmt { bold: old.bold, italic: old.italic, fg: old.fg, bg: old.bg, ..l });
            }
        });
    }
    st.end = (clamp(i64::from(at.0) + w as i64 - 1, MAX_COLS), clamp(i64::from(at.1) + h as i64 - 1, MAX_ROWS));
}

/// The Spreadsheet, filling `ui`.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    act(app, ui.ctx());
    let st = &mut app.ui.sheet;
    if st.book.active >= st.book.sheets.len() {
        st.book.active = 0;
    }
    if std::mem::take(&mut st.refresh_pivot) {
        refresh_pivot(app);
    }
    egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            toolbar(app, ui);
            find_bar(app, ui);
            tools_strip(app, ui);
            let own = crate::tablemap::From::Sheet(app.ui.sheet.book.sheet().name.clone());
            crate::tablemap::strip(app, ui, &own);
            // From the Data Tools of the layer it is linked to.
            if let Some(l) = app.ui.sheet.book.sheet().link.clone() {
                use crate::tablemap::From;
                crate::tablemap::strip(app, ui, &if l.table { From::Table(l.name) } else { From::Layer(l.name) });
            }
            slicers(app, ui, &t);
            formula_bar(app, ui, &t);
        });
        let bottom = 28.0;
        let h = (ui.available_height() - bottom).max(80.0);
        let fields = app.ui.sheet.book.sheet().pivot.is_some() && !app.ui.sheet.hide_fields;
        let avail = ui.available_rect_before_wrap();
        let side = if fields { 236.0_f32.min(avail.width() * 0.45) } else { 0.0 };
        let grid_rect = Rect::from_min_size(avail.min, vec2(avail.width() - side, h));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(grid_rect));
        grid(app, &mut child, &t);
        if fields {
            let r = Rect::from_min_size(pos2(grid_rect.max.x, avail.min.y), vec2(side, h));
            ui.painter().rect_filled(r, 0.0, t.pane_header);
            ui.painter().vline(r.min.x, r.y_range(), Stroke::new(1.0, t.border));
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 6.0))));
            egui::ScrollArea::vertical().id_salt("pivot_fields").auto_shrink([false, false]).show(&mut panel, |ui| pivot_fields(app, ui));
        }
        ui.allocate_rect(Rect::from_min_size(avail.min, vec2(avail.width(), h)), Sense::hover());
        bottom_bar(app, ui, &t);
    });
    filter_list(app, ui.ctx());
    if let Some(m) = app.ui.sheet.menu.take() {
        do_menu(app, m);
    }
}

/// The PivotTable on the sheet shown, built again from its source.
fn refresh_pivot(app: &mut RustGisApp) {
    let st = &mut app.ui.sheet;
    if st.book.sheet().pivot.is_none() {
        return;
    }
    let at = st.book.active;
    match crate::pivot::refresh(&mut st.book, at) {
        Ok(Some(note)) => app.session.notify(note, false),
        Ok(None) => {}
        Err(e) => app.session.notify(e, true),
    }
}

/// Sets the PivotTable of the sheet shown to `p` and builds it again.
fn set_pivot(app: &mut RustGisApp, p: crate::pivot::Pivot) {
    if app.ui.sheet.book.sheet().pivot.as_ref() == Some(&p) {
        return;
    }
    app.ui.sheet.book.edit_sheet(|sh| sh.pivot = Some(p));
    refresh_pivot(app);
}

/// The values of a PivotTable source's column, for a slicer's buttons (kept until the source
/// changes).
fn source_values(st: &mut State, source: &str, field: &str) -> Vec<(String, usize)> {
    let key = (source.to_lowercase(), field.to_lowercase());
    let generation = st.book.generation;
    if let Some((g, v)) = st.slicer_values.get(&key)
        && *g == generation
    {
        return v.clone();
    }
    let Some(s) = crate::pivot::sheet_index(&st.book, source) else { return Vec::new() };
    let head = crate::pivot::header(&mut st.book, s);
    let Some(c) = head.iter().position(|h| h.eq_ignore_ascii_case(field)) else { return Vec::new() };
    let mut v = st.book.column_values(s, c as u32);
    let blank = tl!("(blank)").to_string();
    for x in &mut v {
        if x.0.trim().is_empty() {
            x.0 = blank.clone();
        }
    }
    // Generation after reading: reading values changes nothing.
    st.slicer_values.insert(key, (st.book.generation, v.clone()));
    v
}

/// The PivotTable's slicers over the grid: a row of buttons for each, its values; a click shows
/// or hides that value's rows (none chosen: all).
fn slicers(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let Some(p) = app.ui.sheet.book.sheet().pivot.clone() else { return };
    if p.slicers.is_empty() {
        return;
    }
    let mut next = p.clone();
    for (k, (field, chosen)) in p.slicers.iter().enumerate() {
        let values = source_values(&mut app.ui.sheet, &p.source, field);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(6.0, 1.0);
            ui.label(egui::RichText::new(format!("{field}:")).strong().color(t.text_dim));
            for (v, n) in values.iter().take(60) {
                let on = chosen.contains(v);
                let tip = crate::i18n::fmt("{n} rows", &[("n", &n.to_string())]);
                if ui.selectable_label(on, v.as_str()).on_hover_text(tip).clicked()
                    && let Some((_, set)) = next.slicers.get_mut(k)
                {
                    if on {
                        set.remove(v);
                    } else if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                        set.insert(v.clone());
                    } else {
                        // A click picks one value, as Excel's slicer; Ctrl adds more.
                        set.clear();
                        set.insert(v.clone());
                    }
                }
            }
            if values.len() > 60 {
                ui.label(
                    egui::RichText::new(crate::i18n::fmt("and {n} more", &[("n", &(values.len() - 60).to_string())])).color(t.text_dim),
                );
            }
            if !chosen.is_empty()
                && ui.small_button("✕").on_hover_text(tl!("Clear the slicer: all values")).clicked()
                && let Some((_, set)) = next.slicers.get_mut(k)
            {
                set.clear();
            }
        });
    }
    if next != p {
        set_pivot(app, next);
    }
}

/// The PivotTable Fields panel: its source, and the fields in Rows, Columns, Values and Slicers.
fn pivot_fields(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(p) = app.ui.sheet.book.sheet().pivot.clone() else { return };
    let sources: Vec<String> = app.ui.sheet.book.sheets.iter().filter(|s| s.pivot.is_none()).map(|s| s.name.clone()).collect();
    let fields = crate::pivot::sheet_index(&app.ui.sheet.book, &p.source)
        .map(|s| crate::pivot::header(&mut app.ui.sheet.book, s))
        .unwrap_or_default()
        .into_iter()
        .filter(|f| !f.is_empty())
        .collect::<Vec<_>>();
    let mut next = p.clone();
    ui.spacing_mut().item_spacing = vec2(4.0, 5.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("PivotTable Fields")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("✕").on_hover_text(tl!("Hide the fields")).clicked() {
                app.ui.sheet.hide_fields = true;
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Source"));
        egui::ComboBox::from_id_salt("pivot_source").selected_text(next.source.as_str()).width(140.0).show_ui(ui, |ui| {
            for s in &sources {
                ui.selectable_value(&mut next.source, s.clone(), s.as_str());
            }
        });
    });
    let add_menu = |ui: &mut Ui, label: &str, taken: &[String]| -> Option<String> {
        let mut picked = None;
        ui.menu_button(label, |ui| {
            ui.set_max_height(300.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                for f in &fields {
                    if !taken.contains(f) && ui.button(f.as_str()).clicked() {
                        picked = Some(f.clone());
                        ui.close();
                    }
                }
            });
        });
        picked
    };
    let chips = |ui: &mut Ui, list: &mut Vec<String>| {
        let mut gone = None;
        for (k, f) in list.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("• {f}"));
                if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                    gone = Some(k);
                }
            });
        }
        if let Some(k) = gone {
            list.remove(k);
        }
    };
    ui.separator();
    ui.label(egui::RichText::new(tl!("Rows")).strong());
    chips(ui, &mut next.rows);
    if next.rows.len() < 3
        && let Some(f) = add_menu(ui, tl!("+ Add ▾"), &next.rows)
    {
        next.rows.push(f);
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Columns")).strong());
        let none = tl!("(none)").to_string();
        egui::ComboBox::from_id_salt("pivot_cols")
            .selected_text(if next.cols.is_empty() { none.clone() } else { next.cols.clone() })
            .width(130.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut next.cols, String::new(), none.as_str());
                for f in &fields {
                    ui.selectable_value(&mut next.cols, f.clone(), f.as_str());
                }
            });
    });
    ui.separator();
    ui.label(egui::RichText::new(tl!("Values")).strong());
    let mut gone = None;
    for (k, (f, agg)) in next.values.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(("pivot_agg", k)).selected_text(tl!(agg.label())).width(72.0).show_ui(ui, |ui| {
                for a in crate::pivot::Agg::ALL {
                    ui.selectable_value(agg, a, tl!(a.label()));
                }
            });
            ui.label(f.as_str());
            if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                gone = Some(k);
            }
        });
    }
    if let Some(k) = gone {
        next.values.remove(k);
    }
    let taken: Vec<String> = Vec::new();
    if next.values.len() < 6
        && let Some(f) = add_menu(ui, tl!("+ Add ▾"), &taken)
    {
        next.values.push((f, crate::pivot::Agg::Sum));
    }
    ui.separator();
    ui.label(egui::RichText::new(tl!("Slicers")).strong()).on_hover_text(tl!("Buttons over the table that filter its rows"));
    let mut slicer_names: Vec<String> = next.slicers.iter().map(|(f, _)| f.clone()).collect();
    let before = slicer_names.clone();
    chips(ui, &mut slicer_names);
    if slicer_names != before {
        next.slicers.retain(|(f, _)| slicer_names.contains(f));
    }
    if next.slicers.len() < 4
        && let Some(f) = add_menu(ui, tl!("+ Add ▾"), &slicer_names)
    {
        next.slicers.push((f, std::collections::BTreeSet::new()));
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Refresh")).on_hover_text(tl!("Build the PivotTable again from its source")).clicked() {
            app.ui.sheet.refresh_pivot = true;
        }
        chart_menu(app, ui);
        layout_menu(app, ui);
    });
    if next != p {
        set_pivot(app, next);
    }
}

/// Chart ▾: the PivotTable shown (else the selected names and numbers) as a Dashboard card.
fn chart_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("Chart ▾"), |ui| {
        for k in [
            crate::dashboard::Kind::Bar,
            crate::dashboard::Kind::Pie,
            crate::dashboard::Kind::Line,
            crate::dashboard::Kind::Number,
            crate::dashboard::Kind::Table,
            crate::dashboard::Kind::Map,
        ] {
            if ui.button(tl!(chart_label(k))).clicked() {
                app.ui.sheet.menu = Some(Menu::Chart(k));
                ui.close();
            }
        }
        ui.separator();
        if ui
            .button(tl!("Whole Dashboard"))
            .on_hover_text(tl!("Totals, a map and charts of this sheet, which all follow a click on any of them"))
            .clicked()
        {
            let name = app.ui.sheet.book.sheet().name.clone();
            crate::dashboard::auto_sheet(app, &name);
            ui.close();
        }
    })
    .response
    .on_hover_text(tl!("On the Dashboard, kept up to date with the sheet"));
}

/// To Layout ▾: the PivotTable shown (else the selected cells) on a Map Layout.
fn layout_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("To Layout ▾"), |ui| {
        for s in CellsShow::ALL {
            if ui.button(tl!(s.label())).clicked() {
                app.ui.sheet.menu = Some(Menu::Layout(s));
                ui.close();
            }
        }
        crate::sheetlayout::target_menu(app, ui);
    })
    .response
    .on_hover_text(tl!("The PivotTable, or the selected cells, on a Map Layout: kept up to date with the sheet"));
}

fn chart_label(k: crate::dashboard::Kind) -> &'static str {
    match k {
        crate::dashboard::Kind::Bar => "Bar Chart",
        crate::dashboard::Kind::Pie => "Pie Chart",
        crate::dashboard::Kind::Line => "Line Chart",
        crate::dashboard::Kind::Number => "Number",
        crate::dashboard::Kind::Map => "Map of Provinces",
        _ => "Top Rows",
    }
}

fn toolbar(app: &mut RustGisApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        if ui
            .button(tl!("Open File…"))
            .on_hover_text(tl!(
                "Excel, OpenDocument, CSV, dBASE, JSON, GeoJSON or Parquet: each of its sheets as one here; or the tables of a Word file"
            ))
            .clicked()
        {
            pick_file(app);
        }
        let load = ui.menu_button(tl!("Load Layer ▾"), |ui| load_menu(app, ui));
        load.response.on_hover_text(tl!("A layer's or table's attributes in a new sheet"));
        if ui.button(tl!("Save as Layer")).on_hover_text(tl!("This sheet as a new layer: points where it has coordinate columns")).clicked()
        {
            save_as_layer(app);
        }
        ui.menu_button(tl!("Export ▾"), |ui| {
            if ui.button(tl!("Excel (.xlsx), all sheets")).clicked() {
                export_xlsx(app);
                ui.close();
            }
            if ui.button(tl!("CSV, this sheet")).clicked() {
                export_csv(app);
                ui.close();
            }
            for (ext, label) in [
                ("tsv", tl!("Tab-separated (.tsv), this sheet")),
                ("json", tl!("JSON, this sheet")),
                ("html", tl!("Web page (.html), this sheet")),
                ("md", tl!("Markdown table, this sheet")),
            ] {
                if ui.button(label).clicked() {
                    export_text(app, ext);
                    ui.close();
                }
            }
        });
        let own = crate::tablemap::From::Sheet(app.ui.sheet.book.sheet().name.clone());
        for (which, label, tip) in [
            (crate::tablemap::Which::ToMap, tl!("To Map"), tl!("Points, lines and polygons from the coordinates in the rows")),
            (crate::tablemap::Which::Join, tl!("Join"), tl!("This sheet's columns into a layer's, by a name or code both have")),
        ] {
            if ui.selectable_label(crate::tablemap::is_open(app, which), label).on_hover_text(tip).clicked() {
                crate::tablemap::toggle(app, which, own.clone());
            }
        }
        if let Some(link) = app.ui.sheet.book.sheet().link.clone() {
            ui.separator();
            if ui.button(tl!("Reload")).on_hover_text(crate::i18n::fmt("Load {name}'s values again", &[("name", &link.name)])).clicked() {
                reload(app);
            }
            let tip = crate::i18n::fmt("Write the changed cells back to {name} (Undo takes them back)", &[("name", &link.name)]);
            if ui.button(tl!("Write to Layer")).on_hover_text(tip).clicked() {
                write_back(app);
            }
            let open = app.ui.sheet.tools.open;
            if ui
                .selectable_label(open, tl!("Tools"))
                .on_hover_text(tl!(
                    "Data Tools on the linked layer itself: clean, split, extract, add columns, group; the sheet loads again after each"
                ))
                .clicked()
            {
                crate::table::datatools::toggle(&mut app.ui.sheet.tools);
            }
            let marks = marked(app);
            if !marks.is_empty() {
                let tip = tl!("The survey's cleaning. Amber: to check. Green: changed since it was collected");
                if ui.button(tl!("Clean")).on_hover_text(tip).clicked() {
                    crate::surveyclean::open(app, link.table, &link.name);
                }
            }
        }
        ui.separator();
        let st = &mut app.ui.sheet;
        let (lo, hi) = st.range();
        let (rows, cols) = (i64::from(hi.1 - lo.1) + 1, i64::from(hi.0 - lo.0) + 1);
        if ui.button(tl!("Insert Row")).clicked() {
            st.book.insert(false, lo.1, rows);
        }
        if ui.button(tl!("Insert Column")).clicked() {
            st.book.insert(true, lo.0, cols);
        }
        if ui.button(tl!("Delete Row")).clicked() {
            st.book.insert(false, lo.1, -rows);
            st.select(lo);
        }
        if ui.button(tl!("Delete Column")).clicked() {
            st.book.insert(true, lo.0, -cols);
            st.select(lo);
        }
    });
    // The look of the selected cells, and the functions, on a row of their own: one row wrapping
    // inside another stacks its buttons in a column when the panel narrows.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        format_bar(&mut app.ui.sheet, ui);
        ui.separator();
        let st = &mut app.ui.sheet;
        let (lo, hi) = st.range();
        for (label, down) in [("Sort A→Z", false), ("Sort Z→A", true)] {
            if ui
                .button(tl!(label))
                .on_hover_text(tl!("Sorts the selected rows, or all rows under the first, by the active column"))
                .clicked()
            {
                let rows = if hi.1 > lo.1 { (lo.1, hi.1) } else { (1, st.book.sheet().extent().1.saturating_sub(1)) };
                st.book.sort(rows, st.cur.0, down);
            }
        }
        if ui.button("Σ").on_hover_text(tl!("Sum: under the selected columns, or of the numbers above")).clicked() {
            auto_sum(st);
        }
        let frozen = st.book.sheet().freeze;
        let cursor_row = st.cur.1;
        ui.menu_button(if frozen > 0 { tl!("Frozen ▾") } else { tl!("Freeze ▾") }, |ui| {
            let mut set = None;
            if ui.button(tl!("Freeze Top Row")).clicked() {
                set = Some(1);
            }
            if ui.button(tl!("Freeze Rows Above the Cursor")).clicked() {
                set = Some(cursor_row.clamp(1, 50));
            }
            if frozen > 0 && ui.button(tl!("Unfreeze")).clicked() {
                set = Some(0);
            }
            if let Some(n) = set {
                st.book.edit_sheet(|sh| sh.freeze = n);
                ui.close();
            }
        })
        .response
        .on_hover_text(tl!("Keep the top rows in view as the sheet scrolls"));
        if ui.button(tl!("Find")).on_hover_text(tl!("Find and Replace (Ctrl+F)")).clicked() {
            st.find = Some(Find { fresh: true, ..st.find.take().unwrap_or_default() });
        }
        let filtering = st.book.sheet().filter_row.is_some();
        if ui
            .selectable_label(filtering, tl!("Filter"))
            .on_hover_text(tl!("Buttons in the header row that show only the rows you pick"))
            .clicked()
        {
            st.menu = Some(Menu::FilterToggle);
        }
        if st.book.sheet().pivot.is_some() {
            if st.hide_fields && ui.button(tl!("Fields")).on_hover_text(tl!("Show the PivotTable Fields")).clicked() {
                st.hide_fields = false;
            }
        } else if ui
            .button(tl!("PivotTable"))
            .on_hover_text(tl!("Sum up this sheet's table in a new sheet, by the values of its columns"))
            .clicked()
        {
            st.menu = Some(Menu::Pivot);
        }
        chart_menu(app, ui);
        layout_menu(app, ui);
        ui.menu_button(tl!("Functions ▾"), |ui| {
            ui.set_max_height(320.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                for f in sheet::FUNCTIONS {
                    if ui.button(*f).clicked() {
                        let st = &mut app.ui.sheet;
                        let mut text = match st.edit.take() {
                            Some(e) if e.text.starts_with('=') => e.text,
                            _ => "=".to_string(),
                        };
                        text.push_str(f);
                        text.push('(');
                        st.edit = Some(Edit { text, in_cell: true, fresh: true, typed: false });
                        ui.close();
                    }
                }
            });
        });
    });
}

fn rgb(c: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

/// Text colours, and the lighter fills.
const INKS: [[u8; 3]; 8] =
    [[0, 0, 0], [89, 89, 89], [192, 0, 0], [230, 115, 0], [0, 128, 0], [0, 112, 192], [112, 48, 160], [255, 255, 255]];
const FILLS: [[u8; 3]; 8] =
    [[255, 242, 204], [255, 230, 230], [226, 239, 218], [221, 235, 247], [237, 226, 246], [252, 228, 214], [242, 242, 242], [255, 255, 0]];

/// A row of colour swatches; the one clicked, or None (no colour) for ✕.
fn swatches(ui: &mut Ui, colors: &[[u8; 3]]) -> Option<Option<[u8; 3]>> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        if ui.small_button("✕").on_hover_text(tl!("No colour")).clicked() {
            picked = Some(None);
        }
        for c in colors {
            let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
            ui.painter().rect(r, 2.0, rgb(*c), Stroke::new(1.0, egui::Color32::GRAY), egui::StrokeKind::Inside);
            if resp.clicked() {
                picked = Some(Some(*c));
            }
        }
    });
    picked
}

/// The selection's look: bold, italic, colours, decimals, thousands and percent.
fn format_bar(st: &mut State, ui: &mut Ui) {
    let (lo, hi) = st.range();
    let now = st.book.sheet().fmt.get(&st.cur).cloned().unwrap_or_default();
    {
        if ui.selectable_label(now.bold, egui::RichText::new("B").strong()).on_hover_text(tl!("Bold")).clicked() {
            st.book.format(lo, hi, |f| f.bold = !now.bold);
        }
        if ui.selectable_label(now.italic, egui::RichText::new("I").italics()).on_hover_text(tl!("Italic")).clicked() {
            st.book.format(lo, hi, |f| f.italic = !now.italic);
        }
        ui.menu_button(egui::RichText::new("A ▾").color(now.fg.map_or(ui.visuals().text_color(), rgb)), |ui| {
            if let Some(c) = swatches(ui, &INKS) {
                st.book.format(lo, hi, |f| f.fg = c);
                ui.close();
            }
        })
        .response
        .on_hover_text(tl!("Text Colour"));
        ui.menu_button(tl!("Fill ▾"), |ui| {
            if let Some(c) = swatches(ui, &FILLS) {
                st.book.format(lo, hi, |f| f.bg = c);
                ui.close();
            }
        })
        .response
        .on_hover_text(tl!("Fill Colour"));
        // Decimals from what the active cell shows now.
        let shown_dp = || {
            let v = st.book.sheet().fmt.get(&st.cur).and_then(|f| f.dp);
            v.unwrap_or(0)
        };
        let dp = shown_dp();
        if ui.button(".0−").on_hover_text(tl!("Fewer Decimals")).clicked() {
            st.book.format(lo, hi, |f| f.dp = Some(dp.saturating_sub(1)));
        }
        if ui.button(".0+").on_hover_text(tl!("More Decimals")).clicked() {
            st.book.format(lo, hi, |f| f.dp = Some((dp + 1).min(10)));
        }
        if ui.selectable_label(now.thousands, "1,000").on_hover_text(tl!("Thousands Separator")).clicked() {
            st.book.format(lo, hi, |f| f.thousands = !now.thousands);
        }
        if ui.selectable_label(now.percent, "%").on_hover_text(tl!("Percent")).clicked() {
            st.book.format(lo, hi, |f| f.percent = !now.percent);
        }
        if ui.button(tl!("Clear Format")).clicked() {
            st.book.format(lo, hi, |f| *f = sheet::Fmt::default());
        }
        number_menu(st, ui);
        rules_menu(st, ui);
        let whole = st.book.sheet().merges.contains(&(lo, hi));
        if ui
            .selectable_label(now.wrap, tl!("Wrap"))
            .on_hover_text(tl!("Wrap long text within its column; Alt+Enter starts a new line"))
            .clicked()
        {
            st.book.format(lo, hi, |f| f.wrap = !now.wrap);
        }
        if ui
            .selectable_label(whole, tl!("Merge"))
            .on_hover_text(tl!("Merge the selected cells into one, the top-left value centred; again to unmerge"))
            .clicked()
        {
            st.book.edit_sheet(|sh| {
                let overlaps = |(a, b): &(Pos, Pos)| a.0 <= hi.0 && b.0 >= lo.0 && a.1 <= hi.1 && b.1 >= lo.1;
                sh.merges.retain(|m| !overlaps(m));
                if !whole && lo != hi {
                    sh.merges.push((lo, hi));
                }
            });
        }
    }
}

/// Format ▾: how the selected numbers are written: as they are, with two decimals and
/// thousands, in dollars or riels, as a percent, or as a date.
fn number_menu(st: &mut State, ui: &mut Ui) {
    let (lo, hi) = st.range();
    ui.menu_button(tl!("Number ▾"), |ui| {
        let mut pick = |label: &str, f: &dyn Fn(&mut sheet::Fmt)| {
            if ui.button(tl!(label)).clicked() {
                st.book.format(lo, hi, f);
                ui.close();
            }
        };
        let plain = |f: &mut sheet::Fmt| {
            (f.dp, f.thousands, f.percent, f.currency, f.date) = (None, false, false, None, false);
        };
        pick("General", &plain);
        pick("Number (1,234.50)", &|f| {
            plain(f);
            (f.dp, f.thousands) = (Some(2), true);
        });
        pick("Dollars ($1,234.50)", &|f| {
            plain(f);
            (f.dp, f.thousands, f.currency) = (Some(2), true, Some("$".into()));
        });
        pick("Riels (1,234 ៛)", &|f| {
            plain(f);
            (f.dp, f.thousands, f.currency) = (Some(0), true, Some("៛".into()));
        });
        pick("Percent (12.5%)", &|f| {
            plain(f);
            (f.dp, f.percent) = (Some(1), true);
        });
        pick("Date (2026-12-20)", &|f| {
            plain(f);
            f.date = true;
        });
    })
    .response
    .on_hover_text(tl!("How the selected numbers are written"));
}

/// Conditional ▾: colour scales, data bars and highlights for the selected cells, and clearing
/// them.
fn rules_menu(st: &mut State, ui: &mut Ui) {
    let (lo, hi) = st.range();
    ui.menu_button(tl!("Conditional ▾"), |ui| {
        let add = |st: &mut State, kind: sheet::RuleKind| {
            st.book.edit_sheet(|sh| sh.rules.push(sheet::Rule { lo, hi, kind }));
        };
        if ui.button(tl!("Colour Scale")).on_hover_text(tl!("Red for the lowest numbers, green for the highest")).clicked() {
            add(st, sheet::RuleKind::Scale);
            ui.close();
        }
        if ui.button(tl!("Data Bars")).on_hover_text(tl!("A bar in each cell, as long as its number")).clicked() {
            add(st, sheet::RuleKind::Bars);
            ui.close();
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tl!("Value"));
            ui.add(egui::TextEdit::singleline(&mut st.rule_value).desired_width(80.0));
        });
        let typed = st.rule_value.trim().to_string();
        let number = typed.replace(',', "").parse::<f64>().ok();
        const RED: [u8; 3] = [255, 199, 206];
        const GREEN: [u8; 3] = [198, 239, 206];
        const YELLOW: [u8; 3] = [255, 235, 156];
        if ui.add_enabled(number.is_some(), egui::Button::new(tl!("Highlight Greater Than"))).clicked() {
            if let Some(n) = number {
                add(st, sheet::RuleKind::Greater(n, GREEN));
            }
            ui.close();
        }
        if ui.add_enabled(number.is_some(), egui::Button::new(tl!("Highlight Less Than"))).clicked() {
            if let Some(n) = number {
                add(st, sheet::RuleKind::Less(n, RED));
            }
            ui.close();
        }
        if ui.add_enabled(!typed.is_empty(), egui::Button::new(tl!("Highlight Equal To"))).clicked() {
            add(st, sheet::RuleKind::Equal(typed.clone(), YELLOW));
            ui.close();
        }
        ui.separator();
        if ui.button(tl!("Clear Rules of the Selection")).clicked() {
            st.book.edit_sheet(|sh| sh.rules.retain(|r| r.hi.0 < lo.0 || r.lo.0 > hi.0 || r.hi.1 < lo.1 || r.lo.1 > hi.1));
            ui.close();
        }
        if ui.button(tl!("Clear All Rules")).clicked() {
            st.book.edit_sheet(|sh| sh.rules.clear());
            ui.close();
        }
    })
    .response
    .on_hover_text(tl!("Conditional formatting: colours that follow the values"));
}

/// Σ: a SUM under each selected column; with one cell selected, of the numbers above it.
fn auto_sum(st: &mut State) {
    let (lo, hi) = st.range();
    if lo == hi {
        let c = lo.0;
        let mut top = lo.1;
        while top > 0 && matches!(st.book.value((c, top - 1)), V::Num(_)) {
            top -= 1;
        }
        if top < lo.1 {
            let col = sheet::col_name(c);
            st.book.set(vec![(lo, format!("=SUM({col}{}:{col}{})", top + 1, lo.1))]);
        }
        return;
    }
    if hi.1 + 1 >= MAX_ROWS {
        return;
    }
    let cells = (lo.0..=hi.0)
        .map(|c| {
            let col = sheet::col_name(c);
            ((c, hi.1 + 1), format!("=SUM({col}{}:{col}{})", lo.1 + 1, hi.1 + 1))
        })
        .collect();
    st.book.set(cells);
}

/// The layers of the map in view and the project's tables, each loading into a new sheet.
fn load_menu(app: &mut RustGisApp, ui: &mut Ui) {
    let layers: Vec<String> = app.session.map().layers.iter().filter(|l| !l.dataset.fields.is_empty()).map(|l| l.name.clone()).collect();
    let tables: Vec<String> = app.session.project.tables.iter().map(|t| t.dataset.name.clone()).collect();
    if layers.is_empty() && tables.is_empty() {
        ui.label(tl!("No layers with attributes."));
    }
    for name in layers {
        if ui.button(name.as_str()).clicked() {
            load(app, sheet::Link { table: false, name });
            ui.close();
        }
    }
    if !tables.is_empty() {
        ui.separator();
    }
    for name in tables {
        if ui.button(name.as_str()).clicked() {
            load(app, sheet::Link { table: true, name });
            ui.close();
        }
    }
}

/// The linked layer's or table's rows as text (its CSV: a point layer's coordinates first), its
/// id, and its fields' names.
fn linked_rows(app: &RustGisApp, link: &sheet::Link) -> Result<(Vec<Vec<String>>, u32, Vec<String>), String> {
    let found = if link.table {
        let t = app.session.project.tables.iter().find(|t| t.name == link.name || t.dataset.name == link.name);
        t.map(|t| (&t.dataset, t.id))
    } else {
        let l = app.session.map().layers.iter().find(|l| l.name == link.name);
        l.map(|l| (&l.dataset, l.id))
    };
    let (ds, id) = found.ok_or_else(|| crate::i18n::fmt("{name} is no longer in the project.", &[("name", &link.name)]))?;
    let text = rustgis_engine::data::io::to_csv(ds).map_err(|e| e.to_string())?;
    let fields = ds.fields.iter().map(|f| f.name.clone()).collect();
    Ok((sheet::parse_delimited(&text, ','), id, fields))
}

/// The cells of a layer's rows (a header, then a row a feature) and which feature each holds.
fn linked_cells(rows: &[Vec<String>]) -> (Vec<(Pos, String)>, std::collections::BTreeMap<u32, u64>) {
    let mut cells = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            if !v.is_empty() {
                cells.push(((c as u32, r as u32), v.clone()));
            }
        }
    }
    let ids = (1..rows.len()).map(|r| (r as u32, r as u64 - 1)).collect();
    (cells, ids)
}

/// The Spreadsheet on the sheet linked to `link`'s layer or table, loaded again (a new sheet
/// linked to it if there is none): the attribute table's Open in Spreadsheet.
pub(crate) fn open_linked(app: &mut RustGisApp, link: sheet::Link) {
    let found = app.ui.sheet.book.sheets.iter().position(|s| s.link.as_ref() == Some(&link));
    match found {
        Some(i) => {
            app.ui.sheet.book.active = i;
            app.ui.sheet.select((0, 0));
            reload(app);
        }
        None => load(app, link),
    }
    // From its top, wherever the sheet before was scrolled to.
    app.ui.sheet.scroll_to = true;
    crate::doctabs::open(app, crate::doctabs::Doc::Spreadsheet);
}

/// A layer's attributes in a new sheet linked to it (in place of a blank workbook's only sheet).
fn load(app: &mut RustGisApp, link: sheet::Link) {
    let rows = match linked_rows(app, &link) {
        Ok((rows, _, _)) => rows,
        Err(e) => return app.session.notify(e, true),
    };
    let n = rows.len().saturating_sub(1);
    let name = link.name.clone();
    let st = &mut app.ui.sheet;
    let blank = st.book.is_blank();
    let mut sheet_name = name.clone();
    let mut k = 2;
    while !blank && st.book.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&sheet_name)) {
        sheet_name = format!("{name} {k}");
        k += 1;
    }
    let (cells, ids) = linked_cells(&rows);
    let mut new = sheet::Sheet::named(&sheet_name);
    new.cells = cells.into_iter().collect();
    new.ids = ids;
    new.link = Some(link);
    // The header row in bold.
    for c in 0..rows.first().map_or(0, Vec::len) {
        new.fmt.insert((c as u32, 0), sheet::Fmt { bold: true, ..sheet::Fmt::default() });
    }
    st.book.edit_sheets(|sheets, active| {
        if blank {
            sheets.clear();
        }
        sheets.push(new);
        *active = sheets.len() - 1;
    });
    st.select((0, 0));
    let count = n.to_string();
    app.session.notify(crate::i18n::fmt("Loaded {n} rows from {name}", &[("n", &count), ("name", &name)]), false);
}

/// The sheet's linked layer loaded again: its columns take the layer's values now; columns
/// past them (formulas added beside the data) stay.
fn reload(app: &mut RustGisApp) {
    let Some(link) = app.ui.sheet.book.sheet().link.clone() else { return };
    match load_again(app) {
        Ok(n) => {
            app.session.notify(crate::i18n::fmt("Loaded {n} rows from {name}", &[("n", &n.to_string()), ("name", &link.name)]), false);
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// [`reload`], said by its caller: how many rows it has.
fn load_again(app: &mut RustGisApp) -> Result<usize, String> {
    let Some(link) = app.ui.sheet.book.sheet().link.clone() else { return Ok(0) };
    let (rows, _, _) = linked_rows(app, &link)?;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
    let (cells, ids) = linked_cells(&rows);
    app.ui.sheet.book.edit_sheet(|sh| {
        sh.cells.retain(|p, _| p.0 >= width);
        sh.cells.extend(cells);
        sh.ids = ids;
    });
    Ok(rows.len().saturating_sub(1))
}

/// The Data Tools of the sheet's linked layer or table, under the toolbar while open: they act
/// on the layer itself (each change one Undo step), and the sheet loads it again after each.
fn tools_strip(app: &mut RustGisApp, ui: &mut Ui) {
    if !app.ui.sheet.tools.open {
        return;
    }
    let Some(link) = app.ui.sheet.book.sheet().link.clone() else {
        app.ui.sheet.tools.open = false;
        return;
    };
    use crate::table::ViewKey;
    let found = if link.table {
        app.session.project.tables.iter().find(|t| t.name == link.name || t.dataset.name == link.name).map(|t| (ViewKey::Table(t.id), None))
    } else {
        app.session.map().layers.iter().find(|l| l.name == link.name).map(|l| (ViewKey::Layer(l.instance_id()), Some(l.id)))
    };
    let Some((key, layer)) = found else { return };
    let runs = app.ui.sheet.tools.runs;
    // The tools keep their state in the table's place while drawn: swapped in and out.
    std::mem::swap(&mut app.table.tools, &mut app.ui.sheet.tools);
    app.table.tools.layer = layer;
    crate::table::datatools::strip(app, ui, key);
    std::mem::swap(&mut app.table.tools, &mut app.ui.sheet.tools);
    if app.ui.sheet.tools.runs != runs {
        reload(app);
    }
}

/// The most cells one write to a layer changes (a script's lines).
const WRITE_MAX: usize = 10_000;

/// The cells of the active sheet that differ from its linked layer's, as the commands that write
/// them, and how many hold an error.
struct Pending {
    lines: Vec<String>,
    errors: usize,
    /// The layer's rows aren't the ones the sheet was loaded from: some were added or deleted.
    moved: bool,
}

/// What of the active sheet isn't in its linked layer: each cell under a header that names one of
/// its fields, in a row loaded from it, whose value differs from the layer's now.
fn pending(app: &mut RustGisApp, link: &sheet::Link) -> Result<Pending, String> {
    let (now, id, fields) = linked_rows(app, link)?;
    let head_now = now.first().cloned().unwrap_or_default();
    let st = &mut app.ui.sheet;
    let (ext_c, _) = st.book.sheet().extent();
    // Sheet column → (field, its column in the layer's rows now).
    let mut cols = Vec::new();
    for c in 0..ext_c {
        let h = st.book.value((c, 0)).show();
        if fields.contains(&h)
            && let Some(k) = head_now.iter().position(|x| *x == h)
        {
            cols.push((c, h, k));
        }
    }
    let ids: Vec<(u32, u64)> = st.book.sheet().ids.iter().map(|(r, i)| (*r, *i)).collect();
    let key = if link.table { "table" } else { "layer" };
    let (mut lines, mut errors) = (Vec::new(), 0usize);
    // Rows with a changed cell, and those hardly any of whose cells are the layer's.
    let (mut changed, mut other) = (0usize, 0usize);
    let rows = ids.len();
    for (r, row) in ids {
        let Some(was) = usize::try_from(row).ok().and_then(|i| now.get(i + 1)) else { continue };
        let (mut same_here, mut differ_here) = (0usize, 0usize);
        for (c, field, k) in &cols {
            let v = st.book.value((*c, r));
            let old = was.get(*k).map_or("", String::as_str);
            let same = match (&v, sheet::literal(old)) {
                (V::Num(a), V::Num(b)) => (a - b).abs() <= f64::EPSILON * a.abs().max(b.abs()).max(1.0),
                // A yes or no is `true` in the layer, TRUE in the sheet.
                (v, was) => *v == was || v.show() == old,
            };
            if same {
                same_here += usize::from(!old.is_empty());
                continue;
            }
            differ_here += 1;
            let value = match v {
                V::Num(n) => json!(n),
                V::Bool(b) => json!(b),
                V::Empty => Value::Null,
                V::Text(s) => json!(s),
                V::Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            lines.push(format!("edit.setValue {}", json!({key: id, "row": row, "field": field, "value": value})));
        }
        changed += usize::from(differ_here > 0);
        other += usize::from(differ_here > same_here);
    }
    let moved = now.len().saturating_sub(1) < rows || changed >= 3 && cols.len() >= 3 && other * 2 > changed;
    Ok(Pending { lines, errors, moved })
}

/// The sheets linked to a layer or table that hold just what it does: those that may follow it
/// when it changes.
pub(crate) fn in_step(app: &mut RustGisApp, link: &sheet::Link) -> Vec<usize> {
    let was = app.ui.sheet.book.active;
    let all: Vec<usize> =
        app.ui.sheet.book.sheets.iter().enumerate().filter(|(_, s)| s.link.as_ref() == Some(link)).map(|(i, _)| i).collect();
    let mut out = Vec::new();
    for i in all {
        app.ui.sheet.book.active = i;
        if pending(app, link).is_ok_and(|p| p.lines.is_empty() && p.errors == 0 && !p.moved) {
            out.push(i);
        }
    }
    app.ui.sheet.book.active = was;
    out
}

/// Loads those sheets again.
pub(crate) fn follow(app: &mut RustGisApp, sheets: Vec<usize>) {
    let was = app.ui.sheet.book.active;
    for i in sheets {
        app.ui.sheet.book.active = i;
        let _ = load_again(app);
    }
    app.ui.sheet.book.active = was;
}

/// The Spreadsheet at a layer's or table's row and field: on the sheet linked to it, whose cells
/// not written back yet stay as they are.
pub(crate) fn open_at(app: &mut RustGisApp, link: sheet::Link, row: usize, field: &str) {
    let found = app.ui.sheet.book.sheets.iter().position(|s| s.link.as_ref() == Some(&link));
    match found {
        Some(i) => {
            let same = in_step(app, &link);
            app.ui.sheet.book.active = i;
            if same.contains(&i) {
                let _ = load_again(app);
            }
        }
        None => load(app, link),
    }
    let st = &mut app.ui.sheet;
    let (ext_c, _) = st.book.sheet().extent();
    let c = (0..ext_c).find(|c| st.book.value((*c, 0)).show().eq_ignore_ascii_case(field)).unwrap_or(0);
    let r = st.book.sheet().ids.iter().find(|(_, i)| usize::try_from(**i) == Ok(row)).map_or(0, |(r, _)| *r);
    st.select((c, r));
    (st.scroll_to, st.want_focus) = (true, true);
    crate::doctabs::open(app, crate::doctabs::Doc::Spreadsheet);
}

/// What the survey's cleaning says of the cells of the sheet in view: whether each was changed
/// since it was collected (else it is to be looked at), and what is said of it.
fn marked(app: &mut RustGisApp) -> std::rc::Rc<Marked> {
    let at = (app.ui.sheet.book.active, app.ui.sheet.book.generation, app.session.opened, app.session.revision);
    if let Some((k, m)) = &app.ui.sheet.marked
        && *k == at
    {
        return m.clone();
    }
    let mut out = Marked::new();
    if let Some(link) = app.ui.sheet.book.sheet().link.clone() {
        let all = crate::surveyclean::cells(app, link.table, &link.name);
        if !all.is_empty() {
            let st = &mut app.ui.sheet;
            let (ext_c, _) = st.book.sheet().extent();
            let cols: std::collections::HashMap<String, u32> =
                (0..ext_c).map(|c| (st.book.value((c, 0)).show().to_lowercase(), c)).collect();
            let rows: std::collections::HashMap<u64, u32> = st.book.sheet().ids.iter().map(|(r, i)| (*i, *r)).collect();
            for (row, field, changed, what) in all {
                if let (Some(r), Some(c)) = (rows.get(&(row as u64)), cols.get(&field.to_lowercase())) {
                    out.insert((*c, *r), (changed, what));
                }
            }
        }
    }
    let out = std::rc::Rc::new(out);
    app.ui.sheet.marked = Some((at, out.clone()));
    out
}

/// Writes the sheet's changed cells to its linked layer as one change to undo ([`pending`]).
/// Editing must be on for a layer, as for any edit.
fn write_back(app: &mut RustGisApp) {
    let Some(link) = app.ui.sheet.book.sheet().link.clone() else { return };
    let Pending { lines, errors, moved } = match pending(app, &link) {
        Ok(x) => x,
        Err(e) => return app.session.notify(e, true),
    };
    if moved {
        let text = "Records were added to or deleted from {name} since this sheet was loaded, so its rows no longer match. Copy what you typed, click Reload, then type it again.";
        return app.session.notify(crate::i18n::fmt(text, &[("name", &link.name)]), true);
    }
    if errors > 0 {
        app.session.notify(crate::i18n::fmt("{n} cells with errors were not written.", &[("n", &errors.to_string())]), true);
    }
    if lines.is_empty() {
        return app.session.notify(tl!("No changed cells to write.").to_string(), false);
    }
    if lines.len() > WRITE_MAX {
        let n = lines.len().to_string();
        return app.session.notify(crate::i18n::fmt("{n} changed cells: more than one write takes (10,000).", &[("n", &n)]), true);
    }
    let n = lines.len().to_string();
    match app.run("script.run", json!({"script": lines.join("\n")})) {
        Ok(_) => app.session.notify(crate::i18n::fmt("Wrote {n} cells to {name}", &[("n", &n), ("name", &link.name)]), false),
        Err(e) => app.session.notify(e, true),
    }
}

fn sheet_csv(app: &mut RustGisApp) -> (String, String) {
    let st = &mut app.ui.sheet;
    let s = st.book.active;
    let name = st.book.sheet().name.clone();
    (name, sheet::to_csv(&st.book.rows(s)))
}

fn save_as_layer(app: &mut RustGisApp) {
    let (name, csv) = sheet_csv(app);
    if app.ui.sheet.book.sheet().cells.is_empty() {
        return app.session.notify(tl!("This sheet is empty.").to_string(), true);
    }
    let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, csv.as_bytes());
    let file = format!("{}.csv", name.replace(['/', '\\', ':'], " "));
    if let Err(e) = app.run("layer.addDataBytes", json!({"fileName": file, "data": data, "name": name})) {
        app.session.notify(e, true);
    }
}

/// What the Spreadsheet opens.
pub const FILES: [&str; 16] =
    ["xlsx", "xlsm", "xlsb", "xls", "ods", "csv", "tsv", "txt", "dat", "dbf", "json", "geojson", "parquet", "docx", "html", "md"];

fn pick_file(app: &mut RustGisApp) {
    if let Some(open) = &app.services.open_async {
        open("workbook");
    } else if let Some(path) = crate::dialogs::pick_open(&FILES, tl!("Excel, OpenDocument, CSV, dBASE, JSON or a document's tables")) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                open_file(app, &name, &bytes);
            }
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// A workbook's sheets as sheets here, with their formulas, looks and, on the Dashboard, charts;
/// or a delimited text file as one.
pub(crate) fn open_file(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    use rustgis_engine::data::{io, sheets};
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s).to_string();
    let low = name.to_lowercase();
    if rustgis_engine::data::textdoc::is_document(&low) && !low.ends_with(".xls") {
        return crate::docread::tables(app, name, bytes);
    }
    if [".dbf", ".json", ".geojson", ".parquet"].iter().any(|e| low.ends_with(e)) {
        let rows = io::read_bytes(name, bytes).and_then(|(ds, _)| io::to_csv(&ds)).map(|text| sheet::parse_delimited(&text, ','));
        return match rows {
            Ok(rows) => {
                let mut book = sheets::workbook::Book::default();
                let mut one = sheets::workbook::Sheet { name: stem, ..Default::default() };
                for (r, row) in rows.into_iter().enumerate() {
                    for (c, t) in row.into_iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                        let value = sheets::workbook::Held::Text(t);
                        one.cells.push(sheets::workbook::Cell { at: (c as u32, r as u32), value, formula: None });
                    }
                }
                book.sheets.push(one);
                take_in(app, name, book);
            }
            Err(e) => app.session.notify(format!("{name}: {e}"), true),
        };
    }
    let made = if sheets::is_sheet_name(name) || bytes.starts_with(b"PK\x03\x04") {
        sheets::workbook::open(bytes).map_err(|e| e.to_string())
    } else {
        io::delimited_text(name, bytes).map_err(|e| e.to_string()).map(|(text, _)| {
            let rows = sheet::parse_delimited(text.trim_start_matches('\u{feff}'), char::from(io::sniff_delimiter(&text)));
            let mut book = sheets::workbook::Book::default();
            let mut one = sheets::workbook::Sheet { name: stem.clone(), ..Default::default() };
            for (r, row) in rows.into_iter().enumerate() {
                for (c, t) in row.into_iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                    // As it is written: what a formula looks like in a text file is text.
                    let value = sheets::workbook::Held::Text(t);
                    one.cells.push(sheets::workbook::Cell { at: (c as u32, r as u32), value, formula: None });
                }
            }
            book.sheets.push(one);
            book
        })
    };
    match made {
        Ok(book) if book.sheets.iter().all(|s| s.cells.is_empty()) => {
            app.session.notify(crate::i18n::fmt("{name} is empty", &[("name", name)]), true);
        }
        Ok(book) => take_in(app, name, book),
        Err(e) => app.session.notify(format!("{name}: {e}"), true),
    }
}

fn take_in(app: &mut RustGisApp, file: &str, book: rustgis_engine::data::sheets::workbook::Book) {
    use rustgis_engine::data::sheets::workbook::{ChartKind, Held};
    let st = &mut app.ui.sheet;
    let blank = st.book.is_blank();
    let mut names: Vec<String> = if blank { Vec::new() } else { st.book.sheets.iter().map(|s| s.name.clone()).collect() };
    let mut renamed = std::collections::HashMap::new();
    let csv = book.sheets.len() == 1 && !rustgis_engine::data::sheets::is_sheet_name(file);
    let mut formulas = Vec::new();
    let mut new = Vec::new();
    for s in book.sheets {
        let mut name = s.name.clone();
        let mut k = 1;
        while names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            k += 1;
            name = format!("{} {k}", s.name);
        }
        names.push(name.clone());
        renamed.insert(s.name.clone(), name.clone());
        let mut sh = sheet::Sheet::named(&name);
        for c in s.cells {
            let text = match &c.value {
                Held::Number(n) => n.to_string(),
                Held::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
                Held::Text(t) | Held::Error(t) => t.clone(),
            };
            let text = if text.starts_with('=') { format!(" {text}") } else { text };
            match &c.formula {
                Some(f) => {
                    formulas.push((new.len(), c.at, c.value.clone(), text));
                    sh.cells.insert(c.at, format!("={f}"));
                }
                None if text.is_empty() => {}
                None => {
                    sh.cells.insert(c.at, text);
                }
            }
        }
        for (at, l) in s.looks {
            let fmt = sheet::Fmt {
                bold: l.bold,
                italic: l.italic,
                fg: l.fg,
                bg: l.bg,
                dp: l.dp,
                thousands: l.thousands,
                percent: l.percent,
                currency: l.currency,
                date: l.date,
                wrap: l.wrap,
            };
            sh.fmt.insert(at, fmt);
        }
        // Characters to points.
        sh.widths = s.widths.into_iter().map(|(c, w)| (c, (w * 7.0 + 5.0).clamp(24.0, 600.0))).collect();
        sh.heights = s.heights.into_iter().map(|(r, h)| (r, (h / 0.75).clamp(8.0, 800.0))).collect();
        (sh.merges, sh.freeze) = (s.merges, s.freeze);
        new.push(sh);
    }
    let count = new.len();
    let rows: usize = new.iter().map(|s| s.extent().1 as usize).sum();
    let mut start = 0;
    st.book.edit_sheets(|sheets, active| {
        if blank {
            sheets.clear();
        }
        start = sheets.len();
        sheets.extend(new);
        *active = start;
    });
    // A formula this Spreadsheet can't work out, or works out otherwise, keeps the value it had.
    let mut fixed: std::collections::BTreeMap<usize, Vec<(Pos, String)>> = std::collections::BTreeMap::new();
    for (s, at, value, text) in formulas {
        let i = start + s;
        let clock = st.book.sheets.get(i).and_then(|s| s.cells.get(&at)).is_some_and(|f| {
            let f = f.to_uppercase();
            ["TODAY(", "NOW(", "RAND"].iter().any(|k| f.contains(k))
        });
        let same = match (&value, st.book.value_in(i, at)) {
            (Held::Error(t), _) if t.is_empty() => true,
            (_, V::Err(_)) => false,
            (Held::Number(a), V::Num(b)) => clock || (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0),
            (Held::Number(a), V::Empty) => *a == 0.0,
            (_, v) => clock || v.show().trim().eq_ignore_ascii_case(text.trim()),
        };
        if !same {
            fixed.entry(i).or_default().push((at, text));
        }
    }
    let values: usize = fixed.values().map(Vec::len).sum();
    for (i, cells) in fixed {
        st.book.edit_sheet_at(i, |sh| sh.cells.extend(cells));
    }
    // The charts, from the same cells.
    let mut charts = 0;
    let mut cards = Vec::new();
    for c in book.charts.into_iter().take(40) {
        let kind = match c.kind {
            ChartKind::Bar => crate::dashboard::Kind::Bar,
            ChartKind::Line => crate::dashboard::Kind::Line,
            ChartKind::Pie => crate::dashboard::Kind::Pie,
        };
        let Some((v_sheet, v)) = chart_range(&c.values, &renamed) else { continue };
        let names = chart_range(&c.names, &renamed).filter(|(s, n)| *s == v_sheet && n.0.1 == v.0.1 && n.1.1 == v.1.1 && n.0.0 < v.0.0);
        // A card reads the first column of a range and its last.
        let range = names.map_or(v, |(_, n)| (n.0, v.1));
        if v.0.0 == v.1.0 {
            cards.push((kind, format!("'{v_sheet}'!{}:{}", sheet::cell_name(range.0), sheet::cell_name(range.1)), c.title));
            charts += 1;
        }
    }
    let st = &mut app.ui.sheet;
    st.select((0, 0));
    st.scroll_to = true;
    let was = app.ui.doc_tabs.active;
    for (kind, range, title) in cards {
        crate::dashboard::add_sheet_card(app, kind, range, title);
    }
    app.ui.doc_tabs.active = was;
    crate::doctabs::open(app, Doc::Spreadsheet);
    let mut said = if csv {
        crate::i18n::fmt("Opened {name}: {rows} rows", &[("name", file), ("rows", &rows.to_string())])
    } else {
        crate::i18n::fmt("Opened {name}: {n} sheets", &[("name", file), ("n", &count.to_string())])
    };
    if charts > 0 {
        said = format!("{said}. {}", crate::i18n::fmt("{n} charts are on the Dashboard", &[("n", &charts.to_string())]));
    }
    if values > 0 {
        said = format!("{said}. {}", crate::i18n::fmt("{n} formulas are kept as their values", &[("n", &values.to_string())]));
    }
    app.session.notify(said, false);
}

/// A chart's range, `'Sheet 1'!$A$2:$A$9`: its sheet as named here, and its corners.
fn chart_range(t: &str, names: &std::collections::HashMap<String, String>) -> Option<(String, (Pos, Pos))> {
    let (s, cells) = t.rsplit_once('!')?;
    let s = s.trim_matches('\'').replace("''", "'");
    Some((names.get(&s)?.clone(), sheet::range_of(&cells.replace('$', ""))?))
}

/// The workbook as an `.xlsx` file.
fn export_xlsx(app: &mut RustGisApp) {
    use rustgis_engine::data::sheets::workbook::{self as wb, Held};
    let book = &mut app.ui.sheet.book;
    let mut out = wb::Book::default();
    for i in 0..book.sheets.len() {
        let Some(sh) = book.sheets.get(i).cloned() else { continue };
        let mut s = wb::Sheet { name: sh.name, merges: sh.merges, freeze: sh.freeze, ..Default::default() };
        s.heights = sh.heights.iter().map(|(r, h)| (*r, h * 0.75)).collect();
        s.widths = sh.widths.into_iter().map(|(c, w)| (c, ((w - 5.0) / 7.0).max(1.0))).collect();
        for (at, raw) in sh.cells {
            let value = match book.value_in(i, at) {
                V::Empty => continue,
                V::Num(n) => Held::Number(n),
                V::Bool(b) => Held::Bool(b),
                V::Text(t) => Held::Text(t),
                V::Err(e) => Held::Error(e.to_string()),
            };
            s.cells.push(wb::Cell { at, value, formula: raw.strip_prefix('=').map(str::to_string) });
        }
        for (at, f) in sh.fmt.into_iter().filter(|(_, f)| !f.is_plain()) {
            let look = wb::Look {
                bold: f.bold,
                italic: f.italic,
                fg: f.fg,
                bg: f.bg,
                dp: f.dp,
                thousands: f.thousands,
                percent: f.percent,
                currency: f.currency,
                date: f.date,
                wrap: f.wrap,
            };
            s.looks.insert(at, look);
        }
        // A cell's second line shows only where its text wraps.
        let lined: Vec<Pos> = s.cells.iter().filter(|c| matches!(&c.value, Held::Text(t) if t.contains('\n'))).map(|c| c.at).collect();
        for at in lined {
            s.looks.entry(at).or_default().wrap = true;
        }
        out.sheets.push(s);
    }
    let name = out.sheets.first().map(|s| s.name.replace(['/', '\\', ':'], " ")).unwrap_or_default();
    let file = format!("{}.xlsx", if out.sheets.len() == 1 { name } else { "Workbook".to_string() });
    let bytes = match wb::write(&out) {
        Ok(b) => b,
        Err(e) => return app.session.notify(e, true),
    };
    #[cfg(target_arch = "wasm32")]
    {
        app.download_bytes(&file, bytes);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = crate::dialogs::pick_save(&file, &["xlsx"], "Excel") {
        match rustgis_engine::data::io::write_atomic(std::path::Path::new(&path), &bytes) {
            Ok(()) => app.session.notify(crate::i18n::fmt("Saved {name}", &[("name", &path)]), false),
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// The sheet shown as a text file of another kind.
fn export_text(app: &mut RustGisApp, ext: &str) {
    let st = &mut app.ui.sheet;
    let at = st.book.active;
    let name = st.book.sheet().name.clone();
    let rows = st.book.rows(at);
    let head = rows.first().cloned().unwrap_or_default();
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let text = match ext {
        "tsv" => rows
            .iter()
            .map(|r| r.iter().map(|c| c.replace(['\t', '\n'], " ")).collect::<Vec<_>>().join("\t"))
            .collect::<Vec<_>>()
            .join("\n"),
        "json" => {
            // A record a row, by the first row's names; numbers as numbers.
            let value = |c: &String| match c.trim().parse::<f64>() {
                Ok(n) if n.is_finite() && !(c.len() > 1 && c.starts_with('0') && !c.starts_with("0.")) => json!(n),
                _ if c.is_empty() => serde_json::Value::Null,
                _ => json!(c),
            };
            let one = |r: &Vec<String>| head.iter().zip(r).map(|(h, c)| (h.clone(), value(c))).collect::<serde_json::Map<_, _>>();
            serde_json::to_string_pretty(&rows.iter().skip(1).map(one).collect::<Vec<_>>()).unwrap_or_default()
        }
        "md" => {
            let line = |r: &Vec<String>| {
                format!("| {} |", r.iter().map(|c| c.replace('|', "\\|").replace('\n', " ")).collect::<Vec<_>>().join(" | "))
            };
            let mut out = vec![line(&head), format!("|{}", " --- |".repeat(head.len()))];
            out.extend(rows.iter().skip(1).map(line));
            out.join("\n")
        }
        _ => {
            let row = |r: &Vec<String>, tag: &str| {
                format!("<tr>{}</tr>", r.iter().map(|c| format!("<{tag}>{}</{tag}>", esc(c))).collect::<String>())
            };
            let body: Vec<String> = rows.iter().skip(1).map(|r| row(r, "td")).collect();
            format!(
                "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{}</title><style>table{{border-collapse:collapse;font:14px sans-serif}}td,th{{border:1px solid #bbb;padding:.3em .6em}}th{{background:#e8eef5}}</style></head><body><table>\n{}\n{}\n</table></body></html>",
                esc(&name),
                row(&head, "th"),
                body.join("\n")
            )
        }
    };
    let file = format!("{}.{ext}", name.replace(['/', '\\', ':'], " "));
    crate::document::save(app, &file, ext, ext, text.into_bytes());
}

fn export_csv(app: &mut RustGisApp) {
    let (name, csv) = sheet_csv(app);
    let file = format!("{}.csv", name.replace(['/', '\\', ':'], " "));
    #[cfg(target_arch = "wasm32")]
    {
        app.download_bytes(&file, csv.into_bytes());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = crate::dialogs::pick_save(&file, &["csv"], "CSV") {
        match rustgis_engine::data::io::write_atomic(std::path::Path::new(&path), csv.as_bytes()) {
            Ok(()) => app.session.notify(crate::i18n::fmt("Saved {name}", &[("name", &path)]), false),
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// The active cell's name and what it holds, which can be typed into.
fn formula_bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let st = &mut app.ui.sheet;
    ui.horizontal(|ui| {
        let (lo, hi) = st.range();
        let name = if lo == hi { sheet::cell_name(lo) } else { format!("{}:{}", sheet::cell_name(lo), sheet::cell_name(hi)) };
        let (r, _) = ui.allocate_exact_size(vec2(84.0, 22.0), Sense::hover());
        ui.painter().rect(r, 3.0, t.input, Stroke::new(1.0, t.input_border), egui::StrokeKind::Inside);
        ui.painter().text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(12.0), t.text);
        ui.label(egui::RichText::new("fx").italics().color(t.text_dim));
        let id = egui::Id::unique("sheet_formula_bar");
        let mut temp = st.book.raw(st.cur).to_string();
        let editing_here = st.edit.as_ref().is_some_and(|e| !e.in_cell);
        let text = match st.edit.as_mut() {
            Some(e) => &mut e.text,
            None => &mut temp,
        };
        let resp = ui.add(egui::TextEdit::singleline(text).id(id).desired_width(ui.available_width()).font(FontId::monospace(12.5)));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Formula bar")));
        if st.edit.is_none() && (resp.changed() || resp.gained_focus()) {
            st.edit = Some(Edit { text: temp, in_cell: false, fresh: false, typed: false });
        } else if editing_here && resp.lost_focus() {
            finish(st, ui);
        }
    });
}

/// Ends the edit as the key that ended it says: Escape drops it, Enter and Tab keep it and move
/// down or right (Shift: up or left), anything else (a click elsewhere) keeps it.
fn finish(st: &mut State, ui: &Ui) {
    let Some(e) = st.edit.take() else { return };
    let (esc, enter, tab, shift, cmd) = ui.input(|i| {
        (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter), i.key_pressed(Key::Tab), i.modifiers.shift, i.modifiers.command)
    });
    if esc {
        st.want_focus = true;
        return;
    }
    // Ctrl+Enter: the same in every selected cell, a formula moved for each as if copied.
    let (lo, hi) = st.range();
    if enter && cmd && lo != hi && u64::from(hi.0 - lo.0 + 1) * u64::from(hi.1 - lo.1 + 1) <= 100_000 {
        let mut cells = Vec::new();
        for r in lo.1..=hi.1 {
            for c in lo.0..=hi.0 {
                let v = match e.text.strip_prefix('=') {
                    Some(f) => format!("={}", sheet::move_refs(f, i64::from(c) - i64::from(st.cur.0), i64::from(r) - i64::from(st.cur.1))),
                    None => e.text.clone(),
                };
                cells.push(((c, r), v));
            }
        }
        st.book.set(cells);
        st.want_focus = true;
        return;
    }
    st.book.set(vec![(st.cur, e.text)]);
    let d: (i64, i64) = match (enter, tab, shift) {
        (true, _, false) => (0, 1),
        (true, _, true) => (0, -1),
        (_, true, false) => (1, 0),
        (_, true, true) => (-1, 0),
        _ => (0, 0),
    };
    if enter || tab {
        st.select((clamp(i64::from(st.cur.0) + d.0, MAX_COLS), clamp(i64::from(st.cur.1) + d.1, MAX_ROWS)));
        st.want_focus = true;
        st.scroll_to = true;
    }
}

/// Where a pointer is on the grid.
#[derive(Clone, Copy)]
enum Hit {
    Cell(Pos),
    Column(u32),
    Row(u32),
    Corner,
    /// A column's right edge in the header: its width can be dragged.
    Edge(u32),
    /// A row's bottom edge beside its number: its height can be dragged.
    RowEdge(u32),
}

fn grid(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let marks = marked(app);
    let st = &mut app.ui.sheet;
    let (ext_c, ext_r) = st.book.sheet().extent();
    let ncols = (ext_c + 8).max(26).max(st.cur.0.max(st.end.0) + 2).min(MAX_COLS);
    let nrows = (ext_r + 30).max(100).max(st.cur.1.max(st.end.1) + 2).min(MAX_ROWS);
    // The rows a filter leaves shown, worked out again when a cell or the filter changes.
    let here = st.book.active;
    if !matches!(&st.vis, Some((s, g, _, _)) if *s == here && *g == st.book.generation) {
        let v = st.book.shown_rows(here);
        st.vis = Some((here, st.book.generation, ext_r, v));
    }
    let cache = st.vis.take();
    let rows = Rows { vis: cache.as_ref().and_then(|c| c.3.as_deref()), ext: cache.as_ref().map_or(ext_r, |c| c.2) };
    let nd = rows.disp(nrows).max(1);
    let filter_row = st.book.sheet().filter_row;
    let filtered: std::collections::BTreeSet<u32> = st.book.sheet().filters.keys().copied().collect();
    let widths = st.book.sheet().widths.clone();
    let mut xs = Vec::with_capacity(ncols as usize + 1);
    let mut x = 0.0;
    xs.push(x);
    for c in 0..ncols {
        x += widths.get(&c).copied().unwrap_or(COL_W);
        xs.push(x);
    }
    let tall = tall_rows(st, ui, &rows, &xs);
    let total = vec2(ROW_HEAD_W + x, HEAD_H + tall.top(nd));
    egui::ScrollArea::both().id_salt("sheet_grid").auto_shrink([false, false]).show_viewport(ui, |ui, vp| {
        let (rect, resp) = ui.allocate_exact_size(total, Sense::click_and_drag());
        let o = rect.min;
        let painter = ui.painter().clone();
        let clip = ui.clip_rect();
        let col_at = |x: f32| -> u32 { (xs.partition_point(|v| *v <= x).saturating_sub(1) as u32).min(ncols - 1) };
        let cell_rect = |p: Pos| {
            let (x0, x1) = (xs.get(p.0 as usize).copied().unwrap_or(0.0), xs.get(p.0 as usize + 1).copied().unwrap_or(0.0));
            let d = rows.disp(p.1);
            Rect::from_min_max(o + vec2(ROW_HEAD_W + x0, HEAD_H + tall.top(d)), o + vec2(ROW_HEAD_W + x1, HEAD_H + tall.top(d + 1)))
        };
        // The cells in view.
        let r0 = tall.at((vp.min.y - HEAD_H).max(0.0)).min(nd - 1);
        let r1 = (tall.at(vp.max.y) + 2).min(nd);
        let mut filter_buttons: Vec<(Rect, u32)> = Vec::new();
        let c0 = col_at((vp.min.x - ROW_HEAD_W).max(0.0));
        let c1 = (col_at(vp.max.x) + 1).min(ncols);
        let font = FontId::proportional(12.5);
        let sheet_now = st.book.sheet();
        let merges = sheet_now.merges.clone();
        let rules = sheet_now.rules.clone();
        let freeze = sheet_now.freeze;
        let lists = sheet_now.lists.clone();
        let merged = |p: Pos| merges.iter().any(|(a, b)| p.0 >= a.0 && p.0 <= b.0 && p.1 >= a.1 && p.1 <= b.1);
        // The numbers' range of each colour scale and bar rule, worked out again on a change.
        let here_gen = (st.book.active, st.book.generation);
        if st.rule_spans.0 != here_gen || st.rule_spans.1.len() != rules.len() {
            let spans = rules.iter().map(|r| rule_span(&mut st.book, r)).collect();
            st.rule_spans = (here_gen, spans);
        }
        let spans = st.rule_spans.1.clone();
        for d in r0..r1 {
            let r = rows.row(d);
            for c in c0..c1 {
                if merged((c, r)) {
                    continue;
                }
                let f = st.book.sheet().fmt.get(&(c, r)).cloned();
                let cr = cell_rect((c, r));
                let v = st.book.value((c, r));
                if let Some((changed, _)) = marks.get(&(c, r)) {
                    let color = if *changed { t.green } else { t.amber };
                    painter.with_clip_rect(cr.intersect(clip)).rect_filled(cr, 0.0, color.gamma_multiply(0.22));
                }
                paint_cell(&painter, clip, cr, &v, f.as_ref(), t, &font, false, &rules, &spans, (c, r));
            }
        }
        // Grid lines.
        let line = Stroke::new(1.0, t.border);
        let (left, right) = (o.x + ROW_HEAD_W, o.x + ROW_HEAD_W + xs.get(c1 as usize).copied().unwrap_or(0.0));
        let (top, bottom) = (o.y + HEAD_H + tall.top(r0), o.y + HEAD_H + tall.top(r1));
        for r in r0..=r1 {
            let y = o.y + HEAD_H + tall.top(r);
            painter.hline(left.max(clip.min.x)..=right, y, line);
        }
        for c in c0..=c1 {
            let x = o.x + ROW_HEAD_W + xs.get(c as usize).copied().unwrap_or(0.0);
            painter.vline(x, top.max(clip.min.y)..=bottom, line);
        }
        // Merged cells: their area cleared of lines, the top-left cell's value across it.
        for (a, b) in &merges {
            let area = cell_rect(*a).union(cell_rect(*b));
            if !area.intersects(clip) || rows.hidden(a.1) {
                continue;
            }
            let f = st.book.sheet().fmt.get(a).cloned();
            painter.with_clip_rect(clip).rect_filled(area.shrink(0.5), 0.0, f.as_ref().and_then(|f| f.bg).map_or(t.pane, rgb));
            let v = st.book.value(*a);
            paint_cell(&painter, clip, area, &v, f.as_ref(), t, &font, true, &rules, &spans, *a);
            painter.with_clip_rect(clip).rect_stroke(area, 0.0, line, egui::StrokeKind::Inside);
        }
        // The filter's buttons in its header row's cells.
        if let Some(h) = filter_row.filter(|h| (r0..r1).contains(&rows.disp(*h)) && !rows.hidden(*h)) {
            for c in c0..c1.min(ext_c.max(1)) {
                let cr = cell_rect((c, h));
                let b = Rect::from_min_size(pos2(cr.max.x - 17.0, cr.min.y + 3.0), vec2(14.0, cr.height() - 6.0));
                let on = filtered.contains(&c);
                painter.rect(
                    b,
                    2.0,
                    if on { t.accent.gamma_multiply(0.3) } else { t.pane_header },
                    Stroke::new(1.0, t.border_strong),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    if on { "▼" } else { "▾" },
                    FontId::proportional(10.0),
                    if on { t.accent } else { t.text_dim },
                );
                filter_buttons.push((b, c));
            }
        }
        // The selection.
        let (lo, hi) = st.range();
        let sel = cell_rect(lo).union(cell_rect(hi));
        if lo != hi {
            painter.rect_filled(sel, 0.0, t.accent.gamma_multiply(0.12));
        }
        painter.rect_stroke(sel, 0.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        if lo != hi {
            painter.rect_stroke(cell_rect(st.cur), 0.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        }
        // The fill handle at the selection's corner, and the area a drag of it fills.
        let handle = Rect::from_center_size(sel.max - vec2(1.0, 1.0), vec2(7.0, 7.0));
        painter.rect_filled(handle, 1.0, t.accent);
        painter.rect_stroke(handle, 1.0, Stroke::new(1.0, t.pane), egui::StrokeKind::Outside);
        if let Some((to, _)) = st.fill_to {
            painter.rect_stroke(cell_rect(lo).union(cell_rect(to)), 0.0, Stroke::new(1.5, t.text_dim), egui::StrokeKind::Inside);
        }
        // Headers, kept in view as the cells scroll.
        let head_y = o.y + vp.min.y;
        let head_x = o.x + vp.min.x;
        // Frozen rows, kept under the column letters as the rest scroll.
        let frozen_h = if freeze > 0 && vp.min.y > 0.5 { tall.top(freeze) } else { 0.0 };
        if frozen_h > 0.0 {
            let band = Rect::from_min_size(pos2(head_x, head_y + HEAD_H), vec2(vp.width(), frozen_h));
            painter.rect_filled(band, 0.0, t.pane);
            for r in 0..freeze {
                let dy = head_y + HEAD_H + tall.top(r) - cell_rect((0, r)).min.y;
                for c in c0..c1 {
                    let cr = cell_rect((c, r)).translate(vec2(0.0, dy));
                    let f = st.book.sheet().fmt.get(&(c, r)).cloned();
                    let v = st.book.value((c, r));
                    paint_cell(&painter, band, cr, &v, f.as_ref(), t, &font, false, &rules, &spans, (c, r));
                    painter.with_clip_rect(band).rect_stroke(cr, 0.0, line, egui::StrokeKind::Inside);
                }
            }
            painter.hline(head_x..=head_x + vp.width(), band.max.y, Stroke::new(2.0, t.border_strong));
        }
        // The active cell's drop-down button, when it is in a list's area.
        let mut list_button: Option<(Rect, Vec<String>)> = None;
        if st.edit.is_none()
            && let Some((_, _, values)) =
                lists.iter().find(|(a, b, _)| st.cur.0 >= a.0 && st.cur.0 <= b.0 && st.cur.1 >= a.1 && st.cur.1 <= b.1)
        {
            let cr = cell_rect(st.cur);
            let b = Rect::from_min_size(pos2(cr.max.x + 1.0, cr.min.y + 2.0), vec2(16.0, cr.height() - 4.0));
            painter.rect(b, 2.0, t.pane_header, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
            painter.text(b.center(), Align2::CENTER_CENTER, "▾", FontId::proportional(11.0), t.text);
            list_button = Some((b, values.clone()));
        }
        let head = Rect::from_min_size(pos2(head_x, head_y), vec2(vp.width(), HEAD_H));
        painter.rect_filled(head, 0.0, t.pane_header);
        let small = FontId::proportional(11.5);
        for c in c0..c1 {
            let cr = cell_rect((c, 0));
            let hr = Rect::from_x_y_ranges(cr.x_range(), head_y..=head_y + HEAD_H);
            if (lo.0..=hi.0).contains(&c) {
                painter.rect_filled(hr, 0.0, t.accent.gamma_multiply(0.2));
            }
            painter.vline(hr.max.x, hr.y_range(), line);
            painter.text(hr.center(), Align2::CENTER_CENTER, sheet::col_name(c), small.clone(), t.text_dim);
        }
        let side = Rect::from_min_size(pos2(head_x, head_y + HEAD_H), vec2(ROW_HEAD_W, vp.height()));
        painter.rect_filled(side, 0.0, t.pane_header);
        for d in r0..r1 {
            let r = rows.row(d);
            let cr = cell_rect((0, r));
            let hr = Rect::from_x_y_ranges(head_x..=head_x + ROW_HEAD_W, cr.y_range());
            if hr.max.y < head_y + HEAD_H {
                continue;
            }
            if (lo.1..=hi.1).contains(&r) {
                painter.rect_filled(hr, 0.0, t.accent.gamma_multiply(0.2));
            }
            painter.hline(hr.x_range(), hr.max.y, line);
            // Row numbers in the accent colour while a filter hides rows, as Excel's blue.
            let ink = if rows.vis.is_some() && filter_row.is_some_and(|h| r > h) { t.accent } else { t.text_dim };
            painter.text(hr.center(), Align2::CENTER_CENTER, (r + 1).to_string(), small.clone(), ink);
        }
        for r in 0..if frozen_h > 0.0 { freeze } else { 0 } {
            let hr = Rect::from_min_size(pos2(head_x, head_y + HEAD_H + tall.top(r)), vec2(ROW_HEAD_W, tall.top(r + 1) - tall.top(r)));
            painter.rect_filled(hr, 0.0, t.pane_header);
            painter.hline(hr.x_range(), hr.max.y, line);
            painter.text(hr.center(), Align2::CENTER_CENTER, (r + 1).to_string(), small.clone(), t.text_dim);
        }
        painter.rect_filled(Rect::from_min_size(pos2(head_x, head_y), vec2(ROW_HEAD_W, HEAD_H)), 0.0, t.pane_header);
        painter.hline(head_x..=head_x + vp.width(), head_y + HEAD_H, Stroke::new(1.0, t.border_strong));
        painter.vline(head_x + ROW_HEAD_W, head_y..=head_y + vp.height(), Stroke::new(1.0, t.border_strong));

        // The pointer.
        let hit = |pos: egui::Pos2| -> Hit {
            let (x, y) = (pos.x - o.x, pos.y - o.y);
            let in_head = y - vp.min.y < HEAD_H;
            let in_side = x - vp.min.x < ROW_HEAD_W;
            let c = col_at((x - ROW_HEAD_W).max(0.0));
            let in_band = y - vp.min.y - HEAD_H;
            let r = if frozen_h > 0.0 && in_band >= 0.0 && in_band < frozen_h {
                tall.at(in_band)
            } else {
                rows.row(tall.at((y - HEAD_H).max(0.0)).min(nd - 1))
            };
            match (in_head, in_side) {
                (true, true) => Hit::Corner,
                (true, false) => {
                    let right = ROW_HEAD_W + xs.get(c as usize + 1).copied().unwrap_or(0.0);
                    let left = ROW_HEAD_W + xs.get(c as usize).copied().unwrap_or(0.0);
                    if (x - right).abs() < 4.0 {
                        Hit::Edge(c)
                    } else if c > 0 && (x - left).abs() < 4.0 {
                        Hit::Edge(c - 1)
                    } else {
                        Hit::Column(c)
                    }
                }
                (false, true) => {
                    let cr = cell_rect((0, r));
                    let (top, bottom) = (cr.min.y - o.y, cr.max.y - o.y);
                    let d = rows.disp(r);
                    if frozen_h > 0.0 && in_band < frozen_h {
                        Hit::Row(r)
                    } else if bottom - y < 4.0 {
                        Hit::RowEdge(r)
                    } else if d > 0 && y - top < 3.0 {
                        Hit::RowEdge(rows.row(d - 1))
                    } else {
                        Hit::Row(r)
                    }
                }
                (false, false) => Hit::Cell((c, r)),
            }
        };
        let (pressed, down, double, shift, pointer) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.button_double_clicked(egui::PointerButton::Primary),
                i.modifiers.shift,
                i.pointer.interact_pos(),
            )
        });
        if let Some(pos) =
            pointer.filter(|_| resp.hovered() || st.dragging || st.resize.is_some() || st.resize_row.is_some() || st.fill_drag)
        {
            let h = hit(pos);
            let on_handle = handle.expand(3.0).contains(pos);
            if matches!(h, Hit::Edge(_)) || st.resize.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            } else if matches!(h, Hit::RowEdge(_)) || st.resize_row.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            } else if on_handle || st.fill_drag {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            let filter_hit = filter_buttons.iter().find(|(b, _)| b.contains(pos)).map(|(_, c)| *c);
            let list_hit = list_button.as_ref().filter(|(b, _)| b.contains(pos)).map(|(_, v)| v.clone());
            if pressed
                && resp.hovered()
                && let Some(values) = list_hit
            {
                // A drop-down list's values, as a filter's list without its boxes.
                let values = values.into_iter().map(|v| (v, 0)).collect();
                st.filter_pop = Some(FilterPop { col: LIST_POP, at: pos + vec2(-12.0, 12.0), search: String::new(), values, fresh: true });
            } else if pressed
                && resp.hovered()
                && let Some(c) = filter_hit
            {
                let values = st.book.column_values(st.book.active, c);
                st.filter_pop = Some(FilterPop { col: c, at: pos + vec2(-12.0, 12.0), search: String::new(), values, fresh: true });
            } else if pressed && resp.hovered() && on_handle && st.edit.is_none() {
                resp.request_focus();
                st.fill_drag = true;
                st.fill_to = None;
            } else if down && st.fill_drag {
                if let Hit::Cell(p) = h {
                    let (dr, dc) = (i64::from(p.1) - i64::from(hi.1), i64::from(p.0) - i64::from(hi.0));
                    st.fill_to = if dr > 0 && dr >= dc {
                        Some(((hi.0, p.1), true))
                    } else if dc > 0 {
                        Some(((p.0, hi.1), false))
                    } else {
                        None
                    };
                }
            } else if pressed && resp.hovered() {
                // A cell being typed in keeps what was typed as it loses the focus.
                if !st.edit.as_ref().is_some_and(|e| e.in_cell) {
                    resp.request_focus();
                }
                match h {
                    Hit::Cell(p) => {
                        if shift {
                            st.end = p;
                        } else {
                            st.select(p);
                        }
                        st.dragging = true;
                    }
                    Hit::Column(c) => {
                        st.cur = (c, 0);
                        st.end = (c, ext_r.max(1) - 1);
                    }
                    Hit::Row(r) => {
                        st.cur = (0, r);
                        st.end = (ext_c.max(1) - 1, r);
                    }
                    Hit::Corner => {
                        st.cur = (0, 0);
                        st.end = (ext_c.max(1) - 1, ext_r.max(1) - 1);
                    }
                    Hit::Edge(c) => st.resize = Some((c, widths.get(&c).copied().unwrap_or(COL_W), pos.x)),
                    Hit::RowEdge(r) => st.resize_row = Some((r, cell_rect((0, r)).height(), pos.y)),
                }
            } else if down && st.dragging {
                if let Hit::Cell(p) = h {
                    st.end = p;
                }
            } else if down && let Some((c, w0, x0)) = st.resize {
                let w = (w0 + pos.x - x0).clamp(28.0, 800.0);
                if let Some(sh) = st.book.sheets.get_mut(st.book.active) {
                    sh.widths.insert(c, w);
                }
            }
            if down
                && let Some((r, h0, y0)) = st.resize_row
                && (pos.y - y0).abs() > 1.0
                && let Some(sh) = st.book.sheets.get_mut(st.book.active)
            {
                sh.heights.insert(r, (h0 + pos.y - y0).clamp(10.0, 800.0));
            }
            // An edge double-clicked: as high, or wide, as what it holds.
            if double && resp.hovered() {
                match h {
                    Hit::RowEdge(r) => {
                        st.resize_row = None;
                        st.book.edit_sheet(|sh| {
                            sh.heights.remove(&r);
                        });
                    }
                    Hit::Edge(c) => {
                        st.resize = None;
                        st.cur = (c, 0);
                        st.end = (c, ext_r.max(1) - 1);
                        st.menu = Some(Menu::AutoFit);
                    }
                    _ => {}
                }
            }
            if double
                && resp.hovered()
                && let Hit::Cell(p) = h
            {
                st.select(p);
                let text = st.book.raw(p).to_string();
                st.edit = Some(Edit { text, in_cell: true, fresh: true, typed: false });
            }
        }
        // A right-click: on a cell outside the selection, a row's or a column's number, selects
        // it first, then the menu opens.
        if resp.secondary_clicked()
            && let Some(pos) = pointer
        {
            let (lo, hi) = st.range();
            let inside = |p: Pos| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1;
            match hit(pos) {
                Hit::Cell(p) => {
                    st.target = Target::Cell;
                    if !inside(p) {
                        st.select(p);
                    }
                }
                Hit::Column(c) | Hit::Edge(c) => {
                    st.target = Target::Column;
                    if !(lo.1 == 0 && (lo.0..=hi.0).contains(&c) && hi.1 + 1 >= ext_r.max(1)) {
                        st.cur = (c, 0);
                        st.end = (c, ext_r.max(1) - 1);
                    }
                }
                Hit::Row(r) | Hit::RowEdge(r) => {
                    st.target = Target::Row;
                    if !(lo.0 == 0 && (lo.1..=hi.1).contains(&r)) {
                        st.cur = (0, r);
                        st.end = (ext_c.max(1) - 1, r);
                    }
                }
                Hit::Corner => st.target = Target::Cell,
            }
            st.edit = None;
        }
        resp.context_menu(|ui| cell_menu(st, ui));
        if !down {
            if st.fill_drag
                && let Some((to, down)) = st.fill_to
            {
                st.book.fill(lo, hi, to, down);
                st.cur = lo;
                st.end = to;
            }
            st.fill_drag = false;
            st.fill_to = None;
            st.dragging = false;
            st.resize = None;
            st.resize_row = None;
        }
        // The box a cell is typed into, over it.
        if let Some(mut e) = st.edit.take() {
            if e.in_cell {
                let cr = cell_rect(st.cur);
                let w = cr.width().max(e.text.chars().count() as f32 * 7.5 + 16.0).min(480.0);
                let lines = e.text.split('\n').count();
                let r = Rect::from_min_size(cr.min, vec2(w, cr.height().max(lines_h(lines))));
                painter.rect(r, 0.0, t.input, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(4.0, 2.0))));
                let id = egui::Id::unique("sheet_cell_edit");
                // The arrows while typing, as Excel: Up and Down always end the edit and move;
                // Left and Right too when the typing replaced the cell. Taken before the box
                // moves its cursor with them.
                let arrow = if !e.fresh && ui.memory(|m| m.has_focus(id)) {
                    ui.input_mut(|i| {
                        let mut d = None;
                        for (key, dc, dr, always) in [
                            (Key::ArrowUp, 0, -1, true),
                            (Key::ArrowDown, 0, 1, true),
                            (Key::ArrowLeft, -1, 0, false),
                            (Key::ArrowRight, 1, 0, false),
                        ] {
                            // (In several lines, Up and Down go between them.)
                            if ((always && lines == 1) || e.typed) && d.is_none() && i.consume_key(Modifiers::NONE, key) {
                                d = Some((dc, dr));
                            }
                        }
                        d
                    })
                } else {
                    None
                };
                if let Some((dc, dr)) = arrow {
                    st.book.set(vec![(st.cur, e.text)]);
                    st.select((clamp(i64::from(st.cur.0) + dc, MAX_COLS), clamp(i64::from(st.cur.1) + dr, MAX_ROWS)));
                    st.want_focus = true;
                    st.scroll_to = true;
                    ui.memory_mut(|m| m.surrender_focus(id));
                    return;
                }
                // Enter ends the typing; Alt+Enter starts a new line.
                let enter = !e.fresh && ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.alt);
                let mut out = egui::TextEdit::multiline(&mut e.text)
                    .id(id)
                    .desired_rows(1)
                    .return_key(egui::KeyboardShortcut::new(Modifiers::ALT, Key::Enter))
                    .frame(egui::Frame::NONE)
                    .font(font.clone())
                    .desired_width(r.width() - 8.0)
                    .show(&mut child);
                if e.fresh {
                    e.fresh = false;
                    out.response.request_focus();
                    let n = e.text.chars().count();
                    out.state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
                    out.state.store(ui.ctx(), id);
                    st.edit = Some(e);
                } else if enter || out.response.lost_focus() {
                    st.edit = Some(e);
                    ui.memory_mut(|m| m.surrender_focus(id));
                    finish(st, ui);
                } else {
                    st.edit = Some(e);
                }
            } else {
                st.edit = Some(e);
            }
        }
        if st.scroll_to {
            st.scroll_to = false;
            let target = cell_rect(st.end);
            // Past the headers kept in view, so the cell isn't left under them.
            ui.scroll_to_rect(Rect::from_min_max(target.min - vec2(ROW_HEAD_W, HEAD_H), target.max), None);
        }
        if st.want_focus && st.edit.is_none() {
            st.want_focus = false;
            resp.request_focus();
        }
        if resp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
                )
            });
        }
        st.focused = resp.has_focus();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Grid, true, tl!("Spreadsheet cells")));
    });
    if st.vis.is_none() {
        st.vis = cache;
    }
}

/// A cell drawn in `cr`: its fill, its conditional formats, and its value as its format writes
/// it (`center`: centred, as a merged area's).
#[expect(clippy::too_many_arguments, reason = "what one cell is drawn with")]
fn paint_cell(
    painter: &egui::Painter,
    clip: Rect,
    cr: Rect,
    v: &V,
    f: Option<&sheet::Fmt>,
    t: &Tokens,
    font: &FontId,
    center: bool,
    rules: &[sheet::Rule],
    spans: &[Option<(f64, f64)>],
    at: Pos,
) {
    let pc = painter.with_clip_rect(cr.intersect(clip));
    if let Some(bg) = f.and_then(|f| f.bg) {
        pc.rect_filled(cr, 0.0, rgb(bg));
    }
    let num = match v {
        V::Num(n) => Some(*n),
        _ => None,
    };
    let mut bar = None;
    for (k, rule) in rules.iter().enumerate() {
        if !rule.covers(at) {
            continue;
        }
        let span = spans.get(k).copied().flatten();
        match &rule.kind {
            sheet::RuleKind::Scale => {
                if let (Some(n), Some((lo, hi))) = (num, span) {
                    pc.rect_filled(cr, 0.0, scale_color(n, lo, hi));
                }
            }
            sheet::RuleKind::Bars => {
                if let (Some(n), Some((lo, hi))) = (num, span) {
                    let lo = lo.min(0.0);
                    bar = Some(if hi > lo { ((n - lo) / (hi - lo)).clamp(0.0, 1.0) as f32 } else { 1.0 });
                }
            }
            sheet::RuleKind::Greater(x, c) => {
                if num.is_some_and(|n| n > *x) {
                    pc.rect_filled(cr, 0.0, rgb(*c));
                }
            }
            sheet::RuleKind::Less(x, c) => {
                if num.is_some_and(|n| n < *x) {
                    pc.rect_filled(cr, 0.0, rgb(*c));
                }
            }
            sheet::RuleKind::Equal(x, c) => {
                if *v != V::Empty && sheet::shown(v, f).trim().eq_ignore_ascii_case(x.trim()) {
                    pc.rect_filled(cr, 0.0, rgb(*c));
                }
            }
        }
    }
    if let Some(frac) = bar {
        let w = ((cr.width() - 4.0) * frac).max(1.0);
        pc.rect_filled(
            Rect::from_min_size(cr.min + vec2(2.0, 4.0), vec2(w, cr.height() - 8.0)),
            2.0,
            egui::Color32::from_rgba_unmultiplied(99, 142, 198, 150),
        );
    }
    if *v == V::Empty {
        return;
    }
    let (align, x, mut color) = match v {
        _ if center => (Align2::CENTER_CENTER, cr.center().x, t.text),
        V::Num(_) => (Align2::RIGHT_CENTER, cr.max.x - 5.0, t.text),
        V::Err(_) => (Align2::CENTER_CENTER, cr.center().x, t.red),
        V::Bool(_) => (Align2::CENTER_CENTER, cr.center().x, t.text),
        _ => (Align2::LEFT_CENTER, cr.min.x + 5.0, t.text),
    };
    if let V::Err(_) = v {
        color = t.red;
    }
    if let Some(fg) = f.and_then(|f| f.fg) {
        color = rgb(fg);
    }
    let text = sheet::shown(v, f);
    let p = painter.with_clip_rect(cr.shrink(1.0).intersect(clip));
    if f.is_some_and(|f| f.wrap) || text.contains('\n') {
        let g = wrapped(painter.ctx(), text, f, color, cr.width());
        let at = align.anchor_size(pos2(x, cr.center().y), g.size()).min;
        // (More lines than its height holds: from the first.)
        p.galley(pos2(at.x, at.y.max(cr.min.y + 2.0)), g, color);
        return;
    }
    match f.filter(|f| f.bold || f.italic) {
        Some(f) => {
            let font_id = if f.bold { crate::theme::semibold(12.5) } else { font.clone() };
            let job =
                egui::text::LayoutJob::single_section(text, egui::TextFormat { font_id, color, italics: f.italic, ..Default::default() });
            let g = p.layout_job(job);
            let at = align.anchor_size(pos2(x, cr.center().y), g.size()).min;
            p.galley(at, g, color);
        }
        None => {
            p.text(pos2(x, cr.center().y), align, text, font.clone(), color);
        }
    }
}

/// A cell's text in its lines, within `width` where its format wraps it.
fn wrapped(ctx: &egui::Context, text: String, f: Option<&sheet::Fmt>, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let bold = f.is_some_and(|f| f.bold);
    let font_id = if bold { crate::theme::semibold(12.5) } else { FontId::proportional(12.5) };
    let look = egui::TextFormat { font_id, color, italics: f.is_some_and(|f| f.italic), ..Default::default() };
    let width = if f.is_some_and(|f| f.wrap) { (width - 10.0).max(12.0) } else { f32::INFINITY };
    let mut job = egui::text::LayoutJob::single_section(text, look);
    job.wrap.max_width = width;
    crate::paper::set_lines(ctx, job, width, false)
}

/// The rows of a height of their own: set by hand, or as their cells' lines take.
fn tall_rows(st: &mut State, ui: &Ui, rows: &Rows, xs: &[f32]) -> std::rc::Rc<Tall> {
    use std::hash::{Hash as _, Hasher as _};
    let mut set = std::hash::DefaultHasher::new();
    let sh = st.book.sheet();
    for (k, v) in sh.widths.iter().chain(&sh.heights) {
        (k, v.to_bits()).hash(&mut set);
    }
    let key = (st.book.active, st.book.generation, rows.vis.map_or(u32::MAX, |v| v.len() as u32), set.finish());
    if let Some((k, t)) = &st.tall
        && *k == key
    {
        return t.clone();
    }
    let mut high: std::collections::BTreeMap<u32, f32> = std::collections::BTreeMap::new();
    let wraps = |p: &Pos| sh.fmt.get(p).is_some_and(|f| f.wrap);
    let formulas = sh.cells.values().filter(|v| v.starts_with('=')).take(5001).count() <= 5000;
    // (A merged area's text has the area's room.)
    let merged = |p: &Pos| sh.merges.iter().any(|(a, b)| p.0 >= a.0 && p.0 <= b.0 && p.1 >= a.1 && p.1 <= b.1);
    let look: Vec<Pos> = sh
        .cells
        .iter()
        .filter(|(p, v)| v.contains('\n') || wraps(p) || (formulas && v.starts_with('=')))
        .map(|(p, _)| *p)
        .filter(|p| !sh.heights.contains_key(&p.1) && !merged(p))
        .take(50_000)
        .collect();
    let set = sh.heights.clone();
    for p in look {
        let f = st.book.sheet().fmt.get(&p).cloned();
        let text = sheet::shown(&st.book.value(p), f.as_ref());
        let lines = if f.as_ref().is_some_and(|f| f.wrap) {
            let w = xs.get(p.0 as usize + 1).zip(xs.get(p.0 as usize)).map_or(COL_W, |(b, a)| b - a);
            wrapped(ui.ctx(), text, f.as_ref(), egui::Color32::BLACK, w).rows.len()
        } else {
            text.split('\n').count()
        };
        if lines > 1 {
            let h = high.entry(p.1).or_insert(ROW_H);
            *h = h.max(lines_h(lines));
        }
    }
    high.extend(set);
    let mut tall = Tall::default();
    let mut more = 0.0;
    for (r, h) in high {
        if !rows.hidden(r) {
            tall.0.push((rows.disp(r), more, h));
            more += h - ROW_H;
        }
    }
    let tall = std::rc::Rc::new(tall);
    // (The values are worked out by now, so the generation is the one drawn.)
    st.tall = Some((key, tall.clone()));
    tall
}

/// A colour scale's colour: red at the lowest, yellow half way, green at the highest.
fn scale_color(n: f64, lo: f64, hi: f64) -> egui::Color32 {
    let k = if hi > lo { ((n - lo) / (hi - lo)).clamp(0.0, 1.0) as f32 } else { 0.5 };
    let mix = |a: [f32; 3], b: [f32; 3], u: f32| {
        egui::Color32::from_rgb((a[0] + (b[0] - a[0]) * u) as u8, (a[1] + (b[1] - a[1]) * u) as u8, (a[2] + (b[2] - a[2]) * u) as u8)
    };
    let (red, yellow, green) = ([248.0, 105.0, 107.0], [255.0, 235.0, 132.0], [99.0, 190.0, 123.0]);
    if k < 0.5 { mix(red, yellow, k * 2.0) } else { mix(yellow, green, (k - 0.5) * 2.0) }
}

/// The lowest and highest number in a colour scale's or bars' range (none for other rules, or a
/// range of more than 200,000 filled cells).
fn rule_span(book: &mut Book, rule: &sheet::Rule) -> Option<(f64, f64)> {
    if !matches!(rule.kind, sheet::RuleKind::Scale | sheet::RuleKind::Bars) {
        return None;
    }
    let cells: Vec<Pos> = book.sheet().cells.keys().filter(|p| rule.covers(**p)).copied().collect();
    if cells.len() > 200_000 {
        return None;
    }
    let mut span: Option<(f64, f64)> = None;
    for p in cells {
        if let V::Num(n) = book.value(p)
            && n.is_finite()
        {
            span = Some(span.map_or((n, n), |(lo, hi)| (lo.min(n), hi.max(n))));
        }
    }
    span
}

/// The right-click menu of the cells, a column's letter or a row's number: the clipboard,
/// inserting and deleting, clearing, sorting, filtering, a PivotTable and a chart.
fn cell_menu(st: &mut State, ui: &mut Ui) {
    let pick = |st: &mut State, ui: &mut Ui, label: &str, m: Menu| {
        if ui.button(tl!(label)).clicked() {
            st.menu = Some(m);
            ui.close();
        }
    };
    let (lo, hi) = st.range();
    let (rows, cols) = (hi.1 - lo.1 + 1, hi.0 - lo.0 + 1);
    if ui.button(tl!("Cut")).clicked() {
        st.acts.push(Act::Cut);
        ui.close();
    }
    if ui.button(tl!("Copy")).clicked() {
        st.acts.push(Act::Copy);
        ui.close();
    }
    let clip = st.clip.as_ref().map(|c| c.0.clone());
    if ui.add_enabled(clip.is_some(), egui::Button::new(tl!("Paste"))).clicked() {
        if let Some(text) = clip.clone() {
            st.acts.push(Act::Paste(text));
        }
        ui.close();
    }
    if ui.add_enabled(clip.is_some(), egui::Button::new(tl!("Paste Values"))).clicked() {
        st.menu = Some(Menu::PasteValues);
        ui.close();
    }
    ui.separator();
    match st.target {
        Target::Row => {
            pick(st, ui, "Insert Rows Above", Menu::InsertRows(true));
            pick(st, ui, "Insert Rows Below", Menu::InsertRows(false));
            pick(st, ui, if rows > 1 { "Delete Rows" } else { "Delete Row" }, Menu::DeleteRows);
            pick(st, ui, "Fit Row Height", Menu::FitRows);
        }
        Target::Column => {
            pick(st, ui, "Insert Columns Left", Menu::InsertColumns(true));
            pick(st, ui, "Insert Columns Right", Menu::InsertColumns(false));
            pick(st, ui, if cols > 1 { "Delete Columns" } else { "Delete Column" }, Menu::DeleteColumns);
            pick(st, ui, "Fit Column Width", Menu::AutoFit);
        }
        Target::Cell => {
            ui.menu_button(tl!("Insert"), |ui| {
                pick(st, ui, "Rows Above", Menu::InsertRows(true));
                pick(st, ui, "Rows Below", Menu::InsertRows(false));
                pick(st, ui, "Columns Left", Menu::InsertColumns(true));
                pick(st, ui, "Columns Right", Menu::InsertColumns(false));
            });
            ui.menu_button(tl!("Delete"), |ui| {
                pick(st, ui, "Rows", Menu::DeleteRows);
                pick(st, ui, "Columns", Menu::DeleteColumns);
            });
        }
    }
    pick(st, ui, "Clear Contents", Menu::ClearContents);
    pick(st, ui, "Clear Format", Menu::ClearFormat);
    ui.separator();
    pick(st, ui, "Sort A→Z", Menu::Sort(false));
    pick(st, ui, "Sort Z→A", Menu::Sort(true));
    ui.menu_button(tl!("Filter"), |ui| {
        if st.target == Target::Cell {
            pick(st, ui, "By This Value", Menu::FilterBy);
        }
        let on = st.book.sheet().filter_row.is_some();
        pick(st, ui, if on { "Filter Buttons Off" } else { "Filter Buttons On" }, Menu::FilterToggle);
        if st.book.sheet().filters.contains_key(&st.cur.0) {
            pick(st, ui, "Clear This Column's Filter", Menu::ClearColumnFilter);
        }
        if !st.book.sheet().filters.is_empty() {
            pick(st, ui, "Clear All Filters", Menu::ClearFilters);
        }
    });
    ui.menu_button(tl!("Drop-down List"), |ui| {
        ui.label(tl!("Values, separated by commas"));
        ui.add(egui::TextEdit::singleline(&mut st.list_text).hint_text(tl!("Yes, No, Not sure")).desired_width(200.0));
        let values: Vec<String> = st.list_text.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).take(500).collect();
        if ui.add_enabled(!values.is_empty(), egui::Button::new(tl!("Make a Drop-down List"))).clicked() {
            st.book.edit_sheet(|sh| {
                sh.lists.retain(|(a, b, _)| a.0 > hi.0 || b.0 < lo.0 || a.1 > hi.1 || b.1 < lo.1);
                sh.lists.push((lo, hi, values));
            });
            ui.close();
        }
        if ui.button(tl!("From the Column's Values")).on_hover_text(tl!("The values the active column already holds")).clicked() {
            let c = st.cur.0;
            let s = st.book.active;
            let values: Vec<String> =
                st.book.column_values(s, c).into_iter().map(|v| v.0).filter(|v| !v.trim().is_empty()).take(500).collect();
            if !values.is_empty() {
                st.book.edit_sheet(|sh| sh.lists.push((lo, hi, values)));
            }
            ui.close();
        }
        if ui.button(tl!("Remove Drop-down List")).clicked() {
            st.book.edit_sheet(|sh| sh.lists.retain(|(a, b, _)| a.0 > hi.0 || b.0 < lo.0 || a.1 > hi.1 || b.1 < lo.1));
            ui.close();
        }
    });
    ui.separator();
    if st.book.sheet().pivot.is_none() {
        pick(st, ui, "PivotTable…", Menu::Pivot);
    }
    ui.menu_button(tl!("Chart on Dashboard"), |ui| {
        for k in [
            crate::dashboard::Kind::Bar,
            crate::dashboard::Kind::Pie,
            crate::dashboard::Kind::Line,
            crate::dashboard::Kind::Number,
            crate::dashboard::Kind::Table,
            crate::dashboard::Kind::Map,
        ] {
            pick(st, ui, chart_label(k), Menu::Chart(k));
        }
    });
    ui.menu_button(tl!("Add to Map Layout"), |ui| {
        for s in CellsShow::ALL {
            pick(st, ui, s.label(), Menu::Layout(s));
        }
    });
}

/// A PivotTable's title: "Sum of AREA by Province".
pub(crate) fn pivot_title(p: &crate::pivot::Pivot) -> String {
    let what = p.values.first().map_or_else(
        || p.rows.first().map(|f| crate::pivot::Pivot::value_name(f, crate::pivot::Agg::Count)).unwrap_or_default(),
        |(f, a)| crate::pivot::Pivot::value_name(f, *a),
    );
    match p.rows.first() {
        Some(by) => crate::i18n::fmt("{what} by {group}", &[("what", &what), ("group", by)]),
        None => what,
    }
}

/// Does a menu item chosen.
fn do_menu(app: &mut RustGisApp, m: Menu) {
    let st = &mut app.ui.sheet;
    let (lo, hi) = st.range();
    let (rows, cols) = (i64::from(hi.1 - lo.1) + 1, i64::from(hi.0 - lo.0) + 1);
    match m {
        Menu::PasteValues => {
            if let Some((text, _, _)) = st.clip.clone() {
                let rows = sheet::parse_delimited(&text, '\t');
                let at = st.cur;
                let mut cells = Vec::new();
                for (r, row) in rows.iter().enumerate() {
                    for (c, v) in row.iter().enumerate() {
                        let p = (at.0 + c as u32, at.1 + r as u32);
                        if p.0 < MAX_COLS && p.1 < MAX_ROWS {
                            cells.push((p, v.clone()));
                        }
                    }
                }
                st.book.set(cells);
            }
        }
        Menu::InsertRows(above) => st.book.insert(false, if above { lo.1 } else { hi.1 + 1 }, rows),
        Menu::InsertColumns(left) => st.book.insert(true, if left { lo.0 } else { hi.0 + 1 }, cols),
        Menu::DeleteRows => {
            st.book.insert(false, lo.1, -rows);
            st.select(lo);
        }
        Menu::DeleteColumns => {
            st.book.insert(true, lo.0, -cols);
            st.select(lo);
        }
        Menu::ClearContents => clear(st),
        Menu::ClearFormat => st.book.format(lo, hi, |f| *f = sheet::Fmt::default()),
        Menu::Sort(down) => {
            let head = st.book.sheet().filter_row.unwrap_or(0);
            let rows = if hi.1 > lo.1 && st.target == Target::Cell {
                (lo.1, hi.1)
            } else {
                (head + 1, st.book.sheet().extent().1.saturating_sub(1))
            };
            st.book.sort(rows, st.cur.0, down);
        }
        Menu::FilterBy => {
            let c = st.cur.0;
            let f = st.book.sheet().fmt.get(&st.cur).cloned();
            let v = sheet::shown(&st.book.value(st.cur), f.as_ref());
            let head = st.book.sheet().filter_row.unwrap_or(0);
            if st.cur.1 > head {
                st.book.edit_sheet(|sh| {
                    sh.filter_row = Some(head);
                    sh.filters.insert(c, [v].into_iter().collect());
                });
            }
        }
        Menu::FilterToggle => {
            let on = st.book.sheet().filter_row.is_some();
            // The filter's header: the selection's top row when it is on a table, else the first.
            let head = if lo.1 < st.book.sheet().extent().1 && lo != hi { lo.1 } else { 0 };
            st.book.edit_sheet(|sh| {
                if on {
                    sh.filter_row = None;
                    sh.filters.clear();
                } else {
                    sh.filter_row = Some(head);
                }
            });
        }
        Menu::ClearColumnFilter => {
            let c = st.cur.0;
            st.book.edit_sheet(|sh| {
                sh.filters.remove(&c);
            });
        }
        Menu::ClearFilters => st.book.edit_sheet(|sh| sh.filters.clear()),
        Menu::FitRows => st.book.edit_sheet(|sh| sh.heights.retain(|r, _| *r < lo.1 || *r > hi.1)),
        Menu::AutoFit => {
            let ext = st.book.sheet().extent().1.min(5000);
            for c in lo.0..=hi.0 {
                let mut chars = 4usize;
                for r in 0..ext {
                    let f = st.book.sheet().fmt.get(&(c, r)).cloned();
                    chars =
                        chars.max(sheet::shown(&st.book.value((c, r)), f.as_ref()).lines().map(|l| l.chars().count()).max().unwrap_or(0));
                }
                let w = (chars as f32 * 7.4 + 14.0).clamp(36.0, 600.0);
                st.book.edit_sheet(|sh| {
                    sh.widths.insert(c, w);
                });
            }
        }
        Menu::Pivot => {
            let at = st.book.active;
            match crate::pivot::insert(&mut st.book, at) {
                Ok(_) => {
                    st.select((0, 0));
                    st.hide_fields = false;
                }
                Err(e) => app.session.notify(e, true),
            }
        }
        Menu::Layout(show) => crate::sheetlayout::add_shown(app, show),
        Menu::Chart(crate::dashboard::Kind::Map) if st.book.sheet().pivot.is_none() && cols < 2 => {
            // The whole table, coloured by the column the cursor is in.
            let name = st.book.sheet().name.clone();
            let c = st.cur.0;
            let field = (0..20).map(|r| st.book.value((c, r))).find(|v| matches!(v, V::Text(_))).map(|v| v.show().trim().to_string());
            if !crate::dashboard::map_sheet(app, &name, &field.unwrap_or_default()) {
                let text = tl!("No column of this sheet names Cambodia's provinces, districts or communes.");
                app.session.notify(text.to_string(), true);
            }
        }
        Menu::Chart(kind) => {
            let sh = st.book.sheet();
            let (source, title) = match &sh.pivot {
                Some(p) => {
                    let title = pivot_title(p);
                    (sh.name.clone(), title)
                }
                None => {
                    if lo == hi {
                        return app.session.notify(tl!("Select the names and numbers to chart first (two columns).").to_string(), true);
                    }
                    let name = if sh.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        sh.name.clone()
                    } else {
                        format!("'{}'", sh.name)
                    };
                    (format!("{name}!{}:{}", sheet::cell_name(lo), sheet::cell_name(hi)), String::new())
                }
            };
            crate::dashboard::add_sheet_card(app, kind, source, title);
        }
    }
}

/// A filter's list under its button: its values, each with a box, a search, Select All and
/// Clear, and sorting. Changes show at once.
fn filter_list(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(mut pop) = app.ui.sheet.filter_pop.take() else { return };
    if pop.col == LIST_POP {
        return list_pick(app, ctx, pop);
    }
    let st = &mut app.ui.sheet;
    let c = pop.col;
    let now: Option<std::collections::BTreeSet<String>> = st.book.sheet().filters.get(&c).cloned();
    let mut next = now.clone();
    let mut close = false;
    let mut sort = None;
    let all: std::collections::BTreeSet<String> = pop.values.iter().map(|v| v.0.clone()).collect();
    let area = egui::Area::new(egui::Id::unique("sheet_filter_list")).order(egui::Order::Foreground).fixed_pos(pop.at).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(220.0);
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            ui.horizontal(|ui| {
                if ui.button(tl!("Sort A→Z")).clicked() {
                    sort = Some(false);
                }
                if ui.button(tl!("Sort Z→A")).clicked() {
                    sort = Some(true);
                }
            });
            ui.add(egui::TextEdit::singleline(&mut pop.search).hint_text(tl!("Search")).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.small_button(tl!("Select All")).clicked() {
                    next = None;
                }
                if ui.small_button(tl!("Clear")).clicked() {
                    next = Some(std::collections::BTreeSet::new());
                }
                let q = pop.search.trim().to_lowercase();
                if !q.is_empty() && ui.small_button(tl!("Only These")).on_hover_text(tl!("Show only the values found")).clicked() {
                    next = Some(pop.values.iter().filter(|v| v.0.to_lowercase().contains(&q)).map(|v| v.0.clone()).collect());
                }
            });
            ui.separator();
            let q = pop.search.trim().to_lowercase();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (v, n) in pop.values.iter().filter(|v| q.is_empty() || v.0.to_lowercase().contains(&q)) {
                    let mut on = next.as_ref().is_none_or(|set| set.contains(v));
                    let label = if v.is_empty() { tl!("(blank)").to_string() } else { v.clone() };
                    if ui.checkbox(&mut on, format!("{label}  ({n})")).changed() {
                        let mut set = next.clone().unwrap_or_else(|| all.clone());
                        if on {
                            set.insert(v.clone());
                        } else {
                            set.remove(v);
                        }
                        next = if set == all { None } else { Some(set) };
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tl!("Done")).clicked() {
                    close = true;
                }
                if now.is_some() && ui.button(tl!("Clear Filter")).clicked() {
                    next = None;
                    close = true;
                }
            });
        });
    });
    if next != now {
        st.book.edit_sheet(|sh| match next {
            Some(set) => {
                sh.filters.insert(c, set);
            }
            None => {
                sh.filters.remove(&c);
            }
        });
    }
    if let Some(down) = sort {
        let head = st.book.sheet().filter_row.unwrap_or(0);
        let last = st.book.sheet().extent().1.saturating_sub(1);
        st.book.sort((head + 1, last), c, down);
        close = true;
    }
    // A click outside closes it.
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
    if (outside && !pop.fresh) || ctx.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    pop.fresh = false;
    if !close {
        st.filter_pop = Some(pop);
    }
}

/// A drop-down list's values under its button: a click puts one in the active cell.
fn list_pick(app: &mut RustGisApp, ctx: &egui::Context, mut pop: FilterPop) {
    let st = &mut app.ui.sheet;
    let mut picked = None;
    let area = egui::Area::new(egui::Id::unique("sheet_list_pick")).order(egui::Order::Foreground).fixed_pos(pop.at).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(140.0);
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (v, _) in &pop.values {
                    if ui.selectable_label(false, v.as_str()).clicked() {
                        picked = Some(v.clone());
                    }
                }
            });
        });
    });
    if let Some(v) = picked {
        st.book.set(vec![(st.cur, v)]);
        st.want_focus = true;
        return;
    }
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
    if (outside && !pop.fresh) || ctx.input(|i| i.key_pressed(Key::Escape)) {
        return;
    }
    pop.fresh = false;
    st.filter_pop = Some(pop);
}

/// The Find and Replace bar: the next match from the active cell on (row by row, then the sheet
/// from its top), one replaced, or all of them as one change to undo.
fn find_bar(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.sheet;
    let Some(mut f) = st.find.take() else { return };
    let mut close = false;
    let mut act: Option<u8> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        ui.label(tl!("Find"));
        let r = ui.add(egui::TextEdit::singleline(&mut f.text).desired_width(140.0));
        if f.fresh {
            r.request_focus();
            f.fresh = false;
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            act = Some(0);
            r.request_focus();
        }
        ui.label(tl!("Replace with"));
        ui.add(egui::TextEdit::singleline(&mut f.with).desired_width(120.0));
        if ui.button(tl!("Find Next")).clicked() {
            act = Some(0);
        }
        if ui.button(tl!("Replace")).clicked() {
            act = Some(1);
        }
        if ui.button(tl!("Replace All")).clicked() {
            act = Some(2);
        }
        ui.checkbox(&mut f.case, tl!("Match case"));
        if ui.small_button("✕").on_hover_text(tl!("Close")).clicked() {
            close = true;
        }
    });
    if let Some(a) = act.filter(|_| !f.text.is_empty()) {
        let norm = |s: &str| if f.case { s.to_string() } else { s.to_lowercase() };
        let needle = norm(&f.text);
        let mut cells: Vec<(Pos, String)> = st.book.sheet().cells.iter().map(|(p, v)| (*p, v.clone())).collect();
        cells.sort_by_key(|(p, _)| (p.1, p.0));
        let shows = |st: &mut State, p: Pos, raw: &str| {
            let fmt = st.book.sheet().fmt.get(&p).cloned();
            let shown = sheet::shown(&st.book.value(p), fmt.as_ref());
            norm(&shown).contains(&needle) || norm(raw).contains(&needle)
        };
        let replace = |raw: &str| -> String {
            if f.case {
                raw.replace(&f.text, &f.with)
            } else {
                // Without regard to case: each match, in its own case, replaced.
                let lower = raw.to_lowercase();
                let mut out = String::new();
                let mut i = 0;
                while let Some(k) = lower.get(i..).and_then(|rest| rest.find(&needle)) {
                    let at = i + k;
                    out.push_str(raw.get(i..at).unwrap_or_default());
                    out.push_str(&f.with);
                    i = at + needle.len();
                }
                out.push_str(raw.get(i..).unwrap_or_default());
                out
            }
        };
        match a {
            2 => {
                let changed: Vec<(Pos, String)> =
                    cells.iter().filter(|(_, raw)| norm(raw).contains(&needle)).map(|(p, raw)| (*p, replace(raw))).collect();
                let n = changed.len();
                st.book.set(changed);
                app.session.notify(crate::i18n::fmt("Replaced in {n} cells", &[("n", &n.to_string())]), false);
            }
            _ => {
                if a == 1 {
                    let raw = st.book.raw(st.cur).to_string();
                    if norm(&raw).contains(&needle) {
                        st.book.set(vec![(st.cur, replace(&raw))]);
                    }
                }
                let cur = (st.cur.1, st.cur.0);
                let order = cells.iter().filter(|(p, _)| (p.1, p.0) > cur).chain(cells.iter().filter(|(p, _)| (p.1, p.0) <= cur));
                let mut found = None;
                for (p, raw) in order {
                    if shows(st, *p, raw) {
                        found = Some(*p);
                        break;
                    }
                }
                match found {
                    Some(p) => {
                        st.select(p);
                        st.scroll_to = true;
                    }
                    None => app.session.notify(crate::i18n::fmt("{text} isn't in this sheet", &[("text", &f.text)]), false),
                }
            }
        }
    }
    if !close {
        app.ui.sheet.find = Some(f);
    }
}

/// The sheets, one tab each (right-click to rename or remove), ＋ for another, and the
/// selection's count, sum and average.
fn bottom_bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let said = marked(app).get(&app.ui.sheet.cur).cloned();
    let st = &mut app.ui.sheet;
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.spacing_mut().button_padding = vec2(8.0, 2.0);
        let names: Vec<String> = st.book.sheets.iter().map(|s| s.name.clone()).collect();
        let mut go: Option<usize> = None;
        // Every sheet in a list, however many there are.
        ui.menu_button("☰", |ui| {
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == st.book.active, n.as_str()).clicked() {
                        go = Some(i);
                        ui.close();
                    }
                }
            });
        })
        .response
        .on_hover_text(tl!("All sheets"));
        if ui.small_button("+").on_hover_text(tl!("New Sheet")).clicked() {
            let mut k = st.book.sheets.len() + 1;
            while st.book.sheets.iter().any(|s| s.name == format!("Sheet{k}")) {
                k += 1;
            }
            st.book.edit_sheets(|sheets, active| {
                sheets.push(sheet::Sheet::named(&format!("Sheet{k}")));
                *active = sheets.len() - 1;
            });
            st.select((0, 0));
        }
        // The tabs move sideways: by the arrows, the wheel, or dragged.
        let (lo, hi) = st.range();
        let room = (ui.available_width() - if lo == hi { 0.0 } else { 300.0f32.min(ui.available_width() * 0.45) }).max(80.0);
        let (more_left, more_right) = st.tabs_more;
        let mut shift = 0.0f32;
        let arrow = |ui: &mut Ui, on: bool, sign: &str, tip: &str| {
            (more_left || more_right) && ui.add_enabled(on, egui::Button::new(sign).small()).on_hover_text(tip).clicked()
        };
        if arrow(ui, more_left, "‹", tl!("Earlier sheets")) {
            shift = 220.0;
        }
        if arrow(ui, more_right, "›", tl!("Later sheets")) {
            shift = -220.0;
        }
        let bar = if more_left || more_right { 48.0 } else { 0.0 };
        ui.style_mut().always_scroll_the_only_direction = true;
        let follow = st.tabs_at != (st.book.active, names.len());
        st.tabs_at = (st.book.active, names.len());
        let out = egui::ScrollArea::horizontal()
            .id_salt("sheet_tabs")
            .max_width((room - bar).max(60.0))
            .auto_shrink([true, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if shift != 0.0 {
                        ui.scroll_with_delta(vec2(shift, 0.0));
                    }
                    for (i, n) in names.iter().enumerate() {
                        let r = ui.selectable_label(i == st.book.active, n.as_str());
                        if follow && i == st.book.active {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            go = Some(i);
                        }
                        r.context_menu(|ui| sheet_menu(st, ui, i, n, names.len()));
                    }
                });
            });
        st.tabs_more =
            (out.state.clamped_offset().x > 1.0, out.state.clamped_offset().x + out.inner_rect.width() < out.content_size.x - 1.0);
        if (more_left || more_right) != (st.tabs_more.0 || st.tabs_more.1) {
            // The arrows came or went, and with them some of the room: the sheet shown is found again.
            st.tabs_at = (usize::MAX, 0);
        }
        if let Some(i) = go.filter(|i| *i != st.book.active) {
            st.book.active = i;
            st.select((0, 0));
            st.scroll_to = true;
            st.edit = None;
            st.filter_pop = None;
            // A PivotTable reads its source again when shown.
            st.refresh_pivot = st.book.sheet().pivot.is_some();
        }
        // The selection's numbers, or what a survey's cleaning says of the cell.
        if let Some((changed, what)) = said.filter(|_| lo == hi) {
            let text = egui::RichText::new(what).size(12.0).color(if changed { t.green } else { t.amber });
            ui.add(egui::Label::new(text).truncate());
        }
        if lo != hi {
            let cells: Vec<Pos> =
                st.book.sheet().cells.keys().filter(|p| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1).copied().collect();
            let mut nums = Vec::new();
            for p in &cells {
                if let V::Num(n) = st.book.value(*p) {
                    nums.push(n);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                let mut parts = vec![crate::i18n::fmt("Count {n}", &[("n", &cells.len().to_string())])];
                if !nums.is_empty() {
                    let sum: f64 = nums.iter().sum();
                    parts.push(crate::i18n::fmt("Sum {n}", &[("n", &sheet::show_num(sum))]));
                    parts.push(crate::i18n::fmt("Average {n}", &[("n", &sheet::show_num(sum / nums.len() as f64))]));
                }
                ui.label(egui::RichText::new(parts.join("    ")).size(12.0).color(t.text_dim));
            });
        }
    });
}

/// A sheet tab's menu: rename, duplicate, move, a PivotTable of it, delete.
fn sheet_menu(st: &mut State, ui: &mut Ui, i: usize, n: &str, count: usize) {
    // Narrow, as a menu: its widths follow the name box, which keeps to a set width.
    ui.set_max_width(220.0);
    let mut name = st.renaming.take().filter(|r| r.0 == i).unwrap_or_else(|| (i, n.to_string()));
    let mut done = false;
    let (edit, rename) = ui
        .horizontal(|ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut name.1).desired_width(140.0));
            (edit, ui.button(tl!("Rename")).clicked())
        })
        .inner;
    let enter = edit.lost_focus() && ui.input(|x| x.key_pressed(Key::Enter));
    if enter || rename {
        let new = name.1.trim().to_string();
        let taken = st.book.sheets.iter().enumerate().any(|(k, s)| k != i && s.name.eq_ignore_ascii_case(&new));
        if !new.is_empty() && !taken && new != n {
            let old = n.to_string();
            st.book.edit_sheets(|sheets, _| {
                if let Some(s) = sheets.get_mut(i) {
                    s.name = new.clone();
                }
            });
            crate::pivot::renamed(&mut st.book, &old, &new);
            st.renamed.push((old, new));
        }
        done = true;
        ui.close();
    }
    if !done {
        st.renaming = Some(name);
    }
    ui.separator();
    if ui.button(tl!("Duplicate")).clicked() {
        let mut k = 2;
        while st.book.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&format!("{n} ({k})"))) {
            k += 1;
        }
        st.book.edit_sheets(|sheets, active| {
            if let Some(s) = sheets.get(i).cloned() {
                let mut copy = s;
                copy.name = format!("{n} ({k})");
                // The copy isn't the layer's: Write to Layer stays with the first.
                copy.link = None;
                copy.ids.clear();
                sheets.insert(i + 1, copy);
                *active = i + 1;
            }
        });
        st.renaming = None;
        ui.close();
    }
    if ui.add_enabled(i > 0, egui::Button::new(tl!("Move Left"))).clicked() {
        st.book.edit_sheets(|sheets, active| {
            sheets.swap(i, i - 1);
            *active = i - 1;
        });
        st.renaming = None;
        ui.close();
    }
    if ui.add_enabled(i + 1 < count, egui::Button::new(tl!("Move Right"))).clicked() {
        st.book.edit_sheets(|sheets, active| {
            if i + 1 < sheets.len() {
                sheets.swap(i, i + 1);
                *active = i + 1;
            }
        });
        st.renaming = None;
        ui.close();
    }
    if st.book.sheets.get(i).is_some_and(|s| s.pivot.is_none()) && ui.button(tl!("PivotTable of This Sheet")).clicked() {
        st.book.active = i;
        st.menu = Some(Menu::Pivot);
        st.renaming = None;
        ui.close();
    }
    ui.separator();
    if ui.add_enabled(count > 1, egui::Button::new(tl!("Delete Sheet"))).clicked() {
        st.book.edit_sheets(|sheets, active| {
            if i < sheets.len() {
                sheets.remove(i);
            }
            if *active >= i && *active > 0 {
                *active -= 1;
            }
        });
        st.select((0, 0));
        st.renaming = None;
        ui.close();
    }
}

/// The project's setting key for the workbook.
pub(crate) const KEY: &str = "spreadsheet";

/// Keeps the workbook with the project (when saved); a blank one isn't kept.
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
    let book = &app.ui.sheet.book;
    (!book.is_blank()).then(|| book.to_json())
}

/// The workbook the project now open kept (a blank one if none).
pub fn follow_project(app: &mut RustGisApp) {
    let book = app.session.project.tool_settings.get(KEY).and_then(Book::from_json).unwrap_or_default();
    app.ui.sheet = State { book, ..State::default() };
    // Kept back as this version writes it: an older project's isn't taken for a change.
    keep_in_project(app);
    app.ui.doc_tabs.forget_unsaved();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_other_heights_are_found_where_they_are() {
        // Row 2 is 40 high and row 5 is 10 high.
        let t = Tall(vec![(2, 0.0, 40.0), (5, 40.0 - ROW_H, 10.0)]);
        assert_eq!((t.top(2), t.top(3)), (2.0 * ROW_H, 2.0 * ROW_H + 40.0));
        assert_eq!(t.top(6), 4.0 * ROW_H + 50.0);
        for d in 0..9 {
            assert_eq!((t.at(t.top(d) + 0.5), t.at(t.top(d + 1) - 0.5)), (d, d));
        }
    }

    #[test]
    fn pasting_our_cells_moves_their_formulas() {
        let mut st = State::default();
        st.book.set(vec![((0, 0), "1".into()), ((0, 1), "2".into()), ((1, 1), "=A2*2+$A$1".into())]);
        st.clip = Some(("x".into(), vec![vec!["=A2*2+$A$1".into()]], (1, 1)));
        st.select((2, 2));
        paste(&mut st, "x\n");
        assert_eq!(st.book.raw((2, 2)), "=B3*2+$A$1");
        st.select((0, 5));
        paste(&mut st, "a\tb\n3\t4\n");
        assert_eq!(st.book.raw((1, 6)), "4");
        assert_eq!(st.range(), ((0, 5), (1, 6)));
        clear(&mut st);
        assert_eq!(st.book.raw((1, 6)), "");
        assert!(st.book.undo());
        assert_eq!(st.book.raw((1, 6)), "4");
    }

    #[test]
    fn ctrl_arrows_go_to_the_edge_of_the_data() {
        let mut st = State::default();
        st.book.set(vec![((0, 0), "a".into()), ((0, 1), "b".into()), ((0, 2), "c".into()), ((0, 6), "d".into())]);
        assert_eq!(data_edge(&st, (0, 0), 0, 1), (0, 2), "along the run");
        assert_eq!(data_edge(&st, (0, 2), 0, 1), (0, 6), "to the next filled cell");
        assert_eq!(data_edge(&st, (0, 6), 0, -1), (0, 2));
        assert_eq!(data_edge(&st, (0, 1), 0, -1), (0, 0));
    }

    #[test]
    fn letters_typed_at_once_are_all_kept() {
        let mut app = RustGisApp::with_sample();
        app.ui.sheet.acts.extend(["T", "E", "S"].map(|c| Act::Type(c.to_string())));
        act(&mut app, &egui::Context::default());
        assert_eq!(app.ui.sheet.edit.as_ref().map(|e| e.text.as_str()), Some("TES"));
    }

    #[test]
    fn numbers_pasted_with_their_signs_are_numbers() {
        let of = |t: &str| written(t).map(|(n, f)| (n, f.dp, f.thousands, f.percent, f.currency));
        assert_eq!(of("12.5%"), Some(("0.125".into(), Some(1), false, true, None)));
        assert_eq!(of("-$1,234.50"), Some(("-1234.5".into(), Some(2), true, false, Some("$".into()))));
        assert_eq!(of("4,000 ៛"), Some(("4000".into(), Some(0), true, false, Some("៛".into()))));
        assert_eq!((of("12"), of("a%"), of("$x")), (None, None, None));
        let mut st = State::default();
        paste(&mut st, "Rate\t12%\nTotal\t$5\n");
        assert_eq!((st.book.value((1, 0)), sheet::shown(&V::Num(0.12), st.book.sheet().fmt.get(&(1, 0)))), (V::Num(0.12), "12%".into()));
    }

    #[test]
    fn sum_of_the_numbers_above() {
        let mut st = State::default();
        st.book.set(vec![((0, 0), "x".into()), ((0, 1), "2".into()), ((0, 2), "5".into())]);
        st.select((0, 3));
        auto_sum(&mut st);
        assert_eq!(st.book.raw((0, 3)), "=SUM(A2:A3)");
        assert_eq!(st.book.value((0, 3)), V::Num(7.0));
    }
}
