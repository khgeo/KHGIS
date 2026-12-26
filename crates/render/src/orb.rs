//! A glassy orb ([`rustgis_map::Marker::Orb`]): a point drawn as a ball of coloured glass, lit from
//! the top left, by gradients laid one over another. Its shadow is see-through and tinted, with the
//! light the ball gathers bright in its middle, which is what makes the ball look like glass.

use rustgis_map::{Rgba, Symbol};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Point, RadialGradient, Shader, SpreadMode, Stroke, Transform,
};

use crate::Canvas;
use crate::vector::Brush;

/// How far its shadow reaches from the point, in its sizes.
pub(crate) const REACH: f32 = 0.92;

/// The colour its glass has: the symbol's fill, or its outline where the fill is clear.
fn glass(s: &Symbol) -> Rgba {
    if s.fill.a() > 0 { s.fill } else { s.stroke }
}

/// A colour of the orb: `c` toward white (above 0) or black (below), this solid (0 to 1).
fn ink(c: Rgba, by: f64, solid: f32) -> Color {
    let to = if by < 0.0 { Rgba::rgb(0, 0, 0) } else { Rgba::rgb(255, 255, 255) };
    let v = c.lerp(to, by.abs());
    let a = (solid * f32::from(c.a())).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(v.r(), v.g(), v.b(), a)
}

/// Fills `path` with a gradient over it: from `a` to `b`, or out from `a` as far as `b` (`round`),
/// in the space `t` places.
pub(crate) fn shade(pm: &mut Canvas, path: &Path, t: Transform, (a, b): ((f32, f32), (f32, f32)), round: bool, stops: &[(f32, Color)]) {
    let r = (a.0 - b.0).hypot(a.1 - b.1);
    if pm.is_recording() {
        let Some(path) = path.clone().transform(t) else { return };
        let stops = stops.to_vec();
        let brush = if round {
            Brush::Radial { start: a, r0: 0.0, end: a, r1: r, stops, transform: t }
        } else {
            Brush::Linear { start: a, end: b, stops, transform: t }
        };
        pm.fill_brush(&path, brush, FillRule::Winding);
        return;
    }
    let stops: Vec<GradientStop> = stops.iter().map(|s| GradientStop::new(s.0, s.1)).collect();
    let (p, q) = (Point::from_xy(a.0, a.1), Point::from_xy(b.0, b.1));
    let shader: Option<Shader<'static>> = if round {
        RadialGradient::new(p, 0.0, p, r, stops, SpreadMode::Pad, Transform::identity())
    } else {
        LinearGradient::new(p, q, stops, SpreadMode::Pad, Transform::identity())
    };
    let Some(shader) = shader else { return };
    let paint = Paint { shader, anti_alias: crate::antialiased(), ..Paint::default() };
    pm.fill_path(path, &paint, FillRule::Winding, t, None);
}

/// Draws the orb of symbol `s`, `r` pixels in radius, about `at`'s origin, at `opacity`, ringed by
/// `halo` (a selection); only its halo with `image` false. Never turned: the light stays put.
pub(crate) fn draw(pm: &mut Canvas, (x, y): (f32, f32), r: f32, s: &Symbol, opacity: f32, halo: Option<Rgba>, image: bool, ppp: f32) {
    let Some(ball) = PathBuilder::from_circle(0.0, 0.0, 1.0) else { return };
    if !(x.is_finite() && y.is_finite() && r > 0.0 && r < 1e5) {
        return;
    }
    let t = Transform::from_row(r, 0.0, 0.0, r, x, y);
    if let Some(h) = halo {
        // (The path is in units of the radius.)
        let st = Stroke { width: 3.5 * ppp / r, ..Stroke::default() };
        pm.stroke_path(&ball, &crate::paint(h, 1.0), &st, t, None);
    }
    if !image {
        return;
    }
    let base = glass(s);
    let c = base.with_alpha((f32::from(base.a()) * opacity.clamp(0.0, 1.0)).round() as u8);
    let own = |by: f64, solid: f32| ink(c, by, solid);
    let white = |solid: f32| ink(Rgba::rgb(255, 255, 255).with_alpha(c.a()), 0.0, solid);
    let out = ((0.0, 0.0), (1.0, 0.0));
    // An oval of light or shade at a place, whole in its middle and gone at its rim.
    let oval = |pm: &mut Canvas, (cx, cy): (f32, f32), (rx, ry): (f32, f32), turn: f32, stops: &[(f32, Color)]| {
        let place = Transform::from_scale(rx, ry).post_rotate(turn).post_translate(cx, cy);
        shade(pm, &ball, t.pre_concat(place), out, true, stops);
    };
    // The shadow on the ground, then the light the glass gathers in it.
    oval(
        pm,
        (0.34, 1.0),
        (1.32, 0.56),
        0.0,
        &[(0.0, own(-0.62, 0.62)), (0.45, own(-0.68, 0.44)), (0.75, own(-0.72, 0.16)), (1.0, own(-0.75, 0.0))],
    );
    oval(pm, (0.52, 1.04), (0.74, 0.27), 0.0, &[(0.0, own(0.72, 0.95)), (0.4, own(0.42, 0.6)), (1.0, own(0.1, 0.0))]);
    // The glass, thinner in its middle; deeper where it is lit from, brighter where light leaves it.
    shade(pm, &ball, t, ((-0.62, -0.78), (0.62, 0.78)), false, &[(0.0, own(-0.34, 0.97)), (0.5, own(0.0, 0.88)), (1.0, own(0.22, 0.94))]);
    // Its rim, darker as glass is seen edge on.
    shade(pm, &ball, t, out, true, &[(0.0, own(-0.5, 0.0)), (0.58, own(-0.5, 0.0)), (0.88, own(-0.55, 0.42)), (1.0, own(-0.62, 0.78))]);
    // The light gathered inside, low on the far side.
    oval(pm, (0.26, 0.4), (0.62, 0.48), -38.0, &[(0.0, own(0.78, 0.95)), (0.45, own(0.5, 0.55)), (1.0, own(0.3, 0.0))]);
    // A thin ring of light just within the edge.
    let ring = Stroke { width: 0.045, ..Stroke::default() };
    let thin = Paint { shader: Shader::SolidColor(own(0.75, 0.5)), anti_alias: crate::antialiased(), ..Paint::default() };
    if let Some(edge) = PathBuilder::from_circle(0.0, 0.0, 0.93) {
        pm.stroke_path(&edge, &thin, &ring, t, None);
    }
    // The lamp's reflection, and a small one beside it.
    oval(pm, (-0.34, -0.47), (0.5, 0.31), -36.0, &[(0.0, white(0.98)), (0.5, white(0.72)), (1.0, white(0.0))]);
    oval(pm, (0.3, -0.66), (0.17, 0.1), 24.0, &[(0.0, white(0.9)), (0.5, white(0.55)), (1.0, white(0.0))]);
}

/// How far a glossy hexagon's shadow reaches, in its sizes.
pub(crate) const SCALE_REACH: f32 = 0.72;

/// A hexagon with a corner at the top, `r` from its middle to its corners.
pub(crate) fn hexagon(pb: &mut PathBuilder, x: f32, y: f32, r: f32) {
    for k in 0..6u8 {
        let (s, c) = (f32::from(k) * std::f32::consts::FRAC_PI_3).sin_cos();
        let at = (x + s * r, y - c * r);
        if k == 0 { pb.move_to(at.0, at.1) } else { pb.line_to(at.0, at.1) }
    }
    pb.close();
}

/// Draws the glossy hexagon of symbol `s`, as [`draw`] an orb: a feathered shadow round it, its
/// colour, darker at the foot, and a sheen down from the top a little inside its edge.
pub(crate) fn scale(pm: &mut Canvas, (x, y): (f32, f32), r: f32, s: &Symbol, opacity: f32, halo: Option<Rgba>, image: bool, ppp: f32) {
    if !(x.is_finite() && y.is_finite() && r > 0.0 && r < 1e5) {
        return;
    }
    let hexagon = |r: f32| {
        let mut pb = PathBuilder::new();
        hexagon(&mut pb, 0.0, 0.0, r);
        pb.finish()
    };
    let Some(shape) = hexagon(1.0) else { return };
    let t = Transform::from_row(r, 0.0, 0.0, r, x, y);
    if let Some(h) = halo {
        pm.stroke_path(&shape, &crate::paint(h, 1.0), &Stroke { width: 3.5 * ppp / r, ..Stroke::default() }, t, None);
    }
    if !image {
        return;
    }
    let base = glass(s);
    let c = base.with_alpha((f32::from(base.a()) * opacity.clamp(0.0, 1.0)).round() as u8);
    let own = |by: f64, solid: f32| ink(c, by, solid);
    let tone = |v: u8, solid: f32| ink(Rgba::rgb(v, v, v).with_alpha(c.a()), 0.0, solid);
    // Each a little larger and all faint: together, a shadow with a soft edge, deeper at the foot.
    for k in 0..6u8 {
        if let Some(wider) = hexagon(1.07 + 0.062 * f32::from(k)) {
            shade(pm, &wider, t, ((0.0, -1.0), (0.0, 1.2)), false, &[(0.0, tone(0, 0.05)), (1.0, tone(0, 0.17))]);
        }
    }
    shade(pm, &shape, t, ((0.0, -1.0), (0.0, 1.0)), false, &[(0.0, own(0.06, 1.0)), (0.55, own(0.0, 1.0)), (1.0, own(-0.24, 1.0))]);
    if let Some(inner) = hexagon(0.9) {
        shade(pm, &inner, t, ((0.0, -0.95), (0.0, 0.62)), false, &[(0.0, tone(255, 0.55)), (0.5, tone(255, 0.16)), (1.0, tone(255, 0.0))]);
        let thin = Paint { shader: Shader::SolidColor(tone(255, 0.28)), anti_alias: crate::antialiased(), ..Paint::default() };
        pm.stroke_path(&inner, &thin, &Stroke { width: 0.035, ..Stroke::default() }, t, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_map::Marker;

    /// A hexagon lighter at its top than its foot, in its fill's colour, its shadow past its edge.
    #[test]
    fn a_glossy_hexagon_is_lit_from_above_and_shades_what_is_round_it() {
        let s = Symbol { fill: Rgba::rgb(200, 90, 30), stroke: Rgba::TRANSPARENT, stroke_width: 0.0, size: 40.0, marker: Marker::Scale };
        let mut c = Canvas::new(100, 100).unwrap();
        crate::draw_marker(&mut c, 50.0, 50.0, &s, 1.0, None, 1.0);
        let pm = c.into_pixmap();
        let at = |x: u32, y: u32| pm.pixel(x, y).map(|p| (p.red(), p.green(), p.blue(), p.alpha())).unwrap();
        assert!(at(50, 36).2 > at(50, 64).2 + 40, "{:?} {:?}", at(50, 36), at(50, 64));
        assert!(at(50, 73).3 > 20 && at(50, 73).3 < 200 && at(50, 84).3 == 0, "{:?}", at(50, 73));
    }

    /// A ball of its fill's colour with a white reflection at the top left and a shadow below it,
    /// within its reach; one with a clear fill takes its outline's colour, and a recording keeps
    /// its gradients.
    #[test]
    fn an_orb_is_lit_from_the_top_left_and_stands_on_its_shadow() {
        let s = Symbol { fill: Rgba::rgb(20, 90, 210), stroke: Rgba::rgb(210, 30, 30), stroke_width: 1.0, size: 40.0, marker: Marker::Orb };
        let drawn = |s: &Symbol| {
            let mut c = Canvas::new(100, 100).unwrap();
            crate::draw_marker(&mut c, 50.0, 50.0, s, 1.0, None, 1.0);
            c.into_pixmap()
        };
        let pm = drawn(&s);
        let at = |x: u32, y: u32| pm.pixel(x, y).map(|p| (p.red(), p.green(), p.blue(), p.alpha())).unwrap();
        let (shine, side, below) = (at(43, 41), at(34, 56), at(57, 73));
        assert!(shine.0 > 200 && shine.1 > 210, "{shine:?}");
        assert!(side.2 > side.0 + 60 && side.3 > 200, "{side:?}");
        assert!(below.3 > 20 && below.3 < 255, "its shadow is see-through: {below:?}");
        let far = (40.0 * REACH).ceil() as i32 + 1;
        for (i, p) in pm.pixels().iter().enumerate() {
            let (x, y) = ((i % 100) as i32 - 50, (i / 100) as i32 - 50);
            assert!(p.alpha() == 0 || x.abs() <= far && y.abs() <= far, "{x} {y}");
        }
        let red = drawn(&Symbol { fill: Rgba::TRANSPARENT, ..s });
        assert!(red.pixel(34, 56).is_some_and(|p| p.red() > p.blue() + 60));
        let mut rec = Canvas::recording(100, 100).unwrap();
        crate::draw_marker(&mut rec, 50.0, 50.0, &s, 1.0, None, 1.0);
        let svg = crate::svg::drawing_svg(rec.into_drawing().unwrap(), 50.0).unwrap();
        assert!(svg.contains("radialGradient") && svg.contains("linearGradient"));
    }
}
