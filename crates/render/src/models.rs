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
/// bases and tops, the extrusion that reads them, and each part's colour.
pub(crate) struct ModelScene {
    pub ds: Dataset,
    pub x: Extrusion,
    pub colors: Vec<Rgba>,
    /// The points left out past [`MAX_MODELS`].
    pub skipped: usize,
}

impl ModelScene {
    /// Part `row`'s symbol: `base`'s, filled with its colour and outlined a shade darker.
    pub fn symbol(&self, base: &Symbol, row: usize) -> Symbol {
        let fill = self.colors.get(row).copied().unwrap_or(base.fill);
        Symbol { fill, stroke: fill.shade(0.6), stroke_width: 0.5, ..base.clone() }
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
    ModelScene { ds: out, x, colors, skipped }
}
