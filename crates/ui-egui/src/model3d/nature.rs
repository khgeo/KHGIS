//! Trees, palms, people and cars for a model, made of the map's own simple 3D models.

use rustgis_engine::map::models::{ModelKind, parts};
use rustgis_engine::map::roof::RoofShape;

use super::build::{Kit, prism};
use super::solid::{Solid, V3};
use super::stuff;

pub(crate) fn grown(kit: Kit, high: f64) -> Solid {
    let kind = match kit {
        Kit::SugarPalm | Kit::Coconut => ModelKind::Palm,
        Kit::Bush => ModelKind::Bush,
        Kit::Person => ModelKind::Person,
        Kit::Car => ModelKind::Car,
        Kit::StreetLight => ModelKind::StreetLight,
        _ => ModelKind::Tree,
    };
    let mut out = Solid::default();
    for p in parts(kind, high, 0.0, None) {
        let paint = stuff::of_color([p.color.r(), p.color.g(), p.color.b()]);
        let ring: Vec<V3> = p.ring.iter().map(|(x, y)| [*x, *y, p.base]).collect();
        if ring.len() < 3 {
            continue;
        }
        let mut s = prism(&ring, [0.0, 0.0, p.height.max(0.01)], paint);
        if p.roof != RoofShape::Flat && p.roof_height > 0.01 {
            // Its top drawn to a point over its middle.
            let n = ring.len() as u32;
            let k = 1.0 / f64::from(n);
            let mid = ring.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0] * k, a[1] + q[1] * k]);
            s.points.push([mid[0], mid[1], p.base + p.height + p.roof_height]);
            let lid = s.faces.keys().nth(1).copied().unwrap_or_default();
            s.faces.remove(&lid);
            for i in 0..n {
                let j = (i + 1) % n;
                s.edges.insert((i + n, 2 * n));
                s.face(vec![vec![i + n, j + n, 2 * n]], paint);
            }
        }
        out.append(&s);
    }
    out
}
