//! Scale bars with a shape of their own: rounded, solid, drawn as a leaf or a range of hills, with
//! beads or arrows, or counting in two units. What they measure is the plain bar's.

use rustgis_map::Rgba;
use rustgis_map::layout::ScaleBarStyle;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Path, PathBuilder, Rect, Stroke, Transform};

use crate::{Canvas, paint};

/// Where the bar is and how it divides.
pub(super) struct Bar {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) len: f32,
    pub(super) h: f32,
    /// Each stretch's start and end, and whether it is dark: the divisions, the first after zero
    /// in its parts.
    pub(super) cells: Vec<(f32, f32, bool)>,
    /// The places its labels can be at.
    pub(super) marks: Vec<f32>,
    pub(super) ppp: f32,
}

fn toned(c: Rgba, by: f64) -> Rgba {
    c.lerp(if by < 0.0 { Rgba::rgb(0, 0, 0) } else { Rgba::rgb(255, 255, 255) }.with_alpha(c.a()), by.abs())
}

fn colour(c: Rgba) -> Color {
    Color::from_rgba8(c.r(), c.g(), c.b(), c.a())
}

fn path(f: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut pb = PathBuilder::new();
    f(&mut pb);
    pb.finish()
}

fn fill(pm: &mut Canvas, p: Option<Path>, c: Rgba) {
    if let Some(p) = p {
        pm.fill_path(&p, &paint(c, 1.0), FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke(pm: &mut Canvas, p: Option<Path>, c: Rgba, width: f32) {
    if let Some(p) = p {
        let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        pm.stroke_path(&p, &paint(c, 1.0), &s, Transform::identity(), None);
    }
}

fn line(pm: &mut Canvas, a: (f32, f32), b: (f32, f32), c: Rgba, width: f32) {
    if let Some(p) = path(|pb| {
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
    }) {
        pm.stroke_path(&p, &paint(c, 1.0), &Stroke { width, ..Stroke::default() }, Transform::identity(), None);
    }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> Option<Path> {
    Rect::from_ltrb(l, t, r, b).map(PathBuilder::from_rect)
}

/// A box with round ends, or as round as `r`.
fn capsule(l: f32, t: f32, r: f32, b: f32, round: f32) -> Option<Path> {
    let v = round.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    let k = v * (1.0 - 0.552_284_8);
    path(|pb| {
        pb.move_to(l + v, t);
        pb.line_to(r - v, t);
        pb.cubic_to(r - k, t, r, t + k, r, t + v);
        pb.line_to(r, b - v);
        pb.cubic_to(r, b - k, r - k, b, r - v, b);
        pb.line_to(l + v, b);
        pb.cubic_to(l + k, b, l, b - k, l, b - v);
        pb.line_to(l, t + v);
        pb.cubic_to(l, t + k, l + k, t, l + v, t);
        pb.close();
    })
}

/// A part of a [`capsule`] from `a` to `z` across: round only where it is an end.
fn piece(b: &Bar, a: f32, z: f32, grow: f32) -> Option<Path> {
    let (l, r) = (b.x, b.x + b.len);
    let v = b.h / 2.0;
    let (first, last) = (a <= l + 0.01, z >= r - 0.01);
    let (t, m, f) = (b.y - grow, b.y + v, b.y + b.h + grow);
    let q = (v + grow) * 0.552_284_8;
    path(|pb| {
        pb.move_to(a, t);
        pb.line_to(z, t);
        // The ends round outward, so zero and the last number are where the straight part ends.
        if last {
            pb.cubic_to(z + q, t, z + v + grow, m - q, z + v + grow, m);
            pb.cubic_to(z + v + grow, m + q, z + q, f, z, f);
        } else {
            pb.line_to(z, f);
        }
        pb.line_to(a, f);
        if first {
            pb.cubic_to(a - q, f, a - v - grow, m + q, a - v - grow, m);
            pb.cubic_to(a - v - grow, m - q, a - q, t, a, t);
        }
        pb.close();
    })
}

/// Light on the top of a rounded bar and shade at its foot.
fn sheen(pm: &mut Canvas, p: Option<Path>, b: &Bar) {
    let Some(p) = p else { return };
    let c = |v: u8, a: u8| Color::from_rgba8(v, v, v, a);
    let stops = [(0.0, c(255, 120)), (0.42, c(255, 24)), (0.58, c(0, 0)), (1.0, c(0, 80))];
    crate::orb::shade(pm, &p, Transform::identity(), ((b.x, b.y), (b.x, b.y + b.h)), false, &stops);
}

/// Whether a style is drawn here.
pub(super) fn shaped(style: ScaleBarStyle) -> bool {
    !matches!(style, ScaleBarStyle::Alternating | ScaleBarStyle::Stepped | ScaleBarStyle::Line | ScaleBarStyle::Dual)
}

/// The colour of a bar's numbers: its own colour where it is dark or pale enough to be a page's
/// ink, and near black for a coloured bar.
pub(super) fn ink(style: ScaleBarStyle, c: Rgba) -> Rgba {
    let light = 0.299 * f64::from(c.r()) + 0.587 * f64::from(c.g()) + 0.114 * f64::from(c.b());
    if !shaped(style) || !(60.0..=200.0).contains(&light) { c } else { toned(c, -0.78) }
}

/// Draws a bar of one of the shaped styles.
pub(super) fn draw(pm: &mut Canvas, b: &Bar, style: ScaleBarStyle, dark: Rgba, light: Rgba) {
    let (l, r, t, f) = (b.x, b.x + b.len, b.y, b.y + b.h);
    let mid = b.y + b.h / 2.0;
    let thin = 0.6 * b.ppp;
    let pick = |on: bool| if on { dark } else { light };
    // Where each stretch starts or ends, numbered or not.
    let ends: Vec<f32> = b.cells.iter().map(|c| c.0).chain([r]).collect();
    match style {
        ScaleBarStyle::Checkered => {
            for (a, z, _) in &b.cells {
                // Two rows, each cell halved.
                let half = (a + z) / 2.0;
                for (u, v, top) in [(*a, half, true), (half, *z, false)] {
                    fill(pm, rect(u, t, v, mid), pick(top));
                    fill(pm, rect(u, mid, v, f), pick(!top));
                }
            }
            stroke(pm, rect(l, t, r, f), dark, thin);
        }
        ScaleBarStyle::Capsule | ScaleBarStyle::Slider => {
            let edge = toned(dark, -0.45);
            let all = |grow: f32| piece(b, l, r, grow);
            fill(pm, all(0.12 * b.h), edge);
            for (a, z, on) in &b.cells {
                if style == ScaleBarStyle::Capsule {
                    fill(pm, piece(b, *a, *z, 0.0), pick(*on));
                } else {
                    fill(pm, piece(b, *a, *z, 0.0), dark);
                }
            }
            sheen(pm, all(0.0), b);
            if style == ScaleBarStyle::Slider {
                // The light stretches let into it, and a stud at zero.
                for (a, z, _) in b.cells.iter().filter(|c| !c.2) {
                    fill(pm, capsule(*a, t + 0.24 * b.h, *z, f - 0.24 * b.h, 0.12 * b.h), light);
                }
                fill(pm, PathBuilder::from_circle(l, mid, 0.26 * b.h), light);
            }
        }
        ScaleBarStyle::Spectrum => {
            let hues = ["#123C7C", "#2BA24C", "#F2C230", "#F0762B", "#D8343B", "#2F6FC4"].map(|h| Rgba::from_hex(h).unwrap_or(dark));
            let all = piece(b, l, r, 0.0);
            if let Some(p) = &all {
                let n = (hues.len() - 1) as f32;
                let stops: Vec<(f32, Color)> = hues.iter().enumerate().map(|(i, c)| (i as f32 / n, colour(*c))).collect();
                crate::orb::shade(pm, p, Transform::identity(), ((l, t), (r, t)), false, &stops);
            }
            sheen(pm, all, b);
            for x in ends.iter().filter(|x| **x > l + 0.5 && **x < r - 0.5) {
                line(pm, (*x, t), (*x, f), light, thin * 1.3);
            }
        }
        ScaleBarStyle::Block => {
            let d = 0.42 * b.h;
            // Its top and its right side, seen a little from the right and above.
            for (a, z, on) in &b.cells {
                let c = pick(*on);
                let top = path(|pb| {
                    pb.move_to(*a, t);
                    pb.line_to(a + d, t - d);
                    pb.line_to(z + d, t - d);
                    pb.line_to(*z, t);
                    pb.close();
                });
                fill(pm, top.clone(), toned(c, if *on { 0.32 } else { -0.06 }));
                stroke(pm, top, dark, thin);
                fill(pm, rect(*a, t, *z, f), c);
            }
            let side = path(|pb| {
                pb.move_to(r, t);
                pb.line_to(r + d, t - d);
                pb.line_to(r + d, f - d);
                pb.line_to(r, f);
                pb.close();
            });
            fill(pm, side.clone(), toned(b.cells.last().map_or(light, |c| pick(c.2)), -0.22));
            stroke(pm, side, dark, thin);
            stroke(pm, rect(l, t, r, f), dark, thin);
        }
        ScaleBarStyle::Leaf => {
            // A blade narrow at zero and full at its end, its stretches in two greens.
            let top = |x: f32| t + 0.34 * b.h * (1.0 - (x - l) / b.len);
            for (a, z, on) in &b.cells {
                let last = *z >= r - 0.01;
                let p = path(|pb| {
                    pb.move_to(*a, top(*a));
                    pb.line_to(*z, top(*z));
                    if last {
                        pb.cubic_to(z + 0.7 * b.h, t, z + 0.7 * b.h, f, *z, f);
                    } else {
                        pb.line_to(*z, f);
                    }
                    pb.line_to(*a, f);
                    pb.close();
                });
                fill(pm, p, pick(*on));
            }
            line(pm, (l, f - 0.05 * b.h), (r, f - 0.05 * b.h), toned(dark, -0.4), 0.1 * b.h);
            // The sprig at its foot.
            let foot = (l - 0.1 * b.h, f);
            for (angle, long, by) in [(-128.0f32, 2.0, 0.0), (-78.0, 1.6, 0.25), (-172.0, 1.5, -0.2)] {
                let (s, c) = angle.to_radians().sin_cos();
                let at = |u: f32, v: f32| (foot.0 + (c * u * long - s * v) * b.h, foot.1 + (s * u * long + c * v) * b.h);
                let blade = path(|pb| {
                    let (tip, p, q) = (at(1.0, 0.0), at(0.3, 0.62), at(0.75, 0.4));
                    pb.move_to(foot.0, foot.1);
                    pb.cubic_to(p.0, p.1, q.0, q.1, tip.0, tip.1);
                    let (p, q) = (at(0.75, -0.4), at(0.3, -0.62));
                    pb.cubic_to(p.0, p.1, q.0, q.1, foot.0, foot.1);
                    pb.close();
                });
                fill(pm, blade.clone(), toned(dark, by));
                stroke(pm, blade, toned(dark, -0.45), thin * 0.8);
                line(pm, foot, at(0.8, 0.0), light, thin * 0.8);
            }
        }
        ScaleBarStyle::Ridge => {
            // Hills along it, each division's highest at its middle; its foot is the bar.
            let base = f;
            let tall = 1.35 * b.h;
            const SHAPE: [f32; 12] = [0.32, 0.62, 0.46, 1.0, 0.58, 0.74, 0.36, 0.5, 0.86, 0.42, 0.66, 0.4];
            let step = (0.62 * b.h).max(1.0);
            let n = ((b.len / step).round() as usize).clamp(6, 400);
            let top: Vec<(f32, f32)> = (0..=n)
                .map(|i| {
                    let end = i == 0 || i == n;
                    let up = if end { 0.0 } else { SHAPE[i * 7 % 12] * if i % 2 == 0 { 0.62 } else { 1.0 } };
                    (l + b.len * i as f32 / n as f32, base - tall * up)
                })
                .collect();
            fill(
                pm,
                path(|pb| {
                    pb.move_to(l - 0.5 * b.h, base);
                    for p in &top {
                        pb.line_to(p.0, p.1);
                    }
                    pb.line_to(r + 0.5 * b.h, base);
                    pb.close();
                }),
                dark,
            );
            // The lit side of each hill.
            for w in top.windows(2).filter(|w| w[1].1 < w[0].1) {
                let (a, z) = (w[0], w[1]);
                fill(
                    pm,
                    path(|pb| {
                        pb.move_to(z.0, z.1);
                        pb.line_to(a.0, a.1);
                        pb.line_to(a.0 + (z.0 - a.0) * 0.55, a.1 + (base - a.1) * 0.55);
                        pb.close();
                    }),
                    toned(dark, 0.5),
                );
            }
            for x in &b.marks {
                line(pm, (*x, base - 0.34 * b.h), (*x, base + 0.12 * b.h), light, thin * 1.4);
            }
        }
        ScaleBarStyle::Beads | ScaleBarStyle::Diamonds => {
            let edge = toned(dark, -0.4);
            for (w, c) in [(0.36, edge), (0.24, dark)] {
                line(pm, (l, mid), (r, mid), c, w * b.h);
            }
            line(pm, (l, mid), (r, mid), if style == ScaleBarStyle::Beads { light } else { toned(dark, 0.45) }, 0.09 * b.h);
            for x in &b.marks {
                if style == ScaleBarStyle::Beads {
                    for (k, c) in [(0.62, edge), (0.52, dark), (0.24, light)] {
                        fill(pm, PathBuilder::from_circle(*x, mid, k * b.h), c);
                    }
                    continue;
                }
                let gem = |k: f32| {
                    path(|pb| {
                        pb.move_to(*x, mid - k * b.h);
                        for (u, v) in [(0.22, -0.22), (1.0, 0.0), (0.22, 0.22), (0.0, 1.0), (-0.22, 0.22), (-1.0, 0.0), (-0.22, -0.22)] {
                            pb.line_to(x + u * k * b.h, mid + v * k * b.h);
                        }
                        pb.close();
                    })
                };
                fill(pm, gem(0.98), edge);
                fill(pm, gem(0.78), dark);
                fill(pm, gem(0.42), toned(dark, 0.6));
            }
        }
        ScaleBarStyle::Arrows => {
            let base = mid;
            let a = 0.9 * b.h;
            line(pm, (l - a, base), (r + a, base), dark, 1.0 * b.ppp);
            for (x, way) in [(l - 1.4 * a, 1.0), (r + 1.4 * a, -1.0)] {
                fill(
                    pm,
                    path(|pb| {
                        pb.move_to(x, base);
                        pb.line_to(x + way * 0.9 * a, base - 0.38 * a);
                        pb.line_to(x + way * 0.66 * a, base);
                        pb.line_to(x + way * 0.9 * a, base + 0.38 * a);
                        pb.close();
                    }),
                    dark,
                );
            }
            for x in &ends {
                line(pm, (*x, base - 0.45 * b.h), (*x, base + 0.45 * b.h), dark, thin * 1.4);
            }
        }
        ScaleBarStyle::Hanging | ScaleBarStyle::Crossed => {
            let hang = style == ScaleBarStyle::Hanging;
            let base = if hang { t } else { mid };
            let reach = |k: f32| if hang { (base, base + k * b.h) } else { (base - k * b.h / 2.0, base + k * b.h / 2.0) };
            line(pm, (l, base), (r, base), dark, 1.0 * b.ppp);
            // A short tick half way along each stretch.
            for (a, z, _) in &b.cells {
                let (u, v) = reach(0.5);
                line(pm, ((a + z) / 2.0, u), ((a + z) / 2.0, v), dark, thin);
            }
            for x in &ends {
                let (u, v) = reach(1.0);
                line(pm, (*x, u), (*x, v), dark, 1.0 * b.ppp);
            }
        }
        ScaleBarStyle::Alternating | ScaleBarStyle::Stepped | ScaleBarStyle::Line | ScaleBarStyle::Dual => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::scale_bar_image;
    use super::*;

    #[test]
    fn every_style_is_drawn_and_like_no_other() {
        let mut seen = std::collections::HashSet::new();
        for style in ScaleBarStyle::ALL {
            let pm = scale_bar_image(style, 288, 80).unwrap();
            assert!(pm.pixels().iter().filter(|p| p.alpha() > 200).count() > 150, "{style:?}");
            assert!(seen.insert(pm.data().to_vec()), "{style:?} is as another");
        }
    }

    #[test]
    fn numbers_are_written_dark_by_a_coloured_bar() {
        let gold = Rgba::rgb(0xD9, 0x98, 0x1E);
        assert!(ink(ScaleBarStyle::Diamonds, gold).r() < 70);
        assert_eq!(ink(ScaleBarStyle::Alternating, gold), gold);
        assert_eq!(ink(ScaleBarStyle::Beads, Rgba::rgb(255, 255, 255)), Rgba::rgb(255, 255, 255), "on a dark page");
    }
}
