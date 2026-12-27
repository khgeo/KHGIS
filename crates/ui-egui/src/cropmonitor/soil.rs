//! A field's soil: SoilGrids 2.0's figures (clay, sand, acidity, carbon, nitrogen, nutrient holding)
//! and Crocker's 1962 soil map, as the Srae Monitor web app keeps them for Cambodia; elsewhere
//! SoilGrids itself is asked. What they mean is after Srae Monitor's too. Kept with the project.

use std::sync::Arc;

use rustgis_engine::data::raster::{Raster, geotiff};
use rustgis_engine::geom::Coord;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::crop::Ring;
use super::{Field, take};
use crate::rslab::{Answer, fetch};
use crate::rssignal::inside;

pub(crate) const GRID: &str = "https://khgeo.github.io/srae-monitor/data/soil/soilgrids_cambodia.tif";
pub(crate) const TYPES: &str = "https://khgeo.github.io/srae-monitor/data/soil/soil_types_crocker1962.geojson";
/// The grid's bands, for the top 30 cm then the next 30, and what each is divided by.
const NAMES: [&str; 6] = ["clay", "sand", "phh2o", "soc", "nitrogen", "cec"];
const PER: [f64; 6] = [10.0, 10.0, 10.0, 10.0, 100.0, 10.0];
/// Where the grid is: 102.3 to 107.7 east, 10.3 to 14.75 north.
const COVERS: [f64; 4] = [102.3, 10.3, 107.7, 14.75];

/// One layer of the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Ground {
    /// In hundredths.
    pub clay: f64,
    pub sand: f64,
    pub ph: Option<f64>,
    /// g/kg.
    pub carbon: Option<f64>,
    pub nitrogen: Option<f64>,
    /// cmol(+)/kg.
    pub holding: Option<f64>,
}

impl Ground {
    pub(crate) fn silt(&self) -> f64 {
        (100.0 - self.clay - self.sand).max(0.0)
    }
    fn of(v: [Option<f64>; 6]) -> Option<Ground> {
        Some(Ground { clay: v[0]?, sand: v[1]?, ph: v[2], carbon: v[3], nitrogen: v[4], holding: v[5] })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Soil {
    pub top: Ground,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub under: Option<Ground>,
    /// Its name on Crocker's map.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
}

/// USDA's name for a texture.
pub(crate) fn texture(g: &Ground) -> &'static str {
    let (clay, sand, silt) = (g.clay, g.sand, g.silt());
    match () {
        () if silt + 1.5 * clay < 15.0 => "Sand",
        () if silt + 2.0 * clay < 30.0 => "Loamy sand",
        () if ((7.0..20.0).contains(&clay) && sand > 52.0) || (clay < 7.0 && silt < 50.0) => "Sandy loam",
        () if (7.0..27.0).contains(&clay) && (28.0..50.0).contains(&silt) && sand <= 52.0 => "Loam",
        () if silt >= 80.0 && clay < 12.0 => "Silt",
        () if silt >= 50.0 && clay < 27.0 => "Silt loam",
        () if (20.0..35.0).contains(&clay) && silt < 28.0 && sand > 45.0 => "Sandy clay loam",
        () if (27.0..40.0).contains(&clay) && sand > 20.0 => "Clay loam",
        () if (27.0..40.0).contains(&clay) => "Silty clay loam",
        () if clay >= 35.0 && sand > 45.0 => "Sandy clay",
        () if clay >= 40.0 && silt >= 40.0 => "Silty clay",
        () if clay >= 40.0 => "Clay",
        () => "Loam",
    }
}

pub(crate) fn acidity(ph: f64) -> &'static str {
    match ph {
        p if p < 4.5 => "Very strongly acid",
        p if p < 5.5 => "Strongly acid",
        p if p < 6.5 => "Slightly acid",
        p if p <= 7.5 => "Neutral",
        _ => "Alkaline",
    }
}

const LEVELS: [&str; 4] = ["Very low", "Low", "Medium", "High"];

fn level(v: f64, cuts: [f64; 3]) -> &'static str {
    LEVELS[cuts.iter().filter(|c| v >= **c).count()]
}
pub(crate) fn carbon(v: f64) -> &'static str {
    level(v, [6.0, 12.0, 20.0])
}
pub(crate) fn nitrogen(v: f64) -> &'static str {
    level(v, [0.5, 1.0, 2.0])
}
pub(crate) fn holding(v: f64) -> &'static str {
    level(v, [5.0, 15.0, 25.0])
}
fn low(word: Option<&str>) -> bool {
    word.is_some_and(|w| w == LEVELS[0] || w == LEVELS[1])
}

/// What a crop asks of the ground: the textures good for it and those that will do, and the
/// acidity it likes and stands.
struct Needs {
    crop: &'static str,
    name: &'static str,
    good: &'static [&'static str],
    fair: &'static [&'static str],
    ph: [f64; 4],
}

const MEDIUM: &[&str] = &["Loam", "Silt loam", "Clay loam", "Sandy clay loam", "Silty clay loam"];
const NEEDS: [Needs; 9] = [
    Needs {
        crop: "rice",
        name: "Rice",
        good: &["Clay", "Silty clay", "Silty clay loam", "Clay loam", "Sandy clay", "Silt loam", "Loam"],
        fair: &["Sandy clay loam", "Sandy loam", "Silt"],
        ph: [4.5, 5.0, 7.0, 7.8],
    },
    Needs {
        crop: "cassava",
        name: "Cassava",
        good: &["Sandy loam", "Loam", "Sandy clay loam", "Loamy sand"],
        fair: &["Clay loam", "Silt loam", "Sandy clay", "Sand"],
        ph: [4.5, 5.0, 7.0, 8.0],
    },
    Needs {
        crop: "maize",
        name: "Maize",
        good: MEDIUM,
        fair: &["Sandy loam", "Clay", "Silty clay", "Sandy clay", "Silt"],
        ph: [5.0, 5.5, 7.5, 8.0],
    },
    Needs {
        crop: "soybean",
        name: "Soybean",
        good: &["Loam", "Silt loam", "Clay loam", "Sandy clay loam", "Silty clay loam", "Sandy loam"],
        fair: &["Clay", "Silty clay", "Sandy clay", "Silt"],
        ph: [5.3, 6.0, 7.5, 8.0],
    },
    Needs {
        crop: "mungbean",
        name: "Mung bean",
        good: &["Loam", "Silt loam", "Clay loam", "Sandy clay loam", "Silty clay loam", "Sandy loam"],
        fair: &["Clay", "Silty clay", "Sandy clay", "Loamy sand"],
        ph: [5.3, 6.0, 7.5, 8.0],
    },
    Needs {
        crop: "sugarcane",
        name: "Sugarcane",
        good: &["Loam", "Silt loam", "Clay loam", "Sandy clay loam", "Silty clay loam", "Clay"],
        fair: &["Sandy loam", "Silty clay", "Sandy clay"],
        ph: [5.0, 5.5, 7.5, 8.5],
    },
    Needs {
        crop: "cashew",
        name: "Cashew",
        good: &["Sandy loam", "Loamy sand", "Sandy clay loam", "Loam"],
        fair: &["Sand", "Clay loam", "Silt loam"],
        ph: [4.5, 5.0, 6.5, 7.5],
    },
    Needs {
        crop: "rubber",
        name: "Rubber",
        good: &["Loam", "Clay loam", "Sandy clay loam", "Sandy loam", "Clay"],
        fair: &["Silty clay", "Silt loam", "Silty clay loam", "Sandy clay"],
        ph: [4.0, 4.5, 6.0, 6.8],
    },
    Needs {
        crop: "vegetables",
        name: "Vegetables",
        good: &["Loam", "Sandy loam", "Silt loam", "Sandy clay loam"],
        fair: &["Clay loam", "Silty clay loam", "Loamy sand"],
        ph: [5.5, 6.0, 7.0, 7.5],
    },
];

/// How a crop suits the topsoil: 0 well, 1 fairly, 2 poorly; and what is against it.
pub(crate) struct Suits {
    pub crop: &'static str,
    pub name: &'static str,
    pub how: usize,
    pub against: Vec<&'static str>,
}

pub(crate) const HOW: [&str; 3] = ["Suitable", "Fairly suitable", "Marginal"];

/// The crop as it is known here: rice of any season is rice.
pub(crate) fn crop_name(id: &str) -> &str {
    id.split('_').next().unwrap_or(id)
}

pub(crate) fn suits(g: &Ground) -> Vec<Suits> {
    let tex = texture(g);
    let poor = low(g.carbon.map(carbon)) && low(g.holding.map(holding));
    NEEDS
        .iter()
        .map(|n| {
            let mut against = Vec::new();
            let mut how = 0;
            if !n.good.contains(&tex) {
                against.push("texture");
                how = if n.fair.contains(&tex) { 1 } else { 2 };
            }
            if let Some(ph) = g.ph {
                let [a, b, c, d] = n.ph;
                if ph < b || ph > c {
                    against.push(if ph < b { "too acid" } else { "too alkaline" });
                    how = how.max(if ph >= a && ph <= d { 1 } else { 2 });
                }
            }
            if poor {
                against.push("low fertility");
                how = how.max(1);
            }
            Suits { crop: n.crop, name: n.name, how, against }
        })
        .collect()
}

/// What to do about the soil, for the crop growing.
pub(crate) fn advice(g: &Ground, crop: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    let tex = texture(g);
    let sandy = ["Sand", "Loamy sand", "Sandy loam"].contains(&tex);
    let heavy = ["Clay", "Silty clay", "Sandy clay"].contains(&tex);
    match g.ph {
        Some(p) if p < 4.5 || (p < 5.0 && !["rubber", "cashew"].contains(&crop)) => {
            out.push("Very acid: consider lime (dolomite) after a soil test, and varieties that stand acid soil.");
        }
        Some(p) if p > 7.5 => out.push("Alkaline: zinc and iron may be hard for the crop to take up."),
        _ => {}
    }
    if low(g.carbon.map(carbon)) {
        out.push("Little organic matter: add manure or compost, and keep the straw on the field instead of burning it.");
    }
    if low(g.nitrogen.map(nitrogen)) {
        out.push("Little nitrogen: plan enough nitrogen fertilizer, or grow beans in turn.");
    }
    if sandy {
        out.push(if crop == "rice" {
            "Sandy rice soil: water sinks away quickly, so keep the bunds sound and the field level."
        } else {
            "Light, sandy soil: it holds little water, so mulch, and split the fertilizer in small doses."
        });
    }
    if low(g.holding.map(holding)) {
        out.push("Nutrients wash out easily: give fertilizer little and often.");
    }
    if heavy && !["", "rice", "sugarcane"].contains(&crop) {
        out.push("Heavy clay: drain it well for upland crops, with ridges or raised beds.");
    }
    out
}

/// What a name on Crocker's map means, in a few words and in a line.
pub(crate) fn kind_means(name: &str) -> Option<(&'static str, &'static str)> {
    let s = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| s.contains(w));
    Some(match () {
        () if has(&["great lake"]) => ("lake bed", "The Great Lake's own bed, under water for much of the year."),
        () if has(&["cultural"]) => (
            "long-farmed rice soil",
            "Lowland soil changed by many years of rice growing: puddled above, dense below. Mostly rice; its fertility depends on how it is kept.",
        ),
        () if has(&["regur", "black"]) => (
            "black cracking clay",
            "Heavy dark clay that swells when wet and cracks when dry. Fertile: good for maize, beans and dry-season crops; hard to work, and water can stand on it.",
        ),
        () if has(&["latosol", "terra", "red earth"]) => (
            "deep red or brown soil",
            "Deep, well-drained red or brown soil, often on basalt. Suits rubber, cashew, pepper, fruit trees and upland crops; acid, and needs its nutrients kept up.",
        ),
        () if has(&["plinth"]) => (
            "soil over ironstone",
            "A hard ironstone (laterite) layer near the surface limits roots and drainage. Often poor: best for rice or crops that stand it.",
        ),
        () if has(&["podzol", "podsol"]) => (
            "sandy, acid, poor",
            "Sandy, acid, washed-out soil that holds little water and few nutrients. Needs organic matter and split fertilizer; cassava and cashew stand it.",
        ),
        () if has(&["planosol"]) => (
            "hard layer below, wet in season",
            "Light soil over a dense layer water passes slowly: wet in the rains and dry afterwards. Mostly used for rice.",
        ),
        () if has(&["hydromorph", "gley"]) => (
            "poorly drained rice soil",
            "Grey, poorly drained lowland soil, flooded part of the year: Cambodia's main rice soil, from poor to fairly fertile.",
        ),
        () if has(&["coastal", "mangrove", "marine"]) => (
            "coastal soil, may be salty",
            "Soil of the coast and river mouths, which can be salty or turn very acid. Test it for both before planting.",
        ),
        () if has(&["lithosol", "lithic", "rock", "mountain"]) => (
            "shallow and stony",
            "Shallow, stony soil of hills and mountains. Not for yearly crops: it washes away, so keep it under forest or trees.",
        ),
        () if has(&["alluv"]) => (
            "river soil, fertile",
            "Young soil left by rivers and lakes (the Mekong, the Tonle Sap). Fertile: suits rice, vegetables, maize and riverbank crops; it can flood.",
        ),
        () => return None,
    })
}

// ------------------------------------------------------------------------------ looking it up

/// The grid and the soil map, once read.
#[derive(Default)]
pub(crate) struct Sources {
    grid: Option<Arc<Raster>>,
    types: Option<Arc<Vec<(String, Vec<Vec<Ring>>)>>>,
    asked: Option<Asked>,
    pub failed: Option<String>,
}

struct Asked {
    key: String,
    rings: Arc<Vec<Ring>>,
    grid: Option<Answer>,
    types: Option<Answer>,
    /// SoilGrids itself, where the grid doesn't reach.
    far: Option<Answer>,
}

fn middle(rings: &[Ring]) -> [f64; 2] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in rings.iter().flatten() {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
}

fn covered(p: [f64; 2]) -> bool {
    p[0] > COVERS[0] && p[1] > COVERS[1] && p[0] < COVERS[2] && p[1] < COVERS[3]
}

impl Sources {
    pub(crate) fn busy(&self, key: &str) -> bool {
        self.asked.as_ref().is_some_and(|a| a.key == key)
    }
    pub(crate) fn waiting(&self) -> bool {
        self.asked.is_some()
    }
    /// Whether the grid is still to be downloaded for a field.
    pub(crate) fn downloads(&self, f: &Field) -> bool {
        self.grid.is_none() && covered(middle(&f.rings))
    }
    pub(crate) fn ask(&mut self, f: &Field) {
        self.failed = None;
        let p = middle(&f.rings);
        let mut a = Asked { key: f.key.clone(), rings: f.rings.clone(), grid: None, types: None, far: None };
        if covered(p) {
            a.grid = self.grid.is_none().then(|| fetch(GRID));
            a.types = self.types.is_none().then(|| fetch(TYPES));
        } else {
            a.far = Some(fetch(&far_url(p)));
        }
        self.asked = Some(a);
    }
    /// The soil of the field asked for, once all is here.
    pub(crate) fn poll(&mut self) -> Option<(String, Soil)> {
        let a = self.asked.as_mut()?;
        let mut wrong = None;
        if let Some(r) = a.grid.as_ref().and_then(take) {
            a.grid = None;
            match r.and_then(|b| geotiff::read(std::io::Cursor::new(&b[..]), "soil").map_err(|e| e.to_string())) {
                Ok(g) if g.band_count() >= 12 => self.grid = Some(Arc::new(g)),
                Ok(_) => wrong = Some("the soil grid has too few bands".to_string()),
                Err(e) => wrong = Some(e),
            }
        }
        if let Some(r) = a.types.as_ref().and_then(take) {
            a.types = None;
            // Without it the figures are still shown.
            self.types = r.ok().and_then(|b| kinds(&b)).map(Arc::new);
        }
        let mut soil = None;
        if let Some(r) = a.far.as_ref().and_then(take) {
            a.far = None;
            match r.and_then(|b| far(&b)) {
                Ok(s) => soil = Some(s),
                Err(e) => wrong = Some(e),
            }
        }
        if wrong.is_none() && (a.grid.is_some() || a.types.is_some() || a.far.is_some()) {
            return None;
        }
        let a = self.asked.take()?;
        if soil.is_none() && wrong.is_none() {
            soil = self.grid.as_ref().and_then(|g| under(g, &a.rings));
            if let (Some(s), Some(t)) = (&mut soil, &self.types) {
                s.kind = kind_at(t, middle(&a.rings));
            }
        }
        if soil.is_none() {
            self.failed = Some(wrong.unwrap_or_else(|| tl!("No soil figures here: water, or a town.").to_string()));
        }
        soil.map(|s| (a.key, s))
    }
}

fn kinds(b: &[u8]) -> Option<Vec<(String, Vec<Vec<Ring>>)>> {
    let v: Value = serde_json::from_slice(b).ok()?;
    let all = v["features"].as_array()?;
    Some(
        all.iter()
            .map(|f| (f["properties"]["name"].as_str().unwrap_or_default().to_string(), crate::rslab::polygons(&f["geometry"])))
            .collect(),
    )
}

/// The soil at a place. The map comes in metres, UTM zone 48 of the Indian 1960 datum, which over
/// Cambodia is WGS 84's moved by the same few hundred metres; in degrees it is taken as it is.
fn kind_at(types: &[(String, Vec<Vec<Ring>>)], p: [f64; 2]) -> String {
    use rustgis_engine::data::raster::Crs;
    let first = types.iter().flat_map(|t| t.1.iter().flatten().flatten()).next();
    let p = if first.is_some_and(|q| q[0].abs() > 360.0) {
        let there = Crs::from_epsg(32648).and_then(|c| Crs::LonLat.to(c).ok()).and_then(|to| to.point(Coord::new(p[0], p[1])));
        let Some(c) = there else { return String::new() };
        [c.x + 419.1, c.y - 323.5]
    } else {
        p
    };
    types.iter().find(|(_, polys)| polys.iter().any(|r| inside(r, p[0], p[1]))).map(|t| t.0.clone()).unwrap_or_default()
}

/// The means of the grid's cells whose middles are in the field, or of those it touches when none is.
fn under(g: &Raster, rings: &[Ring]) -> Option<Soil> {
    let cell = |p: [f64; 2]| g.pixel_at(Coord::new(p[0], p[1]));
    let mut cells: Vec<(i64, i64)> = rings.iter().flatten().filter_map(|p| cell(*p)).collect();
    let (c0, c1) = (cells.iter().map(|c| c.0).min()?, cells.iter().map(|c| c.0).max()?);
    let (r0, r1) = (cells.iter().map(|c| c.1).min()?, cells.iter().map(|c| c.1).max()?);
    let t = g.transform;
    let within: Vec<(i64, i64)> = (r0..=r1)
        .flat_map(|r| (c0..=c1).map(move |c| (c, r)))
        .filter(|(c, r)| {
            let p = t.to_world(*c as f64 + 0.5, *r as f64 + 0.5);
            inside(rings, p.x, p.y)
        })
        .collect();
    if within.is_empty() {
        cells.sort_unstable();
        cells.dedup();
    } else {
        cells = within;
    }
    let mean = |band: usize| {
        let v: Vec<f64> = cells.iter().filter_map(|(c, r)| g.value(band, *c, *r)).map(f64::from).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64 / PER[band % 6])
    };
    let ground = |from: usize| Ground::of([0, 1, 2, 3, 4, 5].map(|k| mean(from + k)));
    Some(Soil { top: ground(0)?, under: ground(6), kind: String::new() })
}

fn far_url(p: [f64; 2]) -> String {
    let props: String = NAMES.iter().map(|n| format!("&property={n}")).collect();
    let depths: String = ["0-5cm", "5-15cm", "15-30cm", "30-60cm"].iter().map(|d| format!("&depth={d}")).collect();
    format!("https://rest.isric.org/soilgrids/v2.0/properties/query?lon={:.5}&lat={:.5}&value=mean{props}{depths}", p[0], p[1])
}

fn far(b: &[u8]) -> Result<Soil, String> {
    let v: Value = serde_json::from_slice(b).map_err(|e| e.to_string())?;
    let (mut top, mut below) = ([None; 6], [None; 6]);
    for l in v["properties"]["layers"].as_array().into_iter().flatten() {
        let Some(k) = NAMES.iter().position(|n| Some(*n) == l["name"].as_str()) else { continue };
        let (mut sum, mut thick) = (0.0, 0.0);
        for d in l["depths"].as_array().into_iter().flatten() {
            let Some(m) = d["values"]["mean"].as_f64() else { continue };
            let w = match d["label"].as_str() {
                Some("0-5cm") => 5.0,
                Some("5-15cm") => 10.0,
                Some("15-30cm") => 15.0,
                Some("30-60cm") => {
                    below[k] = Some(m / PER[k]);
                    continue;
                }
                _ => continue,
            };
            (sum, thick) = (sum + m * w, thick + w);
        }
        top[k] = (thick > 0.0).then(|| sum / thick / PER[k]);
    }
    let top = Ground::of(top).ok_or_else(|| tl!("No soil figures here: water, or a town.").to_string())?;
    Ok(Soil { top, under: Ground::of(below), kind: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_soil_and_what_grows_on_it() {
        let g = |clay: f64, sand: f64| Ground { clay, sand, ..Ground::default() };
        for (c, s, name) in [
            (5.0, 92.0, "Sand"),
            (10.0, 65.0, "Sandy loam"),
            (20.0, 40.0, "Loam"),
            (15.0, 20.0, "Silt loam"),
            (30.0, 55.0, "Sandy clay loam"),
            (33.0, 35.0, "Clay loam"),
            (33.0, 10.0, "Silty clay loam"),
            (45.0, 10.0, "Silty clay"),
            (60.0, 20.0, "Clay"),
        ] {
            assert_eq!(texture(&g(c, s)), name, "{c} {s}");
        }
        let poor = Ground { clay: 12.0, sand: 70.0, ph: Some(4.8), carbon: Some(5.0), nitrogen: Some(0.4), holding: Some(6.0) };
        let all = suits(&poor);
        let of = |c: &str| all.iter().find(|s| s.crop == c).unwrap();
        assert_eq!((of("rice").how, of("rice").against.join(",")), (1, "texture,too acid,low fertility".to_string()));
        assert_eq!(of("maize").how, 2);
        assert_eq!(advice(&poor, crop_name("rice_dry")).len(), 5);
        assert_eq!((carbon(5.9), carbon(20.0), acidity(5.5)), ("Very low", "High", "Slightly acid"));
        assert_eq!(kind_means("Alluvial Lithosols").unwrap().0, "shallow and stony");
        assert_eq!(kind_means("Plinthite podzols").unwrap().0, "soil over ironstone");
        assert_eq!(kind_means("Grey Hydromorphics").unwrap().0, "poorly drained rice soil");
        // Every texture named is one there is.
        let names = [
            "Sand",
            "Loamy sand",
            "Sandy loam",
            "Loam",
            "Silt",
            "Silt loam",
            "Sandy clay loam",
            "Clay loam",
            "Silty clay loam",
            "Sandy clay",
            "Silty clay",
            "Clay",
        ];
        assert!(NEEDS.iter().flat_map(|n| n.good.iter().chain(n.fair)).all(|t| names.contains(t)));
    }

    /// The map is in metres of the Indian 1960 datum: found as in degrees all the same.
    #[test]
    fn a_place_on_the_old_soil_map() {
        // 104.99615, 11.76279 is 500000, 1300000 there.
        let square =
            |x: f64, y: f64, r: f64| vec![vec![vec![[x - r, y - r], [x + r, y - r], [x + r, y + r], [x - r, y + r], [x - r, y - r]]]];
        let old = vec![("Regurs".to_string(), square(500_000.0, 1_300_000.0, 5.0))];
        assert_eq!(kind_at(&old, [104.996_153, 11.762_787]), "Regurs");
        assert_eq!(kind_at(&old, [104.9964, 11.7628]), "");
        let degrees = vec![("Latosols".to_string(), square(104.9, 11.5, 0.01))];
        assert_eq!(kind_at(&degrees, [104.905, 11.505]), "Latosols");
    }

    #[test]
    fn soilgrids_answer_is_weighed_by_depth() {
        let layer = |n: &str, v: [i64; 4]| {
            let d = ["0-5cm", "5-15cm", "15-30cm", "30-60cm"];
            json!({"name": n, "depths": d.iter().zip(v).map(|(l, m)| json!({"label": l, "values": {"mean": m}})).collect::<Vec<_>>()})
        };
        let v = json!({"properties": {"layers": [layer("clay", [300, 300, 360, 400]), layer("sand", [400; 4]), layer("phh2o", [55; 4])]}});
        let s = far(v.to_string().as_bytes()).unwrap();
        assert!((s.top.clay - 33.0).abs() < 1e-9 && s.under.unwrap().clay == 40.0);
        assert_eq!((s.top.ph, s.top.carbon), (Some(5.5), None));
        assert!(far(br#"{"properties": {"layers": []}}"#).is_err());
        assert!(!covered([100.5, 13.7]) && covered([104.9, 11.5]));
    }
}
