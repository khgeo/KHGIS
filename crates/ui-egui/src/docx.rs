//! The Document tab's Word export: a `.docx` written from the document's blocks, with Word's own
//! title, heading and list styles, real tables, and charts, map pictures and layout pages as
//! pictures, so the document goes on being edited in Word. Khmer text takes a Khmer font.

use crate::RustGisApp;
use crate::document::{Kind, Part};
use rustgis_engine::map::equation::Node;
use rustgis_engine::map::markup;

/// Text as XML text.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // Characters XML 1.0 can't hold are left out.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

/// A run of text (tabs and line breaks as Word writes them).
fn run(text: &str, bold: bool) -> String {
    run_with(text, if bold { "<w:b/><w:bCs/>" } else { "" })
}

/// [`run`] with the run's properties (`rPr`'s contents) given.
fn run_with(text: &str, rpr: &str) -> String {
    let props = if rpr.is_empty() { String::new() } else { format!("<w:rPr>{rpr}</w:rPr>") };
    let mut parts = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            parts.push("<w:br/>".to_string());
        }
        // A tab as Word's own: the text's indents and columns line up as they did.
        let cells: Vec<String> = line.split('\t').map(|c| format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(c))).collect();
        parts.push(cells.join("<w:tab/>"));
    }
    format!("<w:r>{props}{}</w:r>", parts.concat())
}

/// A paragraph in `style` with a text block's own look: its font, weight, slant, colour, size
/// and alignment.
fn look_para(style: Option<&str>, text: &str, look: &crate::document::Look) -> String {
    let mut ppr = style.map(|s| format!("<w:pStyle w:val=\"{s}\"/>")).unwrap_or_default();
    match look.align {
        1 => ppr.push_str("<w:jc w:val=\"center\"/>"),
        2 => ppr.push_str("<w:jc w:val=\"right\"/>"),
        3 => ppr.push_str("<w:jc w:val=\"both\"/>"),
        _ => {}
    }
    let mut rpr = String::new();
    if !look.font.is_empty() {
        let f = esc(&look.font);
        rpr.push_str(&format!("<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>"));
    }
    if look.bold {
        rpr.push_str("<w:b/><w:bCs/>");
    }
    if look.italic {
        rpr.push_str("<w:i/><w:iCs/>");
    }
    if let Some(c) = look.color {
        rpr.push_str(&format!("<w:color w:val=\"{:02X}{:02X}{:02X}\"/>", c[0], c[1], c[2]));
    }
    if look.size > 0.0 {
        let half = (f64::from(look.size) * 2.0).round().clamp(2.0, 3276.0) as u32;
        rpr.push_str(&format!("<w:sz w:val=\"{half}\"/><w:szCs w:val=\"{half}\"/>"));
    }
    let ppr = if ppr.is_empty() { String::new() } else { format!("<w:pPr>{ppr}</w:pPr>") };
    format!("<w:p>{ppr}{}</w:p>", run_with(text, &rpr))
}

fn para(style: Option<&str>, text: &str) -> String {
    let p = style.map(|s| format!("<w:pPr><w:pStyle w:val=\"{s}\"/></w:pPr>")).unwrap_or_default();
    format!("<w:p>{p}{}</w:p>", run(text, false))
}

/// Millimetres in EMU (pictures) and twentieths of a point (pages).
fn emu(mm: f64) -> u64 {
    (mm.max(1.0) * 36_000.0).round() as u64
}
fn twips(mm: f64) -> u64 {
    (mm.max(1.0) * 56.692_913).round() as u64
}

fn table(head: &[String], rows: &[Vec<String>], content_w: f64) -> String {
    let n = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
    let col = twips(content_w) / n as u64;
    let border = |side: &str| format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"A6A6A6\"/>");
    let borders: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|s| border(s)).collect();
    let cell = |text: &str, head: bool| {
        let shade = if head { "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"E4E8EE\"/>" } else { "" };
        format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"{col}\" w:type=\"dxa\"/>{shade}</w:tcPr><w:p><w:pPr><w:spacing w:before=\"20\" w:after=\"20\"/></w:pPr>{}</w:p></w:tc>",
            run(text, head)
        )
    };
    let row = |r: &[String], head: bool| {
        let cells: String = (0..n).map(|i| cell(r.get(i).map_or("", String::as_str), head)).collect();
        let props = if head { "<w:trPr><w:tblHeader/></w:trPr>" } else { "" };
        format!("<w:tr>{props}{cells}</w:tr>")
    };
    let grid: String = (0..n).map(|_| format!("<w:gridCol w:w=\"{col}\"/>")).collect();
    let body: String = std::iter::once(row(head, true)).chain(rows.iter().map(|r| row(r, false))).collect();
    format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>{borders}</w:tblBorders></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{body}</w:tbl><w:p/>"
    )
}

fn picture(rid: &str, id: usize, w_mm: f64, h_mm: f64) -> String {
    let (cx, cy) = (emu(w_mm), emu(h_mm));
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Picture {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="image{id}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Khmer OS Siemreap"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US" w:bidi="km-KH"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="8" w:space="4" w:color="3B82C4"/></w:pBdr><w:spacing w:after="240"/></w:pPr><w:rPr><w:rFonts w:cs="Khmer OS Muol Light"/><w:sz w:val="48"/><w:szCs w:val="40"/><w:color w:val="222222"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="320" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="30"/><w:szCs w:val="28"/><w:color w:val="3B82C4"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="25"/><w:szCs w:val="24"/><w:color w:val="222222"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:spacing w:after="60"/><w:ind w:left="720" w:hanging="360"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:i/><w:sz w:val="18"/><w:color w:val="6B7280"/></w:rPr></w:style></w:styles>"#;

/// [`STYLES`] for a paper: Times, black, its lines apart as set.
fn paper_styles(pt: f32, spacing: f64) -> String {
    let half = (f64::from(pt) * 2.0).round() as u32;
    let line = (spacing * 240.0).round() as u32;
    let style = |id: &str, name: &str, ppr: &str, rpr: &str| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>"#
        )
    };
    let size = |n: u32| format!(r#"<w:sz w:val="{n}"/><w:szCs w:val="{n}"/>"#);
    let single = r#"w:line="240" w:lineRule="auto""#;
    let styles = [
        style(
            "Title",
            "Title",
            &format!(r#"<w:spacing w:after="240" {single}/><w:jc w:val="center"/>"#),
            &format!("<w:b/><w:bCs/>{}", size(half + 10)),
        ),
        style("Authors", "Authors", &format!(r#"<w:spacing w:after="120" {single}/><w:jc w:val="center"/>"#), ""),
        style(
            "Heading1",
            "heading 1",
            r#"<w:keepNext/><w:spacing w:before="240" w:after="120"/><w:jc w:val="left"/><w:outlineLvl w:val="0"/>"#,
            &format!("<w:b/><w:bCs/>{}", size(half + 2)),
        ),
        style(
            "Heading2",
            "heading 2",
            r#"<w:keepNext/><w:spacing w:before="200" w:after="80"/><w:jc w:val="left"/><w:outlineLvl w:val="1"/>"#,
            "<w:b/><w:bCs/><w:i/><w:iCs/>",
        ),
        style(
            "ListBullet",
            "List Bullet",
            r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:spacing w:after="60"/><w:ind w:left="720" w:hanging="360"/>"#,
            "",
        ),
        style(
            "Caption",
            "caption",
            &format!(r#"<w:spacing w:before="80" w:after="200" {single}/><w:jc w:val="both"/>"#),
            &size(half.saturating_sub(4).max(14)),
        ),
        style(
            "Bibliography",
            "Bibliography",
            &format!(r#"<w:spacing w:after="80" {single}/><w:ind w:left="567" w:hanging="567"/><w:jc w:val="left"/>"#),
            &size(half.saturating_sub(2).max(14)),
        ),
    ];
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Times New Roman" w:cs="Khmer OS Siemreap"/>{}<w:lang w:val="en-US" w:bidi="km-KH"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="{line}" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/><w:pPr><w:jc w:val="both"/></w:pPr></w:style>{}</w:styles>"#,
        size(half),
        styles.concat()
    )
}

/// A field Word works out itself: what it is, and what it says now.
fn field(what: &str, now: &str, rpr: &str) -> String {
    let props = if rpr.is_empty() { String::new() } else { format!("<w:rPr>{rpr}</w:rPr>") };
    let ch = |kind: &str| format!("<w:r>{props}<w:fldChar w:fldCharType=\"{kind}\"/></w:r>");
    format!(
        "{}<w:r>{props}<w:instrText xml:space=\"preserve\"> {} </w:instrText></w:r>{}{}{}",
        ch("begin"),
        esc(what),
        ch("separate"),
        run_with(now, rpr),
        ch("end")
    )
}

/// Marked text ([`markup`]) as runs, its cross references as fields.
fn runs(t: &str, base: &str) -> String {
    let mut out = String::new();
    let mut look = markup::Look::default();
    let (mut text, mut of) = (String::new(), String::new());
    let mut naming = false;
    let props = |l: markup::Look| {
        // In the order Word has them: weight, slope, then the rest.
        let (bold, italic) = ("<w:b/><w:bCs/>", "<w:i/><w:iCs/>");
        let mut p = String::new();
        if l.bold || base.contains(bold) {
            p.push_str(bold);
        }
        if l.italic || base.contains(italic) {
            p.push_str(italic);
        }
        p.push_str(&base.replace(bold, "").replace(italic, ""));
        if l.sup {
            p.push_str("<w:vertAlign w:val=\"superscript\"/>");
        } else if l.sub {
            p.push_str("<w:vertAlign w:val=\"subscript\"/>");
        }
        p
    };
    for c in t.chars() {
        let was = look;
        if !look.switch(c) {
            if naming {
                of.push(c)
            } else {
                text.push(c)
            }
            continue;
        }
        if c == markup::FIELD_TEXT {
            naming = false;
            continue;
        }
        let piece = std::mem::take(&mut text);
        if c == markup::FIELD_END {
            out.push_str(&field(&format!("REF {} \\h \\* MERGEFORMAT", std::mem::take(&mut of)), &piece, &props(was)));
        } else if !piece.is_empty() {
            out.push_str(&run_with(&piece, &props(was)));
        }
        naming = c == markup::FIELD;
    }
    if !text.is_empty() {
        out.push_str(&run_with(&text, &props(look)));
    }
    out
}

fn styled(style: Option<&str>, ppr: &str, runs: &str) -> String {
    let s = style.map(|s| format!("<w:pStyle w:val=\"{s}\"/>")).unwrap_or_default();
    format!("<w:p><w:pPr>{s}{ppr}</w:pPr>{runs}</w:p>")
}

/// `inside` with a bookmark round it, for cross references.
fn marked(b: &crate::document::Block, id: usize, inside: &str) -> String {
    match crate::paper::cross_key(b) {
        Some(k) => format!(
            "<w:bookmarkStart w:id=\"{id}\" w:name=\"{}\"/>{inside}<w:bookmarkEnd w:id=\"{id}\"/>",
            esc(&crate::paper::bookmark(&k))
        ),
        None => inside.to_string(),
    }
}

/// A caption: `Figure 1.` numbered by Word, and what it says.
fn caption(b: &crate::document::Block, id: usize, number: &str, text: &str, keep: bool) -> String {
    let bold = "<w:b/><w:bCs/>";
    let (word, n) = number.rsplit_once(' ').unwrap_or(("Figure", number));
    let label = format!(
        "{}{}",
        run_with(&format!("{word}\u{a0}"), bold),
        field(&format!("SEQ {} \\* ARABIC", if word == "Table" { "Table" } else { "Figure" }), n, bold)
    );
    let ppr = if keep { "<w:keepNext/>" } else { "" };
    styled(Some("Caption"), ppr, &format!("{}{}{}", marked(b, id, &label), run_with(". ", bold), runs(text.trim(), "")))
}

/// A paper's table: ruled over and under its headings and at its foot.
fn ruled(head: &[String], rows: &[Vec<String>], content_w: f64, pt: f32) -> String {
    let (right, shares) = crate::paper::columns(head, rows);
    let all: f64 = shares.iter().sum::<f64>().max(1.0);
    let wide: Vec<u64> = shares.iter().map(|s| twips(content_w * s / all)).collect();
    let half = ((f64::from(pt) - 2.0).max(7.0) * 2.0).round() as u32;
    let rule = |side: &str, w: u8| format!("<w:{side} w:val=\"single\" w:sz=\"{w}\" w:space=\"0\" w:color=\"000000\"/>");
    let row = |r: &[String], head: bool, last: bool| {
        let cells: String = (0..wide.len())
            .map(|c| {
                let mut edge = String::new();
                if head {
                    edge.push_str(&rule("top", 12));
                }
                if head || last {
                    edge.push_str(&rule("bottom", if last { 12 } else { 6 }));
                }
                let edge = if edge.is_empty() { edge } else { format!("<w:tcBorders>{edge}</w:tcBorders>") };
                let jc = if right.get(c).copied().unwrap_or(false) { "right" } else { "left" };
                let size = format!("{}<w:sz w:val=\"{half}\"/><w:szCs w:val=\"{half}\"/>", if head { "<w:b/><w:bCs/>" } else { "" });
                let t = r.get(c).map_or("", String::as_str).trim();
                let t = match t.strip_prefix('-') {
                    Some(n) if n.starts_with(|c: char| c.is_ascii_digit()) => format!("−{n}"),
                    _ => t.to_string(),
                };
                format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>{edge}</w:tcPr><w:p><w:pPr><w:spacing w:before=\"30\" w:after=\"30\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"{jc}\"/></w:pPr>{}</w:p></w:tc>",
                    wide.get(c).copied().unwrap_or(1000),
                    run_with(&t, &size)
                )
            })
            .collect();
        let props = if head { "<w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>" } else { "<w:trPr><w:cantSplit/></w:trPr>" };
        format!("<w:tr>{props}{cells}</w:tr>")
    };
    let grid: String = wide.iter().map(|w| format!("<w:gridCol w:w=\"{w}\"/>")).collect();
    let n = rows.len();
    let body: String = rows.iter().enumerate().map(|(k, r)| row(r, false, k + 1 == n)).collect();
    format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:jc w:val=\"center\"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{}{body}</w:tbl><w:p><w:pPr><w:spacing w:after=\"120\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr></w:p>",
        row(head, true, n == 0)
    )
}

/// An equation as Word's own.
fn math(n: &Node) -> String {
    let run = |t: &str, upright: bool| {
        let sty = if upright { "<m:rPr><m:sty m:val=\"p\"/></m:rPr>" } else { "" };
        format!(
            "<m:r>{sty}<w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/></w:rPr><m:t xml:space=\"preserve\">{}</m:t></m:r>",
            esc(t)
        )
    };
    let part = |tag: &str, n: Option<&Node>| format!("<m:{tag}>{}</m:{tag}>", n.map(math).unwrap_or_default());
    match n {
        Node::Row(all) => all.iter().map(math).collect(),
        Node::Var(t) => run(t, false),
        Node::Text(t) | Node::Sign(t) | Node::Mark(t) => run(t, true),
        Node::Space => run("\u{2009}", true),
        Node::Frac(a, b) => format!("<m:f>{}{}</m:f>", part("num", Some(a)), part("den", Some(b))),
        Node::Root(e, degree) => {
            let hide = if degree.is_none() { "<m:radPr><m:degHide m:val=\"1\"/></m:radPr>" } else { "" };
            format!("<m:rad>{hide}{}{}</m:rad>", part("deg", degree.as_deref()), part("e", Some(e)))
        }
        Node::Script(e, low, high) => {
            let (tag, mut inside) = match (low, high) {
                (Some(_), Some(_)) => ("sSubSup", part("e", Some(e))),
                (Some(_), None) => ("sSub", part("e", Some(e))),
                _ => ("sSup", part("e", Some(e))),
            };
            if low.is_some() {
                inside.push_str(&part("sub", low.as_deref()));
            }
            if high.is_some() {
                inside.push_str(&part("sup", high.as_deref()));
            }
            format!("<m:{tag}>{inside}</m:{tag}>")
        }
        Node::Big(sign, low, high) => {
            let mut pr = format!("<m:chr m:val=\"{sign}\"/>");
            if sign != "∫" {
                pr.push_str("<m:limLoc m:val=\"undOvr\"/>");
            }
            if low.is_none() {
                pr.push_str("<m:subHide m:val=\"1\"/>");
            }
            if high.is_none() {
                pr.push_str("<m:supHide m:val=\"1\"/>");
            }
            format!("<m:nary><m:naryPr>{pr}</m:naryPr>{}{}<m:e/></m:nary>", part("sub", low.as_deref()), part("sup", high.as_deref()))
        }
        Node::Fence(a, e, b) => {
            format!("<m:d><m:dPr><m:begChr m:val=\"{}\"/><m:endChr m:val=\"{}\"/></m:dPr>{}</m:d>", esc(a), esc(b), part("e", Some(e)))
        }
        Node::Over('\u{304}', e) => format!("<m:bar><m:barPr><m:pos m:val=\"top\"/></m:barPr>{}</m:bar>", part("e", Some(e))),
        Node::Over(c, e) => format!("<m:acc><m:accPr><m:chr m:val=\"{c}\"/></m:accPr>{}</m:acc>", part("e", Some(e))),
    }
}

/// An equation in the middle, its number at the right.
fn equation(b: &crate::document::Block, id: usize, number: &str, content_w: f64) -> String {
    let inside = match rustgis_engine::map::equation::read(&b.text) {
        Ok(n) => format!("<m:oMathPara><m:oMath>{}</m:oMath></m:oMathPara>", math(&n)),
        Err(e) => run(&format!("⚠ {e}"), false),
    };
    let n = number.trim_matches(['(', ')']);
    let n = marked(b, id, &format!("{}{}{}", run("(", false), field("SEQ Equation \\* ARABIC", n, ""), run(")", false)));
    let cell = |share: f64, jc: &str, t: &str| {
        format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:vAlign w:val=\"center\"/></w:tcPr><w:p><w:pPr><w:jc w:val=\"{jc}\"/></w:pPr>{t}</w:p></w:tc>",
            twips(content_w * share)
        )
    };
    let grid: String = [0.1, 0.8, 0.1].iter().map(|s| format!("<w:gridCol w:w=\"{}\"/>", twips(content_w * s))).collect();
    format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid><w:tr>{}{}{}</w:tr></w:tbl>{}",
        cell(0.1, "left", ""),
        cell(0.8, "center", &inside),
        cell(0.1, "right", &n),
        "<w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"120\" w:lineRule=\"exact\"/></w:pPr></w:p>"
    )
}

const NUMBERING: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;

/// A Word document being written: its body so far and its pictures.
#[derive(Default)]
pub struct Writer {
    body: String,
    media: Vec<(String, Vec<u8>)>,
    /// The bookmarks made.
    marks: usize,
}

/// The page's margins, in millimetres.
const MARGIN: f64 = 25.4;

impl Writer {
    /// Adds `blocks` (their placeholders filled in already) to the body.
    pub fn add(&mut self, app: &mut RustGisApp, blocks: &[crate::document::Block]) {
        let (w, h) = app.ui.document.page();
        let content_w = w - 2.0 * MARGIN;
        if app.ui.document.paper_look.on {
            self.add_paper(app, blocks, (content_w, h));
            return;
        }
        for b in blocks {
            if !b.look.is_plain() && matches!(b.kind, Kind::Title | Kind::Heading | Kind::Text) {
                let style = match b.kind {
                    Kind::Title => Some("Title"),
                    Kind::Heading if b.level <= 1 => Some("Heading1"),
                    Kind::Heading => Some("Heading2"),
                    _ => None,
                };
                for p in b.text.split("\n\n") {
                    self.body.push_str(&look_para(style, p, &b.look));
                }
                continue;
            }
            match b.kind {
                Kind::Title => self.body.push_str(&para(Some("Title"), &b.text)),
                Kind::Heading => self.body.push_str(&para(Some(if b.level <= 1 { "Heading1" } else { "Heading2" }), &b.text)),
                Kind::Text => {
                    for p in b.text.split("\n\n") {
                        self.body.push_str(&para(None, p));
                    }
                }
                Kind::Bullets => {
                    for item in b.text.lines().filter(|l| !l.trim().is_empty()) {
                        self.body.push_str(&para(Some("ListBullet"), item.trim()));
                    }
                }
                Kind::Numbered => {
                    for (n, item) in b.text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                        self.body.push_str(&para(None, &format!("{}.  {}", n + 1, item.trim())));
                    }
                }
                Kind::Authors | Kind::Abstract | Kind::Keywords => self.body.push_str(&para(None, &b.text)),
                Kind::Equation => {
                    let inside = rustgis_engine::map::equation::read(&b.text).map(|n| math(&n)).unwrap_or_default();
                    self.body.push_str(&format!("<w:p><m:oMathPara><m:oMath>{inside}</m:oMath></m:oMathPara></w:p>"));
                }
                Kind::References => {}
                Kind::PageBreak => self.page_break(),
                _ => match crate::document::part(app, b, content_w) {
                    Some(Part::Table(head, rows)) => self.body.push_str(&table(&head, &rows, content_w)),
                    Some(Part::Lines(lines)) => {
                        for l in lines {
                            self.body.push_str(&para(None, &l));
                        }
                    }
                    Some(Part::Picture(png, pw, ph)) => {
                        // No wider than the text, nor taller than the page.
                        let k = (content_w / pw.max(1.0)).min((h - 2.0 * MARGIN) / ph.max(1.0)).min(1.0);
                        let id = self.media.len() + 1;
                        let rid = format!("rIdImg{id}");
                        self.body.push_str(&picture(&rid, id, pw * k, ph * k));
                        if b.kind == Kind::Map && !b.text.trim().is_empty() {
                            self.body.push_str(&para(Some("Caption"), &b.text));
                        }
                        self.media.push((format!("image{id}.png"), png));
                    }
                    Some(Part::Missing(e)) => self.body.push_str(&para(None, &format!("⚠ {e}"))),
                    None => {}
                },
            }
        }
    }

    /// Adds a paper's blocks: numbered and cross-referred by Word's own fields.
    fn add_paper(&mut self, app: &mut RustGisApp, blocks: &[crate::document::Block], (content_w, h): (f64, f64)) {
        let p = app.ui.document.paper_look.clone();
        let w = crate::paper::written(&p, blocks, crate::paper::For::Word);
        for (i, b) in blocks.iter().enumerate() {
            // (Unlike in the reports of an atlas, which a paper isn't, block by block one bookmark.)
            self.marks += 1;
            let id = self.marks;
            let t = w.text.get(i).map_or("", String::as_str);
            let number = w.number.get(i).map_or("", String::as_str);
            let look = {
                let l = &b.look;
                let mut s = String::new();
                if l.bold {
                    s.push_str("<w:b/><w:bCs/>");
                }
                if l.italic {
                    s.push_str("<w:i/><w:iCs/>");
                }
                if let Some(c) = l.color {
                    s.push_str(&format!("<w:color w:val=\"{:02X}{:02X}{:02X}\"/>", c[0], c[1], c[2]));
                }
                if l.size > 0.0 {
                    let half = (f64::from(l.size) * 2.0).round().clamp(2.0, 3276.0) as u32;
                    s.push_str(&format!("<w:sz w:val=\"{half}\"/><w:szCs w:val=\"{half}\"/>"));
                }
                s
            };
            let jc = match b.look.align {
                1 => "<w:jc w:val=\"center\"/>",
                2 => "<w:jc w:val=\"right\"/>",
                3 => "<w:jc w:val=\"both\"/>",
                4 => "<w:jc w:val=\"left\"/>",
                _ => "",
            };
            let bold = "<w:b/><w:bCs/>";
            let one = match b.kind {
                Kind::Title => styled(Some("Title"), jc, &runs(t, &look)),
                Kind::Authors => t.lines().map(|l| styled(Some("Authors"), jc, &runs(l, &look))).collect(),
                Kind::Abstract => {
                    format!("{}{}", styled(None, "<w:keepNext/>", &run_with("Abstract", bold)), styled(None, jc, &runs(t, &look)))
                }
                Kind::Keywords => styled(None, jc, &format!("{}{}", run_with("Keywords: ", bold), runs(t, &look))),
                Kind::Heading => {
                    let n = if number.is_empty() {
                        String::new()
                    } else {
                        format!("{}{}", marked(b, id, &run_with(number, &look)), run_with(".\u{a0}", &look))
                    };
                    styled(Some(if b.level <= 1 { "Heading1" } else { "Heading2" }), jc, &format!("{n}{}", runs(t, &look)))
                }
                Kind::Text => t.split("\n\n").map(|l| styled(None, jc, &runs(l, &look))).collect(),
                Kind::Bullets => {
                    t.lines().filter(|l| !l.trim().is_empty()).map(|l| styled(Some("ListBullet"), "", &runs(l.trim(), &look))).collect()
                }
                Kind::Numbered => t
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .enumerate()
                    .map(|(k, l)| {
                        let ind = "<w:tabs><w:tab w:val=\"left\" w:pos=\"720\"/></w:tabs><w:ind w:left=\"720\" w:hanging=\"360\"/>";
                        styled(None, ind, &format!("{}{}", run_with(&format!("{}.\t", k + 1), &look), runs(l.trim(), &look)))
                    })
                    .collect(),
                Kind::Equation => equation(b, id, number, content_w),
                Kind::PageBreak => {
                    self.page_break();
                    continue;
                }
                Kind::References => {
                    let head = if t.trim().is_empty() { "References" } else { t };
                    let list: String = w
                        .list
                        .iter()
                        .map(|(label, e)| {
                            let label = label.as_ref().map(|l| run_with(&format!("{l}\t"), "")).unwrap_or_default();
                            styled(Some("Bibliography"), "", &format!("{label}{}", runs(e, "")))
                        })
                        .collect();
                    format!("{}{list}", styled(Some("Heading1"), "", &runs(head, "")))
                }
                _ => {
                    let over = if b.kind == Kind::Table { caption(b, id, number, t, true) } else { String::new() };
                    let made = match crate::document::part(app, b, content_w) {
                        Some(Part::Table(head, rows)) => ruled(&head, &rows, content_w, p.pt),
                        Some(Part::Lines(lines)) => lines.iter().map(|l| para(None, l)).collect(),
                        Some(Part::Picture(png, pw, ph)) => {
                            let wide = if b.wide > 0.0 { b.wide.min(content_w) } else { content_w };
                            let k = (wide / pw.max(1.0)).min((h - 2.0 * MARGIN) * 0.85 / ph.max(1.0));
                            let n = self.media.len() + 1;
                            let pic = picture(&format!("rIdImg{n}"), n, pw * k, ph * k);
                            self.media.push((format!("image{n}.png"), png));
                            let pic = pic.replacen("<w:pPr>", "<w:pPr><w:keepNext/>", 1);
                            if number.is_empty() { pic } else { format!("{pic}{}", caption(b, id, number, t, false)) }
                        }
                        Some(Part::Missing(e)) => para(None, &format!("⚠ {e}")),
                        None => String::new(),
                    };
                    format!("{over}{made}")
                }
            };
            self.body.push_str(&one);
        }
    }

    pub fn page_break(&mut self) {
        self.body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
    }

    /// The `.docx` file.
    pub fn finish(self, app: &RustGisApp) -> Result<Vec<u8>, String> {
        let (w, h) = app.ui.document.page();
        let landscape = app.ui.document.landscape;
        let title = app.ui.document.title.clone();
        let look = app.ui.document.paper_look.clone();
        let Writer { body, media, .. } = self;
        // A paper has its pages' numbers, and its lines' where asked.
        let foot = if look.on { "<w:footerReference w:type=\"default\" r:id=\"rIdFooter\"/>" } else { "" };
        let lines = if look.on && look.line_numbers { "<w:lnNumType w:countBy=\"1\" w:restart=\"continuous\"/>" } else { "" };
        let orient = if landscape { " w:orient=\"landscape\"" } else { "" };
        let m = twips(MARGIN);
        let sect = format!(
            "<w:sectPr>{foot}<w:pgSz w:w=\"{}\" w:h=\"{}\"{orient}/><w:pgMar w:top=\"{m}\" w:right=\"{m}\" w:bottom=\"{m}\" w:left=\"{m}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>{lines}</w:sectPr>",
            twips(w),
            twips(h)
        );
        let document = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body>{body}{sect}</w:body></w:document>"#
        );
        let image_rels: String = media
            .iter()
            .enumerate()
            .map(|(i, (name, _))| format!(r#"<Relationship Id="rIdImg{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{name}"/>"#, i + 1))
            .collect();
        let foot_rel = if look.on {
            r#"<Relationship Id="rIdFooter" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>"#
        } else {
            ""
        };
        let rels = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rIdNumbering" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>{foot_rel}{image_rels}</Relationships>"#
        );
        let core = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>KHGIS</dc:creator></cp:coreProperties>"#,
            esc(&title)
        );
        let mut entries = vec![
            (
                "[Content_Types].xml".to_string(),
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#
                    .to_vec(),
            ),
            (
                "_rels/.rels".to_string(),
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
                    .to_vec(),
            ),
            ("word/document.xml".to_string(), document.into_bytes()),
            ("word/styles.xml".to_string(), if look.on { paper_styles(look.pt, look.spacing).into_bytes() } else { STYLES.as_bytes().to_vec() }),
            ("word/numbering.xml".to_string(), NUMBERING.as_bytes().to_vec()),
            ("word/_rels/document.xml.rels".to_string(), rels.into_bytes()),
            ("docProps/core.xml".to_string(), core.into_bytes()),
        ];
        if look.on {
            let number = styled(None, "<w:jc w:val=\"center\"/>", &field("PAGE", "1", ""));
            let foot = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:ftr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{number}</w:ftr>"
            );
            entries.push(("word/footer1.xml".to_string(), foot.into_bytes()));
            if let Some(types) = entries.first_mut() {
                let part = "<Override PartName=\"/word/footer1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/></Types>";
                types.1 = String::from_utf8_lossy(&types.1).replace("</Types>", part).into_bytes();
            }
        }
        entries.extend(media.into_iter().map(|(name, png)| (format!("word/media/{name}"), png)));
        rustgis_engine::data::zip::write(&entries)
    }
}

/// The document as a `.docx` file: its blocks, their placeholders filled in.
pub fn document(app: &mut RustGisApp) -> Result<Vec<u8>, String> {
    crate::document::ready(app);
    let blocks = crate::document::resolved_blocks(app);
    let mut w = Writer::default();
    w.add(app, &blocks);
    w.finish(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_and_tables_have_every_cell() {
        assert_eq!(esc("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
        let t = table(&["A".into(), "B".into()], &[vec!["1".into()]], 160.0);
        assert_eq!(t.matches("<w:tc>").count(), 4, "a short row is filled out");
        assert!(run("x\ny", true).contains("<w:br/>"));
        assert!(run("\tindented", false).contains("<w:tab/><w:t xml:space=\"preserve\">indented"));
        let look = crate::document::Look { bold: true, size: 14.0, color: Some([0xC0, 0, 0]), align: 1, ..Default::default() };
        let p = look_para(None, "x", &look);
        assert!(p.contains("<w:jc w:val=\"center\"/>") && p.contains("<w:sz w:val=\"28\"/>") && p.contains("C00000"), "{p}");
        assert_eq!(emu(10.0), 360_000);
    }
}
