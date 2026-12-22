//! Combining a survey filled in on several phones: the records of another copy of the project go
//! into this one. A record (a household) and the ones linked to it (its members) are taken as one.
//!
//! What was combined before is remembered with the project ([`Memory`]), so a copy sent twice adds
//! nothing, and a phone that still holds an older version of a record doesn't undo a newer one.
//! Two records of one number are either the same one, changed, or two (each phone gave the next
//! number to a household of its own): `form.compare` says which it takes them for, and the choice
//! is the user's.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rustgis_data::{Dataset, Field, Geometry, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::edit::{Target, data, data_mut, editing_on, typed};
use super::forms::{next_after, next_like};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Project, Session};

/// Where a project keeps what was combined into it, and who fills it in.
pub const KEY: &str = "combine";
/// The most records of one number said one by one.
const MAX_SAID: usize = 500;

pub fn commands() -> Vec<C> {
    const COPY: &[crate::ParamRole] = &[crate::ParamRole { key: "text", role: crate::Role::Document(crate::Document::Project) }];
    vec![
        C::new("form.compare", "Compare Survey Copy", "Form", compare).roles(COPY).effects(crate::policy::Effects::NONE).view().params(
            r#"{"text": the other copy's project file, "fileName"?: string, "forms": [{"layer"? | "table"?: name, "key"?: the field that numbers its records, "linked"?: [{"layer"? | "table"?: name, "key": its field, "parentKey": the record's field}]}]} → for each form the records new, the same and known already, and those of one number that differ, each with the choice form.combine makes"#,
        ),
        C::new("form.combine", "Combine Survey Copy", "Form", combine).roles(COPY).effects(crate::policy::Effects::NONE).params(
            r#"{"text", "fileName"?, "forms": as form.compare's, "choices"?: {id: "theirs" (the record is theirs now) | "mine" (it stays) | "both" (theirs is added under the next number)}} → how many were added, changed and kept, and the numbers changed, in one step to undo"#,
        ),
    ]
}

/// What a project remembers of the copies combined into it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// Who fills this copy in: said where it is combined.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// Every version of a record it had or was given.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    seen: BTreeSet<String>,
    /// The versions taken from a copy, and whose.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    taken: BTreeMap<String, String>,
    /// The number a record was given here, by its own number and place.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    renamed: BTreeMap<String, String>,
    /// Whose copy each record added came from, by its number here: another's of that number is
    /// another record, however alike.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    made: BTreeMap<String, String>,
}

/// `p`'s memory of copies combined.
pub fn memory(p: &Project) -> Memory {
    p.tool_settings.get(KEY).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

/// Keeps `m` with `p`.
pub fn remember(p: &mut Project, m: &Memory) {
    if let Ok(v) = serde_json::to_value(m) {
        p.tool_settings.insert(KEY.to_string(), v);
    }
}

/// A layer or table as a form names it.
struct Named {
    name: String,
    table: bool,
}

impl Named {
    fn of(p: &Json) -> Result<Self, String> {
        match (ps(p, "layer"), ps(p, "table")) {
            (Some(name), None) => Ok(Named { name: name.to_string(), table: false }),
            (None, Some(name)) => Ok(Named { name: name.to_string(), table: true }),
            _ => Err("each form and link names its layer or its table".into()),
        }
    }

    fn here(&self, s: &Session) -> Option<Target> {
        if self.table {
            s.project.tables.iter().position(|t| t.name.eq_ignore_ascii_case(&self.name)).map(Target::Table)
        } else {
            s.map().layer_by_name(&self.name).filter(|l| !l.is_raster()).map(|l| Target::Layer(l.id))
        }
    }

    fn there<'a>(&self, p: &'a Project) -> Option<&'a Dataset> {
        if self.table {
            p.tables.iter().find(|t| t.name.eq_ignore_ascii_case(&self.name)).map(|t| &t.dataset)
        } else {
            p.maps.iter().find_map(|m| m.layer_by_name(&self.name).filter(|l| !l.is_raster())).map(|l| &l.dataset)
        }
    }
}

struct Link {
    at: Target,
    name: Named,
    key: String,
    parent: String,
}

/// A form's records here: where they are, the field that numbers them, and the ones linked.
struct Part {
    at: Target,
    name: Named,
    key: Option<String>,
    links: Vec<Link>,
}

/// A record, its values by this project's fields, with the ones linked to it.
struct Record {
    row: usize,
    key: String,
    cells: Vec<Value>,
    place: Option<Geometry>,
    /// For each link, its records' values.
    linked: Vec<Vec<Vec<Value>>>,
    /// All it holds but its number, as text: two records of one content are one.
    content: String,
    spot: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// This version was here, or combined, before.
    Known,
    Same,
    New,
    /// Another record here (its place in the list) has its number.
    Differs(usize),
}

/// The forms given, those this project has the layers and tables of; the others' names.
fn parts(s: &Session, p: &Json) -> Result<(Vec<Part>, Vec<String>), String> {
    let list =
        p.get("forms").and_then(Json::as_array).filter(|l| !l.is_empty()).ok_or("forms is required: the layers and tables to combine")?;
    let (mut out, mut missing) = (Vec::new(), Vec::new());
    for f in list {
        let name = Named::of(f)?;
        let Some(at) = name.here(s) else {
            missing.push(name.name);
            continue;
        };
        let field = |t: Target, name: &str| data(s, t)?.field_index(name).map(|_| ()).ok_or_else(|| format!("no field named '{name}'"));
        let key = ps(f, "key").filter(|k| !k.is_empty()).map(str::to_string);
        if let Some(k) = &key {
            field(at, k)?;
        }
        let mut links = Vec::new();
        for l in f.get("linked").and_then(Json::as_array).into_iter().flatten() {
            let name = Named::of(l)?;
            let Some(to) = name.here(s) else {
                missing.push(name.name);
                continue;
            };
            let get = |k: &str| ps(l, k).map(str::to_string).ok_or_else(|| format!("a link needs its {k}"));
            let (key, parent) = (get("key")?, get("parentKey")?);
            field(to, &key)?;
            field(at, &parent)?;
            links.push(Link { at: to, name, key, parent });
        }
        out.push(Part { at, name, key, links });
    }
    Ok((out, missing))
}

/// A value as compared: a blank text as none, a number to eleven digits, as a file rounds the last.
fn said(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Float(f) => format!("{f:.11e}"),
        v => v.to_string().trim().to_string(),
    }
}

/// `values` as text under their fields' names, blanks left out, but field `skip`.
fn text_of(fields: &[Field], values: &[Value], skip: Option<usize>) -> String {
    let mut all: Vec<String> = fields
        .iter()
        .zip(values)
        .enumerate()
        .filter(|(i, _)| Some(*i) != skip)
        .map(|(_, (f, v))| (f, said(v)))
        .filter(|(_, v)| !v.is_empty())
        .map(|(f, v)| format!("{}\u{1f}{v}", f.name.to_lowercase()))
        .collect();
    all.sort_unstable();
    all.join("\u{1e}")
}

fn spot_of(g: Option<&Geometry>) -> String {
    let mut out = String::new();
    if let Some(g) = g {
        g.for_each_coord(|c| out.push_str(&format!("{:.7},{:.7};", c.x, c.y)));
    }
    out
}

/// `ds`'s rows with their values set out by `fields`, each converted to its field's type.
fn rows_by(ds: &Dataset, fields: &[Field]) -> Vec<Vec<Value>> {
    let from: Vec<Option<(usize, bool)>> =
        fields.iter().map(|f| ds.field_index(&f.name).map(|i| (i, ds.fields.get(i).is_some_and(|g| g.ty == f.ty)))).collect();
    ds.features
        .rows()
        .map(|r| {
            fields
                .iter()
                .zip(&from)
                .map(|(f, from)| match from {
                    Some((i, true)) => r.value(*i).clone(),
                    Some((i, false)) => typed(r.value(*i).to_json(), f.ty).unwrap_or(Value::Null),
                    None => Value::Null,
                })
                .collect()
        })
        .collect()
}

/// The records of `part` in `ds`, with `linked`'s the data of its links (none where a copy lacks
/// one).
fn records(s: &Session, part: &Part, ds: &Dataset, linked: &[Option<&Dataset>]) -> Result<Vec<Record>, String> {
    let fields = &data(s, part.at)?.fields;
    let at = |k: &str| fields.iter().position(|f| f.name.eq_ignore_ascii_case(k));
    let key = part.key.as_deref().and_then(at);
    // Each link's rows by the key they hold.
    let mut under = Vec::new();
    for (l, ds) in part.links.iter().zip(linked) {
        let theirs = &data(s, l.at)?.fields;
        let k = theirs.iter().position(|f| f.name.eq_ignore_ascii_case(&l.key));
        let mut by: HashMap<String, Vec<Vec<Value>>> = HashMap::new();
        for row in ds.map(|d| rows_by(d, theirs)).unwrap_or_default() {
            let key = k.and_then(|k| row.get(k)).map(said).unwrap_or_default();
            if !key.is_empty() {
                by.entry(key).or_default().push(row);
            }
        }
        under.push((theirs, k, at(&l.parent), by));
    }
    let out = rows_by(ds, fields)
        .into_iter()
        .enumerate()
        .map(|(row, cells)| {
            let place = ds.features.geometry(row).cloned();
            let spot = spot_of(place.as_ref());
            let mut content = format!("{}\u{1d}{spot}", text_of(fields, &cells, key));
            let mut mine = Vec::new();
            for (theirs, k, parent, by) in &mut under {
                let parent = parent.and_then(|p| cells.get(p)).map(said).unwrap_or_default();
                let rows = by.get(&parent).cloned().unwrap_or_default();
                let mut texts: Vec<String> = rows.iter().map(|r| text_of(theirs, r, *k)).collect();
                texts.sort_unstable();
                content.push('\u{1d}');
                content.push_str(&texts.join("\u{1c}"));
                mine.push(rows);
            }
            Record { row, key: key.and_then(|k| cells.get(k)).map(said).unwrap_or_default(), cells, place, linked: mine, content, spot }
        })
        .collect();
    Ok(out)
}

/// Whose copy each record of the first of `forms` came from, by its number, for those taken from
/// one.
pub fn senders(s: &Session, forms: &Json) -> BTreeMap<String, String> {
    let memory = memory(&s.project);
    let all = || -> Result<BTreeMap<String, String>, String> {
        let (parts, _) = parts(s, &json!({"forms": forms}))?;
        let Some(part) = parts.first() else { return Ok(BTreeMap::new()) };
        let mut own = Vec::new();
        for l in &part.links {
            own.push(Some(data(s, l.at)?));
        }
        let all = records(s, part, data(s, part.at)?, &own)?;
        Ok(all
            .into_iter()
            .filter_map(|r| Some((r.key.clone(), memory.taken.get(&mark(&part.name.name, &r.key, &r.content))?.clone())))
            .collect())
    };
    if memory.taken.is_empty() { BTreeMap::new() } else { all().unwrap_or_default() }
}

/// A short name for `text`: FNV-1a, 64 bits, the same on every computer and version.
fn mark(form: &str, key: &str, text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in form.to_lowercase().bytes().chain([0x1b]).chain(key.bytes()).chain([0x1b]).chain(text.bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// One form's records here and in the copy, and what to do with each of the copy's.
struct Plan {
    part: Part,
    mine: Vec<Record>,
    theirs: Vec<Record>,
    steps: Vec<Step>,
    /// Fields of the copy this project lacks that hold something.
    extra: Vec<String>,
}

/// The copy given as `text`.
fn copy(s: &mut Session, p: &Json) -> Result<Project, String> {
    let text = ps(p, "text").ok_or("text is required")?;
    super::connections::clear_active();
    let read = Project::from_json_within(text, s.file_reach(p));
    // Reading a project takes up its connections: this one's go on.
    super::connections::restore_active(s);
    read.map(|(p, _)| p).map_err(|e| format!("this isn't a KHGIS project: {e}"))
}

/// The plan for each form, and those that can't be combined, with why.
fn plans(s: &Session, p: &Json, from: &Project) -> Result<(Vec<Plan>, Vec<Json>), String> {
    let memory = memory(&s.project);
    let (parts, missing) = parts(s, p)?;
    let mut left: Vec<Json> = missing.into_iter().map(|n| json!({"name": n, "why": "missingHere"})).collect();
    let mut out = Vec::new();
    for part in parts {
        let Some(there) = part.name.there(from) else {
            left.push(json!({"name": part.name.name, "why": "missingThere"}));
            continue;
        };
        let here = data(s, part.at)?;
        if here.coord_crs() != there.coord_crs() {
            left.push(json!({"name": part.name.name, "why": "coordinates"}));
            continue;
        }
        let linked: Vec<Option<&Dataset>> = part.links.iter().map(|l| l.name.there(from)).collect();
        let theirs = records(s, &part, there, &linked)?;
        let mut own = Vec::new();
        for l in &part.links {
            own.push(Some(data(s, l.at)?));
        }
        let mine = records(s, &part, here, &own)?;
        let extra = there
            .fields
            .iter()
            .enumerate()
            .filter(|(i, f)| here.field_index(&f.name).is_none() && there.features.column(*i).any(|v| !said(v).is_empty()))
            .map(|(_, f)| f.name.clone())
            .collect();
        let form = &part.name.name;
        let by_key: HashMap<&str, usize> =
            mine.iter().enumerate().filter(|(_, r)| !r.key.is_empty()).map(|(i, r)| (r.key.as_str(), i)).collect();
        let contents: BTreeSet<&str> = mine.iter().map(|r| r.content.as_str()).collect();
        let steps = theirs
            .iter()
            .map(|r| {
                if memory.seen.contains(&mark(form, &r.key, &r.content)) {
                    return Step::Known;
                }
                if r.key.is_empty() {
                    return if contents.contains(r.content.as_str()) { Step::Same } else { Step::New };
                }
                let key = memory.renamed.get(&mark(form, &r.key, &r.spot)).unwrap_or(&r.key);
                match by_key.get(key.as_str()).and_then(|i| Some((*i, mine.get(*i)?))) {
                    None => Step::New,
                    Some((_, m)) if m.content == r.content => Step::Same,
                    Some((i, _)) => Step::Differs(i),
                }
            })
            .collect();
        drop(contents);
        drop(by_key);
        out.push(Plan { part, mine, theirs, steps, extra });
    }
    Ok((out, left))
}

/// Whose copy it is: as it says, else its file's name.
fn who(from: &Project, p: &Json) -> String {
    let said = memory(from).who.trim().to_string();
    if !said.is_empty() {
        return said;
    }
    let file = ps(p, "fileName").unwrap_or_default();
    file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_string()
}

/// What to do with a record whose number another here has: the choice made unless the user makes
/// one, whether the two are taken for one record, and who else changed it.
fn choice(plan: &Plan, m: &Record, r: &Record, memory: &Memory, theirs: &Memory, who: &str) -> (&'static str, bool, Option<String>) {
    let form = &plan.part.name.name;
    let number = mark(form, &m.key, "");
    let one = match memory.made.get(&number) {
        // Its own from before, or one its copy was given.
        Some(w) if w == who || theirs.made.get(&number) == Some(w) => true,
        // Made on another phone: two phones gave one number.
        Some(_) if !theirs.who.is_empty() => false,
        _ => {
            let filled: Vec<bool> = m
                .cells
                .iter()
                .zip(&r.cells)
                .map(|(a, b)| (said(a), said(b)))
                .filter(|(a, b)| !a.is_empty() || !b.is_empty())
                .map(|(a, b)| a == b)
                .collect();
            let alike = filled.iter().filter(|x| **x).count() as f64 / filled.len().max(1) as f64;
            // An edited record stays where it was; two households don't stand on one spot.
            let spots = !r.spot.is_empty() && !m.spot.is_empty();
            spots && r.spot == m.spot || alike >= if spots { 0.9 } else { 0.5 }
        }
    };
    if !one {
        return ("both", false, None);
    }
    let now = mark(form, &m.key, &m.content);
    let other = match memory.taken.get(&now) {
        Some(w) if w == who => None,
        Some(w) => Some(w.clone()),
        // Changed here since copies were first combined.
        None if !memory.seen.is_empty() && !memory.seen.contains(&now) => Some(String::new()),
        None => None,
    };
    (if other.is_some() { "mine" } else { "theirs" }, true, other)
}

/// A value to show in a list of differences.
fn shown(v: &Value) -> String {
    let t = v.to_string();
    if matches!(v, Value::Null) {
        String::new()
    } else if t.starts_with("data:image/") {
        "📷".to_string()
    } else {
        t.chars().take(60).collect()
    }
}

fn compare(s: &mut Session, p: &Json) -> CmdResult {
    let from = copy(s, p)?;
    let who = who(&from, p);
    let theirs = self::memory(&from);
    let memory = memory(&s.project);
    let (plans, left) = plans(s, p, &from)?;
    let mut forms = Vec::new();
    for plan in &plans {
        let fields = &data(s, plan.part.at)?.fields;
        let count = |want: Step| plan.steps.iter().filter(|x| **x == want).count();
        let mut differ = Vec::new();
        for (r, step) in plan.theirs.iter().zip(&plan.steps) {
            let Step::Differs(i) = step else { continue };
            let Some(m) = plan.mine.get(*i) else { continue };
            let (choice, one, other) = choice(plan, m, r, &memory, &theirs, &who);
            let mut values: Vec<Json> = fields
                .iter()
                .zip(m.cells.iter().zip(&r.cells))
                .filter(|(f, (a, b))| said(a) != said(b) && plan.part.key.as_deref().is_none_or(|k| !k.eq_ignore_ascii_case(&f.name)))
                .map(|(f, (a, b))| json!([f.display(), shown(a), shown(b), f.name]))
                .collect();
            for (k, l) in plan.part.links.iter().enumerate() {
                let count = |r: &Record| r.linked.get(k).map_or(0, Vec::len);
                let text = |r: &Record| r.content.split('\u{1d}').nth(k + 2).map(str::to_string);
                if text(m) != text(r) {
                    values.push(json!([l.name.name, count(m).to_string(), count(r).to_string()]));
                }
            }
            differ.push(json!({
                "id": mark(&plan.part.name.name, &r.key, &r.content), "key": m.key, "one": one, "choice": choice, "other": other,
                "moved": m.spot != r.spot, "values": values,
            }));
        }
        let n = differ.len();
        differ.truncate(MAX_SAID);
        forms.push(json!({
            "name": plan.part.name.name, "new": count(Step::New), "same": count(Step::Same), "known": count(Step::Known),
            "differ": differ, "differing": n, "extraFields": plan.extra,
        }));
    }
    Ok(json!({"who": who, "forms": forms, "left": left}))
}

/// The next number like `own` free here and in the copy.
fn free_number(ds: &Dataset, field: &str, own: &str, taken: &BTreeSet<String>) -> String {
    let mut next = next_like(ds, field, own);
    while taken.contains(&next) {
        match next_after(&next) {
            Some(n) => next = n,
            None => break,
        }
    }
    next
}

fn combine(s: &mut Session, p: &Json) -> CmdResult {
    editing_on(s)?;
    let from = copy(s, p)?;
    let who = who(&from, p);
    let copy_of = self::memory(&from);
    let mut memory = memory(&s.project);
    let (plans, left) = plans(s, p, &from)?;
    drop(from);
    let (mut added, mut changed, mut kept, mut linked) = (0, 0, 0, 0);
    let mut renumbered = Vec::new();
    // Read before anything is remembered: this copy's records don't bear on each other's choice.
    let before = memory.clone();
    for plan in plans {
        let form = plan.part.name.name.clone();
        let fields = data(s, plan.part.at)?.fields.clone();
        let key = plan.part.key.as_deref().and_then(|k| fields.iter().position(|f| f.name.eq_ignore_ascii_case(k)));
        memory.seen.extend(plan.mine.iter().chain(&plan.theirs).map(|r| mark(&form, &r.key, &r.content)));
        let mut here: BTreeSet<String> = plan.mine.iter().map(|r| r.key.clone()).collect();
        let theirs: BTreeSet<String> = plan.theirs.iter().map(|r| r.key.clone()).collect();
        for (r, step) in plan.theirs.iter().zip(&plan.steps) {
            let (over, new_number) = match step {
                Step::Known | Step::Same => continue,
                // Two of one number in the copy itself: the second gets another.
                Step::New => (None, !r.key.is_empty() && here.contains(&r.key)),
                Step::Differs(i) => {
                    let Some(m) = plan.mine.get(*i) else { continue };
                    let id = mark(&form, &r.key, &r.content);
                    let asked = p.get("choices").and_then(|c| c.get(&id)).and_then(Json::as_str);
                    match asked.unwrap_or_else(|| choice(&plan, m, r, &before, &copy_of, &who).0) {
                        "theirs" => (Some(m), false),
                        "both" => (None, true),
                        "mine" => {
                            kept += 1;
                            continue;
                        }
                        c => return Err(format!("a choice is theirs, mine or both, not '{c}'")),
                    }
                }
            };
            let mut cells = r.cells.clone();
            let mut number = r.key.clone();
            if let (Some(k), Some(f)) = (key, key.and_then(|k| fields.get(k))) {
                if let Some(m) = over {
                    number.clone_from(&m.key);
                } else if new_number {
                    number = free_number(data(s, plan.part.at)?, &f.name, &r.key, &here.union(&theirs).cloned().collect());
                    memory.renamed.insert(mark(&form, &r.key, &r.spot), number.clone());
                    renumbered.push(json!([r.key, number]));
                }
                if number != r.key
                    && let Some(c) = cells.get_mut(k)
                {
                    *c = typed(json!(number), f.ty)?;
                }
            }
            here.insert(number.clone());
            memory.taken.insert(mark(&form, &number, &r.content), who.clone());
            if over.is_none() && !number.is_empty() {
                memory.made.insert(mark(&form, &number, ""), who.clone());
            }
            // The ones linked first, while what they are under is as it was.
            for (l, rows) in plan.part.links.iter().zip(&r.linked) {
                let parent = fields.iter().position(|f| f.name.eq_ignore_ascii_case(&l.parent));
                let ds = data_mut(s, l.at)?;
                let k = ds.field_index(&l.key).ok_or("a link's key field is gone")?;
                let ty = ds.fields.get(k).map(|f| f.ty).ok_or("a link's key field is gone")?;
                if let Some(old) = over.and_then(|m| m.cells.get(parent?)).map(said).filter(|t| !t.is_empty()) {
                    ds.features.retain_rows(|r| said(r.value(k)) != old);
                }
                let to = parent.and_then(|i| cells.get(i)).map(|v| typed(v.to_json(), ty)).transpose()?.unwrap_or(Value::Null);
                for row in rows {
                    let mut row = row.clone();
                    if let Some(c) = row.get_mut(k) {
                        c.clone_from(&to);
                    }
                    ds.push(None, row);
                    linked += 1;
                }
            }
            let ds = data_mut(s, plan.part.at)?;
            if let Some(m) = over {
                for (i, v) in cells.into_iter().enumerate() {
                    ds.features.set_value(m.row, i, v);
                }
                ds.features.set_geometry(m.row, r.place.clone());
                changed += 1;
            } else {
                ds.push(r.place.clone(), cells);
                added += 1;
            }
        }
        for t in std::iter::once(plan.part.at).chain(plan.part.links.iter().map(|l| l.at)) {
            if let Target::Layer(id) = t
                && let Some(l) = s.map_mut().layer_mut(id)
            {
                l.selection.clear();
                l.touch_geometry();
            }
        }
    }
    remember(&mut s.project, &memory);
    Ok(json!({"who": who, "added": added, "changed": changed, "kept": kept, "linked": linked, "renumbered": renumbered, "left": left}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session of `text`, as another phone opens it.
    fn phone(text: &str, who: &str) -> Session {
        let mut s = Session::new(Project::from_json(text).unwrap());
        remember(&mut s.project, &Memory { who: who.into(), ..Memory::default() });
        s
    }

    fn text(s: &mut Session) -> String {
        s.project.saved_text(None).unwrap().0
    }

    fn forms() -> Json {
        json!([{"layer": "Households", "key": "hh_id",
            "linked": [{"table": "Household members", "key": "hh_id", "parentKey": "hh_id"}]}])
    }

    fn save(s: &mut Session, what: Json, attributes: Json, place: Option<[f64; 2]>) {
        let mut p = what;
        p["attributes"] = attributes;
        if let Some(c) = place {
            p["geometry"] = json!({"type": "Point", "coordinates": c});
        }
        s.run("form.save", &p).unwrap();
    }

    /// Each household as `number name (its members)`.
    fn homes(s: &Session) -> Vec<String> {
        let (h, m) = (&s.map().layer_by_name("Households").unwrap().dataset, &s.project.tables[0].dataset);
        let at = |d: &Dataset, r: usize, f: &str| d.features.value(r, d.field_index(f).unwrap()).to_string();
        (0..h.features.len())
            .map(|r| {
                let id = at(h, r, "hh_id");
                let of: Vec<_> = (0..m.features.len()).filter(|i| at(m, *i, "hh_id") == id).map(|i| at(m, i, "name")).collect();
                format!("{id} {} ({})", at(h, r, "head_name"), of.join(", "))
            })
            .collect()
    }

    #[test]
    fn two_phones_are_combined() {
        let mut office = Session::new(Project::default());
        office.run("form.sample", &json!({})).unwrap();
        let start = text(&mut office);
        let layer = json!({"layer": "Households"});
        let table = json!({"table": "Household members"});
        let row = |r: usize| json!({"layer": "Households", "row": r});
        // Both phones give HH-004 to a household of their own; Dara also changes HH-002.
        let mut dara = phone(&start, "Dara");
        save(&mut dara, layer.clone(), json!({"hh_id": "HH-004", "head_name": "Sok"}), Some([104.51, 11.41]));
        save(&mut dara, table.clone(), json!({"hh_id": "HH-004", "name": "Sok child"}), None);
        save(&mut dara, row(1), json!({"land_ha": 0.9}), None);
        let mut mealea = phone(&start, "Mealea");
        save(&mut mealea, layer.clone(), json!({"hh_id": "HH-004", "head_name": "Chan"}), Some([104.61, 11.51]));
        save(&mut mealea, table, json!({"hh_id": "HH-004", "name": "Chan child"}), None);

        let given = |s: &mut Session| json!({"text": text(s), "forms": forms()});
        let first = given(&mut dara);
        let c = office.run("form.compare", &first).unwrap();
        assert_eq!((c["who"].as_str(), &c["forms"][0]["new"], &c["forms"][0]["same"]), (Some("Dara"), &json!(1), &json!(2)));
        let d = &c["forms"][0]["differ"][0];
        assert_eq!(
            (&d["key"], &d["choice"], &d["values"]),
            (&json!("HH-002"), &json!("theirs"), &json!([["land_ha", "0.6", "0.9", "land_ha"]]))
        );
        let r = office.run("form.combine", &first).unwrap();
        assert_eq!((&r["added"], &r["changed"], &r["linked"]), (&json!(1), &json!(1), &json!(2)));
        assert_eq!(homes(&office)[3], "HH-004 Sok (Sok child)");
        // Undone, it is as if it never was: combining again does the same.
        office.run("edit.undo", &json!({})).unwrap();
        assert_eq!(homes(&office).len(), 3);
        assert_eq!(office.run("form.combine", &first).unwrap()["added"], 1);

        // Mealea's HH-004 is another household: kept too, its child with it. Her HH-002, as it was
        // at the start, doesn't undo Dara's change.
        let second = given(&mut mealea);
        let c = office.run("form.compare", &second).unwrap();
        assert_eq!((&c["forms"][0]["known"], &c["forms"][0]["differ"][0]["choice"]), (&json!(3), &json!("both")));
        let r = office.run("form.combine", &second).unwrap();
        assert_eq!((&r["changed"], &r["renumbered"]), (&json!(0), &json!([["HH-004", "HH-005"]])));
        assert_eq!(homes(&office)[3..], ["HH-004 Sok (Sok child)", "HH-005 Chan (Chan child)"]);
        let all = homes(&office);
        assert_eq!(all[1], "HH-002 Example 2 (Example 2)");

        let from = senders(&office, &forms());
        assert_eq!(
            (from.get("HH-004").map(String::as_str), from.get("HH-005").map(String::as_str), from.get("HH-001")),
            (Some("Dara"), Some("Mealea"), None)
        );

        // Sent again, nothing is added.
        for again in [&first, &second] {
            let r = office.run("form.combine", again).unwrap();
            assert_eq!((&r["added"], &r["changed"], &r["kept"]), (&json!(0), &json!(0), &json!(0)));
        }
        assert_eq!(homes(&office), all);

        // Changed on her phone later, her HH-004 is still the office's HH-005.
        save(&mut mealea, row(3), json!({"head_name": "Chan Sophea"}), None);
        let r = office.run("form.combine", &given(&mut mealea)).unwrap();
        assert_eq!((&r["added"], &r["changed"]), (&json!(0), &json!(1)));
        assert_eq!(homes(&office)[3..], ["HH-004 Sok (Sok child)", "HH-005 Chan Sophea (Chan child)"]);

        // Both changed HH-002: the one here stays unless asked, and whose it is is said.
        save(&mut mealea, row(1), json!({"land_ha": 0.7}), None);
        let mut third = given(&mut mealea);
        let c = office.run("form.compare", &third).unwrap();
        let d = c["forms"][0]["differ"][0].clone();
        assert_eq!((&d["choice"], &d["other"]), (&json!("mine"), &json!("Dara")));
        third["choices"] = json!({d["id"].as_str().unwrap(): "theirs"});
        assert_eq!(office.run("form.combine", &third).unwrap()["changed"], 1);
        // What was combined is remembered by the file.
        let mut reopened = Session::new(Project::from_json(&text(&mut office)).unwrap());
        reopened.run("edit.enable", &json!({"on": true})).unwrap();
        assert_eq!(reopened.run("form.combine", &first).unwrap()["added"], 0);
    }

    /// Two phones' households of one number are two, though all but one answer and even the place
    /// (both took the middle of the map) are the same; one given back to a phone and changed there
    /// is still one.
    #[test]
    fn households_of_two_phones_are_two_however_alike() {
        let mut office = Session::new(Project::default());
        office.run("form.sample", &json!({})).unwrap();
        let start = text(&mut office);
        let layer = json!({"layer": "Households"});
        for (who, name) in [("Dara", "Sok"), ("Mealea", "Som")] {
            let mut s = phone(&start, who);
            let a =
                json!({"hh_id": "HH-004", "head_name": name, "sex": "Male", "village": "A", "commune": "B", "water": "Well", "land_ha": 1});
            save(&mut s, layer.clone(), a, Some([104.51, 11.41]));
            let p = json!({"text": text(&mut s), "forms": forms()});
            assert_eq!(office.run("form.combine", &p).unwrap()["added"], 1, "{who}");
        }
        assert_eq!(homes(&office)[3..], ["HH-004 Sok ()", "HH-005 Som ()"]);
        // The office's file, given out again: Mealea puts Dara's right.
        let mut again = phone(&text(&mut office), "Mealea");
        let mut m = memory(&office.project);
        m.who = "Mealea".into();
        remember(&mut again.project, &m);
        save(&mut again, json!({"layer": "Households", "row": 3}), json!({"head_name": "Sok Dara"}), None);
        let r = office.run("form.combine", &json!({"text": text(&mut again), "forms": forms()})).unwrap();
        assert_eq!((&r["added"], homes(&office).len()), (&json!(0), 5));
    }

    #[test]
    fn what_cannot_be_combined_is_said() {
        let mut office = Session::new(Project::default());
        assert!(office.run("form.compare", &json!({"text": "hello", "forms": forms()})).is_err());
        let empty = text(&mut Session::new(Project::default()));
        let c = office.run("form.compare", &json!({"text": empty, "forms": forms(), "fileName": "Dara.kgis"})).unwrap();
        assert_eq!((&c["who"], &c["left"][0]["why"]), (&json!("Dara"), &json!("missingHere")));
        office.run("form.sample", &json!({})).unwrap();
        let c = office.run("form.compare", &json!({"text": empty, "forms": forms()})).unwrap();
        assert_eq!(c["left"][0]["why"], "missingThere");
        assert!(office.run("form.compare", &json!({"text": empty})).is_err(), "no forms");
    }
}
