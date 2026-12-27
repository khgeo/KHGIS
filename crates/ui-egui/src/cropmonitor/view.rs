//! What the Crop Monitor tab shows: the buttons, the list of fields, and the picked field's
//! figures, stage, season chart, picture and details.

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Id, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

use super::crop::{CROPS, Cells, INDICES, Picture};
use super::{COLUMNS, Field, Sort, standing};
use crate::RustGisApp;
use crate::i18n::fmt;
use crate::rssignal::{MONTHS, civil, day_of, inside, month_starts};
use crate::theme::Tokens;

/// The tab narrower than this shows the list over the field.
const NARROW: f32 = 620.0;
const LIST: f32 = 236.0;

/// The picture as drawn, and what it was drawn from; the details being typed.
#[derive(Default)]
pub struct View {
    drawn: Option<((String, String, usize, bool), egui::TextureHandle)>,
    typed: Option<(String, Vec<String>)>,
    pub(super) page: Page,
    /// The soil's figures shown are those from 30 to 60 cm.
    under: bool,
}

/// What is shown of a field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Season,
    Weather,
    Soil,
}

fn ink([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// A date as it is read: 5 Dec 2026.
pub(super) fn said(d: i64) -> String {
    let c = civil(d);
    let month = c.get(5..7).and_then(|m| m.parse::<usize>().ok()).and_then(|m| MONTHS.get(m.wrapping_sub(1)));
    let day = c.get(8..10).unwrap_or("").trim_start_matches('0');
    format!("{day} {} {}", month.map_or("", |m| tl_raw!(m)), c.get(..4).unwrap_or(""))
}

fn hectares(v: f64) -> String {
    if v < 10.0 { format!("{v:.2}") } else { format!("{v:.1}") }
}

pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui) {
    super::follow(app);
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.pane).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        bar(app, ui, &t);
        ui.separator();
        let fields = app.ui.crops.fields.clone();
        if fields.is_empty() {
            return empty(app, ui, &t);
        }
        let (w, h) = (ui.available_width(), ui.available_height());
        let top = egui::Layout::top_down(egui::Align::Min);
        if w >= NARROW {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(LIST, h), top, |ui| list(app, ui, &fields, &t));
                ui.separator();
                let rest = ui.available_width();
                ui.allocate_ui_with_layout(vec2(rest, h), top, |ui| detail(app, ui, &fields, &t));
            });
        } else {
            let up = (h * 0.3).clamp(90.0, 220.0);
            ui.allocate_ui_with_layout(vec2(w, up), top, |ui| list(app, ui, &fields, &t));
            ui.separator();
            detail(app, ui, &fields, &t);
        }
    });
}

fn bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("+ Draw a Field")).on_hover_text(tl!("On the map beside this tab")).clicked() {
            super::draw_field(app);
        }
        if app.ui.crops.trace.on {
            tracing(app, ui, t);
            return;
        }
        if ui.button(tl!("Trace a Field")).on_hover_text(tl!("Click inside a field on the map: its edge is found for you")).clicked() {
            super::trace::start(app);
        }
        let layers = crate::rslab::vectors(app, true);
        let layer = app.ui.crops.kept.layer.clone();
        let shown = if app.session.map().layer_by_name(&layer).is_some() { layer.clone() } else { tl!("Choose a polygon layer").into() };
        egui::ComboBox::from_id_salt("crops_layer")
            .width(130.0)
            .selected_text(crate::theme::clip(&shown))
            .show_ui(ui, |ui| {
                for l in layers {
                    if ui.selectable_label(l == layer, &l).clicked() {
                        app.ui.crops.kept.layer = l;
                        (app.ui.crops.picked, app.ui.crops.rows) = (None, None);
                        super::follow(app);
                    }
                }
            })
            .response
            .on_hover_text(tl!("The layer of the fields: one polygon a field"))
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Fields layer")));
        let busy = !app.ui.crops.job.tasks.is_empty();
        let any = !app.ui.crops.fields.is_empty();
        if ui
            .add_enabled(any && !busy, egui::Button::new(tl!("Check All")))
            .on_hover_text(tl!("The last two clear Sentinel-2 images of every field"))
            .clicked()
        {
            super::check_all(app);
        }
        let now = app.ui.crops.kept.index;
        egui::ComboBox::from_id_salt("crops_index")
            .width(64.0)
            .selected_text(INDICES[now].name)
            .show_ui(ui, |ui| {
                for (i, x) in INDICES.iter().enumerate() {
                    ui.selectable_value(&mut app.ui.crops.kept.index, i, x.name).on_hover_text(tl!(x.tip));
                }
            })
            .response
            .on_hover_text(tl!(INDICES[now].tip))
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Index")));
        ui.menu_button("…", |ui| {
            if ui.button(tl!("Open a Srae Monitor Backup…")).on_hover_text(tl!("The fields and notes of the web app")).clicked() {
                let _ = app.run("ui.addData", Value::Null);
                ui.close();
            }
            if ui.button(tl!("Add the Example Field")).clicked() {
                super::try_one(app);
                ui.close();
            }
            if any && ui.button(tl!("Forget the Readings")).on_hover_text(tl!("The fields stay; their images are read anew")).clicked() {
                app.ui.crops.kept.readings.clear();
                app.ui.crops.shown = super::Shown::default();
                app.ui.crops.date = None;
                ui.close();
            }
        })
        .response
        .on_hover_text(tl!("More"));
        // In the message's place, so nothing under it moves as the images come.
        if !app.ui.crops.job.tasks.is_empty() {
            progress(app, ui, t);
        } else if let Some((ok, line)) = app.ui.crops.said.clone() {
            ui.label(RichText::new(line).small().color(if ok { t.text_dim } else { t.red }));
        }
    });
}

/// The bar while fields are traced.
fn tracing(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let (has, ha) = (app.ui.crops.trace.has(), app.ui.crops.trace.hectares());
    let (found, chosen, busy) = (app.ui.crops.trace.found.len(), app.ui.crops.trace.chosen(), app.ui.crops.trace.busy());
    if ui
        .add_enabled(!busy, egui::Button::new(tl!("Find All Fields")))
        .on_hover_text(tl!("Outlines every field in the map's view, by the field model on this device"))
        .clicked()
    {
        super::trace::find_all(app);
        return;
    }
    let by_colour = app.ui.crops.trace.by_colour;
    if found == 0
        && ui
            .add_enabled(!busy, egui::Button::selectable(by_colour, tl!("By Colour")))
            .on_hover_text(tl!("Follows the colour of the spot clicked, for what the field model doesn't see"))
            .clicked()
    {
        app.ui.crops.trace.by_colour = !by_colour;
        super::trace::again(app);
    }
    // A slider doesn't wrap by itself: the row ends before one that doesn't fit.
    if ui.available_size_before_wrap().x < 190.0 {
        ui.end_row();
    }
    ui.spacing_mut().slider_width = 60.0;
    let ease = egui::Slider::new(&mut app.ui.crops.trace.ease, 1.0..=10.0).step_by(1.0).fixed_decimals(0);
    let r = ui.add(ease.text(tl!("Tolerance"))).on_hover_text(tl!("Higher joins more into one field; lower keeps to fainter edges"));
    if r.drag_stopped() || (r.changed() && !r.dragged()) {
        super::trace::again(app);
    }
    if has {
        ui.label(RichText::new(fmt("{n} ha", &[("n", &hectares(ha))])).strong());
    }
    if found > 0 {
        let keep = fmt("Keep {n} Fields", &[("n", &chosen.to_string())]);
        if ui.add_enabled(chosen > 0, egui::Button::new(keep)).on_hover_text(tl!("Or press Enter")).clicked() {
            super::trace::keep_all(app);
        }
    } else if ui.add_enabled(has, egui::Button::new(tl!("Keep Field"))).on_hover_text(tl!("Or press Enter")).clicked() {
        super::trace::keep(app);
    }
    let adding = app.ui.crops.trace.adding;
    if found == 0
        && ui
            .add_enabled(has, egui::Button::selectable(adding, tl!("Add a Part")))
            .on_hover_text(tl!("The next click adds a part it missed, as Shift-click does"))
            .clicked()
    {
        app.ui.crops.trace.adding = !adding;
    }
    if ui.add_enabled(has || found > 0, egui::Button::new(tl!("Clear"))).clicked() {
        app.ui.crops.trace.clear();
    }
    if ui.button(tl!("Done")).on_hover_text(tl!("Or press Escape")).clicked() {
        super::trace::stop(app);
    }
    let (ok, line) = match &app.ui.crops.said {
        _ if busy => (
            true,
            match app.ui.crops.trace.read() {
                Some((n, all)) => fmt("Finding the edges: {n} of {all}", &[("n", &n.to_string()), ("all", &all.to_string())]),
                None => tl!("Reading the satellite picture…").to_string(),
            },
        ),
        Some((ok, line)) => (*ok, line.clone()),
        None if has => return,
        None if found > 0 => (true, tl!("Click a field on the map to leave it out.").to_string()),
        None => (true, tl!("Click inside a field on the map.").to_string()),
    };
    ui.label(RichText::new(line).small().color(if ok { t.text_dim } else { t.red }));
}

fn progress(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let job = &app.ui.crops.job;
    let line = match job.tasks.iter().find(|t| t.ready) {
        None => tl_raw!("Looking for images…").to_string(),
        Some(t) if t.enough.is_none() => {
            let of = t.read + t.running + t.queue.len();
            fmt("{name}: {n} of {all} images", &[("name", &t.name), ("n", &t.read.to_string()), ("all", &of.to_string())])
        }
        Some(t) => {
            let done = job.all.saturating_sub(job.tasks.len());
            fmt("Checked {n} of {all}: {name}", &[("n", &done.to_string()), ("all", &job.all.to_string()), ("name", &t.name)])
        }
    };
    ui.add(egui::Spinner::new().size(12.0));
    ui.label(RichText::new(line).small().color(t.text_dim));
    if ui.small_button(tl!("Stop")).clicked() {
        app.ui.crops.job = super::Job::default();
    }
}

fn empty(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.add_space(16.0);
    ui.label(RichText::new(tl!("No fields yet")).size(15.0));
    ui.label(RichText::new(tl!("Draw one, choose a polygon layer, or open a Srae Monitor backup.")).color(t.text_dim));
    ui.horizontal(|ui| {
        if ui.button(tl!("+ Draw a Field")).clicked() {
            super::draw_field(app);
        }
        if ui.button(tl!("Add the Example Field")).clicked() {
            super::try_one(app);
        }
    });
}

// --------------------------------------------------------------------------------- the list

fn list(app: &mut RustGisApp, ui: &mut Ui, fields: &Arc<Vec<Field>>, t: &Tokens) {
    let today = crate::plan::today();
    let st = &mut app.ui.crops;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 92.0).max(60.0);
        ui.add(egui::TextEdit::singleline(&mut st.find).hint_text(tl!("Search")).desired_width(w));
        let names = [(Sort::Name, "Name"), (Sort::Lowest, "Lowest NDVI"), (Sort::Drop, "Biggest drop"), (Sort::Largest, "Largest")];
        let now = names.iter().find(|n| n.0 == st.kept.sort).map_or("Name", |n| n.1);
        egui::ComboBox::from_id_salt("crops_sort")
            .width(82.0)
            .selected_text(tl!(now))
            .show_ui(ui, |ui| {
                for (s, n) in names {
                    ui.selectable_value(&mut st.kept.sort, s, tl!(n));
                }
            })
            .response
            .on_hover_text(tl!("Sort"))
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Sort")));
    });
    let find = st.find.trim().to_lowercase();
    let mut rows: Vec<_> = fields
        .iter()
        .filter(|f| find.is_empty() || f.name.to_lowercase().contains(&find) || f.crop.to_lowercase().contains(&find))
        .map(|f| (f, standing(&st.kept, f, today)))
        .collect();
    match st.kept.sort {
        Sort::Name => {}
        Sort::Lowest => rows.sort_by(|a, b| a.1.0.map_or(9.0, |v| v.1).total_cmp(&b.1.0.map_or(9.0, |v| v.1))),
        Sort::Drop => rows.sort_by(|a, b| a.1.1.unwrap_or(9.0).total_cmp(&b.1.1.unwrap_or(9.0))),
        Sort::Largest => rows.sort_by(|a, b| b.0.area_ha.total_cmp(&a.0.area_ha)),
    }
    if st.kept.sort == Sort::Name {
        rows.sort_by_key(|r| natural(&r.0.name));
    }
    let look = fields.iter().filter(|f| standing(&st.kept, f, today).2).count();
    let total: f64 = fields.iter().map(|f| f.area_ha).sum();
    let mut picked = None;
    let tall = 38.0;
    let room = (ui.available_height() - 20.0).max(60.0);
    egui::ScrollArea::vertical().id_salt("crops_list").max_height(room).auto_shrink([false, false]).show_rows(
        ui,
        tall,
        rows.len(),
        |ui, range| {
            for (f, (last, change, warn)) in rows.get(range).unwrap_or_default() {
                let on = st.picked.as_deref() == Some(f.key.as_str());
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &f.name));
                let p = ui.painter_at(r);
                if on || resp.hovered() {
                    p.rect_filled(r, 4.0, if on { t.selection } else { t.hover });
                }
                outline(&p, f, Rect::from_min_size(r.min + vec2(4.0, 5.0), vec2(28.0, 28.0)), last.map(|l| ink(INDICES[0].colour(l.1))), t);
                let right = r.right() - 6.0;
                if let Some((_, v)) = last {
                    let sign = if *warn { "⚠ " } else { "" };
                    let c = if *warn { t.amber } else { t.text };
                    p.text(pos2(right, r.top() + 12.0), Align2::RIGHT_CENTER, format!("{sign}{v:.2}"), FontId::proportional(13.0), c);
                    if let Some(d) = change {
                        let c = if *d < 0.0 { t.red } else { t.green };
                        p.text(pos2(right, r.top() + 27.0), Align2::RIGHT_CENTER, format!("{d:+.2}"), FontId::proportional(10.5), c);
                    }
                }
                let words = p.with_clip_rect(Rect::from_min_max(r.min, pos2(right - 52.0, r.max.y)));
                words.text(pos2(r.left() + 38.0, r.top() + 12.0), Align2::LEFT_CENTER, &f.name, FontId::proportional(13.0), t.text);
                let crop = f.kind.map_or_else(|| f.crop.clone(), |c| tl!(c.name).to_string());
                let ha = fmt("{n} ha", &[("n", &hectares(f.area_ha))]);
                let sub = if crop.is_empty() { ha } else { format!("{ha}, {crop}") };
                words.text(pos2(r.left() + 38.0, r.top() + 27.0), Align2::LEFT_CENTER, sub, FontId::proportional(10.5), t.text_dim);
                if resp.clicked() {
                    picked = Some(f.key.clone());
                }
                if *warn {
                    resp.on_hover_text(tl!("NDVI fell by 0.05 or more since the clear image before"));
                }
            }
        },
    );
    let mut foot = fmt("Fields: {n}, {ha} ha", &[("n", &fields.len().to_string()), ("ha", &hectares(total))]);
    if look > 0 {
        foot = format!("{foot}, {}", fmt("{n} need a look", &[("n", &look.to_string())]));
    }
    ui.label(RichText::new(foot).small().color(if look > 0 { t.amber } else { t.text_dim }));
    if let Some(p) = picked {
        (st.picked, st.date) = (Some(p), None);
    }
}

/// A name with its numbers in order: Field 2 before Field 10.
fn natural(s: &str) -> (String, u64) {
    let digits: String = s.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    (s.strip_suffix(&digits).unwrap_or(s).to_lowercase(), digits.parse().unwrap_or(0))
}

/// The field's shape in a small box.
fn outline(p: &egui::Painter, f: &Field, r: Rect, fill: Option<Color32>, t: &Tokens) {
    let b = f.bbox;
    let wide = ((b[1] + b[3]) / 2.0).to_radians().cos().max(0.1);
    let side = ((b[2] - b[0]) * wide).max(b[3] - b[1]).max(1e-9);
    let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let at = |q: &[f64; 2]| {
        r.center() + vec2((((q[0] - mid[0]) * wide) / side) as f32 * r.width(), ((mid[1] - q[1]) / side) as f32 * r.height())
    };
    if let Some(ring) = f.rings.first() {
        let pts: Vec<egui::Pos2> = ring.iter().take(400).map(at).collect();
        let m = epaint_mesh(&pts, fill.unwrap_or(t.border));
        p.add(m);
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.0, t.text_dim)));
    }
}

/// A polygon of any shape filled: cut in triangles by its ears.
pub(super) fn epaint_mesh(pts: &[egui::Pos2], c: Color32) -> egui::Shape {
    let mut m = egui::Mesh::default();
    let mut left: Vec<usize> = (0..pts.len()).collect();
    if left.len() > 1 && pts.first() == pts.last() {
        left.pop();
    }
    for q in pts {
        m.colored_vertex(*q, c);
    }
    let cross = |a: egui::Pos2, b: egui::Pos2, d: egui::Pos2| (b.x - a.x) * (d.y - a.y) - (b.y - a.y) * (d.x - a.x);
    let area: f32 = (0..left.len()).map(|i| cross(egui::Pos2::ZERO, pts[left[i]], pts[left[(i + 1) % left.len()]])).sum();
    let turn = area.signum();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, d) = (pts[left[(i + n - 1) % n]], pts[left[i]], pts[left[(i + 1) % n]]);
            cross(a, b, d) * turn > 0.0
                && !left.iter().any(|&k| {
                    let q = pts[k];
                    q != a && q != b && q != d && [cross(a, b, q), cross(b, d, q), cross(d, a, q)].iter().all(|v| v * turn >= 0.0)
                })
        });
        let i = ear.unwrap_or(0);
        m.add_triangle(left[(i + n - 1) % n] as u32, left[i] as u32, left[(i + 1) % n] as u32);
        left.remove(i);
    }
    egui::Shape::mesh(m)
}

// -------------------------------------------------------------------------------- the field

fn detail(app: &mut RustGisApp, ui: &mut Ui, fields: &Arc<Vec<Field>>, t: &Tokens) {
    let Some(f) = fields.iter().find(|f| Some(&f.key) == app.ui.crops.picked.as_ref()) else {
        ui.label(RichText::new(tl!("Pick a field.")).color(t.text_dim));
        return;
    };
    egui::ScrollArea::vertical().id_salt("crops_detail").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(ui.available_width() - 8.0);
        head(app, ui, f, t);
        stage_bar(ui, f, t);
        ui.horizontal(|ui| {
            let page = &mut app.ui.crops.view.page;
            for (p, name) in [(Page::Season, "Season"), (Page::Weather, "Weather"), (Page::Soil, "Soil")] {
                ui.selectable_value(page, p, tl!(name));
            }
        });
        match app.ui.crops.view.page {
            Page::Season => {}
            Page::Weather => {
                super::weatherview::show(app, ui, f, t);
                return details(app, ui, f, t);
            }
            Page::Soil => {
                soil(app, ui, f, t);
                return details(app, ui, f, t);
            }
        }
        let wide = ui.available_width() >= 560.0;
        if wide {
            ui.horizontal_top(|ui| {
                let w = (ui.available_width() * 0.6).floor();
                ui.allocate_ui_with_layout(vec2(w, 268.0), egui::Layout::top_down(egui::Align::Min), |ui| chart(app, ui, f, t));
                ui.add_space(4.0);
                let w = ui.available_width();
                ui.allocate_ui_with_layout(vec2(w, 268.0), egui::Layout::top_down(egui::Align::Min), |ui| picture(app, ui, f, t));
            });
        } else {
            chart(app, ui, f, t);
            picture(app, ui, f, t);
        }
        ui.add_space(2.0);
        details(app, ui, f, t);
    });
}

fn head(app: &mut RustGisApp, ui: &mut Ui, f: &Field, t: &Tokens) {
    let today = crate::plan::today();
    let (last, change, warn) = standing(&app.ui.crops.kept, f, today);
    let mut act = 0;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&f.name).font(crate::theme::semibold(16.0)));
        ui.label(RichText::new(fmt("{n} ha", &[("n", &hectares(f.area_ha))])).color(t.text_dim));
        let reading = app.ui.crops.job.tasks.iter().any(|t| t.key == f.key);
        if ui
            .add_enabled(!reading, egui::Button::new(tl!("Read the Season")))
            .on_hover_text(tl!("Every clear Sentinel-2 image from before sowing until now, or of the past year"))
            .clicked()
        {
            act = 1;
        }
        if ui.button(tl!("Show on the Map")).clicked() {
            act = 2;
        }
        let any = app.ui.crops.kept.readings.contains_key(&f.key);
        if !any {
            ui.add_enabled(false, egui::Button::new(tl!("Send to ▾")));
        } else {
            ui.menu_button(tl!("Send to ▾"), |ui| {
                let name = INDICES[app.ui.crops.kept.index].name;
                let (heads, rows) = super::table(&app.ui.crops.kept, f);
                let title = format!("{name}, {}", f.name);
                let chart = json!({
                    "kind": "line", "x": "Date", "y": name, "title": title,
                    "table": {"name": "Readings", "heads": heads, "rows": rows},
                });
                let mut all = vec![heads];
                all.extend(rows);
                let piece = crate::plotsend::Piece {
                    from: crate::tablemap::From::Sheet(String::new()),
                    title,
                    caption: tl!("Means over the field from Sentinel-2 images, clouds left out.").to_string(),
                    chart: Some(chart),
                    tables: vec![(f.name.clone(), all)],
                };
                crate::plotsend::buttons(app, ui, &|| piece.clone());
            });
        }
    });
    match act {
        1 => super::read_season(app, f),
        2 => super::to_field(app, f),
        _ => {}
    }
    let Some((d, v)) = last else {
        ui.label(RichText::new(tl!("Not read yet: Check All, or Read the Season.")).color(t.text_dim));
        return;
    };
    ui.horizontal_wrapped(|ui| {
        let c = ink(INDICES[0].colour(v));
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter().rect_filled(r, 3.0, c);
        ui.label(RichText::new(format!("NDVI {v:.2}")).strong());
        if let Some(n) = change {
            ui.label(RichText::new(format!("{n:+.2}")).color(if n < 0.0 { t.red } else { t.green }));
        }
        ui.label(RichText::new(said(d)).color(t.text_dim));
        let words = match v {
            v if v >= 0.8 => "Very dense: peak growth.",
            v if v >= 0.6 => "Dense, healthy vegetation.",
            v if v >= 0.4 => "Moderate: the crop is developing.",
            v if v >= 0.2 => "Sparse: early growth, or a stressed crop.",
            _ => "Bare soil, water or a very young crop.",
        };
        ui.label(tl!(words));
        let reading = app.ui.crops.kept.readings.get(&f.key).and_then(|k| k.get(&civil(d)));
        if let Some(spread) = reading.and_then(|r| Some(r.high.first().copied()?? - r.low.first().copied()??)) {
            let words = match spread {
                s if s > 0.3 => "Uneven: look at the low parts in the picture.",
                s if s > 0.15 => "Some parts differ.",
                _ => "Even over the field.",
            };
            ui.label(RichText::new(tl!(words)).color(t.text_dim));
        }
        if warn {
            ui.label(
                RichText::new(tl!("⚠ It fell since the image before: look at the photo for thin cloud, then at the field.")).color(t.amber),
            );
        }
    });
}

/// The crop's stages from sowing to harvest, today marked.
fn stage_bar(ui: &mut Ui, f: &Field, t: &Tokens) {
    let today = crate::plan::today();
    let Some(s) = f.stage(today) else {
        if f.kind.is_none_or(|c| c.days > 0) {
            ui.label(
                RichText::new(tl!("Give the crop and its sowing date under Details to see the growth stage.")).small().color(t.text_dim),
            );
        }
        return;
    };
    ui.horizontal_wrapped(|ui| {
        let now = match s.at {
            Some(i) => {
                let day = fmt("day {n} after sowing", &[("n", &s.day.to_string())]);
                format!("{}, {day}", tl_raw!(s.starts[i].0))
            }
            None if s.day < 0 => fmt("Sowing in {n} days", &[("n", &(-s.day).to_string())]),
            None => tl_raw!("The season is over").to_string(),
        };
        ui.label(RichText::new(crate::i18n::display(&now)).strong());
        ui.label(RichText::new(fmt("Harvest about {day}", &[("day", &said(s.harvest))])).color(t.text_dim));
    });
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter_at(r);
    let x = |d: i64| r.left() + r.width() * (d as f32 / s.total.max(1) as f32).clamp(0.0, 1.0);
    let n = s.starts.len();
    let mut tip = None;
    for (i, (name, from)) in s.starts.iter().enumerate() {
        let to = s.starts.get(i + 1).map_or(s.total, |n| n.1);
        let b = Rect::from_x_y_ranges(x(*from)..=(x(to) - 1.0), (r.top() + 3.0)..=(r.bottom() - 3.0));
        let c = ink(INDICES[0].share(0.35 + 0.5 * (1.0 - ((i as f32 / (n - 1).max(1) as f32) - 0.6).abs() / 0.6)));
        p.rect_filled(b, 2.0, if s.at == Some(i) { c } else { c.gamma_multiply(0.45) });
        let g = p.layout_no_wrap(tl!(name).to_string(), FontId::proportional(9.5), if s.at == Some(i) { Color32::BLACK } else { t.text });
        if g.size().x + 4.0 < b.width() {
            p.galley(b.center() - g.size() / 2.0, g, t.text);
        }
        if resp.hover_pos().is_some_and(|q| b.x_range().contains(q.x)) {
            tip = Some(fmt("{stage}: day {a} to {b}", &[("stage", tl_raw!(name)), ("a", &from.to_string()), ("b", &to.to_string())]));
        }
    }
    if (0..=s.total).contains(&s.day) {
        p.line_segment([pos2(x(s.day), r.top()), pos2(x(s.day), r.bottom())], Stroke::new(2.0, t.text));
    }
    if let Some(tip) = tip {
        resp.on_hover_text(tip);
    }
}

// -------------------------------------------------------------------------------- the chart

fn chart(app: &mut RustGisApp, ui: &mut Ui, f: &Field, t: &Tokens) {
    let st = &mut app.ui.crops;
    let (i, today) = (st.kept.index, crate::plan::today());
    let x = &INDICES[i];
    let mut read = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(fmt("{index} through the season", &[("index", x.name)])).strong());
        let r = ui.checkbox(&mut st.kept.last_year, tl!("Last year")).on_hover_text(tl!("The same days a year before, dashed"));
        read = r.changed() && st.kept.last_year;
    });
    let (d0, d1) = super::season(f, today);
    let harvest = f.stage(today).map(|s| s.harvest);
    // The whole season across, what is to come too.
    let d1 = harvest.map_or(d1, |h| (h + 10).max(d1)).max(d0 + 30);
    let points: Vec<(i64, f64, f64, f64)> = st
        .kept
        .readings
        .get(&f.key)
        .into_iter()
        .flatten()
        .filter_map(|(d, r)| {
            let v = r.value(i)?;
            Some((day_of(d)?, v, r.low.get(i).copied().flatten().unwrap_or(v), r.high.get(i).copied().flatten().unwrap_or(v)))
        })
        .collect();
    let now: Vec<_> = points.iter().filter(|q| q.0 >= d0 && q.0 <= d1).copied().collect();
    let before: Vec<_> = points.iter().filter(|q| q.0 + 365 >= d0 && q.0 + 365 <= d1).map(|q| (q.0 + 365, q.1)).collect();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 214.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Season chart")));
    let p = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + vec2(30.0, 6.0), rect.max - vec2(8.0, 18.0));
    let small = FontId::proportional(9.5);
    let (mut lo, mut hi) = (x.range.0.min(0.0), x.range.1);
    for q in &now {
        (lo, hi) = (lo.min(q.2), hi.max(q.3));
    }
    let px = |d: i64| plot.left() + plot.width() * ((d - d0) as f32 / (d1 - d0) as f32);
    let py = |v: f64| plot.bottom() - plot.height() * (((v - lo) / (hi - lo)) as f32).clamp(0.0, 1.0);
    p.rect_filled(plot, 0.0, t.input);
    let step = if hi - lo > 2.0 { 1.0 } else { 0.2 };
    let mut v = (lo / step).ceil() * step;
    while v <= hi + 1e-9 {
        p.line_segment([pos2(plot.left(), py(v)), pos2(plot.right(), py(v))], Stroke::new(0.5, t.border));
        p.text(
            pos2(plot.left() - 4.0, py(v)),
            Align2::RIGHT_CENTER,
            format!("{:.1}", if v.abs() < 1e-6 { 0.0 } else { v }),
            small.clone(),
            t.text_dim,
        );
        v += step;
    }
    let months = month_starts(d0, d1);
    let every = (months.len() as f32 * 26.0 / plot.width()).ceil().max(1.0) as usize;
    for (k, (d, (y, m))) in months.iter().enumerate() {
        p.line_segment([pos2(px(*d), plot.top()), pos2(px(*d), plot.bottom())], Stroke::new(0.5, t.border));
        if k % every == 0 {
            let name = tl!(MONTHS[(*m as usize - 1).min(11)]);
            let name = if *m == 1 || k == 0 { format!("{name} {}", y % 100) } else { name.to_string() };
            let g = p.layout_no_wrap(name, small.clone(), t.text_dim);
            // Not under the month after it, nor cut at the end.
            let next = months.get(k + every).map_or(plot.right(), |n| px(n.0));
            if px(*d) + g.size().x + 4.0 <= next {
                p.galley(pos2(px(*d) + 2.0, plot.bottom() + 3.0), g, t.text_dim);
            }
        }
    }
    for (d, name) in [(f.sowing, "Sowing"), (harvest, "Harvest")] {
        let Some(d) = d.filter(|d| *d >= d0 && *d <= d1) else { continue };
        p.add(egui::Shape::dashed_line(&[pos2(px(d), plot.top()), pos2(px(d), plot.bottom())], Stroke::new(1.2, t.amber), 4.0, 3.0));
        let (at, side) = if px(d) > plot.center().x { (-3.0, Align2::RIGHT_TOP) } else { (3.0, Align2::LEFT_TOP) };
        p.text(pos2(px(d) + at, plot.top() + 2.0), side, tl!(name), small.clone(), t.amber);
    }
    if now.is_empty() && before.is_empty() {
        p.text(plot.center(), Align2::CENTER_CENTER, tl!("Read the Season to draw its curve"), FontId::proportional(12.0), t.text_dim);
    }
    // The tenth and ninetieth of the field, then last year, then the mean.
    let green = ink(INDICES[0].share(0.9));
    let mut m = egui::Mesh::default();
    for (k, q) in now.iter().enumerate() {
        m.colored_vertex(pos2(px(q.0), py(q.2)), green.gamma_multiply(0.18));
        m.colored_vertex(pos2(px(q.0), py(q.3)), green.gamma_multiply(0.18));
        if k > 0 {
            let b = (k as u32) * 2;
            m.add_triangle(b - 2, b - 1, b);
            m.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(egui::Shape::mesh(m));
    if st.kept.last_year && before.len() > 1 {
        let line: Vec<_> = before.iter().map(|q| pos2(px(q.0), py(q.1))).collect();
        p.add(egui::Shape::dashed_line(&line, Stroke::new(1.3, t.text_dim), 5.0, 3.0));
    }
    let line: Vec<_> = now.iter().map(|q| pos2(px(q.0), py(q.1))).collect();
    p.add(egui::Shape::line(line, Stroke::new(1.8, green)));
    let shown = day_of(&st.shown.date);
    for q in &now {
        let on = shown == Some(q.0);
        p.circle(pos2(px(q.0), py(q.1)), if on { 4.5 } else { 2.6 }, ink(x.colour(q.1)), Stroke::new(if on { 2.0 } else { 0.8 }, t.text));
    }
    let near = |at: egui::Pos2| now.iter().min_by(|a, b| (px(a.0) - at.x).abs().total_cmp(&(px(b.0) - at.x).abs())).copied();
    if let Some(q) = resp.hover_pos().filter(|q| plot.contains(*q)).and_then(near) {
        p.line_segment([pos2(px(q.0), plot.top()), pos2(px(q.0), plot.bottom())], Stroke::new(1.0, t.text_dim));
        let mut line = format!("{}\n{} {:.2} ({:.2} – {:.2})", said(q.0), x.name, q.1, q.2, q.3);
        if let Some(s) = f.stage(q.0)
            && let Some(k) = s.at
        {
            line = format!("{line}\n{}", tl_raw!(s.starts[k].0));
        }
        if resp.clicked() {
            st.date = Some(civil(q.0));
        }
        resp.on_hover_text_at_pointer(crate::i18n::display(&line));
    }
    if read {
        super::read_season(app, f);
    }
}

// ------------------------------------------------------------------------------ the picture

fn picture(app: &mut RustGisApp, ui: &mut Ui, f: &Field, t: &Tokens) {
    let st = &mut app.ui.crops;
    let dates: Vec<String> =
        st.kept.readings.get(&f.key).into_iter().flatten().filter(|(_, r)| r.value(0).is_some()).map(|(d, _)| d.clone()).collect();
    let Some(last) = dates.last().cloned() else { return };
    let date = st.date.clone().filter(|d| dates.contains(d)).unwrap_or(last);
    super::want_picture(st, f, &date);
    let at = dates.iter().position(|d| *d == date).unwrap_or(0);
    ui.horizontal(|ui| {
        if ui.add_enabled(at > 0, egui::Button::new("◀").small()).on_hover_text(tl!("The clear image before")).clicked() {
            st.date = dates.get(at.wrapping_sub(1)).cloned();
        }
        ui.label(RichText::new(day_of(&date).map(said).unwrap_or_default()).strong());
        if ui.add_enabled(at + 1 < dates.len(), egui::Button::new("▶").small()).on_hover_text(tl!("The next clear image")).clicked() {
            st.date = dates.get(at + 1).cloned();
        }
        ui.checkbox(&mut st.colour, tl!("Photo")).on_hover_text(tl!("As the eye sees it, instead of the index"));
    });
    let i = st.kept.index;
    let size = vec2(ui.available_width().min(420.0), 190.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 4.0, t.input);
    let Some(pic) = st.shown.picture.clone() else {
        let words = st.shown.failed.clone().unwrap_or_else(|| tl!("Loading the image…").to_string());
        p.text(r.center(), Align2::CENTER_CENTER, crate::theme::clip(&words), FontId::proportional(11.5), t.text_dim);
        return;
    };
    let key = (f.key.clone(), date.clone(), i, st.colour);
    if st.view.drawn.as_ref().is_none_or(|d| d.0 != key) {
        let img = paint(f, &pic, i, st.colour);
        let tex = ui.ctx().load_texture("crops_picture", img, egui::TextureOptions::NEAREST);
        st.view.drawn = Some((key, tex));
    }
    let Some((_, tex)) = &st.view.drawn else { return };
    // To scale on the ground.
    let b = pic.bbox;
    let wide = (b[2] - b[0]) * ((b[1] + b[3]) / 2.0).to_radians().cos().max(0.1);
    let k = (r.width() as f64 / wide).min(r.height() as f64 / (b[3] - b[1]));
    let drawn = Rect::from_center_size(r.center(), vec2((wide * k) as f32, ((b[3] - b[1]) * k) as f32));
    p.image(tex.id(), drawn, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    let place = |q: &[f64; 2]| {
        drawn.min + vec2(((q[0] - b[0]) / (b[2] - b[0])) as f32 * drawn.width(), ((b[3] - q[1]) / (b[3] - b[1])) as f32 * drawn.height())
    };
    for ring in f.rings.iter() {
        p.add(egui::Shape::closed_line(ring.iter().map(place).collect(), Stroke::new(1.6, Color32::from_rgb(255, 213, 74))));
    }
    if let Some(q) = resp.hover_pos().filter(|q| drawn.contains(*q)) {
        let at = [
            b[0] + f64::from((q.x - drawn.left()) / drawn.width()) * (b[2] - b[0]),
            b[3] - f64::from((q.y - drawn.top()) / drawn.height()) * (b[3] - b[1]),
        ];
        let words = pic.at(i, at).map_or_else(|| tl!("Cloud, or no data").to_string(), |v| format!("{} {v:.2}", INDICES[i].name));
        resp.on_hover_text_at_pointer(words);
    }
    legend(ui, i, t);
    let mut put = false;
    ui.horizontal_wrapped(|ui| {
        put = ui.small_button(tl!("Add to the Map")).on_hover_text(tl!("This image of the field as a raster layer")).clicked();
        if let Some((n, own)) = Cells::of(&f.rings).filter(|_| f.area_ha < 2.0).map(|c| c.count()) {
            let words = fmt("{n} pixels, {k} of them whole", &[("n", &n.to_string()), ("k", &own.to_string())]);
            let c = if own < 3 { t.amber } else { t.text_dim };
            ui.label(RichText::new(words).small().color(c))
                .on_hover_text(tl!("A small field has few 10 m pixels of its own; those on its edge mix with the bunds and neighbours."));
        }
    });
    if put {
        super::to_map(app, f);
    }
}

/// The picture's pixels: the index inside the field, or the photo, brighter there.
fn paint(f: &Field, pic: &Picture, i: usize, colour: bool) -> egui::ColorImage {
    let b = pic.bbox;
    // Fine enough that the outline cuts the pixels cleanly.
    let k = (640 / pic.size.0.max(pic.size.1)).clamp(1, 6);
    let (w, h) = (pic.size.0 * k, pic.size.1 * k);
    let mut px = Vec::with_capacity(w * h);
    for r in 0..h {
        for c in 0..w {
            let at = [b[0] + (c as f64 + 0.5) / w as f64 * (b[2] - b[0]), b[3] - (r as f64 + 0.5) / h as f64 * (b[3] - b[1])];
            let within = inside(&f.rings, at[0], at[1]);
            let photo = |dim: f32| pic.colour(at).map_or(Color32::TRANSPARENT, |c| ink(c).gamma_multiply(dim));
            px.push(if colour {
                photo(1.0)
            } else if within {
                pic.at(i, at).map_or(Color32::from_gray(150), |v| ink(INDICES[i].colour(v)))
            } else {
                photo(0.45)
            });
        }
    }
    egui::ColorImage::new([w, h], px)
}

fn legend(ui: &mut Ui, i: usize, t: &Tokens) {
    let x = &INDICES[i];
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 20.0), Sense::hover());
    let p = ui.painter_at(r);
    let bar = Rect::from_min_size(r.min, vec2(r.width(), 7.0));
    let n = 60;
    for k in 0..n {
        let a = bar.left() + bar.width() * k as f32 / n as f32;
        let c = ink(x.share(k as f32 / (n - 1) as f32));
        p.rect_filled(Rect::from_min_max(pos2(a, bar.top()), pos2(a + bar.width() / n as f32 + 0.5, bar.bottom())), 0.0, c);
    }
    for (s, side) in [(0.0, Align2::LEFT_TOP), (0.5, Align2::CENTER_TOP), (1.0, Align2::RIGHT_TOP)] {
        let v = x.range.0 + (x.range.1 - x.range.0) * f64::from(s);
        p.text(pos2(bar.left() + bar.width() * s, bar.bottom() + 1.0), side, format!("{v:.2}"), FontId::proportional(9.0), t.text_dim);
    }
}

// --------------------------------------------------------------------------------- the soil

fn soil(app: &mut RustGisApp, ui: &mut Ui, f: &Field, t: &Tokens) {
    use super::soil::{self as s, HOW};
    let Some(k) = app.ui.crops.kept.soils.get(&f.key).cloned() else {
        if app.ui.crops.soil.busy(&f.key) {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.0));
                ui.label(RichText::new(tl!("Looking up the soil…")).color(t.text_dim));
            });
            return;
        }
        if let Some(e) = &app.ui.crops.soil.failed {
            ui.label(RichText::new(e).color(t.red));
        }
        let much = app.ui.crops.soil.downloads(f);
        ui.horizontal(|ui| {
            if ui.button(tl!("Look Up the Soil")).clicked() {
                app.ui.crops.soil.ask(f);
            }
            if much {
                ui.label(RichText::new(tl!("Downloads 11 MB, for every field at once.")).small().color(t.text_dim));
            }
        });
        return;
    };
    let crop = f.kind.map_or("", |c| s::crop_name(c.id));
    let dim = |text: &str| RichText::new(tl!(text)).color(t.text_dim);
    if !k.kind.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(dim("Soil type"));
            ui.label(RichText::new(&k.kind).strong());
            if let Some((short, long)) = s::kind_means(&k.kind) {
                ui.label(tl!(short)).on_hover_text(tl!(long));
            }
        });
    }
    let wide = ui.available_width() >= 520.0;
    let under = app.ui.crops.view.under && k.under.is_some();
    let g = if under { k.under.unwrap_or(k.top) } else { k.top };
    let figures = |app: &mut RustGisApp, ui: &mut Ui| {
        ui.horizontal(|ui| {
            let u = &mut app.ui.crops.view.under;
            ui.selectable_value(u, false, tl!("0 to 30 cm"));
            if k.under.is_some() {
                ui.selectable_value(u, true, tl!("30 to 60 cm"));
            }
        });
        let one = |v: Option<f64>, d: usize, unit: &str| v.map_or_else(|| "?".to_string(), |v| format!("{v:.d$} {unit}"));
        let rows: [(&str, String, &str); 7] = [
            ("Texture", tl!(s::texture(&g)).to_string(), ""),
            ("Clay, silt, sand", format!("{:.0}, {:.0}, {:.0} %", g.clay, g.silt(), g.sand), ""),
            ("Acidity (pH)", one(g.ph, 1, ""), g.ph.map_or("", s::acidity)),
            ("Organic carbon", one(g.carbon, 1, "g/kg"), g.carbon.map_or("", s::carbon)),
            ("Nitrogen", one(g.nitrogen, 2, "g/kg"), g.nitrogen.map_or("", s::nitrogen)),
            ("Nutrient holding (CEC)", one(g.holding, 1, "cmol/kg"), g.holding.map_or("", s::holding)),
            ("", String::new(), ""),
        ];
        egui::Grid::new("crops_soil").num_columns(3).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
            for (name, v, word) in rows.iter().filter(|r| !r.0.is_empty()) {
                ui.label(dim(name));
                ui.label(RichText::new(v).strong());
                let c = match *word {
                    "Very low" | "Very strongly acid" => t.red,
                    "Low" | "Strongly acid" | "Alkaline" => t.amber,
                    _ => t.text_dim,
                };
                ui.label(RichText::new(if word.is_empty() { "" } else { tl!(*word) }).color(c));
                ui.end_row();
            }
        });
    };
    if wide {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| figures(app, ui));
            ui.add_space(16.0);
            triangle(ui, &k, under, t);
        });
    } else {
        figures(app, ui);
        triangle(ui, &k, under, t);
    }
    let advice = s::advice(&k.top, crop);
    if !advice.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tl!("What to do")).strong());
        for a in advice {
            ui.label(format!("• {}", tl!(a)));
        }
    }
    ui.add_space(4.0);
    ui.label(RichText::new(tl!("Which crops suit it")).strong());
    let all = s::suits(&k.top);
    egui::Grid::new("crops_suits").num_columns(3).spacing(vec2(12.0, 3.0)).show(ui, |ui| {
        for x in &all {
            let name = RichText::new(tl!(x.name));
            ui.label(if x.crop == crop { name.strong() } else { name });
            ui.label(RichText::new(tl!(HOW[x.how])).color([t.green, t.amber, t.red][x.how]));
            let why: Vec<&str> = x.against.iter().map(|w| tl!(*w)).collect();
            ui.label(RichText::new(why.join(", ")).small().color(t.text_dim));
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    let mut again = false;
    ui.horizontal_wrapped(|ui| {
        ui.menu_button(tl!("Send to ▾"), |ui| {
            let mut rows = vec![
                ["Depth", "Texture", "Clay %", "Silt %", "Sand %", "pH", "Carbon g/kg", "Nitrogen g/kg", "CEC cmol/kg"]
                    .map(str::to_string)
                    .to_vec(),
            ];
            for (depth, g) in [("0-30 cm", Some(k.top)), ("30-60 cm", k.under)] {
                let Some(g) = g else { continue };
                let one = |v: Option<f64>, d: usize| v.map_or_else(String::new, |v| format!("{v:.d$}"));
                let texts = [g.clay, g.silt(), g.sand].map(|v| format!("{v:.0}"));
                let mut row = vec![depth.to_string(), s::texture(&g).to_string()];
                row.extend(texts);
                row.extend([one(g.ph, 1), one(g.carbon, 1), one(g.nitrogen, 2), one(g.holding, 1)]);
                rows.push(row);
            }
            let piece = crate::plotsend::Piece {
                from: crate::tablemap::From::Sheet(String::new()),
                title: format!("{}, {}", tl!("Soil"), f.name),
                caption: tl!("Soil figures from SoilGrids 2.0 (ISRIC); soil type from Crocker, 1962.").to_string(),
                chart: None,
                tables: vec![(f.name.clone(), rows)],
            };
            crate::plotsend::buttons(app, ui, &|| piece.clone());
        });
        again = ui.button(tl!("Look Up Again")).clicked();
    });
    ui.label(
        RichText::new(tl!(
            "Modelled at 250 m by SoilGrids 2.0 (ISRIC); type by Crocker, 1962. Test the field's own soil before choosing fertilizer."
        ))
        .small()
        .color(t.text_dim),
    );
    if again {
        app.ui.crops.kept.soils.remove(&f.key);
        app.ui.crops.soil.ask(f);
    }
}

/// The two layers in the texture triangle: clay up, sand to the left, silt to the right.
fn triangle(ui: &mut Ui, k: &super::soil::Soil, under: bool, t: &Tokens) {
    let (r, resp) = ui.allocate_exact_size(vec2(190.0, 156.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Texture triangle")));
    let p = ui.painter_at(r);
    let (left, right, foot) = (r.left() + 24.0, r.right() - 24.0, r.bottom() - 16.0);
    let tall = foot - r.top() - 14.0;
    let at = |clay: f64, silt: f64| pos2(left + (right - left) * ((silt + clay / 2.0) / 100.0) as f32, foot - tall * (clay / 100.0) as f32);
    p.add(egui::Shape::convex_polygon(vec![at(0.0, 0.0), at(0.0, 100.0), at(100.0, 0.0)], t.input, Stroke::new(1.2, t.text_dim)));
    for v in [20.0, 40.0, 60.0, 80.0] {
        let s = Stroke::new(0.5, t.border);
        p.line_segment([at(v, 0.0), at(v, 100.0 - v)], s);
        p.line_segment([at(0.0, v), at(100.0 - v, v)], s);
        p.line_segment([at(0.0, v), at(v, 0.0)], s);
    }
    let small = FontId::proportional(10.0);
    p.text(at(100.0, 0.0) - vec2(0.0, 2.0), Align2::CENTER_BOTTOM, tl!("Clay"), small.clone(), t.text_dim);
    p.text(at(0.0, 0.0) + vec2(0.0, 3.0), Align2::CENTER_TOP, tl!("Sand"), small.clone(), t.text_dim);
    p.text(at(0.0, 100.0) + vec2(0.0, 3.0), Align2::CENTER_TOP, tl!("Silt"), small, t.text_dim);
    for (g, on) in [(k.under.as_ref(), under), (Some(&k.top), !under)] {
        let Some(g) = g else { continue };
        let c = if on { t.accent } else { t.text_dim.gamma_multiply(0.6) };
        p.circle(at(g.clay, g.silt()), if on { 5.0 } else { 3.5 }, c, Stroke::new(1.0, t.text));
    }
}

// ------------------------------------------------------------------------------ the details

/// The field's columns, edited in place: each is set when it is left or Enter is pressed.
fn details(app: &mut RustGisApp, ui: &mut Ui, f: &Field, t: &Tokens) {
    let layer = app.ui.crops.kept.layer.clone();
    let Some(l) = app.session.map().layer_by_name(&layer) else { return };
    let value = |name: &str| {
        let v = l.dataset.field_index(name).map(|c| l.dataset.value(f.row, c)).filter(|v| !v.is_null());
        let v = v.map(|v| v.to_string()).unwrap_or_default();
        if matches!(name, "sowing" | "harvest") { v.chars().take(10).collect() } else { v }
    };
    let kept: Vec<String> = COLUMNS.iter().map(|(n, _)| value(n)).collect();
    let open = f.kind.is_none() || f.sowing.is_none();
    let mut change: Option<(&str, Value)> = None;
    egui::CollapsingHeader::new(tl!("Details")).id_salt("crops_details").default_open(open).show(ui, |ui| {
        let typed = app.ui.crops.view.typed.get_or_insert_with(|| (f.key.clone(), kept.clone()));
        if typed.0 != f.key {
            *typed = (f.key.clone(), kept.clone());
        }
        let columns = if ui.available_width() >= 480.0 { 4 } else { 2 };
        egui::Grid::new("crops_details_grid").num_columns(columns).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
            let heads = ["Name", "Crop", "Variety", "Sowing", "Harvest", "Owner", "Notes", "Area (ha)", "Place"];
            let mut put = 0;
            for (k, (name, _)) in COLUMNS.iter().enumerate() {
                if *name == "area_ha" {
                    continue;
                }
                let head = ui.label(RichText::new(tl!(heads[k])).color(t.text_dim));
                if *name == "crop" {
                    let now = f.kind.map_or_else(|| f.crop.clone(), |c| tl!(c.name).to_string());
                    egui::ComboBox::from_id_salt("crops_crop")
                        .width(150.0)
                        .selected_text(if now.is_empty() { tl!("(choose)").to_string() } else { now })
                        .show_ui(ui, |ui| {
                            for c in &CROPS {
                                if ui.selectable_label(f.kind.is_some_and(|k| k.id == c.id), tl!(c.name)).clicked() {
                                    change = Some(("crop", json!(tl_raw!(c.name))));
                                }
                            }
                        })
                        .response
                        .labelled_by(head.id);
                } else if let (Some(text), Some(was)) = (typed.1.get_mut(k), kept.get(k)) {
                    let date = matches!(*name, "sowing" | "harvest");
                    let id = Id::unique(("crops", *name));
                    let bad = date && !text.trim().is_empty() && day_of(text.trim()).is_none();
                    let hint = if date { "2026-06-15" } else { "" };
                    let mut edit = egui::TextEdit::singleline(text).id(id).desired_width(150.0).hint_text(hint);
                    if bad {
                        edit = edit.text_color(t.red);
                    }
                    let r = ui.add_sized(vec2(158.0, 20.0), edit).labelled_by(head.id);
                    if r.lost_focus() && text.trim() != was.trim() && !bad {
                        let v = text.trim();
                        change = Some((name, if v.is_empty() { Value::Null } else { json!(v) }));
                    } else if !r.has_focus() && !bad {
                        text.clone_from(was);
                    }
                }
                put += 1;
                if put % (columns / 2) == 0 {
                    ui.end_row();
                }
            }
        });
    });
    if let Some((field, v)) = change {
        super::set(app, f.row, field, v);
    }
}
