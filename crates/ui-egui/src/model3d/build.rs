//! Things put up whole: walls along a line, roofs over a face, stairs, ponds dug to a slope, and a
//! kit of doors, windows, columns, trees and the like.

use rustgis_engine::map::roof::{self, RoofShape};

use super::eye::Eye;
use super::model::{Model, Place};
use super::solid::{NEAR, Plane, Solid, V3, add, cross, dist, dot, len, mid, mul, sub, unit};
use super::stuff;
use super::tools::{Snap, UP, metres, round, step, straight};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Top {
    #[default]
    Gable,
    Hip,
    Pyramid,
    Shed,
    Parapet,
    Khmer,
}

impl Top {
    pub(crate) const ALL: [(Top, &'static str); 6] = [
        (Top::Gable, "Gable Roof"),
        (Top::Hip, "Hip Roof"),
        (Top::Pyramid, "Pyramid Roof"),
        (Top::Shed, "Shed Roof"),
        (Top::Parapet, "Flat with Parapet"),
        (Top::Khmer, "Khmer Tiered Roof"),
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kit {
    #[default]
    Door,
    DoubleDoor,
    Window,
    WideWindow,
    Column,
    SquareColumn,
    Fence,
    WaterJar,
    Tree,
    SugarPalm,
    Coconut,
    Bush,
    Person,
    Car,
    StreetLight,
}

impl Kit {
    /// Each with its name, and how wide, high and deep it is as it comes.
    pub(crate) const ALL: [(Kit, &'static str, [f64; 3]); 15] = [
        (Kit::Door, "Door", [0.9, 2.1, 0.12]),
        (Kit::DoubleDoor, "Double Door", [1.6, 2.2, 0.12]),
        (Kit::Window, "Window", [1.2, 1.2, 0.12]),
        (Kit::WideWindow, "Wide Window", [2.4, 1.3, 0.12]),
        (Kit::Column, "Round Column", [0.4, 3.0, 0.4]),
        (Kit::SquareColumn, "Square Column", [0.3, 3.0, 0.3]),
        (Kit::Fence, "Fence", [2.4, 1.2, 0.1]),
        (Kit::WaterJar, "Water Jar", [1.0, 1.1, 1.0]),
        (Kit::Tree, "Tree", [4.0, 6.0, 4.0]),
        (Kit::SugarPalm, "Sugar Palm", [4.0, 12.0, 4.0]),
        (Kit::Coconut, "Coconut Palm", [5.0, 10.0, 5.0]),
        (Kit::Bush, "Bush", [1.2, 1.0, 1.2]),
        (Kit::Person, "Person", [0.5, 1.7, 0.4]),
        (Kit::Car, "Car", [1.8, 1.5, 4.3]),
        (Kit::StreetLight, "Street Light", [1.0, 6.0, 0.2]),
    ];
    pub(crate) fn name(self) -> &'static str {
        Kit::ALL.iter().find(|k| k.0 == self).map_or("", |k| k.1)
    }
    pub(crate) fn size(self) -> [f64; 3] {
        Kit::ALL.iter().find(|k| k.0 == self).map_or([1.0; 3], |k| k.2)
    }
    /// It belongs in a wall.
    pub(crate) fn in_wall(self) -> bool {
        matches!(self, Kit::Door | Kit::DoubleDoor | Kit::Window | Kit::WideWindow)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum What {
    Wall {
        path: Vec<V3>,
        to: V3,
        closed: bool,
        high: f64,
        thick: f64,
    },
    /// Over a level ring.
    Roof {
        ring: Vec<V3>,
        top: Top,
        rise: f64,
        over: f64,
    },
    Stairs {
        from: V3,
        to: V3,
        high: f64,
        wide: f64,
    },
    /// Stood at a place; against a wall, `out` is the way out of it.
    Kit {
        kit: Kit,
        at: V3,
        out: V3,
        size: [f64; 3],
    },
    Dig {
        face: u32,
        hit: V3,
        depth: f64,
        slope: f64,
        cut: f64,
    },
    /// A long building of rooms side by side, its front from one place to another.
    Building {
        from: V3,
        to: V3,
        /// The way in from its front, and how deep it is.
        inward: V3,
        deep: f64,
        floors: usize,
        top: Top,
    },
}

impl What {
    pub(crate) fn roof(ring: Vec<V3>, top: Top) -> What {
        let flat: Vec<(f64, f64)> = ring.iter().map(|p| (p[0], p[1])).collect();
        let half = roof::min_rectangle(&flat).map_or(2.0, |r| r.2.min(r.3));
        let slope = match top {
            Top::Khmer => 1.35,
            Top::Shed => 0.4,
            _ => 0.55,
        };
        let rise = if top == Top::Parapet { 0.9 } else { round(half * slope, 0.05).max(0.3) };
        What::Roof { ring, top, rise, over: if top == Top::Parapet { 0.0 } else { 0.6 } }
    }

    pub(crate) fn from(&self) -> Option<V3> {
        match self {
            What::Wall { path, .. } => path.last().copied(),
            What::Stairs { from, .. } | What::Building { from, .. } => Some(*from),
            _ => None,
        }
    }

    pub(crate) fn ready(&self) -> bool {
        match self {
            What::Wall { path, to, .. } => path.len() > 1 || path.first().is_some_and(|p| dist(*p, *to) > 0.05),
            What::Roof { rise, .. } => *rise > 0.02,
            What::Stairs { from, to, high, .. } => dist(level(*from, *to), *from) > 0.2 && *high > 0.05,
            What::Building { from, to, .. } => dist(level(*from, *to), *from) > 2.0,
            What::Kit { .. } => true,
            What::Dig { depth, .. } => *depth > 0.02,
        }
    }

    /// Another click: whether that ends it.
    pub(crate) fn click(&mut self) -> bool {
        let What::Wall { path, to, closed, .. } = self else { return true };
        if path.len() > 2 && dist(path[0], *to) < NEAR {
            *closed = true;
            return true;
        }
        if path.last().is_some_and(|p| dist(*p, *to) > 0.05) {
            path.push(*to);
            return false;
        }
        // Twice in one place is its end.
        path.len() > 1
    }

    /// Ends a wall at its last corner, wherever the pointer is.
    pub(crate) fn end(&mut self) {
        if let What::Wall { path, to, .. } = self
            && let Some(p) = path.last()
        {
            *to = *p;
        }
    }

    pub(crate) fn follow(&mut self, s: &Solid, eye: &Eye, [x, y]: [f64; 2], q: &Snap, typed: bool) -> Option<&'static str> {
        match self {
            What::Wall { path, to, .. } => {
                let from = *path.last()?;
                *to = level(from, straight(from, q, eye));
                if path.len() > 2 && eye.grain(path[0]) * dist(path[0], *to) < 9.0 {
                    *to = path[0];
                    return Some("Closed");
                }
            }
            What::Stairs { from, to, high, .. } => {
                if !typed && q.firm() && q.p[2] - from[2] > 0.3 {
                    *high = q.p[2] - from[2];
                }
                *to = level(*from, straight(*from, q, eye));
            }
            What::Building { from, to, inward, .. } => {
                *to = level(*from, straight(*from, q, eye));
                // Its front is toward the eye.
                let n = cross(UP, unit(sub(*to, *from)));
                *inward = if dot(n, eye.fore) < 0.0 { mul(n, -1.0) } else { n };
            }
            What::Roof { ring, rise, .. } if !typed => {
                let m = middle(ring);
                let v = eye.along(x, y, m, UP)?[2] - m[2];
                *rise = round(v, step(eye, m)).clamp(0.1, 200.0);
            }
            What::Dig { face, hit, depth, slope, cut } if !typed => {
                let v = hit[2] - eye.along(x, y, *hit, UP)?[2];
                let v = round(v, step(eye, *hit)).max(0.0);
                if let Some(c) = pit(s, *face, v, *slope) {
                    (*depth, *cut) = (v, c.1);
                }
            }
            _ => {}
        }
        None
    }

    /// Takes sizes typed for it.
    pub(crate) fn size(&mut self, n: &[f64], what: Option<char>) -> bool {
        let v = n[0].abs();
        let more = n.get(1).map(|v| v.abs());
        match (self, what) {
            (What::Wall { high, .. } | What::Stairs { high, .. }, Some('h')) if v > 0.05 => *high = v,
            (What::Wall { thick, .. }, Some('t')) if v > 0.01 => *thick = v,
            (What::Wall { path, to, .. }, None) => {
                let Some(from) = path.last().copied() else { return false };
                let d = unit(sub(*to, from));
                if len(d) < 0.5 {
                    return false;
                }
                *to = add(from, mul(d, v));
            }
            (What::Stairs { high, wide, .. }, None) => {
                (*high, *wide) = (v.max(0.1), more.unwrap_or(*wide).max(0.2));
            }
            (What::Building { floors, .. }, Some('s')) if (1.0..=12.0).contains(&v) => *floors = v as usize,
            (What::Building { from, to, deep, .. }, None) => {
                let d = unit(sub(*to, *from));
                if len(d) < 0.5 {
                    return false;
                }
                *to = add(*from, mul(d, v.clamp(2.5, 400.0)));
                *deep = more.unwrap_or(*deep).clamp(3.0, 40.0);
            }
            (What::Roof { rise, over, .. }, None) => {
                (*rise, *over) = (v.max(0.02), more.unwrap_or(*over).min(5.0));
            }
            (What::Kit { size, .. }, None) => {
                let k = v / size[1];
                match more {
                    Some(h) => (size[0], size[1]) = (v.max(0.05), h.max(0.05)),
                    // Its height alone keeps its shape.
                    None if v > 0.05 => *size = [size[0] * k, v, size[2] * k],
                    None => return false,
                }
            }
            (What::Dig { depth, slope, .. }, None) => {
                (*depth, *slope) = (v, more.unwrap_or(*slope).min(10.0));
            }
            _ => return false,
        }
        true
    }

    /// The earth to be moved, once a size is typed.
    pub(crate) fn measure(&mut self, s: &Solid) {
        if let What::Dig { face, depth, slope, cut, .. } = self
            && let Some((_, v)) = pit(s, *face, *depth, *slope)
        {
            *cut = v;
        }
    }

    pub(crate) fn says(&self) -> (&'static str, String) {
        match self {
            What::Wall { path, to, high, .. } => {
                ("Length", format!("{}, {}", metres(path.last().map_or(0.0, |p| dist(*p, *to))), metres(*high)))
            }
            What::Roof { rise, .. } => ("Height", metres(*rise)),
            What::Building { from, to, deep, floors, .. } => {
                ("Size", format!("{}, {}, {floors}s", metres(dist(*from, *to)), metres(*deep)))
            }
            What::Stairs { from, to, high, .. } => {
                let (n, run) = steps(*high, dist(*from, *to));
                ("Height", format!("{}, {n} x {:.0}/{:.0} cm", metres(*high), high / n as f64 * 100.0, run * 100.0))
            }
            What::Kit { size, .. } => ("Size", format!("{}, {}", metres(size[0]), metres(size[1]))),
            What::Dig { depth, cut, .. } => ("Depth", format!("{}, {cut:.1} m³", metres(*depth))),
        }
    }
}

/// A place, as high as another.
fn level(as_high: V3, p: V3) -> V3 {
    [p[0], p[1], as_high[2]]
}

fn middle(r: &[V3]) -> V3 {
    r.iter().fold([0.0; 3], |a, p| add(a, mul(*p, 1.0 / r.len().max(1) as f64)))
}

/// How many steps climb so high over such a run, and how deep each is.
fn steps(high: f64, run: f64) -> (usize, f64) {
    let n = (high / 0.17).round().clamp(1.0, 200.0) as usize;
    (n, run / n as f64)
}

// ---------------------------------------------------------------------------- simple solids

/// A flat ring carried along `d`: its two ends and its sides.
pub(crate) fn prism(ring: &[V3], d: V3, paint: u32) -> Solid {
    let n = ring.len() as u32;
    let mut s = Solid { points: ring.iter().copied().chain(ring.iter().map(|p| add(*p, d))).collect(), ..Solid::default() };
    let mut faces: Vec<Vec<u32>> = vec![(0..n).collect(), (n..2 * n).collect()];
    faces.extend((0..n).map(|i| vec![i, (i + 1) % n, (i + 1) % n + n, i + n]));
    for f in faces {
        put(&mut s, f, paint);
    }
    s
}

fn put(s: &mut Solid, ring: Vec<u32>, paint: u32) {
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        s.edges.insert((a.min(b), a.max(b)));
    }
    s.face(vec![ring], paint);
}

/// A box from one corner to the other.
pub(crate) fn block(a: V3, b: V3, paint: u32) -> Solid {
    let z = a[2];
    prism(&[[a[0], a[1], z], [b[0], a[1], z], [b[0], b[1], z], [a[0], b[1], z]], [0.0, 0.0, b[2] - a[2]], paint)
}

/// A profile (how far from the middle, how high) turned about the up axis.
fn turned(profile: &[(f64, f64)], paint: u32) -> Solid {
    const N: u32 = 24;
    let mut s = Solid::default();
    for (r, z) in profile {
        for k in 0..N {
            let a = f64::from(k) / f64::from(N) * std::f64::consts::TAU;
            s.points.push([r * a.cos(), r * a.sin(), *z]);
        }
    }
    for j in 0..profile.len() as u32 - 1 {
        for k in 0..N {
            let m = (k + 1) % N;
            put(&mut s, vec![j * N + k, j * N + m, (j + 1) * N + m, (j + 1) * N + k], paint);
        }
    }
    put(&mut s, (0..N).collect(), paint);
    put(&mut s, ((profile.len() as u32 - 1) * N..profile.len() as u32 * N).collect(), paint);
    s
}

fn all(parts: &[Solid]) -> Solid {
    let mut s = Solid::default();
    for p in parts {
        s.append(p);
    }
    s
}

/// A thing of the kit: across is x, into the wall y, up z, its foot's middle at zero.
pub(crate) fn make(kit: Kit, [w, h, d]: [f64; 3]) -> Solid {
    let paint = stuff::named;
    let (wood, dark, glass, white) = (paint("Light Wood"), paint("Dark Wood"), paint("Glass"), paint("White Paint"));
    let steel = stuff::of_color([190, 194, 200]);
    let x = w / 2.0;
    // A leaf of a door with two sunk fields, and its handle at `side`.
    let leaf = |a: f64, b: f64, handle: f64| {
        let (t, foot) = (d * 0.35, 0.01);
        let m = 0.1f64.min((b - a) * 0.2);
        vec![
            block([a, t, foot], [b, t + 0.04, h - 0.06], wood),
            block([a + m, t - 0.012, h * 0.1], [b - m, t, h * 0.42], dark),
            block([a + m, t - 0.012, h * 0.5], [b - m, t, h * 0.92], dark),
            block([handle - 0.02, t - 0.05, h * 0.45], [handle + 0.02, t, h * 0.47], steel),
        ]
    };
    let frame = |foot: bool, c: u32| {
        let f = 0.06f64.min(w * 0.2);
        let mut out = vec![
            block([-x, 0.0, 0.0], [-x + f, d, h], c),
            block([x - f, 0.0, 0.0], [x, d, h], c),
            block([-x + f, 0.0, h - f], [x - f, d, h], c),
        ];
        if foot {
            out.push(block([-x + f, 0.0, 0.0], [x - f, d, f], c));
        }
        (out, f)
    };
    let window = |panes: usize| {
        let (mut out, f) = frame(true, white);
        let wide = (w - 2.0 * f) / panes as f64;
        for k in 0..panes {
            let a = -x + f + wide * k as f64;
            if k > 0 {
                out.push(block([a - 0.02, d * 0.3, f], [a + 0.02, d * 0.6, h - f], white));
            }
            let mut g = Solid {
                points: vec![[a, d * 0.45, f], [a + wide, d * 0.45, f], [a + wide, d * 0.45, h - f], [a, d * 0.45, h - f]],
                ..Solid::default()
            };
            put(&mut g, vec![0, 1, 2, 3], glass);
            out.push(g);
        }
        // Its sill stands out a little.
        out.push(block([-x - 0.04, -0.06, -0.05], [x + 0.04, 0.0, 0.0], white));
        all(&out)
    };
    match kit {
        Kit::Door => {
            let (mut out, f) = frame(false, dark);
            out.extend(leaf(-x + f, x - f, x - f - 0.08));
            all(&out)
        }
        Kit::DoubleDoor => {
            let (mut out, f) = frame(false, dark);
            out.extend(leaf(-x + f, -0.003, -0.07));
            out.extend(leaf(0.003, x - f, 0.07));
            all(&out)
        }
        Kit::Window => window(2),
        Kit::WideWindow => window(4),
        Kit::Column => {
            let r = x;
            let foot = h.min(0.18);
            turned(
                &[(r * 1.35, 0.0), (r * 1.35, foot * 0.6), (r, foot), (r * 0.9, h - foot), (r * 1.3, h - foot * 0.5), (r * 1.3, h)],
                paint("White Plaster"),
            )
        }
        Kit::SquareColumn => all(&[
            block([-x, -d / 2.0, 0.0], [x, d / 2.0, h], paint("Concrete")),
            block([-x - 0.05, -d / 2.0 - 0.05, 0.0], [x + 0.05, d / 2.0 + 0.05, 0.15], paint("Concrete")),
        ]),
        Kit::Fence => {
            let y = d / 2.0;
            let mut out = vec![
                block([-x - 0.06, -y, 0.0], [-x + 0.06, y, h], paint("Concrete")),
                block([x - 0.06, -y, 0.0], [x + 0.06, y, h], paint("Concrete")),
                block([-x + 0.06, -0.02, h * 0.25], [x - 0.06, 0.02, h * 0.31], wood),
                block([-x + 0.06, -0.02, h * 0.78], [x - 0.06, 0.02, h * 0.84], wood),
            ];
            let n = ((w - 0.2) / 0.16).round().max(1.0) as usize;
            for k in 0..n {
                let a = -x + 0.1 + (w - 0.2) * (k as f64 + 0.5) / n as f64;
                out.push(block([a - 0.045, -0.04, h * 0.08], [a + 0.045, -0.02, h * 0.95], wood));
            }
            all(&out)
        }
        Kit::WaterJar => {
            let r = x;
            let p = [(0.55, 0.0), (0.82, 0.18), (1.0, 0.45), (0.94, 0.68), (0.66, 0.86), (0.52, 0.92), (0.6, 1.0)];
            turned(&p.map(|(a, z)| (a * r, z * h)), stuff::of_color([150, 104, 72]))
        }
        _ => super::nature::grown(kit, h),
    }
}

// ----------------------------------------------------------------------------------- roofs

/// A line carried to one side by `by`, its corners kept sharp.
fn beside(path: &[V3], closed: bool, by: f64) -> Vec<V3> {
    let n = path.len();
    let way = |i: usize| unit(sub(path[(i + 1) % n], path[i % n]));
    let left = |d: V3| [-d[1], d[0], 0.0];
    (0..n)
        .map(|i| {
            let before = (closed || i > 0).then(|| way((i + n - 1) % n));
            let after = (closed || i + 1 < n).then(|| way(i));
            let (a, b) = (before.or(after).unwrap_or(UP), after.or(before).unwrap_or(UP));
            let m = unit(add(left(a), left(b)));
            let k = dot(m, left(a)).max(0.3);
            add(path[i], mul(m, by / k))
        })
        .collect()
}

fn clockwise(r: &[V3]) -> bool {
    (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>() < 0.0
}

/// A roof over a ring, its foot at the ring's height.
pub(crate) fn roofed(ring: &[V3], top: Top, rise: f64, over: f64) -> Solid {
    let mut ring = ring.to_vec();
    if clockwise(&ring) {
        ring.reverse();
    }
    let z = ring.first().map_or(0.0, |p| p[2]);
    let outer = if over > 0.001 { beside(&ring, true, -over) } else { ring.clone() };
    if top == Top::Parapet {
        let inner = beside(&outer, true, 0.2);
        return walled(&outer, Some(&inner), rise, stuff::named("White Plaster"));
    }
    if top == Top::Khmer {
        return khmer(&ring, rise, over);
    }
    let shape = match top {
        Top::Hip => RoofShape::Hip,
        Top::Pyramid => RoofShape::Pyramid,
        Top::Shed => RoofShape::Shed,
        _ => RoofShape::Gable,
    };
    let flat: Vec<(f64, f64)> = outer.iter().map(|p| (p[0], p[1])).collect();
    let Some(planes) = roof::planes(&flat, shape, Some(rise), 0.5, false) else { return Solid::default() };
    let foot = 0.14;
    let mut s = Solid::default();
    s.draw_ring(&outer);
    let n = flat.len();
    for i in 0..n {
        let (a, b) = (flat[i], flat[(i + 1) % n]);
        let up = |t: f64, h: f64| [a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, z + foot + h];
        let mut side = vec![[a.0, a.1, z], [b.0, b.1, z]];
        let mut edge = planes.along(a, b);
        edge.reverse();
        side.extend(edge.into_iter().map(|(t, h)| up(t, h)));
        s.draw_ring(&side);
    }
    for f in planes.faces(&flat) {
        let r: Vec<V3> = f.points.iter().map(|p| [p[0], p[1], z + foot + p[2]]).collect();
        s.draw_ring(&r);
    }
    // Lines all round the eaves close a floor there as well, which isn't meant.
    let floor: Vec<u32> = s
        .faces
        .keys()
        .copied()
        .filter(|k| s.plane(*k).is_some_and(|p| p.n[2].abs() > 0.999 && (p.at[2] - z - foot).abs() < NEAR))
        .collect();
    for k in floor {
        s.faces.remove(&k);
    }
    paint_roof(&mut s, stuff::named("Red Clay Tiles"), stuff::named("White Plaster"));
    s
}

fn paint_roof(s: &mut Solid, tiles: u32, rest: u32) {
    let lean: Vec<(u32, bool)> =
        s.faces.keys().filter_map(|k| Some((*k, s.plane(*k)?.n[2].abs()))).map(|(k, z)| (k, (0.05..0.999).contains(&z))).collect();
    for (k, leans) in lean {
        if let Some(f) = s.faces.get_mut(&k) {
            f.paint = if leans { tiles } else { rest };
        }
    }
}

/// Walls within an outline (and outside another), so high.
fn walled(outer: &[V3], inner: Option<&[V3]>, high: f64, paint: u32) -> Solid {
    let up = [0.0, 0.0, high];
    let mut s = Solid { points: outer.iter().copied().chain(inner.into_iter().flatten().copied()).collect(), ..Solid::default() };
    let (n, m) = (outer.len() as u32, inner.map_or(0, <[V3]>::len) as u32);
    let all = n + m;
    for k in 0..all {
        let p = add(s.points[k as usize], up);
        s.points.push(p);
    }
    let loops = [(0, n), (n, m)];
    for (from, n) in loops.into_iter().filter(|l| l.1 > 0) {
        for i in 0..n {
            let (a, b) = (from + i, from + (i + 1) % n);
            put(&mut s, vec![a, b, b + all, a + all], paint);
        }
    }
    for h in [0, all] {
        let rings: Vec<Vec<u32>> = loops.into_iter().filter(|l| l.1 > 0).map(|(from, n)| (from + h..from + n + h).collect()).collect();
        s.face(rings, paint);
    }
    s
}

/// The tiered roof of a Khmer pagoda: a low skirt on four sides, steep gables above it in two
/// steps, and a horn at each end of the ridges.
fn khmer(ring: &[V3], rise: f64, over: f64) -> Solid {
    let flat: Vec<(f64, f64)> = ring.iter().map(|p| (p[0], p[1])).collect();
    let Some((c, e, hl, hw)) = roof::min_rectangle(&flat) else { return Solid::default() };
    let z = ring[0][2];
    // The long way is the ridge's.
    let (e, hl, hw) = if hl >= hw { (e, hl, hw) } else { ((-e.1, e.0), hw, hl) };
    let (tiles, trim, gold) = (stuff::named("Red Clay Tiles"), stuff::named("Green Tiles"), stuff::of_color([214, 164, 62]));
    // Heights as they come of the slopes, then stretched to the rise asked for.
    let (sw, sl) = (hw * 0.56, hl * 0.74);
    let skirt = (hw + over - sw) * 0.5;
    let steep = hw * 0.66 * 1.5;
    let k = rise / (skirt + steep + 0.45);
    let at = |u: f64, v: f64, h: f64| [c.0 + e.0 * u - e.1 * v, c.1 + e.1 * u + e.0 * v, z + h * k];
    let mut out = Vec::new();
    let four = |l: f64, w: f64, h: f64| [at(-l, -w, h), at(l, -w, h), at(l, w, h), at(-l, w, h)];
    let mut low = Solid {
        points: [four(hl + over, hw + over, 0.0), four(hl + over, hw + over, 0.14), four(sl, sw, skirt)].concat(),
        ..Solid::default()
    };
    put(&mut low, vec![0, 1, 2, 3], trim);
    put(&mut low, vec![8, 9, 10, 11], tiles);
    for i in 0..4 {
        let j = (i + 1) % 4;
        put(&mut low, vec![i, j, j + 4, i + 4], trim);
        put(&mut low, vec![i + 4, j + 4, j + 8, i + 8], tiles);
    }
    out.push(low);
    let wide = hw * 0.66;
    for (l, h) in [(sl + 0.25, skirt - 0.12), (sl * 0.62, skirt + 0.33)] {
        let gable = [at(-l, -wide, h), at(-l, wide, h), at(-l, wide, h + 0.1), at(-l, 0.0, h + 0.1 + steep), at(-l, -wide, h + 0.1)];
        let mut g = prism(&gable, sub(at(l, 0.0, 0.0), at(-l, 0.0, 0.0)), gold);
        for f in g.faces.values_mut().skip(2) {
            f.paint = tiles;
        }
        out.push(g);
        // The horns, curling out and up from the ridge's ends.
        let s = (steep * 0.28).clamp(0.3, 1.6);
        for way in [-1.0, 1.0] {
            let p = |u: f64, up: f64| at(way * (l + u * s), -0.04, h + 0.1 + steep + up * s / k);
            let horn = [
                p(-0.35, -0.12),
                p(0.0, -0.06),
                p(0.22, 0.1),
                p(0.3, 0.4),
                p(0.22, 0.75),
                p(0.34, 1.15),
                p(0.08, 0.72),
                p(0.12, 0.38),
                p(0.02, 0.18),
                p(-0.35, 0.02),
            ];
            out.push(prism(&horn, sub(at(0.0, 0.08, 0.0), at(0.0, 0.0, 0.0)), gold));
        }
    }
    all(&out)
}

// ------------------------------------------------------------------------------------ doing it

/// A pit's bottom and how much is dug out of it; none when its sides would meet.
fn pit(s: &Solid, face: u32, depth: f64, slope: f64) -> Option<(Vec<V3>, f64)> {
    let area =
        |r: &[V3]| (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>().abs() / 2.0;
    let top = s.inset(face, 0.0)?;
    let run = depth * slope;
    let (half, foot) = if run < NEAR { (top.clone(), top.clone()) } else { (s.inset(face, run / 2.0)?, s.inset(face, run)?) };
    let cut = depth / 6.0 * (area(&top) + 4.0 * area(&half) + area(&foot));
    Some((foot, cut))
}

pub(crate) fn build(m: &mut Model, within: Option<usize>, what: &What) {
    match what {
        What::Wall { path, to, closed, high, thick } => {
            let mut path = path.clone();
            if !closed && path.last().is_some_and(|p| dist(*p, *to) > 0.05) {
                path.push(*to);
            }
            if path.len() < 2 {
                return;
            }
            let (l, r) = (beside(&path, *closed, thick / 2.0), beside(&path, *closed, -thick / 2.0));
            m.change(within, |s| {
                let was = s.clone();
                if *closed {
                    s.draw_ring(&l);
                    s.draw_ring(&r);
                } else {
                    let ring: Vec<V3> = l.iter().chain(r.iter().rev()).copied().collect();
                    s.draw_ring(&ring);
                }
                // What is new of the wall's foot goes up; what stood there does already.
                let foot: Vec<V3> = s
                    .faces
                    .keys()
                    .filter_map(|k| Some((s.plane(*k)?, s.middle(*k)?)))
                    .filter(|(p, q)| p.n[2].abs() > 0.999 && (q[2] - path[0][2]).abs() < NEAR)
                    .map(|q| q.1)
                    .filter(|q| on_path(&path, *closed, *q) < thick / 2.0 && !was.holds(add(*q, [0.0, 0.0, 0.01])))
                    .collect();
                // The room inside is closed by the walls' lines alone: no floor comes of it.
                let room: Vec<u32> = s
                    .faces
                    .keys()
                    .copied()
                    .filter(|k| {
                        let (Some(p), Some(q)) = (s.plane(*k), s.middle(*k)) else { return false };
                        let new = p.n[2].abs() > 0.999 && (q[2] - path[0][2]).abs() < NEAR && was.face_at(q, UP).is_none();
                        new && on_path(&path, *closed, q) >= thick / 2.0
                    })
                    .collect();
                for k in room {
                    s.faces.remove(&k);
                }
                for q in foot {
                    if let Some(k) = s.face_at(q, UP) {
                        let way = s.plane(k).map_or(1.0, |p| p.n[2].signum());
                        // (Tiles of the floor it stands on don't climb it.)
                        if let Some(f) = s.faces.get_mut(&k) {
                            f.paint = 0;
                        }
                        s.push(k, high * way);
                    }
                }
            });
        }
        What::Roof { ring, top, rise, over } => {
            let s = roofed(ring, *top, *rise, *over);
            let name = Top::ALL.iter().find(|t| t.0 == *top).map_or("", |t| t.1);
            stand(m, name, s);
        }
        What::Stairs { from, to, high, wide } => {
            let to = level(*from, *to);
            let (n, run) = steps(*high, dist(*from, to));
            let up = high / n as f64;
            let mut side = Vec::new();
            for k in 0..n {
                let (x, z) = (k as f64 * run, k as f64 * up);
                side.extend([[x, 0.0, z], [x, 0.0, z + up]]);
            }
            side.extend([[n as f64 * run, 0.0, *high], [n as f64 * run, 0.0, 0.0]]);
            let s = prism(&side, [0.0, *wide, 0.0], stuff::named("Concrete"));
            let x = unit(sub(to, *from));
            let y = cross(UP, x);
            let at = sub(*from, mul(y, wide / 2.0));
            m.stand("Stairs", s.tidy(), Place { x, y, z: UP, at });
        }
        What::Building { from, to, inward, deep, floors, top } => {
            let to = level(*from, *to);
            let long = dist(*from, to);
            let s = rooms(long, *deep, *floors, *top);
            m.stand("Building", s, Place { x: unit(sub(to, *from)), y: *inward, z: UP, at: *from });
        }
        What::Kit { kit, at, out, size } => {
            let mut size = *size;
            let mut at = *at;
            if kit.in_wall() && out[2].abs() < 0.1 {
                // The wall is opened for it: right through a thin one, a little into a thick.
                let y = mul(*out, -1.0);
                let x = cross(y, UP);
                m.change(within, |s| {
                    let Some(f) = s.face_at(add(at, [0.0, 0.0, size[1] / 2.0]), *out) else { return };
                    let deep = super::tools::stops(s, f, *out, at)
                        .into_iter()
                        .filter(|d| *d < -0.02 && *d > -0.6)
                        .fold(f64::NEG_INFINITY, f64::max);
                    let deep = if deep.is_finite() { -deep } else { 0.15 };
                    let c = |a: f64, h: f64| add(at, add(mul(x, a * size[0] / 2.0), mul(UP, h)));
                    s.draw_ring(&[c(-1.0, 0.0), c(1.0, 0.0), c(1.0, size[1]), c(-1.0, size[1])]);
                    if let Some(f) = s.face_at(c(0.03, size[1] * 0.51), *out) {
                        let way = s.plane(f).map_or(1.0, |p| dot(p.n, *out).signum());
                        s.push(f, -deep * way);
                    }
                    size[2] = size[2].min(deep);
                    at = add(at, mul(y, (deep - size[2]).min(0.03)));
                });
                m.stand(kit.name(), make(*kit, size).tidy(), Place { x, y, z: UP, at });
            } else {
                m.stand(kit.name(), make(*kit, size).tidy(), Place::shift(at));
            }
        }
        What::Dig { face, depth, slope, .. } => m.change(within, |s| {
            let (Some(top), Some((foot, _))) = (s.inset(*face, 0.0), pit(s, *face, *depth, *slope)) else { return };
            let foot: Vec<V3> = foot.iter().map(|p| sub(*p, mul(UP, *depth))).collect();
            let soil = stuff::named("Soil");
            s.faces.remove(face);
            let had: Vec<u32> = s.faces.keys().copied().collect();
            let n = top.len();
            let lines: Vec<[V3; 2]> = (0..n).flat_map(|i| [[foot[i], foot[(i + 1) % n]], [top[i], foot[i]]]).collect();
            s.draw(&lines);
            for (k, f) in &mut s.faces {
                if !had.contains(k) {
                    f.paint = soil;
                }
            }
        }),
    }
}

/// How far a place is from a line, seen from above.
fn on_path(path: &[V3], closed: bool, q: V3) -> f64 {
    let n = path.len();
    (0..if closed { n } else { n - 1 })
        .map(|i| {
            let (a, b) = (path[i], path[(i + 1) % n]);
            let d = sub(b, a);
            let t = (dot(sub(q, a), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
            dist(level(a, q), add(a, mul(d, t)))
        })
        .fold(f64::INFINITY, f64::min)
}

/// Stands something made where it is to be, its design's zero under its middle.
/// A wall along x with openings in it: each from where to where along it and up, and what fills it: a door (`true`), a window or nothing.
fn pierced(s: &mut Solid, [x0, x1]: [f64; 2], [y0, y1]: [f64; 2], [z0, z1]: [f64; 2], holes: &[([f64; 4], Option<bool>)], paint: u32) {
    let first = s.points.len() as u32;
    let ring = |s: &mut Solid, y: f64, [a, b, lo, hi]: [f64; 4]| -> Vec<u32> {
        let k = s.points.len() as u32;
        s.points.extend([[a, y, lo], [b, y, lo], [b, y, hi], [a, y, hi]]);
        (k..k + 4).collect()
    };
    for y in [y0, y1] {
        let mut rings = vec![ring(s, y, [x0, x1, z0, z1])];
        for (h, _) in holes {
            rings.push(ring(s, y, *h));
        }
        for r in &rings {
            s.edges.extend((0..4).map(|i| (r[i].min(r[(i + 1) % 4]), r[i].max(r[(i + 1) % 4]))));
        }
        s.face(rings, paint);
    }
    // Between the two sides, about the wall and about each opening.
    let n = 4 * (holes.len() as u32 + 1);
    for k in 0..=holes.len() as u32 {
        for i in 0..4 {
            let (a, b) = (first + k * 4 + i, first + k * 4 + (i + 1) % 4);
            put(s, vec![a, b, b + n, a + n], paint);
        }
    }
    let pane = |s: &mut Solid, y: f64, r: [f64; 4], paint: u32| {
        let r = ring(s, y, r);
        put(s, r, paint);
    };
    let y = (y0 + y1) / 2.0;
    for ([a, b, lo, hi], door) in holes {
        let Some(door) = door else { continue };
        if *door {
            pane(s, y, [*a, *b, *lo, *hi], stuff::named("Dark Wood"));
            continue;
        }
        pane(s, y, [*a, *b, *lo, *hi], stuff::named("Glass"));
        // Its bars, a little before it.
        let white = stuff::named("White Paint");
        let m = (a + b) / 2.0;
        for q in [y - 0.02, y + 0.02] {
            pane(s, q, [m - 0.03, m + 0.03, *lo, *hi], white);
            pane(s, q, [*a, *b, hi - 0.42, hi - 0.36], white);
        }
    }
}

/// Stairs up one floor in two flights with a landing between, in a well from `x0` to `x1`, their
/// foot and head at `y0`.
fn flights(s: &mut Solid, [x0, x1]: [f64; 2], [y0, y1]: [f64; 2], z: f64, high: f64, paint: u32) {
    let mid = (x0 + x1) / 2.0;
    let n = (high / 2.0 / 0.165).round();
    let turn = (y1 - 1.3).max(y0 + n * 0.2);
    let (run, up) = ((turn - y0) / n, high / 2.0 / n);
    let flight = |x: [f64; 2], from: f64, way: f64, z: f64| {
        let mut side = Vec::new();
        for k in 0..n as usize {
            let k = k as f64;
            let (y, h) = (from + way * run * k, z + up * k);
            side.extend([[x[0], y, h], [x[0], y, h + up]]);
        }
        let (y, h) = (from + way * run * n, z + up * n);
        side.extend([[x[0], y, h], [x[0], y, h - 0.25], [x[0], from + way * run, z]]);
        prism(&side, [x[1] - x[0], 0.0, 0.0], paint)
    };
    s.append(&flight([x0, mid - 0.06], y0, 1.0, z));
    s.append(&block([x0, turn, z + high / 2.0 - 0.15], [x1, y1, z + high / 2.0], paint));
    s.append(&flight([mid + 0.06, x1], turn, -1.0, z + high / 2.0));
}

/// Rooms side by side on so many floors, stairs at their far end, an open corridor along their front, under one roof: its
/// front along x from zero, its depth along y.
pub(crate) fn rooms(long: f64, deep: f64, floors: usize, top: Top) -> Solid {
    const HIGH: f64 = 3.6;
    const T: f64 = 0.2;
    let (cream, white, concrete) = (stuff::named("Cream Plaster"), stuff::named("White Plaster"), stuff::named("Concrete"));
    let n = (long / 4.0).round().max(1.0) as usize;
    let wide = long / n as f64;
    // A shallow one has no corridor.
    let front = if deep > 5.5 { 2.0 } else { 0.0 };
    // Stairs in the last bay, where there is more than one floor and room for them.
    let well = if floors > 1 && deep > 7.0 && n > 2 && wide > 2.8 { n - 1 } else { n };
    let open = well as f64 * wide;
    let mut s = block([-0.4, -0.4, 0.0], [long + 0.4, deep + 0.4, 0.45], concrete);
    for floor in 0..floors {
        let z = 0.45 + floor as f64 * HIGH;
        let up = z + HIGH - 0.2;
        // Over the stairs the floor is open, but for the roof's.
        if well < n && floor + 1 < floors {
            s.append(&block([0.0, 0.0, up], [open, deep, z + HIGH], white));
            s.append(&block([open, 0.0, up], [long, front + 0.6, z + HIGH], white));
            flights(&mut s, [open + 0.1, long - T], [front + 0.6, deep - T], z, HIGH, concrete);
        } else {
            s.append(&block([0.0, 0.0, up], [long, deep, z + HIGH], white));
        }
        // Fronts: a door and a window to a bay. Backs: a window.
        let (mut fronts, mut backs) = (Vec::new(), Vec::new());
        for k in 0..n {
            let x = k as f64 * wide;
            if k == well {
                // The way to the stairs.
                fronts.push(([x + 0.3, x + wide - 0.4, z, z + 2.6], None));
            } else if wide >= 3.2 {
                fronts.push(([x + 0.45, x + 1.4, z, z + 2.2], Some(true)));
                fronts.push(([x + 1.85, x + wide - 0.4, z + 0.9, z + 2.3], Some(false)));
            } else {
                fronts.push(([x + 0.5, x + wide - 0.5, z, z + 2.2], Some(true)));
            }
            backs.push(([x + wide * 0.25, x + wide * 0.75, z + 0.9, z + 2.3], Some(false)));
        }
        // (An opening down to the floor is a notch in the wall: it stops a hair above it.)
        fronts.iter_mut().filter(|h| h.1 != Some(false)).for_each(|h| h.0[2] += 0.02);
        pierced(&mut s, [0.0, long], [front, front + T], [z, up], &fronts, cream);
        pierced(&mut s, [0.0, long], [deep - T, deep], [z, up], &backs, cream);
        for x in [0.0, long - T] {
            s.append(&block([x, front + T, z], [x + T, deep - T, up], cream));
        }
        // A room is two bays.
        for k in (2..n).step_by(2).filter(|k| *k + 1 < well).chain((well < n).then_some(well)) {
            let x = k as f64 * wide;
            s.append(&block([x - 0.07, front + T, z], [x + 0.07, deep - T, up], cream));
        }
        if front > 0.0 {
            for k in 0..=n {
                let x = (k as f64 * wide).clamp(0.15, long - 0.15);
                s.append(&block([x - 0.15, 0.0, z], [x + 0.15, 0.3, up], white));
            }
            if floor > 0 {
                s.append(&block([0.0, 0.08, z], [long, 0.2, z + 1.0], white));
            }
        }
    }
    let z = 0.45 + floors as f64 * HIGH;
    let ring = [[0.0, 0.0, z], [long, 0.0, z], [long, deep, z], [0.0, deep, z]];
    let What::Roof { rise, over, .. } = What::roof(ring.to_vec(), top) else { return s };
    s.append(&roofed(&ring, top, rise, over));
    s
}

fn stand(m: &mut Model, name: &str, s: Solid) {
    if let Some([lo, hi]) = s.bounds(&s.used()) {
        let c = mid(lo, hi);
        let at = [c[0], c[1], lo[2]];
        m.stand(name, s.placed(&|p| sub(p, at)).tidy(), Place::shift(at));
    }
}

/// The ring a roof goes over: a face's own, when it is level.
pub(crate) fn under_roof(s: &Solid, face: u32) -> Option<Vec<V3>> {
    let p: Plane = s.plane(face)?;
    (p.n[2].abs() > 0.999).then(|| s.inset(face, 0.0)).flatten()
}

/// A small house to look into: rooms, doors and windows, a porch, a pond and trees.
pub(crate) fn example() -> Model {
    let mut m = Model::default();
    let paint = stuff::named;
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64, z: f64| vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
    let color = |m: &mut Model, to: &dyn Fn(&Plane, V3) -> Option<u32>| {
        let new: Vec<(u32, u32)> = m.solid.faces.keys().filter_map(|k| Some((*k, to(&m.solid.plane(*k)?, m.solid.middle(*k)?)?))).collect();
        for (k, c) in new {
            if let Some(f) = m.solid.faces.get_mut(&k).filter(|f| f.paint == 0) {
                f.paint = c;
            }
        }
    };
    // A plinth, and walls on it.
    m.solid.draw_ring(&rect(-0.6, -2.6, 11.6, 8.6, 0.0));
    if let Some(k) = m.solid.face_at([5.03, 2.51, 0.0], UP) {
        let way = m.solid.plane(k).map_or(1.0, |p| p.n[2].signum());
        m.solid.push(k, 0.45 * way);
    }
    color(&mut m, &|p, _| Some(if p.n[2].abs() > 0.9 { paint("Floor Tiles") } else { paint("Laterite") }));
    let z = 0.45;
    let path = rect(0.1, 0.1, 10.9, 7.9, z);
    build(&mut m, None, &What::Wall { to: path[0], path, closed: true, high: 3.0, thick: 0.2 });
    for (a, b) in [([6.5, 0.1, z], [6.5, 7.9, z]), ([6.5, 4.0, z], [10.9, 4.0, z])] {
        build(&mut m, None, &What::Wall { path: vec![a], to: b, closed: false, high: 3.0, thick: 0.15 });
    }
    color(&mut m, &|_, _| Some(paint("Cream Plaster")));
    let (s, n, e, w) = ([0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]);
    let sill = z + 0.9;
    for (kit, at, out) in [
        (Kit::DoubleDoor, [3.2, 0.0, z], s),
        (Kit::Window, [1.2, 0.0, sill], s),
        (Kit::WideWindow, [8.7, 0.0, sill], s),
        (Kit::Window, [2.0, 8.0, sill], n),
        (Kit::Window, [4.6, 8.0, sill], n),
        (Kit::Window, [8.7, 8.0, sill], n),
        (Kit::Window, [11.0, 2.0, sill], e),
        (Kit::Window, [11.0, 6.0, sill], e),
        (Kit::Window, [0.0, 4.0, sill], w),
        (Kit::Door, [6.425, 2.6, z], w),
        (Kit::Door, [6.425, 5.4, z], w),
    ] {
        build(&mut m, None, &What::Kit { kit, at, out, size: kit.size() });
    }
    build(&mut m, None, &What::Roof { ring: rect(0.0, -2.2, 11.0, 8.0, z + 3.0), top: Top::Hip, rise: 2.6, over: 0.6 });
    for x in [0.0, 3.6, 7.4, 11.0] {
        build(&mut m, None, &What::Kit { kit: Kit::Column, at: [x, -2.1, z], out: UP, size: [0.3, 3.0, 0.3] });
    }
    build(&mut m, None, &What::Stairs { from: [3.2, -3.5, 0.0], to: [3.2, -2.6, 0.0], high: 0.45, wide: 2.0 });
    m.solid.draw_ring(&rect(15.0, -4.0, 25.0, 4.0, 0.0));
    if let Some(face) = m.solid.face_at([20.03, 0.01, 0.0], UP) {
        build(&mut m, None, &What::Dig { face, hit: [20.0, 0.0, 0.0], depth: 1.6, slope: 1.2, cut: 0.0 });
    }
    m.solid.draw_ring(&rect(15.96, -3.04, 24.04, 3.04, -0.8));
    color(&mut m, &|_, q| Some(if (q[2] + 0.8).abs() < NEAR { paint("Water") } else { paint("Soil") }));
    for (kit, at, size) in [
        (Kit::Tree, [-5.0, 9.0, 0.0], Kit::Tree.size()),
        (Kit::SugarPalm, [16.0, 10.0, 0.0], Kit::SugarPalm.size()),
        (Kit::SugarPalm, [20.0, 12.0, 0.0], [3.5, 10.0, 3.5]),
        (Kit::Bush, [-2.0, -1.5, 0.0], Kit::Bush.size()),
        (Kit::WaterJar, [9.2, -1.4, z], [0.8, 0.9, 0.8]),
        (Kit::Person, [5.4, -5.2, 0.0], Kit::Person.size()),
    ] {
        build(&mut m, None, &What::Kit { kit, at, out: UP, size });
    }
    m.tidy()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(s: &Solid) -> f64 {
        s.volume(&s.faces.keys().copied().collect()).unwrap_or_else(|| panic!("open: {s:?}"))
    }

    fn ring(w: f64, d: f64, z: f64) -> Vec<V3> {
        vec![[0.0, 0.0, z], [w, 0.0, z], [w, d, z], [0.0, d, z]]
    }

    #[test]
    fn roofs_are_closed_and_as_high_as_asked() {
        for (top, name) in Top::ALL {
            let s = roofed(&ring(10.0, 6.0, 3.0), top, 2.0, 0.5);
            let [lo, hi] = s.bounds(&s.used()).unwrap();
            assert!((lo[2] - 3.0).abs() < 1e-9 && hi[2] > 4.9 && hi[2] < 6.5, "{name}: {lo:?} {hi:?}");
            if top != Top::Khmer {
                volume(&s);
            }
            for f in s.faces.keys() {
                let p = s.plane(*f).unwrap();
                assert!(s.faces[f].rings.iter().flatten().all(|k| p.off(s.p(*k)).abs() < 1e-6), "{name}");
            }
        }
        let v = volume(&roofed(&ring(10.0, 6.0, 0.0), Top::Gable, 2.0, 0.0));
        assert!((v - (60.0 * 0.14 + 60.0)).abs() < 1e-6, "{v}");
        // Over a building with a wing.
        let l = [[0.0, 0.0, 3.0], [12.0, 0.0, 3.0], [12.0, 5.0, 3.0], [5.0, 5.0, 3.0], [5.0, 9.0, 3.0], [0.0, 9.0, 3.0]];
        volume(&roofed(&l, Top::Hip, 2.0, 0.4));
    }

    #[test]
    fn walls_doors_windows_and_stairs() {
        let mut m = Model::default();
        let path = ring(8.0, 5.0, 0.0);
        build(&mut m, None, &What::Wall { to: path[0], path, closed: true, high: 3.0, thick: 0.2 });
        let v = volume(&m.solid);
        assert!((v - 26.0 * 0.2 * 3.0).abs() < 1e-6, "{v}");
        // A wall across the room joins them.
        build(&mut m, None, &What::Wall { path: vec![[4.0, 0.0, 0.0]], to: [4.0, 5.0, 0.0], closed: false, high: 3.0, thick: 0.2 });
        let v2 = volume(&m.solid);
        assert!((v2 - (v + 4.8 * 0.2 * 3.0)).abs() < 1e-6, "{v2}");
        // A door through the outer wall, from the ground, and a window.
        let out = [0.0, -1.0, 0.0];
        build(&mut m, None, &What::Kit { kit: Kit::Door, at: [2.0, -0.1, 0.0], out, size: Kit::Door.size() });
        let v3 = volume(&m.solid);
        assert!((v2 - v3 - 0.9 * 2.1 * 0.2).abs() < 1e-6, "{}", v2 - v3);
        build(&mut m, None, &What::Kit { kit: Kit::Window, at: [6.0, -0.1, 1.0], out, size: Kit::Window.size() });
        assert!((v3 - volume(&m.solid) - 1.2 * 1.2 * 0.2).abs() < 1e-6);
        assert_eq!(m.parts.len(), 2);
        // It stands in its opening.
        let w = m.world(None);
        let door = Solid {
            faces: w.solid.faces.iter().filter(|(k, _)| w.face_of(**k) == Some(Some(0))).map(|(k, f)| (*k, f.clone())).collect(),
            ..w.solid.clone()
        };
        let pts = door.faces.values().flat_map(|f| f.rings.iter().flatten().copied()).collect();
        let [lo, hi] = door.bounds(&pts).unwrap();
        assert!((lo[0] - 1.55).abs() < 1e-6 && (hi[2] - 2.1).abs() < 1e-6 && lo[1] > -0.1 - 0.06 && hi[1] < 0.1 + 1e-6, "{lo:?} {hi:?}");
        build(&mut m, None, &What::Stairs { from: [10.0, 0.0, 0.0], to: [10.0, 5.0, 0.0], high: 3.06, wide: 1.2 });
        let s = &m.designs[&m.parts[2].of].solid;
        // Eighteen steps, each full to the ground.
        assert!((volume(s) - 1.2 * 5.0 * 3.06 * 19.0 / 36.0).abs() < 1e-6 && s.faces.len() == 40);
    }

    #[test]
    fn a_building_of_rooms_goes_up_whole() {
        let mut m = Model::default();
        let what =
            What::Building { from: [5.0, 0.0, 0.0], to: [45.0, 0.0, 0.0], inward: [0.0, 1.0, 0.0], deep: 9.0, floors: 3, top: Top::Hip };
        build(&mut m, None, &what);
        let s = m.world(None).solid;
        let [lo, hi] = s.bounds(&s.used()).unwrap();
        assert!((hi[0] - lo[0] - 41.2).abs() < 1e-6 && hi[2] > 13.0 && s.faces.len() < 2500, "{lo:?} {hi:?} {}", s.faces.len());
        for f in s.faces.keys() {
            let p = s.plane(*f).unwrap();
            assert!(s.faces[f].rings.iter().flatten().all(|k| p.off(s.p(*k)).abs() < 1e-6));
        }
        // Kept with a project, nothing of it is lost: its doors and windows neither.
        let doors = |s: &Solid| s.faces.values().filter(|f| f.paint == stuff::named("Dark Wood")).count();
        assert_eq!((s.tidy().faces.len(), doors(&s.tidy())), (s.faces.len(), 27));
        // Wall, doorway, and room.
        let on = |x: f64, z: f64| {
            s.faces.iter().any(|(k, f)| {
                f.paint == stuff::named("Cream Plaster")
                    && s.plane(*k).is_some_and(|p| p.off([x, 2.0, z]).abs() < 1e-6 && s.covers(*k, &p, [x, 2.0, z]))
            })
        };
        assert!(on(5.2, 1.5) && !on(5.9, 1.5) && !on(8.0, 2.0) && on(8.0, 0.7));
        assert!(What::size(&mut what.clone(), &[4.0], Some('s')) && !What::size(&mut what.clone(), &[40.0], Some('s')));
    }

    #[test]
    fn the_example_stands_whole() {
        let m = example();
        let s = &m.solid;
        // Walls 3 m high on the plinth, with rooms between.
        for q in [[0.1, 1.0, 2.0], [6.5, 7.0, 2.0], [9.0, 4.0, 2.0], [5.0, 3.0, 0.3]] {
            assert!(s.holds(q), "{q:?}");
        }
        assert!(!s.holds([3.0, 3.0, 2.0]) && !s.holds([9.0, 6.0, 2.0]) && !s.holds([3.2, 0.1, 1.5]));
        let paint = |n: &str| s.faces.values().filter(|f| f.paint == stuff::named(n)).count();
        assert!(paint("Cream Plaster") > 10 && paint("Water") == 1 && paint("Floor Tiles") >= 4, "{}", paint("Floor Tiles"));
        assert_eq!(s.pits().len(), 1);
    }

    #[test]
    fn a_pond_is_dug_to_a_slope() {
        let mut m = Model::default();
        m.solid.draw_ring(&ring(20.0, 12.0, 0.0));
        let face = *m.solid.faces.keys().next().unwrap();
        let (_, cut) = pit(&m.solid, face, 2.0, 1.5).unwrap();
        build(&mut m, None, &What::Dig { face, hit: [0.0; 3], depth: 2.0, slope: 1.5, cut });
        assert_eq!(m.solid.faces.len(), 5);
        // By slices: (20 - 3z)(12 - 3z) from 0 to 2.
        let v = 240.0 * 2.0 - 96.0 * 2.0 + 9.0 * 8.0 / 3.0;
        assert!((cut - v).abs() < 1e-6 && (volume(&m.solid) - v).abs() < 1e-6, "{cut} {v}");
        let pits = m.solid.pits();
        assert!(pits.len() == 1 && pits[0].len() == 4, "{pits:?}");
        assert!(pit(&m.solid, 99, 2.0, 1.5).is_none());
    }

    #[test]
    fn everything_in_the_kit_can_be_made() {
        for (kit, name, size) in Kit::ALL {
            let s = make(kit, size).tidy();
            let [lo, hi] = s.bounds(&s.used()).unwrap_or_else(|| panic!("{name}"));
            assert!(
                (hi[2] - size[1]).abs() < size[1] * 0.3 + 0.1 && lo[2] > -0.2 && s.faces.len() < 1500,
                "{name} {lo:?} {hi:?} {}",
                s.faces.len()
            );
        }
    }
}
