//! Layer display effects: blending, masking, display filters, point aggregation and 2.5D
//! extrusion with lighting and shadows.

use serde::{Deserialize, Serialize};

/// How a layer's pixels combine with what's beneath.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Difference,
    SoftLight,
    HardLight,
    ColorDodge,
    ColorBurn,
    Color,
    Luminosity,
}

impl Blend {
    pub const ALL: [Blend; 13] = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Screen,
        Blend::Overlay,
        Blend::Darken,
        Blend::Lighten,
        Blend::Difference,
        Blend::SoftLight,
        Blend::HardLight,
        Blend::ColorDodge,
        Blend::ColorBurn,
        Blend::Color,
        Blend::Luminosity,
    ];
    /// Whether it is one of the modes added later, which an older reader doesn't know.
    pub fn is_newer(self) -> bool {
        use Blend::*;
        matches!(self, SoftLight | HardLight | ColorDodge | ColorBurn | Color | Luminosity)
    }

    pub fn code(self) -> &'static str {
        match self {
            Blend::Normal => "normal",
            Blend::Multiply => "multiply",
            Blend::Screen => "screen",
            Blend::Overlay => "overlay",
            Blend::Darken => "darken",
            Blend::Lighten => "lighten",
            Blend::Difference => "difference",
            Blend::SoftLight => "softLight",
            Blend::HardLight => "hardLight",
            Blend::ColorDodge => "colorDodge",
            Blend::ColorBurn => "colorBurn",
            Blend::Color => "color",
            Blend::Luminosity => "luminosity",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiply",
            Blend::Screen => "Screen",
            Blend::Overlay => "Overlay",
            Blend::Darken => "Darken",
            Blend::Lighten => "Lighten",
            Blend::Difference => "Difference",
            Blend::SoftLight => "Soft Light",
            Blend::HardLight => "Hard Light",
            Blend::ColorDodge => "Color Dodge",
            Blend::ColorBurn => "Color Burn",
            Blend::Color => "Color",
            Blend::Luminosity => "Luminosity",
        }
    }
    pub fn from_code(s: &str) -> Option<Blend> {
        Blend::ALL.into_iter().find(|b| b.code().eq_ignore_ascii_case(s.trim()))
    }
}

/// A scale-dependent filter: between two scales only features matching `where_` draw. When
/// several apply at a scale, a feature must match all of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayFilter {
    pub name: String,
    /// Applies when zoomed in beyond 1:`min_scale` (out-beyond limit), if set.
    #[serde(default)]
    pub min_scale: Option<f64>,
    /// Applies when zoomed out beyond 1:`max_scale` (in-beyond limit), if set.
    #[serde(default)]
    pub max_scale: Option<f64>,
    #[serde(rename = "where")]
    pub where_: String,
}

impl DisplayFilter {
    pub fn applies(&self, scale: f64) -> bool {
        self.min_scale.is_none_or(|m| scale <= m) && self.max_scale.is_none_or(|m| scale >= m)
    }
}

/// A layer shown only where a raster's values are in a range (#3147): read at its first band, as
/// the map draws that raster. Either end may be open. Past an end the layer fades out over
/// `feather` (in the raster's units) instead of being cut; `inside: false` shows it outside the
/// range instead. Where the raster has no value, the layer is hidden either way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueMask {
    /// The raster layer, by name, as a polygon mask names its layer.
    pub raster: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default = "yes")]
    pub inside: bool,
    #[serde(default)]
    pub feather: f64,
}

impl ValueMask {
    /// Why the range can't mask: an end or the feather that is no number, an end past the other,
    /// or a feather below 0.
    pub fn check(&self) -> Result<(), String> {
        if self.min.iter().chain(&self.max).any(|v| !v.is_finite()) {
            return Err("min and max are numbers, or null for an open end".into());
        }
        if let (Some(lo), Some(hi)) = (self.min, self.max)
            && lo > hi
        {
            return Err(format!("min {lo} is above max {hi}"));
        }
        if !(self.feather.is_finite() && self.feather >= 0.0) {
            return Err("feather is 0 or more, in the raster's units".into());
        }
        Ok(())
    }

    /// How much of the layer shows where the raster's value is `v`: 1 in the range, falling to 0
    /// a feather past either end (at once with no feather), the reverse outside; 0 with no value.
    pub fn share(&self, v: f64) -> f64 {
        if !v.is_finite() {
            return 0.0;
        }
        let edge = |past: f64| match past {
            p if p <= 0.0 => 1.0,
            p if self.feather > 0.0 => (1.0 - p / self.feather).max(0.0),
            _ => 0.0,
        };
        let inside = self.min.map_or(1.0, |lo| edge(lo - v)) * self.max.map_or(1.0, |hi| edge(v - hi));
        if self.inside { inside } else { 1.0 - inside }
    }
}

/// Points drawn as bins coloured by how many fall in each.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aggregation {
    pub hexagons: bool,
    /// Bin size in points (a heatmap's radius).
    pub size: f64,
    /// Drawn as a heatmap (QGIS's Heatmap renderer): each point spread over `size` points by a
    /// smooth kernel, the density coloured on a ramp, instead of counted bins.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub heatmap: bool,
}

/// Points raised above the ground in a tilted view (`layer.spikes`): each by a value in metres
/// (a field's, else the point's `z` field, else `height`) times `factor`, on a stem down to the
/// ground, with its value written over the top if `label`. Without stems, a point cloud: a
/// LiDAR survey's returns at their heights. Flat, the points lie on the map as ever.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spikes {
    /// Metres from this numeric field; none: the `z` field, else `height`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default)]
    pub height: f64,
    /// Heights are multiplied by this (exaggeration).
    #[serde(default = "one")]
    pub factor: f64,
    /// A line from the ground up to the point.
    #[serde(default = "yes")]
    pub stem: bool,
    /// The value written over the point.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub label: bool,
}

impl Default for Spikes {
    fn default() -> Self {
        Spikes { field: None, height: 0.0, factor: 1.0, stem: true, label: false }
    }
}

impl Spikes {
    /// Most a spike's metres are multiplied by.
    pub const MAX_FACTOR: f64 = 100_000.0;
    /// The column of `ds` its heights come from: its field, else a `z` field.
    pub fn column(&self, ds: &rustgis_data::Dataset) -> Option<usize> {
        match &self.field {
            Some(f) => ds.field_index(f),
            None => ds.field_index("z").or_else(|| ds.field_index("Z")),
        }
    }
}

/// A glow breathing round each point on screen, each a little out of step with its neighbours
/// (`layer.pulse`): drawn over the map view only, not in exports.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlowPulse {
    /// Seconds for one breath, in and out.
    pub period: f64,
    /// The glow's colour; none: each point's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<crate::Rgba>,
}

impl GlowPulse {
    pub const PERIODS: std::ops::RangeInclusive<f64> = 0.3..=20.0;
}

/// How polygons rise above the map, drawn as an oblique 2.5D view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extrusion {
    /// Height in metres from this field, else `height`.
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub height: f64,
    /// Heights are multiplied by this.
    #[serde(default = "one")]
    pub factor: f64,
    /// Walls facing away from the viewer aren't drawn.
    #[serde(default = "yes")]
    pub face_culling: bool,
    /// Walls are shaded by the way they face the light.
    #[serde(default = "yes")]
    pub lighting: bool,
    /// Extruded shapes cast a shadow on the map.
    #[serde(default)]
    pub shadows: bool,
    /// Base in metres from this field, else `base`: walls rise from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_field: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub base: f64,
    /// The walls' height from this many floors (a numeric field) times `floor_height`, where the
    /// height field gives no number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floors_field: Option<String>,
    /// A floor's height in metres (3 by default).
    #[serde(default = "three", skip_serializing_if = "is_three")]
    pub floor_height: f64,
    /// A pitched roof over the walls; flat without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<crate::roof::Roof>,
    /// A text field of each feature's own 3D shape (a city model's, packed as
    /// [`rustgis_data::mesh3d::Mesh3d::pack`]): a feature with one stands as it, the rest extruded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_field: Option<String>,
    /// Buildings by type (a CityEngine rule per kind): each type's floors, base, roof and colours
    /// over the layer's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<crate::roof::BuildingTypes>,
}

fn three() -> f64 {
    3.0
}

fn is_three(v: &f64) -> bool {
    *v == 3.0
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// The columns of a dataset an extrusion reads, found once per layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExtrusionColumns {
    pub height: Option<usize>,
    pub base: Option<usize>,
    pub floors: Option<usize>,
    pub roof: crate::roof::RoofColumns,
    pub kind: Option<usize>,
    pub mesh: Option<usize>,
}

impl Default for Extrusion {
    fn default() -> Self {
        Self {
            field: None,
            height: 0.0,
            factor: 1.0,
            face_culling: true,
            lighting: true,
            shadows: false,
            base_field: None,
            base: 0.0,
            floors_field: None,
            floor_height: 3.0,
            roof: None,
            types: None,
            mesh_field: None,
        }
    }
}

impl Extrusion {
    /// The columns of `ds` this extrusion reads; find them once, then use `metres_at`.
    pub fn columns(&self, ds: &rustgis_data::Dataset) -> ExtrusionColumns {
        ExtrusionColumns {
            height: self.field.as_deref().and_then(|f| ds.field_index(f)),
            base: self.base_field.as_deref().and_then(|f| ds.field_index(f)),
            floors: self.floors_field.as_deref().and_then(|f| ds.field_index(f)),
            roof: self.roof.as_ref().map(|r| r.columns(ds)).unwrap_or_default(),
            kind: self.types.as_ref().and_then(|t| ds.field_index(&t.field)),
            mesh: self.mesh_field.as_deref().and_then(|f| ds.field_index(f)),
        }
    }

    /// How high (metres) feature `row` of `ds` is extruded, with its columns `c` found already:
    /// its height field, else `height`, times `factor`.
    pub fn metres_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ExtrusionColumns) -> f64 {
        c.height
            .and_then(|i| ds.value(row, i).as_f64())
            .filter(|v| v.is_finite())
            .or_else(|| self.floors_at(ds, row, c).map(|n| n * self.floor_metres()))
            .or_else(|| {
                let t = self.kind_at(ds, row, c)?;
                let fh = t.floor_height.filter(|h| h.is_finite()).map_or(self.floor_metres(), |h| h.clamp(0.5, 100.0));
                t.floors.filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.min(1000.0) * fh)
            })
            .unwrap_or(self.height)
            * self.factor
    }

    /// A floor's height in metres, within 0.5 to 100.
    pub fn floor_metres(&self) -> f64 {
        if self.floor_height.is_finite() { self.floor_height.clamp(0.5, 100.0) } else { 3.0 }
    }

    /// Feature `row`'s number of floors from its floors field (0 to 1,000).
    pub fn floors_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ExtrusionColumns) -> Option<f64> {
        c.floors.and_then(|i| ds.value(row, i).as_f64()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v.min(1000.0))
    }

    /// Feature `row`'s building type, when the layer draws buildings by type.
    pub fn kind_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ExtrusionColumns) -> Option<&crate::roof::BuildingType> {
        self.types.as_ref()?.of(ds, row, c.kind)
    }

    /// Feature `row`'s walls' colour from its building type.
    pub fn walls_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ExtrusionColumns) -> Option<crate::Rgba> {
        self.kind_at(ds, row, c)?.walls
    }

    /// Feature `row`'s roof: its shape, its height in metres times `factor` (`None`: from the
    /// pitch), the slope, whether the ridge runs across, and its colour; `None` for a flat one. Its
    /// building type's roof comes first, then the layer's.
    pub fn roof_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ExtrusionColumns) -> Option<crate::roof::RoofAt> {
        use crate::roof::{Roof, RoofAt, RoofShape};
        let r = self.roof.as_ref();
        // A feature's own roof field (OSM's roof:shape) comes before its type's roof.
        let own = r.zip(c.roof.shape.and_then(|i| RoofShape::parse(&ds.value(row, i).to_string())));
        if let Some((r, shape)) = own {
            if shape == RoofShape::Flat {
                return None;
            }
            let pitch = self.kind_at(ds, row, c).and_then(|t| t.pitch).map_or(r.slope(), |p| Roof { pitch: p, ..Roof::default() }.slope());
            return Some(RoofAt {
                shape,
                metres: r.metres_at(ds, row, c.roof).map(|m| m * self.factor),
                slope: pitch,
                across: r.across,
                color: self.kind_at(ds, row, c).and_then(|t| t.roof_color).or(r.color),
            });
        }
        if let Some(t) = self.kind_at(ds, row, c)
            && let Some(shape) = t.roof
        {
            if shape == RoofShape::Flat {
                return None;
            }
            let pitch = Roof { pitch: t.pitch.unwrap_or(30.0), ..Roof::default() };
            return Some(RoofAt {
                shape,
                metres: None,
                slope: pitch.slope(),
                across: r.is_some_and(|r| r.across),
                color: t.roof_color.or(r.and_then(|r| r.color)),
            });
        }
        let r = r?;
        let shape = r.shape_at(ds, row, c.roof);
        if shape == RoofShape::Flat {
            return None;
        }
        Some(RoofAt {
            shape,
            metres: r.metres_at(ds, row, c.roof).map(|m| m * self.factor),
            slope: r.slope(),
            across: r.across,
            color: r.color,
        })
    }

    /// How high (metres) the walls of feature `row` of `ds` start: its base field, else `base`
    /// when the value is no number (empty, or text that isn't one), like the height; times
    /// `factor`, with its columns `c` found already. The result is 0 when it is no finite number
    /// or negative.
    pub fn base_metres_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ExtrusionColumns) -> f64 {
        let b = c
            .base
            .and_then(|i| ds.value(row, i).as_f64())
            .filter(|v| v.is_finite())
            .or_else(|| self.kind_at(ds, row, c).and_then(|t| t.base).filter(|v| v.is_finite()))
            .unwrap_or(self.base)
            * self.factor;
        if b.is_finite() && b > 0.0 { b } else { 0.0 }
    }
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// A drop shadow drawn under a layer (QGIS's Draw Effects › Drop Shadow): the layer's shape in a
/// colour, moved and softened.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropShadow {
    pub color: crate::Rgba,
    /// Offset right and down, in points.
    #[serde(default = "shadow_offset")]
    pub offset_x: f32,
    #[serde(default = "shadow_offset")]
    pub offset_y: f32,
    /// Blur radius in points.
    #[serde(default = "shadow_blur")]
    pub blur: f32,
}

fn shadow_offset() -> f32 {
    2.0
}

fn shadow_blur() -> f32 {
    2.5
}

impl DropShadow {
    /// QGIS's default: dark grey at about half opacity, 2 points right and down, blurred 2.5.
    pub fn standard() -> Self {
        DropShadow { color: crate::Rgba::new(0, 0, 0, 140), offset_x: 2.0, offset_y: 2.0, blur: 2.5 }
    }

    /// Its numbers brought into range (from a project file or a command).
    pub fn clamped(self) -> Self {
        let c = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        DropShadow {
            color: self.color,
            offset_x: c(self.offset_x, -50.0, 50.0),
            offset_y: c(self.offset_y, -50.0, 50.0),
            blur: c(self.blur, 0.0, 30.0),
        }
    }
}

/// The most classes one layer gives a dash pattern of their own.
pub const MAX_CLASS_DASHES: usize = 256;
/// How far a layer's symbols may be offset each way (points).
pub const MAX_SYMBOL_OFFSET: f32 = 100.0;

/// More of how a layer is drawn, as QGIS's symbol settings and Draw Effects have it: a polygon
/// outline's join, the whole drawing offset (right and down, points), an outer glow round it
/// (a shadow not moved, its blur the glow's spread) and a polygon outline dash per class (by
/// [`crate::symbology::Renderer::class_key`]). The default draws as before.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawExtras {
    #[serde(skip_serializing_if = "is_round")]
    pub outline_join: crate::LineJoin,
    #[serde(skip_serializing_if = "is_zero_offset")]
    pub offset: [f32; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<DropShadow>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub class_dashes: std::collections::BTreeMap<String, crate::symbology::Dash>,
}

fn is_round(j: &crate::LineJoin) -> bool {
    *j == crate::LineJoin::Round
}

fn is_zero_offset(o: &[f32; 2]) -> bool {
    o[0] == 0.0 && o[1] == 0.0
}

impl DrawExtras {
    /// Whether it draws as a layer without it does.
    pub fn is_default(&self) -> bool {
        *self == DrawExtras::default()
    }

    /// Whether it is drawn on its own and composited: offset or glowing.
    pub fn composited(&self) -> bool {
        self.glow.is_some() || !is_zero_offset(&self.offset)
    }

    /// Read leniently from a project file: what doesn't read is left at its default, numbers
    /// brought into range, at most [`MAX_CLASS_DASHES`] class dashes.
    pub fn read(v: &serde_json::Value) -> DrawExtras {
        let mut out = DrawExtras::default();
        if let Some(j) = v.get("outlineJoin").and_then(|j| serde_json::from_value::<crate::LineJoin>(j.clone()).ok()) {
            out.outline_join = j;
        }
        if let Some([x, y]) = v.get("offset").and_then(|o| serde_json::from_value::<[f64; 2]>(o.clone()).ok()) {
            let c = |v: f64| if v.is_finite() { (v as f32).clamp(-MAX_SYMBOL_OFFSET, MAX_SYMBOL_OFFSET) } else { 0.0 };
            out.offset = [c(x), c(y)];
        }
        out.glow = v.get("glow").and_then(|g| serde_json::from_value::<DropShadow>(g.clone()).ok()).map(|g| DropShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            ..g.clamped()
        });
        if let Some(map) = v.get("classDashes").and_then(serde_json::Value::as_object) {
            for (k, steps) in map.iter().take(MAX_CLASS_DASHES) {
                let steps: Vec<f32> =
                    steps.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default();
                if let Some(d) = crate::symbology::Dash::new(&steps) {
                    out.class_dashes.insert(k.clone(), d);
                }
            }
        }
        out
    }
}

impl<'de> Deserialize<'de> for DrawExtras {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(DrawExtras::read(&serde_json::Value::deserialize(d)?))
    }
}

#[cfg(test)]
mod value_mask_tests {
    use super::ValueMask;

    fn mask(min: Option<f64>, max: Option<f64>, inside: bool, feather: f64) -> ValueMask {
        ValueMask { raster: "slope".into(), min, max, inside, feather }
    }

    #[test]
    fn a_layer_fades_out_a_feather_past_either_end() {
        let m = mask(Some(20.0), Some(40.0), true, 5.0);
        let shares = [10.0, 15.0, 17.5, 20.0, 30.0, 40.0, 42.5, 45.0, 50.0].map(|v| m.share(v));
        assert_eq!(shares, [0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 0.5, 0.0, 0.0]);
        let outside = ValueMask { inside: false, ..m.clone() };
        assert_eq!([17.5, 30.0, 50.0].map(|v| outside.share(v)), [0.5, 0.0, 1.0], "the reverse outside");
        let cut = mask(Some(25.0), None, true, 0.0);
        assert_eq!([24.999, 25.0, 1e9].map(|v| cut.share(v)), [0.0, 1.0, 1.0], "no feather: cut at the end, the other open");
        for m in [m, outside, cut, mask(None, None, false, 0.0)] {
            assert_eq!(m.share(f64::NAN), 0.0, "no value hides the layer either way");
        }
    }

    #[test]
    fn a_saved_value_mask_reads_back_and_its_defaults_are_inside_with_no_feather() {
        let m = mask(Some(300.0), None, false, 50.0);
        assert_eq!(serde_json::from_str::<ValueMask>(&serde_json::to_string(&m).unwrap()).unwrap(), m);
        let plain: ValueMask = serde_json::from_str(r#"{"raster":"dem"}"#).unwrap();
        assert_eq!(plain, ValueMask { raster: "dem".into(), min: None, max: None, inside: true, feather: 0.0 });
    }
}

#[cfg(test)]
mod extrusion_tests {
    use super::*;
    use rustgis_data::{Dataset, Field, FieldType, GeometryType, Value};

    fn rows(values: Vec<Value>) -> Dataset {
        let mut ds = Dataset::new("b", GeometryType::Polygon, vec![Field::new("b", FieldType::Double)]);
        for v in values {
            ds.push(None, vec![v]);
        }
        ds
    }

    #[test]
    fn a_base_comes_from_its_field_else_the_constant_times_the_factor() {
        let ds = rows(vec![Value::Float(10.0), Value::Null, Value::Text("4".into())]);
        let x = Extrusion { base_field: Some("b".into()), base: 3.0, factor: 2.0, ..Extrusion::default() };
        assert_eq!(x.base_metres_at(&ds, 0, x.columns(&ds)), 20.0, "from the field, with the factor");
        assert_eq!(x.base_metres_at(&ds, 1, x.columns(&ds)), 6.0, "no value: the constant, with the factor");
        assert_eq!(x.base_metres_at(&ds, 2, x.columns(&ds)), 8.0, "a number in text");
        let constant = Extrusion { base: 5.0, ..Extrusion::default() };
        assert_eq!(constant.base_metres_at(&ds, 0, constant.columns(&ds)), 5.0, "no field: the constant");
        let unknown = Extrusion { base_field: Some("nope".into()), base: 5.0, ..Extrusion::default() };
        assert_eq!(unknown.base_metres_at(&ds, 0, unknown.columns(&ds)), 5.0, "a field the layer lacks: the constant");
        assert_eq!(
            {
                let none = Extrusion::default();
                none.base_metres_at(&ds, 0, none.columns(&ds))
            },
            0.0,
            "no base: the ground"
        );
    }

    #[test]
    fn a_base_that_is_no_number_or_is_negative_is_the_ground() {
        let ds = rows(vec![Value::Text("tall".into()), Value::Float(f64::NAN), Value::Null, Value::Float(-4.0)]);
        let x = Extrusion { base_field: Some("b".into()), ..Extrusion::default() };
        for row in 0..4 {
            assert_eq!(x.base_metres_at(&ds, row, x.columns(&ds)), 0.0, "row {row}");
        }
        for (base, factor) in [(-1.0, 1.0), (f64::NAN, 1.0), (f64::INFINITY, 1.0), (5.0, -1.0), (5.0, f64::NAN)] {
            let x = Extrusion { base, factor, ..Extrusion::default() };
            assert_eq!(x.base_metres_at(&ds, 0, x.columns(&ds)), 0.0, "base {base}, factor {factor}");
        }
    }

    #[test]
    fn a_saved_extrusion_keeps_its_base_and_an_older_one_has_none() {
        let x = Extrusion { height: 30.0, base_field: Some("floor".into()), base: 12.5, ..Extrusion::default() };
        let back: Extrusion = serde_json::from_str(&serde_json::to_string(&x).unwrap()).unwrap();
        assert_eq!(back, x);
        let plain = serde_json::to_string(&Extrusion::default()).unwrap();
        assert!(!plain.contains("base"), "no base, no keys: {plain}");
        let old: Extrusion =
            serde_json::from_str(r#"{"field":"h","height":5.0,"factor":2.0,"face_culling":true,"lighting":false}"#).unwrap();
        assert_eq!((old.base_field, old.base), (None, 0.0));
        assert_eq!((old.field.as_deref(), old.height, old.factor, old.lighting), (Some("h"), 5.0, 2.0, false));
    }
}
