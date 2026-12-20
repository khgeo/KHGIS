//! The Spreadsheet document tab ([`crate::doctabs::Doc::Spreadsheet`]): a grid of cells with a
//! formula bar, sheets along the bottom, and the selection's sum, average and count. A layer's
//! attributes load into a sheet; a sheet saves as a new layer (points where it has coordinate
//! columns) or as a CSV file. The workbook is kept with the project.
//!
//! Keys while the grid has focus: the arrows (Shift to select), Enter and Tab to move, typing or
//! F2 to edit, Delete to clear, Ctrl+C, Ctrl+X and Ctrl+V (with Excel and other spreadsheets
//! too, as tab-separated text), Ctrl+Z and Ctrl+Y, Ctrl+A.

use egui::{Align2, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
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
}

/// The Spreadsheet's workbook and where the user is in it.
#[derive(Default)]
pub struct State {
    pub book: Book,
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
}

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
    Pivot,
    Chart(crate::dashboard::Kind),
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
    fn range(&self) -> (Pos, Pos) {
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
    if !doctabs::shows(app, Doc::Spreadsheet) || !app.ui.sheet.focused || ctx.text_edit_focused() {
        return;
    }
    let mut acts = Vec::new();
    ctx.input_mut(|i| {
        let cmd = Modifiers::COMMAND;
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
                st.edit = Some(Edit { text, in_cell: true, fresh: true });
            }
            Act::Type(s) => st.edit = Some(Edit { text: s, in_cell: true, fresh: true }),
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
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let p = (at.0 + c as u32, at.1 + r as u32);
            if p.0 >= MAX_COLS || p.1 >= MAX_ROWS {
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
            tools_strip(app, ui);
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
        ] {
            if ui.button(tl!(chart_label(k))).clicked() {
                app.ui.sheet.menu = Some(Menu::Chart(k));
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(tl!("On the Dashboard, kept up to date with the sheet"));
}

fn chart_label(k: crate::dashboard::Kind) -> &'static str {
    match k {
        crate::dashboard::Kind::Bar => "Bar Chart",
        crate::dashboard::Kind::Pie => "Pie Chart",
        crate::dashboard::Kind::Line => "Line Chart",
        crate::dashboard::Kind::Number => "Number",
        _ => "Top Rows",
    }
}

fn toolbar(app: &mut RustGisApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let load = ui.menu_button(tl!("Load Layer ▾"), |ui| load_menu(app, ui));
        load.response.on_hover_text(tl!("A layer's or table's attributes in a new sheet"));
        if ui.button(tl!("Save as Layer")).on_hover_text(tl!("This sheet as a new layer: points where it has coordinate columns")).clicked()
        {
            save_as_layer(app);
        }
        if ui.button(tl!("Export CSV")).clicked() {
            export_csv(app);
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
                        st.edit = Some(Edit { text, in_cell: true, fresh: true });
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
    }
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
    let rows = match linked_rows(app, &link) {
        Ok((rows, _, _)) => rows,
        Err(e) => return app.session.notify(e, true),
    };
    let width = rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
    let (cells, ids) = linked_cells(&rows);
    app.ui.sheet.book.edit_sheet(|sh| {
        sh.cells.retain(|p, _| p.0 >= width);
        sh.cells.extend(cells);
        sh.ids = ids;
    });
    let count = rows.len().saturating_sub(1).to_string();
    app.session.notify(crate::i18n::fmt("Loaded {n} rows from {name}", &[("n", &count), ("name", &link.name)]), false);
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

/// Writes the sheet's changed cells to its linked layer as one change to undo: each cell under
/// a header that names one of its fields, in a row loaded from it, whose value differs from the
/// layer's now. Editing must be on for a layer, as for any edit.
fn write_back(app: &mut RustGisApp) {
    let Some(link) = app.ui.sheet.book.sheet().link.clone() else { return };
    let (now, id, fields) = match linked_rows(app, &link) {
        Ok(x) => x,
        Err(e) => return app.session.notify(e, true),
    };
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
    for (r, row) in ids {
        let Some(was) = usize::try_from(row).ok().and_then(|i| now.get(i + 1)) else { continue };
        for (c, field, k) in &cols {
            let v = st.book.value((*c, r));
            let old = was.get(*k).map_or("", String::as_str);
            let same = match (&v, sheet::literal(old)) {
                (V::Num(a), V::Num(b)) => (a - b).abs() <= f64::EPSILON * a.abs().max(b.abs()).max(1.0),
                (v, _) => v.show() == old,
            };
            if same {
                continue;
            }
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
        if st.edit.is_none() && (resp.changed() || resp.gained_focus()) {
            st.edit = Some(Edit { text: temp, in_cell: false, fresh: false });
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
}

fn grid(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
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
    let total = vec2(ROW_HEAD_W + x, HEAD_H + nd as f32 * ROW_H);
    egui::ScrollArea::both().id_salt("sheet_grid").auto_shrink([false, false]).show_viewport(ui, |ui, vp| {
        let (rect, resp) = ui.allocate_exact_size(total, Sense::click_and_drag());
        let o = rect.min;
        let painter = ui.painter().clone();
        let clip = ui.clip_rect();
        let col_at = |x: f32| -> u32 { (xs.partition_point(|v| *v <= x).saturating_sub(1) as u32).min(ncols - 1) };
        let cell_rect = |p: Pos| {
            let (x0, x1) = (xs.get(p.0 as usize).copied().unwrap_or(0.0), xs.get(p.0 as usize + 1).copied().unwrap_or(0.0));
            let d = rows.disp(p.1);
            Rect::from_min_max(
                o + vec2(ROW_HEAD_W + x0, HEAD_H + d as f32 * ROW_H),
                o + vec2(ROW_HEAD_W + x1, HEAD_H + (d + 1) as f32 * ROW_H),
            )
        };
        // The cells in view.
        let r0 = (((vp.min.y - HEAD_H) / ROW_H).floor().max(0.0) as u32).min(nd - 1);
        let r1 = ((vp.max.y / ROW_H).ceil() as u32 + 1).min(nd);
        let mut filter_buttons: Vec<(Rect, u32)> = Vec::new();
        let c0 = col_at((vp.min.x - ROW_HEAD_W).max(0.0));
        let c1 = (col_at(vp.max.x) + 1).min(ncols);
        let font = FontId::proportional(12.5);
        for d in r0..r1 {
            let r = rows.row(d);
            for c in c0..c1 {
                let f = st.book.sheet().fmt.get(&(c, r)).cloned();
                let cr = cell_rect((c, r));
                if let Some(bg) = f.as_ref().and_then(|f| f.bg) {
                    painter.rect_filled(cr, 0.0, rgb(bg));
                }
                let v = st.book.value((c, r));
                if v == V::Empty {
                    continue;
                }
                let (align, x, mut color) = match v {
                    V::Num(_) => (Align2::RIGHT_CENTER, cr.max.x - 5.0, t.text),
                    V::Err(_) => (Align2::CENTER_CENTER, cr.center().x, t.red),
                    V::Bool(_) => (Align2::CENTER_CENTER, cr.center().x, t.text),
                    _ => (Align2::LEFT_CENTER, cr.min.x + 5.0, t.text),
                };
                if let Some(fg) = f.as_ref().and_then(|f| f.fg) {
                    color = rgb(fg);
                }
                let text = sheet::shown(&v, f.as_ref());
                let p = painter.with_clip_rect(cr.shrink(1.0).intersect(clip));
                match f.as_ref().filter(|f| f.bold || f.italic) {
                    Some(f) => {
                        let font_id = if f.bold { crate::theme::semibold(12.5) } else { font.clone() };
                        let job = egui::text::LayoutJob::single_section(
                            text,
                            egui::TextFormat { font_id, color, italics: f.italic, ..Default::default() },
                        );
                        let g = p.layout_job(job);
                        let at = align.anchor_size(pos2(x, cr.center().y), g.size()).min;
                        p.galley(at, g, color);
                    }
                    None => {
                        p.text(pos2(x, cr.center().y), align, text, font.clone(), color);
                    }
                }
            }
        }
        // Grid lines.
        let line = Stroke::new(1.0, t.border);
        let (left, right) = (o.x + ROW_HEAD_W, o.x + ROW_HEAD_W + xs.get(c1 as usize).copied().unwrap_or(0.0));
        let (top, bottom) = (o.y + HEAD_H + r0 as f32 * ROW_H, o.y + HEAD_H + r1 as f32 * ROW_H);
        for r in r0..=r1 {
            let y = o.y + HEAD_H + r as f32 * ROW_H;
            painter.hline(left.max(clip.min.x)..=right, y, line);
        }
        for c in c0..=c1 {
            let x = o.x + ROW_HEAD_W + xs.get(c as usize).copied().unwrap_or(0.0);
            painter.vline(x, top.max(clip.min.y)..=bottom, line);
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
        painter.rect_filled(Rect::from_min_size(pos2(head_x, head_y), vec2(ROW_HEAD_W, HEAD_H)), 0.0, t.pane_header);
        painter.hline(head_x..=head_x + vp.width(), head_y + HEAD_H, Stroke::new(1.0, t.border_strong));
        painter.vline(head_x + ROW_HEAD_W, head_y..=head_y + vp.height(), Stroke::new(1.0, t.border_strong));

        // The pointer.
        let hit = |pos: egui::Pos2| -> Hit {
            let (x, y) = (pos.x - o.x, pos.y - o.y);
            let in_head = y - vp.min.y < HEAD_H;
            let in_side = x - vp.min.x < ROW_HEAD_W;
            let c = col_at((x - ROW_HEAD_W).max(0.0));
            let r = rows.row(clamp(((y - HEAD_H) / ROW_H).floor() as i64, nd));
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
                (false, true) => Hit::Row(r),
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
        if let Some(pos) = pointer.filter(|_| resp.hovered() || st.dragging || st.resize.is_some() || st.fill_drag) {
            let h = hit(pos);
            let on_handle = handle.expand(3.0).contains(pos);
            if matches!(h, Hit::Edge(_)) || st.resize.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            } else if on_handle || st.fill_drag {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            let filter_hit = filter_buttons.iter().find(|(b, _)| b.contains(pos)).map(|(_, c)| *c);
            if pressed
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
            if double
                && resp.hovered()
                && let Hit::Cell(p) = h
            {
                st.select(p);
                let text = st.book.raw(p).to_string();
                st.edit = Some(Edit { text, in_cell: true, fresh: true });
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
                Hit::Row(r) => {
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
        }
        // The box a cell is typed into, over it.
        if let Some(mut e) = st.edit.take() {
            if e.in_cell {
                let cr = cell_rect(st.cur);
                let w = cr.width().max(e.text.chars().count() as f32 * 7.5 + 16.0).min(480.0);
                let r = Rect::from_min_size(cr.min, vec2(w, cr.height()));
                painter.rect(r, 0.0, t.input, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(4.0, 2.0))));
                let id = egui::Id::unique("sheet_cell_edit");
                let mut out = egui::TextEdit::singleline(&mut e.text)
                    .id(id)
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
                } else if out.response.lost_focus() {
                    st.edit = Some(e);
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
        ] {
            pick(st, ui, chart_label(k), Menu::Chart(k));
        }
    });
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
        Menu::AutoFit => {
            let ext = st.book.sheet().extent().1.min(5000);
            for c in lo.0..=hi.0 {
                let mut chars = 4usize;
                for r in 0..ext {
                    let f = st.book.sheet().fmt.get(&(c, r)).cloned();
                    chars = chars.max(sheet::shown(&st.book.value((c, r)), f.as_ref()).chars().count());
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
        Menu::Chart(kind) => {
            let sh = st.book.sheet();
            let (source, title) = match &sh.pivot {
                Some(p) => {
                    let what = p.values.first().map_or_else(
                        || p.rows.first().map(|f| crate::pivot::Pivot::value_name(f, crate::pivot::Agg::Count)).unwrap_or_default(),
                        |(f, a)| crate::pivot::Pivot::value_name(f, *a),
                    );
                    let title = match p.rows.first() {
                        Some(by) => crate::i18n::fmt("{what} by {group}", &[("what", &what), ("group", by)]),
                        None => what,
                    };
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

/// The sheets, one tab each (right-click to rename or remove), ＋ for another, and the
/// selection's count, sum and average.
fn bottom_bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let st = &mut app.ui.sheet;
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.spacing_mut().button_padding = vec2(8.0, 2.0);
        let names: Vec<String> = st.book.sheets.iter().map(|s| s.name.clone()).collect();
        for (i, n) in names.iter().enumerate() {
            let r = ui.selectable_label(i == st.book.active, n.as_str());
            if r.clicked() && i != st.book.active {
                st.book.active = i;
                st.select((0, 0));
                st.edit = None;
                st.filter_pop = None;
                // A PivotTable reads its source again when shown.
                st.refresh_pivot = st.book.sheet().pivot.is_some();
            }
            r.context_menu(|ui| sheet_menu(st, ui, i, n, names.len()));
        }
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
        // The selection's numbers.
        let (lo, hi) = st.range();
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
    ui.set_min_width(200.0);
    let mut name = st.renaming.take().filter(|r| r.0 == i).unwrap_or_else(|| (i, n.to_string()));
    let mut done = false;
    ui.label(egui::RichText::new(tl!("Rename")).small());
    let edit = ui.add(egui::TextEdit::singleline(&mut name.1).desired_width(f32::INFINITY));
    let enter = edit.lost_focus() && ui.input(|x| x.key_pressed(Key::Enter));
    if enter || ui.button(tl!("Rename")).clicked() {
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
    fn sum_of_the_numbers_above() {
        let mut st = State::default();
        st.book.set(vec![((0, 0), "x".into()), ((0, 1), "2".into()), ((0, 2), "5".into())]);
        st.select((0, 3));
        auto_sum(&mut st);
        assert_eq!(st.book.raw((0, 3)), "=SUM(A2:A3)");
        assert_eq!(st.book.value((0, 3)), V::Num(7.0));
    }
}
