//! What the tools do: finding the place meant by the pointer (a corner, a middle, along an axis),
//! and each act from its first click to its last, shown as it goes and given exact sizes by typing.

use std::collections::BTreeSet;

use super::build::What;
use super::eye::Eye;
use super::solid::{NEAR, Plane, Solid, V3, add, cross, dist, dot, len, mid, mul, sub, turned, unit};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Select,
    Line,
    Rectangle,
    Circle,
    Polygon,
    Push,
    Offset,
    Move,
    Rotate,
    Scale,
    Tape,
    Eraser,
    Paint,
    Wall,
    Roof,
    Stairs,
    Insert,
    Dig,
    Building,
    Sign,
    Orbit,
    Pan,
    Walk,
}

/// What is picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picked {
    pub edges: BTreeSet<(u32, u32)>,
    pub faces: BTreeSet<u32>,
    pub parts: BTreeSet<usize>,
}

impl Picked {
    pub(crate) fn is_empty(&self) -> bool {
        self.edges.is_empty() && self.faces.is_empty() && self.parts.is_empty()
    }
    pub(crate) fn clear(&mut self) {
        *self = Picked::default();
    }
    pub(crate) fn points(&self, s: &Solid) -> BTreeSet<u32> {
        let faces = self.faces.iter().filter_map(|k| s.faces.get(k)).flat_map(|f| f.rings.iter().flatten().copied());
        self.edges.iter().flat_map(|e| [e.0, e.1]).chain(faces).collect()
    }
    /// Everything that hangs together with a point.
    pub(crate) fn whole(s: &Solid, from: u32) -> Picked {
        let on = s.joined(from);
        Picked {
            edges: s.edges.iter().filter(|e| on.contains(&e.0)).copied().collect(),
            faces: s.faces.iter().filter(|(_, f)| f.rings[0].iter().any(|k| on.contains(k))).map(|(k, _)| *k).collect(),
            parts: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    End,
    Mid,
    Edge(u32, u32),
    /// Along one of the directions offered, from where the act began.
    Along(usize),
    Face,
    Ground,
}

/// The place meant.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Snap {
    pub p: V3,
    pub kind: Kind,
    /// The face under the pointer.
    pub face: Option<u32>,
    /// The part whose look is, where that is no face.
    pub part: Option<usize>,
}

impl Snap {
    /// A place of the model's own, not only somewhere on a face or the ground.
    pub(crate) fn firm(&self) -> bool {
        matches!(self.kind, Kind::End | Kind::Mid | Kind::Edge(..))
    }
}

pub(crate) const UP: V3 = [0.0, 0.0, 1.0];
pub(crate) const AXES: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], UP];

/// The edge nearest a place in the picture, within `reach`, and the place on it.
pub(crate) fn edge_at(s: &Solid, eye: &Eye, x: f64, y: f64, reach: f64) -> Option<((u32, u32), V3)> {
    let mut near: Vec<(f64, (u32, u32), V3)> = Vec::new();
    for e in &s.edges {
        let (a, b) = (s.p(e.0), s.p(e.1));
        let Some([p, q]) = eye.line(a, b) else { continue };
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let t = (((x - p[0]) * dx + (y - p[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        let (u, v) = (p[0] + dx * t, p[1] + dy * t);
        let d = (u - x).hypot(v - y);
        if d < reach {
            let along = unit(sub(b, a));
            let at = eye.along(u, v, a, along).unwrap_or_else(|| mid(a, b));
            let k = dot(sub(at, a), along).clamp(0.0, dist(a, b));
            near.push((d, *e, add(a, mul(along, k))));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().find(|n| s.clear(eye, n.2)).map(|n| (n.1, n.2))
}

/// The place meant by the pointer. `from` is where the act began, `ways` the directions offered
/// from there, and `lock` the one it is held to; `but` are faces to see through.
pub(crate) fn snap(
    s: &Solid,
    eye: &Eye,
    [x, y]: [f64; 2],
    from: Option<V3>,
    ways: &[V3],
    lock: Option<usize>,
    but: &BTreeSet<u32>,
) -> Option<Snap> {
    let face = s.hit(eye, x, y, but);
    let near = |p: V3| eye.see(p).map(|q| (q[0] - x).hypot(q[1] - y));
    let nearest = |all: &mut dyn Iterator<Item = V3>, reach: f64| {
        let mut n: Vec<(f64, V3)> = all.filter_map(|p| near(p).filter(|d| *d < reach).map(|d| (d, p))).collect();
        n.sort_by(|a, b| a.0.total_cmp(&b.0));
        n.into_iter().find(|q| s.clear(eye, q.1)).map(|q| q.1)
    };
    let id = face.map(|f| f.0);
    let ends = || s.used().into_iter().map(|k| s.p(k)).chain([[0.0; 3]]).filter(|p| from.is_none_or(|f| dist(f, *p) > NEAR));
    let middles = || s.edges.iter().map(|e| mid(s.p(e.0), s.p(e.1)));
    let firm = nearest(&mut ends(), 9.0)
        .map(|p| Snap { p, kind: Kind::End, face: id, part: None })
        .or_else(|| nearest(&mut middles(), 7.0).map(|p| Snap { p, kind: Kind::Mid, face: id, part: None }))
        .or_else(|| edge_at(s, eye, x, y, 6.0).map(|(e, p)| Snap { p, kind: Kind::Edge(e.0, e.1), face: id, part: None }));
    if let (Some(k), Some(f)) = (lock, from) {
        let d = *ways.get(k)?;
        // Held to a direction: level with what is pointed at, or where the pointer is.
        let p = match firm {
            Some(q) => add(f, mul(d, dot(sub(q.p, f), d))),
            None => eye.along(x, y, f, d)?,
        };
        return Some(Snap { p, kind: Kind::Along(k), face: id, part: None });
    }
    if firm.is_some() {
        return firm;
    }
    if let Some(f) = from {
        let best = ways
            .iter()
            .enumerate()
            .filter_map(|(k, d)| {
                let p = eye.along(x, y, f, *d)?;
                let far = near(p)?;
                let run = eye.grain(f) * dist(p, f);
                (far < 7.0 && run > 12.0).then_some((far, k, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, k, p)) = best {
            return Some(Snap { p, kind: Kind::Along(k), face: id, part: None });
        }
    }
    if let Some((k, p)) = face {
        return Some(Snap { p, kind: Kind::Face, face: Some(k), part: None });
    }
    let level = Plane::new([0.0; 3], UP);
    let p = eye.meet(x, y, &level).or_else(|| eye.meet(x, y, &Plane::new([0.0; 3], eye.fore)))?;
    Some(Snap { p, kind: Kind::Ground, face: None, part: None })
}

/// A round step for sizes set by hand, about six pixels.
pub(crate) fn step(eye: &Eye, p: V3) -> f64 {
    let m = 6.0 / eye.grain(p);
    [50.0, 10.0, 5.0, 1.0, 0.5, 0.1, 0.05, 0.01].into_iter().find(|s| *s <= m).unwrap_or(0.001)
}

pub(crate) fn round(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

/// An act under way, or the last one done, which typing a size changes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    Line {
        from: V3,
        to: V3,
    },
    Rectangle {
        plane: PlaneOf,
        a: f64,
        b: f64,
    },
    Round {
        plane: PlaneOf,
        r: f64,
        sides: usize,
    },
    Push {
        face: u32,
        hit: V3,
        n: V3,
        by: f64,
        stops: Vec<f64>,
    },
    Offset {
        face: u32,
        by: f64,
    },
    Move {
        of: Picked,
        from: V3,
        to: V3,
        copy: bool,
        times: usize,
    },
    Rotate {
        of: Picked,
        plane: PlaneOf,
        start: Option<V3>,
        angle: f64,
        copy: bool,
        times: usize,
    },
    Scale {
        of: Picked,
        base: V3,
        grip: V3,
        ways: [bool; 3],
        k: f64,
    },
    Tape {
        from: V3,
        to: V3,
    },
    /// Something put up whole: a wall, a roof, stairs, a door.
    Build {
        what: What,
        typed: bool,
    },
}

/// A plane an act keeps to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlaneOf(pub Plane);
impl PartialEq for PlaneOf {
    fn eq(&self, o: &Self) -> bool {
        self.0.at == o.0.at && self.0.n == o.0.n && self.0.u == o.0.u
    }
}

/// The plane to draw on at a place: the face's there, or the ground's.
pub(crate) fn canvas(s: &Solid, eye: &Eye, q: &Snap) -> Plane {
    if let Some(p) = q.face.and_then(|k| s.plane(k)).filter(|p| p.has(q.p)) {
        let n = if dot(p.n, eye.fore) > 0.0 { mul(p.n, -1.0) } else { p.n };
        let to = Plane::new(q.p, n);
        // Along its longest side; on an upright face, level.
        return match q.face.and_then(|k| s.longest(k)) {
            Some(d) if n[2].abs() > 0.02 => to.along(d),
            _ => to,
        };
    }
    // The ground seen edge on has no room to draw on: the picture's own plane has.
    if eye.fore[2].abs() < 0.03 { Plane::new(q.p, mul(eye.fore, -1.0)) } else { Plane::new(q.p, UP) }
}

/// A number and what it is of: `8s` for sides, `5x` for times.
fn read(text: &str) -> (Vec<f64>, Option<char>) {
    let t = text.trim().to_lowercase().replace(" m", "m").replace(" c", "c");
    let what = t.chars().last().filter(|c| matches!(c, 's' | 'x' | '*' | 'h' | 't'));
    let t = t.trim_end_matches(['s', 'x', '*', 'h', 't']).replace([';', 'x', '*', ' '], ",");
    let one = |s: &str| {
        let (n, k) =
            [("mm", 0.001), ("cm", 0.01), ("m", 1.0)].iter().find_map(|(u, k)| s.strip_suffix(u).map(|n| (n, *k))).unwrap_or((s, 1.0));
        n.trim().parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 1e6).map(|v| v * k)
    };
    (t.split(',').filter(|s| !s.is_empty()).filter_map(one).collect(), what)
}

impl Act {
    /// Does it.
    pub(crate) fn apply(&self, s: &mut Solid) {
        match self {
            Act::Line { from, to } => s.draw(&[[*from, *to]]),
            Act::Rectangle { plane, a, b } => {
                if a.abs() > NEAR && b.abs() > NEAR {
                    s.draw_ring(&[[0.0, 0.0], [*a, 0.0], [*a, *b], [0.0, *b]].map(|q| plane.0.up(q)));
                }
            }
            Act::Round { plane, r, sides } => {
                if *r > NEAR * 4.0 {
                    let at = |k: usize| k as f64 / *sides as f64 * std::f64::consts::TAU;
                    let ring: Vec<V3> = (0..*sides).map(|k| plane.0.up([r * at(k).cos(), r * at(k).sin()])).collect();
                    s.draw_ring(&ring);
                }
            }
            Act::Push { face, n, by, .. } => {
                let way = s.plane(*face).map_or(1.0, |p| dot(p.n, *n).signum());
                s.push(*face, by * way);
            }
            Act::Offset { face, by } => {
                if by.abs() > NEAR
                    && let Some(r) = s.inset(*face, *by)
                {
                    s.draw_ring(&r);
                }
            }
            Act::Move { of, copy, times, .. } => repeat(s, of, *copy, *times, &|p, k| self.moved(p, k)),
            Act::Rotate { of, copy, times, .. } => repeat(s, of, *copy, *times, &|p, k| self.moved(p, k)),
            Act::Scale { of, .. } => s.shift(&of.points(s), &|p| self.moved(p, 1.0)),
            Act::Tape { .. } | Act::Build { .. } => {}
        }
    }

    /// Where a move, a turn or a scaling takes a place, so many times over.
    pub(crate) fn moved(&self, p: V3, k: f64) -> V3 {
        match self {
            Act::Move { from, to, .. } => add(p, mul(sub(*to, *from), k)),
            Act::Rotate { plane, angle, .. } => add(plane.0.at, turned(sub(p, plane.0.at), plane.0.n, angle * k)),
            Act::Scale { base, ways, k, .. } => [0, 1, 2].map(|i| if ways[i] { base[i] + (p[i] - base[i]) * k } else { p[i] }),
            _ => p,
        }
    }

    /// Whether it comes to anything.
    pub(crate) fn ready(&self) -> bool {
        match self {
            Act::Line { from, to } | Act::Move { from, to, .. } | Act::Tape { from, to } => dist(*from, *to) > NEAR,
            Act::Rectangle { a, b, .. } => a.abs() > NEAR && b.abs() > NEAR,
            Act::Round { r, .. } => *r > NEAR * 4.0,
            Act::Push { by, .. } | Act::Offset { by, .. } => by.abs() > NEAR,
            Act::Rotate { start, angle, .. } => start.is_some() && angle.abs() > 1e-5,
            Act::Scale { k, .. } => (k - 1.0).abs() > 1e-6,
            Act::Build { what, .. } => what.ready(),
        }
    }

    /// Where it began, for the directions offered from there.
    pub(crate) fn from(&self) -> Option<V3> {
        match self {
            Act::Line { from, .. } | Act::Move { from, .. } | Act::Tape { from, .. } => Some(*from),
            Act::Build { what, .. } => what.from(),
            _ => None,
        }
    }

    /// Follows the pointer. What it is even with, if anything, comes back.
    pub(crate) fn follow(&mut self, s: &Solid, eye: &Eye, [x, y]: [f64; 2], q: &Snap) -> Option<&'static str> {
        let on = |p: &Plane| if q.firm() { Some(sub(q.p, mul(p.n, p.off(q.p)))) } else { eye.meet(x, y, p) };
        let even = |v: f64, at: V3| if q.firm() { v } else { round(v, step(eye, at)) };
        match self {
            Act::Line { from, to } | Act::Tape { from, to } => *to = straight(*from, q, eye),
            Act::Move { from, to, .. } => {
                *to = if q.firm() || matches!(q.kind, Kind::Along(_)) {
                    straight(*from, q, eye)
                } else {
                    let level = Plane::new(*from, UP);
                    let faced = Plane::new(*from, eye.fore);
                    eye.meet(x, y, if eye.fore[2].abs() > 0.2 { &level } else { &faced })?
                };
            }
            Act::Rectangle { plane, a, b } => {
                let p = &plane.0;
                let [u, v] = p.flat(on(p)?);
                (*a, *b) = (even(u, p.at), even(v, p.at));
                if !q.firm() && a.abs() > NEAR && (u.abs() - v.abs()).abs() * eye.grain(p.at) < 7.0 {
                    *b = a.abs() * v.signum();
                    return Some("Square");
                }
            }
            Act::Round { plane, r, .. } => *r = even(dist(on(&plane.0)?, plane.0.at), plane.0.at),
            Act::Push { hit, n, by, stops, .. } => {
                // (Not to its own sides.)
                if q.firm() && dot(sub(q.p, *hit), *n).abs() > NEAR {
                    *by = dot(sub(q.p, *hit), *n);
                } else {
                    let to = eye.along(x, y, *hit, *n)?;
                    let v = dot(sub(to, *hit), *n);
                    let grain = eye.grain(*hit) * len(sub(*n, mul(eye.fore, dot(*n, eye.fore)))).max(0.2);
                    if let Some(stop) = stops.iter().find(|s| (*s - v).abs() * grain < 8.0) {
                        *by = *stop;
                        return Some("Even with a Face");
                    }
                    *by = round(v, step(eye, *hit));
                }
            }
            Act::Offset { face, by } => {
                let p = s.plane(*face)?;
                let at = on(&p)?;
                let r = s.ring(s.faces.get(face)?.rings.first()?);
                let near = (0..r.len())
                    .map(|i| {
                        let (a, b) = (r[i], r[(i + 1) % r.len()]);
                        let d = sub(b, a);
                        let t = (dot(sub(at, a), d) / dot(d, d)).clamp(0.0, 1.0);
                        dist(at, add(a, mul(d, t)))
                    })
                    .fold(f64::INFINITY, f64::min);
                *by = even(near, at) * if s.covers(*face, &p, at) { 1.0 } else { -1.0 };
            }
            Act::Rotate { plane, start, angle, .. } => {
                let p = &plane.0;
                let d = sub(on(p)?, p.at);
                if let Some(s) = start {
                    let a = dot(cross(*s, d), p.n).atan2(dot(*s, d)).to_degrees();
                    let fifteen = (a / 15.0).round() * 15.0;
                    let a = if q.firm() {
                        a
                    } else if (a - fifteen).abs() < 2.5 {
                        fifteen
                    } else {
                        a.round()
                    };
                    *angle = a.to_radians();
                }
            }
            Act::Scale { base, grip, k, .. } => {
                let d = sub(*grip, *base);
                let to = eye.along(x, y, *base, unit(d))?;
                let v = dot(sub(to, *base), d) / dot(d, d).max(1e-12);
                *k = round(v, 0.05);
                if k.abs() < 0.01 {
                    *k = 0.05;
                }
            }
            Act::Build { what, typed } => return what.follow(s, eye, [x, y], q, *typed),
        }
        None
    }

    /// Takes a size typed for it; whether it could.
    pub(crate) fn size(&mut self, text: &str) -> bool {
        let (n, what) = read(text);
        let Some(v) = n.first().copied() else { return false };
        // A size keeps the way it was going; a minus turns it about.
        let way = |was: f64| if was < 0.0 { -1.0 } else { 1.0 };
        match (self, what) {
            (Act::Round { sides, .. }, Some('s')) => *sides = (v.round() as i64).clamp(3, 120) as usize,
            (Act::Move { copy, times, .. } | Act::Rotate { copy, times, .. }, Some('x' | '*')) => {
                (*copy, *times) = (true, (v.round() as i64).clamp(1, 200) as usize);
            }
            (Act::Build { what: w, typed }, _) => {
                *typed = w.size(&n, what);
                return *typed;
            }
            (_, Some(_)) => return false,
            (Act::Line { from, to } | Act::Move { from, to, .. } | Act::Tape { from, to }, _) => {
                let d = unit(sub(*to, *from));
                *to = match n.as_slice() {
                    [x, y, z] => add(*from, [*x, *y, *z]),
                    _ if len(d) > 0.5 => add(*from, mul(d, v)),
                    _ => return false,
                };
            }
            (Act::Rectangle { a, b, .. }, _) => {
                let w = n.get(1).copied().unwrap_or(v);
                (*a, *b) = (v * way(*a), w * way(*b));
            }
            (Act::Round { r, .. }, _) => *r = v.abs(),
            (Act::Push { by, .. } | Act::Offset { by, .. }, _) => *by = v * way(*by),
            (Act::Rotate { angle, start, .. }, _) => {
                start.get_or_insert([1.0, 0.0, 0.0]);
                *angle = v.to_radians() * way(*angle);
            }
            (Act::Scale { k, .. }, _) => *k = if v.abs() < 1e-3 { return false } else { v },
        }
        true
    }

    /// What follows from its sizes, in the model as it was before.
    pub(crate) fn measure(&mut self, s: &Solid) {
        if let Act::Build { what, .. } = self {
            what.measure(s);
        }
    }

    /// Its size in words, and what it is.
    pub(crate) fn says(&self) -> (&'static str, String) {
        match self {
            Act::Line { from, to } => ("Length", metres(dist(*from, *to))),
            Act::Tape { from, to } | Act::Move { from, to, .. } => ("Distance", metres(dist(*from, *to))),
            Act::Rectangle { a, b, .. } => ("Size", format!("{}, {}", metres(a.abs()), metres(b.abs()))),
            Act::Round { r, .. } => ("Radius", metres(*r)),
            Act::Push { by, .. } | Act::Offset { by, .. } => ("Distance", metres(*by)),
            Act::Rotate { angle, .. } => ("Angle", format!("{:.1}°", angle.to_degrees())),
            Act::Scale { k, .. } => ("Scale", format!("{k:.2}")),
            Act::Build { what, .. } => what.says(),
        }
    }
}

pub(crate) fn metres(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0');
    // Two decimals at least; a third when it says something.
    let s = if s.len() - s.find('.').unwrap_or(0) < 3 { format!("{v:.2}") } else { s.to_string() };
    format!("{s} m")
}

/// Where a line goes: to a firm place, or a round length along a direction.
pub(crate) fn straight(from: V3, q: &Snap, eye: &Eye) -> V3 {
    match q.kind {
        Kind::Along(_) => {
            let d = sub(q.p, from);
            add(from, mul(unit(d), round(len(d), step(eye, from))))
        }
        _ => q.p,
    }
}

/// Moves what is picked, or copies it so many times.
fn repeat(s: &mut Solid, of: &Picked, copy: bool, times: usize, to: &dyn Fn(V3, f64) -> V3) {
    if !copy {
        return s.shift(&of.points(s), &|p| to(p, 1.0));
    }
    for k in 1..=times {
        let (edges, faces) = s.copy(&of.edges, &of.faces);
        let new = Picked { edges, faces, ..Picked::default() }.points(s);
        s.shift(&new, &|p| to(p, k as f64));
    }
}

/// How far a face may be pushed to be even with others that face the same way or against it.
pub(crate) fn stops(s: &Solid, id: u32, n: V3, hit: V3) -> Vec<f64> {
    let mut out: Vec<f64> = s
        .faces
        .keys()
        .filter(|k| **k != id)
        .filter_map(|k| s.plane(*k))
        .filter(|p| len(cross(p.n, n)) < 1e-6)
        .map(|p| dot(sub(p.at, hit), n))
        .filter(|d| d.abs() > NEAR)
        .collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < NEAR);
    out
}

/// The grips of a box: its corners, each with the corner across, then its sides' middles, each
/// with the side across and the one way it goes.
pub(crate) fn grips([lo, hi]: [V3; 2]) -> Vec<(V3, V3, [bool; 3])> {
    let has = [0, 1, 2].map(|k| hi[k] - lo[k] > NEAR);
    let mut out: Vec<(V3, V3, [bool; 3])> = Vec::new();
    for c in 0..8 {
        let pick = |far: bool| [0, 1, 2].map(|k| if ((c >> k) & 1 == 1) != far { hi[k] } else { lo[k] });
        if (0..3).all(|k| has[k] || (c >> k) & 1 == 0) {
            out.push((pick(false), pick(true), has));
        }
    }
    let m = mid(lo, hi);
    for k in (0..3).filter(|k| has[*k]) {
        for (a, b) in [(hi, lo), (lo, hi)] {
            let (mut p, mut q) = (m, m);
            (p[k], q[k]) = (a[k], b[k]);
            out.push((p, q, [k == 0, k == 1, k == 2]));
        }
    }
    out
}

/// A small house, made with the tools' own acts.
#[cfg(test)]
pub(crate) fn house() -> Solid {
    let mut s = Solid::default();
    let ring = |x0: f64, y0: f64, x1: f64, y1: f64, z: f64| [[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
    let pull = |s: &mut Solid, p: V3, n: V3, by: f64| {
        let id = s.faces.keys().copied().find(|k| {
            let q = s.plane(*k);
            q.is_some_and(|q| q.has(p) && len(cross(q.n, n)) < 1e-6 && s.covers(*k, &q, p))
        });
        if let Some(id) = id {
            let way = s.plane(id).map_or(1.0, |q| dot(q.n, n).signum());
            s.push(id, by * way);
        }
    };
    // A plinth, walls on it, and a roof that hangs over them.
    s.draw_ring(&ring(-0.4, -2.4, 10.4, 7.4, 0.0));
    pull(&mut s, [5.03, 2.51, 0.0], UP, 0.45);
    s.draw_ring(&ring(0.0, 0.0, 10.0, 7.0, 0.45));
    pull(&mut s, [5.03, 3.51, 0.45], UP, 3.2);
    for x in [0.0, 3.2, 6.6, 9.8] {
        s.draw_ring(&ring(x, -2.0, x + 0.2, -1.8, 0.45));
        pull(&mut s, [x + 0.11, -1.89, 0.45], UP, 3.2);
    }
    let y = [0.0, -1.0, 0.0];
    let on = |x0: f64, x1: f64, z0: f64, z1: f64| [[x0, 0.0, z0], [x1, 0.0, z0], [x1, 0.0, z1], [x0, 0.0, z1]];
    s.draw_ring(&on(4.4, 5.6, 0.45, 2.75));
    pull(&mut s, [5.03, 0.0, 1.51], y, -0.12);
    for x in [1.2, 7.0] {
        s.draw_ring(&on(x, x + 1.8, 1.35, 2.65));
        pull(&mut s, [x + 0.93, 0.0, 2.01], y, -0.12);
    }
    // The steps up to it.
    for (k, h) in [0.15, 0.3].into_iter().enumerate() {
        let from = -3.0 + 0.3 * k as f64;
        s.draw_ring(&ring(4.2, from, 5.8, from + 0.3, 0.0));
        pull(&mut s, [5.03, from + 0.14, 0.0], UP, h);
    }
    // The roof: its gable's outline, pulled along the house.
    let (x, z) = (-0.7, 3.65);
    s.draw_ring(&[[x, -2.6, z], [x, 7.7, z], [x, 7.7, z + 0.15], [x, 2.55, z + 2.75], [x, -2.6, z + 0.15]]);
    pull(&mut s, [x, 2.61, z + 1.01], [1.0, 0.0, 0.0], 11.4);
    s.tidy()
}

#[cfg(test)]
mod tests {
    use super::super::eye::Camera;
    use super::*;

    fn boxed(w: f64, d: f64, h: f64) -> Solid {
        let mut s = Solid::default();
        Act::Rectangle { plane: PlaneOf(Plane::new([0.0; 3], UP)), a: w, b: d }.apply(&mut s);
        let id = *s.faces.keys().next().unwrap();
        Act::Push { face: id, hit: [0.0; 3], n: UP, by: h, stops: Vec::new() }.apply(&mut s);
        s
    }

    #[test]
    fn the_pointer_finds_what_is_meant() {
        let s = boxed(8.0, 6.0, 3.0);
        let eye = Camera::default().over(900.0, 700.0);
        let none = BTreeSet::new();
        let to = |p: V3, from: Option<V3>, lock| {
            let q = eye.see(p).unwrap();
            snap(&s, &eye, [q[0] + 2.0, q[1] + 1.0], from, &AXES, lock, &none).unwrap()
        };
        assert_eq!(to([8.0, 0.0, 3.0], None, None).kind, Kind::End);
        let q = to([4.0, 0.0, 3.0], None, None);
        assert!(q.kind == Kind::Mid && dist(q.p, [4.0, 0.0, 3.0]) < 1e-9);
        assert!(matches!(to([2.0, 0.0, 3.0], None, None).kind, Kind::Edge(..)));
        assert_eq!(to([4.1, 3.4, 3.0], None, None).kind, Kind::Face);
        assert_eq!(to([12.0, 1.0, 0.0], None, None).kind, Kind::Ground);
        // Along an axis from where the line began, and held to one.
        let q = to([11.0, 0.0, 0.0], Some([8.0, 0.0, 0.0]), None);
        assert!(q.kind == Kind::Along(0) && q.p[1].abs() < 1e-9);
        let q = to([8.0, 0.0, 3.0], Some([12.0, 2.0, 0.0]), Some(2));
        assert!(dist(q.p, [12.0, 2.0, 3.0]) < 1e-9, "level with the corner pointed at: {q:?}");
    }

    #[test]
    fn sizes_are_typed() {
        let mut a = Act::Rectangle { plane: PlaneOf(Plane::new([0.0; 3], UP)), a: -1.0, b: 2.0 };
        assert!(a.size("4,3.5"));
        assert_eq!(a, Act::Rectangle { plane: PlaneOf(Plane::new([0.0; 3], UP)), a: -4.0, b: 3.5 });
        assert!(a.size("250cm, 1200 mm") && matches!(a, Act::Rectangle { a, b, .. } if a == -2.5 && (b - 1.2).abs() < 1e-12));
        let mut c = Act::Round { plane: PlaneOf(Plane::new([0.0; 3], UP)), r: 1.0, sides: 24 };
        assert!(c.size("8s") && c.size("2.5") && matches!(c, Act::Round { r, sides: 8, .. } if r == 2.5));
        assert!(!c.size("x") && !c.size(""));
        assert_eq!((metres(3.2), metres(0.125)), ("3.20 m".into(), "0.125 m".into()));
        // A column copied four times over.
        let mut s = boxed(0.3, 0.3, 3.0);
        let of = Picked::whole(&s, 0);
        let mut m = Act::Move { of, from: [0.0; 3], to: [2.0, 0.0, 0.0], copy: true, times: 1 };
        assert!(m.size("3") && m.size("4x"));
        m.apply(&mut s);
        assert_eq!(s.faces.len(), 6 * 5);
        assert!((s.bounds(&s.used()).unwrap()[1][0] - 12.3).abs() < 1e-9);
    }

    #[test]
    fn a_house_is_built_whole() {
        let s = house();
        assert_eq!(s.joined(0).len(), s.used().len(), "in one piece");
        for f in s.faces.keys() {
            let p = s.plane(*f).unwrap();
            assert!(s.faces[f].rings.iter().flatten().all(|k| p.has(s.p(*k))), "a face that isn't flat");
        }
        let v = s.volume(&s.faces.keys().copied().collect());
        assert!(v.is_some_and(|v| v > 300.0 && v < 500.0), "closed: {v:?}");
        let turned = Act::Rotate {
            of: Picked::whole(&s, 0),
            plane: PlaneOf(Plane::new([0.0; 3], UP)),
            start: Some([1.0, 0.0, 0.0]),
            angle: 0.3,
            copy: false,
            times: 1,
        };
        let mut t = s.clone();
        turned.apply(&mut t);
        assert_eq!((t.faces.len(), t.edges.len()), (s.faces.len(), s.edges.len()));
    }
}
