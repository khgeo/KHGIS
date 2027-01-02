//! The colour picker behind every colour button: a dial. Hue is a ring of lit segments round a
//! disc of its tints and shades; beside it the channels are rails with their numbers, and under it
//! are the colours that go with this one, those the map already has and those picked lately. A
//! colour can also be taken from anything on the screen.

use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};

use egui::ecolor::Hsva;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Id, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use rustgis_engine::map::Rgba;

use crate::RustGisApp;
use crate::icons;
use crate::theme::{Tokens, regular};

/// The dial's radius, and the parts of it: the ring of hues, the arc of the opacity, the disc.
const DIAL: f32 = 84.0;
const HUES: [f32; 2] = [62.0, 77.0];
const ARC: f32 = 57.5;
const DISC: f32 = 53.0;
/// How many segments the ring has.
const SEGMENTS: usize = 72;
/// The column beside the dial.
const SIDE: f32 = 124.0;
const SWATCH: Vec2 = vec2(20.0, 17.0);
/// How many colours a row under the dial has.
const ROW: usize = 12;

/// A colour as the dial holds it: hue, saturation and brightness as CSS and drawing programs count
/// them (0 to 1), and the opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsb {
    h: f32,
    s: f32,
    b: f32,
    a: f32,
}

impl Hsb {
    /// Grey has no hue and black no saturation of its own: those of `like` stay.
    fn of([r, g, b, a]: [u8; 4], like: Option<Hsb>) -> Hsb {
        let c = [r, g, b].map(|v| f32::from(v) / 255.0);
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let d = hi - lo;
        let a = f32::from(a) / 255.0;
        let (h, s) = like.map_or((0.0, 0.0), |l| (l.h, l.s));
        if d <= 0.0 {
            return Hsb { h, s: if hi <= 0.0 { s } else { 0.0 }, b: hi, a };
        }
        let h = if hi == c[0] {
            (c[1] - c[2]) / d
        } else if hi == c[1] {
            (c[2] - c[0]) / d + 2.0
        } else {
            (c[0] - c[1]) / d + 4.0
        };
        Hsb { h: (h / 6.0).rem_euclid(1.0), s: d / hi, b: hi, a }
    }

    fn rgba(self) -> [u8; 4] {
        let f = |n: f32| {
            let k = (n + self.h * 6.0).rem_euclid(6.0);
            let v = self.b - self.b * self.s * k.min(4.0 - k).clamp(0.0, 1.0);
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        };
        [f(5.0), f(3.0), f(1.0), (self.a * 255.0).round().clamp(0.0, 255.0) as u8]
    }

    fn opaque(self) -> Color32 {
        let [r, g, b, _] = self.rgba();
        Color32::from_rgb(r, g, b)
    }

    fn turned(self, by: f32) -> Hsb {
        Hsb { h: (self.h + by).rem_euclid(1.0), ..self }
    }
}

/// Where in the disc (within 1 of its middle) a saturation and a brightness are, both 0 to 1:
/// white at the upper left, the full colour at the upper right, black along the foot.
fn on_disc(s: f32, b: f32) -> Vec2 {
    let (x, y) = (2.0 * s - 1.0, 2.0 * b - 1.0);
    vec2(x * (1.0 - y * y / 2.0).sqrt(), -y * (1.0 - x * x / 2.0).sqrt())
}

/// The saturation and brightness at a place in the disc; past its edge, the nearest on it.
fn from_disc(p: Vec2) -> (f32, f32) {
    let p = if p.length() > 1.0 { p.normalized() } else { p };
    let (u, v) = (p.x, -p.y);
    let k = 2.0 * std::f32::consts::SQRT_2;
    let side = |u: f32, v: f32| {
        let m = 2.0 + u * u - v * v;
        ((m + k * u).max(0.0).sqrt() - (m - k * u).max(0.0).sqrt()) / 2.0
    };
    ((side(u, v).clamp(-1.0, 1.0) + 1.0) / 2.0, (side(v, u).clamp(-1.0, 1.0) + 1.0) / 2.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Hue,
    Disc,
}

/// A picker that is open.
#[derive(Clone, Copy, Debug)]
struct Open {
    /// The frame it was last drawn in.
    frame: u64,
    /// The colour it opened with.
    was: [u8; 4],
    now: Hsb,
    held: Option<Part>,
    /// Changed since the colour was last kept among the recent ones.
    stirred: bool,
}

fn recent_id() -> Id {
    Id::unique("colour_dial_recent")
}

fn map_id() -> Id {
    Id::unique("colour_dial_map")
}

fn rail_id() -> Id {
    Id::unique("colour_dial_rails")
}

/// The map's own colours, gathered when a picker opens. `None`: asked for.
type OfMap = Option<Arc<Vec<[u8; 4]>>>;

/// Gives an opened picker the colours the map's layers have. Called once a frame.
pub(crate) fn offer(app: &RustGisApp, ctx: &egui::Context) {
    if !matches!(ctx.data(|d| d.get_temp::<OfMap>(map_id())), Some(None)) {
        return;
    }
    let mut all: Vec<[u8; 4]> = Vec::new();
    for l in app.session.map().layers.iter().filter(|l| l.visible) {
        for e in l.renderer.legend().iter().take(6) {
            for c in [e.symbol.fill, e.symbol.stroke] {
                if c.a() > 0 && !all.contains(&c.0) {
                    all.push(c.0);
                }
            }
        }
        if all.len() >= ROW {
            break;
        }
    }
    all.truncate(ROW);
    ctx.data_mut(|d| d.insert_temp::<OfMap>(map_id(), Some(Arc::new(all))));
}

fn keep(ctx: &egui::Context, c: [u8; 4]) {
    ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Vec<[u8; 4]>>(recent_id());
        list.retain(|o| *o != c);
        list.insert(0, c);
        list.truncate(ROW);
    });
}

/// What a picker is asked to do besides.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wants {
    /// The colour may be see-through.
    pub(crate) alpha: bool,
    /// It can be taken from the screen: the picker is a popup of its own, which can step aside.
    pub(crate) screen: bool,
}

/// The dial for `hsva`. Says whether the colour changed.
pub(crate) fn show(ui: &mut Ui, id: Id, hsva: &mut Hsva, wants: Wants) -> bool {
    let t = Tokens::get(ui.ctx());
    let frame = ui.ctx().cumulative_frame_nr();
    let mut given = hsva.to_srgba_unmultiplied();
    if !wants.alpha {
        given[3] = 255;
    }
    let kept = ui.data(|d| d.get_temp::<Open>(id)).filter(|o| o.frame + 3 > frame);
    let mut open = kept.unwrap_or_else(|| {
        // Opened: the map's colours are asked for.
        ui.data_mut(|d| d.insert_temp::<OfMap>(map_id(), None));
        ui.ctx().request_repaint();
        Open { frame, was: given, now: Hsb::of(given, None), held: None, stirred: false }
    });
    open.frame = frame;
    // (Changed from outside too, by Undo.)
    if open.now.rgba() != given {
        open.now = Hsb::of(given, Some(open.now));
    }
    let before = open.now;
    let mut set: Option<[u8; 4]> = None;
    let frame = ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ui.horizontal_top(|ui| {
            dial(ui, &t, &mut open, wants.alpha);
            ui.allocate_ui_with_layout(vec2(SIDE, DIAL * 2.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(SIDE);
                set = set.or(plates(ui, &t, &open, wants.alpha));
                set = set.or(code(ui, &t, id, &open, wants));
                rails(ui, &t, &mut open.now, wants.alpha);
            });
        });
        ui.spacing_mut().item_spacing = vec2(1.0, 3.0);
        let list = matching(open.now);
        set = set.or(swatches(ui, &t, tl!("Match"), &list, open.now));
        if let Some(Some(list)) = ui.data(|d| d.get_temp::<OfMap>(map_id())).filter(|l| l.as_ref().is_some_and(|l| !l.is_empty())) {
            set = set.or(swatches(ui, &t, tl!("Map"), &list, open.now));
        }
        let recent = ui.data(|d| d.get_temp::<Vec<[u8; 4]>>(recent_id())).unwrap_or_default();
        if !recent.is_empty() {
            set = set.or(swatches(ui, &t, tl!("Recent"), &recent, open.now));
        }
    });
    brackets(ui.painter(), frame.response.rect.expand(3.0), t.accent);
    if let Some(mut c) = set {
        if !wants.alpha {
            c[3] = 255;
        }
        open.now = Hsb::of(c, Some(open.now));
    }
    let changed = open.now != before && open.now.rgba() != given;
    if changed {
        let c = open.now.rgba();
        *hsva = Hsva::from_srgb([c[0], c[1], c[2]]);
        hsva.a = f32::from(c[3]) / 255.0;
        open.stirred = true;
        ui.ctx().request_repaint();
    }
    if open.stirred && !ui.input(|i| i.pointer.any_down()) {
        keep(ui.ctx(), open.now.rgba());
        open.stirred = false;
    }
    ui.data_mut(|d| d.insert_temp(id, open));
    changed
}

/// [`show`] drawn in a menu or a pane, for an opaque colour.
pub(crate) fn inline(ui: &mut Ui, color: &mut Color32) -> bool {
    let id = ui.scope_id().with("colour_dial");
    let mut hsva = Hsva::from(*color);
    let changed = show(ui, id, &mut hsva, Wants::default());
    if changed {
        let [r, g, b, _] = hsva.to_srgba_unmultiplied();
        *color = Color32::from_rgb(r, g, b);
    }
    changed
}

/// Corners of light about a picker.
fn brackets(p: &egui::Painter, r: Rect, ink: Color32) {
    let (k, s) = (11.0, Stroke::new(1.3, ink.gamma_multiply(0.8)));
    for (c, x, y) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.right_bottom(), -1.0, -1.0), (r.left_bottom(), 1.0, -1.0)] {
        p.add(Shape::line(vec![c + vec2(0.0, y * k), c, c + vec2(x * k, 0.0)], s));
    }
}

/// A plate with two corners cut, as the Command Room's keys have.
fn cut(r: Rect, k: f32) -> Vec<Pos2> {
    vec![
        pos2(r.min.x + k, r.min.y),
        r.right_top(),
        pos2(r.max.x, r.max.y - k),
        pos2(r.max.x - k, r.max.y),
        r.left_bottom(),
        pos2(r.min.x, r.min.y + k),
    ]
}

/// A part of a ring, from `a` to `b` (turns, clockwise from the top).
fn arc(c: Pos2, r: f32, a: f32, b: f32) -> Vec<Pos2> {
    let n = ((b - a).abs() * 72.0).ceil().clamp(1.0, 144.0) as usize;
    (0..=n).map(|i| c + Vec2::angled((a + (b - a) * i as f32 / n as f32 - 0.25) * TAU) * r).collect()
}

/// A lit piece of a ring between two radii.
fn piece(c: Pos2, [inner, outer]: [f32; 2], a: f32, b: f32, fill: Color32, line: Stroke) -> Shape {
    let at = |r: f32, turn: f32| c + Vec2::angled((turn - 0.25) * TAU) * r;
    Shape::convex_polygon(vec![at(inner, a), at(outer, a), at(outer, (a + b) / 2.0), at(outer, b), at(inner, b)], fill, line)
}

fn dial(ui: &mut Ui, t: &Tokens, open: &mut Open, alpha: bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(DIAL * 2.0), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, tl!("Hue, saturation and brightness")));
    let c = rect.center();
    // A drag begun on the ring stays on it, and one in the disc in the disc.
    match resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.clicked()) {
        Some(p) => {
            let d = p - c;
            let part = *open.held.get_or_insert(if d.length() > ARC { Part::Hue } else { Part::Disc });
            match part {
                Part::Hue if d.length() > 1.0 => open.now.h = (d.angle() / TAU + 0.25).rem_euclid(1.0),
                Part::Hue => {}
                Part::Disc => (open.now.s, open.now.b) = from_disc(d / DISC),
            }
        }
        None => open.held = None,
    }
    if resp.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let (p, now) = (ui.painter(), open.now);
    let at = |r: f32, turn: f32| c + Vec2::angled((turn - 0.25) * TAU) * r;
    // Degrees round the rim, and arcs of light that turn with the hue.
    for i in 0..72 {
        let (long, much) = if i % 6 == 0 { (4.5, 0.75) } else { (2.0, 0.35) };
        let a = i as f32 / 72.0;
        p.line_segment([at(DIAL, a), at(DIAL - long, a)], Stroke::new(1.0, t.text_dim.gamma_multiply(much)));
    }
    let lit = (now.h * SEGMENTS as f32).round() as usize % SEGMENTS;
    for i in 0..SEGMENTS {
        let half = 0.40 / SEGMENTS as f32;
        let mid = i as f32 / SEGMENTS as f32;
        let ink = Hsb { h: mid, s: 1.0, b: 1.0, a: 1.0 }.opaque();
        let off = (i + SEGMENTS - lit) % SEGMENTS;
        let out = match off.min(SEGMENTS - off) {
            0 => 4.0,
            1 => 2.0,
            _ => 0.0,
        };
        p.add(piece(c, [HUES[0] - out * 0.5, HUES[1]], mid - half, mid + half, ink, Stroke::NONE));
    }
    // The pointer to the hue.
    let tip = at(HUES[1] + 1.0, now.h);
    let side = Vec2::angled(now.h * TAU) * 4.6;
    let foot = at(DIAL + 2.5, now.h);
    // The opacity, as far round as it is opaque.
    p.add(Shape::line(arc(c, ARC, 0.0, 1.0), Stroke::new(1.0, t.border_strong)));
    if alpha && now.a > 0.0 {
        p.add(Shape::line(arc(c, ARC, 0.0, now.a), Stroke::new(2.4, t.amber)));
    }
    p.add(Shape::mesh(shades(c, now.h)));
    p.circle_stroke(c, DISC, Stroke::new(1.6, t.menu));
    p.circle_stroke(c, DISC + 0.6, Stroke::new(1.0, t.accent.gamma_multiply(0.7)));
    p.add(Shape::convex_polygon(vec![tip, foot + side, foot - side], t.text, Stroke::new(1.0, t.menu)));
    // Where the colour is in the disc: a sight.
    let m = c + on_disc(now.s, now.b) * (DISC - 1.0);
    for (w, ink) in [(3.4, Color32::from_black_alpha(190)), (1.5, Color32::WHITE)] {
        p.circle_stroke(m, 6.0, Stroke::new(w, ink));
        for k in 0..4 {
            let d = Vec2::angled(k as f32 * TAU / 4.0);
            p.line_segment([m + d * 7.0, m + d * 10.5], Stroke::new(w, ink));
        }
    }
    p.circle_filled(m, 4.6, now.opaque());
}

/// The disc of a hue's tints and shades.
fn shades(c: Pos2, h: f32) -> Mesh {
    const RINGS: u32 = 22;
    const ROUND: u32 = 72;
    let mut m = Mesh::default();
    let ink = |d: Vec2| {
        let (s, b) = from_disc(d);
        Hsb { h, s, b, a: 1.0 }.opaque()
    };
    m.vertices.push(Vertex { pos: c, uv: WHITE_UV, color: ink(Vec2::ZERO) });
    for i in 1..=RINGS {
        for k in 0..ROUND {
            let d = Vec2::angled(k as f32 / ROUND as f32 * TAU) * (i as f32 / RINGS as f32);
            m.vertices.push(Vertex { pos: c + d * DISC, uv: WHITE_UV, color: ink(d) });
            let (here, next) = (1 + (i - 1) * ROUND + k, 1 + (i - 1) * ROUND + (k + 1) % ROUND);
            if i == 1 {
                m.add_triangle(0, here, next);
            } else {
                m.add_triangle(here, next, here - ROUND);
                m.add_triangle(next, here - ROUND, next - ROUND);
            }
        }
    }
    m
}

/// A plate of a colour, a see-through one over squares.
fn plate(p: &egui::Painter, r: Rect, k: f32, [red, g, b, a]: [u8; 4], line: Stroke) {
    if a < 255 {
        p.add(Shape::convex_polygon(cut(r, k), Color32::WHITE, Stroke::NONE));
        let q = r.height() / 2.0;
        let mut x = r.min.x + k;
        let mut low = false;
        while x + q <= r.max.x - k + 0.5 {
            let y = if low { r.min.y + q } else { r.min.y };
            p.rect_filled(Rect::from_min_size(pos2(x, y), Vec2::splat(q)), 0.0, Color32::from_gray(185));
            (x, low) = (x + q, !low);
        }
    }
    p.add(Shape::convex_polygon(cut(r, k), Color32::from_rgba_unmultiplied(red, g, b, a), line));
}

/// The colour it opened with, which a click brings back, and the one it is now.
fn plates(ui: &mut Ui, t: &Tokens, open: &Open, alpha: bool) -> Option<[u8; 4]> {
    let (r, _) = ui.allocate_exact_size(vec2(SIDE, 24.0), Sense::hover());
    let half = r.width() / 2.0 - 1.5;
    let was = Rect::from_min_size(r.min, vec2(half, r.height()));
    let now = Rect::from_min_max(pos2(r.max.x - half, r.min.y), r.max);
    let back = ui.interact(was, ui.scope_id().with("was"), Sense::click());
    back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Back to this colour")));
    let rim = |hot: bool| Stroke::new(1.0, if hot { t.accent } else { t.border_strong });
    let mut c = open.now.rgba();
    if !alpha {
        c[3] = 255;
    }
    plate(ui.painter(), was, 5.0, open.was, rim(back.hovered()));
    plate(ui.painter(), now, 5.0, c, rim(false));
    back.on_hover_text(tl!("Back to this colour")).clicked().then_some(open.was)
}

/// A small key with a picture.
fn tap(ui: &mut Ui, t: &Tokens, icon: &str, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let ink = if resp.hovered() { t.accent } else { t.text };
    ui.painter().add(Shape::closed_line(cut(r.shrink(0.5), 4.0), Stroke::new(1.0, if resp.hovered() { t.accent } else { t.border })));
    icons::paint(ui.painter(), r.shrink(3.5), icon, ink, t.accent);
    resp.on_hover_text(tip).clicked()
}

/// The colour's code to read, copy or type, and what else can be done with it.
fn code(ui: &mut Ui, t: &Tokens, id: Id, open: &Open, wants: Wants) -> Option<[u8; 4]> {
    let mut set = None;
    let written = Rgba(open.now.rgba());
    let text_id = id.with("code");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let label = ui.label(egui::RichText::new(tl!("Code")).font(regular(11.0)).color(t.text_dim));
        let editing = ui.memory(|m| m.has_focus(text_id));
        let kept = if editing { ui.data(|d| d.get_temp::<String>(text_id)) } else { None };
        let mut text = kept.unwrap_or_else(|| written.hex());
        let edit = egui::TextEdit::singleline(&mut text)
            .id(text_id)
            .desired_width(ui.available_width() - 8.0)
            .font(egui::FontId::monospace(11.5))
            .vertical_align(egui::Align::Center)
            .min_size(vec2(0.0, 20.0));
        let edit = ui.add(edit).labelled_by(label.id);
        if edit.has_focus() || edit.lost_focus() {
            ui.data_mut(|d| d.insert_temp(text_id, text.clone()));
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            match crate::widgets::parse_css_color(&text) {
                Some(c) => set = Some(c.0),
                None => {
                    edit.on_hover_text(tl!("Not a colour: use #RRGGBB, rgb(…), hsl(…) or a CSS name"));
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut hsb = ui.data(|d| d.get_temp::<bool>(rail_id())).unwrap_or(false);
        for (name, on) in [("RGB", false), ("HSB", true)] {
            let (r, resp) = ui.allocate_exact_size(vec2(25.0, 20.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, hsb == on, name));
            let ink = if hsb == on { t.accent_text } else { t.text_dim };
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, name, regular(11.0), ink);
            if hsb == on {
                ui.painter()
                    .line_segment([r.left_bottom() + vec2(3.0, -2.0), r.right_bottom() + vec2(-3.0, -2.0)], Stroke::new(1.5, t.accent));
            }
            if resp.clicked() {
                hsb = on;
                ui.data_mut(|d| d.insert_temp(rail_id(), on));
            }
        }
        if wants.screen && tap(ui, t, "eyedropper", tl!("Take a colour from the screen")) {
            ui.data_mut(|d| d.insert_temp(screen_id(), Taking { of: id, asked: None, here: Picture::default() }));
            ui.ctx().request_repaint();
        }
        if tap(ui, t, "copy", tl!("Copy the colour's code")) {
            ui.copy_text(written.hex());
        }
        let key = egui::Button::new(egui::RichText::new("CSS").font(regular(9.5))).frame(false).min_size(vec2(22.0, 20.0));
        if ui.add(key).on_hover_text(tl!("Copy it as CSS: rgb(…) or rgba(…)")).clicked() {
            ui.copy_text(css(written));
        }
    });
    set
}

/// The colour as CSS writes it: `rgb(r, g, b)`, or `rgba(r, g, b, a)` when see-through.
fn css(Rgba([r, g, b, a]): Rgba) -> String {
    if a == 255 { format!("rgb({r}, {g}, {b})") } else { format!("rgba({r}, {g}, {b}, {:.2})", f32::from(a) / 255.0) }
}

/// A channel: a thin rail with its colours, a block on it and its number.
fn rail(ui: &mut Ui, t: &Tokens, name: &str, tip: &str, v: &mut f32, most: f64, ink: impl Fn(f32) -> Color32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (r, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, name, regular(11.0), t.text_dim);
        let (r, resp) = ui.allocate_exact_size(vec2(62.0, 20.0), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tip));
        let line = Rect::from_center_size(r.center(), vec2(r.width() - 6.0, 4.0));
        if let Some(p) = resp.interact_pointer_pos() {
            let to = ((p.x - line.min.x) / line.width()).clamp(0.0, 1.0);
            changed = to != *v;
            *v = to;
        }
        let p = ui.painter();
        let mut m = Mesh::default();
        for i in 0..=12u32 {
            let k = i as f32 / 12.0;
            let x = line.min.x + line.width() * k;
            for y in [line.min.y, line.max.y] {
                m.vertices.push(Vertex { pos: pos2(x, y), uv: WHITE_UV, color: ink(k) });
            }
            if i > 0 {
                let b = i * 2;
                m.add_triangle(b - 2, b - 1, b);
                m.add_triangle(b - 1, b, b + 1);
            }
        }
        p.rect_filled(line.expand(1.0), 0.0, t.border_strong);
        p.add(Shape::mesh(m));
        let x = line.min.x + line.width() * *v;
        let hot = resp.hovered() || resp.dragged();
        let block = Rect::from_center_size(pos2(x, r.center().y), vec2(5.0, 13.0));
        p.rect(block, 0.0, if hot { t.accent } else { t.text }, Stroke::new(1.0, t.menu), egui::StrokeKind::Outside);
        resp.on_hover_text(tip);
        let mut n = f64::from(*v) * most;
        let was = n;
        ui.spacing_mut().interact_size = vec2(36.0, 20.0);
        let number = egui::DragValue::new(&mut n).range(0.0..=most).max_decimals(0).speed(most / 255.0);
        let number = ui.scope(|ui| {
            ui.style_mut().override_font_id = Some(regular(11.0));
            ui.add(number)
        });
        number.inner.on_hover_text(tip);
        if n != was {
            *v = (n / most) as f32;
            changed = true;
        }
    });
    changed
}

fn rails(ui: &mut Ui, t: &Tokens, now: &mut Hsb, alpha: bool) {
    let c = *now;
    if ui.data(|d| d.get_temp::<bool>(rail_id())).unwrap_or(false) {
        rail(ui, t, "H", tl!("Hue"), &mut now.h, 360.0, |h| Hsb { h, s: 1.0, b: 1.0, a: 1.0 }.opaque());
        rail(ui, t, "S", tl!("Saturation"), &mut now.s, 100.0, |s| Hsb { s, ..c }.opaque());
        rail(ui, t, "B", tl!("Brightness"), &mut now.b, 100.0, |b| Hsb { b, ..c }.opaque());
    } else {
        let mut rgb = c.rgba();
        let names = [("R", tl!("Red")), ("G", tl!("Green")), ("B", tl!("Blue"))];
        for (i, (name, tip)) in names.into_iter().enumerate() {
            let mut v = rgb.get(i).map_or(0.0, |v| f32::from(*v) / 255.0);
            let like = rgb;
            let ink = |v: f32| {
                let mut k = like;
                if let Some(k) = k.get_mut(i) {
                    *k = (v * 255.0) as u8;
                }
                Color32::from_rgb(k[0], k[1], k[2])
            };
            if rail(ui, t, name, tip, &mut v, 255.0, ink)
                && let Some(to) = rgb.get_mut(i)
            {
                *to = (v * 255.0).round() as u8;
                *now = Hsb { a: now.a, ..Hsb::of(rgb, Some(*now)) };
            }
        }
    }
    if alpha {
        let back = if t.dark { 40.0 } else { 235.0 };
        let [r, g, b, _] = c.rgba().map(f32::from);
        let over = |a: f32| {
            let on = |v: f32| (back + (v - back) * a) as u8;
            Color32::from_rgb(on(r), on(g), on(b))
        };
        rail(ui, t, "A", tl!("Opacity"), &mut now.a, 100.0, over);
    }
}

/// Colours that go with one: its neighbours round the ring, the three and the two that face each
/// other across it, then darker and lighter.
fn matching(c: Hsb) -> Vec<[u8; 4]> {
    // (Near grey, colours that can be told apart.)
    let full = Hsb { s: c.s.max(0.35), b: c.b.max(0.3), ..c };
    let mut out: Vec<[u8; 4]> =
        [-30.0, 30.0, 120.0, 240.0, 150.0, 210.0, 180.0].iter().map(|d: &f32| full.turned(d / 360.0).rgba()).collect();
    for k in [0.35, 0.6, 0.8] {
        out.push(Hsb { b: c.b * k, ..c }.rgba());
    }
    for k in [0.6, 0.3] {
        out.push(Hsb { s: c.s * k, b: c.b + (1.0 - c.b) * (1.0 - k), ..c }.rgba());
    }
    out
}

fn swatches(ui: &mut Ui, t: &Tokens, name: &str, list: &[[u8; 4]], now: Hsb) -> Option<[u8; 4]> {
    let mut set = None;
    let has = now.rgba();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(40.0, SWATCH.y), Sense::hover());
        let name = ui.painter().layout(name.to_string(), regular(10.5), t.text_dim, f32::INFINITY);
        ui.painter().with_clip_rect(r).galley(pos2(r.min.x, r.center().y - name.size().y / 2.0), name, t.text_dim);
        for c in list.iter().take(ROW) {
            let (r, resp) = ui.allocate_exact_size(SWATCH, Sense::click());
            let said = Rgba(*c).hex();
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
            let rim = if resp.hovered() || *c == has { Stroke::new(1.6, t.accent) } else { Stroke::new(1.0, t.border_strong) };
            plate(ui.painter(), r.shrink(1.5), 4.0, *c, rim);
            if resp.on_hover_text(said).clicked() {
                set = Some(*c);
            }
        }
    });
    set
}

// ------------------------------------------------------------------------------ from the screen

type Picture = Arc<Mutex<Option<Arc<egui::ColorImage>>>>;

/// A colour being taken from the screen for one picker.
#[derive(Clone)]
struct Taking {
    of: Id,
    /// When the picture of the screen was asked for, and the frame this was last drawn in.
    asked: Option<(f64, u64)>,
    here: Picture,
}

fn screen_id() -> Id {
    Id::unique("colour_dial_screen")
}

/// Takes a colour from the screen for the picker of `id`, which is away meanwhile. `None`: none is
/// being taken for it; else what came of it so far: a colour, or `Some(None)` to stop.
pub(crate) fn taking(ctx: &egui::Context, id: Id) -> Option<std::ops::ControlFlow<Option<[u8; 3]>>> {
    use std::ops::ControlFlow::{Break, Continue};
    let mut it = ctx.data(|d| d.get_temp::<Taking>(screen_id())).filter(|k| k.of == id)?;
    let (time, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let end = |c| {
        ctx.data_mut(|d| d.remove::<Taking>(screen_id()));
        ctx.request_repaint();
        Some(Break(c))
    };
    let Some((since, last)) = it.asked else {
        // The picker has just gone: the next picture is without it.
        let (there, back) = (Arc::clone(&it.here), ctx.clone());
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
            if let Ok(mut to) = there.lock() {
                *to = Some(image);
            }
            back.request_repaint();
        })));
        it.asked = Some((time, frame));
        ctx.data_mut(|d| d.insert_temp(screen_id(), it));
        ctx.request_repaint();
        return Some(Continue(()));
    };
    // Its button was gone for a while, and comes back: that is over.
    if frame > last + 3 || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return end(None);
    }
    it.asked = Some((since, frame));
    let image = it.here.lock().ok().and_then(|i| i.clone());
    ctx.data_mut(|d| d.insert_temp(screen_id(), it));
    let Some(image) = image else {
        if time - since > 4.0 {
            return end(None);
        }
        ctx.request_repaint();
        return Some(Continue(()));
    };
    let whole = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Tooltip, id.with("sight"));
    let resp = egui::Area::new(id.with("over"))
        .order(egui::Order::Foreground)
        .fixed_pos(whole.min)
        .constrain(false)
        .show(ctx, |ui| ui.allocate_exact_size(whole.size(), Sense::click()).1)
        .inner;
    ctx.set_cursor_icon(egui::CursorIcon::None);
    let Some(at) = ctx.input(|i| i.pointer.latest_pos()) else { return Some(Continue(())) };
    let ppp = ctx.pixels_per_point();
    let [x, y] = [at.x, at.y].map(|v| (v * ppp) as i64);
    sight(&ctx.layer_painter(layer), &Tokens::get(ctx), &image, at, [x, y], whole);
    if resp.clicked() {
        return end(pixel(&image, x, y));
    }
    Some(Continue(()))
}

fn pixel(image: &egui::ColorImage, x: i64, y: i64) -> Option<[u8; 3]> {
    let [w, h] = image.size;
    let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
    if x >= w || y >= h {
        return None;
    }
    let [r, g, b, _] = image.pixels.get(y * w + x)?.to_array();
    Some([r, g, b])
}

/// The pixels about the pointer, large, in a ring of the colour under it.
fn sight(p: &egui::Painter, t: &Tokens, image: &egui::ColorImage, at: Pos2, [x, y]: [i64; 2], whole: Rect) {
    const HALF: i64 = 5;
    let (cell, r) = (8.0, 50.0);
    // Beside the pointer, not under it or a finger.
    let mut c = at + vec2(0.0, -r - 26.0);
    if c.y - r < whole.min.y {
        c.y = at.y + r + 34.0;
    }
    c.x = c.x.clamp(whole.min.x + r + 4.0, (whole.max.x - r - 4.0).max(whole.min.x + r + 4.0));
    p.circle_filled(c, r + 3.0, Color32::from_rgb(10, 18, 24));
    for j in -HALF..=HALF {
        for i in -HALF..=HALF {
            let q = Rect::from_center_size(c + vec2(i as f32, j as f32) * cell, Vec2::splat(cell - 0.6));
            let far =
                [q.left_top(), q.right_top(), q.left_bottom(), q.right_bottom()].iter().map(|k| (*k - c).length()).fold(0.0, f32::max);
            if far < r - 7.0
                && let Some([red, g, b]) = pixel(image, x + i, y + j)
            {
                p.rect_filled(q, 0.0, Color32::from_rgb(red, g, b));
            }
        }
    }
    let now = pixel(image, x, y);
    let ink = now.map_or(Color32::GRAY, |[red, g, b]| Color32::from_rgb(red, g, b));
    for i in 0..24 {
        let mid = i as f32 / 24.0;
        p.add(piece(c, [r - 5.0, r], mid - 0.018, mid + 0.018, ink, Stroke::NONE));
    }
    p.circle_stroke(c, r + 3.0, Stroke::new(1.4, t.accent));
    p.rect_stroke(Rect::from_center_size(c, Vec2::splat(cell)), 0.0, Stroke::new(1.6, Color32::WHITE), egui::StrokeKind::Outside);
    for (w, s) in [(3.0, Color32::from_black_alpha(170)), (1.3, Color32::WHITE)] {
        for k in 0..4 {
            let d = Vec2::angled(k as f32 * TAU / 4.0);
            p.line_segment([at + d * 3.0, at + d * 9.0], Stroke::new(w, s));
        }
    }
    if let Some([red, g, b]) = now {
        let g = p.layout_no_wrap(Rgba::rgb(red, g, b).hex(), egui::FontId::monospace(11.5), Color32::WHITE);
        let tag = Rect::from_center_size(c + vec2(0.0, r + 13.0), g.size() + vec2(12.0, 4.0));
        p.add(Shape::convex_polygon(cut(tag, 4.0), Color32::from_rgb(10, 18, 24), Stroke::new(1.0, t.accent)));
        p.galley(tag.center() - g.size() / 2.0, g, Color32::WHITE);
    }
}

/// A ring of segments, each lit or not, from the top clockwise.
pub(crate) fn segments(p: &egui::Painter, c: Pos2, ring: [f32; 2], on: &[bool], ink: Color32, off: Color32) {
    let n = on.len() as f32;
    for (i, on) in on.iter().enumerate() {
        // (A long one in parts, to be round.)
        let gap = 0.014_f32.min(0.16 / n);
        let (a, b) = (i as f32 / n + gap, (i + 1) as f32 / n - gap);
        let parts = ((b - a) * 36.0).ceil().max(1.0) as usize;
        let at = |k: usize| a + (b - a) * k as f32 / parts as f32;
        for k in 0..parts {
            p.add(piece(c, ring, at(k), at(k + 1) + if k + 1 < parts { 0.001 } else { 0.0 }, if *on { ink } else { off }, Stroke::NONE));
        }
    }
}

/// How far something has come, as a ring of segments with its percentage in the middle; without a
/// `share`, a part of the ring goes round.
pub(crate) fn gauge(ui: &mut Ui, size: f32, share: Option<f32>, ink: Color32, back: Color32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    gauge_at(ui, r.center(), size / 2.0, share, ink, back);
    resp
}

/// [`gauge`], at a place.
pub(crate) fn gauge_at(ui: &Ui, c: Pos2, r: f32, share: Option<f32>, ink: Color32, back: Color32) {
    let (p, n) = (ui.painter(), if r < 16.0 { 16 } else { 28 });
    let round = (ui.input(|i| i.time) * 0.7).rem_euclid(1.0) as f32;
    for i in 0..n {
        let mid = (i as f32 + 0.5) / n as f32;
        let much = match share {
            Some(s) if mid <= s.clamp(0.0, 1.0) => 1.0,
            Some(_) => 0.0,
            None => 1.0 - ((round - mid).rem_euclid(1.0) / 0.45).min(1.0),
        };
        let half = 0.34 / n as f32;
        let fill = back.lerp_to_gamma(ink, much);
        p.add(piece(c, [r * 0.76, r], mid - half, mid + half, fill, Stroke::NONE));
    }
    if r >= 16.0 {
        p.circle_stroke(c, r * 0.66, Stroke::new(1.0, ink.gamma_multiply(0.4)));
    }
    if let Some(s) = share {
        let said = format!("{:.0}%", s.clamp(0.0, 1.0) * 100.0);
        p.text(c, egui::Align2::CENTER_CENTER, said, regular((r * 0.46).clamp(8.0, 13.0)), ink);
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn colours_come_back_as_they_were() {
        for c in [
            [0, 0, 0, 255],
            [255, 255, 255, 0],
            [1, 2, 3, 128],
            [47, 162, 214, 1],
            [200, 200, 10, 90],
            [255, 0, 254, 255],
            [13, 200, 77, 4],
        ] {
            assert_eq!(Hsb::of(c, None).rgba(), c);
        }
        // Darkened to black and lit again, a colour is itself.
        let c = Hsb::of([200, 40, 90, 255], None);
        let black = Hsb::of(Hsb { b: 0.0, ..c }.rgba(), Some(c));
        assert_eq!(Hsb { b: c.b, ..black }.rgba(), [200, 40, 90, 255]);
    }

    #[test]
    fn the_disc_has_every_shade_and_a_pointer_finds_it() {
        for i in 0..=10 {
            for j in 0..=10 {
                let (s, b) = (i as f32 / 10.0, j as f32 / 10.0);
                let p = on_disc(s, b);
                assert!(p.length() < 1.0001, "{s} {b}: {p}");
                let (s2, b2) = from_disc(p);
                assert!((s - s2).abs() < 0.01 && (b - b2).abs() < 0.01, "{s} {b}: {s2} {b2}");
            }
        }
        assert_eq!(from_disc(Vec2::ZERO), (0.5, 0.5));
        assert!(from_disc(vec2(40.0, 0.0)).0 > 0.99, "past the edge");
    }

    fn button(size: Vec2) -> egui_kittest::Harness<'static, Color32> {
        egui_kittest::Harness::builder()
            .with_size(size)
            .with_max_steps(32)
            .with_context_setup(|ctx| crate::theme::install_fonts(ctx, &[], None))
            .build_ui_state(
                |ui, c: &mut Color32| {
                    crate::widgets::color_button(ui, c);
                },
                Color32::from_rgb(224, 105, 59),
            )
    }

    fn press(h: &mut egui_kittest::Harness<'static, Color32>, at: Pos2) {
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.run();
    }

    /// The ring sets the hue, the disc the shade, a match is a click away, and the first plate
    /// brings back the colour it opened with.
    #[test]
    fn the_dial_picks() {
        let mut h = button(vec2(420.0, 320.0));
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run();
        let c = h.get_by_role(egui::accesskit::Role::Canvas).rect().center();
        // A third of the way round is green; the disc's right edge a full colour of half brightness.
        let mid = (HUES[0] + HUES[1]) / 2.0;
        press(&mut h, c + Vec2::angled((1.0 / 3.0 - 0.25) * TAU) * mid);
        let [r, g, b, _] = h.state().to_array();
        assert!(g > r && g > b && r.abs_diff(b) < 4, "{r} {g} {b}");
        press(&mut h, c + on_disc(1.0, 1.0) * (DISC + 1.5));
        let [r, g, b, _] = h.state().to_array();
        assert!(r < 6 && g > 250 && b < 6, "{r} {g} {b}");
        let facing = Rgba(Hsb::of([r, g, b, 255], None).turned(0.5).rgba()).hex();
        h.get_all_by_label(&facing).next().unwrap().click();
        h.run();
        let [r, g, b, _] = h.state().to_array();
        assert!(r > 250 && g < 6 && b > 250, "{r} {g} {b}");
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/dial.png")).unwrap();
            h.ctx.set_theme(egui::Theme::Light);
            h.run();
            h.render().unwrap().save(format!("{dir}/dial-light.png")).unwrap();
        }
        h.get_by_label("Back to this colour").click();
        h.run();
        assert_eq!(*h.state(), Color32::from_rgb(224, 105, 59));
    }

    /// The picker steps aside while a colour is taken from the screen, and comes back where no
    /// picture of it comes.
    #[test]
    fn a_colour_is_taken_from_the_screen() {
        let mut h = button(vec2(420.0, 320.0));
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run();
        h.get_by_label("Take a colour from the screen").click();
        h.step();
        h.step();
        assert!(h.query_by_role(egui::accesskit::Role::Canvas).is_none(), "away");
        // (The harness takes no pictures: one of a single blue.)
        let image = egui::ColorImage::filled([420, 320], Color32::from_rgb(20, 60, 200));
        let it = h.ctx.data(|d| d.get_temp::<Taking>(screen_id())).unwrap();
        *it.here.lock().unwrap() = Some(Arc::new(image));
        h.step();
        h.hover_at(pos2(200.0, 200.0));
        h.step();
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/dial-sight.png")).unwrap();
        }
        h.drag_at(pos2(200.0, 200.0));
        h.step();
        h.drop_at(pos2(200.0, 200.0));
        h.run_steps(4);
        assert_eq!(*h.state(), Color32::from_rgb(20, 60, 200));
        assert!(h.query_by_role(egui::accesskit::Role::Canvas).is_some(), "back");
    }
}
