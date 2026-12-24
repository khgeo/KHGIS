//! The globe's options, as a virtual globe has them: the grid with its numbers and the Earth's
//! named circles, how places are written, the atmosphere, the sunlight at an hour and a season, an
//! overview map, the eye's altitude, a slow spin, and views to fly to. A small panel opened from
//! the map's globe button and from View › Globe Options.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::geom::Coord;
use rustgis_engine::map::view::{Atmosphere, DegreeFormat, EarthLook};
use rustgis_engine::map::{Camera, Map, Projection};
use rustgis_engine::render;
use serde_json::{Value, json};

use crate::theme::{Tokens, regular};
use crate::{CoordReadout, RustGisApp};

/// The preference holding the overview map, the eye's altitude and the spin's speed.
const PREF: &str = "globe_options";
/// The hours Cambodia's clock is ahead of UTC.
const LOCAL_HOURS: f64 = 7.0;
/// Half the world's width in Web Mercator metres, and the overview map's reach north and south.
const HALF: f64 = 20_037_508.34;
const REACH: f64 = 12_000_000.0;
/// The overview map's widths, small to large.
const WIDTHS: [f32; 3] = [130.0, 180.0, 250.0];
/// Degrees a second the globe spins, slow to fast.
const SPEEDS: [f64; 3] = [2.0, 5.0, 12.0];

/// What the panel keeps beside the map's own look.
pub(crate) struct State {
    overview: bool,
    /// Which of [`WIDTHS`].
    width: usize,
    /// The overview shows the region about the view, not the whole world.
    near: bool,
    altitude: bool,
    pub(crate) spin: bool,
    speed: usize,
    /// The moment of the last turn of the spin.
    turned: f64,
    world: Option<egui::TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        State { overview: false, width: 1, near: false, altitude: true, spin: false, speed: 1, turned: 0.0, world: None }
    }
}

/// Reads the saved choices back.
pub(crate) fn load(app: &mut RustGisApp) {
    let Some(v) = app.services.load_pref.as_ref().and_then(|load| load(PREF)) else { return };
    let Ok(v) = serde_json::from_str::<Value>(&v) else { return };
    let on = |k: &str, was: bool| v[k].as_bool().unwrap_or(was);
    let of = |k: &str, was: usize| v[k].as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n < 3).unwrap_or(was);
    let s = &mut app.globe;
    (s.overview, s.near, s.altitude) = (on("overview", s.overview), on("near", s.near), on("altitude", s.altitude));
    (s.width, s.speed) = (of("width", s.width), of("speed", s.speed));
}

fn save(app: &RustGisApp) {
    let s = &app.globe;
    let v = json!({"overview": s.overview, "near": s.near, "altitude": s.altitude, "width": s.width, "speed": s.speed});
    app.save_pref(PREF, &v.to_string());
}

fn run(app: &mut RustGisApp, id: &str, p: Value) {
    if let Err(e) = app.run(id, p) {
        app.session.notify(e, true);
    }
}

fn now() -> f64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// A row of the panel: its name, then its choices.
fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let left = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(78.0, 18.0), left, |ui| {
            ui.set_min_width(78.0);
            ui.add(egui::Label::new(egui::RichText::new(tl!(name)).small()).truncate());
        });
        add(ui);
    });
}

/// The choice picked of `choices`, each a value and its name.
fn pick<T: PartialEq + Copy>(ui: &mut Ui, now: T, choices: &[(T, &str)]) -> Option<T> {
    let mut got = None;
    for (v, name) in choices {
        if ui.selectable_label(now == *v, tl!(*name)).clicked() {
            got = Some(*v);
        }
    }
    got
}

fn tick(ui: &mut Ui, on: bool, name: &str) -> Option<bool> {
    let mut v = on;
    ui.checkbox(&mut v, tl!(name)).clicked().then_some(v)
}

/// The panel.
pub(crate) fn panel(app: &mut RustGisApp, ui: &mut Ui) {
    use rustgis_engine::map::graticule::GraticuleType;
    ui.spacing_mut().button_padding = vec2(6.0, 1.0);
    ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
    ui.spacing_mut().interact_size.y = 18.0;
    ui.set_max_width(330.0);
    let globe = app.session.map().projection.is_globe();
    row(ui, "Map", |ui| {
        if let Some(to) = pick(ui, globe, &[(true, "Globe"), (false, "Flat")])
            && to != globe
        {
            let (id, p) = if to { ("map.viewMode", json!({"mode": "global"})) } else { ("map.projection", json!({"type": "mercator"})) };
            run(app, id, p);
        }
    });
    ui.separator();
    // What isn't asked for yet reads as off, and the first choice takes the look's defaults.
    let asked = app.session.map().view.earth.clone();
    let l = asked.clone().unwrap_or(EarthLook { labels: false, circles: false, meridians: false, ..EarthLook::default() });
    let look = |app: &mut RustGisApp, change: Value| {
        // A first change turns on only itself.
        if app.session.map().view.earth.is_none() {
            let mut p = json!({"labels": false, "circles": false, "atmosphere": "thin"});
            if let (Some(to), Some(from)) = (p.as_object_mut(), change.as_object()) {
                to.extend(from.clone());
            }
            run(app, "map.earthLook", p);
        } else {
            run(app, "map.earthLook", change);
        }
    };
    let (grid, kind) = (app.session.map().graticule, app.session.map().graticule_type);
    row(ui, "Show", |ui| {
        if let Some(on) = tick(ui, grid, "Grid") {
            run(app, "map.graticule", json!({"on": on}));
        }
        if let Some(on) = tick(ui, l.labels, "Labels") {
            look(app, json!({"labels": on}));
        }
        if let Some(on) = tick(ui, l.khmer, "Khmer names") {
            look(app, json!({"khmer": on}));
        }
    });
    row(ui, "", |ui| {
        if let Some(on) = tick(ui, l.circles, "Tropics and Circles") {
            look(app, json!({"circles": on}));
        }
        if let Some(on) = tick(ui, l.meridians, "Prime Meridian") {
            look(app, json!({"meridians": on}));
        }
    });
    // How places are written, on the grid and in the status bar.
    let written = match (kind, l.format) {
        (GraticuleType::Utm, _) => "utm",
        (GraticuleType::Mgrs, _) => "mgrs",
        (GraticuleType::Measured, _) => "",
        (_, f) => f.code(),
    };
    let names = [("decimal", "104.5°"), ("dms", "104°30′00″"), ("minutes", "104°30.0′"), ("utm", "UTM"), ("mgrs", "MGRS")];
    row(ui, "Lat/Long", |ui| {
        if let Some(to) = pick(ui, written, &names) {
            match DegreeFormat::from_code(to) {
                Some(f) => {
                    look(app, json!({"format": f.code(), "labels": true}));
                    run(app, "map.graticule", json!({"type": "degrees"}));
                }
                None => {
                    look(app, json!({"labels": true}));
                    run(app, "map.graticule", json!({"type": to}));
                }
            }
            if CoordReadout::from_code(to).is_some() {
                run(app, "ui.coordinateFormat", json!({"format": to}));
            }
        }
    });
    if kind == GraticuleType::Degrees {
        row(ui, "Spacing", |ui| {
            let steps =
                [(None, "Auto"), (Some(30.0), "30°"), (Some(15.0), "15°"), (Some(10.0), "10°"), (Some(5.0), "5°"), (Some(1.0), "1°")];
            if let Some(to) = pick(ui, l.step, &steps) {
                look(app, json!({"step": to}));
            }
        });
    }
    row(ui, "Text", |ui| {
        if let Some(to) = pick(ui, l.size, &[(9.0, "Small"), (11.0, "Medium"), (14.0, "Large")]) {
            look(app, json!({"size": to}));
        }
    });
    row(ui, "Lines", |ui| {
        if let Some(to) = pick(ui, l.width, &[(0.7, "Thin"), (1.2, "Medium"), (2.0, "Thick")]) {
            look(app, json!({"width": to}));
        }
        let (resp, picked) = crate::widgets::rgba_button(ui, app.session.map().graticule_rgba());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, tl!("Grid color")));
        let resp = resp.on_hover_text(tl!("The grid's color and opacity"));
        if let Some(c) = picked {
            crate::widgets::one_step_per_press(app, &resp);
            run(app, "map.graticule", json!({"color": c.hex8()}));
        }
        if app.session.map().graticule_color.is_some() && ui.small_button(tl!("Default")).clicked() {
            run(app, "map.graticule", json!({"color": null}));
        }
    });
    ui.separator();
    let fx = app.session.map().view.effects.clone();
    if globe {
        row(ui, "Atmosphere", |ui| {
            let now = asked.as_ref().map_or(Atmosphere::Thin, |l| l.atmosphere);
            if let Some(to) = pick(ui, now, &[(Atmosphere::None, "None"), (Atmosphere::Thin, "Thin"), (Atmosphere::Bright, "Bright")]) {
                look(app, json!({"atmosphere": to.code()}));
            }
            if let Some(on) = tick(ui, fx.stars, "Stars") {
                run(app, "map.effects", json!({"stars": on}));
            }
        });
    }
    if globe {
        terrain(app, ui, l.relief, &look);
    }
    sunlight(app, ui, fx.sun_time);
    ui.separator();
    row(ui, "Overview", |ui| {
        let mut changed = false;
        if let Some(on) = tick(ui, app.globe.overview, "Show") {
            (app.globe.overview, changed) = (on, true);
        }
        if app.globe.overview {
            if let Some(w) = pick(ui, app.globe.width, &[(0, "S"), (1, "M"), (2, "L")]) {
                (app.globe.width, changed) = (w, true);
            }
            if let Some(near) = pick(ui, app.globe.near, &[(false, "World"), (true, "Region")]) {
                (app.globe.near, changed) = (near, true);
            }
        }
        if changed {
            save(app);
        }
    });
    row(ui, "Status", |ui| {
        if let Some(on) = tick(ui, app.globe.altitude, "Eye Altitude") {
            app.globe.altitude = on;
            save(app);
        }
    });
    if globe {
        row(ui, "Spin", |ui| {
            if let Some(on) = tick(ui, app.globe.spin, "Turn slowly") {
                (app.globe.spin, app.globe.turned) = (on, 0.0);
            }
            if app.globe.spin
                && let Some(n) = pick(ui, app.globe.speed, &[(0, "Slow"), (1, "Medium"), (2, "Fast")])
            {
                app.globe.speed = n;
                save(app);
            }
        });
    }
    row(ui, "Fly to", |ui| {
        if ui.small_button(tl!("Cambodia")).clicked() {
            run(app, "map.zoomToExtent", json!({"extent": [102.3, 9.9, 107.7, 14.7]}));
        }
        if ui.small_button(tl!("Whole Earth")).clicked() {
            whole(app);
        }
        if ui.small_button(tl!("North Up")).on_hover_text(tl!("Faces north and looks straight down")).clicked() {
            run(app, "map.resetNorth", json!({}));
        }
    });
}

/// The ground standing up, and how much higher than it is.
fn terrain(app: &mut RustGisApp, ui: &mut Ui, on: bool, look: &dyn Fn(&mut RustGisApp, Value)) {
    row(ui, "Terrain", |ui| {
        if let Some(to) = tick(ui, on, "3D") {
            if to && app.session.map().view.terrain.is_none() {
                let tiles = crate::mapview::TERRAIN_TILES;
                run(app, "map.terrain", json!({"tiles": tiles, "encoding": "terrarium", "exaggeration": 5}));
            }
            look(app, json!({"relief": to}));
            // Hills show best from the side.
            if to && app.session.map().camera.pitch < 1.0 {
                crate::mapview::tilt_by(app, 50.0);
            }
        }
        if !on {
            return;
        }
        let high = app.session.map().view.terrain.as_ref().map_or(1.0, |t| t.exaggeration);
        if let Some(to) = pick(ui, high, &[(1.0, "1×"), (3.0, "3×"), (5.0, "5×"), (10.0, "10×"), (20.0, "20×")]) {
            run(app, "map.terrain", json!({"exaggeration": to}));
        }
    });
}

/// The whole Earth in view, about where the view is.
fn whole(app: &mut RustGisApp) {
    if !app.session.map().projection.is_globe() {
        run(app, "map.zoomWorld", Value::Null);
        return;
    }
    let (w, h) = app.session.view_size;
    let m = app.session.map_mut();
    let lat = m.camera.center_lonlat().y.to_radians().cos().max(0.05);
    // The disc at nine tenths of the view: its radius in points is the Earth's over the ground
    // each covers, a little less for being seen from nearby.
    m.camera.res = rustgis_engine::geom::MERCATOR_R * 0.83 / (0.45 * w.min(h).max(50.0)) / lat;
    app.session.record_extent();
}

/// The day's light and the night's shade: off, now, or an hour and a season chosen.
fn sunlight(app: &mut RustGisApp, ui: &mut Ui, sun: Option<f64>) {
    row(ui, "Sunlight", |ui| {
        if ui.selectable_label(sun.is_none(), tl!("Off")).clicked() {
            run(app, "map.effects", json!({"sunTime": null}));
        }
        if ui.selectable_label(false, tl!("Now")).on_hover_text(tl!("Day and night as they are at this moment")).clicked() {
            run(app, "map.effects", json!({"sunTime": now()}));
        }
        // The equinox and the solstices: how the light reaches the poles.
        for (name, tip, month, day) in [
            ("Mar", "20 March: the equinox", 3, 20),
            ("Jun", "21 June: the northern solstice", 6, 21),
            ("Sep", "22 September: the equinox", 9, 22),
            ("Dec", "21 December: the southern solstice", 12, 21),
        ] {
            let start = day_start(sun.unwrap_or_else(now), month, day);
            let on = sun.is_some_and(|s| (start..start + 86_400.0).contains(&(s + LOCAL_HOURS * 3600.0)));
            if ui.selectable_label(on, tl!(name)).on_hover_text(tl!(tip)).clicked() {
                let hour = sun.map_or(12.0 * 3600.0, |s| (s + LOCAL_HOURS * 3600.0).rem_euclid(86_400.0));
                run(app, "map.effects", json!({"sunTime": start + hour - LOCAL_HOURS * 3600.0}));
            }
        }
    });
    if let Some(s) = sun {
        row(ui, "Hour", |ui| {
            let local = s + LOCAL_HOURS * 3600.0;
            let day = (local / 86_400.0).floor() * 86_400.0;
            let mut hour = (local - day) / 3600.0;
            ui.spacing_mut().slider_width = 150.0;
            let clock = |v: f64, _: std::ops::RangeInclusive<usize>| {
                let m = (v * 60.0).round() as i64;
                format!("{:02}:{:02}", m / 60 % 24, m % 60)
            };
            let r = ui.add(egui::Slider::new(&mut hour, 0.0..=23.99).custom_formatter(clock));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tl!("Hour")));
            if crate::widgets::changed(&r) {
                crate::widgets::one_step_per_press(app, &r);
                run(app, "map.effects", json!({"sunTime": day + hour * 3600.0 - LOCAL_HOURS * 3600.0}));
            }
            ui.label(egui::RichText::new(tl!("Cambodia time")).small());
        });
    }
}

/// The start of a day (seconds since 1970) in the year that `t` is in.
fn day_start(t: f64, month: i64, day: i64) -> f64 {
    let year = 1970 + (t / 31_556_952.0).floor() as i64;
    // Days from 1970-01-01 (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    ((era * 146_097 + doe - 719_468) * 86_400) as f64
}

/// Turns the globe by what the time since the last frame asks for, while it spins and nothing
/// else moves it.
pub(crate) fn spin(app: &mut RustGisApp, ctx: &egui::Context, time: f64) {
    if !app.globe.spin || !app.session.map().projection.is_globe() {
        return;
    }
    let since = time - app.globe.turned;
    app.globe.turned = time;
    ctx.request_repaint();
    if ctx.input(|i| i.pointer.any_down()) || !(0.0..0.5).contains(&since) {
        return;
    }
    let turn = SPEEDS[app.globe.speed.min(2)] * since;
    let c = app.session.map().camera.center_lonlat();
    // West to east, as the Earth turns: the place under the eye moves west.
    let lon = (c.x - turn + 180.0).rem_euclid(360.0) - 180.0;
    crate::mapview::follow(app, Coord::new(lon, c.y), time);
}

/// How high an eye with a 60° field of view would be to see as much ground as the view does.
fn eye_altitude(ground_res: f64, height: f64) -> f64 {
    ground_res * height / (2.0 * 30f64.to_radians().tan())
}

/// The eye's altitude at the foot of the map, right of the scale bar, and the overview map above
/// it.
pub(crate) fn overlay(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, rect: Rect, t: &Tokens) {
    if rect.height() < 160.0 || rect.width() < 260.0 {
        return;
    }
    if app.globe.altitude && app.session.map().projection.is_globe() {
        let high = eye_altitude(app.session.map().ground_res(), f64::from(rect.height()));
        let said = crate::measure_units::distance(high, app.ui.measurement_imperial);
        let said = crate::i18n::fmt("Eye altitude {height}", &[("height", &said)]);
        let g = p.layout_no_wrap(said, regular(10.5), t.text);
        let at = pos2(rect.min.x + 178.0, rect.max.y - 36.0);
        // (The scale bar is at most about 150 points long.)
        if at.x + g.size().x + 60.0 < rect.max.x {
            let r = Rect::from_min_size(at, g.size() + vec2(12.0, 8.0));
            p.rect_filled(r, 5.0, t.ribbon.gamma_multiply(0.85));
            p.galley(r.min + vec2(6.0, 4.0), g, t.text);
        }
    }
    if app.globe.overview {
        overview(app, ui, p, rect, t);
    }
}

/// The world in Web Mercator, drawn once.
fn world(app: &mut RustGisApp, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    if app.globe.world.is_none() {
        let (w, h) = (640.0, 640.0 * REACH / HALF);
        let mut map = Map::new("Overview");
        map.graticule = false;
        map.projection = Projection::WebMercator;
        map.camera = Camera { center: Coord::new(0.0, 0.0), res: 2.0 * HALF / w, bearing: 0.0, pitch: 0.0, isometric: false };
        let v = render::View { width: w, height: h, pixels_per_point: 2.0, camera: map.camera, sky: false };
        let r = render::render(&mut map, &v)?;
        let img = egui::ColorImage::from_rgba_premultiplied([r.pixmap.width() as usize, r.pixmap.height() as usize], r.pixmap.data());
        app.globe.world = Some(ctx.load_texture("globe_overview", img, egui::TextureOptions::LINEAR));
    }
    app.globe.world.clone()
}

/// The world, or the region about the view, with the view's box and middle on it. A click or a
/// drag on it moves the map there.
fn overview(app: &mut RustGisApp, ui: &mut Ui, p: &egui::Painter, rect: Rect, t: &Tokens) {
    let Some(tex) = world(app, ui.ctx()) else { return };
    let w = WIDTHS[app.globe.width.min(2)].min(rect.width() * 0.45);
    let size = vec2(w, w * (REACH / HALF) as f32);
    let r = Rect::from_min_size(pos2(rect.min.x + 10.0, rect.max.y - 50.0 - size.y), size);
    if r.min.y < rect.min.y + 60.0 {
        return;
    }
    let mid = app.session.map().camera.center_lonlat();
    let merc = |c: Coord| rustgis_engine::geom::lonlat_to_merc(c);
    let at = merc(mid);
    // What of the world shows: all of it, or a quarter about the view.
    let k = if app.globe.near { 0.25 } else { 1.0 };
    let (half_x, half_y) = (HALF * k, REACH * k);
    let c = Coord::new(at.x.clamp(-HALF + half_x, HALF - half_x), at.y.clamp(-REACH + half_y, REACH - half_y));
    let uv = |x: f64, y: f64| pos2(((x + HALF) / (2.0 * HALF)) as f32, ((REACH - y) / (2.0 * REACH)) as f32);
    p.rect_filled(r.expand(2.0), 4.0, t.border_strong);
    let shown = Rect::from_min_max(uv(c.x - half_x, c.y + half_y), uv(c.x + half_x, c.y - half_y));
    p.image(tex.id(), r, shown, Color32::WHITE);
    let place = |m: Coord| -> Pos2 {
        pos2(
            r.center().x + ((m.x - c.x) / half_x) as f32 * r.width() / 2.0,
            r.center().y - ((m.y - c.y) / half_y) as f32 * r.height() / 2.0,
        )
    };
    let q = p.with_clip_rect(r.intersect(p.clip_rect()));
    let red = Color32::from_rgb(0xE0, 0x24, 0x24);
    // The view's box, by places in it, their longitudes counted from its middle.
    let (mut west, mut east, mut south, mut north) = (0.0f64, 0.0f64, mid.y, mid.y);
    for i in 0..=12 {
        for j in 0..=12 {
            let s = rect.min + vec2(rect.width() * i as f32 / 12.0, rect.height() * j as f32 / 12.0);
            if let Some(c) = crate::mapview::screen_to_lonlat(app, rect, s).filter(|c| c.is_finite()) {
                let d = (c.x - mid.x + 180.0).rem_euclid(360.0) - 180.0;
                (west, east) = (west.min(d), east.max(d));
                (south, north) = (south.min(c.y), north.max(c.y));
            }
        }
    }
    let (south, north) = (south.max(-85.0), north.min(85.0));
    for turn in [-360.0, 0.0, 360.0] {
        let edge = |x: f64, y: f64| place(Coord::new((mid.x + x + turn) / 180.0 * HALF, merc(Coord::new(0.0, y)).y));
        let b = Rect::from_two_pos(edge(west, north), edge(east, south));
        q.rect_stroke(b, 0.0, Stroke::new(1.4, red), egui::StrokeKind::Middle);
    }
    let m = place(at);
    q.line_segment([m - vec2(5.0, 0.0), m + vec2(5.0, 0.0)], Stroke::new(1.4, red));
    q.line_segment([m - vec2(0.0, 5.0), m + vec2(0.0, 5.0)], Stroke::new(1.4, red));
    let resp = ui
        .interact(r, egui::Id::unique("globe_overview"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Crosshair)
        .on_hover_text(tl!("Click to move the map there"));
    if (resp.clicked() || resp.drag_stopped() || resp.dragged())
        && let Some(at) = resp.interact_pointer_pos()
    {
        let m = Coord::new(
            c.x + f64::from((at.x - r.center().x) / r.width() * 2.0) * half_x,
            c.y - f64::from((at.y - r.center().y) / r.height() * 2.0) * half_y,
        );
        let to = rustgis_engine::geom::merc_to_lonlat(Coord::new(m.x.clamp(-HALF, HALF), m.y.clamp(-REACH, REACH)));
        // (In the region's map a drag would move what it is dragged over: a click only.)
        if !app.globe.near || resp.clicked() {
            crate::mapview::follow(app, to, ui.input(|i| i.time));
        }
        if !resp.dragged() {
            app.session.record_extent();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seasons_day_starts_in_the_years_own_calendar() {
        // 2026-12-23 00:00 UTC.
        let t = 1_797_984_000.0;
        assert_eq!(day_start(t, 12, 23), t);
        // 2026-03-20 and 2026-06-21.
        assert_eq!(day_start(t, 3, 20), 1_773_964_800.0);
        assert_eq!(day_start(t, 6, 21), 1_782_000_000.0);
    }

    #[test]
    fn the_eye_is_higher_over_more_ground() {
        assert!((eye_altitude(1.0, 1000.0) - 866.025).abs() < 0.01);
    }

    #[test]
    fn a_first_choice_turns_on_only_itself_and_the_spin_turns_the_globe_west() {
        let mut app = RustGisApp::with_sample();
        run(&mut app, "map.viewMode", json!({"mode": "global"}));
        assert!(app.session.map().view.earth.as_ref().is_some_and(|l| l.labels && l.circles));
        run(&mut app, "map.zoomToExtent", json!({"extent": [102.3, 9.9, 107.7, 14.7]}));
        let was = app.session.map().camera.center_lonlat();
        let ctx = egui::Context::default();
        app.globe.spin = true;
        app.globe.turned = 10.0;
        spin(&mut app, &ctx, 10.1);
        let is = app.session.map().camera.center_lonlat();
        assert!((was.x - is.x - 0.5).abs() < 1e-6 && (was.y - is.y).abs() < 1e-9, "{was:?} {is:?}");
        whole(&mut app);
        assert!(app.session.map().camera.res > 5_000.0);
    }
}
