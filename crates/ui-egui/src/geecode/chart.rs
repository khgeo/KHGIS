//! A script's chart (`ui.Chart`), drawn as the Code Editor's Console shows one: lines, points,
//! columns, bars, areas, a pie or a table, with its axes, legend and the values under the pointer.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::Value;

use crate::theme::Tokens;

struct Series {
    name: String,
    color: Color32,
    kind: String,
    values: Vec<Option<f64>>,
}

/// A chart's horizontal places: numbers (dates in milliseconds too), or words one after another.
enum Across {
    Numbers { at: Vec<f64>, dates: bool },
    Words(Vec<String>),
}

/// A date from milliseconds since 1970: year, month, day.
fn day_of(ms: f64) -> (i64, u32, u32) {
    let days = (ms / 86_400_000.0).floor() as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

pub(super) fn date(ms: f64) -> String {
    let (y, m, d) = day_of(ms);
    format!("{y}-{m:02}-{d:02}")
}

pub(super) fn number(v: f64) -> String {
    let a = v.abs();
    if v == v.trunc() && a < 1e15 {
        return format!("{v:.0}");
    }
    let places = if a >= 1000.0 {
        1
    } else if a >= 10.0 {
        2
    } else if a >= 0.01 {
        4
    } else {
        return format!("{v:.3e}");
    };
    let s = format!("{v:.places$}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Round steps covering `lo` to `hi`, about `n` of them.
fn ticks(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    let span = hi - lo;
    if !(span.is_finite() && span > 0.0) {
        return vec![lo];
    }
    let raw = span / n.max(1) as f64;
    let ten = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= raw).unwrap_or(10.0 * ten);
    let first = (lo / step - 1e-9).ceil() as i64;
    (0..=2 * n as i64 + 2).map(|k| (first + k) as f64 * step).take_while(|v| *v <= hi + step * 1e-6).collect()
}

fn color_of(v: &Value, k: usize) -> Color32 {
    const NAMES: [(&str, [u8; 3]); 12] = [
        ("red", [220, 57, 18]),
        ("blue", [51, 102, 204]),
        ("green", [16, 150, 24]),
        ("orange", [255, 153, 0]),
        ("purple", [153, 0, 153]),
        ("black", [30, 30, 30]),
        ("gray", [128, 128, 128]),
        ("grey", [128, 128, 128]),
        ("yellow", [214, 178, 0]),
        ("brown", [121, 85, 72]),
        ("cyan", [0, 153, 198]),
        ("magenta", [221, 68, 119]),
    ];
    let text = v.as_str().unwrap_or_default().trim();
    let hex = if text.starts_with('#') { text.to_string() } else { format!("#{text}") };
    if let Some(c) = rustgis_engine::map::Rgba::from_hex(&hex) {
        return crate::theme::c32(c);
    }
    let [r, g, b] = NAMES.iter().find(|n| n.0.eq_ignore_ascii_case(text)).map_or(NAMES[k % NAMES.len()].1, |n| n.1);
    Color32::from_rgb(r, g, b)
}

fn read(c: &Value) -> (Across, Vec<Series>) {
    let xs = c["x"].as_array().cloned().unwrap_or_default();
    let across = if c["xKind"] == "text" || xs.iter().any(|x| !x.is_number()) {
        Across::Words(xs.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect())
    } else {
        Across::Numbers { at: xs.iter().filter_map(Value::as_f64).collect(), dates: c["xKind"] == "date" }
    };
    let series = c["series"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(k, s)| Series {
            name: s["name"].as_str().unwrap_or_default().to_string(),
            color: color_of(&s["color"], k),
            kind: s["type"].as_str().unwrap_or_default().to_lowercase(),
            values: s["values"].as_array().into_iter().flatten().map(Value::as_f64).collect(),
        })
        .collect();
    (across, series)
}

fn x_text(a: &Across, i: usize) -> String {
    match a {
        Across::Words(w) => w.get(i).cloned().unwrap_or_default(),
        Across::Numbers { at, dates } => at.get(i).map_or_else(String::new, |v| if *dates { date(*v) } else { number(*v) }),
    }
}

/// The chart's rows as CSV.
pub(super) fn csv(c: &Value) -> String {
    let (across, series) = read(c);
    let q = |t: &str| if t.contains([',', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() };
    let head = c["hTitle"].as_str().filter(|t| !t.is_empty()).unwrap_or(if c["xKind"] == "date" { "date" } else { "x" });
    let mut out = std::iter::once(q(head)).chain(series.iter().map(|s| q(&s.name))).collect::<Vec<_>>().join(",");
    let n = match &across {
        Across::Words(w) => w.len(),
        Across::Numbers { at, .. } => at.len(),
    };
    for i in 0..n {
        out.push('\n');
        out.push_str(&q(&x_text(&across, i)));
        for s in &series {
            out.push(',');
            if let Some(v) = s.values.get(i).copied().flatten() {
                out.push_str(&v.to_string());
            }
        }
    }
    out
}

/// Draws chart `c` as wide as the pane.
pub(super) fn show(ui: &mut Ui, c: &Value, t: &Tokens) {
    if let Some(e) = c["error"].as_str() {
        ui.colored_label(t.red, e);
        return;
    }
    if c["wait"] == true {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(egui::RichText::new(tl!("Earth Engine is computing the chart…")).color(t.text_dim));
        });
        return;
    }
    let (across, series) = read(c);
    let n = match &across {
        Across::Words(w) => w.len(),
        Across::Numbers { at, .. } => at.len(),
    };
    if let Some(title) = c["title"].as_str().filter(|x| !x.is_empty()) {
        ui.label(egui::RichText::new(title).strong());
    }
    if n == 0 || series.iter().all(|s| s.values.iter().all(Option::is_none)) {
        ui.label(egui::RichText::new(tl!("The chart has no values.")).color(t.text_dim));
        return;
    }
    let kind = c["type"].as_str().unwrap_or("LineChart").to_lowercase();
    if kind.contains("table") {
        table(ui, c, &across, &series, n);
        return;
    }
    if kind.contains("pie") {
        pie(ui, &across, series.first(), t);
        return;
    }
    legend(ui, &series, t);
    if kind == "barchart" {
        bars(ui, &across, &series, n, t);
        return;
    }
    plot(ui, c, &kind, &across, &series, n, t);
}

fn legend(ui: &mut Ui, series: &[Series], t: &Tokens) {
    if series.len() < 2 && series.first().is_none_or(|s| s.name.is_empty()) {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
        for s in series.iter().take(40) {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().rect_filled(r.shrink(1.0), 2.0, s.color);
            ui.label(egui::RichText::new(&s.name).small().color(t.text_dim));
        }
    });
}

fn table(ui: &mut Ui, c: &Value, across: &Across, series: &[Series], n: usize) {
    egui::ScrollArea::both().id_salt(("gee_chart_table", c["title"].as_str().unwrap_or_default().to_string())).max_height(260.0).show(
        ui,
        |ui| {
            egui::Grid::new(ui.scope_id().with("grid")).striped(true).spacing(vec2(14.0, 3.0)).show(ui, |ui| {
                ui.label("");
                for s in series {
                    ui.strong(&s.name);
                }
                ui.end_row();
                for i in 0..n.min(500) {
                    ui.label(x_text(across, i));
                    for s in series {
                        ui.label(s.values.get(i).copied().flatten().map(number).unwrap_or_default());
                    }
                    ui.end_row();
                }
            });
        },
    );
}

fn pie(ui: &mut Ui, across: &Across, s: Option<&Series>, t: &Tokens) {
    let Some(s) = s else { return };
    let parts: Vec<(String, f64)> =
        s.values.iter().enumerate().filter_map(|(i, v)| v.filter(|v| *v > 0.0).map(|v| (x_text(across, i), v))).collect();
    let sum: f64 = parts.iter().map(|p| p.1).sum();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(170.0), 170.0), Sense::hover());
    let (mid, rad) = (r.center(), r.width().min(r.height()) / 2.0 - 4.0);
    let mut at = -std::f64::consts::FRAC_PI_2;
    for (k, (_, v)) in parts.iter().enumerate() {
        let turn = v / sum * std::f64::consts::TAU;
        // Thin wedges, each convex.
        let steps = (turn / 0.1).ceil().max(1.0) as usize;
        for i in 0..steps {
            let edge = |j: usize| {
                let a = at + turn * j as f64 / steps as f64;
                mid + vec2(a.cos() as f32, a.sin() as f32) * rad
            };
            ui.painter().add(egui::Shape::convex_polygon(vec![mid, edge(i), edge(i + 1)], color_of(&Value::Null, k), Stroke::NONE));
        }
        at += turn;
    }
    for (k, (name, v)) in parts.iter().enumerate() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().rect_filled(r.shrink(1.0), 2.0, color_of(&Value::Null, k));
            ui.label(egui::RichText::new(format!("{name}: {} ({:.1} %)", number(*v), v / sum * 100.0)).small().color(t.text_dim));
        });
    }
}

/// Bars lying down, a row for each word.
fn bars(ui: &mut Ui, across: &Across, series: &[Series], n: usize, t: &Tokens) {
    let top = series.iter().flat_map(|s| s.values.iter().flatten()).fold(0.0f64, |a, v| a.max(v.abs())).max(1e-12);
    egui::Grid::new(ui.scope_id().with("gee_bars")).num_columns(2).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
        for i in 0..n.min(200) {
            ui.label(egui::RichText::new(x_text(across, i)).small());
            ui.vertical(|ui| {
                for s in series {
                    let Some(v) = s.values.get(i).copied().flatten() else { continue };
                    let (r, _) = ui.allocate_exact_size(vec2((ui.available_width() - 6.0).max(60.0), 12.0), Sense::hover());
                    let wide = ((r.width() - 56.0) * (v.abs() / top) as f32).max(1.0);
                    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(wide, 11.0)), 1.0, s.color);
                    ui.painter().text(
                        r.min + vec2(wide + 4.0, 5.5),
                        Align2::LEFT_CENTER,
                        number(v),
                        FontId::proportional(10.0),
                        t.text_dim,
                    );
                }
            });
            ui.end_row();
        }
    });
}

fn plot(ui: &mut Ui, c: &Value, kind: &str, across: &Across, series: &[Series], n: usize, t: &Tokens) {
    let columns = kind.contains("column") || kind.contains("histogram");
    let area = kind.contains("area");
    let points = kind.contains("scatter");
    let stacked = c["stacked"] == true && (columns || area);
    let sum_at = |i: usize, upto: usize| -> f64 { series.iter().take(upto).filter_map(|s| s.values.get(i).copied().flatten()).sum() };
    let all = || series.iter().flat_map(|s| s.values.iter().flatten().copied());
    let (mut lo, mut hi) = all().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    if stacked {
        hi = (0..n).map(|i| sum_at(i, series.len())).fold(hi, f64::max);
    }
    if columns || area {
        (lo, hi) = (lo.min(0.0), hi.max(0.0));
    } else {
        let room = ((hi - lo) * 0.06).max(hi.abs() * 1e-6).max(1e-12);
        (lo, hi) = (lo - room, hi + room);
    }
    lo = c["vMin"].as_f64().unwrap_or(lo);
    hi = c["vMax"].as_f64().unwrap_or(hi);
    if hi <= lo {
        hi = lo + 1.0;
    }
    let font = FontId::proportional(10.0);
    let ups = ticks(lo, hi, 5);
    let names: Vec<String> = ups.iter().map(|v| number(*v)).collect();
    let wide = names.iter().map(|s| s.chars().count()).max().unwrap_or(1) as f32 * 6.0 + 8.0;
    let v_title = c["vTitle"].as_str().filter(|x| !x.is_empty());
    let h_title = c["hTitle"].as_str().filter(|x| !x.is_empty());
    if let Some(v) = v_title {
        ui.label(egui::RichText::new(v).small().color(t.text_dim));
    }
    let tall = if h_title.is_some() { 204.0 } else { 190.0 };
    let (whole, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(160.0), tall), Sense::hover());
    let r = Rect::from_min_max(whole.min + vec2(wide, 6.0), whole.max - vec2(8.0, if h_title.is_some() { 34.0 } else { 20.0 }));
    let p = ui.painter();
    let y = |v: f64| r.bottom() - ((v - lo) / (hi - lo)) as f32 * r.height();
    for (v, name) in ups.iter().zip(&names) {
        p.line_segment([pos2(r.left(), y(*v)), pos2(r.right(), y(*v))], Stroke::new(1.0, t.border.gamma_multiply(0.7)));
        p.text(pos2(r.left() - 5.0, y(*v)), Align2::RIGHT_CENTER, name, font.clone(), t.text_dim);
    }
    // Where each value stands across, and how wide a column there may be.
    let slot = r.width() / n.max(1) as f32;
    let (xs, step): (Vec<f32>, f32) = match across {
        Across::Words(_) => ((0..n).map(|i| r.left() + slot * (i as f32 + 0.5)).collect(), slot),
        Across::Numbers { at, .. } => {
            let (a, b) = at.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            let least = at.windows(2).map(|w| (w[1] - w[0]).abs()).filter(|d| *d > 0.0).fold(f64::MAX, f64::min);
            let least = if least == f64::MAX { 1.0 } else { least };
            let pad = if columns { least / 2.0 } else { (b - a) * 0.02 };
            let (a, b) = if b > a { (a - pad, b + pad) } else { (a - 1.0, b + 1.0) };
            let place = |v: f64| r.left() + ((v - a) / (b - a)) as f32 * r.width();
            (at.iter().map(|v| place(*v)).collect(), (least / (b - a)) as f32 * r.width())
        }
    };
    // The names across, as many as fit.
    match across {
        Across::Numbers { at, dates: false } if at.len() > 1 && !(columns && n <= 14) => {
            let (a, b) = (at.iter().copied().fold(f64::MAX, f64::min), at.iter().copied().fold(f64::MIN, f64::max));
            let (x0, x1) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
            for v in ticks(a, b, (r.width() / 60.0).max(2.0) as usize) {
                let x = x0 + ((v - a) / (b - a).max(1e-300)) as f32 * (x1 - x0);
                p.text(pos2(x, r.bottom() + 4.0), Align2::CENTER_TOP, number(v), font.clone(), t.text_dim);
            }
        }
        _ => {
            let room = match across {
                Across::Words(w) => (w.iter().map(|x| x.chars().count()).max().unwrap_or(1).min(14) as f32 * 5.6 + 8.0).max(24.0),
                Across::Numbers { dates: true, .. } => 62.0,
                Across::Numbers { .. } => 30.0,
            };
            let mut past = f32::MIN;
            for (i, x) in xs.iter().enumerate() {
                if *x < past || *x - room / 2.0 < whole.left() || *x + room / 2.0 > whole.right() + 12.0 {
                    continue;
                }
                let mut name = x_text(across, i);
                if name.chars().count() > 14 {
                    name = name.chars().take(13).chain(['…']).collect();
                }
                p.text(pos2(*x, r.bottom() + 4.0), Align2::CENTER_TOP, name, font.clone(), t.text_dim);
                past = *x + room;
            }
        }
    }
    if let Some(h) = h_title {
        p.text(pos2(r.center().x, whole.bottom()), Align2::CENTER_BOTTOM, h, font.clone(), t.text_dim);
    }
    let p = p.with_clip_rect(r.expand(3.0));
    let zero = y(0.0f64.clamp(lo, hi));
    let grouped: Vec<usize> = (0..series.len()).filter(|k| columns && !matches!(series[*k].kind.as_str(), "line" | "scatter")).collect();
    for (k, s) in series.iter().enumerate() {
        let base = |i: usize| if stacked { sum_at(i, k) } else { 0.0 };
        if let Some(turn) = grouped.iter().position(|g| *g == k) {
            let full = (step * if kind.contains("histogram") { 1.0 } else { 0.76 }).max(1.0);
            let one = if stacked { full } else { (full / grouped.len() as f32).max(0.8) };
            for (i, v) in s.values.iter().enumerate() {
                let (Some(v), Some(x)) = (v, xs.get(i)) else { continue };
                let left = x - full / 2.0 + if stacked { 0.0 } else { one * turn as f32 };
                let (top, foot) = if stacked { (y(base(i) + v), y(base(i))) } else { (y(*v), zero) };
                p.rect_filled(Rect::from_two_pos(pos2(left, foot), pos2(left + (one - 0.5).max(0.8), top)), 0.0, s.color);
            }
            continue;
        }
        let at = |i: usize| -> Option<Pos2> { Some(pos2(*xs.get(i)?, y(s.values.get(i).copied().flatten()? + base(i)))) };
        if area {
            for i in 1..n {
                if let (Some(a), Some(b)) = (at(i - 1), at(i)) {
                    let (fa, fb) = if stacked { (y(base(i - 1)), y(base(i))) } else { (zero, zero) };
                    p.add(egui::Shape::convex_polygon(
                        vec![a, b, pos2(b.x, fb), pos2(a.x, fa)],
                        s.color.gamma_multiply(0.35),
                        Stroke::NONE,
                    ));
                }
            }
        }
        let width = c["lineWidth"].as_f64().map_or(if points { 0.0 } else { 1.6 }, |v| v.clamp(0.0, 8.0)) as f32;
        let dot = c["pointSize"].as_f64().map_or(if points { 5.0 } else { 0.0 }, |v| v.clamp(0.0, 20.0)) as f32;
        // Joined over values missing, as the Code Editor joins them.
        if width > 0.0 {
            let line: Vec<Pos2> = (0..n).filter_map(at).collect();
            p.add(egui::Shape::line(line, Stroke::new(width, s.color)));
        }
        if dot > 0.0 {
            for q in (0..n).filter_map(at) {
                p.circle_filled(q, dot / 2.0, s.color);
            }
        }
    }
    // The values nearest the pointer.
    if let Some(q) = resp.hover_pos()
        && let Some(i) = (0..xs.len()).min_by(|a, b| (xs[*a] - q.x).abs().total_cmp(&(xs[*b] - q.x).abs()))
    {
        p.line_segment([pos2(xs[i], r.top()), pos2(xs[i], r.bottom())], Stroke::new(1.0, t.text_dim.gamma_multiply(0.6)));
        resp.on_hover_ui_at_pointer(|ui| {
            ui.label(egui::RichText::new(x_text(across, i)).strong());
            for s in series.iter().take(24) {
                if let Some(v) = s.values.get(i).copied().flatten() {
                    ui.label(egui::RichText::new(format!("{}: {}", s.name, number(v))).color(s.color));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dates_steps_and_csv_read_as_they_should() {
        assert_eq!(date(0.0), "1970-01-01");
        assert_eq!(date(1_735_689_600_000.0), "2025-01-01");
        assert_eq!(date(1_709_164_800_000.0), "2024-02-29");
        assert_eq!(ticks(0.0, 1.0, 5), vec![0.0, 0.2, 0.4, 0.6000000000000001, 0.8, 1.0]);
        assert_eq!((number(0.25), number(12.0), number(1234.56)), ("0.25".to_string(), "12".to_string(), "1234.6".to_string()));
        let c = json!({"xKind": "date", "x": [0, 86_400_000], "series": [{"name": "a, b", "values": [1.5, null]}]});
        assert_eq!(csv(&c), "date,\"a, b\"\n1970-01-01,1.5\n1970-01-02,");
    }
}
