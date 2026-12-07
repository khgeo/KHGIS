//! KHGIS: the Geology Poster's sheet, laid out as Sarath's Geo Relief Poster plugin lays it out
//! after the classic relief-shaded geologic sheets: a landscape page, the map across the whole
//! sheet with the country left of a column of panels (the title block with its scale bar, the
//! explanation, the 1977-style legend table of ages by rock family, and the geologic time
//! scale), the sea's and neighbouring countries' names on the sheet, a north arrow and the
//! sheet's border (a line, degree ticks or a graduated band). Every piece is an ordinary layout
//! element, so each can be moved and edited afterwards.

use serde_json::{Value, json};

use rustgis_geom::Coord;

use super::topo::{self, AGES, SheetPreset, TIME_SCALE};
use crate::Session;

/// A geologic unit as the legend lists it.
#[derive(Clone, Debug)]
pub(crate) struct Unit {
    pub(crate) value: String,
    pub(crate) colour: String,
    pub(crate) km: String,
    /// 0 sedimentary and surficial, 1 volcanic, 2 plutonic, 3 metamorphic, 4 water, 5 other.
    pub(crate) group: u8,
    /// Its age's key (as [`AGES`]), if its name gives one.
    pub(crate) age: Option<&'static str>,
    pub(crate) rock: Option<&'static str>,
}

impl Unit {
    pub(crate) fn of(value: &str, colour: &str) -> Unit {
        let (group, rank, _) = topo::geology_class(value);
        Unit {
            value: value.to_string(),
            colour: colour.to_string(),
            km: topo::unit_khmer(value),
            group,
            age: AGES.get(rank).map(|a| a.0),
            rock: topo::rock_of(value),
        }
    }
}

/// What the sheet says: its titles, who compiled and produced it, its sources and the relief's
/// settings, and its page.
pub(crate) struct Sheet {
    pub(crate) title_km: String,
    pub(crate) title_en: String,
    pub(crate) author: Option<String>,
    pub(crate) org: Vec<(String, String)>,
    pub(crate) credits: String,
    pub(crate) page: &'static str,
    pub(crate) z: f64,
    pub(crate) relief: bool,
    pub(crate) labels: bool,
}

pub(crate) const DEFAULT_ORG: &[(&str, &str)] = &[
    ("សាកលវិទ្យាល័យភូមិន្ទភ្នំពេញ", "Royal University of Phnom Penh"),
    ("ដេប៉ាតឺម៉ង់ភូមិវិទ្យា និង រៀបចំដែនដី", "Department of Geography and Land Management"),
    ("ក្រុមស្រាវជ្រាវ និងអភិវឌ្ឍន៍ព័ត៌មានភូមិសាស្ត្រ", "Geoinformatics and Research Lab"),
];

/// The sheet's pages, landscape, in mm.
pub(crate) fn page_size(code: &str) -> Option<(f64, f64)> {
    Some(match code {
        "a0" => (1189.0, 841.0),
        "a1" => (841.0, 594.0),
        "a2" => (594.0, 420.0),
        "a3" => (420.0, 297.0),
        _ => return None,
    })
}

/// The sea and the neighbours named on the sheet: Khmer, English, longitude, latitude, sea.
const PAGE_LABELS: &[(&str, &str, f64, f64, bool)] = &[
    // Under the sea panel, as the plugin's sheets set it.
    ("ឈូងសមុទ្រថៃ", "GULF OF THAILAND", 103.4, 9.93, true),
    ("ប្រទេសថៃ", "THAILAND", 102.55, 14.45, false),
    ("ប្រទេសឡាវ", "LAOS", 106.0, 14.9, false),
    ("ប្រទេសវៀតណាម", "VIETNAM", 107.25, 11.35, false),
];

fn era_of(age: &str) -> &'static str {
    match age {
        "holocene" | "quaternary" | "pleistocene" => "Quaternary",
        "neogene" | "tertiary" | "paleogene" => "Cenozoic",
        "cretaceous" | "jurassic" | "mesozoic" | "triassic" => "Mesozoic",
        "permian" | "carboniferous" | "devonian" | "lower_paleozoic" | "paleozoic" => "Paleozoic",
        _ => "Proterozoic",
    }
}

fn era_km(era: &str) -> &'static str {
    match era {
        "Quaternary" => "ចតុត្ថភាគ",
        "Cenozoic" => "សេណូហ្សូអ៊ិក",
        "Mesozoic" => "មេសូហ្សូអ៊ិក",
        "Paleozoic" => "ប៉ាឡេអូហ្សូអ៊ិក",
        _ => "ប្រូតេរ៉ូហ្សូអ៊ិក",
    }
}

fn rock_names(rock: &str) -> (&'static str, &'static str) {
    match rock {
        "basalt" => ("សិលាបាសាល់ / សិលាភ្នំភ្លើងបាស", "Basalt / mafic volcanics"),
        "volcanic" => ("សិលាភ្នំភ្លើងកណ្ដាល–អាស៊ីត", "Intermediate–felsic volcanics"),
        "granite" => ("សិលាក្រានីតជ្រាប", "Granitic intrusions"),
        "mafic_intrusive" => ("ថ្មហ្គាបូ / ឌីយ៉ូរីតជ្រាប", "Gabbro / diorite intrusions"),
        "ultramafic" => ("ថ្មអ៊ុលត្រាបាស", "Ultramafic rocks"),
        _ => ("សិលាប្រែកំណើត", "Metamorphic rocks"),
    }
}

pub(crate) fn khmer_digits(text: &str) -> String {
    text.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect()
}

// ------------------------------------------------------------------ measuring
/// A character's width in ems, near enough to wrap and stack text boxes: a Khmer sign written
/// over, under or beside its consonant takes none.
fn em(c: char) -> f64 {
    match c {
        '\u{17B4}' | '\u{17B5}' | '\u{17B7}'..='\u{17BD}' | '\u{17C6}' | '\u{17C9}'..='\u{17D1}' | '\u{17D3}' | '\u{17DD}' => 0.0,
        '\u{1780}'..='\u{17FF}' => 0.64,
        ' ' => 0.28,
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '|' | '(' | ')' | 'I' | 'f' | 't' | 'r' => 0.3,
        'm' | 'w' | 'M' | 'W' => 0.82,
        'A'..='Z' => 0.66,
        _ => 0.53,
    }
}

/// A text's width in mm at `pt` points, `spacing` points between letters.
pub(crate) fn width_mm(text: &str, pt: f64, spacing: f64) -> f64 {
    let mut ems = 0.0;
    let mut after_coeng = false;
    let mut n = 0usize;
    for c in text.chars() {
        n += 1;
        if after_coeng {
            // A consonant written under the one before.
            after_coeng = false;
            continue;
        }
        if c == '\u{17D2}' {
            after_coeng = true;
            continue;
        }
        ems += em(c);
    }
    ems * pt * 0.3528 + spacing * 0.3528 * n.saturating_sub(1) as f64
}

fn is_khmer(text: &str) -> bool {
    text.chars().any(|c| ('\u{1780}'..='\u{17FF}').contains(&c))
}

/// How many lines a text takes in `w` mm, words wrapped as the layout wraps them.
pub(crate) fn line_count(text: &str, pt: f64, w: f64, spacing: f64) -> usize {
    let mut n = 0;
    for para in text.split('\n') {
        let mut lines = 1usize;
        let mut cur = 0.0;
        let space = width_mm(" ", pt, spacing);
        for word in para.split(' ').filter(|t| !t.is_empty()) {
            let ww = width_mm(word, pt, spacing);
            if cur > 0.0 && cur + space + ww > w {
                lines += 1;
                cur = 0.0;
            }
            if ww > w {
                // A word wider than the box (a Khmer phrase) runs on over lines.
                let more = (ww / w.max(1.0)).ceil() as usize;
                lines += more.saturating_sub(1);
                cur = ww - (more.saturating_sub(1) as f64) * w;
            } else {
                cur += if cur > 0.0 { space + ww } else { ww };
            }
        }
        n += lines;
    }
    n.max(1)
}

/// A text block's height in mm.
pub(crate) fn height_mm(text: &str, pt: f64, w: f64, spacing: f64) -> f64 {
    let line = pt * 0.3528 * if is_khmer(text) { 1.8 } else { 1.32 };
    line_count(text, pt, w, spacing) as f64 * line
}

// ------------------------------------------------------------------- drawing
/// The Khmer and Latin serifs the plugin's headings are set in, the first installed taken.
/// (Muol first, as Cambodian map titles are set.)
const KHMER_SERIFS: &[&str] = &[
    "Khmer OS Muol Light",
    "Khmer OS Muol",
    "Moul",
    "Khmer Moul",
    "Khmer OS Muol Pali",
    "Noto Serif Khmer",
    "Khmer MN",
    "Khmer Sangam MN",
    "Khmer OS Battambang",
];

/// The Khmer title font: Muol (Khmer OS Muol Light, Khmer OS Muol or Moul) where installed, else
/// the first Khmer serif there is.
pub(crate) fn khmer_title_font() -> Option<&'static str> {
    installed(KHMER_SERIFS)
}

/// How much wider than the bundled Khmer sans a title set in `font` runs (Muol is broad).
fn title_width_factor(font: Option<&str>) -> f64 {
    if font.is_some_and(|f| f.contains("Muol") || f.contains("Moul")) { 1.35 } else { 1.0 }
}
const LATIN_SERIFS: &[&str] = &["Georgia", "Times New Roman", "Times", "Noto Serif", "DejaVu Serif"];

/// The first of `names` installed here.
fn installed(names: &[&'static str]) -> Option<&'static str> {
    names.iter().copied().find(|n| rustgis_render::families::find_ready(n).is_some())
}
struct Page<'a> {
    s: &'a mut Session,
    layout: String,
    /// The sheet's scale against the A1 sheet the plugin's sizes are given for.
    k: f64,
    st: SheetPreset,
    /// The relief chips made so far, by colour (base64 PNGs).
    chips: std::collections::HashMap<String, String>,
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn code(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        }
    }
}

/// A text's look: size in points, colour, bold, italic, serif and letter spacing in points.
#[derive(Clone, Copy)]
struct Font<'c> {
    pt: f64,
    color: &'c str,
    bold: bool,
    italic: bool,
    serif: bool,
    spacing: f64,
}

impl<'a> Page<'a> {
    fn add(&mut self, mut q: Value) -> Result<Value, String> {
        q["layout"] = json!(self.layout);
        self.s.run("layout.addElement", &q)
    }

    /// A text block at (x, y), `w` wide; its height (0 for none), drawn when `draw`.
    fn text(&mut self, draw: bool, text: &str, x: f64, y: f64, w: f64, f: Font<'_>, align: Align) -> Result<f64, String> {
        if text.trim().is_empty() {
            return Ok(0.0);
        }
        let h = height_mm(text, f.pt, w, f.spacing);
        if draw {
            let mut q = json!({"kind": "text", "text": text, "x": x, "y": y, "w": w, "h": h + 0.8 * self.k, "size": f.pt,
                "color": f.color, "bold": f.bold, "italic": f.italic, "align": align.code(), "wrap": true, "valign": "top"});
            if f.spacing > 0.0 {
                q["letterSpacing"] = json!(f.spacing);
            }
            // Headings as the plugin sets them: a heavy Khmer serif where one is installed, the
            // English in a serif (Georgia, Times or Noto Serif where installed).
            match (f.serif, is_khmer(text)) {
                (true, true) => {
                    if let Some(name) = installed(KHMER_SERIFS) {
                        q["font"] = json!(name);
                        q["fallback"] = json!("sans");
                    }
                }
                (true, false) => match installed(LATIN_SERIFS) {
                    Some(name) => {
                        q["font"] = json!(name);
                        q["fallback"] = json!("serif");
                    }
                    None => q["font"] = json!("serif"),
                },
                _ => {}
            }
            self.add(q)?;
        }
        Ok(h)
    }

    /// A rectangle, `width` its outline in mm (0: none).
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: &str, outline: &str, width: f64) -> Result<(), String> {
        self.add(json!({"kind": "rectangle", "x": x, "y": y, "w": w.max(0.05), "h": h.max(0.05), "fill": fill, "color": outline, "width": width / 0.3528}))?;
        Ok(())
    }

    /// A rule, as a thin filled rectangle.
    fn line(&mut self, x: f64, y: f64, w: f64, h: f64, color: &str) -> Result<(), String> {
        self.rect(x, y, w, h, &format!("{color}FF"), "#00000000", 0.0)
    }

    /// A panel as the plugin's: the sheet's white on a soft shadow falling to the bottom right
    /// (layers of it, each a little further and fainter), a hairline round it.
    fn panel(&mut self, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
        let k = self.k;
        for (d, a) in [(2.4, "08"), (1.6, "0C"), (0.9, "12"), (0.4, "16")] {
            self.rect(x + d * k, y + d * 1.15 * k, w, h, &format!("#2B2622{a}"), "#00000000", 0.0)?;
        }
        let fill = format!("{}FF", self.st.panel);
        self.rect(x, y, w, h, &fill, "#DAD5CB", 0.12 * k)
    }

    /// A unit's chip as the plugin's: its colour shaded as a little block of relief, with a
    /// bevelled edge and a soft shadow.
    fn chip(&mut self, colour: &str, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
        let hex = colour.get(..7).unwrap_or(colour).to_string();
        let k = self.k;
        self.rect(x + 0.35 * k, y + 0.45 * k, w, h, "#2B262240", "#00000000", 0.0)?;
        let image = match self.chips.get(&hex) {
            Some(b) => b.clone(),
            None => {
                use base64::Engine as _;
                let png = topo::chip_png(&hex, 96, 60)?;
                let b = base64::engine::general_purpose::STANDARD.encode(png);
                self.chips.insert(hex.clone(), b.clone());
                b
            }
        };
        self.add(json!({"kind": "picture", "image": image, "x": x, "y": y, "w": w, "h": h}))?;
        Ok(())
    }

    fn font(&self, pt: f64) -> Font<'static> {
        Font { pt, color: "#2B2622", bold: false, italic: false, serif: false, spacing: 0.0 }
    }

    /// A Khmer heading with its English under it, spaced capitals; its height.
    fn heading(&mut self, draw: bool, km: &str, en: &str, x: f64, y: f64, w: f64, pt: f64, align: Align) -> Result<f64, String> {
        let ink = self.st.title_ink;
        let h = self.text(draw, km, x, y, w, Font { pt, color: ink, bold: true, serif: true, ..self.font(pt) }, align)?;
        let e = pt * 0.72;
        Ok(h + self.text(
            draw,
            en,
            x,
            y + h,
            w,
            Font { pt: e, color: ink, bold: true, serif: true, spacing: 0.8 * self.k, ..self.font(e) },
            align,
        )?)
    }
}

/// Builds the sheet in a new layout, the country (`extent`, lon/lat) fitted left of the panels;
/// answers the layout's name.
pub(crate) fn build(s: &mut Session, extent: rustgis_geom::Extent, units: &[Unit], st: SheetPreset, sh: &Sheet) -> Result<String, String> {
    let (w, h) = page_size(sh.page).ok_or("page is a0, a1, a2 or a3")?;
    let k = w / 841.0;
    let framed = matches!(st.neatline, "zebra" | "ticks" | "crosses");
    let ox = if framed { 17.0 } else { 10.0 } * k;
    let m = ox + 5.0 * k;
    let rw = 0.38 * w;
    let rx = w - m - rw;
    let region = (ox + 6.0 * k, ox + 6.0 * k, rx - 10.0 * k, h - ox - 6.0 * k);
    // The frame's scale fits the country to the region; its centre is the country's, moved by
    // how far the region's centre is from the frame's.
    let (frame_ll, scale, labels) = {
        let map = s.map();
        let (centre, scale) = rustgis_map::layout::fit_scale(map, &extent, region.2 - region.0, region.3 - region.1)
            .ok_or("the geology has no extent to fit")?;
        let centre_map = map.to_map(centre).ok_or("the geology's centre isn't on the map's projection")?;
        let per_mm = scale * 0.001 / map.ground_per_unit(centre_map).max(1e-9);
        let (rcx, rcy) = ((region.0 + region.2) / 2.0, (region.1 + region.3) / 2.0);
        let (fcx, fcy) = (w / 2.0, h / 2.0);
        let frame_map = Coord::new(centre_map.x + (fcx - rcx) * per_mm, centre_map.y - (fcy - rcy) * per_mm);
        let frame_ll = map.to_lonlat(frame_map).ok_or("the frame's centre isn't on the map")?;
        // Where the sea's and the neighbours' names fall on the paper.
        let labels: Vec<(&str, &str, f64, f64, bool)> = PAGE_LABELS
            .iter()
            .filter_map(|(km, en, lon, lat, sea)| {
                let p = map.to_map(Coord::new(*lon, *lat))?;
                Some((*km, *en, fcx + (p.x - frame_map.x) / per_mm, fcy - (p.y - frame_map.y) / per_mm, *sea))
            })
            .collect();
        (frame_ll, scale, labels)
    };
    let name = format!("{} – Geology Poster", sh.title_en);
    s.run("layout.new", &json!({"name": name, "page": sh.page, "orientation": "landscape", "template": "blank"}))?;
    let layout = s.project.layouts.last().map(|l| l.name.clone()).ok_or("the layout wasn't made")?;
    s.run("layout.page", &json!({"layout": layout, "color": st.paper}))?;
    let mut pg = Page { s, layout: layout.clone(), k, st, chips: Default::default() };
    if st.aged > 0.0 {
        use base64::Engine as _;
        let png = topo::paper_png(st.paper, 840, ((840.0 * h / w).round() as u32).clamp(1, 1200))?;
        let image = base64::engine::general_purpose::STANDARD.encode(png);
        pg.add(json!({"kind": "picture", "image": image, "x": 0, "y": 0, "w": w, "h": h}))?;
    }
    // The map floating over the sheet: a soft shadow under it to the south-east, in layers that
    // fade out from its edge.
    if st.float {
        let (x, y, fw, fh) = (ox, ox, w - 2.0 * ox, h - 2.0 * ox);
        for i in (1..=12).rev() {
            let d = f64::from(i) * 0.45 * k;
            pg.rect(x + d, y + d, fw, fh, &format!("#000000{:02X}", 4 + (12 - i)), "#00000000", 0.0)?;
        }
    }
    // The map across the sheet.
    let frame = pg.s.run("layout.addFrame", &json!({"layout": layout, "x": ox, "y": ox, "w": w - 2.0 * ox, "h": h - 2.0 * ox}))?;
    let frame_id = frame.get("element").cloned().unwrap_or(Value::Null);
    // The plugin's frames: no border round the map on the white sheet, a fine inner line on the
    // sheets with degree ticks.
    let border = if framed { json!({"color": st.frame, "width": 0.6}) } else { json!({"color": st.frame, "width": 0}) };
    let mut q = json!({"layout": layout, "element": frame_id, "scale": scale, "center": [frame_ll.x, frame_ll.y], "border": border});
    let label_pt = (6.5 * k).max(4.0);
    match st.neatline {
        "ticks" => q["grid"] = json!({"style": "ticks", "color": st.frame, "labelSize": label_pt}),
        "zebra" => q["grid"] = json!({"style": "linesAndTicks", "color": st.grat, "labelSize": label_pt}),
        // Crosses where the degrees meet, ticks and their labels round the frame.
        "crosses" => q["grid"] = json!({"style": "crosses", "color": st.grat, "width": 0.35, "labelSize": label_pt}),
        _ => {}
    }
    pg.s.run("layout.update", &q)?;
    // The border: a line, and for the graduated band a hairline inside it.
    pg.rect(6.0 * k, 6.0 * k, w - 12.0 * k, h - 12.0 * k, "#00000000", st.frame, 0.35 * k)?;
    if st.neatline == "zebra" {
        pg.rect(7.4 * k, 7.4 * k, w - 14.8 * k, h - 14.8 * k, "#00000000", st.frame, 0.15 * k)?;
    }
    // The sea's and the neighbours' names, Khmer over English, where they fall left of the panels.
    if sh.labels {
        for (km, en, px, py, sea) in labels {
            let ink = if sea { st.sea_ink } else { st.land_ink };
            let (ksz, esz) = if sea { (9.5 * k, 10.0 * k) } else { (8.0 * k, 8.0 * k) };
            let spacing = esz * 0.55;
            // Room to spare: the names are set in the serif, wider than the measure's sans, and a
            // name broken over two lines (THAILAN / D) reads wrong.
            let bw = width_mm(en, esz, spacing).max(width_mm(km, ksz, 0.0)) * 1.15 + 4.0 * k;
            let kh = height_mm(km, ksz, bw * 2.0, 0.0);
            let eh = height_mm(en, esz, bw * 4.0, spacing);
            let x0 = px - bw / 2.0;
            let y0 = (py - (kh + eh) / 2.0).max(region.1).min(region.3 - kh - eh);
            if x0 + bw > rx - 2.0 * k || x0 < ox + 2.0 * k {
                continue;
            }
            pg.text(true, km, x0, y0, bw, Font { pt: ksz, color: ink, ..pg.font(ksz) }, Align::Center)?;
            pg.text(
                true,
                en,
                x0,
                y0 + kh,
                bw,
                Font { pt: esz, color: ink, italic: sea, serif: true, spacing, ..pg.font(esz) },
                Align::Center,
            )?;
        }
    }
    // (No north arrow: the plugin's sheets have none; north is up and the graticule says so.)
    // The column: the title block, the explanation, the legend and the time scale.
    let y = title_block(&mut pg, rx, m, rw, sh, &frame_id)?;
    let y = explanation(&mut pg, rx, y + 5.0 * k, rw, sh)?;
    let ts_w = 0.62 * rw;
    let ts_h = timescale(&mut pg, false, units, rx, 0.0, ts_w)?;
    let bottom = h - m;
    let limit = bottom - if ts_h > 0.0 { ts_h + 5.0 * k } else { 0.0 };
    let used = if st.legend == "column" {
        legend_column(&mut pg, rx, y + 4.0 * k, rw, limit - y - 4.0 * k, units)?
    } else {
        legend_table(&mut pg, rx, y + 4.0 * k, rw, limit - y - 4.0 * k, units)?
    };
    if ts_h > 0.0 {
        let ty = (y + 4.0 * k + used + 5.0 * k).min(bottom - ts_h);
        timescale(&mut pg, true, units, rx, ty, ts_w)?;
    }
    Ok(layout)
}

/// The title block: the Khmer title, the English title in capitals, who compiled and produced
/// the sheet, its sources, a scale bar and the year; its bottom.
fn title_block(pg: &mut Page<'_>, x: f64, y: f64, w: f64, sh: &Sheet, frame: &Value) -> Result<f64, String> {
    let k = pg.k;
    let pad = 6.0 * k;
    let iw = w - 2.0 * pad;
    let parts = |pg: &mut Page<'_>, draw: bool| -> Result<f64, String> {
        let mut cy = y + pad;
        let ink = pg.st.title_ink;
        let mut size = 30.0 * k;
        let broad = title_width_factor(khmer_title_font());
        while size > 8.0 * k && width_mm(&sh.title_km, size, 0.0) * broad > iw {
            size *= 0.94;
        }
        cy += pg.text(
            draw,
            &sh.title_km,
            x + pad,
            cy,
            iw,
            Font { pt: size, color: ink, bold: true, serif: true, ..pg.font(size) },
            Align::Center,
        )?;
        let en = sh.title_en.to_uppercase();
        let mut esize = 20.0 * k;
        while esize > 8.0 * k && width_mm(&en, esize, 1.2 * k) > iw {
            esize *= 0.94;
        }
        cy += pg.text(
            draw,
            &en,
            x + pad,
            cy,
            iw,
            Font { pt: esize, color: ink, bold: true, serif: true, spacing: 1.2 * k, ..pg.font(esize) },
            Align::Center,
        )? + 1.5 * k;
        if let Some(a) = sh.author.as_deref().filter(|a| !a.trim().is_empty()) {
            cy += pg.text(draw, "រៀបចំដោយ / COMPILED BY", x + pad, cy, iw, pg.font(7.0 * k), Align::Center)?;
            cy += pg.text(draw, a, x + pad, cy, iw, Font { bold: true, ..pg.font(11.0 * k) }, Align::Center)? + k;
        }
        if !sh.org.is_empty() {
            cy += pg.text(draw, "ផលិតដោយ / PRODUCED BY", x + pad, cy, iw, pg.font(7.0 * k), Align::Center)? + 1.2 * k;
            for (km, en) in &sh.org {
                cy += pg.text(draw, km, x + pad, cy, iw, Font { bold: true, ..pg.font(7.6 * k) }, Align::Center)?;
                cy += pg.text(draw, en, x + pad, cy, iw, Font { color: "#4A423A", serif: true, ..pg.font(6.6 * k) }, Align::Center)?
                    + 0.8 * k;
            }
            cy += 1.5 * k;
        }
        cy += pg.text(draw, &sh.credits, x + pad, cy, iw, Font { color: "#4A423A", ..pg.font(6.8 * k) }, Align::Center)? + 3.0 * k;
        if draw {
            let bw = 0.42 * w;
            pg.add(json!({"kind": "scaleBar", "frame": frame, "x": x + (w - bw) / 2.0, "y": cy, "w": bw, "h": 10.0 * k, "units": "kilometers", "divisions": 4,
                "unitLabel": "គ.ម / km", "textSize": (7.0 * k).max(4.0), "color": format!("{}FF", pg.st.ink), "style": "alternating"}))?;
        }
        cy += 12.0 * k;
        let year = super::library::today().chars().take(4).collect::<String>();
        cy += pg.text(
            draw,
            &format!("{} / {year}", khmer_digits(&year)),
            x + pad,
            cy,
            iw,
            Font { bold: true, ..pg.font(7.5 * k) },
            Align::Center,
        )?;
        Ok(cy + pad * 0.7)
    };
    let bottom = parts(pg, false)?;
    pg.panel(x, y, w, bottom - y)?;
    parts(pg, true)
}

/// The explanation: how the sheet was made, in Khmer then English; its bottom.
fn explanation(pg: &mut Page<'_>, x: f64, y: f64, w: f64, sh: &Sheet) -> Result<f64, String> {
    let k = pg.k;
    let z = format!("{}", (sh.z * 10.0).round() / 10.0);
    let (km, en) = if sh.relief {
        (
            format!(
                "ឯកតាភូគព្ភសាស្ត្រត្រូវបានដាក់ពណ៌តាមអាយុ និងប្រភេទថ្ម ហើយដាក់ពីលើស្រមោលទម្រង់ដី ដែលគណនាចេញពីគំរូកម្ពស់ឌីជីថល (ពង្រីកកម្ពស់ ×{} ទិសពន្លឺ ៣១៥° កម្ពស់ពន្លឺ ៤០°)។ ផ្ទៃដីរាបស្មើមិនមានស្រមោល ដើម្បីឲ្យដីល្បាប់តំបន់ទំនាបនៅតែមានពណ៌ស្រាល ចំណែកជម្រាលដែលបែរចេញពីពន្លឺមានពណ៌ងងឹត។ ព្រំដែនឯកតាមិនត្រូវប្រើសម្រាប់ការងារកម្រិតទីតាំងលម្អិតទេ។",
                khmer_digits(&z)
            ),
            format!(
                "Geologic units are coloured by age and rock type and draped over shaded relief computed from the digital elevation model (vertical exaggeration ×{z}, light from azimuth 315°, altitude 40°). Level ground is left unshaded so lowland deposits stay pale; slopes facing away from the light are darkened. Unit boundaries should not be used for site-scale work."
            ),
        )
    } else {
        (
            "ឯកតាភូគព្ភសាស្ត្រត្រូវបានដាក់ពណ៌តាមអាយុ និងប្រភេទថ្ម។ ព្រំដែនឯកតាមិនត្រូវប្រើសម្រាប់ការងារកម្រិតទីតាំងលម្អិតទេ។".to_string(),
            "Geologic units are coloured by age and rock type. Unit boundaries should not be used for site-scale work.".to_string(),
        )
    };
    let mut cy = y;
    cy += pg.heading(true, "ការពន្យល់", "EXPLANATION", x, cy, w, 9.0 * k, Align::Center)? + 1.5 * k;
    cy += pg.text(true, &km, x, cy, w, Font { color: "#3A332C", ..pg.font(6.6 * k) }, Align::Left)? + k;
    cy += pg.text(true, &en, x, cy, w, Font { color: "#4A423A", italic: true, serif: true, ..pg.font(6.2 * k) }, Align::Left)?;
    Ok(cy)
}

fn row_key(u: &Unit) -> &'static str {
    match (u.group, u.age) {
        (4, _) => "water",
        (5, None) => "other",
        (_, Some(a)) => a,
        _ => "undated",
    }
}

fn col_of(u: &Unit) -> u8 {
    if (1..=3).contains(&u.group) { u.group } else { 0 }
}

/// A row's titles: Khmer, English, the age span in Ma.
fn row_titles(key: &str) -> (String, String, String) {
    match TIME_SCALE.iter().find(|t| t.0 == key) {
        Some((_, en, km, span)) => (km.to_string(), en.to_string(), format!("{} លានឆ្នាំ / {span} Ma", khmer_digits(span))),
        None => match key {
            "water" => ("ផ្ទៃទឹក".into(), "Water".into(), String::new()),
            "other" => ("ឯកតាផ្សេងៗ".into(), "Other units".into(), String::new()),
            _ => ("មិនបញ្ជាក់អាយុ".into(), "Age not specified".into(), String::new()),
        },
    }
}

/// The column legend of the British sheet: every unit down the side, numbered from the youngest
/// down, its chip carrying its number, grouped by era and period (or by rock family) in brackets
/// whose names run up beside them; fitted to `avail` mm by its text size. Its height.
fn legend_column(pg: &mut Page<'_>, x: f64, y: f64, w: f64, avail: f64, units: &[Unit]) -> Result<f64, String> {
    let k = pg.k;
    let pad = 5.0 * k;
    if units.is_empty() || avail <= 10.0 * k {
        return Ok(0.0);
    }
    // The rows, youngest sediments first, then the igneous, metamorphic rocks and water, each with
    // its outer group and inner one.
    type Group = (String, String);
    let mut rows: Vec<(&Unit, Group, Option<Group>)> = Vec::new();
    let mut order: Vec<&str> = AGES.iter().map(|a| a.0).collect();
    order.push("undated");
    for key in &order {
        for u in units.iter().filter(|u| col_of(u) == 0 && u.group != 4 && row_key(u) == *key) {
            let (km, en, _) = row_titles(key);
            let era = era_of(key);
            rows.push((u, (era_km(era).to_string(), era.to_uppercase()), Some((km, en.to_uppercase()))));
        }
    }
    for (group, km, en) in [(1u8, "សិលាភ្នំភ្លើង", "VOLCANIC"), (2, "សិលាម៉ាក់ម៉ាជម្រៅ", "PLUTONIC")]
    {
        for u in units.iter().filter(|u| col_of(u) == group) {
            rows.push((u, ("សិលាម៉ាក់ម៉ា".into(), "IGNEOUS ROCKS".into()), Some((km.into(), en.into()))));
        }
    }
    for u in units.iter().filter(|u| col_of(u) == 3) {
        rows.push((u, ("សិលាប្រែកំណើត".into(), "METAMORPHIC ROCKS".into()), None));
    }
    for u in units.iter().filter(|u| u.group == 4) {
        rows.push((u, ("ផ្ទៃទឹក".into(), "WATER".into()), None));
    }
    let n = rows.len();
    let (outer_w, inner_w) = (9.0 * k, 9.0 * k);
    let chip_x = x + pad + outer_w + inner_w;
    let plan = |pg: &mut Page<'_>, f: f64, draw: bool| -> Result<f64, String> {
        let chip_w = (f * 0.3528 * 2.6).max(5.0 * k);
        let text_x = chip_x + chip_w + 2.5 * k;
        let text_w = x + w - pad - text_x;
        let mut cy = y + pad;
        cy += pg.heading(draw, "សញ្ញាសម្គាល់ភូគព្ភសាស្ត្រ", "GEOLOGIC LEGEND", x, cy, w, 10.0 * k, Align::Center)? + 3.0 * k;
        let top = cy;
        // Each row's top and height.
        let mut spans: Vec<(f64, f64)> = Vec::new();
        for (u, _, _) in &rows {
            let h1 = pg.text(false, &u.km, text_x, cy, text_w, pg.font(f), Align::Left)?;
            let h2 = pg.text(false, &u.value, text_x, cy, text_w, Font { italic: true, serif: true, ..pg.font(f * 0.86) }, Align::Left)?;
            let rh = (h1 + h2 + 1.2 * k).max(chip_w * 0.9);
            spans.push((cy, rh));
            cy += rh;
        }
        if draw {
            for (i, ((u, _, _), (ry, rh))) in rows.iter().zip(&spans).enumerate() {
                pg.chip(&u.colour, chip_x, *ry, chip_w, *rh - 0.3 * k)?;
                // Its number, dark on a light chip, white on a dark one.
                let (r, g, b) = topo_rgb(&u.colour);
                let ink = if 0.299 * r + 0.587 * g + 0.114 * b > 0.55 { "#2B2622" } else { "#FFFFFF" };
                let label = format!("{}", n - i);
                let fpt = (f * 0.62).max(3.0);
                pg.text(
                    true,
                    &label,
                    chip_x,
                    ry + rh / 2.0 - fpt * 0.3528 * 0.66,
                    chip_w,
                    Font { pt: fpt, color: ink, serif: true, ..pg.font(fpt) },
                    Align::Center,
                )?;
                let h1 = pg.text(true, &u.km, text_x, ry + 0.4 * k, text_w, pg.font(f), Align::Left)?;
                pg.text(
                    true,
                    &u.value,
                    text_x,
                    ry + 0.4 * k + h1,
                    text_w,
                    Font { color: "#4A423A", italic: true, serif: true, ..pg.font(f * 0.86) },
                    Align::Left,
                )?;
            }
            // The brackets: a line down each run of one group, ticks at its ends, its name up it.
            let bracket = |pg: &mut Page<'_>, bx: f64, from: usize, to: usize, g: &Group| -> Result<(), String> {
                let (Some(a), Some(b)) = (spans.get(from), spans.get(to)) else { return Ok(()) };
                let (y0, y1) = (a.0 + 0.6 * k, b.0 + b.1 - 0.6 * k);
                let rule = pg.st.rule;
                pg.line(bx + 6.5 * k, y0, 0.15 * k, y1 - y0, rule)?;
                pg.line(bx + 6.5 * k, y0, 1.2 * k, 0.15 * k, rule)?;
                pg.line(bx + 6.5 * k, y1, 1.2 * k, 0.15 * k, rule)?;
                let len = y1 - y0;
                let text = format!("{}\n{}", g.0, g.1);
                let fs = (f * 0.62).min(len / 0.3528 / 6.0).max(2.5);
                let th = 6.0 * k;
                let q = json!({"kind": "text", "text": text, "x": bx + 3.2 * k - len / 2.0, "y": (y0 + y1) / 2.0 - th / 2.0, "w": len, "h": th,
                    "size": fs, "color": "#2B2622", "bold": true, "align": "center", "wrap": true, "valign": "middle", "rotation": -90});
                pg.add(q)?;
                Ok(())
            };
            let runs = |key: &dyn Fn(usize) -> Option<Group>| -> Vec<(usize, usize, Group)> {
                let mut out: Vec<(usize, usize, Group)> = Vec::new();
                for i in 0..n {
                    let Some(g) = key(i) else { continue };
                    match out.last_mut() {
                        Some(last) if last.2 == g && last.1 + 1 == i => last.1 = i,
                        _ => out.push((i, i, g)),
                    }
                }
                out
            };
            for (a, b, g) in runs(&|i| rows.get(i).map(|r| r.1.clone())) {
                bracket(pg, x + pad, a, b, &g)?;
            }
            for (a, b, g) in runs(&|i| rows.get(i).and_then(|r| r.2.clone())) {
                bracket(pg, x + pad + outer_w, a, b, &g)?;
            }
        }
        Ok(cy - top + (top - y) + pad)
    };
    let mut f = 8.5 * k;
    let mut total = plan(pg, f, false)?;
    while total > avail && f > 3.0 * k {
        f *= 0.94;
        total = plan(pg, f, false)?;
    }
    let used = total.min(avail);
    pg.panel(x, y, w, used)?;
    plan(pg, f, true)?;
    Ok(used)
}

/// A colour's red, green and blue, 0 to 1.
fn topo_rgb(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim_start_matches('#');
    let c = |i: usize| f64::from(u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128)) / 255.0;
    (c(0), c(2), c(4))
}

/// The 1977-style legend: the ages down, the rock families across, each unit a chip with its
/// Khmer and English names; fitted to `avail` mm by its text size. Its height.
fn legend_table(pg: &mut Page<'_>, x: f64, y: f64, w: f64, avail: f64, units: &[Unit]) -> Result<f64, String> {
    let k = pg.k;
    let pad = 5.0 * k;
    if units.is_empty() || avail <= 10.0 * k {
        return Ok(0.0);
    }
    const COLS: [(u8, &str, &str); 4] = [
        (0, "ថ្មដីល្បាប់ និងកករលើផ្ទៃ", "SEDIMENTARY AND SURFICIAL DEPOSITS"),
        (1, "សិលាភ្នំភ្លើង", "VOLCANIC ROCKS"),
        (2, "សិលាម៉ាក់ម៉ាជម្រៅ", "PLUTONIC ROCKS"),
        (3, "សិលាប្រែកំណើត", "METAMORPHIC ROCKS"),
    ];
    let cols: Vec<&(u8, &str, &str)> = COLS.iter().filter(|c| units.iter().any(|u| col_of(u) == c.0)).collect();
    let mut order: Vec<&str> = AGES.iter().map(|a| a.0).collect();
    order.extend(["undated", "water", "other"]);
    let rows: Vec<&str> = order.into_iter().filter(|r| units.iter().any(|u| row_key(u) == *r)).collect();
    let tx = x + pad;
    let tw = w - 2.0 * pad;
    let lw = 0.17 * tw;
    let cw = (tw - lw) / cols.len().max(1) as f64;
    let rule = pg.st.rule;
    let plan = |pg: &mut Page<'_>, f: f64, draw: bool| -> Result<f64, String> {
        let mm = f * 0.3528;
        let ch = mm * 2.0;
        let cwid = ch * 1.6;
        let textw = cw - cwid - 4.5 * k;
        let gap = 1.4 * k;
        let mut cy = y + pad;
        cy += pg.heading(draw, "សញ្ញាសម្គាល់ភូគព្ភសាស្ត្រ", "GEOLOGIC LEGEND", x, cy, w, 10.0 * k, Align::Center)?;
        cy += pg.text(draw, "ការពិពណ៌នាសង្ខេបអំពីឯកតាថ្ម / ABBREVIATED DESCRIPTION OF ROCK UNITS", x, cy, w, pg.font(6.0 * k), Align::Center)?;
        cy += 3.0 * k;
        let head_top = cy;
        let mut hh: f64 = 0.0;
        let heads =
            std::iter::once((tx, lw, "អាយុ", "AGE")).chain(cols.iter().enumerate().map(|(i, c)| (tx + lw + i as f64 * cw, cw, c.1, c.2)));
        for (cx, cwd, km, en) in heads.collect::<Vec<_>>() {
            let h1 = pg.text(draw, km, cx + k, cy + 2.0 * k, cwd - 2.0 * k, Font { bold: true, ..pg.font(f) }, Align::Center)?;
            let h2 = pg.text(
                draw,
                en,
                cx + k,
                cy + 2.0 * k + h1,
                cwd - 2.0 * k,
                Font { bold: true, serif: true, spacing: 0.3 * k, ..pg.font(f * 0.72) },
                Align::Center,
            )?;
            hh = hh.max(h1 + h2);
        }
        let head_bottom = cy + hh + 4.0 * k;
        if draw {
            pg.line(tx, head_top, tw, 0.35 * k, rule)?;
            pg.line(tx, head_bottom - 0.9 * k, tw, 0.18 * k, rule)?;
            pg.line(tx, head_bottom, tw, 0.18 * k, rule)?;
        }
        let mut ry = head_bottom;
        let mut last_era = "";
        for key in &rows {
            let (t_km, t_en, t_rng) = row_titles(key);
            let era = if TIME_SCALE.iter().any(|t| t.0 == *key) { era_of(key) } else { "" };
            if draw && ry > head_bottom {
                let heavy = !era.is_empty() && era != last_era;
                pg.line(tx, ry, tw, if heavy { 0.3 } else { 0.12 } * k, rule)?;
            }
            if !era.is_empty() {
                last_era = era;
            }
            let yy = ry + 1.6 * k;
            let mut th = pg.text(draw, &t_km, tx + 1.5 * k, yy, lw - 3.0 * k, Font { bold: true, ..pg.font(f) }, Align::Left)?;
            th += pg.text(
                draw,
                &t_en,
                tx + 1.5 * k,
                yy + th,
                lw - 3.0 * k,
                Font { bold: true, serif: true, ..pg.font(f * 0.8) },
                Align::Left,
            )?;
            th += pg.text(draw, &t_rng, tx + 1.5 * k, yy + th, lw - 3.0 * k, Font { color: "#5A5048", ..pg.font(f * 0.7) }, Align::Left)?;
            let mut rh = th;
            for (i, c) in cols.iter().enumerate() {
                let cx = tx + lw + i as f64 * cw + 2.0 * k;
                let mut iy = ry + 1.6 * k;
                for u in units.iter().filter(|u| row_key(u) == *key && col_of(u) == c.0) {
                    let tx0 = cx + cwid + 2.2 * k;
                    let h1 = pg.text(draw, &u.km, tx0, iy, textw, pg.font(f), Align::Left)?;
                    let h2 = pg.text(
                        draw,
                        &u.value,
                        tx0,
                        iy + h1,
                        textw,
                        Font { color: "#4A423A", italic: true, serif: true, ..pg.font(f * 0.86) },
                        Align::Left,
                    )?;
                    if draw {
                        pg.chip(&u.colour, cx, iy + 0.4 * k, cwid, ch)?;
                    }
                    iy += ch.max(h1 + h2) + gap;
                }
                rh = rh.max(iy - (ry + 1.6 * k) - gap);
            }
            ry += rh + 3.4 * k;
        }
        if draw {
            pg.line(tx, ry, tw, 0.35 * k, rule)?;
            pg.line(tx + lw, head_top, 0.18 * k, ry - head_top, rule)?;
            for i in 1..cols.len() {
                pg.line(tx + lw + i as f64 * cw, head_top, 0.12 * k, ry - head_top, rule)?;
            }
        }
        Ok(ry - y + pad)
    };
    let mut f = 9.0 * k;
    let mut total = plan(pg, f, false)?;
    while total > avail && f > 3.2 * k {
        f *= 0.94;
        total = plan(pg, f, false)?;
    }
    let used = total.min(avail);
    pg.panel(x, y, w, used)?;
    plan(pg, f, true)?;
    Ok(used)
}

/// The geologic time scale of the ages the units have, then their igneous and metamorphic rock
/// families; its height (drawn when `draw`).
fn timescale(pg: &mut Page<'_>, draw: bool, units: &[Unit], x: f64, y: f64, w: f64) -> Result<f64, String> {
    let k = pg.k;
    let mut ages: Vec<&str> = AGES.iter().map(|a| a.0).filter(|a| units.iter().any(|u| u.group == 0 && u.age == Some(*a))).collect();
    ages.retain(|a| TIME_SCALE.iter().any(|t| t.0 == *a));
    let mut rocks: Vec<&str> = Vec::new();
    for r in ["basalt", "volcanic", "granite", "mafic_intrusive", "ultramafic", "metamorphic"] {
        if units.iter().any(|u| u.rock == Some(r)) {
            rocks.push(r);
        }
    }
    if ages.is_empty() && rocks.is_empty() {
        return Ok(0.0);
    }
    let f = 6.4 * k;
    let pad = 3.0 * k;
    let ch = f * 0.3528 * 1.9;
    let cwid = ch * 1.6;
    let x0 = x + 4.0 * k + cwid + 2.5 * k;
    let tw = x + w - 4.0 * k - x0;
    let (c1, c2) = (x0 + 0.30 * tw, x0 + 0.70 * tw);
    let body = |pg: &mut Page<'_>, draw: bool| -> Result<f64, String> {
        let mut cy = y + pad;
        cy += pg.heading(draw, "មាត្រដ្ឋានពេលវេលាភូគព្ភសាស្ត្រ", "GEOLOGIC TIME SCALE", x, cy, w, 8.0 * k, Align::Center)? + 1.5 * k;
        let dim = Font { color: "#5A5048", ..pg.font(f * 0.85) };
        let mut hh: f64 = 0.0;
        hh = hh.max(pg.text(draw, "យុគ (Era)", x0, cy, c1 - x0 - 1.5 * k, dim, Align::Left)?);
        hh = hh.max(pg.text(draw, "សម័យ (Period)", c1, cy, c2 - c1 - 1.5 * k, dim, Align::Left)?);
        hh = hh.max(pg.text(draw, "អាយុ (លានឆ្នាំ) / Age (Ma)", c2, cy, x0 + tw - c2, dim, Align::Left)?);
        cy += hh + 0.6 * k;
        if draw {
            pg.line(x + 4.0 * k, cy, w - 8.0 * k, 0.18 * k, pg.st.rule)?;
        }
        cy += 1.4 * k;
        let mut last = "";
        for a in &ages {
            let Some((_, en, km, span)) = TIME_SCALE.iter().find(|t| t.0 == *a) else { continue };
            let era = era_of(a);
            let mut h_era = 0.0;
            if era != last {
                if draw && !last.is_empty() {
                    pg.line(x0, cy - 0.7 * k, x + w - 4.0 * k - x0, 0.12 * k, pg.st.rule)?;
                }
                h_era = pg.text(draw, era_km(era), x0, cy, c1 - x0 - 1.5 * k, Font { bold: true, ..pg.font(f) }, Align::Left)?;
                h_era += pg.text(
                    draw,
                    era,
                    x0,
                    cy + h_era,
                    c1 - x0 - 1.5 * k,
                    Font { italic: true, serif: true, ..pg.font(f * 0.8) },
                    Align::Left,
                )?;
            }
            last = era;
            let mut h_per = pg.text(draw, km, c1, cy, c2 - c1 - 1.5 * k, pg.font(f), Align::Left)?;
            h_per +=
                pg.text(draw, en, c1, cy + h_per, c2 - c1 - 1.5 * k, Font { italic: true, serif: true, ..pg.font(f * 0.8) }, Align::Left)?;
            let h_rng = pg.text(draw, span, c2, cy, x0 + tw - c2, pg.font(f), Align::Right)?;
            if draw {
                let colour = AGES.iter().find(|g| g.0 == *a).map_or("#cccccc", |g| g.1);
                let colour = topo::tone(colour, pg.st.aged);
                pg.chip(&colour, x + 4.0 * k, cy + 0.4 * k, cwid, ch)?;
            }
            cy += h_era.max(h_per).max(h_rng).max(ch) + 1.4 * k;
        }
        if !rocks.is_empty() {
            cy += 1.5 * k;
            cy += pg.text(
                draw,
                "សិលាម៉ាក់ម៉ា និងសិលាប្រែកំណើត / Igneous and metamorphic rocks",
                x + 4.0 * k,
                cy,
                w - 8.0 * k,
                Font { bold: true, ..pg.font(f * 0.9) },
                Align::Left,
            )? + k;
            for r in &rocks {
                let (km, en) = rock_names(r);
                let h1 = pg.text(draw, km, x0, cy, tw, pg.font(f), Align::Left)?;
                let h2 = pg.text(draw, en, x0, cy + h1, tw, Font { italic: true, serif: true, ..pg.font(f * 0.8) }, Align::Left)?;
                if draw {
                    let colour = topo::rock_colour(r);
                    let colour = topo::tone(colour, pg.st.aged);
                    pg.chip(&colour, x + 4.0 * k, cy + 0.4 * k, cwid, ch)?;
                }
                cy += ch.max(h1 + h2) + 1.4 * k;
            }
        }
        Ok(cy + pad - y)
    };
    let h = body(pg, false)?;
    if draw {
        pg.panel(x, y, w, h)?;
        body(pg, true)?;
    }
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_measured_near_enough_to_stack() {
        // 10 pt capitals are about 2.3 mm an em; a Khmer subscript takes no width.
        let w = width_mm("GEOLOGY", 10.0, 0.0);
        assert!((14.0..19.0).contains(&w), "{w}");
        assert!(width_mm("ក្រ", 10.0, 0.0) < width_mm("ករ", 10.0, 0.0) + 0.01);
        assert_eq!(line_count("one two three", 10.0, 1000.0, 0.0), 1);
        assert!(line_count("one two three four five six seven", 10.0, 20.0, 0.0) >= 3);
        assert_eq!(line_count("a\nb", 10.0, 100.0, 0.0), 2);
        assert_eq!(khmer_digits("2026"), "២០២៦");
    }
}
