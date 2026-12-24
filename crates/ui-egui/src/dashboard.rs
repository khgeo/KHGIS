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
use crate::placemap::{self, Shape};
use crate::sheet::{self, Fmt, V};
use crate::theme::Tokens;
use rustgis_engine::cmd::fromtable::{self, Rows};
use rustgis_engine::map::presentation::{Chart, Step};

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
    /// A Chart Gallery chart: its parameters are the card's text.
    Plot,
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
            Kind::Plot => "Gallery Chart",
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
    /// A Number card: written after it (`%`, ` km²`), said under it, and what it is out of (a ring
    /// shows how much of it there is).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<f64>,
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
            tall: matches!(kind, Kind::Map | Kind::Plot),
            top: 10,
            text: String::new(),
            filter: String::new(),
            sheet: String::new(),
            unit: String::new(),
            note: String::new(),
            whole: None,
        }
    }

    /// The title shown: its own, else what it shows ("Sum of AREA by DISTRICT").
    pub(crate) fn heading(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        // A PivotTable's sheet or a range is named; a sheet's columns are said as a layer's fields.
        if !self.sheet.is_empty() && self.field.is_empty() && self.group.is_empty() {
            return self.sheet.clone();
        }
        let stat = tl!(self.stat.label()).to_string();
        let of =
            |f: &str| if f.is_empty() { stat.clone() } else { crate::i18n::fmt("{stat} of {field}", &[("stat", &stat), ("field", f)]) };
        match self.kind {
            Kind::Text | Kind::Plot => String::new(),
            Kind::Map if self.group.is_empty() && !self.field.is_empty() => self.field.clone(),
            Kind::Map if self.group.is_empty() => self.layer.clone(),
            Kind::Number if self.layer.is_empty() && self.sheet.is_empty() => self.field.clone(),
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
    /// The areas a map fills, and how many names no place has, the first few said.
    fills: Vec<Fill>,
    lost: (usize, String),
    /// The groups' names are places' or a column's values: a click on one picks it for every card.
    named: bool,
    /// The least and greatest of its scale while years are played: one scale for them all.
    scale: Option<(f64, f64)>,
}

/// An area a Map card fills by its value (none: no data).
#[derive(Clone, Debug)]
struct Fill {
    name: String,
    /// A place's code; empty for a layer's own polygon.
    code: String,
    value: Option<f64>,
    shape: std::sync::Arc<Shape>,
    keys: Vec<String>,
    rows: Vec<usize>,
}

/// What was clicked: every card then shows it alone, or, where it is one of the card's own names,
/// lights it among the others.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pick {
    shown: String,
    /// It as [`placemap::key`] writes it: a place's names in both languages, and its code.
    keys: Vec<String>,
    /// Only in this column: a year played, which a number elsewhere may equal.
    within: Option<String>,
}

impl Pick {
    fn year(column: &str, value: &str) -> Pick {
        Pick { shown: value.to_string(), keys: vec![placemap::key(value)], within: Some(column.to_string()) }
    }

    fn of(name: &str) -> Pick {
        let mut keys = vec![placemap::key(name)];
        // A place under its other names too.
        if let Some((n, at)) = placemap::places(&[name.to_string()], &[])
            && let Some(p) = at.first().copied().flatten().and_then(|i| placemap::level(n)?.places.get(i))
        {
            keys.extend(p.keys());
        }
        keys.retain(|k| !k.is_empty());
        Pick { shown: name.to_string(), keys, within: None }
    }

    fn has(&self, name: &str) -> bool {
        self.keys.contains(&placemap::key(name))
    }
}

/// The Dashboard: its title, its cards, and what they last worked out.
#[derive(Default)]
pub struct State {
    pub title: String,
    /// Said under the title.
    pub about: String,
    /// Its colours, by their place in [`THEMES`].
    pub theme: usize,
    /// Colours the maps give their classes, by the class's name, and what they were read for.
    classes: Option<(usize, HashMap<String, Color32>)>,
    pub cards: Vec<Card>,
    /// Cards count only the selected features (of a layer with a selection).
    pub selected_only: bool,
    editing: bool,
    /// The card whose settings are open.
    setting: Option<usize>,
    /// Answers, with what they were worked out from and when, refreshed each second.
    cache: HashMap<usize, (String, f64, Answer)>,
    /// Gallery charts drawn, by their card, with what they were drawn from.
    drawn: HashMap<usize, (String, Result<egui::TextureHandle, String>)>,
    pick: Option<Pick>,
    /// The years being played, and the column that has them, with what it was found for.
    play: Option<Play>,
    years: Option<(String, Option<Years>)>,
    /// A sheet's rows, by its name and the workbook's state.
    table: Option<((String, u64), std::rc::Rc<Rows>)>,
    /// A layer's polygons, by the layer and the state of its shapes.
    shapes: Option<((String, u64, usize), std::rc::Rc<LayerShapes>)>,
}

/// A column's years (or months, or days), in order.
type Years = (String, Vec<String>);

/// The cards shown year by year.
struct Play {
    values: Vec<String>,
    column: String,
    at: usize,
    /// When this one came, while it runs.
    since: Option<f64>,
    /// Each card's scale over them all.
    scales: Vec<Option<(f64, f64)>>,
}

/// Seconds a year stays.
const YEAR_S: f64 = 1.8;

/// The shapes of a layer's rows, none for a row without a polygon.
type LayerShapes = Vec<Option<std::sync::Arc<Shape>>>;

/// A dashboard's colours: its name, the band behind its title (from, to), and eight for its
/// charts, the first the main one; told apart in light and dark.
struct Theme {
    name: &'static str,
    band: (u32, u32),
    colors: [u32; 8],
}

const THEMES: [Theme; 6] = [
    Theme {
        name: "Ocean",
        band: (0x0F2F4F, 0x1F6F9F),
        colors: [0x2F7FB8, 0xF28E2B, 0x3BA99C, 0xE15759, 0x7B6FB5, 0xEDC948, 0x59A14F, 0xB07AA1],
    },
    Theme {
        name: "Forest",
        band: (0x12372A, 0x3F7D58),
        colors: [0x3F8F63, 0xD98E32, 0x2F7F93, 0xC8553D, 0x8BA94A, 0x6C5B7B, 0xE3C567, 0x6FB1A0],
    },
    Theme {
        name: "Earth",
        band: (0x3E2417, 0x9A5B34),
        colors: [0xB5652F, 0x3F7F8C, 0xD9A441, 0x7A8B45, 0x8C3B3B, 0x5B6C8F, 0xC98F6B, 0x9C7AA0],
    },
    Theme {
        name: "Plum",
        band: (0x2E1A47, 0x7B3F98),
        colors: [0x7F4FA8, 0xE4687A, 0x3E8FB0, 0xF0A24B, 0x5FA777, 0xC04F9A, 0x8C96C6, 0xE7C75B],
    },
    Theme {
        name: "Graphite",
        band: (0x1D232B, 0x46525F),
        colors: [0x4C78A8, 0xF58518, 0x54A24B, 0xE45756, 0x72B7B2, 0xEECA3B, 0xB279A2, 0xFF9DA6],
    },
    Theme {
        name: "Sunset",
        band: (0x5B1A2E, 0xE0663C),
        colors: [0xD9573B, 0x2F6F8F, 0xF2B04A, 0x7A4B8C, 0x4FA58C, 0xB83B5E, 0x8AA04E, 0x5C6F9E],
    },
];

fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn theme(app: &RustGisApp) -> &'static Theme {
    THEMES.get(app.ui.dash.theme).unwrap_or(&THEMES[0])
}

fn color_at(app: &RustGisApp, k: usize) -> Color32 {
    let c = &theme(app).colors;
    hex(c[k % c.len()])
}

/// The colours the project's maps give their classes, by their names.
pub(crate) fn class_colors(app: &mut RustGisApp) -> Vec<(String, rustgis_engine::map::Rgba)> {
    class_color(app, "");
    let of = |c: &Color32| rustgis_engine::map::Rgba::rgb(c.r(), c.g(), c.b());
    app.ui.dash.classes.iter().flat_map(|c| c.1.iter().map(|(n, c)| (n.clone(), of(c)))).collect()
}

/// The colour a class has on the project's maps, so water is blue in a chart as on the map.
fn class_color(app: &mut RustGisApp, name: &str) -> Option<Color32> {
    let layers: usize = app.session.project.maps.iter().map(|m| m.layers.len() + 1000).sum();
    if app.ui.dash.classes.as_ref().is_none_or(|c| c.0 != layers) {
        let mut found: HashMap<String, Color32> = HashMap::new();
        for l in app.session.project.maps.iter().flat_map(|m| &m.layers) {
            let rows: Vec<(rustgis_engine::map::Rgba, String)> = match &l.raster {
                Some(r) => r.legend_classes(true).unwrap_or_default(),
                None => {
                    let e = l.shown_legend(1.0).unwrap_or_default();
                    if e.len() < 2 { Vec::new() } else { e.into_iter().filter(|e| !e.fallback).map(|e| (e.symbol.fill, e.label)).collect() }
                }
            };
            for (c, label) in rows.into_iter().take(60) {
                // `Mild (0.30 to 0.40)` is Mild.
                let short = label.split(" (").next().unwrap_or(&label).trim().to_lowercase();
                // Names, not ranges of numbers.
                if short.chars().next().is_some_and(char::is_alphabetic) {
                    found.entry(short).or_insert_with(|| Color32::from_rgb(c.r(), c.g(), c.b()));
                }
            }
        }
        app.ui.dash.classes = Some((layers, found));
    }
    app.ui.dash.classes.as_ref()?.1.get(&name.trim().to_lowercase()).copied()
}

/// The colours of a card's groups: their classes' on the maps where every one has one, else the
/// dashboard's in turn.
fn group_colors(app: &mut RustGisApp, a: &Answer) -> (Vec<Color32>, bool) {
    let known: Vec<Option<Color32>> = a.groups.iter().map(|g| class_color(app, &g.0)).collect();
    if known.len() > 1 && known.iter().all(Option::is_some) {
        return (known.into_iter().flatten().collect(), true);
    }
    ((0..a.groups.len()).map(|k| color_at(app, k)).collect(), false)
}

/// The most features a Map card draws.
const MAP_MAX: usize = 20_000;

/// A number as a card writes it: thousands grouped, two decimals for small ones.
pub fn nice(n: f64) -> String {
    let dp = if n.abs() >= 100.0 || n == n.trunc() { 0 } else { 2 };
    sheet::shown(&V::Num(n), Some(&Fmt { thousands: true, dp: Some(dp), ..Fmt::default() }))
}

/// Works out `card` for the Dashboard: all it has where what was picked is one of its own names
/// (which is lit), else only what is of it, where it has any.
fn picked_answer(app: &mut RustGisApp, card: &Card, selected_only: bool) -> Answer {
    let Some(pick) = app.ui.dash.pick.clone() else { return answer(app, card, selected_only) };
    let a = answer(app, card, selected_only);
    let own = a.named && a.groups.iter().any(|g| pick.has(&g.0)) || a.fills.iter().any(|f| f.keys.iter().any(|k| pick.keys.contains(k)));
    if own || matches!(card.kind, Kind::Text | Kind::Plot) {
        return a;
    }
    let b = work(app, card, selected_only, Some(&pick));
    if b.error.is_some() { a } else { b }
}

/// Works out `card` from the layer it names.
fn answer(app: &mut RustGisApp, card: &Card, selected_only: bool) -> Answer {
    work(app, card, selected_only, None)
}

/// The rows of `ds` with a value that is `pick`, in the first text field that has it; none where
/// no field has.
fn rows_of(ds: &rustgis_engine::data::Dataset, pick: &Pick) -> Option<std::collections::HashSet<usize>> {
    let of = |i: &usize| ds.fields.get(*i).is_some_and(|f| pick.within.as_ref().map_or(!f.ty.is_numeric(), |w| *w == f.name));
    (0..ds.fields.len()).filter(of).find_map(|i| {
        let mut known: HashMap<String, bool> = HashMap::new();
        let mut out = std::collections::HashSet::new();
        for (r, v) in ds.features.column(i).enumerate() {
            if v.is_null() {
                continue;
            }
            let v = v.to_string();
            let yes = match known.get(&v) {
                Some(y) => *y,
                None => {
                    let y = pick.has(&v);
                    known.insert(v, y);
                    y
                }
            };
            if yes {
                out.insert(r);
            }
        }
        (!out.is_empty()).then_some(out)
    })
}

fn work(app: &mut RustGisApp, card: &Card, selected_only: bool, pick: Option<&Pick>) -> Answer {
    let mut a = Answer::default();
    if matches!(card.kind, Kind::Text | Kind::Plot) {
        return a;
    }
    if !card.sheet.trim().is_empty() {
        return match sheet_table(app, card.sheet.trim()) {
            Some(t) => table_answer(card, &t, pick),
            None => sheet_answer(app, card, selected_only, pick),
        };
    }
    if card.kind == Kind::Map && !card.layer.is_empty() && !(card.field.is_empty() && card.group.is_empty()) {
        return layer_fills(app, card, selected_only, pick);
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
    if let Some(p) = pick {
        match rows_of(ds, p) {
            Some(of) => rows.retain(|r| of.contains(r)),
            None => {
                a.error = Some(String::new());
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
                        let rest = g.split_off(if card.kind == Kind::Pie { top - 1 } else { top });
                        let sum = rest.iter().map(|x| x.1).sum::<f64>();
                        let rs = rest.into_iter().flat_map(|x| x.2).collect();
                        let other = if matches!(card.stat, Stat::Count | Stat::Sum) { sum } else { f64::NAN };
                        // In a pie, the rest make it whole; as a bar they would hide the others.
                        if other.is_finite() && card.kind == Kind::Pie {
                            g.push((tl!("Other").to_string(), other, rs));
                        }
                    }
                }
                in_turn(card, &mut g);
                a.groups = g;
                a.named = true;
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
        Kind::Text | Kind::Plot => {}
    }
    a
}

/// Names and numbers from the Spreadsheet: a PivotTable's rows (the rows its source layer's
/// features are in, to select them), or a range's first and last columns.
fn sheet_answer(app: &mut RustGisApp, card: &Card, selected_only: bool, pick: Option<&Pick>) -> Answer {
    let mut a = Answer { named: true, ..Answer::default() };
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
        let keep = match pick {
            None => keep,
            Some(pick) => {
                let from = crate::pivot::sheet_index(&app.ui.sheet.book, &p.source).map(|i| app.ui.sheet.book.rows(i)).unwrap_or_default();
                let of: std::collections::HashSet<u32> = from
                    .iter()
                    .enumerate()
                    .skip(1)
                    .filter(|(r, row)| keep.as_ref().is_none_or(|k| k.contains(&(*r as u32))) && row.iter().any(|c| pick.has(c)))
                    .map(|(r, _)| r as u32)
                    .collect();
                if of.is_empty() {
                    a.error = Some(String::new());
                    return a;
                }
                Some(of)
            }
        };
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
                    .filter(|r| pick.is_none_or(|p| r.first().is_some_and(|n| p.has(n))))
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
    if groups.is_empty() && pick.is_some() {
        a.error = Some(String::new());
        return a;
    }
    match card.kind {
        Kind::Number => a.number = total,
        Kind::Map => {
            let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
            let items = groups.into_iter().map(|g| (Some(g.1), g.2)).collect();
            fill_places(&mut a, &names, &[], items, Stat::Sum);
        }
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
                let pie = card.kind == Kind::Pie;
                let rest = groups.split_off(if pie { top - 1 } else { top });
                if pie {
                    let sum = rest.iter().map(|x| x.1).sum::<f64>();
                    let rs = rest.into_iter().flat_map(|x| x.2).collect();
                    groups.push((tl!("Other").to_string(), sum, rs));
                }
            }
            in_turn(card, &mut groups);
            a.groups = groups;
        }
    }
    if a.groups.is_empty() && a.number.is_none() {
        a.error = Some(tl!("No numbers to show.").to_string());
    }
    a
}

/// The rows of the sheet `name`, a sheet of data rather than a PivotTable, read once for all the
/// cards; none where it is a range or a PivotTable's.
fn sheet_table(app: &mut RustGisApp, name: &str) -> Option<std::rc::Rc<Rows>> {
    let book = &app.ui.sheet.book;
    let sheet = crate::pivot::sheet_index(book, name).and_then(|i| book.sheets.get(i)).filter(|s| s.pivot.is_none())?;
    let at = (sheet.name.clone(), book.generation);
    if let Some((k, t)) = &app.ui.dash.table
        && *k == at
    {
        return Some(t.clone());
    }
    let mut t = crate::tablemap::rows(app, &crate::tablemap::From::Sheet(at.0.clone()));
    // A row of totals would count everything twice.
    t.rows.retain(|r| !r.iter().take(3).any(|c| is_total(c)));
    let t = std::rc::Rc::new(t);
    app.ui.dash.table = Some((at, t.clone()));
    Some(t)
}

pub(crate) fn is_total(c: &str) -> bool {
    matches!(
        c.trim().trim_end_matches([':', '៖']).trim().to_lowercase().as_str(),
        "total" | "grand total" | "sum" | "សរុប" | "សរុបរួម" | "ជាសរុប"
    )
}

fn column_of(t: &Rows, head: &str) -> Option<usize> {
    if head.is_empty() { None } else { t.heads.iter().position(|h| h == head) }
}

/// A card of a sheet's columns, summed up as a layer's fields are.
fn table_answer(card: &Card, t: &Rows, pick: Option<&Pick>) -> Answer {
    let mut a = Answer::default();
    let (field, group) = (column_of(t, &card.field), column_of(t, &card.group));
    let cell = |r: usize, c: usize| t.rows.get(r).and_then(|r| r.get(c)).map_or("", |c| c.trim());
    let mut rows: Vec<usize> = (0..t.rows.len()).collect();
    if let Some(p) = pick {
        let only = p.within.as_ref().map(|w| column_of(t, w));
        rows.retain(|r| {
            t.rows.get(*r).is_some_and(|r| match only {
                Some(c) => c.and_then(|c| r.get(c)).is_some_and(|c| p.has(c)),
                None => r.iter().any(|c| p.has(c)),
            })
        });
        if rows.is_empty() {
            a.error = Some(String::new());
            return a;
        }
    }
    a.rows = rows.len();
    let count = card.stat == Stat::Count || field.is_none() && card.stat == Stat::Sum;
    let num = |r: usize| field.and_then(|f| fromtable::number(cell(r, f)));
    let of = |rows: &[usize]| -> Option<f64> {
        if count {
            return Some(rows.len() as f64);
        }
        if card.stat == Stat::Distinct {
            let all: std::collections::BTreeSet<&str> =
                rows.iter().map(|r| cell(*r, field.unwrap_or(0))).filter(|c| !c.is_empty()).collect();
            return Some(all.len() as f64);
        }
        let mut v: Vec<f64> = rows.iter().filter_map(|r| num(*r)).collect();
        if v.is_empty() { None } else { card.stat.of(&mut v, 0) }
    };
    if card.kind == Kind::Number {
        a.number = of(&rows);
        if a.number.is_none() {
            a.error = Some(tl!("No numbers to show.").to_string());
        }
        return a;
    }
    let Some(group) = group else {
        a.error = Some(tl!("Pick a By column.").to_string());
        return a;
    };
    a.named = true;
    if card.kind == Kind::Map {
        let names: Vec<String> = rows.iter().map(|r| cell(*r, group).to_string()).collect();
        // The province of each, where a column says it.
        let within = (0..t.heads.len()).filter(|c| *c != group && Some(*c) != field).find(|c| {
            let some: Vec<String> = (0..t.rows.len()).map(|r| cell(r, *c).to_string()).filter(|t| !t.is_empty()).take(300).collect();
            fromtable::number(some.first().map_or("", |s| s)).is_none() && placemap::places(&some, &[]).is_some_and(|p| p.0 == 0)
        });
        let within: Vec<String> = within.map(|c| rows.iter().map(|r| cell(*r, c).to_string()).collect()).unwrap_or_default();
        let items = rows.iter().map(|r| (if count { Some(1.0) } else { num(*r) }, vec![*r])).collect();
        fill_places(&mut a, &names, &within, items, if count { Stat::Sum } else { card.stat });
        return a;
    }
    let mut by: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    // A place written in two ways is one.
    let known: Vec<String> =
        rows.iter().map(|r| cell(*r, group)).collect::<std::collections::BTreeSet<_>>().into_iter().map(str::to_string).collect();
    let numeric = known.iter().all(|k| fromtable::number(k).is_some());
    let places: HashMap<&str, &str> = match placemap::places(&known, &[]).filter(|_| !numeric) {
        Some((n, at)) => {
            let level = placemap::level(n);
            known.iter().zip(at).filter_map(|(k, i)| Some((k.as_str(), level?.places.get(i?)?.name()))).collect()
        }
        None => HashMap::new(),
    };
    for r in &rows {
        let k = cell(*r, group);
        let k = places.get(k).copied().unwrap_or(k);
        by.entry(k)
            .or_insert_with(|| {
                order.push(k);
                Vec::new()
            })
            .push(*r);
    }
    let mut g: Vec<(String, f64, Vec<usize>)> = order
        .into_iter()
        .filter_map(|k| {
            let v = of(by.get(k)?)?;
            Some((if k.is_empty() { tl!("(empty)").to_string() } else { k.to_string() }, v, Vec::new()))
        })
        .collect();
    if g.is_empty() {
        a.error = Some(tl!("No numbers to show.").to_string());
        return a;
    }
    if card.kind == Kind::Line {
        // In the names' order: years as numbers, days as they are written, else as the rows are.
        if g.iter().all(|x| x.0.parse::<f64>().is_ok()) {
            g.sort_by(|a, b| a.0.parse::<f64>().unwrap_or(0.0).total_cmp(&b.0.parse::<f64>().unwrap_or(0.0)));
        } else if g.iter().all(|x| x.0.len() >= 7 && x.0.starts_with(|c: char| c.is_ascii_digit()) && x.0.contains('-')) {
            g.sort_by(|a, b| a.0.cmp(&b.0));
        }
    } else {
        g.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let top = card.top.clamp(2, 100);
        if g.len() > top {
            let rest = g.split_off(if card.kind == Kind::Pie { top - 1 } else { top });
            if card.kind == Kind::Pie && (count || card.stat == Stat::Sum) {
                g.push((tl!("Other").to_string(), rest.iter().map(|x| x.1).sum(), Vec::new()));
            }
        }
    }
    in_turn(card, &mut g);
    a.groups = g;
    a
}

/// Bars of years, months or other numbers stand as those follow, not by size.
fn in_turn(card: &Card, g: &mut [(String, f64, Vec<usize>)]) {
    use rustgis_engine::render::plots::Order;
    if card.kind == Kind::Bar && g.iter().all(|x| Order::place(&x.0).is_some()) {
        g.sort_by(|a, b| Order::place(&a.0).unwrap_or(0.0).total_cmp(&Order::place(&b.0).unwrap_or(0.0)));
    }
}

/// Fills Cambodia's places that `names` are, each with its values summed up by `stat`; the others
/// of the same level have none.
fn fill_places(a: &mut Answer, names: &[String], within: &[String], items: Vec<(Option<f64>, Vec<usize>)>, stat: Stat) {
    let Some((n, at)) = placemap::places(names, within) else {
        a.error = Some(tl!("These aren't names of Cambodia's provinces, districts or communes.").to_string());
        return;
    };
    let Some(level) = placemap::level(n) else { return };
    let mut by: HashMap<usize, (Vec<f64>, Vec<usize>)> = HashMap::new();
    let mut lost: Vec<&String> = Vec::new();
    for ((name, at), (v, rows)) in names.iter().zip(&at).zip(items) {
        match at {
            Some(i) => {
                let e = by.entry(*i).or_default();
                e.0.extend(v);
                e.1.extend(rows);
            }
            None if !name.trim().is_empty() && !lost.contains(&name) => lost.push(name),
            None => {}
        }
    }
    a.lost = (lost.len(), lost.iter().take(5).map(|n| n.as_str()).collect::<Vec<_>>().join(", "));
    // Where only some provinces have values, their districts and communes are the map.
    let shown: std::collections::HashSet<&str> = by.keys().filter_map(|i| Some(level.places.get(*i)?.province.as_str())).collect();
    for (i, p) in level.places.iter().enumerate() {
        let found = by.remove(&i);
        if n > 0 && found.is_none() && !shown.contains(p.province.as_str()) {
            continue;
        }
        let (mut v, rows) = found.unwrap_or_default();
        let value = if v.is_empty() { None } else { stat.of(&mut v, 0) };
        a.fills.push(Fill { name: p.name().to_string(), code: p.code.clone(), value, shape: p.shape(), keys: p.keys().to_vec(), rows });
    }
    extent_of(a);
}

fn extent_of(a: &mut Answer) {
    let mut e = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for b in a.fills.iter().map(|f| f.shape.bbox).filter(|b| b[0].is_finite()) {
        e = [e[0].min(b[0]), e[1].min(b[1]), e[2].max(b[2]), e[3].max(b[3])];
    }
    a.extent = e[0].is_finite().then_some(e);
}

/// A layer's features by the places a field names, or its own polygons by a field's number.
fn layer_fills(app: &mut RustGisApp, card: &Card, selected_only: bool, pick: Option<&Pick>) -> Answer {
    let mut a = Answer { select_on: card.layer.clone(), named: true, ..Answer::default() };
    let Some(l) = layer_named(app, &card.layer) else {
        a.error = Some(crate::i18n::fmt("{name} is no longer in the map.", &[("name", &card.layer)]));
        return a;
    };
    let ds = &l.dataset;
    let at = |n: &str| ds.fields.iter().position(|f| f.name == n);
    let (fi, gi) = (at(&card.field), at(&card.group));
    let mut rows: Vec<usize> =
        if selected_only && !l.selection.is_empty() { l.selection.clone() } else { (0..ds.features.len()).collect() };
    if let Ok(e) = rustgis_engine::data::query::parse_fields(card.filter.trim(), ds)
        && !card.filter.trim().is_empty()
    {
        rows.retain(|r| rustgis_engine::data::query::eval(&e, ds, *r));
    }
    if let Some(p) = pick {
        match rows_of(ds, p) {
            Some(of) => rows.retain(|r| of.contains(r)),
            None => {
                a.error = Some(String::new());
                return a;
            }
        }
    }
    a.rows = rows.len();
    let num = |r: usize| fi.and_then(|fi| ds.features.value(r, fi).as_f64());
    if let Some(gi) = gi {
        let names: Vec<String> =
            rows.iter().map(|r| ds.features.value(*r, gi)).map(|v| if v.is_null() { String::new() } else { v.to_string() }).collect();
        let count = card.stat == Stat::Count || fi.is_none();
        let items = rows.iter().map(|r| (if count { Some(1.0) } else { num(*r) }, vec![*r])).collect();
        fill_places(&mut a, &names, &[], items, if count { Stat::Sum } else { card.stat });
        return a;
    }
    let key = (l.name.clone(), l.geometry_rev, ds.features.len());
    let shapes = match &app.ui.dash.shapes {
        Some((k, s)) if *k == key => s.clone(),
        _ => {
            let made: LayerShapes = (0..ds.features.len().min(MAP_MAX))
                .map(|r| match ds.features.geometry(r)? {
                    rustgis_engine::data::Geometry::Polygon(ps) => {
                        let polygons = ps.iter().map(|p| p.iter().map(|r| r.iter().map(|c| (c.x, c.y)).collect()).collect::<Vec<_>>());
                        Some(std::sync::Arc::new(Shape::of(polygons.collect::<Vec<_>>())))
                    }
                    _ => None,
                })
                .collect();
            std::rc::Rc::new(made)
        }
    };
    let names = naming_field(ds).and_then(|n| at(&n));
    for r in rows {
        let Some(shape) = shapes.get(r).cloned().flatten() else { continue };
        let name =
            names.map_or_else(|| crate::i18n::fmt("Row {n}", &[("n", &(r + 1).to_string())]), |n| ds.features.value(r, n).to_string());
        a.fills.push(Fill { keys: vec![placemap::key(&name)], name, code: String::new(), value: num(r), shape, rows: vec![r] });
    }
    app.ui.dash.shapes = Some((key, shapes));
    if a.fills.is_empty() {
        a.error = Some(tl!("Pick a By field that names provinces, districts or communes.").to_string());
    }
    extent_of(&mut a);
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
        "{card:?}|{selected_only}|{:?}|{}|{}|{}|{}|{}",
        app.ui.dash.pick,
        crate::i18n::current().code(),
        app.ui.sheet.book.generation,
        layer.map_or(0, |l| l.dataset.features.len()),
        layer.map_or(0, |l| l.selection.len()),
        layer.and_then(|l| l.selection.first()).copied().unwrap_or(usize::MAX)
    );
    let columns = !card.sheet.is_empty() && !(card.field.is_empty() && card.group.is_empty());
    if let Some((k, at, a)) = app.ui.dash.cache.get(&i)
        && *k == key
        // A sheet's columns change only with the workbook; the communes may still be on their way.
        && (now - at < 1.0 || columns && !(a.fills.is_empty() && a.groups.is_empty()))
    {
        return a.clone();
    }
    let a = picked_answer(app, card, selected_only);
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

/// Whether `name` is lit, where something is picked: none where nothing of the card's is.
fn lit(app: &RustGisApp, a: &Answer, name: &str) -> Option<bool> {
    let p = app.ui.dash.pick.as_ref().filter(|p| a.named && a.groups.iter().any(|g| p.has(&g.0)))?;
    Some(p.has(name))
}

/// A bar, slice, row or place clicked: its features are selected, and it is picked for every card;
/// clicked again, let go.
fn clicked(app: &mut RustGisApp, a: &Answer, name: &str, rows: &[usize]) {
    select(app, &a.select_on, rows);
    if a.named && !name.is_empty() && name != tl!("Other") && name != tl!("(empty)") {
        let d = &mut app.ui.dash;
        d.pick = if d.pick.as_ref().is_some_and(|p| p.has(name)) { None } else { Some(Pick::of(name)) };
    }
}

/// The Dashboard, filling `ui`.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let now = ui.input(|i| i.time);
    tick(app, ui.ctx(), now);
    egui::Frame::NONE.fill(t.canvas).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        band(app, ui);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| header(app, ui, &t));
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

/// The title on its band of colour.
fn band(app: &mut RustGisApp, ui: &mut Ui) {
    let (from, to) = theme(app).band;
    let (from, to) = (hex(from), hex(to));
    let d = &app.ui.dash;
    let title = if d.title.trim().is_empty() { tl!("Dashboard").to_string() } else { d.title.clone() };
    let about = d.about.trim().to_string();
    let wide = ui.available_width();
    let size = if wide < 520.0 { 17.0 } else { 21.0 };
    let words = ui.painter().layout(title, crate::theme::semibold(size), Color32::WHITE, (wide - 36.0).max(60.0));
    let under = (!about.is_empty())
        .then(|| ui.painter().layout(about, FontId::proportional(12.5), Color32::from_white_alpha(205), (wide - 36.0).max(60.0)));
    let high = 22.0 + words.size().y + under.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    let (r, _) = ui.allocate_exact_size(vec2(wide, high), Sense::hover());
    let mut m = egui::Mesh::default();
    for (q, c) in [(r.left_top(), from), (r.right_top(), to), (r.right_bottom(), to), (r.left_bottom(), from)] {
        m.colored_vertex(q, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.add(egui::Shape::mesh(m));
    // Rings at the far end, as heights are drawn.
    for k in 1..=5 {
        let c = pos2(r.max.x - 60.0, r.max.y + 6.0);
        p.circle_stroke(c, 22.0 * k as f32, Stroke::new(1.0, Color32::from_white_alpha(34 - 5 * k)));
    }
    let y = r.min.y + 11.0;
    let below = y + words.size().y + 3.0;
    p.galley(pos2(r.min.x + 18.0, y), words, Color32::WHITE);
    if let Some(g) = under {
        p.galley(pos2(r.min.x + 18.0, below), g, Color32::WHITE);
    }
}

fn header(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        let d = &mut app.ui.dash;
        if d.editing {
            ui.add(egui::TextEdit::singleline(&mut d.title).hint_text(tl!("Dashboard title")).desired_width(200.0));
            ui.add(egui::TextEdit::singleline(&mut d.about).hint_text(tl!("What it is about")).desired_width(240.0));
            for (i, th) in THEMES.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(24.0, 16.0), Sense::click());
                ui.painter().rect_filled(r, 4.0, hex(th.band.1));
                ui.painter().circle_filled(r.right_center() - vec2(7.0, 0.0), 3.5, hex(th.colors[1]));
                if d.theme == i {
                    ui.painter().rect_stroke(r.expand(1.5), 5.0, Stroke::new(1.5, t.text), egui::StrokeKind::Outside);
                }
                if resp.on_hover_text(tl!(th.name)).clicked() {
                    d.theme = i;
                }
            }
            ui.add_space(4.0);
        }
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
        ui.menu_button(tl!("Auto ▾"), |ui| {
            let active = app.session.active_layer.and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
            if let Some(n) = active
                && ui.button(crate::i18n::fmt("Layer: {name}", &[("name", &n)])).clicked()
            {
                auto(app);
                ui.close();
            }
            let sheets: Vec<String> =
                app.ui.sheet.book.sheets.iter().filter(|s| s.pivot.is_none() && !s.cells.is_empty()).map(|s| s.name.clone()).collect();
            for n in sheets {
                if ui.button(crate::i18n::fmt("Sheet: {name}", &[("name", &n)])).clicked() {
                    auto_sheet(app, &n);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(tl!("Cards made for a layer or a sheet: totals, a map, charts and top rows"));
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
            app.ui.dash.pick = None;
        }
        if !app.ui.dash.cards.is_empty() {
            let mut add = None;
            ui.menu_button(tl!("To Slide ▾"), |ui| {
                for o in offers(app) {
                    if ui.button(&o.name).clicked() {
                        add = Some(o);
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(tl!("A page of the presentation that follows this data"));
            if let Some(o) = add {
                let title = match o.cards.as_slice() {
                    [one] => one.heading(),
                    _ => app.ui.dash.title.clone(),
                };
                match to_slide(app, &o, &title, None) {
                    Ok(()) => crate::doctabs::open(app, crate::doctabs::Doc::Presentation),
                    Err(e) => app.session.notify(e, true),
                }
            }
        }
        if years(app).is_some() {
            let now = ui.input(|i| i.time);
            let going = app.ui.dash.play.as_ref().is_some_and(|p| p.since.is_some());
            let label = if going { format!("⏸ {}", tl!("Pause")) } else { format!("▶ {}", tl!("Years")) };
            if ui.button(label).on_hover_text(tl!("Every card year by year")).clicked() {
                play(app, now);
            }
            if let Some(p) = &mut app.ui.dash.play {
                let shown = p.values.get(p.at).cloned().unwrap_or_default();
                ui.label(egui::RichText::new(shown).size(20.0).strong().color(t.accent));
                let last = p.values.len().saturating_sub(1);
                let r = ui.add(egui::Slider::new(&mut p.at, 0..=last).show_value(false));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Year")));
                if r.changed() {
                    p.since = None;
                    follow_play(app);
                }
                if ui.button("✕").on_hover_text(tl!("Show all again")).clicked() {
                    app.ui.dash.play = None;
                    app.ui.dash.pick = None;
                }
            }
        } else if app.ui.dash.play.is_some() {
            app.ui.dash.play = None;
        }
        if let Some(p) = &app.ui.dash.pick
            && app.ui.dash.play.is_none()
            && ui
                .button(egui::RichText::new(format!("{}  ✕", p.shown)).strong().color(t.accent))
                .on_hover_text(tl!("Show all again"))
                .clicked()
        {
            app.ui.dash.pick = None;
        }
    });
}

/// The cards in a grid of four columns, each as wide as its span, rows as tall as their tallest.
fn cards(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, now: f64) {
    if app.ui.dash.cards.is_empty() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(tl!("No cards yet.")).size(15.0).color(t.text_dim));
            ui.label(egui::RichText::new(tl!("Add Card, or Auto for a layer or a sheet.")).color(t.text_dim));
        });
        return;
    }
    let gap = 10.0;
    let width = ui.available_width();
    let col = ((width - gap * 3.0) / 4.0).max(120.0);
    let unit = 176.0;
    // Numbers alone in a row need less.
    let low = 104.0;
    let start = ui.cursor().min;
    let (mut x, mut y, mut row_h) = (0usize, start.y, 0.0f32);
    let n = app.ui.dash.cards.len();
    let mut rects = Vec::with_capacity(n);
    for c in &app.ui.dash.cards {
        let span = usize::from(c.span.clamp(1, 4));
        let h = match (c.tall, c.kind) {
            (true, _) => unit * 2.0 + gap,
            (false, Kind::Number) => low,
            // As its words need.
            (false, Kind::Text) => {
                let wide = (col * f32::from(c.span.clamp(1, 4)) + gap * f32::from(c.span.clamp(1, 4) - 1) - 30.0).max(40.0);
                let words = ui.painter().layout(c.text.clone(), FontId::proportional(13.5), t.text, wide).size().y;
                (words + if c.title.trim().is_empty() { 26.0 } else { 48.0 }).clamp(44.0, unit * 2.0)
            }
            _ => unit,
        };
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
    // Cards of a row are as tall as its tallest.
    let rects: Vec<Rect> = rects
        .iter()
        .map(|r: &Rect| {
            let high = rects.iter().filter(|o| (o.min.y - r.min.y).abs() < 1.0).map(|o| o.height()).fold(0.0, f32::max);
            Rect::from_min_size(r.min, vec2(r.width(), high))
        })
        .collect();
    let total = Rect::from_min_max(start, pos2(start.x + width, y + row_h + gap));
    ui.allocate_rect(total, Sense::hover());
    let mut action: Option<(usize, i32)> = None;
    for (i, r) in rects.into_iter().enumerate() {
        let card = app.ui.dash.cards[i].clone();
        let mut a = cached(app, i, &card, now);
        a.scale = app.ui.dash.play.as_ref().and_then(|p| p.scales.get(i).copied().flatten());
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
    // A sheet of paper lying on the page.
    let shade = egui::Shadow { offset: [0, 2], blur: 9, spread: 0, color: Color32::from_black_alpha(if t.dark { 90 } else { 26 }) };
    ui.painter().add(shade.as_shape(r, 10.0));
    let p = ui.painter_at(r);
    p.rect(r, 10.0, t.pane, Stroke::new(1.0, t.border.gamma_multiply(0.6)), egui::StrokeKind::Inside);
    let heading = card.heading();
    let accent = color_at(app, 0);
    if card.kind == Kind::Number {
        // Its own colour down its side.
        let c = color_at(app, i);
        let side = Rect::from_min_max(r.min, pos2(r.min.x + 5.0, r.max.y));
        p.rect_filled(side, egui::CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, c);
    }
    let left = if card.kind == Kind::Number { 18.0 } else { 14.0 };
    if !heading.is_empty() {
        let size = if card.kind == Kind::Number { 12.0 } else { 13.5 };
        let ink = if card.kind == Kind::Number { t.text_dim } else { t.text };
        let x = if card.kind == Kind::Number {
            left
        } else {
            let mark = Rect::from_min_size(r.min + vec2(left, 12.0), vec2(3.5, 13.0));
            p.rect_filled(mark, 1.5, accent);
            left + 10.0
        };
        let mut job = egui::text::LayoutJob::simple_singleline(heading.clone(), crate::theme::semibold(size), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - x - 12.0).max(20.0));
        let g = ui.fonts_mut(|f| f.layout_job(job));
        p.galley(r.min + vec2(x, 10.0), g, ink);
    }
    let body = Rect::from_min_max(r.min + vec2(left, if heading.is_empty() { 12.0 } else { 34.0 }), r.max - vec2(14.0, 12.0));
    if let Some(e) = &a.error
        && a.groups.is_empty()
        && a.number.is_none()
        && a.shapes.is_empty()
        && a.fills.is_empty()
    {
        p.text(body.center(), Align2::CENTER_CENTER, e, FontId::proportional(12.5), t.text_dim);
    } else {
        match card.kind {
            Kind::Number => number(&p, t, card, a, body, color_at(app, i)),
            Kind::Bar => bars(app, ui, &p, t, card, a, body),
            Kind::Pie => pie(app, ui, &p, t, card, a, body),
            Kind::Line => line(app, ui, &p, t, a, body),
            Kind::Table if matrix(app, &p, t, card, body) => {}
            Kind::Table => table(app, ui, &p, t, card, a, body),
            Kind::Map if !a.fills.is_empty() => filled(app, ui, &p, t, a, body),
            Kind::Map => map(&p, a, body, color_at(app, 0)),
            Kind::Plot => plot(app, ui, &p, t, i, card, body),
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

/// A Gallery chart, drawn again as its data changes.
fn plot(app: &mut RustGisApp, ui: &Ui, p: &egui::Painter, t: &Tokens, i: usize, card: &Card, body: Rect) {
    let from = if card.sheet.is_empty() {
        crate::tablemap::From::Layer(card.layer.clone())
    } else {
        crate::tablemap::From::Sheet(card.sheet.clone())
    };
    let layer = layer_named(app, &card.layer).map_or((0, 0), |l| (l.dataset.features.len(), l.geometry_rev));
    let size = (body.width().round().max(120.0), body.height().round().max(90.0));
    let state = if card.sheet.is_empty() { app.session.revision } else { app.ui.sheet.book.generation };
    let key = format!("{}|{from:?}|{state}|{layer:?}|{size:?}|{}", card.text, t.dark);
    if app.ui.dash.drawn.get(&i).is_none_or(|d| d.0 != key) {
        let mut spec: serde_json::Value = serde_json::from_str(&card.text).unwrap_or_default();
        spec["dark"] = json!(t.dark);
        // The card has the title.
        spec["title"] = json!("");
        let img = crate::plotsend::picture(app, &from, &spec, size, ui.ctx().pixels_per_point());
        let tex = img.map(|i| ui.ctx().load_texture("dash_plot", i, egui::TextureOptions::LINEAR));
        app.ui.dash.drawn.insert(i, (key, tex));
    }
    let shown = matches!(app.ui.dash.drawn.get(&i), Some((_, Ok(_))));
    match app.ui.dash.drawn.get(&i).map(|d| &d.1) {
        Some(Ok(tex)) => {
            p.image(tex.id(), body, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        Some(Err(e)) => {
            p.text(body.center(), Align2::CENTER_CENTER, e, FontId::proportional(12.5), t.text_dim);
        }
        None => {}
    }
    // A 3D chart turns with a drag.
    let mut spec: serde_json::Value = serde_json::from_str(&card.text).unwrap_or_default();
    let solid = spec["kind"].as_str().and_then(rustgis_engine::render::plots::PlotKind::parse).is_some_and(|k| k.is_3d());
    if shown && solid {
        let resp = ui.interact(body, egui::Id::unique(("dash_turn", i)), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
        if crate::plotsend::rotate(&resp, &mut spec)
            && let Some(c) = app.ui.dash.cards.get_mut(i)
        {
            c.text = spec.to_string();
            ui.ctx().request_repaint();
        }
    }
}

fn number(p: &egui::Painter, t: &Tokens, card: &Card, a: &Answer, body: Rect, color: Color32) {
    let text = a.number.map_or_else(|| "–".to_string(), |n| format!("{}{}", nice(n), card.unit));
    // How much of the whole, as a ring at the right.
    let ring = a.number.zip(card.whole.filter(|w| *w > 0.0)).map(|(n, w)| (n / w).clamp(0.0, 1.0) as f32);
    let rad = (body.height() * 0.44).min(30.0);
    let room = if ring.is_some() { body.width() - 2.0 * rad - 12.0 } else { body.width() };
    let note = if card.note.trim().is_empty() && !card.layer.is_empty() {
        crate::i18n::fmt("of {n} features", &[("n", &nice(a.rows as f64))])
    } else {
        card.note.clone()
    };
    let tall = body.height() - if note.is_empty() { 0.0 } else { 17.0 };
    let size = (tall * 0.86).clamp(18.0, 46.0);
    // Smaller where the card is too narrow for it.
    let wide = p.layout_no_wrap(text.clone(), crate::theme::semibold(size), t.text).size().x;
    let size = if wide > room { (size * room / wide * 0.98).max(11.0) } else { size };
    p.text(pos2(body.min.x, body.min.y + tall / 2.0), Align2::LEFT_CENTER, text, crate::theme::semibold(size), t.text);
    if !note.is_empty() {
        let mut job = egui::text::LayoutJob::simple_singleline(note, FontId::proportional(11.5), t.text_dim);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(20.0));
        let g = p.fonts_mut(|f| f.layout_job(job));
        p.galley(pos2(body.min.x, body.max.y - g.size().y + 2.0), g, t.text_dim);
    }
    if let Some(share) = ring {
        let c = pos2(body.max.x - rad - 2.0, body.min.y + body.height() / 2.0 - 6.0);
        let arc = |to: f32| -> Vec<Pos2> {
            let n = ((to * 60.0).ceil() as usize).max(2);
            (0..=n)
                .map(|k| to * k as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2)
                .map(|a| c + vec2(a.cos(), a.sin()) * rad)
                .collect()
        };
        p.circle_stroke(c, rad, Stroke::new(6.0, color.gamma_multiply(0.18)));
        p.add(egui::Shape::line(arc(share), Stroke::new(6.0, color)));
        p.text(c, Align2::CENTER_CENTER, format!("{:.0}%", share * 100.0), crate::theme::semibold(11.5), t.text);
    }
}

/// Bars, longest first: a click selects their features.
fn bars(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, t: &Tokens, card: &Card, a: &Answer, body: Rect) {
    let n = a.groups.len().max(1);
    let max = a.scale.map_or_else(|| a.groups.iter().map(|g| g.1).fold(0.0f64, f64::max), |s| s.1).max(f64::MIN_POSITIVE);
    // As wide as the longest name, within reason.
    let longest = a.groups.iter().map(|g| p.layout_no_wrap(g.0.clone(), FontId::proportional(11.5), t.text).size().x).fold(0.0, f32::max);
    let label_w = (longest + 10.0).min(body.width() * 0.42);
    let row = (body.height() / n as f32).min(54.0);
    let (colors, named) = group_colors(app, a);
    let main = color_at(app, 0);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    for (k, (name, v, rows)) in a.groups.iter().enumerate() {
        // It slides to its new place and length when the values change.
        let me = |what: &str| egui::Id::unique(("dash_move", what, &card.layer, &card.sheet, &card.field, &card.group, name));
        let ctx = ui.ctx();
        let y = body.min.y + ctx.animate_value_with_time(me("row"), k as f32, 0.6) * row;
        if y + row > body.max.y + 1.0 {
            continue;
        }
        let share = ctx.animate_value_with_time(me("long"), (v / max).max(0.0) as f32, 0.6);
        let lr = Rect::from_min_size(pos2(body.min.x, y), vec2(label_w - 6.0, row));
        p.with_clip_rect(lr).text(pos2(lr.max.x, lr.center().y), Align2::RIGHT_CENTER, name, FontId::proportional(11.5), t.text_dim);
        let w = share * (body.width() - label_w - 60.0);
        let thick = (row * 0.7).min(28.0);
        let br = Rect::from_min_size(pos2(body.min.x + label_w, y + (row - thick) / 2.0), vec2(w.max(1.0), thick));
        let hot = pointer.is_some_and(|pp| Rect::from_min_max(pos2(body.min.x, y), pos2(body.max.x, y + row)).contains(pp));
        let own = if named { colors.get(k).copied().unwrap_or(main) } else { main };
        let color = if lit(app, a, name) == Some(false) { own.gamma_multiply(0.3) } else { own };
        // The room it could fill, behind it.
        let track = Rect::from_min_size(br.min, vec2(body.width() - label_w - 60.0, br.height()));
        p.rect_filled(track, 3.0, t.text_dim.gamma_multiply(0.09));
        p.rect_filled(br, 3.0, if hot { color.gamma_multiply(1.25) } else { color });
        p.text(pos2(br.max.x + 6.0, br.center().y), Align2::LEFT_CENTER, nice(*v), crate::theme::semibold(11.5), t.text);
        let rect = Rect::from_min_max(pos2(body.min.x, y), pos2(body.max.x, y + row));
        let resp = ui.interact(
            rect,
            egui::Id::unique(("dash_bar", card.layer.as_str(), card.group.as_str(), k, body.min.x as i32, body.min.y as i32)),
            Sense::click(),
        );
        if resp.on_hover_text(crate::i18n::fmt("{name}: {n} (click to select)", &[("name", name), ("n", &nice(*v))])).clicked() {
            clicked(app, a, name, rows);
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
    let hover_angle = pointer.filter(|pp| pp.distance(c) <= rad && pp.distance(c) >= rad * 0.6).map(|pp| {
        let a = (pp.y - c.y).atan2(pp.x - c.x) + std::f32::consts::FRAC_PI_2;
        if a < 0.0 { a + std::f32::consts::TAU } else { a }
    });
    let mut start = 0.0f32;
    let legend_x = c.x + rad + 22.0;
    let line_h = ((body.height() - 4.0) / a.groups.len().max(1) as f32).clamp(15.0, 26.0);
    let legend_y = body.center().y - line_h * a.groups.len() as f32 / 2.0;
    let (colors, _) = group_colors(app, a);
    let hole = rad * 0.6;
    for (k, (name, v, rows)) in a.groups.iter().enumerate() {
        let sweep = (v.max(0.0) / total) as f32 * std::f32::consts::TAU;
        let color = colors.get(k).copied().unwrap_or(Color32::GRAY);
        let color = if lit(app, a, name) == Some(false) { color.gamma_multiply(0.3) } else { color };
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
            clicked(app, a, name, rows);
        }
        // Slices stand apart by the card's own colour.
        let a0 = start - std::f32::consts::FRAC_PI_2;
        let ray = vec2(a0.cos(), a0.sin());
        p.line_segment([c + ray * hole, c + ray * (rad + 1.0)], Stroke::new(1.6, t.pane));
        let ly = legend_y + k as f32 * line_h;
        if ly >= body.min.y - 1.0 && ly + line_h <= body.max.y + 1.0 {
            p.rect_filled(Rect::from_center_size(pos2(legend_x + 5.0, ly + line_h / 2.0), vec2(10.0, 10.0)), 3.0, color);
            let pct = v / total * 100.0;
            let said = p.text(
                pos2(body.max.x, ly + line_h / 2.0),
                Align2::RIGHT_CENTER,
                format!("{pct:.0}%"),
                crate::theme::semibold(12.0),
                t.text,
            );
            let said =
                p.text(pos2(said.min.x - 12.0, ly + line_h / 2.0), Align2::RIGHT_CENTER, nice(*v), FontId::proportional(11.5), t.text_dim);
            let text = name.clone();
            p.with_clip_rect(Rect::from_min_max(pos2(legend_x, ly), pos2(said.min.x - 6.0, ly + line_h))).text(
                pos2(legend_x + 17.0, ly + line_h / 2.0),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(11.5),
                t.text,
            );
        }
        start += sweep;
    }
    // The hole, and the whole in it.
    p.circle_filled(c, hole, t.pane);
    p.text(c - vec2(0.0, 7.0), Align2::CENTER_CENTER, nice(total), crate::theme::semibold((hole * 0.42).clamp(10.0, 20.0)), t.text);
    p.text(c + vec2(0.0, 10.0), Align2::CENTER_CENTER, tl!("in all"), FontId::proportional(10.5), t.text_dim);
    let hint = egui::Id::unique(("dash_pie", card.layer.as_str(), body.min.x as i32, body.min.y as i32));
    let resp = ui.interact(Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0)), hint, Sense::click());
    resp.on_hover_text(tl!("Click a slice to select its features"));
}

/// Points joined in the group's order, with the axis's lowest and highest values.
fn line(app: &RustGisApp, ui: &Ui, p: &egui::Painter, t: &Tokens, a: &Answer, body: Rect) {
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
    let main = color_at(app, 0);
    for q in 1..=3 {
        let y = plot.max.y - plot.height() * q as f32 / 3.0;
        p.line_segment([pos2(plot.min.x, y), pos2(plot.max.x, y)], Stroke::new(0.7, t.border.gamma_multiply(0.6)));
    }
    // The ground under it, fading down.
    let mut under = egui::Mesh::default();
    for q in &pts {
        under.colored_vertex(*q, main.gamma_multiply(0.34));
        under.colored_vertex(pos2(q.x, plot.max.y), main.gamma_multiply(0.03));
    }
    for k in 0..pts.len().saturating_sub(1) as u32 {
        under.add_triangle(2 * k, 2 * k + 1, 2 * k + 2);
        under.add_triangle(2 * k + 1, 2 * k + 3, 2 * k + 2);
    }
    p.add(egui::Shape::mesh(under));
    p.add(egui::Shape::line(pts.clone(), Stroke::new(2.4, main)));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let step = (n / 6).max(1);
    for (k, (pt, g)) in pts.iter().zip(&a.groups).enumerate() {
        let on = lit(app, a, &g.0) == Some(true);
        p.circle_filled(*pt, if on { 6.5 } else { 4.0 }, if on { color_at(app, 1) } else { main });
        p.circle_filled(*pt, if on { 2.5 } else { 1.8 }, t.pane);
        if k % step == 0 || k + 1 == n {
            p.text(pos2(pt.x, plot.max.y + 3.0), Align2::CENTER_TOP, &g.0, FontId::proportional(10.5), t.text_dim);
        }
        if pointer.is_some_and(|pp| pp.distance(*pt) < 8.0) {
            p.text(*pt - vec2(0.0, 8.0), Align2::CENTER_BOTTOM, format!("{}: {}", g.0, nice(g.1)), FontId::proportional(11.5), t.text);
        }
    }
}

/// A PivotTable or a range of several columns as it is, its numbers shaded by their size; whether
/// the card is of one.
fn matrix(app: &mut RustGisApp, p: &egui::Painter, t: &Tokens, card: &Card, body: Rect) -> bool {
    if card.sheet.is_empty() || !card.field.is_empty() || !card.group.is_empty() {
        return false;
    }
    let book = &mut app.ui.sheet.book;
    let whole = book.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(card.sheet.trim()));
    let rows = match whole {
        Some(i) => book.rows(i),
        None => book.range_rows(&card.sheet).unwrap_or_default(),
    };
    let number = |c: &String| rustgis_engine::cmd::fromtable::number(c.trim());
    // From its headings: the row before the first with two numbers, or that row where they are years.
    let numbers = |r: &Vec<String>| r.iter().skip(1).filter_map(number).collect::<Vec<f64>>();
    let Some(mut first) = rows.iter().position(|r| numbers(r).len() >= 2) else { return false };
    if rows.get(first).is_some_and(|r| numbers(r).iter().all(|v| (1900.0..2101.0).contains(v) && v.fract() == 0.0)) {
        first += 1;
    }
    let head = first.checked_sub(1).and_then(|i| rows.get(i)).cloned().unwrap_or_default();
    let n = rows.iter().skip(first).map(|r| r.iter().rposition(|c| !c.trim().is_empty()).map_or(0, |i| i + 1)).max().unwrap_or(0);
    if !(3..=16).contains(&n) {
        return false;
    }
    let data: Vec<&Vec<String>> = rows.iter().skip(first).filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let row_h = (body.height() / (data.len() + 1) as f32).clamp(17.0, 26.0);
    let label = (body.width() * 0.2).clamp(70.0, 190.0);
    let col = (body.width() - label) / (n - 1) as f32;
    let total = |r: &Vec<String>| r.first().is_some_and(|c| is_total(c));
    // (Totals aren't shaded: they would pale all else.)
    let last_total = head.get(n - 1).is_some_and(|h| is_total(h));
    let most = data
        .iter()
        .filter(|r| !total(r))
        .flat_map(|r| r.iter().take(n - usize::from(last_total)).skip(1))
        .filter_map(number)
        .fold(0.0f64, |a, b| a.max(b.abs()));
    let main = color_at(app, 0);
    let write = |x0: f32, wide: f32, y: f32, words: &str, bold: bool, right: bool, ink: Color32| {
        let font = if bold { crate::theme::semibold(11.5) } else { FontId::proportional(11.5) };
        let mut job = egui::text::LayoutJob::simple_singleline(words.to_string(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((wide - 8.0).max(8.0));
        let g = p.fonts_mut(|f| f.layout_job(job));
        let x = if right { x0 + wide - 5.0 - g.size().x } else { x0 + 4.0 };
        p.galley(pos2(x, y - g.size().y / 2.0), g, ink);
    };
    let mut y = body.min.y;
    for c in 0..n {
        let (x, wide) = if c == 0 { (body.min.x, label) } else { (body.min.x + label + col * (c - 1) as f32, col) };
        write(x, wide, y + row_h / 2.0, head.get(c).map_or("", String::as_str), true, c > 0, t.text_dim);
    }
    y += row_h;
    p.line_segment([pos2(body.min.x, y), pos2(body.max.x, y)], Stroke::new(1.0, t.border));
    for r in data {
        if y + row_h > body.max.y + 1.0 {
            break;
        }
        let sum = total(r);
        for c in 0..n {
            let words = r.get(c).map_or("", String::as_str);
            let (x, wide) = if c == 0 { (body.min.x, label) } else { (body.min.x + label + col * (c - 1) as f32, col) };
            let v = number(&words.to_string()).filter(|_| c > 0);
            let shaded = v.filter(|_| !sum && most > 0.0 && !(last_total && c + 1 == n));
            let mut ink = t.text;
            if let Some(v) = shaded {
                let k = (v.abs() / most) as f32;
                let cell = Rect::from_min_size(pos2(x + 1.0, y + 1.0), vec2(wide - 2.0, row_h - 2.0));
                p.rect_filled(cell, 2.0, between(t.pane, main, 0.06 + 0.84 * k));
                if k > 0.6 {
                    ink = Color32::WHITE;
                }
            }
            let said = v.map_or_else(|| words.to_string(), nice);
            write(x, wide, y + row_h / 2.0, &said, sum || c == 0 || (last_total && c + 1 == n), c > 0, ink);
        }
        y += row_h;
    }
    true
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
        if resp.hovered() || lit(app, a, name) == Some(true) {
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
            clicked(app, a, name, rows);
        }
    }
}

/// A colour part of the way from `a` to `b`.
fn between(a: Color32, b: Color32, f: f32) -> Color32 {
    let f = f.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The areas filled by their values, with the scale: pointing at one says its value, a click picks
/// it for every card.
fn filled(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, t: &Tokens, a: &Answer, body: Rect) {
    let Some(e) = a.extent else { return };
    let map = Rect::from_min_max(body.min, body.max - vec2(0.0, 20.0));
    // Degrees across are shorter than up, by the latitude; a layer's own coordinates may be metres.
    let mid = (e[1] + e[3]) / 2.0;
    let across = if e[1].abs() <= 90.0 && e[3].abs() <= 90.0 { mid.to_radians().cos() } else { 1.0 };
    let (w, h) = (((e[2] - e[0]) * across).max(1e-9), (e[3] - e[1]).max(1e-9));
    let s = (f64::from(map.width()) / w).min(f64::from(map.height()) / h);
    let (x0, y0) = (f64::from(map.center().x) - w * s / 2.0, f64::from(map.center().y) + h * s / 2.0);
    let to = |c: &[f64; 2]| pos2((x0 + (c[0] - e[0]) * across * s) as f32, (y0 - (c[1] - e[1]) * s) as f32);
    let values = a.fills.iter().filter_map(|f| f.value);
    let (lo, hi) = a.scale.unwrap_or_else(|| values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v))));
    let (pale, deep) = (between(t.pane, color_at(app, 0), 0.2), hex(theme(app).band.0));
    let main = color_at(app, 0);
    let red = Color32::from_rgb(190, 60, 50);
    let color = |v: f64| {
        if lo < 0.0 && hi > 0.0 {
            // Either side of nought.
            let most = hi.max(-lo);
            return between(t.pane, if v < 0.0 { red } else { deep }, 0.12 + 0.88 * (v.abs() / most) as f32);
        }
        // By way of the dashboard's own colour.
        let k = if hi > lo { ((v - lo) / (hi - lo)) as f32 } else { 0.6 };
        if k < 0.6 { between(pale, main, k / 0.6) } else { between(main, deep, (k - 0.6) / 0.4) }
    };
    let none = between(t.pane, t.text_dim, 0.14);
    let resp = ui.interact(map, egui::Id::unique(("dash_fill", body.min.x as i32, body.min.y as i32)), Sense::click());
    let over = resp.hover_pos().and_then(|q| {
        let (x, y) = (e[0] + (f64::from(q.x) - x0) / s / across, e[1] + (y0 - f64::from(q.y)) / s);
        a.fills.iter().position(|f| f.shape.has(x, y))
    });
    let pick = app.ui.dash.pick.clone();
    let is = |f: &Fill| pick.as_ref().is_some_and(|p| f.keys.iter().any(|k| p.keys.contains(k)));
    let any = a.fills.iter().any(is);
    let clip = p.with_clip_rect(map.expand(2.0));
    let mut mesh = egui::Mesh::default();
    let water = a.fills.iter().any(|f| !f.code.is_empty()).then(placemap::lake).unwrap_or_default();
    for s in water.iter().filter(|s| s.bbox[0] > e[0] && s.bbox[1] > e[1] && s.bbox[2] < e[2] && s.bbox[3] < e[3]) {
        let start = mesh.vertices.len() as u32;
        s.pts.iter().for_each(|q| mesh.colored_vertex(to(q), placemap::WATER));
        s.tris.iter().for_each(|v| mesh.add_triangle(start + v[0], start + v[1], start + v[2]));
    }
    for f in &a.fills {
        let c = f.value.map_or(none, &color);
        let c = if any && !is(f) { between(t.pane, c, 0.3) } else { c };
        let start = mesh.vertices.len() as u32;
        for q in &f.shape.pts {
            mesh.colored_vertex(to(q), c);
        }
        for v in &f.shape.tris {
            mesh.add_triangle(start + v[0], start + v[1], start + v[2]);
        }
    }
    clip.add(egui::Shape::mesh(mesh));
    // The boundaries, without the points closer than the screen shows.
    let outline = |f: &Fill, stroke: Stroke| {
        for r in &f.shape.rings {
            let mut pts: Vec<Pos2> = Vec::new();
            for q in r.iter().map(to) {
                if pts.last().is_none_or(|l| l.distance_sq(q) > 0.5) {
                    pts.push(q);
                }
            }
            if pts.len() > 2 {
                clip.add(egui::Shape::closed_line(pts, stroke));
            }
        }
    };
    for f in &a.fills {
        outline(f, Stroke::new(0.7, t.pane));
    }
    for f in a.fills.iter().filter(|f| is(f)) {
        outline(f, Stroke::new(2.0, Color32::from_rgb(255, 170, 0)));
    }
    if let Some(f) = over.and_then(|i| a.fills.get(i)) {
        outline(f, Stroke::new(1.6, t.text));
    }
    // The scale.
    let y = body.max.y - 7.0;
    let small = FontId::proportional(10.5);
    let mut x = body.min.x;
    if lo.is_finite() {
        let r = p.text(pos2(x, y), Align2::LEFT_CENTER, nice(lo), small.clone(), t.text_dim);
        x = r.max.x + 5.0;
        for i in 0..24 {
            let v = lo + (hi - lo) * f64::from(i) / 23.0;
            p.rect_filled(Rect::from_min_size(pos2(x + i as f32 * 4.0, y - 4.0), vec2(4.2, 8.0)), 0.0, color(v));
        }
        x = p.text(pos2(x + 101.0, y), Align2::LEFT_CENTER, nice(hi), small.clone(), t.text_dim).max.x + 12.0;
    }
    if a.lost.0 > 0 {
        let text = crate::i18n::fmt("{n} not found: {names}", &[("n", &a.lost.0.to_string()), ("names", &a.lost.1)]);
        p.with_clip_rect(Rect::from_min_max(pos2(x, y - 9.0), body.max)).text(pos2(x, y), Align2::LEFT_CENTER, text, small, t.amber);
    }
    let Some(f) = over.and_then(|i| a.fills.get(i)) else { return };
    let value = f.value.map_or_else(|| tl!("no data").to_string(), nice);
    let hit = resp.clicked();
    resp.on_hover_text_at_pointer(format!("{}: {value}", f.name));
    if hit && f.value.is_some() {
        clicked(app, a, &f.name, &f.rows);
    } else if hit {
        app.ui.dash.pick = None;
    }
}

/// The layer's shapes, the selected ones highlighted.
fn map(p: &egui::Painter, a: &Answer, body: Rect, main: Color32) {
    let Some(e) = a.extent else { return };
    let (w, h) = ((e[2] - e[0]).max(1e-9), (e[3] - e[1]).max(1e-9));
    let s = (body.width() as f64 / w).min(body.height() as f64 / h);
    let off = vec2(((body.width() as f64 - w * s) / 2.0) as f32, ((body.height() as f64 - h * s) / 2.0) as f32);
    let to = |c: &[f64; 2]| pos2(body.min.x + off.x + ((c[0] - e[0]) * s) as f32, body.max.y - off.y - ((c[1] - e[1]) * s) as f32);
    let any_selected = a.shapes.iter().any(|x| x.2);
    let base = if any_selected { main.gamma_multiply(0.35) } else { main };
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
    let sheets: Vec<String> =
        app.ui.sheet.book.sheets.iter().filter(|s| s.pivot.is_none() && !s.cells.is_empty()).map(|s| s.name.clone()).collect();
    let Some(mut card) = app.ui.dash.cards.get(i).cloned() else { return };
    let heads: Option<Vec<String>> =
        if card.sheet.trim().is_empty() { None } else { sheet_table(app, card.sheet.trim()).map(|t| t.heads.clone()) };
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
        if card.kind == Kind::Number {
            ui.label(tl!("Unit"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut card.unit).hint_text("%, km²").desired_width(56.0));
                let mut on = card.whole.is_some();
                if ui.checkbox(&mut on, tl!("out of")).on_hover_text(tl!("A ring shows how much of it there is")).changed() {
                    card.whole = on.then_some(100.0);
                }
                if let Some(w) = &mut card.whole {
                    ui.add(egui::DragValue::new(w).range(0.0..=f64::MAX));
                }
            });
            ui.end_row();
            ui.label(tl!("Note"));
            ui.add(egui::TextEdit::singleline(&mut card.note).hint_text(tl!("said under the number")).desired_width(150.0));
            ui.end_row();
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
            if ui
                .selectable_label(from_sheet, tl!("Spreadsheet"))
                .on_hover_text(tl!("A sheet's columns, a PivotTable, or a range of names and numbers"))
                .clicked()
                && !from_sheet
            {
                card.layer.clear();
                card.sheet = pivots.first().or(sheets.first()).cloned().unwrap_or_else(|| "Sheet1!A1:B10".to_string());
                (card.field, card.group) = (String::new(), String::new());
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
                    for p in pivots.iter().chain(&sheets) {
                        if ui.button(p.as_str()).clicked() {
                            card.sheet = p.clone();
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text(tl!("Sheets and PivotTables"));
            });
            ui.end_row();
            if let Some(heads) = &heads {
                ui.label(tl!("Summary"));
                egui::ComboBox::from_id_salt("dash_stat").selected_text(tl!(card.stat.label())).show_ui(ui, |ui| {
                    for s in Stat::ALL {
                        ui.selectable_value(&mut card.stat, s, tl!(s.label()));
                    }
                });
                ui.end_row();
                let column = |ui: &mut Ui, id: &str, label: &str, now: &mut String| {
                    ui.label(label);
                    egui::ComboBox::from_id_salt(id).selected_text(now.as_str()).width(150.0).show_ui(ui, |ui| {
                        for h in heads {
                            ui.selectable_value(now, h.clone(), h.as_str());
                        }
                    });
                    ui.end_row();
                };
                if card.stat != Stat::Count {
                    column(ui, "dash_field", tl!("Column"), &mut card.field);
                }
                if card.kind != Kind::Number {
                    column(ui, "dash_group", tl!("By"), &mut card.group);
                }
            }
            if !matches!(card.kind, Kind::Number | Kind::Map) {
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
            let none = if card.kind == Kind::Map { tl!("(its own shapes)") } else { tl!("(classes of the field)") }.to_string();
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
            if card.kind != Kind::Map {
                ui.label(tl!("Show at most"));
                ui.add(egui::DragValue::new(&mut card.top).range(2..=50));
                ui.end_row();
            }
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
    let name = app.session.active_layer.and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
    let Some(name) = name else {
        return app.session.notify(tl!("Select a layer in the Layers pane first.").to_string(), true);
    };
    let cards = layer_cards(app, &name);
    let d = &mut app.ui.dash;
    if d.title.trim().is_empty() {
        d.title = name;
    }
    d.cards.extend(cards);
    d.cache.clear();
}

/// The cards made for a layer.
fn layer_cards(app: &RustGisApp, name: &str) -> Vec<Card> {
    let Some(l) = layer_named(app, name) else { return Vec::new() };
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
    cards
}

/// What the columns of a sheet are, for the cards made for it.
struct Told {
    place: Option<String>,
    /// Those with numbers worth summing up, and how.
    numbers: Vec<(String, Stat)>,
    kinds: Vec<String>,
    time: Option<String>,
}

fn told(t: &Rows, percent: &dyn Fn(&str) -> bool) -> Told {
    let mut out = Told { place: None, numbers: Vec::new(), kinds: Vec::new(), time: None };
    let mut best = 0;
    for (i, h) in t.heads.iter().enumerate() {
        let low = h.to_lowercase();
        let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
        let has = |all: &[&str]| all.iter().any(|w| words.contains(w) || !w.is_ascii() && low.contains(w));
        let all: Vec<String> =
            t.rows.iter().filter_map(|r| r.get(i)).map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).take(3_000).collect();
        if all.is_empty() {
            continue;
        }
        let different: std::collections::BTreeSet<&String> = all.iter().collect();
        let numeric = all.iter().filter(|c| fromtable::number(c).is_some()).count() * 10 >= all.len() * 8;
        let code = has(&["code", "pcode", "លេខកូដ"]);
        if (!numeric || code)
            && let Some((n, at)) = placemap::places(&all, &[])
        {
            let found = at.iter().flatten().count() * 4 + n;
            if found > best {
                best = found;
                out.place = Some(h.clone());
            }
            continue;
        }
        let year = numeric && all.iter().all(|c| fromtable::number(c).is_some_and(|n| n.fract() == 0.0 && (1950.0..2100.0).contains(&n)));
        let day = all.iter().all(|c| c.len() >= 8 && c.get(4..5) == Some("-") && c.starts_with(|c: char| c.is_ascii_digit()));
        if (year || day || has(&["year", "month", "date", "ឆ្នាំ", "ខែ", "កាលបរិច្ឆេទ"])) && different.len() > 1
        {
            out.time = out.time.or(Some(h.clone()));
        } else if numeric {
            let not = [
                "id",
                "no",
                "nr",
                "code",
                "x",
                "y",
                "lat",
                "lon",
                "long",
                "latitude",
                "longitude",
                "easting",
                "northing",
                "phone",
                "tel",
                "ល",
                "លេខ",
            ];
            let level = percent(h)
                || h.contains('%')
                || has(&[
                    "rate",
                    "percent",
                    "pct",
                    "average",
                    "avg",
                    "mean",
                    "index",
                    "ratio",
                    "yield",
                    "price",
                    "density",
                    "អត្រា",
                    "ភាគរយ",
                    "មធ្យម",
                    "តម្លៃ",
                ]);
            if !has(&not) {
                out.numbers.push((h.clone(), if level { Stat::Mean } else { Stat::Sum }));
            }
        } else if (2..=12).contains(&different.len()) && different.len() * 2 <= all.len().max(4) {
            out.kinds.push(h.clone());
        }
    }
    out
}

/// Cards for a sheet of the Spreadsheet: its totals, a map where it names places, and charts by
/// its columns, all of which follow a click on any of them.
pub(crate) fn auto_sheet(app: &mut RustGisApp, name: &str) {
    let cards = sheet_cards(app, name);
    if cards.is_empty() {
        return app.session.notify(tl!("This sheet is empty.").to_string(), true);
    }
    let d = &mut app.ui.dash;
    if d.title.trim().is_empty() {
        d.title = name.to_string();
    }
    d.cards.extend(cards);
    d.cache.clear();
    d.pick = None;
    crate::doctabs::open(app, crate::doctabs::Doc::Dashboard);
}

/// The cards made for a sheet, none for an empty one.
fn sheet_cards(app: &mut RustGisApp, name: &str) -> Vec<Card> {
    let Some(t) = sheet_table(app, name).filter(|t| !t.rows.is_empty()) else { return Vec::new() };
    let percents: std::collections::HashSet<u32> = {
        let book = &app.ui.sheet.book;
        let sh = crate::pivot::sheet_index(book, name).and_then(|i| book.sheets.get(i));
        sh.map(|s| s.fmt.iter().filter(|(_, f)| f.percent).map(|(p, _)| p.0).collect()).unwrap_or_default()
    };
    let is_percent = |h: &str| t.heads.iter().position(|x| x == h).is_some_and(|i| percents.contains(&(i as u32)));
    let w = told(&t, &is_percent);
    let new = |kind: Kind, field: &str, group: &str, stat: Stat| Card {
        sheet: name.to_string(),
        field: field.to_string(),
        group: group.to_string(),
        stat,
        ..Card::new(kind, "")
    };
    let (field, stat) = w.numbers.first().cloned().unwrap_or((String::new(), Stat::Count));
    let mut cards: Vec<Card> = w.numbers.iter().take(3).map(|(f, s)| new(Kind::Number, f, "", *s)).collect();
    cards.push(Card { title: tl!("Rows").to_string(), ..new(Kind::Number, "", "", Stat::Count) });
    let names = w.place.clone().or(w.kinds.first().cloned()).or_else(|| {
        // Else the first column of words.
        t.heads
            .iter()
            .enumerate()
            .find(|(i, _)| t.rows.iter().filter_map(|r| r.get(*i)).any(|c| !c.trim().is_empty() && fromtable::number(c).is_none()))
            .map(|(_, h)| h.clone())
    });
    if let Some(p) = &w.place {
        cards.push(new(Kind::Map, &field, p, stat));
    }
    if let Some(n) = &names {
        cards.push(Card { tall: w.place.is_some(), ..new(Kind::Bar, &field, n, stat) });
    }
    if let Some(d) = &w.time {
        cards.push(new(Kind::Line, &field, d, stat));
    }
    for k in w.kinds.iter().filter(|k| Some(*k) != names.as_ref()).take(2) {
        cards.push(new(if stat == Stat::Mean { Kind::Bar } else { Kind::Pie }, &field, k, stat));
    }
    if let (Some((f, s)), Some(n)) = (w.numbers.get(1), &names) {
        cards.push(new(Kind::Table, f, n, *s));
    }
    cards
}

/// A Map card of a sheet's places, coloured by the column `field` (else its first number); whether
/// the sheet names any.
pub(crate) fn map_sheet(app: &mut RustGisApp, name: &str, field: &str) -> bool {
    let Some(t) = sheet_table(app, name) else { return false };
    let w = told(&t, &|_| false);
    let Some(place) = w.place else { return false };
    let first = w.numbers.iter().find(|n| n.0 == field).or(w.numbers.first()).cloned();
    let (field, stat) = first.unwrap_or((String::new(), Stat::Count));
    app.ui.dash.cards.push(Card { sheet: name.to_string(), field, group: place, stat, ..Card::new(Kind::Map, "") });
    app.ui.dash.cache.clear();
    crate::doctabs::open(app, crate::doctabs::Doc::Dashboard);
    true
}

/// The column of years (or months, or days) of what the cards read, with its values in order; none
/// with fewer than two of them, or too many to play.
fn years_of(app: &mut RustGisApp, cards: &[Card]) -> Option<Years> {
    let fits = |all: std::collections::BTreeSet<String>| (2..=120).contains(&all.len()).then(|| all.into_iter().collect::<Vec<_>>());
    for c in cards.iter().filter(|c| !matches!(c.kind, Kind::Text | Kind::Plot)) {
        if !c.sheet.is_empty() {
            let Some(t) = sheet_table(app, c.sheet.trim()) else { continue };
            let Some(col) = told(&t, &|_| false).time else { continue };
            let i = column_of(&t, &col)?;
            let all = t.rows.iter().filter_map(|r| r.get(i)).map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
            if let Some(all) = fits(all) {
                return Some((col, all));
            }
        } else if let Some(l) = layer_named(app, &c.layer) {
            let ds = &l.dataset;
            for (i, f) in ds.fields.iter().enumerate() {
                let low = f.name.to_lowercase();
                if !(low.contains("year") || low.contains("ឆ្នាំ") || low == "date" || low == "month") {
                    continue;
                }
                let all = ds.features.column(i).filter(|v| !v.is_null()).map(|v| v.to_string()).collect();
                if let Some(all) = fits(all) {
                    return Some((f.name.clone(), all));
                }
            }
        }
    }
    None
}

/// The Dashboard's years, found again when what its cards read changes.
fn years(app: &mut RustGisApp) -> Option<Years> {
    let cards = app.ui.dash.cards.clone();
    let sources: Vec<(&str, &str, usize)> = cards
        .iter()
        .map(|c| (c.sheet.as_str(), c.layer.as_str(), layer_named(app, &c.layer).map_or(0, |l| l.dataset.features.len())))
        .collect();
    let key = format!("{sources:?}{}", app.ui.sheet.book.generation);
    if app.ui.dash.years.as_ref().is_none_or(|y| y.0 != key) {
        let found = years_of(app, &cards);
        app.ui.dash.years = Some((key, found));
    }
    app.ui.dash.years.as_ref().and_then(|y| y.1.clone())
}

/// Whether a slide can show it: not a map of a layer's shapes, which a map page shows.
fn slidable(c: &Card) -> bool {
    match c.kind {
        Kind::Text | Kind::Plot => false,
        Kind::Map => !(c.sheet.is_empty() && c.field.is_empty() && c.group.is_empty()),
        _ => true,
    }
}

/// A card as a slide's chart, showing only what is of `pick`.
fn chart(app: &mut RustGisApp, card: &Card, pick: Option<Pick>) -> Option<Chart> {
    if !slidable(card) {
        return None;
    }
    let was = std::mem::replace(&mut app.ui.dash.pick, pick);
    let a = picked_answer(app, card, false);
    let pick = std::mem::replace(&mut app.ui.dash.pick, was);
    let mut c = Chart { title: card.heading(), number: a.number, span: card.span, tall: card.tall, ..Chart::default() };
    c.items = a.groups.iter().map(|g| (g.0.clone(), g.1)).collect();
    c.kind = match card.kind {
        Kind::Number => "number",
        Kind::Bar => "bar",
        Kind::Pie => "pie",
        Kind::Line => "line",
        Kind::Table => "table",
        Kind::Map if a.fills.iter().all(|f| !f.code.is_empty()) => {
            c.items = a.fills.iter().filter_map(|f| Some((f.code.clone(), f.value?))).collect();
            "map"
        }
        Kind::Map => {
            // A layer's own polygons: its greatest, as bars.
            c.items = a.fills.iter().filter_map(|f| Some((f.name.clone(), f.value?))).collect();
            c.items.sort_by(|a, b| b.1.total_cmp(&a.1));
            c.items.truncate(15);
            "bar"
        }
        Kind::Text | Kind::Plot => return None,
    }
    .to_string();
    if let Some(p) = pick.filter(|_| card.kind == Kind::Line) {
        c.mark = c.items.iter().find(|i| p.has(&i.0)).map(|i| i.0.clone());
    }
    Some(c)
}

/// The least and greatest of each chart over all the years, so a colour or a length says the same
/// in each.
fn one_scale(steps: &mut [Step]) -> Vec<Option<(f64, f64)>> {
    let n = steps.iter().map(|s| s.cards.len()).max().unwrap_or(0);
    let scales: Vec<Option<(f64, f64)>> = (0..n)
        .map(|k| {
            let all = || steps.iter().filter_map(|s| s.cards.get(k));
            let kind = all().next().map_or("", |c| c.kind.as_str());
            if !matches!(kind, "map" | "bar" | "table") {
                return None;
            }
            let from = if kind == "map" { f64::INFINITY } else { 0.0 };
            let s = all().flat_map(|c| &c.items).fold((from, f64::NEG_INFINITY), |a, i| (a.0.min(i.1), a.1.max(i.1)));
            (s.1.is_finite() && s.1 > s.0).then_some(s)
        })
        .collect();
    for s in steps {
        s.cards.iter_mut().zip(&scales).for_each(|(c, k)| c.scale = *k);
    }
    scales
}

/// `cards` as a slide's charts, and year by year where `by` is a column of theirs.
pub(crate) fn slides(app: &mut RustGisApp, cards: &[Card], by: Option<&Years>) -> (Vec<Chart>, Vec<Step>) {
    let all: Vec<Chart> = cards.iter().filter_map(|c| chart(app, c, None)).collect();
    let Some((column, values)) = by else { return (all, Vec::new()) };
    let mut steps: Vec<Step> = values
        .iter()
        .map(|v| Step { label: v.clone(), cards: cards.iter().filter_map(|c| chart(app, c, Some(Pick::year(column, v)))).collect() })
        .collect();
    one_scale(&mut steps);
    (all, steps)
}

/// The cards kept in a slide's link read again: none where they no longer answer.
pub(crate) fn read_again(app: &mut RustGisApp, link: &serde_json::Value) -> Option<(Vec<Chart>, Vec<Step>)> {
    let cards: Vec<Card> = serde_json::from_value(link["cards"].clone()).ok()?;
    let by = if link["years"] == true { years_of(app, &cards) } else { None };
    let (all, steps) = slides(app, &cards, by.as_ref());
    // A sheet or a layer that is gone leaves what they last said.
    all.iter().any(|c| c.number.is_some() || !c.items.is_empty()).then_some((all, steps))
}

/// Something to put on a slide: its name, its cards, and whether year by year.
pub(crate) struct Offer {
    pub name: String,
    pub cards: Vec<Card>,
    pub years: bool,
}

/// What the Dashboard has for a slide: all of it, all of it year by year, and each card; then each
/// sheet, as the cards it would have.
pub(crate) fn offers(app: &mut RustGisApp) -> Vec<Offer> {
    let cards = app.ui.dash.cards.clone();
    let mut out = Vec::new();
    // As many as read well on a slide: four numbers, a map and three charts.
    let readable = |cards: &[Card]| -> Vec<Card> {
        let mut seen = [0; 3];
        let few = cards.iter().filter(|c| slidable(c) && c.kind != Kind::Number).count() <= 3;
        let mut under = |k: usize, most: usize| {
            let n: &mut usize = &mut seen[k];
            *n += 1;
            *n <= most
        };
        let mut keep = |c: &Card| match c.kind {
            Kind::Number => under(0, 4),
            Kind::Map => under(1, 1),
            Kind::Table if !few => false,
            _ => under(2, 3),
        };
        cards.iter().filter(|c| slidable(c) && keep(c)).cloned().collect()
    };
    if !cards.is_empty() {
        let shown = readable(&cards);
        let whole = tl!("Whole Dashboard").to_string();
        if let Some((_, v)) = years(app)
            && let (Some(a), Some(b)) = (v.first(), v.last())
        {
            let name = crate::i18n::fmt("{name}, {from} to {to}", &[("name", &whole), ("from", a), ("to", b)]);
            out.push(Offer { name, cards: shown.clone(), years: true });
        }
        out.push(Offer { name: whole, cards: shown, years: false });
        for c in cards.into_iter().filter(slidable) {
            out.push(Offer { name: format!("{}: {}", tl!(c.kind.label()), c.heading()), cards: vec![Card { span: 4, ..c }], years: false });
        }
        return out;
    }
    let sheets: Vec<String> =
        app.ui.sheet.book.sheets.iter().filter(|s| s.pivot.is_none() && !s.cells.is_empty()).map(|s| s.name.clone()).collect();
    for n in sheets {
        let cards = readable(&sheet_cards(app, &n));
        if cards.is_empty() {
            continue;
        }
        let name = crate::i18n::fmt("Sheet: {name}", &[("name", &n)]);
        if years_of(app, &cards).is_some() {
            out.push(Offer { name: format!("{name}, {}", tl!("year by year")), cards: cards.clone(), years: true });
        }
        out.push(Offer { name, cards, years: false });
    }
    if let Some(n) = app.session.active_layer.and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone()) {
        let cards = readable(&layer_cards(app, &n));
        out.push(Offer { name: crate::i18n::fmt("Layer: {name}", &[("name", &n)]), cards, years: false });
    }
    out
}

/// Adds a slide of `offer` to the presentation (a new one where there is none).
pub(crate) fn to_slide(app: &mut RustGisApp, offer: &Offer, title: &str, at: Option<usize>) -> Result<(), String> {
    if app.session.project.presentations.is_empty() {
        app.run("presentation.new", json!({}))?;
    }
    let by = if offer.years { years_of(app, &offer.cards) } else { None };
    let (cards, steps) = slides(app, &offer.cards, by.as_ref());
    let link = json!({"cards": offer.cards, "years": offer.years});
    let mut p = json!({"title": title, "cards": cards, "steps": steps, "link": link});
    if let Some(at) = at {
        p["at"] = json!(at);
    }
    let added = app.run("presentation.cardsPage", p)?;
    // The pane shows it.
    if let Some(k) = added["page"].as_u64().and_then(|k| usize::try_from(k).ok()) {
        (app.docs.page, app.docs.step) = (k, 0);
    }
    Ok(())
}

/// Plays the years, from where it is or from the first.
fn play(app: &mut RustGisApp, now: f64) {
    if let Some(p) = &mut app.ui.dash.play {
        if p.since.is_some() {
            p.since = None;
            return;
        }
        if p.at + 1 >= p.values.len() {
            p.at = 0;
        }
        p.since = Some(now);
    } else if let Some((column, values)) = years(app) {
        let cards = app.ui.dash.cards.clone();
        let mut scales = vec![None; cards.len()];
        // Each card on its own, so one without an answer doesn't move the others' scales.
        for (i, c) in cards.iter().enumerate() {
            let one = |app: &mut RustGisApp, v: &String| Step {
                label: String::new(),
                cards: chart(app, c, Some(Pick::year(&column, v))).into_iter().collect(),
            };
            let mut steps: Vec<Step> = values.iter().map(|v| one(app, v)).filter(|s| !s.cards.is_empty()).collect();
            if let (Some(to), Some(s)) = (scales.get_mut(i), one_scale(&mut steps).first()) {
                *to = *s;
            }
        }
        app.ui.dash.play = Some(Play { values, column, at: 0, since: Some(now), scales });
    }
    follow_play(app);
}

/// The year played is what the cards show.
fn follow_play(app: &mut RustGisApp) {
    let d = &mut app.ui.dash;
    if let Some(p) = &d.play
        && let Some(v) = p.values.get(p.at)
    {
        d.pick = Some(Pick::year(&p.column, v));
    }
}

/// The next year when this one's time is up; the years end when something else is picked.
fn tick(app: &mut RustGisApp, ctx: &egui::Context, now: f64) {
    let d = &mut app.ui.dash;
    let Some(p) = &mut d.play else { return };
    if d.pick.as_ref().is_none_or(|k| k.within.as_ref() != Some(&p.column)) || p.scales.len() != d.cards.len() {
        d.play = None;
        return;
    }
    let Some(since) = p.since else { return };
    if now - since >= YEAR_S {
        if p.at + 1 < p.values.len() {
            p.at += 1;
            p.since = Some(now);
        } else {
            p.since = None;
        }
        follow_play(app);
    }
    ctx.request_repaint_after(web_time::Duration::from_millis(100));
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
    Some(json!({"title": d.title, "about": d.about, "theme": d.theme, "selectedOnly": d.selected_only, "cards": d.cards}))
}

/// The Dashboard the project now open kept (an empty one if none).
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY);
    let cards = v.and_then(|v| serde_json::from_value::<Vec<Card>>(v["cards"].clone()).ok()).unwrap_or_default();
    let title = v.and_then(|v| v["title"].as_str()).unwrap_or_default().to_string();
    let selected_only = v.and_then(|v| v["selectedOnly"].as_bool()).unwrap_or(false);
    let about = v.and_then(|v| v["about"].as_str()).unwrap_or_default().to_string();
    let theme = v.and_then(|v| v["theme"].as_u64()).and_then(|n| usize::try_from(n).ok()).filter(|n| *n < THEMES.len()).unwrap_or(0);
    app.ui.dash = State { title, about, theme, cards, selected_only, ..State::default() };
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
    fn a_sheet_becomes_a_dashboard_that_follows_a_click() {
        let mut app = RustGisApp::with_sample();
        let csv = "Province,Crop,Year,Area ha,Rate %\nKandal,Rice,2023,100,10\nកណ្តាល,Maize,2024,50,20\nTakeo,Rice,2023,300,30\n\
                   Siem Reap,Rice,2024,200,40\nAtlantis,Rice,2024,1,1\nTotal,,,651,\n";
        crate::sheetview::open_file(&mut app, "farms.csv", csv.as_bytes());
        auto_sheet(&mut app, "farms");
        let cards = app.ui.dash.cards.clone();
        let of = |k: Kind| cards.iter().find(|c| c.kind == k).unwrap().clone();
        assert_eq!((of(Kind::Map).group.as_str(), of(Kind::Map).field.as_str()), ("Province", "Area ha"));
        assert_eq!((cards[1].stat, of(Kind::Line).group.as_str(), of(Kind::Pie).group.as_str()), (Stat::Mean, "Year", "Crop"));
        // Its total isn't counted again; the two spellings are one province.
        let total = |app: &mut RustGisApp| picked_answer(app, &cards[0], false).number;
        assert_eq!(total(&mut app), Some(651.0));
        let m = picked_answer(&mut app, &of(Kind::Map), false);
        assert_eq!((m.fills.len(), m.lost.0), (25, 1));
        assert_eq!(m.fills.iter().find(|f| f.keys.contains(&"08".to_string())).and_then(|f| f.value), Some(150.0));
        // Kandal clicked: the total is its own, the map keeps every province.
        clicked(&mut app, &m, "Kandal", &[]);
        assert_eq!(total(&mut app), Some(150.0));
        assert_eq!(picked_answer(&mut app, &of(Kind::Pie), false).groups.len(), 2);
        assert_eq!(picked_answer(&mut app, &of(Kind::Map), false).fills.iter().filter(|f| f.value.is_some()).count(), 3);
        // Clicked again, let go; a crop does as a place does.
        clicked(&mut app, &m, "Kandal", &[]);
        assert_eq!((total(&mut app), app.ui.dash.pick.is_none()), (Some(651.0), true));
        clicked(&mut app, &m, "Maize", &[]);
        assert_eq!(total(&mut app), Some(50.0));
        let bars = picked_answer(&mut app, &of(Kind::Bar), false).groups;
        assert!(bars.len() == 1 && bars[0].1 == 50.0, "Maize, in Kandal: {bars:?}");
        app.ui.dash.pick = None;
        let bars = picked_answer(&mut app, &of(Kind::Bar), false).groups;
        assert_eq!(
            bars.iter().map(|b| (b.0.as_str(), b.1)).collect::<Vec<_>>(),
            [("Takeo", 300.0), ("Siemreap", 200.0), ("Kandal", 150.0), ("Atlantis", 1.0)]
        );
        // Year by year, on one scale; as slides, read again as the sheet changes.
        assert_eq!(years(&mut app), Some(("Year".to_string(), vec!["2023".to_string(), "2024".to_string()])));
        play(&mut app, 0.0);
        assert_eq!(total(&mut app), Some(400.0));
        let map_at = cards.iter().position(|c| c.kind == Kind::Map).unwrap();
        assert_eq!(app.ui.dash.play.as_ref().unwrap().scales[map_at], Some((50.0, 300.0)));
        let ctx = egui::Context::default();
        tick(&mut app, &ctx, YEAR_S);
        assert_eq!(total(&mut app), Some(251.0));
        app.ui.dash.pick = None;
        tick(&mut app, &ctx, YEAR_S + 0.1);
        assert!(app.ui.dash.play.is_none());
        let all = offers(&mut app);
        assert!(all[0].years && all.len() == cards.len() + 2);
        to_slide(&mut app, &all[0], "Farms", None).unwrap();
        let link = json!({"cards": cards, "years": true});
        let (_, steps) = read_again(&mut app, &link).unwrap();
        assert_eq!((steps.len(), steps[0].cards[0].number, steps[1].label.as_str()), (2, Some(400.0), "2024"));
        assert_eq!(steps[0].cards[map_at].items, vec![("08".to_string(), 100.0), ("21".to_string(), 300.0)]);
        // A range of names and numbers, and it all draws (the tests' fonts have no Khmer).
        app.ui.sheet.book.set(vec![((0, 2), "Kandal".into())]);
        add_sheet_card(&mut app, Kind::Map, "farms!A2:D5".into(), String::new());
        let last = app.ui.dash.cards.last().unwrap().clone();
        assert!(answer(&mut app, &last, false).fills.iter().any(|f| f.value == Some(300.0)));
        for width in [1100.0, 380.0] {
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(width, 900.0)).build_ui_state(
                move |ui, app: &mut RustGisApp| {
                    if !fonts {
                        crate::theme::install_fonts(ui.ctx(), &[], None);
                        fonts = true;
                        return;
                    }
                    show(app, ui);
                },
                app,
            );
            h.run_steps(3);
            app = std::mem::replace(h.state_mut(), RustGisApp::with_sample());
        }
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
