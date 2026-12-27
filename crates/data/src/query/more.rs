//! The functions of dates, shapes, colours, angles and patterns: [`Eval::more`], which the
//! evaluator calls for a function it doesn't work out itself.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};

use chrono::Datelike;

use super::{Eval, Fault, Func, MAX_TEXT, channel, checked, real, text, whole};
use crate::date_format::DateFormat;
use crate::{Date, DateTime, FieldType, Geometry, Value};

const DAY_US: i64 = 86_400_000_000;
/// The months and days of the week, in English and Khmer.
const MONTHS: [(&str, &str); 12] = [
    ("January", "មករា"),
    ("February", "កុម្ភៈ"),
    ("March", "មីនា"),
    ("April", "មេសា"),
    ("May", "ឧសភា"),
    ("June", "មិថុនា"),
    ("July", "កក្កដា"),
    ("August", "សីហា"),
    ("September", "កញ្ញា"),
    ("October", "តុលា"),
    ("November", "វិច្ឆិកា"),
    ("December", "ធ្នូ"),
];
const DAYS: [(&str, &str); 7] = [
    ("Sunday", "អាទិត្យ"),
    ("Monday", "ចន្ទ"),
    ("Tuesday", "អង្គារ"),
    ("Wednesday", "ពុធ"),
    ("Thursday", "ព្រហស្បតិ៍"),
    ("Friday", "សុក្រ"),
    ("Saturday", "សៅរ៍"),
];

/// A regular expression read, or what is wrong with it in one line.
pub(super) fn pattern(p: &str) -> Result<regex::Regex, String> {
    regex::RegexBuilder::new(p).size_limit(1 << 20).build().map_err(|e| {
        let said = e.to_string();
        format!(
            "the pattern '{p}' can't be read: {}",
            said.lines().last().unwrap_or("not a regular expression").trim_start_matches("error: ")
        )
    })
}

/// How a date is written, from `dd/MM/yyyy HH:mm` (or its `%d/%m/%Y %H:%M`).
pub(super) fn reader(format: &str) -> Result<DateFormat, String> {
    if format.contains('%') {
        return DateFormat::new(format, None);
    }
    let mut out = String::new();
    for (t, literal) in tokens(format) {
        out.push_str(match t {
            _ if literal => t,
            "yyyy" => "%Y",
            "MM" => "%m",
            "M" => "%-m",
            "dd" => "%d",
            "d" => "%-d",
            "HH" | "hh" => "%H",
            "H" | "h" => "%-H",
            "mm" => "%M",
            "ss" => "%S",
            other => return Err(format!("'{other}' isn't read in a date: write yyyy, MM, dd, HH, mm and ss")),
        });
    }
    DateFormat::new(&out, None)
}

/// A date format's runs of one letter (`yyyy`, `MM`), and what stands between them (`true`).
fn tokens(format: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = format.get(at..).and_then(|s| s.chars().next()) {
        let rest = format.get(at..).unwrap_or_default();
        let code = matches!(c, 'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's');
        let len =
            rest.find(|x: char| if code { x != c } else { matches!(x, 'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's') }).unwrap_or(rest.len());
        out.push((rest.get(..len).unwrap_or_default(), !code));
        at += len.max(1);
    }
    out
}

fn written(t: DateTime, format: &str, khmer: bool) -> String {
    let (y, m, d) = t.date().ymd();
    let s = t.micros().rem_euclid(DAY_US) / 1_000_000;
    let (hour, minute, second) = (s / 3600, s / 60 % 60, s % 60);
    let named = |of: &[(&str, &str)], i: i64, short: bool| {
        let (en, km) = usize::try_from(i).ok().and_then(|i| of.get(i).copied()).unwrap_or_default();
        if khmer { km.to_string() } else { en.chars().take(if short { 3 } else { usize::MAX }).collect() }
    };
    let week = (i64::from(t.date().days()) + 4).rem_euclid(7);
    let mut out = String::new();
    for (code, literal) in tokens(format) {
        match code {
            _ if literal => out.push_str(code),
            "yyyy" | "yyy" => out.push_str(&format!("{y:04}")),
            "yy" | "y" => out.push_str(&format!("{:02}", y % 100)),
            "MMMM" => out.push_str(&named(&MONTHS, m - 1, false)),
            "MMM" => out.push_str(&named(&MONTHS, m - 1, true)),
            "MM" => out.push_str(&format!("{m:02}")),
            "M" => out.push_str(&m.to_string()),
            "dddd" => out.push_str(&named(&DAYS, week, false)),
            "ddd" => out.push_str(&named(&DAYS, week, true)),
            "dd" => out.push_str(&format!("{d:02}")),
            "d" => out.push_str(&d.to_string()),
            "HH" | "hh" => out.push_str(&format!("{hour:02}")),
            "H" | "h" => out.push_str(&hour.to_string()),
            "mm" => out.push_str(&format!("{minute:02}")),
            "m" => out.push_str(&minute.to_string()),
            "ss" => out.push_str(&format!("{second:02}")),
            "s" => out.push_str(&second.to_string()),
            other => out.push_str(other),
        }
    }
    if khmer { khmer_digits(&out) } else { out }
}

fn khmer_digits(s: &str) -> String {
    s.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect()
}

fn plain_digits(s: &str) -> String {
    let digit = |c: char| u32::from(c).checked_sub(0x17E0).and_then(|d| char::from_digit(d, 10));
    s.chars().map(|c| digit(c).unwrap_or(c)).collect()
}

/// A colour as its red, green, blue and alpha, from `#rgb`, `#rrggbb`, `#rrggbbaa` or `r,g,b[,a]`.
fn colour(s: &str) -> Option<[f64; 4]> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#').filter(|h| h.is_ascii()) {
        let long: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
        let part = |i: usize| long.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok()).map(f64::from);
        return match long.len() {
            6 => Some([part(0)?, part(2)?, part(4)?, 255.0]),
            8 => Some([part(0)?, part(2)?, part(4)?, part(6)?]),
            _ => None,
        };
    }
    let n: Vec<f64> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match n.as_slice() {
        [r, g, b] => Some([*r, *g, *b, 255.0]),
        [r, g, b, a] => Some([*r, *g, *b, *a]),
        _ => None,
    }
}

fn hex(c: [f64; 4]) -> Value {
    let [r, g, b, a] = c.map(channel);
    Value::Text(if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") })
}

/// Hue (0 to 360), saturation and lightness (0 to 1).
fn hsl([r, g, b, _]: [f64; 4]) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d <= 0.0 {
        return (0.0, 0.0, l);
    }
    let h = if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-9), l)
}

fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> [f64; 4] {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let k = |n: f64| {
        let k = (n + h.rem_euclid(360.0) / 30.0).rem_euclid(12.0);
        (l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0
    };
    [k(0.0), k(8.0), k(4.0), a]
}

fn letters_between(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().take(1000).collect(), b.to_lowercase().chars().take(1000).collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = i;
        let mut left = i + 1;
        if let Some(first) = row.first_mut() {
            *first = left;
        }
        for (y, up) in b.iter().zip(row.iter_mut().skip(1)) {
            let new = (corner + usize::from(x != y)).min(*up + 1).min(left + 1);
            corner = *up;
            *up = new;
            left = new;
        }
    }
    row.last().copied().unwrap_or(0)
}

/// Its thousands apart: `1,234,567.89`.
fn grouped(x: f64, places: usize) -> String {
    let s = format!("{:.places$}", x.abs());
    let (int, rest) = s.split_once('.').map_or((s.as_str(), None), |(i, r)| (i, Some(r)));
    let mut out = String::new();
    if x < 0.0 && s.bytes().any(|b| b.is_ascii_digit() && b != b'0') {
        out.push('-');
    }
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(rest) = rest {
        out.push('.');
        out.push_str(rest);
    }
    out
}

fn here_and_now() -> Option<DateTime> {
    DateTime::local(chrono::Local::now().naive_local().and_utc().timestamp_micros() / 1_000_000 * 1_000_000)
}

/// A number from 0 up to 1 that is always the same for `id` and `seed`.
fn chance(id: u64, seed: u64) -> f64 {
    let mut z = id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seed.wrapping_mul(0xD1B5_4A32_D192_ED03).wrapping_add(0x632B_E59B_D9B4_E019);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn long(n: usize) -> Value {
    i64::try_from(n).map(Value::Int).unwrap_or(Value::Null)
}

impl<'a> Eval<'a> {
    /// The function `f` of `n` arguments, each read by `arg`, as a number by `number`; `missing`
    /// notes an argument that was missing.
    pub(super) fn more(
        &self,
        f: Func,
        n: usize,
        arg: &dyn Fn(usize) -> Cow<'a, Value>,
        number: &dyn Fn(&Value) -> Option<f64>,
        missing: &Cell<bool>,
    ) -> Value {
        self.more_of(f, n, arg, number, missing).unwrap_or(Value::Null)
    }

    /// `f`'s value; `None` for null.
    fn more_of(
        &self,
        f: Func,
        count: usize,
        arg: &dyn Fn(usize) -> Cow<'a, Value>,
        number: &dyn Fn(&Value) -> Option<f64>,
        missing: &Cell<bool>,
    ) -> Option<Value> {
        let num = |i: usize| number(&arg(i));
        let txt = |i: usize| {
            let v = arg(i);
            (!v.is_null()).then(|| v.to_string())
        };
        let of = |x: f64| self.or_fail(checked(x));
        // A date, or text that reads as one.
        let when = |i: usize| {
            let v = arg(i);
            let t = match &*v {
                Value::Date(d) => Some(DateTime::from_date(*d)),
                Value::DateTime(t) => Some(*t),
                Value::Text(s) => DateTime::parse(s.trim()),
                _ => None,
            };
            if t.is_none() {
                if v.asks_null() {
                    missing.set(true);
                } else {
                    self.fail(Fault::NotADate);
                }
            }
            t
        };
        let day = |i: usize| {
            chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?.checked_add_signed(chrono::Duration::days(when(i)?.date().days().into()))
        };
        let clock = |i: usize| Some(when(i)?.micros().rem_euclid(DAY_US) / 1_000_000);
        // A day moved, as the date or the date and time it was.
        let moved = |t: DateTime, to: Date, plain: bool| {
            if plain {
                return Some(Value::Date(to));
            }
            let micros = i64::from(to.days()) * DAY_US + t.micros().rem_euclid(DAY_US);
            match t.offset() {
                Some(o) => DateTime::with_offset(micros, o),
                None => DateTime::local(micros),
            }
            .map(Value::DateTime)
        };
        let tint = |i: usize| txt(i).and_then(|s| colour(&s));
        let geometry = || self.ds.features.get(self.row).and_then(|f| f.geometry.as_ref());
        let extent = || geometry().map(Geometry::extent).filter(|e| e.min_x <= e.max_x);
        let ends = || match geometry()? {
            Geometry::Line(parts) => Some((*parts.first()?.first()?, *parts.last()?.last()?)),
            _ => None,
        };
        let matcher = |i: usize| {
            let p = txt(i)?;
            thread_local! {
                /// The pattern read last: most expressions have one, read for every feature.
                static LAST: RefCell<Option<(String, regex::Regex)>> = const { RefCell::new(None) };
            }
            LAST.with(|last| {
                let mut last = last.borrow_mut();
                if last.as_ref().is_none_or(|(was, _)| *was != p) {
                    match pattern(&p) {
                        Ok(r) => *last = Some((p, r)),
                        Err(_) => {
                            self.fail(Fault::Pattern);
                            return None;
                        }
                    }
                }
                last.as_ref().map(|(_, r)| r.clone())
            })
        };
        let place = |s: &str, byte: usize| long(s.get(..byte).map_or(0, |b| b.chars().count()) + 1);
        Some(match f {
            Func::ToDate | Func::ToDateTime => {
                let date = f == Func::ToDate;
                let t = if count > 1 {
                    let (s, p) = (txt(0)?, txt(1)?);
                    let ty = if date { FieldType::Date } else { FieldType::DateTime };
                    match reader(&p).ok().map(|r| r.parse(&plain_digits(&s), ty).0) {
                        Some(v) if !v.is_null() => return Some(v),
                        _ if s.trim().is_empty() => return None,
                        _ => return Some(self.fail(Fault::NotADate)),
                    }
                } else {
                    when(0)?
                };
                if date { Value::Date(t.date()) } else { Value::DateTime(t) }
            }
            Func::ToDms => {
                let x = num(0)?;
                let places = if count > 1 { num(1)?.clamp(0.0, 9.0) as usize } else { 0 };
                let unit = 10f64.powi(places as i32);
                let s = (x.abs() * 3600.0 * unit).round() / unit;
                let (d, rest) = ((s / 3600.0).floor(), s.rem_euclid(3600.0));
                let (m, s) = ((rest / 60.0).floor(), rest.rem_euclid(60.0));
                text(format!(
                    "{}{d}° {m:02}′ {s:0w$.places$}″",
                    if x < 0.0 { "-" } else { "" },
                    w = if places > 0 { places + 3 } else { 2 }
                ))
            }
            Func::ToKhmer => text(khmer_digits(&txt(0)?)),
            Func::FromKhmer => text(plain_digits(&txt(0)?)),
            Func::Sin => of(num(0)?.sin()),
            Func::Cos => of(num(0)?.cos()),
            Func::Tan => of(num(0)?.tan()),
            Func::Asin => of(num(0)?.asin()),
            Func::Acos => of(num(0)?.acos()),
            Func::Atan => of(num(0)?.atan()),
            Func::Atan2 => of(num(0)?.atan2(num(1)?)),
            Func::Degrees => of(num(0)?.to_degrees()),
            Func::Radians => of(num(0)?.to_radians()),
            Func::Log => match (num(0)?, num(1)?) {
                (b, x) if b <= 0.0 || b == 1.0 || x <= 0.0 => self.fail(Fault::Logarithm),
                (b, x) => of(x.log(b)),
            },
            Func::Sign => match num(0)? {
                x if x > 0.0 => Value::Int(1),
                x if x < 0.0 => Value::Int(-1),
                _ => Value::Int(0),
            },
            Func::Trunc => whole(num(0)?.trunc()),
            Func::Rand | Func::Randf => {
                let (lo, hi) = (num(0)?, num(1)?);
                let seed = if count > 2 { num(2)?.to_bits() } else { 0 };
                let id = self.ds.features.get(self.row).map_or(self.row as u64, |f| f.id);
                let x = chance(id, seed);
                let (lo, hi) = (lo.min(hi), lo.max(hi));
                if f == Func::Randf {
                    of(lo + (hi - lo) * x)
                } else {
                    whole((lo.ceil() + (x * (hi.floor() - lo.ceil() + 1.0)).floor()).min(hi.floor()))
                }
            }
            Func::Now => Value::DateTime(here_and_now()?),
            Func::Today => Value::Date(here_and_now()?.date()),
            Func::MakeDate => {
                let (y, m, d) = (num(0)?, num(1)?, num(2)?);
                match Date::from_ymd(y as i64, m as i64, d as i64) {
                    Some(d) => Value::Date(d),
                    None => self.fail(Fault::NotADate),
                }
            }
            Func::Year => Value::Int(when(0)?.date().ymd().0),
            Func::Month => Value::Int(when(0)?.date().ymd().1),
            Func::Quarter => Value::Int((when(0)?.date().ymd().1 + 2) / 3),
            Func::Day => Value::Int(when(0)?.date().ymd().2),
            Func::Week => Value::Int(day(0)?.iso_week().week().into()),
            Func::DayOfWeek => Value::Int(day(0)?.weekday().num_days_from_sunday().into()),
            Func::DayOfYear => Value::Int(day(0)?.ordinal().into()),
            Func::Hour => Value::Int(clock(0)? / 3600),
            Func::Minute => Value::Int(clock(0)? / 60 % 60),
            Func::Second => Value::Int(clock(0)? % 60),
            Func::DaysBetween => {
                let (a, b) = (when(0)?, when(1)?);
                Value::Int(i64::from(b.date().days()) - i64::from(a.date().days()))
            }
            Func::AddDays | Func::AddMonths => {
                let plain = matches!(&*arg(0), Value::Date(_)) || when(0)?.is_date() && !matches!(&*arg(0), Value::DateTime(_));
                let (t, n) = (when(0)?, num(1)?.trunc().clamp(-1e7, 1e7) as i64);
                let to = if f == Func::AddDays {
                    Date::from_days(i64::from(t.date().days()) + n)
                } else {
                    let (y, m, d) = t.date().ymd();
                    let month = y * 12 + m - 1 + n;
                    let (y, m) = (month.div_euclid(12), month.rem_euclid(12) + 1);
                    (28..=d.max(28)).rev().chain(std::iter::once(d)).filter(|x| *x <= d).find_map(|d| Date::from_ymd(y, m, d))
                };
                match to {
                    Some(to) => moved(t, to, plain)?,
                    None => self.fail(Fault::NotADate),
                }
            }
            Func::FormatDate => {
                let khmer = count > 2 && txt(2)?.trim().eq_ignore_ascii_case("km");
                text(written(when(0)?, &txt(1)?, khmer))
            }
            Func::Title => {
                let mut start = true;
                let mut out = String::new();
                for c in txt(0)?.chars() {
                    if start {
                        out.extend(c.to_uppercase())
                    } else {
                        out.extend(c.to_lowercase())
                    }
                    start = !(c.is_alphanumeric() || c == '\'' || c == '’');
                }
                text(out)
            }
            Func::Reverse => text(txt(0)?.chars().rev().collect()),
            Func::Ltrim | Func::Rtrim => {
                let s = txt(0)?;
                let set = if count > 1 { Some(txt(1)?) } else { None };
                let cut = |c: char| set.as_ref().map_or(c.is_whitespace(), |s| s.contains(c));
                text(if f == Func::Ltrim { s.trim_start_matches(cut) } else { s.trim_end_matches(cut) }.to_string())
            }
            Func::Lpad | Func::Rpad => {
                let (s, width, fill) = (txt(0)?, num(1)?.clamp(0.0, 10_000.0) as usize, txt(2)?);
                let have = s.chars().count();
                if have >= width {
                    return Some(text(s.chars().take(width).collect()));
                }
                let pad: String = fill.chars().cycle().take(if fill.is_empty() { 0 } else { width - have }).collect();
                text(if f == Func::Lpad { format!("{pad}{s}") } else { format!("{s}{pad}") })
            }
            Func::Repeat => {
                let s = txt(0)?;
                let times = num(1)?.clamp(0.0, (MAX_TEXT / s.len().max(1) + 1) as f64) as usize;
                text(s.repeat(times))
            }
            Func::Strpos => {
                let (s, find) = (txt(0)?, txt(1)?);
                s.find(&find).map_or(Value::Int(0), |b| place(&s, b))
            }
            Func::Contains => Value::Bool(txt(0)?.contains(&txt(1)?)),
            Func::StartsWith => Value::Bool(txt(0)?.starts_with(&txt(1)?)),
            Func::EndsWith => Value::Bool(txt(0)?.ends_with(&txt(1)?)),
            Func::SplitPart => {
                let (s, between, n) = (txt(0)?, txt(1)?, num(2)?.trunc());
                if between.is_empty() {
                    return Some(if n == 1.0 || n == -1.0 { text(s) } else { Value::Text(String::new()) });
                }
                let k = (n.abs() - 1.0).clamp(0.0, 1e9) as usize;
                let part = match n {
                    0.0 => None,
                    n if n > 0.0 => s.split(between.as_str()).nth(k),
                    _ => s.rsplit(between.as_str()).nth(k),
                };
                text(part.unwrap_or_default().to_string())
            }
            Func::Wordwrap => {
                let (s, width) = (txt(0)?, num(1)?.clamp(1.0, 10_000.0) as usize);
                let mut out = String::new();
                for (i, line) in s.split('\n').enumerate() {
                    if i > 0 {
                        out.push('\n');
                    }
                    let mut used = 0;
                    for word in line.split(' ') {
                        let len = word.chars().count();
                        if used > 0 && used + 1 + len > width {
                            out.push('\n');
                            used = 0;
                        } else if used > 0 {
                            out.push(' ');
                            used += 1;
                        }
                        out.push_str(word);
                        used += len;
                    }
                }
                text(out)
            }
            Func::Format => {
                let p = txt(0)?;
                let mut out = String::new();
                let mut chars = p.chars().peekable();
                while let Some(c) = chars.next() {
                    let mut n = 0usize;
                    if c == '%' {
                        while let Some(d) = chars.peek().and_then(|d| d.to_digit(10)).filter(|_| n < 10) {
                            n = n * 10 + d as usize;
                            chars.next();
                        }
                    }
                    match n {
                        0 => out.push(c),
                        n if n < count => out.push_str(&txt(n).unwrap_or_default()),
                        n => out.push_str(&format!("%{n}")),
                    }
                    if out.len() > MAX_TEXT {
                        break;
                    }
                }
                text(out)
            }
            Func::FormatNumber => {
                let x = num(0)?;
                let places = if count > 1 { Some(num(1)?.clamp(0.0, 15.0) as usize) } else { None };
                text(match places {
                    Some(p) => grouped(x, p),
                    // As many decimals as it has.
                    None => grouped(x, x.to_string().split_once('.').map_or(0, |(_, r)| r.len()).min(15)),
                })
            }
            Func::RegexpMatch => {
                let s = txt(0)?;
                matcher(1)?.find(&s).map_or(Value::Int(0), |m| place(&s, m.start()))
            }
            Func::RegexpReplace => {
                let (s, with) = (txt(0)?, txt(2)?);
                // `$1` and `\1` are both the first group, whatever follows them.
                static GROUP: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
                let group = GROUP.get_or_init(|| regex::Regex::new(r"[$\\]([0-9]{1,2})").ok());
                let with = group.as_ref().map_or(Cow::Borrowed(with.as_str()), |g| g.replace_all(&with, "$${$1}"));
                text(matcher(1)?.replace_all(&s, with.as_ref()).into_owned())
            }
            Func::RegexpSubstr => {
                let s = txt(0)?;
                let found = matcher(1)?.captures(&s).and_then(|c| c.get(1).or_else(|| c.get(0)).map(|m| m.as_str().to_string()));
                text(found.unwrap_or_default())
            }
            Func::Levenshtein => long(letters_between(&txt(0)?, &txt(1)?)),
            Func::Char => Value::Text(char::from_u32(num(0)?.clamp(0.0, f64::from(u32::MAX)) as u32)?.to_string()),
            Func::Ascii => Value::Int(txt(0)?.chars().next().map_or(0, |c| i64::from(u32::from(c)))),
            Func::ColorHex => hex(tint(0)?),
            Func::ColorHsl => hex(from_hsl(num(0)?, num(1)? / 100.0, num(2)? / 100.0, 255.0)),
            Func::Darker | Func::Lighter => {
                let (c, percent) = (tint(0)?, num(1)?.clamp(1.0, 10_000.0) / 100.0);
                let (h, s, l) = hsl(c);
                let by = if f == Func::Darker { 1.0 / percent } else { percent };
                hex(from_hsl(h, s, l * by, c[3]))
            }
            Func::MixColors => {
                let (a, b, k) = (tint(0)?, tint(1)?, num(2)?.clamp(0.0, 1.0));
                let mut out = a;
                for (o, b) in out.iter_mut().zip(b) {
                    *o += (b - *o) * k;
                }
                hex(out)
            }
            Func::SetAlpha => {
                let [r, g, b, _] = tint(0)?;
                hex([r, g, b, num(1)?])
            }
            Func::X => real(geometry()?.label_point()?.x),
            Func::Y => real(geometry()?.label_point()?.y),
            Func::Lon | Func::Lat => {
                let at = Geometry::Point(geometry()?.label_point()?);
                let Ok(g) = self.ds.geometry_to_lonlat(&at) else { return Some(self.fail(Fault::Unmeasurable)) };
                match &*g {
                    Geometry::Point(c) => real(if f == Func::Lon { c.x } else { c.y }),
                    _ => return None,
                }
            }
            Func::XMin => real(extent()?.min_x),
            Func::XMax => real(extent()?.max_x),
            Func::YMin => real(extent()?.min_y),
            Func::YMax => real(extent()?.max_y),
            Func::StartX => real(ends()?.0.x),
            Func::StartY => real(ends()?.0.y),
            Func::EndX => real(ends()?.1.x),
            Func::EndY => real(ends()?.1.y),
            Func::Azimuth => {
                let (a, b) = ends()?;
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                if dx == 0.0 && dy == 0.0 {
                    return None;
                }
                // Longitudes are closer together away from the equator.
                let dx = if self.ds.coord_crs() == crate::raster::Crs::LonLat { dx * ((a.y + b.y) / 2.0).to_radians().cos() } else { dx };
                real(dx.atan2(dy).to_degrees().rem_euclid(360.0))
            }
            Func::NumPoints => long(geometry()?.coord_count()),
            Func::NumParts => long(match geometry()? {
                Geometry::Point(_) => 1,
                Geometry::MultiPoint(p) => p.len(),
                Geometry::Line(p) => p.len(),
                Geometry::Polygon(p) => p.len(),
            }),
            Func::NumHoles => match geometry()? {
                Geometry::Polygon(p) => long(p.iter().map(|rings| rings.len().saturating_sub(1)).sum()),
                _ => return None,
            },
            Func::GeometryKind => Value::Text(
                match geometry()? {
                    Geometry::Point(_) | Geometry::MultiPoint(_) => "Point",
                    Geometry::Line(_) => "Line",
                    Geometry::Polygon(_) => "Polygon",
                }
                .into(),
            ),
            // The rest are worked out by the evaluator itself.
            _ => return None,
        })
    }
}
