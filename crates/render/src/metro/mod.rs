//! Metro maps: stations on a grid joined by coloured lines that run straight or at 45 degrees,
//! side by side where they share the way, with interchanges, names, rivers and a key. For a
//! network, and as an infographic for what only has an order: a course, a workflow, a timeline.
//!
//! A [`Metro`] is what is kept. [`draw`] sets it out as lines and words in millimetres, which the
//! tab paints and [`page`] turns into a page layout's elements (so PNG, SVG and PDF are a
//! layout's). [`list`] reads one from a list or a table; [`place`] gives its stations places.

use rustgis_map::Rgba;
use rustgis_map::layout::PathNode;
use serde::{Deserialize, Serialize};

mod labels;
pub mod list;
mod out;
pub mod place;
pub mod route;

pub use out::{fill, page};

/// A place: grid cells across and down, or millimetres once drawn.
pub type Spot = [f64; 2];

/// The most of each a map keeps (files are hostile).
pub const MOST_STATIONS: usize = 400;
pub const MOST_LINES: usize = 40;
pub const MOST_AREAS: usize = 40;
const MOST_CHARS: usize = 200;
/// How far from the middle a station can be, in cells.
const FAR: f64 = 500.0;

/// The side of its station a name is on; `Auto`, where it is clearest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    #[default]
    Auto,
    Right,
    Left,
    Above,
    Below,
    AboveRight,
    AboveLeft,
    BelowRight,
    BelowLeft,
    /// Slanted up to the right, over the station, or down to the right, under it.
    SlantUp,
    SlantDown,
}

impl Side {
    pub const ALL: [(Side, &'static str); 11] = [
        (Side::Auto, "Automatic"),
        (Side::Right, "Right"),
        (Side::Left, "Left"),
        (Side::Above, "Above"),
        (Side::Below, "Below"),
        (Side::AboveRight, "Above right"),
        (Side::AboveLeft, "Above left"),
        (Side::BelowRight, "Below right"),
        (Side::BelowLeft, "Below left"),
        (Side::SlantUp, "Slanted, above"),
        (Side::SlantDown, "Slanted, below"),
    ];
}

/// How a station is marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mark {
    /// An interchange where lines meet, else a stop.
    #[default]
    Auto,
    Stop,
    Interchange,
    /// Larger: a main station, a milestone.
    Major,
    /// Nothing is drawn: a place the line bends at.
    Bend,
}

impl Mark {
    pub const ALL: [(Mark, &'static str); 5] = [
        (Mark::Auto, "Automatic"),
        (Mark::Stop, "Plain stop"),
        (Mark::Interchange, "Interchange"),
        (Mark::Major, "Main station"),
        (Mark::Bend, "Bend only"),
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    /// In a second language, or a note under the name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name2: String,
    pub at: Spot,
    #[serde(default)]
    pub side: Side,
    #[serde(default)]
    pub mark: Mark,
}

/// How a line is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stroke {
    #[default]
    Solid,
    /// Two thin lines: a light railway, a part-time service.
    Double,
    /// Planned, being built.
    Dashed,
}

impl Stroke {
    pub const ALL: [(Stroke, &'static str); 3] = [(Stroke::Solid, "Solid"), (Stroke::Double, "Double"), (Stroke::Dashed, "Dashed")];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name2: String,
    /// A letter or number on its badges; empty for its place among the lines.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub badge: String,
    pub color: Rgba,
    #[serde(default)]
    pub stroke: Stroke,
    /// The stations it calls at, in order.
    pub stops: Vec<u32>,
    /// Back to its first station from its last.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ring: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AreaKind {
    #[default]
    River,
    Park,
}

/// A river as a band, or a park, lake or district as a patch, under the lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    #[serde(default)]
    pub kind: AreaKind,
    #[serde(default)]
    pub name: String,
    pub points: Vec<Spot>,
    /// A river's, in cells.
    #[serde(default = "river_width")]
    pub width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba>,
}

fn river_width() -> f64 {
    0.8
}

/// The styles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    /// Wide lines, white dots and open interchanges.
    #[default]
    Soft,
    /// Narrow lines, ticks for stops.
    Ticks,
    /// Thick lines side by side with a badge at each stop.
    Badges,
    /// As the first, on a dark page.
    Night,
}

impl Look {
    pub const ALL: [(Look, &'static str); 4] =
        [(Look::Soft, "Dots"), (Look::Ticks, "Ticks"), (Look::Badges, "Badges"), (Look::Night, "Night")];
}

/// Which of a station's names are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Names {
    #[default]
    Both,
    First,
    Second,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Metro {
    pub name: String,
    pub title: String,
    pub subtitle: String,
    pub stations: Vec<Station>,
    pub lines: Vec<Line>,
    pub areas: Vec<Area>,
    pub look: Look,
    pub names: Names,
    /// The names' size in points, and a grid cell's in millimetres.
    pub size: f64,
    pub cell: f64,
    /// Each line's name at its start, and a key of the lines.
    pub ends: bool,
    pub key: bool,
    /// Where the key is, in cells; none: under the map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_at: Option<Spot>,
}

impl Default for Metro {
    fn default() -> Self {
        Metro {
            name: String::new(),
            title: String::new(),
            subtitle: String::new(),
            stations: Vec::new(),
            lines: Vec::new(),
            areas: Vec::new(),
            look: Look::default(),
            names: Names::default(),
            size: 8.0,
            cell: 12.0,
            ends: false,
            key: true,
            key_at: None,
        }
    }
}

/// The colours new lines take, in turn: apart from each other for the colour-blind too as far as
/// eight can be.
pub const COLORS: [Rgba; 10] = [
    Rgba::rgb(0x1F, 0x77, 0xB4),
    Rgba::rgb(0xE0, 0x5A, 0x2B),
    Rgba::rgb(0x2C, 0x9C, 0x5E),
    Rgba::rgb(0x8E, 0x5B, 0xB5),
    Rgba::rgb(0xE3, 0xA5, 0x1A),
    Rgba::rgb(0xC8, 0x3E, 0x73),
    Rgba::rgb(0x17, 0xA3, 0xB3),
    Rgba::rgb(0x7A, 0x5C, 0x43),
    Rgba::rgb(0x6B, 0x75, 0x82),
    Rgba::rgb(0x8D, 0xB0, 0x2B),
];

impl Metro {
    /// Bounds a map read from a file: counts, texts and places held, stops that aren't stations
    /// let go.
    pub fn clamp(&mut self) {
        let num = |v: f64, lo: f64, hi: f64, or: f64| if v.is_finite() { v.clamp(lo, hi) } else { or };
        let cut = |s: &mut String| {
            if let Some((at, _)) = s.char_indices().nth(MOST_CHARS) {
                s.truncate(at);
            }
        };
        self.size = num(self.size, 3.0, 40.0, 8.0);
        self.cell = num(self.cell, 4.0, 60.0, 12.0);
        self.stations.truncate(MOST_STATIONS);
        self.lines.truncate(MOST_LINES);
        self.areas.truncate(MOST_AREAS);
        let mut seen = std::collections::HashSet::new();
        self.stations.retain(|s| seen.insert(s.id));
        for s in &mut self.stations {
            s.at = s.at.map(|v| num(v, -FAR, FAR, 0.0));
            cut(&mut s.name);
            cut(&mut s.name2);
        }
        for l in &mut self.lines {
            l.stops.retain(|s| seen.contains(s));
            l.stops.dedup();
            l.stops.truncate(MOST_STATIONS);
            [&mut l.name, &mut l.name2, &mut l.badge].into_iter().for_each(cut);
        }
        for a in &mut self.areas {
            a.points.truncate(200);
            a.points.iter_mut().for_each(|p| *p = p.map(|v| num(v, -FAR, FAR, 0.0)));
            a.width = num(a.width, 0.1, 10.0, 0.8);
            cut(&mut a.name);
        }
        for t in [&mut self.name, &mut self.title, &mut self.subtitle] {
            cut(t);
        }
        self.key_at = self.key_at.map(|p| p.map(|v| num(v, -FAR, FAR, 0.0)));
    }

    pub fn is_empty(&self) -> bool {
        self.stations.is_empty() && self.lines.is_empty() && self.areas.is_empty()
    }

    pub fn station(&self, id: u32) -> Option<&Station> {
        self.stations.iter().find(|s| s.id == id)
    }

    pub fn station_mut(&mut self, id: u32) -> Option<&mut Station> {
        self.stations.iter_mut().find(|s| s.id == id)
    }

    /// Adds a station at `at`; none when the map is full.
    pub fn add_station(&mut self, name: impl Into<String>, at: Spot) -> Option<u32> {
        if self.stations.len() >= MOST_STATIONS {
            return None;
        }
        let id = self.stations.iter().map(|s| s.id).max().unwrap_or(0).checked_add(1)?;
        self.stations.push(Station { id, name: name.into(), name2: String::new(), at, side: Side::Auto, mark: Mark::Auto });
        Some(id)
    }

    /// Adds a line in the next colour.
    pub fn add_line(&mut self, name: impl Into<String>) -> Option<usize> {
        if self.lines.len() >= MOST_LINES {
            return None;
        }
        let used = |c: &Rgba| self.lines.iter().filter(|l| l.color == *c).count();
        let color = COLORS.iter().min_by_key(|c| used(c)).copied().unwrap_or(Rgba::rgb(0x33, 0x33, 0x33));
        self.lines.push(Line {
            name: name.into(),
            name2: String::new(),
            badge: String::new(),
            color,
            stroke: Stroke::Solid,
            stops: Vec::new(),
            ring: false,
        });
        Some(self.lines.len() - 1)
    }

    /// Takes a station away, and out of its lines.
    pub fn remove_station(&mut self, id: u32) {
        self.stations.retain(|s| s.id != id);
        for l in &mut self.lines {
            l.stops.retain(|s| *s != id);
            l.stops.dedup();
        }
    }

    /// Takes a line away, with the stations only it called at.
    pub fn remove_line(&mut self, i: usize) {
        if i >= self.lines.len() {
            return;
        }
        let gone = self.lines.remove(i);
        let kept: std::collections::HashSet<u32> = self.lines.iter().flat_map(|l| l.stops.iter().copied()).collect();
        self.stations.retain(|s| kept.contains(&s.id) || !gone.stops.contains(&s.id));
    }

    /// The lines that call at a station.
    pub fn lines_at(&self, id: u32) -> Vec<usize> {
        (0..self.lines.len()).filter(|i| self.lines.get(*i).is_some_and(|l| l.stops.contains(&id))).collect()
    }

    /// The letters or number on a line's badges.
    pub fn badge(&self, i: usize) -> String {
        self.lines.get(i).map(|l| l.badge.trim()).filter(|b| !b.is_empty()).map_or_else(|| (i + 1).to_string(), str::to_string)
    }

    /// A name's lines as shown: the first, and the second under it.
    fn shown<'a>(&self, name: &'a str, name2: &'a str) -> (&'a str, &'a str) {
        match self.names {
            Names::Both => (name, name2),
            Names::First => (name, ""),
            Names::Second if name2.trim().is_empty() => (name, ""),
            Names::Second => (name2, ""),
        }
    }
}

/// What a part of the drawing is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    Area(usize),
    Line(usize),
    Station(u32),
    Title,
    Key,
}

/// A stroke, its width and dashes in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Pen {
    pub color: Rgba,
    pub width: f64,
    pub dash: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A piece of the drawing, in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Path {
        of: Of,
        nodes: Vec<PathNode>,
        closed: bool,
        fill: Option<Rgba>,
        pens: Vec<Pen>,
        /// Flat ends rather than round ones.
        flat: bool,
    },
    /// Words in a box `size` large round `mid`, turned `angle` degrees clockwise about it.
    Text { of: Of, text: String, mid: Spot, size: Spot, pt: f64, align: Align, bold: bool, color: Rgba, angle: f64 },
}

/// A map set out.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub parts: Vec<Part>,
    /// Left, top, right, bottom.
    pub bounds: [f64; 4],
    /// Each line's way, its corners not yet rounded, for what is under the pointer: with each
    /// stretch, the stop it leaves (by its place in the line).
    pub tracks: Vec<Vec<(Spot, usize)>>,
    /// Where each station's mark is, and how far it reaches.
    pub stations: Vec<(u32, Spot, f64)>,
    /// The key's box.
    pub key: Option<[f64; 4]>,
    pub paper: Rgba,
    pub line_width: f64,
}

/// A look's measures (millimetres) and colours.
#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub width: f64,
    pub step: f64,
    pub radius: f64,
    pub ink: Rgba,
    pub dim: Rgba,
    pub paper: Rgba,
    pub river: Rgba,
    pub park: Rgba,
}

pub(crate) fn style(m: &Metro) -> Style {
    let ink = Rgba::rgb(0x1D, 0x2A, 0x36);
    let day = Style {
        width: 0.2,
        step: 0.225,
        radius: 0.45,
        ink,
        dim: Rgba::rgb(0x5C, 0x6B, 0x78),
        paper: Rgba::rgb(0xFF, 0xFF, 0xFF),
        river: Rgba::rgb(0xCF, 0xE3, 0xF2),
        park: Rgba::rgb(0xE1, 0xEE, 0xD6),
    };
    let s = match m.look {
        Look::Soft => day,
        Look::Ticks => Style { width: 0.12, step: 0.14, radius: 0.35, ..day },
        Look::Badges => Style { width: 0.33, step: 0.355, radius: 0.55, ..day },
        Look::Night => Style {
            ink: Rgba::rgb(0xF2, 0xF5, 0xF8),
            dim: Rgba::rgb(0xA9, 0xB8, 0xC6),
            paper: Rgba::rgb(0x16, 0x20, 0x2B),
            river: Rgba::rgb(0x1F, 0x3A, 0x52),
            park: Rgba::rgb(0x22, 0x3B, 0x30),
            ..day
        },
    };
    Style { width: s.width * m.cell, step: s.step * m.cell, radius: s.radius * m.cell, ..s }
}

pub use labels::draw;

#[cfg(test)]
mod tests;
