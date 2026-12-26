//! An element's look ([`Look`]): drawn on a canvas of its own first, then adjusted, masked, given
//! its shadow, glow and outline and put on the page see-through and blended. And a map frame's
//! map let out past its edge.

use rustgis_data::Geometry;
use rustgis_map::layout::{Adjust, Element, Look, LookMask, MaskLayer};

use super::*;
use crate::effects::{running_blur, shadow_of};

/// Where a page is drawn: its pixels a millimetre, and its first pixel's place on the page.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) k: f64,
    pub(super) origin: (f64, f64),
}

impl Place {
    /// A point given as shares of `e`'s box, in pixels.
    fn of(&self, e: &Element, [u, v]: [f64; 2]) -> (f32, f32) {
        (((e.x + u * e.w) * self.k - self.origin.0) as f32, ((e.y + v * e.h) * self.k - self.origin.1) as f32)
    }
}

/// What a mask reads a layer's shapes from: the maps, and each map frame's place in them, camera
/// and size in points.
pub(super) struct Shapes<'a> {
    pub(super) maps: &'a mut [Map],
    pub(super) frames: &'a [(u32, usize, rustgis_map::Camera, f64, f64)],
    pub(super) env: &'a Env,
}

/// The canvas `e` is drawn on before its look puts it on `page`: one that keeps vectors when the
/// page does and nothing works on its pixels.
pub(super) fn own_canvas(page: &Canvas, look: &Look) -> Option<Canvas> {
    if look.works_pixels() { Canvas::new(page.width(), page.height()) } else { page.sub(page.width(), page.height()) }
}

/// Puts `own`, what `e` draws, on `page` as `look` says, only where `clip` (what the item under it
/// draws) is, if given. Whether heights it stands in are still on their way.
pub(super) fn put(
    page: &mut Canvas,
    own: Canvas,
    e: &Element,
    look: &Look,
    at: Place,
    layout: &Layout,
    shapes: &mut Shapes,
    clip: Option<Pixmap>,
) -> bool {
    let mut waits = false;
    let opacity = look.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return waits;
    }
    if !look.works_pixels() {
        page.place(own, Transform::identity(), opacity, look.blend, None);
        return waits;
    }
    let mut pm = own.into_pixmap();
    let ppp = (at.k / PT_PER_MM) as f32;
    adjust(&mut pm, &look.adjust, ppp);
    look_fx::over(&mut pm, e, look, at, ppp);
    if let Some(m) = &look.mask {
        let share = shown(m, e, (pm.width(), pm.height()), at, layout, shapes);
        cut(&mut pm, &share);
    }
    pm = look_fx::swung(pm, e, look, at);
    if let Some(s) = &look.sink
        && let Some((of, frame)) = under(e, layout, shapes)
        && let Some(map) = shapes.maps.get(frame.1)
    {
        let view = View { width: frame.3, height: frame.4, pixels_per_point: 1.0, camera: frame.2, sky: false };
        waits |= look_fx::sink(&mut pm, s, (of, map, view), at);
    }
    if let Some(under) = clip {
        let share: Vec<f32> = under.pixels().iter().map(|p| f32::from(p.alpha()) / 255.0).collect();
        cut(&mut pm, &share);
    }
    let soft = PixmapPaint { opacity, ..PixmapPaint::default() };
    for s in [look.shadow, look.glow].into_iter().flatten() {
        if let Some(p) = shadow_of(&pm, &s, ppp) {
            let (dx, dy) = ((s.offset_x * ppp).round() as i32, (s.offset_y * ppp).round() as i32);
            page.draw_pixmap(dx, dy, p.as_ref(), &soft, Transform::identity(), None);
        }
    }
    if let Some(o) = look.outline
        && let Some(p) = outline(&pm, o.color, (o.width * f64::from(ppp)) as f32)
    {
        page.draw_pixmap(0, 0, p.as_ref(), &soft, Transform::identity(), None);
    }
    page.place(Canvas::from_pixmap(pm), Transform::identity(), opacity, look.blend, None);
    waits
}

/// The map frame `e` stands over: the one about its middle, the topmost under it.
fn under<'a, 'b>(
    e: &Element,
    layout: &'a Layout,
    shapes: &Shapes<'b>,
) -> Option<(&'a Element, &'b (u32, usize, rustgis_map::Camera, f64, f64))> {
    let (x, y) = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let below = layout.elements.iter().take_while(|o| o.id != e.id);
    let on = below.filter(|o| o.visible && x >= o.x && x <= o.x + o.w && y >= o.y && y <= o.y + o.h);
    on.filter_map(|o| Some((o, shapes.frames.iter().find(|f| f.0 == o.id)?))).last()
}

/// Adjusts the colours of `pm`, then softens it.
fn adjust(pm: &mut Pixmap, a: &Adjust, ppp: f32) {
    if a.is_default() {
        return;
    }
    let a = a.clamped();
    if !(Adjust { blur: 0.0, ..a }).is_default() {
        // Neighbouring pixels often share a colour: worked out once.
        let mut last: Option<([u8; 4], [u8; 4])> = None;
        for px in pm.data_mut().as_chunks_mut::<4>().0 {
            if px[3] == 0 {
                continue;
            }
            if let Some((from, to)) = last
                && from == *px
            {
                *px = to;
                continue;
            }
            let from = *px;
            let alpha = f32::from(px[3]);
            let c = a.color([px[0], px[1], px[2]].map(|v| f32::from(v) / alpha));
            for (p, v) in px.iter_mut().zip(c) {
                *p = (v * alpha + 0.5) as u8;
            }
            last = Some((from, *px));
        }
    }
    let r = (a.blur as f32 * ppp / 2.0).round() as usize;
    if r > 0 {
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        for c in 0..4 {
            let mut v: Vec<f32> = pm.data().iter().skip(c).step_by(4).map(|v| f32::from(*v)).collect();
            for _ in 0..3 {
                running_blur(&mut v, w, h, r);
            }
            for (p, v) in pm.data_mut().iter_mut().skip(c).step_by(4).zip(v) {
                *p = (v + 0.5) as u8;
            }
        }
    }
}

/// Keeps `share` (0 to 1, a pixel each) of `pm`.
fn cut(pm: &mut Pixmap, share: &[f32]) {
    for (px, s) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(share) {
        if *s < 1.0 {
            for v in px {
                *v = (f32::from(*v) * s.max(0.0) + 0.5) as u8;
            }
        }
    }
}

/// A band `width` pixels wide round what `pm` draws, in `color`.
fn outline(pm: &Pixmap, color: Rgba, width: f32) -> Option<Pixmap> {
    if width <= 0.0 {
        return None;
    }
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let far = distance(pm.pixels().iter().map(|p| p.alpha() > 127), w, h);
    let mut out = Pixmap::new(pm.width(), pm.height())?;
    for (px, d) in out.pixels_mut().iter_mut().zip(far) {
        let a = (width + 0.5 - d.sqrt()).clamp(0.0, 1.0) * f32::from(color.a());
        if a > 0.5 {
            *px = tiny_skia::ColorU8::from_rgba(color.r(), color.g(), color.b(), a.round() as u8).premultiply();
        }
    }
    Some(out)
}

/// How far (squared, pixels) each pixel is from the nearest one `on`: Felzenszwalb and
/// Huttenlocher's transform, columns then rows.
fn distance(on: impl Iterator<Item = bool>, w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e12;
    let mut d: Vec<f32> = on.map(|v| if v { 0.0 } else { FAR }).collect();
    let n = w.max(h);
    let (mut f, mut v, mut z) = (vec![0f32; n], vec![0usize; n], vec![0f32; n + 1]);
    let mut line = |d: &mut [f32], from: usize, step: usize, len: usize| {
        for (i, x) in f.iter_mut().take(len).enumerate() {
            *x = d[from + i * step];
        }
        if f[..len].iter().all(|x| *x >= FAR) {
            return;
        }
        let mut k = 0;
        (v[0], z[0], z[1]) = (0, f32::NEG_INFINITY, f32::INFINITY);
        for q in 1..len {
            loop {
                let p = v[k];
                let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2 * (q - p)) as f32;
                if s <= z[k] && k > 0 {
                    k -= 1;
                    continue;
                }
                if s <= z[k] {
                    v[0] = q;
                } else {
                    k += 1;
                    (v[k], z[k]) = (q, s);
                }
                z[k + 1] = f32::INFINITY;
                break;
            }
        }
        let mut k = 0;
        for q in 0..len {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            d[from + q * step] = (q.abs_diff(p) * q.abs_diff(p)) as f32 + f[p];
        }
    };
    for x in 0..w {
        line(&mut d, x, w, h);
    }
    for y in 0..h {
        line(&mut d, y * w, 1, w);
    }
    d
}

/// How much of each pixel of a `size` page the mask `m` of `e` shows, 0 to 1.
fn shown(m: &LookMask, e: &Element, size: (u32, u32), at: Place, layout: &Layout, shapes: &mut Shapes) -> Vec<f32> {
    let n = size.0 as usize * size.1 as usize;
    let mut out = vec![if m.starts_shown() { 1.0f32 } else { 0.0 }; n];
    if let Some(l) = &m.layer
        && let Some(mask) = layer_shapes(l, e, size, at, layout, shapes)
    {
        for (o, v) in out.iter_mut().zip(mask.data()) {
            *o = f32::from(*v) / 255.0;
        }
    }
    let mut one = Mask::new(size.0, size.1);
    // Marks alike one after another (a brush's strokes) are drawn as one.
    let mut i = 0;
    while let Some(first) = m.marks.get(i) {
        let Some(mask) = &mut one else { break };
        mask.data_mut().fill(0);
        while let Some(mark) = m.marks.get(i).filter(|k| k.hide == first.hide) {
            i += 1;
            let pts: Vec<(f32, f32)> = mark.points.iter().map(|p| at.of(e, *p)).collect();
            mark_on(mask, &pts, (mark.width * at.k) as f32);
        }
        for (o, v) in out.iter_mut().zip(mask.data()) {
            let v = f32::from(*v) / 255.0;
            *o = if first.hide { *o * (1.0 - v) } else { o.max(v) };
        }
    }
    let r = (m.feather * at.k / 2.0).round() as usize;
    if r > 0 {
        for _ in 0..3 {
            running_blur(&mut out, size.0 as usize, size.1 as usize, r);
        }
    }
    if m.invert {
        out.iter_mut().for_each(|v| *v = 1.0 - *v);
    }
    out
}

/// Draws a mark: the closed shape through `pts`, or a stroke `width` pixels wide along them.
fn mark_on(mask: &mut Mask, pts: &[(f32, f32)], width: f32) {
    let Some(first) = pts.first() else { return };
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    pts.iter().skip(1).for_each(|p| pb.line_to(p.0, p.1));
    if width > 0.0 {
        if pts.len() == 1 {
            // A dab.
            pb.line_to(first.0 + 0.01, first.1);
        }
        if let Some(p) = pb.finish().and_then(|p| p.stroke(&round_pen(width), 1.0)) {
            mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
        }
        return;
    }
    pb.close();
    if let Some(p) = pb.finish() {
        mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
    }
}

fn round_pen(width: f32) -> Stroke {
    Stroke { width, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() }
}

/// A layer's shapes as its map frame places them on the page, grown as asked.
fn layer_shapes(l: &MaskLayer, e: &Element, size: (u32, u32), at: Place, layout: &Layout, shapes: &mut Shapes) -> Option<Mask> {
    let own = matches!(e.kind, ElementKind::MapFrame { .. }).then_some(e.id);
    let id = l.frame.or(own).or_else(|| layout.first_frame())?;
    let frame = layout.element(id)?;
    let &(_, mi, cam, fw, fh) = shapes.frames.iter().find(|f| f.0 == id)?;
    let map = shapes.maps.get_mut(mi)?;
    let view = View { width: fw, height: fh, pixels_per_point: 1.0, camera: cam, sky: false };
    let scale = map.ground_res_at(&cam) / rustgis_geom::PIXEL_M;
    let (lonlat, own) = (crate::view_lonlat(map, &view), crate::view_own(map, &view));
    map.sync_sources_in(&lonlat, own.as_ref(), scale, true, shapes.env);
    let (flat, key) = (map.flat(), map.projection.code());
    let globe = map.projection.is_globe().then(|| rustgis_map::globe::Globe::new(&cam, fw, fh));
    let layer = map.layers.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&l.name))?;
    // Points of the frame to pixels of the page.
    let k = at.k / PT_PER_MM;
    let (ox, oy) = (frame.x * at.k - at.origin.0, frame.y * at.k - at.origin.1);
    let on_page = |c: Coord| {
        let p = match &globe {
            Some(g) => g.forward(c),
            None => cam.try_to_screen(c, fw, fh),
        };
        p.map(|(x, y)| ((x * k + ox) as f32, (y * k + oy) as f32)).filter(|p| p.0.abs() < 1e6 && p.1.abs() < 1e6)
    };
    let mut areas = PathBuilder::new();
    let mut lines = PathBuilder::new();
    let trace = |pb: &mut PathBuilder, part: &[Coord], close: bool| {
        let mut last: Option<(f32, f32)> = None;
        for c in part {
            match (on_page(*c), last) {
                (Some(p), Some(q)) => {
                    // Closer than a third of a pixel shows nothing more.
                    if (p.0 - q.0).abs() + (p.1 - q.1).abs() > 0.3 {
                        pb.line_to(p.0, p.1);
                        last = Some(p);
                    }
                }
                (Some(p), None) => {
                    pb.move_to(p.0, p.1);
                    last = Some(p);
                }
                (None, _) => {}
            }
        }
        if close && last.is_some() {
            pb.close();
        }
    };
    let mut add = |g: &Geometry| match g {
        Geometry::Polygon(polys) => polys.iter().flatten().for_each(|r| trace(&mut areas, r, true)),
        Geometry::Line(parts) => parts.iter().for_each(|p| trace(&mut lines, p, false)),
        Geometry::Point(c) => trace(&mut lines, &[*c, Coord::new(c.x, c.y)], false),
        Geometry::MultiPoint(all) => all.iter().for_each(|c| trace(&mut lines, &[*c, *c], false)),
    };
    if globe.is_some() {
        if layer.lonlat_in().is_empty() {
            layer.dataset.features.rows().filter_map(|r| r.geometry()).for_each(&mut add);
        } else {
            layer.lonlat_cache().iter().flatten().for_each(&mut add);
        }
    } else {
        layer.projected_in(&flat, &key).iter().flatten().for_each(&mut add);
    }
    let mut mask = Mask::new(size.0, size.1)?;
    let wide = (l.grow * 2.0 * at.k) as f32;
    if let Some(p) = areas.finish() {
        mask.fill_path(&p, FillRule::EvenOdd, true, Transform::identity());
        if wide > 0.0
            && let Some(p) = p.stroke(&round_pen(wide), 1.0)
        {
            mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
        }
    }
    if let Some(p) = lines.finish().and_then(|p| p.stroke(&round_pen(wide.max(at.k as f32)), 1.0)) {
        mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
    }
    Some(mask)
}

/// Draws the part of frame `e`'s map that `pop` lets out past the frame's edge (its outline
/// `edge`, its border `border` pixels wide) on `pm`, over the border: the same map at the same
/// scale, drawn on a larger frame about the same middle. Nothing for a tilted frame, whose map a
/// larger frame would draw otherwise.
pub(super) fn pop_out(
    pm: &mut Canvas,
    e: &Element,
    pop: &LookMask,
    (edge, border): (Option<&tiny_skia::Path>, f32),
    at: Place,
    layout: &Layout,
    shapes: &mut Shapes,
    pending: &mut bool,
) -> Option<()> {
    let &(_, mi, cam, fw, fh) = shapes.frames.iter().find(|f| f.0 == e.id)?;
    if cam.pitch != 0.0 {
        return None;
    }
    let size = (pm.width(), pm.height());
    let mut share = shown(pop, e, size, at, layout, shapes);
    // Only past the frame's edge, its border covered: inside, the frame's own map shows.
    if let Some(edge) = edge {
        let mut inside = Mask::new(size.0, size.1)?;
        inside.fill_path(edge, FillRule::Winding, true, Transform::identity());
        let mut line = Mask::new(size.0, size.1)?;
        if border > 0.0
            && let Some(p) = edge.stroke(&Stroke { width: border + 1.0, ..Stroke::default() }, 1.0)
        {
            line.fill_path(&p, FillRule::Winding, true, Transform::identity());
        }
        for ((s, i), l) in share.iter_mut().zip(inside.data()).zip(line.data()) {
            *s *= 1.0 - f32::from(i.saturating_sub(*l)) / 255.0;
        }
    }
    let ppp = at.k / PT_PER_MM;
    // The margin in whole pixels, so the larger map's pixels fall on the frame's.
    let m = (pop.reach(e.w, e.h).max(1.0) * at.k).ceil();
    let view = View { width: fw + 2.0 * m / ppp, height: fh + 2.0 * m / ppp, pixels_per_point: ppp, camera: cam, sky: false };
    if view.width * view.height * ppp * ppp > MAX_PIXELS * 2.0 {
        return None;
    }
    let map = shapes.maps.get_mut(mi)?;
    let only = layout.frame_shown(e.id, map);
    // Its grid runs on, where its step is its own and not picked from the frame's extent.
    let grid = match &e.kind {
        ElementKind::MapFrame { grid: Some(g), .. } if g.step > 0.0 && g.style.lines() => {
            Some(Grid { labels: false, style: rustgis_map::layout::GridStyle::Lines, ..g.clone() })
        }
        _ => None,
    };
    let over = FrameOver { grid: grid.as_ref().map(|g| (g, layout.decimal_comma)), sections: &[] };
    let env = shapes.env;
    let big = map.with_shown(only.as_deref(), |map| frame_canvas(map, &view, false, pending, over, &mut None, env))?.into_pixmap();
    let mut out = Pixmap::new(size.0, size.1)?;
    let (x, y) = ((e.x * at.k - at.origin.0).round() - m, (e.y * at.k - at.origin.1).round() - m);
    out.draw_pixmap(x as i32, y as i32, big.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    cut(&mut out, &share);
    pm.draw_pixmap(0, 0, out.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    Some(())
}
