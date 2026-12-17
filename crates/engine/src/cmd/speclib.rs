//! KHGIS: the spectral signature library. A spectral signature is how a kind of surface (water,
//! forest, rice, soil, …) looks to a satellite: its reflectance in each band from blue to
//! shortwave infrared, its radar backscatter (C-band VV and VH, L-band HH and HV), and — over a
//! year — how these change: rice is flooded, then green, then harvested; evergreen forest stays
//! green; deciduous forest browns in the dry season. The library keeps signatures by name, with a
//! colour and a Level 1 class (Forest, Agriculture, Water, …) over their Level 2 one, and an image
//! is classified with them with no training polygons: each pixel takes the class whose signature
//! it is most like, at Level 2, at Level 1, or both.
//!
//! A signature holds **features**, each a number:
//! - **bands**: optical reflectance (`red`), on a date or in a season (`m03:red`, `wet:nir`);
//! - **radar**: backscatter in decibels, C-band `vv` and `vh` (Sentinel-1) and L-band `hh` and
//!   `hv` (ALOS-2 PALSAR, NISAR), linear power and PALSAR's digital numbers read as decibels;
//! - **indices** of each period, from its bands: the optical ones of the GEE LULC Toolkit (NDVI,
//!   GNDVI, EVI, EVI2, SAVI, MSAVI, OSAVI, ARVI, VARI, GCVI, NDWI, MNDWI, NDMI, AWEI, WRI, NDBI,
//!   UI, IBI, BSI, NBR, the tasselled cap's brightness, greenness and wetness, the red-edge NDRE1,
//!   NDRE2 and CIre) and the radar ones (VH/VV and HV/HH ratios in dB, the dual-pol RVI of both
//!   bands, and the L-band RFDI), or read from bands so named;
//! - **temporal metrics** of an index or a radar band over a year's periods: maximum, minimum,
//!   mean, amplitude, standard deviation, and the 20th and 80th percentiles from 5 periods up
//!   (`months:ndvi_max`, `seasons:vh_amp`), from months, from seasons (RS Lab's multi-season
//!   stack: `dry1` Dec–Feb, `dry2` Mar–May, `wet` Jun–Oct) or from other dates, each family apart;
//! - **other** values a band can hold: elevation, slope, land surface temperature, and the 64
//!   axes of Google's Satellite Embedding (`A00` … `A63`).
//!
//! Bands are read by name: `Red`, `B04`, `nir08`, `VV dB`, `HV` for one date; `dry1_Red`,
//! `wet_NDVI`, `2026-03-15_B04`, `VH_2025-08`, `NDVI_Mar` for a time series (any date in a month
//! counts as that month, of any year, so a signature from one year fits the next; several dates
//! in one month are averaged; monthly values give the seasons too); `blue_p20`, `NDVI_stdDev`
//! for a stack of temporal metrics such as the GEE LULC Toolkit's.
//!
//! Classes are compared by spectral angle (the shape of the spectrum, for bands alone) or by
//! standardized distance: each feature's difference in units of its spread within a class, as
//! the training pixels a signature was saved from give it, else a typical spread for its kind
//! (0.03 of reflectance, 1.5 dB of backscatter, …), so radar decibels and reflectance count
//! alike. A confidence layer says how much nearer the best class was than the next; and the
//! classes found can train a random forest on the most certain pixels, which then classifies
//! the whole image from every feature.
//!
//! The starters are typical values for Cambodia's lowlands, written to begin with, not
//! measured: reflectance in six bands, C- and L-band backscatter for one date, and a year of
//! monthly NDVI (and Sentinel-1 VH for rice, water and forest) for the land covers that differ by
//! season. Signatures saved from an image's own training polygons or pixels fit it far better,
//! and are kept for the next image.
//!
//! On the desktop the saved signatures are a file in KHGIS's data folder; in the browser, which
//! has no folder, they last until the page closes (export them as CSV to keep them).

use std::collections::HashMap;
use std::sync::Mutex;

use rustgis_analysis::rasterops::{self, NODATA};
use rustgis_analysis::rslab;
use rustgis_data::raster::Raster;
use serde_json::{Value, json};

use super::imagery::{name, raster, raster_name};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Session};

const VERSION: u64 = 1;
/// The most signatures saved.
const MOST: usize = 200;
/// The fewest features an image and a signature must share to be compared.
const FEWEST: usize = 3;
/// The most confident pixels a class gives the random forest.
const REFINE_PER_CLASS: usize = 1500;

/// The optical bands, by what they measure, in order of wavelength: the key, a label and the
/// range of central wavelengths (nm) taken as it.
pub(crate) const BANDS: [(&str, &str, f64, f64); 11] = [
    ("coastal", "Coastal", 400.0, 455.0),
    ("blue", "Blue", 455.0, 520.0),
    ("green", "Green", 520.0, 600.0),
    ("red", "Red", 620.0, 690.0),
    ("rededge1", "Red edge 1", 690.0, 720.0),
    ("rededge2", "Red edge 2", 720.0, 760.0),
    ("rededge3", "Red edge 3", 760.0, 800.0),
    ("nir", "NIR", 800.0, 900.0),
    ("swir1", "SWIR1", 1500.0, 1750.0),
    ("swir2", "SWIR2", 2000.0, 2400.0),
    ("tir", "Thermal", 8000.0, 14000.0),
];

/// The radar bands, in decibels: C-band (Sentinel-1) and L-band (ALOS-2 PALSAR, NISAR).
pub(crate) const RADAR: [(&str, &str); 4] = [("vv", "VV (C-band)"), ("vh", "VH (C-band)"), ("hh", "HH (L-band)"), ("hv", "HV (L-band)")];

/// Other values a band can hold, with a label and their typical spread within a class.
const OTHER: [(&str, &str, f64); 3] = [("elevation", "Elevation", 20.0), ("slope", "Slope", 3.0), ("lst", "LST", 2.0)];

/// The indices worked out from a period's bands: key, label, the bands it needs, its typical
/// spread within a class, and whether it is compared by default.
pub(crate) const INDICES: [(&str, &str, &[&str], f64, bool); 33] = [
    ("ndvi", "NDVI", &["nir", "red"], 0.08, true),
    ("gndvi", "GNDVI", &["nir", "green"], 0.08, false),
    ("evi", "EVI", &["nir", "red", "blue"], 0.08, false),
    ("evi2", "EVI2", &["nir", "red"], 0.08, false),
    ("savi", "SAVI", &["nir", "red"], 0.06, false),
    ("msavi", "MSAVI", &["nir", "red"], 0.06, false),
    ("osavi", "OSAVI", &["nir", "red"], 0.06, false),
    ("arvi", "ARVI", &["nir", "red", "blue"], 0.08, false),
    ("vari", "VARI", &["green", "red", "blue"], 0.08, false),
    ("gcvi", "GCVI", &["nir", "green"], 0.5, false),
    ("ndwi", "NDWI", &["green", "nir"], 0.08, true),
    ("mndwi", "MNDWI", &["green", "swir1"], 0.08, true),
    ("ndmi", "NDMI", &["nir", "swir1"], 0.08, true),
    ("awei_nsh", "AWEI_NSH", &["green", "swir1", "nir", "swir2"], 0.15, false),
    ("awei_sh", "AWEI_SH", &["blue", "green", "nir", "swir1", "swir2"], 0.15, false),
    ("wri", "WRI", &["green", "red", "nir", "swir1"], 0.2, false),
    ("ndbi", "NDBI", &["swir1", "nir"], 0.08, true),
    ("ui", "UI", &["swir2", "nir"], 0.08, false),
    ("ibi", "IBI", &["swir1", "nir", "red", "green"], 0.08, false),
    ("bsi", "BSI", &["swir1", "red", "nir", "blue"], 0.06, true),
    ("nbr", "NBR", &["nir", "swir2"], 0.08, true),
    ("tcb", "TCB", &["blue", "green", "red", "nir", "swir1", "swir2"], 0.04, false),
    ("tcg", "TCG", &["blue", "green", "red", "nir", "swir1", "swir2"], 0.04, false),
    ("tcw", "TCW", &["blue", "green", "red", "nir", "swir1", "swir2"], 0.04, false),
    ("ndre1", "NDRE1", &["nir", "rededge1"], 0.06, false),
    ("ndre2", "NDRE2", &["nir", "rededge2"], 0.06, false),
    ("cire", "CIre", &["nir", "rededge1"], 0.4, false),
    // Radar: the ratios in decibels; RVI and RFDI from linear power.
    ("vh_vv", "VH/VV", &["vh", "vv"], 1.5, true),
    ("rvi", "RVI (C-band)", &["vh", "vv"], 0.1, true),
    ("hv_hh", "HV/HH", &["hv", "hh"], 1.5, true),
    ("rvi_l", "RVI (L-band)", &["hv", "hh"], 0.1, false),
    ("rfdi", "RFDI", &["hh", "hv"], 0.08, true),
    ("ndpi", "NDPI", &["vv", "vh"], 0.08, false),
];

/// The temporal metrics through a year's periods (the percentiles from 5 periods up).
pub(crate) const STATS: [(&str, &str); 7] = [
    ("max", "maximum"),
    ("min", "minimum"),
    ("mean", "mean"),
    ("amp", "amplitude"),
    ("std", "std. dev."),
    ("p20", "20th percentile"),
    ("p80", "80th percentile"),
];

/// RS Lab's seasons (its multi-season stack) and their months.
const SEASONS: [(&str, &[u32]); 3] = [("dry1", &[12, 1, 2]), ("dry2", &[3, 4, 5]), ("wet", &[6, 7, 8, 9, 10])];

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// Level 1 classes and their colours (as RS Lab's LULC level 1 scheme).
pub(crate) const LEVEL1: [(&str, &str); 8] = [
    ("Forest", "#1a7431"),
    ("Agriculture", "#f2d43d"),
    ("Grassland / shrubland", "#a3d977"),
    ("Wetland", "#3fa7a3"),
    ("Water", "#2b7cb5"),
    ("Built-up", "#d7191c"),
    ("Barren", "#b08a5a"),
    ("Other", "#9e9e9e"),
];

/// The starter signatures of one date: name, Level 1 class, colour, reflectance in blue, green,
/// red, NIR, SWIR1, SWIR2, and backscatter (dB) in VV, VH (C-band), HH, HV (L-band). Typical
/// values for Cambodia's lowlands, to begin with; replace them with the image's own.
#[rustfmt::skip]
const STARTERS: [(&str, &str, &str, [f64; 6], [f64; 4]); 12] = [
    ("Water", "Water", "#2b83ba", [0.060, 0.060, 0.040, 0.025, 0.012, 0.008], [-20.0, -27.0, -22.0, -30.0]),
    ("Turbid water", "Water", "#7fb8d8", [0.080, 0.110, 0.120, 0.075, 0.030, 0.020], [-19.0, -26.0, -21.0, -29.0]),
    ("Forest", "Forest", "#1a7f3c", [0.025, 0.050, 0.028, 0.300, 0.140, 0.060], [-7.0, -12.5, -7.0, -12.0]),
    ("Deciduous forest", "Forest", "#7a9a3a", [0.030, 0.055, 0.040, 0.280, 0.180, 0.090], [-8.0, -14.0, -8.0, -13.5]),
    ("Tree plantation (rubber, cashew)", "Agriculture", "#4e7d2a", [0.030, 0.060, 0.040, 0.320, 0.170, 0.080], [-7.5, -13.0, -8.0, -13.0]),
    ("Rice (green)", "Agriculture", "#b5e24f", [0.040, 0.080, 0.050, 0.380, 0.200, 0.100], [-9.0, -15.0, -6.0, -16.0]),
    ("Flooded paddy", "Agriculture", "#59c3c3", [0.060, 0.080, 0.070, 0.120, 0.070, 0.040], [-16.0, -24.0, -14.0, -24.0]),
    ("Shrub / grassland", "Grassland / shrubland", "#9bd06b", [0.050, 0.080, 0.080, 0.280, 0.250, 0.150], [-10.0, -16.0, -10.0, -17.0]),
    ("Bare soil", "Barren", "#c2a079", [0.090, 0.130, 0.170, 0.240, 0.320, 0.260], [-11.0, -18.0, -12.0, -22.0]),
    ("Built-up", "Built-up", "#d7191c", [0.120, 0.130, 0.140, 0.200, 0.220, 0.190], [-3.0, -11.0, 0.0, -10.0]),
    ("Sand", "Barren", "#f1dc8f", [0.180, 0.220, 0.260, 0.300, 0.350, 0.280], [-17.0, -25.0, -18.0, -27.0]),
    ("Cloud", "Other", "#e8e8e8", [0.450, 0.450, 0.460, 0.500, 0.380, 0.280], [f64::NAN, f64::NAN, f64::NAN, f64::NAN]),
];

/// The starters' year: monthly NDVI, January to December, typical of Cambodia's lowlands (rice
/// transplanted in the flooded fields of July, green by September, harvested in November; the
/// dry-season rice of the Tonle Sap and the irrigated fields green in February). A name that is
/// a one-date starter's too adds the year to it.
#[rustfmt::skip]
const PHENOLOGY: [(&str, &str, &str, [f64; 12]); 12] = [
    ("Water", "Water", "#2b83ba", [-0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15]),
    ("Turbid water", "Water", "#7fb8d8", [-0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05]),
    ("Forest", "Forest", "#1a7f3c", [0.80, 0.78, 0.76, 0.75, 0.77, 0.80, 0.82, 0.83, 0.83, 0.83, 0.82, 0.81]),
    ("Deciduous forest", "Forest", "#7a9a3a", [0.55, 0.45, 0.38, 0.40, 0.55, 0.70, 0.75, 0.78, 0.78, 0.76, 0.70, 0.62]),
    ("Tree plantation (rubber, cashew)", "Agriculture", "#4e7d2a", [0.70, 0.55, 0.50, 0.60, 0.72, 0.78, 0.80, 0.80, 0.80, 0.80, 0.78, 0.75]),
    ("Shrub / grassland", "Grassland / shrubland", "#9bd06b", [0.40, 0.35, 0.32, 0.33, 0.42, 0.55, 0.62, 0.65, 0.65, 0.62, 0.55, 0.45]),
    ("Built-up", "Built-up", "#d7191c", [0.14, 0.13, 0.12, 0.12, 0.14, 0.16, 0.17, 0.18, 0.18, 0.17, 0.16, 0.15]),
    ("Wet-season rice", "Agriculture", "#f2e35b", [0.30, 0.25, 0.22, 0.20, 0.22, 0.22, 0.25, 0.45, 0.68, 0.75, 0.60, 0.38]),
    ("Dry-season rice", "Agriculture", "#f4a259", [0.60, 0.75, 0.60, 0.30, 0.22, 0.20, 0.15, 0.05, 0.05, 0.10, 0.20, 0.35]),
    ("Double-crop rice", "Agriculture", "#e07a1f", [0.60, 0.75, 0.65, 0.35, 0.25, 0.30, 0.30, 0.50, 0.70, 0.72, 0.45, 0.30]),
    ("Upland crop (cassava)", "Agriculture", "#c9b458", [0.35, 0.30, 0.25, 0.25, 0.35, 0.50, 0.62, 0.68, 0.70, 0.68, 0.55, 0.45]),
    ("Seasonally flooded", "Wetland", "#3fa7a3", [0.45, 0.40, 0.35, 0.35, 0.40, 0.45, 0.30, 0.10, 0.00, 0.05, 0.25, 0.40]),
];

/// Monthly Sentinel-1 VH backscatter (dB), January to December: rice falls dark when its field
/// is flooded for transplanting and brightens as it grows.
#[rustfmt::skip]
const VH_YEAR: [(&str, [f64; 12]); 7] = [
    ("Water", [-27.0, -27.0, -27.0, -27.0, -27.0, -27.0, -27.0, -27.0, -27.0, -27.0, -27.0, -27.0]),
    ("Forest", [-12.5, -12.6, -12.8, -12.8, -12.6, -12.4, -12.3, -12.2, -12.2, -12.3, -12.4, -12.5]),
    ("Built-up", [-11.0, -11.0, -11.0, -11.0, -11.0, -11.0, -11.0, -11.0, -11.0, -11.0, -11.0, -11.0]),
    ("Wet-season rice", [-17.0, -18.0, -18.0, -18.0, -18.0, -19.0, -23.0, -18.0, -15.0, -14.0, -16.0, -17.0]),
    ("Dry-season rice", [-15.0, -14.0, -16.0, -18.0, -19.0, -20.0, -22.0, -25.0, -25.0, -24.0, -22.0, -20.0]),
    ("Double-crop rice", [-15.0, -14.0, -17.0, -21.0, -18.0, -17.0, -22.0, -17.0, -15.0, -14.0, -17.0, -21.0]),
    ("Seasonally flooded", [-16.0, -16.5, -17.0, -17.0, -17.0, -18.0, -22.0, -26.0, -27.0, -26.0, -22.0, -18.0]),
];

pub fn commands() -> Vec<C> {
    vec![
        C::new("raster.signatureLibrary", "Spectral Signature Library", "Analyze › Image Classification", library)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r##"{"action"?: "list" (the default)|"save"|"delete"|"reset"|"export"|"import"|"features", "signatures"?: (save) [{"name", "color"?: "#rrggbb", "group"?: Level 1 class, "values": [n, …], "bands": [band names, as the image's]} …] or [{"name", "group"?, "values": {"feature": n, …}, "spread"?: {"feature": n, …} (each feature's spread within the class)} …] or {"name": {"feature": n, …}} (features: "red", "vh", "m03:red", "wet:ndvi", "months:ndvi_max", …), "layer"?: (save) raster: its bands read (names, wavelengths, reflectance × 10,000, radar in dB or linear), and with "training" and "classField" each training class's mean features and their spread, or with "points" theirs; (features) the image whose features are listed, "training"?: polygon layer, "classField"?: its class field, "points"?: (save) [[lon, lat], …] on layer: their mean saved as "name", "name"?: (save with points; delete) a signature's name, "group"?: (save) the Level 1 class (Forest, Agriculture, Grassland / shrubland, Wetland, Water, Built-up, Barren, Other or any), "source"?: (save) where it came from, "csv"?: (import) text, as export writes it} → the signatures (starter and saved: name, colour, Level 1 class, source, starter, their features as kept and with the indices, seasons and metrics they give), the features' labels, the indices (and which are compared by default), the Level 1 classes and where the library is kept; export: "csv"; features: the image's periods and how many band, radar, index, metric and other features it gives"##),
        // Runs here: a pass over the image (two with refine).
        C::new("raster.classifyLibrary", "Classify with Signature Library", "Analyze › Image Classification", classify)
            .inputs(|input, p| super::Inputs::named(input.map(), [raster_name(p)?]))
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster (bands named, or with wavelengths: Blue, Red, B04, nir08, VV dB, HV …; a time series by period: dry1_Red, wet_NDVI, 2026-03-15_B04, VH_2025-08, NDVI_Mar …), "classes"?: [signature names] (default every one the image's features fit), "features"?: ["bands"|"radar"|"indices"|"metrics"|"other"] (what is compared: optical reflectance, radar backscatter, indices, temporal metrics, other values (elevation, slope, LST, embeddings); default bands and radar for one date, radar, indices and metrics for a time series of 3 periods or more), "indices"?: [index keys] (default ndvi, ndwi, mndwi, ndmi, ndbi, bsi, nbr, vh_vv, rvi, hv_hh, rfdi), "method"?: "sam" (spectral angle: brightness doesn't matter)|"minDistance" (standardized distance) (default sam for optical bands alone, else minDistance), "maxAngle"?: degrees (sam: pixels further from every signature are left unclassified; default 0, none), "maxDistance"?: n (minDistance, in spreads: the same; 3 is usual), "level"?: 2 (the default: each signature a class)|1 (the signatures' Level 1 classes)|"both" (two maps), "confidence"?: bool (a layer of how much nearer the best class was than the next, 0–100), "refine"?: bool (a random forest trained on the most certain pixels of each class, from every feature, classifies the image again), "name"?: output} → a class map named and coloured by the signatures (and its Level 1 map, its confidence), each class's pixels and percent, the features compared, the method, the scale the reflectance was read at, the training accuracy when refined, and the signatures left out"#),
    ]
}

// --------------------------------------------------------------------------- features

/// What a feature is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Optical reflectance.
    Band,
    /// Radar backscatter, in dB.
    Radar,
    Index,
    Metric,
    /// Elevation, slope, LST, embeddings and bands of unknown meaning.
    Other,
}

impl Kind {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Kind::Band => "bands",
            Kind::Radar => "radar",
            Kind::Index => "indices",
            Kind::Metric => "metrics",
            Kind::Other => "other",
        }
    }

    fn from_word(w: &str) -> Option<Kind> {
        [Kind::Band, Kind::Radar, Kind::Index, Kind::Metric, Kind::Other].into_iter().find(|k| k.word() == w)
    }
}

/// A feature's key: its period ("" for one date; `m03`, `dry1`, a date; `months`, `seasons` or
/// `periods` for a metric) and what it measures (`red`, `vh`, `ndvi`, `ndvi_max`).
fn key(period: &str, measure: &str) -> String {
    if period.is_empty() { measure.to_string() } else { format!("{period}:{measure}") }
}

fn split_key(k: &str) -> (&str, &str) {
    k.split_once(':').unwrap_or(("", k))
}

fn is_embedding(m: &str) -> bool {
    m.len() == 3 && m.starts_with('a') && m[1..].chars().all(|c| c.is_ascii_digit())
}

/// The kind of a measure (not counting metrics).
fn base_kind(m: &str) -> Kind {
    if BANDS.iter().any(|b| b.0 == m) {
        Kind::Band
    } else if RADAR.iter().any(|b| b.0 == m) {
        Kind::Radar
    } else if INDICES.iter().any(|i| i.0 == m) {
        Kind::Index
    } else {
        Kind::Other
    }
}

fn known_measure(m: &str) -> bool {
    BANDS.iter().any(|b| b.0 == m)
        || RADAR.iter().any(|b| b.0 == m)
        || INDICES.iter().any(|i| i.0 == m)
        || OTHER.iter().any(|o| o.0 == m)
        || is_embedding(m)
}

/// A metric's measure and statistic, when `m` is one.
fn metric_parts(m: &str) -> Option<(&str, &str)> {
    m.rsplit_once('_').filter(|(b, s)| known_measure(b) && STATS.iter().any(|x| x.0 == *s))
}

pub(crate) fn kind_of(measure: &str) -> Kind {
    if metric_parts(measure).is_some() { Kind::Metric } else { base_kind(measure) }
}

/// A feature's typical spread within a class, the unit its differences are counted in.
fn spread_of(k: &str) -> f64 {
    let m = split_key(k).1;
    let base = metric_parts(m).map_or(m, |(b, _)| b);
    match base_kind(base) {
        Kind::Band => 0.03,
        Kind::Radar => 1.5,
        Kind::Index => INDICES.iter().find(|i| i.0 == base).map_or(0.08, |i| i.3),
        _ => OTHER.iter().find(|o| o.0 == base).map_or(if is_embedding(base) { 0.05 } else { 1.0 }, |o| o.2),
    }
}

/// What a band measures (a key of [`BANDS`]), from its central wavelength in nanometres.
pub(crate) fn band_by_wavelength(nm: f64) -> Option<&'static str> {
    BANDS.iter().find(|b| nm >= b.2 && nm < b.3).map(|b| b.0)
}

/// What a band measures, from its name: the words (`Red`, `NIR`, `SWIR 1`, `red edge 2`),
/// Sentinel-2's two-digit band codes (`B04`, `B8A`), earth-search's asset names (`nir08`,
/// `swir16`), radar polarisations (`VV`, `HV`), elevation, slope, LST and Satellite Embedding
/// axes (`A00`). A bare `B4` or `SR_B4` names a different band in each Landsat, so it isn't
/// guessed.
pub(crate) fn band_by_name(name: &str) -> Option<&'static str> {
    let n: String = name.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let n = n.strip_prefix("sr").filter(|r| !r.starts_with('b')).unwrap_or(&n).to_string();
    Some(match n.as_str() {
        "coastal" | "coastalaerosol" | "aerosol" | "b01" => "coastal",
        "blue" | "b02" => "blue",
        "green" | "b03" => "green",
        "red" | "b04" => "red",
        "rededge1" | "rededge" | "re1" | "b05" => "rededge1",
        "rededge2" | "re2" | "b06" => "rededge2",
        "rededge3" | "re3" | "b07" => "rededge3",
        "nir" | "nir08" | "nir1" | "nearinfrared" | "b08" | "b8a" | "nirnarrow" | "narrownir" => "nir",
        "swir1" | "swir16" | "swir" | "b11" | "shortwaveinfrared1" => "swir1",
        "swir2" | "swir22" | "b12" | "shortwaveinfrared2" => "swir2",
        "thermal" | "tir" | "lwir" | "lwir11" => "tir",
        "vv" => "vv",
        "vh" => "vh",
        "hh" => "hh",
        "hv" => "hv",
        "elevation" | "dem" | "height" | "nasadem" | "srtm" => "elevation",
        "slope" => "slope",
        "lst" | "lstk" | "lstkelvin" => "lst",
        _ => {
            if n.len() == 3 && n.starts_with('a') && n[1..].chars().all(|c| c.is_ascii_digit()) {
                return EMBEDDING.iter().find(|e| **e == n).copied();
            }
            return None;
        }
    })
}

/// Satellite Embedding axes as static strings.
const EMBEDDING: [&str; 64] = [
    "a00", "a01", "a02", "a03", "a04", "a05", "a06", "a07", "a08", "a09", "a10", "a11", "a12", "a13", "a14", "a15", "a16", "a17", "a18",
    "a19", "a20", "a21", "a22", "a23", "a24", "a25", "a26", "a27", "a28", "a29", "a30", "a31", "a32", "a33", "a34", "a35", "a36", "a37",
    "a38", "a39", "a40", "a41", "a42", "a43", "a44", "a45", "a46", "a47", "a48", "a49", "a50", "a51", "a52", "a53", "a54", "a55", "a56",
    "a57", "a58", "a59", "a60", "a61", "a62", "a63",
];

fn index_by_name(name: &str) -> Option<&'static str> {
    let n = name.trim().to_ascii_lowercase();
    INDICES.iter().find(|i| i.0 == n).map(|i| i.0)
}

/// Words in band names that say nothing of what or when (units, sensors).
const NOISE: [&str; 14] = ["db", "linear", "lin", "gamma0", "sigma0", "s1", "s2", "c", "l", "alos", "palsar", "palsar2", "nisar", "band"];

/// A statistic's key from its name (`stdDev`, `median` aside).
fn stat_by_name(t: &str) -> Option<&'static str> {
    let t = t.to_ascii_lowercase();
    match t.as_str() {
        "stddev" | "stdev" | "sd" => Some("std"),
        "amplitude" => Some("amp"),
        "minimum" => Some("min"),
        "maximum" => Some("max"),
        _ => STATS.iter().find(|s| s.0 == t).map(|s| s.0),
    }
}

/// A period as a key: a month as `m01` … `m12` (from `2026-03-15`, `2026-03`, `20260315`,
/// `202603`, `Mar` or `March`), RS Lab's seasons as they are, anything else in lower case.
pub(crate) fn period_key(p: &str) -> String {
    let t = p.trim().to_ascii_lowercase();
    if t.is_empty() || SEASONS.iter().any(|s| s.0 == t) || ["months", "seasons", "periods"].contains(&t.as_str()) {
        return t;
    }
    let month = |m: u32| (1..=12).contains(&m).then(|| format!("m{m:02}"));
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    let dashed: Vec<&str> = t.split(['-', '/', '.']).collect();
    let by_date = if dashed.len() >= 2 && dashed[0].len() == 4 && dashed[0].chars().all(|c| c.is_ascii_digit()) {
        dashed[1].parse::<u32>().ok().and_then(month)
    } else if (digits.len() == 8 || digits.len() == 6) && digits.len() == t.len() && digits.starts_with(['1', '2']) {
        digits.get(4..6).and_then(|m| m.parse::<u32>().ok()).and_then(month)
    } else {
        None
    };
    if let Some(m) = by_date {
        return m;
    }
    const FULL: [&str; 12] =
        ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    if let Some(i) =
        MONTHS.iter().position(|m| *m == t).or_else(|| FULL.iter().position(|m| *m == t)).or_else(|| (t == "sept").then_some(8))
    {
        return format!("m{:02}", i + 1);
    }
    t
}

/// A band's (or a column's) name as a feature key: what it measures, by name (or `wavelength`),
/// and the period the rest of the name gives. `dry1_Red` is `dry1:red`, `NDVI_2026-03` is
/// `m03:ndvi`, `VV dB` is `vv`, `blue_p20` is `periods:blue_p20`; `wet:ndvi` and
/// `months:ndvi_max` are themselves; a name that says nothing it knows is itself, in lower case.
pub(crate) fn feature_key(name: &str, wavelength: Option<f64>) -> String {
    let n = name.trim();
    if let Some((p, m)) = n.split_once(':') {
        return key(&period_key(p), &m.trim().to_ascii_lowercase());
    }
    let tokens: Vec<&str> = n.split(['_', ' ']).filter(|t| !t.is_empty()).collect();
    let mut measure: Option<&str> = None;
    let mut stat: Option<&str> = None;
    let mut rest: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        // Two-token names: "vh_vv", "awei_nsh", "rvi_l", "SWIR 1", "red edge 1".
        let pair = tokens.get(i + 1).map(|u| format!("{t}_{u}"));
        let as_pair = if measure.is_none() { pair.as_deref().and_then(|p| index_by_name(p).or_else(|| band_by_name(p))) } else { None };
        if let Some(m) = as_pair {
            measure = Some(m);
            i += 2;
            continue;
        }
        let as_measure = if measure.is_none() { index_by_name(t).or_else(|| band_by_name(t)) } else { None };
        if let Some(m) = as_measure {
            measure = Some(m);
        } else if let (None, Some(s)) = (stat, stat_by_name(t)) {
            stat = Some(s);
        } else if !NOISE.contains(&t.to_ascii_lowercase().as_str()) {
            rest.push(t);
        }
        i += 1;
    }
    let period = period_key(&rest.join("_"));
    match (measure, stat) {
        (Some(m), Some(s)) => key(if period.is_empty() { "periods" } else { &period }, &format!("{m}_{s}")),
        (Some(m), None) => key(&period, m),
        _ => match wavelength.and_then(band_by_wavelength) {
            Some(b) => b.to_string(),
            None => n.to_ascii_lowercase(),
        },
    }
}

/// An index's value from its bands' (in the order [`INDICES`] gives them; radar in dB).
fn index_value(idx: &str, v: &[f64]) -> f64 {
    let g = |i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    let nd = |a: f64, b: f64| if a + b == 0.0 { f64::NAN } else { (a - b) / (a + b) };
    let lin = |db: f64| 10f64.powf(db / 10.0);
    let ratio = |a: f64, b: f64| if b == 0.0 { f64::NAN } else { a / b };
    match idx {
        "ndvi" | "gndvi" | "ndwi" | "mndwi" | "ndmi" | "ndbi" | "ui" | "nbr" | "ndre1" | "ndre2" => nd(g(0), g(1)),
        "evi" => {
            let (n, r, b) = (g(0), g(1), g(2));
            2.5 * ratio(n - r, n + 6.0 * r - 7.5 * b + 1.0)
        }
        "evi2" => 2.5 * ratio(g(0) - g(1), g(0) + 2.4 * g(1) + 1.0),
        "savi" => 1.5 * (g(0) - g(1)) / (g(0) + g(1) + 0.5),
        "msavi" => {
            let n = g(0);
            let d = (2.0 * n + 1.0).powi(2) - 8.0 * (n - g(1));
            if d < 0.0 { f64::NAN } else { (2.0 * n + 1.0 - d.sqrt()) / 2.0 }
        }
        "osavi" => ratio(g(0) - g(1), g(0) + g(1) + 0.16),
        "arvi" => {
            let rb = 2.0 * g(1) - g(2);
            nd(g(0), rb)
        }
        "vari" => ratio(g(0) - g(1), g(0) + g(1) - g(2)),
        "gcvi" | "cire" => ratio(g(0), g(1)) - 1.0,
        "awei_nsh" => 4.0 * (g(0) - g(1)) - (0.25 * g(2) + 2.75 * g(3)),
        "awei_sh" => g(0) + 2.5 * g(1) - 1.5 * (g(2) + g(3)) - 0.25 * g(4),
        "wri" => ratio(g(0) + g(1), g(2) + g(3)),
        "ibi" => {
            let (s, n, r, gr) = (g(0), g(1), g(2), g(3));
            let built = ratio(2.0 * s, s + n);
            let other = ratio(n, n + r) + ratio(gr, gr + s);
            nd(built, other)
        }
        "bsi" => nd(g(0) + g(1), g(2) + g(3)),
        // The tasselled cap of Landsat 8 OLI reflectance (Baig et al. 2014), Sentinel-2's alike.
        "tcb" => 0.3029 * g(0) + 0.2786 * g(1) + 0.4733 * g(2) + 0.5599 * g(3) + 0.508 * g(4) + 0.1872 * g(5),
        "tcg" => -0.2941 * g(0) - 0.243 * g(1) - 0.5424 * g(2) + 0.7276 * g(3) + 0.0713 * g(4) - 0.1608 * g(5),
        "tcw" => 0.1511 * g(0) + 0.1973 * g(1) + 0.3283 * g(2) + 0.3407 * g(3) - 0.7117 * g(4) - 0.4559 * g(5),
        "vh_vv" | "hv_hh" => g(0) - g(1),
        "rvi" | "rvi_l" => {
            let (x, co) = (lin(g(0)), lin(g(1)));
            ratio(4.0 * x, co + x)
        }
        "rfdi" => nd(lin(g(0)), lin(g(1))),
        "ndpi" => nd(lin(g(0)), lin(g(1))),
        _ => f64::NAN,
    }
}

/// How a feature is worked out from those before it.
#[derive(Clone, Debug)]
enum Op {
    /// The mean of these inputs (an image's bands, a signature's values).
    Input(Vec<usize>),
    Index(&'static str, Vec<usize>),
    Mean(Vec<usize>),
    Stat(&'static str, Vec<usize>),
}

/// The features a set of inputs gives, each with the way it is worked out.
#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    pub(crate) keys: Vec<String>,
    ops: Vec<Op>,
}

fn family(p: &str) -> &'static str {
    if p.len() == 3 && p.starts_with('m') && p[1..].chars().all(|c| c.is_ascii_digit()) {
        "months"
    } else if SEASONS.iter().any(|s| s.0 == p) {
        "seasons"
    } else {
        "periods"
    }
}

impl Plan {
    /// From the inputs' keys (several inputs of one key are averaged): them, each period's
    /// `indices` its bands give, the seasons its months give, and the temporal metrics of each
    /// index and radar band over months, over seasons and over other periods, where there are 3
    /// or more.
    pub(crate) fn new(inputs: &[String], indices: &[&str]) -> Plan {
        let mut plan = Plan::default();
        for (i, k) in inputs.iter().enumerate() {
            match plan.find(k) {
                Some(f) => {
                    if let Some(Op::Input(v)) = plan.ops.get_mut(f) {
                        v.push(i);
                    }
                }
                None => plan.push(k.clone(), Op::Input(vec![i])),
            }
        }
        let wanted: Vec<&(&str, &str, &[&str], f64, bool)> = INDICES.iter().filter(|i| indices.contains(&i.0)).collect();
        // Each period's indices, from its bands.
        for p in plan.periods() {
            for (idx, _, needs, ..) in &wanted {
                let k = key(&p, idx);
                if plan.find(&k).is_some() {
                    continue;
                }
                let Some(b) = needs.iter().map(|n| plan.find(&key(&p, n))).collect::<Option<Vec<usize>>>() else { continue };
                plan.push(k, Op::Index(idx, b));
            }
        }
        // The seasons the months give: each measure's mean over the season's months.
        for (season, months) in SEASONS {
            let mut measures: Vec<String> = Vec::new();
            for k in &plan.keys {
                let (p, m) = split_key(k);
                let month = p.strip_prefix('m').filter(|_| family(p) == "months").and_then(|x| x.parse::<u32>().ok());
                if month.is_some_and(|mo| months.contains(&mo)) && kind_of(m) != Kind::Metric && !measures.iter().any(|x| x == m) {
                    measures.push(m.to_string());
                }
            }
            for m in measures {
                if plan.find(&key(season, &m)).is_some() {
                    continue;
                }
                let of: Vec<usize> = months.iter().filter_map(|mo| plan.find(&key(&format!("m{mo:02}"), &m))).collect();
                plan.push(key(season, &m), Op::Mean(of));
            }
        }
        // The temporal metrics of each index and radar band, a family of periods at a time.
        let ps = plan.periods();
        let measures: Vec<&str> = wanted.iter().map(|i| i.0).chain(RADAR.iter().map(|r| r.0)).collect();
        for fam in ["months", "seasons", "periods"] {
            let in_fam: Vec<&String> = ps.iter().filter(|p| !p.is_empty() && family(p) == fam).collect();
            for m in &measures {
                let of: Vec<usize> = in_fam.iter().filter_map(|p| plan.find(&key(p, m))).collect();
                if of.len() < 3 {
                    continue;
                }
                for (stat, _) in STATS {
                    let k = key(fam, &format!("{m}_{stat}"));
                    if plan.find(&k).is_some() || (stat.starts_with('p') && of.len() < 5) {
                        continue;
                    }
                    plan.push(k, Op::Stat(stat, of.clone()));
                }
            }
        }
        plan
    }

    /// The periods of the features that aren't metrics, in order.
    fn periods(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for k in &self.keys {
            let (p, m) = split_key(k);
            if kind_of(m) != Kind::Metric && !out.iter().any(|x| x == p) {
                out.push(p.to_string());
            }
        }
        out
    }

    fn push(&mut self, k: String, op: Op) {
        self.keys.push(k);
        self.ops.push(op);
    }

    fn find(&self, k: &str) -> Option<usize> {
        self.keys.iter().position(|x| x == k)
    }

    /// Every feature, from the inputs' values (NaN where one has none).
    pub(crate) fn eval(&self, inputs: &[f64], out: &mut Vec<f64>) {
        fn mean(v: &[f64]) -> f64 {
            if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
        }
        fn finite(ix: &[usize], out: &[f64]) -> Vec<f64> {
            ix.iter().filter_map(|i| out.get(*i).copied()).filter(|v| v.is_finite()).collect()
        }
        out.clear();
        for op in &self.ops {
            let v = match op {
                Op::Input(ix) => mean(&finite(ix, inputs)),
                Op::Index(idx, ix) => {
                    let vals: Vec<f64> = ix.iter().map(|i| out.get(*i).copied().unwrap_or(f64::NAN)).collect();
                    index_value(idx, &vals)
                }
                Op::Mean(ix) => mean(&finite(ix, out)),
                Op::Stat(stat, ix) => {
                    let mut v = finite(ix, out);
                    v.sort_by(f64::total_cmp);
                    let pct = |q: f64| {
                        if v.is_empty() {
                            return f64::NAN;
                        }
                        let x = q * (v.len() - 1) as f64;
                        let (lo, hi) = (x.floor() as usize, x.ceil() as usize);
                        let (a, b) = (v.get(lo).copied().unwrap_or(f64::NAN), v.get(hi).copied().unwrap_or(f64::NAN));
                        a + (b - a) * (x - lo as f64)
                    };
                    match *stat {
                        "max" => v.last().copied().unwrap_or(f64::NAN),
                        "min" => v.first().copied().unwrap_or(f64::NAN),
                        "mean" => mean(&v),
                        "amp" => v.last().copied().unwrap_or(f64::NAN) - v.first().copied().unwrap_or(f64::NAN),
                        "p20" => pct(0.2),
                        "p80" => pct(0.8),
                        _ => {
                            let m = mean(&v);
                            mean(&v.iter().map(|x| (x - m).powi(2)).collect::<Vec<_>>()).sqrt()
                        }
                    }
                }
            };
            out.push(v);
        }
    }
}

fn measure_label(m: &str) -> String {
    if let Some(b) = BANDS.iter().find(|b| b.0 == m) {
        b.1.to_string()
    } else if let Some(r) = RADAR.iter().find(|b| b.0 == m) {
        r.1.to_string()
    } else if let Some(i) = INDICES.iter().find(|i| i.0 == m) {
        i.1.to_string()
    } else if let Some(o) = OTHER.iter().find(|o| o.0 == m) {
        o.1.to_string()
    } else if is_embedding(m) {
        m.to_ascii_uppercase()
    } else {
        m.to_string()
    }
}

/// A feature's label: `NDVI (Mar)`, `Red (wet)`, `VH (C-band) amplitude (months)`.
pub(crate) fn feature_label(k: &str) -> String {
    let (p, m) = split_key(k);
    let what = match metric_parts(m) {
        Some((b, s)) => format!("{} {}", measure_label(b), STATS.iter().find(|x| x.0 == s).map_or(s, |x| x.1)),
        None => measure_label(m),
    };
    let when = if family(p) == "months" {
        p[1..]
            .parse::<usize>()
            .ok()
            .and_then(|i| MONTHS.get(i.wrapping_sub(1)))
            .map(|m| m[..1].to_ascii_uppercase() + &m[1..])
            .unwrap_or_else(|| p.to_string())
    } else {
        p.to_string()
    };
    if when.is_empty() { what } else { format!("{what} ({when})") }
}

/// The indices compared by default.
fn default_indices() -> Vec<&'static str> {
    INDICES.iter().filter(|i| i.4).map(|i| i.0).collect()
}

fn all_indices() -> Vec<&'static str> {
    INDICES.iter().map(|i| i.0).collect()
}

// ---------------------------------------------------------------------------- signatures

/// A signature: its name, colour (#rrggbb), Level 1 class, where it came from, whether it is a
/// starter, its features as kept (by key), and their spread within the class where its training
/// pixels gave one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Signature {
    pub(crate) name: String,
    pub(crate) color: String,
    pub(crate) group: String,
    pub(crate) source: String,
    pub(crate) starter: bool,
    pub(crate) values: Vec<(String, f64)>,
    pub(crate) spread: Vec<(String, f64)>,
}

impl Signature {
    fn value(&self, k: &str) -> Option<f64> {
        self.values.iter().find(|(x, _)| x == k).map(|(_, v)| *v)
    }

    /// Its features: those kept, and the `indices`, seasons and metrics they give.
    pub(crate) fn features(&self, indices: &[&str]) -> HashMap<String, f64> {
        let keys: Vec<String> = self.values.iter().map(|(k, _)| k.clone()).collect();
        let vals: Vec<f64> = self.values.iter().map(|(_, v)| *v).collect();
        let plan = Plan::new(&keys, indices);
        let mut out = Vec::new();
        plan.eval(&vals, &mut out);
        plan.keys.into_iter().zip(out).filter(|(_, v)| v.is_finite()).collect()
    }

    fn to_json(&self, expanded: bool) -> Value {
        let map =
            |v: &[(String, f64)]| -> serde_json::Map<String, Value> { v.iter().map(|(k, x)| (k.clone(), json!(round(*x)))).collect() };
        let mut v = json!({"name": self.name, "color": self.color, "group": self.group, "source": self.source, "starter": self.starter, "values": map(&self.values)});
        if !self.spread.is_empty() {
            v["spread"] = Value::Object(map(&self.spread));
        }
        if expanded {
            let f: serde_json::Map<String, Value> = self.features(&all_indices()).into_iter().map(|(k, x)| (k, json!(round(x)))).collect();
            v["features"] = Value::Object(f);
        }
        v
    }
}

fn round(v: f64) -> f64 {
    (v * 1e5).round() / 1e5
}

fn starters() -> Vec<Signature> {
    let optical = ["blue", "green", "red", "nir", "swir1", "swir2"];
    let radar = ["vv", "vh", "hh", "hv"];
    let mut out: Vec<Signature> = STARTERS
        .iter()
        .map(|(n, g, c, o, r)| Signature {
            name: (*n).into(),
            color: (*c).into(),
            group: (*g).into(),
            source: "Starter (typical values)".into(),
            starter: true,
            values: optical
                .iter()
                .zip(o)
                .chain(radar.iter().zip(r))
                .filter(|(_, v)| v.is_finite())
                .map(|(k, v)| ((*k).to_string(), *v))
                .collect(),
            spread: Vec::new(),
        })
        .collect();
    let monthly = |measure: &str, year: &[f64; 12]| -> Vec<(String, f64)> {
        year.iter().enumerate().map(|(i, v)| (key(&format!("m{:02}", i + 1), measure), *v)).collect()
    };
    for (n, g, c, year) in PHENOLOGY {
        let months = monthly("ndvi", &year);
        match out.iter_mut().find(|s| s.name == n) {
            Some(s) => s.values.extend(months),
            None => out.push(Signature {
                name: n.into(),
                color: c.into(),
                group: g.into(),
                source: "Starter (typical values)".into(),
                starter: true,
                values: months,
                spread: Vec::new(),
            }),
        }
    }
    for (n, year) in VH_YEAR {
        if let Some(s) = out.iter_mut().find(|s| s.name == n) {
            s.values.extend(monthly("vh", &year));
        }
    }
    out
}

/// The Level 1 class a class of this name is taken to be in: a starter's of its name (or in
/// it), a Level 1 class of its name, else the name itself.
fn group_for(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    if let Some((g, _)) = LEVEL1.iter().find(|(g, _)| g.eq_ignore_ascii_case(&lower)) {
        return (*g).to_string();
    }
    let starters = starters();
    if let Some(s) = starters
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&lower))
        .or_else(|| starters.iter().find(|s| lower.contains(&s.name.to_ascii_lowercase())))
    {
        return s.group.clone();
    }
    let words: [(&str, &str); 12] = [
        ("rice", "Agriculture"),
        ("crop", "Agriculture"),
        ("paddy", "Agriculture"),
        ("plantation", "Agriculture"),
        ("forest", "Forest"),
        ("water", "Water"),
        ("river", "Water"),
        ("urban", "Built-up"),
        ("road", "Built-up"),
        ("grass", "Grassland / shrubland"),
        ("shrub", "Grassland / shrubland"),
        ("soil", "Barren"),
    ];
    words.iter().find(|(w, _)| lower.contains(w)).map_or_else(|| name.trim().to_string(), |(_, g)| (*g).to_string())
}

fn group_colour(group: &str, fallback: &str) -> String {
    LEVEL1.iter().find(|(g, _)| g.eq_ignore_ascii_case(group)).map_or(fallback.to_string(), |(_, c)| (*c).to_string())
}

// ------------------------------------------------------------------------------ images

/// How an image band is read.
#[derive(Clone, Copy, Debug)]
enum Read {
    Scale(f64),
    /// Linear power to dB.
    ToDb,
    /// ALOS PALSAR digital numbers to dB (20 log10 DN − 83).
    PalsarDn,
}

/// An image's inputs: each band's key, and how it is read: optical reflectance (1/10,000 for
/// bands mostly above 1.5, as Sentinel-2 L2A stores it), radar in dB (from linear power or
/// PALSAR's numbers where they aren't), indices (likewise scaled), other values as they are.
struct Inputs {
    keys: Vec<String>,
    reads: Vec<Read>,
    band_scale: f64,
}

impl Inputs {
    fn of(r: &Raster) -> Inputs {
        let keys: Vec<String> = r
            .bands
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let name = if b.name.trim().is_empty() { format!("b{}", i + 1) } else { b.name.clone() };
                feature_key(&name, b.wavelength)
            })
            .collect();
        let kinds: Vec<Kind> = keys.iter().map(|k| base_kind(split_key(k).1)).collect();
        let pick = |want: Kind| -> Vec<usize> { (0..keys.len()).filter(|i| kinds[*i] == want).collect() };
        let band_scale = if median(r, &pick(Kind::Band)).is_some_and(|m| m.abs() > 1.5) { 1e-4 } else { 1.0 };
        let index_scale = if median(r, &pick(Kind::Index)).is_some_and(|m| m.abs() > 1.5) { 1e-4 } else { 1.0 };
        let reads = (0..keys.len())
            .map(|i| match kinds[i] {
                Kind::Band => Read::Scale(band_scale),
                Kind::Index => Read::Scale(index_scale),
                Kind::Radar => match median(r, &[i]) {
                    Some(m) if m > 50.0 => Read::PalsarDn,
                    Some(m) if m > 0.0 => Read::ToDb,
                    _ => Read::Scale(1.0),
                },
                _ => Read::Scale(1.0),
            })
            .collect();
        Inputs { keys, reads, band_scale }
    }

    fn read(&self, b: usize, v: f64) -> f64 {
        match self.reads.get(b).copied().unwrap_or(Read::Scale(1.0)) {
            Read::Scale(s) => v * s,
            Read::ToDb => {
                if v > 0.0 {
                    10.0 * v.log10()
                } else {
                    f64::NAN
                }
            }
            Read::PalsarDn => {
                if v > 0.0 {
                    20.0 * v.log10() - 83.0
                } else {
                    f64::NAN
                }
            }
        }
    }

    fn pixel(&self, r: &Raster, i: usize, out: &mut [f64]) {
        for (b, (o, band)) in out.iter_mut().zip(&r.bands).enumerate() {
            let v = band.data.get(i).copied().unwrap_or(f32::NAN);
            *o = if r.is_valid(v) { self.read(b, f64::from(v)) } else { f64::NAN };
        }
    }

    /// Whether any band needed reading (radar not in dB).
    fn radar_converted(&self) -> bool {
        self.reads.iter().any(|r| !matches!(r, Read::Scale(_)))
    }

    /// What was assumed of the bands' units, in words: radar taken as linear power or PALSAR
    /// numbers, reflectance as stored × 10,000.
    fn conversions(&self, r: &Raster) -> Option<String> {
        let named = |want: fn(&Read) -> bool| -> Vec<String> {
            self.reads.iter().enumerate().filter(|(_, x)| want(x)).filter_map(|(b, _)| r.bands.get(b).map(|x| x.name.clone())).collect()
        };
        let mut said = Vec::new();
        let power = named(|x| matches!(x, Read::ToDb));
        if !power.is_empty() {
            said.push(format!("{} read as linear power and turned to dB", power.join(", ")));
        }
        let dn = named(|x| matches!(x, Read::PalsarDn));
        if !dn.is_empty() {
            said.push(format!("{} read as ALOS PALSAR numbers (dB = 20 log10 DN − 83)", dn.join(", ")));
        }
        if self.band_scale < 1.0 {
            said.push("reflectance read as stored × 10,000".to_string());
        }
        (!said.is_empty()).then(|| said.join("; "))
    }
}

/// The median of these bands' pixels (a sample of them).
fn median(r: &Raster, bands: &[usize]) -> Option<f32> {
    let mut seen: Vec<f32> = Vec::new();
    let n = r.width as usize * r.height as usize;
    let step = (n / 20_000).max(1);
    for b in bands {
        let Some(band) = r.bands.get(*b) else { continue };
        seen.extend(band.data.iter().step_by(step).copied().filter(|v| r.is_valid(*v)));
    }
    if seen.is_empty() {
        return None;
    }
    let mid = seen.len() / 2;
    let (_, m, _) = seen.select_nth_unstable_by(mid, f32::total_cmp);
    Some(*m)
}

/// The mean of each feature over these pixels (each a value a band of the image, as stored),
/// and its standard deviation.
fn mean_features(inputs: &Inputs, pixels: &[Vec<f64>]) -> (Vec<(String, f64)>, Vec<(String, f64)>) {
    let plan = Plan::new(&inputs.keys, &all_indices());
    let len = plan.keys.len();
    let (mut sum, mut sq, mut n) = (vec![0.0; len], vec![0.0; len], vec![0usize; len]);
    let mut out = Vec::new();
    for px in pixels {
        let read: Vec<f64> = px.iter().enumerate().map(|(b, v)| inputs.read(b, *v)).collect();
        plan.eval(&read, &mut out);
        for (k, v) in out.iter().enumerate() {
            if v.is_finite() {
                sum[k] += v;
                sq[k] += v * v;
                n[k] += 1;
            }
        }
    }
    let mut means = Vec::new();
    let mut spreads = Vec::new();
    for (k, key) in plan.keys.iter().enumerate() {
        if n[k] == 0 {
            continue;
        }
        let m = sum[k] / n[k] as f64;
        means.push((key.clone(), m));
        if n[k] >= 5 {
            spreads.push((key.clone(), (sq[k] / n[k] as f64 - m * m).max(0.0).sqrt()));
        }
    }
    (means, spreads)
}

// ---------------------------------------------------------------------------- the library

static IN_MEMORY: Mutex<Option<Value>> = Mutex::new(None);

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn file() -> Option<std::path::PathBuf> {
    rustgis_data::dirs::app_data_dir().map(|d| d.join("speclib").join("signatures.json"))
}

#[cfg(any(target_arch = "wasm32", test))]
fn file() -> Option<std::path::PathBuf> {
    None
}

/// The library kept in memory (in the browser, which has no file to keep it in), to be saved
/// elsewhere; `None` where it is a file.
pub fn snapshot() -> Option<Value> {
    if file().is_some() {
        return None;
    }
    IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The library kept elsewhere (see [`snapshot`]) taken back, where it lives in memory and nothing
/// is kept there yet. A library from a newer KHGIS is left for the next read to refuse.
pub fn restore(v: Value) {
    if file().is_some() || !v["signatures"].is_array() {
        return;
    }
    let mut kept = IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        *kept = Some(v);
    }
}

fn kept_at() -> String {
    match file() {
        Some(p) => p.display().to_string(),
        None => "in this page only (the browser keeps no file): export them as CSV to keep them".into(),
    }
}

fn read_saved() -> Result<Vec<Signature>, String> {
    let v = match file() {
        #[cfg(not(target_arch = "wasm32"))]
        Some(p) => match std::fs::read(&p) {
            Ok(b) => {
                serde_json::from_slice::<Value>(&b).map_err(|e| format!("the signature library ({}) can't be read: {e}", p.display()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("the signature library ({}) can't be read: {e}", p.display())),
        },
        #[cfg(target_arch = "wasm32")]
        Some(_) => return Ok(Vec::new()),
        None => match IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(v) => v,
            None => return Ok(Vec::new()),
        },
    };
    let version = v["version"].as_u64().unwrap_or(0);
    if version > VERSION {
        return Err(format!("the signature library was saved by a newer KHGIS (version {version}); this one reads version {VERSION}"));
    }
    Ok(v["signatures"].as_array().into_iter().flatten().filter_map(|s| parse_one(s, false)).collect())
}

fn write_saved(sigs: &[Signature]) -> Result<(), String> {
    let v = json!({"version": VERSION, "signatures": sigs.iter().map(|s| s.to_json(false)).collect::<Vec<_>>()});
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = file() {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("the signature library's folder can't be made: {e}"))?;
        }
        let tmp = p.with_extension("json.part");
        std::fs::write(&tmp, v.to_string()).map_err(|e| format!("the signature library can't be saved: {e}"))?;
        return std::fs::rename(&tmp, &p).map_err(|e| format!("the signature library can't be saved: {e}"));
    }
    *IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
    Ok(())
}

fn pairs(v: &Value) -> Vec<(String, f64)> {
    v.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((feature_key(k, None), v.as_f64().filter(|x| x.is_finite())?)))
        .filter(|(k, _)| !k.is_empty())
        .take(5000)
        .collect()
}

/// A signature as JSON: {"name", "color"?, "group"?, "source"?, "values": {"feature": value, …},
/// "spread"?: {…}}.
fn parse_one(s: &Value, starter: bool) -> Option<Signature> {
    let name: String = s["name"].as_str()?.trim().chars().take(60).collect();
    if name.is_empty() {
        return None;
    }
    let values = pairs(&s["values"]);
    if values.is_empty() {
        return None;
    }
    let group =
        s["group"].as_str().map(str::trim).filter(|g| !g.is_empty()).map_or_else(|| group_for(&name), |g| g.chars().take(60).collect());
    Some(Signature {
        color: s["color"].as_str().filter(|c| hex(c)).unwrap_or("#888888").to_string(),
        source: s["source"].as_str().unwrap_or("").chars().take(120).collect(),
        starter,
        values,
        spread: pairs(&s["spread"]),
        group,
        name,
    })
}

fn hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

/// Every signature: the saved ones, then the starters whose names none saved has.
pub(crate) fn all() -> Result<Vec<Signature>, String> {
    let mut out = read_saved()?;
    for s in starters() {
        if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&s.name)) {
            out.push(s);
        }
    }
    Ok(out)
}

/// Adds signatures, each replacing a saved one of its name.
fn keep(new: Vec<Signature>) -> Result<usize, String> {
    let mut saved = read_saved()?;
    let n = new.len();
    for s in new {
        saved.retain(|o| !o.name.eq_ignore_ascii_case(&s.name));
        saved.push(s);
    }
    if saved.len() > MOST {
        return Err(format!("the library keeps at most {MOST} signatures: delete some first"));
    }
    write_saved(&saved)?;
    Ok(n)
}

/// A colour for a new class: the starter's of its name, else one of a dozen in turn.
fn colour_for(name: &str, i: usize) -> String {
    const MORE: [&str; 12] = [
        "#e6194b", "#3cb44b", "#ffe119", "#4363d8", "#f58231", "#911eb4", "#46f0f0", "#f032e6", "#bcf60c", "#008080", "#9a6324", "#800000",
    ];
    let lower = name.to_ascii_lowercase();
    starters()
        .into_iter()
        .find(|s| s.name.eq_ignore_ascii_case(name) || lower.contains(&s.name.to_ascii_lowercase()))
        .map_or_else(|| MORE[i % MORE.len()].to_string(), |s| s.color)
}

fn library(s: &mut Session, p: &Value) -> CmdResult {
    let action = ps(p, "action").unwrap_or("list");
    let mut said: Option<String> = None;
    match action {
        "list" => {}
        "save" => {
            let source = ps(p, "source").map(str::to_string);
            let mut new = if ps(p, "training").is_some() {
                from_training(s, p, source)?
            } else if p.get("points").is_some() {
                vec![from_points(s, p, source)?]
            } else {
                given(s, p, source)?
            };
            if let Some(g) = ps(p, "group").map(str::trim).filter(|g| !g.is_empty()) {
                new.iter_mut().for_each(|s| s.group = g.chars().take(60).collect());
            }
            let n = keep(new)?;
            said = Some(format!("{n} signature{} saved", if n == 1 { "" } else { "s" }));
        }
        "delete" => {
            let n = ps(p, "name").ok_or("name is required")?;
            let mut saved = read_saved()?;
            let before = saved.len();
            saved.retain(|o| !o.name.eq_ignore_ascii_case(n.trim()));
            if saved.len() == before {
                return Err(if starters().iter().any(|o| o.name.eq_ignore_ascii_case(n.trim())) {
                    format!("'{n}' is a starter signature: it can't be deleted, but one saved by its name takes its place")
                } else {
                    format!("no saved signature '{n}'")
                });
            }
            write_saved(&saved)?;
        }
        "reset" => write_saved(&[])?,
        "export" => return Ok(json!({"csv": to_csv(&all()?)})),
        "import" => {
            let text = ps(p, "csv").ok_or("csv is required")?;
            let n = keep(from_csv(text)?)?;
            said = Some(format!("{n} signature{} imported", if n == 1 { "" } else { "s" }));
        }
        "features" => return image_features(s, p),
        o => return Err(format!("action is list, save, delete, reset, export, import or features, not '{o}'")),
    }
    let sigs = all()?;
    let listed: Vec<Value> = sigs.iter().map(|s| s.to_json(true)).collect();
    let mut labels = serde_json::Map::new();
    for sig in &listed {
        for k in sig["features"].as_object().into_iter().flatten().map(|(k, _)| k) {
            labels.entry(k.clone()).or_insert_with(|| json!(feature_label(k)));
        }
    }
    let mut v = json!({
        "signatures": listed,
        "labels": labels,
        "indices": INDICES.iter().map(|i| json!({"key": i.0, "label": i.1, "default": i.4, "radar": i.2.iter().any(|b| RADAR.iter().any(|r| r.0 == *b))})).collect::<Vec<_>>(),
        "level1": LEVEL1.iter().map(|(g, c)| json!({"name": g, "color": c})).collect::<Vec<_>>(),
        "kept": kept_at(),
    });
    if let Some(m) = said {
        v["message"] = json!(m);
    }
    Ok(v)
}

/// What an image gives: its periods, and how many features of each kind.
fn image_features(s: &Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    let inputs = Inputs::of(&r);
    let plan = Plan::new(&inputs.keys, &default_indices());
    let mut count: HashMap<&str, usize> = HashMap::new();
    for k in &plan.keys {
        *count.entry(kind_of(split_key(k).1).word()).or_default() += 1;
    }
    let unread: Vec<&String> =
        inputs.keys.iter().filter(|k| !known_measure(metric_parts(split_key(k).1).map_or(split_key(k).1, |m| m.0))).collect();
    let c = |w: &str| count.get(w).copied().unwrap_or(0);
    Ok(json!({
        "periods": plan.periods().into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>(),
        "bands": c("bands"), "radar": c("radar"), "indices": c("indices"), "metrics": c("metrics"), "other": c("other"),
        "default": default_kinds(&plan).iter().map(|k| k.word()).collect::<Vec<_>>(),
        "unread": unread,
    }))
}

/// For a time series (an image with metrics): radar, indices and metrics; else bands and radar,
/// or the other values when it has nothing else (an embedding).
fn default_kinds(plan: &Plan) -> Vec<Kind> {
    let has = |k: Kind| plan.keys.iter().any(|x| kind_of(split_key(x).1) == k);
    if has(Kind::Metric) {
        vec![Kind::Radar, Kind::Index, Kind::Metric]
    } else if has(Kind::Band) || has(Kind::Radar) {
        vec![Kind::Band, Kind::Radar]
    } else {
        vec![Kind::Other, Kind::Index]
    }
}

/// Signatures given as values: {"name": {"feature": v}} or [{"name", "color"?, "group"?,
/// "values", "bands"}], a list's bands named as `layer`'s (when given) or by their own names.
fn given(s: &Session, p: &Value, source: Option<String>) -> Result<Vec<Signature>, String> {
    let sigs = p.get("signatures").ok_or("signatures, training or points is required")?;
    let layer = if ps(p, "layer").is_some() { Some(raster(s, p)?) } else { None };
    let inputs = layer.as_ref().map(|r| Inputs::of(r));
    let mut out = Vec::new();
    let items: Vec<Value> = match sigs {
        Value::Object(m) => m.iter().map(|(k, v)| json!({"name": k, "values": v})).collect(),
        Value::Array(a) => a.clone(),
        _ => return Err("signatures is a list or an object".into()),
    };
    for (i, it) in items.iter().enumerate().take(MOST + 1) {
        let name = it["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("each signature needs a name")?;
        let values: Vec<(String, f64)> = match &it["values"] {
            Value::Object(_) => pairs(&it["values"]),
            Value::Array(a) => {
                let names: Vec<String> =
                    it["bands"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
                match &inputs {
                    Some(inp) if names.is_empty() => {
                        if inp.keys.len() != a.len() {
                            return Err(format!("'{name}' has {} values for {} bands", a.len(), inp.keys.len()));
                        }
                        a.iter()
                            .enumerate()
                            .filter_map(|(b, v)| Some((inp.keys[b].clone(), inp.read(b, v.as_f64()?))))
                            .filter(|(_, v)| v.is_finite())
                            .collect()
                    }
                    _ => {
                        if names.len() != a.len() {
                            return Err(format!("'{name}' has {} values for {} bands", a.len(), names.len()));
                        }
                        let band = inputs.as_ref().map_or(1.0, |x| x.band_scale);
                        names
                            .iter()
                            .zip(a)
                            .filter_map(|(n, v)| {
                                let k = feature_key(n, None);
                                let s = if base_kind(split_key(&k).1) == Kind::Band { band } else { 1.0 };
                                Some((k, v.as_f64().filter(|x| x.is_finite())? * s))
                            })
                            .collect()
                    }
                }
            }
            _ => return Err(format!("'{name}' has no values")),
        };
        if values.is_empty() {
            return Err(format!("'{name}' has no values"));
        }
        let color = it["color"].as_str().filter(|c| hex(c)).map_or_else(|| colour_for(name, i), str::to_string);
        let group = it["group"].as_str().map(str::trim).filter(|g| !g.is_empty()).map_or_else(|| group_for(name), str::to_string);
        out.push(Signature {
            name: name.chars().take(60).collect(),
            color,
            group,
            source: source.clone().unwrap_or_default(),
            starter: false,
            values,
            // Each feature's spread within the class, when given with the values by name.
            spread: if it["values"].is_object() { pairs(&it["spread"]) } else { Vec::new() },
        });
    }
    Ok(out)
}

/// Each training class's mean features and their spread.
fn from_training(s: &Session, p: &Value, source: Option<String>) -> Result<Vec<Signature>, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let bands: Vec<usize> = (0..r.band_count()).collect();
    let polygons = super::rslab::training_polygons(s, p)?;
    let samples = rslab::samples_from_polygons(&r, &bands, &polygons, 5_000)?;
    if samples.is_empty() {
        return Err("no pixel of the image is under the training polygons".into());
    }
    let inputs = Inputs::of(&r);
    let source = source.unwrap_or_else(|| format!("{} (training)", r.name));
    Ok(samples
        .iter()
        .enumerate()
        .filter(|(_, (_, px))| !px.is_empty())
        .map(|(i, (class, px))| {
            let (values, spread) = mean_features(&inputs, px);
            Signature {
                name: class.trim().chars().take(60).collect(),
                color: colour_for(class, i),
                group: group_for(class),
                source: source.clone(),
                starter: false,
                values,
                spread,
            }
        })
        .collect())
}

/// The mean features of the pixels at the points given.
fn from_points(s: &Session, p: &Value, source: Option<String>) -> Result<Signature, String> {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let name = ps(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or("name is required")?;
    let tr = r.transformer();
    let mut px: Vec<Vec<f64>> = Vec::new();
    for pt in p["points"].as_array().into_iter().flatten().take(10_000) {
        let (Some(lon), Some(lat)) = (pt[0].as_f64(), pt[1].as_f64()) else { continue };
        let Some(world) = tr.from_lonlat(rustgis_geom::Coord::new(lon, lat)) else { continue };
        let (c, row) = r.transform.to_pixel(world);
        let (c, row) = (c.floor(), row.floor());
        if !(c >= 0.0 && row >= 0.0 && c < f64::from(r.width) && row < f64::from(r.height)) {
            continue;
        }
        let i = row as usize * r.width as usize + c as usize;
        let vals: Vec<f64> =
            r.bands.iter().map(|b| b.data.get(i).copied().filter(|v| r.is_valid(*v)).map_or(f64::NAN, f64::from)).collect();
        if vals.iter().any(|v| v.is_finite()) {
            px.push(vals);
        }
    }
    if px.is_empty() {
        return Err("no point is on a pixel of the image with a value".into());
    }
    let inputs = Inputs::of(&r);
    let (values, spread) = mean_features(&inputs, &px);
    Ok(Signature {
        name: name.chars().take(60).collect(),
        color: ps(p, "color").filter(|c| hex(c)).map_or_else(|| colour_for(name, 0), str::to_string),
        group: group_for(name),
        source: source.unwrap_or_else(|| format!("{} ({} pixel{})", r.name, px.len(), if px.len() == 1 { "" } else { "s" })),
        starter: false,
        values,
        spread,
    })
}

// --------------------------------------------------------------------------------- CSV

/// The library as CSV: name, color, group (Level 1), source, then a column a feature (as kept);
/// spreads in columns of `±` and the feature.
pub(crate) fn to_csv(sigs: &[Signature]) -> String {
    let mut keys: Vec<String> = Vec::new();
    let mut spreads: Vec<String> = Vec::new();
    for s in sigs {
        for (k, _) in &s.values {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        for (k, _) in &s.spread {
            if !spreads.contains(k) {
                spreads.push(k.clone());
            }
        }
    }
    // Bands in order of wavelength first, then the rest as they came.
    keys.sort_by_key(|k| BANDS.iter().position(|b| b.0 == k).unwrap_or(BANDS.len()));
    let field = |t: &str| if t.contains([',', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() };
    let head: Vec<String> = keys.iter().map(|k| field(k)).chain(spreads.iter().map(|k| field(&format!("±{k}")))).collect();
    let mut out = format!("name,color,group,source,{}\n", head.join(","));
    for s in sigs {
        let spread = |k: &str| s.spread.iter().find(|(x, _)| x == k).map(|(_, v)| *v);
        let vals: Vec<String> = keys
            .iter()
            .map(|k| s.value(k).map_or_else(String::new, |v| round(v).to_string()))
            .chain(spreads.iter().map(|k| spread(k).map_or_else(String::new, |v| round(v).to_string())))
            .collect();
        out.push_str(&format!("{},{},{},{},{}\n", field(&s.name), s.color, field(&s.group), field(&s.source), vals.join(",")));
    }
    out
}

fn csv_row(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',' | ';' | '\t', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).collect()
}

/// Signatures from CSV: a header naming the columns (name, optional color, group and source,
/// then the features: `Blue`, `B04`, `VV`, `wet_NDVI`, `m03:ndvi`, …, and spreads as `±red`), a
/// row a signature. A row's optical band values above 1.5 are read as reflectance × 10,000.
pub(crate) fn from_csv(text: &str) -> Result<Vec<Signature>, String> {
    let mut lines = text.lines().map(|l| l.trim_start_matches('\u{feff}')).filter(|l| !l.trim().is_empty());
    let head = csv_row(lines.next().ok_or("the CSV is empty")?);
    let col = |n: &str| head.iter().position(|h| h.eq_ignore_ascii_case(n));
    let name_at = col("name").or_else(|| col("class")).ok_or("the CSV has no name column")?;
    let color_at = col("color").or_else(|| col("colour"));
    let group_at = col("group").or_else(|| col("level1")).or_else(|| col("level 1"));
    let source_at = col("source");
    let named = [Some(name_at), color_at, group_at, source_at];
    let columns: Vec<(usize, String, bool)> = head
        .iter()
        .enumerate()
        .filter(|(i, _)| !named.contains(&Some(*i)))
        .map(|(i, h)| match h.strip_prefix('±') {
            Some(k) => (i, feature_key(k, None), true),
            None => (i, feature_key(h, None), false),
        })
        .collect();
    if columns.iter().filter(|c| !c.2).count() < FEWEST {
        return Err(format!("the CSV has {} feature columns; signatures need at least {FEWEST}", columns.len()));
    }
    let is_band = |k: &str| base_kind(split_key(k).1) == Kind::Band;
    let mut out = Vec::new();
    for (row, line) in lines.enumerate() {
        let f = csv_row(line);
        let name = f.get(name_at).map(|s| s.trim()).filter(|s| !s.is_empty()).ok_or_else(|| format!("row {} has no name", row + 2))?;
        let cell = |i: usize| f.get(i).and_then(|x| x.parse::<f64>().ok()).filter(|v| v.is_finite());
        let mut values: Vec<(String, f64)> = columns.iter().filter(|c| !c.2).filter_map(|(i, k, _)| Some((k.clone(), cell(*i)?))).collect();
        let mut spread: Vec<(String, f64)> = columns.iter().filter(|c| c.2).filter_map(|(i, k, _)| Some((k.clone(), cell(*i)?))).collect();
        if values.iter().any(|(k, v)| is_band(k) && *v > 1.5) {
            values.iter_mut().chain(spread.iter_mut()).filter(|(k, _)| is_band(k)).for_each(|(_, v)| *v *= 1e-4);
        }
        if values.len() < FEWEST {
            return Err(format!("'{name}' has {} values; at least {FEWEST} are needed", values.len()));
        }
        let color = color_at.and_then(|i| f.get(i)).filter(|c| hex(c)).cloned().unwrap_or_else(|| colour_for(name, row));
        let group = group_at.and_then(|i| f.get(i)).filter(|g| !g.trim().is_empty()).cloned().unwrap_or_else(|| group_for(name));
        let source = source_at.and_then(|i| f.get(i)).cloned().unwrap_or_else(|| "Imported".into());
        out.push(Signature { name: name.chars().take(60).collect(), color, group, source, starter: false, values, spread });
        if out.len() > MOST {
            return Err(format!("the CSV has more than {MOST} signatures"));
        }
    }
    if out.is_empty() {
        return Err("the CSV has no signature rows".into());
    }
    Ok(out)
}

// ----------------------------------------------------------------------------- classifying

/// The spectral angle between two vectors over the values both have, in degrees (0: the same
/// shape, however bright).
pub(crate) fn angle(a: &[f64], b: &[f64]) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        if x.is_finite() && y.is_finite() {
            ab += x * y;
            aa += x * x;
            bb += y * y;
        }
    }
    if aa <= 0.0 || bb <= 0.0 {
        return 90.0;
    }
    (ab / (aa.sqrt() * bb.sqrt())).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The root mean square of the differences over the values both have, each divided by its
/// feature's spread.
fn distance(a: &[f64], b: &[f64], spread: &[f64]) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for ((x, y), s) in a.iter().zip(b).zip(spread) {
        if x.is_finite() && y.is_finite() {
            sum += ((x - y) / s).powi(2);
            n += 1;
        }
    }
    if n == 0 { f64::INFINITY } else { (sum / n as f64).sqrt() }
}

type WithFeatures = (Signature, HashMap<String, f64>);

/// The signatures to compare and the features they're compared in: the one sharing the most
/// features with the image first, then each other one that shares 3 or more of those and at
/// least 60% of them (the features narrowing to those all share); and those left out.
fn choose(image: &[String], sigs: Vec<WithFeatures>) -> (Vec<WithFeatures>, Vec<String>, Vec<String>) {
    let cover =
        |f: &HashMap<String, f64>, among: &[String]| -> Vec<String> { among.iter().filter(|k| f.contains_key(*k)).cloned().collect() };
    let mut ranked: Vec<(usize, WithFeatures)> = sigs.into_iter().map(|s| (cover(&s.1, image).len(), s)).collect();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut used: Vec<String> = Vec::new();
    let (mut kept, mut skipped) = (Vec::new(), Vec::new());
    for (n, s) in ranked {
        if kept.is_empty() {
            if n >= FEWEST {
                used = cover(&s.1, image);
                kept.push(s);
            } else {
                skipped.push(s.0.name);
            }
            continue;
        }
        let shared = cover(&s.1, &used);
        if shared.len() >= FEWEST && shared.len() * 10 >= used.len() * 6 {
            used = shared;
            kept.push(s);
        } else {
            skipped.push(s.0.name);
        }
    }
    (kept, used, skipped)
}

fn words_param(p: &Value, k: &str) -> Result<Option<Vec<String>>, String> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(vec![s.clone()])),
        Some(Value::Array(a)) => Ok(Some(a.iter().filter_map(Value::as_str).map(str::to_string).collect())),
        Some(_) => Err(format!("{k} is a list")),
    }
}

/// The class and its score, and the next one's.
fn best_two(scores: impl Iterator<Item = f64>) -> (usize, f64, f64) {
    let (mut b, mut s1, mut s2) = (0usize, f64::INFINITY, f64::INFINITY);
    for (i, s) in scores.enumerate() {
        if s < s1 {
            s2 = s1;
            s1 = s;
            b = i;
        } else if s < s2 {
            s2 = s;
        }
    }
    (b, s1, s2)
}

fn classify(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let indices: Vec<&'static str> = match words_param(p, "indices")? {
        None => default_indices(),
        Some(w) => {
            let mut out = Vec::new();
            for x in &w {
                let k = x.trim().to_ascii_lowercase();
                out.push(INDICES.iter().find(|i| i.0 == k).map(|i| i.0).ok_or_else(|| format!("'{x}' isn't an index this knows"))?);
            }
            out
        }
    };
    let inputs = Inputs::of(&r);
    if let Some(said) = inputs.conversions(&r) {
        s.notify(format!("raster.classifyLibrary: {said}"), false);
    }
    let plan = Plan::new(&inputs.keys, &indices);
    let kinds: Vec<Kind> = match words_param(p, "features")? {
        None => default_kinds(&plan),
        Some(w) => {
            let mut out = Vec::new();
            for x in &w {
                out.push(Kind::from_word(x).ok_or_else(|| format!("features are bands, radar, indices, metrics and other, not '{x}'"))?);
            }
            if out.is_empty() {
                return Err("features is empty: give bands, radar, indices, metrics or other".into());
            }
            out
        }
    };
    let level = match p.get("level") {
        None | Some(Value::Null) => "2",
        Some(v) if v.as_u64() == Some(2) || v.as_str() == Some("2") => "2",
        Some(v) if v.as_u64() == Some(1) || v.as_str() == Some("1") => "1",
        Some(v) if v.as_str() == Some("both") => "both",
        Some(v) => return Err(format!("level is 1, 2 or \"both\", not {v}")),
    };
    let image: Vec<String> = plan.keys.iter().filter(|k| kinds.contains(&kind_of(split_key(k).1))).cloned().collect();
    let wanted: Option<Vec<String>> =
        p.get("classes").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.as_str().map(|x| x.trim().to_lowercase())).collect());
    let mut sigs: Vec<Signature> = all()?;
    if let Some(w) = &wanted {
        let missing: Vec<&String> = w.iter().filter(|n| !sigs.iter().any(|s| s.name.to_lowercase() == **n)).collect();
        if !missing.is_empty() {
            return Err(format!("no signature named {}", missing.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", ")));
        }
        sigs.retain(|s| w.contains(&s.name.to_lowercase()));
    }
    let with_features: Vec<WithFeatures> = sigs
        .into_iter()
        .map(|s| {
            let f = s.features(&indices);
            (s, f)
        })
        .collect();
    let (kept, used, skipped) = choose(&image, with_features);
    if kept.len() < 2 {
        let words: Vec<&str> = kinds.iter().map(|k| k.word()).collect();
        let read: Vec<String> = image.iter().take(12).map(|k| feature_label(k)).collect();
        return Err(format!(
            "fewer than 2 signatures share {FEWEST} or more features ({}) with {} (it gives {}): name its bands (Blue, Green, Red, NIR, SWIR1, SWIR2, VV, VH; dry1_Red or NDVI_2026-03 for a time series), compare other features, or save signatures from it",
            words.join(", "),
            r.name,
            if read.is_empty() { "none".to_string() } else { read.join(", ") }
        ));
    }
    let at: Vec<usize> = used.iter().filter_map(|k| plan.find(k)).collect();
    let refs: Vec<Vec<f64>> = kept.iter().map(|(_, f)| used.iter().map(|k| f.get(k).copied().unwrap_or(f64::NAN)).collect()).collect();
    // Each feature's spread: the classes' own, pooled, where their training pixels gave one;
    // else its kind's typical one. Never under a quarter of that.
    let spreads: Vec<f64> = used
        .iter()
        .map(|k| {
            let typical = spread_of(k);
            let own: Vec<f64> = kept.iter().filter_map(|(s, _)| s.spread.iter().find(|(x, _)| x == k).map(|(_, v)| *v)).collect();
            if own.is_empty() { typical } else { (own.iter().map(|v| v * v).sum::<f64>() / own.len() as f64).sqrt().max(typical * 0.25) }
        })
        .collect();
    let all_bands = used.iter().all(|k| kind_of(split_key(k).1) == Kind::Band);
    let method = match ps(p, "method") {
        None if all_bands => "sam",
        None => "minDistance",
        Some(m @ ("sam" | "minDistance")) => m,
        Some(o) => return Err(format!("method is sam or minDistance, not '{o}'")),
    };
    let limit = match method {
        "sam" => super::f(p, "maxAngle").filter(|a| *a > 0.0),
        _ => super::f(p, "maxDistance").filter(|d| *d > 0.0),
    };
    let refine = p.get("refine").and_then(Value::as_bool).unwrap_or(false);
    let want_confidence = p.get("confidence").and_then(Value::as_bool).unwrap_or(false);
    let n = r.width as usize * r.height as usize;
    let mut px = vec![0.0f64; inputs.keys.len()];
    let mut feats = Vec::new();
    let need = FEWEST.min(at.len());
    // The features compared at pixel i, or none where too few have a value.
    let mut features_at = |i: usize, x: &mut Vec<f64>| -> bool {
        inputs.pixel(&r, i, &mut px);
        if px.iter().all(|v| !v.is_finite()) {
            return false;
        }
        plan.eval(&px, &mut feats);
        x.clear();
        x.extend(at.iter().map(|k| feats.get(*k).copied().unwrap_or(f64::NAN)));
        x.iter().filter(|v| v.is_finite()).count() >= need
    };
    let mut x = Vec::with_capacity(at.len());
    let mut class = vec![NODATA; n];
    let mut confidence = vec![NODATA; n];
    for i in 0..n {
        if !features_at(i, &mut x) {
            continue;
        }
        let scores = refs.iter().map(|s| if method == "sam" { angle(&x, s) } else { distance(&x, s, &spreads) });
        let (best, d1, d2) = best_two(scores);
        confidence[i] = if d2.is_finite() && d2 > 0.0 { (100.0 * (1.0 - d1 / d2)).clamp(0.0, 100.0) as f32 } else { 100.0 };
        class[i] = if limit.is_some_and(|l| d1 > l) { 0.0 } else { (best + 1) as f32 };
    }
    // Refined: a random forest trained on each class's most certain pixels, from every feature.
    let mut training_accuracy = None;
    if refine {
        let mut picks: Vec<Vec<(f32, usize)>> = vec![Vec::new(); kept.len()];
        for (i, (c, conf)) in class.iter().zip(&confidence).enumerate() {
            if *c >= 1.0
                && *c < 1e30
                && let Some(v) = picks.get_mut(*c as usize - 1)
            {
                v.push((*conf, i));
            }
        }
        let every: Vec<usize> =
            plan.keys.iter().enumerate().filter(|(_, k)| kinds.contains(&kind_of(split_key(k).1))).map(|(i, _)| i).collect();
        let mut samples: rslab::Samples = Vec::new();
        let mut class_of: Vec<usize> = Vec::new();
        for (c, mut v) in picks.into_iter().enumerate() {
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            let take: Vec<usize> = v.iter().take(REFINE_PER_CLASS).filter(|(conf, _)| *conf >= 10.0).map(|(_, i)| *i).collect();
            if take.len() < 10 {
                continue;
            }
            let mut rows = Vec::with_capacity(take.len());
            for i in take {
                inputs.pixel(&r, i, &mut px);
                plan.eval(&px, &mut feats);
                rows.push(every.iter().map(|k| feats.get(*k).copied().filter(|v| v.is_finite()).unwrap_or(0.0)).collect::<Vec<f64>>());
            }
            samples.push((kept[c].0.name.clone(), rows));
            class_of.push(c);
        }
        if samples.len() >= 2 {
            let model = rslab::train(&samples, rslab::Method::RandomForest(60))?;
            training_accuracy = Some(rslab::training_accuracy(&model, &samples));
            let mut row = Vec::with_capacity(every.len());
            for (i, c) in class.iter_mut().enumerate() {
                // A pixel with no value, or left unclassified (like no signature), stays so.
                if !(*c >= 1.0 && *c < 1e30) {
                    continue;
                }
                inputs.pixel(&r, i, &mut px);
                plan.eval(&px, &mut feats);
                row.clear();
                row.extend(every.iter().map(|k| feats.get(*k).copied().filter(|v| v.is_finite()).unwrap_or(0.0)));
                if let Some(k) = rslab::predict(&model, &row).and_then(|m| class_of.get(m)) {
                    *c = (*k + 1) as f32;
                }
            }
        } else {
            s.notify(format!("raster.classifyLibrary: too few certain pixels in {} classes to refine with a random forest; the classes found are kept", kept.len()), false);
        }
    }
    let mut counts = vec![0usize; kept.len()];
    let mut unclassified = 0usize;
    for c in &class {
        if *c == 0.0 {
            unclassified += 1;
        } else if *c >= 1.0
            && *c < 1e30
            && let Some(n) = counts.get_mut(*c as usize - 1)
        {
            *n += 1;
        }
    }
    let out = name(p, format!("{}_library", r.name))?;
    let total = (counts.iter().sum::<usize>() + unclassified).max(1) as f64;
    let pct = |c: usize| (c as f64 / total * 1000.0).round() / 10.0;
    // Level 1: each signature's group, in the order first met.
    let mut groups: Vec<(String, String)> = Vec::new();
    for (sig, _) in &kept {
        if !groups.iter().any(|(g, _)| g.eq_ignore_ascii_case(&sig.group)) {
            groups.push((sig.group.clone(), group_colour(&sig.group, &sig.color)));
        }
    }
    let group_of: Vec<usize> =
        kept.iter().map(|(sig, _)| groups.iter().position(|(g, _)| g.eq_ignore_ascii_case(&sig.group)).unwrap_or(0)).collect();
    let level1: Vec<f32> = class
        .iter()
        .map(|c| if *c >= 1.0 && *c < 1e30 { group_of.get(*c as usize - 1).map_or(NODATA, |g| (*g + 1) as f32) } else { *c })
        .collect();
    let unnamed = if limit.is_some() { "Unclassified".to_string() } else { String::new() };
    let add_classes = |s: &mut Session, layer: &str, data: Vec<f32>, names: Vec<String>, colours: Vec<String>| -> CmdResult {
        let mut res = rasterops::derive(&r, layer, vec![data])?;
        if let Some(b) = res.bands.get_mut(0) {
            b.classes = std::iter::once(unnamed.clone()).chain(names).collect();
        }
        let v = super::imagery::add(s, res, true)?;
        let mut colors: serde_json::Map<String, Value> =
            colours.into_iter().enumerate().map(|(i, c)| ((i + 1).to_string(), json!(c))).collect();
        if limit.is_some() {
            colors.insert("0".into(), json!("#000000"));
        }
        super::rslab::set_class_colors(s, layer, &colors)?;
        Ok(v)
    };
    let mut v = if level == "1" {
        add_classes(s, &out, level1.clone(), groups.iter().map(|g| g.0.clone()).collect(), groups.iter().map(|g| g.1.clone()).collect())?
    } else {
        add_classes(
            s,
            &out,
            class.clone(),
            kept.iter().map(|(x, _)| x.name.clone()).collect(),
            kept.iter().map(|(x, _)| x.color.clone()).collect(),
        )?
    };
    if level == "both" {
        let level1_name = format!("{out}_level1");
        let level1_name = if s.map().layer_by_name(&level1_name).is_some() { format!("{level1_name}_2") } else { level1_name };
        add_classes(
            s,
            &level1_name,
            level1.clone(),
            groups.iter().map(|g| g.0.clone()).collect(),
            groups.iter().map(|g| g.1.clone()).collect(),
        )?;
        v["level1Layer"] = json!(level1_name);
    }
    if want_confidence {
        let cname = format!("{out}_confidence");
        let cname = if s.map().layer_by_name(&cname).is_some() { format!("{cname}_2") } else { cname };
        let res = rasterops::derive(&r, &cname, vec![confidence])?;
        super::imagery::add(s, res, false)?;
        v["confidenceLayer"] = json!(cname);
    }
    v["name"] = json!(out);
    v["method"] = json!(method);
    v["level"] = json!(level);
    v["features"] = json!(used.iter().map(|k| feature_label(k)).collect::<Vec<_>>());
    v["kinds"] = json!(kinds.iter().map(|k| k.word()).collect::<Vec<_>>());
    v["scale"] = json!(inputs.band_scale);
    if inputs.radar_converted() {
        v["radarConverted"] = json!(true);
    }
    v["classes"] = json!(
        kept.iter()
            .zip(&counts)
            .enumerate()
            .map(|(i, ((s, _), c))| json!({"value": i + 1, "class": s.name, "group": s.group, "color": s.color, "pixels": c, "percent": pct(*c)}))
            .collect::<Vec<_>>()
    );
    let mut group_counts = vec![0usize; groups.len()];
    for (c, g) in counts.iter().zip(&group_of) {
        if let Some(x) = group_counts.get_mut(*g) {
            *x += c;
        }
    }
    v["level1"] = json!(
        groups
            .iter()
            .zip(&group_counts)
            .enumerate()
            .map(|(i, ((g, colour), c))| json!({"value": i + 1, "class": g, "color": colour, "pixels": c, "percent": pct(*c)}))
            .collect::<Vec<_>>()
    );
    if limit.is_some() {
        v["unclassified"] = json!({"pixels": unclassified, "percent": pct(unclassified)});
    }
    if let Some(a) = training_accuracy {
        v["refined"] = json!(true);
        v["trainingAccuracy"] = json!((a * 1000.0).round() / 1000.0);
    }
    if !skipped.is_empty() {
        v["skipped"] = json!(skipped);
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_year_saved_by_name_keeps_its_spreads_and_goes_with_the_settings() {
        let mut s = Session::new(crate::sample::cambodia_project(false));
        let sig = json!([{"name": "Speclib spread test", "group": "Agriculture",
            "values": {"m01:ndvi": 0.3, "m02:ndvi": 0.5, "m03:ndvi": 0.7, "m07:vh": -22.0},
            "spread": {"m01:ndvi": 0.05, "m07:vh": 1.2}}]);
        s.run("raster.signatureLibrary", &json!({"action": "save", "signatures": sig, "source": "test"})).unwrap();
        let listed = s.run("raster.signatureLibrary", &json!({})).unwrap();
        let mine = listed["signatures"].as_array().unwrap().iter().find(|x| x["name"] == "Speclib spread test").cloned().unwrap();
        assert_eq!(mine["spread"]["m07:vh"].as_f64(), Some(1.2));
        assert_eq!(mine["group"], "Agriculture");
        // Where the library lives in memory (the browser; tests), it can be kept elsewhere and
        // taken back.
        let kept = snapshot().unwrap();
        assert!(kept["signatures"].as_array().unwrap().iter().any(|x| x["name"] == "Speclib spread test"));
        restore(json!({"signatures": []}));
        assert!(
            snapshot().unwrap()["signatures"].as_array().unwrap().iter().any(|x| x["name"] == "Speclib spread test"),
            "kept is not overwritten"
        );
        s.run("raster.signatureLibrary", &json!({"action": "delete", "name": "Speclib spread test"})).unwrap();
    }

    #[test]
    fn bands_are_known_by_name_and_wavelength() {
        assert_eq!(band_by_name("Red"), Some("red"));
        assert_eq!(band_by_name("SWIR 1"), Some("swir1"));
        assert_eq!(band_by_name("B8A"), Some("nir"));
        assert_eq!(band_by_name("nir08"), Some("nir"));
        assert_eq!(band_by_name("B04"), Some("red"));
        assert_eq!(band_by_name("VH"), Some("vh"));
        assert_eq!(band_by_name("A07"), Some("a07"));
        // Each Landsat numbers its bands its own way.
        assert_eq!(band_by_name("SR_B4"), None);
        assert_eq!(band_by_name("B4"), None);
        assert_eq!(band_by_wavelength(665.0), Some("red"));
        assert_eq!(band_by_wavelength(1610.0), Some("swir1"));
        assert_eq!(band_by_wavelength(1000.0), None);
    }

    #[test]
    fn band_names_give_their_period_and_measure() {
        assert_eq!(feature_key("dry1_Red", None), "dry1:red");
        assert_eq!(feature_key("wet_NDVI", None), "wet:ndvi");
        assert_eq!(feature_key("NDVI_2026-03", None), "m03:ndvi");
        assert_eq!(feature_key("2025-09-15_B04", None), "m09:red");
        assert_eq!(feature_key("20260115 nir08", None), "m01:nir");
        assert_eq!(feature_key("NDVI Mar", None), "m03:ndvi");
        assert_eq!(feature_key("September_EVI", None), "m09:evi");
        assert_eq!(feature_key("maybe_Red", None), "maybe:red");
        assert_eq!(feature_key("VV dB", None), "vv");
        assert_eq!(feature_key("VH_dB_2025-07", None), "m07:vh");
        assert_eq!(feature_key("VH_VV", None), "vh_vv");
        assert_eq!(feature_key("AWEI_NSH", None), "awei_nsh");
        assert_eq!(feature_key("blue_p20", None), "periods:blue_p20");
        assert_eq!(feature_key("NDVI_stdDev", None), "periods:ndvi_std");
        assert_eq!(feature_key("months:ndvi_amp", None), "months:ndvi_amp");
        assert_eq!(feature_key("Band 1", Some(665.0)), "red");
        assert_eq!(feature_key("elevation", None), "elevation");
        assert_eq!(feature_key("mystery", None), "mystery");
        assert_eq!(feature_label("m09:ndvi"), "NDVI (Sep)");
        assert_eq!(feature_label("months:vh_amp"), "VH (C-band) amplitude (months)");
    }

    #[test]
    fn bands_give_indices_months_give_seasons_and_metrics() {
        let idx = all_indices();
        let water = starters().into_iter().find(|s| s.name == "Water").unwrap().features(&idx);
        assert!((water["ndvi"] - (0.025 - 0.04) / 0.065).abs() < 1e-9, "{water:?}");
        assert!(water["mndwi"] > 0.5);
        assert!((water["vh_vv"] + 7.0).abs() < 1e-9);
        assert!(water["awei_nsh"] > 0.0 && water["bsi"] < 0.0, "{water:?}");
        let rice = starters().into_iter().find(|s| s.name == "Wet-season rice").unwrap().features(&idx);
        assert!((rice["months:ndvi_max"] - 0.75).abs() < 1e-9);
        assert!((rice["months:ndvi_amp"] - 0.55).abs() < 1e-9);
        assert!((rice["months:vh_min"] + 23.0).abs() < 1e-9);
        assert!(rice.contains_key("months:ndvi_p20"));
        // Its seasons: dry1 is December to February.
        assert!((rice["dry1:ndvi"] - (0.38 + 0.30 + 0.25) / 3.0).abs() < 1e-9);
        assert!(rice.contains_key("seasons:ndvi_amp"));
        // Two dates in one month are averaged.
        let plan = Plan::new(&["m01:ndvi".into(), "m01:ndvi".into(), "m02:ndvi".into()], &idx);
        let mut out = Vec::new();
        plan.eval(&[0.2, 0.4, 0.5], &mut out);
        assert_eq!(plan.keys[0], "m01:ndvi");
        assert!((out[0] - 0.3).abs() < 1e-9);
    }

    #[test]
    fn radar_indices_read_linear_power() {
        // VH a tenth of VV: −10 dB; RVI = 4 × 0.1 / 1.1.
        assert!((index_value("vh_vv", &[-20.0, -10.0]) + 10.0).abs() < 1e-9);
        assert!((index_value("rvi", &[-20.0, -10.0]) - 0.4 / 1.1).abs() < 1e-9);
        assert!((index_value("rfdi", &[-10.0, -20.0]) - 0.9 / 1.1).abs() < 1e-9);
    }

    #[test]
    fn level_one_classes_are_found_by_name() {
        assert_eq!(group_for("Wet-season rice"), "Agriculture");
        assert_eq!(group_for("forest"), "Forest");
        assert_eq!(group_for("Mangrove forest"), "Forest");
        assert_eq!(group_for("Paddy field"), "Agriculture");
        assert_eq!(group_for("Salt pans"), "Salt pans");
    }

    #[test]
    fn the_angle_ignores_brightness() {
        let veg = [0.03, 0.06, 0.03, 0.4, 0.2, 0.1];
        let darker: Vec<f64> = veg.iter().map(|v| v * 0.5).collect();
        assert!(angle(&veg, &darker) < 1e-6);
        let soil = [0.09, 0.13, 0.17, 0.24, 0.32, 0.26];
        assert!(angle(&veg, &soil) > 20.0, "{}", angle(&veg, &soil));
        // Standardized: a dB and a reflectance difference of one spread each count alike.
        assert!((distance(&[0.03, -10.0], &[0.0, -11.5], &[0.03, 1.5]) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn csv_goes_out_and_back() {
        let sigs = starters();
        let csv = to_csv(&sigs);
        assert!(csv.starts_with("name,color,group,source,blue,green,red,nir,swir1,swir2,vv,vh,hh,hv,m01:ndvi,"), "{csv}");
        let back = from_csv(&csv).unwrap();
        assert_eq!(back.len(), sigs.len());
        assert_eq!(back[0].name, "Water");
        assert_eq!(back[0].group, "Water");
        assert_eq!(back[0].value("nir"), Some(0.025));
        assert_eq!(back[0].value("m07:ndvi"), Some(-0.15));
        assert_eq!(back[0].value("vh"), Some(-27.0));
        // Reflectance × 10,000, with band codes for headers; indices and radar as they are.
        let s2 = from_csv("class,B02,B03,B04,B08,wet_NDVI,VH,±B04\nPaddy,600,800,700,1200,0.6,-16,90\n").unwrap();
        assert_eq!(s2[0].value("red"), Some(0.07));
        assert_eq!(s2[0].value("wet:ndvi"), Some(0.6));
        assert_eq!(s2[0].value("vh"), Some(-16.0));
        assert!(s2[0].spread.len() == 1 && s2[0].spread[0].0 == "red" && (s2[0].spread[0].1 - 0.009).abs() < 1e-12, "{:?}", s2[0].spread);
        assert_eq!(s2[0].group, "Agriculture");
        assert!(from_csv("name,blue\nA,0.1\n").is_err());
    }
}
