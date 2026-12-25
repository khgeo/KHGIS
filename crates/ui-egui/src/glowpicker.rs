//! Inner glows: a polygon layer's ready-made fills that fade from its edges inwards, picked from
//! pictures of them all; and the pictures any fading or strewn fill is shown by.

use std::collections::VecDeque;

use egui::{Color32, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::fills::{FillLayer, Glow};
use rustgis_engine::map::{Layer, Rgba, Symbol};
use serde_json::json;

use crate::RustGisApp;
use crate::theme::{Tokens, c32, rgba, semibold};

/// The most sample pictures kept.
const KEPT: usize = 96;
/// A style's picture in the list, points.
const TILE: egui::Vec2 = vec2(50.0, 38.0);

/// The samples drawn so far, the oldest first.
#[derive(Clone, Default)]
struct Samples(VecDeque<(String, egui::TextureHandle)>);

/// Draws `fills` (over `s`'s fill colour, in its outline dashed by `dash`) as a small shape in
/// `r`, as the map draws them.
pub(crate) fn sample(p: &egui::Painter, r: Rect, fills: &[FillLayer], s: &Symbol, dash: &[f32]) {
    let ctx = p.ctx();
    let ppp = ctx.pixels_per_point().clamp(1.0, 3.0);
    let size = [(r.width() * ppp).round().clamp(1.0, 512.0) as u32, (r.height() * ppp).round().clamp(1.0, 512.0) as u32];
    let key = serde_json::to_string(&(size, fills, (s.fill, s.stroke, s.stroke_width), dash)).unwrap_or_default();
    let id = egui::Id::unique("inner_glow_samples");
    let kept: Samples = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let tex = match kept.0.iter().find(|(k, _)| *k == key) {
        Some((_, t)) => t.clone(),
        None => {
            let px = rustgis_engine::render::fills_picture(fills, s, dash, (size[0], size[1]), ppp);
            let img = egui::ColorImage::from_rgba_premultiplied(size.map(|v| v as usize), &px);
            let t = ctx.load_texture("inner_glow_sample", img, egui::TextureOptions::LINEAR);
            let mut kept = kept;
            if kept.0.len() >= KEPT {
                kept.0.pop_front();
            }
            kept.0.push_back((key, t.clone()));
            ctx.data_mut(|d| d.insert_temp(id, kept));
            t
        }
    };
    p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// The Inner Glow section of a polygon layer's styling: the styles as pictures, and the colour and
/// width of the one it has.
pub(crate) fn section(app: &mut RustGisApp, ui: &mut Ui, l: &Layer, t: &Tokens) {
    let base = l.renderer.base_symbol();
    let current = Glow::of(&l.fill_layers, (base.stroke, base.stroke_width, l.outline_dash.is_some()));
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Inner Glow")).font(semibold(12.5)))
        .id_salt(("inner_glow", l.id))
        .default_open(current.is_some())
        .show(ui, |ui| {
            let run = |app: &mut RustGisApp, style: &str, color: Option<Option<Rgba>>, width: Option<f32>| {
                let color = color.map(|c| c.map_or_else(|| "class".to_string(), |c| c.hex8()));
                if let Err(e) = app.run("layer.innerGlow", json!({"style": style, "color": color, "width": width})) {
                    app.session.notify(e, true);
                }
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                let none = (None, tl!("No inner glow"));
                let all = Glow::ALL.iter().map(|g| (Some(g), tl!(g.name)));
                for (glow, name) in std::iter::once(none).chain(all) {
                    let (r, resp) = ui.allocate_exact_size(TILE, Sense::click());
                    let on = current.as_ref().map(|c| c.0.id) == glow.map(|g| g.id);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                    ui.painter().rect_filled(r, CornerRadius::same(4), Color32::WHITE);
                    let inner = r.shrink2(vec2(5.0, 4.0));
                    match glow {
                        Some(g) => {
                            // By class: in the symbol's own fill, or a plain blue where it has none.
                            let own = if base.fill.a() > 0 { base.fill } else { Rgba::rgb(72, 128, 196) };
                            let (stroke, stroke_width, dash) = g.outline(g.color);
                            let s = Symbol { fill: own, stroke, stroke_width, ..base };
                            sample(ui.painter(), inner, &g.fills(g.color, g.width), &s, &dash);
                        }
                        None => {
                            ui.painter().line_segment([inner.left_bottom(), inner.right_top()], Stroke::new(1.0, Color32::GRAY));
                        }
                    }
                    let edge = if on { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.border) };
                    ui.painter().rect_stroke(r, CornerRadius::same(4), edge, egui::StrokeKind::Inside);
                    if resp.on_hover_text(name).clicked() && !on {
                        run(app, glow.map_or("none", |g| g.id), None, None);
                    }
                }
            });
            let Some((glow, color, width)) = current else { return };
            ui.horizontal(|ui| {
                let input_label = ui.label(tl!("Width"));
                let mut w = width;
                let resp = ui
                    .add(
                        egui::DragValue::new(&mut w)
                            .update_while_editing(false)
                            .range(2.0..=200.0)
                            .speed(0.2)
                            .suffix(" pt")
                            .max_decimals(1),
                    )
                    .labelled_by(input_label.id);
                if crate::widgets::changed(&resp) && w != width {
                    crate::widgets::one_step_per_press(app, &resp);
                    run(app, glow.id, Some(color), Some(w));
                }
                let mut c = c32(color.unwrap_or(base.fill));
                let resp = crate::widgets::color_button(ui, &mut c);
                if resp.changed() {
                    crate::widgets::one_step_per_press(app, &resp);
                    run(app, glow.id, Some(Some(rgba(c).with_alpha(255))), Some(width));
                }
                let mut by_class = color.is_none();
                if ui.checkbox(&mut by_class, tl!("By class")).on_hover_text(tl!("Each class glows in its own fill color")).changed() {
                    let c = (!by_class).then(|| glow.color.unwrap_or(base.fill).with_alpha(255));
                    run(app, glow.id, Some(c), Some(width));
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_is_told_from_its_fills() {
        for g in &Glow::ALL {
            for color in [None, Some(Rgba::rgb(200, 40, 90))] {
                let fills = g.fills(color, 11.0);
                let (stroke, wide, dash) = g.outline(color);
                let (found, c, w) = Glow::of(&fills, (stroke, wide, !dash.is_empty())).unwrap_or_else(|| panic!("{}", g.id));
                assert_eq!((found.id, c), (g.id, color));
                assert!((w - 11.0).abs() < 0.01, "{}: {w}", g.id);
            }
        }
        assert!(Glow::of(&[], (Rgba::rgb(0, 0, 0), 1.0, false)).is_none());
        assert!(Glow::of(&[FillLayer::hatch(45.0, 6.0, 1.0)], (Rgba::rgb(0, 0, 0), 1.0, false)).is_none());
    }
}
