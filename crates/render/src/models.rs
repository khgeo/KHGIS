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
    /// Its pictures, for the drawings that paint them (the rest draw `tris`' colours).
    pub skin: Option<SkinPose>,
}

/// A posed triangle's corners on its model's pictures (0 to 1) and its shaded tint.
pub type Painted = ([[f32; 2]; 3], Rgba);

/// A model posed once for a size and turn: the model, the size and turn (bits), its triangles
/// and its pictures.
type PosedAs = (std::sync::Arc<rustgis_data::mesh3d::Mesh3d>, u64, u64, Posed, Option<SkinPose>);

/// A posed model's pictures: the model (its [`rustgis_data::mesh3d::Skin`]), and for each of
/// the posed triangles its corners on the pictures (0 to 1) and the shaded colour they are
/// multiplied by.
#[derive(Clone)]
pub struct SkinPose {
    pub mesh: std::sync::Arc<rustgis_data::mesh3d::Mesh3d>,
    pub uvs: std::sync::Arc<Vec<Painted>>,
}

impl SkinPose {
    /// The model's pictures.
    pub fn skin(&self) -> Option<&rustgis_data::mesh3d::Skin> {
        self.mesh.skin.as_ref()
    }
}

/// The light a model's faces are shaded by (east, north, up), from the north-west above.
const MESH_LIGHT: [f64; 3] = [-0.35, 0.45, 0.82];

/// A model's triangles turned `turn` degrees clockwise from north and scaled `k` times, each in its
/// colour shaded by the way it faces the light (both sides lit, as leaves are); and, for a model
/// with pictures, each one's corners on them and its tint, shaded the same.
fn posed(mesh: &rustgis_data::mesh3d::Mesh3d, k: f64, turn: f64) -> (Vec<([[f64; 3]; 3], Rgba)>, Option<Vec<Painted>>) {
    let (c, s) = ((-turn).to_radians().cos(), (-turn).to_radians().sin());
    let l = (MESH_LIGHT[0] * MESH_LIGHT[0] + MESH_LIGHT[1] * MESH_LIGHT[1] + MESH_LIGHT[2] * MESH_LIGHT[2]).sqrt();
    let corner = |i: u32| -> Option<[f64; 3]> {
        let p = mesh.positions.get(i as usize)?;
        let (x, y, z) = (f64::from(p[0]) * k, f64::from(p[1]) * k, f64::from(p[2]) * k);
        Some([x * c - y * s, x * s + y * c, z])
    };
    let skin = mesh.skin.as_ref().filter(|sk| sk.uvs.len() == mesh.triangles.len() && sk.tints.len() == mesh.triangles.len());
    let mut tris = Vec::with_capacity(mesh.triangles.len());
    let mut uvs = skin.map(|_| Vec::with_capacity(mesh.triangles.len()));
    for (i, (t, col)) in mesh.triangles.iter().zip(&mesh.colors).enumerate() {
        let (Some(a), Some(b), Some(cc)) = (corner(t[0]), corner(t[1]), corner(t[2])) else { continue };
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]];
        let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if !(len > 0.0 && len.is_finite()) {
            continue;
        }
        if n[2] < 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        let lit = 0.62 + 0.45 * ((n[0] * MESH_LIGHT[0] + n[1] * MESH_LIGHT[1] + n[2] * MESH_LIGHT[2]) / len / l).max(0.0);
        tris.push(([a, b, cc], Rgba::new(col[0], col[1], col[2], 255).shade(lit)));
        if let (Some(sk), Some(out)) = (skin, uvs.as_mut()) {
            let uv = sk.uvs.get(i).copied().unwrap_or_default().map(|q| [f32::from(q[0]) / 65535.0, f32::from(q[1]) / 65535.0]);
            let tint = sk.tints.get(i).copied().unwrap_or([255; 4]);
            out.push((uv, Rgba::new(tint[0], tint[1], tint[2], 255).shade(lit)));
        }
    }
    (tris, uvs)
}

/// The moment plants planted on a date are grown to: the time slider's, else now (milliseconds
/// since 1970).
pub(crate) fn clock(map: &rustgis_map::Map) -> f64 {
    map.time
        .as_ref()
        .map(|t| t.current)
        .filter(|t| t.is_finite())
        .unwrap_or_else(|| web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0))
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
    clock: f64,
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
    let mut posed_as: Vec<PosedAs> = Vec::new();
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
        let (variant, turned, sized) = model.variant(row);
        // Planted on a date: grown to its age at the clock; not planted yet, nowhere.
        let age = model.age_at(ds, row, c, clock);
        if age.is_some_and(|a| a < 0.0) {
            continue;
        }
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
                let growth = match age {
                    Some(a) => rustgis_map::plants::growth_at_age(plant, a),
                    None => model.growth_at(ds, row, c, kind),
                };
                rustgis_map::plants::grown(plant, growth, variant)
            }
            (None, None) => continue,
        };
        let natural = f64::from(mesh.height()).max(1e-6);
        // A layer of many different plants turns and sizes each its variant's way.
        let (turn, mut sized) = if kind.plant().is_some() && model.variety.is_some() { (turn + turned, sized) } else { (turn, 1.0) };
        // A plant that doesn't grow by its own age (a mango, a palm, a model of one's own) grows
        // in size with it.
        if let Some(a) = age
            && !kind.plant().is_some_and(rustgis_map::plants::grows_by_age)
        {
            sized *= rustgis_map::plants::size_at_age(a);
        }
        let height = model.height_at(ds, row, c).unwrap_or(natural) * sized;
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
            let (tris, skin) = match posed_as.iter().find(|(m, h, t, ..)| std::sync::Arc::ptr_eq(m, &mesh) && *h == hb && *t == tb) {
                Some((.., t, sk)) => (t.clone(), sk.clone()),
                None => {
                    let (t, uvs) = posed(&mesh, height / natural, turn);
                    let t = std::sync::Arc::new(t);
                    let sk = uvs.map(|uvs| SkinPose { mesh: mesh.clone(), uvs: std::sync::Arc::new(uvs) });
                    if posed_as.len() < 512 {
                        posed_as.push((mesh.clone(), hb, tb, t.clone(), sk.clone()));
                    }
                    (t, sk)
                }
            };
            out.push(MeshInstance { at: p, m_per_unit: mpu, tris, lift: 0.0, skin });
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

/// The depth of what the models of a view have drawn so far, so a tree of one layer and a house
/// of another hide each other as they stand, whichever layer is drawn first.
#[derive(Clone, Default)]
pub(crate) struct ModelDepth {
    /// How near the eye each pixel is (0: nothing drawn), at [`ModelDepth::finer`] times the
    /// view's pixels a side.
    near: Vec<f32>,
    size: (usize, usize),
}

impl ModelDepth {
    /// The most pixels drawn at twice the view's, a side, for smooth edges: past it, at its own.
    const MOST_FINE: usize = 12_000_000;

    fn finer(w: u32, h: u32) -> usize {
        if (w as usize).saturating_mul(h as usize).saturating_mul(4) <= Self::MOST_FINE { 2 } else { 1 }
    }

    /// Made ready for a view `w` × `h`.
    fn ready(&mut self, w: usize, h: usize) {
        if self.size != (w, h) || self.near.len() != w * h {
            self.near.clear();
            self.near.resize(w * h, 0.0);
            self.size = (w, h);
        }
    }
}

/// Draws the triangles of `instances` on `pm`, each pixel the nearest one's: each corner put on
/// screen (device pixels) by `project` (a point of the map, metres up) and how near it is by
/// `near` (larger is nearer, 0 or less nowhere, even across the screen; `perspective` when it is
/// one over the distance, for pictures to recede rightly). A model's pictures are painted on its
/// triangles, the clear parts of a leaf's card left out; the rest are filled in their colours.
/// `depth` keeps what the view's models drew before.
pub(crate) fn draw_meshes(
    pm: &mut tiny_skia::Pixmap,
    instances: &[MeshInstance],
    project: impl Fn(Coord, f64) -> Option<(f32, f32)>,
    near: impl Fn(Coord, f64) -> f64,
    perspective: bool,
    depth: &mut ModelDepth,
) {
    if instances.is_empty() {
        return;
    }
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let finer = ModelDepth::finer(pm.width(), pm.height());
    let k = finer as f32;
    let (fw, fh) = (pm.width() as usize * finer, pm.height() as usize * finer);
    depth.ready(fw, fh);
    let mut tris: Vec<([f32; 3], [(f32, f32); 3], Rgba, Option<(usize, usize)>)> = Vec::new();
    for (mi, m) in instances.iter().enumerate() {
        for (ti, (t, colour)) in m.tris.iter().enumerate() {
            let place = |q: &[f64; 3]| (Coord::new(m.at.x + q[0] / m.m_per_unit, m.at.y + q[1] / m.m_per_unit), q[2] + m.lift);
            let on = t.each_ref().map(place);
            let [Some(a), Some(b), Some(c)] = on.map(|(p, z)| project(p, z)) else { continue };
            // Off the view (a tree behind the camera's edge): neither drawn nor counted.
            if too_big([a, b, c], w, h) || off_view([a, b, c], w, h) {
                continue;
            }
            tris.push((on.map(|(p, z)| near(p, z) as f32), [a, b, c], *colour, m.skin.as_ref().map(|_| (mi, ti))));
        }
    }
    let middle = |n: &[f32; 3]| n[0] + n[1] + n[2];
    tris.sort_by(|a, b| middle(&a.0).total_cmp(&middle(&b.0)));
    nearest_within(&mut tris, |t| (t.1, if t.3.is_some() { PAINTED_COVER } else { 1.0 }), w * h);
    // The nearest first: most of what they hide is then passed over unpainted.
    let mut sheet = vec![[0u8; 4]; fw * fh];
    for (n, pts, colour, skinned) in tris.into_iter().rev() {
        let painted = skinned.and_then(|(mi, ti)| {
            let sp = instances.get(mi)?.skin.as_ref()?;
            Some((sp.skin()?, *sp.uvs.get(ti)?))
        });
        fill_nearest(&mut sheet, &mut depth.near, (fw, fh), pts.map(|(x, y)| (x * k, y * k)), n, perspective, colour, painted);
    }
    lay_over(pm, &sheet, finer);
}

/// `sheet` (`finer` times `pm`'s pixels a side, each opaque or clear) laid over `pm`, its edges
/// smooth from the finer pixels.
fn lay_over(pm: &mut tiny_skia::Pixmap, sheet: &[[u8; 4]], finer: usize) {
    let (w, n) = (pm.width() as usize, (finer * finer) as u32);
    for (i, out) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w * finer, i / w * finer);
        let mut sum = [0u32; 4];
        for yy in y..y + finer {
            for q in sheet.get(yy * w * finer + x..yy * w * finer + x + finer).unwrap_or_default() {
                for (s, v) in sum.iter_mut().zip(q) {
                    *s += u32::from(*v);
                }
            }
        }
        if sum[3] == 0 {
            continue;
        }
        let under = 255 - sum[3] / n;
        for (o, s) in out.iter_mut().zip(sum) {
            *o = (s / n + (u32::from(*o) * under + 127) / 255).min(255) as u8;
        }
    }
}

/// A triangle (pixels `p`, each corner's nearness `near`) on `sheet` where it is nearer than what
/// `depth` holds: `painted` with its part of its model's pictures (the holes left out), or filled
/// in `colour`.
#[expect(clippy::too_many_arguments, reason = "one triangle, drawn")]
fn fill_nearest(
    sheet: &mut [[u8; 4]],
    depth: &mut [f32],
    (w, h): (usize, usize),
    p: [(f32, f32); 3],
    near: [f32; 3],
    perspective: bool,
    colour: Rgba,
    painted: Option<(&rustgis_data::mesh3d::Skin, Painted)>,
) {
    if p.iter().any(|q| !(q.0.is_finite() && q.1.is_finite())) || near.iter().any(|n| !(*n > 0.0 && n.is_finite())) {
        return;
    }
    let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
    if area.abs() < 1e-6 {
        return;
    }
    let (top, foot) = p.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
    let rows = (top.floor().max(0.0) as usize, (foot.ceil().max(0.0) as usize).min(h));
    let (y0, y1) = rows;
    // How each corner's share changes along a row and from row to row.
    let step = |a: (f32, f32), b: (f32, f32)| (-(b.1 - a.1) / area, (b.0 - a.0) / area);
    let (s0, s1) = (step(p[1], p[2]), step(p[2], p[0]));
    let share = |a: (f32, f32), s: (f32, f32), x: f32, y: f32| (x - a.0) * s.0 + (y - a.1) * s.1;
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        // Only the pixels of this row inside the triangle: where the row crosses its edges.
        let (mut l, mut r) = (f32::INFINITY, f32::NEG_INFINITY);
        for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            if (a.1 <= py && py < b.1) || (b.1 <= py && py < a.1) {
                let x = a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0);
                l = l.min(x);
                r = r.max(x);
            }
        }
        if l > r {
            continue;
        }
        let (x0, x1) = ((l - 0.5).ceil().max(0.0) as usize, ((r - 0.5).ceil().max(0.0) as usize).min(w));
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let (w0, w1) = (share(p[1], s0, px, py), share(p[2], s1, px, py));
            let w2 = 1.0 - w0 - w1;
            let n = w0 * near[0] + w1 * near[1] + w2 * near[2];
            let i = y * w + x;
            let Some(held) = depth.get_mut(i).filter(|d| n > **d) else { continue };
            let c = match &painted {
                None => [colour.r(), colour.g(), colour.b(), 255],
                Some((skin, (uv, tint))) => {
                    let k = if perspective { [w0 * near[0] / n, w1 * near[1] / n, w2 * near[2] / n] } else { [w0, w1, w2] };
                    let c = skin
                        .sample(k[0] * uv[0][0] + k[1] * uv[1][0] + k[2] * uv[2][0], k[0] * uv[0][1] + k[1] * uv[1][1] + k[2] * uv[2][1]);
                    if c[3] < rustgis_data::mesh3d::Skin::CUT {
                        continue;
                    }
                    let by = |v: u8, t: u8| (u32::from(v) * u32::from(t) / 255) as u8;
                    [by(c[0], tint.r()), by(c[1], tint.g()), by(c[2], tint.b()), 255]
                }
            };
            *held = n;
            if let Some(out) = sheet.get_mut(i) {
                *out = c;
            }
        }
    }
}

/// How many times over the triangles drawn may cover the view: past it (the camera among a
/// tree's leaves), the farthest are left out, hidden behind the nearer ones anyway, so a frame
/// stays quick.
const MOST_COVER: f32 = 40.0;

/// The share of a painted triangle that covers what is behind it: a leaf card is mostly the clear
/// background its twig was cut out of.
const PAINTED_COVER: f32 = 0.35;

/// Leaves out the farthest of `tris` (far to near; `corners` gives each one's on screen and the
/// share of it that hides what is behind) where together they would cover a view of `area`
/// pixels more than [`MOST_COVER`] times.
fn nearest_within<T>(tris: &mut Vec<T>, corners: impl Fn(&T) -> ([(f32, f32); 3], f32), area: f32) {
    let budget = MOST_COVER * area.max(1.0);
    let mut covered = 0.0f32;
    let mut cut = 0;
    for (i, t) in tris.iter().enumerate().rev() {
        let ([a, b, c], share) = corners(t);
        covered += (((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs() / 2.0).min(area) * share;
        if covered > budget {
            cut = i + 1;
            break;
        }
    }
    tris.drain(..cut);
}

/// A triangle (pixels) wholly beside, above or below a view `w` × `h`.
fn off_view(p: [(f32, f32); 3], w: f32, h: f32) -> bool {
    p.iter().all(|q| q.0 < 0.0) || p.iter().all(|q| q.0 > w) || p.iter().all(|q| q.1 < 0.0) || p.iter().all(|q| q.1 > h)
}

/// A triangle (pixels) far larger than the view `w` × `h`: one whose corners are at the camera
/// (zoomed into a tree), which would cover the view many times over and hide the rest.
fn too_big(p: [(f32, f32); 3], w: f32, h: f32) -> bool {
    let span = |f: fn(&(f32, f32)) -> f32| {
        let (lo, hi) = p.iter().map(f).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    let most = 3.0 * w.max(h).max(1.0);
    span(|q| q.0) > most || span(|q| q.1) > most
}

/// A triangle (device pixels) filled in `colour`, its edges smoothed.
fn fill_triangle(pm: &mut tiny_skia::Pixmap, [a, b, c]: [(f32, f32); 3], colour: Rgba) {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0, b.1);
    pb.line_to(c.0, c.1);
    pb.close();
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, &crate::paint(colour, 1.0), tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
}

/// A triangle (device pixels `p`) painted with its part of `skin` (its corners there `uv`, 0 to
/// 1) multiplied by `tint`; the skin's holes (a leaf card's clear background) left out.
pub(crate) fn fill_textured(
    pm: &mut tiny_skia::Pixmap,
    p: [(f32, f32); 3],
    uv: [[f32; 2]; 3],
    skin: &rustgis_data::mesh3d::Skin,
    tint: Rgba,
) {
    let (w, h) = (pm.width() as i64, pm.height() as i64);
    if p.iter().any(|q| !(q.0.is_finite() && q.1.is_finite())) {
        return;
    }
    let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
    if area.abs() < 1e-6 {
        return;
    }
    let lo_x = (p.iter().map(|q| q.0).fold(f32::INFINITY, f32::min).floor() as i64).max(0);
    let hi_x = (p.iter().map(|q| q.0).fold(f32::NEG_INFINITY, f32::max).ceil() as i64).min(w - 1);
    let lo_y = (p.iter().map(|q| q.1).fold(f32::INFINITY, f32::min).floor() as i64).max(0);
    let hi_y = (p.iter().map(|q| q.1).fold(f32::NEG_INFINITY, f32::max).ceil() as i64).min(h - 1);
    if lo_x > hi_x || lo_y > hi_y {
        return;
    }
    let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let (tr, tg, tb) = (u32::from(tint.r()), u32::from(tint.g()), u32::from(tint.b()));
    let stride = w as usize;
    let data = pm.data_mut();
    for y in lo_y..=hi_y {
        let py = y as f32 + 0.5;
        // Only the pixels of this row inside the triangle: where the row crosses its edges.
        let (mut l, mut r) = (f32::INFINITY, f32::NEG_INFINITY);
        for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            if (a.1 <= py && py <= b.1) || (b.1 <= py && py <= a.1) {
                if (b.1 - a.1).abs() < 1e-6 {
                    l = l.min(a.0.min(b.0));
                    r = r.max(a.0.max(b.0));
                } else {
                    let x = a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0);
                    l = l.min(x);
                    r = r.max(x);
                }
            }
        }
        if l > r {
            continue;
        }
        let (row_lo, row_hi) = (((l - 0.5).floor() as i64).max(lo_x), ((r + 0.5).ceil() as i64).min(hi_x));
        for x in row_lo..=row_hi {
            let px = x as f32 + 0.5;
            let w0 = edge(p[1], p[2], px, py) / area;
            let w1 = edge(p[2], p[0], px, py) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let u = w0 * uv[0][0] + w1 * uv[1][0] + w2 * uv[2][0];
            let v = w0 * uv[0][1] + w1 * uv[1][1] + w2 * uv[2][1];
            let c = skin.sample(u, v);
            if c[3] < rustgis_data::mesh3d::Skin::CUT {
                continue;
            }
            let i = (y as usize * stride + x as usize) * 4;
            if let Some(out) = data.get_mut(i..i + 4) {
                out[0] = (u32::from(c[0]) * tr / 255) as u8;
                out[1] = (u32::from(c[1]) * tg / 255) as u8;
                out[2] = (u32::from(c[2]) * tb / 255) as u8;
                out[3] = 255;
            }
        }
    }
}

/// One triangle (metres east, north and up) in colour `col`, shaded by the way it faces the light
/// as [`posed`] shades a model's; `None` for one with no area.
pub(crate) fn lit(t: [[f64; 3]; 3], col: Rgba) -> Option<([[f64; 3]; 3], Rgba)> {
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
    clock: f64,
) -> Vec<Standing> {
    // One's own, a metre a unit: their triangles are metres of the point.
    let mut out: Vec<Standing> = meshes(name, ds, model, geoms, rows, |_| 1.0, None, clock)
        .into_iter()
        .map(|m| {
            if m.lift == 0.0 {
                (m.at, m.tris, m.skin)
            } else {
                let lift = m.lift;
                (m.at, std::sync::Arc::new(m.tris.iter().map(|(t, c)| (t.map(|q| [q[0], q[1], q[2] + lift]), *c)).collect()), m.skin)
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
            out.push((p, shape.clone(), None));
        }
    }
    out
}

/// A model standing on a globe's point (longitude/latitude): its triangles (metres east, north
/// and up of it) in their shaded colours, and its pictures.
pub type Standing = (Coord, Posed, Option<SkinPose>);

/// A model's triangle on a globe's view: its corners (logical pixels), its colour, and where it
/// has a picture, the model's place in the list and the triangle's corners on its skin and tint.
pub struct GlobeTriangle {
    pub pts: [(f32, f32); 3],
    pub colour: Rgba,
    pub painted: Option<(usize, [[f32; 2]; 3], Rgba)>,
}

/// The triangles of `models` (from [`local_models`]) standing on the globe `g` of a body
/// `radius_m` metres round, in logical pixels of a view `size` across, far to near. Models over
/// the horizon or off screen are left out; past `budget` triangles, every so many of each model's
/// are kept (the view moving: drawn whole once it stops).
pub fn globe_triangles(g: &rustgis_map::Globe, radius_m: f64, models: &[Standing], size: (f64, f64), budget: usize) -> Vec<GlobeTriangle> {
    let r = radius_m.max(1.0);
    let seen: Vec<(usize, &Standing)> = models
        .iter()
        .enumerate()
        .filter(|(_, (at, posed, _))| {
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
    let total: usize = seen.iter().map(|(_, (_, p, _))| p.len()).sum();
    let step = total.div_ceil(budget.max(1)).max(1);
    let mut tris: Vec<(f64, GlobeTriangle)> = Vec::with_capacity(total / step + 1);
    for (mi, (at, posed, skin)) in seen {
        for (ti, (t, colour)) in posed.iter().enumerate().step_by(step) {
            let vs = t.map(|q| g.to_view_at(*at, q[0] / r, q[1] / r, q[2] / r));
            // A corner behind the camera (looking out from inside a tree) has no place on screen.
            if vs.iter().any(|v| g.ahead(*v) <= 0.0) {
                continue;
            }
            let pts = vs.map(|v| {
                let (x, y) = g.project(v);
                (x as f32, y as f32)
            });
            if pts.iter().any(|p| !(p.0.is_finite() && p.1.is_finite()))
                || too_big(pts, size.0 as f32, size.1 as f32)
                || off_view(pts, size.0 as f32, size.1 as f32)
            {
                continue;
            }
            let mid =
                [(vs[0][0] + vs[1][0] + vs[2][0]) / 3.0, (vs[0][1] + vs[1][1] + vs[2][1]) / 3.0, (vs[0][2] + vs[1][2] + vs[2][2]) / 3.0];
            let painted = skin.as_ref().and_then(|sk| sk.uvs.get(ti)).map(|(uv, tint)| (mi, *uv, *tint));
            tris.push((g.eye_distance(mid), GlobeTriangle { pts, colour: *colour, painted }));
        }
    }
    // Far to near.
    tris.sort_by(|a, b| b.0.total_cmp(&a.0));
    nearest_within(&mut tris, |t| (t.1.pts, if t.1.painted.is_some() { PAINTED_COVER } else { 1.0 }), (size.0 * size.1) as f32);
    tris.into_iter().map(|(_, t)| t).collect()
}

/// Draws [`globe_triangles`], all of them, on `pm` (device pixels, `ppp` a logical one), with
/// their pictures.
pub(crate) fn draw_globe(
    pm: &mut tiny_skia::Pixmap,
    g: &rustgis_map::Globe,
    radius_m: f64,
    models: &[Standing],
    ppp: f64,
    size: (f64, f64),
) {
    let k = ppp as f32;
    for t in globe_triangles(g, radius_m, models, size, usize::MAX) {
        let pts = t.pts.map(|(x, y)| (x * k, y * k));
        let skin = t.painted.and_then(|(mi, uv, tint)| Some((models.get(mi)?.2.as_ref()?.skin()?, uv, tint)));
        match skin {
            Some((skin, uv, tint)) => fill_textured(pm, pts, uv, skin, tint),
            None => fill_triangle(pm, pts, t.colour),
        }
    }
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
                let t: Posed = std::sync::Arc::new(posed(&mesh, 1.0, 0.0).0);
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
        out.push(MeshInstance { at, m_per_unit: mpu, tris, lift: if lift.is_finite() { lift } else { 0.0 }, skin: None });
    }
    (out, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trees planted on a date grow with the clock: none before, small and young after, grown
    /// years later; a mango grows in size, a cashew to its age.
    #[test]
    fn planted_trees_grow_with_the_clock() {
        let mut ds = Dataset::new("t", GeometryType::Point, vec![Field::new("planted", FieldType::Date)]);
        let d = rustgis_data::Date::from_ymd(2015, 6, 1).unwrap();
        ds.push(Some(Geometry::Point(Coord::new(0.0, 0.0))), vec![Value::Date(d)]);
        let geoms: Vec<Option<&Geometry>> = (0..ds.features.len()).map(|r| ds.features.geometry(r)).collect();
        let year = |y: i64| f64::from(rustgis_data::Date::from_ymd(y, 1, 1).unwrap().days()) * 86_400_000.0;
        let tall = |kind: rustgis_map::models::ModelKind, y: i64| {
            let m = PointModel { kind, planted_field: Some("planted".into()), ..PointModel::default() };
            let got = meshes("t", &ds, &m, &geoms, &[true], |_| 1.0, None, year(y));
            got.first().map(|i| i.tris.iter().flat_map(|(t, _)| t.iter().map(|q| q[2])).fold(0.0f64, f64::max))
        };
        for kind in [rustgis_map::models::ModelKind::Cashew, rustgis_map::models::ModelKind::Mango] {
            assert_eq!(tall(kind, 2014), None, "not planted yet");
            let (young, old) = (tall(kind, 2017).unwrap(), tall(kind, 2030).unwrap());
            assert!(young > 0.0 && old > young * 1.5, "{kind:?}: {young} then {old}");
        }
    }

    #[test]
    fn among_the_leaves_a_frame_draws_only_the_nearest_and_skips_what_is_at_the_camera() {
        // 10 000 triangles, each covering half of a 100 × 100 view: far too many to draw.
        let half = [(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)];
        let mut tris: Vec<(usize, [(f32, f32); 3])> = (0..10_000).map(|i| (i, half)).collect();
        nearest_within(&mut tris, |t| (t.1, 1.0), 100.0 * 100.0);
        assert_eq!(tris.len(), (MOST_COVER * 2.0) as usize, "a dozen views' worth, the nearest");
        assert_eq!(tris.last().map(|t| t.0), Some(9_999), "the nearest kept");
        // A triangle with a corner at the camera spans the screen many times over.
        assert!(too_big([(0.0, 0.0), (5000.0, 0.0), (0.0, 10.0)], 800.0, 600.0));
        assert!(!too_big([(0.0, 0.0), (800.0, 0.0), (0.0, 600.0)], 800.0, 600.0));
        // Below the view: not drawn, so not counted against the ones in it.
        assert!(off_view([(10.0, 700.0), (20.0, 650.0), (30.0, 900.0)], 800.0, 600.0));
        assert!(!off_view([(10.0, 500.0), (20.0, 650.0), (30.0, 900.0)], 800.0, 600.0));
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    /// A square 40 m a side, flat at `z`, of one colour.
    fn slab(z: f64, colour: Rgba) -> MeshInstance {
        let (a, b, c, d) = ([-20.0, -20.0, z], [20.0, -20.0, z], [20.0, 20.0, z], [-20.0, 20.0, z]);
        MeshInstance {
            at: Coord::new(50.0, 50.0),
            m_per_unit: 1.0,
            tris: std::sync::Arc::new(vec![([a, b, c], colour), ([a, c, d], colour)]),
            lift: 0.0,
            skin: None,
        }
    }

    #[test]
    fn what_stands_higher_hides_what_is_under_it_whichever_is_drawn_first() {
        let (roof, floor) = (Rgba::new(200, 40, 40, 255), Rgba::new(40, 40, 200, 255));
        let project = |c: Coord, _: f64| Some((c.x as f32, c.y as f32));
        let near = |_: Coord, z: f64| 10.0 + z;
        for order in [[5.0, 1.0], [1.0, 5.0]] {
            // In one layer, and as two layers of one view.
            for together in [true, false] {
                let mut pm = tiny_skia::Pixmap::new(100, 100).expect("a pixmap");
                let mut depth = ModelDepth::default();
                let slabs = order.map(|z| slab(z, if z > 2.0 { roof } else { floor }));
                if together {
                    draw_meshes(&mut pm, &slabs, project, near, true, &mut depth);
                } else {
                    slabs.chunks(1).for_each(|s| draw_meshes(&mut pm, s, project, near, true, &mut depth));
                }
                let p = pm.pixel(50, 50).expect("the middle");
                assert_eq!((p.red(), p.blue(), p.alpha()), (200, 40, 255), "{order:?}, together: {together}");
                assert_eq!(pm.pixel(5, 5).map(|p| p.alpha()), Some(0), "nothing beside them");
            }
        }
    }
}
