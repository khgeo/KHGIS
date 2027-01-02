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
    Pin(usize),
    Mover(usize),
    Image(usize),
    Media(usize),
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
    routes: Option<rustgis_engine::cmd::motion::Routes>,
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
    /// Routes read for the travellers, and pictures made textures (by a key of their data).
    routes: rustgis_engine::cmd::motion::Routes,
    textures: Vec<(String, egui::TextureHandle, f64)>,
    /// A picture being chosen in the browser.
    picking: Option<crate::Slot<Result<String, String>>>,
    /// The template chosen and its options.
    pub template: String,
    pub t_layer: String,
    pub t_label: String,
    pub t_value: String,
    pub t_title: String,
    pub look: String,
    pub pace: String,
    pub frame: String,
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
    st.routes.clear();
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
    app.ws.motion.routes.clear();
}

/// Deletes what is picked on the timeline (the Delete key, or 🗑).
pub fn delete_picked(app: &mut RustGisApp) {
    let pick = std::mem::take(&mut app.ws.motion.pick);
    match pick {
        Pick::None => {}
        Pick::Camera(i) => run(app, "motion.key", json!({"index": i, "remove": true})),
        Pick::Opacity(name, i) => {
            let t = motion_of(app).tracks.iter().find(|tr| tr.layer == name).and_then(|tr| tr.opacity.get(i)).map(|k| k.t);
            if let Some(t) = t {
                run(app, "motion.layer", json!({"layer": name, "t": t, "remove": true}));
            }
        }
        Pick::Title(i) => run(app, "motion.title", json!({"index": i, "remove": true})),
        Pick::Pin(i) => run(app, "motion.element", json!({"kind": "pin", "index": i, "remove": true})),
        Pick::Mover(i) => run(app, "motion.element", json!({"kind": "mover", "index": i, "remove": true})),
        Pick::Image(i) => run(app, "motion.element", json!({"kind": "image", "index": i, "remove": true})),
        Pick::Media(i) => run(app, "motion.media", json!({"index": i, "remove": true})),
    }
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
    // Pins, routes, pictures, video places and titles: what the frame draws.
    let (vw, vh) = (f64::from(rect.width()), f64::from(rect.height()));
    for mv in &m.movers {
        if !app.ws.motion.routes.iter().any(|(n, _)| *n == mv.layer)
            && let Ok(line) = rustgis_engine::cmd::motion::route_of(app.session.map(), &mv.layer)
        {
            app.ws.motion.routes.push((mv.layer.clone(), line));
        }
    }
    let aspects: Vec<Option<f64>> = (0..m.images.len()).map(|i| texture(app, p.ctx(), &m, i).map(|(_, a)| a)).collect();
    let marks = {
        let map = app.session.map();
        let routes = &app.ws.motion.routes;
        let to_px = |lon: f64, lat: f64| -> Option<(f64, f64)> {
            let mc = map.to_map(rustgis_engine::geom::Coord::new(lon, lat))?;
            let (x, y) = map.camera.to_screen(mc, vw, vh);
            (x.is_finite() && y.is_finite()).then_some((x - gx, y - gy))
        };
        let route = |name: &str| routes.iter().find(|(n, _)| n == name).map(|(_, l)| l.clone());
        let aspect = |i: usize| aspects.get(i).copied().flatten();
        m.marks(t, gw, gh, true, &to_px, &route, &aspect)
    };
    let gp = p.with_clip_rect(g);
    for mk in &marks {
        paint_mark(app, &gp, g.min, mk, &m);
    }
    // The middle of the frame, where a new pin goes.
    let c = g.center();
    for (a, b) in [(vec2(-7.0, 0.0), vec2(7.0, 0.0)), (vec2(0.0, -7.0), vec2(0.0, 7.0))] {
        p.line_segment([c + a, c + b], Stroke::new(1.0, Color32::from_white_alpha(120)));
    }
    // The frame's size and the time, at its top left.
    let info = format!("{} × {} · {} fps · {}", m.width, m.height, m.fps, motion::timecode(t, m.fps));
    p.text(g.min + vec2(6.0, -6.0), egui::Align2::LEFT_BOTTOM, info, crate::theme::regular(11.0), Color32::from_white_alpha(200));
}

/// Picture `i` as a texture, and its height for its width (made once, at most 1,024 pixels
/// across).
fn texture(app: &mut RustGisApp, ctx: &egui::Context, m: &Motion, i: usize) -> Option<(egui::TextureId, f64)> {
    let pic = m.images.get(i)?;
    let key = format!("{}:{}", pic.data.len(), pic.data.get(..64.min(pic.data.len())).unwrap_or(""));
    if let Some((_, tex, a)) = app.ws.motion.textures.iter().find(|(k, _, _)| *k == key) {
        return Some((tex.id(), *a));
    }
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(pic.data.trim()).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let img = if img.width() > 1024 {
        img.resize(1024, 1024 * img.height() / img.width().max(1), image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let aspect = f64::from(rgba.height()) / f64::from(rgba.width().max(1));
    let tex = ctx.load_texture(
        format!("motion_picture_{key}"),
        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
        egui::TextureOptions::LINEAR,
    );
    let id = tex.id();
    app.ws.motion.textures.push((key, tex, aspect));
    if app.ws.motion.textures.len() > 32 {
        drop(app.ws.motion.textures.remove(0));
    }
    Some((id, aspect))
}

fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// Draws one mark of the frame on the map, `o` the frame's top left.
fn paint_mark(app: &mut RustGisApp, p: &Painter, o: Pos2, mk: &motion::Mark, m: &Motion) {
    use motion::Mark;
    let at = |x: f64, y: f64| o + vec2(x as f32, y as f32);
    let rect = |r: &[f64; 4]| Rect::from_min_size(at(r[0], r[1]), vec2(r[2] as f32, r[3] as f32));
    match mk {
        Mark::Rect { r, fill, round } => {
            p.rect_filled(rect(r), CornerRadius::same(round.clamp(0.0, 200.0) as u8), rgba(*fill));
        }
        Mark::Poly { pts, fill, stroke } => {
            let pts: Vec<Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
            fill_polygon(p, &pts, rgba(*fill));
            if let Some((w, c)) = stroke {
                p.add(egui::Shape::closed_line(pts, Stroke::new(*w as f32, rgba(*c))));
            }
        }
        Mark::Line { pts, width, color } => {
            p.add(egui::Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), Stroke::new(*width as f32, rgba(*color))));
        }
        Mark::Ring { c, r, width, color } => {
            p.circle_stroke(at(c.0, c.1), *r as f32, Stroke::new(*width as f32, rgba(*color)));
        }
        Mark::Text { text, x, y, px, color, bold, align } => {
            let font = if *bold { crate::theme::semibold(*px as f32) } else { crate::theme::regular(*px as f32) };
            let anchor = match align {
                0 => egui::Align2::LEFT_CENTER,
                2 => egui::Align2::RIGHT_CENTER,
                _ => egui::Align2::CENTER_CENTER,
            };
            p.text(at(*x, *y), anchor, text, font, rgba(*color));
        }
        Mark::Image { index, r, alpha } => {
            if let Some((id, _)) = texture(app, p.ctx(), m, *index) {
                let tint = Color32::from_white_alpha((255.0 * alpha) as u8);
                p.image(id, rect(r), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            }
        }
        Mark::Video { index, r } => {
            let rr = rect(r);
            p.rect_filled(rr, 0.0, Color32::from_rgb(18, 18, 24));
            p.rect_stroke(rr, 0.0, Stroke::new(1.0, Color32::from_white_alpha(120)), egui::StrokeKind::Inside);
            let name = m.media.get(*index).map(|c| file_name(&c.path)).unwrap_or_default();
            p.text(
                rr.center(),
                egui::Align2::CENTER_CENTER,
                format!("🎬 {name}"),
                crate::theme::regular(12.0),
                Color32::from_white_alpha(220),
            );
            p.text(
                rr.center() + vec2(0.0, 16.0),
                egui::Align2::CENTER_CENTER,
                tl!("plays in the MP4"),
                crate::theme::regular(10.0),
                Color32::from_white_alpha(150),
            );
        }
    }
}

/// Fills a simple polygon (convex or not) by cutting it into triangles (ear clipping).
fn fill_polygon(p: &Painter, pts: &[Pos2], color: Color32) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    let area: f32 = (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum();
    let ccw = area > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut mesh = egui::Mesh::default();
    for q in pts {
        mesh.colored_vertex(*q, color);
    }
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let k = idx.len();
        let mut cut = None;
        for i in 0..k {
            let (a, b, c) = (idx[(i + k - 1) % k], idx[i], idx[(i + 1) % k]);
            let turn = cross(pts[a], pts[b], pts[c]);
            if (turn > 0.0) != ccw || turn == 0.0 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == a || j == b || j == c {
                    return false;
                }
                let (d1, d2, d3) = (cross(pts[a], pts[b], pts[j]), cross(pts[b], pts[c], pts[j]), cross(pts[c], pts[a], pts[j]));
                (d1 > 0.0) == ccw && (d2 > 0.0) == ccw && (d3 > 0.0) == ccw
            });
            if !inside {
                mesh.add_triangle(a as u32, b as u32, c as u32);
                cut = Some(i);
                break;
            }
        }
        match cut {
            Some(i) => {
                idx.remove(i);
            }
            None => break,
        }
    }
    if idx.len() == 3 {
        mesh.add_triangle(idx[0] as u32, idx[1] as u32, idx[2] as u32);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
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
    poll_picture(app);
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
    // The controls wrap onto a second line when the timeline is narrow, rather than overlap.
    ui.horizontal_wrapped(|ui| {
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
        ui.menu_button(format!("+ {}", tl!("Add")), |ui| add_menu(app, ui));
        let has = app.ws.motion.pick != Pick::None;
        if ui.add_enabled(has, egui::Button::new("🗑")).on_hover_text(tl!("Delete what is picked (Delete)")).clicked() {
            delete_picked(app);
        }
        ui.separator();
        ui.label(tl!("Zoom"));
        let st = &mut app.ws.motion;
        ui.add(egui::Slider::new(&mut st.zoom, 0.0..=400.0).show_value(false))
            .on_hover_text(tl!("Pixels a second (left: the whole composition)"));
        ui.separator();
        ui.label(egui::RichText::new(format!("{:.1} s", m.duration)).color(tk.text_dim));
        let busy = app.ws.motion.render.is_some();
        if ui
            .add_enabled(!busy, egui::Button::new(egui::RichText::new(format!("🎬 {}", tl!("Render"))).color(tk.accent)))
            .on_hover_text(tl!("Render the composition to a video or frames"))
            .clicked()
        {
            render(app);
        }
    });
    // A render's progress on a line of its own, across the timeline.
    if let Some((done, all)) = app.ws.motion.render.as_ref().map(|r| (r.next, r.motion.frames())) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tl!("Rendering")).color(tk.text_dim));
            let cancel_w = 90.0;
            let w = (ui.available_width() - cancel_w).max(80.0);
            ui.add(
                egui::ProgressBar::new(done as f32 / all.max(1) as f32)
                    .desired_width(w)
                    .text(crate::i18n::fmt("frame {n} of {all}", &[("n", &done.to_string()), ("all", &all.to_string())])),
            );
            if ui.button(tl!("Cancel")).clicked() {
                app.ws.motion.render = None;
                app.ws.motion.said = Some((false, tl!("Render cancelled").to_string()));
            }
        });
    }
    if let Some((ok, text)) = app.ws.motion.said.clone() {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&text).color(if ok { tk.green } else { tk.red }).small());
            if ui.small_button("×").clicked() {
                app.ws.motion.said = None;
            }
        });
    }
}

/// What can be added at the playhead.
fn add_menu(app: &mut RustGisApp, ui: &mut Ui) {
    let t = app.ws.motion.t;
    ui.label(egui::RichText::new(tl!("At the middle of the frame (move the map first):")).small().weak());
    for (style, label) in [("drop", "📍 Location pin"), ("pulse", "🔴 Pulsing dot"), ("callout", "↗ Callout"), ("label", "T Floating text")]
    {
        if ui.button(tl!(label)).clicked() {
            let text = app.session.map().name.clone();
            run(app, "motion.element", json!({"kind": "pin", "start": t, "end": t + 4.0, "style": style, "text": text}));
            app.ws.motion.pick = Pick::Pin(motion_of(app).pins.len().saturating_sub(1));
            ui.close();
        }
    }
    ui.separator();
    let lines: Vec<String> = app
        .session
        .map()
        .layers
        .iter()
        .filter(|l| !l.is_raster() && l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polyline)
        .map(|l| l.name.clone())
        .collect();
    if lines.is_empty() {
        ui.add_enabled(false, egui::Button::new(tl!("✈ Animated route on…")))
            .on_disabled_hover_text(tl!("Add a line layer (a route, a road, a river) first"));
    } else {
        ui.menu_button(tl!("✈ Animated route on…"), |ui| {
            for l in &lines {
                if ui.button(l).clicked() {
                    run(app, "motion.element", json!({"kind": "mover", "layer": l, "start": t, "end": t + 6.0}));
                    app.ws.motion.pick = Pick::Mover(motion_of(app).movers.len().saturating_sub(1));
                    ui.close();
                }
            }
        });
    }
    if ui.button(tl!("T Title")).clicked() {
        let text = app.session.map().name.clone();
        run(app, "motion.title", json!({"text": text, "start": t}));
        app.ws.motion.pick = Pick::Title(motion_of(app).titles.len().saturating_sub(1));
        ui.close();
    }
    ui.separator();
    if ui.button(tl!("🖼 Picture or logo…")).clicked() {
        pick_picture(app);
        ui.close();
    }
    let desktop = app.services.download.is_none();
    if ui
        .add_enabled(desktop, egui::Button::new(tl!("🎬 Video clip…")))
        .on_disabled_hover_text(tl!("Video clips go in an MP4, made in the desktop app"))
        .clicked()
    {
        if let Some(path) = crate::dialogs::pick_open(&["mp4", "mov", "m4v", "webm", "mkv", "avi"], tl!("Video")) {
            run(app, "motion.media", json!({"path": path, "kind": "video", "start": t}));
            app.ws.motion.pick = Pick::Media(motion_of(app).media.len().saturating_sub(1));
        }
        ui.close();
    }
    if ui
        .add_enabled(desktop, egui::Button::new(tl!("🔊 Voice over or music…")))
        .on_disabled_hover_text(tl!("Sound goes in an MP4, made in the desktop app"))
        .clicked()
    {
        if let Some(path) = crate::dialogs::pick_open(&["mp3", "wav", "m4a", "aac", "ogg", "flac"], tl!("Sound")) {
            run(app, "motion.media", json!({"path": path, "kind": "sound", "start": t}));
            app.ws.motion.pick = Pick::Media(motion_of(app).media.len().saturating_sub(1));
        }
        ui.close();
    }
    ui.separator();
    if ui.button(tl!("🗺 More layers…")).on_hover_text(tl!("Add data to the map: each layer gets a row to fade or draw")).clicked() {
        let _ = app.run("ui.addData", Value::Null);
        ui.close();
    }
}

/// A picture chosen from a file: on the desktop from a dialog, in the browser through the page.
fn pick_picture(app: &mut RustGisApp) {
    if let Some(pick) = &app.services.pick_image {
        let slot: crate::Slot<Result<String, String>> = Default::default();
        pick(slot.clone());
        app.ws.motion.picking = Some(slot);
        return;
    }
    let Some(path) = crate::dialogs::pick_open(&["png", "jpg", "jpeg"], tl!("Picture")) else { return };
    read_picture(app, &path);
}

#[cfg(not(target_arch = "wasm32"))]
fn read_picture(app: &mut RustGisApp, path: &str) {
    match std::fs::read(path) {
        Ok(bytes) => {
            use base64::Engine as _;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            add_picture(app, &file_name(path), data);
        }
        Err(e) => app.ws.motion.said = Some((false, format!("{path}: {e}"))),
    }
}

#[cfg(target_arch = "wasm32")]
fn read_picture(app: &mut RustGisApp, path: &str) {
    app.ws.motion.said = Some((false, format!("{path}: the browser picks pictures through the page")));
}

fn add_picture(app: &mut RustGisApp, name: &str, data: String) {
    let t = app.ws.motion.t;
    run(app, "motion.element", json!({"kind": "image", "data": data, "name": name, "start": t, "end": t + 4.0}));
    app.ws.motion.pick = Pick::Image(motion_of(app).images.len().saturating_sub(1));
}

/// A picture the page answered with.
fn poll_picture(app: &mut RustGisApp) {
    let Some(slot) = app.ws.motion.picking.clone() else { return };
    let got = slot.lock().ok().and_then(|mut g| g.take());
    if let Some(r) = got {
        app.ws.motion.picking = None;
        match r {
            Ok(data) => add_picture(app, tl!("Picture"), data),
            Err(e) => app.ws.motion.said = Some((false, e)),
        }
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
    let elements = elements_of(&m);
    let rows = 1 + m.titles.len() + elements.len() + layers.len();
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
        // Pins, travellers, pictures, videos and sounds: a bar each, dragged to move.
        for (e, el) in elements.iter().enumerate() {
            let r = row_rects[1 + m.titles.len() + e];
            p.text(
                names_rect(r.min.y).left_center() + vec2(6.0, 0.0),
                egui::Align2::LEFT_CENTER,
                truncate(&el.label, 30),
                name_font.clone(),
                el.color,
            );
            let bar = Rect::from_min_max(pos2(x_of(el.start), r.min.y + 3.0), pos2(x_of(el.end).max(x_of(el.start) + 4.0), r.max.y - 3.0));
            let picked = app.ws.motion.pick == el.pick;
            p.rect_filled(bar, CornerRadius::same(3), el.color.gamma_multiply(if picked { 0.9 } else { 0.5 }));
            if picked {
                p.rect_stroke(bar, CornerRadius::same(3), Stroke::new(1.5, KEY_PICKED), egui::StrokeKind::Outside);
            }
            let resp =
                ui.interact(bar, egui::Id::unique(("motion_el", e)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
            if resp.clicked() || resp.drag_started() {
                app.ws.motion.pick = el.pick.clone();
            }
            if resp.dragged() {
                let dt = f64::from(resp.drag_delta().x / pps);
                let len = el.end - el.start;
                let start = (el.start + dt).clamp(0.0, (m.duration - len).max(0.0));
                let (id, mut args) = el.command.clone();
                args["start"] = json!(start);
                let _ = app.run(id, args);
            }
            resp.context_menu(|ui| {
                if ui.button(tl!("Delete")).clicked() {
                    app.ws.motion.pick = el.pick.clone();
                    delete_picked(app);
                    ui.close();
                }
            });
        }
        // Layers.
        for (j, (name, line)) in layers.iter().enumerate() {
            let r = row_rects[1 + m.titles.len() + elements.len() + j];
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

/// A timeline bar: what it is, its name and colour, its time, and the command that edits it.
struct Element {
    pick: Pick,
    label: String,
    color: Color32,
    start: f64,
    end: f64,
    command: (&'static str, Value),
}

const PIN: Color32 = Color32::from_rgb(235, 90, 90);
const MOVER: Color32 = Color32::from_rgb(255, 196, 0);
const IMAGE: Color32 = Color32::from_rgb(170, 130, 230);
const MEDIA: Color32 = Color32::from_rgb(90, 200, 220);

fn elements_of(m: &Motion) -> Vec<Element> {
    let mut out = Vec::new();
    for (i, p) in m.pins.iter().enumerate() {
        let text = if p.text.trim().is_empty() { tl!("Place").to_string() } else { p.text.clone() };
        out.push(Element {
            pick: Pick::Pin(i),
            label: format!("📍 {text}"),
            color: PIN,
            start: p.start,
            end: p.end,
            command: ("motion.element", json!({"kind": "pin", "index": i})),
        });
    }
    for (i, v) in m.movers.iter().enumerate() {
        out.push(Element {
            pick: Pick::Mover(i),
            label: format!("✈ {}", v.layer),
            color: MOVER,
            start: v.start,
            end: v.end,
            command: ("motion.element", json!({"kind": "mover", "index": i})),
        });
    }
    for (i, v) in m.images.iter().enumerate() {
        out.push(Element {
            pick: Pick::Image(i),
            label: format!("🖼 {}", v.name),
            color: IMAGE,
            start: v.start,
            end: v.end,
            command: ("motion.element", json!({"kind": "image", "index": i})),
        });
    }
    for (i, v) in m.media.iter().enumerate() {
        let icon = if v.kind == motion::MediaKind::Sound { "🔊" } else { "🎬" };
        out.push(Element {
            pick: Pick::Media(i),
            label: format!("{icon} {}", file_name(&v.path)),
            color: MEDIA,
            start: v.start,
            end: v.end,
            command: ("motion.media", json!({"index": i})),
        });
    }
    out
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
        templates(app, ui, tk);
        composition(app, ui);
        picked(app, ui, tk);
        moves(app, ui, tk);
        titles(app, ui);
        render_ui(app, ui, tk);
    });
}

/// What kind of layer a template is made from: 0 none needed, 1 places (points or polygons), 2 a
/// line, 3 optional (an area to fit).
fn template_takes(code: &str) -> u8 {
    match code {
        "tour" | "journey" | "hub" | "ranking" => 1,
        "route" | "network" => 2,
        _ => 3,
    }
}

fn template_icon(code: &str) -> &'static str {
    match code {
        "spotlight" => "🎯",
        "tour" => "📍",
        "journey" => "✈",
        "hub" => "🕸",
        "ranking" => "🏆",
        "route" => "🏁",
        "layers" => "📚",
        "flyover3d" => "🗻",
        "network" => "🌊",
        _ => "🎬",
    }
}

/// Templates: a whole video made from the map's data, in a look.
fn templates(app: &mut RustGisApp, ui: &mut Ui, tk: &Tokens) {
    let empty = motion_of(app).camera.is_empty() && motion_of(app).pins.is_empty();
    egui::CollapsingHeader::new(egui::RichText::new(tl!("✨ Templates: a video from your data")).strong())
        .id_salt("motion_templates")
        .default_open(empty)
        .show(ui, |ui| {
            let st = &mut app.ws.motion;
            if st.template.is_empty() {
                st.template = "tour".into();
            }
            if st.look.is_empty() {
                st.look = "classic".into();
            }
            // The templates as cards, one a row.
            let w = ui.available_width().max(160.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            {
                for (code, name, what) in rustgis_engine::cmd::motion_templates::TEMPLATES.iter() {
                    let on = app.ws.motion.template == *code;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
                    let painter = ui.painter().with_clip_rect(rect);
                    let fill = if on { tk.accent.gamma_multiply(0.35) } else { tk.input };
                    painter.rect_filled(rect, CornerRadius::same(6), fill);
                    if on {
                        painter.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.5, tk.accent), egui::StrokeKind::Inside);
                    }
                    painter.text(rect.left_center() + vec2(11.0, 0.0), egui::Align2::LEFT_CENTER, template_icon(code), crate::theme::regular(20.0), tk.text);
                    painter.text(rect.left_top() + vec2(40.0, 6.0), egui::Align2::LEFT_TOP, tl!(name), crate::theme::semibold(12.5), tk.text);
                    let galley = painter.layout(tl!(what).to_string(), crate::theme::regular(10.0), tk.text_dim, w - 48.0);
                    painter.galley(rect.left_top() + vec2(40.0, 22.0), galley, tk.text_dim);
                    if resp.on_hover_text(tl!(what)).clicked() {
                        app.ws.motion.template = code.to_string();
                    }
                }
            }
            ui.add_space(4.0);
            let code = app.ws.motion.template.clone();
            let takes = template_takes(&code);
            let layers: Vec<String> = app
                .session
                .map()
                .layers
                .iter()
                .filter(|l| !l.is_raster())
                .filter(|l| {
                    let line = l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polyline;
                    match takes {
                        1 => !line,
                        2 => line,
                        _ => true,
                    }
                })
                .map(|l| l.name.clone())
                .collect();
            if takes == 3 {
                let mut opts = vec![tl!("The view now").to_string()];
                opts.extend(layers.iter().cloned());
                let mut chosen = if app.ws.motion.t_layer.is_empty() || !layers.contains(&app.ws.motion.t_layer) { opts[0].clone() } else { app.ws.motion.t_layer.clone() };
                crate::rslab::pick(ui, "motion_t_layer", "Where", &mut chosen, &opts);
                app.ws.motion.t_layer = if chosen == opts[0] { String::new() } else { chosen };
            } else if layers.is_empty() {
                let need = if takes == 2 { tl!("Add a line layer (a route, a road, a river) first") } else { tl!("Add a layer of places (points or areas) first") };
                ui.colored_label(tk.amber, need);
            } else {
                if !layers.contains(&app.ws.motion.t_layer) {
                    app.ws.motion.t_layer = layers[0].clone();
                }
                crate::rslab::pick(ui, "motion_t_layer", if takes == 2 { "Line layer" } else { "Places from" }, &mut app.ws.motion.t_layer, &layers);
            }
            let layer = app.ws.motion.t_layer.clone();
            if takes == 1 && !layer.is_empty() {
                let fields = crate::rslab::fields(app, &layer);
                let mut labels = vec![String::new()];
                labels.extend(fields.iter().cloned());
                crate::rslab::pick(ui, "motion_t_label", "Names from", &mut app.ws.motion.t_label, &labels);
                if code == "ranking" || code == "journey" {
                    let nums: Vec<String> = std::iter::once(String::new())
                        .chain(app.session.map().layer_by_name(&layer).map(|l| l.dataset.fields.iter().filter(|f| f.ty.is_numeric()).map(|f| f.name.clone()).collect::<Vec<_>>()).unwrap_or_default())
                        .collect();
                    let label = if code == "ranking" { "Ranked by" } else { "Stops in order of" };
                    crate::rslab::pick(ui, "motion_t_value", label, &mut app.ws.motion.t_value, &nums);
                }
            }
            ui.label(egui::RichText::new(tl!("Look")).strong());
            ui.horizontal_wrapped(|ui| {
                for lk in rustgis_engine::map::motion::LOOKS {
                    let on = app.ws.motion.look == lk.code;
                    let (rect, resp) = ui.allocate_exact_size(vec2(112.0, 26.0), Sense::click());
                    ui.painter().rect_filled(rect, CornerRadius::same(13), if on { tk.accent.gamma_multiply(0.3) } else { tk.input });
                    if on {
                        ui.painter().rect_stroke(rect, CornerRadius::same(13), Stroke::new(1.5, tk.accent), egui::StrokeKind::Inside);
                    }
                    let c1 = Color32::from_rgb(lk.pin[0], lk.pin[1], lk.pin[2]);
                    let c2 = Color32::from_rgb(lk.route[0], lk.route[1], lk.route[2]);
                    ui.painter().circle_filled(rect.left_center() + vec2(11.0, 0.0), 5.0, c1);
                    ui.painter().circle_filled(rect.left_center() + vec2(20.0, 0.0), 5.0, c2);
                    ui.painter().text(rect.left_center() + vec2(29.0, 0.0), egui::Align2::LEFT_CENTER, tl!(lk.name), crate::theme::regular(11.0), tk.text);
                    if resp.clicked() {
                        app.ws.motion.look = lk.code.to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Pace"));
                for (code, label) in [("slow", "Slow"), ("normal", "Normal"), ("fast", "Fast")] {
                    let on = app.ws.motion.pace == code || (app.ws.motion.pace.is_empty() && code == "normal");
                    if ui.selectable_label(on, tl!(label)).clicked() {
                        app.ws.motion.pace = code.into();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Frame"));
                for (code, label) in [("landscape", "▭ 16:9"), ("vertical", "▯ 9:16"), ("square", "□ 1:1")] {
                    let m = motion_of(app);
                    let now = match (m.width, m.height) {
                        (w, h) if w > h => "landscape",
                        (w, h) if w < h => "vertical",
                        _ => "square",
                    };
                    if ui.selectable_label(app.ws.motion.frame == code || (app.ws.motion.frame.is_empty() && now == code), label).clicked() {
                        app.ws.motion.frame = code.into();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Title"));
                ui.add(egui::TextEdit::singleline(&mut app.ws.motion.t_title).hint_text(tl!("the layer's or map's name")).desired_width(180.0));
            });
            if code == "flyover3d" {
                ui.label(egui::RichText::new(tl!("Turns the 3D terrain on (world elevation tiles, ×2) if the map has none.")).small().color(tk.text_dim));
            }
            ui.label(egui::RichText::new(tl!("Replaces the camera, titles, pins and routes; your pictures, videos and sounds stay. Everything it makes can be edited on the timeline.")).small().color(tk.text_dim));
            let ready = takes == 3 || !app.ws.motion.t_layer.is_empty();
            if ui.add_enabled(ready, egui::Button::new(egui::RichText::new(format!("✨ {}", tl!("Make the video"))).strong()).min_size(vec2(160.0, 30.0))).clicked() {
                make_template(app);
            }
        });
}

fn make_template(app: &mut RustGisApp) {
    let st = &app.ws.motion;
    let mut p = json!({"template": st.template, "look": st.look});
    for (key, v) in [
        ("layer", &st.t_layer),
        ("labelField", &st.t_label),
        ("valueField", &st.t_value),
        ("title", &st.t_title),
        ("pace", &st.pace),
        ("frame", &st.frame),
    ] {
        if !v.trim().is_empty() {
            p[key] = json!(v);
        }
    }
    if st.template == "flyover3d" && app.session.map().view.terrain.is_none() {
        let tiles = crate::mapview::TERRAIN_TILES;
        if let Err(e) = app.run("map.terrain", json!({"tiles": tiles, "exaggeration": 2})) {
            app.ws.motion.said = Some((false, e));
            return;
        }
    }
    match app.run("motion.template", p) {
        Ok(r) => {
            let st = &mut app.ws.motion;
            st.t = 0.0;
            st.applied = None;
            st.routes.clear();
            st.pick = Pick::None;
            st.playing = true;
            st.said = Some((
                true,
                crate::i18n::fmt(
                    "Made: {s} seconds, {k} camera keyframes, {p} pins, {r} routes. It plays now; edit anything on the timeline.",
                    &[
                        ("s", &format!("{:.1}", r["duration"].as_f64().unwrap_or(0.0))),
                        ("k", &r["cameraKeys"].to_string()),
                        ("p", &r["pins"].to_string()),
                        ("r", &r["routes"].to_string()),
                    ],
                ),
            ));
        }
        Err(e) => app.ws.motion.said = Some((false, e)),
    }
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
        Pick::Pin(i) => pin_props(app, ui, i),
        Pick::Mover(i) => mover_props(app, ui, i),
        Pick::Image(i) => image_props(app, ui, i),
        Pick::Media(i) => media_props(app, ui, i),
        Pick::None => {
            ui.label(egui::RichText::new(tl!("Click a keyframe ◆ or a title on the timeline to edit it here. Double-click the Camera row to add a keyframe; right-click a layer's name to fade it or draw it.")).small().color(tk.text_dim));
        }
    }
}

/// Edits an element (no error shown for a value being dragged).
fn set(app: &mut RustGisApp, id: &str, p: Value) {
    let _ = app.run(id, p);
    app.ws.motion.applied = None;
}

/// From and To, in seconds.
fn times(app: &mut RustGisApp, ui: &mut Ui, id: &'static str, args: Value, start: f64, end: f64) {
    let d = motion_of(app).duration;
    ui.horizontal(|ui| {
        let (mut a, mut b) = (start, end);
        ui.label(tl!("From (s)"));
        if ui.add(egui::DragValue::new(&mut a).speed(0.05).range(0.0..=d)).changed() {
            let mut p = args.clone();
            p["start"] = json!(a);
            p["end"] = json!(end);
            set(app, id, p);
        }
        ui.label(tl!("To (s)"));
        if ui.add(egui::DragValue::new(&mut b).speed(0.05).range(0.0..=d)).changed() {
            let mut p = args.clone();
            p["end"] = json!(b);
            set(app, id, p);
        }
    });
}

fn color_row(app: &mut RustGisApp, ui: &mut Ui, id: &'static str, args: Value, c: [u8; 3]) {
    ui.horizontal(|ui| {
        ui.label(tl!("Colour"));
        let mut rgb = c;
        if crate::widgets::rgb_button(ui, &mut rgb).changed() {
            let mut p = args;
            p["color"] = json!(rgb);
            set(app, id, p);
        }
    });
}

fn delete_button(app: &mut RustGisApp, ui: &mut Ui) {
    if ui.button(format!("🗑 {}", tl!("Delete"))).clicked() {
        delete_picked(app);
    }
}

fn pin_props(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let Some(pin) = motion_of(app).pins.get(i).cloned() else {
        app.ws.motion.pick = Pick::None;
        return;
    };
    let args = json!({"kind": "pin", "index": i});
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Place on the map")).strong().color(PIN))
        .id_salt("motion_pick_pin")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (st, label) in [
                    (motion::PinStyle::Drop, "📍 Pin"),
                    (motion::PinStyle::Pulse, "🔴 Pulse"),
                    (motion::PinStyle::Callout, "↗ Callout"),
                    (motion::PinStyle::Label, "T Text"),
                ] {
                    if ui.selectable_label(pin.style == st, tl!(label)).clicked() {
                        let mut p = args.clone();
                        p["style"] = json!(st.code());
                        set(app, "motion.element", p);
                    }
                }
            });
            let (mut text, mut sub) = (pin.text.clone(), pin.sub.clone());
            ui.label(tl!("Text"));
            if ui.text_edit_singleline(&mut text).changed() {
                let mut p = args.clone();
                p["text"] = json!(text);
                set(app, "motion.element", p);
            }
            ui.label(tl!("Second line"));
            if ui.text_edit_singleline(&mut sub).changed() {
                let mut p = args.clone();
                p["sub"] = json!(sub);
                set(app, "motion.element", p);
            }
            times(app, ui, "motion.element", args.clone(), pin.start, pin.end);
            ui.horizontal(|ui| {
                let (mut lon, mut lat) = (pin.lon, pin.lat);
                ui.label(tl!("Longitude"));
                let a = ui.add(egui::DragValue::new(&mut lon).speed(0.001).fixed_decimals(4)).changed();
                ui.label(tl!("Latitude"));
                let b = ui.add(egui::DragValue::new(&mut lat).speed(0.001).fixed_decimals(4)).changed();
                if a || b {
                    let mut p = args.clone();
                    p["lon"] = json!(lon);
                    p["lat"] = json!(lat);
                    set(app, "motion.element", p);
                }
            });
            color_row(app, ui, "motion.element", args.clone(), pin.color);
            ui.horizontal(|ui| {
                if ui
                    .button(tl!("Move to the middle of the frame"))
                    .on_hover_text(tl!("Pan the map so the place is under the + in the frame's middle, then press this"))
                    .clicked()
                {
                    let mut p = args.clone();
                    p["fromView"] = json!(true);
                    set(app, "motion.element", p);
                }
                delete_button(app, ui);
            });
        });
}

fn mover_props(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let Some(mv) = motion_of(app).movers.get(i).cloned() else {
        app.ws.motion.pick = Pick::None;
        return;
    };
    let args = json!({"kind": "mover", "index": i});
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Animated route")).strong().color(MOVER))
        .id_salt("motion_pick_mover")
        .default_open(true)
        .show(ui, |ui| {
            let lines: Vec<String> = app
                .session
                .map()
                .layers
                .iter()
                .filter(|l| !l.is_raster() && l.dataset.geometry_type == rustgis_engine::data::GeometryType::Polyline)
                .map(|l| l.name.clone())
                .collect();
            let mut layer = mv.layer.clone();
            crate::rslab::pick(ui, "motion_mover_layer", "Route", &mut layer, &lines);
            if layer != mv.layer {
                let mut p = args.clone();
                p["layer"] = json!(layer);
                run(app, "motion.element", p);
            }
            ui.horizontal_wrapped(|ui| {
                for (ic, label) in [
                    (motion::Icon::Plane, "✈ Plane"),
                    (motion::Icon::Car, "🚗 Car"),
                    (motion::Icon::Boat, "⛵ Boat"),
                    (motion::Icon::Walker, "🚶 Walker"),
                    (motion::Icon::Dot, "⚪ Dot"),
                ] {
                    if ui.selectable_label(mv.icon == ic, tl!(label)).clicked() {
                        let mut p = args.clone();
                        p["icon"] = json!(ic.code());
                        set(app, "motion.element", p);
                    }
                }
            });
            ui.horizontal(|ui| {
                let (mut trail, mut rev) = (mv.trail, mv.reverse);
                if ui.checkbox(&mut trail, tl!("Trail behind it")).changed() {
                    let mut p = args.clone();
                    p["trail"] = json!(trail);
                    set(app, "motion.element", p);
                }
                if ui.checkbox(&mut rev, tl!("The other way")).changed() {
                    let mut p = args.clone();
                    p["reverse"] = json!(rev);
                    set(app, "motion.element", p);
                }
            });
            times(app, ui, "motion.element", args.clone(), mv.start, mv.end);
            color_row(app, ui, "motion.element", args.clone(), mv.color);
            ui.horizontal(|ui| {
                if ui
                    .button(tl!("🎥 Camera follows it"))
                    .on_hover_text(tl!("Camera keyframes along the route over the same time, facing the way on"))
                    .clicked()
                {
                    run(
                        app,
                        "motion.generate",
                        json!({"kind": "follow", "layer": mv.layer, "at": mv.start, "seconds": (mv.end - mv.start).max(0.5)}),
                    );
                    // The route draws as the traveller's trail, not twice.
                    if mv.trail {
                        run(app, "motion.layer", json!({"layer": mv.layer, "reveal": null}));
                    }
                }
                delete_button(app, ui);
            });
        });
}

fn image_props(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let Some(pic) = motion_of(app).images.get(i).cloned() else {
        app.ws.motion.pick = Pick::None;
        return;
    };
    let args = json!({"kind": "image", "index": i});
    egui::CollapsingHeader::new(egui::RichText::new(crate::i18n::fmt("Picture: {name}", &[("name", &pic.name)])).strong().color(IMAGE))
        .id_salt("motion_pick_image")
        .default_open(true)
        .show(ui, |ui| {
            times(app, ui, "motion.element", args.clone(), pic.start, pic.end);
            egui::Grid::new("motion_image_grid").num_columns(2).show(ui, |ui| {
                let mut v = [pic.width * 100.0, pic.x * 100.0, pic.y * 100.0, pic.opacity * 100.0, pic.zoom * 100.0];
                let rows: [(&str, &str, f64, f64); 5] = [
                    ("Width (% of frame)", "width", 2.0, 200.0),
                    ("Across (%)", "x", -50.0, 150.0),
                    ("Down (%)", "y", -50.0, 150.0),
                    ("Opacity (%)", "opacity", 0.0, 100.0),
                    ("Slow zoom (%)", "zoom", 0.0, 100.0),
                ];
                for (k, (label, key, lo, hi)) in rows.iter().enumerate() {
                    if pic.at.is_some() && (*key == "x" || *key == "y") {
                        continue;
                    }
                    ui.label(tl!(label));
                    if ui.add(egui::DragValue::new(&mut v[k]).speed(0.5).range(*lo..=*hi)).changed() {
                        let mut p = args.clone();
                        p[*key] = json!(v[k] / 100.0);
                        set(app, "motion.element", p);
                    }
                    ui.end_row();
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(pic.at.is_none(), tl!("On the screen")).clicked() {
                    let mut p = args.clone();
                    p["at"] = Value::Null;
                    set(app, "motion.element", p);
                }
                if ui
                    .selectable_label(pic.at.is_some(), tl!("📍 Pinned to a place"))
                    .on_hover_text(tl!("A photo on a stem at the place under the + in the frame's middle"))
                    .clicked()
                {
                    let mut p = args.clone();
                    p["at"] = json!("view");
                    set(app, "motion.element", p);
                }
                delete_button(app, ui);
            });
        });
}

fn media_props(app: &mut RustGisApp, ui: &mut Ui, i: usize) {
    let Some(c) = motion_of(app).media.get(i).cloned() else {
        app.ws.motion.pick = Pick::None;
        return;
    };
    let args = json!({"index": i});
    let sound = c.kind == motion::MediaKind::Sound;
    let title = if sound { tl!("Sound") } else { tl!("Video clip") };
    egui::CollapsingHeader::new(egui::RichText::new(format!("{title}: {}", file_name(&c.path))).strong().color(MEDIA))
        .id_salt("motion_pick_media")
        .default_open(true)
        .show(ui, |ui| {
            ui.label(egui::RichText::new(&c.path).small().weak());
            times(app, ui, "motion.media", args.clone(), c.start, c.end);
            egui::Grid::new("motion_media_grid").num_columns(2).show(ui, |ui| {
                let rows: Vec<(&str, &str, f64, f64, f64)> = if sound {
                    vec![("Volume (%)", "volume", c.volume * 100.0, 0.0, 400.0)]
                } else {
                    vec![
                        ("Width (% of frame)", "width", c.width * 100.0, 2.0, 200.0),
                        ("Across (%)", "x", c.x * 100.0, -50.0, 150.0),
                        ("Down (%)", "y", c.y * 100.0, -50.0, 150.0),
                    ]
                };
                for (label, key, v, lo, hi) in rows {
                    let mut v = v;
                    ui.label(tl!(label));
                    if ui.add(egui::DragValue::new(&mut v).speed(0.5).range(lo..=hi)).changed() {
                        let mut p = args.clone();
                        p[key] = json!(v / 100.0);
                        set(app, "motion.media", p);
                    }
                    ui.end_row();
                }
            });
            ui.label(
                egui::RichText::new(tl!(
                    "Put in the MP4 by ffmpeg when it is rendered on the desktop; the preview shows where a video plays."
                ))
                .small()
                .weak(),
            );
            delete_button(app, ui);
        });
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
                        .button(tl!("🏁 Follow the line"))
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
    app.ws.motion.render = Some(Render { motion, guide, gif, next: 0, tries: 0, encoder, sink, pngs: Vec::new(), bytes: 0, routes: None });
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
        if r.routes.is_none() {
            r.routes = Some(rustgis_engine::cmd::motion::routes(&map, &r.motion));
        }
        let routes = r.routes.clone().unwrap_or_default();
        let drawn = rustgis_engine::cmd::motion::frame_png(&mut map, &r.motion, t, r.guide, &routes);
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
    if app.ws.motion.pick != Pick::None
        && ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
        })
    {
        delete_picked(app);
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
