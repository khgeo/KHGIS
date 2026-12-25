//! How a layout element is put on the page, as an image editor's layer is: see-through, blended,
//! with a shadow, a glow or an outline, its colours adjusted, parts of it hidden by a mask, and a
//! map frame's map let out past its edge.

use super::*;
use crate::effects::{Blend, DropShadow};

/// How an element is put on the page. Each part left out is as without it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// 1 solid, 0 not seen.
    #[serde(default = "solid", skip_serializing_if = "is_solid")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "is_normal")]
    pub blend: Blend,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<DropShadow>,
    /// A shadow that isn't moved, its blur the glow's reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<DropShadow>,
    /// A line round what is drawn, outside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<LookOutline>,
    #[serde(default, skip_serializing_if = "Adjust::is_default")]
    pub adjust: Adjust,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<LookMask>,
    /// Where a map frame's map shows past the frame's edge, over its border: land running out of
    /// the neatline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pop_out: Option<LookMask>,
}

fn solid() -> f32 {
    1.0
}

fn is_solid(v: &f32) -> bool {
    *v == 1.0
}

fn is_normal(b: &Blend) -> bool {
    *b == Blend::Normal
}

impl Default for Look {
    fn default() -> Self {
        Look {
            opacity: 1.0,
            blend: Blend::Normal,
            shadow: None,
            glow: None,
            outline: None,
            adjust: Adjust::default(),
            mask: None,
            pop_out: None,
        }
    }
}

/// A line round what an element draws: its colour, and its width in points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookOutline {
    pub color: Rgba,
    pub width: f64,
}

/// An element's colours adjusted. Every number is 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Adjust {
    /// −100 (black) to 100 (white).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub brightness: f64,
    /// −100 (grey) to 100.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub contrast: f64,
    /// −100 (black and white) to 100 (twice as vivid).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub saturation: f64,
    /// Degrees round the colour wheel, −180 to 180.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hue: f64,
    /// −100 (cooler, bluer) to 100 (warmer, more orange).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub warmth: f64,
    /// How soft it is made, in points.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub blur: f64,
    /// Every colour moved toward this one, keeping its light and dark, as strongly as the
    /// colour's alpha.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<Rgba>,
}

impl Adjust {
    /// The softest blur (points).
    pub const MAX_BLUR: f64 = 60.0;

    /// Looks to start from: code, name and settings.
    pub const PRESETS: [(&'static str, &'static str, Adjust); 7] = {
        const NONE: Adjust = Adjust { brightness: 0.0, contrast: 0.0, saturation: 0.0, hue: 0.0, warmth: 0.0, blur: 0.0, tint: None };
        [
            ("vivid", "Vivid", Adjust { contrast: 15.0, saturation: 45.0, ..NONE }),
            ("soft", "Soft", Adjust { brightness: 12.0, contrast: -18.0, saturation: -20.0, ..NONE }),
            ("faded", "Faded", Adjust { brightness: 30.0, contrast: -35.0, saturation: -40.0, ..NONE }),
            ("mono", "Black and White", Adjust { contrast: 10.0, saturation: -100.0, ..NONE }),
            ("sepia", "Old Map", Adjust { brightness: 8.0, contrast: -8.0, tint: Some(Rgba([0xB0, 0x86, 0x50, 0xB4])), ..NONE }),
            ("warm", "Warm Light", Adjust { brightness: 4.0, saturation: 8.0, warmth: 40.0, ..NONE }),
            ("cool", "Cool Light", Adjust { saturation: 4.0, warmth: -40.0, ..NONE }),
        ]
    };

    pub fn is_default(&self) -> bool {
        *self == Adjust::default()
    }

    /// Its numbers brought into range.
    pub fn clamped(self) -> Adjust {
        let within = |v: f64, m: f64| if v.is_finite() { v.clamp(-m, m) } else { 0.0 };
        Adjust {
            brightness: within(self.brightness, 100.0),
            contrast: within(self.contrast, 100.0),
            saturation: within(self.saturation, 100.0),
            hue: within(self.hue, 180.0),
            warmth: within(self.warmth, 100.0),
            blur: within(self.blur, Adjust::MAX_BLUR).max(0.0),
            tint: self.tint,
        }
    }

    /// A colour (0 to 1 each) adjusted, all but the blur.
    pub fn color(&self, mut c: [f32; 3]) -> [f32; 3] {
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        if self.hue != 0.0 {
            // Turned about the grey axis.
            let (s, k) = (self.hue as f32).to_radians().sin_cos();
            let (a, b) = ((1.0 - k) / 3.0, s / 3f32.sqrt());
            let [r, g, bl] = c;
            c = [
                r * (k + a) + g * (a - b) + bl * (a + b),
                r * (a + b) + g * (k + a) + bl * (a - b),
                r * (a - b) + g * (a + b) + bl * (k + a),
            ];
        }
        if self.saturation != 0.0 {
            let (l, k) = (luma(c), 1.0 + self.saturation as f32 / 100.0);
            c = c.map(|v| l + (v - l) * k);
        }
        if self.warmth != 0.0 {
            let w = self.warmth as f32 / 100.0;
            c = [c[0] * (1.0 + 0.22 * w), c[1] * (1.0 + 0.04 * w), c[2] * (1.0 - 0.28 * w)];
        }
        if self.contrast != 0.0 {
            let k = self.contrast as f32 / 100.0;
            // Up to four times as steep.
            let k = if k > 0.0 { 1.0 + 3.0 * k * k + k } else { 1.0 + k };
            c = c.map(|v| 0.5 + (v - 0.5) * k);
        }
        if self.brightness != 0.0 {
            let b = self.brightness as f32 / 100.0;
            c = c.map(|v| if b > 0.0 { v + (1.0 - v) * b } else { v * (1.0 + b) });
        }
        if let Some(t) = self.tint {
            let to = [t.r(), t.g(), t.b()].map(|v| f32::from(v) / 255.0);
            let (l, tl, k) = (luma(c).clamp(0.0, 1.0), luma(to).clamp(0.02, 0.98), f32::from(t.a()) / 255.0);
            // Black, through the colour at its own lightness, to white.
            let toned = to.map(|v| if l < tl { v * l / tl } else { v + (1.0 - v) * (l - tl) / (1.0 - tl) });
            c = [0, 1, 2].map(|i| c[i] + (toned[i] - c[i]) * k);
        }
        c.map(|v| v.clamp(0.0, 1.0))
    }
}

/// Which parts of an element show: shapes and brush strokes that show or hide, one over another,
/// on a layer's shapes if it names one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LookMask {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<MaskMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<MaskLayer>,
    /// Shows what it would hide, and hides what it would show.
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
    /// How soft its edges are, in millimetres.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub feather: f64,
}

/// A shape of a mask, or a brush stroke.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskMark {
    /// Its points, as shares of the element's box across and down (outside 0 to 1, past it).
    pub points: Vec<[f64; 2]>,
    /// 0: the closed shape through the points. Else a brush stroke this wide (mm) along them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
    /// Hides rather than shows.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hide: bool,
}

/// A map layer's shapes as a mask, as a map frame places them on the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskLayer {
    pub name: String,
    /// The map frame; the element itself when it is one, else the page's first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u32>,
    /// The shapes grown by this much (mm): sea along a coast. Lines and points are drawn this
    /// wide about.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub grow: f64,
}

impl LookMask {
    /// The most shapes and strokes, and the most points in all.
    pub const MAX_MARKS: usize = 400;
    pub const MAX_POINTS: usize = 60_000;
    pub const MAX_FEATHER: f64 = 40.0;
    /// How far past a frame a layer's shapes may take its map (mm).
    pub const LAYER_REACH: f64 = 25.0;
    /// How far past a frame anything may.
    pub const MAX_REACH: f64 = 80.0;

    fn clamp(&mut self) {
        let within = |v: f64, m: f64| if v.is_finite() { v.clamp(0.0, m) } else { 0.0 };
        self.feather = within(self.feather, LookMask::MAX_FEATHER);
        if let Some(l) = &mut self.layer {
            l.grow = within(l.grow, LookMask::LAYER_REACH);
        }
        let mut left = LookMask::MAX_POINTS;
        for m in &mut self.marks {
            m.width = within(m.width, 500.0);
            m.points.retain(|p| p.iter().all(|v| v.is_finite() && v.abs() <= 1000.0));
            m.points.truncate(left);
            left -= m.points.len();
        }
        self.marks.retain(|m| !m.points.is_empty());
        self.marks.truncate(LookMask::MAX_MARKS);
    }

    /// Whether everything shows before the first mark: a mask begun by hiding hides from a whole.
    pub fn starts_shown(&self) -> bool {
        self.layer.is_none() && self.marks.first().is_none_or(|m| m.hide)
    }

    /// How far past a box `w` × `h` mm it lets something show, on the side it goes furthest (mm).
    pub fn reach(&self, w: f64, h: f64) -> f64 {
        let past = |m: &MaskMark| {
            m.points
                .iter()
                .map(|[x, y]| (-x).max(x - 1.0).max(0.0).mul_add(w, 0.0).max((-y).max(y - 1.0).max(0.0) * h) + m.width / 2.0)
                .fold(0.0, f64::max)
        };
        let marks = self.marks.iter().filter(|m| !m.hide).map(past).fold(0.0, f64::max);
        let layer = if self.layer.is_some() { LookMask::LAYER_REACH } else { 0.0 };
        (marks.max(layer) + self.feather).min(LookMask::MAX_REACH)
    }
}

impl Look {
    /// The widest outline (points).
    pub const MAX_OUTLINE: f64 = 40.0;
    /// The widest blur of a shadow or glow (points).
    pub const MAX_SOFT: f32 = 60.0;

    /// Its numbers brought into range, and what is past the limits left out.
    pub fn clamp(&mut self) {
        let soft = |s: DropShadow| {
            let s = s.clamped();
            DropShadow { blur: s.blur.clamp(0.0, Look::MAX_SOFT), ..s }
        };
        self.opacity = if self.opacity.is_finite() { self.opacity.clamp(0.0, 1.0) } else { 1.0 };
        self.shadow = self.shadow.map(soft);
        self.glow = self.glow.map(|g| DropShadow { offset_x: 0.0, offset_y: 0.0, ..soft(g) });
        self.outline = self.outline.filter(|o| o.width.is_finite() && o.width > 0.0);
        if let Some(o) = &mut self.outline {
            o.width = o.width.min(Look::MAX_OUTLINE);
        }
        self.adjust = self.adjust.clamped();
        for m in [&mut self.mask, &mut self.pop_out].into_iter().flatten() {
            m.clamp();
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Look::default()
    }

    /// Whether its pixels are worked on: anything but how see-through it is and how it blends.
    pub fn works_pixels(&self) -> bool {
        self.shadow.is_some() || self.glow.is_some() || self.outline.is_some() || self.mask.is_some() || !self.adjust.is_default()
    }

    /// How far it draws past an element's box `w` × `h` mm (mm).
    pub fn reach(&self, w: f64, h: f64) -> f64 {
        let soft = |s: &DropShadow| f64::from(s.blur * 1.5 + s.offset_x.abs().max(s.offset_y.abs())) / PT_PER_MM;
        let round = [self.shadow.as_ref().map(soft), self.glow.as_ref().map(soft), self.outline.map(|o| o.width / PT_PER_MM)];
        let round = round.into_iter().flatten().fold(0.0, f64::max) + self.adjust.blur * 1.5 / PT_PER_MM;
        round + self.pop_out.as_ref().map_or(0.0, |p| p.reach(w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjustments_keep_grey_grey_and_go_the_way_they_say() {
        let grey = [0.5; 3];
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
        assert!(near(Adjust { hue: 90.0, saturation: 80.0, contrast: 40.0, ..Adjust::default() }.color(grey), grey));
        let red = [0.8, 0.2, 0.2];
        let c = Adjust { saturation: -100.0, ..Adjust::default() }.color(red);
        assert!((c[0] - c[1]).abs() < 1e-3 && (c[1] - c[2]).abs() < 1e-3);
        let green = Adjust { hue: 120.0, ..Adjust::default() }.color(red);
        assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
        let warm = Adjust { warmth: 100.0, ..Adjust::default() }.color(grey);
        assert!(warm[0] > warm[2]);
        assert_eq!(Adjust { brightness: 100.0, ..Adjust::default() }.color(red), [1.0; 3]);
        assert_eq!(Adjust { blur: 1e9, hue: f64::NAN, ..Adjust::default() }.clamped().blur, Adjust::MAX_BLUR);
    }

    #[test]
    fn a_mask_says_where_it_starts_and_how_far_it_reaches() {
        let mark = |hide, points: &[[f64; 2]]| MaskMark { points: points.to_vec(), width: 0.0, hide };
        let mut m = LookMask::default();
        assert!(m.starts_shown());
        m.marks.push(mark(false, &[[0.0, 0.0], [1.0, 0.0], [0.5, -0.2]]));
        assert!(!m.starts_shown());
        assert!((m.reach(100.0, 50.0) - 10.0).abs() < 1e-9);
        m.marks.insert(0, mark(true, &[[5.0, 5.0]]));
        assert!(m.starts_shown() && (m.reach(100.0, 50.0) - 10.0).abs() < 1e-9, "what hides reaches nowhere");
    }

    #[test]
    fn a_plain_look_saves_as_nothing() {
        assert_eq!(serde_json::to_string(&Look::default()).unwrap(), "{}");
        assert_eq!(serde_json::from_str::<Look>("{}").unwrap(), Look::default());
    }
}
