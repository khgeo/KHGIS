//! Motion Studio: the interface turned into a video editor for maps, as After Effects lays one
//! out (dark, the composition in the middle, its properties on the right and a timeline of
//! tracks and keyframes underneath) with Google Earth Studio's camera moves. One button
//! (View › Motion Studio) turns it on and off again.
//!
//! The composition is the map's ([`rustgis_map::motion::Motion`]), changed by the `motion.*`
//! commands; this module plays it on the map, draws the frame guide and the titles over it, and
//! renders it: on the desktop through Export Motion on its own thread, in the browser frame by
//! frame between the window's frames, each waiting for its tiles.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::map::motion::{self, Ease, Motion, Place};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::Tokens;

/// After Effects' playhead blue, and the colours of keyframes.
const PLAYHEAD: Color32 = Color32::from_rgb(45, 140, 235);
const KEY: Color32 = Color32::from_rgb(200, 200, 205);
const KEY_PICKED: Color32 = Color32::from_rgb(255, 210, 63);
const CAMERA: Color32 = Color32::from_rgb(120, 170, 255);
const LAYER: Color32 = Color32::from_rgb(110, 200, 150);
const TITLE: Color32 = Color32::from_rgb(230, 150, 90);
/// A track row's height, and the width of the names' column.
const ROW: f32 = 22.0;
const NAMES: f32 = 200.0;

/// What is picked on the timeline.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Pick {
    #[default]
    None,
    Camera(usize),
    Opacity(String, usize),
    Title(usize),
}

/// A render in the browser: frame by frame, between the window's frames.
pub struct Render {
    motion: Motion,
    guide: (f64, f64),
    gif: bool,
    next: usize,
    /// How many times the frame now being drawn has been drawn again while its tiles arrived.
    tries: u32,
    encoder: Option<image::codecs::gif::GifEncoder<Sink>>,
    sink: std::rc::Rc<std::cell::RefCell<Vec<u8>>>,
    pngs: Vec<(String, Vec<u8>)>,
    bytes: usize,
}

/// Where a GIF is written: shared with the render, which takes it at the end.
pub struct Sink(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Motion Studio's state.
#[derive(Default)]
pub struct MotionState {
    pub on: bool,
    /// The playhead, in seconds.
    pub t: f64,
    pub playing: bool,
    pub looping: bool,
    pub pick: Pick,
    /// Pixels a second on the timeline; 0 fits the composition to the width.
    pub zoom: f32,
    /// The time last put on the map, so a map moved by hand while paused stays where it is.
    applied: Option<f64>,
    /// The theme, ribbon and layers' transparency before Motion Studio, put back after.
    saved_theme: Option<(String, bool)>,
    saved_ribbon: bool,
    bases: Vec<(String, f32)>,
    /// The frame guide last drawn, in points.
    pub guide: Option<Rect>,
    /// A line layer's lines in longitude/latitude, for drawing its reveal over the map.
    lines: Vec<(String, Vec<Vec<rustgis_engine::geom::Coord>>)>,
    /// A keyframe dragged along the timeline: which, and the time it would take.
    drag: Option<(Pick, f64)>,
    /// The text of a new title, and of the Render format.
    pub new_title: String,
    pub format: &'static str,
    pub render: Option<Render>,
    /// What the last render said.
    pub said: Option<(bool, String)>,
    /// The layer each move uses, and a tour's label field.
    pub move_layer: String,
    pub label_field: String,
    pub orbit_turn: f64,
    pub move_seconds: f64,
}

impl MotionState {
    fn seconds(&self) -> f64 {
        if self.move_seconds > 0.0 { self.move_seconds } else { 6.0 }
    }
}

fn motion_of(app: &RustGisApp) -> &Motion {
    &app.session.map().motion
}

/// Turns Motion Studio on (the dark theme, the ribbon folded, the timeline and properties open,
/// the playhead's frame on the map) or off (all as it was).
pub fn toggle(app: &mut RustGisApp) -> Result<(), String> {
    if app.ws.motion.on {
        leave(app);
        return Ok(());
    }
    let st = &mut app.ws.motion;
    st.on = true;
    st.saved_theme = Some((app.ui.theme_name.clone(), app.ui.dark_follows_system));
    st.saved_ribbon = app.ui.ribbon_minimized;
    st.bases = app.session.map().layers.iter().map(|l| (l.name.clone(), l.transparency)).collect();
    st.lines.clear();
    st.applied = None;
    if st.format.is_empty() {
        st.format = "gif";
    }
    if st.orbit_turn == 0.0 {
        st.orbit_turn = 360.0;
    }
    app.ui.ribbon_minimized = true;
    if !app.current_theme().name.eq_ignore_ascii_case("Dark") {
        let _ = app.use_theme("Dark");
    }
    app.ui.open_right(crate::RightPane::Motion);
    // A map with the old animation's keyframes starts from them.
    if motion_of(app).camera.is_empty() && app.session.map().animation.len() >= 2 {
        let keys = app.session.map().animation.clone();
        let mut t = 0.0;
        for (i, k) in keys.iter().enumerate() {
            if i > 0 {
                t += k.seconds;
            }
            let _ = app.run("motion.key", json!({"t": t, "lon": k.center.x, "lat": k.center.y, "scale": k.scale}));
        }
    }
    Ok(())
}

fn leave(app: &mut RustGisApp) {
    let st = &mut app.ws.motion;
    st.on = false;
    st.playing = false;
    st.render = None;
    let bases = std::mem::take(&mut st.bases);
    let saved = st.saved_theme.take();
    app.ui.ribbon_minimized = st.saved_ribbon;
    // The tracked layers back to how they were.
    let tracked: Vec<String> = motion_of(app).tracks.iter().map(|tr| tr.layer.clone()).collect();
    for l in &mut app.session.map_mut().layers {
        if tracked.contains(&l.name)
            && let Some((_, b)) = bases.iter().find(|(n, _)| *n == l.name)
        {
            l.transparency = *b;
        }
    }
    if let Some((name, follows)) = saved {
        if name.is_empty() || follows {
            let _ = app.run("ui.themeFile", Value::Null);
        } else {
            let _ = app.use_theme(&name);
        }
    }
    app.ui.close_right(crate::RightPane::Motion);
}

/// Runs a `motion.*` command, saying a refusal.
fn run(app: &mut RustGisApp, id: &str, p: Value) {
    if let Err(e) = app.run(id, p) {
        app.ws.motion.said = Some((false, e));
    }
    app.ws.motion.applied = None;
}

/// Plays the composition and puts the playhead's frame on the map (called each frame).
pub fn tick(app: &mut RustGisApp, ui: &Ui) {
    if app.ws.motion.on && app.ws.motion.playing {
        ui.ctx().request_repaint();
    }
    let dt = f64::from(ui.input(|i| i.stable_dt).min(0.1));
    advance(app, dt);
}

/// Moves the playhead `dt` seconds on while playing, and puts its frame on the map.
fn advance(app: &mut RustGisApp, dt: f64) {
    if !app.ws.motion.on {
        return;
    }
    let duration = motion_of(app).duration;
    if app.ws.motion.playing {
        let st = &mut app.ws.motion;
        st.t += dt;
        if st.t >= duration {
            if st.looping {
                st.t = 0.0;
            } else {
                st.t = duration;
                st.playing = false;
            }
        }
    }
    let t = app.ws.motion.t;
    if app.ws.motion.applied != Some(t) {
        app.ws.motion.applied = Some(t);
        let m = motion_of(app).clone();
        let map = app.session.map_mut();
        m.apply(map, t, false);
        // A line layer being drawn is hidden while its drawn part is shown over the map.
        for tr in &m.tracks {
            let Some(share) = m.revealed(&tr.layer, t) else { continue };
            if let Some(l) = map
                .layers
                .iter_mut()
                .find(|l| l.name == tr.layer && l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polyline)
            {
                let base = m
                    .opacity(&tr.layer, t)
                    .map_or_else(|| app.ws.motion.bases.iter().find(|(n, _)| *n == tr.layer).map_or(0.0, |b| b.1), |o| (100.0 - o) as f32);
                l.transparency = if share < 1.0 { 100.0 } else { base };
            }
        }
    }
}

/// The frame guide, the titles and the lines being drawn, over the map.
pub fn paint(app: &mut RustGisApp, p: &Painter, rect: Rect) {
    if !app.ws.motion.on {
        app.ws.motion.guide = None;
        return;
    }
    let m = motion_of(app).clone();
    let t = app.ws.motion.t;
    let (gx, gy, gw, gh) = motion::guide(f64::from(rect.width()), f64::from(rect.height()), m.width, m.height);
    let g = Rect::from_min_size(rect.min + vec2(gx as f32, gy as f32), vec2(gw as f32, gh as f32));
    app.ws.motion.guide = Some(g);
    // Outside the frame is dimmed, as After Effects' pasteboard.
    let dim = Color32::from_black_alpha(150);
    for r in [
        Rect::from_min_max(rect.min, pos2(rect.max.x, g.min.y)),
        Rect::from_min_max(pos2(rect.min.x, g.max.y), rect.max),
        Rect::from_min_max(pos2(rect.min.x, g.min.y), pos2(g.min.x, g.max.y)),
        Rect::from_min_max(pos2(g.max.x, g.min.y), pos2(rect.max.x, g.max.y)),
    ] {
        p.rect_filled(r, 0.0, dim);
    }
    p.rect_stroke(g, 0.0, Stroke::new(1.0, Color32::from_white_alpha(140)), egui::StrokeKind::Outside);
    // Title-safe and action-safe boxes.
    for (inset, a) in [(0.05, 40), (0.1, 28)] {
        p.rect_stroke(
            g.shrink2(vec2(g.width() * inset, g.height() * inset)),
            0.0,
            Stroke::new(1.0, Color32::from_white_alpha(a)),
            egui::StrokeKind::Inside,
        );
    }
    // The lines being drawn.
    for tr in &m.tracks {
        let Some(share) = m.revealed(&tr.layer, t) else { continue };
        if !(0.0..1.0).contains(&share) {
            continue;
        }
        let lines = lines_of(app, &tr.layer);
        let map = app.session.map();
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let to_screen = |c: rustgis_engine::geom::Coord| -> Option<Pos2> {
            let mc = map.to_map(c)?;
            let (x, y) = map.camera.to_screen(mc, w, h);
            (x.is_finite() && y.is_finite()).then(|| rect.min + vec2(x as f32, y as f32))
        };
        let total: f64 = lines.iter().map(|l| length(l)).sum();
        let mut left = total * share;
        for l in &lines {
            if left <= 0.0 {
                break;
            }
            let (part, used) = head(l, left);
            left -= used;
            let pts: Vec<Pos2> = part.into_iter().filter_map(to_screen).collect();
            if pts.len() >= 2 {
                p.add(egui::Shape::line(pts.clone(), Stroke::new(6.0, Color32::from_black_alpha(90))));
                p.add(egui::Shape::line(pts, Stroke::new(3.5, Color32::from_rgb(255, 196, 0))));
            }
        }
    }
    // The titles.
    for ti in &m.titles {
        let a = Motion::title_alpha(ti, t);
        if a <= 0.0 {
            continue;
        }
        let marks = motion::title_marks(ti, gw, gh);
        for (r, c) in marks.bands {
            let alpha = (f64::from(c[3]) * a) as u8;
            let rr = Rect::from_min_size(g.min + vec2(r[0] as f32, r[1] as f32), vec2(r[2] as f32, r[3] as f32));
            p.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha));
        }
        for (text, x, y, px, bold, align) in marks.lines {
            let font = if bold { crate::theme::semibold(px as f32) } else { crate::theme::regular(px as f32) };
            let anchor = if align == 0 { egui::Align2::LEFT_CENTER } else { egui::Align2::CENTER_CENTER };
            p.text(g.min + vec2(x as f32, y as f32), anchor, text, font, Color32::from_white_alpha((255.0 * a) as u8));
        }
    }
    // The frame's size and the time, at its top left.
    let info = format!("{} × {} · {} fps · {}", m.width, m.height, m.fps, motion::timecode(t, m.fps));
    p.text(g.min + vec2(6.0, -6.0), egui::Align2::LEFT_BOTTOM, info, crate::theme::regular(11.0), Color32::from_white_alpha(200));
}

/// A line layer's lines in longitude/latitude, read once a session of Motion Studio.
fn lines_of(app: &mut RustGisApp, name: &str) -> Vec<Vec<rustgis_engine::geom::Coord>> {
    if let Some((_, l)) = app.ws.motion.lines.iter().find(|(n, _)| n == name) {
        return l.clone();
    }
    let mut out = Vec::new();
    if let Some(layer) = app.session.map().layer_by_name(name)
        && let Ok(ds) = layer.dataset.in_lonlat()
    {
        for i in 0..ds.features.len() {
            if let Some(rustgis_engine::data::Geometry::Line(parts)) = ds.features.geometry(i) {
                out.extend(parts.iter().cloned());
            }
            // Enough for a preview.
            if out.len() > 5_000 {
                break;
            }
        }
    }
    app.ws.motion.lines.push((name.to_string(), out.clone()));
    out
}

fn length(p: &[rustgis_engine::geom::Coord]) -> f64 {
    p.windows(2).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).sum()
}

fn head(p: &[rustgis_engine::geom::Coord], len: f64) -> (Vec<rustgis_engine::geom::Coord>, f64) {
    let mut out = Vec::new();
    let mut used = 0.0;
    let Some(&first) = p.first() else { return (out, 0.0) };
    out.push(first);
    for w in p.windows(2) {
        let d = (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
        if used + d >= len {
            let f = if d > 0.0 { (len - used) / d } else { 0.0 };
            out.push(rustgis_engine::geom::Coord::new(w[0].x + (w[1].x - w[0].x) * f, w[0].y + (w[1].y - w[0].y) * f));
            return (out, len);
        }
        used += d;
        out.push(w[1]);
    }
    (out, used)
}

/// The timeline, docked under the map while Motion Studio is on.
pub fn timeline(app: &mut RustGisApp, ui: &mut Ui) {
    if !app.ws.motion.on {
        return;
    }
    step_render(app, ui.ctx());
    let tk = Tokens::get(ui.ctx());
    egui::Panel::bottom("motion_timeline")
        .resizable(true)
        .default_size(250.0)
        .min_size(140.0)
        .frame(egui::Frame::NONE.fill(tk.pane).inner_margin(egui::Margin::symmetric(8, 4)))
        .show(ui, |ui| {
            header(app, ui, &tk);
            ui.separator();
            tracks(app, ui, &tk);
        });
}

fn header(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    let m = motion_of(app).clone();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(motion::timecode(app.ws.motion.t, m.fps)).font(crate::theme::semibold(18.0)).color(PLAYHEAD))
            .on_hover_text(tl!("The playhead: hours, minutes, seconds and frames"));
        ui.add_space(8.0);
        let keys: Vec<f64> = m.camera.iter().map(|k| k.t).collect();
        let st = &mut app.ws.motion;
        if ui.button("⏮").on_hover_text(tl!("To the start")).clicked() {
            st.t = 0.0;
        }
        if ui.button("◀◆").on_hover_text(tl!("To the camera keyframe before")).clicked()
            && let Some(k) = keys.iter().rev().find(|k| **k < st.t - 1e-6)
        {
            st.t = *k;
        }
        let play = if st.playing { "⏸" } else { "▶" };
        if ui.button(egui::RichText::new(play).size(16.0)).on_hover_text(tl!("Play or pause (Space)")).clicked() {
            if !st.playing && st.t >= m.duration - 1e-6 {
                st.t = 0.0;
            }
            st.playing = !st.playing;
        }
        if ui.button("◆▶").on_hover_text(tl!("To the camera keyframe after")).clicked()
            && let Some(k) = keys.iter().find(|k| **k > st.t + 1e-6)
        {
            st.t = *k;
        }
        if ui.button("⏭").on_hover_text(tl!("To the end")).clicked() {
            st.t = m.duration;
        }
        ui.toggle_value(&mut st.looping, "🔁").on_hover_text(tl!("Play again from the start"));
        ui.separator();
        if ui
            .button(egui::RichText::new(format!("◆ {}", tl!("Camera keyframe"))).color(CAMERA))
            .on_hover_text(tl!("The map's view now (place, scale, turn and tilt) as a camera keyframe at the playhead"))
            .clicked()
        {
            let t = app.ws.motion.t;
            run(app, "motion.key", json!({"t": t}));
        }
        if ui.button(tl!("T Title")).on_hover_text(tl!("A title at the playhead (edit it on the right)")).clicked() {
            let t = app.ws.motion.t;
            let text =
                if app.ws.motion.new_title.trim().is_empty() { app.session.map().name.clone() } else { app.ws.motion.new_title.clone() };
            run(app, "motion.title", json!({"text": text, "start": t}));
            app.ws.motion.pick = Pick::Title(motion_of(app).titles.len().saturating_sub(1));
        }
        ui.separator();
        ui.label(tl!("Zoom"));
        let st = &mut app.ws.motion;
        ui.add(egui::Slider::new(&mut st.zoom, 0.0..=400.0).show_value(false))
            .on_hover_text(tl!("Pixels a second (left: the whole composition)"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let busy = app.ws.motion.render.is_some();
            if busy {
                let r = app.ws.motion.render.as_ref().map_or((0, 1), |r| (r.next, r.motion.frames()));
                if ui.button(tl!("Cancel")).clicked() {
                    app.ws.motion.render = None;
                    app.ws.motion.said = Some((false, tl!("Render cancelled").to_string()));
                }
                ui.add(egui::ProgressBar::new(r.0 as f32 / r.1.max(1) as f32).desired_width(160.0).text(format!("{} / {}", r.0, r.1)));
            } else if ui
                .button(egui::RichText::new(format!("🎬 {}", tl!("Render"))).color(tk.accent))
                .on_hover_text(tl!("Render the composition to a video or frames"))
                .clicked()
            {
                render(app);
            }
            ui.label(egui::RichText::new(format!("{:.1} s", m.duration)).color(tk.text_dim));
        });
    });
    if let Some((ok, text)) = app.ws.motion.said.clone() {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&text).color(if ok { tk.green } else { tk.red }).small());
            if ui.small_button("✕").clicked() {
                app.ws.motion.said = None;
            }
        });
    }
}

/// The track names and the timeline of keyframes and bars.
fn tracks(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    let m = motion_of(app).clone();
    let layers: Vec<(String, bool)> = app
        .session
        .map()
        .layers
        .iter()
        .rev()
        .map(|l| (l.name.clone(), l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polyline))
        .collect();
    // The rows: camera, each title, each layer.
    let rows = 1 + m.titles.len() + layers.len();
    let width = ui.available_width();
    let area_w = (width - NAMES - 8.0).max(100.0);
    let pps = if app.ws.motion.zoom <= 0.0 { area_w / m.duration.max(1.0) as f32 } else { app.ws.motion.zoom };
    let span_w = (pps * m.duration as f32).max(area_w);
    // The ruler stays above the rows as they scroll.
    let (ruler, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    let out = egui::ScrollArea::both().id_salt("motion_tracks").auto_shrink([false, false]).show(ui, |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(NAMES + span_w + 8.0, rows as f32 * ROW + 4.0), Sense::hover());
        let x0 = all.min.x + NAMES;
        let x_of = |t: f64| x0 + t as f32 * pps;
        let t_of = |x: f32| (f64::from((x - x0) / pps)).clamp(0.0, m.duration);
        let p = ui.painter().clone();
        // Row backgrounds and names.
        let mut y = all.min.y;
        let names_rect = |y: f32| Rect::from_min_size(pos2(all.min.x, y), vec2(NAMES - 4.0, ROW));
        let mut row_rects = Vec::new();
        for i in 0..rows {
            let r = Rect::from_min_size(pos2(all.min.x, y), vec2(all.width(), ROW));
            if i % 2 == 0 {
                p.rect_filled(r, 0.0, tk.input.gamma_multiply(0.5));
            }
            row_rects.push(r);
            y += ROW;
        }
        // Camera.
        let name_font = crate::theme::regular(12.0);
        p.text(
            names_rect(row_rects[0].min.y).left_center() + vec2(6.0, 0.0),
            egui::Align2::LEFT_CENTER,
            format!("🎥 {}", tl!("Camera")),
            crate::theme::semibold(12.0),
            CAMERA,
        );
        for (i, k) in m.camera.iter().enumerate() {
            let pick = Pick::Camera(i);
            let shown_t = match &app.ws.motion.drag {
                Some((d, t)) if *d == pick => *t,
                _ => k.t,
            };
            let c = pos2(x_of(shown_t), row_rects[0].center().y);
            let resp = diamond(
                ui,
                &p,
                c,
                app.ws.motion.pick == pick,
                if k.ease == Ease::Hold { 1 } else { 0 },
                egui::Id::unique(("motion_cam", i)),
            );
            key_interact(app, ui, &resp, pick.clone(), &t_of, k.t);
            resp.context_menu(|ui| {
                ui.label(egui::RichText::new(tl!("Reached by")).weak());
                for (e, label) in [
                    (Ease::Smooth, "Easy ease (smooth)"),
                    (Ease::Linear, "Linear"),
                    (Ease::Hold, "Hold (jump)"),
                    (Ease::Fly, "Fly (rise on the way)"),
                ] {
                    if ui.radio(k.ease == e, tl!(label)).clicked() {
                        run(app, "motion.key", json!({"index": i, "ease": e.code()}));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(tl!("Set to the current view")).clicked() {
                    run(app, "motion.key", json!({"index": i, "fromView": true}));
                    ui.close();
                }
                if ui.button(tl!("Delete")).clicked() {
                    run(app, "motion.key", json!({"index": i, "remove": true}));
                    app.ws.motion.pick = Pick::None;
                    ui.close();
                }
            });
        }
        // A double click on the camera row puts a keyframe there.
        let cam_row = Rect::from_min_max(pos2(x0, row_rects[0].min.y), row_rects[0].max);
        let cam = ui.interact(cam_row, egui::Id::unique("motion_cam_row"), Sense::click());
        if cam.double_clicked()
            && let Some(pos) = cam.interact_pointer_pos()
        {
            run(app, "motion.key", json!({"t": t_of(pos.x)}));
        }
        if cam.clicked()
            && let Some(pos) = cam.interact_pointer_pos()
        {
            app.ws.motion.t = t_of(pos.x);
        }
        // Titles.
        for (i, ti) in m.titles.iter().enumerate() {
            let r = row_rects[1 + i];
            p.text(
                names_rect(r.min.y).left_center() + vec2(6.0, 0.0),
                egui::Align2::LEFT_CENTER,
                format!("T  {}", ti.text),
                name_font.clone(),
                TITLE,
            );
            let bar = Rect::from_min_max(pos2(x_of(ti.start), r.min.y + 3.0), pos2(x_of(ti.end).max(x_of(ti.start) + 4.0), r.max.y - 3.0));
            let picked = app.ws.motion.pick == Pick::Title(i);
            p.rect_filled(bar, CornerRadius::same(3), TITLE.gamma_multiply(if picked { 0.9 } else { 0.55 }));
            p.text(bar.left_center() + vec2(5.0, 0.0), egui::Align2::LEFT_CENTER, &ti.text, crate::theme::regular(11.0), Color32::BLACK);
            let resp =
                ui.interact(bar, egui::Id::unique(("motion_title", i)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
            if resp.clicked() || resp.drag_started() {
                app.ws.motion.pick = Pick::Title(i);
            }
            if resp.dragged() {
                let dt = f64::from(resp.drag_delta().x / pps);
                let len = ti.end - ti.start;
                let start = (ti.start + dt).clamp(0.0, (m.duration - len).max(0.0));
                let _ = app.run("motion.title", json!({"index": i, "start": start}));
            }
            resp.context_menu(|ui| {
                if ui.button(tl!("Delete")).clicked() {
                    run(app, "motion.title", json!({"index": i, "remove": true}));
                    app.ws.motion.pick = Pick::None;
                    ui.close();
                }
            });
        }
        // Layers.
        for (j, (name, line)) in layers.iter().enumerate() {
            let r = row_rects[1 + m.titles.len() + j];
            let track = m.tracks.iter().find(|tr| tr.layer == *name);
            let color = if track.is_some() { LAYER } else { tk.text_dim };
            let nr = names_rect(r.min.y);
            p.text(nr.left_center() + vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, truncate(name, 28), name_font.clone(), color);
            let head = ui.interact(nr, egui::Id::unique(("motion_layer_name", j)), Sense::click());
            let now = app.ws.motion.t;
            let layer_menu = |ui: &mut Ui, app: &mut RustGisApp| {
                if ui.button(tl!("Opacity keyframe at the playhead")).clicked() {
                    run(app, "motion.layer", json!({"layer": name, "t": now}));
                    ui.close();
                }
                if ui.button(tl!("Fade in from the playhead (1 s)")).clicked() {
                    run(app, "motion.layer", json!({"layer": name, "t": now, "opacity": 0}));
                    run(app, "motion.layer", json!({"layer": name, "t": now + 1.0, "opacity": 100}));
                    ui.close();
                }
                if ui.button(tl!("Fade out from the playhead (1 s)")).clicked() {
                    run(app, "motion.layer", json!({"layer": name, "t": now, "opacity": 100}));
                    run(app, "motion.layer", json!({"layer": name, "t": now + 1.0, "opacity": 0}));
                    ui.close();
                }
                let reveal_label =
                    if *line { "Draw its lines from the playhead (3 s)" } else { "Show its features in turn from the playhead (3 s)" };
                if ui.button(tl!(reveal_label)).clicked() {
                    run(app, "motion.layer", json!({"layer": name, "reveal": [now, now + 3.0]}));
                    ui.close();
                }
                if track.is_some_and(|tr| tr.reveal.is_some()) && ui.button(tl!("Remove the drawing")).clicked() {
                    run(app, "motion.layer", json!({"layer": name, "reveal": null}));
                    ui.close();
                }
            };
            head.context_menu(|ui| layer_menu(ui, app));
            let Some(tr) = track else { continue };
            if let Some((a, b)) = tr.reveal {
                let bar = Rect::from_min_max(pos2(x_of(a), r.min.y + 6.0), pos2(x_of(b).max(x_of(a) + 4.0), r.max.y - 6.0));
                p.rect_filled(bar, CornerRadius::same(3), Color32::from_rgb(255, 196, 0).gamma_multiply(0.6));
                let resp = ui
                    .interact(bar, egui::Id::unique(("motion_reveal", j)), Sense::drag())
                    .on_hover_text(tl!("Drawn along its length: drag to move"));
                if resp.dragged() {
                    let dt = f64::from(resp.drag_delta().x / pps);
                    let a2 = (a + dt).clamp(0.0, (m.duration - (b - a)).max(0.0));
                    let _ = app.run("motion.layer", json!({"layer": name, "reveal": [a2, a2 + (b - a)]}));
                }
            }
            // The opacity as a line, and its keyframes.
            let pts: Vec<Pos2> =
                tr.opacity.iter().map(|k| pos2(x_of(k.t), r.max.y - 3.0 - (k.value as f32 / 100.0) * (ROW - 6.0))).collect();
            if pts.len() >= 2 {
                p.add(egui::Shape::line(pts, Stroke::new(1.0, LAYER.gamma_multiply(0.7))));
            }
            for (i, k) in tr.opacity.iter().enumerate() {
                let pick = Pick::Opacity(name.clone(), i);
                let shown_t = match &app.ws.motion.drag {
                    Some((d, t)) if *d == pick => *t,
                    _ => k.t,
                };
                let c = pos2(x_of(shown_t), r.center().y);
                let resp = diamond(ui, &p, c, app.ws.motion.pick == pick, 0, egui::Id::unique(("motion_op", j, i)))
                    .on_hover_text(crate::i18n::fmt("Opacity {v}%", &[("v", &format!("{:.0}", k.value))]));
                key_interact(app, ui, &resp, pick, &t_of, k.t);
                resp.context_menu(|ui| {
                    if ui.button(tl!("Delete")).clicked() {
                        run(app, "motion.layer", json!({"layer": name, "t": k.t, "remove": true}));
                        app.ws.motion.pick = Pick::None;
                        ui.close();
                    }
                });
            }
        }
        // The playhead.
        let px = x_of(app.ws.motion.t);
        p.line_segment([pos2(px, all.min.y), pos2(px, all.max.y)], Stroke::new(1.5, PLAYHEAD));
    });
    // The ruler above the scrolled rows, its seconds following their scroll.
    let x0 = ruler.min.x + NAMES - out.state.clamped_offset().x;
    draw_ruler(app, ui, Rect::from_min_max(pos2(ruler.min.x + NAMES, ruler.min.y), ruler.max), x0, pps, m.duration, m.fps, tk);
}

fn truncate(s: &str, most: usize) -> String {
    if s.chars().count() <= most { s.to_string() } else { format!("{}…", s.chars().take(most - 1).collect::<String>()) }
}

/// A keyframe's diamond: `shape` 0 a diamond, 1 a square (a hold).
fn diamond(ui: &mut Ui, p: &Painter, c: Pos2, picked: bool, shape: u8, id: egui::Id) -> egui::Response {
    let s = 5.5;
    let fill = if picked { KEY_PICKED } else { KEY };
    if shape == 1 {
        p.rect_filled(Rect::from_center_size(c, vec2(s * 1.6, s * 1.6)), 0.0, fill);
    } else {
        p.add(egui::Shape::convex_polygon(
            vec![c + vec2(0.0, -s), c + vec2(s, 0.0), c + vec2(0.0, s), c + vec2(-s, 0.0)],
            fill,
            Stroke::new(1.0, Color32::BLACK),
        ));
    }
    ui.interact(Rect::from_center_size(c, vec2(s * 2.6, s * 2.6)), id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A keyframe clicked (picked, the playhead to it) or dragged along the timeline (moved when let
/// go).
fn key_interact(app: &mut RustGisApp, ui: &Ui, resp: &egui::Response, pick: Pick, t_of: &dyn Fn(f32) -> f64, t: f64) {
    if resp.clicked() {
        app.ws.motion.pick = pick.clone();
        app.ws.motion.t = t;
    }
    if resp.dragged()
        && let Some(pos) = ui.ctx().pointer_interact_pos()
    {
        app.ws.motion.pick = pick.clone();
        app.ws.motion.drag = Some((pick.clone(), t_of(pos.x)));
    }
    if resp.drag_stopped()
        && let Some((d, to)) = app.ws.motion.drag.take()
    {
        match d {
            Pick::Camera(i) => run(app, "motion.key", json!({"index": i, "t": to})),
            Pick::Opacity(name, i) => {
                let k = motion_of(app).tracks.iter().find(|tr| tr.layer == name).and_then(|tr| tr.opacity.get(i)).cloned();
                if let Some(k) = k {
                    run(app, "motion.layer", json!({"layer": name, "t": k.t, "remove": true}));
                    run(app, "motion.layer", json!({"layer": name, "t": to, "opacity": k.value, "ease": k.ease.code()}));
                }
            }
            _ => {}
        }
        app.ws.motion.t = to;
    }
}

fn draw_ruler(app: &mut RustGisApp, ui: &Ui, ruler: Rect, x0: f32, pps: f32, duration: f64, fps: f64, tk: &Tokens) {
    let p = ui.painter().with_clip_rect(ruler);
    p.rect_filled(ruler, 0.0, tk.pane_header);
    let x_of = |t: f64| x0 + t as f32 * pps;
    // A tick a second (or every few, when they crowd), labelled.
    let every = [1.0, 2.0, 5.0, 10.0, 30.0, 60.0].into_iter().find(|s| *s as f32 * pps >= 40.0).unwrap_or(120.0);
    let mut s = 0.0;
    while s <= duration + 1e-9 {
        let x = x_of(s);
        p.line_segment([pos2(x, ruler.max.y - 6.0), pos2(x, ruler.max.y)], Stroke::new(1.0, tk.text_dim));
        p.text(
            pos2(x + 2.0, ruler.min.y + 2.0),
            egui::Align2::LEFT_TOP,
            format!("{}s", s as u64),
            crate::theme::regular(10.0),
            tk.text_dim,
        );
        s += every;
    }
    // The end of the composition.
    let end = x_of(duration);
    p.rect_filled(Rect::from_min_max(pos2(end, ruler.min.y), ruler.max), 0.0, Color32::from_black_alpha(80));
    let px = x_of(app.ws.motion.t);
    p.add(egui::Shape::convex_polygon(
        vec![
            pos2(px - 6.0, ruler.min.y),
            pos2(px + 6.0, ruler.min.y),
            pos2(px + 6.0, ruler.max.y - 6.0),
            pos2(px, ruler.max.y),
            pos2(px - 6.0, ruler.max.y - 6.0),
        ],
        PLAYHEAD,
        Stroke::NONE,
    ));
    let resp = ui.interact(ruler, egui::Id::unique("motion_ruler"), Sense::click_and_drag());
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let st = &mut app.ws.motion;
        // Snapped to a frame.
        let t = (f64::from((pos.x - x0) / pps)).clamp(0.0, duration);
        st.t = (t * fps).round() / fps.max(1.0);
        st.playing = false;
    }
}

/// The right pane: the composition's settings, what is picked, camera moves, titles and render.
pub fn properties(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    if !app.ws.motion.on {
        ui.label(tl!("Motion Studio turns KHGIS into a video editor for maps: camera keyframes, fades, lines that draw themselves and titles on a timeline, rendered to a video."));
        if ui.button(tl!("Open Motion Studio")).clicked() {
            let _ = app.run("ui.motionStudio", Value::Null);
        }
        return;
    }
    egui::ScrollArea::vertical().id_salt("motion_props").show(ui, |ui| {
        composition(app, ui);
        picked(app, ui, tk);
        moves(app, ui, tk);
        titles(app, ui);
        render_ui(app, ui, tk);
    });
}

fn composition(app: &mut RustGisApp, ui: &mut Ui) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Composition")).strong()).id_salt("motion_comp").default_open(true).show(
        ui,
        |ui| {
            let m = motion_of(app).clone();
            ui.horizontal(|ui| {
                ui.label(tl!("Frame"));
                let shown = motion::SIZES
                    .iter()
                    .find(|s| s.1 == m.width && s.2 == m.height)
                    .map_or_else(|| format!("{} × {}", m.width, m.height), |s| tl!(s.0).to_string());
                egui::ComboBox::from_id_salt("motion_size").selected_text(shown).show_ui(ui, |ui| {
                    for (name, w, h) in motion::SIZES {
                        if ui.selectable_label(m.width == w && m.height == h, format!("{}  ({w} × {h})", tl!(name))).clicked() {
                            run(app, "motion.settings", json!({"width": w, "height": h}));
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Frame rate"));
                for fps in motion::FPS {
                    if ui.selectable_label((m.fps - fps).abs() < 1e-9, format!("{fps}")).clicked() {
                        run(app, "motion.settings", json!({"fps": fps}));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Duration (s)"));
                let mut d = m.duration;
                if ui
                    .add(egui::DragValue::new(&mut d).range(motion::DURATION.0..=motion::DURATION.1).speed(0.2).fixed_decimals(1))
                    .changed()
                {
                    run(app, "motion.settings", json!({"duration": d}));
                }
            });
        },
    );
}

fn picked(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    let m = motion_of(app).clone();
    match app.ws.motion.pick.clone() {
        Pick::Camera(i) => {
            let Some(k) = m.camera.get(i).cloned() else {
                app.ws.motion.pick = Pick::None;
                return;
            };
            egui::CollapsingHeader::new(
                egui::RichText::new(crate::i18n::fmt("Camera keyframe {n}", &[("n", &(i + 1).to_string())])).strong().color(CAMERA),
            )
            .id_salt("motion_pick_cam")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("motion_cam_grid").num_columns(2).show(ui, |ui| {
                    let mut v = k.clone();
                    let mut changed = None;
                    for (label, val, speed, key) in [
                        ("Time (s)", &mut v.t, 0.05, "t"),
                        ("Longitude", &mut v.lon, 0.001, "lon"),
                        ("Latitude", &mut v.lat, 0.001, "lat"),
                        ("Scale 1:", &mut v.scale, 50.0, "scale"),
                        ("Bearing (°)", &mut v.bearing, 1.0, "bearing"),
                        ("Tilt (°)", &mut v.pitch, 0.5, "pitch"),
                    ] {
                        ui.label(tl!(label));
                        if ui.add(egui::DragValue::new(val).speed(speed)).changed() {
                            changed = Some((key, *val));
                        }
                        ui.end_row();
                    }
                    ui.label(tl!("Reached by"));
                    egui::ComboBox::from_id_salt("motion_ease").selected_text(ease_label(k.ease)).show_ui(ui, |ui| {
                        for e in [Ease::Smooth, Ease::Linear, Ease::Hold, Ease::Fly] {
                            if ui.selectable_label(k.ease == e, ease_label(e)).clicked() {
                                run(app, "motion.key", json!({"index": i, "ease": e.code()}));
                            }
                        }
                    });
                    ui.end_row();
                    if let Some((key, val)) = changed {
                        let _ = app.run("motion.key", json!({"index": i, key: val}));
                        app.ws.motion.applied = None;
                        if key == "t" {
                            // The keyframe keeps its place in the list only while its time
                            // keeps its order; the playhead follows it.
                            app.ws.motion.t = val;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(tl!("Set to the current view")).on_hover_text(tl!("This keyframe takes the map's view now")).clicked() {
                        run(app, "motion.key", json!({"index": i, "fromView": true}));
                    }
                    if ui.button(tl!("Delete")).clicked() {
                        run(app, "motion.key", json!({"index": i, "remove": true}));
                        app.ws.motion.pick = Pick::None;
                    }
                });
            });
        }
        Pick::Title(i) => {
            let Some(ti) = m.titles.get(i).cloned() else {
                app.ws.motion.pick = Pick::None;
                return;
            };
            egui::CollapsingHeader::new(egui::RichText::new(tl!("Title")).strong().color(TITLE))
                .id_salt("motion_pick_title")
                .default_open(true)
                .show(ui, |ui| {
                    let mut text = ti.text.clone();
                    let mut sub = ti.sub.clone();
                    ui.label(tl!("Text"));
                    if ui.text_edit_singleline(&mut text).changed() {
                        let _ = app.run("motion.title", json!({"index": i, "text": text}));
                    }
                    ui.label(tl!("Second line"));
                    if ui.text_edit_singleline(&mut sub).changed() {
                        let _ = app.run("motion.title", json!({"index": i, "sub": sub}));
                    }
                    egui::Grid::new("motion_title_grid").num_columns(2).show(ui, |ui| {
                        let (mut a, mut b, mut size) = (ti.start, ti.end, ti.size * 100.0);
                        ui.label(tl!("From (s)"));
                        if ui.add(egui::DragValue::new(&mut a).speed(0.05).range(0.0..=m.duration)).changed() {
                            let _ = app.run("motion.title", json!({"index": i, "start": a, "end": ti.end}));
                        }
                        ui.end_row();
                        ui.label(tl!("To (s)"));
                        if ui.add(egui::DragValue::new(&mut b).speed(0.05).range(0.0..=m.duration)).changed() {
                            let _ = app.run("motion.title", json!({"index": i, "end": b}));
                        }
                        ui.end_row();
                        ui.label(tl!("Size (% of height)"));
                        if ui.add(egui::DragValue::new(&mut size).speed(0.1).range(1.0..=30.0)).changed() {
                            let _ = app.run("motion.title", json!({"index": i, "size": size / 100.0}));
                        }
                        ui.end_row();
                        ui.label(tl!("Place"));
                        ui.horizontal(|ui| {
                            for (pl, label) in [(Place::LowerLeft, "Lower third"), (Place::Center, "Centre"), (Place::Top, "Top")] {
                                if ui.selectable_label(ti.place == pl, tl!(label)).clicked() {
                                    let _ = app.run("motion.title", json!({"index": i, "place": pl.code()}));
                                }
                            }
                        });
                        ui.end_row();
                    });
                    if ui.button(tl!("Delete")).clicked() {
                        run(app, "motion.title", json!({"index": i, "remove": true}));
                        app.ws.motion.pick = Pick::None;
                    }
                });
        }
        Pick::Opacity(name, i) => {
            let Some(k) = m.tracks.iter().find(|tr| tr.layer == name).and_then(|tr| tr.opacity.get(i)).cloned() else {
                app.ws.motion.pick = Pick::None;
                return;
            };
            egui::CollapsingHeader::new(
                egui::RichText::new(crate::i18n::fmt("{layer}: opacity", &[("layer", &name)])).strong().color(LAYER),
            )
            .id_salt("motion_pick_op")
            .default_open(true)
            .show(ui, |ui| {
                let mut v = k.value;
                ui.horizontal(|ui| {
                    ui.label(tl!("Opacity (%)"));
                    if ui.add(egui::Slider::new(&mut v, 0.0..=100.0)).changed() {
                        let _ = app.run("motion.layer", json!({"layer": name, "t": k.t, "opacity": v, "ease": k.ease.code()}));
                        app.ws.motion.applied = None;
                    }
                });
                if ui.button(tl!("Delete")).clicked() {
                    run(app, "motion.layer", json!({"layer": name, "t": k.t, "remove": true}));
                    app.ws.motion.pick = Pick::None;
                }
            });
        }
        Pick::None => {
            ui.label(egui::RichText::new(tl!("Click a keyframe ◆ or a title on the timeline to edit it here. Double-click the Camera row to add a keyframe; right-click a layer's name to fade it or draw it.")).small().color(tk.text_dim));
        }
    }
}

fn ease_label(e: Ease) -> String {
    match e {
        Ease::Smooth => tl!("Easy ease (smooth)"),
        Ease::Linear => tl!("Linear"),
        Ease::Hold => tl!("Hold (jump)"),
        Ease::Fly => tl!("Fly (rise on the way)"),
    }
    .to_string()
}

/// Google Earth Studio's quick moves.
fn moves(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Camera moves (Earth Studio)")).strong())
        .id_salt("motion_moves")
        .default_open(true)
        .show(ui, |ui| {
            ui.label(egui::RichText::new(tl!("Each starts at the playhead, from the map's view now.")).small().color(tk.text_dim));
            let at = app.ws.motion.t;
            let mut secs = app.ws.motion.seconds();
            ui.horizontal(|ui| {
                ui.label(tl!("Seconds"));
                if ui.add(egui::DragValue::new(&mut secs).range(0.5..=120.0).speed(0.2)).changed() {
                    app.ws.motion.move_seconds = secs;
                }
                ui.label(tl!("Turn (°)"));
                ui.add(egui::DragValue::new(&mut app.ws.motion.orbit_turn).range(-1080.0..=1080.0).speed(5.0));
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(tl!("⟳ Orbit")).on_hover_text(tl!("Circle round the middle of the view, tilted")).clicked() {
                    let turn = app.ws.motion.orbit_turn;
                    run(app, "motion.generate", json!({"kind": "orbit", "at": at, "seconds": secs, "turn": turn}));
                }
                if ui.button(tl!("🌍 Zoom in from space")).on_hover_text(tl!("From high above the Earth down to the view now")).clicked()
                {
                    run(app, "motion.generate", json!({"kind": "zoomIn", "at": at, "seconds": secs}));
                }
            });
            let names: Vec<(String, rustgis_engine::data::GeometryType)> =
                app.session.map().layers.iter().filter(|l| !l.is_raster()).map(|l| (l.name.clone(), l.dataset.geometry_type)).collect();
            if names.is_empty() {
                return;
            }
            if !names.iter().any(|n| n.0 == app.ws.motion.move_layer) {
                app.ws.motion.move_layer = names[0].0.clone();
            }
            crate::rslab::pick(
                ui,
                "motion_move_layer",
                "Layer",
                &mut app.ws.motion.move_layer,
                &names.iter().map(|n| n.0.clone()).collect::<Vec<_>>(),
            );
            let layer = app.ws.motion.move_layer.clone();
            let kind = names.iter().find(|n| n.0 == layer).map(|n| n.1);
            ui.horizontal_wrapped(|ui| {
                if ui.button(tl!("✈ Fly to it")).on_hover_text(tl!("Rise, travel and come down over the whole layer")).clicked() {
                    run(app, "motion.generate", json!({"kind": "flyTo", "at": at, "seconds": secs, "layer": layer}));
                }
                if ui
                    .button(tl!("📍 Tour its features"))
                    .on_hover_text(tl!("Fly from one feature to the next, holding at each, with its name as a title"))
                    .clicked()
                {
                    let field = app.ws.motion.label_field.clone();
                    let mut p = json!({"kind": "tour", "at": at, "seconds": secs.min(8.0), "layer": layer});
                    if !field.is_empty() {
                        p["labelField"] = json!(field);
                    }
                    run(app, "motion.generate", p);
                }
                if kind == Some(rustgis_engine::data::GeometryType::Polyline)
                    && ui
                        .button(tl!("🛣 Follow the line"))
                        .on_hover_text(tl!("Fly along its first line, facing the way on, the line drawing itself"))
                        .clicked()
                {
                    run(app, "motion.generate", json!({"kind": "follow", "at": at, "seconds": secs.max(8.0), "layer": layer}));
                }
            });
            let fields: Vec<String> = std::iter::once(String::new()).chain(crate::rslab::fields(app, &layer)).collect();
            crate::rslab::pick(ui, "motion_label_field", "Tour titles from", &mut app.ws.motion.label_field, &fields);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tl!("Clear the camera")).clicked() {
                    run(app, "motion.clear", json!({"what": "camera"}));
                }
                if ui.button(tl!("Clear everything")).clicked() {
                    run(app, "motion.clear", json!({}));
                    app.ws.motion.pick = Pick::None;
                }
            });
        });
}

fn titles(app: &mut RustGisApp, ui: &mut Ui) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Titles")).strong()).id_salt("motion_titles").default_open(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.ws.motion.new_title).hint_text(tl!("Title text")).desired_width(160.0));
            if ui.button(tl!("Add at the playhead")).clicked() {
                let t = app.ws.motion.t;
                let text = if app.ws.motion.new_title.trim().is_empty() {
                    app.session.map().name.clone()
                } else {
                    app.ws.motion.new_title.clone()
                };
                run(app, "motion.title", json!({"text": text, "start": t}));
                app.ws.motion.pick = Pick::Title(motion_of(app).titles.len().saturating_sub(1));
            }
        });
        let list: Vec<(usize, String, f64)> = motion_of(app).titles.iter().enumerate().map(|(i, t)| (i, t.text.clone(), t.start)).collect();
        for (i, text, start) in list {
            if ui.selectable_label(app.ws.motion.pick == Pick::Title(i), format!("{:.1}s  {text}", start)).clicked() {
                app.ws.motion.pick = Pick::Title(i);
                app.ws.motion.t = start + 0.5;
            }
        }
    });
}

fn render_ui(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Render")).strong()).id_salt("motion_render").default_open(true).show(ui, |ui| {
        let desktop = app.services.download.is_none();
        let formats: &[(&str, &str)] = if desktop {
            &[("mp4", "MP4 video (needs ffmpeg)"), ("gif", "Animated GIF"), ("zip", "PNG frames (zip), for After Effects or Premiere")]
        } else {
            &[("gif", "Animated GIF (up to 960 px wide)"), ("zip", "PNG frames (zip), for After Effects or Premiere")]
        };
        if !formats.iter().any(|f| f.0 == app.ws.motion.format) {
            app.ws.motion.format = formats[0].0;
        }
        for (code, label) in formats {
            ui.radio_value(&mut app.ws.motion.format, code, tl!(label));
        }
        let m = motion_of(app);
        ui.label(egui::RichText::new(crate::i18n::fmt("{n} frames", &[("n", &m.frames().to_string())])).small().color(tk.text_dim));
        if app.ws.motion.render.is_none() && ui.button(format!("🎬 {}", tl!("Render"))).clicked() {
            render(app);
        }
    });
}

/// Renders the composition: on the desktop through Export Motion (its own thread), in the
/// browser frame by frame.
pub fn render(app: &mut RustGisApp) {
    let m = motion_of(app).clone();
    if let Err(e) = rustgis_engine::cmd::motion::check_export(&m) {
        app.ws.motion.said = Some((false, e));
        return;
    }
    let guide = app.ws.motion.guide.map_or_else(
        || rustgis_engine::cmd::motion::guide_size(&m, app.session.view_size),
        |g| (f64::from(g.width()), f64::from(g.height())),
    );
    app.ws.motion.playing = false;
    let format = app.ws.motion.format;
    if app.services.download.is_none() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Err(e) = crate::exportjob::idle(app) {
                app.ws.motion.said = Some((false, e));
                return;
            }
            let name = format!("{}.{format}", app.session.map().name);
            if let Some(path) = crate::dialogs::pick_save(&name, &[format], tl!("Motion")) {
                if let Err(e) = crate::exportjob::start(app, "map.exportMotion", json!({"path": path, "guide": [guide.0, guide.1]})) {
                    app.ws.motion.said = Some((false, e));
                } else {
                    app.ws.motion.said =
                        Some((true, crate::i18n::fmt("Rendering {path}: its progress is in the status bar", &[("path", &path)])));
                }
            }
        }
        return;
    }
    // In the browser: a GIF at most 960 pixels wide.
    let mut motion = m;
    let gif = format == "gif";
    if gif && motion.width > 960 {
        let k = 960.0 / f64::from(motion.width);
        motion.width = 960;
        motion.height = ((f64::from(motion.height) * k).round() as u32).max(16);
    }
    let sink = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let encoder = if gif {
        let mut e = image::codecs::gif::GifEncoder::new_with_speed(Sink(sink.clone()), 10);
        let _ = e.set_repeat(image::codecs::gif::Repeat::Infinite);
        Some(e)
    } else {
        None
    };
    app.ws.motion.render = Some(Render { motion, guide, gif, next: 0, tries: 0, encoder, sink, pngs: Vec::new(), bytes: 0 });
    app.ws.motion.said = None;
}

/// One frame of a browser render: drawn, and drawn again while its tiles arrive (at most twenty
/// times), then kept; the file downloaded at the end.
fn step_render(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(r) = app.ws.motion.render.as_mut() else { return };
    ctx.request_repaint();
    let n = r.motion.frames();
    if r.next < n {
        let t = r.next as f64 / r.motion.fps;
        let mut map = app.session.map().detached();
        let drawn = rustgis_engine::cmd::motion::frame_png(&mut map, &r.motion, t, r.guide);
        let waiting = rustgis_engine::render::rustgis_tiles::cache::in_flight() > 0;
        let png = match drawn {
            Err(e) => {
                app.ws.motion.render = None;
                app.ws.motion.said = Some((false, e));
                return;
            }
            Ok(png) => png,
        };
        if waiting && r.tries < 20 {
            r.tries += 1;
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
            return;
        }
        r.tries = 0;
        r.bytes += png.len();
        if let Some(enc) = r.encoder.as_mut() {
            let ms = (1000.0 / r.motion.fps).round().max(10.0) as u32;
            let frame = image::load_from_memory_with_format(&png, image::ImageFormat::Png).map(|i| i.to_rgba8());
            match frame {
                Ok(img) => {
                    if let Err(e) = enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(ms, 1))) {
                        app.ws.motion.render = None;
                        app.ws.motion.said = Some((false, e.to_string()));
                        return;
                    }
                }
                Err(e) => {
                    app.ws.motion.render = None;
                    app.ws.motion.said = Some((false, e.to_string()));
                    return;
                }
            }
        } else {
            // A zip of PNGs holds every frame until it is written: refused past 1.5 GB.
            if r.bytes > 1_500_000_000 {
                app.ws.motion.render = None;
                app.ws.motion.said =
                    Some((false, tl!("The frames passed 1.5 GB: render a GIF, a smaller frame or a shorter composition").to_string()));
                return;
            }
            r.pngs.push((format!("frame_{:05}.png", r.next + 1), png));
        }
        r.next += 1;
        return;
    }
    // Done: the file.
    let Some(mut r) = app.ws.motion.render.take() else { return };
    let name = format!("{}.{}", app.session.map().name, if r.gif { "gif" } else { "zip" });
    let bytes = if r.gif {
        drop(r.encoder.take());
        std::mem::take(&mut *r.sink.borrow_mut())
    } else {
        match rustgis_engine::data::zip::write(&r.pngs) {
            Ok(b) => b,
            Err(e) => {
                app.ws.motion.said = Some((false, e));
                return;
            }
        }
    };
    let size = bytes.len();
    let result = match app.services.download.as_ref() {
        Some(download) => download(&name, std::sync::Arc::new(bytes)),
        None => Err("no download here".into()),
    };
    app.ws.motion.said = Some(match result {
        Ok(()) => (true, crate::i18n::fmt("{name} rendered ({mb} MB)", &[("name", &name), ("mb", &format!("{:.1}", size as f64 / 1e6))])),
        Err(e) => (false, e),
    });
}

/// Space plays and pauses while Motion Studio is on and no text is being typed.
pub fn keys(app: &mut RustGisApp, ctx: &egui::Context) {
    if !app.ws.motion.on || ctx.egui_wants_keyboard_input() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
        let d = motion_of(app).duration;
        let st = &mut app.ws.motion;
        if !st.playing && st.t >= d - 1e-6 {
            st.t = 0.0;
        }
        st.playing = !st.playing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_studio_turns_on_and_off_and_plays_its_frames() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        let ribbon = app.ui.ribbon_minimized;
        app.run("ui.motionStudio", Value::Null).unwrap();
        assert!(app.ws.motion.on && app.ui.ribbon_minimized && app.ui.right == Some(crate::RightPane::Motion));
        app.run("motion.key", json!({"t": 0, "lon": 104.9, "lat": 11.55, "scale": 50000})).unwrap();
        app.run("motion.key", json!({"t": 4, "lon": 105.9, "lat": 12.55, "scale": 50000, "ease": "linear"})).unwrap();
        app.ws.motion.t = 2.0;
        advance(&mut app, 0.0);
        let c = app.session.map().center_lonlat();
        assert!((c.x - 105.4).abs() < 1e-6 && (c.y - 12.05).abs() < 1e-6, "{c:?}");
        // Playing moves the playhead on, and stops at the end.
        app.ws.motion.playing = true;
        for _ in 0..100 {
            advance(&mut app, 0.1);
        }
        // The composition lasts its default ten seconds.
        assert!(!app.ws.motion.playing && (app.ws.motion.t - 10.0).abs() < 1e-9);
        let c = app.session.map().center_lonlat();
        assert!((c.x - 105.9).abs() < 1e-6, "the last keyframe's view, held");
        app.run("ui.motionStudio", Value::Null).unwrap();
        assert!(!app.ws.motion.on);
        assert_eq!(app.ui.ribbon_minimized, ribbon);
        assert_eq!(app.ui.right, None);
    }
}
