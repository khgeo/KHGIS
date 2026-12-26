//! Publish › Map Book: books of map layouts, made page by page or as a whole atlas, turned like a
//! real book, and printed as pages, facing pages or a folded booklet.

use rustgis_map::Rgba;
use rustgis_map::book::{Book, BookPage, MAX_PAGES, MAX_TITLE, Part, booklet};
use rustgis_map::layout::{ElementKind, Layout, PT_PER_MM, TextAlign, TextVAlign};
use rustgis_render::layout::PageInfo;
use rustgis_render::{Pixmap, pdf};
use serde_json::{Value, json};

use super::{b, f, ps, uint};
use crate::{CmdResult, CommandSpec as C, Session};

/// Most of an export held in memory (less in the browser).
const BUDGET: usize = if cfg!(target_arch = "wasm32") { 256 << 20 } else { 1 << 30 };

/// The elements a contents page is written in: its names, its page numbers, and a second column's.
const CONTENTS: [(&str, &str); 2] = [("Contents: Names", "Contents: Pages"), ("Contents: Names 2", "Contents: Pages 2")];

/// The pages that can be added: code and name.
pub const KINDS: [(&str, &str); 12] = [
    ("map", "Map"),
    ("mapText", "Map and Text"),
    ("maps", "Map with Details"),
    ("spread", "Map across Two Pages"),
    ("chapter", "Chapter"),
    ("text", "Text"),
    ("picture", "Picture"),
    ("title", "Title Page"),
    ("contents", "Contents"),
    ("cover", "Front Cover"),
    ("back", "Back Cover"),
    ("blank", "Blank"),
];

/// The looks a front cover can have: code and name. The first is of the book's colour.
pub const COVERS: [(&str, &str); 4] = [("band", "Color Band"), ("planet", "From Space"), ("letters", "Map in Letters"), ("mist", "Mist")];

fn need_book(s: &Session) -> Option<&'static str> {
    if s.project.books.is_empty() { Some("make a map book first (Publish › New Map Book)") } else { None }
}

pub fn commands() -> Vec<C> {
    let none = crate::policy::Effects::NONE;
    vec![
        C::new("book.new", "New Map Book", "Publish › Map Book", |s, p| {
            let i = new_book(s, p)?;
            Ok(json!({"book": i, "name": s.project.books.get(i).map(|b| &b.name)}))
        }).roles(&[]).effects(none)
        .params(r##"{"name"?, "page"?: "a5"|"a4" (default)|"a3"|"letter"|"square" (210 mm), "orientation"?: "portrait" (default)|"landscape", "width"?, "height"?: mm, "accent"?: "#RRGGBB" (the colour of the pages made for it)}"##),
        C::new("book.make", "Make an Atlas", "Publish › Map Book", make).inputs(map_inputs).roles(&[]).effects(none)
        .params(r##"{"title"?: default the project's name, "subtitle"?, "author"?, "map"?: default the active one, "layer"?: a polygon layer: a page for each of its features (default: none, the map as it is in view), "nameField"?: names the pages, "fields"?: [names] (shown on each page; default up to eight), "cover"?: "band"|"planet"|"letters"|"mist", "page"?, "orientation"?, "accent"?, "most"?: features at most (default 150)} → cover, title page, contents, the map across two pages, a page a feature, back cover"##),
        C::new("book.addPage", "Add Book Page", "Publish › Map Book", add_page).inputs(map_inputs).roles(&[]).effects(none.with(crate::policy::Effect::Files)).when(need_book)
        .params(r#"{"book"?, "kind": "map"|"mapText"|"maps" (a map and four details)|"spread" (a map across two facing pages)|"chapter"|"text"|"picture"|"title"|"contents"|"cover"|"back"|"blank", "title"?, "text"?, "author"? (a title page's or cover's), "columns"?: 1|2 (contents), "map"?: name (default the active map, as it is in view), "theme"?: a map theme its frames follow, "path"?|"image"?: base64|"data"?: base64 (a picture's), "cover"?: "band"|"planet"|"letters"|"mist", "at"?: page index (default: the end, before the back cover)} → the page and its layout, to change as any layout"#),
        C::new("book.addLayouts", "Add Layouts to Book", "Publish › Map Book", add_layouts).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r#"{"book"?, "layouts": [names], "at"?: page index} (one with a map series gives a page for each of its features; one twice as wide as the book's pages lies across two)"#),
        C::new("book.setPage", "Book Page", "Publish › Map Book", set_page).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r#"{"book"?, "page": index, "title"?: its name in the contents ("" leaves it out), "chapter"?: bool, "plain"?: bool (no page number or running head)}"#),
        C::new("book.movePage", "Move Book Page", "Publish › Map Book", move_page).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r#"{"book"?, "page": index, "to": index}"#),
        C::new("book.removePage", "Remove Book Page", "Publish › Map Book", remove_page).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r#"{"book"?, "page": index, "keepLayout"?: bool (default false: a layout no page shows any more goes too)}"#),
        C::new("book.duplicatePage", "Duplicate Book Page", "Publish › Map Book", duplicate_page).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r#"{"book"?, "page": index} (its layout copied, to change on its own)"#),
        C::new("book.set", "Book Settings", "Publish › Map Book", set).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r##"{"book"?, "name"?, "numbers"?: bool (page numbers), "heads"?: bool (running heads), "accent"?: "#RRGGBB"}"##),
        C::new("book.activate", "Open Map Book", "Publish › Map Book", |s, p| {
            let i = index(s, p)?;
            s.active_book = Some(i);
            Ok(json!({"book": i}))
        }).inputs(object_inputs).roles(&[]).effects(none).view().when(need_book)
        .params(r#"{"book": name|index}"#),
        C::new("book.remove", "Delete Map Book", "Publish › Map Book", |s, p| {
            let i = index(s, p)?;
            let book = s.project.books.remove(i);
            s.active_book = None;
            if !b(p, "keepLayouts").unwrap_or(false) {
                for page in book.pages {
                    drop_layout(s, &page.layout);
                }
            }
            Ok(Value::Null)
        }).inputs(object_inputs).roles(&[]).effects(none).when(need_book)
        .params(r#"{"book"?, "keepLayouts"?: bool (default false: layouts only its pages show go too)}"#),
        C::new("book.export", "Export Map Book", "Publish › Output", |s, p| {
            super::exports::file_command(s, "book.export", p, |s, out| {
                let i = index(s, p)?;
                let lower = out.path.to_ascii_lowercase();
                let html = lower.ends_with(".html") || lower.ends_with(".htm");
                if !html && !lower.ends_with(".pdf") {
                    return Err("export to a .pdf or .html file".into());
                }
                let dpi = f(p, "dpi").unwrap_or(if html { 110.0 } else { 200.0 }).clamp(48.0, 300.0);
                let (bytes, sheets) = if html { flipbook(s, i, dpi, out)? } else { printed(s, i, p, dpi, out)? };
                let answer = json!({"path": out.path, "pages": s.project.books.get(i).map(|b| b.pages.len()), "sheets": sheets, "bytes": bytes.len()});
                Ok(super::exports::Made::new(bytes, answer))
            })
        }).inputs(map_inputs).roles(&[]).effects(none.with(crate::policy::Effect::Files)).view().when(need_book)
        .params(r#"{"book"?, "path": "*.pdf|*.html" (HTML: a book to turn page by page in any browser), "arrange"?: "pages" (default: one a sheet)|"spreads" (facing pages side by side)|"booklet" (two a side, in the order that folds into a book: print on both sides, turned over the short edge, fold, staple), "section"?: pages in each folded section, a multiple of 4 (0, the default: one booklet), "dpi"?: 48 to 300, "lossless"?: bool (PDF: reliefs, images and photographs exactly as they are, the file many times larger; default false: as fine JPEG)}"#),
    ]
}

/// The book shown: the one opened last, else the last there is.
pub fn shown(s: &Session) -> Option<usize> {
    index(s, &Value::Null).ok()
}

/// The book named or numbered by `book`, else the open one, else the last.
fn index(input: &impl super::InputSource, p: &Value) -> Result<usize, String> {
    let context = input.input_context();
    let s = &context;
    let books = &s.project.books;
    match p.get("book") {
        None | Some(Value::Null) => s
            .active_book
            .filter(|i| *i < books.len())
            .or_else(|| books.len().checked_sub(1))
            .ok_or_else(|| "make a map book first (Publish › New Map Book)".into()),
        Some(Value::String(n)) => books.iter().position(|b| b.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("no map book '{n}'")),
        Some(_) => uint(p, "book")
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < books.len())
            .ok_or_else(|| "book must be a map book's name or index".into()),
    }
}

fn object_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let i = index(input, p)?;
    let mut inputs = super::Inputs::layers(std::iter::empty());
    inputs.state = json!({"book": i, "name": input.project.books.get(i).map(|b| &b.name)});
    Ok(inputs)
}

/// The maps a book's pages may show: every one of the project's.
fn map_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let i = index(input, p).ok();
    let mut inputs = super::Inputs::layers(std::iter::empty());
    for map in &input.project.maps {
        inputs.extend(super::tiles::render_inputs(map));
        inputs.maps.push(map.instance_id());
    }
    inputs.state = json!({"book": i, "tiles": inputs.state});
    Ok(inputs)
}

fn page_index(s: &Session, i: usize, p: &Value) -> Result<usize, String> {
    let n = s.project.books.get(i).map_or(0, |b| b.pages.len());
    uint(p, "page")
        .and_then(|k| usize::try_from(k).ok())
        .filter(|k| *k < n)
        .ok_or_else(|| format!("page must be 0 to {}", n.saturating_sub(1)))
}

fn new_book(s: &mut Session, p: &Value) -> Result<usize, String> {
    if s.project.books.len() >= crate::project::MAX_ITEMS {
        return Err(format!("a project holds at most {} map books", crate::project::MAX_ITEMS));
    }
    let square = ps(p, "page").is_some_and(|x| x.eq_ignore_ascii_case("square"));
    let (width, height) = if square {
        (210.0, 210.0)
    } else {
        let exact = f(p, "width").is_some() && f(p, "height").is_some() && ps(p, "page").is_none();
        let turned = ps(p, "orientation").or(if exact { None } else { Some("portrait") });
        let of = ps(p, "page").or(if exact { None } else { Some("a4") });
        super::layout::page_size(&json!({"page": of, "orientation": turned, "width": p.get("width"), "height": p.get("height")}), None)?
    };
    let given = super::within("name", "a map book's name", ps(p, "name").unwrap_or("Map Book").trim(), 200)?;
    let given = if given.is_empty() { "Map Book".to_string() } else { given };
    let name = super::numbered(&given, |n| s.project.books.iter().any(|b| b.name.eq_ignore_ascii_case(n)));
    let accent = super::layout::color(p, "accent", Book::default().accent)?;
    s.project.books.push(Book { name, width, height, accent, ..Book::default() });
    let i = s.project.books.len() - 1;
    s.active_book = Some(i);
    Ok(i)
}

/// A page being laid out: its layout, and the measures its parts are given in.
struct Sheet<'a> {
    s: &'a mut Session,
    li: usize,
    w: f64,
    h: f64,
    /// How large it is beside an A4 page: its margins and texts grow with it.
    k: f64,
    accent: Rgba,
    /// The map theme its frames follow.
    theme: Option<String>,
}

const INK: Rgba = Rgba([0x22, 0x2B, 0x33, 0xFF]);
const DIM: Rgba = Rgba([0x6A, 0x76, 0x80, 0xFF]);
const WHITE: Rgba = Rgba([0xFF, 0xFF, 0xFF, 0xFF]);

/// A box on a page: x, y, width and height in millimetres.
type Rect = (f64, f64, f64, f64);

/// How a text is set.
#[derive(Clone, Copy)]
struct Set {
    size: f64,
    color: Rgba,
    bold: bool,
    align: TextAlign,
    valign: TextVAlign,
}

impl Set {
    fn of(size: f64, color: Rgba) -> Set {
        Set { size, color, bold: false, align: TextAlign::Left, valign: TextVAlign::Top }
    }
    fn bold(self) -> Set {
        Set { bold: true, ..self }
    }
    fn align(self, align: TextAlign) -> Set {
        Set { align, ..self }
    }
    fn valign(self, valign: TextVAlign) -> Set {
        Set { valign, ..self }
    }
}

fn words(text: &str, set: Set) -> ElementKind {
    let mut kind = ElementKind::text(text, set.size, set.color, set.bold);
    if let ElementKind::Text { align, valign, wrap, .. } = &mut kind {
        (*align, *valign, *wrap) = (set.align, set.valign, true);
    }
    kind
}

fn plain_box(fill: Rgba) -> ElementKind {
    ElementKind::Rectangle { fill, outline: Rgba([0, 0, 0, 0]), width: 0.0, radius: 0.0, dash: None }
}

impl<'a> Sheet<'a> {
    /// A new blank layout named `name`, of book `i`'s page size, `across` pages wide.
    fn new(s: &'a mut Session, i: usize, name: &str, across: f64) -> Result<Sheet<'a>, String> {
        if s.project.layouts.len() >= crate::project::MAX_LAYOUTS {
            return Err(format!("a project holds at most {} layouts; remove some first", crate::project::MAX_LAYOUTS));
        }
        let (w, h, accent) = s.project.books.get(i).map(|b| (b.width, b.height, b.accent)).ok_or("no map book")?;
        let base: String = name.lines().next().unwrap_or("").trim().chars().take(80).collect();
        let base = if base.is_empty() { "Page".to_string() } else { base };
        let name = super::numbered(&base, |n| s.project.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(n)));
        s.project.layouts.push(Layout::new(name, w * across, h));
        let li = s.project.layouts.len() - 1;
        Ok(Sheet { s, li, w: w * across, h, k: (w * h / (210.0 * 297.0)).sqrt(), accent, theme: None })
    }

    fn margin(&self) -> f64 {
        16.0 * self.k
    }

    fn put(&mut self, name: &str, at: Rect, kind: ElementKind) -> u32 {
        self.s.project.layouts.get_mut(self.li).map_or(0, |l| l.add(name, at, kind))
    }

    fn text(&mut self, name: &str, at: Rect, text: &str, set: Set) -> u32 {
        let set = Set { size: set.size * self.k, ..set };
        self.put(name, at, words(text, set))
    }

    fn fill(&mut self, name: &str, at: Rect, color: Rgba) -> u32 {
        self.put(name, at, plain_box(color))
    }

    fn run(&mut self, id: &str, mut p: Value) -> Result<Value, String> {
        p["layout"] = json!(self.li);
        self.s.run(id, &p)
    }

    /// A map frame of `map` (its view), without a border when `bare`.
    fn map(&mut self, map: &str, at: Rect, bare: bool) -> Result<u32, String> {
        let v = self.run("layout.addFrame", json!({"map": map, "x": at.0, "y": at.1, "w": at.2, "h": at.3}))?;
        let id = v["element"].as_u64().and_then(|v| u32::try_from(v).ok()).ok_or("no map frame was made")?;
        let border = if bare { json!({"width": 0}) } else { json!({"width": 0.75, "color": "#40484F"}) };
        self.run("layout.update", json!({"element": id, "border": border}))?;
        if let Some(theme) = self.theme.clone() {
            self.run("layout.frameLayers", json!({"element": id, "theme": theme}))?;
        }
        Ok(id)
    }

    /// The scale bar, north arrow and legend of map frame `frame`, over the corners of the box `at`.
    fn furniture(&mut self, frame: u32, at: Rect, legend: bool) -> Result<(), String> {
        let k = self.k;
        let (x, y, w, h) = at;
        let (bw, bh) = ((w * 0.34).min(62.0 * k), 9.0 * k);
        self.put("Scale Bar", (x + w - bw - 4.0 * k, y + h - bh - 4.0 * k, bw, bh), ElementKind::scale_bar(frame));
        self.put("North Arrow", (x + w - 15.0 * k, y + 4.0 * k, 11.0 * k, 16.0 * k), ElementKind::north_arrow(frame));
        if legend {
            let (lw, lh) = ((w * 0.33).min(58.0 * k), (h * 0.42).min(88.0 * k));
            self.run(
                "layout.addElement",
                json!({"kind": "legend", "frame": frame, "title": "", "textSize": (11.0 * k).clamp(4.0, 100.0), "x": x + 4.0 * k, "y": y + 4.0 * k, "w": lw, "h": lh}),
            )?;
        }
        Ok(())
    }

    /// A page's heading: its title over a rule of the book's colour; how far down it reaches.
    fn heading(&mut self, title: &str, w: f64) -> f64 {
        let (m, k) = (self.margin(), self.k);
        let accent = self.accent;
        self.text("Title", (m, m, w - 2.0 * m, 13.0 * k), title, Set::of(30.0, accent).bold().valign(TextVAlign::Middle));
        self.fill("Rule", (m, m + 14.0 * k, 24.0 * k, 1.2 * k), accent);
        m + 19.0 * k
    }

    fn name(&self) -> String {
        self.s.project.layouts.get(self.li).map(|l| l.name.clone()).unwrap_or_default()
    }
}

/// The map given by `map`, else the active one.
fn map_named(s: &Session, p: &Value) -> Result<String, String> {
    match ps(p, "map") {
        Some(n) => {
            s.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(n)).map(|m| m.name.clone()).ok_or_else(|| format!("no map '{n}'"))
        }
        None => Ok(s.map().name.clone()),
    }
}

/// Where pages go when no place is given: the end, before a back cover.
fn end_of(book: &Book) -> usize {
    let n = book.pages.len();
    let back = n > 1 && book.pages.last().is_some_and(|p| p.plain && p.title.is_empty() && !p.layout.is_empty() && p.part == Part::Whole);
    n - usize::from(back)
}

/// Puts `pages` in book `i` at `at`; the first one's index once pages two wide lie open.
fn insert(s: &mut Session, i: usize, at: Option<usize>, pages: Vec<BookPage>) -> Result<usize, String> {
    let book = s.project.books.get_mut(i).ok_or("no map book")?;
    if book.pages.len() + pages.len() > MAX_PAGES {
        return Err(format!("a map book holds at most {MAX_PAGES} pages"));
    }
    let mut at = at.unwrap_or_else(|| end_of(book)).min(book.pages.len());
    // Never between the halves of a page two wide.
    if book.pages.get(at).is_some_and(|p| p.part == Part::Right) {
        at += 1;
    }
    let first = pages.first().cloned();
    book.pages.splice(at..at, pages);
    book.settle();
    let at = (at.saturating_sub(1)..book.pages.len()).find(|k| book.pages.get(*k) == first.as_ref()).unwrap_or(at);
    refresh(s, i);
    Ok(at)
}

fn add_page(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let kind = ps(p, "kind").ok_or("kind is required")?;
    let kind = KINDS
        .iter()
        .map(|k| k.0)
        .find(|k| k.eq_ignore_ascii_case(kind))
        .ok_or_else(|| format!("kind is one of {}", KINDS.map(|k| k.0).join(", ")))?;
    let title = super::within("title", "a page's title", ps(p, "title").unwrap_or("").trim(), MAX_TITLE)?;
    let text = super::within("text", "a page's text", ps(p, "text").unwrap_or("").trim(), 20_000)?;
    let at = uint(p, "at").and_then(|v| usize::try_from(v).ok());
    let was = s.active_layout;
    let at = match kind {
        "cover" => Some(at.unwrap_or(0)),
        "back" => Some(at.unwrap_or(usize::MAX)),
        _ => at,
    };
    let pages = lay_out(s, i, kind, &title, &text, p)?;
    s.active_layout = was;
    let shown = pages.first().map(|p| p.layout.clone()).unwrap_or_default();
    let k = insert(s, i, at, pages)?;
    let li = s.project.layouts.iter().position(|l| l.name == shown);
    Ok(json!({"book": i, "page": k, "layout": li, "name": shown}))
}

/// The layout of a page of `kind`, and the book's pages that show it.
fn lay_out(s: &mut Session, i: usize, kind: &str, title: &str, text: &str, p: &Value) -> Result<Vec<BookPage>, String> {
    let named = |fallback: &str| if title.is_empty() { fallback.to_string() } else { title.to_string() };
    let theme = ps(p, "theme").map(str::to_string);
    let book = s.project.books.get(i).map(|b| b.name.clone()).ok_or("no map book")?;
    let about = |fallback: &str| if text.is_empty() { fallback.to_string() } else { text.to_string() };
    const WRITE: &str = "Write about this map here: what it shows, where the data come from and what to look for. Open the page to change its words, maps and pictures.";
    Ok(match kind {
        "blank" => vec![BookPage { plain: true, ..BookPage::default() }],
        "map" => {
            let (map, title) = (map_named(s, p)?, named("Map"));
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (m, w, h) = (sh.margin(), sh.w, sh.h);
            let top = sh.heading(&title, w);
            let at = (m, top, w - 2.0 * m, h - top - m);
            let frame = sh.map(&map, at, false)?;
            sh.furniture(frame, at, true)?;
            vec![BookPage::of(sh.name(), title)]
        }
        "mapText" => {
            let (map, title) = (map_named(s, p)?, named("Map"));
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (m, w, h, k) = (sh.margin(), sh.w, sh.h, sh.k);
            let top = sh.heading(&title, w);
            let wide = w > h;
            let (at, beside) = if wide {
                let mw = (w - 2.0 * m) * 0.66;
                ((m, top, mw, h - top - m), (m + mw + 7.0 * k, top, w - 2.0 * m - mw - 7.0 * k, h - top - m))
            } else {
                let mh = (h - top - m) * 0.66;
                ((m, top, w - 2.0 * m, mh), (m, top + mh + 7.0 * k, w - 2.0 * m, h - top - m - mh - 7.0 * k))
            };
            let frame = sh.map(&map, at, false)?;
            sh.furniture(frame, at, true)?;
            sh.text("Text", beside, &about(WRITE), Set::of(14.0, INK));
            vec![BookPage::of(sh.name(), title)]
        }
        "maps" => {
            let (map, title) = (map_named(s, p)?, named("Map and Details"));
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (m, w, h, k) = (sh.margin(), sh.w, sh.h, sh.k);
            let top = sh.heading(&title, w);
            let gap = 3.0 * k;
            let mh = (h - top - m) * 0.52;
            let at = (m, top, w - 2.0 * m, mh);
            let frame = sh.map(&map, at, false)?;
            sh.furniture(frame, at, true)?;
            let (dw, dh) = ((w - 2.0 * m - gap) / 2.0, (h - top - m - mh - 2.0 * gap) / 2.0);
            for n in 0..4 {
                let (x, y) = (m + (n % 2) as f64 * (dw + gap), top + mh + gap + (n / 2) as f64 * (dh + gap));
                let detail = sh.map(&map, (x, y, dw, dh), false)?;
                closer(sh.s, sh.li, detail, frame, at, n);
                let label = sh.text(
                    &format!("Detail {}", n + 1),
                    (x + 2.0 * k, y + 2.0 * k, dw - 4.0 * k, 7.0 * k),
                    &format!("DETAIL {}", n + 1),
                    Set::of(10.0, INK).bold(),
                );
                sh.run("layout.look", json!({"element": label, "outline": {"color": "#FFFFFFD0", "width": 2.2}}))?;
            }
            vec![BookPage::of(sh.name(), title)]
        }
        "spread" => {
            let (map, title) = (map_named(s, p)?, named("Map"));
            let mut sh = Sheet::new(s, i, &title, 2.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            let accent = sh.accent;
            // The map to the edges, a column of words at the far right.
            let column = w * 0.17;
            let frame = sh.map(&map, (0.0, 0.0, w - column, h), true)?;
            let id = sh.text("Title", (m, m, w * 0.4, 14.0 * k), &title, Set::of(30.0, accent).bold());
            sh.run("layout.look", json!({"element": id, "outline": {"color": "#FFFFFFC8", "width": 3}}))?;
            sh.run(
                "layout.addElement",
                json!({"kind": "legend", "frame": frame, "title": "", "textSize": (11.5 * k).clamp(4.0, 100.0), "x": m, "y": m + 18.0 * k, "w": 62.0 * k, "h": h * 0.4}),
            )?;
            sh.put("Scale Bar", (m, h - m - 10.0 * k, 66.0 * k, 9.0 * k), ElementKind::scale_bar(frame));
            sh.put("North Arrow", (w - column - 18.0 * k, m, 12.0 * k, 18.0 * k), ElementKind::north_arrow(frame));
            sh.fill("Band", (w - column, 0.0, column, h * 0.34), accent);
            sh.fill("Column", (w - column, h * 0.34, column, h * 0.66), WHITE);
            let inner = 7.0 * k;
            sh.text(
                "Heading",
                (w - column + inner, h * 0.34 - 40.0 * k, column - 2.0 * inner, 34.0 * k),
                &title,
                Set::of(20.0, WHITE).bold().valign(TextVAlign::Bottom),
            );
            sh.text(
                "Text",
                (w - column + inner, h * 0.34 + 9.0 * k, column - 2.0 * inner, h * 0.66 - 9.0 * k - m),
                &about(WRITE),
                Set::of(10.0, INK),
            );
            let name = sh.name();
            let half = |part, title: &str| BookPage { part, plain: true, ..BookPage::of(name.clone(), title) };
            vec![half(Part::Left, &title), half(Part::Right, "")]
        }
        "chapter" => {
            let title = named("Chapter");
            let number = s.project.books.get(i).map_or(1, |b| b.pages.iter().filter(|p| p.chapter).count() + 1);
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            let accent = sh.accent;
            sh.fill("Band", (0.0, 0.0, w, h * 0.42), accent);
            sh.text(
                "Number",
                (m, h * 0.42 - 74.0 * k, w - 2.0 * m, 40.0 * k),
                &format!("{number:02}"),
                Set::of(96.0, Rgba([0xFF, 0xFF, 0xFF, 0x70])).bold(),
            );
            sh.text(
                "Title",
                (m, h * 0.42 - 32.0 * k, w - 2.0 * m, 26.0 * k),
                &title,
                Set::of(34.0, WHITE).bold().valign(TextVAlign::Bottom),
            );
            sh.text(
                "Text",
                (m, h * 0.42 + 12.0 * k, (w - 2.0 * m) * 0.75, h * 0.5),
                &about("What this chapter is about."),
                Set::of(12.0, INK),
            );
            vec![BookPage { chapter: true, plain: true, ..BookPage::of(sh.name(), title) }]
        }
        "text" => {
            let title = named("About");
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, m) = (sh.w, sh.h, sh.margin());
            let top = sh.heading(&title, w);
            sh.text("Text", (m, top, w - 2.0 * m, h - top - m), &about("Write here."), Set::of(14.0, INK));
            vec![BookPage::of(sh.name(), title)]
        }
        "picture" => {
            let image = match ps(p, "data") {
                Some(d) => super::graphics::picture(&json!({"image": d}))?,
                None => super::graphics::picture(p)?,
            };
            let title = named("Picture");
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            sh.run(
                "layout.addElement",
                json!({"kind": "picture", "image": image, "x": m, "y": m, "w": w - 2.0 * m, "h": h - 2.0 * m - 16.0 * k}),
            )?;
            sh.text("Text", (m, h - m - 12.0 * k, w - 2.0 * m, 12.0 * k), &about(&title), Set::of(10.0, DIM));
            vec![BookPage::of(sh.name(), title)]
        }
        "title" => {
            let (title, author) = (named(&book), ps(p, "author").unwrap_or("").trim().to_string());
            let mut sh = Sheet::new(s, i, "Title Page", 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            let accent = sh.accent;
            let mid = TextAlign::Center;
            sh.text(
                "Title",
                (m, h * 0.22, w - 2.0 * m, h * 0.24),
                &title,
                Set::of(38.0, accent).bold().align(mid).valign(TextVAlign::Bottom),
            );
            sh.fill("Rule", (w / 2.0 - 15.0 * k, h * 0.48, 30.0 * k, 1.2 * k), accent);
            sh.text("Subtitle", (m, h * 0.505, w - 2.0 * m, h * 0.16), text, Set::of(16.0, INK).align(mid));
            sh.text("Author", (m, h * 0.85, w - 2.0 * m, h * 0.09), &author, Set::of(13.0, INK).align(mid).valign(TextVAlign::Bottom));
            vec![BookPage { plain: true, ..BookPage::of(sh.name(), "") }]
        }
        "contents" => {
            let title = named("Contents");
            // Two columns for a long book.
            let long = s.project.books.get(i).is_some_and(|b| b.pages.iter().filter(|p| !p.title.is_empty()).count() > 42);
            let columns = usize::from(long || uint(p, "columns") == Some(2)) + 1;
            let mut sh = Sheet::new(s, i, &title, 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            let top = sh.heading(&title, w) + 3.0 * k;
            let gap = 10.0 * k;
            let cw = (w - 2.0 * m - gap * (columns - 1) as f64) / columns as f64;
            for (c, (names, numbers)) in CONTENTS.iter().take(columns).enumerate() {
                let x = m + c as f64 * (cw + gap);
                let kind = |align| {
                    let mut kind = words("", Set::of(15.0 * k, INK).align(align));
                    if let ElementKind::Text { wrap, .. } = &mut kind {
                        *wrap = false;
                    }
                    kind
                };
                sh.put(names, (x, top, cw - 14.0 * k, h - top - m), kind(TextAlign::Left));
                sh.put(numbers, (x + cw - 14.0 * k, top, 14.0 * k, h - top - m), kind(TextAlign::Right));
            }
            vec![BookPage::of(sh.name(), "")]
        }
        "cover" => {
            let style = ps(p, "cover").unwrap_or("band");
            let style = COVERS
                .iter()
                .map(|c| c.0)
                .find(|c| c.eq_ignore_ascii_case(style))
                .ok_or_else(|| format!("cover is one of {}", COVERS.map(|c| c.0).join(", ")))?;
            let (map, title, author) = (map_named(s, p)?, named(&book), ps(p, "author").unwrap_or("").trim().to_string());
            let mut sh = Sheet::new(s, i, "Front Cover", 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            let accent = sh.accent;
            // Of the book's colour, the map is over it; else over the whole page.
            let band = style == "band";
            sh.map(&map, (0.0, 0.0, w, if band { h * 0.66 } else { h }), true)?;
            if band {
                let y = h * 0.66;
                let bh = h - y;
                let sun = Rgba::rgb(0xF2, 0xB1, 0x41);
                sh.fill("Band", (0.0, y, w, bh), accent);
                sh.fill("Edge", (0.0, y, w, 1.6 * k), sun);
                sh.text("Title", (m, y + 8.0 * k, w - 2.0 * m, bh * 0.44), &title, Set::of(46.0, WHITE).bold().valign(TextVAlign::Bottom));
                sh.text("Subtitle", (m, y + 11.0 * k + bh * 0.44, w - 2.0 * m, bh * 0.22), text, Set::of(18.0, WHITE));
                sh.text("Author", (m, h - 20.0 * k, w - 2.0 * m, 10.0 * k), &author, Set::of(14.0, WHITE).valign(TextVAlign::Bottom));
            } else {
                sh.run("layout.cover", json!({"style": style, "title": title.replace(": ", ":\n"), "subtitle": text, "note": author}))?;
            }
            vec![BookPage { plain: true, ..BookPage::of(sh.name(), "") }]
        }
        _ => {
            let title = named(&book);
            let mut sh = Sheet::new(s, i, "Back Cover", 1.0)?;
            sh.theme.clone_from(&theme);
            let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
            let accent = sh.accent;
            sh.fill("Ground", (0.0, 0.0, w, h), accent);
            sh.fill("Rule", (m, h * 0.80, 30.0 * k, 1.4 * k), Rgba::rgb(0xF2, 0xB1, 0x41));
            sh.text("Text", (m, m * 1.5, w - 2.0 * m, h * 0.6), text, Set::of(13.0, WHITE));
            sh.text("Title", (m, h * 0.82, w - 2.0 * m, h * 0.1), &title, Set::of(16.0, WHITE).bold());
            vec![BookPage { plain: true, ..BookPage::of(sh.name(), "") }]
        }
    })
}

/// Zooms a detail's frame into quarter `n` of the map in frame `of`, whose box is `at`.
fn closer(s: &mut Session, li: usize, detail: u32, of: u32, at: Rect, n: usize) {
    let Some(l) = s.project.layouts.get_mut(li) else { return };
    let Some(ElementKind::MapFrame { center: c, scale: from, .. }) = l.element(of).map(|e| e.kind.clone()) else { return };
    if let Some(ElementKind::MapFrame { center, scale, .. }) = l.element_mut(detail).map(|e| &mut e.kind) {
        // The frame's ground size, in degrees near enough: a place to start from.
        let across = at.2 / 1000.0 * from / (111_320.0 * c.y.to_radians().cos().abs().max(0.05));
        let down = at.3 / 1000.0 * from / 111_320.0;
        let (dx, dy) = (if n.is_multiple_of(2) { -0.22 } else { 0.22 }, if n < 2 { 0.2 } else { -0.2 });
        center.x = (c.x + across * dx).clamp(-180.0, 180.0);
        center.y = (c.y + down * dy).clamp(-85.0, 85.0);
        *scale = (from / 3.2).max(rustgis_map::layout::MIN_FRAME_SCALE);
    }
}

fn add_layouts(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let given: Vec<String> = p
        .get("layouts")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .filter(|v: &Vec<String>| !v.is_empty())
        .ok_or("layouts is required: the names of layouts")?;
    let page = s.project.books.get(i).map(|b| b.width / b.height).ok_or("no map book")?;
    let mut pages = Vec::new();
    for name in given {
        let li = s.project.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("no layout '{name}'"))?;
        let Some(l) = s.project.layouts.get(li) else { continue };
        let (name, wide) = (l.name.clone(), l.width / l.height > page * 1.6);
        if let Some(rows) = super::layout::series_pages(s, li) {
            pages.extend(rows.into_iter().enumerate().map(|(k, title)| BookPage { row: Some(k), ..BookPage::of(name.clone(), title) }));
        } else if wide {
            let half = |part, title: &str| BookPage { part, plain: true, ..BookPage::of(name.clone(), title) };
            pages.extend([half(Part::Left, &name), half(Part::Right, "")]);
        } else {
            pages.push(BookPage::of(name.clone(), name));
        }
    }
    let n = pages.len();
    let at = insert(s, i, uint(p, "at").and_then(|v| usize::try_from(v).ok()), pages)?;
    Ok(json!({"book": i, "page": at, "pages": n}))
}

/// Fields worth a reader's look: not the ids and measures a file keeps for itself.
fn worth(fields: &[rustgis_data::Field], name: &str) -> Vec<String> {
    let kept = |n: &str| {
        let l = n.to_ascii_lowercase();
        !(l == "id"
            || l == "fid"
            || l.starts_with("objectid")
            || l.starts_with("shape")
            || l.starts_with("geom")
            || l.starts_with("ogc_")
            || l.starts_with("st_"))
    };
    fields.iter().map(|f| f.name.clone()).filter(|n| kept(n) && !n.eq_ignore_ascii_case(name)).take(8).collect()
}

fn make(s: &mut Session, p: &Value) -> CmdResult {
    let was = s.active_layout;
    let map = map_named(s, p)?;
    let default = if s.project.name.trim().is_empty() { "Atlas".to_string() } else { s.project.name.clone() };
    let given = |k: &str, most: usize| super::within(k, "an atlas's text", ps(p, k).unwrap_or("").trim(), most);
    let (mut title, subtitle, author) = (given("title", 200)?, given("subtitle", 400)?, given("author", 200)?);
    if title.is_empty() {
        title = default;
    }
    // What is asked of the layer is checked before anything is made.
    let series = match ps(p, "layer") {
        None => None,
        Some(n) => {
            let m = s.project.maps.iter().find(|m| m.name == map).ok_or("no map")?;
            let layer = m.layer_by_name(n).filter(|l| !l.is_raster()).ok_or_else(|| format!("no feature layer '{n}' in {map}"))?;
            if layer.dataset.features.is_empty() {
                return Err(format!("{n} has no features"));
            }
            let fields = &layer.dataset.fields;
            let field = match ps(p, "nameField") {
                Some(k) => fields
                    .iter()
                    .find(|x| x.name.eq_ignore_ascii_case(k))
                    .map(|x| x.name.clone())
                    .ok_or_else(|| format!("no field '{k}'"))?,
                None => layer.labels.default.field.clone(),
            };
            let shown: Vec<String> = match p.get("fields").and_then(Value::as_array) {
                Some(a) => a
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|k| fields.iter().any(|x| x.name == **k))
                    .take(16)
                    .map(str::to_string)
                    .collect(),
                None => worth(fields, &field),
            };
            Some((layer.name.clone(), field, shown))
        }
    };
    let most = uint(p, "most").and_then(|v| usize::try_from(v).ok()).unwrap_or(150).clamp(1, MAX_PAGES - 20);
    let mut of = p.clone();
    of["name"] = json!(title);
    let i = new_book(s, &of)?;
    let made = (|| -> Result<(), String> {
        let cover = json!({"map": map, "cover": p.get("cover"), "author": author});
        let mut pages = lay_out(s, i, "cover", &title, &subtitle, &cover)?;
        pages.extend(lay_out(s, i, "blank", "", "", &Value::Null)?);
        pages.extend(lay_out(s, i, "title", &title, &subtitle, &cover)?);
        let contents = pages.len();
        pages.push(BookPage { plain: true, ..BookPage::default() });
        pages.extend(lay_out(s, i, "blank", "", "", &Value::Null)?);
        pages.extend(lay_out(s, i, "spread", &map, "", &cover)?);
        let mut listed = 1;
        if let Some((layer, field, shown)) = &series {
            let rows = feature_pages(s, i, (&map, layer, field, shown), most)?;
            listed += rows.len();
            pages.extend(rows);
        } else {
            for kind in ["mapText", "maps"] {
                pages.extend(lay_out(s, i, kind, "", "", &cover)?);
                listed += 1;
            }
        }
        let columns = if listed > 42 { 2 } else { 1 };
        if let (Some(at), Some(page)) =
            (pages.get_mut(contents), lay_out(s, i, "contents", "", "", &json!({"columns": columns}))?.into_iter().next())
        {
            *at = page;
        }
        // Full sheets of four, so it folds, the back cover last.
        while !(pages.len() + 1).is_multiple_of(4) {
            pages.extend(lay_out(s, i, "blank", "", "", &Value::Null)?);
        }
        pages.extend(lay_out(s, i, "back", &title, &subtitle, &cover)?);
        insert(s, i, Some(0), pages).map(|_| ())
    })();
    s.active_layout = was;
    if let Err(e) = made {
        s.project.books.remove(i);
        s.active_book = None;
        return Err(e);
    }
    let book = s.project.books.get(i).ok_or("no map book")?;
    Ok(json!({"book": i, "name": book.name, "pages": book.pages.len()}))
}

/// One layout whose map series has a page for each feature: the map, where it is, its name and
/// what the layer says of it. Its pages, by name.
fn feature_pages(
    s: &mut Session,
    i: usize,
    (map, layer, field, shown): (&str, &str, &str, &[String]),
    most: usize,
) -> Result<Vec<BookPage>, String> {
    let labels: Vec<(String, String)> = s
        .project
        .maps
        .iter()
        .find(|m| m.name == map)
        .and_then(|m| m.layer_by_name(layer))
        .map(|l| {
            let of = |n: &String| l.dataset.fields.iter().find(|f| f.name == *n).map(|f| (f.display().replace('_', " "), n.clone()));
            shown.iter().filter_map(of).collect()
        })
        .unwrap_or_default();
    let mut sh = Sheet::new(s, i, &format!("{layer} Page"), 1.0)?;
    let (w, h, k, m) = (sh.w, sh.h, sh.k, sh.margin());
    let top = sh.heading("{pageName}", w);
    let wide = w > h;
    let gap = 6.0 * k;
    // The map, and beside it (under it, on an upright page) where it is and what is known of it.
    let (at, side) = if wide {
        let mw = (w - 2.0 * m) * 0.70;
        ((m, top, mw, h - top - m), (m + mw + gap, top, w - 2.0 * m - mw - gap, h - top - m))
    } else {
        let mh = (h - top - m) * 0.70;
        ((m, top, w - 2.0 * m, mh), (m, top + mh + gap, w - 2.0 * m, h - top - m - mh - gap))
    };
    let frame = sh.map(map, at, false)?;
    sh.furniture(frame, at, false)?;
    let small = if wide { (side.0, side.1, side.2, (side.3 * 0.38).min(side.2)) } else { (side.0, side.1, side.2 * 0.32, side.3) };
    let locator = sh.map(map, small, false)?;
    sh.run("layout.frameZoom", json!({"element": locator, "to": "layer", "layer": layer}))?;
    sh.run("layout.addElement", json!({"kind": "extentIndicator", "frame": locator, "of": frame}))?;
    // Then what is known of it, and the map's legend.
    let (facts, legend) = if wide {
        let (y, room) = (small.1 + small.3 + gap, side.3 - small.3 - gap);
        ((side.0, y, side.2, room * 0.5), (side.0, y + room * 0.5 + gap, side.2, room * 0.5 - gap))
    } else {
        let (x, room) = (side.0 + small.2 + gap, side.2 - small.2 - gap);
        ((x, side.1, room * 0.56, side.3), (x + room * 0.56 + gap, side.1, room * 0.44 - gap, side.3))
    };
    sh.run(
        "layout.addElement",
        json!({"kind": "legend", "frame": frame, "title": "", "fit": rustgis_map::layout::LegendFit::AdjustSize.code(), "textSize": (11.0 * k).clamp(4.0, 100.0), "x": legend.0, "y": legend.1, "w": legend.2, "h": legend.3}),
    )?;
    let (names, values): (Vec<String>, Vec<String>) =
        labels.into_iter().map(|(label, n)| (label, format!("[% \"{}\" %]", n.replace('"', "\"\"")))).unzip();
    if !names.is_empty() {
        let line = |name: &str, at: Rect, lines: &[String], set: Set, sh: &mut Sheet| {
            let mut kind = words(&lines.join("\n"), Set { size: set.size * sh.k, ..set });
            if let ElementKind::Text { wrap, .. } = &mut kind {
                *wrap = false;
            }
            sh.put(name, at, kind);
        };
        line("Facts: Names", (facts.0, facts.1, facts.2 * 0.45, facts.3), &names, Set::of(13.0, DIM), &mut sh);
        line("Facts: Values", (facts.0 + facts.2 * 0.47, facts.1, facts.2 * 0.53, facts.3), &values, Set::of(13.0, INK).bold(), &mut sh);
    }
    let mut series = json!({"layer": layer, "frame": frame, "margin": 0.12});
    if !field.is_empty() {
        series["nameField"] = json!(field);
    }
    sh.run("layout.series", series)?;
    let (name, li) = (sh.name(), sh.li);
    let mut rows: Vec<(usize, String)> = super::layout::series_pages(s, li).unwrap_or_default().into_iter().enumerate().collect();
    rows.sort_by_key(|a| in_order(&a.1));
    if rows.len() > most {
        s.warn(format!("{layer} has {} features; the atlas has pages for the first {most} by name", rows.len()));
        rows.truncate(most);
    }
    Ok(rows
        .into_iter()
        .map(|(r, title)| BookPage { row: Some(r), ..BookPage::of(name.clone(), title.chars().take(MAX_TITLE).collect::<String>()) })
        .collect())
}

/// A name to sort by: letters whatever their case, and numbers by what they are (2 before 10).
fn in_order(name: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut digits = false;
    for c in name.to_lowercase().chars() {
        let d = c.to_digit(10);
        match (d, out.last_mut()) {
            (Some(d), Some(last)) if digits => last.0 = last.0.saturating_mul(10).saturating_add(u64::from(d)),
            (Some(d), _) => out.push((u64::from(d), String::new())),
            (None, Some(last)) => last.1.push(c),
            (None, None) => out.push((u64::MAX, c.to_string())),
        }
        digits = d.is_some();
    }
    out
}

fn set_page(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let k = page_index(s, i, p)?;
    let title = ps(p, "title").map(|t| super::within("title", "a page's title", t.trim(), MAX_TITLE)).transpose()?;
    let page = s.project.books.get_mut(i).and_then(|b| b.pages.get_mut(k)).ok_or("no page")?;
    if let Some(t) = title {
        let (layout, old) = (page.layout.clone(), std::mem::replace(&mut page.title, t.clone()));
        // The page's own heading follows, where it still says what its name did.
        if page.row.is_none()
            && !t.is_empty()
            && let Some(l) = s.project.layouts.iter_mut().find(|l| l.name.eq_ignore_ascii_case(&layout))
        {
            for e in l.elements.iter_mut().filter(|e| e.name == "Title" || e.name == "Heading") {
                if let ElementKind::Text { text, .. } = &mut e.kind
                    && text.trim() == old
                {
                    text.clone_from(&t);
                }
            }
        }
    }
    let page = s.project.books.get_mut(i).and_then(|b| b.pages.get_mut(k)).ok_or("no page")?;
    if let Some(on) = b(p, "chapter") {
        page.chapter = on;
    }
    if let Some(on) = b(p, "plain") {
        page.plain = on;
    }
    let answer = json!({"book": i, "page": k, "title": page.title, "chapter": page.chapter, "plain": page.plain});
    refresh(s, i);
    Ok(answer)
}

/// The pages that go together with page `k`: both halves of one two wide.
fn together(book: &Book, k: usize) -> std::ops::Range<usize> {
    match book.pages.get(k).map(|p| p.part) {
        Some(Part::Left) => k..(k + 2).min(book.pages.len()),
        Some(Part::Right) => k.saturating_sub(1)..k + 1,
        _ => k..k + 1,
    }
}

fn move_page(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let k = page_index(s, i, p)?;
    let to = uint(p, "to").and_then(|v| usize::try_from(v).ok()).ok_or("to is required")?;
    let book = s.project.books.get_mut(i).ok_or("no map book")?;
    let moved: Vec<BookPage> = book.pages.drain(together(book, k)).collect();
    let at = insert(s, i, Some(to), moved)?;
    Ok(json!({"book": i, "page": at}))
}

/// Takes a layout out of the project when no page of a book or presentation shows it.
fn drop_layout(s: &mut Session, name: &str) {
    if name.is_empty() || s.project.books.iter().flat_map(|b| &b.pages).any(|p| p.layout.eq_ignore_ascii_case(name)) {
        return;
    }
    let shows = |x: &rustgis_map::presentation::Page| matches!(&x.show, Some(rustgis_map::presentation::Show::Layout { layout }) if layout.eq_ignore_ascii_case(name));
    if s.project.presentations.iter().flat_map(|x| &x.pages).any(shows) {
        return;
    }
    if let Some(at) = s.project.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(name)) {
        s.project.layouts.remove(at);
        s.active_layout = s.active_layout.and_then(|a| if a == at { None } else { Some(a - usize::from(a > at)) });
    }
}

fn remove_page(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let k = page_index(s, i, p)?;
    let book = s.project.books.get_mut(i).ok_or("no map book")?;
    let gone: Vec<BookPage> = book.pages.drain(together(book, k)).collect();
    book.settle();
    if !b(p, "keepLayout").unwrap_or(false) {
        for page in &gone {
            drop_layout(s, &page.layout);
        }
    }
    refresh(s, i);
    Ok(json!({"book": i, "pages": s.project.books.get(i).map(|b| b.pages.len())}))
}

fn duplicate_page(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let k = page_index(s, i, p)?;
    let book = s.project.books.get(i).ok_or("no map book")?;
    let range = together(book, k);
    let mut pages: Vec<BookPage> = book.pages.get(range.clone()).map(<[BookPage]>::to_vec).unwrap_or_default();
    let was = s.active_layout;
    if let Some(name) = pages.first().map(|p| p.layout.clone()).filter(|n| !n.is_empty()) {
        let v = s.run("layout.duplicate", &json!({"layout": name}))?;
        s.active_layout = was;
        for page in &mut pages {
            page.layout = v["name"].as_str().unwrap_or(&name).to_string();
        }
    }
    let at = insert(s, i, Some(range.end), pages)?;
    Ok(json!({"book": i, "page": at}))
}

fn set(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let name = ps(p, "name").map(|n| super::within("name", "a map book's name", n.trim(), 200)).transpose()?.filter(|n| !n.is_empty());
    let name =
        name.map(|n| super::numbered(&n, |x| s.project.books.iter().enumerate().any(|(k, b)| k != i && b.name.eq_ignore_ascii_case(x))));
    let accent = ps(p, "accent").map(|_| super::layout::color(p, "accent", INK)).transpose()?;
    let (numbers, heads) = (b(p, "numbers"), b(p, "heads"));
    let book = s.project.books.get_mut(i).ok_or("no map book")?;
    if let Some(n) = name {
        book.name = n;
    }
    book.numbers = numbers.unwrap_or(book.numbers);
    book.heads = heads.unwrap_or(book.heads);
    let old = book.accent;
    if let Some(c) = accent {
        book.accent = c;
        // The pages made in the old colour take the new one.
        let shown: Vec<String> = book.pages.iter().map(|p| p.layout.clone()).collect();
        let same = |x: &Rgba| x.0[..3] == old.0[..3];
        for e in s.project.layouts.iter_mut().filter(|l| shown.contains(&l.name)).flat_map(|l| &mut l.elements) {
            match &mut e.kind {
                ElementKind::Text { color, .. } if same(color) => *color = Rgba([c.0[0], c.0[1], c.0[2], color.0[3]]),
                ElementKind::Rectangle { fill, .. } if same(fill) => *fill = Rgba([c.0[0], c.0[1], c.0[2], fill.0[3]]),
                _ => {}
            }
        }
    }
    let book = s.project.books.get(i).ok_or("no map book")?;
    Ok(json!({"book": i, "name": book.name, "numbers": book.numbers, "heads": book.heads}))
}

/// Writes the contents pages of book `i` anew.
fn refresh(s: &mut Session, i: usize) {
    let Some(book) = s.project.books.get(i).cloned() else { return };
    for l in &mut s.project.layouts {
        if book.pages.iter().any(|p| p.layout == l.name) {
            fill_contents(l, &book);
        }
    }
}

/// The names and page numbers of a contents page, small enough to fit it.
fn fill_contents(l: &mut Layout, book: &Book) {
    let columns: Vec<(u32, u32)> = CONTENTS
        .iter()
        .filter_map(|(a, b)| {
            let id = |n: &str| l.elements.iter().find(|e| e.name == n && matches!(e.kind, ElementKind::Text { .. })).map(|e| e.id);
            Some((id(a)?, id(b)?))
        })
        .collect();
    if columns.is_empty() {
        return;
    }
    let listed: Vec<(usize, &BookPage)> = book.pages.iter().enumerate().filter(|(_, p)| !p.title.is_empty()).collect();
    let each = listed.len().div_ceil(columns.len()).max(1);
    for (c, (names, numbers)) in columns.into_iter().enumerate() {
        let part: Vec<&(usize, &BookPage)> = listed.iter().skip(c * each).take(each).collect();
        let Some((w, h)) = l.element(names).map(|e| (e.w * PT_PER_MM, e.h * PT_PER_MM)) else { continue };
        let set = |l: &mut Layout, id: u32, lines: Vec<String>, size: f64| {
            if let Some(ElementKind::Text { text, size: s, .. }) = l.element_mut(id).map(|e| &mut e.kind) {
                (*text, *s) = (lines.join("\n"), size);
            }
        };
        let most = (h / (each as f64 * super::layout::pop::LINE)).min(15.0 * (l.width * l.height / (210.0 * 297.0)).sqrt()).max(4.0);
        let fit = |t: &str| {
            let mut t = t.lines().next().unwrap_or("").to_string();
            if f64::from(rustgis_render::text_width(&t, most as f32, false)) > w {
                while !t.is_empty() && f64::from(rustgis_render::text_width(&format!("{t}…"), most as f32, false)) > w {
                    t.pop();
                }
                t.push('…');
            }
            t
        };
        let line = |p: &BookPage| if p.chapter { fit(&p.title.to_uppercase()) } else { fit(&p.title) };
        set(l, names, part.iter().map(|(_, p)| line(p)).collect(), most);
        set(l, numbers, part.iter().map(|(k, _)| (k + 1).to_string()).collect(), most);
    }
}

/// Runs `f` on page `k` laid out with its number and head, and how far its left edge is in its
/// layout (mm): half of it, for the right half of one two pages wide.
fn on_page<T>(
    s: &mut Session,
    i: usize,
    k: usize,
    f: impl FnOnce(&mut Session, &Layout, &PageInfo, f64) -> Result<T, String>,
) -> Result<T, String> {
    let book = s.project.books.get(i).ok_or("no map book")?.clone();
    let page = book.pages.get(k).ok_or_else(|| format!("no page {k}"))?.clone();
    let mut layout = match s.project.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&page.layout)) {
        None => Layout::new("", book.width, book.height),
        Some(li) => {
            let saved = s.project.layouts.get(li).ok_or("no layout")?.clone();
            match page.row {
                None => saved,
                Some(row) => {
                    // As its series shows it on that page, the layout then put back.
                    let turned = super::layout::turn_series(s, li, row);
                    let shown = s.project.layouts.get(li).cloned();
                    if let Some(l) = s.project.layouts.get_mut(li) {
                        *l = saved;
                    }
                    turned?;
                    shown.ok_or("no layout")?
                }
            }
        }
    };
    fill_contents(&mut layout, &book);
    // A layout of another size is shown whole, on a page of the book's shape.
    let half = if page.part == Part::Whole { 1.0 } else { 2.0 };
    let left = if page.part == Part::Right { layout.width / 2.0 } else { 0.0 };
    let (w, h) = (layout.width / half, layout.height);
    if !page.plain {
        let u = (w * h / (210.0 * 297.0)).sqrt();
        let on_left = Book::on_left(k);
        let align = if on_left { TextAlign::Left } else { TextAlign::Right };
        let across = (left + 16.0 * u, w - 32.0 * u);
        if book.numbers {
            let set = Set::of(13.0 * u, book.accent).bold().align(align).valign(TextVAlign::Middle);
            layout.add("Page Number", (across.0, h - 12.0 * u, across.1, 6.0 * u), words(&(k + 1).to_string(), set));
        }
        if book.heads {
            let chapter = book.chapter_at(k).unwrap_or(&page.title);
            let head = if on_left { book.name.as_str() } else { chapter };
            if !head.is_empty() {
                let set = Set::of(10.5 * u, DIM).align(align).valign(TextVAlign::Middle);
                layout.add("Running Head", (across.0, 6.0 * u, across.1, 6.0 * u), words(head, set));
            }
        }
    }
    let info = PageInfo {
        page: k + 1,
        pages: book.pages.len(),
        page_name: page
            .row
            .and_then(|r| {
                let li = s.project.layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&page.layout))?;
                super::layout::series_info(s, li, r).map(|x| x.1)
            })
            .unwrap_or(page.title),
    };
    f(s, &layout, &info, left)
}

/// Page `k` of book `i` as a picture at `dpi`, and whether something it shows is still on its
/// way (tiles, shadows).
pub fn draw_page(s: &mut Session, i: usize, k: usize, dpi: f64) -> Result<(Pixmap, bool), String> {
    on_page(s, i, k, |s, layout, info, left| {
        let (pm, waits) = rustgis_render::layout::render_pending(layout, &mut s.project.maps, dpi, info)?;
        let waits = waits.frames || waits.legends;
        let two = s.project.books.get(i).and_then(|b| b.pages.get(k)).is_some_and(|p| p.part != Part::Whole);
        if !two {
            return Ok((pm, waits));
        }
        let w = pm.width() / 2;
        let x = if left > 0.0 { pm.width() - w } else { 0 };
        let half = tiny_skia::IntRect::from_xywh(x.try_into().unwrap_or(0), 0, w.max(1), pm.height()).and_then(|r| pm.clone_rect(r));
        half.map(|half| (half, waits)).ok_or_else(|| "the page is too large to draw".into())
    })
}

/// Page `k` as vectors, and where its left edge is in them (mm).
fn vector_page(s: &mut Session, i: usize, k: usize, dpi: f64) -> Result<(pdf::Page, f64), String> {
    on_page(s, i, k, |s, layout, info, left| {
        let (drawing, _) = rustgis_render::layout::render_drawing(layout, &mut s.project.maps, dpi, info)?;
        if drawing.overflowed() {
            let img = rustgis_render::layout::render(layout, &mut s.project.maps, dpi, info)?;
            return Ok((pdf::Page::new(&img, layout.width, layout.height), left));
        }
        Ok((pdf::Page::drawing(drawing, layout.width, layout.height), left))
    })
}

/// The book as a PDF to print, and how many sides of paper it has.
fn printed(s: &mut Session, i: usize, p: &Value, dpi: f64, out: super::exports::Output<'_>) -> Result<(Vec<u8>, usize), String> {
    let book = s.project.books.get(i).ok_or("no map book")?.clone();
    let n = book.pages.len();
    if n == 0 {
        return Err("the map book has no pages".into());
    }
    let sides: Vec<Vec<(Option<usize>, f64)>> = match ps(p, "arrange").unwrap_or("pages") {
        "pages" => (0..n).map(|k| vec![(Some(k), 0.0)]).collect(),
        "spreads" => (0..book.openings())
            .map(|o| {
                let (a, b) = book.opening(o);
                match (a, b) {
                    // A cover alone is a sheet of its own size.
                    (None, one) | (one, None) => vec![(one, 0.0)],
                    _ => vec![(a, 0.0), (b, book.width)],
                }
            })
            .collect(),
        "booklet" => {
            let section = uint(p, "section").and_then(|v| usize::try_from(v).ok()).unwrap_or(0);
            if !section.is_multiple_of(4) {
                return Err("section is a multiple of 4: a folded sheet has four pages".into());
            }
            booklet(n, section).into_iter().map(|[a, b]| vec![(a, 0.0), (b, book.width)]).collect()
        }
        _ => return Err("arrange is \"pages\", \"spreads\" or \"booklet\"".into()),
    };
    let mut pages = Vec::with_capacity(n);
    let mut lefts = Vec::with_capacity(n);
    let mut held = 0;
    rustgis_data::progress::begin(n);
    for k in 0..n {
        let (page, left) = vector_page(s, i, k, dpi)?;
        held += page.len();
        if held > BUDGET {
            return Err(format!("the export passed {} MB at page {}; export at a lower dpi", BUDGET >> 20, k + 1));
        }
        out.check(held)?;
        pages.push(page);
        lefts.push(left);
        rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
    }
    let sheets: Vec<pdf::Sheet> = sides
        .iter()
        .map(|side| pdf::Sheet {
            width_mm: book.width * side.len() as f64,
            height_mm: book.height,
            parts: side
                .iter()
                .filter_map(|(k, x)| {
                    let k = (*k)?;
                    let left = lefts.get(k).copied().unwrap_or_default();
                    Some(pdf::Placed { page: k, at: [x - left, 0.0], clip: [*x, 0.0, book.width, book.height] })
                })
                .collect(),
        })
        .collect();
    let jpeg = if b(p, "lossless") == Some(true) { None } else { Some(90) };
    let bytes = out.held_to(|limit| pdf::write_sheets_within(&pages, &sheets, &book.name, jpeg, limit))?;
    Ok((bytes, sheets.len()))
}

/// The book as one web page to turn like a real one.
fn flipbook(s: &mut Session, i: usize, dpi: f64, out: super::exports::Output<'_>) -> Result<(Vec<u8>, usize), String> {
    use base64::Engine;
    let book = s.project.books.get(i).ok_or("no map book")?.clone();
    let n = book.pages.len();
    if n == 0 {
        return Err("the map book has no pages".into());
    }
    let mut pages = String::new();
    rustgis_data::progress::begin(n);
    for k in 0..n {
        let blank = book.pages.get(k).is_some_and(|p| p.layout.is_empty());
        if blank && !book.numbers {
            pages.push_str("\"\",");
        } else {
            let img = on_page(s, i, k, |s, layout, info, left| {
                let half = book.pages.get(k).is_some_and(|p| p.part != Part::Whole);
                let w = if half { layout.width / 2.0 } else { layout.width };
                rustgis_render::layout::render_region(layout, &mut s.project.maps, dpi, info, [left, 0.0, w, layout.height])
            })?;
            let jpeg = rustgis_render::jpeg(&img, 86)?;
            pages.push_str(&format!("\"data:image/jpeg;base64,{}\",", base64::engine::general_purpose::STANDARD.encode(jpeg)));
        }
        out.check(pages.len())?;
        if pages.len() > BUDGET {
            return Err(format!("the export passed {} MB at page {}; export at a lower dpi", BUDGET >> 20, k + 1));
        }
        rustgis_data::progress::step(1).map_err(|e| e.to_string())?;
    }
    let title = book.name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let html = include_str!("book.html")
        .replace("%TITLE%", &title)
        .replace("%RATIO%", &format!("{:.5}", book.width / book.height))
        .replace("%PAGES%", &pages);
    Ok((html.into_bytes(), n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new(crate::Project::default())
    }

    fn titles(s: &Session) -> Vec<&str> {
        s.project.books[0].pages.iter().map(|p| p.title.as_str()).collect()
    }

    #[test]
    fn pages_are_added_moved_and_listed() {
        let mut s = session();
        assert!(s.run("book.addPage", &json!({"kind": "map"})).is_err());
        s.run("book.new", &json!({"name": "Rivers", "page": "a5"})).unwrap();
        for (kind, title) in [("cover", ""), ("contents", ""), ("map", "North"), ("mapText", "South"), ("back", "")] {
            s.run("book.addPage", &json!({"kind": kind, "title": title})).unwrap();
        }
        // New pages go before the back cover.
        let v = s.run("book.addPage", &json!({"kind": "text", "title": "Sources"})).unwrap();
        assert_eq!((v["page"].as_u64(), titles(&s)), (Some(4), vec!["", "", "North", "South", "Sources", ""]));
        let listed = |s: &Session, name: &str| {
            let l = s.project.layouts.iter().find(|l| l.name == "Contents").unwrap();
            match &l.elements.iter().find(|e| e.name == name).unwrap().kind {
                ElementKind::Text { text, .. } => text.clone(),
                _ => panic!(),
            }
        };
        assert_eq!((listed(&s, "Contents: Names"), listed(&s, "Contents: Pages")), ("North\nSouth\nSources".into(), "3\n4\n5".into()));
        s.run("book.movePage", &json!({"page": 4, "to": 2})).unwrap();
        assert_eq!(listed(&s, "Contents: Names"), "Sources\nNorth\nSouth");
        // Its heading follows its name.
        s.run("book.setPage", &json!({"page": 3, "title": "The North"})).unwrap();
        let north = &s.project.layouts.iter().find(|l| l.name == "North").unwrap().elements;
        assert!(north.iter().any(|e| matches!(&e.kind, ElementKind::Text { text, .. } if text == "The North")));
        // A page's layout goes with it, renamed or not.
        s.run("layout.rename", &json!({"layout": "North", "newName": "Top"})).unwrap();
        assert_eq!(s.project.books[0].pages[3].layout, "Top");
        s.run("book.removePage", &json!({"page": 3})).unwrap();
        assert!(s.project.layouts.iter().all(|l| l.name != "Top"));
        let copy = s.run("book.duplicatePage", &json!({"page": 3})).unwrap();
        assert_eq!((copy["page"].as_u64(), titles(&s).len()), (Some(4), 6));
        assert!(draw_page(&mut s, 0, 1, 30.0).unwrap().0.width() > 100);
    }

    #[test]
    fn an_atlas_has_a_page_for_each_feature() {
        let mut s = session();
        let square = |n: &str, x: f64| {
            json!({"type": "Feature", "properties": {"NAME": n, "POP": 12}, "geometry":
            {"type": "Polygon", "coordinates": [[[x, 10], [x + 1.0, 10], [x + 1.0, 11], [x, 11], [x, 10]]]}})
        };
        let land =
            json!({"type": "FeatureCollection", "features": [square("Takeo", 103.0), square("Kampot", 104.0), square("Kep", 105.0)]});
        let dir = std::env::temp_dir().join(format!("khgis-book-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("provinces.geojson");
        std::fs::write(&path, land.to_string()).unwrap();
        s.run("layer.addData", &json!({"path": path.display().to_string()})).unwrap();
        assert!(s.run("book.make", &json!({"title": "Atlas", "layer": "nothing"})).is_err());
        assert!(s.project.books.is_empty() && s.project.layouts.is_empty());
        s.run("book.make", &json!({"title": "Atlas", "layer": "provinces", "nameField": "NAME", "page": "a5"})).unwrap();
        let t = titles(&s);
        assert!(t.len().is_multiple_of(4) && t.windows(3).any(|w| w == ["Kampot", "Kep", "Takeo"]), "{t:?}");
        let book = &s.project.books[0];
        let wide = book.pages.iter().position(|p| p.part == Part::Left).unwrap();
        assert!(Book::on_left(wide) && book.pages[wide + 1].part == Part::Right);
        // Drawn, the series' layout stays on its own page.
        let row = book.pages.iter().position(|p| p.title == "Takeo").unwrap();
        let before = s.project.layouts.clone();
        draw_page(&mut s, 0, row, 30.0).unwrap();
        assert!(before == s.project.layouts);
        for (arrange, sheets) in [("pages", t_len(&s)), ("spreads", t_len(&s) / 2 + 1), ("booklet", t_len(&s) / 2)] {
            let out = dir.join(format!("{arrange}.pdf"));
            let v = s.run("book.export", &json!({"path": out.display().to_string(), "arrange": arrange, "dpi": 48})).unwrap();
            assert_eq!(v["sheets"].as_u64(), Some(sheets as u64), "{arrange}");
        }
        let out = dir.join("book.html");
        s.run("book.export", &json!({"path": out.display().to_string(), "dpi": 48})).unwrap();
        let html = std::fs::read_to_string(&out).unwrap();
        assert!(html.contains("data:image/jpeg;base64,"));
        // The project keeps it, and says so to older apps.
        let text = serde_json::to_value(&s.project).unwrap();
        assert!(text["requires"].as_array().unwrap().contains(&json!("map-books")), "{}", text["requires"]);
        s.run("book.remove", &json!({})).unwrap();
        assert!(s.project.layouts.is_empty() && s.project.books.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn numbers_in_names_are_in_order() {
        let mut names = ["Zone 10", "zone 2", "Alpha", "Zone 1b", "Zone 1"];
        names.sort_by_key(|n| in_order(n));
        assert_eq!(names, ["Alpha", "Zone 1", "Zone 1b", "zone 2", "Zone 10"]);
    }

    fn t_len(s: &Session) -> usize {
        s.project.books[0].pages.len()
    }
}
