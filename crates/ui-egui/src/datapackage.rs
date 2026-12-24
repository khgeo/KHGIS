//! The data package: a project's data as a repository (Zenodo, Dataverse, Figshare) takes it, in
//! one zip. The layers go as GeoJSON (points as CSV too), rasters as GeoTIFF, tables and sheets as
//! CSV; with them a README, a dictionary of every column, the licence, how it is cited, how the
//! results were made, and the records repositories read (`CITATION.cff`, `.zenodo.json`,
//! `datapackage.json`). Columns that may name people are pointed out; a column or a file is left
//! out with a tick, and points can be moved to a coarser grid.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::rc::Rc;

use egui::{RichText, Ui, vec2};
use rustgis_engine::data::{Dataset, FieldType, Geometry, Value as Cell};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::projecthub::About;
use crate::theme::Tokens;

/// The most bytes of data packed.
const MOST: usize = 400 << 20;
/// The most values of a column looked at for how many different ones it has.
const LOOKED: usize = 50_000;

/// What is chosen for the package, kept with the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    /// Things and columns left out, by their keys.
    pub out: BTreeSet<String>,
    /// What columns hold and their units, by their keys.
    pub said: BTreeMap<String, (String, String)>,
    /// The decimals of a degree points are given to; 0: as they are.
    pub places: u8,
    /// The document goes with it, as PDF.
    pub paper: bool,
}

/// A column of a table or a band of a raster.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Column {
    pub name: String,
    pub kind: &'static str,
    /// What it is called where that differs from its name.
    pub alias: String,
    pub missing: usize,
    pub least: String,
    pub greatest: String,
    /// Its values, of a column of few.
    pub values: Vec<String>,
    /// It may say who somebody is.
    pub personal: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Source {
    Layer(usize, usize),
    Raster(usize, usize),
    Table(usize),
    Sheet(String),
}

/// Something that can be packed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Thing {
    pub key: String,
    /// Its file, without the ending.
    pub file: String,
    pub name: String,
    pub rows: usize,
    pub columns: Vec<Column>,
    pub points: bool,
    source: Source,
}

impl Thing {
    fn files(&self) -> Vec<String> {
        let endings: &[&str] = match self.source {
            Source::Layer(..) if self.points => &["geojson", "csv"],
            Source::Layer(..) => &["geojson"],
            Source::Raster(..) => &["tif"],
            _ => &["csv"],
        };
        endings.iter().map(|e| format!("data/{}.{e}", self.file)).collect()
    }
}

pub(crate) fn column_key(thing: &str, column: &str) -> String {
    format!("{thing}\u{1f}{column}")
}

/// What can be packed, read once for each state of the project, and what can't, with why.
#[derive(Default)]
pub(crate) struct Kept {
    at: String,
    all: Rc<Vec<Thing>>,
}

/// Whether a column's name says it holds who somebody is, or where they are reached.
fn personal(name: &str, people: bool) -> bool {
    let low = name.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| low.contains(w));
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
    has(&["phone", "telephone", "email", "e-mail", "passport", "respondent", "surname", "fullname", "full_name", "first_name", "last_name"])
        || has(&["national_id", "id_card", "birth", "signature", "ឈ្មោះអ្នក", "ទូរស័ព្ទ", "អត្តសញ្ញាណ", "ថ្ងៃខែឆ្នាំកំណើត", "អាសយដ្ឋាន"])
        || words.iter().any(|w| matches!(*w, "tel" | "mobile" | "dob" | "address" | "gps" | "photo"))
        || people && (low == "name" || low == "ឈ្មោះ" || low == "lat" || low == "lon" || low == "latitude" || low == "longitude")
}

fn columns(ds: &Dataset, people: bool) -> Vec<Column> {
    let one = |i: usize| {
        let f = ds.fields.get(i)?;
        let numeric = f.ty.is_numeric();
        let mut missing = 0;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut first, mut last) = (None::<String>, None::<String>);
        for (k, v) in ds.features.column(i).enumerate() {
            let text = if v.is_null() { String::new() } else { v.to_string() };
            if text.trim().is_empty() {
                missing += 1;
                continue;
            }
            if let Some(n) = v.as_f64().filter(|n| numeric && n.is_finite()) {
                (lo, hi) = (lo.min(n), hi.max(n));
            } else if matches!(f.ty, FieldType::Date | FieldType::DateTime) {
                // (Dates written year first are in order as text.)
                first = Some(first.map_or_else(|| text.clone(), |t| t.min(text.clone())));
                last = Some(last.map_or_else(|| text.clone(), |t| t.max(text.clone())));
            }
            if k < LOOKED && seen.len() <= 12 {
                seen.insert(text);
            }
        }
        let number = |n: f64| if n.is_finite() { format!("{}", (n * 1e6).round() / 1e6) } else { String::new() };
        let few = seen.len() <= 12 && !numeric && !matches!(f.ty, FieldType::Date | FieldType::DateTime);
        Some(Column {
            name: f.name.clone(),
            kind: match f.ty {
                FieldType::Integer => "integer",
                FieldType::Double => "number",
                FieldType::Text => "text",
                FieldType::Boolean => "yes or no",
                FieldType::Date => "date",
                FieldType::DateTime => "date and time",
            },
            alias: f.alias.clone().filter(|a| *a != f.name).unwrap_or_default(),
            missing,
            least: if numeric { number(lo) } else { first.unwrap_or_default() },
            greatest: if numeric { number(hi) } else { last.unwrap_or_default() },
            values: if few { seen.into_iter().collect() } else { Vec::new() },
            personal: personal(&f.name, people),
        })
    };
    (0..ds.fields.len()).filter_map(one).collect()
}

/// A name a file can have on any computer.
fn file_name(name: &str, used: &mut BTreeSet<String>) -> String {
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' }).take(60).collect();
    // (A Khmer vowel or subscript isn't alphanumeric to every reader: its signs stay.)
    let clean: String = if name.chars().any(|c| ('\u{1780}'..='\u{17FF}').contains(&c)) {
        name.trim().chars().map(|c| if c.is_whitespace() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).take(60).collect()
    } else {
        clean
    };
    let base = if clean.trim_matches('_').is_empty() { "data".to_string() } else { clean };
    let mut out = base.clone();
    let mut n = 1;
    while !used.insert(out.to_lowercase()) {
        n += 1;
        out = format!("{base}_{n}");
    }
    out
}

/// The sheet `name` as rows.
fn sheet(app: &mut RustGisApp, name: &str) -> rustgis_engine::cmd::fromtable::Rows {
    crate::tablemap::rows(app, &crate::tablemap::From::Sheet(name.to_string()))
}

/// All that can be packed.
pub(crate) fn things(app: &mut RustGisApp) -> Rc<Vec<Thing>> {
    let at = format!("{}#{}#{}", app.session.revision, app.session.project.active_map, app.ui.sheet.book.generation);
    if app.ui.hub.packed.at == at {
        return app.ui.hub.packed.all.clone();
    }
    let mut used = BTreeSet::new();
    let mut out: Vec<Thing> = Vec::new();
    for (m, map) in app.session.project.maps.iter().enumerate() {
        for (i, l) in map.layers.iter().enumerate().filter(|(_, l)| !l.graphics) {
            let key = if m == 0 { format!("layer:{}", l.name) } else { format!("layer:{}:{}", map.name, l.name) };
            if let Some(r) = l.raster.as_ref() {
                let Some(d) = r.data.as_ref().filter(|_| !r.in_place) else { continue };
                let band = |(k, b): (usize, &rustgis_engine::data::raster::Band)| Column {
                    name: if b.name.is_empty() { format!("Band {}", k + 1) } else { b.name.clone() },
                    kind: "band",
                    least: format!("{}", b.stats.min),
                    greatest: format!("{}", b.stats.max),
                    values: b.classes.iter().enumerate().filter(|c| !c.1.is_empty()).map(|(v, n)| format!("{v} = {n}")).collect(),
                    ..Column::default()
                };
                let columns = d.bands.iter().enumerate().map(band).collect();
                let file = file_name(&l.name, &mut used);
                out.push(Thing { key, file, name: l.name.clone(), rows: 0, columns, points: false, source: Source::Raster(m, i) });
            } else if !l.is_raster() && !l.is_streamed() && !l.dataset.features.is_empty() {
                let points = l.dataset.features.rows().take(200).all(|r| matches!(r.geometry(), None | Some(Geometry::Point(_))));
                out.push(Thing {
                    key,
                    file: file_name(&l.name, &mut used),
                    name: l.name.clone(),
                    rows: l.dataset.features.len(),
                    columns: columns(&l.dataset, points),
                    points,
                    source: Source::Layer(m, i),
                });
            }
        }
    }
    for (i, t) in app.session.project.tables.iter().enumerate().filter(|(_, t)| !t.features.is_empty()) {
        out.push(Thing {
            key: format!("table:{}", t.name),
            file: file_name(&t.name, &mut used),
            name: t.name.clone(),
            rows: t.features.len(),
            columns: columns(&t.dataset, true),
            points: false,
            source: Source::Table(i),
        });
    }
    let sheets: Vec<String> = app.ui.sheet.book.sheets.iter().filter(|s| !s.cells.is_empty()).map(|s| s.name.clone()).collect();
    for name in sheets {
        let r = sheet(app, &name);
        let Ok(ds) = rustgis_engine::cmd::chart::table_data(&json!({"name": name, "heads": r.heads, "rows": r.rows})) else { continue };
        out.push(Thing {
            key: format!("sheet:{name}"),
            file: file_name(&name, &mut used),
            name: name.clone(),
            rows: r.rows.len(),
            columns: columns(&ds, true),
            points: false,
            source: Source::Sheet(name),
        });
    }
    let all = Rc::new(out);
    app.ui.hub.packed = Kept { at, all: all.clone() };
    all
}

/// Of the columns packed, how many aren't described, and those that may name people.
pub(crate) fn left(pack: &Pack, all: &[Thing]) -> (usize, usize, Vec<String>) {
    let (mut n, mut bare, mut people) = (0, 0, Vec::new());
    for t in all.iter().filter(|t| !pack.out.contains(&t.key)) {
        for c in &t.columns {
            let key = column_key(&t.key, &c.name);
            if pack.out.contains(&key) {
                continue;
            }
            n += 1;
            bare += usize::from(c.alias.is_empty() && pack.said.get(&key).is_none_or(|s| s.0.trim().is_empty()));
            if c.personal {
                people.push(format!("{}: {}", t.name, c.name));
            }
        }
    }
    (n, bare, people)
}

// ------------------------------------------------------------------------------ who and how

/// A person as a citation has them: the family name, and the given ones.
pub(crate) fn people(authors: &str) -> Vec<(String, String)> {
    // A paper's line of authors has marks to where each is from, written on lines below it.
    let from = |l: &str| {
        let low = l.trim().to_lowercase();
        low.starts_with('^')
            || low.starts_with(|c: char| c.is_ascii_digit())
            || ["universit", "department", "ministry", "institut", "faculty", "@", "សាកលវិទ្យាល័យ", "ក្រសួង"].iter().any(|w| low.contains(w))
    };
    let mut text = String::new();
    for l in authors.lines().filter(|l| !l.trim().is_empty() && !from(l)) {
        let mut marked = false;
        for c in l.chars() {
            match c {
                '^' => marked = !marked,
                '*' | '_' | '~' => {}
                _ if marked => {}
                c => text.push(c),
            }
        }
        text.push(';');
    }
    let text = text.replace(" and ", ";").replace(" & ", ";").replace(" និង ", ";");
    let mut list: Vec<String> = Vec::new();
    for part in text.split(';') {
        let part = part.trim().trim_matches(',').trim();
        // `Sarath, Yam` is one; `Yam Sarath, Sok Dara` are two.
        let words = |t: &str| t.split_whitespace().count();
        if part.split(',').count() == 2 && part.split(',').any(|p| words(p) == 1) {
            list.push(part.to_string());
        } else {
            list.extend(part.split(',').map(|p| p.trim().to_string()));
        }
    }
    list.retain(|p| !p.is_empty());
    list.into_iter()
        .map(|p| {
            if let Some((family, given)) = p.split_once(',') {
                return (family.trim().to_string(), given.trim().to_string());
            }
            let words: Vec<&str> = p.split_whitespace().collect();
            // A family name written in capitals, wherever it stands; else the last word.
            let loud =
                |w: &str| w.chars().count() > 1 && w.chars().any(char::is_alphabetic) && w.to_uppercase() == *w && w.to_lowercase() != *w;
            let at = words.iter().position(|w| loud(w)).unwrap_or(words.len() - 1);
            let given: Vec<&str> = words.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, w)| *w).collect();
            (words[at].to_string(), given.join(" "))
        })
        .collect()
}

/// A licence's SPDX name and address, of one known.
fn licence(text: &str) -> Option<(&'static str, &'static str)> {
    let t: String = text.to_uppercase().replace(['-', '_'], " ");
    let cc = t.contains("CC") || t.contains("CREATIVE COMMONS") || t.contains("ATTRIBUTION");
    if t.contains("CC0") || t.contains("PUBLIC DOMAIN") {
        return Some(("CC0-1.0", "https://creativecommons.org/publicdomain/zero/1.0/"));
    }
    if t.contains("ODBL") || t.contains("OPEN DATABASE") {
        return Some(("ODbL-1.0", "https://opendatacommons.org/licenses/odbl/1-0/"));
    }
    if !cc {
        return None;
    }
    let (nc, nd, sa) = (t.contains("NC") || t.contains("NONCOMMERCIAL"), t.contains(" ND"), t.contains(" SA") || t.contains("SHAREALIKE"));
    Some(match (nc, nd, sa) {
        (true, true, _) => ("CC-BY-NC-ND-4.0", "https://creativecommons.org/licenses/by-nc-nd/4.0/"),
        (true, _, true) => ("CC-BY-NC-SA-4.0", "https://creativecommons.org/licenses/by-nc-sa/4.0/"),
        (true, ..) => ("CC-BY-NC-4.0", "https://creativecommons.org/licenses/by-nc/4.0/"),
        (_, true, _) => ("CC-BY-ND-4.0", "https://creativecommons.org/licenses/by-nd/4.0/"),
        (_, _, true) => ("CC-BY-SA-4.0", "https://creativecommons.org/licenses/by-sa/4.0/"),
        _ => ("CC-BY-4.0", "https://creativecommons.org/licenses/by/4.0/"),
    })
}

fn title(a: &About, project: &str) -> String {
    if a.title.trim().is_empty() { project.to_string() } else { a.title.trim().replace('\n', " ") }
}

/// How the package is cited, as DataCite has it.
fn cited(a: &About, project: &str, day: &str) -> String {
    let who: Vec<String> = people(&a.authors)
        .iter()
        .map(|(f, g)| {
            let first: Vec<String> = g.split_whitespace().filter_map(|w| w.chars().next()).map(|c| format!("{c}.")).collect();
            if first.is_empty() { f.clone() } else { format!("{f}, {}", first.join(" ")) }
        })
        .collect();
    let who = match who.as_slice() {
        [] => String::new(),
        [one] => format!("{one} "),
        [all @ .., last] => format!("{}, & {last} ", all.join(", ")),
    };
    let version = if a.version.trim().is_empty() { "1.0" } else { a.version.trim() };
    let doi = a.doi.trim().trim_start_matches("https://doi.org/");
    let end = if doi.is_empty() { String::new() } else { format!(" https://doi.org/{doi}") };
    format!("{who}({}). {} (Version {version}) [Data set].{end}", day.get(..4).unwrap_or(day), title(a, project))
}

/// A YAML text: JSON's quoted text is one.
fn quoted(t: &str) -> String {
    Value::String(t.trim().replace('\n', " ")).to_string()
}

fn keywords(a: &About) -> Vec<String> {
    a.keywords.split([',', ';', '\n']).map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect()
}

fn citation_file(a: &About, project: &str, day: &str) -> String {
    let mut out = String::from("cff-version: 1.2.0\nmessage: \"If you use these data, please cite them as below.\"\ntype: dataset\n");
    let _ = writeln!(out, "title: {}", quoted(&title(a, project)));
    let _ = writeln!(out, "version: {}", quoted(if a.version.trim().is_empty() { "1.0" } else { &a.version }));
    let _ = writeln!(out, "date-released: {day}");
    out.push_str("authors:\n");
    let who = people(&a.authors);
    if who.is_empty() {
        out.push_str("  - name: \"\"\n");
    }
    for (family, given) in who {
        let _ = writeln!(out, "  - family-names: {}", quoted(&family));
        if !given.is_empty() {
            let _ = writeln!(out, "    given-names: {}", quoted(&given));
        }
    }
    if !a.summary.trim().is_empty() {
        let _ = writeln!(out, "abstract: {}", quoted(&a.summary));
    }
    let words = keywords(a);
    if !words.is_empty() {
        out.push_str("keywords:\n");
        words.iter().for_each(|k| {
            let _ = writeln!(out, "  - {}", quoted(k));
        });
    }
    if let Some((id, _)) = licence(&a.licence) {
        let _ = writeln!(out, "license: {id}");
    }
    let doi = a.doi.trim().trim_start_matches("https://doi.org/");
    if !doi.is_empty() {
        let _ = writeln!(out, "doi: {}", quoted(doi));
    }
    out
}

fn zenodo_file(a: &About, project: &str) -> Value {
    let who: Vec<Value> =
        people(&a.authors).iter().map(|(f, g)| json!({"name": if g.is_empty() { f.clone() } else { format!("{f}, {g}") }})).collect();
    let safe = a.summary.trim().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut v = json!({
        "title": title(a, project), "upload_type": "dataset", "description": format!("<p>{}</p>", safe.replace('\n', "<br>")),
        "creators": who, "access_right": "open", "version": if a.version.trim().is_empty() { "1.0" } else { a.version.trim() },
    });
    let words = keywords(a);
    if !words.is_empty() {
        v["keywords"] = json!(words);
    }
    if let Some((id, _)) = licence(&a.licence) {
        v["license"] = json!(id.to_lowercase());
    }
    v
}

/// What the columns of a point's place hold.
const PLACE: [&str; 2] = ["Longitude (WGS 84)", "Latitude (WGS 84)"];

/// The dictionary: a row for each column of each file.
fn dictionary(pack: &Pack, all: &[&Thing], places: &BTreeMap<String, [String; 2]>) -> Vec<Vec<String>> {
    let heads = ["file", "column", "type", "unit", "description", "rows", "missing", "minimum", "maximum", "values"];
    let mut out = vec![heads.map(str::to_string).to_vec()];
    for t in all {
        for (name, said) in places.get(&t.key).into_iter().flatten().zip(PLACE) {
            let file = format!("data/{}.csv", t.file);
            let blank = String::new;
            out.push(vec![
                file,
                name.clone(),
                "number".into(),
                "degrees".into(),
                said.into(),
                t.rows.to_string(),
                blank(),
                blank(),
                blank(),
                blank(),
            ]);
        }
        for c in &t.columns {
            let key = column_key(&t.key, &c.name);
            if pack.out.contains(&key) {
                continue;
            }
            let (said, unit) = pack.said.get(&key).cloned().unwrap_or_default();
            let said = if said.trim().is_empty() { c.alias.clone() } else { said.trim().to_string() };
            let count = |n: usize| if t.rows == 0 { String::new() } else { n.to_string() };
            // (Who somebody is isn't told in the dictionary either.)
            let values = if c.personal { String::new() } else { c.values.join("; ") };
            let file = t.files().join(", ");
            out.push(vec![
                file,
                c.name.clone(),
                c.kind.into(),
                unit,
                said,
                count(t.rows),
                count(c.missing),
                c.least.clone(),
                c.greatest.clone(),
                values,
            ]);
        }
    }
    out
}

/// The record frictionless readers take.
fn descriptor(a: &About, project: &str, pack: &Pack, all: &[&Thing], places: &BTreeMap<String, [String; 2]>) -> Value {
    let mut resources = Vec::new();
    for t in all {
        for f in t.files() {
            let ending = f.rsplit('.').next().unwrap_or("").to_string();
            let mut r = json!({"name": format!("{}-{ending}", t.file.to_lowercase()), "title": t.name, "path": f, "format": ending});
            if ending == "csv" {
                (r["profile"], r["encoding"]) = (json!("tabular-data-resource"), json!("utf-8"));
            }
            if ending != "tif" {
                // A CSV of points starts with where they are.
                let place = places.get(&t.key).filter(|_| ending == "csv").into_iter().flatten().zip(PLACE);
                let place = place.map(|(name, said)| json!({"name": name, "type": "number", "description": said}));
                let fields: Vec<Value> = t
                    .columns
                    .iter()
                    .filter(|c| !pack.out.contains(&column_key(&t.key, &c.name)))
                    .map(|c| {
                        let said = pack.said.get(&column_key(&t.key, &c.name)).map_or(c.alias.as_str(), |s| s.0.as_str());
                        // A sheet's column of numbers can hold a note; its dates are as they were typed.
                        let sure = !matches!(t.source, Source::Sheet(_));
                        let ty = match c.kind {
                            "integer" if sure => "integer",
                            "number" if sure => "number",
                            "yes or no" if sure => "boolean",
                            "date" if sure => "date",
                            _ => "any",
                        };
                        json!({"name": c.name, "type": ty, "description": said})
                    })
                    .collect();
                r["schema"] = json!({"fields": place.chain(fields).collect::<Vec<_>>()});
            }
            resources.push(r);
        }
    }
    let mut name: String = title(a, project).to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    while name.contains("--") {
        name = name.replace("--", "-");
    }
    let name = name.trim_matches('-');
    let mut v = json!({
        "name": if name.is_empty() { "data-package" } else { name }, "title": title(a, project), "description": a.summary.trim(),
        "version": if a.version.trim().is_empty() { "1.0" } else { a.version.trim() }, "keywords": keywords(a),
        "contributors": people(&a.authors).iter().map(|(f, g)| json!({"title": format!("{g} {f}").trim(), "role": "author"})).collect::<Vec<_>>(),
        "resources": resources,
    });
    if let Some((id, url)) = licence(&a.licence) {
        v["licenses"] = json!([{"name": id, "path": url}]);
    }
    v
}

/// The file people read first.
fn readme(
    app: &RustGisApp,
    day: &str,
    all: &[&Thing],
    places: &BTreeMap<String, [String; 2]>,
    others: &[(String, String)],
    out: &[String],
) -> String {
    let (a, pack) = (&app.ui.hub.about, &app.ui.hub.pack);
    let project = &app.session.project.name;
    let mut t = format!("# {}\n\n", title(a, project));
    let mut line = |name: &str, v: &str| {
        if !v.trim().is_empty() {
            let _ = writeln!(t, "- **{name}:** {}", v.trim().replace('\n', "; "));
        }
    };
    line("Authors", &people(&a.authors).iter().map(|(f, g)| format!("{g} {f}").trim().to_string()).collect::<Vec<_>>().join(", "));
    line("Contact", &a.contact);
    line("Date", day);
    line("Version", if a.version.trim().is_empty() { "1.0" } else { &a.version });
    line("Licence", &licence(&a.licence).map_or_else(|| a.licence.clone(), |(id, url)| format!("{id} ({url})")));
    line("DOI", &a.doi);
    line("Keywords", &a.keywords);
    if !a.summary.trim().is_empty() {
        let _ = write!(t, "\n## Summary\n\n{}\n", a.summary.trim());
    }
    let _ = write!(t, "\n## How to cite\n\n{}\n", cited(a, project, day));
    t.push_str("\n## Files\n\n| File | What it is | Rows |\n|---|---|---|\n");
    let cell = |s: &str| s.replace('|', "\\|").replace('\n', " ");
    for x in all {
        for f in x.files() {
            let rows = if x.rows == 0 { String::new() } else { x.rows.to_string() };
            let _ = writeln!(t, "| `{f}` | {} | {rows} |", cell(&x.name));
        }
    }
    for (f, what) in others {
        let _ = writeln!(t, "| `{f}` | {} | |", cell(what));
    }
    t.push_str(
        "\nGeoJSON files are in longitude and latitude (WGS 84, EPSG:4326); GeoTIFF files carry their own coordinate system. CSV files are UTF-8 with a heading row, commas between the columns, and an empty cell where a value is missing.\n",
    );
    if pack.places > 0 {
        let near = if pack.places == 1 {
            "11 km"
        } else if pack.places == 2 {
            "1 km"
        } else {
            "100 m"
        };
        let _ = write!(
            t,
            "\nPoints are rounded to {} decimals of a degree (about {near}), so that a household is harder to find by them.\n",
            pack.places
        );
    }
    if !a.sources.trim().is_empty() {
        let _ = write!(t, "\n## Where the data are from\n\n{}\n", a.sources.trim());
    }
    t.push_str("\n## Columns\n");
    let rows = dictionary(pack, all, places);
    let mut file = "";
    for r in rows.iter().skip(1) {
        if r[0] != file {
            file = &r[0];
            let _ = write!(t, "\n### {}\n\n| Column | Type | Unit | Description | Missing |\n|---|---|---|---|---|\n", cell(file));
        }
        let _ = writeln!(t, "| {} | {} | {} | {} | {} |", cell(&r[1]), r[2], cell(&r[3]), cell(&r[4]), r[6]);
    }
    let record = crate::projecthub::record(app);
    if !record.is_empty() {
        let _ =
            write!(t, "\n## How the results were made\n\nThese steps were run in KHGIS {}, in this order.\n\n", env!("CARGO_PKG_VERSION"));
        for (i, r) in record.iter().enumerate() {
            let _ = writeln!(t, "{}. {}", i + 1, r.replace('\n', " "));
        }
    }
    if !out.is_empty() {
        t.push_str("\n## Not in the package\n\n");
        for o in out {
            let _ = writeln!(t, "- {o}");
        }
    }
    t
}

// --------------------------------------------------------------------------------- the files

/// `ds` in longitude and latitude, without the columns left out and with its points rounded.
fn trimmed(ds: &Dataset, key: &str, pack: &Pack) -> Result<Dataset, String> {
    let own = ds.in_lonlat()?;
    let kept: Vec<usize> =
        (0..own.fields.len()).filter(|i| own.fields.get(*i).is_some_and(|f| !pack.out.contains(&column_key(key, &f.name)))).collect();
    let mut out = Dataset::new(own.name.clone(), own.geometry_type, kept.iter().filter_map(|i| own.fields.get(*i).cloned()).collect());
    let k = 10f64.powi(i32::from(pack.places));
    let near = |c: &rustgis_engine::geom::Coord| {
        if pack.places == 0 { *c } else { rustgis_engine::geom::Coord::new((c.x * k).round() / k, (c.y * k).round() / k) }
    };
    for r in 0..own.features.len() {
        let g = own.features.geometry(r).map(|g| match g {
            Geometry::Point(c) => Geometry::Point(near(c)),
            Geometry::MultiPoint(v) => Geometry::MultiPoint(v.iter().map(near).collect()),
            g => g.clone(),
        });
        let attrs: Vec<Cell> = kept.iter().map(|i| own.features.value(r, *i).clone()).collect();
        out.push_next(g, attrs);
    }
    Ok(out)
}

/// The package's files: their names and bytes. What couldn't go in is said in its README.
pub(crate) fn files(app: &mut RustGisApp) -> Result<Vec<(String, Vec<u8>)>, String> {
    let all = things(app);
    let pack = app.ui.hub.pack.clone();
    let day = crate::document::today();
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    let mut packed: Vec<&Thing> = Vec::new();
    let mut places: BTreeMap<String, [String; 2]> = BTreeMap::new();
    let mut size = 0usize;
    for t in all.iter() {
        if pack.out.contains(&t.key) {
            left_out.push(format!("{}: left out by the authors", t.name));
            continue;
        }
        let names = t.files();
        let made: Result<Vec<Vec<u8>>, String> = match &t.source {
            Source::Layer(m, i) => {
                let Some(l) = app.session.project.maps.get(*m).and_then(|m| m.layers.get(*i)) else { continue };
                trimmed(&l.dataset, &t.key, &pack).and_then(|ds| {
                    let mut text = Vec::new();
                    rustgis_engine::data::io::write_geojson_in_lonlat(&ds, &mut text).map_err(|e| e.to_string())?;
                    let mut v = vec![text];
                    if t.points {
                        let csv = rustgis_engine::data::io::to_csv(&ds).map_err(|e| e.to_string())?;
                        let mut heads = csv.lines().next().unwrap_or_default().split(',').map(|h| h.trim_matches('"').to_string());
                        if let (Some(x), Some(y)) = (heads.next(), heads.next()) {
                            places.insert(t.key.clone(), [x, y]);
                        }
                        v.push(csv.into_bytes());
                    }
                    Ok(v)
                })
            }
            Source::Raster(m, i) => {
                let r = app.session.project.maps.get(*m).and_then(|m| m.layers.get(*i)).and_then(|l| l.raster.as_ref());
                match (r.and_then(|r| r.written_file().cloned()), r.and_then(|r| r.data.clone())) {
                    (Some(b), _) => Ok(vec![b.to_vec()]),
                    (None, Some(d)) => rustgis_engine::data::raster::geotiff::write_all(&d).map(|b| vec![b]).map_err(|e| e.to_string()),
                    _ => Err("not read yet".into()),
                }
            }
            Source::Table(i) => {
                let Some(d) = app.session.project.tables.get(*i) else { continue };
                trimmed(&d.dataset, &t.key, &pack)
                    .and_then(|ds| rustgis_engine::data::io::to_csv(&ds).map(|c| vec![c.into_bytes()]).map_err(|e| e.to_string()))
            }
            Source::Sheet(n) => {
                let r = sheet(app, n);
                let keep: Vec<usize> = (0..r.heads.len()).filter(|i| !pack.out.contains(&column_key(&t.key, &r.heads[*i]))).collect();
                let of = |row: &Vec<String>| keep.iter().map(|i| row.get(*i).cloned().unwrap_or_default()).collect::<Vec<_>>();
                let rows: Vec<Vec<String>> = std::iter::once(of(&r.heads)).chain(r.rows.iter().map(of)).collect();
                Ok(vec![crate::sheet::to_csv(&rows).into_bytes()])
            }
        };
        match made {
            Ok(v) if size + v.iter().map(Vec::len).sum::<usize>() > MOST => left_out.push(format!("{}: too large", t.name)),
            Ok(v) => {
                size += v.iter().map(Vec::len).sum::<usize>();
                out.extend(names.into_iter().zip(v));
                packed.push(t);
            }
            Err(e) => left_out.push(format!("{}: {e}", t.name)),
        }
        let gone: Vec<&str> =
            t.columns.iter().filter(|c| pack.out.contains(&column_key(&t.key, &c.name))).map(|c| c.name.as_str()).collect();
        if !gone.is_empty() {
            left_out.push(format!("{}, columns left out by the authors: {}", t.name, gone.join(", ")));
        }
    }
    // What is read from the web as it is drawn, or lies in a file elsewhere.
    for m in &app.session.project.maps {
        let far = |l: &&rustgis_engine::map::Layer| {
            !l.graphics && (l.is_streamed() || l.raster.as_ref().is_some_and(|r| r.in_place || r.data.is_none()))
        };
        left_out.extend(m.layers.iter().filter(far).map(|l| format!("{}: read from elsewhere, not kept in the project", l.name)));
        left_out.extend(m.tiles.iter().map(|t| format!("{}: a web map ({})", t.name, t.attribution).replace(" ()", "")));
    }
    if packed.is_empty() {
        return Err(tl!("There is no data to pack: tick a layer, a table or a sheet").to_string());
    }
    let mut others: Vec<(String, String)> = Vec::new();
    let mut used = BTreeSet::new();
    for f in app.ui.hub.files.clone() {
        if pack.out.contains(&format!("file:{}", f.name)) {
            continue;
        }
        let (base, ending) = f.name.rsplit_once('.').unwrap_or((&f.name, ""));
        let base = file_name(base, &mut used);
        let name = if ending.is_empty() { format!("files/{base}") } else { format!("files/{base}.{ending}") };
        out.push((name.clone(), f.bytes()));
        others.push((name, if f.note.is_empty() { f.name.clone() } else { f.note.clone() }));
    }
    if pack.paper && !app.ui.document.blocks.is_empty() {
        out.push(("document.pdf".into(), crate::document::pdf_bytes(app)?));
        others.push(("document.pdf".into(), "The paper or report".into()));
        let refs = &app.ui.document.paper_look.refs;
        if !refs.is_empty() {
            out.push(("references.bib".into(), rustgis_engine::map::citation::write::bibtex(refs).into_bytes()));
            others.push(("references.bib".into(), "Its references, as BibTeX".into()));
        }
    }
    others.push(("data_dictionary.csv".into(), "Every column: its type, unit, meaning, missing values and range".into()));
    others.push(("CITATION.cff, .zenodo.json, datapackage.json".into(), "The same facts, for repositories and programs to read".into()));
    let a = app.ui.hub.about.clone();
    let project = app.session.project.name.clone();
    let text = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default().into_bytes();
    let mut head = vec![
        ("README.md".to_string(), readme(app, &day, &packed, &places, &others, &left_out).into_bytes()),
        ("data_dictionary.csv".to_string(), crate::sheet::to_csv(&dictionary(&pack, &packed, &places)).into_bytes()),
        ("CITATION.cff".to_string(), citation_file(&a, &project, &day).into_bytes()),
        (".zenodo.json".to_string(), text(&zenodo_file(&a, &project))),
        ("datapackage.json".to_string(), text(&descriptor(&a, &project, &pack, &packed, &places))),
    ];
    if let Some((id, url)) = licence(&a.licence) {
        head.push(("LICENSE.txt".into(), format!("These data are licensed under {id}.\nThe full licence: {url}\n").into_bytes()));
    }
    head.extend(out);
    Ok(head)
}

/// Makes the package and saves it.
fn save(app: &mut RustGisApp) {
    let zip = files(app).and_then(|f| rustgis_engine::data::zip::write(&f));
    match zip {
        Ok(bytes) => {
            let name = file_name(&title(&app.ui.hub.about, &app.session.project.name), &mut BTreeSet::new());
            crate::document::save(app, &format!("{name}_data.zip"), "zip", tl!("Data Package"), bytes);
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The package's part of the Project Contents tab.
pub(crate) fn panel(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let all = things(app);
    let mut pack = app.ui.hub.pack.clone();
    let mut go = false;
    ui.horizontal_wrapped(|ui| {
        let some = all.iter().any(|x| !pack.out.contains(&x.key));
        let b = ui.add_enabled(some, egui::Button::new(tl!("Save Data Package…")));
        go = b
            .on_hover_text(tl!("One zip for Zenodo, Dataverse or Figshare: the data, what each column is, the licence and the citation"))
            .clicked();
        let points = all.iter().any(|x| x.points && !pack.out.contains(&x.key));
        if points {
            ui.label(RichText::new(tl!("Points")).small());
            let names = [(0, "As they are"), (3, "To about 100 m"), (2, "To about 1 km")];
            let now = names.iter().find(|n| n.0 == pack.places).map_or("As they are", |n| n.1);
            let r = egui::ComboBox::from_id_salt("pack_places").width(110.0).selected_text(tl!(now)).show_ui(ui, |ui| {
                for (v, name) in names {
                    ui.selectable_value(&mut pack.places, v, tl!(name));
                }
            });
            r.response
                .on_hover_text(tl!("Rounded, so a household is harder to find by its place"))
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Points")));
        }
        if !app.ui.document.blocks.is_empty() {
            ui.checkbox(&mut pack.paper, tl!("With the Document")).on_hover_text(tl!("As PDF, with its references"));
        }
    });
    if all.is_empty() {
        ui.label(RichText::new(tl!("No layer, table or sheet is in the project yet.")).small().color(t.text_dim));
    }
    let tick = |out: &mut BTreeSet<String>, ui: &mut Ui, key: &str, name: &str| {
        let mut on = !out.contains(key);
        let r = ui.checkbox(&mut on, "");
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
        if r.changed() {
            if on {
                out.remove(key)
            } else {
                out.insert(key.to_string())
            };
        }
        on
    };
    for x in all.iter() {
        ui.push_id(&x.key, |ui| {
            let mut on = true;
            let id = ui.make_persistent_id("columns");
            let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            let head = state.show_header(ui, |ui| {
                on = tick(&mut pack.out, ui, &x.key, &x.name);
                let name = RichText::new(&x.name);
                ui.label(if on { name } else { name.color(t.text_disabled) });
                let rows =
                    if x.rows > 0 { fmt("{n} rows", &[("n", &rustgis_engine::render::plots::grouped(x.rows))]) } else { String::new() };
                ui.label(RichText::new(format!("{} {rows}", x.files().join(", "))).small().color(t.text_dim));
                let (_, bare, people) = left(&pack, std::slice::from_ref(x));
                if on && !people.is_empty() {
                    let n = fmt("{n} may name people", &[("n", &people.len().to_string())]);
                    ui.label(RichText::new(n).small().color(t.red)).on_hover_text(people.join("\n"));
                }
                if on && bare > 0 {
                    ui.label(RichText::new(fmt("{n} not described", &[("n", &bare.to_string())])).small().color(t.amber));
                }
            });
            head.body(|ui| {
                egui::Grid::new("columns").num_columns(6).striped(true).spacing(vec2(8.0, 2.0)).show(ui, |ui| {
                    for h in ["", "Column", "Type", "What it is", "Unit", "Missing"] {
                        ui.label(RichText::new(if h.is_empty() { "" } else { tl!(h) }).small().strong());
                    }
                    ui.end_row();
                    for c in &x.columns {
                        let key = column_key(&x.key, &c.name);
                        if matches!(x.source, Source::Raster(..)) {
                            ui.label("");
                        } else {
                            tick(&mut pack.out, ui, &key, &c.name);
                        }
                        let name = RichText::new(&c.name);
                        let r = ui.label(if c.personal { name.color(t.red) } else { name });
                        if c.personal {
                            r.on_hover_text(tl!("May say who somebody is: leave it out before sharing"));
                        }
                        let range = if c.least.is_empty() { c.values.join("; ") } else { format!("{} – {}", c.least, c.greatest) };
                        ui.label(RichText::new(tl!(c.kind)).small().color(t.text_dim)).on_hover_text(range);
                        let mut said = pack.said.get(&key).cloned().unwrap_or_default();
                        let before = said.clone();
                        let r = ui.add_sized(vec2(260.0, 20.0), egui::TextEdit::singleline(&mut said.0).hint_text(&c.alias));
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("{}: {}", tl!("What it is"), c.name))
                        });
                        let r = ui.add_sized(vec2(56.0, 20.0), egui::TextEdit::singleline(&mut said.1));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("{}: {}", tl!("Unit"), c.name)));
                        if said != before {
                            if said.0.is_empty() && said.1.is_empty() {
                                pack.said.remove(&key);
                            } else {
                                pack.said.insert(key, said);
                            }
                        }
                        ui.label(RichText::new(if x.rows == 0 { String::new() } else { c.missing.to_string() }).small());
                        ui.end_row();
                    }
                });
            });
        });
    }
    let names: Vec<String> = app.ui.hub.files.iter().map(|f| f.name.clone()).collect();
    for n in names {
        ui.horizontal(|ui| {
            tick(&mut pack.out, ui, &format!("file:{n}"), &n);
            ui.label(&n);
            ui.label(RichText::new("files/").small().color(t.text_dim));
        });
    }
    if pack != app.ui.hub.pack {
        app.ui.hub.pack = pack;
        app.ui.hub.touch();
    }
    if go {
        save(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authors_are_read_as_a_citation_has_them() {
        let two = |f: &str, g: &str| (f.to_string(), g.to_string());
        assert_eq!(people("YAM Sarath, Sok Dara and Anna van Berg"), [two("YAM", "Sarath"), two("Dara", "Sok"), two("Berg", "Anna van")]);
        assert_eq!(people("Yam, Sarath; Sok, Dara"), [two("Yam", "Sarath"), two("Sok", "Dara")]);
        assert_eq!(people("YAM Sarath^1,\\*^, Sok Dara^2^\n^1^Royal University of Phnom Penh"), [two("YAM", "Sarath"), two("Dara", "Sok")]);
        assert!(people("  ").is_empty());
        assert_eq!(licence("cc by 4.0").unwrap().0, "CC-BY-4.0");
        assert_eq!(licence("CC BY-NC-SA 4.0").unwrap().0, "CC-BY-NC-SA-4.0");
        assert_eq!(licence("CC0").unwrap().0, "CC0-1.0");
        assert!(licence("ask me").is_none());
        for (name, is) in
            [("Respondent_name", true), ("tel", true), ("hotel", false), ("PHONE_NO", true), ("name", true), ("village", false)]
        {
            assert_eq!(personal(name, true), is, "{name}");
        }
        assert!(!personal("NAME", false));
    }

    #[test]
    fn a_project_is_packed_for_a_repository() {
        let mut app = RustGisApp::with_sample();
        app.session.project.maps.truncate(1);
        let points = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Point","coordinates":[104.916789,11.556789]},"properties":{"phone":"012345","rice_t":3.5,"kind":"wet"}},
            {"type":"Feature","geometry":{"type":"Point","coordinates":[104.926789,11.566789]},"properties":{"phone":"098765","rice_t":null,"kind":"dry"}}]}"#;
        app.run("layer.addDataText", json!({"fileName": "homes.geojson", "text": points, "name": "Homes"})).unwrap();
        crate::sheetview::open_file(&mut app, "costs.csv", "Item,Cost\nSeed,20\n\"Water, pumped\",5\n".as_bytes());
        app.ui.hub.about = About {
            title: "Rice yields: Kandal".into(),
            authors: "YAM Sarath, Sok Dara".into(),
            summary: "Yields \"as told\"\nin two villages".into(),
            keywords: "rice; yield".into(),
            licence: "CC BY 4.0".into(),
            ..About::default()
        };
        crate::projecthub::attach(&mut app, "questionnaire.txt", b"How much rice?");
        let homes = "layer:Homes";
        assert!(things(&mut app).iter().any(|t| t.key == homes && t.points), "{:?}", things(&mut app));
        let pack = &mut app.ui.hub.pack;
        pack.places = 2;
        pack.said.insert(column_key(homes, "rice_t"), ("Rice harvested".into(), "t/ha".into()));
        let all = things(&mut app);
        assert!(left(&app.ui.hub.pack, &all).2.iter().any(|p| p == "Homes: phone"));
        app.ui.hub.pack.out.insert(column_key(homes, "phone"));
        assert!(left(&app.ui.hub.pack, &all).2.iter().all(|p| p != "Homes: phone"));
        let made = files(&mut app).unwrap();
        let text = |n: &str| String::from_utf8(made.iter().find(|f| f.0 == n).unwrap_or_else(|| panic!("{n}")).1.clone()).unwrap();
        // Neither the column left out nor its values are anywhere, and the points are rounded.
        let geo = text("data/Homes.geojson");
        assert!(geo.contains("104.92") && !geo.contains("104.9167") && !geo.contains("012345"), "{geo}");
        assert!(!text("data/Homes.csv").contains("012345") && !text("data_dictionary.csv").contains("phone"));
        assert_eq!(text("data/costs.csv").trim(), "Item,Cost\nSeed,20\n\"Water, pumped\",5");
        assert!(text("data_dictionary.csv").contains("rice_t,number,t/ha,Rice harvested,2,1,3.5,3.5"), "{}", text("data_dictionary.csv"));
        let read = text("README.md");
        for has in [
            "# Rice yields: Kandal",
            "YAM, S., & Dara, S. (",
            "[Data set]",
            "Homes, columns left out by the authors: phone",
            "about 1 km",
            "files/questionnaire.txt",
        ] {
            assert!(read.contains(has), "{has}: {read}");
        }
        let cff = text("CITATION.cff");
        assert!(cff.contains("  - family-names: \"YAM\"\n    given-names: \"Sarath\"") && cff.contains("license: CC-BY-4.0"), "{cff}");
        let z: Value = serde_json::from_str(&text(".zenodo.json")).unwrap();
        assert_eq!((z["creators"][0]["name"].as_str(), z["license"].as_str()), (Some("YAM, Sarath"), Some("cc-by-4.0")));
        let d: Value = serde_json::from_str(&text("datapackage.json")).unwrap();
        // Each CSV's columns are those its record names, in their order.
        for r in d["resources"].as_array().unwrap().iter().filter(|r| r["format"] == "csv") {
            let heads: Vec<&str> = r["schema"]["fields"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
            assert_eq!(text(r["path"].as_str().unwrap()).lines().next().unwrap(), heads.join(","));
        }
        for r in d["resources"].as_array().unwrap() {
            assert!(made.iter().any(|f| r["path"] == f.0), "{r}");
        }
        rustgis_engine::data::zip::write(&made).unwrap();
        // Kept with the project.
        app.ui.hub.touch();
        crate::projecthub::keep_in_project(&mut app);
        let pack = app.ui.hub.pack.clone();
        crate::projecthub::follow_project(&mut app);
        assert_eq!(app.ui.hub.pack, pack);
        if let Ok(dir) = std::env::var("KHGIS_PACK_DIR") {
            for (n, b) in &made {
                let to = std::path::Path::new(&dir).join(n);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::write(to, b).unwrap();
            }
        }
    }
}
