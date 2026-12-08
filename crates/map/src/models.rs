//! 3D models standing on points, as CityEngine's and ArcGIS Pro's 3D symbols: trees (broadleaf,
//! Cambodia's sugar palm, conifer), bushes, street lights, power poles, cars and people.
//!
//! A model is a few simple parts, each a footprint (metres around the point) raised from a base to
//! a height, with a flat or pitched top: the same boxes, prisms and pyramids extruded buildings are
//! drawn with, so it stands up in the flat 2.5D view, the tilted view and on the GPU alike.

use serde::{Deserialize, Serialize};

use crate::Rgba;
use crate::roof::RoofShape;

/// A built-in model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelKind {
    #[default]
    Tree,
    Palm,
    Conifer,
    Bush,
    /// A toy-like round tree: a ball of a crown on a short trunk (the Site Planner's).
    ToyTree,
    StreetLight,
    PowerPole,
    Car,
    Person,
    // Grown as Rupa 3D Studio grows them (`crate::plants`).
    Rice,
    Cashew,
    Mango,
    Tamarind,
    SugarPalm,
    Coconut,
    Pine,
    Cassava,
    BokChoy,
}

impl ModelKind {
    pub const ALL: [ModelKind; 18] = [
        Self::Rice,
        Self::Cashew,
        Self::Mango,
        Self::Tamarind,
        Self::SugarPalm,
        Self::Coconut,
        Self::Pine,
        Self::Cassava,
        Self::BokChoy,
        Self::Tree,
        Self::Palm,
        Self::Conifer,
        Self::Bush,
        Self::ToyTree,
        Self::StreetLight,
        Self::PowerPole,
        Self::Car,
        Self::Person,
    ];

    /// The plant it grows as, for Rupa 3D Studio's plants; `None` for the simple models.
    pub fn plant(self) -> Option<crate::plants::Plant> {
        use crate::plants::Plant;
        Some(match self {
            Self::Rice => Plant::Rice,
            Self::Cashew => Plant::Cashew,
            Self::Mango => Plant::Mango,
            Self::Tamarind => Plant::Tamarind,
            Self::SugarPalm => Plant::SugarPalm,
            Self::Coconut => Plant::Coconut,
            Self::Pine => Plant::Pine,
            Self::Cassava => Plant::Cassava,
            Self::BokChoy => Plant::BokChoy,
            _ => return None,
        })
    }

    /// What its growth means, for the form: a rice stage, a tree's age, a crop's growth.
    pub fn growth_label(self) -> Option<&'static str> {
        match self {
            Self::Rice => Some("Growth stage"),
            Self::Cashew => Some("Age (years)"),
            Self::Cassava | Self::BokChoy => Some("Growth (%)"),
            _ => None,
        }
    }

    /// Its growth when none is given: mature rice, an 8-year-old cashew, a crop 80% grown.
    pub fn default_growth(self) -> f64 {
        match self {
            Self::Rice => 7.0,
            Self::Cashew => 8.0,
            Self::Cassava | Self::BokChoy => 0.8,
            _ => 0.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Palm => "palm",
            Self::Conifer => "conifer",
            Self::Bush => "bush",
            Self::ToyTree => "toyTree",
            Self::StreetLight => "streetLight",
            Self::PowerPole => "powerPole",
            Self::Car => "car",
            Self::Person => "person",
            Self::Rice => "rice",
            Self::Cashew => "cashew",
            Self::Mango => "mango",
            Self::Tamarind => "tamarind",
            Self::SugarPalm => "sugarPalm",
            Self::Coconut => "coconut",
            Self::Pine => "pine",
            Self::Cassava => "cassava",
            Self::BokChoy => "bokChoy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "Tree",
            Self::Palm => "Palm (simple)",
            Self::Conifer => "Conifer",
            Self::Bush => "Bush",
            Self::ToyTree => "Toy tree",
            Self::StreetLight => "Street light",
            Self::PowerPole => "Power pole",
            Self::Car => "Car",
            Self::Person => "Person",
            Self::Rice => "Rice",
            Self::Cashew => "Cashew",
            Self::Mango => "Mango",
            Self::Tamarind => "Tamarind",
            Self::SugarPalm => "Sugar palm",
            Self::Coconut => "Coconut",
            Self::Pine => "Pine",
            Self::Cassava => "Cassava",
            Self::BokChoy => "Bok choy",
        }
    }

    /// The model a name gives: its own, or English, Khmer and OSM tags (natural=tree,
    /// highway=street_lamp, power=pole).
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase().replace([' ', '-', '_'], "");
        Some(match s.as_str() {
            "tree" | "broadleaf" | "broadleaved" | "deciduous" | "ដើមឈើ" | "ឈើ" => Self::Tree,
            "palm" | "palmtree" | "palmsimple" => Self::Palm,
            "sugarpalm" | "borassus" | "ដើមត្នោត" | "ត្នោត" => Self::SugarPalm,
            "coconut" | "coconutpalm" | "ដើមដូង" | "ដូង" => Self::Coconut,
            "conifer" | "needleleaved" => Self::Conifer,
            "pine" | "pinetree" | "ស្រល់" | "ដើមស្រល់" => Self::Pine,
            "rice" | "paddy" | "riceplant" | "ស្រូវ" | "ដើមស្រូវ" => Self::Rice,
            "cashew" | "cashewtree" | "ស្វាយចន្ទី" => Self::Cashew,
            "mango" | "mangotree" | "ស្វាយ" | "ដើមស្វាយ" => Self::Mango,
            "tamarind" | "អំពិល" | "ដើមអំពិល" => Self::Tamarind,
            "cassava" | "manioc" | "ដំឡូងមី" => Self::Cassava,
            "bokchoy" | "pakchoi" | "ស្ពៃ" | "ស្ពៃចង្កឹះ" => Self::BokChoy,
            "bush" | "shrub" | "scrub" | "គុម្ពោត" => Self::Bush,
            "toytree" | "roundtree" | "balltree" | "ដើមឈើមូល" => Self::ToyTree,
            "streetlight" | "streetlamp" | "lamp" | "ភ្លើងបំភ្លឺផ្លូវ" => Self::StreetLight,
            "powerpole" | "pole" | "utilitypole" | "tower" | "បង្គោលភ្លើង" => Self::PowerPole,
            "car" | "vehicle" | "parking" | "ឡាន" | "រថយន្ត" => Self::Car,
            "person" | "people" | "pedestrian" | "មនុស្ស" => Self::Person,
            _ => return None,
        })
    }

    /// Its usual height in metres.
    pub fn height(self) -> f64 {
        match self {
            Self::Tree => 8.0,
            Self::Palm => 14.0,
            Self::Conifer => 10.0,
            Self::Bush => 1.5,
            Self::ToyTree => 5.3,
            Self::StreetLight => 8.0,
            Self::PowerPole => 10.0,
            Self::Car => 1.5,
            Self::Person => 1.7,
            Self::Rice => 1.0,
            Self::Cashew => 5.0,
            Self::Mango => 10.0,
            Self::Tamarind => 12.0,
            Self::SugarPalm => 15.0,
            Self::Coconut => 12.0,
            Self::Pine => 15.0,
            Self::Cassava => 2.0,
            Self::BokChoy => 0.3,
        }
    }

    /// Its main colour: a crown's, a car's body.
    pub fn color(self) -> Rgba {
        match self {
            Self::Tree => Rgba::rgb(63, 125, 50),
            Self::Palm => Rgba::rgb(78, 143, 58),
            Self::Conifer => Rgba::rgb(47, 94, 46),
            Self::Bush => Rgba::rgb(76, 138, 60),
            Self::ToyTree => Rgba::rgb(86, 168, 70),
            Self::StreetLight => Rgba::rgb(90, 96, 104),
            Self::PowerPole => Rgba::rgb(150, 150, 145),
            Self::Car => Rgba::rgb(192, 57, 43),
            Self::Person => Rgba::rgb(52, 101, 164),
            // A grown plant keeps its own colours.
            _ => Rgba::rgb(70, 120, 50),
        }
    }
}

/// How a point layer's points stand as models.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointModel {
    #[serde(default)]
    pub kind: ModelKind,
    /// Each point's model from this text field (as [`ModelKind::parse`] reads it), else `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_field: Option<String>,
    /// Its height in metres, else the model's usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Each point's height (metres) from this numeric field, else `height`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_field: Option<String>,
    /// Each point's turn (degrees clockwise from north) from this numeric field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_field: Option<String>,
    /// The main colour (a crown's, a car's body), else the model's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba>,
    /// The models cast shadows on the map.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shadows: bool,
    /// How far a grown plant has grown: a rice stage (0 germination to 8 stubble), a cashew's age
    /// in years, a crop's growth from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth: Option<f64>,
    /// Each point's growth from this field (a rice stage's name or number, an age, a growth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth_field: Option<String>,
    /// A model of one's own (a `.glb` or `.obj`: Rupa 3D Studio's, SketchUp's, Blender's), in
    /// place of the built-in ones, for every point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshModel>,
    /// Models of one's own each point names by its name in `kind_field`, beside the built-in
    /// ones: many models on one layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meshes: Vec<MeshModel>,
    /// How many different trees of a built-in plant stand on the layer (each grown its own way,
    /// turned and sized a little differently), 1 to [`MAX_VARIETY`]; none: four, as they always
    /// were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variety: Option<u32>,
    /// A field of when each plant was planted (a date or a year): each grows to its age at the
    /// time slider's moment (today without one), so a cashew planted in 2020 stands a year old in
    /// 2021 and six in 2026; one not planted yet stands nowhere. Overrides the growth field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planted_field: Option<String>,
}

/// The most different trees of a kind one layer grows.
pub const MAX_VARIETY: u32 = 64;

/// A model read from a file, kept in the project: its name, its triangles packed
/// ([`rustgis_data::mesh3d::Mesh3d::pack`]), how many, and how tall it stands (metres).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshModel {
    pub name: String,
    pub data: String,
    #[serde(default)]
    pub triangles: usize,
    #[serde(default)]
    pub height: f64,
}

/// Models unpacked, by their packed text's hash, so a frame doesn't unpack them again.
static UNPACKED: std::sync::Mutex<Vec<(u64, std::sync::Arc<rustgis_data::mesh3d::Mesh3d>)>> = std::sync::Mutex::new(Vec::new());

impl MeshModel {
    /// Its triangles; `None` when its packed text is no model.
    pub fn mesh(&self) -> Option<std::sync::Arc<rustgis_data::mesh3d::Mesh3d>> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.data.hash(&mut h);
        let key = h.finish();
        if let Ok(v) = UNPACKED.lock()
            && let Some((_, m)) = v.iter().find(|(k, _)| *k == key)
        {
            return Some(m.clone());
        }
        let m = std::sync::Arc::new(rustgis_data::mesh3d::Mesh3d::unpack(&self.data)?);
        if let Ok(mut v) = UNPACKED.lock() {
            // A few models at a time: the oldest goes first.
            if v.len() >= 16 {
                v.remove(0);
            }
            v.push((key, m.clone()));
        }
        Some(m)
    }
}

impl Default for PointModel {
    fn default() -> Self {
        Self {
            kind: ModelKind::Tree,
            kind_field: None,
            height: None,
            height_field: None,
            rotation_field: None,
            color: None,
            shadows: false,
            growth: None,
            growth_field: None,
            mesh: None,
            meshes: Vec::new(),
            variety: None,
            planted_field: None,
        }
    }
}

/// The columns of a dataset a model reads, found once per layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModelColumns {
    pub kind: Option<usize>,
    pub height: Option<usize>,
    pub rotation: Option<usize>,
    pub growth: Option<usize>,
    pub planted: Option<usize>,
}

/// Milliseconds in an average year.
const YEAR_MS: f64 = 365.2425 * 86_400_000.0;

/// The moment `v` (a date, a date and time, a year or a date's text), milliseconds since 1970.
pub fn moment(v: &rustgis_data::Value) -> Option<f64> {
    use rustgis_data::Value as V;
    let day = |d: rustgis_data::Date| f64::from(d.days()) * 86_400_000.0;
    match v {
        V::Date(d) => Some(day(*d)),
        V::DateTime(t) => Some(t.micros() as f64 / 1000.0),
        V::Int(y) if (1000..=3000).contains(y) => rustgis_data::Date::from_ymd(*y, 1, 1).map(day),
        V::Float(y) if (1000.0..=3000.0).contains(y) => {
            rustgis_data::Date::from_ymd(y.floor() as i64, 1, 1).map(|d| day(d) + y.fract() * YEAR_MS)
        }
        V::Text(t) => {
            let t = t.trim();
            if let Ok(y) = t.parse::<i64>() {
                return (1000..=3000).contains(&y).then(|| rustgis_data::Date::from_ymd(y, 1, 1).map(day)).flatten();
            }
            rustgis_data::Date::parse(t).map(day).or_else(|| rustgis_data::DateTime::parse(t).map(|d| d.micros() as f64 / 1000.0))
        }
        _ => None,
    }
}

/// The most metres a model stands.
pub const MAX_MODEL_HEIGHT: f64 = 500.0;

impl PointModel {
    /// Which of the layer's different plants row `row` grows as, the turn it adds (degrees) and
    /// the share of its height it stands at. Without a variety: one of four, as drawn before,
    /// unturned and at full height.
    pub fn variant(&self, row: usize) -> (u32, f64, f64) {
        let h = (row as u32).wrapping_mul(2_654_435_761);
        match self.variety {
            None => (h >> 30, 0.0, 1.0),
            Some(n) => {
                let n = n.clamp(1, MAX_VARIETY);
                let v = (h >> 8) % n;
                // A golden-angle turn and a height of 85 to 115%, each the variant's own, so the
                // drawn poses stay as many as the variants.
                let turn = f64::from(v) * 137.507_764;
                let scale = 0.85 + 0.3 * f64::from((v.wrapping_mul(40_503) >> 3) % 101) / 100.0;
                (v, turn.rem_euclid(360.0), if n == 1 { 1.0 } else { scale })
            }
        }
    }
    pub fn columns(&self, ds: &rustgis_data::Dataset) -> ModelColumns {
        let f = |n: &Option<String>| n.as_deref().and_then(|n| ds.field_index(n));
        ModelColumns {
            kind: f(&self.kind_field),
            height: f(&self.height_field),
            rotation: f(&self.rotation_field),
            growth: f(&self.growth_field),
            planted: f(&self.planted_field),
        }
    }

    /// Point `row`'s age in years at `clock` (milliseconds since 1970) when the layer has a
    /// planted field: negative before it was planted; `None` without one or a date it can read.
    pub fn age_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ModelColumns, clock: f64) -> Option<f64> {
        let at = moment(ds.value(row, c.planted?))?;
        Some((clock - at) / YEAR_MS)
    }

    /// Point `row`'s height (metres) when the layer or its field sets one.
    pub fn height_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ModelColumns) -> Option<f64> {
        c.height
            .and_then(|i| ds.value(row, i).as_f64())
            .or(self.height)
            .filter(|h| h.is_finite() && *h > 0.0)
            .map(|h| h.min(MAX_MODEL_HEIGHT))
    }

    /// Point `row`'s growth for `kind`: a rice stage (0 to 8, from a stage's name or number), a
    /// cashew's age in years, a crop's growth from 0 to 1 (a percentage past 1 is read as one).
    pub fn growth_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ModelColumns, kind: ModelKind) -> f64 {
        let text = c.growth.map(|i| ds.value(row, i).to_string());
        let g = match (kind, text.as_deref()) {
            (ModelKind::Rice, Some(t)) => crate::plants::rice_stage(t).map(|s| s as f64),
            (_, Some(t)) => t.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
            _ => None,
        }
        .or(self.growth)
        .unwrap_or(kind.default_growth());
        match kind {
            ModelKind::Cassava | ModelKind::BokChoy if g > 1.0 => (g / 100.0).clamp(0.0, 1.0),
            _ => g,
        }
    }

    /// The model of one's own named `name` among `meshes`.
    pub fn mesh_named(&self, name: &str) -> Option<&MeshModel> {
        let name = name.trim();
        self.meshes.iter().find(|m| m.name == name)
    }

    /// Point `row`'s model of one's own: the layer's one for every point, else the one its field
    /// names; `None` where it stands as a built-in model.
    pub fn mesh_at(&self, ds: &rustgis_data::Dataset, row: usize, c: ModelColumns) -> Option<&MeshModel> {
        if let Some(m) = &self.mesh {
            return Some(m);
        }
        if self.meshes.is_empty() {
            return None;
        }
        self.mesh_named(&ds.value(row, c.kind?).to_string())
    }

    /// The layer has models of one's own: one for every point, or some its points name.
    pub fn has_own(&self) -> bool {
        self.mesh.is_some() || !self.meshes.is_empty()
    }

    /// Point `row`'s model, its height (metres) and turn (degrees clockwise from north); `None`
    /// where its field names no model.
    pub fn at(&self, ds: &rustgis_data::Dataset, row: usize, c: ModelColumns) -> Option<(ModelKind, f64, f64)> {
        let own = self.mesh_at(ds, row, c);
        let kind = match (c.kind, own) {
            (Some(i), None) => ModelKind::parse(&ds.value(row, i).to_string())?,
            _ => self.kind,
        };
        let usual = own.map(|m| m.height).filter(|h| h.is_finite() && *h > 0.0).unwrap_or(kind.height());
        let h = c
            .height
            .and_then(|i| ds.value(row, i).as_f64())
            .or(self.height)
            .filter(|h| h.is_finite() && *h > 0.0)
            .unwrap_or(usual)
            .min(MAX_MODEL_HEIGHT);
        let turn = c.rotation.and_then(|i| ds.value(row, i).as_f64()).filter(|a| a.is_finite()).unwrap_or(0.0);
        Some((kind, h, turn))
    }
}

/// A part of a model: its footprint (metres east and north of the point), from `base` up to
/// `base + height`, its top flat or pitched `roof_height` more, in its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub ring: Vec<(f64, f64)>,
    pub base: f64,
    pub height: f64,
    pub roof: RoofShape,
    pub roof_height: f64,
    pub color: Rgba,
}

/// A regular polygon of `n` corners `r` metres from `(cx, cy)`.
fn round(cx: f64, cy: f64, r: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64 + 0.5) / n as f64;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A box `w` metres east–west and `d` north–south centred on `(cx, cy)`.
fn rect(cx: f64, cy: f64, w: f64, d: f64) -> Vec<(f64, f64)> {
    vec![(cx - w / 2.0, cy - d / 2.0), (cx + w / 2.0, cy - d / 2.0), (cx + w / 2.0, cy + d / 2.0), (cx - w / 2.0, cy + d / 2.0)]
}

/// The parts of `kind` standing `height` metres, turned `turn` degrees clockwise from north, its
/// main colour `color` (else the model's own).
pub fn parts(kind: ModelKind, height: f64, turn: f64, color: Option<Rgba>) -> Vec<Part> {
    let main = color.unwrap_or(kind.color());
    let k = if height.is_finite() && height > 0.0 { height.min(MAX_MODEL_HEIGHT) / kind.height() } else { 1.0 };
    let wood = Rgba::rgb(107, 74, 43);
    let p = |ring: Vec<(f64, f64)>, base: f64, h: f64, roof: RoofShape, rh: f64, color: Rgba| Part {
        ring,
        base,
        height: h,
        roof,
        roof_height: rh,
        color,
    };
    let mut v = match kind {
        ModelKind::Tree => vec![
            p(rect(0.0, 0.0, 0.5, 0.5), 0.0, 3.2, RoofShape::Flat, 0.0, wood),
            p(round(0.0, 0.0, 2.8, 8), 2.6, 2.6, RoofShape::Pyramid, 2.8, main),
        ],
        ModelKind::Palm => {
            let mut v = vec![p(rect(0.0, 0.0, 0.45, 0.45), 0.0, 12.8, RoofShape::Flat, 0.0, Rgba::rgb(122, 106, 85))];
            // Fronds out every way from the crown, drooping: thin pitched blades.
            for i in 0..8 {
                let a = std::f64::consts::TAU * i as f64 / 8.0;
                let (c, s) = (a.cos(), a.sin());
                let blade: Vec<(f64, f64)> =
                    [(0.2, -0.35), (3.2, -0.15), (3.2, 0.15), (0.2, 0.35)].iter().map(|&(x, y)| (x * c - y * s, x * s + y * c)).collect();
                v.push(p(blade, 12.4, 0.25, RoofShape::Gable, 0.5, main));
            }
            v.push(p(round(0.0, 0.0, 0.9, 8), 12.2, 1.0, RoofShape::Pyramid, 0.8, main));
            v
        }
        ModelKind::Conifer => vec![
            p(rect(0.0, 0.0, 0.4, 0.4), 0.0, 1.6, RoofShape::Flat, 0.0, wood),
            p(round(0.0, 0.0, 2.2, 8), 1.5, 0.4, RoofShape::Pyramid, 8.1, main),
        ],
        ModelKind::Bush => vec![p(round(0.0, 0.0, 1.2, 8), 0.0, 0.8, RoofShape::Pyramid, 0.7, main)],
        ModelKind::StreetLight => vec![
            p(rect(0.0, 0.0, 0.2, 0.2), 0.0, 8.0, RoofShape::Flat, 0.0, main),
            p(rect(0.0, 0.8, 0.15, 1.6), 7.85, 0.15, RoofShape::Flat, 0.0, main),
            p(rect(0.0, 1.5, 0.35, 0.6), 7.6, 0.25, RoofShape::Flat, 0.0, Rgba::rgb(245, 233, 168)),
        ],
        ModelKind::PowerPole => vec![
            p(rect(0.0, 0.0, 0.3, 0.3), 0.0, 10.0, RoofShape::Flat, 0.0, main),
            p(rect(0.0, 0.0, 2.4, 0.15), 9.2, 0.15, RoofShape::Flat, 0.0, wood),
        ],
        ModelKind::Car => {
            let tyre = Rgba::rgb(34, 34, 38);
            let glass = Rgba::rgb(44, 62, 80);
            let mut v = vec![
                // The body, then its glass, the roof over it in the body's colour, and four wheels
                // standing out at its sides under it: a toy car's chunky shape.
                p(rect(0.0, 0.0, 1.8, 4.4), 0.3, 0.6, RoofShape::Flat, 0.0, main),
                p(rect(0.0, -0.3, 1.62, 2.3), 0.9, 0.45, RoofShape::Flat, 0.0, glass),
                p(rect(0.0, -0.3, 1.5, 2.0), 1.35, 0.1, RoofShape::Hip, 0.05, main),
                p(rect(0.0, 2.15, 1.4, 0.1), 0.55, 0.2, RoofShape::Flat, 0.0, Rgba::rgb(250, 240, 200)),
            ];
            for (x, y) in [(-0.85, 1.35), (0.85, 1.35), (-0.85, -1.35), (0.85, -1.35)] {
                v.push(p(rect(x, y, 0.32, 0.7), 0.0, 0.62, RoofShape::Flat, 0.0, tyre));
            }
            v
        }
        ModelKind::ToyTree => {
            // A ball of a crown in tiers, lighter towards the top where the sun is, on a trunk.
            let light = main.shade(1.18);
            let mut v = vec![p(round(0.0, 0.0, 0.32, 6), 0.0, 2.4, RoofShape::Flat, 0.0, wood)];
            let tiers = [(1.5, 0.62), (1.95, 0.85), (2.5, 1.0), (3.05, 0.96), (3.55, 0.82), (4.0, 0.58)];
            for (i, (z, r)) in tiers.iter().enumerate() {
                v.push(p(round(0.0, 0.0, 2.1 * r, 12), *z, 0.55, RoofShape::Flat, 0.0, if i < 3 { main } else { light }));
            }
            v.push(p(round(0.0, 0.0, 2.1 * 0.58, 12), 4.55, 0.0, RoofShape::Pyramid, 0.75, light));
            v
        }
        ModelKind::Person => vec![
            p(rect(0.0, 0.0, 0.4, 0.25), 0.0, 0.85, RoofShape::Flat, 0.0, Rgba::rgb(60, 60, 70)),
            p(rect(0.0, 0.0, 0.45, 0.28), 0.85, 0.6, RoofShape::Flat, 0.0, main),
            p(round(0.0, 0.0, 0.12, 6), 1.45, 0.15, RoofShape::Pyramid, 0.1, Rgba::rgb(214, 170, 130)),
        ], // Grown plants are meshes (`crate::plants`), not parts.
        _ => Vec::new(),
    };
    let (c, s) = ((-turn).to_radians().cos(), (-turn).to_radians().sin());
    for part in &mut v {
        // Turned clockwise from north, then scaled to its height.
        for q in &mut part.ring {
            let (x, y) = (q.0 * c - q.1 * s, q.0 * s + q.1 * c);
            *q = (x * k, y * k);
        }
        part.base *= k;
        part.height *= k;
        part.roof_height *= k;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planting_moments_read_from_dates_years_and_text() {
        use rustgis_data::{Date, Value as V};
        let jan = |y| f64::from(Date::from_ymd(y, 1, 1).unwrap().days()) * 86_400_000.0;
        assert_eq!(moment(&V::Int(2018)), Some(jan(2018)));
        assert_eq!(moment(&V::Text("2018".into())), Some(jan(2018)));
        assert_eq!(moment(&V::Date(Date::from_ymd(2018, 1, 1).unwrap())), Some(jan(2018)));
        assert_eq!(moment(&V::Text(" 2018-01-01 ".into())), Some(jan(2018)));
        assert!(moment(&V::Float(2018.5)).is_some_and(|m| m > jan(2018) && m < jan(2019)));
        assert_eq!(moment(&V::Int(7)), None, "a count, not a year");
        assert_eq!(moment(&V::Text("soon".into())), None);
        assert_eq!(moment(&V::Null), None);
    }

    #[test]
    fn models_stand_as_high_as_asked() {
        for kind in ModelKind::ALL {
            assert_eq!(ModelKind::parse(kind.name()), Some(kind));
            if kind.plant().is_some() {
                assert!(parts(kind, 1.0, 0.0, None).is_empty());
                continue;
            }
            let top = |h: f64| parts(kind, h, 0.0, None).iter().map(|p| p.base + p.height + p.roof_height).fold(0.0, f64::max);
            let usual = top(kind.height());
            assert!((usual - kind.height()).abs() / kind.height() < 0.15, "{kind:?} stands about its height: {usual}");
            assert!((top(kind.height() * 2.0) - usual * 2.0).abs() < 1e-9, "{kind:?} scales");
            assert_eq!(ModelKind::parse(kind.name()), Some(kind));
        }
        assert_eq!(ModelKind::parse("ដើមត្នោត"), Some(ModelKind::SugarPalm));
        assert_eq!(ModelKind::parse("ស្រូវ"), Some(ModelKind::Rice));
        assert_eq!(ModelKind::parse("street_lamp"), Some(ModelKind::StreetLight));
    }

    #[test]
    fn a_turned_car_faces_east() {
        let body = &parts(ModelKind::Car, 1.5, 90.0, None)[0];
        let (w, d) = body.ring.iter().fold((0.0f64, 0.0f64), |(w, d), q| (w.max(q.0.abs()), d.max(q.1.abs())));
        assert!(w > d, "long east–west once turned: {w} × {d}");
    }

    #[test]
    fn one_layer_holds_many_models_by_name() {
        use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value};
        let mut ds = Dataset::new("m", GeometryType::Point, vec![Field::new("model", FieldType::Text)]);
        for name in ["cashew", "My cashew", "Rupa house", "nothing"] {
            ds.push(Some(Geometry::Point(rustgis_data::Coord::new(0.0, 0.0))), vec![Value::Text(name.into())]);
        }
        let own = |name: &str, height: f64| MeshModel { name: name.into(), data: String::new(), triangles: 1, height };
        let m = PointModel {
            kind_field: Some("model".into()),
            meshes: vec![own("My cashew", 4.5), own("Rupa house", 7.0)],
            ..PointModel::default()
        };
        let c = m.columns(&ds);
        assert!(m.mesh_at(&ds, 0, c).is_none(), "a built-in name stands as the built-in model");
        assert_eq!(m.at(&ds, 0, c).map(|a| a.0), Some(ModelKind::Cashew));
        assert_eq!(m.mesh_at(&ds, 1, c).map(|x| x.name.as_str()), Some("My cashew"));
        assert_eq!(m.at(&ds, 1, c).map(|a| a.1), Some(4.5), "its own height");
        assert_eq!(m.at(&ds, 2, c).map(|a| a.1), Some(7.0));
        assert!(m.at(&ds, 3, c).is_none(), "a name of no model stands as nothing");
        assert!(m.has_own());
    }
}
