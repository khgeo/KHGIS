//! Lifelike styles (`layer.lifelike`): roads with their surface, lanes, kerbs, sidewalks, median and
//! trees, and railways, rivers, fields, orchards, paving, trees and more, drawn from strokes, fills
//! and small pictures any map keeps; and streets built at their real size from their centre lines
//! (`road.build`).
//!
//! A line's style is worked out in metres and scaled to the width asked for in points, so the same
//! numbers make the drawn road and the built one.

use std::fmt::Write as _;

use base64::Engine as _;
use rustgis_analysis::streets::{self, Median, StreetParams};
use rustgis_data::{Dataset, Field, FieldType, Geometry, GeometryType, Value as Attr};
use rustgis_geom::Coord;
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// The styles for each kind of layer: (id, name).
pub const LINES: [(&str, &str); 20] = [
    ("residential", "Residential"),
    ("villa", "Villa Estate"),
    ("boulevard", "Boulevard"),
    ("pedestrian", "Pedestrian"),
    ("highway", "Highway"),
    ("concrete", "Concrete Road"),
    ("gravel", "Gravel Road"),
    ("laterite", "Laterite Road"),
    ("track", "Farm Track"),
    ("cycle", "Cycle Path"),
    ("footpath", "Footpath"),
    ("railway", "Railway"),
    ("runway", "Runway"),
    ("river", "River"),
    ("canal", "Canal"),
    ("dike", "Dike"),
    ("hedge", "Hedge"),
    ("wall", "Brick Wall"),
    ("fence", "Fence"),
    ("pipeline", "Pipeline"),
];
pub const AREAS: [(&str, &str); 18] = [
    ("rice", "Rice Field"),
    ("flooded", "Flooded Rice"),
    ("dryField", "Dry Field"),
    ("vegetables", "Vegetable Beds"),
    ("orchard", "Orchard"),
    ("palms", "Palm Plantation"),
    ("forest", "Forest"),
    ("lawn", "Lawn"),
    ("lake", "Lake"),
    ("lotus", "Lotus Pond"),
    ("sand", "Sand"),
    ("soil", "Red Soil"),
    ("asphalt", "Asphalt"),
    ("concrete", "Concrete"),
    ("paver", "Pavers"),
    ("gravel", "Gravel"),
    ("tileRoof", "Tiled Roof"),
    ("metalRoof", "Metal Roof"),
];
pub const POINTS: [(&str, &str); 6] =
    [("tree", "Tree"), ("palm", "Palm"), ("shrub", "Shrub"), ("car", "Car"), ("boat", "Boat"), ("lamp", "Street Lamp")];
pub const SURFACES: [(&str, &str); 5] =
    [("asphalt", "Asphalt"), ("concrete", "Concrete"), ("paver", "Pavers"), ("gravel", "Gravel"), ("laterite", "Laterite")];

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("layer.lifelike", "Lifelike Style", "Style › Drawing", lifelike)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(super::need_feature_layer)
            .params(r#"{"layer"?, "style": for lines "residential"|"villa"|"boulevard"|"pedestrian"|"highway"|"concrete"|"gravel"|"laterite"|"track"|"cycle"|"footpath"|"railway"|"runway"|"river"|"canal"|"dike"|"hedge"|"wall"|"fence"|"pipeline"|"byClass" (each value of "field" its own road, told from words like motorway, residential, track, footway, rail, in English, OSM tags or Khmer); for polygons "rice"|"flooded"|"dryField"|"vegetables"|"orchard"|"palms"|"forest"|"lawn"|"lake"|"lotus"|"sand"|"soil"|"asphalt"|"concrete"|"paver"|"gravel"|"tileRoof"|"metalRoof"; for points "tree"|"palm"|"shrub"|"car"|"boat"|"lamp"; "none" (the plain symbol again), "size"?: points (a line's whole width, 2 to 90; an area's pattern, 6 to 120; a point's width, 3 to 80; default the style's), "field"?: byClass's field (default: the one named as a road's class), "surface"?: "asphalt"|"concrete"|"paver"|"gravel"|"laterite" (this and what follows for the roads up to laterite; default the style's), "lanes"?: 1 to 6, "sidewalk"?: "both"|"left"|"right"|"none", "median"?: "none"|"double" (two yellow lines)|"green" (planted), "markings"?: bool, "trees"?: bool, "kerb"?: bool, "width"?, "sidewalkWidth"?, "medianWidth"?: metres (a road's proportions)} (sizes are on screen or paper; road.build makes streets at their real size)"#),
        C::new("road.build", "Build Streets", "Style › Drawing", build)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(super::need_feature_layer)
            .params(r#"{"layer"?: centre lines (the selection, if any, picks which), "style"?: "residential" (default)|"villa"|"boulevard"|"pedestrian"|"highway"|"concrete"|"gravel"|"laterite" (each what follows starts from), "width"?: metres kerb to kerb (2 to 60), "lanes"?: 1 to 6, "surface"?: "asphalt"|"concrete"|"paver"|"gravel"|"laterite", "sidewalk"?: "both"|"left"|"right"|"none", "sidewalkWidth"?: metres (0.5 to 10), "median"?: "none"|"double"|"green", "medianWidth"?: metres (0.5 to 20), "kerb"?: bool, "markings"?: bool, "crossings"?: bool (zebra crossings and stop lines where streets meet), "corner"?: metres (0 to 20: the corners' radius), "trees"?: metres between trees (0: none), "lamps"?: metres between lamps (0: none), "trees3d"?: bool (standing trees, for a tilted map; default false: seen from above), "name"?: the new layers' first word (the layer's name)} → the layers made, in a group: road, kerb, sidewalk, median, markings, trees, lamps, and "junctions", "roadArea" (m²). Traffic keeps right. Again, it replaces them"#),
    ]
}

/// A road's make, in metres.
#[derive(Clone, Debug)]
struct Road {
    surface: &'static str,
    lanes: usize,
    width: f64,
    walks: [f64; 2],
    kerb: bool,
    median: Median,
    median_width: f64,
    markings: bool,
    crossings: bool,
    trees: f64,
    /// The drawn style's whole width, points.
    size: f64,
}

fn road(style: &str) -> Option<Road> {
    let plain = Road {
        surface: "asphalt",
        lanes: 2,
        width: 7.0,
        walks: [2.0, 2.0],
        kerb: true,
        median: Median::None,
        median_width: 2.5,
        markings: true,
        crossings: true,
        trees: 9.0,
        size: 22.0,
    };
    Some(match style {
        "residential" => plain,
        "villa" => Road { width: 6.0, walks: [3.0, 3.0], trees: 7.0, size: 24.0, ..plain },
        "boulevard" => {
            Road { lanes: 4, width: 17.0, walks: [3.0, 3.0], median: Median::Green, median_width: 3.0, trees: 9.0, size: 40.0, ..plain }
        }
        "pedestrian" => Road {
            surface: "paver",
            lanes: 1,
            width: 7.0,
            walks: [0.0, 0.0],
            markings: false,
            crossings: false,
            trees: 8.0,
            size: 18.0,
            ..plain
        },
        "highway" => Road {
            lanes: 6,
            width: 25.0,
            walks: [0.0, 0.0],
            median: Median::Green,
            median_width: 2.5,
            crossings: false,
            trees: 0.0,
            size: 40.0,
            ..plain
        },
        "concrete" => Road {
            surface: "concrete",
            lanes: 1,
            width: 5.0,
            walks: [0.0, 0.0],
            kerb: false,
            markings: false,
            crossings: false,
            trees: 0.0,
            size: 11.0,
            ..plain
        },
        "gravel" => Road {
            surface: "gravel",
            lanes: 1,
            width: 5.0,
            walks: [0.0, 0.0],
            kerb: false,
            markings: false,
            crossings: false,
            trees: 0.0,
            size: 11.0,
            ..plain
        },
        "laterite" => Road {
            surface: "laterite",
            lanes: 1,
            width: 5.0,
            walks: [0.0, 0.0],
            kerb: false,
            markings: false,
            crossings: false,
            trees: 0.0,
            size: 11.0,
            ..plain
        },
        _ => return None,
    })
}

/// Whether `style` is a road whose make can be changed (its lanes, sidewalks…).
pub fn is_road(style: &str) -> bool {
    road(style).is_some()
}

/// A road style's usual make, as the parameters that would ask for it.
pub fn usual(style: &str) -> Option<Value> {
    let r = road(style)?;
    Some(json!({
        "surface": r.surface,
        "lanes": r.lanes,
        "width": r.width,
        "sidewalk": match r.walks { [0.0, 0.0] => "none", [0.0, _] => "right", [_, 0.0] => "left", _ => "both" },
        "sidewalkWidth": if r.walks[1] > 0.0 { r.walks[1] } else { 2.0 },
        "median": match r.median { Median::None => "none", Median::Double => "double", Median::Green => "green" },
        "markings": r.markings,
        "crossings": r.crossings,
        "trees": r.trees,
        "size": r.size,
    }))
}

/// `r` with what `p` asks for changed.
fn made(mut r: Road, p: &Value) -> Result<Road, String> {
    if let Some(v) = ps(p, "surface") {
        r.surface = SURFACES
            .iter()
            .find(|x| x.0.eq_ignore_ascii_case(v))
            .ok_or_else(|| format!("unknown surface '{v}' (asphalt, concrete, paver, gravel, laterite)"))?
            .0;
    }
    if let Some(v) = super::uint(p, "lanes") {
        let was = r.lanes;
        r.lanes = usize::try_from(v).ok().filter(|v| (1..=6).contains(v)).ok_or("lanes is 1 to 6")?;
        // As many lanes as wide as they were, unless the width is given too.
        if was != r.lanes {
            r.width = (r.width - if r.median == Median::Green { r.median_width } else { 0.0 }) / was.max(1) as f64 * r.lanes as f64
                + if r.median == Median::Green { r.median_width } else { 0.0 };
        }
    }
    let walk = f(p, "sidewalkWidth");
    if walk.is_some_and(|w| !(0.5..=10.0).contains(&w)) {
        return Err("sidewalkWidth is 0.5 to 10 metres".into());
    }
    let wide = walk.unwrap_or(r.walks[0].max(r.walks[1]).max(2.0));
    match ps(p, "sidewalk") {
        None => {
            if let Some(w) = walk {
                r.walks = r.walks.map(|x| if x > 0.0 { w } else { 0.0 });
            }
        }
        Some("both") => r.walks = [wide, wide],
        Some("left") => r.walks = [wide, 0.0],
        Some("right") => r.walks = [0.0, wide],
        Some("none") => r.walks = [0.0, 0.0],
        Some(o) => return Err(format!("unknown sidewalk '{o}' (both, left, right, none)")),
    }
    if let Some(v) = f(p, "medianWidth") {
        if !(0.5..=20.0).contains(&v) {
            return Err("medianWidth is 0.5 to 20 metres".into());
        }
        r.median_width = v;
    }
    if let Some(v) = ps(p, "median") {
        let was = r.median;
        r.median = match v {
            "none" => Median::None,
            "double" => Median::Double,
            "green" => Median::Green,
            o => return Err(format!("unknown median '{o}' (none, double, green)")),
        };
        // The road is wider by its planted strip.
        match (was, r.median) {
            (Median::Green, Median::None | Median::Double) => r.width -= r.median_width,
            (Median::None | Median::Double, Median::Green) => r.width += r.median_width,
            _ => {}
        }
    }
    if let Some(v) = f(p, "width") {
        if !(2.0..=60.0).contains(&v) {
            return Err("width is 2 to 60 metres".into());
        }
        r.width = v;
    }
    if r.median == Median::Green && r.median_width > r.width - 2.0 {
        return Err("the median leaves no road: make the street wider or the median narrower".into());
    }
    r.kerb = b(p, "kerb").unwrap_or(r.kerb);
    r.markings = b(p, "markings").unwrap_or(r.markings);
    Ok(r)
}

/// Road, joint and mark colours of a surface.
fn paving(surface: &str) -> (&'static str, &'static str) {
    match surface {
        "concrete" => ("#C4C1B8", "#A29F96"),
        "paver" => ("#BDB4A4", "#94897A"),
        "gravel" => ("#A79F92", "#7E776B"),
        "laterite" => ("#BC6A3C", "#97502B"),
        _ => ("#4C5056", "#5B6067"),
    }
}

/// A stack of strokes given in metres, scaled to points.
struct Stack {
    k: f64,
    of: Vec<Value>,
}

impl Stack {
    fn new(size: f64, metres: f64) -> Stack {
        Stack { k: size / metres, of: Vec::new() }
    }
    fn pt(&self, metres: f64) -> f64 {
        (metres * self.k * 100.0).round() / 100.0
    }
    /// A band `width` across, `off` right of the middle; levels go down together where lines meet.
    fn band(&mut self, level: u8, color: &str, width: f64, off: f64) {
        self.of.push(
            json!({"level": level, "color": color, "width": self.pt(width), "offset": self.pt(off), "cap": "round", "join": "round"}),
        );
    }
    fn line(&mut self, level: u8, color: &str, width: f64, off: f64) {
        self.of.push(json!({"level": level, "color": color, "width": self.pt(width).max(0.35), "offset": self.pt(off), "cap": "flat", "join": "round"}));
    }
    fn dash(&mut self, level: u8, color: &str, width: f64, off: f64, dash: [f64; 2]) {
        let dash = dash.map(|d| self.pt(d).max(0.5));
        self.of.push(json!({"level": level, "color": color, "width": self.pt(width).max(0.4), "offset": self.pt(off), "cap": "flat", "join": "round", "dash": dash}));
    }
    /// Marks across the line, `long` long, every `every`.
    fn ties(&mut self, level: u8, color: &str, width: f64, off: f64, (long, every): (f64, f64)) {
        let marks = json!({"mark": "hash", "size": self.pt(long), "interval": self.pt(every).max(1.2)});
        self.of.push(json!({"level": level, "color": color, "width": self.pt(width).max(0.25), "offset": self.pt(off), "markers": marks}));
    }
    fn dots(&mut self, level: u8, color: &str, off: f64, (size, every, from): (f64, f64, f64)) {
        let marks =
            json!({"mark": "circle", "size": self.pt(size).max(0.4), "interval": self.pt(every).max(1.2), "offsetAlong": self.pt(from)});
        self.of.push(json!({"level": level, "color": color, "width": 0, "offset": self.pt(off), "markers": marks}));
    }
    /// Pictures beside the line.
    fn put(&mut self, level: u8, svg: &str, off: f64, (size, every, from): (f64, f64, f64), turned: bool) {
        let marks = json!({"mark": "image", "image": b64(svg), "size": self.pt(size), "interval": self.pt(every).max(2.0), "offsetAlong": self.pt(from), "rotate": turned});
        self.of.push(json!({"level": level, "width": 0, "offset": self.pt(off), "markers": marks}));
    }
}

fn road_strokes(r: &Road, size: f64) -> Vec<Value> {
    let kerb = if r.kerb { 0.35 } else { 0.0 };
    let trees = r.trees > 0.0;
    let [left, right] = r.walks;
    let whole = r.width + 2.0 * kerb + left + right;
    let mut s = Stack::new(size, whole.max(1.0));
    let (base, joint) = paving(r.surface);
    let half = r.width / 2.0;
    if left + right > 0.0 {
        s.band(1, "#CFCAC0", whole, (right - left) / 2.0);
        if !trees {
            s.ties(1, "#B3ADA1", 0.12, (right - left) / 2.0, (whole, 1.6));
        }
    } else if !r.kerb {
        // A soft edge of grass or dust beside a road without a kerb.
        s.band(0, if r.surface == "laterite" { "#D9A27C90" } else { "#8FA06A80" }, r.width * 1.3, 0.0);
    }
    if r.kerb {
        s.band(2, "#ECEAE4", r.width + 2.0 * kerb, 0.0);
    }
    s.band(3, base, r.width, 0.0);
    match r.surface {
        "concrete" => {
            s.ties(4, joint, 0.1, 0.0, (r.width, 4.5));
            if r.lanes > 1 {
                s.line(4, joint, 0.1, 0.0);
            }
        }
        "paver" => {
            s.ties(4, joint, 0.09, 0.0, (r.width, 0.9));
            s.dash(4, joint, 0.09, r.width / 6.0, [0.9, 0.9]);
            // (A layer keeps 16 strokes: paint leaves room for less grain.)
            if !r.markings {
                s.dash(4, joint, 0.09, -r.width / 6.0, [0.9, 0.9]);
            }
        }
        "gravel" | "laterite" => {
            s.dots(4, joint, half * 0.62, (0.42, 1.3, 0.0));
            s.dots(4, if r.surface == "gravel" { "#CDC6BA" } else { "#D68A5C" }, half * -0.15, (0.5, 1.7, 0.6));
            if !r.markings {
                s.dots(4, joint, half * -0.7, (0.36, 1.1, 0.4));
            }
        }
        _ => {}
    }
    if r.markings {
        let paint = if matches!(r.surface, "concrete") { "#FFFFFF" } else { "#F4F4F0" };
        for side in [-1.0, 1.0] {
            s.line(5, paint, 0.16, side * (half - 0.35));
        }
        let p = StreetParams { width: r.width, lanes: r.lanes, median: r.median, median_width: r.median_width, ..StreetParams::default() };
        for d in streets::lane_lines(&p) {
            s.dash(5, paint, 0.18, d, [3.0, 4.0]);
        }
        match r.median {
            Median::None if r.lanes.is_multiple_of(2) => s.dash(5, paint, 0.18, 0.0, [3.0, 4.0]),
            Median::Double => {
                for side in [-1.0, 1.0] {
                    s.line(5, "#F2B632", 0.17, side * 0.22);
                }
            }
            _ => {}
        }
    }
    if r.median == Median::Green {
        s.band(6, "#ECEAE4", r.median_width, 0.0);
        s.band(6, "#6FA04E", (r.median_width - 0.7).max(0.4), 0.0);
        s.put(7, &shrub("#3F7D3A"), 0.0, ((r.median_width - 0.4).max(0.8), 3.0, 1.0), false);
    }
    if trees {
        let at = |walk: f64| half + kerb + if walk > 0.0 { walk * 0.6 } else { 1.0 };
        let crown = (3.4_f64).min(r.trees * 0.55);
        s.put(8, &tree("#4C8B43"), at(right), (crown, r.trees, r.trees * 0.3), false);
        s.put(8, &tree("#437E3C"), -at(left), (crown, r.trees, r.trees * 0.62), false);
    }
    s.of
}

/// The strokes of a line's style at `size` points across (its usual size without).
fn line_strokes(style: &str, p: &Value) -> Result<Vec<Value>, String> {
    let given = size_of(p, 2.0, 90.0)?;
    if let Some(r) = road(style) {
        let mut r = made(r, p)?;
        match b(p, "trees") {
            Some(false) => r.trees = 0.0,
            Some(true) if r.trees <= 0.0 => r.trees = 9.0,
            _ => {}
        }
        return Ok(road_strokes(&r, given.unwrap_or(r.size)));
    }
    let new = |usual: f64, metres: f64| Stack::new(given.unwrap_or(usual), metres);
    let s = match style {
        "track" => {
            let mut s = new(9.0, 4.4);
            s.band(0, "#8FA96A", 4.4, 0.0);
            s.band(3, "#C9A877", 3.2, 0.0);
            s.line(4, "#8DA862", 0.9, 0.0);
            for side in [-1.0, 1.0] {
                s.line(4, "#A98756", 0.5, side * 0.95);
            }
            s
        }
        "cycle" => {
            let mut s = new(8.0, 3.4);
            s.band(2, "#ECEAE4", 3.4, 0.0);
            s.band(3, "#B5493B", 3.0, 0.0);
            s.dash(5, "#FFFFFF", 0.16, 0.0, [1.5, 1.5]);
            s
        }
        "footpath" => {
            let mut s = new(5.0, 2.0);
            s.band(1, "#E9DFC9", 2.0, 0.0);
            s.of.push(json!({"level": 4, "width": 0, "color": "#A9987A", "markers": {"mark": "circle", "size": s.pt(1.1), "interval": s.pt(1.7)}}));
            s
        }
        "railway" => {
            let mut s = new(13.0, 4.4);
            s.band(0, "#8D857A", 4.4, 0.0);
            s.dots(1, "#A9A196", 1.75, (0.4, 0.9, 0.0));
            s.dots(1, "#6F685F", -1.75, (0.4, 0.8, 0.3));
            s.ties(2, "#5B4636", 0.34, 0.0, (2.9, 0.95));
            for side in [-1.0, 1.0] {
                s.line(3, "#3A3D42", 0.3, side * 0.82);
                s.line(4, "#C9CED4", 0.1, side * 0.82);
            }
            s
        }
        "runway" => {
            let mut s = new(26.0, 50.0);
            s.band(0, "#8DA36B", 50.0, 0.0);
            s.line(2, "#8B8D90", 46.0, 0.0);
            s.line(3, "#3F4348", 38.0, 0.0);
            for side in [-1.0, 1.0] {
                s.line(5, "#F4F4F0", 0.9, side * 17.0);
            }
            s.dash(5, "#F4F4F0", 1.5, 0.0, [30.0, 20.0]);
            s
        }
        "river" => {
            let mut s = new(16.0, 16.0);
            s.band(0, "#D8C89A", 16.0, 0.0);
            s.band(1, "#9CD0DC", 14.0, 0.0);
            s.band(2, "#66B2CF", 11.0, 0.0);
            s.band(3, "#3F93BE", 7.4, 0.0);
            s.band(4, "#2D7CAB", 3.8, 0.0);
            for (off, dash) in [(2.6, [5.0, 14.0]), (-3.2, [4.0, 17.0]), (0.3, [6.0, 22.0])] {
                s.dash(5, "#FFFFFF80", 0.45, off, dash);
            }
            s
        }
        "canal" => {
            let mut s = new(12.0, 9.0);
            s.band(0, "#8FAF6A", 9.0, 0.0);
            s.band(1, "#CFCBC1", 7.2, 0.0);
            s.ties(1, "#A9A498", 0.12, 0.0, (7.2, 3.0));
            s.band(2, "#3C7F93", 5.4, 0.0);
            s.band(3, "#4E9DB0", 4.2, 0.0);
            s.dash(4, "#FFFFFF80", 0.22, 0.8, [3.0, 7.0]);
            s.dash(4, "#FFFFFF60", 0.22, -0.9, [2.0, 8.0]);
            s
        }
        "dike" => {
            let mut s = new(16.0, 14.0);
            s.band(0, "#7C9C55", 14.0, 0.0);
            s.ties(1, "#5C7A3E", 0.35, 4.9, (3.6, 1.5));
            s.ties(1, "#93B36B", 0.35, -4.9, (3.6, 1.5));
            s.band(2, "#D9A27C", 5.4, 0.0);
            s.band(3, "#BC6A3C", 4.4, 0.0);
            s.line(4, "#A2582F", 0.5, 1.0);
            s.line(4, "#A2582F", 0.5, -1.0);
            s
        }
        "hedge" => {
            let mut s = new(9.0, 2.4);
            s.band(0, "#2A4A2430", 2.4, 0.25);
            s.band(1, "#3F7336", 1.5, 0.0);
            s.put(2, &shrub("#4F8F45"), 0.0, (1.9, 1.25, 0.0), false);
            s
        }
        "wall" => {
            let mut s = new(5.0, 1.2);
            s.line(0, "#00000038", 1.0, 0.35);
            s.line(1, "#8E3F2C", 0.8, 0.0);
            s.ties(2, "#E3CDBB", 0.06, 0.2, (0.4, 0.8));
            s.ties(2, "#C9A48E", 0.06, -0.2, (0.4, 0.62));
            s.line(2, "#D9BBA8", 0.06, 0.0);
            s
        }
        "fence" => {
            let mut s = new(5.0, 1.0);
            s.line(0, "#00000030", 0.3, 0.3);
            s.line(1, "#A67C52", 0.16, 0.12);
            s.line(1, "#8A6440", 0.16, -0.12);
            s.of.push(json!({"level": 2, "color": "#6E4B2D", "width": 0, "markers": {"mark": "square", "size": s.pt(0.62), "interval": s.pt(2.4)}}));
            s
        }
        "pipeline" => {
            let mut s = new(6.0, 1.3);
            s.line(0, "#00000035", 1.0, 0.35);
            s.line(1, "#5E6B75", 1.0, 0.0);
            s.line(2, "#93A2AD", 0.62, -0.08);
            s.line(3, "#DCE5EB", 0.2, -0.2);
            s.ties(4, "#46525B", 0.22, 0.0, (1.3, 5.0));
            s
        }
        o => {
            return Err(format!(
                "unknown style '{o}' for lines ({})",
                LINES.iter().map(|x| x.0).chain(["byClass", "none"]).collect::<Vec<_>>().join(", ")
            ));
        }
    };
    Ok(s.of)
}

fn size_of(p: &Value, lo: f64, hi: f64) -> Result<Option<f64>, String> {
    match p.get("size").filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|v| (lo..=hi).contains(v)).map(Some).ok_or_else(|| format!("size is {lo} to {hi} points here")),
    }
}

fn b64(svg: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(svg)
}

/// `#RRGGBB` lighter (above 1) or darker by `k`.
fn shade(c: &str, k: f64) -> String {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
    let part = |s: u32| {
        let x = f64::from((v >> s) & 0xFF);
        let y = if k > 1.0 { x + (255.0 - x) * (k - 1.0) } else { x * k };
        y.round().clamp(0.0, 255.0) as u32
    };
    format!("#{:02X}{:02X}{:02X}", part(16), part(8), part(0))
}

/// Numbers from 0 to 1, the same every time.
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 8) / f64::from(1u32 << 24)
    }
}

fn svg(side: f64, body: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"128\" height=\"128\" viewBox=\"0 0 {side} {side}\">{body}</svg>")
}

fn dot(out: &mut String, x: f64, y: f64, r: f64, c: &str, o: f64) {
    let _ = write!(out, "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{r:.1}\" fill=\"{c}\" fill-opacity=\"{o:.2}\"/>");
}

/// A round crown seen from above, lit from the top left, with its shadow.
fn tree(c: &str) -> String {
    let mut d = Dice(7);
    let mut s = String::new();
    dot(&mut s, 54.0, 56.0, 40.0, "#1C2A16", 0.28);
    let (dark, light, top) = (shade(c, 0.72), shade(c, 1.22), shade(c, 1.45));
    for i in 0..11 {
        let a = f64::from(i) / 11.0 * std::f64::consts::TAU;
        dot(&mut s, 48.0 + 27.0 * a.cos(), 48.0 + 27.0 * a.sin(), 12.0 + 3.0 * d.roll(), &dark, 1.0);
    }
    dot(&mut s, 48.0, 48.0, 31.0, c, 1.0);
    for _ in 0..26 {
        let (a, r) = (d.roll() * std::f64::consts::TAU, 30.0 * d.roll().sqrt());
        let (x, y) = (48.0 + r * a.cos(), 48.0 + r * a.sin());
        let lit = x + y < 90.0;
        dot(&mut s, x, y, 3.5 + 4.5 * d.roll(), if lit { &light } else { &dark }, 0.55);
    }
    for _ in 0..8 {
        dot(&mut s, 30.0 + 16.0 * d.roll(), 28.0 + 16.0 * d.roll(), 2.0 + 2.5 * d.roll(), &top, 0.7);
    }
    svg(100.0, &s)
}

fn shrub(c: &str) -> String {
    let mut s = String::new();
    dot(&mut s, 55.0, 57.0, 36.0, "#1C2A16", 0.25);
    let (dark, light) = (shade(c, 0.75), shade(c, 1.3));
    for i in 0..7 {
        let a = f64::from(i) / 7.0 * std::f64::consts::TAU;
        dot(&mut s, 49.0 + 21.0 * a.cos(), 49.0 + 21.0 * a.sin(), 15.0, if i % 2 == 0 { c } else { &dark }, 1.0);
    }
    dot(&mut s, 49.0, 49.0, 21.0, c, 1.0);
    dot(&mut s, 41.0, 40.0, 10.0, &light, 0.7);
    dot(&mut s, 56.0, 50.0, 6.0, &light, 0.45);
    svg(100.0, &s)
}

/// A palm from above: fronds round its heart.
fn palm() -> String {
    let mut s =
        String::from("<g transform=\"translate(5 6)\" fill=\"#1C2A16\" fill-opacity=\"0.25\"><circle cx=\"50\" cy=\"50\" r=\"30\"/></g>");
    for i in 0..11 {
        let turn = f64::from(i) * 360.0 / 11.0;
        let c = ["#3E7F3B", "#57994C", "#2F6B32"][i as usize % 3];
        let _ = write!(
            s,
            "<g transform=\"rotate({turn:.0} 50 50)\"><path d=\"M50 50C58 42 62 22 53 5C44 20 43 40 50 50Z\" fill=\"{c}\"/><path d=\"M50 50C53 36 54 22 53 8\" stroke=\"#A9C77F\" stroke-width=\"1.4\" fill=\"none\"/></g>"
        );
    }
    dot(&mut s, 50.0, 50.0, 5.5, "#8A6B3A", 1.0);
    svg(100.0, &s)
}

fn car() -> String {
    svg(
        100.0,
        "<rect x=\"33\" y=\"10\" width=\"40\" height=\"86\" rx=\"13\" fill=\"#000\" fill-opacity=\"0.28\"/><rect x=\"29\" y=\"6\" width=\"40\" height=\"86\" rx=\"13\" fill=\"#C8372D\"/><path d=\"M34 32Q49 23 64 32L61 43H37Z\" fill=\"#20303C\"/><path d=\"M36 72H62L64 81Q49 86 34 81Z\" fill=\"#20303C\"/><rect x=\"36\" y=\"44\" width=\"26\" height=\"27\" rx=\"4\" fill=\"#D9534A\"/><rect x=\"32\" y=\"8\" width=\"9\" height=\"5\" rx=\"2\" fill=\"#FFF3C4\"/><rect x=\"57\" y=\"8\" width=\"9\" height=\"5\" rx=\"2\" fill=\"#FFF3C4\"/>",
    )
}

fn boat() -> String {
    svg(
        100.0,
        "<path d=\"M54 6C76 30 76 72 64 96H44C32 72 32 30 54 6Z\" fill=\"#0B2B3A\" fill-opacity=\"0.28\"/><path d=\"M50 3C70 28 70 70 60 93H40C30 70 30 28 50 3Z\" fill=\"#8A5A33\"/><path d=\"M50 14C63 34 63 66 56 86H44C37 66 37 34 50 14Z\" fill=\"#D9B27C\"/><path d=\"M39 40H61V48H39ZM40 66H60V73H40Z\" fill=\"#8A5A33\"/>",
    )
}

fn lamp() -> String {
    svg(
        100.0,
        "<circle cx=\"50\" cy=\"50\" r=\"46\" fill=\"#FFE08A\" fill-opacity=\"0.22\"/><circle cx=\"50\" cy=\"50\" r=\"30\" fill=\"#FFE9A8\" fill-opacity=\"0.4\"/><circle cx=\"50\" cy=\"50\" r=\"15\" fill=\"#39424A\"/><circle cx=\"50\" cy=\"50\" r=\"9\" fill=\"#FFF6D8\"/>",
    )
}

/// A square of ground that repeats without a seam: `n` specks of `tones`, those over an edge drawn on
/// the other side too.
fn specks(side: f64, base: &str, n: usize, (small, large): (f64, f64), tones: &[&str], seed: u32) -> String {
    let mut d = Dice(seed);
    let mut s = format!("<rect x=\"-1\" y=\"-1\" width=\"{0}\" height=\"{0}\" fill=\"{base}\"/>", side + 2.0);
    for i in 0..n {
        let (x, y, r) = (side * d.roll(), side * d.roll(), small + (large - small) * d.roll());
        let c = tones[i % tones.len()];
        for dx in [-side, 0.0, side] {
            for dy in [-side, 0.0, side] {
                if (x + dx + r > 0.0 && x + dx - r < side) && (y + dy + r > 0.0 && y + dy - r < side) {
                    dot(&mut s, x + dx, y + dy, r, c, 0.75);
                }
            }
        }
    }
    s
}

/// A surface's tile.
fn ground(surface: &str) -> String {
    let side = 96.0;
    match surface {
        "concrete" => {
            let mut s = specks(side, "#C6C3BB", 46, (0.5, 1.5), &["#B4B1A8", "#D3D0C9", "#BBB8AF"], 11);
            s.push_str("<path d=\"M0 0H96M0 0V96\" stroke=\"#A29F96\" stroke-width=\"2.4\"/>");
            svg(side, &s)
        }
        "paver" => {
            let mut s = String::from("<rect x=\"-1\" y=\"-1\" width=\"98\" height=\"98\" fill=\"#8F8577\"/>");
            let tones = ["#C2B8A7", "#B5AA98", "#CBC2B3", "#BDB1A0", "#AFA492"];
            for row in 0..4i32 {
                for col in -1..3i32 {
                    let (x, y) = (f64::from(col) * 48.0 + if row % 2 == 1 { 24.0 } else { 0.0 }, f64::from(row) * 24.0);
                    // The brick over the right edge is the one over the left.
                    let c = tones[(row * 2 + col.rem_euclid(2) * 3) as usize % 5];
                    let _ = write!(
                        s,
                        "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"45.6\" height=\"21.6\" rx=\"1.6\" fill=\"{c}\"/>",
                        x + 1.2,
                        y + 1.2
                    );
                }
            }
            svg(side, &s)
        }
        "gravel" => {
            svg(side, &specks(side, "#8D8578", 150, (2.6, 6.2), &["#A9A093", "#C4BCAF", "#978E80", "#B7AD9D", "#7B7366", "#D2CBBF"], 5))
        }
        "laterite" => svg(side, &specks(side, "#BC6A3C", 90, (0.8, 3.4), &["#A85B31", "#CB7B4C", "#B26238", "#D68E62"], 9)),
        _ => svg(side, &specks(side, "#4C5056", 130, (0.5, 1.3), &["#5E636A", "#3F4348", "#6B7077", "#454A4F"], 3)),
    }
}

/// `svg` laid edge to edge, `size` points across.
fn tiled(svg: &str, size: f64) -> Value {
    json!({"pattern": "dots", "marker": "image", "image": b64(svg), "size": size, "spacing": size})
}

/// `svg` strewn on a grid, every other row shifted.
fn strewn(svg: &str, size: f64, spacing: f64, offset: [f64; 2]) -> Value {
    json!({"pattern": "dots", "marker": "image", "image": b64(svg), "size": size, "spacing": [spacing, spacing * 0.86], "displacement": [spacing / 2.0, 0], "offset": offset})
}

/// The fills of an area's style, and its outline's colour and width.
fn area_fills(style: &str, p: &Value) -> Result<(Vec<Value>, &'static str, f64), String> {
    let given = size_of(p, 6.0, 120.0)?;
    let z = |usual: f64| given.unwrap_or(usual);
    let solid = |c: &str| json!({"color": c});
    let edge = |c: &str, fade: f64| json!({"color": c, "fade": fade});
    let tiling =
        |c: &str, t: &str, size: f64, width: f64| json!({"pattern": "tiling", "tiling": t, "color": c, "size": size, "width": width});
    let hatch = |c: &str, angle: f64, spacing: f64, width: f64| json!({"pattern": "hatch", "color": c, "angle": angle, "spacing": spacing, "width": width});
    Ok(match style {
        "rice" => {
            let k = z(24.0);
            let mut s = String::from("<rect x=\"-1\" y=\"-1\" width=\"98\" height=\"98\" fill=\"#8DB84E\"/>");
            for row in 0..4i32 {
                for col in 0..4 {
                    let (x, y) = (12.0 + 24.0 * f64::from(col), 15.0 + 24.0 * f64::from(row));
                    let _ = write!(
                        s,
                        "<path d=\"M{0} {1}q-6 -5 -7 -11M{0} {1}q0 -7 1 -13M{0} {1}q5 -5 8 -9\" stroke=\"{2}\" stroke-width=\"2.6\" fill=\"none\" stroke-linecap=\"round\"/>",
                        x,
                        y,
                        if (row + col) % 2 == 0 { "#5E8F2C" } else { "#76A53C" }
                    );
                }
            }
            (vec![tiled(&svg(96.0, &s), k), edge("#5C7A2CB0", k * 0.25)], "#7A6A3A", 1.2)
        }
        "flooded" => {
            let k = z(26.0);
            let mut s = String::new();
            for row in 0..3 {
                for col in 0..3 {
                    let (x, y) = (16.0 + 32.0 * f64::from(col), 20.0 + 32.0 * f64::from(row));
                    let _ = write!(
                        s,
                        "<path d=\"M{0} {1}q-4 -4 -5 -9M{0} {1}q0 -6 1 -11M{0} {1}q4 -4 6 -8\" stroke=\"#6FA23E\" stroke-width=\"2.4\" fill=\"none\" stroke-linecap=\"round\"/>",
                        x, y
                    );
                }
            }
            (
                vec![solid("#8FBDBF"), tiling("#FFFFFF55", "water", k * 1.6, 1.0), tiled(&svg(96.0, &s), k), edge("#7B8F55C0", k * 0.22)],
                "#7A6A3A",
                1.4,
            )
        }
        "dryField" => {
            let k = z(8.0);
            (
                vec![solid("#D8BE86"), hatch("#BF9F63", 20.0, k, k * 0.3), hatch("#E9D6A8", 20.0, k, k * 0.14), edge("#A68550A0", k * 0.8)],
                "#8F7340",
                1.0,
            )
        }
        "vegetables" => {
            let k = z(12.0);
            let mut s = String::new();
            dot(&mut s, 50.0, 54.0, 34.0, "#3A2A18", 0.3);
            for i in 0..6 {
                let a = f64::from(i) / 6.0 * std::f64::consts::TAU;
                dot(&mut s, 50.0 + 18.0 * a.cos(), 50.0 + 18.0 * a.sin(), 16.0, if i % 2 == 0 { "#5FA03C" } else { "#7FBF52" }, 1.0);
            }
            dot(&mut s, 50.0, 50.0, 13.0, "#A6D77B", 1.0);
            let rows =
                json!({"pattern": "dots", "marker": "image", "image": b64(&svg(100.0, &s)), "size": k * 0.72, "spacing": [k * 0.72, k]});
            (vec![solid("#8B6240"), hatch("#6F4B2E", 0.0, k, k * 0.26), rows], "#5C3F26", 1.0)
        }
        "orchard" => {
            let k = z(20.0);
            let rows = json!({"pattern": "dots", "marker": "image", "image": b64(&tree("#4F9145")), "size": k * 0.86, "spacing": [k, k]});
            (vec![solid("#A9C77B"), tiling("#8DB160", "grass", k * 0.9, 0.7), rows], "#5F7F3C", 1.0)
        }
        "palms" => {
            let k = z(26.0);
            (vec![solid("#9DBF6E"), tiling("#83A857", "grass", k * 0.8, 0.7), strewn(&palm(), k, k * 1.05, [0.0, 0.0])], "#4F7134", 1.0)
        }
        "forest" => {
            let k = z(17.0);
            (
                vec![
                    solid("#2F5A2C"),
                    strewn(&tree("#3B7036"), k * 1.15, k, [0.0, 0.0]),
                    strewn(&tree("#4B8742"), k * 0.95, k * 1.37, [k * 0.4, k * 0.3]),
                    strewn(&tree("#5E9A4C"), k * 0.7, k * 1.91, [k * 0.9, k * 0.7]),
                ],
                "#24461F",
                1.0,
            )
        }
        "lawn" => {
            let k = z(16.0);
            (vec![solid("#8CC063"), hatch("#7FB457", 45.0, k * 1.5, k * 0.75), tiling("#6EA449", "grass", k, 0.7)], "#5D8F3B", 0.8)
        }
        "lake" => {
            let k = z(28.0);
            (
                vec![
                    json!({"pattern": "shapeburst", "color": "#A5DBE2", "color2": "#2A79AD", "stops": [[0.12, "#7CC4D8"], [0.45, "#4597C2"]]}),
                    tiling("#FFFFFF4D", "water", k, 1.0),
                    edge("#FFFFFF90", 1.6),
                ],
                "#C9B98C",
                1.8,
            )
        }
        "lotus" => {
            let k = z(24.0);
            let mut s = String::new();
            for (x, y, r, c) in [(30.0, 32.0, 21.0, "#5F9F52"), (70.0, 58.0, 24.0, "#4C8C47"), (28.0, 78.0, 15.0, "#76B263")] {
                dot(&mut s, x + 2.0, y + 3.0, r, "#123A3F", 0.3);
                dot(&mut s, x, y, r, c, 1.0);
                let _ = write!(
                    s,
                    "<path d=\"M{x} {y}L{:.1} {:.1}L{:.1} {:.1}Z\" fill=\"#4E8FA0\"/>",
                    x + r * 1.02,
                    y - r * 0.22,
                    x + r * 1.02,
                    y + r * 0.22
                );
            }
            for i in 0..8 {
                let _ = write!(
                    s,
                    "<ellipse cx=\"58\" cy=\"18\" rx=\"4\" ry=\"9.5\" fill=\"{}\" transform=\"rotate({} 58 26)\"/>",
                    if i % 2 == 0 { "#F2A6C4" } else { "#E57FA8" },
                    i * 45
                );
            }
            dot(&mut s, 58.0, 26.0, 4.0, "#F6D15A", 1.0);
            (
                vec![solid("#4E8FA0"), tiling("#FFFFFF38", "water", k * 1.5, 1.0), strewn(&svg(100.0, &s), k, k * 1.25, [0.0, 0.0])],
                "#5F7F3C",
                1.4,
            )
        }
        "sand" => (
            vec![
                tiled(&svg(96.0, &specks(96.0, "#EBD8A6", 110, (0.6, 1.9), &["#D9C188", "#F6E8C2", "#CFB478"], 21)), z(30.0)),
                edge("#CDB277A0", 6.0),
            ],
            "#C2A566",
            0.8,
        ),
        "soil" => (vec![tiled(&ground("laterite"), z(30.0)), edge("#8A4A28A0", 5.0)], "#8A4A28", 0.8),
        "asphalt" | "concrete" | "paver" | "gravel" => {
            let usual = match style {
                "paver" => 18.0,
                "gravel" => 22.0,
                _ => 32.0,
            };
            let line = if style == "asphalt" { "#E6E4DE" } else { "#7E786C" };
            (vec![tiled(&ground(style), z(usual)), edge("#00000040", 3.0)], line, 1.2)
        }
        "tileRoof" => {
            let mut s = String::from("<rect x=\"-1\" y=\"-1\" width=\"98\" height=\"98\" fill=\"#8E3B25\"/>");
            for row in 0..5i32 {
                for col in -1..5i32 {
                    let (x, y) = (f64::from(col) * 24.0 + if row % 2 == 1 { 12.0 } else { 0.0 }, f64::from(row) * 24.0 - 24.0);
                    let c = ["#C4593A", "#B64E31", "#CE6A49"][(row % 4 + col.rem_euclid(4)) as usize % 3];
                    let _ = write!(s, "<path d=\"M{:.1} {:.1}h22v14a11 10 0 0 1 -22 0Z\" fill=\"{c}\"/>", x + 1.0, y + 1.0);
                }
            }
            (vec![tiled(&svg(96.0, &s), z(16.0)), edge("#4E1B0DA0", 3.0)], "#6E2A18", 1.2)
        }
        "metalRoof" => {
            let k = z(6.0);
            (
                vec![solid("#8FA5B5"), hatch("#6E8595", 90.0, k, k * 0.34), hatch("#C9D8E2", 90.0, k, k * 0.14), edge("#3E5261A0", 3.0)],
                "#4E6272",
                1.2,
            )
        }
        o => return Err(format!("unknown style '{o}' for polygons ({}, none)", AREAS.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))),
    })
}

/// The road style a class's name tells, in English, OpenStreetMap's words or Khmer.
pub fn road_for(class: &str) -> &'static str {
    let c = class.to_lowercase();
    let says = |w: &[&str]| w.iter().any(|w| c.contains(w));
    if says(&["rail", "tram", "subway", "ដែក"]) {
        "railway"
    } else if says(&["runway", "taxiway", "រត់យន្តហោះ"]) {
        "runway"
    } else if says(&["cycle", "កង់"]) && !says(&["motorcycle"]) {
        "cycle"
    } else if says(&["pedestrian", "ថ្មើរជើង"]) {
        "pedestrian"
    } else if says(&["foot", "path", "steps", "trail", "walk"]) {
        "footpath"
    } else if says(&["motorway", "trunk", "expressway", "highway", "national", "ជាតិ", "ល្បឿនលឿន"]) {
        "highway"
    } else if says(&["primary", "boulevard", "avenue", "arterial", "provincial", "ខេត្ត", "មហាវិថី"]) {
        "boulevard"
    } else if says(&["track", "farm", "field", "cart", "លំ"]) {
        "track"
    } else if says(&["laterite", "rural", "unclassified", "earth", "dirt", "unpaved", "ក្រហម", "ជនបទ"]) {
        "laterite"
    } else if says(&["gravel", "ក្រួស"]) {
        "gravel"
    } else if says(&["service", "concrete", "បេតុង"]) {
        "concrete"
    } else if says(&["living", "villa", "បុរី"]) {
        "villa"
    } else {
        "residential"
    }
}

fn lifelike(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let style = ps(p, "style").ok_or("style is needed: \"residential\", \"river\", \"rice\"… or \"none\"")?.to_string();
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.is_raster() || l.graphics {
        return Err("a lifelike style goes on a layer of points, lines or polygons".into());
    }
    match l.geometry_type() {
        GeometryType::Polyline => {
            if style == "byClass" {
                return by_class(s, id, p);
            }
            let strokes = if style == "none" { Vec::new() } else { line_strokes(&style, p)? };
            if style != "none" && !matches!(s.map().layer(id).map(|l| &l.renderer), Some(rustgis_map::Renderer::Single { .. })) {
                s.run("layer.symbology", &json!({"layer": id, "type": "single"}))?;
            }
            s.run("layer.lineStrokes", &json!({"layer": id, "strokes": strokes}))?;
            s.run("layer.strokeLevels", &json!({"layer": id, "on": style != "none"}))?;
        }
        GeometryType::Polygon => {
            if style == "none" {
                s.run("layer.fillLayers", &json!({"layer": id, "fills": []}))?;
            } else {
                let (fills, color, width) = area_fills(&style, p)?;
                if !matches!(s.map().layer(id).map(|l| &l.renderer), Some(rustgis_map::Renderer::Single { .. })) {
                    s.run("layer.symbology", &json!({"layer": id, "type": "single"}))?;
                }
                let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
                l.no_fill = None;
                l.hidden_fills = None;
                l.renderer.map_symbols(|y| y.fill = y.fill.with_alpha(255));
                s.run("layer.fillLayers", &json!({"layer": id, "fills": fills}))?;
                s.run("layer.outline", &json!({"layer": id, "color": color, "width": width}))?;
            }
        }
        _ => {
            let size = size_of(p, 3.0, 80.0)?;
            let (picture, usual) = match style.as_str() {
                "none" => {
                    s.run("layer.marker", &json!({"layer": id, "shape": "circle", "size": size.unwrap_or(6.0)}))?;
                    return Ok(json!({"layer": id, "style": "none"}));
                }
                "tree" => (tree("#4C8B43"), 20.0),
                "palm" => (palm(), 22.0),
                "shrub" => (shrub("#5B9A4A"), 13.0),
                "car" => (car(), 18.0),
                "boat" => (boat(), 20.0),
                "lamp" => (lamp(), 16.0),
                o => {
                    return Err(format!(
                        "unknown style '{o}' for points ({}, none)",
                        POINTS.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")
                    ));
                }
            };
            s.run("layer.marker", &json!({"layer": id, "image": b64(&picture), "size": size.unwrap_or(usual)}))?;
        }
    }
    Ok(json!({"layer": id, "style": style}))
}

/// Most classes given a road each.
const MOST_CLASSES: usize = 40;

fn by_class(s: &mut Session, id: u32, p: &Value) -> CmdResult {
    let l = s.map().layer(id).ok_or("no such layer")?;
    let fields = &l.dataset.fields;
    let field = match ps(p, "field") {
        Some(n) => fields.iter().find(|x| x.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("no field named '{n}'"))?,
        None => {
            const NAMED: [&str; 10] =
                ["highway", "fclass", "class", "road_class", "roadclass", "road_type", "type", "category", "railway", "ប្រភេទ"];
            let text = |x: &&Field| x.ty == FieldType::Text;
            NAMED
                .iter()
                .find_map(|n| fields.iter().filter(text).find(|x| x.name.eq_ignore_ascii_case(n)))
                .ok_or("give the field that holds each road's class: none is named as one (highway, class, type…)")?
        }
    };
    let name = field.name.clone();
    s.run("layer.symbology", &json!({"layer": id, "type": "unique", "field": name}))?;
    let values: Vec<String> = match s.map().layer(id).map(|l| &l.renderer) {
        Some(rustgis_map::Renderer::Unique { classes, .. }) => classes.iter().map(|c| c.0.clone()).collect(),
        _ => Vec::new(),
    };
    if values.is_empty() || values.len() > MOST_CLASSES {
        return Err(format!("'{name}' has {} values: a road's class is a field of 1 to {MOST_CLASSES}", values.len()));
    }
    // One scale for them all: `size` is a two-lane street's, and the others follow it.
    let k = size_of(p, 2.0, 90.0)?.map_or(1.0, |v| v / 22.0);
    let mut told = serde_json::Map::new();
    for v in &values {
        let style = road_for(v);
        let mut own = p.clone();
        let usual = road(style).map_or(
            match style {
                "railway" => 11.0,
                "runway" => 26.0,
                "footpath" => 5.0,
                _ => 8.0,
            },
            |r| r.size,
        );
        own["size"] = json!((usual * k * 0.8).clamp(2.0, 90.0));
        s.run("layer.lineStrokes", &json!({"layer": id, "value": v, "strokes": line_strokes(style, &own)?}))?;
        told.insert(v.clone(), json!(style));
    }
    s.run("layer.strokeLevels", &json!({"layer": id, "on": true}))?;
    Ok(json!({"layer": id, "style": "byClass", "field": name, "classes": told}))
}

/// The longest streets built at once, metres.
const MOST_METRES: f64 = 60_000.0;
/// The layers a build makes, by their last word, the bottom one first.
const PARTS: [&str; 7] = ["sidewalk", "road", "kerb", "median", "markings", "trees", "lamps"];

fn build(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polyline || l.is_raster() {
        return Err("streets are built along a line layer: draw their centre lines first".into());
    }
    let style = ps(p, "style").unwrap_or("residential");
    let r = made(
        road(style).ok_or_else(|| {
            format!(
                "'{style}' isn't a street that is built (residential, villa, boulevard, pedestrian, highway, concrete, gravel, laterite)"
            )
        })?,
        p,
    )?;
    let (corner, lamps) = (f(p, "corner").unwrap_or(4.0), f(p, "lamps").unwrap_or(0.0));
    let trees = f(p, "trees").unwrap_or(r.trees);
    if !(0.0..=20.0).contains(&corner) || ![trees, lamps].iter().all(|v| *v == 0.0 || (2.0..=200.0).contains(v)) {
        return Err("corner is 0 to 20 metres, trees and lamps 2 to 200 metres apart (0: none)".into());
    }
    let prefix = super::workflows::out_name(p, l.name.clone())?;
    let resolved = l.resolve_rows(&l.dataset, rustgis_map::rows::Policy::SelectionAndQuery, None)?;
    let rows: Vec<usize> = match resolved.rows {
        rustgis_map::rows::Rows::All => (0..l.dataset.features.len()).collect(),
        rustgis_map::rows::Rows::Subset(rows) => rows,
    };
    let system = (l.dataset.coord_crs(), l.dataset.crs);
    let own = rustgis_analysis::works_in(system.0);
    let from = if own { std::borrow::Cow::Borrowed(&l.dataset) } else { l.dataset.in_lonlat_leaving_out()?.0 };
    let mut parts: Vec<Vec<Coord>> = Vec::new();
    for &r in &rows {
        if let Some(Geometry::Line(ls)) = from.features.row(r).and_then(|f| f.geometry()) {
            parts.extend(ls.iter().map(|l| l.iter().copied().filter(|c| c.is_finite()).collect::<Vec<_>>()).filter(|l| l.len() > 1));
        }
    }
    if parts.is_empty() {
        return Err("the layer has no line to build a street along".into());
    }
    let plane = super::siteplan::Plane::around(std::slice::from_ref(&parts), own);
    let lines: Vec<Vec<[f64; 2]>> = parts.iter().map(|l| l.iter().map(|c| plane.to(*c)).collect()).collect();
    let metres: f64 = lines.iter().flat_map(|l| l.windows(2)).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    if metres > MOST_METRES {
        return Err(format!(
            "{:.0} km of streets are more than the {:.0} km built at once: select those to build (a lifelike style draws them all)",
            metres / 1000.0,
            MOST_METRES / 1000.0
        ));
    }
    let made = streets::build(
        &lines,
        &StreetParams {
            width: r.width,
            lanes: r.lanes,
            sidewalks: r.walks,
            kerb: if r.kerb { 0.25 } else { 0.0 },
            median: r.median,
            median_width: r.median_width,
            markings: r.markings,
            crossings: b(p, "crossings").unwrap_or(r.crossings),
            corner,
            trees,
            lamps,
        },
    );
    let area: f64 = made.road.iter().map(|p| super::siteplan::area(std::slice::from_ref(p))).sum();
    let named = |what: &str| format!("{prefix} {what}");
    let polygons = |what: &str, ps: &[rustgis_analysis::siteplan::Poly]| {
        let mut ds = Dataset::new(
            named(what),
            GeometryType::Polygon,
            vec![Field::new("part", FieldType::Text), Field::new("area_m2", FieldType::Double)],
        );
        for q in ps {
            let a = (super::siteplan::area(std::slice::from_ref(q)) * 10.0).round() / 10.0;
            ds.push(Some(Geometry::Polygon(vec![plane.poly(q)])), vec![Attr::Text(what.to_string()), Attr::Float(a)]);
        }
        ds
    };
    let points = |what: &str, at: &[[f64; 2]]| {
        let mut ds = Dataset::new(named(what), GeometryType::Point, vec![Field::new("part", FieldType::Text)]);
        for q in at {
            ds.push(Some(Geometry::Point(plane.back(*q))), vec![Attr::Text(what.to_string())]);
        }
        ds
    };
    // White and yellow paint are two features a colour each: a street has thousands of marks.
    let mut marks = Dataset::new(named("markings"), GeometryType::Polygon, vec![Field::new("paint", FieldType::Text)]);
    for (yellow, paint) in [(false, "white"), (true, "yellow")] {
        let all: Vec<_> = made.marks.iter().filter(|m| m.1 == yellow).map(|m| plane.poly(&m.0)).collect();
        if !all.is_empty() {
            marks.push(Some(Geometry::Polygon(all)), vec![Attr::Text(paint.to_string())]);
        }
    }
    let sets = vec![
        polygons("sidewalk", &made.sidewalk),
        polygons("road", &made.road),
        polygons("kerb", &made.kerb),
        polygons("median", &made.median),
        marks,
        points("trees", &made.trees),
        points("lamps", &made.lamps),
    ];
    // An earlier build gives way to this one.
    let group = named("street");
    for what in PARTS {
        if s.map().layer_by_name(&named(what)).is_some() {
            s.run("layer.remove", &json!({"layer": named(what)}))?;
        }
    }
    if !s.map().groups.iter().any(|g| g.name == group) {
        s.run("group.add", &json!({"name": group}))?;
    }
    let mut layers = Vec::new();
    for mut ds in sets.into_iter().filter(|d| !d.features.is_empty()) {
        if own {
            (ds.held_in, ds.crs) = system;
        } else {
            super::workflows::hold_as(s, &mut ds, system)?;
        }
        let name = ds.name.clone();
        let nid = super::layer::add_dataset(s, ds);
        let l = json!(nid);
        let what = name.strip_prefix(&prefix).map(str::trim).unwrap_or(&name).to_string();
        match what.as_str() {
            "road" => {
                let look = if r.surface == "laterite" { "soil" } else { r.surface };
                s.run("layer.lifelike", &json!({"layer": l, "style": look}))?;
                s.run("layer.outline", &json!({"layer": l, "color": "#00000000", "width": 0}))?;
            }
            "sidewalk" => {
                s.run("layer.lifelike", &json!({"layer": l, "style": "paver", "size": 14}))?;
                s.run("layer.outline", &json!({"layer": l, "color": "#8F8577", "width": 0.4}))?;
            }
            "median" => {
                s.run("layer.lifelike", &json!({"layer": l, "style": "lawn", "size": 10}))?;
                s.run("layer.outline", &json!({"layer": l, "color": "#4F7F35", "width": 0.4}))?;
            }
            "kerb" => {
                s.run("layer.color", &json!({"layer": l, "color": "#ECEAE4FF"}))?;
                s.run("layer.outline", &json!({"layer": l, "color": "#A9A59B", "width": 0.3}))?;
            }
            "markings" => {
                s.run("layer.symbology", &json!({"layer": l, "type": "unique", "field": "paint"}))?;
                for (v, c) in [("white", "#F7F7F3FF"), ("yellow", "#F2B632FF")] {
                    // A paint the streets have none of has no class.
                    let _ =
                        s.run("layer.classStyle", &json!({"layer": l, "value": v, "color": c, "outline": "#00000000", "outlineWidth": 0}));
                }
            }
            "trees" if b(p, "trees3d") != Some(true) => {
                // Seen from above at their real size: the picture keeps to the map's scale.
                const AT: f64 = 1000.0;
                let across = 4.2_f64.min(trees * 0.7).max(2.0);
                s.run("layer.lifelike", &json!({"layer": l, "style": "tree", "size": (across / AT * 72.0 / 0.0254).max(3.0)}))?;
                s.run("layer.referenceScale", &json!({"layer": l, "scale": AT}))?;
            }
            "trees" => {
                s.run("layer.model", &json!({"layer": l, "model": "tree", "height": 6}))?;
            }
            _ => {
                s.run("layer.model", &json!({"layer": l, "model": "streetLight", "height": 7}))?;
            }
        }
        layers.push((nid, name));
    }
    let ids: Vec<u32> = layers.iter().rev().map(|x| x.0).collect();
    s.run("layer.group", &json!({"layer": ids, "group": group}))?;
    s.active_layer = Some(id);
    Ok(json!({
        "layers": layers.into_iter().map(|x| x.1).collect::<Vec<_>>(),
        "group": group,
        "junctions": made.junctions,
        "roadArea": area.round(),
        "trees": made.trees.len(),
        "length": metres.round(),
    }))
}

/// A style's picture, `w` by `h` pixels at `ppp` pixels a point, premultiplied RGBA: a map of a few
/// lines, fields or points drawn in it.
pub fn picture(kind: GeometryType, style: &str, (w, h): (u32, u32), ppp: f64) -> Option<Vec<u8>> {
    let shape = |g: &str, c: &str| format!(r#"{{"type":"Feature","properties":{{}},"geometry":{{"type":"{g}","coordinates":{c}}}}}"#);
    let features = match kind {
        GeometryType::Polyline => shape("LineString", "[[-0.06,-0.022],[-0.022,-0.004],[0.018,-0.006],[0.06,0.016]]"),
        GeometryType::Polygon => shape("Polygon", "[[[-0.043,-0.021],[0.04,-0.0235],[0.0445,0.019],[-0.0385,0.0235],[-0.043,-0.021]]]"),
        _ => [[-0.024, -0.006], [0.0, 0.006], [0.024, -0.004]].map(|c| shape("Point", &format!("[{},{}]", c[0], c[1]))).join(","),
    };
    let mut s = Session::new(crate::Project::default());
    let text = format!(r#"{{"type":"FeatureCollection","features":[{features}]}}"#);
    s.run("layer.addDataText", &json!({"name": "Sample", "fileName": "sample.geojson", "text": text})).ok()?;
    s.run("layer.lifelike", &json!({"layer": "Sample", "style": style})).ok()?;
    let map = s.map_mut();
    map.graticule = false;
    // The sample is 0.1 degree across.
    let res = 11_132.0 / (f64::from(w) / ppp);
    let camera = rustgis_map::Camera { center: Coord::new(0.0, 0.0), res, bearing: 0.0, pitch: 0.0, isometric: false };
    let view = rustgis_render::View { width: f64::from(w) / ppp, height: f64::from(h) / ppp, pixels_per_point: ppp, camera, sky: false };
    let drawn = rustgis_render::render(map, &view)?;
    (drawn.pixmap.width() == w && drawn.pixmap.height() == h).then(|| drawn.pixmap.data().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roads() -> Session {
        let mut s = Session::new(crate::Project::default());
        let line = |c: &str, class: &str| {
            format!(r#"{{"type":"Feature","properties":{{"highway":"{class}"}},"geometry":{{"type":"LineString","coordinates":{c}}}}}"#)
        };
        let text = format!(
            r#"{{"type":"FeatureCollection","features":[{},{},{}]}}"#,
            line("[[104.900,11.560],[104.904,11.560]]", "trunk"),
            line("[[104.902,11.558],[104.902,11.562]]", "residential"),
            line("[[104.9035,11.558],[104.9035,11.560]]", "track")
        );
        s.run("layer.addDataText", &json!({"name": "Roads", "fileName": "r.geojson", "text": text})).unwrap();
        s
    }

    #[test]
    fn every_line_style_fits_the_strokes_a_layer_keeps() {
        let mut s = roads();
        for (id, _) in LINES {
            for size in [json!(null), json!(3), json!(80)] {
                s.run("layer.lifelike", &json!({"layer": "Roads", "style": id, "size": size})).unwrap_or_else(|e| panic!("{id}: {e}"));
                let l = s.map().layer_by_name("Roads").unwrap();
                assert!(l.stroke_levels && l.line_strokes.len() > 1, "{id}");
            }
        }
        // The most a road can have.
        let all = json!({"layer": "Roads", "style": "boulevard", "lanes": 6, "sidewalk": "left", "surface": "paver", "trees": true, "median": "green"});
        s.run("layer.lifelike", &all).unwrap();
        s.run("layer.lifelike", &json!({"layer": "Roads", "style": "none"})).unwrap();
        assert!(s.map().layer_by_name("Roads").unwrap().line_strokes.is_empty());
        assert!(s.run("layer.lifelike", &json!({"layer": "Roads", "style": "rice"})).unwrap_err().contains("for lines"));
        assert!(s.run("layer.lifelike", &json!({"layer": "Roads", "style": "residential", "lanes": 9})).is_err());
    }

    #[test]
    fn each_road_class_has_its_road() {
        let mut s = roads();
        let r = s.run("layer.lifelike", &json!({"layer": "Roads", "style": "byClass"})).unwrap();
        assert_eq!(r["classes"], json!({"trunk": "highway", "residential": "residential", "track": "track"}));
        assert_eq!(
            [road_for("ផ្លូវជាតិ"), road_for("motorcycle"), road_for("cycleway"), road_for("rail")],
            ["highway", "residential", "cycle", "railway"]
        );
    }

    #[test]
    fn areas_and_points_are_drawn_and_plain_again() {
        let mut s = roads();
        let feature = |g: &str| format!(r#"{{"type":"Feature","properties":{{}},"geometry":{g}}}"#);
        for (name, g, styles) in [
            ("Fields", r#"{"type":"Polygon","coordinates":[[[104,11],[105,11],[105,12],[104,11]]]}"#, AREAS.as_slice()),
            ("Trees", r#"{"type":"Point","coordinates":[104,11]}"#, POINTS.as_slice()),
        ] {
            s.run("layer.addDataText", &json!({"name": name, "fileName": "a.geojson", "text": feature(g)})).unwrap();
            for (id, _) in styles {
                s.run("layer.lifelike", &json!({"layer": name, "style": id})).unwrap_or_else(|e| panic!("{id}: {e}"));
            }
            s.run("layer.lifelike", &json!({"layer": name, "style": "none"})).unwrap();
        }
    }

    #[test]
    fn streets_are_built_and_built_again() {
        let mut s = roads();
        let r = s.run("road.build", &json!({"layer": "Roads", "style": "boulevard", "lamps": 20})).unwrap();
        assert_eq!(r["junctions"], 2);
        assert_eq!(r["layers"].as_array().unwrap().len(), 7);
        let n = s.map().layers.len();
        let r = s.run("road.build", &json!({"layer": "Roads", "median": "double", "sidewalk": "right", "trees": 0})).unwrap();
        assert_eq!(r["layers"], json!(["Roads sidewalk", "Roads road", "Roads kerb", "Roads markings"]));
        assert_eq!((s.map().layers.len(), s.map().groups.len()), (n - 3, 1));
        // About 1.1 km of road 7 m wide.
        assert!((6_500.0..9_000.0).contains(&r["roadArea"].as_f64().unwrap()), "{r}");
    }
}
