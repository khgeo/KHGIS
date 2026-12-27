//! What Crop Monitor knows of crops and of satellite values: each crop's growth stages, the
//! vegetation indices, and a field's figures from an image.

use rustgis_engine::data::raster::{Crs, geotiff};
use rustgis_engine::geom::Coord;
use serde::{Deserialize, Serialize};

/// A crop: its name in Srae Monitor's files, its English name, the days it usually takes, and its
/// growth stages (each with the day after sowing it starts).
#[derive(Debug)]
pub(crate) struct Crop {
    pub id: &'static str,
    pub name: &'static str,
    pub days: i64,
    pub stages: &'static [(&'static str, i64)],
}

/// Usual lengths in Cambodia's conditions; a harvest date stretches or shrinks them.
pub(crate) const CROPS: [Crop; 9] = [
    Crop {
        id: "rice_wet",
        name: "Rice, wet season",
        days: 125,
        stages: &[
            ("Emergence", 0),
            ("Seedling", 8),
            ("Tillering", 25),
            ("Panicle initiation", 55),
            ("Heading and flowering", 80),
            ("Grain filling", 95),
            ("Maturity", 115),
        ],
    },
    Crop {
        id: "rice_dry",
        name: "Rice, dry season",
        days: 105,
        stages: &[
            ("Emergence", 0),
            ("Seedling", 7),
            ("Tillering", 20),
            ("Panicle initiation", 45),
            ("Heading and flowering", 65),
            ("Grain filling", 75),
            ("Maturity", 95),
        ],
    },
    Crop {
        id: "maize",
        name: "Maize",
        days: 115,
        stages: &[("Emergence", 0), ("Vegetative growth", 10), ("Flowering", 55), ("Grain filling", 70), ("Maturity", 100)],
    },
    Crop {
        id: "soybean",
        name: "Soybean",
        days: 95,
        stages: &[("Emergence", 0), ("Vegetative growth", 8), ("Flowering", 40), ("Pod filling", 55), ("Maturity", 85)],
    },
    Crop {
        id: "mungbean",
        name: "Mung bean",
        days: 70,
        stages: &[("Emergence", 0), ("Vegetative growth", 6), ("Flowering", 32), ("Pod filling", 42), ("Maturity", 60)],
    },
    Crop {
        id: "cassava",
        name: "Cassava",
        days: 300,
        stages: &[("Establishment", 0), ("Canopy growth", 60), ("Root bulking", 150), ("Maturity", 270)],
    },
    Crop {
        id: "sugarcane",
        name: "Sugarcane",
        days: 360,
        stages: &[("Germination", 0), ("Tillering", 40), ("Grand growth", 120), ("Ripening", 270)],
    },
    Crop {
        id: "vegetables",
        name: "Vegetables",
        days: 70,
        stages: &[("Emergence", 0), ("Vegetative growth", 10), ("Flowering", 35), ("Maturity", 55)],
    },
    Crop { id: "other", name: "Other crop", days: 0, stages: &[] },
];

/// The crop a field's text names: by its name in the files, in English, or in the interface's language.
pub(crate) fn crop_of(text: &str) -> Option<&'static Crop> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    let known = CROPS.iter().find(|c| c.id == t || c.name.to_lowercase() == t || tl_raw!(c.name).to_lowercase() == t);
    known.or_else(|| {
        let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
        let id = if has(&["rice", "paddy", "ស្រូវ"]) {
            if has(&["dry", "ប្រាំង"]) { "rice_dry" } else { "rice_wet" }
        } else if has(&["maize", "corn", "ពោត"]) {
            "maize"
        } else if has(&["soy", "សណ្តែកសៀង", "សណ្ដែកសៀង"]) {
            "soybean"
        } else if has(&["mung", "សណ្តែកបាយ", "សណ្ដែកបាយ"]) {
            "mungbean"
        } else if has(&["cassava", "ដំឡូងមី"]) {
            "cassava"
        } else if has(&["sugar", "អំពៅ"]) {
            "sugarcane"
        } else if has(&["vegetable", "បន្លែ"]) {
            "vegetables"
        } else {
            return None;
        };
        CROPS.iter().find(|c| c.id == id)
    })
}

/// Where a crop stands on a day.
#[derive(Debug, PartialEq)]
pub(crate) struct Stage {
    /// Days since sowing (negative before it), and the days to harvest in all.
    pub day: i64,
    pub total: i64,
    /// Each stage's name and first day.
    pub starts: Vec<(&'static str, i64)>,
    /// The stage it is in; `None` before sowing and after harvest.
    pub at: Option<usize>,
    /// The day of the harvest, given or expected.
    pub harvest: i64,
}

impl Stage {
    /// Ripening or harvested, when a falling index is as it should be.
    pub(crate) fn ripe(&self) -> bool {
        self.day >= self.total || self.at.is_some_and(|i| i + 1 == self.starts.len())
    }
}

pub(crate) fn stage(crop: &Crop, sowing: Option<i64>, harvest: Option<i64>, today: i64) -> Option<Stage> {
    let sown = sowing.filter(|_| crop.days > 0)?;
    let total = harvest.map(|h| h - sown).filter(|d| *d > 20).unwrap_or(crop.days);
    let starts: Vec<(&'static str, i64)> =
        crop.stages.iter().map(|(n, d)| (*n, (*d as f64 * total as f64 / crop.days as f64).round() as i64)).collect();
    let day = today - sown;
    let at = (day >= 0 && day < total).then(|| starts.iter().rposition(|(_, d)| *d <= day)).flatten();
    Some(Stage { day, total, starts, at, harvest: sown + total })
}

/// A vegetation index: its name, what it tells, the values it can have, the range it is drawn
/// over, the metres of the bands it is made of, and its colours.
pub(crate) struct Index {
    pub name: &'static str,
    pub tip: &'static str,
    valid: (f64, f64),
    pub range: (f64, f64),
    pixel: f64,
    ramp: &'static [(f32, [u8; 3])],
}

const VEGETATION: &[(f32, [u8; 3])] = &[
    (0.0, [166, 54, 3]),
    (0.15, [215, 96, 32]),
    (0.3, [244, 165, 66]),
    (0.42, [253, 219, 117]),
    (0.52, [217, 239, 139]),
    (0.62, [166, 217, 106]),
    (0.74, [102, 189, 99]),
    (0.86, [26, 152, 80]),
    (1.0, [0, 94, 47]),
];
const MOISTURE: &[(f32, [u8; 3])] = &[
    (0.0, [140, 81, 10]),
    (0.25, [216, 179, 101]),
    (0.45, [246, 232, 195]),
    (0.6, [199, 234, 229]),
    (0.78, [90, 180, 172]),
    (1.0, [1, 102, 94]),
];
const WATER: &[(f32, [u8; 3])] =
    &[(0.0, [120, 80, 40]), (0.4, [230, 220, 190]), (0.55, [180, 220, 240]), (0.75, [70, 140, 210]), (1.0, [8, 48, 140])];

pub(crate) const N: usize = 7;
pub(crate) const INDICES: [Index; N] = [
    Index { name: "NDVI", tip: "How green and dense the crop is", valid: (-1.0, 1.0), range: (-0.1, 0.95), pixel: 10.0, ramp: VEGETATION },
    Index {
        name: "EVI",
        tip: "Greenness that still tells dense crops apart",
        valid: (-1.0, 2.5),
        range: (-0.1, 0.9),
        pixel: 10.0,
        ramp: VEGETATION,
    },
    Index {
        name: "MSAVI",
        tip: "Greenness of a young crop, with bare soil between the plants",
        valid: (-1.0, 1.0),
        range: (-0.1, 0.9),
        pixel: 10.0,
        ramp: VEGETATION,
    },
    Index {
        name: "NDRE",
        tip: "Chlorophyll, by the red edge: nitrogen in a grown crop",
        valid: (-1.0, 1.0),
        range: (-0.05, 0.6),
        pixel: 20.0,
        ramp: VEGETATION,
    },
    Index { name: "ReCI", tip: "Chlorophyll in the leaves", valid: (-1.0, 30.0), range: (0.0, 5.0), pixel: 20.0, ramp: VEGETATION },
    Index { name: "NDMI", tip: "Water in the leaves", valid: (-1.0, 1.0), range: (-0.3, 0.5), pixel: 20.0, ramp: MOISTURE },
    Index { name: "NDWI", tip: "Standing water", valid: (-1.0, 1.0), range: (-0.6, 0.4), pixel: 10.0, ramp: WATER },
];

impl Index {
    pub(crate) fn colour(&self, v: f64) -> [u8; 3] {
        let t = (((v - self.range.0) / (self.range.1 - self.range.0)) as f32).clamp(0.0, 1.0);
        self.share(t)
    }

    /// The colour at `t` of its range, 0 to 1.
    pub(crate) fn share(&self, t: f32) -> [u8; 3] {
        let k = self.ramp.iter().position(|(at, _)| *at >= t).unwrap_or(self.ramp.len() - 1).max(1);
        let ((a, from), (b, to)) = (self.ramp[k - 1], self.ramp[k]);
        let s = ((t - a) / (b - a)).clamp(0.0, 1.0);
        std::array::from_fn(|i| (f32::from(from[i]) + (f32::from(to[i]) - f32::from(from[i])) * s) as u8)
    }
}

/// The bands an image is asked for, in order; the scene classes last.
pub(crate) const BANDS: [&str; 8] = ["B02", "B03", "B04", "B05", "B08", "B8A", "B11", "SCL"];

/// Index `i` of a pixel's reflectances, in [`BANDS`]' order.
fn index(i: usize, b: &[f64; 7]) -> Option<f64> {
    let [blue, green, red, edge, nir, nir2, swir] = *b;
    let nd = |a: f64, b: f64| (a - b) / (a + b);
    let v = match i {
        0 => nd(nir, red),
        1 => 2.5 * (nir - red) / (nir + 6.0 * red - 7.5 * blue + 1.0),
        2 => {
            let t = 2.0 * nir + 1.0;
            (t - (t * t - 8.0 * (nir - red)).max(0.0).sqrt()) / 2.0
        }
        3 => nd(nir, edge),
        4 => nir / edge - 1.0,
        5 => nd(nir2, swir),
        _ => nd(green, nir),
    };
    let (lo, hi) = INDICES[i].valid;
    (v.is_finite() && v >= lo && v <= hi).then_some(v)
}

pub(crate) type Ring = Vec<[f64; 2]>;

/// A satellite pixel a field takes part of: its middle (longitude, latitude), and the share of it
/// inside the field.
type Cell = ([f64; 2], f64);

/// The satellite pixels a field takes, at 10 m and at 20 m, and the grid to ask images on.
#[derive(Debug)]
pub(crate) struct Cells {
    ten: Vec<Cell>,
    twenty: Vec<Cell>,
    pub bbox: [f64; 4],
    pub size: (u32, u32),
}

/// The share of a pixel that must be inside a field for it to be the field's alone: the others
/// mix the crop with bunds, paths and the neighbours'.
const PURE: f64 = 0.75;
const MOST_CELLS: f64 = 250.0;

impl Cells {
    pub(crate) fn of(rings: &[Ring]) -> Option<Cells> {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in rings.iter().flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        if !b.iter().all(|v| v.is_finite()) || b[2] - b[0] > 2.0 || b[3] - b[1] > 2.0 {
            return None;
        }
        let (x, y) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let zone = (((x + 180.0) / 6.0).floor() as i64).rem_euclid(60) as u32 + 1;
        let utm = Crs::from_epsg(if y < 0.0 { 32700 } else { 32600 } + zone)?;
        let (to, back) = (Crs::LonLat.to(utm).ok()?, utm.to(Crs::LonLat).ok()?);
        let flat: Option<Vec<Ring>> =
            rings.iter().map(|r| r.iter().map(|p| to.point(Coord::new(p[0], p[1])).map(|c| [c.x, c.y])).collect()).collect();
        let flat = flat?;
        let cells = |pixel: f64| -> Option<Vec<Cell>> {
            let mut e = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for p in flat.iter().flatten() {
                e = [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])];
            }
            // A very large field is sampled, every so many pixels.
            let step = pixel * (((e[2] - e[0]).max(e[3] - e[1])) / (pixel * MOST_CELLS)).ceil().max(1.0);
            let (c0, r0) = ((e[0] / step).floor() as i64, (e[1] / step).floor() as i64);
            let (c1, r1) = ((e[2] / step).ceil() as i64, (e[3] / step).ceil() as i64);
            let mut out = Vec::new();
            for r in r0..r1 {
                for c in c0..c1 {
                    let (px, py) = (c as f64 * step, r as f64 * step);
                    let within = (0..25)
                        .filter(|k| {
                            let (i, j) = (f64::from(k % 5), f64::from(k / 5));
                            super::inside(&flat, px + (i + 0.5) * step / 5.0, py + (j + 0.5) * step / 5.0)
                        })
                        .count();
                    if within > 0 {
                        let m = back.point(Coord::new(px + step / 2.0, py + step / 2.0))?;
                        out.push(([m.x, m.y], within as f64 / 25.0));
                    }
                }
            }
            Some(out)
        };
        let (ten, twenty) = (cells(10.0)?, cells(20.0)?);
        // Asked a little wider, so the pixels at the edge are whole; at 5 m each satellite pixel's
        // middle falls in a cell of its own value.
        let lat = y.to_radians().cos().abs().max(0.05);
        let (dx, dy) = (30.0 / (111_320.0 * lat), 30.0 / 111_320.0);
        let bbox = [b[0] - dx, b[1] - dy, b[2] + dx, b[3] + dy];
        let side = |deg: f64, m: f64| deg * m;
        let (w, h) = (side(bbox[2] - bbox[0], 111_320.0 * lat), side(bbox[3] - bbox[1], 111_320.0));
        let cell = if w.max(h) <= 600.0 { 5.0 } else { (w.max(h) / 300.0).max(10.0) };
        let size = (((w / cell).ceil() as u32).max(2), ((h / cell).ceil() as u32).max(2));
        Some(Cells { ten, twenty, bbox, size })
    }

    /// How many 10 m pixels it takes, and how many of them are its alone.
    pub(crate) fn count(&self) -> (usize, usize) {
        (self.ten.len(), self.ten.iter().filter(|c| c.1 >= PURE).count())
    }
}

/// A field's figures on a date: each index's mean and the values a tenth of the field is below and
/// above; empty where cloudy.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Reading {
    /// The image, and what is added to its numbers to make them reflectance.
    pub item: String,
    pub offset: f64,
    /// The share of the field that was clear.
    pub clear: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mean: Vec<Option<f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub low: Vec<Option<f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub high: Vec<Option<f64>>,
}

impl Reading {
    pub(crate) fn value(&self, i: usize) -> Option<f64> {
        self.mean.get(i).copied().flatten().filter(|_| self.clear >= 0.5)
    }
}

/// An image over a field, as it came.
#[derive(Debug)]
pub(crate) struct Picture {
    pub size: (usize, usize),
    pub bbox: [f64; 4],
    bands: Vec<Vec<f32>>,
    offset: f64,
}

impl Picture {
    pub(crate) fn read(bytes: &[u8], bbox: [f64; 4], offset: f64) -> Result<Picture, String> {
        let img = geotiff::read(std::io::Cursor::new(bytes), "field").map_err(|e| e.to_string())?;
        let size = (img.width as usize, img.height as usize);
        if img.bands.len() < BANDS.len() || size.0 == 0 || size.1 == 0 {
            return Err("the image lacks some of its bands".into());
        }
        let bands: Vec<Vec<f32>> = img.bands.iter().take(BANDS.len()).map(|b| b.data.to_vec()).collect();
        Ok(Picture { size, bbox, bands, offset })
    }

    fn cell(&self, p: [f64; 2]) -> Option<usize> {
        let b = self.bbox;
        let (x, y) = ((p[0] - b[0]) / (b[2] - b[0]), (b[3] - p[1]) / (b[3] - b[1]));
        let (c, r) = ((x * self.size.0 as f64).floor(), (y * self.size.1 as f64).floor());
        (c >= 0.0 && r >= 0.0 && c < self.size.0 as f64 && r < self.size.1 as f64).then(|| r as usize * self.size.0 + c as usize)
    }

    /// The pixel's reflectances, unless it is empty, or cloud or its shadow.
    fn clear(&self, k: usize) -> Option<[f64; 7]> {
        let class = self.bands[7].get(k).copied()? as i64;
        // No data, saturated, cloud shadow, medium and high cloud, cirrus.
        if matches!(class, 0 | 1 | 3 | 8 | 9 | 10) {
            return None;
        }
        let mut out = [0.0; 7];
        for (o, band) in out.iter_mut().zip(&self.bands) {
            let v = f64::from(*band.get(k)?);
            if v <= 0.0 {
                return None;
            }
            *o = v * 0.0001 + self.offset;
        }
        Some(out)
    }

    /// Index `i` at a place.
    pub(crate) fn at(&self, i: usize, p: [f64; 2]) -> Option<f64> {
        index(i, &self.clear(self.cell(p)?)?)
    }

    /// The true colour of a place, clouds and all.
    pub(crate) fn colour(&self, p: [f64; 2]) -> Option<[u8; 3]> {
        let k = self.cell(p)?;
        let v = |b: usize| self.bands[b].get(k).map(|v| f64::from(*v) * 0.0001 + self.offset);
        let shade = |v: f64| ((v / 0.3).clamp(0.0, 1.0).powf(0.75) * 255.0) as u8;
        Some([shade(v(2)?), shade(v(1)?), shade(v(0)?)])
    }

    /// The field's figures: over the pixels that are its alone when three or more of those are
    /// clear, else over all it takes, each by the share inside it.
    pub(crate) fn figures(&self, cells: &Cells, item: &str) -> Reading {
        let mut r = Reading { item: item.to_string(), offset: self.offset, ..Reading::default() };
        let all: f64 = cells.ten.iter().map(|c| c.1).sum();
        let clear: f64 = cells.ten.iter().filter(|c| self.cell(c.0).and_then(|k| self.clear(k)).is_some()).map(|c| c.1).sum();
        r.clear = if all > 0.0 { (clear / all * 100.0).round() / 100.0 } else { 0.0 };
        if r.clear < 0.5 {
            return r;
        }
        let rounded = |v: f64| Some((v * 10_000.0).round() / 10_000.0);
        for (i, x) in INDICES.iter().enumerate() {
            let list = if x.pixel > 10.0 { &cells.twenty } else { &cells.ten };
            let mut v: Vec<(f64, f64)> = list.iter().filter_map(|(p, s)| Some((self.at(i, *p)?, *s))).collect();
            if v.iter().filter(|(_, s)| *s >= PURE).count() >= 3 {
                v.retain(|(_, s)| *s >= PURE);
                v.iter_mut().for_each(|x| x.1 = 1.0);
            }
            let weight: f64 = v.iter().map(|x| x.1).sum();
            if weight <= 0.0 {
                r.mean.push(None);
                r.low.push(None);
                r.high.push(None);
                continue;
            }
            r.mean.push(rounded(v.iter().map(|(v, s)| v * s).sum::<f64>() / weight));
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            let part = |share: f64| {
                let mut run = 0.0;
                v.iter()
                    .find(|(_, s)| {
                        run += s;
                        run >= share * weight
                    })
                    .or(v.last())
                    .and_then(|x| rounded(x.0))
            };
            r.low.push(part(0.1));
            r.high.push(part(0.9));
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_follow_the_dates_given() {
        let rice = crop_of("rice_wet").unwrap();
        let s = stage(rice, Some(100), None, 160).unwrap();
        assert_eq!((s.day, s.total, s.at.map(|i| s.starts[i].0), s.harvest), (60, 125, Some("Panicle initiation"), 225));
        // Harvested at 100 days, each stage is shorter.
        let s = stage(rice, Some(100), Some(200), 160).unwrap();
        assert_eq!((s.total, s.starts[3].1), (100, 44));
        assert_eq!(stage(rice, Some(100), None, 90).unwrap().at, None);
        assert!(stage(rice, Some(100), None, 220).unwrap().ripe());
        assert!(stage(rice, None, None, 90).is_none());
        assert_eq!(crop_of("ស្រូវប្រាំង").unwrap().id, "rice_dry");
    }

    #[test]
    fn a_fields_figures_leave_out_the_edge_and_clouds() {
        let m = 1.0 / 111_320.0;
        let (x, y) = (104.9, 11.5);
        let ring = vec![[x, y], [x + 60.0 * m, y], [x + 60.0 * m, y + 60.0 * m], [x, y + 60.0 * m], [x, y]];
        let cells = Cells::of(&[ring]).unwrap();
        let (n, own) = cells.count();
        assert!((36..=56).contains(&n) && (16..=36).contains(&own), "{n} {own}");
        let (w, h) = (cells.size.0 as usize, cells.size.1 as usize);
        // Green in the field, bare around it.
        let b = cells.bbox;
        let mut bands = vec![vec![1300.0_f32; w * h]; 8];
        for r in 0..h {
            for c in 0..w {
                let at = [b[0] + (c as f64 + 0.5) / w as f64 * (b[2] - b[0]), b[3] - (r as f64 + 0.5) / h as f64 * (b[3] - b[1])];
                let within = at[0] > x && at[0] < x + 60.0 * m && at[1] > y && at[1] < y + 60.0 * m;
                (bands[4][r * w + c], bands[7][r * w + c]) = (if within { 5000.0 } else { 1500.0 }, 4.0);
            }
        }
        let mut p = Picture { size: (w, h), bbox: b, bands, offset: -0.1 };
        let r = p.figures(&cells, "one");
        // (0.4 - 0.03) / (0.4 + 0.03)
        assert!((r.value(0).unwrap() - 0.8605).abs() < 1e-3, "{r:?}");
        assert_eq!(r.clear, 1.0);
        // Under cloud: nothing to say.
        p.bands[7].fill(9.0);
        let r = p.figures(&cells, "one");
        assert_eq!((r.clear, r.value(0)), (0.0, None));
        for i in &INDICES {
            assert_eq!(i.colour(i.range.0), i.ramp[0].1);
            assert_eq!(i.colour(i.range.1), i.ramp[i.ramp.len() - 1].1);
        }
    }
}
