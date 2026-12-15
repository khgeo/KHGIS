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

use std::collections::HashMap;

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

/// Removes short drops from a backscatter series (`t` days, `v` dB): a dip of at least
/// `recover` dB that is back to within 1 dB of the level before it in under `max_days` is rain or
/// a wet day, not a flooded field, and is put back in a line between its sides (Xu et al. 2023,
/// after Asilo et al. 2014).
pub fn rain_filter(t: &[f64], v: &mut [f64], recover: f64, max_days: f64) {
    let n = v.len().min(t.len());
    for _ in 0..4 {
        let mut changed = false;
        for k in 1..n.saturating_sub(1) {
            if v[k] > v[k - 1] || v[k] > v[k + 1] {
                continue;
            }
            let left = (0..k).rev().find(|j| v[*j] >= v[k] + recover);
            let right = left.and_then(|a| (k + 1..n).find(|j| v[*j] >= v[a] - 1.0));
            if let (Some(a), Some(b)) = (left, right)
                && t[b] - t[a] < max_days
            {
                for j in a + 1..b {
                    v[j] = v[a] + (v[b] - v[a]) * (t[j] - t[a]) / (t[b] - t[a]).max(1e-9);
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// `values`' `p`-th percentile (0–100), nearest rank, or `None` when empty.
fn pct(values: &mut [f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable_by(f64::total_cmp);
    let i = ((p / 100.0) * (values.len() - 1) as f64).round() as usize;
    values.get(i.min(values.len() - 1)).copied()
}

/// One field's (or pixel's) SPRI from its filtered series: the best of its growth periods, each a
/// local low `p1` and the highest point `p2` within 120 days after it, and the days (of the year)
/// of each period scoring `threshold` or more, at least 60 days apart.
fn spri_of(t: &[f64], doy: &[f64], v: &[f64], vl: f64, wl: f64, threshold: f64) -> (f64, f64, usize) {
    let depth = (vl - wl).max(1e-6);
    let (mut best, mut best_doy) = (0.0f64, f64::NAN);
    let mut seasons: Vec<(f64, f64)> = Vec::new();
    for k in 0..v.len() {
        let low = (k == 0 || v[k] <= v[k - 1]) && (k + 1 == v.len() || v[k] <= v[k + 1]);
        if !low {
            continue;
        }
        let Some(p2) = (k + 1..v.len()).take_while(|j| t[*j] - t[k] <= 120.0).map(|j| v[j]).reduce(f64::max) else { continue };
        let p1 = v[k];
        let d = p2 - p1;
        let fd = 1.0 / (1.0 + (depth / 2.0 - d).exp());
        let w = ((p1 - wl) / depth).clamp(0.0, 1.0);
        let vv = ((vl - p2) / depth).clamp(0.0, 1.0);
        let s = fd * (1.0 - w * w) * (1.0 - vv * vv);
        if s > best {
            best = s;
            best_doy = doy[k];
        }
        if s >= threshold {
            match seasons.last_mut() {
                Some(last) if t[k] - last.0 < 60.0 => {
                    if s > last.1 {
                        *last = (t[k], s);
                    }
                }
                _ => seasons.push((t[k], s)),
            }
        }
    }
    (best, best_doy, seasons.len())
}

/// Paddy rice by the SAR-based Paddy Rice Index (Xu et al. 2023, *A robust index to extract paddy
/// fields in cloudy regions from SAR time series*, Remote Sensing of Environment 285, 113374):
/// SPRI = f(D) f(W) f(V), how far VH rises after its low (against the local vegetation and water
/// levels `v` and `w`), how close the low comes to water, and the high to vegetation.
pub struct Spri {
    /// 0 other, 1 rice (SPRI ≥ the threshold), 2 water all along.
    pub class: Vec<f32>,
    pub index: Vec<f32>,
    pub sos: Vec<f32>,
    pub seasons: Vec<f32>,
    pub low: Vec<f32>,
    pub range: Vec<f32>,
    pub rice: usize,
    pub water: usize,
    pub v: f64,
    pub w: f64,
    pub units: usize,
}

/// The local levels and how they were found.
pub struct SpriLevels {
    /// Each pixel's segment (field) number, `NODATA` outside: each field's mean series (in power,
    /// not dB) is classified, which takes the speckle away. Without, each pixel's series is the
    /// mean over its 3 × 3 neighbours.
    pub objects: Option<Vec<f32>>,
    /// Each pixel's NDVImax and NDWImax over the year (Sentinel-2): v from vegetation (NDVImax over
    /// 0.4), w from flooded fields (NDVImax over 0.4 and NDWImax over 0.3).
    pub optical: Option<(Vec<f32>, Vec<f32>)>,
    /// Hilly ground: v at the 25th percentile and w at the 75th (deep water in hills is darker
    /// than a flooded paddy); flat: both at the 10th.
    pub hilly: bool,
    pub v: Option<f64>,
    pub w: Option<f64>,
    /// Each pixel's ESA WorldCover class: only farmland is looked at, shrubland (20), grassland
    /// (30), cropland (40) and herbaceous wetland (90), as paddies are mapped (with their
    /// scattered trees and termite mounds, a field's pixels can be any of them); a field is kept
    /// when most of its pixels are farmland, so trees in it don't drop it and a village (built
    /// up, trees) stays out; permanent water (80) is water.
    pub cropland: Option<Vec<f32>>,
}

pub fn spri(
    series: &[Vec<f32>],
    days: &[f64],
    doy: &[f64],
    width: usize,
    height: usize,
    levels: &SpriLevels,
    threshold: f64,
) -> Result<Spri, String> {
    let t = series.len();
    let n = width * height;
    if t < 4 || days.len() != t || doy.len() != t {
        return Err("SPRI needs at least 4 dates, each with its date".into());
    }
    if series.iter().any(|s| s.len() != n) {
        return Err("every date needs the same grid".into());
    }
    // The units classified: fields (objects), or pixels.
    let power = |x: f32| 10f64.powf(f64::from(x) / 10.0);
    let kept = |i: usize| levels.cropland.as_ref().is_none_or(|c| c.get(i).is_some_and(|v| matches!(*v as i32, 20 | 30 | 40 | 90)));
    let lake = |i: usize| levels.cropland.as_ref().is_some_and(|c| c.get(i).is_some_and(|v| *v as i32 == 80));
    let (unit_of, units): (Vec<usize>, usize) = match &levels.objects {
        Some(o) => {
            let mut ids: HashMap<u32, usize> = HashMap::new();
            let mut map = vec![usize::MAX; n];
            let mut farm: Vec<(u32, u32)> = Vec::new();
            for (i, v) in o.iter().enumerate().take(n) {
                if valued(*v) && !lake(i) {
                    let next = ids.len();
                    let u = *ids.entry(v.to_bits()).or_insert(next);
                    if u == farm.len() {
                        farm.push((0, 0));
                    }
                    map[i] = u;
                    farm[u].1 += 1;
                    if kept(i) {
                        farm[u].0 += 1;
                    }
                }
            }
            // A field mostly not farmland (a village, a wood) is left out, whole.
            for m in map.iter_mut() {
                if *m != usize::MAX && farm[*m].0 * 2 < farm[*m].1 {
                    *m = usize::MAX;
                }
            }
            let count = ids.len();
            (map, count)
        }
        None => ((0..n).map(|i| if kept(i) { i } else { usize::MAX }).collect(), n),
    };
    if units == 0 {
        return Err("no fields (objects) over the dates".into());
    }
    // Each unit's series in dB, NaN where a date has none.
    let mut sum = vec![0.0f64; units * t];
    let mut cnt = vec![0u32; units * t];
    for (k, d) in series.iter().enumerate() {
        crate::control::check()?;
        let src: Vec<f32> = if levels.objects.is_none() {
            // Against speckle: the mean power over 3 × 3.
            let lin: Vec<f32> = d.iter().map(|x| if valued(*x) { power(*x) as f32 } else { NODATA }).collect();
            box_mean(&lin, width, height, 1)
        } else {
            d.iter().map(|x| if valued(*x) { power(*x) as f32 } else { NODATA }).collect()
        };
        for (i, x) in src.iter().enumerate() {
            let u = unit_of[i];
            if u != usize::MAX && valued(*x) {
                sum[u * t + k] += f64::from(*x);
                cnt[u * t + k] += 1;
            }
        }
    }
    // The units' filtered series, their lows and highs.
    let mut ut: Vec<Vec<(f64, f64, f64)>> = Vec::with_capacity(units);
    let (mut lo, mut hi) = (vec![f64::NAN; units], vec![f64::NAN; units]);
    for u in 0..units {
        if u.is_multiple_of(1 << 14) {
            crate::control::check()?;
        }
        let pts: Vec<(f64, f64, f64)> = (0..t)
            .filter(|k| cnt[u * t + k] > 0)
            .map(|k| (days[k], doy[k], 10.0 * (sum[u * t + k] / f64::from(cnt[u * t + k])).max(1e-12).log10()))
            .collect();
        let tt: Vec<f64> = pts.iter().map(|p| p.0).collect();
        let mut vv: Vec<f64> = pts.iter().map(|p| p.2).collect();
        rain_filter(&tt, &mut vv, 3.0, 40.0);
        if let (Some(a), Some(b)) = (vv.iter().copied().reduce(f64::min), vv.iter().copied().reduce(f64::max)) {
            lo[u] = a;
            hi[u] = b;
        }
        ut.push(pts.iter().zip(&vv).map(|(p, x)| (p.0, p.1, *x)).collect());
    }
    drop(sum);
    drop(cnt);
    // The local vegetation (v) and water (w) levels.
    let (pv, pw) = if levels.hilly { (25.0, 75.0) } else { (10.0, 10.0) };
    let (mut veg, mut wet) = (Vec::new(), Vec::new());
    if let Some((ndvi, ndwi)) = &levels.optical {
        let mut s = vec![(0.0f64, 0.0f64, 0u32); units];
        for i in 0..n {
            let u = unit_of[i];
            if let (true, Some(a), Some(b)) =
                (u != usize::MAX, ndvi.get(i).copied().filter(|x| valued(*x)), ndwi.get(i).copied().filter(|x| valued(*x)))
            {
                s[u] = (s[u].0 + f64::from(a), s[u].1 + f64::from(b), s[u].2 + 1);
            }
        }
        for u in 0..units {
            if s[u].2 == 0 || hi[u].is_nan() {
                continue;
            }
            let (nd, nw) = (s[u].0 / f64::from(s[u].2), s[u].1 / f64::from(s[u].2));
            if nd > 0.4 {
                veg.push(hi[u]);
                if nw > 0.3 {
                    wet.push(lo[u]);
                }
            }
        }
    }
    if veg.len() < 10 {
        // From the radar alone: vegetation as the units that are ever over -20 dB.
        veg = (0..units).filter(|u| hi[*u] > -20.0).map(|u| hi[u]).collect();
    }
    let v = match levels.v {
        Some(x) => x,
        None => pct(&mut veg, pv).ok_or("no vegetation found to set the V line: give v")?,
    };
    if wet.len() < 10 {
        // Flooded fields from the radar alone: the lows of units that also reach the V line's
        // neighbourhood (vegetated at some time: not lakes).
        wet = (0..units).filter(|u| hi[*u] > v - 3.0 && lo[*u].is_finite()).map(|u| lo[u]).collect();
        wet.retain(|x| *x < v - 3.0);
    }
    let w = match levels.w {
        Some(x) => x,
        None => pct(&mut wet, if levels.hilly { 50.0 } else { pw }).ok_or("no flooded fields found to set the W line: give w")?,
    };
    if v - w < 2.0 {
        return Err(format!("the V line ({v:.1} dB) and the W line ({w:.1} dB) are too close: give v and w"));
    }
    // Each unit's index.
    let mut per = vec![(NODATA, NODATA, NODATA, NODATA, NODATA, NODATA); units];
    let (mut rice_units, mut water_units) = (vec![false; units], vec![false; units]);
    for u in 0..units {
        if u.is_multiple_of(1 << 14) {
            crate::control::check()?;
        }
        let pts = &ut[u];
        if pts.len() < 4 {
            continue;
        }
        let tt: Vec<f64> = pts.iter().map(|p| p.0).collect();
        let dd: Vec<f64> = pts.iter().map(|p| p.1).collect();
        let vv: Vec<f64> = pts.iter().map(|p| p.2).collect();
        let under = vv.iter().filter(|x| **x < (v + w) / 2.0).count();
        if under * 10 >= vv.len() * 7 {
            water_units[u] = true;
            per[u] = (2.0, 0.0, NODATA, 0.0, lo[u] as f32, (hi[u] - lo[u]) as f32);
            continue;
        }
        let (s, day, seasons) = spri_of(&tt, &dd, &vv, v, w, threshold);
        let rice = s >= threshold;
        rice_units[u] = rice;
        per[u] = (
            if rice { 1.0 } else { 0.0 },
            s as f32,
            if rice && day.is_finite() { day as f32 } else { NODATA },
            seasons as f32,
            lo[u] as f32,
            (hi[u] - lo[u]) as f32,
        );
    }
    let mut out = Spri {
        class: vec![NODATA; n],
        index: vec![NODATA; n],
        sos: vec![NODATA; n],
        seasons: vec![NODATA; n],
        low: vec![NODATA; n],
        range: vec![NODATA; n],
        rice: 0,
        water: 0,
        v,
        w,
        units,
    };
    for i in 0..n {
        if lake(i) {
            out.class[i] = 2.0;
            out.index[i] = 0.0;
            out.water += 1;
            continue;
        }
        let u = unit_of[i];
        if u == usize::MAX || per[u].0 == NODATA {
            continue;
        }
        let p = per[u];
        out.class[i] = p.0;
        out.index[i] = p.1;
        out.sos[i] = p.2;
        out.seasons[i] = p.3;
        out.low[i] = p.4;
        out.range[i] = p.5;
        if rice_units[u] {
            out.rice += 1;
        } else if water_units[u] {
            out.water += 1;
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

/// Each pixel's mean over the (2 `r` + 1)² window around it, values without data left out.
fn box_mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    // Integral images of the sum and the count.
    let mut sum = vec![0.0f64; (w + 1) * (h + 1)];
    let mut cnt = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            let (val, c) = v.get(y * w + x).copied().filter(|z| valued(*z)).map_or((0.0, 0), |z| (f64::from(z), 1));
            let i = (y + 1) * (w + 1) + x + 1;
            sum[i] = val + sum[i - 1] + sum[i - (w + 1)] - sum[i - (w + 2)];
            cnt[i] = c + cnt[i - 1] + cnt[i - (w + 1)] - cnt[i - (w + 2)];
        }
    }
    let mut out = vec![NODATA; w * h];
    for y in 0..h {
        for x in 0..w {
            let (x0, y0, x1, y1) = (x.saturating_sub(r), y.saturating_sub(r), (x + r + 1).min(w), (y + r + 1).min(h));
            let at = |xx: usize, yy: usize| yy * (w + 1) + xx;
            let s = sum[at(x1, y1)] - sum[at(x0, y1)] - sum[at(x1, y0)] + sum[at(x0, y0)];
            let c = cnt[at(x1, y1)] + cnt[at(x0, y0)] - cnt[at(x0, y1)] - cnt[at(x1, y0)];
            if c > 0 {
                out[y * w + x] = (s / f64::from(c)) as f32;
            }
        }
    }
    out
}

fn spread_of(v: &[f32]) -> f64 {
    let ok: Vec<f64> = v.iter().copied().filter(|x| valued(*x)).map(f64::from).collect();
    let m = ok.iter().sum::<f64>() / ok.len().max(1) as f64;
    (ok.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / ok.len().max(1) as f64).sqrt()
}

/// Pan-sharpening by the high-pass filter (Gangkofner et al. 2008, *Optimizing the High-Pass
/// Filter Addition Technique for Image Fusion*, PE&RS 74(9)): each band, on the sharp band's grid,
/// plus the sharp band's detail (itself less its mean over a window `ratio` × 2 + 1 wide), weighted
/// by the band's spread over the detail's × `weight`. Or `brovey`: each band × sharp / the bands'
/// mean. `w` × `h` is the grid of all of them.
pub fn pansharpen(
    bands: &[Vec<f32>],
    pan: &[f32],
    w: usize,
    h: usize,
    ratio: usize,
    weight: f64,
    brovey: bool,
) -> Result<Vec<Vec<f32>>, String> {
    let n = w * h;
    if pan.len() != n || bands.iter().any(|b| b.len() != n) {
        return Err("the bands and the sharp band need one grid".into());
    }
    crate::control::check()?;
    if brovey {
        let mut out: Vec<Vec<f32>> = bands.iter().map(|_| vec![NODATA; n]).collect();
        for i in 0..n {
            if i.is_multiple_of(1 << 16) {
                crate::control::check()?;
            }
            let Some(p) = pan.get(i).copied().filter(|x| valued(*x)) else { continue };
            let vals: Vec<f32> = bands.iter().filter_map(|b| b.get(i).copied().filter(|x| valued(*x))).collect();
            if vals.len() != bands.len() {
                continue;
            }
            let mean = vals.iter().map(|x| f64::from(*x)).sum::<f64>() / vals.len() as f64;
            if mean.abs() < 1e-12 {
                continue;
            }
            for (o, v) in out.iter_mut().zip(&vals) {
                o[i] = (f64::from(*v) * f64::from(p) / mean) as f32;
            }
        }
        return Ok(out);
    }
    let low = box_mean(pan, w, h, ratio.max(1));
    let detail: Vec<f32> = pan.iter().zip(&low).map(|(p, l)| if valued(*p) && valued(*l) { p - l } else { NODATA }).collect();
    let sd_detail = spread_of(&detail).max(1e-12);
    let mut out = Vec::with_capacity(bands.len());
    for b in bands {
        crate::control::check()?;
        let wgt = spread_of(b) / sd_detail * weight;
        out.push(
            b.iter()
                .zip(&detail)
                .map(|(v, d)| if valued(*v) && valued(*d) { (f64::from(*v) + f64::from(*d) * wgt) as f32 } else { *v })
                .collect(),
        );
    }
    Ok(out)
}

/// Each pixel's slope and aspect (radians; aspect clockwise from north, the way it faces) from an
/// elevation model on the image's grid, cells `cell` metres (Horn 1981).
fn slope_aspect(dem: &[f32], w: usize, h: usize, cell: f64) -> (Vec<f64>, Vec<f64>) {
    let n = w * h;
    let (mut slope, mut aspect) = (vec![f64::NAN; n], vec![f64::NAN; n]);
    let z = |x: usize, y: usize| dem.get(y * w + x).copied().filter(|v| valued(*v)).map(f64::from);
    for y in 0..h {
        for x in 0..w {
            let Some(c) = z(x, y) else { continue };
            let at = |dx: i64, dy: i64| {
                let (xx, yy) = ((x as i64 + dx).clamp(0, w as i64 - 1) as usize, (y as i64 + dy).clamp(0, h as i64 - 1) as usize);
                z(xx, yy).unwrap_or(c)
            };
            let dzdx = ((at(1, -1) + 2.0 * at(1, 0) + at(1, 1)) - (at(-1, -1) + 2.0 * at(-1, 0) + at(-1, 1))) / (8.0 * cell);
            let dzdy = ((at(-1, 1) + 2.0 * at(0, 1) + at(1, 1)) - (at(-1, -1) + 2.0 * at(0, -1) + at(1, -1))) / (8.0 * cell);
            slope[y * w + x] = (dzdx * dzdx + dzdy * dzdy).sqrt().atan();
            // Rows grow southwards: the face points down the slope, to (-dzdx, +dzdy) east and south.
            aspect[y * w + x] = (-dzdx).atan2(dzdy).rem_euclid(std::f64::consts::TAU);
        }
    }
    (slope, aspect)
}

/// Topographic correction of reflectance bands for the sun's angle on each slope: the
/// illumination cos i = cos z cos s + sin z sin s cos(φ − a) (sun zenith z and azimuth φ, slope s,
/// aspect a), then the C-correction (Teillet et al. 1982, *On the slope-aspect correction of
/// multispectral scanner data*, Canadian Journal of Remote Sensing 8(2)): ρ (cos z + c) over
/// (cos i plus c), c each band's intercept over slope of ρ against cos i; or, with `cosine`,
/// ρ cos z / cos i. Returns the bands and each band's c.
#[expect(clippy::too_many_arguments, reason = "each argument is a separate setting of the one call")]
pub fn topo_correct(
    bands: &[Vec<f32>],
    dem: &[f32],
    w: usize,
    h: usize,
    cell: f64,
    sun_azimuth: f64,
    sun_elevation: f64,
    cosine: bool,
) -> Result<(Vec<Vec<f32>>, Vec<f64>), String> {
    let n = w * h;
    if dem.len() != n || bands.iter().any(|b| b.len() != n) {
        return Err("the bands and the elevation model need one grid".into());
    }
    crate::control::check()?;
    let zen = (90.0 - sun_elevation.clamp(1.0, 90.0)).to_radians();
    let az = sun_azimuth.to_radians();
    let (slope, aspect) = slope_aspect(dem, w, h, cell.max(0.01));
    let cos_i: Vec<f64> = (0..n).map(|i| zen.cos() * slope[i].cos() + zen.sin() * slope[i].sin() * (az - aspect[i]).cos()).collect();
    crate::control::check()?;
    let (mut out, mut cs) = (Vec::with_capacity(bands.len()), Vec::with_capacity(bands.len()));
    for b in bands {
        crate::control::check()?;
        // ρ against cos i, least squares.
        let (mut sx, mut sy, mut sxx, mut sxy, mut k) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in (0..n).step_by((n / 200_000).max(1)) {
            if let Some(v) = b.get(i).copied().filter(|x| valued(*x)).map(f64::from)
                && cos_i[i].is_finite()
            {
                sx += cos_i[i];
                sy += v;
                sxx += cos_i[i] * cos_i[i];
                sxy += cos_i[i] * v;
                k += 1.0;
            }
        }
        let m = if k > 1.0 { (k * sxy - sx * sy) / (k * sxx - sx * sx).max(1e-12) } else { 0.0 };
        let intercept = if k > 0.0 { (sy - m * sx) / k } else { 0.0 };
        let c = if m > 1e-9 { intercept / m } else { f64::INFINITY };
        cs.push(c);
        out.push(
            b.iter()
                .enumerate()
                .map(|(i, v)| {
                    if !valued(*v) || !cos_i[i].is_finite() {
                        return *v;
                    }
                    let x = f64::from(*v);
                    let y = if cosine {
                        x * zen.cos() / cos_i[i].max(0.1)
                    } else if c.is_finite() {
                        x * (zen.cos() + c) / (cos_i[i] + c).max(0.05)
                    } else {
                        x
                    };
                    y as f32
                })
                .collect(),
        );
    }
    Ok((out, cs))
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

    #[test]
    fn sharpened_bands_take_the_detail() {
        let (w, h) = (8usize, 8usize);
        // A blurry band and a sharp edge in the pan band.
        let band: Vec<f32> = (0..w * h).map(|i| if i % w < 4 { 0.2 } else { 0.3 }).collect();
        let pan: Vec<f32> = (0..w * h).map(|i| if i % w < 4 { 0.1 } else { 0.5 }).collect();
        let hpf = pansharpen(std::slice::from_ref(&band), &pan, w, h, 1, 0.3, false).unwrap();
        assert!(hpf[0][3] < 0.2 && hpf[0][4] > 0.3, "the edge sharpened: {} {}", hpf[0][3], hpf[0][4]);
        let bro = pansharpen(&[band.clone(), band], &pan, w, h, 1, 0.3, true).unwrap();
        assert!((bro[0][0] - 0.1).abs() < 1e-6);
    }

    #[test]
    fn slopes_facing_the_sun_are_darkened() {
        // A slope rising westward faces east, to a morning sun in the east (azimuth 90°).
        let (w, h) = (10usize, 10usize);
        let dem: Vec<f32> = (0..w * h).map(|i| (w - i % w) as f32 * 10.0).collect();
        let (_, aspect) = slope_aspect(&dem, w, h, 10.0);
        assert!((aspect[55].to_degrees() - 90.0).abs() < 1e-6, "{}", aspect[55].to_degrees());
        let lit = vec![0.3f32; w * h];
        let (out, c) = topo_correct(&[lit], &dem, w, h, 10.0, 90.0, 30.0, true).unwrap();
        assert!(out[0][55] < 0.3, "a lit slope is made darker: {}", out[0][55]);
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn rain_dips_go_and_floods_stay() {
        let t: Vec<f64> = (0..10).map(|k| 12.0 * k as f64).collect();
        // A one-date dip (rain), then a flooded field recovering over 60 days.
        let mut v = vec![-14.0, -22.0, -14.0, -14.0, -24.0, -23.0, -21.0, -18.0, -15.0, -14.0];
        rain_filter(&t, &mut v, 3.0, 40.0);
        assert!((v[1] + 14.0).abs() < 1e-9, "the rain dip filled: {}", v[1]);
        assert_eq!(v[4], -24.0, "the flood kept");
    }

    #[test]
    fn spri_tells_rice_from_other_crops_water_and_rain() {
        let t = 30;
        let days: Vec<f64> = (0..t).map(|k| 20_089.0 + 12.0 * k as f64).collect();
        let doy: Vec<f64> = (0..t).map(|k| 1.0 + 12.0 * k as f64).collect();
        let rice = |k: usize| -> f32 {
            match k {
                0..=13 => -17.0,
                14 => -24.0,
                15 => -23.0,
                16 => -20.0,
                17 => -17.0,
                18 => -15.0,
                _ => -14.0,
            }
        };
        let other = |k: usize| -> f32 { if (10..16).contains(&k) { -16.0 } else { -12.5 } };
        let rain = |k: usize| -> f32 { if k == 8 { -22.0 } else { -14.0 } };
        // Four pixels in a row of 4 × 1, each its own object.
        let series: Vec<Vec<f32>> = (0..t).map(|k| vec![rice(k), other(k), -26.0, rain(k)]).collect();
        let levels = SpriLevels {
            objects: Some(vec![1.0, 2.0, 3.0, 4.0]),
            optical: None,
            hilly: false,
            v: Some(-15.0),
            w: Some(-24.0),
            cropland: None,
        };
        let r = spri(&series, &days, &doy, 4, 1, &levels, 0.6).unwrap();
        assert_eq!(r.class, [1.0, 0.0, 2.0, 0.0], "{:?}", r.index);
        assert!(r.index[0] > 0.9 && r.index[1] < 0.3 && r.index[3] < 0.3, "{:?}", r.index);
        assert_eq!(r.sos[0], 169.0);
        assert_eq!(r.seasons[0], 1.0);
        // The levels found from the radar alone, each pixel its own field.
        let auto = SpriLevels {
            objects: Some((1..=60).map(|i| i as f32).collect()),
            optical: None,
            hilly: false,
            v: None,
            w: None,
            cropland: None,
        };
        let wide: Vec<Vec<f32>> = (0..t)
            .map(|k| {
                (0..60)
                    .map(|i| {
                        if i % 3 == 0 {
                            rice(k)
                        } else if i % 3 == 1 {
                            other(k)
                        } else {
                            rain(k)
                        }
                    })
                    .collect()
            })
            .collect();
        let a = spri(&wide, &days, &doy, 60, 1, &auto, 0.6).unwrap();
        assert!((a.v + 14.0).abs() < 0.01 && (a.w + 24.0).abs() < 0.01, "{} {}", a.v, a.w);
        assert_eq!(a.rice, 20);
        // Pixels without fields: smoothed over their neighbours, still classified.
        let px = SpriLevels { objects: None, optical: None, hilly: false, v: Some(-15.0), w: Some(-24.0), cropland: None };
        assert!(spri(&wide, &days, &doy, 60, 1, &px, 0.6).is_ok());
        // WorldCover: trees (10) left out, a lake (80) water, cropland (40) classified.
        let land = SpriLevels { cropland: Some(vec![40.0, 10.0, 80.0, 20.0]), ..levels };
        let r = spri(&series, &days, &doy, 4, 1, &land, 0.6).unwrap();
        assert_eq!(r.class, [1.0, NODATA, 2.0, 0.0]);
        // By field: one mostly farmland (two cropland pixels, one of trees) kept whole; one of
        // trees alone left out.
        let fields = SpriLevels { objects: Some(vec![1.0, 1.0, 1.0, 2.0]), cropland: Some(vec![40.0, 40.0, 10.0, 10.0]), ..land };
        let r = spri(&series, &days, &doy, 4, 1, &fields, 0.6).unwrap();
        assert!(r.class[..3].iter().all(|c| *c != NODATA), "{:?}", r.class);
        assert_eq!(r.class[3], NODATA);
    }
}
