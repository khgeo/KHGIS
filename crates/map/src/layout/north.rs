//! The north arrow's look.

use super::*;

/// A north arrow's look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrowStyle {
    /// A split arrowhead, one half filled.
    #[default]
    Classic,
    /// A four-point compass rose.
    Compass,
    /// A plain filled triangle.
    Triangle,
    /// An eight-point star.
    Star,
    /// A four-point star with small diagonal points, in a ring, with N, E, S and W round it.
    RoseRing,
    /// An eight-point rose with a ticked ring and the eight directions named.
    Rose8,
    /// A nautical rose: sixteen thin rays inside a double ring marked every five degrees.
    Nautical,
    /// A tall split needle over a heavy ring with cross hairs, N inside it.
    Needle,
    /// A plain arrow, its shaft and head, under its N.
    Arrow,
}

impl ArrowStyle {
    pub const ALL: [ArrowStyle; 9] = [
        ArrowStyle::Classic,
        ArrowStyle::Compass,
        ArrowStyle::Triangle,
        ArrowStyle::Star,
        ArrowStyle::RoseRing,
        ArrowStyle::Rose8,
        ArrowStyle::Nautical,
        ArrowStyle::Needle,
        ArrowStyle::Arrow,
    ];

    pub fn code(self) -> &'static str {
        match self {
            ArrowStyle::Classic => "classic",
            ArrowStyle::Compass => "compass",
            ArrowStyle::Triangle => "triangle",
            ArrowStyle::Star => "star",
            ArrowStyle::RoseRing => "rose",
            ArrowStyle::Rose8 => "rose8",
            ArrowStyle::Nautical => "nautical",
            ArrowStyle::Needle => "needle",
            ArrowStyle::Arrow => "arrow",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ArrowStyle::Classic => "Classic arrow",
            ArrowStyle::Compass => "Compass rose",
            ArrowStyle::Triangle => "Triangle",
            ArrowStyle::Star => "Star",
            ArrowStyle::RoseRing => "Compass rose in a ring",
            ArrowStyle::Rose8 => "Eight-point rose",
            ArrowStyle::Nautical => "Nautical rose",
            ArrowStyle::Needle => "Needle in a ring",
            ArrowStyle::Arrow => "Simple arrow",
        }
    }

    pub fn from_name(s: &str) -> Option<ArrowStyle> {
        ArrowStyle::ALL.into_iter().find(|v| v.code().eq_ignore_ascii_case(s.trim()))
    }
}
