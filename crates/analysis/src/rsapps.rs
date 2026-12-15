//! Time-series applications for LEE RS Lab in KHGIS: paddy rice from Sentinel-1 (the flooding at
//! transplanting, then the crop's rise), its start of season and seasons a year; flood extent from
//! radar against a dry reference; and vegetation and temperature condition (drought) against the
//! same season of other years.
//!
//! Published methods, implemented here from their descriptions: rice from the VH backscatter's
//! trough and rise, as in Nguyen et al. (2016), *Mapping rice extent and cropping scheme in the
//! Mekong Delta using Sentinel-1A data*, Remote Sensing Letters 7(12); floods by a backscatter
//! threshold and a drop from a reference, as in UN-SPIDER's Sentinel-1 flood mapping
//! recommended practice; the vegetation and temperature condition indices of Kogan (1995),
//! *Application of vegetation index and brightness temperature for drought detection*,
//! Advances in Space Research 15(11).

#![expect(clippy::needless_range_loop, reason = "dates and pixels read by index across several series")]

use crate::rasterops::NODATA;

fn valued(v: f32) -> bool {
    v.is_finite() && v != NODATA
}

/// Days since 1970-01-01 of a date written YYYY-MM-DD (its first ten characters), and its day of
/// the year (1–366).
pub fn day_number(date: &str) -> Option<(f64, f64)> {
    let d = date.get(..10)?;
    let mut it = d.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let day: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = (m + 9) % 12;
    let doy_march = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy_march;
    let days = era * 146_097 + doe - 719_468;
    let jan1 = {
        let yy = y - 1;
        let era = yy.div_euclid(400);
        let yoe = yy - era * 400;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + 306;
        era * 146_097 + doe - 719_468
    };
    Some((days as f64, (days - jan1 + 1) as f64))
}

/// Paddy rice from each pixel's VH backscatter (dB) through a season or a year.
pub struct Rice {
    /// 0 other, 1 rice, 2 water all along.
    pub class: Vec<f32>,
    /// The deepest flooding's day of the year: transplanting, the start of the season.
    pub sos: Vec<f32>,
    /// How many crops: floodings followed by a rise, at least `gap` days apart.
    pub seasons: Vec<f32>,
    pub low: Vec<f32>,
    pub range: Vec<f32>,
    pub rice: usize,
    pub water: usize,
}

/// Rice where VH drops under `flood` dB (the field flooded) and rises by at least `rise` dB
/// within 100 days after (the crop growing); water where most dates are under `flood`. `series`
/// is a band per date (`days` and `doy`: each date's day number and day of the year), smoothed
/// over three dates (the median) against speckle.
pub fn rice(series: &[Vec<f32>], days: &[f64], doy: &[f64], n: usize, flood: f64, rise: f64, gap: f64) -> Result<Rice, String> {
    let t = series.len();
    if t < 4 || days.len() != t || doy.len() != t {
        return Err("rice needs at least 4 dates, each with its date".into());
    }
    let mut out = Rice {
        class: vec![NODATA; n],
        sos: vec![NODATA; n],
        seasons: vec![NODATA; n],
        low: vec![NODATA; n],
        range: vec![NODATA; n],
        rice: 0,
        water: 0,
    };
    let mut v: Vec<(f64, f64, f64)> = Vec::with_capacity(t);
    let mut sm: Vec<f64> = Vec::with_capacity(t);
    for i in 0..n {
        if i.is_multiple_of(1 << 15) {
            crate::control::check()?;
        }
        v.clear();
        for k in 0..t {
            if let Some(x) = series[k].get(i).copied().filter(|x| valued(*x)) {
                v.push((days[k], doy[k], f64::from(x)));
            }
        }
        if v.len() < 4 {
            continue;
        }
        // A three-date running median.
        sm.clear();
        for k in 0..v.len() {
            let mut w = [v[k.saturating_sub(1)].2, v[k].2, v[(k + 1).min(v.len() - 1)].2];
            w.sort_unstable_by(f64::total_cmp);
            sm.push(w[1]);
        }
        let (lo, hi) = sm.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(*x), a.1.max(*x)));
        out.low[i] = lo as f32;
        out.range[i] = (hi - lo) as f32;
        let under = sm.iter().filter(|x| **x < flood).count();
        if under * 10 >= sm.len() * 7 {
            out.class[i] = 2.0;
            out.seasons[i] = 0.0;
            out.water += 1;
            continue;
        }
        // Troughs: under `flood`, the lowest of their neighbours, then a rise within 100 days.
        let mut troughs: Vec<(f64, f64, f64)> = Vec::new();
        for k in 0..sm.len() {
            let x = sm[k];
            let left = if k > 0 { sm[k - 1] } else { f64::INFINITY };
            let right = if k + 1 < sm.len() { sm[k + 1] } else { f64::INFINITY };
            if x >= flood || x > left || x > right {
                continue;
            }
            let later = (k + 1..sm.len()).take_while(|j| v[*j].0 - v[k].0 <= 100.0).map(|j| sm[j]).fold(f64::NEG_INFINITY, f64::max);
            if later - x >= rise {
                troughs.push((v[k].0, v[k].1, x));
            }
        }
        // Troughs closer than `gap` days are one season (its deepest).
        let mut kept: Vec<(f64, f64, f64)> = Vec::new();
        for tr in troughs {
            match kept.last_mut() {
                Some(last) if tr.0 - last.0 < gap => {
                    if tr.2 < last.2 {
                        *last = tr;
                    }
                }
                _ => kept.push(tr),
            }
        }
        out.seasons[i] = kept.len() as f32;
        if let Some(deepest) = kept.iter().min_by(|a, b| a.2.total_cmp(&b.2)) {
            out.class[i] = 1.0;
            out.sos[i] = deepest.1 as f32;
            out.rice += 1;
        } else {
            out.class[i] = 0.0;
        }
    }
    Ok(out)
}

/// Flood extent from radar (dB): permanent water (2) where the dry `reference` is under `water`
/// dB, flooded (1) where a date is under `water` and fell at least `drop` dB from the reference,
/// else 0; and how many dates each pixel was flooded.
pub fn flood(reference: &[f32], dates: &[Vec<f32>], water: f64, drop: f64) -> Result<(Vec<f32>, Vec<f32>, usize), String> {
    let n = reference.len();
    let mut class = vec![NODATA; n];
    let mut count = vec![NODATA; n];
    let mut flooded = 0usize;
    for i in 0..n {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        let Some(r) = reference.get(i).copied().filter(|x| valued(*x)).map(f64::from) else { continue };
        if r < water {
            class[i] = 2.0;
            count[i] = 0.0;
            continue;
        }
        let mut c = 0usize;
        let mut seen = false;
        for d in dates {
            if let Some(x) = d.get(i).copied().filter(|x| valued(*x)).map(f64::from) {
                seen = true;
                if x < water && r - x >= drop {
                    c += 1;
                }
            }
        }
        if !seen {
            continue;
        }
        class[i] = if c > 0 { 1.0 } else { 0.0 };
        count[i] = c as f32;
        if c > 0 {
            flooded += 1;
        }
    }
    Ok((class, count, flooded))
}

/// A condition index, 0–100, of each pixel's last date against all its dates (the same season
/// of several years, the last the one looked at): (last − least) / (most − least) × 100, or with
/// `inverse` (temperature: hotter is worse) (most − last) / (most − least) × 100.
pub fn condition(series: &[Vec<f32>], inverse: bool) -> Result<Vec<f32>, String> {
    let Some(last) = series.last() else { return Err("give the dates".into()) };
    let n = last.len();
    let mut out = vec![NODATA; n];
    for i in 0..n {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        let Some(now) = last.get(i).copied().filter(|x| valued(*x)).map(f64::from) else { continue };
        let (lo, hi) = series
            .iter()
            .filter_map(|d| d.get(i).copied().filter(|x| valued(*x)).map(f64::from))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x), a.1.max(x)));
        if hi - lo <= 1e-9 {
            continue;
        }
        let v = if inverse { (hi - now) / (hi - lo) } else { (now - lo) / (hi - lo) };
        out[i] = (v * 100.0) as f32;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_to_day_numbers() {
        assert_eq!(day_number("1970-01-01"), Some((0.0, 1.0)));
        assert_eq!(day_number("2024-03-01"), Some((19_783.0, 61.0)));
        assert_eq!(day_number("2026-12-31T03:00:00Z").map(|d| d.1), Some(365.0));
        assert_eq!(day_number("2026-13-01"), None);
    }

    #[test]
    fn rice_floods_then_grows() {
        // Every 12 days for a year: a rice field (flooded in July and in January), a forest, and a lake.
        let days: Vec<f64> = (0..30).map(|k| 20_089.0 + 12.0 * k as f64).collect();
        let doy: Vec<f64> = (0..30).map(|k| 1.0 + 12.0 * k as f64).collect();
        let field = |k: usize| -> f32 {
            match k {
                0 | 15 => -23.0,
                1 | 16 => -22.5,
                2 | 17 => -19.0,
                3 | 18 => -16.0,
                _ => -14.0,
            }
        };
        let series: Vec<Vec<f32>> = (0..30).map(|k| vec![field(k), -12.0, -25.0]).collect();
        let r = rice(&series, &days, &doy, 3, -19.0, 5.0, 60.0).unwrap();
        assert_eq!(r.class, [1.0, 0.0, 2.0]);
        assert_eq!(r.seasons[0], 2.0);
        assert!(r.sos[0] == 1.0 || r.sos[0] == 13.0 || r.sos[0] == 181.0 || r.sos[0] == 193.0, "{}", r.sos[0]);
        assert_eq!((r.rice, r.water), (1, 1));
    }

    #[test]
    fn floods_against_a_dry_reference() {
        let reference = vec![-10.0f32, -10.0, -22.0, NODATA];
        let dates = vec![vec![-20.0f32, -11.0, -23.0, -20.0], vec![-19.0, -10.5, -22.0, -20.0]];
        let (class, count, n) = flood(&reference, &dates, -16.0, 3.0).unwrap();
        assert_eq!(class[..3], [1.0, 0.0, 2.0]);
        assert_eq!(class[3], NODATA);
        assert_eq!(count[0], 2.0);
        assert_eq!(n, 1);
    }

    #[test]
    fn condition_of_the_last_year() {
        let years = vec![vec![0.2f32, 30.0], vec![0.6, 34.0], vec![0.3, 31.0]];
        let vci = condition(&years, false).unwrap();
        assert!((vci[0] - 25.0).abs() < 1e-4);
        let tci = condition(&years, true).unwrap();
        assert!((tci[1] - 75.0).abs() < 1e-4);
    }
}
