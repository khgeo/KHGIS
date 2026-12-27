//! A field's weather from Open-Meteo: the days since sowing (ERA5 and the models), two weeks to
//! come, and the ground's moisture. Read anew each time KHGIS runs, never kept with the project.

use serde_json::Value;

use super::take;
use crate::rslab::{Answer, fetch};
use crate::rssignal::{civil, day_of};

const DAILY: &str = "temperature_2m_max,temperature_2m_min,precipitation_sum,et0_fao_evapotranspiration";
/// The forecast service's own days back; before these the archive's.
const BACK: i64 = 31;
/// The archive is this many days behind.
const LATE: i64 = 6;
/// A crop grows with the degrees over the first, up to the second.
pub(crate) const BASE: f64 = 10.0;
const CAP: f64 = 30.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Day {
    pub day: i64,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub rain: Option<f64>,
    /// Water a reference crop would use, mm.
    pub thirst: Option<f64>,
}

impl Day {
    /// Degrees of growth.
    fn growth(&self) -> f64 {
        let (Some(a), Some(b)) = (self.high, self.low) else { return 0.0 };
        (a.clamp(BASE, CAP) + b.clamp(BASE, CAP)) / 2.0 - BASE
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Weather {
    pub days: Vec<Day>,
    /// Water in the ground 3 to 9 cm down, by volume, each day.
    pub moisture: Vec<(i64, f64)>,
}

/// What a week or a season came to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sum {
    pub rain: f64,
    pub thirst: f64,
    pub growth: f64,
}

/// What the weather asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Note {
    Heavy {
        day: i64,
        mm: f64,
    },
    Heat {
        days: usize,
        most: f64,
    },
    Dry,
    /// Dry days in the week, for spraying or fertilizer.
    Spray(Vec<i64>),
    Calm,
}

impl Weather {
    pub(crate) fn sum(&self, from: i64, to: i64) -> Sum {
        let mut s = Sum::default();
        for d in self.days.iter().filter(|d| d.day >= from && d.day <= to) {
            s.rain += d.rain.unwrap_or(0.0);
            s.thirst += d.thirst.unwrap_or(0.0);
            s.growth += d.growth();
        }
        s
    }
    pub(crate) fn on(&self, day: i64) -> Option<&Day> {
        self.days.iter().find(|d| d.day == day)
    }
    pub(crate) fn notes(&self, today: i64) -> Vec<Note> {
        let next: Vec<&Day> = self.days.iter().filter(|d| d.day >= today && d.day < today + 7).collect();
        let mut out = Vec::new();
        if let Some(d) = next.iter().find(|d| d.rain.is_some_and(|r| r >= 50.0)) {
            out.push(Note::Heavy { day: d.day, mm: d.rain.unwrap_or(0.0) });
        }
        let hot: Vec<f64> = next.iter().filter_map(|d| d.high).filter(|h| *h >= 36.0).collect();
        if !hot.is_empty() {
            out.push(Note::Heat { days: hot.len(), most: hot.iter().copied().fold(0.0, f64::max) });
        }
        let before = self.days.iter().filter(|d| d.day < today && d.day >= today - 10 && d.rain.is_some()).count();
        if before >= 8 && next.len() >= 6 && self.sum(today - 10, today - 1).rain < 5.0 && self.sum(today, today + 6).rain < 5.0 {
            out.push(Note::Dry);
        }
        if out.is_empty() {
            out.push(Note::Calm);
        }
        let dry: Vec<i64> = next.iter().filter(|d| d.rain.is_some_and(|r| r < 1.0)).map(|d| d.day).take(3).collect();
        if !dry.is_empty() && hot.is_empty() {
            out.push(Note::Spray(dry));
        }
        out
    }
}

fn days(v: &Value) -> Vec<Day> {
    let d = &v["daily"];
    let at = |name: &str, i: usize| d[name].get(i).and_then(Value::as_f64);
    let time = d["time"].as_array().map_or(&[][..], Vec::as_slice);
    time.iter()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(Day {
                day: day_of(t.as_str()?)?,
                high: at("temperature_2m_max", i),
                low: at("temperature_2m_min", i),
                rain: at("precipitation_sum", i),
                thirst: at("et0_fao_evapotranspiration", i),
            })
        })
        .collect()
}

/// The forecast's answer, and the archive's for the days before it.
fn read(near: &[u8], old: Option<&[u8]>) -> Result<Weather, String> {
    let v: Value = serde_json::from_slice(near).map_err(|e| e.to_string())?;
    if let Some(why) = v["reason"].as_str() {
        return Err(why.to_string());
    }
    let mut out = Weather { days: days(&v), moisture: Vec::new() };
    let first = out.days.first().map(|d| d.day).ok_or("no days")?;
    if let Some(v) = old.and_then(|b| serde_json::from_slice::<Value>(b).ok()) {
        let mut all: Vec<Day> = days(&v).into_iter().filter(|d| d.day < first).collect();
        all.append(&mut out.days);
        out.days = all;
    }
    let h = &v["hourly"];
    let mut sums: std::collections::BTreeMap<i64, (f64, f64)> = std::collections::BTreeMap::new();
    let pairs = h["time"].as_array().into_iter().flatten().zip(h["soil_moisture_3_to_9cm"].as_array().into_iter().flatten());
    for (t, v) in pairs {
        if let (Some(d), Some(v)) = (t.as_str().and_then(|t| day_of(t.get(..10)?)), v.as_f64()) {
            let s = sums.entry(d).or_default();
            (s.0, s.1) = (s.0 + v, s.1 + 1.0);
        }
    }
    out.moisture = sums.into_iter().map(|(d, (s, n))| (d, s / n)).collect();
    Ok(out)
}

/// A field's weather, or its way here.
#[derive(Default)]
pub(crate) struct Asked {
    /// Of which field, and since when.
    pub key: (String, i64),
    near: Option<Answer>,
    old: Option<Answer>,
    come: (Option<Vec<u8>>, Option<Vec<u8>>),
    pub got: Option<Weather>,
    pub failed: Option<String>,
}

/// The days are asked for from `from`; the archive only when it goes back that far.
pub(crate) fn ask(key: String, at: [f64; 2], from: i64, today: i64) -> Asked {
    let place = format!("latitude={:.4}&longitude={:.4}&timezone=auto&daily={DAILY}", at[1], at[0]);
    let near =
        fetch(&format!("https://api.open-meteo.com/v1/forecast?{place}&hourly=soil_moisture_3_to_9cm&past_days={BACK}&forecast_days=14"));
    let end = today - (BACK + 1).max(LATE);
    let old = (from <= end).then(|| {
        fetch(&format!("https://archive-api.open-meteo.com/v1/archive?{place}&start_date={}&end_date={}", civil(from), civil(end)))
    });
    Asked { key: (key, from), near: Some(near), old, ..Asked::default() }
}

impl Asked {
    pub(crate) fn waiting(&self) -> bool {
        self.near.is_some() || self.old.is_some()
    }
    pub(crate) fn poll(&mut self) {
        if let Some(r) = self.near.as_ref().and_then(take) {
            self.near = None;
            match r {
                Ok(b) => self.come.0 = Some(b),
                Err(e) => (self.failed, self.old) = (Some(e), None),
            }
        }
        if let Some(r) = self.old.as_ref().and_then(take) {
            // Without the archive, the last month is still shown.
            (self.old, self.come.1) = (None, r.ok());
        }
        if !self.waiting()
            && let Some(near) = self.come.0.take()
        {
            match read(&near, self.come.1.take().as_deref()) {
                Ok(w) => self.got = Some(w),
                Err(e) => self.failed = Some(e),
            }
        }
    }
}

#[cfg(test)]
impl Asked {
    /// Come already, for tests of what is shown.
    pub(crate) fn come(key: (String, i64), got: Weather) -> Asked {
        Asked { key, got: Some(got), ..Asked::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_days_the_sums_and_the_warnings() {
        let today = day_of("2026-12-28").unwrap();
        let time: Vec<String> = (today - 31..today + 14).map(civil).collect();
        let n = time.len();
        let mut rain = vec![0.0; n];
        rain[33] = 64.0;
        let mut high = vec![31.0; n];
        high[35] = 37.2;
        let daily = json!({"time": time, "temperature_2m_max": high, "temperature_2m_min": vec![21.0; n],
            "precipitation_sum": rain, "et0_fao_evapotranspiration": vec![4.0; n]});
        let hours = json!({"time": ["2026-12-28T00:00", "2026-12-28T01:00"], "soil_moisture_3_to_9cm": [0.2, 0.3]});
        let near = json!({"daily": daily, "hourly": hours}).to_string();
        let old =
            json!({"daily": {"time": ["2026-11-26", "2026-11-27", "2026-11-28"], "precipitation_sum": [7.0, 9.0, 100.0]}}).to_string();
        let w = read(near.as_bytes(), Some(old.as_bytes())).unwrap();
        // The archive's days the forecast has too are the forecast's.
        assert_eq!((w.days.len(), w.days[0].day), (n + 1, today - 32));
        assert_eq!(w.moisture, [(today, 0.25)]);
        let s = w.sum(today, today + 6);
        assert_eq!((s.rain, s.thirst), (64.0, 28.0));
        // 31 counts as 30: (30 + 21) / 2 - 10.
        assert!((s.growth - 7.0 * 15.5).abs() < 1e-9);
        assert_eq!(w.notes(today), [Note::Heavy { day: today + 2, mm: 64.0 }, Note::Heat { days: 1, most: 37.2 }]);
        assert_eq!(w.notes(today + 6)[..1], [Note::Calm]);
        assert_eq!(w.notes(today - 14)[..1], [Note::Dry]);
        assert!(read(br#"{"error": true, "reason": "too many"}"#, None).unwrap_err().contains("too many"));
    }
}
