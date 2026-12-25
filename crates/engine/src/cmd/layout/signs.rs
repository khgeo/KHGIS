//! Drawn map signs for the legend kit (`layout.legendKit`'s `signs`): boundaries, water, what
//! stands along a river, roads, places, relief and land cover, each a drawing of ordinary paths and words
//! (`data/map_signs.json`, in tenths of a millimetre from the sign's left edge and its row's line).

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Value, json};

use rustgis_map::layout::{DrawnPath, PathNode};

use super::*;

/// A set of signs under one heading.
#[derive(Deserialize)]
pub struct SignSet {
    pub id: String,
    pub en: String,
    pub km: String,
}

/// A sign: its words, a line to each of its parts where it has several, and its drawing.
#[derive(Deserialize)]
pub struct MapSign {
    pub id: String,
    pub set: String,
    pub en: String,
    pub km: String,
    /// The line of its words the leader is on, where not the last.
    lead: Option<usize>,
    parts: Vec<Value>,
    /// For one that stands on the river: the water under it when it is drawn alone.
    #[serde(default)]
    water: Vec<Value>,
    /// Its place down the river, and the bank its leader stops at.
    row: Option<f64>,
    bank: Option<f64>,
}

#[derive(Deserialize)]
struct Data {
    sets: Vec<SignSet>,
    river: Value,
    signs: Vec<MapSign>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/map_signs.json")).unwrap_or(Data {
            sets: vec![],
            river: Value::Null,
            signs: vec![],
        })
    })
}

pub fn sign_sets() -> &'static [SignSet] {
    &data().sets
}

pub fn map_signs() -> &'static [MapSign] {
    &data().signs
}

/// The set drawn on one river, its rows evenly down it.
const RIVERSIDE: &str = "riverside";
/// Tenths of a millimetre: a line of words to the next, their size, and the room for signs.
const LINE: f64 = 42.0;
const WORDS: f64 = 24.7;
const SIGN_W: f64 = 232.0;
const RIVER_W: f64 = 292.0;
/// The size of the words, in points, the signs are drawn at their own size with.
const BASE: f64 = 7.0;

#[derive(Clone, Copy, PartialEq)]
enum Words {
    Khmer,
    English,
    Both,
}

/// Where a part's nodes are, its pattern's too.
fn places(p: &Value) -> impl Iterator<Item = (f64, f64)> + '_ {
    let rings = p["rings"].as_array().into_iter().flatten().filter_map(Value::as_array).flatten();
    let nodes = p["nodes"].as_array().into_iter().flatten().chain(rings);
    nodes.filter_map(|n| Some((n[0].as_f64().or_else(|| n["x"].as_f64())?, n[1].as_f64().or_else(|| n["y"].as_f64())?)))
}

/// Which column each block goes in, in their order, for the lowest page: the split of `heights`
/// into `n` whose tallest is the least.
fn split(heights: &[f64], n: usize) -> (Vec<usize>, f64) {
    if n <= 1 || heights.len() <= 1 {
        return (vec![0; heights.len()], heights.iter().sum());
    }
    let mut best = (vec![0; heights.len()], f64::MAX);
    for first in 1..=heights.len() {
        let (rest, tall) = split(heights.get(first..).unwrap_or_default(), n - 1);
        let tall = tall.max(heights.iter().take(first).sum());
        if tall < best.1 {
            best = (std::iter::repeat_n(0, first).chain(rest.into_iter().map(|c| c + 1)).collect(), tall);
        }
    }
    best
}

/// The sheet being laid out: where its units fall on the page.
struct Sheet<'a> {
    s: &'a mut Session,
    li: usize,
    k: f64,
    words: Words,
    label_w: f64,
    ids: Vec<u32>,
    group: Option<u32>,
}

impl Sheet<'_> {
    fn keep(&mut self, r: CmdResult, name: &str) -> Result<(), String> {
        let id = r?.get("element").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or("a sign's part wasn't added")?;
        if let Some(e) = self.s.project.layouts.get_mut(self.li).and_then(|l| l.element_mut(id)) {
            (e.name, e.group) = (name.to_string(), self.group);
        }
        self.ids.push(id);
        Ok(())
    }

    /// Words with their foot at `y`, `at` their left edge. Places in the sheet's units.
    fn text(&mut self, text: &str, (x, y): (f64, f64), w: f64, size: f64, more: Value, name: &str) -> Result<(), String> {
        let k = self.k * 0.1;
        let h = size * 2.0;
        let mut q = json!({"layout": self.li, "kind": "text", "text": text, "size": size * k * 72.0 / 25.4, "valign": "middle",
            "x": x * k, "y": (y - size * 0.33 - h / 2.0) * k, "w": w * k, "h": h * k});
        if let (Some(q), Some(m)) = (q.as_object_mut(), more.as_object()) {
            q.extend(m.clone());
        }
        let r = add_element(self.s, &q);
        self.keep(r, name)
    }

    /// A part of a drawing whose origin is at `o`.
    fn part(&mut self, p: &Value, o: (f64, f64), name: &str) -> Result<(), String> {
        let num = |v: &Value| v.as_f64().unwrap_or(0.0);
        if let Some(t) = p.get("text").and_then(Value::as_str) {
            let t = match (self.words, t) {
                (Words::English, "ក") => "a",
                (Words::English, "ខ") => "b",
                (Words::English, "គ") => "c",
                _ => t,
            };
            let (x, y, size) = (o.0 + num(&p["x"]), o.1 + num(&p["y"]), num(&p["size"]));
            return self.text(t, (x - 60.0, y + size * 0.33), 120.0, size, json!({"align": "center", "color": p["color"]}), name);
        }
        let k = self.k * 0.1;
        let pt = k * 72.0 / 25.4;
        let at = |v: &Value| json!([(o.0 + num(&v[0])) * k, (o.1 + num(&v[1])) * k]);
        let mut q = p.clone();
        q["layout"] = json!(self.li);
        for n in q["nodes"].as_array_mut().into_iter().flatten() {
            if n.is_array() {
                *n = at(n);
            } else {
                *n = json!({"x": (o.0 + num(&n["x"])) * k, "y": (o.1 + num(&n["y"])) * k, "in": at(&n["in"]), "out": at(&n["out"])});
            }
        }
        // Widths, dashes and patterns are in points.
        let by = |o: &mut Value, keys: &[&str]| {
            for key in keys {
                match o.get_mut(*key) {
                    Some(Value::Array(a)) => a.iter_mut().for_each(|v| *v = json!(num(v) * pt)),
                    Some(v) => *v = json!(num(v) * pt),
                    None => {}
                }
            }
        };
        if q.get("strokes").is_none() {
            q["strokes"] = json!([]);
        }
        q["strokes"].as_array_mut().into_iter().flatten().for_each(|s| by(s, &["width", "dash"]));
        q.get_mut("fills")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .for_each(|f| by(f, &["spacing", "width", "size", "displacement"]));
        if q.get("fill").is_none() {
            q["fill"] = Value::Null;
        }
        let rings = q.as_object_mut().and_then(|q| q.remove("rings"));
        let r = add_path(self.s, &q);
        self.keep(r, name)?;
        let Some(rings) = rings else { return Ok(()) };
        // A pattern is one path of many outlines: the first is its nodes.
        let node = |n: &Value| PathNode::corner((o.0 + num(&n[0])) * k, (o.1 + num(&n[1])) * k);
        let outline = |v: &Value| v.as_array().into_iter().flatten().map(node).collect::<Vec<_>>();
        let all: Vec<Vec<PathNode>> = std::iter::once(&p["nodes"]).chain(rings.as_array().into_iter().flatten()).map(outline).collect();
        let refs: Vec<&[PathNode]> = all.iter().map(Vec::as_slice).collect();
        let (rect, fit) = DrawnPath::outlines_from_page(&refs).ok_or("a sign's pattern isn't on the page")?;
        let id = self.ids.last().copied().unwrap_or_default();
        if let Some(e) = self.s.project.layouts.get_mut(self.li).and_then(|l| l.element_mut(id))
            && let ElementKind::Path(path) = &mut e.kind
        {
            (e.x, e.y, e.w, e.h) = rect;
            let mut fit = fit.into_iter();
            path.nodes = fit.next().unwrap_or_default();
            path.rings = fit.collect();
        }
        Ok(())
    }

    fn lines(&self, sign: &MapSign) -> Vec<String> {
        let t = if self.words == Words::English { &sign.en } else { &sign.km };
        t.split('\n').map(str::to_string).collect()
    }

    /// How far a sign's row goes above and below its leader's line.
    fn reach(&self, sign: &MapSign, alone: bool) -> (f64, f64) {
        let n = sign.en.split('\n').count();
        let lead = sign.lead.unwrap_or(n - 1);
        let under = if self.words == Words::Both { 40.0 } else { 14.0 };
        let (mut up, mut down) = (lead as f64 * LINE + WORDS, (n - 1 - lead) as f64 * LINE + under);
        for p in sign.parts.iter().chain(sign.water.iter().filter(|_| alone)) {
            let ys = places(p).map(|(_, y)| y);
            let word = p["y"].as_f64().into_iter().flat_map(|y| [y - 14.0, y + 14.0]);
            for y in ys.chain(word) {
                (up, down) = (up.max(-y), down.max(y));
            }
        }
        (up, down)
    }

    /// A sign's row with its leader's line at `y`: its words, the leader and its drawing.
    fn row(&mut self, sign: &MapSign, x: f64, y: f64, alone: bool) -> Result<(), String> {
        self.group = self.s.project.layouts.get(self.li).map(Layout::new_group);
        let lines = self.lines(sign);
        let lead = sign.lead.unwrap_or(lines.len() - 1);
        let sx = x + self.label_w;
        for (i, l) in lines.iter().enumerate() {
            self.text(l, (x, y + (i as f64 - lead as f64) * LINE), self.label_w - 14.0, WORDS, Value::Null, super::kit::ROW_LABEL)?;
        }
        if self.words == Words::Both {
            let mut en = sign.en.splitn(2, '\n');
            let (first, rest) = (en.next().unwrap_or_default(), en.next());
            let en = rest.map_or_else(|| first.to_string(), |r| format!("{first}: {}", r.replace('\n', "  ")));
            let down = (lines.len() - 1 - lead) as f64 * LINE + 33.0;
            self.text(&en, (x, y + down), self.label_w, 17.0, json!({"italic": true, "color": "#666666"}), "Legend row: English")?;
        }
        // The leader, from the words' end to the drawing, never over the water.
        let to_mm = self.k * 0.1;
        let end = lines
            .get(lead)
            .map_or(0.0, |l| f64::from(crate::render::report::width_mm(l, (WORDS * to_mm * 72.0 / 25.4) as f32, false)) / to_mm);
        let mut left = f64::MAX;
        for p in &sign.parts {
            let xs = places(p).map(|(x, _)| x);
            left = xs.chain(p["x"].as_f64().map(|x| x - 14.0)).fold(left, f64::min);
        }
        let (from, to) = (x + end + 14.0, sx + left.min(sign.bank.unwrap_or(f64::MAX)) - 14.0);
        if to - from > 24.0 {
            let dots = json!({"nodes": [[from, y - 1.0], [to, y - 1.0]], "strokes": [{"color": "#333333", "width": 2.4, "dash": [2.4, 5.8], "cap": "flat"}]});
            self.part(&dots, (0.0, 0.0), "Legend row: leader")?;
        }
        for p in sign.water.iter().filter(|_| alone).chain(&sign.parts) {
            self.part(p, (sx, y), "Legend row: symbol")?;
        }
        Ok(())
    }
}

/// Rows of drawn signs: whole sets under their headings, or signs one by one.
pub(in crate::cmd::layout) fn sign_rows(s: &mut Session, p: &Value, li: usize) -> CmdResult {
    let d = data();
    let ids = || d.sets.iter().map(|s| s.id.as_str()).chain(d.signs.iter().map(|s| s.id.as_str())).collect::<Vec<_>>().join(", ");
    let asked: Vec<&str> = match &p["signs"] {
        Value::String(t) if t.eq_ignore_ascii_case("all") => d.sets.iter().map(|s| s.id.as_str()).collect(),
        Value::String(t) => vec![t.as_str()],
        Value::Array(a) if (1..=60).contains(&a.len()) => a.iter().filter_map(Value::as_str).collect(),
        _ => return Err("signs is \"all\", or a list of sets and signs".into()),
    };
    // Each block a set with its heading, or signs in a row of their own.
    let mut blocks: Vec<(Option<&SignSet>, Vec<&MapSign>)> = Vec::new();
    for id in asked {
        let id = id.trim();
        if let Some(set) = d.sets.iter().find(|x| x.id.eq_ignore_ascii_case(id)) {
            blocks.push((Some(set), d.signs.iter().filter(|x| x.set == set.id).collect()));
        } else if let Some(sign) = d.signs.iter().find(|x| x.id.eq_ignore_ascii_case(id)) {
            match blocks.last_mut() {
                Some((None, of)) => of.push(sign),
                _ => blocks.push((None, vec![sign])),
            }
        } else {
            return Err(format!("no sign '{id}': {}", ids()));
        }
    }
    let num = |k: &str, d: f64, lo: f64, hi: f64| match p.get(k).filter(|v| !v.is_null()) {
        None => Ok(d),
        Some(v) => v.as_f64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("{k} is {lo} to {hi}")),
    };
    let words = match ps(p, "lang") {
        None | Some("both") => Words::Both,
        Some("km") => Words::Khmer,
        Some("en") => Words::English,
        Some(o) => return Err(format!("unknown lang '{o}': km, en or both")),
    };
    let headings = p.get("headings").and_then(Value::as_bool).unwrap_or(true);
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    let mut k = num("size", BASE, 4.0, 24.0)? / BASE;
    let w = num("w", 80.0 * k, 45.0, 300.0)? / (k * 0.1);
    let label_w = w - SIGN_W;
    if label_w < 150.0 {
        return Err("the column is too narrow for the signs: give a wider w, or a smaller size".into());
    }
    let most = num("columns", blocks.len().min(4) as f64, 1.0, 6.0)?.round() as usize;
    let l = s.project.layouts.get(li).ok_or("open a layout first")?;
    let count: usize = blocks.iter().flat_map(|b| &b.1).map(|x| x.parts.len() + x.water.len() + x.en.split('\n').count() + 2).sum();
    room(l, count + blocks.len() * 3)?;
    // Under the last row there is, whole; else the page's corner.
    let last = l.elements.iter().rev().find(|e| e.name == super::kit::ROW_LABEL);
    let (dx, dy) = last.map_or((12.0, 15.0), |e| {
        let bottom = l.elements.iter().filter(|o| o.id == e.id || (o.group.is_some() && o.group == e.group)).map(|o| o.y + o.h);
        (e.x, bottom.fold(0.0, f64::max))
    });
    let (left, top) = (num("x", dx, -5000.0, 5000.0)?, num("y", dy, -5000.0, 5000.0)?);
    let (pw, ph) = (l.width, l.height);
    let mut sheet = Sheet { s, li, k, words, label_w, ids: Vec::new(), group: None };
    let gap = |sign: &MapSign| if sign.en.contains('\n') { 22.0 } else { 12.0 };
    let head = |set: Option<&SignSet>| if headings && set.is_some() { 44.0 } else { 0.0 };
    let heights: Vec<f64> = blocks
        .iter()
        .map(|(set, of)| {
            let rows: f64 = if set.is_some_and(|s| s.id == RIVERSIDE) {
                1207.0
            } else {
                of.iter()
                    .map(|x| {
                        let (up, down) = sheet.reach(x, true);
                        up + down + gap(x)
                    })
                    .sum()
            };
            rows + head(*set) + 30.0
        })
        .collect();
    let wide_of = |set: Option<&SignSet>| if set.is_some_and(|s| s.id == RIVERSIDE) { RIVER_W } else { SIGN_W };
    // Columns, and a size no larger than usual, that the page takes; those given are kept.
    let sizes = blocks.iter().any(|b| b.0.is_some()) && !given("size") && !given("w");
    let plan = |n: usize| {
        let (at, tall) = split(&heights, n);
        let widths: Vec<f64> = (0..n)
            .filter(|c| at.contains(c))
            .map(|c| label_w + blocks.iter().zip(&at).filter(|(_, a)| **a == c).map(|(b, _)| wide_of(b.0)).fold(0.0, f64::max))
            .collect();
        let all = widths.iter().sum::<f64>() + 60.0 * widths.len().saturating_sub(1) as f64;
        let fit = ((pw - left - 8.0) / (all * 0.1)).min((ph - top - 6.0) / ((tall - 30.0) * 0.1));
        (at, widths, fit.min(k))
    };
    let from = if given("columns") { most } else { 1 };
    let mut best = plan(from);
    for n in from + 1..=most {
        let next = plan(n);
        if next.2 > best.2 + 1e-6 {
            best = next;
        }
    }
    let (at, widths, fit) = best;
    if sizes {
        k = fit.max(0.6);
        sheet.k = k;
    }
    let (x0, y0) = (left / (k * 0.1), top / (k * 0.1));
    let (pw, ph) = (pw / (k * 0.1), ph / (k * 0.1));
    let (mut x, mut y, mut column, mut bottom, mut rows) = (x0, y0, 0, y0, 0);
    for ((set, of), c) in blocks.iter().zip(&at) {
        if *c > column {
            (x, y, column) = (x + widths.get(column).copied().unwrap_or(w) + 60.0, y0, *c);
        }
        let along = set.is_some_and(|s| s.id == RIVERSIDE);
        if headings && let Some(set) = set {
            sheet.group = sheet.s.project.layouts.get(li).map(Layout::new_group);
            let look = json!({"bold": true, "color": "#1F4E79"});
            let title = match words {
                Words::Khmer => set.km.clone(),
                Words::English => set.en.clone(),
                Words::Both => format!("{}   {}", set.km, set.en),
            };
            sheet.text(&title, (x, y + 28.0), label_w, 28.0, look, "Legend heading")?;
            let rule = json!({"nodes": [[x, y + 42.0], [x + label_w + wide_of(Some(set)), y + 42.0]], "strokes": [{"color": "#1F4E79", "width": 2.0}]});
            sheet.part(&rule, (0.0, 0.0), "Legend heading: rule")?;
        }
        y += head(*set);
        if along {
            let top = y + 12.0 - 10.0;
            sheet.group = None;
            sheet.part(&d.river, (x + label_w, top), "River")?;
            for sign in of {
                sheet.row(sign, x, top + sign.row.unwrap_or(0.0), false)?;
            }
            y = top + 1195.0;
        } else {
            for sign in of {
                let (up, down) = sheet.reach(sign, true);
                y += up + gap(sign);
                sheet.row(sign, x, y, true)?;
                y += down;
            }
        }
        rows += of.len();
        bottom = bottom.max(y);
        y += 30.0;
    }
    let made = sheet.ids;
    if x0 < 0.0 || y0 < 0.0 || x + widths.last().copied().unwrap_or(w) > pw + 0.01 || bottom > ph + 0.01 {
        s.notify("Legend Kit: some rows run past the page's edge: give a smaller size or w, or other columns".to_string(), false);
    }
    Ok(json!({"rows": rows, "element": made.first(), "elements": made}))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{Project, Session};

    #[test]
    fn drawn_signs_make_a_sheet_and_rows_under_it() {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"name": "L", "template": "blank", "page": "a4", "orientation": "landscape"})).unwrap();
        assert_eq!(super::sign_sets().len(), 7);
        // All of them on an A4 page, in columns that fit it, each a group of ordinary items.
        let r = s.run("layout.legendKit", &json!({"signs": "all"})).unwrap();
        assert_eq!(r["rows"].as_u64().unwrap() as usize, super::map_signs().len());
        let l = &s.project.layouts[0];
        assert!(l.elements.iter().all(|e| e.x > 0.0 && e.y > 0.0 && e.x + e.w <= l.width && e.y + e.h <= l.height), "on the page");
        let mut xs: Vec<i64> = l.elements.iter().filter(|e| e.name == "Legend heading").map(|e| e.x as i64).collect();
        xs.dedup();
        assert!((3..=4).contains(&xs.len()), "{xs:?}");
        // A pattern is one path of many outlines.
        assert!(l.elements.iter().any(|e| matches!(&e.kind, rustgis_map::layout::ElementKind::Path(p) if p.rings.len() > 100)));
        // The last column is no taller than it need be, and all blocks keep their order.
        assert_eq!(super::split(&[3.0, 3.0, 5.0, 1.0], 2), (vec![0, 0, 1, 1], 6.0));
        // One sign by itself, under the last row of a page of its own; it has its water.
        s.run("layout.new", &json!({"name": "M", "template": "blank", "page": "a4"})).unwrap();
        s.run("layout.legendKit", &json!({"rows": ["rice"]})).unwrap();
        let below = s.project.layouts[1].elements.iter().map(|e| e.y + e.h).fold(0.0, f64::max);
        let r = s.run("layout.legendKit", &json!({"signs": ["bridge"], "lang": "km"})).unwrap();
        let first = r["element"].as_u64().unwrap() as u32;
        let l = &s.project.layouts[1];
        assert!(l.element(first).unwrap().y >= below - 1.0);
        assert!(l.group_of(first).len() >= 8);
        assert!(s.run("layout.legendKit", &json!({"signs": ["castle"]})).unwrap_err().contains("bridge"));
        assert!(s.run("layout.legendKit", &json!({"signs": "all", "w": 45, "size": 12})).is_err());
    }
}
