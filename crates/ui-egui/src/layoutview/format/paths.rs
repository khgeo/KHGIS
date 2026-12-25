//! A drawn path's Format rows: closed or open, its fill, and its strokes one by one (each its
//! colour, width, dash, ends, corners, arrowheads and cross-ticks), with ready-made looks for a
//! map's legend: a cased road, a railway, a track, a river.

use super::*;
use crate::RustGisApp;
use egui::Ui;
use rustgis_engine::cmd::layout::legend_looks;
use rustgis_engine::map::effects::Blend;
use rustgis_engine::map::layout::{Element, ElementKind, LineHead, PathBrush, PathEffects, PathStroke};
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
        "brush": s.brush.map(PathBrush::code),
    })
}

/// A look's strokes with everything they don't say put back to a plain line's, so nothing of the
/// strokes there before stays (a railway's ticks, a brush).
fn whole(strokes: &Value) -> Value {
    let plain = stroke_json(&PathStroke::solid(rustgis_engine::map::Rgba::rgb(0x22, 0x22, 0x22), 1.0));
    let each = strokes.as_array().into_iter().flatten().map(|s| {
        let mut o = plain.clone();
        if let (Some(o), Some(s)) = (o.as_object_mut(), s.as_object()) {
            o.extend(s.clone());
        }
        o
    });
    Value::Array(each.collect())
}

/// A number dragged or typed: its new value once settled.
pub(in crate::layoutview) fn settled(
    ui: &mut Ui,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    (prefix, suffix): (&str, &str),
) -> Option<f64> {
    let mut v = value;
    let drag = egui::DragValue::new(&mut v).update_while_editing(false).range(range).speed(0.1).max_decimals(1);
    let prefix = if prefix.is_empty() { String::new() } else { format!("{prefix} ") };
    let r = ui.add(drag.prefix(prefix).suffix(suffix));
    ((r.drag_stopped() || r.lost_focus()) && (v - value).abs() > 1e-6).then_some(v)
}

/// The drawing's opacity, blending, shadow and glow.
fn effect_rows(app: &mut RustGisApp, ui: &mut Ui, id: u32, fx: PathEffects, set: &dyn Fn(&mut RustGisApp, Value)) {
    ui.label(tl!("Opacity"));
    ui.horizontal(|ui| {
        if let Some(v) = settled(ui, f64::from(fx.opacity) * 100.0, 0.0..=100.0, ("", "%")) {
            set(app, json!({"opacity": (v / 100.0).clamp(0.0, 1.0)}));
        }
        let tip = tl!("How it mixes with what is under it");
        let picked = egui::ComboBox::from_id_salt(("path_blend", id)).selected_text(tl!(fx.blend.label())).width(90.0).show_ui(ui, |ui| {
            for b in Blend::ALL {
                if ui.selectable_label(b == fx.blend, tl!(b.label())).clicked() {
                    set(app, json!({"blend": b.code()}));
                }
            }
        });
        picked.response.on_hover_text(tip);
    });
    ui.end_row();
    for (key, label, soft) in [("shadow", tl!("Shadow"), fx.shadow), ("glow", tl!("Glow"), fx.glow)] {
        ui.label(label);
        ui.horizontal(|ui| {
            let mut on = soft.is_some();
            if ui.checkbox(&mut on, "").changed() {
                set(app, json!({key: on}));
            }
            let Some(s) = soft else { return };
            let mut c = crate::theme::c32(s.color);
            let resp = crate::widgets::color_button(ui, &mut c);
            if resp.changed() {
                crate::widgets::one_step_per_press(app, &resp);
                set(app, json!({key: {"color": crate::theme::rgba(c).hex()}}));
            }
            let blur = f64::from(rustgis_engine::map::layout::MAX_PATH_BLUR);
            if let Some(v) = settled(ui, f64::from(s.blur), 0.0..=blur, (tl!("soft"), " pt")) {
                set(app, json!({key: {"blur": v}}));
            }
        });
        ui.end_row();
        if let Some(s) = soft.filter(|_| key == "shadow") {
            ui.label("");
            ui.horizontal(|ui| {
                for (axis, sign, v) in [("x", "→", s.offset_x), ("y", "↓", s.offset_y)] {
                    if let Some(v) = settled(ui, f64::from(v), -50.0..=50.0, (sign, " pt")) {
                        set(app, json!({key: {axis: v}}));
                    }
                }
            });
            ui.end_row();
        }
    }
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
        for l in legend_looks().into_iter().filter(|l| l.fill.is_none()) {
            if ui.selectable_label(false, tl!(l.label)).clicked() {
                set(app, json!({"strokes": whole(&l.strokes)}));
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
        if ui.small_button(tl!("Pick")).on_hover_text(tl!("Take the colour of another item on the page: click it")).clicked() {
            app.layout.draw.pick = Some((id, "fill", 0));
            crate::layoutview::take_up(app, crate::layoutview::PageTool::Draw("eyedrop"));
        }
    });
    ui.end_row();
    ui.label(tl!("Pattern"));
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("path_swatch", id)).selected_text(tl!("Choose a pattern…")).width(130.0).show_ui(ui, |ui| {
            for l in legend_looks().into_iter().filter(|l| l.fill.is_some()) {
                if ui.selectable_label(false, tl!(l.label)).clicked() {
                    set(app, json!({"fill": l.fill, "fills": l.fills, "closed": true}));
                }
            }
        });
        if !path.fills.is_empty() && ui.small_button(tl!("No Pattern")).clicked() {
            set(app, json!({"fills": []}));
        }
    });
    ui.end_row();
    effect_rows(app, ui, id, path.effects, &set);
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
            if ui.small_button(tl!("Pick")).on_hover_text(tl!("Take the colour of another item on the page: click it")).clicked() {
                app.layout.draw.pick = Some((id, "stroke", i));
                crate::layoutview::take_up(app, crate::layoutview::PageTool::Draw("eyedrop"));
            }
            if path.strokes.len() > 1 && ui.small_button("✕").on_hover_text(tl!("Remove this stroke")).clicked() {
                let mut all = strokes.clone();
                all.remove(i);
                set(app, json!({"strokes": all}));
            }
        });
        ui.end_row();
        ui.label("");
        egui::ComboBox::from_id_salt(("path_brush", id, i))
            .selected_text(st.brush.map_or(tl!("Plain stroke"), |b| tl!(b.label())))
            .width(130.0)
            .show_ui(ui, |ui| {
                for b in std::iter::once(None).chain(PathBrush::ALL.map(Some)) {
                    if ui.selectable_label(b == st.brush, b.map_or(tl!("Plain stroke"), |b| tl!(b.label()))).clicked() {
                        // The Brush tool draws with it next.
                        app.layout.draw.brush = b.or(app.layout.draw.brush);
                        set(app, with("brush", json!(b.map(PathBrush::code))));
                    }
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
