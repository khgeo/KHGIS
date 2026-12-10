//! The numbers behind the charts: statistics, quantiles, densities, ticks, categories and
//! clusters.

use std::collections::HashMap;

/// What a category's bar measures over its features.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stat {
    /// The features (`value` is not read).
    #[default]
    Count,
    Sum,
    Mean,
    Median,
    Min,
    Max,
}

impl Stat {
    pub const ALL: [Stat; 6] = [Stat::Count, Stat::Sum, Stat::Mean, Stat::Median, Stat::Min, Stat::Max];
    pub fn name(self) -> &'static str {
        match self {
            Stat::Count => "count",
            Stat::Sum => "sum",
            Stat::Mean => "mean",
            Stat::Median => "median",
            Stat::Min => "min",
            Stat::Max => "max",
        }
    }
    pub fn parse(s: &str) -> Option<Stat> {
        Stat::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(s.trim())).or_else(|| match s.trim().to_ascii_lowercase().as_str() {
            "average" | "avg" => Some(Stat::Mean),
            "total" => Some(Stat::Sum),
            _ => None,
        })
    }
    /// The statistic of `v` (none for an empty list, but a count of 0).
    pub fn of(self, v: &mut [f64]) -> Option<f64> {
        if v.is_empty() {
            return (self == Stat::Count).then_some(0.0);
        }
        Some(match self {
            Stat::Count => v.len() as f64,
            Stat::Sum => v.iter().sum(),
            Stat::Mean => v.iter().sum::<f64>() / v.len() as f64,
            Stat::Median => quantile_sorted(sort(v), 0.5),
            Stat::Min => v.iter().copied().fold(f64::INFINITY, f64::min),
            Stat::Max => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        })
    }
}

/// `v` sorted (NaN last).
pub fn sort(v: &mut [f64]) -> &[f64] {
    v.sort_by(|a, b| a.total_cmp(b));
    v
}

/// The `q` quantile (0..1) of sorted `v`, linear between neighbours.
pub fn quantile_sorted(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let x = q.clamp(0.0, 1.0) * (v.len() - 1) as f64;
    let i = x.floor() as usize;
    let j = (i + 1).min(v.len() - 1);
    v[i] + (v[j] - v[i]) * (x - i as f64)
}

/// The five numbers of a box: whisker low, first quartile, median, third quartile, whisker high
/// (1.5 interquartile ranges out at most), and the outliers past the whiskers.
pub fn five(v: &mut [f64]) -> Option<([f64; 5], Vec<f64>)> {
    let s = sort(v);
    if s.is_empty() {
        return None;
    }
    let (q1, q2, q3) = (quantile_sorted(s, 0.25), quantile_sorted(s, 0.5), quantile_sorted(s, 0.75));
    let iqr = q3 - q1;
    let (lo_fence, hi_fence) = (q1 - 1.5 * iqr, q3 + 1.5 * iqr);
    let lo = s.iter().copied().find(|x| *x >= lo_fence).unwrap_or(q1);
    let hi = s.iter().rev().copied().find(|x| *x <= hi_fence).unwrap_or(q3);
    let out = s.iter().copied().filter(|x| *x < lo || *x > hi).collect();
    Some(([lo, q1, q2, q3, hi], out))
}

/// A Gaussian kernel density of `v` at `n` points from `lo` to `hi` (Silverman's bandwidth).
pub fn density(v: &[f64], lo: f64, hi: f64, n: usize) -> Vec<(f64, f64)> {
    if v.is_empty() || n < 2 {
        return Vec::new();
    }
    let len = v.len() as f64;
    let mean = v.iter().sum::<f64>() / len;
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / len.max(1.0)).sqrt();
    let mut s = v.to_vec();
    let s = sort(&mut s);
    let iqr = quantile_sorted(s, 0.75) - quantile_sorted(s, 0.25);
    let spread = if iqr > 0.0 { sd.min(iqr / 1.34) } else { sd };
    let bw = (0.9 * spread * len.powf(-0.2)).max((hi - lo).abs() * 1e-3).max(1e-12);
    // Many values: a binned estimate, so a big layer doesn't cost values × points.
    let (centres, weights): (Vec<f64>, Vec<f64>) = if v.len() > 2000 {
        let bins = 512;
        let (a, b) = (s[0], s[s.len() - 1]);
        let w = ((b - a) / bins as f64).max(1e-12);
        let mut counts = vec![0.0; bins + 1];
        for x in s {
            counts[(((x - a) / w) as usize).min(bins)] += 1.0;
        }
        counts.iter().enumerate().filter(|(_, c)| **c > 0.0).map(|(i, c)| (a + (i as f64 + 0.5) * w, *c)).unzip()
    } else {
        (s.to_vec(), vec![1.0; s.len()])
    };
    let k = 1.0 / (len * bw * (2.0 * std::f64::consts::PI).sqrt());
    (0..n)
        .map(|i| {
            let x = lo + (hi - lo) * i as f64 / (n - 1) as f64;
            let d: f64 = centres.iter().zip(&weights).map(|(c, w)| w * (-0.5 * ((x - c) / bw).powi(2)).exp()).sum();
            (x, d * k)
        })
        .collect()
}

/// About `want` round numbers spanning `lo` to `hi`: 1, 2 or 5 times a power of ten apart.
pub fn ticks(lo: f64, hi: f64, want: usize) -> Vec<f64> {
    if !(lo.is_finite() && hi.is_finite()) || hi <= lo {
        return if lo.is_finite() { vec![lo] } else { Vec::new() };
    }
    let raw = (hi - lo) / want.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    let mut t = (lo / step).ceil() * step;
    let mut out = Vec::new();
    while t <= hi + step * 1e-9 && out.len() < 50 {
        out.push(if t.abs() < step * 1e-9 { 0.0 } else { t });
        t += step;
    }
    out
}

/// A tick's text: short (12k, 3.5M), with as many decimals as its step needs.
pub fn tick_text(v: f64, step: f64) -> String {
    let a = v.abs();
    if a >= 1e9 {
        return format!("{}G", trim(v / 1e9, 2));
    }
    if a >= 1e6 {
        return format!("{}M", trim(v / 1e6, 2));
    }
    if a >= 1e4 {
        return format!("{}k", trim(v / 1e3, 1));
    }
    let decimals = if step >= 1.0 || step <= 0.0 { 0 } else { (-step.log10().floor()) as usize };
    trim(v, decimals.min(6))
}

fn trim(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// A value's text, short.
pub fn short(v: f64) -> String {
    tick_text(v, if v.fract() == 0.0 { 1.0 } else { 0.01 })
}

/// The extent of `v`, a little past each end; none for no finite values.
pub fn range(v: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let (lo, hi) = v.filter(|x| x.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    if !lo.is_finite() {
        return None;
    }
    if hi == lo {
        let d = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
        return Some((lo - d, hi + d));
    }
    Some((lo, hi))
}

/// Categories in their order of first sight, each with its rows.
pub fn categories(cells: &[super::Cell]) -> Vec<(String, Vec<usize>)> {
    let mut order: Vec<(String, Vec<usize>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        let Some(t) = c.text() else { continue };
        match at.get(&t) {
            Some(&k) => order[k].1.push(i),
            None => {
                at.insert(t.clone(), order.len());
                order.push((t, vec![i]));
            }
        }
    }
    order
}

/// Each category's measure (`stat` of `value` over its rows), largest first, the rest past
/// `most` gathered in an "Other" (whose count goes to `gathered`).
pub fn measured(cats: &[(String, Vec<usize>)], value: &[super::Cell], stat: Stat, most: usize, gathered: &mut usize) -> Vec<(String, f64)> {
    let of = |rows: &[usize]| -> Option<f64> {
        if stat == Stat::Count || value.is_empty() {
            return Some(rows.len() as f64);
        }
        let mut v: Vec<f64> = rows.iter().filter_map(|&r| value.get(r).and_then(super::Cell::num)).collect();
        stat.of(&mut v)
    };
    let mut out: Vec<(String, f64)> = cats.iter().filter_map(|(n, rows)| of(rows).map(|v| (n.clone(), v))).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    let most = most.max(1);
    if out.len() > most {
        *gathered = out.len() - (most - 1);
        let rest: Vec<usize> =
            out[most - 1..].iter().flat_map(|(n, _)| cats.iter().find(|c| &c.0 == n).map(|c| c.1.clone()).unwrap_or_default()).collect();
        out.truncate(most - 1);
        if let Some(v) = of(&rest) {
            out.push(("Other".into(), v));
        }
    }
    out
}

/// Pearson's correlation of the pairs where both are numbers.
pub fn correlation(a: &[super::Cell], b: &[super::Cell]) -> Option<f64> {
    let pairs: Vec<(f64, f64)> = a.iter().zip(b).filter_map(|(x, y)| Some((x.num()?, y.num()?))).collect();
    if pairs.len() < 3 {
        return None;
    }
    let n = pairs.len() as f64;
    let (mx, my) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (x, y) in &pairs {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx).powi(2);
        syy += (y - my).powi(2);
    }
    (sxx > 0.0 && syy > 0.0).then(|| sxy / (sxx * syy).sqrt())
}

/// The least-squares line through the pairs: slope and intercept.
pub fn trend(pairs: &[(f64, f64)]) -> Option<(f64, f64)> {
    if pairs.len() < 3 {
        return None;
    }
    let n = pairs.len() as f64;
    let (mx, my) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
    let sxx: f64 = pairs.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let slope = pairs.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / sxx;
    Some((slope, my - slope * mx))
}

/// A merge in a clustering: the two clusters joined (leaves are 0..n, merges n..), their height.
#[derive(Clone, Copy, Debug)]
pub struct Merge {
    pub a: usize,
    pub b: usize,
    pub height: f64,
}

/// Agglomerative clustering of the rows (average linkage, Euclidean distance over standardised
/// columns): the merges in order. `rows` are a few hundred at most.
pub fn cluster(rows: &[Vec<f64>]) -> Vec<Merge> {
    let n = rows.len();
    if n < 2 {
        return Vec::new();
    }
    let d = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt();
    // Clusters: their members; distances between live clusters.
    let mut members: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    let mut alive: Vec<usize> = (0..n).collect();
    let mut merges = Vec::new();
    let point = |i: usize| -> &[f64] { &rows[i] };
    while alive.len() > 1 {
        let mut best = (f64::INFINITY, 0, 1);
        for (ii, &a) in alive.iter().enumerate() {
            for &b in &alive[ii + 1..] {
                let (ma, mb) = (&members[a], &members[b]);
                let mut s = 0.0;
                for &x in ma {
                    for &y in mb {
                        s += d(point(x), point(y));
                    }
                }
                let avg = s / (ma.len() * mb.len()) as f64;
                if avg < best.0 {
                    best = (avg, a, b);
                }
            }
        }
        let (h, a, b) = best;
        let joined: Vec<usize> = members[a].iter().chain(&members[b]).copied().collect();
        members.push(joined);
        let id = members.len() - 1;
        merges.push(Merge { a, b, height: h });
        alive.retain(|&c| c != a && c != b);
        alive.push(id);
    }
    merges
}

/// The leaves of a clustering in the order a tree draws them.
pub fn leaf_order(n: usize, merges: &[Merge]) -> Vec<usize> {
    if merges.is_empty() {
        return (0..n).collect();
    }
    fn walk(c: usize, n: usize, merges: &[Merge], out: &mut Vec<usize>) {
        if c < n {
            out.push(c);
        } else if let Some(m) = merges.get(c - n) {
            walk(m.a, n, merges, out);
            walk(m.b, n, merges, out);
        }
    }
    let mut out = Vec::new();
    walk(n + merges.len() - 1, n, merges, &mut out);
    out
}
