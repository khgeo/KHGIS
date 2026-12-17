//! The Console: a pane on the right where results are shown, as Google Earth Engine's Console
//! shows what a script prints and charts. It holds LEE RS Lab's temporal signature (more room
//! than under the map), what the LEE script printed and charted, and a feed of what was pinned or
//! said: charts and tables pinned from a panel, and the lab's messages. Each can be copied as
//! text or CSV and removed; the feed keeps the last 200.

use egui::{Color32, Ui, vec2};

use crate::RustGisApp;
use crate::theme::Tokens;

/// The most items the feed keeps.
const MOST: usize = 200;

/// A chart pinned: lines over a shared x from 0 to 1, with labels along it, on one y axis.
#[derive(Clone, Debug)]
pub struct Chart {
    pub title: String,
    pub x_labels: Vec<String>,
    pub y: (f64, f64),
    pub series: Vec<(String, Color32, Vec<(f32, f64)>)>,
}

/// One result in the feed.
#[derive(Clone, Debug)]
pub enum Item {
    Text { ok: bool, text: String },
    Table { title: String, header: Vec<String>, rows: Vec<Vec<String>> },
    Chart(Chart),
    Bars { title: String, bars: Vec<(String, f64)> },
}

impl Item {
    /// As text to copy: a table or chart as CSV.
    fn as_text(&self) -> String {
        let csv = |cells: &[String]| {
            cells
                .iter()
                .map(|c| if c.contains([',', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() })
                .collect::<Vec<_>>()
                .join(",")
        };
        match self {
            Item::Text { text, .. } => text.clone(),
            Item::Table { title, header, rows } => {
                let mut out = vec![title.clone(), csv(header)];
                out.extend(rows.iter().map(|r| csv(r)));
                out.join("\n")
            }
            Item::Chart(c) => {
                let mut out = vec![c.title.clone(), "series,x,value".to_string()];
                for (name, _, pts) in &c.series {
                    out.extend(pts.iter().map(|(x, v)| format!("{},{x:.4},{v}", csv(std::slice::from_ref(name)))));
                }
                out.join("\n")
            }
            Item::Bars { title, bars } => {
                let mut out = vec![title.clone()];
                out.extend(bars.iter().map(|(n, v)| format!("{},{v}", csv(std::slice::from_ref(n)))));
                out.join("\n")
            }
        }
    }
}

/// The feed, newest last (each with a note, kept for later use).
#[derive(Default)]
pub struct Console {
    pub items: Vec<(String, Item)>,
}

/// Adds `item` to the feed.
pub(crate) fn push(app: &mut RustGisApp, item: Item) {
    let items = &mut app.ws.console.items;
    // A message said again in a row is shown once.
    if let (Item::Text { text, .. }, Some((_, Item::Text { text: last, .. }))) = (&item, items.last())
        && text == last
    {
        return;
    }
    items.push((String::new(), item));
    if items.len() > MOST {
        items.remove(0);
    }
}

/// Opens the Console pane (when it isn't) and adds `item` to it.
pub(crate) fn pin(app: &mut RustGisApp, item: Item) {
    push(app, item);
    if !app.ui.right_open.contains(&crate::RightPane::Console) {
        let _ = app.run("ui.pane.console", serde_json::Value::Null);
    }
}

/// The pane.
pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(tl!("Console")).strong());
        let open = app.ui.rslab.signal.open && !app.ui.rslab.signal.under_map;
        if ui
            .add(egui::Button::selectable(open, tl!("Temporal signature")))
            .on_hover_text(tl!("A pixel's or a training polygon's years of indices and radar, here in the Console"))
            .clicked()
        {
            let s = &mut app.ui.rslab.signal;
            s.under_map = false;
            s.open = !open;
        }
        let n = app.ws.console.items.len();
        if n > 0 {
            if ui.small_button(tl!("Copy all")).on_hover_text(tl!("Every result as text (tables and charts as CSV)")).clicked() {
                let all: Vec<String> = app.ws.console.items.iter().map(|(_, i)| i.as_text()).collect();
                ui.ctx().copy_text(all.join("\n\n"));
            }
            if ui.small_button(tl!("Clear")).clicked() {
                app.ws.console.items.clear();
            }
        }
    });
    ui.separator();
    // The temporal signature, given the pane's width and a good height.
    if app.ui.rslab.signal.open && !app.ui.rslab.signal.under_map {
        egui::Frame::group(ui.style()).show(ui, |ui| crate::rssignal::console_view(app, ui));
        ui.add_space(6.0);
    }
    // What the LEE script printed and charted, as GEE's Console shows a script's output.
    let out = app.ui.rslab.lee.out.clone();
    if !out.is_empty() {
        egui::CollapsingHeader::new(egui::RichText::new(tl!("LEE script")).strong()).id_salt("console_lee").default_open(true).show(
            ui,
            |ui| {
                crate::leelab::output_ui(ui, &out);
            },
        );
        ui.add_space(6.0);
    }
    if app.ws.console.items.is_empty() && out.is_empty() && !app.ui.rslab.signal.open {
        ui.label(
            egui::RichText::new(tl!(
                "Results show here: LEE RS Lab's temporal signature, what a LEE script prints and charts, charts and tables pinned with 📌, and the lab's messages."
            ))
            .color(t.text_dim),
        );
        return;
    }
    let mut remove: Option<usize> = None;
    let n = app.ws.console.items.len();
    for k in (0..n).rev() {
        let Some((_, item)) = app.ws.console.items.get(k).cloned() else { continue };
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 3)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("#{}", k + 1)).small().monospace().color(t.text_disabled));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✕").on_hover_text(tl!("Remove")).clicked() {
                        remove = Some(k);
                    }
                    if !matches!(item, Item::Text { .. }) && ui.small_button(tl!("Copy")).on_hover_text(tl!("As CSV")).clicked() {
                        ui.ctx().copy_text(item.as_text());
                    }
                });
            });
            item_ui(ui, &item, t);
        });
        ui.separator();
    }
    if let Some(k) = remove {
        app.ws.console.items.remove(k);
    }
}

fn item_ui(ui: &mut Ui, item: &Item, t: &Tokens) {
    match item {
        Item::Text { ok, text } => {
            ui.label(egui::RichText::new(text).monospace().color(if *ok { t.text } else { t.red }));
        }
        Item::Table { title, header, rows } => {
            if !title.is_empty() {
                ui.label(egui::RichText::new(title).strong());
            }
            egui::ScrollArea::horizontal().id_salt(ui.next_auto_id()).show(ui, |ui| {
                egui::Grid::new(ui.next_auto_id()).striped(true).spacing(vec2(8.0, 2.0)).show(ui, |ui| {
                    for h in header {
                        ui.label(egui::RichText::new(h).small().strong());
                    }
                    ui.end_row();
                    for r in rows {
                        for c in r {
                            ui.label(egui::RichText::new(c).small());
                        }
                        ui.end_row();
                    }
                });
            });
        }
        Item::Chart(c) => chart_ui(ui, c, t),
        Item::Bars { title, bars } => crate::leelab::bars_chart(ui, title, bars),
    }
}

/// A pinned chart, the pane's width and 180 points high; pointing at it reads each line there.
fn chart_ui(ui: &mut Ui, c: &Chart, t: &Tokens) {
    ui.label(egui::RichText::new(&c.title).strong());
    let size = vec2(ui.available_width().max(160.0), 180.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    let plot = egui::Rect::from_min_max(rect.min + vec2(34.0, 4.0), egui::pos2(rect.max.x - 6.0, rect.max.y - 16.0));
    p.rect_stroke(plot, 0.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let font = egui::FontId::proportional(9.5);
    let (lo, hi) = (c.y.0, if c.y.1 > c.y.0 { c.y.1 } else { c.y.0 + 1.0 });
    let y = |v: f64| plot.bottom() - plot.height() * (((v - lo) / (hi - lo)) as f32).clamp(-0.05, 1.05);
    let x = |f: f32| plot.left() + plot.width() * f.clamp(0.0, 1.0);
    let n = c.x_labels.len().max(1);
    let every = (n as f32 / (plot.width() / 34.0).max(1.0)).ceil().max(1.0) as usize;
    for (k, l) in c.x_labels.iter().enumerate() {
        let px = x(k as f32 / n as f32);
        p.line_segment([egui::pos2(px, plot.top()), egui::pos2(px, plot.bottom())], egui::Stroke::new(0.5, t.border));
        if k % every == 0 {
            p.text(
                egui::pos2(px + plot.width() / n as f32 / 2.0, plot.bottom() + 2.0),
                egui::Align2::CENTER_TOP,
                l,
                font.clone(),
                t.text_dim,
            );
        }
    }
    for v in [lo, (lo + hi) / 2.0, hi] {
        p.text(egui::pos2(plot.left() - 3.0, y(v)), egui::Align2::RIGHT_CENTER, short(v), font.clone(), t.text_dim);
    }
    for (_, col, pts) in &c.series {
        let line: Vec<egui::Pos2> = pts.iter().filter(|q| q.1.is_finite()).map(|(f, v)| egui::pos2(x(*f), y(*v))).collect();
        if line.len() > 1 {
            p.add(egui::Shape::line(line.clone(), egui::Stroke::new(1.5, *col)));
        }
        for q in line {
            p.circle_filled(q, 1.8, *col);
        }
    }
    if let Some(pos) = resp.hover_pos().filter(|q| plot.contains(*q)) {
        let f = (pos.x - plot.left()) / plot.width();
        p.line_segment([egui::pos2(pos.x, plot.top()), egui::pos2(pos.x, plot.bottom())], egui::Stroke::new(1.0, t.text_dim));
        let rows: Vec<(String, Color32)> = c
            .series
            .iter()
            .filter_map(|(name, col, pts)| {
                let q = pts.iter().filter(|q| q.1.is_finite()).min_by(|a, b| (a.0 - f).abs().total_cmp(&(b.0 - f).abs()))?;
                Some((format!("{name}  {}", short(q.1)), *col))
            })
            .collect();
        let bh = rows.len() as f32 * 12.0 + 6.0;
        let left = if pos.x + 130.0 < plot.right() { pos.x + 8.0 } else { pos.x - 128.0 };
        let bx = egui::Rect::from_min_size(egui::pos2(left, plot.top() + 4.0), vec2(120.0, bh));
        p.rect_filled(bx, 4.0, t.pane.gamma_multiply(0.95));
        for (k, (text, col)) in rows.iter().enumerate() {
            p.text(bx.min + vec2(6.0, 3.0 + k as f32 * 12.0), egui::Align2::LEFT_TOP, text, font.clone(), *col);
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (name, col, _) in &c.series {
            ui.label(egui::RichText::new(format!("━ {name}")).small().color(*col));
        }
    });
}

fn short(v: f64) -> String {
    if v.abs() >= 10.0 { format!("{v:.0}") } else { format!("{v:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feed_keeps_the_last_items_and_a_message_once() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        for i in 0..(MOST + 5) {
            push(&mut app, Item::Text { ok: true, text: format!("line {i}") });
        }
        assert_eq!(app.ws.console.items.len(), MOST);
        push(&mut app, Item::Text { ok: true, text: format!("line {}", MOST + 4) });
        assert_eq!(app.ws.console.items.len(), MOST, "the same message twice in a row shows once");
        let t = Item::Table {
            title: "Areas".into(),
            header: vec!["Class".into(), "ha".into()],
            rows: vec![vec!["Rice, wet".into(), "12".into()]],
        };
        assert_eq!(t.as_text(), "Areas\nClass,ha\n\"Rice, wet\",12");
    }
}
