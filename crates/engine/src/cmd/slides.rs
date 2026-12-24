//! Presentation pages that change or are linked to something else: a change over time (a map's
//! yearly layers one after another, or its time slider's steps), charts as the Dashboard draws
//! them, and map layouts. Each step is a page layout as every page is, so it is drawn, printed
//! and exported as they are.

use std::collections::BTreeMap;

use rustgis_map::Rgba;
use rustgis_map::layout::{DrawnPath, ElementKind, Layout, LegendFit, PathNode, PathStroke, TextAlign, TextVAlign};
use rustgis_map::presentation::{Chart, Frame, Show};
use serde_json::{Value, json};

use crate::Session;

/// Layers of one name but for the year (or date) in it: `LULC 2015`, `LULC 2020`.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    /// The year or date, and the layer, in order.
    pub layers: Vec<(String, String)>,
}

/// The year, or year and month or day, in a layer's name, and the name without it.
fn dated(name: &str) -> Option<(String, String)> {
    let b = name.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let year = |i: usize| {
        (0..4).all(|k| digit(i + k))
            && (i == 0 || !digit(i - 1))
            && name.get(i..i + 4).and_then(|t| t.parse::<u32>().ok()).is_some_and(|y| (1900..2200).contains(&y))
    };
    let at = (0..b.len()).find(|i| year(*i) && (!digit(i + 4) || (4..8).all(|k| digit(i + k)) && !digit(i + 8)))?;
    let mut end = at + 4;
    let mut label = name.get(at..end)?.to_string();
    let two = |i: usize| if digit(i) && digit(i + 1) && !digit(i + 2) { name.get(i..i + 2) } else { None };
    if digit(end) {
        // 20240315
        label = format!("{label}-{}-{}", name.get(end..end + 2)?, name.get(end + 2..end + 4)?);
        end += 4;
    } else {
        for _ in 0..2 {
            let sep = b.get(end).is_some_and(|c| matches!(c, b'-' | b'_' | b'.'));
            let Some(part) = two(end + 1).filter(|_| sep) else { break };
            label = format!("{label}-{part}");
            end += 3;
        }
    }
    let rest = format!("{}{}", name.get(..at)?, name.get(end..)?);
    let trimmed = rest
        .replace("()", " ")
        .split(|c: char| c.is_whitespace() || "_-.".contains(c))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some((label, trimmed))
}

/// The series among `names`, the longest first.
pub fn series(names: &[String]) -> Vec<Series> {
    let mut by: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for n in names {
        if let Some((label, rest)) = dated(n) {
            by.entry(rest).or_default().push((label, n.clone()));
        }
    }
    let mut out: Vec<Series> = by
        .into_iter()
        .filter(|(_, l)| l.len() > 1)
        .map(|(name, mut layers)| {
            layers.sort();
            Series { name, layers }
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.layers.len()));
    out
}

/// The names of `map`'s layers, features', rasters' and tiles'.
pub fn layer_names(map: &rustgis_map::Map) -> Vec<String> {
    map.layers.iter().map(|l| l.name.clone()).chain(map.tiles.iter().map(|t| t.name.clone())).collect()
}

/// What a page of a change over time shows: the layers given, else the longest series among the
/// map's; its time slider's steps where it has no series.
pub(super) fn frames(
    map: &rustgis_map::Map,
    given: Option<&Vec<Value>>,
    name: Option<&str>,
) -> Result<(Vec<String>, Vec<Frame>, String), String> {
    let all = layer_names(map);
    if let Some(list) = given {
        let mut layers = Vec::new();
        for v in list {
            let n = v.as_str().ok_or("layers is a list of layers' names")?;
            layers.push(all.iter().find(|a| a.eq_ignore_ascii_case(n)).cloned().ok_or_else(|| format!("no layer '{n}'"))?);
        }
        if layers.len() < 2 {
            return Err("a change needs two layers or more".into());
        }
        let labels = said(&layers);
        let frames = layers.iter().zip(labels).map(|(l, label)| Frame { label, show: vec![l.clone()], date: None }).collect();
        return Ok((layers, frames, String::new()));
    }
    let found = series(&all);
    let one = match name {
        Some(n) if n != "time" => Some(found.into_iter().find(|s| s.name == n).ok_or_else(|| format!("no series '{n}'"))?),
        Some(_) => None,
        None => found.into_iter().next(),
    };
    if let Some(s) = one {
        let layers = s.layers.iter().map(|l| l.1.clone()).collect();
        let frames = s.layers.into_iter().map(|(label, l)| Frame { label, show: vec![l], date: None }).collect();
        return Ok((layers, frames, s.name));
    }
    let Some(t) = &map.time else {
        return Err(
            "no layers of this map differ by a year in their names (LULC 2015, LULC 2020), and it has no time slider: give layers".into()
        );
    };
    let frames = t
        .steps()
        .into_iter()
        .take(rustgis_map::presentation::MAX_FRAMES)
        .map(|d| Frame { label: t.label(d), show: Vec::new(), date: Some(d) })
        .collect();
    Ok((Vec::new(), frames, String::new()))
}

/// Runs `f` with the map of a page showing only what its step does, then puts it back.
pub(super) fn with_step<T>(s: &mut Session, map: &str, show: Option<&Show>, step: usize, f: impl FnOnce(&mut Session) -> T) -> T {
    let Some(Show::Frames { layers, frames, .. }) = show else { return f(s) };
    let Some(frame) = frames.get(step.min(frames.len().saturating_sub(1))) else { return f(s) };
    let active = s.project.active_map;
    let at = s.project.maps.iter().position(|m| m.name.eq_ignore_ascii_case(map)).unwrap_or(active);
    let has = |list: &[String], n: &str| list.iter().any(|l| l.eq_ignore_ascii_case(n));
    let Some(m) = s.project.maps.get_mut(at) else { return f(s) };
    let was: Vec<bool> = m.layers.iter().map(|l| l.visible).collect();
    let tiles: Vec<bool> = m.tiles.iter().map(|t| t.visible).collect();
    let time = m.time.as_ref().map(|t| t.current);
    for l in m.layers.iter_mut().filter(|l| has(layers, &l.name)) {
        l.visible = has(&frame.show, &l.name);
    }
    for t in m.tiles.iter_mut().filter(|t| has(layers, &t.name)) {
        t.visible = has(&frame.show, &t.name);
    }
    if let (Some(d), Some(t)) = (frame.date, m.time.as_mut()) {
        t.go_to(d);
        m.apply_time();
    }
    let out = f(s);
    if let Some(m) = s.project.maps.get_mut(at) {
        m.layers.iter_mut().zip(was).for_each(|(l, v)| l.visible = v);
        m.tiles.iter_mut().zip(tiles).for_each(|(t, v)| t.visible = v);
        if let (Some(d), Some(_), Some(t)) = (time, frame.date, m.time.as_mut()) {
            t.go_to(d);
            m.apply_time();
        }
    }
    out
}

const INK: Rgba = Rgba::rgb(0x1F, 0x29, 0x37);
const DIM: Rgba = Rgba::rgb(0x6B, 0x72, 0x80);
const COLORS: [Rgba; 8] = [
    Rgba::rgb(76, 120, 168),
    Rgba::rgb(245, 133, 24),
    Rgba::rgb(84, 162, 75),
    Rgba::rgb(228, 87, 86),
    Rgba::rgb(114, 183, 178),
    Rgba::rgb(238, 202, 59),
    Rgba::rgb(178, 121, 162),
    Rgba::rgb(255, 157, 166),
];

/// What a chart is drawn on: a page layout, an SVG for a slideshow, the screen.
pub trait Canvas {
    fn rect(&mut self, at: [f64; 4], fill: Rgba, grows: bool);
    /// Text in a box, its height in millimetres; -1 left, 0 middle, 1 right.
    fn text(&mut self, at: [f64; 4], size: f64, t: &str, color: Rgba, bold: bool, align: i8);
    fn shape(&mut self, rings: &[Vec<[f64; 2]>], fill: Rgba, stroke: Option<Rgba>);
    fn line(&mut self, pts: &[[f64; 2]], color: Rgba);
    /// Fills the places of `items` in its own way; false to have their outlines given to `shape`.
    fn map(&mut self, _items: &[(String, f64)], _at: [f64; 4], _color: &dyn Fn(f64) -> Rgba) -> bool {
        false
    }
}

struct OnPage<'a>(&'a mut Layout);

const PT: f64 = 72.0 / 25.4;

impl OnPage<'_> {
    fn path(&mut self, rings: &[Vec<[f64; 2]>], closed: bool, fill: Rgba, strokes: Vec<PathStroke>) {
        let all = || rings.iter().flatten();
        let (x0, y0) = all().fold((f64::MAX, f64::MAX), |a, p| (a.0.min(p[0]), a.1.min(p[1])));
        let (x1, y1) = all().fold((f64::MIN, f64::MIN), |a, p| (a.0.max(p[0]), a.1.max(p[1])));
        if x1 < x0 {
            return;
        }
        let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let mut parts = rings.iter().map(|r| r.iter().map(|p| PathNode::corner((p[0] - x0) / w, (p[1] - y0) / h)).collect::<Vec<_>>());
        let Some(nodes) = parts.next() else { return };
        let path = DrawnPath { nodes, closed, fill, strokes, fills: Vec::new(), rings: parts.collect(), effects: Default::default() };
        self.0.add("Chart", (x0, y0, w, h), ElementKind::Path(path));
    }
}

impl Canvas for OnPage<'_> {
    fn rect(&mut self, [x, y, w, h]: [f64; 4], fill: Rgba, _: bool) {
        if w > 0.05 && h > 0.05 {
            // As a path: a box element is a millimetre at least.
            self.path(&[vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]], true, fill, Vec::new());
        }
    }

    fn text(&mut self, [x, y, w, h]: [f64; 4], size: f64, t: &str, color: Rgba, bold: bool, align: i8) {
        let mut kind = ElementKind::text(t, size * PT, color, bold);
        if let ElementKind::Text { align: a, valign, .. } = &mut kind {
            *a = match align {
                0 => TextAlign::Center,
                1 => TextAlign::Right,
                _ => TextAlign::Left,
            };
            *valign = TextVAlign::Middle;
        }
        self.0.add("Text", (x, y, w, h), kind);
    }

    fn shape(&mut self, rings: &[Vec<[f64; 2]>], fill: Rgba, stroke: Option<Rgba>) {
        self.path(rings, true, fill, stroke.map(|c| PathStroke::solid(c, 0.4)).into_iter().collect());
    }

    fn line(&mut self, pts: &[[f64; 2]], color: Rgba) {
        self.path(&[pts.to_vec()], false, Rgba::TRANSPARENT, vec![PathStroke::solid(color, 2.0)]);
    }
}

struct Svg(String);

fn escaped(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn css(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

impl Canvas for Svg {
    fn rect(&mut self, [x, y, w, h]: [f64; 4], fill: Rgba, grows: bool) {
        let class = if grows { " class=\"grow\"" } else { "" };
        self.0.push_str(&format!("<rect{class} x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"{}\"/>", css(fill)));
    }

    fn text(&mut self, [x, y, w, h]: [f64; 4], size: f64, t: &str, color: Rgba, bold: bool, align: i8) {
        let (at, anchor) = match align {
            0 => (x + w / 2.0, "middle"),
            1 => (x + w, "end"),
            _ => (x, "start"),
        };
        let weight = if bold { " font-weight=\"600\"" } else { "" };
        let y = y + h / 2.0 + size * 0.35;
        self.0.push_str(&format!(
            "<text x=\"{at:.2}\" y=\"{y:.2}\" font-size=\"{size:.2}\" text-anchor=\"{anchor}\" fill=\"{}\"{weight}>{}</text>",
            css(color),
            escaped(t)
        ));
    }

    fn shape(&mut self, rings: &[Vec<[f64; 2]>], fill: Rgba, stroke: Option<Rgba>) {
        let mut d = String::new();
        for r in rings {
            for (i, p) in r.iter().enumerate() {
                d.push_str(&format!("{}{:.2} {:.2}", if i == 0 { 'M' } else { 'L' }, p[0], p[1]));
            }
            d.push('Z');
        }
        let stroke = stroke.map(|c| format!(" stroke=\"{}\" stroke-width=\"0.15\"", css(c))).unwrap_or_default();
        self.0.push_str(&format!("<path fill-rule=\"evenodd\" d=\"{d}\" fill=\"{}\"{stroke}/>", css(fill)));
    }

    fn line(&mut self, pts: &[[f64; 2]], color: Rgba) {
        let d: String = pts.iter().map(|p| format!("{:.2},{:.2} ", p[0], p[1])).collect();
        self.0.push_str(&format!(
            "<polyline class=\"draw\" pathLength=\"1\" points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"0.8\"/>",
            d.trim(),
            css(color)
        ));
    }
}

/// A number as a card writes it: its thousands apart, two decimals for a small one.
fn nice(n: f64) -> String {
    let decimals = if n.abs() >= 100.0 || n == n.trunc() { 0 } else { 2 };
    // Halves away from nought, as a spreadsheet writes them.
    let by = 10f64.powi(decimals as i32);
    let t = format!("{:.decimals$}", (n.abs() * by + 1e-9).round() / by);
    let (whole, rest) = t.split_once('.').map_or((t.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}{rest}", if n < 0.0 { "-" } else { "" })
}

fn between(a: Rgba, b: Rgba, f: f64) -> Rgba {
    let m = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * f.clamp(0.0, 1.0)).round() as u8;
    Rgba::rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// `t` of the way (0 to 1) from the charts of one step to the next's: the numbers run, the bars
/// grow and change places.
pub fn between_steps(a: &[Chart], b: &[Chart], t: f64) -> Vec<Chart> {
    let t = t.clamp(0.0, 1.0);
    let run = |x: f64, y: f64| x + (y - x) * t;
    b.iter()
        .enumerate()
        .map(|(i, to)| {
            let Some(from) = a.get(i).filter(|f| f.kind == to.kind && t < 1.0) else { return to.clone() };
            let mut c = to.clone();
            c.number = from.number.zip(to.number).map(|(x, y)| run(x, y)).or(to.number);
            c.room = run(from.items.len() as f64, to.items.len() as f64);
            let place = |list: &[(String, f64)], n: &str| list.iter().position(|i| i.0 == n);
            for (k, item) in c.items.iter_mut().enumerate() {
                let was = place(&from.items, &item.0);
                // A new one comes from under the last.
                let (row, value) = was.and_then(|r| Some((r, from.items.get(r)?.1))).unwrap_or((from.items.len().max(k), 0.0));
                item.1 = run(value, item.1);
                c.rows.push(run(row as f64, k as f64));
            }
            // Those that go, out under the last.
            let gone: Vec<(String, f64)> =
                from.items.iter().filter(|i| place(&to.items, &i.0).is_none()).map(|i| (i.0.clone(), run(i.1, 0.0))).collect();
            if matches!(c.kind.as_str(), "bar" | "table") {
                for (n, v) in gone {
                    let row = place(&from.items, &n).unwrap_or(0) as f64;
                    c.items.push((n, v));
                    c.rows.push(run(row, to.items.len() as f64 + 1.0));
                }
            }
            c
        })
        .collect()
}

/// `t` to about as many letters as fit `wide` at `size`.
fn fitted(t: &str, wide: f64, size: f64) -> String {
    let most = (wide / (size * 0.52)).max(3.0) as usize;
    if t.chars().count() <= most { t.to_string() } else { t.chars().take(most - 1).chain(['…']).collect() }
}

/// The boxes of cards on a page.
pub fn boxes(cards: &[Chart], [x, y, w, h]: [f64; 4]) -> Vec<[f64; 4]> {
    if let [one] = cards {
        // A number alone isn't stretched over a page.
        return if one.kind == "number" { vec![[x + w * 0.2, y + h * 0.2, w * 0.6, h * 0.6]] } else { vec![[x, y, w, h]] };
    }
    let gap = 3.0;
    // `n` side by side.
    let row = |n: usize, [x, y, w, h]: [f64; 4]| -> Vec<[f64; 4]> {
        let one = (w - gap * (n.max(1) - 1) as f64) / n.max(1) as f64;
        (0..n).map(|k| [x + k as f64 * (one + gap), y, one, h]).collect()
    };
    // `n` in rows of `cols`, the first row with fewer where they don't fill them all.
    let grid = |n: usize, cols: usize, [x, y, w, h]: [f64; 4]| -> Vec<[f64; 4]> {
        let cols = cols.max(1);
        let rows = n.div_ceil(cols).max(1);
        let tall = (h - gap * (rows - 1) as f64) / rows as f64;
        let first = if n.is_multiple_of(cols) { cols } else { n % cols };
        let of = |r: usize| if r == 0 { first.min(n) } else { cols };
        (0..rows).flat_map(|r| row(of(r), [x, y + r as f64 * (tall + gap), w, tall])).collect()
    };
    let numbers = cards.iter().filter(|c| c.kind == "number").count();
    let charts = cards.len() - numbers;
    // The numbers in a strip across the top, the map large on the left, the charts beside it.
    let strip = if charts == 0 { h } else { (h * 0.2).min(24.0) };
    let mut top = if charts == 0 { grid(numbers, 3, [x, y, w, h]) } else { row(numbers, [x, y, w, strip]) }.into_iter();
    let under = if numbers == 0 { 0.0 } else { strip + gap };
    let rest = [x, y + under, w, h - under];
    let lead = cards.iter().position(|c| c.kind == "map").filter(|_| charts > 1);
    let (left, right) = (w * 0.46, w * 0.54 - gap);
    let mut others = match lead {
        Some(_) => grid(charts - 1, if charts > 3 { 2 } else { 1 }, [x + left + gap, rest[1], right, rest[3]]),
        None => grid(charts, (charts as f64).sqrt().ceil() as usize, rest),
    }
    .into_iter();
    cards
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let of = if c.kind == "number" {
                top.next()
            } else if lead == Some(i) {
                Some([x, rest[1], left, rest[3]])
            } else {
                others.next()
            };
            of.unwrap_or([x, y, 0.0, 0.0])
        })
        .collect()
}

/// The rings of the bundled places with these codes, and of the others of their level (provinces;
/// or the districts or communes of the provinces that have one).
fn places(items: &[(String, f64)]) -> Vec<(Option<f64>, Vec<Vec<[f64; 2]>>)> {
    let long = items.iter().map(|i| i.0.len()).max().unwrap_or(2);
    let text = match long {
        0..=2 => crate::sample::CAMBODIA_PROVINCES,
        3..=4 => crate::sample::CAMBODIA_DISTRICTS,
        _ => crate::sample::cambodia_communes(),
    };
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let values: BTreeMap<&str, f64> = items.iter().map(|(c, v)| (c.as_str(), *v)).collect();
    let ring = |r: &Value| -> Vec<[f64; 2]> {
        r.as_array().into_iter().flatten().filter_map(|c| Some([c.get(0)?.as_f64()?, c.get(1)?.as_f64()?])).collect()
    };
    let near = |code: &str| long <= 2 || values.keys().any(|k| k.get(..2) == code.get(..2));
    v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let code = f["properties"]["code"].as_str()?;
            if !near(code) {
                return None;
            }
            let g = &f["geometry"];
            let rings: Vec<Vec<[f64; 2]>> = match g["type"].as_str()? {
                "Polygon" => g["coordinates"].as_array()?.iter().map(ring).collect(),
                _ => g["coordinates"].as_array()?.iter().flat_map(|p| p.as_array().into_iter().flatten()).map(ring).collect(),
            };
            Some((values.get(code).copied(), rings))
        })
        .collect()
}

/// The Tonle Sap, which the provinces' boundaries leave out.
fn lake() -> Vec<Vec<[f64; 2]>> {
    let v: Value = serde_json::from_str(crate::sample::CAMBODIA_TONLESAP).unwrap_or(Value::Null);
    let mut out = Vec::new();
    fn walk(v: &Value, out: &mut Vec<Vec<[f64; 2]>>) {
        let Some(a) = v.as_array() else { return };
        if a.first().and_then(|p| p.get(0)).is_some_and(Value::is_number) {
            out.push(a.iter().filter_map(|c| Some([c.get(0)?.as_f64()?, c.get(1)?.as_f64()?])).collect());
        } else {
            a.iter().for_each(|x| walk(x, out));
        }
    }
    for f in v["features"].as_array().into_iter().flatten() {
        walk(&f["geometry"]["coordinates"], &mut out);
    }
    out
}

/// Draws a chart in a box, in millimetres.
pub fn chart(c: &Chart, on: &mut dyn Canvas, [x, y, w, h]: [f64; 4]) {
    on.rect([x, y, w, h], Rgba::rgb(0xF6, 0xF9, 0xFC), false);
    let pad = 3.0;
    let title = if h > 60.0 { 5.0 } else { 3.6 };
    on.text([x + pad, y + pad, w - 2.0 * pad, title * 1.4], title, &fitted(&c.title, w - 2.0 * pad, title), INK, true, -1);
    let top = y + pad + title * 1.8;
    let b = [x + pad, top, w - 2.0 * pad, y + h - pad - top];
    let [bx, by, bw, bh] = b;
    match c.kind.as_str() {
        "number" => {
            let t = c.number.map_or_else(|| "–".to_string(), nice);
            let size = (bh * 0.75).min(bw / (t.chars().count().max(1) as f64 * 0.62));
            on.text(b, size, &t, COLORS[0], true, 0);
        }
        "map" => {
            let (lo, hi) = c.scale.unwrap_or_else(|| c.items.iter().fold((f64::MAX, f64::MIN), |a, i| (a.0.min(i.1), a.1.max(i.1))));
            let (pale, deep) = (Rgba::rgb(206, 220, 235), Rgba::rgb(24, 66, 118));
            let color = |v: f64| between(pale, deep, if hi > lo { (v - lo) / (hi - lo) } else { 0.6 });
            let ly = by + bh - 3.5;
            if !c.items.is_empty() {
                on.text([bx, ly - 1.0, 24.0, 4.0], 3.0, &nice(lo), DIM, false, 1);
                for i in 0..20 {
                    let at = [bx + 26.0 + f64::from(i) * 1.6, ly - 0.4, 1.65, 2.8];
                    on.rect(at, color(lo + (hi - lo) * f64::from(i) / 19.0), false);
                }
                on.text([bx + 60.0, ly - 1.0, 30.0, 4.0], 3.0, &nice(hi), DIM, false, -1);
            }
            if on.map(&c.items, [bx, by, bw, bh - 6.0], &color) {
                return;
            }
            let shapes = places(&c.items);
            let all = || shapes.iter().flat_map(|s| s.1.iter().flatten());
            let e = all()
                .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |e, p| [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])]);
            if e[2] <= e[0] {
                return;
            }
            let across = ((e[1] + e[3]) / 2.0).to_radians().cos();
            let mh = bh - 6.0;
            let s = (bw / ((e[2] - e[0]) * across)).min(mh / (e[3] - e[1]));
            let (x0, y0) = (bx + (bw - (e[2] - e[0]) * across * s) / 2.0, by + (mh + (e[3] - e[1]) * s) / 2.0);
            let put = |rings: &[Vec<[f64; 2]>]| -> Vec<Vec<[f64; 2]>> {
                rings
                    .iter()
                    .map(|r| {
                        // Without the points closer than a printed dot.
                        let mut out: Vec<[f64; 2]> = Vec::new();
                        for p in r {
                            let q = [x0 + (p[0] - e[0]) * across * s, y0 - (p[1] - e[1]) * s];
                            if out.last().is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) > 0.08) {
                                out.push(q);
                            }
                        }
                        out
                    })
                    .filter(|r| r.len() > 2)
                    .collect()
            };
            let whole = c.items.iter().all(|i| i.0.len() <= 2);
            if whole {
                on.shape(&put(&lake()), Rgba::rgb(168, 208, 230), None);
            }
            for (v, rings) in &shapes {
                on.shape(&put(rings), v.map_or(Rgba::rgb(228, 231, 235), color), Some(Rgba::rgb(255, 255, 255)));
            }
        }
        "pie" => {
            let total: f64 = c.items.iter().map(|i| i.1.max(0.0)).sum();
            if total <= 0.0 {
                return;
            }
            let said = |name: &str, v: f64| format!("{name}  {}  ({:.0}%)", nice(v), v / total * 100.0);
            let longest = c.items.iter().map(|i| said(&i.0, i.1).chars().count()).max().unwrap_or(1) as f64;
            let r = (bh / 2.0).min(bw * 0.24);
            let (cx, cy) = (bx + r + 1.0, by + bh / 2.0);
            let mut from = 0.0;
            // As large as the longest fits beside the pie.
            let size = ((bw - 2.0 * r - 12.0) / (longest * 0.56)).clamp(1.2, 3.6);
            let row = (bh / c.items.len().max(1) as f64).min(size * 1.7);
            for (k, (name, v)) in c.items.iter().enumerate() {
                let turn = v.max(0.0) / total * std::f64::consts::TAU;
                let steps = ((turn / 0.05).ceil() as usize).max(2);
                let mut ring = vec![[cx, cy]];
                ring.extend((0..=steps).map(|i| {
                    let a = from + turn * i as f64 / steps as f64 - std::f64::consts::FRAC_PI_2;
                    [cx + r * a.cos(), cy + r * a.sin()]
                }));
                let color = COLORS[k % COLORS.len()];
                on.shape(&[ring], color, Some(Rgba::rgb(255, 255, 255)));
                from += turn;
                let ly = by + k as f64 * row;
                if ly + row <= by + bh + 0.1 {
                    on.rect([cx + r + 5.0, ly + row * 0.25, row * 0.5, row * 0.5], color, false);
                    let t = said(name, *v);
                    on.text(
                        [cx + r + 6.0 + row * 0.7, ly, bx + bw - cx - r - 7.0 - row * 0.7, row],
                        (row * 0.6).min(size),
                        &t,
                        INK,
                        false,
                        -1,
                    );
                }
            }
        }
        "line" => {
            let (lo, hi) = c.scale.unwrap_or_else(|| c.items.iter().fold((0.0, f64::MIN), |a: (f64, f64), i| (a.0.min(i.1), a.1.max(i.1))));
            let n = c.items.len();
            if n == 0 || hi <= lo {
                return;
            }
            let (px, pw, ph) = (bx + 20.0, bw - 26.0, bh - 7.0);
            let at = |i: usize, v: f64| {
                [px + if n > 1 { pw * i as f64 / (n - 1) as f64 } else { pw / 2.0 }, by + ph - (v - lo) / (hi - lo) * ph]
            };
            on.text([bx, by - 2.0, 18.0, 4.0], 3.0, &nice(hi), DIM, false, 1);
            on.text([bx, by + ph - 2.0, 18.0, 4.0], 3.0, &nice(lo), DIM, false, 1);
            let pts: Vec<[f64; 2]> = c.items.iter().enumerate().map(|(i, v)| at(i, v.1)).collect();
            on.line(&pts, COLORS[0]);
            let every = n.div_ceil(8);
            for (i, (p, item)) in pts.iter().zip(&c.items).enumerate() {
                let lit = c.mark.as_ref() == Some(&item.0);
                let (r, color) = if lit { (1.7, COLORS[1]) } else { (0.9, COLORS[0]) };
                on.rect([p[0] - r, p[1] - r, r * 2.0, r * 2.0], color, false);
                if i % every == 0 {
                    on.text([p[0] - 12.0, by + ph + 1.5, 24.0, 5.0], 3.2, &item.0, DIM, false, 0);
                }
            }
        }
        _ => {
            // Bars; a table's rows are bars too, with their values.
            let n = if c.room > 0.0 { c.room } else { c.items.len() as f64 }.clamp(1.0, 25.0);
            let most = c.scale.map_or_else(|| c.items.iter().map(|i| i.1).fold(0.0, f64::max), |s| s.1).max(f64::MIN_POSITIVE);
            let row = (bh / n).min(11.0);
            let size = (row * 0.55).min(4.2);
            let names = (bw * 0.32).min(size * 12.0);
            for (k, (name, v)) in c.items.iter().enumerate() {
                let ry = by + c.rows.get(k).copied().unwrap_or(k as f64) * row;
                if ry + row > by + bh + 0.1 {
                    continue;
                }
                on.text([bx, ry, names - 1.5, row], size, &fitted(name, names - 1.5, size), INK, false, 1);
                let len = (v / most).clamp(0.0, 1.0) * (bw - names - size * 5.0);
                on.rect([bx + names, ry + row * 0.16, len, row * 0.68], COLORS[0], true);
                on.text([bx + names + len + 1.0, ry, size * 6.0, row], size, &nice(*v), INK, false, -1);
            }
        }
    }
}

/// A page of charts as a page layout.
pub(super) fn cards_on(l: &mut Layout, title: &str, label: &str, cards: &[Chart]) {
    let size = (l.width, l.height);
    cards_page(&mut OnPage(l), title, label, cards, size);
}

/// What layers shown one after another are called: their dates when only those differ, else
/// their names, without the words they all begin with.
fn said(layers: &[String]) -> Vec<String> {
    let dates: Vec<(String, String)> = layers.iter().filter_map(|l| dated(l)).collect();
    let one = dates.len() == layers.len() && dates.iter().all(|(_, rest)| dates.first().is_some_and(|f| f.1.eq_ignore_ascii_case(rest)));
    if one {
        return dates.into_iter().map(|d| d.0).collect();
    }
    let words: Vec<Vec<&str>> = layers.iter().map(|l| l.split_whitespace().collect()).collect();
    let same = |k: usize| words.iter().all(|w| w.len() > k + 1 && w.get(k) == words.first().and_then(|f| f.get(k)));
    let skip = (0..).take_while(|k| same(*k)).count();
    words.iter().map(|w| w.get(skip..).unwrap_or_default().join(" ")).collect()
}

/// A step's label, large, in the corner of the box of a page.
pub(super) fn label_on(l: &mut Layout, label: &str, [x, y, w, _]: [f64; 4]) {
    if label.trim().is_empty() {
        return;
    }
    let size = 13.0;
    let wide = (label.chars().count() as f64 * size * 0.62 + 8.0).min(w);
    let mut c = OnPage(l);
    c.path(
        &[vec![[x + w - wide, y], [x + w, y], [x + w, y + size * 1.4], [x + w - wide, y + size * 1.4]]],
        true,
        Rgba::rgb(0x1F, 0x3A, 0x5F),
        Vec::new(),
    );
    c.text([x + w - wide, y, wide, size * 1.4], size, label, Rgba::rgb(255, 255, 255), true, 0);
}

/// A legend of what a frame's map shows, in its corner.
pub(super) fn legend_on(l: &mut Layout, frame: u32, layers: &[String], others: &[String], classes: usize, [x, y, _, h]: [f64; 4]) {
    let exclude: Vec<&String> = others.iter().filter(|o| !layers.iter().any(|n| n.eq_ignore_ascii_case(o))).collect();
    // Only as tall as its rows: a name, and one for each class.
    let rows: usize = layers.len() + classes;
    let tall = (rows as f64 * 5.2 + 5.0).clamp(10.0, h * 0.7);
    let legend = json!({"Legend": {"frame": frame, "title": "", "all_classes": true, "exclude": exclude, "fit": LegendFit::AdjustSize}});
    if let Ok(kind) = serde_json::from_value::<ElementKind>(legend) {
        OnPage(l).rect([x + 2.0, y + h - tall - 2.0, 48.0, tall], Rgba::rgb(255, 255, 255), false);
        l.add("Legend", (x + 4.0, y + h - tall, 44.0, tall - 4.0), kind);
    }
}

/// A page of charts: its title, its step's label, large, and the charts under them.
pub fn cards_page(on: &mut dyn Canvas, title: &str, label: &str, cards: &[Chart], (w, h): (f64, f64)) {
    let m = w * 0.04;
    let mut top = m;
    if !title.trim().is_empty() {
        let room = if label.trim().is_empty() { w - 2.0 * m } else { w * 0.68 };
        on.text([m, m * 0.6, room, h * 0.1], h * 0.065, &fitted(title, room, h * 0.065), INK, true, -1);
        top = m * 0.6 + h * 0.12;
    }
    if !label.trim().is_empty() {
        on.text([m, m * 0.6, w - 2.0 * m, h * 0.1], h * 0.09, label, Rgba::rgb(0x1F, 0x3A, 0x5F), true, 1);
        top = m * 0.6 + h * 0.12;
    }
    for (c, b) in cards.iter().zip(boxes(cards, [m, top, w - 2.0 * m, h - top - m * 0.7])) {
        chart(c, on, b);
    }
}

/// The charts of a step as an SVG that draws itself in, for a slideshow.
pub(super) fn cards_svg(title: &str, label: &str, cards: &[Chart], (w, h): (f64, f64), first: bool) -> String {
    let mut svg = Svg(String::new());
    cards_page(&mut svg, title, label, cards, (w, h));
    let class = if first { "chart first" } else { "chart" };
    format!(
        "<svg class=\"{class}\" viewBox=\"0 0 {w:.2} {h:.2}\" xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>{}</svg>",
        svg.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yearly_layers_are_a_series() {
        let names: Vec<String> =
            ["LULC 2024", "Roads", "LULC_2015", "lulc-2020", "NDVI_20240115", "NDVI_20240216", "Census 2008", "Plot 20155"]
                .map(String::from)
                .to_vec();
        let all = series(&names);
        assert_eq!(all.len(), 2, "{all:?}");
        let of = |n: &str| all.iter().find(|s| s.name == n).map(|s| s.layers.iter().map(|l| l.0.as_str()).collect::<Vec<_>>());
        assert_eq!(of("NDVI"), Some(vec!["2024-01-15", "2024-02-16"]));
        assert_eq!(of("LULC"), Some(vec!["2015", "2024"]));
        let of = |l: &[&str]| said(&l.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(of(&["LULC 2015", "LULC_2024"]), ["2015", "2024"]);
        assert_eq!(of(&["LULC 2025 Random Forest", "LULC 2025 CART"]), ["Random Forest", "CART"]);
        assert_eq!(of(&["This study", "ESA WorldCover 2021"]), ["This study", "ESA WorldCover 2021"]);
        assert_eq!(dated("flood 2024-09 (radar)"), Some(("2024-09".into(), "flood (radar)".into())));
    }

    #[test]
    fn cards_fill_a_page() {
        let c = |kind: &str, span: u8, tall: bool| Chart {
            kind: kind.into(),
            span,
            tall,
            items: vec![("08".into(), 3.0), ("21".into(), 9.0)],
            number: Some(1234.5),
            ..Chart::default()
        };
        let all =
            [c("number", 1, false), c("number", 1, false), c("map", 2, true), c("bar", 2, false), c("pie", 2, false), c("line", 2, false)];
        let b = boxes(&all, [0.0, 0.0, 100.0, 60.0]);
        // The numbers across the top, the map at the left, the charts beside it.
        assert!(b[0][1] == 0.0 && b[2][0] == 0.0 && b[3][0] > 46.0 && b[3][2] > b[4][2] && b[5][1] > b[3][1], "{b:?}");
        assert!(b.iter().all(|r| r[2] > 20.0 && r[3] > 10.0), "{b:?}");
        assert!(b.iter().all(|r| r[0] + r[2] <= 100.1 && r[1] + r[3] <= 60.1));
        let svg = cards_svg("Rice <1>", "2024", &all, (254.0, 142.9), true);
        assert!(svg.contains("Rice &lt;1&gt;") && svg.contains("1,235") && svg.matches("<path").count() > 25);
        let mut l = Layout::new("Page", 254.0, 142.9);
        cards_on(&mut l, "Rice", "2024", &all);
        assert!(l.elements.len() > 40);
        let mut next = all.to_vec();
        next[3].items = vec![("21".into(), 20.0), ("05".into(), 6.0)];
        let mid = between_steps(&all, &next, 0.5);
        assert_eq!(mid[3].items, vec![("21".into(), 14.5), ("05".into(), 3.0), ("08".into(), 1.5)]);
        assert_eq!(mid[3].rows, vec![0.5, 1.5, 1.5]);
        assert_eq!(between_steps(&all, &next, 1.0), next);
        assert_eq!((nice(-1_234_567.0).as_str(), nice(2.5).as_str(), nice(3.335).as_str()), ("-1,234,567", "2.50", "3.34"));
    }

    #[test]
    fn a_change_is_a_page_drawn_step_by_step() {
        let mut s = Session::new(crate::Project::default());
        let square = |x: f64| {
            json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {}, "geometry": {"type": "Polygon", "coordinates": [[[x, 10.0], [x + 2.0, 10.0], [x + 2.0, 12.0], [x, 12.0], [x, 10.0]]]}}]}).to_string()
        };
        for (n, x) in [("LULC 2015", 103.0), ("LULC 2024", 105.0)] {
            s.run("layer.addDataText", &json!({"fileName": "a.geojson", "text": square(x), "name": n})).unwrap();
        }
        s.run("presentation.new", &json!({"name": "Talk"})).unwrap();
        let r = s.run("presentation.framesPage", &json!({"style": "swipe", "legend": false})).unwrap();
        assert_eq!((&r["page"], &r["frames"]), (&json!(1), &json!(2)));
        let seen: Vec<bool> = s.map().layers.iter().map(|l| l.visible).collect();
        let a = super::super::presentation::draw_step(&mut s, 0, 1, 0, 40.0).unwrap();
        let b = super::super::presentation::draw_step(&mut s, 0, 1, 1, 40.0).unwrap();
        assert!(a.data() != b.data(), "one layer, then the other");
        assert_eq!(s.map().layers.iter().map(|l| l.visible).collect::<Vec<_>>(), seen, "the map is left as it was");
        let card = json!({"kind": "bar", "title": "Area", "items": [["Forest", 5.0], ["Rice", 9.0]], "span": 4, "tall": false});
        let step = |l: &str| json!({"label": l, "cards": [card]});
        s.run("presentation.cardsPage", &json!({"title": "By class", "cards": [card], "steps": [step("2015"), step("2024")]})).unwrap();
        s.run("layout.new", &json!({"name": "Sheet", "page": "a4", "orientation": "landscape", "template": "blank"})).unwrap();
        s.run("presentation.layoutPage", &json!({"layout": "Sheet"})).unwrap();
        assert!(s.run("presentation.layoutPage", &json!({"layout": "None"})).is_err());
        let (html, _) = super::super::presentation::export_bytes(&mut s, 0, "html", 50.0).unwrap();
        let html = String::from_utf8(html).unwrap();
        assert!(html.matches("class=\"step\"").count() == 4 && html.contains("data-style=\"swipe\"") && html.contains("<svg"), "steps");
        // A page of the PDF for each step.
        let (pdf, pages) = super::super::presentation::export_bytes(&mut s, 0, "pdf", 50.0).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pages == 6, "{pages}");
    }
}
