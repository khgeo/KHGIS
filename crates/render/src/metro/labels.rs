//! Sets a map out: the ground, the lines, the stations' marks and names (each where it is
//! clearest), the lines' names, the key and the title.

use rustgis_map::Rgba;
use rustgis_map::layout::PathNode;

use super::route::{self, along, dot, length, normal, off, sub, way};
use super::{Align, AreaKind, Drawing, Look, Mark, Metro, Of, Part, Pen, Side, Spot, Station, Stroke, Style, style};
use crate::{report, text};

const WHITE: Rgba = Rgba::rgb(0xFF, 0xFF, 0xFF);

/// A box round `mid`, turned.
#[derive(Clone, Copy)]
struct Boxed {
    mid: Spot,
    half: Spot,
    /// Its own way across.
    u: Spot,
}

impl Boxed {
    fn own(&self, p: Spot) -> Spot {
        let d = sub(p, self.mid);
        [dot(d, self.u), dot(d, normal(self.u))]
    }

    fn corners(&self) -> [Spot; 4] {
        let v = normal(self.u);
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| along(along(self.mid, self.u, a * self.half[0]), v, b * self.half[1]))
    }

    fn apart(&self, o: &Boxed) -> bool {
        let clear = |a: &Boxed, b: &Boxed| {
            let own = b.corners().map(|p| a.own(p));
            (0..2).any(|i| own.iter().all(|p| p[i] >= a.half[i]) || own.iter().all(|p| p[i] <= -a.half[i]))
        };
        clear(self, o) || clear(o, self)
    }

    /// How much of the stretch `a` to `b`, `wide` to each side, is in it.
    fn crossed(&self, a: Spot, b: Spot, wide: f64) -> f64 {
        let (p, q) = (self.own(a), self.own(b));
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for i in 0..2 {
            let h = self.half[i] + wide;
            let d = q[i] - p[i];
            if d.abs() < 1e-9 {
                if p[i].abs() >= h {
                    return 0.0;
                }
                continue;
            }
            let (t, s) = ((-h - p[i]) / d, (h - p[i]) / d);
            (lo, hi) = (lo.max(t.min(s)), hi.min(t.max(s)));
        }
        (hi - lo).max(0.0) * length(sub(b, a))
    }
}

/// Words as they are set: lines wrapped, the second name under the first.
struct Words {
    first: String,
    second: String,
    w: f64,
    h1: f64,
    h2: f64,
}

/// A line of words' height in millimetres.
fn high(pt: f64) -> f64 {
    f64::from(text::line_pitch(pt as f32)) * 25.4 / 96.0
}

fn khmer(s: &str) -> bool {
    s.chars().any(|c| ('\u{1780}'..='\u{17FF}').contains(&c))
}

fn wide(s: &str, pt: f64, bold: bool) -> f64 {
    s.lines().map(|l| report::width_mm(l, pt as f32, bold)).fold(0.0, f64::max)
}

fn wrapped(s: &str, pt: f64, bold: bool, most: f64) -> String {
    let s = s.trim();
    let most = (most * 96.0 / 25.4) as f32;
    s.lines().flat_map(|l| text::wrap(l, pt as f32, bold, 0.0, most)).collect::<Vec<_>>().join("\n")
}

fn words(name: &str, name2: &str, pt: f64, bold: bool, most: f64) -> Words {
    let small = pt * SECOND;
    let (first, second) = (wrapped(name, pt, bold, most), wrapped(name2, small, false, most * 1.1));
    let w = wide(&first, pt, bold).max(wide(&second, small, false)) + 0.4;
    let h = |s: &str, pt: f64| s.lines().count() as f64 * high(pt);
    // A Khmer vowel under a subscript reaches lower: room for it over what follows.
    let deep = if !second.is_empty() && khmer(&first) { pt * 0.15 } else { 0.0 };
    Words { h1: h(&first, pt) + deep, h2: h(&second, small), first, second, w }
}

/// The second name's size, of the first's.
const SECOND: f64 = 0.8;

/// The corners of `path` rounded: `r` for a turn along the middle of the bundle.
fn rounded(path: &[Spot], r: f64, closed: bool) -> Vec<PathNode> {
    let mut p: Vec<Spot> = Vec::new();
    for q in path {
        if p.last().is_none_or(|l| length(sub(*q, *l)) > 1e-6) {
            p.push(*q);
        }
    }
    if closed && p.len() > 2 && p.first().zip(p.last()).is_some_and(|(a, b)| length(sub(*a, *b)) < 1e-6) {
        p.pop();
    }
    let n = p.len();
    if n < 3 {
        return p.iter().map(|q| PathNode::corner(q[0], q[1])).collect();
    }
    let get = |i: usize| p.get(i % n).copied().unwrap_or_default();
    let mut out = Vec::new();
    for i in 0..n {
        let b = get(i);
        if !closed && (i == 0 || i + 1 == n) {
            out.push(PathNode::corner(b[0], b[1]));
            continue;
        }
        let (a, c) = (get(i + n - 1), get(i + 1));
        let (u, v) = (way(a, b), way(b, c));
        let angle = dot(u, v).clamp(-1.0, 1.0).acos();
        if angle < 0.02 {
            continue;
        }
        let room = |q: Spot, end: bool| length(sub(b, q)) * if end { 0.9 } else { 0.5 };
        let cut = (r * (angle / 2.0).tan()).min(room(a, !closed && i == 1)).min(room(c, !closed && i + 2 == n));
        let r = cut / (angle / 2.0).tan();
        let arm = (4.0 / 3.0 * (angle / 4.0).tan() * r).min(cut);
        let (s, e) = (along(b, u, -cut), along(b, v, cut));
        out.push(PathNode { x: s[0], y: s[1], handle_in: None, handle_out: Some(along(s, u, arm)) });
        out.push(PathNode { x: e[0], y: e[1], handle_in: Some(along(e, v, -arm)), handle_out: None });
    }
    out
}

/// `nodes` as places, their curves in short pieces.
fn pieces(nodes: &[PathNode]) -> Vec<Spot> {
    let mut out: Vec<Spot> = nodes.first().map(|n| [n.x, n.y]).into_iter().collect();
    for w in nodes.windows(2) {
        let [a, b] = w else { continue };
        if let (Some(p), Some(q)) = (a.handle_out, b.handle_in) {
            for k in 1..16 {
                let (t, u) = (f64::from(k) / 16.0, 1.0 - f64::from(k) / 16.0);
                let mix = |i: usize, a: f64, b: f64| u * u * u * a + 3.0 * u * u * t * p[i] + 3.0 * u * t * t * q[i] + t * t * t * b;
                out.push([mix(0, a.x, b.x), mix(1, a.y, b.y)]);
            }
        }
        out.push([b.x, b.y]);
    }
    out
}

/// The place on `path` nearest `p`.
fn nearest(path: &[Spot], p: Spot) -> Option<Spot> {
    let on = path.windows(2).filter_map(|w| {
        let (a, b) = (*w.first()?, *w.get(1)?);
        let u = way(a, b);
        Some(along(a, u, dot(sub(p, a), u).clamp(0.0, length(sub(b, a)))))
    });
    on.min_by(|a, b| length(sub(*a, p)).total_cmp(&length(sub(*b, p))))
}

/// A circle, or a rounded band from `a` to `b`, `r` to each side.
fn capsule(a: Spot, b: Spot, r: f64) -> Vec<PathNode> {
    const K: f64 = 0.552_284_75;
    let u = way(a, b);
    let v = normal(u);
    let at = |o: Spot, x: f64, y: f64| along(along(o, u, x * r), v, y * r);
    let node = |p: Spot, i: Spot, o: Spot| PathNode { x: p[0], y: p[1], handle_in: Some(i), handle_out: Some(o) };
    let far = length(sub(b, a)) > 1e-6;
    let mut out = vec![
        node(at(b, 0.0, -1.0), if far { at(b, 0.0, -1.0) } else { at(b, -K, -1.0) }, at(b, K, -1.0)),
        node(at(b, 1.0, 0.0), at(b, 1.0, -K), at(b, 1.0, K)),
        node(at(b, 0.0, 1.0), at(b, K, 1.0), if far { at(b, 0.0, 1.0) } else { at(b, -K, 1.0) }),
    ];
    if far {
        out.push(node(at(a, 0.0, 1.0), at(a, 0.0, 1.0), at(a, -K, 1.0)));
    }
    out.push(node(at(a, -1.0, 0.0), at(a, -1.0, K), at(a, -1.0, -K)));
    if far {
        out.push(node(at(a, 0.0, -1.0), at(a, -K, -1.0), at(a, 0.0, -1.0)));
    }
    out
}

fn boxed(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<PathNode> {
    rounded(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], r.min(h / 2.0).min(w / 2.0) * 0.99, true)
}

/// A station with its lines' places: where its mark is, and how much room it takes.
struct Stop<'a> {
    s: &'a Station,
    /// Each line that calls, with its place and way.
    calls: Vec<(usize, Spot, Spot)>,
    /// The two places furthest apart, and half the mark's width.
    ends: (Spot, Spot),
    half: f64,
    /// Lines meet here.
    meets: bool,
}

impl Stop<'_> {
    fn mid(&self) -> Spot {
        [(self.ends.0[0] + self.ends.1[0]) / 2.0, (self.ends.0[1] + self.ends.1[1]) / 2.0]
    }

    fn way(&self) -> Spot {
        self.calls.first().map_or([1.0, 0.0], |c| c.2)
    }

    /// How far its mark reaches from the middle in direction `d`.
    fn reach(&self, d: Spot) -> f64 {
        let m = self.mid();
        dot(sub(self.ends.0, m), d).max(dot(sub(self.ends.1, m), d)) + self.half
    }
}

fn stops<'a>(m: &'a Metro, t: &route::Tracks, st: &Style) -> Vec<Stop<'a>> {
    m.stations
        .iter()
        .filter(|s| s.mark != Mark::Bend)
        .map(|s| {
            let mut calls: Vec<(usize, Spot, Spot)> = Vec::new();
            for (id, line, p, u) in &t.calls {
                if *id == s.id && !calls.iter().any(|c| c.0 == *line && length(sub(c.1, *p)) < 1e-6) {
                    calls.push((*line, *p, *u));
                }
            }
            // Badges on one place, where one line ends and another passes, are put side by side.
            if m.look == Look::Badges {
                let over = normal(calls.first().map_or([1.0, 0.0], |c| c.2));
                for k in 1..calls.len() {
                    let (done, rest) = calls.split_at_mut(k);
                    if let Some(c) = rest.first_mut() {
                        for _ in 0..done.len() {
                            if done.iter().any(|d| length(sub(d.1, c.1)) < st.step * 0.6) {
                                c.1 = along(c.1, over, st.step);
                            }
                        }
                    }
                }
            }
            let own = s.at.map(|v| v * m.cell);
            let places: Vec<Spot> = if calls.is_empty() { vec![own] } else { calls.iter().map(|c| c.1).collect() };
            let mut ends = (places.first().copied().unwrap_or(own), places.first().copied().unwrap_or(own));
            for a in &places {
                for b in &places {
                    if length(sub(*b, *a)) > length(sub(ends.1, ends.0)) {
                        ends = (*a, *b);
                    }
                }
            }
            let several = calls.iter().any(|c| calls.first().is_some_and(|f| f.0 != c.0));
            let meets = match s.mark {
                Mark::Auto => several,
                Mark::Interchange | Mark::Major => true,
                Mark::Stop | Mark::Bend => false,
            };
            let half = match (m.look, meets) {
                (_, true) if s.mark == Mark::Major => st.width * 1.15,
                (Look::Badges, _) => st.width * 0.62,
                (Look::Ticks, true) => st.width * 1.05,
                (Look::Ticks, false) => st.width * 0.5,
                (_, true) => st.width * 0.8,
                (_, false) => st.width * 0.5,
            };
            Stop { s, calls, ends, half, meets }
        })
        .collect()
}

/// A name placed: its words, box, and which way it is from the station.
struct Placed {
    words: Words,
    at: Boxed,
    align: Align,
    side: Side,
}

/// Where words go on `side` of a station.
fn put(stop: &Stop, w: &Words, side: Side, gap: f64) -> (Boxed, Align) {
    let (hw, hh) = (w.w / 2.0, (w.h1 + w.h2) / 2.0);
    let mid = stop.mid();
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let plain = |d: Spot, shift: Spot, align| {
        (Boxed { mid: [mid[0] + d[0] + shift[0], mid[1] + d[1] + shift[1]], half: [hw, hh], u: [1.0, 0.0] }, align)
    };
    let far = |d: Spot| stop.reach(d) + gap;
    // Words stand a little off their box's edge above and below; less room is left there.
    let lift = hh - gap * 0.35;
    match side {
        Side::Auto | Side::Right => plain([far([1.0, 0.0]), 0.0], [hw, 0.0], Align::Left),
        Side::Left => plain([-far([-1.0, 0.0]), 0.0], [-hw, 0.0], Align::Right),
        Side::Above => plain([0.0, -far([0.0, -1.0])], [0.0, -lift], Align::Center),
        Side::Below => plain([0.0, far([0.0, 1.0])], [0.0, lift], Align::Center),
        Side::AboveRight => plain([far([s, -s]) * s, -far([s, -s]) * s], [hw, -lift], Align::Left),
        Side::AboveLeft => plain([-far([-s, -s]) * s, -far([-s, -s]) * s], [-hw, -lift], Align::Right),
        Side::BelowRight => plain([far([s, s]) * s, far([s, s]) * s], [hw, lift], Align::Left),
        Side::BelowLeft => plain([-far([-s, s]) * s, far([-s, s]) * s], [-hw, lift], Align::Right),
        Side::SlantUp | Side::SlantDown => {
            let u = if side == Side::SlantUp { [s, -s] } else { [s, s] };
            let v = [0.0, if side == Side::SlantUp { -1.0 } else { 1.0 }];
            let start = along(mid, v, stop.reach(v) + gap * 0.6);
            (Boxed { mid: along(start, u, hw + gap * 0.3), half: [hw, hh], u }, Align::Left)
        }
    }
}

/// What is in the way of names: the lines' stretches, and boxes.
struct Ground {
    lines: Vec<(Spot, Spot)>,
    boxes: Vec<Boxed>,
    wide: f64,
}

impl Ground {
    fn cost(&self, b: &Boxed) -> f64 {
        let near = |p: Spot, q: Spot| off(b.mid, p, q) < length(b.half) + self.wide * 2.0;
        let on: f64 = self
            .lines
            .iter()
            .filter(|(p, q)| near(*p, *q))
            .map(|(p, q)| b.crossed(*p, *q, self.wide))
            .map(|l| if l > 0.0 { 6.0 + l } else { 0.0 })
            .sum();
        on + self.boxes.iter().filter(|o| !b.apart(o)).count() as f64 * 14.0
    }
}

fn names(m: &Metro, stops: &[Stop], ground: &Ground) -> Vec<Option<Placed>> {
    let gap = (m.cell * 0.09).max(0.5);
    let slim = [m.cell * 2.3, m.cell * 1.55];
    let options: Vec<Vec<(f64, Placed)>> = stops
        .iter()
        .map(|stop| {
            let (a, b) = m.shown(&stop.s.name, &stop.s.name2);
            if a.trim().is_empty() && b.trim().is_empty() {
                return Vec::new();
            }
            let bold = stop.meets;
            let mut out: Vec<(f64, Placed)> = Vec::new();
            let flat = stop.way()[1].abs() < 0.3;
            for (n, most) in slim.iter().enumerate() {
                let one = words(a, b, m.size, bold, *most);
                if n > 0 && out.first().is_some_and(|(_, p)| p.words.first == one.first && p.words.second == one.second) {
                    break;
                }
                for (side, _) in Side::ALL.into_iter().skip(1) {
                    if stop.s.side != Side::Auto && side != stop.s.side {
                        continue;
                    }
                    // A slanted name is on one line.
                    let slant = matches!(side, Side::SlantUp | Side::SlantDown);
                    if slant && n > 0 {
                        continue;
                    }
                    let w = words(a, b, m.size, bold, if slant { m.cell * 6.0 } else { *most });
                    let taste = match side {
                        Side::Above if flat => 0.0,
                        Side::Below if flat => 0.1,
                        Side::Right => 0.0,
                        Side::Left => 0.3,
                        Side::Above | Side::Below => 0.8,
                        Side::SlantUp => 2.6,
                        Side::SlantDown => 2.8,
                        _ => 1.0,
                    };
                    let (at, align) = put(stop, &w, side, gap);
                    // Fewer rows read better, all else alike.
                    let rows = w.first.lines().count() as f64 * 0.25;
                    out.push((taste + rows + ground.cost(&at), Placed { words: w, at, align, side }));
                }
            }
            out
        })
        .collect();
    // Each takes its best place given the others'; the crowded settle first, then all again.
    let mut chosen: Vec<Option<usize>> = options.iter().map(|o| (0..o.len()).min_by(|a, b| o[*a].0.total_cmp(&o[*b].0))).collect();
    for _ in 0..4 {
        let mut moved = false;
        for (i, o) in options.iter().enumerate() {
            let cost = |k: usize| {
                let (own, p) = &o[k];
                let hit = chosen
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .filter_map(|(j, c)| Some(&options[j][(*c)?].1.at))
                    .filter(|b| !p.at.apart(b))
                    .count();
                own + hit as f64 * 11.0
            };
            let best = (0..o.len()).min_by(|a, b| cost(*a).total_cmp(&cost(*b)));
            if best != chosen[i] {
                (chosen[i], moved) = (best, true);
            }
        }
        if !moved {
            break;
        }
    }
    options.into_iter().zip(chosen).map(|(o, c)| o.into_iter().nth(c?).map(|x| x.1)).collect()
}

/// The words of a name as parts: the first over the second.
fn written(of: Of, p: &Placed, pt: f64, bold: bool, ink: Rgba, dim: Rgba) -> Vec<Part> {
    let v = normal(p.at.u);
    let angle = p.at.u[1].atan2(p.at.u[0]).to_degrees();
    let all = p.words.h1 + p.words.h2;
    let one = |text: &str, from: f64, h: f64, pt: f64, bold: bool, color: Rgba| Part::Text {
        of,
        text: text.to_string(),
        mid: along(p.at.mid, v, from + h / 2.0 - all / 2.0),
        size: [p.words.w, h],
        pt,
        align: p.align,
        bold,
        color,
        angle,
    };
    let mut out = Vec::new();
    if !p.words.first.is_empty() {
        out.push(one(&p.words.first, 0.0, p.words.h1, pt, bold, ink));
    }
    if !p.words.second.is_empty() {
        out.push(one(&p.words.second, p.words.h1, p.words.h2, pt * SECOND, false, dim));
    }
    out
}

fn pen(color: Rgba, width: f64) -> Pen {
    Pen { color, width, dash: Vec::new() }
}

fn path(of: Of, nodes: Vec<PathNode>, closed: bool, fill: Option<Rgba>, pens: Vec<Pen>) -> Part {
    Part::Path { of, nodes, closed, fill, pens, flat: false }
}

/// White or dark, whichever is read on `c`.
fn over(c: Rgba) -> Rgba {
    let l = 0.299 * f64::from(c.r()) + 0.587 * f64::from(c.g()) + 0.114 * f64::from(c.b());
    if l > 165.0 { Rgba::rgb(0x1D, 0x2A, 0x36) } else { WHITE }
}

/// A line's strokes.
fn pens(m: &Metro, i: usize, st: &Style) -> Vec<Pen> {
    let Some(l) = m.lines.get(i) else { return Vec::new() };
    let w = st.width;
    match l.stroke {
        Stroke::Solid => vec![pen(l.color, w)],
        Stroke::Double => vec![pen(l.color, w), pen(st.paper, w * 0.5)],
        Stroke::Dashed => vec![pen(l.color, w), Pen { color: st.paper, width: w * 0.62, dash: vec![w * 1.4, w * 1.4] }],
    }
}

/// A round badge with a line's letter; a pill for a longer one.
fn badge(of: Of, m: &Metro, i: usize, at: Spot, r: f64, fill: Rgba, ink: Rgba) -> Vec<Part> {
    let text = m.badge(i);
    let pt = r * 1.25 * 72.0 / 25.4;
    let w = wide(&text, pt, true);
    let more = (w / 2.0 - r * 0.62).max(0.0);
    vec![
        path(of, capsule([at[0] - more, at[1]], [at[0] + more, at[1]], r), true, Some(fill), vec![]),
        Part::Text { of, text, mid: at, size: [w + 0.4, high(pt)], pt, align: Align::Center, bold: true, color: ink, angle: 0.0 },
    ]
}

/// A station's mark.
fn mark(m: &Metro, stop: &Stop, side: Option<Side>, label: Option<Spot>, st: &Style) -> Vec<Part> {
    let of = Of::Station(stop.s.id);
    let (a, b) = stop.ends;
    let color = stop.calls.first().and_then(|c| m.lines.get(c.0)).map_or(st.dim, |l| l.color);
    let major = stop.s.mark == Mark::Major;
    if stop.meets {
        let line = (st.width * if m.look == Look::Ticks { 0.32 } else { 0.24 }).max(0.25);
        let fill = if m.look == Look::Night { st.paper } else { WHITE };
        let edge = if major && stop.calls.len() == 1 { color } else { st.ink };
        let mut out = vec![path(of, capsule(a, b, stop.half - line / 2.0), true, Some(fill), vec![pen(edge, line)])];
        if m.look == Look::Badges {
            for (i, p, _) in &stop.calls {
                out.extend(badge(of, m, *i, *p, st.width * 0.4, st.ink, st.paper));
            }
        } else if major {
            out.push(path(of, capsule(a, b, stop.half * 0.42), true, Some(edge), vec![]));
        }
        return out;
    }
    match m.look {
        Look::Badges => stop.calls.iter().flat_map(|(i, p, _)| badge(of, m, *i, *p, st.width * 0.4, st.ink, st.paper)).collect(),
        Look::Ticks if !stop.calls.is_empty() => {
            // To the name's side of the line; at a line's end, across it.
            let u = stop.way();
            let v = normal(u);
            let to = label.map_or([0.0, -1.0], |l| sub(l, stop.mid()));
            let v = if dot(v, to) < 0.0 { v.map(|x| -x) } else { v };
            let end = stop
                .calls
                .first()
                .and_then(|c| m.lines.get(c.0))
                .is_some_and(|l| !l.ring && (l.stops.first() == Some(&stop.s.id) || l.stops.last() == Some(&stop.s.id)));
            let sideways = matches!(side, Some(Side::Left | Side::Right)) && end;
            let from = if end || sideways { along(a, v, -st.width * 1.15) } else { a };
            let nodes = [from, along(a, v, st.width * 1.15)].map(|p| PathNode::corner(p[0], p[1])).to_vec();
            vec![Part::Path { of, nodes, closed: false, fill: None, pens: vec![pen(color, st.width * 0.75)], flat: true }]
        }
        _ if stop.calls.is_empty() => {
            vec![path(of, capsule(a, b, st.width * 0.4), true, Some(st.paper), vec![pen(st.dim, st.width * 0.2)])]
        }
        _ => vec![path(of, capsule(a, b, st.width * 0.27), true, Some(if m.look == Look::Night { st.paper } else { WHITE }), vec![])],
    }
}

/// Rivers and parks, with their names.
fn ground(m: &Metro, st: &Style) -> Vec<Part> {
    let mut out = Vec::new();
    for (i, a) in m.areas.iter().enumerate() {
        let of = Of::Area(i);
        let p: Vec<Spot> = a.points.iter().map(|p| p.map(|v| v * m.cell)).collect();
        let (Some(first), Some(last)) = (p.first(), p.last()) else { continue };
        let ink = |c: Rgba| {
            let k = if m.look == Look::Night { 1.9 } else { 0.62 };
            let part = |v: u8| (f64::from(v) * k).min(255.0) as u8;
            Rgba::rgb(part(c.r()), part(c.g()), part(c.b()))
        };
        let pt = m.size * 0.95;
        let mut name = |mid: Spot, u: Spot, c: Rgba| {
            if !a.name.trim().is_empty() {
                // Read from the left.
                let u = if u[0] < -1e-6 { u.map(|v| -v) } else { u };
                out.push(Part::Text {
                    of,
                    text: a.name.trim().to_string(),
                    mid,
                    size: [wide(&a.name, pt, false) + 0.4, high(pt)],
                    pt,
                    align: Align::Center,
                    bold: false,
                    color: ink(c),
                    angle: u[1].atan2(u[0]).to_degrees(),
                });
            }
        };
        match a.kind {
            AreaKind::River => {
                let c = a.color.unwrap_or(st.river);
                // Its name along its longest stretch.
                let long = p
                    .windows(2)
                    .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
                    .max_by(|x, y| length(sub(x.1, x.0)).total_cmp(&length(sub(y.1, y.0))));
                if let Some((a, b)) = long {
                    name([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], way(a, b), c);
                }
                let ring = p.len() > 3 && length(sub(*first, *last)) < 1e-6;
                let nodes = rounded(&p, m.cell * 0.9 + a.width * m.cell / 2.0, ring);
                out.insert(0, Part::Path { of, nodes, closed: ring, fill: None, pens: vec![pen(c, a.width * m.cell)], flat: true });
            }
            AreaKind::Park if p.len() > 2 => {
                let c = a.color.unwrap_or(st.park);
                let n = p.len() as f64;
                name(p.iter().fold([0.0, 0.0], |s, q| [s[0] + q[0] / n, s[1] + q[1] / n]), [1.0, 0.0], c);
                out.insert(0, path(of, rounded(&p, m.cell * 0.35, true), true, Some(c), vec![]));
            }
            AreaKind::Park => {}
        }
    }
    // (Patches and bands first, their names over them all.)
    out.sort_by_key(|p| matches!(p, Part::Text { .. }));
    out
}

/// Each line's name on a tab before its first station.
fn heads(m: &Metro, t: &route::Tracks, st: &Style) -> Vec<(Boxed, Vec<Part>)> {
    if !m.ends {
        return Vec::new();
    }
    let mut out: Vec<(Boxed, Vec<Part>)> = Vec::new();
    for (i, l) in m.lines.iter().enumerate() {
        let Some(((a, _), (b, _))) = t.lines.get(i).and_then(|p| Some((*p.first()?, *p.get(1)?))) else { continue };
        let (n1, n2) = m.shown(&l.name, &l.name2);
        if n1.trim().is_empty() || l.ring {
            continue;
        }
        let u = way(a, b);
        let pt = m.size * 1.15;
        let w = words(n1, n2, pt, true, m.cell * 4.0);
        let half = [w.w / 2.0 + pt * 0.16, (w.h1 + w.h2) / 2.0 + pt * 0.03];
        let gap = st.width * 1.6 + m.cell * 0.12;
        // Behind the way it leaves.
        let back = (half[0] * u[0].abs()).min(if u[0].abs() > 0.3 { f64::MAX } else { 0.0 }).max(half[1] * u[1].abs());
        let mut mid = along(a, u, -(gap + back));
        // Lines that start together have their names one over another.
        let mut at = Boxed { mid, half, u: [1.0, 0.0] };
        while out.iter().any(|(o, _)| !at.apart(o)) {
            mid[1] += half[1] * 2.0 + 0.6;
            at.mid = mid;
        }
        let of = Of::Line(i);
        let ink = over(l.color);
        let mut parts =
            vec![path(of, boxed(mid[0] - half[0], mid[1] - half[1], half[0] * 2.0, half[1] * 2.0, pt * 0.12), true, Some(l.color), vec![])];
        let placed = Placed { words: w, at, align: Align::Center, side: Side::Left };
        parts.extend(written(of, &placed, pt, true, ink, ink));
        out.push((at, parts));
    }
    out
}

/// The key: each line's colour and name, in as many columns as go under the map.
fn key(m: &Metro, st: &Style, under: [f64; 4]) -> (Vec<Part>, Option<[f64; 4]>) {
    let mut rows: Vec<(usize, Words)> = m
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.name.trim().is_empty())
        .map(|(i, l)| {
            let (a, b) = m.shown(&l.name, &l.name2);
            (i, words(a, b, m.size, false, f64::MAX))
        })
        .collect();
    // By number, whatever order they run side by side in.
    rows.sort_by_key(|(i, _)| (m.badge(*i).parse::<u32>().unwrap_or(u32::MAX), *i));
    if !m.key || rows.is_empty() {
        return (Vec::new(), None);
    }
    let bar = m.cell * 0.9;
    let pad = m.size * 0.18;
    let col = bar + pad + rows.iter().map(|r| r.1.w).fold(0.0, f64::max) + m.cell * 0.6;
    let high = rows.iter().map(|r| r.1.h1 + r.1.h2).fold(st.width, f64::max) + m.size * 0.08;
    let across = if m.key_at.is_some() { 1 } else { (((under[2] - under[0]) / col).floor() as usize).clamp(1, rows.len()) };
    let down = rows.len().div_ceil(across);
    let at = m.key_at.map_or([under[0], under[3] + m.cell * 0.7], |p| p.map(|v| v * m.cell));
    let mut out = Vec::new();
    for (k, (i, w)) in rows.into_iter().enumerate() {
        let (x, y) = (at[0] + (k / down) as f64 * col, at[1] + (k % down) as f64 * high + high / 2.0);
        if m.look == Look::Badges {
            let c = m.lines.get(i).map_or(st.ink, |l| l.color);
            out.extend(badge(Of::Key, m, i, [x + bar / 2.0, y], st.width * 0.52, c, over(c)));
        } else {
            let nodes = vec![PathNode::corner(x + st.width / 2.0, y), PathNode::corner(x + bar - st.width / 2.0, y)];
            out.push(path(Of::Key, nodes, false, None, pens(m, i, st)));
        }
        let half = [w.w / 2.0, (w.h1 + w.h2) / 2.0];
        let at = Boxed { mid: [x + bar + pad + half[0], y], half, u: [1.0, 0.0] };
        out.extend(written(Of::Key, &Placed { words: w, at, align: Align::Left, side: Side::Right }, m.size, false, st.ink, st.dim));
    }
    let used = m.lines.iter().filter(|l| !l.name.trim().is_empty()).count().div_ceil(down);
    (out, Some([at[0], at[1], at[0] + used as f64 * col - m.cell * 0.6, at[1] + down as f64 * high]))
}

/// The box round `parts`: left, top, right, bottom.
fn around(parts: &[Part]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut take = |p: Spot, r: f64| {
        b = [b[0].min(p[0] - r), b[1].min(p[1] - r), b[2].max(p[0] + r), b[3].max(p[1] + r)];
    };
    for p in parts {
        match p {
            Part::Path { nodes, pens, .. } => {
                let r = pens.iter().map(|p| p.width).fold(0.0, f64::max) / 2.0;
                nodes.iter().for_each(|n| take([n.x, n.y], r));
            }
            Part::Text { mid, size, angle, .. } => {
                let a = angle.to_radians();
                let at = Boxed { mid: *mid, half: size.map(|v| v / 2.0), u: [a.cos(), a.sin()] };
                at.corners().into_iter().for_each(|c| take(c, 0.0));
            }
        }
    }
    if b[0] > b[2] { [0.0, 0.0, 10.0, 10.0] } else { b }
}

/// Sets `m` out.
pub fn draw(m: &Metro) -> Drawing {
    let st = style(m);
    let mut t = route::tracks(m, &st);
    let mut parts = ground(m, &st);
    // The lines, the first on top where they cross.
    for i in (0..m.lines.len()).rev() {
        let places: Vec<Spot> = t.lines.get(i).into_iter().flatten().map(|p| p.0).collect();
        if places.len() < 2 {
            continue;
        }
        let ring = m.lines.get(i).is_some_and(|l| l.ring && l.stops.len() > 2);
        let nodes = rounded(&places, st.radius + st.width, ring);
        // A station a line turns at is on the round of the turn.
        let mut round = pieces(&nodes);
        if ring {
            round.extend(round.first().copied());
        }
        for c in t.calls.iter_mut().filter(|c| c.1 == i) {
            c.2 = nearest(&round, c.2).unwrap_or(c.2);
        }
        parts.push(path(Of::Line(i), nodes, ring, None, pens(m, i, &st)));
    }
    let stops = stops(m, &t, &st);
    let heads = heads(m, &t, &st);
    let mut marks: Vec<(u32, Spot, f64)> =
        stops.iter().map(|s| (s.s.id, s.mid(), length(sub(s.ends.1, s.ends.0)) / 2.0 + s.half)).collect();
    // (A bend is seen by no one but the pointer.)
    marks.extend(m.stations.iter().filter(|s| s.mark == Mark::Bend).map(|s| (s.id, s.at.map(|v| v * m.cell), st.width / 2.0)));
    let around_mark = |s: &Stop| {
        let (a, b) = s.ends;
        Boxed { mid: s.mid(), half: [length(sub(b, a)) / 2.0 + s.half, s.half], u: way(a, b) }
    };
    let stretches = t.lines.iter().flat_map(|l| l.windows(2).filter_map(|w| Some((w.first()?.0, w.get(1)?.0)))).collect();
    let in_way =
        Ground { lines: stretches, boxes: stops.iter().map(around_mark).chain(heads.iter().map(|h| h.0)).collect(), wide: st.width / 2.0 };
    let names = names(m, &stops, &in_way);
    for (s, n) in stops.iter().zip(&names) {
        parts.extend(mark(m, s, n.as_ref().map(|n| n.side), n.as_ref().map(|n| n.at.mid), &st));
    }
    parts.extend(heads.into_iter().flat_map(|h| h.1));
    for (s, n) in stops.iter().zip(&names) {
        if let Some(n) = n {
            parts.extend(written(Of::Station(s.s.id), n, m.size, s.meets, st.ink, st.dim));
        }
    }
    let body = around(&parts);
    let (rows, key) = key(m, &st, body);
    parts.extend(rows);
    let all = around(&parts);
    let mut y = all[1] - m.cell * 0.5;
    for (text, pt, bold, color) in [(&m.subtitle, m.size * 1.35, false, st.dim), (&m.title, m.size * 2.4, true, st.ink)] {
        if text.trim().is_empty() {
            continue;
        }
        let (w, h) = (wide(text.trim(), pt, bold) + 0.6, high(pt) + if khmer(text) { pt * 0.25 } else { 0.0 });
        parts.push(Part::Text {
            of: Of::Title,
            text: text.trim().to_string(),
            mid: [all[0] + w / 2.0, y - h / 2.0],
            size: [w, h],
            pt,
            align: Align::Left,
            bold,
            color,
            angle: 0.0,
        });
        y -= h;
    }
    Drawing { bounds: around(&parts), parts, tracks: t.lines, stations: marks, key, paper: st.paper, line_width: st.width }
}
