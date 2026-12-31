//! The gallery: the layout hangs on a wall at its true size, the project's other pages beside it.
//! Zooming is walking up to it, so a sheet of A4 and one of A0 look as large as they will be. The
//! items to add stand on a table before the wall; their kinds hang in the air round the page.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Id, Order, Shape, Vec2};
use rustgis_engine::map::layout::{ArrowStyle, BorderKind, PAGES, ScaleBarStyle};

use super::*;
use crate::model3d::city;

/// The wall, mm: how high it is at least, where a page's middle hangs, and the room past the end pages.
const HIGH: f32 = 3400.0;
const HANG: f32 = 1550.0;
const PAST: f32 = 2600.0;
/// Between two layouts, and two pages of one, mm.
const APART: f32 = 1000.0;
const NEAR: f32 = 140.0;
/// The table's height in the view and the keys' over the page, points.
const TABLE: f32 = 92.0;
const KEYS: f32 = 42.0;
/// The narrowest view that has room for all the keys in a row, points.
pub(super) const ALL_KEYS: f32 = 680.0;
/// How far one sees up and down, as the half height at a distance of 1.
const VIEW: f32 = 0.577;
/// The smallest capitals read from a distance of 1: 16 minutes of arc, of a letter's em.
const READ: f64 = 0.004_65 / 0.7;
const INK: Color32 = Color32::from_rgb(0x1C, 0x4A, 0x57);
const GLOW: Color32 = Color32::from_rgb(0x9C, 0xEA, 0xF7);

/// What the page is framed in on the wall (not printed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Frame {
    None,
    #[default]
    Black,
    Wood,
    White,
    /// Between two rods, on a string.
    Rods,
}

impl Frame {
    const ALL: [(Frame, &'static str); 5] = [
        (Frame::None, "No Frame"),
        (Frame::Black, "Black"),
        (Frame::Wood, "Wood"),
        (Frame::White, "White"),
        (Frame::Rods, "Rods and String"),
    ];
}

/// The wall's paint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tone {
    #[default]
    Grey,
    White,
    Cream,
    Green,
    Blue,
    Dark,
}

impl Tone {
    const ALL: [(Tone, &'static str); 6] = [
        (Tone::Grey, "Gray"),
        (Tone::White, "White"),
        (Tone::Cream, "Cream"),
        (Tone::Green, "Green"),
        (Tone::Blue, "Blue"),
        (Tone::Dark, "Dark"),
    ];

    /// Up at the ceiling and down at the floor.
    fn paint(self) -> (Color32, Color32) {
        let c = Color32::from_rgb;
        match self {
            Tone::Grey => (c(0x86, 0x93, 0x98), c(0xA3, 0xAE, 0xB0)),
            Tone::White => (c(0xC9, 0xCD, 0xCD), c(0xE3, 0xE5, 0xE3)),
            Tone::Cream => (c(0xBE, 0xB1, 0x98), c(0xD9, 0xCD, 0xB6)),
            Tone::Green => (c(0x4E, 0x6A, 0x5A), c(0x6A, 0x86, 0x75)),
            Tone::Blue => (c(0x43, 0x62, 0x7E), c(0x5F, 0x7E, 0x98)),
            Tone::Dark => (c(0x26, 0x2F, 0x34), c(0x36, 0x41, 0x47)),
        }
    }

    /// What is written on it.
    fn ink(self) -> Color32 {
        match self {
            Tone::Dark | Tone::Blue | Tone::Green => Color32::from_rgb(0xEC, 0xF2, 0xF2),
            _ => INK,
        }
    }

    /// How strongly a lamp shows on it.
    fn lamp(self) -> u8 {
        if self == Tone::Dark { 70 } else { 120 }
    }
}

/// Papers beyond the A sizes: the name, width and height, mm.
const PAPERS: [(&str, f64, f64); 8] = [
    ("50 × 70 cm", 500.0, 700.0),
    ("60 × 90 cm", 600.0, 900.0),
    ("70 × 100 cm", 700.0, 1000.0),
    ("100 × 100 cm", 1000.0, 1000.0),
    ("B1", 707.0, 1000.0),
    ("24 × 36 in", 609.6, 914.4),
    ("Roll-up Banner, 85 × 200 cm", 850.0, 2000.0),
    ("Wall Banner, 300 × 100 cm", 3000.0, 1000.0),
];

/// Units a paper is given in, mm in one, and its decimals.
const UNITS: [(&str, f64, usize); 3] = [("mm", 1.0, 0), ("cm", 10.0, 1), ("in", 25.4, 2)];

/// Where to walk to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Walk {
    /// Back, to see the room.
    Room,
    /// Up to the page.
    Page,
    /// To a zoom and pan.
    To(f32, Vec2),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fan {
    Text,
    Bars,
    Arrows,
    Borders,
}

/// The window's picture, when it has come.
type Picture = std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>;

/// A photo of the wall.
#[derive(Default)]
enum Photo {
    #[default]
    None,
    /// The next frame, without what isn't in the room.
    Asked,
    /// Until the window's picture comes (the browser takes it a frame later); the view in it, points,
    /// pixels in one, and when it was asked for.
    Taken(Picture, Rect, f32, f64),
}

/// An item in the hand: what to add, how large (mm), and its picture.
#[derive(Clone)]
struct Carry {
    p: Value,
    size: (f64, f64),
    look: Option<(egui::TextureId, Rect)>,
    name: String,
}

pub(crate) struct Wall {
    /// Asked for or put away; none: as the Command Room is.
    set: Option<bool>,
    /// The page shown now hangs on the wall.
    pub(crate) on: bool,
    /// Where the page hung last, and points per mm, for the room to be painted round it.
    pub(crate) at: Option<(Rect, f32)>,
    walk: Option<Walk>,
    sizes: bool,
    person: bool,
    reading: bool,
    frame: Frame,
    tone: Tone,
    /// The size being typed, mm, and its unit in [`UNITS`].
    custom: (f64, f64, usize),
    /// A photo of the wall: asked for, then on its way.
    photo: Photo,
    fan: Option<Fan>,
    carry: Option<Carry>,
    city: Option<egui::TextureHandle>,
}

impl Default for Wall {
    fn default() -> Self {
        Wall {
            set: None,
            on: false,
            at: None,
            walk: None,
            sizes: false,
            person: true,
            reading: false,
            frame: Frame::default(),
            tone: Tone::default(),
            custom: (0.0, 0.0, 1),
            photo: Photo::None,
            fan: None,
            carry: None,
            city: None,
        }
    }
}

impl LayoutView {
    /// A photo of the wall is being taken: nothing is over it but what hangs there.
    pub(super) fn posing(&self) -> bool {
        !matches!(self.wall.photo, Photo::None)
    }

    /// The least zoom: from across the room, on the wall.
    pub(super) fn least(&self) -> f32 {
        if self.wall.on { 0.015 } else { 0.2 }
    }

    pub(super) fn walk_to_page(&mut self) {
        self.wall.walk = Some(Walk::Page);
    }
}

/// Whether layouts hang on the wall.
pub(crate) fn wanted(app: &RustGisApp) -> bool {
    app.chrome.is_none() && app.layout.wall.set.unwrap_or(app.command_room.on)
}

/// `ui.layoutGallery {"on"?}`: hangs the layouts on the wall, or lays them flat; opens one when
/// none is open.
pub(crate) fn switch(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    if app.chrome.is_some() {
        return Err(tl!("The gallery needs a larger window: open KHGIS on a computer.").into());
    }
    let open = app.session.active_layout.is_some() && app.ui.doc_tabs.active.is_none();
    let on = p.get("on").and_then(Value::as_bool).unwrap_or(!(open && wanted(app)));
    app.layout.wall.set = Some(on);
    if on && !open {
        crate::doctabs::leave(app);
        let last = app.session.project.layouts.len().checked_sub(1);
        match app.session.active_layout.or(last) {
            Some(i) => app.run("layout.activate", json!({"layout": i}))?,
            None => app.run("khgis.autoLayout", json!({"lang": crate::qgisui::lang()}))?,
        };
    }
    if let Some(save) = &app.services.save_pref {
        save("layout_gallery", if on { "on" } else { "off" });
    }
    Ok(json!({"on": on}))
}

/// As it was left.
pub(crate) fn load(app: &mut RustGisApp, kept: Option<&str>) {
    app.layout.wall.set = match kept {
        Some("on") => Some(true),
        Some("off") => Some(false),
        _ => None,
    };
}

/// How high a page's middle hangs.
fn hang(l: &Layout) -> f32 {
    HANG.max(l.height as f32 / 2.0 + 150.0)
}

/// How high a wall a page of `h` mm asks for.
fn high(h: f32) -> f32 {
    HIGH.max(h + 600.0)
}

/// The zoom and pan a walk ends at.
fn end(w: Walk, area: Rect, l: &Layout) -> (f32, Vec2) {
    let (pw, ph) = (l.width as f32, l.height as f32);
    match w {
        Walk::To(z, p) => (z, p),
        Walk::Room => {
            let s = (area.height() / (high(ph) + 550.0)).min(area.width() / (pw * 1.15 + 1700.0)).max(1e-3);
            let floor = area.bottom() - TABLE - area.height() * 0.07;
            (s / fit(area, l), vec2(0.0, floor - hang(l) * s - area.center().y))
        }
        Walk::Page => {
            let high = (area.height() - TABLE - KEYS - 46.0).max(60.0);
            let s = (high / ph).min((area.width() - 70.0) / pw).max(1e-3);
            (s / fit(area, l), vec2(0.0, (KEYS - TABLE) / 2.0))
        }
    }
}

/// Before the page is laid out: into or out of the gallery, and a step of the walk. Whether it
/// hangs on the wall.
pub(super) fn begin(app: &mut RustGisApp, ui: &Ui, area: Rect, layout: &Layout) -> bool {
    let on = wanted(app) && area.width() > 380.0 && area.height() > 320.0;
    let lv = &mut app.layout;
    if on != lv.wall.on {
        lv.wall.on = on;
        lv.views.clear();
        lv.zoom_full();
        // In at the page, then back from it.
        if on {
            (lv.zoom, lv.pan) = end(Walk::Page, area, layout);
            lv.wall.walk = Some(Walk::Room);
        }
        (lv.wall.fan, lv.wall.carry) = (None, None);
    }
    if !on {
        lv.wall.at = None;
        return false;
    }
    if lv.zoom <= 0.0 && lv.wall.walk.is_none() {
        (lv.zoom, lv.pan) = end(Walk::Room, area, layout);
    }
    let by_hand = lv.drag.is_some() || ui.input(|i| i.smooth_scroll_delta != Vec2::ZERO || i.zoom_delta() != 1.0);
    if by_hand && lv.zoom > 0.0 {
        lv.wall.walk = None;
    }
    if let Some(w) = lv.wall.walk {
        let (z, pan) = end(w, area, layout);
        let from = if lv.zoom > 0.0 { lv.zoom } else { 1.0 };
        let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let a = 1.0 - (-dt * 6.0).exp();
        // Along a straight way: what is in the middle of the view moves evenly on the wall.
        let to = from * (z / from).powf(a);
        let mid = (lv.pan / from) * (1.0 - a) + (pan / z) * a;
        (lv.zoom, lv.pan) = (to, mid * to);
        if (z / to).ln().abs() < 0.004 && (lv.pan - pan).length() < 0.8 {
            (lv.zoom, lv.pan) = (z, pan);
            lv.wall.walk = None;
        }
        lv.zoomed_at = ui.input(|i| i.time);
        ui.ctx().request_repaint();
    }
    true
}

/// Every page of the project in a row, each where it hangs, from the open one at `page`.
fn row(app: &RustGisApp, li: usize, page: Rect, s: f32) -> Vec<(usize, Rect)> {
    let all = &app.session.project.layouts;
    let Some(here) = all.get(li) else { return Vec::new() };
    let gap = |a: usize, b: usize| match (all.get(a), all.get(b)) {
        (Some(a), Some(b)) if a.title() == b.title() => NEAR * s,
        _ => APART * s,
    };
    let at = |i: usize, x: f32, left: bool| {
        let l = all.get(i)?;
        let size = vec2(l.width as f32, l.height as f32) * s;
        let y = page.center().y - (hang(l) - hang(here)) * s - size.y / 2.0;
        Some(Rect::from_min_size(pos2(if left { x - size.x } else { x }, y), size))
    };
    let mut out = vec![(li, page)];
    let (mut x, mut k) = (page.right(), li);
    while let Some(r) = at(k + 1, x + gap(k, k + 1), false) {
        k += 1;
        x = r.right();
        out.push((k, r));
    }
    let (mut x, mut k) = (page.left(), li);
    while k > 0
        && let Some(r) = at(k - 1, x - gap(k - 1, k), true)
    {
        k -= 1;
        x = r.left();
        out.push((k, r));
    }
    out
}

/// A click on another page walks to it; a double click on this one, from afar, up to it. True
/// when the page shown changed.
pub(super) fn clicked(app: &mut RustGisApp, ui: &Ui, resp: &egui::Response, li: usize, page: Rect, s: f32) -> bool {
    let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked() && app.layout.tool.is_none()) else { return false };
    let area = resp.rect;
    let Some((k, r)) = row(app, li, page, s).into_iter().find(|(_, r)| r.contains(p)) else { return false };
    if k == li {
        let afar = page.height() < area.height() * 0.45;
        if resp.double_clicked() && afar {
            app.layout.walk_to_page();
            ui.ctx().request_repaint();
            return true;
        }
        return false;
    }
    let Some(l) = app.session.project.layouts.get(k) else { return false };
    let zoom = s / fit(area, l);
    app.layout.views.insert(l.name.clone(), (zoom, r.center() - area.center()));
    app.layout.choose(Vec::new());
    let (z, pan) = (zoom, vec2(0.0, r.center().y - area.center().y));
    if let Err(e) = app.run("layout.activate", json!({"layout": k})) {
        app.session.notify(e, true);
    }
    app.layout.wall.walk = Some(Walk::To(z, pan));
    ui.ctx().request_repaint();
    true
}

/// The room about a page: what is where on the screen.
struct Room {
    s: f32,
    /// The wall's foot at the page's middle, and the point all goes to.
    foot: Pos2,
    eye: Pos2,
    /// How far one stands from the wall, mm.
    far: f32,
    /// The wall's ends from the page's middle, mm, and how high it is.
    ends: [f32; 2],
    high: f32,
}

impl Room {
    fn of(app: &RustGisApp, li: usize, view: Rect, page: Rect, s: f32) -> Room {
        let all = row(app, li, page, s);
        let mid = page.center().x;
        let ends = all.iter().fold([0.0f32, 0.0], |[a, b], (_, r)| [a.min((r.left() - mid) / s), b.max((r.right() - mid) / s)]);
        let up = app.session.project.layouts.get(li).map_or(HANG, hang);
        let foot = pos2(mid, page.center().y + up * s);
        Room {
            s,
            foot,
            eye: pos2(view.center().x, foot.y - 1600.0 * s),
            far: distance(view, s),
            ends: [ends[0] - PAST, ends[1] + PAST],
            high: app.session.project.layouts.iter().map(|l| high(l.height as f32)).fold(HIGH, f32::max),
        }
    }

    /// The place `x` mm from the page's middle, `up` from the floor and `out` from the wall.
    fn at(&self, x: f32, up: f32, out: f32) -> Pos2 {
        let flat = self.foot + vec2(x, -up) * self.s;
        let k = self.far / (self.far - out).max(self.far * 0.04);
        self.eye + (flat - self.eye) * k
    }
}

/// How far from the wall one stands to see it at `s` points per mm.
fn distance(view: Rect, s: f32) -> f32 {
    view.height() / s / (2.0 * VIEW)
}

fn quad(m: &mut Mesh, p: [Pos2; 4], c: [Color32; 4]) {
    let n = m.vertices.len() as u32;
    m.vertices.extend(p.into_iter().zip(c).map(|(pos, color)| Vertex { pos, uv: WHITE_UV, color }));
    m.indices.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
}

/// The city at dusk all round, for the windows.
fn view_out(ctx: &egui::Context, kept: &mut Option<egui::TextureHandle>) -> egui::TextureId {
    kept.get_or_insert_with(|| {
        let (w, h) = (960usize, 360usize);
        let mut px = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let round = (i as f64 / w as f64 - 0.5) * 3.2;
                let rise = 0.7 - j as f64 / h as f64 * 1.2;
                let c = city([round.cos(), round.sin() * 0.999, rise], 0.0033).map(|v| (v * 0.8).clamp(0.0, 255.0) as u8);
                px.push(Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
        ctx.load_texture("gallery_city", egui::ColorImage::new([w, h], px), egui::TextureOptions::LINEAR)
    })
    .id()
}

/// The room: its wall, lit over each page, floor, ceiling and windows. Painted over `view` by the
/// layout, or over the whole window by the Command Room.
pub(crate) fn scene(app: &mut RustGisApp, p: &egui::Painter, view: Rect) {
    let (Some((page, s)), Some(li)) = (app.layout.wall.at, app.session.active_layout) else { return };
    // As far as from the layout's own view, whatever it is painted over.
    let seen = app.layout.view_area.unwrap_or(view);
    let r = Room::of(app, li, seen, page, s);
    let p = p.with_clip_rect(view);
    let ([a, b], high) = (r.ends, r.high);
    let tone = app.layout.wall.tone;
    let c = Color32::from_rgb;
    p.rect_filled(view, 0.0, c(0x1B, 0x28, 0x2F));
    let out = r.far * 0.95;
    let mut m = Mesh::default();
    // Floor and ceiling.
    let (dim, lit) = (c(0x3A, 0x4A, 0x51), c(0x6E, 0x80, 0x87));
    quad(&mut m, [r.at(a, 0.0, 0.0), r.at(b, 0.0, 0.0), r.at(b, 0.0, out), r.at(a, 0.0, out)], [lit, lit, dim, dim]);
    let (dim, lit) = (c(0x14, 0x1F, 0x25), c(0x2B, 0x3A, 0x42));
    quad(&mut m, [r.at(a, high, 0.0), r.at(b, high, 0.0), r.at(b, high, out), r.at(a, high, out)], [lit, lit, dim, dim]);
    // The wall.
    let (top, low) = tone.paint();
    quad(&mut m, [r.at(a, high, 0.0), r.at(b, high, 0.0), r.at(b, 0.0, 0.0), r.at(a, 0.0, 0.0)], [top, top, low, low]);
    p.add(Shape::mesh(m));
    // Tiles.
    let seam = Stroke::new(1.0, Color32::from_rgba_unmultiplied(20, 34, 41, 90));
    let mut x = (a / 1000.0).ceil() * 1000.0;
    while x < b {
        let line = [r.at(x, 0.0, 0.0), r.at(x, 0.0, out)];
        if Rect::from_two_pos(line[0], line[1]).intersects(view) {
            p.line_segment(line, seam);
        }
        x += 1000.0;
    }
    let mut z = 1000.0;
    while z < out {
        p.line_segment([r.at(a, 0.0, z), r.at(b, 0.0, z)], seam);
        z += 1000.0;
    }
    // Panels of light in the ceiling, over the middle of the room and all along it.
    let mid = (a + b) / 2.0;
    let wide = ((b - a) / 2.0 - 900.0).clamp(600.0, 2300.0);
    let mut z = 1100.0;
    while z + 900.0 < r.far * 0.86 {
        panel(&p, &r, [mid - wide, z, mid + wide, z + 900.0]);
        z += 2600.0;
    }
    // The windows at both ends, where they are seen.
    let mut tex = app.layout.wall.city.take();
    for (x, inward) in [(a, 1.0f32), (b, -1.0)] {
        let edge = r.at(x, 0.0, 0.0).x;
        if (inward > 0.0 && edge < view.left()) || (inward < 0.0 && edge > view.right()) {
            continue;
        }
        let id = view_out(p.ctx(), &mut tex);
        // Where one stands along the wall.
        let me = (r.eye.x - r.foot.x) / s;
        let (nz, ny) = (18usize, 6usize);
        let mut m = Mesh::with_texture(id);
        for i in 0..=nz {
            // Evenly on the screen, not along the room.
            let k = 1.0 + (i as f32 / nz as f32).powi(2) * 19.0;
            let z = (r.far * (1.0 - 1.0 / k)).min(out);
            for j in 0..=ny {
                let up = 500.0 + (high - 700.0) * j as f32 / ny as f32;
                let (side, ahead) = (x - me, r.far - z);
                let round = side.atan2(ahead);
                let rise = (up - 1600.0) / side.hypot(ahead).max(1.0);
                let uv = pos2(round / 3.2 + 0.5, ((0.7 - rise) / 1.2).clamp(0.01, 0.99));
                m.vertices.push(Vertex { pos: r.at(x, up, z), uv, color: Color32::from_gray(215) });
            }
        }
        for i in 0..nz as u32 {
            for j in 0..ny as u32 {
                let n = i * (ny as u32 + 1) + j;
                let w = ny as u32 + 1;
                m.indices.extend([n, n + 1, n + w, n + 1, n + w, n + w + 1]);
            }
        }
        let mut low = Mesh::default();
        let (near, deep) = (c(0x2A, 0x3A, 0x42), c(0x1C, 0x29, 0x30));
        quad(&mut low, [r.at(x, 500.0, 0.0), r.at(x, 500.0, out), r.at(x, 0.0, out), r.at(x, 0.0, 0.0)], [near, deep, deep, near]);
        quad(&mut low, [r.at(x, high, 0.0), r.at(x, high, out), r.at(x, high - 200.0, out), r.at(x, high - 200.0, 0.0)], [near; 4]);
        p.add(Shape::mesh(low));
        p.add(Shape::mesh(m));
        let mut z = 0.0;
        while z < out {
            let k = r.far / (r.far - z);
            // (The room's corner, then the posts.)
            let (from, to) = if z == 0.0 { (0.0, high) } else { (500.0, high - 200.0) };
            p.line_segment([r.at(x, from, z), r.at(x, to, z)], Stroke::new((70.0 * s * k).max(1.0), near));
            z += 1600.0;
        }
        p.line_segment([r.at(x, high, 0.0), r.at(x, high, out)], Stroke::new((22.0 * s).max(1.2), GLOW.gamma_multiply(0.8)));
    }
    app.layout.wall.city = tex;
    // The light of its lamps on the wall round each page.
    let mut m = Mesh::default();
    for (_, q) in row(app, li, page, s).into_iter().filter(|(_, q)| q.expand(900.0 * s).intersects(view)) {
        let (cx, half) = (q.center() - vec2(0.0, q.height() * 0.12), vec2(q.width() * 0.5 + 420.0 * s, q.height() * 0.5 + 560.0 * s));
        let n = m.vertices.len() as u32;
        let warm = |a: u8| Color32::from_rgba_unmultiplied(255, 246, 222, a);
        m.vertices.push(Vertex { pos: cx, uv: WHITE_UV, color: warm(tone.lamp()) });
        let turns = 40u32;
        for (k, a) in [(0.55f32, (f32::from(tone.lamp()) * 0.62) as u8), (1.0, 0)] {
            for i in 0..turns {
                let t = i as f32 / turns as f32 * std::f32::consts::TAU;
                m.vertices.push(Vertex { pos: cx + vec2(t.cos() * half.x, t.sin() * half.y) * k, uv: WHITE_UV, color: warm(a) });
            }
        }
        for i in 0..turns {
            let j = (i + 1) % turns;
            let (a, b) = (n + 1 + i, n + 1 + j);
            m.indices.extend([n, a, b, a, b, a + turns, b, a + turns, b + turns]);
        }
    }
    let wall = Rect::from_two_pos(r.at(a, high, 0.0), r.at(b, 0.0, 0.0));
    p.with_clip_rect(view.intersect(wall)).add(Shape::mesh(m));
    lamps(app, &p, &r, li, page, s, view);
    // Its foot.
    p.line_segment([r.at(a, 0.0, 0.0), r.at(b, 0.0, 0.0)], Stroke::new((26.0 * s).max(1.0), c(0x4A, 0x5A, 0x61)));
}

/// A panel of light in the ceiling: its frame lit, soft round it. `[x0, z0, x1, z1]`, mm.
fn panel(p: &egui::Painter, r: &Room, [x0, z0, x1, z1]: [f32; 4]) {
    let ring = |by: f32| [(x0 - by, z0 - by), (x1 + by, z0 - by), (x1 + by, z1 + by), (x0 - by, z1 + by)].map(|(x, z)| r.at(x, r.high, z));
    let mut m = Mesh::default();
    let mut band = |a: [Pos2; 4], b: [Pos2; 4], from: u8, to: u8| {
        let (from, to) = (Color32::from_white_alpha(from), Color32::from_white_alpha(to));
        for i in 0..4 {
            let j = (i + 1) % 4;
            quad(&mut m, [a[i], a[j], b[j], b[i]], [from, from, to, to]);
        }
    };
    band(ring(-330.0), ring(-40.0), 0, 70);
    band(ring(330.0), ring(40.0), 0, 70);
    band(ring(-40.0), ring(40.0), 245, 245);
    p.add(Shape::mesh(m));
}

/// Spots on a track in the ceiling, one or two to a page, each lighting it.
fn lamps(app: &RustGisApp, p: &egui::Painter, r: &Room, li: usize, page: Rect, s: f32, view: Rect) {
    let out = 760.0;
    // Too near the wall to see them.
    if r.far < out * 2.2 {
        return;
    }
    let k = r.far / (r.far - out) * s;
    let metal = Color32::from_rgb(0x12, 0x1A, 0x1F);
    let all = row(app, li, page, s);
    let mm = |x: f32| (x - page.center().x) / s;
    let (from, to) = all.iter().fold((f32::MAX, f32::MIN), |(a, b), (_, q)| (a.min(mm(q.center().x)), b.max(mm(q.center().x))));
    p.line_segment([r.at(from - 700.0, r.high - 20.0, out), r.at(to + 700.0, r.high - 20.0, out)], Stroke::new((36.0 * k).max(1.0), metal));
    for (_, q) in all.into_iter().filter(|(_, q)| q.expand(900.0 * s).intersects(view)) {
        let (mid, wide) = (mm(q.center().x), q.width() / s);
        let at: &[f32] = if wide > 1300.0 { &[-0.25, 0.25] } else { &[0.0] };
        for f in at {
            let x = mid + f * wide;
            let head = r.at(x, r.high - 170.0, out);
            // Its beam to the page.
            let half = wide / at.len() as f32 * 0.5 + 130.0;
            let end = |dx: f32| pos2(page.center().x + (x + dx) * s, q.top() + q.height() * 0.3);
            let (lit, none) = (Color32::from_rgba_unmultiplied(255, 246, 222, 46), Color32::TRANSPARENT);
            let mut m = Mesh::default();
            let w = 34.0 * k;
            quad(&mut m, [head - vec2(w, 0.0), head + vec2(w, 0.0), end(half), end(-half)], [lit, lit, none, none]);
            p.add(Shape::mesh(m));
            p.line_segment([r.at(x, r.high - 20.0, out), head], Stroke::new((26.0 * k).max(1.0), metal));
            let can = Rect::from_center_size(head - vec2(0.0, 40.0 * k), vec2(96.0, 130.0) * k);
            p.rect_filled(can, 14.0 * k, metal);
            p.add(Shape::ellipse_filled(pos2(head.x, can.bottom()), vec2(44.0, 15.0) * k, Color32::from_rgb(0xFF, 0xF4, 0xD6)));
        }
    }
}

/// A page's shadow on the wall and its frame.
fn framed(p: &egui::Painter, q: Rect, s: f32, frame: Frame) {
    let wide = 24.0 * s;
    for i in 1..=4 {
        let k = i as f32 * 5.0 * s;
        p.rect_filled(
            q.translate(vec2(k * 0.6, k + 6.0 * s)).expand(k + if frame == Frame::None { 0.0 } else { wide }),
            k,
            Color32::from_black_alpha(20),
        );
    }
    let paint = match frame {
        Frame::Black => Color32::from_rgb(0x22, 0x26, 0x28),
        Frame::Wood => Color32::from_rgb(0x8A, 0x62, 0x3C),
        Frame::White => Color32::from_rgb(0xF2, 0xF3, 0xF1),
        Frame::None => return,
        Frame::Rods => {
            let wood = Color32::from_rgb(0x6E, 0x4C, 0x2E);
            for y in [q.top(), q.bottom()] {
                let bar = Rect::from_center_size(pos2(q.center().x, y), vec2(q.width() + 40.0 * s, 22.0 * s));
                p.rect_filled(bar, 11.0 * s, wood);
            }
            let nail = pos2(q.center().x, q.top() - (q.width() * 0.18).min(260.0 * s));
            let string = Stroke::new((3.0 * s).max(1.0), Color32::from_rgb(0x4A, 0x3A, 0x2C));
            p.line_segment([pos2(q.left(), q.top()), nail], string);
            p.line_segment([pos2(q.right(), q.top()), nail], string);
            p.circle_filled(nail, (9.0 * s).max(1.5), Color32::from_gray(60));
            return;
        }
    };
    let o = q.expand(wide);
    p.rect_filled(o, 1.0, paint);
    p.rect_stroke(o, 1.0, Stroke::new(1.0, Color32::from_black_alpha(90)), egui::StrokeKind::Inside);
    // The bevel: its upper edge takes the light.
    let light = Color32::from_white_alpha(if frame == Frame::White { 0 } else { 44 });
    p.line_segment([o.left_top(), o.right_top()], Stroke::new((4.0 * s).max(1.0), light));
}

/// The size's name, whichever way the page lies.
fn size_name(l: &Layout) -> Option<&'static str> {
    let is = |a: f64, b: f64| (l.width - a).abs() < 1.0 && (l.height - b).abs() < 1.0;
    PAGES.iter().find(|x| is(x.2, x.3) || is(x.3, x.2)).map(|x| x.1)
}

fn said_size(l: &Layout) -> String {
    let mm = format!("{:.0} × {:.0} mm", l.width, l.height);
    size_name(l).map_or(mm.clone(), |n| format!("{n}, {mm}"))
}

/// Behind the open page: the room, unless the Command Room paints it; the other pages; frames,
/// labels, and what shows how large it all is.
pub(super) fn behind(app: &mut RustGisApp, ui: &mut Ui, area: Rect, li: usize, page: Rect, s: f32) {
    app.layout.wall.at = Some((page, s));
    let p = ui.painter_at(area);
    if !app.command_room.on {
        scene(app, &p, area);
    }
    let (frame, ink) = (app.layout.wall.frame, app.layout.wall.tone.ink());
    let mut drew = false;
    for (k, q) in row(app, li, page, s) {
        if !q.expand(160.0 * s).intersects(area) {
            continue;
        }
        framed(&p, q, s, frame);
        if k != li {
            let paper = app.session.project.layouts.get(k).and_then(|l| l.paper).map_or(Color32::WHITE, crate::theme::c32);
            p.rect_filled(q, 0.0, paper);
            if let Some(tex) = pages::thumb(app, ui, k, &mut drew) {
                p.image(tex, q, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            if ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| q.contains(m) && area.contains(m)) {
                p.rect_stroke(q.expand(26.0 * s), 1.0, Stroke::new(2.0, GLOW), egui::StrokeKind::Outside);
            }
        }
        // Its label.
        let high = (44.0 * s).clamp(8.5, 13.0);
        if q.width() > 60.0
            && let Some(l) = app.session.project.layouts.get(k)
        {
            let mut job = egui::text::LayoutJob::simple(l.name.clone(), semibold(high), ink, f32::INFINITY);
            job.append("\n", 0.0, egui::TextFormat::simple(regular(high), ink));
            job.append(&said_size(l), 0.0, egui::TextFormat::simple(regular(high * 0.92), ink));
            job.wrap = egui::text::TextWrapping { max_width: q.width().max(120.0), max_rows: 2, ..Default::default() };
            job.halign = egui::Align::Center;
            let g = p.layout_job(job);
            p.galley(pos2(q.center().x, q.bottom() + 40.0 * s + 4.0), g, ink);
        }
    }
    let Some(layout) = app.session.project.layouts.get(li) else { return };
    if app.layout.wall.person {
        let r = Room::of(app, li, area, page, s);
        staff(&p, &r, ink, -(layout.width as f32) / 2.0 - 330.0);
        person(&p, &r, ink, layout.width as f32 / 2.0 + 500.0);
    }
}

/// A measuring staff of 2 m on the wall.
fn staff(p: &egui::Painter, r: &Room, ink: Color32, x: f32) {
    let s = r.s;
    let at = |dx: f32, up: f32| r.at(x + dx, up, 0.0);
    p.rect_filled(Rect::from_two_pos(at(-22.0, 2000.0), at(22.0, 0.0)), 1.0, Color32::from_rgb(0xF4, 0xF1, 0xE6));
    for i in 0..20 {
        let up = i as f32 * 100.0;
        if i % 2 == 0 {
            p.rect_filled(Rect::from_two_pos(at(-22.0, up + 100.0), at(22.0, up)), 0.0, Color32::from_rgb(0xC9, 0x55, 0x3A));
        }
    }
    for (up, said) in [(1000.0, "1 m"), (2000.0, "2 m")] {
        if s * 100.0 > 6.0 {
            p.text(at(-34.0, up), Align2::RIGHT_CENTER, said, regular((60.0 * s).clamp(9.0, 14.0)), ink);
        }
    }
}

/// Someone 1.65 m tall, before the wall.
fn person(p: &egui::Painter, r: &Room, ink: Color32, x: f32) {
    let out = 350.0;
    if r.far < out * 2.6 {
        return;
    }
    let paint = Color32::from_rgb(0x3C, 0x55, 0x60);
    let k = r.far / (r.far - out) * r.s;
    let at = |dx: f32, up: f32| r.at(x + dx, up, out);
    // Their shadow on the floor.
    p.add(Shape::ellipse_filled(at(20.0, 0.0), vec2(240.0, 30.0) * k, Color32::from_black_alpha(46)));
    let poly = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| at(*x, *y)).collect(), paint, Stroke::NONE));
    };
    let limb = |a: (f32, f32), b: (f32, f32), wide: f32| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], Stroke::new(wide * k, paint));
        for c in [a, b] {
            p.circle_filled(at(c.0, c.1), wide * 0.5 * k, paint);
        }
    };
    // Weight on one leg, a hand in the pocket.
    limb((-62.0, 800.0), (-74.0, 440.0), 128.0);
    limb((-74.0, 440.0), (-80.0, 80.0), 88.0);
    limb((66.0, 800.0), (92.0, 440.0), 126.0);
    limb((92.0, 440.0), (112.0, 80.0), 86.0);
    limb((-88.0, 28.0), (-128.0, 24.0), 48.0);
    limb((118.0, 28.0), (166.0, 24.0), 48.0);
    limb((-164.0, 1290.0), (-196.0, 1040.0), 74.0);
    limb((-196.0, 1040.0), (-186.0, 800.0), 56.0);
    limb((164.0, 1290.0), (214.0, 1060.0), 74.0);
    limb((214.0, 1060.0), (140.0, 860.0), 58.0);
    poly(&[(-120.0, 1356.0), (120.0, 1356.0), (188.0, 1310.0), (146.0, 1040.0), (-146.0, 1040.0), (-188.0, 1310.0)]);
    poly(&[(-146.0, 1050.0), (146.0, 1050.0), (132.0, 780.0), (-132.0, 780.0)]);
    poly(&[(-40.0, 1450.0), (40.0, 1450.0), (62.0, 1372.0), (124.0, 1350.0), (-124.0, 1350.0), (-62.0, 1372.0)]);
    p.add(Shape::ellipse_filled(at(0.0, 1536.0), vec2(76.0, 112.0) * k, paint));
    if k * 100.0 > 7.0 {
        p.text(at(0.0, 1680.0), Align2::CENTER_BOTTOM, "1.65 m", regular((60.0 * k).clamp(9.0, 14.0)), ink);
    }
}

/// The least text read from `far` mm, points.
fn least_text(far: f32) -> f64 {
    f64::from(far) * READ / 25.4 * 72.0
}

/// An item's text, points.
fn text_of(k: &ElementKind) -> Option<f64> {
    match k {
        ElementKind::Text { size, .. } => Some(*size),
        ElementKind::Legend { text_size, .. } | ElementKind::ScaleBar { text_size, .. } | ElementKind::Table { text_size, .. } => {
            Some(*text_size)
        }
        ElementKind::Cells(c) => Some(c.text_size),
        _ => None,
    }
}

/// How large a page is beside A4: what is put on it is as much larger.
fn beside_a4(l: &Layout) -> f64 {
    (l.width * l.height / (210.0 * 297.0)).sqrt().clamp(0.4, 8.0)
}

/// Puts an item on the page: with its middle at `at` (mm), else where its kind goes.
fn put(app: &mut RustGisApp, li: usize, c: &Carry, at: Option<(f64, f64)>) {
    let Some(l) = app.session.project.layouts.get(li) else { return };
    let mut p = c.p.clone();
    let id = p.as_object_mut().and_then(|o| o.remove("command")).and_then(|v| v.as_str().map(str::to_string));
    let id = id.unwrap_or_else(|| "layout.addElement".into());
    let corner = p.as_object_mut().and_then(|o| o.remove("corner"));
    p["layout"] = json!(li);
    if id == "layout.look" {
        // Round what it was dropped on, else what is selected, else the map.
        let on = at.and_then(|(x, y)| l.hit(x, y)).or(app.layout.selected).or_else(|| crate::ribbon::layout_frame(app));
        let Some(on) = on else { return };
        p["element"] = json!(on);
    } else {
        let (w, h) = (c.size.0.min(l.width * 0.94), c.size.1.min(l.height * 0.94));
        let m = 12.0 * beside_a4(l);
        let of = |i: usize| corner.as_ref().and_then(|c| c.get(i)).and_then(Value::as_f64).unwrap_or(0.5);
        let free = |page: f64, size: f64, k: f64| if page > size + 2.0 * m { m + (page - size - 2.0 * m) * k } else { (page - size) / 2.0 };
        let (x, y) = at.map_or_else(|| (free(l.width, w, of(0)), free(l.height, h, of(1))), |(x, y)| (x - w / 2.0, y - h / 2.0));
        (p["x"], p["y"], p["w"], p["h"]) = (json!(x), json!(y), json!(w), json!(h));
        if id == "layout.addElement"
            && !matches!(p["kind"].as_str(), Some("text" | "dynamicText"))
            && let Some(f) = crate::ribbon::layout_frame(app)
        {
            p["frame"] = json!(f);
        }
    }
    take_up(app, PageTool::Select);
    match app.run_by_user(&id, p) {
        Ok(v) => {
            if let Some(e) = v["element"].as_u64() {
                app.layout.choose(vec![e as u32]);
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// A card standing on the table or hanging in the air.
fn card(ui: &Ui, id: Id, r: Rect, name: &str, on: bool) -> egui::Response {
    let resp = ui.interact(r, id, Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let hot = resp.hovered() || resp.has_focus();
    let r = if hot { r.translate(vec2(0.0, -2.0)) } else { r };
    let p = ui.painter();
    p.rect_filled(r.translate(vec2(2.0, 4.0)), CornerRadius::same(4), Color32::from_black_alpha(70));
    p.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(0xFB, 0xFB, 0xF8));
    if on || hot {
        p.rect_stroke(r, CornerRadius::same(4), Stroke::new(2.0, Color32::from_rgb(0x2A, 0xA9, 0xC4)), egui::StrokeKind::Outside);
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    resp
}

const WHOLE: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 1.0, y: 1.0 } };

/// The kinds of an item, round the page: a click adds one, a drag puts it where it is let go.
fn fan(app: &mut RustGisApp, ui: &mut Ui, area: Rect, layout: &Layout, li: usize, which: Fan) {
    let k = beside_a4(layout);
    let pt = |v: f64| (v * k).clamp(4.0, 100.0);
    let mut all: Vec<(Carry, Option<(String, f32, bool)>)> = Vec::new();
    let size = match which {
        Fan::Arrows => {
            let tex = crate::northpicker::texture(ui.ctx()).id();
            let n = ArrowStyle::ALL.len() as f32;
            for (i, a) in ArrowStyle::ALL.into_iter().enumerate() {
                let uv = Rect::from_min_max(pos2(0.0, i as f32 / n), pos2(1.0, (i as f32 + 1.0) / n));
                let p = json!({"kind": "northArrow", "style": a.code(), "corner": [1.0, 0.0]});
                all.push((Carry { p, size: (22.0 * k, 22.0 * k), look: Some((tex, uv)), name: tl!(a.label()).into() }, None));
            }
            vec2(54.0, 54.0)
        }
        Fan::Bars => {
            for b in ScaleBarStyle::ALL {
                let p = json!({"kind": "scaleBar", "style": b.code(), "textSize": pt(8.0), "corner": [0.0, 1.0]});
                let look = crate::framepicker::bar_picture(ui, b).map(|t| (t, WHOLE));
                all.push((Carry { p, size: (70.0 * k, 13.0 * k), look, name: tl!(b.label()).into() }, None));
            }
            vec2(140.0, 40.0)
        }
        Fan::Borders => {
            for b in BorderKind::ALL {
                let p = json!({"command": "layout.look", "border": {"kind": b.code(), "width": (4.0 * k).min(30.0)}});
                let look = crate::framepicker::border_picture(ui, b).map(|t| (t, WHOLE));
                all.push((Carry { p, size: (40.0 * k, 27.0 * k), look, name: tl!(b.label()).into() }, None));
            }
            vec2(78.0, 52.0)
        }
        Fan::Text => {
            let title = layout.title().to_string();
            let rows: [(&str, String, f64, bool, (f64, f64), [f64; 2], &str); 5] = [
                (tl!("Title"), title, 26.0, true, (170.0, 14.0), [0.5, 0.0], "center"),
                (tl!("Subtitle"), tl!("Subtitle").into(), 14.0, false, (130.0, 9.0), [0.5, 0.08], "center"),
                (tl!("Text"), tl!("Text").into(), 10.0, false, (60.0, 20.0), [0.5, 0.5], "left"),
                (tl!("Scale and Date"), "{scale}, {date}".into(), 8.0, false, (70.0, 6.0), [0.0, 0.95], "left"),
                (tl!("Source"), format!("{}: ", tl!("Source")), 7.0, false, (90.0, 6.0), [1.0, 1.0], "left"),
            ];
            for (name, text, size, bold, wh, corner, align) in rows {
                let p = json!({"kind": "text", "text": text, "size": size * k, "bold": bold, "align": align, "corner": corner});
                let shown = (name.to_string(), (size as f32 * 0.62).clamp(9.0, 16.0), bold);
                all.push((Carry { p, size: (wh.0 * k, wh.1 * k), look: None, name: name.into() }, Some(shown)));
            }
            vec2(130.0, 36.0)
        }
    };
    // Down the wall at the left, then at the right, as many columns as they take.
    let (gap, high) = (8.0, area.height() - TABLE - KEYS - 34.0);
    let rows = ((high / (size.y + gap)) as usize).max(1);
    let cols = all.len().div_ceil(rows * 2).max(1);
    for (i, (c, text)) in all.into_iter().enumerate() {
        let (col, line) = (i / rows, i % rows);
        let x = if col < cols {
            area.left() + 14.0 + col as f32 * (size.x + gap)
        } else {
            area.right() - 14.0 - size.x - (cols * 2 - 1 - col.min(cols * 2 - 1)) as f32 * (size.x + gap)
        };
        let r = Rect::from_min_size(pos2(x, area.top() + KEYS + 10.0 + line as f32 * (size.y + gap)), size);
        let resp = card(ui, ui.scope_id().with(("gallery_fan", which as u8, i)), r, &c.name, false);
        if let Some((tex, uv)) = c.look {
            ui.painter().image(tex, r.shrink(4.0), uv, Color32::WHITE);
        }
        if let Some((said, size, bold)) = text {
            let font = if bold { semibold(size) } else { regular(size) };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, said, font, Color32::from_gray(40));
        }
        held(app, resp, li, c);
    }
}

/// A card clicked or picked up.
fn held(app: &mut RustGisApp, resp: egui::Response, li: usize, c: Carry) {
    if resp.drag_started() {
        app.layout.wall.carry = Some(c.clone());
    }
    let resp = resp.on_hover_text(&c.name);
    if resp.clicked() {
        put(app, li, &c, None);
    }
}

/// The table before the wall, with an item of each kind on it.
fn table(app: &mut RustGisApp, ui: &mut Ui, area: Rect, layout: &Layout, li: usize) {
    let k = beside_a4(layout);
    let pt = |v: f64| (v * k).clamp(4.0, 100.0);
    enum Do {
        Put(Value, f64, f64),
        Open(Fan),
        Picture,
    }
    let items: [(&str, &str, Do); 11] = [
        ("map", tl!("Map"), Do::Put(json!({"command": "layout.addFrame", "shape": "rectangle"}), 80.0, 60.0)),
        ("label_item", tl!("Text"), Do::Open(Fan::Text)),
        ("legend", tl!("Legend"), Do::Put(json!({"kind": "legend", "textSize": pt(9.0), "corner": [1.0, 0.4]}), 60.0, 80.0)),
        ("scale_bar", tl!("Scale Bar"), Do::Open(Fan::Bars)),
        ("north_arrow", tl!("North"), Do::Open(Fan::Arrows)),
        ("g_rect", tl!("Border"), Do::Open(Fan::Borders)),
        ("picture", tl!("Picture"), Do::Picture),
        ("attribute_table", tl!("Table"), Do::Put(json!({"kind": "table", "textSize": pt(8.0), "corner": [0.5, 1.0]}), 100.0, 45.0)),
        ("chart", tl!("Chart"), Do::Put(json!({"kind": "chart", "corner": [0.0, 0.9]}), 80.0, 60.0)),
        ("colorbar", tl!("Color Bar"), Do::Put(json!({"kind": "colorbar", "corner": [0.0, 0.9]}), 80.0, 16.0)),
        ("g_ellipse", tl!("Shape"), Do::Put(json!({"kind": "ellipse"}), 40.0, 40.0)),
    ];
    let top = area.bottom() - TABLE;
    let slab = Rect::from_min_max(pos2(area.left(), top), area.right_bottom());
    // Nothing of the page is under it.
    ui.interact(slab, ui.scope_id().with("gallery_table"), Sense::click_and_drag());
    let p = ui.painter_at(area);
    let c = Color32::from_rgb;
    let inset = (area.width() * 0.05).min(60.0);
    let mut m = Mesh::default();
    let (far, near) = (c(0x5C, 0x46, 0x35), c(0x8B, 0x6B, 0x50));
    let edge = area.bottom() - 13.0;
    quad(
        &mut m,
        [pos2(area.left() + inset, top + 26.0), pos2(area.right() - inset, top + 26.0), pos2(area.right(), edge), pos2(area.left(), edge)],
        [far, far, near, near],
    );
    let (hi, lo) = (c(0x6B, 0x50, 0x3B), c(0x40, 0x30, 0x25));
    quad(&mut m, [pos2(area.left(), edge), pos2(area.right(), edge), area.right_bottom(), area.left_bottom()], [hi, hi, lo, lo]);
    p.add(Shape::mesh(m));
    p.line_segment([pos2(area.left(), edge), pos2(area.right(), edge)], Stroke::new(1.0, Color32::from_white_alpha(60)));
    let n = items.len() as f32;
    let wide = ((area.width() - inset * 2.0 - 16.0) / n).min(78.0);
    let mut x = area.center().x - wide * n / 2.0;
    for (i, (icon, name, what)) in items.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x + 3.0, top + 8.0), vec2(wide - 6.0, 62.0));
        x += wide;
        let open = matches!(&what, Do::Open(f) if app.layout.wall.fan == Some(*f));
        // Its shadow lies on the table.
        p.add(Shape::ellipse_filled(
            pos2(r.center().x + 3.0, r.bottom() + 2.0),
            vec2(r.width() * 0.52, 5.0),
            Color32::from_black_alpha(90),
        ));
        let resp = card(ui, ui.scope_id().with(("gallery_item", i)), r, name, open);
        let ink = Color32::from_rgb(0x24, 0x4A, 0x56);
        crate::icons::paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 8.0), Vec2::splat(26.0)), icon, ink, ink);
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), regular(10.5), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 4.0);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - g.size().y - 4.0), g, ink);
        match what {
            Do::Put(p, w, h) => held(app, resp, li, Carry { p, size: (w * k, h * k), look: None, name: name.into() }),
            Do::Open(f) => {
                if resp.clicked() || resp.drag_started() {
                    app.layout.wall.fan = (!open).then_some(f);
                }
            }
            Do::Picture => {
                if resp.clicked() || resp.drag_stopped() {
                    let _ = app.run_by_user("ui.layoutPicture", Value::Null);
                }
            }
        }
    }
}

/// The paper's sizes and what to see, over the page.
fn keys(app: &mut RustGisApp, ui: &mut Ui, area: Rect, layout: &Layout, li: usize) {
    let t = Tokens::get(ui.ctx());
    let bar = Id::unique("gallery_keys_width");
    let wide = ui.data(|d| d.get_temp::<f32>(bar)).unwrap_or(620.0).min(area.width() - 20.0);
    let r = Rect::from_min_size(pos2(area.center().x - wide / 2.0 - 8.0, area.top() + 8.0), vec2(wide + 16.0, 28.0));
    ui.interact(r, ui.scope_id().with("gallery_keys"), Sense::click_and_drag());
    ui.painter().rect_filled(r, CornerRadius::same(8), t.ribbon.gamma_multiply(0.94));
    ui.painter().rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let inner = egui::UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 3.0))).id_salt("gallery_keys_row");
    let mut c = ui.new_child(inner.layout(egui::Layout::left_to_right(egui::Align::Center)));
    c.set_clip_rect(r.intersect(area));
    c.spacing_mut().item_spacing.x = 2.0;
    c.spacing_mut().button_padding = vec2(5.0, 1.0);
    let small = |v: &str| egui::RichText::new(v).font(regular(11.5));
    let start = c.cursor().left();
    for (name, tip, w) in [
        (tl!("Room"), tl!("Step back to see the room"), Walk::Room),
        (tl!("Page"), tl!("Walk up to the page (double-click it)"), Walk::Page),
    ] {
        if c.add(egui::Button::new(small(name))).on_hover_text(tip).clicked() {
            app.layout.wall.walk = Some(w);
        }
    }
    c.separator();
    let now = size_name(layout);
    let turned = layout.width > layout.height;
    let mut give = None;
    for (id, name, _, _) in PAGES.iter().filter(|x| x.0.starts_with('a')) {
        let b = c.selectable_label(now == Some(name), small(name));
        if b.on_hover_text(tl!("Make the paper this size, with everything on it")).clicked() {
            give = Some(json!({"page": id, "orientation": if turned { "landscape" } else { "portrait" }, "scaleItems": true}));
        }
    }
    custom(app, &mut c, layout, now.is_none(), &mut give);
    if c.add(egui::Button::new(small("⟲"))).on_hover_text(tl!("Turn the paper")).clicked() {
        give = Some(json!({"orientation": if turned { "portrait" } else { "landscape" }, "scaleItems": true}));
    }
    c.separator();
    if area.width() < ALL_KEYS {
        c.menu_button(small(tl!("View")), |ui| view_keys(app, ui));
    } else {
        view_keys(app, &mut c);
    }
    let took = c.cursor().left() - start;
    if (took - wide).abs() > 1.0 {
        ui.data_mut(|d| d.insert_temp(bar, took));
        ui.ctx().request_repaint();
    }
    if let Some(p) = give {
        resize(app, li, p);
        ui.ctx().request_repaint();
    }
}

/// What is seen on the wall and round the page: in the row, or in a menu where that is too narrow.
fn view_keys(app: &mut RustGisApp, c: &mut Ui) {
    let small = |v: &str| egui::RichText::new(v).font(regular(11.5));
    let w = &mut app.layout.wall;
    for (on, name, tip) in [
        (&mut w.sizes, tl!("Sizes"), tl!("Outlines of A5 to A0 round the page")),
        (&mut w.person, tl!("Person"), tl!("Someone 1.65 m tall and a 2 m staff beside the page")),
        (&mut w.reading, tl!("Reading"), tl!("Outlines the text too small to read from where you stand")),
    ] {
        if c.selectable_label(*on, small(name)).on_hover_text(tip).clicked() {
            *on ^= true;
        }
    }
    c.menu_button(small(tl!("Frame")), |ui| {
        for (f, name) in Frame::ALL {
            if crate::widgets::selectable_menu_row(ui, "", tl!(name), app.layout.wall.frame == f).clicked() {
                app.layout.wall.frame = f;
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(tl!("The frame it hangs in (not printed)"));
    c.menu_button(small(tl!("Wall")), |ui| {
        for (w, name) in Tone::ALL {
            if crate::widgets::selectable_menu_row(ui, "", tl!(name), app.layout.wall.tone == w).clicked() {
                app.layout.wall.tone = w;
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(tl!("The wall's color"));
    if c.add(egui::Button::new(small(tl!("Photo")))).on_hover_text(tl!("Saves a picture of the wall as you see it")).clicked() {
        app.layout.choose(Vec::new());
        app.layout.wall.photo = Photo::Asked;
        c.ctx().request_repaint();
    }
}

/// Gives page `li` another size or turns it (`layout.page`), with what is on it unless that is
/// kept as it is. On the wall one stands where one stood: the paper grows there.
pub(crate) fn resize(app: &mut RustGisApp, li: usize, mut p: Value) {
    let was = app.session.project.layouts.get(li).map(hang);
    p["layout"] = json!(li);
    p["scaleItems"] = json!(!app.layout.keep_items);
    if let Err(e) = app.run_by_user("layout.page", p) {
        app.session.notify(e, true);
        return;
    }
    if app.layout.wall.on
        && let (Some((_, s)), Some(area), Some(was)) = (app.layout.wall.at, app.layout.view_area, was)
        && let Some(l) = app.session.project.layouts.get(li)
    {
        app.layout.zoom = s / fit(area, l);
        app.layout.pan.y += (was - hang(l)) * s;
    }
}

/// The menu for a paper of any size.
fn custom(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, on: bool, give: &mut Option<Value>) {
    let text = egui::RichText::new(tl!("Custom")).font(regular(11.5));
    let resp = ui.selectable_label(on, text).on_hover_text(tl!("A paper of any size"));
    if resp.clicked() {
        (app.layout.wall.custom.0, app.layout.wall.custom.1) = (layout.width, layout.height);
    }
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(250.0);
        let w = &mut app.layout.wall.custom;
        ui.horizontal(|ui| {
            let (_, one, places) = UNITS[w.2.min(2)];
            for (tag, v) in [("W ", &mut w.0), ("H ", &mut w.1)] {
                let mut shown = *v / one;
                let field = egui::DragValue::new(&mut shown).prefix(tag).range(10.0 / one..=5000.0 / one).speed(1.0).max_decimals(places);
                if ui.add(field).changed() {
                    *v = shown * one;
                }
            }
            for (i, (name, ..)) in UNITS.iter().enumerate() {
                ui.selectable_value(&mut w.2, i, *name);
            }
        });
        if ui.button(tl!("Use This Size")).clicked() {
            *give = Some(json!({"width": w.0, "height": w.1}));
            ui.close();
        }
        ui.separator();
        for (name, w, h) in PAPERS {
            if crate::widgets::menu_row(ui, "", tl!(name), "", true).clicked() {
                *give = Some(json!({"width": w, "height": h}));
                ui.close();
            }
        }
    });
}

/// The part of a window screenshot under `rect` (points), as a PNG. `None` when the rectangle
/// holds no pixels of the image.
pub(crate) fn crop_png(image: &egui::ColorImage, rect: Rect, pixels_per_point: f32) -> Option<Vec<u8>> {
    let [w, h] = image.size;
    let px = |v: f32, max: usize| ((v * pixels_per_point).round().max(0.0) as usize).min(max);
    let (x0, x1) = (px(rect.min.x, w), px(rect.max.x, w));
    let (y0, y1) = (px(rect.min.y, h), px(rect.max.y, h));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for y in y0..y1 {
        let row = image.pixels.get(y * w + x0..y * w + x1)?;
        rgba.extend(row.iter().flat_map(|c: &Color32| c.to_srgba_unmultiplied()));
    }
    let img = image::RgbaImage::from_raw(u32::try_from(cw).ok()?, u32::try_from(ch).ok()?, rgba)?;
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

/// A photo of the wall on its way. True while it is taken: the room alone.
fn photo(app: &mut RustGisApp, ui: &Ui, area: Rect) -> bool {
    match std::mem::take(&mut app.layout.wall.photo) {
        Photo::None => false,
        Photo::Asked => {
            let (here, ctx) = (Picture::default(), ui.ctx().clone());
            let there = std::sync::Arc::clone(&here);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                if let Ok(mut to) = there.lock() {
                    *to = Some(image);
                }
                ctx.request_repaint();
            })));
            app.layout.wall.photo = Photo::Taken(here, area, ui.ctx().pixels_per_point(), ui.input(|i| i.time));
            true
        }
        Photo::Taken(here, area, ppp, since) => {
            let image = here.lock().ok().and_then(|mut i| i.take());
            let Some(image) = image else {
                // Bare until then; not for ever, where no picture comes.
                if ui.input(|i| i.time) - since > 4.0 {
                    app.session.notify(tl!("The photo couldn't be taken: try again"), true);
                    return false;
                }
                app.layout.wall.photo = Photo::Taken(here, area, ppp, since);
                ui.ctx().request_repaint();
                return true;
            };
            let name = app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)).map_or("Layout", |l| l.title());
            let name = format!("{name} on the wall.png");
            match crop_png(&image, area, ppp) {
                Some(png) => crate::document::save(app, &name, "png", tl!("Photo"), png),
                None => app.session.notify(tl!("The photo couldn't be taken: try again"), true),
            }
            false
        }
    }
}

/// Before the page: how it reads from here, the table, the kinds round it, the keys, and what is
/// in the hand.
pub(super) fn before(app: &mut RustGisApp, ui: &mut Ui, area: Rect, layout: &Layout, li: usize, page: Rect, s: f32) {
    if photo(app, ui, area) {
        return;
    }
    let far = distance(area, s);
    let mut said = format!(
        "{}. {}",
        said_size(layout),
        crate::i18n::fmt("You stand {far} m from the wall", &[("far", &format!("{:.1}", f64::from(far) / 1000.0))])
    );
    if app.layout.wall.reading {
        let least = least_text(far);
        let amber = Color32::from_rgb(0xE8, 0x8A, 0x1E);
        let p = ui.painter_at(area);
        let small = layout.elements.iter().filter(|e| e.visible && text_of(&e.kind).is_some_and(|t| t < least));
        let mut n = 0;
        for e in small {
            n += 1;
            let q = Rect::from_min_max(to_screen(page, s, (e.x, e.y)), to_screen(page, s, (e.x + e.w, e.y + e.h)));
            p.rect_filled(q, 0.0, amber.gamma_multiply(0.16));
            p.rect_stroke(q, 0.0, Stroke::new(1.5, amber), egui::StrokeKind::Outside);
        }
        said += ". ";
        said += &crate::i18n::fmt(
            "Text under {pt} pt is hard to read from here: {n} items",
            &[("pt", &format!("{least:.0}")), ("n", &n.to_string())],
        );
    }
    let p = ui.painter_at(area);
    if app.layout.wall.sizes {
        let wide = layout.width > layout.height;
        for (_, name, w, h) in PAGES.iter().filter(|x| x.0.starts_with('a')) {
            let (w, h) = if wide { (*h, *w) } else { (*w, *h) };
            let q = Rect::from_center_size(page.center(), vec2(w as f32, h as f32) * s);
            let line = [q.left_top(), q.right_top(), q.right_bottom(), q.left_bottom(), q.left_top()];
            p.extend(Shape::dashed_line(&line, Stroke::new(1.4, INK), 7.0, 4.0));
            p.text(q.right_bottom() - vec2(3.0, 1.0), Align2::RIGHT_BOTTOM, name, semibold(11.0), INK);
        }
    }
    table(app, ui, area, layout, li);
    // (Out of the way of what is in the hand.)
    if let Some(f) = app.layout.wall.fan.filter(|_| app.layout.wall.carry.is_none()) {
        fan(app, ui, area, layout, li, f);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.layout.wall.fan = None;
        }
    }
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(area);
    let g = p.layout_no_wrap(said, regular(11.5), t.text);
    let bg = Rect::from_min_size(pos2(area.center().x - g.size().x / 2.0 - 9.0, area.bottom() - TABLE - 22.0), g.size() + vec2(18.0, 6.0));
    p.rect_filled(bg, CornerRadius::same(9), t.ribbon.gamma_multiply(0.9));
    p.galley(bg.min + vec2(9.0, 3.0), g, t.text);
    keys(app, ui, area, layout, li);
    // What is in the hand, as large as it will be.
    let Some(c) = app.layout.wall.carry.clone() else { return };
    let (at, up) = ui.input(|i| (i.pointer.latest_pos(), !i.pointer.primary_down()));
    let clear = |q: Pos2| page.contains(q) && q.y < area.bottom() - TABLE;
    if let Some(q) = at {
        let air = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("gallery_hand")));
        let size = vec2(c.size.0 as f32, c.size.1 as f32) * s;
        let r = Rect::from_center_size(q, size.max(Vec2::splat(16.0)));
        let ink = Color32::from_rgb(0x2A, 0xA9, 0xC4);
        air.rect_filled(r, 2.0, Color32::from_white_alpha(170));
        if let Some((tex, uv)) = c.look {
            air.image(tex, r, uv, Color32::from_white_alpha(225));
        }
        air.rect_stroke(r, 2.0, Stroke::new(1.5, if clear(q) { ink } else { Color32::from_gray(130) }), egui::StrokeKind::Outside);
        air.text(r.center_bottom() + vec2(0.0, 4.0), Align2::CENTER_TOP, &c.name, semibold(11.0), INK);
        if up && clear(q) {
            put(app, li, &c, Some(to_mm(page, s, q)));
        }
    }
    if up {
        app.layout.wall.carry = None;
    }
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable as _;

    fn gallery(app: RustGisApp) -> egui_kittest::Harness<'static, RustGisApp> {
        egui_kittest::Harness::builder()
            .with_size(vec2(1470.0, 800.0))
            .with_max_steps(64)
            .with_accessibility_check(false)
            .with_context_setup(|ctx| crate::theme::install_fonts(ctx, &[], None))
            .build_ui_state(
                |ui, app: &mut RustGisApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                app,
            )
    }

    fn shot(h: &mut egui_kittest::Harness<'static, RustGisApp>, name: &str) {
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
        }
    }

    /// The page hangs at its true size: grown to A0 it is four times as wide as A4 from the same
    /// place, with what is on it; and a north arrow let go over it is put there.
    #[test]
    fn a_layout_hangs_on_the_wall_at_its_size() {
        let mut app = RustGisApp::with_sample();
        app.ui.qgis_layout = true;
        // As in the browser and on a Mac: the touch interface is there to switch to, not in use.
        app.touch = Some(|_, _| {});
        app.run("layout.new", json!({"name": "Countries"})).unwrap();
        app.run("layout.page", json!({"page": "a4", "orientation": "landscape", "scaleItems": true})).unwrap();
        app.run("layout.new", json!({"name": "Another", "page": "a2"})).unwrap();
        app.run("layout.activate", json!({"layout": 0})).unwrap();
        app.run("ui.layoutGallery", json!({"on": true})).unwrap();
        let mut h = gallery(app);
        h.run_steps(140);
        assert!(h.state().layout.wall.on && h.state().layout.wall.walk.is_none());
        let (small, s) = h.state().layout.wall.at.unwrap();
        assert!((small.width() / s - 297.0).abs() < 0.5);
        shot(&mut h, "wall-a4");
        let texts = |a: &RustGisApp| a.session.project.layouts[0].elements.iter().filter_map(|e| text_of(&e.kind)).fold(0.0, f64::max);
        let was = texts(h.state());
        let size = h.get_by_label("A0");
        size.click();
        h.run_steps(4);
        let (large, s2) = h.state().layout.wall.at.unwrap();
        assert!((large.width() / small.width() - 4.0).abs() < 0.02 && (s2 - s).abs() < 1e-3, "{small:?} {large:?}");
        assert!((texts(h.state()) / was - 4.0).abs() < 0.05);
        h.state_mut().layout.wall.sizes = true;
        h.state_mut().layout.wall.reading = true;
        h.state_mut().layout.wall.fan = Some(Fan::Arrows);
        h.run_steps(8);
        shot(&mut h, "wall-a0");
        let n = h.state().session.project.layouts[0].elements.len();
        let c = Carry {
            p: json!({"kind": "northArrow", "style": "compass", "corner": [1, 0]}),
            size: (88.0, 88.0),
            look: None,
            name: "N".into(),
        };
        put(h.state_mut(), 0, &c, Some((400.0, 300.0)));
        let l = &h.state().session.project.layouts[0];
        let e = l.elements.last().unwrap();
        assert_eq!((l.elements.len(), e.x, e.y, e.w), (n + 1, 356.0, 256.0, 88.0));
        h.state_mut().layout.wall.sizes = false;
        h.state_mut().layout.wall.fan = Some(Fan::Borders);
        h.state_mut().layout.wall.walk = Some(Walk::Page);
        h.run_steps(140);
        shot(&mut h, "wall-page");
        // In the Command Room it is the room itself.
        h.state_mut().run("ui.commandRoom", json!({"on": true})).unwrap();
        h.state_mut().layout.wall.fan = None;
        h.state_mut().layout.wall.walk = Some(Walk::Room);
        h.run_steps(140);
        shot(&mut h, "wall-room");
        h.state_mut().run("ui.layoutGallery", json!({})).unwrap();
        h.run_steps(5);
        assert!(!h.state().layout.wall.on);
    }

    /// A page given its size in the pane takes its items along, and items left in a corner of a
    /// larger one are made to fill it. Pictures of the room from afar, on another wall.
    #[test]
    fn a_page_of_any_size_holds_its_items() {
        let mut app = RustGisApp::with_sample();
        app.ui.qgis_layout = true;
        app.run("khgis.autoLayout", json!({"lang": "en"})).unwrap();
        app.run("layout.page", json!({"page": "a4", "orientation": "landscape"})).unwrap();
        app.run("ui.layoutGallery", json!({"on": true})).unwrap();
        let mut h = gallery(app);
        h.run_steps(140);
        let wide = |h: &egui_kittest::Harness<'static, RustGisApp>| {
            let l = &h.state().session.project.layouts[0];
            l.elements.iter().map(|e| e.x + e.w).fold(0.0, f64::max) / l.width
        };
        let was = wide(&h);
        // As the user had it: the paper alone.
        h.state_mut().layout.keep_items = true;
        resize(h.state_mut(), 0, json!({"page": "a0", "orientation": "landscape"}));
        assert!((wide(&h) - was / 4.0).abs() < 0.01);
        h.state_mut().run("layout.page", json!({"fitItems": true})).unwrap();
        assert!(wide(&h) > 0.9, "{}", wide(&h));
        h.state_mut().layout.keep_items = false;
        resize(h.state_mut(), 0, json!({"width": 850.0, "height": 2000.0}));
        let l = &h.state().session.project.layouts[0];
        assert_eq!((l.width, l.height), (850.0, 2000.0));
        assert!(l.elements.iter().all(|e| e.x > -1.0 && e.x + e.w < 851.0));
        h.state_mut().layout.wall.walk = Some(Walk::Room);
        h.run_steps(140);
        shot(&mut h, "wall-banner");
        resize(h.state_mut(), 0, json!({"page": "a0", "orientation": "landscape"}));
        h.state_mut().layout.wall.tone = Tone::Green;
        h.state_mut().layout.wall.frame = Frame::Wood;
        h.state_mut().layout.wall.walk = None;
        h.state_mut().layout.zoom *= 0.42;
        h.state_mut().layout.pan = vec2(120.0, 0.0);
        h.run_steps(8);
        shot(&mut h, "wall-far");
        // The banner and back: still as large as the sheet holds, and nothing cut off.
        assert!(wide(&h) > 0.9);
        assert!(h.state().session.notices.iter().all(|n| !n.text.contains("cut off")));
    }

    /// Where the view is too narrow for a row of all the keys, the last of them are in a menu.
    #[test]
    fn narrow_views_keep_every_key() {
        let mut app = RustGisApp::with_sample();
        app.ui.qgis_layout = true;
        app.run("layout.new", json!({"name": "Countries"})).unwrap();
        app.run("ui.layoutGallery", json!({"on": true})).unwrap();
        let mut h = gallery(app);
        h.set_size(vec2(1000.0, 800.0));
        h.run_steps(140);
        assert!(h.state().layout.view_area.unwrap().width() < ALL_KEYS);
        assert!(h.query_by_label("Photo").is_none());
        let bar = h.ctx.data(|d| d.get_temp::<f32>(Id::unique("gallery_keys_width"))).unwrap();
        assert!(bar < h.state().layout.view_area.unwrap().width() - 20.0, "{bar}");
        shot(&mut h, "wall-narrow");
    }

    /// The room stays bare until its picture comes, which in the browser is a frame or more later.
    #[test]
    fn the_photo_has_the_room_alone() {
        let mut app = RustGisApp::with_sample();
        app.ui.qgis_layout = true;
        app.run("layout.new", json!({"name": "Countries"})).unwrap();
        app.run("ui.layoutGallery", json!({"on": true})).unwrap();
        let mut h = gallery(app);
        h.run_steps(140);
        assert!(h.query_by_label("Photo").is_some());
        // (The harness hands a picture over at once: one that is late, as the browser's.)
        let (late, now) = (Picture::default(), h.ctx.input(|i| i.time));
        let view = h.state().layout.view_area.unwrap();
        h.state_mut().layout.wall.photo = Photo::Taken(std::sync::Arc::clone(&late), view, 1.0, now);
        h.run_steps(3);
        assert!(h.state().layout.posing());
        assert!(h.query_by_label("Photo").is_none(), "no keys in it");
        *late.lock().unwrap() = Some(std::sync::Arc::new(egui::ColorImage::filled([1470, 800], Color32::RED)));
        h.state_mut().services.download = Some(Box::new(|_, _| Ok(())));
        h.run_steps(3);
        assert!(!h.state().layout.posing() && h.query_by_label("Photo").is_some());
    }

    /// What is read from 1 m is about 19 points.
    #[test]
    fn text_is_read_by_how_far_one_stands() {
        assert!((least_text(1000.0) - 18.8).abs() < 0.2);
    }
}
