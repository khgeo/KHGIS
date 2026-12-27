//! A field's weather as Crop Monitor shows it: today, the week past and to come, what to watch, and
//! the days since sowing.

use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use super::Field;
use super::view::said;
use super::weather::{BASE, Note, Weather};
use crate::RustGisApp;
use crate::i18n::fmt;
use crate::rssignal::{MONTHS, civil, month_starts};
use crate::theme::Tokens;

const RAIN: Color32 = Color32::from_rgb(58, 134, 214);
const HIGH: Color32 = Color32::from_rgb(222, 92, 46);
const LOW: Color32 = Color32::from_rgb(64, 160, 170);

pub(super) fn show(app: &mut RustGisApp, ui: &mut Ui, f: &Field, t: &Tokens) {
    let today = crate::plan::today();
    let w = super::weather_of(&mut app.ui.crops, f, today);
    let key = w.key.clone();
    let Some(w) = w.got.clone() else {
        let failed = w.failed.clone();
        ui.horizontal(|ui| match failed {
            Some(e) => {
                ui.label(RichText::new(fmt("The weather could not be read: {error}", &[("error", &e)])).color(t.red));
                if ui.button(tl!("Try Again")).clicked() {
                    app.ui.crops.weather.retain(|w| w.key != key);
                }
            }
            None => {
                ui.add(egui::Spinner::new().size(12.0));
                ui.label(RichText::new(tl!("Reading the weather…")).color(t.text_dim));
            }
        });
        return;
    };
    figures(ui, &w, today, t);
    for n in w.notes(today) {
        let (line, c) = note(&n, t);
        ui.label(RichText::new(line).color(c));
    }
    ui.add_space(2.0);
    week(ui, &w, today, t);
    ui.add_space(4.0);
    let from = key.1;
    let since = f.sowing == Some(from);
    // A crop harvested has had its weather.
    let to = f.stage(today).filter(|_| since).map_or(today, |s| s.harvest.min(today));
    let s = w.sum(from, to);
    let n = |v: f64| format!("{v:.0}");
    ui.horizontal_wrapped(|ui| {
        let head = match since {
            true if to < today => "From sowing to harvest, {date} to {end}",
            true => "Since sowing, {date}",
            false => "Since {date}",
        };
        ui.label(RichText::new(fmt(head, &[("date", &said(from)), ("end", &said(to))])).strong());
        let line = fmt(
            "{rain} mm of rain, {thirst} mm used by a reference crop, {growth} degree days over {base} °C",
            &[("rain", &n(s.rain)), ("thirst", &n(s.thirst)), ("growth", &n(s.growth)), ("base", &n(BASE))],
        );
        ui.label(line)
            .on_hover_text(tl!("Degree days add up each day's warmth: a crop's stages follow them more closely than the calendar"));
    });
    chart(ui, &w, from, today, t);
    ui.horizontal_wrapped(|ui| {
        ui.menu_button(tl!("Send to ▾"), |ui| {
            let heads = ["Date", "Rain mm", "High °C", "Low °C", "Reference use mm"].map(str::to_string).to_vec();
            let one = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.1}"));
            let rows: Vec<Vec<String>> =
                w.days.iter().map(|d| vec![civil(d.day), one(d.rain), one(d.high), one(d.low), one(d.thirst)]).collect();
            let title = format!("{}, {}", tl!("Weather"), f.name);
            let chart = json!({
                "kind": "bar", "x": "Date", "y": "Rain mm", "title": title,
                "table": {"name": "Weather", "heads": heads, "rows": rows},
            });
            let mut all = vec![heads];
            all.extend(rows);
            let piece = crate::plotsend::Piece {
                from: crate::tablemap::From::Sheet(String::new()),
                title,
                caption: fmt("Daily weather from Open-Meteo; the days from {date} are a forecast.", &[("date", &said(today))]),
                chart: Some(chart),
                tables: vec![(f.name.clone(), all)],
            };
            crate::plotsend::buttons(app, ui, &|| piece.clone());
        });
        ui.label(
            RichText::new(tl!("Weather by Open-Meteo, from weather models and ERA5, for about 10 km around.")).small().color(t.text_dim),
        );
    });
}

fn figures(ui: &mut Ui, w: &Weather, today: i64, t: &Tokens) {
    let deg = |v: Option<f64>| v.map_or_else(|| "?".to_string(), |v| format!("{v:.0}°"));
    let now = w.on(today).copied().unwrap_or_default();
    let mm = |v: f64| format!("{v:.0} mm");
    let next = w.sum(today, today + 6);
    let wet = w.moisture.iter().find(|m| m.0 == today).map(|m| format!("{:.0} %", m.1 * 100.0));
    let all = [
        ("Today", format!("{} / {}", deg(now.high), deg(now.low)), ""),
        ("Rain, last 7 days", mm(w.sum(today - 7, today - 1).rain), ""),
        ("Rain, next 7 days", mm(next.rain), ""),
        ("Water use, next 7 days", mm(next.thirst), "What a well-watered reference crop would use; more than the rain means drying ground"),
        ("Soil moisture", wet.unwrap_or_else(|| "?".to_string()), "Water by volume, 3 to 9 cm down, modelled"),
    ];
    ui.horizontal_wrapped(|ui| {
        for (name, v, tip) in all {
            // Measured first, so a box that doesn't fit goes to the next row whole.
            let name = tl!(name);
            let head = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(10.0), t.text_dim);
            let body = ui.painter().layout_no_wrap(v, crate::theme::semibold(14.0), t.text);
            let size = vec2(head.size().x.max(body.size().x) + 16.0, head.size().y + body.size().y + 8.0);
            let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
            let p = ui.painter();
            p.rect_filled(r, 5.0, t.input);
            let below = head.size().y;
            p.galley(r.min + vec2(8.0, 4.0), head, t.text_dim);
            p.galley(r.min + vec2(8.0, 4.0 + below), body, t.text);
            if !tip.is_empty() {
                resp.on_hover_text(tl!(tip));
            }
        }
    });
}

fn note(n: &Note, t: &Tokens) -> (String, Color32) {
    match n {
        Note::Heavy { day, mm } => (
            fmt(
                "⚠ Heavy rain on {date}, about {mm} mm: clear the drains and hold back fertilizer.",
                &[("date", &said(*day)), ("mm", &format!("{mm:.0}"))],
            ),
            t.amber,
        ),
        Note::Heat { days, most } => (
            fmt(
                "⚠ Hot days in the week to come: {n}, up to {most} °C. Heat harms rice most at flowering.",
                &[("n", &days.to_string()), ("most", &format!("{most:.0}"))],
            ),
            t.amber,
        ),
        Note::Dry => (tl!("⚠ Dry spell: almost no rain for ten days and none coming. Think of irrigation.").to_string(), t.amber),
        Note::Spray(days) => {
            let days: Vec<String> = days.iter().map(|d| said(*d)).collect();
            (fmt("Dry days for spraying or fertilizer: {dates}", &[("dates", &days.join(", "))]), t.text_dim)
        }
        Note::Calm => (tl!("Nothing to watch for in the week to come.").to_string(), t.text_dim),
    }
}

/// The week to come, a box a day: the day, its warmest and coolest, and its rain as a blue bar.
fn week(ui: &mut Ui, w: &Weather, today: i64, t: &Tokens) {
    let gap = 4.0;
    let each = ((ui.available_width() - gap * 6.0) / 7.0).clamp(40.0, 92.0);
    let (r, resp) = ui.allocate_exact_size(vec2(each * 7.0 + gap * 6.0, 66.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("The week to come")));
    let p = ui.painter_at(r);
    for k in 0..7 {
        let day = today + k;
        let b = Rect::from_min_size(r.min + vec2((each + gap) * k as f32, 0.0), vec2(each, r.height()));
        p.rect_filled(b, 4.0, t.input);
        let Some(d) = w.on(day) else { continue };
        let rain = d.rain.unwrap_or(0.0);
        // 50 mm fills the box.
        let share = ((rain / 50.0) as f32).clamp(0.0, 1.0).sqrt();
        p.rect_filled(b.with_min_y(b.bottom() - b.height() * share), 4.0, RAIN.gamma_multiply(0.28));
        let c = b.center_top();
        let date = said(day);
        let short = date.rsplit_once(' ').map_or(date.as_str(), |s| s.0);
        p.text(c + vec2(0.0, 5.0), Align2::CENTER_TOP, short, FontId::proportional(10.0), t.text_dim);
        let deg = |v: Option<f64>| v.map_or_else(|| "?".to_string(), |v| format!("{v:.0}°"));
        let (between, size) = if each < 62.0 { ("/", 10.0) } else { (" / ", 12.0) };
        let warm = format!("{}{between}{}", deg(d.high), deg(d.low));
        p.text(c + vec2(0.0, 19.0), Align2::CENTER_TOP, warm, FontId::proportional(size), t.text);
        let words = if rain < 0.5 { "0 mm".to_string() } else { format!("{rain:.0} mm") };
        p.text(c + vec2(0.0, 42.0), Align2::CENTER_TOP, words, FontId::proportional(12.0), if rain < 0.5 { t.text_dim } else { RAIN });
    }
}

/// Rain as bars, the warmest and coolest of each day as lines; the forecast shaded.
fn chart(ui: &mut Ui, w: &Weather, from: i64, today: i64, t: &Tokens) {
    let days: Vec<_> = w.days.iter().filter(|d| d.day >= from.min(today - 30)).collect();
    let (Some(first), Some(last)) = (days.first(), days.last()) else { return };
    let (d0, d1) = (first.day, last.day + 1);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Weather chart")));
    let p = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + vec2(28.0, 18.0), rect.max - vec2(34.0, 18.0));
    let small = FontId::proportional(9.5);
    p.rect_filled(plot, 0.0, t.input);
    let px = |d: f64| plot.left() + plot.width() * ((d - d0 as f64) / (d1 - d0) as f64) as f32;
    p.rect_filled(plot.with_min_x(px(today as f64)), 0.0, t.text_dim.gamma_multiply(0.12));
    // Rain on the right, to a round top; warmth on the left.
    let most = days.iter().filter_map(|d| d.rain).fold(20.0f64, f64::max);
    let step = [5.0, 10.0, 20.0, 50.0, 100.0, 200.0].into_iter().find(|s| most / s <= 5.0).unwrap_or(500.0);
    let top = (most / step).ceil() * step;
    let ry = |v: f64| plot.bottom() - plot.height() * (v / top) as f32;
    let (lo, hi) =
        days.iter().flat_map(|d| [d.high, d.low]).flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let (lo, hi) = if lo.is_finite() { ((lo / 5.0).floor() * 5.0, ((hi + 0.5) / 5.0).ceil() * 5.0) } else { (15.0, 40.0) };
    let ty = |v: f64| plot.bottom() - plot.height() * ((v - lo) / (hi - lo).max(1.0)) as f32;
    let mut v = 0.0;
    while v <= top {
        p.text(pos2(plot.right() + 4.0, ry(v)), Align2::LEFT_CENTER, format!("{v:.0}"), small.clone(), RAIN);
        v += step;
    }
    let mut v = lo;
    while v <= hi {
        p.line_segment([pos2(plot.left(), ty(v)), pos2(plot.right(), ty(v))], Stroke::new(0.5, t.border));
        p.text(pos2(plot.left() - 4.0, ty(v)), Align2::RIGHT_CENTER, format!("{v:.0}"), small.clone(), t.text_dim);
        v += 5.0;
    }
    let wide = (plot.width() / (d1 - d0) as f32 * 0.8).max(1.0);
    for d in &days {
        if let Some(v) = d.rain.filter(|v| *v > 0.0) {
            let x = px(d.day as f64 + 0.5);
            p.rect_filled(
                Rect::from_min_max(pos2(x - wide / 2.0, ry(v)), pos2(x + wide / 2.0, plot.bottom())),
                0.0,
                RAIN.gamma_multiply(0.75),
            );
        }
    }
    for (c, of) in [(HIGH, 0), (LOW, 1)] {
        let line: Vec<_> = days.iter().filter_map(|d| Some(pos2(px(d.day as f64 + 0.5), ty([d.high, d.low][of]?)))).collect();
        p.add(egui::Shape::line(line, Stroke::new(1.5, c)));
    }
    let months = month_starts(d0, d1);
    for (d, (y, m)) in &months {
        p.line_segment([pos2(px(*d as f64), plot.top()), pos2(px(*d as f64), plot.bottom())], Stroke::new(0.5, t.border));
        let name = tl!(MONTHS[(*m as usize - 1).min(11)]);
        let name = if *m == 1 { format!("{name} {}", y % 100) } else { name.to_string() };
        if px(*d as f64) + 30.0 < plot.right() {
            p.text(pos2(px(*d as f64) + 2.0, plot.bottom() + 3.0), Align2::LEFT_TOP, name, small.clone(), t.text_dim);
        }
    }
    // What is what, over the plot.
    let mut x = plot.left();
    for (c, name) in [(HIGH, "Warmest °C"), (LOW, "Coolest °C"), (RAIN, "Rain mm")] {
        p.rect_filled(Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(9.0, 9.0)), 2.0, c);
        x = p.text(pos2(x + 12.0, rect.top() + 8.5), Align2::LEFT_CENTER, tl!(name), FontId::proportional(10.5), t.text_dim).right() + 12.0;
    }
    let shaded = p.layout_no_wrap(tl!("Shaded: forecast").to_string(), FontId::proportional(10.5), t.text_dim);
    let from = plot.right() - shaded.size().x;
    if from > x {
        p.galley(pos2(from, rect.top() + 8.5 - shaded.size().y / 2.0), shaded, t.text_dim);
    }
    if let Some(q) = resp.hover_pos().filter(|q| plot.contains(*q)) {
        let at = d0 + ((q.x - plot.left()) / plot.width() * (d1 - d0) as f32) as i64;
        if let Some(d) = days.iter().find(|d| d.day == at) {
            let x = px(at as f64 + 0.5);
            p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0, t.text_dim));
            let one = |v: Option<f64>| v.map_or_else(|| "?".to_string(), |v| format!("{v:.1}"));
            resp.on_hover_text_at_pointer(format!("{}\n{} / {} °C\n{} mm", said(at), one(d.high), one(d.low), one(d.rain)));
        }
    }
}
