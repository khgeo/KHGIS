//! Statistical tests and models of columns of numbers, defined as R's `stats` package defines
//! them, so a result can be checked against it: normality (Shapiro–Wilk), comparisons of groups
//! (t, Mann–Whitney, Wilcoxon, analysis of variance with Tukey's comparisons, Kruskal–Wallis with
//! Dunn's), counts (chi-square), correlation, linear and logistic regression, principal
//! components and k-means.
//!
//! Each takes finite numbers only (the caller leaves missing ones out) and gives `None` where the
//! data can't answer: too few values, or no spread. p values are two-sided.

// Matrices and paired columns are walked by place.
#![allow(clippy::needless_range_loop, reason = "matrices and paired columns are walked by place")]

/// The natural logarithm of the gamma function (Lanczos, g = 7).
pub fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin().abs()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let t = x + 7.5;
    let a = C.iter().enumerate().skip(1).fold(C[0], |a, (i, c)| a + c / (x + i as f64));
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// The regularised incomplete beta function I_x(a, b).
pub fn inc_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // The continued fraction converges fast on one side of the mean.
    if x > (a + 1.0) / (a + b + 2.0) {
        return 1.0 - inc_beta(b, a, 1.0 - x);
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp() / a;
    let tiny = 1e-300;
    let safe = |v: f64| if v.abs() < tiny { tiny } else { v };
    let mut c = 1.0;
    let mut d = 1.0 / safe(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for m in 1..500 {
        let m = f64::from(m);
        let even = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m));
        d = 1.0 / safe(1.0 + even * d);
        c = safe(1.0 + even / c);
        h *= d * c;
        let odd = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0));
        d = 1.0 / safe(1.0 + odd * d);
        c = safe(1.0 + odd / c);
        h *= d * c;
        if (d * c - 1.0).abs() < 1e-15 {
            break;
        }
    }
    (front * h).clamp(0.0, 1.0)
}

/// The upper regularised incomplete gamma function Q(a, x).
pub fn inc_gamma_upper(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    let front = (a * x.ln() - x - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, a);
        for _ in 0..1000 {
            n += 1.0;
            term *= x / n;
            sum += term;
            if term.abs() < sum.abs() * 1e-16 {
                break;
            }
        }
        return (1.0 - front * sum).clamp(0.0, 1.0);
    }
    let tiny = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / tiny;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..1000 {
        let i = f64::from(i);
        let an = -i * (i - a);
        b += 2.0;
        d = an * d + b;
        d = 1.0 / if d.abs() < tiny { tiny } else { d };
        c = b + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        h *= d * c;
        if (d * c - 1.0).abs() < 1e-16 {
            break;
        }
    }
    (front * h).clamp(0.0, 1.0)
}

/// The share of a normal distribution above `z`.
pub fn normal_above(z: f64) -> f64 {
    let q = 0.5 * inc_gamma_upper(0.5, z * z / 2.0);
    if z >= 0.0 { q } else { 1.0 - q }
}

/// The two-sided p value of `z`.
pub fn normal_p(z: f64) -> f64 {
    (2.0 * normal_above(z.abs())).min(1.0)
}

/// The value a normal distribution is under with probability `p`.
pub fn normal_quantile(p: f64) -> f64 {
    let (mut lo, mut hi) = (-40.0, 40.0);
    // From the tail that keeps its digits.
    let (q, flip) = if p < 0.5 { (p, true) } else { (1.0 - p, false) };
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if normal_above(mid) > q { lo = mid } else { hi = mid }
    }
    let z = (lo + hi) / 2.0;
    if flip { -z } else { z }
}

/// The two-sided p value of Student's t.
pub fn t_p(t: f64, df: f64) -> f64 {
    if t.is_infinite() { 0.0 } else { inc_beta(df / 2.0, 0.5, df / (df + t * t)) }
}

/// The t whose two-sided p value is `p`.
pub fn t_quantile(p: f64, df: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1e6);
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if t_p(mid, df) > p { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

pub fn f_p(f: f64, d1: f64, d2: f64) -> f64 {
    if f <= 0.0 { 1.0 } else { inc_beta(d2 / 2.0, d1 / 2.0, d2 / (d2 + d1 * f)) }
}

pub fn chi2_p(x: f64, df: f64) -> f64 {
    inc_gamma_upper(df / 2.0, x / 2.0)
}

/// The share of the studentized range of `k` means above `q`, with `df` degrees of freedom:
/// Tukey's comparisons' p value.
pub fn tukey_p(q: f64, k: usize, df: f64) -> f64 {
    if q <= 0.0 || k < 2 {
        return 1.0;
    }
    let phi = |z: f64| (-z * z / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
    // The range of k normal values under w.
    let range = |w: f64| -> f64 {
        let n = 200;
        let (a, b) = (-8.0, 8.0);
        let h = (b - a) / f64::from(n);
        let f = |z: f64| phi(z) * (normal_above(z) - normal_above(z + w)).max(0.0).powi(k as i32 - 1);
        let mut s = f(a) + f(b);
        for i in 1..n {
            s += f(a + h * f64::from(i)) * if i % 2 == 1 { 4.0 } else { 2.0 };
        }
        (k as f64 * s * h / 3.0).min(1.0)
    };
    if df > 5000.0 {
        return (1.0 - range(q)).clamp(0.0, 1.0);
    }
    // Over the spread of the standard deviation (a chi over the root of its degrees of freedom).
    let ln_c = (df / 2.0) * df.ln() - ln_gamma(df / 2.0) - (df / 2.0 - 1.0) * std::f64::consts::LN_2;
    let density = |s: f64| if s <= 0.0 { 0.0 } else { (ln_c + (df - 1.0) * s.ln() - df * s * s / 2.0).exp() };
    let wide = 8.0 / (2.0 * df).sqrt();
    let (a, b) = ((1.0 - wide).max(0.0), 1.0 + wide);
    let n = 120;
    let h = (b - a) / f64::from(n);
    let g = |s: f64| density(s) * range(q * s);
    let mut sum = g(a) + g(b);
    for i in 1..n {
        sum += g(a + h * f64::from(i)) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    (1.0 - sum * h / 3.0).clamp(0.0, 1.0)
}

pub fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

/// The sample variance (n − 1).
pub fn variance(v: &[f64]) -> f64 {
    let m = mean(v);
    v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (v.len().max(2) - 1) as f64
}

fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s
}

/// The value `p` (0 to 1) of the way through sorted values, as R's type 7.
pub fn quantile(sorted: &[f64], p: f64) -> f64 {
    let at = (sorted.len().max(1) - 1) as f64 * p;
    let get = |i: usize| sorted.get(i.min(sorted.len().max(1) - 1)).copied().unwrap_or(f64::NAN);
    let lo = at.floor();
    get(lo as usize) + (get(at.ceil() as usize) - get(lo as usize)) * (at - lo)
}

/// What a column of numbers is like.
#[derive(Clone, Copy, Debug)]
pub struct Summary {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
    pub sum: f64,
    /// Bias-corrected, as spreadsheets' SKEW and KURT (excess).
    pub skew: f64,
    pub kurtosis: f64,
    /// Half the 95 % confidence interval of the mean.
    pub ci: f64,
}

pub fn summary(v: &[f64]) -> Option<Summary> {
    let s = sorted(v);
    let (n, min, max) = (v.len(), *s.first()?, *s.last()?);
    let nf = n as f64;
    let (m, sd) = (mean(v), if n > 1 { variance(v).sqrt() } else { f64::NAN });
    let z = |p: i32| v.iter().map(|x| ((x - m) / sd).powi(p)).sum::<f64>();
    let skew = if n > 2 && sd > 0.0 { nf / ((nf - 1.0) * (nf - 2.0)) * z(3) } else { f64::NAN };
    let kurtosis = if n > 3 && sd > 0.0 {
        nf * (nf + 1.0) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * z(4) - 3.0 * (nf - 1.0).powi(2) / ((nf - 2.0) * (nf - 3.0))
    } else {
        f64::NAN
    };
    let ci = if n > 1 { t_quantile(0.05, nf - 1.0) * sd / nf.sqrt() } else { f64::NAN };
    Some(Summary {
        n,
        mean: m,
        sd,
        min,
        q1: quantile(&s, 0.25),
        median: quantile(&s, 0.5),
        q3: quantile(&s, 0.75),
        max,
        sum: v.iter().sum(),
        skew,
        kurtosis,
        ci,
    })
}

/// The Shapiro–Wilk test (Royston 1995) of 3 to 5000 values: W and its p value. A longer column
/// is tested on 5000 values spread through its order.
pub fn shapiro(v: &[f64]) -> Option<(f64, f64)> {
    let mut x = sorted(v);
    if x.len() > 5000 {
        let n = x.len();
        x = (0..5000).filter_map(|i| x.get(i * (n - 1) / 4999).copied()).collect();
    }
    let n = x.len();
    if n < 3 || x[n - 1] - x[0] < 1e-300 {
        return None;
    }
    let nf = n as f64;
    let poly = |c: &[f64], x: f64| c.iter().rev().fold(0.0, |a, c| a * x + c);
    let half = n / 2;
    let mut a = vec![0.0; half];
    if n == 3 {
        a[0] = std::f64::consts::FRAC_1_SQRT_2;
    } else {
        let m: Vec<f64> = (0..half).map(|i| normal_quantile((i as f64 + 1.0 - 0.375) / (nf + 0.25))).collect();
        let summ2 = 2.0 * m.iter().map(|m| m * m).sum::<f64>();
        let ssumm2 = summ2.sqrt();
        let rsn = 1.0 / nf.sqrt();
        let a1 = poly(&[0.0, 0.221_157, -0.147_981, -2.071_19, 4.434_685, -2.706_056], rsn) - m[0] / ssumm2;
        let (from, fac) = if n > 5 {
            let a2 = -m[1] / ssumm2 + poly(&[0.0, 0.042_981, -0.293_762, -1.752_461, 5.682_633, -3.582_633], rsn);
            a[1] = a2;
            (2, ((summ2 - 2.0 * m[0] * m[0] - 2.0 * m[1] * m[1]) / (1.0 - 2.0 * a1 * a1 - 2.0 * a2 * a2)).sqrt())
        } else {
            (1, ((summ2 - 2.0 * m[0] * m[0]) / (1.0 - 2.0 * a1 * a1)).sqrt())
        };
        a[0] = a1;
        for i in from..half {
            a[i] = -m[i] / fac;
        }
    }
    let mu = mean(&x);
    let ss: f64 = x.iter().map(|v| (v - mu) * (v - mu)).sum();
    let b: f64 = (0..half).map(|i| a[i] * (x[n - 1 - i] - x[i])).sum();
    let w = (b * b / ss).min(1.0);
    let p = if n == 3 {
        (1.909_859_317_102_74 * (w.sqrt().asin() - std::f64::consts::FRAC_PI_3)).clamp(0.0, 1.0)
    } else {
        let y = (1.0 - w).max(1e-300).ln();
        let (z, m, s) = if n <= 11 {
            let g = poly(&[-2.273, 0.459], nf);
            if y >= g {
                return Some((w, 1e-99));
            }
            (
                -(g - y).ln(),
                poly(&[0.544, -0.399_78, 0.025_054, -6.714e-4], nf),
                poly(&[1.3822, -0.778_57, 0.062_767, -0.002_032_2], nf).exp(),
            )
        } else {
            let l = nf.ln();
            (y, poly(&[-1.5861, -0.310_82, -0.083_751, 0.003_891_5], l), poly(&[-0.4803, -0.082_676, 0.003_030_2], l).exp())
        };
        normal_above((z - m) / s)
    };
    Some((w, p))
}

/// A t test.
#[derive(Clone, Copy, Debug)]
pub struct TTest {
    pub t: f64,
    pub df: f64,
    pub p: f64,
    /// The difference (of means, or from the value tested), and its 95 % confidence interval.
    pub diff: f64,
    pub ci: (f64, f64),
    /// Cohen's d.
    pub d: f64,
}

fn t_test(diff: f64, se: f64, df: f64, sd: f64) -> Option<TTest> {
    if !(se > 0.0 && df > 0.0) {
        return None;
    }
    let t = diff / se;
    let half = t_quantile(0.05, df) * se;
    Some(TTest { t, df, p: t_p(t, df), diff, ci: (diff - half, diff + half), d: diff / sd })
}

/// Welch's t test of two groups' means.
pub fn t_welch(a: &[f64], b: &[f64]) -> Option<TTest> {
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    let (na, nb) = (a.len() as f64, b.len() as f64);
    let (va, vb) = (variance(a), variance(b));
    let (sa, sb) = (va / na, vb / nb);
    let df = (sa + sb).powi(2) / (sa * sa / (na - 1.0) + sb * sb / (nb - 1.0));
    let pooled = (((na - 1.0) * va + (nb - 1.0) * vb) / (na + nb - 2.0)).sqrt();
    t_test(mean(a) - mean(b), (sa + sb).sqrt(), df, pooled)
}

/// The t test of a mean against `mu` (of differences against nought: the paired test).
pub fn t_one(v: &[f64], mu: f64) -> Option<TTest> {
    if v.len() < 2 {
        return None;
    }
    let sd = variance(v).sqrt();
    t_test(mean(v) - mu, sd / (v.len() as f64).sqrt(), v.len() as f64 - 1.0, sd)
}

/// Ranks from 1, those tied sharing the mean of theirs, and the sum of t³ − t over the ties.
pub fn ranks(v: &[f64]) -> (Vec<f64>, f64) {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by(|a, b| v[*a].total_cmp(&v[*b]));
    let mut out = vec![0.0; v.len()];
    let (mut i, mut ties) = (0, 0.0);
    while i < order.len() {
        let mut j = i;
        while j + 1 < order.len() && v[order[j + 1]] == v[order[i]] {
            j += 1;
        }
        let t = (j - i + 1) as f64;
        ties += t * t * t - t;
        for k in i..=j {
            out[order[k]] = (i + j) as f64 / 2.0 + 1.0;
        }
        i = j + 1;
    }
    (out, ties)
}

/// Mann and Whitney's test of two groups (Wilcoxon's rank sum), by the normal approximation with
/// ties and continuity corrected: U of the first, z, p, and the share of pairs where the first is
/// the greater.
pub fn mann_whitney(a: &[f64], b: &[f64]) -> Option<(f64, f64, f64, f64)> {
    let (na, nb) = (a.len() as f64, b.len() as f64);
    if a.is_empty() || b.is_empty() || na + nb < 4.0 {
        return None;
    }
    let (r, ties) = ranks(&[a, b].concat());
    let u = r.iter().take(a.len()).sum::<f64>() - na * (na + 1.0) / 2.0;
    let n = na + nb;
    let sd = (na * nb / 12.0 * (n + 1.0 - ties / (n * (n - 1.0)))).sqrt();
    if sd <= 0.0 {
        return None;
    }
    let off = u - na * nb / 2.0;
    let z = (off.abs() - 0.5).max(0.0) / sd * off.signum();
    Some((u, z, normal_p(z), u / (na * nb)))
}

/// Wilcoxon's signed rank test of paired differences: W, z and p.
pub fn wilcoxon(d: &[f64]) -> Option<(f64, f64, f64)> {
    let d: Vec<f64> = d.iter().copied().filter(|x| *x != 0.0).collect();
    let n = d.len() as f64;
    if d.len() < 4 {
        return None;
    }
    let (r, ties) = ranks(&d.iter().map(|x| x.abs()).collect::<Vec<_>>());
    let w: f64 = d.iter().zip(&r).filter(|(d, _)| **d > 0.0).map(|(_, r)| r).sum();
    let sd = (n * (n + 1.0) * (2.0 * n + 1.0) / 24.0 - ties / 48.0).sqrt();
    let off = w - n * (n + 1.0) / 4.0;
    let z = (off.abs() - 0.5).max(0.0) / sd * off.signum();
    Some((w, z, normal_p(z)))
}

/// Two groups compared after a test of them all: their places, the difference and its p value.
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub a: usize,
    pub b: usize,
    pub diff: f64,
    pub p: f64,
}

/// A one-way analysis of variance.
#[derive(Clone, Debug)]
pub struct Anova {
    pub f: f64,
    pub df: (f64, f64),
    pub p: f64,
    pub ss: (f64, f64),
    /// The share of the spread that is between the groups.
    pub eta2: f64,
    /// Levene's test about the medians: whether the groups spread alike.
    pub levene_p: f64,
    /// Tukey's honest significant differences (Tukey–Kramer).
    pub pairs: Vec<Pair>,
}

fn between_within(groups: &[Vec<f64>]) -> (f64, f64, f64, f64) {
    let all: Vec<f64> = groups.iter().flatten().copied().collect();
    let m = mean(&all);
    let between: f64 = groups.iter().map(|g| g.len() as f64 * (mean(g) - m).powi(2)).sum();
    let within: f64 = groups.iter().map(|g| variance(g) * (g.len() as f64 - 1.0)).sum();
    (between, within, groups.len() as f64 - 1.0, (all.len() - groups.len()) as f64)
}

pub fn anova(groups: &[Vec<f64>]) -> Option<Anova> {
    let k = groups.len();
    if k < 2 || groups.iter().any(Vec::is_empty) || groups.iter().map(Vec::len).sum::<usize>() <= k {
        return None;
    }
    let (b, w, d1, d2) = between_within(groups);
    if w <= 0.0 {
        return None;
    }
    let ms = w / d2;
    let f = b / d1 / ms;
    let spread: Vec<Vec<f64>> = groups
        .iter()
        .map(|g| {
            let m = quantile(&sorted(g), 0.5);
            g.iter().map(|x| (x - m).abs()).collect()
        })
        .collect();
    let (lb, lw, _, _) = between_within(&spread);
    let levene_p = if lw > 0.0 { f_p(lb / d1 / (lw / d2), d1, d2) } else { f64::NAN };
    let mut pairs = Vec::new();
    for i in 0..k {
        for j in i + 1..k {
            let diff = mean(&groups[i]) - mean(&groups[j]);
            let se = (ms / 2.0 * (1.0 / groups[i].len() as f64 + 1.0 / groups[j].len() as f64)).sqrt();
            pairs.push(Pair {
                a: i,
                b: j,
                diff,
                p: if k == 2 { t_p(diff / se / std::f64::consts::SQRT_2, d2) } else { tukey_p(diff.abs() / se, k, d2) },
            });
        }
    }
    Some(Anova { f, df: (d1, d2), p: f_p(f, d1, d2), ss: (b, w), eta2: b / (b + w), levene_p, pairs })
}

/// Kruskal and Wallis's test, ties corrected, and Dunn's comparisons of mean ranks with Holm's
/// correction: H, its degrees of freedom, p, the pairs.
pub fn kruskal(groups: &[Vec<f64>]) -> Option<(f64, f64, f64, Vec<Pair>)> {
    let k = groups.len();
    let all: Vec<f64> = groups.iter().flatten().copied().collect();
    let n = all.len() as f64;
    if k < 2 || groups.iter().any(Vec::is_empty) || all.len() <= k {
        return None;
    }
    let (r, ties) = ranks(&all);
    let mut at = 0;
    let rank: Vec<f64> = groups
        .iter()
        .map(|g| {
            let m = mean(&r[at..at + g.len()]);
            at += g.len();
            m
        })
        .collect();
    let c = 1.0 - ties / (n * n * n - n);
    if c <= 0.0 {
        return None;
    }
    let h = 12.0 / (n * (n + 1.0)) * groups.iter().zip(&rank).map(|(g, r)| g.len() as f64 * (r - (n + 1.0) / 2.0).powi(2)).sum::<f64>() / c;
    let mut pairs = Vec::new();
    for i in 0..k {
        for j in i + 1..k {
            let se =
                ((n * (n + 1.0) / 12.0 - ties / (12.0 * (n - 1.0))) * (1.0 / groups[i].len() as f64 + 1.0 / groups[j].len() as f64)).sqrt();
            pairs.push(Pair { a: i, b: j, diff: rank[i] - rank[j], p: normal_p((rank[i] - rank[j]) / se) });
        }
    }
    let adjusted = holm(&pairs.iter().map(|p| p.p).collect::<Vec<_>>());
    pairs.iter_mut().zip(adjusted).for_each(|(p, a)| p.p = a);
    let df = k as f64 - 1.0;
    Some((h, df, chi2_p(h, df), pairs))
}

/// Holm's correction of p values tested together.
pub fn holm(p: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|a, b| p[*a].total_cmp(&p[*b]));
    let mut out = vec![0.0; p.len()];
    let mut most = 0.0f64;
    for (i, k) in order.into_iter().enumerate() {
        most = most.max((p[k] * (p.len() - i) as f64).min(1.0));
        out[k] = most;
    }
    out
}

/// Benjamini and Hochberg's correction: the false discovery rate at each p value.
pub fn fdr(p: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|a, b| p[*b].total_cmp(&p[*a]));
    let n = p.len();
    let mut out = vec![0.0; n];
    let mut least = 1.0f64;
    for (i, k) in order.into_iter().enumerate() {
        least = least.min(p[k] * n as f64 / (n - i) as f64);
        out[k] = least;
    }
    out
}

/// Pearson's chi-square of a table of counts, with Yates's correction for two by two: the
/// statistic, degrees of freedom, p, Cramér's V, and the counts expected.
pub fn chi_square(counts: &[Vec<f64>]) -> Option<(f64, f64, f64, f64, Vec<Vec<f64>>)> {
    let cols = counts.first()?.len();
    let row: Vec<f64> = counts.iter().map(|r| r.iter().sum()).collect();
    let col: Vec<f64> = (0..cols).map(|c| counts.iter().map(|r| r[c]).sum()).collect();
    let n: f64 = row.iter().sum();
    if row.len() < 2 || cols < 2 || n <= 0.0 || row.iter().chain(&col).any(|v| *v <= 0.0) {
        return None;
    }
    let expected: Vec<Vec<f64>> = row.iter().map(|r| col.iter().map(|c| r * c / n).collect()).collect();
    let sum = |yates: f64| -> f64 {
        counts.iter().flatten().zip(expected.iter().flatten()).map(|(o, e)| ((o - e).abs() - yates).max(0.0).powi(2) / e).sum()
    };
    let two = row.len() == 2 && cols == 2;
    let least = counts.iter().flatten().zip(expected.iter().flatten()).map(|(o, e)| (o - e).abs()).fold(0.5, f64::min);
    let x = sum(if two { least } else { 0.0 });
    let df = ((row.len() - 1) * (cols - 1)) as f64;
    let v = (sum(0.0) / n / (row.len().min(cols) - 1) as f64).sqrt();
    Some((x, df, chi2_p(x, df), v, expected))
}

/// How two columns are correlated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Correlation {
    Pearson,
    Spearman,
    Kendall,
}

/// The coefficient and its p value.
pub fn correlation(x: &[f64], y: &[f64], how: Correlation) -> Option<(f64, f64)> {
    let n = x.len();
    if n < 3 || y.len() != n {
        return None;
    }
    let nf = n as f64;
    if how == Correlation::Kendall {
        // Tau-b, over at most some five thousand rows.
        let (mut s, step) = (0.0, n.div_ceil(5000));
        let keep: Vec<usize> = (0..n).step_by(step).collect();
        for (a, i) in keep.iter().enumerate() {
            for j in keep.iter().skip(a + 1) {
                let d = (x[*i] - x[*j]) * (y[*i] - y[*j]);
                s += if d > 0.0 {
                    1.0
                } else if d < 0.0 {
                    -1.0
                } else {
                    0.0
                };
            }
        }
        let m = keep.len() as f64;
        let ties = |v: &[f64]| -> (f64, f64, f64) {
            let mut c: std::collections::HashMap<u64, f64> = std::collections::HashMap::new();
            for i in &keep {
                *c.entry((v[*i] + 0.0).to_bits()).or_default() += 1.0;
            }
            c.values().fold((0.0, 0.0, 0.0), |a, t| {
                (a.0 + t * (t - 1.0) / 2.0, a.1 + t * (t - 1.0) * (t - 2.0), a.2 + t * (t - 1.0) * (2.0 * t + 5.0))
            })
        };
        let ((tx, x0, x1), (ty, y0, y1)) = (ties(x), ties(y));
        let pairs = m * (m - 1.0) / 2.0;
        let below = ((pairs - tx) * (pairs - ty)).sqrt();
        if below <= 0.0 {
            return None;
        }
        let var = (m * (m - 1.0) * (2.0 * m + 5.0) - x1 - y1) / 18.0
            + 2.0 * tx * ty / (m * (m - 1.0))
            + x0 * y0 / (9.0 * m * (m - 1.0) * (m - 2.0));
        return Some((s / below, normal_p(s / var.sqrt())));
    }
    let (a, b) = if how == Correlation::Spearman { (ranks(x).0, ranks(y).0) } else { (x.to_vec(), y.to_vec()) };
    let (ma, mb) = (mean(&a), mean(&b));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (p, q) in a.iter().zip(&b) {
        ab += (p - ma) * (q - mb);
        aa += (p - ma) * (p - ma);
        bb += (q - mb) * (q - mb);
    }
    if aa <= 0.0 || bb <= 0.0 {
        return None;
    }
    let r = (ab / (aa * bb).sqrt()).clamp(-1.0, 1.0);
    let t = r * ((nf - 2.0) / (1.0 - r * r).max(1e-300)).sqrt();
    Some((r, t_p(t, nf - 2.0)))
}

/// A coefficient of a regression, the intercept first.
#[derive(Clone, Copy, Debug)]
pub struct Coefficient {
    pub value: f64,
    pub se: f64,
    /// Student's t, or z of a logistic regression.
    pub t: f64,
    pub p: f64,
}

/// A linear regression by least squares.
#[derive(Clone, Debug)]
pub struct Linear {
    pub coefficients: Vec<Coefficient>,
    pub r2: f64,
    pub adjusted: f64,
    pub f: f64,
    pub df: (f64, f64),
    pub p: f64,
    /// The residuals' standard error.
    pub se: f64,
    pub fitted: Vec<f64>,
    /// The variance inflation factor of each predictor (over 5 to 10: it says what others do).
    pub vif: Vec<f64>,
}

/// The inverse of a symmetric positive matrix, none where columns say the same.
fn inverse(m: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = m.len();
    let mut a: Vec<Vec<f64>> =
        m.iter().enumerate().map(|(i, r)| r.iter().copied().chain((0..n).map(|j| f64::from(u8::from(i == j)))).collect()).collect();
    let most = (0..n).map(|i| m[i][i].abs()).fold(0.0, f64::max);
    for c in 0..n {
        let pivot = (c..n).max_by(|x, y| a[*x][c].abs().total_cmp(&a[*y][c].abs()))?;
        if a[pivot][c].abs() <= most * 1e-12 {
            return None;
        }
        a.swap(c, pivot);
        let d = a[c][c];
        a[c].iter_mut().for_each(|v| *v /= d);
        for r in 0..n {
            if r != c {
                let k = a[r][c];
                for j in 0..2 * n {
                    a[r][j] -= k * a[c][j];
                }
            }
        }
    }
    Some(a.into_iter().map(|r| r[n..].to_vec()).collect())
}

/// The columns about their means, in standard deviations, with both: a regression on them is
/// steady whatever the units.
fn standardised(x: &[Vec<f64>]) -> Option<(Vec<Vec<f64>>, Vec<(f64, f64)>)> {
    let mut out = Vec::new();
    let mut by = Vec::new();
    for c in x {
        let (m, s) = (mean(c), variance(c).sqrt());
        if !(s > 0.0 && s.is_finite()) {
            return None;
        }
        out.push(c.iter().map(|v| (v - m) / s).collect());
        by.push((m, s));
    }
    Some((out, by))
}

/// The coefficients and their covariance in the columns' own units, from those standardised.
fn own_units(beta: &[f64], cov: &[Vec<f64>], by: &[(f64, f64)], p: impl Fn(f64) -> f64) -> Vec<Coefficient> {
    let k = beta.len();
    // The intercept is b0 − Σ b·m/s.
    let turn: Vec<Vec<f64>> = (0..k)
        .map(|i| {
            (0..k)
                .map(|j| {
                    if i == 0 {
                        if j == 0 { 1.0 } else { -by[j - 1].0 / by[j - 1].1 }
                    } else if i == j {
                        1.0 / by[i - 1].1
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    (0..k)
        .map(|i| {
            let value: f64 = (0..k).map(|j| turn[i][j] * beta[j]).sum();
            let var: f64 = (0..k).flat_map(|a| (0..k).map(move |b| (a, b))).map(|(a, b)| turn[i][a] * cov[a][b] * turn[i][b]).sum();
            let se = var.max(0.0).sqrt();
            Coefficient { value, se, t: value / se, p: p(value / se) }
        })
        .collect()
}

/// `y` by the columns `x` (each as long as `y`).
pub fn linear(y: &[f64], x: &[Vec<f64>]) -> Option<Linear> {
    let (n, k) = (y.len(), x.len() + 1);
    if n <= k || x.is_empty() || x.iter().any(|c| c.len() != n) {
        return None;
    }
    let (z, by) = standardised(x)?;
    let col = |j: usize, r: usize| if j == 0 { 1.0 } else { z[j - 1][r] };
    let xtx: Vec<Vec<f64>> = (0..k).map(|a| (0..k).map(|b| (0..n).map(|r| col(a, r) * col(b, r)).sum()).collect()).collect();
    let inv = inverse(&xtx)?;
    let xty: Vec<f64> = (0..k).map(|a| (0..n).map(|r| col(a, r) * y[r]).sum()).collect();
    let beta: Vec<f64> = (0..k).map(|a| (0..k).map(|b| inv[a][b] * xty[b]).sum()).collect();
    let fitted: Vec<f64> = (0..n).map(|r| (0..k).map(|a| beta[a] * col(a, r)).sum()).collect();
    let m = mean(y);
    let rss: f64 = y.iter().zip(&fitted).map(|(y, f)| (y - f).powi(2)).sum();
    let tss: f64 = y.iter().map(|y| (y - m).powi(2)).sum();
    if tss <= 0.0 {
        return None;
    }
    let df = (k as f64 - 1.0, (n - k) as f64);
    let s2 = rss / df.1;
    let cov: Vec<Vec<f64>> = inv.iter().map(|r| r.iter().map(|v| v * s2).collect()).collect();
    let r2 = 1.0 - rss / tss;
    let f = ((tss - rss) / df.0) / s2.max(1e-300);
    let vif = (1..k).map(|j| inv[j][j] * (n as f64 - 1.0)).collect();
    Some(Linear {
        coefficients: own_units(&beta, &cov, &by, |t| t_p(t, df.1)),
        r2,
        adjusted: 1.0 - (1.0 - r2) * (n as f64 - 1.0) / df.1,
        f,
        df,
        p: f_p(f, df.0, df.1),
        se: s2.sqrt(),
        fitted,
        vif,
    })
}

/// A logistic regression.
#[derive(Clone, Debug)]
pub struct Logistic {
    pub coefficients: Vec<Coefficient>,
    /// McFadden's pseudo R².
    pub r2: f64,
    /// The likelihood ratio test of the whole.
    pub chi2: f64,
    pub p: f64,
    /// The share said right at one half.
    pub accuracy: f64,
    pub fitted: Vec<f64>,
}

/// Whether (`y`, true) by the columns `x`, by iteratively reweighted least squares. None where
/// the columns separate the two completely, as no finite coefficient then fits best.
pub fn logistic(y: &[bool], x: &[Vec<f64>]) -> Option<Logistic> {
    let (n, k) = (y.len(), x.len() + 1);
    let yes = y.iter().filter(|v| **v).count();
    if n <= k || yes == 0 || yes == n || x.is_empty() || x.iter().any(|c| c.len() != n) {
        return None;
    }
    let (z, by) = standardised(x)?;
    let col = |j: usize, r: usize| if j == 0 { 1.0 } else { z[j - 1][r] };
    let mut beta = vec![0.0; k];
    let mut inv = Vec::new();
    let mut fitted = vec![0.0; n];
    let mut done = false;
    for _ in 0..50 {
        for r in 0..n {
            let e: f64 = (0..k).map(|a| beta[a] * col(a, r)).sum();
            fitted[r] = 1.0 / (1.0 + (-e).exp());
        }
        let info: Vec<Vec<f64>> =
            (0..k).map(|a| (0..k).map(|b| (0..n).map(|r| col(a, r) * col(b, r) * fitted[r] * (1.0 - fitted[r])).sum()).collect()).collect();
        inv = inverse(&info)?;
        let score: Vec<f64> = (0..k).map(|a| (0..n).map(|r| col(a, r) * (f64::from(u8::from(y[r])) - fitted[r])).sum()).collect();
        let step: Vec<f64> = (0..k).map(|a| (0..k).map(|b| inv[a][b] * score[b]).sum()).collect();
        beta.iter_mut().zip(&step).for_each(|(b, s)| *b += s);
        if beta.iter().any(|b| b.abs() > 40.0) {
            return None;
        }
        if step.iter().all(|s| s.abs() < 1e-10) {
            done = true;
            break;
        }
    }
    if !done {
        return None;
    }
    let ll: f64 = y.iter().zip(&fitted).map(|(y, p)| if *y { p.max(1e-300).ln() } else { (1.0 - p).max(1e-300).ln() }).sum();
    let share = yes as f64 / n as f64;
    let none = yes as f64 * share.ln() + (n - yes) as f64 * (1.0 - share).ln();
    let chi2 = 2.0 * (ll - none);
    Some(Logistic {
        coefficients: own_units(&beta, &inv, &by, normal_p),
        r2: 1.0 - ll / none,
        chi2,
        p: chi2_p(chi2, k as f64 - 1.0),
        accuracy: y.iter().zip(&fitted).filter(|(y, p)| **y == (**p >= 0.5)).count() as f64 / n as f64,
        fitted,
    })
}

/// The eigenvalues of a symmetric matrix, greatest first, with their vectors (Jacobi).
fn eigen(m: &[Vec<f64>]) -> Vec<(f64, Vec<f64>)> {
    let n = m.len();
    let mut a = m.to_vec();
    let mut v: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| f64::from(u8::from(i == j))).collect()).collect();
    for _ in 0..100 {
        let off: f64 = (0..n).flat_map(|i| (0..n).filter(move |j| *j != i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        if off < 1e-22 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (x, y) = (a[k][p], a[k][q]);
                    (a[k][p], a[k][q]) = (c * x - s * y, s * x + c * y);
                }
                for k in 0..n {
                    let (x, y) = (a[p][k], a[q][k]);
                    (a[p][k], a[q][k]) = (c * x - s * y, s * x + c * y);
                }
                for k in 0..n {
                    let (x, y) = (v[k][p], v[k][q]);
                    (v[k][p], v[k][q]) = (c * x - s * y, s * x + c * y);
                }
            }
        }
    }
    let mut out: Vec<(f64, Vec<f64>)> = (0..n).map(|i| (a[i][i], (0..n).map(|k| v[k][i]).collect())).collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Each points the way most of it does.
    for (_, e) in &mut out {
        let most = e.iter().copied().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(1.0);
        if most < 0.0 {
            e.iter_mut().for_each(|x| *x = -*x);
        }
    }
    out
}

/// Principal components of standardised columns.
#[derive(Clone, Debug)]
pub struct Components {
    /// Each component's variance, and the columns' loadings on it.
    pub variance: Vec<f64>,
    pub loadings: Vec<Vec<f64>>,
    /// Each row's score on each component: `scores[component][row]`.
    pub scores: Vec<Vec<f64>>,
}

pub fn components(x: &[Vec<f64>]) -> Option<Components> {
    let n = x.first()?.len();
    if x.len() < 2 || n < 3 {
        return None;
    }
    let (z, _) = standardised(x)?;
    let k = z.len();
    let r: Vec<Vec<f64>> =
        (0..k).map(|a| (0..k).map(|b| z[a].iter().zip(&z[b]).map(|(p, q)| p * q).sum::<f64>() / (n as f64 - 1.0)).collect()).collect();
    let e = eigen(&r);
    let scores = e.iter().map(|(_, v)| (0..n).map(|r| (0..k).map(|c| v[c] * z[c][r]).sum()).collect()).collect();
    Some(Components { variance: e.iter().map(|e| e.0.max(0.0)).collect(), loadings: e.into_iter().map(|e| e.1).collect(), scores })
}

/// A small generator of even random numbers, the same from run to run.
pub(crate) struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> f64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n.saturating_sub(1))
    }
}

/// Rows put in groups of like ones.
#[derive(Clone, Debug)]
pub struct Clusters {
    /// Each row's group, from 0: the largest group first.
    pub group: Vec<usize>,
    pub sizes: Vec<usize>,
    /// Each group's mean of each column, in its own units: `centers[group][column]`.
    pub centers: Vec<Vec<f64>>,
    /// The share of the spread that is between the groups.
    pub explained: f64,
}

/// `k` groups of rows by standardised columns (k-means++, the best of ten starts).
pub fn k_means(x: &[Vec<f64>], k: usize) -> Option<Clusters> {
    let n = x.first()?.len();
    if k < 2 || n < k * 2 {
        return None;
    }
    let (z, _) = standardised(x)?;
    let d = z.len();
    let far = |r: usize, c: &[f64]| (0..d).map(|j| (z[j][r] - c[j]).powi(2)).sum::<f64>();
    let row = |r: usize| (0..d).map(|j| z[j][r]).collect::<Vec<f64>>();
    let mut dice = Dice(7);
    let mut best: Option<(f64, Vec<usize>)> = None;
    for _ in 0..10 {
        let mut centers = vec![row(dice.below(n))];
        while centers.len() < k {
            let near: Vec<f64> = (0..n).map(|r| centers.iter().map(|c| far(r, c)).fold(f64::MAX, f64::min)).collect();
            let mut at = dice.next() * near.iter().sum::<f64>();
            let pick = near.iter().position(|v| {
                at -= v;
                at <= 0.0
            });
            centers.push(row(pick.unwrap_or(n - 1)));
        }
        let mut group = vec![usize::MAX; n];
        for _ in 0..200 {
            let mut moved = false;
            for r in 0..n {
                let g = (0..k).min_by(|a, b| far(r, &centers[*a]).total_cmp(&far(r, &centers[*b]))).unwrap_or(0);
                moved |= group[r] != g;
                group[r] = g;
            }
            if !moved {
                break;
            }
            for (g, c) in centers.iter_mut().enumerate() {
                let of: Vec<usize> = (0..n).filter(|r| group[*r] == g).collect();
                if !of.is_empty() {
                    *c = (0..d).map(|j| of.iter().map(|r| z[j][*r]).sum::<f64>() / of.len() as f64).collect();
                }
            }
        }
        let within: f64 = (0..n).map(|r| far(r, &centers[group[r]])).sum();
        if best.as_ref().is_none_or(|b| within < b.0) {
            best = Some((within, group));
        }
    }
    let (within, group) = best?;
    let size = |g: usize| group.iter().filter(|x| **x == g).count();
    let mut order: Vec<usize> = (0..k).filter(|g| size(*g) > 0).collect();
    order.sort_by_key(|g| std::cmp::Reverse(size(*g)));
    let place = |g: usize| order.iter().position(|o| *o == g).unwrap_or(0);
    let centers = order
        .iter()
        .map(|g| x.iter().map(|c| mean(&c.iter().zip(&group).filter(|(_, r)| *r == g).map(|(v, _)| *v).collect::<Vec<_>>())).collect())
        .collect();
    let total = (n as f64 - 1.0) * d as f64;
    Some(Clusters {
        sizes: order.iter().map(|g| size(*g)).collect(),
        group: group.iter().map(|g| place(*g)).collect(),
        centers,
        explained: 1.0 - within / total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: [f64; 10] = [4.2, 5.1, 6.3, 5.8, 4.9, 5.5, 6.1, 5.0, 4.4, 5.9];
    const B: [f64; 10] = [6.0, 6.8, 7.1, 5.9, 7.7, 6.4, 7.0, 6.6, 8.1, 7.3];
    const C: [f64; 10] = [5.2, 5.9, 6.6, 6.1, 5.4, 7.2, 6.0, 5.7, 6.9, 5.5];

    #[track_caller]
    fn near(got: f64, want: f64, by: f64) {
        assert!((got - want).abs() <= by, "{got} for {want}");
    }

    /// Against SciPy 1.x, statsmodels and scikit-posthocs, as R gives them.
    #[test]
    fn tests_agree_with_scipy() {
        let (w, p) = shapiro(&A).unwrap();
        near(w, 0.952_840_519_6, 1e-6);
        near(p, 0.702_159_149_2, 1e-4);
        let (w, p) = shapiro(&[A, B].concat()).unwrap();
        near(w, 0.985_096_131_8, 1e-6);
        near(p, 0.982_126_06, 1e-4);
        let (w, p) = shapiro(&[1.0, 1.2, 1.1, 1.4, 9.0, 1.3, 2.0, 1.15, 1.05, 1.6, 3.0, 1.7]).unwrap();
        near(w, 0.523_734_915_7, 1e-6);
        near(p, 2.657_909_222e-5, 1e-7);
        let t = t_welch(&A, &B).unwrap();
        near(t.t, -4.952_410_338, 1e-8);
        near(t.df, 17.995_246_92, 1e-6);
        near(t.p, 0.000_103_001_593_6, 1e-10);
        near(t.ci.0, -2.236_041_347, 1e-6);
        near(t.ci.1, -0.903_958_653, 1e-6);
        let t = t_one(&A, 5.0).unwrap();
        near(t.t, 1.416_058_591, 1e-8);
        near(t.p, 0.190_422_747_2, 1e-8);
        let (u, _, p, _) = mann_whitney(&A, &B).unwrap();
        near(u, 4.5, 0.0);
        near(p, 0.000_666_600_862_4, 1e-9);
        let d: Vec<f64> = A.iter().zip(&C).map(|(a, c)| a - c).collect();
        near(wilcoxon(&d).unwrap().2, 0.024_838_501_7, 2e-3);
        let groups = [A.to_vec(), B.to_vec(), C.to_vec()];
        let v = anova(&groups).unwrap();
        near(v.f, 12.829_330_25, 1e-7);
        near(v.p, 0.000_121_218_362_5, 1e-10);
        near(v.levene_p, 0.868_353_332_1, 1e-6);
        for (pair, want) in v.pairs.iter().zip([7.468_984_93e-5, 6.530_120_94e-2, 3.020_513_96e-2]) {
            near(pair.p, want, 2e-5);
        }
        let (h, _, p, pairs) = kruskal(&groups).unwrap();
        near(h, 14.014_620_01, 1e-7);
        near(p, 0.000_905_240_406_8, 1e-10);
        for (pair, want) in pairs.iter().zip([5.583_963_17e-4, 9.336_750_84e-2, 7.894_339_83e-2]) {
            near(pair.p, want, 1e-8);
        }
        let (x, df, p, _, _) = chi_square(&[vec![20.0, 15.0, 5.0], vec![10.0, 25.0, 25.0]]).unwrap();
        near(x, 15.798_611_11, 1e-7);
        near(p, 0.000_371_001_090_7, 1e-10);
        assert_eq!(df, 2.0);
        let (x, _, p, _, _) = chi_square(&[vec![12.0, 5.0], vec![3.0, 14.0]]).unwrap();
        near(x, 7.635_087_719, 1e-8);
        near(p, 0.005_724_360_156, 1e-9);
        for (how, r, p) in [
            (Correlation::Pearson, -0.083_593_13, 0.818_412_470_6),
            (Correlation::Spearman, 0.006_060_606_061, 0.986_742_911_2),
            (Correlation::Kendall, -0.022_222_222_22, 0.928_730_074_6),
        ] {
            let got = correlation(&A, &B, how).unwrap();
            near(got.0, r, 1e-8);
            near(got.1, p, 1e-8);
        }
        near(tukey_p(3.5, 4, 20.0), 0.094_958_450_55, 1e-5);
        near(tukey_p(4.1, 3, 60.0), 0.014_243_494_61, 1e-5);
        let s = summary(&A).unwrap();
        near(s.skew, -0.218_399_709_1, 1e-8);
        near(s.kurtosis, -1.164_259_809, 1e-8);
        for (got, want) in fdr(&[0.01, 0.04, 0.03, 0.2]).iter().zip([0.04, 0.053_333_33, 0.053_333_33, 0.2]) {
            near(*got, want, 1e-7);
        }
    }

    #[test]
    fn models_agree_with_statsmodels() {
        let m = linear(&A, &[B.to_vec(), C.to_vec()]).unwrap();
        for (c, (v, se, p)) in m.coefficients.iter().zip([
            (4.522_054_85, 3.259_323_52, 0.207_877_59),
            (-0.124_667_35, 0.374_970_69, 0.749_267_18),
            (0.273_868_3, 0.398_203_45, 0.513_740_51),
        ]) {
            near(c.value, v, 1e-7);
            near(c.se, se, 1e-7);
            near(c.p, p, 1e-7);
        }
        near(m.r2, 0.069_841_723_07, 1e-9);
        near(m.adjusted, -0.195_917_784_6, 1e-9);
        near(m.p, 0.776_155_952_2, 1e-8);
        let y = [false, false, true, true, false, true, true, false, false, true];
        let l = logistic(&y, &[B.to_vec()]).unwrap();
        near(l.coefficients[0].value, 4.823_288_81, 1e-6);
        near(l.coefficients[1].se, 1.003_581_03, 1e-6);
        near(l.coefficients[1].p, 0.485_325_8, 1e-6);
        near(l.r2, 0.037_168_834_6, 1e-8);
        near(l.p, 0.472_866_602, 1e-8);
        // Columns that tell the two apart completely have no best coefficient.
        assert!(logistic(&[false, false, false, true, true, true], &[vec![1.0, 2.0, 3.0, 7.0, 8.0, 9.0]]).is_none());
        // One column twice over.
        assert!(linear(&A, &[B.to_vec(), B.to_vec()]).is_none());
        let c = components(&[A.to_vec(), B.to_vec(), C.to_vec()]).unwrap();
        for (got, want) in c.variance.iter().zip([1.247_914_24, 1.075_413_3, 0.676_672_47]) {
            near(*got, want, 1e-7);
        }
        near(c.loadings[0][2], 0.743_511_27, 1e-6);
        let x: Vec<f64> = (0..30).map(|i| f64::from(i % 3) * 10.0 + f64::from(i) * 0.01).collect();
        let k = k_means(&[x], 3).unwrap();
        assert!(k.sizes == [10, 10, 10] && k.group[0] == k.group[3] && k.group[0] != k.group[1] && k.explained > 0.99);
    }
}
