//! The Document as a research paper: its references (from EndNote, Zotero, Mendeley, Crossref),
//! citations and their list in a journal's style, numbered figures, tables, equations and
//! headings with cross references, and what a reviewer would ask for, checked before it is sent.

use egui::{Color32, RichText, Ui, vec2};
use rustgis_engine::map::citation::style::{Citer, Piece, Style, is_cross, pieces};
use rustgis_engine::map::citation::{self, Kind as RefKind, Name, Reference};
use rustgis_engine::map::markup::{self, BOLD, FIELD, FIELD_END, FIELD_TEXT, ITALIC};
use rustgis_engine::map::report::{Block as RBlock, Doc as RDoc, PaperLook, Rich, Ruled};
use rustgis_engine::render::rustgis_tiles::cache;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::document::{self, Block, Kind, Part};
use crate::rslab::Answer;

/// What makes a document a paper, kept with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paper {
    pub on: bool,
    pub style: Style,
    pub refs: Vec<Reference>,
    /// The works not cited are listed too.
    pub all: bool,
    /// The text's size in points, and its lines' distance (1, 1.5 or 2).
    pub pt: f32,
    pub spacing: f64,
    pub line_numbers: bool,
    /// Headings numbered 1, 1.1, 2…
    pub numbered: bool,
    /// Citations go to Word as EndNote's own, to be formatted there.
    pub endnote: bool,
}

impl Default for Paper {
    fn default() -> Self {
        Paper {
            on: false,
            style: Style::Apa,
            refs: Vec::new(),
            all: false,
            pt: 12.0,
            spacing: 1.5,
            line_numbers: false,
            numbered: true,
            endnote: false,
        }
    }
}

/// The References window and what it is doing.
#[derive(Default)]
pub struct Panel {
    pub open: bool,
    checking: bool,
    search: String,
    paste: Option<String>,
    editing: Option<usize>,
    /// The people of the reference being changed, as typed.
    people: Option<(usize, String, String)>,
    online: String,
    asked: Option<(String, Answer)>,
    found: Vec<Reference>,
    said: Option<(String, bool)>,
}

/// Margins of a paper's page, in millimetres.
pub(crate) const MARGIN: f64 = 25.4;

/// A document's text worked out: each block's words with its citations and cross references
/// written out (as marks), what numbers it, and the list of references.
#[derive(Default)]
pub(crate) struct Written {
    pub text: Vec<String>,
    /// `Figure 1`, `Table 2`, `(3)`, `2.1`: empty for what has none.
    pub number: Vec<String>,
    pub list: Vec<(Option<String>, String)>,
}

/// Who the text is written for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum For {
    /// The page and the PDF.
    Print,
    /// Word: cross references as its fields; citations as EndNote's own when asked.
    Word,
}

/// Headings that take no number.
fn unnumbered(t: &str) -> bool {
    let t = t.trim().to_lowercase();
    [
        "abstract",
        "reference",
        "bibliography",
        "acknowledg",
        "funding",
        "data availability",
        "code availability",
        "author contribution",
        "credit author",
        "conflict",
        "declaration",
        "competing",
        "appendix",
        "supplementary",
        "keywords",
        "ឯកសារយោង",
        "សង្ខិត្តន័យ",
        "មូលន័យសង្ខេប",
        "ពាក្យគន្លឹះ",
        "សេចក្តីថ្លែងអំណរគុណ",
    ]
    .iter()
    .any(|w| t.starts_with(w))
}

fn figure_word(s: Style) -> &'static str {
    match s {
        Style::Elsevier | Style::Ieee | Style::Nature => "Fig.",
        _ => "Figure",
    }
}

/// What a cross reference to a block calls it by: `fig:a1`.
pub(crate) fn cross_key(b: &Block) -> Option<String> {
    if b.tag.is_empty() {
        return None;
    }
    let kind = match b.kind {
        Kind::Map | Kind::Chart => "fig",
        Kind::Table => "tab",
        Kind::Equation => "eq",
        Kind::Heading => "sec",
        _ => return None,
    };
    Some(format!("{kind}:{}", b.tag))
}

/// The bookmark a block has in Word.
pub(crate) fn bookmark(key: &str) -> String {
    format!("_Ref_{}", key.replace(':', "_"))
}

/// Works out a paper's text and numbers.
pub(crate) fn written(p: &Paper, blocks: &[Block], to: For) -> Written {
    let (mut fig, mut tab, mut eq, mut h1, mut h2) = (0, 0, 0, 0, 0);
    let number: Vec<String> = blocks
        .iter()
        .map(|b| match b.kind {
            Kind::Map | Kind::Chart => {
                fig += 1;
                format!("{} {fig}", figure_word(p.style))
            }
            Kind::Table => {
                tab += 1;
                format!("Table {tab}")
            }
            Kind::Equation => {
                eq += 1;
                format!("({eq})")
            }
            Kind::Heading if p.numbered && !unnumbered(&b.text) => {
                if b.level <= 1 {
                    (h1, h2) = (h1 + 1, 0);
                    format!("{h1}")
                } else {
                    h2 += 1;
                    format!("{h1}.{h2}")
                }
            }
            _ => String::new(),
        })
        .collect();
    let said: std::collections::HashMap<String, String> = blocks
        .iter()
        .zip(&number)
        .filter_map(|(b, n)| {
            let key = cross_key(b)?;
            // (Not parted at the line's end.)
            let (before, words) = match b.kind {
                Kind::Equation => ("Eq.\u{a0}", n.clone()),
                Kind::Heading if n.is_empty() => return Some((key, format!("“{}”", b.text.trim()))),
                Kind::Heading => ("Section\u{a0}", n.clone()),
                _ => ("", n.replace(' ', "\u{a0}")),
            };
            let words = if to == For::Word { format!("{FIELD}{}{FIELD_TEXT}{words}{FIELD_END}", bookmark(&key)) } else { words };
            Some((key, format!("{before}{words}")))
        })
        .collect();
    let cross = |k: &str| said.get(k).cloned();
    let typed: Vec<String> = blocks
        .iter()
        .map(|b| match b.kind {
            Kind::Equation | Kind::Layout | Kind::PageBreak => String::new(),
            _ => markup::read(&b.text),
        })
        .collect();
    let citer = Citer::new(p.style, &p.refs, typed.iter().map(String::as_str), p.all);
    let raw = to == For::Word && p.endnote;
    let text = typed.iter().map(|t| if raw { endnote(&p.refs, t, &cross) } else { citer.write(t, &cross) }).collect();
    Written { text, number, list: if raw { Vec::new() } else { citer.list() } }
}

/// `t` with its citations as EndNote writes its own before it formats them: `{Yam, 2024 #12}`.
fn endnote(refs: &[Reference], t: &str, cross: &dyn Fn(&str) -> Option<String>) -> String {
    let find = |k: &str| refs.iter().find(|r| r.key.to_lowercase() == k.to_lowercase());
    let one = |r: &Reference, note: &str, year_only: bool| {
        let who = r.authors.first().or(r.editors.first()).map_or(r.title.as_str(), |n| n.family.as_str());
        let number = if r.record > 0 { format!(" #{}", r.record) } else { String::new() };
        let page = note.trim_start_matches(['p', '.', ' ']);
        let page = if page.is_empty() { String::new() } else { format!("@{page}") };
        format!("{}, {}{number}{page}", if year_only { "" } else { who }, r.year)
    };
    let mut out = String::new();
    for p in pieces(t) {
        match p {
            Piece::Text(s) => out.push_str(&s),
            Piece::Bare(k) => match (cross(&k).filter(|_| is_cross(&k)), find(&k)) {
                (Some(w), _) => out.push_str(&w),
                (None, Some(r)) => {
                    let who = r.authors.first().map_or("", |n| n.family.as_str());
                    out.push_str(&format!("{who} {{{}}}", one(r, "", true)));
                }
                (None, None) => out.push_str(&format!("@{k}")),
            },
            Piece::Group(g, typed) => {
                if g.iter().all(|c| is_cross(&c.key)) {
                    let words: Vec<String> = g.iter().map(|c| cross(&c.key).unwrap_or_else(|| format!("?{}", c.key))).collect();
                    out.push_str(&words.join(", "));
                    continue;
                }
                let cites: Vec<String> = g.iter().filter_map(|c| Some(one(find(&c.key)?, &c.note, c.year_only))).collect();
                if cites.is_empty() { out.push_str(&typed) } else { out.push_str(&format!("{{{}}}", cites.join("; "))) }
            }
        }
    }
    out
}

/// A figure's or table's caption, its number in bold.
pub(crate) fn caption(number: &str, text: &str) -> String {
    let n = number.replace(' ', "\u{a0}");
    if text.trim().is_empty() { format!("{BOLD}{n}.{BOLD}") } else { format!("{BOLD}{n}.{BOLD} {}", text.trim()) }
}

/// Which of a table's columns are numbers, and each one's share of the width by what it holds.
pub(crate) fn columns(head: &[String], rows: &[Vec<String>]) -> (Vec<bool>, Vec<f64>) {
    let n = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let cell = |r: &Vec<String>, c: usize| r.get(c).map(|t| t.trim().to_string()).unwrap_or_default();
    let number = |t: &str| rustgis_engine::cmd::fromtable::number(t.trim_end_matches('%')).is_some();
    let right = (0..n)
        .map(|c| {
            let all: Vec<String> = rows.iter().map(|r| cell(r, c)).filter(|t| !t.is_empty() && t != "–" && t != "-").collect();
            !all.is_empty() && all.iter().all(|t| number(t))
        })
        .collect();
    let shares = (0..n)
        .map(|c| {
            let words = |t: &str| t.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0);
            // A long text is wrapped, but no word of it is broken.
            let wide = rows.iter().take(200).map(|r| cell(r, c).chars().count().min(34).max(words(&cell(r, c)))).max().unwrap_or(0);
            let named = head.get(c).map_or(0, |h| h.chars().count().min(18).max(words(h) + 1));
            wide.max(named).max(4) as f64 + 1.5
        })
        .collect();
    (right, shares)
}

/// Numbers in a table cell as papers write them: a minus sign, not a hyphen.
pub(crate) fn cell_text(t: &str) -> String {
    let t = t.trim();
    match t.strip_prefix('-') {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit() || c == '.') => format!("−{rest}"),
        _ => t.to_string(),
    }
}

/// A paper as the report renderer draws it.
pub(crate) fn to_doc(app: &mut RustGisApp, blocks: &[Block], title: String, (width, height): (f64, f64)) -> RDoc {
    let p = app.ui.document.paper_look.clone();
    let w = written(&p, blocks, For::Print);
    let mut out: Vec<RBlock> = Vec::new();
    let body = Rich { pt: p.pt, spacing: p.spacing, align: 3, after: 1.6 * f64::from(p.pt) / 10.0, ..Rich::default() };
    let small = Rich { pt: p.pt - 2.0, spacing: 1.0, ..body.clone() };
    let warn = |e: String| RBlock::Rich(Rich { text: format!("⚠ {e}"), ..small.clone() });
    for (i, b) in blocks.iter().enumerate() {
        let text = w.text.get(i).cloned().unwrap_or_default();
        let number = w.number.get(i).map_or("", String::as_str);
        let said = |r: Rich| -> RBlock {
            // A look of its own over the paper's.
            let l = &b.look;
            let mut r = r;
            if l.size > 0.0 {
                r.pt = l.size;
            }
            if l.align > 0 {
                r.align = if l.align == 4 { 0 } else { l.align };
            }
            if let Some(c) = l.color {
                r.color = rustgis_engine::map::Rgba::rgb(c[0], c[1], c[2]);
            }
            let m = [(l.bold, BOLD), (l.italic, ITALIC)].iter().filter(|m| m.0).map(|m| m.1).collect::<String>();
            r.text = format!("{m}{}{m}", r.text);
            RBlock::Rich(r)
        };
        let under = |out: &mut Vec<RBlock>| out.push(RBlock::Rich(Rich { text: caption(number, &text), after: 5.0, ..small.clone() }));
        match b.kind {
            Kind::Title => out.push(said(Rich {
                text: format!("{BOLD}{text}{BOLD}"),
                pt: p.pt + 5.0,
                spacing: 1.05,
                align: 1,
                after: 5.0,
                ..body.clone()
            })),
            Kind::Authors => {
                // The names, then where they are from.
                let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
                let after = if rest.trim().is_empty() { 6.0 } else { 1.5 };
                out.push(said(Rich { text: first.to_string(), spacing: 1.1, align: 1, after, ..body.clone() }));
                if !rest.trim().is_empty() {
                    out.push(RBlock::Rich(Rich { text: rest.to_string(), align: 1, after: 6.0, ..small.clone() }));
                }
            }
            Kind::Abstract => {
                out.push(RBlock::Rich(Rich {
                    text: format!("{BOLD}Abstract{BOLD}"),
                    keep: true,
                    after: 1.0,
                    spacing: 1.1,
                    align: 0,
                    ..body.clone()
                }));
                out.push(said(Rich { text, ..body.clone() }));
            }
            Kind::Keywords => out.push(said(Rich { text: format!("{BOLD}Keywords:{BOLD} {text}"), align: 0, after: 5.0, ..body.clone() })),
            Kind::Heading => {
                let mark = if b.level <= 1 { format!("{BOLD}") } else { format!("{BOLD}{ITALIC}") };
                let back: String = mark.chars().rev().collect();
                let n = if number.is_empty() { String::new() } else { format!("{number}.\u{a0}") };
                out.push(said(Rich {
                    text: format!("{mark}{n}{text}{back}"),
                    pt: p.pt + if b.level <= 1 { 1.0 } else { 0.0 },
                    spacing: 1.1,
                    align: 0,
                    before: 3.5,
                    keep: true,
                    ..body.clone()
                }));
            }
            Kind::Text => out.push(said(Rich { text, ..body.clone() })),
            Kind::Bullets | Kind::Numbered => {
                let items: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
                let n = items.len();
                for (k, l) in items.into_iter().enumerate() {
                    let label = if b.kind == Kind::Bullets { "•".to_string() } else { format!("{}.", k + 1) };
                    let after = if k + 1 == n { body.after } else { 0.6 };
                    out.push(RBlock::Rich(Rich { text: l.trim().to_string(), label, left: 10.0, after, ..body.clone() }));
                }
            }
            Kind::Summary => match document::narrative(app, b) {
                Ok(t) => out.push(said(Rich { text: t, ..body.clone() })),
                Err(e) => out.push(warn(e)),
            },
            Kind::Stats => match document::stats_lines(app, b) {
                Ok(l) => out.push(RBlock::Rich(Rich { text: l.join("\n"), align: 0, ..body.clone() })),
                Err(e) => out.push(warn(e)),
            },
            Kind::Table => {
                out.push(RBlock::Rich(Rich {
                    text: caption(number, &text),
                    keep: true,
                    before: 2.0,
                    after: 1.5,
                    align: 0,
                    ..small.clone()
                }));
                match document::table_rows(app, b) {
                    Ok((head, rows)) => {
                        let (right, shares) = columns(&head, &rows);
                        let n = rows.len();
                        let row = |cells: Vec<String>, head: bool, last: bool| {
                            let mut cells: Vec<String> = cells.iter().map(|c| cell_text(c)).collect();
                            cells.resize(right.len(), String::new());
                            let (right, shares) = (right.clone(), shares.clone());
                            RBlock::Ruled(Ruled { cells, shares, right, head, last, pt: (p.pt - 2.0).max(7.0) })
                        };
                        out.push(row(head, true, n == 0));
                        out.extend(rows.into_iter().enumerate().map(|(k, r)| row(r, false, k + 1 == n)));
                    }
                    Err(e) => out.push(warn(e)),
                }
            }
            Kind::Chart | Kind::Map => match document::part(app, b, width - 2.0 * MARGIN) {
                Some(Part::Picture(..)) if b.kind == Kind::Map => {
                    out.push(RBlock::Figure { image: b.image.clone(), width: b.size.0, height: b.size.1, wide: b.wide });
                    under(&mut out);
                }
                Some(Part::Picture(png, pw, ph)) => {
                    let image = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png);
                    let (pw, ph) = ((pw * 10.0) as u32, (ph * 10.0) as u32);
                    out.push(RBlock::Figure { image, width: pw, height: ph, wide: b.wide });
                    under(&mut out);
                }
                Some(Part::Missing(e)) => out.push(warn(e)),
                _ => {}
            },
            Kind::Equation => out.push(RBlock::Equation { typed: b.text.clone(), number: number.to_string(), pt: p.pt }),
            Kind::References => {
                let head = if text.trim().is_empty() { "References".to_string() } else { text };
                out.push(RBlock::Rich(Rich {
                    text: format!("{BOLD}{head}{BOLD}"),
                    pt: p.pt + 1.0,
                    spacing: 1.1,
                    align: 0,
                    before: 3.5,
                    keep: true,
                    ..body.clone()
                }));
                for (label, entry) in &w.list {
                    let one = Rich {
                        text: entry.clone(),
                        pt: p.pt - 1.0,
                        spacing: p.spacing.min(1.15),
                        align: 0,
                        left: 10.0,
                        after: 1.2,
                        ..body.clone()
                    };
                    out.push(RBlock::Rich(match label {
                        Some(l) => Rich { label: l.clone(), ..one },
                        None => Rich { first: -10.0, ..one },
                    }));
                }
                if w.list.is_empty() {
                    out.push(warn(tl!("No reference is cited yet.").to_string()));
                }
            }
            Kind::Layout => match app.session.project.layouts.iter().position(|l| l.name == b.layout) {
                Some(i) => out.push(RBlock::Layout(i)),
                None => out.push(warn(tl!("Pick a layout.").to_string())),
            },
            Kind::PageBreak => out.push(RBlock::PageBreak),
        }
    }
    RDoc { title, width, height, blocks: out, paper: Some(PaperLook { margin: MARGIN, line_numbers: p.line_numbers }) }
}

/// A chart of names and values as a paper has it: a PNG and its size.
pub(crate) fn bars_picture(b: &Block, bars: &[(String, f64)], measured: &str) -> Result<(Vec<u8>, f64, f64), String> {
    let rows: Vec<Value> = bars.iter().map(|(n, v)| json!([n, v.to_string()])).collect();
    let by = if b.group.is_empty() { "Name" } else { b.group.as_str() };
    let table = json!({"name": "Chart", "heads": [by, "Value"], "rows": rows});
    let spec =
        json!({"kind": "bar", "x": by, "value": "Value", "statistic": "sum", "most": 50, "paper": true, "xName": measured, "yName": by});
    let layer = rustgis_engine::map::Layer::new(0, rustgis_engine::cmd::chart::table_data(&table)?);
    let spec = rustgis_engine::cmd::chart::spec_of(&spec)?;
    let (w, h) = (450.0f32, (60.0 + 17.0 * bars.len() as f32).clamp(130.0, 560.0));
    let (pm, _) = rustgis_engine::render::plots::picture(&layer, &spec, w, h, 4.0)?;
    let mm = |pt: f32| f64::from(pt) * 25.4 / 72.0;
    Ok((pm.encode_png().map_err(|e| e.to_string())?, mm(w), mm(h)))
}

/// Something a reviewer or an editor would send the paper back for, and the block it is in.
pub(crate) struct Fault {
    pub text: String,
    pub block: Option<usize>,
    /// Must be put right; else worth a look.
    pub grave: bool,
}

/// Looks a paper over.
pub(crate) fn check(app: &RustGisApp) -> Vec<Fault> {
    let st = &app.ui.document;
    let (p, blocks) = (&st.paper_look, &st.blocks);
    let mut out = Vec::new();
    let mut say = |text: String, block: Option<usize>, grave: bool| out.push(Fault { text, block, grave });
    let fmt = crate::i18n::fmt;
    let all: String = blocks.iter().filter(|b| b.kind != Kind::Equation).map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n");
    let citer = Citer::new(p.style, &p.refs, blocks.iter().filter(|b| b.kind != Kind::Equation).map(|b| b.text.as_str()), false);
    for k in &citer.missing {
        say(fmt("[@{key}] is cited but isn't among the references", &[("key", k)]), None, true);
    }
    for r in citer.cited() {
        let lacks = r.lacks();
        if !lacks.is_empty() {
            let list: Vec<&str> = lacks.iter().map(|l| tl!(l)).collect();
            say(fmt("{key} lacks: {list}", &[("key", &r.key), ("list", &list.join(", "))]), None, true);
        } else if r.doi.is_empty() && r.kind == RefKind::Article {
            say(fmt("{key} has no DOI", &[("key", &r.key)]), None, false);
        }
    }
    let list_at = blocks.iter().any(|b| b.kind == Kind::References);
    if !citer.is_empty() && !list_at {
        say(tl!("Works are cited, but there is no list of references: Insert, References").to_string(), None, true);
    }
    for (kind, name) in [
        (Kind::Title, "The paper has no title"),
        (Kind::Authors, "The authors aren't named"),
        (Kind::Abstract, "The paper has no abstract"),
        (Kind::Keywords, "The paper has no keywords"),
    ] {
        if !blocks.iter().any(|b| b.kind == kind && !b.text.trim().is_empty()) {
            say(tl!(name).to_string(), None, false);
        }
    }
    let words = |t: &str| t.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    let written = written(p, blocks, For::Print);
    for (i, b) in blocks.iter().enumerate() {
        let n = written.number.get(i).map_or("", String::as_str);
        let at = Some(i);
        match b.kind {
            Kind::Abstract if words(&b.text) > 250 => {
                say(fmt("The abstract has {n} words: most journals take 250", &[("n", &words(&b.text).to_string())]), at, false);
            }
            Kind::Map | Kind::Chart | Kind::Table => {
                if b.text.trim().is_empty() {
                    say(fmt("{figure} has no caption", &[("figure", n)]), at, true);
                }
                let cited = cross_key(b).is_some_and(|k| all.contains(&format!("@{k}")))
                    || all.contains(&format!("{n} "))
                    || all.contains(&format!("{n})"));
                if !cited {
                    say(fmt("{figure} isn't spoken of in the text: Cross-reference", &[("figure", n)]), at, false);
                }
                if b.kind == Kind::Map && b.size.0 > 0 {
                    let wide = if b.wide > 0.0 { b.wide } else { st.page().0 - 2.0 * MARGIN };
                    let dpi = f64::from(b.size.0) / (wide / 25.4);
                    if dpi < 295.0 {
                        say(
                            fmt(
                                "{figure} prints at {dpi} dots an inch: journals ask for 300",
                                &[("figure", n), ("dpi", &format!("{dpi:.0}"))],
                            ),
                            at,
                            false,
                        );
                    }
                }
            }
            Kind::Equation => {
                if let Err(e) = rustgis_engine::map::equation::read(&b.text) {
                    say(fmt("Equation {n}: {e}", &[("n", n), ("e", &e)]), at, true);
                }
            }
            Kind::Heading if b.text.trim().is_empty() => say(tl!("A heading is empty").to_string(), at, false),
            _ => {}
        }
        for piece in pieces(&b.text) {
            let Piece::Group(g, _) = piece else { continue };
            for c in g.iter().filter(|c| is_cross(&c.key)) {
                if !blocks.iter().any(|b| cross_key(b).as_deref() == Some(&c.key)) {
                    say(tl!("A cross reference is to a figure, table or equation that is gone").to_string(), at, true);
                }
            }
        }
    }
    out.sort_by_key(|f| !f.grave);
    out
}

/// The paper's words, without its captions, tables and references.
fn word_count(app: &RustGisApp) -> usize {
    let texts = app.ui.document.blocks.iter().filter(|b| matches!(b.kind, Kind::Heading | Kind::Text | Kind::Bullets | Kind::Numbered));
    texts.map(|b| b.text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()).sum()
}

/// A paper to write in: the parts most journals ask for.
pub(crate) fn start(app: &mut RustGisApp) {
    let st = &mut app.ui.document;
    st.paper_look.on = true;
    let head = |t: &str, level: u8| Block { text: t.to_string(), level, ..Block::new(Kind::Heading) };
    let title = if st.title.trim().is_empty() { String::new() } else { st.title.clone() };
    let blocks = vec![
        Block { text: title, ..Block::new(Kind::Title) },
        Block::new(Kind::Authors),
        Block::new(Kind::Abstract),
        Block::new(Kind::Keywords),
        head("Introduction", 1),
        Block::new(Kind::Text),
        head("Materials and methods", 1),
        head("Study area", 2),
        Block::new(Kind::Text),
        head("Data", 2),
        Block::new(Kind::Text),
        head("Methods", 2),
        Block::new(Kind::Text),
        head("Results", 1),
        Block::new(Kind::Text),
        head("Discussion", 1),
        Block::new(Kind::Text),
        head("Conclusions", 1),
        Block::new(Kind::Text),
        head("Data availability", 1),
        Block::new(Kind::Text),
        head("Acknowledgements", 1),
        Block::new(Kind::Text),
        Block::new(Kind::References),
    ];
    st.blocks.extend(blocks);
    st.focus_block(0);
}

/// Puts `what` (`@key`) in brackets where the cursor was last, or at the end of the text there;
/// beside a citation, into its brackets.
fn put(app: &mut RustGisApp, what: &str) {
    let st = &mut app.ui.document;
    st.paper_look.on = true;
    let (i, line, at) = st.cursor;
    let fits = |b: &Block| document::is_text(b.kind) || matches!(b.kind, Kind::Map | Kind::Table | Kind::Chart);
    let i = Some(i).filter(|i| st.blocks.get(*i).is_some_and(fits)).or_else(|| st.blocks.iter().rposition(|b| b.kind == Kind::Text));
    let Some(i) = i else {
        app.session.notify(tl!("Put the cursor in the text first."), true);
        return;
    };
    let Some(b) = st.blocks.get_mut(i) else { return };
    let mut lines: Vec<String> = if matches!(b.kind, Kind::Bullets | Kind::Numbered) {
        b.text.split('\n').map(str::to_string).collect()
    } else {
        vec![b.text.clone()]
    };
    let line = if line < lines.len() { line } else { 0 };
    let Some(t) = lines.get_mut(line) else { return };
    let c: Vec<char> = t.chars().collect();
    let at = at.min(c.len());
    let (before, after): (String, String) =
        (c.get(..at).unwrap_or_default().iter().collect(), c.get(at..).unwrap_or_default().iter().collect());
    let cross = is_cross(what.trim_start_matches('@'));
    // Just after a citation: one more in its brackets.
    let joined = before
        .strip_suffix(']')
        .filter(|s| !cross && s.rfind('[').is_some_and(|k| s.get(k + 1..).is_some_and(|g| g.starts_with('@') && !is_cross(&g[1..]))));
    let (new, moved) = match joined {
        Some(s) => (format!("{s}; {what}]"), s.chars().count() + what.chars().count() + 3),
        None => {
            let gap = if before.is_empty() || before.ends_with([' ', '(', '\u{a0}']) { "" } else { " " };
            let s = format!("{before}{gap}[{what}]");
            let n = s.chars().count();
            (s, n)
        }
    };
    *t = format!("{new}{after}");
    b.text = lines.join("\n");
    st.cursor = (i, line, moved);
}

/// The paper's tools in the Document's toolbar: Cite, Cross-reference, and the rest in a menu.
pub(crate) fn toolbar(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("Paper ▾"), |ui| {
        if ui
            .button(tl!("New Research Paper"))
            .on_hover_text(tl!("A title, authors, an abstract, and the sections most journals ask for"))
            .clicked()
        {
            start(app);
            ui.close();
        }
        if ui.button(tl!("References…")).on_hover_text(tl!("From EndNote, Zotero, Mendeley, PubMed or a DOI")).clicked() {
            app.ui.document.panel.open = true;
            ui.close();
        }
        if ui.button(tl!("Check the Paper")).on_hover_text(tl!("What a reviewer or an editor would send it back for")).clicked() {
            app.ui.document.panel.checking = true;
            ui.close();
        }
        ui.separator();
        let p = &mut app.ui.document.paper_look;
        ui.checkbox(&mut p.on, tl!("Set as a paper"));
        ui.add_enabled_ui(p.on, |ui| {
            ui.checkbox(&mut p.numbered, tl!("Number the headings"));
            ui.checkbox(&mut p.line_numbers, tl!("Line numbers"));
            ui.horizontal(|ui| {
                ui.label(tl!("Lines"));
                for (v, t) in [(1.0, "1"), (1.5, "1.5"), (2.0, "2")] {
                    ui.selectable_value(&mut p.spacing, v, t);
                }
                ui.label(tl!("Size"));
                ui.add(egui::DragValue::new(&mut p.pt).range(9.0..=14.0).speed(0.05).max_decimals(1).suffix(" pt"));
            });
            style_box(p, ui);
            ui.checkbox(&mut p.endnote, tl!("Word: EndNote citations")).on_hover_text(tl!(
                "Citations go to Word as {Author, Year #Record}: EndNote formats them there with Update Citations and Bibliography"
            ));
        });
    })
    .response
    .on_hover_text(tl!("Writing for a journal: references, numbers, checks"));
    if !app.ui.document.paper_look.on {
        return;
    }
    let mut cite: Option<String> = None;
    let menu = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::new(tl!("Cite ▾"))
        .config(menu)
        .ui(ui, |ui| {
            let st = &mut app.ui.document;
            if st.paper_look.refs.is_empty() {
                ui.label(RichText::new(tl!("There are no references yet.")).weak());
                if ui.button(tl!("References…")).clicked() {
                    st.panel.open = true;
                    ui.close();
                }
                return;
            }
            let r = ui.add(egui::TextEdit::singleline(&mut st.panel.search).hint_text(tl!("Author, year or title")).desired_width(260.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Search the references")));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for r in found(&st.paper_look.refs, &st.panel.search).into_iter().take(60) {
                    let Some(r) = st.paper_look.refs.get(r) else { continue };
                    if ui.add(egui::Button::new(short(r)).frame(false).truncate()).on_hover_text(&r.title).clicked() {
                        cite = Some(format!("@{}", r.key));
                    }
                }
            });
        })
        .0
        .on_hover_text(tl!("Cite a work where the cursor is"));
    let mut cross = None;
    ui.menu_button(tl!("Cross-reference ▾"), |ui| {
        let w = written(&app.ui.document.paper_look, &app.ui.document.blocks, For::Print);
        let mut any = false;
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (i, b) in app.ui.document.blocks.iter().enumerate() {
                let n = w.number.get(i).map_or("", String::as_str);
                if n.is_empty() {
                    continue;
                }
                any = true;
                let words: String = b.text.chars().take(40).collect();
                let label = match b.kind {
                    Kind::Equation => format!("Eq. {n}  {words}"),
                    Kind::Heading => format!("{n}  {words}"),
                    _ => format!("{n}. {words}"),
                };
                if ui.add(egui::Button::new(label).frame(false)).clicked() {
                    cross = Some(i);
                    ui.close();
                }
            }
        });
        if !any {
            ui.label(RichText::new(tl!("Figures, tables, equations and sections are listed here.")).small().weak());
        }
    })
    .response
    .on_hover_text(tl!("Speak of a figure, table, equation or section: its number follows as they move"));
    if let Some(k) = cite {
        put(app, &k);
    }
    if let Some(i) = cross {
        let taken: Vec<String> = app.ui.document.blocks.iter().map(|b| b.tag.clone()).collect();
        if let Some(b) = app.ui.document.blocks.get_mut(i) {
            if b.tag.is_empty() {
                b.tag = (1..).map(|n| format!("r{n}")).find(|t| !taken.contains(t)).unwrap_or_default();
            }
            if let Some(k) = cross_key(b) {
                put(app, &format!("@{k}"));
            }
        }
    }
}

fn style_box(p: &mut Paper, ui: &mut Ui) {
    let r = egui::ComboBox::from_id_salt("paper_style").width(190.0).selected_text(p.style.label()).show_ui(ui, |ui| {
        for s in Style::ALL {
            ui.selectable_value(&mut p.style, s, s.label());
        }
    });
    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Citation style")));
    r.response.on_hover_text(tl!("How works are cited and listed"));
}

/// `Yam et al. 2024. Title`.
fn short(r: &Reference) -> String {
    let who = match r.authors.as_slice() {
        [] => String::new(),
        [a] => a.family.clone(),
        [a, b] => format!("{} & {}", a.family, b.family),
        [a, ..] => format!("{} et al.", a.family),
    };
    format!("{who} {}. {}", r.year, r.title).trim().to_string()
}

/// The references a search finds, by all its words.
fn found(refs: &[Reference], search: &str) -> Vec<usize> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let fits = |r: &Reference| {
        let names: String = r.authors.iter().map(|n| n.family.as_str()).collect::<Vec<_>>().join(" ");
        let all = format!("{names} {} {} {} {}", r.year, r.title, r.container, r.key).to_lowercase();
        words.iter().all(|w| all.contains(w))
    };
    refs.iter().enumerate().filter(|(_, r)| words.is_empty() || fits(r)).map(|(i, _)| i).collect()
}

/// Adds references read from a file or a paste, saying how many.
fn take(app: &mut RustGisApp, text: &str) {
    match citation::read::any(text) {
        Ok(new) => added(app, new),
        Err(e) => app.ui.document.panel.said = Some((e, true)),
    }
}

fn added(app: &mut RustGisApp, new: Vec<Reference>) {
    let p = &mut app.ui.document.paper_look;
    p.on = true;
    let (n, there) = citation::add(&mut p.refs, new);
    let mut said = crate::i18n::fmt("{n} references added", &[("n", &n.to_string())]);
    if there > 0 {
        said = format!("{said}, {}", crate::i18n::fmt("{n} were here already", &[("n", &there.to_string())]));
    }
    app.ui.document.panel.said = Some((said, false));
}

/// A file picked: references, or a picture for a figure.
pub(crate) fn picked(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    let image = bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    if !image {
        let low = name.to_lowercase();
        // (A `.txt` may be either: references say so.)
        if rustgis_engine::data::textdoc::is_document(&low)
            || (low.ends_with(".txt") && citation::read::any(&String::from_utf8_lossy(bytes)).is_err())
        {
            return crate::docread::open(app, name.rsplit(['/', '\\']).next().unwrap_or(name), bytes);
        }
        let text = String::from_utf8_lossy(bytes).into_owned();
        take(app, &text);
        return;
    }
    let Ok(im) = image::load_from_memory(bytes) else {
        app.session.notify(crate::i18n::fmt("{name} can't be read as a picture.", &[("name", name)]), true);
        return;
    };
    let png = if bytes.starts_with(b"\x89PNG") {
        bytes.to_vec()
    } else {
        let mut out = std::io::Cursor::new(Vec::new());
        if im.write_to(&mut out, image::ImageFormat::Png).is_err() {
            return;
        }
        out.into_inner()
    };
    let b = Block {
        image: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png),
        size: (im.width(), im.height()),
        map: document::FILE_SOURCE.into(),
        ..Block::new(Kind::Map)
    };
    let st = &mut app.ui.document;
    let at = st.after_cursor();
    st.blocks.insert(at, b);
}

fn pick(app: &mut RustGisApp, purpose: &str) {
    if let Some(open) = &app.services.open_async {
        open(purpose);
        return;
    }
    let (kinds, what): (&[&str], &str) =
        if purpose == "figure" { (&["png", "jpg", "jpeg"], tl!("Pictures")) } else { (&citation::read::EXTENSIONS, tl!("References")) };
    if let Some(path) = crate::dialogs::pick_open(kinds, what) {
        match std::fs::read(&path) {
            Ok(bytes) => picked(app, &path, &bytes),
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// Picks a picture file for a new figure.
pub(crate) fn pick_figure(app: &mut RustGisApp) {
    pick(app, "figure");
}

/// Asks Crossref: a DOI's work, or those a title or a name finds.
fn look_up(app: &mut RustGisApp) {
    let panel = &mut app.ui.document.panel;
    let q = panel.online.trim().to_string();
    if q.is_empty() {
        return;
    }
    panel.found.clear();
    panel.said = None;
    let url = match citation::doi_of(&q) {
        Some(doi) => format!("https://api.crossref.org/works/{}", encoded(&doi)),
        None => format!("https://api.crossref.org/works?rows=8&query.bibliographic={}", encoded(&q)),
    };
    let slot = Answer::default();
    let land = slot.clone();
    cache::download(&url, Box::new(move |r| *land.lock().unwrap_or_else(|e| e.into_inner()) = Some(r)));
    panel.asked = Some((q, slot));
}

fn encoded(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'/') { (b as char).to_string() } else { format!("%{b:02X}") }
        })
        .collect()
}

fn landed(app: &mut RustGisApp) {
    let Some((q, slot)) = &app.ui.document.panel.asked else { return };
    let Some(answer) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let one = citation::doi_of(q).is_some();
    let read = answer.and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()));
    let panel = &mut app.ui.document.panel;
    panel.asked = None;
    match read {
        Ok(v) if one => match Reference::from_crossref(&v["message"]) {
            Some(r) => {
                panel.online.clear();
                added(app, vec![r]);
            }
            None => panel.said = Some((tl!("Nothing was found.").to_string(), true)),
        },
        Ok(v) => {
            panel.found = v["message"]["items"].as_array().into_iter().flatten().filter_map(Reference::from_crossref).collect();
            if panel.found.is_empty() {
                panel.said = Some((tl!("Nothing was found.").to_string(), true));
            }
        }
        Err(e) => panel.said = Some((crate::i18n::fmt("Crossref didn't answer: {e}", &[("e", &e)]), true)),
    }
}

/// The References and Check windows, over the Document.
pub(crate) fn windows(app: &mut RustGisApp, ui: &mut Ui) {
    landed(app);
    if app.ui.document.panel.asked.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let ctx = ui.ctx().clone();
    let mut open = app.ui.document.panel.open;
    egui::Window::new(tl!("References"))
        .id(egui::Id::unique("paper_references"))
        .open(&mut open)
        .default_width(430.0)
        .default_height(460.0)
        .default_pos(ui.max_rect().right_top() + vec2(-460.0, 90.0))
        .show(&ctx, |ui| {
            references(app, ui);
        });
    app.ui.document.panel.open &= open;
    let mut open = app.ui.document.panel.checking;
    egui::Window::new(tl!("Check the Paper"))
        .id(egui::Id::unique("paper_check"))
        .open(&mut open)
        .default_width(380.0)
        .default_pos(ui.max_rect().right_top() + vec2(-410.0, 90.0))
        .show(&ctx, |ui| {
            let faults = check(app);
            let words = word_count(app);
            ui.label(crate::i18n::fmt(
                "{n} words, {r} works cited",
                &[
                    ("n", &words.to_string()),
                    ("r", &{
                        let st = &app.ui.document;
                        Citer::new(st.paper_look.style, &st.paper_look.refs, st.blocks.iter().map(|b| b.text.as_str()), false)
                            .len()
                            .to_string()
                    }),
                ],
            ));
            if faults.is_empty() {
                ui.label(RichText::new(tl!("✔ Nothing to put right was found.")).color(Color32::from_rgb(0x2E, 0x7D, 0x32)));
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for f in faults {
                    let (sign, color) =
                        if f.grave { ("✖", Color32::from_rgb(0xC6, 0x28, 0x28)) } else { ("•", Color32::from_rgb(0xB2, 0x6A, 0x00)) };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(sign).color(color));
                        match f.block {
                            Some(i) => {
                                if ui
                                    .add(egui::Label::new(&f.text).sense(egui::Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    app.ui.document.go_to(i);
                                }
                            }
                            None => {
                                ui.label(&f.text);
                            }
                        }
                    });
                }
            });
        });
    app.ui.document.panel.checking &= open;
}

fn references(app: &mut RustGisApp, ui: &mut Ui) {
    ui.spacing_mut().button_padding = vec2(6.0, 2.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Import…")).on_hover_text(tl!("EndNote (XML, .enw), RIS (Zotero, Mendeley), BibTeX, PubMed (.nbib)")).clicked() {
            pick(app, "references");
        }
        let panel = &mut app.ui.document.panel;
        if ui.button(tl!("Paste")).on_hover_text(tl!("RIS, BibTeX or EndNote text copied from a journal's page")).clicked() {
            panel.paste = if panel.paste.is_none() { Some(String::new()) } else { None };
        }
        if ui.button(tl!("New")).clicked() {
            let st = &mut app.ui.document;
            st.paper_look.on = true;
            let n = st.paper_look.refs.len();
            st.paper_look.refs.push(Reference {
                key: format!("Reference{}", n + 1),
                title: tl!("Title").to_string(),
                ..Reference::default()
            });
            (st.panel.editing, st.panel.people) = (Some(n), None);
        }
        ui.menu_button(tl!("Export ▾"), |ui| {
            for (label, ext) in [("RIS (EndNote, Zotero, Mendeley)", "ris"), ("BibTeX (LaTeX)", "bib")] {
                if ui.button(label).clicked() {
                    let refs = &app.ui.document.paper_look.refs;
                    let text = if ext == "ris" { citation::write::ris(refs) } else { citation::write::bibtex(refs) };
                    document::save(app, &format!("References.{ext}"), ext, label, text.into_bytes());
                    ui.close();
                }
            }
        });
        style_box(&mut app.ui.document.paper_look, ui);
        ui.checkbox(&mut app.ui.document.paper_look.all, tl!("List all")).on_hover_text(tl!("Also those the text doesn't cite"));
    });
    let mut read = None;
    if let Some(t) = &mut app.ui.document.panel.paste {
        ui.add(egui::TextEdit::multiline(t).hint_text("TY  - JOUR…  @article{…").desired_rows(4).desired_width(f32::INFINITY));
        if ui.button(tl!("Add These")).clicked() {
            read = Some(t.clone());
        }
    }
    if let Some(t) = read {
        app.ui.document.panel.paste = None;
        take(app, &t);
    }
    ui.horizontal(|ui| {
        let panel = &mut app.ui.document.panel;
        let r = ui.add(
            egui::TextEdit::singleline(&mut panel.online)
                .hint_text(tl!("Find online: a DOI, or a title"))
                .desired_width(ui.available_width() - 60.0),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Find online")));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if panel.asked.is_some() {
            ui.spinner();
        } else if ui.button(tl!("Find")).on_hover_text(tl!("Asks Crossref, where journals register their articles")).clicked() || enter {
            look_up(app);
        }
    });
    if let Some((t, bad)) = &app.ui.document.panel.said {
        let c = if *bad { Color32::from_rgb(0xC6, 0x28, 0x28) } else { Color32::from_rgb(0x2E, 0x7D, 0x32) };
        ui.label(RichText::new(t).small().color(c));
    }
    let mut new = None;
    for (k, r) in app.ui.document.panel.found.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.small_button("+").on_hover_text(tl!("Add")).clicked() {
                new = Some(k);
            }
            ui.add(egui::Label::new(RichText::new(format!("{} ({})", short(r), r.container)).small()).truncate()).on_hover_text(&r.title);
        });
    }
    if let Some(k) = new {
        let r = app.ui.document.panel.found.remove(k);
        added(app, vec![r]);
    }
    ui.separator();
    if let Some(i) = app.ui.document.panel.editing {
        edit(app, ui, i);
        return;
    }
    let refs = &app.ui.document.paper_look.refs;
    if refs.is_empty() {
        ui.label(RichText::new(tl!("In EndNote: File, Export, as XML or RIS. In Zotero: Export Library, as RIS.")).weak());
        return;
    }
    let r = ui.add(
        egui::TextEdit::singleline(&mut app.ui.document.panel.search).hint_text(tl!("Author, year or title")).desired_width(f32::INFINITY),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Search the references")));
    let list = found(&app.ui.document.paper_look.refs, &app.ui.document.panel.search);
    let (mut cite, mut remove) = (None, None);
    egui::ScrollArea::vertical().auto_shrink([false, true]).show_rows(ui, 20.0, list.len(), |ui, rows| {
        for i in rows.filter_map(|k| list.get(k)) {
            let Some(r) = app.ui.document.paper_look.refs.get(*i) else { continue };
            ui.horizontal(|ui| {
                if ui.small_button(tl!("Cite")).on_hover_text(format!("[@{}]", r.key)).clicked() {
                    cite = Some(format!("@{}", r.key));
                }
                if ui.small_button("✏").on_hover_text(tl!("Change")).clicked() {
                    app.ui.document.panel.editing = Some(*i);
                }
                if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                    remove = Some(*i);
                }
                let lacks = r.lacks();
                let mut t = RichText::new(short(r));
                if !lacks.is_empty() {
                    t = t.color(Color32::from_rgb(0xB2, 0x6A, 0x00));
                }
                let list: Vec<&str> = lacks.iter().map(|l| tl!(l)).collect();
                let tip = if list.is_empty() {
                    r.title.clone()
                } else {
                    crate::i18n::fmt("{key} lacks: {list}", &[("key", &r.key), ("list", &list.join(", "))])
                };
                ui.add(egui::Label::new(t).truncate()).on_hover_text(tip);
            });
        }
    });
    if let Some(k) = cite {
        put(app, &k);
    }
    if let Some(i) = remove {
        app.ui.document.paper_look.refs.remove(i);
    }
}

/// A reference's fields, to fill in or put right.
fn edit(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let st = &mut app.ui.document;
    let Some(r) = st.paper_look.refs.get_mut(i) else {
        st.panel.editing = None;
        return;
    };
    let listed = |v: &[Name]| v.iter().map(Name::list).collect::<Vec<_>>().join("\n");
    if st.panel.people.as_ref().is_none_or(|p| p.0 != i) {
        st.panel.people = Some((i, listed(&r.authors), listed(&r.editors)));
    }
    let Some((_, authors, editors)) = &mut st.panel.people else { return };
    let read = |t: &str| t.lines().filter(|l| !l.trim().is_empty()).map(Name::listed).collect::<Vec<_>>();
    let old = r.key.clone();
    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("paper_reference").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label(tl!("Kind"));
            egui::ComboBox::from_id_salt("paper_kind").selected_text(tl!(r.kind.label())).show_ui(ui, |ui| {
                for k in RefKind::ALL {
                    ui.selectable_value(&mut r.kind, k, tl!(k.label()));
                }
            });
            ui.end_row();
            ui.label(tl!("Authors"));
            let hint = tl!("Family, Given: one a line");
            if ui.add(egui::TextEdit::multiline(authors).hint_text(hint).desired_rows(2).desired_width(280.0)).changed() {
                r.authors = read(authors);
            }
            ui.end_row();
            let within = match r.kind {
                RefKind::Article => "Journal",
                RefKind::Web => "Site",
                _ => "Book or proceedings",
            };
            let number = match r.kind {
                RefKind::Thesis => "Degree",
                RefKind::Report => "Number",
                _ => "Version",
            };
            let book = !matches!(r.kind, RefKind::Article | RefKind::Web);
            for (name, v, on) in [
                ("Title", &mut r.title, true),
                ("Year", &mut r.year, true),
                (within, &mut r.container, true),
                ("Short name", &mut r.short, r.kind == RefKind::Article),
                ("Volume", &mut r.volume, true),
                ("Issue", &mut r.issue, r.kind == RefKind::Article),
                ("Pages or article number", &mut r.pages, true),
                ("Edition", &mut r.edition, book),
                ("Publisher or university", &mut r.publisher, book),
                ("City", &mut r.place, book),
                (number, &mut r.number, book),
                ("DOI", &mut r.doi, true),
                ("Web address", &mut r.url, true),
                ("Read on", &mut r.accessed, r.kind == RefKind::Web),
                ("Key", &mut r.key, true),
            ] {
                if on {
                    ui.label(tl!(name));
                    let e = ui.add(egui::TextEdit::singleline(v).desired_width(280.0));
                    e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!(name)));
                    ui.end_row();
                }
            }
            if matches!(r.kind, RefKind::Chapter | RefKind::Conference | RefKind::Book) {
                ui.label(tl!("Editors"));
                if ui.add(egui::TextEdit::multiline(editors).desired_rows(1).desired_width(280.0)).changed() {
                    r.editors = read(editors);
                }
                ui.end_row();
            }
        });
        let text = citation::style::entry(st.paper_look.style, r, &r.year.clone());
        ui.label(job(ui, &text, 12.5, ui.visuals().text_color(), 0));
    });
    // What cites it follows its key.
    r.key.retain(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
    let new = r.key.clone();
    if new != old && !new.is_empty() {
        for b in &mut st.blocks {
            b.text = rekeyed(&b.text, &old, &new);
        }
    }
    if ui.button(tl!("Done")).clicked() {
        (st.panel.editing, st.panel.people) = (None, None);
    }
}

/// `t` with the works cited as `old` cited as `new`.
fn rekeyed(t: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    let at = format!("@{old}");
    while let Some(i) = rest.find(&at) {
        let (a, b) = rest.split_at(i);
        let b = b.get(at.len()..).unwrap_or_default();
        out.push_str(a);
        let whole = !b.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-'));
        out.push_str(&if whole { format!("@{new}") } else { at.clone() });
        rest = b;
    }
    out.push_str(rest);
    out
}

/// The faces a paper is written in on the page, set the first time they are asked for: regular,
/// bold and italic; none while they are on their way.
pub(crate) fn face(ctx: &egui::Context, bold: bool, italic: bool) -> (egui::FontFamily, bool) {
    let i = if bold { 1 } else { usize::from(italic) * 2 };
    let (name, bytes) = rustgis_engine::render::fonts::PAPER_FONTS[i];
    match crate::labelfonts::own(ctx, name, bytes) {
        // (Bold and italic: the bold leans.)
        Some(f) => (f, bold && italic),
        None => (egui::FontFamily::Proportional, italic),
    }
}

/// Marked text laid out to be shown, `px` high.
pub(crate) fn job(ui: &Ui, t: &str, px: f32, color: Color32, align: u8) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (s, l) in markup::spans(t) {
        let (family, lean) = face(ui.ctx(), l.bold, l.italic);
        let raised = l.sup || l.sub;
        let size = if raised { px * 0.68 } else { px };
        job.append(
            &s,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::new(size, family),
                color,
                italics: lean,
                valign: if l.sup { egui::Align::TOP } else { egui::Align::BOTTOM },
                ..Default::default()
            },
        );
    }
    job.wrap.max_width = ui.available_width();
    match align {
        1 => job.halign = egui::Align::Center,
        2 => job.halign = egui::Align::RIGHT,
        3 => job.justify = true,
        _ => {}
    }
    job
}

/// A line of set text: where it begins and ends (bytes), the places in it a gap may grow (each with
/// whether after a space) and the room left.
type Line = (usize, usize, Vec<(usize, bool)>, f32);

/// Where the lines of `job`, `width` wide, begin and end. Kept, as every paragraph of a long
/// document is asked for as it is shown.
fn parted(ctx: &egui::Context, job: &egui::text::LayoutJob, khmer: &[usize], width: f32) -> std::rc::Rc<Vec<Line>> {
    use std::hash::{Hash as _, Hasher as _};
    thread_local! {
        static KNOWN: std::cell::RefCell<std::collections::HashMap<u64, std::rc::Rc<Vec<Line>>>> = Default::default();
    }
    // A piece of the text as it is shown, and how wide it is by itself.
    let wide = |a: usize, b: usize| {
        let mut part = egui::text::LayoutJob { text: job.text.get(a..b).unwrap_or_default().to_string(), ..Default::default() };
        part.round_output_to_gui = false;
        for s in &job.sections {
            let (s0, s1) = (s.byte_range.start.0.max(a), s.byte_range.end.0.min(b));
            if s0 < s1 {
                part.sections.push(egui::text::LayoutSection {
                    leading_space: if s.byte_range.start.0 >= a { s.leading_space } else { 0.0 },
                    byte_range: egui::text::ByteIndex(s0 - a)..egui::text::ByteIndex(s1 - a),
                    format: s.format.clone(),
                });
            }
        }
        part.wrap.max_width = f32::INFINITY;
        ctx.fonts_mut(|f| f.layout_job(part)).size().x
    };
    // (Another face for the letters, once it has loaded, sets them again.)
    let probe = job
        .sections
        .first()
        .map_or(0.0, |s| ctx.fonts_mut(|f| f.layout_no_wrap("\u{1780}n".into(), s.format.font_id.clone(), Color32::BLACK)).size().x);
    let mut key = std::hash::DefaultHasher::new();
    (job, width.to_bits(), probe.to_bits(), ctx.pixels_per_point().to_bits()).hash(&mut key);
    let key = key.finish();
    if let Some(l) = KNOWN.with_borrow(|k| k.get(&key).cloned()) {
        return l;
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut from = 0;
    for para in job.text.split('\n') {
        let to = from + para.len();
        // The words: where each begins, where its letters end, and whether after a space.
        let mut words: Vec<(usize, usize, bool)> = Vec::new();
        let (mut begun, mut last, mut space) = (from, from, false);
        for (i, c) in para.char_indices() {
            let at = from + i;
            if c.is_whitespace() && c != '\u{a0}' {
                space = true;
                continue;
            }
            if last > begun && (space || khmer.binary_search(&at).is_ok()) {
                words.push((begun, last, space));
                begun = at;
            }
            (last, space) = (at + c.len_utf8(), false);
        }
        words.push((begun, last, true));
        let (mut a, mut x) = (from, 0.0f32);
        let mut gaps: Vec<(usize, bool)> = Vec::new();
        let mut spaced = false;
        for (k, (b, e, after)) in words.iter().enumerate() {
            let next = words.get(k + 1).map_or(to, |w| w.0);
            let mut b = *b;
            let mut w = wide(b, *e);
            if x > 0.0 && x + w > width {
                // (The room is what the last word leaves, its space gone.)
                let used = wide(a, words.get(k.saturating_sub(1)).map_or(b, |p| p.1.max(a)));
                lines.push((a, b, std::mem::take(&mut gaps), width - used));
                (a, x) = (b, 0.0);
            } else if x > 0.0 {
                gaps.push((b, spaced));
            }
            // A word wider than the line is broken between its clusters.
            while w > width {
                use unicode_segmentation::UnicodeSegmentation as _;
                let word = job.text.get(b..*e).unwrap_or_default();
                let mut cut = 0;
                for (i, g) in word.grapheme_indices(true) {
                    if cut > 0 && wide(b, b + i + g.len()) > width {
                        break;
                    }
                    if !g.ends_with('\u{17D2}') {
                        cut = i + g.len();
                    }
                }
                if cut == 0 || b + cut >= *e {
                    break;
                }
                lines.push((b, b + cut, Vec::new(), 0.0));
                b += cut;
                (a, w) = (b, wide(b, *e));
            }
            x += if next > *e { wide(b, next) } else { w };
            spaced = *after;
        }
        lines.push((a, to, Vec::new(), 0.0));
        from = to + 1;
    }
    let lines = std::rc::Rc::new(lines);
    KNOWN.with_borrow_mut(|k| {
        if k.len() > 5000 {
            k.clear();
        }
        k.insert(key, lines.clone());
    });
    lines
}

/// `job` laid out in lines `width` wide, which end between words: Khmer's too, that no space parts
/// (egui looks for a space). With `ends`, their ends in line, the room shared between words (egui
/// would part letters too). The text and its letters' order stay, so a cursor in it is where it
/// should be.
pub(crate) fn set_lines(ctx: &egui::Context, mut job: egui::text::LayoutJob, width: f32, ends: bool) -> std::sync::Arc<egui::Galley> {
    use egui::text::{ByteIndex, LayoutJob, LayoutSection};
    let khmer = rustgis_engine::render::khmer::breaks(&job.text);
    if !ends && khmer.is_empty() {
        return ctx.fonts_mut(|f| f.layout_job(job));
    }
    job.justify = false;
    if ends {
        job.halign = egui::Align::LEFT;
    }
    let text = job.text.clone();
    let lines = parted(ctx, &job, &khmer, width);
    // Each line laid out by itself, its words moved apart where it is justified.
    let share = rustgis_engine::render::report::SPACE_SHARE as f32;
    let n = lines.len();
    let mut galleys = Vec::with_capacity(n);
    for (k, (a, b, gaps, room)) in lines.iter().enumerate() {
        let parts: f32 = gaps.iter().map(|g| if g.1 { share } else { 1.0 }).sum();
        // (A line with little in it is left as it is.)
        let each = if ends && parts > 0.0 && *room > 0.0 && *room < width * 0.45 { room / parts } else { 0.0 };
        let mut line = LayoutJob { text: text.get(*a..*b).unwrap_or_default().to_string(), ..job.clone() };
        line.sections = Vec::new();
        line.wrap.max_width = f32::INFINITY;
        let mut cuts = gaps.iter().filter(|_| each > 0.0).peekable();
        for s in &job.sections {
            let (s0, s1) = (s.byte_range.start.0.max(*a), s.byte_range.end.0.min(*b));
            if s0 >= s1 && !(a == b && line.sections.is_empty() && s.byte_range.start.0 <= *a && s.byte_range.end.0 >= *a) {
                continue;
            }
            let mut at = s0;
            let mut lead = if s.byte_range.start.0 >= *a { s.leading_space } else { 0.0 };
            loop {
                let cut = cuts.next_if(|g| g.0 < s1);
                let to = cut.map_or(s1.max(s0), |g| g.0.max(at));
                if to > at || (cut.is_none() && s0 >= s1) {
                    line.sections.push(LayoutSection {
                        leading_space: lead,
                        byte_range: ByteIndex(at - a)..ByteIndex(to - a),
                        format: s.format.clone(),
                    });
                    lead = 0.0;
                }
                let Some(g) = cut else { break };
                lead += if g.1 { each * share } else { each };
                at = to;
            }
        }
        // (Its last row has no height of its own to give the first line.)
        line.first_row_min_height = if k == 0 { job.first_row_min_height } else { 0.0 };
        galleys.push(ctx.fonts_mut(|f| f.layout_job(line)));
    }
    job.wrap.max_width = width;
    let ppp = ctx.pixels_per_point();
    let mut whole = egui::Galley::concat(std::sync::Arc::new(job), &galleys, ppp);
    // A line that ends where the text wraps isn't the end of a paragraph.
    if whole.rows.len() == n {
        for (row, (_, b, ..)) in whole.rows.iter_mut().zip(lines.iter()) {
            row.ends_with_newline = text.as_bytes().get(*b) == Some(&b'\n');
        }
    }
    std::sync::Arc::new(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> RustGisApp {
        let mut app = RustGisApp::with_sample();
        start(&mut app);
        let ris = "TY  - JOUR\nAU  - Yam, Sarath\nAU  - Lee, Jin\nTI  - Mapping rice\nT2  - Remote Sensing\nPY  - 2024\nVL  - 12\nSP  - 1\nEP  - 9\nDO  - 10.3390/rs12\nER  - \n";
        picked(&mut app, "library.ris", ris.as_bytes());
        app
    }

    #[test]
    fn citations_go_where_the_cursor_is_and_numbers_follow() {
        let mut app = paper();
        assert_eq!(app.ui.document.paper_look.refs[0].key, "Yam2024");
        let at = app.ui.document.blocks.iter().position(|b| b.kind == Kind::Text).unwrap();
        app.ui.document.blocks[at].text = "Rice is mapped. Then".into();
        app.ui.document.cursor = (at, 0, 14);
        put(&mut app, "@Yam2024");
        assert_eq!(app.ui.document.blocks[at].text, "Rice is mapped [@Yam2024]. Then");
        // Another beside it goes in the same brackets.
        put(&mut app, "@Lee2020");
        assert_eq!(app.ui.document.blocks[at].text, "Rice is mapped [@Yam2024; @Lee2020]. Then");
        assert!(check(&app).iter().any(|f| f.grave && f.text.contains("Lee2020")));
        app.ui.document.blocks[at].text = "Rice [@Yam2024] by [@eq:r1], *Oryza sativa*.".into();
        app.ui.document.blocks.insert(at + 1, Block { text: "a = b".into(), tag: "r1".into(), ..Block::new(Kind::Equation) });
        app.ui.document.blocks.insert(at + 1, Block { text: "c = d".into(), ..Block::new(Kind::Equation) });
        let st = &app.ui.document;
        let w = written(&st.paper_look, &st.blocks, For::Print);
        assert_eq!(markup::plain(&w.text[at]), "Rice (Yam & Lee, 2024) by Eq.\u{a0}(2), Oryza sativa.");
        assert_eq!(
            w.number.iter().filter(|n| !n.is_empty()).cloned().collect::<Vec<_>>(),
            ["1", "(1)", "(2)", "2", "2.1", "2.2", "2.3", "3", "4", "5"]
        );
        assert_eq!(w.list.len(), 1);
        // As EndNote's own for Word.
        let p = Paper { endnote: true, refs: vec![Reference { record: 12, ..st.paper_look.refs[0].clone() }], ..st.paper_look.clone() };
        let w = written(&p, &st.blocks, For::Word);
        assert!(w.text[at].starts_with("Rice {Yam, 2024 #12} by "), "{}", w.text[at]);
        assert!(w.text[at].contains(&format!("{FIELD}_Ref_eq_r1{FIELD_TEXT}")));
        assert_eq!(rekeyed("[@Yam2024; @Yam2024b] @Yam2024.", "Yam2024", "Y"), "[@Y; @Yam2024b] @Y.");
    }

    #[test]
    fn a_paper_prints_and_goes_to_word() {
        let mut app = paper();
        let rows: Vec<Vec<String>> = [
            ["Province", "Rice (ha)", "Change (%)"],
            ["Battambang", "312450", "-2.4"],
            ["Takeo", "198300", "1.1"],
            ["Prey Veng", "287900", "0.6"],
        ]
        .iter()
        .map(|r| r.iter().map(|c| c.to_string()).collect())
        .collect();
        app.ui.sheet.book.edit_sheets(|sheets, _| *sheets = vec![crate::sheet::Sheet::from_rows("Rice", &rows)]);
        let at = app.ui.document.blocks.iter().rposition(|b| b.kind == Kind::References).unwrap();
        let more = [
            Block { text: "The *Oryza sativa* area grew [@Yam2024], see [@tab:r1] and [@fig:r2].".into(), ..Block::new(Kind::Text) },
            Block {
                range: "Rice!A1:C4".into(),
                rows: 5,
                text: "Rice area by province.".into(),
                tag: "r1".into(),
                ..Block::new(Kind::Table)
            },
            Block { text: r"NDVI = \frac{NIR - Red}{NIR + Red}".into(), ..Block::new(Kind::Equation) },
            Block { text: "one\ntwo".into(), ..Block::new(Kind::Numbered) },
        ];
        app.ui.document.blocks.splice(at..at, more);
        let png = crate::plotsend::picture(
            &mut app,
            &crate::tablemap::From::Sheet(String::new()),
            &json!({"kind": "function3d", "paper": true}),
            (200.0, 150.0),
            1.0,
        )
        .unwrap();
        let im = image::RgbaImage::from_raw(200, 150, png.as_raw().to_vec()).unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(im).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        app.ui.document.cursor = (at, 0, 0);
        picked(&mut app, "f.png", &bytes.into_inner());
        let fig = app.ui.document.blocks.iter().position(|b| b.kind == Kind::Map).unwrap();
        (app.ui.document.blocks[fig].tag, app.ui.document.blocks[fig].text) = ("r2".into(), "Peaks.".into());
        let faults = check(&app);
        assert!(
            faults.iter().any(|f| f.text.contains("dots an inch")) && !faults.iter().any(|f| f.grave),
            "{:?}",
            faults.iter().map(|f| &f.text).collect::<Vec<_>>()
        );
        let doc = document::to_report(&mut app);
        assert!(doc.paper.is_some() && doc.blocks.iter().any(|b| matches!(b, RBlock::Ruled(r) if r.head)));
        let pdf = document::pdf_bytes(&mut app).unwrap();
        let docx = crate::docx::document(&mut app).unwrap();
        if let Some(dir) = std::env::var_os("KHGIS_PAPER_OUT") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("paper.pdf"), &pdf).unwrap();
            std::fs::write(dir.join("paper.docx"), &docx).unwrap();
        }
        let xml = rustgis_engine::data::zip::read(&docx)
            .unwrap()
            .into_iter()
            .find(|f| f.0 == "word/document.xml")
            .map(|f| String::from_utf8(f.1).unwrap())
            .unwrap();
        for part in ["SEQ Table", "SEQ Figure", " REF _Ref_tab_r1", "w:name=\"_Ref_fig_r2\"", "<m:f>", "Yam &amp; Lee, 2024", "w:lnNumType"]
        {
            assert_eq!(xml.contains(part), part != "w:lnNumType", "{part}");
        }
    }
}
