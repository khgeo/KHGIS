//! KHGIS: topographic styling and the topographic sheet index, learned from Sarath's QGIS plugins
//! TopoStyler (layer roles, keyword classes, the Swiss / USGS / monochrome palettes, the sheet
//! numbering) and Geo Relief Poster (geology colours by age and rock type).
//!
//! Sarath, these plugins' author, contributed them to KHGIS under its licence.
//!
//! A layer's role (roads, rivers, land cover, a boundary level, places, schools…) is told from its
//! name and fields, its features are put in topographic classes by keywords in their values, and
//! each class is drawn as a topographic map draws it, with the ordinary symbology commands, so
//! every part stays editable in Layer Styling.

use serde_json::{Value, json};

use rustgis_data::GeometryType;

use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("map.topoStyle", "Topographic Map Style", "Style › Drawing", topo_style_all).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"palette"?: "swiss" (default)|"usgs"|"mono", "labels"?: bool (label places, water, rivers, areas and boundaries by their names; default true), "order"?: bool (the layers in cartographic order: points on top, then roads, boundaries, rivers, water, land cover; default true), "lang"?: "km"|"en" (legend labels; default English)} → every vector layer whose name or fields tell what it shows (land cover, water, roads, railways, rivers, canals, dams, contours, boundaries, protected areas, buildings, places, pagodas, schools, health, spot heights, geology) styled as one topographic map; answers each layer's role and classes"##,
        ),
        C::new("khgis.geologyPoster", "Geology Poster", "Publish › Layout", geology_poster).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"geology"?: polygon layer of geologic units (default: the first whose name or values read as geology, else Geology of Cambodia (2006), built in), "field"?: the unit-name field (default: the one with most geologic words, "name" first), "dem"?: elevation raster (default: the first single-band raster named as one: DEM, SRTM, Copernicus…), "style"?: "california" (default: 1977 Geologic Map of California, white sheet, crisp relief)|"british" (1969 Geological Map of the British Islands: grey-white sheet, deep relief, degree ticks)|"vintage" (old atlas: cream paper, sepia-aged colours, graticule)|"chersky" (after the Geological Map of Chersky National Park, 2025: grey-cream paper, soft deep relief through the colours, the rocks' symbols, a graticule of crosses)|"usgs" (after the Barton Creek Greenbelt's mock USGS quadrangle, 2021: a low evening sun's long shadows over pale washed colours, teal water, black ink and degree ticks, the map floating over the sheet), "patterns"?: bool (each unit's rock symbol over its colour: crosses on granite, v's on volcanics, dots on sand and alluvium, rings on gravel, lines on limestone; default on for chersky), "zFactor"?: 1..30 (the relief's exaggeration; default the style's, 6 to 9), "layout"?: bool (default true: the plugin's landscape sheet: the map across it, a column of the title block with scale bar, the explanation, the 1977-style legend table of ages by rock family and the time scale, the sea's and neighbours' names, north arrow and the style's border), "atlas"?: bool (the layout as a province atlas: a page a province, as a map series over the built-in provinces; default false), "title"?: the title in the sheet's language, "subtitle"?: the title in the other, "page"?: "a0"|"a1"|"a2"|"a3" (default "a1"), "author"?: who compiled it, "org"?: lines of the producer as Khmer and English pairs (default the Royal University of Phnom Penh's), "labels"?: bool (the sea's and neighbours' names; default true), "plinth"?: bool (Cambodia's geology raised on a plinth with its edge and a long cast shadow; default true), "lang"?: "km"|"en"} → the geology coloured by age and rock type (young to old in the legend, shared colours shaded), the relief multiplied over it with valleys darkened, the raised model's shadow, Khmer unit names in a Khmer legend, and the poster sheet, as Sarath's Geo Relief Poster plugin makes it"##,
        ),
        C::new("khgis.geology", "Geology of Cambodia (2006)", "Home › Add › Cambodia Data", add_geology).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"lang"?: "km"|"en" (the layer's name and the legend: Khmer first, then English)} → adds Geology of Cambodia (2006) (Save Cambodia's Wildlife, Atlas of Cambodia; Open Development Cambodia), built in and unsimplified: 22 units with name and name_km, coloured by age and rock type"##,
        ),
        C::new("raster.spotHeights", "Spot Heights", "Analyze › Raster", spot_heights).inputs(contour_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer": elevation raster, "radius"?: cells (a top is the highest within this many cells; default 16), "rise"?: units (how much it rises over its window's edge; default 20), "most"?: n (the highest kept; default 200), "name"?: output layer} → a point layer of hill tops with elev, which Auto Style draws as spot heights"##,
        ),
        C::new("raster.contours", "Contours", "Analyze › Raster", contours).inputs(contour_inputs).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"layer": elevation raster, "interval"?: number (default: a round step giving about 20 levels), "band"?: 1-based (default 1), "index"?: n (every nth level an index contour; default 5), "name"?: output layer} → a line layer of contours: elev and index (true on index contours), which Auto Style draws as a topographic map does"##,
        ),
        C::new("khgis.sheetIndex", "Topographic Sheet Index", "Home › Add › Cambodia Data", sheet_index).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"series"?: "100k" (default: 1:100 000, 30′ sheets numbered CCRR as the JICA series, e.g. 5933)|"50k" (1:50 000 quadrants I NE, II SE, III SW, IV NW, e.g. "5933 IV")|"250k" (1:250 000 JOG sheets 1.5° × 1°, e.g. "NC 48-2"), "bbox"?: [west, south, east, north] degrees (default: Cambodia, only the sheets with land), "lang"?: "km"|"en"} → adds the sheet index as a polygon layer (sheet, name, name_km, province, scale and its bounds), each sheet named after the district at its centre, labelled by its number"##,
        ),
    ]
}

// ------------------------------------------------------------------- palettes
const SWISS: &[(&str, &str)] = &[
    ("forest", "#C8E3A6"),
    ("forest_edge", "#7DB75E"),
    ("forest_open", "#DDEEC4"),
    ("tree_dot", "#4E9A3A"),
    ("scrub", "#E6F1D6"),
    ("grass", "#F5F9EC"),
    ("plantation", "#DCEDC6"),
    ("orchard_dot", "#3F8F34"),
    ("paddy", "#F2F3DA"),
    ("paddy_mark", "#A9BE7D"),
    ("crop", "#F7F1DF"),
    ("crop_mark", "#C9B98E"),
    ("marsh", "#3E8CC9"),
    ("water", "#A6D3F1"),
    ("water_edge", "#3C8BCF"),
    ("river", "#4A96D6"),
    ("water_text", "#1B6CB5"),
    ("aquaculture", "#C6E2F4"),
    ("sand", "#F3EAD0"),
    ("rock", "#E3E0DA"),
    ("rock_hatch", "#8C857C"),
    ("bare", "#F1ECE2"),
    ("urban", "#D8CFC9"),
    ("urban_hatch", "#9C918A"),
    ("industrial", "#E2DCD7"),
    ("building", "#262626"),
    ("contour", "#C39A6B"),
    ("contour_index", "#A67B4B"),
    ("casing", "#1A1A1A"),
    ("motorway", "#F1AE35"),
    ("main", "#E79D7D"),
    ("main_casing", "#6E3F30"),
    ("secondary", "#F4C9AE"),
    ("minor", "#FFFFFF"),
    ("track", "#2B2B2B"),
    ("path", "#2B2B2B"),
    ("ferry", "#3C8BCF"),
    ("rail", "#D52A2E"),
    ("rail_inner", "#FFFFFF"),
    ("admin_line", "#4E2A4C"),
    ("admin_band", "#C45AA0"),
    ("protected", "#2F9447"),
    ("flood", "#3C8BCF"),
    ("surrounding", "#EEEEEA"),
    ("surrounding_line", "#B9B9B4"),
    ("text", "#111111"),
    ("area_text", "#2E6B35"),
    ("poi", "#1A1A1A"),
    ("health", "#D52A2E"),
    ("school", "#1F5FA8"),
    ("temple", "#8A5A1E"),
];

const USGS: &[(&str, &str)] = &[
    ("forest", "#C5E6B5"),
    ("forest_edge", "#C5E6B5"),
    ("forest_open", "#DCF0D2"),
    ("tree_dot", "#5BAA55"),
    ("scrub", "#E1F2D8"),
    ("plantation", "#CFE8C2"),
    ("water", "#A9D8F5"),
    ("water_edge", "#2F7FC1"),
    ("river", "#3A86C8"),
    ("contour", "#B98651"),
    ("contour_index", "#9A6A36"),
    ("motorway", "#E03A30"),
    ("main", "#E8574D"),
    ("main_casing", "#6A1E1A"),
    ("secondary", "#F29A92"),
    ("rail", "#1A1A1A"),
    ("rail_inner", "#1A1A1A"),
    ("admin_band", "#E0A06A"),
    ("admin_line", "#3A3A3A"),
    ("urban", "#F4C6C0"),
    ("urban_hatch", "#E08B80"),
];

const MONO: &[(&str, &str)] = &[
    ("forest", "#D9D9D9"),
    ("forest_edge", "#9A9A9A"),
    ("forest_open", "#E8E8E8"),
    ("tree_dot", "#6E6E6E"),
    ("scrub", "#EFEFEF"),
    ("grass", "#FAFAFA"),
    ("plantation", "#E3E3E3"),
    ("orchard_dot", "#5E5E5E"),
    ("paddy", "#F6F6F6"),
    ("paddy_mark", "#B5B5B5"),
    ("crop", "#F8F8F8"),
    ("crop_mark", "#C8C8C8"),
    ("marsh", "#6B6B6B"),
    ("water", "#CFCFCF"),
    ("water_edge", "#5A5A5A"),
    ("river", "#5A5A5A"),
    ("water_text", "#3F3F3F"),
    ("aquaculture", "#DDDDDD"),
    ("sand", "#F2F2F2"),
    ("rock", "#E4E4E4"),
    ("rock_hatch", "#8A8A8A"),
    ("urban", "#CFCFCF"),
    ("urban_hatch", "#8F8F8F"),
    ("industrial", "#DEDEDE"),
    ("contour", "#A8A8A8"),
    ("contour_index", "#7E7E7E"),
    ("motorway", "#9E9E9E"),
    ("main", "#BDBDBD"),
    ("main_casing", "#1A1A1A"),
    ("secondary", "#DADADA"),
    ("rail", "#1A1A1A"),
    ("ferry", "#5A5A5A"),
    ("admin_band", "#8C8C8C"),
    ("protected", "#555555"),
    ("flood", "#6B6B6B"),
    ("area_text", "#3A3A3A"),
    ("health", "#1A1A1A"),
    ("school", "#1A1A1A"),
    ("temple", "#1A1A1A"),
];

/// A palette's colour: its own, else the Swiss one.
fn colour(palette: &str, key: &str) -> &'static str {
    let own: &[(&str, &str)] = match palette {
        "usgs" => USGS,
        "mono" => MONO,
        _ => &[],
    };
    own.iter().chain(SWISS).find(|(k, _)| *k == key).map_or("#808080", |(_, c)| c)
}

// ---------------------------------------------------------------------- roles
/// Cartographic stacking, the top of the map first (as TopoStyler's `DRAW_ORDER`).
const DRAW_ORDER: &[&str] = &[
    "spot_height",
    "poi_hospital",
    "poi_health",
    "poi_school",
    "poi_temple",
    "place_province",
    "place_district",
    "place_commune",
    "place_village",
    "generic_point",
    "railway",
    "roads",
    "dams",
    "admin_country",
    "admin_province",
    "admin_district",
    "admin_commune",
    "generic_line",
    "canals",
    "rivers",
    "water_area",
    "buildings",
    "contours",
    "protected",
    "flood",
    "sea",
    "hillshade",
    "geology",
    "landcover",
    "generic_polygon",
    "surrounding",
];

fn norm(text: &str) -> String {
    let t: String = text.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A keyword in a name: `^word` a whole word, else anywhere.
fn has(name: &str, keys: &[&str]) -> bool {
    let padded = format!(" {name} ");
    keys.iter().any(|k| match k.strip_prefix('^') {
        Some(word) => padded.contains(&format!(" {word} ")),
        None => name.contains(k),
    })
}

/// What a layer shows, from its name, its fields and its geometry (TopoStyler's `detect_role`).
pub(crate) fn detect_role(layer_name: &str, fields: &[String], g: GeometryType) -> &'static str {
    // A Khmer name says the same in Khmer words: each read as its English keyword.
    const KHMER: &[(&str, &str)] = &[
        ("ផ្លូវដែក", "rail"),
        ("ផ្លូវ", "road"),
        ("ប្រឡាយ", "canal"),
        ("ទន្លេ", "river"),
        ("ស្ទឹង", "river"),
        ("បឹង", "lake"),
        ("ទឹក", "water"),
        ("សាលា", "school"),
        ("មន្ទីរពេទ្យ", "hospital"),
        ("សុខភាព", "health"),
        ("វត្ត", "pagoda"),
        ("ភូមិ", "village"),
        ("ទីប្រជុំជន", "town"),
        ("អគារ", "building"),
        ("គម្របដី", "land cover"),
        ("ភូគព្ភ", "geology"),
        ("ខ្សែកម្រិតកម្ពស់", "contour"),
        ("ចំណុចកម្ពស់", "spot height"),
        ("តំបន់ការពារ", "protected"),
        ("ឃុំ", "commune"),
        ("ស្រុក", "district"),
        ("ខេត្ត", "province"),
    ];
    let mut name = norm(layer_name);
    for (km, en) in KHMER {
        if layer_name.contains(km) {
            name.push(' ');
            name.push_str(en);
        }
    }
    let field = |f: &str| fields.iter().any(|x| x.eq_ignore_ascii_case(f));
    match g {
        GeometryType::Polygon => {
            if has(&name, &["geolog", "litholog", "lithology", "rock unit", "^geo"]) {
                "geology"
            } else if has(&name, &["outside", "neighbo", "world", "countries", "diva"]) {
                "surrounding"
            } else if has(&name, &["flood", "inundat"]) {
                "flood"
            } else if has(&name, &["^sea", "ocean", "^int sea"]) {
                "sea"
            } else if has(&name, &["protect", "^pa", "national park", "sanctuar", "reserve", "wdpa"]) {
                "protected"
            } else if has(&name, &["building", "bldg", "footprint"]) {
                "buildings"
            } else if has(&name, &["landuse", "land use", "landcover", "land cover", "lulc", "^lc", "^lu", "vegetat", "forest cover"]) {
                "landcover"
            } else if has(&name, &["water", "lake", "mekong", "reservoir", "pond", "riverbank", "tonle sap"]) {
                "water_area"
            } else if has(&name, &["commune", "^comm", "khum", "sangkat", "adm3", "municip"]) {
                "admin_commune"
            } else if has(&name, &["dist", "adm2"]) {
                "admin_district"
            } else if has(&name, &["prov", "adm1", "state"]) {
                "admin_province"
            } else if has(&name, &["country", "national boundary", "adm0", "cambodia"]) {
                "admin_country"
            } else if field("landuse") || field("natural") || field("lc_class") {
                "landcover"
            } else {
                "generic_polygon"
            }
        }
        GeometryType::Polyline => {
            if has(&name, &["rail"]) {
                "railway"
            } else if has(&name, &["road", "street", "highway", "transport", "^path", "track"]) {
                "roads"
            } else if has(&name, &["canal"]) {
                "canals"
            } else if has(&name, &["^dam", "levee", "dyke", "dike", "embank"]) {
                "dams"
            } else if has(&name, &["contour", "isolin", "isohyps"]) {
                "contours"
            } else if has(&name, &["stream", "river", "waterway", "drain", "hydro", "creek"]) {
                "rivers"
            } else if has(&name, &["boundary", "border", "admin"]) {
                "admin_province"
            } else if field("highway") || field("fclass") {
                "roads"
            } else if field("waterway") {
                "rivers"
            } else if ["elev", "elevation", "contour"].iter().any(|f| field(f)) {
                "contours"
            } else {
                "generic_line"
            }
        }
        GeometryType::Point => {
            if has(&name, &["pagoda", "temple", "^wat", "church", "mosque", "worship", "shrine"]) {
                "poi_temple"
            } else if has(&name, &["school", "college", "univers", "lycee"]) {
                "poi_school"
            } else if has(&name, &["hospital", "referal", "referral", "^od"]) {
                "poi_hospital"
            } else if has(&name, &["health", "clinic", "^post"]) {
                "poi_health"
            } else if has(&name, &["peak", "spot", "summit", "height"]) {
                "spot_height"
            } else if has(&name, &["prov", "capital", "city"]) {
                "place_province"
            } else if has(&name, &["dist", "town"]) {
                "place_district"
            } else if has(&name, &["commune", "^comm", "khum"]) {
                "place_commune"
            } else if has(&name, &["vill", "settle", "hamlet", "locality", "^place", "^places"]) {
                "place_village"
            } else {
                "generic_point"
            }
        }
        GeometryType::None => "skip",
    }
}

// ------------------------------------------------------------- value classes
type Rules = &'static [(&'static str, &'static [&'static str])];

const LANDCOVER: Rules = &[
    ("paddy", &["paddy", "rice"]),
    ("forest_wet", &["mangrove", "mangove", "flooded forest", "swamp forest", "inundated forest"]),
    ("aquaculture", &["shrimp", "fish farm", "salt pan", "saltpan", "aquacult"]),
    ("scrub_wet", &["flooded shrub"]),
    ("grass_wet", &["flooded grass"]),
    ("marsh", &["marsh", "swamp", "wetland", "bog", "fen "]),
    ("water", &["lake", "reservoir", "river", "water", "sea", "bay", "pond", "basin", "ocean"]),
    ("plantation", &["rubber", "plantation", "oil palm", "cashew", "vineyard"]),
    ("orchard", &["orchard", "fruit"]),
    ("forest_open", &["woodland", "scattered", "open forest", "(open)", "dry deciduous", "sparse"]),
    ("forest", &["forest", "wood", "bamboo", "evergreen", "deciduous", "coniferous", "tree"]),
    ("scrub", &["shrub", "scrub", "bush", "heath"]),
    ("grass", &["grass", "meadow", "savannah", "savanna", "pasture", "termite", "herbaceous"]),
    ("industrial", &["infrastructure", "industrial", "airfield", "airport", "commercial", "cemetery", "military", "retail", "playground"]),
    ("crop", &["swidden", "slash", "crop", "farmland", "agric", "cultivat", "garden", "field", "farm", "allotment"]),
    ("sand", &["sand", "beach", "gravel", "dune"]),
    ("rock", &["rock", "outcrop", "cliff", "scree", "stone"]),
    ("bare", &["barren", "bare", "quarry", "mine"]),
    ("urban", &["settlement", "urban", "built", "residential", "village", "city", "town"]),
];

const ROADS: Rules = &[
    ("ferry", &["ferry"]),
    ("path", &["footpath", "footway", "path", "cycleway", "bridleway", "steps", "pedestrian"]),
    ("track", &["track", "carttrack", "cart track", "unpaved", "dirt"]),
    ("motorway", &["motorway", "expressway", "freeway", "trunk", "highway class 1"]),
    ("main", &["primary", "^national road", "national road 1", "main road"]),
    ("secondary", &["secondary"]),
    ("connecting", &["tertiary", "provincial"]),
    ("minor", &["rural", "residential", "city road", "street", "unclassified", "living", "service", "road", "minor", "local"]),
];

const RIVERS: Rules = &[
    ("canal_abandoned", &["abandoned canal"]),
    ("canal_large", &["canal large", "large canal", "main canal"]),
    ("canal", &["canal", "channel"]),
    ("drain", &["drain", "ditch"]),
    ("intermittent", &["intermittent", "seasonal", "ephemeral", "dry"]),
    ("river", &["river", "mekong", "tonle"]),
    ("stream", &["stream", "brook", "creek"]),
    ("dam", &["dam", "weir"]),
    ("levee", &["levee", "dyke", "dike", "embank"]),
];

const DAMS: Rules =
    &[("dam_masonry", &["masonry", "concrete"]), ("dam", &["earthen dam", "dam", "weir"]), ("levee", &["levee", "dyke", "dike", "embank"])];

const RAILWAY: Rules = &[
    ("rail_construction", &["construction", "planned"]),
    ("rail_proposed", &["potential", "proposed", "new line", "abandon", "disused"]),
    ("rail", &["existing", "single", "double", "rail", "unknown", "main"]),
];

/// Cambodian 1:100 000 hydrography `CODE` values (MLMUPC/JICA), as TopoStyler reads them.
const KH_HYDRO_CODES: &[(i64, &str)] = &[
    (51, "river"),
    (52, "intermittent"),
    (56, "canal"),
    (57, "canal_large"),
    (69, "canal_abandoned"),
    (62, "dam"),
    (63, "dam"),
    (64, "levee"),
    (800, "river"),
    (59, "stream"),
    (65, "stream"),
    (5734, "canal_large"),
    (5834, "stream"),
];

fn rules_for(role: &str) -> Option<Rules> {
    Some(match role {
        "landcover" => LANDCOVER,
        "roads" => ROADS,
        "rivers" | "canals" => RIVERS,
        "dams" => DAMS,
        "railway" => RAILWAY,
        _ => return None,
    })
}

/// The first class whose keyword is in a value (TopoStyler's `classify_value`).
pub(crate) fn classify_value(value: &str, rules: Rules) -> Option<&'static str> {
    let text = format!(" {} ", value.to_lowercase().replace('_', " "));
    rules.iter().find_map(|(class, keys)| {
        keys.iter()
            .any(|k| match k.strip_prefix('^') {
                Some(start) => text.trim().starts_with(start),
                None => text.contains(k),
            })
            .then_some(*class)
    })
}

/// Legend labels, English and Khmer.
const CLASS_LABELS: &[(&str, &str, &str)] = &[
    ("forest", "Forest", "ព្រៃឈើ"),
    ("forest_open", "Open forest / scattered trees", "ព្រៃស្រោង / ដើមឈើរាយប៉ាយ"),
    ("forest_wet", "Mangrove / flooded forest", "ព្រៃកោងកាង / ព្រៃលិចទឹក"),
    ("plantation", "Plantation", "ចម្ការ"),
    ("orchard", "Orchard", "ចម្ការផ្លែឈើ"),
    ("scrub", "Shrubland", "ព្រៃគុម្ពោត"),
    ("scrub_wet", "Flooded shrub", "ព្រៃគុម្ពោតលិចទឹក"),
    ("grass", "Grassland", "វាលស្មៅ"),
    ("grass_wet", "Flooded grassland", "វាលស្មៅលិចទឹក"),
    ("marsh", "Marsh / swamp", "វាលភក់ / ដីសើម"),
    ("paddy", "Paddy / rice field", "ស្រែ"),
    ("crop", "Cropland / gardens", "ដីដំណាំ / សួនច្បារ"),
    ("water", "Water", "ផ្ទៃទឹក"),
    ("aquaculture", "Aquaculture / salt pan", "វារីវប្បកម្ម / វាលអំបិល"),
    ("sand", "Sand / gravel", "ខ្សាច់ / ក្រួស"),
    ("rock", "Rock", "ថ្ម"),
    ("bare", "Barren land", "ដីទំនេរ"),
    ("urban", "Built-up area", "តំបន់សំណង់"),
    ("industrial", "Infrastructure", "ហេដ្ឋារចនាសម្ព័ន្ធ"),
    ("motorway", "Motorway / expressway", "ផ្លូវល្បឿនលឿន"),
    ("main", "Primary national road", "ផ្លូវជាតិលេខមួយខ្ទង់"),
    ("secondary", "Secondary national road", "ផ្លូវជាតិលេខពីរខ្ទង់"),
    ("connecting", "Provincial road", "ផ្លូវខេត្ត"),
    ("minor", "Local / rural road", "ផ្លូវជនបទ"),
    ("track", "Track / cart track", "ផ្លូវរទេះ"),
    ("path", "Footpath", "ផ្លូវលំ"),
    ("ferry", "Ferry", "សាឡាង"),
    ("river", "River", "ទន្លេ"),
    ("stream", "Stream", "អូរ"),
    ("intermittent", "Intermittent stream", "អូររដូវ"),
    ("canal_large", "Canal (large)", "ប្រឡាយធំ"),
    ("canal", "Canal", "ប្រឡាយ"),
    ("canal_abandoned", "Abandoned canal", "ប្រឡាយបោះបង់"),
    ("drain", "Drain / ditch", "ប្រឡាយបង្ហូរទឹក"),
    ("dam", "Dam", "ទំនប់"),
    ("dam_masonry", "Dam (masonry)", "ទំនប់បេតុង"),
    ("levee", "Levee / dyke", "ភ្លឺ / ទំនប់ការពារ"),
    ("rail", "Railway", "ផ្លូវដែក"),
    ("rail_construction", "Railway under construction", "ផ្លូវដែកកំពុងសាងសង់"),
    ("rail_proposed", "Proposed railway", "ផ្លូវដែកគម្រោង"),
    ("contour", "Contour", "ខ្សែកម្រិតកម្ពស់"),
    ("index", "Index contour", "ខ្សែកម្រិតកម្ពស់មេ"),
    ("other", "Other", "ផ្សេងៗ"),
    ("water_area", "Water", "ផ្ទៃទឹក"),
    ("sea", "Sea", "សមុទ្រ"),
    ("flood", "Flood extent", "តំបន់លិចទឹក"),
    ("protected", "Protected area", "តំបន់ការពារ"),
    ("buildings", "Buildings", "អគារ"),
    ("surrounding", "Neighbouring countries", "ប្រទេសជិតខាង"),
    ("admin_country", "Country boundary", "ព្រំដែនប្រទេស"),
    ("admin_province", "Province boundary", "ព្រំប្រទល់ខេត្ត"),
    ("admin_district", "District boundary", "ព្រំប្រទល់ស្រុក"),
    ("admin_commune", "Commune boundary", "ព្រំប្រទល់ឃុំ"),
    ("place_province", "Provincial capital", "ទីរួមខេត្ត"),
    ("place_district", "District town", "ទីរួមស្រុក"),
    ("place_commune", "Commune", "ឃុំ"),
    ("place_village", "Village", "ភូមិ"),
    ("poi_temple", "Pagoda", "វត្ត"),
    ("poi_school", "School", "សាលារៀន"),
    ("poi_health", "Health centre", "មណ្ឌលសុខភាព"),
    ("poi_hospital", "Hospital", "មន្ទីរពេទ្យ"),
    ("spot_height", "Spot height", "ចំណុចកម្ពស់"),
];

fn class_label(class: &str, khmer: bool) -> String {
    CLASS_LABELS
        .iter()
        .find(|(c, ..)| *c == class)
        .map_or_else(|| class.to_string(), |(_, en, km)| (if khmer { km } else { en }).to_string())
}

// ------------------------------------------------------------------- geology
/// Geologic ages young to old: key, colour, keywords (Geo Relief Poster's `AGES`).
pub(crate) const AGES: &[(&str, &str, &[&str])] = &[
    (
        "holocene",
        "#f5efd2",
        &[
            "holocene",
            "recent",
            "young alluvi",
            "alluvi",
            "floodplain",
            "flood plain",
            "marsh",
            "swamp",
            "mangrove",
            "beach",
            "lacustrine",
            "deltaic",
            "delta",
            "fluvial",
            "colluvi",
            "sand dune",
            "tidal",
        ],
    ),
    ("quaternary", "#f1e4a0", &["quaternary", "quarternary"]),
    ("pleistocene", "#ead77a", &["pleistocene", "old alluvi", "older alluvi", "terrace", "laterit"]),
    ("neogene", "#f6c343", &["neogene", "pliocene", "miocene", "upper tertiary", "late tertiary"]),
    ("tertiary", "#f0a94a", &["tertiary", "cenozoic", "cainozoic"]),
    ("paleogene", "#ec8f4a", &["paleogene", "palaeogene", "oligocene", "eocene", "paleocene", "palaeocene"]),
    ("cretaceous", "#6fb94a", &["cretaceous", "cretacious"]),
    ("jurassic", "#2f9e7a", &["jurassic", "jura-", "jura "]),
    ("mesozoic", "#4fae68", &["mesozoic", "indosinian"]),
    ("triassic", "#9a5bb0", &["triassic", "trias"]),
    ("permian", "#3f6fbf", &["permian", "permo"]),
    ("carboniferous", "#5a9bc4", &["carbonif", "mississippian", "pennsylvanian"]),
    ("devonian", "#b0794a", &["devonian", "devono", "siluro-devon"]),
    ("lower_paleozoic", "#7fb8b0", &["silurian", "ordovician", "cambrian", "lower paleozoic", "early paleozoic"]),
    ("paleozoic", "#6a8fc9", &["paleozoic", "palaeozoic"]),
    ("precambrian", "#c25b86", &["precambrian", "pre-cambrian", "proterozoic", "archean", "archaean"]),
];

/// Rock types that override the age colour: key, legend group, colour, keywords.
const ROCKS: &[(&str, u8, &str, &[&str])] = &[
    ("water", 4, "#c7dde9", &["water body", "waterbody", "water", "lake", "reservoir", "river"]),
    ("ultramafic", 2, "#4b2e83", &["ultramafic", "serpentin", "peridotit", "ophiolit", "ultrabasic"]),
    (
        "granite",
        2,
        "#e0262f",
        &["granit", "granodiorit", "monzonit", "syenit", "adamellit", "felsic intrusive", "acid intrusive", "plutonic", "pluton"],
    ),
    ("mafic_intrusive", 2, "#a3172f", &["gabbro", "diorit", "mafic intrusive", "basic intrusive", "intrusive"]),
    ("basalt", 1, "#b04a8f", &["basalt", "dolerit", "mafic volcanic", "basic volcanic"]),
    ("volcanic", 1, "#e57ea8", &["volcanic", "andesit", "rhyolit", "dacit", "tuff", "ignimbrit", "pyroclast", "volcano"]),
    (
        "metamorphic",
        3,
        "#8c6bb8",
        &["metamorph", "gneiss", "schist", "marble", "quartzite", "phyllite", "migmatit", "slate", "hornfels", "amphibolit"],
    ),
];

const GEO_FALLBACK: [&str; 10] =
    ["#c9a0dc", "#8fcfbf", "#f7b267", "#a3c4f3", "#d4a373", "#b8e0a8", "#f28482", "#cdb4db", "#e9c46a", "#84a59d"];
const SHADE_STEPS: [f64; 10] = [0.0, 0.11, -0.11, 0.2, -0.2, 0.06, -0.06, 0.16, -0.16, 0.25];

/// The age whose keyword comes earliest in a unit's name.
fn age_of(lname: &str) -> Option<usize> {
    let mut best: Option<(usize, usize, usize)> = None; // position, age, keyword length
    for (i, (_, _, kws)) in AGES.iter().enumerate() {
        for kw in *kws {
            if let Some(pos) = lname.find(kw)
                && best.is_none_or(|(bp, _, bl)| pos < bp || (pos == bp && kw.len() > bl))
            {
                best = Some((pos, i, kw.len()));
            }
        }
    }
    best.map(|b| b.1)
}

/// A geologic unit: (legend group, age rank, colour), as Geo Relief Poster classes one.
pub(crate) fn geology_class(name: &str) -> (u8, usize, String) {
    let lname = format!(" {} ", name.to_lowercase().replace('_', " "));
    let mut age = age_of(&lname);
    if age == Some(1) && AGES[0].2.iter().any(|k| lname.contains(k)) {
        age = Some(0); // recent alluvium and the like keep the palest tone
    }
    let rank = age.unwrap_or(99);
    if let Some((_, group, colour, _)) = ROCKS.iter().find(|(_, _, _, kws)| kws.iter().any(|k| lname.contains(k))) {
        return (*group, rank, colour.to_string());
    }
    match age {
        Some(a) => (0, rank, AGES[a].1.to_string()),
        None => {
            // A stable colour from the name.
            let h = name.bytes().fold(2166136261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619));
            (5, rank, GEO_FALLBACK[h as usize % GEO_FALLBACK.len()].to_string())
        }
    }
}

/// The rock family a unit's name says (granite, basalt, metamorphic…), as the legend groups it.
pub(crate) fn rock_of(name: &str) -> Option<&'static str> {
    let lname = format!(" {} ", name.to_lowercase().replace('_', " "));
    ROCKS.iter().find(|(_, _, _, kws)| kws.iter().any(|k| lname.contains(k))).map(|r| r.0)
}

/// A rock family's colour (as [`rock_of`] names it), grey for one not listed.
pub(crate) fn rock_colour(rock: &str) -> &'static str {
    ROCKS.iter().find(|r| r.0 == rock).map_or("#cccccc", |r| r.2)
}

/// How many geologic words a list of values holds.
fn geology_hits(values: &[String]) -> usize {
    values
        .iter()
        .filter(|v| {
            let l = format!(" {} ", v.to_lowercase());
            AGES.iter().any(|(_, _, k)| k.iter().any(|w| l.contains(w))) || ROCKS.iter().any(|(_, _, _, k)| k.iter().any(|w| l.contains(w)))
        })
        .count()
}

fn hex_rgb(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim_start_matches('#');
    let c = |i: usize| f64::from(u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128)) / 255.0;
    (c(0), c(2), c(4))
}

fn rgb_hex((r, g, b): (f64, f64, f64)) -> String {
    let to = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", to(r), to(g), to(b))
}

/// Hue, lightness and saturation, each 0 to 1.
fn rgb_to_hls((r, g, b): (f64, f64, f64)) -> (f64, f64, f64) {
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = f64::midpoint(mx, mn);
    if (mx - mn).abs() < 1e-12 {
        return (0.0, l, 0.0);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if (mx - r).abs() < 1e-12 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (mx - g).abs() < 1e-12 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, l, s)
}

fn hls_to_rgb((h, l, s): (f64, f64, f64)) -> (f64, f64, f64) {
    if s.abs() < 1e-12 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// A colour lighter (delta > 0) or darker, its hue and saturation kept (HLS lightness).
pub(crate) fn shade(hex: &str, delta: f64) -> String {
    let (h, l, s) = rgb_to_hls(hex_rgb(hex));
    rgb_hex(hls_to_rgb((h, (l + delta).clamp(0.12, 0.93), s)))
}

/// A colour aged like a hand-coloured print, `amount` 0 to 100: a little less saturated, darker
/// and warmer, toward sepia (Geology Poster's vintage sheet).
pub(crate) fn tone(hex: &str, amount: f64) -> String {
    // Below zero, washed pale instead: lighter and greyer, as the colours of a sheet whose relief
    // carries the drawing (the USGS quad's).
    if amount < 0.0 {
        let t = (-amount / 100.0).clamp(0.0, 1.0);
        let (h, l, s) = rgb_to_hls(hex_rgb(hex));
        return rgb_hex(hls_to_rgb((h, l + (0.9 - l).max(0.0) * 0.55 * t, s * (1.0 - 0.5 * t))));
    }
    let t = (amount / 100.0).clamp(0.0, 1.0);
    if t <= 0.0 {
        return hex.to_string();
    }
    let (h, l, s) = rgb_to_hls(hex_rgb(hex));
    let (r, g, b) = hls_to_rgb((h, l * (1.0 - 0.06 * t), s * (1.0 - 0.45 * t)));
    let k = 0.30 * t;
    let w = 0.6 + 0.4 * l;
    rgb_hex((r * (1.0 - k) + 0.79 * k * w, g * (1.0 - k) + 0.66 * k * w, b * (1.0 - k) + 0.42 * k * w))
}

/// Draws a layer's geologic units in their colours by age and rock type, the youngest first in
/// the legend; units with one base colour get lighter and darker shades. `field` names the unit
/// field, else the one with most geologic words. Answers the field and the units, or `None` when
/// no field names geologic units.
fn style_geology(
    s: &mut Session,
    id: u32,
    facts: &Facts,
    field: Option<&str>,
    aged: f64,
    outline: &str,
    khmer: bool,
) -> Result<Option<(String, Vec<String>, Vec<String>)>, String> {
    let pick = facts
        .fields
        .iter()
        .filter(|(n, numeric, v)| {
            !numeric && !v.is_empty() && v.len() <= rustgis_map::symbology::MAX_UNIQUE && field.is_none_or(|f| n.eq_ignore_ascii_case(f))
        })
        .map(|(n, _, v)| (geology_hits(v) * 2 + usize::from(n.eq_ignore_ascii_case("name")), n, v))
        .filter(|(hits, ..)| *hits > 1 || field.is_some())
        .max_by_key(|(hits, ..)| *hits);
    let Some((_, f, values)) = pick else { return Ok(None) };
    let lid = json!(id);
    s.run("layer.symbology", &json!({"layer": lid, "type": "unique", "field": f}))?;
    let mut by_value: Vec<(String, u8, usize, String)> = values
        .iter()
        .map(|v| {
            let (g, a, col) = geology_class(v);
            (v.clone(), g, a, col)
        })
        .collect();
    by_value.sort_by_key(|a| (a.1, a.2, a.0.to_lowercase()));
    let mut used: Vec<(String, usize)> = Vec::new();
    let mut units = Vec::new();
    let mut colours = Vec::new();
    for (v, _, _, base) in &by_value {
        let n = match used.iter_mut().find(|(b, _)| b == base) {
            Some((_, n)) => {
                *n += 1;
                *n - 1
            }
            None => {
                used.push((base.clone(), 1));
                0
            }
        };
        let col = if n == 0 { base.clone() } else { shade(base, SHADE_STEPS[n % SHADE_STEPS.len()]) };
        let fill = tone(&col, aged);
        // A thin line between units, the unit's own colour darkened (the plugin's 0.08 mm),
        // unless an outline colour is given.
        // As the plugin's sheets: no line between units (their colours and the relief part them);
        // an outline asked for is drawn thin.
        let (line, width) = if outline.is_empty() { (fill.clone(), 0.0) } else { (outline.to_string(), 0.23) };
        let mut q = json!({"layer": lid, "value": v, "color": fill, "outline": line, "outlineWidth": width});
        // Khmer first and English second, as on the Geology Poster.
        let km = unit_khmer(v);
        if khmer && !km.is_empty() {
            q["label"] = json!(format!("{km} / {v}"));
        }
        let _ = s.run("layer.classStyle", &q);
        units.push(v.clone());
        colours.push(fill);
    }
    let _ = s.run("layer.orderClasses", &json!({"layer": lid, "values": units}));
    Ok(Some((f.clone(), units, colours)))
}

/// Khmer names of the Geology of Cambodia (2006) units, by their normalised English names (the
/// Geology Poster's glossary).
const UNITS_KM: &[(&str, &str)] = &[
    ("young alluvium", "ដីល្បាប់ថ្មី"),
    ("old alluvium", "ដីល្បាប់ចាស់"),
    ("jurassic cretaceous sandstone", "ថ្មភក់ យូរ៉ាស៊ិក–គ្រេតាសេ"),
    ("lower middle jurassic formation red terrane", "ទម្រង់ស្រទាប់ យូរ៉ាស៊ិកក្រោម–កណ្ដាល ស្រទាប់ក្រហម"),
    ("triassic sandstone", "ថ្មភក់ ទ្រីយ៉ាស"),
    ("permian limestone", "ពែមៀន៖ ថ្មកំបោរ"),
    ("upper carboniferous lower triassic sandstone", "ថ្មភក់ កាបូនីហ្វែរលើ–ទ្រីយ៉ាសក្រោម"),
    ("devono carboniferous sandstone and shale", "ថ្មភក់ និងថ្មដីឥដ្ឋស្រទាប់ ដេវ៉ូនៀន–កាបូនីហ្វែរ"),
    ("andesite", "ថ្មអង់ដេស៊ីត"),
    ("basalt", "សិលាបាសាល់"),
    ("dolerites", "ថ្មដូឡេរីត"),
    ("dolerite", "ថ្មដូឡេរីត"),
    ("rhyolite and dacite", "ថ្មរីយ៉ូលីត និងថ្មដាស៊ីត"),
    ("rhyolite and dactite", "ថ្មរីយ៉ូលីត និងថ្មដាស៊ីត"),
    ("diorite including late cretaceous paleogene gabbro and gabbroi", "ថ្មឌីយ៉ូរីត (រួមទាំងថ្មហ្គាបូ គ្រេតាសេចុង–ប៉ាឡេអូហ្សែន)"),
    ("late triassic early cretaceous post triassic granodiorite", "ថ្មក្រានូឌីយ៉ូរីត ទ្រីយ៉ាសចុង–គ្រេតាសេដើម (ក្រោយទ្រីយ៉ាស)"),
    ("granite", "សិលាក្រានីត"),
    ("ouralo permian limestone dolomites marbles", "អ៊ូរ៉ាលូ–ពែមៀន៖ ថ្មកំបោរ ថ្មដូឡូមីត ថ្មម៉ាប"),
    ("cambrian silurian quartzite", "ថ្មក្វាតស៊ីត កំប្រៀន–ស៊ីលូរៀន"),
    ("cambrian upper silurian quartzites", "ថ្មក្វាតស៊ីត កំប្រៀន–ស៊ីលូរៀនលើ"),
    ("precambrian formations amphibolite quartzite cipolin gneiss", "ទម្រង់មុនកំប្រៀន៖ ថ្មអំហ្វីបូលីត ក្វាតស៊ីត ស៊ីប៉ូលីន ណេស"),
    ("hornfelse", "ថ្មហនហ្វែល"),
    ("hornfels", "ថ្មហនហ្វែល"),
    ("area covered by water in wet season", "តំបន់លិចទឹករដូវវស្សា"),
    ("water", "ផ្ទៃទឹក"),
];

/// Rock words (each word's forms) and their Khmer, for a unit the glossary doesn't name.
const ROCK_KM: &[(&[&str], &str)] = &[
    (&["sandstone", "sandstones"], "ថ្មភក់"),
    (&["limestone", "limestones"], "ថ្មកំបោរ"),
    (&["shale", "shales"], "ថ្មដីឥដ្ឋស្រទាប់"),
    (&["siltstone", "siltstones"], "ថ្មល្បប់"),
    (&["mudstone", "mudstones"], "ថ្មភក់ល្បាប់"),
    (&["conglomerate", "conglomerates"], "ថ្មក្រួសស្អិត"),
    (&["dolomite", "dolomites"], "ថ្មដូឡូមីត"),
    (&["marble", "marbles"], "ថ្មម៉ាប"),
    (&["quartzite", "quartzites"], "ថ្មក្វាតស៊ីត"),
    (&["schist", "schists"], "ថ្មស៊ីស"),
    (&["gneiss", "gneisses"], "ថ្មណេស"),
    (&["phyllite", "phyllites"], "ថ្មហ្វីលីត"),
    (&["slate", "slates"], "ថ្មស្លេត"),
    (&["granodiorite", "granodiorites"], "ថ្មក្រានូឌីយ៉ូរីត"),
    (&["granite", "granites"], "សិលាក្រានីត"),
    (&["diorite", "diorites"], "ថ្មឌីយ៉ូរីត"),
    (&["gabbro", "gabbros"], "ថ្មហ្គាបូ"),
    (&["basalt", "basalts"], "សិលាបាសាល់"),
    (&["andesite", "andesites"], "ថ្មអង់ដេស៊ីត"),
    (&["rhyolite", "rhyolites"], "ថ្មរីយ៉ូលីត"),
    (&["dacite", "dacites"], "ថ្មដាស៊ីត"),
    (&["tuff", "tuffs"], "ថ្មធូហ្វ"),
    (&["volcanic", "volcanics"], "សិលាភ្នំភ្លើង"),
    (&["alluvium", "alluvial"], "ដីល្បាប់"),
    (&["laterite", "laterites"], "ដីឡាតេរីត"),
    (&["sand", "sands"], "ខ្សាច់"),
    (&["clay", "clays"], "ដីឥដ្ឋ"),
    (&["gravel", "gravels"], "ក្រួស"),
    (&["water"], "ផ្ទៃទឹក"),
];

/// Ages and their Khmer.
const AGE_KM: &[(&str, &str)] = &[
    ("holocene", "ហូឡូសែន"),
    ("pleistocene", "ប្លេស្តូសែន"),
    ("quaternary", "ចតុត្ថភាគ"),
    ("neogene", "នេអូហ្សែន"),
    ("tertiary", "តតិយភាគ"),
    ("paleogene", "ប៉ាឡេអូហ្សែន"),
    ("cretaceous", "គ្រេតាសេ"),
    ("jurassic", "យូរ៉ាស៊ិក"),
    ("triassic", "ទ្រីយ៉ាស"),
    ("permian", "ពែមៀន"),
    ("carboniferous", "កាបូនីហ្វែរ"),
    ("devonian", "ដេវ៉ូនៀន"),
    ("devono", "ដេវ៉ូនៀន"),
    ("silurian", "ស៊ីលូរៀន"),
    ("ordovician", "អរដូវីស៊ាន"),
    ("cambrian", "កំប្រៀន"),
    ("precambrian", "មុនកំប្រៀន"),
    ("mesozoic", "មេសូហ្សូអ៊ិក"),
    ("paleozoic", "ប៉ាឡេអូហ្សូអ៊ិក"),
];

const QUALIFIER_KM: &[(&str, &str)] =
    &[("upper", "លើ"), ("lower", "ក្រោម"), ("middle", "កណ្ដាល"), ("late", "ចុង"), ("early", "ដើម"), ("young", "ថ្មី"), ("old", "ចាស់")];

/// A geologic unit's name in Khmer: the glossary's, else its rock and age words translated one by
/// one (sandstone, Jurassic → ថ្មភក់ យូរ៉ាស៊ិក), else empty.
pub(crate) fn unit_khmer(name: &str) -> String {
    let key = norm(name);
    if let Some((_, km)) = UNITS_KM.iter().find(|(k, _)| *k == key) {
        return km.to_string();
    }
    let words: Vec<&str> = key.split(' ').collect();
    let mut rocks: Vec<&str> = Vec::new();
    for (forms, km) in ROCK_KM {
        if words.iter().any(|w| forms.contains(w)) && !rocks.contains(km) {
            rocks.push(km);
        }
    }
    let mut ages: Vec<String> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if let Some((_, km)) = AGE_KM.iter().find(|(a, _)| a == w) {
            let q =
                i.checked_sub(1).and_then(|j| words.get(j)).and_then(|p| QUALIFIER_KM.iter().find(|(q, _)| q == p)).map_or("", |(_, k)| k);
            ages.push(format!("{km}{q}"));
        }
    }
    if rocks.is_empty() && ages.is_empty() {
        return String::new();
    }
    let mut out = if rocks.is_empty() { "ទម្រង់ស្រទាប់".to_string() } else { rocks.join(" និង") };
    if !ages.is_empty() {
        out.push(' ');
        out.push_str(&ages.join("–"));
    }
    out
}

/// The geologic time scale: an age's key (as [`AGES`]), its English and Khmer names, and its span
/// in millions of years.
pub(crate) const TIME_SCALE: &[(&str, &str, &str, &str)] = &[
    ("holocene", "Holocene", "ហូឡូសែន", "0–0.012"),
    ("quaternary", "Quaternary", "ចតុត្ថភាគ", "0–2.6"),
    ("pleistocene", "Pleistocene", "ប្លេស្តូសែន", "0.012–2.6"),
    ("neogene", "Neogene", "នេអូហ្សែន", "2.6–23"),
    ("tertiary", "Tertiary", "តតិយភាគ", "2.6–66"),
    ("paleogene", "Paleogene", "ប៉ាឡេអូហ្សែន", "23–66"),
    ("cretaceous", "Cretaceous", "គ្រេតាសេ", "66–145"),
    ("jurassic", "Jurassic", "យូរ៉ាស៊ិក", "145–201"),
    ("mesozoic", "Mesozoic", "មេសូហ្សូអ៊ិក", "66–252"),
    ("triassic", "Triassic", "ទ្រីយ៉ាស", "201–252"),
    ("permian", "Permian", "ពែមៀន", "252–299"),
    ("carboniferous", "Carboniferous", "កាបូនីហ្វែរ", "299–359"),
    ("devonian", "Devonian", "ដេវ៉ូនៀន", "359–419"),
    ("lower_paleozoic", "Cambrian–Silurian", "កំប្រៀន–ស៊ីលូរៀន", "419–539"),
    ("paleozoic", "Paleozoic", "ប៉ាឡេអូហ្សូអ៊ិក", "252–539"),
    ("precambrian", "Precambrian", "មុនកំប្រៀន", "> 539"),
];

fn khmer_digits(text: &str) -> String {
    text.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect()
}

/// The time-scale panel of the ages the units have, young to old (Geology Poster's).
pub(crate) fn time_scale(units: &[String], khmer: bool) -> String {
    let mut ages: Vec<usize> = units.iter().map(|u| geology_class(u).1).filter(|a| *a < AGES.len()).collect();
    ages.sort_unstable();
    ages.dedup();
    let mut lines = vec![if khmer {
        "មាត្រដ្ឋានពេលវេលាភូគព្ភសាស្ត្រ (លានឆ្នាំ)".to_string()
    } else {
        "Geologic time scale (Ma)".to_string()
    }];
    for a in ages {
        let key = AGES.get(a).map_or("", |x| x.0);
        if let Some((_, en, km, span)) = TIME_SCALE.iter().find(|t| t.0 == key) {
            lines.push(if khmer { format!("{km}  {}", khmer_digits(span)) } else { format!("{en}  {span}") });
        }
    }
    lines.join("\n")
}

// ------------------------------------------------------------------ styling
/// What [`style_layer`] needs from a layer, read before it changes anything.
struct Facts {
    name: String,
    geometry: GeometryType,
    /// Each field: name, numeric, its distinct values (at most 251).
    fields: Vec<(String, bool, Vec<String>)>,
    features: usize,
}

fn facts(s: &Session, id: u32) -> Result<Facts, String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    let ds = &l.dataset;
    let rows = l.visible_rows();
    let fields = ds.fields.iter().enumerate().map(|(i, f)| (f.name.clone(), f.ty.is_numeric(), ds.unique_values(i, &rows, 251))).collect();
    Ok(Facts { name: l.name.clone(), geometry: l.geometry_type(), fields, features: ds.features.len() })
}

fn is_khmer(text: &str) -> bool {
    text.chars().any(|c| ('\u{1780}'..='\u{17FF}').contains(&c))
}

/// The field to label by: one whose names are in Khmer first, then an English name.
fn label_field(facts: &Facts) -> Option<String> {
    let text: Vec<&(String, bool, Vec<String>)> =
        facts.fields.iter().filter(|(_, numeric, values)| !numeric && !values.is_empty()).collect();
    const KH: [&str; 6] = ["name_kh", "name_km", "namekh", "comname_kh", "disname_kh", "proname_kh"];
    let khmer_values = |v: &[String]| v.iter().take(20).any(|x| is_khmer(x));
    let kh = KH.iter().find_map(|want| text.iter().find(|(n, _, v)| n.eq_ignore_ascii_case(want) && khmer_values(v))).or_else(|| {
        text.iter().find(|(n, _, v)| {
            let n = n.to_lowercase();
            (n.contains("kh") || n.contains("km")) && khmer_values(v)
        })
    });
    if let Some((n, ..)) = kh {
        return Some(n.clone());
    }
    const EN: [&str; 17] = [
        "name_en",
        "name_e",
        "nameen",
        "name_eng",
        "name",
        "vil_name",
        "vill_name",
        "com_name",
        "comm_name",
        "dis_name",
        "dist_name",
        "prov_name",
        "pro_name",
        "school_nam",
        "facilitnam",
        "place_name",
        "label",
    ];
    EN.iter().find_map(|want| text.iter().find(|(n, ..)| n.eq_ignore_ascii_case(want)).map(|(n, ..)| n.clone())).or_else(|| {
        text.iter()
            .find(|(n, ..)| {
                let n = n.to_lowercase();
                n.ends_with("name") || n.ends_with("_nam") || n.ends_with("_nm")
            })
            .map(|(n, ..)| n.clone())
    })
}

fn quote_text(v: &str) -> String {
    format!("'{}'", v.replace('\'', "''"))
}

fn quote_field(f: &str) -> String {
    format!("\"{}\"", f.replace('"', "\"\""))
}

/// The class expression: each class the values of one or more fields put in it, else `other`
/// (TopoStyler's `build_class_expression`). Answers it, the fields used and the classes found.
fn class_expression(facts: &Facts, role: &str, rules: Rules) -> Option<(String, Vec<String>, Vec<&'static str>)> {
    let mut pairs: Vec<(String, String, &'static str)> = Vec::new();
    // Cambodian hydrography by its numeric code.
    if matches!(role, "rivers" | "canals" | "dams")
        && let Some((f, _, values)) =
            facts.fields.iter().find(|(n, numeric, v)| n.eq_ignore_ascii_case("code") && *numeric && !v.is_empty())
    {
        let hits: Vec<(String, &str)> = values
            .iter()
            .filter_map(|v| {
                let n = v.trim().parse::<f64>().ok()? as i64;
                KH_HYDRO_CODES.iter().find(|(c, _)| *c == n).map(|(_, class)| (v.clone(), *class))
            })
            .collect();
        if hits.len() as f64 >= 0.6 * values.len() as f64 {
            pairs.extend(hits.into_iter().map(|(v, c)| (f.clone(), v, c)));
        }
    }
    if pairs.is_empty() {
        // Text fields, scored by how many classes their values give and how many they explain.
        let mut scored: Vec<(f64, &String, Vec<(String, &'static str)>)> = facts
            .fields
            .iter()
            .filter(|(_, numeric, values)| !numeric && !values.is_empty() && values.len() <= 250)
            .filter_map(|(name, _, values)| {
                let mapping: Vec<(String, &'static str)> =
                    values.iter().filter_map(|v| classify_value(v, rules).map(|c| (v.clone(), c))).collect();
                if mapping.is_empty() {
                    return None;
                }
                let mut distinct: Vec<&str> = mapping.iter().map(|m| m.1).collect();
                distinct.sort_unstable();
                distinct.dedup();
                let coverage = mapping.len() as f64 / values.len() as f64;
                Some((distinct.len() as f64 * (0.5 + coverage), name, mapping))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Roads: a type and a surface field may each add classes.
        let take = if role == "roads" { 3 } else { 1 };
        for (_, f, mapping) in scored.into_iter().take(take) {
            pairs.extend(mapping.into_iter().map(|(v, c)| (f.clone(), v, c)));
        }
    }
    if pairs.is_empty() {
        return None;
    }
    let mut fields: Vec<String> = Vec::new();
    let mut found = Vec::new();
    let mut whens = Vec::new();
    for (class, _) in rules {
        let mut conds = Vec::new();
        let mut by_field: Vec<(&String, Vec<&String>)> = Vec::new();
        for (f, v, c) in &pairs {
            if c == class {
                match by_field.iter_mut().find(|(bf, _)| *bf == f) {
                    Some((_, vs)) => vs.push(v),
                    None => by_field.push((f, vec![v])),
                }
            }
        }
        for (f, vs) in &by_field {
            if !fields.contains(*f) {
                fields.push((*f).clone());
            }
            conds.push(format!("{} IN ({})", quote_field(f), vs.iter().map(|v| quote_text(v)).collect::<Vec<_>>().join(", ")));
        }
        if !conds.is_empty() {
            found.push(*class);
            whens.push(format!("WHEN {} THEN '{class}'", conds.join(" OR ")));
        }
    }
    Some((format!("CASE {} ELSE 'other' END", whens.join(" ")), fields, found))
}

/// Points per millimetre of TopoStyler's print widths, a little under true size for the screen.
const PT: f64 = 2.0;

/// One stroke of a line class: colour, width in mm, dash in mm, drawing level.
fn stroke(color: &str, mm: f64, dash: Option<[f64; 2]>, level: u8) -> Value {
    let mut v = json!({"color": color, "width": mm * PT, "cap": "round", "join": "round", "level": level});
    if let Some([d, g]) = dash {
        v["dash"] = json!([d * PT, g * PT]);
        v["cap"] = json!("flat");
    }
    v
}

fn line_spec(role: &str, class: &str, pal: &str) -> Vec<Value> {
    let c = |k: &str| colour(pal, k);
    match (role, class) {
        ("roads", "motorway") => {
            vec![stroke(c("casing"), 2.3, None, 6), stroke(c("motorway"), 1.7, None, 13), stroke("#FFFFFF", 0.15, None, 14)]
        }
        ("roads", "main") => vec![stroke(c("main_casing"), 1.9, None, 5), stroke(c("main"), 1.4, None, 12)],
        ("roads", "secondary") => vec![stroke(c("main_casing"), 1.55, None, 4), stroke(c("secondary"), 1.1, None, 11)],
        ("roads", "connecting") => vec![stroke(c("casing"), 1.25, None, 3), stroke(c("minor"), 0.85, None, 10)],
        ("roads", "minor") => vec![stroke(c("casing"), 0.9, None, 2), stroke(c("minor"), 0.55, None, 9)],
        ("roads", "track") => vec![stroke(c("track"), 0.28, None, 1)],
        ("roads", "path") => vec![stroke(c("path"), 0.22, Some([1.2, 0.7]), 1)],
        ("roads", "ferry") => vec![stroke(c("ferry"), 0.35, Some([1.5, 1.0]), 1)],
        ("roads", _) => vec![stroke(c("casing"), 0.8, None, 2), stroke(c("minor"), 0.5, None, 8)],
        ("railway", "rail_construction") => vec![stroke(c("rail"), 0.6, Some([1.6, 1.0]), 1)],
        ("railway", "rail_proposed") => vec![stroke("#8E8E8E", 0.4, Some([0.6, 0.9]), 1)],
        ("railway", _) => vec![stroke(c("rail"), 0.9, None, 1), stroke(c("rail_inner"), 0.38, Some([2.4, 2.4]), 2)],
        (_, "river") => vec![stroke(c("river"), 0.7, None, 1)],
        (_, "canal_large") => vec![stroke(c("river"), 0.55, None, 1)],
        (_, "canal") => vec![stroke(c("river"), 0.3, None, 1)],
        (_, "canal_abandoned") => vec![stroke(&format!("{}A0", c("river")), 0.25, Some([0.8, 0.8]), 1)],
        (_, "drain") => vec![stroke(c("river"), 0.2, None, 1)],
        (_, "intermittent") => vec![stroke(c("river"), 0.3, Some([1.6, 0.8]), 1)],
        (_, "dam") => vec![stroke(c("building"), 0.7, None, 1)],
        (_, "dam_masonry") => vec![stroke(c("building"), 0.9, None, 1)],
        (_, "levee") => vec![stroke("#6E6E6E", 0.3, None, 1)],
        ("contours", "index") => vec![stroke(c("contour_index"), 0.3, None, 1)],
        ("contours", _) => vec![stroke(c("contour"), 0.15, None, 1)],
        _ => vec![stroke(c("river"), 0.35, None, 1)],
    }
}

/// A land-cover class's fill colour, outline and pattern on top (TopoStyler's `_lc_symbol`).
fn landcover_spec(class: &str, pal: &str) -> (String, String, Option<Value>) {
    let c = |k: &str| colour(pal, k).to_string();
    let none = "#FFFFFF00".to_string();
    let hatch = |color: String, angle: f64, spacing_mm: f64, width_mm: f64| {
        Some(json!({"color": color, "pattern": "hatch", "angle": angle, "spacing": spacing_mm * PT, "width": width_mm * PT}))
    };
    let dots = |color: String, size_mm: f64, spacing_mm: f64| {
        Some(json!({"color": color, "pattern": "dots", "marker": "circle", "size": size_mm * PT, "spacing": spacing_mm * PT}))
    };
    match class {
        "forest" => (c("forest"), c("forest_edge"), None),
        "forest_open" => (c("forest_open"), c("forest_edge"), dots(c("tree_dot"), 0.5, 4.0)),
        "forest_wet" => (c("forest"), c("forest_edge"), hatch(c("marsh"), 0.0, 1.1, 0.2)),
        "plantation" => (c("plantation"), none, dots(c("orchard_dot"), 0.6, 1.7)),
        "orchard" => (c("grass"), none, dots(c("orchard_dot"), 0.55, 1.6)),
        "scrub" | "scrub_wet" => (c("scrub"), none, if class == "scrub_wet" { hatch(c("marsh"), 0.0, 1.1, 0.2) } else { None }),
        "grass" => (c("grass"), none, None),
        "grass_wet" | "marsh" => (c("grass"), none, hatch(c("marsh"), 0.0, 1.1, 0.2)),
        "paddy" => (c("paddy"), none, hatch(c("paddy_mark"), 0.0, 1.5, 0.15)),
        "crop" => (c("crop"), none, hatch(c("crop_mark"), 90.0, 1.8, 0.12)),
        "water" => (c("water"), c("water_edge"), None),
        "aquaculture" => (c("aquaculture"), c("water_edge"), hatch(c("water_edge"), 0.0, 1.6, 0.1)),
        "sand" => (c("sand"), none, None),
        "rock" => (c("rock"), none, hatch(c("rock_hatch"), 45.0, 1.0, 0.12)),
        "bare" => (c("bare"), none, None),
        "urban" => (c("urban"), c("urban_hatch"), hatch(c("urban_hatch"), 45.0, 0.9, 0.12)),
        "industrial" => (c("industrial"), c("urban_hatch"), hatch(c("urban_hatch"), -45.0, 1.2, 0.12)),
        _ => (c("grass"), none, None),
    }
}

/// The best elevation field of a contour layer and its interval (the smallest step between levels).
fn contour_interval(facts: &Facts) -> Option<(String, f64)> {
    const ELEV: [&str; 9] = ["elev", "elevation", "height", "contour", "alt", "altitude", "z", "hoehe", "ele"];
    let (name, _, values) =
        ELEV.iter().find_map(|want| facts.fields.iter().find(|(n, numeric, _)| *numeric && n.eq_ignore_ascii_case(want)))?;
    let mut v: Vec<f64> = values.iter().filter_map(|x| x.trim().parse::<f64>().ok()).collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    let step = v.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 1e-9).fold(f64::INFINITY, f64::min);
    step.is_finite().then(|| (name.clone(), step))
}

/// Styles one layer as a topographic map would, when its name tells what it shows. Answers
/// `None` for a layer it doesn't recognise, changing nothing.
pub(crate) fn style_layer(s: &mut Session, id: u32, pal: &str, labels: bool, khmer: bool) -> Result<Option<Value>, String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.is_raster() || l.graphics {
        return Ok(None);
    }
    let facts = facts(s, id)?;
    let names: Vec<String> = facts.fields.iter().map(|f| f.0.clone()).collect();
    let mut role = detect_role(&facts.name, &names, facts.geometry);
    // A polygon layer of geologic units is told by its values too.
    if role == "generic_polygon"
        && facts.fields.iter().any(|(_, numeric, v)| !numeric && v.len() >= 2 && v.len() <= 64 && geology_hits(v) * 10 >= v.len() * 4)
    {
        role = "geology";
    }
    if role.starts_with("generic") || role == "skip" {
        return Ok(None);
    }
    let c = |k: &str| colour(pal, k).to_string();
    let lid = json!(id);
    let mut out = json!({"type": "topographic", "role": role, "roleLabel": class_label(role, khmer), "palette": pal});
    let classes: Vec<String>;
    let mut field: Option<String> = None;
    match role {
        "geology" => {
            let Some((f, units, _)) = style_geology(s, id, &facts, None, 0.0, "", khmer)? else { return Ok(None) };
            field = Some(f);
            classes = units;
        }
        "landcover" | "roads" | "railway" | "rivers" | "canals" | "dams" | "contours" => {
            let classed = if role == "contours" {
                contour_interval(&facts).map(|(f, step)| {
                    let every = step * 5.0;
                    (
                        format!("CASE WHEN {} % {every} = 0 THEN 'index' ELSE 'contour' END", quote_field(&f)),
                        vec![f],
                        vec!["index", "contour"],
                    )
                })
            } else {
                rules_for(role).and_then(|r| class_expression(&facts, role, r))
            };
            let (expression, used, found) = match classed {
                Some((e, u, f)) => (e, u, f.iter().map(|c| c.to_string()).chain(std::iter::once("other".to_string())).collect::<Vec<_>>()),
                None => {
                    // No field to class by: the whole layer as its most common kind.
                    let one = match role {
                        "landcover" => "forest",
                        "roads" => "minor",
                        "railway" => "rail",
                        "canals" => "canal",
                        "dams" => "levee",
                        "contours" => "contour",
                        _ => "stream",
                    };
                    (format!("'{one}'"), Vec::new(), vec![one.to_string()])
                }
            };
            s.run("layer.symbology", &json!({"layer": lid, "type": "unique", "expression": expression}))?;
            for class in &found {
                let label = class_label(class, khmer);
                if facts.geometry == GeometryType::Polygon {
                    let (fill, outline, pattern) = landcover_spec(class, pal);
                    let _ = s.run(
                        "layer.classStyle",
                        &json!({"layer": lid, "value": class, "color": format!("{fill}FF"), "outline": outline, "label": label}),
                    );
                    if let Some(p) = pattern {
                        let _ = s.run(
                            "layer.fillLayers",
                            &json!({"layer": lid, "value": class, "fills": [{"color": fill, "pattern": "solid"}, p]}),
                        );
                    }
                } else {
                    let strokes = line_spec(role, class, pal);
                    let top = strokes.last().and_then(|v| v["color"].as_str()).unwrap_or("#808080").to_string();
                    let _ = s.run("layer.classStyle", &json!({"layer": lid, "value": class, "color": top, "label": label}));
                    let _ = s.run("layer.lineStrokes", &json!({"layer": lid, "value": class, "strokes": strokes}));
                }
            }
            let _ = s.run("layer.orderClasses", &json!({"layer": lid, "values": found}));
            if role == "roads" || role == "railway" {
                // Every casing under every fill, so junctions join cleanly.
                let _ = s.run("layer.strokeLevels", &json!({"layer": lid, "on": true}));
            }
            classes = found;
            field = (!used.is_empty()).then(|| used.join(", "));
        }
        _ => {
            // One symbol for the whole layer.
            s.run("layer.symbology", &json!({"layer": lid, "type": "unique", "expression": format!("'{role}'")}))?;
            let label = class_label(role, khmer);
            let class = |s: &mut Session, color: String, outline: String| {
                let _ =
                    s.run("layer.classStyle", &json!({"layer": lid, "value": role, "color": color, "outline": outline, "label": label}));
            };
            match role {
                "water_area" | "sea" => {
                    class(s, format!("{}FF", c("water")), c("water_edge"));
                    let _ = s.run("layer.outline", &json!({"layer": lid, "width": 0.35}));
                }
                "flood" => {
                    class(s, "#FFFFFF00".into(), c("flood"));
                    let _ = s.run("layer.fillLayers", &json!({"layer": lid, "value": role, "fills": [{"color": format!("{}6E", c("flood")), "pattern": "hatch", "angle": 45, "spacing": 2.0 * PT, "width": 0.18 * PT}]}));
                    let _ = s.run("layer.outline", &json!({"layer": lid, "width": 0.6, "dash": [3.4, 2.3]}));
                }
                "protected" => {
                    class(s, format!("{}1A", c("protected")), c("protected"));
                    let _ = s.run("layer.outline", &json!({"layer": lid, "width": 1.6}));
                }
                "buildings" => class(s, format!("{}FF", c("building")), c("building")),
                "surrounding" => {
                    class(s, format!("{}FF", c("surrounding")), c("surrounding_line"));
                    let _ = s.run("layer.outline", &json!({"layer": lid, "width": 0.5}));
                }
                "admin_country" | "admin_province" | "admin_district" | "admin_commune" => {
                    let (width, dash): (f64, Option<[f64; 4]>) = match role {
                        "admin_country" => (2.2, Some([8.0, 2.0, 1.5, 2.0])),
                        "admin_province" => (1.5, Some([6.0, 1.8, 1.2, 1.8])),
                        "admin_district" => (0.9, Some([4.0, 1.5, 1.0, 1.5])),
                        _ => (0.5, Some([2.5, 1.2, 2.5, 1.2])),
                    };
                    if facts.geometry == GeometryType::Polygon {
                        class(s, "#FFFFFF00".into(), c("admin_line"));
                        let mut q = json!({"layer": lid, "width": width});
                        if let Some(d) = dash {
                            q["dash"] = json!(d);
                        }
                        let _ = s.run("layer.outline", &q);
                        if matches!(role, "admin_country" | "admin_province") {
                            // A translucent band inside the line, as on the national sheets.
                            let band = format!("{}55", c("admin_band"));
                            let _ = s.run("layer.fillLayers", &json!({"layer": lid, "value": role, "fills": [{"color": band, "pattern": "shapeburst", "color2": "#FFFFFF00", "distance": if role == "admin_country" { 9.0 } else { 6.0 }}]}));
                        }
                    } else {
                        class(s, c("admin_line"), c("admin_line"));
                        let mut st = json!({"color": c("admin_line"), "width": width});
                        if let Some(d) = dash {
                            st["dash"] = json!(d);
                        }
                        let _ = s.run("layer.lineStrokes", &json!({"layer": lid, "value": role, "strokes": [st]}));
                    }
                }
                _ => {
                    // Points: places and points of interest.
                    let (shape, size, color) = match role {
                        "place_province" => ("circle", 8.0, c("text")),
                        "place_district" => ("circle", 6.0, c("text")),
                        "place_commune" => ("circle", 4.5, c("text")),
                        "place_village" => ("square", 3.5, c("text")),
                        "poi_temple" => ("star", 7.0, c("temple")),
                        "poi_school" => ("square", 5.5, c("school")),
                        "poi_health" => ("diamond", 6.0, c("health")),
                        "poi_hospital" => ("square", 7.0, c("health")),
                        "spot_height" => ("triangle", 5.0, c("poi")),
                        _ => ("circle", 5.0, c("poi")),
                    };
                    let outline = if role == "place_province" || role == "place_district" { "#FFFFFF".to_string() } else { color.clone() };
                    class(s, color, outline);
                    let _ = s.run("layer.marker", &json!({"layer": lid, "shape": shape, "size": size}));
                }
            }
            classes = vec![role.to_string()];
        }
    }
    // Labels by a name: places, points of interest, water, areas and boundaries.
    let labelled = role.starts_with("place_")
        || role.starts_with("poi_")
        || matches!(
            role,
            "water_area"
                | "sea"
                | "protected"
                | "rivers"
                | "canals"
                | "admin_province"
                | "admin_district"
                | "admin_commune"
                | "surrounding"
                | "spot_height"
        );
    let mut label = None;
    if labels && labelled && facts.features <= 20_000 {
        let lf =
            if role == "spot_height" { contour_interval(&facts).map(|x| x.0).or_else(|| label_field(&facts)) } else { label_field(&facts) };
        if let Some(lf) = lf {
            let f2 = lf.clone();
            super::labels::with_labels(s, &json!({"layer": lid}), |labels| {
                super::labels::class_in(labels, &json!({}))?.field = f2;
                labels.enabled = true;
                Ok(())
            })?;
            let (size, color, italic, bold) = match role {
                "water_area" | "rivers" | "canals" => (8.0, c("water_text"), true, false),
                "sea" => (11.0, c("water_text"), true, false),
                "protected" => (8.5, c("area_text"), true, false),
                "admin_province" => (11.0, c("admin_line"), false, true),
                "admin_district" => (9.0, c("admin_line"), false, false),
                "admin_commune" => (7.5, c("admin_line"), false, false),
                "surrounding" => (12.0, "#8C8C88".to_string(), false, true),
                "place_province" => (11.0, c("text"), false, true),
                "place_district" => (9.5, c("text"), false, true),
                "spot_height" => (7.0, c("text"), true, false),
                _ => (8.0, c("text"), false, false),
            };
            let _ =
                s.run("labels.style", &json!({"layer": lid, "size": size, "color": color, "italic": italic, "bold": bold, "halo": true}));
            label = Some(lf);
        }
    }
    // Contours: the index contours' heights along their lines, each number masking its line
    // (QGIS's label mask), as a topographic sheet prints them.
    if labels
        && role == "contours"
        && facts.features <= 50_000
        && let Some((ef, _)) = contour_interval(&facts)
    {
        let f2 = ef.clone();
        super::labels::with_labels(s, &json!({"layer": lid}), |labels| {
            let c = super::labels::class_in(labels, &json!({}))?;
            c.field = f2;
            labels.enabled = true;
            Ok(())
        })?;
        // Index contours alone, where the layer says which.
        let clause = s.map().layer(id).and_then(|l| {
            l.dataset.fields.iter().any(|f| f.name.eq_ignore_ascii_case("index")).then_some(())?;
            ["\"index\" = true", "\"index\" = 1"].into_iter().find(|w| {
                let probe = rustgis_map::LabelClass { where_: Some((*w).to_string()), ..l.labels.default.clone() };
                matches!(probe.query(&l.dataset), Some(Some(_)))
            })
        });
        if let Some(w) = clause {
            let _ = s.run("labels.class.update", &json!({"layer": lid, "where": w}));
        }
        let _ = s.run("labels.style", &json!({"layer": lid, "size": 6.5, "color": c("contour_index"), "halo": false}));
        let _ = s.run("labels.placement", &json!({"layer": lid, "position": "curved", "repeat": 360}));
        let _ = s.run("labels.mask", &json!({"layer": lid, "size": 1.2}));
        label = Some(ef);
    }
    out["field"] = json!(field);
    out["classes"] = json!(classes);
    out["labels"] = json!(label);
    Ok(Some(out))
}

fn draw_rank(role: &str) -> usize {
    DRAW_ORDER.iter().position(|r| *r == role).unwrap_or(DRAW_ORDER.len())
}

/// `map.topoStyle`: every vector layer styled by its role, then put in cartographic order.
fn topo_style_all(s: &mut Session, p: &Value) -> CmdResult {
    let pal = match p.get("palette").and_then(Value::as_str).unwrap_or("swiss") {
        x @ ("swiss" | "usgs" | "mono") => x.to_string(),
        other => return Err(format!("palette is swiss, usgs or mono, not '{other}'")),
    };
    let labels = super::b(p, "labels").unwrap_or(true);
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let ids: Vec<(u32, bool, GeometryType, String)> =
        s.map().layers.iter().map(|l| (l.id, l.is_raster() || l.graphics, l.geometry_type(), l.name.clone())).collect();
    let mut done = Vec::new();
    let mut ranks: Vec<(usize, u32)> = Vec::new();
    for (id, other, g, name) in &ids {
        if *other {
            let hill = has(&norm(name), &["hillshade", "hill shade", "relief", "shaded"]);
            ranks.push((if hill { draw_rank("hillshade") } else { DRAW_ORDER.len() + 1 }, *id));
            continue;
        }
        match style_layer(s, *id, &pal, labels, khmer)? {
            Some(v) => {
                ranks.push((draw_rank(v["role"].as_str().unwrap_or("")), *id));
                done.push(json!({"layer": name, "role": v["role"], "classes": v["classes"], "field": v["field"], "labels": v["labels"]}));
            }
            None => {
                let generic = match g {
                    GeometryType::Point => "generic_point",
                    GeometryType::Polyline => "generic_line",
                    _ => "generic_polygon",
                };
                ranks.push((draw_rank(generic), *id));
            }
        }
    }
    if super::b(p, "order").unwrap_or(true) {
        ranks.sort_by_key(|r| r.0);
        // Each to the bottom in turn: the first ends on top.
        for (_, id) in &ranks {
            let _ = s.run("layer.move", &json!({"layer": id, "to": 1_000_000}));
        }
    }
    if done.is_empty() {
        return Err("no layer's name tells what it shows (roads, rivers, land cover, provinces, villages, schools…); Auto Style styles any layer from its attributes".into());
    }
    Ok(json!({"styled": done, "palette": pal}))
}

// --------------------------------------------------------------- sheet index
/// A sheet series: the sheet's width and height in degrees and its scale.
fn series(code: &str) -> Option<(f64, f64, u32, &'static str)> {
    match code {
        "250k" => Some((1.5, 1.0, 250_000, "1:250 000")),
        "100k" => Some((0.5, 0.5, 100_000, "1:100 000")),
        "50k" => Some((0.25, 0.25, 50_000, "1:50 000")),
        _ => None,
    }
}

const EPS: f64 = 1e-9;

/// The 1:100 000 sheet at a place: CCRR, CC = ⌊lon × 2⌋ − 150, RR = ⌊lat × 2⌋ + 9.
pub(crate) fn id100(lon: f64, lat: f64) -> String {
    format!("{:02}{:02}", (lon * 2.0 + EPS).floor() as i64 - 150, (lat * 2.0 + EPS).floor() as i64 + 9)
}

/// The 1:50 000 sheet: its 1:100 000 sheet and quadrant, I (NE), II (SE), III (SW), IV (NW).
pub(crate) fn id50(lon: f64, lat: f64) -> String {
    let (c, r) = ((lon * 4.0 + EPS).floor() as i64, (lat * 4.0 + EPS).floor() as i64);
    let quad = match (r.rem_euclid(2), c.rem_euclid(2)) {
        (1, 1) => "I",
        (0, 1) => "II",
        (0, 0) => "III",
        _ => "IV",
    };
    format!("{} {quad}", id100(lon, lat))
}

/// The 1:250 000 JOG sheet: 1.5° × 1° inside the 6° × 4° IMW cell, 1–16 row-wise from the NW.
pub(crate) fn id250(lon: f64, lat: f64) -> String {
    const IMW: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUV";
    let zone = ((lon + 180.0) / 6.0).floor() as i64 + 1;
    let band = (lat.abs() / 4.0).floor() as usize;
    let lon0 = (zone - 1) as f64 * 6.0 - 180.0;
    let col = ((lon - lon0) / 1.5 + EPS).floor() as i64;
    let row =
        if lat >= 0.0 { ((band as f64 + 1.0) * 4.0 - lat - EPS).floor() as i64 } else { (-lat - band as f64 * 4.0 + EPS).floor() as i64 };
    let letter = IMW.get(band).map_or('?', |b| char::from(*b));
    format!("{}{letter} {zone}-{}", if lat >= 0.0 { 'N' } else { 'S' }, row * 4 + col + 1)
}

type Ring = Vec<(f64, f64)>;

/// A GeoJSON geometry's polygons, each its rings.
fn polygons(geometry: &Value) -> Vec<Vec<Ring>> {
    let ring = |r: &Value| -> Ring {
        r.as_array().into_iter().flatten().filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?))).collect()
    };
    let poly = |p: &Value| -> Vec<Ring> { p.as_array().into_iter().flatten().map(ring).collect() };
    match geometry["type"].as_str() {
        Some("Polygon") => vec![poly(&geometry["coordinates"])],
        Some("MultiPolygon") => geometry["coordinates"].as_array().into_iter().flatten().map(poly).collect(),
        _ => Vec::new(),
    }
}

fn in_ring(x: f64, y: f64, ring: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (xi, yi) = ring[i];
        let (xj, yj) = ring[(i + n - 1) % n];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
    }
    inside
}

/// Whether a ring's bounding box holds a point: the cheap test before the ring's own.
fn ring_box_holds(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let (mut w, mut so, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(px, py) in ring {
        w = w.min(px);
        e = e.max(px);
        so = so.min(py);
        n = n.max(py);
    }
    x >= w && x <= e && y >= so && y <= n
}

fn in_polygons(x: f64, y: f64, polys: &[Vec<Ring>]) -> bool {
    polys
        .iter()
        .filter(|rings| rings.first().is_some_and(|o| ring_box_holds(o, x, y)))
        .any(|rings| rings.first().is_some_and(|o| in_ring(x, y, o)) && !rings.iter().skip(1).any(|h| in_ring(x, y, h)))
}

/// `khgis.sheetIndex`: the topographic sheets over Cambodia (or a box) as a polygon layer. It
/// runs on the UI thread: its work is bounded (at most 20,000 sheets, Cambodia's 296 at 1:50 000
/// in well under a second), and tells each sheet's district from the bundled boundaries.
fn sheet_index(s: &mut Session, p: &Value) -> CmdResult {
    let code = p.get("series").and_then(Value::as_str).unwrap_or("100k");
    let (dx, dy, scale, label) = series(code).ok_or("series is 250k, 100k or 50k")?;
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let country: Value = serde_json::from_str(crate::sample::CAMBODIA_COUNTRY).map_err(|e| e.to_string())?;
    let land: Vec<Vec<Ring>> = country["features"].as_array().into_iter().flatten().flat_map(|f| polygons(&f["geometry"])).collect();
    let districts: Value = serde_json::from_str(crate::sample::CAMBODIA_DISTRICTS).map_err(|e| e.to_string())?;
    let districts: Vec<(Vec<Vec<Ring>>, &Value)> =
        districts["features"].as_array().into_iter().flatten().map(|f| (polygons(&f["geometry"]), &f["properties"])).collect();
    let bbox: Option<[f64; 4]> = match p.get("bbox") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) if a.len() == 4 => {
            let v: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            if v.len() != 4 || v[0] >= v[2] || v[1] >= v[3] || v[0] < -180.0 || v[2] > 180.0 || v[1] < -80.0 || v[3] > 84.0 {
                return Err("bbox is [west, south, east, north] in degrees".into());
            }
            Some([v[0], v[1], v[2], v[3]])
        }
        Some(_) => return Err("bbox is [west, south, east, north] in degrees".into()),
    };
    let vertices: Vec<(f64, f64)> = land.iter().flatten().flatten().copied().collect();
    let extent = bbox.unwrap_or_else(|| {
        vertices.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, &(x, y)| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)])
    });
    let samples = |x: f64, y: f64| {
        (0..6).flat_map(move |i| (0..6).map(move |j| (x + dx * (f64::from(i) + 0.5) / 6.0, y + dy * (f64::from(j) + 0.5) / 6.0)))
    };
    let mut features = Vec::new();
    let (cols, rows) = (
        ((extent[2] / dx - EPS).floor() - (extent[0] / dx).floor()) as i64 + 1,
        ((extent[3] / dy - EPS).floor() - (extent[1] / dy).floor()) as i64 + 1,
    );
    if cols * rows > 20_000 {
        return Err(format!("{} sheets are too many for one index; choose a smaller box or a smaller scale", cols * rows));
    }
    for ci in 0..cols {
        for ri in 0..rows {
            let x = ((extent[0] / dx).floor() + ci as f64) * dx;
            let y = ((extent[1] / dy).floor() + ri as f64) * dy;
            // Only the sheets with Cambodian land, unless a box was given.
            if bbox.is_none()
                && !vertices.iter().any(|&(vx, vy)| vx >= x && vx < x + dx && vy >= y && vy < y + dy)
                && !samples(x, y).any(|(sx, sy)| in_polygons(sx, sy, &land))
            {
                continue;
            }
            let (cx, cy) = (x + dx / 2.0, y + dy / 2.0);
            let sheet = match code {
                "250k" => id250(cx, cy),
                "50k" => id50(cx, cy),
                _ => id100(cx, cy),
            };
            // Named after the district at its centre, else the one most of it lies in.
            let district = districts.iter().find(|(polys, _)| in_polygons(cx, cy, polys)).or_else(|| {
                districts
                    .iter()
                    .map(|d| (samples(x, y).filter(|&(sx, sy)| in_polygons(sx, sy, &d.0)).count(), d))
                    .filter(|(n, _)| *n > 0)
                    .max_by_key(|(n, _)| *n)
                    .map(|(_, d)| d)
            });
            let text = |k: &str| district.and_then(|(_, pr)| pr[k].as_str()).unwrap_or("").to_string();
            const N: usize = 24;
            let mut ring = Vec::with_capacity(4 * N + 1);
            for i in 0..N {
                ring.push([x + dx * i as f64 / N as f64, y]);
            }
            for i in 0..N {
                ring.push([x + dx, y + dy * i as f64 / N as f64]);
            }
            for i in 0..N {
                ring.push([x + dx - dx * i as f64 / N as f64, y + dy]);
            }
            for i in 0..N {
                ring.push([x, y + dy - dy * i as f64 / N as f64]);
            }
            ring.push([x, y]);
            features.push(json!({
                "type": "Feature",
                "properties": {"sheet": sheet, "name": text("name"), "name_km": text("name_km"), "province": text("province"), "province_km": text("province_km"),
                    "series": label, "scale": scale, "west": x, "south": y, "east": x + dx, "north": y + dy},
                "geometry": {"type": "Polygon", "coordinates": [ring]},
            }));
        }
    }
    if features.is_empty() {
        return Err("no sheet covers the area".into());
    }
    let n = features.len();
    let name = if khmer { format!("ផ្ទាំងផែនទី {label}") } else { format!("Sheet index {label}") };
    if s.map().layer_by_name(&name).is_some() {
        let _ = s.run("layer.remove", &json!({"layer": name}));
    }
    let fc = json!({"type": "FeatureCollection", "features": features});
    s.run("layer.addDataText", &json!({"fileName": "sheet_index.geojson", "text": fc.to_string(), "name": name}))?;
    let _ = s.run("layer.noFill", &json!({"layer": name}));
    let _ = s.run("layer.outline", &json!({"layer": name, "color": "#C2185B", "width": 1.2}));
    let _ = s.run("labels.field", &json!({"layer": name, "field": "sheet"}));
    let _ = s.run("labels.enable", &json!({"layer": name, "on": true}));
    let _ = s.run("labels.style", &json!({"layer": name, "color": "#C2185B", "size": 9, "bold": true, "halo": true}));
    Ok(json!({"layer": name, "sheets": n, "series": label}))
}

// ------------------------------------------------------------- geology poster
/// The Gulf of Thailand's panel on the plugin's sheets (lon, lat): from the Thai coast at Trat to
/// Hà Tiên, below the country, which covers it where they meet.
const SEA_PANEL: [(f64, f64); 5] = [(102.22, 12.2), (104.6, 12.2), (104.6, 10.1), (102.22, 10.1), (102.22, 12.2)];

/// A sheet style of the Geology Poster, after classic relief-shaded geologic maps.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetPreset {
    /// The panels' white, the border's ink, the body text's ink, the graticule's colour, and the
    /// sea's and neighbouring countries' names' inks; the raised model's wall.
    pub(crate) panel: &'static str,
    pub(crate) frame: &'static str,
    pub(crate) ink: &'static str,
    pub(crate) grat: &'static str,
    pub(crate) sea_ink: &'static str,
    pub(crate) land_ink: &'static str,
    pub(crate) wall: &'static str,
    /// The line round the raised country and the sea panel, and its width in points; the sea
    /// panel's colour; the legend's form: "table" (the 1977 table of ages by rock family) or
    /// "column" (numbered units down the side, grouped by era, as the British sheet's).
    pub(crate) edge: &'static str,
    pub(crate) edge_width: f64,
    pub(crate) sea: &'static str,
    pub(crate) legend: &'static str,
    /// The sheet's border: "line", "ticks" (degree ticks) or "zebra" (graduated band).
    pub(crate) neatline: &'static str,
    pub(crate) paper: &'static str,
    pub(crate) title_ink: &'static str,
    pub(crate) rule: &'static str,
    /// layout.publication's arrangement.
    pub(crate) layout_style: &'static str,
    /// The frame grid's style and colour, over the default graticule.
    pub(crate) grid: Option<(&'static str, &'static str)>,
    /// The relief's vertical exaggeration, how dark its cast shadows are and how much it shows.
    z: f64,
    shadow: f64,
    relief_opacity: f64,
    /// How much the sky's share darkens valleys (0 to 1), and the raised model's shadow in points.
    valleys: f64,
    cast: f64,
    /// How much the geology's colours are aged toward sepia (0 to 100); a sheet aged has aged paper.
    pub(crate) aged: f64,
    /// Whether the units carry their rocks' symbols over their colours (crosses on granite, v's
    /// on volcanics, dots on sand…) unless asked otherwise.
    patterns: bool,
    /// The sun's direction and height, in degrees: a low sun draws long shadows.
    sun: (f64, f64),
    /// Whether the map floats over the sheet, a soft shadow under it to the south-east.
    pub(crate) float: bool,
    /// The water's colour, over the style's, where the units name water.
    water: Option<&'static str>,
}

/// california (1977 Geologic Map of California), british (1969 Geological Map of the British
/// Islands) or vintage (an old atlas sheet), as Sarath's Geo Relief Poster plugin draws them.
pub(crate) fn sheet_preset(name: &str) -> Option<SheetPreset> {
    Some(match name {
        "california" => SheetPreset {
            edge: "#2B2622",
            edge_width: 0.45,
            sea: "#E6EEF6",
            legend: "table",
            panel: "#FFFFFF",
            frame: "#4A423A",
            ink: "#2B2622",
            grat: "#D9D3C7",
            sea_ink: "#5D7F93",
            land_ink: "#978B7A",
            wall: "#B7AFA2",
            neatline: "line",
            paper: "#FDFCF8",
            title_ink: "#4A423A",
            rule: "#5A5048",
            layout_style: "classic",
            grid: None,
            z: 6.0,
            shadow: 0.5,
            relief_opacity: 0.85,
            valleys: 0.55,
            cast: 4.0,
            aged: 0.0,
            patterns: false,
            sun: (315.0, 40.0),
            float: false,
            water: None,
        },
        "british" => SheetPreset {
            edge: "#1E1C1A",
            edge_width: 0.5,
            sea: "#E9EFF4",
            legend: "column",
            panel: "#FBFBFA",
            frame: "#5D5953",
            ink: "#2B2A28",
            grat: "#D2D0CB",
            sea_ink: "#6C6A66",
            land_ink: "#8D8A85",
            wall: "#9F9B94",
            neatline: "ticks",
            paper: "#ECEBE8",
            title_ink: "#5D5953",
            rule: "#55514B",
            layout_style: "classic",
            grid: Some(("ticks", "#55514B")),
            z: 9.0,
            shadow: 0.7,
            relief_opacity: 0.9,
            valleys: 0.75,
            cast: 11.0,
            aged: 0.0,
            patterns: false,
            sun: (315.0, 40.0),
            float: false,
            water: None,
        },
        "vintage" => SheetPreset {
            edge: "#3B2D1D",
            edge_width: 0.45,
            sea: "#DCE4DA",
            legend: "table",
            panel: "#F8F0D8",
            frame: "#8C6A3C",
            ink: "#3B2D1D",
            grat: "#CDB98D",
            sea_ink: "#3F78A8",
            land_ink: "#8A7354",
            wall: "#B6A172",
            neatline: "zebra",
            paper: "#EFE4C2",
            title_ink: "#8A6634",
            rule: "#8C6A3C",
            layout_style: "editorial",
            grid: Some(("linesAndTicks", "#CDB98D")),
            z: 7.0,
            shadow: 0.55,
            relief_opacity: 0.8,
            valleys: 0.6,
            cast: 7.5,
            aged: 22.0,
            patterns: false,
            sun: (315.0, 40.0),
            float: false,
            water: None,
        },
        // After the Geological Map of Chersky National Park (2025, CC0): warm grey-cream paper,
        // soft deep relief multiplied through the colours so shadows run dark in each unit's own
        // hue, the rocks' symbols over them and crosses for the graticule.
        "chersky" => SheetPreset {
            edge: "#3A3530",
            edge_width: 0.45,
            sea: "#D5E1E8",
            legend: "column",
            panel: "#ECE8DC",
            frame: "#3A3530",
            ink: "#2E2A26",
            grat: "#3A3530",
            sea_ink: "#4F6F86",
            land_ink: "#8A8276",
            wall: "#B8B0A2",
            neatline: "crosses",
            paper: "#E7E3D7",
            title_ink: "#2E2A26",
            rule: "#4A443D",
            layout_style: "classic",
            grid: Some(("crosses", "#3A3530")),
            z: 5.0,
            shadow: 0.35,
            relief_opacity: 1.0,
            valleys: 0.85,
            cast: 5.0,
            aged: 0.0,
            patterns: true,
            sun: (315.0, 40.0),
            float: false,
            water: None,
        },
        // After Eric Marshall's Geologic Map of the Barton Creek Greenbelt (2021, CC0), a mock
        // USGS geologic quadrangle: a low evening sun's long shadows over pale washed colours, the
        // water deep teal, black ink and degree ticks, and the map floating over the sheet.
        "usgs" => SheetPreset {
            edge: "#1B1B1B",
            edge_width: 0.4,
            sea: "#CFE0E6",
            legend: "column",
            panel: "#EEECE6",
            frame: "#111111",
            ink: "#111111",
            grat: "#111111",
            sea_ink: "#2D6F8E",
            land_ink: "#555555",
            wall: "#C9C3B6",
            neatline: "ticks",
            paper: "#E6E4DE",
            title_ink: "#111111",
            rule: "#111111",
            layout_style: "classic",
            grid: Some(("ticks", "#111111")),
            z: 9.0,
            shadow: 0.75,
            relief_opacity: 1.0,
            valleys: 0.5,
            cast: 7.0,
            aged: -55.0,
            patterns: false,
            sun: (300.0, 22.0),
            float: true,
            water: Some("#2F93AE"),
        },
        _ => return None,
    })
}

/// The symbol a rock is drawn with over its unit's colour, as geological maps mark them: crosses
/// on granite and other intrusives, v's on volcanics, dots on sand and alluvium, open rings on
/// gravel, till and conglomerate, a brick grid on limestone, level lines on lake and swamp
/// deposits, dashes on shale, slanting lines on metamorphic rocks, red stripes on hornfels.
/// `None` for a unit with no rock to read (water) or none known. A `fills` entry of
/// `layer.fillLayers`, in an ink that lets the colour through.
pub(crate) fn lithology_fill(unit: &str) -> Option<Value> {
    let u = unit.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| u.contains(w));
    let ink = "#2B262273";
    let chars = |c: &str, size: f64, spacing: [f64; 2]| json!({"pattern": "dots", "char": c, "color": ink, "size": size, "spacing": spacing, "displacement": [spacing[0] / 2.0, 0]});
    if any(&["water", "lake", "reservoir"]) && !any(&["deposit", "lacustrine"]) {
        return None;
    }
    Some(if any(&["hornfels", "contact"]) {
        json!({"pattern": "hatch", "color": "#C0392B99", "angle": 45, "spacing": 5, "width": 1.6})
    } else if any(&["granit", "granodiorit", "diorit", "gabbro", "dolerit", "syenit", "tonalit", "intrusi", "plutonic", "monzonit"]) {
        chars("+", 7.0, [16.0, 14.0])
    } else if any(&["basalt", "andesit", "rhyolit", "dacit", "dactit", "volcan", "tuff", "trachyt", "ignimbrit", "lava"]) {
        chars("v", 7.0, [14.0, 12.0])
    } else if any(&["till", "moraine", "glacial", "conglomerat", "gravel", "boulder", "pebble", "breccia"]) {
        json!({"pattern": "dots", "marker": "circle", "color": "#00000000", "outline": "#2B262299", "outlineWidth": 0.8, "size": 4.5, "spacing": [14, 12], "displacement": [7, 0]})
    } else if any(&["limestone", "dolomit", "marble", "cipolin", "carbonat"]) {
        json!({"pattern": "hatch", "color": ink, "angle": 0, "spacing": 7, "width": 0.5})
    } else if any(&["lacustrin", "swamp", "marsh", "peat", "wet season", "flood"]) {
        json!({"pattern": "hatch", "color": "#2B26224D", "angle": 0, "spacing": 4, "width": 0.4})
    } else if any(&["gneiss", "schist", "amphibolit", "quartzit", "precambrian", "metamorph", "phyllit", "slate"]) {
        json!({"pattern": "hatch", "color": "#2B262259", "angle": 60, "spacing": 6, "width": 0.5})
    } else if any(&["alluvi", "sand", "fluvi", "outwash", "terrace", "red terrane"]) {
        let fine = any(&["alluvi", "fluvi", "outwash"]);
        json!({"pattern": "dots", "marker": "circle", "color": "#2B26228C", "size": if fine { 1.0 } else { 1.4 }, "spacing": if fine { [6, 5] } else { [8, 7] }, "displacement": if fine { [3, 0] } else { [4, 0] }})
    } else if any(&["shale", "mudstone", "siltstone", "clay", "argillit"]) {
        chars("–", 6.0, [12.0, 8.0])
    } else {
        return None;
    })
}

/// An aged-paper texture (the vintage sheet's), `w` × `h` pixels as a PNG: the paper colour
/// mottled by two scales of smooth noise, a little browner and darker toward the edges.
pub(crate) fn paper_png(base: &str, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let (br, bg, bb) = hex_rgb(base);
    let mut pm = tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("the paper's picture couldn't be made")?;
    // Value noise: a seeded grid of random numbers, smoothly interpolated.
    let grid = |cells: usize, seed: u64| -> Vec<f64> {
        let mut x = seed;
        (0..(cells + 2) * (cells + 2))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % 10_000) as f64 / 5_000.0 - 1.0
            })
            .collect()
    };
    let noise = |g: &[f64], cells: usize, u: f64, v: f64| -> f64 {
        let (fx, fy) = (u * cells as f64, v * cells as f64);
        let (ix, iy) = (fx.floor() as usize, fy.floor() as usize);
        let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let at = |c: usize, r: usize| g.get(r.min(cells + 1) * (cells + 2) + c.min(cells + 1)).copied().unwrap_or(0.0);
        let top = at(ix, iy) * (1.0 - sx) + at(ix + 1, iy) * sx;
        let bottom = at(ix, iy + 1) * (1.0 - sx) + at(ix + 1, iy + 1) * sx;
        top * (1.0 - sy) + bottom * sy
    };
    let (coarse, fine) = (grid(6, 0x9E37_79B9_7F4A_7C15), grid(18, 0xD1B5_4A32_D192_ED03));
    let (wf, hf) = (f64::from(w.max(1)), f64::from(h.max(1)));
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i % w.max(1) as usize) as f64 / wf, (i / w.max(1) as usize) as f64 / hf);
        let m = noise(&coarse, 6, x, y) * 0.6 + noise(&fine, 18, x, y) * 0.4;
        let e = 1.0 - ((x.min(1.0 - x) / 0.18).min(y.min(1.0 - y) / 0.18)).clamp(0.0, 1.0);
        let e = e * e * (3.0 - 2.0 * e);
        let light = 1.0 + 0.035 * m - 0.07 * e;
        let c = |v: f64, brown: f64| ((v * light - brown * e).clamp(0.0, 1.0) * 255.0).round() as u8;
        *px = tiny_skia::PremultipliedColorU8::from_rgba(c(br, 0.0), c(bg, 0.02), c(bb, 0.06), 255).ok_or("the paper's colour")?;
    }
    pm.encode_png().map_err(|e| e.to_string())
}

/// A legend chip as the plugin draws it: a little block of the unit's colour shaded as relief
/// (seeded by the colour, so each unit's looks its own), lit from the north-west, with a bevelled
/// edge; `w` × `h` pixels as a PNG.
pub(crate) fn chip_png(colour: &str, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let (br, bg, bb) = hex_rgb(colour);
    let (w, h) = (w.max(4), h.max(4));
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("the chip's picture couldn't be made")?;
    let seed = colour.bytes().fold(0x9E37_79B9_7F4A_7C15_u64, |a, b| (a ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)) | 1;
    let grid = |cells: usize, seed: u64| -> Vec<f64> {
        let mut x = seed;
        (0..(cells + 2) * (cells + 2))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % 10_000) as f64 / 10_000.0
            })
            .collect()
    };
    let noise = |g: &[f64], cells: usize, u: f64, v: f64| -> f64 {
        let (fx, fy) = (u * cells as f64, v * cells as f64);
        let (ix, iy) = (fx.floor().max(0.0) as usize, fy.floor().max(0.0) as usize);
        let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let at = |c: usize, r: usize| g.get(r.min(cells + 1) * (cells + 2) + c.min(cells + 1)).copied().unwrap_or(0.0);
        let top = at(ix, iy) * (1.0 - sx) + at(ix + 1, iy) * sx;
        let bottom = at(ix, iy + 1) * (1.0 - sx) + at(ix + 1, iy + 1) * sx;
        top * (1.0 - sy) + bottom * sy
    };
    let (a, b, c) = (grid(3, seed), grid(7, seed.rotate_left(17)), grid(16, seed.rotate_left(31)));
    let (wf, hf) = (f64::from(w), f64::from(h));
    let height = |x: f64, y: f64| noise(&a, 3, x, y) * 0.55 + noise(&b, 7, x, y) * 0.3 + noise(&c, 16, x, y) * 0.15;
    let bevel = 2.0_f64.max(wf / 30.0);
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (ix, iy) = ((i % w as usize) as f64, (i / w as usize) as f64);
        let (x, y) = (ix / wf, iy / hf);
        // Lambert shading of the height field, lit from the north-west, 45° up.
        let d = 1.0 / wf;
        let (dx, dy) = ((height(x + d, y) - height(x - d, y)) * 14.0, (height(x, y + d) - height(x, y - d)) * 14.0);
        let (nx, ny, nz) = (-dx, -dy, 1.0);
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        let lambert = ((-nx - ny) * 0.5 + nz * 0.707) / len;
        let mut light = 0.62 + 0.5 * lambert;
        // The bevel: the top and left edges catch the light, the bottom and right fall away.
        if ix < bevel || iy < bevel {
            light += 0.18;
        } else if ix >= wf - bevel || iy >= hf - bevel {
            light -= 0.22;
        }
        let ch = |v: f64| ((v * light).clamp(0.0, 1.0) * 255.0).round() as u8;
        *px = tiny_skia::PremultipliedColorU8::from_rgba(ch(br), ch(bg), ch(bb), 255).ok_or("the chip's colour")?;
    }
    pm.encode_png().map_err(|e| e.to_string())
}

fn is_dem_name(name: &str) -> bool {
    has(&norm(name), &["dem", "srtm", "elev", "copernicus", "terrain", "height", "alos", "aster", "dtm", "dsm", "glo"])
}

/// `khgis.geologyPoster`: the geology over shaded relief on a poster sheet.
fn geology_poster(s: &mut Session, p: &Value) -> CmdResult {
    let style = p.get("style").and_then(Value::as_str).unwrap_or("california");
    let preset = sheet_preset(style).ok_or_else(|| format!("style is california, british, vintage, chersky or usgs, not '{style}'"))?;
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    // The geology: the layer named, else the first polygon layer of geologic units.
    let geo = match p.get("geology").filter(|v| !v.is_null()) {
        Some(_) => s.layer_id(&json!({"layer": p["geology"]}))?,
        None => {
            let candidates: Vec<(u32, String)> = s
                .map()
                .layers
                .iter()
                .filter(|l| !l.is_raster() && !l.graphics && l.geometry_type() == GeometryType::Polygon)
                .map(|l| (l.id, l.name.clone()))
                .collect();
            let mut found = None;
            for (id, name) in candidates {
                let f = facts(s, id)?;
                let named = has(&norm(&name), &["geolog", "litholog", "lithology", "rock unit", "^geo"]);
                if named || f.fields.iter().any(|(_, numeric, v)| !numeric && v.len() >= 2 && geology_hits(v) * 10 >= v.len() * 4) {
                    found = Some(id);
                    break;
                }
            }
            match found {
                Some(id) => id,
                // None loaded: Cambodia's, built in.
                None => {
                    let out = add_geology(s, &json!({"lang": if khmer { "km" } else { "en" }}))?;
                    let name = out["layer"].as_str().unwrap_or_default().to_string();
                    s.map().layer_by_name(&name).map(|l| l.id).ok_or("the built-in geology didn't load")?
                }
            }
        }
    };
    if s.map().layer(geo).is_none_or(|l| l.is_raster() || l.geometry_type() != GeometryType::Polygon) {
        return Err("the geology is a polygon layer of geologic units".into());
    }
    let f = facts(s, geo)?;
    let field = p.get("field").and_then(Value::as_str);
    let (field, units, unit_colours) = style_geology(s, geo, &f, field, preset.aged, "", khmer)?
        .ok_or("no field of the geology names geologic units (ages such as Quaternary or Jurassic, rocks such as granite or basalt); give the unit field")?;
    // The style's water over the colour the units gave it.
    if let Some(water) = preset.water {
        for u in units.iter().filter(|u| {
            let l = u.to_lowercase();
            l == "water" || l.contains("reservoir") || l.contains("lake")
        }) {
            let _ = s.run("layer.classStyle", &json!({"layer": geo, "value": u, "color": water}));
        }
    }
    // Each rock's symbol over its colour: the fill the class's own, the symbol on it.
    let mut patterned = 0usize;
    if super::b(p, "patterns").unwrap_or(preset.patterns) {
        for u in &units {
            if let Some(fill) = lithology_fill(u) {
                s.run("layer.fillLayers", &json!({"layer": geo, "value": u, "fills": [{"color": null}, fill]}))?;
                patterned += 1;
            }
        }
    }
    // The relief: the DEM named, else the first raster that reads as one.
    let dem = match p.get("dem").filter(|v| !v.is_null()) {
        Some(d) => Some(s.layer_id(&json!({"layer": d}))?),
        None => s
            .map()
            .layers
            .iter()
            .filter(|l| l.is_raster() && l.raster.as_ref().is_some_and(|r| r.data.as_ref().is_none_or(|d| d.bands.len() == 1)))
            .find(|l| is_dem_name(&l.name))
            .map(|l| l.id),
    };
    let z = super::f(p, "zFactor").map_or(preset.z, |v| v.clamp(1.0, 30.0));
    let mut relief = None;
    match dem {
        Some(d) => {
            s.run(
                "raster.symbology",
                // The sky's share darkens valleys and gorges: the carved look of hand-shaded sheets.
                &json!({"layer": d, "type": "shadedRelief", "grey": true, "balanced": true, "zFactor": z, "azimuth": preset.sun.0, "altitude": preset.sun.1, "shadow": preset.shadow, "sky": preset.valleys}),
            )?;
            s.run("layer.blend", &json!({"layer": d, "mode": "multiply"}))?;
            s.run("layer.transparency", &json!({"layer": d, "value": ((1.0 - preset.relief_opacity) * 100.0).round()}))?;
            // The relief over the geology, both on top.
            s.run("layer.move", &json!({"layer": d, "to": 0}))?;
            s.run("layer.move", &json!({"layer": geo, "to": 1}))?;
            relief = s.map().layer(d).map(|l| l.name.clone());
        }
        None => {
            s.run("layer.move", &json!({"layer": geo, "to": 0}))?;
            s.notify(
                "Geology Poster: no elevation model, so no relief: add one (LEE RS Lab › Copernicus DEM, or a DEM file) and run it again"
                    .to_string(),
                false,
            );
        }
    }
    // The relief only over the geology, as the plugin clips it to the country.
    if let (Some(d), Some(g)) = (dem, s.map().layer(geo).map(|l| l.name.clone())) {
        let _ = s.run("layer.mask", &json!({"layer": d, "mask": g}));
    }
    // The raised model, as the plugin's sheets draw it. On Cambodia's geology: the country under
    // the geology, a dark line round it and a long soft shadow cast to the south-east; the Gulf of
    // Thailand as a pale sea panel raised the same way. Elsewhere the geology casts the shadow.
    let extent = s.map().layer(geo).map(rustgis_map::Layer::extent).unwrap_or(rustgis_geom::Extent::EMPTY);
    let cambodia = (102.0..108.0).contains(&extent.center().x) && (10.0..15.0).contains(&extent.center().y) && extent.width() > 4.0;
    let plinth = if khmer { "ផ្ទាំងគំរូ" } else { "Plinth" };
    let sea = if khmer { "ឈូងសមុទ្រថៃ" } else { "Gulf of Thailand" };
    let shadow = json!({"color": "#2B26226B", "offsetX": preset.cast, "offsetY": preset.cast, "blur": preset.cast * 1.6});
    let _ = s.run("layer.shadow", &json!({"layer": geo, "on": false}));
    if cambodia && super::b(p, "plinth").unwrap_or(true) {
        if s.map().layer_by_name(plinth).is_none() {
            s.run("layer.addDataText", &json!({"fileName": "plinth.geojson", "text": crate::sample::CAMBODIA_PROVINCES, "name": plinth}))?;
        }
        // Filled in the wall's colour under the geology; only the outer half of its line shows.
        s.run("layer.color", &json!({"layer": plinth, "color": preset.wall}))?;
        let _ = s.run("layer.outline", &json!({"layer": plinth, "color": preset.edge, "width": preset.edge_width * 2.0, "join": "round"}));
        let mut q = shadow.clone();
        q["layer"] = json!(plinth);
        s.run("layer.shadow", &q)?;
        if s.map().layer_by_name(sea).is_none() {
            let text = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {"name": "Gulf of Thailand", "name_km": "ឈូងសមុទ្រថៃ"},
                "geometry": {"type": "Polygon", "coordinates": [SEA_PANEL.iter().map(|(x, y)| [*x, *y]).collect::<Vec<_>>()]}}]});
            s.run("layer.addDataText", &json!({"fileName": "gulf.geojson", "text": text.to_string(), "name": sea}))?;
        }
        s.run("layer.color", &json!({"layer": sea, "color": preset.sea}))?;
        let _ = s.run("layer.outline", &json!({"layer": sea, "color": preset.edge, "width": preset.edge_width, "join": "miter"}));
        let mut q = shadow.clone();
        q["layer"] = json!(sea);
        s.run("layer.shadow", &q)?;
        // The geology on top, then the plinth, then the sea under them.
        for name in [plinth, sea] {
            if let (Some(i), Some(id)) = (s.map().layer_index(geo), s.map().layer_by_name(name).map(|l| l.id)) {
                let below = s.map().layer_index(id).is_some_and(|j| j < i);
                let at =
                    if name == plinth { i } else { s.map().layer_by_name(plinth).and_then(|l| s.map().layer_index(l.id)).unwrap_or(i) };
                s.run("layer.move", &json!({"layer": id, "to": if below { at } else { at + 1 }}))?;
            }
        }
    } else {
        let mut q = shadow.clone();
        q["layer"] = json!(geo);
        s.run("layer.shadow", &q)?;
    }
    // The layers in the sheet's order whatever was on the map before: the relief, the geology,
    // the plinth and the sea panel on top, in that order, the panel hidden (the geology draws the
    // Gulf; the panel is there to show where wanted).
    let order: Vec<_> = [dem, Some(geo), s.map().layer_by_name(plinth).map(|l| l.id), s.map().layer_by_name(sea).map(|l| l.id)]
        .into_iter()
        .flatten()
        .collect();
    for (to, id) in order.iter().enumerate() {
        s.run("layer.move", &json!({"layer": id, "to": to}))?;
    }
    if let Some(id) = s.map().layer_by_name(sea).map(|l| l.id) {
        s.run("layer.visibility", &json!({"layer": id, "visible": false}))?;
    }
    s.active_layer = Some(geo);
    s.run("layer.zoomTo", &json!({"layer": geo}))?;
    let mut layout = Value::Null;
    if super::b(p, "layout").unwrap_or(true) {
        let area = super::khgis::area_name(s, khmer);
        let extent = s.map().layer(geo).map(rustgis_map::Layer::extent).ok_or("the geology isn't on the map")?;
        // The built-in geology, or any that covers the country, is Cambodia's.
        let country =
            area.as_deref().is_none_or(|a| a.contains("Cambodia") || a.contains("កម្ពុជា")) || (extent.width() > 4.0 && extent.height() > 3.0);
        let given = |key: &str| p.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        let (title_km, title_en) = match (given("title"), country) {
            (Some(t), _) if khmer => (t, given("subtitle").unwrap_or_default()),
            (Some(t), _) => (given("subtitle").unwrap_or_default(), t),
            (None, true) => ("ផែនទីភូគព្ភសាស្ត្រកម្ពុជា".to_string(), "Geologic Map of Cambodia".to_string()),
            (None, false) => match &area {
                Some(a) => (format!("ផែនទីភូគព្ភសាស្ត្រ {a}"), format!("Geologic Map of {}", a.trim_start_matches("Kingdom of "))),
                None => ("ផែនទីភូគព្ភសាស្ត្រ".to_string(), "Geologic Map".to_string()),
            },
        };
        let builtin = s.map().layer(geo).is_some_and(|l| l.name.contains("2006"));
        let mut credits = if builtin || country {
            "ភូគព្ភសាស្ត្រ៖ Geology of Cambodia (2006), Save Cambodia's Wildlife / Open Development Cambodia, CC BY-SA 4.0.\nGeology: Geology of Cambodia (2006), Save Cambodia's Wildlife via Open Development Cambodia, CC BY-SA 4.0.".to_string()
        } else {
            format!("Geology: {}", s.map().layer(geo).map(|l| l.name.clone()).unwrap_or_default())
        };
        if let Some(r) = &relief {
            credits.push_str(&format!("\nRelief: {r} (shaded relief ×{z}, multiply)."));
        }
        let org: Vec<(String, String)> = match p.get("org").and_then(Value::as_array) {
            Some(lines) => lines
                .iter()
                .filter_map(|l| {
                    let km = l.get(0).and_then(Value::as_str)?;
                    Some((km.to_string(), l.get(1).and_then(Value::as_str).unwrap_or_default().to_string()))
                })
                .collect(),
            None => super::poster::DEFAULT_ORG.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect(),
        };
        let page = match p.get("page").and_then(Value::as_str).unwrap_or("a1") {
            "a0" => "a0",
            "a2" => "a2",
            "a3" => "a3",
            "a1" => "a1",
            other => return Err(format!("page is a0, a1, a2 or a3, not '{other}'")),
        };
        let sheet = super::poster::Sheet {
            title_km,
            title_en,
            author: given("author"),
            org,
            credits,
            page,
            z,
            relief: relief.is_some(),
            labels: country && super::b(p, "labels").unwrap_or(true),
        };
        let colours: Vec<super::poster::Unit> = units.iter().zip(&unit_colours).map(|(u, c)| super::poster::Unit::of(u, c)).collect();
        // A sheet on paper: no basemap under it, the map's ground the sheet's paper.
        let _ = s.run("map.basemap", &json!({"name": "blank", "color": preset.paper}));
        let tiles = s.map().tiles.len();
        for i in 0..tiles {
            let _ = s.run("map.setTiles", &json!({"index": i, "visible": false}));
        }
        layout = json!(super::poster::build(s, extent, &colours, preset, &sheet)?);
        // The province atlas: a page a province, the frame following each.
        if super::b(p, "atlas").unwrap_or(false)
            && let Some(name) = layout.as_str().map(str::to_string)
        {
            let provinces = if khmer { "ខេត្ត" } else { "Provinces" }.to_string();
            if s.map().layer_by_name(&provinces).is_none() {
                s.run(
                    "layer.addDataText",
                    &json!({"fileName": "provinces.geojson", "text": crate::sample::CAMBODIA_PROVINCES, "name": provinces}),
                )?;
                let _ = s.run("layer.noFill", &json!({"layer": provinces}));
                let _ = s.run("layer.outline", &json!({"layer": provinces, "color": preset.rule, "width": 0.6}));
            }
            s.run(
                "layout.series",
                &json!({"layout": name, "layer": provinces, "nameField": if khmer { "name_km" } else { "name" }, "margin": 0.08}),
            )?;
        }
    }
    let name = s.map().layer(geo).map(|l| l.name.clone());
    Ok(
        json!({"geology": name, "field": field, "units": units, "patterned": patterned, "relief": relief, "style": style, "layout": layout, "timeScale": time_scale(&units, khmer)}),
    )
}

/// `khgis.geology`: Geology of Cambodia (2006), built in, as a polygon layer.
fn add_geology(s: &mut Session, p: &Value) -> CmdResult {
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let text = crate::sample::cambodia_geology();
    if text.is_empty() {
        return Err(rustgis_data::bundled::not_ready(rustgis_data::bundled::Bundle::CambodiaGeology)
            .unwrap_or_else(|| "the built-in geology couldn't be unpacked".into()));
    }
    let name = if khmer { "ភូគព្ភសាស្ត្រកម្ពុជា ២០០៦" } else { "Geology of Cambodia 2006" };
    if s.map().layer_by_name(name).is_some() {
        return Ok(json!({"layer": name, "added": false}));
    }
    s.run("layer.addDataText", &json!({"fileName": "geology_2006.geojson", "text": text, "name": name}))?;
    if let Some(id) = s.map().layer_by_name(name).map(|l| l.id) {
        let f = facts(s, id)?;
        let _ = style_geology(s, id, &f, Some("name"), 0.0, "", khmer)?;
    }
    Ok(
        json!({"layer": name, "added": true, "source": "Geology of Cambodia (2006), Save Cambodia's Wildlife, Atlas of Cambodia; Open Development Cambodia"}),
    )
}

/// The most cells a spot-height run reads: it runs on the UI thread, one pass over the grid.
const SPOT_MOST: usize = 16_000_000;

/// `raster.spotHeights`: hill tops of an elevation model as points, Sat2Topo's spot heights.
/// Runs here, not in the background: one pass over the grid, refused past 16 million cells.
fn spot_heights(s: &mut Session, p: &Value) -> CmdResult {
    let r = super::imagery::raster(s, p)?;
    r.require_coordinates()?;
    let (w, h) = (r.width as usize, r.height as usize);
    if w.saturating_mul(h) > SPOT_MOST {
        return Err(format!("{} has {} cells; spot heights are found among {SPOT_MOST} at most: resample it first", r.name, w * h));
    }
    let data = r.bands.first().map(|b| b.data.as_slice()).ok_or("the raster has no band")?;
    let nodata = r.nodata;
    let valid = |v: f32| v.is_finite() && v > -1e30 && nodata.is_none_or(|n| (f64::from(v) - n).abs() > 1e-6);
    // The window a top must be the highest of, in cells (default about 1 km on a 30 m grid).
    let radius = super::uint(p, "radius").map_or(16, |v| v.clamp(2, 200)) as usize;
    let prominence = super::f(p, "rise").unwrap_or(20.0).max(0.0);
    let most = super::uint(p, "most").map_or(200, |v| v.clamp(1, 5000)) as usize;
    let at = |c: usize, r: usize| data.get(r * w + c).copied().unwrap_or(f32::NAN);
    let mut tops: Vec<(f32, usize, usize)> = Vec::new();
    for row in radius..h.saturating_sub(radius) {
        for col in radius..w.saturating_sub(radius) {
            let v = at(col, row);
            if !valid(v) {
                continue;
            }
            // The highest of its window, rising above the window's lowest edge cell by `rise`.
            let mut top = true;
            let mut low = f32::MAX;
            'win: for rr in row - radius..=row + radius {
                for cc in col - radius..=col + radius {
                    let x = at(cc, rr);
                    if !valid(x) {
                        continue;
                    }
                    if x > v || (x.total_cmp(&v).is_eq() && (rr, cc) < (row, col)) {
                        top = false;
                        break 'win;
                    }
                    if rr == row - radius || rr == row + radius || cc == col - radius || cc == col + radius {
                        low = low.min(x);
                    }
                }
            }
            if top && f64::from(v - low) >= prominence {
                tops.push((v, col, row));
            }
        }
        if rustgis_analysis::control::stop_requested() {
            return Err(rustgis_analysis::control::CANCELLED.to_string());
        }
    }
    if tops.is_empty() {
        return Err(format!("{} has no hill top rising {prominence} above its surroundings", r.name));
    }
    tops.sort_by(|a, b| b.0.total_cmp(&a.0));
    let found = tops.len();
    tops.truncate(most);
    if found > most {
        s.notify(format!("Spot heights: the highest {most} of {found} hill tops kept"), false);
    }
    let tr = r.transformer();
    let features: Vec<Value> = tops
        .iter()
        .filter_map(|(v, c, rr)| {
            let ll = tr.to_lonlat(r.transform.to_world(*c as f64 + 0.5, *rr as f64 + 0.5))?;
            Some(json!({"type": "Feature", "properties": {"elev": (f64::from(*v) * 10.0).round() / 10.0}, "geometry": {"type": "Point", "coordinates": [(ll.x * 1e7).round() / 1e7, (ll.y * 1e7).round() / 1e7]}}))
        })
        .collect();
    let n = features.len();
    let layer = super::imagery::name(p, format!("{} spot heights", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["points"] = json!(n);
    Ok(out)
}

// ------------------------------------------------------------------- contours
/// The most cells a contour run reads: it runs on the UI thread, one pass a level.
const CONTOUR_MOST: usize = 16_000_000;

/// A round contour interval giving about `levels` lines over `range`: 1, 2, 2.5 or 5 × 10ⁿ.
pub(crate) fn nice_interval(range: f64, levels: f64) -> f64 {
    if !(range.is_finite() && range > 0.0) {
        return 1.0;
    }
    let raw = range / levels.max(1.0);
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * p).find(|v| *v >= raw).unwrap_or(10.0 * p)
}

/// The contour lines of a grid at `level` (marching squares through the cell centres, saddles
/// settled by the cell's mean), joined into lines, in pixel coordinates.
pub(crate) fn contour_lines(data: &[f32], w: usize, h: usize, valid: &dyn Fn(f32) -> bool, level: f64) -> Vec<Vec<(f64, f64)>> {
    use std::collections::HashMap;
    let at = |c: usize, r: usize| data.get(r * w + c).copied().unwrap_or(f32::NAN);
    // An edge between two cell centres: 0 across (c,r)-(c+1,r), 1 down (c,r)-(c,r+1).
    type Edge = (u8, usize, usize);
    let point = |e: Edge| -> (f64, f64) {
        let (c, r) = (e.1, e.2);
        let (a, b) = if e.0 == 0 { (at(c, r), at(c + 1, r)) } else { (at(c, r), at(c, r + 1)) };
        let t = if (f64::from(b) - f64::from(a)).abs() < 1e-12 {
            0.5
        } else {
            ((level - f64::from(a)) / (f64::from(b) - f64::from(a))).clamp(0.0, 1.0)
        };
        if e.0 == 0 { (c as f64 + 0.5 + t, r as f64 + 0.5) } else { (c as f64 + 0.5, r as f64 + 0.5 + t) }
    };
    let mut segs: Vec<(Edge, Edge)> = Vec::new();
    for r in 0..h.saturating_sub(1) {
        for c in 0..w.saturating_sub(1) {
            let (tl, tr, br, bl) = (at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1));
            if ![tl, tr, br, bl].iter().all(|v| valid(*v)) {
                continue;
            }
            let above = |v: f32| f64::from(v) >= level;
            let case = usize::from(above(tl)) << 3 | usize::from(above(tr)) << 2 | usize::from(above(br)) << 1 | usize::from(above(bl));
            let (top, right, bottom, left): (Edge, Edge, Edge, Edge) = ((0, c, r), (1, c + 1, r), (0, c, r + 1), (1, c, r));
            let centre_above = (f64::from(tl) + f64::from(tr) + f64::from(br) + f64::from(bl)) / 4.0 >= level;
            match case {
                0 | 15 => {}
                1 | 14 => segs.push((left, bottom)),
                2 | 13 => segs.push((bottom, right)),
                3 | 12 => segs.push((left, right)),
                4 | 11 => segs.push((top, right)),
                6 | 9 => segs.push((top, bottom)),
                7 | 8 => segs.push((left, top)),
                5 => {
                    if centre_above {
                        segs.push((left, top));
                        segs.push((bottom, right));
                    } else {
                        segs.push((left, bottom));
                        segs.push((top, right));
                    }
                }
                _ => {
                    // 10
                    if centre_above {
                        segs.push((left, bottom));
                        segs.push((top, right));
                    } else {
                        segs.push((left, top));
                        segs.push((bottom, right));
                    }
                }
            }
        }
    }
    // Join the pieces end to end.
    let mut ends: HashMap<Edge, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segs.iter().enumerate() {
        ends.entry(*a).or_default().push(i);
        ends.entry(*b).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut lines = Vec::new();
    let next = |e: Edge, used: &[bool], ends: &HashMap<Edge, Vec<usize>>| {
        ends.get(&e).and_then(|v| v.iter().copied().find(|i| !used.get(*i).copied().unwrap_or(true)))
    };
    // Open lines first (from an end with one piece), then the closed ones.
    let starts: Vec<usize> = (0..segs.len())
        .filter(|i| {
            segs.get(*i).is_some_and(|(a, b)| ends.get(a).is_some_and(|v| v.len() == 1) || ends.get(b).is_some_and(|v| v.len() == 1))
        })
        .chain(0..segs.len())
        .collect();
    for i in starts {
        if used.get(i).copied().unwrap_or(true) {
            continue;
        }
        let Some(&(a, b)) = segs.get(i) else { continue };
        if let Some(u) = used.get_mut(i) {
            *u = true;
        }
        // Start from the lone end, so an open line is walked whole.
        let (first, mut cur) = if ends.get(&b).is_some_and(|v| v.len() == 1) { (b, a) } else { (a, b) };
        let mut line = vec![point(first), point(cur)];
        while let Some(j) = next(cur, &used, &ends) {
            if let Some(u) = used.get_mut(j) {
                *u = true;
            }
            let Some(&(x, y)) = segs.get(j) else { break };
            cur = if x == cur { y } else { x };
            line.push(point(cur));
        }
        if line.len() >= 2 {
            lines.push(line);
        }
    }
    lines
}

/// `raster.contours`: contour lines of an elevation model. Runs here, not in the background:
/// one pass over the grid a level, refused past 16 million cells and 400 levels, and it looks
/// at Cancel between levels.
fn contours(s: &mut Session, p: &Value) -> CmdResult {
    let r = super::imagery::raster(s, p)?;
    r.require_coordinates()?;
    let (w, h) = (r.width as usize, r.height as usize);
    if w.saturating_mul(h) > CONTOUR_MOST {
        return Err(format!("{} has {} cells; contours are made from {CONTOUR_MOST} at most: resample it first", r.name, w * h));
    }
    let band = super::uint(p, "band").map_or(0, |b| (b as usize).saturating_sub(1));
    let data = r.bands.get(band).map(|b| b.data.as_slice()).ok_or("the raster has no such band")?;
    let nodata = r.nodata;
    let valid = move |v: f32| v.is_finite() && v > -1e30 && nodata.is_none_or(|n| (f64::from(v) - n).abs() > 1e-6);
    let (lo, hi) = data.iter().filter(|v| valid(**v)).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(f64::from(*v)), b.max(f64::from(*v))));
    if lo > hi {
        return Err(format!("{} has no values to contour", r.name));
    }
    let interval = match super::f(p, "interval") {
        Some(v) if v.is_finite() && v > 0.0 => v,
        Some(_) => return Err("interval is a positive number".into()),
        None => nice_interval(hi - lo, 20.0),
    };
    let every = super::uint(p, "index").map_or(5, |n| n.clamp(1, 100)) as f64;
    // The levels strictly between the lowest and highest values: one at either would only
    // outline a flat or a single peak cell.
    let first = ((lo / interval).floor() + 1.0) * interval;
    let levels = ((hi - first) / interval).ceil() as i64;
    if levels > 400 {
        return Err(format!("{levels} levels are too many: choose an interval of at least {}", nice_interval(hi - lo, 400.0)));
    }
    let tr = r.transformer();
    let mut features = Vec::new();
    for k in 0..levels.max(0) {
        let level = first + k as f64 * interval;
        let index = ((level / (interval * every)).round() * interval * every - level).abs() < interval * 1e-6;
        for line in contour_lines(data, w, h, &valid, level) {
            let coords: Vec<[f64; 2]> = line
                .iter()
                .filter_map(|(c, rr)| tr.to_lonlat(r.transform.to_world(*c, *rr)))
                .map(|ll| [(ll.x * 1e7).round() / 1e7, (ll.y * 1e7).round() / 1e7])
                .collect();
            if coords.len() >= 2 {
                let elev = (level * 1e6).round() / 1e6;
                features.push(json!({"type": "Feature", "properties": {"elev": elev, "index": index}, "geometry": {"type": "LineString", "coordinates": coords}}));
            }
        }
        if rustgis_analysis::control::stop_requested() {
            return Err(rustgis_analysis::control::CANCELLED.to_string());
        }
    }
    if features.is_empty() {
        return Err(format!("{} is level: no contour at an interval of {interval}", r.name));
    }
    let n = features.len();
    let layer = super::imagery::name(p, format!("{} contours", r.name))?;
    let text = json!({"type": "FeatureCollection", "features": features}).to_string();
    let mut out = s.run("layer.addDataText", &json!({"fileName": format!("{layer}.geojson"), "text": text, "name": layer}))?;
    out["lines"] = json!(n);
    out["interval"] = json!(interval);
    Ok(out)
}

fn contour_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    super::Inputs::named(input.map(), [super::imagery::raster_name(input.map(), p)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cone_gives_closed_round_contours() {
        // A cone 0 at the edge to 10 in the middle of a 21 × 21 grid.
        let (w, h) = (21usize, 21usize);
        let data: Vec<f32> = (0..w * h)
            .map(|i| {
                let (c, r) = ((i % w) as f32 - 10.0, (i / w) as f32 - 10.0);
                (10.0 - (c * c + r * r).sqrt()).max(0.0)
            })
            .collect();
        let lines = contour_lines(&data, w, h, &|v| v.is_finite(), 5.0);
        assert_eq!(lines.len(), 1, "one ring");
        let ring = &lines[0];
        assert!(ring.len() > 20);
        let (a, b) = (ring[0], ring[ring.len() - 1]);
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "closed: {a:?} {b:?}");
        // About 5 cells from the middle (10.5, 10.5 in pixel coordinates).
        assert!(ring.iter().all(|(x, y)| (((x - 10.5).powi(2) + (y - 10.5).powi(2)).sqrt() - 5.0).abs() < 0.6));
    }

    #[test]
    fn sheets_are_numbered_as_the_cambodian_series() {
        // Kampong Chhnang 5933, Pailin 5534, Koh Kong 5532, Kep 5829 (TopoStyler's README).
        assert_eq!(id100(104.7, 12.25), "5933");
        assert_eq!(id100(102.6, 12.85), "5534");
        assert_eq!(id100(102.9, 11.6), "5532");
        assert_eq!(id100(104.3, 10.45), "5829");
        assert_eq!(id50(104.9, 12.4), "5933 I");
        assert_eq!(id50(104.6, 12.1), "5933 III");
        assert_eq!(id250(102.5, 13.5), "ND 48-9");
        assert_eq!(id250(104.0, 11.5), "NC 48-2");
    }

    #[test]
    fn layer_roles_and_classes_come_from_names_and_values() {
        let none: Vec<String> = Vec::new();
        assert_eq!(detect_role("Kh_All_Roads_MPWT2014", &none, GeometryType::Polyline), "roads");
        assert_eq!(detect_role("Provinces", &none, GeometryType::Polygon), "admin_province");
        assert_eq!(detect_role("Land cover 2016", &none, GeometryType::Polygon), "landcover");
        assert_eq!(detect_role("Villages", &none, GeometryType::Point), "place_village");
        assert_eq!(detect_role("Pagodas", &none, GeometryType::Point), "poi_temple");
        assert_eq!(detect_role("Geology of Cambodia", &none, GeometryType::Polygon), "geology");
        assert_eq!(detect_role("ផ្លូវធំៗ · កណ្ដាល", &none, GeometryType::Polyline), "roads");
        assert_eq!(detect_role("សាលារៀន · កណ្ដាល", &none, GeometryType::Point), "poi_school");
        assert_eq!(detect_role("អគារ · កណ្ដាល", &none, GeometryType::Polygon), "buildings");
        assert_eq!(classify_value("Paddy field", LANDCOVER), Some("paddy"));
        assert_eq!(classify_value("Evergreen forest", LANDCOVER), Some("forest"));
        assert_eq!(classify_value("National Road", ROADS), Some("main"));
        assert_eq!(classify_value("Provincial road", ROADS), Some("connecting"));
        assert_eq!(geology_class("Granite").2, "#e0262f");
        assert_eq!(geology_class("Quaternary alluvium").2, "#f5efd2");
        assert_eq!(geology_class("Jurassic sandstone").1, 7);
        assert_eq!(shade("#808080", 0.0), "#808080");
        assert_eq!(tone("#6fb94a", 0.0), "#6fb94a");
        assert_eq!(unit_khmer("Young alluvium"), "ដីល្បាប់ថ្មី");
        assert_eq!(unit_khmer("Upper Jurassic sandstone"), "ថ្មភក់ យូរ៉ាស៊ិកលើ");
        assert_eq!(unit_khmer("Mystery unit"), "");
        let scale = time_scale(&["Granite".into(), "Jurassic sandstone".into(), "Young alluvium".into()], false);
        assert_eq!(scale, "Geologic time scale (Ma)\nHolocene  0–0.012\nJurassic  145–201");
        assert_ne!(tone("#6fb94a", 22.0), "#6fb94a");
        assert!(sheet_preset("vintage").is_some() && sheet_preset("swiss").is_none());
        assert!(sheet_preset("chersky").is_some_and(|p| p.patterns));
        // Cambodia's units read as their rocks.
        let mark = |u: &str| {
            lithology_fill(u).map(|f| (f["pattern"].as_str().unwrap_or("").to_string(), f["char"].as_str().unwrap_or("").to_string()))
        };
        assert_eq!(mark("Granite"), Some(("dots".into(), "+".into())));
        assert_eq!(mark("Late Triassic-Early Cretaceous (Post Triassic) granodiorite"), Some(("dots".into(), "+".into())));
        assert_eq!(mark("Rhyolite and dactite"), Some(("dots".into(), "v".into())));
        assert_eq!(mark("Hornfelse").map(|m| m.0), Some("hatch".into()));
        assert_eq!(mark("Permian: limestone").map(|m| m.0), Some("hatch".into()));
        assert_eq!(mark("Young alluvium").map(|m| m.0), Some("dots".into()));
        assert_eq!(mark("Water"), None);
        assert_eq!(mark("Unknown unit 7"), None);
        assert_eq!(nice_interval(200.0, 20.0), 10.0);
        assert!(paper_png("#EFE4C2", 40, 30).is_ok_and(|png| png.starts_with(b"\x89PNG")));
        assert_eq!(nice_interval(45.0, 20.0), 2.5);
    }
}
