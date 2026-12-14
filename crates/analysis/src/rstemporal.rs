//! Temporal metrics for LEE RS Lab in KHGIS: each pixel's statistics across the dates of a time
//! series (median, mean, percentiles such as P20 and P80, standard deviation, minimum, maximum),
//! of its bands and of spectral indices worked out at each date, as land-cover classification
//! in Earth Engine uses them (crops, forest and water differ more through the year than on any
//! one date).

use crate::rasterops::{BandExpr, NODATA};

/// A statistic across the dates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stat {
    Median,
    Mean,
    Min,
    Max,
    /// The population standard deviation (over n).
    Std,
    /// A percentile, 0–100, by linear interpolation between the nearest ranks.
    Percentile(f64),
}

impl Stat {
    /// "median", "mean", "min", "max", "std" or "p0"–"p100" (such as "p20").
    pub fn parse(s: &str) -> Option<Stat> {
        Some(match s {
            "median" => Stat::Median,
            "mean" => Stat::Mean,
            "min" => Stat::Min,
            "max" => Stat::Max,
            "std" | "stdDev" => Stat::Std,
            p => {
                let n: f64 = p.strip_prefix('p').or_else(|| p.strip_prefix('P'))?.parse().ok()?;
                if !(0.0..=100.0).contains(&n) {
                    return None;
                }
                Stat::Percentile(n)
            }
        })
    }

    /// Its name in a band's name: "median", "p20", "std"…
    pub fn label(self) -> String {
        match self {
            Stat::Median => "median".into(),
            Stat::Mean => "mean".into(),
            Stat::Min => "min".into(),
            Stat::Max => "max".into(),
            Stat::Std => "std".into(),
            Stat::Percentile(p) => format!("p{p}"),
        }
    }
}

/// `sorted`'s value at percentile `p` (0–100), linearly between the nearest ranks.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return f64::NAN;
    }
    let pos = p / 100.0 * (n - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    let (a, b) = (sorted.get(lo).copied().unwrap_or(f64::NAN), sorted.get(hi).copied().unwrap_or(f64::NAN));
    a + (b - a) * (pos - lo as f64)
}

/// Each statistic of `stats` over each pixel's valued dates: `dates` holds a band per date, all
/// `n` long, [`NODATA`] (or not finite) where a date has no value. A pixel with fewer than
/// `min_dates` values has none. A band per statistic, in order.
pub fn reduce(dates: &[Vec<f32>], stats: &[Stat], n: usize, min_dates: usize) -> Result<Vec<Vec<f32>>, String> {
    let mut out: Vec<Vec<f32>> = Vec::with_capacity(stats.len());
    for _ in stats {
        let mut band = Vec::new();
        band.try_reserve_exact(n).map_err(|_| "not enough memory for the temporal metrics")?;
        band.resize(n, NODATA);
        out.push(band);
    }
    let mut vals: Vec<f64> = Vec::with_capacity(dates.len());
    let min_dates = min_dates.max(1);
    for i in 0..n {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        vals.clear();
        vals.extend(dates.iter().filter_map(|d| d.get(i).copied()).filter(|v| v.is_finite() && *v != NODATA).map(f64::from));
        if vals.len() < min_dates {
            continue;
        }
        vals.sort_unstable_by(f64::total_cmp);
        let k = vals.len() as f64;
        let mean = vals.iter().sum::<f64>() / k;
        for (band, stat) in out.iter_mut().zip(stats) {
            let v = match stat {
                Stat::Median => percentile(&vals, 50.0),
                Stat::Mean => mean,
                Stat::Min => vals.first().copied().unwrap_or(f64::NAN),
                Stat::Max => vals.last().copied().unwrap_or(f64::NAN),
                Stat::Std => (vals.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / k).sqrt(),
                Stat::Percentile(p) => percentile(&vals, *p),
            };
            if let Some(slot) = band.get_mut(i) {
                *slot = if v.is_finite() { v as f32 } else { NODATA };
            }
        }
    }
    Ok(out)
}

/// An index worked out at one date: `bands` (that date's, each `n` long, [`NODATA`] where none)
/// through `expr`, [`NODATA`] where it reads a band without a value or comes out not finite.
pub fn index_at(bands: &[&[f32]], expr: &BandExpr, n: usize) -> Result<Vec<f32>, String> {
    let mut out = Vec::new();
    out.try_reserve_exact(n).map_err(|_| "not enough memory for the index")?;
    let mut vals = vec![0.0f64; bands.len()];
    for i in 0..n {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        for (slot, b) in vals.iter_mut().zip(bands) {
            let v = b.get(i).copied().unwrap_or(NODATA);
            *slot = if v.is_finite() && v != NODATA { f64::from(v) } else { f64::NAN };
        }
        let v = expr.eval(&vals);
        out.push(if v.is_finite() && v.abs() < f64::from(f32::MAX) { v as f32 } else { NODATA });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_spread_and_gaps_across_dates() {
        // Four dates of two pixels; the second pixel has a date with no value.
        let dates = vec![vec![1.0, 10.0], vec![2.0, NODATA], vec![3.0, 30.0], vec![4.0, 20.0]];
        let stats = [Stat::Median, Stat::Percentile(20.0), Stat::Percentile(80.0), Stat::Std, Stat::Min, Stat::Max, Stat::Mean];
        let out = reduce(&dates, &stats, 2, 1).unwrap();
        assert_eq!(out[0], [2.5, 20.0]);
        assert!((out[1][0] - 1.6).abs() < 1e-6 && (out[2][0] - 3.4).abs() < 1e-6, "{:?} {:?}", out[1], out[2]);
        assert!((out[3][0] - 1.118_034).abs() < 1e-5);
        assert_eq!((out[4][1], out[5][1], out[6][1]), (10.0, 30.0, 20.0));
        // Too few dates: no value.
        assert_eq!(reduce(&dates, &[Stat::Mean], 2, 4).unwrap()[0][1], NODATA);
        assert_eq!(Stat::parse("p20"), Some(Stat::Percentile(20.0)));
        assert_eq!(Stat::parse("p120"), None);
        assert_eq!(Stat::Percentile(20.0).label(), "p20");
    }

    #[test]
    fn an_index_at_each_date() {
        let red = [0.1f32, 0.2, NODATA];
        let nir = [0.5f32, 0.2, 0.4];
        let e = BandExpr::parse("(b2 - b1) / (b2 + b1)", 2).unwrap();
        let v = index_at(&[&red, &nir], &e, 3).unwrap();
        assert!((v[0] - 0.666_666_7).abs() < 1e-6);
        assert_eq!(v[1], 0.0);
        assert_eq!(v[2], NODATA);
    }
}
