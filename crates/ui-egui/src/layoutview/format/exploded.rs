//! The Format pane's rows for an exploded layer diagram (`layout.setExploded`).

use super::*;
use rustgis_engine::map::layout::{EXPLODED_SPACINGS, EXPLODED_TILTS, SlabShape};

/// A slider whose value is sent when let go (or changed without dragging), so a drag is one step.
fn slider(ui: &mut Ui, key: (usize, u32, &str), value: f64, range: std::ops::RangeInclusive<f64>, suffix: &str) -> Option<f64> {
    let id = egui::Id::unique(("exploded_slider", key.0, key.1, key.2));
    let mut v = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(value);
    let resp = ui.add(egui::Slider::new(&mut v, range).suffix(suffix).fixed_decimals(if suffix.is_empty() { 2 } else { 0 }));
    if resp.dragged() {
        ui.data_mut(|d| d.insert_temp(id, v));
        return None;
    }
    ui.data_mut(|d| d.remove::<f64>(id));
    (resp.drag_stopped() || resp.changed()).then_some(v)
}

pub(super) fn exploded_rows(app: &mut RustGisApp, ui: &mut Ui, li: usize, e: &Element) {
    let ElementKind::Exploded(x) = &e.kind else { return };
    let id = e.id;
    let set = |app: &mut RustGisApp, mut p: Value| {
        p["layout"] = json!(li);
        p["element"] = json!(id);
        if let Err(err) = app.run("layout.setExploded", p) {
            app.session.notify(err, true);
        }
    };
    ui.label(tl!("Radius (m)"));
    ui.horizontal(|ui| {
        let mut auto = x.radius.is_none();
        if ui.checkbox(&mut auto, tl!("The frame's")).on_hover_text(tl!("Half the frame's narrower side on the ground")).changed() {
            set(app, json!({"radius": if auto { Value::Null } else { json!(1000.0) }}));
        }
        if let Some(r) = x.radius {
            let mut v = r;
            let resp = ui.add(egui::DragValue::new(&mut v).range(10.0..=2_000_000.0).speed((r * 0.01).max(1.0)).suffix(" m"));
            if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                set(app, json!({"radius": v}));
            }
        }
    });
    ui.end_row();
    for (label, key, value, range, suffix) in [
        ("Layer spacing", "spacing", x.spacing, EXPLODED_SPACINGS.0..=EXPLODED_SPACINGS.1, ""),
        ("View angle", "tilt", x.tilt, EXPLODED_TILTS.0..=EXPLODED_TILTS.1, "°"),
        ("Rotation", "rotation", x.rotation, -180.0..=180.0, "°"),
    ] {
        ui.label(tl!(label));
        if let Some(v) = slider(ui, (li, id, key), value, range, suffix) {
            set(app, json!({key: v}));
        }
        ui.end_row();
    }
    ui.label(tl!("Shape"));
    ui.horizontal(|ui| {
        for s in SlabShape::ALL {
            if ui.selectable_label(x.shape == s, tl!(s.label())).clicked() && x.shape != s {
                set(app, json!({"shape": s.code()}));
            }
        }
    });
    ui.end_row();
    for (label, key, on) in [
        ("The whole map, all together", "composite", x.composite),
        ("Aerial imagery base", "imagery", x.imagery),
        ("Alignment guides", "guides", x.guides),
        ("Numbers and names", "labels", x.labels),
    ] {
        ui.label("");
        let mut v = on;
        if ui.checkbox(&mut v, tl!(label)).changed() {
            set(app, json!({key: v}));
        }
        ui.end_row();
    }
    ui.label(tl!("Slabs"));
    let names: Vec<String> = x.slabs.iter().map(|s| s.name.clone()).collect();
    ui.label(if names.is_empty() { tl!("One for each layer the frame shows").to_string() } else { names.join(", ") });
    ui.end_row();
}
