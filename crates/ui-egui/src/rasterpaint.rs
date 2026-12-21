//! Raster Paint on the map: brushes for a raster layer, as an image editor's. Paint sets a value
//! (a land-cover class, an elevation), Erase makes pixels no-data, Blur smooths (a DEM's noise),
//! Sharpen brings detail out (a Sentinel-2 scene) and Pick reads a value off the raster. Each
//! stroke runs `raster.paint`, one undo step; with "Paint a copy" the first stroke copies the layer
//! and the rest paint the copy, so the original stays as it was.

use egui::{Color32, Pos2, Rect, Stroke, Ui, pos2, vec2};
use rustgis_engine::geom::Coord;
use serde_json::json;

use crate::RustGisApp;
use crate::mapview::{lonlat_to_screen, screen_to_lonlat};

/// A brush.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Brush {
    #[default]
    Paint,
    Erase,
    Blur,
    Sharpen,
    Pick,
}

impl Brush {
    const ALL: [Brush; 5] = [Brush::Paint, Brush::Erase, Brush::Blur, Brush::Sharpen, Brush::Pick];

    fn label(self) -> &'static str {
        match self {
            Brush::Paint => "Paint",
            Brush::Erase => "Erase",
            Brush::Blur => "Blur",
            Brush::Sharpen => "Sharpen",
            Brush::Pick => "Pick",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Brush::Paint => "Sets the pixels to the value (a class, an elevation)",
            Brush::Erase => "Makes the pixels no-data",
            Brush::Blur => "Smooths the pixels, as a DEM's noise",
            Brush::Sharpen => "Brings the pixels' detail out; it adds no real detail",
            Brush::Pick => "Click the raster to take its value for Paint",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Brush::Paint | Brush::Pick => "paint",
            Brush::Erase => "erase",
            Brush::Blur => "blur",
            Brush::Sharpen => "sharpen",
        }
    }
}

/// Raster Paint's settings and the stroke being drawn.
pub struct State {
    pub on: bool,
    pub brush: Brush,
    /// The brush's radius on screen, in points.
    pub size: f32,
    /// 0 to 1.
    pub strength: f32,
    /// What Paint sets, as typed.
    pub value: String,
    /// The band painted, from 1; 0 for all.
    pub band: usize,
    /// Whether strokes paint a copy (the original kept).
    pub copy: bool,
    /// The layer painted: the one chosen, or its copy once made.
    pub layer: String,
    /// The layer the copy was made from, and the copy's name.
    pub copied: Option<(String, String)>,
    pub folded: bool,
    stroke: Vec<Coord>,
    last: Option<Pos2>,
}

impl Default for State {
    fn default() -> Self {
        State {
            on: false,
            brush: Brush::Paint,
            size: 18.0,
            strength: 0.5,
            value: String::new(),
            band: 0,
            copy: true,
            layer: String::new(),
            copied: None,
            folded: false,
            stroke: Vec::new(),
            last: None,
        }
    }
}

/// Turns Raster Paint on for the raster layer chosen in the Layers panel (or off).
pub fn toggle(app: &mut RustGisApp) {
    if app.ui.raster_paint.on {
        app.ui.raster_paint.on = false;
        return;
    }
    let chosen = app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| l.is_raster()).map(|l| l.name.clone());
    let first = || app.session.map().layers.iter().rev().find(|l| l.is_raster()).map(|l| l.name.clone());
    let Some(layer) = chosen.or_else(first) else {
        app.session.notify(tl!("Add a raster layer to paint on first."), true);
        return;
    };
    let s = &mut app.ui.raster_paint;
    if s.layer != layer && s.copied.as_ref().is_none_or(|(from, to)| *from != layer && *to != layer) {
        s.copied = None;
        s.band = 0;
    }
    s.layer = layer;
    s.on = true;
    s.folded = false;
}

/// Whether Raster Paint is on with a raster to paint.
fn ready(app: &mut RustGisApp) -> bool {
    if !app.ui.raster_paint.on {
        return false;
    }
    let s = &app.ui.raster_paint;
    if app.session.map().layer_by_name(&s.layer).is_some_and(|l| l.is_raster()) {
        return true;
    }
    // The layer went (removed, renamed, another map): the brushes go with it.
    app.ui.raster_paint.on = false;
    app.ui.raster_paint.stroke.clear();
    false
}

/// Takes the map's pointer while Raster Paint is on: a drag paints, a click dabs or picks. The
/// wheel and two fingers still zoom, the middle button still pans. Whether it took it.
pub(crate) fn interact(app: &mut RustGisApp, ui: &Ui, resp: &egui::Response, rect: Rect) -> bool {
    if !ready(app) {
        return false;
    }
    let hover = resp.hover_pos();
    if hover.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
        app.ui.raster_paint.stroke.clear();
        app.ui.raster_paint.on = false;
        return true;
    }
    let brush = app.ui.raster_paint.brush;
    let at = resp.interact_pointer_pos();
    if brush == Brush::Pick {
        if resp.clicked()
            && let Some(c) = at.and_then(|p| screen_to_lonlat(app, rect, p))
        {
            pick(app, c);
        }
        return true;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked() {
        app.ui.raster_paint.stroke.clear();
        app.ui.raster_paint.last = None;
    }
    if (resp.dragged_by(egui::PointerButton::Primary) || resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked())
        && let Some(p) = at
    {
        let far = app.ui.raster_paint.last.is_none_or(|l| (l - p).length() > 2.0);
        if far
            && app.ui.raster_paint.stroke.len() < 20_000
            && let Some(c) = screen_to_lonlat(app, rect, p)
        {
            app.ui.raster_paint.stroke.push(c);
            app.ui.raster_paint.last = Some(p);
        }
        ui.ctx().request_repaint();
    }
    if resp.drag_stopped() || resp.clicked() {
        let centre = at.or(app.ui.raster_paint.last);
        stroke_done(app, rect, centre);
    }
    true
}

/// Runs the stroke drawn, its brush measured on the ground at `centre`.
fn stroke_done(app: &mut RustGisApp, rect: Rect, centre: Option<Pos2>) {
    let s = &mut app.ui.raster_paint;
    let stroke = std::mem::take(&mut s.stroke);
    s.last = None;
    let Some(centre) = centre.filter(|_| !stroke.is_empty()) else { return };
    let size = s.size;
    let Some(radius) = ground_metres(app, rect, centre, size) else {
        app.session.notify(tl!("The brush can't be measured on the ground here"), true);
        return;
    };
    let s = &app.ui.raster_paint;
    let mut p = json!({
        "layer": s.layer,
        "stroke": stroke.iter().map(|c| [c.x, c.y]).collect::<Vec<_>>(),
        "tool": s.brush.code(),
        "radius": radius,
    });
    if s.band > 0 {
        p["band"] = json!(s.band);
    }
    match s.brush {
        Brush::Paint => {
            let Ok(v) = s.value.trim().parse::<f64>() else {
                app.session.notify(tl!("Type the value to paint, or take one with Pick"), true);
                return;
            };
            p["value"] = json!(v);
        }
        Brush::Blur | Brush::Sharpen => p["strength"] = json!(s.strength),
        Brush::Erase | Brush::Pick => {}
    }
    // The first stroke with "Paint a copy" makes the copy; the rest paint it.
    let copy_name = if s.copy && s.copied.is_none() {
        let name = crate::i18n::fmt("{name} edited", &[("name", &s.layer)]);
        p["into"] = json!(name);
        Some(name)
    } else {
        None
    };
    match app.run("raster.paint", p) {
        Ok(v) => {
            if let Some(made) = copy_name.and_then(|_| v.get("layer").and_then(|l| l.as_str()).map(str::to_string)) {
                let from = std::mem::replace(&mut app.ui.raster_paint.layer, made.clone());
                app.ui.raster_paint.copied = Some((from, made));
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The ground distance `size` points east of `p`, in metres.
fn ground_metres(app: &RustGisApp, rect: Rect, p: Pos2, size: f32) -> Option<f64> {
    let a = screen_to_lonlat(app, rect, p)?;
    let b = screen_to_lonlat(app, rect, p + vec2(size, 0.0)).or_else(|| screen_to_lonlat(app, rect, p - vec2(size, 0.0)))?;
    let k = 111_320.0;
    let dx = (b.x - a.x) * k * ((a.y + b.y) / 2.0).to_radians().cos();
    let dy = (b.y - a.y) * k;
    let m = (dx * dx + dy * dy).sqrt();
    (m.is_finite() && m > 0.0).then_some(m)
}

/// Takes the value under `c` for Paint, and switches to Paint.
fn pick(app: &mut RustGisApp, c: Coord) {
    let s = &app.ui.raster_paint;
    let band = s.band.saturating_sub(1);
    let found = app.session.map().layer_by_name(&s.layer).and_then(|l| l.raster.as_ref()).and_then(|r| r.data.clone()).and_then(|r| {
        let w = r.transformer().from_lonlat(c)?;
        let (col, row) = r.transform.to_pixel(w);
        if col < 0.0 || row < 0.0 || col >= f64::from(r.width) || row >= f64::from(r.height) {
            return None;
        }
        let v = *r.bands.get(band)?.data.get(row as usize * r.width as usize + col as usize)?;
        Some((v, r.nodata))
    });
    match found {
        Some((v, nodata)) if v.is_finite() && nodata.is_none_or(|n| f64::from(v) != n) => {
            app.ui.raster_paint.value = if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v}") };
            app.ui.raster_paint.brush = Brush::Paint;
        }
        Some(_) => app.session.notify(tl!("That pixel is no-data"), true),
        None => app.session.notify(tl!("No pixel of the raster there"), true),
    }
}

/// The brush's outline under the pointer, the stroke being drawn, and the brushes' bar.
pub(crate) fn overlay(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, rect: Rect) {
    if !ready(app) {
        return;
    }
    let s = &app.ui.raster_paint;
    let size = s.size;
    let pts: Vec<Pos2> = s.stroke.iter().filter_map(|c| lonlat_to_screen(app, rect, *c)).collect();
    let tint = match s.brush {
        Brush::Erase => Color32::from_rgba_unmultiplied(230, 70, 70, 70),
        Brush::Blur => Color32::from_rgba_unmultiplied(90, 160, 240, 60),
        Brush::Sharpen => Color32::from_rgba_unmultiplied(250, 190, 60, 60),
        _ => Color32::from_rgba_unmultiplied(80, 200, 120, 70),
    };
    if pts.len() > 1 {
        p.add(egui::Shape::line(pts.clone(), Stroke::new(size * 2.0, tint)));
    }
    for q in pts.first().into_iter().chain(pts.last()) {
        p.circle_filled(*q, size, tint);
    }
    if let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|q| rect.contains(*q)) {
        if s.brush == Brush::Pick {
            p.circle_stroke(at, 6.0, Stroke::new(2.0, Color32::BLACK));
            p.circle_stroke(at, 6.0, Stroke::new(1.0, Color32::WHITE));
        } else {
            p.circle_stroke(at, size, Stroke::new(2.5, Color32::from_black_alpha(160)));
            p.circle_stroke(at, size, Stroke::new(1.2, Color32::WHITE));
            p.line_segment([at - vec2(3.0, 0.0), at + vec2(3.0, 0.0)], Stroke::new(1.0, Color32::WHITE));
            p.line_segment([at - vec2(0.0, 3.0), at + vec2(0.0, 3.0)], Stroke::new(1.0, Color32::WHITE));
        }
    }
    bar(app, ui, rect);
}

/// The brushes' bar over the map's top left: compact, foldable.
fn bar(app: &mut RustGisApp, ui: &mut Ui, rect: Rect) {
    let bands: Vec<String> = app
        .session
        .map()
        .layer_by_name(&app.ui.raster_paint.layer)
        .and_then(|l| l.raster.as_ref())
        .and_then(|r| r.data.as_ref())
        .map(|r| {
            r.bands
                .iter()
                .enumerate()
                .map(|(i, b)| if b.name.trim().is_empty() { format!("{}", i + 1) } else { format!("{} {}", i + 1, b.name) })
                .collect()
        })
        .unwrap_or_default();
    egui::Area::new(egui::Id::unique("raster_paint_bar"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(rect.min.x + 8.0, rect.min.y + 8.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                ui.spacing_mut().button_padding = vec2(5.0, 1.0);
                let s = &mut app.ui.raster_paint;
                ui.horizontal(|ui| {
                    let fold = if s.folded { "▸" } else { "▾" };
                    if ui
                        .small_button(fold)
                        .on_hover_text(if s.folded { tl!("Show the brushes") } else { tl!("Fold the brushes") })
                        .clicked()
                    {
                        s.folded = !s.folded;
                    }
                    ui.label(egui::RichText::new(tl!("Raster Paint")).strong().small());
                    ui.label(egui::RichText::new(s.layer.as_str()).small().weak());
                    if ui.small_button("✕").on_hover_text(tl!("Stop painting (Esc)")).clicked() {
                        s.on = false;
                    }
                });
                if s.folded {
                    return;
                }
                ui.horizontal(|ui| {
                    for b in Brush::ALL {
                        ui.selectable_value(&mut s.brush, b, egui::RichText::new(tl!(b.label())).small()).on_hover_text(tl!(b.hint()));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tl!("Size")).small());
                    ui.add(egui::Slider::new(&mut s.size, 3.0..=120.0).show_value(false)).on_hover_text(tl!("The brush's size on screen"));
                    if matches!(s.brush, Brush::Blur | Brush::Sharpen) {
                        ui.label(egui::RichText::new(tl!("Strength")).small());
                        ui.add(egui::Slider::new(&mut s.strength, 0.05..=1.0).show_value(false));
                    }
                });
                ui.horizontal(|ui| {
                    if s.brush == Brush::Paint {
                        ui.label(egui::RichText::new(tl!("Value")).small());
                        ui.add(egui::TextEdit::singleline(&mut s.value).desired_width(56.0).hint_text(tl!("e.g. 3")));
                    }
                    if bands.len() > 1 {
                        let shown =
                            if s.band == 0 { tl!("All bands").to_string() } else { bands.get(s.band - 1).cloned().unwrap_or_default() };
                        egui::ComboBox::from_id_salt("raster_paint_band").selected_text(shown).width(90.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.band, 0, tl!("All bands"));
                            for (i, b) in bands.iter().enumerate() {
                                ui.selectable_value(&mut s.band, i + 1, b.as_str());
                            }
                        });
                    }
                    let locked = s.copied.is_some();
                    ui.add_enabled(!locked, egui::Checkbox::new(&mut s.copy, egui::RichText::new(tl!("Paint a copy")).small()))
                        .on_hover_text(tl!("The first stroke copies the layer and paints the copy; the original stays as it was"));
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_paints_a_copy_and_pick_takes_a_value() {
        let mut app = RustGisApp::with_sample();
        let gt = rustgis_engine::data::raster::GeoTransform { origin_x: 100.0, origin_y: 12.0, pixel_width: 0.01, pixel_height: -0.01 };
        let r = rustgis_engine::data::raster::Raster::new(
            "lc",
            50,
            50,
            vec![vec![2.0; 2500]],
            gt,
            rustgis_engine::data::raster::Crs::LonLat,
            None,
            rustgis_engine::data::raster::ColorHint::Gray,
            "Byte",
        );
        let Ok(r) = r else { return };
        app.session.map_mut().add_raster("lc", rustgis_engine::map::raster::RasterLayer::from_path(r, "lc.tif"));
        let id = app.session.map().layer_by_name("lc").map(|l| l.id);
        app.session.active_layer = id;
        toggle(&mut app);
        assert!(app.ui.raster_paint.on);
        pick(&mut app, Coord::new(100.25, 11.75));
        assert_eq!(app.ui.raster_paint.value, "2");
        app.ui.raster_paint.value = "5".into();
        app.ui.raster_paint.stroke = vec![Coord::new(100.25, 11.75)];
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        app.session.map_mut().camera.center = Coord::new(100.25, 11.75);
        if ground_metres(&app, rect, pos2(400.0, 300.0), 18.0).is_none() {
            return;
        }
        stroke_done(&mut app, rect, Some(pos2(400.0, 300.0)));
        let copy = app.ui.raster_paint.copied.clone();
        assert!(copy.as_ref().is_some_and(|(from, to)| from == "lc" && to.starts_with("lc")), "{copy:?}");
        assert_ne!(app.ui.raster_paint.layer, "lc");
        pick(&mut app, Coord::new(100.25, 11.75));
        assert_eq!(app.ui.raster_paint.value, "5", "the copy is painted");
    }
}
