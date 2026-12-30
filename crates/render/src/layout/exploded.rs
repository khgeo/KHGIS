//! Exploded layer diagrams: a map's layers around a centre, each drawn on a slab of its own and
//! stacked apart in an oblique view, the whole map at the bottom. The slabs are drawn once
//! ([`draw_slabs`]) and stacked as often as the view changes ([`compose`]): turning, tilting or
//! spreading them needs no new drawing of the map.

use super::*;
use rustgis_map::layout::{Exploded, MAX_SLABS, Slab, SlabShape};
use tiny_skia::{FilterQuality, Pattern, SpreadMode};

/// Where the whole map's slab takes its imagery from when asked for aerial imagery.
const IMAGERY: (&str, &str, &str) = (
    "Esri World Imagery",
    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    "Esri, Maxar, Earthstar Geographics, and the GIS User Community",
);

/// What one slab shows: its name, the layers drawn on it (ids), and whether it is the whole map
/// (with its basemap and tiles) rather than its layers alone on white.
#[derive(Clone, Debug, PartialEq)]
pub struct SlabSource {
    pub name: String,
    pub layers: Vec<u32>,
    pub whole: bool,
    /// Its colour: its frame, the dot by its name and its edge take it.
    pub color: Rgba,
}

/// A slab drawn: its name, its colour and its square picture, north up.
pub struct SlabPicture {
    pub name: String,
    pub color: Rgba,
    pub pixmap: Pixmap,
}

/// The colours slabs take when their layer has none to give (a raster, a table), in turn.
const SLAB_COLORS: [Rgba; 10] = [
    Rgba::rgb(0xFF, 0x8A, 0x3D),
    Rgba::rgb(0x3F, 0x8F, 0x3A),
    Rgba::rgb(0xF2, 0xC1, 0x4E),
    Rgba::rgb(0x3D, 0x8F, 0xD1),
    Rgba::rgb(0xD9, 0xB3, 0x6A),
    Rgba::rgb(0x7F, 0xB8, 0x5A),
    Rgba::rgb(0xA8, 0x83, 0x5A),
    Rgba::rgb(0xD8, 0x9C, 0x78),
    Rgba::rgb(0x8A, 0x5A, 0x3C),
    Rgba::rgb(0xE4, 0x96, 0x35),
];
/// The whole map's slab: the colour of a satellite surface.
const WHOLE_COLOR: Rgba = Rgba::rgb(0x9F, 0xB7, 0xA0);

/// A slab's colour: the whole map's own, or its first layer's (its fill, or a line's stroke), or
/// the `i`th of a palette where the layer has none.
pub fn slab_color(map: &Map, layers: &[u32], whole: bool, i: usize) -> Rgba {
    if whole {
        return WHOLE_COLOR;
    }
    let from_layer = layers.first().and_then(|id| map.layers.iter().find(|l| l.id == *id)).and_then(|l| {
        if l.is_raster() || l.dataset.features.is_empty() {
            return None;
        }
        let s = l.symbol(0);
        let c = if l.geometry_type() == rustgis_data::GeometryType::Polyline || s.fill.a() < 40 { s.stroke } else { s.fill };
        (c.a() >= 40).then(|| Rgba::rgb(c.r(), c.g(), c.b()))
    });
    from_layer.unwrap_or(SLAB_COLORS[i % SLAB_COLORS.len()])
}

/// The slabs of `slabs` on `map` (each layer the map shows, top first, when none are given), its
/// layers found by name, and the whole map under them when `composite`. At most [`MAX_SLABS`].
pub fn slab_sources(map: &Map, slabs: &[Slab], composite: bool) -> Vec<SlabSource> {
    let room = MAX_SLABS - usize::from(composite);
    let mut out: Vec<SlabSource> = if slabs.is_empty() {
        map.layers
            .iter()
            .filter(|l| map.shows(l))
            .take(room)
            .enumerate()
            .map(|(i, l)| SlabSource { name: l.name.clone(), layers: vec![l.id], whole: false, color: slab_color(map, &[l.id], false, i) })
            .collect()
    } else {
        slabs
            .iter()
            .take(room)
            .enumerate()
            .map(|(i, s)| {
                let layers: Vec<u32> = s.layers.iter().filter_map(|n| map.layer_by_name(n).map(|l| l.id)).collect();
                let color = slab_color(map, &layers, false, i);
                SlabSource { name: s.name.clone(), layers, whole: false, color }
            })
            .collect()
    };
    if composite {
        let mut all: Vec<u32> = out.iter().flat_map(|s| s.layers.iter().copied()).collect();
        all.dedup();
        out.push(SlabSource { name: "All together".into(), layers: all, whole: true, color: WHOLE_COLOR });
    }
    out
}

/// The camera that draws a slab `side_pt` points wide: at `around`'s centre, north up and flat,
/// `radius_m` metres from the centre to each side.
pub fn slab_camera(map: &Map, around: &rustgis_map::Camera, radius_m: f64, side_pt: f64) -> rustgis_map::Camera {
    let per_unit = (map.ground_res_at(around) / around.res.max(1e-12)).max(1e-12);
    let res = (2.0 * radius_m / side_pt.max(1.0) / per_unit).max(1e-12);
    rustgis_map::Camera { res, bearing: 0.0, pitch: 0.0, isometric: false, ..*around }
}

/// The radius a diagram takes unless given one: half the narrower side of a view `w` × `h`
/// points drawn by `camera`, on the ground (metres).
pub fn view_radius(map: &Map, camera: &rustgis_map::Camera, w: f64, h: f64) -> f64 {
    map.ground_res_at(camera) * w.min(h) / 2.0
}

/// Runs `f` with only `layers` shown; unless `whole`, on `paper` (no basemap, tiles or graticule),
/// and with aerial imagery under it when `imagery`; then puts the map back as it was.
fn with_slab<R>(map: &mut Map, layers: &[u32], (whole, on): (bool, Rgba), imagery: bool, f: impl FnOnce(&mut Map) -> R) -> R {
    let shown: Vec<bool> = map.layers.iter().map(|l| l.visible).collect();
    let tiles: Vec<bool> = map.tiles.iter().map(|t| t.visible).collect();
    let (basemap, paper, graticule) = (map.basemap, map.paper, map.graticule);
    for l in &mut map.layers {
        l.visible = layers.contains(&l.id);
    }
    if !whole {
        for t in &mut map.tiles {
            t.visible = false;
        }
        (map.basemap, map.paper, map.graticule) = (rustgis_map::Basemap::Blank, Some(on), false);
    }
    let added = imagery && whole;
    if added {
        let mut t = rustgis_map::TileLayer::new(IMAGERY.0, rustgis_map::TileKind::Raster, IMAGERY.1);
        t.attribution = IMAGERY.2.to_string();
        t.max_zoom = 19;
        // Under everything the map has.
        map.tiles.push(t);
    }
    let out = f(map);
    if added {
        map.tiles.pop();
    }
    for (l, v) in map.layers.iter_mut().zip(shown) {
        l.visible = v;
    }
    for (t, v) in map.tiles.iter_mut().zip(tiles) {
        t.visible = v;
    }
    (map.basemap, map.paper, map.graticule) = (basemap, paper, graticule);
    out
}

/// What [`draw_slabs`] drew: the slabs, the credits their tiles ask for, and whether tiles or
/// streamed layers were still on their way (drawing again later shows more).
pub struct DrawnSlabs {
    pub slabs: Vec<SlabPicture>,
    pub attribution: Vec<String>,
    pub pending: bool,
}

/// Draws each of `sources` on `map` with `camera` (see [`slab_camera`]), `side_pt` points square
/// at `ppp` pixels a point, labels included, waiting for tiles when `wait` (a page to export).
pub fn draw_slabs(
    map: &mut Map,
    camera: rustgis_map::Camera,
    (side_pt, ppp): (f64, f64),
    sources: &[SlabSource],
    imagery: bool,
    wait: bool,
) -> Result<DrawnSlabs, String> {
    draw_on(map, camera, (side_pt, ppp), sources, imagery, wait, Rgba::rgb(255, 255, 255))
}

/// [`draw_slabs`] with nothing under each layer but the whole map's: what a layer doesn't cover is
/// clear. Each is drawn on white and on black, and what differs is seen through.
pub fn draw_clear_slabs(
    map: &mut Map,
    camera: rustgis_map::Camera,
    (side_pt, ppp): (f64, f64),
    sources: &[SlabSource],
    imagery: bool,
) -> Result<DrawnSlabs, String> {
    let mut out = draw_on(map, camera, (side_pt, ppp), sources, imagery, false, Rgba::rgb(255, 255, 255))?;
    let apart: Vec<SlabSource> = sources.iter().filter(|s| !s.whole).cloned().collect();
    let dark = draw_on(map, camera, (side_pt, ppp), &apart, false, false, Rgba::rgb(0, 0, 0))?;
    out.pending |= dark.pending;
    let clear = out.slabs.iter_mut().zip(sources).filter(|(_, s)| !s.whole).map(|(p, _)| p);
    for (light, dark) in clear.zip(&dark.slabs) {
        for (l, d) in light.pixmap.pixels_mut().iter_mut().zip(dark.pixmap.pixels()) {
            let (lc, dc) = ([l.red(), l.green(), l.blue()], [d.red(), d.green(), d.blue()]);
            let through = lc.iter().zip(dc).map(|(l, d)| l.saturating_sub(d)).min().unwrap_or(0);
            let a = 255 - through;
            if let Some(c) = tiny_skia::PremultipliedColorU8::from_rgba(dc[0].min(a), dc[1].min(a), dc[2].min(a), a) {
                *l = c;
            }
        }
    }
    Ok(out)
}

fn draw_on(
    map: &mut Map,
    camera: rustgis_map::Camera,
    (side_pt, ppp): (f64, f64),
    sources: &[SlabSource],
    imagery: bool,
    wait: bool,
    paper: Rgba,
) -> Result<DrawnSlabs, String> {
    let view = View { width: side_pt, height: side_pt, pixels_per_point: ppp, camera, sky: false };
    let mut out = DrawnSlabs { slabs: Vec::new(), attribution: Vec::new(), pending: false };
    for s in sources {
        let mut failed = None;
        let img = with_slab(map, &s.layers, (s.whole, paper), imagery, |m| {
            if wait {
                crate::complete(m, &view, false, &mut failed, &Env::default())
            } else {
                crate::render_cpu(m, &view, false, false, &mut failed, &Env::default())
            }
        });
        let img = img.ok_or_else(|| format!("could not draw the slab '{}'", s.name))?;
        out.pending |= img.tiles_pending || img.data_pending;
        let crate::Rendered { pixmap, labels, unplaced, label_layers, attribution, .. } = img;
        let mut pm = Canvas::from_pixmap(pixmap);
        crate::draw_labels(&mut pm, (&unplaced, &labels, &label_layers), ppp as f32);
        for a in attribution {
            if !out.attribution.contains(&a) {
                out.attribution.push(a);
            }
        }
        out.slabs.push(SlabPicture { name: s.name.clone(), color: s.color, pixmap: pm.into_pixmap() });
    }
    Ok(out)
}

/// How the slabs are stacked.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplodedLook {
    /// The gap between slabs as a share of their width, how far the view looks down (degrees,
    /// 90 straight down) and how far the slabs are turned (degrees, clockwise).
    pub spacing: f32,
    pub tilt: f32,
    pub rotation: f32,
    pub shape: SlabShape,
    pub guides: bool,
    pub labels: bool,
    /// The guides', leaders' and labels' colour.
    pub ink: Rgba,
    /// The slab the others fade behind (hovered), and the one lifted out of the stack (picked).
    pub focus: Option<usize>,
    pub lifted: Option<usize>,
    /// A line under the diagram (its place and radius, the credits).
    pub caption: String,
    /// Each slab's opacity, top first (none given: all opaque).
    pub opacity: Vec<f32>,
}

impl ExplodedLook {
    pub fn of(x: &Exploded) -> ExplodedLook {
        ExplodedLook {
            spacing: x.spacing as f32,
            tilt: x.tilt as f32,
            rotation: x.rotation as f32,
            shape: x.shape,
            guides: x.guides,
            labels: x.labels,
            ink: x.color.unwrap_or(INK),
            focus: None,
            lifted: None,
            caption: String::new(),
            opacity: Vec::new(),
        }
    }
}

/// Where [`compose`] put the slabs, to find the one under the pointer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExplodedPlaces {
    /// Each slab's centre (pixels), top slab first.
    pub centers: Vec<(f32, f32)>,
    /// Half a slab's width, the view's squash (the sine of its tilt) and the slabs' turn (radians).
    pub radius: f32,
    pub squash: f32,
    pub turn: f32,
    pub square: bool,
}

impl ExplodedPlaces {
    /// The slab drawn at `(x, y)` (pixels), the top one where they overlap.
    pub fn slab_at(&self, x: f32, y: f32) -> Option<usize> {
        let (s, c) = self.turn.sin_cos();
        let r = self.radius;
        self.centers.iter().position(|&(cx, cy)| {
            let (dx, dy) = (x - cx, (y - cy) / self.squash.max(1e-3));
            let (lx, ly) = (c * dx + s * dy, -s * dx + c * dy);
            if self.square { lx.abs() <= r && ly.abs() <= r } else { lx * lx + ly * ly <= r * r }
        })
    }

    /// The transform that draws a slab's local shape (centred on 0, `radius` from it) at slab `i`'s
    /// place, `drop` pixels lower.
    fn transform(&self, i: usize, drop: f32) -> Transform {
        let (cx, cy) = self.centers.get(i).copied().unwrap_or_default();
        Transform::from_translate(cx, cy + drop).pre_scale(1.0, self.squash).pre_rotate(self.turn.to_degrees())
    }

    /// The point of slab `i` furthest right on screen, where its label's leader starts.
    fn right_edge(&self, i: usize) -> (f32, f32) {
        let t = self.transform(i, 0.0);
        let r = self.radius;
        if self.square {
            let mut best = (f32::MIN, 0.0);
            for (x, y) in [(-r, -r), (r, -r), (r, r), (-r, r)] {
                let mut p = [tiny_skia::Point::from_xy(x, y)];
                t.map_points(&mut p);
                if p[0].x > best.0 {
                    best = (p[0].x, p[0].y);
                }
            }
            best
        } else {
            let (cx, cy) = self.centers.get(i).copied().unwrap_or_default();
            (cx + r, cy)
        }
    }
}

/// A slab's shape, centred on 0, `r` from it to each side.
fn slab_path(shape: SlabShape, r: f32) -> Option<tiny_skia::Path> {
    match shape {
        SlabShape::Circle => PathBuilder::from_circle(0.0, 0.0, r),
        SlabShape::Square => Rect::from_xywh(-r, -r, 2.0 * r, 2.0 * r).map(PathBuilder::from_rect),
    }
}

/// Stacks `slabs` (top first) in `area` of `pm` as `look` asks, at `ppp` pixels a point: each
/// slab's edge and shadow under it, its picture cut to its shape, the guides through their edges,
/// and each one's number and name beside it. Where they went, for the pointer.
pub fn compose(pm: &mut Canvas, area: Rect, slabs: &[SlabPicture], look: &ExplodedLook, ppp: f32) -> ExplodedPlaces {
    let n = slabs.len();
    if n == 0 {
        return ExplodedPlaces::default();
    }
    let squash = look.tilt.clamp(5.0, 90.0).to_radians().sin().max(0.05);
    let turn = look.rotation.to_radians();
    let square = look.shape == SlabShape::Square;
    // How much wider than a slab its outline is on screen when turned.
    let g = if square { turn.cos().abs() + turn.sin().abs() } else { 1.0 };
    let spacing = look.spacing.clamp(0.0, 3.0);
    let pad = 6.0 * ppp;
    let label_w = if look.labels { (area.width() * 0.3).clamp(80.0 * ppp, 210.0 * ppp).min(area.width() * 0.45) } else { 0.0 };
    let caption_h = if look.caption.trim().is_empty() { 0.0 } else { 12.0 * ppp };
    let (aw, ah) = ((area.width() - label_w - 2.0 * pad).max(1.0), (area.height() - 2.0 * pad - caption_h).max(1.0));
    let thick = 0.02;
    let lift = if look.lifted.is_some() { (0.4 * spacing).max(0.12) } else { 0.0 };
    let span = squash * g + (n as f32 - 1.0) * spacing + thick + lift;
    let d = (aw / g).min(ah / span.max(1e-3)).max(1.0);
    let r = d / 2.0;
    let cx = area.x() + pad + aw / 2.0;
    let top = area.y() + pad + (ah - span * d) / 2.0 + lift * d + squash * g * d / 2.0;
    let centers = (0..n)
        .map(|i| {
            let up = if look.lifted == Some(i) { lift * d } else { 0.0 };
            (cx, top + i as f32 * spacing * d - up)
        })
        .collect();
    let places = ExplodedPlaces { centers, radius: r, squash, turn, square };
    let ink = look.ink;
    // The guides, behind the slabs: dashed posts down the stack's corners (a round slab's left and
    // right sides), tying the slabs together.
    if look.guides && n > 1 {
        let corners = |i: usize| -> Vec<(f32, f32)> {
            if square {
                let t = places.transform(i, 0.0);
                [(-r, -r), (r, -r), (r, r), (-r, r)]
                    .iter()
                    .map(|&(x, y)| {
                        let mut p = [tiny_skia::Point::from_xy(x, y)];
                        t.map_points(&mut p);
                        (p[0].x, p[0].y)
                    })
                    .collect()
            } else {
                let (x, y) = places.centers.get(i).copied().unwrap_or_default();
                vec![(x - r, y), (x + r, y)]
            }
        };
        let (top_c, bottom_c) = (corners(0), corners(n - 1));
        let stroke = Stroke { width: 0.8 * ppp, dash: tiny_skia::StrokeDash::new(vec![5.0 * ppp, 4.0 * ppp], 0.0), ..Stroke::default() };
        for (a, b) in top_c.iter().zip(&bottom_c) {
            let mut pb = PathBuilder::new();
            pb.move_to(a.0, a.1);
            pb.line_to(b.0, b.1);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(ink, 0.5), &stroke, Transform::identity(), None);
            }
        }
    }
    let Some(local) = slab_path(look.shape, r) else { return places };
    for i in (0..n).rev() {
        let Some(slab) = slabs.get(i) else { continue };
        let own = look.opacity.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0);
        let alpha = look.focus.map_or(1.0, |f| if f == i { 1.0 } else { 0.25 }) * own;
        if alpha <= 0.01 {
            continue;
        }
        let at = |drop: f32| local.clone().transform(places.transform(i, drop));
        // The bottom slab (the whole map) is a thick block, the others thin plates.
        let depth = if i + 1 == n && n > 1 { thick * 3.0 } else { thick } * d;
        // A soft shadow, then the slab's side in a darker shade of its colour, then its face.
        for (drop, a) in [(depth * 2.4, 0.05), (depth * 1.5, 0.07)] {
            if let Some(p) = at(drop) {
                pm.fill_path(&p, &paint(Rgba::rgb(0, 0, 0), a * alpha), FillRule::Winding, Transform::identity(), None);
            }
        }
        let side = shade(slab.color, 0.62);
        let steps = ((depth / ppp).ceil() as usize).clamp(1, 24);
        for k in (1..=steps).rev() {
            if let Some(p) = at(depth * k as f32 / steps as f32) {
                pm.fill_path(
                    &p,
                    &paint(if k == steps { shade(slab.color, 0.45) } else { side }, alpha),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        let Some(face) = at(0.0) else { continue };
        pm.fill_path(&face, &paint(Rgba::rgb(0xFF, 0xFF, 0xFF), alpha), FillRule::Winding, Transform::identity(), None);
        let px_side = slab.pixmap.width().max(1) as f32;
        let to_local = Transform::from_row(d / px_side, 0.0, 0.0, d / px_side, -r, -r);
        let shader = Pattern::new(
            slab.pixmap.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            alpha,
            places.transform(i, 0.0).pre_concat(to_local),
        );
        let picture = tiny_skia::Paint { shader, anti_alias: true, ..tiny_skia::Paint::default() };
        pm.fill_path(&face, &picture, FillRule::Winding, Transform::identity(), None);
        // Its frame in its colour, bolder when pointed at or lifted.
        let picked = look.focus == Some(i) || look.lifted == Some(i);
        let outline = Stroke { width: if picked { 2.6 } else { 1.4 } * ppp, ..Stroke::default() };
        pm.stroke_path(&face, &paint(slab.color, alpha.max(0.35)), &outline, Transform::identity(), None);
    }
    // Each slab's name on a dark tag beside it, a dot of its colour first, led from its edge.
    if look.labels {
        let lx = area.x() + area.width() - label_w + 10.0 * ppp;
        let name_pt = 7.5 * 1.33 * ppp;
        let thin = Stroke { width: 0.8 * ppp, ..Stroke::default() };
        for (i, slab) in slabs.iter().enumerate() {
            let (ex, ey) = places.right_edge(i);
            let alpha = look.focus.map_or(1.0, |f| if f == i { 1.0 } else { 0.4 });
            let mut pb = PathBuilder::new();
            pb.move_to(ex + 2.0 * ppp, ey);
            pb.line_to(lx, ey);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(slab.color, 0.75 * alpha), &thin, Transform::identity(), None);
            }
            let dot_r = 0.36 * name_pt;
            let room = (label_w - 18.0 * ppp - 3.0 * dot_r).max(10.0);
            let name = fit_text(&format!("{:02}  {}", i + 1, slab.name), name_pt, room);
            let text_w = text::measure(&name, name_pt / 1.33, true);
            let (h, pad) = (name_pt * 1.75, 0.55 * name_pt);
            let w = pad + 2.0 * dot_r + 0.5 * name_pt + text_w + pad;
            if let Some(tag) = tiny_skia::Rect::from_xywh(lx, ey - h / 2.0, w, h).and_then(|b| rounded_rect(b, h / 2.0)) {
                pm.fill_path(&tag, &paint(Rgba::rgb(0x11, 0x17, 0x1F), 0.84 * alpha), FillRule::Winding, Transform::identity(), None);
            }
            if let Some(dot) = PathBuilder::from_circle(lx + pad + dot_r, ey, dot_r) {
                pm.fill_path(&dot, &paint(slab.color, alpha), FillRule::Winding, Transform::identity(), None);
            }
            let tx = lx + pad + 2.0 * dot_r + 0.5 * name_pt;
            text::text_at(pm, &name, tx, ey, name_pt, rgba_alpha(Rgba::rgb(0xFF, 0xFF, 0xFF), alpha), true, text::Align::Left, false);
        }
    }
    if caption_h > 0.0 {
        let pt = 6.0 * 1.33 * ppp;
        let line = fit_text(&look.caption, pt, area.width() - 2.0 * pad);
        text::text_at(
            pm,
            &line,
            area.x() + pad,
            area.y() + area.height() - pad - caption_h / 2.0,
            pt,
            rgba_alpha(ink, 0.7),
            false,
            text::Align::Left,
            false,
        );
    }
    places
}

/// `c` darkened to `k` of its brightness.
fn shade(c: Rgba, k: f32) -> Rgba {
    let f = |v: u8| (f32::from(v) * k).round().clamp(0.0, 255.0) as u8;
    Rgba::new(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// `c` with `a` of its opacity.
fn rgba_alpha(c: Rgba, a: f32) -> Rgba {
    Rgba::new(c.r(), c.g(), c.b(), (f32::from(c.a()) * a.clamp(0.0, 1.0)).round() as u8)
}

/// `s` cut with an ellipsis to fit `room` pixels at `px`.
fn fit_text(s: &str, px: f32, room: f32) -> String {
    if text::measure(s, px, false) <= room {
        return s.to_string();
    }
    let mut out: String = s.chars().collect();
    while !out.is_empty() && text::measure(&format!("{out}…"), px, false) > room {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

/// An exploded element of a page: its frame's map drawn on its slabs around the frame's centre,
/// `w` × `h` pixels at `ppp`; whether its tiles were still on their way.
pub(super) fn draw_exploded(
    map: &mut Map,
    x: &Exploded,
    (camera, fw, fh): (rustgis_map::Camera, f64, f64),
    (w, h, ppp): (f32, f32, f32),
    wait: bool,
) -> Result<(Pixmap, bool), String> {
    let radius = x.radius.unwrap_or_else(|| view_radius(map, &camera, fw, fh));
    let sources = slab_sources(map, &x.slabs, x.composite);
    if sources.is_empty() {
        return Err("no layer to draw".into());
    }
    // Each slab drawn about as wide as it will show.
    let side = f64::from(w.min(h / 1.2)).clamp(40.0, 2400.0) / f64::from(ppp.max(0.1));
    let cam = slab_camera(map, &camera, radius, side);
    let drawn = draw_slabs(map, cam, (side, f64::from(ppp)), &sources, x.imagery, wait)?;
    let mut pm = Canvas::new(w.max(1.0) as u32, h.max(1.0) as u32).ok_or("the diagram is too large")?;
    let mut look = ExplodedLook::of(x);
    let mut caption = format!("{} · radius {}", map.name, distance_text(radius));
    if !drawn.attribution.is_empty() {
        caption = format!("{caption} · {}", drawn.attribution.join(", "));
    }
    look.caption = caption;
    let area = Rect::from_xywh(0.0, 0.0, w.max(1.0), h.max(1.0)).ok_or("the diagram has no room")?;
    compose(&mut pm, area, &drawn.slabs, &look, ppp);
    Ok((pm.into_pixmap(), drawn.pending))
}

/// A distance in metres as a caption writes it: in kilometres from 1 km.
pub fn distance_text(m: f64) -> String {
    if m >= 1000.0 {
        let km = m / 1000.0;
        if km >= 10.0 { format!("{km:.0} km") } else { format!("{km:.1} km") }
    } else {
        format!("{m:.0} m")
    }
}

/// [`compose`] on a picture of its own, `w` × `h` pixels, transparent around the slabs: for an
/// interface showing the stack.
pub fn compose_pixmap(w: u32, h: u32, slabs: &[SlabPicture], look: &ExplodedLook, ppp: f32) -> Option<(Pixmap, ExplodedPlaces)> {
    let mut pm = Canvas::new(w.max(1), h.max(1))?;
    let area = Rect::from_xywh(0.0, 0.0, w.max(1) as f32, h.max(1) as f32)?;
    let places = compose(&mut pm, area, slabs, look, ppp);
    Some((pm.into_pixmap(), places))
}
