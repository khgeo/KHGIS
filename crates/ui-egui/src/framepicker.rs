//! Choosing a border round a map, or a scale bar's style, from pictures of them all.

use egui::{Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use rustgis_engine::map::layout::{BorderKind, ScaleBarStyle};
use rustgis_engine::render::layout::{border_image, scale_bar_image};

/// A picture in the list, its texture kept once made.
fn picture(
    ui: &Ui,
    key: (&'static str, &'static str),
    make: impl FnOnce() -> Option<(usize, usize, Vec<u8>)>,
) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("frame_picker", key));
    if let Some(t) = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let (w, h, data) = make()?;
    let img = egui::ColorImage::from_rgba_premultiplied([w, h], &data);
    let t = ui.ctx().load_texture(key.1, img, egui::TextureOptions::LINEAR);
    ui.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// A border's picture.
pub(crate) fn border_picture(ui: &Ui, k: BorderKind) -> Option<egui::TextureId> {
    picture(ui, ("border", k.code()), || border_image(k, 144, 96).map(|p| (144, 96, p.data().to_vec()))).map(|t| t.id())
}

/// A scale bar style's picture.
pub(crate) fn bar_picture(ui: &Ui, k: ScaleBarStyle) -> Option<egui::TextureId> {
    picture(ui, ("scale_bar", k.code()), || scale_bar_image(k, 288, 80).map(|p| (288, 80, p.data().to_vec()))).map(|t| t.id())
}

/// One picture as a button; whether it was picked.
fn tile(ui: &mut Ui, size: Vec2, name: &str, on: bool, tex: Option<egui::TextureHandle>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    // On white in either theme: they are drawn for paper.
    ui.painter().rect_filled(rect, CornerRadius::same(4), Color32::WHITE);
    if let Some(t) = tex {
        ui.painter().image(t.id(), rect.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let look = ui.visuals();
    let edge = if on || resp.hovered() || resp.has_focus() {
        Stroke::new(if on { 2.0 } else { 1.0 }, look.selection.stroke.color)
    } else {
        Stroke::new(1.0, look.widgets.noninteractive.bg_stroke.color)
    };
    ui.painter().rect_stroke(rect, CornerRadius::same(4), edge, egui::StrokeKind::Inside);
    let picked = resp.on_hover_text(name).clicked();
    if picked {
        ui.close();
    }
    picked && !on
}

/// A list of every border as a picture, `current` shown; and the one picked, if any.
pub(crate) fn border_picker(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    current: Option<BorderKind>,
    width: f32,
) -> (Response, Option<BorderKind>) {
    let mut picked = None;
    let shown = current.map_or("Choose…", BorderKind::label);
    let combo = egui::ComboBox::from_id_salt(id).selected_text(tl!(shown)).width(width).height(360.0).show_ui(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for row in BorderKind::ALL.chunks(4) {
            ui.horizontal(|ui| {
                for &k in row {
                    let tex = picture(ui, ("border", k.code()), || border_image(k, 144, 96).map(|p| (144, 96, p.data().to_vec())));
                    if tile(ui, vec2(72.0, 48.0), tl!(k.label()), current == Some(k), tex) {
                        picked = Some(k);
                    }
                }
            });
        }
    });
    (combo.response, picked)
}

/// A list of every scale bar style as a picture; and the one picked, if any.
pub(crate) fn bar_picker(ui: &mut Ui, id: impl egui::AsIdSalt, current: ScaleBarStyle) -> (Response, Option<ScaleBarStyle>) {
    let mut picked = None;
    let combo = egui::ComboBox::from_id_salt(id).selected_text(tl!(current.label())).height(360.0).show_ui(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for row in ScaleBarStyle::ALL.chunks(2) {
            ui.horizontal(|ui| {
                for &k in row {
                    let tex = picture(ui, ("scale_bar", k.code()), || scale_bar_image(k, 288, 80).map(|p| (288, 80, p.data().to_vec())));
                    if tile(ui, vec2(148.0, 42.0), tl!(k.label()), current == k, tex) {
                        picked = Some(k);
                    }
                }
            });
        }
    });
    (combo.response, picked)
}
