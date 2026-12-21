//! A picture's Format rows: the file its image was read from, and Choose File… to read one.

use crate::RustGisApp;
use egui::Ui;
use rustgis_engine::map::layout::{Element, ElementKind, picture_file_name};
use serde_json::Value;

/// Trace: the picture's shapes or lines as drawings that can be edited.
fn trace_row(app: &mut RustGisApp, ui: &mut Ui, id: u32) {
    let Some(li) = app.session.active_layout else { return };
    ui.label(tl!("Trace"));
    ui.menu_button(tl!("Into a Drawing…"), |ui| {
        ui.set_min_width(200.0);
        let key = egui::Id::unique("trace_picture");
        let (mut colors, mut detail) = ui.data(|d| d.get_temp::<(usize, f64)>(key)).unwrap_or((2, 0.5));
        ui.horizontal(|ui| {
            ui.label(tl!("Colours"));
            ui.add(egui::DragValue::new(&mut colors).range(1..=8));
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Detail"));
            ui.add(egui::Slider::new(&mut detail, 0.0..=1.0).show_value(false));
        });
        ui.data_mut(|d| d.insert_temp(key, (colors, detail)));
        for (label, mode, tip) in [
            ("Trace Shapes", "shapes", "Each colour's areas outlined and filled; the background is left out"),
            ("Trace Lines", "lines", "Line work followed along its middle, as strokes"),
        ] {
            if ui.button(tl!(label)).on_hover_text(tl!(tip)).clicked() {
                let p = serde_json::json!({"layout": li, "element": id, "mode": mode, "colors": colors, "detail": detail});
                match app.run_by_user("layout.tracePicture", p) {
                    Ok(v) => app.layout.choose_made(&v),
                    Err(e) => app.session.notify(e, true),
                }
                ui.close();
            }
        }
    });
    ui.end_row();
}

/// A picture's rows in the grid: File, the name of the file it remembers or "No file", its
/// folders never in the label's text, only on hover and as its description for screen readers;
/// and, on the desktop, Choose File…, which reads the file picked into the picture through
/// `update`. Nothing is sent until a file is picked.
#[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser has no file paths to read a picture from"))]
pub(super) fn picture_rows(app: &mut RustGisApp, ui: &mut Ui, e: &Element, update: &dyn Fn(&mut RustGisApp, Value)) {
    if !matches!(e.kind, ElementKind::Picture { .. }) {
        return;
    }
    let source = e.kind.picture_source();
    ui.label(tl!("File"));
    match source.and_then(|s| Some((s, picture_file_name(s)?))) {
        Some((path, name)) => ui.add(egui::Label::new(name).truncate().show_tooltip_when_elided(false)).on_hover_text(path),
        None => ui.label(tl!("No file")),
    };
    ui.end_row();
    trace_row(app, ui, e.id);
    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.label("");
        let hint = tl!("Read the picture from a PNG or JPEG file, and remember the file");
        if ui.button(tl!("Choose File…")).on_hover_text(hint).clicked()
            && let Some(path) = crate::dialogs::pick_open(&["png", "jpg", "jpeg"], tl!("Pictures"))
        {
            update(app, serde_json::json!({"path": path}));
        }
        ui.end_row();
    }
}
