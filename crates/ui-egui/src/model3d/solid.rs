//! A model of flat faces and the edges between them, in metres (east, north, up). What is drawn
//! joins what it touches: a loop of edges in a plane is a face, a line across a face parts it, and
//! a face pushed or pulled takes its sides with it, or opens a hole where it meets the far side.
//!
//! All of it comes of one step, [`Solid::settle`]: the edges in a plane part it into regions, and
//! a rule says which regions are faces.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub(crate) type V3 = [f64; 3];
type V2 = [f64; 2];

/// Points nearer than this are one, in metres.
pub(crate) const NEAR: f64 = 5e-4;

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub(crate) fn dist(a: V3, b: V3) -> f64 {
    len(sub(a, b))
}
pub(crate) fn unit(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [0.0; 3] }
}
pub(crate) fn mid(a: V3, b: V3) -> V3 {
    mul(add(a, b), 0.5)
}
/// `v` turned by `angle` about the unit direction `n`.
pub(crate) fn turned(v: V3, n: V3, angle: f64) -> V3 {
    let (s, c) = angle.sin_cos();
    add(add(mul(v, c), mul(cross(n, v), s)), mul(n, dot(n, v) * (1.0 - c)))
}

/// A plane: a point of it, its unit normal, and two directions along it (right-handed).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    pub at: V3,
    pub n: V3,
    pub u: V3,
    pub v: V3,
}

impl Plane {
    /// Upright planes have `u` level and `v` up; level ones have them east and north.
    pub(crate) fn new(at: V3, n: V3) -> Plane {
        let n = unit(n);
        let level = cross([0.0, 0.0, 1.0], n);
        let u = if len(level) > 1e-6 { unit(level) } else { [1.0, 0.0, 0.0] };
        Plane { at, n, u, v: cross(n, u) }
    }
    /// Its `u` along `d`, as far as that lies in it.
    pub(crate) fn along(mut self, d: V3) -> Plane {
        let d = sub(d, mul(self.n, dot(d, self.n)));
        if len(d) > 1e-9 {
            self.u = unit(d);
            self.v = cross(self.n, self.u);
        }
        self
    }
    pub(crate) fn off(&self, p: V3) -> f64 {
        dot(sub(p, self.at), self.n)
    }
    pub(crate) fn has(&self, p: V3) -> bool {
        self.off(p).abs() < NEAR
    }
    pub(crate) fn flat(&self, p: V3) -> V2 {
        let d = sub(p, self.at);
        [dot(d, self.u), dot(d, self.v)]
    }
    pub(crate) fn up(&self, q: V2) -> V3 {
        add(self.at, add(mul(self.u, q[0]), mul(self.v, q[1])))
    }
    fn same(&self, o: &Plane) -> bool {
        // Loosely, by their normals: which points lie in both says the rest.
        len(cross(self.n, o.n)) < 1e-4 && self.has(o.at)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Face {
    /// The outer ring, then its holes', as numbers of points.
    pub rings: Vec<Vec<u32>>,
    /// What it is made of ([`super::stuff`]); 0 is nothing yet.
    #[serde(default, skip_serializing_if = "none")]
    pub paint: u32,
}

fn none(v: &u32) -> bool {
    *v == 0
}

type Edge = (u32, u32);

fn edge(a: u32, b: u32) -> Edge {
    (a.min(b), a.max(b))
}

fn ring_edges(r: &[u32]) -> impl Iterator<Item = Edge> + '_ {
    (0..r.len()).map(|i| edge(r[i], r[(i + 1) % r.len()]))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Solid {
    pub points: Vec<V3>,
    pub edges: BTreeSet<Edge>,
    pub faces: BTreeMap<u32, Face>,
    pub(super) next: u32,
}

/// Which regions of a plane are to be faces.
enum Rule<'a> {
    /// Those that were, and those these new edges close.
    Drawn(&'a BTreeSet<Edge>),
    /// Those that were, except within this outline, where it is the other way about; new ones are
    /// of this paint.
    Turned(&'a [Vec<V2>], u32),
    /// Those any part of which was.
    Joined,
}

fn turn(a: V2, b: V2, c: V2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn area(r: &[V2]) -> f64 {
    (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>() / 2.0
}

/// Whether a place is within rings, those inside others being holes.
fn within(rings: &[Vec<V2>], p: V2) -> bool {
    let mut odd = false;
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                odd = !odd;
            }
        }
    }
    odd
}

/// A place well inside rings: the middle of the widest stretch over a few level lines.
fn inside(rings: &[Vec<V2>]) -> Option<V2> {
    let mut ys: Vec<f64> = rings.iter().flatten().map(|p| p[1]).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut best: Option<(f64, V2)> = None;
    for w in ys.windows(2) {
        let y = (w[0] + w[1]) / 2.0;
        let mut xs: Vec<f64> = Vec::new();
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if (a[1] > y) != (b[1] > y) {
                    xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for x in xs.as_chunks::<2>().0 {
            let room = (x[1] - x[0]).min((w[1] - w[0]) * 4.0);
            if best.is_none_or(|b| room > b.0) {
                best = Some((room, [(x[0] + x[1]) / 2.0, y]));
            }
        }
    }
    best.map(|b| b.1)
}

/// Rings cut into triangles, as places counted through all the rings. Holes are first joined to
/// the outer ring by their shortest clear way.
pub(crate) fn triangles(rings: &[Vec<V2>]) -> Vec<[usize; 3]> {
    let all: Vec<V2> = rings.iter().flatten().copied().collect();
    let mut at = 0;
    let mut loops: Vec<Vec<usize>> = Vec::new();
    for (k, r) in rings.iter().enumerate() {
        let mut l: Vec<usize> = (at..at + r.len()).collect();
        at += r.len();
        // The outer one leftward, holes the other way.
        if (area(r) > 0.0) != (k == 0) {
            l.reverse();
        }
        loops.push(l);
    }
    if loops.is_empty() {
        return Vec::new();
    }
    let mut outer = loops.remove(0);
    while !loops.is_empty() {
        let crosses = |a: V2, b: V2, l: &[usize]| {
            (0..l.len()).any(|i| {
                let (c, d) = (all[l[i]], all[l[(i + 1) % l.len()]]);
                turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0
            })
        };
        let mut best: Option<(f64, usize, usize, usize)> = None;
        for (h, l) in loops.iter().enumerate() {
            for (j, q) in l.iter().enumerate() {
                for (i, p) in outer.iter().enumerate() {
                    let (a, b) = (all[*p], all[*q]);
                    let d = (a[0] - b[0]).hypot(a[1] - b[1]);
                    if best.is_none_or(|b| d < b.0) && !crosses(a, b, &outer) && !loops.iter().any(|l| crosses(a, b, l)) {
                        best = Some((d, h, i, j));
                    }
                }
            }
        }
        let Some((_, h, i, j)) = best else { break };
        let hole = loops.remove(h);
        let way: Vec<usize> = hole[j..].iter().chain(&hole[..=j]).copied().chain([outer[i]]).collect();
        outer.splice(i + 1..i + 1, way);
    }
    let mut out = Vec::new();
    while outer.len() > 3 {
        let n = outer.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (all[outer[(i + n - 1) % n]], all[outer[i]], all[outer[(i + 1) % n]]);
            turn(a, b, c) > 1e-12
                && !outer.iter().any(|&k| {
                    let q = all[k];
                    q != a && q != b && q != c && turn(a, b, q) >= 0.0 && turn(b, c, q) >= 0.0 && turn(c, a, q) >= 0.0
                })
        });
        // (Points in a line leave no ear: the flattest goes.)
        let i = ear.unwrap_or_else(|| {
            let flat = |i: &usize| turn(all[outer[(i + n - 1) % n]], all[outer[*i]], all[outer[(i + 1) % n]]).abs();
            (0..n).min_by(|a, b| flat(a).total_cmp(&flat(b))).unwrap_or(0)
        });
        out.push([outer[(i + n - 1) % n], outer[i], outer[(i + 1) % n]]);
        outer.remove(i);
    }
    if outer.len() == 3 {
        out.push([outer[0], outer[1], outer[2]]);
    }
    out.retain(|t| turn(all[t[0]], all[t[1]], all[t[2]]).abs() > 1e-12);
    out
}

impl Solid {
    pub(crate) fn p(&self, k: u32) -> V3 {
        self.points.get(k as usize).copied().unwrap_or_default()
    }

    /// The points that edges use.
    pub(crate) fn used(&self) -> BTreeSet<u32> {
        self.edges.iter().flat_map(|e| [e.0, e.1]).collect()
    }

    /// Without the points nothing uses, and safe to work with, whatever a file held.
    pub(crate) fn tidy(&self) -> Solid {
        let n = self.points.len() as u32;
        let sound = |p: &V3| p.iter().all(|v| v.is_finite() && v.abs() < 1e7);
        let mut to = BTreeMap::new();
        let mut out = Solid { next: self.next, ..Solid::default() };
        for k in self.used().into_iter().filter(|k| *k < n && sound(&self.points[*k as usize])) {
            to.insert(k, out.points.len() as u32);
            out.points.push(self.p(k));
        }
        out.edges = self.edges.iter().filter_map(|e| Some(edge(*to.get(&e.0)?, *to.get(&e.1)?))).filter(|e| e.0 != e.1).collect();
        for (id, f) in &self.faces {
            let rings: Option<Vec<Vec<u32>>> = f.rings.iter().map(|r| r.iter().map(|k| to.get(k).copied()).collect()).collect();
            let Some(rings) = rings else { continue };
            if !rings.is_empty() && rings.iter().all(|r| r.len() > 2 && ring_edges(r).all(|e| out.edges.contains(&e))) {
                out.faces.insert(*id, Face { rings, paint: f.paint });
                out.next = out.next.max(id + 1);
            }
        }
        out
    }

    pub(super) fn face(&mut self, rings: Vec<Vec<u32>>, paint: u32) -> u32 {
        let id = self.next;
        self.next += 1;
        self.faces.insert(id, Face { rings, paint });
        id
    }

    /// The point at a place, made if there is none; an edge through it is parted there.
    pub(crate) fn point(&mut self, p: V3) -> u32 {
        if let Some(k) = self.points.iter().position(|q| dist(*q, p) < NEAR) {
            // (One no edge used, brought back.)
            let k = k as u32;
            self.part_at(k);
            return k;
        }
        self.points.push(p);
        let k = self.points.len() as u32 - 1;
        self.part_at(k);
        k
    }

    /// Parts the edges that run through a point.
    fn part_at(&mut self, k: u32) {
        let p = self.p(k);
        let through: Vec<Edge> = self
            .edges
            .iter()
            .filter(|e| e.0 != k && e.1 != k)
            .filter(|e| {
                let (a, b) = (self.p(e.0), self.p(e.1));
                let (d, l) = (sub(b, a), dist(a, b));
                let t = dot(sub(p, a), d) / l;
                t > NEAR && t < l - NEAR && dist(p, add(a, mul(d, t / l))) < NEAR
            })
            .copied()
            .collect();
        for e in through {
            self.edges.remove(&e);
            self.edges.extend([edge(e.0, k), edge(k, e.1)]);
            for r in self.faces.values_mut().flat_map(|f| &mut f.rings) {
                if let Some(i) = (0..r.len()).find(|&i| edge(r[i], r[(i + 1) % r.len()]) == e) {
                    r.insert(i + 1, k);
                }
            }
        }
    }

    /// Puts an edge from one place to another, parted where it meets others. What it is made of
    /// comes back, and whether each part is new.
    fn segment(&mut self, a: V3, b: V3) -> Vec<(Edge, bool)> {
        if dist(a, b) < NEAR {
            return Vec::new();
        }
        let (ka, kb) = (self.point(a), self.point(b));
        let d = sub(b, a);
        let l = len(d);
        // Where others cross it, between their ends.
        let mut meets = Vec::new();
        for e in &self.edges {
            let (c, f) = (self.p(e.0), sub(self.p(e.1), self.p(e.0)));
            let n = cross(d, f);
            let nn = dot(n, n);
            if nn < 1e-12 * dot(d, d) * dot(f, f) {
                continue;
            }
            let w = sub(c, a);
            let (t, s) = (dot(cross(w, f), n) / nn, dot(cross(w, d), n) / nn);
            let (p, q) = (add(a, mul(d, t)), add(c, mul(f, s)));
            let (tl, sl) = (t * l, s * len(f));
            if dist(p, q) < NEAR && tl > NEAR && tl < l - NEAR && sl > NEAR && sl < len(f) - NEAR {
                meets.push(q);
            }
        }
        for q in meets {
            self.point(q);
        }
        let used = self.used();
        let mut on: Vec<(f64, u32)> = used
            .into_iter()
            .chain([ka, kb])
            .filter_map(|k| {
                let p = self.p(k);
                let t = dot(sub(p, a), d) / l;
                (t > -NEAR && t < l + NEAR && dist(p, add(a, mul(d, t / l))) < NEAR).then_some((t, k))
            })
            .collect();
        on.sort_by(|a, b| a.0.total_cmp(&b.0));
        on.dedup_by_key(|q| q.1);
        on.windows(2)
            .map(|w| {
                let e = edge(w[0].1, w[1].1);
                (e, self.edges.insert(e))
            })
            .collect()
    }

    // -------------------------------------------------------------------------- faces

    pub(crate) fn ring(&self, r: &[u32]) -> Vec<V3> {
        r.iter().map(|k| self.p(*k)).collect()
    }

    /// The plane of a ring: through its middle, across its area.
    fn ring_plane(&self, r: &[u32]) -> Option<Plane> {
        let q = self.ring(r);
        let n = q.len();
        let o = *q.first()?;
        let up = (0..n).fold([0.0; 3], |s, i| add(s, cross(sub(q[i], o), sub(q[(i + 1) % n], o))));
        (len(up) > 1e-9).then(|| Plane::new(o, up))
    }

    pub(crate) fn plane(&self, id: u32) -> Option<Plane> {
        self.ring_plane(self.faces.get(&id)?.rings.first()?)
    }

    /// A place well inside a face.
    pub(crate) fn middle(&self, id: u32) -> Option<V3> {
        let p = self.plane(id)?;
        inside(&self.flat(id, &p)).map(|q| p.up(q))
    }

    /// The face through a place, across `n`.
    pub(crate) fn face_at(&self, q: V3, n: V3) -> Option<u32> {
        self.faces.keys().copied().find(|k| self.plane(*k).is_some_and(|p| p.has(q) && len(cross(p.n, n)) < 1e-6 && self.covers(*k, &p, q)))
    }

    /// Whether a face, in its plane, has a place in it.
    pub(crate) fn covers(&self, id: u32, plane: &Plane, q: V3) -> bool {
        within(&self.flat(id, plane), plane.flat(q))
    }

    fn flat(&self, id: u32, p: &Plane) -> Vec<Vec<V2>> {
        let rings = self.faces.get(&id).map(|f| f.rings.as_slice()).unwrap_or_default();
        rings.iter().map(|r| r.iter().map(|k| p.flat(self.p(*k))).collect()).collect()
    }

    pub(crate) fn area(&self, id: u32) -> f64 {
        let Some(p) = self.plane(id) else { return 0.0 };
        let a: Vec<f64> = self.flat(id, &p).iter().map(|r| area(r).abs()).collect();
        a.first().unwrap_or(&0.0) - a.iter().skip(1).sum::<f64>()
    }

    pub(crate) fn faces_at(&self, e: Edge) -> Vec<u32> {
        self.faces.iter().filter(|(_, f)| f.rings.iter().any(|r| ring_edges(r).any(|q| q == e))).map(|(k, _)| *k).collect()
    }

    /// The direction of a face's longest side.
    pub(crate) fn longest(&self, id: u32) -> Option<V3> {
        let r = self.faces.get(&id)?.rings.first()?;
        let side = ring_edges(r).max_by(|a, b| dist(self.p(a.0), self.p(a.1)).total_cmp(&dist(self.p(b.0), self.p(b.1))))?;
        Some(unit(sub(self.p(side.1), self.p(side.0))))
    }

    /// Makes the faces of a plane anew from its edges.
    fn settle(&mut self, plane: &Plane, rule: &Rule<'_>) {
        let on: BTreeSet<u32> = self.used().into_iter().filter(|k| plane.has(self.p(*k))).collect();
        let was: Vec<u32> = self.faces.iter().filter(|(_, f)| f.rings.iter().flatten().all(|k| on.contains(k))).map(|(k, _)| *k).collect();
        let old: Vec<Vec<Vec<V2>>> = was.iter().map(|k| self.flat(*k, plane)).collect();
        let paints: Vec<u32> = was.iter().map(|k| self.faces[k].paint).collect();
        // The edges that part the plane: not those that end in the open, or join two parts alone.
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for e in self.edges.iter().filter(|e| on.contains(&e.0) && on.contains(&e.1)) {
            next.entry(e.0).or_default().push(e.1);
            next.entry(e.1).or_default().push(e.0);
        }
        let flat = |k: u32| plane.flat(self.p(k));
        for (k, to) in &mut next {
            let o = flat(*k);
            let round = |q: &u32| {
                let q = flat(*q);
                (q[1] - o[1]).atan2(q[0] - o[0])
            };
            to.sort_by(|a, b| round(a).total_cmp(&round(b)));
        }
        let loops = loop {
            while let Some((k, to)) = next.iter().find(|(_, to)| to.len() < 2).map(|(k, to)| (*k, to.clone())) {
                next.remove(&k);
                for q in to {
                    if let Some(l) = next.get_mut(&q) {
                        l.retain(|x| *x != k);
                    }
                }
            }
            let mut of: BTreeMap<Edge, usize> = BTreeMap::new();
            let mut loops: Vec<Vec<u32>> = Vec::new();
            for (a, to) in &next {
                for b in to {
                    if of.contains_key(&(*a, *b)) {
                        continue;
                    }
                    let (mut from, mut at) = (*a, *b);
                    let mut l = Vec::new();
                    while of.insert((from, at), loops.len()).is_none() {
                        l.push(from);
                        // The next to the right of the way back: the least turn left.
                        let to = &next[&at];
                        let back = to.iter().position(|k| *k == from).unwrap_or(0);
                        (from, at) = (at, to[(back + to.len() - 1) % to.len()]);
                    }
                    loops.push(l);
                }
            }
            let bridges: Vec<Edge> = of.iter().filter(|(e, k)| e.0 < e.1 && of.get(&(e.1, e.0)) == Some(k)).map(|(e, _)| *e).collect();
            if bridges.is_empty() {
                break loops;
            }
            for (a, b) in bridges {
                for (x, y) in [(a, b), (b, a)] {
                    if let Some(l) = next.get_mut(&x) {
                        l.retain(|k| *k != y);
                    }
                }
            }
        };
        let rings: Vec<(Vec<u32>, Vec<V2>, f64)> = loops
            .into_iter()
            .map(|l| {
                let r: Vec<V2> = l.iter().map(|k| flat(*k)).collect();
                let a = area(&r);
                (l, r, a)
            })
            .collect();
        // Each outer ring, with the outsides of what lies in it as its holes.
        let mut regions: Vec<(usize, Vec<usize>)> = (0..rings.len()).filter(|k| rings[*k].2 > 1e-7).map(|k| (k, Vec::new())).collect();
        for (k, (l, r, _)) in rings.iter().enumerate().filter(|(_, q)| q.2 < -1e-7) {
            let holds = |o: &(Vec<u32>, Vec<V2>, f64)| !l.iter().any(|q| o.0.contains(q)) && within(std::slice::from_ref(&o.1), r[0]);
            let around = regions.iter_mut().filter(|(o, _)| holds(&rings[*o])).min_by(|a, b| rings[a.0].2.total_cmp(&rings[b.0].2));
            if let Some((_, holes)) = around {
                holes.push(k);
            }
        }
        let marks: Vec<Option<V2>> = if matches!(rule, Rule::Joined) { old.iter().map(|f| inside(f)).collect() } else { Vec::new() };
        let mut made = Vec::new();
        for (o, holes) in regions {
            let all: Vec<usize> = std::iter::once(o).chain(holes).collect();
            let shape: Vec<Vec<V2>> = all.iter().map(|k| rings[*k].1.clone()).collect();
            let Some(p) = inside(&shape) else { continue };
            let of = old.iter().position(|f| within(f, p));
            let before = of.is_some();
            // What it was part of, or what a part of it was.
            let paint = of.or_else(|| marks.iter().position(|m| m.is_some_and(|m| within(&shape, m)))).map(|k| paints[k]);
            let yes = match rule {
                Rule::Drawn(new) => before || all.iter().any(|k| ring_edges(&rings[*k].0).any(|e| new.contains(&e))),
                Rule::Turned(q, _) => before != within(q, p),
                Rule::Joined => before || marks.iter().flatten().any(|m| within(&shape, *m)),
            };
            if yes {
                let new = if let Rule::Turned(_, c) = rule { *c } else { 0 };
                made.push((all.iter().map(|k| rings[*k].0.clone()).collect::<Vec<_>>(), paint.unwrap_or(new)));
            }
        }
        // Those that stay the same keep their numbers.
        let same = |a: &[Vec<u32>], b: &[Vec<u32>]| {
            let set = |f: &[Vec<u32>]| f.iter().flat_map(|r| ring_edges(r)).collect::<BTreeSet<_>>();
            set(a) == set(b)
        };
        let mut gone: Vec<u32> = Vec::new();
        for k in was {
            match made.iter().position(|m| same(&m.0, &self.faces[&k].rings)) {
                Some(i) => {
                    made.remove(i);
                }
                None => gone.push(k),
            }
        }
        for k in gone {
            self.faces.remove(&k);
        }
        for (m, paint) in made {
            self.face(m, paint);
        }
    }

    // -------------------------------------------------------------------------- drawing

    /// Draws lines from place to place, and the faces they close.
    pub(crate) fn draw(&mut self, lines: &[[V3; 2]]) {
        let mut new = BTreeSet::new();
        let mut made = Vec::new();
        for [a, b] in lines {
            made.extend(self.segment(*a, *b));
        }
        // A line along edges that are there closes nothing by the way, unless all of it is such:
        // then a face is asked for where there is none.
        let fresh = made.iter().any(|e| e.1);
        new.extend(made.into_iter().filter(|e| e.1 || !fresh).map(|e| e.0));
        // (A later line may have parted an earlier.)
        new.retain(|e| self.edges.contains(e));
        let mut planes: Vec<Plane> = Vec::new();
        for e in &new {
            let (a, b) = (self.p(e.0), self.p(e.1));
            for q in self.edges.iter().filter(|q| *q != e && [q.0, q.1].iter().any(|k| *k == e.0 || *k == e.1)) {
                let far = if q.0 == e.0 || q.0 == e.1 { q.1 } else { q.0 };
                let n = cross(sub(b, a), sub(self.p(far), a));
                if len(n) > 1e-6 * dist(a, b) {
                    let p = Plane::new(a, n);
                    if !planes.iter().any(|o| o.same(&p)) {
                        planes.push(p);
                    }
                }
            }
            for id in self.faces.keys() {
                if let Some(p) = self.plane(*id).filter(|p| p.has(a) && p.has(b))
                    && !planes.iter().any(|o| o.same(&p))
                {
                    planes.push(p);
                }
            }
        }
        for p in planes {
            self.settle(&p, &Rule::Drawn(&new));
        }
    }

    /// Draws a ring.
    pub(crate) fn draw_ring(&mut self, r: &[V3]) {
        let lines: Vec<[V3; 2]> = (0..r.len()).map(|i| [r[i], r[(i + 1) % r.len()]]).collect();
        self.draw(&lines);
    }

    /// Takes an edge away: the faces at its sides become one, or go.
    pub(crate) fn erase(&mut self, e: Edge) {
        let planes: Vec<Plane> = self.faces_at(e).into_iter().filter_map(|k| self.plane(k)).collect();
        if !self.edges.remove(&e) {
            return;
        }
        for p in planes {
            self.settle(&p, &Rule::Joined);
        }
        self.straighten(&[e.0, e.1].into());
    }

    /// Whether the faces either side of an edge lie in one plane.
    fn level(&self, e: Edge) -> bool {
        match self.faces_at(e).as_slice() {
            [a, b] => match (self.plane(*a), self.plane(*b)) {
                (Some(p), Some(q)) => len(cross(p.n, q.n)) < 1e-6,
                _ => false,
            },
            _ => false,
        }
    }

    /// Takes away the points of these that part a straight edge to no end.
    fn straighten(&mut self, at: &BTreeSet<u32>) {
        for k in at {
            let mut to = self.edges.iter().filter(|e| e.0 == *k || e.1 == *k).map(|e| if e.0 == *k { e.1 } else { e.0 });
            let (Some(a), Some(b), None) = (to.next(), to.next(), to.next()) else { continue };
            let (p, q) = (unit(sub(self.p(a), self.p(*k))), unit(sub(self.p(b), self.p(*k))));
            if dot(p, q) > 0.0 || len(cross(p, q)) > 1e-7 || self.edges.contains(&edge(a, b)) {
                continue;
            }
            self.edges.remove(&edge(a, *k));
            self.edges.remove(&edge(b, *k));
            self.edges.insert(edge(a, b));
            for r in self.faces.values_mut().flat_map(|f| &mut f.rings) {
                r.retain(|q| q != k);
            }
        }
    }

    // -------------------------------------------------------------------------- push and pull

    /// Whether a place is within the model: an odd number of faces both one way and the other (one
    /// way alone, a sheet with nothing behind it would pass for a wall).
    pub(crate) fn holds(&self, p: V3) -> bool {
        // (A way no face is likely to lie along.)
        let d = unit([0.3137, 0.2269, 0.9219]);
        let (mut fore, mut back) = (0, 0);
        for id in self.faces.keys() {
            let Some(q) = self.plane(*id) else { continue };
            let s = dot(d, q.n);
            if s.abs() > 1e-9 {
                let t = -q.off(p) / s;
                if within(&self.flat(*id, &q), q.flat(add(p, mul(d, t)))) {
                    if t > 0.0 {
                        fore += 1;
                    } else {
                        back += 1;
                    }
                }
            }
        }
        fore % 2 == 1 && back % 2 == 1
    }

    /// Pushes or pulls a face along its normal by `by` metres.
    pub(crate) fn push(&mut self, id: u32, by: f64) {
        let Some(base) = self.plane(id) else { return };
        if by.abs() < NEAR {
            return;
        }
        let rings: Vec<Vec<V3>> = self.faces[&id].rings.iter().map(|r| self.ring(r)).collect();
        let shape = self.flat(id, &base);
        let paint = self.faces[&id].paint;
        let Some(p) = inside(&shape).map(|q| base.up(q)) else { return };
        let up = mul(base.n, by);
        // A sheet with nothing either side of it stays, as the floor of what is pulled from it;
        // but not over a pit dug into the ground.
        let alone = rings_alone(self, id);
        let side = mul(base.n, 1e-3);
        let sheet = !self.holds(add(p, side)) && !self.holds(sub(p, side));
        let stays = sheet && (alone || base.n[2].abs() < 0.999 || up[2] > 0.0);
        let mut quads: Vec<(Plane, Vec<V2>)> = Vec::new();
        for r in &rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                self.segment(a, add(a, up));
                self.segment(add(a, up), add(b, up));
                let side = Plane::new(a, cross(sub(b, a), up));
                let quad = [a, b, add(b, up), add(a, up)].iter().map(|p| side.flat(*p)).collect();
                quads.push((side, quad));
            }
        }
        for (p, q) in &quads {
            self.settle(p, &Rule::Turned(std::slice::from_ref(q), paint));
        }
        if !stays {
            self.settle(&base, &Rule::Turned(&shape, paint));
        }
        self.settle(&Plane { at: add(base.at, up), ..base }, &Rule::Turned(&shape, paint));
        // The edges it left behind: gone where no face meets them, or one plane goes on over them.
        let mut left: Vec<[V3; 2]> = Vec::new();
        for r in &rings {
            for i in 0..r.len() {
                left.extend([[r[i], r[(i + 1) % r.len()]], [r[i], add(r[i], up)], [add(r[i], up), add(r[(i + 1) % r.len()], up)]]);
            }
        }
        let mut ends = BTreeSet::new();
        for [a, b] in left {
            let d = unit(sub(b, a));
            let l = dist(a, b);
            let along = |p: V3| {
                let t = dot(sub(p, a), d);
                t > -NEAR && t < l + NEAR && dist(p, add(a, mul(d, t))) < NEAR
            };
            let on: Vec<Edge> = self.edges.iter().filter(|e| along(self.p(e.0)) && along(self.p(e.1))).copied().collect();
            for e in on {
                ends.extend([e.0, e.1]);
                let bare = self.faces_at(e).is_empty();
                if bare {
                    self.edges.remove(&e);
                } else if self.level(e) && !self.cap(e, &base, by) {
                    self.erase(e);
                }
            }
        }
        self.straighten(&ends);
    }

    /// Whether an edge bounds what was pushed where it now is: that stays marked, though level with
    /// what is beside it.
    fn cap(&self, e: Edge, base: &Plane, by: f64) -> bool {
        [e.0, e.1].iter().all(|k| (base.off(self.p(*k)) - by).abs() < NEAR)
    }

    // -------------------------------------------------------------------------- moving

    /// Moves points by a rule. Faces that are flat no more are folded; what meets, joins.
    pub(crate) fn shift(&mut self, which: &BTreeSet<u32>, to: &dyn Fn(V3) -> V3) {
        for k in which {
            if let Some(p) = self.points.get_mut(*k as usize) {
                *p = to(*p);
            }
        }
        self.meet(which);
        let bent: Vec<u32> = self
            .faces
            .iter()
            .filter(|(id, f)| {
                f.rings.iter().flatten().any(|k| which.contains(k))
                    && self.plane(**id).is_none_or(|p| !f.rings.iter().flatten().all(|k| p.has(self.p(*k))))
            })
            .map(|(k, _)| *k)
            .collect();
        for id in bent {
            self.fold(id, which);
        }
        for k in which {
            if self.edges.iter().any(|e| e.0 == *k || e.1 == *k) {
                self.part_at(*k);
            }
        }
    }

    /// Makes points at one place one.
    fn meet(&mut self, which: &BTreeSet<u32>) {
        let used = self.used();
        let mut to: BTreeMap<u32, u32> = BTreeMap::new();
        for k in which.iter().filter(|k| used.contains(k)) {
            let p = self.p(*k);
            if let Some(o) = used.iter().find(|o| *o != k && !to.contains_key(o) && dist(self.p(**o), p) < NEAR) {
                to.insert(*k, *o);
            }
        }
        if to.is_empty() {
            return;
        }
        let new = |k: u32| to.get(&k).copied().unwrap_or(k);
        self.edges = self.edges.iter().map(|e| edge(new(e.0), new(e.1))).filter(|e| e.0 != e.1).collect();
        let mut seen: BTreeSet<BTreeSet<Edge>> = BTreeSet::new();
        self.faces.retain(|_, f| {
            for r in &mut f.rings {
                r.iter_mut().for_each(|k| *k = new(*k));
                r.dedup();
                if r.len() > 1 && r.first() == r.last() {
                    r.pop();
                }
            }
            if f.rings.first().is_none_or(|r| r.len() < 3) {
                return false;
            }
            f.rings.retain(|r| r.len() > 2);
            seen.insert(f.rings.iter().flat_map(|r| ring_edges(r)).collect())
        });
    }

    /// Cuts a face that isn't flat into flat ones: what stayed and what moved (`which`) part along
    /// the line between them, and what isn't flat even so is cut into triangles.
    fn fold(&mut self, id: u32, which: &BTreeSet<u32>) {
        let Some(f) = self.faces.remove(&id) else { return };
        let paint = f.paint;
        let r = f.rings[0].clone();
        let n = r.len();
        let holes_stay = !f.rings.iter().skip(1).flatten().any(|k| which.contains(k));
        let mut parts: Vec<Vec<Vec<u32>>> = Vec::new();
        let start = (0..n).find(|i| !which.contains(&r[*i]) && which.contains(&r[(i + 1) % n]));
        if let Some(s) = start.filter(|_| holes_stay) {
            let mut stay = Vec::new();
            let mut run = vec![r[s]];
            for i in 1..=n {
                let k = r[(s + i) % n];
                if which.contains(&k) {
                    run.push(k);
                } else {
                    run.push(k);
                    if run.len() > 2 {
                        parts.push(vec![run]);
                    }
                    stay.push(k);
                    run = vec![k];
                }
            }
            if stay.len() > 2 {
                let mut rest = vec![stay];
                rest.extend(f.rings.iter().skip(1).cloned());
                parts.push(rest);
            }
        }
        if parts.is_empty() {
            parts.push(f.rings);
        }
        let mut new = Vec::new();
        for rings in parts {
            let Some(p) = self.ring_plane(&rings[0]) else { continue };
            let all: Vec<u32> = rings.concat();
            let shape: Vec<Vec<V2>> = rings.iter().map(|r| r.iter().map(|k| p.flat(self.p(*k))).collect()).collect();
            let flat = all.iter().all(|k| p.has(self.p(*k)));
            let made: Vec<Vec<Vec<u32>>> =
                if flat { vec![rings] } else { triangles(&shape).into_iter().map(|t| vec![t.map(|k| all[k]).to_vec()]).collect() };
            for f in made {
                for e in f.iter().flat_map(|r| ring_edges(r)) {
                    if self.edges.insert(e) {
                        new.push(e);
                    }
                }
                self.face(f, paint);
            }
        }
        for e in new {
            if self.level(e) {
                self.erase(e);
            }
        }
    }

    /// Copies the edges and faces among some points; the copy's points come back.
    pub(crate) fn copy(&mut self, edges: &BTreeSet<Edge>, faces: &BTreeSet<u32>) -> (BTreeSet<Edge>, BTreeSet<u32>) {
        let mut to = BTreeMap::new();
        let mut new = |s: &mut Solid, k: u32| {
            *to.entry(k).or_insert_with(|| {
                s.points.push(s.p(k));
                s.points.len() as u32 - 1
            })
        };
        let (mut e2, mut f2) = (BTreeSet::new(), BTreeSet::new());
        for e in edges {
            let e = edge(new(self, e.0), new(self, e.1));
            self.edges.insert(e);
            e2.insert(e);
        }
        for id in faces {
            let Some(f) = self.faces.get(id).cloned() else { continue };
            let rings: Vec<Vec<u32>> = f.rings.iter().map(|r| r.iter().map(|k| new(self, *k)).collect()).collect();
            for r in &rings {
                self.edges.extend(ring_edges(r));
            }
            f2.insert(self.face(rings, f.paint));
        }
        (e2, f2)
    }

    /// A face's outer ring drawn in or out from its sides by `by` (inward above nothing).
    pub(crate) fn inset(&self, id: u32, by: f64) -> Option<Vec<V3>> {
        let p = self.plane(id)?;
        let mut r = self.flat(id, &p).into_iter().next()?;
        // Points in a straight side say nothing of its turn.
        let whole = r.clone();
        let n = whole.len();
        let mut k = 0;
        r.retain(|_| {
            k += 1;
            let (a, b, c) = (whole[(k + n - 2) % n], whole[k - 1], whole[k % n]);
            turn(a, b, c).abs() > 1e-9 * ((b[0] - a[0]).hypot(b[1] - a[1]) * (c[0] - b[0]).hypot(c[1] - b[1])).max(1e-9)
        });
        if area(&r) < 0.0 {
            r.reverse();
        }
        let n = r.len();
        if n < 3 {
            return None;
        }
        // Each side moved along its left, which is inside.
        let side = |i: usize| {
            let (a, b) = (r[i], r[(i + 1) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
            ([a[0] - d[1] * by, a[1] + d[0] * by], d)
        };
        let out: Vec<V2> = (0..n)
            .map(|i| {
                let ((a, d), (b, f)) = (side((i + n - 1) % n), side(i));
                let k = d[0] * f[1] - d[1] * f[0];
                let t = ((b[0] - a[0]) * f[1] - (b[1] - a[1]) * f[0]) / k;
                [a[0] + d[0] * t, a[1] + d[1] * t]
            })
            .collect();
        // None where a side would vanish.
        let keeps = (0..n).all(|i| {
            let (a, b, (_, d)) = (out[i], out[(i + 1) % n], side(i));
            (b[0] - a[0]) * d[0] + (b[1] - a[1]) * d[1] > NEAR
        });
        keeps.then(|| out.iter().map(|q| p.up(*q)).collect())
    }

    // -------------------------------------------------------------------------- asking

    /// All that hangs together with a point.
    pub(crate) fn joined(&self, from: u32) -> BTreeSet<u32> {
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for e in &self.edges {
            next.entry(e.0).or_default().push(e.1);
            next.entry(e.1).or_default().push(e.0);
        }
        // A face joins its holes to it.
        for f in self.faces.values().filter(|f| f.rings.len() > 1) {
            for h in &f.rings[1..] {
                next.entry(f.rings[0][0]).or_default().push(h[0]);
                next.entry(h[0]).or_default().push(f.rings[0][0]);
            }
        }
        let mut seen = BTreeSet::from([from]);
        let mut to = vec![from];
        while let Some(k) = to.pop() {
            for q in next.get(&k).into_iter().flatten() {
                if seen.insert(*q) {
                    to.push(*q);
                }
            }
        }
        seen
    }

    /// The room some faces close in, in cubic metres, or would with a flat lid (a pit); none when
    /// they leave it open.
    pub(crate) fn volume(&self, of: &BTreeSet<u32>) -> Option<f64> {
        self.closed(of).or_else(|| {
            let mut s = Solid { points: self.points.clone(), next: self.next, ..Solid::default() };
            s.faces = of.iter().filter_map(|k| Some((*k, self.faces.get(k)?.clone()))).collect();
            s.edges = s.faces.values().flat_map(|f| &f.rings).flat_map(|r| ring_edges(r)).collect();
            let rim: BTreeSet<Edge> = s.edges.iter().filter(|e| s.faces_at(**e).len() == 1).copied().collect();
            let mut at = rim.iter().flat_map(|e| [e.0, e.1]).map(|k| s.p(k));
            let (a, b) = (at.next()?, at.next()?);
            let c = at.max_by(|p, q| len(cross(sub(b, a), sub(*p, a))).total_cmp(&len(cross(sub(b, a), sub(*q, a)))))?;
            let lid = Plane::new(a, cross(sub(b, a), sub(c, a)));
            if len(lid.n) < 0.5 || !rim.iter().all(|e| lid.has(s.p(e.0)) && lid.has(s.p(e.1))) {
                return None;
            }
            s.settle(&lid, &Rule::Drawn(&rim));
            s.closed(&s.faces.keys().copied().collect())
        })
    }

    fn closed(&self, of: &BTreeSet<u32>) -> Option<f64> {
        let mut at: BTreeMap<Edge, usize> = BTreeMap::new();
        for r in of.iter().filter_map(|k| self.faces.get(k)).flat_map(|f| &f.rings) {
            for e in ring_edges(r) {
                *at.entry(e).or_default() += 1;
            }
        }
        if at.is_empty() || at.values().any(|n| n % 2 == 1) {
            return None;
        }
        let mut part = Solid { points: self.points.clone(), ..Solid::default() };
        part.faces = of.iter().filter_map(|k| Some((*k, self.faces.get(k)?.clone()))).collect();
        let mut sum = 0.0;
        for id in of {
            let p = part.plane(*id)?;
            let q = p.up(inside(&part.flat(*id, &p))?);
            // Its normal turned outward.
            let out = if part.holds(add(q, mul(p.n, 1e-3))) { -1.0 } else { 1.0 };
            sum += out * dot(p.at, p.n) * part.area(*id) / 3.0;
        }
        Some(sum.abs())
    }

    /// Faces of triangles: those beside each other in one plane and of one paint are one face.
    pub(crate) fn from_triangles(points: &[V3], tris: &[[u32; 3]], paints: &[u32]) -> Solid {
        let mut s = Solid::default();
        let mut at: std::collections::HashMap<[i64; 3], u32> = std::collections::HashMap::new();
        let mut of = Vec::with_capacity(points.len());
        for p in points {
            let k = *at.entry(p.map(|v| (v / NEAR / 2.0).round() as i64)).or_insert_with(|| {
                s.points.push(*p);
                s.points.len() as u32 - 1
            });
            of.push(k);
        }
        let paint = |k: usize| paints.get(k).copied().unwrap_or(0);
        let tris: Vec<([u32; 3], u32, Plane)> = tris
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let t = [of.get(t[0] as usize)?, of.get(t[1] as usize)?, of.get(t[2] as usize)?].map(|k| *k);
                (t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).then_some(())?;
                Some((t, paint(i), s.ring_plane(&t)?))
            })
            .collect();
        let mut beside: BTreeMap<Edge, Vec<usize>> = BTreeMap::new();
        for (i, (t, _, _)) in tris.iter().enumerate() {
            for e in ring_edges(t) {
                beside.entry(e).or_default().push(i);
            }
        }
        let mut seen = vec![false; tris.len()];
        for start in 0..tris.len() {
            if std::mem::replace(&mut seen[start], true) {
                continue;
            }
            let (_, c, plane) = &tris[start];
            let (mut group, mut next) = (vec![start], vec![start]);
            while let Some(i) = next.pop() {
                for e in ring_edges(&tris[i].0) {
                    let Some(j) = beside[&e].iter().copied().find(|j| *j != i).filter(|_| beside[&e].len() == 2) else { continue };
                    let (t, d, q) = &tris[j];
                    let flat = len(cross(plane.n, q.n)) < 2e-3 && t.iter().all(|k| plane.off(s.p(*k)).abs() < NEAR * 4.0);
                    if !seen[j] && d == c && flat {
                        seen[j] = true;
                        group.push(j);
                        next.push(j);
                    }
                }
            }
            for f in s.outline(&group.iter().map(|k| tris[*k].0).collect::<Vec<_>>(), plane) {
                for e in f.iter().flat_map(|r| ring_edges(r)) {
                    s.edges.insert(e);
                }
                s.face(f, *c);
            }
        }
        s
    }

    /// The rings around some triangles of a plane; the triangles themselves where those aren't plain.
    fn outline(&self, tris: &[[u32; 3]], plane: &Plane) -> Vec<Vec<Vec<u32>>> {
        let alone = || tris.iter().map(|t| vec![t.to_vec()]).collect();
        let mut times: BTreeMap<Edge, usize> = BTreeMap::new();
        for e in tris.iter().flat_map(|t| ring_edges(t).collect::<Vec<_>>()) {
            *times.entry(e).or_default() += 1;
        }
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (e, _) in times.iter().filter(|t| *t.1 == 1) {
            next.entry(e.0).or_default().push(e.1);
            next.entry(e.1).or_default().push(e.0);
        }
        if next.is_empty() || next.values().any(|n| n.len() != 2) {
            return alone();
        }
        let mut rings: Vec<(Vec<u32>, f64)> = Vec::new();
        while let Some(start) = next.keys().next().copied() {
            let (mut ring, mut from, mut k) = (Vec::new(), None, start);
            while let Some(to) = next.remove(&k) {
                ring.push(k);
                let on = if Some(to[0]) == from { to[1] } else { to[0] };
                (from, k) = (Some(k), on);
            }
            let flat: Vec<V2> = ring.iter().map(|k| plane.flat(self.p(*k))).collect();
            rings.push((ring, area(&flat).abs()));
        }
        // One piece has one outer ring, the widest; the others are its holes.
        rings.sort_by(|a, b| b.1.total_cmp(&a.1));
        vec![rings.into_iter().map(|r| r.0).collect()]
    }

    /// Another's points, edges and faces put beside its own, not joined to them. Where its points
    /// and its faces begin comes back.
    pub(crate) fn append(&mut self, o: &Solid) -> (u32, u32) {
        let (p, f) = (self.points.len() as u32, self.next);
        self.points.extend_from_slice(&o.points);
        self.edges.extend(o.edges.iter().map(|e| (e.0 + p, e.1 + p)));
        for (id, g) in &o.faces {
            let rings = g.rings.iter().map(|r| r.iter().map(|k| k + p).collect()).collect();
            self.faces.insert(f + id, Face { rings, paint: g.paint });
        }
        self.next = f + o.next;
        (p, f)
    }

    /// Another put in and joined where it touches.
    pub(crate) fn join(&mut self, o: &Solid) {
        let (p, _) = self.append(o);
        let new: BTreeSet<u32> = (p..self.points.len() as u32).collect();
        self.shift(&new, &|p| p);
    }

    /// All of it moved by a rule that keeps flat what is flat.
    pub(crate) fn placed(&self, to: &dyn Fn(V3) -> V3) -> Solid {
        Solid { points: self.points.iter().map(|p| to(*p)).collect(), ..self.clone() }
    }

    /// Some edges and faces taken out, as a model of their own. What others still need stays too.
    pub(crate) fn take_out(&mut self, edges: &BTreeSet<Edge>, faces: &BTreeSet<u32>) -> Solid {
        let mut out = Solid { points: self.points.clone(), next: self.next, ..Solid::default() };
        for id in faces {
            if let Some(f) = self.faces.remove(id) {
                out.edges.extend(f.rings.iter().flat_map(|r| ring_edges(r)));
                out.faces.insert(*id, f);
            }
        }
        out.edges.extend(edges.iter().filter(|e| self.edges.contains(e)));
        let bare: Vec<Edge> = out.edges.iter().filter(|e| self.faces_at(**e).is_empty()).copied().collect();
        for e in bare {
            self.edges.remove(&e);
        }
        out.tidy()
    }

    /// The rims of what is dug into level ground: the loops at its height with only sides below.
    pub(crate) fn pits(&self) -> Vec<Vec<V3>> {
        let mut at: BTreeMap<Edge, (usize, bool)> = BTreeMap::new();
        for f in self.faces.values() {
            let below = f.rings.iter().flatten().all(|k| self.p(*k)[2] < NEAR) && f.rings[0].iter().any(|k| self.p(*k)[2] < -NEAR);
            for e in f.rings.iter().flat_map(|r| ring_edges(r)) {
                let q = at.entry(e).or_insert((0, true));
                *q = (q.0 + 1, q.1 && below);
            }
        }
        let level = |k: u32| self.p(k)[2].abs() < NEAR;
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (e, _) in at.iter().filter(|(e, q)| **q == (1, true) && level(e.0) && level(e.1)) {
            next.entry(e.0).or_default().push(e.1);
            next.entry(e.1).or_default().push(e.0);
        }
        let mut out = Vec::new();
        while let Some(start) = next.keys().next().copied() {
            let (mut ring, mut k) = (Vec::new(), start);
            while let Some(to) = next.get_mut(&k).and_then(Vec::pop) {
                ring.push(self.p(k));
                if let Some(back) = next.get_mut(&to) {
                    back.retain(|q| *q != k);
                }
                k = to;
            }
            next.retain(|_, to| !to.is_empty());
            if k == start && ring.len() > 2 {
                out.push(ring);
            } else if ring.is_empty() {
                next.remove(&start);
            }
        }
        out
    }

    /// The box around some points.
    pub(crate) fn bounds(&self, of: &BTreeSet<u32>) -> Option<[V3; 2]> {
        of.iter().map(|k| self.p(*k)).fold(None, |b, p| {
            let [lo, hi] = b.unwrap_or([p, p]);
            Some([[0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))])
        })
    }
}

/// Whether no other face shares a side of this one.
fn rings_alone(s: &Solid, id: u32) -> bool {
    s.faces.get(&id).is_some_and(|f| f.rings.iter().flat_map(|r| ring_edges(r)).all(|e| s.faces_at(e).len() == 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> [V3; 4] {
        [[x, y, 0.0], [x + w, y, 0.0], [x + w, y + h, 0.0], [x, y + h, 0.0]]
    }

    /// The face through a place, facing along `n`.
    fn at(s: &Solid, p: V3, n: V3) -> u32 {
        let hit = |id: &u32| {
            let q = s.plane(*id).unwrap();
            q.has(p) && dot(q.n, n).abs() > 0.99 && within(&s.flat(*id, &q), q.flat(p))
        };
        *s.faces.keys().find(|k| hit(k)).unwrap_or_else(|| panic!("no face at {p:?}: {s:?}"))
    }

    fn count(s: &Solid) -> (usize, usize, usize) {
        (s.used().len(), s.edges.len(), s.faces.len())
    }

    fn whole(s: &Solid) -> f64 {
        s.volume(&s.faces.keys().copied().collect()).unwrap_or_else(|| panic!("open: {s:?}"))
    }

    /// Pulls the face at a place along `n`, by metres that way.
    fn pull(s: &mut Solid, p: V3, n: V3, by: f64) {
        let id = at(s, p, n);
        let way = dot(s.plane(id).unwrap().n, n).signum();
        s.push(id, by * way);
    }

    const X: V3 = [1.0, 0.0, 0.0];
    const Y: V3 = [0.0, 1.0, 0.0];
    const Z: V3 = [0.0, 0.0, 1.0];

    fn cube(w: f64, d: f64, h: f64) -> Solid {
        let mut s = Solid::default();
        s.draw_ring(&rect(0.0, 0.0, w, d));
        assert_eq!(count(&s), (4, 4, 1));
        pull(&mut s, [w / 2.0 + 0.1, d / 2.0, 0.0], Z, h);
        s
    }

    #[test]
    fn a_box_is_pulled_up_grown_and_shrunk() {
        let mut s = cube(10.0, 6.0, 3.0);
        assert_eq!(count(&s), (8, 12, 6));
        assert!((whole(&s) - 180.0).abs() < 1e-6);
        // Its top again: the walls stretch, with no line left where it was.
        pull(&mut s, [5.1, 3.0, 3.0], Z, 1.5);
        assert_eq!(count(&s), (8, 12, 6));
        assert!((whole(&s) - 270.0).abs() < 1e-6);
        pull(&mut s, [10.0, 3.1, 2.0], X, -4.0);
        assert_eq!(count(&s), (8, 12, 6));
        assert!((whole(&s) - 6.0 * 6.0 * 4.5).abs() < 1e-6);
    }

    #[test]
    fn a_window_is_cut_through_a_wall() {
        let mut s = cube(10.0, 6.0, 3.0);
        // A room within it, cut from the top, leaves walls of 0.2.
        s.draw_ring(&[[0.2, 0.2, 3.0], [9.8, 0.2, 3.0], [9.8, 5.8, 3.0], [0.2, 5.8, 3.0]]);
        assert_eq!(s.faces.len(), 7);
        pull(&mut s, [5.1, 3.0, 3.0], Z, -2.8);
        let hollow = 180.0 - 9.6 * 5.6 * 2.8;
        assert_eq!(s.faces.len(), 11);
        assert!((whole(&s) - hollow).abs() < 1e-6);
        // The window: into the wall, then all the way.
        let window = [[2.0, 0.0, 1.0], [4.0, 0.0, 1.0], [4.0, 0.0, 2.0], [2.0, 0.0, 2.0]];
        s.draw_ring(&window);
        pull(&mut s, [3.1, 0.0, 1.5], Y, 0.1);
        assert!((whole(&s) - (hollow - 0.2)).abs() < 1e-6);
        pull(&mut s, [3.1, 0.1, 1.5], Y, 0.1);
        assert!((whole(&s) - (hollow - 0.4)).abs() < 1e-6);
        // Four sides to it, and a hole in each face of the wall.
        assert_eq!(s.faces.len(), 15);
        assert_eq!(s.faces.values().filter(|f| f.rings.len() == 2).count(), 3);
        // A door from the ground up is a notch, not a hole.
        s.draw_ring(&[[6.0, 0.0, 0.2], [7.0, 0.0, 0.2], [7.0, 0.0, 2.2], [6.0, 0.0, 2.2]]);
        pull(&mut s, [6.6, 0.0, 1.0], Y, 0.2);
        assert!((whole(&s) - (hollow - 0.4 - 0.4)).abs() < 1e-6);
    }

    #[test]
    fn a_ridge_raised_is_a_roof() {
        let mut s = cube(10.0, 6.0, 3.0);
        s.draw(&[[[0.0, 3.0, 3.0], [10.0, 3.0, 3.0]]]);
        assert_eq!(s.faces.len(), 7);
        let ridge: BTreeSet<u32> = s.used().into_iter().filter(|k| (s.p(*k)[1] - 3.0).abs() < 1e-9).collect();
        assert_eq!(ridge.len(), 2);
        s.shift(&ridge, &|p| add(p, [0.0, 0.0, 2.0]));
        // Two slopes, and gables of five sides.
        assert_eq!(count(&s), (10, 15, 7));
        assert!((whole(&s) - (180.0 + 60.0)).abs() < 1e-6);
        // One end drawn in: the gable folds into a wall and a slope.
        let end: BTreeSet<u32> = ridge.iter().copied().filter(|k| s.p(*k)[0] > 9.0).collect();
        s.shift(&end, &|p| add(p, [-3.0, 0.0, 0.0]));
        assert_eq!(count(&s), (10, 16, 8));
        assert!((whole(&s) - 234.0).abs() < 1e-6);
    }

    #[test]
    fn lines_part_and_join_faces() {
        let mut s = Solid::default();
        // Four lines, one after another, close a face.
        let r = rect(0.0, 0.0, 4.0, 4.0);
        for i in 0..4 {
            s.draw(&[[r[i], r[(i + 1) % 4]]]);
        }
        assert_eq!(s.faces.len(), 1);
        // Two that cross make four of it; one taken away, and two are one again.
        s.draw(&[[[2.0, 0.0, 0.0], [2.0, 4.0, 0.0]], [[0.0, 2.0, 0.0], [4.0, 2.0, 0.0]]]);
        assert_eq!(count(&s), (9, 12, 4));
        let between = |s: &Solid, a: V3, b: V3| {
            let k = |p: V3| s.points.iter().position(|q| dist(*q, p) < NEAR).unwrap() as u32;
            edge(k(a), k(b))
        };
        let e = between(&s, [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]);
        s.erase(e);
        assert_eq!(count(&s), (8, 10, 3));
        // A line that ends in the open parts nothing, and an outer edge takes its face along.
        s.draw(&[[[1.0, 1.0, 0.0], [1.0, 1.5, 0.0]]]);
        assert_eq!(s.faces.len(), 3);
        let e = between(&s, [0.0, 0.0, 0.0], [4.0, 0.0, 0.0]);
        s.erase(e);
        assert_eq!(s.faces.len(), 2);
    }

    #[test]
    fn a_column_stands_on_a_slab_and_a_pond_is_dug() {
        let mut s = cube(10.0, 10.0, 1.0);
        let ring: Vec<V3> = (0..24).map(|k| k as f64 * std::f64::consts::TAU / 24.0).map(|a| [5.0 + a.cos(), 5.0 + a.sin(), 1.0]).collect();
        s.draw_ring(&ring);
        pull(&mut s, [5.0, 5.0, 1.0], Z, 3.0);
        assert_eq!(s.faces.len(), 6 + 24 + 1);
        let round = 12.0 * (std::f64::consts::TAU / 24.0).sin();
        assert!((whole(&s) - (100.0 + 3.0 * round)).abs() < 1e-6);
        // Pushed back down, and through the slab.
        pull(&mut s, [5.0, 5.0, 4.0], Z, -3.0);
        pull(&mut s, [5.0, 5.0, 1.0], Z, -1.0);
        assert!((whole(&s) - (100.0 - round)).abs() < 1e-6);

        let mut g = Solid::default();
        g.draw_ring(&rect(0.0, 0.0, 30.0, 30.0));
        g.draw_ring(&rect(5.0, 5.0, 10.0, 10.0));
        pull(&mut g, [10.1, 10.0, 0.0], Z, -2.0);
        // Open above: the ground about it, four sides and a floor.
        assert_eq!(g.faces.len(), 6);
        // Two plots that share a side, pulled up one after the other, are one closed whole.
        let mut g = Solid::default();
        g.draw_ring(&rect(0.0, 0.0, 5.0, 5.0));
        g.draw_ring(&rect(5.0, 0.0, 5.0, 5.0));
        pull(&mut g, [2.6, 2.5, 0.0], Z, 3.0);
        pull(&mut g, [7.6, 2.5, 0.0], Z, 4.0);
        assert!((whole(&g) - 175.0).abs() < 1e-6);
    }

    #[test]
    fn copies_insets_and_kept_models() {
        let mut s = cube(4.0, 4.0, 3.0);
        let (e, f) = (s.edges.clone(), s.faces.keys().copied().collect());
        let (e2, f2) = s.copy(&e, &f);
        let pts: BTreeSet<u32> = e2.iter().flat_map(|e| [e.0, e.1]).collect();
        s.shift(&pts, &|p| add(p, [6.0, 0.0, 0.0]));
        assert_eq!((count(&s), f2.len()), ((16, 24, 12), 6));
        assert_eq!(s.joined(0).len(), 8);
        let top = at(&s, [2.1, 2.0, 3.0], Z);
        let r = s.inset(top, 0.5).unwrap();
        s.draw_ring(&r);
        assert!((s.area(at(&s, [2.1, 2.0, 3.0], Z)) - 9.0).abs() < 1e-9);
        assert!(s.inset(top, 2.5).is_none());
        // Kept and read back, less the points let go.
        s.erase(*s.edges.iter().next().unwrap());
        let t = s.tidy();
        assert_eq!(count(&t), count(&s));
        assert_eq!(serde_json::from_str::<Solid>(&serde_json::to_string(&t).unwrap()).unwrap(), t);
    }
}
