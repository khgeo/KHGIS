//! The Document tab's Word export: a `.docx` written from the document's blocks, with Word's own
//! title, heading and list styles, real tables, and charts, map pictures and layout pages as
//! pictures, so the document goes on being edited in Word. Khmer text takes a Khmer font.

use crate::RustGisApp;
use crate::document::{Kind, Part};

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

const NUMBERING: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;

/// A Word document being written: its body so far and its pictures.
#[derive(Default)]
pub struct Writer {
    body: String,
    media: Vec<(String, Vec<u8>)>,
}

/// The page's margins, in millimetres.
const MARGIN: f64 = 25.4;

impl Writer {
    /// Adds `blocks` (their placeholders filled in already) to the body.
    pub fn add(&mut self, app: &mut RustGisApp, blocks: &[crate::document::Block]) {
        let (w, h) = app.ui.document.page();
        let content_w = w - 2.0 * MARGIN;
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

    pub fn page_break(&mut self) {
        self.body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
    }

    /// The `.docx` file.
    pub fn finish(self, app: &RustGisApp) -> Result<Vec<u8>, String> {
        let (w, h) = app.ui.document.page();
        let landscape = app.ui.document.landscape;
        let title = app.ui.document.title.clone();
        let Writer { body, media } = self;
        let orient = if landscape { " w:orient=\"landscape\"" } else { "" };
        let m = twips(MARGIN);
        let sect = format!(
            "<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"{orient}/><w:pgMar w:top=\"{m}\" w:right=\"{m}\" w:bottom=\"{m}\" w:left=\"{m}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr>",
            twips(w),
            twips(h)
        );
        let document = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body>{body}{sect}</w:body></w:document>"#
        );
        let image_rels: String = media
            .iter()
            .enumerate()
            .map(|(i, (name, _))| format!(r#"<Relationship Id="rIdImg{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{name}"/>"#, i + 1))
            .collect();
        let rels = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
    <Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rIdNumbering" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>{image_rels}</Relationships>"#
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
            ("word/styles.xml".to_string(), STYLES.as_bytes().to_vec()),
            ("word/numbering.xml".to_string(), NUMBERING.as_bytes().to_vec()),
            ("word/_rels/document.xml.rels".to_string(), rels.into_bytes()),
            ("docProps/core.xml".to_string(), core.into_bytes()),
        ];
        entries.extend(media.into_iter().map(|(name, png)| (format!("word/media/{name}"), png)));
        rustgis_engine::data::zip::write(&entries)
    }
}

/// The document as a `.docx` file: its blocks, their placeholders filled in.
pub fn document(app: &mut RustGisApp) -> Result<Vec<u8>, String> {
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
