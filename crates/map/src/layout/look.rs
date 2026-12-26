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
    /// A border of lines round the element's box, outside it: a map's neatline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<LookBorder>,
    /// The grain of paper or cloth over what it draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<Texture>,
    /// Two colours laid over it, one giving way to the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient2>,
    /// A shadow inside its edges, as if cut out of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<DropShadow>,
    /// Its edges raised, lit from one side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bevel: Option<Bevel>,
    /// Bent into an arc: −100 (down) to 100 (up, half a circle).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bend: f64,
    /// Turned about its middle, degrees clockwise.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f64,
    /// Shows only where the item under it does: a picture inside letters or a shape.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clip: bool,
    /// Light laid over its box: a planet's air, sparks, a flare, darkened corners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Light>,
    /// Stood in the map's ground, its hills in front of its foot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink: Option<Sink>,
}

/// What light a look lays over an element's box, whether it draws anything there itself or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LightKind {
    /// The edge of the planet: its bright air, and space with stars past it.
    #[default]
    Atmosphere,
    /// Small lights strewn about, as cities at night.
    Sparks,
    /// One star of light in the middle.
    Flare,
    /// Its corners darkened.
    Vignette,
}

impl LightKind {
    pub const ALL: [LightKind; 4] = [LightKind::Atmosphere, LightKind::Sparks, LightKind::Flare, LightKind::Vignette];

    pub fn code(self) -> &'static str {
        match self {
            LightKind::Atmosphere => "atmosphere",
            LightKind::Sparks => "sparks",
            LightKind::Flare => "flare",
            LightKind::Vignette => "vignette",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LightKind::Atmosphere => "Planet's Edge",
            LightKind::Sparks => "Sparks",
            LightKind::Flare => "Flare",
            LightKind::Vignette => "Dark Corners",
        }
    }

    pub fn from_code(c: &str) -> Option<LightKind> {
        LightKind::ALL.into_iter().find(|x| x.code().eq_ignore_ascii_case(c.trim()))
    }
}

/// A light over an element's box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub kind: LightKind,
    pub color: Rgba,
    /// 0 to 100.
    pub strength: f64,
    /// 0 to 100: how far in the air or the dark comes, how large the sparks and the flare are.
    pub size: f64,
    /// Which side the planet's edge is on: degrees clockwise from the top.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
}

impl Light {
    pub const USUAL: Light =
        Light { kind: LightKind::Atmosphere, color: Rgba([0x35, 0xC4, 0xE8, 0xFF]), strength: 80.0, size: 50.0, angle: 290.0 };
}

/// How deep an element stands in the ground of the map frame under it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sink {
    /// 0 (on it) to 100 (only its top shows over high ground).
    pub depth: f64,
}

/// How a border's lines are set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BorderKind {
    /// One solid band.
    Band,
    /// A thick line outside a thin one.
    Double,
    /// An atlas's: a heavy line at the map, a band for degrees, then fine lines and a heavy one.
    #[default]
    Atlas,
    /// A chart's: black and white by turns, a degree step each.
    Checker,
    /// A thin line, set off from the map.
    Fine,
    /// Three lines, the outer and inner heavy.
    Triple,
    /// A band with a light line let into it.
    Inlay,
    /// The same with round corners.
    Rounded,
    /// Black and white by turns, with round corners.
    RoundChecker,
    /// Two thin lines with a square at each corner.
    Squares,
    /// Dashes.
    Dashed,
    /// Round dots.
    Dotted,
    /// Dashes with round corners.
    RoundDashed,
    /// Two lines, their corners scooped out.
    Plaque,
    /// Two lines with squares linked at the corners.
    Deco,
    /// Two lines with a star of four points at each corner.
    Stars,
    /// A heavy line, its corners cut.
    Octagon,
    /// A band with cut corners and a second colour let into it.
    OctagonInlay,
    /// A band wider at the corners, which are cut across the map.
    Mount,
    /// Slanted stripes, as an airmail envelope's.
    Stripes,
    /// Ticks and blocks along it, as a ruler.
    Ruler,
    /// Two colours, with a gem at the middle of the top.
    Crest,
    /// A gilded band with scrolls and leaves at the corners.
    Ornate,
    /// Two lines with leaves at the corners.
    Leaves,
    /// A band with cut stones at the corners.
    Facets,
}

impl BorderKind {
    pub const ALL: [BorderKind; 25] = [
        BorderKind::Atlas,
        BorderKind::Checker,
        BorderKind::Double,
        BorderKind::Band,
        BorderKind::Fine,
        BorderKind::Triple,
        BorderKind::Inlay,
        BorderKind::Rounded,
        BorderKind::RoundChecker,
        BorderKind::Squares,
        BorderKind::Dashed,
        BorderKind::Dotted,
        BorderKind::RoundDashed,
        BorderKind::Plaque,
        BorderKind::Deco,
        BorderKind::Stars,
        BorderKind::Octagon,
        BorderKind::OctagonInlay,
        BorderKind::Mount,
        BorderKind::Stripes,
        BorderKind::Ruler,
        BorderKind::Crest,
        BorderKind::Ornate,
        BorderKind::Leaves,
        BorderKind::Facets,
    ];

    /// Whether it came after the first five: an older reader can't read it.
    pub fn is_newer(self) -> bool {
        !matches!(self, BorderKind::Atlas | BorderKind::Checker | BorderKind::Double | BorderKind::Band | BorderKind::Fine)
    }

    /// The colours it starts in: its lines, and between them.
    pub fn usual(self) -> (Rgba, Rgba) {
        let (color, paper) = match self {
            BorderKind::Inlay => ("#0B4DB8", "#FFFFFF"),
            BorderKind::Rounded => ("#0B4DB8", "#FFFFFF"),
            BorderKind::Mount => ("#0B3F94", "#9FC3F2"),
            BorderKind::Stripes => ("#1F6FD6", "#FFFFFF"),
            BorderKind::Crest => ("#D99A1C", "#0F4596"),
            BorderKind::Ornate => ("#D9981E", "#FFFFFF"),
            BorderKind::Leaves => ("#2E9140", "#FFFFFF"),
            BorderKind::Facets => ("#1F7A45", "#1C6F8C"),
            BorderKind::OctagonInlay => ("#14181F", "#3A6EA8"),
            BorderKind::Plaque => ("#1B2B4B", "#FFFFFF"),
            _ => return (LookBorder::USUAL.color, LookBorder::USUAL.paper),
        };
        (Rgba::from_hex(color).unwrap_or(LookBorder::USUAL.color), Rgba::from_hex(paper).unwrap_or(LookBorder::USUAL.paper))
    }

    pub fn code(self) -> &'static str {
        match self {
            BorderKind::Band => "band",
            BorderKind::Double => "double",
            BorderKind::Atlas => "atlas",
            BorderKind::Checker => "checker",
            BorderKind::Fine => "fine",
            BorderKind::Triple => "triple",
            BorderKind::Inlay => "inlay",
            BorderKind::Rounded => "rounded",
            BorderKind::RoundChecker => "roundChecker",
            BorderKind::Squares => "squares",
            BorderKind::Dashed => "dashed",
            BorderKind::Dotted => "dotted",
            BorderKind::RoundDashed => "roundDashed",
            BorderKind::Plaque => "plaque",
            BorderKind::Deco => "deco",
            BorderKind::Stars => "stars",
            BorderKind::Octagon => "octagon",
            BorderKind::OctagonInlay => "octagonInlay",
            BorderKind::Mount => "mount",
            BorderKind::Stripes => "stripes",
            BorderKind::Ruler => "ruler",
            BorderKind::Crest => "crest",
            BorderKind::Ornate => "ornate",
            BorderKind::Leaves => "leaves",
            BorderKind::Facets => "facets",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BorderKind::Band => "Solid Band",
            BorderKind::Double => "Double Line",
            BorderKind::Atlas => "Atlas",
            BorderKind::Checker => "Checkered",
            BorderKind::Fine => "Fine Line",
            BorderKind::Triple => "Triple Line",
            BorderKind::Inlay => "Inlaid Band",
            BorderKind::Rounded => "Rounded Band",
            BorderKind::RoundChecker => "Rounded Checkered",
            BorderKind::Squares => "Corner Squares",
            BorderKind::Dashed => "Dashed",
            BorderKind::Dotted => "Dotted",
            BorderKind::RoundDashed => "Rounded Dashes",
            BorderKind::Plaque => "Plaque",
            BorderKind::Deco => "Art Deco",
            BorderKind::Stars => "Corner Stars",
            BorderKind::Octagon => "Cut Corners",
            BorderKind::OctagonInlay => "Cut Corners, Inlaid",
            BorderKind::Mount => "Photo Mount",
            BorderKind::Stripes => "Slanted Stripes",
            BorderKind::Ruler => "Ruler",
            BorderKind::Crest => "Crest",
            BorderKind::Ornate => "Gilded Scrolls",
            BorderKind::Leaves => "Leaves",
            BorderKind::Facets => "Cut Stones",
        }
    }

    pub fn from_code(c: &str) -> Option<BorderKind> {
        BorderKind::ALL.into_iter().find(|x| x.code().eq_ignore_ascii_case(c.trim()))
    }
}

/// Lines round an element, outside its box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookBorder {
    #[serde(default)]
    pub kind: BorderKind,
    pub color: Rgba,
    /// Between the lines; clear for the page to show.
    pub paper: Rgba,
    /// From the element's box to its outer edge (mm).
    pub width: f64,
    /// Degrees along it, where the element is a map frame.
    #[serde(default, skip_serializing_if = "is_false")]
    pub degrees: bool,
}

impl LookBorder {
    pub const MAX_WIDTH: f64 = 40.0;
    /// What a border starts as.
    pub const USUAL: LookBorder = LookBorder {
        kind: BorderKind::Atlas,
        color: Rgba([0x14, 0x14, 0x14, 0xFF]),
        paper: Rgba([0xFF, 0xFF, 0xFF, 0xFF]),
        width: 6.0,
        degrees: true,
    };
}

/// What a texture is the grain of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextureKind {
    #[default]
    Paper,
    /// A sheet that was folded, its creases straight.
    Folded,
    Crumpled,
    Canvas,
    /// Stained, and darker toward its edges.
    Worn,
}

impl TextureKind {
    pub const ALL: [TextureKind; 5] =
        [TextureKind::Paper, TextureKind::Folded, TextureKind::Crumpled, TextureKind::Canvas, TextureKind::Worn];

    pub fn code(self) -> &'static str {
        match self {
            TextureKind::Paper => "paper",
            TextureKind::Folded => "folded",
            TextureKind::Crumpled => "crumpled",
            TextureKind::Canvas => "canvas",
            TextureKind::Worn => "worn",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TextureKind::Paper => "Paper",
            TextureKind::Folded => "Folded Paper",
            TextureKind::Crumpled => "Crumpled Paper",
            TextureKind::Canvas => "Canvas",
            TextureKind::Worn => "Old Paper",
        }
    }

    pub fn from_code(c: &str) -> Option<TextureKind> {
        TextureKind::ALL.into_iter().find(|x| x.code().eq_ignore_ascii_case(c.trim()))
    }
}

/// A texture over what an element draws.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub kind: TextureKind,
    /// 0 (none) to 100.
    pub strength: f64,
    /// How large its folds and stains are (mm).
    pub size: f64,
}

impl Texture {
    pub const USUAL: Texture = Texture { kind: TextureKind::Paper, strength: 50.0, size: 45.0 };
    pub const SIZE: (f64, f64) = (5.0, 300.0);
}

/// Two colours over an element, each as strong as its alpha.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient2 {
    pub from: Rgba,
    pub to: Rgba,
    /// 0: from the left to the right; 90: from the top down.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
}

impl Gradient2 {
    pub const USUAL: Gradient2 = Gradient2 { from: Rgba([0xF6, 0xB0, 0x3C, 0xFF]), to: Rgba([0xC2, 0x2E, 0x6A, 0xFF]), angle: 90.0 };
}

/// Edges raised and lit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bevel {
    /// How far in from the edge the slope runs (points).
    pub depth: f64,
    /// 0 to 100.
    pub strength: f64,
    /// Where the light comes from: degrees clockwise from the top.
    pub angle: f64,
}

impl Bevel {
    pub const USUAL: Bevel = Bevel { depth: 4.0, strength: 60.0, angle: 315.0 };
    pub const MAX_DEPTH: f64 = 30.0;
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
            border: None,
            texture: None,
            gradient: None,
            inner: None,
            bevel: None,
            bend: 0.0,
            turn: 0.0,
            clip: false,
            light: None,
            sink: None,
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
        let within = |v: f64, lo: f64, hi: f64| if v.is_finite() { v.clamp(lo, hi) } else { lo.max(0.0) };
        self.border = self.border.filter(|b| b.width.is_finite() && b.width > 0.0);
        if let Some(b) = &mut self.border {
            b.width = b.width.min(LookBorder::MAX_WIDTH);
        }
        if let Some(t) = &mut self.texture {
            t.strength = within(t.strength, 0.0, 100.0);
            t.size = within(t.size, Texture::SIZE.0, Texture::SIZE.1);
        }
        if let Some(g) = &mut self.gradient {
            g.angle = within(g.angle, -360.0, 360.0);
        }
        self.inner = self.inner.map(soft);
        if let Some(b) = &mut self.bevel {
            b.depth = within(b.depth, 0.5, Bevel::MAX_DEPTH);
            b.strength = within(b.strength, 0.0, 100.0);
            b.angle = within(b.angle, -360.0, 360.0);
        }
        if let Some(l) = &mut self.light {
            l.strength = within(l.strength, 0.0, 100.0);
            l.size = within(l.size, 0.0, 100.0);
            l.angle = within(l.angle, -360.0, 360.0);
        }
        self.sink = self.sink.filter(|s| s.depth.is_finite() && s.depth > 0.0).map(|s| Sink { depth: s.depth.min(100.0) });
        self.bend = within(self.bend, -100.0, 100.0);
        self.turn = within(self.turn, -360.0, 360.0);
    }

    pub fn is_default(&self) -> bool {
        *self == Look::default()
    }

    /// Whether its pixels are worked on: anything but how see-through it is and how it blends.
    pub fn works_pixels(&self) -> bool {
        let edges = self.shadow.is_some() || self.glow.is_some() || self.outline.is_some() || self.mask.is_some();
        edges || !self.adjust.is_default() || self.paints_over() || self.bend != 0.0 || self.turn != 0.0 || self.clip
    }

    fn paints_over(&self) -> bool {
        self.texture.is_some()
            || self.gradient.is_some()
            || self.inner.is_some()
            || self.bevel.is_some()
            || self.light.is_some()
            || self.sink.is_some()
    }

    /// Whether it holds what came after looks did (borders, textures, gradients, inner shadows,
    /// bevels, lights, sinking, bends, turns, clipping): an older reader would leave it out.
    pub fn is_newer(&self) -> bool {
        self.border.is_some() || self.paints_over() || self.bend != 0.0 || self.turn != 0.0 || self.clip
    }

    /// How far it draws past an element's box `w` × `h` mm (mm).
    pub fn reach(&self, w: f64, h: f64) -> f64 {
        let soft = |s: &DropShadow| f64::from(s.blur * 1.5 + s.offset_x.abs().max(s.offset_y.abs())) / PT_PER_MM;
        let round = [self.shadow.as_ref().map(soft), self.glow.as_ref().map(soft), self.outline.map(|o| o.width / PT_PER_MM)];
        let round = round.into_iter().flatten().fold(0.0, f64::max) + self.adjust.blur * 1.5 / PT_PER_MM;
        // A crest stands above its border, and a star's points past it.
        let border = self.border.map_or(0.0, |b| if b.kind.is_newer() { b.width * 2.0 } else { b.width });
        let past = self.pop_out.as_ref().map_or(0.0, |p| p.reach(w, h)).max(border);
        // Turned or bent, a corner gets as far as half the box's diagonal from its middle.
        let swung = if self.turn != 0.0 || self.bend != 0.0 { (w.hypot(h) - w.min(h)) / 2.0 + w * 0.2 } else { 0.0 };
        round + past + swung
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
