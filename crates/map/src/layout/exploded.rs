//! An exploded layer diagram (a "layer cake"): the layers of a map frame's map around its centre,
//! each on a slab of its own, stacked apart in an oblique view, with the map as a whole at the
//! bottom, as architects and planners draw a site layer by layer.

use super::*;

/// The shape each slab is cut to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlabShape {
    /// A disc: a radius around the centre.
    #[default]
    Circle,
    /// A square: the radius is half its side.
    Square,
}

impl SlabShape {
    pub const ALL: [SlabShape; 2] = [SlabShape::Circle, SlabShape::Square];

    pub fn code(self) -> &'static str {
        match self {
            SlabShape::Circle => "circle",
            SlabShape::Square => "square",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SlabShape::Circle => "Circle",
            SlabShape::Square => "Square",
        }
    }

    pub fn from_name(s: &str) -> Option<SlabShape> {
        SlabShape::ALL.into_iter().find(|v| v.code().eq_ignore_ascii_case(s.trim()))
    }
}

/// One slab: a name and the layers drawn on it (by name, any case).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slab {
    pub name: String,
    pub layers: Vec<String>,
}

/// The most slabs a diagram stacks, the whole map's included.
pub const MAX_SLABS: usize = 12;
/// The gap between slabs, as a share of a slab's width.
pub const EXPLODED_SPACING: f64 = 0.45;
pub const EXPLODED_SPACINGS: (f64, f64) = (0.0, 1.5);
/// How far the view looks down, in degrees: 90 straight down, lower more from the side.
pub const EXPLODED_TILT: f64 = 40.0;
pub const EXPLODED_TILTS: (f64, f64) = (10.0, 90.0);
/// The radius around the centre, in metres, when given one.
pub const EXPLODED_RADII: (f64, f64) = (10.0, 2_000_000.0);
/// The longest slab name kept.
pub const MAX_SLAB_NAME: usize = 80;

fn exploded_spacing() -> f64 {
    EXPLODED_SPACING
}

fn exploded_tilt() -> f64 {
    EXPLODED_TILT
}

fn is_exploded_spacing(v: &f64) -> bool {
    *v == EXPLODED_SPACING
}

fn is_exploded_tilt(v: &f64) -> bool {
    *v == EXPLODED_TILT
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_true(v: &bool) -> bool {
    *v
}

fn yes() -> bool {
    true
}

/// An exploded layer diagram of a map frame's map: around the frame's centre, out to `radius`
/// metres (half the frame's narrower side on the ground unless given), one slab for each of
/// `slabs` (each layer the frame shows, top first, unless given), the whole map under them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Exploded {
    /// The map frame whose map and centre it shows.
    pub frame: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slabs: Vec<Slab>,
    #[serde(default, skip_serializing_if = "is_default_shape")]
    pub shape: SlabShape,
    /// The gap between slabs (a share of their width), how far the view looks down (degrees), and
    /// how far the slabs are turned (degrees, clockwise).
    #[serde(default = "exploded_spacing", skip_serializing_if = "is_exploded_spacing")]
    pub spacing: f64,
    #[serde(default = "exploded_tilt", skip_serializing_if = "is_exploded_tilt")]
    pub tilt: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: f64,
    /// The whole map as the last slab, and aerial imagery under it.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub composite: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub imagery: bool,
    /// Lines through the slabs' edges, and each slab's number and name beside it.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub guides: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub labels: bool,
    /// The labels' and guides' colour; `None` dark grey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba>,
}

fn is_default_shape(s: &SlabShape) -> bool {
    *s == SlabShape::Circle
}

impl Exploded {
    pub fn new(frame: u32) -> Exploded {
        Exploded {
            frame,
            radius: None,
            slabs: Vec::new(),
            shape: SlabShape::Circle,
            spacing: EXPLODED_SPACING,
            tilt: EXPLODED_TILT,
            rotation: 0.0,
            composite: true,
            imagery: false,
            guides: true,
            labels: true,
            color: None,
        }
    }

    /// Its numbers back within their ranges, its slabs within [`MAX_SLABS`] and their names
    /// within [`MAX_SLAB_NAME`]: whether anything was cut.
    pub(super) fn clamp(&mut self) -> bool {
        self.spacing = finite_or(self.spacing, EXPLODED_SPACING).clamp(EXPLODED_SPACINGS.0, EXPLODED_SPACINGS.1);
        self.tilt = finite_or(self.tilt, EXPLODED_TILT).clamp(EXPLODED_TILTS.0, EXPLODED_TILTS.1);
        self.rotation = finite_or(self.rotation, 0.0).rem_euclid(360.0);
        if self.rotation > 180.0 {
            self.rotation -= 360.0;
        }
        self.radius = self.radius.filter(|r| r.is_finite()).map(|r| r.clamp(EXPLODED_RADII.0, EXPLODED_RADII.1));
        let mut cut = self.slabs.len() > MAX_SLABS;
        self.slabs.truncate(MAX_SLABS);
        for s in &mut self.slabs {
            let name = s.name.replace(['\n', '\r'], " ");
            let kept: String = name.chars().take(MAX_SLAB_NAME).collect();
            cut |= kept.len() < name.len();
            s.name = kept;
            s.layers.retain(|l| !l.trim().is_empty());
        }
        cut
    }

    /// Its layers named `old` (any case) named `new` instead, after the layer was renamed.
    pub fn rename_layer(&mut self, old: &str, new: &str) -> bool {
        let mut changed = false;
        for s in &mut self.slabs {
            for l in &mut s.layers {
                if l.eq_ignore_ascii_case(old) {
                    *l = new.to_string();
                    changed = true;
                }
            }
        }
        changed
    }
}
