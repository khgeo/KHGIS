//! Lifelike Styles: roads, railways, rivers, fields, paving, trees and more picked from pictures of
//! them, a road's make (surface, lanes, median, sidewalks), and streets built at their real size.

use egui::{Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rustgis_engine::cmd::streets::{AREAS, LINES, POINTS, SURFACES, is_road, picture, usual};
use rustgis_engine::data::GeometryType;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{regular, semibold};

/// A card's picture, points.
const CARD: egui::Vec2 = vec2(84.0, 44.0);
const COLUMNS: usize = 4;

/// What is chosen in the window.
#[derive(Default)]
pub struct State {
    open: bool,
    /// The layer styled; `None`: the active one.
    layer: Option<u32>,
    /// The style last picked, and a road's make.
    style: String,
    make: Value,
    size: f64,
    build: Build,
}

struct Build {
    width: f64,
    corner: f64,
    lamps: bool,
    crossings: bool,
    trees3d: bool,
}

impl Default for Build {
    fn default() -> Build {
        Build { width: 7.0, corner: 4.0, lamps: false, crossings: true, trees3d: false }
    }
}

/// Opens the window (`ui.lifelike`), for the layer given or the active one.
pub(crate) fn open(app: &mut RustGisApp, p: &Value) {
    let given = p.get("layer").and_then(|v| v.as_u64().and_then(|v| u32::try_from(v).ok()));
    let st = &mut app.ui.lifelike;
    st.open = true;
    st.layer = given;
}

/// The styling pane's way in.
pub(crate) fn row(app: &mut RustGisApp, ui: &mut Ui, id: u32) {
    if ui.small_button(tl!("Lifelike Styles…")).on_hover_text(tl!("Roads, rivers, fields, paving and trees as they look")).clicked() {
        open(app, &json!({"layer": id}));
    }
}

fn layer(app: &RustGisApp) -> Option<(u32, GeometryType)> {
    let m = app.session.map();
    let fits = |l: &&rustgis_engine::map::Layer| !l.is_raster() && !l.graphics;
    let l = app.ui.lifelike.layer.and_then(|id| m.layer(id)).filter(fits);
    let l = l.or_else(|| app.session.active_layer.and_then(|id| m.layer(id)).filter(fits)).or_else(|| m.layers.iter().find(fits))?;
    Some((l.id, l.geometry_type()))
}

/// The window.
pub(crate) fn window(app: &mut RustGisApp, ctx: &egui::Context) {
    if !app.ui.lifelike.open {
        return;
    }
    let mut open = true;
    let screen = ctx.content_rect();
    egui::Window::new(tl!("Lifelike Styles"))
        .id(egui::Id::unique("lifelike_styles"))
        .open(&mut open)
        .collapsible(true)
        .resizable(false)
        .default_width(364.0)
        .default_pos(screen.right_top() + vec2(-400.0, 96.0))
        .show(ctx, |ui| {
            let most = (screen.height() - 190.0).clamp(200.0, 620.0);
            egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, |ui| body(app, ui));
        });
    app.ui.lifelike.open &= open;
}

fn body(app: &mut RustGisApp, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
    let Some((id, kind)) = layer(app) else {
        ui.label(tl!("Add a layer of roads, areas or points first"));
        return;
    };
    let names: Vec<(u32, String)> =
        app.session.map().layers.iter().filter(|l| !l.is_raster() && !l.graphics).map(|l| (l.id, l.name.clone())).collect();
    let shown = names.iter().find(|n| n.0 == id).map(|n| n.1.clone()).unwrap_or_default();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("lifelike_layer").selected_text(shown).width(196.0).show_ui(ui, |ui| {
            for (i, n) in &names {
                if ui.selectable_label(*i == id, n).clicked() {
                    let st = &mut app.ui.lifelike;
                    st.layer = Some(*i);
                    st.style.clear();
                }
            }
        });
        if kind == GeometryType::Polyline
            && ui
                .small_button(tl!("By Road Class"))
                .on_hover_text(tl!("Each class of road in its own style, from the field that holds it"))
                .clicked()
        {
            app.ui.lifelike.style = "byClass".into();
            app.ui.lifelike.size = 22.0;
            apply(app, id);
        }
        if ui.small_button(tl!("Plain")).on_hover_text(tl!("The plain symbol again")).clicked() {
            app.ui.lifelike.style = "none".into();
            apply(app, id);
        }
    });
    let styles: &[(&'static str, &'static str)] = match kind {
        GeometryType::Polyline => &LINES,
        GeometryType::Polygon => &AREAS,
        _ => &POINTS,
    };
    if let Some(style) = cards(app, ui, kind, styles) {
        let st = &mut app.ui.lifelike;
        st.style = style.to_string();
        st.make = usual(style).unwrap_or(Value::Null);
        st.size = st.make["size"].as_f64().unwrap_or(0.0);
        st.build.width = st.make["width"].as_f64().unwrap_or(7.0);
        apply(app, id);
    }
    let style = app.ui.lifelike.style.clone();
    if style.is_empty() || style == "none" {
        return;
    }
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(tl!("Size"));
        let most = if kind == GeometryType::Polygon { 120.0 } else { 80.0 };
        let mut size = app.ui.lifelike.size;
        let shown = |v: f64, _: std::ops::RangeInclusive<usize>| if v < 2.0 { tl!("Usual").to_string() } else { format!("{v:.0} pt") };
        let r = ui.add(egui::Slider::new(&mut size, 0.0..=most).step_by(1.0).custom_formatter(shown));
        app.ui.lifelike.size = size;
        changed |= r.drag_stopped() || (r.changed() && !r.dragged());
    });
    if is_road(&style) {
        changed |= make(app, ui);
        if changed {
            apply(app, id);
        }
        ui.separator();
        build(app, ui, id);
    } else if changed {
        apply(app, id);
    }
}

/// The styles as pictures; the one clicked. One picture is drawn a frame, and kept.
fn cards(app: &RustGisApp, ui: &mut Ui, kind: GeometryType, styles: &[(&'static str, &'static str)]) -> Option<&'static str> {
    let mut picked = None;
    let mut drew = false;
    let ppp = f64::from(ui.ctx().pixels_per_point().clamp(1.0, 2.0));
    let ink = ui.visuals().text_color();
    let accent = ui.visuals().selection.stroke.color;
    let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
    for row in styles.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for &(id, name) in row {
                let (r, resp) = ui.allocate_exact_size(CARD + vec2(0.0, 15.0), Sense::click());
                let on = app.ui.lifelike.style == id;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(name)));
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let key = egui::Id::unique(("lifelike", format!("{kind:?}"), id));
                let mut tex = ui.data(|d| d.get_temp::<egui::TextureHandle>(key));
                if tex.is_none() && !drew {
                    drew = true;
                    let (w, h) = ((f64::from(CARD.x) * ppp).round() as u32, (f64::from(CARD.y) * ppp).round() as u32);
                    if let Some(data) = picture(kind, id, (w, h), ppp) {
                        let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &data);
                        let t = ui.ctx().load_texture(id, img, egui::TextureOptions::LINEAR);
                        ui.data_mut(|d| d.insert_temp(key, t.clone()));
                        tex = Some(t);
                    }
                    ui.ctx().request_repaint();
                }
                let at = Rect::from_min_size(r.min, CARD);
                if let Some(t) = tex {
                    ui.painter().image(t.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let edge = if on || resp.hovered() || resp.has_focus() {
                    Stroke::new(if on { 2.0 } else { 1.0 }, accent)
                } else {
                    Stroke::new(1.0, line)
                };
                ui.painter().rect_stroke(at, CornerRadius::same(3), edge, StrokeKind::Inside);
                let font = if on { semibold(10.0) } else { regular(10.0) };
                let text = ui.painter().layout_no_wrap(tl!(name).to_string(), font, ink);
                let left = (r.center().x - text.size().x / 2.0).max(r.min.x);
                ui.painter().with_clip_rect(r).galley(pos2(left, at.max.y + 1.0), text, ink);
                if resp.on_hover_text(tl!(name)).clicked() {
                    picked = Some(id);
                }
            }
        });
    }
    picked
}

fn choose(ui: &mut Ui, id: &str, now: &mut Value, list: &[(&str, &str)]) -> bool {
    let was = now.as_str().unwrap_or_default().to_string();
    let name = list.iter().find(|x| x.0 == was).map_or("", |x| x.1);
    egui::ComboBox::from_id_salt(id).selected_text(tl!(name)).width(104.0).show_ui(ui, |ui| {
        for (v, n) in list {
            if ui.selectable_label(was == *v, tl!(*n)).clicked() {
                *now = json!(v);
            }
        }
    });
    *now != json!(was)
}

/// A road's surface, lanes, median and sides; whether any changed.
fn make(app: &mut RustGisApp, ui: &mut Ui) -> bool {
    let m = &mut app.ui.lifelike.make;
    let before = m.clone();
    egui::Grid::new("lifelike_make").num_columns(4).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
        ui.label(tl!("Surface"));
        choose(ui, "lifelike_surface", &mut m["surface"], &SURFACES);
        ui.label(tl!("Lanes"));
        let mut lanes = m["lanes"].as_u64().unwrap_or(2);
        ui.add(egui::DragValue::new(&mut lanes).range(1..=6));
        m["lanes"] = json!(lanes);
        ui.end_row();
        ui.label(tl!("Road Middle"));
        choose(ui, "lifelike_median", &mut m["median"], &[("none", "None"), ("double", "Double Line"), ("green", "Planted")]);
        ui.label(tl!("Sidewalks"));
        choose(ui, "lifelike_walk", &mut m["sidewalk"], &[("both", "Both Sides"), ("left", "Left"), ("right", "Right"), ("none", "None")]);
        ui.end_row();
    });
    ui.horizontal(|ui| {
        let mut on = m["markings"].as_bool().unwrap_or(false);
        ui.checkbox(&mut on, tl!("Markings"));
        m["markings"] = json!(on);
        let mut trees = m["trees"].as_f64().unwrap_or(0.0) > 0.0;
        if ui.checkbox(&mut trees, tl!("Street Trees")).changed() {
            m["trees"] = json!(if trees { 9.0 } else { 0.0 });
        }
    });
    *m != before
}

/// What both commands take of a road's make.
fn asked(st: &State) -> Value {
    let mut p = json!({"style": st.style});
    for k in ["surface", "lanes", "sidewalk", "median", "markings"] {
        if !st.make[k].is_null() {
            p[k] = st.make[k].clone();
        }
    }
    p
}

fn apply(app: &mut RustGisApp, id: u32) {
    let st = &app.ui.lifelike;
    let mut p = if is_road(&st.style) { asked(st) } else { json!({"style": st.style}) };
    if is_road(&st.style) {
        p["trees"] = json!(st.make["trees"].as_f64().unwrap_or(0.0) > 0.0);
    }
    if st.size >= 2.0 && st.style != "none" {
        p["size"] = json!(st.size.max(if app.session.map().layer(id).is_some_and(|l| l.geometry_type() == GeometryType::Polygon) {
            6.0
        } else {
            3.0
        }));
    }
    p["layer"] = json!(id);
    if let Err(e) = app.run_by_user("layer.lifelike", p) {
        app.session.notify(e, true);
    }
}

/// Building the streets at their real size.
fn build(app: &mut RustGisApp, ui: &mut Ui, id: u32) {
    let st = &mut app.ui.lifelike;
    let mut go = false;
    ui.label(RichText::new(tl!("Real Size")).font(semibold(12.5)));
    ui.horizontal(|ui| {
        ui.label(tl!("Width"));
        ui.add(egui::DragValue::new(&mut st.build.width).range(2.0..=60.0).speed(0.1).max_decimals(1).suffix(" m"));
        ui.label(tl!("Corners"));
        ui.add(egui::DragValue::new(&mut st.build.corner).range(0.0..=20.0).speed(0.1).max_decimals(1).suffix(" m"));
        ui.checkbox(&mut st.build.crossings, tl!("Crossings"));
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut st.build.lamps, tl!("Lamps"));
        ui.checkbox(&mut st.build.trees3d, tl!("3D Trees"));
        let hint = tl!(
            "Road, kerbs, sidewalks, markings and trees as layers at their real size, along the layer's lines (the selected ones, if any)"
        );
        go = ui.button(tl!("Build Streets")).on_hover_text(hint).clicked();
    });
    if !go {
        return;
    }
    let mut p = asked(st);
    p["layer"] = json!(id);
    p["width"] = json!(st.build.width);
    p["corner"] = json!(st.build.corner);
    p["crossings"] = json!(st.build.crossings);
    p["lamps"] = json!(if st.build.lamps { 25.0 } else { 0.0 });
    p["trees"] = st.make["trees"].clone();
    p["trees3d"] = json!(st.build.trees3d);
    match app.run_by_user("road.build", p) {
        Ok(r) => {
            let text = crate::i18n::fmt(
                "Streets built: {km} km, {n} junctions, {area} m² of road",
                &[
                    ("km", &format!("{:.2}", r["length"].as_f64().unwrap_or(0.0) / 1000.0)),
                    ("n", &r["junctions"].to_string()),
                    ("area", &format!("{:.0}", r["roadArea"].as_f64().unwrap_or(0.0))),
                ],
            );
            app.session.notify(text, false);
        }
        Err(e) => app.session.notify(e, true),
    }
}
