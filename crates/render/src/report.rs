//! Draws reports: a [`Doc`]'s blocks flowed onto pages (column headings repeated at the top of
//! each page, headings kept with what follows, long text split between pages), with a page
//! number footer. Layout sections are drawn as whole pages by the layout renderer.

use rustgis_map::layout::Layout;
use rustgis_map::markup::{self, Look};
use rustgis_map::report::{Block, Doc, Rich, Ruled};
use rustgis_map::{Map, Rgba};
use tiny_skia::{Pixmap, PixmapPaint, Rect, Transform};

use crate::{paint, text};

/// Page margins and the footer band, in millimetres.
const MARGIN: f64 = 15.0;
const FOOTER: f64 = 8.0;
/// Most pages a report runs to.
pub const MAX_PAGES: usize = 5000;
/// Indent of related records.
const INDENT: f64 = 8.0;
/// Largest picture box, in millimetres.
const PICTURE_H: f64 = 70.0;
/// The heading of a record's attachment list.
const ATTACHMENTS: &str = "Attachments";
/// Most bars a chart draws.
const MAX_BARS: usize = 25;

const DARK: Rgba = Rgba::rgb(0x22, 0x22, 0x22);
const DIM: Rgba = Rgba::rgb(0x6B, 0x72, 0x80);
const ACCENT: Rgba = Rgba::rgb(0x3B, 0x82, 0xC4);
const BAND: Rgba = Rgba::rgb(0xE4, 0xE8, 0xEE);

/// One page of a report.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// Blocks flowed down the page.
    Flow(Vec<Placed>),
    /// A layout (by index in the project's layouts) as the whole page.
    Layout(usize),
}

/// A block placed on a page: its top and height in millimetres, and for text the lines that
/// fell on this page.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub block: usize,
    pub y: f64,
    pub h: f64,
    pub lines: Vec<String>,
}

/// Text width in millimetres at `pt` points, as layouts and reports draw it.
pub fn width_mm(s: &str, pt: f32, bold: bool) -> f64 {
    text::measure(s, pt, bold) as f64 * 25.4 / 96.0
}

/// [`width_mm`] in the serif a layout draws a `"font": "serif"` text in (the sans where no serif is
/// installed): the ink's width, which the line has to hold.
pub fn serif_width_mm(s: &str, pt: f32, bold: bool) -> f64 {
    let (lo, hi) = text::styled_extent(s, pt * 1.33, text::Face { bold, italic: false, serif: true, family: None }, 0.0);
    f64::from((hi - lo).max(0.0)) * 25.4 / 96.0
}

/// Point size and line height (mm) of each kind of block.
fn style(b: &Block) -> (f32, bool, f64) {
    match b {
        Block::Title(_) => (18.0, true, 11.0),
        Block::Heading { level: 0, .. } => (12.5, true, 8.0),
        Block::Heading { .. } => (10.5, true, 7.0),
        Block::Columns(_) => (8.5, true, 5.5),
        Block::SubColumns(_) => (7.5, true, 4.6),
        Block::SubRow(_) => (7.5, false, 4.4),
        Block::Stats(_) | Block::Attachments(_) => (8.5, false, 4.8),
        Block::Styled { pt, bold, .. } => (pt.clamp(4.0, 96.0), *bold, f64::from(pt.clamp(4.0, 96.0)) * 0.56),
        _ => (9.0, false, 5.0),
    }
}

/// Splits text into lines no wider than `w` millimetres at `pt` points: whole words, a word wider
/// than the line broken across lines.
pub fn wrap(s: &str, w: f64, pt: f32) -> Vec<String> {
    wrap_with(s, w, |t| width_mm(t, pt, false))
}

/// [`wrap`] with the width of a piece of text (in mm) measured by `width`: bold text, or text whose
/// tokens are filled in only when it is drawn. Every line of the text: its work grows with the
/// text's length, each word measured on a line no wider than `w`.
pub fn wrap_with(s: &str, w: f64, width: impl Fn(&str) -> f64) -> Vec<String> {
    wrap_lines(s, w, width, usize::MAX)
}

/// [`wrap_with`] that stops once it has `max` lines and one more with text, which tells a caller
/// the text goes on (a layout text draws 200 and says it is cut past them, #2346): lines with
/// nothing but spaces (no-break ones too) from `max` on are left out, so the one past it always
/// has ink. Its measures are bounded by the lines it returns (past `max`, the blank start of a
/// word is skipped unmeasured), and every word in them is broken to the width.
pub fn wrap_lines(s: &str, w: f64, width: impl Fn(&str) -> f64, max: usize) -> Vec<String> {
    let past = |out: &[String]| out.len() > max;
    let keep = |out: &mut Vec<String>, line: String| {
        if out.len() < max || line.chars().any(|c| !c.is_whitespace()) {
            out.push(line);
        }
    };
    let mut out = Vec::new();
    'text: for para in s.lines() {
        let mut line = String::new();
        // Khmer words, which no space parts.
        let pieces = words(para).flat_map(|w| {
            let ends = crate::khmer::breaks(w);
            let n = ends.len();
            (0..=n).map(move |k| {
                let from = k.checked_sub(1).and_then(|k| ends.get(k)).copied().unwrap_or(0);
                (k > 0, w.get(from..ends.get(k).copied().unwrap_or(w.len())).unwrap_or_default())
            })
        });
        for (close, word) in pieces {
            if past(&out) {
                break 'text;
            }
            // A word wider than the line (a long URL…) is broken across lines: the most of its
            // characters that fit, found by doubling then halving from its start, so a piece
            // costs a few measures of about its own length, not of the rest of the word (a long
            // word in a box narrower than a few letters stays cheap, #2346).
            let mut word = word;
            // Past the limit only ink is kept, so a blank start is skipped without measuring it.
            if out.len() >= max {
                word = word.trim_start();
            }
            while word.chars().nth(1).is_some() && !past(&out) {
                let prefix = |k: usize| word.char_indices().nth(k).map_or(word, |(i, _)| &word[..i]);
                let (mut fits, mut probe) = (1, 2);
                let mut over = loop {
                    let p = prefix(probe);
                    if width(p) > w {
                        break probe;
                    }
                    if p.len() == word.len() {
                        break 0;
                    }
                    (fits, probe) = (probe, probe * 2);
                };
                if over == 0 {
                    break;
                }
                while over - fits > 1 {
                    let mid = (fits + over) / 2;
                    if width(prefix(mid)) > w {
                        over = mid;
                    } else {
                        fits = mid;
                    }
                }
                if !line.is_empty() {
                    keep(&mut out, std::mem::take(&mut line));
                }
                let piece = prefix(fits);
                keep(&mut out, piece.to_string());
                word = &word[piece.len()..];
                if out.len() >= max {
                    word = word.trim_start();
                }
            }
            if word.is_empty() {
                continue;
            }
            let next = if line.is_empty() || close { format!("{line}{word}") } else { format!("{line} {word}") };
            if !line.is_empty() && width(&next) > w {
                keep(&mut out, std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = next;
            }
        }
        keep(&mut out, line);
        if past(&out) {
            break;
        }
    }
    out.truncate(max.saturating_add(1));
    out
}

/// The words of a line, split at its spaces: a no-break space (U+00A0, U+2007, U+202F) keeps the
/// words on either side together, as one, so `10 km` or `Fig. 1` written with one stays on a line.
fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')).filter(|w| !w.is_empty())
}

/// The size a picture is drawn at, in millimetres, within the content width and height.
fn picture_box(w: u32, h: u32, content_w: f64, content_h: f64) -> (f64, f64) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let bw = (content_w * 0.6).max(10.0);
    let s = (bw / w).min(PICTURE_H.min(content_h - 4.0).max(5.0) / h);
    (w * s, h * s)
}

/// How many bars of a chart fit on a page (the rest are left off).
fn chart_bars(n: usize, content_h: f64) -> usize {
    n.clamp(1, MAX_BARS).min((((content_h - 11.0) / 5.0).floor().max(1.0)) as usize)
}

/// Heights in millimetres of a block (text blocks are measured line by line when placed).
fn height(b: &Block, content_w: f64, content_h: f64) -> f64 {
    let (_, _, lh) = style(b);
    match b {
        Block::Stats(v) => lh * v.len().max(1) as f64 + 1.5,
        Block::Attachments(v) => lh * (v.len().max(1) + 1) as f64,
        Block::Picture { width, height, .. } => picture_box(*width, *height, content_w, content_h).1 + 3.0,
        Block::Chart { bars, .. } => 8.0 + 5.0 * chart_bars(bars.len(), content_h) as f64 + 3.0,
        Block::PageBreak | Block::Layout(_) => 0.0,
        Block::Rich(r) => rich_line_h(r) * rich_lines(r, content_w).len() as f64 + r.before + r.after,
        Block::Ruled(r) => {
            let lines = ruled_cells(r, content_w).iter().map(Vec::len).max().unwrap_or(1).max(1);
            ruled_line_h(r) * lines as f64 + 1.6 + if r.last { 3.0 } else { 0.0 }
        }
        Block::Figure { width, height, wide, .. } => figure_box(*width, *height, *wide, content_w, content_h).1 + 4.0,
        Block::Equation { typed, pt, .. } => equation(typed, *pt, content_w).map_or(lh, |e| e.2) + 2.0 * EQUATION_GAP,
        _ => lh,
    }
}

/// The page's margins: a paper's own, or a report's.
fn margin(doc: &Doc) -> f64 {
    doc.paper.map_or(MARGIN, |p| if p.margin.is_finite() { p.margin.clamp(5.0, (doc.width / 3.0).max(5.0)) } else { MARGIN })
}

/// A paper's letters: its serif, raised and lowered ones smaller.
fn paper_face(l: Look) -> text::Face {
    text::Face { bold: l.bold, italic: l.italic, serif: true, family: None }
}

fn small(l: Look, pt: f32) -> f32 {
    if l.sup || l.sub { pt * 0.66 } else { pt }
}

/// Words' widths in millimetres as a paper sets them, each measured once.
struct Measure {
    pt: f32,
    known: std::collections::HashMap<(String, Look2), f64>,
}

type Look2 = (bool, bool, bool);

impl Measure {
    fn new(pt: f32) -> Measure {
        Measure { pt: pt.clamp(4.0, 96.0), known: Default::default() }
    }

    fn piece(&mut self, t: &str, l: Look) -> f64 {
        let key = (t.to_string(), (l.bold, l.italic, l.sup || l.sub));
        let pt = small(l, self.pt);
        *self.known.entry(key).or_insert_with(|| f64::from(text::measure_in(t, pt, paper_face(l))) * 25.4 / 96.0)
    }

    /// A marked word, `look` the marks open before it and, after, those open past it.
    fn word(&mut self, w: &str, look: &mut Look) -> f64 {
        let (mut sum, mut run, mut hidden) = (0.0, String::new(), false);
        for c in w.chars() {
            let was = *look;
            if look.switch(c) {
                if !run.is_empty() {
                    sum += self.piece(&std::mem::take(&mut run), was);
                }
                hidden = (hidden || c == markup::FIELD) && c != markup::FIELD_TEXT;
            } else if !hidden {
                run.push(c);
            }
        }
        if !run.is_empty() {
            sum += self.piece(&run, *look);
        }
        sum
    }

    fn space(&mut self) -> f64 {
        self.piece("n n", Look::default()) - self.piece("nn", Look::default())
    }
}

/// A word that is wider than `w`, in pieces that aren't: between letters, never within a Khmer
/// cluster.
fn broken(m: &mut Measure, word: &str, look: Look, w: f64) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation as _;
    let mut out = vec![String::new()];
    let (mut x, mut l, mut joined) = (0.0, look, false);
    for g in word.graphemes(true) {
        let gw = m.word(g, &mut l);
        if let Some(last) = out.last_mut() {
            if x + gw > w && !last.is_empty() && !joined {
                out.push(g.to_string());
                x = gw;
            } else {
                last.push_str(g);
                x += gw;
            }
        }
        joined = g.ends_with('\u{17D2}');
    }
    out
}

/// A word's Khmer words, each with whether it begins where the one before it ends, with no space.
fn glued(w: &str) -> impl Iterator<Item = (bool, &str)> {
    w.split('\u{200B}').filter(|p| !p.is_empty()).enumerate().map(|(k, p)| (k > 0, p))
}

/// A paragraph's lines, each with the marks open in it opened and closed, its first and last ones
/// marked so.
fn rich_lines(r: &Rich, content_w: f64) -> Vec<String> {
    let mut m = Measure::new(r.pt);
    let space = m.space();
    let mut out: Vec<String> = Vec::new();
    let mut look = Look::default();
    for para in r.text.split('\n') {
        let full = (content_w - r.left).max(10.0);
        let mut avail = (full - r.first).max(10.0);
        let (mut line, mut x) = (format!("{}{}", markup::FIRST, look.marks()), 0.0);
        let mut empty = true;
        let para = crate::khmer::spaced(para);
        for (close, word) in words(&para).flat_map(glued) {
            let before = look;
            let ww = m.word(word, &mut look);
            let pieces = if ww > full { broken(&mut m, word, before, full) } else { vec![word.to_string()] };
            let mut l = before;
            for (k, p) in pieces.into_iter().enumerate() {
                let space = if close && k == 0 { 0.0 } else { space };
                let was = l;
                let pw = m.word(&p, &mut l);
                if !empty && x + space + pw > avail + 1e-6 {
                    line.push_str(&was.marks());
                    out.push(std::mem::replace(&mut line, was.marks()));
                    (avail, x, empty) = (full, 0.0, true);
                }
                if !empty {
                    line.push(if close && k == 0 { '\u{200B}' } else { ' ' });
                    x += space;
                }
                line.push_str(&p);
                x += pw;
                empty = false;
            }
        }
        line.push_str(&look.marks());
        line.push(markup::LAST);
        out.push(line);
    }
    out
}

/// A paper's line, in millimetres.
fn rich_line_h(r: &Rich) -> f64 {
    f64::from(r.pt.clamp(4.0, 96.0)) * 25.4 / 72.0 * 1.17 * r.spacing.clamp(0.8, 4.0)
}

/// Room round a cell's text, and between its lines.
const CELL_PAD: f64 = 1.2;

fn ruled_line_h(r: &Ruled) -> f64 {
    f64::from(r.pt.clamp(4.0, 48.0)) * 25.4 / 72.0 * 1.17
}

/// A table row's columns: where each begins and how wide it is, in millimetres.
fn ruled_columns(r: &Ruled, content_w: f64) -> Vec<(f64, f64)> {
    let sum: f64 = r.shares.iter().map(|s| s.max(0.0)).sum();
    let n = r.cells.len().max(1);
    let mut x = 0.0;
    (0..r.cells.len())
        .map(|i| {
            let share = if sum > 0.0 { r.shares.get(i).copied().unwrap_or(0.0).max(0.0) / sum } else { 1.0 / n as f64 };
            let w = content_w * share;
            x += w;
            (x - w, w)
        })
        .collect()
}

fn ruled_cells(r: &Ruled, content_w: f64) -> Vec<Vec<String>> {
    let bold = if r.head { Look { bold: true, ..Look::default() }.marks() } else { String::new() };
    ruled_columns(r, content_w)
        .iter()
        .zip(&r.cells)
        .map(|((_, w), c)| {
            let one = Rich { text: format!("{bold}{c}{bold}"), pt: r.pt, ..Rich::default() };
            rich_lines(&one, (w - 2.0 * CELL_PAD).max(4.0))
        })
        .collect()
}

/// A figure's size in millimetres, on a page this wide and high.
fn figure_box(width: u32, height: u32, wide: f64, content_w: f64, content_h: f64) -> (f64, f64) {
    let ratio = f64::from(height.max(1)) / f64::from(width.max(1));
    let w = if wide.is_finite() && wide > 0.0 { wide.clamp(10.0, content_w.max(10.0)) } else { content_w };
    // Room under it for its caption.
    let most = (content_h * 0.88).max(10.0);
    if w * ratio > most { (most / ratio, most) } else { (w, w * ratio) }
}

/// An equation laid out as wide as the page lets it: it, its size in points, and its height in
/// millimetres; or why it can't be read.
fn equation(typed: &str, pt: f32, content_w: f64) -> Result<(rustgis_map::equation::Node, f32, f64), String> {
    let n = rustgis_map::equation::read(typed)?;
    let mm = |v: f32, pt: f32| f64::from(v) / 100.0 * f64::from(pt) * 25.4 / 72.0;
    let s = crate::equation::set(&n, 100.0);
    let room = content_w - 24.0;
    let pt = if mm(s.w, pt) > room { (f64::from(pt) * room / mm(s.w, pt)) as f32 } else { pt };
    let h = mm(s.up + s.down, pt);
    Ok((n, pt, h))
}

/// Room over and under an equation, in millimetres.
const EQUATION_GAP: f64 = 2.5;

/// Flows the blocks onto pages.
pub fn paginate(doc: &Doc) -> Vec<Page> {
    let margin = margin(doc);
    let content_w = (doc.width - 2.0 * margin).max(10.0);
    let bottom = (doc.height - margin - if doc.paper.is_some() { 0.0 } else { FOOTER }).max(margin + 20.0);
    let content_h = bottom - margin;
    let mut pages: Vec<Page> = Vec::new();
    let mut cur: Vec<Placed> = Vec::new();
    let mut y = margin;
    // The column headings in force, repeated at the top of a new page before rows.
    let mut columns: Option<usize> = None;
    let mut sub_columns: Option<usize> = None;
    let flush = |pages: &mut Vec<Page>, cur: &mut Vec<Placed>, y: &mut f64| {
        if !cur.is_empty() {
            pages.push(Page::Flow(std::mem::take(cur)));
        }
        *y = margin;
    };
    for (i, b) in doc.blocks.iter().enumerate() {
        if pages.len() >= MAX_PAGES {
            break;
        }
        match b {
            Block::PageBreak => {
                flush(&mut pages, &mut cur, &mut y);
                continue;
            }
            Block::Layout(l) => {
                flush(&mut pages, &mut cur, &mut y);
                pages.push(Page::Layout(*l));
                continue;
            }
            Block::Heading { .. } | Block::Title(_) => {
                columns = None;
                sub_columns = None;
            }
            Block::Rich(_) => columns = None,
            Block::Columns(_) | Block::Ruled(Ruled { head: true, .. }) => {
                columns = Some(i);
                sub_columns = None;
            }
            Block::SubColumns(_) => sub_columns = Some(i),
            Block::Row(_) => sub_columns = None,
            _ => {}
        }
        if let Block::Rich(r) = b {
            let lh = rich_line_h(r);
            let mut lines = rich_lines(r, content_w).into_iter().peekable();
            let all = lines.len();
            if y > margin {
                y += r.before;
            }
            // With what it is the heading or title of; and no line of it left alone.
            let next = if r.keep { first_part(doc, i + 1, content_w, content_h) } else { 0.0 };
            let least = if r.keep { all } else { all.min(2) };
            if y + lh * least as f64 + next > bottom + 1e-6 && !cur.is_empty() {
                flush(&mut pages, &mut cur, &mut y);
            }
            while lines.peek().is_some() && pages.len() < MAX_PAGES {
                let left = lines.len();
                let mut room = ((bottom - y) / lh + 1e-6).floor().max(0.0) as usize;
                if room == 0 && !cur.is_empty() {
                    flush(&mut pages, &mut cur, &mut y);
                    continue;
                }
                room = room.max(1);
                // Nor its last line alone on the next page.
                if room + 1 == left && room > 2 {
                    room -= 1;
                }
                let part: Vec<String> = lines.by_ref().take(room).collect();
                let h = lh * part.len() as f64;
                cur.push(Placed { block: i, y, h, lines: part });
                y += h;
            }
            y += r.after;
            continue;
        }
        // Blocks made of lines (text, statistics, attachments) split between pages when they
        // don't fit, however long they are.
        let line_block: Option<Vec<String>> = match b {
            Block::Text(t) => Some(wrap(t, content_w, style(b).0)),
            Block::Styled { text: t, bold, .. } => {
                let pt = style(b).0;
                Some(wrap_with(t, content_w, |x| width_mm(x, pt, *bold)))
            }
            Block::Stats(v) => Some(v.clone()),
            Block::Attachments(names) => {
                Some(std::iter::once(ATTACHMENTS.to_string()).chain(names.iter().map(|a| format!("• {a}"))).collect())
            }
            _ => None,
        };
        if let Some(all) = line_block {
            let (_, _, lh) = style(b);
            let mut lines = all.into_iter().peekable();
            while lines.peek().is_some() && pages.len() < MAX_PAGES {
                let room = ((bottom - y) / lh).floor().max(0.0) as usize;
                if room == 0 {
                    flush(&mut pages, &mut cur, &mut y);
                    continue;
                }
                let part: Vec<String> = lines.by_ref().take(room).collect();
                let h = lh * part.len() as f64;
                cur.push(Placed { block: i, y, h, lines: part });
                y += h + 1.5;
            }
            continue;
        }
        let h = height(b, content_w, content_h);
        // Headings and column headings stay with what follows them, down to the first record
        // (a heading, its column headings and one row move to a new page together).
        let keep = if matches!(b, Block::Heading { .. } | Block::Columns(_) | Block::SubColumns(_) | Block::Title(_)) {
            let mut k = 0.0;
            for next in doc.blocks.iter().skip(i + 1).take(6) {
                k += height(next, content_w, content_h).min(content_h / 2.0);
                if !matches!(next, Block::Heading { .. } | Block::Columns(_) | Block::SubColumns(_)) {
                    break;
                }
            }
            k.max(5.0)
        } else if let Block::Figure { .. } = b {
            // With its caption.
            doc.blocks
                .get(i + 1)
                .filter(|n| matches!(n, Block::Rich(_)))
                .map_or(0.0, |n| height(n, content_w, content_h).min(content_h * 0.1))
        } else if let Block::Ruled(Ruled { head: true, .. }) = b {
            (first_part(doc, i, content_w, content_h) - h).max(0.0)
        } else {
            0.0
        };
        if y + h + keep > bottom && !cur.is_empty() {
            flush(&mut pages, &mut cur, &mut y);
            // Rows carried onto a new page get their column headings again.
            if matches!(b, Block::Row(_) | Block::SubRow(_) | Block::SubColumns(_) | Block::Ruled(Ruled { head: false, .. }))
                && let Some(c) = columns
                && let Some(cb) = doc.blocks.get(c)
            {
                let ch = height(cb, content_w, content_h);
                cur.push(Placed { block: c, y, h: ch, lines: Vec::new() });
                y += ch;
            }
            if matches!(b, Block::SubRow(_))
                && let Some(c) = sub_columns
                && let Some(cb) = doc.blocks.get(c)
            {
                let ch = height(cb, content_w, content_h);
                cur.push(Placed { block: c, y, h: ch, lines: Vec::new() });
                y += ch;
            }
        }
        cur.push(Placed { block: i, y, h, lines: Vec::new() });
        y += h;
    }
    if !cur.is_empty() && pages.len() < MAX_PAGES {
        pages.push(Page::Flow(cur));
    }
    if pages.is_empty() {
        pages.push(Page::Flow(Vec::new()));
    }
    pages
}

/// The least of block `i` that stays with the heading or title over it.
fn first_part(doc: &Doc, i: usize, content_w: f64, content_h: f64) -> f64 {
    let Some(b) = doc.blocks.get(i) else { return 0.0 };
    match b {
        Block::Rich(r) => r.before + rich_line_h(r) * if r.keep { 3.0 } else { 2.0 },
        // A table that takes less than half a page isn't cut; of a longer one, its headings and
        // first row.
        Block::Ruled(_) => {
            let h = |b: &Block| height(b, content_w, content_h);
            let mut whole = 0.0;
            for r in doc.blocks.iter().skip(i) {
                let Block::Ruled(row) = r else { break };
                whole += h(r);
                if row.last || whole > content_h / 2.0 {
                    break;
                }
            }
            if whole <= content_h / 2.0 { whole } else { h(b) + doc.blocks.get(i + 1).map_or(0.0, h) }
        }
        _ => height(b, content_w, content_h).min(content_h),
    }
}

/// Largest page drawn, in pixels (less in the browser): bigger pages are drawn at a lower dpi.
const MAX_PIXELS: f64 = if cfg!(target_arch = "wasm32") { 25_000_000.0 } else { 60_000_000.0 };

/// Draws page `n` (0-based) at `dpi`, returning it and its size in millimetres. `layouts` and
/// `maps` are the project's, for layout pages.
pub fn draw_page(
    doc: &Doc,
    pages: &[Page],
    n: usize,
    dpi: f64,
    layouts: &[Layout],
    maps: &mut [Map],
) -> Result<(Pixmap, f64, f64), String> {
    let page = pages.get(n).ok_or("no such report page")?;
    let dpi = if dpi.is_finite() { dpi.clamp(24.0, 600.0) } else { 96.0 };
    if let Page::Layout(li) = page {
        let l = layouts.get(*li).ok_or("no such report layout")?;
        let info = crate::layout::PageInfo { page: n + 1, pages: pages.len(), page_name: String::new() };
        return crate::layout::render(l, maps, dpi, &info).map(|pm| (pm, l.width, l.height));
    }
    flow_canvas(doc, pages, n, dpi, false)
        .map(|(pm, w, h)| (pm.into_pixmap(), w, h))
        .ok_or_else(|| "the page is too large to draw".to_string())
}

/// Page `n` as a vector PDF page: a layout's as [`crate::layout::render_drawing`] keeps it, a
/// flowing page's text, bands and charts as vectors and its pictures as pictures at `dpi`; with
/// the names of a layout's frames drawn as pictures (see `render_drawing`).
pub fn pdf_page(
    doc: &Doc,
    pages: &[Page],
    n: usize,
    dpi: f64,
    layouts: &[Layout],
    maps: &mut [Map],
) -> Result<(crate::pdf::Page, Vec<(u32, String)>), String> {
    let page = pages.get(n).ok_or("no such report page")?;
    let dpi = if dpi.is_finite() { dpi.clamp(24.0, 600.0) } else { 96.0 };
    if let Page::Layout(li) = page {
        let l = layouts.get(*li).ok_or("no such report layout")?;
        let info = crate::layout::PageInfo { page: n + 1, pages: pages.len(), page_name: String::new() };
        return crate::layout::render_drawing(l, maps, dpi, &info)
            .map(|(d, pictured)| (crate::pdf::Page::drawing(d, l.width, l.height), pictured));
    }
    let (pm, w, h) = flow_canvas(doc, pages, n, dpi, true).ok_or("the page is too large to draw")?;
    pm.into_drawing().map(|d| (crate::pdf::Page::drawing(d, w, h), Vec::new())).ok_or_else(|| "the page is too large to draw".to_string())
}

/// Flowing page `n` on a canvas `dpi` dots an inch (recording when `record`), and its size in
/// millimetres; `None` for a layout's page.
fn flow_canvas(doc: &Doc, pages: &[Page], n: usize, dpi: f64, record: bool) -> Option<(crate::Canvas, f64, f64)> {
    let Some(Page::Flow(items)) = pages.get(n) else { return None };
    let (wmm, hmm) = (doc.width.clamp(10.0, 5000.0), doc.height.clamp(10.0, 5000.0));
    let mut k = dpi / 25.4; // pixels per millimetre
    let px = wmm * k * hmm * k;
    if px > MAX_PIXELS {
        k *= (MAX_PIXELS / px).sqrt();
    }
    let (pw, ph) = ((wmm * k).round().max(1.0) as u32, (hmm * k).round().max(1.0) as u32);
    let mut pm = if record { crate::Canvas::recording(pw, ph)? } else { crate::Canvas::new(pw, ph)? };
    pm.fill(tiny_skia::Color::WHITE);
    let margin = margin(doc);
    let content_w = (wmm - 2.0 * margin).max(10.0);
    let content_h = ((hmm - margin - if doc.paper.is_some() { 0.0 } else { FOOTER }).max(margin + 20.0)) - margin;
    let kf = k as f32;
    let at = |mm: f64| (mm * k) as f32;
    let pt_px = |pt: f32| pt * (k * 25.4 / 72.0) as f32;
    // Fits text into `w` millimetres, ending it with an ellipsis when cut.
    let fit = |s: &str, w: f64, pt: f32, bold: bool| -> String {
        if width_mm(s, pt, bold) <= w {
            return s.to_string();
        }
        let mut t: String = s.chars().take(200).collect();
        while !t.is_empty() && width_mm(&format!("{t}…"), pt, bold) > w {
            t.pop();
        }
        format!("{t}…")
    };
    // The lines numbered on the pages before.
    let mut line_no = if doc.paper.is_some_and(|p| p.line_numbers) {
        let of = |p: &Page| match p {
            Page::Flow(v) => v.iter().filter(|i| matches!(doc.blocks.get(i.block), Some(Block::Rich(_)))).map(|i| i.lines.len()).sum(),
            Page::Layout(_) => 0,
        };
        Some(pages.iter().take(n).map(of).sum::<usize>())
    } else {
        None
    };
    for it in items {
        let Some(b) = doc.blocks.get(it.block) else { continue };
        let (pt, bold, lh) = style(b);
        let mid = |row: f64| at(it.y + row * lh + lh / 2.0);
        match b {
            Block::Title(t) => {
                text::text_at(&mut pm, &fit(t, content_w, pt, true), at(margin), mid(0.0), pt_px(pt), DARK, true, text::Align::Left, false);
                if let Some(r) = Rect::from_xywh(at(margin), at(it.y + it.h - 1.5), at(content_w), (0.6 * k) as f32) {
                    pm.fill_rect(r, &paint(ACCENT, 1.0), Transform::identity(), None);
                }
            }
            Block::Heading { level, text: t } => {
                let x = margin + *level as f64 * 4.0;
                let color = if *level == 0 { ACCENT } else { DARK };
                text::text_at(&mut pm, &fit(t, content_w, pt, true), at(x), mid(0.0), pt_px(pt), color, bold, text::Align::Left, false);
            }
            Block::Columns(cols) | Block::Row(cols) | Block::SubColumns(cols) | Block::SubRow(cols) => {
                let sub = matches!(b, Block::SubColumns(_) | Block::SubRow(_));
                let (x0, w) = if sub { (margin + INDENT, content_w - INDENT) } else { (margin, content_w) };
                if matches!(b, Block::Columns(_) | Block::SubColumns(_))
                    && let Some(r) = Rect::from_xywh(at(x0), at(it.y), at(w), at(it.h))
                {
                    pm.fill_rect(r, &paint(BAND, if sub { 0.6 } else { 1.0 }), Transform::identity(), None);
                }
                let n = cols.len().max(1);
                let cw = w / n as f64;
                for (c, v) in cols.iter().enumerate() {
                    let x = x0 + cw * c as f64 + 1.0;
                    text::text_at(&mut pm, &fit(v, cw - 2.0, pt, bold), at(x), mid(0.0), pt_px(pt), DARK, bold, text::Align::Left, false);
                }
                if matches!(b, Block::Row(_))
                    && let Some(r) = Rect::from_xywh(at(x0), at(it.y + it.h) - 0.5 * kf.min(2.0), at(w), (0.2 * k).max(1.0) as f32)
                {
                    pm.fill_rect(r, &paint(BAND, 1.0), Transform::identity(), None);
                }
            }
            Block::Stats(_) => {
                let lines = &it.lines;
                for (row, l) in lines.iter().enumerate() {
                    text::text_at(
                        &mut pm,
                        &fit(l, content_w, pt, false),
                        at(margin + 2.0),
                        mid(row as f64),
                        pt_px(pt),
                        DARK,
                        false,
                        text::Align::Left,
                        false,
                    );
                }
                if let Some(r) = Rect::from_xywh(at(margin), at(it.y), (0.6 * k) as f32, at(lh * lines.len().max(1) as f64)) {
                    pm.fill_rect(r, &paint(ACCENT, 1.0), Transform::identity(), None);
                }
            }
            Block::Attachments(_) => {
                for (row, l) in it.lines.iter().enumerate() {
                    // The heading line in grey and bold, then the names.
                    let head = l == ATTACHMENTS;
                    text::text_at(
                        &mut pm,
                        &fit(l, content_w - INDENT, pt, head),
                        at(margin + INDENT),
                        mid(row as f64),
                        pt_px(pt),
                        if head { DIM } else { DARK },
                        head,
                        text::Align::Left,
                        false,
                    );
                }
            }
            Block::Picture { image, width, height } => {
                let (w, h) = picture_box(*width, *height, content_w, content_h);
                if let Some(img) = crate::picture::decode(image) {
                    let (bw, bh) = (at(w), at(h));
                    let t = Transform::from_row(
                        bw / img.width() as f32,
                        0.0,
                        0.0,
                        bh / img.height() as f32,
                        at(margin + INDENT),
                        at(it.y + 1.0),
                    );
                    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..PixmapPaint::default() };
                    pm.draw_pixmap(0, 0, img.as_ref(), &paint, t, None);
                }
            }
            Block::Chart { title, bars } => {
                text::text_at(
                    &mut pm,
                    &fit(title, content_w, 10.0, true),
                    at(margin),
                    at(it.y + 4.0),
                    pt_px(10.0),
                    DARK,
                    true,
                    text::Align::Left,
                    false,
                );
                let max = bars.iter().map(|b| b.1).fold(0.0_f64, f64::max);
                let label_w = content_w * 0.3;
                let bar_w = content_w - label_w - 22.0;
                for (row, (name, v)) in bars.iter().take(chart_bars(bars.len(), content_h)).enumerate() {
                    let y = it.y + 8.0 + 5.0 * row as f64;
                    text::text_at(
                        &mut pm,
                        &fit(name, label_w - 2.0, 8.0, false),
                        at(margin),
                        at(y + 2.5),
                        pt_px(8.0),
                        DARK,
                        false,
                        text::Align::Left,
                        false,
                    );
                    let w = if max > 0.0 { (bar_w * (v.max(0.0) / max)).max(0.3) } else { 0.3 };
                    if let Some(r) = Rect::from_xywh(at(margin + label_w), at(y + 0.8), at(w), at(3.4)) {
                        pm.fill_rect(r, &paint(ACCENT, 1.0), Transform::identity(), None);
                    }
                    let num = rustgis_map::symbology::fmt_num(*v);
                    text::text_at(
                        &mut pm,
                        &num,
                        at(margin + label_w + w + 1.5),
                        at(y + 2.5),
                        pt_px(7.5),
                        DIM,
                        false,
                        text::Align::Left,
                        false,
                    );
                }
            }
            Block::Text(_) => {
                for (row, l) in it.lines.iter().enumerate() {
                    text::text_at(&mut pm, l, at(margin), mid(row as f64), pt_px(pt), DARK, false, text::Align::Left, false);
                }
            }
            Block::Styled { color, align, .. } => {
                for (row, l) in it.lines.iter().enumerate() {
                    let w = width_mm(l, pt, bold);
                    let x = match align {
                        1 => margin + (content_w - w).max(0.0) / 2.0,
                        2 => margin + (content_w - w).max(0.0),
                        _ => margin,
                    };
                    // Justified: the room shared between its words, but in a paragraph's last line.
                    let gaps = l.matches(' ').count();
                    if *align == 3 && gaps > 0 && row + 1 < it.lines.len() && w > content_w * 0.72 && w < content_w {
                        let (space, extra) = (width_mm("n n", pt, bold) - width_mm("nn", pt, bold), (content_w - w) / gaps as f64);
                        let mut x = margin;
                        for word in l.split(' ') {
                            text::text_at(&mut pm, word, at(x), mid(row as f64), pt_px(pt), *color, bold, text::Align::Left, false);
                            x += width_mm(word, pt, bold) + space + extra;
                        }
                        continue;
                    }
                    text::text_at(&mut pm, l, at(x), mid(row as f64), pt_px(pt), *color, bold, text::Align::Left, false);
                }
            }
            Block::Rich(r) => {
                let lh = rich_line_h(r);
                let mut m = Measure::new(r.pt);
                for (row, l) in it.lines.iter().enumerate() {
                    let cy = it.y + (row as f64 + 0.5) * lh;
                    if let Some(no) = &mut line_no {
                        *no += 1;
                        let t = no.to_string();
                        let f = paper_face(Look::default());
                        let w = f64::from(text::measure_in(&t, 8.0, f)) * 25.4 / 96.0;
                        text::styled_at(&mut pm, &t, at(margin - 6.0 - w), at(cy), pt_px(8.0), DIM, f, 0.0);
                    }
                    let first = if l.starts_with(markup::FIRST) { r.first } else { 0.0 };
                    if row == 0 && l.starts_with(markup::FIRST) && !r.label.is_empty() {
                        text::styled_at(
                            &mut pm,
                            &r.label,
                            at(margin + (r.left - 8.5).max(0.0)),
                            at(cy),
                            pt_px(r.pt),
                            r.color,
                            paper_face(Look::default()),
                            0.0,
                        );
                    }
                    rich_line(&mut pm, &mut m, l, (margin + r.left + first, cy), content_w - r.left - first, r, k);
                }
            }
            Block::Ruled(r) => {
                let lh = ruled_line_h(r);
                let cells = ruled_cells(r, content_w);
                let one = Rich { pt: r.pt, ..Rich::default() };
                let mut m = Measure::new(r.pt);
                for (i, ((x, w), lines)) in ruled_columns(r, content_w).iter().zip(&cells).enumerate() {
                    let one = Rich { align: if r.right.get(i).copied().unwrap_or(false) { 2 } else { 0 }, ..one.clone() };
                    for (row, l) in lines.iter().enumerate() {
                        let cy = it.y + 0.8 + (row as f64 + 0.5) * lh;
                        rich_line(&mut pm, &mut m, l, (margin + x + CELL_PAD, cy), w - 2.0 * CELL_PAD, &one, k);
                    }
                }
                let foot = it.y + it.h - if r.last { 3.0 } else { 0.0 };
                let mut rule = |y: f64, wide: f64| {
                    if let Some(q) = Rect::from_xywh(at(margin), at(y - wide / 2.0), at(content_w), ((wide * k) as f32).max(0.7)) {
                        pm.fill_rect(q, &paint(Rgba::rgb(0, 0, 0), 1.0), Transform::identity(), None);
                    }
                };
                if r.head {
                    rule(it.y, 0.35);
                    rule(foot, 0.18);
                }
                if r.last {
                    rule(foot, 0.35);
                }
            }
            Block::Figure { image, width, height, wide } => {
                let (w, h) = figure_box(*width, *height, *wide, content_w, content_h);
                if let Some(img) = crate::picture::decode(image) {
                    let t = Transform::from_row(
                        at(w) / img.width() as f32,
                        0.0,
                        0.0,
                        at(h) / img.height() as f32,
                        at(margin + (content_w - w) / 2.0),
                        at(it.y + 1.0),
                    );
                    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..PixmapPaint::default() };
                    pm.draw_pixmap(0, 0, img.as_ref(), &paint, t, None);
                }
            }
            Block::Equation { typed, number, pt } => match equation(typed, *pt, content_w) {
                Ok((n, pt, h)) => {
                    let s = crate::equation::set(&n, pt_px(pt));
                    let top = at(it.y + EQUATION_GAP + (it.h - 2.0 * EQUATION_GAP - h) / 2.0);
                    let x = at(margin) + (at(content_w) - s.w) / 2.0;
                    crate::equation::draw(&mut pm, &s, x, top + s.up, Rgba::rgb(0, 0, 0));
                    if !number.is_empty() {
                        let f = paper_face(Look::default());
                        let w = f64::from(text::measure_in(number, pt, f)) * 25.4 / 96.0;
                        // Its middle on the equation's axis.
                        let cy = top + s.up - pt_px(pt) * 0.26;
                        text::styled_at(&mut pm, number, at(margin + content_w - w), cy, pt_px(pt), Rgba::rgb(0, 0, 0), f, 0.0);
                    }
                }
                Err(e) => {
                    text::text_at(
                        &mut pm,
                        &fit(&format!("⚠ {e}"), content_w, 9.0, false),
                        at(margin),
                        at(it.y + it.h / 2.0),
                        pt_px(9.0),
                        DARK,
                        false,
                        text::Align::Left,
                        false,
                    );
                }
            },
            Block::PageBreak | Block::Layout(_) => {}
        }
    }
    if doc.paper.is_some() {
        // Only the page's number, in the middle of its foot.
        let (t, f) = ((n + 1).to_string(), paper_face(Look::default()));
        let w = f64::from(text::measure_in(&t, 10.0, f)) * 25.4 / 96.0;
        text::styled_at(&mut pm, &t, at((wmm - w) / 2.0), at(hmm - margin / 2.0), pt_px(10.0), DARK, f, 0.0);
        return Some((pm, wmm, hmm));
    }
    // Footer: the title and the page number.
    let fy = at(hmm - margin + 2.0);
    text::text_at(&mut pm, &fit(&doc.title, content_w * 0.6, 7.5, false), at(margin), fy, pt_px(7.5), DIM, false, text::Align::Left, false);
    let num = format!("Page {} of {}", n + 1, pages.len());
    let nw = width_mm(&num, 7.5, false);
    text::text_at(&mut pm, &num, at(margin + content_w - nw), fy, pt_px(7.5), DIM, false, text::Align::Left, false);
    Some((pm, wmm, hmm))
}

/// How much more of a justified line's room a space takes than the gap between two Khmer words.
pub const SPACE_SHARE: f64 = 5.0;

/// Draws a paper's line of marked text from `x` (its middle `y`, both in millimetres) within `w`:
/// word by word, the room left over shared between them where it is justified.
fn rich_line(pm: &mut crate::Canvas, m: &mut Measure, l: &str, (x, y): (f64, f64), w: f64, r: &Rich, k: f64) {
    let space = m.space();
    let (mut all, mut wide): (Vec<&str>, Vec<bool>) = (Vec::new(), Vec::new());
    for (k, w) in l.split(' ').enumerate() {
        for (j, p) in w.split('\u{200B}').enumerate() {
            if k + j > 0 {
                wide.push(j == 0);
            }
            all.push(p);
        }
    }
    let mut look = Look::default();
    let widths: Vec<f64> = all.iter().map(|t| m.word(t, &mut look)).collect();
    let gaps = wide.len();
    let spaces = wide.iter().filter(|s| **s).count() as f64;
    let over = w - widths.iter().sum::<f64>() - space * spaces;
    let ends = l.ends_with(markup::LAST);
    // Khmer words keep close together: a space takes several times what they do.
    let each = if r.align == 3 && !ends && gaps > 0 && over > 0.0 { over / (spaces * SPACE_SHARE + gaps as f64 - spaces) } else { 0.0 };
    let mut x = match r.align {
        1 => x + over / 2.0,
        2 => x + over,
        _ => x,
    };
    let mut gap = wide.iter().map(|s| if *s { space + each * SPACE_SHARE } else { each });
    let px = |pt: f32| pt * (k * 25.4 / 72.0) as f32;
    let mut look = Look::default();
    for (t, wide) in all.iter().zip(widths) {
        let mut at = x;
        let mut hidden = false;
        let mut run = String::new();
        let mut put = |run: &mut String, l: Look, m: &mut Measure, at: &mut f64| {
            if run.is_empty() {
                return;
            }
            let pt = small(l, m.pt);
            let up = if l.sup {
                -0.33
            } else if l.sub {
                0.16
            } else {
                0.0
            };
            let cy = (y + up * f64::from(m.pt) * 25.4 / 72.0) * k;
            text::styled_at(pm, run, (*at * k) as f32, cy as f32, px(pt), r.color, paper_face(l), 0.0);
            *at += m.piece(run, l);
            run.clear();
        };
        for c in t.chars() {
            let was = look;
            if look.switch(c) {
                put(&mut run, was, m, &mut at);
                hidden = (hidden || c == markup::FIELD) && c != markup::FIELD_TEXT;
            } else if !hidden {
                run.push(c);
            }
        }
        put(&mut run, look, m, &mut at);
        x += wide + gap.next().unwrap_or(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(rows: usize) -> Doc {
        let mut blocks = vec![Block::Title("Cities".into()), Block::Heading { level: 0, text: "Region: West".into() }];
        blocks.push(Block::Columns(vec!["name".into(), "pop".into()]));
        for i in 0..rows {
            blocks.push(Block::Row(vec![format!("City {i}"), i.to_string()]));
        }
        blocks.push(Block::Stats(vec!["Count: 3".into()]));
        blocks.push(Block::Text("word ".repeat(3000)));
        blocks.push(Block::Chart { title: "Records per region".into(), bars: vec![("West".into(), 3.0), ("East".into(), 1.0)] });
        Doc { title: "Cities".into(), width: 215.9, height: 279.4, blocks, paper: None }
    }

    /// A word wider than the line breaks into pieces that each fit, nothing lost, found in a few
    /// measures a piece rather than one a character (a hostile 2000-character word stays cheap).
    #[test]
    fn a_long_word_breaks_in_few_measures() {
        let word = "x".repeat(2000);
        let count = std::cell::Cell::new(0usize);
        let lines = wrap_with(&word, 40.0, |t| {
            count.set(count.get() + 1);
            width_mm(t, 7.0, false)
        });
        assert!(lines.len() > 10, "{} lines", lines.len());
        assert!(lines.iter().all(|l| width_mm(l, 7.0, false) <= 40.0), "every piece fits");
        assert_eq!(lines.concat(), word, "nothing lost");
        assert!(count.get() < 20 * lines.len(), "{} measures for {} lines", count.get(), lines.len());
    }

    /// Every word of a long paragraph is broken to the width, however many (#2346); the lines stop
    /// one past the limit, which tells the caller the text goes on, whatever ends them.
    #[test]
    fn a_long_text_wraps_every_word_and_stops_one_line_past_its_limit() {
        let fit = |t: &str| width_mm(t, 7.0, false);
        let words = vec!["word"; 6000].join(" ");
        let lines = wrap_with(&words, 40.0, fit);
        assert_eq!(lines.join(" "), words, "every word kept");
        assert!(lines.iter().all(|l| fit(l) <= 40.0), "and broken to fit");
        let few = wrap_lines(&words, 40.0, fit, 10);
        assert_eq!(few, lines[..11], "one line past the limit");
        let many = vec!["line"; 3000].join("\n");
        assert_eq!(wrap_with(&many, 40.0, fit).len(), 3000, "with no limit, every line");
        assert_eq!(wrap_lines(&many, 40.0, fit, 2000).len(), 2001, "past a limit, one line more");
        let long = "x".repeat(5000);
        assert_eq!(wrap_lines(&long, 0.5, fit, 10).len(), 11, "or pieces of one word");
    }

    /// Past its limit the line that tells the text goes on has text: blank lines before it are
    /// left out, so a caller sees ink there (#2346); blank lines alone past it are dropped.
    #[test]
    fn the_line_past_the_limit_has_text() {
        let fit = |t: &str| width_mm(t, 7.0, false);
        let text = format!("{}\n\nZ", vec!["a"; 200].join("\n"));
        let lines = wrap_lines(&text, 40.0, fit, 200);
        assert_eq!(lines.len(), 201);
        assert_eq!(lines[199], "a");
        assert_eq!(lines[200], "Z");
        let lines = wrap_lines(&format!("{}\n\n\n\nZ", vec!["a"; 199].join("\n")), 40.0, fit, 200);
        assert_eq!((lines.len(), lines[199].as_str(), lines[200].as_str()), (201, "", "Z"), "blank lines before the limit stay");
        let lines = wrap_lines(&format!("{}\n\u{a0}\n\u{202f}\u{a0}\nZ", vec!["a"; 200].join("\n")), 40.0, fit, 200);
        assert_eq!(lines.last().map(String::as_str), Some("Z"), "a line of no-break spaces is blank too");
        for tail in ["\n", "\n\n\n", "\n\u{a0}"] {
            let blank = format!("{}{tail}", vec!["a"; 200].join("\n"));
            assert_eq!(wrap_lines(&blank, 40.0, fit, 200).len(), 200, "nothing with text past it: {tail:?}");
        }
    }

    /// A long run of no-break spaces past the limit is skipped, not measured piece by piece,
    /// whether it starts past the limit or on its last line (#2346).
    #[test]
    fn blank_text_past_the_limit_is_not_measured() {
        let run = "\u{a0}".repeat(1_000_000);
        for (before, lines) in [(200, 201), (199, 201)] {
            let measured = std::cell::Cell::new(0usize);
            let text = format!("{}\n{run}\nZ", vec!["a"; before].join("\n"));
            let out = wrap_lines(
                &text,
                40.0,
                |t| {
                    measured.set(measured.get() + t.chars().count());
                    width_mm(t, 7.0, false)
                },
                200,
            );
            assert_eq!((out.len(), out.last().map(String::as_str)), (lines, Some("Z")), "{before} lines before the run");
            assert!(measured.get() < 10_000, "{} letters measured with {before} lines before the run", measured.get());
        }
    }

    /// A no-break space keeps its words on one line and is kept (#2346); an ordinary space there
    /// breaks the line.
    #[test]
    fn a_no_break_space_keeps_its_words_together() {
        let fit = |t: &str| width_mm(t, 7.0, false);
        let w = fit("population 10");
        assert_eq!(wrap_with("population 10 km", w, fit), ["population 10", "km"]);
        assert_eq!(wrap_with("population 10\u{a0}km", w, fit), ["population", "10\u{a0}km"]);
        assert_eq!(wrap_with("Fig.\u{202f}1 shows", fit("Fig.\u{202f}1 shows"), fit), ["Fig.\u{202f}1 shows"]);
    }

    /// A long word costs measures of about its own length, not of the rest of the word for each
    /// piece, even in a box narrower than one of its letters (#2346: a layout text's box can be).
    #[test]
    fn a_long_word_in_a_narrow_box_measures_little() {
        let word = "x".repeat(5000);
        for w in [0.5, 4.0, 40.0] {
            let measured = std::cell::Cell::new(0usize);
            let lines = wrap_lines(
                &word,
                w,
                |t| {
                    measured.set(measured.get() + t.chars().count());
                    width_mm(t, 7.0, false)
                },
                usize::MAX,
            );
            assert_eq!(lines.concat(), word, "nothing lost at {w} mm");
            assert!(lines.iter().all(|l| l.chars().count() == 1 || width_mm(l, 7.0, false) <= w), "every piece fits at {w} mm");
            assert!(measured.get() < 20 * word.len(), "{} letters measured at {w} mm", measured.get());
        }
    }

    #[test]
    fn a_short_table_of_a_paper_is_not_cut() {
        let row = |t: &str, head: bool, last: bool| {
            Block::Ruled(Ruled { cells: vec![t.into()], shares: vec![1.0], right: vec![false], head, last, pt: 9.0 })
        };
        let mut d = doc(0);
        let cut = |d: &Doc| {
            let on = |p: &Page| matches!(p, Page::Flow(items) if items.iter().any(|i| matches!(d.blocks[i.block], Block::Ruled(_))));
            paginate(d).iter().filter(|p| on(p)).count()
        };
        for lines in 30..60 {
            d.blocks = vec![Block::Text(vec!["a line"; lines].join("\n"))];
            d.blocks.extend((0..8).map(|k| row("x", k == 0, k == 7)));
            assert_eq!(cut(&d), 1, "after {lines} lines");
        }
        d.blocks = (0..150).map(|k| row("x", k == 0, k == 149)).collect();
        assert!(cut(&d) > 1, "a long one goes on");
    }

    #[test]
    fn flows_onto_pages_with_repeated_column_headings() {
        let d = doc(120);
        let pages = paginate(&d);
        assert!(pages.len() >= 3, "{} pages", pages.len());
        // Every page that holds rows starts with the column headings.
        for p in &pages {
            let Page::Flow(items) = p else { panic!() };
            let first_row = items.iter().position(|i| matches!(d.blocks[i.block], Block::Row(_)));
            if let Some(r) = first_row {
                assert!(items[..r].iter().any(|i| matches!(d.blocks[i.block], Block::Columns(_))));
            }
            // Nothing runs into the footer.
            assert!(items.iter().all(|i| i.y + i.h <= d.height - MARGIN - FOOTER + 1e-6));
        }
        // The long text was split across pages, with every word kept.
        let words: usize = pages
            .iter()
            .flat_map(|p| if let Page::Flow(items) = p { items.clone() } else { Vec::new() })
            .filter(|i| matches!(d.blocks[i.block], Block::Text(_)))
            .flat_map(|i| i.lines)
            .map(|l| l.split_whitespace().count())
            .sum();
        assert_eq!(words, 3000);
        let (pm, w, _) = draw_page(&d, &pages, 0, 72.0, &[], &mut []).unwrap();
        assert_eq!(w, 215.9);
        assert!(pm.pixels().iter().any(|p| p.red() < 100), "the page has text");
        assert!(draw_page(&d, &pages, 10_000, 72.0, &[], &mut []).is_err());
    }

    #[test]
    fn hostile_docs_stay_bounded() {
        let d = Doc { title: String::new(), width: f64::NAN, height: -5.0, blocks: vec![Block::Text("x".into()); 50], paper: None };
        let pages = paginate(&d);
        assert!(!pages.is_empty() && pages.len() <= MAX_PAGES);
        let d = Doc { title: "Empty".into(), width: 100.0, height: 100.0, blocks: Vec::new(), paper: None };
        assert_eq!(paginate(&d).len(), 1);
        assert!(draw_page(&d, &paginate(&d), 0, 1e9, &[], &mut []).is_ok());
    }

    #[test]
    fn long_statistics_and_attachments_split_between_pages() {
        let blocks = vec![
            Block::Stats((0..120).map(|i| format!("Sum of f{i}: {i}")).collect()),
            Block::Attachments((0..90).map(|i| format!("file{i}.pdf")).collect()),
        ];
        let d = Doc { title: "Long".into(), width: 150.0, height: 120.0, blocks, paper: None };
        let pages = paginate(&d);
        assert!(pages.len() > 3);
        let mut lines = 0;
        for p in &pages {
            let Page::Flow(items) = p else { panic!() };
            assert!(items.iter().all(|i| i.y + i.h <= d.height - MARGIN - FOOTER + 1e-6), "nothing runs into the footer");
            lines += items.iter().map(|i| i.lines.len()).sum::<usize>();
        }
        assert_eq!(lines, 120 + 91, "every statistic, the heading and every attachment");
    }

    #[test]
    fn headings_stay_with_their_rows_and_tall_blocks_fit() {
        // Rows fill the page until a heading would land at its bottom.
        let mut blocks: Vec<Block> = (0..39).map(|i| Block::Row(vec![format!("r{i}")])).collect();
        blocks.push(Block::Heading { level: 0, text: "Group".into() });
        blocks.push(Block::Columns(vec!["name".into()]));
        blocks.push(Block::Row(vec!["first".into()]));
        blocks.push(Block::Chart { title: "Big".into(), bars: (0..25).map(|i| (format!("b{i}"), i as f64)).collect() });
        blocks.push(Block::Text("x".repeat(400)));
        let d = Doc { title: "T".into(), width: 150.0, height: 220.0, blocks, paper: None };
        let pages = paginate(&d);
        for p in &pages {
            let Page::Flow(items) = p else { panic!() };
            // A heading is never the last thing on a page.
            if let Some(last) = items.last() {
                assert!(!matches!(d.blocks[last.block], Block::Heading { .. } | Block::Columns(_)));
            }
            assert!(items.iter().all(|i| i.y + i.h <= d.height - MARGIN - FOOTER + 1e-6), "nothing runs into the footer");
        }
        // The long word was broken into lines no wider than the page.
        let text_lines: Vec<String> = pages
            .iter()
            .flat_map(|p| if let Page::Flow(items) = p { items.clone() } else { Vec::new() })
            .filter(|i| matches!(d.blocks[i.block], Block::Text(_)))
            .flat_map(|i| i.lines)
            .collect();
        assert!(text_lines.len() > 1 && text_lines.iter().all(|l| width_mm(l, 9.0, false) <= 150.0 - 2.0 * MARGIN + 1e-6));
        assert_eq!(text_lines.concat().len(), 400);
    }

    /// A paper's pages: every line within the margins, justified, its headings with their text, a
    /// long table's headings on each page, its references hung.
    #[test]
    fn a_paper_is_set_within_its_margins() {
        use rustgis_map::markup::{ITALIC, SUP, read};
        use rustgis_map::report::PaperLook;
        let body = "The *Oryza sativa* area was **120 km^2^** in the dry season, mapped from Sentinel-1 at 10 m and checked in the field. ";
        let khmer = "ការប្រើប្រាស់ដីធ្លីនៅរាជធានីភ្នំពេញមានការផ្លាស់ប្ដូរយ៉ាងឆាប់រហ័សក្នុងរយៈពេលដប់ឆ្នាំចុងក្រោយនេះ".repeat(3);
        let para = |t: &str| Block::Rich(Rich { text: read(t), align: 3, spacing: 1.5, ..Rich::default() });
        let head = |t: &str| Block::Rich(Rich { text: read(&format!("**{t}**")), keep: true, before: 4.0, ..Rich::default() });
        let row = |a: &str, b: &str, head: bool, last: bool| {
            Block::Ruled(Ruled {
                cells: vec![a.into(), b.into(), "A longer note that is wrapped in its column".into()],
                shares: vec![0.4, 0.2, 0.4],
                right: vec![false, true, false],
                head,
                last,
                pt: 10.0,
            })
        };
        let mut blocks = vec![
            Block::Rich(Rich { text: "**Mapping rice in Cambodia**".into(), pt: 17.0, align: 1, ..Rich::default() }),
            head("1. Introduction"),
            para(&body.repeat(12)),
            para(&khmer),
            Block::Equation { typed: r"NDVI = \frac{NIR - Red}{NIR + Red}".into(), number: "(1)".into(), pt: 12.0 },
            head("2. Results"),
            row("Province", "Area (ha)", true, false),
        ];
        blocks.extend((0..60).map(|i| row(&format!("Province {i}"), &format!("{}", i * 1250), false, i == 59)));
        blocks.extend((0..12).map(|i| {
            Block::Rich(Rich {
                text: format!("Yam, S., Lee, J., 2024. Mapping rice {i}. {ITALIC}Remote Sensing of Environment{ITALIC} 301, 113–127{SUP}a{SUP}. https://doi.org/10.1016/j.rse.2024.0001/a/very/long/address/that/goes/on/and/on"),
                left: 10.0,
                first: -10.0,
                pt: 11.0,
                ..Rich::default()
            })
        }));
        let d = Doc { title: "T".into(), width: 210.0, height: 297.0, blocks, paper: Some(PaperLook { margin: 25.4, line_numbers: true }) };
        let pages = paginate(&d);
        assert!((3..=6).contains(&pages.len()), "{}", pages.len());
        for (n, p) in pages.iter().enumerate() {
            let Page::Flow(v) = p else { panic!() };
            assert!(v.iter().all(|i| i.y + i.h <= 297.0 - 25.4 + 0.1), "page {n}");
            // A page doesn't end in a heading.
            assert!(!matches!(v.last().map(|i| &d.blocks[i.block]), Some(Block::Rich(r)) if r.keep), "page {n}");
            if v.iter().any(|i| matches!(&d.blocks[i.block], Block::Ruled(_))) {
                let first = v.iter().find(|i| matches!(&d.blocks[i.block], Block::Ruled(_))).unwrap();
                assert!(matches!(&d.blocks[first.block], Block::Ruled(r) if r.head), "page {n}'s table has its headings");
            }
            let (pm, _, _) = draw_page(&d, &pages, n, 60.0, &[], &mut []).unwrap();
            let k = 60.0 / 25.4;
            let right = ((210.0 - 25.4 + 1.5) * k) as u32;
            let past = (0..pm.height()).any(|y| (right..pm.width()).any(|x| pm.pixel(x, y).is_some_and(|p| p.red() < 120)));
            assert!(!past, "page {n} runs past its margin");
            if let Some(path) = std::env::var_os("KHGIS_PAPER") {
                let (pm, _, _) = draw_page(&d, &pages, n, 90.0, &[], &mut []).unwrap();
                pm.save_png(format!("{}{n}.png", path.to_string_lossy())).unwrap();
            }
        }
        assert!(pdf_page(&d, &pages, 0, 150.0, &[], &mut []).is_ok());
    }
}
