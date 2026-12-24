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

/// The order a chart's categories stand in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// Years, months and other numbers as they follow; anything else largest first.
    #[default]
    Auto,
    Size,
    /// As the rows have them.
    Given,
    Name,
}

impl Order {
    pub const ALL: [Order; 4] = [Order::Auto, Order::Size, Order::Given, Order::Name];

    pub fn code(self) -> &'static str {
        match self {
            Order::Auto => "auto",
            Order::Size => "size",
            Order::Given => "given",
            Order::Name => "name",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Order::Auto => "Automatic order",
            Order::Size => "Largest first",
            Order::Given => "As in the data",
            Order::Name => "By name",
        }
    }

    pub fn parse(code: &str) -> Option<Order> {
        Order::ALL.into_iter().find(|o| o.code().eq_ignore_ascii_case(code.trim()))
    }

    /// Puts measured categories (largest first) in this order; `given` is theirs in the rows.
    /// The gathered "Other" stays last.
    pub fn arrange(self, m: &mut [(String, f64)], given: &[String]) {
        let place = |t: &str| -> Option<f64> {
            let t = t.trim();
            // A number, a leading one ("01 Jan"), or a month's name.
            let lead: String = t.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
            let month = || {
                let low = t.to_lowercase();
                let months = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
                let full = [
                    "january",
                    "february",
                    "march",
                    "april",
                    "may",
                    "june",
                    "july",
                    "august",
                    "september",
                    "october",
                    "november",
                    "december",
                ];
                months.iter().position(|x| *x == low).or_else(|| full.iter().position(|x| *x == low)).map(|i| i as f64)
            };
            lead.parse::<f64>().ok().filter(|_| !lead.is_empty()).or_else(month)
        };
        let end = m.len() - usize::from(m.last().is_some_and(|c| c.0 == "Other" && !given.iter().any(|g| g == "Other")));
        let Some(m) = m.get_mut(..end) else { return };
        let row = |t: &str| given.iter().position(|g| g == t).unwrap_or(usize::MAX);
        match self {
            Order::Size => {}
            Order::Given => m.sort_by_key(|c| row(&c.0)),
            Order::Name => m.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase())),
            Order::Auto => {
                if m.iter().all(|c| place(&c.0).is_some()) {
                    m.sort_by(|a, b| place(&a.0).unwrap_or(0.0).total_cmp(&place(&b.0).unwrap_or(0.0)));
                }
            }
        }
    }
}

/// What a bar's whisker shows of the values its mean is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whisker {
    #[default]
    None,
    /// The standard deviation: how the values spread.
    Sd,
    /// The standard error of the mean.
    Se,
    /// The mean's 95% confidence interval, by Student's t.
    Ci,
}

impl Whisker {
    pub const ALL: [Whisker; 4] = [Whisker::None, Whisker::Sd, Whisker::Se, Whisker::Ci];

    pub fn code(self) -> &'static str {
        match self {
            Whisker::None => "none",
            Whisker::Sd => "sd",
            Whisker::Se => "se",
            Whisker::Ci => "ci",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Whisker::None => "None",
            Whisker::Sd => "Standard deviation",
            Whisker::Se => "Standard error",
            Whisker::Ci => "95% confidence interval",
        }
    }

    pub fn parse(s: &str) -> Option<Whisker> {
        Whisker::ALL.into_iter().find(|w| w.code().eq_ignore_ascii_case(s.trim()))
    }

    /// How far it goes from the mean of `v`, each way; none for fewer than two values.
    pub fn of(self, v: &[f64]) -> Option<f64> {
        let n = v.len() as f64;
        if self == Whisker::None || v.len() < 2 {
            return None;
        }
        let mean = v.iter().sum::<f64>() / n;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
        Some(match self {
            Whisker::Sd => sd,
            Whisker::Se => sd / n.sqrt(),
            _ => t_within(0.95, n - 1.0) * sd / n.sqrt(),
        })
    }
}

/// The logarithm of the gamma function (Lanczos).
fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 6] = [
        76.180_091_729_471_46,
        -86.505_320_329_416_77,
        24.014_098_240_830_91,
        -1.231_739_572_450_155,
        0.001_208_650_973_866_179,
        -0.000_005_395_239_384_953,
    ];
    let t = x + 5.5 - (x + 0.5) * (x + 5.5).ln();
    let sum = C.iter().enumerate().fold(1.000_000_000_190_015, |s, (i, c)| s + c / (x + 1.0 + i as f64));
    (2.506_628_274_631_000_5 * sum / x).ln() - t
}

/// The regularised incomplete beta function (its continued fraction).
fn beta_in(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    if x > (a + 1.0) / (a + b + 2.0) {
        return 1.0 - beta_in(b, a, 1.0 - x);
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp() / a;
    let tiny = 1e-300;
    let keep = |v: f64| if v.abs() < tiny { tiny } else { v };
    let mut c = 1.0;
    let mut d = 1.0 / keep(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for m in 1..=300 {
        let m = f64::from(m);
        for k in
            [m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m)), -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0))]
        {
            d = 1.0 / keep(1.0 + k * d);
            c = keep(1.0 + k / c);
            h *= d * c;
        }
        if (d * c - 1.0).abs() < 1e-14 {
            break;
        }
    }
    front * h
}

/// The chance of a Student's t at least as far from nought as `t`, both ways.
pub fn t_beyond(t: f64, df: f64) -> f64 {
    if !t.is_finite() { 0.0 } else { beta_in(df / 2.0, 0.5, df / (df + t * t)) }
}

/// How far from nought a Student's t is `share` (0.95) of the time.
pub fn t_within(share: f64, df: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1e4);
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if t_beyond(mid, df) > 1.0 - share { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

/// A least-squares line and how good it is.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub slope: f64,
    pub at_0: f64,
    pub r2: f64,
    /// Of a slope as steep by chance.
    pub p: f64,
    pub n: usize,
}

/// The line through the pairs, with its R² and the p-value of its slope.
pub fn fit(pairs: &[(f64, f64)]) -> Option<Fit> {
    let (slope, at_0) = trend(pairs)?;
    let n = pairs.len();
    let my = pairs.iter().map(|p| p.1).sum::<f64>() / n as f64;
    let all: f64 = pairs.iter().map(|p| (p.1 - my).powi(2)).sum();
    let left: f64 = pairs.iter().map(|p| (p.1 - slope * p.0 - at_0).powi(2)).sum();
    if n < 3 || all <= 0.0 {
        return None;
    }
    let r2 = (1.0 - left / all).clamp(0.0, 1.0);
    let df = n as f64 - 2.0;
    let t = (r2 * df / (1.0 - r2).max(1e-300)).sqrt();
    Some(Fit { slope, at_0, r2, p: t_beyond(t, df), n })
}

/// A number with three figures that count: `0.112`, `2.35`, `1,240`.
pub fn figures(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let places = (2 - v.abs().log10().floor() as i32).clamp(0, 8) as usize;
    let s = if v.abs() < 1e-6 || v.abs() >= 1e9 { format!("{v:.2e}") } else { format!("{v:.places$}") };
    s.replace('-', "−")
}

/// A count with its thousands parted: `12,430`.
pub fn grouped(n: usize) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A p-value as papers write it.
pub fn p_text(p: f64) -> String {
    if p < 0.001 { "p < 0.001".into() } else { format!("p = {p:.3}") }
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
