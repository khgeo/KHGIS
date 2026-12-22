//! The Spreadsheet on a Map Layout: a PivotTable or the selected cells added to a layout as a
//! table or chart (`layout.addCells`), and filled again as they change.

use std::collections::BTreeMap;

use egui::Ui;
use rustgis_engine::map::layout::{Cells, CellsShow, ElementKind, MAX_CELL_COLUMNS, MAX_CELL_ROWS};
use serde_json::json;

use crate::RustGisApp;
use crate::pivot::Pivot;
use crate::sheet::{Book, cell_name};

/// A PivotTable's source: this and its sheet's name.
const PIVOT: &str = "sheet:";

#[derive(Default)]
pub struct State {
    /// What was last looked at: the project opened, the workbook's changes and the project's.
    seen: Option<(u64, u64, u64)>,
    /// The items whose source can't be read, and why: by layout (its place) and element.
    pub lost: BTreeMap<(usize, u32), String>,
    /// The layout to add to, by name, when several are there and none is open.
    target: Option<String>,
}

/// What a source gives now.
struct Read {
    rows: Vec<Vec<String>>,
    /// A PivotTable's last columns that are totals; none for a range, whose own are kept.
    total_columns: Option<usize>,
}

/// `name` as a range writes it: quoted unless plain.
fn quoted(name: &str) -> String {
    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { name.to_string() } else { format!("'{name}'") }
}

/// The cells of `source` now, as they are shown: without the rows a filter hides.
fn read(book: &mut Book, source: &str) -> Result<Read, String> {
    if let Some(name) = source.strip_prefix(PIVOT) {
        let gone = || crate::i18n::fmt("The sheet {name} is gone.", &[("name", name)]);
        let s = crate::pivot::sheet_index(book, name).ok_or_else(gone)?;
        let p = book.sheets.get(s).and_then(|s| s.pivot.clone()).ok_or_else(gone)?;
        let rows = crate::pivot::shown(book, &p)?;
        return Ok(Read { rows, total_columns: Some(total_columns(&p)) });
    }
    Ok(Read { rows: book.range_shown(source)?, total_columns: None })
}

/// How many of a PivotTable's last columns are totals: one a value, when it has columns.
fn total_columns(p: &Pivot) -> usize {
    if p.cols.trim().is_empty() { 0 } else { p.values.len().max(1) }
}

/// The layout to add to: the open one, the one chosen, the first; a new one when there is none.
fn target(app: &mut RustGisApp) -> Result<usize, String> {
    if let Some(i) = app.session.active_layout {
        return Ok(i);
    }
    let layouts = &app.session.project.layouts;
    let chosen = app.ui.sheet_layout.target.as_ref().and_then(|n| layouts.iter().position(|l| l.name == *n));
    if let Some(i) = chosen.or((!layouts.is_empty()).then_some(0)) {
        return Ok(i);
    }
    let made = app.run("layout.new", json!({"name": "Layout"}))?;
    made["layout"].as_u64().and_then(|i| usize::try_from(i).ok()).ok_or_else(|| "no layout was made".to_string())
}

/// Adds `source` to a layout as `show`, and opens the layout with it selected.
fn add(app: &mut RustGisApp, source: &str, show: CellsShow, title: &str) -> Result<(), String> {
    let got = read(&mut app.ui.sheet.book, source)?;
    if got.rows.iter().all(|r| r.iter().all(|c| c.trim().is_empty())) {
        return Err(tl!("The cells are empty.").to_string());
    }
    // Checked before a layout is made for it.
    let probe = Cells {
        rows: got.rows.clone(),
        total: got.total_columns.is_some(),
        total_columns: got.total_columns.unwrap_or(0),
        ..Cells::default()
    };
    if show != CellsShow::Table && probe.series().series.is_empty() {
        return Err(tl!("A chart needs a column of names and a column of numbers.").to_string());
    }
    let wide = got.rows.iter().map(Vec::len).max().unwrap_or(0);
    let li = target(app)?;
    let p = json!({
        "layout": li, "rows": got.rows, "source": source, "show": show.code(), "title": title,
        "total": got.total_columns.is_some(), "totalColumns": got.total_columns.unwrap_or(0).min(MAX_CELL_COLUMNS),
    });
    let made = app.run_by_user("layout.addCells", p)?;
    app.run("layout.activate", json!({"layout": li}))?;
    crate::doctabs::leave(app);
    app.layout.choose_made(&made);
    if wide > MAX_CELL_COLUMNS {
        let n = MAX_CELL_COLUMNS.to_string();
        app.session.notify(crate::i18n::fmt("A layout keeps {n} columns: the ones past them were left out.", &[("n", &n)]), false);
    }
    Ok(())
}

/// Adds what the Spreadsheet shows: its PivotTable, else the cells selected (one alone: all).
pub(crate) fn add_shown(app: &mut RustGisApp, show: CellsShow) {
    let (lo, hi) = app.ui.sheet.range();
    let sh = app.ui.sheet.book.sheet();
    let (source, title) = match &sh.pivot {
        Some(p) => (format!("{PIVOT}{}", sh.name), crate::sheetview::pivot_title(p)),
        None => {
            let (lo, hi) = if lo == hi {
                let (c, r) = sh.extent();
                ((0, 0), (c.saturating_sub(1), r.saturating_sub(1)))
            } else {
                (lo, hi)
            };
            (format!("{}!{}:{}", quoted(&sh.name), cell_name(lo), cell_name(hi)), String::new())
        }
    };
    if let Err(e) = add(app, &source, show, &title) {
        app.session.notify(e, true);
    }
}

/// Which layout they go to, when several are there and none is open.
pub(crate) fn target_menu(app: &mut RustGisApp, ui: &mut Ui) {
    if app.session.active_layout.is_some() || app.session.project.layouts.len() < 2 {
        return;
    }
    ui.separator();
    ui.label(egui::RichText::new(tl!("Layout")).small().weak());
    let names: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).collect();
    let now = app.ui.sheet_layout.target.clone().filter(|t| names.contains(t)).or_else(|| names.first().cloned());
    for n in names {
        if ui.radio(now.as_ref() == Some(&n), n.as_str()).clicked() {
            app.ui.sheet_layout.target = Some(n);
        }
    }
}

/// A layout's Add menu: each PivotTable, and the cells selected in the Spreadsheet.
pub(crate) fn add_menu(app: &mut RustGisApp, ui: &mut Ui) {
    let pivots: Vec<(String, String)> = app
        .ui
        .sheet
        .book
        .sheets
        .iter()
        .filter_map(|s| s.pivot.as_ref().map(|p| (s.name.clone(), crate::sheetview::pivot_title(p))))
        .collect();
    let blank = app.ui.sheet.book.is_blank();
    if blank {
        ui.label(tl!("The Spreadsheet is empty."));
        if ui.button(tl!("Open the Spreadsheet")).clicked() {
            crate::doctabs::open(app, crate::doctabs::Doc::Spreadsheet);
            ui.close();
        }
        return;
    }
    let mut pick = None;
    for (name, title) in pivots {
        ui.menu_button(name.as_str(), |ui| {
            for show in CellsShow::ALL {
                if ui.button(tl!(show.label())).clicked() {
                    pick = Some((format!("{PIVOT}{name}"), show, title.clone()));
                    ui.close();
                }
            }
        });
    }
    if app.ui.sheet.book.sheet().pivot.is_none() {
        ui.menu_button(tl!("Selected Cells"), |ui| {
            for show in CellsShow::ALL {
                if ui.button(tl!(show.label())).clicked() {
                    add_shown(app, show);
                    ui.close();
                }
            }
        });
    }
    if let Some((source, show, title)) = pick
        && let Err(e) = add(app, &source, show, &title)
    {
        app.session.notify(e, true);
    }
}

/// `source` after sheet `old` is named `new`.
fn follow(source: &str, old: &str, new: &str) -> Option<String> {
    if let Some(name) = source.strip_prefix(PIVOT) {
        return name.eq_ignore_ascii_case(old).then(|| format!("{PIVOT}{new}"));
    }
    let (name, cells) = source.rsplit_once('!')?;
    name.trim_matches('\'').eq_ignore_ascii_case(old).then(|| format!("{}!{cells}", quoted(new)))
}

/// Fills the layouts' cells again when the workbook or a layout changed: not a step to undo, as
/// the change was the Spreadsheet's. Frozen ones stay; one whose source is gone keeps what it has.
pub(crate) fn poll(app: &mut RustGisApp) {
    let key = |app: &RustGisApp| (app.session.opened, app.ui.sheet.book.generation, app.session.revision);
    if app.ui.sheet_layout.seen == Some(key(app)) {
        return;
    }
    let renamed = std::mem::take(&mut app.ui.sheet.renamed);
    let mut lost = BTreeMap::new();
    let mut read_already: BTreeMap<String, Result<Read, String>> = BTreeMap::new();
    let mut changed = false;
    for (li, l) in app.session.project.layouts.iter_mut().enumerate() {
        for e in &mut l.elements {
            let id = e.id;
            let ElementKind::Cells(c) = &mut e.kind else { continue };
            for (old, new) in &renamed {
                if let Some(to) = follow(&c.source, old, new) {
                    c.source = to;
                    changed = true;
                }
            }
            if c.frozen || c.source.is_empty() {
                continue;
            }
            let book = &mut app.ui.sheet.book;
            match read_already.entry(c.source.clone()).or_insert_with(|| read(book, &c.source)) {
                Ok(got) => {
                    let mut next = c.clone();
                    if let Some(n) = got.total_columns {
                        next.total_columns = n.min(MAX_CELL_COLUMNS);
                    }
                    next.fill(got.rows.clone());
                    if next != *c {
                        *c = next;
                        changed = true;
                    }
                }
                Err(e) => {
                    lost.insert((li, id), e.clone());
                }
            }
        }
    }
    app.ui.sheet_layout.lost = lost;
    if changed {
        app.session.revision = app.session.revision.wrapping_add(1);
    }
    app.ui.sheet_layout.seen = Some(key(app));
}

/// The rows a layout keeps, for a tip.
pub(crate) fn most_rows() -> usize {
    MAX_CELL_ROWS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(app: &RustGisApp, li: usize, id: u32) -> Cells {
        match &app.session.project.layouts[li].element(id).unwrap().kind {
            ElementKind::Cells(c) => c.clone(),
            _ => panic!("not cells"),
        }
    }

    #[test]
    fn a_layout_follows_its_pivot_and_range_until_frozen() {
        let mut app = RustGisApp::with_sample();
        app.ui.sheet.book = Book::default();
        let table = [["Province", "Area"], ["Takeo", "10"], ["Kampot", "4"], ["Takeo", "6"]];
        let set = |b: &mut Book, rows: &[[&str; 2]]| {
            b.set(
                rows.iter()
                    .enumerate()
                    .flat_map(|(r, row)| row.iter().enumerate().map(move |(c, t)| ((c as u32, r as u32), t.to_string())))
                    .collect(),
            );
        };
        set(&mut app.ui.sheet.book, &table);
        add_shown(&mut app, CellsShow::Table);
        let li = app.session.active_layout.expect("a layout was made and opened");
        let range = app.layout.selected.unwrap();
        assert_eq!((cells(&app, li, range).source.as_str(), cells(&app, li, range).rows.len()), ("Sheet1!A1:B4", 4));
        crate::pivot::insert(&mut app.ui.sheet.book, 0).unwrap();
        add_shown(&mut app, CellsShow::Columns);
        let pivot = app.layout.selected.unwrap();
        assert_ne!(pivot, range);
        let c = cells(&app, li, pivot);
        assert!(c.total && c.source.starts_with(PIVOT), "{c:?}");
        assert_eq!(c.series().names, ["Kampot", "Takeo"]);
        assert_eq!(c.series().series[0].1, [Some(4.0), Some(16.0)]);
        // A cell changed in the sheet: both follow, with no step to undo.
        poll(&mut app);
        let undo = app.session.can_undo();
        let state = app.session.state();
        app.ui.sheet.book.active = 0;
        app.ui.sheet.book.set(vec![((1, 2), "40".into())]);
        poll(&mut app);
        assert_eq!((app.session.can_undo(), app.session.state()), (undo, state));
        assert_eq!(cells(&app, li, range).rows[2][1], "40");
        assert_eq!(cells(&app, li, pivot).series().series[0].1, [Some(40.0), Some(16.0)]);
        // Frozen, it stays; let go, it catches up.
        app.run("layout.setCells", json!({"element": pivot, "frozen": true})).unwrap();
        app.ui.sheet.book.set(vec![((1, 2), "41".into())]);
        poll(&mut app);
        assert_eq!(cells(&app, li, pivot).series().series[0].1[0], Some(40.0));
        app.run("layout.setCells", json!({"element": pivot, "frozen": false})).unwrap();
        poll(&mut app);
        assert_eq!(cells(&app, li, pivot).series().series[0].1[0], Some(41.0));
        // Its sheet renamed, then gone: the cells stay and it says so.
        app.ui.sheet.renamed.push(("Sheet1".into(), "My data".into()));
        app.ui.sheet.book.edit_sheets(|s, _| s[0].name = "My data".into());
        poll(&mut app);
        assert_eq!(cells(&app, li, range).source, "'My data'!A1:B4");
        assert!(!app.ui.sheet_layout.lost.contains_key(&(li, range)));
        app.ui.sheet.book = Book::default();
        app.ui.sheet_layout.seen = None;
        poll(&mut app);
        assert!(app.ui.sheet_layout.lost.contains_key(&(li, range)));
        assert_eq!(cells(&app, li, range).rows.len(), 4);
    }
}
