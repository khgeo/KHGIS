//! LEE RS Lab's temporal signature panel, under the map: a pixel's or a training polygon's year
//! of Sentinel-2 indices (NDVI, LSWI, MNDWI) and Sentinel-1 radar (VV, VH), read date by date
//! from the Planetary Computer; the curve matched (dynamic time warping, so a field planted weeks
//! later still matches) with built-in reference curves of Cambodia's land covers and the user's
//! own; rice's flood-then-growth test; and a check of every training polygon against its label.
//! Two to six years can be read together: on one timeline (dragged across to zoom into a date
//! range), or each year over the others on one season's months, with a table of what each year
//! looked like and where it changed.

use std::collections::VecDeque;

use egui::{Color32, Ui, vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{Answer, Dataset, Scene, fetch, say};

/// The map pick that reads a pixel's year.
const PICK: &str = "rs_signal";
/// The reads at once.
const AT_ONCE: usize = 8;
/// The optical dates read a month (the clearest), and the most radar dates.
const PER_MONTH: usize = 3;
const MAX_RADAR: usize = 45;
/// The most years read together.
const MAX_YEARS: i32 = 6;
/// The years' colours when compared.
const YEAR_COLOURS: [Color32; MAX_YEARS as usize] = [
    Color32::from_rgb(158, 158, 158),
    Color32::from_rgb(121, 134, 203),
    Color32::from_rgb(0, 150, 136),
    Color32::from_rgb(251, 140, 0),
    Color32::from_rgb(216, 27, 96),
    Color32::from_rgb(46, 125, 50),
];
/// The most training polygons checked.
const MAX_CHECK: usize = 80;
/// Whose a read is: the panel's target, or a checked polygon (its index).
const PANEL: usize = usize::MAX;

/// The optical values kept for a date: the six bands' reflectance, then three indices.
const OPTICAL: [&str; 9] = ["Blue", "Green", "Red", "NIR", "SWIR1", "SWIR2", "NDVI", "LSWI", "MNDWI"];
const NDVI: usize = 6;
const LSWI: usize = 7;
const MNDWI: usize = 8;
/// The radar values kept: VV and VH, in decibels.
const RADAR: [&str; 2] = ["VV", "VH"];
const VH: usize = 1;

/// One date's values over the target: each value's mean and standard deviation over its clear
/// pixels, and the share of its pixels that were clear.
#[derive(Clone, Debug)]
pub struct Obs {
    pub day: i64,
    pub date: String,
    pub radar: bool,
    pub mean: Vec<f64>,
    pub sd: Vec<f64>,
}

/// What the panel reads: a pixel (3 × 3 around it) or a polygon.
#[derive(Clone, Debug)]
pub struct Target {
    pub label: String,
    /// The polygon's class (its training label), empty for a pixel.
    pub class: String,
    /// The polygon's row in the training layer.
    pub feature: Option<usize>,
    /// The polygon's rings (longitude, latitude); empty for a pixel.
    pub rings: Vec<Vec<[f64; 2]>>,
    pub bbox: [f64; 4],
}

impl Target {
    fn centre(&self) -> [f64; 2] {
        [(self.bbox[0] + self.bbox[2]) / 2.0, (self.bbox[1] + self.bbox[3]) / 2.0]
    }
}

/// A user's own reference curve: a class's monthly mean and spread of each value (`FEATURES`;
/// January first), from a pixel or a training polygon. Curves kept before the spreads were (NDVI
/// and VH only) are read too.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Curve {
    pub class: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mean: Vec<Vec<Option<f64>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sd: Vec<Vec<Option<f64>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ndvi: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vh: Vec<Option<f64>>,
}

/// One date to read: whose it is, its item's URL, and the box asked for.
#[derive(Clone)]
struct Read {
    who: usize,
    run: u64,
    radar: bool,
    date: String,
    url: String,
    scale: f64,
    offset: f64,
    bbox: [f64; 4],
}

/// A checked training polygon: what it was read as, and how it matched.
#[derive(Clone, Debug)]
pub struct CheckRow {
    pub target: Target,
    pub series: Vec<Obs>,
    /// Read (0 waiting for dates, 1 reading, 2 done).
    pub stage: u8,
    pub best: String,
    pub best_score: f64,
    /// The best score among the curves of the polygon's own label; `None` when no curve is of it.
    pub own: Option<f64>,
}

/// The panel's choices, what it read and the reads under way.
#[derive(Default)]
pub struct Signal {
    pub open: bool,
    /// The year whose agricultural year is read (0: the year of 1 Data's To date), and the month
    /// it starts (0: May, the wet season's start).
    pub year: i32,
    pub from_month: u32,
    /// The first year of a range read together (0 or not before `year`: that year alone).
    pub from_year: i32,
    /// Each year drawn over the others on one season's months, instead of along one timeline.
    pub overlay: bool,
    /// The value compared between years (its row in `lines`).
    pub overlay_value: usize,
    /// The year matched, tested for rice and kept as a reference (0: the last).
    pub focus: i32,
    /// The dates shown on the timeline (dragged across it), `None` all of them.
    zoom: Option<(i64, i64)>,
    /// Shows the bands instead of the indices and radar.
    pub bands: bool,
    /// Doesn't follow the training polygon drawn or selected.
    pub no_follow: bool,
    /// Shown under the map rather than in the Console.
    pub under_map: bool,
    pub target: Option<Target>,
    pub series: Vec<Obs>,
    pub library: Vec<Curve>,
    /// The weights of the indices, the radar and the bands in matching; `None` until set.
    pub weights: Option<[f64; 3]>,
    pub checks: Vec<CheckRow>,
    run: u64,
    /// The searches under way (radar or not), their box, and the dates found.
    searches: Vec<(bool, Answer)>,
    search_box: Option<[f64; 4]>,
    window: (String, String),
    found: Vec<(bool, Scene)>,
    /// Who waits for the dates.
    waiting: Vec<usize>,
    queue: VecDeque<Read>,
    running: Vec<(Read, Answer)>,
    /// The training layer's rows and first selected row last seen (to follow them).
    seen: (usize, Option<usize>),
    /// Dates read, and cloudy or empty ones skipped, for the panel's target.
    read: usize,
    skipped: usize,
}

impl Signal {
    fn busy(&self) -> bool {
        !self.searches.is_empty() || !self.queue.is_empty() || !self.running.is_empty()
    }
    fn year_of(&self, end: &str) -> i32 {
        if self.year > 0 {
            return self.year;
        }
        let y = end.get(..4).and_then(|y| y.parse::<i32>().ok()).unwrap_or(2025);
        // The agricultural year that ended by then.
        if self.start_month() > 1 { y - 1 } else { y }
    }
    /// The first and last years read (agricultural years, each starting in `start_month`).
    fn years(&self, end: &str) -> (i32, i32) {
        let last = self.year_of(end);
        let first = if self.from_year > 0 && self.from_year < last { self.from_year.max(last - MAX_YEARS + 1) } else { last };
        (first, last)
    }
    /// The year matched, tested and kept as a reference.
    fn focus_year(&self, end: &str) -> i32 {
        let (first, last) = self.years(end);
        if (first..=last).contains(&self.focus) { self.focus } else { last }
    }
    /// All the years read: their first day and the day after their last, as dates and day numbers.
    fn range(&self, end: &str) -> ((String, String), (i64, i64)) {
        let (first, last) = self.years(end);
        let ((a, _), (d0, _)) = window(first, self.start_month());
        let ((_, b), (_, d1)) = window(last, self.start_month());
        ((a, b), (d0, d1))
    }
    fn weights(&self) -> [f64; 3] {
        self.weights.unwrap_or(WEIGHTS)
    }
    fn start_month(&self) -> u32 {
        if (1..=12).contains(&self.from_month) { self.from_month } else { 5 }
    }
}

// ------------------------------------------------------------------------------------ dates

/// Days since 1970-01-01 of a civil date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The day number of "YYYY-MM-DD…".
pub(crate) fn day_of(date: &str) -> Option<i64> {
    let y = date.get(..4)?.parse().ok()?;
    let m = date.get(5..7)?.parse().ok()?;
    let d = date.get(8..10)?.parse().ok()?;
    Some(days(y, m, d))
}

/// The month (1 to 12) of "YYYY-MM-DD…".
fn month_of(date: &str) -> Option<usize> {
    date.get(5..7)?.parse().ok().filter(|m| (1..=12).contains(m))
}

/// The agricultural year: its first day and the day after its last, as dates and day numbers.
fn window(year: i32, month: u32) -> ((String, String), (i64, i64)) {
    let (y, m) = (i64::from(year), i64::from(month));
    let start = format!("{year:04}-{month:02}-01");
    // A year on: January to December, or May to the next April.
    let last = days(y + 1, m, 1) - 1;
    let end = civil(last);
    ((start, end), (days(y, m, 1), last + 1))
}

/// The civil date of a day number.
pub(crate) fn civil(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub(crate) const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

// ---------------------------------------------------------------------------- the targets

pub(crate) fn inside(rings: &[Vec<[f64; 2]>], x: f64, y: f64) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + n - 1) % n]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                odd = !odd;
            }
        }
    }
    odd
}

fn pixel_target(lon: f64, lat: f64) -> Target {
    // 3 × 3 pixels of 10 m around it.
    let dy = 15.0 / 111_320.0;
    let dx = dy / lat.to_radians().cos().abs().max(0.1);
    Target {
        label: crate::i18n::fmt("Pixel at {lat}, {lon}", &[("lat", &format!("{lat:.5}")), ("lon", &format!("{lon:.5}"))]),
        class: String::new(),
        feature: None,
        rings: Vec::new(),
        bbox: [lon - dx, lat - dy, lon + dx, lat + dy],
    }
}

/// The training layer's polygons, each a target (with its class).
fn training_targets(app: &RustGisApp) -> Vec<Target> {
    let st = &app.ui.rslab;
    let Some(l) = app.session.map().layer_by_name(&st.training) else { return Vec::new() };
    let fi = l.dataset.field_index(if st.class_field.is_empty() { "name" } else { &st.class_field });
    l.dataset
        .features
        .rows()
        .enumerate()
        .filter_map(|(i, f)| {
            let rustgis_engine::data::Geometry::Polygon(polys) = f.geometry()? else { return None };
            let rings: Vec<Vec<[f64; 2]>> = polys.iter().flatten().map(|r| r.iter().map(|c| [c.x, c.y]).collect()).collect();
            let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for p in rings.iter().flatten() {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
            }
            if !b[0].is_finite() {
                return None;
            }
            let class = fi.map(|k| f.value(k).to_string()).filter(|s| s != "NULL").unwrap_or_default();
            let label = crate::i18n::fmt("Polygon {n}: {class}", &[("n", &(i + 1).to_string()), ("class", &class)]);
            Some(Target { label, class, feature: Some(i), rings, bbox: b })
        })
        .collect()
}

// ---------------------------------------------------------------------------- reading

/// Reads `target`'s year for the panel.
pub(crate) fn load(app: &mut RustGisApp, target: Target) {
    let s = &mut app.ui.rslab.signal;
    s.open = true;
    s.run += 1;
    s.series.clear();
    s.read = 0;
    s.skipped = 0;
    s.queue.retain(|r| r.who != PANEL);
    s.running.retain(|r| r.0.who != PANEL);
    s.waiting.retain(|w| *w != PANEL);
    s.zoom = None;
    let need = target.bbox;
    s.target = Some(target);
    want(app, PANEL, need);
}

/// Reads every training polygon's year and checks it against its label.
fn check_all(app: &mut RustGisApp) {
    let targets: Vec<Target> = training_targets(app).into_iter().take(MAX_CHECK).collect();
    if targets.is_empty() {
        return say(app, false, tl!("Draw training polygons in 3 Classify (card 4) first.").to_string());
    }
    let s = &mut app.ui.rslab.signal;
    s.queue.retain(|r| r.who == PANEL);
    s.running.retain(|r| r.0.who == PANEL);
    s.waiting.retain(|w| *w == PANEL);
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for t in &targets {
        b = [b[0].min(t.bbox[0]), b[1].min(t.bbox[1]), b[2].max(t.bbox[2]), b[3].max(t.bbox[3])];
    }
    s.checks = targets
        .into_iter()
        .map(|target| CheckRow { target, series: Vec::new(), stage: 0, best: String::new(), best_score: 0.0, own: None })
        .collect();
    s.waiting.extend(0..s.checks.len());
    let n = s.checks.len();
    if n > 0 {
        want(app, 0, b);
        // `want` queued index 0 a second time when the dates were found already.
        app.ui.rslab.signal.waiting.dedup();
    }
}

/// Makes sure the dates over `need` are found (searching when not), then queues `who`'s reads.
fn want(app: &mut RustGisApp, who: usize, need: [f64; 4]) {
    let end = app.ui.rslab.end.clone();
    let s = &mut app.ui.rslab.signal;
    let ((start, stop), _) = s.range(&end);
    let (first, last) = s.years(&end);
    let covers = |b: Option<[f64; 4]>| b.is_some_and(|b| b[0] <= need[0] && b[1] <= need[1] && b[2] >= need[2] && b[3] >= need[3]);
    if s.window == (start.clone(), stop.clone()) && covers(s.search_box) {
        if s.searches.is_empty() {
            let waiting: Vec<usize> = std::mem::take(&mut s.waiting);
            enqueue(app, who);
            for w in waiting.into_iter().filter(|w| *w != who) {
                enqueue(app, w);
            }
        } else if !s.waiting.contains(&who) {
            s.waiting.push(who);
        }
        return;
    }
    if !s.waiting.contains(&who) {
        s.waiting.push(who);
    }
    // A new search over the area wanted (and the last one's, so both are served).
    let mut b = need;
    if s.window == (start.clone(), stop.clone())
        && let Some(o) = s.search_box
    {
        b = [b[0].min(o[0]), b[1].min(o[1]), b[2].max(o[2]), b[3].max(o[3])];
    }
    s.window = (start.clone(), stop.clone());
    s.search_box = Some(b);
    s.found.clear();
    // A search a year, each within the catalogue's 200 items an answer.
    s.searches = (first..=last)
        .flat_map(|y| {
            let ((a, z), _) = window(y, s.start_month());
            [
                (false, fetch(&crate::rslab::search_url(Dataset::Sentinel2, b, &a, &z, 70.0))),
                (true, fetch(&crate::rslab::search_url(Dataset::Sentinel1, b, &a, &z, 100.0))),
            ]
        })
        .collect();
}

/// Queues the reads of `who`'s dates: the clearest few optical dates a month, and the radar ones.
fn enqueue(app: &mut RustGisApp, who: usize) {
    let end = app.ui.rslab.end.clone();
    let s = &mut app.ui.rslab.signal;
    // The panel reads every year; a checked polygon only the year matched.
    let (first, last) = s.years(&end);
    let years = (last - first + 1).max(1) as usize;
    let (_, (d0, d1)) = if who == PANEL { s.range(&end) } else { window(s.focus_year(&end), s.start_month()) };
    let within = |sc: &Scene| day_of(&sc.date).is_some_and(|d| d >= d0 && d < d1);
    // Fewer dates a month, and radar dates a year, the more years are read.
    let (per_month, radar_cap) = match if who == PANEL { years } else { 1 } {
        1 => (PER_MONTH, MAX_RADAR),
        2 | 3 => (2, 30 * years),
        _ => (1, 24 * years),
    };
    let target = if who == PANEL { s.target.clone() } else { s.checks.get(who).map(|c| c.target.clone()) };
    let Some(target) = target else { return };
    let c = target.centre();
    let covering = |sc: &Scene| -> Option<String> {
        let ring_item = sc.footprints.iter().enumerate().find(|(_, f)| inside(std::slice::from_ref(f), c[0], c[1])).map(|(k, _)| k);
        let k = match ring_item {
            Some(k) => sc.owners.get(k).copied().unwrap_or(k),
            None if sc.footprints.is_empty() => 0,
            None => return None,
        };
        sc.items.get(k).cloned()
    };
    let mut optical: Vec<(&Scene, String)> =
        s.found.iter().filter(|f| !f.0 && within(&f.1)).filter_map(|f| Some((&f.1, covering(&f.1)?))).collect();
    optical.sort_by(|a, b| a.0.cloud.total_cmp(&b.0.cloud));
    // The clearest few of each month of each year.
    let mut counted: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    optical.retain(|(sc, _)| {
        let Some(key) = sc.date.get(..7) else { return false };
        let n = counted.entry(key.to_string()).or_default();
        *n += 1;
        *n <= per_month
    });
    let mut radar: Vec<(&Scene, String)> =
        s.found.iter().filter(|f| f.0 && within(&f.1)).filter_map(|f| Some((&f.1, covering(&f.1)?))).collect();
    radar.sort_by(|a, b| a.0.date.cmp(&b.0.date));
    radar.dedup_by(|a, b| a.0.date == b.0.date);
    if radar.len() > radar_cap {
        let step = radar.len() as f64 / radar_cap as f64;
        radar = (0..radar_cap).filter_map(|i| radar.get((i as f64 * step) as usize).cloned()).collect();
    }
    // The box asked for: the target's, at 10 m (at most 48 × 48 cells).
    let b = target.bbox;
    let lat = c[1].to_radians().cos().abs().max(0.1);
    let cells = |deg: f64, m: f64| ((deg * m / 10.0).ceil() as u32).clamp(1, 48);
    let (w, h) = if target.rings.is_empty() { (3, 3) } else { (cells(b[2] - b[0], 111_320.0 * lat), cells(b[3] - b[1], 111_320.0)) };
    let run = s.run;
    let mut reads: Vec<Read> = Vec::new();
    for (radar, list) in [(false, &optical), (true, &radar)] {
        let ds = if radar { Dataset::Sentinel1 } else { Dataset::Sentinel2 };
        for (sc, item) in list {
            reads.push(Read {
                who,
                run,
                radar,
                date: sc.date.clone(),
                url: crate::rslab::image_url_with(ds, item, b, w, h, !radar, None),
                scale: sc.scale,
                offset: sc.offset,
                bbox: b,
            });
        }
    }
    reads.sort_by(|a, b| a.date.cmp(&b.date));
    if let Some(row) = s.checks.get_mut(who) {
        row.stage = if reads.is_empty() { 2 } else { 1 };
    }
    s.queue.extend(reads);
}

/// One date's values over the target, from its GeoTIFF; `None` when cloudy or empty there.
fn values(bytes: &[u8], r: &Read, rings: &[Vec<[f64; 2]>]) -> Option<Obs> {
    let img = rustgis_engine::data::raster::geotiff::read(std::io::Cursor::new(bytes), "signal").ok()?;
    let (w, h) = (img.width as usize, img.height as usize);
    let want_bands = if r.radar { 2 } else { 7 };
    if img.bands.len() < want_bands || w == 0 || h == 0 {
        return None;
    }
    let band = |k: usize, i: usize| f64::from(img.bands[k].data.get(i).copied().unwrap_or(0.0));
    let n_out = if r.radar { RADAR.len() } else { OPTICAL.len() };
    let (mut sum, mut sq) = (vec![0.0; n_out], vec![0.0; n_out]);
    let (mut clear, mut all) = (0usize, 0usize);
    for row in 0..h {
        for col in 0..w {
            let x = r.bbox[0] + (r.bbox[2] - r.bbox[0]) * (col as f64 + 0.5) / w as f64;
            let y = r.bbox[3] - (r.bbox[3] - r.bbox[1]) * (row as f64 + 0.5) / h as f64;
            if !rings.is_empty() && !inside(rings, x, y) {
                continue;
            }
            all += 1;
            let i = row * w + col;
            let v: Vec<f64> = if r.radar {
                let (vv, vh) = (band(0, i), band(1, i));
                if !(vv > 0.0 && vh > 0.0 && vv.is_finite() && vh.is_finite()) {
                    continue;
                }
                vec![10.0 * vv.log10(), 10.0 * vh.log10()]
            } else {
                let dn: Vec<f64> = (0..6).map(|k| band(k, i)).collect();
                // Scene classes: no data, saturated, cloud shadow, medium and high cloud, cirrus.
                let scl = band(6, i) as i64;
                if dn.iter().any(|d| *d <= 0.0) || matches!(scl, 0 | 1 | 3 | 8 | 9 | 10) {
                    continue;
                }
                let refl: Vec<f64> = dn.iter().map(|d| d * r.scale + r.offset).collect();
                let nd = |a: f64, b: f64| if (a + b).abs() > 1e-9 { (a - b) / (a + b) } else { 0.0 };
                let mut v = refl.clone();
                v.push(nd(refl[3], refl[2]));
                v.push(nd(refl[3], refl[4]));
                v.push(nd(refl[1], refl[4]));
                v
            };
            clear += 1;
            for (k, x) in v.iter().enumerate() {
                sum[k] += x;
                sq[k] += x * x;
            }
        }
    }
    // A point read is always "inside"; a polygon too small for a cell takes the whole box.
    if all == 0 && !rings.is_empty() {
        return values(bytes, r, &[]);
    }
    if clear == 0 || (clear as f64) < 0.5 * all as f64 {
        return None;
    }
    let n = clear as f64;
    let mean: Vec<f64> = sum.iter().map(|s| s / n).collect();
    let sd: Vec<f64> = sq.iter().zip(&mean).map(|(q, m)| (q / n - m * m).max(0.0).sqrt()).collect();
    Some(Obs { day: day_of(&r.date)?, date: r.date.get(..10).unwrap_or(r.date.as_str()).to_string(), radar: r.radar, mean, sd })
}

/// Lands the searches and the reads, starts the next ones, follows the training polygons and the
/// map pick.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let point = app.workflow.pick.as_mut().filter(|p| p.purpose == PICK && !p.points.is_empty()).map(|p| p.points.remove(0));
    if let Some(c) = point {
        load(app, pixel_target(c.x, c.y));
        ctx.request_repaint();
    }
    follow(app);
    if !app.ui.rslab.signal.busy() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    // The searches.
    let mut i = 0;
    while i < app.ui.rslab.signal.searches.len() {
        let landed = app.ui.rslab.signal.searches[i].1.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(r) = landed else {
            i += 1;
            continue;
        };
        let (radar, _) = app.ui.rslab.signal.searches.remove(i);
        let ds = if radar { Dataset::Sentinel1 } else { Dataset::Sentinel2 };
        match r.and_then(|b| crate::rslab::scenes(ds, &b)) {
            Ok(found) => app.ui.rslab.signal.found.extend(found.into_iter().map(|s| (radar, s))),
            // No radar (or optical) dates there is not a failure of the other.
            Err(e) => say(app, false, e),
        }
        if app.ui.rslab.signal.searches.is_empty() {
            for who in std::mem::take(&mut app.ui.rslab.signal.waiting) {
                enqueue(app, who);
            }
        }
    }
    // The reads landed.
    let mut i = 0;
    while i < app.ui.rslab.signal.running.len() {
        let landed = app.ui.rslab.signal.running[i].1.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(r) = landed else {
            i += 1;
            continue;
        };
        let (read, _) = app.ui.rslab.signal.running.remove(i);
        let s = &mut app.ui.rslab.signal;
        let rings = if read.who == PANEL {
            s.target.as_ref().map(|t| t.rings.clone())
        } else {
            s.checks.get(read.who).map(|c| c.target.rings.clone())
        };
        let obs = r.ok().and_then(|b| values(&b, &read, rings.as_deref().unwrap_or(&[])));
        if read.who == PANEL {
            if read.run == s.run {
                match obs {
                    Some(o) => {
                        s.read += 1;
                        let at = s.series.partition_point(|x| x.day < o.day || (x.day == o.day && !x.radar && o.radar));
                        s.series.insert(at, o);
                    }
                    None => s.skipped += 1,
                }
            }
        } else if let Some(row) = s.checks.get_mut(read.who)
            && let Some(o) = obs
        {
            let at = row.series.partition_point(|x| x.day < o.day);
            row.series.insert(at, o);
        }
    }
    // Checked polygons whose reads are all in.
    let library = references(app);
    let month = app.ui.rslab.signal.start_month() as usize;
    let weights = app.ui.rslab.signal.weights();
    let s = &mut app.ui.rslab.signal;
    for k in 0..s.checks.len() {
        if s.checks[k].stage != 1 || s.queue.iter().any(|r| r.who == k) || s.running.iter().any(|r| r.0.who == k) {
            continue;
        }
        let row = &mut s.checks[k];
        row.stage = 2;
        let list = matches(&row.series, &library, month, &weights);
        if let Some(best) = list.first() {
            row.best = best.name.clone();
            row.best_score = best.score;
        }
        let own = group_of(&row.target.class);
        row.own = own.and_then(|g| list.iter().filter(|m| m.group == g).map(|m| m.score).reduce(f64::max));
    }
    // The next reads.
    while s.running.len() < AT_ONCE {
        let Some(r) = s.queue.pop_front() else { break };
        let a = fetch(&r.url);
        s.running.push((r, a));
    }
}

/// Follows the training polygon drawn last or selected, while the panel is open.
fn follow(app: &mut RustGisApp) {
    let s = &app.ui.rslab.signal;
    if !s.open || s.no_follow {
        return;
    }
    let st = &app.ui.rslab;
    let Some(l) = app.session.map().layer_by_name(&st.training) else { return };
    let now = (l.dataset.features.len(), l.selection.first().copied());
    if now == st.signal.seen {
        return;
    }
    let grown = now.0 > st.signal.seen.0;
    let pick = if now.1 != st.signal.seen.1 && now.1.is_some() {
        now.1
    } else if grown {
        now.0.checked_sub(1)
    } else {
        None
    };
    app.ui.rslab.signal.seen = now;
    let Some(k) = pick else { return };
    if let Some(t) = training_targets(app).into_iter().find(|t| t.feature == Some(k)) {
        load(app, t);
    }
}

// ----------------------------------------------------------------------------- matching

/// A built-in reference curve: its name, its group (the labels it stands for), and its monthly
/// NDVI and VH (dB), January first. Typical of Cambodia; the user's own curves add to them.
const REFERENCES: &[(&str, &str, [f64; 12], [f64; 12])] = &[
    (
        "Rain-fed rice (wet season)",
        "rice",
        [0.28, 0.25, 0.22, 0.22, 0.25, 0.2, 0.25, 0.45, 0.65, 0.72, 0.55, 0.35],
        [-20.0, -20.0, -20.0, -20.0, -20.0, -22.0, -21.0, -18.0, -15.0, -14.0, -16.0, -19.0],
    ),
    (
        "Rice, two crops (wet and dry season)",
        "rice",
        [0.6, 0.7, 0.5, 0.25, 0.25, 0.35, 0.5, 0.68, 0.6, 0.35, 0.3, 0.4],
        [-15.0, -14.0, -17.0, -20.0, -21.0, -19.0, -16.0, -14.0, -16.0, -20.0, -21.0, -19.0],
    ),
    (
        "Cassava",
        "cassava",
        [0.55, 0.4, 0.3, 0.28, 0.35, 0.45, 0.55, 0.62, 0.7, 0.75, 0.72, 0.65],
        [-15.0, -17.0, -18.0, -18.0, -17.0, -16.0, -15.0, -14.0, -13.5, -13.5, -14.0, -14.5],
    ),
    (
        "Rubber, cashew or orchard",
        "tree",
        [0.65, 0.5, 0.55, 0.7, 0.78, 0.8, 0.8, 0.8, 0.82, 0.82, 0.8, 0.75],
        [-13.0, -13.5, -13.5, -13.0, -12.5, -12.5, -12.5, -12.5, -12.5, -12.5, -12.5, -13.0],
    ),
    ("Evergreen forest", "forest", [0.8, 0.78, 0.78, 0.8, 0.82, 0.84, 0.84, 0.84, 0.84, 0.84, 0.83, 0.82], [-12.0; 12]),
    (
        "Deciduous forest",
        "forest",
        [0.5, 0.4, 0.35, 0.45, 0.65, 0.75, 0.78, 0.8, 0.8, 0.78, 0.7, 0.6],
        [-14.0, -14.5, -15.0, -14.5, -13.5, -13.0, -13.0, -13.0, -13.0, -13.0, -13.5, -14.0],
    ),
    (
        "Grassland or shrub",
        "grass",
        [0.3, 0.25, 0.25, 0.3, 0.4, 0.5, 0.55, 0.6, 0.6, 0.55, 0.45, 0.35],
        [-17.0, -17.5, -18.0, -17.5, -17.0, -16.5, -16.0, -16.0, -16.0, -16.0, -16.5, -17.0],
    ),
    ("Water", "water", [-0.15; 12], [-25.0; 12]),
    // Villages and roads with their trees and gardens, as 10 m pixels see them.
    (
        "Built-up",
        "built",
        [0.22, 0.2, 0.2, 0.22, 0.25, 0.28, 0.3, 0.3, 0.3, 0.3, 0.28, 0.25],
        [-13.0, -13.0, -13.0, -13.0, -12.5, -12.5, -12.5, -12.5, -12.5, -12.5, -12.5, -13.0],
    ),
];

/// The group a label stands for, by its words (English or Khmer).
pub(crate) fn group_of(label: &str) -> Option<&'static str> {
    let l = label.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    Some(if has(&["rice", "paddy", "ស្រូវ", "ស្រែ"]) {
        "rice"
    } else if has(&["cassava", "ដំឡូង"]) {
        "cassava"
    } else if has(&["rubber", "cashew", "mango", "orchard", "plantation", "tree crop", "កៅស៊ូ", "ស្វាយ", "ចម្ការ"])
    {
        "tree"
    } else if has(&["forest", "ព្រៃ"]) {
        "forest"
    } else if has(&["water", "river", "lake", "pond", "ទឹក", "បឹង", "ទន្លេ"]) {
        "water"
    } else if has(&["built", "urban", "settlement", "village", "road", "house", "ផ្ទះ", "ភូមិ", "ទីក្រុង", "ផ្លូវ"])
    {
        "built"
    } else if has(&["grass", "shrub", "bush", "ស្មៅ", "គុម្ពោត"]) {
        "grass"
    } else {
        return None;
    })
}

/// The values matched, month by month: the six bands, three indices, and the radar's VV, VH and
/// their ratio (VH − VV, in dB).
pub(crate) const FEATURES: [&str; 12] = ["Blue", "Green", "Red", "NIR", "SWIR1", "SWIR2", "NDVI", "LSWI", "MNDWI", "VV", "VH", "VH/VV"];
const F_NDVI: usize = 6;
const F_VH: usize = 10;
/// The groups the values fall in (indices, radar, bands): each group's vote is shared by its
/// members, so the bands and the indices made of them are not counted twice.
pub(crate) const GROUPS: [&str; 3] = ["Indices", "Radar", "Bands"];
const WEIGHTS: [f64; 3] = [1.0, 1.0, 0.5];
fn group(f: usize) -> usize {
    match f {
        0..=5 => 2,
        6..=8 => 0,
        _ => 1,
    }
}
/// The least spread a value is given (reflectance, index, decibels), so a steady value can't make
/// a small difference count without bound.
const FLOOR: [f64; 3] = [0.05, 1.0, 0.02];

/// A value's twelve months (January first).
type Months = [Option<f64>; 12];

/// A year's monthly mean and spread of each of `FEATURES`.
#[derive(Clone, Debug)]
pub struct Profile {
    pub mean: Vec<Months>,
    pub sd: Vec<Months>,
}

impl Profile {
    fn empty() -> Profile {
        Profile { mean: vec![[None; 12]; FEATURES.len()], sd: vec![[None; 12]; FEATURES.len()] }
    }
}

/// Fills the months with none between those around them (the year wrapping); empties a value
/// seen in fewer than three months.
fn fill(m: &mut Months) {
    let have: Vec<usize> = (0..12).filter(|k| m[*k].is_some()).collect();
    if have.len() < 3 {
        *m = [None; 12];
        return;
    }
    let known = *m;
    for k in 0..12 {
        if known[k].is_some() {
            continue;
        }
        let prev = (1..12).map(|d| (k + 12 - d) % 12).find(|x| known[*x].is_some()).unwrap_or(k);
        let next = (1..12).map(|d| (k + d) % 12).find(|x| known[*x].is_some()).unwrap_or(k);
        let (dp, dn) = ((k + 12 - prev) % 12, (next + 12 - k) % 12);
        let (vp, vn) = (known[prev].unwrap_or(0.0), known[next].unwrap_or(0.0));
        m[k] = Some(if dp + dn == 0 { vp } else { vp + (vn - vp) * dp as f64 / (dp + dn) as f64 });
    }
}

/// The series' monthly profile: each value's mean in each month, and its spread (within the
/// target, over its pixels, and between the month's dates).
pub(crate) fn profile(series: &[Obs]) -> Profile {
    let n_f = FEATURES.len();
    let (mut sum, mut sq, mut within, mut n) = (vec![[0.0; 12]; n_f], vec![[0.0; 12]; n_f], vec![[0.0; 12]; n_f], vec![[0usize; 12]; n_f]);
    for o in series {
        let Some(m) = month_of(&o.date).map(|m| m - 1) else { continue };
        let get = |k: usize| (o.mean.get(k).copied().unwrap_or(f64::NAN), o.sd.get(k).copied().unwrap_or(0.0));
        let vals: Vec<(usize, f64, f64)> = if o.radar {
            let ((vv, svv), (vh, svh)) = (get(0), get(VH));
            vec![(9, vv, svv), (10, vh, svh), (11, vh - vv, (svv * svv + svh * svh).sqrt())]
        } else {
            (0..9).map(|k| (k, get(k).0, get(k).1)).collect()
        };
        for (f, v, sd) in vals {
            if v.is_finite() {
                sum[f][m] += v;
                sq[f][m] += v * v;
                within[f][m] += sd * sd;
                n[f][m] += 1;
            }
        }
    }
    let mut p = Profile::empty();
    for f in 0..n_f {
        for m in 0..12 {
            if n[f][m] == 0 {
                continue;
            }
            let k = n[f][m] as f64;
            let mean = sum[f][m] / k;
            let between = (sq[f][m] / k - mean * mean).max(0.0);
            p.mean[f][m] = Some(mean);
            p.sd[f][m] = Some((within[f][m] / k + between).sqrt());
        }
        fill(&mut p.mean[f]);
        fill(&mut p.sd[f]);
    }
    p
}

/// A built-in curve's profile: its NDVI and VH, with the spread usual within a class.
fn reference_profile(ndvi: &[f64; 12], vh: &[f64; 12]) -> Profile {
    let mut p = Profile::empty();
    for m in 0..12 {
        p.mean[F_NDVI][m] = Some(ndvi[m]);
        p.sd[F_NDVI][m] = Some(0.08);
        p.mean[F_VH][m] = Some(vh[m]);
        p.sd[F_VH][m] = Some(1.5);
    }
    p
}

/// A curve of the user's as a profile (an old one's NDVI and VH with the usual spread).
fn curve_profile(c: &Curve) -> Option<Profile> {
    let months = |v: &Vec<Option<f64>>| -> Option<Months> {
        if v.len() != 12 {
            return None;
        }
        let mut m = [None; 12];
        m.copy_from_slice(v);
        Some(m)
    };
    if c.mean.len() == FEATURES.len() && c.sd.len() == FEATURES.len() {
        let mean: Option<Vec<Months>> = c.mean.iter().map(months).collect();
        let sd: Option<Vec<Months>> = c.sd.iter().map(months).collect();
        return Some(Profile { mean: mean?, sd: sd? });
    }
    if c.ndvi.len() == 12 {
        let mut p = Profile::empty();
        for m in 0..12 {
            p.mean[F_NDVI][m] = c.ndvi.get(m).copied();
            p.sd[F_NDVI][m] = Some(0.08);
            p.mean[F_VH][m] = c.vh.get(m).copied().flatten();
            p.sd[F_VH][m] = p.mean[F_VH][m].map(|_| 1.5);
        }
        return Some(p);
    }
    None
}

/// The cost of matching month `i` of `a` with month `j` of `b`: each value's difference in
/// spreads (both spreads and a floor together), squared and capped at 9 (three spreads), averaged
/// within its group, the groups then weighted. `None` where they share no value.
fn step_cost(a: &Profile, i: usize, b: &Profile, j: usize, w: &[f64; 3]) -> Option<f64> {
    let (mut num, mut den) = (0.0, 0.0);
    for (g, wg) in w.iter().enumerate() {
        if *wg <= 0.0 {
            continue;
        }
        let (mut c, mut k) = (0.0, 0usize);
        for f in (0..FEATURES.len()).filter(|f| group(*f) == g) {
            if let (Some(x), Some(mu)) = (a.mean[f][i], b.mean[f][j]) {
                let (sa, sb) = (a.sd[f][i].unwrap_or(0.0), b.sd[f][j].unwrap_or(0.0));
                let s = (sa * sa + sb * sb + FLOOR[g] * FLOOR[g]).sqrt();
                let z = (x - mu) / s;
                c += (z * z).min(9.0);
                k += 1;
            }
        }
        if k > 0 {
            num += wg * c / k as f64;
            den += wg;
        }
    }
    (den > 0.0).then_some(num / den)
}

/// The dynamic-time-warping distance of two profiles, read from `start` (0 is January), each step
/// at most two months off: the mean cost of a step; `None` where they share no value.
fn dtw(a: &Profile, b: &Profile, start: usize, w: &[f64; 3]) -> Option<f64> {
    let n = 12;
    step_cost(a, start, b, start, w)?;
    let mut d = vec![vec![f64::INFINITY; n + 1]; n + 1];
    d[0][0] = 0.0;
    for i in 1..=n {
        for j in i.saturating_sub(2).max(1)..=(i + 2).min(n) {
            let best = d[i - 1][j - 1].min(d[i - 1][j]).min(d[i][j - 1]);
            let c = step_cost(a, (start + i - 1) % n, b, (start + j - 1) % n, w).unwrap_or(0.0);
            d[i][j] = c + best;
        }
    }
    Some(d[n][n] / n as f64)
}

/// A distance as a score from 0 to 1: values a spread apart on average score about 0.6, two
/// spreads apart about 0.14.
fn score_of(d: f64) -> f64 {
    (-d / 2.0).exp()
}

/// A curve the series was matched with: how well (0 to 1), and how well by each group (`None`
/// where the curve has none of its values).
#[derive(Clone, Debug)]
pub struct Match {
    pub name: String,
    pub group: String,
    pub score: f64,
    pub groups: [Option<f64>; 3],
    pub profile: Profile,
    pub own_curve: bool,
}

/// The series matched with the reference curves and the user's, by `weights` (indices, radar,
/// bands): best first.
pub(crate) fn matches(series: &[Obs], library: &[Curve], start_month: usize, weights: &[f64; 3]) -> Vec<Match> {
    let mine = profile(series);
    if mine.mean[F_NDVI].iter().all(Option::is_none) && mine.mean[F_VH].iter().all(Option::is_none) {
        return Vec::new();
    }
    let start = start_month.saturating_sub(1) % 12;
    let one = |g: usize| {
        let mut w = [0.0; 3];
        w[g] = 1.0;
        w
    };
    let judge = |name: String, group: String, p: Profile, own_curve: bool| -> Option<Match> {
        let score = score_of(dtw(&mine, &p, start, weights)?);
        let groups = [0, 1, 2].map(|g| dtw(&mine, &p, start, &one(g)).map(score_of));
        Some(Match { name, group, score, groups, profile: p, own_curve })
    };
    let mut out: Vec<Match> = REFERENCES
        .iter()
        .filter_map(|(name, g, n, v)| judge(tl!(name).to_string(), (*g).to_string(), reference_profile(n, v), false))
        .collect();
    for c in library {
        if let Some(p) = curve_profile(c) {
            let g = group_of(&c.class).map_or_else(|| c.class.to_lowercase(), str::to_string);
            out.extend(judge(crate::i18n::fmt("{class} (yours)", &[("class", &c.class)]), g, p, true));
        }
    }
    // On a tie the user's own curve first: it was made from their own place.
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.own_curve.cmp(&a.own_curve)));
    // A name once, at its best (the user's curves of one class).
    let mut seen: Vec<String> = Vec::new();
    out.retain(|m| {
        let new = !seen.contains(&m.name);
        seen.push(m.name.clone());
        new
    });
    out
}

/// The score a curve needs to be called a match.
const GOOD: f64 = 0.35;

/// Rice's flood-then-growth test: a flooded date (water over young plants: LSWI over NDVI, or
/// MNDWI over 0, or VH under −19.5 dB) followed within 15 to 150 days by NDVI of 0.55 or more.
/// Its flooded date, the peak's date and the peak.
pub(crate) fn flood_then_growth(series: &[Obs]) -> Option<(String, String, f64)> {
    let flooded = |o: &Obs| {
        if o.radar {
            o.mean.get(VH).is_some_and(|v| *v < -19.5)
        } else {
            let (n, l, w) = (o.mean[NDVI], o.mean[LSWI], o.mean[MNDWI]);
            n < 0.4 && (l > n || w > 0.0)
        }
    };
    series.iter().filter(|o| flooded(o)).find_map(|f| {
        let peak = series
            .iter()
            .filter(|o| !o.radar && o.day >= f.day + 15 && o.day <= f.day + 150 && o.mean[NDVI] >= 0.55)
            .max_by(|a, b| a.mean[NDVI].total_cmp(&b.mean[NDVI]))?;
        Some((f.date.clone(), peak.date.clone(), peak.mean[NDVI]))
    })
}

/// The dates of `series` within agricultural year `year` (starting in `month`).
pub(crate) fn year_series(series: &[Obs], year: i32, month: u32) -> Vec<Obs> {
    let (_, (d0, d1)) = window(year, month);
    series.iter().filter(|o| o.day >= d0 && o.day < d1).cloned().collect()
}

/// The panel's dates of the year matched.
fn focus_series(s: &Signal, end: &str) -> Vec<Obs> {
    year_series(&s.series, s.focus_year(end), s.start_month())
}

/// What one year looked like: its best match, rice's test and its NDVI's peak.
#[derive(Clone, Debug)]
pub struct YearRow {
    pub year: i32,
    pub best: Option<(String, String, f64)>,
    pub rice: Option<(String, String, f64)>,
    pub peak: Option<(String, f64)>,
    pub dates: usize,
}

/// Each year of the series, from `first` to `last`.
pub(crate) fn year_rows(series: &[Obs], (first, last): (i32, i32), month: u32, library: &[Curve], weights: &[f64; 3]) -> Vec<YearRow> {
    (first..=last)
        .map(|year| {
            let ys = year_series(series, year, month);
            let best = matches(&ys, library, month as usize, weights).into_iter().next().map(|m| (m.name, m.group, m.score));
            let peak =
                ys.iter().filter(|o| !o.radar).max_by(|a, b| a.mean[NDVI].total_cmp(&b.mean[NDVI])).map(|o| (o.date.clone(), o.mean[NDVI]));
            YearRow { year, best, rice: flood_then_growth(&ys), peak, dates: ys.len() }
        })
        .collect()
}

/// The years whose best match (a good one) is of another group than the year before's.
pub(crate) fn changes(rows: &[YearRow]) -> Vec<(i32, String, i32, String)> {
    let good: Vec<(i32, &str, &str)> =
        rows.iter().filter_map(|r| r.best.as_ref().filter(|b| b.2 >= GOOD).map(|b| (r.year, b.0.as_str(), b.1.as_str()))).collect();
    good.windows(2).filter(|w| w[0].2 != w[1].2).map(|w| (w[0].0, w[0].1.to_string(), w[1].0, w[1].1.to_string())).collect()
}

/// An agricultural year's name: "2025", or "2025–26" when it starts after January.
fn year_name(year: i32, month: u32) -> String {
    if month > 1 { format!("{year}–{:02}", (year + 1) % 100) } else { year.to_string() }
}

/// The spectral library's features for each of `FEATURES` (`m01:ndvi`…): the measure's key.
const LIBRARY_KEYS: [&str; 12] = ["blue", "green", "red", "nir", "swir1", "swir2", "ndvi", "ndmi", "mndwi", "vv", "vh", "vh_vv"];

/// A profile as a spectral library signature's values and spreads, month by month
/// (`m01:ndvi` …), the months with a value only.
pub(crate) fn library_values(p: &Profile) -> (serde_json::Map<String, Value>, serde_json::Map<String, Value>) {
    let (mut values, mut spread) = (serde_json::Map::new(), serde_json::Map::new());
    for (f, key) in LIBRARY_KEYS.iter().enumerate() {
        for m in 0..12 {
            let k = format!("m{:02}:{key}", m + 1);
            if let Some(v) = p.mean.get(f).and_then(|x| x[m]).filter(|v| v.is_finite()) {
                values.insert(k.clone(), json!((v * 1e4).round() / 1e4));
                if let Some(sd) = p.sd.get(f).and_then(|x| x[m]).filter(|v| v.is_finite() && *v > 0.0) {
                    spread.insert(k, json!((sd * 1e4).round() / 1e4));
                }
            }
        }
    }
    (values, spread)
}

/// The spectral library's saved signatures (not the starters) that hold a year of monthly values,
/// as curves to match with.
fn library_curves(list: Option<&Value>) -> Vec<Curve> {
    let Some(list) = list else { return Vec::new() };
    list["signatures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|sg| !sg["starter"].as_bool().unwrap_or(true))
        .filter_map(|sg| {
            let values = sg["values"].as_object()?;
            let spread = sg["spread"].as_object();
            let mut mean = vec![vec![None; 12]; FEATURES.len()];
            let mut sd = vec![vec![None; 12]; FEATURES.len()];
            let mut months = 0;
            for (f, key) in LIBRARY_KEYS.iter().enumerate() {
                for m in 0..12 {
                    let k = format!("m{:02}:{key}", m + 1);
                    if let Some(v) = values.get(&k).and_then(Value::as_f64) {
                        mean[f][m] = Some(v);
                        sd[f][m] = spread.and_then(|x| x.get(&k)).and_then(Value::as_f64);
                        months += usize::from(f == F_NDVI || f == F_VH);
                    }
                }
            }
            // At least three months of NDVI or VH to match a year with.
            (months >= 3).then(|| Curve { class: sg["name"].as_str().unwrap_or("").to_string(), mean, sd, ..Curve::default() })
        })
        .collect()
}

/// Every curve of the user's to match with: those kept in the panel and the spectral library's.
fn references(app: &RustGisApp) -> Vec<Curve> {
    let mut out = app.ui.rslab.signal.library.clone();
    out.extend(library_curves(app.ui.rslab.speclib.list.as_ref()));
    out
}

/// The Level 1 classes a signature is saved under.
const LEVEL1: [&str; 8] = ["Forest", "Agriculture", "Grassland / shrubland", "Wetland", "Water", "Built-up", "Barren", "Other"];

/// The Level 1 class a training label most likely belongs to.
fn level1_of(label: &str) -> &'static str {
    match group_of(label) {
        Some("water") => "Water",
        Some("forest") => "Forest",
        Some("rice" | "cassava" | "tree") => "Agriculture",
        Some("built") => "Built-up",
        Some("grass") => "Grassland / shrubland",
        _ => "Other",
    }
}

/// Saves `(name, Level 1 class, profile)` signatures to the spectral library, said where it came
/// from; reads the library again so they are matched with from now on.
fn save_to_library(app: &mut RustGisApp, sigs: Vec<(String, String, Profile)>, source: &str) {
    let list: Vec<Value> = sigs
        .into_iter()
        .filter_map(|(name, group, p)| {
            let (values, spread) = library_values(&p);
            (!values.is_empty()).then(|| json!({"name": name, "group": group, "values": values, "spread": spread}))
        })
        .collect();
    if list.is_empty() {
        return say(app, false, tl!("Nothing to save: too few clear dates.").to_string());
    }
    match app.run("raster.signatureLibrary", json!({"action": "save", "signatures": list, "source": source})) {
        Ok(v) => {
            let n = v["message"].as_str().map_or_else(|| tl!("Saved to the spectral library").to_string(), str::to_string);
            say(app, true, n);
            if let Ok(l) = app.run("raster.signatureLibrary", json!({})) {
                app.ui.rslab.speclib.list = Some(l);
            }
        }
        Err(e) => say(app, false, e),
    }
}

/// The panel's own reference curves kept with the settings too (not only the project), so they are
/// there after a reload.
fn persist_curves(app: &RustGisApp) {
    if let Some(save) = app.services.save_pref.as_ref() {
        save("lee_curves", &serde_json::to_string(&app.ui.rslab.signal.library).unwrap_or_default());
    }
}

/// The curves kept with the settings, read back at start.
pub(crate) fn restore_curves(app: &mut RustGisApp) {
    let kept = app.services.load_pref.as_ref().and_then(|load| load("lee_curves"));
    if let Some(l) = kept.and_then(|t| serde_json::from_str::<Vec<Curve>>(&t).ok())
        && app.ui.rslab.signal.library.is_empty()
    {
        app.ui.rslab.signal.library = l;
    }
}

pub(crate) fn saved(s: &Signal) -> Value {
    json!({"year": s.year, "fromMonth": s.from_month, "fromYear": s.from_year, "overlay": s.overlay, "overlayValue": s.overlay_value, "focus": s.focus, "bands": s.bands, "underMap": s.under_map, "noFollow": s.no_follow, "library": s.library, "weights": s.weights})
}

pub(crate) fn restored(s: &mut Signal, v: &Value) {
    s.year = v["year"].as_i64().and_then(|y| i32::try_from(y).ok()).unwrap_or(0);
    s.from_month = v["fromMonth"].as_u64().and_then(|m| u32::try_from(m).ok()).unwrap_or(0);
    s.from_year = v["fromYear"].as_i64().and_then(|y| i32::try_from(y).ok()).unwrap_or(0);
    s.overlay = v["overlay"].as_bool().unwrap_or(false);
    s.overlay_value = v["overlayValue"].as_u64().map_or(0, |k| k as usize);
    s.focus = v["focus"].as_i64().and_then(|y| i32::try_from(y).ok()).unwrap_or(0);
    s.bands = v["bands"].as_bool().unwrap_or(false);
    s.under_map = v["underMap"].as_bool().unwrap_or(false);
    s.no_follow = v["noFollow"].as_bool().unwrap_or(false);
    if let Ok(l) = serde_json::from_value::<Vec<Curve>>(v["library"].clone()) {
        s.library = l;
    }
    s.weights = serde_json::from_value::<[f64; 3]>(v["weights"].clone()).ok().map(|w| w.map(|x| x.clamp(0.0, 3.0)));
}

// ------------------------------------------------------------------------------------ the panel

/// The button that opens or closes the panel.
pub(crate) fn toggle_button(app: &mut RustGisApp, ui: &mut Ui) {
    let open = app.ui.rslab.signal.open;
    if ui
        .add(egui::Button::selectable(open, tl!("Temporal signature")))
        .on_hover_text(tl!(
            "A pixel's or a training polygon's years of NDVI, water and radar, and what it looks like: in the Console (or under the map)"
        ))
        .clicked()
    {
        app.ui.rslab.signal.open = !open;
        if !open && !app.ui.rslab.signal.under_map && !app.ui.right_open.contains(&crate::RightPane::Console) {
            let _ = app.run("ui.pane.console", Value::Null);
        }
        if !open {
            // Follows from the polygons drawn after this.
            let st = &app.ui.rslab;
            let seen = app.session.map().layer_by_name(&st.training).map(|l| (l.dataset.features.len(), l.selection.first().copied()));
            app.ui.rslab.signal.seen = seen.unwrap_or_default();
        }
    }
}

/// The panel under the map, while open.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    if !app.ui.rslab.signal.open || !app.ui.rslab.signal.under_map {
        return;
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    egui::Panel::bottom("lee_signal")
        .resizable(true)
        .default_size(260.0)
        .size_range(170.0..=520.0)
        .frame(egui::Frame::NONE.fill(t.pane).inner_margin(egui::Margin::symmetric(8, 4)))
        .show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().line_segment([full.left_top(), full.right_top()], egui::Stroke::new(1.0, t.border));
            header(app, ui, &t);
            ui.separator();
            // The chart and the matches side by side, each laid out top to bottom within its own
            // width and the panel's height (so neither grows the panel).
            let h = ui.available_height().max(60.0);
            let w = ui.available_width();
            let side = (w * 0.3).clamp(220.0, 360.0);
            let cw = (w - side - 16.0).max(200.0);
            let down = egui::Layout::top_down(egui::Align::Min);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(cw, h), down, |ui| {
                    ui.set_width(cw);
                    ui.set_max_height(h);
                    chart(app, ui, &t);
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2(side, h), down, |ui| {
                    ui.set_width(side);
                    ui.set_max_height(h);
                    egui::ScrollArea::vertical().id_salt("lee_signal_side").auto_shrink([false, false]).show(ui, |ui| {
                        if app.ui.rslab.signal.checks.is_empty() {
                            verdict(app, ui, &t);
                        } else {
                            check_table(app, ui, &t);
                        }
                    });
                });
            });
        });
}

/// The panel in the Console: its header, the chart the pane's width and a good height, then
/// what it looks like (or the training polygons checked) under it.
pub(crate) fn console_view(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    header(app, ui, &t);
    ui.separator();
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, 300.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(w);
        ui.set_max_height(300.0);
        chart(app, ui, &t);
    });
    ui.separator();
    if app.ui.rslab.signal.checks.is_empty() {
        verdict(app, ui, &t);
    } else {
        check_table(app, ui, &t);
    }
}

/// The panel's chart pinned to the Console, as it is now (the indices or bands, and the radar,
/// over the dates shown), and the years' table when there are several.
fn pin(app: &mut RustGisApp) {
    let end = app.ui.rslab.end.clone();
    let s = &app.ui.rslab.signal;
    let Some(target) = s.target.clone() else { return };
    let (_, (r0, r1)) = s.range(&end);
    let (d0, d1) = s.zoom.filter(|z| z.0 >= r0 && z.1 <= r1 && z.1 > z.0).unwrap_or((r0, r1));
    let span = (d1 - d0).max(1) as f32;
    let labels: Vec<String> = month_starts(d0, d1)
        .into_iter()
        .map(|(_, (y, m))| if m == 1 { format!("{y}") } else { tl!(MONTHS[m as usize - 1]).to_string() })
        .collect();
    let mut items = Vec::new();
    for radar in [false, true] {
        if radar && s.bands {
            continue;
        }
        let series: Vec<(String, Color32, Vec<(f32, f64)>)> = lines(s.bands)
            .into_iter()
            .filter(|l| l.0 == radar)
            .map(|(_, v, name, c)| {
                let pts: Vec<(f32, f64)> = s
                    .series
                    .iter()
                    .filter(|o| o.radar == radar && o.day >= d0 && o.day < d1)
                    .filter_map(|o| Some(((o.day - d0) as f32 / span, *o.mean.get(v)?)))
                    .collect();
                (name.to_string(), c, pts)
            })
            .filter(|l| !l.2.is_empty())
            .collect();
        if series.is_empty() {
            continue;
        }
        let title = format!(
            "{} — {} {} – {}",
            target.label,
            if radar {
                "radar (dB)"
            } else if s.bands {
                "bands"
            } else {
                "indices"
            },
            civil(d0),
            civil(d1 - 1)
        );
        let y = if radar {
            (-30.0, 0.0)
        } else if s.bands {
            (0.0, 0.5)
        } else {
            (-0.5, 1.0)
        };
        items.push(crate::console::Item::Chart(crate::console::Chart { title, x_labels: labels.clone(), y, series }));
    }
    let (first, last) = s.years(&end);
    if last > first {
        let month = s.start_month();
        let rows = year_rows(&s.series, (first, last), month, &references(app), &s.weights());
        let table = crate::console::Item::Table {
            title: crate::i18n::fmt("{target}: year by year", &[("target", &target.label)]),
            header: ["Year", "Looks like", "Score", "Rice (flooded)", "NDVI peak", "Peak date"].map(|h| tl!(h).to_string()).to_vec(),
            rows: rows
                .iter()
                .map(|r| {
                    vec![
                        year_name(r.year, month),
                        r.best.as_ref().map_or_else(String::new, |b| b.0.clone()),
                        r.best.as_ref().map_or_else(String::new, |b| format!("{:.2}", b.2)),
                        r.rice.as_ref().map_or_else(String::new, |x| x.0.clone()),
                        r.peak.as_ref().map_or_else(String::new, |p| format!("{:.2}", p.1)),
                        r.peak.as_ref().map_or_else(String::new, |p| p.0.clone()),
                    ]
                })
                .collect(),
        };
        items.push(table);
    }
    for it in items {
        crate::console::pin(app, it);
    }
}

fn header(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let end = app.ui.rslab.end.clone();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(tl!("Temporal signature")).strong());
        let on = app.workflow.pick.as_ref().is_some_and(|p| p.purpose == PICK);
        if ui.add(egui::Button::selectable(on, tl!("Pick a pixel"))).on_hover_text(tl!("Click the map: that pixel's year")).clicked() {
            app.workflow.pick = (!on).then(|| crate::analysispane::Pick { purpose: PICK, needed: 1, points: Vec::new() });
        }
        let mut follow = !app.ui.rslab.signal.no_follow;
        if ui.checkbox(&mut follow, tl!("Follow training")).on_hover_text(tl!("The training polygon drawn or selected is read")).changed() {
            app.ui.rslab.signal.no_follow = !follow;
        }
        let s = &mut app.ui.rslab.signal;
        let (first0, last0) = s.years(&end);
        let (mut first, mut year) = (first0, last0);
        ui.label(tl!("Years")).on_hover_text(tl!(
            "The agricultural years read: one, or up to six together to compare (each starting in the month beside them)"
        ));
        let f = ui.add(egui::DragValue::new(&mut first).range(2017..=2035).speed(0.1)).on_hover_text(tl!("From"));
        ui.label("–");
        let y = ui.add(egui::DragValue::new(&mut year).range(2017..=2035).speed(0.1)).on_hover_text(tl!("To"));
        let mut month = s.start_month();
        egui::ComboBox::from_id_salt("lee_signal_month").selected_text(tl!(MONTHS[month as usize - 1])).width(60.0).show_ui(ui, |ui| {
            for (k, m) in MONTHS.iter().enumerate() {
                ui.selectable_value(&mut month, k as u32 + 1, tl!(m));
            }
        });
        // Moving the last year before the first moves the first with it; at most six years.
        if y.changed() && first > year {
            first = year;
        }
        if f.changed() && first > year {
            year = first;
        }
        first = first.max(year - MAX_YEARS + 1);
        let mut changed = (first, year) != (first0, last0) || month != s.start_month();
        s.year = year;
        s.from_year = if first < year { first } else { 0 };
        s.from_month = month;
        // Quick ranges: this year alone, or the last two, three or five.
        for n in [1, 2, 3, 5] {
            let on = year - first + 1 == n;
            let label = if n == 1 { tl!("1 year").to_string() } else { crate::i18n::fmt("{n} years", &[("n", &n.to_string())]) };
            if ui.add(egui::Button::selectable(on, label).small()).clicked() && !on {
                s.from_year = if n > 1 { year - n + 1 } else { 0 };
                first = year - n + 1;
                changed = true;
            }
        }
        if year > first {
            let s = &mut app.ui.rslab.signal;
            ui.separator();
            if ui
                .add(egui::Button::selectable(!s.overlay, tl!("Timeline")))
                .on_hover_text(tl!("Every year one after another; drag across the chart to zoom into dates"))
                .clicked()
            {
                s.overlay = false;
            }
            if ui
                .add(egui::Button::selectable(s.overlay, tl!("Compare years")))
                .on_hover_text(tl!("Each year over the others on one season's months"))
                .clicked()
            {
                s.overlay = true;
            }
            let mut focus = s.focus_year(&end);
            egui::ComboBox::from_id_salt("lee_signal_focus")
                .selected_text(crate::i18n::fmt("Match {y}", &[("y", &year_name(focus, month))]))
                .width(110.0)
                .show_ui(ui, |ui| {
                    for yy in first..=year {
                        ui.selectable_value(&mut focus, yy, year_name(yy, month));
                    }
                })
                .response
                .on_hover_text(tl!("The year matched with the curves, tested for rice, checked and kept as a reference"));
            s.focus = if focus == year { 0 } else { focus };
        }
        let s = &mut app.ui.rslab.signal;
        if ui.add(egui::Button::selectable(!s.bands, tl!("Indices"))).clicked() {
            s.bands = false;
        }
        if ui.add(egui::Button::selectable(s.bands, tl!("Bands"))).clicked() {
            s.bands = true;
        }
        if changed && let Some(target) = app.ui.rslab.signal.target.clone() {
            load(app, target);
        }
        if ui
            .button(tl!("Check all training"))
            .on_hover_text(tl!("Each training polygon's year matched with the curves: the ones unlike their label flagged"))
            .clicked()
        {
            check_all(app);
        }
        let s = &app.ui.rslab.signal;
        let left = s.queue.len() + s.running.len();
        if !s.searches.is_empty() {
            ui.spinner();
            ui.label(egui::RichText::new(tl!("Finding the dates…")).color(t.text_dim));
        } else if left > 0 {
            ui.spinner();
            ui.label(egui::RichText::new(crate::i18n::fmt("{n} dates to read", &[("n", &left.to_string())])).color(t.text_dim));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("×").on_hover_text(tl!("Close")).clicked() {
                app.ui.rslab.signal.open = false;
            }
            let under = app.ui.rslab.signal.under_map;
            let (label, tip) = if under {
                ("⇥ Console", "Show it in the Console on the right, with more room")
            } else {
                ("⇩ Under the map", "Show it in a panel under the map")
            };
            if ui.small_button(tl!(label)).on_hover_text(tl!(tip)).clicked() {
                app.ui.rslab.signal.under_map = !under;
                if under && !app.ui.right_open.contains(&crate::RightPane::Console) {
                    let _ = app.run("ui.pane.console", Value::Null);
                }
            }
            if app.ui.rslab.signal.target.is_some()
                && ui
                    .small_button(tl!("📌 Pin"))
                    .on_hover_text(tl!("Keep this chart (and the years' table) in the Console, to compare with others"))
                    .clicked()
            {
                pin(app);
            }
        });
    });
}

/// A line's colour and name, for each value drawn (radar ones on their own axis).
fn lines(bands: bool) -> Vec<(bool, usize, &'static str, Color32)> {
    if bands {
        vec![
            (false, 0, "Blue", Color32::from_rgb(66, 133, 244)),
            (false, 1, "Green", Color32::from_rgb(52, 168, 83)),
            (false, 2, "Red", Color32::from_rgb(234, 67, 53)),
            (false, 3, "NIR", Color32::from_rgb(142, 36, 170)),
            (false, 4, "SWIR1", Color32::from_rgb(251, 140, 0)),
            (false, 5, "SWIR2", Color32::from_rgb(121, 85, 72)),
        ]
    } else {
        vec![
            (false, NDVI, "NDVI", Color32::from_rgb(46, 160, 67)),
            (false, LSWI, "LSWI", Color32::from_rgb(30, 136, 229)),
            (false, MNDWI, "MNDWI", Color32::from_rgb(0, 172, 193)),
            (true, 0, "VV dB", Color32::from_rgb(141, 110, 99)),
            (true, VH, "VH dB", Color32::from_rgb(239, 108, 0)),
        ]
    }
}

/// The year's curves: the dates across, the indices (or reflectance) on the left axis and the
/// radar's decibels on the right; each date's spread over a polygon as a bar; point at a date to
/// read it; the best-matching reference curve dashed.
fn chart(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let end = app.ui.rslab.end.clone();
    let s = &app.ui.rslab.signal;
    let Some(target) = s.target.clone() else {
        ui.label(
            egui::RichText::new(tl!("Pick a pixel on the map, or draw or select a training polygon (3 Classify, card 4)."))
                .color(t.text_dim),
        );
        return;
    };
    let (_, (r0, r1)) = s.range(&end);
    let (first, last) = s.years(&end);
    let series = s.series.clone();
    let bands = s.bands;
    let month = s.start_month() as usize;
    let best = matches(&focus_series(s, &end), &references(app), month, &s.weights()).into_iter().next();
    if s.overlay && last > first {
        return overlay_chart(app, ui, t, &target, (first, last));
    }
    // The dates shown: all of them, or those dragged across.
    let (d0, d1) = s.zoom.filter(|z| z.0 >= r0 && z.1 <= r1 && z.1 > z.0).unwrap_or((r0, r1));
    let whole_year = last == first && (d0, d1) == (r0, r1);
    let id = egui::Id::unique("lee_signal_hidden");
    let mut hidden: Vec<bool> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let lines = lines(bands);
    hidden.resize(lines.len(), false);
    let mut text = target.label.clone();
    if !target.rings.is_empty() {
        text.push_str(&format!("  ({} × {})", tl!("mean"), tl!("± std. dev.")));
    }
    ui.label(egui::RichText::new(text).small().color(t.text));
    // Room under the plot for the legend's line or two.
    let size = vec2(ui.available_width().max(200.0), (ui.available_height() - 40.0).max(80.0));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let p = ui.painter_at(rect);
    let plot = egui::Rect::from_min_max(rect.min + vec2(34.0, 4.0), egui::pos2(rect.max.x - 34.0, rect.max.y - 16.0));
    p.rect_stroke(plot, 0.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let font = egui::FontId::proportional(9.5);
    let span = (d1 - d0).max(1) as f32;
    let x = |day: i64| plot.left() + plot.width() * ((day - d0) as f32 / span).clamp(0.0, 1.0);
    let (lo, hi) = if bands { (0.0, 0.5) } else { (-0.5, 1.0) };
    let (rlo, rhi) = (-30.0, 0.0);
    let y = |v: f64| plot.bottom() - plot.height() * (((v - lo) / (hi - lo)) as f32).clamp(-0.05, 1.05);
    let yr = |v: f64| plot.bottom() - plot.height() * (((v - rlo) / (rhi - rlo)) as f32).clamp(-0.05, 1.05);
    // Months across, with their gridlines (fewer names the more months there are), and each
    // year's start marked with its name.
    let firsts = month_starts(d0, d1);
    let room = plot.width() / firsts.len().max(1) as f32;
    let every = if room >= 22.0 {
        1
    } else if room >= 8.0 {
        3
    } else {
        12
    };
    for (day, (y, m)) in &firsts {
        let px = x(*day);
        let year_start = *m as usize == month;
        let stroke = if year_start && last > first { egui::Stroke::new(1.2, t.text_dim) } else { egui::Stroke::new(0.5, t.border) };
        p.line_segment([egui::pos2(px, plot.top()), egui::pos2(px, plot.bottom())], stroke);
        if (*m as usize - 1).is_multiple_of(every) || (every == 12 && year_start) {
            let next = days(i64::from(*y) + i64::from(*m == 12), i64::from(*m % 12 + 1), 1).min(d1);
            let mid = (px + x(next)) / 2.0;
            p.text(egui::pos2(mid, plot.bottom() + 2.0), egui::Align2::CENTER_TOP, tl!(MONTHS[*m as usize - 1]), font.clone(), t.text_dim);
        }
        if year_start && last > first {
            p.text(egui::pos2(px + 3.0, plot.top() + 2.0), egui::Align2::LEFT_TOP, year_name(*y, month as u32), font.clone(), t.text_dim);
        }
    }
    for v in [lo, (lo + hi) / 2.0, hi] {
        p.text(egui::pos2(plot.left() - 3.0, y(v)), egui::Align2::RIGHT_CENTER, format!("{v:.2}"), font.clone(), t.text_dim);
    }
    if !bands {
        for v in [rlo, (rlo + rhi) / 2.0, rhi] {
            p.text(egui::pos2(plot.right() + 3.0, yr(v)), egui::Align2::LEFT_CENTER, format!("{v:.0}"), font.clone(), t.text_dim);
        }
        if lo < 0.0 {
            p.line_segment([egui::pos2(plot.left(), y(0.0)), egui::pos2(plot.right(), y(0.0))], egui::Stroke::new(0.6, t.text_dim));
        }
    }
    // The best match, dashed: its NDVI and VH at mid-month (over a single, whole year).
    if let Some(m) = best.as_ref().filter(|_| !bands && whole_year) {
        let mid = |k: usize| plot.left() + plot.width() * (k as f32 + 0.5) / 12.0;
        let at = |k: usize| (month - 1 + k) % 12;
        let n: Vec<egui::Pos2> = (0..12).filter_map(|k| Some(egui::pos2(mid(k), y(m.profile.mean[F_NDVI][at(k)]?)))).collect();
        if n.len() > 1 {
            p.add(egui::Shape::dashed_line(&n, egui::Stroke::new(1.2, lines[0].3.gamma_multiply(0.55)), 5.0, 4.0));
        }
        let v: Vec<egui::Pos2> = (0..12).filter_map(|k| Some(egui::pos2(mid(k), yr(m.profile.mean[F_VH][at(k)]?)))).collect();
        if v.len() > 1 {
            p.add(egui::Shape::dashed_line(&v, egui::Stroke::new(1.2, lines[4].3.gamma_multiply(0.55)), 5.0, 4.0));
        }
    }
    for (k, (radar, v, _, c)) in lines.iter().enumerate() {
        if hidden[k] {
            continue;
        }
        let yy = |val: f64| if *radar { yr(val) } else { y(val) };
        let pts: Vec<(egui::Pos2, f64)> = series
            .iter()
            .filter(|o| o.radar == *radar && o.day >= d0 && o.day < d1)
            .filter_map(|o| Some((egui::pos2(x(o.day), yy(*o.mean.get(*v)?)), o.sd.get(*v).copied().unwrap_or(0.0))))
            .collect();
        if pts.len() > 1 {
            p.add(egui::Shape::line(pts.iter().map(|q| q.0).collect(), egui::Stroke::new(1.6, *c)));
        }
        for (q, sd) in &pts {
            p.circle_filled(*q, 2.2, *c);
            if *sd > 0.0 {
                let (val_hi, val_lo) = (q.y - (yy(0.0) - yy(*sd)).abs(), q.y + (yy(0.0) - yy(*sd)).abs());
                p.line_segment([egui::pos2(q.x, val_hi), egui::pos2(q.x, val_lo)], egui::Stroke::new(1.0, c.gamma_multiply(0.45)));
            }
        }
    }
    // Dragging across the chart picks the dates to show; a double-click shows them all again.
    let day_at = |px: f32| d0 + (((px - plot.left()) / plot.width()).clamp(0.0, 1.0) * span) as i64;
    let drag_id = egui::Id::unique("lee_signal_brush");
    if resp.drag_started()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        ui.data_mut(|d| d.insert_temp(drag_id, pos.x));
    }
    let from: Option<f32> = ui.data(|d| d.get_temp(drag_id));
    if let (Some(a), Some(pos)) = (from, resp.interact_pointer_pos().filter(|_| resp.dragged())) {
        let band = egui::Rect::from_x_y_ranges(a.min(pos.x).max(plot.left())..=a.max(pos.x).min(plot.right()), plot.y_range());
        p.rect_filled(band, 0.0, t.accent.gamma_multiply(0.15));
    }
    if resp.drag_stopped()
        && let (Some(a), Some(pos)) = (from, resp.interact_pointer_pos())
    {
        ui.data_mut(|d| d.remove::<f32>(drag_id));
        let (da, db) = (day_at(a.min(pos.x)), day_at(a.max(pos.x)));
        if db - da >= 7 {
            app.ui.rslab.signal.zoom = Some((da, db + 1));
        }
    }
    if resp.double_clicked() {
        app.ui.rslab.signal.zoom = None;
    }
    // Pointing at a date: its values.
    if let Some(pos) = resp.hover_pos().filter(|q| plot.contains(*q) && !resp.dragged()) {
        let day = d0 + (((pos.x - plot.left()) / plot.width()) * span) as i64;
        if let Some(near) = series.iter().min_by_key(|o| (o.day - day).abs()) {
            let nx = x(near.day);
            p.line_segment([egui::pos2(nx, plot.top()), egui::pos2(nx, plot.bottom())], egui::Stroke::new(1.0, t.text_dim));
            let same: Vec<&Obs> = series.iter().filter(|o| o.day == near.day).collect();
            let mut rows: Vec<(String, Color32)> = vec![(near.date.clone(), t.text)];
            for (radar, v, name, c) in &lines {
                if let Some(o) = same.iter().find(|o| o.radar == *radar)
                    && let Some(val) = o.mean.get(*v)
                {
                    let sd = o.sd.get(*v).copied().unwrap_or(0.0);
                    let text = if sd > 0.0 { format!("{name}  {val:.3} ± {sd:.3}") } else { format!("{name}  {val:.3}") };
                    rows.push((text, *c));
                }
            }
            let bw = 150.0;
            let bh = rows.len() as f32 * 12.0 + 6.0;
            let left = if nx + 8.0 + bw < plot.right() { nx + 8.0 } else { nx - 8.0 - bw };
            let bx = egui::Rect::from_min_size(egui::pos2(left, plot.top() + 4.0), vec2(bw, bh));
            p.rect_filled(bx, 4.0, t.pane.gamma_multiply(0.95));
            p.rect_stroke(bx, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            for (k, (text, c)) in rows.iter().enumerate() {
                p.text(bx.min + vec2(6.0, 3.0 + k as f32 * 12.0), egui::Align2::LEFT_TOP, text, font.clone(), *c);
            }
        }
    }
    // The legend: click a line to hide or show it.
    ui.horizontal_wrapped(|ui| {
        for (k, (_, _, name, c)) in lines.iter().enumerate() {
            let col = if hidden[k] { c.gamma_multiply(0.3) } else { *c };
            let mut text = egui::RichText::new(format!("━ {name}")).small().color(col);
            if hidden[k] {
                text = text.strikethrough();
            }
            if ui.selectable_label(false, text).clicked() {
                hidden[k] = !hidden[k];
            }
        }
        if let Some(m) = best.as_ref().filter(|_| !bands && whole_year) {
            ui.label(egui::RichText::new(crate::i18n::fmt("┅ {name}", &[("name", &m.name)])).small().color(t.text_dim));
        }
        if (d0, d1) != (r0, r1) {
            let text = crate::i18n::fmt("{a} to {b}", &[("a", &civil(d0)), ("b", &civil(d1 - 1))]);
            ui.label(egui::RichText::new(text).small().color(t.accent));
            if ui.small_button(tl!("All dates")).on_hover_text(tl!("Show every date read again (or double-click the chart)")).clicked() {
                app.ui.rslab.signal.zoom = None;
            }
        } else if last > first || series.len() > 1 {
            ui.label(egui::RichText::new(tl!("Drag across the chart to zoom into dates")).small().color(t.text_disabled));
        }
        let s = &app.ui.rslab.signal;
        if s.read + s.skipped > 0 {
            let n = crate::i18n::fmt("{n} dates, {c} cloudy skipped", &[("n", &s.read.to_string()), ("c", &s.skipped.to_string())]);
            ui.label(egui::RichText::new(n).small().color(t.text_dim));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, hidden));
}

/// The first day of each month from `d0` (the month it falls in) to before `d1`, with its year
/// and month.
pub(crate) fn month_starts(d0: i64, d1: i64) -> Vec<(i64, (i32, u32))> {
    let date = civil(d0);
    let (mut y, mut m) = (date.get(..4).and_then(|v| v.parse::<i32>().ok()).unwrap_or(2025), month_of(&date).unwrap_or(1) as u32);
    let mut out = Vec::new();
    loop {
        let day = days(i64::from(y), i64::from(m), 1);
        if day >= d1 || out.len() > 120 {
            break;
        }
        out.push((day.max(d0), (y, m)));
        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    }
    out
}

/// The years compared: one value (picked under the chart) through each year's season, each year
/// its colour, the season's months across.
fn overlay_chart(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens, target: &Target, (first, last): (i32, i32)) {
    let end = app.ui.rslab.end.clone();
    let s = &app.ui.rslab.signal;
    let bands = s.bands;
    let month = s.start_month();
    let focus = s.focus_year(&end);
    let series = s.series.clone();
    let lines = lines(bands);
    let pick = s.overlay_value.min(lines.len().saturating_sub(1));
    let Some(&(radar, v, name, _)) = lines.get(pick) else { return };
    ui.label(
        egui::RichText::new(crate::i18n::fmt("{target}: {value}, year by year", &[("target", &target.label), ("value", name)]))
            .small()
            .color(t.text),
    );
    let size = vec2(ui.available_width().max(200.0), (ui.available_height() - 40.0).max(80.0));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    let plot = egui::Rect::from_min_max(rect.min + vec2(34.0, 4.0), egui::pos2(rect.max.x - 10.0, rect.max.y - 16.0));
    p.rect_stroke(plot, 0.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let font = egui::FontId::proportional(9.5);
    let (lo, hi) = if radar {
        (-30.0, 0.0)
    } else if bands {
        (0.0, 0.5)
    } else {
        (-0.5, 1.0)
    };
    let y = |val: f64| plot.bottom() - plot.height() * (((val - lo) / (hi - lo)) as f32).clamp(-0.05, 1.05);
    // A date's place in its season: days since the season's start, of 365.
    let x = |day_in: i64| plot.left() + plot.width() * (day_in as f32 / 365.0).clamp(0.0, 1.0);
    for k in 0..12 {
        let m = (month as usize - 1 + k) % 12;
        let px = plot.left() + plot.width() * k as f32 / 12.0;
        p.line_segment([egui::pos2(px, plot.top()), egui::pos2(px, plot.bottom())], egui::Stroke::new(0.5, t.border));
        p.text(
            egui::pos2(px + plot.width() / 24.0, plot.bottom() + 2.0),
            egui::Align2::CENTER_TOP,
            tl!(MONTHS[m]),
            font.clone(),
            t.text_dim,
        );
    }
    for val in [lo, (lo + hi) / 2.0, hi] {
        let text = if radar { format!("{val:.0}") } else { format!("{val:.2}") };
        p.text(egui::pos2(plot.left() - 3.0, y(val)), egui::Align2::RIGHT_CENTER, text, font.clone(), t.text_dim);
    }
    if lo < 0.0 && !radar {
        p.line_segment([egui::pos2(plot.left(), y(0.0)), egui::pos2(plot.right(), y(0.0))], egui::Stroke::new(0.6, t.text_dim));
    }
    let id = egui::Id::unique("lee_signal_years_hidden");
    let mut hidden: Vec<i32> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let colour = |yy: i32| YEAR_COLOURS.get((yy - first).max(0) as usize % YEAR_COLOURS.len()).copied().unwrap_or(t.accent);
    let mut near: Vec<(i32, String, f64)> = Vec::new();
    let hover_in = resp.hover_pos().filter(|q| plot.contains(*q)).map(|q| (((q.x - plot.left()) / plot.width()) * 365.0) as i64);
    for yy in first..=last {
        if hidden.contains(&yy) {
            continue;
        }
        let (_, (s0, _)) = window(yy, month);
        let (_, (_, s1)) = window(yy, month);
        let pts: Vec<(i64, egui::Pos2, &Obs)> = series
            .iter()
            .filter(|o| o.radar == radar && o.day >= s0 && o.day < s1)
            .filter_map(|o| {
                let val = *o.mean.get(v)?;
                val.is_finite().then(|| (o.day - s0, egui::pos2(x(o.day - s0), y(val)), o))
            })
            .collect();
        let c = colour(yy);
        let width = if yy == focus { 2.4 } else { 1.4 };
        if pts.len() > 1 {
            p.add(egui::Shape::line(pts.iter().map(|q| q.1).collect(), egui::Stroke::new(width, c)));
        }
        for q in &pts {
            p.circle_filled(q.1, if yy == focus { 2.6 } else { 2.0 }, c);
        }
        if let Some(h) = hover_in
            && let Some(q) = pts.iter().min_by_key(|q| (q.0 - h).abs()).filter(|q| (q.0 - h).abs() <= 20)
        {
            near.push((yy, q.2.date.clone(), q.2.mean.get(v).copied().unwrap_or(f64::NAN)));
        }
    }
    // Pointing at a time of the season: each year's value nearest it.
    if let Some(h) = hover_in
        && !near.is_empty()
    {
        let hx = x(h);
        p.line_segment([egui::pos2(hx, plot.top()), egui::pos2(hx, plot.bottom())], egui::Stroke::new(1.0, t.text_dim));
        let bw = 150.0;
        let bh = near.len() as f32 * 12.0 + 6.0;
        let left = if hx + 8.0 + bw < plot.right() { hx + 8.0 } else { hx - 8.0 - bw };
        let bx = egui::Rect::from_min_size(egui::pos2(left, plot.top() + 4.0), vec2(bw, bh));
        p.rect_filled(bx, 4.0, t.pane.gamma_multiply(0.95));
        p.rect_stroke(bx, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        for (k, (yy, date, val)) in near.iter().enumerate() {
            p.text(
                bx.min + vec2(6.0, 3.0 + k as f32 * 12.0),
                egui::Align2::LEFT_TOP,
                format!("{date}  {val:.3}"),
                font.clone(),
                colour(*yy),
            );
        }
    }
    // The value compared, and each year (click to hide or show it).
    ui.horizontal_wrapped(|ui| {
        let mut chosen = pick;
        egui::ComboBox::from_id_salt("lee_signal_overlay_value").selected_text(name).width(80.0).show_ui(ui, |ui| {
            for (k, l) in lines.iter().enumerate() {
                ui.selectable_value(&mut chosen, k, l.2);
            }
        });
        app.ui.rslab.signal.overlay_value = chosen;
        for yy in first..=last {
            let off = hidden.contains(&yy);
            let c = if off { colour(yy).gamma_multiply(0.3) } else { colour(yy) };
            let mut text = egui::RichText::new(format!("━ {}", year_name(yy, month))).small().color(c);
            if yy == focus {
                text = text.strong();
            }
            if off {
                text = text.strikethrough();
            }
            if ui.selectable_label(false, text).clicked() {
                if off {
                    hidden.retain(|h| *h != yy);
                } else {
                    hidden.push(yy);
                }
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, hidden));
}

/// Each year read: what it looked like, rice's test and its NDVI peak, and where it changed.
fn year_table(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let end = app.ui.rslab.end.clone();
    let s = &app.ui.rslab.signal;
    let (first, last) = s.years(&end);
    if last <= first {
        return;
    }
    let month = s.start_month();
    let focus = s.focus_year(&end);
    let rows = year_rows(&s.series, (first, last), month, &references(app), &s.weights());
    ui.label(egui::RichText::new(tl!("Year by year")).strong())
        .on_hover_text(tl!("Each year matched on its own; click a year to match it below"));
    let mut pick: Option<i32> = None;
    egui::Grid::new("lee_signal_years").striped(true).spacing(vec2(6.0, 2.0)).show(ui, |ui| {
        for h in ["Year", "Looks like", "Rice", "NDVI peak"] {
            ui.label(egui::RichText::new(tl!(h)).small().strong());
        }
        ui.end_row();
        for r in &rows {
            let mut name = egui::RichText::new(year_name(r.year, month)).small();
            if r.year == focus {
                name = name.strong().color(t.accent);
            }
            if ui.add(egui::Button::selectable(r.year == focus, name).small()).clicked() {
                pick = Some(r.year);
            }
            match &r.best {
                Some((n, _, sc)) => {
                    let c = if *sc >= 0.6 {
                        t.green
                    } else if *sc >= GOOD {
                        t.amber
                    } else {
                        t.red
                    };
                    ui.label(egui::RichText::new(format!("{n} {sc:.2}")).small().color(c));
                }
                None if r.dates == 0 && s.busy() => {
                    ui.spinner();
                }
                None => {
                    ui.label(egui::RichText::new(tl!("too few dates")).small().color(t.text_dim));
                }
            }
            match &r.rice {
                Some((f, _, _)) => ui.label(egui::RichText::new(format!("✔ {}", f.get(5..).unwrap_or(f))).small().color(t.green)),
                None => ui.label(egui::RichText::new("—").small().color(t.text_dim)),
            }
            .on_hover_text(tl!("Flooded, then green within 150 days (the flooded date)"));
            match &r.peak {
                Some((d, v)) => ui.label(egui::RichText::new(format!("{v:.2} {}", d.get(5..).unwrap_or(d))).small()),
                None => ui.label(""),
            };
            ui.end_row();
        }
    });
    let changed = changes(&rows);
    if changed.is_empty() {
        if rows.iter().filter(|r| r.best.as_ref().is_some_and(|b| b.2 >= GOOD)).count() > 1 {
            ui.label(egui::RichText::new(tl!("✔ The same land cover every year.")).small().color(t.green));
        }
    } else {
        for (a, an, b, bn) in changed {
            let text = crate::i18n::fmt(
                "⚠ Changed: {a} {an} → {b} {bn}",
                &[("a", &year_name(a, month)), ("an", &an), ("b", &year_name(b, month)), ("bn", &bn)],
            );
            ui.label(egui::RichText::new(text).small().color(t.amber));
        }
    }
    if let Some(y) = pick {
        app.ui.rslab.signal.focus = if y == last { 0 } else { y };
    }
    ui.separator();
}

/// What the panel's target looks like: the best matches, rice's test, and whether its label
/// agrees.
fn verdict(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let Some(target) = app.ui.rslab.signal.target.clone() else { return };
    year_table(app, ui, t);
    let end = app.ui.rslab.end.clone();
    let s = &app.ui.rslab.signal;
    let series = focus_series(s, &end);
    let list = matches(&series, &references(app), s.start_month() as usize, &s.weights());
    if list.is_empty() {
        let text = if s.busy() { tl!("Reading the dates…") } else { tl!("Too few clear dates to match: try another year.") };
        ui.label(egui::RichText::new(text).color(t.text_dim));
        return;
    }
    // How much the indices, the radar and the bands each count.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(egui::RichText::new(tl!("Weights")).small()).on_hover_text(tl!(
            "How much each group counts in the match (0 leaves it out). Within a group, each value counts by how steady it is in the curve's class."
        ));
        let sig = &mut app.ui.rslab.signal;
        let mut w = sig.weights();
        let mut changed = false;
        for (k, g) in GROUPS.iter().enumerate() {
            ui.label(egui::RichText::new(tl!(g)).small());
            changed |= ui.add(egui::DragValue::new(&mut w[k]).range(0.0..=3.0).speed(0.05).fixed_decimals(1)).changed();
        }
        if changed {
            sig.weights = Some(w);
        }
    });
    ui.label(egui::RichText::new(tl!("Looks like")).strong());
    for m in list.iter().take(4) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(60.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 2.0, t.border);
            let fill = egui::Rect::from_min_size(r.min, vec2(r.width() * m.score as f32, r.height()));
            let c = if m.score >= 0.6 {
                t.green
            } else if m.score >= 0.35 {
                t.amber
            } else {
                t.red
            };
            ui.painter().rect_filled(fill, 2.0, c);
            let mark = if m.own_curve { "★ " } else { "" };
            ui.label(egui::RichText::new(format!("{:.2}  {mark}{}", m.score, m.name)).small());
        });
        // Each group's own score: which agree and which don't.
        let parts: Vec<String> = GROUPS.iter().zip(m.groups).filter_map(|(g, v)| Some(format!("{} {:.2}", tl!(g), v?))).collect();
        if !parts.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(66.0);
                ui.label(egui::RichText::new(parts.join("   ")).small().color(t.text_dim));
            });
        }
    }
    // The label against the best match: only when something matches at all.
    let best = &list[0];
    if best.score < GOOD {
        let text = crate::i18n::fmt(
            "No curve matches well (best {b}): a mixed polygon (a road, field edges, trees), or a land cover with no curve yet.",
            &[("b", &format!("{:.2}", best.score))],
        );
        ui.label(egui::RichText::new(text).small().color(t.amber));
    } else if !target.class.is_empty() {
        match group_of(&target.class) {
            Some(g) if g != best.group => {
                let own = list.iter().filter(|m| m.group == g).map(|m| m.score).reduce(f64::max).unwrap_or(0.0);
                if best.score - own > 0.15 {
                    let text = crate::i18n::fmt(
                        "⚠ Labelled {class}, but looks like {best} ({b} against {o}): check this polygon.",
                        &[
                            ("class", &target.class),
                            ("best", &best.name),
                            ("b", &format!("{:.2}", best.score)),
                            ("o", &format!("{own:.2}")),
                        ],
                    );
                    ui.label(egui::RichText::new(text).small().color(t.red));
                }
            }
            Some(_) => {
                ui.label(
                    egui::RichText::new(crate::i18n::fmt("✔ Agrees with its label, {class}.", &[("class", &target.class)]))
                        .small()
                        .color(t.green),
                );
            }
            None => {}
        }
    }
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!("Rice test")).strong()).on_hover_text(tl!(
        "Flooded (water over young plants: LSWI over NDVI, or VH under −19.5 dB), then green within 150 days (NDVI 0.55 or more)"
    ));
    match flood_then_growth(&series) {
        Some((f, peak, v)) => {
            let text = crate::i18n::fmt("✔ Flooded {f}, then NDVI {v} on {p}", &[("f", &f), ("p", &peak), ("v", &format!("{v:.2}"))]);
            ui.label(egui::RichText::new(text).small().color(t.green));
        }
        None => {
            ui.label(egui::RichText::new(tl!("✖ No flood followed by growth")).small().color(t.text_dim));
        }
    }
    let optical: Vec<&Obs> = series.iter().filter(|o| !o.radar).collect();
    if let (Some(hi), Some(lo)) = (
        optical.iter().max_by(|a, b| a.mean[NDVI].total_cmp(&b.mean[NDVI])),
        optical.iter().min_by(|a, b| a.mean[NDVI].total_cmp(&b.mean[NDVI])),
    ) {
        let text = crate::i18n::fmt(
            "NDVI from {lo} ({ld}) to {hi} ({hd})",
            &[("lo", &format!("{:.2}", lo.mean[NDVI])), ("ld", &lo.date), ("hi", &format!("{:.2}", hi.mean[NDVI])), ("hd", &hi.date)],
        );
        ui.label(egui::RichText::new(text).small().color(t.text_dim));
    }
    // Save it to the spectral library, where it is matched with from now on and classifies.
    ui.add_space(4.0);
    let key = egui::Id::unique("lee_signal_curve_class");
    let gkey = key.with("group");
    let mut class: String = ui.data(|d| d.get_temp(key)).unwrap_or_else(|| target.class.clone());
    let mut group: String = ui.data(|d| d.get_temp(gkey)).unwrap_or_else(|| level1_of(&target.class).to_string());
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut class).desired_width(100.0).hint_text(tl!("Name")));
        egui::ComboBox::from_id_salt("lee_signal_level1").selected_text(tl!(group.as_str())).width(110.0).show_ui(ui, |ui| {
            for g in LEVEL1 {
                ui.selectable_value(&mut group, g.to_string(), tl!(g));
            }
        });
    });
    let year = app.ui.rslab.signal.focus_year(&end);
    if ui
        .add_enabled(!class.trim().is_empty(), egui::Button::new(tl!("Save to Spectral Library")))
        .on_hover_text(tl!(
            "Its monthly bands, indices and radar, with their spreads, saved as a signature: kept after KHGIS closes, matched with from now on, and used by Classify with library"
        ))
        .clicked()
    {
        let month = app.ui.rslab.signal.start_month();
        let p = profile(&year_series(&app.ui.rslab.signal.series, year, month));
        let source = crate::i18n::fmt("Temporal signature: {target}, {year}", &[("target", &target.label), ("year", &year_name(year, month))]);
        save_to_library(app, vec![(class.trim().to_string(), group.clone(), p)], &source);
    }
    ui.data_mut(|d| {
        d.insert_temp(key, class);
        d.insert_temp(gkey, group);
    });
    let n = app.ui.rslab.signal.library.len();
    if n > 0 {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::fmt("{n} older curves kept in the panel", &[("n", &n.to_string())]))
                    .small()
                    .color(t.text_dim),
            );
            if ui.small_button(tl!("Clear")).clicked() {
                app.ui.rslab.signal.library.clear();
                persist_curves(app);
            }
        });
    }
}

/// Every checked training polygon: its label, what it looks like, and a flag where they differ;
/// click a row to see its curves and select it on the map.
fn check_table(app: &mut RustGisApp, ui: &mut Ui, t: &crate::theme::Tokens) {
    let rows = app.ui.rslab.signal.checks.clone();
    let done = rows.iter().filter(|r| r.stage == 2).count();
    let unlike = rows.iter().filter(|r| r.stage == 2 && flagged(r)).count();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(crate::i18n::fmt("Checked {d} of {n}", &[("d", &done.to_string()), ("n", &rows.len().to_string())]))
                .strong(),
        );
        if ui.small_button(tl!("Close")).clicked() {
            app.ui.rslab.signal.checks.clear();
        }
    });
    if done == rows.len()
        && done > 0
        && ui
            .button(tl!("Save classes to Spectral Library"))
            .on_hover_text(tl!(
                "Each training class's polygons together (the flagged ones left out) saved as one signature of its year: kept after KHGIS closes"
            ))
            .clicked()
        {
            let end = app.ui.rslab.end.clone();
            let s = &app.ui.rslab.signal;
            let label = year_name(s.focus_year(&end), s.start_month());
            let mut classes: Vec<String> = rows.iter().map(|r| r.target.class.clone()).filter(|c| !c.is_empty()).collect();
            classes.sort();
            classes.dedup();
            let sigs: Vec<(String, String, Profile)> = classes
                .into_iter()
                .map(|c| {
                    let series: Vec<Obs> =
                        rows.iter().filter(|r| r.target.class == c && r.stage == 2 && !flagged(r)).flat_map(|r| r.series.clone()).collect();
                    let g = level1_of(&c).to_string();
                    (c, g, profile(&series))
                })
                .collect();
            let source = crate::i18n::fmt("Training polygons, {year}", &[("year", &label)]);
            save_to_library(app, sigs, &source);
    }
    if done == rows.len() {
        let text = if unlike == 0 {
            tl!("Every polygon looks like its label.").to_string()
        } else {
            crate::i18n::fmt("{n} unlike their label: check them first.", &[("n", &unlike.to_string())])
        };
        ui.label(egui::RichText::new(text).small().color(if unlike == 0 { t.green } else { t.red }));
    }
    let mut open: Option<usize> = None;
    egui::Grid::new("lee_signal_check").striped(true).spacing(vec2(6.0, 2.0)).show(ui, |ui| {
        for h in ["#", "Label", "Looks like", ""] {
            ui.label(egui::RichText::new(tl!(h)).small().strong());
        }
        ui.end_row();
        // The flagged ones first.
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|k| (!(rows[*k].stage == 2 && flagged(&rows[*k])), *k));
        for k in order {
            let r = &rows[k];
            let n = r.target.feature.map_or(0, |f| f + 1);
            if ui.small_button(n.to_string()).on_hover_text(tl!("See its curves, and select it on the map")).clicked() {
                open = Some(k);
            }
            ui.label(egui::RichText::new(&r.target.class).small());
            match r.stage {
                2 if r.best.is_empty() => {
                    ui.label(egui::RichText::new(tl!("too cloudy")).small().color(t.text_dim));
                }
                2 => {
                    ui.label(egui::RichText::new(format!("{} {:.2}", r.best, r.best_score)).small());
                }
                _ => {
                    ui.spinner();
                }
            }
            if r.stage == 2 && flagged(r) {
                ui.label(egui::RichText::new("⚠").color(t.red)).on_hover_text(crate::i18n::fmt(
                    "Its label scores {o}",
                    &[("o", &r.own.map_or_else(|| "—".to_string(), |o| format!("{o:.2}")))],
                ));
            } else if r.stage == 2 && r.own.is_some() {
                ui.label(egui::RichText::new("✔").color(t.green));
            } else {
                ui.label("");
            }
            ui.end_row();
        }
    });
    if let Some(k) = open {
        let row = rows[k].clone();
        if let Some(f) = row.target.feature {
            let training = app.ui.rslab.training.clone();
            let _ = app.run("select.rows", json!({"layer": training, "rows": [f]}));
        }
        let s = &mut app.ui.rslab.signal;
        s.run += 1;
        s.read = row.series.len();
        s.skipped = 0;
        s.series = row.series;
        s.target = Some(row.target);
        // Not read again by following the selection just made.
        let st = &app.ui.rslab;
        let seen = app.session.map().layer_by_name(&st.training).map(|l| (l.dataset.features.len(), l.selection.first().copied()));
        app.ui.rslab.signal.seen = seen.unwrap_or_default();
    }
}

/// Whether a checked polygon is unlike its label: another group scores clearly more.
fn flagged(r: &CheckRow) -> bool {
    match (group_of(&r.target.class), r.own) {
        (Some(_), Some(own)) => r.best_score >= GOOD && r.best_score - own > 0.15,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(date: &str, radar: bool, ndvi: f64, lswi: f64, vh: f64) -> Obs {
        let mean = if radar { vec![vh + 6.0, vh] } else { vec![0.05, 0.08, 0.06, 0.3, 0.2, 0.1, ndvi, lswi, -0.2] };
        let n = mean.len();
        Obs { day: day_of(date).unwrap_or(0), date: date.to_string(), radar, mean, sd: vec![0.0; n] }
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(civil(days(2026, 3, 1) - 1), "2026-02-28");
        assert_eq!(civil(days(2024, 3, 1) - 1), "2024-02-29");
        let ((a, b), (d0, d1)) = window(2025, 5);
        assert_eq!((a.as_str(), b.as_str()), ("2025-05-01", "2026-04-30"));
        assert_eq!(d1 - d0, 365);
    }

    #[test]
    fn a_rice_year_matches_rice_and_passes_the_flood_test() {
        let r = REFERENCES[0];
        let mut series = Vec::new();
        for m in 0..12 {
            let date = format!("2025-{:02}-15", m + 1);
            let lswi = if m == 5 || m == 6 { 0.3 } else { 0.0 };
            series.push(obs(&date, false, r.2[m], lswi, 0.0));
            series.push(obs(&date, true, 0.0, 0.0, r.3[m]));
        }
        let list = matches(&series, &[], 5, &WEIGHTS);
        assert_eq!(list[0].group, "rice", "{:?}", list.iter().map(|m| (&m.name, m.score)).collect::<Vec<_>>());
        assert!(list[0].score > 0.9);
        let forest = list.iter().find(|m| m.group == "forest").map_or(1.0, |m| m.score);
        assert!(forest < 0.3, "{forest}");
        assert!(flood_then_growth(&series).is_some());
    }

    #[test]
    fn a_rice_year_planted_a_month_late_still_matches_rice() {
        let r = REFERENCES[0];
        let series: Vec<Obs> = (0..12).map(|m| obs(&format!("2025-{:02}-15", m + 1), false, r.2[(m + 11) % 12], 0.0, 0.0)).collect();
        assert_eq!(matches(&series, &[], 5, &WEIGHTS)[0].group, "rice");
    }

    #[test]
    fn weights_and_old_curves() {
        let r = REFERENCES[0];
        let rice: Vec<Obs> = (0..12)
            .flat_map(|m| {
                let date = format!("2025-{:02}-15", m + 1);
                [obs(&date, false, r.2[m], 0.0, 0.0), obs(&date, true, 0.0, 0.0, -12.0)]
            })
            .collect();
        // Radar unlike rice's (no flooding dip): with the radar left out, NDVI alone matches.
        let all = matches(&rice, &[], 5, &WEIGHTS);
        let optical = matches(&rice, &[], 5, &[1.0, 0.0, 0.5]);
        let score = |l: &[Match]| l.iter().find(|m| m.name == "Rain-fed rice (wet season)").map_or(0.0, |m| m.score);
        assert!(score(&optical) > 0.9, "{}", score(&optical));
        assert!(score(&all) < score(&optical));
        // A curve kept before the spreads (NDVI and VH only) still matches.
        let old = Curve { class: "Paddy".into(), ndvi: r.2.to_vec(), vh: r.3.map(Some).to_vec(), ..Curve::default() };
        let list = matches(&rice, &[old], 5, &[1.0, 0.0, 0.5]);
        assert!(list.iter().any(|m| m.own_curve && m.score > 0.9));
    }

    #[test]
    fn a_kept_curve_matches_its_own_year_best() {
        let series: Vec<Obs> = (0..12)
            .flat_map(|m| {
                let date = format!("2025-{:02}-15", m + 1);
                let n = 0.3 + 0.03 * m as f64;
                [obs(&date, false, n, 0.1, 0.0), obs(&date, true, 0.0, 0.0, -16.0 + 0.2 * m as f64)]
            })
            .collect();
        let p = profile(&series);
        let mine = Curve {
            class: "Odd crop".into(),
            mean: p.mean.iter().map(|m| m.to_vec()).collect(),
            sd: p.sd.iter().map(|m| m.to_vec()).collect(),
            ..Curve::default()
        };
        let list = matches(&series, &[mine], 5, &WEIGHTS);
        assert!(list[0].own_curve, "{:?}", list.iter().map(|m| (&m.name, m.score)).collect::<Vec<_>>());
        assert!(list[0].groups.iter().all(|g| g.is_some_and(|v| v > 0.99)));
    }

    #[test]
    fn labels_are_grouped_in_english_and_khmer() {
        assert_eq!(group_of("Paddy rice"), Some("rice"));
        assert_eq!(group_of("ស្រែ"), Some("rice"));
        assert_eq!(group_of("Cashew"), Some("tree"));
        assert_eq!(group_of("Other"), None);
    }

    /// A rice year: rice's NDVI and VH each month, a flooded June and July.
    fn rice_year(year: i32) -> Vec<Obs> {
        let r = REFERENCES[0];
        (0..12)
            .flat_map(|m| {
                let date = format!("{year}-{:02}-15", m + 1);
                let lswi = if m == 5 || m == 6 { 0.3 } else { 0.0 };
                [obs(&date, false, r.2[m], lswi, 0.0), obs(&date, true, 0.0, 0.0, r.3[m])]
            })
            .collect()
    }

    /// An evergreen forest year: NDVI high and VH steady all year.
    fn forest_year(year: i32) -> Vec<Obs> {
        (0..12)
            .flat_map(|m| {
                let date = format!("{year}-{:02}-15", m + 1);
                [obs(&date, false, 0.82, 0.35, 0.0), obs(&date, true, 0.0, 0.0, -12.5)]
            })
            .collect()
    }

    #[test]
    fn years_read_together_are_each_matched_and_a_change_is_found() {
        let mut series = forest_year(2023);
        series.extend(rice_year(2024));
        series.extend(rice_year(2025));
        // Calendar years (January starts), so each year's dates are its own.
        let rows = year_rows(&series, (2023, 2025), 1, &[], &WEIGHTS);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().map(|r| r.dates).collect::<Vec<_>>(), vec![24, 24, 24]);
        assert_eq!(rows[0].best.as_ref().map(|b| b.1.as_str()), Some("forest"), "{rows:?}");
        assert_eq!(rows[2].best.as_ref().map(|b| b.1.as_str()), Some("rice"));
        assert!(rows[0].rice.is_none() && rows[1].rice.is_some() && rows[2].rice.is_some());
        let c = changes(&rows);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!((c[0].0, c[0].2), (2023, 2024));
        // The same cover each year: no change.
        let mut steady = rice_year(2024);
        steady.extend(rice_year(2025));
        assert!(changes(&year_rows(&steady, (2024, 2025), 1, &[], &WEIGHTS)).is_empty());
    }

    #[test]
    fn a_range_of_years_is_kept_within_six_and_its_months_listed() {
        let mut s = Signal { year: 2025, from_year: 2015, from_month: 5, ..Signal::default() };
        assert_eq!(s.years(""), (2020, 2025));
        let ((a, b), (d0, d1)) = s.range("");
        assert_eq!((a.as_str(), b.as_str()), ("2020-05-01", "2026-04-30"));
        assert_eq!(month_starts(d0, d1).len(), 72);
        // The year matched: the last unless another in the range is picked.
        assert_eq!(s.focus_year(""), 2025);
        s.focus = 2022;
        assert_eq!(s.focus_year(""), 2022);
        s.focus = 2019;
        assert_eq!(s.focus_year(""), 2025);
        // A first year not before the last reads that year alone.
        s.from_year = 2025;
        assert_eq!(s.years(""), (2025, 2025));
        assert_eq!(year_name(2025, 5), "2025–26");
        assert_eq!(year_name(2025, 1), "2025");
    }

    #[test]
    fn a_year_saved_to_the_library_is_matched_from_it() {
        let series = rice_year(2025);
        let (values, spread) = library_values(&profile(&series));
        assert!(values.contains_key("m07:vh") && values.contains_key("m01:ndvi") && values.contains_key("m03:ndmi"));
        assert!(!spread.contains_key("m01:ndvi"), "no spread where every pixel was alike");
        let list = json!({"signatures": [
            {"name": "My paddy", "starter": false, "values": values, "spread": spread},
            {"name": "Water", "starter": true, "values": {"m01:ndvi": -0.1, "m02:ndvi": -0.1, "m03:ndvi": -0.1}},
        ]});
        let curves = library_curves(Some(&list));
        assert_eq!(curves.len(), 1, "starters are matched as the built-in curves, not twice");
        let best = &matches(&series, &curves, 5, &WEIGHTS)[0];
        assert!(
            best.own_curve && best.name.contains("My paddy"),
            "{:?}",
            matches(&series, &curves, 5, &WEIGHTS).iter().map(|m| (&m.name, m.score)).collect::<Vec<_>>()
        );
        assert_eq!(level1_of("Paddy rice"), "Agriculture");
        assert_eq!(level1_of("ព្រៃ"), "Forest");
    }

    #[test]
    fn a_ring_holds_its_inside() {
        let ring = vec![vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]];
        assert!(inside(&ring, 1.0, 1.0));
        assert!(!inside(&ring, 3.0, 1.0));
    }
}
