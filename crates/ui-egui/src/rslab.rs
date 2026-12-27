//! LEE RS Lab: KHGIS's built-in remote sensing lab, after the LEE RS Lab QGIS plugin, for
//! teaching remote sensing online, no QGIS needed. Five steps:
//!
//! 1. **Data**: a study area (a province, district or commune, the map view or a polygon layer),
//!    then imagery or another dataset over it: Sentinel-2, Landsat 8–9 or 4–7 (clouds and shadows
//!    masked, one date or a median composite of the clearest), Sentinel-1 radar, the Copernicus
//!    DEM, ESA WorldCover, Esri land cover or JRC surface water, clipped to the area.
//!    Or a multi-season stack, temporal metrics with indices, radar and terrain, layers made from
//!    an image (filters, GLCM texture, principal components, unmixing), and their bands combined.
//! 2. **Enhance**: band combinations, stretches, a look at the image (profiles, histogram,
//!    feature space).
//! 3. **Classify**: k-means and ISODATA (clusters named after), seven supervised classifiers
//!    trained from polygons or a land cover map, clean-up (majority filter and sieve), class areas,
//!    accuracy points and an accuracy assessment with area-adjusted estimates.
//! 4. **Change**: a from → to matrix with gains and losses and a Sankey diagram, and image
//!    differencing.
//! 5. **Map**: the A4 layout with a title made from the area and date, and Cambodia 3D.
//!
//! The data come from Microsoft's Planetary Computer, with no login: its STAC search, and its data
//! API's `item/{bbox}` GeoTIFFs, which clip and stack an item's assets on the server and answer
//! the browser, so the web app reads them too. Each item is downloaded on one grid and the pieces
//! merged (`raster.process` "merge"), clouds masked and numbers made reflectance on the way. A
//! run of steps (downloads, merges, indices…) goes one after another ([`Chain`]), each waiting for
//! the layer the one before makes.

use egui::Ui;
use rustgis_engine::render::rustgis_tiles::cache;
use serde_json::{Value, json};

use crate::{RustGisApp, Slot};

pub(crate) type Answer = Slot<Result<Vec<u8>, String>>;

/// The Planetary Computer's STAC search and data API.
const STAC: &str = "https://planetarycomputer.microsoft.com/api/stac/v1/search";
pub(crate) const DATA: &str = "https://planetarycomputer.microsoft.com/api/data/v1/item/bbox";
/// The longest side of an image downloaded, in cells: past it the cells are made larger.
pub(crate) const MAX_SIDE: u32 = 2500;
/// The most cells downloaded for one image (each tile over its part of the area, every date):
/// at most this many times the area's grid, and at most [`MAX_CELLS`].
const MAX_GRIDS: u64 = 3;
const MAX_CELLS: u64 = 12_000_000;
/// The bands of an optical image, in order (1 to 6), as both satellites name them.
pub(crate) const BANDS: [&str; 6] = ["Blue", "Green", "Red", "NIR", "SWIR1", "SWIR2"];

/// ESA WorldCover's classes.
const WORLDCOVER: &[(u32, &str)] = &[
    (10, "Tree cover"),
    (20, "Shrubland"),
    (30, "Grassland"),
    (40, "Cropland"),
    (50, "Built-up"),
    (60, "Bare / sparse vegetation"),
    (70, "Snow and ice"),
    (80, "Permanent water bodies"),
    (90, "Herbaceous wetland"),
    (95, "Mangroves"),
    (100, "Moss and lichen"),
];
/// Esri | Impact Observatory land cover's classes.
const ESRI_LULC: &[(u32, &str)] = &[
    (1, "Water"),
    (2, "Trees"),
    (4, "Flooded vegetation"),
    (5, "Crops"),
    (7, "Built area"),
    (8, "Bare ground"),
    (9, "Snow/ice"),
    (10, "Clouds"),
    (11, "Rangeland"),
];

/// The official colours of a land cover product's classes (ESA WorldCover 2021's legend; Esri |
/// Impact Observatory's 10 m annual land cover's), by class value.
fn official_colour(classes: &[(u32, &str)], v: u32) -> Option<&'static str> {
    // By what the table holds: a `const` is copied where it is used, so two uses needn't share an
    // address, and comparing pointers took ESA's classes for Esri's.
    let wc = classes == WORLDCOVER;
    Some(match (wc, v) {
        (true, 10) => "#006400",
        (true, 20) => "#FFBB22",
        (true, 30) => "#FFFF4C",
        (true, 40) => "#F096FF",
        (true, 50) => "#FA0000",
        (true, 60) => "#B4B4B4",
        (true, 70) => "#F0F0F0",
        (true, 80) => "#0064C8",
        (true, 90) => "#0096A0",
        (true, 95) => "#00CF75",
        (true, 100) => "#FAE6A0",
        (false, 1) => "#419BDF",
        (false, 2) => "#397D49",
        (false, 4) => "#7A87C6",
        (false, 5) => "#E49635",
        (false, 7) => "#C4281B",
        (false, 8) => "#A59B8F",
        (false, 9) => "#A8EBFF",
        (false, 10) => "#616161",
        (false, 11) => "#E3E2C3",
        _ => return None,
    })
}

/// A land cover download's classes: each value its name and its product's own colour.
fn class_steps(image: &str, classes: &[(u32, &str)]) -> Vec<Step> {
    let names: serde_json::Map<String, Value> = classes.iter().map(|(v, n)| (v.to_string(), json!(n))).collect();
    let colors: serde_json::Map<String, Value> =
        classes.iter().filter_map(|(v, _)| official_colour(classes, *v).map(|c| (v.to_string(), json!(c)))).collect();
    // Unique values first: set after, the names and colours would be replaced by its own.
    vec![
        step("raster.symbology", json!({"layer": image, "type": "unique"})),
        step("raster.classNames", json!({"layer": image, "names": names, "colors": colors})),
    ]
}

/// What the data step downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Dataset {
    Sentinel2,
    Landsat89,
    Landsat47,
    Sentinel1,
    Dem,
    WorldCover,
    EsriLandCover,
    Water,
}

impl Dataset {
    const ALL: [Dataset; 8] = [
        Dataset::Sentinel2,
        Dataset::Landsat89,
        Dataset::Landsat47,
        Dataset::Sentinel1,
        Dataset::Dem,
        Dataset::WorldCover,
        Dataset::EsriLandCover,
        Dataset::Water,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Dataset::Sentinel2 => "Sentinel-2 (10 m, 2017–)",
            Dataset::Landsat89 => "Landsat 8–9 (30 m, 2013–)",
            Dataset::Landsat47 => "Landsat 4–7 (30 m, 1982–2022)",
            Dataset::Sentinel1 => "Sentinel-1 radar VV, VH (10 m)",
            Dataset::Dem => "Copernicus DEM (30 m elevation)",
            Dataset::WorldCover => "ESA WorldCover land cover (10 m)",
            Dataset::EsriLandCover => "Esri land cover (10 m, 2017–2023)",
            Dataset::Water => "JRC surface water occurrence (30 m)",
        }
    }
    fn collection(self) -> &'static str {
        match self {
            Dataset::Sentinel2 => "sentinel-2-l2a",
            Dataset::Landsat89 | Dataset::Landsat47 => "landsat-c2-l2",
            Dataset::Sentinel1 => "sentinel-1-rtc",
            Dataset::Dem => "cop-dem-glo-30",
            Dataset::WorldCover => "esa-worldcover",
            Dataset::EsriLandCover => "io-lulc-annual-v02",
            Dataset::Water => "jrc-gsw",
        }
    }
    /// The assets read, in band order; a quality band last when clouds are masked.
    fn assets(self, mask: bool) -> Vec<&'static str> {
        let mut a = match self {
            Dataset::Sentinel2 => vec!["B02", "B03", "B04", "B08", "B11", "B12"],
            Dataset::Landsat89 | Dataset::Landsat47 => vec!["blue", "green", "red", "nir08", "swir16", "swir22"],
            Dataset::Sentinel1 => vec!["vv", "vh"],
            Dataset::Dem => vec!["data"],
            Dataset::WorldCover => vec!["map"],
            Dataset::EsriLandCover => vec!["data"],
            Dataset::Water => vec!["occurrence"],
        };
        if mask && self.optical() {
            a.push(if self == Dataset::Sentinel2 { "SCL" } else { "qa_pixel" });
        }
        a
    }
    fn band_names(self) -> Vec<&'static str> {
        match self {
            Dataset::Sentinel2 | Dataset::Landsat89 | Dataset::Landsat47 => BANDS.to_vec(),
            Dataset::Sentinel1 => vec!["VV dB", "VH dB"],
            Dataset::Dem => vec!["Elevation"],
            Dataset::WorldCover | Dataset::EsriLandCover => vec!["Class"],
            Dataset::Water => vec!["Water occurrence %"],
        }
    }
    pub(crate) fn optical(self) -> bool {
        matches!(self, Dataset::Sentinel2 | Dataset::Landsat89 | Dataset::Landsat47)
    }
    /// Searched by date (else every item over the area).
    fn dated(self) -> bool {
        self.optical() || self == Dataset::Sentinel1
    }
    pub(crate) fn cell(self) -> f64 {
        match self {
            Dataset::Sentinel2 | Dataset::Sentinel1 | Dataset::WorldCover | Dataset::EsriLandCover => 10.0,
            _ => 30.0,
        }
    }
    pub(crate) fn classes(self) -> &'static [(u32, &'static str)] {
        match self {
            Dataset::WorldCover => WORLDCOVER,
            Dataset::EsriLandCover => ESRI_LULC,
            _ => &[],
        }
    }
    /// The stored value that is no data.
    fn nodata(self) -> Option<f64> {
        match self {
            Dataset::Water => Some(255.0),
            Dataset::Dem => None,
            _ => Some(0.0),
        }
    }
    pub(crate) fn short(self) -> &'static str {
        match self {
            Dataset::Sentinel2 => "S2",
            Dataset::Landsat89 => "L8-9",
            Dataset::Landsat47 => "L4-7",
            Dataset::Sentinel1 => "S1",
            Dataset::Dem => "DEM",
            Dataset::WorldCover => "WorldCover",
            Dataset::EsriLandCover => "EsriLC",
            Dataset::Water => "Water",
        }
    }
}

/// More bands of an optical scene, downloaded on their own (with the scene's quality band) and
/// stacked onto its image: Sentinel-2's red edge (B05, B06, B07), or Landsat's thermal band as
/// surface temperature in kelvin (Collection 2 Level-2: stored × 0.00341802 + 149).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extra {
    RedEdge,
    Thermal,
}

impl Extra {
    fn assets(self, ds: Dataset) -> Vec<&'static str> {
        match (self, ds) {
            (Extra::RedEdge, _) => vec!["B05", "B06", "B07"],
            (Extra::Thermal, Dataset::Landsat47) => vec!["lwir"],
            (Extra::Thermal, _) => vec!["lwir11"],
        }
    }
    fn names(self) -> Vec<&'static str> {
        match self {
            Extra::RedEdge => vec!["RedEdge1", "RedEdge2", "RedEdge3"],
            Extra::Thermal => vec!["LST (K)"],
        }
    }
    /// The stored value's scale and offset, when not the scene's own (reflectance's).
    fn scale(self) -> Option<(f64, f64)> {
        match self {
            Extra::RedEdge => None,
            Extra::Thermal => Some((0.003_418_02, 149.0)),
        }
    }
}

/// A date (or, for undated datasets, a year or the whole set) the search found: its items over
/// the area, and how cloudy they are.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Scene {
    pub date: String,
    pub items: Vec<String>,
    pub cloud: f64,
    /// Stored number × scale + offset is reflectance.
    pub scale: f64,
    pub offset: f64,
    /// Each item's footprint (its outer ring, longitude and latitude).
    #[serde(default)]
    pub footprints: Vec<Vec<[f64; 2]>>,
    /// How much of the study area the date's items cover, in per cent.
    #[serde(default = "full_cover")]
    pub cover: f64,
    /// Each item's box (west, south, east, north), in the order of `items`: each is downloaded
    /// over its part of the study area only. Empty for a search made before they were kept.
    #[serde(default)]
    pub boxes: Vec<[f64; 4]>,
    /// Which item each of `footprints` is (its index in `items`), for a mosaic that takes the
    /// items that add ground one by one. Empty for a search made before it was kept.
    #[serde(default)]
    pub owners: Vec<usize>,
}

/// An item to download: its id, the scale and offset that make its numbers reflectance, and its
/// box when known.
pub(crate) type Item = (String, f64, f64, Option<[f64; 4]>);

impl Scene {
    /// The date's items, to download.
    pub(crate) fn parts(&self) -> Vec<Item> {
        self.items.iter().enumerate().map(|(k, i)| (i.clone(), self.scale, self.offset, self.boxes.get(k).copied())).collect()
    }
}

/// One step of a run: a command, and the layer it makes (waited for before the next).
#[derive(Clone, Debug)]
pub(crate) struct Step {
    command: String,
    params: Value,
    makes: Option<String>,
    /// Run in the background on the desktop (with its progress and Cancel in the lab).
    background: bool,
    /// Its answer kept (shown in the lab).
    keep: Option<&'static str>,
}

pub(crate) fn step(command: &str, params: Value) -> Step {
    Step { command: command.into(), params, makes: None, background: false, keep: None }
}

pub(crate) fn makes(command: &str, params: Value, layer: &str) -> Step {
    Step { command: command.into(), params, makes: Some(layer.into()), background: true, keep: None }
}

/// [`makes`], its answer kept as `key` (shown in the lab).
pub(crate) fn kept(command: &str, params: Value, layer: &str, key: &'static str) -> Step {
    Step { command: command.into(), params, makes: Some(layer.into()), background: true, keep: Some(key) }
}

/// Steps run one after another (see the module's doc).
pub(crate) struct Chain {
    /// An image to put above the other imagery and filled areas when the run ends.
    place: Option<String>,
    pub(crate) title: String,
    steps: std::collections::VecDeque<Step>,
    waiting: Option<(Step, u32)>,
    pub(crate) done: usize,
    pub(crate) total: usize,
    finished: String,
    /// The downloads tried again after a dropped connection (each is, once).
    retried: Vec<String>,
}

/// The lab's choices, results and the work under way.
pub struct State {
    pub step: usize,
    /// The study area: 0 a province/district/commune, 1 the map view, 2 a polygon layer, 3 a box
    /// (drawn on the map or typed), 4 the whole of Cambodia.
    pub area_kind: usize,
    /// The box of a study area by box: west, south, east, north (degrees).
    pub bbox: [f64; 4],
    /// The study area drawn as a polygon (its corners, longitude and latitude).
    pub polygon: Vec<[f64; 2]>,
    /// A box is being drawn on the map for the study area.
    pub drawing: bool,
    /// The study area last added to the map, and the date last downloaded: what was done, so
    /// the next step is the one shown.
    pub(crate) area_added: String,
    pub(crate) downloaded: String,
    pub province: String,
    pub district: String,
    pub commune: String,
    pub area_layer: String,
    pub clip: bool,
    /// The district's communes: (English name, Khmer name, kind in Khmer, feature).
    pub(crate) communes: Option<Vec<(String, String, String, Value)>>,
    pub dataset: Dataset,
    pub start: String,
    pub end: String,
    pub cloud: f64,
    pub cell: f64,
    pub mask: bool,
    pub composite: f64,
    pub slope: bool,
    pub(crate) search: Option<(Answer, Dataset)>,
    pub scenes: Vec<Scene>,
    pub scenes_of: Dataset,
    pub picked: Option<usize>,
    pub(crate) chain: Option<Chain>,
    /// LEE scripts (tab 5).
    pub lee: crate::leelab::Lee,
    /// Sat2Topo: the searches of a topographic map from the latest image, under way.
    pub(crate) topo: Option<TopoRun>,
    /// The map layout's sheet style: "" (KHGIS's) or a Geology Poster sheet.
    pub sheet: &'static str,
    /// The magic wand's tolerance and the class it draws; the spectral profiles picked.
    pub wand_tolerance: f64,
    pub wand_class: String,
    /// The class list (id, name, colour) and the scheme it came from; the clusters being
    /// labelled; how many parts a split makes; the cluster spectra shown; the validation point
    /// being labelled and whether its map class shows (see `rsclasses`).
    pub class_list: Vec<crate::rsclasses::ClassDef>,
    pub scheme: usize,
    pub clusters: Option<crate::rsclasses::Clusters>,
    pub split_n: f64,
    pub show_spectra: bool,
    pub lb_row: Option<usize>,
    /// Validation points: the design ("proportional", "equal" or "fixed"), the accuracy expected
    /// and its margin (Cochran's total), and the fewest a class gets.
    pub design: &'static str,
    pub expected: f64,
    pub margin: f64,
    pub min_per_class: f64,
    pub lb_hint: bool,
    pub profiles: Vec<(String, Vec<(String, f64)>)>,
    pub hist_band: usize,
    pub fs_x: usize,
    pub fs_y: usize,
    /// Multi-season stack: the year and which seasons; the searches under way.
    pub season_year: f64,
    pub seasons: [bool; 3],
    pub(crate) season_search: Vec<(usize, String, Answer)>,
    pub(crate) season_found: Vec<(usize, Vec<Scene>)>,
    /// The stack being built is the phone's light one (3 images a season, 20 m, 4 bands a season).
    pub season_light: bool,
    /// The temporal stack (1 Data): its metrics, indices and extra bands, and its searches.
    pub temporal: crate::rstemporal::Temporal,
    /// The applications tab's settings and searches.
    pub apps: crate::rsapps::Apps,
    /// The image the later steps work on.
    pub image: String,
    /// The images 1 Data made: card 2's download, card 3's multi-season stack, card 4's temporal
    /// stack and card 5's combination of them (empty until made).
    pub made: [String; 4],
    /// The temporal signature panel under the map.
    pub signal: crate::rssignal::Signal,
    /// 2 Enhance, card 2: the image last stretched, and how (the button's label).
    pub stretched: (String, String),
    /// Which of cards 2, 3 and 4's images card 6 combines.
    pub combine: [bool; 3],
    /// The layers card 5 made (filtered, texture, components, fractions), and whether card 6
    /// combines each.
    pub derived: Vec<(String, bool)>,
    /// Card 5's texture: the band (1-based; 0 for the NIR band, or band 4) and the window.
    pub texture_band: usize,
    pub texture_window: f32,
    pub rgb: [u32; 3],
    /// The study area's outline layer on the map (kept above new imagery).
    pub area_outline: String,
    /// The season whose bands the band-combination presets use (a multi-season stack).
    pub combo_group: String,
    pub expression: String,
    pub filter: &'static str,
    pub filter_size: f64,
    pub components: f64,
    pub stack_indices: bool,
    pub stack_texture: bool,
    pub stack_extra: String,
    pub unsupervised: &'static str,
    /// Classify objects, not pixels: the image cut into segments first (SLIC), each segment then
    /// one class; their size in pixels and how compact they are.
    pub objects: bool,
    pub seg_size: f64,
    pub seg_compact: f64,
    /// The segmentation method (`raster.segment`'s), its scale and shape weight (graph-based and
    /// multiresolution), and whether a supervised classifier also gets each object's spread, area
    /// and shape (object features).
    pub seg_method: &'static str,
    pub seg_scale: f64,
    pub seg_shape: f64,
    pub seg_features: bool,
    /// Layers made by cutting an image into segments (a preview), with the image each came from:
    /// not segmented again, and the picker offers the image instead.
    pub segmented: Vec<(String, String)>,
    /// Spectral unmixing: how many endmembers found in the image, or the training classes'.
    pub unmix_count: f64,
    pub unmix_training: bool,
    /// Change vector analysis: standard deviations over the mean magnitude that count as change.
    pub cva_k: f64,
    pub classes: f64,
    pub min_classes: f64,
    pub class_map: String,
    /// What made the class map: "clusters" (K-means or ISODATA, then labelled), "supervised",
    /// or "" (a land cover map downloaded or chosen), for each method's step to show done.
    pub class_map_from: String,
    pub class_labels: Vec<(f32, String)>,
    pub training_from_map: bool,
    pub training: String,
    pub class_field: String,
    pub training_map: String,
    pub method: &'static str,
    pub option: f64,
    pub per_class: f64,
    pub majority: f64,
    pub sieve: f64,
    pub points: f64,
    pub reference: String,
    pub ref_field: String,
    pub before: String,
    pub after: String,
    pub diff_method: &'static str,
    pub title: String,
    /// 3D Relief (6 Map): the layer draped, the DEM, the area cut to, the exaggeration (0: automatic).
    pub relief_layer: String,
    pub relief_dem: String,
    pub relief_area: String,
    pub relief_ex: f64,
    /// 3D Relief's shading: how dark the shade is (0–1), whether hills cast shadows, and how
    /// strongly it shows over the map (0–1); changed on a 3D relief already made, too.
    pub relief_shade: f64,
    pub relief_shadows: bool,
    pub relief_strength: f64,
    /// The 3D block's walls.
    pub relief_walls: [u8; 3],
    /// The phone's steps (`rslabphone`): the step shown, the class training areas are added as,
    /// and whether Get the Clearest Image waits for its search to download the first date.
    pub phone_step: usize,
    /// The phone's change: the class maps before and after.
    pub phone_before: String,
    pub phone_after: String,
    /// Class areas by commune: (commune, [(class, ha)]).
    pub phone_communes: Vec<(String, Vec<(String, f64)>)>,
    pub phone_class: usize,
    pub(crate) phone_auto: bool,
    /// The phone's Classify step: clustering (true) or training areas (false).
    pub phone_unsupervised: bool,
    /// The phone's Layout step: who made the map (the lab's credit when empty).
    pub phone_author: String,
    /// Answers kept to show: training, pca, crossTab, accuracy, areas, merge, sieve.
    pub results: Vec<(&'static str, Value)>,
    pub log: Vec<(bool, String)>,
    /// The spectral signature library's card (Classify).
    pub speclib: crate::speclibui::LibState,
}

impl Default for State {
    fn default() -> Self {
        State {
            step: 0,
            phone_step: 0,
            phone_before: String::new(),
            phone_after: String::new(),
            phone_communes: Vec::new(),
            phone_class: 0,
            phone_auto: false,
            phone_unsupervised: false,
            phone_author: String::new(),
            area_kind: 0,
            bbox: [104.7, 11.4, 105.1, 11.7],
            polygon: Vec::new(),
            drawing: false,
            area_added: String::new(),
            downloaded: String::new(),
            province: String::new(),
            district: String::new(),
            commune: String::new(),
            area_layer: String::new(),
            clip: true,
            communes: None,
            dataset: Dataset::Sentinel2,
            start: crate::stacui::days_ago(180),
            end: crate::stacui::days_ago(0),
            cloud: 30.0,
            cell: 10.0,
            mask: true,
            composite: 1.0,
            slope: true,
            search: None,
            scenes: Vec::new(),
            scenes_of: Dataset::Sentinel2,
            picked: None,
            chain: None,
            lee: Default::default(),
            topo: None,
            sheet: "",
            wand_tolerance: 1.5,
            wand_class: String::new(),
            class_list: crate::rsclasses::scheme(0),
            scheme: 0,
            clusters: None,
            split_n: 3.0,
            show_spectra: false,
            lb_row: None,
            design: "proportional",
            expected: 0.85,
            margin: 0.05,
            min_per_class: 20.0,
            lb_hint: false,
            profiles: Vec::new(),
            hist_band: 0,
            fs_x: 2,
            fs_y: 3,
            season_year: 2025.0,
            seasons: [true, true, true],
            season_search: Vec::new(),
            temporal: Default::default(),
            apps: Default::default(),
            season_found: Vec::new(),
            season_light: false,
            image: String::new(),
            made: Default::default(),
            combine: [true; 3],
            stretched: Default::default(),
            signal: Default::default(),
            derived: Vec::new(),
            texture_band: 0,
            texture_window: 5.0,
            rgb: [3, 2, 1],
            area_outline: String::new(),
            combo_group: String::new(),
            expression: "(b4 - b3) / (b4 + b3)".into(),
            filter: "median",
            filter_size: 3.0,
            components: 3.0,
            stack_indices: true,
            stack_texture: true,
            stack_extra: String::new(),
            unsupervised: "kmeans",
            objects: false,
            seg_size: 10.0,
            seg_compact: 10.0,
            seg_method: "slic",
            seg_scale: 30.0,
            seg_shape: 0.1,
            seg_features: false,
            segmented: Vec::new(),
            unmix_count: 3.0,
            unmix_training: false,
            cva_k: 1.0,
            classes: 6.0,
            min_classes: 4.0,
            class_map: String::new(),
            class_map_from: String::new(),
            class_labels: Vec::new(),
            training_from_map: false,
            training: String::new(),
            class_field: String::new(),
            training_map: String::new(),
            method: "randomForest",
            option: 50.0,
            per_class: 1000.0,
            majority: 3.0,
            sieve: 8.0,
            points: 30.0,
            reference: String::new(),
            ref_field: String::new(),
            before: String::new(),
            after: String::new(),
            diff_method: "difference",
            title: String::new(),
            relief_layer: String::new(),
            relief_dem: String::new(),
            relief_area: String::new(),
            relief_ex: 0.0,
            relief_shade: 0.6,
            relief_shadows: true,
            relief_strength: 1.0,
            relief_walls: [0x8C, 0x7B, 0x66],
            results: Vec::new(),
            log: Vec::new(),
            speclib: Default::default(),
        }
    }
}

fn full_cover() -> f64 {
    100.0
}

/// Where the lab's settings are kept in a project (`Project::tool_settings`).
pub(crate) const TOOL_KEY: &str = "rslab";
/// The answers kept to show, by the names they are kept under.
const RESULT_KEYS: [&str; 9] = ["accuracy", "areas", "clusters", "crossTab", "merge", "pca", "sieve", "signatures", "training"];

/// The lab's settings and what was done, as saved with the project: the study area, the dates
/// found and picked, the image and maps each step works on, every step's choices, the answers
/// shown and the LEE script. What is under way (searches, downloads, a script running) isn't.
pub(crate) fn saved(st: &State) -> Value {
    let results: serde_json::Map<String, Value> = st.results.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
    let mut m = serde_json::Map::new();
    m.insert("step".into(), json!(st.step));
    m.insert("areaKind".into(), json!(st.area_kind));
    m.insert("bbox".into(), json!(st.bbox));
    m.insert("polygon".into(), json!(st.polygon));
    m.insert("areaAdded".into(), json!(st.area_added));
    m.insert("downloaded".into(), json!(st.downloaded));
    m.insert("made".into(), json!(st.made));
    m.insert("combine".into(), json!(st.combine));
    m.insert("derived".into(), json!(st.derived));
    m.insert("signal".into(), crate::rssignal::saved(&st.signal));
    m.insert("province".into(), json!(st.province));
    m.insert("district".into(), json!(st.district));
    m.insert("commune".into(), json!(st.commune));
    m.insert("areaLayer".into(), json!(st.area_layer));
    m.insert("clip".into(), json!(st.clip));
    m.insert("dataset".into(), json!(st.dataset));
    m.insert("start".into(), json!(st.start));
    m.insert("end".into(), json!(st.end));
    m.insert("cloud".into(), json!(st.cloud));
    m.insert("cell".into(), json!(st.cell));
    m.insert("mask".into(), json!(st.mask));
    m.insert("composite".into(), json!(st.composite));
    m.insert("slope".into(), json!(st.slope));
    m.insert("scenes".into(), json!(st.scenes));
    m.insert("scenesOf".into(), json!(st.scenes_of));
    m.insert("picked".into(), json!(st.picked));
    m.insert("sheet".into(), json!(st.sheet));
    m.insert("wandTolerance".into(), json!(st.wand_tolerance));
    m.insert("wandClass".into(), json!(st.wand_class));
    m.insert("classList".into(), json!(st.class_list));
    m.insert("scheme".into(), json!(st.scheme));
    m.insert("splitN".into(), json!(st.split_n));
    m.insert("design".into(), json!(st.design));
    m.insert("expected".into(), json!(st.expected));
    m.insert("margin".into(), json!(st.margin));
    m.insert("minPerClass".into(), json!(st.min_per_class));
    m.insert("seasonYear".into(), json!(st.season_year));
    m.insert("seasons".into(), json!(st.seasons));
    m.insert("image".into(), json!(st.image));
    m.insert("rgb".into(), json!(st.rgb));
    m.insert("areaOutline".into(), json!(st.area_outline));
    m.insert("comboGroup".into(), json!(st.combo_group));
    m.insert("expression".into(), json!(st.expression));
    m.insert("filter".into(), json!(st.filter));
    m.insert("filterSize".into(), json!(st.filter_size));
    m.insert("components".into(), json!(st.components));
    m.insert("stackIndices".into(), json!(st.stack_indices));
    m.insert("stackTexture".into(), json!(st.stack_texture));
    m.insert("stackExtra".into(), json!(st.stack_extra));
    m.insert("unsupervised".into(), json!(st.unsupervised));
    m.insert("classes".into(), json!(st.classes));
    m.insert("minClasses".into(), json!(st.min_classes));
    m.insert("classMap".into(), json!(st.class_map));
    m.insert("classMapFrom".into(), json!(st.class_map_from));
    m.insert("classLabels".into(), json!(st.class_labels));
    m.insert("trainingFromMap".into(), json!(st.training_from_map));
    m.insert("training".into(), json!(st.training));
    m.insert("classField".into(), json!(st.class_field));
    m.insert("trainingMap".into(), json!(st.training_map));
    m.insert("method".into(), json!(st.method));
    m.insert("option".into(), json!(st.option));
    m.insert("perClass".into(), json!(st.per_class));
    m.insert("majority".into(), json!(st.majority));
    m.insert("sieve".into(), json!(st.sieve));
    m.insert("points".into(), json!(st.points));
    m.insert("reference".into(), json!(st.reference));
    m.insert("refField".into(), json!(st.ref_field));
    m.insert("before".into(), json!(st.before));
    m.insert("after".into(), json!(st.after));
    m.insert("diffMethod".into(), json!(st.diff_method));
    m.insert("title".into(), json!(st.title));
    m.insert("results".into(), json!(results));
    m.insert("lee".into(), json!({"code": st.lee.code, "example": st.lee.example}));
    Value::Object(m)
}

/// The lab as a project saved it ([`saved`]); a project without it (or a new one) gives the lab
/// as it starts. Anything missing or of the wrong kind keeps its starting value.
pub(crate) fn restored(v: Option<&Value>) -> State {
    let mut st = State::default();
    let Some(v) = v.filter(|v| v.is_object()) else { return st };
    let get = |k: &str| v.get(k).filter(|x| !x.is_null());
    fn read<T: serde::de::DeserializeOwned>(x: Option<&Value>, into: &mut T) {
        if let Some(t) = x.and_then(|x| serde_json::from_value(x.clone()).ok()) {
            *into = t;
        }
    }
    fn one_of(x: Option<&Value>, options: &[&'static str], into: &mut &'static str) {
        if let Some(o) = x.and_then(Value::as_str).and_then(|s| options.iter().find(|o| **o == s)) {
            *into = o;
        }
    }
    read(get("step"), &mut st.step);
    // 0 Data … 5 Map, 6 Applications.
    st.step = st.step.min(6);
    read(get("areaKind"), &mut st.area_kind);
    read(get("bbox"), &mut st.bbox);
    read(get("polygon"), &mut st.polygon);
    read(get("areaAdded"), &mut st.area_added);
    read(get("downloaded"), &mut st.downloaded);
    read(get("made"), &mut st.made);
    read(get("combine"), &mut st.combine);
    read(get("derived"), &mut st.derived);
    if let Some(s) = get("signal") {
        crate::rssignal::restored(&mut st.signal, s);
    }
    read(get("province"), &mut st.province);
    read(get("district"), &mut st.district);
    read(get("commune"), &mut st.commune);
    read(get("areaLayer"), &mut st.area_layer);
    read(get("clip"), &mut st.clip);
    read(get("dataset"), &mut st.dataset);
    read(get("start"), &mut st.start);
    read(get("end"), &mut st.end);
    read(get("cloud"), &mut st.cloud);
    read(get("cell"), &mut st.cell);
    read(get("mask"), &mut st.mask);
    read(get("composite"), &mut st.composite);
    read(get("slope"), &mut st.slope);
    read(get("scenes"), &mut st.scenes);
    read(get("scenesOf"), &mut st.scenes_of);
    read(get("picked"), &mut st.picked);
    st.picked = st.picked.filter(|i| *i < st.scenes.len());
    one_of(get("sheet"), &["", "california", "british", "vintage", "chersky", "usgs"], &mut st.sheet);
    read(get("wandTolerance"), &mut st.wand_tolerance);
    read(get("wandClass"), &mut st.wand_class);
    read(get("classList"), &mut st.class_list);
    read(get("scheme"), &mut st.scheme);
    read(get("splitN"), &mut st.split_n);
    one_of(get("design"), &["proportional", "equal", "fixed"], &mut st.design);
    read(get("expected"), &mut st.expected);
    read(get("margin"), &mut st.margin);
    read(get("minPerClass"), &mut st.min_per_class);
    read(get("seasonYear"), &mut st.season_year);
    read(get("seasons"), &mut st.seasons);
    read(get("image"), &mut st.image);
    read(get("rgb"), &mut st.rgb);
    read(get("areaOutline"), &mut st.area_outline);
    read(get("comboGroup"), &mut st.combo_group);
    read(get("expression"), &mut st.expression);
    one_of(get("filter"), &["mean", "median", "gaussian", "sharpen", "sobel", "laplacian", "emboss", "min", "max"], &mut st.filter);
    read(get("filterSize"), &mut st.filter_size);
    read(get("components"), &mut st.components);
    read(get("stackIndices"), &mut st.stack_indices);
    read(get("stackTexture"), &mut st.stack_texture);
    read(get("stackExtra"), &mut st.stack_extra);
    one_of(get("unsupervised"), &["kmeans", "isodata"], &mut st.unsupervised);
    read(get("classes"), &mut st.classes);
    read(get("minClasses"), &mut st.min_classes);
    read(get("classMap"), &mut st.class_map);
    if get("classMapFrom").is_some() {
        read(get("classMapFrom"), &mut st.class_map_from);
    } else if !st.class_map.is_empty() {
        // Projects saved before this was kept: told by the name the step gave the map.
        let n = st.class_map.as_str();
        st.class_map_from = if ["_kmeans", "_isodata", "_labelled", "_split"].iter().any(|k| n.contains(k)) {
            "clusters".into()
        } else if CLASSIFIERS.iter().any(|c| n.contains(&format!("_{}", c.0))) || n.ends_with("_landcover") {
            "supervised".into()
        } else {
            String::new()
        };
    }
    read(get("classLabels"), &mut st.class_labels);
    read(get("trainingFromMap"), &mut st.training_from_map);
    read(get("training"), &mut st.training);
    read(get("classField"), &mut st.class_field);
    read(get("trainingMap"), &mut st.training_map);
    let methods: Vec<&'static str> = CLASSIFIERS.iter().map(|c| c.0).collect();
    one_of(get("method"), &methods, &mut st.method);
    read(get("option"), &mut st.option);
    read(get("perClass"), &mut st.per_class);
    read(get("majority"), &mut st.majority);
    read(get("sieve"), &mut st.sieve);
    read(get("points"), &mut st.points);
    read(get("reference"), &mut st.reference);
    read(get("refField"), &mut st.ref_field);
    read(get("before"), &mut st.before);
    read(get("after"), &mut st.after);
    one_of(get("diffMethod"), &["difference", "ratio", "percent"], &mut st.diff_method);
    read(get("title"), &mut st.title);
    if let Some(r) = get("results").and_then(Value::as_object) {
        st.results = RESULT_KEYS.iter().filter_map(|k| r.get(*k).map(|x| (*k, x.clone()))).collect();
    }
    if let Some(l) = get("lee") {
        read(l.get("code"), &mut st.lee.code);
        read(l.get("example"), &mut st.lee.example);
    }
    st
}

/// Puts the lab's settings into the project, ready for a save.
pub(crate) fn keep_in_project(app: &mut RustGisApp) {
    let v = saved(&app.ui.rslab);
    let settings = &mut app.session.project.tool_settings;
    if settings.get(TOOL_KEY) != Some(&v) {
        settings.insert(TOOL_KEY.to_string(), v);
    }
}

/// The lab as the project now open left it (as it starts, for a new project).
pub(crate) fn follow_project(app: &mut RustGisApp) {
    app.ui.rslab = restored(app.session.project.tool_settings.get(TOOL_KEY));
}

/// The STAC search for `dataset` over `bbox`: by date and cloud for imagery.
pub(crate) fn search_url(dataset: Dataset, bbox: [f64; 4], start: &str, end: &str, cloud: f64) -> String {
    let enc = |s: &str| s.replace('%', "%25").replace(' ', "%20").replace('<', "%3C").replace('\'', "%27").replace('+', "%2B");
    let mut u =
        format!("{STAC}?collections={}&bbox={:.5},{:.5},{:.5},{:.5}&limit=200", dataset.collection(), bbox[0], bbox[1], bbox[2], bbox[3]);
    if dataset.dated() {
        u.push_str(&format!("&datetime={}T00:00:00Z/{}T23:59:59Z", start.trim(), end.trim()));
    }
    let mut filter = Vec::new();
    if dataset.optical() {
        filter.push(format!("eo:cloud_cover<{}", cloud.clamp(0.0, 100.0)));
    }
    match dataset {
        Dataset::Landsat89 => filter.push("platform IN ('landsat-8','landsat-9')".into()),
        Dataset::Landsat47 => filter.push("platform IN ('landsat-4','landsat-5','landsat-7')".into()),
        _ => {}
    }
    if !filter.is_empty() {
        u.push_str(&format!("&filter={}&filter-lang=cql2-text", enc(&filter.join(" AND "))));
    }
    if dataset.optical() {
        u.push_str(&format!("&sortby={}", enc("+eo:cloud_cover")));
    }
    u
}

/// The search's items as dates (or years): each date's items together, the clearest first.
pub(crate) fn scenes(dataset: Dataset, bytes: &[u8]) -> Result<Vec<Scene>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("the search's answer isn't JSON: {e}"))?;
    let features = v["features"].as_array().ok_or_else(|| {
        let why = v["description"].as_str().or_else(|| v["detail"].as_str()).unwrap_or("no features");
        format!("the search found nothing: {why}")
    })?;
    let mut out: Vec<(Scene, usize)> = Vec::new();
    for f in features {
        let Some(id) = f["id"].as_str() else { continue };
        let p = &f["properties"];
        let key: String = if dataset.dated() {
            p["datetime"].as_str().unwrap_or("").chars().take(10).collect()
        } else if matches!(dataset, Dataset::WorldCover | Dataset::EsriLandCover) {
            // The year, from the item's dates or its id.
            p["start_datetime"]
                .as_str()
                .map(|d| d.chars().take(4).collect())
                .or_else(|| id.split(['_', '-']).find(|t| t.len() == 4 && t.starts_with("20")).map(str::to_string))
                .unwrap_or_else(|| "—".into())
        } else {
            "—".into()
        };
        let cloud = p["eo:cloud_cover"].as_f64().unwrap_or(0.0);
        let footprint: Vec<Vec<[f64; 2]>> = polygons(&f["geometry"]).into_iter().filter_map(|rings| rings.into_iter().next()).collect();
        // The item's box: its own, or its footprint's (the whole world when neither is given).
        let item_box = f["bbox"]
            .as_array()
            .map(|b| b.iter().filter_map(Value::as_f64).collect::<Vec<f64>>())
            .filter(|b| b.len() == 4 && b[2] > b[0] && b[3] > b[1])
            .map(|b| [b[0], b[1], b[2], b[3]])
            .or_else(|| {
                let pts = footprint.iter().flatten();
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for p in pts {
                    (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
                }
                (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
            })
            .unwrap_or([-180.0, -90.0, 180.0, 90.0]);
        let (scale, offset) = match dataset {
            // From processing baseline 04.00 (2022) the stored numbers have 1000 added.
            Dataset::Sentinel2 => {
                let baseline = p["s2:processing_baseline"].as_str().and_then(|b| b.parse::<f64>().ok()).unwrap_or(5.0);
                (0.0001, if baseline >= 4.0 { -0.1 } else { 0.0 })
            }
            Dataset::Landsat89 | Dataset::Landsat47 => (0.0000275, -0.2),
            _ => (1.0, 0.0),
        };
        match out.iter_mut().find(|(s, _)| s.date == key) {
            Some((s, n)) => {
                if !s.items.iter().any(|i| i == id) {
                    s.items.push(id.to_string());
                    s.boxes.push(item_box);
                    s.cloud += cloud;
                    s.owners.extend(std::iter::repeat_n(s.items.len() - 1, footprint.len()));
                    s.footprints.extend(footprint);
                    *n += 1;
                }
            }
            None => {
                let items = vec![id.to_string()];
                let owners = vec![0; footprint.len()];
                let scene =
                    Scene { date: key, items, cloud, scale, offset, footprints: footprint, cover: 100.0, boxes: vec![item_box], owners };
                out.push((scene, 1))
            }
        }
    }
    let mut out: Vec<Scene> = out
        .into_iter()
        .map(|(mut s, n)| {
            s.cloud /= n as f64;
            s
        })
        .collect();
    if dataset.optical() {
        out.sort_by(|a, b| a.cloud.total_cmp(&b.cloud).then(b.date.cmp(&a.date)));
    } else {
        out.sort_by(|a, b| b.date.cmp(&a.date));
    }
    Ok(out)
}

/// The polygons of a GeoJSON geometry (Polygon or MultiPolygon): each its rings, outer first.
pub(crate) fn polygons(g: &Value) -> Vec<Vec<Vec<[f64; 2]>>> {
    let ring = |r: &Value| -> Vec<[f64; 2]> {
        r.as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default()
    };
    let polygon = |p: &Value| -> Vec<Vec<[f64; 2]>> { p.as_array().map(|a| a.iter().map(ring).collect()).unwrap_or_default() };
    match g["type"].as_str() {
        Some("Polygon") => vec![polygon(&g["coordinates"])],
        Some("MultiPolygon") => g["coordinates"].as_array().map(|a| a.iter().map(polygon).collect()).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Whether `p` is inside `ring` (even-odd rule).
fn in_ring(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

/// How much of the study area (its shape, or its box) `footprints` cover, in per cent: the share
/// of a 32 × 32 grid of points over the area that fall in one of them. With no footprints known,
/// 100.
pub(crate) fn coverage(bbox: [f64; 4], shape: Option<&Value>, footprints: &[&[[f64; 2]]]) -> f64 {
    if footprints.is_empty() {
        return 100.0;
    }
    let shape = shape.map(|f| polygons(&f["geometry"])).unwrap_or_default();
    let in_area = |p: [f64; 2]| shape.is_empty() || shape.iter().any(|poly| poly.iter().filter(|r| in_ring(p, r)).count() % 2 == 1);
    const N: usize = 32;
    let (mut total, mut covered) = (0usize, 0usize);
    for i in 0..N {
        for j in 0..N {
            let p =
                [bbox[0] + (bbox[2] - bbox[0]) * (i as f64 + 0.5) / N as f64, bbox[1] + (bbox[3] - bbox[1]) * (j as f64 + 0.5) / N as f64];
            if in_area(p) {
                total += 1;
                if footprints.iter().any(|f| in_ring(p, f)) {
                    covered += 1;
                }
            }
        }
    }
    if total == 0 { 100.0 } else { 100.0 * covered as f64 / total as f64 }
}

/// An `n` × `n` grid of points over the area's box, those in its shape (all, with none): what a
/// mosaic counts the ground it covers on.
pub(crate) fn area_points(bbox: [f64; 4], shape: Option<&Value>, n: usize) -> Vec<[f64; 2]> {
    let shape = shape.map(|f| polygons(&f["geometry"])).unwrap_or_default();
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let p =
                [bbox[0] + (bbox[2] - bbox[0]) * (i as f64 + 0.5) / n as f64, bbox[1] + (bbox[3] - bbox[1]) * (j as f64 + 0.5) / n as f64];
            if shape.is_empty() || shape.iter().any(|poly| poly.iter().filter(|r| in_ring(p, r)).count() % 2 == 1) {
                out.push(p);
            }
        }
    }
    out
}

/// A mosaic of `scenes` over the area's `points`, the first scene first: every item of the first,
/// then, item by item through the rest in order, each that covers ground not yet covered (a
/// five-hundredth of the points, 0.2%, or more). Then the items it passed over, to fill what
/// clouds leave (as many as the download's budget takes). Returns the items in that order, how
/// many of them are for new ground (the rest only fill), the dates used for new ground, and the
/// share of the points covered, in per cent.
pub(crate) fn fill_items(scenes: &[&Scene], points: &[[f64; 2]]) -> (Vec<Item>, usize, Vec<String>, f64) {
    let mut covered = vec![false; points.len()];
    let (mut items, mut extra, mut dates) = (Vec::new(), Vec::new(), Vec::new());
    let need = (points.len() / 500).max(1);
    for (n, s) in scenes.iter().enumerate() {
        let parts = s.parts();
        // Searches made before each footprint's item was kept: the date's footprints as one.
        let owned = s.owners.len() == s.footprints.len() && !s.owners.is_empty();
        let mut used = false;
        for (k, item) in parts.into_iter().enumerate() {
            let rings: Vec<&[[f64; 2]]> = s
                .footprints
                .iter()
                .enumerate()
                .filter(|(r, _)| if owned { s.owners.get(*r) == Some(&k) } else { k == 0 })
                .map(|(_, f)| f.as_slice())
                .collect();
            let new: Vec<usize> = (0..points.len()).filter(|i| !covered[*i] && rings.iter().any(|f| in_ring(points[*i], f))).collect();
            if n == 0 || new.len() >= need {
                new.into_iter().for_each(|i| covered[i] = true);
                items.push(item);
                used = true;
            } else {
                extra.push(item);
            }
        }
        if used {
            dates.push(s.date.clone());
        }
        if covered.iter().all(|c| *c) {
            break;
        }
    }
    let share = if points.is_empty() { 100.0 } else { 100.0 * covered.iter().filter(|c| **c).count() as f64 / points.len() as f64 };
    let core = items.len();
    items.extend(extra);
    (items, core, dates, share)
}

/// Whether a date's images cover (nearly) all of the study area.
pub(crate) const FULL_COVER: f64 = 98.0;

/// Each scene's cover of the study area, and the scenes ordered: those that cover all of it
/// first, then the clearest (or the newest, for radar).
pub(crate) fn rank_by_cover(scenes: &mut [Scene], a: &Area, optical: bool) {
    for s in scenes.iter_mut() {
        let fps: Vec<&[[f64; 2]]> = s.footprints.iter().map(Vec::as_slice).collect();
        s.cover = coverage(a.bbox, a.shape.as_ref(), &fps);
    }
    scenes.sort_by(|x, y| {
        let full = (y.cover >= FULL_COVER).cmp(&(x.cover >= FULL_COVER));
        if optical { full.then(x.cloud.total_cmp(&y.cloud)).then(y.date.cmp(&x.date)) } else { full.then(y.date.cmp(&x.date)) }
    });
}

/// Puts a new image above the other imagery and the filled areas, keeping the points, lines and
/// the study area's outline that sit at the top above it.
pub(crate) fn place_image(app: &mut RustGisApp, image: &str) {
    use rustgis_engine::data::GeometryType;
    let outline = app.ui.rslab.area_outline.clone();
    let to = app
        .session
        .map()
        .layers
        .iter()
        .filter(|l| l.name != image)
        .take_while(|l| l.name == outline || (!l.is_raster() && matches!(l.geometry_type(), GeometryType::Point | GeometryType::Polyline)))
        .count();
    let _ = app.run("layer.move", json!({"layer": image, "to": to}));
}

/// The image's size over `bbox` with cells of about `cell` metres: its columns and rows, and
/// the cell size it gets (larger when the area would be more than [`MAX_SIDE`] cells across).
pub(crate) fn grid(bbox: [f64; 4], cell: f64) -> (u32, u32, f64) {
    let lat = ((bbox[1] + bbox[3]) / 2.0).to_radians().cos().abs().max(0.1);
    let (w_m, h_m) = ((bbox[2] - bbox[0]) * 111_320.0 * lat, (bbox[3] - bbox[1]) * 111_320.0);
    let cell = cell.max(1.0);
    let longest = w_m.max(h_m) / cell;
    let cell = if longest > f64::from(MAX_SIDE) { w_m.max(h_m) / f64::from(MAX_SIDE) } else { cell };
    let side = |m: f64| ((m / cell).round() as u32).clamp(1, MAX_SIDE);
    (side(w_m), side(h_m), cell)
}

/// The part of the area's grid (`bbox`, `w` × `h` cells) that an item's box covers, snapped to
/// the grid's cells: its box and its columns and rows. None when they don't meet; the whole
/// grid when the item's box isn't known.
pub(crate) fn window(bbox: [f64; 4], (w, h): (u32, u32), item: Option<[f64; 4]>) -> Option<([f64; 4], u32, u32)> {
    let Some(ib) = item else { return Some((bbox, w, h)) };
    let (dx, dy) = ((bbox[2] - bbox[0]) / f64::from(w), (bbox[3] - bbox[1]) / f64::from(h));
    let col = |x: f64| ((x - bbox[0]) / dx).clamp(0.0, f64::from(w));
    let row = |y: f64| ((bbox[3] - y) / dy).clamp(0.0, f64::from(h));
    let (c0, c1) = (col(ib[0]).floor(), col(ib[2]).ceil());
    let (r0, r1) = (row(ib[3]).floor(), row(ib[1]).ceil());
    if c1 <= c0 || r1 <= r0 {
        return None;
    }
    let b = [bbox[0] + c0 * dx, bbox[3] - r1 * dy, bbox[0] + c1 * dx, bbox[3] - r0 * dy];
    Some((b, (c1 - c0) as u32, (r1 - r0) as u32))
}

/// How many of `items`, in order, are downloaded for the area's grid (`bbox`, `w` × `h`): as
/// many as fit the download's budget ([`MAX_GRIDS`], [`MAX_CELLS`]); those that miss the area
/// cost nothing.
pub(crate) fn items_read(items: &[Item], bbox: [f64; 4], (w, h): (u32, u32)) -> usize {
    let budget = (u64::from(w) * u64::from(h) * MAX_GRIDS).min(MAX_CELLS).max(u64::from(w) * u64::from(h));
    let mut used = 0u64;
    for (k, it) in items.iter().enumerate() {
        let cells = window(bbox, (w, h), it.3).map_or(0, |(_, ww, wh)| u64::from(ww) * u64::from(wh));
        if used + cells > budget {
            return k;
        }
        used += cells;
    }
    items.len()
}

/// The longest side of one download, in cells: an image of seven bands is at most some 15 MB.
pub(crate) const PIECE_SIDE: u32 = 1024;

/// A window of the grid (its box and columns and rows) in pieces of at most [`PIECE_SIDE`] cells
/// a side, as even as can be, on the same cells.
pub(crate) fn pieces((b, w, h): ([f64; 4], u32, u32)) -> Vec<([f64; 4], u32, u32)> {
    let (nx, ny) = (w.div_ceil(PIECE_SIDE).max(1), h.div_ceil(PIECE_SIDE).max(1));
    let (dx, dy) = ((b[2] - b[0]) / f64::from(w), (b[3] - b[1]) / f64::from(h));
    let cut = |n: u32, k: u32, of: u32| n * k / of;
    let mut out = Vec::new();
    for j in 0..ny {
        let (r0, r1) = (cut(h, j, ny), cut(h, j + 1, ny));
        for i in 0..nx {
            let (c0, c1) = (cut(w, i, nx), cut(w, i + 1, nx));
            let bx = [b[0] + f64::from(c0) * dx, b[3] - f64::from(r1) * dy, b[0] + f64::from(c1) * dx, b[3] - f64::from(r0) * dy];
            out.push((bx, c1 - c0, r1 - r0));
        }
    }
    out
}

/// One item's image over `bbox`: its assets, clipped and stacked by the data API.
#[cfg(test)]
pub(crate) fn image_url(dataset: Dataset, item: &str, bbox: [f64; 4], w: u32, h: u32, mask: bool) -> String {
    image_url_with(dataset, item, bbox, w, h, mask, None)
}

/// [`image_url`] for `extra`'s bands of the item instead of the dataset's own (with the same
/// quality band when masked).
pub(crate) fn image_url_with(dataset: Dataset, item: &str, bbox: [f64; 4], w: u32, h: u32, mask: bool, extra: Option<Extra>) -> String {
    let list = match extra {
        Some(e) => {
            let mut a = e.assets(dataset);
            if let Some(q) = dataset.assets(true).last().copied().filter(|_| mask && dataset.optical()) {
                a.push(q);
            }
            a
        }
        None => dataset.assets(mask),
    };
    let assets: String = list.iter().map(|a| format!("&assets={a}")).collect();
    format!(
        "{DATA}/{:.6},{:.6},{:.6},{:.6}/{w}x{h}.tif?collection={}&item={item}{assets}&return_mask=false",
        bbox[0],
        bbox[1],
        bbox[2],
        bbox[3],
        dataset.collection()
    )
}

/// The Cambodia 3D page for the middle of `bbox`, at most 4 × 4 km (the page builds up to 20 km²).
pub(crate) fn cambodia3d_url(bbox: [f64; 4]) -> String {
    let (cx, cy) = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0);
    let lat = cy.to_radians().cos().abs().max(0.1);
    let half_x = ((bbox[2] - bbox[0]) / 2.0).min(2_000.0 / (111_320.0 * lat)).max(0.0005);
    let half_y = ((bbox[3] - bbox[1]) / 2.0).clamp(0.0005, 2_000.0 / 111_320.0);
    format!("https://khgeo.github.io/cambodia-3d/#aoi={:.5},{:.5},{:.5},{:.5}", cx - half_x, cy - half_y, cx + half_x, cy + half_y)
}

/// The study area: its box, a short name (for layer names), its place name in the interface
/// language (for titles), and its shape as a GeoJSON feature when it has one of its own.
pub(crate) struct Area {
    pub(crate) bbox: [f64; 4],
    pub(crate) short: String,
    pub(crate) place: String,
    pub(crate) shape: Option<Value>,
}

pub(crate) fn area(app: &RustGisApp) -> Result<Area, String> {
    let st = &app.ui.rslab;
    let km = crate::khdata::khmer();
    let need = || tl!("Choose a province, or another kind of area above.").to_string();
    match st.area_kind {
        1 => {
            let e = rustgis_engine::cmd::workspace::view_extent(&app.session);
            if e.is_empty() {
                return Err(tl!("The map has no view yet.").to_string());
            }
            Ok(Area {
                bbox: [e.min_x.max(-180.0), e.min_y.max(-90.0), e.max_x.min(180.0), e.max_y.min(90.0)],
                short: "view".into(),
                place: String::new(),
                shape: None,
            })
        }
        3 => {
            let [w, s, e, n] = st.bbox;
            if !(w < e && s < n && [w, s, e, n].iter().all(|v| v.is_finite()) && w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0) {
                return Err(tl!("Draw a box on the map, or type its west, south, east and north.").to_string());
            }
            Ok(Area { bbox: st.bbox, short: "box".into(), place: String::new(), shape: None })
        }
        5 => {
            if st.polygon.len() < 3 {
                return Err(tl!("Draw a polygon on the map: tap its corners, then Use the Polygon.").to_string());
            }
            let mut ring: Vec<[f64; 2]> = st.polygon.clone();
            if let Some(first) = ring.first().copied() {
                ring.push(first);
            }
            let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for [x, y] in &ring {
                (w, s, e, n) = (w.min(*x), s.min(*y), e.max(*x), n.max(*y));
            }
            let feature =
                json!({"type": "Feature", "properties": {"name": "polygon"}, "geometry": {"type": "Polygon", "coordinates": [ring]}});
            Ok(Area { bbox: [w, s, e, n], short: "polygon".into(), place: String::new(), shape: Some(feature) })
        }
        4 => {
            // The national boundary (ADM0), the Tonle Sap lake inside it.
            let country: Value = serde_json::from_str(rustgis_engine::sample::CAMBODIA_COUNTRY).map_err(|e| e.to_string())?;
            let feature = country["features"].get(0).cloned().unwrap_or(country);
            let bbox = crate::khdata::bbox(&feature).ok_or_else(need)?;
            Ok(Area {
                bbox,
                short: "Cambodia".into(),
                place: if km { "ព្រះរាជាណាចក្រកម្ពុជា".into() } else { "Cambodia".into() },
                shape: Some(feature),
            })
        }
        2 => {
            let l = app.session.map().layer_by_name(&st.area_layer).ok_or_else(|| tl!("Choose a polygon layer.").to_string())?;
            let e = l.dataset.extent();
            if e.is_empty() {
                return Err(tl!("Choose a polygon layer.").to_string());
            }
            Ok(Area { bbox: [e.min_x, e.min_y, e.max_x, e.max_y], short: l.name.replace(' ', "_"), place: l.name.clone(), shape: None })
        }
        _ => {
            if st.province.is_empty() {
                // No province (a project from before the area was kept, say): the study area the
                // lab put on the map, when it is there.
                let outline = if st.area_outline.is_empty() { tl!("Study area").to_string() } else { st.area_outline.clone() };
                let l =
                    app.session.map().layer_by_name(&outline).or_else(|| app.session.map().layer_by_name("Study area")).ok_or_else(need)?;
                let e = l.dataset.extent();
                if e.is_empty() {
                    return Err(need());
                }
                return Ok(Area { bbox: [e.min_x, e.min_y, e.max_x, e.max_y], short: "area".into(), place: l.name.clone(), shape: None });
            }
            let prov = crate::khdata::provinces().into_iter().find(|p| p.0 == st.province).ok_or_else(need)?;
            let prov_place = if km {
                if prov.0 == "Phnom Penh" { format!("រាជធានី{}", prov.1) } else { format!("ខេត្ត{}", prov.1) }
            } else {
                prov.0.clone()
            };
            let commune = st.communes.as_ref().and_then(|c| c.iter().find(|c| c.0 == st.commune)).filter(|_| !st.commune.is_empty());
            let district = (!st.district.is_empty())
                .then(|| crate::khdata::districts(&st.province).into_iter().find(|d| d.0 == st.district))
                .flatten();
            let kind = |f: &Value, d: &str| f["properties"]["type_km"].as_str().filter(|k| !k.is_empty()).unwrap_or(d).to_string();
            let (name, feature, place) = match (commune, district) {
                (Some(c), Some(d)) => {
                    let place = if km {
                        format!("{}{} {}{} {prov_place}", c.2, c.1, kind(&d.3, "ស្រុក"), d.1)
                    } else {
                        format!("{} commune, {} district, {}", c.0, d.0, prov.0)
                    };
                    (c.0.clone(), c.3.clone(), place)
                }
                (_, Some(d)) => {
                    let place = if km {
                        format!("{}{} {prov_place}", kind(&d.3, "ស្រុក"), d.1)
                    } else {
                        format!("{} district, {}", d.0, prov.0)
                    };
                    (d.0.clone(), d.3.clone(), place)
                }
                _ => (prov.0.clone(), prov.3.clone(), prov_place),
            };
            let bbox = crate::khdata::bbox(&feature).ok_or_else(need)?;
            Ok(Area { bbox, short: name.replace(' ', "_"), place, shape: Some(feature) })
        }
    }
}

pub(crate) fn fetch(url: &str) -> Answer {
    let slot: Answer = Slot::default();
    let land = slot.clone();
    cache::download(url, Box::new(move |r| *land.lock().unwrap_or_else(|e| e.into_inner()) = Some(r)));
    slot
}

pub(crate) fn say(app: &mut RustGisApp, ok: bool, line: String) {
    crate::console::push(app, crate::console::Item::Text { ok, text: line.clone() });
    let log = &mut app.ui.rslab.log;
    log.push((ok, line));
    if log.len() > 10 {
        log.remove(0);
    }
}

pub(crate) fn keep_result(app: &mut RustGisApp, key: &'static str, v: Value) {
    app.ui.rslab.results.retain(|r| r.0 != key);
    app.ui.rslab.results.push((key, v));
}

pub(crate) fn result<'a>(app: &'a RustGisApp, key: &str) -> Option<&'a Value> {
    app.ui.rslab.results.iter().find(|r| r.0 == key).map(|r| &r.1)
}

pub(crate) fn start_chain(app: &mut RustGisApp, title: String, steps: Vec<Step>, finished: String) {
    if app.ui.rslab.chain.is_some() || crate::analysispane::background_job(app).is_some() {
        return say(app, false, tl!("Another step is still running: wait for it, or cancel it.").to_string());
    }
    let total = steps.len();
    app.ui.rslab.chain =
        Some(Chain { place: None, title, steps: steps.into(), waiting: None, done: 0, total, finished, retried: Vec::new() });
}

pub(crate) fn layer_ready(app: &RustGisApp, name: &str) -> bool {
    app.session.map().layer_by_name(name).is_some_and(|l| l.raster.as_ref().is_none_or(|r| r.data.is_some()))
}

/// Moves the run of steps on: lands what a step made, starts the next.
pub(crate) fn drive(app: &mut RustGisApp) {
    let Some(mut chain) = app.ui.rslab.chain.take() else { return };
    if let Some((s, idle)) = chain.waiting.take() {
        if s.makes.as_deref().is_some_and(|n| layer_ready(app, n)) {
            if let Some(key) = s.keep
                && let Some(v) = app.workflow.result.clone()
            {
                keep_result(app, key, v);
            }
            chain.done += 1;
        } else {
            // A download that failed: tried again once (a connection dropped on the way, a busy
            // server), then the run stops, saying why.
            let failed = s.makes.as_deref().and_then(|n| {
                let i = app.ui.failed_adds.iter().position(|(f, _)| f == n)?;
                Some(app.ui.failed_adds.remove(i))
            });
            if let Some((name, why)) = failed {
                if chain.retried.contains(&name) {
                    return say(app, false, crate::i18n::fmt("{why} (tried twice): try again, or a smaller area.", &[("why", &why)]));
                }
                chain.retried.push(name);
                say(app, true, tl!("A download was cut off: trying it again.").to_string());
                chain.steps.push_front(s);
                app.ui.rslab.chain = Some(chain);
                return drive(app);
            }
            // A background step that stopped without its layer failed (its error was said).
            let running = crate::analysispane::background_job(app).is_some();
            if let Some(e) = app.workflow.error.take() {
                return say(app, false, e);
            }
            let idle = if s.background && !running { idle + 1 } else { 0 };
            if idle > 20 {
                return say(app, false, crate::i18n::fmt("{step} stopped: see Messages.", &[("step", &s.command)]));
            }
            chain.waiting = Some((s, idle));
            app.ui.rslab.chain = Some(chain);
            return;
        }
    }
    while let Some(s) = chain.steps.pop_front() {
        app.workflow.error = None;
        app.workflow.result = None;
        // A failure noted for an earlier run's layer of the same name isn't this one's.
        if let Some(n) = &s.makes {
            app.ui.failed_adds.retain(|(f, _)| f != n);
        }
        if s.background {
            crate::analysispane::run_quietly(app, &s.command, s.params.clone());
        } else {
            match app.run(&s.command, s.params.clone()) {
                Ok(v) => {
                    if let Some(key) = s.keep {
                        keep_result(app, key, v);
                    }
                }
                Err(e) => return say(app, false, e),
            }
        }
        if s.makes.is_some() {
            if let Some(e) = app.workflow.error.take() {
                return say(app, false, e);
            }
            chain.waiting = Some((s, 0));
            app.ui.rslab.chain = Some(chain);
            return;
        }
        chain.done += 1;
    }
    if let Some(image) = chain.place.take() {
        place_image(app, &image);
    }
    app.map.invalidate();
    let finished = std::mem::take(&mut chain.finished);
    if !finished.is_empty() {
        say(app, true, finished);
    }
}

pub(crate) fn search(app: &mut RustGisApp) {
    let a = match area(app) {
        Ok(a) => a,
        Err(e) => return say(app, false, e),
    };
    let st = &mut app.ui.rslab;
    let url = search_url(st.dataset, a.bbox, &st.start, &st.end, st.cloud);
    st.search = Some((fetch(&url), st.dataset));
    st.scenes.clear();
    st.picked = None;
}

/// Downloads the date picked (or a composite of the clearest dates), each item on the area's
/// grid, then merges them, clips the image to the area's shape and styles it.
pub(crate) fn download(app: &mut RustGisApp) {
    let a = match area(app) {
        Ok(a) => a,
        Err(e) => return say(app, false, e),
    };
    let st = &app.ui.rslab;
    let Some(first) = st.picked.and_then(|i| st.scenes.get(i)).cloned() else {
        return say(app, false, tl!("Search, then pick a date.").to_string());
    };
    let ds = st.scenes_of;
    let composite = if ds.dated() { st.composite.round().clamp(1.0, 8.0) as usize } else { 1 };
    // The picked date, then the clearest others, for a composite.
    let mut chosen = vec![first.clone()];
    chosen.extend(st.scenes.iter().filter(|s| s.date != first.date).take(composite - 1).cloned());
    // A date that covers only part of a large area: the next clearest dates fill the rest (the
    // picked date first wherever it has pixels), tile by tile, as a mosaic rather than a median.
    let mut filled = false;
    let mut short_of: Option<f64> = None;
    let mut fill: Option<Vec<Item>> = None;
    // The items that must be read: all, but for a mosaic only those that cover new ground.
    let mut needed: Option<usize> = None;
    if composite == 1 && ds.dated() && first.cover < FULL_COVER {
        let points = area_points(a.bbox, a.shape.as_ref(), 64);
        let order: Vec<&Scene> = std::iter::once(&first).chain(st.scenes.iter().filter(|s| s.date != first.date)).collect();
        let (items, core, dates, cover) = fill_items(&order, &points);
        needed = Some(core);
        if cover < FULL_COVER {
            short_of = Some(cover);
        }
        chosen = order.iter().filter(|s| dates.contains(&s.date)).map(|s| (*s).clone()).collect();
        filled = chosen.len() > 1;
        fill = Some(items);
    }
    let median = chosen.len() > 1 && !filled;
    let mask = st.mask && ds.optical();
    let (w, h, cell) = grid(a.bbox, st.cell);
    let date = if filled {
        format!("{}_filled", first.date)
    } else if chosen.len() > 1 {
        let mut d: Vec<&str> = chosen.iter().map(|s| s.date.as_str()).collect();
        d.sort_unstable();
        format!("{}_to_{}_median", d.first().unwrap_or(&""), d.last().unwrap_or(&""))
    } else {
        first.date.replace('—', "all")
    };
    let image = fresh(app, &format!("{}_{}_{}", ds.short(), date, a.short));
    let items: Vec<Item> = fill.unwrap_or_else(|| chosen.iter().flat_map(Scene::parts).collect());
    let clip = st.clip && (a.shape.is_some() || st.area_kind == 2);
    let area_layer = if a.shape.is_some() { String::new() } else { st.area_layer.clone() };
    let slope = st.slope;
    if cell > st.cell * 1.01 {
        say(
            app,
            true,
            crate::i18n::fmt(
                "The area is large: cells of {m} m (at most {n} across).",
                &[("m", &format!("{cell:.0}")), ("n", &MAX_SIDE.to_string())],
            ),
        );
    }
    let read = items_read(&items, a.bbox, (w, h));
    if read < needed.unwrap_or(items.len()) {
        say(
            app,
            false,
            crate::i18n::fmt(
                "{n} items cover the area; the first {k} are read.",
                &[("n", &items.len().to_string()), ("k", &read.to_string())],
            ),
        );
    }
    if filled {
        let others: Vec<&str> = chosen.iter().skip(1).map(|s| s.date.as_str()).collect();
        say(
            app,
            true,
            crate::i18n::fmt(
                "{date} covers {p}% of the area: {others} fill the rest.",
                &[("date", &first.date), ("p", &format!("{:.0}", first.cover)), ("others", &others.join(", "))],
            ),
        );
    }
    if let Some(p) = short_of {
        say(
            app,
            false,
            crate::i18n::fmt(
                "The dates found cover {p}% of the area: search a longer period, or allow more cloud, for the rest.",
                &[("p", &format!("{p:.0}"))],
            ),
        );
    }
    let mut steps = image_steps(app, ds, &items, &a, &image, (w, h), mask, median, clip.then_some(area_layer.as_str()));
    if ds.optical() {
        steps.push(step("raster.bands", json!({"layer": image, "red": 3, "green": 2, "blue": 1})));
        steps.push(step("raster.stretch", json!({"layer": image, "type": "percentClip", "low": 2, "high": 2})));
    } else if ds == Dataset::Sentinel1 {
        steps.push(step("raster.bands", json!({"layer": image, "red": 1, "green": 2, "blue": 1})));
        steps.push(step("raster.stretch", json!({"layer": image, "type": "percentClip", "low": 2, "high": 2})));
    }
    let classes = ds.classes();
    if !classes.is_empty() {
        steps.extend(class_steps(&image, classes));
    }
    if ds == Dataset::Dem && slope {
        let s = format!("{image}_slope");
        steps.push(makes("raster.function", json!({"layer": image, "function": "slope", "name": s}), &s));
    }
    steps.push(step("layer.zoomTo", json!({"layer": image})));
    let finished = if ds.optical() {
        crate::i18n::fmt("{name} is ready: six bands of reflectance (Blue, Green, Red, NIR, SWIR1, SWIR2).", &[("name", &image)])
    } else {
        crate::i18n::fmt("{name} is ready.", &[("name", &image)])
    };
    // Titles follow the area and the date.
    let year: String = date.chars().take(4).collect();
    let title = auto_title(&a.place, &year, !classes.is_empty(), crate::khdata::khmer());
    let st = &mut app.ui.rslab;
    if classes.is_empty() {
        st.image = image.clone();
        st.made[0] = image.clone();
    } else {
        st.class_map = image.clone();
        st.class_map_from.clear();
        st.training_map = image.clone();
    }
    if ds.optical() {
        st.rgb = [3, 2, 1];
    }
    st.title = title;
    start_chain(app, tl!("Downloading imagery").to_string(), steps, finished);
    if let Some(c) = app.ui.rslab.chain.as_mut() {
        c.place = Some(image);
    }
}

/// The steps that download `items` (id, scale, offset) of `ds` over the area on a `w` × `h` grid,
/// merge them into `image` (the median when `median`; clouds masked when `mask`), clip it to the
/// area's shape when `clip` (the area's own, or a polygon layer named) and take away the pieces.
#[expect(clippy::too_many_arguments, reason = "each argument is a separate setting of the one call")]
pub(crate) fn image_steps(
    app: &RustGisApp,
    ds: Dataset,
    items: &[Item],
    a: &Area,
    image: &str,
    (w, h): (u32, u32),
    mask: bool,
    median: bool,
    clip: Option<&str>,
) -> Vec<Step> {
    image_steps_with(app, ds, items, a, image, (w, h), mask, median, clip, None)
}

/// [`image_steps`] for `extra`'s bands of the items instead of the dataset's own.
#[expect(clippy::too_many_arguments, reason = "each argument is a separate setting of the one call")]
pub(crate) fn image_steps_with(
    app: &RustGisApp,
    ds: Dataset,
    items: &[Item],
    a: &Area,
    image: &str,
    (w, h): (u32, u32),
    mask: bool,
    median: bool,
    clip: Option<&str>,
    extra: Option<Extra>,
) -> Vec<Step> {
    let full = format!("{image}_full");
    let clip_layer = clip.map(str::to_string);
    let clip = clip.is_some();
    let chosen_many = median;
    let (scale, offset) = extra.and_then(Extra::scale).unwrap_or_else(|| items.first().map_or((1.0, 0.0), |i| (i.1, i.2)));
    let band_names = extra.map_or_else(|| ds.band_names(), Extra::names);
    let mut steps = Vec::new();
    let mut parts = Vec::new();
    for (item, _, _, item_box) in items.iter().take(items_read(items, a.bbox, (w, h))) {
        // Only the item's part of the area, on the area's grid (a tile at the corner of a
        // province is a corner's download, not the province's), in pieces of at most
        // PIECE_SIDE cells a side: each a download a slow connection carries through.
        let Some(window) = window(a.bbox, (w, h), *item_box) else { continue };
        for (piece, pw, ph) in pieces(window) {
            let part = format!("{image}_part{}", parts.len() + 1);
            let url = image_url_with(ds, item, piece, pw, ph, mask, extra);
            steps.push(Step {
                command: "ui.addUrl".into(),
                params: json!({"url": url, "name": part, "whole": true}),
                makes: Some(part.clone()),
                background: false,
                keep: None,
            });
            parts.push(part);
        }
    }
    let merged = if clip { full.clone() } else { image.to_string() };
    let (first_part, rest) = parts.split_first().map(|(f, r)| (f.clone(), r.to_vec())).unwrap_or_default();
    let mut merge = json!({
        "layer": first_part, "operation": "merge", "layers": rest, "scale": scale, "offset": offset,
        "bandNames": band_names, "combine": if chosen_many { "median" } else { "first" }, "name": merged,
        "grid": {"extent": a.bbox, "width": w, "height": h},
    });
    if let Some(n) = ds.nodata() {
        merge["nodata"] = json!(n);
    }
    if mask {
        // The quality band comes after the bands read.
        merge["maskBand"] = json!(band_names.len() + 1);
        if ds == Dataset::Sentinel2 {
            // Scene classes: no data, saturated, cloud shadow, medium and high cloud, cirrus.
            merge["maskValues"] = json!([0, 1, 3, 8, 9, 10]);
        } else {
            // QA_PIXEL bits: fill, dilated cloud, cirrus, cloud, cloud shadow.
            merge["maskBits"] = json!([0, 1, 2, 3, 4]);
        }
    }
    if ds == Dataset::Sentinel1 {
        merge["decibels"] = json!(true);
    }
    let mut m = makes("raster.process", merge, &merged);
    m.keep = Some("merge");
    steps.push(m);
    let mut leftovers = parts.clone();
    if clip {
        let polygon = match &a.shape {
            Some(f) => {
                let layer = format!("AOI_{}", a.short);
                let fc = json!({"type": "FeatureCollection", "features": [f]});
                if app.session.map().layer_by_name(&layer).is_none() {
                    steps.push(step(
                        "layer.addDataText",
                        json!({"fileName": format!("{layer}.geojson"), "text": fc.to_string(), "name": layer}),
                    ));
                    // Only the clip's shape: an outline, hidden, so it never covers the image.
                    steps.push(step("layer.color", json!({"layer": layer, "color": "#00000000"})));
                    steps.push(step("layer.outline", json!({"layer": layer, "color": "#7E57C2", "width": 1.2})));
                    steps.push(step("layer.visibility", json!({"layer": layer, "visible": false})));
                }
                layer
            }
            None => clip_layer.clone().unwrap_or_default(),
        };
        steps.push(makes(
            "raster.process",
            json!({"layer": full, "operation": "clip", "polygon": polygon, "selectedOnly": false, "name": image}),
            image,
        ));
        leftovers.push(full.clone());
    }
    steps.push(step("layer.remove", json!({"layer": leftovers})));
    steps
}

/// A map's title from its place and year, as LEE RS Lab makes it.
pub(crate) fn auto_title(place: &str, year: &str, land_cover: bool, km: bool) -> String {
    let year_ok = year.len() == 4 && year.chars().all(|c| c.is_ascii_digit());
    if km {
        let digits: String = year.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect();
        let mut t = if land_cover {
            "ផែនទីការប្រើប្រាស់ដី និងគម្របដី".to_string()
        } else {
            "ផែនទីរូបភាពផ្កាយរណប".to_string()
        };
        if !place.is_empty() {
            t.push_str(&format!(" {place}"));
        }
        if year_ok {
            t.push_str(&format!(" ឆ្នាំ{digits}"));
        }
        t
    } else {
        let mut t = if land_cover { "Land use and land cover map".to_string() } else { "Satellite image map".to_string() };
        if !place.is_empty() {
            t.push_str(&format!(" of {place}"));
        }
        if year_ok {
            t.push_str(&format!(", {year}"));
        }
        t
    }
}

/// Lands the search, and moves the run of steps on.
pub fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    if let Some((slot, ds)) = &app.ui.rslab.search {
        let ds = *ds;
        let landed = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        match landed {
            None => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Some(r) => {
                app.ui.rslab.search = None;
                match r.and_then(|b| scenes(ds, &b)) {
                    Ok(mut found) => {
                        if let Ok(a) = area(app) {
                            rank_by_cover(&mut found, &a, ds.optical());
                        }
                        let text = crate::i18n::fmt("{n} date(s) found.", &[("n", &found.len().to_string())]);
                        app.ui.rslab.picked = (!found.is_empty()).then_some(0);
                        app.ui.rslab.scenes = found;
                        app.ui.rslab.scenes_of = ds;
                        say(app, true, text);
                    }
                    Err(e) => say(app, false, e),
                }
            }
        }
    }
    if app.ui.rslab.topo.is_some() {
        topo_poll(app, ctx);
    }
    if app.ui.rslab.chain.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        drive(app);
    }
}

/// The searches of [`sat_to_topo`], one after another: the image, then the land cover it learns
/// from, then the elevation model.
pub(crate) enum TopoRun {
    Image(Answer),
    Cover(Answer, Scene),
    Dem(Answer, Scene, Scene),
    /// 3D Relief with no DEM: the Copernicus DEM's tiles over the area searched, then
    /// downloaded and the 3D map made from it (`map.relief3d`'s parameters).
    Relief(Answer, Area, Value),
}

/// Sat2Topo, as Sarath's plugin makes a topographic map from an image, here from the latest
/// clear Sentinel-2 image of the study area: a classifier learns the land cover from ESA
/// WorldCover over the image's six bands, the classes are cleaned up and made polygons; the
/// Copernicus DEM gives contours and a hillshade; a province or district gets OpenStreetMap
/// roads, rivers, villages, schools, health and pagodas; and the whole map is styled as one
/// topographic map.
pub(crate) fn sat_to_topo(app: &mut RustGisApp) {
    if app.ui.rslab.topo.is_some() || app.ui.rslab.chain.is_some() {
        return say(app, false, tl!("Another step is still running: wait for it, or cancel it.").to_string());
    }
    let a = match area(app) {
        Ok(a) => a,
        Err(e) => return say(app, false, e),
    };
    let url = search_url(Dataset::Sentinel2, a.bbox, &crate::stacui::days_ago(150), &crate::stacui::days_ago(0), 40.0);
    app.ui.rslab.topo = Some(TopoRun::Image(fetch(&url)));
    say(app, true, tl!("Topographic map: looking for the latest clear Sentinel-2 image…").to_string());
}

fn topo_poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let landed = match &app.ui.rslab.topo {
        Some(TopoRun::Image(a) | TopoRun::Cover(a, _) | TopoRun::Dem(a, _, _) | TopoRun::Relief(a, _, _)) => {
            a.lock().unwrap_or_else(|e| e.into_inner()).take()
        }
        None => return,
    };
    let Some(r) = landed else {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        return;
    };
    let Some(run) = app.ui.rslab.topo.take() else { return };
    // 3D Relief's DEM is for its own area, not the study area's.
    let run = match run {
        TopoRun::Relief(_, a, q) => return relief_chain(app, r, &a, q),
        run => run,
    };
    let a = match area(app) {
        Ok(a) => a,
        Err(e) => return say(app, false, e),
    };
    match run {
        TopoRun::Image(_) => match r.and_then(|b| scenes(Dataset::Sentinel2, &b)) {
            Ok(found) => {
                // The latest date with little cloud over the area, else the clearest.
                let pick = found.iter().filter(|s| s.cloud <= 15.0).max_by(|x, y| x.date.cmp(&y.date)).or_else(|| found.first()).cloned();
                let Some(image) = pick else {
                    return say(app, false, tl!("No Sentinel-2 image of the area in the last five months: try another area.").to_string());
                };
                say(
                    app,
                    true,
                    crate::i18n::fmt(
                        "Topographic map: the image of {date} ({cloud}% cloud).",
                        &[("date", &image.date), ("cloud", &format!("{:.0}", image.cloud))],
                    ),
                );
                let url = search_url(Dataset::WorldCover, a.bbox, "", "", 100.0);
                app.ui.rslab.topo = Some(TopoRun::Cover(fetch(&url), image));
            }
            Err(e) => say(app, false, e),
        },
        TopoRun::Cover(_, image) => match r.and_then(|b| scenes(Dataset::WorldCover, &b)) {
            Ok(found) => {
                let Some(cover) = found.into_iter().next() else {
                    return say(app, false, tl!("ESA WorldCover has no tile over the area.").to_string());
                };
                let url = search_url(Dataset::Dem, a.bbox, "", "", 100.0);
                app.ui.rslab.topo = Some(TopoRun::Dem(fetch(&url), image, cover));
            }
            Err(e) => say(app, false, e),
        },
        TopoRun::Relief(..) => {}
        TopoRun::Dem(_, image, cover) => {
            // Without an elevation model, the map has no contours or relief (said).
            let dem = r.and_then(|b| scenes(Dataset::Dem, &b)).ok().and_then(|f| f.into_iter().next());
            if dem.is_none() {
                say(
                    app,
                    false,
                    tl!("The Copernicus DEM has no tile over the area: the map is made without contours and relief.").to_string(),
                );
            }
            topo_chain(app, &a, &image, &cover, dem.as_ref());
        }
    }
}

fn topo_chain(app: &mut RustGisApp, a: &Area, image_scene: &Scene, cover_scene: &Scene, dem_scene: Option<&Scene>) {
    let st = &app.ui.rslab;
    let clip = st.clip && (a.shape.is_some() || st.area_kind == 2);
    let area_layer = if a.shape.is_some() { String::new() } else { st.area_layer.clone() };
    let clip_to = clip.then_some(area_layer.as_str());
    let items = Scene::parts;
    let (w, h, _) = grid(a.bbox, 10.0);
    let image = fresh(app, &format!("S2_{}_{}", image_scene.date, a.short));
    let cover = fresh(app, &format!("WorldCover_{}", a.short));
    let mut steps = image_steps(app, Dataset::Sentinel2, &items(image_scene), a, &image, (w, h), true, false, clip_to);
    steps.push(step("raster.bands", json!({"layer": image, "red": 3, "green": 2, "blue": 1})));
    steps.push(step("raster.stretch", json!({"layer": image, "type": "percentClip", "low": 2, "high": 2})));
    steps.extend(image_steps(app, Dataset::WorldCover, &items(cover_scene), a, &cover, (w, h), false, false, clip_to));
    let names: serde_json::Map<String, Value> = WORLDCOVER.iter().map(|(v, n)| (v.to_string(), json!(n))).collect();
    steps.push(step("raster.classNames", json!({"layer": cover, "names": names})));
    // The land cover learnt from WorldCover over the image, cleaned up, as polygons.
    let learnt = fresh(app, &format!("{image}_classes"));
    let clean = fresh(app, &format!("{image}_landcover"));
    let mut learn = makes(
        "raster.classifySupervised",
        json!({"layer": image, "trainingRaster": cover, "method": "randomForest", "option": 50, "perClass": 1000, "bands": [1, 2, 3, 4, 5, 6], "library": "improve", "place": a.place, "name": learnt}),
        &learnt,
    );
    learn.keep = Some("training");
    steps.push(learn);
    steps.push(step("raster.classNames", json!({"layer": learnt, "names": names})));
    steps.push(makes("raster.sieve", json!({"layer": learnt, "minPixels": 8, "majority": 3, "name": clean}), &clean));
    steps.push(step("raster.classNames", json!({"layer": clean, "names": names})));
    let polygons = fresh(app, &format!("Land cover {}", image_scene.date));
    steps.push(step("raster.toPolygons", json!({"layer": clean, "minPixels": 8, "name": polygons})));
    steps.push(step("layer.remove", json!({"layer": [learnt]})));
    // Contours and relief from the elevation model.
    if let Some(d) = dem_scene {
        let dem = fresh(app, &format!("DEM_{}", a.short));
        let (dw, dh, _) = grid(a.bbox, 30.0);
        steps.extend(image_steps(app, Dataset::Dem, &items(d), a, &dem, (dw, dh), false, false, clip_to));
        steps.push(step("raster.contours", json!({"layer": dem, "name": format!("Contours {}", a.short)})));
        steps.push(step("raster.spotHeights", json!({"layer": dem, "name": format!("Spot heights {}", a.short)})));
        let shade = fresh(app, &format!("Hillshade {}", a.short));
        steps.push(makes("raster.function", json!({"layer": dem, "function": "hillshade", "zFactor": 2, "name": shade}), &shade));
        steps.push(step("layer.blend", json!({"layer": shade, "mode": "multiply"})));
        steps.push(step("layer.transparency", json!({"layer": shade, "value": 45})));
        steps.push(step("layer.visibility", json!({"layer": dem, "visible": false})));
    }
    steps.push(step("map.topoStyle", json!({"lang": crate::khdata::lang()})));
    // Roads, rivers, villages and the rest from OpenStreetMap for a province or district, in the
    // background, the map styled again when they land.
    if st_area_named(app) {
        let st = &app.ui.rslab;
        let themes = vec!["roads", "water", "places", "schools", "health", "worship"];
        let district = !st.district.is_empty();
        steps.push(step("ui.cambodiaThemes", json!({"province": st.province, "district": st.district, "themes": themes, "topo": true})));
        // A district's buildings too, from Overture (Google, Microsoft and OpenStreetMap
        // footprints together); a province has too many to read at once.
        if district {
            steps.push(step("layer.zoomTo", json!({"layer": image})));
            steps.push(step("ui.overtureInView", json!({"theme": "buildings", "type": "building", "topo": true})));
        }
    }
    steps.push(step("layer.zoomTo", json!({"layer": image})));
    // The area's outline is added once, however many downloads clip to it.
    let mut added: Vec<String> = Vec::new();
    steps.retain(|s| {
        if s.command != "layer.addDataText" {
            return true;
        }
        let name = s.params["name"].as_str().unwrap_or("").to_string();
        if added.contains(&name) {
            return false;
        }
        added.push(name);
        true
    });
    app.ui.rslab.image = image.clone();
    app.ui.rslab.class_map = clean;
    app.ui.rslab.class_map_from = "supervised".into();
    let place = a.place.clone();
    let year: String = image_scene.date.chars().take(4).collect();
    app.ui.rslab.title = topo_title(&place, &year, crate::khdata::khmer());
    let done = crate::i18n::fmt(
        "Topographic map of {date} is ready: land cover, contours, relief and the map styled. Tab 6 makes its layout.",
        &[("date", &image_scene.date)],
    );
    start_chain(app, tl!("Making the topographic map").to_string(), steps, done);
}

/// Whether the study area is a province or district (OpenStreetMap themes load for those).
fn st_area_named(app: &RustGisApp) -> bool {
    app.ui.rslab.area_kind == 0 && !app.ui.rslab.province.is_empty() && app.ui.rslab.commune.is_empty()
}

fn topo_title(place: &str, year: &str, km: bool) -> String {
    let year_ok = year.len() == 4 && year.chars().all(|c| c.is_ascii_digit());
    if km {
        let digits: String = year.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect();
        let mut t = "ផែនទីសណ្ឋានដី".to_string();
        if !place.is_empty() {
            t.push_str(&format!(" {place}"));
        }
        if year_ok {
            t.push_str(&format!(" ឆ្នាំ{digits}"));
        }
        t
    } else {
        let mut t = "Topographic map".to_string();
        if !place.is_empty() {
            t.push_str(&format!(" of {place}"));
        }
        if year_ok {
            t.push_str(&format!(", {year}"));
        }
        t
    }
}

pub(crate) fn want_communes(app: &mut RustGisApp) {
    let st = &mut app.ui.rslab;
    st.commune.clear();
    st.communes = (!st.district.is_empty()).then(|| crate::khdata::communes(&st.province, &st.district));
}

pub(crate) fn rasters(app: &RustGisApp) -> Vec<String> {
    app.session.map().layers.iter().filter(|l| l.is_raster()).map(|l| l.name.clone()).collect()
}

pub(crate) fn vectors(app: &RustGisApp, polygons_only: bool) -> Vec<String> {
    use rustgis_engine::data::GeometryType;
    app.session
        .map()
        .layers
        .iter()
        .filter(|l| !l.is_raster() && (!polygons_only || l.geometry_type() == GeometryType::Polygon))
        .map(|l| l.name.clone())
        .collect()
}

pub(crate) fn fields(app: &RustGisApp, layer: &str) -> Vec<String> {
    app.session.map().layer_by_name(layer).map(|l| l.dataset.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default()
}

pub(crate) fn band_count(app: &RustGisApp, layer: &str) -> usize {
    app.session.map().layer_by_name(layer).and_then(|l| l.raster.as_ref()?.data.as_ref().map(|d| d.bands.len())).unwrap_or(0)
}

/// A name no layer has yet: `base`, or `base_2`, `base_3`…
pub(crate) fn fresh(app: &RustGisApp, base: &str) -> String {
    let taken = |n: &str| app.session.map().layer_by_name(n).is_some();
    if !taken(base) {
        return base.to_string();
    }
    (2..1000).map(|i| format!("{base}_{i}")).find(|n| !taken(n)).unwrap_or_else(|| format!("{base}_new"))
}

/// A layer chooser. An empty choice takes the first; a choice not (or not yet) on the map is kept.
pub(crate) fn pick(ui: &mut Ui, id: &str, label: &str, value: &mut String, options: &[String]) {
    if value.is_empty()
        && let Some(first) = options.first()
    {
        value.clone_from(first);
    }
    ui.horizontal(|ui| {
        ui.label(tl!(label));
        // As wide as the row has room for (at most 190), so it never runs past the panel.
        let w = (ui.available_width() - 24.0).clamp(80.0, 190.0);
        egui::ComboBox::from_id_salt(id).selected_text(value.as_str()).width(w).truncate().show_ui(ui, |ui| {
            for o in options {
                ui.selectable_value(value, o.clone(), o.as_str());
            }
        });
    });
}

pub(crate) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!(text)).strong());
}

/// Runs one command that makes `layer`, as a run of one step.
pub(crate) fn run_one(app: &mut RustGisApp, title: &str, command: &str, mut p: Value, layer: &str, keep: Option<&'static str>) -> String {
    let layer = fresh(app, layer);
    p["name"] = json!(layer);
    let mut s = makes(command, p, &layer);
    s.keep = keep;
    let done = crate::i18n::fmt("{name} is ready.", &[("name", &layer)]);
    start_chain(app, tl!(title).to_string(), vec![s], done);
    layer
}

/// A layer 1 Data's card 5 made, listed (ticked) in card 6 to combine.
fn add_derived(app: &mut RustGisApp, name: String) {
    let d = &mut app.ui.rslab.derived;
    d.retain(|(n, _)| *n != name);
    d.push((name, true));
}

/// A step whose answer is kept under `key` (shown in the lab).
pub(crate) fn keep_step(command: &str, params: Value, key: &'static str) -> Step {
    let mut s = step(command, params);
    s.keep = Some(key);
    s
}

pub(crate) fn now(app: &mut RustGisApp, command: &str, p: Value) -> Option<Value> {
    match app.run(command, p) {
        Ok(v) => {
            app.map.invalidate();
            Some(v)
        }
        Err(e) => {
            say(app, false, e);
            None
        }
    }
}

/// The ways to choose a study area, in the order shown: (kind, label, what it is).
const AREA_KINDS: &[(usize, &str, &str)] = &[
    (
        0,
        "Cambodia: country, province, district, commune",
        "Cambodia's 2024 boundaries, bundled: the whole country (the Tonle Sap inside it), or one province, district or commune",
    ),
    (1, "Map extent", "What the map shows now"),
    (3, "Draw a box", "Drag a box on the map, or type its corners"),
    (5, "Draw a polygon", "Tap its corners on the map, then Use the Polygon"),
    (2, "Polygon layer", "A polygon layer of your own: its outline"),
];

pub(crate) fn area_choice(app: &mut RustGisApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for &(k, label, tip) in AREA_KINDS {
            // The whole country is the top of Cambodia's levels.
            let on = app.ui.rslab.area_kind == k || (k == 0 && app.ui.rslab.area_kind == 4);
            if ui.add(egui::Button::selectable(on, tl!(label))).on_hover_text(tl!(tip)).clicked() && !on {
                app.ui.rslab.area_kind = k;
                app.ui.rslab.drawing = k == 3 && app.ui.rslab.drawing;
            }
        }
    });
    ui.add_space(2.0);
    match app.ui.rslab.area_kind {
        0 | 4 => {
            let provs = crate::khdata::provinces();
            let mut changed_district = false;
            {
                let st = &mut app.ui.rslab;
                let country = tl!("Whole country (Cambodia)").to_string();
                let current = if st.area_kind == 4 {
                    country.clone()
                } else {
                    provs
                        .iter()
                        .find(|p| p.0 == st.province)
                        .map(|p| crate::khdata::label(&p.0, &p.1))
                        .unwrap_or_else(|| tl!("Choose…").to_string())
                };
                egui::ComboBox::from_label(tl!("Province")).selected_text(current).width(200.0).truncate().show_ui(ui, |ui| {
                    if ui.selectable_label(st.area_kind == 4, &country).clicked() {
                        st.area_kind = 4;
                        st.province.clear();
                        st.district.clear();
                        st.commune.clear();
                        st.communes = None;
                    }
                    for p in &provs {
                        if ui.selectable_label(st.area_kind == 0 && st.province == p.0, crate::khdata::label(&p.0, &p.1)).clicked() {
                            st.area_kind = 0;
                            st.province = p.0.clone();
                            st.district.clear();
                            st.commune.clear();
                            st.communes = None;
                        }
                    }
                });
                let ds = crate::khdata::districts(&st.province);
                let whole = tl!("Whole province").to_string();
                let current =
                    ds.iter().find(|d| d.0 == st.district).map(|d| crate::khdata::label(&d.0, &d.1)).unwrap_or_else(|| whole.clone());
                ui.add_enabled_ui(!ds.is_empty(), |ui| {
                    egui::ComboBox::from_label(tl!("District")).selected_text(current).width(200.0).truncate().show_ui(ui, |ui| {
                        if ui.selectable_label(st.district.is_empty(), &whole).clicked() {
                            st.district.clear();
                            changed_district = true;
                        }
                        for d in &ds {
                            if ui.selectable_label(st.district == d.0, crate::khdata::label(&d.0, &d.1)).clicked() {
                                st.district = d.0.clone();
                                changed_district = true;
                            }
                        }
                    });
                });
            }
            if changed_district {
                want_communes(app);
            }
            let st = &mut app.ui.rslab;
            if !st.district.is_empty()
                && let Some(cs) = &st.communes
            {
                let whole = tl!("Whole district").to_string();
                let current =
                    cs.iter().find(|c| c.0 == st.commune).map(|c| crate::khdata::label(&c.0, &c.1)).unwrap_or_else(|| whole.clone());
                let names: Vec<(String, String)> = cs.iter().map(|c| (c.0.clone(), crate::khdata::label(&c.0, &c.1))).collect();
                egui::ComboBox::from_label(tl!("Commune")).selected_text(current).width(200.0).truncate().show_ui(ui, |ui| {
                    if ui.selectable_label(st.commune.is_empty(), &whole).clicked() {
                        st.commune.clear();
                    }
                    for (n, shown) in &names {
                        if ui.selectable_label(st.commune == *n, shown).clicked() {
                            st.commune.clone_from(n);
                        }
                    }
                });
            }
        }
        2 => {
            let polys = vectors(app, true);
            if polys.is_empty() {
                ui.label(egui::RichText::new(tl!("Add or draw a polygon layer first.")).weak());
            } else {
                pick(ui, "rslab_area_layer", "Layer", &mut app.ui.rslab.area_layer, &polys);
            }
        }
        1 => {
            ui.label(egui::RichText::new(tl!("Pan and zoom the map to the area; the images cover what it shows.")).weak());
        }
        3 => {
            let drawing = app.ui.rslab.drawing;
            ui.horizontal_wrapped(|ui| {
                let label = if drawing { tl!("Drag a box on the map…") } else { tl!("Draw on the Map") };
                if ui.add(egui::Button::selectable(drawing, label)).on_hover_text(tl!("Then drag a box on the map; Esc cancels")).clicked()
                {
                    app.ui.rslab.drawing = !drawing;
                }
                if ui.button(tl!("Use the Map Extent")).clicked() {
                    let e = rustgis_engine::cmd::workspace::view_extent(&app.session);
                    if !e.is_empty() {
                        app.ui.rslab.bbox = [e.min_x.max(-180.0), e.min_y.max(-90.0), e.max_x.min(180.0), e.max_y.min(90.0)];
                    }
                }
            });
            egui::Grid::new("rslab_bbox").num_columns(4).show(ui, |ui| {
                let b = &mut app.ui.rslab.bbox;
                for (i, (label, lo, hi)) in
                    [("West", -180.0, 180.0), ("South", -90.0, 90.0), ("East", -180.0, 180.0), ("North", -90.0, 90.0)]
                        .into_iter()
                        .enumerate()
                {
                    ui.label(tl!(label));
                    ui.add(egui::DragValue::new(&mut b[i]).range(lo..=hi).speed(0.001).fixed_decimals(4).suffix("°"));
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        }
        5 => polygon_choice(app, ui),
        _ => {}
    }
    if matches!(app.ui.rslab.area_kind, 0 | 2 | 4 | 5) {
        ui.checkbox(&mut app.ui.rslab.clip, tl!("Clip to the area's shape"))
            .on_hover_text(tl!("Cut the images to the boundary, not just its box"));
    }
}

/// Draw a polygon: its corners tapped on the map (the Measure Area tool), its area shown as it
/// grows, then kept as the study area.
fn polygon_choice(app: &mut RustGisApp, ui: &mut Ui) {
    let (pts, _) = app.map.sketch_points();
    let pts: Vec<rustgis_engine::geom::Coord> = pts.to_vec();
    let measuring = app.session.tool == rustgis_engine::Tool::MeasureArea;
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::selectable(measuring, tl!("Draw on the Map"))).on_hover_text(tl!("Tap the corners on the map")).clicked() {
            let _ = app.run("tool.set", json!({"tool": "measureArea"}));
        }
        if ui.add_enabled(pts.len() >= 3, egui::Button::new(tl!("Use the Polygon"))).clicked() {
            app.ui.rslab.polygon = pts.iter().map(|c| [c.x, c.y]).collect();
            let _ = app.run("tool.set", json!({"tool": "explore"}));
        }
        if !app.ui.rslab.polygon.is_empty() && ui.button(tl!("Clear")).clicked() {
            app.ui.rslab.polygon.clear();
        }
    });
    let shown = if measuring && pts.len() >= 3 { pts.iter().map(|c| [c.x, c.y]).collect() } else { app.ui.rslab.polygon.clone() };
    if shown.len() >= 3 {
        let (perimeter, area) = ring_measure(&shown);
        let area = area.abs();
        ui.label(egui::RichText::new(crate::i18n::fmt(
            "{n} corners: {ha} ha ({km2} km²), perimeter {km} km",
            &[
                ("n", &shown.len().to_string()),
                ("ha", &format!("{:.1}", area / 10_000.0)),
                ("km2", &format!("{:.2}", area / 1e6)),
                ("km", &format!("{:.2}", perimeter / 1000.0)),
            ],
        )));
    } else if measuring {
        ui.label(egui::RichText::new(crate::i18n::fmt("{n} corners: tap at least 3.", &[("n", &pts.len().to_string())])).weak());
    }
}

/// A ring's perimeter (m) and area (m²) on the WGS 84 ellipsoid; the ring closed if it isn't.
pub(crate) fn ring_measure(pts: &[[f64; 2]]) -> (f64, f64) {
    let mut ring: Vec<rustgis_engine::geom::Coord> = pts.iter().map(|p| rustgis_engine::geom::Coord::new(p[0], p[1])).collect();
    if let (Some(a), Some(b)) = (ring.first().copied(), ring.last().copied())
        && a != b
    {
        ring.push(a);
    }
    rustgis_engine::geom::wgs84_ring_perimeter_area_m2(&ring)
}

/// The study area's key: what it is, so a change since it was added to the map shows.
fn area_key(a: &Area) -> String {
    format!("{}|{:.5},{:.5},{:.5},{:.5}", a.place, a.bbox[0], a.bbox[1], a.bbox[2], a.bbox[3])
}

/// A study area drawn as a box on the map (`mapview`): kept, and the drawing stops.
pub(crate) fn box_drawn(app: &mut RustGisApp, e: &rustgis_engine::geom::Extent) {
    let st = &mut app.ui.rslab;
    st.bbox = [e.min_x.max(-180.0), e.min_y.max(-90.0), e.max_x.min(180.0), e.max_y.min(90.0)];
    st.area_kind = 3;
    st.drawing = false;
    st.scenes.clear();
    st.picked = None;
}

/// A section of a step: a numbered card, its border in the accent colour when it is the next
/// thing to do, a tick when it is done.
pub(crate) fn section(ui: &mut Ui, t: &crate::theme::Tokens, n: usize, title: &str, next: bool, done: bool, add: impl FnOnce(&mut Ui)) {
    // Whether the card is open: kept per card title in this panel, open to begin with.
    let id = egui::Id::unique(("lee_card", title));
    let mut opened: bool = ui.data_mut(|d| d.get_persisted(id)).unwrap_or(true);
    let open = &mut opened;
    let stroke = if next { egui::Stroke::new(1.6, t.accent) } else { egui::Stroke::new(1.0, t.border) };
    egui::Frame::new().stroke(stroke).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, arrow) = ui.allocate_exact_size(egui::vec2(12.0, 16.0), egui::Sense::click());
            let c = r.center();
            let col = if arrow.hovered() { t.text } else { t.text_dim };
            let tri = if *open {
                vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 2.8)]
            } else {
                vec![c + egui::vec2(-1.8, -4.0), c + egui::vec2(-1.8, 4.0), c + egui::vec2(2.8, 0.0)]
            };
            ui.painter().add(egui::Shape::convex_polygon(tri, col, egui::Stroke::NONE));
            let arrow = arrow.on_hover_text(if *open { tl!("Hide this step") } else { tl!("Show this step") });
            // A small badge: the step's number, or a check drawn as a line (sharper than a glyph).
            let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            let fill = if done {
                t.green
            } else if next {
                t.accent
            } else {
                t.border
            };
            let c = r.center();
            ui.painter().circle_filled(c, 7.5, fill);
            if done {
                let tick = [c + egui::vec2(-3.4, 0.2), c + egui::vec2(-1.0, 2.6), c + egui::vec2(3.6, -2.4)];
                ui.painter().add(egui::Shape::line(tick.to_vec(), egui::Stroke::new(1.6, t.on_accent)));
            } else {
                ui.painter().text(c, egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(10.0), t.on_accent);
            }
            // The title (and the arrow before the step's number) folds the card to its title and
            // opens it again: a long card, such as the clusters' list, out of the way of those below.
            let title_hit = ui.add(egui::Label::new(egui::RichText::new(tl!(title)).strong().size(14.5)).sense(egui::Sense::click()));
            if title_hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || arrow.clicked() {
                *open = !*open;
            }
        });
        if *open {
            ui.add_space(4.0);
            add(ui);
        }
    });
    ui.add_space(6.0);
    ui.data_mut(|d| d.insert_persisted(id, opened));
}

/// A step's button: filled in the accent colour, with an arrow, when it is the next thing to do.
pub(crate) fn action(ui: &mut Ui, t: &crate::theme::Tokens, label: &str, next: bool, enabled: bool) -> egui::Response {
    let text = if next { format!("{}  →", tl!(label)) } else { tl!(label).to_string() };
    let mut b = egui::Button::new(egui::RichText::new(text).strong().color(if next && enabled { t.on_accent } else { t.text }))
        .min_size(egui::vec2(120.0, 30.0));
    if next && enabled {
        b = b.fill(t.accent);
    }
    ui.add_enabled(enabled, b)
}

/// Adds the study area as an outlined layer (the boundary of the province, district or commune
/// chosen, or the map view's box) and zooms to it.
pub(crate) fn add_area_to_map(app: &mut RustGisApp) {
    let a = match area(app) {
        Ok(a) => a,
        Err(e) => {
            say(app, false, e);
            return;
        }
    };
    let feature = a.shape.clone().unwrap_or_else(|| {
        let [x0, y0, x1, y1] = a.bbox;
        json!({"type": "Feature", "properties": {"name": "map view"}, "geometry": {"type": "Polygon", "coordinates": [[[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]]}})
    });
    let text = json!({"type": "FeatureCollection", "features": [feature]}).to_string();
    let title = if a.place.is_empty() { tl!("Study area").to_string() } else { a.place.clone() };
    let name = fresh(app, &title);
    let Some(v) = now(app, "layer.addDataText", json!({"fileName": "study_area.geojson", "text": text, "name": name})) else { return };
    let Some(id) = v["layer"].as_u64() else { return };
    // Outlined, see-through, so the imagery under it shows.
    let _ = now(app, "layer.color", json!({"layer": id, "color": "#00000000"}));
    let _ = now(app, "layer.outline", json!({"layer": id, "color": "#E53935", "width": 1.6}));
    let _ = now(app, "layer.zoomTo", json!({"layer": id}));
    app.ui.rslab.area_added = area_key(&a);
    app.ui.rslab.area_outline.clone_from(&name);
    say(app, true, crate::i18n::fmt("{name} is on the map.", &[("name", &name)]));
}

pub(crate) fn data_step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    // What is done, so the next step stands out.
    let area = area(app);
    let area_ok = area.is_ok();
    let area_added = area.as_ref().is_ok_and(|a| app.ui.rslab.area_added == area_key(a));
    let has_scenes = !app.ui.rslab.scenes.is_empty();
    let picked = app.ui.rslab.picked;
    let picked_date = picked.and_then(|i| app.ui.rslab.scenes.get(i)).map(|s| s.date.clone());
    let downloaded = picked_date.as_ref().is_some_and(|d| *d == app.ui.rslab.downloaded);
    let searching = app.ui.rslab.search.is_some();
    let busy = app.ui.rslab.chain.is_some();
    // Which of cards 2 to 5 made an image that is still on the map.
    let made: [bool; 4] = std::array::from_fn(|k| {
        let n = &app.ui.rslab.made[k];
        !n.is_empty() && app.session.map().layer_by_name(n).is_some()
    });
    // Data from card 3 or 4 is enough: card 2 then isn't the next step.
    let other = made[1] || made[2];

    // 1 Study area.
    section(ui, &t, 1, "Study area", !area_ok || !area_added, area_ok && area_added, |ui| {
        area_choice(app, ui);
        ui.add_space(4.0);
        match &area {
            Ok(a) => {
                let place = if a.place.is_empty() {
                    crate::i18n::fmt(
                        "{w}°, {s}° to {e}°, {n}°",
                        &[
                            ("w", &format!("{:.3}", a.bbox[0])),
                            ("s", &format!("{:.3}", a.bbox[1])),
                            ("e", &format!("{:.3}", a.bbox[2])),
                            ("n", &format!("{:.3}", a.bbox[3])),
                        ],
                    )
                } else {
                    a.place.clone()
                };
                ui.label(egui::RichText::new(format!("✔ {place}")).color(t.text_dim));
            }
            Err(e) => {
                ui.label(egui::RichText::new(e).color(t.text_dim));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if action(ui, &t, "Add Area to Map", area_ok && !area_added, area_ok)
                .on_hover_text(tl!("Adds the study area's boundary to the map as an outlined layer, and zooms to it"))
                .clicked()
            {
                add_area_to_map(app);
            }
            if area_added
                && ui.button(tl!("Zoom to Area")).clicked()
                && let Ok(a) = &area
            {
                let _ = app.run("map.zoomToExtent", json!({"extent": a.bbox}));
            }
        });
    });

    // 2 Imagery and dates: what to look for, the search, a date picked and its download.
    let search_next = area_ok && !has_scenes;
    let pick_next = has_scenes && picked.is_none();
    let download_next = picked.is_some() && !downloaded;
    section(ui, &t, 2, "Imagery and dates", (search_next || pick_next || download_next) && !other, downloaded || made[0], |ui| {
        let st = &mut app.ui.rslab;
        egui::ComboBox::from_label(tl!("Dataset")).selected_text(tl!(st.dataset.label())).width(230.0).truncate().show_ui(ui, |ui| {
            for d in Dataset::ALL {
                if ui.selectable_label(st.dataset == d, tl!(d.label())).clicked() && st.dataset != d {
                    st.dataset = d;
                    st.cell = d.cell();
                    st.scenes.clear();
                    st.picked = None;
                }
            }
        });
        let ds = st.dataset;
        egui::Grid::new("rslab_dates").num_columns(2).show(ui, |ui| {
            if ds.dated() {
                ui.label(tl!("From"));
                ui.add(egui::TextEdit::singleline(&mut st.start).desired_width(110.0).hint_text("YYYY-MM-DD"));
                ui.end_row();
                ui.label(tl!("To"));
                ui.add(egui::TextEdit::singleline(&mut st.end).desired_width(110.0).hint_text("YYYY-MM-DD"));
                ui.end_row();
            }
            if ds.optical() {
                ui.label(tl!("Max scene cloud cover"));
                ui.add(egui::Slider::new(&mut st.cloud, 0.0..=100.0).suffix(" %").integer());
                ui.end_row();
            }
            if ds.dated() {
                ui.label(tl!("Dates in the composite"));
                ui.add(egui::DragValue::new(&mut st.composite).range(1.0..=8.0).speed(0.05).fixed_decimals(0)).on_hover_text(tl!(
                    "1: the date picked. More: the median of the picked and the next clearest dates, which fills clouds"
                ));
                ui.end_row();
            }
            ui.label(tl!("Pixel size"));
            ui.add(egui::DragValue::new(&mut st.cell).range(10.0..=1000.0).speed(1.0).suffix(" m"));
            ui.end_row();
        });
        if ds.optical() {
            ui.checkbox(&mut st.mask, tl!("Mask clouds and shadows (SCL / QA_PIXEL)"));
        }
        if ds == Dataset::Dem {
            ui.checkbox(&mut st.slope, tl!("Add slope"));
        }
        ui.separator();
        ui.horizontal(|ui| {
            if action(ui, &t, "Search", search_next && !searching, area_ok && !searching)
                .on_hover_text(tl!("Finds the dates with images of the study area, clearest first"))
                .clicked()
            {
                search(app);
            }
            if searching {
                ui.spinner();
                ui.label(egui::RichText::new(tl!("Searching…")).color(t.text_dim));
            }
        });
        if has_scenes {
            if pick_next {
                ui.label(egui::RichText::new(tl!("Click a date to pick it (the clearest are first).")).color(t.accent_text));
            }
            let st = &mut app.ui.rslab;
            let optical = st.scenes_of.optical();
            egui::ScrollArea::vertical().id_salt("rslab_scenes").max_height(170.0).show(ui, |ui| {
                for (i, s) in st.scenes.iter().enumerate() {
                    let (n, p) = (s.items.len().to_string(), format!("{:.0}", s.cover));
                    let text = if optical {
                        crate::i18n::fmt(
                            "{date}, cloud {c}%, {n} tile(s), covers {p}%",
                            &[("date", &s.date), ("c", &format!("{:.1}", s.cloud)), ("n", &n), ("p", &p)],
                        )
                    } else {
                        crate::i18n::fmt("{date}, {n} tile(s), covers {p}%", &[("date", &s.date), ("n", &n), ("p", &p)])
                    };
                    let part = s.cover < FULL_COVER;
                    let text = if part { egui::RichText::new(text).color(t.text_dim) } else { egui::RichText::new(text) };
                    let r = ui.selectable_label(st.picked == Some(i), text);
                    let r = if part {
                        r.on_hover_text(tl!(
                            "Only part of the study area: the next clearest dates fill the rest when you download (or set Dates in the composite above 1 for a median)"
                        ))
                    } else {
                        r
                    };
                    if r.clicked() {
                        st.picked = Some(i);
                    }
                }
            });
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if action(ui, &t, "Download", download_next && !busy, !busy && picked.is_some())
                .on_hover_text(tl!("Clipped to the study area and merged into one image"))
                .clicked()
            {
                download(app);
                if let Some(d) = &picked_date {
                    app.ui.rslab.downloaded.clone_from(d);
                }
            }
            if let Some(d) = &picked_date {
                ui.label(egui::RichText::new(d).color(t.text_dim));
            } else {
                ui.label(egui::RichText::new(tl!("Pick a date above first.")).color(t.text_dim));
            }
        });
        if let Some(m) = result(app, "merge").and_then(|v| v["maskedPercent"].as_f64()) {
            ui.label(
                egui::RichText::new(crate::i18n::fmt("Clouds and shadows masked: {p}% of the pixels read.", &[("p", &format!("{m:.1}"))]))
                    .color(t.text_dim),
            );
        }
        if downloaded {
            ui.label(egui::RichText::new(tl!("Next: 2 Enhance to look at the image, or 3 Classify.")).color(t.accent_text));
        }
    });

    // Or: a multi-season stack (optical imagery).
    if matches!(app.ui.rslab.dataset, Dataset::Sentinel2 | Dataset::Landsat89 | Dataset::Landsat47) {
        section(ui, &t, 3, "Or: a multi-season stack", false, made[1], |ui| {
            crate::rstools::seasons_ui(app, ui);
        });
    }
    // Or: temporal metrics of many dates, with indices, radar and terrain.
    section(ui, &t, 4, "Or: temporal metrics and extra bands", false, made[2], |ui| {
        crate::rstemporal::temporal_ui(app, ui);
    });
    // Or: layers made from an image: filtered, its texture, components, the endmembers' shares.
    let derived = app.ui.rslab.derived.iter().any(|(n, _)| app.session.map().layer_by_name(n).is_some());
    section(ui, &t, 5, "Or: filters, texture, PCA and unmixing", false, derived, |ui| {
        derive_ui(app, ui);
    });
    // Or: the bands of several of them in one image.
    section(ui, &t, 6, "Or: combine the bands of 2 to 5", false, made[3], |ui| {
        ui.label(
            egui::RichText::new(tl!(
                "The bands of the images made in cards 2 to 5 (and another layer, such as radar or elevation), stacked in one image on the first one's grid: more for the classifier to tell the classes apart, e.g. the seasons (3) with the year's metrics (4) and texture (5)."
            ))
            .color(t.text_dim),
        );
        let exists = |app: &RustGisApp, n: &str| !n.is_empty() && app.session.map().layer_by_name(n).is_some();
        let mut chosen = 0;
        for (k, card) in ["2", "3", "4"].iter().enumerate() {
            if made[k] {
                let name = app.ui.rslab.made[k].clone();
                let n = band_count(app, &name).to_string();
                let text = crate::i18n::fmt("{card}: {name} ({n} bands)", &[("card", card), ("name", &name), ("n", &n)]);
                ui.checkbox(&mut app.ui.rslab.combine[k], text);
                if app.ui.rslab.combine[k] {
                    chosen += 1;
                }
            } else {
                ui.label(egui::RichText::new(crate::i18n::fmt("{card}: not made yet", &[("card", card)])).color(t.text_dim));
            }
        }
        let fives: Vec<(usize, String)> =
            app.ui.rslab.derived.iter().enumerate().filter(|(_, (n, _))| exists(app, n)).map(|(i, (n, _))| (i, n.clone())).collect();
        if fives.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::fmt("{card}: not made yet", &[("card", "5")])).color(t.text_dim));
        }
        for (i, name) in fives {
            let n = band_count(app, &name).to_string();
            let text = crate::i18n::fmt("{card}: {name} ({n} bands)", &[("card", "5"), ("name", &name), ("n", &n)]);
            ui.checkbox(&mut app.ui.rslab.derived[i].1, text);
            if app.ui.rslab.derived[i].1 {
                chosen += 1;
            }
        }
        let lab: Vec<String> = app.ui.rslab.made.iter().chain(app.ui.rslab.derived.iter().map(|(n, _)| n)).cloned().collect();
        let others: Vec<String> = rasters(app).into_iter().filter(|n| !lab.contains(n)).collect();
        ui.horizontal(|ui| {
            ui.label(tl!("Another layer"));
            let st = &mut app.ui.rslab;
            let none = tl!("None").to_string();
            egui::ComboBox::from_id_salt("rslab_combine_extra")
                .selected_text(if st.stack_extra.is_empty() { none.clone() } else { st.stack_extra.clone() })
                .width(180.0)
                .truncate()
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.stack_extra, String::new(), none.as_str());
                    for o in &others {
                        ui.selectable_value(&mut st.stack_extra, o.clone(), o.as_str());
                    }
                })
                .response
                .on_hover_text(tl!("Another date, Sentinel-1 radar or elevation (put on the first image's grid)"));
        });
        if exists(app, &app.ui.rslab.stack_extra) {
            chosen += 1;
        }
        if action(ui, &t, "Combine bands", false, chosen >= 2 && !busy)
            .on_hover_text(tl!(
                "Two or more of the images ticked above, in one image; Random Forest's band importance then shows which helped"
            ))
            .clicked()
        {
            combine(app, &made);
        }
    });
}

/// 1 Data, card 5: layers made from an image, each to classify on its own or to combine in card
/// 6: filtered, its texture (GLCM), principal components, and the endmembers' shares.
fn derive_ui(app: &mut RustGisApp, ui: &mut Ui) {
    let rs = rasters(app);
    pick(ui, "rslab_dimg", "Image", &mut app.ui.rslab.image, &rs);
    let image = app.ui.rslab.image.clone();
    let has = !image.is_empty() && app.session.map().layer_by_name(&image).is_some();
    let count = band_count(app, &image);
    let names = layer_band_names(app, &image);
    ui.add_enabled_ui(has, |ui| {
        heading(ui, "Spatial filter");
        ui.horizontal_wrapped(|ui| {
            let st = &mut app.ui.rslab;
            egui::ComboBox::from_id_salt("rslab_filter").selected_text(tl!(filter_label(st.filter))).width(170.0).truncate().show_ui(
                ui,
                |ui| {
                    for f in ["mean", "median", "gaussian", "sharpen", "sobel", "laplacian", "emboss", "min", "max"] {
                        ui.selectable_value(&mut st.filter, f, tl!(filter_label(f)));
                    }
                },
            );
            ui.label(tl!("window"));
            ui.add(egui::DragValue::new(&mut st.filter_size).range(3.0..=15.0).speed(0.1).fixed_decimals(0));
            if ui.button(tl!("Apply filter")).clicked() {
                let (f, size) = (st.filter, (st.filter_size.round() as u64) | 1);
                let out = format!("{image}_{f}");
                let name = run_one(app, "Filtering", "raster.filter", json!({"layer": image, "filter": f, "size": size}), &out, None);
                add_derived(app, name);
            }
        });
        heading(ui, "Texture (GLCM contrast, homogeneity, entropy)");
        ui.horizontal_wrapped(|ui| {
            let st = &mut app.ui.rslab;
            // The NIR band to begin with: fields, orchards and forest differ most in its texture.
            let nir = names.iter().position(|n| n.eq_ignore_ascii_case("NIR")).map_or(if count >= 4 { 4 } else { 1 }, |i| i + 1);
            let band = if st.texture_band == 0 || st.texture_band > count { nir } else { st.texture_band };
            let label = |b: usize| names.get(b.wrapping_sub(1)).cloned().unwrap_or_else(|| b.to_string());
            ui.label(tl!("Band"));
            egui::ComboBox::from_id_salt("rslab_texture_band").selected_text(label(band)).width(120.0).truncate().show_ui(ui, |ui| {
                for b in 1..=count {
                    if ui.selectable_label(b == band, label(b)).clicked() {
                        st.texture_band = b;
                    }
                }
            });
            ui.label(tl!("window"));
            ui.add(egui::DragValue::new(&mut st.texture_window).range(3.0..=11.0).speed(0.1).fixed_decimals(0));
            let window = (st.texture_window.round() as u64) | 1;
            if ui
                .button(tl!("Texture"))
                .on_hover_text(tl!("How rough or even each pixel's surroundings are: orchards, forest and fields of one colour differ"))
                .clicked()
            {
                let out = format!("{image}_texture");
                let name = run_one(app, "Texture", "raster.texture", json!({"layer": image, "band": band, "window": window}), &out, None);
                add_derived(app, name);
            }
        });
        heading(ui, "Principal Component Analysis");
        ui.horizontal(|ui| {
            ui.label(tl!("Components"));
            ui.add(egui::DragValue::new(&mut app.ui.rslab.components).range(1.0..=count.max(1) as f64).speed(0.05).fixed_decimals(0));
            if ui.add_enabled(count >= 2, egui::Button::new(tl!("Run PCA"))).clicked() {
                let k = app.ui.rslab.components.round() as u64;
                let out = format!("{image}_pca");
                let name =
                    run_one(app, "Principal Component Analysis", "raster.pca", json!({"layer": image, "components": k}), &out, Some("pca"));
                add_derived(app, name);
            }
        });
    });
    if let Some(v) = result(app, "pca").cloned() {
        pca_table(ui, &v);
    }
    unmix_ui(app, ui, &image, count, has);
}

/// Stacks the bands of the images cards 2 to 5 made (those ticked) and another layer into one,
/// on the first one's grid, and makes it the image the later steps work on.
fn combine(app: &mut RustGisApp, made: &[bool; 4]) {
    let exists = |app: &RustGisApp, n: &str| !n.is_empty() && app.session.map().layer_by_name(n).is_some();
    let st = &app.ui.rslab;
    let mut layers: Vec<String> = (0..3).filter(|k| made[*k] && st.combine[*k]).map(|k| st.made[k].clone()).collect();
    layers.extend(st.derived.iter().filter(|(n, on)| *on && exists(app, n)).map(|(n, _)| n.clone()));
    if exists(app, &st.stack_extra) && !layers.contains(&st.stack_extra) {
        layers.push(st.stack_extra.clone());
    }
    let Some((first, rest)) = layers.split_first() else { return };
    if rest.is_empty() {
        return;
    }
    // Each band keeps its name; where two would share one, the later gets its layer's in front.
    let mut names: Vec<String> = Vec::new();
    for l in &layers {
        for b in layer_band_names(app, l) {
            let n = if names.contains(&b) { format!("{l}_{b}") } else { b };
            names.push(n);
        }
    }
    let out = fresh(app, "lee_combined");
    // Drawn in the first image's colours: its bands come first, in their order (1-based here).
    let [red, green, blue] = app
        .session
        .map()
        .layer_by_name(first)
        .and_then(|l| match l.raster.as_ref()?.style.renderer {
            rustgis_engine::map::RasterRenderer::Rgb { red, green, blue } => Some([red + 1, green + 1, blue + 1]),
            _ => None,
        })
        .unwrap_or([3, 2, 1]);
    let steps = vec![
        makes("raster.process", json!({"layer": first, "operation": "stack", "layers": rest, "bandNames": names, "name": out}), &out),
        step("raster.bands", json!({"layer": out, "red": red, "green": green, "blue": blue})),
        step("raster.stretch", json!({"layer": out, "type": "percentClip", "low": 2, "high": 2})),
    ];
    let n: usize = layers.iter().map(|l| band_count(app, l)).sum();
    let done = crate::i18n::fmt("{name} is ready: {n} bands, ready to classify in 3 Classify.", &[("name", &out), ("n", &n.to_string())]);
    app.ui.rslab.image.clone_from(&out);
    app.ui.rslab.made[3] = out;
    start_chain(app, tl!("Combine bands").to_string(), steps, done);
}

/// Shows the lab's image in four map views that move together, for training and checking a
/// classification: satellite imagery, the image (true colour, or its band combination), NDVI and
/// MNDWI, with the training polygons, validation points and study area over each. The indices
/// are made first when missing (a six-band image); without them, the class map (if any) takes
/// their place. The image's view is worked in. Each view's header picks other layers.
pub(crate) fn compare_in_views(app: &mut RustGisApp) {
    let image = app.ui.rslab.image.clone();
    if image.is_empty() || app.session.map().layer_by_name(&image).is_none() {
        return say(app, false, tl!("Pick an image first.").to_string());
    }
    // Satellite imagery: the map's, or Esri World Imagery added under the rest.
    let is_imagery = |n: &str| {
        let n = n.to_lowercase();
        n.contains("imagery") || n.contains("satellite")
    };
    let mut imagery = app.session.map().tiles.iter().find(|t| !t.overlay && is_imagery(&t.name)).map(|t| t.name.clone());
    if imagery.is_none()
        && let Some((name, url, attribution, max_zoom)) = rustgis_engine::sample::WEB_BASEMAPS.iter().find(|b| b.0.contains("Imagery"))
        && app
            .run("map.addTiles", json!({"url": url, "name": name, "attribution": attribution, "maxZoom": max_zoom, "kind": "raster"}))
            .is_ok()
    {
        imagery = Some(name.to_string());
    }
    let st = &app.ui.rslab;
    let exists = |n: &String| !n.is_empty() && app.session.map().layer_by_name(n).is_some();
    let over: Vec<String> = [&st.area_layer, &st.training, &st.reference].into_iter().filter(|n| exists(n)).cloned().collect();
    let with = |first: Vec<String>| -> Vec<String> { first.into_iter().chain(over.iter().cloned()).collect() };
    let six = band_count(app, &image) >= 6;
    let mut steps = Vec::new();
    let mut views = vec![with(imagery.into_iter().collect()), with(vec![image.clone()])];
    if six {
        for idx in ["NDVI", "MNDWI"] {
            let out = format!("{image}_{idx}");
            if app.session.map().layer_by_name(&out).is_none()
                && let Some((_, _, expr)) = INDICES.iter().find(|i| i.0 == idx)
            {
                steps.push(makes(
                    "raster.function",
                    json!({"layer": image, "function": "bandMath", "expression": expr, "name": out}),
                    &out,
                ));
            }
            views.push(with(vec![out]));
        }
    } else if exists(&st.class_map) {
        views.push(with(vec![st.class_map.clone()]));
    }
    // Once the indices are there, the views (each index in a view of its own).
    steps.push(step("ui.mapViews", crate::mapviews::compare_params(&views, 1)));
    let done =
        tl!("Four views: imagery, the image, NDVI and MNDWI. Click a view to work in it; its header picks other layers.").to_string();
    start_chain(app, tl!("Map views").to_string(), steps, done);
}

/// The button that compares the lab's image in map views ([`compare_in_views`]).
pub(crate) fn compare_button(app: &mut RustGisApp, ui: &mut Ui) {
    let has = !app.ui.rslab.image.is_empty();
    let several = crate::mapviews::slots(app).len() > 1;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(has, egui::Button::new(tl!("Compare in 4 views")))
            .on_hover_text(tl!(
                "Imagery, the image, NDVI and MNDWI side by side, moving together, with the training and validation layers over each"
            ))
            .clicked()
        {
            compare_in_views(app);
        }
        if several && ui.button(tl!("Back to 1 view")).on_hover_text(tl!("Ends the comparison: one map again")).clicked() {
            let _ = app.run("ui.mapViews", json!({"count": 1}));
        }
    });
}

/// An index: its name, what it shows, and its formula over bands 1–6 (Blue … SWIR2).
pub(crate) const INDICES: &[(&str, &str, &str)] = &[
    ("NDVI", "Vegetation", "(b4 - b3) / (b4 + b3)"),
    ("GNDVI", "Chlorophyll", "(b4 - b2) / (b4 + b2)"),
    ("SAVI", "Vegetation on bare soil", "1.5 * (b4 - b3) / (b4 + b3 + 0.5)"),
    ("EVI", "Dense vegetation", "2.5 * (b4 - b3) / (b4 + 6 * b3 - 7.5 * b1 + 1)"),
    ("NDWI", "Open water", "(b2 - b4) / (b2 + b4)"),
    ("MNDWI", "Water near towns", "(b2 - b5) / (b2 + b5)"),
    ("NDMI", "Moisture in plants", "(b4 - b5) / (b4 + b5)"),
    ("NDBI", "Built-up areas", "(b5 - b4) / (b5 + b4)"),
    ("BSI", "Bare soil", "((b5 + b3) - (b4 + b1)) / ((b5 + b3) + (b4 + b1))"),
    ("NBR", "Burned areas", "(b4 - b6) / (b4 + b6)"),
];

/// Band combinations by band name: (label, red, green, blue).
const COMBOS: [(&str, [&str; 3]); 6] = [
    ("Natural colour", ["Red", "Green", "Blue"]),
    ("Colour infrared", ["NIR", "Red", "Green"]),
    ("Agriculture", ["SWIR1", "NIR", "Blue"]),
    ("Urban", ["SWIR2", "SWIR1", "Red"]),
    ("Land/water", ["NIR", "SWIR1", "Red"]),
    ("Vegetation", ["SWIR1", "NIR", "Red"]),
];

/// The groups of an image's bands: "" for plain Blue … SWIR2, or a prefix such as `dry1` for
/// a multi-season stack's `dry1_Blue` … `dry1_SWIR2`.
fn band_groups(names: &[String]) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for n in names {
        for b in BANDS {
            let g = if n.eq_ignore_ascii_case(b) {
                Some(String::new())
            } else if n.len() > b.len() + 1 && n.to_ascii_lowercase().ends_with(&format!("_{}", b.to_ascii_lowercase())) {
                Some(n[..n.len() - b.len() - 1].to_string())
            } else {
                None
            };
            if let Some(g) = g
                && !groups.contains(&g)
            {
                groups.push(g);
            }
        }
    }
    groups
}

/// The 1-based number of band `base` (Blue … SWIR2) of `group`; an image with unnamed bands
/// and six or more of them is taken as Blue … SWIR2 in that order.
fn band_number(names: &[String], group: &str, base: &str) -> Option<u32> {
    let want = if group.is_empty() { base.to_ascii_lowercase() } else { format!("{group}_{base}").to_ascii_lowercase() };
    if let Some(i) = names.iter().position(|n| n.to_ascii_lowercase() == want) {
        return Some(i as u32 + 1);
    }
    let unnamed = band_groups(names).is_empty() && names.len() >= 6;
    if unnamed && group.is_empty() { BANDS.iter().position(|b| *b == base).map(|i| i as u32 + 1) } else { None }
}

/// "Band combination": presets by band name (and the season, for a multi-season stack), and
/// red, green and blue picked by name, applied as soon as they change. Used in 2 Enhance and in
/// 3 Classify, so the image can be looked at in another light without leaving the step.
pub(crate) fn band_combo_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str, salt: &str) {
    let names = layer_band_names(app, image);
    let count = names.len();
    if image.is_empty() {
        return;
    }
    if count < 3 {
        ui.label(
            egui::RichText::new(tl!("A one-band image (an index, a class map) shows with a colour ramp: change it in Layer Styling."))
                .weak(),
        );
        return;
    }
    let groups = band_groups(&names);
    if !groups.contains(&app.ui.rslab.combo_group) {
        app.ui.rslab.combo_group = groups.first().cloned().unwrap_or_default();
    }
    let mut apply: Option<[u32; 3]> = None;
    if groups.len() > 1 {
        ui.horizontal(|ui| {
            ui.label(tl!("Season"));
            let st = &mut app.ui.rslab;
            let before = st.combo_group.clone();
            egui::ComboBox::from_id_salt(format!("{salt}_combo_group")).selected_text(st.combo_group.as_str()).width(120.0).show_ui(
                ui,
                |ui| {
                    for g in &groups {
                        ui.selectable_value(&mut st.combo_group, g.clone(), g.as_str());
                    }
                },
            );
            // The same combination in the other season.
            if st.combo_group != before {
                let base_of = |n: u32| {
                    let name = names.get(n as usize - 1)?;
                    BANDS.iter().find(|b| name.to_ascii_lowercase().ends_with(&b.to_ascii_lowercase())).copied()
                };
                let moved: Option<Vec<u32>> =
                    st.rgb.iter().map(|&n| base_of(n).and_then(|b| band_number(&names, &st.combo_group, b))).collect();
                if let Some(m) = moved {
                    apply = Some([m[0], m[1], m[2]]);
                }
            }
        });
    }
    let group = app.ui.rslab.combo_group.clone();
    let presets: Vec<(&str, Option<[u32; 3]>, String)> = COMBOS
        .iter()
        .map(|(label, bands)| {
            let n: Option<Vec<u32>> = bands.iter().map(|b| band_number(&names, &group, b)).collect();
            (*label, n.map(|v| [v[0], v[1], v[2]]), format!("R {}  G {}  B {}", bands[0], bands[1], bands[2]))
        })
        .collect();
    if presets.iter().any(|p| p.1.is_some()) {
        ui.horizontal_wrapped(|ui| {
            for (label, rgb, tip) in &presets {
                let Some(rgb) = rgb else { continue };
                let on = app.ui.rslab.rgb == *rgb;
                if ui.selectable_label(on, tl!(label)).on_hover_text(tip.as_str()).clicked() {
                    apply = Some(*rgb);
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        let st = &mut app.ui.rslab;
        for (i, c) in ["R", "G", "B"].iter().enumerate() {
            st.rgb[i] = st.rgb[i].clamp(1, count as u32);
            let colour = [
                egui::Color32::from_rgb(0xE0, 0x40, 0x40),
                egui::Color32::from_rgb(0x30, 0xB0, 0x50),
                egui::Color32::from_rgb(0x40, 0x80, 0xE0),
            ][i];
            ui.label(egui::RichText::new(*c).strong().color(colour));
            let current = names.get(st.rgb[i] as usize - 1).cloned().unwrap_or_default();
            egui::ComboBox::from_id_salt(format!("{salt}_combo_{c}")).selected_text(current).width(100.0).truncate().show_ui(ui, |ui| {
                for (k, n) in names.iter().enumerate() {
                    if ui.selectable_label(st.rgb[i] as usize == k + 1, format!("{} {n}", k + 1)).clicked() {
                        let mut rgb = st.rgb;
                        rgb[i] = k as u32 + 1;
                        apply = Some(rgb);
                    }
                }
            });
        }
    });
    if let Some(rgb) = apply {
        app.ui.rslab.rgb = rgb;
        now(app, "raster.bands", json!({"layer": image, "red": rgb[0], "green": rgb[1], "blue": rgb[2]}));
    }
}

pub(crate) fn enhance_step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let rs = rasters(app);
    let has = !app.ui.rslab.image.is_empty();
    section(ui, &t, 1, "Image and band combination", !has, has, |ui| {
        pick(ui, "rslab_img", "Image", &mut app.ui.rslab.image, &rs);
        if rs.is_empty() {
            ui.label(egui::RichText::new(tl!("No image yet: download one in 1 Data.")).weak());
        }
        let image = app.ui.rslab.image.clone();
        band_combo_ui(app, ui, &image, "enh");
        compare_button(app, ui);
    });
    let image = app.ui.rslab.image.clone();
    let has = !image.is_empty() && app.session.map().layer_by_name(&image).is_some();
    // Done once this image is stretched; the way it was is marked.
    let stretched = app.ui.rslab.stretched.0 == image && has;
    section(ui, &t, 2, "Contrast stretch", has && !stretched, stretched, |ui| {
        ui.add_enabled_ui(has, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, p) in [
                    ("Min–max", json!({"type": "minMax"})),
                    ("Percent clip (2%)", json!({"type": "percentClip", "low": 2, "high": 2})),
                    ("Standard deviation (2)", json!({"type": "standardDeviation", "n": 2})),
                    ("Histogram equalization", json!({"type": "histogramEqualize"})),
                ] {
                    let on = stretched && app.ui.rslab.stretched.1 == label;
                    if ui.selectable_label(on, tl!(label)).clicked() {
                        let mut p = p;
                        p["layer"] = json!(image);
                        now(app, "raster.stretch", p);
                        app.ui.rslab.stretched = (image.clone(), label.to_string());
                    }
                }
            });
        });
    });
    // Its histogram and feature space are drawn as soon as there is an image.
    section(ui, &t, 3, "Look at the image", false, has, |ui| {
        ui.horizontal_wrapped(|ui| crate::rssignal::toggle_button(app, ui));
        crate::rstools::profile_ui(app, ui);
        ui.add_space(4.0);
        crate::rstools::plots_ui(app, ui);
    });
}

pub(crate) fn filter_label(f: &str) -> &'static str {
    match f {
        "mean" => "Mean (low-pass)",
        "median" => "Median (removes speckle/noise)",
        "gaussian" => "Gaussian (low-pass)",
        "sharpen" => "High-pass sharpen",
        "sobel" => "Sobel edges",
        "laplacian" => "Laplacian edges",
        "emboss" => "Emboss",
        "min" => "Minimum",
        _ => "Maximum",
    }
}

pub(crate) fn pca_table(ui: &mut Ui, v: &Value) {
    let explained: Vec<f64> = v["explained"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let mut cumulative = 0.0;
    egui::Grid::new("rslab_pca").striped(true).show(ui, |ui| {
        for h in ["Component", "Explained %", "Cumulative %"] {
            ui.label(egui::RichText::new(tl!(h)).strong());
        }
        ui.end_row();
        for (i, e) in explained.iter().enumerate() {
            cumulative += e;
            ui.label(format!("PC{}", i + 1));
            ui.label(format!("{e:.1}"));
            ui.label(format!("{cumulative:.1}"));
            ui.end_row();
        }
    });
}

pub(crate) fn layer_band_names(app: &RustGisApp, layer: &str) -> Vec<String> {
    app.session
        .map()
        .layer_by_name(layer)
        .and_then(|l| {
            l.raster.as_ref()?.data.as_ref().map(|d| {
                d.bands
                    .iter()
                    .enumerate()
                    .map(|(i, b)| if b.name.is_empty() { format!("{layer}_{}", i + 1) } else { b.name.clone() })
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// A classifier: id (as `raster.classifySupervised` takes it), name, and its option (name,
/// default, least, most).
type Option4 = Option<(&'static str, f64, f64, f64)>;
pub(crate) const CLASSIFIERS: &[(&str, &str, Option4)] = &[
    ("randomForest", "Random Forest", Some(("Number of trees", 50.0, 5.0, 300.0))),
    ("knn", "k-Nearest Neighbours", Some(("k neighbours", 5.0, 1.0, 25.0))),
    ("maxLikelihood", "Maximum Likelihood", None),
    ("mahalanobis", "Mahalanobis Distance", None),
    ("minDistance", "Minimum Distance", None),
    ("sam", "Spectral Angle Mapper", None),
    ("parallelepiped", "Parallelepiped", Some(("Box size (± n std. dev.)", 2.0, 0.5, 5.0))),
    ("gradientBoosting", "Gradient Boosting", Some(("Rounds", 100.0, 10.0, 500.0))),
    ("svm", "Support Vector Machine (RBF)", Some(("Penalty C", 10.0, 0.1, 1000.0))),
];

pub(crate) fn classify_step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let rs = rasters(app);
    let has = !app.ui.rslab.image.is_empty();
    section(ui, &t, 1, "Image and classes", !has, has, |ui| {
        pick(ui, "rslab_cimg", "Image", &mut app.ui.rslab.image, &rs);
        if let Some(src) = segment_source(app, &app.ui.rslab.image.clone()) {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    t.amber,
                    crate::i18n::fmt(
                        "This is a segment preview of {src}: classify {src} itself, with objects ticked below.",
                        &[("src", &src)],
                    ),
                );
                if rs.contains(&src) && ui.button(crate::i18n::fmt("Use {src}", &[("src", &src)])).clicked() {
                    app.ui.rslab.image = src.clone();
                }
            });
        }
        let image = app.ui.rslab.image.clone();
        // The band combination here too, to see what a place is without going back to 2 Enhance.
        egui::CollapsingHeader::new(egui::RichText::new(tl!("Band combination")).strong())
            .id_salt("rslab_cls_combo")
            .default_open(false)
            .show(ui, |ui| band_combo_ui(app, ui, &image, "cls"));
        crate::rsclasses::classes_ui(app, ui);
        compare_button(app, ui);
    });
    let objects = app.ui.rslab.objects;
    section(ui, &t, 3, "Objects: segmentation (OBIA)", false, objects && has, |ui| {
        let image = app.ui.rslab.image.clone();
        objects_ui(app, ui, &image, true);
    });
    let image = app.ui.rslab.image.clone();
    let class_map = app.ui.rslab.class_map.clone();
    let classified = !class_map.is_empty() && app.session.map().layer_by_name(&class_map).is_some();
    // Each method's steps show done only when that method made the class map.
    let clustered = classified && app.ui.rslab.class_map_from == "clusters";
    let supervised = classified && app.ui.rslab.class_map_from == "supervised";
    section(ui, &t, 2, "Unsupervised: K-means or ISODATA", false, clustered, |ui| {
        ui.label(egui::RichText::new(tl!("The computer groups the pixels; then you name each group.")).weak());
        ui.horizontal_wrapped(|ui| {
            let st = &mut app.ui.rslab;
            ui.radio_value(&mut st.unsupervised, "kmeans", "K-means");
            ui.radio_value(&mut st.unsupervised, "isodata", "ISODATA");
            if st.unsupervised == "isodata" {
                ui.label(tl!("min"));
                ui.add(egui::DragValue::new(&mut st.min_classes).range(2.0..=20.0).speed(0.05).fixed_decimals(0));
                ui.label(tl!("max"));
            } else {
                ui.label(tl!("Classes"));
            }
            ui.add(egui::DragValue::new(&mut st.classes).range(2.0..=30.0).speed(0.05).fixed_decimals(0));
            if action(ui, &t, "Run clustering", false, !image.is_empty()).clicked() {
                run_clustering(app, &image);
            }
        });
        crate::rsclasses::clusters_ui(app, ui);
    });
    crate::speclibui::library_section(app, ui, 3, &image, classified);
    let st = &app.ui.rslab;
    let ready = !image.is_empty()
        && if st.training_from_map { !st.training_map.is_empty() } else { !st.training.is_empty() && !st.class_field.is_empty() };
    section(ui, &t, 4, "Supervised: training data", has && !ready && !classified, supervised, |ui| {
        {
            let st = &mut app.ui.rslab;
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut st.training_from_map, false, tl!("Training polygons"));
                ui.radio_value(&mut st.training_from_map, true, tl!("From a land cover map"));
            });
        }
        if app.ui.rslab.training_from_map {
            let maps: Vec<String> = rs.iter().filter(|n| **n != image).cloned().collect();
            pick(ui, "rslab_tmap", "Land cover", &mut app.ui.rslab.training_map, &maps);
            ui.label(
                egui::RichText::new(tl!("Download ESA WorldCover or Esri land cover in 1 Data: its classes teach the classifier.")).weak(),
            );
        } else {
            if ui
                .button(tl!("Create training layer (polygons)"))
                .on_hover_text(tl!("Then draw a polygon round each training area: when it's closed, type its class in the form"))
                .clicked()
            {
                if app.session.map().layer_by_name("training").is_none() {
                    now(app, "layer.template", json!({"template": "polygons", "name": "training"}));
                }
                app.ui.rslab.training = "training".into();
                app.ui.rslab.class_field = "name".into();
                now(app, "edit.enable", json!({"on": true}));
                // Ready to draw: the training layer active and Add Polygon Feature in hand.
                let _ = app.run("layer.select", json!({"layer": "training"}));
                let _ = app.run("tool.set", json!({"tool": "createPolygon"}));
            }
            let polys = vectors(app, true);
            if !polys.is_empty() {
                pick(ui, "rslab_train", "Training layer", &mut app.ui.rslab.training, &polys);
                let fs = fields(app, &app.ui.rslab.training.clone());
                pick(ui, "rslab_field", "Class field", &mut app.ui.rslab.class_field, &fs);
                crate::rssignal::toggle_button(app, ui);
                crate::rsclasses::signatures_ui(app, ui, &image);
            }
        }
    });
    section(ui, &t, 5, "Supervised: classify", ready && !classified, supervised, |ui| {
        {
            let st = &mut app.ui.rslab;
            let current = CLASSIFIERS.iter().find(|c| c.0 == st.method).map_or("", |c| c.1);
            ui.horizontal(|ui| {
                ui.label(tl!("Classifier"));
                let w = (ui.available_width() - 24.0).clamp(100.0, 200.0);
                egui::ComboBox::from_id_salt("rslab_classifier").selected_text(tl!(current)).width(w).truncate().show_ui(ui, |ui| {
                    for (id, label, opt) in CLASSIFIERS {
                        if ui.selectable_label(st.method == *id, tl!(label)).clicked() {
                            st.method = id;
                            if let Some((_, d, ..)) = opt {
                                st.option = *d;
                            }
                        }
                    }
                });
            });
            if let Some((_, _, Some((label, _, lo, hi)))) = CLASSIFIERS.iter().find(|c| c.0 == st.method) {
                ui.horizontal(|ui| {
                    ui.label(tl!(label));
                    let decimals = if st.method == "parallelepiped" { 1 } else { 0 };
                    ui.add(egui::DragValue::new(&mut st.option).range(*lo..=*hi).speed(0.1).fixed_decimals(decimals));
                });
            }
            ui.horizontal(|ui| {
                ui.label(tl!("Training pixels per class (most)"));
                ui.add(egui::DragValue::new(&mut st.per_class).range(50.0..=20_000.0).speed(10.0).fixed_decimals(0));
            });
        }
        if !app.ui.rslab.training_from_map {
            crate::rstools::wand_ui(app, ui);
        }
        if action(ui, &t, "Classify", ready && !classified, ready).clicked() {
            run_supervised(app, &image);
        }
        if let Some(v) = result(app, "training").cloned() {
            training_result(ui, &v);
        }
    });
    accuracy_section(app, ui, &rs, &t);
}

/// With Classify Objects on: the step that cuts `image` into segments (each its mean in every band),
/// and the image to classify then; else none, and `image` itself.
/// The segmentation methods: id (as `raster.segment` takes it), name and what each is good for.
pub(crate) const SEGMENTERS: &[(&str, &str, &str)] = &[
    ("slic", "SLIC superpixels", "Even segments of about the size given: a quick, general start"),
    ("felzenszwalb", "Graph-based (Felzenszwalb)", "Segments follow the land's own shapes: large over even ground, small where it is busy"),
    ("watershed", "Watershed", "Each segment floods out from a low place to the edges: tree crowns, buildings, ponds"),
    (
        "multiresolution",
        "Multiresolution (eCognition-style)",
        "Small objects merged while they stay alike: fields and plots at the scale chosen",
    ),
];

/// The segmentation's parameters for `raster.segment` (the method's own), as the lab has them.
fn segment_params(st: &State, image: &str, output: &str, name: &str) -> Value {
    let mut p = json!({"layer": image, "method": st.seg_method, "output": output, "name": name});
    match st.seg_method {
        "felzenszwalb" => {
            p["scale"] = json!(st.seg_scale * 10.0 / 3.0);
            p["size"] = json!(st.seg_size.round() as u64);
        }
        "multiresolution" => {
            p["scale"] = json!(st.seg_scale);
            p["shape"] = json!(st.seg_shape);
        }
        _ => {
            p["size"] = json!(st.seg_size.round() as u64);
            p["compactness"] = json!(st.seg_compact);
        }
    }
    p
}

/// The segmentation step before classifying (when objects are on), the layer then classified and
/// its band count: each segment's mean, or with `features` (a supervised classifier, which
/// takes bands of any range) each object's features too.
fn objects_first(app: &RustGisApp, image: &str, features: bool) -> (Option<Step>, String, usize) {
    let st = &app.ui.rslab;
    let bands = band_count(app, image);
    // Segments already (a preview): classified as they are, not cut again into larger patches.
    if !st.objects || segment_source(app, image).is_some() {
        return (None, image.to_string(), bands);
    }
    let with = features && st.seg_features;
    let seg = fresh(app, &format!("{image}_{}", if with { "object_features" } else { "objects" }));
    let p = segment_params(st, image, if with { "features" } else { "mean" }, &seg);
    (Some(makes("raster.segment", p, &seg)), seg, if with { bands * 2 + 3 } else { bands })
}

/// The image a segment layer (a preview, or a run's segments) was made from.
pub(crate) fn segment_source(app: &RustGisApp, layer: &str) -> Option<String> {
    app.ui.rslab.segmented.iter().find(|(seg, _)| seg == layer).map(|(_, src)| src.clone())
}

/// Groups the pixels of `image` by the unsupervised method chosen (K-means or ISODATA), then works
/// out each cluster's area, spectrum and hint, for naming them.
pub(crate) fn run_clustering(app: &mut RustGisApp, image: &str) {
    let st = &app.ui.rslab;
    let (k, m, method) = (st.classes.round() as u64, st.min_classes.round() as u64, st.unsupervised);
    let out = fresh(app, &format!("{image}_{method}{k}"));
    app.ui.rslab.class_map = out.clone();
    app.ui.rslab.class_map_from = "clusters".into();
    app.ui.rslab.clusters = None;
    let (segment, source, count) = objects_first(app, image, false);
    let bands: Vec<usize> = (1..=count).collect();
    let p = json!({"layer": source, "method": method, "classes": k, "minClasses": m.min(k), "bands": bands, "name": out});
    // The segments are a step on the way: taken away once classified, so they are not mistaken
    // for the image.
    let tidy = segment.as_ref().map(|_| step("layer.remove", json!({"layer": [source.clone()]})));
    let steps: Vec<Step> =
        segment.into_iter().chain([makes("raster.classify", p, &out), crate::rsclasses::stats_step(&out, image)]).chain(tidy).collect();
    let done = crate::i18n::fmt("{name} is ready: choose a class for each cluster below.", &[("name", &out)]);
    start_chain(app, tl!("Clustering").to_string(), steps, done);
}

/// Classifies `image` with the classifier chosen, from the training polygons (or land cover map)
/// chosen, then draws the classes in the class list's colours.
pub(crate) fn run_supervised(app: &mut RustGisApp, image: &str) {
    let (segment, source, count) = objects_first(app, image, true);
    let bands: Vec<usize> = (1..=count).collect();
    let st = &app.ui.rslab;
    let out = fresh(app, &format!("{image}_{}", st.method));
    let mut p = json!({"layer": source, "method": st.method, "option": st.option, "perClass": st.per_class.round() as u64, "bands": bands, "name": out});
    if st.training_from_map {
        p["trainingRaster"] = json!(st.training_map);
    } else {
        p["training"] = json!(st.training);
        p["classField"] = json!(st.class_field);
    }
    app.ui.rslab.class_map = out.clone();
    app.ui.rslab.class_map_from = "supervised".into();
    // Then the classes drawn in the class list's colours (by name).
    let by_name: serde_json::Map<String, Value> =
        app.ui.rslab.class_list.iter().map(|c| (c.name.clone(), json!(crate::rsclasses::hex(c.color)))).collect();
    let mut first = makes("raster.classifySupervised", p, &out);
    first.keep = Some("training");
    let tidy = segment.as_ref().map(|_| step("layer.remove", json!({"layer": [source.clone()]})));
    let steps: Vec<Step> = segment
        .into_iter()
        .chain([first, step("raster.classNames", json!({"layer": out, "names": {}, "colorsByName": by_name}))])
        .chain(tidy)
        .collect();
    let done = crate::i18n::fmt("{name} is ready.", &[("name", &out)]);
    start_chain(app, tl!("Classifying").to_string(), steps, done);
}

/// Classify Objects: the image cut into segments (SLIC superpixels) before either classifier, so
/// each segment takes one class (object-based classification, no salt-and-pepper), with a preview
/// of the segments.
pub(crate) fn objects_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str, full: bool) {
    let st = &mut app.ui.rslab;
    if full {
        ui.label(
            egui::RichText::new(tl!(
                "Cut the image into segments of like pixels, by one of four methods; preview them, turn them into polygons, or classify them in 2 and 5 instead of pixels."
            ))
            .weak(),
        );
    }
    if full {
        egui::CollapsingHeader::new(tl!("How OBIA works")).id_salt("rslab_obia_how").show(ui, |ui| {
            for line in [
                "1. Segment: neighbouring pixels of like colour are joined into patches (objects), about the size set below. This alone is not a land cover map: the preview shows each patch in its mean colour.",
                "2. Classify: with \"Classify objects\" on, Run clustering (2) or Classify (5) gives each patch one class, from its mean (and, if ticked, its spread, area and shape), instead of each pixel.",
                "3. Result: a map with whole fields, ponds and village blocks in one class, without scattered pixels.",
                "Size: patches should be smaller than the things to map. On 10 m Sentinel-2, 5–10 pixels suits fields; too large mixes two covers into one patch, too small is like pixels again.",
            ] {
                ui.label(egui::RichText::new(tl!(line)).small());
            }
        });
    }
    ui.checkbox(&mut st.objects, tl!("Classify objects (segments), not pixels"))
        .on_hover_text(tl!("The image is first cut into segments of like pixels; each segment then takes one class: cleaner maps of fields, buildings and water, without scattered pixels"));
    if !st.objects && !full {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tl!("Method"));
        let shown = SEGMENTERS.iter().find(|m| m.0 == st.seg_method).map_or("SLIC superpixels", |m| m.1);
        egui::ComboBox::from_id_salt("rslab_seg_method").selected_text(tl!(shown)).width(190.0).truncate().show_ui(ui, |ui| {
            for (id, label, tip) in SEGMENTERS {
                ui.selectable_value(&mut st.seg_method, *id, tl!(label)).on_hover_text(tl!(tip));
            }
        });
    });
    if let Some(m) = SEGMENTERS.iter().find(|m| m.0 == st.seg_method) {
        ui.label(egui::RichText::new(tl!(m.2)).weak().small());
    }
    ui.horizontal_wrapped(|ui| match st.seg_method {
        "multiresolution" => {
            ui.label(tl!("Scale"));
            ui.add(egui::DragValue::new(&mut st.seg_scale).range(2.0..=500.0).speed(0.5).fixed_decimals(0))
                .on_hover_text(tl!("Higher: larger objects"));
            ui.label(tl!("Shape"));
            ui.add(egui::DragValue::new(&mut st.seg_shape).range(0.0..=0.9).speed(0.01).fixed_decimals(2))
                .on_hover_text(tl!("How much the objects' shape counts against their colour: higher, more compact objects"));
        }
        "felzenszwalb" => {
            ui.label(tl!("Scale"));
            ui.add(egui::DragValue::new(&mut st.seg_scale).range(2.0..=500.0).speed(0.5).fixed_decimals(0))
                .on_hover_text(tl!("Higher: larger objects"));
            ui.label(tl!("Least size (pixels across)"));
            ui.add(egui::DragValue::new(&mut st.seg_size).range(3.0..=200.0).speed(0.2).fixed_decimals(0));
        }
        "watershed" => {
            ui.label(tl!("Marker spacing (pixels)"));
            ui.add(egui::DragValue::new(&mut st.seg_size).range(3.0..=200.0).speed(0.2).fixed_decimals(0))
                .on_hover_text(tl!("About the size of the things to separate, such as a tree crown"));
        }
        _ => {
            ui.label(tl!("Segment size (pixels)"));
            ui.add(egui::DragValue::new(&mut st.seg_size).range(3.0..=200.0).speed(0.2).fixed_decimals(0));
            ui.label(tl!("Compactness"));
            ui.add(egui::DragValue::new(&mut st.seg_compact).range(0.1..=50.0).speed(0.1).fixed_decimals(1))
                .on_hover_text(tl!("Higher: rounder, more even segments; lower: closer to the image's edges"));
        }
    });
    ui.checkbox(&mut st.seg_features, tl!("Also each object's spread, area and shape (supervised)"))
        .on_hover_text(tl!("Object features: each segment's mean and standard deviation in every band, its area, shape index and elongation, for the supervised classifiers (Random Forest, Gradient Boosting and SVM use them best)"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!image.is_empty(), egui::Button::new(tl!("Preview the Segments")))
            .on_hover_text(tl!("The image as its segments' mean colours, to judge their size before classifying: not yet a map of classes"))
            .clicked()
        {
            let seg = fresh(app, &format!("{image}_objects"));
            let p = segment_params(&app.ui.rslab, image, "mean", &seg);
            let done = crate::i18n::fmt("{name} is ready: each segment shows its mean colour.", &[("name", &seg)]);
            // Drawn in the image's own band combination and stretch, so it looks like the image
            // made of patches (not a grey picture mistaken for a map of classes).
            let n = band_count(app, image).max(1) as u32;
            let rgb = app.ui.rslab.rgb.map(|b| b.clamp(1, n));
            let steps = vec![
                makes("raster.segment", p, &seg),
                step("raster.bands", json!({"layer": seg, "red": rgb[0], "green": rgb[1], "blue": rgb[2]})),
                step("raster.stretch", json!({"layer": seg, "type": "percentClip", "low": 2, "high": 2})),
            ];
            app.ui.rslab.segmented.retain(|(s, _)| *s != seg);
            app.ui.rslab.segmented.push((seg.clone(), image.to_string()));
            start_chain(app, tl!("Segmenting").to_string(), steps, done);
        }
        if ui
            .add_enabled(!image.is_empty(), egui::Button::new(tl!("Segments to Polygons")))
            .on_hover_text(tl!(
                "Each segment as a polygon you can edit, with its area and its mean in every band: field boundaries, plots, crowns"
            ))
            .clicked()
        {
            segments_to_polygons(app, image);
        }
    });
}

/// The image segmented as the lab has it, then each segment traced as a polygon with its area and
/// band means.
pub(crate) fn segments_to_polygons(app: &mut RustGisApp, image: &str) {
    let seg = fresh(app, &format!("{image}_segments"));
    let polys = fresh(app, &format!("{image}_objects_polygons"));
    let p = segment_params(&app.ui.rslab, image, "segments", &seg);
    let steps = vec![
        makes("raster.segment", p, &seg),
        step("raster.toPolygons", json!({"layer": seg, "segments": true, "image": image, "name": polys})),
        step("layer.remove", json!({"layer": [seg]})),
    ];
    let done = crate::i18n::fmt("{name} is ready: a polygon for each segment.", &[("name", &polys)]);
    start_chain(app, tl!("Segments to polygons").to_string(), steps, done);
}

pub(crate) fn training_result(ui: &mut Ui, v: &Value) {
    if let Some(a) = v["trainingAccuracy"].as_f64() {
        ui.label(crate::i18n::fmt("Training accuracy (optimistic): {p}%", &[("p", &format!("{:.1}", a * 100.0))]));
    }
    let mut imp: Vec<(String, f64)> = v["importance"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| Some((x["band"].as_str()?.to_string(), x["importance"].as_f64()?))).collect())
        .unwrap_or_default();
    if imp.is_empty() {
        return;
    }
    imp.sort_by(|a, b| b.1.total_cmp(&a.1));
    let most = imp.first().map_or(1.0, |m| m.1).max(1e-9);
    ui.label(egui::RichText::new(tl!("Most important bands")).strong());
    for (n, v) in imp.iter().take(8) {
        ui.horizontal(|ui| {
            ui.label(n.as_str());
            let (r, _) = ui.allocate_exact_size(egui::vec2(120.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.min, egui::vec2(120.0 * (*v / most) as f32, 10.0)),
                2.0,
                egui::Color32::from_rgb(0x08, 0x91, 0xB2),
            );
            ui.label(format!("{:.0}%", v * 100.0));
        });
    }
}

pub(crate) fn accuracy_section(app: &mut RustGisApp, ui: &mut Ui, rs: &[String], t: &crate::theme::Tokens) {
    let t = *t;
    section(ui, &t, 6, "Classified map: areas and names", false, false, |ui| {
        pick(ui, "rslab_cmap", "Map", &mut app.ui.rslab.class_map, rs);
        let map = app.ui.rslab.class_map.clone();
        if map.is_empty() {
            return;
        }
        if ui.button(tl!("Class area (ha)")).on_hover_text(tl!("Each class's area; name the classes (clusters) here")).clicked()
            && let Some(v) = now(app, "raster.classAreas", json!({"layer": map}))
        {
            app.ui.rslab.class_labels = v["classes"]
                .as_array()
                .map(|a| a.iter().filter_map(|c| Some((c["value"].as_f64()? as f32, c["class"].as_str()?.to_string()))).collect())
                .unwrap_or_default();
            keep_result(app, "areas", v);
        }
        if let Some(v) = result(app, "areas").cloned() {
            egui::Grid::new("rslab_areas").striped(true).show(ui, |ui| {
                for h in ["Value", "Class", "Area (ha)"] {
                    ui.label(egui::RichText::new(tl!(h)).strong());
                }
                ui.end_row();
                let rows = v["classes"].as_array().cloned().unwrap_or_default();
                for (i, c) in rows.iter().enumerate() {
                    ui.label(c["value"].as_f64().map_or_else(|| c["value"].to_string(), |v| format!("{v}")));
                    if let Some(l) = app.ui.rslab.class_labels.get_mut(i) {
                        ui.add_sized([130.0, 18.0], egui::TextEdit::singleline(&mut l.1));
                    } else {
                        ui.label(c["class"].as_str().unwrap_or(""));
                    }
                    ui.label(format!("{:.1}", c["hectares"].as_f64().unwrap_or(0.0)));
                    ui.end_row();
                }
            });
            let rows = v["classes"].as_array().cloned().unwrap_or_default();
            crate::rsclasses::area_bars(app, ui, &map, &rows);
            if ui
                .button(tl!("Apply class colours"))
                .on_hover_text(tl!("Draws each class in its colour from the class list (matched by name, else by id)"))
                .clicked()
            {
                crate::rsclasses::apply_colours(app, &map);
            }
            if ui.button(tl!("Save class names")).clicked() {
                let names: serde_json::Map<String, Value> =
                    app.ui.rslab.class_labels.iter().map(|(v, n)| (format!("{v}"), json!(n))).collect();
                if now(app, "raster.classNames", json!({"layer": map, "names": names})).is_some() {
                    say(app, true, tl!("Class names saved.").to_string());
                }
            }
        }
        if app.session.map().layer_by_name(&map).is_some()
            && ui
                .button(tl!("Class map to polygons"))
                .on_hover_text(tl!("Each patch of one class becomes a polygon with its class and hectares"))
                .clicked()
        {
            let out = fresh(app, &format!("{map}_polygons"));
            if let Some(v) = now(app, "raster.toPolygons", json!({"layer": map, "minPixels": 4, "name": out})) {
                say(app, true, crate::i18n::fmt("{n} polygons made.", &[("n", &v["polygons"].to_string())]));
            }
        }
    });
    let map = app.ui.rslab.class_map.clone();
    if map.is_empty() {
        return;
    }
    let checked = result(app, "accuracy").is_some();
    section(ui, &t, 6, "Accuracy and clean-up", false, checked, |ui| {
        ui.horizontal_wrapped(|ui| {
            let st = &mut app.ui.rslab;
            ui.label(tl!("Majority filter (0 = off)"));
            ui.add(egui::DragValue::new(&mut st.majority).range(0.0..=7.0).speed(0.05).fixed_decimals(0));
            ui.label(tl!("Minimum mapping unit"));
            ui.add(egui::DragValue::new(&mut st.sieve).range(1.0..=1000.0).speed(0.5).fixed_decimals(0).suffix(" px"));
            if ui.button(tl!("Clean up")).clicked() {
                let maj = match st.majority.round() as u64 {
                    0 => 0,
                    1..=4 => 3,
                    5..=6 => 5,
                    _ => 7,
                };
                let out = format!("{map}_clean");
                let p = json!({"layer": map, "minPixels": st.sieve.round() as u64, "majority": maj, "name": out});
                run_one(app, "Cleaning up", "raster.sieve", p, &out, Some("sieve"));
            }
        });
        if let Some(n) = result(app, "sieve").and_then(|v| v["changed"].as_u64()) {
            ui.label(egui::RichText::new(crate::i18n::fmt("Sieve: {n} pixels changed.", &[("n", &n.to_string())])).weak());
        }
        {
            const DESIGNS: [(&str, &str); 3] = [
                ("proportional", "Cochran total, proportional to class area (recommended)"),
                ("equal", "Cochran total, equal per class"),
                ("fixed", "Fixed number per class"),
            ];
            let st = &mut app.ui.rslab;
            let current = DESIGNS.iter().find(|d| d.0 == st.design).map_or("", |d| d.1);
            egui::ComboBox::from_label(tl!("Sample design")).selected_text(tl!(current)).width(260.0).truncate().show_ui(ui, |ui| {
                for (id, label) in DESIGNS {
                    ui.selectable_value(&mut st.design, id, tl!(label));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if st.design == "fixed" {
                    ui.label(tl!("Points per class"));
                    ui.add(egui::DragValue::new(&mut st.points).range(5.0..=500.0).speed(0.5).fixed_decimals(0));
                } else {
                    ui.label(tl!("Expected accuracy / margin"));
                    ui.add(egui::DragValue::new(&mut st.expected).range(0.5..=0.99).speed(0.005).fixed_decimals(2))
                        .on_hover_text(tl!("Expected overall accuracy p"));
                    ui.add(egui::DragValue::new(&mut st.margin).range(0.01..=0.2).speed(0.001).fixed_decimals(3))
                        .on_hover_text(tl!("Margin of error e (± of the accuracy estimate)"));
                    if st.design == "proportional" {
                        ui.label(tl!("Min. per class"));
                        ui.add(egui::DragValue::new(&mut st.min_per_class).range(0.0..=500.0).speed(0.5).fixed_decimals(0))
                            .on_hover_text(tl!("Minimum points per class (Olofsson et al. 2014 suggest 50–100 for validation)"));
                    }
                }
            });
            if st.design != "fixed" {
                let n = rustgis_engine::analysis::rslab::cochran_n(st.expected, st.margin);
                ui.label(
                    egui::RichText::new(crate::i18n::fmt("Cochran n = z²·p·(1−p)/e² + 10% = {n} points", &[("n", &n.to_string())]))
                        .small()
                        .weak(),
                );
            }
        }
        if ui
            .button(tl!("Generate validation points"))
            .on_hover_text(tl!("Stratified random points: label each one below (Label the points), then compute accuracy"))
            .clicked()
        {
            let st = &app.ui.rslab;
            let p = json!({"layer": map, "design": st.design, "perClass": st.points.round() as u64, "expectedAccuracy": st.expected,
                "margin": st.margin, "minPerClass": st.min_per_class.round() as u64, "name": format!("{map}_validation")});
            let name = format!("{map}_validation");
            if let Some(v) = now(app, "raster.samplePoints", p) {
                app.ui.rslab.reference = name;
                app.ui.rslab.ref_field = "ref_class".into();
                app.ui.rslab.lb_row = None;
                say(app, true, crate::i18n::fmt("{n} validation points: label them below.", &[("n", &v["points"].to_string())]));
            }
        }
        let refs = vectors(app, false);
        if !refs.is_empty() {
            pick(ui, "rslab_ref", "Reference layer", &mut app.ui.rslab.reference, &refs);
            let fs = fields(app, &app.ui.rslab.reference.clone());
            pick(ui, "rslab_reff", "Reference class field", &mut app.ui.rslab.ref_field, &fs);
            crate::rsclasses::label_points_ui(app, ui, &map);
            if ui.button(egui::RichText::new(tl!("Compute accuracy")).strong()).clicked() {
                let (r, f) = (app.ui.rslab.reference.clone(), app.ui.rslab.ref_field.clone());
                if let Some(v) = now(app, "raster.accuracy", json!({"layer": map, "reference": r, "classField": f})) {
                    crate::statistics::add_accuracy(app, &map, &app.ui.rslab.reference.clone(), &v);
                    keep_result(app, "accuracy", v);
                }
            }
        }
        if let Some(v) = result(app, "accuracy").cloned() {
            accuracy_tables(ui, &v);
            accuracy_send(app, ui, &map, &v);
            if ui.button(tl!("Export CSV")).on_hover_text(tl!("The error matrix and the accuracy figures, as a table")).clicked() {
                crate::rsclasses::export_accuracy(app);
            }
        }
    });
}

/// The accuracy's tables for a paper, sent to the Document, the Spreadsheet and the rest.
pub(crate) fn accuracy_send(app: &mut RustGisApp, ui: &mut Ui, map: &str, v: &Value) {
    if v["tables"].is_array() {
        ui.horizontal_wrapped(|ui| {
            let from = crate::tablemap::From::Layer(app.ui.rslab.reference.clone());
            let title = tl!("Accuracy of a Classification");
            crate::plotsend::buttons(app, ui, &|| crate::statistics::piece(&from, title, map, v));
        });
    }
}

pub(crate) fn accuracy_tables(ui: &mut Ui, v: &Value) {
    let classes: Vec<String> =
        v["classes"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
    ui.label(crate::i18n::fmt(
        "Overall accuracy {oa}%, kappa {k}, area-weighted {w}%, {n} samples",
        &[
            ("oa", &format!("{:.1}", f("overall") * 100.0)),
            ("k", &format!("{:.3}", f("kappa"))),
            ("w", &format!("{:.1}", f("weightedOverall") * 100.0)),
            ("n", &v["samples"].to_string()),
        ],
    ));
    let arr = |k: &str| -> Vec<f64> { v[k].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default() };
    let (users, producers, mapped, est, ci) =
        (arr("users"), arr("producers"), arr("mappedHectares"), arr("estimatedHectares"), arr("ci95Hectares"));
    egui::ScrollArea::horizontal().id_salt("rslab_acc").show(ui, |ui| {
        egui::Grid::new("rslab_matrix").striped(true).show(ui, |ui| {
            ui.label(egui::RichText::new(tl!("Map / Ref")).strong());
            for c in &classes {
                ui.label(egui::RichText::new(c).strong());
            }
            ui.label(egui::RichText::new(tl!("User's acc.")).strong());
            ui.end_row();
            for (i, c) in classes.iter().enumerate() {
                ui.label(egui::RichText::new(c).strong());
                for j in 0..classes.len() {
                    let n = v["matrix"][i][j].as_u64().unwrap_or(0).to_string();
                    ui.label(if i == j { egui::RichText::new(n).strong() } else { egui::RichText::new(n) });
                }
                ui.label(format!("{:.0}%", users.get(i).copied().unwrap_or(0.0) * 100.0));
                ui.end_row();
            }
            ui.label(egui::RichText::new(tl!("Producer's acc.")).strong());
            for j in 0..classes.len() {
                ui.label(format!("{:.0}%", producers.get(j).copied().unwrap_or(0.0) * 100.0));
            }
            ui.end_row();
        });
    });
    ui.label(egui::RichText::new(tl!("Area-adjusted estimates")).strong());
    egui::Grid::new("rslab_est").striped(true).show(ui, |ui| {
        for h in ["Class", "Mapped (ha)", "Estimated (ha)", "± 95% CI (ha)"] {
            ui.label(egui::RichText::new(tl!(h)).strong());
        }
        ui.end_row();
        for (i, c) in classes.iter().enumerate() {
            ui.label(c);
            for x in [&mapped, &est, &ci] {
                ui.label(format!("{:.0}", x.get(i).copied().unwrap_or(0.0)));
            }
            ui.end_row();
        }
    });
}

/// A colour for the `i`th class of a diagram.
pub(crate) fn class_color(i: usize) -> egui::Color32 {
    const C: [(u8, u8, u8); 10] = [
        (0x2E, 0x86, 0xC1),
        (0x27, 0xAE, 0x60),
        (0xF3, 0x9C, 0x12),
        (0xC0, 0x39, 0x2B),
        (0x8E, 0x44, 0xAD),
        (0x16, 0xA0, 0x85),
        (0xD3, 0x54, 0x00),
        (0x7F, 0x8C, 0x8D),
        (0xF1, 0xC4, 0x0F),
        (0x2C, 0x3E, 0x50),
    ];
    let (r, g, b) = C[i % C.len()];
    egui::Color32::from_rgb(r, g, b)
}

/// A land-cover class's usual colour, found from its name (water blue, trees green and so on),
/// or the `i`th of the class palette when the name says nothing.
fn cover_colour(name: &str, i: usize) -> egui::Color32 {
    let n = name.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
    let (r, g, b) = if has(&["flooded", "wetland", "marsh"]) {
        (0x7A, 0x87, 0xC6)
    } else if has(&["mangrove"]) {
        (0x00, 0xA0, 0x6E)
    } else if has(&["water", "river", "lake"]) {
        (0x41, 0x9B, 0xDF)
    } else if has(&["tree", "forest", "wood"]) {
        (0x39, 0x7D, 0x49)
    } else if has(&["crop", "rice", "agri", "farm", "paddy"]) {
        (0xE4, 0x96, 0x35)
    } else if has(&["built", "urban", "settle", "city"]) {
        (0xC4, 0x28, 0x1B)
    } else if has(&["bare", "sand", "soil"]) {
        (0xA5, 0x9B, 0x8F)
    } else if has(&["range", "grass", "shrub", "herb"]) {
        (0xC8, 0xB4, 0x6E)
    } else if has(&["cloud"]) {
        (0xB0, 0xB0, 0xB8)
    } else if has(&["snow", "ice"]) {
        (0xA8, 0xEB, 0xFF)
    } else {
        return class_color(i);
    };
    egui::Color32::from_rgb(r, g, b)
}

/// The Sankey diagram of a from → to matrix: date 1's classes on the left, date 2's on the right,
/// bands as wide as the area that went from one to the other. Both sides list the classes in the
/// same order and each node's bands are stacked in the order of the other side, so few cross;
/// labels carry each class's share and are pushed apart (with a leader line) when nodes are thin.
pub(crate) fn sankey(ui: &mut Ui, rows: &[(String, String, f64)]) {
    // One class order for both sides: first seen on the left, then on the right.
    let mut names: Vec<String> = Vec::new();
    for (a, _, _) in rows {
        if !names.contains(a) {
            names.push(a.clone());
        }
    }
    for (_, b, _) in rows {
        if !names.contains(b) {
            names.push(b.clone());
        }
    }
    let n = names.len();
    let idx = |s: &str| names.iter().position(|x| x == s).unwrap_or(0);
    let mut left = vec![0.0f64; n];
    let mut right = vec![0.0f64; n];
    let mut flows: Vec<(usize, usize, f64)> = Vec::new();
    for (a, b, ha) in rows {
        if *ha > 0.0 {
            let (i, j) = (idx(a), idx(b));
            left[i] += ha;
            right[j] += ha;
            flows.push((i, j, *ha));
        }
    }
    let total: f64 = left.iter().sum();
    if total <= 0.0 {
        return;
    }
    let colour = |i: usize| cover_colour(&names[i], i);
    let font = egui::FontId::proportional(11.0);
    let text = ui.visuals().text_color();
    let dim = ui.visuals().weak_text_color();
    let label = |i: usize, ha: f64| format!("{} {:.0}%", tl!(&names[i]), 100.0 * ha / total);
    let shown_l: Vec<usize> = (0..n).filter(|&i| left[i] > 0.0).collect();
    let shown_r: Vec<usize> = (0..n).filter(|&i| right[i] > 0.0).collect();
    let line_h = 14.0;
    let pad = 8.0;
    let gap = 6.0;
    let most = shown_l.len().max(shown_r.len()) as f32;
    let height = (most * (line_h + 4.0) + 2.0 * pad).clamp(240.0, 420.0);
    let width = ui.available_width().clamp(300.0, 560.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let p = ui.painter_at(rect);
    // Label columns as wide as the widest label (up to a third of the width each).
    let widest = |side: &[usize], v: &[f64]| {
        side.iter().map(|&i| p.layout_no_wrap(label(i, v[i]), font.clone(), text).size().x).fold(0.0f32, f32::max).min(width * 0.33)
    };
    let (wl, wr) = (widest(&shown_l, &left), widest(&shown_r, &right));
    let bar = 10.0;
    let lx = rect.left() + wl + 14.0 + bar;
    let rx = rect.right() - wr - 14.0 - bar;
    let (top, bottom) = (rect.top() + pad, rect.bottom() - pad);
    let span = bottom - top;
    let scale = |count: usize| (span - gap * count.saturating_sub(1) as f32) / total as f32;
    let (sl, sr) = (scale(shown_l.len()), scale(shown_r.len()));
    // Node tops.
    let place = |side: &[usize], v: &[f64], s: f32| -> Vec<(usize, f32, f32)> {
        let mut y = top;
        side.iter()
            .map(|&i| {
                let h = (v[i] as f32 * s).max(1.5);
                let at = (i, y, h);
                y += h + gap;
                at
            })
            .collect()
    };
    let nodes_l = place(&shown_l, &left, sl);
    let nodes_r = place(&shown_r, &right, sr);
    let node_top = |nodes: &[(usize, f32, f32)], i: usize| nodes.iter().find(|x| x.0 == i).map_or(top, |x| x.1);
    // Each flow's place in its two nodes: on the left in the order of its destination, on the
    // right in the order of its source.
    let mut by_dest = flows.clone();
    by_dest.sort_by_key(|f| (f.0, f.1));
    let mut start_l: Vec<f32> = (0..n).map(|i| node_top(&nodes_l, i)).collect();
    let mut y0 = std::collections::HashMap::new();
    for &(i, j, ha) in &by_dest {
        y0.insert((i, j), start_l[i]);
        start_l[i] += ha as f32 * sl;
    }
    let mut by_src = flows.clone();
    by_src.sort_by_key(|f| (f.1, f.0));
    let mut start_r: Vec<f32> = (0..n).map(|i| node_top(&nodes_r, i)).collect();
    let mut y1 = std::collections::HashMap::new();
    for &(i, j, ha) in &by_src {
        y1.insert((i, j), start_r[j]);
        start_r[j] += ha as f32 * sr;
    }
    // Unchanged bands first and faint, then the changes, the smallest on top.
    let mut order = flows.clone();
    order.sort_by(|a, b| (a.0 != a.1).cmp(&(b.0 != b.1)).then(b.2.total_cmp(&a.2)));
    let at = |t: f32, from: f32, to: f32| {
        let s = t * t * (3.0 - 2.0 * t);
        egui::pos2(lx + (rx - lx) * t, from + (to - from) * s)
    };
    let pointer = resp.hover_pos();
    let mut hovered: Option<(usize, usize, f64)> = None;
    for &(i, j, ha) in &order {
        let (a, b) = (y0[&(i, j)], y1[&(i, j)]);
        let (hl, hr) = ((ha as f32 * sl).max(0.6), (ha as f32 * sr).max(0.6));
        let tiny = ha / total < 0.002;
        let alpha = if i == j {
            0.22
        } else if tiny {
            0.18
        } else {
            0.5
        };
        let mut c = colour(i).gamma_multiply(alpha);
        if let Some(q) = pointer
            && q.x > lx
            && q.x < rx
        {
            let t = (q.x - lx) / (rx - lx);
            let (u, d) = (at(t, a, b).y, at(t, a + hl, b + hr).y);
            if q.y >= u - 1.0 && q.y <= d + 1.0 {
                hovered = Some((i, j, ha));
                c = colour(i).gamma_multiply(0.85);
            }
        }
        const N: usize = 24;
        for k in 0..N {
            let (t0, t1) = (k as f32 / N as f32, (k + 1) as f32 / N as f32);
            let quad = vec![at(t0, a, b), at(t1, a, b), at(t1, a + hl, b + hr), at(t0, a + hl, b + hr)];
            p.add(egui::Shape::convex_polygon(quad, c, egui::Stroke::NONE));
        }
    }
    // Labels at their nodes' middles, pushed apart so none overlap and kept inside the box.
    let spread = |nodes: &[(usize, f32, f32)]| -> Vec<f32> {
        let mut y: Vec<f32> = nodes.iter().map(|x| x.1 + x.2 / 2.0).collect();
        for _ in 0..4 {
            for k in 1..y.len() {
                y[k] = y[k].max(y[k - 1] + line_h);
            }
            if let Some(last) = y.last_mut() {
                *last = last.min(rect.bottom() - line_h / 2.0);
            }
            for k in (0..y.len().saturating_sub(1)).rev() {
                y[k] = y[k].min(y[k + 1] - line_h);
            }
            if let Some(first) = y.first_mut() {
                *first = first.max(rect.top() + line_h / 2.0);
            }
        }
        y
    };
    for (side, nodes, v) in [(0, &nodes_l, &left), (1, &nodes_r, &right)] {
        let ys = spread(nodes);
        for (&(i, y, h), &ty) in nodes.iter().zip(&ys) {
            let x = if side == 0 { lx - bar } else { rx };
            p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(bar, h)), 1.0, colour(i));
            let mid = y + h / 2.0;
            let (anchor, tx) = if side == 0 { (egui::Align2::RIGHT_CENTER, x - 8.0) } else { (egui::Align2::LEFT_CENTER, x + bar + 8.0) };
            if (ty - mid).abs() > 2.0 {
                let from = if side == 0 { egui::pos2(x, mid) } else { egui::pos2(x + bar, mid) };
                let to = egui::pos2(if side == 0 { tx + 3.0 } else { tx - 3.0 }, ty);
                p.line_segment([from, to], egui::Stroke::new(0.7, dim));
            }
            let g = p.layout_no_wrap(label(i, v[i]), font.clone(), text);
            let w = if side == 0 { wl } else { wr };
            let r = anchor.anchor_size(egui::pos2(tx, ty), egui::vec2(g.size().x.min(w), g.size().y));
            p.with_clip_rect(r.intersect(rect)).galley(r.min, g, text);
        }
    }
    if let Some((i, j, ha)) = hovered {
        let line = if i == j {
            crate::i18n::fmt("{a}: unchanged, {ha} ha", &[("a", tl!(&names[i])), ("ha", &format!("{ha:.1}"))])
        } else {
            crate::i18n::fmt("{a} → {b}: {ha} ha", &[("a", tl!(&names[i])), ("b", tl!(&names[j])), ("ha", &format!("{ha:.1}"))])
        };
        resp.on_hover_text_at_pointer(line);
    }
}

pub(crate) fn change_step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let rs = rasters(app);
    // Two different maps to start with: the one below the top, and the top one.
    if app.ui.rslab.before.is_empty() && app.ui.rslab.after.is_empty() && rs.len() >= 2 {
        app.ui.rslab.before.clone_from(&rs[1]);
        app.ui.rslab.after.clone_from(&rs[0]);
    }
    let picked = |app: &RustGisApp| {
        let (b, a) = (&app.ui.rslab.before, &app.ui.rslab.after);
        !b.is_empty() && !a.is_empty() && b != a
    };
    let ok = picked(app);
    section(ui, &t, 1, "Two maps: before and after", !ok, ok, |ui| {
        ui.label(egui::RichText::new(tl!("Two classified maps of the same place (or two images, for differencing).")).weak());
        pick(ui, "rslab_before", "Date 1 (before)", &mut app.ui.rslab.before, &rs);
        pick(ui, "rslab_after", "Date 2 (after)", &mut app.ui.rslab.after, &rs);
        if rs.len() < 2 {
            ui.label(
                egui::RichText::new(tl!("Needs two layers: classify two dates in 3 Classify, or download two land cover maps in 1 Data."))
                    .weak(),
            );
        }
    });
    let ok = picked(app);
    let (before, after) = (app.ui.rslab.before.clone(), app.ui.rslab.after.clone());
    let found = result(app, "crossTab").is_some();
    section(ui, &t, 2, "From → to: what became what", ok && !found, found, |ui| {
        if action(ui, &t, "Detect change", ok && !found, ok).clicked() {
            let out = format!("{before}_to_{after}");
            run_one(app, "Land-cover change", "raster.crossTab", json!({"from": before, "to": after, "name": out}), &out, Some("crossTab"));
        }
        if let Some(v) = result(app, "crossTab").cloned() {
            change_result(ui, &v);
            if ui.button(tl!("Export CSV")).on_hover_text(tl!("Each from → to change and its area, as a table")).clicked() {
                crate::rsclasses::export_change(app, &v);
            }
        }
    });
    section(ui, &t, 3, "Image differencing (index or band)", false, false, |ui| {
        let st = &mut app.ui.rslab;
        ui.horizontal(|ui| {
            ui.label(tl!("Method"));
            for (m, label) in [("difference", "Difference"), ("ratio", "Ratio"), ("percent", "Percent")] {
                ui.radio_value(&mut st.diff_method, m, tl!(label));
            }
        });
        let method = st.diff_method;
        if ui.add_enabled(ok, egui::Button::new(tl!("Run"))).clicked() {
            let out = format!("change_{method}");
            run_one(
                app,
                "Change detection",
                "raster.change",
                json!({"before": before, "after": after, "method": method, "name": out}),
                &out,
                None,
            );
        }
    });
    section(ui, &t, 4, "Change vector analysis (two images)", false, false, |ui| {
        ui.label(
            egui::RichText::new(tl!("How much and which way each pixel changed in all bands: a magnitude band, a direction band and a change map by which bands rose or fell."))
                .weak()
                .small(),
        );
        ui.horizontal(|ui| {
            ui.label(tl!("Change over the mean by"));
            ui.add(egui::DragValue::new(&mut app.ui.rslab.cva_k).range(0.0..=5.0).speed(0.05).fixed_decimals(1));
            ui.label(tl!("standard deviations"));
        });
        if ui.add_enabled(ok, egui::Button::new(tl!("Run"))).clicked() {
            let out = fresh(app, &format!("{before}_cva"));
            let k = app.ui.rslab.cva_k;
            run_one(
                app,
                "Change vector analysis",
                "raster.cva",
                json!({"before": before, "after": after, "threshold": k, "name": out}),
                &out,
                None,
            );
        }
    });
}

/// Spectral unmixing: each pixel's share of vegetation, soil, water and the like (endmembers
/// found in the image, or the training classes' spectra).
pub(crate) fn unmix_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str, count: usize, has: bool) {
    heading(ui, "Spectral unmixing");
    ui.label(
        egui::RichText::new(tl!(
            "Each pixel as a mix: a band for each endmember's share (0 to 1), useful where one pixel holds several covers."
        ))
        .weak()
        .small(),
    );
    let st = &mut app.ui.rslab;
    let classes = !st.training.is_empty() && !st.class_field.is_empty();
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled(classes, egui::Checkbox::new(&mut st.unmix_training, tl!("The training classes' spectra")))
            .on_hover_text(tl!("Each class of the training polygons (3 Classify) is an endmember"));
        if !(classes && st.unmix_training) {
            ui.label(tl!("Endmembers"));
            ui.add(egui::DragValue::new(&mut st.unmix_count).range(2.0..=count.max(2) as f64).speed(0.05).fixed_decimals(0))
                .on_hover_text(tl!("Found in the image automatically: its purest, most different pixels"));
        }
    });
    if ui.add_enabled(has && count >= 2, egui::Button::new(tl!("Unmix"))).clicked() {
        let st = &app.ui.rslab;
        let out = fresh(app, &format!("{image}_fractions"));
        let mut p = json!({"layer": image, "name": out});
        if classes && st.unmix_training {
            p["training"] = json!(st.training);
            p["classField"] = json!(st.class_field);
        } else {
            p["endmembers"] = json!((st.unmix_count.round() as usize).clamp(2, count.max(2)));
        }
        let name = run_one(app, "Spectral unmixing", "raster.unmix", p, &out, None);
        add_derived(app, name);
    }
}

pub(crate) fn change_result(ui: &mut Ui, v: &Value) {
    let rows: Vec<(String, String, f64)> = v["matrix"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| Some((r["fromClass"].as_str()?.to_string(), r["toClass"].as_str()?.to_string(), r["hectares"].as_f64()?)))
                .collect()
        })
        .unwrap_or_default();
    ui.label(crate::i18n::fmt("Changed area: {ha} ha", &[("ha", &format!("{:.1}", v["changedHectares"].as_f64().unwrap_or(0.0)))]));
    ui.label(egui::RichText::new(tl!("Sankey diagram")).strong());
    sankey(ui, &rows);
    let mut classes: Vec<String> = Vec::new();
    for (a, b, _) in &rows {
        for c in [a, b] {
            if !classes.contains(c) {
                classes.push(c.clone());
            }
        }
    }
    ui.label(egui::RichText::new(tl!("Gains and losses per class")).strong());
    egui::ScrollArea::horizontal().id_salt("rslab_gain_scroll").show(ui, |ui| {
        egui::Grid::new("rslab_gain").striped(true).show(ui, |ui| {
            for h in ["Class", "Date 1 (ha)", "Date 2 (ha)", "Gain", "Loss", "Net"] {
                ui.label(egui::RichText::new(tl!(h)).strong());
            }
            ui.end_row();
            for c in &classes {
                let sum = |f: &dyn Fn(&(String, String, f64)) -> bool| rows.iter().filter(|r| f(r)).map(|r| r.2).sum::<f64>();
                let d1 = sum(&|r| r.0 == *c);
                let d2 = sum(&|r| r.1 == *c);
                let gain = sum(&|r| r.1 == *c && r.0 != *c);
                let loss = sum(&|r| r.0 == *c && r.1 != *c);
                ui.label(c);
                for x in [d1, d2, gain, loss] {
                    ui.label(format!("{x:.1}"));
                }
                ui.label(format!("{:+.1}", gain - loss));
                ui.end_row();
            }
        })
    });
    ui.label(egui::RichText::new(tl!("Largest changes (from → to)")).strong());
    let mut changes: Vec<&(String, String, f64)> = rows.iter().filter(|r| r.0 != r.1).collect();
    changes.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (a, b, ha) in changes.iter().take(8) {
        ui.label(format!("{a} → {b}: {ha:.1} ha"));
    }
}

pub(crate) fn map_step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    section(ui, &t, 1, "Map layout (print)", false, false, |ui| {
        let km = crate::khdata::khmer();
        if app.ui.rslab.title.is_empty() {
            let place = area(app).map(|a| a.place).unwrap_or_default();
            app.ui.rslab.title = auto_title(&place, "", false, km);
        }
        ui.horizontal(|ui| {
            ui.label(tl!("Title"));
            ui.add(egui::TextEdit::singleline(&mut app.ui.rslab.title).desired_width(250.0));
        });
        ui.horizontal(|ui| {
            let place = area(app).map(|a| a.place).unwrap_or_default();
            let year: String = app.ui.rslab.image.split('_').nth(1).map(|d| d.chars().take(4).collect()).unwrap_or_default();
            if ui.button(tl!("Image title")).clicked() {
                app.ui.rslab.title = auto_title(&place, &year, false, km);
            }
            if ui.button(tl!("Land cover title")).clicked() {
                app.ui.rslab.title = auto_title(&place, &year, true, km);
            }
        });
        ui.horizontal(|ui| {
            ui.label(tl!("Sheet style"));
            let label = |k: &str| match k {
                "california" => tl!("California 1977 (white sheet)"),
                "british" => tl!("British 1969 (grey sheet, degree ticks)"),
                "vintage" => tl!("Vintage Atlas (cream paper, sepia)"),
                "chersky" => tl!("Chersky 2025 (grey-cream paper, crosses)"),
                "usgs" => tl!("USGS Quad 3D (pale sheet, floating map)"),
                _ => tl!("KHGIS (panel)"),
            };
            egui::ComboBox::from_id_salt("rslab_sheet").selected_text(label(app.ui.rslab.sheet)).show_ui(ui, |ui| {
                for k in ["", "california", "british", "vintage", "chersky", "usgs"] {
                    ui.selectable_value(&mut app.ui.rslab.sheet, k, label(k));
                }
            });
        });
        if action(ui, &t, "Create map layout", true, true)
            .on_hover_text(tl!("An A4 map of the view: title, legend, scale bar, north arrow, inset and sources"))
            .clicked()
        {
            let title = app.ui.rslab.title.clone();
            let mut q = json!({"lang": crate::khdata::lang(), "title": title, "author": "Geoinformatics and Research Lab, RUPP"});
            if !app.ui.rslab.sheet.is_empty() {
                q["preset"] = json!(app.ui.rslab.sheet);
            }
            match app.run("khgis.autoLayout", q) {
                Ok(_) => say(app, true, tl!("Map layout made: Publish › Export to save it as PDF.").to_string()),
                Err(e) => say(app, false, e),
            }
        }
        if ui
            .button(egui::RichText::new(tl!("PDF report")).strong())
            .on_hover_text(tl!("An A4 report: the map, legend, class areas (table and chart), accuracy and change, saved as PDF"))
            .clicked()
        {
            crate::rstools::report(app);
        }
    });
    section(ui, &t, 2, "Topographic map (Sat2Topo)", false, false, |ui| {
        let busy = app.ui.rslab.topo.is_some() || app.ui.rslab.chain.is_some();
        if ui
            .add_enabled(!busy, egui::Button::new(egui::RichText::new(tl!("Topographic map from the latest image")).strong()))
            .on_hover_text(tl!(
                "As the Sat2Topo plugin: the latest clear Sentinel-2 image of the study area, its land cover learnt from ESA WorldCover (random forest, cleaned up, as polygons), contours, spot heights and relief from the Copernicus DEM, OpenStreetMap roads, rivers, villages, schools, health and pagodas for a province or district (and Overture's building footprints for a district: Google, Microsoft and OpenStreetMap), all styled as one topographic map"
            ))
            .clicked()
        {
            sat_to_topo(app);
        }
        // The model library learnt place by place.
        ui.horizontal_wrapped(|ui| {
            if ui.button(tl!("Model library")).on_hover_text(tl!("The places the land cover model learnt from: each topographic map adds its place's training pixels, and the model is trained on every place's")).clicked() {
                match app.run("raster.modelLibrary", json!({})) {
                    Ok(v) => {
                        let places = v["places"].as_array().cloned().unwrap_or_default();
                        let list: Vec<String> = places.iter().map(|p| format!("{} ({})", p["place"].as_str().unwrap_or(""), p["learnt"].as_str().unwrap_or(""))).collect();
                        let line = crate::i18n::fmt("Model library: {n} place(s): {list}. Kept {at}.", &[("n", &places.len().to_string()), ("list", &list.join(", ")), ("at", v["keptAt"].as_str().unwrap_or(""))]);
                        say(app, true, line);
                    }
                    Err(e) => say(app, false, e),
                }
            }
            let place = area(app).map(|a| a.place).unwrap_or_default();
            if !place.is_empty() && ui.button(tl!("Forget this place")).clicked() {
                match app.run("raster.modelLibrary", json!({"action": "forget", "place": place})) {
                    Ok(_) => say(app, true, crate::i18n::fmt("The model library forgot {place}.", &[("place", &place)])),
                    Err(e) => say(app, false, e),
                }
            }
            if ui.button(tl!("Reset library")).clicked() {
                match app.run("raster.modelLibrary", json!({"action": "reset"})) {
                    Ok(_) => say(app, true, tl!("The model library is empty.").to_string()),
                    Err(e) => say(app, false, e),
                }
            }
        });
        // Roads traced from the image itself (best on sharp imagery).
        let image = app.ui.rslab.image.clone();
        if ui
            .add_enabled(!image.is_empty() && app.session.map().layer_by_name(&image).is_some(), egui::Button::new(tl!("Detect roads in the image")))
            .on_hover_text(tl!("Roads no map has yet, traced from the image: long narrow strips brighter or darker than both their sides. Best on sharp imagery (0.5 to 3 m: Google, Esri, drone); a 10 m image misses most"))
            .clicked()
        {
            match app.run("raster.detectRoads", json!({"layer": image})) {
                Ok(v) => {
                    let _ = app.run("map.topoStyle", json!({"lang": crate::khdata::lang(), "order": false}));
                    say(app, true, crate::i18n::fmt("{n} road line(s) traced.", &[("n", &v["roads"].to_string())]));
                }
                Err(e) => say(app, false, e),
            }
        }
    });
    section(ui, &t, 3, "3D", false, false, |ui| {
        relief_ui(app, ui, &t);
        ui.separator();
        if ui
            .button(tl!("Open in Cambodia 3D"))
            .on_hover_text(tl!("The middle of the map view as a 3D landscape with trees and houses (up to 4 × 4 km)"))
            .clicked()
            && let Err(e) = app.run("ui.cambodia3d", json!({}))
        {
            say(app, false, e);
        }
    });
}

/// 3D Relief: the land cover (or image) draped over a DEM, lit by it, as a block cut to the area.
fn relief_ui(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let rs = rasters(app);
    // Land cover (classes) is the map, never the DEM.
    let classes: Vec<String> = rs
        .iter()
        .filter(|n| {
            app.session.map().layer_by_name(n).and_then(|l| l.raster.as_ref()).is_some_and(|r| {
                matches!(
                    r.style.renderer,
                    rustgis_engine::map::raster::RasterRenderer::UniqueValues { .. }
                        | rustgis_engine::map::raster::RasterRenderer::Colormap
                )
            })
        })
        .cloned()
        .collect();
    let st = &mut app.ui.rslab;
    let dem_like = |n: &String| {
        let n = n.to_lowercase();
        ["dem", "srtm", "elev", "height", "dtm"].iter().any(|k| n.contains(k))
    };
    if st.relief_dem.is_empty() || !rs.contains(&st.relief_dem) || classes.contains(&st.relief_dem) {
        // A DEM of the user's own before a copy 3D Relief cut from one.
        let heights = |n: &&String| dem_like(n) && !classes.contains(n);
        let own = rs.iter().filter(heights).find(|n| !n.ends_with("(3D relief)"));
        st.relief_dem = own.or_else(|| rs.iter().find(heights)).cloned().unwrap_or_default();
    }
    let dem_named = |n: &String| dem_like(n) && !classes.contains(n);
    if st.relief_layer.is_empty()
        || !rs.contains(&st.relief_layer)
        || st.relief_layer == st.relief_dem
        || (dem_named(&st.relief_layer) && !classes.is_empty())
    {
        // A land cover map first: the classified one, the downloaded one, any.
        let classified = [&st.class_map, &st.image].into_iter().find(|n| classes.contains(n) && **n != st.relief_dem).cloned();
        st.relief_layer = classified
            .or_else(|| classes.iter().find(|n| **n != st.relief_dem).cloned())
            .or_else(|| rs.iter().find(|n| **n != st.relief_dem && !dem_named(n)).cloned())
            .unwrap_or_default();
    }
    let polys = vectors(app, true);
    let st = &mut app.ui.rslab;
    if !st.relief_area.is_empty() && !polys.contains(&st.relief_area) {
        st.relief_area.clear();
    }
    if st.relief_area.is_empty() {
        // The study area's outline, an AOI layer, or the province or district by its name: a
        // block without one is cut to the map's box.
        let named = [st.district.as_str(), st.province.as_str()];
        st.relief_area = [&st.area_added, &st.area_layer]
            .into_iter()
            .find(|n| !n.is_empty() && polys.contains(n))
            .cloned()
            .or_else(|| polys.iter().find(|n| n.to_lowercase().starts_with("aoi")).cloned())
            .or_else(|| polys.iter().find(|n| named.iter().any(|p| !p.is_empty() && n.as_str() == *p)).cloned())
            .unwrap_or_default();
    }
    ui.label(egui::RichText::new(tl!("3D relief map: land cover on the DEM, lit, as a block cut to the area")).color(t.text_dim));
    pick(ui, "rslab_rlayer", "Map", &mut st.relief_layer, &rs);
    pick(ui, "rslab_rdem", "DEM", &mut st.relief_dem, &rs);
    let mut areas = vec![String::new()];
    areas.extend(polys);
    pick(ui, "rslab_rarea", "Area", &mut st.relief_area, &areas);
    ui.horizontal(|ui| {
        ui.label(tl!("Exaggeration"));
        ui.add(
            egui::Slider::new(&mut st.relief_ex, 0.0..=20.0)
                .step_by(0.5)
                .custom_formatter(|v, _| if v < 1.0 { tl!("auto").to_string() } else { format!("{v}×") }),
        );
    });
    // The shading: set before it's made, and changed at once on one already made.
    let mut restyle = false;
    ui.horizontal(|ui| {
        ui.label(tl!("Shade"));
        let r = ui
            .add(egui::Slider::new(&mut st.relief_shade, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
            .on_hover_text(tl!("How dark the slopes turned from the sun are: lower is softer"));
        restyle |= r.drag_stopped() || (r.changed() && !r.dragged());
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Strength"));
        let r = ui
            .add(egui::Slider::new(&mut st.relief_strength, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
            .on_hover_text(tl!("How strongly the light and shade show on the map: lower keeps the map's own colours, softer and greyer"));
        restyle |= r.drag_stopped() || (r.changed() && !r.dragged());
        restyle |= ui
            .checkbox(&mut st.relief_shadows, tl!("Cast shadows"))
            .on_hover_text(tl!("Shadows cast by the hills on the land behind them"))
            .changed();
    });
    let mut walls_changed = false;
    ui.horizontal(|ui| {
        ui.label(tl!("Walls"));
        walls_changed = ui
            .color_edit_button_srgb(&mut st.relief_walls)
            .on_hover_text(tl!(
                "The colour of the block's sides under the map: lighter for a softer block, the paper's colour to hide them"
            ))
            .changed();
        if ui.small_button(tl!("Default")).clicked() {
            st.relief_walls = [0x8C, 0x7B, 0x66];
            walls_changed = true;
        }
    });
    let walls_hex = format!("#{:02X}{:02X}{:02X}", st.relief_walls[0], st.relief_walls[1], st.relief_walls[2]);
    let shading = (st.relief_shade, st.relief_shadows, st.relief_strength);
    let ok = st.relief_dem != st.relief_layer && !st.relief_layer.is_empty();
    let fetch_dem = st.relief_dem.is_empty();
    let made = app.session.map().layers.iter().any(rustgis_engine::cmd::relief3d::is_relief);
    if restyle && made {
        let q = json!({"shade": shading.0, "shadows": shading.1, "strength": shading.2});
        if let Err(e) = app.run("map.relief3dShade", q) {
            say(app, false, e);
        }
    }
    let has_block = app.session.map().view.terrain.as_ref().is_some_and(|t| t.block.is_some());
    if walls_changed
        && has_block
        && let Err(e) = app.run("map.relief3dShade", json!({"walls": walls_hex}))
    {
        say(app, false, e);
    }

    if fetch_dem {
        ui.label(
            egui::RichText::new(tl!(
                "No DEM on the map: the Copernicus DEM (30 m) of the area is downloaded first. Or add your own (SRTM 30 m, a finer one)."
            ))
            .color(t.text_dim),
        );
    }
    if action(ui, t, "3D relief map", ok, ok)
        .on_hover_text(tl!("The DEM's light and shade laid over the map (its colours kept on flat ground, darker in shade, brighter on sunlit slopes), the ground raised and exaggerated, thin dark walls round the area on plain paper, the other layers hidden and the view tilted onto it. Orbit to turn it; Export Orbit or Export Block to save it"))
        .clicked()
    {
        let st = &app.ui.rslab;
        let mut q = json!({});
        if !st.relief_dem.is_empty() {
            q["dem"] = json!(st.relief_dem);
        }
        if !st.relief_layer.is_empty() {
            q["layer"] = json!(st.relief_layer);
        }
        if !st.relief_area.is_empty() {
            q["area"] = json!(st.relief_area);
        }
        if st.relief_ex >= 1.0 {
            q["exaggeration"] = json!(st.relief_ex);
        }
        q["shade"] = json!(st.relief_shade);
        q["shadows"] = json!(st.relief_shadows);
        q["strength"] = json!(st.relief_strength);
        q["walls"] = json!(format!("#{:02X}{:02X}{:02X}", st.relief_walls[0], st.relief_walls[1], st.relief_walls[2]));
        if fetch_dem {
            return relief_dem(app, q);
        }
        match app.run("map.relief3d", q) {
            Ok(v) => say(app, true, crate::i18n::fmt("3D relief: exaggerated {x}×. Drag with Orbit to turn it.", &[("x", &v["exaggeration"].to_string())])),
            Err(e) => say(app, false, e),
        }
    }
}

/// 3D Relief with no DEM on the map: the Copernicus DEM (GLO-30, 30 m) over the area is looked
/// for, then downloaded (`relief_chain`) and the 3D map made from it.
fn relief_dem(app: &mut RustGisApp, q: Value) {
    if app.ui.rslab.topo.is_some() || app.ui.rslab.chain.is_some() {
        return say(app, false, tl!("Another step is still running: wait for it, or cancel it.").to_string());
    }
    // The area's layer, else the study area, else the map draped.
    let of_layer = |app: &RustGisApp, n: &str| {
        app.session.map().layer_by_name(n).map(|l| (l.extent(), l.name.clone())).filter(|(e, _)| !e.is_empty()).map(|(e, n)| Area {
            bbox: [e.min_x, e.min_y, e.max_x, e.max_y],
            short: n.replace(' ', "_"),
            place: n,
            shape: None,
        })
    };
    let a = q["area"]
        .as_str()
        .and_then(|n| of_layer(app, n))
        .or_else(|| area(app).ok())
        .or_else(|| q["layer"].as_str().and_then(|n| of_layer(app, n)));
    let Some(a) = a else {
        return say(app, false, tl!("Choose the area (or a study area in 1 Data) so the DEM can be downloaded for it.").to_string());
    };
    let url = search_url(Dataset::Dem, a.bbox, "", "", 100.0);
    app.ui.rslab.topo = Some(TopoRun::Relief(fetch(&url), a, q));
    say(app, true, tl!("3D relief: looking for the Copernicus DEM (30 m) of the area…").to_string());
}

/// The Copernicus DEM's tiles found: downloaded over the area at 30 m (coarser over a large
/// area, as every LEE download), then the 3D map made from it.
fn relief_chain(app: &mut RustGisApp, r: Result<Vec<u8>, String>, a: &Area, mut q: Value) {
    let found = match r.and_then(|b| scenes(Dataset::Dem, &b)) {
        Ok(f) => f,
        Err(e) => return say(app, false, e),
    };
    let Some(d) = found.into_iter().next() else {
        return say(app, false, tl!("The Copernicus DEM has no tile over the area: add a DEM of your own.").to_string());
    };
    let dem = fresh(app, &format!("Copernicus_DEM_{}", a.short));
    let (dw, dh, _) = grid(a.bbox, 30.0);
    let mut steps = image_steps(app, Dataset::Dem, &d.parts(), a, &dem, (dw, dh), false, false, None);
    q["dem"] = json!(dem);
    steps.push(step("map.relief3d", q));
    app.ui.rslab.relief_dem = dem;
    start_chain(
        app,
        tl!("Making the 3D relief map").to_string(),
        steps,
        tl!("3D relief map is ready, on the Copernicus DEM (30 m). Drag with Orbit to turn it.").to_string(),
    );
}

/// The lab's panel.
pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        // The applications (step 6) come before the map (step 5), which kept its number.
        for (i, label) in
            [(0, "1 Data"), (1, "2 Enhance"), (2, "3 Classify"), (3, "4 Change"), (4, "5 LEE"), (6, "6 Applications"), (5, "7 Map")]
        {
            if ui.add(egui::Button::selectable(app.ui.rslab.step == i, tl!(label))).clicked() {
                app.ui.rslab.step = i;
            }
        }
    });
    // The run under way: its step, the background work's progress, and Cancel.
    let mut cancel = false;
    let job = crate::analysispane::background_job(app);
    if let Some(c) = &app.ui.rslab.chain {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            let mut text = format!("{} ({}/{})", c.title, (c.done + 1).min(c.total), c.total);
            if let Some((name, Some(f))) = job {
                text.push_str(&format!(" · {} {:.0}%", tl!(name), f * 100.0));
            }
            ui.label(text);
            cancel = ui.small_button(tl!("Cancel")).clicked();
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    } else if let Some((name, done)) = job {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(match done {
                Some(f) => format!("{} {:.0}%", tl!(name), f * 100.0),
                None => tl!(name).to_string(),
            });
            cancel = ui.small_button(tl!("Cancel")).clicked();
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    if cancel {
        crate::analysispane::cancel_job(app);
        app.ui.rslab.chain = None;
        say(app, false, tl!("cancelled").to_string());
    }
    ui.separator();
    egui::ScrollArea::vertical().id_salt("rslab_step").auto_shrink([false, true]).show(ui, |ui| {
        match app.ui.rslab.step {
            0 => data_step(app, ui),
            1 => enhance_step(app, ui),
            2 => classify_step(app, ui),
            3 => change_step(app, ui),
            4 => crate::leelab::pane(app, ui),
            6 => crate::rsapps::pane(app, ui),
            _ => map_step(app, ui),
        }
        ui.add_space(6.0);
        for (ok, line) in &app.ui.rslab.log {
            ui.label(egui::RichText::new(format!("{} {line}", if *ok { "✔" } else { "✖" })).color(if *ok { t.text_dim } else { t.red }));
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(tl!("Data: Copernicus Sentinel-1/2 and DEM (ESA), Landsat (USGS/NASA), ESA WorldCover, Esri | Impact Observatory land cover, JRC Global Surface Water, via Microsoft Planetary Computer; administrative boundaries 2024. After the LEE RS Lab plugin, Geoinformatics and Research Lab, RUPP."))
                .small()
                .color(t.text_dim),
        );
    });
}

/// Whether the lab is making something (a run of steps, or a workflow in the background).
pub(crate) fn busy(app: &RustGisApp) -> bool {
    app.ui.rslab.chain.is_some() || crate::analysispane::background_job(app).is_some()
}

/// The study area's box.
pub(crate) fn area_bbox(app: &RustGisApp) -> Result<[f64; 4], String> {
    area(app).map(|a| a.bbox)
}

/// The steps that make an image of `ds` from `chosen` over the study area (clouds masked, the
/// median of several dates, clipped to the area's shape), named for a script: its name and the
/// steps.
pub(crate) fn composite_steps(
    app: &RustGisApp,
    ds: Dataset,
    chosen: &[Scene],
    cell: f64,
    median: bool,
) -> Result<(String, Vec<Step>), String> {
    let image = fresh(app, &format!("lee_{}", ds.short().replace('-', "")));
    let steps = composite_steps_named(app, ds, chosen, cell, median, &image)?;
    Ok((image, steps))
}

/// [`composite_steps`] making the image `image`.
pub(crate) fn composite_steps_named(
    app: &RustGisApp,
    ds: Dataset,
    chosen: &[Scene],
    cell: f64,
    median: bool,
    image: &str,
) -> Result<Vec<Step>, String> {
    composite_steps_extra(app, ds, chosen, cell, median, image, None)
}

/// [`composite_steps_named`] for `extra`'s bands of the scenes, on the same grid as their image.
pub(crate) fn composite_steps_extra(
    app: &RustGisApp,
    ds: Dataset,
    chosen: &[Scene],
    cell: f64,
    median: bool,
    image: &str,
    extra: Option<Extra>,
) -> Result<Vec<Step>, String> {
    let a = area(app)?;
    let st = &app.ui.rslab;
    let (w, h, _) = grid(a.bbox, cell.max(ds.cell()));
    let items: Vec<Item> = chosen.iter().flat_map(Scene::parts).collect();
    let image = image.to_string();
    let clip_layer = if a.shape.is_some() { String::new() } else { st.area_layer.clone() };
    let clip = st.clip && (a.shape.is_some() || st.area_kind == 2);
    let mut steps = image_steps_with(
        app,
        ds,
        &items,
        &a,
        &image,
        (w, h),
        ds.optical(),
        median && chosen.len() > 1,
        clip.then_some(clip_layer.as_str()),
        extra,
    );
    let classes = ds.classes();
    if !classes.is_empty() {
        steps.extend(class_steps(&image, classes));
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A download that failed is tried once more; failing again, the run stops and says why
    /// (it never waits on for a layer that won't come).
    #[test]
    fn a_failed_download_is_tried_again_once_then_the_run_stops() {
        let mut app = RustGisApp::with_sample();
        let point = json!({"type": "Feature", "properties": {}, "geometry": {"type": "Point", "coordinates": [104.9, 11.5]}});
        let text = json!({"type": "FeatureCollection", "features": [point]}).to_string();
        let add = makes("layer.addDataText", json!({"fileName": "x.geojson", "text": text, "name": "piece"}), "piece");
        let chain = |retried: Vec<String>| Chain {
            place: None,
            title: "t".into(),
            steps: Default::default(),
            waiting: Some((add.clone(), 0)),
            done: 0,
            total: 1,
            finished: "done".into(),
            retried,
        };
        app.ui.rslab.chain = Some(chain(Vec::new()));
        app.ui.failed_adds.push(("piece".into(), "network error".into()));
        drive(&mut app);
        assert!(app.ui.rslab.log.iter().any(|l| l.1.contains("trying it again")), "{:?}", app.ui.rslab.log);
        assert!(app.session.map().layer_by_name("piece").is_some(), "the step ran again");
        app.run("layer.remove", json!({"layer": ["piece"]})).unwrap();
        app.ui.rslab.chain = Some(chain(vec!["piece".into()]));
        app.ui.failed_adds.push(("piece".into(), "network error".into()));
        drive(&mut app);
        assert!(app.ui.rslab.chain.is_none());
        assert!(app.ui.rslab.log.last().is_some_and(|l| !l.0 && l.1.contains("network error")), "{:?}", app.ui.rslab.log);
    }

    /// A mosaic takes, item by item, those that cover new ground (a date's other tiles over
    /// ground already covered wait as fill for clouds), until the area is covered.
    #[test]
    fn a_mosaic_takes_the_tiles_that_add_ground() {
        let sq = |x0: f64, x1: f64| vec![[x0, 0.0], [x1, 0.0], [x1, 1.0], [x0, 1.0], [x0, 0.0]];
        let scene = |date: &str, ids: &[&str], fps: Vec<Vec<[f64; 2]>>, owners: Vec<usize>| Scene {
            date: date.into(),
            items: ids.iter().map(|s| s.to_string()).collect(),
            cloud: 0.0,
            scale: 1.0,
            offset: 0.0,
            footprints: fps,
            cover: 0.0,
            boxes: Vec::new(),
            owners,
        };
        // Four quarters of the box: the first date has the west one, the next the same again and the
        // second quarter, the last the third and fourth.
        let a = scene("d1", &["a"], vec![sq(0.0, 0.25)], vec![0]);
        let b = scene("d2", &["b1", "b2"], vec![sq(0.0, 0.25), sq(0.25, 0.5)], vec![0, 1]);
        let c = scene("d3", &["c1", "c2"], vec![sq(0.5, 0.75), sq(0.75, 1.0)], vec![0, 1]);
        let points = area_points([0.0, 0.0, 1.0, 1.0], None, 16);
        let (items, core, dates, cover) = fill_items(&[&a, &b, &c], &points);
        assert_eq!(core, 4);
        let ids: Vec<&str> = items.iter().map(|i| i.0.as_str()).collect();
        assert_eq!(ids, ["a", "b2", "c1", "c2", "b1"]);
        assert_eq!(dates, ["d1", "d2", "d3"]);
        assert!(cover > 99.9, "{cover}");
        // Short of the whole area: said by its share.
        let (_, _, _, part) = fill_items(&[&a, &b], &points);
        assert!((part - 50.0).abs() < 0.1, "{part}");
    }

    /// Each item is read over its part of the area only, snapped to the area's grid; one that
    /// misses it is not read, and one with no box known covers it all.
    #[test]
    fn items_are_read_over_their_part_of_the_area() {
        let bbox = [100.0, 10.0, 104.0, 12.0];
        // 4 × 2 cells of 1°: an item over the east half and a little more.
        let (b, w, h) = window(bbox, (4, 2), Some([101.5, 9.0, 105.0, 11.2])).unwrap();
        assert_eq!((b, w, h), ([101.0, 10.0, 104.0, 12.0], 3, 2));
        let (b, w, h) = window(bbox, (4, 2), Some([102.2, 10.2, 102.8, 10.8])).unwrap();
        assert_eq!((b, w, h), ([102.0, 10.0, 103.0, 11.0], 1, 1));
        assert!(window(bbox, (4, 2), Some([90.0, 0.0, 95.0, 5.0])).is_none());
        assert_eq!(window(bbox, (4, 2), None), Some((bbox, 4, 2)));
        // A window over PIECE_SIDE is read in even pieces that tile it exactly.
        let p = pieces(([100.0, 10.0, 103.0, 12.0], 3000, 2000));
        assert_eq!(p.len(), 6);
        assert!(p.iter().all(|(_, w, h)| *w <= PIECE_SIDE && *h <= PIECE_SIDE));
        assert_eq!(p.iter().map(|(_, w, h)| u64::from(*w) * u64::from(*h)).sum::<u64>(), 6_000_000);
        assert_eq!((p[0].0, p[0].1, p[0].2), ([100.0, 11.0, 101.0, 12.0], 1000, 1000));
        assert_eq!(pieces(([0.0, 0.0, 1.0, 1.0], 500, 300)).len(), 1);
        // As many items are read as fit three grids' cells: thirteen one-cell tiles all do, and
        // an item off the area costs nothing; a fourth whole grid doesn't.
        let it = |b: Option<[f64; 4]>| (String::new(), 1.0, 0.0, b);
        let cell = it(Some([100.0, 10.0, 101.0, 11.0]));
        let mut items = vec![cell.clone(); 13];
        items.insert(3, it(Some([90.0, 0.0, 95.0, 5.0])));
        assert_eq!(items_read(&items, bbox, (4, 2)), 14);
        assert_eq!(items_read(&[it(None), it(None), it(None), it(None)], bbox, (4, 2)), 3);
    }

    /// What made the class map is kept with the project, and an older project's is told from
    /// the map's name, so K-means shows its own step done and not the supervised ones.
    #[test]
    fn the_method_that_made_the_class_map_is_kept() {
        let st = State { class_map: "S2_kmeans6".into(), class_map_from: "clusters".into(), ..State::default() };
        assert_eq!(restored(Some(&saved(&st))).class_map_from, "clusters");
        for (name, from) in
            [("S2_isodata8_labelled", "clusters"), ("S2_randomForest", "supervised"), ("S2_landcover", "supervised"), ("WorldCover", "")]
        {
            let mut v = saved(&State::default());
            v["classMap"] = serde_json::json!(name);
            v.as_object_mut().map(|m| m.remove("classMapFrom"));
            assert_eq!(restored(Some(&v)).class_map_from, from, "{name}");
        }
    }

    /// A date whose tiles cover only half the area is ranked after one that covers it all, and
    /// a new image goes above filled polygons but below the study area's outline.
    /// A land cover download keeps its product's own colours (ESA's Tree cover dark green,
    /// Cropland pink; Esri's Crops orange), set after Unique Values, which would replace them.
    #[test]
    fn land_cover_downloads_take_their_official_colours() {
        let wc = class_steps("WC", WORLDCOVER);
        assert_eq!((wc[0].command.as_str(), wc[1].command.as_str()), ("raster.symbology", "raster.classNames"));
        assert_eq!(wc[1].params["colors"]["10"], "#006400");
        assert_eq!(wc[1].params["colors"]["40"], "#F096FF");
        assert_eq!(wc[1].params["colors"].as_object().map(|m| m.len()), Some(WORLDCOVER.len()));
        let esri = class_steps("LC", ESRI_LULC);
        assert_eq!(esri[1].params["colors"]["5"], "#E49635");
        assert_eq!(esri[1].params["colors"]["2"], "#397D49");
        // Applied: the layer draws them.
        let mut app = RustGisApp::with_sample();
        use rustgis_engine::data::raster::{ColorHint, Crs, GeoTransform, Raster};
        let gt = GeoTransform { origin_x: 0.0, origin_y: 1.0, pixel_width: 0.5, pixel_height: -0.5 };
        let r = Raster::new("wc", 2, 1, vec![vec![10.0, 40.0]], gt, Crs::LonLat, None, ColorHint::Gray, "UInt8").unwrap();
        app.session.map_mut().add_raster("WC", rustgis_engine::map::RasterLayer::from_path(r, "wc.tif"));
        for st in &wc {
            app.run(&st.command, st.params.clone()).unwrap();
        }
        let l = app.session.map().layer_by_name("WC").unwrap();
        let classes = l.raster.as_ref().unwrap().legend_classes(false).unwrap();
        assert_eq!(classes.len(), 2, "{classes:?}");
        let rustgis_engine::map::raster::RasterRenderer::UniqueValues { values, .. } = &l.raster.as_ref().unwrap().style.renderer else {
            panic!("unique values")
        };
        assert!(values.iter().any(|(v, c)| *v == 10.0 && c.0[..3] == [0x00, 0x64, 0x00]), "{values:?}");
    }

    #[test]
    fn dates_are_ranked_by_cover_and_images_placed_under_the_outline() {
        let sq = |x0: f64, x1: f64| vec![[x0, 0.0], [x1, 0.0], [x1, 1.0], [x0, 1.0], [x0, 0.0]];
        let scene = |date: &str, cloud: f64, fps: Vec<Vec<[f64; 2]>>| Scene {
            date: date.into(),
            items: vec![date.into()],
            cloud,
            scale: 1.0,
            offset: 0.0,
            footprints: fps,
            cover: 100.0,
            boxes: Vec::new(),
            owners: Vec::new(),
        };
        let a = Area { bbox: [0.0, 0.0, 1.0, 1.0], short: "x".into(), place: String::new(), shape: None };
        let mut s = vec![scene("2026-03-15", 0.0, vec![sq(-1.0, 0.5)]), scene("2026-03-30", 2.3, vec![sq(-1.0, 0.5), sq(0.5, 2.0)])];
        rank_by_cover(&mut s, &a, true);
        assert_eq!(s[0].date, "2026-03-30", "the date that covers all of it first");
        assert!((s[1].cover - 50.0).abs() < 1.0, "{}", s[1].cover);
        // Inside a shape (a triangle over the left half), half-covered dates count only that shape.
        let tri =
            json!({"type": "Feature", "geometry": {"type": "Polygon", "coordinates": [[[0.0, 0.0], [0.5, 0.0], [0.0, 1.0], [0.0, 0.0]]]}});
        let fp = sq(-1.0, 0.5);
        assert!(coverage(a.bbox, Some(&tri), &[fp.as_slice()]) > 99.0);

        use rustgis_engine::{Project, Session};
        let mut app = RustGisApp::new(Session::new(Project::default()));
        let add = |app: &mut RustGisApp, name: &str| {
            let fc = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {}, "geometry": {"type": "Polygon", "coordinates": [[[104.0, 11.0], [105.0, 11.0], [105.0, 12.0], [104.0, 11.0]]]}}]});
            app.run("layer.addDataText", json!({"fileName": format!("{name}.geojson"), "text": fc.to_string(), "name": name})).unwrap();
        };
        add(&mut app, "image");
        add(&mut app, "AOI_x");
        add(&mut app, "Study area");
        // No province chosen (the lab's settings not kept, as in an older recovery copy): the
        // study area the lab put on the map.
        app.ui.rslab.area_kind = 0;
        app.ui.rslab.province.clear();
        assert_eq!(area_bbox(&app).ok(), Some([104.0, 11.0, 105.0, 12.0]));
        app.ui.rslab.area_outline = "Study area".into();
        place_image(&mut app, "image");
        let names: Vec<String> = app.session.map().layers.iter().map(|l| l.name.clone()).collect();
        let at = |n: &str| names.iter().position(|x| x == n).unwrap();
        assert!(at("Study area") < at("image") && at("image") < at("AOI_x"), "{names:?}");
    }

    /// The lab's settings go into the project when it is saved, come back when it opens, and a
    /// new project starts the lab afresh.
    #[test]
    fn lab_settings_travel_with_the_project() {
        use rustgis_engine::{Project, Session};
        let mut app = RustGisApp::new(Session::new(Project::default()));
        let st = &mut app.ui.rslab;
        st.province = "Kampong Cham".into();
        st.district = "Batheay".into();
        st.start = "2026-01-01".into();
        st.end = "2026-05-30".into();
        st.image = "S2_2026-03-15_Batheay".into();
        st.method = "sam";
        st.step = 2;
        st.scenes = vec![Scene {
            date: "2026-03-15".into(),
            items: vec!["a".into()],
            cloud: 0.0,
            scale: 1.0,
            offset: 0.0,
            footprints: vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]],
            cover: 100.0,
            boxes: Vec::new(),
            owners: Vec::new(),
        }];
        st.picked = Some(0);
        st.results = vec![("crossTab", json!({"changedHectares": 3.5}))];
        let before = saved(&app.ui.rslab);
        let back = restored(Some(&before));
        assert_eq!(saved(&back), before, "what is saved comes back as it was");
        assert_eq!((back.method, back.step, back.picked), ("sam", 2, Some(0)));

        let dir = std::env::temp_dir().join(format!("khgis-lab-project-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lab.kgis");
        app.run("project.saveAs", json!({"path": path.to_string_lossy()})).unwrap();
        assert!(app.session.project.tool_settings.contains_key(TOOL_KEY));
        app.run("project.new", json!({})).unwrap();
        assert!(app.ui.rslab.province.is_empty() && app.ui.rslab.image.is_empty() && app.ui.rslab.step == 0, "a new project starts afresh");
        app.run("project.open", json!({"path": path.to_string_lossy()})).unwrap();
        assert_eq!(app.ui.rslab.province, "Kampong Cham");
        assert_eq!(app.ui.rslab.image, "S2_2026-03-15_Batheay");
        assert_eq!(app.ui.rslab.scenes.len(), 1);
        assert_eq!(result(&app, "crossTab").and_then(|v| v["changedHectares"].as_f64()), Some(3.5));
        // Junk in the file keeps the starting values.
        let odd = restored(Some(&json!({"method": "nonsense", "step": 99, "picked": 5, "cloud": "x"})));
        assert_eq!((odd.method, odd.step, odd.picked, odd.cloud), ("randomForest", 6, None, 30.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Sankey of a real change matrix draws (thin classes, many small flows) without a
    /// panic, and band presets are found by band name, also in a multi-season stack.
    #[test]
    fn sankey_draws_and_presets_find_bands_by_name() {
        let c = ["Water", "Trees", "Flooded vegetation", "Crops", "Built area", "Bare ground", "Rangeland"];
        let mut rows = Vec::new();
        for (i, a) in c.iter().enumerate() {
            for (j, b) in c.iter().enumerate() {
                let ha = if i == j { 500.0 * (i + 1) as f64 } else { ((i * 7 + j * 3) % 5) as f64 * 0.4 };
                rows.push((a.to_string(), b.to_string(), ha));
            }
        }
        let mut out = egui::Context::default().run_ui(Default::default(), |ui| sankey(ui, &rows));
        out.textures_delta.clear();
        assert_eq!(cover_colour("Flooded vegetation", 0), cover_colour("Herbaceous wetland", 5));
        assert_ne!(cover_colour("Water", 0), cover_colour("Trees", 0));
        let names: Vec<String> = BANDS.iter().map(|b| (*b).to_string()).collect();
        assert_eq!(band_number(&names, "", "NIR"), Some(4));
        let stack: Vec<String> =
            ["dry1", "wet"].iter().flat_map(|g| BANDS.iter().map(move |b| format!("{g}_{b}"))).chain(["wet_NDVI".to_string()]).collect();
        assert_eq!(band_groups(&stack), vec!["dry1".to_string(), "wet".to_string()]);
        assert_eq!(band_number(&stack, "wet", "Red"), Some(9));
        let unnamed: Vec<String> = (1..=7).map(|i| format!("img_{i}")).collect();
        assert_eq!(band_number(&unnamed, "", "SWIR1"), Some(5));
    }

    #[test]
    fn search_asks_for_clear_scenes_of_the_area() {
        let u = search_url(Dataset::Landsat89, [104.8, 11.5, 105.0, 11.7], "2025-01-01", "2025-03-31", 20.0);
        assert!(u.starts_with(STAC), "{u}");
        assert!(u.contains("collections=landsat-c2-l2&bbox=104.80000,11.50000,105.00000,11.70000"), "{u}");
        assert!(u.contains("datetime=2025-01-01T00:00:00Z/2025-03-31T23:59:59Z"), "{u}");
        assert!(u.contains("filter=eo:cloud_cover%3C20%20AND%20platform%20IN%20(%27landsat-8%27,%27landsat-9%27)"), "{u}");
        assert!(u.ends_with("sortby=%2Beo:cloud_cover"), "{u}");
        let dem = search_url(Dataset::Dem, [104.8, 11.5, 105.0, 11.7], "", "", 20.0);
        assert!(!dem.contains("datetime") && !dem.contains("filter"), "{dem}");
    }

    #[test]
    fn items_are_grouped_by_date_clearest_first() {
        let fc = json!({"features": [
            {"id": "a1", "properties": {"datetime": "2025-02-28T03:17:21Z", "eo:cloud_cover": 2.0, "s2:processing_baseline": "05.11"}},
            {"id": "a2", "properties": {"datetime": "2025-02-28T03:17:21Z", "eo:cloud_cover": 4.0, "s2:processing_baseline": "05.11"}},
            {"id": "b1", "properties": {"datetime": "2021-02-08T03:19:31Z", "eo:cloud_cover": 1.0, "s2:processing_baseline": "02.12"}},
        ]});
        let s = scenes(Dataset::Sentinel2, fc.to_string().as_bytes()).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].date.as_str(), s[0].offset), ("2021-02-08", 0.0));
        assert_eq!((s[1].items.len(), s[1].cloud, s[1].offset), (2, 3.0, -0.1));
        assert!(scenes(Dataset::Sentinel2, br#"{"description": "bad"}"#).is_err());
        let wc = json!({"features": [{"id": "ESA_WorldCover_10m_2021_v200_N09E102", "properties": {}}, {"id": "ESA_WorldCover_10m_2020_v100_N09E102", "properties": {}}]});
        let s = scenes(Dataset::WorldCover, wc.to_string().as_bytes()).unwrap();
        assert_eq!(s.iter().map(|s| s.date.as_str()).collect::<Vec<_>>(), ["2021", "2020"]);
    }

    #[test]
    fn images_fit_the_area_and_the_limit() {
        let (w, h, cell) = grid([104.85, 11.52, 104.95, 11.62], 10.0);
        assert!((1080..1100).contains(&w) && (1100..1120).contains(&h) && cell == 10.0, "{w} {h} {cell}");
        let (w, h, cell) = grid([102.0, 11.0, 104.0, 13.0], 10.0);
        assert!(w <= MAX_SIDE && h == MAX_SIDE && cell > 80.0, "{w} {h} {cell}");
        let u = image_url(Dataset::Sentinel2, "S2C_X", [104.85, 11.52, 104.95, 11.62], w, h, true);
        assert!(u.contains("/104.850000,11.520000,104.950000,11.620000/"), "{u}");
        assert!(u.contains("&assets=B02&assets=B03&assets=B04&assets=B08&assets=B11&assets=B12&assets=SCL"), "{u}");
        assert!(image_url(Dataset::Landsat89, "L", [0.0, 0.0, 1.0, 1.0], 9, 9, true).contains("&assets=qa_pixel"));
        // More bands of the same item: the red edge with its scene classes, the thermal band.
        let re = image_url_with(Dataset::Sentinel2, "S2", [0.0, 0.0, 1.0, 1.0], 9, 9, true, Some(Extra::RedEdge));
        assert!(re.contains("&assets=B05&assets=B06&assets=B07&assets=SCL") && !re.contains("B04"), "{re}");
        let lst = image_url_with(Dataset::Landsat47, "L", [0.0, 0.0, 1.0, 1.0], 9, 9, false, Some(Extra::Thermal));
        assert!(lst.contains("&assets=lwir&") && !lst.contains("qa_pixel"), "{lst}");
    }

    #[test]
    fn cambodia_3d_takes_at_most_four_km() {
        let u = cambodia3d_url([104.0, 11.0, 106.0, 13.0]);
        let b: Vec<f64> = u.split("aoi=").nth(1).unwrap().split(',').map(|v| v.parse().unwrap()).collect();
        assert!((b[3] - b[1]) * 111.32 <= 4.01 && (b[2] - b[0]) * 111.32 * 12f64.to_radians().cos() <= 4.01, "{u}");
        assert!(((b[0] + b[2]) / 2.0 - 105.0).abs() < 1e-4);
    }

    #[test]
    fn communes_are_bundled_with_khmer_names() {
        let c = crate::khdata::communes("Kandal", "Kien Svay");
        assert!(c.len() >= 5, "{}", c.len());
        assert!(c.iter().all(|c| !c.1.is_empty() && !c.2.is_empty()));
    }

    #[test]
    fn titles_follow_the_place_and_year() {
        assert_eq!(auto_title("Kandal", "2025", true, false), "Land use and land cover map of Kandal, 2025");
        assert_eq!(auto_title("ខេត្តកណ្ដាល", "2025", true, true), "ផែនទីការប្រើប្រាស់ដី និងគម្របដី ខេត្តកណ្ដាល ឆ្នាំ២០២៥");
        assert_eq!(auto_title("", "view", false, false), "Satellite image map");
    }
}
