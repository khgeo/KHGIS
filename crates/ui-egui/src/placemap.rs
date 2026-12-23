//! Places by name, for the Dashboard's Map card: Cambodia's provinces, districts and communes (the
//! bundled boundaries as they are) found by their English or Khmer name, however it is commonly
//! spelt, or by their code; and a layer's own polygons. Each as triangles, to be filled.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use rustgis_engine::cmd::clean::near;
use rustgis_engine::sample;
use serde_json::Value;

/// A shape to fill and outline, in degrees or its layer's coordinates.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shape {
    pub pts: Vec<[f64; 2]>,
    pub tris: Vec<[u32; 3]>,
    pub rings: Vec<Vec<[f64; 2]>>,
    /// Least x and y, greatest x and y.
    pub bbox: [f64; 4],
}

type Ring = Vec<(f64, f64)>;

impl Shape {
    /// Of polygons, each its outer ring and its holes.
    pub fn of(polygons: impl IntoIterator<Item = Vec<Ring>>) -> Shape {
        let mut s = Shape { bbox: [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], ..Shape::default() };
        for mut rings in polygons {
            for r in &mut rings {
                if r.len() > 1 && r.first() == r.last() {
                    r.pop();
                }
                for (x, y) in r.iter() {
                    s.bbox = [s.bbox[0].min(*x), s.bbox[1].min(*y), s.bbox[2].max(*x), s.bbox[3].max(*y)];
                }
            }
            let Some((outer, holes)) = rings.split_first() else { continue };
            let start = s.pts.len() as u32;
            if let Some(tris) = rustgis_engine::geom::triangulate::triangulate(outer, holes) {
                s.tris.extend(tris.into_iter().map(|t| t.map(|i| start + i as u32)));
            }
            s.pts.extend(rings.iter().flatten().map(|(x, y)| [*x, *y]));
            s.rings.extend(rings.iter().map(|r| r.iter().map(|(x, y)| [*x, *y]).collect()));
        }
        s
    }

    fn of_feature(f: &Value) -> Shape {
        let ring = |r: &Value| -> Ring {
            r.as_array().into_iter().flatten().filter_map(|c| Some((c.get(0)?.as_f64()?, c.get(1)?.as_f64()?))).collect()
        };
        let polygon = |p: &Value| p.as_array().into_iter().flatten().map(ring).collect::<Vec<_>>();
        let g = &f["geometry"];
        match g["type"].as_str() {
            Some("Polygon") => Shape::of([polygon(&g["coordinates"])]),
            Some("MultiPolygon") => Shape::of(g["coordinates"].as_array().into_iter().flatten().map(polygon).collect::<Vec<_>>()),
            _ => Shape::default(),
        }
    }

    pub fn has(&self, x: f64, y: f64) -> bool {
        let b = self.bbox;
        if x < b[0] || x > b[2] || y < b[1] || y > b[3] {
            return false;
        }
        let at = |i: u32| self.pts.get(i as usize).copied().unwrap_or_default();
        self.tris.iter().any(|t| {
            let [a, b, c] = t.map(at);
            let side = |p: [f64; 2], q: [f64; 2]| (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]);
            let (d, e, f) = (side(a, b), side(b, c), side(c, a));
            d >= 0.0 && e >= 0.0 && f >= 0.0 || d <= 0.0 && e <= 0.0 && f <= 0.0
        })
    }
}

/// A province, district or commune.
pub(crate) struct Place {
    pub code: String,
    pub en: String,
    pub km: String,
    /// Its province's name, in English.
    pub province: String,
    feature: Value,
    shape: OnceLock<Arc<Shape>>,
}

impl Place {
    pub fn shape(&self) -> Arc<Shape> {
        self.shape.get_or_init(|| Arc::new(Shape::of_feature(&self.feature))).clone()
    }

    pub fn name(&self) -> &str {
        if crate::khdata::khmer() && !self.km.is_empty() { &self.km } else { &self.en }
    }

    /// Its names and code as [`key`] writes them.
    pub fn keys(&self) -> [String; 3] {
        [key(&self.en), key(&self.km), self.code.clone()]
    }
}

pub(crate) struct Level {
    pub places: Vec<Place>,
    by: HashMap<String, Vec<usize>>,
}

/// Provinces (0), districts (1) or communes (2). The communes come a moment after the app in a
/// browser: none until then.
pub(crate) fn level(n: usize) -> Option<&'static Level> {
    static ALL: [OnceLock<Level>; 3] = [const { OnceLock::new() }; 3];
    let slot = ALL.get(n)?;
    if let Some(l) = slot.get() {
        return Some(l);
    }
    let text = match n {
        0 => sample::CAMBODIA_PROVINCES,
        1 => sample::CAMBODIA_DISTRICTS,
        _ => sample::cambodia_communes(),
    };
    if text.is_empty() {
        return None;
    }
    let mut v: Value = serde_json::from_str(text).ok()?;
    let mut places = Vec::new();
    let mut by: HashMap<String, Vec<usize>> = HashMap::new();
    for f in v["features"].as_array_mut().into_iter().flatten().map(Value::take) {
        let s = |k: &str| f["properties"][k].as_str().unwrap_or("").to_string();
        let (en, km) = (s("name"), s("name_km"));
        let province = if n == 0 { en.clone() } else { s("province") };
        let p = Place { code: s("code"), en, km, province, shape: OnceLock::new(), feature: f };
        let at = places.len();
        for k in p.keys().into_iter().filter(|k| !k.is_empty()).collect::<BTreeSet<_>>() {
            by.entry(k).or_default().push(at);
        }
        places.push(p);
    }
    Some(slot.get_or_init(|| Level { places, by }))
}

/// The Tonle Sap, which the provinces' boundaries go round: drawn under them, so the country is
/// whole.
pub(crate) fn lake() -> &'static [Shape] {
    static LAKE: OnceLock<Vec<Shape>> = OnceLock::new();
    LAKE.get_or_init(|| {
        let v: Value = serde_json::from_str(sample::CAMBODIA_TONLESAP).unwrap_or(Value::Null);
        v["features"].as_array().into_iter().flatten().map(Shape::of_feature).collect()
    })
}

pub(crate) const WATER: egui::Color32 = egui::Color32::from_rgb(168, 208, 230);

/// Words before or after a place's name that aren't part of it.
const KINDS: [&str; 26] = [
    "រាជធានី",
    "ខេត្ត",
    "ស្រុក",
    "ក្រុង",
    "ខណ្ឌ",
    "សង្កាត់",
    "ឃុំ",
    "province",
    "district",
    "municipality",
    "commune",
    "capital",
    "city",
    "khaet",
    "khett",
    "khet",
    "srok",
    "krong",
    "khan",
    "sangkat",
    "khum",
    "town",
    "of",
    "the",
    "prov",
    "dist",
];

/// Provinces as they are also spelt, beside the bundled names.
const ALSO: [(&str, &str); 24] = [
    ("sihanoukville", "preahsihanouk"),
    ("kampongsom", "preahsihanouk"),
    ("phnumpenh", "phnompenh"),
    ("kaohkong", "kohkong"),
    ("kampongspueu", "kampongspeu"),
    ("kampongspoe", "kampongspeu"),
    ("kampongthum", "kampongthom"),
    ("kracheh", "kratie"),
    ("krachesh", "kratie"),
    ("mondolkiri", "mondulkiri"),
    ("mondulkiri", "mondulkiri"),
    ("ratanakkiri", "ratanakkiri"),
    ("ratanakiri", "ratanakkiri"),
    ("rattanakiri", "ratanakkiri"),
    ("rotanakiri", "ratanakkiri"),
    ("pousat", "pursat"),
    ("stoengtraeng", "stungtreng"),
    ("stuengtraeng", "stungtreng"),
    ("takaev", "takeo"),
    ("takev", "takeo"),
    ("otdarmeanchey", "oddarmeanchey"),
    ("otdarmeanchay", "oddarmeanchey"),
    ("bantaymeanchey", "banteaymeanchey"),
    ("tbongkhmum", "tboungkhmum"),
];

/// A name as names are compared: without case, spaces, marks and the word for what it is, Khmer
/// letters written two ways as one.
pub(crate) fn key(t: &str) -> String {
    let low = t.to_lowercase().replace(['\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}', '\u{17cd}', '\u{17cb}'], "");
    // កណ្ដាល and កណ្តាល.
    let low = low.replace("\u{17d2}\u{178a}", "\u{17d2}\u{178f}");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || "-_.,()/'’".contains(c))
        .filter(|w| !w.is_empty())
        .filter(|w| !KINDS.contains(w))
        .collect();
    let mut one = words.concat();
    if one.is_empty() {
        // Only the word itself: ក្រុង.
        one = low.split_whitespace().collect();
    }
    for k in KINDS.iter().take(7) {
        if let Some(rest) = one.strip_prefix(k).filter(|r| r.chars().count() >= 2) {
            return rest.to_string();
        }
    }
    let one = one.replace("kompong", "kampong");
    if !one.is_empty() && one.bytes().all(|b| b.is_ascii_digit()) && one.len() % 2 == 1 {
        // A code that lost its nought: 102 is 0102.
        return format!("0{one}");
    }
    ALSO.iter().find(|(a, _)| *a == one).map_or(one, |(_, b)| (*b).to_string())
}

/// The places of `level` a name may be.
fn found(level: &Level, k: &str) -> Vec<usize> {
    if k.is_empty() {
        return Vec::new();
    }
    if let Some(v) = level.by.get(k) {
        return v.clone();
    }
    // One letter otherwise, for one place alone.
    let chars: Vec<char> = k.chars().collect();
    if chars.len() < 6 || k.bytes().any(|b| b.is_ascii_digit()) {
        return Vec::new();
    }
    let mut all: Vec<usize> =
        level.by.iter().filter(|(n, _)| near(&n.chars().collect::<Vec<_>>(), &chars, 1)).flat_map(|(_, v)| v.clone()).collect();
    all.sort_unstable();
    all.dedup();
    if all.len() == 1 { all } else { Vec::new() }
}

/// The level most of `names` are places of, and the place of each. `within` is each one's province
/// where it is known, for a name two of them have. None where fewer than half are places.
pub(crate) fn places(names: &[String], within: &[String]) -> Option<(usize, Vec<Option<usize>>)> {
    let mut kinds: Vec<(String, String)> = Vec::with_capacity(names.len());
    for (i, n) in names.iter().enumerate() {
        kinds.push((key(n), within.get(i).map(|w| key(w)).unwrap_or_default()));
    }
    let different: BTreeSet<&(String, String)> = kinds.iter().filter(|k| !k.0.is_empty()).collect();
    if different.is_empty() {
        return None;
    }
    let provinces = level(0)?;
    let mut best: Option<(usize, usize, HashMap<&(String, String), usize>)> = None;
    for n in 0..3 {
        let Some(l) = level(n) else { continue };
        let mut at = HashMap::new();
        for k in &different {
            let mut all = found(l, &k.0);
            if all.len() > 1 && !k.1.is_empty() {
                let of: Vec<&str> = found(provinces, &k.1).iter().filter_map(|i| Some(provinces.places.get(*i)?.en.as_str())).collect();
                all.retain(|i| l.places.get(*i).is_some_and(|p| of.contains(&p.province.as_str())));
            }
            if let [one] = all[..] {
                at.insert(*k, one);
            }
        }
        if best.as_ref().is_none_or(|b| at.len() > b.1) {
            best = Some((n, at.len(), at));
        }
        if best.as_ref().is_some_and(|b| b.1 == different.len()) {
            break;
        }
    }
    let (n, count, at) = best?;
    (count * 2 >= different.len()).then(|| (n, kinds.iter().map(|k| at.get(k).copied()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(names: &[&str]) -> Option<(usize, Vec<Option<usize>>)> {
        places(&names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>(), &[])
    }

    #[test]
    fn provinces_are_found_however_they_are_written() {
        let names = [
            "ខេត្តកណ្តាល",
            "Kompong Speu",
            "Ratanakiri",
            "Phnom Penh Capital",
            "SIEM REAP",
            "Sihanoukville",
            "Takeo province",
            "ពោធិសាត់",
            "Nowhere",
        ];
        let (n, at) = of(&names).unwrap();
        let l = level(0).unwrap();
        let got: Vec<&str> = at.iter().map(|i| i.map_or("", |i| l.places[i].en.as_str())).collect();
        assert_eq!(n, 0);
        assert_eq!(got, ["Kandal", "Kampong Speu", "Ratanak Kiri", "Phnom Penh", "Siemreap", "Preah Sihanouk", "Takeo", "Pursat", ""]);
        // Every one by each of its names and its code.
        assert_eq!(l.places.len(), 25);
        for p in &l.places {
            for t in [&p.en, &p.km, &p.code] {
                let at = of(&[t]).unwrap().1[0].unwrap();
                assert_eq!(l.places[at].en, p.en, "{t}");
            }
        }
        assert!(of(&["Rice", "Maize", "Kandal"]).is_none());
    }

    #[test]
    fn districts_are_told_apart_by_their_province() {
        let (n, at) = of(&["Bati", "102", "Samraong", "Chhuk"]).unwrap();
        assert_eq!((n, at[2]), (1, None), "two provinces have a Samraong");
        let names = ["Samraong".to_string(), "Bati".to_string()];
        let (_, at) = places(&names, &["Takeo".to_string(), "Takeo".to_string()]).unwrap();
        let l = level(1).unwrap();
        assert!(at.iter().all(|i| i.is_some_and(|i| l.places[i].province == "Takeo")));
    }

    #[test]
    fn shapes_are_filled_whole() {
        for p in &level(0).unwrap().places {
            let s = p.shape();
            assert!(!s.tris.is_empty() && s.rings.iter().all(|r| r.len() > 2), "{}", p.en);
        }
        let at = |x: f64, y: f64| level(0).unwrap().places.iter().find(|p| p.shape().has(x, y)).map(|p| p.en.as_str());
        assert_eq!((at(104.92, 11.56), at(103.86, 13.36), at(100.5, 13.7)), (Some("Phnom Penh"), Some("Siemreap"), None));
    }
}
