//! The Document's files: Word, OpenDocument, Markdown, web pages, rich and plain text opened as
//! blocks to write in, their tables as sheets the Document reads; and the Document written as a
//! web page, Markdown or plain text.

use base64::Engine;
use rustgis_engine::data::textdoc::{self, Piece, Style};
use rustgis_engine::map::markup;

use crate::RustGisApp;
use crate::document::{self, Block, Kind, Look, Part};

/// What the file picker offers.
pub const EXTENSIONS: [&str; 9] = ["docx", "docm", "odt", "md", "markdown", "html", "htm", "rtf", "txt"];

/// Picks a file to open in the Document's place, or to put in after the cursor.
pub(crate) fn pick(app: &mut RustGisApp, insert: bool) {
    app.ui.document.inserting = insert;
    if let Some(open) = &app.services.open_async {
        open("document");
    } else if let Some(path) = crate::dialogs::pick_open(&EXTENSIONS, tl!("Word, OpenDocument, Markdown, web page or text")) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                open(app, &name, &bytes);
            }
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

/// A file's paragraphs, tables, pictures and equations as the Document's blocks.
pub(crate) fn open(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    let pieces = match textdoc::read(name, bytes) {
        Ok(p) => p,
        Err(e) => return app.session.notify(format!("{name}: {e}"), true),
    };
    let insert = std::mem::take(&mut app.ui.document.inserting);
    let (blocks, numbered, lost) = blocks(app, pieces);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s).to_string();
    let st = &mut app.ui.document;
    let was = !st.blocks.is_empty();
    if insert {
        let at = st.after_cursor();
        st.blocks.splice(at..at, blocks);
        st.go_to(at);
    } else {
        st.blocks = blocks;
        st.title = stem;
        st.atlas = Default::default();
        st.paper_look = crate::paper::Paper { on: true, numbered, ..Default::default() };
        st.go_to(0);
    }
    let undo = if was && !insert { tl!("Undo (Ctrl+Z in the Document) brings back the one before.") } else { "" };
    let mut said = crate::i18n::fmt("Opened {name}", &[("name", name)]);
    if !undo.is_empty() {
        said = format!("{said}. {undo}");
    }
    if lost > 0 {
        let n = lost.to_string();
        said = format!(
            "{said} {}",
            crate::i18n::fmt("{n} pictures of a kind that can't be shown here (EMF, WMF) were left out.", &[("n", &n)])
        );
    }
    app.session.notify(said, false);
    crate::doctabs::open(app, crate::doctabs::Doc::Document);
}

/// `2.1 Data` as its number and its words.
fn typed_number(t: &str) -> Option<&str> {
    let rest = t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    (rest.len() < t.len() && t.starts_with(|c: char| c.is_ascii_digit()) && rest.starts_with([' ', '\u{a0}', '\t']))
        .then(|| rest.trim_start())
}

/// The blocks, whether their headings were numbered by hand (now they number themselves), and how
/// many pictures couldn't be read.
fn blocks(app: &mut RustGisApp, pieces: Vec<Piece>) -> (Vec<Block>, bool, usize) {
    let heads: Vec<&str> = pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Para { style: Style::Heading(_), text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let numbered = heads.iter().filter(|t| typed_number(t).is_some()).count() * 2 > heads.len();
    let mut out: Vec<Block> = Vec::new();
    // A title waiting for the table under it.
    let mut title: Option<String> = None;
    let mut lost = 0;
    let mut front = false;
    let mut abstracted = false;
    for p in pieces {
        match p {
            Piece::Para { style, text, align } => {
                let look = Look { align: if align == 3 { 0 } else { align }, ..Look::default() };
                let one = |kind: Kind, text: String| Block { text, look: look.clone(), ..Block::new(kind) };
                let low = text.to_lowercase();
                match style {
                    Style::Title => {
                        front = true;
                        out.push(Block { text, ..Block::new(Kind::Title) });
                    }
                    Style::Heading(_) if low.trim_matches(['*', ':', '.', ' ']) == "abstract" => (front, abstracted) = (false, true),
                    Style::Heading(level) => {
                        (front, abstracted) = (false, false);
                        let text = if numbered { typed_number(&text).unwrap_or(&text).to_string() } else { text };
                        out.push(Block { text, level, ..Block::new(Kind::Heading) });
                    }
                    Style::Bullet | Style::Numbered => {
                        let kind = if style == Style::Bullet { Kind::Bullets } else { Kind::Numbered };
                        let line = text.replace('\n', " ");
                        match out.last_mut() {
                            Some(b) if b.kind == kind => {
                                b.text.push('\n');
                                b.text.push_str(&line);
                            }
                            _ => out.push(Block { text: line, ..Block::new(kind) }),
                        }
                    }
                    Style::Caption => {
                        let said = textdoc::uncaptioned(&text).unwrap_or(&text).to_string();
                        let table = low.trim_start_matches('*').starts_with("table") || text.starts_with("តារាង");
                        match out.last_mut() {
                            Some(b) if !table && b.kind == Kind::Map && b.text.is_empty() => b.text = said,
                            _ if table => title = Some(said),
                            _ => out.push(one(Kind::Text, text)),
                        }
                    }
                    Style::Text if abstracted || low.starts_with("abstract:") || low.starts_with("**abstract") => {
                        let words = text.trim_start_matches("**").trim_start_matches("Abstract").trim_start_matches([':', '*', '.', ' ']);
                        let words = if abstracted { text.as_str() } else { words };
                        if low.contains("keyword") && low.find("keyword").is_some_and(|i| i < 4) {
                            out.push(keywords(&text));
                            abstracted = false;
                        } else {
                            match out.last_mut() {
                                Some(b) if b.kind == Kind::Abstract => b.text = format!("{}\n{words}", b.text),
                                _ => out.push(Block { text: words.to_string(), ..Block::new(Kind::Abstract) }),
                            }
                        }
                    }
                    Style::Text if low.find("keyword").is_some_and(|i| i < 4) => out.push(keywords(&text)),
                    // Who wrote it, under its title.
                    Style::Text if front && text.chars().count() < 400 => match out.last_mut() {
                        Some(b) if b.kind == Kind::Authors => b.text = format!("{}\n{text}", b.text),
                        _ => out.push(Block { text, ..Block::new(Kind::Authors) }),
                    },
                    Style::Text => out.push(one(Kind::Text, text)),
                }
            }
            Piece::Table(rows) => {
                let text = title.take().unwrap_or_default();
                let range = to_sheet(app, &rows);
                out.push(Block { range, text, rows: 500, ..Block::new(Kind::Table) });
            }
            Piece::Picture(bytes, wide) => match png(&bytes) {
                Some((image, size)) => out.push(Block {
                    image,
                    size,
                    map: document::FILE_SOURCE.into(),
                    // (As wide as the text, or nearly: as wide as it is.)
                    wide: if wide > 20.0 && wide < 130.0 { wide.round() } else { 0.0 },
                    ..Block::new(Kind::Map)
                }),
                None => lost += 1,
            },
            Piece::Equation(e) => out.push(Block { text: e.trim().to_string(), ..Block::new(Kind::Equation) }),
            Piece::PageBreak => {
                if out.last().is_some_and(|b| b.kind != Kind::PageBreak) {
                    out.push(Block::new(Kind::PageBreak));
                }
            }
        }
    }
    (out, numbered, lost)
}

fn keywords(t: &str) -> Block {
    let words = t.split_once(':').map_or(t, |k| k.1).trim_matches(['*', ' ']).to_string();
    Block { text: words, ..Block::new(Kind::Keywords) }
}

/// A picture as PNG or JPEG in base64, and its size; none for a kind that isn't read.
fn png(bytes: &[u8]) -> Option<(String, (u32, u32))> {
    let im = image::load_from_memory(bytes).ok()?;
    let size = (im.width(), im.height());
    let png = if bytes.starts_with(b"\x89PNG") {
        bytes.to_vec()
    } else {
        let mut out = std::io::Cursor::new(Vec::new());
        im.write_to(&mut out, image::ImageFormat::Png).ok()?;
        out.into_inner()
    };
    Some((base64::engine::general_purpose::STANDARD.encode(png), size))
}

/// A table on a sheet of its own; its range.
fn to_sheet(app: &mut RustGisApp, rows: &[Vec<String>]) -> String {
    let book = &mut app.ui.sheet.book;
    let mut n = 1;
    while book.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&format!("Table {n}"))) {
        n += 1;
    }
    let name = format!("Table {n}");
    let rows: Vec<Vec<String>> =
        rows.iter().map(|r| r.iter().map(|c| if c.starts_with('=') { format!(" {c}") } else { c.clone() }).collect()).collect();
    let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let mut new = crate::sheet::Sheet::from_rows(&name, &rows);
    for c in 0..wide {
        new.fmt.insert((c as u32, 0), crate::sheet::Fmt { bold: true, ..Default::default() });
    }
    let blank = book.is_blank();
    book.edit_sheets(|sheets, active| {
        if blank {
            sheets.clear();
        }
        sheets.push(new);
        *active = sheets.len() - 1;
    });
    format!("'{name}'!A1:{}{}", crate::sheet::col_name(wide as u32 - 1), rows.len())
}

/// The tables of a written document, each as a sheet: the Spreadsheet's way to open one.
pub(crate) fn tables(app: &mut RustGisApp, name: &str, bytes: &[u8]) {
    match textdoc::read(name, bytes) {
        Ok(p) => {
            let tables: Vec<Vec<Vec<String>>> =
                p.into_iter().filter_map(|p| if let Piece::Table(t) = p { Some(t) } else { None }).collect();
            if tables.is_empty() {
                return app.session.notify(crate::i18n::fmt("{name} has no tables", &[("name", name)]), true);
            }
            for t in &tables {
                to_sheet(app, t);
            }
            let n = tables.len().to_string();
            app.session.notify(crate::i18n::fmt("Opened {n} tables of {name}", &[("n", &n), ("name", name)]), false);
        }
        Err(e) => app.session.notify(format!("{name}: {e}"), true),
    }
}

/// What a document is written as, but PDF and Word.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Format {
    Html,
    Markdown,
    Text,
}

pub(crate) fn export(app: &mut RustGisApp, format: Format) {
    let (ext, label) = match format {
        Format::Html => ("html", tl!("Web page")),
        Format::Markdown => ("md", "Markdown"),
        Format::Text => ("txt", tl!("Plain text")),
    };
    let bytes = written(app, format).into_bytes();
    let name = document::file_name(app, ext);
    document::save(app, &name, ext, label, bytes);
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A text with its marks as `format` has them.
fn marked(t: &str, format: Format) -> String {
    let mut out = String::new();
    for (s, l) in markup::spans(t) {
        let (a, b) = match format {
            Format::Text => (String::new(), String::new()),
            Format::Markdown => {
                let mut m = String::new();
                for (on, s) in [(l.bold, "**"), (l.italic, "*"), (l.sup, "^"), (l.sub, "~")] {
                    if on {
                        m.push_str(s);
                    }
                }
                (m.clone(), m.chars().rev().collect())
            }
            Format::Html => {
                let on = [(l.bold, "b"), (l.italic, "i"), (l.sup, "sup"), (l.sub, "sub")];
                let on: Vec<&str> = on.iter().filter(|o| o.0).map(|o| o.1).collect();
                (on.iter().map(|t| format!("<{t}>")).collect(), on.iter().rev().map(|t| format!("</{t}>")).collect())
            }
        };
        let s = if format == Format::Html { esc(&s).replace('\n', "<br>\n") } else { s };
        out.push_str(&format!("{a}{s}{b}"));
    }
    out
}

/// The whole document in one text.
pub(crate) fn written(app: &mut RustGisApp, format: Format) -> String {
    document::ready(app);
    let blocks = document::resolved_blocks(app);
    let paper = app.ui.document.paper_look.clone();
    let title = app.ui.document.title.clone();
    // Numbers and citations are a paper's.
    let w = if paper.on { crate::paper::written(&paper, &blocks, crate::paper::For::Print) } else { Default::default() };
    let html = format == Format::Html;
    let md = format == Format::Markdown;
    let mut out: Vec<String> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        let t = if paper.on { w.text.get(i).cloned().unwrap_or_default() } else { b.text.clone() };
        let t = marked(&t, format);
        let number = w.number.get(i).cloned().unwrap_or_default();
        let capped = |out: &mut Vec<String>| {
            let c = if number.is_empty() {
                t.clone()
            } else {
                format!("{}. {t}", if md { format!("**{number}") + "**" } else { number.clone() })
            };
            if !c.trim().is_empty() {
                out.push(if html { format!("<figcaption>{c}</figcaption>") } else { c });
            }
        };
        let tag = |name: &str, t: &str| format!("<{name}>{t}</{name}>");
        match b.kind {
            Kind::Title => out.push(if html {
                tag("h1", &t)
            } else if md {
                format!("# {t}")
            } else {
                t.to_uppercase()
            }),
            Kind::Heading => {
                let n = if number.is_empty() { String::new() } else { format!("{number}. ") };
                let h = format!("{n}{t}");
                let deep = if b.level <= 1 { 2 } else { 3 };
                out.push(if html {
                    tag(&format!("h{deep}"), &h)
                } else if md {
                    format!("{} {h}", "#".repeat(deep))
                } else {
                    h
                });
            }
            Kind::Authors => out.push(if html { format!("<p class=\"authors\">{t}</p>") } else { t }),
            Kind::Abstract | Kind::Keywords => {
                let name = if b.kind == Kind::Abstract { "Abstract" } else { "Keywords" };
                out.push(match format {
                    Format::Html => format!("<p><b>{name}.</b> {t}</p>"),
                    Format::Markdown => format!("**{name}.** {t}"),
                    Format::Text => format!("{name}. {t}"),
                });
            }
            Kind::Text => out.push(if html { tag("p", &t) } else { t }),
            Kind::Bullets | Kind::Numbered => {
                let sep = if html { "<br>\n" } else { "\n" };
                let items: Vec<&str> = t.split(sep).filter(|l| !l.trim().is_empty()).collect();
                let numbered = b.kind == Kind::Numbered;
                out.push(if html {
                    tag(if numbered { "ol" } else { "ul" }, &items.iter().map(|l| tag("li", l.trim())).collect::<String>())
                } else {
                    let sign = |k: usize| if numbered { format!("{}. ", k + 1) } else { "- ".to_string() };
                    items.iter().enumerate().map(|(k, l)| format!("{}{}", sign(k), l.trim())).collect::<Vec<_>>().join("\n")
                });
            }
            Kind::Equation => out.push(match format {
                Format::Html => format!("<p class=\"equation\">\\[{}\\] {number}</p>", esc(&b.text)),
                Format::Markdown => format!("$$\n{}\n$$", b.text),
                Format::Text => format!("    {}    {number}", b.text),
            }),
            Kind::References => {
                let head = if t.trim().is_empty() { "References".to_string() } else { t };
                out.push(if html {
                    tag("h2", &head)
                } else if md {
                    format!("## {head}")
                } else {
                    head
                });
                for (label, e) in &w.list {
                    let e = format!("{}{}", label.as_ref().map(|l| format!("{l} ")).unwrap_or_default(), marked(e, format));
                    out.push(if html { format!("<p class=\"reference\">{e}</p>") } else { e });
                }
            }
            Kind::PageBreak => out.push(if html {
                "<hr>".into()
            } else if md {
                "---".into()
            } else {
                String::new()
            }),
            _ => {
                if html {
                    out.push("<figure>".into());
                }
                if b.kind == Kind::Table {
                    capped(&mut out);
                }
                match document::part(app, b, 160.0) {
                    Some(Part::Table(head, rows)) => out.push(table(&head, &rows, format)),
                    Some(Part::Lines(l)) => out.push(if html { l.iter().map(|l| tag("p", &esc(l))).collect() } else { l.join("\n") }),
                    Some(Part::Picture(png, ..)) => {
                        let data = base64::engine::general_purpose::STANDARD.encode(png);
                        match format {
                            Format::Html => out.push(format!("<img src=\"data:image/png;base64,{data}\" alt=\"\">")),
                            Format::Markdown => out.push(format!("![{}](data:image/png;base64,{data})", t.replace(['[', ']', '\n'], " "))),
                            Format::Text => {}
                        }
                    }
                    Some(Part::Missing(e)) => out.push(if html { tag("p", &esc(&e)) } else { e }),
                    None => {}
                }
                if b.kind != Kind::Table {
                    capped(&mut out);
                }
                if html {
                    out.push("</figure>".into());
                }
            }
        }
    }
    let body = out.join(if html { "\n" } else { "\n\n" });
    if !html {
        return format!("{body}\n");
    }
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title>\n<style>body{{font:17px/1.55 Georgia,'Khmer OS',serif;max-width:46em;margin:2em auto;padding:0 1em;color:#1a1a1a}}h1{{text-align:center;line-height:1.25}}.authors{{text-align:center}}p{{text-align:justify}}figure{{margin:1.6em 0}}img{{max-width:100%}}figcaption{{font-size:.88em;margin:.5em 0}}table{{border-collapse:collapse;width:100%;font-size:.88em;border-top:2px solid;border-bottom:2px solid}}th{{border-bottom:1px solid;text-align:left}}td,th{{padding:.25em .6em;vertical-align:top}}.n{{text-align:right}}.equation{{text-align:center}}.reference{{padding-left:2em;text-indent:-2em;text-align:left}}</style></head><body>\n{body}\n</body></html>\n",
        esc(&title)
    )
}

fn table(head: &[String], rows: &[Vec<String>], format: Format) -> String {
    let (right, _) = crate::paper::columns(head, rows);
    let n = right.len();
    let cell = |r: &[String], c: usize| {
        let t = marked(&markup::read(&crate::paper::cell_text(r.get(c).map_or("", String::as_str))), format);
        if format == Format::Markdown { t.replace('|', "\\|").replace('\n', " ") } else { t }
    };
    let line = |r: &[String]| (0..n).map(|c| cell(r, c)).collect::<Vec<_>>();
    match format {
        Format::Html => {
            let row = |r: &[String], tag: &str| -> String {
                let cells = line(r).into_iter().zip(&right);
                let cells: String = cells.map(|(t, n)| format!("<{tag}{}>{t}</{tag}>", if *n { " class=\"n\"" } else { "" })).collect();
                format!("<tr>{cells}</tr>")
            };
            let body: Vec<String> = rows.iter().map(|r| row(r, "td")).collect();
            format!("<table>\n<thead>{}</thead>\n<tbody>\n{}\n</tbody></table>", row(head, "th"), body.join("\n"))
        }
        Format::Markdown => {
            let rule: Vec<&str> = right.iter().map(|r| if *r { "--:" } else { "---" }).collect();
            let mut out = vec![format!("| {} |", line(head).join(" | ")), format!("| {} |", rule.join(" | "))];
            out.extend(rows.iter().map(|r| format!("| {} |", line(r).join(" | "))));
            out.join("\n")
        }
        Format::Text => {
            let mut out = vec![line(head).join("\t")];
            out.extend(rows.iter().map(|r| line(r).join("\t")));
            out.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_written_out_is_read_back() {
        let mut app = RustGisApp::with_sample();
        let md = "# Drought in Kak\n\nYAM Sarath\n\n## Abstract\n\nIt was dry.\n\n## 1. Data\n\nRain fell over 5 km^2^ of *rice*.\n\nTable 1. Rain\n\n| Year | mm |\n|---|---|\n| 2021 | 1604 |\n| 2022 | 1605 |\n\n- one\n- two\n\n## 2. Results\n\nLess.\n";
        open(&mut app, "kak.md", md.as_bytes());
        let kinds: Vec<Kind> = app.ui.document.blocks.iter().map(|b| b.kind).collect();
        use Kind::*;
        assert_eq!(kinds, [Title, Authors, Abstract, Heading, Text, Table, Bullets, Heading, Text]);
        assert_eq!(app.ui.document.blocks[3].text, "Data");
        assert!(app.ui.document.paper_look.on && app.ui.document.paper_look.numbered);
        let t = &app.ui.document.blocks[5];
        assert_eq!((t.text.as_str(), t.range.as_str()), ("Rain", "'Table 1'!A1:B3"));
        let html = written(&mut app, Format::Html);
        assert!(
            html.contains("<h2>1. Data</h2>")
                && html.contains("5 km<sup>2</sup> of <i>rice</i>")
                && html.contains("<td class=\"n\">1604</td>")
        );
        // Word and the web page give the same back.
        let docx = crate::docx::document(&mut app).unwrap();
        for (name, bytes) in [("a.docx", docx), ("a.html", html.into_bytes())] {
            open(&mut app, name, &bytes);
            let st = &app.ui.document;
            assert!(st.blocks.iter().any(|b| b.kind == Heading && b.text == "Data"), "{name}: {:?}", st.blocks);
            assert!(st.blocks.iter().any(|b| b.kind == Text && b.text == "Rain fell over 5 km^2^ of *rice*."), "{name}: {:?}", st.blocks);
            assert!(st.blocks.iter().any(|b| b.kind == Table && b.text == "Rain"), "{name}: {:?}", st.blocks);
        }
        assert!(written(&mut app, Format::Text).contains("2021\t1604"));
        assert!(written(&mut app, Format::Markdown).contains("| 2021 | 1604 |"));
    }
}
