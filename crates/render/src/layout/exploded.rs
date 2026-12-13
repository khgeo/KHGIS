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
}

/// A slab drawn: its name and its square picture, north up.
pub struct SlabPicture {
    pub name: String,
    pub pixmap: Pixmap,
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
            .map(|l| SlabSource { name: l.name.clone(), layers: vec![l.id], whole: false })
            .collect()
    } else {
        slabs
            .iter()
            .take(room)
            .map(|s| SlabSource {
                name: s.name.clone(),
                layers: s.layers.iter().filter_map(|n| map.layer_by_name(n).map(|l| l.id)).collect(),
                whole: false,
            })
            .collect()
    };
    if composite {
        let mut all: Vec<u32> = out.iter().flat_map(|s| s.layers.iter().copied()).collect();
        all.dedup();
        out.push(SlabSource { name: "All together".into(), layers: all, whole: true });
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

/// Runs `f` with only `layers` shown; unless `whole`, on white (no basemap, tiles or graticule),
/// and with aerial imagery under it when `imagery`; then puts the map back as it was.
fn with_slab<R>(map: &mut Map, layers: &[u32], whole: bool, imagery: bool, f: impl FnOnce(&mut Map) -> R) -> R {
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
        (map.basemap, map.paper, map.graticule) = (rustgis_map::Basemap::Blank, None, false);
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
    let view = View { width: side_pt, height: side_pt, pixels_per_point: ppp, camera, sky: false };
    let mut out = DrawnSlabs { slabs: Vec::new(), attribution: Vec::new(), pending: false };
    for s in sources {
        let mut failed = None;
        let img = with_slab(map, &s.layers, s.whole, imagery, |m| {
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
        out.slabs.push(SlabPicture { name: s.name.clone(), pixmap: pm.into_pixmap() });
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
    // The guides, behind the slabs: down through their left and right edges and their centres.
    if look.guides && n > 1 {
        let (y0, y1) = (places.centers.first().map_or(0.0, |c| c.1), places.centers.last().map_or(0.0, |c| c.1));
        let half = g * r;
        let stroke = Stroke { width: 0.6 * ppp, dash: tiny_skia::StrokeDash::new(vec![3.0 * ppp, 3.0 * ppp], 0.0), ..Stroke::default() };
        for (x, a) in [(cx - half, 0.45), (cx, 0.25), (cx + half, 0.45)] {
            let mut pb = PathBuilder::new();
            pb.move_to(x, y0);
            pb.line_to(x, y1);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(ink, a), &stroke, Transform::identity(), None);
            }
        }
    }
    let Some(local) = slab_path(look.shape, r) else { return places };
    for i in (0..n).rev() {
        let Some(slab) = slabs.get(i) else { continue };
        let alpha = look.focus.map_or(1.0, |f| if f == i { 1.0 } else { 0.3 });
        let at = |drop: f32| local.clone().transform(places.transform(i, drop));
        // A soft shadow, then the slab's edge (its thickness), then its face.
        for (drop, a) in [(thick * d * 3.0, 0.05), (thick * d * 1.8, 0.07)] {
            if let Some(p) = at(drop) {
                pm.fill_path(&p, &paint(Rgba::rgb(0, 0, 0), a * alpha), FillRule::Winding, Transform::identity(), None);
            }
        }
        if let Some(p) = at(thick * d) {
            pm.fill_path(&p, &paint(Rgba::rgb(0xB9, 0xB6, 0xAE), alpha), FillRule::Winding, Transform::identity(), None);
        }
        let Some(face) = at(0.0) else { continue };
        pm.fill_path(&face, &paint(Rgba::rgb(0xFF, 0xFF, 0xFF), alpha), FillRule::Winding, Transform::identity(), None);
        let side = slab.pixmap.width().max(1) as f32;
        let to_local = Transform::from_row(d / side, 0.0, 0.0, d / side, -r, -r);
        let shader = Pattern::new(
            slab.pixmap.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            alpha,
            places.transform(i, 0.0).pre_concat(to_local),
        );
        let picture = tiny_skia::Paint { shader, anti_alias: true, ..tiny_skia::Paint::default() };
        pm.fill_path(&face, &picture, FillRule::Winding, Transform::identity(), None);
        let picked = look.focus == Some(i) || look.lifted == Some(i);
        let outline = Stroke { width: if picked { 1.6 } else { 0.7 } * ppp, ..Stroke::default() };
        let color = if picked { ink } else { Rgba::rgb(0x8A, 0x86, 0x7E) };
        pm.stroke_path(&face, &paint(color, alpha), &outline, Transform::identity(), None);
    }
    // Each slab's number and name, to the right, led from its edge.
    if look.labels {
        let lx = area.x() + area.width() - label_w + 10.0 * ppp;
        let step = spacing * d;
        let (name_pt, number_pt) = (8.0 * 1.33 * ppp, 6.0 * 1.33 * ppp);
        let thin = Stroke { width: 0.6 * ppp, ..Stroke::default() };
        for (i, slab) in slabs.iter().enumerate() {
            let (ex, ey) = places.right_edge(i);
            let alpha = look.focus.map_or(1.0, |f| if f == i { 1.0 } else { 0.45 });
            let mut pb = PathBuilder::new();
            pb.move_to(ex + 2.0 * ppp, ey);
            pb.line_to(lx - 4.0 * ppp, ey);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(ink, 0.55 * alpha), &thin, Transform::identity(), None);
            }
            if let Some(dot) = PathBuilder::from_circle(lx - 4.0 * ppp, ey, 1.6 * ppp) {
                pm.fill_path(&dot, &paint(ink, alpha), FillRule::Winding, Transform::identity(), None);
            }
            let room = (lx + label_w - 14.0 * ppp - lx).max(10.0);
            let name = fit_text(&slab.name, name_pt, room);
            // The number over the name when there is room between the slabs for both.
            if step >= 2.6 * name_pt || n == 1 {
                text::text_at(
                    pm,
                    &format!("{:02}", i + 1),
                    lx,
                    ey - 0.62 * name_pt,
                    number_pt,
                    rgba_alpha(ink, 0.6 * alpha),
                    false,
                    text::Align::Left,
                    false,
                );
                text::text_at(pm, &name, lx, ey + 0.45 * name_pt, name_pt, rgba_alpha(ink, alpha), false, text::Align::Left, false);
            } else {
                text::text_at(pm, &name, lx, ey, name_pt, rgba_alpha(ink, alpha), false, text::Align::Left, false);
            }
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
