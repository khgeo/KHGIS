//! The view tabs in order: maps, layouts, ModelBuilder and documents, some of them in groups with
//! a name and a colour that fold to their name, as a browser's do. The groups are kept with the
//! project.

use egui::{Color32, Rect, RichText, Sense, Ui, vec2};
use serde::{Deserialize, Serialize};

use crate::RustGisApp;
use crate::doctabs::Doc;

/// The groups' colours.
pub(crate) const COLOURS: [Color32; 8] = [
    Color32::from_rgb(0x1A, 0x73, 0xE8),
    Color32::from_rgb(0xD9, 0x30, 0x25),
    Color32::from_rgb(0xB0, 0x6A, 0x00),
    Color32::from_rgb(0x18, 0x80, 0x38),
    Color32::from_rgb(0xD0, 0x18, 0x84),
    Color32::from_rgb(0x91, 0x34, 0xE6),
    Color32::from_rgb(0x00, 0x7B, 0x83),
    Color32::from_rgb(0x5F, 0x63, 0x68),
];

/// Tabs kept together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    pub colour: usize,
    /// Only its name shows.
    pub folded: bool,
    /// Its tabs, by [`Tab::key`].
    pub tabs: Vec<String>,
}

/// A view tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tab {
    Map(usize, String),
    Layout(usize, String),
    Model(String),
    Doc(Doc),
}

impl Tab {
    /// What a group knows it by.
    pub fn key(&self) -> String {
        match self {
            Tab::Map(_, n) => format!("map:{n}"),
            Tab::Layout(_, n) => format!("layout:{n}"),
            Tab::Model(_) => "model".into(),
            Tab::Doc(d) => format!("doc:{}", d.title()),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Tab::Map(_, n) | Tab::Layout(_, n) | Tab::Model(n) => n.clone(),
            Tab::Doc(d) => tl!(d.title()).to_string(),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Tab::Map(..) => "map",
            Tab::Layout(..) => "new_layout",
            Tab::Model(_) => "modelbuilder",
            Tab::Doc(d) => d.icon(),
        }
    }
}

/// A place in the row: a group's name, or a tab (and its group).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Slot {
    Chip(usize),
    Tab(Tab, Option<usize>),
}

/// Every tab, in the order they are without groups.
pub(crate) fn all(app: &RustGisApp) -> Vec<Tab> {
    let p = &app.session.project;
    let maps = p.maps.iter().enumerate().map(|(i, m)| Tab::Map(i, m.name.clone()));
    // A book's pages are opened from it, not each a tab: the one open is.
    let open = app.session.active_layout;
    let shown =
        move |(i, l): &(usize, &rustgis_engine::map::layout::Layout)| open == Some(*i) || !crate::bookview::bound(&p.books, &l.name);
    // A layout of several pages is one tab, by its first.
    let mut titles: Vec<&str> = Vec::new();
    for (_, l) in p.layouts.iter().enumerate().filter(shown) {
        if !titles.contains(&l.title()) {
            titles.push(l.title());
        }
    }
    let layouts = titles.into_iter().map(|n| Tab::Layout(first_page(p, n), n.to_string()));
    let docs = app.ui.doc_tabs.open.iter().map(|d| Tab::Doc(*d));
    maps.chain(layouts).chain(crate::mapview::model_tab_name(app).map(Tab::Model)).chain(docs).collect()
}

/// Where the first page of layout `name` is.
fn first_page(p: &rustgis_engine::Project, name: &str) -> usize {
    p.layouts.iter().position(|l| l.title() == name).unwrap_or(0)
}

/// The tab in view.
pub(crate) fn in_view(app: &RustGisApp) -> Option<Tab> {
    let p = &app.session.project;
    if app.mb.shown() {
        return crate::mapview::model_tab_name(app).map(Tab::Model);
    }
    if let Some(d) = app.ui.doc_tabs.active {
        return Some(Tab::Doc(d));
    }
    if let Some(i) = app.session.active_layout {
        return p.layouts.get(i).map(|l| Tab::Layout(first_page(p, l.title()), l.title().to_string()));
    }
    p.maps.get(p.active_map).map(|m| Tab::Map(p.active_map, m.name.clone()))
}

/// The row: each group where its first tab would be, its other tabs beside it; of a folded one
/// only its name, and the tab in view if that is one of its own.
pub(crate) fn row(tabs: Vec<Tab>, groups: &[Group], view: Option<&Tab>) -> Vec<Slot> {
    let of = |t: &Tab| {
        let k = t.key();
        groups.iter().position(|g| g.tabs.contains(&k))
    };
    let mut done = vec![false; groups.len()];
    let mut out = Vec::new();
    for t in &tabs {
        let Some(g) = of(t) else {
            out.push(Slot::Tab(t.clone(), None));
            continue;
        };
        if done.get(g).copied().unwrap_or(true) {
            continue;
        }
        if let Some(d) = done.get_mut(g) {
            *d = true;
        }
        out.push(Slot::Chip(g));
        let folded = groups.get(g).is_some_and(|g| g.folded);
        out.extend(tabs.iter().filter(|t| of(t) == Some(g) && (!folded || view == Some(t))).map(|t| Slot::Tab(t.clone(), Some(g))));
    }
    out
}

/// What the groups knew the maps and layouts by: one renamed keeps its group.
#[derive(Default)]
pub struct Names(Vec<String>);

/// Follows renamed maps and layouts, and lets go of tabs that are gone and groups left empty.
pub(crate) fn follow(app: &mut RustGisApp) {
    if app.ui.doc_tabs.groups.is_empty() {
        app.ui.doc_tabs.names.0.clear();
        return;
    }
    let p = &app.session.project;
    let mut now: Vec<String> =
        p.maps.iter().map(|m| format!("map:{}", m.name)).chain(p.layouts.iter().map(|l| format!("layout:{}", l.title()))).collect();
    let mut seen = std::collections::HashSet::new();
    now.retain(|n| seen.insert(n.clone()));
    let d = &mut app.ui.doc_tabs;
    if d.names.0 != now {
        if d.names.0.len() == now.len() {
            let mut other = d.names.0.iter().zip(&now).filter(|(a, b)| a != b);
            if let (Some((old, new)), None) = (other.next(), other.next()) {
                for t in d.groups.iter_mut().flat_map(|g| &mut g.tabs).filter(|t| *t == old) {
                    t.clone_from(new);
                }
            }
        }
        d.names.0.clone_from(&now);
        // (A document closed for now keeps its place.)
        for g in &mut d.groups {
            g.tabs.retain(|t| !(t.starts_with("map:") || t.starts_with("layout:")) || now.contains(t));
        }
        d.groups.retain(|g| !g.tabs.is_empty());
    }
}

/// Puts tab `key` in group `g` (none: in none).
pub(crate) fn put(app: &mut RustGisApp, key: &str, g: Option<usize>) {
    let groups = &mut app.ui.doc_tabs.groups;
    for x in groups.iter_mut() {
        x.tabs.retain(|t| t != key);
    }
    if let Some(x) = g.and_then(|g| groups.get_mut(g)) {
        x.tabs.push(key.to_string());
    }
    groups.retain(|g| !g.tabs.is_empty());
}

fn new_group(app: &mut RustGisApp, key: &str) {
    put(app, key, None);
    let groups = &mut app.ui.doc_tabs.groups;
    let colour = (0..COLOURS.len()).find(|c| !groups.iter().any(|g| g.colour == *c)).unwrap_or(groups.len() % COLOURS.len());
    groups.push(Group {
        name: crate::i18n::fmt("Group {n}", &[("n", &(groups.len() + 1).to_string())]),
        colour,
        folded: false,
        tabs: vec![key.to_string()],
    });
}

/// The groups in a tab's menu: into a new one, one of those there, or out of its own.
pub(crate) fn menu(app: &mut RustGisApp, ui: &mut Ui, key: &str) {
    ui.menu_button(tl!("Tab Group"), |ui| {
        if ui.button(tl!("New Group")).clicked() {
            new_group(app, key);
            ui.close();
        }
        let groups: Vec<(String, usize, bool)> =
            app.ui.doc_tabs.groups.iter().map(|g| (g.name.clone(), g.colour, g.tabs.iter().any(|t| t == key))).collect();
        for (i, (name, colour, own)) in groups.iter().enumerate() {
            if !own && ui.button(RichText::new(format!("● {name}")).color(shade(ui, *colour))).clicked() {
                put(app, key, Some(i));
                ui.close();
            }
        }
        if groups.iter().any(|g| g.2) && ui.button(tl!("Out of Its Group")).clicked() {
            put(app, key, None);
            ui.close();
        }
    });
}

/// A group's colour, light enough on a dark theme.
fn shade(ui: &Ui, colour: usize) -> Color32 {
    let c = COLOURS[colour % COLOURS.len()];
    if ui.visuals().dark_mode { c.lerp_to_gamma(Color32::WHITE, 0.35) } else { c }
}

pub(crate) fn colour(g: Option<&Group>) -> Option<Color32> {
    g.map(|g| COLOURS[g.colour % COLOURS.len()])
}

/// A group's name's width in the row.
pub(crate) fn chip_w(ui: &Ui, g: &Group) -> f32 {
    crate::widgets::text_w(ui, &chip_text(g), crate::theme::regular(11.5)) + 16.0
}

fn chip_text(g: &Group) -> String {
    if g.folded { format!("{} {}", g.name, g.tabs.len()) } else { g.name.clone() }
}

/// A group's name in the row at `r`: a click folds and unfolds it, its menu names and colours it.
pub(crate) fn chip(app: &mut RustGisApp, ui: &mut Ui, i: usize, r: Rect) {
    let Some(g) = app.ui.doc_tabs.groups.get(i).cloned() else { return };
    let pill = Rect::from_center_size(r.center(), vec2(r.width() - 2.0, 18.0));
    let resp = ui.interact(r, egui::Id::unique(("tabgroup", i)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &g.name));
    ui.painter().rect_filled(pill, 5.0, COLOURS[g.colour % COLOURS.len()]);
    ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, chip_text(&g), crate::theme::regular(11.5), Color32::WHITE);
    let tip = if g.folded { tl!("Click to show its tabs") } else { tl!("Click to fold it; right-click to name it") };
    let resp = resp.on_hover_text(tip);
    if resp.clicked()
        && let Some(g) = app.ui.doc_tabs.groups.get_mut(i)
    {
        g.folded = !g.folded;
    }
    let mut undo = false;
    egui::Popup::context_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let Some(g) = app.ui.doc_tabs.groups.get_mut(i) else { return };
        let e = ui.add(egui::TextEdit::singleline(&mut g.name).desired_width(150.0));
        e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Group name")));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (k, c) in COLOURS.into_iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                ui.painter().circle_filled(r.center(), 6.5, c);
                if g.colour == k {
                    ui.painter().circle_stroke(r.center(), 7.5, egui::Stroke::new(1.5, ui.visuals().text_color()));
                }
                if resp.clicked() {
                    g.colour = k;
                }
            }
        });
        if ui.button(tl!("Ungroup")).clicked() {
            undo = true;
            ui.close();
        }
    });
    if undo {
        app.ui.doc_tabs.groups.remove(i);
    }
}

/// Shows a tab, as a click on it does.
pub(crate) fn show(app: &mut RustGisApp, t: &Tab) {
    match t {
        Tab::Map(_, n) => {
            app.mb.active = false;
            crate::doctabs::leave(app);
            let _ = app.run("layout.close", serde_json::Value::Null);
            let _ = app.run("map.activate", serde_json::json!({"name": n}));
            app.map.popup = None;
        }
        Tab::Layout(_, n) => {
            app.mb.active = false;
            crate::doctabs::leave(app);
            crate::layoutview::pages::open(app, n);
            app.ui.tab = "Publish".into();
        }
        Tab::Model(_) => {
            let _ = app.run("ui.modelBuilder", serde_json::Value::Null);
        }
        Tab::Doc(d) => crate::doctabs::open(app, *d),
    }
}

/// The menu of every tab: found by name, in their groups; and the groups made and undone at once.
pub(crate) fn list(app: &mut RustGisApp, ui: &mut Ui) {
    let id = egui::Id::unique("tab_list_search");
    let mut find: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let r = ui.add(egui::TextEdit::singleline(&mut find).hint_text(tl!("Find a tab")).desired_width(220.0));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Find a tab")));
    ui.data_mut(|d| d.insert_temp(id, find.clone()));
    let low = find.to_lowercase();
    let (tabs, view) = (all(app), in_view(app));
    // As the row has them, nothing folded.
    let open: Vec<Group> = app.ui.doc_tabs.groups.iter().map(|g| Group { folded: false, ..g.clone() }).collect();
    let mut go = None;
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        let slots: Vec<Slot> = row(tabs, &open, None);
        let fits = |t: &Tab| low.is_empty() || t.name().to_lowercase().contains(&low);
        // The groups with a tab found.
        let shown: Vec<usize> =
            slots.iter().filter_map(|s| if let Slot::Tab(t, Some(g)) = s { fits(t).then_some(*g) } else { None }).collect();
        for s in slots {
            match s {
                Slot::Chip(g) => {
                    if let Some(g) = open.get(g).filter(|_| shown.contains(&g)) {
                        ui.label(RichText::new(&g.name).small().strong().color(shade(ui, g.colour)));
                    }
                }
                Slot::Tab(t, g) => {
                    let n = t.name();
                    if !fits(&t) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if g.is_some() {
                            ui.add_space(8.0);
                        }
                        if ui.selectable_label(view.as_ref() == Some(&t), n).clicked() {
                            go = Some(t.clone());
                        }
                    });
                }
            }
        }
    });
    if let Some(t) = go {
        show(app, &t);
        ui.data_mut(|d| d.insert_temp(id, String::new()));
        ui.close();
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.small_button(tl!("Group by Kind")).on_hover_text(tl!("Maps, layouts and documents, a group each")).clicked() {
            by_kind(app);
        }
        if !app.ui.doc_tabs.groups.is_empty() && ui.small_button(tl!("Ungroup All")).clicked() {
            app.ui.doc_tabs.groups.clear();
        }
    });
}

fn by_kind(app: &mut RustGisApp) {
    let tabs = all(app);
    let of = |f: fn(&Tab) -> bool| tabs.iter().filter(|t| f(t)).map(Tab::key).collect::<Vec<_>>();
    let kinds = [
        (tl!("Maps"), 0, of(|t| matches!(t, Tab::Map(..)))),
        (tl!("Layouts"), 2, of(|t| matches!(t, Tab::Layout(..)))),
        (tl!("Documents"), 3, of(|t| matches!(t, Tab::Doc(_)))),
    ];
    app.ui.doc_tabs.groups = kinds
        .into_iter()
        .filter(|k| !k.2.is_empty())
        .map(|(name, colour, tabs)| Group { name: name.to_string(), colour, folded: false, tabs })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_stand_together_fold_and_follow_a_new_name() {
        let mut app = RustGisApp::with_sample();
        for n in ["A", "B"] {
            app.run("map.new", serde_json::json!({"name": n})).unwrap();
        }
        crate::doctabs::open(&mut app, Doc::Document);
        new_group(&mut app, "map:A");
        put(&mut app, "doc:Document", Some(0));
        follow(&mut app);
        let names = |app: &RustGisApp| -> Vec<String> {
            row(all(app), &app.ui.doc_tabs.groups, in_view(app).as_ref())
                .iter()
                .map(|s| match s {
                    Slot::Chip(g) => format!("({g})"),
                    Slot::Tab(t, _) => t.key(),
                })
                .collect()
        };
        assert_eq!(names(&app)[1..], ["(0)", "map:A", "doc:Document", "map:B"]);
        // Folded: the one in view stays.
        app.ui.doc_tabs.groups[0].folded = true;
        assert_eq!(names(&app)[1..], ["(0)", "doc:Document", "map:B"]);
        app.session.project.maps[1].name = "Rice".into();
        follow(&mut app);
        assert_eq!(app.ui.doc_tabs.groups[0].tabs, ["map:Rice", "doc:Document"]);
        crate::doctabs::keep_in_project(&mut app);
        let kept = app.ui.doc_tabs.groups.clone();
        app.ui.doc_tabs.groups.clear();
        crate::doctabs::follow_project(&mut app);
        assert_eq!(app.ui.doc_tabs.groups, kept);
        app.session.project.maps.remove(1);
        follow(&mut app);
        assert_eq!(app.ui.doc_tabs.groups[0].tabs, ["doc:Document"]);
        by_kind(&mut app);
        assert_eq!(app.ui.doc_tabs.groups.len(), 2);
    }

    /// A layout of several pages is one tab, in its group whatever page is open, and comes back at
    /// the page it was left at.
    #[test]
    fn a_layout_of_several_pages_is_one_tab() {
        let mut app = RustGisApp::with_sample();
        app.run("layout.new", serde_json::json!({"template": "blank", "name": "Sheet"})).unwrap();
        let view = in_view(&app).unwrap();
        assert_eq!(view.key(), "layout:Sheet");
        new_group(&mut app, "layout:Sheet");
        follow(&mut app);
        app.run("layout.addPage", serde_json::json!({"count": 2})).unwrap();
        follow(&mut app);
        assert_eq!(in_view(&app), Some(view.clone()));
        assert_eq!(all(&app).iter().filter(|t| matches!(t, Tab::Layout(..))).count(), 1);
        assert_eq!(app.ui.doc_tabs.groups[0].tabs, ["layout:Sheet"]);
        app.run("layout.splitPage", serde_json::json!({})).unwrap();
        assert_eq!(all(&app).iter().filter(|t| matches!(t, Tab::Layout(..))).count(), 2);
        let page = app.session.project.layouts.iter().position(|l| l.name == "Sheet, page 2").unwrap();
        app.run("layout.activate", serde_json::json!({"layout": page})).unwrap();
        let mut fonts = false;
        let mut h = egui_kittest::Harness::builder().build_ui_state(
            move |ui, app: &mut RustGisApp| {
                if fonts {
                    crate::layoutview::show(app, ui);
                } else {
                    crate::theme::install_fonts(ui.ctx(), &[], None);
                    fonts = true;
                }
            },
            app,
        );
        h.run_steps(3);
        let app = h.state_mut();
        app.run("layout.close", serde_json::Value::Null).unwrap();
        show(app, &view);
        assert_eq!(app.session.active_layout, Some(page));
    }
}
