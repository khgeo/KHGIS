//! Written documents read for the Document: Word (.docx), OpenDocument text (.odt), Markdown,
//! web pages, rich text (.rtf) and plain text, as paragraphs with their marks (`*italic*`,
//! `**bold**`, `km^2^`, `CO~2~`), tables, pictures and equations.

use std::collections::HashMap;

use roxmltree::{Document, Node};

/// A paragraph's part in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Title,
    /// 1 for the document's sections, 2 for what is under them.
    Heading(u8),
    Text,
    Bullet,
    Numbered,
    Caption,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// Its words with their marks; how it is set (0 not told, 1 centred, 2 right, 3 justified).
    Para {
        style: Style,
        text: String,
        align: u8,
    },
    Table(Vec<Vec<String>>),
    /// A picture as it was in the file, and how wide it was, in millimetres (0: not told).
    Picture(Vec<u8>, f64),
    /// As LaTeX.
    Equation(String),
    PageBreak,
}

/// The endings of what [`read`] reads.
pub const EXTENSIONS: [&str; 10] = ["docx", "docm", "odt", "md", "markdown", "html", "htm", "rtf", "txt", "text"];

/// Most pieces read: a book.
const MOST: usize = 20_000;

pub fn is_document(name: &str) -> bool {
    let low = name.to_lowercase();
    low.rsplit_once('.').is_some_and(|(_, e)| EXTENSIONS.contains(&e) && e != "txt" && e != "text")
}

/// Reads a document by what is in it, then by its name.
pub fn read(name: &str, bytes: &[u8]) -> Result<Vec<Piece>, String> {
    let mut out = if bytes.starts_with(b"PK\x03\x04") {
        packed(bytes)?
    } else if bytes.starts_with(b"{\\rtf") {
        rtf(&String::from_utf8_lossy(bytes))
    } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err("an old Word file (.doc): save it in Word as .docx first".into());
    } else if bytes.starts_with(b"%PDF") {
        return Err("a PDF holds pages, not paragraphs: open the Word file it was made from".into());
    } else {
        let text = decode(bytes);
        let low = name.to_lowercase();
        let start = text.trim_start().get(..15).unwrap_or(text.trim_start()).to_lowercase();
        if low.ends_with(".html") || low.ends_with(".htm") || start.starts_with("<!doctype html") || start.starts_with("<html") {
            html(&text)
        } else if low.ends_with(".md") || low.ends_with(".markdown") {
            markdown(&text)
        } else {
            plain(&text)
        }
    };
    out.truncate(MOST);
    // A title set by hand: bold or centred words over everything else.
    let titled = out.iter().any(|p| matches!(p, Piece::Para { style: Style::Title, .. }));
    if let (false, Some(Piece::Para { style, text, align })) = (titled || out.len() < 4, out.first_mut())
        && matches!(style, Style::Text | Style::Heading(_))
        && text.chars().count() < 300
        && (*align == 1 || (text.starts_with("**") && text.ends_with("**")))
    {
        *style = Style::Title;
        *text = text.trim_matches('*').to_string();
    }
    if out.is_empty() { Err("no text in it".into()) } else { Ok(out) }
}

fn decode(bytes: &[u8]) -> String {
    let wide = |le: bool| {
        let units: Vec<u16> = bytes
            .get(2..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(true),
        [0xFE, 0xFF, ..] => wide(false),
        _ => String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_string(),
    }
}

/// How a run of words looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Look {
    bold: bool,
    italic: bool,
    sup: bool,
    sub: bool,
}

/// A paragraph's runs, joined into a marked text.
#[derive(Default)]
struct Runs(Vec<(String, Look)>);

impl Runs {
    fn push(&mut self, t: &str, l: Look) {
        if t.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some(r) if r.1 == l => r.0.push_str(t),
            _ => self.0.push((t.to_string(), l)),
        }
    }

    /// Whether all its words are bold: a heading set by hand.
    fn all_bold(&self) -> bool {
        self.0.iter().any(|r| !r.0.trim().is_empty()) && self.0.iter().all(|r| r.1.bold || r.0.trim().is_empty())
    }

    fn plain(&self) -> String {
        self.0.iter().map(|r| r.0.as_str()).collect::<String>().trim().to_string()
    }

    /// The marks go round words, not the spaces beside them.
    fn marked(&self) -> String {
        let mut out = String::new();
        for (t, l) in &self.0 {
            let words = t.trim();
            // A raised or lowered text is short, and without spaces.
            let short = !words.contains(char::is_whitespace) && words.chars().count() <= 24;
            let mut mark = String::new();
            if l.bold {
                mark.push_str("**");
            }
            if l.italic {
                mark.push('*');
            }
            if l.sup && short {
                mark.push('^');
            } else if l.sub && short {
                mark.push('~');
            }
            if words.is_empty() || mark.is_empty() || words.contains('\n') {
                out.push_str(t);
                continue;
            }
            let lead = t.len() - t.trim_start().len();
            out.push_str(t.get(..lead).unwrap_or_default());
            out.push_str(&mark);
            out.push_str(words);
            out.extend(mark.chars().rev());
            out.push_str(t.get(t.trim_end().len()..).unwrap_or_default());
        }
        out.trim().to_string()
    }
}

// Word and OpenDocument.

fn packed(bytes: &[u8]) -> Result<Vec<Piece>, String> {
    let want = |n: &str| {
        matches!(
            n,
            "word/document.xml" | "word/styles.xml" | "word/numbering.xml" | "word/_rels/document.xml.rels" | "content.xml" | "styles.xml"
        ) || n.starts_with("word/media/")
            || n.starts_with("Pictures/")
    };
    let parts: HashMap<String, Vec<u8>> = crate::zip::read_matching(bytes, want)?.into_iter().collect();
    let text = |n: &str| parts.get(n).map(|b| String::from_utf8_lossy(b).into_owned());
    if let Some(body) = text("word/document.xml") {
        let styles = text("word/styles.xml").unwrap_or_default();
        let numbering = text("word/numbering.xml").unwrap_or_default();
        let rels = text("word/_rels/document.xml.rels").unwrap_or_default();
        return docx(&body, &styles, &numbering, &rels, &parts);
    }
    match text("content.xml") {
        Some(body) => odt(&body, &parts),
        None => Err("not a Word or OpenDocument text file".into()),
    }
}

fn name_is(n: &Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| name_is(c, name))
}

/// An attribute by its own name, whatever its prefix.
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

/// `<w:b/>`, on unless it says off.
fn on(props: Option<Node>, name: &str) -> Option<bool> {
    let n = child(props?, name)?;
    Some(!matches!(attr(n, "val"), Some("0" | "false" | "none" | "off")))
}

/// What a Word style stands for, with its lists.
#[derive(Clone, Copy, Default)]
struct Known {
    style: Option<Style>,
    bold: bool,
    italic: bool,
}

struct Docx<'a> {
    known: HashMap<String, Known>,
    /// Each list's levels that are numbered.
    numbered: HashMap<String, bool>,
    rels: HashMap<String, String>,
    parts: &'a HashMap<String, Vec<u8>>,
    out: Vec<Piece>,
}

fn docx(body: &str, styles: &str, numbering: &str, rels: &str, parts: &HashMap<String, Vec<u8>>) -> Result<Vec<Piece>, String> {
    let doc = Document::parse(body).map_err(|e| e.to_string())?;
    let mut d = Docx { known: HashMap::new(), numbered: HashMap::new(), rels: HashMap::new(), parts, out: Vec::new() };
    if let Ok(s) = Document::parse(styles) {
        let all: Vec<Node> = s.descendants().filter(|n| name_is(n, "style")).collect();
        let mut on_what: HashMap<String, String> = HashMap::new();
        for n in &all {
            let id = attr(*n, "styleId").unwrap_or_default().to_string();
            let name = child(*n, "name").and_then(|c| attr(c, "val")).unwrap_or_default().to_lowercase();
            let level =
                child(*n, "pPr").and_then(|p| child(p, "outlineLvl")).and_then(|c| attr(c, "val")).and_then(|v| v.parse::<u8>().ok());
            let style = match name.as_str() {
                "title" => Some(Style::Title),
                "caption" => Some(Style::Caption),
                n if n.starts_with("list bullet") => Some(Style::Bullet),
                n if n.starts_with("list number") => Some(Style::Numbered),
                n if n.starts_with("heading ") => {
                    Some(Style::Heading(n.trim_start_matches("heading ").parse::<u8>().unwrap_or(1).clamp(1, 2)))
                }
                _ => level.filter(|l| *l < 9).map(|l| Style::Heading((l + 1).min(2))),
            };
            let r = child(*n, "rPr");
            let known = Known { style, bold: on(r, "b") == Some(true), italic: on(r, "i") == Some(true) };
            if let Some(b) = child(*n, "basedOn").and_then(|c| attr(c, "val")) {
                on_what.insert(id.clone(), b.to_string());
            }
            d.known.insert(id, known);
        }
        // A style made from a heading is one.
        for (id, base) in &on_what {
            let mut at = base.clone();
            for _ in 0..8 {
                let Some(found) = d.known.get(&at).copied() else { break };
                if let (Some(s), Some(k)) = (found.style, d.known.get_mut(id)) {
                    k.style = k.style.or(Some(s));
                }
                let Some(next) = on_what.get(&at) else { break };
                at = next.clone();
            }
        }
    }
    if let Ok(n) = Document::parse(numbering) {
        let mut kinds: HashMap<String, bool> = HashMap::new();
        for a in n.descendants().filter(|n| name_is(n, "abstractNum")) {
            let first = a.children().find(|c| name_is(c, "lvl"));
            let format = first.and_then(|l| child(l, "numFmt")).and_then(|f| attr(f, "val")).unwrap_or("bullet");
            kinds.insert(attr(a, "abstractNumId").unwrap_or_default().to_string(), !matches!(format, "bullet" | "none"));
        }
        for a in n.descendants().filter(|n| name_is(n, "num") && n.has_children()) {
            let of = child(a, "abstractNumId").and_then(|c| attr(c, "val")).unwrap_or_default();
            d.numbered.insert(attr(a, "numId").unwrap_or_default().to_string(), kinds.get(of).copied().unwrap_or(false));
        }
    }
    if let Ok(r) = Document::parse(rels) {
        for n in r.descendants().filter(|n| name_is(n, "Relationship")) {
            if let (Some(id), Some(to)) = (attr(n, "Id"), attr(n, "Target")) {
                let to = to.trim_start_matches('/');
                let to = if to.starts_with("word/") { to.to_string() } else { format!("word/{to}") };
                d.rels.insert(id.to_string(), to);
            }
        }
    }
    let body = doc.descendants().find(|n| name_is(n, "body")).ok_or("no text in the Word file")?;
    d.blocks(body, 0);
    Ok(d.out)
}

impl Docx<'_> {
    fn blocks(&mut self, at: Node, deep: usize) {
        if deep > 12 || self.out.len() > MOST {
            return;
        }
        for n in at.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "p" => self.para(n),
                "tbl" => {
                    let rows = self.table(n);
                    // A table of one cell is a box round some text.
                    if rows.len() == 1 && rows.first().is_some_and(|r| r.len() == 1) {
                        for c in n.descendants().filter(|c| name_is(c, "tc")).take(1) {
                            self.blocks(c, deep + 1);
                        }
                    } else if !rows.is_empty() {
                        self.out.push(Piece::Table(rows));
                        // Pictures laid out in a table come after it.
                        for p in n.descendants().filter(|c| name_is(c, "blip")) {
                            self.picture(p);
                        }
                    }
                }
                "sdt" | "sdtContent" | "ins" | "customXml" | "smartTag" => self.blocks(n, deep + 1),
                _ => {}
            }
        }
    }

    fn table(&self, t: Node) -> Vec<Vec<String>> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for tr in t.children().filter(|n| name_is(n, "tr")) {
            let mut row = Vec::new();
            for tc in tr.children().filter(|n| name_is(n, "tc")) {
                let props = child(tc, "tcPr");
                let span = props.and_then(|p| child(p, "gridSpan")).and_then(|s| attr(s, "val")).and_then(|v| v.parse::<usize>().ok());
                let cell: Vec<String> = tc
                    .descendants()
                    .filter(|n| name_is(n, "p"))
                    .map(|p| {
                        let mut r = Runs::default();
                        self.runs(p, Look::default(), &mut r, &mut Vec::new(), 0);
                        // The heading's own weight isn't a mark in its words.
                        if r.all_bold() { r.plain() } else { r.marked() }
                    })
                    .filter(|t| !t.is_empty())
                    .collect();
                row.push(cell.join(" "));
                row.extend(std::iter::repeat_n(String::new(), span.unwrap_or(1).clamp(1, 60) - 1));
            }
            rows.push(row);
        }
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        rows.iter_mut().for_each(|r| r.resize(wide, String::new()));
        rows.retain(|r| r.iter().any(|c| !c.is_empty()));
        rows
    }

    fn picture(&mut self, blip: Node) {
        let Some(bytes) = attr(blip, "embed").and_then(|id| self.rels.get(id)).and_then(|f| self.parts.get(f)) else { return };
        let wide = blip
            .ancestors()
            .find_map(|a| child(a, "extent"))
            .and_then(|e| attr(e, "cx"))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(0.0, |v| v / 36_000.0);
        self.out.push(Piece::Picture(bytes.clone(), wide));
    }

    fn para(&mut self, p: Node) {
        let props = child(p, "pPr");
        let id = props.and_then(|q| child(q, "pStyle")).and_then(|s| attr(s, "val"));
        let known = id.and_then(|i| self.known.get(i)).copied().unwrap_or_default();
        let list = props.and_then(|q| child(q, "numPr")).and_then(|n| child(n, "numId")).and_then(|n| attr(n, "val")).filter(|n| *n != "0");
        let mut r = Runs::default();
        let mut blips = Vec::new();
        self.runs(p, Look::default(), &mut r, &mut blips, 0);
        let equations: Vec<String> = p.children().filter(|n| name_is(n, "oMathPara")).map(|n| scripts(&math(n, 0))).collect();
        for b in blips {
            self.picture(b);
        }
        let align = match props.and_then(|q| child(q, "jc")).and_then(|j| attr(j, "val")) {
            Some("center") => 1,
            Some("right" | "end") => 2,
            Some("both" | "distribute") => 3,
            _ => 0,
        };
        let words = r.plain();
        if !words.is_empty() {
            let style = match (known.style, list) {
                (Some(s @ (Style::Title | Style::Heading(_) | Style::Caption)), _) => s,
                (_, Some(n)) => {
                    if self.numbered.get(n).copied().unwrap_or(false) {
                        Style::Numbered
                    } else {
                        Style::Bullet
                    }
                }
                (Some(s), None) => s,
                (None, None) => by_hand(&words, r.all_bold()),
            };
            // A heading's and a title's weight is their style's.
            let own = matches!(style, Style::Title | Style::Heading(_));
            let text = if own || (known.bold && r.all_bold()) { words } else { r.marked() };
            self.out.push(Piece::Para { style, text, align });
        }
        self.out.extend(equations.into_iter().filter(|e| !e.trim().is_empty()).map(Piece::Equation));
        if p.descendants().any(|n| name_is(&n, "br") && attr(n, "type") == Some("page")) {
            self.out.push(Piece::PageBreak);
        }
    }

    fn runs<'a, 'i>(&self, at: Node<'a, 'i>, look: Look, out: &mut Runs, blips: &mut Vec<Node<'a, 'i>>, deep: usize) {
        if deep > 24 {
            return;
        }
        for n in at.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "r" => {
                    let props = child(n, "rPr");
                    let style = props.and_then(|p| child(p, "rStyle")).and_then(|s| attr(s, "val")).and_then(|i| self.known.get(i));
                    let known = style.copied().unwrap_or_default();
                    let v = props.and_then(|p| child(p, "vertAlign")).and_then(|v| attr(v, "val"));
                    let l = Look {
                        bold: on(props, "b").unwrap_or(known.bold),
                        italic: on(props, "i").unwrap_or(known.italic),
                        sup: v == Some("superscript"),
                        sub: v == Some("subscript"),
                    };
                    if on(props, "vanish") != Some(true) {
                        self.runs(n, l, out, blips, deep + 1);
                    }
                }
                "t" => out.push(n.text().unwrap_or_default(), look),
                "tab" if at.tag_name().name() == "r" => out.push("\t", look),
                "br" if attr(n, "type").is_none() => out.push("\n", look),
                "noBreakHyphen" => out.push("\u{2011}", look),
                "blip" => blips.push(n),
                "oMath" => out.push(&said(n, 0), Look::default()),
                // What was taken out, a field's own words, another copy of a picture, and a
                // whole equation, read apart.
                "del" | "moveFrom" | "instrText" | "Fallback" | "oMathPara" | "pPr" | "rPr" | "txbxContent" => {}
                _ => self.runs(n, look, out, blips, deep + 1),
            }
        }
    }
}

/// A paragraph without a style of its own: bold and short, it is a heading set by hand.
fn by_hand(words: &str, bold: bool) -> Style {
    let digits = words.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>();
    let parts = digits.split('.').filter(|p| !p.is_empty()).count();
    if captioned(words) {
        Style::Caption
    } else if bold && words.chars().count() < 100 && !words.ends_with(['.', ':', ',', ';', '។']) {
        Style::Heading(if parts > 1 { 2 } else { 1 })
    } else {
        Style::Text
    }
}

/// Whether it is a figure's or table's title: `Figure 3. …`.
fn captioned(t: &str) -> bool {
    uncaptioned(t).is_some() && t.chars().count() < 600
}

/// `Figure 3. The study area` without its number; none for what isn't a caption.
pub fn uncaptioned(t: &str) -> Option<&str> {
    let t = t.trim_start_matches('*');
    let low = t.get(..14.min(t.len())).unwrap_or(t).to_lowercase();
    let word = ["figure", "fig.", "table", "រូបភាពទី", "តារាងទី"].iter().find(|w| low.starts_with(**w) || t.starts_with(**w))?;
    let rest = t.get(word.len()..)?.trim_start_matches([' ', '\u{a0}']);
    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit() || ('០'..='៩').contains(&c));
    if after.len() == rest.len() {
        return None;
    }
    let after = after.trim_start_matches(|c: char| c.is_ascii_lowercase() && !after.starts_with(' ')).trim_start_matches('*');
    let said = after.strip_prefix(['.', ':', '–', '-', '។'])?;
    Some(said.trim_start_matches(['*', ' ']))
}

/// Office's equation as LaTeX.
fn math(n: Node, deep: usize) -> String {
    if deep > 40 {
        return String::new();
    }
    let all = |n: Node| n.children().filter(Node::is_element).map(|c| math(c, deep + 1)).collect::<Vec<_>>().concat();
    let part = |name: &str| child(n, name).map(all).unwrap_or_default();
    let chr = |props: &str, name: &str| child(n, props).and_then(|p| child(p, name)).and_then(|c| attr(c, "val")).map(str::to_string);
    match n.tag_name().name() {
        "t" => n.text().unwrap_or_default().chars().map(sign).collect(),
        "f" => format!("\\frac{{{}}}{{{}}}", part("num"), part("den")),
        "sSup" => format!("{{{}}}^{{{}}}", part("e"), part("sup")),
        "sSub" => format!("{{{}}}_{{{}}}", part("e"), part("sub")),
        "sSubSup" => format!("{{{}}}_{{{}}}^{{{}}}", part("e"), part("sub"), part("sup")),
        "rad" => format!("\\sqrt{{{}}}", part("e")),
        "nary" => {
            let s = match chr("naryPr", "chr").as_deref() {
                Some("∏") => "\\prod",
                Some("∑") => "\\sum",
                _ => "\\int",
            };
            format!("{s}_{{{}}}^{{{}}} {}", part("sub"), part("sup"), part("e"))
        }
        "acc" | "bar" => {
            let s = match chr("accPr", "chr").as_deref() {
                Some("\u{302}") | None if n.tag_name().name() == "acc" => "\\hat",
                _ => "\\bar",
            };
            format!("{s}{{{}}}", part("e"))
        }
        "d" => {
            let open = chr("dPr", "begChr").unwrap_or_else(|| "(".into());
            let shut = chr("dPr", "endChr").unwrap_or_else(|| ")".into());
            let inner: Vec<String> = n.children().filter(|c| name_is(c, "e")).map(all).collect();
            format!("{open}{}{shut}", inner.join(", "))
        }
        "func" => format!("{} {}", part("fName"), part("e")),
        "rPr" | "ctrlPr" | "naryPr" | "fPr" | "dPr" | "accPr" | "sSubPr" | "sSupPr" | "radPr" | "deg" => String::new(),
        _ => all(n),
    }
}

/// `NDVI_p95`, typed as one word, with its whole foot lowered.
fn scripts(t: &str) -> String {
    let mut out = String::with_capacity(t.len() + 8);
    let mut c = t.chars().peekable();
    while let Some(ch) = c.next() {
        out.push(ch);
        if !matches!(ch, '_' | '^') {
            continue;
        }
        let mut word = String::new();
        while let Some(x) = c.next_if(|x| x.is_alphanumeric()) {
            word.push(x);
        }
        out.push_str(&if word.chars().count() > 1 { format!("{{{word}}}") } else { word });
    }
    out
}

/// An equation within a line, as words: `α~wet~`, `a/b`.
fn said(n: Node, deep: usize) -> String {
    if deep > 40 {
        return String::new();
    }
    let all = |n: Node| n.children().filter(Node::is_element).map(|c| said(c, deep + 1)).collect::<Vec<_>>().concat();
    let part = |name: &str| child(n, name).map(all).unwrap_or_default();
    match n.tag_name().name() {
        "t" => n.text().unwrap_or_default().to_string(),
        "f" => format!("{}/{}", part("num"), part("den")),
        "sSup" => format!("{}^{}^", part("e"), part("sup")),
        "sSub" => format!("{}~{}~", part("e"), part("sub")),
        "rad" => format!("√({})", part("e")),
        "d" => format!("({})", all(n)),
        "rPr" | "ctrlPr" | "deg" => String::new(),
        _ => all(n),
    }
}

fn sign(c: char) -> String {
    let s = match c {
        '×' => "\\times ",
        '·' | '∙' => "\\cdot ",
        '÷' => "\\div ",
        '±' => "\\pm ",
        '≤' => "\\leq ",
        '≥' => "\\geq ",
        '≠' => "\\neq ",
        '≈' => "\\approx ",
        '−' => "-",
        'α' => "\\alpha ",
        'β' => "\\beta ",
        'γ' => "\\gamma ",
        'δ' => "\\delta ",
        'ε' => "\\varepsilon ",
        'κ' => "\\kappa ",
        'λ' => "\\lambda ",
        'μ' => "\\mu ",
        'π' => "\\pi ",
        'ρ' => "\\rho ",
        'σ' => "\\sigma ",
        'τ' => "\\tau ",
        'θ' => "\\theta ",
        '%' | '#' | '&' | '\\' | '{' | '}' => return format!("\\{c}"),
        c => return c.to_string(),
    };
    s.to_string()
}

fn odt(body: &str, parts: &HashMap<String, Vec<u8>>) -> Result<Vec<Piece>, String> {
    let doc = Document::parse(body).map_err(|e| e.to_string())?;
    // The looks its own styles stand for.
    let mut looks: HashMap<String, (Look, u8)> = HashMap::new();
    for s in doc.descendants().filter(|n| name_is(n, "style")) {
        let t = child(s, "text-properties");
        let p = child(s, "paragraph-properties").and_then(|p| attr(p, "text-align"));
        let raised = t.and_then(|t| attr(t, "text-position")).unwrap_or_default();
        let look = Look {
            bold: t.and_then(|t| attr(t, "font-weight")) == Some("bold"),
            italic: t.and_then(|t| attr(t, "font-style")) == Some("italic"),
            sup: raised.starts_with("super"),
            sub: raised.starts_with("sub"),
        };
        let align = match p {
            Some("center") => 1,
            Some("end" | "right") => 2,
            Some("justify") => 3,
            _ => 0,
        };
        looks.insert(attr(s, "name").unwrap_or_default().to_string(), (look, align));
    }
    fn runs<'a, 'i>(at: Node<'a, 'i>, look: Look, looks: &HashMap<String, (Look, u8)>, out: &mut Runs, pics: &mut Vec<Node<'a, 'i>>) {
        for n in at.children() {
            if n.is_text() {
                out.push(n.text().unwrap_or_default(), look);
                continue;
            }
            match n.tag_name().name() {
                "span" => {
                    let own = attr(n, "style-name").and_then(|s| looks.get(s)).map_or(look, |l| l.0);
                    runs(n, own, looks, out, pics);
                }
                "s" => out.push(&" ".repeat(attr(n, "c").and_then(|c| c.parse::<usize>().ok()).unwrap_or(1).min(200)), look),
                "tab" => out.push("\t", look),
                "line-break" => out.push("\n", look),
                "image" => pics.push(n),
                "note" | "annotation" => {}
                _ => runs(n, look, looks, out, pics),
            }
        }
    }
    struct Odt<'p> {
        looks: HashMap<String, (Look, u8)>,
        parts: &'p HashMap<String, Vec<u8>>,
        out: Vec<Piece>,
    }
    impl Odt<'_> {
        fn walk(&mut self, at: Node, list: Option<Style>, deep: usize) {
            if deep > 24 || self.out.len() > MOST {
                return;
            }
            for n in at.children().filter(Node::is_element) {
                match n.tag_name().name() {
                    "h" | "p" => {
                        let mut r = Runs::default();
                        let mut pics = Vec::new();
                        runs(n, Look::default(), &self.looks, &mut r, &mut pics);
                        for p in pics {
                            if let Some(b) = attr(p, "href").and_then(|h| self.parts.get(h.trim_start_matches("./"))) {
                                self.out.push(Piece::Picture(b.clone(), 0.0));
                            }
                        }
                        let words = r.plain();
                        if words.is_empty() {
                            continue;
                        }
                        let name = attr(n, "style-name").unwrap_or_default();
                        let align = self.looks.get(name).map_or(0, |l| l.1);
                        let style = if n.tag_name().name() == "h" {
                            Style::Heading(attr(n, "outline-level").and_then(|l| l.parse::<u8>().ok()).unwrap_or(1).clamp(1, 2))
                        } else if name == "Title" {
                            Style::Title
                        } else {
                            list.unwrap_or_else(|| by_hand(&words, r.all_bold()))
                        };
                        let own = matches!(style, Style::Title | Style::Heading(_));
                        self.out.push(Piece::Para { style, text: if own { words } else { r.marked() }, align });
                    }
                    "list" => self.walk(n, Some(list.unwrap_or(Style::Bullet)), deep + 1),
                    "table" => {
                        let rows: Vec<Vec<String>> = n
                            .descendants()
                            .filter(|r| name_is(r, "table-row"))
                            .map(|r| {
                                r.children()
                                    .filter(|c| name_is(c, "table-cell") || name_is(c, "covered-table-cell"))
                                    .map(|c| {
                                        let all: Vec<String> = c
                                            .descendants()
                                            .filter(|p| name_is(p, "p"))
                                            .map(|p| {
                                                let mut r = Runs::default();
                                                runs(p, Look::default(), &self.looks, &mut r, &mut Vec::new());
                                                if r.all_bold() { r.plain() } else { r.marked() }
                                            })
                                            .collect();
                                        all.join(" ")
                                    })
                                    .collect()
                            })
                            .collect();
                        if !rows.is_empty() {
                            self.out.push(Piece::Table(rows));
                        }
                    }
                    "sequence-decls" | "forms" | "tracked-changes" => {}
                    _ => self.walk(n, list, deep + 1),
                }
            }
        }
    }
    let body = doc.descendants().find(|n| name_is(n, "text") && n.parent().is_some_and(|p| name_is(&p, "body")));
    let mut o = Odt { looks, parts, out: Vec::new() };
    o.walk(body.ok_or("no text in the OpenDocument file")?, None, 0);
    Ok(o.out)
}

// Text.

fn plain(text: &str) -> Vec<Piece> {
    let text = text.replace("\r\n", "\n");
    text.split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| Piece::Para { style: if captioned(p) { Style::Caption } else { Style::Text }, text: p.to_string(), align: 0 })
        .collect()
}

fn markdown(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut fenced = false;
    let mut equation: Option<String> = None;
    let mut titled = false;
    fn flush(out: &mut Vec<Piece>, para: &mut Vec<String>, rows: &mut Vec<Vec<String>>) {
        if !para.is_empty() {
            let text = para.join(" ");
            let style = if captioned(&text) { Style::Caption } else { Style::Text };
            out.push(Piece::Para { style, text, align: 0 });
            para.clear();
        }
        if !rows.is_empty() {
            let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
            rows.iter_mut().for_each(|r| r.resize(wide, String::new()));
            out.push(Piece::Table(std::mem::take(rows)));
        }
    }
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(e) = &mut equation {
            if let Some(last) = line.strip_suffix("$$") {
                e.push_str(last);
                out.extend(equation.take().map(Piece::Equation));
            } else {
                e.push_str(line);
                e.push(' ');
            }
            continue;
        }
        if line.starts_with("```") {
            flush(&mut out, &mut para, &mut rows);
            fenced = !fenced;
            continue;
        }
        if fenced {
            out.push(Piece::Para { style: Style::Text, text: raw.to_string(), align: 0 });
            continue;
        }
        if line.is_empty() {
            flush(&mut out, &mut para, &mut rows);
            continue;
        }
        if let Some(rest) = line.strip_prefix("$$") {
            flush(&mut out, &mut para, &mut rows);
            match rest.strip_suffix("$$") {
                Some(e) => out.push(Piece::Equation(e.trim().to_string())),
                None => equation = Some(format!("{rest} ")),
            }
            continue;
        }
        let marks = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&marks) && line.get(marks..).is_some_and(|r| r.starts_with(' ')) {
            flush(&mut out, &mut para, &mut rows);
            let text = line.get(marks..).unwrap_or_default().trim().trim_end_matches('#').trim().replace("**", "");
            // The first `#` is the document's name where the sections are `##`.
            let style = if marks == 1 && !titled && out.is_empty() { Style::Title } else { Style::Heading(if marks <= 2 { 1 } else { 2 }) };
            titled = true;
            out.push(Piece::Para { style, text, align: 0 });
            continue;
        }
        if line.starts_with('|') {
            if !para.is_empty() {
                flush(&mut out, &mut para, &mut rows);
            }
            let cells: Vec<String> =
                line.trim_matches('|').replace("\\|", "\u{1}").split('|').map(|c| c.trim().replace('\u{1}', "|")).collect();
            if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|x| matches!(x, '-' | ':'))) {
                rows.push(cells);
            }
            continue;
        }
        if !rows.is_empty() {
            flush(&mut out, &mut para, &mut rows);
        }
        if line.chars().filter(|c| !c.is_whitespace()).all(|c| c == '-') && line.len() >= 3 {
            flush(&mut out, &mut para, &mut rows);
            continue;
        }
        let bullet = ["- ", "* ", "+ ", "• "].iter().find_map(|m| line.strip_prefix(m));
        let number = line
            .split_once(['.', ')'])
            .filter(|(n, r)| !n.is_empty() && n.len() < 4 && n.chars().all(|c| c.is_ascii_digit()) && r.starts_with(' '));
        if let Some(t) = bullet {
            flush(&mut out, &mut para, &mut rows);
            out.push(Piece::Para { style: Style::Bullet, text: t.trim().to_string(), align: 0 });
        } else if let Some((_, t)) = number {
            flush(&mut out, &mut para, &mut rows);
            out.push(Piece::Para { style: Style::Numbered, text: t.trim().to_string(), align: 0 });
        } else {
            para.push(line.trim_start_matches("> ").to_string());
        }
    }
    flush(&mut out, &mut para, &mut rows);
    out
}

/// A web page's words: forgiving, as pages are.
fn html(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut r = Runs::default();
    let mut look = Look::default();
    let mut style = Style::Text;
    let mut lists: Vec<Style> = Vec::new();
    let mut table: Option<Vec<Vec<String>>> = None;
    let mut rest = text;
    fn flush(out: &mut Vec<Piece>, r: &mut Runs, style: Style) {
        let words = r.plain();
        if !words.is_empty() {
            let own = matches!(style, Style::Title | Style::Heading(_));
            let style = if style == Style::Text { by_hand(&words, r.all_bold()) } else { style };
            out.push(Piece::Para { style, text: if own { words } else { r.marked() }, align: 0 });
        }
        r.0.clear();
    }
    while let Some(i) = rest.find('<') {
        let said: String = entities(rest.get(..i).unwrap_or_default());
        let mut words = String::new();
        for (k, w) in said.split(char::is_whitespace).enumerate() {
            if k > 0 && !words.ends_with(' ') {
                words.push(' ');
            }
            words.push_str(w);
        }
        if !(words == " " && r.0.is_empty()) {
            r.push(&words, look);
        }
        rest = rest.get(i..).unwrap_or_default();
        if rest.starts_with("<!--") {
            rest = rest.find("-->").and_then(|e| rest.get(e + 3..)).unwrap_or_default();
            continue;
        }
        let Some(e) = rest.find('>') else { break };
        let tag = rest.get(1..e).unwrap_or_default();
        rest = rest.get(e + 1..).unwrap_or_default();
        let shut = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split([' ', '/', '\n', '\t']).next().unwrap_or_default().to_lowercase();
        match name.as_str() {
            "script" | "style" | "head" | "svg" if !shut => {
                let end = format!("</{name}");
                rest = rest.to_lowercase().find(&end).and_then(|k| rest.get(k..)).unwrap_or_default();
            }
            "b" | "strong" => look.bold = !shut,
            "i" | "em" => look.italic = !shut,
            "sup" => look.sup = !shut,
            "sub" => look.sub = !shut,
            "br" => r.push("\n", look),
            "table" if table.is_none() && !shut => {
                flush(&mut out, &mut r, style);
                table = Some(Vec::new());
            }
            "table" => {
                if let Some(mut t) = table.take() {
                    t.retain(|r| !r.is_empty());
                    let wide = t.iter().map(Vec::len).max().unwrap_or(0);
                    t.iter_mut().for_each(|r| r.resize(wide, String::new()));
                    if !t.is_empty() {
                        out.push(Piece::Table(t));
                    }
                }
                r.0.clear();
            }
            "tr" if !shut => {
                if let Some(t) = &mut table {
                    t.push(Vec::new());
                }
            }
            "td" | "th" => {
                if shut && let Some(row) = table.as_mut().and_then(|t| t.last_mut()) {
                    row.push(if r.all_bold() { r.plain() } else { r.marked() });
                }
                r.0.clear();
            }
            "img" => {
                if let Some(b) = tag.split_once("base64,").and_then(|(_, d)| d.split(['"', '\'']).next()) {
                    let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b.trim());
                    if let Ok(bytes) = bytes {
                        flush(&mut out, &mut r, style);
                        out.push(Piece::Picture(bytes, 0.0));
                    }
                }
            }
            "ul" | "ol" => {
                if shut {
                    lists.pop();
                } else {
                    lists.push(if name == "ol" { Style::Numbered } else { Style::Bullet });
                }
            }
            _ if table.is_some() => {}
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                flush(&mut out, &mut r, style);
                let first = name == "h1" && !out.iter().any(|p| matches!(p, Piece::Para { style: Style::Title, .. }));
                style = match (shut, first, name.as_str()) {
                    (true, ..) => Style::Text,
                    (_, true, _) => Style::Title,
                    (_, _, "h1" | "h2") => Style::Heading(1),
                    _ => Style::Heading(2),
                };
            }
            "figcaption" | "caption" | "li" | "p" | "div" | "section" | "article" | "blockquote" | "pre" | "figure" => {
                flush(&mut out, &mut r, style);
                if !matches!(style, Style::Title | Style::Heading(_)) {
                    style = match name.as_str() {
                        "li" if !shut => lists.last().copied().unwrap_or(Style::Bullet),
                        "figcaption" | "caption" if !shut => Style::Caption,
                        _ => Style::Text,
                    };
                }
            }
            _ => {}
        }
    }
    r.push(&entities(rest), look);
    flush(&mut out, &mut r, style);
    out
}

fn entities(t: &str) -> String {
    if !t.contains('&') {
        return t.to_string();
    }
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find('&') {
        out.push_str(rest.get(..i).unwrap_or_default());
        rest = rest.get(i..).unwrap_or_default();
        let Some(e) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = rest.get(1..).unwrap_or_default();
            continue;
        };
        let name = rest.get(1..e).unwrap_or_default();
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "rsquo" => Some('’'),
            "lsquo" => Some('‘'),
            "rdquo" => Some('”'),
            "ldquo" => Some('“'),
            "hellip" => Some('…'),
            "deg" => Some('°'),
            "times" => Some('×'),
            "plusmn" => Some('±'),
            "micro" => Some('µ'),
            n => n
                .strip_prefix("#x")
                .or(n.strip_prefix("#X"))
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| n.strip_prefix('#').map(str::parse::<u32>))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(rest.get(..=e).unwrap_or_default()),
        }
        rest = rest.get(e + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// Rich text: its words, their weight and slant, and its paragraphs.
fn rtf(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut r = Runs::default();
    let mut look = Look::default();
    let mut stack: Vec<(Look, bool)> = Vec::new();
    let mut skip = false;
    let mut row: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut c = text.chars().peekable();
    // What follows `\u1234` for readers that don't know it.
    let mut stand_in = 0;
    let flush = |out: &mut Vec<Piece>, r: &mut Runs| {
        let words = r.plain();
        if !words.is_empty() {
            let style = by_hand(&words, r.all_bold());
            let own = matches!(style, Style::Heading(_));
            out.push(Piece::Para { style, text: if own { words } else { r.marked() }, align: 0 });
        }
        r.0.clear();
    };
    while let Some(ch) = c.next() {
        match ch {
            '{' => stack.push((look, skip)),
            '}' => (look, skip) = stack.pop().unwrap_or_default(),
            '\\' => {
                let Some(&n) = c.peek() else { break };
                if n == '\'' {
                    c.next();
                    let hex: String = [c.next(), c.next()].into_iter().flatten().collect();
                    if stand_in > 0 {
                        stand_in -= 1;
                    } else if let (false, Ok(b)) = (skip, u8::from_str_radix(&hex, 16)) {
                        let t = match b {
                            0x91 => '‘',
                            0x92 => '’',
                            0x93 => '“',
                            0x94 => '”',
                            0x96 => '–',
                            0x97 => '—',
                            b => char::from(b),
                        };
                        r.push(&t.to_string(), look);
                    }
                    continue;
                }
                if !n.is_ascii_alphabetic() {
                    c.next();
                    match n {
                        '*' => skip = true,
                        '~' => r.push("\u{a0}", look),
                        '\\' | '{' | '}' if !skip => r.push(&n.to_string(), look),
                        _ => {}
                    }
                    continue;
                }
                let mut word = String::new();
                while let Some(x) = c.next_if(char::is_ascii_alphabetic) {
                    word.push(x);
                }
                let mut number = String::new();
                while let Some(x) = c.next_if(|x| x.is_ascii_digit() || (*x == '-' && number.is_empty())) {
                    number.push(x);
                }
                c.next_if(|x| *x == ' ');
                let is = number != "0";
                match word.as_str() {
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header" | "footer" | "object" | "listtable" => skip = true,
                    "b" => look.bold = is,
                    "i" => look.italic = is,
                    "super" => look.sup = is,
                    "sub" => look.sub = is,
                    "nosupersub" => (look.sup, look.sub) = (false, false),
                    "plain" => look = Look::default(),
                    "u" => {
                        let code = number.parse::<i32>().unwrap_or(0);
                        let code = if code < 0 { code + 65_536 } else { code };
                        if let (false, Some(x)) = (skip, u32::try_from(code).ok().and_then(char::from_u32)) {
                            r.push(&x.to_string(), look);
                        }
                        stand_in = 1;
                    }
                    "tab" if !skip => r.push("\t", look),
                    "line" if !skip => r.push("\n", look),
                    "cell" => {
                        row.push(if r.all_bold() { r.plain() } else { r.marked() });
                        r.0.clear();
                    }
                    "row" => rows.push(std::mem::take(&mut row)),
                    "par" | "sect" if !skip => {
                        if !rows.is_empty() {
                            out.push(Piece::Table(std::mem::take(&mut rows)));
                        }
                        flush(&mut out, &mut r);
                    }
                    _ => {}
                }
            }
            '\n' | '\r' => {}
            x if !skip => {
                if stand_in > 0 {
                    stand_in -= 1;
                } else {
                    r.push(&x.to_string(), look);
                }
            }
            _ => {}
        }
    }
    if !rows.is_empty() {
        out.push(Piece::Table(rows));
    }
    flush(&mut out, &mut r);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(style: Style, text: &str) -> Piece {
        Piece::Para { style, text: text.into(), align: 0 }
    }

    #[test]
    fn a_word_file_is_read_with_its_marks_tables_and_equations() {
        let body = r#"<w:document xmlns:w="w" xmlns:m="m" xmlns:r="r" xmlns:a="a" xmlns:wp="wp"><w:body>
<w:p><w:pPr><w:pStyle w:val="T"/><w:jc w:val="center"/></w:pPr><w:r><w:t>Rice</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="H1x"/></w:pPr><w:r><w:t>Methods</w:t></w:r></w:p>
<w:p><w:pPr><w:jc w:val="both"/></w:pPr><w:r><w:t xml:space="preserve">An area of 5 km</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>2</w:t></w:r><w:del><w:r><w:t>gone</w:t></w:r></w:del><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve"> Oryza sativa </w:t></w:r><w:r><w:t>grows.</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>first</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Class</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>ha</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>Water</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>12</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<w:p><m:oMathPara><m:oMath><m:r><m:t>y=</m:t></m:r><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:sSub><m:e><m:r><m:t>b</m:t></m:r></m:e><m:sub><m:r><m:t>i</m:t></m:r></m:sub></m:sSub></m:den></m:f></m:oMath></m:oMathPara></w:p>
<w:p><w:r><wp:inline><wp:extent cx="3600000" cy="1"/><a:blip r:embed="rId4"/></wp:inline></w:r></w:p>
<w:p><w:r><w:t>Figure 1. The study area</w:t></w:r></w:p>
</w:body></w:document>"#;
        let styles = r#"<w:styles xmlns:w="w"><w:style w:styleId="T"><w:name w:val="Title"/></w:style><w:style w:styleId="H1"><w:name w:val="heading 1"/></w:style><w:style w:styleId="H1x"><w:name w:val="mine"/><w:basedOn w:val="H1"/></w:style></w:styles>"#;
        let numbering = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="0"><w:lvl><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="3"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;
        let rels = r#"<Relationships><Relationship Id="rId4" Target="media/a.png"/></Relationships>"#;
        let file = |n: &str, t: &str| (n.to_string(), t.as_bytes().to_vec());
        let zip = crate::zip::write(&[
            file("word/document.xml", body),
            file("word/styles.xml", styles),
            file("word/numbering.xml", numbering),
            file("word/_rels/document.xml.rels", rels),
            file("word/media/a.png", "png"),
        ])
        .unwrap();
        let got = read("paper.docx", &zip).unwrap();
        assert_eq!(got[0], Piece::Para { style: Style::Title, text: "Rice".into(), align: 1 });
        assert_eq!(got[1], para(Style::Heading(1), "Methods"));
        assert_eq!(got[2], Piece::Para { style: Style::Text, text: "An area of 5 km^2^ *Oryza sativa* grows.".into(), align: 3 });
        assert_eq!(got[3], para(Style::Numbered, "first"));
        assert_eq!(got[4], Piece::Table(vec![vec!["Class".into(), "ha".into()], vec!["Water".into(), "12".into()]]));
        assert_eq!(got[5], Piece::Equation(r"y=\frac{a}{{b}_{i}}".into()));
        assert_eq!(got[6], Piece::Picture(b"png".to_vec(), 100.0));
        assert_eq!(got[7], para(Style::Caption, "Figure 1. The study area"));
        assert_eq!(uncaptioned("Figure 1. The study area"), Some("The study area"));
        assert_eq!(uncaptioned("**Table 2:** Areas"), Some("Areas"));
        assert!(uncaptioned("Figure 3 shows the areas").is_none() && uncaptioned("Tables of 3").is_none());
    }

    #[test]
    fn markdown_web_pages_and_rich_text_are_read() {
        let md = "# Drought\n\nTwo lines\nof one.\n\n## Data\n\n- a\n- b\n\n1. one\n\n| x | y |\n|---|--:|\n| 1 | 2 |\n\n$$\nx^2\n$$\n";
        let got = read("a.md", md.as_bytes()).unwrap();
        let table = Piece::Table(vec![vec!["x".into(), "y".into()], vec!["1".into(), "2".into()]]);
        assert_eq!(
            got,
            [
                para(Style::Title, "Drought"),
                para(Style::Text, "Two lines of one."),
                para(Style::Heading(1), "Data"),
                para(Style::Bullet, "a"),
                para(Style::Bullet, "b"),
                para(Style::Numbered, "one"),
                table.clone(),
                Piece::Equation(" x^2 ".into()),
            ]
        );
        let web = "<html><head><title>no</title></head><body><h1>Drought</h1><p>CO<sub>2</sub> &amp; <b>heat</b>\n rise</p><ol><li>one</li></ol><table><tr><th>x</th><th>y</th></tr><tr><td>1</td><td>2</td></tr></table></body></html>";
        let got = read("a.html", web.as_bytes()).unwrap();
        assert_eq!(got, [para(Style::Title, "Drought"), para(Style::Text, "CO~2~ & **heat** rise"), para(Style::Numbered, "one"), table]);
        let rich = r"{\rtf1{\fonttbl{\f0 Times;}}{\b Results}\par Yield \i fell\i0  in 2025 \u8211- badly.\par}";
        assert_eq!(
            read("a.rtf", rich.as_bytes()).unwrap(),
            [para(Style::Heading(1), "Results"), para(Style::Text, "Yield *fell* in 2025 – badly.")]
        );
        let hand = b"<p align=center><b>Drought seen from space, in one commune of Cambodia, over five years of rain and of the lack of it</b></p><p>a</p><p>b</p><p>c</p>";
        assert!(
            matches!(&read("t.html", hand).unwrap()[0], Piece::Para { style: Style::Title, text, .. } if text.starts_with("Drought seen"))
        );
        assert_eq!(scripts("VCI=NDVI_p95-x_i"), "VCI=NDVI_{p95}-x_i");
        assert!(read("a.doc", &[0xD0, 0xCF, 0x11, 0xE0]).unwrap_err().contains(".docx"));
        assert!(read("a.txt", b"  ").is_err());
    }
}
