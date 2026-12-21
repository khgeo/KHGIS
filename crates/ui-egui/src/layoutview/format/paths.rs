//! A drawn path's Format rows: closed or open, its fill, and its strokes one by one (each its
//! colour, width, dash, ends, corners, arrowheads and cross-ticks), with ready-made looks for a
//! map's legend: a cased road, a railway, a track, a river.

use super::*;
use crate::RustGisApp;
use egui::Ui;
use rustgis_engine::map::layout::{Element, ElementKind, LineHead, PathStroke};
use rustgis_engine::map::symbology::{LineCap, LineJoin};
use serde_json::{Value, json};

/// A stroke as `layout.setPath` takes it.
fn stroke_json(s: &PathStroke) -> Value {
    json!({
        "color": s.color.hex(),
        "width": s.width,
        "dash": s.dash.as_ref().map(|d| d.steps().to_vec()),
        "cap": s.cap.code(),
        "join": s.join.code(),
        "head": s.head.code(),
        "ticks": s.ticks,
    })
}

/// Ready-made strokes for a legend's lines: a label, and the strokes first under last.
fn looks() -> Vec<(&'static str, Value)> {
    vec![
        ("Plain line", json!([{"color": "#222222", "width": 1.0}])),
        ("Road, cased", json!([{"color": "#1A1A1A", "width": 5.0, "cap": "flat"}, {"color": "#E8743B", "width": 3.4, "cap": "flat"}])),
        (
            "Road, double line",
            json!([{"color": "#1A1A1A", "width": 4.0, "cap": "flat"}, {"color": "#FFFFFF", "width": 2.6, "cap": "flat"}]),
        ),
        ("Railway", json!([{"color": "#1A1A1A", "width": 1.2, "cap": "flat", "ticks": [3.0, 2.2]}])),
        ("Track, dashed", json!([{"color": "#1A1A1A", "width": 1.0, "dash": [4.0, 3.0], "cap": "flat"}])),
        ("Boundary", json!([{"color": "#5A3D8A", "width": 1.2, "dash": [8.0, 2.5, 1.5, 2.5], "cap": "flat"}])),
        ("River", json!([{"color": "#3C7FC4", "width": 2.0}])),
        ("Arrow", json!([{"color": "#222222", "width": 1.5, "head": "end"}])),
    ]
}

/// A drawn path's rows in the grid.
pub(super) fn path_rows(app: &mut RustGisApp, ui: &mut Ui, li: usize, e: &Element) {
    let ElementKind::Path(path) = &e.kind else { return };
    let id = e.id;
    let set = |app: &mut RustGisApp, mut p: Value| {
        p["layout"] = json!(li);
        p["element"] = json!(id);
        if let Err(err) = app.run_by_user("layout.setPath", p) {
            app.session.notify(err, true);
        }
    };
    let strokes: Vec<Value> = path.strokes.iter().map(stroke_json).collect();
    ui.label(tl!("Look"));
    egui::ComboBox::from_id_salt(("path_look", id)).selected_text(tl!("Choose a look…")).show_ui(ui, |ui| {
        for (label, s) in looks() {
            if ui.selectable_label(false, tl!(label)).clicked() {
                set(app, json!({"strokes": s}));
            }
        }
    });
    ui.end_row();
    ui.label(tl!("Closed"));
    let mut closed = path.closed;
    if ui.checkbox(&mut closed, "").on_hover_text(tl!("The last node joins the first")).changed() {
        set(app, json!({"closed": closed}));
    }
    ui.end_row();
    ui.label(tl!("Fill"));
    ui.horizontal(|ui| {
        let mut c = crate::theme::c32(path.fill);
        let resp = crate::widgets::color_button(ui, &mut c);
        if resp.changed() {
            crate::widgets::one_step_per_press(app, &resp);
            set(app, json!({"fill": crate::theme::rgba(c).hex()}));
        }
        if path.fill.0[3] > 0 && ui.small_button(tl!("None")).clicked() {
            set(app, json!({"fill": null}));
        }
    });
    ui.end_row();
    for (i, st) in path.strokes.iter().enumerate() {
        let with = |key: &str, v: Value| {
            let mut all = strokes.clone();
            if let Some(o) = all.get_mut(i) {
                o[key] = v;
            }
            json!({"strokes": all})
        };
        ui.label(crate::i18n::fmt("Stroke {n}", &[("n", &(i + 1).to_string())]));
        ui.horizontal(|ui| {
            let mut c = crate::theme::c32(st.color);
            let resp = crate::widgets::color_button(ui, &mut c);
            if resp.changed() {
                crate::widgets::one_step_per_press(app, &resp);
                set(app, with("color", json!(crate::theme::rgba(c).hex())));
            }
            let mut w = st.width;
            let r =
                ui.add(egui::DragValue::new(&mut w).update_while_editing(false).range(0.0..=50.0).speed(0.1).max_decimals(1).suffix(" pt"));
            if (r.drag_stopped() || r.lost_focus()) && (w - st.width).abs() > 1e-6 {
                set(app, with("width", json!(w)));
            }
            if path.strokes.len() > 1 && ui.small_button("✕").on_hover_text(tl!("Remove this stroke")).clicked() {
                let mut all = strokes.clone();
                all.remove(i);
                set(app, json!({"strokes": all}));
            }
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            if let Some(d) = dash_picked(ui, ("path_dash", id * 16 + i as u32), st.dash, st.width, ui.scope_id()) {
                set(app, with("dash", json!(d)));
            }
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(("path_cap", id, i)).selected_text(tl!(st.cap.label())).width(70.0).show_ui(ui, |ui| {
                for c in LineCap::ALL {
                    if ui.selectable_label(c == st.cap, tl!(c.label())).clicked() {
                        set(app, with("cap", json!(c.code())));
                    }
                }
            });
            egui::ComboBox::from_id_salt(("path_join", id, i)).selected_text(tl!(st.join.label())).width(70.0).show_ui(ui, |ui| {
                for j in LineJoin::ALL {
                    if ui.selectable_label(j == st.join, tl!(j.label())).clicked() {
                        set(app, with("join", json!(j.code())));
                    }
                }
            });
            if !path.closed {
                egui::ComboBox::from_id_salt(("path_head", id, i)).selected_text(tl!(st.head.label())).width(80.0).show_ui(ui, |ui| {
                    for h in LineHead::ALL {
                        if ui.selectable_label(h == st.head, tl!(h.label())).clicked() {
                            set(app, with("head", json!(h.code())));
                        }
                    }
                });
            }
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            let mut on = st.ticks.is_some();
            if ui.checkbox(&mut on, tl!("Cross-ticks")).on_hover_text(tl!("Short lines across it, as a railway's")).changed() {
                set(app, with("ticks", if on { json!([3.0, 2.0]) } else { Value::Null }));
            }
            if let Some([every, length]) = st.ticks {
                let (mut ev, mut ln) = (every, length);
                let a = ui.add(
                    egui::DragValue::new(&mut ev)
                        .range(0.5..=100.0)
                        .speed(0.1)
                        .max_decimals(1)
                        .prefix(format!("{} ", tl!("every")))
                        .suffix(" mm"),
                );
                let b = ui.add(
                    egui::DragValue::new(&mut ln)
                        .range(0.1..=50.0)
                        .speed(0.1)
                        .max_decimals(1)
                        .prefix(format!("{} ", tl!("long")))
                        .suffix(" mm"),
                );
                if ((a.drag_stopped() || a.lost_focus()) && (ev - every).abs() > 1e-6)
                    || ((b.drag_stopped() || b.lost_focus()) && (ln - length).abs() > 1e-6)
                {
                    set(app, with("ticks", json!([ev, ln])));
                }
            }
        });
        ui.end_row();
    }
    ui.label("");
    if path.strokes.len() < rustgis_engine::map::layout::MAX_PATH_STROKES
        && ui
            .small_button(tl!("Add a Stroke Over It"))
            .on_hover_text(tl!("Strokes are drawn first under last: a road's fill over its casing"))
            .clicked()
    {
        let mut all = strokes.clone();
        all.push(json!({"color": "#FFFFFF", "width": (path.strokes.first().map_or(1.0, |s| s.width) * 0.6).max(0.3)}));
        set(app, json!({"strokes": all}));
    }
    ui.end_row();
}
