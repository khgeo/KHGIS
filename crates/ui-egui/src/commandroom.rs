//! The Command Room: the whole of KHGIS in a room at dusk. The map lies on a table of light, its
//! tools are keys set in the table's edge, the workspaces hang on the wall, and the panels stand in
//! the air as sheets of glass.
//!
//! Nothing here is a copy: the interface is laid out flat as it always is (the wall, the panels,
//! the map, the keys), then what it painted is folded into the room, a [`Region`] at a time, and
//! the pointer is unfolded on its way in ([`State::unfold`]). So every tool works on the table as
//! it does in the plain interface.

use egui::epaint::{Mesh, Primitive, Vertex, WHITE_UV};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, Ui, Vec2, pos2, vec2};
use rustgis_engine::Tool;
use rustgis_engine::geom::Coord;
use rustgis_engine::map::Camera;
use rustgis_engine::map::view::{Terrain, TerrainEncoding, TerrainSource};
use rustgis_engine::render::View;
use rustgis_engine::render::hologram::{Relief, Things, relief};
use serde_json::{Value, json};

use crate::model3d::city;
use crate::theme::{Theme, Tokens, regular};
use crate::{RightPane, RustGisApp, icons};

/// Where a pointer goes that is on nothing.
const NOWHERE: Pos2 = pos2(-10_000.0, -10_000.0);
const LIGHT: Color32 = Color32::from_rgb(0x7A, 0xEC, 0xFF);
const AMBER: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x3A);
/// The longest side of a piece of a picture folded as one: longer, its middle would be out of place.
const PIECE: f32 = 44.0;
/// The table's slope to the eye as it lies; lower with things standing on it, to see them stand.
const LOW: f32 = 0.92;
const LOWER: f32 = 0.70;
/// How high the map floats over the table, of the table's width.
const AFLOAT: f32 = 0.085;

type Matrix = [f64; 9];

/// A part of the flat interface and where it is in the room.
#[derive(Clone, Debug)]
struct Region {
    flat: Rect,
    /// Its corners in the room: from the top left, clockwise.
    quad: [Pos2; 4],
    to: Matrix,
    back: Matrix,
    /// The map's own surface, raised over the table and in relief.
    raised: Option<std::sync::Arc<Surface>>,
}

/// The table's plane before the eye, over the map as it is flat.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plane {
    map: Rect,
    /// The plane's angle to the line of sight; a quarter turn is face on, as flat.
    turn: f64,
    focal: f64,
}

impl Plane {
    fn new(map: Rect, high: f32, turn: f32) -> Plane {
        Plane { map, turn: f64::from(turn), focal: f64::from(high) * 1.7 }
    }

    /// Where a place of the flat map is, `up` points over the table; and how near, one over its
    /// distance. The map's near edge stays where it is flat.
    fn at(&self, p: Pos2, up: f32) -> (Pos2, f64) {
        let w = f64::from(self.map.width()).max(1.0);
        let x = f64::from(p.x - self.map.center().x) / w;
        let (s, t) = (f64::from(self.map.bottom() - p.y) / w, f64::from(up) / w);
        let (sin, cos) = self.turn.sin_cos();
        let z = (self.focal / w + s * cos - t * sin).max(0.02);
        let q = pos2(
            (f64::from(self.map.center().x) + self.focal * x / z) as f32,
            (f64::from(self.map.bottom()) - self.focal * (s * sin + t * cos) / z) as f32,
        );
        (q, 1.0 / z)
    }

    fn corners(&self, up: f32) -> [Pos2; 4] {
        let m = self.map;
        [m.left_top(), m.right_top(), m.right_bottom(), m.left_bottom()].map(|p| self.at(p, up).0)
    }
}

/// The map's surface: how high it floats, and its hills.
#[derive(Debug)]
struct Surface {
    plane: Plane,
    lift: f32,
    hills: Option<Hills>,
}

impl Surface {
    fn up(&self, p: Pos2) -> f32 {
        self.lift + self.hills.as_ref().map_or(0.0, |h| h.at(p))
    }

    fn at(&self, p: Pos2) -> Pos2 {
        self.plane.at(p, self.up(p)).0
    }
}

/// The ground's heights over the map as it is flat, in points.
#[derive(Clone, Debug)]
struct Hills {
    /// The map's picture, under its tabs.
    map: Rect,
    across: usize,
    down: usize,
    up: Vec<f32>,
}

impl Hills {
    /// `r` with its lowest ground at the table, so stretched that hills can be told from plains
    /// over a wide country and are as they are close by; `ground` metres to a point.
    fn new(r: &Relief, ground: f64, map: Rect) -> Option<Hills> {
        let mut low = r.metres.clone();
        low.sort_by(f32::total_cmp);
        let of = |k: f64| low.get((low.len() as f64 * k) as usize).copied().unwrap_or(0.0);
        // (A stray low or high reading isn't the ground's.)
        let (floor, top) = (of(0.01), of(0.995));
        // The sea lies flat, whatever its floor.
        let floor = if top > 0.0 { floor.max(0.0) } else { floor };
        let wide = f64::from(map.width()) * ground;
        let natural = f64::from(top - floor) / ground.max(1e-9);
        if natural < 0.05 {
            return None;
        }
        let k = (f64::from(map.width()) * 0.12 / natural).clamp(1.0, (wide / 5000.0).clamp(1.0, 25.0));
        let most = map.width() * 0.3;
        let up = r.metres.iter().map(|m| (f64::from(m - floor).max(0.0) / ground * k) as f32).map(|v| v.min(most)).collect();
        Some(Hills { map, across: r.across, down: r.down, up })
    }

    fn at(&self, p: Pos2) -> f32 {
        let map = self.map;
        let x = ((p.x - map.left()) / map.width()).clamp(0.0, 1.0) * (self.across - 1) as f32;
        let y = ((p.y - map.top()) / map.height()).clamp(0.0, 1.0) * (self.down - 1) as f32;
        let (i, j) = ((x as usize).min(self.across - 2), (y as usize).min(self.down - 2));
        let (fx, fy) = (x - i as f32, y - j as f32);
        let v = |i: usize, j: usize| self.up.get(j * self.across + i).copied().unwrap_or(0.0);
        let up = (v(i, j) * (1.0 - fx) + v(i + 1, j) * fx) * (1.0 - fy) + (v(i, j + 1) * (1.0 - fx) + v(i + 1, j + 1) * fx) * fy;
        // Down to the table's edge, where the map's own buttons and scale are.
        let edge = (p.x - map.left()).min(map.right() - p.x).min(p.y - map.top()).min(map.bottom() - p.y);
        // And level under what the map has in its corners (scale bar, compass, buttons), which would
        // be stretched up a slope else.
        let level = [
            Rect::from_min_size(map.left_bottom() - vec2(0.0, 64.0), vec2(135.0, 64.0)),
            Rect::from_min_size(map.left_top(), vec2(56.0, 60.0)),
            Rect::from_min_size(map.right_top() - vec2(48.0, 0.0), vec2(48.0, 130.0)),
            Rect::from_min_size(map.right_bottom() - vec2(44.0, 40.0), vec2(44.0, 40.0)),
        ];
        let off = level.iter().map(|r| r.distance_to_pos(p)).fold(f32::MAX, f32::min);
        up * smooth(4.0, 64.0, edge) * smooth(0.0, 50.0, off)
    }
}

fn apply(m: &Matrix, p: Pos2) -> Pos2 {
    let (x, y) = (f64::from(p.x), f64::from(p.y));
    let w = m[6] * x + m[7] * y + m[8];
    let w = if w.abs() < 1e-9 { 1e-9 } else { w };
    pos2(((m[0] * x + m[1] * y + m[2]) / w) as f32, ((m[3] * x + m[4] * y + m[5]) / w) as f32)
}

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| (0..3).map(|k| a[i / 3 * 3 + k] * b[k * 3 + i % 3]).sum())
}

fn inverse(m: &Matrix) -> Option<Matrix> {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
    let det = m[0] * c(4, 5, 7, 8) - m[1] * c(3, 5, 6, 8) + m[2] * c(3, 4, 6, 7);
    if det.abs() < 1e-12 {
        return None;
    }
    let adj = [
        c(4, 5, 7, 8),
        -c(1, 2, 7, 8),
        c(1, 2, 4, 5),
        -c(3, 5, 6, 8),
        c(0, 2, 6, 8),
        -c(0, 2, 3, 5),
        c(3, 4, 6, 7),
        -c(0, 1, 6, 7),
        c(0, 1, 3, 4),
    ];
    Some(adj.map(|v| v / det))
}

impl Region {
    /// `flat` folded so that its corners are at `quad`.
    fn new(flat: Rect, quad: [Pos2; 4]) -> Option<Region> {
        if flat.width() < 2.0 || flat.height() < 2.0 {
            return None;
        }
        // The unit square to the four corners (Heckbert), after the rectangle to the unit square.
        let [a, b, c, d] = quad.map(|p| (f64::from(p.x), f64::from(p.y)));
        let (sx, sy) = (a.0 - b.0 + c.0 - d.0, a.1 - b.1 + c.1 - d.1);
        let ((dx1, dy1), (dx2, dy2)) = ((b.0 - c.0, b.1 - c.1), (d.0 - c.0, d.1 - c.1));
        let den = dx1 * dy2 - dx2 * dy1;
        if den.abs() < 1e-9 {
            return None;
        }
        let (g, h) = ((sx * dy2 - dx2 * sy) / den, (dx1 * sy - sx * dy1) / den);
        let unit = [b.0 - a.0 + g * b.0, d.0 - a.0 + h * d.0, a.0, b.1 - a.1 + g * b.1, d.1 - a.1 + h * d.1, a.1, g, h, 1.0];
        let (w, t) = (f64::from(flat.width()), f64::from(flat.height()));
        let to = times(&unit, &[1.0 / w, 0.0, -f64::from(flat.min.x) / w, 0.0, 1.0 / t, -f64::from(flat.min.y) / t, 0.0, 0.0, 1.0]);
        Some(Region { flat, quad, to, back: inverse(&to)?, raised: None })
    }

    /// The map on `s`.
    fn on(s: Surface) -> Option<Region> {
        let r = Region::new(s.plane.map, s.plane.corners(s.lift))?;
        Some(Region { raised: Some(std::sync::Arc::new(s)), ..r })
    }

    fn at(&self, p: Pos2) -> Pos2 {
        match &self.raised {
            Some(s) => s.at(p),
            None => apply(&self.to, p),
        }
    }

    /// The place of the flat interface that is at `p` in the room.
    fn from(&self, p: Pos2) -> Pos2 {
        let mut q = apply(&self.back, p);
        if self.raised.as_ref().is_some_and(|s| s.hills.is_some()) {
            // Up a hill, the ground under the pointer is nearer than the plain's.
            for _ in 0..8 {
                let off = self.at(q) - apply(&self.to, q);
                q = apply(&self.back, p - off);
            }
        }
        q
    }

    fn holds(&self, p: Pos2) -> bool {
        (0..4).all(|i| {
            let (a, b) = (self.quad[i], self.quad[(i + 1) % 4]);
            (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) >= 0.0
        })
    }

    /// Points round it, `more` outside it, its corners cut.
    fn outline(&self, more: f32, cut: f32) -> Vec<Pos2> {
        let r = self.flat.expand(more);
        [
            (r.left_top(), vec2(0.0, cut), vec2(cut, 0.0)),
            (r.right_top(), vec2(-cut, 0.0), vec2(0.0, cut)),
            (r.right_bottom(), vec2(0.0, -cut), vec2(-cut, 0.0)),
            (r.left_bottom(), vec2(cut, 0.0), vec2(0.0, -cut)),
        ]
        .iter()
        .flat_map(|(p, a, b)| [self.at(*p + *a), self.at(*p + *b)])
        .collect()
    }
}

/// Who has the pointer while a button is down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// A window or a menu, over the room.
    Over,
    Region(usize),
    Nothing,
}

pub struct State {
    pub(crate) on: bool,
    /// How far the table is raised to the eye: 0 lies as a desk, 1 stands upright.
    raised: f32,
    left: bool,
    right: bool,
    last_right: Option<RightPane>,
    regions: Vec<Region>,
    held: Option<Held>,
    down: u32,
    /// How far the pointer was moved by unfolding it, last.
    moved: Vec2,
    /// Menus and tips put back by where they were opened.
    shifted: Vec<(egui::LayerId, Vec2)>,
    room: Option<([usize; 2], TextureHandle)>,
    /// Hills, buildings and 3D models stand up from the map.
    solid: bool,
    /// The map floats over the table.
    afloat: bool,
    /// The tilted map that was drawn flat, last.
    laid: Option<u64>,
    /// What stands on the map, and for what it was gathered.
    things: Option<(Gathered, Things)>,
    shot: Option<Shot>,
    /// When the view last changed.
    stirred: f64,
}

/// What the things standing on a map were gathered for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gathered {
    map: u64,
    revision: u64,
    center: Coord,
    res: f64,
    size: Vec2,
}

/// The things standing on the map, painted; and for what.
struct Shot {
    of: (Gathered, f64, Plane, f32, u64, bool),
    rect: Rect,
    things: TextureHandle,
    shade: Option<TextureHandle>,
    /// How long it took, in seconds: painted finely, and coarsely.
    took: [f64; 2],
}

impl Default for State {
    fn default() -> Self {
        State {
            on: false,
            raised: 0.0,
            left: true,
            right: false,
            last_right: None,
            regions: Vec::new(),
            held: None,
            down: 0,
            moved: Vec2::ZERO,
            shifted: Vec::new(),
            room: None,
            solid: true,
            afloat: false,
            laid: None,
            things: None,
            shot: None,
            stirred: 0.0,
        }
    }
}

impl State {
    /// Where a pointer at `p` in the room is on the flat interface, and who has it.
    fn find(&self, p: Pos2) -> (Pos2, Held) {
        if let Some(i) = self.regions.iter().rposition(|r| r.holds(p)) {
            return (self.regions[i].from(p), Held::Region(i));
        }
        // On a wall or the floor, where flat there is a panel; else on what isn't folded.
        if self.regions.iter().any(|r| r.flat.contains(p)) { (NOWHERE, Held::Nothing) } else { (p, Held::Over) }
    }

    /// Unfolds the pointer's places in what came in since the last frame. Called by each shell
    /// before egui reads it.
    pub fn unfold(&mut self, ctx: &egui::Context, events: &mut [egui::Event]) {
        if !self.on || self.regions.is_empty() {
            return;
        }
        for e in events {
            let p = match e {
                egui::Event::PointerMoved(p) => p,
                egui::Event::PointerButton { pos, .. } | egui::Event::Touch { pos, .. } => pos,
                _ => continue,
            };
            let raw = *p;
            let over = ctx.memory(|m| m.layer_id_at(raw)).is_some_and(|l| l.order >= egui::Order::Middle);
            let (at, who) = match self.held {
                // Held on to: a drag off the table's edge goes on along its plane.
                Some(Held::Region(i)) => match self.regions.get(i) {
                    Some(r) => (r.from(raw), Held::Region(i)),
                    None => (raw, Held::Over),
                },
                Some(Held::Over) => (raw, Held::Over),
                Some(Held::Nothing) => (NOWHERE, Held::Nothing),
                None if over => (raw, Held::Over),
                None => self.find(raw),
            };
            *p = at;
            self.moved = if matches!(who, Held::Region(_)) { raw - at } else { Vec2::ZERO };
            if let egui::Event::PointerButton { pressed, .. } = e {
                self.down = if *pressed { self.down + 1 } else { self.down.saturating_sub(1) };
                self.held = (self.down > 0).then_some(self.held.unwrap_or(who));
            }
        }
    }
}

/// `ui.commandRoom {"on"}`: into the room, or back out of it.
pub(crate) fn switch(app: &mut RustGisApp, p: &Value) -> Result<Value, String> {
    let on = p.get("on").and_then(Value::as_bool).unwrap_or(!app.command_room.on);
    if on && app.chrome.is_some() {
        return Err(tl!("The Command Room needs a larger window: open KHGIS on a computer.").into());
    }
    app.map.invalidate();
    let st = &mut app.command_room;
    st.on = on;
    (st.held, st.down, st.moved) = (None, 0, Vec2::ZERO);
    st.regions.clear();
    st.last_right = app.ui.right;
    // Drawn by the processor, so that the map can be folded with the rest.
    app.map.drop_gpu();
    app.map.invalidate();
    app.applied_theme = None;
    if let Some(save) = &app.services.save_pref {
        save("command_room", if on { "on" } else { "off" });
    }
    Ok(json!({"on": on}))
}

/// The room's colours: glass, lit from within.
pub(crate) fn theme(base: Theme) -> Theme {
    let glass = |r: u8, g: u8, b: u8, a: u8| Color32::from_rgba_unmultiplied(r, g, b, a);
    let c = Color32::from_rgb;
    let tokens = Tokens {
        dark: true,
        header: glass(6, 20, 27, 170),
        tab_strip: glass(8, 28, 37, 150),
        canvas: glass(4, 16, 22, 150),
        pane: glass(7, 25, 33, 205),
        pane_header: glass(20, 62, 76, 120),
        border: c(0x1F, 0x4A, 0x57),
        border_strong: c(0x33, 0x77, 0x88),
        text: c(0xEC, 0xFB, 0xFF),
        text_dim: c(0xA5, 0xC9, 0xD3),
        text_disabled: c(0x5B, 0x7C, 0x86),
        icon: c(0xB4, 0xF1, 0xFB),
        hover: c(0x14, 0x45, 0x54),
        pressed: c(0x1A, 0x58, 0x69),
        checked: c(0x12, 0x4B, 0x5C),
        accent: c(0x5F, 0xDF, 0xF2),
        accent_text: c(0x9B, 0xEE, 0xFA),
        on_accent: c(0x04, 0x1C, 0x24),
        input: c(0x06, 0x1D, 0x26),
        input_border: c(0x2B, 0x66, 0x76),
        group_label: c(0x8F, 0xC9, 0xD6),
        status_bar: glass(6, 20, 27, 170),
        selection: c(0x15, 0x5B, 0x6E),
        menu: c(0x0A, 0x25, 0x30),
        control: c(0x14, 0x3E, 0x4C),
        ..Tokens::dark()
    };
    Theme { name: base.name, dark: true, tokens, metrics: base.metrics, notes: Vec::new() }
}

/// The room, drawn; the interface folded into it.
pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let (ctx, whole, layer) = (ui.ctx().clone(), ui.max_rect(), ui.layer_id());
    let t = Tokens::get(&ctx);
    let start = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    // A pane opened from a menu or a tool comes into the room.
    if app.ui.right != app.command_room.last_right {
        app.command_room.last_right = app.ui.right;
        app.command_room.right = app.ui.right.is_some();
    }

    // ---- the interface, flat
    if app.ui.titlebar.is_some() {
        crate::chrome::header(app, ui);
    }
    if app.session.active_layout.is_some() {
        crate::qgislayout::menu_bar(app, ui);
        crate::qgislayout::toolbars(app, ui);
    } else {
        crate::qgisui::menu_bar(app, ui);
    }
    let bare = egui::Frame::NONE;
    let wall = egui::Panel::top("command_wall").exact_size(78.0).show_separator_line(false).frame(bare).show(ui, |ui| on_the_wall(app, ui));
    let sides = [app.command_room.left, app.command_room.right];
    let docks = crate::qgisdock::show_sides(app, ui, egui::Frame::NONE.fill(t.pane), &t, sides);
    app.ui.pane_rects = docks;
    crate::table::show(app, ui);
    crate::timebar::show(app, ui);
    crate::motionstudio::timeline(app, ui);
    crate::rssignal::show(app, ui);
    // (A document, a table, a tool with a tab of its own.)
    let page = app.ui.doc_tabs.active.is_some() || app.mb.shown() || app.ws.catalog_view || app.ws.explode.open;
    // A layout hangs on the wall of the gallery, its own table before it.
    let gallery = app.session.active_layout.is_some() && !page && crate::layoutview::wall::wanted(app);
    let desk = (!gallery).then(|| {
        egui::Panel::bottom("command_desk").exact_size(76.0).show_separator_line(false).frame(bare).show(ui, |ui| on_the_desk(app, ui))
    });
    let mut map = ui.available_rect_before_wrap();
    // Room about the table where no panel stands beside it.
    let aside = |d: &Option<Rect>| match d {
        _ if gallery => 0,
        Some(_) => 12,
        None => 30,
    };
    let margin = egui::Margin { left: aside(&docks[0]), right: aside(&docks[1]), top: 0, bottom: 0 };
    let upright = app.session.active_layout.is_some() || page;
    let solid = app.command_room.solid && !upright && crate::mapviews::slots(app).is_empty() && !app.session.map().projection.is_globe();
    let tilted = lie_down(app, solid);
    app.session.map_mut().view.ground_only = solid;
    egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(margin)).show(ui, |ui| {
        map = ui.max_rect();
        if !gallery {
            ui.painter().rect_filled(map, 0.0, t.canvas);
        }
        crate::qgisui::swap_staged(app);
        crate::mapview::show(app, ui);
        crate::qgisui::swap_staged(app);
    });

    // (Each: a click on a tab may have shown another.)
    for m in &mut app.session.project.maps {
        m.view.ground_only = false;
    }

    // ---- where each part is in the room
    let hills = if solid { hills(app, &ctx, map, on_show(app, map)) } else { None };
    let st = &mut app.command_room;
    // A page or a table is worked on upright.
    let raised = ctx.animate_value_with_time(egui::Id::unique("command_raise"), if upright { 1.0 } else { st.raised }, 0.35);
    // (The gallery's view may be too small to hang anything in.)
    let gallery = gallery && app.layout.wall.on;
    let desk_rect = desk.map_or(Rect::from_min_max(map.left_bottom(), map.right_bottom()), |d| d.response.rect);
    let low = ctx.animate_value_with_time(egui::Id::unique("command_low"), if solid { LOWER } else { LOW }, 0.35);
    let plane = Plane::new(map, whole.height(), low + (std::f32::consts::FRAC_PI_2 - low) * raised);
    let lift =
        ctx.animate_value_with_time(egui::Id::unique("command_lift"), if st.afloat && solid { map.width() * AFLOAT } else { 0.0 }, 0.5);
    let table = Region::new(map, plane.corners(0.0));
    let sheet = if gallery {
        Region::new(map, [map.left_top(), map.right_top(), map.right_bottom(), map.left_bottom()])
    } else {
        Region::on(Surface { plane, lift, hills })
    };
    let wall_rect = wall.response.rect;
    let (cx, wide) = (wall_rect.center().x, wall_rect.width() * 0.5);
    let hang = |k: f32, y: f32| pos2(cx + wide * k, y);
    let regions = [
        Region::new(wall_rect, {
            let (top, end) = (wall_rect.top() + 4.0, wall_rect.bottom() - 4.0);
            [hang(-0.955, top + 1.0), hang(0.955, top + 1.0), hang(0.935, end), hang(-0.935, end)]
        }),
        docks[0].and_then(|r| {
            // Turned a little to the table, its near edge as it is.
            let (w, h) = (r.width(), r.height());
            let near = r.left() + 5.0;
            let far = r.left() + w * 0.955;
            Region::new(
                r,
                [
                    pos2(near, r.top() + 2.0),
                    pos2(far, r.top() + h * 0.035),
                    pos2(far, r.bottom() - h * 0.045),
                    pos2(near, r.bottom() - 6.0),
                ],
            )
        }),
        docks[1].and_then(|r| {
            let (w, h) = (r.width(), r.height());
            let near = r.right() - 5.0;
            let far = r.right() - w * 0.955;
            Region::new(
                r,
                [
                    pos2(far, r.top() + h * 0.035),
                    pos2(near, r.top() + 2.0),
                    pos2(near, r.bottom() - 6.0),
                    pos2(far, r.bottom() - h * 0.045),
                ],
            )
        }),
        sheet.clone(),
        {
            let r = desk_rect;
            Region::new(
                r,
                [
                    pos2(r.left(), r.top() + 6.0),
                    pos2(r.right(), r.top() + 6.0),
                    pos2(r.right() - 16.0, r.bottom() - 8.0),
                    pos2(r.left() + 16.0, r.bottom() - 8.0),
                ],
            )
        },
    ];
    let glass: Vec<Region> = regions[1..3].iter().flatten().cloned().collect();
    st.regions = regions.into_iter().flatten().collect();

    // ---- folded
    let flat = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    let ppp = ctx.pixels_per_point();
    let folded = fold(ctx.tessellate(flat.all_entries().cloned().collect(), ppp), &app.command_room.regions);
    // What the window had before, then the room over it.
    ctx.graphics_mut(|g| g.entry(layer).clone_from(&start));
    let p = ctx.layer_painter(layer).with_clip_rect(whole);
    let back = picture(&ctx, &mut app.command_room.room, whole, ppp);
    p.image(back, whole, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    if gallery {
        crate::layoutview::wall::scene(app, &p, whole);
        // The keys are read on a pale wall.
        p.rect_filled(
            Rect::from_min_max(pos2(whole.left(), wall_rect.top()), pos2(whole.right(), wall_rect.bottom())),
            0.0,
            Color32::from_rgba_unmultiplied(8, 26, 34, 190),
        );
    } else if let Some(m) = &table {
        table_of_light(&p, m, desk_rect);
        if lift > 1.0 {
            under(&p, m, lift / (map.width() * AFLOAT));
            hang_up(&p, plane, lift, 0..2);
        }
    }
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for (clip, shape) in folded {
            list.add(clip.unwrap_or(whole), shape);
        }
    });
    if let Some(m) = table.as_ref().filter(|_| lift <= 1.0 && !gallery) {
        rays(&p, m, raised);
    }
    if let Some(s) = sheet.as_ref().and_then(|s| s.raised.clone()) {
        if lift > 1.0 {
            hang_up(&p, plane, lift, 2..4);
            lit(&p, plane.corners(lift).to_vec(), 0.9);
        }
        if solid {
            // Between the panels, under the wall's keys.
            let clear = Rect::from_min_max(
                pos2(docks[0].map_or(whole.left(), |d| d.right() - 6.0), wall_rect.bottom() - 4.0),
                pos2(docks[1].map_or(whole.right(), |d| d.left() + 6.0), map.bottom() + 6.0),
            );
            standing(app, &ctx, &p, &s, clear);
        }
    }
    for g in &glass {
        lit(&p, g.outline(1.0, 12.0), 0.9);
        trim(&p, g);
    }
    if let Some(was) = tilted {
        tilt_again(app, was);
    }
    // Work with its Cancel, as the status bar has it.
    if crate::chrome::background_busy(app) {
        let at = pos2(whole.center().x, wall_rect.bottom() + 6.0);
        egui::Area::new(egui::Id::unique("command_work")).order(egui::Order::Middle).pivot(egui::Align2::CENTER_TOP).fixed_pos(at).show(
            &ctx,
            |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| ui.horizontal(|ui| crate::chrome::background_status(app, ui)));
            },
        );
    }
    shift_menus(app, &ctx, whole);
}

/// The map laid flat on the table while it is drawn there; its id and how it is tilted otherwise,
/// for [`tilt_again`], so that the project's own view stays as it is.
fn lie_down(app: &mut RustGisApp, flat: bool) -> Option<(u64, f64, bool)> {
    let m = app.session.map_mut();
    let was = (m.instance_id(), m.camera.pitch, m.view.first_person);
    let tilted = flat && (was.1 != 0.0 || was.2);
    if tilted {
        m.camera.pitch = 0.0;
        m.view.first_person = false;
    }
    let now = tilted.then_some(was.0);
    if app.command_room.laid != now {
        app.command_room.laid = now;
        app.map.invalidate();
    }
    tilted.then_some(was)
}

/// A map drawn flat, tilted as it was.
fn tilt_again(app: &mut RustGisApp, (id, pitch, walking): (u64, f64, bool)) {
    if let Some(m) = app.session.project.maps.iter_mut().find(|m| m.instance_id() == id) {
        m.camera.pitch = pitch;
        m.view.first_person = walking;
    }
}

/// Where the map's picture is, of the part of the window it has: under its tabs.
fn on_show(app: &RustGisApp, map: Rect) -> Rect {
    app.map.picture_rect().map(|r| r.intersect(map)).filter(|r| r.width() > 10.0 && r.height() > 10.0).unwrap_or(map)
}

/// The hills under the map, while it shows enough ground for them.
fn hills(app: &mut RustGisApp, ctx: &egui::Context, map: Rect, seen: Rect) -> Option<Hills> {
    let m = app.session.map_mut();
    let ground = m.ground_res();
    let wide = f64::from(map.width()) * ground;
    // Close by, elevation tiles are coarser than what is seen; a DEM of the map's own isn't.
    if !(wide > 900.0 || m.view.terrain.is_some()) || wide > 9e6 {
        return None;
    }
    let from = Terrain {
        source: TerrainSource::Tiles { url: crate::mapview::TERRAIN_TILES.into(), encoding: TerrainEncoding::Terrarium },
        exaggeration: 1.0,
        block: None,
        water: None,
    };
    let across = 110usize;
    let down = ((across as f32 * seen.height() / seen.width().max(1.0)) as usize).clamp(8, 160);
    let cam = m.camera;
    let r = relief(m, &cam, (f64::from(seen.width()), f64::from(seen.height())), (across, down), from)?;
    if r.pending {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    Hills::new(&r, ground, seen)
}

/// The buildings and 3D models, standing on the map; painted again when the view has changed.
fn standing(app: &mut RustGisApp, ctx: &egui::Context, p: &egui::Painter, s: &std::sync::Arc<Surface>, clear: Rect) {
    let map = on_show(app, s.plane.map);
    let now = ctx.input(|i| i.time);
    let (revision, id) = (app.session.revision, app.session.map().instance_id());
    let cam = app.session.map().camera;
    let want = Gathered { map: id, revision, center: cam.center, res: cam.res, size: map.size() };
    let st = &mut app.command_room;
    // Gathered with some to spare all round, so that a pan doesn't gather each frame.
    let near = |g: &Gathered| {
        let off = (g.center.x - want.center.x).abs().max((g.center.y - want.center.y).abs());
        (g.map, g.revision, g.size) == (want.map, want.revision, want.size)
            && g.res == want.res
            && off < want.res * f64::from(map.height()) * 0.25
    };
    if st.things.as_ref().is_none_or(|t| !near(&t.0)) {
        let view = View {
            width: f64::from(map.width()),
            height: f64::from(map.height()),
            pixels_per_point: 1.0,
            camera: Camera { pitch: 0.0, ..cam },
            sky: false,
        };
        let things = Things::of(app.session.map_mut(), &view);
        app.command_room.things = Some((want, things));
    }
    let st = &mut app.command_room;
    let Some((_, things)) = st.things.as_ref().filter(|t| !t.1.is_empty()) else {
        st.shot = None;
        return;
    };
    // (Hills by what they add up to: they settle as their tiles come.)
    let rough = s.hills.as_ref().map_or(0, |h| h.up.iter().map(|v| f64::from(*v)).sum::<f64>().to_bits());
    let of = |fine: bool| (want, cam.bearing, s.plane, s.lift, rough, fine);
    if st.shot.as_ref().is_none_or(|h| h.of != of(h.of.5) || h.rect != clear) {
        st.stirred = now;
    }
    // While it moves, a heavy scene is painted coarser and without shadows.
    let took = st.shot.as_ref().map_or([0.0; 2], |h| h.took);
    let settled = now - st.stirred > 0.2;
    let fine = settled || took[0] < 0.03;
    // Heavier still, a pan moves the picture there is until it settles.
    let slid = st.shot.as_ref().filter(|h| {
        let (g, bearing, plane, lift, ..) = h.of;
        !settled
            && took[0].max(took[1]) > 0.05
            && h.rect == clear
            && (g.res, bearing, plane, lift) == (want.res, cam.bearing, s.plane, s.lift)
            && g != want
    });
    let slid = slid.map(|h| h.of.0.center);
    if slid.is_none() && st.shot.as_ref().is_none_or(|h| h.of != of(fine) || h.rect != clear) {
        let began = web_time::Instant::now();
        let k = if fine { ctx.pixels_per_point().clamp(1.0, 1.6) } else { 0.5 };
        let size = ((clear.width() * k) as u32, (clear.height() * k) as u32);
        let (w, h) = (f64::from(map.width()), f64::from(map.height()));
        let to = |c: Coord| {
            let (x, y) = cam.to_screen(c, w, h);
            map.min + vec2(x as f32, y as f32)
        };
        let ground = app.session.map().ground_res().max(1e-9);
        let on = |c: Coord| map.contains(to(c));
        let eye = |c: Coord, z: f64, lean: f64| {
            let q = to(c) + vec2(1.0, 0.62) * (lean * z / ground) as f32;
            let up = s.up(q) + ((1.0 - lean) * z / ground) as f32;
            let (at, near) = s.plane.at(q, up);
            let at = (at - clear.min) * k;
            (at.x.is_finite() && at.y.is_finite()).then_some((at.x, at.y, near))
        };
        let picture = |lean: f64| things.picture(size, on, &|c, z| eye(c, z, lean));
        let load = |name: &str, pm: rustgis_engine::render::Pixmap| {
            let c = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            ctx.load_texture(name, c, egui::TextureOptions::LINEAR)
        };
        let Some(drawn) = picture(0.0) else { return };
        // Their shadows: the same things laid down away from the light.
        let shade = fine.then(|| picture(1.0)).flatten().map(|mut pm| {
            for q in pm.data_mut().as_chunks_mut::<4>().0 {
                *q = [0, 0, 0, (u16::from(q[3]) * 96 / 255) as u8];
            }
            load("command_shade", pm)
        });
        st.shot = Some(Shot {
            of: of(fine),
            rect: clear,
            things: load("command_things", drawn),
            shade,
            took: if fine { [began.elapsed().as_secs_f64(), took[1]] } else { [took[0], began.elapsed().as_secs_f64()] },
        });
    }
    if !settled {
        ctx.request_repaint_after(std::time::Duration::from_millis(210));
    }
    if let Some(h) = &st.shot {
        let by = slid.map_or(Vec2::ZERO, |c| {
            let (x, y) = cam.to_screen(c, f64::from(map.width()), f64::from(map.height()));
            let q = map.min + vec2(x as f32, y as f32);
            s.plane.at(q, s.lift).0 - s.plane.at(map.center(), s.lift).0
        });
        let p = &p.with_clip_rect(clear);
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        // A shadow falls on the map alone.
        if let Some(d) = &h.shade {
            let quad = s.plane.corners(s.lift);
            let mut m = Mesh::with_texture(d.id());
            m.vertices.extend(quad.map(|q| Vertex {
                pos: q,
                uv: ((q - by - h.rect.min) / h.rect.size()).to_pos2(),
                color: Color32::WHITE,
            }));
            m.indices.extend([0, 1, 2, 0, 2, 3]);
            p.add(Shape::mesh(m));
        }
        p.image(h.things.id(), h.rect.translate(by), whole, Color32::WHITE);
    }
}

/// The table under a map that floats: dark glass with a grid, and the map's shadow.
fn under(p: &egui::Painter, m: &Region, k: f32) {
    let r = m.flat;
    p.add(Shape::convex_polygon(m.quad.to_vec(), Color32::from_rgba_unmultiplied(6, 26, 34, (230.0 * k) as u8), Stroke::NONE));
    let ink = Stroke::new(1.0, LIGHT.gamma_multiply(0.28 * k));
    let gap = r.width() / 14.0;
    for i in 1..14 {
        let x = r.left() + gap * i as f32;
        p.line_segment([m.at(pos2(x, r.top())), m.at(pos2(x, r.bottom()))], ink);
    }
    for i in 1..(r.height() / gap) as usize + 1 {
        let y = r.bottom() - gap * i as f32;
        if y > r.top() {
            p.line_segment([m.at(pos2(r.left(), y)), m.at(pos2(r.right(), y))], ink);
        }
    }
    for (more, a) in [(0.0, 60u8), (14.0, 60), (30.0, 60)] {
        let q = r.shrink(more + 6.0);
        let dark = [q.left_top(), q.right_top(), q.right_bottom(), q.left_bottom()].map(|c| m.at(c)).to_vec();
        p.add(Shape::convex_polygon(dark, Color32::from_black_alpha((f32::from(a) * k) as u8), Stroke::NONE));
    }
}

/// Lines of light from the table's corners up to the floating map's.
fn hang_up(p: &egui::Painter, plane: Plane, lift: f32, which: std::ops::Range<usize>) {
    let (low, high) = (plane.corners(0.0), plane.corners(lift));
    for (a, b) in low.iter().zip(&high).skip(which.start).take(which.len()) {
        for (wide, much) in [(5.0, 0.12), (1.2, 0.8)] {
            p.line_segment([*a, *b], Stroke::new(wide, LIGHT.gamma_multiply(much)));
        }
    }
}

// ------------------------------------------------------------------------------ folding

#[derive(Clone, Copy)]
struct Point {
    p: Pos2,
    uv: Pos2,
    c: Color32,
}

fn between(a: &Point, b: &Point, k: f32) -> Point {
    Point { p: a.p + (b.p - a.p) * k, uv: a.uv + (b.uv - a.uv) * k, c: a.c.lerp_to_gamma(b.c, k) }
}

/// The part of a shape inside `r`.
fn cut(mut shape: Vec<Point>, r: Rect) -> Vec<Point> {
    // How far inside each side a point is.
    let sides: [&dyn Fn(Pos2) -> f32; 4] = [&|p| p.x - r.min.x, &|p| r.max.x - p.x, &|p| p.y - r.min.y, &|p| r.max.y - p.y];
    for inside in sides {
        let mut out = Vec::with_capacity(shape.len() + 1);
        for (i, a) in shape.iter().enumerate() {
            let b = &shape[(i + 1) % shape.len()];
            let (da, db) = (inside(a.p), inside(b.p));
            if da >= 0.0 {
                out.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                out.push(between(a, b, da / (da - db)));
            }
        }
        shape = out;
        if shape.is_empty() {
            break;
        }
    }
    shape
}

/// Adds a triangle folded by `r`, a picture's in pieces small enough to look right.
/// With `still`, its pieces stay where they are flat, for [`over_hills`].
fn lay(r: &Region, t: [Point; 3], out: &mut Mesh, deep: u8, still: bool) {
    let picture = t[0].uv != t[1].uv || t[0].uv != t[2].uv;
    if picture && deep < 20 {
        let long = |i: usize| (t[i].p - t[(i + 1) % 3].p).length_sq();
        let i = (0..3).max_by(|a, b| long(*a).total_cmp(&long(*b))).unwrap_or(0);
        // Over hills, in pieces that follow them.
        let piece = if r.raised.as_ref().is_some_and(|s| s.hills.is_some()) { 12.0 } else { PIECE };
        if long(i) > piece * piece {
            let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
            let m = between(&a, &b, 0.5);
            lay(r, [a, m, c], out, deep + 1, still);
            lay(r, [m, b, c], out, deep + 1, still);
            return;
        }
    }
    let n = out.vertices.len() as u32;
    out.vertices.extend(t.map(|v| Vertex { pos: if still { v.p } else { r.at(v.p) }, uv: v.uv, color: v.c }));
    out.indices.extend([n, n + 1, n + 2]);
}

/// The pieces of a picture from `from` on, laid over hills: the far ones first, so that a near hill
/// hides what is behind it, and each lit by the way it faces.
fn over_hills(s: &Surface, m: &mut Mesh, from: usize) {
    let mut pieces: Vec<[Vertex; 3]> = m.vertices.split_off(from).as_chunks::<3>().0.to_vec();
    m.indices.truncate(m.indices.len().saturating_sub(pieces.len() * 3));
    pieces.sort_by_cached_key(|t| (t.iter().map(|v| v.pos.y).sum::<f32>() * 16.0) as i64);
    for t in pieces {
        let n = m.vertices.len() as u32;
        m.vertices.extend(t.map(|v| {
            let q = v.pos;
            let up = |d: Vec2| s.up(q + d);
            // Lit from the upper left.
            let slope = (up(vec2(5.0, 0.0)) - up(vec2(-5.0, 0.0)) + up(vec2(0.0, 5.0)) - up(vec2(0.0, -5.0))) / 10.0;
            let k = (1.0 - slope.max(0.0) * 0.55).clamp(0.5, 1.0);
            let [red, green, blue, a] = v.color.to_array();
            let dim = |c: u8| (f32::from(c) * k) as u8;
            Vertex { pos: s.at(q), color: Color32::from_rgba_premultiplied(dim(red), dim(green), dim(blue), a), ..v }
        }));
        m.indices.extend([n, n + 1, n + 2]);
    }
}

/// What was painted flat, folded into the room; with its own clip where it stays as it was.
fn fold(flat: Vec<egui::ClippedPrimitive>, regions: &[Region]) -> Vec<(Option<Rect>, Shape)> {
    let mut out: Vec<(Option<Rect>, Shape)> = Vec::new();
    let mut now = Mesh::default();
    // The map's tabs, before the hills behind them.
    let mut tabs: Vec<Mesh> = Vec::new();
    for p in flat {
        let Primitive::Mesh(m) = p.primitive else { continue };
        let clip = p.clip_rect;
        let mut still = Mesh::with_texture(m.texture_id);
        if now.texture_id != m.texture_id && !now.is_empty() {
            out.push((None, Shape::mesh(std::mem::take(&mut now))));
        }
        now.texture_id = m.texture_id;
        // Most of what is painted is within one part.
        let one = regions.iter().position(|r| r.flat.expand(0.5).contains_rect(clip));
        for i in m.indices.as_chunks::<3>().0 {
            let corner = |k: usize| i.get(k).and_then(|i| m.vertices.get(*i as usize)).map(|v| Point { p: v.pos, uv: v.uv, c: v.color });
            let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else { continue };
            let mid = pos2((a.p.x + b.p.x + c.p.x) / 3.0, (a.p.y + b.p.y + c.p.y) / 3.0);
            let Some(r) = one.or_else(|| regions.iter().position(|r| r.flat.contains(clip.clamp(mid)))).and_then(|i| regions.get(i)) else {
                let n = still.vertices.len() as u32;
                still.vertices.extend([a, b, c].map(|v| Vertex { pos: v.p, uv: v.uv, color: v.c }));
                still.indices.extend([n, n + 1, n + 2]);
                continue;
            };
            let round = Rect::from_points(&[a.p, b.p, c.p]);
            if r.raised.as_ref().and_then(|s| s.hills.as_ref()).is_some_and(|h| mid.y < h.map.top()) {
                if tabs.last().is_none_or(|t| t.texture_id != m.texture_id) {
                    tabs.push(Mesh::with_texture(m.texture_id));
                }
                let shape = cut(vec![a, b, c], clip);
                if let Some(out) = tabs.last_mut() {
                    for k in 1..shape.len().saturating_sub(1) {
                        lay(r, [shape[0], shape[k], shape[k + 1]], out, 0, false);
                    }
                }
                continue;
            }
            let from = now.vertices.len();
            let hills = r.raised.as_ref().filter(|s| s.hills.is_some() && round.area() > 4000.0 && a.uv != b.uv);
            let high = hills.is_some();
            if clip.contains_rect(round) {
                lay(r, [a, b, c], &mut now, 0, high);
            } else if clip.intersects(round) {
                let shape = cut(vec![a, b, c], clip);
                for k in 1..shape.len().saturating_sub(1) {
                    lay(r, [shape[0], shape[k], shape[k + 1]], &mut now, 0, high);
                }
            }
            if let Some(s) = hills {
                over_hills(s, &mut now, from);
            }
        }
        if !still.is_empty() {
            if !now.is_empty() {
                let next = Mesh::with_texture(m.texture_id);
                out.push((None, Shape::mesh(std::mem::replace(&mut now, next))));
            }
            out.push((Some(clip), Shape::mesh(still)));
        }
    }
    if !now.is_empty() {
        out.push((None, Shape::mesh(now)));
    }
    out.extend(tabs.into_iter().map(|m| (None, Shape::mesh(m))));
    out
}

/// Menus and tips open where the flat interface has them: moved to where they were asked for.
fn shift_menus(app: &mut RustGisApp, ctx: &egui::Context, whole: Rect) {
    let seen: Vec<egui::LayerId> =
        ctx.memory(|m| m.areas().visible_layer_ids().into_iter().filter(|l| l.order >= egui::Order::Foreground).collect());
    let st = &mut app.command_room;
    for (gone, _) in st.shifted.extract_if(.., |s| !seen.contains(&s.0)) {
        ctx.set_transform_layer(gone, egui::emath::TSTransform::IDENTITY);
    }
    // A menu's own menu opens beside it, where it is now.
    let menu_open = st.shifted.iter().any(|s| s.0.order == egui::Order::Foreground);
    for l in seen {
        let tip = l.order == egui::Order::Tooltip;
        let known = st.shifted.iter().position(|s| s.0 == l);
        let by = match known {
            Some(i) if !tip => st.shifted[i].1,
            _ if menu_open && !tip => Vec2::ZERO,
            _ => st.moved,
        };
        match known {
            Some(i) => st.shifted[i].1 = by,
            None => st.shifted.push((l, by)),
        }
        let mut by = by;
        if by != Vec2::ZERO
            && let Some(r) = ctx.memory(|m| m.area_rect(l.id))
        {
            let to = r.translate(by);
            by.x += (whole.min.x - to.min.x).max(0.0) - (to.max.x - whole.max.x).max(0.0);
            by.y += (whole.min.y - to.min.y).max(0.0) - (to.max.y - whole.max.y).max(0.0);
        }
        ctx.set_transform_layer(l, egui::emath::TSTransform::from_translation(by));
    }
}

// ------------------------------------------------------------------------------ the tools

/// A key: a plate with cut corners, its picture and its name; amber while it is in use.
fn key(ui: &mut Ui, rect: Rect, icon: &str, name: &str, tip: &str, on: bool, enabled: bool) -> bool {
    let id = ui.scope_id().with(("command_key", icon, tip));
    let r = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, tip));
    let hot = r.hovered() && enabled;
    let ink = if on { AMBER } else { LIGHT };
    let ink = if enabled { ink } else { ink.gamma_multiply(0.35) };
    let k = 6.0;
    let q = rect.shrink(2.0);
    let plate = vec![
        pos2(q.min.x + k, q.min.y),
        q.right_top(),
        pos2(q.max.x, q.max.y - k),
        pos2(q.max.x - k, q.max.y),
        q.left_bottom(),
        pos2(q.min.x, q.min.y + k),
    ];
    let fill = if on {
        AMBER.gamma_multiply(0.30)
    } else if hot {
        LIGHT.gamma_multiply(0.26)
    } else {
        Color32::from_rgba_unmultiplied(10, 38, 48, 165)
    };
    let p = ui.painter();
    p.add(Shape::convex_polygon(plate.clone(), fill, Stroke::NONE));
    p.add(Shape::closed_line(plate, Stroke::new(1.0, ink.gamma_multiply(if on || hot { 0.95 } else { 0.42 }))));
    let named = !name.is_empty() && rect.width() >= 48.0;
    let mid = q.center() - vec2(0.0, if named { 7.0 } else { 0.0 });
    icons::paint(p, Rect::from_center_size(mid, Vec2::splat(22.0)), icon, ink, ink);
    if named {
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), regular(10.5), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(q.width() - 4.0);
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let at = pos2(q.center().x - g.size().x / 2.0, q.max.y - g.size().y - 3.0);
        p.galley(at, g, ink);
    }
    r.on_hover_text(tip).clicked()
}

/// A number in threes: 1 250 000.
fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn go(app: &mut RustGisApp, id: &str, p: Value) {
    if let Err(e) = app.run_by_user(id, p) {
        app.session.notify(e, true);
    }
}

/// The workspaces and panels, hung over the table.
fn on_the_wall(app: &mut RustGisApp, ui: &mut Ui) {
    let r = ui.max_rect().shrink2(vec2(6.0, 8.0));
    let dial = 92.0;
    // What each opens: a panel in the air, or a command.
    enum To {
        Layers,
        Pane(RightPane),
        Run(&'static str),
    }
    let keys: [(&str, &str, To); 14] = [
        ("contents", tl!("Layers"), To::Layers),
        ("add_data", tl!("Add Data"), To::Run("ui.addData")),
        ("symbology", tl!("Styling"), To::Pane(RightPane::Symbology)),
        ("toolbox", tl!("Toolbox"), To::Pane(RightPane::Geoprocessing)),
        ("raster_layer", tl!("RS Lab"), To::Pane(RightPane::RsLab)),
        ("python", tl!("Earth Engine"), To::Pane(RightPane::GeeCode)),
        ("chart_gallery", tl!("Charts"), To::Pane(RightPane::Charts)),
        ("crop_monitor", tl!("Crops"), To::Run("ui.cropMonitor")),
        ("m3_model", tl!("3D Model"), To::Run("ui.model3d")),
        ("explode_layers", tl!("Layer Room"), To::Run("ui.layerRoom")),
        ("new_layout", tl!("Layout"), To::Run("khgis.autoLayout")),
        ("gallery", tl!("Gallery"), To::Run("ui.layoutGallery")),
        ("save", tl!("Save"), To::Run("ui.save")),
        ("back", tl!("Leave"), To::Run("ui.commandRoom")),
    ];
    let wide = ((r.width() - dial * 2.0) / keys.len() as f32).clamp(30.0, 74.0);
    let mut x = r.center().x - wide * keys.len() as f32 / 2.0;
    for (icon, name, to) in keys {
        let q = Rect::from_min_size(pos2(x, r.min.y), vec2(wide - 3.0, r.height()));
        x += wide;
        let on = match &to {
            To::Layers => app.command_room.left,
            To::Pane(p) => app.command_room.right && app.ui.right == Some(*p),
            To::Run(_) => false,
        };
        let tip = if icon == "back" { tl!("Back to the plain interface") } else { name };
        if key(ui, q, icon, name, tip, on, true) {
            match to {
                To::Layers => app.command_room.left ^= true,
                To::Pane(_) if on => app.command_room.right = false,
                To::Pane(p) => {
                    app.ui.open_right(p);
                    (app.command_room.right, app.command_room.last_right) = (true, app.ui.right);
                }
                To::Run("khgis.autoLayout") => go(app, "khgis.autoLayout", json!({"lang": crate::qgisui::lang()})),
                To::Run("ui.layoutGallery") => go(app, "ui.layoutGallery", json!({"on": true})),
                To::Run(id) => go(app, id, Value::Null),
            }
        }
    }
    if r.width() > 760.0 {
        // The map's scale and turn, on a ring: a drag round it turns the map, a click puts north up.
        let scale = app.session.scale();
        let c = pos2(r.max.x - 40.0, r.center().y);
        let hit = ui.interact(Rect::from_center_size(c, Vec2::splat(60.0)), ui.scope_id().with("turn"), Sense::click_and_drag());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Turn the map; click for north up")));
        if hit.clicked() {
            go(app, "map.setBearing", json!({"bearing": 0.0}));
        } else if let Some(p) = hit.interact_pointer_pos().filter(|p| hit.dragged() && (*p - c).length() > 6.0) {
            let (now, was) = ((p - c).angle(), (p - hit.drag_delta() - c).angle());
            go(app, "map.setBearing", json!({"by": -f64::from((now - was).sin().asin().to_degrees())}));
        }
        let turn = -app.session.map().camera.bearing as f32;
        ring(ui, c, 28.0, turn, scale, hit.hovered() || hit.dragged());
        hit.on_hover_text(tl!("Turn the map; click for north up"));
        // Where the keys leave it room.
        let room = r.max.x - 82.0 - (r.center().x + wide * 7.0);
        let say = |text: String, dy: f32, size: f32, ink: Color32| {
            let g = ui.painter().layout_no_wrap(text, regular(size), ink);
            let fits = g.size().x < room;
            if fits {
                ui.painter().galley(pos2(r.max.x - 76.0 - g.size().x, r.center().y + dy - g.size().y / 2.0), g, ink);
            }
            fits
        };
        say(format!("1:{}", grouped(scale.round() as u64)), -8.0, 11.5, LIGHT);
        let at = app.map.kept_pointer_lonlat(app.session.map().instance_id(), app.session.opened);
        if let Some(c) = at {
            let format = app.map.coord_format;
            let system = format.system(app.session.map(), app.session.active_layer);
            let said = format.readout(at, app.session.map().body().is_earth(), system.as_ref());
            let ink = LIGHT.gamma_multiply(0.7);
            if !say(said, 9.0, 10.0, ink) {
                say(format!("{:.4}, {:.4}", c.y, c.x), 9.0, 10.0, ink);
            }
        }
        work_dial(app, ui, pos2(r.min.x + 40.0, r.center().y));
    }
}

/// How far the work going on has come, where it counts it: a tool, images being read, a download.
fn work(app: &RustGisApp) -> Option<Option<f32>> {
    let part = |done: u64, all: u64| (all > 0).then_some(done as f32 / all as f32);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(job) = &app.gp.tool_run {
        return Some(job.control.progress().and_then(|(done, all)| part(done, all)));
    }
    if app.gp.web_run.is_some() || app.gp.plugin_run.is_some() {
        return Some(None);
    }
    if let Some((done, all)) = crate::cropmonitor::under_way(app) {
        return Some(part(done as u64, all as u64));
    }
    let loads = app.downloads_under_way();
    if let Some(d) = loads.first() {
        return Some(d.progress.as_ref().and_then(|p| p.fraction()));
    }
    crate::chrome::background_busy(app).then_some(None)
}

/// The dial at the wall's other end: what is being worked on, as far as it has come; else the
/// map's layers, a segment each, lit where it shows.
fn work_dial(app: &mut RustGisApp, ui: &mut Ui, c: Pos2) {
    const R: f32 = 28.0;
    let hit = ui.interact(Rect::from_center_size(c, Vec2::splat(R * 2.0 + 4.0)), ui.scope_id().with("work"), Sense::click());
    for i in 0..36 {
        let d = Vec2::angled(i as f32 * 10f32.to_radians());
        ui.painter().line_segment([c + d * R, c + d * (R - 2.5)], Stroke::new(1.0, LIGHT.gamma_multiply(0.4)));
    }
    let tip = if let Some(share) = work(app) {
        crate::colordial::gauge_at(ui, c, R - 5.0, share, AMBER, Color32::from_rgb(30, 52, 60));
        tl!("Working…").to_string()
    } else {
        let layers = &app.session.map().layers;
        let (n, lit) = (layers.len(), layers.iter().filter(|l| l.visible).count());
        // The uppermost first. (Many are counted, not drawn one by one.)
        let shown: Vec<bool> =
            if n <= 24 { layers.iter().map(|l| l.visible).collect() } else { (0..24).map(|i| i * n < lit * 24).collect() };
        let ink = if hit.hovered() { AMBER } else { LIGHT };
        crate::colordial::segments(ui.painter(), c, [R - 11.0, R - 5.0], &shown, ink, ink.gamma_multiply(0.16));
        ui.painter().text(c, egui::Align2::CENTER_CENTER, format!("{lit}/{n}"), regular(11.0), ink);
        crate::i18n::fmt("{lit} of {n} layers show", &[("lit", &lit.to_string()), ("n", &n.to_string())])
    };
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    if hit.on_hover_text(&tip).clicked() {
        app.command_room.left ^= true;
    }
}

/// A ring dial: ticks, an arc as long as the map is near, and north.
fn ring(ui: &Ui, c: Pos2, r: f32, turn: f32, scale: f64, hot: bool) {
    let p = ui.painter();
    let at = |a: f32, r: f32| c + vec2(a.sin(), -a.cos()) * r;
    for i in 0..36 {
        let a = i as f32 * 10f32.to_radians() + turn.to_radians();
        let long = if i % 9 == 0 { 5.0 } else { 2.5 };
        p.line_segment([at(a, r), at(a, r - long)], Stroke::new(1.0, LIGHT.gamma_multiply(if i % 9 == 0 { 0.9 } else { 0.4 })));
    }
    // From the whole Earth to a house.
    let near = ((8.0 - scale.max(1.0).log10()) / 5.5).clamp(0.02, 1.0) as f32;
    let arc: Vec<Pos2> = (0..=40).map(|i| at(i as f32 / 40.0 * near * std::f32::consts::TAU, r - 8.5)).collect();
    p.add(Shape::line(arc, Stroke::new(3.0, LIGHT.gamma_multiply(0.75))));
    p.circle_stroke(c, r - 13.0, Stroke::new(1.0, LIGHT.gamma_multiply(if hot { 0.95 } else { 0.35 })));
    let n = turn.to_radians();
    p.add(Shape::convex_polygon(vec![at(n, r - 14.0), at(n + 2.6, 6.0), at(n - 2.6, 6.0)], AMBER, Stroke::NONE));
}

/// The map's tools, set in the table's edge.
fn on_the_desk(app: &mut RustGisApp, ui: &mut Ui) {
    let r = ui.max_rect().shrink2(vec2(18.0, 11.0));
    let editing = app.session.map().editing.settings.enabled;
    enum To {
        Tool(Tool),
        Run(&'static str, Value),
        /// Things stand up from the map; the map floats over the table.
        Solid,
        Float,
        Gap,
    }
    let xy = if crate::coordwindow::selected(app).is_some() { "feature" } else { "point" };
    let keys: Vec<(&str, &str, To)> = vec![
        ("pan", tl!("Pan"), To::Tool(Tool::Explore)),
        ("identify", tl!("Identify"), To::Tool(Tool::Identify)),
        ("select", tl!("Select"), To::Tool(Tool::Select)),
        ("measure", tl!("Measure"), To::Tool(Tool::Measure)),
        ("", "", To::Gap),
        ("point_tool", tl!("Point"), To::Tool(Tool::CreatePoint)),
        ("line_tool", tl!("Line"), To::Tool(Tool::CreateLine)),
        ("polygon_tool", tl!("Polygon"), To::Tool(Tool::CreatePolygon)),
        ("vertices", tl!("Vertices"), To::Tool(Tool::EditVertices)),
        ("goto_xy", tl!("X, Y"), To::Run("ui.coordinates", json!({"kind": xy}))),
        ("undo", tl!("Undo"), To::Run("edit.undo", Value::Null)),
        ("", "", To::Gap),
        ("zoom_in", tl!("Closer"), To::Run("map.zoomIn", Value::Null)),
        ("zoom_out", tl!("Farther"), To::Run("map.zoomOut", Value::Null)),
        ("zoom_full", tl!("Whole"), To::Run("map.zoomFull", Value::Null)),
        ("", "", To::Gap),
        ("local_scene", tl!("3D"), To::Solid),
        ("up", tl!("Float"), To::Float),
    ];
    let gap = 14.0;
    let n = keys.iter().filter(|k| !matches!(k.2, To::Gap)).count() as f32;
    let slide = if r.width() > 620.0 { 132.0 } else { 0.0 };
    let wide = ((r.width() - slide - gap * 3.0) / n).clamp(19.0, 66.0);
    let mut x = r.center().x - (wide * n + gap * 3.0 + slide) / 2.0;
    for (icon, name, to) in keys {
        if matches!(to, To::Gap) {
            x += gap;
            continue;
        }
        let q = Rect::from_min_size(pos2(x, r.min.y), vec2(wide - 3.0, r.height()));
        x += wide;
        let st = &app.command_room;
        let on = match to {
            To::Tool(t) => app.session.tool == t,
            To::Solid => st.solid,
            To::Float => st.afloat && st.solid,
            _ => false,
        };
        let tip = match to {
            To::Solid => tl!("Hills, buildings and 3D models stand up from the map"),
            To::Float => tl!("The map floats in the air over the table"),
            _ => name,
        };
        if key(ui, q, icon, name, tip, on, true) {
            match to {
                To::Tool(t) => {
                    if t.edits() && !editing {
                        go(app, "edit.enable", json!({"on": true}));
                    }
                    app.map.cancel_sketch();
                    go(app, "tool.set", json!({"tool": t.code()}));
                }
                To::Run(id, p) => go(app, id, p),
                To::Solid => {
                    app.command_room.solid ^= true;
                    app.map.invalidate();
                }
                To::Float => {
                    app.command_room.afloat = !on;
                    app.command_room.solid = true;
                    app.map.invalidate();
                }
                To::Gap => {}
            }
        }
    }
    if slide > 0.0 {
        let q = Rect::from_min_size(pos2(x + 12.0, r.min.y), vec2(slide - 14.0, r.height()));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(q).layout(egui::Layout::top_down(egui::Align::Center)));
        c.spacing_mut().slider_width = q.width() - 10.0;
        c.add_space(9.0);
        let r = c.add(egui::Slider::new(&mut app.command_room.raised, 0.0..=1.0).show_value(false));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Raise the table")));
        c.label(egui::RichText::new(tl!("Raise the table")).font(regular(10.5)).color(LIGHT));
    }
}

// ------------------------------------------------------------------------------ the room

/// A line of light: bright within a glow.
fn lit(p: &egui::Painter, line: Vec<Pos2>, k: f32) {
    for (wide, much) in [(7.0, 0.10), (3.5, 0.22), (1.3, 0.95)] {
        p.add(Shape::closed_line(line.clone(), Stroke::new(wide, LIGHT.gamma_multiply(much * k))));
    }
}

/// What a sheet of glass has on its frame: heavy bars where it is held, and marks along its foot.
fn trim(p: &egui::Painter, g: &Region) {
    let r = g.flat;
    let line = |a: Pos2, b: Pos2, wide: f32, ink: Color32| {
        p.line_segment([g.at(a), g.at(b)], Stroke::new(wide, ink));
    };
    let long = (r.width() * 0.2).min(70.0);
    let (top, foot) = (r.min.y - 3.0, r.max.y + 3.0);
    line(pos2(r.min.x + 14.0, top), pos2(r.min.x + 14.0 + long, top), 3.0, LIGHT.gamma_multiply(0.85));
    line(pos2(r.max.x - 14.0 - long * 0.5, top), pos2(r.max.x - 14.0, top), 3.0, AMBER.gamma_multiply(0.9));
    let tall = (r.height() * 0.1).min(60.0);
    for x in [r.min.x - 3.0, r.max.x + 3.0] {
        line(pos2(x, r.center().y - tall), pos2(x, r.center().y + tall), 3.0, LIGHT.gamma_multiply(0.6));
    }
    for i in 0..9 {
        let x = r.max.x - 18.0 - i as f32 * 6.0;
        let ink = if i < 3 { AMBER } else { LIGHT };
        line(pos2(x, foot + 1.5), pos2(x - 3.0, foot - 1.5), 2.0, ink.gamma_multiply(0.9 - i as f32 * 0.07));
    }
}

/// The table under the map, and its front with the keys.
fn table_of_light(p: &egui::Painter, m: &Region, desk: Rect) {
    let edge = |k: f32| m.outline(k, 9.0);
    // Its shadow, its top and the front below it.
    let metal = Color32::from_rgb(24, 38, 46);
    let front = vec![
        m.at(m.flat.left_bottom() + vec2(-14.0, 12.0)),
        m.at(m.flat.right_bottom() + vec2(14.0, 12.0)),
        desk.right_bottom() + vec2(-6.0, 0.0),
        desk.left_bottom() + vec2(6.0, 0.0),
    ];
    p.add(Shape::convex_polygon(edge(22.0), Color32::from_black_alpha(90), Stroke::NONE));
    p.add(Shape::convex_polygon(front, Color32::from_rgb(12, 22, 28), Stroke::new(1.0, LIGHT.gamma_multiply(0.25))));
    p.add(Shape::convex_polygon(edge(14.0), metal, Stroke::new(1.0, Color32::from_rgb(88, 118, 128))));
    lit(p, edge(4.0), 1.0);
    // The light under its edge.
    let y = desk.bottom() - 3.0;
    let under = [pos2(desk.left() + 12.0, y), pos2(desk.right() - 12.0, y)];
    for (wide, much) in [(8.0, 0.12), (4.0, 0.3), (1.6, 0.9)] {
        p.line_segment(under, Stroke::new(wide, LIGHT.gamma_multiply(much)));
    }
}

/// Lines of light rising from the table's corners, gone when it stands upright.
fn rays(p: &egui::Painter, m: &Region, raised: f32) {
    lit(p, m.outline(3.0, 9.0), 0.8);
    let k = 1.0 - raised;
    if k < 0.02 {
        return;
    }
    for (i, long) in [(0, 0.34), (1, 0.34), (2, 0.42), (3, 0.42)] {
        let foot = m.quad[i];
        let tall = m.flat.height() * long * k;
        let mut mesh = Mesh::default();
        for (n, (dy, much)) in [(0.0, 0.85), (0.5, 0.35), (1.0, 0.0)].into_iter().enumerate() {
            for side in [-0.7, 0.7] {
                mesh.vertices.push(Vertex { pos: foot + vec2(side, -tall * dy), uv: WHITE_UV, color: LIGHT.gamma_multiply(much * k) });
            }
            if n > 0 {
                let b = n as u32 * 2;
                mesh.indices.extend([b - 2, b - 1, b, b - 1, b, b + 1]);
            }
        }
        p.add(Shape::mesh(mesh));
        for h in 1..=4 {
            let y = foot.y - tall * h as f32 * 0.17;
            p.line_segment(
                [pos2(foot.x - 4.0, y), pos2(foot.x + 4.0, y)],
                Stroke::new(1.0, LIGHT.gamma_multiply(0.5 * k * (1.0 - h as f32 * 0.17))),
            );
        }
    }
}

/// The room behind everything, painted once for a window's size.
fn picture(ctx: &egui::Context, kept: &mut Option<([usize; 2], TextureHandle)>, whole: Rect, ppp: f32) -> egui::TextureId {
    // In steps, so that a window being sized doesn't paint it each frame.
    let shrink = (1500.0 / (whole.width() * ppp)).min(1.0);
    let step = |v: f32| ((v * ppp * shrink / 48.0).ceil() * 48.0).clamp(96.0, 2048.0) as usize;
    let size = [step(whole.width()), step(whole.height())];
    if kept.as_ref().is_none_or(|k| k.0 != size) {
        let t = ctx.load_texture("command_room", paint_room(size), egui::TextureOptions::LINEAR);
        *kept = Some((size, t));
    }
    kept.as_ref().map(|k| k.1.id()).unwrap_or_default()
}

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let k = k.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far a point is from the edge of a rounded rectangle about the origin.
fn round_box(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (dx, dy) = (x.abs() - w + r, y.abs() - h + r);
    (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r).abs()
}

/// A high room of glass over a city at dusk: a tiled floor, lit ceiling frames, a far wall.
fn paint_room([w, h]: [usize; 2]) -> egui::ColorImage {
    let (half, high, long, eye, sill) = (5.6f32, 3.7f32, 11.0f32, 1.75f32, 0.55f32);
    let focal = h as f32 * 0.72;
    let level = h as f32 * 0.40;
    let mut pixels = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            let d = [(i as f32 + 0.5 - w as f32 / 2.0) / focal, 1.0, (level - j as f32 - 0.5) / focal];
            let far = |t: f32| if t > 1e-4 { t } else { f32::MAX };
            let side = far(half / d[0].abs().max(1e-6));
            let flat = if d[2] < 0.0 { far(-eye / d[2]) } else { far((high - eye) / d[2].max(1e-6)) };
            let t = side.min(flat).min(long);
            let q = [d[0] * t, t, eye + d[2] * t];
            let px = t / focal;
            let sky = |d: [f32; 3]| {
                // The city goes round: seen past the far wall and both sides.
                let c = city([f64::from(d[1]), f64::from(d[0]) * 0.9, f64::from(d[2]) * 1.15], f64::from(1.0 / focal));
                c.map(|v| v * 0.62)
            };
            let line = |off: f32, wide: f32| ((wide - off.abs()) / px + 0.5).clamp(0.0, 1.0);
            let mut c = if t == flat && d[2] < 0.0 {
                // The floor, with the windows in it, and the table's light.
                let base = mix([31.0, 48.0, 56.0], [20.0, 33.0, 40.0], smooth(2.0, 11.0, t));
                let seen = sky([d[0], d[1], -d[2]]);
                let mut c = mix(base, seen, 0.16 * smooth(2.0, 9.0, t));
                let tile = |v: f32| {
                    let v = v / 1.4;
                    (v - v.round()) * 1.4
                };
                let seam = line(tile(q[0] + 0.7), 0.012).max(line(tile(q[1]), 0.012));
                c = mix(c, [12.0, 21.0, 26.0], seam * 0.75);
                let glow = (-(q[0] / 3.4).powi(2) - ((q[1] - 3.6) / 2.6).powi(2)).exp();
                std::array::from_fn(|k| c[k] + [30.0, 104.0, 122.0][k] * glow * 0.75)
            } else if t == flat {
                let mut c = mix([16.0, 26.0, 31.0], [24.0, 37.0, 43.0], smooth(10.0, 2.0, t));
                for (y, wide, deep) in [(4.4, 2.5, 1.0), (7.9, 2.5, 1.0)] {
                    let off = round_box(q[0], q[1] - y, wide, deep, 0.3);
                    let light = line(off, 0.045);
                    let halo = (-off / 0.35).exp() * 0.30;
                    c = std::array::from_fn(|k| c[k] + [190.0, 238.0, 246.0][k] * (light * 0.95 + halo * (1.0 - light)));
                }
                c
            } else {
                // Glass, between posts, over a low wall.
                let along = if t == side { q[1] } else { q[0] + 100.0 };
                let gap = 1.55;
                let post = ((along / gap) - (along / gap).round()) * gap;
                let frame = line(post, 0.05).max(line(q[2] - sill, 0.03)).max(line(q[2] - (high - 0.22), 0.05));
                let mut c = if q[2] < sill {
                    mix([22.0, 35.0, 42.0], [15.0, 25.0, 30.0], smooth(sill, 0.0, q[2]))
                } else {
                    let s = sky(d);
                    // The room's own light in the glass, low down.
                    mix(s, [54.0, 128.0, 146.0], 0.16 * smooth(1.9, 0.5, q[2]))
                };
                c = mix(c, [27.0, 40.0, 46.0], frame);
                if t == side { c.map(|v| v * 0.86) } else { c }
            };
            // Dimmer at the edges, where the panels are.
            let (u, v) = (i as f32 / w as f32 * 2.0 - 1.0, j as f32 / h as f32 * 2.0 - 1.0);
            let dim = 1.0 - 0.36 * smooth(0.55, 1.35, u.hypot(v * 0.8));
            c = c.map(|v| v * dim);
            let [r, g, b] = c.map(|v| v.clamp(0.0, 255.0) as u8);
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }
    egui::ColorImage::new([w, h], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 0.02
    }

    #[test]
    fn a_fold_is_undone() {
        let flat = Rect::from_min_max(pos2(200.0, 100.0), pos2(900.0, 600.0));
        let r = Region::new(flat, Plane::new(flat, 760.0, LOW).corners(0.0)).unwrap();
        for (p, q) in [(flat.left_top(), 0), (flat.right_top(), 1), (flat.right_bottom(), 2), (flat.left_bottom(), 3)] {
            assert!(near(r.at(p), r.quad[q]), "{:?} {:?}", r.at(p), r.quad[q]);
        }
        let p = pos2(431.0, 222.0);
        assert!(near(apply(&r.back, r.at(p)), p));
        assert!(r.quad[0].x > flat.min.x + 30.0 && r.quad[0].y > flat.min.y + 60.0, "it leans away: {:?}", r.quad);
        // Raised, it is the map as it is flat.
        let up = Plane::new(flat, 760.0, std::f32::consts::FRAC_PI_2).corners(0.0);
        assert!(near(up[0], flat.left_top()) && near(up[1], flat.right_top()), "{up:?}");
    }

    #[test]
    fn a_pointer_on_the_table_is_on_the_map_and_a_drag_stays_with_it() {
        let flat = Rect::from_min_max(pos2(200.0, 100.0), pos2(900.0, 600.0));
        let r = Region::new(flat, Plane::new(flat, 760.0, LOW).corners(0.0)).unwrap();
        let (on, off) = (r.at(pos2(500.0, 300.0)), pos2(210.0, 110.0));
        let mut st = State { on: true, regions: vec![r], ..State::default() };
        let ctx = egui::Context::default();
        let press =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let mut e = [egui::Event::PointerMoved(on), egui::Event::PointerMoved(off), egui::Event::PointerMoved(pos2(20.0, 20.0))];
        st.unfold(&ctx, &mut e);
        assert!(matches!(e[0], egui::Event::PointerMoved(p) if near(p, pos2(500.0, 300.0))));
        assert_eq!(e[1], egui::Event::PointerMoved(NOWHERE), "the wall behind the table");
        assert_eq!(e[2], egui::Event::PointerMoved(pos2(20.0, 20.0)), "the menus, as they are");
        let mut e = [press(on, true), egui::Event::PointerMoved(off), press(off, false), egui::Event::PointerMoved(off)];
        st.unfold(&ctx, &mut e);
        assert!(matches!(e[1], egui::Event::PointerMoved(p) if p != NOWHERE), "still dragging the map");
        assert_eq!(e[3], egui::Event::PointerMoved(NOWHERE));
    }

    #[test]
    fn what_is_cut_flat_is_cut_folded() {
        let flat = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let r = Region::new(flat, [pos2(20.0, 0.0), pos2(80.0, 0.0), pos2(100.0, 60.0), pos2(0.0, 60.0)]).unwrap();
        let mut m = Mesh::default();
        m.add_colored_rect(Rect::from_min_size(pos2(-50.0, 40.0), vec2(300.0, 300.0)), Color32::RED);
        let out = fold(vec![egui::ClippedPrimitive { clip_rect: flat, primitive: Primitive::Mesh(m) }], &[r]);
        let [(None, Shape::Mesh(m))] = &out[..] else { panic!("{out:?}") };
        let b = m.calc_bounds();
        assert!(b.min.x >= -0.01 && b.max.x <= 100.01 && (b.max.y - 60.0).abs() < 0.01 && b.min.y > 15.0, "{b:?}");
    }

    /// Trees and buildings stand up from the map, over the table's far edge.
    #[test]
    fn things_stand_up_from_the_table() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.ui.qgis_layout = true;
        let (x, y) = (11_677_000.0, 1_292_000.0);
        let at = |dx: f64, dy: f64| {
            let c = rustgis_engine::geom::merc_to_lonlat(Coord::new(x + dx, y + dy));
            json!([c.x, c.y])
        };
        let trees: Vec<Value> = (0..40)
            .map(|i| {
                let (k, a) = (f64::from(i), f64::from(i) * 2.4);
                json!({"type": "Feature", "properties": {}, "geometry": {"type": "Point", "coordinates": at(a.cos() * (22.0 + k), a.sin() * (14.0 + k * 0.5))}})
            })
            .collect();
        let block = |dx: f64, dy: f64, w: f64, h: f64, up: f64| json!({"type": "Feature", "properties": {"h": up}, "geometry": {"type": "Polygon", "coordinates": [[at(dx, dy), at(dx + w, dy), at(dx + w, dy + h), at(dx, dy + h), at(dx, dy)]]}});
        let blocks = [block(-16.0, -4.0, 12.0, 9.0, 9.0), block(2.0, 0.0, 14.0, 8.0, 14.0), block(-40.0, 26.0, 10.0, 10.0, 22.0)];
        for (name, f) in [("Blocks", json!(blocks)), ("Trees", json!(trees))] {
            app.run("layer.addDataText", json!({"fileName": format!("{name}.geojson"), "name": name, "text": json!({"type": "FeatureCollection", "features": f}).to_string()})).unwrap();
        }
        let m = app.session.map_mut();
        for l in &mut m.layers {
            if l.name == "Trees" {
                l.model = Some(rustgis_engine::map::models::PointModel {
                    kind: rustgis_engine::map::models::ModelKind::Mango,
                    ..Default::default()
                });
            } else {
                l.extrusion = Some(rustgis_engine::map::effects::Extrusion { field: Some("h".into()), ..Default::default() });
            }
        }
        m.camera.center = Coord::new(x, y + 6.0);
        m.camera.res = 0.115;
        m.camera.pitch = 60.0;
        app.run("ui.commandRoom", json!({"on": true})).unwrap();
        let mut h = room(app);
        h.run_steps(20);
        assert!(h.state().command_room.laid.is_some(), "it lies on the table");
        assert_eq!(h.state().session.map().camera.pitch, 60.0, "the project's own view stays");
        let n = h.state().command_room.things.as_ref().unwrap().1.places().count();
        assert_eq!(n, 43);
        let shot = h.state().command_room.shot.as_ref().unwrap();
        eprintln!("painted in {:.0} ms", shot.took[0] * 1000.0);
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/table-3d.png")).unwrap();
            h.state_mut().command_room.afloat = true;
            h.run_steps(60);
            h.render().unwrap().save(format!("{dir}/table-float.png")).unwrap();
            crate::doctabs::open(h.state_mut(), crate::doctabs::Doc::Model3d);
            h.run_steps(60);
            h.render().unwrap().save(format!("{dir}/table-page.png")).unwrap();
            crate::doctabs::leave(h.state_mut());
        }
        assert!(!h.state().session.map().view.ground_only);
        h.state_mut().run("ui.commandRoom", json!({"on": false})).unwrap();
        assert_eq!(h.state().session.map().camera.pitch, 60.0, "tilted again as it was");
    }

    /// Hills rise under the picture and a pointer on one is over its ground.
    #[test]
    fn hills_rise_and_a_pointer_finds_their_ground() {
        let flat = Rect::from_min_max(pos2(200.0, 100.0), pos2(900.0, 600.0));
        let hill = |i: usize, j: usize| (-((i as f32 - 20.0) / 8.0).powi(2) - ((j as f32 - 14.0) / 7.0).powi(2)).exp() * 700.0;
        let metres: Vec<f32> = (0..30).flat_map(|j| (0..40).map(move |i| hill(i, j))).collect();
        let r = Relief { across: 40, down: 30, metres, pending: false };
        let hills = Hills::new(&r, 30.0, flat).unwrap();
        let top = pos2(200.0 + 700.0 * 20.0 / 39.0, 100.0 + 500.0 * 14.0 / 29.0);
        assert!(hills.at(top) > 25.0 && hills.at(flat.left_top() + vec2(1.0, 1.0)) == 0.0);
        let region = Region::on(Surface { plane: Plane::new(flat, 760.0, LOWER), lift: 0.0, hills: Some(hills) }).unwrap();
        assert!(region.at(top).y < apply(&region.to, top).y - 10.0, "it stands up");
        for p in [top, top + vec2(20.0, 60.0), pos2(300.0, 500.0)] {
            assert!((region.from(region.at(p)) - p).length() < 3.0, "{p}: {}", region.from(region.at(p)));
        }
    }

    fn room(app: RustGisApp) -> egui_kittest::Harness<'static, RustGisApp> {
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

    /// The whole of it, over a small map.
    #[test]
    fn the_room_draws() {
        let mut app = RustGisApp::with_sample();
        app.ui.qgis_layout = true;
        app.run("ui.commandRoom", json!({"on": true})).unwrap();
        let mut h = egui_kittest::Harness::builder()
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
            );
        h.run_steps(12);
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            let c = paint_room([1440, 768]);
            let px: Vec<u8> = c.pixels.iter().flat_map(|p| p.to_array()).collect();
            image::save_buffer(format!("{dir}/room.png"), &px, 1440, 768, image::ColorType::Rgba8).unwrap();
        }
        assert!(h.state().command_room.regions.len() >= 4);
        // A right-click on the table opens the map's menu there, not where the map is flat.
        let at = pos2(1040.0, 560.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        for e in [egui::Event::PointerMoved(at), press(true), press(false)] {
            let (ctx, mut e) = (h.ctx.clone(), [e]);
            h.state_mut().command_room.unfold(&ctx, &mut e);
            let [e] = e;
            h.event(e);
            h.step();
        }
        h.run_steps(4);
        let menu = h.ctx.memory(|m| m.areas().visible_layer_ids().into_iter().find(|l| l.order == egui::Order::Foreground)).unwrap();
        let flat = h.ctx.memory(|m| m.area_rect(menu.id)).unwrap();
        let to = h.ctx.layer_transform_to_global(menu).unwrap_or_default() * flat;
        assert!((to.min.x - at.x).abs() < 8.0, "{flat} {to}");
        if let Ok(dir) = std::env::var("MODEL_SHOTS") {
            h.render().unwrap().save(format!("{dir}/command-room.png")).unwrap();
            h.state_mut().command_room.raised = 1.0;
            h.state_mut().run("ui.pane.symbology", Value::Null).unwrap();
            h.run_steps(40);
            h.render().unwrap().save(format!("{dir}/command-room-up.png")).unwrap();
            use egui_kittest::kittest::Queryable;
            h.get_all_by_role(egui::accesskit::Role::ColorWell).next().unwrap().click();
            h.run_steps(8);
            h.render().unwrap().save(format!("{dir}/command-room-dial.png")).unwrap();
        }
    }
}
