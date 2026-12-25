//! The north arrow's look: pictures from a sheet of 32 supplied by YAM Sarath, each cut out with a
//! clear background, its N in it.

use super::*;

/// A north arrow's look, a picture each. The styles KHGIS drew itself before are read as the
/// picture nearest them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrowStyle {
    BlueRose,
    #[default]
    #[serde(alias = "Triangle", alias = "Arrow")]
    Classic,
    Blue,
    Needle,
    GoldRing,
    Fleur,
    GoldStar,
    Mountain,
    BlueChevrons,
    Red,
    Arcs,
    Facets,
    Leaf,
    World,
    Ring,
    Outline,
    RedBlueRose,
    #[serde(alias = "Star", alias = "RoseRing", alias = "Rose8", alias = "Nautical")]
    Compass,
    Gold,
    RedRing,
    Silver,
    Brush,
    Letter,
    Leaves,
    GoldRose,
    Globe,
    BrokenRing,
    NavyStar,
    Arch,
    GreyChevrons,
    RedWhite,
    ColorRing,
}

/// Each style in the sheet's order: its code, its name and its picture (PNG).
const STYLES: [(ArrowStyle, &str, &str, &[u8]); 32] = [
    (ArrowStyle::BlueRose, "blue-rose", "Blue compass rose", include_bytes!("../../assets/north/blue-rose.png")),
    (ArrowStyle::Classic, "classic", "Classic arrow", include_bytes!("../../assets/north/classic.png")),
    (ArrowStyle::Blue, "blue", "Blue arrow", include_bytes!("../../assets/north/blue.png")),
    (ArrowStyle::Needle, "needle", "Needle in a ring", include_bytes!("../../assets/north/needle.png")),
    (ArrowStyle::GoldRing, "gold-ring", "Gold and navy arrow in a ring", include_bytes!("../../assets/north/gold-ring.png")),
    (ArrowStyle::Fleur, "fleur", "Fleur-de-lis", include_bytes!("../../assets/north/fleur.png")),
    (ArrowStyle::GoldStar, "gold-star", "Gold and black star", include_bytes!("../../assets/north/gold-star.png")),
    (ArrowStyle::Mountain, "mountain", "Mountains in a ring", include_bytes!("../../assets/north/mountain.png")),
    (ArrowStyle::BlueChevrons, "blue-chevrons", "Blue chevrons", include_bytes!("../../assets/north/blue-chevrons.png")),
    (ArrowStyle::Red, "red", "Red arrow", include_bytes!("../../assets/north/red.png")),
    (ArrowStyle::Arcs, "arcs", "Arrow with arcs", include_bytes!("../../assets/north/arcs.png")),
    (ArrowStyle::Facets, "facets", "Blue faceted arrow", include_bytes!("../../assets/north/facets.png")),
    (ArrowStyle::Leaf, "leaf", "Green leaf", include_bytes!("../../assets/north/leaf.png")),
    (ArrowStyle::World, "world", "World map in a ring", include_bytes!("../../assets/north/world.png")),
    (ArrowStyle::Ring, "ring", "Black arrow in a ring", include_bytes!("../../assets/north/ring.png")),
    (ArrowStyle::Outline, "outline", "Outline arrow in a ring", include_bytes!("../../assets/north/outline.png")),
    (ArrowStyle::RedBlueRose, "red-blue-rose", "Red and blue compass rose", include_bytes!("../../assets/north/red-blue-rose.png")),
    (ArrowStyle::Compass, "compass", "Black compass rose", include_bytes!("../../assets/north/compass.png")),
    (ArrowStyle::Gold, "gold", "Gold arrow", include_bytes!("../../assets/north/gold.png")),
    (ArrowStyle::RedRing, "red-ring", "Red needle in a ring", include_bytes!("../../assets/north/red-ring.png")),
    (ArrowStyle::Silver, "silver", "Silver arrow", include_bytes!("../../assets/north/silver.png")),
    (ArrowStyle::Brush, "brush", "Arrow in a brushed ring", include_bytes!("../../assets/north/brush.png")),
    (ArrowStyle::Letter, "letter", "Arrow holding its N", include_bytes!("../../assets/north/letter.png")),
    (ArrowStyle::Leaves, "leaves", "Arrow between leaves", include_bytes!("../../assets/north/leaves.png")),
    (ArrowStyle::GoldRose, "gold-rose", "Gold compass rose", include_bytes!("../../assets/north/gold-rose.png")),
    (ArrowStyle::Globe, "globe", "Blue globe", include_bytes!("../../assets/north/globe.png")),
    (ArrowStyle::BrokenRing, "broken-ring", "Classic arrow in a ring", include_bytes!("../../assets/north/broken-ring.png")),
    (ArrowStyle::NavyStar, "navy-star", "Navy and gold star", include_bytes!("../../assets/north/navy-star.png")),
    (ArrowStyle::Arch, "arch", "Arrow in an arch", include_bytes!("../../assets/north/arch.png")),
    (ArrowStyle::GreyChevrons, "grey-chevrons", "Black and grey chevrons", include_bytes!("../../assets/north/grey-chevrons.png")),
    (ArrowStyle::RedWhite, "red-white", "Red and white arrow", include_bytes!("../../assets/north/red-white.png")),
    (ArrowStyle::ColorRing, "color-ring", "Arrow in a coloured ring", include_bytes!("../../assets/north/color-ring.png")),
];

static TABLE: [(ArrowStyle, &str, &str, &[u8]); 32] = STYLES;

/// The codes of the styles KHGIS drew itself before, and the picture each is now.
const BEFORE: [(&str, ArrowStyle); 6] = [
    ("triangle", ArrowStyle::Classic),
    ("arrow", ArrowStyle::Classic),
    ("star", ArrowStyle::Compass),
    ("rose", ArrowStyle::Compass),
    ("rose8", ArrowStyle::Compass),
    ("nautical", ArrowStyle::Compass),
];

impl ArrowStyle {
    pub const ALL: [ArrowStyle; 32] = {
        let mut all = [ArrowStyle::Classic; 32];
        let mut i = 0;
        while i < all.len() {
            all[i] = STYLES[i].0;
            i += 1;
        }
        all
    };

    fn row(self) -> &'static (ArrowStyle, &'static str, &'static str, &'static [u8]) {
        TABLE.get(self as usize).unwrap_or(&TABLE[1])
    }

    pub fn code(self) -> &'static str {
        self.row().1
    }

    pub fn label(self) -> &'static str {
        self.row().2
    }

    /// Its picture, a PNG with a clear background.
    pub fn png(self) -> &'static [u8] {
        self.row().3
    }

    /// Its picture's size and pixels (red, green, blue, alpha, not premultiplied).
    pub fn pixels(self) -> Option<(u32, u32, Vec<u8>)> {
        let img = image::load_from_memory_with_format(self.png(), image::ImageFormat::Png).ok()?.to_rgba8();
        Some((img.width(), img.height(), img.into_raw()))
    }

    /// The styles' codes, in a sentence.
    pub fn codes() -> String {
        TABLE.iter().map(|s| s.1).collect::<Vec<_>>().join(", ")
    }

    pub fn from_name(s: &str) -> Option<ArrowStyle> {
        let s = s.trim();
        let now = TABLE.iter().find(|v| v.1.eq_ignore_ascii_case(s)).map(|v| v.0);
        now.or_else(|| BEFORE.iter().find(|b| b.0.eq_ignore_ascii_case(s)).map(|b| b.1))
    }
}

/// Every style's picture small, fitted in the middle of a square `side` pixels wide, one square
/// under another: a gallery's thumbnails.
pub fn north_thumbnails(side: u32) -> Vec<u8> {
    let row = side as usize * 4;
    let mut out = vec![0u8; row * side as usize * ArrowStyle::ALL.len()];
    for (style, square) in ArrowStyle::ALL.iter().zip(out.chunks_exact_mut((row * side as usize).max(1))) {
        let Ok(img) = image::load_from_memory_with_format(style.png(), image::ImageFormat::Png) else { continue };
        // Clear pixels are black: premultiplied while shrinking, so they don't darken the edges.
        let mut img = img.to_rgba8();
        for p in img.pixels_mut() {
            let a = u16::from(p.0[3]);
            for c in &mut p.0[..3] {
                *c = (u16::from(*c) * a / 255) as u8;
            }
        }
        let k = f64::from(side) / f64::from(img.width().max(img.height()).max(1));
        let (w, h) = (((f64::from(img.width()) * k) as u32).max(1), ((f64::from(img.height()) * k) as u32).max(1));
        let small = image::imageops::resize(&img, w.min(side), h.min(side), image::imageops::FilterType::Triangle);
        let (x0, y0) = (((side - small.width()) / 2) as usize, ((side - small.height()) / 2) as usize);
        for (y, line) in small.as_raw().chunks_exact(small.width() as usize * 4).enumerate() {
            let at = (y0 + y) * row + x0 * 4;
            if let Some(to) = square.get_mut(at..at + line.len()) {
                to.copy_from_slice(line);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_is_its_own_clear_picture_and_the_ones_before_are_read() {
        let mut seen = std::collections::HashSet::new();
        for (i, s) in ArrowStyle::ALL.into_iter().enumerate() {
            assert_eq!(s as usize, i, "{s:?} is in its place in the list");
            assert_eq!(ArrowStyle::from_name(s.code()), Some(s));
            let (w, h, px) = s.pixels().unwrap();
            assert!(w > 200 && h > 300 && seen.insert(px.clone()), "{s:?}: {w} x {h}");
            // Its corners are clear, and it isn't all one thing.
            assert_eq!(px[3], 0, "{s:?}");
            assert!(px.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        }
        for (old, now) in BEFORE {
            assert_eq!(ArrowStyle::from_name(old), Some(now));
        }
        let old: ArrowStyle = serde_json::from_str("\"RoseRing\"").unwrap();
        assert_eq!(old, ArrowStyle::Compass);
        assert_eq!(serde_json::to_string(&ArrowStyle::BlueRose).unwrap(), "\"BlueRose\"");
        assert_eq!(north_thumbnails(48).len(), 48 * 48 * 4 * 32);
    }
}
