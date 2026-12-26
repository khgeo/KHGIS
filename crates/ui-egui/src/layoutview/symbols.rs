//! Grouping, combining and matching the selected items, and the user's own symbols: drawings kept
//! by name in the preferences, to place on any layout of any project.

use egui::Ui;
use rustgis_engine::cmd::layout::symbol_kind;
use rustgis_engine::map::layout::ElementKind;
use serde_json::{Map, Value, json};

use crate::RustGisApp;
use crate::widgets::{menu_row, submenu_row};

const SYMBOLS_PREF: &str = "layout_symbols";
/// The most symbols kept, and the longest their text may be: a browser keeps a few megabytes.
const MOST_SYMBOLS: usize = 200;
const MOST_TEXT: usize = 2_000_000;

/// The symbols kept, by name. `Err` when what is kept can't be read: it is never saved over.
fn kept(app: &RustGisApp) -> Result<Map<String, Value>, String> {
    let Some(text) = app.services.load_pref.as_ref().and_then(|load| load(SYMBOLS_PREF)) else {
        return Ok(app.layout.symbols.clone());
    };
    serde_json::from_str(&text).map_err(|_| tl!("The saved symbols can't be read: they are left as they are.").to_string())
}

fn keep(app: &mut RustGisApp, all: Map<String, Value>) -> Result<(), String> {
    let text = Value::Object(all.clone()).to_string();
    if text.len() > MOST_TEXT {
        return Err(tl!("The saved symbols are full: remove one first.").to_string());
    }
    app.layout.symbols = all;
    if let Some(save) = &app.services.save_pref {
        save(SYMBOLS_PREF, &text);
    }
    Ok(())
}

/// Keeps the selected drawings as the symbol `name`.
fn save(app: &mut RustGisApp, li: usize, name: &str) -> Result<(), String> {
    let name: String = name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(tl!("Give the symbol a name").to_string());
    }
    let chosen = app.layout.chosen();
    let Some(layout) = app.session.project.layouts.get(li) else { return Ok(()) };
    let of: Vec<_> = layout.elements.iter().filter(|e| chosen.contains(&e.id)).collect();
    let items: Vec<Value> = of.iter().filter(|e| symbol_kind(&e.kind)).filter_map(|e| serde_json::to_value(e).ok()).collect();
    let left = of.len() - items.len();
    if items.is_empty() {
        return Err(tl!("Choose drawings, lines, shapes or texts to keep as a symbol").to_string());
    }
    let mut all = kept(app)?;
    if !all.contains_key(&name) && all.len() >= MOST_SYMBOLS {
        return Err(tl!("The saved symbols are full: remove one first.").to_string());
    }
    let replaced = all.insert(name.clone(), Value::Array(items)).is_some();
    keep(app, all)?;
    let said = if replaced { "Symbol {name} replaced" } else { "Symbol {name} saved: Add Item ▸ My Symbols" };
    app.session.notify(crate::i18n::fmt(said, &[("name", &name)]), false);
    if left > 0 {
        app.session.notify(
            crate::i18n::fmt("{count} item(s) left out: a symbol keeps drawings and texts only", &[("count", &left.to_string())]),
            false,
        );
    }
    Ok(())
}

/// Add Item ▸ My Symbols: each placed by its name, or removed.
pub(crate) fn symbols_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.set_min_width(190.0);
    let Some(li) = app.session.active_layout else { return };
    let all = match kept(app) {
        Ok(all) => all,
        Err(e) => {
            ui.label(e);
            return;
        }
    };
    if all.is_empty() {
        ui.set_max_width(220.0);
        ui.add(
            egui::Label::new(tl!("None yet: select a drawing, then Save as Symbol in its right-click menu"))
                .wrap()
                .halign(egui::Align::Min),
        );
    }
    let mut remove = None;
    for (name, items) in &all {
        ui.horizontal(|ui| {
            if ui.small_button("✕").on_hover_text(tl!("Remove this symbol")).clicked() {
                remove = Some(name.clone());
            }
            if ui.selectable_label(false, name).clicked() {
                match app.run_by_user("layout.addItems", json!({"layout": li, "items": items})) {
                    Ok(v) => app.layout.choose_made(&v),
                    Err(e) => app.session.notify(e, true),
                }
                ui.close();
            }
        });
    }
    if let Some(name) = remove {
        let mut all = all;
        all.remove(&name);
        if let Err(e) = keep(app, all) {
            app.session.notify(e, true);
        }
    }
}

/// The rows that work on the selected items: Group, Ungroup, Combine Shapes, Match Style, Save as
/// Symbol.
pub(crate) fn arranging(app: &mut RustGisApp, ui: &mut Ui, li: usize) {
    let chosen = app.layout.chosen();
    let Some(layout) = app.session.project.layouts.get(li) else { return };
    let of: Vec<_> = chosen.iter().filter_map(|id| layout.element(*id)).collect();
    let many = of.len() > 1;
    let one_group = many && of.first().is_some_and(|f| f.group.is_some() && of.iter().all(|e| e.group == f.group));
    let grouped = of.iter().any(|e| e.group.is_some());
    let shape = |k: &ElementKind| match k {
        ElementKind::Path(p) => p.nodes.len() > 2,
        ElementKind::Rectangle { .. } | ElementKind::Ellipse { .. } => true,
        _ => false,
    };
    let shapes = many && of.iter().all(|e| shape(&e.kind) && !e.locked);
    let paths = many && of.iter().filter(|e| matches!(e.kind, ElementKind::Path(_))).count() > 1;
    let style = paths && of.first().is_some_and(|e| matches!(e.kind, ElementKind::Path(_)));
    let drawn = of.iter().any(|e| symbol_kind(&e.kind));
    let run = |app: &mut RustGisApp, id: &str, p: Value| match app.run_by_user(id, p) {
        Ok(v) if id == "layout.combine" => app.layout.choose_made(&v),
        Ok(_) => {}
        Err(e) => app.session.notify(e, true),
    };
    if menu_row(ui, "", tl!("Group"), "", many && !one_group)
        .on_hover_text(tl!("Pick, move and copy them together; Alt-click picks one"))
        .clicked()
    {
        run(app, "layout.group", json!({"layout": li, "elements": chosen}));
        ui.close();
    }
    if menu_row(ui, "", tl!("Ungroup"), "", grouped).clicked() {
        run(app, "layout.ungroup", json!({"layout": li, "elements": chosen}));
        ui.close();
    }
    ui.add_enabled_ui(shapes, |ui| {
        submenu_row(ui, "", tl!("Combine Shapes"), |ui| {
            for (label, how, tip) in [
                ("Join", "union", "All of them as one shape"),
                ("Cut", "subtract", "The upper ones cut out of the lowest"),
                ("Keep the Overlap", "intersect", "Only where all of them overlap"),
                ("Take Out the Overlap", "exclude", "All of them but where they overlap"),
            ] {
                if menu_row(ui, "", tl!(label), "", true).on_hover_text(tl!(tip)).clicked() {
                    run(app, "layout.combine", json!({"layout": li, "elements": chosen, "how": how}));
                    ui.close();
                }
            }
        });
    });
    if menu_row(ui, "", tl!("Match Style to the First Selected"), "", style)
        .on_hover_text(tl!("Its fill, pattern and strokes put on the other drawings"))
        .clicked()
    {
        run(app, "layout.copyStyle", json!({"layout": li, "from": chosen.first(), "elements": chosen}));
        ui.close();
    }
    ui.add_enabled_ui(drawn, |ui| {
        submenu_row(ui, "", tl!("Save as Symbol"), |ui| {
            let key = egui::Id::unique("layout_symbol_name");
            let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut name).hint_text(tl!("Name")).desired_width(120.0));
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tl!("Save"))).clicked() {
                    match save(app, li, &name) {
                        Ok(()) => name.clear(),
                        Err(e) => app.session.notify(e, true),
                    }
                    ui.close();
                }
            });
            ui.data_mut(|d| d.insert_temp(key, name));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_is_kept_as_a_symbol_and_placed_again() {
        let mut app = RustGisApp::with_sample();
        app.run("layout.new", json!({"name": "Symbols", "template": "blank"})).unwrap();
        let li = app.session.active_layout.unwrap();
        let v = app.run("layout.legendKit", json!({"layout": li, "rows": ["rice"]})).unwrap();
        app.layout.choose_made(&v);
        assert!(app.layout.chosen().len() > 1);
        save(&mut app, li, " Rice ").unwrap();
        assert!(save(&mut app, li, "  ").is_err());
        let all = kept(&app).unwrap();
        let items = all.get("Rice").cloned().unwrap();
        let v = app.run("layout.addItems", json!({"layout": li, "items": items})).unwrap();
        app.layout.choose_made(&v);
        let layout = app.session.project.layouts[li].clone();
        assert_eq!(app.layout.chosen().len(), layout.group_of(app.layout.selected.unwrap()).len());
        // One of a group picks the rest with it.
        let one = app.layout.chosen()[1];
        app.layout.choose(vec![one]);
        app.layout.choose_groups(&layout);
        assert_eq!(app.layout.chosen().first(), Some(&one));
        assert!(app.layout.chosen().len() > 1);
    }
}
