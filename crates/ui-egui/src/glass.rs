//! Glass styles in the panes: a point layer as glassy orbs, picked by colour, and a polygon
//! layer's callout, picked from pictures of its styles.

use egui::{Color32, CornerRadius, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use rustgis_engine::cmd::callout::{self, Callout, ORB_COLORS};
use rustgis_engine::map::{Layer, Marker, Renderer, Rgba};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{Tokens, c32, rgba, semibold};

/// Paints an orb of colour `fill`, `size` points across, about `at`; its picture is kept.
pub(crate) fn orb(p: &egui::Painter, at: egui::Pos2, size: f32, fill: Rgba) {
    shaded(p, at, size, fill, Marker::Orb);
}

/// The same for any marker drawn in light and shade ([`Marker::shaded`]).
pub(crate) fn shaded(p: &egui::Painter, at: egui::Pos2, size: f32, fill: Rgba, marker: Marker) {
    /// Pixels across the ball of a kept picture.
    const BALL: u32 = 64;
    let id = egui::Id::unique(("glass_orb", fill.0, marker));
    let ctx = p.ctx();
    let kept = ctx.data(|d| d.get_temp::<TextureHandle>(id));
    let tex = kept.or_else(|| {
        let pm = rustgis_engine::render::orb_image(marker, fill, BALL)?;
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        let t = ctx.load_texture("glass_orb", img, TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        Some(t)
    });
    let Some(tex) = tex else { return };
    let side = tex.size()[0] as f32 / BALL as f32 * size;
    p.image(tex.id(), Rect::from_center_size(at, vec2(side, side)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

fn run(app: &mut RustGisApp, id: &str, p: Value) {
    if let Err(e) = app.run(id, p) {
        app.session.notify(e, true);
    }
}

/// The Glassy Orbs section of a point layer's styling.
pub(crate) fn orbs(app: &mut RustGisApp, ui: &mut Ui, l: &Layer, t: &Tokens) {
    let base = l.renderer.base_symbol();
    let on = base.marker == Marker::Orb && l.line_strokes.is_empty();
    let single = matches!(l.renderer, Renderer::Single(_) | Renderer::Proportional { .. });
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Glassy Orbs")).font(semibold(12.5)))
        .id_salt(("glassy_orbs", l.id))
        .default_open(on)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                // By class, the orbs take each class's colour: one button for them all.
                let own = [("By class", "")];
                let all: &[(&str, &str)] = if single { &ORB_COLORS } else { &own };
                for (name, hex) in all {
                    let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    let c = Rgba::from_hex(hex);
                    let picked = on && c.is_none_or(|c| c == base.fill);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, tl!(*name)));
                    ui.painter().rect_filled(r, CornerRadius::same(5), if resp.hovered() { t.hover } else { Color32::TRANSPARENT });
                    orb(ui.painter(), r.center() - vec2(1.5, 2.0), 17.0, c.unwrap_or(base.fill));
                    if picked {
                        ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
                    }
                    if resp.on_hover_text(tl!(*name)).clicked() {
                        run(app, "layer.orbs", json!({"color": c.map(|c| c.hex())}));
                    }
                }
                if on && ui.small_button(tl!("None")).clicked() {
                    run(app, "layer.orbs", json!({"on": false}));
                }
            });
        });
}

/// A callout's style as a picture: a ring over a bit of map, its shade round it.
fn tile(p: &egui::Painter, r: Rect, c: &Callout) {
    p.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(0xA9, 0xC2, 0x9B));
    let p = p.with_clip_rect(r);
    p.line_segment(
        [r.left_center() + vec2(0.0, 9.0), r.right_top() + vec2(0.0, 6.0)],
        Stroke::new(3.0, Color32::from_rgb(0x7F, 0xB2, 0xD6)),
    );
    let (at, rad) = (r.center() - vec2(0.0, 1.0), r.height() * 0.33);
    let shade = |a: f32| Color32::from_black_alpha(a as u8);
    let dark = c.shades();
    for k in 0..7 {
        let far = k as f32;
        p.circle_stroke(at + vec2(1.0, 1.8), rad + far, Stroke::new(1.6, shade(dark * (1.0 - far / 7.0).powi(2))));
    }
    let band = c.band_color();
    let deep = if c.id == "lens" { 7 } else { 4 };
    for k in 0..deep {
        let fade = (1.0 - k as f32 / deep as f32).powi(2);
        p.circle_stroke(at, rad - 0.8 - k as f32, Stroke::new(1.3, c32(band).gamma_multiply(fade)));
    }
    p.circle_stroke(at, rad, Stroke::new(1.5, c32(c.ring_color())));
}

/// The callout styles as buttons; the one picked, if any (`none`: the clear one).
pub(crate) fn styles(ui: &mut Ui, t: &Tokens, current: Option<&str>, none: bool) -> Option<&'static str> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if none {
            let (r, resp) = ui.allocate_exact_size(vec2(44.0, 34.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("No callout")));
            ui.painter().line_segment([r.shrink(8.0).left_bottom(), r.shrink(8.0).right_top()], Stroke::new(1.0, t.text_dim));
            let edge = if current.is_none() { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.border) };
            ui.painter().rect_stroke(r, CornerRadius::same(4), edge, egui::StrokeKind::Inside);
            if resp.on_hover_text(tl!("No callout")).clicked() && current.is_some() {
                picked = Some("none");
            }
        }
        for c in &Callout::ALL {
            let (r, resp) = ui.allocate_exact_size(vec2(44.0, 34.0), Sense::click());
            let on = current == Some(c.id);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(c.name)));
            tile(ui.painter(), r, c);
            let edge = if on { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.border) };
            ui.painter().rect_stroke(r, CornerRadius::same(4), edge, egui::StrokeKind::Inside);
            if resp.on_hover_text(tl!(c.name)).clicked() && !on {
                picked = Some(c.id);
            }
        }
    });
    picked
}

/// The Callout section of a polygon layer's styling (and of callouts drawn on the map).
pub(crate) fn section(app: &mut RustGisApp, ui: &mut Ui, l: &Layer, t: &Tokens) {
    let current = callout::of(l);
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Callout")).font(semibold(12.5)))
        .id_salt(("glass_callout", l.id))
        .default_open(current.is_some())
        .show(ui, |ui| {
            if let Some(style) = styles(ui, t, current.map(|c| c.0.id), !l.graphics) {
                let (color, size) = current.map_or((None, 1.0), |c| (c.1, c.2.clamp(0.3, 4.0)));
                run(app, "layer.callout", json!({"style": style, "color": color.map(|c| c.hex()), "size": size}));
            }
            let Some((c, color, size)) = current else { return };
            ui.horizontal(|ui| {
                let label = ui.label(tl!("Size"));
                let mut pct = f64::from(size) * 100.0;
                let resp = ui
                    .add(
                        egui::DragValue::new(&mut pct)
                            .update_while_editing(false)
                            .range(30.0..=400.0)
                            .speed(1.0)
                            .suffix(" %")
                            .max_decimals(0),
                    )
                    .labelled_by(label.id);
                if crate::widgets::changed(&resp) {
                    crate::widgets::one_step_per_press(app, &resp);
                    run(
                        app,
                        "layer.callout",
                        json!({"style": c.id, "color": color.map(|c| c.hex()), "size": (pct / 100.0).clamp(0.3, 4.0)}),
                    );
                }
                // (Shade alone has no light part to colour.)
                if c.ring_color().r() > 0 {
                    let mut ink = c32(color.unwrap_or(Rgba::rgb(255, 255, 255)));
                    let resp = crate::widgets::color_button(ui, &mut ink);
                    if resp.changed() {
                        crate::widgets::one_step_per_press(app, &resp);
                        let size = size.clamp(0.3, 4.0);
                        run(app, "layer.callout", json!({"style": c.id, "color": rgba(ink).with_alpha(255).hex(), "size": size}));
                    }
                }
            });
        });
}
