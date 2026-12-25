//! A north arrow's Format rows.

use crate::RustGisApp;
use egui::Ui;
use rustgis_engine::map::layout::{Element, ElementKind};
use serde_json::{Value, json};

/// A north arrow's row in the grid: which picture it is.
pub(super) fn north_arrow_rows(app: &mut RustGisApp, ui: &mut Ui, e: &Element, update: &dyn Fn(&mut RustGisApp, Value)) {
    let ElementKind::NorthArrow { style, .. } = &e.kind else { return };
    let input_label = ui.label(tl!("Style"));
    let (response, picked) = crate::northpicker::north_picker(ui, ("arrow_style", e.id), *style);
    response.labelled_by(input_label.id);
    if let Some(v) = picked {
        update(app, json!({"style": v.code()}));
    }
    ui.end_row();
}
