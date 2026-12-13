//! The Report lab on a phone (KHGIS Lite): every lab's results gathered in one place (maps,
//! figures, charts), and an A4 report made of them to hand in, with no computer: a cover, the
//! student's introduction and methods, a table of the results, a page for each result, and the
//! conclusion and references, saved as one PDF.
//!
//! Each lab adds its results with **Add to Report**: a map or layout as a picture (so it keeps
//! however the lab's own project changes later), a lab's figures and its chart.

use base64::Engine;
use egui::{RichText, Ui, Vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::phonelabs::{TALL, big, heading, log, note, steps};

const STEPS: [&str; 3] = ["1 Results", "2 Texts", "3 Make"];

/// The most results kept: a report of more pages is too heavy for a phone.
pub const MAX_ITEMS: usize = 30;

/// One result: a map (a picture), figures and a chart, from a lab.
#[derive(Clone, Debug, Default)]
pub struct Item {
    /// The lab it came from: GIS, GPS, RS or GEE.
    pub lab: String,
    pub title: String,
    /// A PNG of the map or layout, base64.
    pub picture: Option<String>,
    /// The picture's size in pixels (its shape on the page).
    pub size: (u32, u32),
    /// Figures: (label, value with its unit).
    pub figures: Vec<(String, String)>,
    /// A chart: its title, the bars' or points' labels and values, and its unit.
    pub chart: Option<Chart>,
    /// A table: its headings and rows (the kept measurements, say).
    pub table: Option<(Vec<String>, Vec<Vec<String>>)>,
    /// What the student writes under it.
    pub caption: String,
    /// In the report.
    pub on: bool,
    /// When it was added (YYYY-MM-DD).
    pub date: String,
}

#[derive(Clone, Debug, Default)]
pub struct Chart {
    pub title: String,
    pub labels: Vec<String>,
    pub values: Vec<f64>,
    pub unit: String,
}

/// The report's texts and the results gathered.
#[derive(Default)]
pub struct State {
    pub step: usize,
    pub items: Vec<Item>,
    /// The result being looked at in 1 Results.
    pub open: Option<usize>,
    pub title: String,
    pub intro: String,
    pub methods: String,
    pub conclusion: String,
    pub references: String,
    pub log: Vec<(bool, String)>,
}

/// A PNG's width and height, from its header.
pub(crate) fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let w = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    (png.starts_with(b"\x89PNG") && w > 0 && h > 0).then_some((w, h))
}

/// Adds a result, said in the report's log and in `say` (the lab's own log line).
pub fn add(app: &mut RustGisApp, mut item: Item) -> Result<String, String> {
    let st = &mut app.ui.phone.report;
    if st.items.len() >= MAX_ITEMS {
        return Err(crate::i18n::fmt(
            "The report holds {n} results: remove one in Report, 1 Results, first.",
            &[("n", &MAX_ITEMS.to_string())],
        ));
    }
    item.on = true;
    item.date = crate::stacui::days_ago(0);
    let said = crate::i18n::fmt("Added to the report: {title}", &[("title", &item.title)]);
    st.log.push((true, said.clone()));
    st.items.push(item);
    Ok(said)
}

/// The open layout as a picture, else the map's view: a result's picture.
pub(crate) fn picture(app: &mut RustGisApp) -> Result<(String, (u32, u32)), String> {
    let png = match app.session.active_layout {
        Some(li) => rustgis_engine::cmd::layout::layout_bytes(&mut app.session, li, false, 150.0, false)?,
        None => rustgis_engine::cmd::share::map_png_fitted(&mut app.session, 150.0)?,
    };
    let size = png_size(&png).ok_or("the picture couldn't be made")?;
    Ok((base64::engine::general_purpose::STANDARD.encode(&png), size))
}

/// Adds the open layout (or the map) as a result of `lab`, titled `title`.
pub fn add_picture(app: &mut RustGisApp, lab: &str, title: &str) -> Result<String, String> {
    let (picture, size) = picture(app)?;
    let title = if title.trim().is_empty() {
        crate::phonelabs::open_layout(app).unwrap_or_else(|| tl!("Map").to_string())
    } else {
        title.trim().to_string()
    };
    add(app, Item { lab: lab.into(), title, picture: Some(picture), size, ..Default::default() })
}

/// An "Add to Report" button: true when tapped.
pub(crate) fn button(ui: &mut Ui) -> bool {
    ui.add(egui::Button::new(RichText::new(tl!("＋ Add to Report")).size(15.0)).min_size(Vec2::new(TALL * 3.5, TALL - 6.0))).clicked()
}

/// The Report lab: its steps.
pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let mut step = app.ui.phone.report.step;
    steps(ui, &STEPS, &mut step);
    app.ui.phone.report.step = step;
    egui::ScrollArea::vertical().id_salt("phone_report").auto_shrink([false, true]).show(ui, |ui| {
        match step {
            0 => results(app, ui),
            1 => texts(app, ui),
            _ => make(app, ui),
        }
        ui.add_space(6.0);
        log(ui, &app.ui.phone.report.log);
    });
}

fn results(app: &mut RustGisApp, ui: &mut Ui) {
    note(
        ui,
        tl!(
            "Every lab's results come here with ＋ Add to Report: maps and layouts as pictures, figures and charts. Tick the ones the report keeps and write a caption under each."
        ),
    );
    let st = &mut app.ui.phone.report;
    if st.items.is_empty() {
        note(
            ui,
            tl!(
                "No results yet. Add them from the labs: a Map Layout (any lab), GEE's 4 Result, RS Lab's class areas, the GPS lab's accuracy."
            ),
        );
        return;
    }
    let mut remove = None;
    let mut up = None;
    let n = st.items.len();
    for i in 0..n {
        let open = st.open == Some(i);
        let it = &mut st.items[i];
        ui.horizontal(|ui| {
            ui.checkbox(&mut it.on, "");
            let label = format!("{}. {}  ({}, {})", i + 1, it.title, it.lab, it.date);
            if ui
                .add(egui::Button::new(RichText::new(label).size(15.0)).selected(open).min_size(Vec2::new(TALL * 4.0, TALL - 10.0)))
                .clicked()
            {
                st.open = if open { None } else { Some(i) };
            }
        });
        if open {
            let it = &mut st.items[i];
            let kinds: Vec<&str> = [
                it.picture.as_ref().map(|_| tl!("map")),
                (!it.figures.is_empty()).then(|| tl!("figures")),
                it.chart.as_ref().map(|_| tl!("chart")),
            ]
            .into_iter()
            .flatten()
            .collect();
            note(ui, &kinds.join(", "));
            for (l, v) in it.figures.iter().take(8) {
                ui.label(RichText::new(format!("{l}: {v}")).size(13.0));
            }
            ui.label(RichText::new(tl!("Title")).size(14.0));
            ui.add(egui::TextEdit::singleline(&mut it.title).desired_width(ui.available_width().min(360.0)));
            ui.label(RichText::new(tl!("Caption: what it shows")).size(14.0));
            ui.add(egui::TextEdit::multiline(&mut it.caption).desired_rows(3).desired_width(ui.available_width().min(360.0)));
            ui.horizontal_wrapped(|ui| {
                if i > 0 && ui.add(egui::Button::new(tl!("Move Up")).min_size(Vec2::new(TALL * 2.0, TALL - 10.0))).clicked() {
                    up = Some(i);
                }
                if ui.add(egui::Button::new(tl!("Remove")).min_size(Vec2::new(TALL * 2.0, TALL - 10.0))).clicked() {
                    remove = Some(i);
                }
            });
            ui.separator();
        }
    }
    if let Some(i) = up {
        st.items.swap(i, i - 1);
        st.open = Some(i - 1);
    }
    if let Some(i) = remove {
        st.items.remove(i);
        st.open = None;
    }
    if big(ui, tl!("Next: Write the Texts"), true, true) {
        st.step = 1;
    }
}

fn texts(app: &mut RustGisApp, ui: &mut Ui) {
    let place = crate::rslab::area(app).map(|a| a.place).unwrap_or_default();
    let st = &mut app.ui.phone.report;
    if st.title.trim().is_empty() && !place.is_empty() {
        st.title = crate::i18n::fmt("Study of {place}", &[("place", &place)]);
    }
    let w = ui.available_width().min(380.0);
    ui.label(RichText::new(tl!("Report title")).size(15.0));
    ui.add(egui::TextEdit::singleline(&mut st.title).desired_width(w).font(egui::TextStyle::Heading));
    let c = &mut app.ui.phone.carto;
    ui.label(RichText::new(tl!("Made by")).size(15.0));
    ui.add(egui::TextEdit::singleline(&mut c.author).desired_width(w).hint_text(tl!("Your name, group and class")));
    let st = &mut app.ui.phone.report;
    for (label, hint, text) in [
        (tl!("Introduction"), tl!("Why this study: the place, the question, what the reader learns."), &mut st.intro),
        (tl!("Data and methods"), tl!("The data (satellite, dates, field points) and each step, in order."), &mut st.methods),
        (tl!("Conclusion"), tl!("What the results show, their limits, what to do next."), &mut st.conclusion),
        (tl!("References"), tl!("One a line: author, year, title, where."), &mut st.references),
    ] {
        heading(ui, label);
        ui.add(egui::TextEdit::multiline(text).desired_rows(4).desired_width(w).hint_text(hint));
    }
    if st.methods.trim().is_empty() && big(ui, tl!("Write the Methods from the Results"), false, !st.items.is_empty()) {
        st.methods = methods_from(&st.items);
    }
    if st.references.trim().is_empty() && big(ui, tl!("Add the Data Sources"), false, true) {
        st.references = sources_from(&st.items);
    }
    if big(ui, tl!("Next: Make the Report"), true, true) {
        st.step = 2;
    }
}

/// A first draft of the methods: what each lab's results were made with.
fn methods_from(items: &[Item]) -> String {
    let mut out = Vec::new();
    let has = |lab: &str| items.iter().any(|i| i.on && i.lab == lab);
    if has("GEE") {
        out.push(tl!("Satellite data were processed in Google Earth Engine through the KHGIS GEE lab over the study area.").to_string());
    }
    if has("RS") {
        out.push(
            tl!("A Sentinel-2 image was classified in the KHGIS RS Lab from training areas, and each class's area measured.").to_string(),
        );
    }
    if has("GPS") {
        out.push(tl!("Field points were collected with a phone's GPS and used to check the map's accuracy.").to_string());
    }
    if has("GIS") {
        out.push(tl!("Maps were made in KHGIS with a scale bar, north arrow, legend and sources.").to_string());
    }
    out.join("\n")
}

/// The data sources a report's results come from.
fn sources_from(items: &[Item]) -> String {
    let mut out = vec!["KHGIS (khgeo.github.io/KHGIS)".to_string()];
    let has = |lab: &str| items.iter().any(|i| i.on && i.lab == lab);
    if has("GEE") || has("RS") {
        out.push("European Space Agency, Copernicus Sentinel-2 data".into());
    }
    if has("GEE") {
        out.push("Gorelick, N. et al. (2017). Google Earth Engine: Planetary-scale geospatial analysis for everyone. Remote Sensing of Environment 202, 18-27.".into());
    }
    out.push("Administrative boundaries: Open Development Cambodia; OCHA HDX".into());
    out.join("\n")
}

fn make(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &app.ui.phone.report;
    let on = st.items.iter().filter(|i| i.on).count();
    note(
        ui,
        &crate::i18n::fmt(
            "An A4 report: a cover, your texts, a table of the {n} results, a page for each (its map, figures, chart and caption), then the conclusion and references, as one PDF.",
            &[("n", &on.to_string())],
        ),
    );
    if big(ui, tl!("Make the Report (PDF)"), true, on > 0) {
        match build(app).and_then(|name| app.run("ui.exportReport", json!({"report": name})).map(|_| ())) {
            Ok(()) => app.ui.phone.report.log.push((true, tl!("Report made: choose where to save the PDF.").to_string())),
            Err(e) => app.ui.phone.report.log.push((false, e)),
        }
    }
    if app.services.share_file.is_some() && big(ui, tl!("Send the Report (Telegram, mail…)"), false, on > 0) {
        let sent = build(app).and_then(|name| {
            let i = rustgis_engine::cmd::report::index(&app.session, &json!({"report": name}))?;
            let (pdf, _) = rustgis_engine::cmd::report::report_bytes(&mut app.session, i, 150.0, true)?;
            let file = format!("{name}.pdf");
            let bytes = std::sync::Arc::new(pdf);
            match app.services.share_file.as_ref().map(|share| share(&file, bytes.clone())) {
                Some(Ok(())) => Ok(tl!("Choose where to send the report: your teacher's Telegram group, say.").to_string()),
                _ => {
                    app.download_bytes(&file, (*bytes).clone());
                    Ok(tl!("This browser can't share files: the report was downloaded instead.").to_string())
                }
            }
        });
        app.ui.phone.report.log.push(match sent {
            Ok(s) => (true, s),
            Err(e) => (false, e),
        });
    }
    if on == 0 {
        note(ui, tl!("Tick at least one result in 1 Results."));
    }
}

/// The page's printable box, mm: x, y, width, height (A4 portrait with 15 mm margins).
const PAGE: (f64, f64, f64, f64) = (15.0, 15.0, 180.0, 267.0);

/// A picture's box that fits `(w, h)` mm at `(x, y)`, its shape kept, centred across.
fn fit(size: (u32, u32), x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let aspect = f64::from(size.0.max(1)) / f64::from(size.1.max(1));
    let (mut pw, mut ph) = (w, w / aspect);
    if ph > h {
        ph = h;
        pw = h * aspect;
    }
    (x + (w - pw) / 2.0, y, pw, ph)
}

/// Builds the report in this lab's project (a fresh one, the basemap kept): its name.
pub fn build(app: &mut RustGisApp) -> Result<String, String> {
    let items: Vec<Item> = app.ui.phone.report.items.iter().filter(|i| i.on).cloned().collect();
    if items.is_empty() {
        return Err(tl!("Tick at least one result in 1 Results.").to_string());
    }
    let st = &app.ui.phone.report;
    let place = crate::rslab::area(app).map(|a| a.place).unwrap_or_default();
    let title = if st.title.trim().is_empty() { tl!("Report").to_string() } else { st.title.trim().to_string() };
    let (intro, methods, conclusion, references) =
        (st.intro.trim().to_string(), st.methods.trim().to_string(), st.conclusion.trim().to_string(), st.references.trim().to_string());
    let author = app.ui.phone.carto.author.trim().to_string();
    app.run("project.new", json!({"keep": true}))?;
    // The results as the report's records: its table of contents.
    let header = [tl!("No."), tl!("Lab"), tl!("Result")];
    let rows: Vec<Vec<String>> =
        items.iter().enumerate().map(|(i, it)| vec![(i + 1).to_string(), it.lab.clone(), it.title.clone()]).collect();
    let table = tl!("Results").to_string();
    crate::rstools::add_table(app, &table, crate::rstools::csv(&header, &rows), (104.92, 11.56))?;
    app.run(
        "report.new",
        json!({"layer": table, "name": title, "title": title, "fields": header, "page": "a4", "orientation": "portrait"}),
    )?;
    let el = |app: &mut RustGisApp, layout: &str, mut p: Value| {
        p["layout"] = json!(layout);
        app.run("layout.addElement", p).map(|_| ())
    };
    // The cover.
    let cover = tl!("Cover").to_string();
    app.run("report.newTemplate", json!({"report": title, "name": cover, "page": "a4", "template": "blank"}))?;
    el(app, &cover, json!({"kind": "text", "text": title, "size": 24, "bold": true, "wrap": true, "x": 15, "y": 40, "w": 180, "h": 30}))?;
    let date = crate::stacui::days_ago(0);
    let sub = [place.as_str(), author.as_str(), date.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    el(app, &cover, json!({"kind": "text", "text": sub, "size": 12, "wrap": true, "x": 15, "y": 74, "w": 180, "h": 24}))?;
    if let Some(first) = items.iter().find(|i| i.picture.is_some()) {
        let (x, y, w, h) = fit(first.size, 15.0, 105.0, 180.0, 160.0);
        el(app, &cover, json!({"kind": "picture", "image": first.picture, "x": x, "y": y, "w": w, "h": h}))?;
    }
    for (head, text) in [(tl!("Introduction"), &intro), (tl!("Data and methods"), &methods)] {
        if !text.is_empty() {
            app.run("report.supplementalPage", json!({"report": title, "title": head, "text": text}))?;
        }
    }
    // A page for each result.
    for (i, it) in items.iter().enumerate() {
        let name = format!("{}. {}", i + 1, it.title);
        let r = app.run("report.newTemplate", json!({"report": title, "name": name, "page": "a4", "template": "blank", "end": true}))?;
        let layout = r["layout"].as_str().map_or(name.clone(), str::to_string);
        let (x0, mut y, w, bottom) = (PAGE.0, PAGE.1, PAGE.2, PAGE.1 + PAGE.3);
        el(app, &layout, json!({"kind": "text", "text": name, "size": 15, "bold": true, "wrap": true, "x": x0, "y": y, "w": w, "h": 10}))?;
        el(
            app,
            &layout,
            json!({"kind": "text", "text": format!("{}, {}", it.lab, it.date), "size": 8, "x": x0, "y": y + 10.0, "w": w, "h": 5}),
        )?;
        y += 17.0;
        let room_for_rest = if it.table.is_some() {
            135.0
        } else if it.chart.is_some() || !it.figures.is_empty() {
            95.0
        } else {
            30.0
        };
        if let Some(pic) = &it.picture {
            let (x, py, pw, ph) = fit(it.size, x0, y, w, bottom - y - room_for_rest);
            el(app, &layout, json!({"kind": "picture", "image": pic, "x": x, "y": py, "w": pw, "h": ph}))?;
            y += ph + 4.0;
        }
        if !it.caption.trim().is_empty() {
            let lines = (it.caption.len() / 110 + 1) as f64;
            el(
                app,
                &layout,
                json!({"kind": "text", "text": it.caption.trim(), "size": 10, "italic": true, "wrap": true, "x": x0, "y": y, "w": w, "h": 5.0 * lines}),
            )?;
            y += 5.0 * lines + 3.0;
        }
        let half = if it.chart.is_some() { w / 2.0 - 3.0 } else { w };
        if !it.figures.is_empty() {
            let text = it.figures.iter().map(|(l, v)| format!("{l}: {v}")).collect::<Vec<_>>().join("\n");
            let h = (it.figures.len() as f64 * 5.0 + 2.0).min(bottom - y);
            el(app, &layout, json!({"kind": "text", "text": text, "size": 9, "wrap": true, "x": x0, "y": y, "w": half, "h": h}))?;
            if it.table.is_some() {
                y += h + 3.0;
            }
        }
        if let Some((head, rows)) = &it.table {
            let tname = format!("{} {}", tl!("Table"), i + 1);
            let head: Vec<&str> = head.iter().map(String::as_str).collect();
            crate::rstools::add_table(app, &tname, crate::rstools::csv(&head, rows), (104.92, 11.56))?;
            // A table reads its layer through a map frame: one hidden on the page.
            let f = app.run("layout.addFrame", json!({"layout": layout, "x": PAGE.0, "y": PAGE.1, "w": 10, "h": 10}))?;
            if let Some(id) = f["element"].as_u64() {
                app.run("layout.update", json!({"layout": layout, "element": id, "visible": false}))?;
            }
            let shown = rows.len().clamp(1, 30);
            let h = ((shown + 1) as f64 * 5.5).min(bottom - y).max(12.0);
            el(
                app,
                &layout,
                json!({"kind": "table", "layer": tname, "fields": head, "rows": shown, "textSize": 8, "x": x0, "y": y, "w": w, "h": h}),
            )?;
        }
        if let Some(c) = &it.chart {
            let tname = format!("{} {}", tl!("Chart"), i + 1);
            let rows: Vec<Vec<String>> = c.labels.iter().zip(&c.values).map(|(l, v)| vec![l.clone(), format!("{v}")]).collect();
            crate::rstools::add_table(app, &tname, crate::rstools::csv(&["label", "value"], &rows), (104.92, 11.56))?;
            // A chart reads its table through a map frame: one hidden on the page.
            let f = app.run("layout.addFrame", json!({"layout": layout, "x": PAGE.0, "y": PAGE.1, "w": 10, "h": 10}))?;
            if let Some(id) = f["element"].as_u64() {
                app.run("layout.update", json!({"layout": layout, "element": id, "visible": false}))?;
            }
            let cx = if it.figures.is_empty() { x0 } else { x0 + half + 6.0 };
            let cw = if it.figures.is_empty() { w } else { half };
            el(
                app,
                &layout,
                json!({"kind": "text", "text": c.title, "size": 9, "bold": true, "wrap": true, "x": cx, "y": y, "w": cw, "h": 6}),
            )?;
            let ch = (bottom - y - 8.0).clamp(30.0, 80.0);
            el(
                app,
                &layout,
                json!({"kind": "chart", "layer": tname, "field": "value", "label": "label", "x": cx, "y": y + 7.0, "w": cw, "h": ch}),
            )?;
        }
    }
    for (head, text) in [(tl!("Conclusion"), &conclusion), (tl!("References"), &references)] {
        if !text.is_empty() {
            app.run("report.supplementalPage", json!({"report": title, "title": head, "text": text, "end": true}))?;
        }
    }
    app.session.mark_saved();
    Ok(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pictures_box_keeps_its_shape() {
        assert_eq!(fit((2000, 1000), 15.0, 30.0, 180.0, 200.0), (15.0, 30.0, 180.0, 90.0));
        let (x, _, w, h) = fit((1000, 2000), 15.0, 30.0, 180.0, 100.0);
        assert_eq!((w, h), (50.0, 100.0));
        assert_eq!(x, 15.0 + 65.0);
    }

    #[test]
    fn a_pngs_size_is_read_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(640u32.to_be_bytes());
        png.extend(480u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((640, 480)));
        assert_eq!(png_size(b"nope"), None);
    }

    /// Results from the labs make a report of a cover, the texts, the results' table and a page
    /// for each, saved as a PDF.
    #[test]
    fn the_results_make_a_report() {
        let mut app = RustGisApp::with_sample();
        add_picture(&mut app, "GIS", "World map").unwrap();
        add(
            &mut app,
            Item {
                lab: "GEE".into(),
                title: "Rainfall".into(),
                figures: vec![("Total".into(), "1,520 mm".into())],
                chart: Some(Chart {
                    title: "Monthly rainfall".into(),
                    labels: vec!["Jan".into(), "Feb".into()],
                    values: vec![10.0, 25.0],
                    unit: "mm".into(),
                }),
                caption: "The wet season brings most of the rain.".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let st = &mut app.ui.phone.report;
        st.title = "A study".into();
        st.intro = "Why.".into();
        st.conclusion = "So.".into();
        st.methods = methods_from(&st.items);
        assert!(st.methods.contains("Earth Engine"));
        let name = build(&mut app).unwrap();
        let i = rustgis_engine::cmd::report::index(&app.session, &json!({"report": name})).unwrap();
        let (bytes, pages) = rustgis_engine::cmd::report::report_bytes(&mut app.session, i, 72.0, true).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        // Cover, introduction, the results' table, two results, the conclusion.
        assert!(pages >= 6, "{pages} pages");
    }
}
