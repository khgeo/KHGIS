//! The Expression Builder, opened by the ε button beside an expression's box: the expression on
//! several lines with its result for a feature, and everything it can be made of, by group, with
//! a search and each entry's help: fields and their values, functions, operators, variables, the
//! expressions used before and those saved by name. The lists are the language's own catalogs
//! (`query::functions`, `VARS`, `Kw`), so what the language learns is listed too.

use egui::text::{CCursor, CCursorRange};
use egui::widgets::text_edit::TextEditState;
use egui::{Id, RichText, Ui, vec2};
use rustgis_engine::data::query::{self, Env, FuncGroup, Kw, VARS};
use rustgis_engine::data::{Dataset, Value};

use crate::completion::{byte_at, char_at};
use crate::exprcomplete::{Item, draw_help, field_ref, fields_key, shown};
use crate::theme::Tokens;

/// The expressions used before that are kept, and those saved by name.
const MAX_RECENT: usize = 12;
const MAX_SAVED: usize = 200;
/// The features a field's values are read from.
const VALUES_FROM: usize = 100_000;
/// The operators in the row under the box.
const OPERATORS: [&str; 14] = ["+", "-", "*", "/", "^", "||", "(", ")", "=", "<>", "<", ">", "AND", "OR"];

/// An operator, or a form to fill in: what it is called, what it writes, what it does.
type Form = (&'static str, &'static str, &'static str);
const FORMS: [Form; 13] = [
    ("+  -  *  /", "+", "Add, take away, multiply, divide; + also joins text"),
    ("%", "%", "What is left after dividing"),
    ("^", "^", "To the power of"),
    ("||", "||", "Joins text: name || ' ' || code"),
    ("=  <>  <  <=  >  >=", "=", "Equal, not equal, less, at most, more, at least"),
    ("AND", "AND", "True when both sides are true"),
    ("OR", "OR", "True when either side is true"),
    ("NOT", "NOT", "The opposite of a condition; also NOT LIKE, NOT IN, NOT BETWEEN"),
    ("IN", "IN ('a', 'b')", "Equal to one of the values in brackets"),
    ("LIKE", "LIKE '%text%'", "Text pattern, ignoring letter case: % matches any run of characters, _ one character"),
    ("BETWEEN", "BETWEEN 1 AND 10", "BETWEEN a AND b: at least a and at most b"),
    ("IS NULL", "IS NULL", "IS NULL, IS NOT NULL: whether the value is missing"),
    ("CASE", CASE, "Starts a choice: CASE WHEN … THEN … ELSE … END"),
];
const CASE: &str = "CASE\n  WHEN 1 = 1 THEN 'a'\n  WHEN 1 = 2 THEN 'b'\n  ELSE 'other'\nEND";

/// What a row of the list stands for.
#[derive(Clone, PartialEq)]
enum Entry {
    Of(Item),
    Form(Form),
    /// An expression used before.
    Recent(String),
    /// One saved: its name and text.
    Saved(String, String),
}

impl Entry {
    fn label(&self) -> String {
        match self {
            Entry::Of(Item::Field(name)) => name.clone(),
            Entry::Of(item) => shown(item).trim_end_matches("()").to_string(),
            Entry::Form(f) => f.0.to_string(),
            Entry::Recent(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Entry::Saved(name, _) => name.clone(),
        }
    }

    /// Whether it is what `find` (lower case) looks for: in its name, or in what it does.
    fn fits(&self, find: &str) -> bool {
        let has = |s: &str| s.to_lowercase().contains(find);
        has(&self.label())
            || match self {
                Entry::Of(Item::Function(f)) => has(f.description) || has(tl!(f.description)),
                Entry::Of(Item::Variable(i, _)) => VARS.get(*i).is_some_and(|v| has(v.description) || has(tl!(v.description))),
                Entry::Form(f) => has(f.2) || has(tl!(f.2)),
                Entry::Saved(_, text) => has(text),
                _ => false,
            }
    }
}

/// A field's values, as an expression writes them.
#[derive(Clone)]
struct Values {
    field: String,
    list: std::sync::Arc<Vec<String>>,
    /// Not all of the layer's features were read, or not all of the values can be written.
    some: bool,
}

/// The result shown, and what it was worked out from.
#[derive(Clone)]
struct Preview {
    of: (u64, usize, usize, u64),
    result: Result<Value, String>,
    /// Why the result is null, when an error made it so.
    because: Option<&'static str>,
}

/// The builder while it is open: one at a time.
#[derive(Clone)]
struct Builder {
    /// The box it writes for.
    of: Id,
    /// The last pass that box was drawn in: a box gone takes its builder with it.
    seen: u64,
    text: String,
    find: String,
    picked: Option<Entry>,
    row: usize,
    values: Option<Values>,
    preview: Option<Preview>,
    /// The name to save the expression by.
    name: String,
    /// The box takes the keyboard once.
    focus: bool,
    /// The layer it filters, when it was opened for that: its name, and how many features match
    /// the expression counted for.
    filter: Option<String>,
    matching: Option<((u64, usize, u64), usize)>,
}

fn open_id() -> Id {
    Id::unique("expression_builder")
}

fn recent_id() -> Id {
    Id::unique("expression_builder_recent")
}

fn saved_id() -> Id {
    Id::unique("expression_builder_saved")
}

/// The ε button of the expression box `of`, which holds `text` over `ds`, and its builder while
/// it is open. Gives the expression written there once OK is pressed.
pub(crate) fn button(ui: &mut Ui, of: Id, text: &str, ds: Option<&Dataset>) -> Option<String> {
    let r = ui
        .add(egui::Button::new(RichText::new("ε").strong()).min_size(vec2(22.0, 20.0)))
        .on_hover_text(tl!("Expression Builder: fields, values, functions and a preview"));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Expression Builder")));
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    if r.clicked() {
        open(&ctx, of, text, None);
    }
    match step(&ctx, of, pass, ds) {
        Step::Done(text) => text,
        _ => None,
    }
}

/// Opens the builder for `of`, holding `text`; for `filter`, as the filter of the layer so named.
pub(crate) fn open(ctx: &egui::Context, of: Id, text: &str, filter: Option<String>) {
    let b = Builder {
        of,
        seen: ctx.cumulative_pass_nr(),
        text: text.to_string(),
        find: String::new(),
        picked: None,
        row: 0,
        values: None,
        preview: None,
        name: String::new(),
        focus: true,
        filter,
        matching: None,
    };
    ctx.data_mut(|d| d.insert_temp(open_id(), b));
}

/// What a frame of the builder came to.
pub(crate) enum Step {
    /// It isn't open for the box asked about.
    Closed,
    Open,
    /// Done with: the expression with OK, nothing with Cancel.
    Done(Option<String>),
}

/// Draws the builder when it is open for `of`.
pub(crate) fn step(ctx: &egui::Context, of: Id, pass: u64, ds: Option<&Dataset>) -> Step {
    let Some(mut b) = ctx.data(|d| d.get_temp::<Builder>(open_id())).filter(|b| b.of == of && pass <= b.seen + 3) else {
        return Step::Closed;
    };
    b.seen = pass;
    match window(ctx, &mut b, ds) {
        None => {
            ctx.data_mut(|d| d.insert_temp(open_id(), b));
            Step::Open
        }
        Some(ok) => {
            ctx.data_mut(|d| d.remove::<Builder>(open_id()));
            let text = ok.then(|| b.text.trim().to_string());
            if let Some(text) = text.as_ref().filter(|t| !t.is_empty()) {
                remember(ctx, text);
            }
            Step::Done(text)
        }
    }
}

/// Puts `text` first of the expressions used before.
fn remember(ctx: &egui::Context, text: &str) {
    ctx.data_mut(|d| {
        let mut all: Vec<String> = d.get_persisted(recent_id()).unwrap_or_default();
        all.retain(|t| t != text);
        all.insert(0, text.to_string());
        all.truncate(MAX_RECENT);
        d.insert_persisted(recent_id(), all);
    });
}

/// The window: whether it is done with, and by OK.
fn window(ctx: &egui::Context, b: &mut Builder, ds: Option<&Dataset>) -> Option<bool> {
    let screen = ctx.content_rect();
    let size = vec2((screen.width() - 32.0).clamp(260.0, 780.0), (screen.height() - 90.0).clamp(240.0, 480.0));
    let (mut open, mut done) = (true, None);
    let title = b.filter.as_ref().map_or_else(
        || tl!("Expression Builder").to_string(),
        |l| crate::i18n::fmt("Filter: {layer}", &[("layer", &crate::theme::clip(l))]),
    );
    egui::Window::new(title)
        .id(Id::unique("expression_builder_window"))
        .order(egui::Order::Foreground)
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(size)
        .min_size(vec2(size.x.min(420.0), size.y.min(300.0)))
        .max_size(screen.size() - vec2(16.0, 60.0))
        .default_pos(screen.center() - size / 2.0 - vec2(0.0, 16.0))
        .show(ctx, |ui| done = body(ui, b, ds));
    if open { done } else { Some(false) }
}

fn body(ui: &mut Ui, b: &mut Builder, ds: Option<&Dataset>) -> Option<bool> {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
    let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    // The line and the buttons under it: less, and the window would grow to fit them each frame.
    let under = ui.spacing().interact_size.y.max(24.0) + 26.0;
    let (w, h) = (ui.available_width(), (ui.available_height() - under).max(180.0));
    let gap = ui.spacing().item_spacing.x * 2.0 + 6.0;
    let top = egui::Layout::top_down(egui::Align::Min);
    if w >= 600.0 {
        let rest = w - gap;
        let (left, mid) = ((rest * 0.42).floor(), (rest * 0.27).floor());
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(left, h), top, |ui| writing(ui, b, ds, &t, h));
            ui.allocate_ui_with_layout(vec2(mid, h), top, |ui| list(ui, b, ds, h));
            ui.allocate_ui_with_layout(vec2(rest - left - mid, h), top, |ui| help(ui, b, ds, &t, h));
        });
    } else {
        // A narrow window (a phone): the box over the list and its help, side by side.
        let up = (h * 0.5).floor();
        ui.allocate_ui_with_layout(vec2(w, up), top, |ui| writing(ui, b, ds, &t, up));
        let half = ((w - gap / 2.0) * 0.5).floor();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(half, h - up), top, |ui| list(ui, b, ds, h - up));
            ui.allocate_ui_with_layout(vec2(half, h - up), top, |ui| help(ui, b, ds, &t, h - up));
        });
    }
    ui.separator();
    let reads = b.text.trim().is_empty() || b.preview.as_ref().is_none_or(|p| p.result.is_ok());
    ui.horizontal(|ui| {
        if ui.add_enabled(!b.text.is_empty(), egui::Button::new(tl!("Clear"))).clicked() {
            b.text.clear();
            b.focus = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ok = ui.add_enabled(reads, egui::Button::new(tl!("OK"))).clicked();
            if ok || (enter && reads) {
                return Some(true);
            }
            ui.button(tl!("Cancel")).clicked().then_some(false)
        })
        .inner
    })
    .inner
}

/// The box, the operators, and the result for a feature.
fn writing(ui: &mut Ui, b: &mut Builder, ds: Option<&Dataset>, t: &Tokens, h: f32) {
    let id = edit_id();
    let under = 96.0;
    let row = ui.text_style_height(&egui::TextStyle::Monospace).max(1.0);
    let rows = ((h - under - 10.0) / row).floor().clamp(3.0, 40.0) as usize;
    egui::ScrollArea::vertical().id_salt("builder_text").max_height(h - under).min_scrolled_height(h - under).show(ui, |ui| {
        let r = crate::exprcomplete::expr_edit_lines(ui, id, &mut b.text, ds, |text| {
            egui::TextEdit::multiline(text)
                .hint_text(tl!("Type an expression, or double-click an entry of the list"))
                .char_limit(query::MAX_LEN)
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace)
        });
        if std::mem::take(&mut b.focus) {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(b.text.chars().count()))));
            state.store(ui.ctx(), id);
            r.request_focus();
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for op in OPERATORS {
            if ui.small_button(RichText::new(op).monospace()).clicked() {
                insert(ui, b, op);
            }
        }
    });
    let Some(ds) = ds else { return };
    result(ui, b, ds, t);
}

fn edit_id() -> Id {
    Id::unique("expression_builder_text")
}

fn result(ui: &mut Ui, b: &mut Builder, ds: &Dataset, t: &Tokens) {
    let n = ds.features.len();
    b.row = b.row.min(n.saturating_sub(1));
    ui.horizontal(|ui| {
        let which = ui.label(tl!("Feature"));
        if ui.add_enabled(b.row > 0, egui::Button::new("◀").small()).on_hover_text(tl!("The feature before")).clicked() {
            b.row -= 1;
        }
        let mut at = b.row + 1;
        if ui.add_enabled(n > 0, egui::DragValue::new(&mut at).range(1..=n.max(1))).labelled_by(which.id).changed() {
            b.row = at.saturating_sub(1);
        }
        if ui.add_enabled(b.row + 1 < n, egui::Button::new("▶").small()).on_hover_text(tl!("The next feature")).clicked() {
            b.row += 1;
        }
        // What it is called, by its first text field that isn't empty.
        let name = ds.fields.iter().enumerate().filter(|(_, f)| f.ty == rustgis_engine::data::FieldType::Text);
        let name = name.map(|(i, _)| ds.value(b.row, i).to_string()).find(|s| !s.trim().is_empty());
        if let Some(name) = name.filter(|_| n > 0) {
            ui.add(egui::Label::new(RichText::new(name).weak()).truncate());
        }
    });
    let text = b.text.trim();
    if text.is_empty() {
        b.preview = None;
        return;
    }
    // Worked out once for the text, feature and data: a whole layer's figure reads every feature.
    let of = (egui::util::hash(text), b.row, n, fields_key(ds));
    if b.preview.as_ref().is_none_or(|p| p.of != of) {
        let (result, because) = match query::parse_fields(text, ds) {
            Ok(_) if n == 0 => (Ok(Value::Null), None),
            Ok(e) => {
                let (v, fault) = query::value_or_fault(&e, ds, b.row, &Env::default());
                (Ok(v), fault.map(|f| f.describe()))
            }
            Err(e) => (Err(e), None),
        };
        b.preview = Some(Preview { of, result, because });
    }
    let count = b.filter.is_some().then(|| matching(b, ds)).flatten();
    let Some(p) = &b.preview else { return };
    if let Some(count) = count {
        ui.label(crate::i18n::fmt("{count} of {n} features match", &[("count", &count.to_string()), ("n", &n.to_string())]));
        return;
    }
    match &p.result {
        // Not while a word is still being chosen from the list.
        Err(_) if crate::exprcomplete::offering(ui, edit_id()) => {}
        Err(e) => {
            ui.label(RichText::new(crate::i18n::fmt("Invalid: {error}", &[("error", e)])).small().color(t.red));
        }
        Ok(v) => {
            ui.horizontal(|ui| {
                ui.label(tl!("Result"));
                let written = match v {
                    Value::Null => "NULL".to_string(),
                    Value::Text(s) => format!("'{s}'"),
                    v => v.to_string(),
                };
                if let Value::Text(s) = v
                    && let Some(c) = s.starts_with('#').then(|| egui::Color32::from_hex(s).ok()).flatten()
                {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 14.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 3.0, c);
                }
                ui.add(egui::Label::new(RichText::new(written).monospace().color(t.green)).truncate());
                if let Some(because) = p.because {
                    ui.label(RichText::new(tl!(because)).small().weak());
                }
            });
        }
    }
}

/// How many features the filter being written matches, counted once for its text and data; `None`
/// while it doesn't read, and of a layer only partly at hand.
fn matching(b: &mut Builder, ds: &Dataset) -> Option<usize> {
    if ds.windowed {
        return None;
    }
    let text = b.text.trim();
    let of = (egui::util::hash(text), ds.features.len(), fields_key(ds));
    if b.matching.is_none_or(|(was, _)| was != of) {
        let e = query::parse(text, ds).ok()?;
        b.matching = Some((of, (0..ds.features.len()).filter(|&r| query::eval(&e, ds, r)).count()));
    }
    b.matching.map(|(_, n)| n)
}

/// The groups of the list, each with its entries.
fn groups(ctx: &egui::Context, ds: Option<&Dataset>) -> Vec<(&'static str, Vec<Entry>)> {
    let mut out = Vec::new();
    if let Some(ds) = ds {
        // A field an earlier one shadows (`name` after `Name`) can't be read.
        let mut seen = std::collections::HashSet::new();
        let fields = ds.fields.iter().filter(|f| seen.insert(f.name.to_ascii_lowercase()));
        out.push(("Fields and Values", fields.map(|f| Entry::Of(Item::Field(f.name.clone()))).collect()));
    }
    for g in FuncGroup::ALL {
        let mut of: Vec<Entry> = query::functions().filter(|f| f.func.group() == *g).map(|f| Entry::Of(Item::Function(f))).collect();
        if *g == FuncGroup::Conditionals {
            of.extend(FORMS.iter().filter(|f| f.0 == Kw::Case.word()).map(|f| Entry::Form(*f)));
        }
        of.sort_by_key(Entry::label);
        out.push((g.label(), of));
    }
    out.push(("Operators", FORMS.iter().filter(|f| f.0 != Kw::Case.word()).map(|f| Entry::Form(*f)).collect()));
    let vars = VARS.iter().enumerate().filter_map(|(i, v)| Some(Entry::Of(Item::Variable(i, v.names.first().copied()?))));
    out.push(("Variables", vars.collect()));
    let (recent, saved) = ctx.data_mut(|d| {
        (
            d.get_persisted::<Vec<String>>(recent_id()).unwrap_or_default(),
            d.get_persisted::<Vec<(String, String)>>(saved_id()).unwrap_or_default(),
        )
    });
    out.push(("My Expressions", saved.into_iter().map(|(n, t)| Entry::Saved(n, t)).collect()));
    out.push(("Recent", recent.into_iter().map(Entry::Recent).collect()));
    out
}

fn list(ui: &mut Ui, b: &mut Builder, ds: Option<&Dataset>, h: f32) {
    ui.add(egui::TextEdit::singleline(&mut b.find).hint_text(tl!("Search")).desired_width(f32::INFINITY));
    let find = b.find.trim().to_lowercase();
    let mut put = None;
    egui::ScrollArea::vertical().id_salt("builder_list").max_height(h - 30.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (name, entries) in groups(ui.ctx(), ds) {
            let shown: Vec<Entry> = entries.into_iter().filter(|e| find.is_empty() || e.fits(&find)).collect();
            if shown.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(tl!(name))
                .id_salt(("builder_group", name))
                .default_open(name == "Fields and Values")
                .open((!find.is_empty()).then_some(true))
                .show(ui, |ui| {
                    for e in shown {
                        let on = b.picked.as_ref() == Some(&e);
                        let r = ui.add(egui::Button::selectable(on, e.label()).truncate());
                        if r.double_clicked() {
                            put = Some(e.clone());
                        }
                        if r.clicked() && !on {
                            b.picked = Some(e);
                        }
                    }
                });
        }
    });
    if let Some(e) = put {
        insert_entry(ui, b, &e);
    }
}

fn help(ui: &mut Ui, b: &mut Builder, ds: Option<&Dataset>, t: &Tokens, h: f32) {
    egui::Frame::new().fill(t.pane_header).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
        let (w, h) = (ui.available_width(), h - 16.0);
        ui.set_min_size(vec2(w, h));
        ui.set_max_size(vec2(w, h));
        let Some(e) = b.picked.clone() else {
            ui.label(RichText::new(tl!("Pick an entry to see what it does. Double-click puts it in the expression.")).weak());
            save_row(ui, b);
            return;
        };
        if ui.button(tl!("Insert")).clicked() {
            insert_entry(ui, b, &e);
        }
        match &e {
            Entry::Of(item) => {
                draw_help(ui, item, ds, w);
                if let (Item::Function(f), Some(ds)) = (item, ds) {
                    let gives = query::parse_fields(f.example, ds).ok().map(|e| query::value(&e, ds, b.row, &Env::default()));
                    // An aggregate's example is worked out only when asked for, being over the layer.
                    let gives = gives.filter(|v| !v.is_null() && f.func.group() != FuncGroup::Aggregates);
                    if let Some(v) = gives {
                        ui.label(RichText::new(format!("= {v}")).monospace().small());
                    }
                }
                if let (Item::Field(name), Some(ds)) = (item, ds) {
                    values(ui, b, name, ds, h);
                }
            }
            Entry::Form(f) => {
                ui.label(RichText::new(f.1).monospace());
                ui.label(tl!(f.2));
            }
            Entry::Recent(text) => {
                ui.label(RichText::new(text).monospace().small());
                save_row(ui, b);
            }
            Entry::Saved(name, text) => {
                ui.label(RichText::new(name).strong());
                ui.label(RichText::new(text).monospace().small());
                if ui.button(tl!("Delete")).clicked() {
                    ui.ctx().data_mut(|d| {
                        let mut all: Vec<(String, String)> = d.get_persisted(saved_id()).unwrap_or_default();
                        all.retain(|(n, _)| n != name);
                        d.insert_persisted(saved_id(), all);
                    });
                    b.picked = None;
                }
            }
        }
    });
}

/// Keeps the expression written under a name, for another layer or another day.
fn save_row(ui: &mut Ui, b: &mut Builder) {
    let text = b.text.trim().to_string();
    if text.is_empty() {
        return;
    }
    ui.add_space(8.0);
    ui.label(tl!("Keep this expression as"));
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 56.0).max(60.0);
        ui.add(egui::TextEdit::singleline(&mut b.name).hint_text(tl!("Name")).desired_width(width));
        let name = b.name.trim().to_string();
        if ui.add_enabled(!name.is_empty(), egui::Button::new(tl!("Save"))).clicked() {
            ui.ctx().data_mut(|d| {
                let mut all: Vec<(String, String)> = d.get_persisted(saved_id()).unwrap_or_default();
                all.retain(|(n, _)| *n != name);
                all.push((name.clone(), text.clone()));
                all.sort_by_key(|(n, _)| n.to_lowercase());
                all.truncate(MAX_SAVED);
                d.insert_persisted(saved_id(), all);
            });
            b.name.clear();
            b.picked = Some(Entry::Saved(name, text));
        }
    });
}

/// The values field `name` holds: a double-click puts one in the expression.
fn values(ui: &mut Ui, b: &mut Builder, name: &str, ds: &Dataset, h: f32) {
    let Some(field) = ds.field_index(name) else { return };
    let mut most = None;
    ui.horizontal(|ui| {
        if ui.button(tl!("All Values")).clicked() {
            most = Some(VALUES_FROM);
        }
        if ui.button(tl!("10 Samples")).clicked() {
            most = Some(10);
        }
    });
    if let Some(most) = most {
        let got = query::field_values(ds, field, most);
        let some = got.read < got.of || got.left_out > 0 || ds.windowed;
        let list = std::sync::Arc::new(got.values.into_iter().map(|v| v.written).collect());
        b.values = Some(Values { field: name.to_string(), list, some });
    }
    let Some(v) = b.values.clone().filter(|v| v.field == name) else { return };
    let count = crate::i18n::fmt("{n} values", &[("n", &v.list.len().to_string())]);
    ui.label(RichText::new(if v.some { format!("{count} ({})", tl!("of a part of the features")) } else { count }).small().weak());
    let row = ui.spacing().interact_size.y.max(18.0);
    let room = (h - 150.0).max(row * 3.0);
    let mut put = None;
    egui::ScrollArea::vertical().id_salt("builder_values").max_height(room).auto_shrink([false, true]).show_rows(
        ui,
        row,
        v.list.len(),
        |ui, rows| {
            for value in v.list.get(rows).unwrap_or_default() {
                if ui.add(egui::Button::selectable(false, value).truncate().min_size(vec2(0.0, row))).double_clicked() {
                    put = Some(value.clone());
                }
            }
        },
    );
    if let Some(value) = put {
        insert(ui, b, &value);
    }
}

fn insert_entry(ui: &Ui, b: &mut Builder, e: &Entry) {
    let text = match e {
        Entry::Of(Item::Field(name)) => field_ref(name),
        Entry::Of(Item::Function(f)) => format!("{}()", f.name),
        Entry::Of(item) => shown(item),
        Entry::Form(f) => f.1.to_string(),
        Entry::Recent(text) | Entry::Saved(_, text) => text.clone(),
    };
    // Between a call's brackets, when it takes something.
    let back = usize::from(matches!(e, Entry::Of(Item::Function(f)) if f.max > 0));
    put_at_cursor(ui, b, &text, back);
}

fn insert(ui: &Ui, b: &mut Builder, word: &str) {
    put_at_cursor(ui, b, word, 0);
}

/// Puts `word` over what is selected in the box, or at its cursor, a space between it and the
/// words beside it, and the cursor `back` from its end; the box takes the keyboard again.
fn put_at_cursor(ui: &Ui, b: &mut Builder, word: &str, back: usize) {
    let id = edit_id();
    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let len = b.text.chars().count();
    let was = state.cursor.char_range().unwrap_or(CCursorRange::one(CCursor::new(len)));
    let (from, to) = (was.primary.index.0.min(was.secondary.index.0).min(len), was.primary.index.0.max(was.secondary.index.0).min(len));
    let (Some(start), Some(end)) = (byte_at(&b.text, from), byte_at(&b.text, to)) else { return };
    let spaced = |c: Option<char>, bracket: char| c.is_none_or(|c| c.is_whitespace() || c == bracket);
    let before = from.checked_sub(1).and_then(|i| char_at(&b.text, i));
    let lead = if spaced(before, '(') || word == ")" { "" } else { " " };
    let after = char_at(&b.text, to);
    let trail = if spaced(after, ')') && (after.is_some() || back > 0) || matches!(after, Some(',')) || word == "(" { "" } else { " " };
    if b.text.chars().count() - (to - from) + word.chars().count() + 2 > query::MAX_LEN {
        return;
    }
    let mut undoer = state.undoer();
    undoer.add_undo(&(was, b.text.clone()));
    state.set_undoer(undoer);
    b.text.replace_range(start..end, &format!("{lead}{word}{trail}"));
    let at = from + lead.len() + word.chars().count() - back + if back > 0 { 0 } else { trail.len() };
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use rustgis_engine::data::{Field, FieldType, GeometryType};

    fn places() -> Dataset {
        let mut d = Dataset::new("t", GeometryType::None, vec![Field::new("name", FieldType::Text), Field::new("pop", FieldType::Integer)]);
        for (n, p) in [("Kandal", 10), ("Takeo", 30)] {
            d.push(None, vec![Value::Text(n.into()), Value::Int(p)]);
        }
        d
    }

    /// The ε button opens the builder; a double-clicked entry goes in at the cursor, the result
    /// shows for the feature chosen, and OK gives the expression.
    #[test]
    fn an_expression_is_built_from_the_list() {
        let ds = places();
        let of = Id::unique("builder_test");
        let mut h = egui_kittest::Harness::builder().with_size(vec2(900.0, 640.0)).allow_missing_glyphs().build_ui_state(
            move |ui, built: &mut Vec<String>| {
                if let Some(text) = button(ui, of, "pop / ", Some(&ds)) {
                    built.push(text);
                }
            },
            Vec::new(),
        );
        h.run();
        h.get_by_label("Expression Builder").click();
        h.run_steps(4);
        // Found by what it does, and put in with its brackets, the cursor between them.
        let b = |h: &egui_kittest::Harness<'_, Vec<String>>| h.ctx.data(|d| d.get_temp::<Builder>(open_id())).unwrap();
        let mut now = b(&h);
        now.find = "total of x".into();
        h.ctx.data_mut(|d| d.insert_temp(open_id(), now));
        h.run_steps(3);
        assert!(h.query_by_label("upper").is_none(), "only what fits the search");
        h.get_by_label("sum").click();
        h.run_steps(2);
        h.get_by_label("Insert").click();
        h.run_steps(3);
        h.event(egui::Event::Text("pop".into()));
        h.run_steps(3);
        assert_eq!(b(&h).text, "pop / sum(pop)");
        assert_eq!(b(&h).preview.unwrap().result, Ok(Value::Float(0.25)));
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert_eq!(h.state(), &["pop / sum(pop)".to_string()]);
        assert!(h.query_by_label("Insert").is_none(), "closed");
        assert_eq!(h.ctx.data_mut(|d| d.get_persisted::<Vec<String>>(recent_id())), Some(vec!["pop / sum(pop)".to_string()]));
    }
}
