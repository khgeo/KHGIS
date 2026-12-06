//! Pitched roofs on extruded buildings, as CityEngine, ArcGIS Pro's procedural rules and
//! OSM's 3D renderers draw them: gable, hip, pyramid, shed and mansard roofs over any footprint.
//!
//! Every roof here is the lowest of a few planes over the footprint's minimum-area rectangle
//! (its long side the ridge's way, or across it): a gable is two planes meeting at the ridge, a hip
//! four, a mansard four steep ones capped by a flat one. So each face is flat (the part of the
//! footprint where its plane is the lowest), any footprint gets a roof that closes over it, and the
//! walls rise to meet the roof along their tops (a gable's end walls), with no straight skeleton.
//! Heights are above the walls' top, in the units of the points given (so the same code serves
//! the flat map's pixels, a tilted view's ground pixels and the GPU's map units).

use serde::{Deserialize, Serialize};

/// A roof's shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoofShape {
    #[default]
    Flat,
    Gable,
    Hip,
    Pyramid,
    Shed,
    Mansard,
}

impl RoofShape {
    pub const ALL: [RoofShape; 6] = [Self::Flat, Self::Gable, Self::Hip, Self::Pyramid, Self::Shed, Self::Mansard];

    pub fn name(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Gable => "gable",
            Self::Hip => "hip",
            Self::Pyramid => "pyramid",
            Self::Shed => "shed",
            Self::Mansard => "mansard",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Gable => "Gable",
            Self::Hip => "Hip",
            Self::Pyramid => "Pyramid",
            Self::Shed => "Shed",
            Self::Mansard => "Mansard",
        }
    }

    /// The shape a field's text names: its name, OSM's `roof:shape` values (gabled, hipped,
    /// pyramidal, skillion…) or Khmer.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        Some(match s.as_str() {
            "flat" | "none" | "ផ្ទាល់" | "រាបស្មើ" => Self::Flat,
            "gable" | "gabled" | "saltbox" | "ពីរជ្រុង" | "ដំបូលពីរជ្រុង" => Self::Gable,
            "hip" | "hipped" | "half-hipped" | "side_hipped" | "បួនជ្រុង" | "ដំបូលបួនជ្រុង" => {
                Self::Hip
            }
            "pyramid" | "pyramidal" | "dome" | "onion" | "cone" | "conical" | "ពីរ៉ាមីត" => Self::Pyramid,
            "shed" | "skillion" | "lean-to" | "monopitch" | "មួយជ្រុង" => Self::Shed,
            "mansard" | "gambrel" | "round" | "ម៉ង់សារ" => Self::Mansard,
            _ => return None,
        })
    }
}

/// How an extruded layer's features are roofed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Roof {
    #[serde(default)]
    pub shape: RoofShape,
    /// Each feature's shape from this text field (as [`RoofShape::parse`] reads it), else `shape`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape_field: Option<String>,
    /// The roof's height above the walls in metres, else from `pitch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Each feature's roof height (metres) from this numeric field, else `height`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_field: Option<String>,
    /// The slope in degrees, when no height is given.
    #[serde(default = "thirty")]
    pub pitch: f64,
    /// The ridge runs across the footprint (along its short side) rather than along it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub across: bool,
    /// The roof's own colour (tiles, metal), else the walls'.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<crate::Rgba>,
}

fn thirty() -> f64 {
    30.0
}

impl Default for Roof {
    fn default() -> Self {
        Self { shape: RoofShape::Gable, shape_field: None, height: None, height_field: None, pitch: 30.0, across: false, color: None }
    }
}

/// The columns of a dataset a roof reads, found once per layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct RoofColumns {
    pub shape: Option<usize>,
    pub height: Option<usize>,
}

impl Roof {
    pub fn columns(&self, ds: &rustgis_data::Dataset) -> RoofColumns {
        RoofColumns {
            shape: self.shape_field.as_deref().and_then(|f| ds.field_index(f)),
            height: self.height_field.as_deref().and_then(|f| ds.field_index(f)),
        }
    }

    /// Feature `row`'s shape: its field's, else the roof's.
    pub fn shape_at(&self, ds: &rustgis_data::Dataset, row: usize, c: RoofColumns) -> RoofShape {
        c.shape.and_then(|i| RoofShape::parse(&ds.value(row, i).to_string())).unwrap_or(self.shape)
    }

    /// Feature `row`'s roof height in metres, `None` to take it from the pitch.
    pub fn metres_at(&self, ds: &rustgis_data::Dataset, row: usize, c: RoofColumns) -> Option<f64> {
        c.height
            .and_then(|i| ds.value(row, i).as_f64())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .or(self.height)
            .filter(|v| v.is_finite() && *v >= 0.0)
    }

    /// The slope's tangent, within 1° to 75°.
    pub fn slope(&self) -> f64 {
        let p = if self.pitch.is_finite() { self.pitch.clamp(1.0, 75.0) } else { 30.0 };
        p.to_radians().tan()
    }
}

/// A kind of building, as a CityEngine rule makes it: how many floors and how high, what it stands
/// on, its roof and its colours. Each left out takes the layer's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildingType {
    /// The values of the type field it matches (any case): its name, and others (Khmer, OSM's
    /// `building=` tags).
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floors: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_height: Option<f64>,
    /// Metres it stands above the ground (a stilt house's posts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<RoofShape>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walls: Option<crate::Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof_color: Option<crate::Rgba>,
}

/// Buildings drawn by their type: a text field's value picks each feature's [`BuildingType`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildingTypes {
    pub field: String,
    pub types: Vec<BuildingType>,
}

/// The most building types a layer keeps.
pub const MAX_BUILDING_TYPES: usize = 100;

impl BuildingTypes {
    /// The type of feature `row` of `ds`, its type field's column `col` found already.
    pub fn of(&self, ds: &rustgis_data::Dataset, row: usize, col: Option<usize>) -> Option<&BuildingType> {
        let v = ds.value(row, col?).to_string();
        let v = v.trim();
        if v.is_empty() {
            return None;
        }
        self.types.iter().find(|t| t.names.iter().any(|n| n.trim().eq_ignore_ascii_case(v) || n.trim() == v))
    }
}

/// Cambodia's common buildings, as KHGIS draws them by default: names in English, Khmer and
/// OpenStreetMap's `building=` values.
pub fn khmer_building_types() -> Vec<BuildingType> {
    let c = |h: &str| crate::Rgba::from_hex(h);
    let t =
        |names: &[&str], floors: f64, fh: f64, base: Option<f64>, roof: RoofShape, pitch: f64, walls: &str, roof_c: &str| BuildingType {
            names: names.iter().map(|n| n.to_string()).collect(),
            floors: Some(floors),
            floor_height: Some(fh),
            base,
            roof: Some(roof),
            pitch: Some(pitch),
            walls: c(walls),
            roof_color: c(roof_c),
        };
    vec![
        t(&["shophouse", "ផ្ទះល្វែង", "terrace", "retail"], 3.0, 3.6, None, RoofShape::Gable, 25.0, "#E9DCC0", "#B5533C"),
        t(&["villa", "វីឡា", "detached"], 2.0, 3.3, None, RoofShape::Hip, 30.0, "#F4F1E8", "#8E3B2E"),
        t(&["stilt house", "ផ្ទះឈើ", "ផ្ទះខ្មែរ", "ផ្ទះលើសសរ", "hut", "cabin"], 1.0, 3.0, Some(2.5), RoofShape::Gable, 40.0, "#9A6A3C", "#6E3A22"),
        t(&["house", "ផ្ទះ", "residential", "semidetached_house", "farm"], 1.0, 3.2, None, RoofShape::Gable, 30.0, "#EDE3D1", "#A5482F"),
        t(
            &["pagoda", "វត្ត", "វិហារ", "temple", "religious", "monastery", "church", "mosque"],
            1.0,
            8.0,
            Some(1.2),
            RoofShape::Gable,
            45.0,
            "#F3E3A6",
            "#D9822B",
        ),
        t(&["school", "សាលារៀន", "university", "college", "kindergarten"], 2.0, 3.6, None, RoofShape::Hip, 25.0, "#F2E2B6", "#A0452E"),
        t(
            &["apartment", "អគារ", "ខុនដូ", "apartments", "condo", "hotel", "office", "commercial"],
            12.0,
            3.2,
            None,
            RoofShape::Flat,
            0.0,
            "#C9CED6",
            "#9EA4AB",
        ),
        t(&["market", "ផ្សារ", "marketplace", "supermarket"], 1.0, 6.0, None, RoofShape::Hip, 18.0, "#D8D2C4", "#8F989E"),
        t(&["warehouse", "ឃ្លាំង", "industrial", "factory", "រោងចក្រ"], 1.0, 8.0, None, RoofShape::Gable, 12.0, "#C4C8CC", "#7D868C"),
        t(&["government", "ក្រសួង", "public", "civic", "hospital", "មន្ទីរពេទ្យ"], 3.0, 3.8, None, RoofShape::Hip, 28.0, "#F1EBDD", "#9C3F2B"),
    ]
}

/// A feature's roof as drawn: its shape, its height in metres (`None`: from the slope), the
/// slope's tangent, whether the ridge runs across, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoofAt {
    pub shape: RoofShape,
    pub metres: Option<f64>,
    pub slope: f64,
    pub across: bool,
    pub color: Option<crate::Rgba>,
}

/// A plane `z = a·x + b·y + c` over the footprint.
pub type Plane = [f64; 3];

fn at(p: &Plane, x: f64, y: f64) -> f64 {
    p[0] * x + p[1] * y + p[2]
}

/// A roof over one footprint: the lowest of its planes, never below 0.
#[derive(Clone, Debug, PartialEq)]
pub struct RoofPlanes {
    pub planes: Vec<Plane>,
    /// Its ridge's height (the highest the roof reaches).
    pub top: f64,
}

/// A flat face of a roof: its corners with their heights above the walls, and its plane's slope
/// (`a`, `b`: how much it rises per unit of x and of y).
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub points: Vec<[f64; 3]>,
    pub slope: [f64; 2],
    /// Its triangles, as indices into `points`.
    pub triangles: Vec<[usize; 3]>,
}

/// The most points a footprint's rectangle is searched over; past it the longest edge gives the
/// rectangle's way.
const MAX_HULL_SEARCH: usize = 512;

/// The minimum-area rectangle around `ring`: its centre, the unit vector of its long side, and
/// its half length and half width.
pub fn min_rectangle(ring: &[(f64, f64)]) -> Option<((f64, f64), (f64, f64), f64, f64)> {
    let pts: Vec<(f64, f64)> = ring.iter().copied().filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
    if pts.len() < 3 {
        return None;
    }
    let hull = convex_hull(&pts);
    if hull.len() < 3 {
        return None;
    }
    let dirs: Vec<(f64, f64)> = if hull.len() <= MAX_HULL_SEARCH {
        (0..hull.len())
            .filter_map(|i| Some((*hull.get(i)?, *hull.get((i + 1) % hull.len())?)))
            .map(|(a, b)| (b.0 - a.0, b.1 - a.1))
            .collect()
    } else {
        let longest = (0..hull.len())
            .filter_map(|i| Some((*hull.get(i)?, *hull.get((i + 1) % hull.len())?)))
            .map(|(a, b)| (b.0 - a.0, b.1 - a.1))
            .max_by(|p, q| p.0.hypot(p.1).total_cmp(&q.0.hypot(q.1)))?;
        vec![longest]
    };
    let mut best: Option<(f64, (f64, f64), (f64, f64), (f64, f64))> = None;
    for (dx, dy) in dirs {
        let l = dx.hypot(dy);
        if !(l > 0.0 && l.is_finite()) {
            continue;
        }
        let e = (dx / l, dy / l);
        let (mut u0, mut u1, mut v0, mut v1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for p in &hull {
            let (u, v) = (p.0 * e.0 + p.1 * e.1, -p.0 * e.1 + p.1 * e.0);
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        let area = (u1 - u0) * (v1 - v0);
        if best.as_ref().is_none_or(|b| area < b.0) {
            best = Some((area, e, (u0, u1), (v0, v1)));
        }
    }
    let (_, e, (u0, u1), (v0, v1)) = best?;
    let (cu, cv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let centre = (cu * e.0 - cv * e.1, cu * e.1 + cv * e.0);
    let (hu, hv) = ((u1 - u0) / 2.0, (v1 - v0) / 2.0);
    // The long side's way.
    if hu >= hv { Some((centre, e, hu, hv)) } else { Some((centre, (-e.1, e.0), hv, hu)) }
}

fn convex_hull(pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The roof of `shape` over the footprint `ring`: `height` above the walls (units of the points),
/// else as high as `slope` (rise per unit) takes it from the eaves to the ridge; the ridge along the
/// footprint's long side, or `across` it. `None` for a flat roof or a footprint with no area.
pub fn planes(ring: &[(f64, f64)], shape: RoofShape, height: Option<f64>, slope: f64, across: bool) -> Option<RoofPlanes> {
    if shape == RoofShape::Flat {
        return None;
    }
    let (c, e, mut hl, mut hw) = min_rectangle(ring)?;
    let (mut eu, mut ev) = (e, (-e.1, e.0));
    if across {
        std::mem::swap(&mut hl, &mut hw);
        std::mem::swap(&mut eu, &mut ev);
    }
    if !(hw > 0.0 && hl > 0.0 && hw.is_finite() && hl.is_finite()) {
        return None;
    }
    let slope = if slope.is_finite() && slope > 0.0 { slope } else { 30f64.to_radians().tan() };
    let h = match height {
        Some(h) if h.is_finite() && h >= 0.0 => h,
        _ => match shape {
            RoofShape::Shed => 2.0 * hw * slope,
            RoofShape::Mansard => hw * slope * 0.6,
            _ => hw * slope,
        },
    };
    if !(h > 0.0 && h.is_finite()) {
        return None;
    }
    // In the rectangle's frame (u along the ridge, v across it), each plane is z = α·u + β·v + γ.
    let frame = |alpha: f64, beta: f64, gamma: f64| -> Plane {
        let (cu, cv) = (c.0 * eu.0 + c.1 * eu.1, c.0 * ev.0 + c.1 * ev.1);
        [alpha * eu.0 + beta * ev.0, alpha * eu.1 + beta * ev.1, gamma - alpha * cu - beta * cv]
    };
    let planes = match shape {
        RoofShape::Flat => return None,
        RoofShape::Gable => vec![frame(0.0, -h / hw, h), frame(0.0, h / hw, h)],
        RoofShape::Hip => {
            let s = h / hw;
            vec![frame(0.0, -s, s * hw), frame(0.0, s, s * hw), frame(-s, 0.0, s * hl), frame(s, 0.0, s * hl)]
        }
        RoofShape::Pyramid => vec![frame(0.0, -h / hw, h), frame(0.0, h / hw, h), frame(-h / hl, 0.0, h), frame(h / hl, 0.0, h)],
        RoofShape::Shed => vec![frame(0.0, -h / (2.0 * hw), h / 2.0)],
        RoofShape::Mansard => {
            // Steep sides up to a third of the way in, then flat.
            let s = h / (hw / 3.0);
            vec![frame(0.0, -s, s * hw), frame(0.0, s, s * hw), frame(-s, 0.0, s * hl), frame(s, 0.0, s * hl), [0.0, 0.0, h]]
        }
    };
    if planes.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    Some(RoofPlanes { planes, top: h })
}

impl RoofPlanes {
    /// The roof's height over `(x, y)`.
    pub fn z(&self, x: f64, y: f64) -> f64 {
        self.planes.iter().map(|p| at(p, x, y)).fold(f64::INFINITY, f64::min).clamp(0.0, self.top)
    }

    /// The roof's faces over the footprint `ring`: each plane over the part where it is the lowest.
    pub fn faces(&self, ring: &[(f64, f64)]) -> Vec<Face> {
        let mut out = Vec::new();
        for (i, p) in self.planes.iter().enumerate() {
            let mut poly: Vec<(f64, f64)> = ring.to_vec();
            if poly.len() > 1 && poly.first() == poly.last() {
                poly.pop();
            }
            for (j, q) in self.planes.iter().enumerate() {
                if i == j {
                    continue;
                }
                // Keep where p ≤ q (ties go to the first plane, so no face is drawn twice).
                let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
                let tie = if j < i { -1e-9 } else { 1e-9 };
                poly = clip(&poly, |x, y| at(&d, x, y) - tie * (1.0 + p[2].abs()));
                if poly.len() < 3 {
                    break;
                }
            }
            if poly.len() < 3 || area2(&poly).abs() < 1e-12 {
                continue;
            }
            let triangles = triangulate(&poly);
            let points = poly.iter().map(|&(x, y)| [x, y, at(p, x, y).clamp(0.0, self.top)]).collect();
            out.push(Face { points, slope: [p[0], p[1]], triangles });
        }
        out
    }

    /// The roof's height along the edge from `a` to `b`: `(t, z)` from `t = 0` to `1`, with every
    /// bend where the lowest plane changes.
    pub fn along(&self, a: (f64, f64), b: (f64, f64)) -> Vec<(f64, f64)> {
        let za: Vec<f64> = self.planes.iter().map(|p| at(p, a.0, a.1)).collect();
        let zb: Vec<f64> = self.planes.iter().map(|p| at(p, b.0, b.1)).collect();
        let mut ts = vec![0.0, 1.0];
        for i in 0..za.len() {
            for j in i + 1..za.len() {
                let (d0, d1) = (za[i] - za[j], zb[i] - zb[j]);
                let den = d0 - d1;
                if den.abs() > 1e-12 {
                    let t = d0 / den;
                    if t > 1e-9 && t < 1.0 - 1e-9 {
                        ts.push(t);
                    }
                }
            }
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
        ts.into_iter().map(|t| (t, self.z(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))).collect()
    }

    /// The part of the wall from `a` to `b` that rises above the eaves to meet the roof (a gable's
    /// end): its outline from `a` and `b` at the walls' top, back along the roof; `None` where the
    /// roof meets the wall at the eaves all the way.
    pub fn gable(&self, a: (f64, f64), b: (f64, f64)) -> Option<Vec<[f64; 3]>> {
        let prof = self.along(a, b);
        let scale = self.top.max(1e-12);
        if prof.iter().all(|(_, z)| *z <= scale * 1e-6) {
            return None;
        }
        let mut pts = vec![[a.0, a.1, 0.0], [b.0, b.1, 0.0]];
        for &(t, z) in prof.iter().rev() {
            pts.push([a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, z]);
        }
        Some(pts)
    }
}

/// The most corners a face is cut into triangles by ear clipping; past it, a fan.
const MAX_EAR_CLIPPING: usize = 2000;

/// A simple polygon's triangles (ear clipping), as indices into it.
pub fn triangulate(poly: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n > MAX_EAR_CLIPPING {
        return (1..n - 1).map(|i| [0, i, i + 1]).collect();
    }
    let ccw = area2(poly) > 0.0;
    let pt = |i: usize| poly.get(i).copied().unwrap_or((0.0, 0.0));
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let convex = |a: usize, b: usize, c: usize| {
        let k = cross(pt(a), pt(b), pt(c));
        if ccw { k > 0.0 } else { k < 0.0 }
    };
    let inside = |p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        let (d1, d2, d3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    };
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for k in 0..m {
            let (a, b, c) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            if !convex(a, b, c) {
                continue;
            }
            let ear = idx.iter().all(|&q| q == a || q == b || q == c || !inside(pt(q), pt(a), pt(b), pt(c)));
            if ear {
                out.push([a, b, c]);
                cut = Some(k);
                break;
            }
        }
        match cut {
            Some(k) => {
                idx.remove(k);
            }
            // Degenerate (collinear or touching) corners: a fan over what is left.
            None => {
                let first = idx[0];
                out.extend(idx.windows(2).skip(1).map(|w| [first, w[0], w[1]]));
                return out;
            }
        }
    }
    if let [a, b, c] = idx[..] {
        out.push([a, b, c]);
    }
    out
}

/// Twice the signed area of a ring.
fn area2(r: &[(f64, f64)]) -> f64 {
    (0..r.len()).filter_map(|i| Some((r.get(i)?, r.get((i + 1) % r.len())?))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
}

/// The part of `poly` where `f ≤ 0` (`f` linear), as Sutherland–Hodgman clips it.
fn clip(poly: &[(f64, f64)], f: impl Fn(f64, f64) -> f64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let (Some(&a), Some(&b)) = (poly.get(i), poly.get((i + 1) % poly.len())) else { continue };
        let (fa, fb) = (f(a.0, a.1), f(b.0, b.1));
        if fa <= 0.0 {
            out.push(a);
        }
        if (fa <= 0.0) != (fb <= 0.0) {
            let t = fa / (fa - fb);
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f64, h: f64) -> Vec<(f64, f64)> {
        vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, 0.0)]
    }

    #[test]
    fn a_gable_rises_to_its_ridge_along_the_long_side() {
        let r = rect(20.0, 10.0);
        let p = planes(&r, RoofShape::Gable, Some(4.0), 0.5, false).unwrap();
        assert!((p.z(10.0, 5.0) - 4.0).abs() < 1e-9, "the ridge, in the middle");
        assert!((p.z(3.0, 5.0) - 4.0).abs() < 1e-9, "along the long side");
        assert!(p.z(10.0, 0.0).abs() < 1e-9, "the eaves");
        let faces = p.faces(&r);
        assert_eq!(faces.len(), 2);
        let area: f64 = faces.iter().map(|f| area2(&f.points.iter().map(|q| (q[0], q[1])).collect::<Vec<_>>()).abs() / 2.0).sum();
        assert!((area - 200.0).abs() < 1e-6, "the faces cover the footprint: {area}");
        // The short sides are the gables; the long ones meet the roof at the eaves.
        assert!(p.gable((20.0, 0.0), (20.0, 10.0)).is_some());
        assert!(p.gable((0.0, 0.0), (20.0, 0.0)).is_none());
        let prof = p.along((20.0, 0.0), (20.0, 10.0));
        assert_eq!(prof.len(), 3, "a bend at the ridge: {prof:?}");
        // Across: the ridge along the short side.
        let p = planes(&r, RoofShape::Gable, Some(4.0), 0.5, true).unwrap();
        assert!(p.z(10.0, 0.0) > 3.9 && p.z(0.0, 5.0).abs() < 1e-9);
    }

    #[test]
    fn hip_pyramid_shed_and_mansard_roofs() {
        let r = rect(20.0, 10.0);
        let hip = planes(&r, RoofShape::Hip, None, 1.0, false).unwrap();
        assert!((hip.top - 5.0).abs() < 1e-9, "45° over a 10 wide footprint: 5 high");
        assert_eq!(hip.faces(&r).len(), 4);
        assert!(hip.gable((20.0, 0.0), (20.0, 10.0)).is_none(), "a hip has no gables");
        let pyr = planes(&r, RoofShape::Pyramid, Some(6.0), 1.0, false).unwrap();
        assert!((pyr.z(10.0, 5.0) - 6.0).abs() < 1e-9 && pyr.z(15.0, 5.0) < 6.0);
        let shed = planes(&r, RoofShape::Shed, Some(3.0), 1.0, false).unwrap();
        assert_eq!(shed.faces(&r).len(), 1);
        assert!(shed.gable((0.0, 0.0), (20.0, 0.0)).is_some() || shed.gable((20.0, 10.0), (0.0, 10.0)).is_some(), "the high side's wall");
        let m = planes(&r, RoofShape::Mansard, Some(3.0), 1.0, false).unwrap();
        assert_eq!(m.faces(&r).len(), 5, "four steep sides and a flat top");
        assert!(planes(&r, RoofShape::Flat, Some(3.0), 1.0, false).is_none());
    }

    #[test]
    fn an_l_shaped_footprint_is_closed_over() {
        let l = vec![(0.0, 0.0), (20.0, 0.0), (20.0, 6.0), (6.0, 6.0), (6.0, 16.0), (0.0, 16.0), (0.0, 0.0)];
        let p = planes(&l, RoofShape::Gable, None, 0.6, false).unwrap();
        let area: f64 = p.faces(&l).iter().map(|f| area2(&f.points.iter().map(|q| (q[0], q[1])).collect::<Vec<_>>()).abs() / 2.0).sum();
        assert!((area - (120.0 + 60.0)).abs() < 1e-6, "{area}");
        // Its faces' triangles cover them too.
        let tri: f64 = p
            .faces(&l)
            .iter()
            .flat_map(|f| f.triangles.iter().map(move |t| t.map(|i| (f.points[i][0], f.points[i][1]))))
            .map(|t| area2(&t).abs() / 2.0)
            .sum();
        assert!((tri - 180.0).abs() < 1e-6, "{tri}");
        // A rotated footprint finds its own rectangle.
        let (a, b) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let rot: Vec<(f64, f64)> = rect(20.0, 10.0).iter().map(|&(x, y)| (x * a - y * b, x * b + y * a)).collect();
        let (_, e, hl, hw) = min_rectangle(&rot).unwrap();
        assert!((hl - 10.0).abs() < 1e-9 && (hw - 5.0).abs() < 1e-9 && (e.0.abs() - a).abs() < 1e-9);
    }

    #[test]
    fn building_types_match_english_khmer_and_osm_names() {
        let types = BuildingTypes { field: "type".into(), types: khmer_building_types() };
        let mut ds = rustgis_data::Dataset::new(
            "b",
            rustgis_data::GeometryType::Polygon,
            vec![rustgis_data::Field::new("type", rustgis_data::FieldType::Text)],
        );
        for v in ["Shophouse", "វត្ត", "apartments", "castle"] {
            ds.push(None, vec![rustgis_data::Value::Text(v.into())]);
        }
        let floors = |r: usize| types.of(&ds, r, Some(0)).and_then(|t| t.floors);
        assert_eq!(floors(0), Some(3.0));
        assert_eq!(types.of(&ds, 1, Some(0)).and_then(|t| t.roof), Some(RoofShape::Gable));
        assert_eq!(floors(2), Some(12.0));
        assert!(types.of(&ds, 3, Some(0)).is_none(), "an unknown type keeps the layer's own");
    }

    #[test]
    fn shapes_from_osm_and_khmer_names() {
        assert_eq!(RoofShape::parse("gabled"), Some(RoofShape::Gable));
        assert_eq!(RoofShape::parse("Skillion"), Some(RoofShape::Shed));
        assert_eq!(RoofShape::parse("ពីរជ្រុង"), Some(RoofShape::Gable));
        assert_eq!(RoofShape::parse("thatch"), None);
    }
}
