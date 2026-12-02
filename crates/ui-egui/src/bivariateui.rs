//! Layer Styling's Bivariate Colors (ArcGIS Pro's bivariate color symbology): the two fields, the
//! classes along each, the method and the colour scheme, the square of colours as the legend
//! draws it, and a button putting that legend on a layout.

use egui::{CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::cmd::bivariate::{self, Bivariate};
use rustgis_engine::map::{Layer, Renderer};
use serde_json::json;

use crate::RustGisApp;
use crate::theme::Tokens;

/// The Bivariate Colors a layer is drawn in, if it is.
pub(crate) fn of(l: &Layer) -> Option<Bivariate> {
    match &l.renderer {
        Renderer::Unique { expression: Some(e), classes, .. } => bivariate::read(e, classes.len()),
        _ => None,
    }
}

const METHODS: [(&str, &str); 3] =
    [("quantile", "Quantile"), ("equalInterval", "Equal Interval"), ("naturalBreaks", "Natural Breaks (Jenks)")];

/// Restyles the layer with one setting changed.
fn apply(app: &mut RustGisApp, l: &Layer, b: &Bivariate) {
    let q = json!({"layer": l.id, "field1": b.field1, "field2": b.field2, "classes": b.classes, "method": b.method, "palette": b.palette});
    if let Err(e) = app.run("layer.bivariate", q) {
        app.session.notify(e, true);
    }
}

/// Picks Bivariate Colors for a layer: on its first two numeric fields.
pub(crate) fn start(app: &mut RustGisApp, l: &Layer) {
    let numeric: Vec<&str> = l.dataset.fields.iter().filter(|f| f.ty.is_numeric()).map(|f| f.name.as_str()).collect();
    match numeric.as_slice() {
        [a, b, ..] => {
            let r = app.run("layer.bivariate", json!({"layer": l.id, "field1": a, "field2": b}));
            if let Err(e) = r {
                app.session.notify(e, true);
            }
        }
        _ => app.session.notify(tl!("Bivariate Colors needs two numeric fields").to_string(), true),
    }
}

/// The settings, under the renderer list.
pub(crate) fn settings(app: &mut RustGisApp, ui: &mut Ui, l: &Layer, t: &Tokens) {
    let Some(b) = of(l) else { return };
    let numeric: Vec<String> = l.dataset.fields.iter().filter(|f| f.ty.is_numeric()).map(|f| f.name.clone()).collect();
    let mut next: Option<Bivariate> = None;
    egui::Grid::new(("bivariate", l.id)).num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        for (label, current, first) in [("Field 1 (across)", &b.field1, true), ("Field 2 (up)", &b.field2, false)] {
            let input_label = ui.label(tl!(label));
            egui::ComboBox::from_id_salt(("bivariate_field", first, l.id))
                .selected_text(current.as_str())
                .width(170.0)
                .show_ui(ui, |ui| {
                    for f in &numeric {
                        if ui.selectable_label(f == current, f).clicked() && f != current {
                            let mut n = b.clone();
                            if first {
                                n.field1 = f.clone();
                            } else {
                                n.field2 = f.clone();
                            }
                            next = Some(n);
                        }
                    }
                })
                .response
                .labelled_by(input_label.id);
            ui.end_row();
        }
        let input_label = ui.label(tl!("Classes"));
        ui.horizontal(|ui| {
            for n in 2..=5usize {
                let label = format!("{n} × {n}");
                if ui.selectable_label(b.classes == n, label).labelled_by(input_label.id).clicked() && b.classes != n {
                    next = Some(Bivariate { classes: n, ..b.clone() });
                }
            }
        });
        ui.end_row();
        let input_label = ui.label(tl!("Method"));
        let shown = METHODS.iter().find(|m| m.0 == b.method).map_or("Quantile", |m| m.1);
        egui::ComboBox::from_id_salt(("bivariate_method", l.id))
            .selected_text(tl!(shown))
            .width(170.0)
            .show_ui(ui, |ui| {
                for (code, name) in METHODS {
                    if ui.selectable_label(b.method == code, tl!(name)).clicked() && b.method != code {
                        next = Some(Bivariate { method: code.to_string(), ..b.clone() });
                    }
                }
            })
            .response
            .labelled_by(input_label.id);
        ui.end_row();
        ui.label(tl!("Color scheme"));
        ui.horizontal_wrapped(|ui| {
            for name in bivariate::palette_names() {
                let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                square(ui, r.shrink(3.0), name, 3);
                let on = b.palette == name;
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(4),
                    Stroke::new(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border }),
                    egui::StrokeKind::Inside,
                );
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                if resp.on_hover_text(name).clicked() && !on {
                    next = Some(Bivariate { palette: name.to_string(), ..b.clone() });
                }
            }
        });
        ui.end_row();
    });
    ui.add_space(8.0);
    // The legend: the square, field 1 along the bottom, field 2 up the side.
    ui.horizontal(|ui| {
        ui.add_space(18.0);
        let side = 120.0_f32.min(ui.available_width() - 40.0).max(60.0);
        let (r, _) = ui.allocate_exact_size(vec2(side, side + 18.0), Sense::hover());
        let grid = Rect::from_min_size(r.min, vec2(side, side));
        square(ui, grid, &b.palette, b.classes);
        let font = crate::theme::regular(11.0);
        ui.painter().text(
            pos2(grid.center().x, grid.max.y + 3.0),
            egui::Align2::CENTER_TOP,
            format!("{} →", b.field1),
            font.clone(),
            t.text,
        );
        let galley = ui.painter().layout_no_wrap(format!("{} →", b.field2), font, t.text);
        let at = pos2(grid.min.x - 4.0 - galley.size().y, grid.center().y + galley.size().x / 2.0);
        ui.painter().add(egui::epaint::TextShape::new(at, galley, t.text).with_angle(-std::f32::consts::FRAC_PI_2));
    });
    ui.add_space(6.0);
    if ui
        .button(tl!("Add Legend to Layout"))
        .on_hover_text(tl!("Put this square of colours, with both fields named, on the last layout"))
        .clicked()
    {
        if app.session.project.layouts.is_empty() {
            let _ = app.run("layout.new", json!({"name": tl!("Bivariate Map").to_string(), "template": "blank"}));
        }
        if let Err(e) = app.run("layout.bivariateLegend", json!({"layer": l.id})) {
            app.session.notify(e, true);
        }
    }
    if let Some(n) = next {
        apply(app, l, &n);
    }
}

/// The square of a scheme's `n` × `n` colours in `r`, field 1 across, field 2 up.
fn square(ui: &Ui, r: Rect, palette: &str, n: usize) {
    let cell = r.width() / n as f32;
    for j in 0..n {
        for i in 0..n {
            let c = bivariate::colour(palette, i, j, n);
            let min = pos2(r.min.x + i as f32 * cell, r.max.y - (j + 1) as f32 * cell);
            ui.painter().rect_filled(Rect::from_min_size(min, vec2(cell, cell)), 0.0, crate::theme::c32(c));
        }
    }
}
