//! A metro map from words: a line of text for each line (`Name: A > B > C`), or a table with a
//! row for each stop. A station named on two lines is where they meet.

use std::collections::HashMap;

use rustgis_map::Rgba;

use super::{Metro, place};

/// Splits `Name = Second name`.
fn two(s: &str) -> (String, String) {
    let (a, b) = s.split_once('=').unwrap_or((s, ""));
    (a.trim().to_string(), b.trim().to_string())
}

fn same(s: &str) -> String {
    s.trim().to_lowercase()
}

/// The station named `name`, made if there is none.
fn called(m: &mut Metro, known: &mut HashMap<String, u32>, name: &str, name2: &str) -> Option<u32> {
    let key = same(name);
    let id = match known.get(&key) {
        Some(id) => *id,
        None => {
            let id = m.add_station(name.trim(), [0.0, 0.0])?;
            known.insert(key, id);
            id
        }
    };
    if let Some(s) = m.station_mut(id).filter(|s| s.name2.is_empty() && !name2.is_empty()) {
        s.name2 = name2.to_string();
    }
    Some(id)
}

fn finished(mut m: Metro) -> Result<Metro, String> {
    m.lines.retain(|l| !l.stops.is_empty());
    if m.lines.is_empty() {
        return Err("no line has a station: write one line of text for each, as Name: A > B > C".into());
    }
    for (i, l) in m.lines.iter_mut().enumerate() {
        l.stops.dedup();
        if l.badge.is_empty() {
            l.badge = (i + 1).to_string();
        }
    }
    place::arrange(&mut m);
    place::untangle(&mut m);
    Ok(m)
}

/// A map from text: `Name = second name #1F77B4: A = second > B > C`, one for each line, `(ring)`
/// after a name for one that goes round. A first line `Title: ...` is the title.
pub fn from_text(text: &str) -> Result<Metro, String> {
    let rows: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if rows.iter().any(|r| r.contains('\t')) {
        return from_rows(
            &text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.split('\t').map(|c| c.trim().to_string()).collect())
                .collect::<Vec<_>>(),
        );
    }
    let mut m = Metro::default();
    let mut known = HashMap::new();
    let head = |r: &str| {
        r.char_indices()
            .find(|(_, c)| matches!(c, ':' | '៖' | '：'))
            .map(|(i, c)| (r[..i].trim().to_string(), r[i + c.len_utf8()..].trim().to_string()))
    };
    if rows.iter().all(|r| head(r).is_none()) {
        // Only names: the stations of one line, or lines without names.
        let chains = rows.iter().any(|r| r.contains(['>', '→']));
        let all: Vec<String> = if chains { rows.iter().map(|r| (*r).to_string()).collect() } else { vec![rows.join(">")] };
        for stops in all {
            take(&mut m, &mut known, "", &stops);
        }
        return finished(m);
    }
    for r in rows {
        match head(r) {
            Some((name, stops)) if m.lines.is_empty() && matches!(same(&name).as_str(), "title" | "ចំណងជើង") => {
                (m.title, m.subtitle) = two(&stops);
            }
            Some((name, stops)) => take(&mut m, &mut known, &name, &stops),
            // More stations of the line before.
            None => {
                let ids: Vec<u32> = chain(r).into_iter().filter_map(|(a, b)| called(&mut m, &mut known, &a, &b)).collect();
                if let Some(l) = m.lines.last_mut() {
                    l.stops.extend(ids);
                }
            }
        }
    }
    finished(m)
}

/// The names in `A = second > B > C`.
fn chain(s: &str) -> Vec<(String, String)> {
    s.replace("->", ">").split(['>', '→']).map(two).filter(|(a, _)| !a.is_empty()).collect()
}

fn take(m: &mut Metro, known: &mut HashMap<String, u32>, name: &str, stops: &str) {
    let mut name = name.to_string();
    let ring = ["(ring)", "(loop)", "(រង្វង់)"].into_iter().any(|w| {
        let had = name.contains(w);
        name = name.replace(w, "");
        had
    });
    let color = name.find('#').and_then(|i| {
        let code: String = name[i..].chars().take(7).collect();
        let c = Rgba::from_hex(&code)?;
        name = name.replacen(&code, "", 1);
        Some(c)
    });
    let Some(i) = m.add_line("") else { return };
    let ids: Vec<u32> = chain(stops).into_iter().filter_map(|(a, b)| called(m, known, &a, &b)).collect();
    if let Some(l) = m.lines.get_mut(i) {
        (l.name, l.name2) = two(&name);
        (l.stops, l.ring) = (ids, ring);
        if let Some(c) = color {
            l.color = c;
        }
    }
}

/// The map as [`from_text`] reads it.
pub fn to_text(m: &Metro) -> String {
    let named = |a: &str, b: &str| if b.trim().is_empty() { a.trim().to_string() } else { format!("{} = {}", a.trim(), b.trim()) };
    let mut out = String::new();
    if !m.title.trim().is_empty() {
        out = format!("Title: {}\n", named(&m.title, &m.subtitle));
    }
    // In the order they are numbered, whatever order they run side by side in.
    let mut all: Vec<(usize, &super::Line)> = m.lines.iter().enumerate().collect();
    all.sort_by_key(|(i, _)| (m.badge(*i).parse::<u32>().unwrap_or(u32::MAX), *i));
    for (i, l) in all {
        let name = if l.name.trim().is_empty() { format!("Line {}", i + 1) } else { named(&l.name, &l.name2) };
        let ring = if l.ring { " (ring)" } else { "" };
        let c = l.color;
        let stops: Vec<String> =
            l.stops.iter().filter_map(|s| m.station(*s)).filter(|s| !s.name.trim().is_empty()).map(|s| named(&s.name, &s.name2)).collect();
        out.push_str(&format!("{name}{ring} #{:02X}{:02X}{:02X}: {}\n", c.r(), c.g(), c.b(), stops.join(" > ")));
    }
    out
}

/// What a heading says its column is: 0 a line, 1 a station, 2 its second name, 3 a colour.
fn column(h: &str) -> Option<usize> {
    let h = same(h);
    let has = |all: &[&str]| all.iter().any(|w| h == *w);
    if has(&["line", "route", "line name", "phase", "course", "track", "ខ្សែ", "ខ្សែរថយន្ត", "វគ្គ", "មុខវិជ្ជា", "ដំណាក់"])
    {
        Some(0)
    } else if has(&["station", "stop", "station name", "name", "step", "task", "topic", "ស្ថានីយ", "ស្ថានីយ៍", "ចំណត", "ឈ្មោះ", "ជំហាន", "ប្រធានបទ"])
    {
        Some(1)
    } else if has(&["name 2", "second name", "name2", "english", "note", "ឈ្មោះទី២", "អង់គ្លេស", "ចំណាំ"])
    {
        Some(2)
    } else if has(&["color", "colour", "ពណ៌"]) {
        Some(3)
    } else {
        None
    }
}

/// A map from a table: a row for each stop, with its line and its station, and a second name and
/// a colour where there are. Without headings that say which, in that order. A line's name left
/// empty is the one above.
pub fn from_rows(rows: &[Vec<String>]) -> Result<Metro, String> {
    let heads: Vec<Option<usize>> = rows.first().into_iter().flatten().map(|h| column(h)).collect();
    let headed = heads.contains(&Some(1));
    let find = |what: usize| if headed { heads.iter().position(|h| *h == Some(what)) } else { Some(what) };
    let at = [find(0), find(1), find(2), find(3)];
    let cell = |r: &Vec<String>, what: usize| {
        at.get(what).copied().flatten().and_then(|c| r.get(c)).map(|s| s.trim().to_string()).unwrap_or_default()
    };
    let mut m = Metro::default();
    let mut known = HashMap::new();
    let mut lines: HashMap<String, usize> = HashMap::new();
    let mut now: Option<usize> = None;
    for r in rows.iter().skip(usize::from(headed)) {
        let (line, station) = (cell(r, 0), cell(r, 1));
        if !line.is_empty() || now.is_none() {
            let key = same(&line);
            now = lines.get(&key).copied().or_else(|| {
                let i = m.add_line("")?;
                if let Some(l) = m.lines.get_mut(i) {
                    (l.name, l.name2) = two(&line);
                }
                lines.insert(key, i);
                Some(i)
            });
        }
        let Some(i) = now else { continue };
        if let (Some(c), Some(l)) = (Rgba::from_hex(&cell(r, 3)), m.lines.get_mut(i)) {
            l.color = c;
        }
        let (a, b) = two(&station);
        if a.is_empty() {
            continue;
        }
        let b = if b.is_empty() { cell(r, 2) } else { b };
        if let (Some(id), Some(l)) = (called(&mut m, &mut known, &a, &b), m.lines.get_mut(i)) {
            l.stops.push(id);
        }
    }
    finished(m)
}

/// The map as a table, with headings [`from_rows`] reads.
pub fn to_rows(m: &Metro) -> Vec<Vec<String>> {
    let mut out = vec![["Line", "Station", "Second name", "Colour"].map(str::to_string).to_vec()];
    for l in &m.lines {
        let line = if l.name2.trim().is_empty() { l.name.clone() } else { format!("{} = {}", l.name, l.name2) };
        let c = l.color;
        for s in l.stops.iter().filter_map(|s| m.station(*s)).filter(|s| !s.name.trim().is_empty()) {
            out.push(vec![line.clone(), s.name.clone(), s.name2.clone(), format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())]);
        }
    }
    out
}

/// `new`'s lines and stations with `old`'s looks, ground and places, for a list that was edited:
/// a station named as before stays, a new one goes between those beside it.
pub fn follow(old: &Metro, new: Metro) -> Metro {
    let was: HashMap<String, &super::Station> = old.stations.iter().map(|s| (same(&s.name), s)).collect();
    let kept = new.stations.iter().filter(|s| was.contains_key(&same(&s.name))).count();
    let mut m = Metro { stations: new.stations, lines: new.lines, title: new.title, subtitle: new.subtitle, ..old.clone() };
    // Mostly another map: its places are its own.
    if kept * 2 < m.stations.len() {
        m.key_at = None;
        return m;
    }
    let mut at: HashMap<u32, [f64; 2]> = HashMap::new();
    for s in &mut m.stations {
        if let Some(o) = was.get(&same(&s.name)) {
            (s.side, s.mark) = (o.side, o.mark);
            at.insert(s.id, o.at);
        }
    }
    for l in &m.lines {
        let have: Vec<usize> = (0..l.stops.len()).filter(|k| l.stops.get(*k).is_some_and(|s| at.contains_key(s))).collect();
        let place = |k: usize| l.stops.get(k).and_then(|s| at.get(s)).copied();
        let mut new = Vec::new();
        for (k, s) in l.stops.iter().enumerate().filter(|(_, s)| !at.contains_key(s)) {
            let before = have.iter().rev().find(|h| **h < k).copied();
            let after = have.iter().find(|h| **h > k).copied();
            let p = match (before, after) {
                (Some(a), Some(b)) => place(a).zip(place(b)).map(|(p, q)| {
                    let t = (k - a) as f64 / (b - a) as f64;
                    [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
                }),
                (Some(a), None) => place(a).map(|p| [p[0] + 2.0 * (k - a) as f64, p[1]]),
                (None, Some(b)) => place(b).map(|p| [p[0] - 2.0 * (b - k) as f64, p[1]]),
                (None, None) => None,
            };
            if let Some(p) = p {
                new.push((*s, p));
            }
        }
        at.extend(new);
    }
    let low = at.values().map(|p| p[1]).fold(f64::MIN, f64::max);
    let mut loose = 0.0;
    for s in &mut m.stations {
        s.at = at.get(&s.id).copied().unwrap_or_else(|| {
            loose += 2.0;
            [loose, low + 2.0]
        });
    }
    // Lines keep their badges and strokes.
    for l in &mut m.lines {
        if let Some(o) = old.lines.iter().find(|o| same(&o.name) == same(&l.name)) {
            (l.badge, l.stroke) = (o.badge.clone(), o.stroke);
        }
    }
    m
}

/// The four courses of the Khmer textbook series in cartography, GIS and remote sensing.
const COURSES: &str = "\
Title: ផ្លូវសិក្សា GIS និងការយកព័ត៌មានពីចម្ងាយ = A learning path through GIS and remote sensing
ផែនទីវិទ្យា = Cartography #1F77B4: ផែនទី = Maps > កូអរដោនេ = Coordinates > ចំណោល = Projections > មាត្រដ្ឋាន = Scale > ទីសណ្ឋាន = Terrain > និមិត្តសញ្ញា = Symbols > ពណ៌ = Colour > ផែនទីប្រធានបទ = Thematic maps > ប្លង់ផែនទី = Map layout
មូលដ្ឋាន GIS = GIS fundamentals #2C9C5E: វ៉ិចទ័រ = Vector data > រ៉ាស្ទ័រ = Raster data > មូលទិន្នន័យ = Databases > កែតម្រូវធរណីមាត្រ = Georeferencing > បាហ្វ័រ = Buffers > ត្រួតស្រទាប់ = Overlay > ទីសណ្ឋាន = Terrain > ពហុលក្ខខណ្ឌ = Multi-criteria
ការយកព័ត៌មានពីចម្ងាយ = Remote sensing #E05A2B: រលក = Waves > ឧបករណ៍ចាប់សញ្ញា = Sensors > គុណភាពបង្ហាញ = Resolution > កែតម្រូវធរណីមាត្រ = Georeferencing > សន្ទស្សន៍ = Indices > ចាត់ថ្នាក់ = Classification > ភាពត្រឹមត្រូវ = Accuracy > រ៉ាដា = Radar
អនុវត្តន៍ = Applied GIS and RS #8E5BB5: Earth Engine > បណ្តុំរូបភាព = Composites > ចាត់ថ្នាក់ = Classification > រ៉ាដា = Radar > គ្រោះរាំងស្ងួត = Drought > ព្រៃឈើ = Forests > ស្រែ = Rice > ទីក្រុង = Cities > ពហុលក្ខខណ្ឌ = Multi-criteria > ផែនទីវេប = Web maps
";
const MAPPING: &str = "\
Title: How a land cover map is made
Images #1F77B4: Choose the dates > Download > Remove clouds > Composite > Classify > Check accuracy > Final map
Field #2C9C5E: Plan the visit > Sample points > Photos and notes > Training samples > Classify
Boundaries #E05A2B: Official limits > Study area > Composite
Reference #8E5BB5: Random points > Interpret by eye > Check accuracy
Report #E3A51A: Question > Method > Check accuracy > Final map > Tables > Hand over
";
const TIMELINE: &str = "\
Title: A project in twelve months
Plan #1F77B4: Start > Objectives > Budget > Approval > First results > Final report
Data #2C9C5E: Existing maps > Approval > Field work > Cleaning > First results
Training #E05A2B: Needs > Field work > Workshop > Final report
";

/// Ready maps to start from: their names and texts.
pub const SAMPLES: [(&str, &str); 3] =
    [("GIS Learning Path", COURSES), ("Making a Land Cover Map", MAPPING), ("Project Timeline", TIMELINE)];

/// The ready map at `i`, set out to be read as an infographic.
pub fn sample(i: usize) -> Option<Metro> {
    let (name, text) = SAMPLES.get(i)?;
    let mut m = from_text(text).ok()?;
    (m.name, m.ends, m.key) = ((*name).to_string(), true, false);
    Some(m)
}
