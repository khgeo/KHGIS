//! The way each line takes: straight or at 45 degrees between its stations, beside the lines it
//! shares a stretch with.

use std::collections::BTreeMap;

use super::{Metro, Spot, Style};

pub(super) fn sub(a: Spot, b: Spot) -> Spot {
    [a[0] - b[0], a[1] - b[1]]
}
pub(super) fn along(a: Spot, u: Spot, d: f64) -> Spot {
    [a[0] + u[0] * d, a[1] + u[1] * d]
}
pub(super) fn dot(a: Spot, b: Spot) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(super) fn length(a: Spot) -> f64 {
    a[0].hypot(a[1])
}
/// The unit way from `a` to `b`; to the right where they are one place.
pub(super) fn way(a: Spot, b: Spot) -> Spot {
    let d = sub(b, a);
    let n = length(d);
    if n > 1e-9 { [d[0] / n, d[1] / n] } else { [1.0, 0.0] }
}
/// To the right hand of `u` (down the page for one going right).
pub(super) fn normal(u: Spot) -> Spot {
    [-u[1], u[0]]
}

/// How far `p` is from the stretch `a` to `b`.
pub fn off(p: Spot, a: Spot, b: Spot) -> f64 {
    let d = sub(b, a);
    let n = dot(d, d);
    let t = if n > 0.0 { (dot(sub(p, a), d) / n).clamp(0.0, 1.0) } else { 0.0 };
    length(sub(p, along(a, d, t)))
}

/// The places between `a` and `b` where a way that only runs straight or at 45 degrees can turn:
/// none where one stretch does.
fn elbows(a: Spot, b: Spot) -> Vec<Vec<Spot>> {
    let d = sub(b, a);
    let (w, h) = (d[0].abs(), d[1].abs());
    let slant = w.min(h);
    if slant < 1e-6 || (w - h).abs() < 1e-6 {
        return vec![vec![]];
    }
    let (sx, sy) = (d[0].signum() * slant, d[1].signum() * slant);
    let rest = [d[0] - sx, d[1] - sy];
    // Half a cell straight, then the slant, or the slant just before the end.
    let bit = |v: f64| if v.abs() > 1.0 { v.signum() * 0.5 } else { v / 2.0 };
    let lead = rest.map(bit);
    let tail = [rest[0] - lead[0], rest[1] - lead[1]];
    vec![
        vec![[a[0] + sx, a[1] + sy]],
        vec![[a[0] + rest[0], a[1] + rest[1]]],
        vec![[a[0] + rest[0] / 2.0, a[1] + rest[1] / 2.0], [a[0] + rest[0] / 2.0 + sx, a[1] + rest[1] / 2.0 + sy]],
        vec![[a[0] + lead[0], a[1] + lead[1]], [a[0] + lead[0] + sx, a[1] + lead[1] + sy]],
        vec![[a[0] + tail[0], a[1] + tail[1]], [a[0] + tail[0] + sx, a[1] + tail[1] + sy]],
    ]
}

/// What a turn from `u` to `v` costs: little for 45 degrees, much for a sharp one.
fn turn(u: Spot, v: Spot) -> f64 {
    let c = dot(u, v).clamp(-1.0, 1.0);
    let t = c.acos() / std::f64::consts::FRAC_PI_4;
    if t < 0.1 { 0.0 } else { t * t }
}

type Pair = (u32, u32);

fn pair(a: u32, b: u32) -> Pair {
    (a.min(b), a.max(b))
}

/// Each line's stretches, as pairs of stops.
pub(super) fn legs(m: &Metro, i: usize) -> Vec<Pair> {
    let Some(l) = m.lines.get(i) else { return Vec::new() };
    let mut out: Vec<Pair> = l.stops.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect();
    if let (true, Some(a), Some(b)) = (l.ring && l.stops.len() > 2, l.stops.last(), l.stops.first())
        && a != b
    {
        out.push((*a, *b));
    }
    out
}

/// The ways between stations, in cells: for each pair joined, the turns from the lower id's.
fn ways(m: &Metro) -> BTreeMap<Pair, Vec<Spot>> {
    let at: BTreeMap<u32, Spot> = m.stations.iter().map(|s| (s.id, s.at)).collect();
    let all: Vec<Vec<Pair>> = (0..m.lines.len()).map(|i| legs(m, i)).collect();
    // Which stretches come before and after each, on each line.
    let mut beside: BTreeMap<Pair, Vec<(u32, Pair)>> = BTreeMap::new();
    for legs in &all {
        for w in legs.windows(2) {
            if let [a, b] = w {
                beside.entry(pair(a.0, a.1)).or_default().push((a.1, pair(b.0, b.1)));
                beside.entry(pair(b.0, b.1)).or_default().push((b.0, pair(a.0, a.1)));
            }
        }
    }
    let mut out: BTreeMap<Pair, Vec<Spot>> = all.iter().flatten().map(|(a, b)| (pair(*a, *b), vec![])).collect();
    let keys: Vec<Pair> = out.keys().copied().collect();
    // The first way of a stretch at `from`: to its nearest turn, or its other end.
    let leaving = |out: &BTreeMap<Pair, Vec<Spot>>, p: Pair, from: u32| -> Option<Spot> {
        let turns = out.get(&p)?;
        let (near, far) = if from == p.0 { (turns.first(), p.1) } else { (turns.last(), p.0) };
        Some(way(*at.get(&from)?, near.copied().or_else(|| at.get(&far).copied())?))
    };
    for round in 0..3 {
        for k in &keys {
            let (Some(a), Some(b)) = (at.get(&k.0), at.get(&k.1)) else { continue };
            let options = elbows(*a, *b);
            let cost = |turns: &Vec<Spot>| {
                let mut all = vec![*a];
                all.extend(turns);
                all.push(*b);
                let mut c = turns.len() as f64;
                for (from, next) in beside.get(k).into_iter().flatten() {
                    let Some(v) = leaving(&out, *next, *from) else { continue };
                    let u = if *from == k.0 { all.get(1).map(|p| way(*p, *a)) } else { all.get(all.len() - 2).map(|p| way(*p, *b)) };
                    c += u.map_or(0.0, |u| turn(u, v)) * if round == 0 { 0.7 } else { 1.3 };
                }
                // A line starts and ends straight, where it can.
                for (end, first) in [(k.0, true), (k.1, false)] {
                    if !beside.get(k).is_some_and(|b| b.iter().any(|x| x.0 == end)) {
                        let u = if first { all.get(1).map(|p| way(*a, *p)) } else { all.get(all.len() - 2).map(|p| way(*p, *b)) };
                        c += u.map_or(0.0, |u| if u[0].abs() > 0.1 && u[1].abs() > 0.1 { 1.2 } else { 0.0 });
                    }
                }
                // Not over a station it doesn't call at.
                for s in m.stations.iter().filter(|s| s.id != k.0 && s.id != k.1) {
                    let near = all.windows(2).filter_map(|w| Some(off(s.at, *w.first()?, *w.get(1)?))).fold(f64::MAX, f64::min);
                    if near < 0.55 {
                        c += 14.0 * (0.6 - near);
                    }
                }
                c
            };
            let best = options.into_iter().map(|o| (cost(&o), o)).min_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((_, o)) = best {
                out.insert(*k, o);
            }
        }
    }
    out
}

/// The ways of all lines, in millimetres.
pub(super) struct Tracks {
    /// Each line's places, with the stop a stretch leaves.
    pub lines: Vec<Vec<(Spot, usize)>>,
    /// Where each line passes each station: (station, line, place, way).
    pub calls: Vec<(u32, usize, Spot, Spot)>,
}

/// Where two ways, each a place and a direction, meet; none where they run alike.
fn meet(p: Spot, u: Spot, q: Spot, v: Spot) -> Option<Spot> {
    let c = u[0] * v[1] - u[1] * v[0];
    if c.abs() < 0.05 {
        return None;
    }
    let d = sub(q, p);
    Some(along(p, u, (d[0] * v[1] - d[1] * v[0]) / c))
}

/// A stretch of a line without a turn, through the stations on it.
struct Run {
    from: Spot,
    to: Spot,
    /// The stops on it, by their place in the line, with where each is.
    stops: Vec<(usize, Spot)>,
    /// How many places it is moved over, to the right of [`Run::facing`].
    slot: i32,
}

impl Run {
    fn way(&self) -> Spot {
        way(self.from, self.to)
    }

    /// Its way or the one against it: the one to the right, or down. Runs over each other have
    /// the same.
    fn facing(&self) -> Spot {
        let u = self.way();
        if u[0] < -1e-6 || (u[0].abs() <= 1e-6 && u[1] < 0.0) { u.map(|v| -v) } else { u }
    }

    /// Whether it lies over `o` for some way.
    fn over(&self, o: &Run) -> bool {
        let u = self.facing();
        if dot(u, o.facing()) < 0.9999 || dot(sub(o.from, self.from), normal(u)).abs() > 1e-3 {
            return false;
        }
        let span = |r: &Run| {
            let (a, b) = (dot(r.from, u), dot(r.to, u));
            (a.min(b), a.max(b))
        };
        let ((a, b), (c, d)) = (span(self), span(o));
        b.min(d) - a.max(c) > 1e-3
    }

    fn shift(&self, step: f64) -> Spot {
        normal(self.facing()).map(|v| v * f64::from(self.slot) * step)
    }
}

fn runs(m: &Metro, i: usize, ways: &BTreeMap<Pair, Vec<Spot>>, at: &BTreeMap<u32, Spot>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (n, (a, b)) in legs(m, i).iter().enumerate() {
        let (Some(pa), Some(pb)) = (at.get(a), at.get(b)) else { continue };
        let mut turns: Vec<Spot> = ways.get(&pair(*a, *b)).into_iter().flatten().map(|p| p.map(|v| v * m.cell)).collect();
        if a > b {
            turns.reverse();
        }
        let mut from = *pa;
        let last = turns.len();
        for (j, to) in turns.into_iter().chain([*pb]).enumerate() {
            if length(sub(to, from)) < 1e-6 {
                continue;
            }
            let straight = out.last().is_some_and(|r| dot(r.way(), way(from, to)) > 0.9999);
            if !straight {
                out.push(Run { from, to, stops: Vec::new(), slot: 0 });
                if j == 0 {
                    out.last_mut().into_iter().for_each(|r| r.stops.push((n, from)));
                }
            }
            if let Some(r) = out.last_mut() {
                r.to = to;
                if j == last {
                    r.stops.push((n + 1, to));
                }
            }
            from = to;
        }
    }
    out
}

/// Which side of `r` a line comes from and goes to there: below 0 the left of its facing, over 0
/// the right.
fn leans(all: &[Run], k: usize) -> f64 {
    let Some(r) = all.get(k) else { return 0.0 };
    let v = normal(r.facing());
    let side = |p: Option<Spot>| p.map_or(0.0, |p| dot(sub(p, r.from), v)).clamp(-1.0, 1.0);
    side(k.checked_sub(1).and_then(|b| all.get(b)).map(|b| b.from)) + side(all.get(k + 1).map(|n| n.to))
}

/// Moves lines that run over each other apart: the first keeps the middle, each other goes to the
/// side it comes from or leaves to.
fn apart(all: &mut [Vec<Run>]) {
    for i in 1..all.len() {
        let (done, rest) = all.split_at_mut(i);
        let Some(own) = rest.first_mut() else { continue };
        // The hand (right of the way it goes) it had beside a line on the run before.
        let mut hand: Option<(usize, f64)> = None;
        for k in 0..own.len() {
            let Some(r) = own.get(k) else { continue };
            let beside: Vec<(usize, usize, i32)> = done
                .iter()
                .enumerate()
                .flat_map(|(l, rs)| rs.iter().enumerate().filter(|(_, o)| r.over(o)).map(move |(j, o)| (l, j, o.slot)))
                .collect();
            let Some(first) = beside.first() else {
                hand = None;
                continue;
            };
            let along = if dot(r.way(), r.facing()) > 0.0 { 1.0 } else { -1.0 };
            let side = match hand.filter(|h| beside.iter().any(|b| b.0 == h.0)) {
                Some((_, h)) => h * along,
                None => {
                    // Where it, and the other, go from here; if together, where they part.
                    let mut s = leans(own, k) - done.get(first.0).map_or(0.0, |o| leans(o, first.1));
                    let mut n = k;
                    while s.abs() < 1e-6 && n + 1 < own.len() && n < k + 40 {
                        n += 1;
                        let Some(next) = own.get(n) else { break };
                        let other = done.get(first.0).and_then(|o| o.iter().position(|o| next.over(o)).map(|j| (o, j)));
                        let same = if dot(next.way(), next.facing()) > 0.0 { along } else { -along };
                        s = (leans(own, n) - other.map_or(0.0, |(o, j)| leans(o, j))) * same;
                        if other.is_none() {
                            break;
                        }
                    }
                    if s < 0.0 { -1.0 } else { 1.0 }
                }
            };
            let sign = if side < 0.0 { -1 } else { 1 };
            let free = |s: &i32| !beside.iter().any(|b| b.2 == *s);
            let slot = std::iter::once(0).chain((1..=40).map(|d| d * sign)).find(free).unwrap_or(0);
            hand = Some((first.0, side * along));
            if let Some(r) = own.get_mut(k) {
                r.slot = slot;
            }
        }
    }
}

pub(super) fn tracks(m: &Metro, st: &Style) -> Tracks {
    let at: BTreeMap<u32, Spot> = m.stations.iter().map(|s| (s.id, s.at.map(|v| v * m.cell))).collect();
    let ways = ways(m);
    let mut all: Vec<Vec<Run>> = (0..m.lines.len()).map(|i| runs(m, i, &ways, &at)).collect();
    apart(&mut all);
    let mut out = Tracks { lines: Vec::new(), calls: Vec::new() };
    for (i, runs) in all.iter().enumerate() {
        let Some(l) = m.lines.get(i) else { continue };
        let ring = l.ring && l.stops.len() > 2;
        let stop = |n: usize| l.stops.get(n % l.stops.len().max(1)).copied();
        let moved = |r: &Run, p: Spot| {
            let s = r.shift(st.step);
            [p[0] + s[0], p[1] + s[1]]
        };
        // Where a run hands over to the next.
        let join = |a: &Run, b: &Run| -> Vec<Spot> {
            let (p, q) = (moved(a, a.to), moved(b, b.from));
            let most = 2.6 * st.step * f64::from(a.slot.abs().max(b.slot.abs()).max(1));
            match meet(p, a.way(), q, b.way()) {
                Some(x) if length(sub(x, a.to)) < most => vec![x],
                _ if length(sub(p, q)) > 1e-6 => vec![p, q],
                _ => vec![p],
            }
        };
        let middle = |p: &[Spot]| p.iter().fold([0.0, 0.0], |s, q| [s[0] + q[0], s[1] + q[1]]).map(|v| v / p.len().max(1) as f64);
        let mut path: Vec<(Spot, usize)> = Vec::new();
        let closing = if ring { runs.last().zip(runs.first()).map(|(a, b)| join(a, b)) } else { None };
        for (k, r) in runs.iter().enumerate() {
            let start = match k.checked_sub(1).and_then(|b| runs.get(b)) {
                Some(b) => join(b, r),
                None => closing.clone().unwrap_or_else(|| vec![moved(r, r.from)]),
            };
            let end = match runs.get(k + 1) {
                Some(n) => join(r, n),
                None => closing.clone().unwrap_or_else(|| vec![moved(r, r.to)]),
            };
            let before = r.stops.first().map_or(0, |s| s.0);
            let leaves = if r.stops.first().is_some_and(|s| length(sub(s.1, r.from)) < 1e-6) { before } else { before.saturating_sub(1) };
            path.extend(start.iter().map(|p| (*p, leaves)));
            for (n, p) in &r.stops {
                let first = length(sub(*p, r.from)) < 1e-6;
                let last = length(sub(*p, r.to)) < 1e-6;
                // (One where two runs meet is the later one's, as its start.)
                if last && (runs.get(k + 1).is_some() || ring) {
                    if runs.get(k + 1).is_some_and(|n| n.stops.first().is_none_or(|s| length(sub(s.1, n.from)) > 1e-6))
                        && let Some(id) = stop(*n)
                    {
                        out.calls.push((id, i, middle(&end), r.way()));
                    }
                    continue;
                }
                let place = if first {
                    middle(&start)
                } else if last {
                    middle(&end)
                } else {
                    moved(r, *p)
                };
                if let Some(id) = stop(*n) {
                    out.calls.push((id, i, place, r.way()));
                }
                if !first && !last {
                    path.push((place, *n));
                }
            }
            if k + 1 == runs.len() {
                path.extend(end.iter().map(|p| (*p, r.stops.last().map_or(leaves, |s| s.0.saturating_sub(1)))));
            }
        }
        // A line with one stop still marks it.
        if runs.is_empty()
            && let Some(p) = stop(0).and_then(|s| Some((s, *at.get(&s)?)))
        {
            out.calls.push((p.0, i, p.1, [1.0, 0.0]));
        }
        out.lines.push(path);
    }
    out
}

/// How often the lines cross one another.
pub(super) fn crossings(t: &Tracks) -> usize {
    let cross = |a: Spot, b: Spot, c: Spot| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut n = 0;
    for (i, p) in t.lines.iter().enumerate() {
        for q in t.lines.iter().skip(i + 1) {
            for w in p.windows(2) {
                for v in q.windows(2) {
                    if let ([(a, _), (b, _)], [(c, _), (d, _)]) = (w, v)
                        && cross(*a, *b, *c) * cross(*a, *b, *d) < -1e-9
                        && cross(*c, *d, *a) * cross(*c, *d, *b) < -1e-9
                    {
                        n += 1;
                    }
                }
            }
        }
    }
    n
}
