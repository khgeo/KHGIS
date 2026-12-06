//! KHGIS: the spectral signature library. A spectral signature is how a kind of surface (water,
//! forest, rice, soil, …) looks to a satellite: its reflectance in each band, from blue to
//! shortwave infrared, and — over a year — how that changes: rice is flooded, then green, then
//! harvested; evergreen forest stays green; deciduous forest browns in the dry season. The
//! library keeps signatures by name with a colour, and an image is classified with them with no
//! training polygons: each pixel takes the class whose signature it is most like.
//!
//! A signature holds **features**, each a number:
//! - **bands**: reflectance in a band (`red`), on a date or in a season (`m03:red`, `wet:nir`);
//! - **indices**: NDVI, NDWI, MNDWI, NDBI, NBR, SAVI and EVI, worked out from the bands where
//!   a period has them (`ndvi`, `m09:ndvi`, `dry1:ndvi`), or read from bands so named;
//! - **temporal metrics** of an index over a year's periods: its maximum, minimum, mean,
//!   amplitude (maximum − minimum) and standard deviation (`months:ndvi_max`,
//!   `seasons:ndvi_amp`), from months, from seasons (RS Lab's multi-season stack: `dry1` Dec–Feb,
//!   `dry2` Mar–May, `wet` Jun–Oct) or from other dates, each family apart so a monthly series is
//!   compared with a monthly series.
//!
//! An image's bands are read the same way, by name: `Red`, `B04`, `nir08`, `SWIR1` for one date;
//! `dry1_Red`, `wet_NDVI`, `2026-03-15_B04`, `NDVI_Mar`, `NDVI 2026-09` for a time series (any
//! date in a month counts as that month, of any year, so a signature from one year fits the
//! next; several dates in one month are averaged). Monthly values give season values too.
//!
//! The starters are typical values for Cambodia's lowlands: reflectance in six bands for one
//! date, and a year of monthly NDVI for the land covers that differ by season (wet-season,
//! dry-season and double-crop rice, evergreen and deciduous forest, tree plantations, upland
//! crops, seasonally flooded land). They are approximate and meant to be replaced: signatures
//! saved from an image's own training polygons or pixels fit it far better, and are kept for the
//! next image.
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

/// The bands, by what they measure, in order of wavelength: the key, a label and the range of
/// central wavelengths (nm) taken as it.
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

/// The indices worked out from the bands: key, label, and the bands it needs.
pub(crate) const INDICES: [(&str, &str, &[&str]); 7] = [
    ("ndvi", "NDVI", &["nir", "red"]),
    ("ndwi", "NDWI", &["green", "nir"]),
    ("mndwi", "MNDWI", &["green", "swir1"]),
    ("ndbi", "NDBI", &["swir1", "nir"]),
    ("nbr", "NBR", &["nir", "swir2"]),
    ("savi", "SAVI", &["nir", "red"]),
    ("evi", "EVI", &["nir", "red", "blue"]),
];

/// The temporal metrics of an index over a year's periods.
pub(crate) const STATS: [(&str, &str); 5] =
    [("max", "maximum"), ("min", "minimum"), ("mean", "mean"), ("amp", "amplitude"), ("std", "std. dev.")];

/// RS Lab's seasons (its multi-season stack) and their months.
const SEASONS: [(&str, &[u32]); 3] = [("dry1", &[12, 1, 2]), ("dry2", &[3, 4, 5]), ("wet", &[6, 7, 8, 9, 10])];

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// The starter signatures of one date: name, colour and reflectance in blue, green, red, NIR,
/// SWIR1, SWIR2. Typical values for Cambodia's lowlands, to begin with; replace them with the
/// image's own.
const STARTERS: [(&str, &str, [f64; 6]); 10] = [
    ("Water", "#2b83ba", [0.060, 0.060, 0.040, 0.025, 0.012, 0.008]),
    ("Turbid water", "#7fb8d8", [0.080, 0.110, 0.120, 0.075, 0.030, 0.020]),
    ("Forest", "#1a7f3c", [0.025, 0.050, 0.028, 0.300, 0.140, 0.060]),
    ("Rice (green)", "#b5e24f", [0.040, 0.080, 0.050, 0.380, 0.200, 0.100]),
    ("Flooded paddy", "#59c3c3", [0.060, 0.080, 0.070, 0.120, 0.070, 0.040]),
    ("Shrub / grassland", "#9bd06b", [0.050, 0.080, 0.080, 0.280, 0.250, 0.150]),
    ("Bare soil", "#c2a079", [0.090, 0.130, 0.170, 0.240, 0.320, 0.260]),
    ("Built-up", "#d7191c", [0.120, 0.130, 0.140, 0.200, 0.220, 0.190]),
    ("Sand", "#f1dc8f", [0.180, 0.220, 0.260, 0.300, 0.350, 0.280]),
    ("Cloud", "#e8e8e8", [0.450, 0.450, 0.460, 0.500, 0.380, 0.280]),
];

/// The starters' year: monthly NDVI, January to December, typical of Cambodia's lowlands (rice
/// transplanted in the flooded fields of July, green by September, harvested in November; the
/// dry-season rice of the Tonle Sap and the irrigated fields green in February). A name that is
/// a one-date starter's too adds the year to it.
#[rustfmt::skip]
const PHENOLOGY: [(&str, &str, [f64; 12]); 12] = [
    ("Water", "#2b83ba", [-0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15, -0.15]),
    ("Turbid water", "#7fb8d8", [-0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05, -0.05]),
    ("Forest", "#1a7f3c", [0.80, 0.78, 0.76, 0.75, 0.77, 0.80, 0.82, 0.83, 0.83, 0.83, 0.82, 0.81]),
    ("Shrub / grassland", "#9bd06b", [0.40, 0.35, 0.32, 0.33, 0.42, 0.55, 0.62, 0.65, 0.65, 0.62, 0.55, 0.45]),
    ("Built-up", "#d7191c", [0.14, 0.13, 0.12, 0.12, 0.14, 0.16, 0.17, 0.18, 0.18, 0.17, 0.16, 0.15]),
    ("Deciduous forest", "#7a9a3a", [0.55, 0.45, 0.38, 0.40, 0.55, 0.70, 0.75, 0.78, 0.78, 0.76, 0.70, 0.62]),
    ("Tree plantation (rubber, cashew)", "#4e7d2a", [0.70, 0.55, 0.50, 0.60, 0.72, 0.78, 0.80, 0.80, 0.80, 0.80, 0.78, 0.75]),
    ("Wet-season rice", "#f2e35b", [0.30, 0.25, 0.22, 0.20, 0.22, 0.22, 0.25, 0.45, 0.68, 0.75, 0.60, 0.38]),
    ("Dry-season rice", "#f4a259", [0.60, 0.75, 0.60, 0.30, 0.22, 0.20, 0.15, 0.05, 0.05, 0.10, 0.20, 0.35]),
    ("Double-crop rice", "#e07a1f", [0.60, 0.75, 0.65, 0.35, 0.25, 0.30, 0.30, 0.50, 0.70, 0.72, 0.45, 0.30]),
    ("Upland crop (cassava)", "#c9b458", [0.35, 0.30, 0.25, 0.25, 0.35, 0.50, 0.62, 0.68, 0.70, 0.68, 0.55, 0.45]),
    ("Seasonally flooded", "#3fa7a3", [0.45, 0.40, 0.35, 0.35, 0.40, 0.45, 0.30, 0.10, 0.00, 0.05, 0.25, 0.40]),
];

pub fn commands() -> Vec<C> {
    vec![
        C::new("raster.signatureLibrary", "Spectral Signature Library", "Analyze › Image Classification", library)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r##"{"action"?: "list" (the default)|"save"|"delete"|"reset"|"export"|"import"|"features", "signatures"?: (save) [{"name", "color"?: "#rrggbb", "values": [n, …], "bands": [band names, as the image's]} …] or {"name": {"feature": n, …}} (features: "red", "m03:red", "wet:ndvi", "months:ndvi_max", …), "layer"?: (save) raster: its bands read (names, wavelengths, reflectance × 10,000), and with "training" and "classField" each training class's mean features, or with "points" theirs; (features) the image whose features are listed, "training"?: polygon layer, "classField"?: its class field, "points"?: (save) [[lon, lat], …] on layer: their mean saved as "name", "name"?: (save with points; delete) a signature's name, "source"?: (save) where it came from, "csv"?: (import) text, as export writes it} → the signatures (starter and saved: name, colour, source, starter, their features as kept and with the indices, seasons and metrics they give), the features' labels and where the library is kept; export: "csv"; features: the image's periods and how many band, index and metric features it gives"##),
        // Runs here: one pass over the image.
        C::new("raster.classifyLibrary", "Classify with Signature Library", "Analyze › Image Classification", classify)
            .inputs(|input, p| super::Inputs::named(input.map(), [raster_name(p)?]))
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .params(r#"{"layer": raster (bands named, or with wavelengths: Blue, Red, B04, nir08 …; a time series by period: dry1_Red, wet_NDVI, 2026-03-15_B04, NDVI_Mar …), "classes"?: [signature names] (default every one the image's features fit), "features"?: ["bands"|"indices"|"metrics"] (what is compared: reflectance, spectral indices, temporal metrics of the indices; default bands for one date, indices and metrics for a time series of 3 periods or more), "method"?: "sam" (spectral angle: brightness doesn't matter)|"minDistance" (nearest values) (default sam for bands alone, else minDistance), "maxAngle"?: degrees (sam: pixels further from every signature are left unclassified; default 0, none), "maxDistance"?: n (minDistance, the root mean square difference a feature: the same), "name"?: output} → a class map named and coloured by the signatures, each class's pixels and percent, the features compared, the method, the scale the reflectance was read at, and the signatures left out"#),
    ]
}

// --------------------------------------------------------------------------- features

/// What a feature is: a band's reflectance, an index, or a temporal metric of an index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Band,
    Index,
    Metric,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Band => "bands",
            Kind::Index => "indices",
            Kind::Metric => "metrics",
        }
    }
}

/// A feature's key: its period ("" for one date; `m03`, `dry1`, a date; `months`, `seasons` or
/// `periods` for a metric) and what it measures (`red`, `ndvi`, `ndvi_max`).
fn key(period: &str, measure: &str) -> String {
    if period.is_empty() { measure.to_string() } else { format!("{period}:{measure}") }
}

fn split_key(k: &str) -> (&str, &str) {
    k.split_once(':').unwrap_or(("", k))
}

pub(crate) fn kind_of(measure: &str) -> Kind {
    if INDICES.iter().any(|i| i.0 == measure) {
        Kind::Index
    } else if measure.rsplit_once('_').is_some_and(|(m, s)| INDICES.iter().any(|i| i.0 == m) && STATS.iter().any(|x| x.0 == s)) {
        Kind::Metric
    } else {
        Kind::Band
    }
}

/// What a band measures (a key of [`BANDS`]), from its central wavelength in nanometres.
pub(crate) fn band_by_wavelength(nm: f64) -> Option<&'static str> {
    BANDS.iter().find(|b| nm >= b.2 && nm < b.3).map(|b| b.0)
}

/// What a band measures, from its name: the words (`Red`, `NIR`, `SWIR 1`, `red edge 2`) and
/// Sentinel-2's two-digit band codes (`B04`, `B8A`), and earth-search's asset names (`nir08`,
/// `swir16`). A bare `B4` or `SR_B4` names a different band in each Landsat, so it isn't guessed.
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
        _ => return None,
    })
}

fn index_by_name(name: &str) -> Option<&'static str> {
    let n = name.trim().to_ascii_lowercase();
    INDICES.iter().find(|i| i.0 == n).map(|i| i.0)
}

/// A period as a key: a month as `m01` … `m12` (from `2026-03-15`, `2026-03`, `20260315`,
/// `202603` or `Mar`/`March`), RS Lab's seasons as they are, anything else in lower case.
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
/// `m03:ndvi`, `B04` is `red`, `wet:ndvi` and `months:ndvi_max` are themselves; a name that
/// says nothing it knows is itself, in lower case.
pub(crate) fn feature_key(name: &str, wavelength: Option<f64>) -> String {
    let n = name.trim();
    if let Some((p, m)) = n.split_once(':') {
        return key(&period_key(p), &m.trim().to_ascii_lowercase());
    }
    let tokens: Vec<&str> = n.split(['_', ' ']).filter(|t| !t.is_empty()).collect();
    let mut measure: Option<&str> = None;
    let mut stat: Option<&str> = None;
    let mut rest: Vec<&str> = Vec::new();
    for t in &tokens {
        let as_measure = if measure.is_none() { index_by_name(t).or_else(|| band_by_name(t)) } else { None };
        let as_stat = STATS.iter().find(|s| s.0.eq_ignore_ascii_case(t)).map(|s| s.0);
        if let Some(m) = as_measure {
            measure = Some(m);
        } else if let (None, Some(s)) = (stat, as_stat) {
            stat = Some(s);
        } else {
            rest.push(t);
        }
    }
    let period = period_key(&rest.join("_"));
    match (measure, stat) {
        (Some(m), Some(s)) if kind_of(&format!("{m}_{s}")) == Kind::Metric => {
            key(if period.is_empty() { "periods" } else { &period }, &format!("{m}_{s}"))
        }
        (Some(m), None) => key(&period, m),
        _ => match wavelength.and_then(band_by_wavelength) {
            Some(b) => b.to_string(),
            None => n.to_ascii_lowercase(),
        },
    }
}

/// How a feature is worked out from those before it.
#[derive(Clone, Debug)]
enum Op {
    /// The mean of these inputs (an image's bands, a signature's values).
    Input(Vec<usize>),
    /// (a − b) / (a + b).
    Nd(usize, usize),
    Savi(usize, usize),
    Evi(usize, usize, usize),
    Mean(Vec<usize>),
    Max(Vec<usize>),
    Min(Vec<usize>),
    Amp(Vec<usize>),
    Std(Vec<usize>),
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
    /// indices its bands give, the seasons its months give, and each index's temporal metrics
    /// over months, over seasons and over other periods, where there are 3 or more.
    pub(crate) fn new(inputs: &[String]) -> Plan {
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
        // Each period's indices, from its bands.
        for p in plan.periods() {
            for (idx, _, needs) in INDICES {
                let k = key(&p, idx);
                if plan.find(&k).is_some() {
                    continue;
                }
                let b: Option<Vec<usize>> = needs.iter().map(|n| plan.find(&key(&p, n))).collect();
                let op = match (idx, b.as_deref()) {
                    ("savi", Some([n, r])) => Op::Savi(*n, *r),
                    ("evi", Some([n, r, bl])) => Op::Evi(*n, *r, *bl),
                    (_, Some([a, c])) => Op::Nd(*a, *c),
                    _ => continue,
                };
                plan.push(k, op);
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
        // Each index's temporal metrics, a family of periods at a time.
        let ps = plan.periods();
        for fam in ["months", "seasons", "periods"] {
            let in_fam: Vec<&String> = ps.iter().filter(|p| !p.is_empty() && family(p) == fam).collect();
            for (idx, ..) in INDICES {
                let of: Vec<usize> = in_fam.iter().filter_map(|p| plan.find(&key(p, idx))).collect();
                if of.len() < 3 {
                    continue;
                }
                for (stat, _) in STATS {
                    let k = key(fam, &format!("{idx}_{stat}"));
                    if plan.find(&k).is_some() {
                        continue;
                    }
                    let op = match stat {
                        "max" => Op::Max(of.clone()),
                        "min" => Op::Min(of.clone()),
                        "mean" => Op::Mean(of.clone()),
                        "amp" => Op::Amp(of.clone()),
                        _ => Op::Std(of.clone()),
                    };
                    plan.push(k, op);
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
            let at = |i: &usize| out.get(*i).copied().unwrap_or(f64::NAN);
            let v = match op {
                Op::Input(ix) => mean(&finite(ix, inputs)),
                Op::Nd(a, b) => {
                    let (a, b) = (at(a), at(b));
                    if a + b == 0.0 { f64::NAN } else { (a - b) / (a + b) }
                }
                Op::Savi(n, r) => {
                    let (n, r) = (at(n), at(r));
                    1.5 * (n - r) / (n + r + 0.5)
                }
                Op::Evi(n, r, b) => {
                    let (n, r, b) = (at(n), at(r), at(b));
                    let d = n + 6.0 * r - 7.5 * b + 1.0;
                    if d == 0.0 { f64::NAN } else { 2.5 * (n - r) / d }
                }
                Op::Mean(ix) => mean(&finite(ix, out)),
                Op::Max(ix) => finite(ix, out).into_iter().fold(f64::NAN, f64::max),
                Op::Min(ix) => finite(ix, out).into_iter().fold(f64::NAN, f64::min),
                Op::Amp(ix) => {
                    let v = finite(ix, out);
                    v.iter().copied().fold(f64::NAN, f64::max) - v.iter().copied().fold(f64::NAN, f64::min)
                }
                Op::Std(ix) => {
                    let v = finite(ix, out);
                    let m = mean(&v);
                    mean(&v.iter().map(|x| (x - m).powi(2)).collect::<Vec<_>>()).sqrt()
                }
            };
            out.push(v);
        }
    }
}

/// A feature's label: `NDVI (Mar)`, `Red (wet)`, `NDVI amplitude (months)`.
pub(crate) fn feature_label(k: &str) -> String {
    let (p, m) = split_key(k);
    let what = if let Some(b) = BANDS.iter().find(|b| b.0 == m) {
        b.1.to_string()
    } else if let Some(i) = INDICES.iter().find(|i| i.0 == m) {
        i.1.to_string()
    } else if let Some((i, s)) = m.rsplit_once('_').filter(|_| kind_of(m) == Kind::Metric) {
        let label = INDICES.iter().find(|x| x.0 == i).map_or(i, |x| x.1);
        format!("{label} {}", STATS.iter().find(|x| x.0 == s).map_or(s, |x| x.1))
    } else {
        m.to_string()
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

// ---------------------------------------------------------------------------- signatures

/// A signature: its name, colour (#rrggbb), where it came from, whether it is a starter, and its
/// features as kept (by key).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Signature {
    pub(crate) name: String,
    pub(crate) color: String,
    pub(crate) source: String,
    pub(crate) starter: bool,
    pub(crate) values: Vec<(String, f64)>,
}

impl Signature {
    fn value(&self, k: &str) -> Option<f64> {
        self.values.iter().find(|(x, _)| x == k).map(|(_, v)| *v)
    }

    /// Its features: those kept, and the indices, seasons and metrics they give.
    pub(crate) fn features(&self) -> HashMap<String, f64> {
        let keys: Vec<String> = self.values.iter().map(|(k, _)| k.clone()).collect();
        let vals: Vec<f64> = self.values.iter().map(|(_, v)| *v).collect();
        let plan = Plan::new(&keys);
        let mut out = Vec::new();
        plan.eval(&vals, &mut out);
        plan.keys.into_iter().zip(out).filter(|(_, v)| v.is_finite()).collect()
    }

    fn to_json(&self, expanded: bool) -> Value {
        let values: serde_json::Map<String, Value> = self.values.iter().map(|(k, v)| (k.clone(), json!(round(*v)))).collect();
        let mut v = json!({"name": self.name, "color": self.color, "source": self.source, "starter": self.starter, "values": values});
        if expanded {
            let f: serde_json::Map<String, Value> = self.features().into_iter().map(|(k, x)| (k, json!(round(x)))).collect();
            v["features"] = Value::Object(f);
        }
        v
    }
}

fn round(v: f64) -> f64 {
    (v * 1e5).round() / 1e5
}

fn starters() -> Vec<Signature> {
    let keys = ["blue", "green", "red", "nir", "swir1", "swir2"];
    let mut out: Vec<Signature> = STARTERS
        .iter()
        .map(|(n, c, v)| Signature {
            name: (*n).into(),
            color: (*c).into(),
            source: "Starter (typical values)".into(),
            starter: true,
            values: keys.iter().zip(v).map(|(k, v)| ((*k).to_string(), *v)).collect(),
        })
        .collect();
    for (n, c, year) in PHENOLOGY {
        let months: Vec<(String, f64)> = year.iter().enumerate().map(|(i, v)| (key(&format!("m{:02}", i + 1), "ndvi"), *v)).collect();
        match out.iter_mut().find(|s| s.name == n) {
            Some(s) => s.values.extend(months),
            None => out.push(Signature {
                name: n.into(),
                color: c.into(),
                source: "Starter (typical values)".into(),
                starter: true,
                values: months,
            }),
        }
    }
    out
}

// ------------------------------------------------------------------------------ images

/// An image's inputs: each band's key, and the factor that reads it as reflectance (or as an
/// index): 1/10,000 for those mostly above 1.5 (stored × 10,000, as Sentinel-2 L2A is).
struct Inputs {
    keys: Vec<String>,
    scales: Vec<f64>,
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
        let pick = |want: Kind| -> Vec<usize> { (0..keys.len()).filter(|i| kind_of(split_key(&keys[*i]).1) == want).collect() };
        let band_scale = large(r, &pick(Kind::Band));
        let index_scale = large(r, &pick(Kind::Index));
        let scales = keys.iter().map(|k| if kind_of(split_key(k).1) == Kind::Band { band_scale } else { index_scale }).collect();
        Inputs { keys, scales, band_scale }
    }

    fn pixel(&self, r: &Raster, i: usize, out: &mut [f64]) {
        for ((o, b), s) in out.iter_mut().zip(&r.bands).zip(&self.scales) {
            let v = b.data.get(i).copied().unwrap_or(f32::NAN);
            *o = if r.is_valid(v) { f64::from(v) * s } else { f64::NAN };
        }
    }
}

/// 1/10,000 when these bands' pixels are mostly above 1.5 in size, else 1.
fn large(r: &Raster, bands: &[usize]) -> f64 {
    let mut seen: Vec<f32> = Vec::new();
    let n = r.width as usize * r.height as usize;
    let step = (n / 20_000).max(1);
    for b in bands {
        let Some(band) = r.bands.get(*b) else { continue };
        seen.extend(band.data.iter().step_by(step).copied().filter(|v| r.is_valid(*v)).map(f32::abs));
    }
    if seen.is_empty() {
        return 1.0;
    }
    let mid = seen.len() / 2;
    let (_, m, _) = seen.select_nth_unstable_by(mid, f32::total_cmp);
    if *m > 1.5 { 1e-4 } else { 1.0 }
}

/// The mean of each feature over these pixels (each a value a band of the image).
fn mean_features(inputs: &Inputs, pixels: &[Vec<f64>]) -> Vec<(String, f64)> {
    let plan = Plan::new(&inputs.keys);
    let (mut sum, mut n) = (vec![0.0; plan.keys.len()], vec![0usize; plan.keys.len()]);
    let mut out = Vec::new();
    for px in pixels {
        let scaled: Vec<f64> = px.iter().zip(&inputs.scales).map(|(v, s)| v * s).collect();
        plan.eval(&scaled, &mut out);
        for (k, v) in out.iter().enumerate() {
            if v.is_finite() {
                sum[k] += v;
                n[k] += 1;
            }
        }
    }
    plan.keys.iter().enumerate().filter(|(k, _)| n[*k] > 0).map(|(k, key)| (key.clone(), sum[k] / n[k] as f64)).collect()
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

/// A signature as JSON: {"name", "color"?, "source"?, "values": {"feature": value, …}}.
fn parse_one(s: &Value, starter: bool) -> Option<Signature> {
    let name: String = s["name"].as_str()?.trim().chars().take(60).collect();
    if name.is_empty() {
        return None;
    }
    let values: Vec<(String, f64)> = s["values"]
        .as_object()?
        .iter()
        .filter_map(|(k, v)| Some((feature_key(k, None), v.as_f64().filter(|x| x.is_finite())?)))
        .filter(|(k, _)| !k.is_empty())
        .take(2000)
        .collect();
    if values.is_empty() {
        return None;
    }
    Some(Signature {
        name,
        color: s["color"].as_str().filter(|c| hex(c)).unwrap_or("#888888").to_string(),
        source: s["source"].as_str().unwrap_or("").chars().take(120).collect(),
        starter,
        values,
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
            let new = if ps(p, "training").is_some() {
                from_training(s, p, source)?
            } else if p.get("points").is_some() {
                vec![from_points(s, p, source)?]
            } else {
                given(s, p, source)?
            };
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
    let mut labels = serde_json::Map::new();
    for sig in &sigs {
        for k in sig.features().into_keys() {
            let label = feature_label(&k);
            labels.entry(k).or_insert_with(|| json!(label));
        }
    }
    let mut v = json!({
        "signatures": sigs.iter().map(|s| s.to_json(true)).collect::<Vec<_>>(),
        "labels": labels,
        "kept": kept_at(),
    });
    if let Some(m) = said {
        v["message"] = json!(m);
    }
    Ok(v)
}

/// What an image gives: its periods, and how many band, index and metric features.
fn image_features(s: &Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    let inputs = Inputs::of(&r);
    let plan = Plan::new(&inputs.keys);
    let mut count = [0usize; 3];
    for k in &plan.keys {
        match kind_of(split_key(k).1) {
            Kind::Band => count[0] += 1,
            Kind::Index => count[1] += 1,
            Kind::Metric => count[2] += 1,
        }
    }
    let unread: Vec<&String> =
        inputs.keys.iter().filter(|k| kind_of(split_key(k).1) == Kind::Band && !BANDS.iter().any(|b| b.0 == split_key(k).1)).collect();
    Ok(json!({
        "periods": plan.periods().into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>(),
        "bands": count[0], "indices": count[1], "metrics": count[2],
        "default": default_kinds(&plan).iter().map(|k| k.word()).collect::<Vec<_>>(),
        "unread": unread,
    }))
}

/// Indices and metrics for a time series (an image with metrics), else bands.
fn default_kinds(plan: &Plan) -> Vec<Kind> {
    if plan.keys.iter().any(|k| kind_of(split_key(k).1) == Kind::Metric) { vec![Kind::Index, Kind::Metric] } else { vec![Kind::Band] }
}

/// Signatures given as values: {"name": {"feature": v}} or [{"name", "color"?, "values",
/// "bands"}], a list's bands named as `layer`'s (when given) or by their own names.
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
            Value::Object(m) => m.iter().filter_map(|(k, v)| Some((feature_key(k, None), v.as_f64().filter(|x| x.is_finite())?))).collect(),
            Value::Array(a) => {
                let names: Vec<String> =
                    it["bands"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
                let (keys, scales): (Vec<String>, Vec<f64>) = match &inputs {
                    Some(inp) if names.is_empty() => (inp.keys.clone(), inp.scales.clone()),
                    _ => {
                        let keys: Vec<String> = names.iter().map(|n| feature_key(n, None)).collect();
                        let band = inputs.as_ref().map_or(1.0, |x| x.band_scale);
                        let scales = keys.iter().map(|k| if kind_of(split_key(k).1) == Kind::Band { band } else { 1.0 }).collect();
                        (keys, scales)
                    }
                };
                if keys.len() != a.len() {
                    return Err(format!("'{name}' has {} values for {} bands", a.len(), keys.len()));
                }
                keys.into_iter().zip(a).zip(scales).filter_map(|((k, v), s)| Some((k, v.as_f64().filter(|x| x.is_finite())? * s))).collect()
            }
            _ => return Err(format!("'{name}' has no values")),
        };
        if values.is_empty() {
            return Err(format!("'{name}' has no values"));
        }
        let color = it["color"].as_str().filter(|c| hex(c)).map_or_else(|| colour_for(name, i), str::to_string);
        out.push(Signature {
            name: name.chars().take(60).collect(),
            color,
            source: source.clone().unwrap_or_default(),
            starter: false,
            values,
        });
    }
    Ok(out)
}

/// Each training class's mean features.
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
        .map(|(i, (class, px))| Signature {
            name: class.trim().chars().take(60).collect(),
            color: colour_for(class, i),
            source: source.clone(),
            starter: false,
            values: mean_features(&inputs, px),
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
    Ok(Signature {
        name: name.chars().take(60).collect(),
        color: ps(p, "color").filter(|c| hex(c)).map_or_else(|| colour_for(name, 0), str::to_string),
        source: source.unwrap_or_else(|| format!("{} ({} pixel{})", r.name, px.len(), if px.len() == 1 { "" } else { "s" })),
        starter: false,
        values: mean_features(&inputs, &px),
    })
}

// --------------------------------------------------------------------------------- CSV

/// The library as CSV: name, color, source, then a column a feature (as kept).
pub(crate) fn to_csv(sigs: &[Signature]) -> String {
    let mut keys: Vec<String> = Vec::new();
    for s in sigs {
        for (k, _) in &s.values {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    // Bands in order of wavelength first, then the rest as they came.
    keys.sort_by_key(|k| BANDS.iter().position(|b| b.0 == k).unwrap_or(BANDS.len()));
    let field = |t: &str| if t.contains([',', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() };
    let mut out = format!("name,color,source,{}\n", keys.iter().map(|k| field(k)).collect::<Vec<_>>().join(","));
    for s in sigs {
        let vals: Vec<String> = keys.iter().map(|k| s.value(k).map_or_else(String::new, |v| round(v).to_string())).collect();
        out.push_str(&format!("{},{},{},{}\n", field(&s.name), s.color, field(&s.source), vals.join(",")));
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

/// Signatures from CSV: a header naming the columns (name, optional color and source, then the
/// features: `Blue`, `B04`, `wet_NDVI`, `m03:ndvi`, …), a row a signature. A row's band values
/// above 1.5 are read as reflectance × 10,000.
pub(crate) fn from_csv(text: &str) -> Result<Vec<Signature>, String> {
    let mut lines = text.lines().map(|l| l.trim_start_matches('\u{feff}')).filter(|l| !l.trim().is_empty());
    let head = csv_row(lines.next().ok_or("the CSV is empty")?);
    let col = |n: &str| head.iter().position(|h| h.eq_ignore_ascii_case(n));
    let name_at = col("name").or_else(|| col("class")).ok_or("the CSV has no name column")?;
    let (color_at, source_at) = (col("color").or_else(|| col("colour")), col("source"));
    let columns: Vec<(usize, String)> = head
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != name_at && Some(*i) != color_at && Some(*i) != source_at)
        .map(|(i, h)| (i, feature_key(h, None)))
        .collect();
    if columns.len() < FEWEST {
        return Err(format!("the CSV has {} feature columns; signatures need at least {FEWEST}", columns.len()));
    }
    let is_band = |k: &str| kind_of(split_key(k).1) == Kind::Band;
    let mut out = Vec::new();
    for (row, line) in lines.enumerate() {
        let f = csv_row(line);
        let name = f.get(name_at).map(|s| s.trim()).filter(|s| !s.is_empty()).ok_or_else(|| format!("row {} has no name", row + 2))?;
        let mut values: Vec<(String, f64)> =
            columns.iter().filter_map(|(i, k)| Some((k.clone(), f.get(*i)?.parse::<f64>().ok().filter(|v| v.is_finite())?))).collect();
        if values.iter().any(|(k, v)| is_band(k) && *v > 1.5) {
            values.iter_mut().filter(|(k, _)| is_band(k)).for_each(|(_, v)| *v *= 1e-4);
        }
        if values.len() < FEWEST {
            return Err(format!("'{name}' has {} values; at least {FEWEST} are needed", values.len()));
        }
        let color = color_at.and_then(|i| f.get(i)).filter(|c| hex(c)).cloned().unwrap_or_else(|| colour_for(name, row));
        let source = source_at.and_then(|i| f.get(i)).cloned().unwrap_or_else(|| "Imported".into());
        out.push(Signature { name: name.chars().take(60).collect(), color, source, starter: false, values });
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

/// The root mean square difference over the values both have.
fn distance(a: &[f64], b: &[f64]) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for (x, y) in a.iter().zip(b) {
        if x.is_finite() && y.is_finite() {
            sum += (x - y).powi(2);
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

fn kinds_param(p: &Value, plan: &Plan) -> Result<Vec<Kind>, String> {
    let words: Vec<&str> = match p.get("features") {
        None | Some(Value::Null) => return Ok(default_kinds(plan)),
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        Some(_) => return Err("features is a list of bands, indices and metrics".into()),
    };
    let mut out = Vec::new();
    for w in words {
        out.push(match w {
            "bands" => Kind::Band,
            "indices" => Kind::Index,
            "metrics" => Kind::Metric,
            o => return Err(format!("features are bands, indices and metrics, not '{o}'")),
        });
    }
    if out.is_empty() {
        return Err("features is empty: give bands, indices or metrics".into());
    }
    Ok(out)
}

fn classify(s: &mut Session, p: &Value) -> CmdResult {
    let r = raster(s, p)?;
    r.require_coordinates()?;
    let inputs = Inputs::of(&r);
    let plan = Plan::new(&inputs.keys);
    let kinds = kinds_param(p, &plan)?;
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
            let f = s.features();
            (s, f)
        })
        .collect();
    let (kept, used, skipped) = choose(&image, with_features);
    if kept.len() < 2 {
        let words: Vec<&str> = kinds.iter().map(|k| k.word()).collect();
        let read: Vec<String> = image.iter().take(12).map(|k| feature_label(k)).collect();
        return Err(format!(
            "fewer than 2 signatures share {FEWEST} or more {} with {} (it gives {}): name its bands (Blue, Green, Red, NIR, SWIR1, SWIR2; dry1_Red or NDVI_2026-03 for a time series), compare other features, or save signatures from it",
            words.join(" and "),
            r.name,
            if read.is_empty() { "none".to_string() } else { read.join(", ") }
        ));
    }
    let at: Vec<usize> = used.iter().filter_map(|k| plan.find(k)).collect();
    let refs: Vec<Vec<f64>> = kept.iter().map(|(_, f)| used.iter().map(|k| f.get(k).copied().unwrap_or(f64::NAN)).collect()).collect();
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
    let n = r.width as usize * r.height as usize;
    let mut counts = vec![0usize; kept.len()];
    let mut unclassified = 0usize;
    let (mut px, mut feats, mut x) = (vec![0.0f64; inputs.keys.len()], Vec::new(), vec![0.0f64; at.len()]);
    let need = FEWEST.min(at.len());
    let data: Vec<f32> = (0..n)
        .map(|i| {
            inputs.pixel(&r, i, &mut px);
            if px.iter().all(|v| !v.is_finite()) {
                return NODATA;
            }
            plan.eval(&px, &mut feats);
            for (o, k) in x.iter_mut().zip(&at) {
                *o = feats.get(*k).copied().unwrap_or(f64::NAN);
            }
            if x.iter().filter(|v| v.is_finite()).count() < need {
                return NODATA;
            }
            let score = |s: &Vec<f64>| if method == "sam" { angle(&x, s) } else { distance(&x, s) };
            let (best, d) = refs.iter().enumerate().map(|(c, s)| (c, score(s))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            if limit.is_some_and(|l| d > l) {
                unclassified += 1;
                return 0.0;
            }
            counts[best] += 1;
            (best + 1) as f32
        })
        .collect();
    let out = name(p, format!("{}_library", r.name))?;
    let mut res = rasterops::derive(&r, &out, vec![data])?;
    if let Some(b) = res.bands.get_mut(0) {
        b.classes = std::iter::once(if limit.is_some() { "Unclassified".to_string() } else { String::new() })
            .chain(kept.iter().map(|(s, _)| s.name.clone()))
            .collect();
    }
    let mut v = super::imagery::add(s, res, true)?;
    let mut colors: serde_json::Map<String, Value> =
        kept.iter().enumerate().map(|(i, (s, _))| ((i + 1).to_string(), json!(s.color))).collect();
    if limit.is_some() {
        colors.insert("0".into(), json!("#000000"));
    }
    super::rslab::set_class_colors(s, &out, &colors)?;
    let total = (counts.iter().sum::<usize>() + unclassified).max(1) as f64;
    v["name"] = json!(out);
    v["method"] = json!(method);
    v["features"] = json!(used.iter().map(|k| feature_label(k)).collect::<Vec<_>>());
    v["kinds"] = json!(kinds.iter().map(|k| k.word()).collect::<Vec<_>>());
    v["scale"] = json!(inputs.band_scale);
    v["classes"] = json!(
        kept.iter()
            .zip(&counts)
            .enumerate()
            .map(|(i, ((s, _), c))| json!({"value": i + 1, "class": s.name, "color": s.color, "pixels": c, "percent": (*c as f64 / total * 1000.0).round() / 10.0}))
            .collect::<Vec<_>>()
    );
    if limit.is_some() {
        v["unclassified"] = json!({"pixels": unclassified, "percent": (unclassified as f64 / total * 1000.0).round() / 10.0});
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
    fn bands_are_known_by_name_and_wavelength() {
        assert_eq!(band_by_name("Red"), Some("red"));
        assert_eq!(band_by_name("SWIR 1"), Some("swir1"));
        assert_eq!(band_by_name("B8A"), Some("nir"));
        assert_eq!(band_by_name("nir08"), Some("nir"));
        assert_eq!(band_by_name("B04"), Some("red"));
        // Each Landsat numbers its bands its own way.
        assert_eq!(band_by_name("SR_B4"), None);
        assert_eq!(band_by_name("B4"), None);
        assert_eq!(band_by_wavelength(665.0), Some("red"));
        assert_eq!(band_by_wavelength(1610.0), Some("swir1"));
        assert_eq!(band_by_wavelength(1000.0), None);
    }

    #[test]
    fn time_series_band_names_give_their_period() {
        assert_eq!(feature_key("dry1_Red", None), "dry1:red");
        assert_eq!(feature_key("wet_NDVI", None), "wet:ndvi");
        assert_eq!(feature_key("NDVI_2026-03", None), "m03:ndvi");
        assert_eq!(feature_key("2025-09-15_B04", None), "m09:red");
        assert_eq!(feature_key("20260115 nir08", None), "m01:nir");
        assert_eq!(feature_key("NDVI Mar", None), "m03:ndvi");
        assert_eq!(feature_key("September_EVI", None), "m09:evi");
        assert_eq!(feature_key("maybe_Red", None), "maybe:red");
        assert_eq!(feature_key("ndvi_max", None), "periods:ndvi_max");
        assert_eq!(feature_key("months:ndvi_amp", None), "months:ndvi_amp");
        assert_eq!(feature_key("Blue", None), "blue");
        assert_eq!(feature_key("Band 1", Some(665.0)), "red");
        assert_eq!(feature_key("elevation", None), "elevation");
        assert_eq!(feature_label("m09:ndvi"), "NDVI (Sep)");
        assert_eq!(feature_label("months:ndvi_amp"), "NDVI amplitude (months)");
    }

    #[test]
    fn bands_give_indices_months_give_seasons_and_metrics() {
        let water = starters().into_iter().find(|s| s.name == "Water").unwrap().features();
        assert!((water["ndvi"] - (0.025 - 0.04) / 0.065).abs() < 1e-9, "{water:?}");
        assert!(water["mndwi"] > 0.5);
        let rice = starters().into_iter().find(|s| s.name == "Wet-season rice").unwrap().features();
        assert!((rice["months:ndvi_max"] - 0.75).abs() < 1e-9);
        assert!((rice["months:ndvi_amp"] - 0.55).abs() < 1e-9);
        // Its seasons: dry1 is December to February.
        assert!((rice["dry1:ndvi"] - (0.38 + 0.30 + 0.25) / 3.0).abs() < 1e-9);
        assert!(rice.contains_key("seasons:ndvi_amp"));
        // Two dates in one month are averaged.
        let plan = Plan::new(&["m01:ndvi".into(), "m01:ndvi".into(), "m02:ndvi".into()]);
        let mut out = Vec::new();
        plan.eval(&[0.2, 0.4, 0.5], &mut out);
        assert_eq!(plan.keys[0], "m01:ndvi");
        assert!((out[0] - 0.3).abs() < 1e-9);
    }

    #[test]
    fn the_angle_ignores_brightness() {
        let veg = [0.03, 0.06, 0.03, 0.4, 0.2, 0.1];
        let darker: Vec<f64> = veg.iter().map(|v| v * 0.5).collect();
        assert!(angle(&veg, &darker) < 1e-6);
        let soil = [0.09, 0.13, 0.17, 0.24, 0.32, 0.26];
        assert!(angle(&veg, &soil) > 20.0, "{}", angle(&veg, &soil));
    }

    #[test]
    fn csv_goes_out_and_back() {
        let sigs = starters();
        let csv = to_csv(&sigs);
        assert!(csv.starts_with("name,color,source,blue,green,red,nir,swir1,swir2,m01:ndvi,"), "{csv}");
        let back = from_csv(&csv).unwrap();
        assert_eq!(back.len(), sigs.len());
        assert_eq!(back[0].name, "Water");
        assert_eq!(back[0].value("nir"), Some(0.025));
        assert_eq!(back[0].value("m07:ndvi"), Some(-0.15));
        // Reflectance × 10,000, with band codes for headers; indices are left as they are.
        let s2 = from_csv("class,B02,B03,B04,B08,wet_NDVI\nPaddy,600,800,700,1200,0.6\n").unwrap();
        assert_eq!(s2[0].value("red"), Some(0.07));
        assert_eq!(s2[0].value("wet:ndvi"), Some(0.6));
        assert!(from_csv("name,blue\nA,0.1\n").is_err());
    }
}
