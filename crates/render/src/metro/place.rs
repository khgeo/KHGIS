//! Places for the stations of a map that has none yet: each line along a row of its own, the
//! stations it shares on one of the rows that share them, and what comes later further right.

use std::collections::{BTreeMap, HashMap};

use super::{Metro, Spot, route, style};

/// Cells between stations and between rows.
const ACROSS: f64 = 2.0;
const DOWN: f64 = 2.0;

/// The orders to try: all of a few lines, else swaps of neighbours from the one they have.
fn best_rows(n: usize, cost: &dyn Fn(&[usize]) -> f64) -> Vec<usize> {
    let mut best: Vec<usize> = (0..n).collect();
    let mut low = cost(&best);
    let mut better = true;
    while better {
        better = false;
        for i in 0..n {
            for j in i + 1..n {
                // Both a swap of two and a move of one past the others.
                for whole in [false, true] {
                    let mut o = best.clone();
                    if whole {
                        let x = o.remove(i);
                        o.insert(j, x);
                    } else {
                        o.swap(i, j);
                    }
                    let c = cost(&o);
                    if c < low - 1e-9 {
                        (best, low, better) = (o, c, true);
                    }
                }
            }
        }
    }
    best
}

/// Gives every station a place, from the order the lines call in.
pub fn arrange(m: &mut Metro) {
    let n = m.lines.len();
    let shared: Vec<(u32, Vec<usize>)> = m.stations.iter().map(|s| (s.id, m.lines_at(s.id))).filter(|(_, l)| l.len() > 1).collect();
    let order = {
        let shared = &shared;
        best_rows(n, &|o: &[usize]| {
            let mut row = vec![0usize; n];
            for (k, l) in o.iter().enumerate() {
                if let Some(r) = row.get_mut(*l) {
                    *r = k;
                }
            }
            let at = |l: &usize| row.get(*l).copied().unwrap_or(0) as f64;
            // Those that meet are near, the line with the most in the middle; else as given.
            let far = shared.iter().map(|(_, ls)| {
                let (lo, hi) = ls.iter().map(at).fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
                // Rows between that don't call there are crossed.
                let skipped = (hi - lo + 1.0) - ls.len() as f64;
                (hi - lo) + 3.0 * skipped
            });
            far.sum::<f64>() + o.iter().enumerate().map(|(k, l)| (k as f64 - *l as f64).abs() * 0.01).sum::<f64>()
        })
    };
    let mut row = vec![0.0; n];
    for (k, l) in order.iter().enumerate() {
        if let Some(r) = row.get_mut(*l) {
            *r = k as f64 * DOWN;
        }
    }
    let row_of = |l: usize| row.get(l).copied().unwrap_or(0.0);
    // A shared station is on the middle one of its lines' rows.
    let mut y: HashMap<u32, f64> = HashMap::new();
    for (id, ls) in &shared {
        let mut rows: Vec<f64> = ls.iter().map(|l| row_of(*l)).collect();
        rows.sort_by(f64::total_cmp);
        y.insert(*id, rows.get((rows.len() - 1) / 2).copied().unwrap_or(0.0));
    }
    for (i, l) in m.lines.iter().enumerate() {
        for s in &l.stops {
            y.entry(*s).or_insert_with(|| row_of(i));
        }
    }
    // As far right as the longest way to it, slants given their room; a way back is let go.
    let mut steps: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    let mut after: HashMap<u32, Vec<u32>> = HashMap::new();
    for l in &m.lines {
        for w in l.stops.windows(2) {
            if let [a, b] = w
                && !leads(&after, *b, *a)
            {
                let rise = (y.get(a).copied().unwrap_or(0.0) - y.get(b).copied().unwrap_or(0.0)).abs();
                // (Half a cell straight at either end of a slant.)
                steps.insert((*a, *b), if rise > 0.0 { rise + 1.0 } else { ACROSS });
                after.entry(*a).or_default().push(*b);
            }
        }
    }
    let mut x: HashMap<u32, f64> = m.stations.iter().map(|s| (s.id, 0.0)).collect();
    for _ in 0..m.stations.len() {
        let mut moved = false;
        for ((a, b), d) in &steps {
            let to = x.get(a).copied().unwrap_or(0.0) + d;
            if x.get(b).copied().unwrap_or(0.0) < to - 1e-9 {
                x.insert(*b, to);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    // Stations of one line: spread evenly between those it shares, or close before its first.
    let fixed: std::collections::HashSet<u32> = shared.iter().map(|s| s.0).collect();
    for l in &m.lines {
        let held: Vec<usize> = (0..l.stops.len()).filter(|k| l.stops.get(*k).is_some_and(|s| fixed.contains(s))).collect();
        let at = |x: &HashMap<u32, f64>, k: usize| l.stops.get(k).and_then(|s| x.get(s)).copied().unwrap_or(0.0);
        if let Some(first) = held.first() {
            for k in (0..*first).rev() {
                let step = l.stops.get(k).zip(l.stops.get(k + 1)).and_then(|(a, b)| steps.get(&(*a, *b))).copied().unwrap_or(ACROSS);
                let to = at(&x, k + 1) - step;
                if let Some(s) = l.stops.get(k) {
                    x.insert(*s, to);
                }
            }
        }
        for w in held.windows(2) {
            if let [a, b] = w
                && b - a > 1
            {
                let (xa, xb) = (at(&x, *a), at(&x, *b));
                let step =
                    |k: usize| l.stops.get(k).zip(l.stops.get(k + 1)).and_then(|(a, b)| steps.get(&(*a, *b))).copied().unwrap_or(ACROSS);
                let all: f64 = (*a..*b).map(step).sum();
                let mut gone = 0.0;
                for k in a + 1..*b {
                    gone += step(k - 1);
                    let t = gone / all;
                    if let (Some(s), true) = (l.stops.get(k), xb > xa) {
                        x.insert(*s, ((xa + (xb - xa) * t) * 2.0).round() / 2.0);
                    }
                }
            }
        }
    }
    let left = x.values().copied().fold(f64::MAX, f64::min);
    let mut loose = 0.0;
    for s in &mut m.stations {
        s.at = match y.get(&s.id) {
            Some(y) => [x.get(&s.id).copied().unwrap_or(0.0) - left, *y],
            // On no line: a row of their own.
            None => {
                loose += ACROSS;
                [loose - ACROSS, n as f64 * DOWN]
            }
        };
    }
    rings(m);
}

/// A lone ring is laid out as one.
fn rings(m: &mut Metro) {
    if m.lines.len() != 1 {
        return;
    }
    let Some(l) = m.lines.first().filter(|l| l.ring && l.stops.len() > 3) else { return };
    let n = l.stops.len();
    let r = (n as f64 * ACROSS / std::f64::consts::TAU).max(2.0);
    let places: Vec<(u32, Spot)> = l
        .stops
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let a = std::f64::consts::TAU * k as f64 / n as f64 - std::f64::consts::FRAC_PI_2;
            (*s, [((r + r * a.cos()) * 2.0).round() / 2.0, ((r + r * a.sin()) * 2.0).round() / 2.0])
        })
        .collect();
    for (id, at) in places {
        if let Some(s) = m.station_mut(id) {
            s.at = at;
        }
    }
}

/// Whether the ways kept so far lead from `a` to `b`.
fn leads(after: &HashMap<u32, Vec<u32>>, a: u32, b: u32) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut open = vec![a];
    while let Some(s) = open.pop() {
        if s == b {
            return true;
        }
        if seen.insert(s) {
            open.extend(after.get(&s).into_iter().flatten());
        }
    }
    false
}

/// Puts the lines in the order they cross least in, where they run side by side.
pub fn untangle(m: &mut Metro) {
    let n = m.lines.len();
    if !(2..=16).contains(&n) {
        return;
    }
    let st = style(m);
    let lines = m.lines.clone();
    let of = |o: &[usize]| Metro { lines: o.iter().filter_map(|i| lines.get(*i).cloned()).collect(), ..m.clone() };
    let count = |o: &[usize]| {
        // As given, of those that cross as little.
        let moved: f64 = o.iter().enumerate().map(|(k, l)| (k as f64 - *l as f64).abs()).sum();
        route::crossings(&route::tracks(&of(o), &st)) as f64 + moved * 1e-3
    };
    let best = best_rows(n, &count);
    m.lines = of(&best).lines;
}

/// Puts stations on the grid, `step` of a cell fine.
pub fn snap(m: &mut Metro, step: f64) {
    if step > 0.0 {
        for s in &mut m.stations {
            s.at = s.at.map(|v| (v / step).round() * step);
        }
    }
}
