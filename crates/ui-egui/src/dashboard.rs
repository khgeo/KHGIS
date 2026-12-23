//! The Dashboard document tab ([`crate::doctabs::Doc::Dashboard`]): cards of numbers, charts,
//! tables, a small map and text, each worked out from a layer's attributes (or a Spreadsheet
//! formula) and kept up to date as the data and the selection change.
//!
//! The cards are connected: clicking a bar, a slice or a table row selects those features on the
//! map, and with **Selected only** every card counts just the selected features, so a click on
//! one card filters the others. **Auto** builds a dashboard for the active layer. The cards are
//! kept with the project.

use std::collections::HashMap;

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::RustGisApp;
use crate::sheet::{self, Fmt, V};
use crate::theme::Tokens;

/// What a card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Number,
    Bar,
    Pie,
    Line,
    Table,
    Map,
    Text,
}

impl Kind {
    pub(crate) const ALL: [Kind; 7] = [Kind::Number, Kind::Bar, Kind::Pie, Kind::Line, Kind::Table, Kind::Map, Kind::Text];

    fn label(self) -> &'static str {
        match self {
            Kind::Number => "Number",
            Kind::Bar => "Bar Chart",
            Kind::Pie => "Pie Chart",
            Kind::Line => "Line Chart",
            Kind::Table => "Top Rows",
            Kind::Map => "Map",
            Kind::Text => "Text",
        }
    }
}

/// How a card's values are summed up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stat {
    Count,
    Sum,
    Mean,
    Min,
    Max,
    Median,
    Distinct,
}

impl Stat {
    pub(crate) const ALL: [Stat; 7] = [Stat::Count, Stat::Sum, Stat::Mean, Stat::Min, Stat::Max, Stat::Median, Stat::Distinct];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Stat::Count => "Count",
            Stat::Sum => "Sum",
            Stat::Mean => "Average",
            Stat::Min => "Minimum",
            Stat::Max => "Maximum",
            Stat::Median => "Median",
            Stat::Distinct => "Distinct Values",
        }
    }

    fn of(self, v: &mut [f64], distinct: usize) -> Option<f64> {
        match self {
            Stat::Count => Some(v.len() as f64),
            Stat::Distinct => Some(distinct as f64),
            _ if v.is_empty() => None,
            Stat::Sum => Some(v.iter().sum()),
            Stat::Mean => Some(v.iter().sum::<f64>() / v.len() as f64),
            Stat::Min => v.iter().copied().reduce(f64::min),
            Stat::Max => v.iter().copied().reduce(f64::max),
            Stat::Median => {
                v.sort_by(f64::total_cmp);
                let m = v.len() / 2;
                Some(if v.len().is_multiple_of(2) { (v[m - 1] + v[m]) / 2.0 } else { v[m] })
            }
        }
    }
}

/// A card: what it shows, from which layer and fields, and its size in the grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub kind: Kind,
    #[serde(default)]
    pub title: String,
    /// The layer's name (empty: a Number from a Spreadsheet formula in `field`).
    #[serde(default)]
    pub layer: String,
    /// The field summed up (a Number from the Spreadsheet: a formula such as `=Sheet1!B5`).
    #[serde(default)]
    pub field: String,
    /// The field the bars, slices, line points and table rows are named by.
    #[serde(default)]
    pub group: String,
    pub stat: Stat,
    /// Columns of the grid's four it takes.
    pub span: u8,
    #[serde(default)]
    pub tall: bool,
    /// Bars, slices or rows shown at most.
    #[serde(default = "ten")]
    pub top: usize,
    /// A Text card's text.
    #[serde(default)]
    pub text: String,
    /// Only the features this expression is true of (`DISTRICT = 'Kandal Stueng'`).
    #[serde(default)]
    pub filter: String,
    /// Read from the Spreadsheet instead of a layer: a PivotTable's sheet (following its
    /// slicers), or a range of names and numbers (`Sheet1!A2:B20`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sheet: String,
}

fn ten() -> usize {
    10
}

impl Card {
    pub(crate) fn new(kind: Kind, layer: &str) -> Card {
        Card {
            kind,
            title: String::new(),
            layer: layer.to_string(),
            field: String::new(),
            group: String::new(),
            stat: Stat::Count,
            span: if kind == Kind::Number { 1 } else { 2 },
            tall: matches!(kind, Kind::Map),
            top: 10,
            text: String::new(),
            filter: String::new(),
            sheet: String::new(),
        }
    }

    /// The title shown: its own, else what it shows ("Sum of AREA by DISTRICT").
    pub(crate) fn heading(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        if !self.sheet.is_empty() {
            return self.sheet.clone();
        }
        let stat = tl!(self.stat.label()).to_string();
        let of =
            |f: &str| if f.is_empty() { stat.clone() } else { crate::i18n::fmt("{stat} of {field}", &[("stat", &stat), ("field", f)]) };
        match self.kind {
            Kind::Text => String::new(),
            Kind::Map => self.layer.clone(),
            Kind::Number if self.layer.is_empty() => self.field.clone(),
            Kind::Number => of(&self.field),
            Kind::Table => crate::i18n::fmt("Top {n} by {field}", &[("n", &self.top.to_string()), ("field", &self.field)]),
            _ if self.group.is_empty() => crate::i18n::fmt("{field} in classes", &[("field", &self.field)]),
            _ => crate::i18n::fmt("{what} by {group}", &[("what", &of(&self.field)), ("group", &self.group)]),
        }
    }
}

/// What a card worked out: a number, named values (with the rows each holds, to select them), or
/// the shapes of a map.
#[derive(Clone, Debug, Default)]
struct Answer {
    number: Option<f64>,
    groups: Vec<(String, f64, Vec<usize>)>,
    shapes: Vec<(Vec<Vec<[f64; 2]>>, u8, bool)>,
    extent: Option<[f64; 4]>,
    rows: usize,
    error: Option<String>,
    /// The layer a click on a bar, slice or row selects features of.
    select_on: String,
}

/// The Dashboard: its title, its cards, and what they last worked out.
#[derive(Default)]
pub struct State {
    pub title: String,
    pub cards: Vec<Card>,
    /// Cards count only the selected features (of a layer with a selection).
    pub selected_only: bool,
    editing: bool,
    /// The card whose settings are open.
    setting: Option<usize>,
    /// Answers, with what they were worked out from and when, refreshed each second.
    cache: HashMap<usize, (String, f64, Answer)>,
}

/// Up to the chart colours, a categorical set that reads in light and dark themes.
const COLORS: [Color32; 8] = [
    Color32::from_rgb(76, 120, 168),
    Color32::from_rgb(245, 133, 24),
    Color32::from_rgb(84, 162, 75),
    Color32::from_rgb(228, 87, 86),
    Color32::from_rgb(114, 183, 178),
    Color32::from_rgb(238, 202, 59),
    Color32::from_rgb(178, 121, 162),
    Color32::from_rgb(255, 157, 166),
];

/// The most features a Map card draws.
const MAP_MAX: usize = 20_000;

/// A number as a card writes it: thousands grouped, two decimals for small ones.
pub fn nice(n: f64) -> String {
    let dp = if n.abs() >= 100.0 || n == n.trunc() { 0 } else { 2 };
    sheet::shown(&V::Num(n), Some(&Fmt { thousands: true, dp: Some(dp), ..Fmt::default() }))
}

/// Works out `card` from the layer it names.
fn answer(app: &mut RustGisApp, card: &Card, selected_only: bool) -> Answer {
    let mut a = Answer::default();
    if card.kind == Kind::Text {
        return a;
    }
    if !card.sheet.trim().is_empty() {
        return sheet_answer(app, card, selected_only);
    }
    a.select_on = card.layer.clone();
    if card.layer.is_empty() {
        if card.kind == Kind::Number && card.field.starts_with('=') {
            match app.ui.sheet.book.formula(&card.field) {
                V::Num(n) => a.number = Some(n),
                V::Err(e) => a.error = Some(e.to_string()),
                v => a.error = Some(v.show()),
            }
        } else {
            a.error = Some(tl!("Pick a layer.").to_string());
        }
        return a;
    }
    let Some(l) = layer_named(app, &card.layer) else {
        a.error = Some(crate::i18n::fmt("{name} is no longer in the map.", &[("name", &card.layer)]));
        return a;
    };
    let ds = &l.dataset;
    let mut rows: Vec<usize> =
        if selected_only && !l.selection.is_empty() { l.selection.clone() } else { (0..ds.features.len()).collect() };
    if !card.filter.trim().is_empty() {
        match rustgis_engine::data::query::parse_fields(card.filter.trim(), ds) {
            Ok(e) => rows.retain(|r| rustgis_engine::data::query::eval(&e, ds, *r)),
            Err(e) => {
                a.error = Some(crate::i18n::fmt("The filter: {e}", &[("e", &e)]));
                return a;
            }
        }
    }
    a.rows = rows.len();
    let fi = ds.fields.iter().position(|f| f.name == card.field);
    // A count with no By field counts by the field when it holds words.
    let gi = ds.fields.iter().position(|f| f.name == card.group).or_else(|| {
        fi.filter(|i| card.stat == Stat::Count && card.kind != Kind::Table && ds.fields.get(*i).is_some_and(|f| !f.ty.is_numeric()))
    });
    if card.stat == Stat::Count && fi.is_none() && gi.is_none() && matches!(card.kind, Kind::Bar | Kind::Pie | Kind::Line) {
        a.error = Some(tl!("Pick a field, or a By field to count by.").to_string());
        return a;
    }
    let num = |r: usize| fi.and_then(|fi| ds.features.value(r, fi).as_f64());
    let needs_field = !matches!(card.stat, Stat::Count) || card.kind == Kind::Table;
    if needs_field && fi.is_none() && card.kind != Kind::Map {
        a.error = Some(tl!("Pick a field.").to_string());
        return a;
    }
    match card.kind {
        Kind::Number => {
            let mut v: Vec<f64> = if card.stat == Stat::Count { Vec::new() } else { rows.iter().filter_map(|r| num(*r)).collect() };
            let distinct = if card.stat == Stat::Distinct {
                let fi = fi.unwrap_or(0);
                let mut seen: Vec<String> = rows.iter().map(|r| ds.features.value(*r, fi).to_string()).collect();
                seen.sort_unstable();
                seen.dedup();
                seen.len()
            } else {
                0
            };
            if card.stat == Stat::Count {
                a.number = Some(rows.len() as f64);
            } else {
                a.number = card.stat.of(&mut v, distinct);
            }
        }
        Kind::Bar | Kind::Pie | Kind::Line => {
            if let Some(gi) = gi {
                // Named by the group field's values.
                let mut by: HashMap<String, (Vec<f64>, Vec<usize>)> = HashMap::new();
                for r in &rows {
                    let k = ds.features.value(*r, gi).to_string();
                    let e = by.entry(k).or_default();
                    if let Some(x) = num(*r) {
                        e.0.push(x);
                    }
                    e.1.push(*r);
                }
                let mut g: Vec<(String, f64, Vec<usize>)> = by
                    .into_iter()
                    .filter_map(|(k, (mut v, rs))| {
                        let x = if card.stat == Stat::Count { Some(rs.len() as f64) } else { card.stat.of(&mut v, 0) };
                        x.map(|x| (if k.is_empty() { tl!("(empty)").to_string() } else { k }, x, rs))
                    })
                    .collect();
                if card.kind == Kind::Line {
                    // In the group's order: numbers (years) as numbers.
                    g.sort_by(|a, b| match (a.0.parse::<f64>(), b.0.parse::<f64>()) {
                        (Ok(x), Ok(y)) => x.total_cmp(&y),
                        _ => a.0.cmp(&b.0),
                    });
                } else {
                    g.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    let top = card.top.clamp(2, 50);
                    if g.len() > top {
                        let rest = g.split_off(top - 1);
                        let sum = rest.iter().map(|x| x.1).sum::<f64>();
                        let rs = rest.into_iter().flat_map(|x| x.2).collect();
                        let other = if matches!(card.stat, Stat::Count | Stat::Sum) { sum } else { f64::NAN };
                        if other.is_finite() {
                            g.push((tl!("Other").to_string(), other, rs));
                        }
                    }
                }
                a.groups = g;
            } else {
                // No group: the field's numbers in ten even classes.
                let v: Vec<(f64, usize)> = rows.iter().filter_map(|r| num(*r).map(|x| (x, *r))).collect();
                let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (x, _)| (lo.min(*x), hi.max(*x)));
                if v.is_empty() {
                    a.error = Some(tl!("No numbers to show.").to_string());
                    return a;
                }
                let bins = 10usize;
                let w = ((hi - lo) / bins as f64).max(f64::MIN_POSITIVE);
                let mut g: Vec<(String, f64, Vec<usize>)> = (0..bins).map(|i| (nice(lo + w * i as f64), 0.0, Vec::new())).collect();
                for (x, r) in v {
                    let i = (((x - lo) / w) as usize).min(bins - 1);
                    if let Some(b) = g.get_mut(i) {
                        b.1 += 1.0;
                        b.2.push(r);
                    }
                }
                a.groups = g;
            }
        }
        Kind::Table => {
            let mut v: Vec<(f64, usize)> = rows.iter().filter_map(|r| num(*r).map(|x| (x, *r))).collect();
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            v.truncate(card.top.clamp(1, 100));
            a.groups = v
                .into_iter()
                .map(|(x, r)| {
                    let name = gi.map_or_else(
                        || crate::i18n::fmt("Row {n}", &[("n", &(r + 1).to_string())]),
                        |gi| ds.features.value(r, gi).to_string(),
                    );
                    (name, x, vec![r])
                })
                .collect();
        }
        Kind::Map => {
            let selected: std::collections::HashSet<usize> = l.selection.iter().copied().collect();
            let mut ext = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            let mut grow = |x: f64, y: f64| {
                ext = [ext[0].min(x), ext[1].min(y), ext[2].max(x), ext[3].max(y)];
            };
            let all: Vec<usize> = (0..ds.features.len()).collect();
            let shown = if selected_only && !l.selection.is_empty() { &rows } else { &all };
            for r in shown.iter().take(MAP_MAX) {
                let Some(g) = ds.features.geometry(*r) else { continue };
                let (parts, kind): (Vec<Vec<[f64; 2]>>, u8) = match g {
                    rustgis_engine::data::Geometry::Point(c) => (vec![vec![[c.x, c.y]]], 0),
                    rustgis_engine::data::Geometry::MultiPoint(cs) => (cs.iter().map(|c| vec![[c.x, c.y]]).collect(), 0),
                    rustgis_engine::data::Geometry::Line(ls) => (ls.iter().map(|l| l.iter().map(|c| [c.x, c.y]).collect()).collect(), 1),
                    rustgis_engine::data::Geometry::Polygon(ps) => {
                        (ps.iter().filter_map(|p| p.first()).map(|ring| ring.iter().map(|c| [c.x, c.y]).collect()).collect(), 2)
                    }
                };
                for p in &parts {
                    for c in p {
                        if c[0].is_finite() && c[1].is_finite() {
                            grow(c[0], c[1]);
                        }
                    }
                }
                a.shapes.push((parts, kind, selected.contains(r)));
            }
            if ext[0].is_finite() {
                a.extent = Some(ext);
            }
            if shown.len() > MAP_MAX {
                a.error = Some(crate::i18n::fmt("The first {n} features drawn.", &[("n", &MAP_MAX.to_string())]));
            }
        }
        Kind::Text => {}
    }
    a
}

/// Names and numbers from the Spreadsheet: a PivotTable's rows (the rows its source layer's
/// features are in, to select them), or a range's first and last columns.
fn sheet_answer(app: &mut RustGisApp, card: &Card, selected_only: bool) -> Answer {
    let mut a = Answer::default();
    if card.kind == Kind::Map {
        a.error = Some(tl!("A Map card shows a layer.").to_string());
        return a;
    }
    let src = card.sheet.trim().to_string();
    let pivot_at =
        crate::pivot::sheet_index(&app.ui.sheet.book, &src).filter(|i| app.ui.sheet.book.sheets.get(*i).is_some_and(|s| s.pivot.is_some()));
    let (mut groups, total): (Vec<(String, f64, Vec<usize>)>, Option<f64>) = if let Some(i) = pivot_at {
        let book = &app.ui.sheet.book;
        let Some(p) = book.sheets.get(i).and_then(|s| s.pivot.clone()) else { return a };
        let source = crate::pivot::sheet_index(book, &p.source).and_then(|si| book.sheets.get(si));
        let link = source.and_then(|s| s.link.clone()).filter(|l| !l.table);
        let ids = source.map(|s| s.ids.clone()).unwrap_or_default();
        let selection: Option<std::collections::HashSet<u64>> = link.as_ref().and_then(|l| {
            app.session.map().layers.iter().find(|x| x.name == l.name).map(|x| x.selection.iter().map(|r| *r as u64).collect())
        });
        let keep: Option<std::collections::HashSet<u32>> = selection
            .filter(|sel| selected_only && !sel.is_empty())
            .map(|sel| ids.iter().filter(|(_, id)| sel.contains(id)).map(|(r, _)| *r).collect());
        match crate::pivot::build(&mut app.ui.sheet.book, &p, keep.as_ref()) {
            Ok(b) => {
                if let Some(l) = &link {
                    a.select_on = l.name.clone();
                }
                let rows = |rs: &[u32]| rs.iter().filter_map(|r| ids.get(r).map(|id| *id as usize)).collect::<Vec<usize>>();
                (b.groups.iter().map(|(n, v, rs)| (n.clone(), *v, rows(rs))).collect(), b.grand)
            }
            Err(e) => {
                a.error = Some(e);
                return a;
            }
        }
    } else {
        match app.ui.sheet.book.range_rows(&src) {
            Ok(rows) => {
                let g: Vec<(String, f64, Vec<usize>)> = rows
                    .iter()
                    .filter_map(|r| {
                        let v = r.last()?.replace([',', '%'], "").trim().parse::<f64>().ok()?;
                        let name = if r.len() > 1 { r.first().cloned().unwrap_or_default() } else { String::new() };
                        Some((name, v, Vec::new()))
                    })
                    .collect();
                let sum = g.iter().map(|x| x.1).sum::<f64>();
                (g, Some(sum))
            }
            Err(e) => {
                a.error = Some(crate::i18n::fmt("The range: {e}", &[("e", &e)]));
                return a;
            }
        }
    };
    a.rows = groups.len();
    match card.kind {
        Kind::Number => a.number = total,
        Kind::Line => a.groups = groups,
        Kind::Table => {
            groups.sort_by(|a, b| b.1.total_cmp(&a.1));
            groups.truncate(card.top.clamp(1, 100));
            a.groups = groups;
        }
        _ => {
            groups.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let top = card.top.clamp(2, 50);
            if groups.len() > top {
                let rest = groups.split_off(top - 1);
                let sum = rest.iter().map(|x| x.1).sum::<f64>();
                let rs = rest.into_iter().flat_map(|x| x.2).collect();
                groups.push((tl!("Other").to_string(), sum, rs));
            }
            a.groups = groups;
        }
    }
    if a.groups.is_empty() && a.number.is_none() {
        a.error = Some(tl!("No numbers to show.").to_string());
    }
    a
}

/// A card reading the Spreadsheet (a PivotTable's sheet or a range) added to the Dashboard,
/// which opens.
pub(crate) fn add_sheet_card(app: &mut RustGisApp, kind: Kind, sheet: String, title: String) {
    let card = Card { sheet, title, span: if kind == Kind::Number { 1 } else { 2 }, ..Card::new(kind, "") };
    app.ui.dash.cards.push(card);
    app.ui.dash.cache.clear();
    crate::doctabs::open(app, crate::doctabs::Doc::Dashboard);
}

/// The bars of a Bar card (as a document's chart draws them): named values, largest first.
pub(crate) fn card_bars(app: &mut RustGisApp, card: &Card) -> Result<Vec<(String, f64)>, String> {
    let a = answer(app, card, false);
    if a.groups.is_empty()
        && let Some(e) = a.error
    {
        return Err(e);
    }
    Ok(a.groups.into_iter().map(|(n, v, _)| (n, v)).collect())
}

/// The number of a Number card.
pub(crate) fn card_number(app: &mut RustGisApp, card: &Card) -> Result<f64, String> {
    let a = answer(app, card, false);
    match (a.number, a.error) {
        (Some(n), _) => Ok(n),
        (None, Some(e)) => Err(e),
        (None, None) => Err(tl!("No numbers to show.").to_string()),
    }
}

/// A card's answer: worked out again each second while shown, or when what it reads changes.
fn cached(app: &mut RustGisApp, i: usize, card: &Card, now: f64) -> Answer {
    let selected_only = app.ui.dash.selected_only;
    let layer = layer_named(app, &card.layer);
    let key = format!(
        "{card:?}|{selected_only}|{}|{}|{}|{}",
        app.ui.sheet.book.generation,
        layer.map_or(0, |l| l.dataset.features.len()),
        layer.map_or(0, |l| l.selection.len()),
        layer.and_then(|l| l.selection.first()).copied().unwrap_or(usize::MAX)
    );
    if let Some((k, at, a)) = app.ui.dash.cache.get(&i)
        && *k == key
        && now - at < 1.0
    {
        return a.clone();
    }
    let a = answer(app, card, selected_only);
    app.ui.dash.cache.insert(i, (key, now, a.clone()));
    a
}

/// Selects `rows` of the card's layer (a bar, a slice or a table row clicked); clicked again
/// with the same rows selected, clears the selection.
fn select(app: &mut RustGisApp, layer: &str, rows: &[usize]) {
    if layer.is_empty() || rows.is_empty() {
        return;
    }
    let same = app.session.map().layers.iter().find(|l| l.name == layer).is_some_and(|l| {
        let mut a = l.selection.clone();
        let mut b = rows.to_vec();
        a.sort_unstable();
        b.sort_unstable();
        a == b
    });
    let r = if same {
        app.run("select.clear", json!({}))
    } else {
        app.run("select.rows", json!({"layer": layer, "rows": rows, "mode": "new"}))
    };
    if let Err(e) = r {
        app.session.notify(e, true);
    }
}

/// The Dashboard, filling `ui`.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let now = ui.input(|i| i.time);
    egui::Frame::NONE.fill(t.canvas).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| header(app, ui, &t));
        let setting = app.ui.dash.setting.filter(|i| *i < app.ui.dash.cards.len() && app.ui.dash.editing);
        let avail = ui.available_rect_before_wrap();
        let side = if setting.is_some() { 270.0_f32.min(avail.width() * 0.4) } else { 0.0 };
        let grid_rect = Rect::from_min_max(avail.min, pos2(avail.max.x - side, avail.max.y));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(grid_rect));
        egui::ScrollArea::vertical().id_salt("dash_cards").auto_shrink([false, false]).show(&mut child, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| cards(app, ui, &t, now));
        });
        if let Some(i) = setting {
            let r = Rect::from_min_max(pos2(grid_rect.max.x, avail.min.y), avail.max);
            let mut side_ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
            egui::Frame::NONE.fill(t.pane).stroke(Stroke::new(1.0, t.border)).inner_margin(egui::Margin::same(10)).show(
                &mut side_ui,
                |ui| {
                    ui.set_min_size(ui.available_size());
                    egui::ScrollArea::vertical().id_salt("dash_settings").show(ui, |ui| settings(app, ui, i));
                },
            );
        }
        ui.allocate_rect(avail, Sense::hover());
    });
    ui.ctx().request_repaint_after(web_time::Duration::from_secs(1));
}

fn header(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let d = &mut app.ui.dash;
        if d.editing {
            ui.add(
                egui::TextEdit::singleline(&mut d.title)
                    .hint_text(tl!("Dashboard title"))
                    .desired_width(220.0)
                    .font(FontId::proportional(16.0)),
            );
        } else {
            let title = if d.title.trim().is_empty() { tl!("Dashboard").to_string() } else { d.title.clone() };
            ui.label(egui::RichText::new(title).size(17.0).strong().color(t.text));
        }
        ui.add_space(8.0);
        ui.menu_button(tl!("Add Card ▾"), |ui| {
            for k in Kind::ALL {
                if ui.button(tl!(k.label())).clicked() {
                    let layer =
                        app.session.active_layer.and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone()).unwrap_or_default();
                    let d = &mut app.ui.dash;
                    d.cards.push(Card::new(k, &layer));
                    d.editing = true;
                    d.setting = Some(d.cards.len() - 1);
                    d.cache.clear();
                    ui.close();
                }
            }
        });
        if ui.button(tl!("Auto")).on_hover_text(tl!("Cards for the active layer: counts, sums, charts, top rows and a map")).clicked() {
            auto(app);
        }
        let d = &mut app.ui.dash;
        if ui.selectable_label(d.editing, tl!("Edit")).on_hover_text(tl!("Move, resize and set up the cards")).clicked() {
            d.editing = !d.editing;
            d.setting = None;
        }
        ui.separator();
        if ui
            .checkbox(&mut d.selected_only, tl!("Selected only"))
            .on_hover_text(tl!("Count only the selected features: click a bar, slice or row to select"))
            .changed()
        {
            d.cache.clear();
        }
        if ui.button(tl!("Clear Selection")).clicked() {
            let _ = app.run("select.clear", json!({}));
        }
    });
}

/// The cards in a grid of four columns, each as wide as its span, rows as tall as their tallest.
fn cards(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, now: f64) {
    if app.ui.dash.cards.is_empty() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(tl!("No cards yet.")).size(15.0).color(t.text_dim));
            ui.label(egui::RichText::new(tl!("Add Card, or Auto for the active layer.")).color(t.text_dim));
        });
        return;
    }
    let gap = 10.0;
    let width = ui.available_width();
    let col = ((width - gap * 3.0) / 4.0).max(120.0);
    let unit = 170.0;
    let start = ui.cursor().min;
    let (mut x, mut y, mut row_h) = (0usize, start.y, 0.0f32);
    let n = app.ui.dash.cards.len();
    let mut rects = Vec::with_capacity(n);
    for c in &app.ui.dash.cards {
        let span = usize::from(c.span.clamp(1, 4));
        let h = if c.tall { unit * 2.0 + gap } else { unit };
        if x + span > 4 {
            x = 0;
            y += row_h + gap;
            row_h = 0.0;
        }
        let r = Rect::from_min_size(pos2(start.x + x as f32 * (col + gap), y), vec2(col * span as f32 + gap * (span - 1) as f32, h));
        rects.push(r);
        x += span;
        row_h = row_h.max(h);
    }
    let total = Rect::from_min_max(start, pos2(start.x + width, y + row_h + gap));
    ui.allocate_rect(total, Sense::hover());
    let mut action: Option<(usize, i32)> = None;
    for (i, r) in rects.into_iter().enumerate() {
        let card = app.ui.dash.cards[i].clone();
        let a = cached(app, i, &card, now);
        card_ui(app, ui, t, i, &card, &a, r, &mut action);
    }
    // ◀ ▶ moves, ✕ removes, sizes: after drawing, so the cards drawn keep their places this frame.
    if let Some((i, act)) = action {
        let d = &mut app.ui.dash;
        match act {
            -1 if i > 0 => d.cards.swap(i, i - 1),
            1 if i + 1 < d.cards.len() => d.cards.swap(i, i + 1),
            9 => {
                d.cards.remove(i);
                d.setting = None;
            }
            _ => {}
        }
        d.cache.clear();
    }
}

fn card_ui(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, i: usize, card: &Card, a: &Answer, r: Rect, action: &mut Option<(usize, i32)>) {
    let p = ui.painter_at(r);
    p.rect(r, 8.0, t.pane, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let heading = card.heading();
    if !heading.is_empty() {
        p.text(r.min + vec2(12.0, 10.0), Align2::LEFT_TOP, &heading, crate::theme::semibold(13.0), t.text);
    }
    let body = Rect::from_min_max(r.min + vec2(12.0, if heading.is_empty() { 10.0 } else { 32.0 }), r.max - vec2(12.0, 10.0));
    if let Some(e) = &a.error
        && a.groups.is_empty()
        && a.number.is_none()
        && a.shapes.is_empty()
    {
        p.text(body.center(), Align2::CENTER_CENTER, e, FontId::proportional(12.5), t.text_dim);
    } else {
        match card.kind {
            Kind::Number => number(&p, t, card, a, body),
            Kind::Bar => bars(app, ui, &p, t, card, a, body),
            Kind::Pie => pie(app, ui, &p, t, card, a, body),
            Kind::Line => line(ui, &p, t, a, body),
            Kind::Table => table(app, ui, &p, t, card, a, body),
            Kind::Map => map(&p, a, body),
            Kind::Text => {
                let g = p.layout(card.text.clone(), FontId::proportional(13.5), t.text, body.width());
                p.galley(body.min, g, t.text);
            }
        }
    }
    if app.ui.dash.editing {
        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(pos2(r.max.x - 150.0, r.min.y + 4.0), vec2(146.0, 22.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        tools.spacing_mut().item_spacing = vec2(2.0, 0.0);
        if tools.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
            *action = Some((i, 9));
        }
        if tools.small_button("⚙").on_hover_text(tl!("Settings")).clicked() {
            app.ui.dash.setting = Some(i);
        }
        if tools.small_button("▶").on_hover_text(tl!("Move Later")).clicked() {
            *action = Some((i, 1));
        }
        if tools.small_button("◀").on_hover_text(tl!("Move Earlier")).clicked() {
            *action = Some((i, -1));
        }
        if app.ui.dash.setting == Some(i) {
            ui.painter().rect_stroke(r, 8.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        }
    }
}

fn number(p: &egui::Painter, t: &Tokens, card: &Card, a: &Answer, body: Rect) {
    let text = a.number.map_or_else(|| "–".to_string(), nice);
    let size = (body.height() * 0.42).clamp(20.0, 54.0);
    p.text(pos2(body.min.x, body.center().y - 4.0), Align2::LEFT_CENTER, text, crate::theme::semibold(size), t.accent);
    if !card.layer.is_empty() {
        let n = nice(a.rows as f64);
        let sub = crate::i18n::fmt("of {n} features", &[("n", &n)]);
        p.text(pos2(body.min.x, body.max.y), Align2::LEFT_BOTTOM, sub, FontId::proportional(11.5), t.text_dim);
    }
}

/// Bars, longest first: a click selects their features.
fn bars(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, t: &Tokens, card: &Card, a: &Answer, body: Rect) {
    let n = a.groups.len().max(1);
    let max = a.groups.iter().map(|g| g.1).fold(0.0f64, f64::max).max(f64::MIN_POSITIVE);
    let label_w = (body.width() * 0.32).min(140.0);
    let row = (body.height() / n as f32).min(24.0);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    for (k, (name, v, rows)) in a.groups.iter().enumerate() {
        let y = body.min.y + k as f32 * row;
        let lr = Rect::from_min_size(pos2(body.min.x, y), vec2(label_w - 6.0, row));
        p.with_clip_rect(lr).text(pos2(lr.max.x, lr.center().y), Align2::RIGHT_CENTER, name, FontId::proportional(11.5), t.text_dim);
        let w = ((v / max).max(0.0) as f32) * (body.width() - label_w - 60.0);
        let br = Rect::from_min_size(pos2(body.min.x + label_w, y + row * 0.15), vec2(w.max(1.0), row * 0.7));
        let hot = pointer.is_some_and(|pp| Rect::from_min_max(pos2(body.min.x, y), pos2(body.max.x, y + row)).contains(pp));
        let color = COLORS[0];
        p.rect_filled(br, 2.0, if hot { color.gamma_multiply(1.25) } else { color });
        p.text(pos2(br.max.x + 4.0, br.center().y), Align2::LEFT_CENTER, nice(*v), FontId::proportional(11.0), t.text);
        let rect = Rect::from_min_max(pos2(body.min.x, y), pos2(body.max.x, y + row));
        let resp = ui.interact(
            rect,
            egui::Id::unique(("dash_bar", card.layer.as_str(), card.group.as_str(), k, body.min.x as i32, body.min.y as i32)),
            Sense::click(),
        );
        if resp.on_hover_text(crate::i18n::fmt("{name}: {n} (click to select)", &[("name", name), ("n", &nice(*v))])).clicked() {
            select(app, &a.select_on, rows);
        }
    }
}

/// Slices, largest first, with a legend: a click selects their features.
fn pie(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, t: &Tokens, card: &Card, a: &Answer, body: Rect) {
    let total: f64 = a.groups.iter().map(|g| g.1.max(0.0)).sum();
    if total <= 0.0 {
        return;
    }
    let rad = (body.height().min(body.width() * 0.5) / 2.0 - 2.0).max(10.0);
    let c = pos2(body.min.x + rad + 2.0, body.center().y);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let hover_angle = pointer.filter(|pp| pp.distance(c) <= rad).map(|pp| {
        let a = (pp.y - c.y).atan2(pp.x - c.x) + std::f32::consts::FRAC_PI_2;
        if a < 0.0 { a + std::f32::consts::TAU } else { a }
    });
    let mut start = 0.0f32;
    let legend_x = c.x + rad + 14.0;
    let line_h = 17.0;
    for (k, (name, v, rows)) in a.groups.iter().enumerate() {
        let sweep = (v.max(0.0) / total) as f32 * std::f32::consts::TAU;
        let color = COLORS[k % COLORS.len()];
        let hot = hover_angle.is_some_and(|h| h >= start && h < start + sweep);
        let steps = ((sweep / 0.08).ceil() as usize).max(2);
        let mut pts = vec![c];
        for s in 0..=steps {
            let ang = start + sweep * s as f32 / steps as f32 - std::f32::consts::FRAC_PI_2;
            let rr = if hot { rad + 3.0 } else { rad };
            pts.push(c + vec2(ang.cos(), ang.sin()) * rr);
        }
        // One fan of triangles, as the slice can be wider than half a circle: drawn one by one,
        // each would show its edges. Its rim is smoothed by a line over it.
        let mut fan = egui::Mesh::default();
        for q in &pts {
            fan.colored_vertex(*q, color);
        }
        for i in 1..pts.len() as u32 - 1 {
            fan.add_triangle(0, i, i + 1);
        }
        p.add(egui::Shape::mesh(fan));
        p.add(egui::Shape::line(pts.split_off(1), Stroke::new(1.0, color)));
        if hot && ui.input(|i| i.pointer.primary_clicked()) {
            select(app, &a.select_on, rows);
        }
        let ly = body.min.y + k as f32 * line_h;
        if ly + line_h <= body.max.y {
            p.rect_filled(Rect::from_min_size(pos2(legend_x, ly + 4.0), vec2(10.0, 10.0)), 2.0, color);
            let pct = v / total * 100.0;
            let text = format!("{name}  {}  ({pct:.0}%)", nice(*v));
            p.with_clip_rect(Rect::from_min_max(pos2(legend_x, ly), pos2(body.max.x, ly + line_h))).text(
                pos2(legend_x + 15.0, ly + line_h / 2.0),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(11.5),
                t.text,
            );
        }
        start += sweep;
    }
    let hint = egui::Id::unique(("dash_pie", card.layer.as_str(), body.min.x as i32, body.min.y as i32));
    let resp = ui.interact(Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0)), hint, Sense::click());
    resp.on_hover_text(tl!("Click a slice to select its features"));
}

/// Points joined in the group's order, with the axis's lowest and highest values.
fn line(ui: &Ui, p: &egui::Painter, t: &Tokens, a: &Answer, body: Rect) {
    let n = a.groups.len();
    if n == 0 {
        return;
    }
    let (lo, hi) = a.groups.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), g| (lo.min(g.1), hi.max(g.1)));
    let (lo, hi) = if hi > lo { (lo.min(0.0), hi) } else { (lo - 1.0, hi + 1.0) };
    let plot = Rect::from_min_max(body.min + vec2(44.0, 4.0), body.max - vec2(4.0, 18.0));
    let at = |k: usize, v: f64| -> Pos2 {
        let x = if n > 1 { plot.min.x + plot.width() * k as f32 / (n - 1) as f32 } else { plot.center().x };
        pos2(x, plot.max.y - ((v - lo) / (hi - lo)) as f32 * plot.height())
    };
    p.line_segment([pos2(plot.min.x, plot.max.y), plot.max], Stroke::new(1.0, t.border));
    p.text(pos2(plot.min.x - 4.0, plot.min.y), Align2::RIGHT_TOP, nice(hi), FontId::proportional(10.5), t.text_dim);
    p.text(pos2(plot.min.x - 4.0, plot.max.y), Align2::RIGHT_BOTTOM, nice(lo), FontId::proportional(10.5), t.text_dim);
    let pts: Vec<Pos2> = a.groups.iter().enumerate().map(|(k, g)| at(k, g.1)).collect();
    p.add(egui::Shape::line(pts.clone(), Stroke::new(2.0, COLORS[0])));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let step = (n / 6).max(1);
    for (k, (pt, g)) in pts.iter().zip(&a.groups).enumerate() {
        p.circle_filled(*pt, 3.0, COLORS[0]);
        if k % step == 0 || k + 1 == n {
            p.text(pos2(pt.x, plot.max.y + 3.0), Align2::CENTER_TOP, &g.0, FontId::proportional(10.5), t.text_dim);
        }
        if pointer.is_some_and(|pp| pp.distance(*pt) < 8.0) {
            p.text(*pt - vec2(0.0, 8.0), Align2::CENTER_BOTTOM, format!("{}: {}", g.0, nice(g.1)), FontId::proportional(11.5), t.text);
        }
    }
}

/// The rows with the largest values: a click selects the row's feature.
fn table(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, t: &Tokens, card: &Card, a: &Answer, body: Rect) {
    let row = 20.0;
    for (k, (name, v, rows)) in a.groups.iter().enumerate() {
        let y = body.min.y + k as f32 * row;
        if y + row > body.max.y {
            break;
        }
        let rr = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), row));
        let resp =
            ui.interact(rr, egui::Id::unique(("dash_row", card.layer.as_str(), k, body.min.x as i32, body.min.y as i32)), Sense::click());
        if resp.hovered() {
            p.rect_filled(rr, 3.0, t.hover);
        } else if k % 2 == 1 {
            p.rect_filled(rr, 0.0, t.ribbon.gamma_multiply(0.5));
        }
        p.text(pos2(rr.min.x + 4.0, rr.center().y), Align2::LEFT_CENTER, format!("{}.", k + 1), FontId::proportional(11.5), t.text_dim);
        p.with_clip_rect(Rect::from_min_max(rr.min, pos2(rr.max.x - 90.0, rr.max.y))).text(
            pos2(rr.min.x + 28.0, rr.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(12.0),
            t.text,
        );
        p.text(pos2(rr.max.x - 4.0, rr.center().y), Align2::RIGHT_CENTER, nice(*v), crate::theme::semibold(12.0), t.text);
        if resp.clicked() {
            select(app, &a.select_on, rows);
        }
    }
}

/// The layer's shapes, the selected ones highlighted.
fn map(p: &egui::Painter, a: &Answer, body: Rect) {
    let Some(e) = a.extent else { return };
    let (w, h) = ((e[2] - e[0]).max(1e-9), (e[3] - e[1]).max(1e-9));
    let s = (body.width() as f64 / w).min(body.height() as f64 / h);
    let off = vec2(((body.width() as f64 - w * s) / 2.0) as f32, ((body.height() as f64 - h * s) / 2.0) as f32);
    let to = |c: &[f64; 2]| pos2(body.min.x + off.x + ((c[0] - e[0]) * s) as f32, body.max.y - off.y - ((c[1] - e[1]) * s) as f32);
    let any_selected = a.shapes.iter().any(|x| x.2);
    let base = if any_selected { COLORS[0].gamma_multiply(0.35) } else { COLORS[0] };
    let hi = Color32::from_rgb(255, 200, 0);
    // Unselected first, so the selected are on top.
    for pass in [false, true] {
        for (parts, kind, sel) in a.shapes.iter().filter(|x| x.2 == pass) {
            let color = if *sel { hi } else { base };
            for part in parts {
                let pts: Vec<Pos2> = part.iter().map(to).collect();
                match kind {
                    0 => {
                        if let Some(pt) = pts.first() {
                            p.circle_filled(*pt, if *sel { 3.5 } else { 2.5 }, color);
                        }
                    }
                    1 => {
                        p.add(egui::Shape::line(pts, Stroke::new(if *sel { 2.0 } else { 1.2 }, color)));
                    }
                    _ => {
                        p.add(egui::Shape::closed_line(pts, Stroke::new(if *sel { 1.5 } else { 0.8 }, color)));
                    }
                }
            }
        }
    }
}

/// The settings of card `i`: what it shows, from which layer and fields, its size.
fn settings(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let layers = all_layer_names(app);
    let pivots: Vec<String> = app.ui.sheet.book.sheets.iter().filter(|s| s.pivot.is_some()).map(|s| s.name.clone()).collect();
    let Some(mut card) = app.ui.dash.cards.get(i).cloned() else { return };
    let fields: Vec<(String, bool)> = app
        .session
        .map()
        .layers
        .iter()
        .find(|l| l.name == card.layer)
        .map(|l| l.dataset.fields.iter().map(|f| (f.name.clone(), f.ty.is_numeric())).collect())
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Card")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(tl!("Done")).clicked() {
                app.ui.dash.setting = None;
            }
        });
    });
    egui::Grid::new(egui::Id::unique("dash_settings_grid")).num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Shows"));
        egui::ComboBox::from_id_salt("dash_kind").selected_text(tl!(card.kind.label())).show_ui(ui, |ui| {
            for k in Kind::ALL {
                ui.selectable_value(&mut card.kind, k, tl!(k.label()));
            }
        });
        ui.end_row();
        ui.label(tl!("Title"));
        let hint = card.heading();
        ui.add(egui::TextEdit::singleline(&mut card.title).hint_text(hint).desired_width(150.0));
        ui.end_row();
        if card.kind == Kind::Text {
            return;
        }
        ui.label(tl!("Layer"));
        let from_sheet = !card.sheet.is_empty();
        let layer_text = if from_sheet {
            tl!("Spreadsheet").to_string()
        } else if card.layer.is_empty() {
            tl!("Spreadsheet formula").to_string()
        } else {
            card.layer.clone()
        };
        egui::ComboBox::from_id_salt("dash_layer").selected_text(layer_text).width(150.0).show_ui(ui, |ui| {
            if card.kind == Kind::Number && ui.selectable_label(card.layer.is_empty() && !from_sheet, tl!("Spreadsheet formula")).clicked()
            {
                card.layer.clear();
                card.sheet.clear();
            }
            if card.kind != Kind::Map
                && ui
                    .selectable_label(from_sheet, tl!("Spreadsheet"))
                    .on_hover_text(tl!("A PivotTable's sheet, or a range of names and numbers"))
                    .clicked()
                && !from_sheet
            {
                card.layer.clear();
                card.sheet = pivots.first().cloned().unwrap_or_else(|| "Sheet1!A1:B10".to_string());
            }
            for l in &layers {
                if ui.selectable_label(card.layer == *l && !from_sheet, l.as_str()).clicked() {
                    card.layer = l.clone();
                    card.sheet.clear();
                }
            }
        });
        ui.end_row();
        if !card.sheet.is_empty() {
            ui.label(tl!("From"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut card.sheet).hint_text("Sheet1!A2:B20").desired_width(118.0));
                ui.menu_button("▾", |ui| {
                    for p in &pivots {
                        if ui.button(p.as_str()).clicked() {
                            card.sheet = p.clone();
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text(tl!("PivotTables"));
            });
            ui.end_row();
            if card.kind != Kind::Number {
                ui.label(tl!("Show at most"));
                ui.add(egui::DragValue::new(&mut card.top).range(2..=50));
                ui.end_row();
            }
            return;
        }
        if card.layer.is_empty() && card.kind == Kind::Number {
            ui.label(tl!("Formula"));
            ui.add(egui::TextEdit::singleline(&mut card.field).hint_text("=SUM(Sheet1!B2:B20)").desired_width(150.0));
            ui.end_row();
            return;
        }
        if card.kind == Kind::Map {
            return;
        }
        if card.kind != Kind::Table {
            ui.label(tl!("Summary"));
            egui::ComboBox::from_id_salt("dash_stat").selected_text(tl!(card.stat.label())).show_ui(ui, |ui| {
                for s in Stat::ALL {
                    ui.selectable_value(&mut card.stat, s, tl!(s.label()));
                }
            });
            ui.end_row();
        }
        let numeric_only = card.kind == Kind::Table || !matches!(card.stat, Stat::Count | Stat::Distinct);
        ui.label(if card.kind == Kind::Table { tl!("Sorted by") } else { tl!("Field") });
        egui::ComboBox::from_id_salt("dash_field").selected_text(card.field.as_str()).width(150.0).show_ui(ui, |ui| {
            for (f, num) in &fields {
                if *num || !numeric_only {
                    ui.selectable_value(&mut card.field, f.clone(), f.as_str());
                }
            }
        });
        ui.end_row();
        if card.kind != Kind::Number {
            ui.label(if card.kind == Kind::Table { tl!("Named by") } else { tl!("By") });
            let none = tl!("(classes of the field)").to_string();
            egui::ComboBox::from_id_salt("dash_group")
                .selected_text(if card.group.is_empty() { none.clone() } else { card.group.clone() })
                .width(150.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut card.group, String::new(), none.as_str());
                    for (f, _) in &fields {
                        ui.selectable_value(&mut card.group, f.clone(), f.as_str());
                    }
                });
            ui.end_row();
            ui.label(tl!("Show at most"));
            ui.add(egui::DragValue::new(&mut card.top).range(2..=50));
            ui.end_row();
        }
        ui.label(tl!("Filter"));
        ui.add(egui::TextEdit::singleline(&mut card.filter).hint_text("REGION = 'West'").desired_width(150.0))
            .on_hover_text(tl!("Only the features this expression is true of"));
        ui.end_row();
    });
    if card.kind == Kind::Text {
        ui.add(egui::TextEdit::multiline(&mut card.text).desired_rows(6).desired_width(f32::INFINITY));
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tl!("Width"));
        for s in 1..=4u8 {
            ui.selectable_value(&mut card.span, s, s.to_string());
        }
        ui.checkbox(&mut card.tall, tl!("Tall"));
    });
    let d = &mut app.ui.dash;
    if d.cards.get(i) != Some(&card) {
        if let Some(c) = d.cards.get_mut(i) {
            *c = card;
        }
        d.cache.remove(&i);
    }
}

/// Cards for the active layer: its feature count, the sum of its first number field, bars of its
/// first text field, a map, and its top rows.
fn auto(app: &mut RustGisApp) {
    let Some(l) = app.session.active_layer.and_then(|id| app.session.map().layer(id)) else {
        return app.session.notify(tl!("Select a layer in the Layers pane first.").to_string(), true);
    };
    let name = l.name.clone();
    let num = l
        .dataset
        .fields
        .iter()
        .find(|f| f.ty.is_numeric() && !f.name.eq_ignore_ascii_case("fid") && !f.name.eq_ignore_ascii_case("id"))
        .map(|f| f.name.clone());
    let text = grouping_field(&l.dataset);
    let names = naming_field(&l.dataset);
    let has_shapes = l.dataset.geometry_type != rustgis_engine::data::GeometryType::None;
    let mut cards = vec![Card { title: crate::i18n::fmt("{name}: features", &[("name", &name)]), ..Card::new(Kind::Number, &name) }];
    if let Some(f) = &num {
        cards.push(Card { field: f.clone(), stat: Stat::Sum, ..Card::new(Kind::Number, &name) });
        cards.push(Card { field: f.clone(), stat: Stat::Mean, ..Card::new(Kind::Number, &name) });
    }
    if let Some(g) = &text {
        cards.push(Card { group: g.clone(), stat: Stat::Count, ..Card::new(Kind::Bar, &name) });
        cards.push(Card { group: g.clone(), stat: Stat::Count, ..Card::new(Kind::Pie, &name) });
    }
    if has_shapes {
        cards.push(Card::new(Kind::Map, &name));
    }
    if let Some(f) = &num {
        cards.push(Card { field: f.clone(), group: names.clone().unwrap_or_default(), tall: true, ..Card::new(Kind::Table, &name) });
        if text.is_none() {
            cards.push(Card { field: f.clone(), ..Card::new(Kind::Bar, &name) });
        }
    }
    let d = &mut app.ui.dash;
    if d.title.trim().is_empty() {
        d.title = name;
    }
    d.cards.extend(cards);
    d.cache.clear();
}

/// The layer named `name`: in the map shown, else in another map of the project (a Dashboard or
/// Document keeps reading a layer when the map shown is another).
pub(crate) fn layer_named<'a>(app: &'a RustGisApp, name: &str) -> Option<&'a rustgis_engine::map::Layer> {
    app.session
        .map()
        .layers
        .iter()
        .find(|l| l.name == name)
        .or_else(|| app.session.project.maps.iter().flat_map(|m| m.layers.iter()).find(|l| l.name == name))
}

/// The names of the layers of every map, the map shown's first, each once.
pub(crate) fn all_layer_names(app: &RustGisApp) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    app.session
        .map()
        .layers
        .iter()
        .chain(app.session.project.maps.iter().flat_map(|m| m.layers.iter()))
        .filter(|l| seen.insert(l.name.clone()))
        .map(|l| l.name.clone())
        .collect()
}

/// The text field that groups the features best: the one with the fewest different values of
/// more than one (a province's name, not a commune's code), read from the first rows.
pub(crate) fn grouping_field(ds: &rustgis_engine::data::Dataset) -> Option<String> {
    let rows = ds.features.len().min(5000);
    let mut best: Option<(usize, String)> = None;
    for (i, f) in ds.fields.iter().enumerate() {
        if f.ty.is_numeric() {
            continue;
        }
        let mut seen = std::collections::HashSet::new();
        for r in 0..rows {
            seen.insert(ds.features.value(r, i).to_string());
            if seen.len() > 60 {
                break;
            }
        }
        let n = seen.len();
        if (2..=60).contains(&n) && best.as_ref().is_none_or(|(m, _)| n < *m) {
            best = Some((n, f.name.clone()));
        }
    }
    best.map(|(_, n)| n).or_else(|| ds.fields.iter().find(|f| !f.ty.is_numeric()).map(|f| f.name.clone()))
}

/// The text field that names each feature: one called like NAME (a commune's name, not its
/// code), else the first text field.
pub(crate) fn naming_field(ds: &rustgis_engine::data::Dataset) -> Option<String> {
    let text = || ds.fields.iter().filter(|f| !f.ty.is_numeric());
    text()
        .find(|f| f.name.to_lowercase().contains("name") && !f.name.to_lowercase().contains("_kh"))
        .or_else(|| text().find(|f| f.name.to_lowercase().contains("name")))
        .or_else(|| text().next())
        .map(|f| f.name.clone())
}

/// The project's setting key for the Dashboard.
pub(crate) const KEY: &str = "dashboard";

/// Keeps the Dashboard with the project (when saved); an empty one isn't kept.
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
    let d = &app.ui.dash;
    if d.cards.is_empty() && d.title.trim().is_empty() {
        return None;
    }
    Some(json!({"title": d.title, "selectedOnly": d.selected_only, "cards": d.cards}))
}

/// The Dashboard the project now open kept (an empty one if none).
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY);
    let cards = v.and_then(|v| serde_json::from_value::<Vec<Card>>(v["cards"].clone()).ok()).unwrap_or_default();
    let title = v.and_then(|v| v["title"].as_str()).unwrap_or_default().to_string();
    let selected_only = v.and_then(|v| v["selectedOnly"].as_bool()).unwrap_or(false);
    app.ui.dash = State { title, cards, selected_only, ..State::default() };
    // Kept back as this version writes it: an older project's isn't taken for a change.
    keep_in_project(app);
    app.ui.doc_tabs.forget_unsaved();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_and_numbers() {
        let mut v = vec![3.0, 1.0, 2.0, 10.0];
        assert_eq!(Stat::Median.of(&mut v, 0), Some(2.5));
        assert_eq!(Stat::Sum.of(&mut [], 0), None);
        assert_eq!(Stat::Count.of(&mut [], 0), Some(0.0));
        assert_eq!(nice(1234567.0), "1,234,567");
        assert_eq!(nice(4.256), "4.26");
        let c = Card { field: "POP".into(), group: "REGION".into(), stat: Stat::Sum, ..Card::new(Kind::Bar, "Cities") };
        let back: Card = serde_json::from_value(serde_json::to_value(&c).unwrap_or_default()).unwrap_or_else(|_| Card::new(Kind::Text, ""));
        assert_eq!(back, c);
    }

    #[test]
    fn auto_cards_answer_from_the_sample() {
        let mut app = RustGisApp::with_sample();
        let id = app.session.map().layers.iter().find(|l| !l.dataset.fields.is_empty() && !l.dataset.features.is_empty()).map(|l| l.id);
        app.session.active_layer = id;
        auto(&mut app);
        assert!(app.ui.dash.cards.len() >= 3);
        let cards = app.ui.dash.cards.clone();
        for c in &cards {
            let a = answer(&mut app, c, false);
            assert!(a.error.is_none() || c.kind == Kind::Map, "{c:?}: {:?}", a.error);
        }
        let count = answer(&mut app, &cards[0], false).number.unwrap_or(-1.0);
        assert!(count > 0.0);
        keep_in_project(&mut app);
        app.ui.dash = State::default();
        follow_project(&mut app);
        assert_eq!(app.ui.dash.cards, cards);
    }
}
