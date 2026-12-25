//! KHGIS's own map styles, built in: Standard (with Dawn, Day, Dusk and Night light), Standard
//! Satellite (the same lights), Streets, Outdoors, Light, Dark, Satellite, Satellite Streets,
//! Navigation Day, Navigation Night and Imhof Relief. Each is a style document made here, not fetched: one set
//! of layer rules for the OpenMapTiles schema, drawn in each style's palette, from data that needs
//! no key: OpenFreeMap's vector tiles and sprites, the AWS Terrain Tiles (Terrarium elevation, for
//! the hill shading and, traced here, the contour lines: see [`crate::contours`]) and EOX's
//! Sentinel-2 cloudless 2016 imagery (CC BY 4.0).
//!
//! A style is named by an address under [`BASE`] (`https://khgis.invalid/styles/standard?light=dusk&lang=km`):
//! the `.invalid` domain never resolves (RFC 2606), so a reader that doesn't know it fails to fetch
//! it rather than fetching someone else's.

use serde_json::{Value as Json, json};

/// The addresses of the built-in styles start with this.
pub const BASE: &str = "https://khgis.invalid/styles/";

/// The styles: id, name, whether it takes a light preset, what it is for.
pub const STYLES: [(&str, &str, bool, &str); 11] = [
    ("standard", "Standard", true, "Soft, quiet colours with shaded hills and contours; Dawn, Day, Dusk or Night light"),
    ("standard-satellite", "Standard Satellite", true, "Satellite imagery with roads and names, in Dawn, Day, Dusk or Night light"),
    ("streets", "Streets", false, "A colourful general map: roads by class, parks, water and buildings"),
    ("outdoors", "Outdoors", false, "Terrain first: shaded relief, contour lines, woods and paths"),
    ("light", "Light", false, "Light greys that let your data stand out"),
    ("dark", "Dark", false, "Dark greys that let bright data glow"),
    ("satellite", "Satellite", false, "Sentinel-2 cloudless imagery alone"),
    ("satellite-streets", "Satellite Streets", false, "Satellite imagery with roads, borders and names"),
    ("navigation-day", "Navigation Day", false, "Roads first, in clear day colours"),
    ("navigation-night", "Navigation Night", false, "Roads first, dark for night"),
    ("imhof", "Imhof Relief", false, "Painted mountains: warm light, blue-grey shade and mist in the valleys"),
];

/// The styles the menus and galleries offer: Standard, Streets and Imhof Relief. The others still draw a map
/// that names them (a saved project's, a script's), but are not offered.
pub const LISTED: [&str; 3] = ["standard", "streets", "imhof"];

/// The offered styles, as [`STYLES`] gives them.
pub fn listed() -> impl Iterator<Item = (&'static str, &'static str, bool, &'static str)> {
    STYLES.into_iter().filter(|s| LISTED.contains(&s.0))
}

/// The light presets: id and name.
pub const LIGHTS: [(&str, &str); 4] = [("dawn", "Dawn"), ("day", "Day"), ("dusk", "Dusk"), ("night", "Night")];

/// Towns and cities are dots with their names beside them below this zoom.
const DOTS_TO: f64 = 11.0;

/// The languages names can be shown in: id and name.
pub const LANGS: [(&str, &str); 3] = [("en", "English"), ("km", "Khmer"), ("local", "Local")];

const OFM: &str = "https://tiles.openfreemap.org/planet";
const OFM_ATTRIBUTION: &str = "OpenFreeMap © OpenMapTiles Data from OpenStreetMap";
const SPRITE: &str = "https://tiles.openfreemap.org/sprites/ofm_f384/ofm";
const GLYPHS: &str = "https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf";
const TERRARIUM: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";
const TERRAIN_ATTRIBUTION: &str = "Terrain Tiles: Mapzen, AWS Open Data; SRTM, GMTED2010 and 3DEP courtesy of the U.S. Geological Survey";
const IMAGERY: &str = "https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg";
const IMAGERY_ATTRIBUTION: &str =
    "Sentinel-2 cloudless - https://s2maps.eu by EOX IT Services GmbH (Contains modified Copernicus Sentinel data 2016 & 2017)";

/// The address of style `id` in `light` (for one that takes it) with names in `lang`.
pub fn url(id: &str, light: Option<&str>, lang: Option<&str>) -> String {
    let mut q = Vec::new();
    if let Some(l) = light {
        q.push(format!("light={l}"));
    }
    if let Some(l) = lang.filter(|l| *l != "en") {
        q.push(format!("lang={l}"));
    }
    if q.is_empty() { format!("{BASE}{id}") } else { format!("{BASE}{id}?{}", q.join("&")) }
}

/// A built-in style's id, light and language from its address; `None` for any other address.
pub fn parse(url: &str) -> Option<(&'static str, Option<&'static str>, &'static str)> {
    let rest = url.strip_prefix(BASE)?;
    let (id, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (id, _, presets, _) = STYLES.iter().find(|(i, ..)| i.eq_ignore_ascii_case(id))?;
    let mut light = presets.then_some("day");
    let mut lang = "en";
    for part in query.split('&').filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some(("light", v)) if *presets => light = Some(LIGHTS.iter().find(|(l, _)| l.eq_ignore_ascii_case(v))?.0),
            Some(("lang", v)) => lang = LANGS.iter().find(|(l, _)| l.eq_ignore_ascii_case(v))?.0,
            _ => return None,
        }
    }
    Some((id, light, lang))
}

/// The name of the style at `url`, as a basemap's name: "Standard (Dusk)".
pub fn name(url: &str) -> Option<String> {
    let (id, light, _) = parse(url)?;
    let n = STYLES.iter().find(|(i, ..)| *i == id)?.1;
    Some(match light.and_then(|l| LIGHTS.iter().find(|(i, _)| *i == l)) {
        Some((_, l)) => format!("{n} ({l})"),
        None => n.to_string(),
    })
}

/// The attribution a built-in style's map shows.
pub fn attribution(url: &str) -> Option<String> {
    let (id, ..) = parse(url)?;
    let p = palette(id, None);
    let mut parts = Vec::new();
    if p.vector {
        parts.push(OFM_ATTRIBUTION);
    }
    if p.shade.is_some() || p.contour.is_some() {
        parts.push(TERRAIN_ATTRIBUTION);
    }
    if p.imagery.is_some() {
        parts.push(IMAGERY_ATTRIBUTION);
    }
    Some(parts.join("; "))
}

/// A style's look in brief, for a thumbnail: land, water, a main road and text, as RGB.
pub fn swatch(id: &str, light: Option<&str>) -> [[u8; 3]; 4] {
    let p = palette(id, light);
    let rgb = |h: &str| {
        let h = h.trim_start_matches('#');
        let c = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(0);
        [c(0), c(2), c(4)]
    };
    // Imagery in brief: a green-brown land, a deep blue sea.
    let (land, water) = if p.imagery.is_some() { ([0x5E, 0x6B, 0x45], [0x1F, 0x35, 0x4D]) } else { (rgb(p.land), rgb(p.water)) };
    [land, water, rgb(p.motorway), rgb(p.text)]
}

/// The style document at `url`, made here; `None` for an address that isn't a built-in style.
pub fn document(url: &str) -> Option<Json> {
    let (id, light, lang) = parse(url)?;
    let p = palette(id, light);
    Some(build(id, &p, lang))
}

/// A style's colours and what it draws.
#[derive(Clone)]
struct Palette {
    land: &'static str,
    water: &'static str,
    river: &'static str,
    wood: &'static str,
    grass: &'static str,
    farm: Option<&'static str>,
    park: &'static str,
    sand: &'static str,
    wetland: &'static str,
    residential: &'static str,
    building: &'static str,
    building_edge: &'static str,
    motorway: &'static str,
    motorway_case: &'static str,
    trunk: &'static str,
    primary: &'static str,
    secondary: &'static str,
    minor: &'static str,
    case: &'static str,
    path: &'static str,
    rail: &'static str,
    country: &'static str,
    state: &'static str,
    text: &'static str,
    text_minor: &'static str,
    text_water: &'static str,
    halo: &'static str,
    road_text: &'static str,
    /// Hill shading: shadow, highlight, steep slopes' accent, strength (0 to 1).
    shade: Option<(&'static str, &'static str, &'static str, f64)>,
    /// Contour lines: minor line, index line, label; from zoom.
    contour: Option<(&'static str, &'static str, &'static str, f64)>,
    /// Imagery under everything, with a veil over it: colour and opacity (for dusk and night).
    imagery: Option<(&'static str, f64)>,
    /// Whether it draws the vector map at all (Satellite alone doesn't).
    vector: bool,
    /// Whether land, water and the other areas are filled (not over imagery).
    areas: bool,
    /// How wide roads are, times the usual (navigation styles draw them wider).
    road_scale: f64,
}

/// The day palette of Standard, the base the others vary.
const STANDARD_DAY: Palette = Palette {
    land: "#E9EDEF",
    water: "#B3C6D5",
    river: "#A9BED0",
    wood: "#DCE4E3",
    grass: "#E2E9E6",
    farm: None,
    park: "#D9E5DE",
    sand: "#F0EEE6",
    wetland: "#D8E3E3",
    residential: "#E4E6EA",
    building: "#DADDE3",
    building_edge: "#C9CDD5",
    motorway: "#FFFFFF",
    motorway_case: "#C7CED6",
    trunk: "#FFFFFF",
    primary: "#FFFFFF",
    secondary: "#FFFFFF",
    minor: "#FFFFFF",
    case: "#D2D8DE",
    path: "#B9C2CB",
    rail: "#B5BCC6",
    country: "#C88E9E",
    state: "#D3AFBA",
    text: "#1F252C",
    text_minor: "#4A5561",
    text_water: "#5D7A92",
    halo: "#F3F5F6",
    road_text: "#47515C",
    shade: Some(("#5C7186", "#FFFFFF", "#46586B", 0.32)),
    contour: Some(("#93A1AF", "#6E7F90", "#55687A", 11.0)),
    imagery: None,
    vector: true,
    areas: true,
    road_scale: 1.0,
};

/// The palette of style `id` in `light`.
fn palette(id: &str, light: Option<&str>) -> Palette {
    let day = STANDARD_DAY;
    let standard = |light: Option<&str>| match light {
        Some("dawn") => Palette {
            land: "#EFE7E6",
            water: "#AEBBD0",
            river: "#A6B4CB",
            wood: "#E3DCDE",
            grass: "#E9E2E2",
            park: "#E0DCDA",
            residential: "#EAE3E4",
            building: "#E0D8DA",
            building_edge: "#CFC4C8",
            motorway: "#FFF8F2",
            trunk: "#FFF8F2",
            primary: "#FFF8F2",
            secondary: "#FFF8F2",
            minor: "#FFF8F2",
            motorway_case: "#D3C5C9",
            case: "#DCD0D3",
            country: "#C2869A",
            state: "#D2AAB6",
            text: "#3A2E3F",
            text_minor: "#5E4F62",
            text_water: "#6B7395",
            halo: "#F6EFEE",
            road_text: "#584A5C",
            shade: Some(("#76607C", "#FFF4EC", "#5B475F", 0.32)),
            contour: Some(("#A897A6", "#857386", "#685A6C", 11.0)),
            ..day.clone()
        },
        Some("dusk") => Palette {
            land: "#5B5F6F",
            water: "#3C4057",
            river: "#3A3E55",
            wood: "#565A6A",
            grass: "#5A5E6D",
            park: "#575C6B",
            sand: "#6A6B74",
            wetland: "#525667",
            residential: "#61647A",
            building: "#666A7B",
            building_edge: "#4F5263",
            motorway: "#9A9DB0",
            motorway_case: "#4A4D5E",
            trunk: "#8E91A4",
            primary: "#888B9E",
            secondary: "#7F8295",
            minor: "#72758A",
            case: "#4F5263",
            path: "#6E7186",
            rail: "#7A7D90",
            country: "#A3889B",
            state: "#8E7A8E",
            text: "#E6E6EE",
            text_minor: "#C4C5D2",
            text_water: "#9EA6C4",
            halo: "#474A5A",
            road_text: "#D2D3DE",
            shade: Some(("#262938", "#8C90A3", "#1E2130", 0.45)),
            contour: Some(("#6F7386", "#8A8EA2", "#C0C3D2", 11.0)),
            ..day.clone()
        },
        Some("night") => Palette {
            land: "#1C2130",
            water: "#0E1220",
            river: "#0E1220",
            wood: "#1A1F2D",
            grass: "#1C2130",
            park: "#1A2130",
            sand: "#232634",
            wetland: "#181C2A",
            residential: "#222839",
            building: "#272D40",
            building_edge: "#171B28",
            motorway: "#55607C",
            motorway_case: "#141826",
            trunk: "#4A546E",
            primary: "#434C64",
            secondary: "#3C455C",
            minor: "#323A4F",
            case: "#171B28",
            path: "#343B50",
            rail: "#3E4558",
            country: "#6E5B78",
            state: "#57495F",
            text: "#CDD3E0",
            text_minor: "#99A1B4",
            text_water: "#5E6E91",
            halo: "#141826",
            road_text: "#AAB2C4",
            shade: Some(("#03050A", "#3B445A", "#020308", 0.45)),
            contour: Some(("#2C3346", "#3A4359", "#7C869C", 11.0)),
            ..day.clone()
        },
        _ => day.clone(),
    };
    // A veil over imagery for each light, so satellite maps keep their lights.
    let veil = |light: Option<&str>| match light {
        Some("dawn") => ("#4A2D4E", 0.22),
        Some("dusk") => ("#171C38", 0.42),
        Some("night") => ("#050816", 0.62),
        _ => ("#000000", 0.0),
    };
    let over_imagery = |base: Palette, light: Option<&str>| Palette {
        motorway: "#FFE7A6",
        trunk: "#FFF1C7",
        primary: "#F4F4F4",
        secondary: "#E8E8E8",
        minor: "#DADADA",
        case: "#3A3A3A",
        motorway_case: "#5A4A2A",
        country: "#F2B8C6",
        state: "#D9AFC0",
        text: "#FFFFFF",
        text_minor: "#EDEDED",
        text_water: "#BFD8F0",
        halo: "#1A1A1A",
        road_text: "#FFFFFF",
        shade: None,
        contour: None,
        imagery: Some(veil(light)),
        areas: false,
        ..base
    };
    match id {
        "standard" => standard(light),
        "standard-satellite" => over_imagery(standard(light), light),
        "satellite" => Palette { imagery: Some(("#000000", 0.0)), vector: false, areas: false, shade: None, contour: None, ..day.clone() },
        "satellite-streets" => over_imagery(day.clone(), None),
        "streets" => Palette {
            land: "#F4F1EA",
            water: "#9DC6E6",
            river: "#8FBEE2",
            wood: "#CFE5C0",
            grass: "#DCEBCB",
            farm: Some("#EEF0DC"),
            park: "#C6E6B4",
            sand: "#F3EBCF",
            wetland: "#D3E6DD",
            residential: "#ECE7DF",
            building: "#E2DBD1",
            building_edge: "#D2C9BC",
            motorway: "#F5A65B",
            motorway_case: "#D9823A",
            trunk: "#F8C574",
            primary: "#FCE29A",
            secondary: "#FFF3C4",
            minor: "#FFFFFF",
            case: "#D8D0C4",
            path: "#C9A98B",
            rail: "#A8A39C",
            country: "#A97EA6",
            state: "#C2A3C0",
            text: "#2C2A28",
            text_minor: "#5E5953",
            text_water: "#3D74A3",
            halo: "#FAF8F3",
            road_text: "#4E4740",
            shade: None,
            contour: None,
            ..day.clone()
        },
        "outdoors" => Palette {
            land: "#EFEDE3",
            water: "#A3CBE3",
            river: "#8FBDDC",
            wood: "#C3DDB1",
            grass: "#D8E8C2",
            farm: Some("#ECEED8"),
            park: "#BFDDA6",
            sand: "#F0E6C8",
            wetland: "#CDE3D4",
            residential: "#E8E4DA",
            building: "#DDD6CB",
            building_edge: "#CBC2B4",
            motorway: "#F2B061",
            motorway_case: "#CC8B3E",
            trunk: "#F6CB80",
            primary: "#FBE3A3",
            secondary: "#FFF6D2",
            minor: "#FFFFFF",
            case: "#CFC5B5",
            path: "#B07B4F",
            rail: "#9C978E",
            country: "#9C7A97",
            state: "#B9A0B5",
            text: "#2B2A26",
            text_minor: "#5B574E",
            text_water: "#3A719C",
            halo: "#F7F5EE",
            road_text: "#4B453D",
            shade: Some(("#4B5A3D", "#FFFDF4", "#3C482F", 0.5)),
            contour: Some(("#B59A79", "#987A56", "#7B5F3F", 10.0)),
            ..day.clone()
        },
        "light" => Palette {
            land: "#F5F5F3",
            water: "#CCD4D8",
            river: "#C6CED3",
            wood: "#ECEEEB",
            grass: "#EFF0EE",
            park: "#E8ECE7",
            sand: "#F2F1EC",
            wetland: "#E8EBEA",
            residential: "#EFEFEC",
            building: "#E6E6E3",
            building_edge: "#D9D9D5",
            motorway: "#FFFFFF",
            motorway_case: "#D6D6D2",
            trunk: "#FFFFFF",
            primary: "#FFFFFF",
            secondary: "#FFFFFF",
            minor: "#FFFFFF",
            case: "#DFDFDB",
            path: "#D3D3CE",
            rail: "#D0D0CC",
            country: "#B8B8B4",
            state: "#CFCFCB",
            text: "#5F5F5C",
            text_minor: "#86867F",
            text_water: "#8C9AA2",
            halo: "#F7F7F5",
            road_text: "#808079",
            shade: None,
            contour: None,
            ..day.clone()
        },
        "dark" => Palette {
            land: "#2E2F31",
            water: "#1C1D20",
            river: "#1C1D20",
            wood: "#2C2D2F",
            grass: "#2D2E30",
            park: "#2B2D2E",
            sand: "#333436",
            wetland: "#2A2B2D",
            residential: "#323335",
            building: "#38393C",
            building_edge: "#262729",
            motorway: "#55565A",
            motorway_case: "#232426",
            trunk: "#4E4F53",
            primary: "#48494D",
            secondary: "#424347",
            minor: "#3B3C40",
            case: "#262729",
            path: "#45464A",
            rail: "#4A4B4F",
            country: "#6A6A6E",
            state: "#535357",
            text: "#B5B5B8",
            text_minor: "#8C8C90",
            text_water: "#6D7580",
            halo: "#232426",
            road_text: "#9A9A9E",
            shade: None,
            contour: None,
            ..day.clone()
        },
        "navigation-day" => Palette {
            land: "#F1F0EC",
            water: "#A9CBE4",
            river: "#9EC2DE",
            wood: "#E1EAD7",
            grass: "#E6EDDC",
            park: "#D7E8C8",
            residential: "#ECEAE5",
            building: "#E3E0DA",
            building_edge: "#D3CFC7",
            motorway: "#FFC062",
            motorway_case: "#D99634",
            trunk: "#FFD98A",
            primary: "#FFE9AE",
            secondary: "#FFFFFF",
            minor: "#FFFFFF",
            case: "#C6C1B6",
            path: "#CFC9BD",
            rail: "#B4AFA6",
            country: "#A786A2",
            state: "#C4AFC1",
            text: "#26292E",
            text_minor: "#5A5F68",
            text_water: "#4A7DA6",
            halo: "#F8F7F4",
            road_text: "#2E3238",
            shade: None,
            contour: None,
            road_scale: 1.35,
            ..day.clone()
        },
        "navigation-night" => Palette {
            land: "#1E2834",
            water: "#0F1822",
            river: "#0F1822",
            wood: "#1C2631",
            grass: "#1E2834",
            park: "#1C2A30",
            sand: "#25303B",
            wetland: "#1B2430",
            residential: "#222D3A",
            building: "#283442",
            building_edge: "#18202A",
            motorway: "#E0A24E",
            motorway_case: "#6B4D25",
            trunk: "#B98E55",
            primary: "#5D7088",
            secondary: "#4D5E74",
            minor: "#3B4A5D",
            case: "#151C25",
            path: "#3A4757",
            rail: "#45525F",
            country: "#7E6E86",
            state: "#5E5268",
            text: "#D5DCE6",
            text_minor: "#9BA6B6",
            text_water: "#58708C",
            halo: "#141B24",
            road_text: "#C2CBD8",
            shade: None,
            contour: None,
            road_scale: 1.35,
            ..day.clone()
        },
        "imhof" => Palette {
            land: "#D3DEAC",
            water: "#8CCFCB",
            river: "#6FB3B8",
            building: "#D8CBB8",
            building_edge: "#B5A28C",
            motorway: "#F9E4BE",
            motorway_case: "#A9805C",
            trunk: "#FAEBCF",
            primary: "#FAEFD9",
            secondary: "#FBF4E4",
            minor: "#FBF6EA",
            case: "#BCA184",
            path: "#9A7756",
            rail: "#94806E",
            country: "#8C5F6E",
            state: "#A8848C",
            text: "#4A3524",
            text_minor: "#6B5440",
            text_water: "#2F6E7C",
            halo: "#F7F2E2",
            road_text: "#5C4634",
            shade: Some(("#3B3A5E", "#FFF3C8", "#6A5468", 0.62)),
            contour: None,
            road_scale: 0.8,
            ..day.clone()
        },
        _ => day.clone(),
    }
}

/// Imhof Relief's colours by height, metres: pale green lowland through yellow and orange to
/// red-brown, then rock and snow.
const IMHOF_HEIGHTS: [(f64, &str); 9] = [
    (0.0, "#CFE0B4"),
    (120.0, "#D9DC93"),
    (450.0, "#EFCB6C"),
    (900.0, "#E8A452"),
    (1600.0, "#CC7743"),
    (2500.0, "#AE6650"),
    (3300.0, "#D2B2A6"),
    (4200.0, "#F4EFEA"),
    (5200.0, "#FFFFFF"),
];

/// The name a label shows, in `lang`: English where the data has it (else the name in Latin
/// letters, else as it is), Khmer where it has that (else English), or the local name.
fn label_name(lang: &str) -> Json {
    match lang {
        // Khmer where the data has it, else English: a neighbour's own script (Thai, Lao) may be
        // one the map's fonts don't have.
        "km" => json!(["coalesce", ["get", "name:km"], ["get", "name:en"], ["get", "name_en"], ["get", "name:latin"], ["get", "name"]]),
        "local" => json!(["get", "name"]),
        _ => json!(["coalesce", ["get", "name:en"], ["get", "name_en"], ["get", "name:latin"], ["get", "name"]]),
    }
}

/// A width growing with the zoom: `stops` of (zoom, width) times `k`, between them exponentially.
fn width(stops: &[(f64, f64)], k: f64) -> Json {
    let mut e = vec![json!("interpolate"), json!(["exponential", 1.5]), json!(["zoom"])];
    for (z, w) in stops {
        e.push(json!(z));
        e.push(json!(w * k));
    }
    Json::Array(e)
}

/// `["match", ["get", key], values, true, false]`.
fn one_of(key: &str, values: &[&str]) -> Json {
    json!(["match", ["get", key], values, true, false])
}

/// The roads of `classes`: casing (under) or fill, `stops` the fill's widths.
fn road(id: &str, classes: &[&str], color: &str, stops: &[(f64, f64)], k: f64, min: f64, casing: Option<&str>) -> Json {
    let filter = json!(["all", one_of("class", classes), ["!=", ["get", "brunnel"], "tunnel"]]);
    match casing {
        Some(c) => json!({
            "id": format!("{id}-casing"), "type": "line", "source": "omt", "source-layer": "transportation", "minzoom": min,
            "filter": filter, "layout": {"line-cap": "round", "line-join": "round"},
            "paint": {"line-color": c, "line-width": width(&stops.iter().map(|(z, w)| (*z, w * 1.0 + if *z >= 12.0 { 1.6 } else { 0.8 })).collect::<Vec<_>>(), k)}
        }),
        None => json!({
            "id": id, "type": "line", "source": "omt", "source-layer": "transportation", "minzoom": min,
            "filter": filter, "layout": {"line-cap": "round", "line-join": "round"},
            "paint": {"line-color": color, "line-width": width(stops, k)}
        }),
    }
}

/// The style document of `id` in palette `p`, names in `lang`.
fn build(id: &str, p: &Palette, lang: &str) -> Json {
    let mut sources = serde_json::Map::new();
    let mut layers: Vec<Json> = Vec::new();
    let land = if p.areas { p.land } else { "#000000" };
    layers.push(json!({"id": "background", "type": "background", "paint": {"background-color": land}}));
    if let Some((veil, opacity)) = p.imagery {
        sources.insert(
            "imagery".into(),
            json!({"type": "raster", "tiles": [IMAGERY], "tileSize": 256, "maxzoom": 15, "attribution": IMAGERY_ATTRIBUTION}),
        );
        layers.push(json!({"id": "imagery", "type": "raster", "source": "imagery", "paint": {"raster-opacity": 1}}));
        if opacity > 0.0 {
            layers.push(
                json!({"id": "light-veil", "type": "background", "paint": {"background-color": veil, "background-opacity": opacity}}),
            );
        }
    }
    if p.vector {
        sources.insert("omt".into(), json!({"type": "vector", "url": OFM, "attribution": OFM_ATTRIBUTION}));
    }
    if p.shade.is_some() {
        sources.insert(
            "dem".into(),
            json!({"type": "raster-dem", "tiles": [TERRARIUM], "tileSize": 256, "maxzoom": 15, "encoding": "terrarium", "attribution": TERRAIN_ATTRIBUTION}),
        );
    }
    if p.contour.is_some() {
        sources.insert(
            "contours".into(),
            json!({"type": "vector", "tiles": [format!("{TERRARIUM}{}terrarium;z={{z}}", crate::contours::MARK)], "minzoom": 9, "maxzoom": 14, "attribution": TERRAIN_ATTRIBUTION}),
        );
    }
    // Painted relief: colours by height in place of what covers the ground.
    let painted = id == "imhof";
    if painted {
        let mut ramp = vec![json!("interpolate"), json!(["linear"]), json!(["elevation"])];
        for (h, c) in IMHOF_HEIGHTS {
            ramp.extend([json!(h), json!(c)]);
        }
        layers.push(json!({"id": "heights", "type": "color-relief", "source": "dem", "paint": {"color-relief-color": ramp}}));
    }
    if p.vector && p.areas && !painted {
        let cover = |lid: &str, classes: &[&str], color: &str, opacity: f64| {
            json!({"id": lid, "type": "fill", "source": "omt", "source-layer": "landcover", "filter": one_of("class", classes),
                   "paint": {"fill-color": color, "fill-opacity": opacity}})
        };
        layers.push(cover("landcover-wood", &["wood", "forest"], p.wood, 0.9));
        layers.push(cover("landcover-grass", &["grass", "grassland", "scrub"], p.grass, 0.8));
        if let Some(farm) = p.farm {
            layers.push(cover("landcover-farmland", &["farmland"], farm, 0.7));
        }
        layers.push(cover("landcover-wetland", &["wetland"], p.wetland, 0.8));
        layers.push(cover("landcover-sand", &["sand", "beach"], p.sand, 0.9));
        layers.push(json!({"id": "landuse-residential", "type": "fill", "source": "omt", "source-layer": "landuse", "minzoom": 9,
            "filter": one_of("class", &["residential", "suburb", "neighbourhood", "commercial", "retail", "industrial"]),
            "paint": {"fill-color": p.residential, "fill-opacity": ["interpolate", ["linear"], ["zoom"], 9, 0.4, 13, 0.9]}}));
        layers.push(json!({"id": "park", "type": "fill", "source": "omt", "source-layer": "park", "paint": {"fill-color": p.park, "fill-opacity": 0.85}}));
    }
    if let Some((shadow, highlight, accent, strength)) = p.shade {
        layers.push(json!({"id": "hillshade", "type": "hillshade", "source": "dem",
            "paint": {"hillshade-shadow-color": shadow, "hillshade-highlight-color": highlight, "hillshade-accent-color": accent,
                      "hillshade-exaggeration": strength, "hillshade-illumination-direction": 315}}));
    }
    if painted {
        layers.push(json!({"id": "valley-mist", "type": "khgis-mist", "source": "dem",
            "paint": {"khgis-mist-color": "#EAF1E4", "khgis-mist-amount": 0.88, "khgis-mist-broad": 0.55, "khgis-mist-size": 30}}));
        // A sandy shore round the water.
        layers.push(json!({"id": "shore", "type": "line", "source": "omt", "source-layer": "water", "layout": {"line-join": "round"},
            "filter": ["!=", ["get", "brunnel"], "tunnel"], "paint": {"line-color": "#F1E3BC", "line-width": 3.0}}));
    }
    if p.vector && p.areas {
        layers.push(json!({"id": "water", "type": "fill", "source": "omt", "source-layer": "water",
            "filter": ["!=", ["get", "brunnel"], "tunnel"], "paint": {"fill-color": p.water}}));
        layers.push(json!({"id": "waterway", "type": "line", "source": "omt", "source-layer": "waterway", "minzoom": 8,
            "filter": ["!=", ["get", "brunnel"], "tunnel"], "layout": {"line-cap": "round", "line-join": "round"},
            "paint": {"line-color": p.river, "line-width": ["match", ["get", "class"], "river", width(&[(8.0, 0.6), (12.0, 1.6), (16.0, 6.0)], 1.0), width(&[(11.0, 0.3), (16.0, 2.0)], 1.0)]}}));
    }
    if painted {
        layers.push(json!({"id": "waterline", "type": "line", "source": "omt", "source-layer": "water", "layout": {"line-join": "round"},
            "filter": ["!=", ["get", "brunnel"], "tunnel"], "paint": {"line-color": "#2B6177", "line-width": 0.8}}));
    }
    if let Some((minor, index, _, from)) = p.contour {
        layers.push(json!({"id": "contour", "type": "line", "source": "contours", "source-layer": "contours", "minzoom": from,
            "filter": ["==", ["get", "index"], 0],
            "paint": {"line-color": minor, "line-width": 0.5, "line-opacity": ["interpolate", ["linear"], ["zoom"], from, 0.0, from + 1.0, 0.6]}}));
        layers.push(json!({"id": "contour-index", "type": "line", "source": "contours", "source-layer": "contours", "minzoom": from - 1.0,
            "filter": ["==", ["get", "index"], 1],
            "paint": {"line-color": index, "line-width": ["interpolate", ["linear"], ["zoom"], from - 1.0, 0.6, 15.0, 1.1],
                      "line-opacity": ["interpolate", ["linear"], ["zoom"], from - 1.0, 0.0, from, 0.8]}}));
    }
    if !p.vector {
        return finish(id, p, sources, layers);
    }
    if p.areas {
        layers.push(json!({"id": "aeroway", "type": "fill", "source": "omt", "source-layer": "aeroway", "minzoom": 11,
            "filter": ["match", ["geometry-type"], ["Polygon", "MultiPolygon"], true, false], "paint": {"fill-color": p.residential, "fill-opacity": 0.8}}));
        layers.push(json!({"id": "building", "type": "fill", "source": "omt", "source-layer": "building", "minzoom": 14,
            "paint": {"fill-color": p.building, "fill-outline-color": p.building_edge,
                      "fill-opacity": ["interpolate", ["linear"], ["zoom"], 14, 0.0, 15, 1.0]}}));
    }
    let k = p.road_scale;
    let paths = [(13.0, 0.5), (16.0, 1.4), (19.0, 3.0)];
    let minor = [(12.0, 0.5), (14.0, 2.0), (16.0, 6.0), (19.0, 20.0)];
    let secondary = [(9.0, 0.5), (12.0, 1.6), (14.0, 3.5), (16.0, 9.0), (19.0, 26.0)];
    let primary = [(7.0, 0.5), (10.0, 1.4), (12.0, 2.6), (14.0, 5.0), (16.0, 11.0), (19.0, 30.0)];
    let motorway = [(5.0, 0.5), (8.0, 1.3), (10.0, 2.2), (12.0, 3.4), (14.0, 6.0), (16.0, 13.0), (19.0, 34.0)];
    layers.push(json!({"id": "path", "type": "line", "source": "omt", "source-layer": "transportation", "minzoom": 13,
        "filter": one_of("class", &["path", "track"]),
        "paint": {"line-color": p.path, "line-width": width(&paths, 1.0), "line-dasharray": [2, 1.5]}}));
    let classes: [(&str, &[&str], &str, &[(f64, f64)], f64); 4] = [
        ("road-minor", &["minor", "service"], p.minor, &minor, 12.0),
        ("road-secondary", &["secondary", "tertiary"], p.secondary, &secondary, 9.0),
        (
            "road-primary",
            &["primary", "trunk"],
            if id.starts_with("navigation") || id == "streets" || id == "outdoors" { p.primary } else { p.trunk },
            &primary,
            6.0,
        ),
        ("road-motorway", &["motorway"], p.motorway, &motorway, 5.0),
    ];
    // Casings under all fills, so crossings join.
    for (rid, cls, _, stops, min) in classes {
        let case = if rid == "road-motorway" { p.motorway_case } else { p.case };
        // Over imagery and far out, roads are lines alone.
        layers.push(road(rid, cls, case, stops, k, (min + 4.0).max(11.0), Some(case)));
    }
    for (rid, cls, color, stops, min) in classes {
        layers.push(road(rid, cls, color, stops, k, min, None));
    }
    layers.push(json!({"id": "rail", "type": "line", "source": "omt", "source-layer": "transportation", "minzoom": 11,
        "filter": one_of("class", &["rail", "transit"]),
        "paint": {"line-color": p.rail, "line-width": width(&[(11.0, 0.6), (16.0, 1.8)], 1.0), "line-dasharray": [3, 2]}}));
    layers.push(json!({"id": "boundary-state", "type": "line", "source": "omt", "source-layer": "boundary", "minzoom": 4,
        "filter": ["all", [">=", ["get", "admin_level"], 3], ["<=", ["get", "admin_level"], 4], ["!=", ["get", "maritime"], 1]],
        "paint": {"line-color": p.state, "line-width": width(&[(4.0, 0.5), (10.0, 1.2), (14.0, 2.0)], 1.0), "line-dasharray": [3, 2]}}));
    layers.push(json!({"id": "boundary-country", "type": "line", "source": "omt", "source-layer": "boundary",
        "filter": ["all", ["==", ["get", "admin_level"], 2], ["!=", ["get", "maritime"], 1]],
        "layout": {"line-join": "round"},
        "paint": {"line-color": p.country, "line-width": width(&[(2.0, 0.6), (6.0, 1.3), (10.0, 2.2), (14.0, 3.2)], 1.0)}}));
    labels(id, p, lang, &mut layers);
    finish(id, p, sources, layers)
}

/// Names on the map, from the smallest things up to the countries (drawn last, kept first).
fn labels(_id: &str, p: &Palette, lang: &str, layers: &mut Vec<Json>) {
    let nm = label_name(lang);
    let halo = |w: f64| json!({"text-color": p.text, "text-halo-color": p.halo, "text-halo-width": w});
    if let Some((_, _, label, from)) = p.contour {
        layers.push(
            json!({"id": "contour-label", "type": "symbol", "source": "contours", "source-layer": "contours", "minzoom": from + 1.0,
            "filter": ["==", ["get", "index"], 1],
            "layout": {"symbol-placement": "line", "symbol-spacing": 350, "text-field": ["to-string", ["get", "ele"]],
                       "text-font": ["Noto Sans Regular"], "text-size": 10, "text-rotation-alignment": "map"},
            "paint": {"text-color": label, "text-halo-color": p.halo, "text-halo-width": 1.4}}),
        );
    }
    layers.push(json!({"id": "waterway-label", "type": "symbol", "source": "omt", "source-layer": "waterway", "minzoom": 12,
        "filter": ["==", ["get", "class"], "river"],
        "layout": {"symbol-placement": "line", "text-field": nm, "text-font": ["Noto Sans Italic"], "text-size": 11, "text-letter-spacing": 0.1},
        "paint": {"text-color": p.text_water, "text-halo-color": p.halo, "text-halo-width": 1.2}}));
    layers.push(json!({"id": "water-label", "type": "symbol", "source": "omt", "source-layer": "water_name",
        "filter": ["match", ["geometry-type"], ["Point", "MultiPoint"], true, false],
        "layout": {"text-field": nm, "text-font": ["Noto Sans Italic"], "text-size": ["interpolate", ["linear"], ["zoom"], 3, 10, 10, 14], "text-max-width": 7},
        "paint": {"text-color": p.text_water, "text-halo-color": p.halo, "text-halo-width": 1.0}}));
    layers.push(json!({"id": "road-label", "type": "symbol", "source": "omt", "source-layer": "transportation_name", "minzoom": 12,
        "filter": one_of("class", &["motorway", "trunk", "primary", "secondary", "tertiary", "minor"]),
        "layout": {"symbol-placement": "line", "text-field": nm, "text-font": ["Noto Sans Regular"],
                   "text-size": ["interpolate", ["linear"], ["zoom"], 12, 10, 16, 13], "text-rotation-alignment": "map"},
        "paint": {"text-color": p.road_text, "text-halo-color": p.halo, "text-halo-width": 1.4}}));
    layers.push(json!({"id": "road-shield", "type": "symbol", "source": "omt", "source-layer": "transportation_name", "minzoom": 6,
        "filter": ["all", ["has", "ref"], ["<=", ["get", "ref_length"], 6], one_of("class", &["motorway", "trunk", "primary"])],
        "layout": {"icon-image": ["concat", "road_", ["get", "ref_length"]], "icon-rotation-alignment": "viewport",
                   "symbol-placement": ["step", ["zoom"], "point", 11, "line"], "symbol-spacing": 400,
                   "text-field": ["to-string", ["get", "ref"]], "text-font": ["Noto Sans Bold"], "text-size": 9.5,
                   "text-rotation-alignment": "viewport"},
        "paint": {"text-color": "#2A2E33"}}));
    layers.push(json!({"id": "poi", "type": "symbol", "source": "omt", "source-layer": "poi", "minzoom": 15,
        "filter": ["all", ["<=", ["get", "rank"], 14], ["match", ["geometry-type"], ["Point", "MultiPoint"], true, false]],
        "layout": {"icon-image": ["get", "class"], "icon-optional": true, "text-field": nm, "text-font": ["Noto Sans Regular"],
                   "text-size": 11, "text-anchor": "top", "text-offset": [0, 0.9], "text-max-width": 8, "text-optional": true},
        "paint": {"text-color": p.text_minor, "text-halo-color": p.halo, "text-halo-width": 1.2}}));
    layers.push(json!({"id": "place-dot", "type": "circle", "source": "omt", "source-layer": "place", "minzoom": 4, "maxzoom": DOTS_TO,
        "filter": one_of("class", &["city", "town"]),
        "paint": {"circle-radius": ["match", ["get", "capital"], 2, 4.0, 2.8], "circle-color": p.text,
                  "circle-stroke-color": p.halo, "circle-stroke-width": ["match", ["get", "capital"], 2, 2.0, 1.0]}}));
    // A place's name; beside its dot (`dot`) while dots show, then over the place.
    let mut place = |pid: &str, classes: &[&str], min: f64, max: f64, size: Json, font: &str, color: &str, dot: bool| {
        let one = |lid: String, min: f64, max: f64, beside: bool| {
            let mut layout = json!({"text-field": nm.clone(), "text-font": [font], "text-size": size.clone(), "text-max-width": 8});
            if beside {
                layout["text-anchor"] = json!("left");
                layout["text-offset"] = json!([0.6, 0]);
            }
            json!({"id": lid, "type": "symbol", "source": "omt", "source-layer": "place", "minzoom": min, "maxzoom": max,
                "filter": one_of("class", classes), "layout": layout,
                "paint": {"text-color": color, "text-halo-color": p.halo, "text-halo-width": 1.5}})
        };
        if dot && min < DOTS_TO {
            layers.push(one(format!("{pid}-beside"), min, DOTS_TO, true));
            layers.push(one(pid.to_string(), DOTS_TO, max, false));
        } else {
            layers.push(one(pid.to_string(), min, max, false));
        }
    };
    place("place-suburb", &["suburb", "quarter", "neighbourhood"], 12.0, 16.0, json!(11), "Noto Sans Regular", p.text_minor, false);
    place(
        "place-village",
        &["village", "hamlet"],
        10.0,
        16.0,
        json!(["interpolate", ["linear"], ["zoom"], 10, 10, 14, 13]),
        "Noto Sans Regular",
        p.text_minor,
        false,
    );
    place(
        "place-town",
        &["town"],
        6.0,
        16.0,
        json!(["interpolate", ["linear"], ["zoom"], 6, 10.5, 12, 15]),
        "Noto Sans Regular",
        p.text,
        true,
    );
    place(
        "place-city",
        &["city"],
        3.0,
        16.0,
        json!(["interpolate", ["linear"], ["zoom"], 4, 11, 8, 15, 12, 20]),
        "Noto Sans Medium",
        p.text,
        true,
    );
    place(
        "place-state",
        &["state", "province"],
        5.0,
        9.0,
        json!(["interpolate", ["linear"], ["zoom"], 5, 10, 8, 13]),
        "Noto Sans Italic",
        p.text_minor,
        false,
    );
    layers.push(json!({"id": "place-country", "type": "symbol", "source": "omt", "source-layer": "place", "maxzoom": 9,
        "filter": ["==", ["get", "class"], "country"],
        "layout": {"text-field": nm, "text-font": ["Noto Sans Bold"], "text-size": ["interpolate", ["linear"], ["zoom"], 2, 10, 5, 16, 8, 22], "text-max-width": 6},
        "paint": halo(2.0)}));
}

/// The document, with its sources, sprite and glyphs.
fn finish(id: &str, _p: &Palette, sources: serde_json::Map<String, Json>, layers: Vec<Json>) -> Json {
    let name = STYLES.iter().find(|(i, ..)| *i == id).map_or("KHGIS", |s| s.1);
    json!({
        "version": 8,
        "name": format!("KHGIS {name}"),
        "sprite": SPRITE,
        "glyphs": GLYPHS,
        "sources": sources,
        "layers": layers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_and_light_makes_a_style_the_renderer_reads() {
        for (id, _, presets, _) in STYLES {
            let lights: Vec<Option<&str>> = if presets { LIGHTS.iter().map(|(l, _)| Some(*l)).collect() } else { vec![None] };
            for light in lights {
                for (lang, _) in LANGS {
                    let u = url(id, light, Some(lang));
                    let (pid, plight, plang) = parse(&u).unwrap_or_else(|| panic!("{u}"));
                    assert_eq!((pid, plight.or(presets.then_some("day")), plang), (id, light.or(presets.then_some("day")), lang));
                    let doc = document(&u).unwrap();
                    let style = crate::style::Style::parse(&doc).unwrap_or_else(|e| panic!("{u}: {e}"));
                    assert!(!style.layers.is_empty(), "{u}");
                    // Every layer's source is one the style has.
                    for l in doc["layers"].as_array().unwrap() {
                        if let Some(s) = l.get("source").and_then(Json::as_str) {
                            assert!(doc["sources"].get(s).is_some(), "{u}: {} names {s}", l["id"]);
                        }
                    }
                    // Unique layer ids.
                    let mut ids: Vec<&str> = doc["layers"].as_array().unwrap().iter().filter_map(|l| l["id"].as_str()).collect();
                    let n = ids.len();
                    ids.sort_unstable();
                    ids.dedup();
                    assert_eq!(ids.len(), n, "{u}");
                }
            }
        }
    }

    #[test]
    fn the_lights_change_the_colours_and_satellite_styles_draw_imagery() {
        let land = |u: &str| document(u).unwrap()["layers"][0]["paint"]["background-color"].as_str().unwrap().to_string();
        let day = land(&url("standard", Some("day"), None));
        let night = land(&url("standard", Some("night"), None));
        assert_ne!(day, night);
        assert_eq!(land(&url("standard", None, None)), day, "Day is the default light");
        let sat = document(&url("satellite", None, None)).unwrap();
        assert!(sat["sources"].get("imagery").is_some() && sat["sources"].get("omt").is_none());
        let night_sat = document(&url("standard-satellite", Some("night"), None)).unwrap();
        assert!(night_sat["layers"].as_array().unwrap().iter().any(|l| l["id"] == "light-veil"));
        // Outdoors and Standard trace contours from the elevation tiles; Streets doesn't.
        let contours = |id: &str| document(&url(id, None, None)).unwrap()["sources"].get("contours").cloned();
        let c = contours("outdoors").unwrap();
        let template = c["tiles"][0].as_str().unwrap().replace("{z}", "12");
        let (dem, _, z) = crate::contours::split(&template).unwrap();
        assert_eq!((dem, z), (TERRARIUM.replace("{z}", "12").as_str(), 12));
        assert!(contours("standard").is_some() && contours("streets").is_none());
    }

    #[test]
    fn imhof_relief_paints_heights_light_and_mist_under_the_water() {
        let doc = document(&url("imhof", None, None)).unwrap();
        let ids: Vec<&str> = doc["layers"].as_array().unwrap().iter().filter_map(|l| l["id"].as_str()).collect();
        let at = |id: &str| ids.iter().position(|i| *i == id).unwrap_or_else(|| panic!("{id}: {ids:?}"));
        assert!(at("heights") < at("hillshade") && at("hillshade") < at("valley-mist"));
        assert!(at("valley-mist") < at("shore") && at("shore") < at("water") && at("water") < at("waterline"));
        assert!(!ids.contains(&"landcover-wood"));
        let style = crate::style::Style::parse(&doc).unwrap();
        let kind = |id: &str| style.layers.iter().find(|l| l.id == id).unwrap();
        assert!(kind("heights").color_relief_ramp(9.0).is_some());
        let mist = kind("valley-mist");
        assert_eq!((mist.kind, mist.mist(9.0).size, mist.mist(9.0).color), (crate::style::LayerKind::Mist, 30.0, [234, 241, 228]));
        assert!(listed().any(|s| s.0 == "imhof"));
    }

    #[test]
    fn names_and_addresses_round_trip_and_others_are_refused() {
        assert_eq!(name(&url("standard", Some("dusk"), None)).as_deref(), Some("Standard (Dusk)"));
        assert_eq!(name(&url("dark", None, None)).as_deref(), Some("Dark"));
        assert!(parse("https://khgis.invalid/styles/penrose").is_none());
        assert!(parse("https://khgis.invalid/styles/standard?light=noon").is_none());
        assert!(parse("https://khgis.invalid/styles/dark?light=dusk").is_none(), "Dark takes no light");
        assert!(parse("https://tiles.openfreemap.org/styles/liberty").is_none());
        let km = document(&url("streets", None, Some("km"))).unwrap();
        let city = km["layers"].as_array().unwrap().iter().find(|l| l["id"] == "place-city-beside").unwrap();
        assert_eq!(city["layout"]["text-field"][1], json!(["get", "name:km"]));
        assert!(attribution(&url("outdoors", None, None)).unwrap().contains("Mapzen"));
        assert!(attribution(&url("satellite", None, None)).unwrap().contains("EOX"));
    }
}
