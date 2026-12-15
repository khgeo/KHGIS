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

/// Each pixel's growing season from a vegetation index through the dates (days and day of the
/// year as in [`rice`]): the series smoothed (Savitzky–Golay, 5 dates, quadratic, after gaps are
/// filled in a line), then its start (the day it first rises past `fraction` of its amplitude
/// above the base), peak, end (the day it falls back under), the peak's value, the season's
/// length in days and the index's sum over it (above the base, × days): the season's growth.
pub struct Phenology {
    pub sos: Vec<f32>,
    pub pos: Vec<f32>,
    pub eos: Vec<f32>,
    pub peak: Vec<f32>,
    pub length: Vec<f32>,
    pub integral: Vec<f32>,
}

pub fn phenology(series: &[Vec<f32>], days: &[f64], doy: &[f64], n: usize, fraction: f64) -> Result<Phenology, String> {
    let t = series.len();
    if t < 5 || days.len() != t || doy.len() != t {
        return Err("phenology needs at least 5 dates, each with its date".into());
    }
    let f = fraction.clamp(0.05, 0.95);
    let mut out = Phenology {
        sos: vec![NODATA; n],
        pos: vec![NODATA; n],
        eos: vec![NODATA; n],
        peak: vec![NODATA; n],
        length: vec![NODATA; n],
        integral: vec![NODATA; n],
    };
    // Savitzky–Golay weights, 5 points, quadratic.
    const SG: [f64; 5] = [-3.0 / 35.0, 12.0 / 35.0, 17.0 / 35.0, 12.0 / 35.0, -3.0 / 35.0];
    let mut v = vec![f64::NAN; t];
    let mut sm = vec![0.0f64; t];
    for i in 0..n {
        if i.is_multiple_of(1 << 15) {
            crate::control::check()?;
        }
        for k in 0..t {
            v[k] = series[k].get(i).copied().filter(|x| valued(*x)).map_or(f64::NAN, f64::from);
        }
        let have: Vec<usize> = (0..t).filter(|k| v[*k].is_finite()).collect();
        if have.len() < 5 {
            continue;
        }
        // Gaps filled in a line between the dates either side (by day).
        for k in 0..t {
            if v[k].is_finite() {
                continue;
            }
            let before = have.iter().rev().find(|j| **j < k).copied();
            let after = have.iter().find(|j| **j > k).copied();
            v[k] = match (before, after) {
                (Some(a), Some(b)) => v[a] + (v[b] - v[a]) * (days[k] - days[a]) / (days[b] - days[a]).max(1e-9),
                (Some(a), None) => v[a],
                (None, Some(b)) => v[b],
                (None, None) => 0.0,
            };
        }
        for k in 0..t {
            sm[k] = (0..5).map(|j| SG[j] * v[(k + j).saturating_sub(2).min(t - 1)]).sum();
        }
        let (mut pk, mut top) = (0usize, f64::NEG_INFINITY);
        for (k, x) in sm.iter().enumerate() {
            if *x > top {
                top = *x;
                pk = k;
            }
        }
        let base_l = sm[..=pk].iter().copied().fold(f64::INFINITY, f64::min);
        let base_r = sm[pk..].iter().copied().fold(f64::INFINITY, f64::min);
        let base = base_l.max(base_r).min(top);
        let amp = top - base;
        if amp <= 1e-6 {
            continue;
        }
        let level = base + f * amp;
        // The crossing day, between two dates, in a line.
        let cross = |a: usize, b: usize| -> f64 {
            let (ya, yb) = (sm[a], sm[b]);
            let w = if (yb - ya).abs() > 1e-12 { (level - ya) / (yb - ya) } else { 0.0 };
            days[a] + w.clamp(0.0, 1.0) * (days[b] - days[a])
        };
        let start = (1..=pk).rev().find(|k| sm[k - 1] < level).map_or(days[0], |k| cross(k - 1, k));
        let end = (pk..t - 1).find(|k| sm[k + 1] < level).map_or(days[t - 1], |k| cross(k, k + 1));
        let to_doy = |d: f64| doy[0] + (d - days[0]);
        let wrap = |x: f64| if x > 366.0 { x - 365.0 } else { x };
        out.sos[i] = wrap(to_doy(start)) as f32;
        out.pos[i] = doy[pk] as f32;
        out.eos[i] = wrap(to_doy(end)) as f32;
        out.peak[i] = top as f32;
        out.length[i] = (end - start) as f32;
        let mut area = 0.0;
        for k in 0..t - 1 {
            if days[k + 1] < start || days[k] > end {
                continue;
            }
            area += ((sm[k] - base).max(0.0) + (sm[k + 1] - base).max(0.0)) / 2.0 * (days[k + 1] - days[k]);
        }
        out.integral[i] = area as f32;
    }
    Ok(out)
}

/// How often each pixel is water: the share (%) of its dates whose value is over `threshold`
/// (an index such as MNDWI) or, with `under`, under it (radar dB); and its class: 2 permanent
/// (90% or more), 1 seasonal (10% or more), 0 dry.
pub fn water_frequency(series: &[Vec<f32>], n: usize, threshold: f64, under: bool) -> Result<(Vec<f32>, Vec<f32>), String> {
    let mut pct = vec![NODATA; n];
    let mut class = vec![NODATA; n];
    for i in 0..n {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        let (mut wet, mut seen) = (0usize, 0usize);
        for d in series {
            if let Some(x) = d.get(i).copied().filter(|x| valued(*x)).map(f64::from) {
                seen += 1;
                if (under && x < threshold) || (!under && x > threshold) {
                    wet += 1;
                }
            }
        }
        if seen == 0 {
            continue;
        }
        let p = wet as f64 * 100.0 / seen as f64;
        pct[i] = p as f32;
        class[i] = if p >= 90.0 {
            2.0
        } else if p >= 10.0 {
            1.0
        } else {
            0.0
        };
    }
    Ok((pct, class))
}

/// Each pixel's largest fall from one date to the next (years, for forest loss): the date's
/// `labels` value (such as the year) where the index fell most, when it fell by `drop` or more and
/// stayed down at the next date (not a passing cloud); the fall's size; and 1 lost, 0 not.
pub fn breaks(series: &[Vec<f32>], labels: &[f64], n: usize, drop: f64) -> Result<(Vec<f32>, Vec<f32>, Vec<f32>), String> {
    let t = series.len();
    let mut when = vec![NODATA; n];
    let mut size = vec![NODATA; n];
    let mut class = vec![NODATA; n];
    let mut v: Vec<(usize, f64)> = Vec::with_capacity(t);
    for i in 0..n {
        if i.is_multiple_of(1 << 15) {
            crate::control::check()?;
        }
        v.clear();
        v.extend((0..t).filter_map(|k| series[k].get(i).copied().filter(|x| valued(*x)).map(|x| (k, f64::from(x)))));
        if v.len() < 2 {
            continue;
        }
        let mut best: Option<(usize, f64)> = None;
        for j in 1..v.len() {
            // Before: the mean of up to two earlier dates; after: this date and the next.
            let before = v[j.saturating_sub(2)..j].iter().map(|x| x.1).sum::<f64>() / (j - j.saturating_sub(2)) as f64;
            let after_n = (v.len() - j).min(2);
            let after = v[j..j + after_n].iter().map(|x| x.1).sum::<f64>() / after_n as f64;
            let fall = before - after;
            if fall >= drop && best.is_none_or(|b| fall > b.1) {
                best = Some((v[j].0, fall));
            }
        }
        match best {
            Some((k, fall)) => {
                when[i] = labels.get(k).copied().unwrap_or(f64::NAN) as f32;
                size[i] = fall as f32;
                class[i] = 1.0;
            }
            None => class[i] = 0.0,
        }
    }
    Ok((when, size, class))
}

/// The first date (its `labels` value, such as the year) from which each pixel stays over
/// `threshold` to the last date (built-up land, say); 0 where it never does, and 1 where it has
/// been over from the first date on (already there).
pub fn onset(series: &[Vec<f32>], labels: &[f64], n: usize, threshold: f64) -> Result<(Vec<f32>, Vec<f32>), String> {
    let t = series.len();
    let mut when = vec![NODATA; n];
    let mut class = vec![NODATA; n];
    for i in 0..n {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        let vals: Vec<Option<f64>> = (0..t).map(|k| series[k].get(i).copied().filter(|x| valued(*x)).map(f64::from)).collect();
        if vals.iter().all(Option::is_none) {
            continue;
        }
        // The last stretch over the threshold that reaches the end (missing dates don't break it).
        let mut first: Option<usize> = None;
        for k in (0..t).rev() {
            match vals[k] {
                Some(x) if x > threshold => first = Some(k),
                Some(_) => break,
                None => {}
            }
        }
        match first {
            Some(k) if k == vals.iter().position(Option::is_some).unwrap_or(0) => {
                when[i] = labels.get(k).copied().unwrap_or(f64::NAN) as f32;
                class[i] = 1.0;
            }
            Some(k) => {
                when[i] = labels.get(k).copied().unwrap_or(f64::NAN) as f32;
                class[i] = 2.0;
            }
            None => {
                when[i] = 0.0;
                class[i] = 0.0;
            }
        }
    }
    Ok((when, class))
}

/// Each pixel's standard score against the whole layer, (v − mean) / sd, and classes by it: 1
/// much lower (under −1.5), 2 lower (−1.5 to −0.5), 3 usual, 4 higher (0.5 to 1.5), 5 much higher
/// (over 1.5): hot spots of heat, sinking ground and the like. The mean and sd are returned too.
pub fn zscore(values: &[f32]) -> Result<(Vec<f32>, Vec<f32>, f64, f64), String> {
    let ok: Vec<f64> = values.iter().copied().filter(|x| valued(*x)).map(f64::from).collect();
    if ok.len() < 2 {
        return Err("too few values for a standard score".into());
    }
    let mean = ok.iter().sum::<f64>() / ok.len() as f64;
    let sd = (ok.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / ok.len() as f64).sqrt();
    if sd <= 1e-12 {
        return Err("the values are all the same".into());
    }
    let mut z = vec![NODATA; values.len()];
    let mut class = vec![NODATA; values.len()];
    for (i, x) in values.iter().enumerate() {
        if i.is_multiple_of(1 << 16) {
            crate::control::check()?;
        }
        if !valued(*x) {
            continue;
        }
        let s = (f64::from(*x) - mean) / sd;
        z[i] = s as f32;
        class[i] = if s < -1.5 {
            1.0
        } else if s < -0.5 {
            2.0
        } else if s <= 0.5 {
            3.0
        } else if s <= 1.5 {
            4.0
        } else {
            5.0
        };
    }
    Ok((z, class, mean, sd))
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

    #[test]
    fn a_season_rises_peaks_and_falls() {
        // NDVI every 16 days: low, up to 0.8 at the middle, back down.
        let t = 20;
        let days: Vec<f64> = (0..t).map(|k| 20_000.0 + 16.0 * k as f64).collect();
        let doy: Vec<f64> = (0..t).map(|k| 1.0 + 16.0 * k as f64).collect();
        let curve = |k: usize| 0.2 + 0.6 * (-((k as f64 - 10.0) / 3.0).powi(2)).exp();
        let series: Vec<Vec<f32>> = (0..t).map(|k| vec![curve(k) as f32, if k == 7 { NODATA } else { curve(k) as f32 }]).collect();
        let p = phenology(&series, &days, &doy, 2, 0.2).unwrap();
        assert_eq!(p.pos[0], 161.0);
        assert!(p.sos[0] > 80.0 && p.sos[0] < 150.0, "{}", p.sos[0]);
        assert!(p.eos[0] > 170.0 && p.eos[0] < 250.0, "{}", p.eos[0]);
        assert!(p.peak[0] > 0.7 && p.length[0] > 50.0 && p.integral[0] > 0.0);
        assert!((p.sos[1] - p.sos[0]).abs() < 8.0, "a missing date filled in");
    }

    #[test]
    fn water_breaks_onset_and_scores() {
        let series = vec![vec![0.5f32, 0.5, -0.2], vec![0.4, -0.3, -0.1], vec![0.6, -0.2, -0.3]];
        let (pct, class) = water_frequency(&series, 3, 0.0, false).unwrap();
        assert_eq!(class, [2.0, 1.0, 0.0]);
        assert!((pct[1] - 33.333).abs() < 0.01);
        // Forest (NBR 0.6) lost in the third year; another stays.
        let years = [2019.0, 2020.0, 2021.0, 2022.0];
        let nbr = vec![vec![0.6f32, 0.6], vec![0.62, 0.61], vec![0.1, 0.6], vec![0.15, 0.59]];
        let (when, size, lost) = breaks(&nbr, &years, 2, 0.2).unwrap();
        assert_eq!((when[0], lost[0], lost[1]), (2021.0, 1.0, 0.0));
        assert!(size[0] > 0.4);
        // Built up from 2021 on; built all along; never.
        let built = vec![vec![-0.2f32, 0.3, -0.4], vec![-0.1, 0.2, -0.3], vec![0.1, 0.25, -0.2], vec![0.2, 0.3, -0.1]];
        let (from, c) = onset(&built, &years, 3, 0.0).unwrap();
        assert_eq!(from, [2021.0, 2019.0, 0.0]);
        assert_eq!(c, [2.0, 1.0, 0.0]);
        let (z, zc, mean, _) = zscore(&[1.0, 2.0, 3.0, 10.0, NODATA]).unwrap();
        assert_eq!(mean, 4.0);
        assert_eq!(zc[3], 5.0);
        assert_eq!(z[4], NODATA);
    }
}
