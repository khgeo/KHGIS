//! Draws equations ([`rustgis_map::equation`]): fractions, roots, limits and brackets set round
//! the line's axis, in the serif papers are set in.

use rustgis_map::Rgba;
use rustgis_map::equation::Node;
use tiny_skia::{PathBuilder, Rect, Stroke, Transform};

use crate::Canvas;
use crate::plots::draw::paint;
use crate::text::{self, Face};

/// A piece placed: from the equation's left end and baseline, in pixels, down positive.
enum Item {
    Text {
        t: String,
        x: f32,
        y: f32,
        px: f32,
        italic: bool,
    },
    Rule {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    /// Lines through points, each a curve's when `curved`, this wide.
    Line {
        pts: Vec<(f32, f32)>,
        curved: bool,
        wide: f32,
    },
}

/// An equation laid out: how wide, and how far over and under its baseline.
#[derive(Default)]
pub struct Set {
    pub w: f32,
    pub up: f32,
    pub down: f32,
    items: Vec<Item>,
}

impl Set {
    /// Puts `o` at `x`, its baseline `y` below this one's.
    fn put(&mut self, o: Set, x: f32, y: f32) {
        for i in o.items {
            self.items.push(match i {
                Item::Text { t, x: a, y: b, px, italic } => Item::Text { t, x: a + x, y: b + y, px, italic },
                Item::Rule { x: a, y: b, w, h } => Item::Rule { x: a + x, y: b + y, w, h },
                Item::Line { pts, curved, wide } => Item::Line { pts: pts.iter().map(|p| (p.0 + x, p.1 + y)).collect(), curved, wide },
            });
        }
        self.w = self.w.max(x + o.w);
        self.up = self.up.max(o.up - y);
        self.down = self.down.max(o.down + y);
    }
}

fn face(italic: bool) -> Face {
    Face { italic, serif: true, ..Face::default() }
}

fn word(t: &str, px: f32, italic: bool) -> Set {
    let w = text::measure_in(t, px / 1.33, face(italic));
    // A little room for the lean of the last letter.
    let w = if italic { w + px * 0.04 } else { w };
    let low = t.chars().any(|c| "gjpqyQ,;()[]{}ρφψμηχζξβ".contains(c) || !c.is_ascii() && c.is_alphabetic());
    let up = if t.chars().all(|c| "acemnopqrsuvwxyzαεικμνοπρστυωχγη.,−-=+·×∼≈".contains(c)) { 0.48 } else { 0.7 };
    Set { w, up: px * up, down: px * if low { 0.21 } else { 0.0 }, items: vec![Item::Text { t: t.into(), x: 0.0, y: 0.0, px, italic }] }
}

/// Lays `n` out at `px` pixels to the em.
pub fn set(n: &Node, px: f32) -> Set {
    lay(n, px.max(1.0), 0)
}

/// How far over the baseline the fractions' lines are.
fn axis(px: f32) -> f32 {
    px * 0.26
}

fn lay(n: &Node, px: f32, deep: usize) -> Set {
    let thin = (px * 0.05).max(0.6);
    match n {
        Node::Var(t) => word(t, px, true),
        Node::Text(t) | Node::Mark(t) => word(t, px, false),
        Node::Sign(t) => word(t, px, false),
        Node::Space => Set { w: px * 0.3, ..Set::default() },
        Node::Row(all) => row(all, px, deep),
        Node::Frac(a, b) => {
            // Smaller where a fraction is within another.
            let small = if deep == 0 { px } else { px * 0.85 };
            let (a, b) = (lay(a, small, deep + 1), lay(b, small, deep + 1));
            let w = a.w.max(b.w) + px * 0.2;
            let mut out = Set::default();
            let (ax, gap) = (axis(px), px * 0.2);
            let (aw, ad, bw, bu) = (a.w, a.down, b.w, b.up);
            out.put(a, (w - aw) / 2.0, -(ax + gap + ad));
            out.put(b, (w - bw) / 2.0, gap + bu - ax);
            out.items.push(Item::Rule { x: 0.0, y: -ax - thin / 2.0, w, h: thin });
            // Room on both sides.
            let mut framed = Set::default();
            out.w = w;
            framed.put(out, px * 0.08, 0.0);
            framed.w = w + px * 0.16;
            framed
        }
        Node::Root(inside, degree) => {
            let i = lay(inside, px, deep);
            let (up, down) = (i.up.max(px * 0.6) + px * 0.16, i.down.max(px * 0.05));
            let mut out = Set::default();
            let mut left = 0.0;
            if let Some(d) = degree {
                let d = lay(d, px * 0.55, deep + 1);
                left = (d.w - px * 0.25).max(0.0);
                out.put(d, 0.0, -(up - down) / 2.0 - px * 0.1);
            }
            let sign = px * 0.55;
            let mid = (up - down) / 2.0;
            let pts = vec![
                (left, -mid + px * 0.02),
                (left + sign * 0.25, -mid - px * 0.06),
                (left + sign * 0.55, down),
                (left + sign, -up),
                (left + sign + i.w + px * 0.08, -up),
            ];
            out.items.push(Item::Line { pts, curved: false, wide: thin });
            let w = left + sign + i.w + px * 0.12;
            out.put(i, left + sign + px * 0.04, 0.0);
            (out.w, out.up, out.down) = (w, out.up.max(up + thin), out.down.max(down + thin));
            out
        }
        Node::Script(base, low, high) => {
            let b = lay(base, px, deep);
            let small = (px * 0.7).max(1.0);
            let (w, up, down) = (b.w, b.up, b.down);
            // A leaning letter leaves its raised one a little room.
            let lean = if matches!(**base, Node::Var(_)) { px * 0.05 } else { px * 0.02 };
            let mut out = Set::default();
            out.put(b, 0.0, 0.0);
            let tall = up > px * 0.8;
            let mut right = w;
            let mut foot = f32::MIN;
            if let Some(h) = high {
                let h = lay(h, small, deep + 1);
                let y = if tall { up - px * 0.3 } else { px * if low.is_some() { 0.44 } else { 0.36 } };
                foot = -y + h.down;
                right = right.max(w + lean + h.w);
                out.put(h, w + lean, -y);
            }
            if let Some(l) = low {
                let l = lay(l, small, deep + 1);
                let y = if tall { down + px * 0.08 } else { px * 0.18 };
                // Clear of what is raised over it.
                let y = y.max(foot + px * 0.06 + l.up);
                right = right.max(w + l.w);
                out.put(l, w, y);
            }
            out.w = right + px * 0.04;
            out
        }
        Node::Big(sign, low, high) => {
            let big = px * if deep == 0 { 1.5 } else { 1.25 };
            let mut s = word(sign, big, false);
            (s.up, s.down) = (big * 0.72, big * 0.22);
            // On the axis.
            let y = (s.up - s.down) / 2.0 - axis(px);
            let (sw, su, sd) = (s.w, s.up - y, s.down + y);
            let (l, h) = (low.as_ref().map(|l| lay(l, px * 0.65, deep + 1)), high.as_ref().map(|h| lay(h, px * 0.65, deep + 1)));
            let mut out = Set::default();
            if sign == "∫" {
                out.put(s, 0.0, y);
                if let Some(h) = h {
                    out.put(h, sw, -su + px * 0.3);
                }
                if let Some(l) = l {
                    out.put(l, sw * 0.8, sd);
                }
            } else {
                let w = [sw, l.as_ref().map_or(0.0, |l| l.w), h.as_ref().map_or(0.0, |h| h.w)].into_iter().fold(0.0, f32::max);
                out.put(s, (w - sw) / 2.0, y);
                if let Some(h) = h {
                    let (hw, hd) = (h.w, h.down);
                    out.put(h, (w - hw) / 2.0, -(su + px * 0.12 + hd));
                }
                if let Some(l) = l {
                    let (lw, lu) = (l.w, l.up);
                    out.put(l, (w - lw) / 2.0, sd + px * 0.14 + lu);
                }
                out.w = w;
            }
            out.w += px * 0.12;
            out
        }
        Node::Fence(open, inside, close) => {
            let i = lay(inside, px, deep);
            let ax = axis(px);
            // As far over the axis as under it.
            let half = (i.up - ax).max(i.down + ax).max(px * 0.45) + px * 0.06;
            let mut out = Set::default();
            let mut x = fence(&mut out, open, 0.0, half, ax, px, true);
            let w = i.w;
            out.put(i, x, 0.0);
            x = x + w + fence(&mut out, close, x + w, half, ax, px, false);
            (out.w, out.up, out.down) = (x, out.up.max(half + ax), out.down.max(half - ax));
            out
        }
        Node::Over(mark, inside) => {
            let i = lay(inside, px, deep);
            let (w, up) = (i.w, i.up);
            let lean = if matches!(**inside, Node::Var(_)) { px * 0.07 } else { 0.0 };
            let mut out = Set::default();
            out.put(i, 0.0, 0.0);
            let y = -(up + px * 0.1);
            let mid = w / 2.0 + lean;
            let half = (w * 0.45).clamp(px * 0.16, px * 0.45);
            match mark {
                '\u{304}' => {
                    let half = (w / 2.0).max(px * 0.18);
                    out.items.push(Item::Rule { x: mid - half + lean * 0.3, y: y - thin, w: half * 2.0 - lean * 0.6, h: thin });
                }
                '\u{302}' => {
                    let pts = vec![(mid - half, y), (mid, y - px * 0.14), (mid + half, y)];
                    out.items.push(Item::Line { pts, curved: false, wide: thin });
                }
                '\u{307}' => out.items.push(Item::Line {
                    pts: vec![(mid, y - px * 0.03), (mid + 0.1, y - px * 0.03)],
                    curved: false,
                    wide: thin * 2.4,
                }),
                '\u{303}' => {
                    let d = px * 0.06;
                    let pts = (0..=12)
                        .map(|k| k as f32 / 12.0)
                        .map(|t| (mid - half + 2.0 * half * t, y - d - d * (t * std::f32::consts::TAU).sin()));
                    out.items.push(Item::Line { pts: pts.collect(), curved: false, wide: thin });
                }
                _ => {
                    let (a, b, d) = (mid - half, mid + half, px * 0.07);
                    let y = y - d;
                    out.items.push(Item::Line {
                        pts: vec![(a, y), (b, y), (b - d, y - d), (b, y), (b - d, y + d)],
                        curved: false,
                        wide: thin,
                    });
                }
            }
            out.up += px * 0.26;
            out
        }
    }
}

fn row(all: &[Node], px: f32, deep: usize) -> Set {
    let mut out = Set::default();
    let mut x = 0.0f32;
    let mut before: Option<&Node> = None;
    // A name or a word: something of letters, also with a lowered or raised one.
    fn name(n: &Node) -> bool {
        match n {
            Node::Text(t) => t.chars().count() > 1 && t.chars().any(char::is_alphabetic),
            Node::Script(b, ..) => name(b),
            _ => false,
        }
    }
    let plain = |n: &Node| {
        matches!(n, Node::Text(_) | Node::Var(_) | Node::Script(..) | Node::Frac(..) | Node::Root(..) | Node::Big(..) | Node::Fence(..))
    };
    for (k, n) in all.iter().enumerate() {
        if matches!(n, Node::Row(r) if r.is_empty()) {
            continue;
        }
        let s = lay(n, px, deep);
        if let Node::Sign(t) = n {
            // Before a number, or after another sign or a bracket, it is the number's own.
            let own = matches!(t.as_str(), "−" | "+" | "±")
                && before.is_none_or(|b| {
                    matches!(b, Node::Sign(_)) || matches!(b, Node::Mark(m) if matches!(m.as_str(), "(" | "[" | "{" | ","))
                });
            let room = if own || k + 1 == all.len() { 0.0 } else { px * 0.26 * if deep > 1 { 0.7 } else { 1.0 } };
            x += if own { 0.0 } else { room };
            let w = s.w;
            out.put(s, x, 0.0);
            x += w + room;
        } else {
            if before.is_some_and(|b| (name(b) && plain(n)) || (name(n) && plain(b))) {
                x += px * 0.17;
            }
            let w = s.w;
            out.put(s, x, 0.0);
            x += w;
            if matches!(n, Node::Mark(m) if m == ",") {
                x += px * 0.17;
            }
        }
        before = Some(n);
    }
    out.w = x;
    out
}

/// A bracket `half` over and under the axis, at `x`; how wide.
fn fence(out: &mut Set, sign: &str, x: f32, half: f32, ax: f32, px: f32, opens: bool) -> f32 {
    let thin = (px * 0.055).max(0.6);
    let (top, mid, foot) = (-ax - half, -ax, -ax + half);
    let w = px * 0.32;
    // From the outer side to the inner.
    let at = |t: f32| if opens { x + w * t } else { x + w * (1.0 - t) };
    let mut line = |pts: Vec<(f32, f32)>, curved: bool| out.items.push(Item::Line { pts, curved, wide: thin });
    match sign {
        "" => return px * 0.05,
        "(" | ")" => line(vec![(at(0.85), top), (at(0.05), mid), (at(0.85), foot)], true),
        "[" | "]" => line(vec![(at(0.85), top), (at(0.35), top), (at(0.35), foot), (at(0.85), foot)], false),
        "{" | "}" => {
            line(vec![(at(0.9), top), (at(0.5), top + half * 0.2), (at(0.5), mid - half * 0.2), (at(0.15), mid)], true);
            line(vec![(at(0.15), mid), (at(0.5), mid + half * 0.2), (at(0.5), foot - half * 0.2), (at(0.9), foot)], true);
        }
        "‖" => {
            line(vec![(at(0.35), top), (at(0.35), foot)], false);
            line(vec![(at(0.65), top), (at(0.65), foot)], false);
        }
        _ => line(vec![(at(0.5), top), (at(0.5), foot)], false),
    }
    w
}

/// Draws an equation laid out, its left end at `x` and its baseline at `y`.
pub fn draw(pm: &mut Canvas, s: &Set, x: f32, y: f32, color: Rgba) {
    for i in &s.items {
        match i {
            Item::Text { t, x: a, y: b, px, italic } => {
                let f = face(*italic);
                text::styled_at(pm, t, x + a, y + b - text::baseline_drop(*px, f), *px, color, f, 0.0);
            }
            Item::Rule { x: a, y: b, w, h } => {
                if let Some(r) = Rect::from_xywh(x + a, y + b, w.max(0.1), h.max(0.1)) {
                    pm.fill_rect(r, &paint(color), Transform::identity(), None);
                }
            }
            Item::Line { pts, curved, wide } => {
                let mut pb = PathBuilder::new();
                let at = |p: &(f32, f32)| (x + p.0, y + p.1);
                match pts.as_slice() {
                    [a, b, c] if *curved => {
                        let (a, b, c) = (at(a), at(b), at(c));
                        pb.move_to(a.0, a.1);
                        // Through the middle point.
                        pb.quad_to(2.0 * b.0 - (a.0 + c.0) / 2.0, 2.0 * b.1 - (a.1 + c.1) / 2.0, c.0, c.1);
                    }
                    [a, b, c, d] if *curved => {
                        let (a, b, c, d) = (at(a), at(b), at(c), at(d));
                        pb.move_to(a.0, a.1);
                        pb.cubic_to(b.0, a.1, b.0, b.1, b.0, (b.1 + c.1) / 2.0);
                        pb.cubic_to(c.0, c.1, c.0, d.1, d.0, d.1);
                    }
                    [first, rest @ ..] => {
                        let a = at(first);
                        pb.move_to(a.0, a.1);
                        for p in rest {
                            let p = at(p);
                            pb.line_to(p.0, p.1);
                        }
                    }
                    [] => {}
                }
                if let Some(path) = pb.finish() {
                    let st = Stroke {
                        width: *wide,
                        line_cap: tiny_skia::LineCap::Round,
                        line_join: tiny_skia::LineJoin::Round,
                        ..Stroke::default()
                    };
                    pm.stroke_path(&path, &paint(color), &st, Transform::identity(), None);
                }
            }
        }
    }
}

/// An equation as a picture without a ground, `px` pixels to the em.
pub fn picture(typed: &str, px: f32, color: Rgba) -> Result<tiny_skia::Pixmap, String> {
    let s = set(&rustgis_map::equation::read(typed)?, px);
    let pad = (px * 0.15).ceil();
    let side = |v: f32| (v + 2.0 * pad).ceil().clamp(1.0, 6000.0) as u32;
    let mut c = Canvas::new(side(s.w), side(s.up + s.down)).ok_or("too large an equation")?;
    draw(&mut c, &s, pad, pad + s.up, color);
    Ok(c.into_pixmap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_equation_is_drawn_within_its_box() {
        let mut sheet: Vec<tiny_skia::Pixmap> = Vec::new();
        for (name, e, _) in rustgis_map::equation::READY {
            let s = set(&rustgis_map::equation::read(e).unwrap(), 40.0);
            assert!(s.w > 40.0 && s.up > 10.0, "{name}");
            // Nothing outside the box it says.
            let (w, h) = ((s.w + 80.0) as u32, (s.up + s.down + 80.0) as u32);
            let mut c = Canvas::new(w, h).unwrap();
            draw(&mut c, &s, 40.0, 40.0 + s.up, Rgba::rgb(0, 0, 0));
            let pm = c.into_pixmap();
            let inked = |x: u32, y: u32| pm.pixel(x, y).is_some_and(|p| p.alpha() > 40);
            for x in 0..w {
                assert!(!(0..30).any(|y| inked(x, y) || inked(x, h - 1 - y)), "{name} over or under its box at {x}");
            }
            for y in 0..h {
                assert!(!(0..30).any(|x| inked(x, y) || inked(w - 1 - x, y)), "{name} beside its box at {y}");
            }
            sheet.push(pm);
        }
        if let Some(path) = std::env::var_os("KHGIS_EQUATIONS") {
            let (w, h) = (1700, sheet.iter().map(|p| p.height()).sum::<u32>() / 2 + 200);
            let mut all = tiny_skia::Pixmap::new(w, h).unwrap();
            all.fill(tiny_skia::Color::WHITE);
            let (mut x, mut y) = (0, 0);
            for p in &sheet {
                if y + p.height() > h {
                    (x, y) = (850, 0);
                }
                all.draw_pixmap(x, y as i32, p.as_ref(), &Default::default(), Transform::identity(), None);
                y += p.height();
            }
            all.save_png(path).unwrap();
        }
    }
}
