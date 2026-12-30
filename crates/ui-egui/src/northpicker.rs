//! Choosing a north arrow from pictures of them all.

use egui::{Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::layout::{ArrowStyle, north_thumbnails};

/// A thumbnail's side in the texture, pixels, and in the list, points.
const PIXELS: u32 = 60;
const SHOWN: f32 = 44.0;
const ACROSS: usize = 6;

/// The thumbnails' texture, made the first time a list opens.
pub(crate) fn texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("north_arrow_thumbnails");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let size = [PIXELS as usize, PIXELS as usize * ArrowStyle::ALL.len()];
    let img = egui::ColorImage::from_rgba_premultiplied(size, &north_thumbnails(PIXELS));
    let t = ctx.load_texture("north_arrow_thumbnails", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A drop-down showing `current`'s name, its list every north arrow as a picture; and the one
/// picked, if any.
pub(crate) fn north_picker(ui: &mut Ui, id: impl egui::AsIdSalt, current: ArrowStyle) -> (Response, Option<ArrowStyle>) {
    let mut picked = None;
    let combo = egui::ComboBox::from_id_salt(id).selected_text(tl!(current.label())).height(330.0).show_ui(ui, |ui| {
        let tex = texture(ui.ctx());
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for (r, row) in ArrowStyle::ALL.chunks(ACROSS).enumerate() {
            ui.horizontal(|ui| {
                for (c, &style) in row.iter().enumerate() {
                    let name = tl!(style.label());
                    let (rect, resp) = ui.allocate_exact_size(vec2(SHOWN, SHOWN), Sense::click());
                    let on = style == current;
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                    let look = ui.visuals();
                    // On white in either theme: the arrows are drawn for paper.
                    ui.painter().rect_filled(rect, CornerRadius::same(4), Color32::WHITE);
                    let (n, i) = (ArrowStyle::ALL.len() as f32, (r * ACROSS + c) as f32);
                    let uv = Rect::from_min_max(pos2(0.0, i / n), pos2(1.0, (i + 1.0) / n));
                    ui.painter().image(tex.id(), rect.shrink(3.0), uv, Color32::WHITE);
                    let edge = if on || resp.hovered() || resp.has_focus() {
                        Stroke::new(if on { 2.0 } else { 1.0 }, look.selection.stroke.color)
                    } else {
                        Stroke::new(1.0, look.widgets.noninteractive.bg_stroke.color)
                    };
                    ui.painter().rect_stroke(rect, CornerRadius::same(4), edge, egui::StrokeKind::Inside);
                    if resp.on_hover_text(name).clicked() {
                        picked = (!on).then_some(style);
                        ui.close();
                    }
                }
            });
        }
    });
    (combo.response, picked)
}
