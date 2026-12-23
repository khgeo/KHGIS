//! Two folds under the Spreadsheet's toolbar and the attribute table's header: To Map, which makes
//! points, lines and polygons of the coordinates in the rows (`table.toShapes`), and Join, which
//! brings another table's columns by a name or code both have (`table.join`). Everything is chosen
//! already, told from the values: the user looks, changes what is wrong, and clicks.

use egui::{RichText, Ui};
use rustgis_engine::cmd::fromtable::{self, Guess, Match, Rows};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::i18n::fmt;
use crate::theme::Tokens;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Which {
    ToMap,
    Join,
}

/// A table as this is shown for: a sheet of the Spreadsheet, a layer or a standalone table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum From {
    Sheet(String),
    Layer(String),
    Table(String),
}

impl From {
    fn name(&self) -> &str {
        match self {
            From::Sheet(n) | From::Layer(n) | From::Table(n) => n,
        }
    }

    /// It as a command's parameters name it: a sheet by its text.
    fn params(&self, app: &mut RustGisApp) -> Value {
        match self {
            From::Layer(n) => json!({"layer": n}),
            From::Table(n) => json!({"table": n}),
            From::Sheet(_) => {
                let r = rows(app, self);
                let all: Vec<Vec<String>> = std::iter::once(r.heads).chain(r.rows).collect();
                json!({"text": crate::sheet::to_csv(&all)})
            }
        }
    }
}

/// The project's state, and the workbook's, something was told at.
type At = (u64, u64, u64);

#[derive(Default)]
pub struct State {
    /// The fold open, and on which table.
    open: Option<(Which, From)>,
    at: Option<At>,
    heads: Vec<String>,
    // To Map.
    told: Guess,
    name: String,
    order: usize,
    off: [bool; 3],
    // Join.
    into: Option<From>,
    with: Option<From>,
    by: String,
    theirs: String,
    found: Option<Match>,
    their_heads: Vec<String>,
    /// The columns not to bring.
    leave: std::collections::BTreeSet<String>,
    update: bool,
    /// What the last run said.
    said: Option<(bool, String)>,
}

const ORDERS: [(&str, &str); 4] =
    [("auto", "Automatic"), ("id", "By number (P1, P2, P10)"), ("row", "As the rows are"), ("around", "Around the middle")];

const SYSTEMS: [(u32, &str); 4] =
    [(32648, "UTM 48N (WGS 84)"), (32647, "UTM 47N (WGS 84)"), (4326, "Longitude, latitude"), (3148, "UTM 48N (Indian 1960)")];

fn now(app: &RustGisApp) -> At {
    (app.session.opened, app.session.revision, app.ui.sheet.book.generation)
}

/// The rows of `from`, a sheet's values whole however few decimals its cells show.
pub(crate) fn rows(app: &mut RustGisApp, from: &From) -> Rows {
    let name = from.name().to_string();
    match from {
        From::Sheet(_) => {
            let book = &mut app.ui.sheet.book;
            let Some(i) = book.sheets.iter().position(|s| s.name == name) else { return Rows::default() };
            let (cols, count) = book.sheets.get(i).map_or((0, 0), crate::sheet::Sheet::extent);
            let dates: std::collections::HashSet<crate::sheet::Pos> =
                book.sheets.get(i).map(|s| s.fmt.iter().filter(|(_, f)| f.date).map(|(p, _)| *p).collect()).unwrap_or_default();
            let shown = book.shown_rows(i);
            let all = shown.unwrap_or_else(|| (0..count).collect());
            let cells = all
                .into_iter()
                .map(|r| {
                    (0..cols)
                        .map(|c| match book.value_in(i, (c, r)) {
                            crate::sheet::V::Num(n) if dates.contains(&(c, r)) => crate::sheet::date_text(n),
                            crate::sheet::V::Num(n) => n.to_string(),
                            v => v.show(),
                        })
                        .collect()
                })
                .collect();
            Rows::of_sheet(&name, cells)
        }
        From::Layer(_) => app.session.map().layer_by_name(&name).map(|l| Rows::of_data(&name, &l.dataset)).unwrap_or_default(),
        From::Table(_) => {
            let t = app.session.project.tables.iter().find(|t| t.name == name || t.dataset.name == name);
            t.map(|t| Rows::of_data(&name, &t.dataset)).unwrap_or_default()
        }
    }
}

/// Opens a fold on `from`, or folds it away if it is open.
pub(crate) fn toggle(app: &mut RustGisApp, which: Which, from: From) {
    let st = &mut app.ui.table_map;
    if st.open.as_ref() == Some(&(which, from.clone())) {
        st.open = None;
        return;
    }
    *st = State { name: from.name().to_string(), open: Some((which, from.clone())), ..State::default() };
    if which == Which::Join {
        // A sheet's columns go to a layer; a layer or a table gets a sheet's, else another's.
        let targets = targets(app);
        let others = others(app, &from);
        let active = app.session.active_layer.and_then(|id| app.session.map().layer(id)).map(|l| l.name.clone());
        let st = &mut app.ui.table_map;
        if matches!(from, From::Sheet(_)) {
            let active = targets.iter().find(|t| matches!(t, From::Layer(n) if Some(n) == active.as_ref()));
            st.into = active.or(targets.first()).cloned();
            st.with = Some(from);
        } else {
            st.into = Some(from);
            st.with = others.first().cloned();
        }
    }
}

pub(crate) fn is_open(app: &RustGisApp, which: Which) -> bool {
    app.ui.table_map.open.as_ref().is_some_and(|o| o.0 == which)
}

fn targets(app: &RustGisApp) -> Vec<From> {
    let layers = app.session.map().layers.iter().filter(|l| !l.is_raster() && !l.dataset.fields.is_empty());
    layers.map(|l| From::Layer(l.name.clone())).chain(app.session.project.tables.iter().map(|t| From::Table(t.name.clone()))).collect()
}

/// What can be joined to a table: sheets not linked to it, the tables and the layers.
fn others(app: &RustGisApp, but: &From) -> Vec<From> {
    let sheets = app.ui.sheet.book.sheets.iter().filter(|s| !s.cells.is_empty() && s.link.is_none()).map(|s| From::Sheet(s.name.clone()));
    let mut all: Vec<From> = sheets.collect();
    let mut rest = targets(app);
    rest.sort_by_key(|f| matches!(f, From::Layer(_)));
    all.extend(rest);
    all.retain(|f| f != but);
    all
}

/// Tells the choices again when the table, or what it is joined to, changed.
fn tell(app: &mut RustGisApp, which: Which, from: &From) {
    let at = now(app);
    if app.ui.table_map.at == Some(at) {
        return;
    }
    let first = app.ui.table_map.at.is_none();
    match which {
        Which::ToMap => {
            let r = rows(app, from);
            let told = fromtable::guess(&r);
            let st = &mut app.ui.table_map;
            let gone = |h: &str| !h.is_empty() && !r.heads.iter().any(|x| x == h);
            if first || [&st.told.x, &st.told.y, &st.told.id, &st.told.group].iter().any(|h| gone(h)) {
                st.told = told;
            }
            st.heads = r.heads;
        }
        Which::Join => {
            let (into, with) = (app.ui.table_map.into.clone(), app.ui.table_map.with.clone());
            let (Some(into), Some(with)) = (into, with) else { return };
            let (a, b) = (rows(app, &into), rows(app, &with));
            let st = &mut app.ui.table_map;
            let given = |h: &String| Some(h.clone()).filter(|h| !h.is_empty());
            let found = fromtable::matching(&a, &b, given(&st.by).as_deref(), given(&st.theirs).as_deref());
            if let Some(m) = &found {
                (st.by, st.theirs) = (m.by.clone(), m.theirs.clone());
            }
            (st.found, st.heads, st.their_heads) = (found, a.heads, b.heads);
        }
    }
    app.ui.table_map.at = Some(at);
}

fn combo(ui: &mut Ui, id: &str, label: &str, all: &[String], none: Option<&str>, now: &mut String) -> bool {
    let was = now.clone();
    ui.label(RichText::new(label).size(12.0));
    let shown = if now.is_empty() { none.unwrap_or("–").to_string() } else { now.clone() };
    egui::ComboBox::from_id_salt(("table_map", id))
        .selected_text(shown.chars().take(24).collect::<String>())
        .width(110.0)
        .show_ui(ui, |ui| {
            if let Some(n) = none {
                ui.selectable_value(now, String::new(), n);
            }
            for h in all {
                ui.selectable_value(now, h.clone(), h.as_str());
            }
        })
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label));
    *now != was
}

/// The fold open on `from`, if one is.
pub(crate) fn strip(app: &mut RustGisApp, ui: &mut Ui, from: &From) {
    let Some((which, of)) = app.ui.table_map.open.clone() else { return };
    if of != *from {
        return;
    }
    tell(app, which, from);
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.fill(t.pane).stroke(egui::Stroke::new(1.0, t.border)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        match which {
            Which::ToMap => to_map(app, ui, from),
            Which::Join => join(app, ui),
        }
        if let Some((ok, said)) = &app.ui.table_map.said {
            ui.label(RichText::new(said).size(12.0).color(if *ok { t.text_dim } else { t.red }));
        }
    });
}

fn close(ui: &mut Ui) -> bool {
    ui.small_button("✕").on_hover_text(tl!("Fold this away")).clicked()
}

fn to_map(app: &mut RustGisApp, ui: &mut Ui, from: &From) {
    let st = &mut app.ui.table_map;
    let heads = st.heads.clone();
    ui.horizontal_wrapped(|ui| {
        combo(ui, "x", tl!("X / Easting"), &heads, None, &mut st.told.x);
        combo(ui, "y", tl!("Y / Northing"), &heads, None, &mut st.told.y);
        let system = SYSTEMS.iter().find(|s| s.0 == st.told.crs).map_or_else(|| format!("EPSG:{}", st.told.crs), |s| tl!(s.1).to_string());
        egui::ComboBox::from_id_salt("table_map_crs")
            .selected_text(system)
            .width(140.0)
            .show_ui(ui, |ui| {
                for (code, label) in SYSTEMS {
                    ui.selectable_value(&mut st.told.crs, code, tl!(label));
                }
                ui.horizontal(|ui| {
                    ui.label("EPSG");
                    ui.add(egui::DragValue::new(&mut st.told.crs).range(1024..=69_036_405).speed(0.0));
                });
            })
            .response
            .on_hover_text(tl!("The coordinates' system"))
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("The coordinates' system")));
        combo(ui, "id", tl!("Point number"), &heads, Some(tl!("(none)")), &mut st.told.id);
        combo(ui, "group", tl!("One polygon per"), &heads, Some(tl!("(all one)")), &mut st.told.group);
        ui.label(RichText::new(tl!("Connect")).size(12.0));
        egui::ComboBox::from_id_salt("table_map_order")
            .selected_text(tl!(ORDERS.get(st.order).map_or("", |o| o.1)))
            .width(120.0)
            .show_ui(ui, |ui| {
                for (i, (_, label)) in ORDERS.iter().enumerate() {
                    ui.selectable_value(&mut st.order, i, tl!(*label));
                }
            })
            .response
            .on_hover_text(tl!("Automatic: by number, else as the rows are, whichever boundary doesn't cross itself"))
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Connect")));
    });
    let (mut go, mut shut) = (false, false);
    let ready = !st.told.x.is_empty() && !st.told.y.is_empty() && st.off != [true; 3];
    ui.horizontal_wrapped(|ui| {
        for (label, off) in [tl!("Points"), tl!("Sides (m)"), tl!("Polygons (ha)")].into_iter().zip(&mut st.off) {
            let mut on = !*off;
            if ui.checkbox(&mut on, label).changed() {
                *off = !on;
            }
        }
        ui.label(RichText::new(tl!("Name")).size(12.0));
        let r = ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(130.0));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Name")));
        go = ui.add_enabled(ready, egui::Button::new(RichText::new(tl!("Make Layers")).strong())).clicked();
        shut = close(ui);
    });
    if shut {
        app.ui.table_map.open = None;
    }
    if !ready {
        ui.label(RichText::new(tl!("Choose the two columns of coordinates.")).size(12.0));
    }
    if go {
        make(app, from);
    }
}

fn make(app: &mut RustGisApp, from: &From) {
    let mut p = from.params(app);
    let st = &app.ui.table_map;
    let kinds: Vec<&str> = ["points", "lines", "polygons"].into_iter().zip(&st.off).filter(|(_, off)| !**off).map(|(k, _)| k).collect();
    for (k, v) in [("x", &st.told.x), ("y", &st.told.y), ("id", &st.told.id), ("group", &st.told.group), ("name", &st.name)] {
        p[k] = json!(v);
    }
    (p["crs"], p["make"]) = (json!(st.told.crs), json!(kinds));
    p["order"] = json!(ORDERS.get(st.order).map_or("auto", |o| o.0));
    let said = match app.run_by_user("table.toShapes", p) {
        Ok(r) => {
            app.map.invalidate();
            let len = |k: &str| r[k].as_array().map_or(0, Vec::len).to_string();
            let list = |k: &str| r[k].as_array().into_iter().flatten().filter_map(Value::as_str).take(8).collect::<Vec<_>>().join(", ");
            let ha: f64 = r["parcels"].as_array().into_iter().flatten().filter_map(|p| p["area_ha"].as_f64()).sum();
            let points = r["points"].as_u64().unwrap_or(0).to_string();
            let mut said = vec![fmt(
                "{points} points, {n} polygons, {ha} ha",
                &[("points", &points), ("n", &len("parcels")), ("ha", &format!("{ha:.4}"))],
            )];
            let skipped = r["skipped"].as_u64().unwrap_or(0);
            if skipped > 0 {
                said.push(fmt("{n} rows have no coordinates", &[("n", &skipped.to_string())]));
            }
            if r["swapped"] == true {
                said.push(tl!("X and Y were the wrong way round, and were turned").to_string());
            }
            if r["outside"] == true {
                said.push(tl!("These places are outside Cambodia: check the coordinates' system").to_string());
            }
            for (k, text) in [
                ("around", "Put in order around their middle, as the boundary crossed itself: {names}"),
                ("crossed", "The boundary crosses itself: {names}"),
                ("fewCorners", "Fewer than three corners: {names}"),
            ] {
                if len(k) != "0" {
                    said.push(fmt(text, &[("names", &list(k))]));
                }
            }
            let said = said.join(". ");
            app.session.notify(said.clone(), false);
            // The map, to see them.
            if app.chrome.is_none() {
                app.ui.doc_tabs.active = None;
            }
            (true, said)
        }
        Err(e) => (false, e),
    };
    app.ui.table_map.said = Some(said);
}

fn pick(ui: &mut Ui, id: &str, label: &str, all: &[From], now: &mut Option<From>) -> bool {
    let was = now.clone();
    ui.label(RichText::new(label).size(12.0));
    let named = |f: &From| match f {
        From::Sheet(n) => fmt("Sheet: {name}", &[("name", n)]),
        From::Table(n) => fmt("Table: {name}", &[("name", n)]),
        From::Layer(n) => n.clone(),
    };
    egui::ComboBox::from_id_salt(("table_map", id))
        .selected_text(now.as_ref().map(|f| named(f).chars().take(32).collect::<String>()).unwrap_or_default())
        .width(160.0)
        .show_ui(ui, |ui| {
            for f in all {
                ui.selectable_value(now, Some(f.clone()), named(f));
            }
        })
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label));
    *now != was
}

fn join(app: &mut RustGisApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let targets = targets(app);
    let with = app.ui.table_map.into.clone().map(|i| others(app, &i)).unwrap_or_default();
    let st = &mut app.ui.table_map;
    let mut turned = false;
    ui.horizontal_wrapped(|ui| {
        turned |= pick(ui, "into", tl!("Into"), &targets, &mut st.into);
        turned |= pick(ui, "with", tl!("Bring columns of"), &with, &mut st.with);
        if turned {
            // Matched anew.
            (st.by, st.theirs) = (String::new(), String::new());
            st.leave.clear();
        }
        let (heads, their) = (st.heads.clone(), st.their_heads.clone());
        turned |= combo(ui, "by", tl!("where"), &heads, None, &mut st.by);
        turned |= combo(ui, "theirs", "=", &their, None, &mut st.theirs);
    });
    if turned {
        (st.at, st.said) = (None, None);
    }
    let list = |v: &[String]| {
        let some: Vec<&str> = v.iter().take(6).map(String::as_str).collect();
        format!("{}{}", some.join(", "), if v.len() > 6 { " …" } else { "" })
    };
    let mut ready = false;
    match (&st.found, st.with.is_some(), st.into.is_some()) {
        _ if turned => {}
        (_, false, _) => {
            ui.label(RichText::new(tl!("Open the Excel file in the Spreadsheet first (Open File), or add a table.")).size(12.0));
        }
        (_, _, false) => {
            ui.label(RichText::new(tl!("Add the layer that gets the columns first.")).size(12.0));
        }
        (Some(m), ..) => {
            ready = m.matched > 0;
            let mut text = fmt("{n} of {of} rows match", &[("n", &m.matched.to_string()), ("of", &m.of.to_string())]);
            if !m.only_here.is_empty() {
                text = format!("{text}. {}", fmt("Not there: {names}", &[("names", &list(&m.only_here))]));
            }
            if !m.only_there.is_empty() {
                text = format!("{text}. {}", fmt("Only there: {names}", &[("names", &list(&m.only_there))]));
            }
            if m.twice > 0 {
                text = format!("{text}. {}", fmt("{n} names are there more than once: the first is taken", &[("n", &m.twice.to_string())]));
            }
            ui.label(RichText::new(text).size(12.0).color(if m.matched == m.of { t.green } else { t.amber }));
        }
        (None, ..) => {
            ui.label(RichText::new(tl!("No two columns match by themselves: choose both.")).size(12.0).color(t.amber));
        }
    }
    let (mut go, mut shut) = (false, false);
    ui.horizontal_wrapped(|ui| {
        let cols: Vec<String> = st.their_heads.iter().filter(|h| **h != st.theirs).cloned().collect();
        let on = cols.iter().filter(|c| !st.leave.contains(*c)).count();
        ui.menu_button(fmt("Columns: {n} of {of}", &[("n", &on.to_string()), ("of", &cols.len().to_string())]), |ui| {
            ui.horizontal(|ui| {
                if ui.button(tl!("All")).clicked() {
                    st.leave.clear();
                }
                if ui.button(tl!("None")).clicked() {
                    st.leave.extend(cols.iter().cloned());
                }
            });
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for c in &cols {
                    let mut yes = !st.leave.contains(c);
                    if ui.checkbox(&mut yes, c.as_str()).changed() {
                        if yes {
                            st.leave.remove(c);
                        } else {
                            st.leave.insert(c.clone());
                        }
                    }
                }
            });
        });
        ui.checkbox(&mut st.update, tl!("Update columns of the same name"))
            .on_hover_text(tl!("Into the columns it has already, instead of new ones: for a newer file"));
        go = ui.add_enabled(ready && on > 0, egui::Button::new(RichText::new(tl!("Join")).strong())).clicked();
        shut = close(ui);
    });
    if shut {
        app.ui.table_map.open = None;
    }
    if go {
        run_join(app);
    }
}

fn run_join(app: &mut RustGisApp) {
    let (Some(into), Some(with)) = (app.ui.table_map.into.clone(), app.ui.table_map.with.clone()) else { return };
    let mut p = into.params(app);
    let other = with.params(app);
    if other.get("text").is_some() {
        p["text"] = other["text"].clone();
    } else {
        p["with"] = other;
    }
    let st = &app.ui.table_map;
    let cols: Vec<&String> = st.their_heads.iter().filter(|h| **h != st.theirs && !st.leave.contains(*h)).collect();
    (p["by"], p["theirs"], p["columns"], p["update"]) = (json!(st.by), json!(st.theirs), json!(cols), json!(st.update));
    let sheets = match &into {
        From::Layer(n) => Some(crate::sheet::Link { table: false, name: n.clone() }),
        From::Table(n) => Some(crate::sheet::Link { table: true, name: n.clone() }),
        From::Sheet(_) => None,
    }
    .map(|l| crate::sheetview::in_step(app, &l))
    .unwrap_or_default();
    let made = (|| {
        if !app.session.map().editing.settings.enabled {
            app.run("edit.enable", json!({"on": true}))?;
        }
        app.run_by_user("table.join", p)
    })();
    let said = match made {
        Ok(r) => {
            crate::sheetview::follow(app, sheets);
            app.map.invalidate();
            let fields = r["fields"].as_array().map_or(0, Vec::len).to_string();
            let n = r["matched"].as_u64().unwrap_or(0).to_string();
            let said = fmt("{fields} columns joined to {name}: {n} rows", &[("fields", &fields), ("name", into.name()), ("n", &n)]);
            app.session.notify(said.clone(), false);
            (true, said)
        }
        Err(e) => (false, e),
    };
    app.ui.table_map.said = Some(said);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn draw(app: RustGisApp, width: f32) -> RustGisApp {
        let mut fonts = false;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(width, 760.0)).build_ui_state(
            move |ui, app: &mut RustGisApp| {
                if !fonts {
                    crate::theme::install_fonts(ui.ctx(), &[], None);
                    fonts = true;
                    return;
                }
                crate::sheetview::show(app, ui);
            },
            app,
        );
        h.run_steps(4);
        assert!(h.query_by_label("Make Layers").is_some() || h.query_by_label("Update columns of the same name").is_some());
        std::mem::replace(h.state_mut(), RustGisApp::with_sample())
    }

    #[test]
    fn a_workbook_goes_to_the_map_and_is_joined() {
        let mut app = RustGisApp::with_sample();
        formview_sample(&mut app);
        let corners: &[&[&str]] = &[
            &["Survey of parcels"],
            &["Parcel", "No", "Easting", "Northing"],
            &["P1", "1", "500000", "1270000"],
            &["P1", "2", "500100", "1270000"],
            &["P1", "3", "500100", "1270100"],
            &["P1", "4", "500000", "1270100"],
        ];
        let income: &[&[&str]] = &[&["Household", "Income"], &["HH-001", "120"], &["HH-002", "80"]];
        let file = rustgis_engine::data::sheets::xlsx(&[("Corners", corners), ("Income", income)]);
        app.open_picked(&format!("{}survey.xlsx", crate::WORKBOOK_PICK), &file).unwrap();
        assert_eq!(app.ui.sheet.book.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Corners", "Income"]);
        let corners = From::Sheet("Corners".into());
        toggle(&mut app, Which::ToMap, corners.clone());
        for width in [1000.0, 380.0] {
            app = draw(app, width);
        }
        let g = &app.ui.table_map.told;
        assert_eq!((g.x.as_str(), g.y.as_str(), g.id.as_str(), g.group.as_str(), g.crs), ("Easting", "Northing", "No", "Parcel", 32648));
        make(&mut app, &corners);
        assert!(app.ui.table_map.said.as_ref().unwrap().0, "{:?}", app.ui.table_map.said);
        let l = app.session.map().layer_by_name("Corners").unwrap();
        assert_eq!(l.dataset.features.value(0, l.dataset.field_index("area_ha").unwrap()).to_string(), "1");
        // The other sheet's column, into the households.
        app.ui.sheet.book.active = 1;
        toggle(&mut app, Which::Join, From::Sheet("Income".into()));
        app.ui.table_map.into = Some(From::Layer("Households".into()));
        app = draw(app, 900.0);
        assert_eq!(app.ui.table_map.found.as_ref().map(|m| (m.by.as_str(), m.matched)), Some(("hh_id", 2)));
        run_join(&mut app);
        let d = &app.session.map().layer_by_name("Households").unwrap().dataset;
        assert_eq!(d.features.value(1, d.field_index("Income").unwrap()).to_string(), "80");
    }

    fn formview_sample(app: &mut RustGisApp) {
        crate::formview::sample_for_tests(app);
    }
}
