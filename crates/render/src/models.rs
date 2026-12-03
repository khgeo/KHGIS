//! 3D models standing on a point layer's points ([`rustgis_map::models`]): each point's model
//! as extruded parts, a polygon dataset of its own the extrusion painters draw as they draw
//! buildings, in the flat 2.5D view, the tilted view and on the GPU.

use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value};
use rustgis_geom::{Coord, Extent};
use rustgis_map::effects::Extrusion;
use rustgis_map::models::{PointModel, parts};
use rustgis_map::roof::{Roof, RoofShape};
use rustgis_map::{Rgba, Symbol};

/// The most models drawn in one view: past it, the rest of the points are left out.
pub(crate) const MAX_MODELS: usize = 100_000;

/// A point layer's models as extruded parts: their polygons (the map's coordinates) with heights,
/// bases and tops, the extrusion that reads them, and each part's colour. Points past
/// [`MAX_MODELS`] are left out, and said.
pub(crate) struct ModelScene {
    pub ds: Dataset,
    pub x: Extrusion,
    pub colors: Vec<Rgba>,
}

impl ModelScene {
    /// Part `row`'s symbol: `base`'s, filled with its colour and outlined a shade darker.
    pub fn symbol(&self, base: &Symbol, row: usize) -> Symbol {
        let fill = self.colors.get(row).copied().unwrap_or(base.fill);
        Symbol { fill, stroke: fill.shade(0.6), stroke_width: 0.5, ..*base }
    }

    /// Each part's geometry, for the painters.
    pub fn geoms(&self) -> Vec<Option<&Geometry>> {
        (0..self.ds.features.len()).map(|r| self.ds.features.geometry(r)).collect()
    }
}

/// The models of `model` on the points (of the layer `name`) `geoms` (the map's coordinates) of `ds` that `rows` draws
/// and that stand within `cull` (when given), `m_per_unit` the ground metres per map unit at a place.
pub(crate) fn scene(
    name: &str,
    ds: &Dataset,
    model: &PointModel,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
    m_per_unit: impl Fn(Coord) -> f64,
    cull: Option<Extent>,
) -> ModelScene {
    let fields = vec![
        Field::new("h", FieldType::Double),
        Field::new("b", FieldType::Double),
        Field::new("r", FieldType::Text),
        Field::new("rh", FieldType::Double),
    ];
    let mut out = Dataset::new("models", GeometryType::Polygon, fields);
    let mut colors = Vec::new();
    let c = model.columns(ds);
    // A model of one's own stands in place of every built-in one (see `meshes`).
    let geoms = if model.mesh.is_some() { &[][..] } else { geoms };
    let named = !model.meshes.is_empty();
    let (mut placed, mut skipped) = (0usize, 0usize);
    for (row, g) in geoms.iter().enumerate() {
        if rows.get(row) != Some(&true) {
            continue;
        }
        let points: Vec<Coord> = match g {
            Some(Geometry::Point(p)) => vec![*p],
            Some(Geometry::MultiPoint(ps)) => ps.clone(),
            _ => continue,
        };
        // A point naming a model of one's own stands as it (see `meshes`).
        if named && model.mesh_at(ds, row, c).is_some() {
            continue;
        }
        let Some((kind, height, turn)) = model.at(ds, row, c) else { continue };
        let shape = parts(kind, height, turn, model.color);
        for p in points {
            if !p.is_finite() {
                continue;
            }
            let mpu = m_per_unit(p);
            if !(mpu.is_finite() && mpu > 0.0) {
                continue;
            }
            // Within the view, grown by the model's own size.
            let reach = height / mpu;
            if cull.is_some_and(|e| !e.padded(0.0, reach).contains(p)) {
                continue;
            }
            if placed >= MAX_MODELS {
                skipped += 1;
                continue;
            }
            placed += 1;
            for part in &shape {
                let mut ring: Vec<Coord> = part.ring.iter().map(|&(dx, dy)| Coord::new(p.x + dx / mpu, p.y + dy / mpu)).collect();
                if let Some(first) = ring.first().copied() {
                    ring.push(first);
                }
                let roof = if part.roof == RoofShape::Flat { "flat" } else { part.roof.name() };
                out.push(
                    Some(Geometry::Polygon(vec![vec![ring]])),
                    vec![Value::Float(part.height), Value::Float(part.base), Value::Text(roof.into()), Value::Float(part.roof_height)],
                );
                colors.push(part.color);
            }
        }
    }
    if skipped > 0 {
        crate::approximations::note(
            format!("models:{name}"),
            format!("'{name}': {skipped} points past the {MAX_MODELS} models a view draws stand without their models; zoom in to see them"),
        );
    }
    let x = Extrusion {
        field: Some("h".into()),
        base_field: Some("b".into()),
        shadows: model.shadows,
        roof: Some(Roof { shape: RoofShape::Flat, shape_field: Some("r".into()), height_field: Some("rh".into()), ..Roof::default() }),
        ..Extrusion::default()
    };
    ModelScene { ds: out, x, colors }
}

/// The most triangles of models of one's own drawn in one view: past it, the rest of the points
/// stand without theirs.
pub(crate) const MAX_MESH_TRIANGLES: usize = 1_500_000;

/// A model's triangles (metres east, north and up of its point), each in its shaded colour.
pub type Posed = std::sync::Arc<Vec<([[f64; 3]; 3], Rgba)>>;

/// A model of one's own standing on a point: where (the map's coordinates), the ground metres
/// per map unit there, and its triangles (metres east, north and up of the point) in their shaded
/// colours.
pub struct MeshInstance {
    pub at: Coord,
    pub m_per_unit: f64,
    pub tris: Posed,
    /// Metres it stands above the ground (a building part on its building).
    pub lift: f64,
}

/// The light a model's faces are shaded by (east, north, up), from the north-west above.
const MESH_LIGHT: [f64; 3] = [-0.35, 0.45, 0.82];

/// A model's triangles turned `turn` degrees clockwise from north and scaled `k` times, each in its
/// colour shaded by the way it faces the light (both sides lit, as leaves are).
fn posed(mesh: &rustgis_data::mesh3d::Mesh3d, k: f64, turn: f64) -> Vec<([[f64; 3]; 3], Rgba)> {
    let (c, s) = ((-turn).to_radians().cos(), (-turn).to_radians().sin());
    let l = (MESH_LIGHT[0] * MESH_LIGHT[0] + MESH_LIGHT[1] * MESH_LIGHT[1] + MESH_LIGHT[2] * MESH_LIGHT[2]).sqrt();
    let corner = |i: u32| -> Option<[f64; 3]> {
        let p = mesh.positions.get(i as usize)?;
        let (x, y, z) = (f64::from(p[0]) * k, f64::from(p[1]) * k, f64::from(p[2]) * k);
        Some([x * c - y * s, x * s + y * c, z])
    };
    mesh.triangles
        .iter()
        .zip(&mesh.colors)
        .filter_map(|(t, col)| {
            let (a, b, cc) = (corner(t[0])?, corner(t[1])?, corner(t[2])?);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]];
            let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if !(len > 0.0 && len.is_finite()) {
                return None;
            }
            if n[2] < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            let lit = ((n[0] * MESH_LIGHT[0] + n[1] * MESH_LIGHT[1] + n[2] * MESH_LIGHT[2]) / len / l).max(0.0);
            let colour = Rgba::new(col[0], col[1], col[2], 255).shade(0.62 + 0.45 * lit);
            Some(([a, b, cc], colour))
        })
        .collect()
}

/// The models of one's own of `model` on the points `geoms` of `ds` (the layer `name`) that `rows`
/// draws and that stand within `cull` (when given); empty when the model has none.
pub(crate) fn meshes(
    name: &str,
    ds: &Dataset,
    model: &PointModel,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
    m_per_unit: impl Fn(Coord) -> f64,
    cull: Option<Extent>,
) -> Vec<MeshInstance> {
    // Never silent: a model kept in the project that can't be read stands nowhere.
    let unreadable = |m: &rustgis_map::models::MeshModel| {
        crate::approximations::note(
            format!("meshes:{name}:{}", m.name),
            format!("'{name}': its model '{}' couldn't be read, so its points stand without it; import the model again", m.name),
        );
    };
    let imported = model.mesh.as_ref().and_then(|m| m.mesh());
    if let Some(m) = model.mesh.as_ref().filter(|_| imported.is_none()) {
        unreadable(m);
        return Vec::new();
    }
    // The models points name, each read once.
    let named: Vec<Option<std::sync::Arc<rustgis_data::mesh3d::Mesh3d>>> = model
        .meshes
        .iter()
        .map(|m| {
            let got = m.mesh();
            if got.is_none() {
                unreadable(m);
            }
            got
        })
        .collect();
    let c = model.columns(ds);
    let mut out = Vec::new();
    // Each model, size and turn posed once, shared by the points that stand so.
    let mut posed_as: Vec<(std::sync::Arc<rustgis_data::mesh3d::Mesh3d>, u64, u64, Posed)> = Vec::new();
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for (row, g) in geoms.iter().enumerate() {
        if rows.get(row) != Some(&true) {
            continue;
        }
        let points: Vec<Coord> = match g {
            Some(Geometry::Point(p)) => vec![*p],
            Some(Geometry::MultiPoint(ps)) => ps.clone(),
            _ => continue,
        };
        let Some((kind, _, turn)) = model.at(ds, row, c) else { continue };
        // A model of one's own, else a plant grown (one of four of its kind, by its row).
        let own = match (&imported, model.mesh_at(ds, row, c)) {
            (Some(m), _) => Some(m.clone()),
            (None, Some(m)) => {
                let i = model.meshes.iter().position(|x| std::ptr::eq(x, m));
                match i.and_then(|i| named.get(i).cloned().flatten()) {
                    Some(m) => Some(m),
                    // Named, but unreadable: said above, and stands as nothing.
                    None => continue,
                }
            }
            (None, None) => None,
        };
        let mesh = match (own, kind.plant()) {
            (Some(m), _) => m,
            (None, Some(plant)) => {
                let variant = (row as u32).wrapping_mul(2_654_435_761) >> 30;
                rustgis_map::plants::grown(plant, model.growth_at(ds, row, c, kind), variant)
            }
            (None, None) => continue,
        };
        let natural = f64::from(mesh.height()).max(1e-6);
        let height = model.height_at(ds, row, c).unwrap_or(natural);
        for p in points {
            let mpu = m_per_unit(p);
            if !p.is_finite() || !(mpu.is_finite() && mpu > 0.0) {
                continue;
            }
            if cull.is_some_and(|e| !e.padded(0.0, height / mpu).contains(p)) {
                continue;
            }
            if drawn + mesh.triangles.len() > MAX_MESH_TRIANGLES {
                skipped += 1;
                continue;
            }
            drawn += mesh.triangles.len();
            let (hb, tb) = (height.to_bits(), turn.to_bits());
            let tris = match posed_as.iter().find(|(m, h, t, _)| std::sync::Arc::ptr_eq(m, &mesh) && *h == hb && *t == tb) {
                Some((.., t)) => t.clone(),
                None => {
                    let t = std::sync::Arc::new(posed(&mesh, height / natural, turn));
                    if posed_as.len() < 512 {
                        posed_as.push((mesh.clone(), hb, tb, t.clone()));
                    }
                    t
                }
            };
            out.push(MeshInstance { at: p, m_per_unit: mpu, tris, lift: 0.0 });
        }
    }
    if skipped > 0 {
        crate::approximations::note(
            format!("meshes:{name}"),
            format!(
                "'{name}': {skipped} points past the {MAX_MESH_TRIANGLES} model triangles a view draws stand without their models; zoom in, or reduce the model's faces"
            ),
        );
    }
    out
}

/// The triangles of `instances` as paths, far to near, each with its colour: each corner put on
/// screen by `project` (a point of the map, metres up) and each triangle's depth by `depth`
/// (larger is nearer).
pub(crate) fn mesh_paths(
    instances: &[MeshInstance],
    project: impl Fn(Coord, f64) -> Option<(f32, f32)>,
    depth: impl Fn(Coord) -> f64,
) -> Vec<(tiny_skia::Path, Rgba)> {
    let mut tris: Vec<(f64, [(f32, f32); 3], Rgba)> = Vec::new();
    for m in instances {
        for (t, colour) in m.tris.iter() {
            let corner = |q: &[f64; 3]| (Coord::new(m.at.x + q[0] / m.m_per_unit, m.at.y + q[1] / m.m_per_unit), q[2] + m.lift);
            let pts: Option<Vec<(f32, f32)>> = t
                .iter()
                .map(|q| {
                    let (c, z) = corner(q);
                    project(c, z)
                })
                .collect();
            let Some(pts) = pts else { continue };
            let (Some(&a), Some(&b), Some(&c)) = (pts.first(), pts.get(1), pts.get(2)) else { continue };
            let mid = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0];
            let d = depth(Coord::new(m.at.x + mid[0] / m.m_per_unit, m.at.y + mid[1] / m.m_per_unit));
            tris.push((d, [a, b, c], *colour));
        }
    }
    tris.sort_by(|a, b| a.0.total_cmp(&b.0));
    tris.into_iter()
        .filter_map(|(_, [a, b, c], colour)| {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(a.0, a.1);
            pb.line_to(b.0, b.1);
            pb.line_to(c.0, c.1);
            pb.close();
            Some((pb.finish()?, colour))
        })
        .collect()
}

/// One triangle (metres east, north and up) in colour `col`, shaded by the way it faces the light
/// as [`posed`] shades a model's; `None` for one with no area.
fn lit(t: [[f64; 3]; 3], col: Rgba) -> Option<([[f64; 3]; 3], Rgba)> {
    let [a, b, c] = t;
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !(len > 0.0 && len.is_finite()) {
        return None;
    }
    if n[2] < 0.0 {
        n = [-n[0], -n[1], -n[2]];
    }
    let l = (MESH_LIGHT[0] * MESH_LIGHT[0] + MESH_LIGHT[1] * MESH_LIGHT[1] + MESH_LIGHT[2] * MESH_LIGHT[2]).sqrt();
    let k = ((n[0] * MESH_LIGHT[0] + n[1] * MESH_LIGHT[1] + n[2] * MESH_LIGHT[2]) / len / l).max(0.0);
    Some((t, Rgba::new(col.r(), col.g(), col.b(), 255).shade(0.62 + 0.45 * k)))
}

/// A built-in model's part as triangles (metres east, north and up of its point): its walls, and
/// its top flat or pitched to a point over its middle.
fn part_triangles(part: &rustgis_map::models::Part, out: &mut Vec<([[f64; 3]; 3], Rgba)>) {
    let ring = &part.ring;
    if ring.len() < 3 {
        return;
    }
    let (z0, z1) = (part.base, part.base + part.height);
    let n = ring.len() as f64;
    let mid = ring.iter().fold((0.0, 0.0), |m, p| (m.0 + p.0 / n, m.1 + p.1 / n));
    let top = if part.roof != RoofShape::Flat && part.roof_height > 0.0 { z1 + part.roof_height } else { z1 };
    let apex = [mid.0, mid.1, top];
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (a0, b0, a1, b1) = ([a.0, a.1, z0], [b.0, b.1, z0], [a.0, a.1, z1], [b.0, b.1, z1]);
        if z1 > z0 {
            out.extend(lit([a0, b0, b1], part.color));
            out.extend(lit([a0, b1, a1], part.color));
        }
        out.extend(lit([a1, b1, apex], part.color));
    }
}

/// Every model on the points `geoms` (longitude/latitude: a globe's) of `ds` (the layer `name`)
/// that `rows` draws: its point and its triangles (metres east, north and up of it) in their
/// shaded colours, built-in and one's own alike.
pub(crate) fn local_models(
    name: &str,
    ds: &Dataset,
    model: &PointModel,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
) -> Vec<(Coord, Posed)> {
    // One's own, a metre a unit: their triangles are metres of the point.
    let mut out: Vec<(Coord, Posed)> = meshes(name, ds, model, geoms, rows, |_| 1.0, None)
        .into_iter()
        .map(|m| {
            if m.lift == 0.0 {
                (m.at, m.tris)
            } else {
                let lift = m.lift;
                (m.at, std::sync::Arc::new(m.tris.iter().map(|(t, c)| (t.map(|q| [q[0], q[1], q[2] + lift]), *c)).collect()))
            }
        })
        .collect();
    if model.mesh.is_some() {
        return out;
    }
    let c = model.columns(ds);
    let named = !model.meshes.is_empty();
    // A shape is the same for every point of the same model, size and turn.
    let mut shapes: std::collections::HashMap<(rustgis_map::models::ModelKind, u64, u64), Posed> = std::collections::HashMap::new();
    let mut placed = 0usize;
    for (row, g) in geoms.iter().enumerate() {
        if rows.get(row) != Some(&true) || (named && model.mesh_at(ds, row, c).is_some()) {
            continue;
        }
        let points: Vec<Coord> = match g {
            Some(Geometry::Point(p)) => vec![*p],
            Some(Geometry::MultiPoint(ps)) => ps.clone(),
            _ => continue,
        };
        let Some((kind, height, turn)) = model.at(ds, row, c) else { continue };
        let key = (kind, height.to_bits(), turn.to_bits());
        let shape = shapes
            .entry(key)
            .or_insert_with(|| {
                let mut tris = Vec::new();
                for part in parts(kind, height, turn, model.color) {
                    part_triangles(&part, &mut tris);
                }
                std::sync::Arc::new(tris)
            })
            .clone();
        for p in points.into_iter().filter(|p| p.is_finite()) {
            if placed >= MAX_MODELS {
                break;
            }
            placed += 1;
            out.push((p, shape.clone()));
        }
    }
    out
}

/// The triangles of `models` (from [`local_models`]) standing on the globe `g` of a body
/// `radius_m` metres round, in logical pixels of a view `size` across, far to near, each with its
/// colour. Models over the horizon or off screen are left out; past `budget` triangles, every
/// so many of each model's are kept (the view moving: drawn whole once it stops).
pub fn globe_triangles(
    g: &rustgis_map::Globe,
    radius_m: f64,
    models: &[(Coord, Posed)],
    size: (f64, f64),
    budget: usize,
) -> Vec<([(f32, f32); 3], Rgba)> {
    let r = radius_m.max(1.0);
    let seen: Vec<&(Coord, Posed)> = models
        .iter()
        .filter(|(at, posed)| {
            if !at.is_finite() || g.to_view(*at)[2] <= g.horizon() {
                return false;
            }
            // Off screen, grown by the model's own size.
            let (x, y) = g.project(g.to_view(*at));
            let reach = posed.iter().flat_map(|(t, _)| t.iter()).map(|q| q[0].abs().max(q[1].abs()).max(q[2].abs())).fold(0.0, f64::max);
            let m = g.radius() * reach / r + 2.0;
            x > -m && y > -m && x < size.0 + m && y < size.1 + m
        })
        .collect();
    let total: usize = seen.iter().map(|(_, p)| p.len()).sum();
    let step = total.div_ceil(budget.max(1)).max(1);
    let mut tris: Vec<(f64, [(f32, f32); 3], Rgba)> = Vec::with_capacity(total / step + 1);
    for (at, posed) in seen {
        for (t, colour) in posed.iter().step_by(step) {
            let vs = t.map(|q| g.to_view_at(*at, q[0] / r, q[1] / r, q[2] / r));
            let pts = vs.map(|v| {
                let (x, y) = g.project(v);
                (x as f32, y as f32)
            });
            if pts.iter().any(|p| !(p.0.is_finite() && p.1.is_finite())) {
                continue;
            }
            let mid =
                [(vs[0][0] + vs[1][0] + vs[2][0]) / 3.0, (vs[0][1] + vs[1][1] + vs[2][1]) / 3.0, (vs[0][2] + vs[1][2] + vs[2][2]) / 3.0];
            tris.push((g.eye_distance(mid), pts, *colour));
        }
    }
    // Far to near.
    tris.sort_by(|a, b| b.0.total_cmp(&a.0));
    tris.into_iter().map(|(_, t, c)| (t, c)).collect()
}

/// [`globe_triangles`], all of them, as paths in device pixels (`ppp` a logical one).
pub(crate) fn globe_paths(
    g: &rustgis_map::Globe,
    radius_m: f64,
    models: &[(Coord, Posed)],
    ppp: f64,
    size: (f64, f64),
) -> Vec<(tiny_skia::Path, Rgba)> {
    let k = ppp as f32;
    globe_triangles(g, radius_m, models, size, usize::MAX)
        .into_iter()
        .filter_map(|([a, b, c], colour)| {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(a.0 * k, a.1 * k);
            pb.line_to(b.0 * k, b.1 * k);
            pb.line_to(c.0 * k, c.1 * k);
            pb.close();
            Some((pb.finish()?, colour))
        })
        .collect()
}

/// City objects' own 3D shapes, unpacked and shaded once, by their layer's data, row and the
/// shape's length: a frame doesn't unpack them again.
static CITY: std::sync::Mutex<Option<std::collections::HashMap<(usize, usize, usize), Posed>>> = std::sync::Mutex::new(None);
/// The most shapes kept unpacked; past it they are unpacked again as they are drawn.
const MAX_CITY_KEPT: usize = 400_000;

/// The city objects of `ds` (polygons `geoms`, the map's coordinates) that `rows` draws and that
/// have their own 3D shape in the extrusion's mesh field, as model instances, each standing on its
/// footprint's middle and its base; and the rows left to stand as extruded footprints.
pub(crate) fn city_meshes(
    ds: &Dataset,
    x: &Extrusion,
    geoms: &[Option<&Geometry>],
    rows: &[bool],
    m_per_unit: impl Fn(Coord) -> f64,
) -> (Vec<MeshInstance>, Vec<bool>) {
    let c = x.columns(ds);
    let Some(col) = c.mesh else { return (Vec::new(), rows.to_vec()) };
    let mut rest = rows.to_vec();
    let mut out = Vec::new();
    let mut drawn = 0usize;
    let key0 = ds as *const Dataset as usize;
    let mut kept = CITY.lock().ok();
    for (row, g) in geoms.iter().enumerate() {
        if rows.get(row) != Some(&true) {
            continue;
        }
        let Some(Geometry::Polygon(polys)) = g else { continue };
        let text = match ds.value(row, col) {
            rustgis_data::Value::Text(t) if !t.is_empty() => t,
            _ => continue,
        };
        let key = (key0, row, text.len());
        let cached = kept.as_mut().and_then(|k| k.get_or_insert_with(Default::default).get(&key).cloned());
        let tris = match cached {
            Some(t) => t,
            None => {
                let Some(mesh) = rustgis_data::mesh3d::Mesh3d::unpack(text) else { continue };
                let t: Posed = std::sync::Arc::new(posed(&mesh, 1.0, 0.0));
                if let Some(Some(k)) = kept.as_mut().map(|k| k.as_mut()) {
                    if k.len() >= MAX_CITY_KEPT {
                        k.clear();
                    }
                    k.insert(key, t.clone());
                }
                t
            }
        };
        if drawn + tris.len() > MAX_MESH_TRIANGLES {
            // Past the view's triangles, it stands as its footprint.
            continue;
        }
        let pts = polys.iter().filter_map(|p| p.first()).flatten().filter(|c| c.is_finite());
        let (mut lo, mut hi) = (Coord::new(f64::INFINITY, f64::INFINITY), Coord::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in pts {
            (lo.x, lo.y, hi.x, hi.y) = (lo.x.min(p.x), lo.y.min(p.y), hi.x.max(p.x), hi.y.max(p.y));
        }
        let at = Coord::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
        let mpu = m_per_unit(at);
        if !at.is_finite() || !(mpu.is_finite() && mpu > 0.0) {
            continue;
        }
        drawn += tris.len();
        if let Some(r) = rest.get_mut(row) {
            *r = false;
        }
        let lift = x.base_metres_at(ds, row, c);
        out.push(MeshInstance { at, m_per_unit: mpu, tris, lift: if lift.is_finite() { lift } else { 0.0 } });
    }
    (out, rest)
}
