//! Streets drawn at their real size from their centre lines: carriageway, kerbs, sidewalks, median,
//! lane markings, crossings, trees and lamps. Everything is in metres on a plane (x east, y north);
//! traffic keeps to the right.

use std::collections::HashMap;

use geo::algorithm::buffer::{Buffer, BufferStyle, LineCap, LineJoin};
use geo::{BooleanOps, LineString, MultiLineString, MultiPolygon};

use crate::siteplan::{Poly, from_geo, union_all};

/// The middle of a street.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Median {
    #[default]
    None,
    /// Two solid yellow lines.
    Double,
    /// A planted strip between kerbs.
    Green,
}

/// How a street is built.
#[derive(Clone, Debug, PartialEq)]
pub struct StreetParams {
    /// The carriageway's width, median included, kerb to kerb.
    pub width: f64,
    pub lanes: usize,
    /// The left and right sidewalks' widths; 0: none.
    pub sidewalks: [f64; 2],
    /// The kerb's width; 0: none.
    pub kerb: f64,
    pub median: Median,
    /// The planted strip's width.
    pub median_width: f64,
    pub markings: bool,
    /// Zebra crossings and stop lines where streets meet.
    pub crossings: bool,
    /// The corners' radius where streets meet; 0: sharp.
    pub corner: f64,
    /// Metres between trees; 0: none.
    pub trees: f64,
    /// Metres between lamps; 0: none.
    pub lamps: f64,
}

impl Default for StreetParams {
    fn default() -> Self {
        StreetParams {
            width: 7.0,
            lanes: 2,
            sidewalks: [2.0, 2.0],
            kerb: 0.25,
            median: Median::None,
            median_width: 2.0,
            markings: true,
            crossings: true,
            corner: 4.0,
            trees: 10.0,
            lamps: 0.0,
        }
    }
}

/// A street's parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Streets {
    pub road: Vec<Poly>,
    pub kerb: Vec<Poly>,
    pub sidewalk: Vec<Poly>,
    pub median: Vec<Poly>,
    /// Painted marks; true: yellow, else white.
    pub marks: Vec<(Poly, bool)>,
    pub trees: Vec<[f64; 2]>,
    pub lamps: Vec<[f64; 2]>,
    /// Where three or more streets meet.
    pub junctions: usize,
}

type P = [f64; 2];

fn dist(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The way from `a` to `b`, one metre long.
fn way(a: P, b: P) -> P {
    let d = dist(a, b).max(1e-9);
    [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
}

/// `line` moved `d` metres to its right, its corners mitred.
fn beside(line: &[P], d: f64) -> Vec<P> {
    if d == 0.0 || line.len() < 2 {
        return line.to_vec();
    }
    let right = |w: P| [w[1], -w[0]];
    (0..line.len())
        .map(|i| {
            let before = i.checked_sub(1).map(|j| right(way(line[j], line[i])));
            let after = line.get(i + 1).map(|n| right(way(line[i], *n)));
            let n = match (before, after) {
                (Some(a), Some(b)) => {
                    let m = [a[0] + b[0], a[1] + b[1]];
                    // A bend back on itself isn't drawn out to a spike.
                    let k = 2.0 / (m[0] * m[0] + m[1] * m[1]).max(0.8);
                    [m[0] * k, m[1] * k]
                }
                (a, b) => a.or(b).unwrap_or([0.0, 0.0]),
            };
            [line[i][0] + n[0] * d, line[i][1] + n[1] * d]
        })
        .collect()
}

/// The band `half` metres either side of `lines`.
fn band(lines: &[Vec<P>], half: f64, round: bool) -> MultiPolygon<f64> {
    if half <= 0.0 || lines.is_empty() {
        return MultiPolygon::new(Vec::new());
    }
    let ls: Vec<LineString<f64>> = lines.iter().map(|l| l.iter().map(|p| (p[0], p[1])).collect()).collect();
    let cap = if round { LineCap::Round(0.2) } else { LineCap::Butt };
    MultiLineString::new(ls).buffer_with_style(BufferStyle::new(half).line_cap(cap).line_join(LineJoin::Round(0.2)))
}

/// `m` with its inner corners rounded by `r` metres.
fn rounded(m: MultiPolygon<f64>, r: f64) -> MultiPolygon<f64> {
    if r <= 0.0 {
        return m;
    }
    let style = |d: f64| BufferStyle::new(d).line_join(LineJoin::Round(0.2));
    m.buffer_with_style(style(r)).buffer_with_style(style(-r))
}

/// Where the segments `a`–`b` and `c`–`d` cross, away from their ends.
fn crossing(a: P, b: P, c: P, d: P) -> Option<P> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let k = r[0] * s[1] - r[1] * s[0];
    if k.abs() < 1e-9 {
        return None;
    }
    let w = [c[0] - a[0], c[1] - a[1]];
    let (t, u) = ((w[0] * s[1] - w[1] * s[0]) / k, (w[0] * r[1] - w[1] * r[0]) / k);
    ((-1e-6..=1.0 + 1e-6).contains(&t) && (-1e-6..=1.0 + 1e-6).contains(&u)).then(|| lerp(a, b, t))
}

/// `lines` with those that meet end to end, only two of them at a point, made one: a street drawn
/// in pieces has its markings and trees go on through them.
fn joined(lines: Vec<Vec<P>>) -> Vec<Vec<P>> {
    let key = |p: P| ((p[0] * 2.0).round() as i64, (p[1] * 2.0).round() as i64);
    // How many lines pass or end at each point.
    let mut arms: HashMap<(i64, i64), usize> = HashMap::new();
    for l in &lines {
        for (i, p) in l.iter().enumerate() {
            *arms.entry(key(*p)).or_default() += usize::from(i > 0) + usize::from(i + 1 < l.len());
        }
    }
    let mut ends: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        for p in [l.first(), l.last()].into_iter().flatten() {
            ends.entry(key(*p)).or_default().push(i);
        }
    }
    let mut used = vec![false; lines.len()];
    let mut out = Vec::new();
    for i in 0..lines.len() {
        if std::mem::replace(&mut used[i], true) {
            continue;
        }
        let mut l = lines[i].clone();
        // On from its end, then (turned round) from its start; and as it was drawn again.
        for _ in 0..2 {
            while let Some(k) = l.last().map(|p| key(*p)).filter(|k| arms.get(k) == Some(&2)) {
                let Some(j) = ends.get(&k).and_then(|v| v.iter().copied().find(|j| !used[*j])) else { break };
                used[j] = true;
                let mut more = lines[j].clone();
                if more.first().map(|p| key(*p)) != Some(k) {
                    more.reverse();
                }
                l.extend(more.into_iter().skip(1));
            }
            l.reverse();
        }
        out.push(l);
    }
    out
}

/// Where three or more ways meet: ends or bends shared by lines, and lines crossing or touching.
pub fn junctions(lines: &[Vec<P>]) -> Vec<P> {
    // Points within half a metre are one.
    let key = |p: P| ((p[0] * 2.0).round() as i64, (p[1] * 2.0).round() as i64);
    let mut arms: HashMap<(i64, i64), (P, usize)> = HashMap::new();
    for l in lines {
        for (i, p) in l.iter().enumerate() {
            let n = usize::from(i > 0) + usize::from(i + 1 < l.len());
            arms.entry(key(*p)).or_insert((*p, 0)).1 += n;
        }
    }
    let mut found: Vec<P> = arms.values().filter(|a| a.1 > 2).map(|a| a.0).collect();
    // Segments over a grid of 50 m, each pair looked at once.
    const CELL: f64 = 50.0;
    let mut grid: HashMap<(i64, i64), Vec<(P, P, usize, usize)>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        for (j, w) in l.windows(2).enumerate() {
            let at = |v: f64| (v / CELL).floor() as i64;
            for x in at(w[0][0].min(w[1][0]))..=at(w[0][0].max(w[1][0])) {
                for y in at(w[0][1].min(w[1][1]))..=at(w[0][1].max(w[1][1])) {
                    grid.entry((x, y)).or_default().push((w[0], w[1], i, j));
                }
            }
        }
    }
    for cell in grid.values() {
        for (n, a) in cell.iter().enumerate() {
            for b in &cell[n + 1..] {
                if a.2 == b.2 && a.3.abs_diff(b.3) < 2 {
                    continue;
                }
                let Some(p) = crossing(a.0, a.1, b.0, b.1) else { continue };
                // Two lines meeting end to end are one street going on.
                let end = |q: P, r: P| dist(p, q) < 0.5 || dist(p, r) < 0.5;
                if !(end(a.0, a.1) && end(b.0, b.1)) {
                    found.push(p);
                }
            }
        }
    }
    found.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut out: Vec<P> = Vec::new();
    for p in found {
        if !out.iter().rev().take_while(|q| p[0] - q[0] < 2.0).any(|q| dist(*q, p) < 2.0) {
            out.push(p);
        }
    }
    out
}

/// A stretch of a line clear of junctions, and whether each end stops at one.
struct Stretch {
    line: Vec<P>,
    cut: [bool; 2],
}

/// `lines` without what is within `r` metres of `at`.
fn clear_of(lines: &[Vec<P>], at: &[P], r: f64) -> Vec<Stretch> {
    let mut out = Vec::new();
    // Junctions by a grid of their own reach.
    let cell = r.max(1.0);
    let key = |p: P| ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<P>> = HashMap::new();
    for p in at {
        grid.entry(key(*p)).or_default().push(*p);
    }
    let near = |p: P| {
        let (x, y) = key(p);
        (-1..=1).any(|i| (-1..=1).any(|j| grid.get(&(x + i, y + j)).is_some_and(|v| v.iter().any(|q| dist(*q, p) < r))))
    };
    for l in lines {
        let mut now: Vec<P> = Vec::new();
        let mut began_cut = false;
        let mut inside = l.first().is_some_and(|p| near(*p));
        if let Some(p) = l.first().filter(|_| !inside) {
            now.push(*p);
        }
        for w in l.windows(2) {
            let steps = (dist(w[0], w[1]) / 0.5).ceil().max(1.0) as usize;
            for k in 1..=steps {
                let p = lerp(w[0], w[1], k as f64 / steps as f64);
                let hit = near(p);
                if hit && !inside {
                    now.push(lerp(w[0], w[1], (k - 1) as f64 / steps as f64));
                    out.push(Stretch { line: std::mem::take(&mut now), cut: [began_cut, true] });
                } else if !hit && inside {
                    now = vec![p];
                    began_cut = true;
                } else if !hit && k == steps {
                    now.push(p);
                }
                inside = hit;
            }
        }
        if !inside {
            out.push(Stretch { line: now, cut: [began_cut, false] });
        }
    }
    for s in &mut out {
        s.line.dedup_by(|a, b| dist(*a, *b) < 1e-6);
    }
    out.retain(|s| s.line.len() > 1);
    out
}

fn length(l: &[P]) -> f64 {
    l.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// The point `d` metres along `l`, and the way it runs there.
fn along(l: &[P], mut d: f64) -> Option<(P, P)> {
    let mut last = None;
    for w in l.windows(2) {
        let n = dist(w[0], w[1]);
        if n <= 0.0 {
            continue;
        }
        last = Some((w[1], way(w[0], w[1])));
        if d <= n {
            return Some((lerp(w[0], w[1], d / n), way(w[0], w[1])));
        }
        d -= n;
    }
    last
}

/// `l` without `d` metres at each end; `None` when hardly anything is left.
fn shortened(l: &[P], d: f64) -> Option<Vec<P>> {
    let n = length(l) - 2.0 * d;
    if n < 2.0 {
        return None;
    }
    let mut out = vec![along(l, d)?.0];
    let mut at = 0.0;
    for w in l.windows(2) {
        at += dist(w[0], w[1]);
        if at > d && at < d + n {
            out.push(w[1]);
        }
    }
    out.push(along(l, d + n)?.0);
    Some(out)
}

/// A bar `long` metres along the way `w` and `wide` across it, about `p`.
fn bar(p: P, w: P, long: f64, wide: f64) -> Poly {
    let (l, r) = ([w[0] * long / 2.0, w[1] * long / 2.0], [w[1] * wide / 2.0, -w[0] * wide / 2.0]);
    vec![vec![
        [p[0] - l[0] - r[0], p[1] - l[1] - r[1]],
        [p[0] + l[0] - r[0], p[1] + l[1] - r[1]],
        [p[0] + l[0] + r[0], p[1] + l[1] + r[1]],
        [p[0] - l[0] + r[0], p[1] - l[1] + r[1]],
    ]]
}

/// Where a street's lanes part, metres right of its middle, but the middle itself.
pub fn lane_lines(p: &StreetParams) -> Vec<f64> {
    let half = if p.median == Median::Green { (p.width - p.median_width) / 2.0 } else { p.width / 2.0 };
    let inner = p.width / 2.0 - half;
    let each = p.lanes.max(1) / 2;
    if p.lanes % 2 == 1 {
        // An odd count: from kerb to kerb, no middle line.
        let w = p.width / p.lanes as f64;
        return (1..p.lanes).map(|i| i as f64 * w - p.width / 2.0).collect();
    }
    (1..each).flat_map(|i| [-1.0, 1.0].map(|s| s * (inner + half * i as f64 / each as f64))).collect()
}

/// The streets along `lines`.
pub fn build(lines: &[Vec<P>], p: &StreetParams) -> Streets {
    let lines: Vec<Vec<P>> = lines
        .iter()
        .map(|l| {
            let mut l = l.clone();
            l.dedup_by(|a, b| dist(*a, *b) < 0.01);
            l
        })
        .filter(|l| l.len() > 1)
        .collect();
    let lines = joined(lines);
    let at = junctions(&lines);
    let half = p.width / 2.0;
    // Streets end square, and are round where they meet.
    let street = |half: f64, corner: f64| {
        let meet: Vec<Vec<P>> = at.iter().map(|q| vec![[q[0] - 0.01, q[1]], [q[0] + 0.01, q[1]]]).collect();
        rounded(union_all(vec![band(&lines, half, false), band(&meet, half, true)]), corner)
    };
    let road = street(half, p.corner);
    let kerbed = if p.kerb > 0.0 { street(half + p.kerb, (p.corner - p.kerb).max(0.0)) } else { road.clone() };
    let mut out = Streets { junctions: at.len(), ..Streets::default() };
    // The sidewalks: the same both sides as one band round the street, else a strip on each side.
    let [left, right] = p.sidewalks;
    let edge = half + p.kerb;
    let walks = if left > 0.0 && (left - right).abs() < 1e-9 {
        street(edge + left, (p.corner - left).max(0.5))
    } else {
        let side = |w: f64, s: f64| band(&lines.iter().map(|l| beside(l, s * (edge + w / 2.0))).collect::<Vec<_>>(), w / 2.0, false);
        union_all(vec![side(left, -1.0), side(right, 1.0)])
    };
    out.sidewalk = from_geo(&walks.difference(&kerbed));
    out.kerb = from_geo(&kerbed.difference(&road));
    // Lines and planting stop short of a junction, further back for its crossings.
    let zebra = 3.0;
    let bend = half + p.corner.min(half) * 0.6 + 0.8;
    let reach = bend + if p.crossings { zebra + 0.6 } else { 0.0 };
    let free = clear_of(&lines, &at, reach);
    let mut paved = road;
    if p.median == Median::Green {
        // Its round ends stop where the street does.
        let strips: Vec<Vec<P>> = free.iter().filter_map(|s| shortened(&s.line, p.median_width / 2.0 + 0.3)).collect();
        let island = band(&strips, p.median_width / 2.0, true);
        paved = paved.difference(&island);
        let planted = band(&strips, (p.median_width / 2.0 - p.kerb.max(0.15)).max(0.1), true);
        out.kerb.extend(from_geo(&island.difference(&planted)));
        out.median = from_geo(&planted);
    }
    out.road = from_geo(&paved);
    if p.markings {
        let solid: Vec<Vec<P>> = free.iter().map(|s| s.line.clone()).collect();
        let mut stripe = |d: f64, w: f64, yellow: bool| {
            let beside: Vec<Vec<P>> = solid.iter().map(|l| beside(l, d)).collect();
            out.marks.extend(from_geo(&band(&beside, w / 2.0, false)).into_iter().map(|q| (q, yellow)));
        };
        for s in [-1.0, 1.0] {
            stripe(s * (half - 0.3), 0.12, false);
        }
        if p.median == Median::Double {
            for s in [-1.0, 1.0] {
                stripe(s * 0.12, 0.12, true);
            }
        }
        let mut dashed = lane_lines(p);
        if p.lanes.is_multiple_of(2) && p.median == Median::None {
            dashed.push(0.0);
        }
        for s in &free {
            for d in &dashed {
                let l = beside(&s.line, *d);
                let n = length(&l);
                let mut t = 1.5;
                while t + 1.5 <= n {
                    if let Some((q, w)) = along(&l, t) {
                        out.marks.push((bar(q, w, 3.0, 0.14), false));
                    }
                    t += 7.0;
                }
            }
        }
    }
    if p.crossings {
        for s in &free {
            for (k, cut) in s.cut.iter().enumerate() {
                if !cut {
                    continue;
                }
                // At the stretch's end, looking into the junction.
                let mut l = s.line.clone();
                if k == 0 {
                    l.reverse();
                }
                let (Some(z), Some(y)) = (l.last().copied(), l.len().checked_sub(2).map(|i| l[i])) else { continue };
                let w = way(y, z);
                let ahead = |d: f64, r: f64| [z[0] + w[0] * d + w[1] * r, z[1] + w[1] * d - w[0] * r];
                let bars = ((p.width - 0.8) / 1.0).floor().max(1.0) as usize;
                for b in 0..bars {
                    let r = (b as f64 - (bars as f64 - 1.0) / 2.0) * 1.0;
                    out.marks.push((bar(ahead(zebra / 2.0 + 0.2, r), w, zebra, 0.5), false));
                }
                // Drivers keep right: the stop line is across their side.
                let inner = if p.median == Median::Green { p.median_width / 2.0 } else { 0.0 };
                let across = half - inner - 0.5;
                if p.lanes > 1 && across > 0.5 && length(&s.line) > 4.0 {
                    out.marks.push((bar(ahead(-0.8, inner + 0.2 + across / 2.0), [w[1], -w[0]], across, 0.35), false));
                }
            }
        }
    }
    // Trees along the sidewalks' outer edge (or the roadside), lamps by the kerb between them.
    for (step, first, trees) in [(p.trees, 0.5, true), (p.lamps, 0.0, false)] {
        if step < 1.0 {
            continue;
        }
        for s in &free {
            for (side, walk) in [(-1.0, left), (1.0, right)] {
                if !trees && walk <= 0.0 && left + right > 0.0 {
                    continue;
                }
                let d = if !trees {
                    edge + 0.4
                } else if walk > 0.0 {
                    edge + walk - (walk * 0.35).min(0.9)
                } else {
                    edge + 1.6
                };
                let l = beside(&s.line, side * d);
                let n = length(&l);
                let mut t = step * first + 1.0;
                while t < n {
                    if let Some((q, _)) = along(&l, t) {
                        if trees { out.trees.push(q) } else { out.lamps.push(q) }
                    }
                    t += step;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(ps: &[Poly]) -> f64 {
        let ring =
            |r: &[P]| (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>().abs() / 2.0;
        ps.iter().map(|p| p.iter().enumerate().map(|(i, r)| if i == 0 { ring(r) } else { -ring(r) }).sum::<f64>()).sum()
    }

    #[test]
    fn a_crossroads_is_one_street_with_its_crossings() {
        let lines = vec![vec![[-100.0, 0.0], [100.0, 0.0]], vec![[0.0, -100.0], [0.0, 100.0]]];
        assert_eq!(junctions(&lines), [[0.0, 0.0]]);
        let s = build(&lines, &StreetParams::default());
        assert_eq!((s.junctions, s.road.len(), s.sidewalk.len()), (1, 1, 4), "a sidewalk on each corner");
        // Two roads 200 m by 7 m, less where they cross, with their round corners.
        let a = area(&s.road);
        assert!((2751.0..2751.0 + 30.0).contains(&a), "{a}");
        // Six bars and a stop line on each of four arms; nothing is painted in the middle.
        let bars = s.marks.iter().filter(|m| m.0[0].len() == 4).count();
        assert!(bars > 28, "{bars}");
        assert!(s.marks.iter().flat_map(|m| &m.0[0]).all(|q| q[0].hypot(q[1]) > 4.5));
        assert!(!s.trees.is_empty() && s.trees.iter().all(|t| t[0].abs().min(t[1].abs()) > 4.0));
        assert!(s.marks.iter().all(|m| !m.1));
    }

    #[test]
    fn lines_meeting_end_to_end_go_on_and_a_t_is_a_junction() {
        let on = vec![vec![[0.0, 0.0], [50.0, 0.0]], vec![[50.0, 0.0], [100.0, 0.0]]];
        assert!(junctions(&on).is_empty());
        let back = vec![on[0].clone(), vec![[100.0, 0.0], [50.0, 0.0]]];
        assert_eq!(joined(back), [vec![[0.0, 0.0], [50.0, 0.0], [100.0, 0.0]]]);
        let t = vec![vec![[0.0, 0.0], [100.0, 0.0]], vec![[50.0, 0.0], [50.0, 60.0]]];
        assert_eq!(junctions(&t), [[50.0, 0.0]]);
    }

    #[test]
    fn a_boulevard_has_its_median_and_one_sidewalk() {
        let p = StreetParams { width: 16.0, lanes: 4, median: Median::Green, sidewalks: [0.0, 3.0], ..StreetParams::default() };
        assert_eq!(lane_lines(&p), [-4.5, 4.5]);
        let s = build(&[vec![[0.0, 0.0], [100.0, 0.0]]], &p);
        assert_eq!(s.median.len(), 1);
        assert!(s.median[0][0].iter().all(|q| (0.0..=100.0).contains(&q[0])));
        // Right of a line drawn eastwards is south.
        assert!(s.sidewalk.iter().flatten().flatten().all(|q| q[1] < -8.0));
        assert!((area(&s.sidewalk) - 300.0).abs() < 5.0);
        assert_eq!(lane_lines(&StreetParams { lanes: 3, width: 9.0, ..StreetParams::default() }), [-1.5, 1.5]);
    }
}
