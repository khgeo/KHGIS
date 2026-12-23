//! Charts of a layer or a sheet, drawn for the Chart Gallery, the Statistics tab and the
//! Dashboard, and put where they are wanted: a map layout, the Document, a slide, a Dashboard
//! card, the Spreadsheet.

use base64::Engine as _;
use egui::Ui;
use rustgis_engine::cmd::fromtable::Rows;
use rustgis_engine::map::Layer;
use rustgis_engine::render::plots;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::dashboard::{self, Card};
use crate::document::{Block, Kind as DocKind};
use crate::tablemap::From;

/// A sheet read as features without shapes, by its name and the workbook's state.
#[derive(Default)]
pub struct State {
    table: Option<((String, u64), std::rc::Rc<Layer>)>,
}

/// What can be charted: the map's layers with features, the active one first, then the sheets.
pub(crate) fn sources(app: &RustGisApp) -> Vec<From> {
    let m = app.session.map();
    let mut layers: Vec<&Layer> = m.layers.iter().filter(|l| !l.is_raster() && !l.graphics).collect();
    layers.sort_by_key(|l| Some(l.id) != app.session.active_layer);
    let sheets = app.ui.sheet.book.sheets.iter().filter(|s| !s.cells.is_empty()).map(|s| From::Sheet(s.name.clone()));
    layers.into_iter().map(|l| From::Layer(l.name.clone())).chain(sheets).collect()
}

/// A sheet's rows as they are to be counted, and how many of totals were left out, which would
/// count everything twice; a province, district or commune spelt in several ways is one.
pub(crate) fn counted(app: &mut RustGisApp, name: &str) -> (Rows, usize) {
    let mut r = crate::tablemap::rows(app, &From::Sheet(name.to_string()));
    let all = r.rows.len();
    r.rows.retain(|r| !r.iter().take(3).any(|c| dashboard::is_total(c)));
    let totals = all - r.rows.len();
    for c in 0..r.heads.len() {
        let kinds: std::collections::BTreeSet<String> =
            r.rows.iter().filter_map(|r| r.get(c)).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        if kinds.is_empty() || kinds.iter().all(|k| rustgis_engine::cmd::fromtable::number(k).is_some()) {
            continue;
        }
        let kinds: Vec<String> = kinds.into_iter().collect();
        let Some((n, at)) = crate::placemap::places(&kinds, &[]) else { continue };
        let Some(level) = crate::placemap::level(n) else { continue };
        let one: std::collections::HashMap<&str, &str> =
            kinds.iter().zip(at).filter_map(|(k, i)| Some((k.as_str(), level.places.get(i?)?.name()))).collect();
        for cell in r.rows.iter_mut().filter_map(|r| r.get_mut(c)) {
            if let Some(name) = one.get(cell.trim()) {
                *cell = (*name).to_string();
            }
        }
    }
    (r, totals)
}

/// `{name, heads, rows}` of a sheet, as commands take a table.
pub(crate) fn table_of(app: &mut RustGisApp, name: &str) -> Value {
    let r = counted(app, name).0;
    json!({"name": r.name, "heads": r.heads, "rows": r.rows})
}

/// The sheet `name` as a layer without shapes.
pub(crate) fn sheet_layer(app: &mut RustGisApp, name: &str) -> Result<std::rc::Rc<Layer>, String> {
    let key = (name.to_string(), app.ui.sheet.book.generation);
    if let Some((k, l)) = &app.ui.plots.table
        && *k == key
    {
        return Ok(l.clone());
    }
    if !app.ui.sheet.book.sheets.iter().any(|s| s.name == name) {
        return Err(crate::i18n::fmt("There is no sheet {name}.", &[("name", name)]));
    }
    let l = std::rc::Rc::new(Layer::new(0, rustgis_engine::cmd::chart::table_data(&table_of(app, name))?));
    app.ui.plots.table = Some((key, l.clone()));
    Ok(l)
}

/// Draws a chart (`chart.plot`'s parameters, without their data) of `from`.
pub(crate) fn picture(app: &mut RustGisApp, from: &From, p: &Value, (w, h): (f32, f32), ppp: f32) -> Result<egui::ColorImage, String> {
    let spec = rustgis_engine::cmd::chart::spec_of(p)?;
    let formula = spec.kind == plots::PlotKind::Function3d;
    let own = match p.get("table").filter(|t| !t.is_null()) {
        Some(t) => Some(std::rc::Rc::new(Layer::new(0, rustgis_engine::cmd::chart::table_data(t)?))),
        None if formula => Some(std::rc::Rc::new(rustgis_engine::cmd::chart::no_data())),
        None => match from {
            From::Sheet(n) => Some(sheet_layer(app, n)?),
            _ => None,
        },
    };
    let layer = match (&own, from) {
        (Some(l), _) => l.as_ref(),
        (None, From::Layer(n) | From::Table(n) | From::Sheet(n)) => {
            dashboard::layer_named(app, n).ok_or_else(|| crate::i18n::fmt("{name} is no longer in the map.", &[("name", n)]))?
        }
    };
    let (pm, _) = plots::picture(layer, &spec, w, h, ppp)?;
    Ok(egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data()))
}

/// Turns and tilts a 3D chart by a drag on it; whether it did. `p` is `chart.plot`'s parameters.
pub(crate) fn rotate(resp: &egui::Response, p: &mut Value) -> bool {
    if !resp.dragged() || resp.drag_delta() == egui::Vec2::ZERO {
        return false;
    }
    let d = resp.drag_delta();
    let new = plots::PlotSpec::new(plots::PlotKind::Surface3d);
    let now = |k: &str, or: f64| p[k].as_f64().unwrap_or(or);
    // The near side goes with the pointer.
    let turn = (now("turn", new.turn) - f64::from(d.x) * 0.5).rem_euclid(360.0);
    let tilt = (now("tilt", new.tilt) + f64::from(d.y) * 0.4).clamp(3.0, 88.0);
    (p["turn"], p["tilt"]) = (json!(turn), json!(tilt));
    true
}

/// Something to put elsewhere: a chart, what it shows in words, and its tables.
pub(crate) struct Piece {
    pub from: From,
    pub title: String,
    pub caption: String,
    /// `chart.plot`'s parameters, without their data.
    pub chart: Option<Value>,
    /// Each a title, headings and rows.
    pub tables: Vec<(String, Vec<Vec<String>>)>,
}

impl Piece {
    /// The chart's PNG (base64) and size, drawn `w` × `h` points large: the smaller, the larger its
    /// words beside it.
    fn png(&self, app: &mut RustGisApp, (w, h): (u32, u32)) -> Result<Option<(String, u32, u32)>, String> {
        let Some(c) = &self.chart else { return Ok(None) };
        let mut c = c.clone();
        if c.get("table").is_none_or(Value::is_null) && c["kind"] != "function3d" {
            match &self.from {
                From::Sheet(n) => c["table"] = table_of(app, n),
                From::Layer(n) | From::Table(n) => c["layer"] = json!(n),
            }
        }
        (c["width"], c["height"], c["scale"]) = (json!(w), json!(h), json!(4));
        let out = app.run("chart.plot", c)?;
        let side = |k: &str| out[k].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(1);
        Ok(out["png"].as_str().map(|p| (p.to_string(), side("width"), side("height"))))
    }
}

/// Where a chart `ratio` as high as it is wide goes on a page: whole, and over as little as can be
/// of what is there. Paper is best, the foot of a legend's box next, then a map's corner.
fn room(l: &rustgis_engine::map::layout::Layout, ratio: f64) -> [f64; 4] {
    use rustgis_engine::map::layout::ElementKind;
    let gap = 4.0;
    let mut best = (f64::MAX, [gap, gap, l.width * 0.3, l.width * 0.3 * ratio]);
    for share in [0.4, 0.32, 0.25] {
        let w = (l.width * share).min((l.height - 2.0 * gap) / ratio.max(0.01));
        let h = w * ratio;
        let (across, down) = (l.width - w - 2.0 * gap, l.height - h - 2.0 * gap);
        for i in 0..=12 {
            for j in 0..=12 {
                let (x, y) = (gap + across * f64::from(i) / 12.0, gap + down * f64::from(j) / 12.0);
                let over = l.elements.iter().filter(|e| e.visible).map(|e| {
                    let wide = ((x + w).min(e.x + e.w) - x.max(e.x)).max(0.0);
                    let high = ((y + h).min(e.y + e.h) - y.max(e.y)).max(0.0);
                    let weight = match e.kind {
                        ElementKind::MapFrame { .. } => 1.5,
                        // Its box is mostly larger than its rows, which are at the top.
                        ElementKind::Legend { .. } => 0.6,
                        // A neatline round the page.
                        _ if e.w > l.width * 0.8 && e.h > l.height * 0.8 => 0.0,
                        _ => 4.0,
                    };
                    wide * high * weight
                });
                // A small one only where a larger covers clearly more.
                let cost = over.sum::<f64>() / (w * h) + (0.4 - share);
                // Of places as good, the lower and the further right.
                if cost < best.0 - 1e-9 || (cost < best.0 + 1e-9 && (y, x) > (best.1[1], best.1[0])) {
                    best = (cost, [x, y, w, h]);
                }
            }
        }
    }
    best.1
}

fn to_layout(app: &mut RustGisApp, piece: &Piece) -> Result<(), String> {
    let png = piece.png(app, (400, 270))?;
    if app.session.active_layout.is_none() {
        if app.session.project.layouts.is_empty() {
            app.run("layout.new", json!({}))?;
        } else {
            app.run("layout.activate", json!({"layout": 0}))?;
        }
    }
    if let Some((png, w, h)) = png {
        let ratio = f64::from(h) / f64::from(w.max(1));
        let mut at = json!({"kind": "picture", "image": png});
        if let Some(l) = app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)) {
            let [x, y, w, h] = room(l, ratio);
            (at["x"], at["y"], at["w"], at["h"]) = (json!(x), json!(y), json!(w), json!(h));
        }
        app.run("layout.addElement", at)?;
    } else if let Some((title, rows)) = piece.tables.first() {
        app.run("layout.addCells", json!({"rows": rows, "title": title, "header": true}))?;
    }
    crate::doctabs::leave(app);
    Ok(())
}

/// Writes the tables on a sheet of their own, one under another; the sheet's name and the range
/// of each.
fn to_sheet(app: &mut RustGisApp, piece: &Piece) -> (String, Vec<String>) {
    let mut rows: Vec<Vec<String>> = vec![vec![piece.title.clone()], vec![piece.caption.clone()], Vec::new()];
    let mut ranges = Vec::new();
    for (title, table) in &piece.tables {
        rows.push(vec![title.clone()]);
        let wide = table.iter().map(Vec::len).max().unwrap_or(1).max(1);
        ranges.push(format!("A{}:{}{}", rows.len() + 1, crate::sheet::col_name(wide as u32 - 1), rows.len() + table.len()));
        // What reads as a formula is text here.
        rows.extend(table.iter().map(|r| r.iter().map(|c| if c.starts_with('=') { format!(" {c}") } else { c.clone() }).collect()));
        rows.push(Vec::new());
    }
    let book = &mut app.ui.sheet.book;
    let clean: String = piece.title.chars().map(|c| if "!:'[]*?/\\".contains(c) { ' ' } else { c }).take(24).collect();
    let mut name = clean.trim().to_string();
    let mut n = 1;
    while book.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
        n += 1;
        name = format!("{} {n}", clean.trim());
    }
    let new = crate::sheet::Sheet::from_rows(&name, &rows);
    book.edit_sheets(|sheets, active| {
        sheets.push(new);
        *active = sheets.len() - 1;
    });
    let ranges = ranges.into_iter().map(|r| format!("'{name}'!{r}")).collect();
    (name, ranges)
}

fn to_document(app: &mut RustGisApp, piece: &Piece) -> Result<(), String> {
    let png = piece.png(app, (560, 370))?;
    let mut blocks = vec![Block { text: piece.title.clone(), level: 2, ..Block::new(DocKind::Heading) }];
    if !piece.caption.is_empty() {
        blocks.push(Block { text: piece.caption.clone(), ..Block::new(DocKind::Text) });
    }
    if let Some((image, w, h)) = png {
        blocks.push(Block { image, size: (w, h), ..Block::new(DocKind::Map) });
    }
    if !piece.tables.is_empty() {
        let (_, ranges) = to_sheet(app, piece);
        for (range, (title, _)) in ranges.into_iter().zip(&piece.tables) {
            blocks.push(Block { text: title.clone(), ..Block::new(DocKind::Text) });
            blocks.push(Block { range, rows: 60, ..Block::new(DocKind::Table) });
        }
    }
    app.ui.document.blocks.extend(blocks);
    crate::doctabs::open(app, crate::doctabs::Doc::Document);
    Ok(())
}

fn to_slide(app: &mut RustGisApp, piece: &Piece) -> Result<(), String> {
    let png = piece.png(app, (500, 230))?;
    if app.session.project.presentations.is_empty() {
        app.run("presentation.new", json!({}))?;
    }
    let added = match png {
        Some((image, _, _)) => {
            app.run("presentation.imagePage", json!({"title": piece.title, "image": image, "caption": piece.caption}))?
        }
        None => app.run("presentation.blankPage", json!({"title": piece.title, "text": piece.caption}))?,
    };
    if let Some(k) = added["page"].as_u64().and_then(|k| usize::try_from(k).ok()) {
        (app.docs.page, app.docs.step) = (k, 0);
    }
    crate::doctabs::open(app, crate::doctabs::Doc::Presentation);
    Ok(())
}

fn to_dashboard(app: &mut RustGisApp, piece: &Piece) {
    let mut card = Card::new(if piece.chart.is_some() { dashboard::Kind::Plot } else { dashboard::Kind::Text }, "");
    card.title = piece.title.clone();
    match &piece.chart {
        Some(c) => {
            card.text = c.to_string();
            match &piece.from {
                From::Sheet(n) => card.sheet = n.clone(),
                From::Layer(n) | From::Table(n) => card.layer = n.clone(),
            }
        }
        None => card.text = piece.caption.clone(),
    }
    app.ui.dash.cards.push(card);
    crate::doctabs::open(app, crate::doctabs::Doc::Dashboard);
}

/// The places a chart or a result can go, as small buttons.
pub(crate) fn buttons(app: &mut RustGisApp, ui: &mut Ui, piece: &dyn Fn() -> Piece) {
    let done = |app: &mut RustGisApp, r: Result<(), String>| {
        if let Err(e) = r {
            app.session.notify(e, true);
        }
    };
    ui.label(egui::RichText::new(tl!("Send to")).small().weak());
    if ui.small_button(tl!("Map Layout")).on_hover_text(tl!("As a picture on the layout")).clicked() {
        let r = to_layout(app, &piece());
        done(app, r);
    }
    if ui.small_button(tl!("Document")).on_hover_text(tl!("Its words, chart and tables at the end of the Document")).clicked() {
        let r = to_document(app, &piece());
        done(app, r);
    }
    if ui.small_button(tl!("Slide")).on_hover_text(tl!("A page of the presentation")).clicked() {
        let r = to_slide(app, &piece());
        done(app, r);
    }
    if ui.small_button(tl!("Dashboard")).on_hover_text(tl!("A card that is drawn again as the data changes")).clicked() {
        to_dashboard(app, &piece());
    }
    if !piece().tables.is_empty() && ui.small_button(tl!("Spreadsheet")).on_hover_text(tl!("Its tables on a sheet of their own")).clicked()
    {
        to_sheet(app, &piece());
        crate::doctabs::open(app, crate::doctabs::Doc::Spreadsheet);
    }
}

/// Saves a chart as a PNG.
pub(crate) fn save(app: &mut RustGisApp, piece: &Piece) {
    let bytes = match piece.png(app, (560, 370)) {
        Ok(Some((png, _, _))) => base64::engine::general_purpose::STANDARD.decode(png).unwrap_or_default(),
        Ok(None) => return,
        Err(e) => return app.session.notify(e, true),
    };
    let file = format!("{}.png", piece.title.replace(['/', '\\', ':'], " "));
    if app.services.download.is_some() {
        app.download_bytes(&file, bytes);
    } else {
        to_disk(app, &file, &bytes);
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn to_disk(app: &mut RustGisApp, file: &str, bytes: &[u8]) {
    if let Some(path) = crate::dialogs::pick_save(file, &["png"], "PNG picture") {
        match std::fs::write(&path, bytes) {
            Ok(()) => app.session.notify(crate::i18n::fmt("Chart saved: {path}", &[("path", &path)]), false),
            Err(e) => app.session.notify(e.to_string(), true),
        }
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn to_disk(_: &mut RustGisApp, _: &str, _: &[u8]) {}

#[cfg(test)]
pub(crate) fn send_all_for_tests(app: &mut RustGisApp, piece: &Piece) {
    to_layout(app, piece).unwrap();
    to_document(app, piece).unwrap();
    to_slide(app, piece).unwrap();
    to_dashboard(app, piece);
}
