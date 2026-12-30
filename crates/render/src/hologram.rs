//! What stands on a map's ground (3D models, extruded buildings) drawn by itself, clear all round,
//! from any eye: a table with the map on it draws the ground its own way and these over it. And
//! the ground's heights as a plain grid, for that ground.

use rustgis_geom::Coord;
use rustgis_map::view::Terrain;
use rustgis_map::{Camera, Map, Rgba};
use tiny_skia::Pixmap;

use crate::models::{MeshInstance, ModelDepth, draw_meshes, lit};
use crate::terrain::Ground;
use crate::{ExtrudedShape, View, extruded_shapes};

/// The things standing in a view, each where it stands.
#[derive(Default)]
pub struct Things(Vec<MeshInstance>);

/// Puts a place of the map, so many metres up, on the picture: across and down in its pixels, and
/// how near the eye it is (one over its distance); `None` off the view.
pub type Eye<'a> = &'a dyn Fn(Coord, f64) -> Option<(f32, f32, f64)>;

impl Things {
    /// Those of `map` in `view` and a little round it.
    pub fn of(map: &mut Map, view: &View) -> Things {
        Things(extruded_shapes(map, view).into_iter().filter_map(solid).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Where each one stands.
    pub fn places(&self) -> impl Iterator<Item = Coord> + '_ {
        self.0.iter().map(|m| m.at)
    }

    /// Those `on` keeps, on a clear picture `w` by `h`. `None` when it can't be made.
    pub fn picture(&self, (w, h): (u32, u32), on: impl Fn(Coord) -> bool, eye: Eye<'_>) -> Option<Pixmap> {
        let mut pm = Pixmap::new(w.max(1), h.max(1))?;
        let these: Vec<MeshInstance> = self
            .0
            .iter()
            .filter(|m| on(m.at))
            .map(|m| MeshInstance { at: m.at, m_per_unit: m.m_per_unit, tris: m.tris.clone(), lift: m.lift, skin: m.skin.clone() })
            .collect();
        let project = |c: Coord, z: f64| eye(c, z).map(|p| (p.0, p.1));
        let near = |c: Coord, z: f64| eye(c, z).map_or(0.0, |p| p.2);
        draw_meshes(&mut pm, &these, project, near, true, &mut ModelDepth::default());
        Some(pm)
    }
}

/// An extruded shape as triangles about its place, in metres.
fn solid(s: ExtrudedShape) -> Option<MeshInstance> {
    if s.mesh.is_some() {
        return s.mesh;
    }
    let up = s.metres.clamp(0.0, 1e6);
    if !(up > 0.0 && s.height > 0.0) {
        return None;
    }
    let mpu = s.metres / s.height;
    let base = s.base_metres.clamp(0.0, 1e6);
    let o = s.origin;
    let at = |c: &Coord, z: f64| [(c.x - o.x) * mpu, (c.y - o.y) * mpu, z];
    let mut tris: Vec<([[f64; 3]; 3], Rgba)> = Vec::new();
    for r in s.rings.iter().chain(&s.holes) {
        for (a, b) in r.iter().zip(r.iter().skip(1)) {
            tris.extend(lit([at(a, base), at(b, base), at(b, base + up)], s.fill));
            tris.extend(lit([at(a, base), at(b, base + up), at(a, base + up)], s.fill));
        }
        // (A ring left open is closed.)
        if let (Some(a), Some(b)) = (r.last(), r.first())
            && a != b
        {
            tris.extend(lit([at(a, base), at(b, base), at(b, base + up)], s.fill));
            tris.extend(lit([at(a, base), at(b, base + up), at(a, base + up)], s.fill));
        }
    }
    let open = |r: &Vec<Coord>| -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = r.iter().map(|c| ((c.x - o.x) * mpu, (c.y - o.y) * mpu)).collect();
        if v.len() > 1 && v.first() == v.last() {
            v.pop();
        }
        v
    };
    let rings: Vec<Vec<(f64, f64)>> = s.rings.iter().map(open).collect();
    let pitched = s.pitched.and_then(|r| Some((r.color, r.scaled(mpu).planes(&rings, !s.holes.is_empty())?)));
    match pitched {
        Some((colour, planes)) => {
            for (ring, p) in rings.iter().zip(&planes) {
                for f in p.faces(ring) {
                    for t in &f.triangles {
                        let [Some(a), Some(b), Some(c)] = t.map(|i| f.points.get(i)) else { continue };
                        tris.extend(lit([a, b, c].map(|q| [q[0], q[1], base + up + q[2]]), colour.unwrap_or(s.fill)));
                    }
                }
                for (i, a) in ring.iter().enumerate() {
                    let Some(b) = ring.get((i + 1) % ring.len()) else { continue };
                    // A gable's wall, from the walls' top up to the roof over it.
                    let wall: Vec<[f64; 3]> = p.gable(*a, *b).into_iter().flatten().map(|q| [q[0], q[1], base + up + q[2]]).collect();
                    for (q, r) in wall.iter().skip(1).zip(wall.iter().skip(2)) {
                        tris.extend(wall.first().and_then(|o| lit([*o, *q, *r], s.fill)));
                    }
                }
            }
        }
        None => {
            for t in s.roof_indices.as_chunks::<3>().0 {
                let [Some(a), Some(b), Some(c)] = t.map(|i| s.roof.get(i as usize)) else { continue };
                let v = [a, b, c].map(|q| [f64::from(q[0]) * mpu, f64::from(q[1]) * mpu, base + up]);
                tris.extend(lit(v, s.fill));
            }
        }
    }
    (!tris.is_empty()).then(|| MeshInstance { at: o, m_per_unit: mpu, tris: std::sync::Arc::new(tris), lift: 0.0, skin: None })
}

/// The ground's heights under a view looking straight down: `across` by `down` of them, rows from
/// the top, in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Relief {
    pub across: usize,
    pub down: usize,
    pub metres: Vec<f32>,
    /// Some elevation tiles are still on their way.
    pub pending: bool,
}

/// The heights under `cam`'s `w` by `h` view, from the map's own terrain, else from `from`; `None`
/// where they can't be read (a map not in Web Mercator).
pub fn relief(map: &mut Map, cam: &Camera, (w, h): (f64, f64), (across, down): (usize, usize), from: Terrain) -> Option<Relief> {
    let own = map.view.terrain.clone();
    if own.is_none() {
        map.view.terrain = Some(from);
    }
    let ground = Ground::of(map, cam);
    map.view.terrain = own;
    let ground = ground?;
    let stretch = ground.exaggeration().max(1e-6);
    let (across, down) = (across.max(2), down.max(2));
    let mut metres = Vec::with_capacity(across * down);
    for j in 0..down {
        for i in 0..across {
            let at = |k: usize, n: usize, long: f64| k as f64 / (n - 1) as f64 * long;
            let c = cam.to_map(at(i, across, w), at(j, down, h), w, h);
            metres.push((ground.height(c).unwrap_or(0.0) / stretch) as f32);
        }
    }
    Some(Relief { across, down, metres, pending: ground.pending() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value};

    #[test]
    fn a_building_stands_alone_on_a_clear_picture() {
        let mut map = Map::new("m");
        let ring =
            vec![Coord::new(0.0, 0.0), Coord::new(0.001, 0.0), Coord::new(0.001, 0.001), Coord::new(0.0, 0.001), Coord::new(0.0, 0.0)];
        let mut ds = Dataset::new("b", GeometryType::Polygon, vec![Field::new("h", FieldType::Double)]);
        ds.push(Some(Geometry::Polygon(vec![vec![ring]])), vec![Value::Float(60.0)]);
        let id = map.add_layer(rustgis_map::Layer::new(0, ds));
        map.layer_mut(id).unwrap().extrusion = Some(rustgis_map::effects::Extrusion { field: Some("h".into()), ..Default::default() });
        let mut camera = Camera::new(Coord::new(55.0, 55.0), 1.0);
        camera.pitch = 0.0;
        let view = View { width: 300.0, height: 300.0, pixels_per_point: 1.0, camera, sky: false };
        let things = Things::of(&mut map, &view);
        assert_eq!(things.places().count(), 1);
        // From the south, level: as wide as it is, and as high.
        let eye = |c: Coord, z: f64| Some(((c.x + 50.0) as f32, (200.0 - z) as f32, 1.0 / (1000.0 + c.y)));
        let pm = things.picture((220, 220), |_| true, &eye).unwrap();
        let full = |x: u32, y: u32| pm.pixel(x, y).unwrap().alpha() > 200;
        assert!(full(100, 170) && full(60, 145) && !full(100, 130) && !full(20, 170) && !full(100, 210));
        assert!(things.picture((220, 220), |_| false, &eye).unwrap().pixels().iter().all(|p| p.alpha() == 0));
    }
}
