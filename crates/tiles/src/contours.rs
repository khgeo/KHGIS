//! Contour lines from elevation tiles, as vector tiles: a vector source whose tile address is an
//! elevation (`raster-dem`) tile's address with [`MARK`] after it (`…/{z}/{x}/{y}.png#khgis-
//! contours=terrarium;z={z}`) draws, in its `contours` layer, the lines traced through that tile
//! at an interval that suits its zoom ([`interval`]). Each line has its height (`ele`, metres) and
//! whether it is an index line (`index`, 1 every fifth line; else 0), so a style can draw index
//! lines bolder and label them along the line, as topographic maps do. The cache asks for the
//! elevation tile and keeps the traced tile as long as it keeps that ([`tile`]).
//!
//! The lines are traced by marching squares (the method of Lorensen and Cline, 1987, in two
//! dimensions) on the tile's heights smoothed a little, joined into lines across the cells, and
//! thinned by Douglas and Peucker's method (1973).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use tiny_skia::Pixmap;

use crate::cache::Payload;
use crate::mvt::{Feature, GeomKind, Layer, Tile, Value};
use crate::style::DemEncoding;

/// What follows an elevation tile's address to make it a contour tile.
pub const MARK: &str = "#khgis-contours=";

/// The vector tile's units a side.
const EXTENT: u32 = 4096;

/// The most lines a tile is traced at: past this its interval is widened.
const MAX_LEVELS: usize = 200;

/// The traced tiles kept: at most this many, each as long as its elevation tile lives.
const KEPT: usize = 512;

/// For a contour tile's address, the elevation tile's address, its encoding and its zoom.
pub(crate) fn split(url: &str) -> Option<(&str, DemEncoding, u8)> {
    let (base, spec) = url.split_once(MARK)?;
    let mut encoding = DemEncoding::Terrarium;
    let mut z = 0u8;
    for part in spec.split(';') {
        match part.split_once('=') {
            Some(("z", v)) => z = v.trim().parse().ok()?,
            None if part.eq_ignore_ascii_case("terrarium") => encoding = DemEncoding::Terrarium,
            None if part.eq_ignore_ascii_case("mapbox") => encoding = DemEncoding::Mapbox,
            _ => return None,
        }
    }
    Some((base, encoding, z))
}

/// The interval between lines (metres) at tile zoom `z`, and every how many lines an index line
/// falls: wide in a whole range seen at once, tighter as the ground nears.
pub fn interval(z: u8) -> (f64, u32) {
    match z {
        0..=8 => (500.0, 5),
        9 => (200.0, 5),
        10 => (100.0, 5),
        11 => (50.0, 5),
        12 => (20.0, 5),
        13 => (20.0, 5),
        _ => (10.0, 5),
    }
}

fn kept() -> &'static Mutex<HashMap<String, (Weak<Payload>, Arc<Payload>)>> {
    static KEPT_TILES: OnceLock<Mutex<HashMap<String, (Weak<Payload>, Arc<Payload>)>>> = OnceLock::new();
    KEPT_TILES.get_or_init(Default::default)
}

/// The contour tile `url` names, traced from `dem`, its elevation tile: the same tile while that
/// is the same (a renderer keeps its meshes by the tile), traced again when it changes.
pub(crate) fn tile(url: &str, dem: &Arc<Payload>, encoding: DemEncoding, z: u8) -> Arc<Payload> {
    if let Ok(k) = kept().lock()
        && let Some((from, made)) = k.get(url)
        && from.upgrade().is_some_and(|d| Arc::ptr_eq(&d, dem))
    {
        return made.clone();
    }
    let made = Arc::new(match &**dem {
        Payload::Image(pm) => Payload::Vector(trace(pm, encoding, z)),
        _ => Payload::Empty,
    });
    if let Ok(mut k) = kept().lock() {
        if k.len() >= KEPT {
            k.retain(|_, (from, _)| from.strong_count() > 0);
            if k.len() >= KEPT {
                k.clear();
            }
        }
        k.insert(url.to_string(), (Arc::downgrade(dem), made.clone()));
    }
    made
}

/// The tile's heights, a column and row beyond each edge (the edge's own), smoothed once by a
/// 3 × 3 box so a line follows the ground, not each pixel's rounding: `w + 2` by `h + 2`.
fn heights(pm: &Pixmap, encoding: DemEncoding) -> (Vec<f32>, usize, usize) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let at = |x: usize, y: usize| {
        pm.pixel(x.min(w.saturating_sub(1)) as u32, y.min(h.saturating_sub(1)) as u32).map_or(f32::NAN, |p| {
            // A pixel's colour, unpremultiplied (elevation tiles are opaque, so it is as it was).
            let c = p.demultiply();
            encoding.height([c.red(), c.green(), c.blue()])
        })
    };
    let (gw, gh) = (w + 2, h + 2);
    let raw: Vec<f32> =
        (0..gh).flat_map(|j| (0..gw).map(move |i| (i, j))).map(|(i, j)| at(i.saturating_sub(1), j.saturating_sub(1))).collect();
    let get = |i: isize, j: isize| raw.get((j.clamp(0, gh as isize - 1) as usize) * gw + i.clamp(0, gw as isize - 1) as usize).copied();
    let smooth = (0..gh as isize)
        .flat_map(|j| (0..gw as isize).map(move |i| (i, j)))
        .map(|(i, j)| {
            let (mut sum, mut n) = (0.0f32, 0.0f32);
            for dj in -1..=1 {
                for di in -1..=1 {
                    if let Some(v) = get(i + di, j + dj).filter(|v| v.is_finite()) {
                        sum += v;
                        n += 1.0;
                    }
                }
            }
            if n > 0.0 { sum / n } else { f32::NAN }
        })
        .collect();
    (smooth, gw, gh)
}

/// The contour lines through an elevation tile at zoom `z`, as a vector tile's `contours` layer.
pub(crate) fn trace(pm: &Pixmap, encoding: DemEncoding, z: u8) -> Tile {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    if w < 2 || h < 2 {
        return Tile { layers: Vec::new() };
    }
    let (grid, gw, gh) = heights(pm, encoding);
    let (lo, hi) = grid.iter().filter(|v| v.is_finite()).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    let (mut step, every) = interval(z);
    if !(lo.is_finite() && hi.is_finite()) {
        return Tile { layers: Vec::new() };
    }
    // Too many lines for one tile (a cliff seen from afar): wider, keeping index lines on the
    // same heights.
    while ((f64::from(hi) - f64::from(lo)) / step) as usize > MAX_LEVELS {
        step *= f64::from(every);
    }
    // A grid point's place in tile units: the tile's pixel centres, the extra column and row half
    // a pixel past each edge, so neighbouring tiles' lines meet.
    let (kx, ky) = (f64::from(EXTENT) / w as f64, f64::from(EXTENT) / h as f64);
    let place = |x: f64, y: f64| [((x - 0.5) * kx) as f32, ((y - 0.5) * ky) as f32];
    let mut features = Vec::new();
    // Lines at heights above sea level only: the sea's floor isn't drawn.
    let first = ((f64::from(lo) / step).ceil() as i64).max(1);
    let last = (f64::from(hi) / step).floor() as i64;
    for n in first..=last {
        let level = n as f64 * step;
        let index = (level / (step * f64::from(every))).fract().abs() < 1e-6;
        for line in march(&grid, gw, gh, level as f32) {
            let pts: Vec<[f32; 2]> = thin(&line, 0.35).into_iter().map(|(x, y)| place(x, y)).collect();
            if pts.len() >= 2 {
                features.push(Feature {
                    id: None,
                    kind: GeomKind::LineString,
                    geometry: vec![pts],
                    props: vec![("ele".into(), Value::Number(level)), ("index".into(), Value::Number(if index { 1.0 } else { 0.0 }))],
                });
            }
        }
    }
    Tile { layers: vec![Layer { name: "contours".into(), extent: EXTENT, features }] }
}

/// The lines at `level` through `grid` (`gw` × `gh` heights), each a list of points in grid
/// units, joined across cells.
fn march(grid: &[f32], gw: usize, gh: usize, level: f32) -> Vec<Vec<(f64, f64)>> {
    let v = |i: usize, j: usize| grid.get(j * gw + i).copied().unwrap_or(f32::NAN);
    // Where a level crosses an edge: a horizontal edge from (i, j) to (i + 1, j) is 2k, a
    // vertical one from (i, j) to (i, j + 1) 2k + 1, k = j·gw + i.
    let h_edge = |i: usize, j: usize| ((j * gw + i) * 2) as u64;
    let v_edge = |i: usize, j: usize| ((j * gw + i) * 2 + 1) as u64;
    let cross = |a: f32, b: f32| f64::from(((level - a) / (b - a)).clamp(0.0, 1.0));
    let mut points: HashMap<u64, (f64, f64)> = HashMap::new();
    let mut segments: Vec<(u64, u64)> = Vec::new();
    for j in 0..gh - 1 {
        for i in 0..gw - 1 {
            let (a, b, c, d) = (v(i, j), v(i + 1, j), v(i + 1, j + 1), v(i, j + 1));
            if ![a, b, c, d].iter().all(|x| x.is_finite()) {
                continue;
            }
            let case = usize::from(a > level) | usize::from(b > level) << 1 | usize::from(c > level) << 2 | usize::from(d > level) << 3;
            if case == 0 || case == 15 {
                continue;
            }
            let (top, right, bottom, left) = (h_edge(i, j), v_edge(i + 1, j), h_edge(i, j + 1), v_edge(i, j));
            let mut at = |e: u64| {
                points.entry(e).or_insert_with(|| {
                    if e == top {
                        (i as f64 + cross(a, b), j as f64)
                    } else if e == right {
                        ((i + 1) as f64, j as f64 + cross(b, c))
                    } else if e == bottom {
                        (i as f64 + cross(d, c), (j + 1) as f64)
                    } else {
                        (i as f64, j as f64 + cross(a, d))
                    }
                });
                e
            };
            // The cell's corners above the level, clockwise from its top left: which edges the
            // line crosses (a saddle split by the cell's middle).
            let centre = (a + b + c + d) / 4.0 > level;
            let pairs: &[(u64, u64)] = &match case {
                1 | 14 => [(left, top), (0, 0)],
                2 | 13 => [(top, right), (0, 0)],
                4 | 11 => [(right, bottom), (0, 0)],
                8 | 7 => [(bottom, left), (0, 0)],
                3 | 12 => [(left, right), (0, 0)],
                6 | 9 => [(top, bottom), (0, 0)],
                5 if centre => [(left, bottom), (top, right)],
                5 => [(left, top), (right, bottom)],
                10 if centre => [(top, left), (right, bottom)],
                _ => [(top, right), (bottom, left)],
            };
            for &(p, q) in pairs {
                if p != q {
                    segments.push((at(p), at(q)));
                }
            }
        }
    }
    join(&segments, &points)
}

/// Segments that share an edge's crossing joined into lines.
fn join(segments: &[(u64, u64)], points: &HashMap<u64, (f64, f64)>) -> Vec<Vec<(f64, f64)>> {
    let mut by_edge: HashMap<u64, Vec<usize>> = HashMap::new();
    for (k, (p, q)) in segments.iter().enumerate() {
        by_edge.entry(*p).or_default().push(k);
        by_edge.entry(*q).or_default().push(k);
    }
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    let next =
        |from: u64, used: &[bool]| by_edge.get(&from).and_then(|ks| ks.iter().copied().find(|k| !used.get(*k).copied().unwrap_or(true)));
    for start in 0..segments.len() {
        if used.get(start).copied().unwrap_or(true) {
            continue;
        }
        used[start] = true;
        let Some(&(p, q)) = segments.get(start) else { continue };
        let mut edges = std::collections::VecDeque::from([p, q]);
        // Onward from its end, then back from its start.
        for forward in [true, false] {
            loop {
                let end = if forward { edges.back() } else { edges.front() }.copied();
                let Some(end) = end else { break };
                let Some(k) = next(end, &used) else { break };
                used[k] = true;
                let Some(&(a, b)) = segments.get(k) else { break };
                let other = if a == end { b } else { a };
                if forward {
                    edges.push_back(other);
                } else {
                    edges.push_front(other);
                }
            }
        }
        lines.push(edges.iter().filter_map(|e| points.get(e).copied()).collect());
    }
    lines
}

/// `line` thinned (Douglas and Peucker): the points within `tolerance` grid units of the line
/// through their neighbours kept go.
fn thin(line: &[(f64, f64)], tolerance: f64) -> Vec<(f64, f64)> {
    if line.len() <= 2 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    if let Some(k) = keep.first_mut() {
        *k = true;
    }
    if let Some(k) = keep.last_mut() {
        *k = true;
    }
    let mut stack = vec![(0usize, line.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        let (Some(a), Some(b)) = (line.get(s), line.get(e)) else { continue };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        let mut far = (0.0, 0usize);
        for (k, p) in line.iter().enumerate().take(e).skip(s + 1) {
            let d = if len > 0.0 { ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len } else { (p.0 - a.0).hypot(p.1 - a.1) };
            if d > far.0 {
                far = (d, k);
            }
        }
        if far.0 > tolerance {
            if let Some(k) = keep.get_mut(far.1) {
                *k = true;
            }
            stack.push((s, far.1));
            stack.push((far.1, e));
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Terrarium tile of `size` pixels whose height at a pixel is `f(x, y)` metres.
    fn terrarium(size: u32, f: impl Fn(f64, f64) -> f64) -> Pixmap {
        let mut pm = Pixmap::new(size, size).unwrap();
        for (k, px) in pm.pixels_mut().iter_mut().enumerate() {
            let (x, y) = ((k as u32 % size) as f64, (k as u32 / size) as f64);
            let v = f(x, y) + 32768.0;
            let r = (v / 256.0).floor();
            let g = (v - r * 256.0).floor();
            let b = ((v - r * 256.0 - g) * 256.0).floor();
            *px = tiny_skia::PremultipliedColorU8::from_rgba(r as u8, g as u8, b as u8, 255).unwrap();
        }
        pm
    }

    #[test]
    fn a_contour_tile_address_names_its_elevation_tile() {
        let url = "https://example.com/terrarium/12/3263/1916.png#khgis-contours=terrarium;z=12";
        let (base, enc, z) = split(url).unwrap();
        assert_eq!(base, "https://example.com/terrarium/12/3263/1916.png");
        assert_eq!(enc, DemEncoding::Terrarium);
        assert_eq!(z, 12);
        assert!(split("https://example.com/a.png").is_none());
        assert!(split("https://example.com/a.png#khgis-contours=terrarium;z=x").is_none());
        assert!(matches!(split("https://e.com/a.png#khgis-contours=mapbox;z=3"), Some((_, DemEncoding::Mapbox, 3))));
    }

    #[test]
    fn a_hill_has_closed_rings_at_each_interval_and_index_lines_every_fifth() {
        // A round hill 700 m high in a 256-pixel tile at zoom 11 (50 m apart, index every 250 m).
        let pm = terrarium(256, |x, y| 700.0 - ((x - 128.0).powi(2) + (y - 128.0).powi(2)).sqrt() * 6.0);
        let t = trace(&pm, DemEncoding::Terrarium, 11);
        let lines = &t.layers[0].features;
        let mut eles: Vec<f64> = lines
            .iter()
            .filter_map(|f| match f.prop("ele") {
                Some(Value::Number(n)) => Some(*n),
                _ => None,
            })
            .collect();
        eles.sort_by(f64::total_cmp);
        eles.dedup();
        assert_eq!(eles.first().copied(), Some(50.0));
        assert_eq!(eles.last().copied(), Some(650.0));
        assert!(eles.windows(2).all(|w| (w[1] - w[0] - 50.0).abs() < 1e-9));
        for f in lines {
            let Some(Value::Number(e)) = f.prop("ele") else { panic!() };
            let index = matches!(f.prop("index"), Some(Value::Number(n)) if *n == 1.0);
            assert_eq!(index, (e % 250.0).abs() < 1e-9, "{e}");
            // Each ring inside the tile is one closed line, its points at the hill's radius.
            let r = (700.0 - e) / 6.0;
            if r < 120.0 {
                let pts = &f.geometry[0];
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                assert!((a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0, "{e}: closed");
                for p in pts {
                    let (x, y) = (f64::from(p[0]) / 16.0 + 0.5 - 1.0, f64::from(p[1]) / 16.0 + 0.5 - 1.0);
                    let d = ((x - 128.0).powi(2) + (y - 128.0).powi(2)).sqrt();
                    assert!((d - r).abs() < 2.5, "{e}: {d} against {r}");
                }
            }
        }
        // Flat ground and the sea have none.
        assert!(trace(&terrarium(64, |_, _| 300.0), DemEncoding::Terrarium, 12).layers[0].features.is_empty());
        assert!(trace(&terrarium(64, |x, _| -400.0 + x), DemEncoding::Terrarium, 12).layers[0].features.is_empty());
    }

    #[test]
    fn a_cliff_seen_from_afar_is_drawn_at_a_wider_interval() {
        // 4000 m across one tile at zoom 14 (10 m apart): over 200 lines, so wider.
        let t = trace(&terrarium(64, |x, _| x * 64.0), DemEncoding::Terrarium, 14);
        let n = t.layers[0].features.len();
        assert!(n > 0 && n <= MAX_LEVELS, "{n}");
    }

    #[test]
    fn the_same_elevation_tile_gives_the_same_contour_tile() {
        let dem = Arc::new(Payload::Image(terrarium(32, |x, y| x * 20.0 + y)));
        let url = "https://e.com/t.png#khgis-contours=terrarium;z=12";
        let a = tile(url, &dem, DemEncoding::Terrarium, 12);
        let b = tile(url, &dem, DemEncoding::Terrarium, 12);
        assert!(Arc::ptr_eq(&a, &b));
        let other = Arc::new(Payload::Image(terrarium(32, |x, _| x * 20.0)));
        assert!(!Arc::ptr_eq(&a, &tile(url, &other, DemEncoding::Terrarium, 12)));
    }

    #[test]
    fn thinning_keeps_the_ends_and_corners() {
        let line: Vec<(f64, f64)> = (0..=10).map(|i| (f64::from(i), 0.0)).chain((1..=10).map(|i| (10.0, f64::from(i)))).collect();
        assert_eq!(thin(&line, 0.1), vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
    }
}
