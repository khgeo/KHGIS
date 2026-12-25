//! A workbook as a spreadsheet shows it: every sheet's cells with their formulas, how they look
//! and where they are, and the charts (as the ranges they draw), read from Excel and OpenDocument
//! files; and one written as `.xlsx`. (Data to map is read by [`super::read`].)

use std::collections::BTreeMap;

use calamine::{Data, Reader};
use roxmltree::{Document, Node};

use super::{DAYS_1900_TO_1904, cell, check_compound, check_expansion, check_size, guarded, is_1904, open_checked};
use crate::{DataError, Result};

/// A cell's place: column, then row, both from 0.
pub type At = (u32, u32);

/// The most cells opened from a workbook: they are held one by one.
const MAX_CELLS: usize = if cfg!(target_arch = "wasm32") { 1_000_000 } else { 3_000_000 };
/// The largest sheet whose looks are read (its markup is held as a tree).
const MAX_MARKUP: usize = 40 << 20;

/// How a cell looks.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
    pub dp: Option<u8>,
    pub thousands: bool,
    pub percent: bool,
    pub currency: Option<String>,
    pub date: bool,
    /// Long text goes on in further lines, within the column.
    pub wrap: bool,
}

/// What a cell holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    Number(f64),
    Text(String),
    Bool(bool),
    /// Nothing, or an error (its text).
    Error(String),
}

/// A cell: its value, and the formula (without its `=`) that gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub at: At,
    pub value: Held,
    pub formula: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub cells: Vec<Cell>,
    pub looks: BTreeMap<At, Look>,
    /// Columns given a width, in characters.
    pub widths: BTreeMap<u32, f32>,
    /// Rows given a height, in points.
    pub heights: BTreeMap<u32, f32>,
    pub merges: Vec<(At, At)>,
    /// Rows kept in view at the top.
    pub freeze: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Pie,
}

/// One series of a chart: the ranges of its names and its numbers (`Sheet1!$A$2:$A$9`).
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub kind: ChartKind,
    pub title: String,
    pub names: String,
    pub values: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    pub charts: Vec<Chart>,
}

/// Opens a workbook (`.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods`).
pub fn open(bytes: &[u8]) -> Result<Book> {
    let zip_checked = check_expansion(bytes)?;
    check_compound(bytes)?;
    let mut book = guarded(|| {
        let mut wb = open_checked(bytes, zip_checked)?;
        let mut out = Book::default();
        let mut count = 0;
        for name in wb.sheet_names() {
            crate::progress::check()?;
            check_size(&mut wb, &name)?;
            // A sheet that is only a chart has no cells.
            let Ok(range) = wb.worksheet_range(&name) else { continue };
            let mut sheet = Sheet { name: name.clone(), ..Sheet::default() };
            let mut formulas: BTreeMap<At, String> = BTreeMap::new();
            if let Ok(f) = wb.worksheet_formula(&name)
                && let Some((r0, c0)) = f.start()
            {
                for (r, c, t) in f.used_cells().filter(|(_, _, t)| !t.trim().is_empty()) {
                    let t = t.trim_start_matches('=').replace("_xlfn.", "").replace("_xlws.", "");
                    formulas.insert((c0 + c as u32, r0 + r as u32), t);
                }
            }
            let (r0, c0) = range.start().unwrap_or_default();
            for (r, c, d) in range.used_cells() {
                let at = (c0 + c as u32, r0 + r as u32);
                let value = match d {
                    Data::Empty => continue,
                    Data::Int(i) => Held::Number(*i as f64),
                    Data::Float(f) => Held::Number(*f),
                    Data::Bool(b) => Held::Bool(*b),
                    Data::Error(e) => Held::Error(e.to_string()),
                    Data::DateTime(t) if !t.is_duration() && t.as_f64() >= 61.0 && t.as_f64().fract() == 0.0 => {
                        sheet.looks.insert(at, Look { date: true, ..Look::default() });
                        Held::Number(t.as_f64() + if is_1904(t) { DAYS_1900_TO_1904 } else { 0.0 })
                    }
                    other => Held::Text(cell(other)),
                };
                if matches!(&value, Held::Text(t) if t.is_empty()) {
                    continue;
                }
                count += 1;
                if count > MAX_CELLS {
                    return Err(DataError::Format(format!(
                        "the workbook has more than {MAX_CELLS} cells: add its sheets to the map as tables"
                    )));
                }
                sheet.cells.push(Cell { at, value, formula: formulas.remove(&at) });
            }
            // Those with no value kept.
            sheet.cells.extend(formulas.into_iter().map(|(at, f)| Cell { at, value: Held::Error(String::new()), formula: Some(f) }));
            out.sheets.push(sheet);
        }
        Ok(out)
    })?;
    if zip_checked {
        // How it looks is extra: a part that can't be read is left out.
        let _ = dress(bytes, &mut book);
    }
    Ok(book)
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn all<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.descendants().filter(move |c| c.tag_name().name() == name)
}

/// `BC23` as its column and row from 0, its `$`s passed over.
fn place(t: &str) -> Option<At> {
    let t = t.replace('$', "");
    let split = t.find(|c: char| c.is_ascii_digit())?;
    let (c, r) = t.split_at(split);
    let mut col = 0u32;
    for b in c.bytes() {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        col = col.checked_mul(26)?.checked_add(u32::from(b.to_ascii_uppercase() - b'A') + 1)?;
    }
    Some((col.checked_sub(1)?, r.parse::<u32>().ok()?.checked_sub(1)?))
}

/// Whether a number format's text is one of dates; else its decimals, thousands, percent and
/// currency.
fn format_look(code: &str, look: &mut Look) {
    let first = code.split(';').next().unwrap_or(code);
    let mut bare = String::new();
    let (mut quoted, mut chars) = (false, first.chars().peekable());
    let mut sign = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                // [$៛-453]
                if let Some(s) = inside.strip_prefix('$') {
                    sign.push_str(s.split('-').next().unwrap_or_default());
                }
            }
            '$' | '€' | '£' | '¥' | '៛' | '฿' | '₫' => sign.push(c),
            _ if quoted => {
                if matches!(c, '$' | '€' | '£' | '¥' | '៛' | '฿' | '₫') {
                    sign.push(c);
                }
            }
            c => bare.push(c),
        }
    }
    if !bare.contains(['0', '#']) {
        return;
    }
    // `0.##` shows as many decimals as there are.
    let decimals: String =
        bare.split_once('.').map(|(_, d)| d.chars().take_while(|c| matches!(c, '0' | '#')).collect()).unwrap_or_default();
    look.dp = (!decimals.contains('#')).then_some(decimals.len().min(10) as u8);
    look.thousands = bare.contains("#,##");
    look.percent = bare.contains('%');
    look.currency = Some(sign).filter(|s| !s.is_empty());
}

struct Styles {
    looks: Vec<Look>,
}

const THEME: [[u8; 3]; 10] = [
    [255, 255, 255],
    [0, 0, 0],
    [231, 230, 230],
    [68, 84, 106],
    [68, 114, 196],
    [237, 125, 49],
    [165, 165, 165],
    [255, 192, 0],
    [91, 155, 213],
    [112, 173, 71],
];

fn hex(t: &str) -> Option<[u8; 3]> {
    let t = t.get(t.len().checked_sub(6)?..)?;
    let n = u32::from_str_radix(t, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn color(n: Node<'_, '_>, theme: &[[u8; 3]]) -> Option<[u8; 3]> {
    let base = match (n.attribute("rgb"), n.attribute("theme")) {
        (Some(t), _) => hex(t)?,
        (None, Some(i)) => *theme.get(i.parse::<usize>().ok()?)?,
        _ => return None,
    };
    let tint = n.attribute("tint").and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0).clamp(-1.0, 1.0);
    Some(base.map(|c| {
        let c = f64::from(c);
        (if tint < 0.0 { c * (1.0 + tint) } else { c + (255.0 - c) * tint }).round() as u8
    }))
}

fn styles(xml: &str, theme: &[[u8; 3]]) -> Option<Styles> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    let mut codes: BTreeMap<u32, String> = [
        (1, "0"),
        (2, "0.00"),
        (3, "#,##0"),
        (4, "#,##0.00"),
        (9, "0%"),
        (10, "0.00%"),
        (37, "#,##0"),
        (38, "#,##0"),
        (39, "#,##0.00"),
        (40, "#,##0.00"),
        (41, "#,##0"),
        (42, "$#,##0"),
        (43, "#,##0.00"),
        (44, "$#,##0.00"),
    ]
    .into_iter()
    .map(|(i, t)| (i, t.to_string()))
    .collect();
    for f in all(root, "numFmt") {
        if let (Some(id), Some(code)) = (f.attribute("numFmtId").and_then(|t| t.parse().ok()), f.attribute("formatCode")) {
            codes.insert(id, code.to_string());
        }
    }
    let fonts: Vec<(bool, bool, Option<[u8; 3]>)> = child(root, "fonts")?
        .children()
        .filter(Node::is_element)
        .map(|f| {
            let on = |k: &str| child(f, k).is_some_and(|b| !matches!(b.attribute("val"), Some("0" | "false")));
            let fg = child(f, "color").and_then(|c| color(c, theme)).filter(|c| *c != [0, 0, 0]);
            (on("b"), on("i"), fg)
        })
        .collect();
    let fills: Vec<Option<[u8; 3]>> = child(root, "fills")?
        .children()
        .filter(Node::is_element)
        .map(|f| {
            let p = child(f, "patternFill").filter(|p| p.attribute("patternType") == Some("solid"))?;
            color(child(p, "fgColor")?, theme).filter(|c| *c != [255, 255, 255])
        })
        .collect();
    let looks = child(root, "cellXfs")?
        .children()
        .filter(Node::is_element)
        .map(|x| {
            let id = |k: &str| x.attribute(k).and_then(|t| t.parse::<usize>().ok()).unwrap_or(0);
            let (bold, italic, fg) = fonts.get(id("fontId")).copied().unwrap_or_default();
            let mut look = Look { bold, italic, fg, bg: fills.get(id("fillId")).copied().flatten(), ..Look::default() };
            if let Some(code) = codes.get(&(id("numFmtId") as u32)) {
                format_look(code, &mut look);
            }
            look.wrap = child(x, "alignment").is_some_and(|a| matches!(a.attribute("wrapText"), Some("1" | "true")));
            look
        })
        .collect();
    Some(Styles { looks })
}

/// The files a part refers to, by id: `xl/_rels/workbook.xml.rels`.
fn relations(parts: &BTreeMap<String, Vec<u8>>, path: &str) -> BTreeMap<String, String> {
    let text = parts.get(path).and_then(|b| std::str::from_utf8(b).ok()).unwrap_or_default();
    let Ok(doc) = Document::parse(text) else { return BTreeMap::new() };
    all(doc.root_element(), "Relationship")
        .filter_map(|r| {
            let t = r.attribute("Target")?;
            let t = t.strip_prefix('/').map_or_else(|| format!("xl/{}", t.trim_start_matches("./")), str::to_string);
            Some((r.attribute("Id")?.to_string(), t))
        })
        .collect()
}

/// Reads how a workbook's cells look, its columns, merged cells, frozen rows and charts.
fn dress(bytes: &[u8], book: &mut Book) -> std::result::Result<(), String> {
    let want = |n: &str| {
        n == "xl/workbook.xml"
            || n == "xl/_rels/workbook.xml.rels"
            || n == "xl/styles.xml"
            || n.starts_with("xl/worksheets/") && n.ends_with(".xml")
            || n.starts_with("xl/theme/")
            || n.starts_with("xl/charts/chart") && n.ends_with(".xml")
    };
    let parts: BTreeMap<String, Vec<u8>> = crate::zip::read_matching(bytes, want)?.into_iter().collect();
    let text = |k: &str| parts.get(k).and_then(|b| std::str::from_utf8(b).ok());
    let mut theme = THEME.to_vec();
    if let Some(doc) = parts.keys().find(|k| k.starts_with("xl/theme/")).and_then(|k| Document::parse(text(k)?).ok())
        && let Some(scheme) = all(doc.root_element(), "clrScheme").next()
    {
        for (i, c) in scheme.children().filter(Node::is_element).enumerate() {
            // Written dark then light, counted light then dark.
            let at = if i < 4 { i ^ 1 } else { i };
            let v = c.children().find(Node::is_element).and_then(|v| v.attribute("lastClr").or(v.attribute("val"))).and_then(hex);
            if let (Some(v), Some(t)) = (v, theme.get_mut(at)) {
                *t = v;
            }
        }
    }
    let styles = text("xl/styles.xml").and_then(|t| styles(t, &theme)).unwrap_or(Styles { looks: Vec::new() });
    let rels = relations(&parts, "xl/_rels/workbook.xml.rels");
    let wb = Document::parse(text("xl/workbook.xml").ok_or("no workbook")?).map_err(|e| e.to_string())?;
    for s in all(wb.root_element(), "sheet") {
        let id = s.attributes().find(|a| a.name() == "id" && a.namespace().is_some()).map(|a| a.value());
        let (Some(name), Some(path)) = (s.attribute("name"), id.and_then(|i| rels.get(i))) else { continue };
        let Some(sheet) = book.sheets.iter_mut().find(|x| x.name == name) else { continue };
        let Some(xml) = text(path).filter(|t| t.len() <= MAX_MARKUP) else { continue };
        let Ok(doc) = Document::parse(xml) else { continue };
        let root = doc.root_element();
        for c in all(root, "c") {
            let look = c.attribute("s").and_then(|s| s.parse::<usize>().ok()).and_then(|i| styles.looks.get(i));
            let (Some(look), Some(at)) = (look.filter(|l| **l != Look::default()), c.attribute("r").and_then(place)) else { continue };
            // An empty cell shows only its colour.
            if look.bg.is_none() && !c.has_children() {
                continue;
            }
            let date = sheet.looks.get(&at).is_some_and(|l| l.date);
            sheet.looks.insert(at, if date { Look { date, dp: None, thousands: false, ..look.clone() } } else { look.clone() });
        }
        for r in all(root, "row").filter(|r| matches!(r.attribute("customHeight"), Some("1" | "true"))) {
            if let (Some(n), Some(h)) =
                (r.attribute("r").and_then(|t| t.parse::<u32>().ok()), r.attribute("ht").and_then(|t| t.parse::<f32>().ok()))
                && n > 0
                && h > 0.0
            {
                sheet.heights.insert(n - 1, h);
            }
        }
        for c in all(root, "col") {
            let n = |k: &str| c.attribute(k).and_then(|t| t.parse::<f32>().ok());
            if let (Some(a), Some(b), Some(w)) = (n("min"), n("max"), n("width"))
                && a >= 1.0
                && b - a < 256.0
            {
                for i in a as u32..=b as u32 {
                    sheet.widths.insert(i - 1, w);
                }
            }
        }
        for m in all(root, "mergeCell").take(10_000) {
            if let Some((a, b)) = m.attribute("ref").and_then(|r| r.split_once(':'))
                && let (Some(a), Some(b)) = (place(a), place(b))
            {
                sheet.merges.push((a, b));
            }
        }
        if let Some(p) = all(root, "pane").find(|p| matches!(p.attribute("state"), Some("frozen" | "frozenSplit"))) {
            sheet.freeze = p.attribute("ySplit").and_then(|t| t.parse::<f32>().ok()).map_or(0, |v| v.clamp(0.0, 50.0) as u32);
        }
    }
    let mut charts: Vec<&String> = parts.keys().filter(|k| k.starts_with("xl/charts/")).collect();
    charts.sort_by_key(|k| (k.len(), k.to_string()));
    for k in charts {
        if let Some(doc) = text(k).and_then(|t| Document::parse(t).ok()) {
            chart(&doc, &mut book.charts);
        }
    }
    Ok(())
}

fn chart(doc: &Document<'_>, out: &mut Vec<Chart>) {
    let root = doc.root_element();
    let words = |n: Node<'_, '_>| all(n, "t").filter_map(|t| t.text()).collect::<String>();
    let title = all(root, "chart").next().and_then(|c| child(c, "title")).map(words).unwrap_or_default();
    let Some(plot) = all(root, "plotArea").next() else { return };
    let drawn: Vec<(ChartKind, Node<'_, '_>)> = plot
        .children()
        .filter_map(|c| {
            let kind = match c.tag_name().name() {
                "barChart" | "bar3DChart" => ChartKind::Bar,
                "lineChart" | "line3DChart" | "areaChart" | "area3DChart" | "scatterChart" | "radarChart" => ChartKind::Line,
                "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => ChartKind::Pie,
                _ => return None,
            };
            Some((kind, c))
        })
        .collect();
    let series: Vec<(ChartKind, Node<'_, '_>)> =
        drawn.into_iter().flat_map(|(k, c)| c.children().filter(|s| s.tag_name().name() == "ser").map(move |s| (k, s))).collect();
    let several = series.len() > 1;
    for (kind, s) in series {
        let range = |names: [&str; 2]| {
            let n = names.iter().find_map(|n| child(s, n))?;
            all(n, "f").next().and_then(|f| f.text()).map(|t| t.trim().to_string())
        };
        let Some(values) = range(["val", "yVal"]) else { continue };
        let own = child(s, "tx").and_then(|t| all(t, "v").next()).and_then(|v| v.text()).unwrap_or_default().trim().to_string();
        let title = match (title.trim(), own.as_str()) {
            ("", o) => o.to_string(),
            (t, o) if several && !o.is_empty() && o != t => format!("{t}: {o}"),
            (t, _) => t.to_string(),
        };
        out.push(Chart { kind, title, names: range(["cat", "xVal"]).unwrap_or_default(), values });
    }
}

// ---------------------------------------------------------------------------------------------
// Writing.

fn escaped(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Not allowed in XML.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn named(at: At) -> String {
    format!("{}{}", super::column_letter(at.0 as usize), at.1 + 1)
}

fn code_of(l: &Look) -> Option<String> {
    if l.date {
        return Some("yyyy\\-mm\\-dd".into());
    }
    if l.dp.is_none() && !l.thousands && !l.percent && l.currency.is_none() {
        return None;
    }
    let mut code = String::from(if l.thousands { "#,##0" } else { "0" });
    match l.dp {
        Some(0) => {}
        Some(d) => code.push_str(&format!(".{}", "0".repeat(usize::from(d)))),
        None => code.push_str(".##########"),
    }
    if l.percent {
        code.push('%');
    }
    match l.currency.as_deref() {
        Some("៛") => code.push_str(" \"៛\""),
        Some(c) => code = format!("\"{c}\"{code}"),
        None => {}
    }
    Some(code)
}

/// `book`'s sheets as an `.xlsx` file, their formulas with the values worked out. Sheets' names
/// are made ones Excel takes. The charts aren't written.
pub fn write(book: &Book) -> std::result::Result<Vec<u8>, String> {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    let mut used: Vec<String> = Vec::new();
    let names: Vec<String> = book
        .sheets
        .iter()
        .map(|s| {
            let clean: String =
                s.name.chars().map(|c| if matches!(c, '\\' | '/' | '?' | '*' | '[' | ']' | ':') { ' ' } else { c }).collect();
            let clean = clean.trim().trim_matches('\'').to_string();
            let base = if clean.is_empty() { "Sheet".to_string() } else { clean };
            let short = |t: &str, n: usize| t.chars().take(n).collect::<String>();
            let mut name = short(&base, 31);
            let mut i = 1;
            while used.iter().any(|u| u.to_lowercase() == name.to_lowercase()) {
                i += 1;
                name = format!("{} {i}", short(&base, 27));
            }
            used.push(name.clone());
            name
        })
        .collect();
    let mut looks: Vec<&Look> = book.sheets.iter().flat_map(|s| s.looks.values()).collect();
    looks.sort_unstable();
    looks.dedup();
    let rgb = |c: [u8; 3]| format!("FF{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    let (mut codes, mut fonts, mut fills, mut xfs) = (String::new(), String::new(), String::new(), String::new());
    for (i, l) in looks.iter().enumerate() {
        let id = 164 + i;
        let code = code_of(l);
        if let Some(c) = &code {
            codes.push_str(&format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", escaped(c)));
        }
        fonts.push_str(&format!(
            "<font>{}{}<sz val=\"11\"/>{}<name val=\"Calibri\"/></font>",
            if l.bold { "<b/>" } else { "" },
            if l.italic { "<i/>" } else { "" },
            l.fg.map(|c| format!("<color rgb=\"{}\"/>", rgb(c))).unwrap_or_default()
        ));
        fills.push_str(&match l.bg {
            Some(c) => format!("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"{}\"/></patternFill></fill>", rgb(c)),
            None => "<fill><patternFill patternType=\"none\"/></fill>".to_string(),
        });
        xfs.push_str(&format!(
            "<xf numFmtId=\"{}\" fontId=\"{}\" fillId=\"{}\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\"{}",
            if code.is_some() { id } else { 0 },
            i + 1,
            i + 2,
            if l.wrap { " applyAlignment=\"1\"><alignment wrapText=\"1\" vertical=\"center\"/></xf>" } else { "/>" }
        ));
    }
    let n = looks.len();
    let codes =
        if codes.is_empty() { codes } else { format!("<numFmts count=\"{}\">{codes}</numFmts>", codes.matches("<numFmt ").count()) };
    let styles = format!(
        "{HEAD}<styleSheet xmlns=\"{MAIN}\">{codes}<fonts count=\"{}\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font>{fonts}</fonts><fills count=\"{}\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>{fills}</fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>{xfs}</cellXfs></styleSheet>",
        n + 1,
        n + 2,
        n + 1
    );
    let count = names.len();
    let each = |f: &dyn Fn(usize) -> String| (1..=count).map(f).collect::<String>();
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        (
            "[Content_Types].xml".into(),
            format!(
                "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>{}</Types>",
                each(&|i| format!("<Override PartName=\"/xl/worksheets/sheet{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"))
            )
            .into_bytes(),
        ),
        (
            "_rels/.rels".into(),
            format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>").into_bytes(),
        ),
        (
            "xl/workbook.xml".into(),
            format!(
                "{HEAD}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{REL}\"><sheets>{}</sheets></workbook>",
                names.iter().enumerate().map(|(i, n)| format!("<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>", escaped(n), i + 1, i + 1)).collect::<String>()
            )
            .into_bytes(),
        ),
        (
            "xl/_rels/workbook.xml.rels".into(),
            format!(
                "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}<Relationship Id=\"rId{}\" Type=\"{REL}/styles\" Target=\"styles.xml\"/></Relationships>",
                each(&|i| format!("<Relationship Id=\"rId{i}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{i}.xml\"/>")),
                count + 1
            )
            .into_bytes(),
        ),
        ("xl/styles.xml".into(), styles.into_bytes()),
    ];
    for (i, s) in book.sheets.iter().enumerate() {
        let mut rows: BTreeMap<u32, BTreeMap<u32, Option<&Cell>>> = BTreeMap::new();
        for at in s.looks.keys() {
            rows.entry(at.1).or_default().insert(at.0, None);
        }
        for c in &s.cells {
            rows.entry(c.at.1).or_default().insert(c.at.0, Some(c));
        }
        for r in s.heights.keys() {
            rows.entry(*r).or_default();
        }
        let mut data = String::new();
        for (r, cells) in rows {
            let high = s.heights.get(&r).map(|h| format!(" ht=\"{h:.2}\" customHeight=\"1\"")).unwrap_or_default();
            data.push_str(&format!("<row r=\"{}\"{high}>", r + 1));
            for (c, held) in cells {
                let look = s.looks.get(&(c, r)).and_then(|l| looks.binary_search(&l).ok()).map(|i| format!(" s=\"{}\"", i + 1));
                let start = format!("<c r=\"{}\"{}", named((c, r)), look.unwrap_or_default());
                let Some(cell) = held else {
                    data.push_str(&format!("{start}/>"));
                    continue;
                };
                let f = cell.formula.as_ref().map(|f| format!("<f>{}</f>", escaped(f))).unwrap_or_default();
                data.push_str(&match (&cell.value, &cell.formula) {
                    (Held::Number(n), _) if n.is_finite() => format!("{start}>{f}<v>{n}</v></c>"),
                    (Held::Bool(b), _) => format!("{start} t=\"b\">{f}<v>{}</v></c>", u8::from(*b)),
                    (Held::Text(t), Some(_)) => format!("{start} t=\"str\">{f}<v>{}</v></c>", escaped(t)),
                    (Held::Text(t), None) => format!("{start} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", escaped(t)),
                    (_, Some(_)) => format!("{start}>{f}</c>"),
                    (Held::Error(t), None) => format!("{start} t=\"inlineStr\"><is><t>{}</t></is></c>", escaped(t)),
                    (Held::Number(_), None) => format!("{start}/>"),
                });
            }
            data.push_str("</row>");
        }
        let cols: String = s
            .widths
            .iter()
            .map(|(c, w)| format!("<col min=\"{}\" max=\"{}\" width=\"{w:.2}\" customWidth=\"1\"/>", c + 1, c + 1))
            .collect();
        let cols = if cols.is_empty() { cols } else { format!("<cols>{cols}</cols>") };
        let view = match s.freeze {
            0 => String::new(),
            n => format!(
                "<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"{n}\" topLeftCell=\"A{}\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>",
                n + 1
            ),
        };
        let merges: String = s.merges.iter().map(|(a, b)| format!("<mergeCell ref=\"{}:{}\"/>", named(*a), named(*b))).collect();
        let merges = if merges.is_empty() { merges } else { format!("<mergeCells count=\"{}\">{merges}</mergeCells>", s.merges.len()) };
        entries.push((
            format!("xl/worksheets/sheet{}.xml", i + 1),
            format!("{HEAD}<worksheet xmlns=\"{MAIN}\">{view}{cols}<sheetData>{data}</sheetData>{merges}</worksheet>").into_bytes(),
        ));
    }
    crate::zip::write(&entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workbook_written_is_read_as_it_was() {
        let look = |f: fn(&mut Look)| {
            let mut l = Look::default();
            f(&mut l);
            l
        };
        let cell = |at, value, f: Option<&str>| Cell { at, value, formula: f.map(str::to_string) };
        let first = Sheet {
            name: "ទិន្នន័យ & more".into(),
            cells: vec![
                cell((0, 0), Held::Text("Name <1>".into()), None),
                cell((1, 0), Held::Text("Area".into()), None),
                cell((0, 1), Held::Text(" ភូមិ ".into()), None),
                cell((1, 1), Held::Number(1234.5), None),
                cell((2, 1), Held::Number(2469.0), Some("B2*2")),
                cell((3, 1), Held::Bool(true), None),
                cell((4, 1), Held::Number(46_000.0), None),
                cell((27, 4), Held::Number(0.25), None),
            ],
            looks: BTreeMap::from([
                ((0, 0), look(|l| (l.bold, l.bg) = (true, Some([255, 0, 0])))),
                ((1, 1), look(|l| (l.dp, l.thousands) = (Some(2), true))),
                ((4, 1), look(|l| (l.date, l.wrap) = (true, true))),
                ((27, 4), look(|l| (l.dp, l.percent) = (Some(0), true))),
            ]),
            widths: BTreeMap::from([(1, 22.0)]),
            heights: BTreeMap::from([(1, 33.0), (9, 20.0)]),
            merges: vec![((0, 6), (2, 7))],
            freeze: 1,
        };
        let book = Book { sheets: vec![first, Sheet { name: "Empty".into(), ..Sheet::default() }], charts: Vec::new() };
        let bytes = write(&book).unwrap();
        let mut back = open(&bytes).unwrap();
        for s in &mut back.sheets {
            s.cells.sort_by_key(|c| (c.at.1, c.at.0));
        }
        assert_eq!(back.sheets[0], book.sheets[0]);
        assert_eq!(back.sheets.len(), 2);
    }

    #[test]
    fn formats_and_charts_are_told() {
        let of = |code: &str| {
            let mut l = Look::default();
            format_look(code, &mut l);
            l
        };
        assert_eq!(of("0.00%"), Look { dp: Some(2), percent: true, ..Look::default() });
        assert_eq!(of("[$៛-453]#,##0;[Red]-#,##0").currency.as_deref(), Some("៛"));
        assert_eq!(of("General"), Look::default());
        assert_eq!(of("_(\"$\"* #,##0.00_)").currency.as_deref(), Some("$"));
        let xml = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Yield</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:barChart>
            <c:ser><c:tx><c:strRef><c:f>S!$B$1</c:f><c:strCache><c:pt><c:v>2024</c:v></c:pt></c:strCache></c:strRef></c:tx><c:cat><c:strRef><c:f>S!$A$2:$A$4</c:f></c:strRef></c:cat><c:val><c:numRef><c:f>S!$B$2:$B$4</c:f></c:numRef></c:val></c:ser>
            <c:ser><c:tx><c:v>2025</c:v></c:tx><c:val><c:numRef><c:f>S!$C$2:$C$4</c:f></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let mut out = Vec::new();
        chart(&Document::parse(xml).unwrap(), &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].title.as_str(), out[0].names.as_str(), out[0].values.as_str()), ("Yield: 2024", "S!$A$2:$A$4", "S!$B$2:$B$4"));
        assert_eq!((out[1].title.as_str(), out[1].names.as_str(), out[1].kind), ("Yield: 2025", "", ChartKind::Bar));
        assert_eq!((place("$AB$5"), place("A0"), place("7")), (Some((27, 4)), None, None));
    }
}
