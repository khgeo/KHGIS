//! The Project Plan tab ([`crate::doctabs::Doc::Plan`]): the work as phases and tasks, each with
//! who does it, its days and how far it is, in a table beside a timeline. Bars are dragged to other
//! days and drawn out; a task can follow another, and move with it; one can count its progress
//! from a layer (interviews done of those planned). A plan starts from a ready one or empty, and
//! goes to the Document, a slide, the Spreadsheet or a phone's calendar.

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use rustgis_engine::data::date::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::plotsend::{self, Piece};
use crate::tablemap::From;
use crate::theme::Tokens;

/// The project's setting key.
pub(crate) const KEY: &str = "plan";
/// The most rows, and the most changes that can be undone.
const MOST: usize = 500;
const UNDO: usize = 100;
const ROW: f32 = 22.0;
const HEAD: f32 = 34.0;
/// The room of the timeline's buttons.
const TOOLS: f32 = 112.0;

/// A day, kept as `2027-01-31`.
mod day {
    use rustgis_engine::data::date::Date;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(d: &i64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::said(*d))
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<i64, D::Error> {
        let t = String::deserialize(d)?;
        Date::parse(&t).map(|d| i64::from(d.days())).ok_or_else(|| serde::de::Error::custom("not a date"))
    }
}

/// A day since 1970 as a date.
pub(crate) fn said(d: i64) -> String {
    let (y, m, d) = Date::from_days(d).map_or((1970, 1, 1), Date::ymd);
    format!("{y:04}-{m:02}-{d:02}")
}

pub(crate) fn today() -> i64 {
    Date::parse(&crate::document::today()).map_or(0, |d| i64::from(d.days()))
}

/// Progress counted from a layer: its features of how many planned.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Count {
    pub layer: String,
    pub of: u32,
}

/// A row of the plan: a phase, a task, or a milestone (a task without a length).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// Its first and last day (a phase's are those of its tasks).
    #[serde(with = "day")]
    pub start: i64,
    #[serde(with = "day")]
    pub end: i64,
    /// How far it is, in percent.
    #[serde(default)]
    pub done: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phase: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub milestone: bool,
    /// The task it waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<Count>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    Both,
    Table,
    Timeline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Move,
    End,
}

#[derive(Default)]
pub struct State {
    pub tasks: Vec<Task>,
    /// As they were after the last change that can be undone, and when one was seen since.
    settled: Vec<Task>,
    changed: Option<f64>,
    undo: Vec<Vec<Task>>,
    redo: Vec<Vec<Task>>,
    picked: Option<u32>,
    who: String,
    view: View,
    /// The timeline's first day and its points to the day; none: all of the plan fits.
    span: Option<(f64, f32)>,
    drag: Option<(u32, Grip, i64, i64, f32)>,
    /// The calendar open: its month.
    month: Option<(i32, u32)>,
}

impl State {
    pub(crate) fn can_undo(&self, redo: bool) -> bool {
        if redo { !self.redo.is_empty() } else { !self.undo.is_empty() || self.tasks != self.settled }
    }

    pub(crate) fn undo(&mut self, redo: bool) {
        self.settle();
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some(t) = from.pop() {
            to.push(std::mem::replace(&mut self.tasks, t));
            self.settled = self.tasks.clone();
        }
    }

    /// Makes what changed since the last time one change to undo.
    fn settle(&mut self) {
        self.changed = None;
        if self.tasks != self.settled {
            self.undo.push(std::mem::replace(&mut self.settled, self.tasks.clone()));
            if self.undo.len() > UNDO {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }
}

// ------------------------------------------------------------------------------ the plan's sums

/// How far a task is, in percent: as told, or counted from its layer.
fn done(app: &RustGisApp, t: &Task) -> u8 {
    match &t.count {
        Some(c) if c.of > 0 && !c.layer.is_empty() => {
            let n = crate::dashboard::layer_named(app, &c.layer).map_or(0, |l| l.dataset.features.len());
            (n as f64 / f64::from(c.of) * 100.0).min(100.0) as u8
        }
        _ => t.done.min(100),
    }
}

/// The rows a phase at `i` holds: those after it up to the next phase.
fn held(tasks: &[Task], i: usize) -> std::ops::Range<usize> {
    let from = i + 1;
    let n = tasks.get(from..).unwrap_or_default().iter().take_while(|t| !t.phase).count();
    from..from + n
}

/// Starts each task that follows another after it, puts ends after starts, and gives each phase
/// the days of its tasks.
pub(crate) fn schedule(tasks: &mut [Task]) {
    for t in tasks.iter_mut() {
        t.end = if t.milestone { t.start } else { t.end.max(t.start) };
    }
    for _ in 0..tasks.len() {
        let ends: std::collections::HashMap<u32, i64> = tasks.iter().map(|t| (t.id, t.end)).collect();
        let mut moved = false;
        for t in tasks.iter_mut().filter(|t| !t.phase) {
            if let Some(end) = t.after.and_then(|a| ends.get(&a)) {
                let first = end + i64::from(!t.milestone);
                if t.start < first {
                    t.end += first - t.start;
                    t.start = first;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    for i in 0..tasks.len() {
        if tasks[i].phase {
            let own = &tasks[held(tasks, i)];
            if let (Some(a), Some(b)) = (own.iter().map(|t| t.start).min(), own.iter().map(|t| t.end).max()) {
                (tasks[i].start, tasks[i].end) = (a, b);
            }
        }
    }
}

/// Whether `id` waits, by others or itself, for `on`.
fn waits(tasks: &[Task], id: u32, on: u32) -> bool {
    let mut at = Some(id);
    for _ in 0..=tasks.len() {
        match at {
            Some(a) if a == on => return true,
            Some(a) => at = tasks.iter().find(|t| t.id == a).and_then(|t| t.after),
            None => return false,
        }
    }
    true
}

/// How far `rows` are together, each weighing as many days as it takes.
fn together<'a>(app: &RustGisApp, rows: impl Iterator<Item = &'a Task>) -> f64 {
    let (mut got, mut all) = (0.0, 0.0);
    for t in rows.filter(|t| !t.phase) {
        let days = if t.milestone { 1.0 } else { (t.end - t.start + 1) as f64 };
        (got, all) = (got + days * f64::from(done(app, t)), all + days);
    }
    if all > 0.0 { got / all } else { 0.0 }
}

/// The plan in short: how far it is, how many tasks are late, and the next to end.
pub(crate) struct Standing {
    pub percent: f64,
    pub late: Vec<String>,
    pub next: Vec<(String, i64)>,
    pub ends: i64,
}

pub(crate) fn standing(app: &RustGisApp) -> Option<Standing> {
    let tasks = &app.ui.plan.tasks;
    let now = today();
    let open: Vec<&Task> = tasks.iter().filter(|t| !t.phase && done(app, t) < 100).collect();
    let mut next: Vec<(String, i64)> = open.iter().filter(|t| t.end >= now).map(|t| (t.name.clone(), t.end)).collect();
    next.sort_by_key(|t| t.1);
    Some(Standing {
        percent: together(app, tasks.iter()),
        late: open.iter().filter(|t| t.end < now).map(|t| t.name.clone()).collect(),
        next,
        ends: tasks.iter().map(|t| t.end).max()?,
    })
}

/// How a task stands, in a word or two.
fn stands(t: &Task, done: u8, now: i64) -> (String, bool) {
    let n = |d: i64| d.to_string();
    if done >= 100 {
        (tl!("Done").to_string(), false)
    } else if t.end < now {
        (fmt("{n} days late", &[("n", &n(now - t.end))]), true)
    } else if t.start > now {
        (fmt("In {n} days", &[("n", &n(t.start - now))]), false)
    } else {
        (fmt("{n} days left", &[("n", &n(t.end - now + 1))]), false)
    }
}

// ----------------------------------------------------------------------------- the ready plans

/// A ready plan's row: its name, its first week and how many (none for a milestone), and whether
/// it waits for the row before. A phase has no weeks.
type Ready = (&'static str, Option<(i64, i64)>, bool);

const RESEARCH: &[Ready] = &[
    ("Prepare", None, false),
    ("Question and objectives", Some((0, 2)), false),
    ("Read what is known", Some((0, 5)), false),
    ("Proposal and budget", Some((3, 3)), false),
    ("Permissions and ethics", Some((5, 3)), false),
    ("Collect", None, false),
    ("Existing maps and satellite images", Some((5, 3)), false),
    ("Questionnaire and pilot", Some((6, 2)), false),
    ("Fieldwork", Some((8, 4)), true),
    ("Clean the data", Some((12, 2)), true),
    ("Analyse", None, false),
    ("Maps", Some((14, 3)), true),
    ("Accuracy of the maps", Some((17, 1)), true),
    ("Statistics", Some((14, 4)), false),
    ("Write and share", None, false),
    ("First draft", Some((17, 5)), false),
    ("Comments and changes", Some((22, 2)), true),
    ("Data package", Some((23, 1)), false),
    ("Submit", Some((24, 0)), true),
];
const SURVEY: &[Ready] = &[
    ("Design", None, false),
    ("Objectives and indicators", Some((0, 1)), false),
    ("Sample", Some((1, 1)), true),
    ("Questionnaire", Some((1, 2)), false),
    ("Form on the phone", Some((3, 1)), true),
    ("Permissions and ethics", Some((1, 3)), false),
    ("Field", None, false),
    ("Train the interviewers", Some((4, 1)), true),
    ("Pilot", Some((5, 1)), true),
    ("Interviews", Some((6, 3)), true),
    ("Results", None, false),
    ("Clean the data", Some((9, 1)), true),
    ("Tables and maps", Some((10, 2)), true),
    ("Report", Some((11, 2)), false),
    ("Presentation of the results", Some((13, 0)), true),
];
const MAPPING: &[Ready] = &[
    ("Prepare", None, false),
    ("Area, classes and scale", Some((0, 1)), false),
    ("Satellite images and other data", Some((0, 2)), false),
    ("Map", None, false),
    ("Training samples", Some((2, 2)), true),
    ("Classification", Some((4, 1)), true),
    ("Correction by eye", Some((5, 2)), true),
    ("Check", None, false),
    ("Reference points", Some((6, 1)), false),
    ("Ground check", Some((7, 1)), true),
    ("Accuracy of the maps", Some((8, 1)), true),
    ("Deliver", None, false),
    ("Map layouts", Some((8, 1)), false),
    ("Report", Some((8, 2)), false),
    ("Hand over", Some((10, 0)), true),
];
pub(crate) const PLANS: [(&str, &[Ready]); 3] =
    [("Research Project", RESEARCH), ("Household Survey", SURVEY), ("Mapping Project", MAPPING)];

/// A ready plan from the day `from`.
pub(crate) fn ready(rows: &[Ready], from: i64) -> Vec<Task> {
    let mut out: Vec<Task> = Vec::new();
    for (i, (name, weeks, waits)) in rows.iter().enumerate() {
        let (at, n) = weeks.unwrap_or((0, 0));
        let before = out.iter().rev().find(|t| !t.phase).map(|t| t.id);
        let start = from + at * 7;
        out.push(Task {
            id: i as u32 + 1,
            name: tl!(name).to_string(),
            who: String::new(),
            start,
            // (To the Friday, where it starts on a Monday.)
            end: if n == 0 { start } else { start + n * 7 - 3 },
            done: 0,
            phase: weeks.is_none(),
            milestone: weeks.is_some_and(|w| w.1 == 0),
            after: before.filter(|_| *waits),
            count: None,
            note: String::new(),
        });
    }
    schedule(&mut out);
    out
}

fn new_id(tasks: &[Task]) -> u32 {
    tasks.iter().map(|t| t.id).max().unwrap_or(0) + 1
}

/// Puts a new row after the picked one (or last), and picks it.
fn add(st: &mut State, phase: bool, milestone: bool) {
    if st.tasks.len() >= MOST {
        return;
    }
    let at = st.picked.and_then(|p| st.tasks.iter().position(|t| t.id == p)).map_or(st.tasks.len(), |i| {
        // A phase goes after the one picked, whole.
        if phase { held(&st.tasks, i).end } else { i + 1 }
    });
    let start = at.checked_sub(1).and_then(|i| st.tasks.get(i)).map_or_else(today, |t| if t.phase { t.start } else { t.end + 1 });
    let id = new_id(&st.tasks);
    let name = if phase {
        tl!("New Phase")
    } else if milestone {
        tl!("New Milestone")
    } else {
        tl!("New Task")
    };
    let end = if phase || milestone { start } else { start + 4 };
    let t = Task {
        id,
        name: name.to_string(),
        who: String::new(),
        start,
        end,
        done: 0,
        phase,
        milestone,
        after: None,
        count: None,
        note: String::new(),
    };
    st.tasks.insert(at, t);
    st.picked = Some(id);
}

/// Adds tasks named `names` in a phase of their own at the end, a week each (those there already
/// are left).
pub(crate) fn add_named(app: &mut RustGisApp, phase: &str, names: &[String]) {
    let st = &mut app.ui.plan;
    let new: Vec<&String> = names.iter().filter(|n| !st.tasks.iter().any(|t| t.name == **n)).collect();
    if new.is_empty() {
        return;
    }
    st.picked = None;
    if !st.tasks.iter().any(|t| t.phase && t.name == phase) {
        add(st, true, false);
        if let Some(t) = st.tasks.last_mut() {
            t.name = phase.to_string();
        }
    }
    let from = today();
    for n in new {
        let i = st.tasks.iter().position(|t| t.phase && t.name == phase).unwrap_or(0);
        st.picked = st.tasks.get(held(&st.tasks, i).end.saturating_sub(1)).map(|t| t.id);
        add(st, false, false);
        if let Some(t) = st.picked.and_then(|p| st.tasks.iter_mut().find(|t| t.id == p)) {
            (t.name, t.start, t.end) = (n.clone(), from, from + 6);
        }
    }
    schedule(&mut st.tasks);
}

// ------------------------------------------------------------------------------- what goes out

/// The table for the Document and the Spreadsheet.
fn rows(app: &RustGisApp) -> Vec<Vec<String>> {
    let tasks = &app.ui.plan.tasks;
    let heads = ["Task", "Who", "Start", "End", "Days", "Done (%)", "Note"].map(|h| tl!(h).to_string()).to_vec();
    let mut out = vec![heads];
    for (i, t) in tasks.iter().enumerate() {
        let done = if t.phase { together(app, tasks[held(tasks, i)].iter()).round() as u8 } else { done(app, t) };
        let days = if t.milestone { 0 } else { t.end - t.start + 1 };
        let name = if t.phase { t.name.to_uppercase() } else { t.name.clone() };
        out.push(vec![name, t.who.clone(), said(t.start), said(t.end), days.to_string(), done.to_string(), t.note.clone()]);
    }
    out
}

/// The timeline, as a chart with its data.
fn chart(app: &RustGisApp) -> Value {
    let mut phase = String::new();
    let mut list = Vec::new();
    for t in &app.ui.plan.tasks {
        if t.phase {
            phase.clone_from(&t.name);
        } else {
            list.push(json!([t.name, said(t.start), said(t.end), phase, done(app, t).to_string()]));
        }
    }
    let mut c = json!({
        "kind": "gantt", "label": "Task", "x": "Start", "y": "End", "value": "Done", "title": tl!("Project Plan"), "most": 200,
        "table": {"name": "Plan", "heads": ["Task", "Start", "End", "Phase", "Done"], "rows": list},
    });
    if app.ui.plan.tasks.iter().any(|t| t.phase) {
        c["group"] = json!("Phase");
    }
    c
}

/// How the plan stands, in a sentence.
fn sentence(app: &RustGisApp) -> String {
    let Some(s) = standing(app) else { return String::new() };
    let mut out = fmt(
        "On {day} the work is {n}% done; it ends on {end}.",
        &[("day", &said(today())), ("n", &format!("{:.0}", s.percent)), ("end", &said(s.ends))],
    );
    if !s.late.is_empty() {
        out = format!("{out} {}", fmt("Late: {tasks}.", &[("tasks", &s.late.join(", "))]));
    }
    out
}

/// The tasks as a calendar file, which a phone's or a computer's calendar opens.
pub(crate) fn calendar(tasks: &[Task], title: &str) -> String {
    let plain = |t: &str| t.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(['\r', '\n'], "\\n");
    let date = |d: i64| said(d).replace('-', "");
    let stamp = format!("{}T000000Z", date(today()));
    let mut lines = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//KHGIS//Project Plan//EN".into()];
    lines.push(format!("X-WR-CALNAME:{}", plain(title)));
    for t in tasks.iter().filter(|t| !t.phase) {
        let more = [&t.who, &t.note].into_iter().filter(|s| !s.is_empty()).map(|s| plain(s)).collect::<Vec<_>>().join("\\n");
        lines.extend([
            "BEGIN:VEVENT".to_string(),
            format!("UID:khgis-plan-{}-{}", t.id, date(t.start)),
            format!("DTSTAMP:{stamp}"),
            format!("DTSTART;VALUE=DATE:{}", date(t.start)),
            format!("DTEND;VALUE=DATE:{}", date(t.end + 1)),
            format!("SUMMARY:{}", plain(&t.name)),
        ]);
        if !more.is_empty() {
            lines.push(format!("DESCRIPTION:{more}"));
        }
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    // Lines are folded at 75 bytes, between characters.
    let mut out = String::new();
    for l in lines {
        let mut n = 0;
        for c in l.chars() {
            if n + c.len_utf8() > 73 {
                out.push_str("\r\n ");
                n = 1;
            }
            out.push(c);
            n += c.len_utf8();
        }
        out.push_str("\r\n");
    }
    out
}

// -------------------------------------------------------------------------------- the project's

/// What the project keeps of it (none when there is no plan).
pub(crate) fn kept(app: &RustGisApp) -> Option<Value> {
    let t = &app.ui.plan.tasks;
    (!t.is_empty()).then(|| json!({"tasks": t}))
}

/// Keeps the plan with the project (when saved).
pub fn keep_in_project(app: &mut RustGisApp) {
    let v = kept(app);
    let settings = &mut app.session.project.tool_settings;
    match v {
        None => {
            settings.remove(KEY);
        }
        Some(v) => {
            settings.insert(KEY.to_string(), v);
        }
    }
}

/// The plan of the project now open.
pub fn follow_project(app: &mut RustGisApp) {
    let v = app.session.project.tool_settings.get(KEY).cloned().unwrap_or_default();
    let tasks: Vec<Task> =
        v["tasks"].as_array().into_iter().flatten().filter_map(|t| serde_json::from_value(t.clone()).ok()).take(MOST).collect();
    app.ui.plan = State { settled: tasks.clone(), tasks, ..State::default() };
}

// -------------------------------------------------------------------------------------- the tab

/// A phase's colour.
fn hue(k: usize) -> Color32 {
    const C: [(u8, u8, u8); 6] =
        [(0x2B, 0x7B, 0xBA), (0x3A, 0x9D, 0x6E), (0xD0, 0x7F, 0x2A), (0x8A, 0x63, 0xB5), (0xC2, 0x54, 0x6A), (0x4A, 0x95, 0xA5)];
    let (r, g, b) = C[k % C.len()];
    Color32::from_rgb(r, g, b)
}

/// The Project Plan tab, filling `ui`.
pub fn show(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(6.0, 1.0);
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            ui.spacing_mut().interact_size.y = 18.0;
            if app.ui.plan.tasks.is_empty() {
                empty(app, ui, &t);
            } else {
                bar(app, ui, &t);
                strip(app, ui, &t);
                grid(app, ui, &t);
            }
        });
    });
    after(app, ui);
}

/// Puts days in order after a change, and makes it one that can be undone once it is over.
fn after(app: &mut RustGisApp, ui: &Ui) {
    let st = &mut app.ui.plan;
    if st.tasks == st.settled {
        st.changed = None;
        return;
    }
    schedule(&mut st.tasks);
    let (now, busy) = ui.input(|i| (i.time, i.pointer.any_down()));
    let since = *st.changed.get_or_insert(now);
    if !busy && now - since > 0.8 {
        st.settle();
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
}

fn empty(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.add_space(10.0);
    ui.label(RichText::new(tl!("Project Plan")).size(16.0).strong());
    ui.label(RichText::new(tl!("Start from a ready plan, from today, or an empty one")).color(t.text_dim));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (name, rows) in PLANS {
            if ui.button(tl!(name)).clicked() {
                // From the Monday of this week (1 January 1970 was a Thursday).
                let now = today();
                app.ui.plan.tasks = ready(rows, now - (now + 3).rem_euclid(7));
            }
        }
        if ui.button(tl!("Empty")).clicked() {
            add(&mut app.ui.plan, false, false);
        }
        undo_buttons(app, ui);
    });
}

fn undo_buttons(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.plan;
    for (sign, tip, redo) in [("↶", "Undo", false), ("↷", "Redo", true)] {
        if ui.add_enabled(st.can_undo(redo), egui::Button::new(sign)).on_hover_text(tl!(tip)).clicked() {
            st.undo(redo);
        }
    }
}

/// The buttons.
fn bar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        let st = &mut app.ui.plan;
        if ui.button(tl!("+ Task")).clicked() {
            add(st, false, false);
        }
        if ui.button(tl!("+ Phase")).clicked() {
            add(st, true, false);
        }
        if ui.button(tl!("+ Milestone")).on_hover_text(tl!("A day something is ready or due")).clicked() {
            add(st, false, true);
        }
        ui.separator();
        undo_buttons(app, ui);
        ui.separator();
        let st = &mut app.ui.plan;
        for (v, name) in [(View::Both, "Both"), (View::Table, "Table"), (View::Timeline, "Timeline")] {
            ui.selectable_value(&mut st.view, v, tl!(name));
        }
        let mut people: Vec<String> = st.tasks.iter().flat_map(|t| t.who.split(',')).map(|w| w.trim().to_string()).collect();
        people.retain(|p| !p.is_empty());
        people.sort();
        people.dedup();
        if !people.contains(&st.who) {
            st.who.clear();
        }
        if !people.is_empty() {
            let now = if st.who.is_empty() { tl!("Everyone").to_string() } else { st.who.clone() };
            let r = egui::ComboBox::from_id_salt("plan_who").width(90.0).selected_text(now).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.who, String::new(), tl!("Everyone"));
                for p in people {
                    ui.selectable_value(&mut st.who, p.clone(), p);
                }
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Who")));
        }
        ui.menu_button(tl!("Send to ▾"), |ui| {
            let piece = Piece {
                from: From::Sheet(String::new()),
                title: tl!("Project Plan").to_string(),
                caption: sentence(app),
                chart: Some(chart(app)),
                tables: vec![(tl!("Tasks").to_string(), rows(app))],
            };
            plotsend::buttons(app, ui, &|| piece.clone());
            if ui.small_button(tl!("Calendar File")).on_hover_text(tl!("For a phone's or a computer's calendar (.ics)")).clicked() {
                let text = calendar(&app.ui.plan.tasks, &app.session.project.name);
                crate::document::save(app, "plan.ics", "ics", tl!("Calendar"), text.into_bytes());
                ui.close();
            }
        });
        ui.menu_button("…", |ui| {
            ui.label(RichText::new(tl!("Start again from a ready plan")).small().color(t.text_dim));
            for (name, rows) in PLANS {
                if ui.button(tl!(name)).clicked() {
                    let now = today();
                    app.ui.plan.tasks = ready(rows, now - (now + 3).rem_euclid(7));
                    (app.ui.plan.picked, app.ui.plan.span) = (None, None);
                    ui.close();
                }
            }
            if ui.button(tl!("Move the Whole Plan to Start Today")).clicked() {
                let st = &mut app.ui.plan;
                let by = today() - st.tasks.iter().filter(|t| !t.phase).map(|t| t.start).min().unwrap_or_else(today);
                for t in &mut st.tasks {
                    (t.start, t.end) = (t.start + by, t.end + by);
                }
                st.span = None;
                ui.close();
            }
        })
        .response
        .on_hover_text(tl!("More"));
    });
    if let Some(s) = standing(app) {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::ProgressBar::new(s.percent as f32 / 100.0).desired_width(120.0).desired_height(8.0));
            ui.label(RichText::new(format!("{:.0}%", s.percent)).small().strong());
            if !s.late.is_empty() {
                let n = fmt("{n} late", &[("n", &s.late.len().to_string())]);
                ui.label(RichText::new(n).small().color(t.red)).on_hover_text(s.late.join("\n"));
            }
            if let Some((name, end)) = s.next.first() {
                ui.label(RichText::new(fmt("Next: {task}, {day}", &[("task", name), ("day", &said(*end))])).small().color(t.text_dim));
            }
        });
    }
}

/// The picked row's other settings.
fn strip(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let layers: Vec<String> = app.session.map().layers.iter().filter(|l| !l.is_raster() && !l.graphics).map(|l| l.name.clone()).collect();
    let st = &mut app.ui.plan;
    let Some(i) = st.picked.and_then(|p| st.tasks.iter().position(|t| t.id == p)) else { return };
    let mut act: Option<&str> = None;
    egui::Frame::NONE.fill(t.input).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (sign, tip, what) in [("↑", "Up", "up"), ("↓", "Down", "down"), ("✕", "Remove", "remove")] {
                if ui.small_button(sign).on_hover_text(tl!(tip)).clicked() {
                    act = Some(what);
                }
            }
            let id = st.tasks[i].id;
            if st.tasks[i].phase {
                return;
            }
            // Those that don't wait for this one.
            let others: Vec<(u32, String)> =
                st.tasks.iter().filter(|o| !o.phase && !waits(&st.tasks, o.id, id)).map(|o| (o.id, o.name.clone())).collect();
            let task = &mut st.tasks[i];
            ui.label(RichText::new(tl!("After")).small());
            let now = task.after.and_then(|a| others.iter().find(|o| o.0 == a)).map_or(tl!("(nothing)").to_string(), |o| o.1.clone());
            let r = egui::ComboBox::from_id_salt("plan_after").width(130.0).truncate().selected_text(now).show_ui(ui, |ui| {
                ui.selectable_value(&mut task.after, None, tl!("(nothing)"));
                for (o, name) in others {
                    ui.selectable_value(&mut task.after, Some(o), name);
                }
            });
            r.response
                .on_hover_text(tl!("It starts when that one has ended, and moves with it"))
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("After")));
            if !task.milestone {
                ui.label(RichText::new(tl!("Count")).small());
                let mut c = task.count.clone().unwrap_or_default();
                let now = if c.layer.is_empty() { tl!("(by hand)").to_string() } else { c.layer.clone() };
                let r = egui::ComboBox::from_id_salt("plan_count").width(110.0).truncate().selected_text(now).show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.layer, String::new(), tl!("(by hand)"));
                    for l in layers {
                        ui.selectable_value(&mut c.layer, l.clone(), l);
                    }
                });
                r.response
                    .on_hover_text(tl!("Progress from a layer's records: interviews done of those planned"))
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Count")));
                if !c.layer.is_empty() {
                    ui.label(RichText::new(tl!("of")).small());
                    let r = ui.add(egui::DragValue::new(&mut c.of).range(1..=10_000_000));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!("How many are planned")));
                }
                task.count = (!c.layer.is_empty()).then_some(Count { of: c.of.max(1), ..c });
            }
            let r = ui.add(egui::TextEdit::singleline(&mut task.note).hint_text(tl!("Note")).desired_width(180.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Note")));
        });
    });
    match act {
        Some("remove") => {
            let gone = st.tasks.remove(i).id;
            for t in &mut st.tasks {
                t.after = t.after.filter(|a| *a != gone);
            }
            st.picked = st.tasks.get(i).or(st.tasks.last()).map(|t| t.id);
        }
        Some("up") if i > 0 => st.tasks.swap(i, i - 1),
        Some("down") if i + 1 < st.tasks.len() => st.tasks.swap(i, i + 1),
        _ => {}
    }
}

/// A date that opens a calendar to pick another.
fn date(ui: &mut Ui, r: Rect, id: egui::Id, d: &mut i64, month: &mut Option<(i32, u32)>, name: &str) {
    use crate::pluginpanel::{month_step, weekday};
    let btn = ui.put(r, egui::Button::new(RichText::new(said(*d)).size(11.5)).frame(false));
    btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", tl!(name), said(*d))));
    let own = Date::from_days(*d).map_or((2000, 1, 1), Date::ymd);
    let own = (own.0 as i32, own.1 as u32, own.2 as u32);
    if btn.clicked() {
        *month = Some((own.0, own.1));
    }
    egui::Popup::from_toggle_button_response(&btn).id(id).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let (y, m) = month.unwrap_or((own.0, own.1));
        ui.horizontal(|ui| {
            for (sign, tip, by) in [("◂", "Previous month", -1), ("▸", "Next month", 1)] {
                if ui.small_button(sign).on_hover_text(tl!(tip)).clicked() {
                    *month = Some(month_step(y, m, by));
                }
            }
            ui.label(RichText::new(format!("{y:04}-{m:02}")).strong());
            if ui.small_button(tl!("Today")).clicked() {
                *d = today();
                ui.close();
            }
        });
        egui::Grid::new(("plan_calendar", id)).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
            for w in [tl!("Mo"), tl!("Tu"), tl!("We"), tl!("Th"), tl!("Fr"), tl!("Sa"), tl!("Su")] {
                ui.label(RichText::new(w).size(10.5).weak());
            }
            ui.end_row();
            let first = weekday(y, m, 1);
            for _ in 0..first {
                ui.label("");
            }
            for k in 1..=31u32 {
                let Some(at) = Date::from_ymd(i64::from(y), i64::from(m), i64::from(k)) else { break };
                let b = egui::Button::selectable(own == (y, m, k), k.to_string()).min_size(vec2(24.0, 20.0));
                if ui.add(b).clicked() {
                    *d = i64::from(at.days());
                    ui.close();
                }
                if (first + k).is_multiple_of(7) {
                    ui.end_row();
                }
            }
        });
    });
}

/// The timeline's marks from `a` to `b` (days): the upper row's months or years, and the lower
/// row's days, weeks or months, by the room there is.
fn marks(a: f64, b: f64, per_day: f32) -> (Vec<(i64, String)>, Vec<(i64, String)>) {
    let (from, to) = (a.floor() as i64, b.ceil() as i64);
    let ymd = |d: i64| Date::from_days(d).map_or((1970, 1, 1), Date::ymd);
    let first_of = |y: i64, m: i64| Date::from_ymd(y, m, 1).map_or(0, |d| i64::from(d.days()));
    let months = |step: i64| {
        let (y, m, _) = ymd(from);
        let mut k = (y * 12 + m - 1).div_euclid(step) * step;
        let mut out = Vec::new();
        while out.len() < 400 {
            let (y, m) = (k.div_euclid(12), k.rem_euclid(12) + 1);
            let d = first_of(y, m);
            if d > to {
                break;
            }
            out.push((d, y, m));
            k += step;
        }
        out
    };
    let years = || months(12).into_iter().map(|(d, y, _)| (d, y.to_string())).collect::<Vec<_>>();
    let by_month = |step: i64| months(step).into_iter().map(|(d, _, m)| (d, format!("{m:02}"))).collect::<Vec<_>>();
    if per_day * 30.0 < 22.0 {
        let step = [3, 6, 12].into_iter().find(|s| per_day * 30.0 * *s as f32 >= 22.0).unwrap_or(12);
        return (years(), by_month(step));
    }
    if per_day * 7.0 < 20.0 {
        return (years(), by_month(1));
    }
    let up = months(1).into_iter().map(|(d, y, m)| (d, format!("{y}-{m:02}"))).collect();
    let step = if per_day < 16.0 { 7 } else { 1 };
    // Weeks from Mondays.
    let first = if step == 7 { from - (from + 3).rem_euclid(7) } else { from };
    let low = (0..).map(|k| first + k * step).take_while(|d| *d <= to).take(600).map(|d| (d, ymd(d).2.to_string())).collect();
    (up, low)
}

/// The rows, and their bars beside them.
fn grid(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let now = today();
    let dones: Vec<u8> = {
        let tasks = &app.ui.plan.tasks;
        (0..tasks.len())
            .map(|i| if tasks[i].phase { together(app, tasks[held(tasks, i)].iter()).round() as u8 } else { done(app, &tasks[i]) })
            .collect()
    };
    let counts: std::collections::HashMap<u32, usize> = app
        .ui
        .plan
        .tasks
        .iter()
        .filter_map(|t| Some((t.id, crate::dashboard::layer_named(app, &t.count.as_ref()?.layer)?.dataset.features.len())))
        .collect();
    let st = &mut app.ui.plan;
    let wide = ui.available_width();
    let view = if wide < 560.0 && st.view == View::Both { View::Timeline } else { st.view };
    let cells = view != View::Timeline;
    // The columns: name, who, start, end, done, how it stands.
    // (Beside a timeline in little room, without who and how it stands.)
    let more = view == View::Table || wide >= 840.0;
    let (who_w, stands_w) = if more { (80.0, 84.0) } else { (0.0, 0.0) };
    let rest = if cells { who_w + 74.0 + 74.0 + 44.0 + stands_w } else { 0.0 };
    let name_w = match view {
        View::Table => (wide - rest - 12.0).clamp(140.0, 420.0),
        View::Both => (wide * 0.5 - rest).clamp(130.0, 260.0),
        View::Timeline => (wide * 0.32).clamp(90.0, 220.0),
    };
    let left = name_w + rest;
    let line = view != View::Table;
    let time_w = (wide - left - 4.0).max(40.0);
    let (first, last) =
        (st.tasks.iter().map(|t| t.start).min().unwrap_or(now).min(now), st.tasks.iter().map(|t| t.end).max().unwrap_or(now).max(now));
    let fit = ((first - 3) as f64, time_w / (last - first + 8) as f32);
    let (from, per_day) = st.span.unwrap_or(fit);
    let (head, _) = ui.allocate_exact_size(vec2(wide, HEAD), Sense::hover());
    let body = Rect::from_min_max(pos2(head.min.x + left + 4.0, head.min.y), pos2(head.max.x, ui.max_rect().bottom()));
    let x = |d: f64| body.left() + ((d - from) as f32) * per_day;
    let p = ui.painter().clone();
    let small = FontId::proportional(10.5);
    let mut at = head.min.x + 4.0;
    for (name, w) in [("Task", name_w), ("Who", who_w), ("Start", 74.0), ("End", 74.0), ("Done", 44.0), ("", stands_w)] {
        if w > 0.0 && at + w <= head.min.x + left + 5.0 {
            p.text(pos2(at, head.bottom() - 9.0), Align2::LEFT_CENTER, tl!(name), small.clone(), t.text_dim);
        }
        at += w;
    }
    p.line_segment([head.left_bottom(), head.right_bottom()], Stroke::new(1.0, t.border));
    if line {
        let q = p.with_clip_rect(body.intersect(p.clip_rect()));
        // (Its upper row leaves room for the buttons.)
        let above = q.with_clip_rect(Rect::from_min_max(body.min, pos2(body.right() - TOOLS - 4.0, body.max.y)).intersect(q.clip_rect()));
        let (up, low) = marks(from, from + f64::from(time_w / per_day), per_day);
        // The month the view starts in stays named at its left.
        for (k, (d, text)) in up.iter().enumerate() {
            let next = up.get(k + 1).map_or(f32::INFINITY, |n| x(n.0 as f64));
            let wide = text.len() as f32 * 6.0;
            let px = x(*d as f64).max(body.left()).min(next - wide - 4.0);
            above.text(pos2(px + 3.0, head.top() + 9.0), Align2::LEFT_CENTER, text, small.clone(), t.text);
        }
        for (d, text) in low {
            q.text(pos2(x(d as f64) + 3.0, head.top() + 24.0), Align2::LEFT_CENTER, text, FontId::proportional(9.5), t.text_dim);
        }
    }
    let mut pan: Option<(f32, f32, Option<Pos2>)> = None;
    egui::ScrollArea::vertical().id_salt("plan_rows").auto_shrink([false, false]).show(ui, |ui| {
        let shown: Vec<usize> = (0..st.tasks.len())
            .filter(|i| {
                let has = |t: &Task| st.who.is_empty() || t.who.split(',').any(|w| w.trim() == st.who);
                let t = &st.tasks[*i];
                if t.phase { st.tasks[held(&st.tasks, *i)].iter().any(has) || st.who.is_empty() } else { has(t) }
            })
            .collect();
        let high = ROW * shown.len() as f32 + 6.0;
        let (area, _) = ui.allocate_exact_size(vec2(wide, high.max(ui.available_height() - 4.0)), Sense::hover());
        let p = ui.painter().clone();
        let bars = Rect::from_min_max(pos2(body.left(), area.top()), pos2(body.right(), area.bottom()));
        let q = p.with_clip_rect(bars.intersect(p.clip_rect()));
        if line {
            let r = ui.interact(bars, ui.scope_id().with("plan_ground"), Sense::click_and_drag());
            if r.clicked() {
                st.picked = None;
            }
            let (turn, zoom) = ui.input(|i| (i.smooth_scroll_delta.x, i.zoom_delta()));
            if r.dragged() {
                pan = Some((r.drag_delta().x, 1.0, None));
            } else if r.contains_pointer() && (turn != 0.0 || zoom != 1.0) {
                pan = Some((turn, zoom, r.hover_pos()));
            }
            let (up, low) = marks(from, from + f64::from(time_w / per_day), per_day);
            if per_day >= 5.0 {
                for d in from.floor() as i64..=(from + f64::from(time_w / per_day)).ceil() as i64 {
                    // Saturday and Sunday.
                    if (d + 3).rem_euclid(7) >= 5 {
                        let r = Rect::from_min_max(pos2(x(d as f64), area.top()), pos2(x(d as f64 + 1.0), area.bottom()));
                        q.rect_filled(r, 0.0, t.canvas);
                    }
                }
            }
            for (d, _) in low {
                q.line_segment([pos2(x(d as f64), area.top()), pos2(x(d as f64), area.bottom())], Stroke::new(0.5, t.border));
            }
            for (d, _) in up {
                q.line_segment([pos2(x(d as f64), area.top()), pos2(x(d as f64), area.bottom())], Stroke::new(1.0, t.border));
            }
        }
        let mut phase = 0usize;
        let mut hues: Vec<usize> = Vec::new();
        for t in &st.tasks {
            phase += usize::from(t.phase);
            hues.push(phase.saturating_sub(1));
        }
        let y = |k: usize| area.top() + ROW * (k as f32 + 0.5);
        // What waits for what.
        if line {
            for (k, i) in shown.iter().enumerate() {
                let task = &st.tasks[*i];
                let Some(b) = task.after.and_then(|a| shown.iter().position(|j| st.tasks[*j].id == a)) else { continue };
                let from = &st.tasks[shown[b]];
                let (x0, x1) = (x(from.end as f64 + 1.0), x(task.start as f64) + if task.milestone { per_day * 0.5 } else { 0.0 });
                let c = Stroke::new(1.0, t.border_strong);
                let turn = x0 + 4.0;
                let (y0, y1) = (y(b), y(k));
                let foot = if y1 > y0 { y1 - ROW * 0.5 } else { y1 + ROW * 0.5 };
                q.line(vec![pos2(x0, y0), pos2(turn, y0), pos2(turn, foot), pos2(x1 - 5.0, foot), pos2(x1 - 5.0, y1), pos2(x1, y1)], c);
                q.add(egui::Shape::convex_polygon(
                    vec![pos2(x1, y1), pos2(x1 - 4.0, y1 - 3.0), pos2(x1 - 4.0, y1 + 3.0)],
                    t.border_strong,
                    Stroke::NONE,
                ));
            }
        }
        for (k, i) in shown.iter().enumerate() {
            let i = *i;
            let row = Rect::from_min_size(pos2(area.left(), y(k) - ROW * 0.5), vec2(wide, ROW));
            if !ui.is_rect_visible(row) {
                continue;
            }
            let own = Rect::from_min_size(row.min, vec2(left, ROW));
            let task = &mut st.tasks[i];
            let color = hue(hues[i]);
            let pct = dones[i];
            if st.picked == Some(task.id) {
                p.rect_filled(own, 0.0, t.selection);
            }
            p.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(0.5, t.border));
            // The table's cells.
            let mut cx = row.left();
            let mut cell = |w: f32| {
                let r = Rect::from_min_size(pos2(cx, row.top() + 1.0), vec2(w, ROW - 2.0));
                cx += w;
                r.shrink2(vec2(2.0, 0.0))
            };
            let mut r = cell(name_w);
            if !task.phase {
                r.min.x += 12.0;
                p.rect_filled(Rect::from_min_size(pos2(r.min.x - 9.0, row.center().y - 3.0), vec2(6.0, 6.0)), 1.0, color);
            }
            let font = if task.phase { crate::theme::semibold(12.5) } else { FontId::proportional(12.0) };
            let e = ui.put(
                r,
                egui::TextEdit::singleline(&mut task.name)
                    .frame(egui::Frame::NONE)
                    .font(font)
                    .align(Align2::LEFT_CENTER)
                    .id_salt(("plan_name", task.id)),
            );
            e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Task")));
            if e.has_focus() {
                st.picked = Some(task.id);
            }
            if cells {
                let r = cell(who_w);
                if !task.phase && more {
                    let edit = egui::TextEdit::singleline(&mut task.who).frame(egui::Frame::NONE).font(FontId::proportional(11.5));
                    let e = ui.put(r, edit.align(Align2::LEFT_CENTER).id_salt(("plan_who", task.id)));
                    e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Who")));
                    if e.has_focus() {
                        st.picked = Some(task.id);
                    }
                }
                let (a, b) = (cell(74.0), cell(74.0));
                if task.phase {
                    for (r, d) in [(a, task.start), (b, task.end)] {
                        p.text(r.center(), Align2::CENTER_CENTER, said(d), FontId::proportional(11.0), t.text_dim);
                    }
                } else {
                    let before = task.start;
                    date(ui, a, ui.scope_id().with(("plan_start", task.id)), &mut task.start, &mut st.month, "Start");
                    // Its length stays.
                    task.end += task.start - before;
                    if !task.milestone {
                        date(ui, b, ui.scope_id().with(("plan_end", task.id)), &mut task.end, &mut st.month, "End");
                        task.end = task.end.max(task.start);
                    }
                }
                let r = cell(44.0);
                if task.phase || task.count.is_some() {
                    p.text(r.center(), Align2::CENTER_CENTER, format!("{pct}%"), FontId::proportional(11.0), t.text_dim);
                } else {
                    let e = ui.put(r, egui::DragValue::new(&mut task.done).range(0..=100).suffix("%").speed(1.0));
                    e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tl!("Done")));
                }
                let r = cell(stands_w);
                if !task.phase && more {
                    let (text, late) = stands(task, pct, now);
                    let c = if late { t.red } else { t.text_dim };
                    p.with_clip_rect(r.intersect(p.clip_rect())).text(
                        r.left_center() + vec2(4.0, 0.0),
                        Align2::LEFT_CENTER,
                        text,
                        FontId::proportional(10.5),
                        c,
                    );
                }
            }
            if !line {
                continue;
            }
            // Its bar.
            let mid = row.center().y;
            let (x0, x1) = (x(task.start as f64), x(task.end as f64 + 1.0));
            if task.phase {
                let r = Rect::from_min_max(pos2(x0, mid - 3.0), pos2(x1, mid + 2.0));
                q.rect_filled(r, 0.0, t.text_dim);
                for (e, s) in [(x0, 1.0), (x1, -1.0)] {
                    q.add(egui::Shape::convex_polygon(
                        vec![pos2(e, mid - 3.0), pos2(e + 5.0 * s, mid - 3.0), pos2(e, mid + 7.0)],
                        t.text_dim,
                        Stroke::NONE,
                    ));
                }
                continue;
            }
            let r = if task.milestone {
                Rect::from_center_size(pos2(x0 + per_day * 0.5, mid), vec2(13.0, 13.0))
            } else {
                Rect::from_min_max(pos2(x0, mid - 7.0), pos2(x1.max(x0 + 3.0), mid + 7.0))
            };
            let id = ui.scope_id().with(("plan_bar", task.id));
            let touch = ui.interact(r.expand2(vec2(3.0, 2.0)).intersect(bars), id, Sense::click_and_drag());
            touch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, &task.name));
            let late = pct < 100 && task.end < now;
            if task.milestone {
                let c = if late {
                    t.red
                } else if pct >= 100 {
                    t.green
                } else {
                    t.text
                };
                let h = 6.5;
                let m = r.center();
                q.add(egui::Shape::convex_polygon(
                    vec![m - vec2(0.0, h), m + vec2(h, 0.0), m + vec2(0.0, h), m - vec2(h, 0.0)],
                    c,
                    Stroke::NONE,
                ));
            } else {
                q.rect_filled(r, 3.0, color.gamma_multiply(0.38));
                let mut d = r;
                d.max.x = r.left() + r.width() * f32::from(pct) / 100.0;
                q.rect_filled(d, 3.0, color);
                if late {
                    q.rect_stroke(r, 3.0, Stroke::new(1.5, t.red), egui::StrokeKind::Outside);
                }
            }
            let note = match (&task.count, counts.get(&task.id)) {
                _ if task.milestone => task.name.clone(),
                (Some(c), Some(n)) => fmt("{n} of {all}", &[("n", &n.to_string()), ("all", &c.of.to_string())]),
                _ if view == View::Timeline => task.who.clone(),
                _ => String::new(),
            };
            let note = q.layout_no_wrap(note, FontId::proportional(10.0), t.text_dim);
            // Before the bar where there is no room after it.
            let beside = if r.right() + 6.0 + note.size().x > body.right() { r.left() - 6.0 - note.size().x } else { r.right() + 6.0 };
            q.galley(pos2(beside, mid - note.size().y * 0.5), note, t.text_dim);
            let near_end = |x: f32| !task.milestone && r.width() > 10.0 && x > r.right() - 6.0;
            if touch.hover_pos().is_some_and(|h| near_end(h.x)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            } else if touch.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if touch.clicked() {
                st.picked = Some(task.id);
            }
            if touch.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).map_or(r.left(), |o| o.x);
                st.drag = Some((task.id, if near_end(from) { Grip::End } else { Grip::Move }, task.start, task.end, from));
                st.picked = Some(task.id);
            }
            if touch.dragged()
                && let Some((id, grip, a, b, from)) = st.drag
                && id == task.id
                && let Some(now) = touch.interact_pointer_pos()
            {
                let by = ((now.x - from) / per_day).round() as i64;
                match grip {
                    Grip::Move => (task.start, task.end) = (a + by, b + by),
                    Grip::End => task.end = (b + by).max(task.start),
                }
            }
            if touch.drag_stopped() {
                st.drag = None;
            }
            let days = task.end - task.start + 1;
            touch.on_hover_text(format!(
                "{}\n{} – {} ({})\n{}% {}",
                task.name,
                said(task.start),
                said(task.end),
                fmt("{n} days", &[("n", &days.to_string())]),
                pct,
                task.note
            ));
        }
        if line {
            let a = x(now as f64 + 0.5);
            q.line_segment([pos2(a, area.top()), pos2(a, area.bottom())], Stroke::new(1.5, t.red));
        }
    });
    if line {
        let r = Rect::from_min_size(pos2(body.right() - TOOLS, head.top() - 1.0), vec2(TOOLS, 17.0));
        ui.painter().rect_filled(r, 3.0, t.pane);
        let mut tools = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
        tools.spacing_mut().item_spacing.x = 2.0;
        tools.spacing_mut().button_padding = vec2(4.0, 0.0);
        if tools.small_button(tl!("Fit")).on_hover_text(tl!("The whole plan")).clicked() {
            st.span = None;
        }
        let middle = f64::from(time_w / per_day) * 0.5;
        let at = |per: f32, st: &State| {
            let mid = st.span.map_or(from + middle, |s| s.0 + middle);
            (mid - f64::from(time_w / per) * 0.5, per)
        };
        if tools.small_button("+").on_hover_text(tl!("Zoom in")).clicked() {
            st.span = Some(at((per_day * 1.5).min(60.0), st));
        }
        if tools.small_button("−").on_hover_text(tl!("Zoom out")).clicked() {
            st.span = Some(at((per_day / 1.5).max(0.1), st));
        }
        if tools.small_button(tl!("Today")).clicked() {
            st.span = Some((now as f64 - f64::from(time_w / per_day) * 0.3, per_day));
        }
    }
    if let Some((by, zoom, at)) = pan {
        let per = (per_day * zoom).clamp(0.1, 60.0);
        // The day under the pointer stays there.
        let over = at.map_or(0.0, |p| p.x - body.left());
        st.span = Some((from + f64::from(over / per_day) - f64::from((over + by) / per), per));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ready_plan_keeps_its_order_and_moves_together() {
        // A Monday.
        let monday = Date::parse("2027-01-04").map_or(0, |d| i64::from(d.days()));
        for (name, rows) in PLANS {
            let t = ready(rows, monday);
            assert!(t[0].phase && t.len() == rows.len(), "{name}");
            for x in t.iter().filter(|x| !x.phase) {
                assert!(x.end >= x.start && (x.start + 3).rem_euclid(7) != 6, "{name}: {x:?}");
                if let Some(a) = x.after.and_then(|a| t.iter().find(|t| t.id == a)) {
                    assert!(x.start >= a.end, "{name}: {x:?} before {a:?}");
                }
            }
            // A phase runs from its first task's start to its last one's end.
            let own = &t[held(&t, 0)];
            assert_eq!((t[0].start, t[0].end), (own.iter().map(|t| t.start).min().unwrap(), own.iter().map(|t| t.end).max().unwrap()));
        }
        // Fieldwork ending later moves what waits for it, and what waits for that; never back.
        let mut t = ready(RESEARCH, monday);
        let at = |t: &[Task], n: &str| t.iter().position(|t| t.name == n).unwrap();
        let (field, clean, maps, stats) = (at(&t, "Fieldwork"), at(&t, "Clean the data"), at(&t, "Maps"), at(&t, "Statistics"));
        let (days, old) = (t[clean].end - t[clean].start, t[stats].clone());
        t[field].end += 30;
        schedule(&mut t);
        assert_eq!((t[clean].start, t[clean].end - t[clean].start), (t[field].end + 1, days));
        assert!(t[maps].start > t[clean].end && t[stats] == old);
        assert!(waits(&t, t[maps].id, t[field].id) && !waits(&t, t[field].id, t[maps].id));
    }

    #[test]
    fn a_plan_is_kept_undone_counted_and_sent() {
        let mut app = RustGisApp::with_sample();
        assert!(kept(&app).is_none() && standing(&app).is_none());
        let now = today();
        app.ui.plan.tasks = ready(SURVEY, now - 70);
        app.ui.plan.settle();
        let csv = "name,lon,lat\nA,104.9,11.5\nB,104.8,11.6\nC,104.7,11.7\n";
        app.run("layer.addDataText", json!({"fileName": "homes.csv", "text": csv, "name": "Homes"})).unwrap();
        let (name, n) = ("Homes".to_string(), 3);
        let at = app.ui.plan.tasks.iter().position(|t| t.name == "Interviews").unwrap();
        app.ui.plan.tasks[at].count = Some(Count { layer: name, of: n * 2 });
        assert_eq!(done(&app, &app.ui.plan.tasks[at]), 50);
        let s = standing(&app).unwrap();
        assert!(s.percent > 0.0 && !s.late.is_empty() && !s.next.is_empty(), "{:?}", s.late);
        // Kept as dates, and read back.
        let v = kept(&app).unwrap();
        assert_eq!(v["tasks"][1]["start"], said(now - 70));
        keep_in_project(&mut app);
        let tasks = app.ui.plan.tasks.clone();
        app.ui.plan.undo(false);
        assert!(app.ui.plan.tasks[at].count.is_none() && app.ui.plan.can_undo(true));
        app.ui.plan.undo(true);
        assert_eq!(app.ui.plan.tasks, tasks);
        follow_project(&mut app);
        assert_eq!(app.ui.plan.tasks, tasks);
        // What isn't ready yet becomes tasks, once.
        for _ in 0..2 {
            add_named(&mut app, "Before sharing", &["A title and the authors".into(), "Everything is saved".into()]);
        }
        assert_eq!(app.ui.plan.tasks.len(), tasks.len() + 3);
        // Its table, chart and calendar.
        let r = rows(&app);
        assert!(r.len() == app.ui.plan.tasks.len() + 1 && r[1][0] == "DESIGN" && r.iter().all(|x| x.len() == 7));
        let c = chart(&app);
        app.run("chart.plot", c).unwrap();
        let ics = calendar(&app.ui.plan.tasks, "ការស្រាវជ្រាវអំពីការប្រើប្រាស់ដីធ្លីនៅភ្នំពេញ, 2027");
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), app.ui.plan.tasks.iter().filter(|t| !t.phase).count());
        assert!(ics.lines().all(|l| l.len() <= 75) && ics.contains("\\, 2027"), "{ics}");
        // It draws, wide and narrow, each way.
        for (width, view) in [(1200.0, View::Both), (420.0, View::Both), (900.0, View::Table)] {
            app.ui.plan.view = view;
            app.ui.plan.picked = Some(app.ui.plan.tasks[at].id);
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(width, 600.0)).build_ui_state(
                move |ui, app: &mut RustGisApp| {
                    if !fonts {
                        crate::theme::install_fonts(ui.ctx(), &[], None);
                        fonts = true;
                        return;
                    }
                    show(app, ui);
                },
                app,
            );
            h.run_steps(3);
            app = std::mem::replace(h.state_mut(), RustGisApp::with_sample());
        }
    }

    #[test]
    fn the_timeline_is_marked_by_days_weeks_or_months() {
        let d = |t: &str| Date::parse(t).map_or(0.0, |d| f64::from(d.days()));
        let (up, low) = marks(d("2027-01-04"), d("2027-01-20"), 30.0);
        assert_eq!((up[0].1.as_str(), low[0].1.as_str(), low.len()), ("2027-01", "4", 17));
        let (_, low) = marks(d("2027-01-06"), d("2027-03-20"), 8.0);
        assert_eq!(low.iter().take(3).map(|l| l.1.as_str()).collect::<Vec<_>>(), ["4", "11", "18"]);
        let (up, low) = marks(d("2026-11-06"), d("2028-03-20"), 1.0);
        assert_eq!((up[0].1.as_str(), up[1].1.as_str(), low[0].1.as_str(), low[2].1.as_str()), ("2026", "2027", "11", "01"));
    }
}
