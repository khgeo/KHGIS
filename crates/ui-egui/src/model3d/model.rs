//! A model: its own faces and edges, and parts standing in it. Parts of one design share it, so
//! that a window changed is changed wherever it stands.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::detail::{Look, Seen};
use super::solid::{Solid, V3, add, mul, sub};
use super::tools::{Act, Picked};

/// Where a design stands: its three directions and its zero, in the model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Place {
    pub x: V3,
    pub y: V3,
    pub z: V3,
    pub at: V3,
}

impl Place {
    pub(crate) fn shift(at: V3) -> Place {
        Place { x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0], at }
    }
    pub(crate) fn to(&self, p: V3) -> V3 {
        add(self.at, add(mul(self.x, p[0]), add(mul(self.y, p[1]), mul(self.z, p[2]))))
    }
    /// Another place as it is within this one.
    pub(crate) fn over(&self, p: &Place) -> Place {
        let way = |d: V3| sub(self.to(d), self.at);
        Place { x: way(p.x), y: way(p.y), z: way(p.z), at: self.to(p.at) }
    }
    /// It moved by a rule that keeps straight what is straight.
    fn then(&self, f: &dyn Fn(V3) -> V3) -> Place {
        let at = f(self.at);
        let way = |d: V3| sub(f(add(self.at, d)), at);
        Place { x: way(self.x), y: way(self.y), z: way(self.z), at }
    }
    /// A place in the model as the design has it; none when it is squashed flat.
    fn back(&self) -> Option<impl Fn(V3) -> V3 + use<>> {
        let c = |a: V3, b: V3| super::solid::cross(a, b);
        let (x, y, z, at) = (self.x, self.y, self.z, self.at);
        let k = super::solid::dot(x, c(y, z));
        (k.abs() > 1e-9).then(|| {
            let rows = [mul(c(y, z), 1.0 / k), mul(c(z, x), 1.0 / k), mul(c(x, y), 1.0 / k)];
            move |p: V3| {
                let d = sub(p, at);
                rows.map(|r| super::solid::dot(r, d))
            }
        })
    }
    fn sound(&self) -> bool {
        [self.x, self.y, self.z, self.at].iter().flatten().all(|v| v.is_finite() && v.abs() < 1e7)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Part {
    pub of: u32,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Design {
    pub name: String,
    pub solid: Solid,
    /// What stands in it with pictures on, finer than faces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<Look>,
}

/// A view to come back to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct View {
    pub name: String,
    pub target: V3,
    pub round: f64,
    pub above: f64,
    pub far: f64,
    #[serde(default)]
    pub flat: bool,
    #[serde(default)]
    pub sun: Option<Hour>,
    #[serde(default)]
    pub cut: Option<Cut>,
}

/// The sun's day of the year and hour (local time).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Hour {
    pub day: u32,
    pub hour: f64,
}

/// A section across an axis (0 east, 1 north, 2 up), at a place along it, seen from the far side
/// or the near.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Cut {
    pub axis: usize,
    pub at: f64,
    #[serde(default)]
    pub turned: bool,
}

impl Cut {
    /// The way of what is taken away, and how far along it the cut is.
    pub(crate) fn plane(&self) -> (V3, f64) {
        let k = if self.turned { -1.0 } else { 1.0 };
        let mut n = [0.0; 3];
        n[self.axis.min(2)] = k;
        (n, k * self.at)
    }
}

/// The ground asked for under a model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Land {
    /// Metres from the middle to its sides.
    pub half: f64,
    /// With its heights, not level.
    #[serde(default)]
    pub high: bool,
    /// With the model's own picture of it, by its number; none: the satellite's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<u32>,
}

/// A picture of the ground taken from the map: a square about a place, north up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Photo {
    pub at: [f64; 2],
    pub half: f64,
    /// A JPEG file, in base64.
    pub file: std::sync::Arc<str>,
}

impl Photo {
    pub(crate) fn number(&self) -> u32 {
        self.file.bytes().step_by(7).fold(self.file.len() as u32, |a, b| a.rotate_left(5) ^ u32::from(b)).wrapping_mul(0x9e37_79b1)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Model {
    pub name: String,
    /// The longitude and latitude its zero stands at.
    pub origin: Option<[f64; 2]>,
    pub solid: Solid,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub designs: BTreeMap<u32, Design>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<View>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub land: Option<Land>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo: Option<Photo>,
}

/// A model with all that stands in it as one: first what is worked on, its numbers its own, then
/// the rest.
#[derive(Clone, Debug, Default)]
pub(crate) struct World {
    pub solid: Solid,
    /// What is worked on, alone.
    pub own: Solid,
    /// The first point and the first face of each other thing, and which part it is (none: the
    /// model's own faces, while a part is worked on).
    pub from: Vec<(u32, u32, Option<usize>)>,
    /// What stands in it that isn't faces.
    pub looks: Vec<Seen>,
}

impl World {
    /// Whose a face is: none when it is what is worked on.
    pub(crate) fn face_of(&self, id: u32) -> Option<Option<usize>> {
        self.from.iter().rev().find(|f| id >= f.1).map(|f| f.2)
    }
    pub(crate) fn point_of(&self, k: u32) -> Option<Option<usize>> {
        self.from.iter().rev().find(|f| k >= f.0).map(|f| f.2)
    }
    /// A face's number in its own design.
    pub(crate) fn inner(&self, id: u32) -> u32 {
        id - self.from.iter().rev().find(|f| id >= f.1).map_or(0, |f| f.1)
    }
    /// The box all of it fills.
    pub(crate) fn bounds(&self) -> Option<[V3; 2]> {
        around(self.solid.bounds(&self.solid.used()), self.looks.iter())
    }
    /// The box what is picked fills.
    pub(crate) fn bounds_of(&self, of: &Picked) -> Option<[V3; 2]> {
        let mut points = of.points(&self.own);
        points.extend(self.edges_of(&of.parts).into_iter().flat_map(|e| [e.0, e.1]));
        around(self.solid.bounds(&points), self.looks.iter().filter(|l| l.part.is_some_and(|p| of.parts.contains(&p))))
    }
    /// The faces and edges of some parts.
    pub(crate) fn edges_of(&self, parts: &BTreeSet<usize>) -> BTreeSet<(u32, u32)> {
        let mine = |k: u32| matches!(self.point_of(k), Some(Some(p)) if parts.contains(&p));
        if parts.is_empty() { BTreeSet::new() } else { self.solid.edges.iter().filter(|e| mine(e.0)).copied().collect() }
    }
}

fn around<'a>(b: Option<[V3; 2]>, looks: impl Iterator<Item = &'a Seen>) -> Option<[V3; 2]> {
    looks.flat_map(Seen::corners).fold(b, |b, p| {
        let [lo, hi] = b.unwrap_or([p, p]);
        Some([[0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))])
    })
}

impl Model {
    pub(crate) fn faces(&self) -> usize {
        self.solid.faces.len() + self.parts.iter().filter_map(|p| self.designs.get(&p.of)).map(|d| d.solid.faces.len()).sum::<usize>()
    }

    /// Without what nothing uses, and safe to work with, whatever a file held.
    pub(crate) fn tidy(&self) -> Model {
        let mut out = Model { solid: self.solid.tidy(), ..self.clone() };
        out.parts.retain(|p| self.designs.contains_key(&p.of) && p.place.sound());
        out.designs = self
            .designs
            .iter()
            .filter(|(k, _)| out.parts.iter().any(|p| p.of == **k))
            .map(|(k, d)| {
                let looks = d.looks.iter().filter(|l| l.detail.is_some() && l.place.sound()).cloned().collect();
                (*k, Design { solid: d.solid.tidy(), name: d.name.clone(), looks })
            })
            .collect();
        // (What was all pictures that are lost is nothing now.)
        let bare: Vec<u32> = self.designs.iter().filter(|d| !d.1.looks.is_empty()).map(|d| *d.0).collect();
        out.designs.retain(|k, d| !bare.contains(k) || !d.looks.is_empty() || !d.solid.faces.is_empty());
        let has = &out.designs;
        out.parts.retain(|p| has.contains_key(&p.of));
        out.views.retain(|v| v.target.iter().chain([&v.round, &v.above, &v.far]).all(|v| v.is_finite()) && v.far > 0.0);
        out.land = self.land.filter(|l| l.half.is_finite() && (1.0..=5000.0).contains(&l.half));
        if out.photo.is_none() {
            out.land.iter_mut().for_each(|l| l.own = None);
        }
        out.origin = self.origin.filter(|o| o.iter().all(|v| v.is_finite()) && o[0].abs() <= 180.0 && o[1].abs() < 85.0);
        out
    }

    /// The part worked on, or the model's own faces, as they stand in the model.
    fn active(&self, within: Option<usize>) -> Solid {
        match within.and_then(|k| self.parts.get(k)) {
            Some(p) => self.designs.get(&p.of).map(|d| d.solid.placed(&|q| p.place.to(q))).unwrap_or_default(),
            None => self.solid.clone(),
        }
    }

    pub(crate) fn world(&self, within: Option<usize>) -> World {
        let own = self.active(within);
        let mut w = World { solid: own.clone(), own, ..World::default() };
        for (k, p) in self.parts.iter().enumerate() {
            for l in self.designs.get(&p.of).into_iter().flat_map(|d| &d.looks) {
                if let Some(detail) = l.detail.clone() {
                    let part = (Some(k) != within).then_some(k);
                    w.looks.push(Seen { part, detail, place: p.place.over(&l.place), repaint: l.repaint.clone() });
                }
            }
        }
        if within.is_some() {
            let (p, f) = w.solid.append(&self.solid);
            w.from.push((p, f, None));
        }
        for (k, p) in self.parts.iter().enumerate().filter(|(k, _)| Some(*k) != within) {
            if let Some(d) = self.designs.get(&p.of) {
                let (a, b) = w.solid.append(&d.solid.placed(&|q| p.place.to(q)));
                w.from.push((a, b, Some(k)));
            }
        }
        w
    }

    /// Changes what is worked on; wherever else its design stands, that changes too.
    pub(crate) fn change(&mut self, within: Option<usize>, f: impl FnOnce(&mut Solid)) {
        let Some(p) = within.and_then(|k| self.parts.get(k)).cloned() else { return f(&mut self.solid) };
        let mut s = self.active(within);
        f(&mut s);
        if let (Some(back), Some(d)) = (p.place.back(), self.designs.get_mut(&p.of)) {
            d.solid = s.placed(&back);
        }
    }

    fn design(&mut self, name: &str, solid: Solid) -> u32 {
        // The same thing again is the same design.
        if let Some((k, _)) = self.designs.iter().find(|(_, d)| d.name == name && d.solid == solid && d.looks.is_empty()) {
            return *k;
        }
        let k = self.designs.keys().next_back().map_or(0, |k| k + 1);
        self.designs.insert(k, Design { name: name.into(), solid, looks: Vec::new() });
        k
    }

    /// Stands a design in the model; its number among the parts comes back.
    pub(crate) fn stand(&mut self, name: &str, solid: Solid, place: Place) -> usize {
        let of = self.design(name, solid);
        self.parts.push(Part { of, place });
        self.parts.len() - 1
    }

    /// Takes another model's parts in, where they stand; their numbers here come back.
    pub(crate) fn take_in(&mut self, more: Model) -> BTreeSet<usize> {
        let from = self.designs.keys().next_back().map_or(0, |k| k + 1);
        let first = self.parts.len();
        self.designs.extend(more.designs.into_iter().map(|(k, d)| (from + k, d)));
        self.parts.extend(more.parts.into_iter().map(|p| Part { of: from + p.of, ..p }));
        (first..self.parts.len()).collect()
    }

    /// Makes what is picked a part of its own; parts picked with it are taken into it.
    pub(crate) fn group(&mut self, of: &Picked, name: &str) -> Option<usize> {
        if of.is_empty() {
            return None;
        }
        let mut s = self.solid.take_out(&of.edges, &of.faces);
        let mut looks = Vec::new();
        for k in of.parts.iter().rev() {
            if *k >= self.parts.len() {
                continue;
            }
            let p = self.parts.remove(*k);
            if let Some(d) = self.designs.get(&p.of) {
                s.append(&d.solid.placed(&|q| p.place.to(q)));
                looks.extend(d.looks.iter().map(|l| Look { place: p.place.over(&l.place), ..l.clone() }));
            }
        }
        let s = s.tidy();
        let seen = |l: &Look| Some(Seen { part: None, detail: l.detail.clone()?, place: l.place, repaint: BTreeMap::new() });
        let seen: Vec<Seen> = looks.iter().filter_map(seen).collect();
        let [lo, hi] = around(s.bounds(&s.used()), seen.iter())?;
        let at = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]];
        let solid = s.placed(&|p| sub(p, at));
        if looks.is_empty() {
            return Some(self.stand(name, solid, Place::shift(at)));
        }
        looks.iter_mut().for_each(|l| l.place.at = sub(l.place.at, at));
        let k = self.designs.keys().next_back().map_or(0, |k| k + 1);
        self.designs.insert(k, Design { name: name.into(), solid, looks });
        self.parts.push(Part { of: k, place: Place::shift(at) });
        Some(self.parts.len() - 1)
    }

    /// Joins parts to the model's own faces again; those come back.
    pub(crate) fn explode(&mut self, parts: &BTreeSet<usize>) -> Picked {
        let mut out = Picked::default();
        for k in parts.iter().rev() {
            if *k >= self.parts.len() {
                continue;
            }
            // One look alone can't be less than it is.
            if self.parts.get(*k).and_then(|p| self.designs.get(&p.of)).is_some_and(|d| d.solid.faces.is_empty() && d.looks.len() == 1) {
                out.parts.insert(*k);
                continue;
            }
            let p = self.parts.remove(*k);
            out.parts = out.parts.iter().map(|q| if q > k { q - 1 } else { *q }).collect();
            if let Some(d) = self.designs.get(&p.of).cloned() {
                for (i, l) in d.looks.iter().enumerate() {
                    let of = self.designs.keys().next_back().map_or(0, |k| k + 1);
                    let look = Look { place: Place::shift([0.0; 3]), ..l.clone() };
                    self.designs.insert(of, Design { name: format!("{} {}", d.name, i + 1), solid: Solid::default(), looks: vec![look] });
                    self.parts.push(Part { of, place: p.place.over(&l.place) });
                    out.parts.insert(self.parts.len() - 1);
                }
                let from = self.solid.next;
                self.solid.join(&d.solid.placed(&|q| p.place.to(q)));
                out.faces.extend(self.solid.faces.range(from..).map(|f| *f.0));
            }
        }
        out
    }

    /// Gives parts a design of their own, so that others of theirs don't change with them.
    pub(crate) fn part_ways(&mut self, parts: &BTreeSet<usize>) {
        let Some(of) = parts.first().and_then(|k| self.parts.get(*k)).map(|p| p.of) else { return };
        let Some(d) = self.designs.get(&of).cloned() else { return };
        let new = self.designs.keys().next_back().map_or(0, |k| k + 1);
        self.designs.insert(new, Design { name: format!("{} *", d.name), ..d });
        for k in parts {
            if let Some(p) = self.parts.get_mut(*k).filter(|p| p.of == of) {
                p.of = new;
            }
        }
    }

    /// Does an act: on the faces and edges worked on, and on the parts picked for it.
    pub(crate) fn act(&mut self, within: Option<usize>, a: &Act) {
        if let Act::Build { what, .. } = a {
            return super::build::build(self, within, what);
        }
        let (of, copy, times) = match a {
            Act::Move { of, copy, times, .. } | Act::Rotate { of, copy, times, .. } => (of, *copy, *times),
            Act::Scale { of, .. } => (of, false, 1),
            _ => return self.change(within, |s| a.apply(s)),
        };
        if !of.edges.is_empty() || !of.faces.is_empty() {
            self.change(within, |s| a.apply(s));
        }
        for k in &of.parts {
            let Some(p) = self.parts.get(*k).cloned() else { continue };
            if copy {
                for n in 1..=times {
                    let place = p.place.then(&|q| a.moved(q, n as f64));
                    self.parts.push(Part { of: p.of, place });
                }
            } else {
                self.parts[*k].place = p.place.then(&|q| a.moved(q, 1.0));
            }
        }
    }

    /// Takes away what is picked.
    pub(crate) fn remove(&mut self, within: Option<usize>, of: &Picked) {
        if !of.edges.is_empty() || !of.faces.is_empty() {
            self.change(within, |s| {
                for f in &of.faces {
                    s.faces.remove(f);
                }
                for e in &of.edges {
                    s.erase(*e);
                }
            });
        }
        for k in of.parts.iter().rev() {
            if *k >= self.parts.len() {
                continue;
            }
            self.parts.remove(*k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::solid::NEAR;
    use super::*;

    fn cube() -> Solid {
        let mut s = Solid::default();
        s.draw_ring(&[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]]);
        let id = *s.faces.keys().next().unwrap();
        s.push(id, s.plane(id).unwrap().n[2].signum());
        s
    }

    #[test]
    fn parts_share_their_design() {
        let mut m = Model { solid: cube(), ..Model::default() };
        let all = Picked { edges: m.solid.edges.clone(), faces: m.solid.faces.keys().copied().collect(), ..Picked::default() };
        let k = m.group(&all, "Box").unwrap();
        assert!(m.solid.faces.is_empty() && m.solid.edges.is_empty() && m.faces() == 6);
        // Two copies, one of them turned.
        let of = Picked { parts: [k].into(), ..Picked::default() };
        m.act(None, &Act::Move { of: of.clone(), from: [0.0; 3], to: [5.0, 0.0, 0.0], copy: true, times: 2 });
        assert_eq!((m.parts.len(), m.designs.len(), m.faces()), (3, 1, 18));
        let w = m.world(None);
        assert_eq!((w.solid.faces.len(), w.own.faces.len()), (18, 0));
        assert_eq!(w.face_of(*w.solid.faces.keys().next_back().unwrap()), Some(Some(2)));
        // The middle one made a metre taller: all are.
        let mut top = None;
        for id in m.world(Some(1)).own.faces.keys() {
            let p = m.world(Some(1)).own.plane(*id).unwrap();
            if (p.at[2] - 1.0).abs() < NEAR && p.n[2].abs() > 0.9 {
                top = Some((*id, p.n[2].signum()));
            }
        }
        let (id, way) = top.unwrap();
        m.change(Some(1), |s| s.push(id, way));
        let w = m.world(None);
        assert!((w.solid.bounds(&w.solid.used()).unwrap()[1][2] - 2.0).abs() < 1e-9);
        let v = w.solid.volume(&w.solid.faces.keys().copied().collect()).unwrap();
        assert!((v - 12.0).abs() < 1e-6, "{v}");
        // One on its own way, then joined to the model again.
        m.part_ways(&[2].into());
        assert_eq!(m.designs.len(), 2);
        let back = m.explode(&[0].into());
        assert_eq!((back.faces.len(), m.parts.len(), m.solid.faces.len()), (6, 2, 6));
        assert_eq!(m.tidy().tidy(), m.tidy());
        let t = m.tidy();
        assert_eq!(serde_json::from_str::<Model>(&serde_json::to_string(&t).unwrap()).unwrap(), t);
    }
}
