//! The Layer Explorer: the map's layers around a place, each on a slab of its own, stacked apart
//! in an oblique view in place of the map, the whole map at the bottom. Drag it to turn and tilt
//! it, scroll to spread or close the stack, point at a slab to bring it forward, click one to lift
//! it out; the settings at the side choose the place, the radius, the layers and the look, and Add
//! to Layout puts the diagram on a page (`layout.addExploded`), where it follows its map frame. The
//! Layer Room (`layerroom`) shows the same layers as sheets of glass over a table.

use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::geom::Coord;
use rustgis_engine::map::layout::{EXPLODED_RADII, SlabShape};
use rustgis_engine::render::layout::{
    ExplodedLook, ExplodedPlaces, SlabPicture, SlabSource, compose_pixmap, distance_text, draw_clear_slabs, draw_slabs, slab_camera,
    slab_color, view_radius,
};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::layerroom::{LayerRoom, Stand};
use crate::theme::{Tokens, regular, semibold};

/// The height of the bar over the diagram (points).
const BAR_H: f32 = 44.0;

/// What the slabs were drawn for: redrawn when any of it changes.
#[derive(Clone, PartialEq)]
struct SlabKey {
    map: u64,
    revision: u64,
    sources: Vec<SlabSource>,
    center: (u64, u64),
    radius: u64,
    imagery: bool,
    side: u32,
    room: bool,
}

/// The slabs as drawn, and when.
struct Drawn {
    key: SlabKey,
    slabs: Vec<SlabPicture>,
    attribution: Vec<String>,
    pending: bool,
    at: web_time::Instant,
    /// Counts the drawings, so the stack is composed again after each.
    generation: u64,
}

/// The Layer Explorer's settings and what it has drawn.
pub struct ExplodeState {
    pub open: bool,
    /// The place (map coordinates) and the radius around it (metres); `None` until opened.
    pub center: Option<Coord>,
    pub radius: f64,
    /// The layers ticked off: shown on the map, left out of the stack.
    pub hidden: Vec<u32>,
    pub spacing: f32,
    pub tilt: f32,
    pub rotation: f32,
    pub shape: SlabShape,
    pub composite: bool,
    pub imagery: bool,
    pub guides: bool,
    /// The site plan: the whole map alone, seen from straight above.
    pub plan: bool,
    pub lifted: Option<usize>,
    pub spin: bool,
    /// The stack spreading out (0 closed to 1 spread), while it does.
    anim: Option<f32>,
    drawn: Option<Drawn>,
    texture: Option<(egui::TextureHandle, u64)>,
    places: ExplodedPlaces,
    generations: u64,
    /// On a narrow screen, the settings are shown under the diagram.
    pub settings_open: bool,
    /// How far apart the stack is (0 together, 1 apart) and where it is going: Pull Apart and Put
    /// Together move it there in a second and a half.
    pub apart: f32,
    pub apart_to: f32,
    /// The slab isolated (tapped in the list): the others fade behind it.
    pub isolated: Option<usize>,
    /// The tour: the stack turning slowly, one slab after another brought forward (which one,
    /// and how long it has been).
    pub tour: Option<(usize, f32)>,
    /// The layers made see-through in the stack (layer id, opacity).
    pub opacity: Vec<(u32, f32)>,
    /// Seen as sheets of glass in the Layer Room.
    pub room: bool,
    pub glass: LayerRoom,
}

impl Default for ExplodeState {
    fn default() -> Self {
        ExplodeState {
            open: false,
            center: None,
            radius: 0.0,
            hidden: Vec::new(),
            spacing: 0.45,
            tilt: 40.0,
            rotation: 0.0,
            shape: SlabShape::Circle,
            composite: true,
            imagery: false,
            guides: true,
            plan: false,
            lifted: None,
            spin: false,
            anim: None,
            drawn: None,
            texture: None,
            places: ExplodedPlaces::default(),
            generations: 0,
            settings_open: false,
            apart: 0.0,
            apart_to: 1.0,
            isolated: None,
            tour: None,
            opacity: Vec::new(),
            room: false,
            glass: LayerRoom::default(),
        }
    }
}

/// `ui.layerExplorer`: opens the explorer on the map's centre (a third of the view's narrower side
/// around it), or closes it.
pub fn toggle(app: &mut RustGisApp) {
    let st = &mut app.ws.explode;
    if st.open {
        st.open = false;
        st.drawn = None;
        st.texture = None;
        st.glass.rest();
        return;
    }
    st.open = true;
    st.anim = None;
    st.apart = 0.0;
    st.apart_to = 1.0;
    st.isolated = None;
    st.tour = None;
    st.lifted = None;
    st.plan = false;
    use_view_centre(app);
}

/// `ui.layerRoom`: the explorer's layers as sheets of glass in a room, or back to the map from it.
pub fn toggle_room(app: &mut RustGisApp) {
    let st = &mut app.ws.explode;
    if st.open && !st.room {
        enter(st, true);
        return;
    }
    st.room = true;
    st.glass.look_again();
    toggle(app);
}

/// Into the room, or out of it to the diagram.
fn enter(st: &mut ExplodeState, room: bool) {
    st.room = room;
    st.settings_open = false;
    (st.plan, st.lifted, st.drawn) = (false, None, None);
    if room {
        st.glass.look_again();
    }
}

/// The study area set to the map view's centre, its radius a third of the view's narrower side.
fn use_view_centre(app: &mut RustGisApp) {
    let (w, h) = app.session.view_size;
    let m = app.session.map();
    let cam = m.camera;
    let r = view_radius(m, &cam, w.max(100.0), h.max(100.0)) * 0.66;
    let st = &mut app.ws.explode;
    st.center = Some(cam.center);
    st.radius = r.clamp(EXPLODED_RADII.0, EXPLODED_RADII.1);
}

/// The slabs: each layer the map shows and the explorer keeps, top first, and the whole map.
fn sources(app: &RustGisApp) -> Vec<SlabSource> {
    let m = app.session.map();
    let st = &app.ws.explode;
    let mut out: Vec<SlabSource> = m
        .layers
        .iter()
        .filter(|l| m.shows(l) && !st.hidden.contains(&l.id))
        .take(11)
        .enumerate()
        .map(|(i, l)| SlabSource { name: l.name.clone(), layers: vec![l.id], whole: false, color: slab_color(m, &[l.id], false, i) })
        .collect();
    if st.composite {
        let all: Vec<u32> = m.layers.iter().filter(|l| m.shows(l)).map(|l| l.id).collect();
        let color = slab_color(m, &all, true, 0);
        out.push(SlabSource { name: tl!("All together").to_string(), layers: all, whole: true, color });
    }
    out
}

/// Draws the explorer in `ui` in place of the map.
pub fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let rect = ui.available_rect_before_wrap();
    let paper = if t.dark { Color32::from_rgb(0x1E, 0x1F, 0x22) } else { Color32::from_rgb(0xF4, 0xF2, 0xED) };
    ui.painter().rect_filled(rect, 0.0, paper);
    let narrow = rect.width() < 720.0;
    if app.ws.explode.room {
        glass_room(app, ui, rect, narrow, t);
        return;
    }
    let (panel, diagram) = if narrow {
        let h = if app.ws.explode.settings_open { (rect.height() * 0.5).max(180.0) } else { 40.0 };
        let (top, bottom) = rect.split_top_bottom_at_y(rect.max.y - h);
        (bottom, top)
    } else {
        let (left, right) = rect.split_left_right_at_x(rect.min.x + 300.0);
        (left, right)
    };
    settings(app, ui, panel, narrow, t);
    stack(app, ui, diagram, t);
}

/// The room with the layers in it, its few buttons over it, and the settings at its side when they
/// are asked for.
fn glass_room(app: &mut RustGisApp, ui: &mut Ui, rect: Rect, narrow: bool, t: &Tokens) {
    let mut canvas = rect;
    if app.ws.explode.settings_open {
        let (panel, rest) = if narrow {
            let (top, bottom) = rect.split_top_bottom_at_y(rect.max.y - (rect.height() * 0.5).max(180.0));
            (bottom, top)
        } else {
            rect.split_left_right_at_x(rect.min.x + 300.0)
        };
        canvas = rest;
        settings(app, ui, panel, narrow, t);
        if !app.ws.explode.room || !app.ws.explode.open {
            return;
        }
    }
    let st = &mut app.ws.explode;
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    pace(st, ui, dt);
    let ppp = ui.ctx().pixels_per_point();
    let side = ((canvas.width().min(canvas.height() * 1.4) * ppp / 128.0).ceil() * 128.0).clamp(384.0, 1536.0);
    let srcs = draw_sheets(app, ui, side, ppp);
    let st = &mut app.ws.explode;
    let smooth = |a: f32| a * a * (3.0 - 2.0 * a);
    let opacity = opacities(st, &srcs);
    let stand = Stand { apart: smooth(st.apart.clamp(0.0, 1.0)), opacity, alone: st.isolated, spin: st.spin };
    if let Some(d) = &st.drawn {
        st.glass.follow(ui.ctx(), &d.slabs, st.composite, d.generation);
    }
    if let Some(i) = st.glass.show(ui, canvas, &stand) {
        st.isolated = if st.isolated == Some(i) { None } else { Some(i) };
        st.tour = None;
    }
    let credit = st.drawn.as_ref().map(|d| d.attribution.join(", ")).unwrap_or_default();
    if !credit.is_empty() {
        let at = canvas.right_bottom() - vec2(8.0, 5.0);
        ui.painter().text(at, egui::Align2::RIGHT_BOTTOM, credit, regular(10.0), Color32::from_white_alpha(150));
    }
    // Its bar.
    let (mut save, mut leave, mut plain) = (false, false, false);
    let at = Rect::from_min_size(canvas.min + vec2(8.0, 8.0), vec2(canvas.width() - 16.0, 28.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Min)));
    egui::Frame::NONE.fill(t.pane).corner_radius(7.0).inner_margin(egui::Margin::symmetric(5, 3)).show(&mut child, |ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 1.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().slider_width = if narrow { 70.0 } else { 90.0 };
        leave |= ui.button("←").on_hover_text(tl!("Back to the Map")).clicked();
        if ui.selectable_label(st.settings_open, tl!("Layers")).clicked() {
            st.settings_open = !st.settings_open;
        }
        let mut v = st.apart_to;
        let r = ui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false)).on_hover_text(tl!("Flat on the table, or apart"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Flat on the table, or apart")));
        if r.changed() {
            (st.apart, st.apart_to) = (v, v);
        }
        let touring = st.tour.is_some();
        if ui.selectable_label(touring, "▶").on_hover_text(tl!("One layer after another, turning slowly")).clicked() {
            st.tour = if touring { None } else { Some((usize::MAX, 0.0)) };
            (st.spin, st.apart_to) = (!touring, 1.0);
            if touring {
                st.isolated = None;
            }
        }
        if ui.button(tl!("Top")).on_hover_text(tl!("From straight above")).clicked() {
            st.glass.from_above();
        }
        if ui.button("⛶").on_hover_text(tl!("Show All")).clicked() {
            st.glass.look_again();
            st.isolated = None;
        }
        save |= ui.button("PNG").on_hover_text(tl!("Save it as a picture")).clicked();
        plain |= ui.button(tl!("Diagram")).on_hover_text(tl!("The Layer Explorer's plain diagram, to put on a layout")).clicked();
    });
    if plain {
        enter(st, false);
    }
    if save {
        crate::layerroom::save_picture(app, &stand);
    }
    if leave {
        toggle(app);
    }
}

/// How much of each layer shows, as it is set in the list (the whole map's stays).
fn opacities(st: &ExplodeState, srcs: &[SlabSource]) -> Vec<f32> {
    let of = |s: &SlabSource| st.opacity.iter().find(|(l, _)| s.layers == [*l]).map_or(1.0, |(_, o)| *o);
    srcs.iter().map(|s| if s.whole { 1.0 } else { of(s) }).collect()
}

/// The settings: the place and radius, the layers, the look, and what to do with it.
fn settings(app: &mut RustGisApp, ui: &mut Ui, panel: Rect, narrow: bool, t: &Tokens) {
    let fill = if t.dark { t.pane } else { Color32::WHITE };
    ui.painter().rect_filled(panel, 0.0, fill);
    if narrow {
        ui.painter().line_segment([panel.left_top(), panel.right_top()], Stroke::new(1.0, t.border));
    } else {
        ui.painter().line_segment([panel.right_top(), panel.right_bottom()], Stroke::new(1.0, t.border));
    }
    let mut child =
        ui.new_child(egui::UiBuilder::new().max_rect(panel.shrink2(vec2(18.0, 12.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    let ui = &mut child;
    if narrow {
        let open = app.ws.explode.settings_open;
        ui.horizontal(|ui| {
            if ui.button(if open { tl!("Hide Settings") } else { tl!("Settings") }).clicked() {
                app.ws.explode.settings_open = !open;
            }
            if ui.button(tl!("Back to the Map")).clicked() {
                toggle(app);
            }
        });
        if !open {
            return;
        }
        ui.add_space(6.0);
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let caps = |ui: &mut Ui, s: &str| {
            ui.add_space(10.0);
            ui.label(egui::RichText::new(tl!(s)).font(semibold(10.5)).color(t.text_dim));
            ui.add_space(4.0);
        };
        if !narrow {
            ui.label(egui::RichText::new(tl!("LAYER EXPLORER")).font(semibold(10.5)).color(t.text_dim));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tl!("A map, layer by layer.")).font(semibold(26.0)).color(t.text));
            ui.add_space(4.0);
            let name = app.session.map().name.clone();
            ui.label(
                egui::RichText::new(crate::i18n::fmt("Unpack the layers of {map} around a place.", &[("map", &name)]))
                    .font(regular(12.0))
                    .color(t.text_dim),
            );
            ui.separator();
        }
        caps(ui, "01 / STUDY AREA");
        let centre = app.ws.explode.center.and_then(|c| app.session.map().to_lonlat(c));
        if let Some(c) = centre {
            ui.label(
                egui::RichText::new(format!(
                    "{:.4}° {}, {:.4}° {}",
                    c.y.abs(),
                    if c.y < 0.0 { "S" } else { "N" },
                    c.x.abs(),
                    if c.x < 0.0 { "W" } else { "E" }
                ))
                .monospace()
                .size(11.0)
                .color(t.text_dim),
            );
        }
        let st = &mut app.ws.explode;
        let speed = (st.radius * 0.01).max(1.0);
        ui.horizontal(|ui| {
            ui.label(tl!("Radius"));
            ui.add(
                egui::DragValue::new(&mut st.radius)
                    .range(EXPLODED_RADII.0..=EXPLODED_RADII.1)
                    .speed(speed)
                    .custom_formatter(|v, _| distance_text(v)),
            );
        });
        let mut log = st.radius.max(EXPLODED_RADII.0).log10();
        if ui.add(egui::Slider::new(&mut log, EXPLODED_RADII.0.log10()..=EXPLODED_RADII.1.log10()).show_value(false)).changed() {
            st.radius = 10f64.powf(log);
        }
        if ui
            .button(tl!("Use the Map's Centre"))
            .on_hover_text(tl!("The place in the middle of the map view, and a radius a third of the view"))
            .clicked()
        {
            use_view_centre(app);
        }
        caps(ui, "02 / LAYERS");
        let srcs = sources(app);
        let st = &mut app.ws.explode;
        // Play the tour; pull the stack apart; put it together.
        ui.horizontal_wrapped(|ui| {
            let touring = st.tour.is_some();
            if ui
                .button(if touring { tl!("■ Stop the Tour") } else { tl!("▶ Play Tour") })
                .on_hover_text(tl!("Pull the stack apart, turn it slowly and bring each layer forward in turn"))
                .clicked()
            {
                st.tour = if touring { None } else { Some((usize::MAX, 0.0)) };
                st.spin = !touring;
                st.apart_to = 1.0;
                st.plan = false;
                if touring {
                    st.isolated = None;
                }
            }
            if ui.button(tl!("⇕ Pull Apart")).clicked() {
                st.apart_to = 1.0;
                st.plan = false;
            }
            if ui.button(tl!("⇣ Put Together")).clicked() {
                st.apart_to = 0.0;
                st.lifted = None;
            }
        });
        let shown: Vec<(u32, String)> = {
            let m = app.session.map();
            m.layers.iter().filter(|l| m.shows(l)).map(|l| (l.id, l.name.clone())).collect()
        };
        let st = &mut app.ws.explode;
        if shown.is_empty() {
            ui.label(egui::RichText::new(tl!("The map shows no layers: turn some on in the Contents.")).color(t.text_dim));
        } else {
            ui.horizontal(|ui| {
                if ui.small_button(tl!("☑ Select All")).clicked() {
                    st.hidden.clear();
                    st.lifted = None;
                }
                if ui.small_button(tl!("☐ Select None")).clicked() {
                    st.hidden = shown.iter().map(|(id, _)| *id).collect();
                    st.lifted = None;
                    st.isolated = None;
                }
            });
        }
        // The level bar (apart at the top, together at the bottom) beside the layers: each with a
        // tick to keep it in the stack, its colour, its name (tapped, it is isolated) and its
        // opacity.
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(tl!("apart")).font(regular(9.5)).color(t.text_dim));
                let h = (shown.len() as f32 * 24.0).clamp(90.0, 300.0);
                ui.spacing_mut().slider_width = h;
                let mut v = st.apart_to;
                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0).vertical().show_value(false)).changed() {
                    st.apart_to = v;
                    st.apart = v;
                }
                ui.label(egui::RichText::new(tl!("together")).font(regular(9.5)).color(t.text_dim));
            });
            ui.vertical(|ui| {
                let mut slab = 0usize;
                for (id, name) in &shown {
                    let mut on = !st.hidden.contains(id);
                    let index = on.then_some(slab);
                    if on {
                        slab += 1;
                    }
                    let color = srcs.iter().find(|s| !s.whole && s.layers == [*id]).map(|s| s.color);
                    let isolated = index.is_some() && st.isolated == index;
                    let row = egui::Frame::NONE
                        .fill(if isolated { t.accent.gamma_multiply(0.18) } else { Color32::TRANSPARENT })
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(4, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut on, "").changed() {
                                    st.hidden.retain(|h| h != id);
                                    if !on {
                                        st.hidden.push(*id);
                                    }
                                    st.lifted = None;
                                    st.isolated = None;
                                }
                                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                                let c = color.map_or(t.text_dim, |c| Color32::from_rgb(c.r(), c.g(), c.b()));
                                ui.painter().rect_filled(r, 3.0, if on { c } else { c.gamma_multiply(0.35) });
                                let label = egui::RichText::new(name).color(if on { t.text } else { t.text_dim });
                                let named = ui.add(egui::Label::new(label).truncate().sense(Sense::click()));
                                if named.on_hover_text(tl!("Isolate it: the others fade; tap again for all")).clicked() && index.is_some() {
                                    st.isolated = if isolated { None } else { index };
                                    st.tour = None;
                                }
                                let mut op = st.opacity.iter().find(|(l, _)| l == id).map_or(1.0, |(_, o)| *o);
                                ui.spacing_mut().slider_width = 56.0;
                                if ui
                                    .add_enabled(on, egui::Slider::new(&mut op, 0.0..=1.0).show_value(false))
                                    .on_hover_text(tl!("Opacity"))
                                    .changed()
                                {
                                    st.opacity.retain(|(l, _)| l != id);
                                    if op < 0.999 {
                                        st.opacity.push((*id, op));
                                    }
                                }
                            });
                        });
                    let _ = row;
                }
                ui.checkbox(&mut st.composite, tl!("The whole map, all together"))
                    .on_hover_text(tl!("The map as a whole as the bottom slab, with its basemap"));
            });
        });
        caps(ui, "03 / DIAGRAM SETTINGS");
        ui.label(tl!("Layer spacing"));
        ui.add(egui::Slider::new(&mut st.spacing, 0.0..=1.5).fixed_decimals(2));
        ui.label(tl!("View angle"));
        ui.add(egui::Slider::new(&mut st.tilt, 10.0..=90.0).suffix("°").fixed_decimals(0));
        ui.label(tl!("Rotation"));
        ui.add(egui::Slider::new(&mut st.rotation, -180.0..=180.0).suffix("°").fixed_decimals(0));
        ui.horizontal(|ui| {
            ui.label(tl!("Shape"));
            for s in SlabShape::ALL {
                ui.selectable_value(&mut st.shape, s, tl!(s.label()));
            }
        });
        ui.checkbox(&mut st.imagery, tl!("Aerial imagery base")).on_hover_text(tl!("Esri World Imagery under the whole map's slab"));
        ui.checkbox(&mut st.guides, tl!("Alignment guides & labels"));
        caps(ui, "04 / MOTION");
        ui.horizontal(|ui| {
            if ui.button(tl!("Explode")).on_hover_text(tl!("Spread the stack out again from closed")).clicked() {
                st.apart = 0.0;
                st.apart_to = 1.0;
                st.plan = false;
            }
            ui.checkbox(&mut st.spin, tl!("Spin"));
        });
        ui.add_space(12.0);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tl!("Add to Layout"))
                .on_hover_text(tl!("A new layout with the map and this diagram beside it, which follows the map frame"))
                .clicked()
            {
                add_to_layout(app);
            }
            if !narrow && ui.button(tl!("Back to the Map")).clicked() {
                toggle(app);
            }
        });
    });
}

/// Moves the stack apart or together, and the tour on.
fn pace(st: &mut ExplodeState, ui: &Ui, dt: f32) {
    // Pulled apart or put together, over a second and a half.
    if st.apart != st.apart_to {
        let step = dt / 1.4;
        let d = st.apart_to - st.apart;
        st.apart = if d.abs() <= step { st.apart_to } else { st.apart + step * d.signum() };
        ui.ctx().request_repaint();
    }
    // The tour: each slab brought forward for a while, then all of them, round again.
    if let Some((i, time)) = st.tour {
        let time = time + dt;
        let count = st.drawn.as_ref().map_or(0, |d| d.slabs.len());
        st.tour = Some(if time > 2.6 && st.apart == st.apart_to {
            let next = if i == usize::MAX { 0 } else { i + 1 };
            let next = if next > count { 0 } else { next };
            st.isolated = (next < count).then_some(next);
            (next, 0.0)
        } else {
            (i, time)
        });
        ui.ctx().request_repaint();
    }
}

/// Draws the slabs for this place, radius and size, and again while tiles come in.
fn draw_sheets(app: &mut RustGisApp, ui: &Ui, side_px: f32, ppp: f32) -> Vec<SlabSource> {
    let srcs = sources(app);
    let side_pt = f64::from(side_px / ppp);
    let st = &app.ws.explode;
    let center = st.center.unwrap_or(app.session.map().camera.center);
    let key = SlabKey {
        map: app.session.map().instance_id(),
        revision: app.session.revision,
        sources: srcs.clone(),
        center: (center.x.to_bits(), center.y.to_bits()),
        radius: st.radius.to_bits(),
        imagery: st.imagery,
        side: side_px as u32,
        room: st.room,
    };
    let stale = st.drawn.as_ref().is_none_or(|d| d.key != key || (d.pending && d.at.elapsed().as_secs_f32() > 0.8));
    if stale && !srcs.is_empty() {
        let radius = st.radius;
        let (imagery, room) = (st.imagery, st.room);
        let m = app.session.map_mut();
        let around = rustgis_engine::map::Camera { center, ..m.camera };
        let cam = slab_camera(m, &around, radius, side_pt);
        let drawn = if room {
            draw_clear_slabs(m, cam, (side_pt, f64::from(ppp)), &srcs, imagery)
        } else {
            draw_slabs(m, cam, (side_pt, f64::from(ppp)), &srcs, imagery, false)
        };
        match drawn {
            Ok(d) => {
                let st = &mut app.ws.explode;
                st.generations += 1;
                st.drawn = Some(Drawn {
                    key,
                    slabs: d.slabs,
                    attribution: d.attribution,
                    pending: d.pending,
                    at: web_time::Instant::now(),
                    generation: st.generations,
                });
            }
            Err(e) => app.session.notify(e, true),
        }
    }
    let st = &mut app.ws.explode;
    if st.drawn.as_ref().is_some_and(|d| d.pending) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
    srcs
}

/// The diagram: drawn, turned, tilted and spread by the pointer.
fn stack(app: &mut RustGisApp, ui: &mut Ui, rect: Rect, t: &Tokens) {
    let ppp = ui.ctx().pixels_per_point();
    let resp = ui.interact(rect, egui::Id::unique("layer_explorer_stack"), Sense::click_and_drag());
    // The view switch over it: the stack, or the site plan.
    let bar = Rect::from_min_size(rect.min + vec2(16.0, 12.0), vec2(rect.width() - 32.0, 30.0));
    let st = &mut app.ws.explode;
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    if let Some(a) = st.anim {
        let a = a + dt / 1.1;
        st.anim = (a < 1.0).then_some(a);
        ui.ctx().request_repaint();
    }
    pace(st, ui, dt);
    if st.spin && !st.plan {
        st.rotation = (st.rotation + dt * 18.0 + 180.0).rem_euclid(360.0) - 180.0;
        ui.ctx().request_repaint();
    }
    // The pointer: drag turns and tilts, scrolling spreads, a click lifts a slab out.
    if resp.dragged() && !st.plan {
        let d = resp.drag_delta();
        st.rotation = (st.rotation + d.x * 0.4 + 180.0).rem_euclid(360.0) - 180.0;
        st.tilt = (st.tilt - d.y * 0.25).clamp(10.0, 90.0);
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 && !st.plan {
            st.spacing = (st.spacing + scroll * 0.0015).clamp(0.0, 1.5);
        }
    }
    // The picture starts under the bar; the slabs' places are in its pixels.
    let to_px = |p: egui::Pos2| ((p.x - rect.min.x) * ppp, (p.y - rect.min.y - BAR_H) * ppp);
    let hovered = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|p| {
        let (x, y) = to_px(p);
        st.places.slab_at(x, y)
    });
    if resp.clicked() && !st.plan {
        st.lifted = match hovered {
            Some(i) if st.lifted != Some(i) => Some(i),
            _ => None,
        };
    }
    if resp.double_clicked() {
        st.plan = !st.plan;
        st.lifted = None;
    }
    let side_px = ((rect.width().min(rect.height()) * ppp * 0.75 / 128.0).ceil() * 128.0).clamp(256.0, 1536.0);
    let srcs = draw_sheets(app, ui, side_px, ppp);
    let st = &mut app.ws.explode;
    // The stack composed for this view of it.
    let ink = if t.dark { rustgis_engine::map::Rgba::rgb(0xE6, 0xE3, 0xDC) } else { rustgis_engine::map::Rgba::rgb(0x2A, 0x2A, 0x2A) };
    let ease = |a: f32| 1.0 - (1.0 - a).powi(3);
    let smooth = |a: f32| a * a * (3.0 - 2.0 * a);
    let spread = st.anim.map_or(1.0, ease) * smooth(st.apart.clamp(0.0, 1.0));
    let opacity = opacities(&app.ws.explode, &srcs);
    let map_name = app.session.map().name.clone();
    let st = &mut app.ws.explode;
    let Some(drawn) = &st.drawn else {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tl!("Turn on a layer to explore it"), regular(14.0), t.text_dim);
        return;
    };
    let mut caption = format!("{}, {} {}", map_name.to_uppercase(), tl!("radius"), distance_text(st.radius));
    if !drawn.attribution.is_empty() {
        caption = format!("{caption}. {}", drawn.attribution.join(", "));
    }
    let look = ExplodedLook {
        spacing: if st.plan { 0.0 } else { st.spacing * spread },
        tilt: if st.plan { 90.0 } else { st.tilt },
        rotation: st.rotation,
        shape: st.shape,
        guides: st.guides && !st.plan,
        labels: st.guides && !st.plan,
        ink,
        focus: hovered.or(st.isolated).filter(|_| !st.plan),
        lifted: st.lifted.filter(|_| !st.plan),
        caption,
        opacity,
    };
    let (w, h) = ((rect.width() * ppp).max(1.0) as u32, ((rect.height() - BAR_H).max(10.0) * ppp) as u32);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&format!("{look:?}{w}x{h}{}", drawn.generation), &mut hasher);
    let look_key = std::hash::Hasher::finish(&hasher);
    if st.texture.as_ref().is_none_or(|(_, k)| *k != look_key) {
        // The site plan: the whole map alone (the bottom slab).
        let plan_only: Vec<SlabPicture>;
        let slabs: &[SlabPicture] = if st.plan {
            plan_only = drawn
                .slabs
                .last()
                .map(|s| SlabPicture { name: s.name.clone(), color: s.color, pixmap: s.pixmap.clone() })
                .into_iter()
                .collect();
            &plan_only
        } else {
            &drawn.slabs
        };
        if let Some((pm, places)) = compose_pixmap(w, h, slabs, &look, ppp) {
            st.places = places;
            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            match &mut st.texture {
                Some((tex, k)) => {
                    tex.set(img, egui::TextureOptions::LINEAR);
                    *k = look_key;
                }
                None => st.texture = Some((ui.ctx().load_texture("layer_explorer", img, egui::TextureOptions::LINEAR), look_key)),
            }
        }
    }
    let image_rect = Rect::from_min_size(rect.min + vec2(0.0, BAR_H), vec2(rect.width(), (rect.height() - BAR_H).max(10.0)));
    if let Some((tex, _)) = &st.texture {
        ui.painter().image(tex.id(), image_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    if let Some(i) = hovered
        && let Some(s) = st.drawn.as_ref().and_then(|d| d.slabs.get(i))
    {
        resp.clone().on_hover_text_at_pointer(crate::i18n::fmt(
            "{n}. {name} — click to lift it out",
            &[("n", &(i + 1).to_string()), ("name", &s.name)],
        ));
    }
    // The bar: Exploded or Site plan, and the radius.
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui2 = &mut child;
    if ui2.selectable_label(!st.plan, tl!("Exploded")).clicked() {
        st.plan = false;
    }
    if ui2.selectable_label(false, tl!("Room")).on_hover_text(tl!("Layer Room: the layers as sheets of glass")).clicked() {
        enter(st, true);
    }
    if ui2.selectable_label(st.plan, tl!("Site plan")).clicked() {
        st.plan = true;
        st.lifted = None;
    }
    ui2.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(
            egui::RichText::new(format!("{} {}", distance_text(st.radius).to_uppercase(), tl!("RADIUS")))
                .font(semibold(10.5))
                .color(t.text_dim),
        );
    });
    let hint = tl!("Drag to turn and tilt; Scroll to spread; Click a slab to lift it; Double-click for the site plan");
    ui.painter().text(pos2(rect.max.x - 16.0, rect.max.y - 8.0), egui::Align2::RIGHT_BOTTOM, hint, regular(10.5), t.text_disabled);
}

/// A new layout of the map with the diagram beside it, set as the explorer has it.
fn add_to_layout(app: &mut RustGisApp) {
    if let Some(c) = app.ws.explode.center {
        app.session.map_mut().camera.center = c;
    }
    let st = &app.ws.explode;
    let layers: Vec<String> = sources(app).into_iter().filter(|s| !s.whole).map(|s| s.name).collect();
    let options = json!({
        "radius": st.radius,
        "layers": layers,
        "spacing": st.spacing,
        "tilt": st.tilt,
        "rotation": st.rotation,
        "shape": st.shape.code(),
        "composite": st.composite,
        "imagery": st.imagery,
        "guides": st.guides,
        "labels": st.guides,
    });
    if let Err(e) = app.run("layout.new", json!({"name": tl!("Layer Explorer"), "template": "map"})) {
        app.session.notify(e, true);
        return;
    }
    // The frame on the left half, the diagram on the right.
    let Some(l) = app.session.project.layouts.last() else { return };
    let (pw, ph) = (l.width, l.height);
    let frame = l.first_frame();
    let mut p = options;
    p["x"] = json!(pw * 0.52);
    p["y"] = json!(12.0);
    p["w"] = json!(pw * 0.46);
    p["h"] = json!(ph - 24.0);
    if let Some(f) = frame {
        let _ = app.run("layout.update", json!({"element": f, "w": pw * 0.48 - 10.0}));
    }
    if let Err(e) = app.run("layout.addExploded", p) {
        app.session.notify(e, true);
        return;
    }
    let st = &mut app.ws.explode;
    st.open = false;
    st.drawn = None;
    st.texture = None;
    st.glass.rest();
    let _ = Value::Null;
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_engine::Session;

    fn harness() -> egui_kittest::Harness<'static, RustGisApp> {
        let mut app = RustGisApp::new(Session::new(rustgis_engine::sample::cambodia_project(false)));
        app.session.view_size = (1200.0, 800.0);
        toggle(&mut app);
        let mut fonts = false;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
            move |ui, app: &mut RustGisApp| {
                if !fonts {
                    crate::theme::install_fonts(ui.ctx(), &[], None);
                    fonts = true;
                    return;
                }
                let t = Tokens::get(ui.ctx());
                show(app, ui, &t);
            },
            app,
        );
        for _ in 0..80 {
            h.step();
        }
        h
    }

    /// The explorer stacks a slab for each layer the map shows and the whole map, and the pointer
    /// lifts a slab, turns and tilts the stack.
    #[test]
    fn the_explorer_stacks_the_layers_and_follows_the_pointer() {
        let mut h = harness();
        let shown = {
            let m = h.state().session.map();
            m.layers.iter().filter(|l| m.shows(l)).count()
        };
        let st = &h.state().ws.explode;
        assert_eq!(st.drawn.as_ref().map(|d| d.slabs.len()), Some(shown.min(11) + 1));
        assert_eq!(st.places.centers.len(), shown.min(11) + 1);
        assert!(st.anim.is_none(), "the stack has spread out");
        // Click the top slab: it is lifted out of the stack.
        let ppp = h.ctx.pixels_per_point();
        let (cx, cy) = st.places.centers.first().copied().unwrap_or_default();
        let at = egui::pos2(300.0 + cx / ppp, BAR_H + cy / ppp);
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.step();
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        for _ in 0..3 {
            h.step();
        }
        assert_eq!(h.state().ws.explode.lifted, Some(0));
        // A drag to the right and up turns it and tilts it toward straight down.
        let (rot, tilt) = (h.state().ws.explode.rotation, h.state().ws.explode.tilt);
        let start = egui::pos2(900.0, 700.0);
        h.hover_at(start);
        h.step();
        h.drag_at(start);
        h.step();
        for d in [20.0, 40.0, 60.0] {
            h.hover_at(start + vec2(d, -d));
            h.step();
        }
        h.event(egui::Event::PointerButton {
            pos: start + vec2(60.0, -60.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
        let st = &h.state().ws.explode;
        assert!(st.rotation > rot + 5.0, "turned: {rot} to {}", st.rotation);
        assert!(st.tilt > tilt + 5.0, "tilted: {tilt} to {}", st.tilt);
    }

    /// Add to Layout makes a layout with the map frame and a diagram of the explorer's layers.
    #[test]
    fn add_to_layout_puts_the_diagram_beside_the_map() {
        let mut h = harness();
        let layouts = h.state().session.project.layouts.len();
        add_to_layout(h.state_mut());
        let app = h.state();
        assert_eq!(app.session.project.layouts.len(), layouts + 1);
        let l = app.session.project.layouts.last().unwrap();
        assert!(l.elements.iter().any(|e| e.kind.is_exploded()));
        assert!(!app.ws.explode.open, "the explorer gave way to the layout");
    }

    /// The room has the same layers as sheets of glass, clear where a layer has nothing; a sheet's
    /// name brings it forward, and Diagram goes back to the plain stack.
    #[test]
    fn the_layer_room_has_the_layers_as_glass() {
        let mut h = harness();
        let sheets = h.state().ws.explode.drawn.as_ref().map_or(0, |d| d.slabs.len());
        toggle_room(h.state_mut());
        for _ in 0..60 {
            h.step();
        }
        let st = &h.state().ws.explode;
        assert!(st.open && st.room && st.apart == 1.0);
        let d = st.drawn.as_ref().unwrap();
        assert_eq!(d.slabs.len(), sheets);
        let clear = |s: &SlabPicture| s.pixmap.pixels().iter().filter(|p| p.alpha() < 250).count();
        assert!(d.slabs[..sheets - 1].iter().any(|s| clear(s) > 1000), "a layer is clear where it has nothing");
        assert_eq!(clear(&d.slabs[sheets - 1]), 0, "the whole map is whole");
        assert_eq!(st.glass.count(), sheets);
        // Straight down in the middle is the whole stack: a click there brings one forward, and
        // again all of them.
        let c = egui::pos2(700.0, 420.0);
        for want in [true, false] {
            for pressed in [true, false] {
                h.event(egui::Event::PointerMoved(c));
                h.event(egui::Event::PointerButton {
                    pos: c,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                h.step();
            }
            h.step();
            assert_eq!(h.state().ws.explode.isolated.is_some(), want);
        }
        let app = h.state_mut();
        let n = app.ws.explode.drawn.as_ref().map_or(0, |d| d.slabs.len());
        let png = app.ws.explode.glass.photo(600, &Stand { apart: 1.0, opacity: vec![1.0; n], alone: None, spin: false }).unwrap().unwrap();
        assert!(png.len() > 20_000);
        enter(&mut h.state_mut().ws.explode, false);
        for _ in 0..3 {
            h.step();
        }
        assert!(h.state().ws.explode.open && !h.state().ws.explode.places.centers.is_empty());
        toggle_room(h.state_mut());
        toggle(h.state_mut());
        assert!(!h.state().ws.explode.open);
    }
}
