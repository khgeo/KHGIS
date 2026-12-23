//! Documents in the view tabs: the attribute table, the Chart Gallery, the Report, the
//! Presentation and the Notebook, opened as tabs beside the maps and layouts (the New Document
//! button, ▾ by New Map) and shown full size in the map's place. They work on the project's data
//! as the panes do (the same state, no copies); a document shown in a tab isn't also shown as a
//! side pane. The tabs open are kept with the project.

use egui::Ui;
use serde_json::{Value, json};

use crate::RightPane;
use crate::RustGisApp;
use crate::theme::Tokens;

/// A document a view tab can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Doc {
    Table,
    Spreadsheet,
    Dashboard,
    Document,
    Form,
    Charts,
    Statistics,
    Report,
    Presentation,
    Notebook,
}

impl Doc {
    pub const ALL: [Doc; 10] = [
        Doc::Table,
        Doc::Spreadsheet,
        Doc::Dashboard,
        Doc::Document,
        Doc::Form,
        Doc::Charts,
        Doc::Statistics,
        Doc::Report,
        Doc::Presentation,
        Doc::Notebook,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Doc::Table => "Attribute Table",
            Doc::Spreadsheet => "Spreadsheet",
            Doc::Dashboard => "Dashboard",
            Doc::Document => "Document",
            Doc::Form => "Form",
            Doc::Charts => "Chart Gallery",
            Doc::Statistics => "Statistics",
            Doc::Report => "Report",
            Doc::Presentation => "Presentation",
            Doc::Notebook => "Notebook",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Doc::Table => "table",
            Doc::Spreadsheet => "calculate",
            Doc::Dashboard => "chart_gallery",
            Doc::Document => "pane",
            Doc::Form => "form",
            Doc::Charts => "chart_gallery",
            Doc::Statistics => "stats",
            Doc::Notebook => "python",
            Doc::Report | Doc::Presentation => "pane",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Doc::Table => "The active layer's attribute table, full size: rows, sorting, statistics and editing",
            Doc::Spreadsheet => "Cells with formulas and sheets; loads a layer's attributes and saves as a layer",
            Doc::Dashboard => "Cards of numbers, charts, top rows and a map, live with the data and the selection",
            Doc::Document => "A report in blocks: headings, text, tables, charts and maps from the data; exports as PDF and Word",
            Doc::Form => "Records one at a time: a form to look through and fill in, with those linked to each (a household's members)",
            Doc::Charts => "Charts of a layer's fields, picked by what they show",
            Doc::Statistics => "Tests and models of a layer or a sheet, as R's, and the map's own: clusters, hot spots, trends",
            Doc::Report => "A report of a layer's features: fields, groups, statistics and pictures",
            Doc::Presentation => "Pages to present: maps, layouts and text",
            Doc::Notebook => "Text and command cells, run in place",
        }
    }

    /// The side pane that shows the same document.
    fn pane(self) -> Option<RightPane> {
        match self {
            Doc::Table | Doc::Spreadsheet | Doc::Dashboard | Doc::Document | Doc::Form | Doc::Statistics => None,
            Doc::Charts => Some(RightPane::Charts),
            Doc::Report => Some(RightPane::Report),
            Doc::Presentation => Some(RightPane::Presentation),
            Doc::Notebook => Some(RightPane::Notebook),
        }
    }
}

/// The document tabs open, the one shown (else a map, layout or model is), and the map and layout
/// in view when it was shown: another one coming into view (a tab, a command, the Browser) shows
/// it instead.
#[derive(Default)]
pub struct Docs {
    pub open: Vec<Doc>,
    pub active: Option<Doc>,
    seen: (usize, Option<usize>),
    /// [`tools_unsaved`]'s last answer and when.
    unsaved: std::cell::Cell<Option<(web_time::Instant, bool)>>,
}

/// Whether `doc` is the document shown in the map's place.
pub fn shows(app: &RustGisApp, doc: Doc) -> bool {
    app.chrome.is_none() && app.ui.doc_tabs.active == Some(doc)
}

/// A tab shown that keeps its own Undo and Redo (the Spreadsheet, the Document): the toolbar's
/// Undo and Redo act on it, not on the project.
pub(crate) fn owns_undo(app: &RustGisApp) -> bool {
    shows(app, Doc::Spreadsheet) || shows(app, Doc::Document)
}

/// Whether that tab has a change to undo (or redo).
pub(crate) fn can_undo(app: &RustGisApp, redo: bool) -> bool {
    if shows(app, Doc::Document) {
        app.ui.document.can_undo(redo)
    } else {
        let b = &app.ui.sheet.book;
        if redo { !b.redo.is_empty() } else { !b.undo.is_empty() }
    }
}

/// Undoes (or redoes) the tab's last change.
pub(crate) fn undo(app: &mut RustGisApp, redo: bool) {
    if shows(app, Doc::Document) {
        app.ui.document.undo(redo);
    } else if redo {
        app.ui.sheet.book.redo();
    } else {
        app.ui.sheet.book.undo();
    }
}

fn view_key(app: &RustGisApp) -> (usize, Option<usize>) {
    (app.session.project.active_map, app.session.active_layout)
}

/// Opens `doc` as a tab (after the others, if it isn't one yet) and shows it; its side pane, if
/// open, closes, so it is shown once.
pub fn open(app: &mut RustGisApp, doc: Doc) {
    if let Some(p) = doc.pane() {
        app.ui.close_right(p);
    }
    if doc == Doc::Table && app.session.table_layer.is_none() && app.session.table_standalone.is_none() {
        // The active layer's table, if there is one; else the tab says how to open one.
        let _ = app.run("table.open", Value::Null);
    }
    let d = &mut app.ui.doc_tabs;
    if !d.open.contains(&doc) {
        d.open.push(doc);
    }
    d.active = Some(doc);
    app.mb.active = false;
    app.ui.doc_tabs.seen = view_key(app);
}

/// Closes `doc`'s tab; the map or layout comes back into view if it was shown.
pub fn close(app: &mut RustGisApp, doc: Doc) {
    let d = &mut app.ui.doc_tabs;
    d.open.retain(|x| *x != doc);
    if d.active == Some(doc) {
        d.active = None;
    }
}

/// Hides the document shown when something else came into view: another map or layout, the
/// model, or its own side pane opened.
pub fn follow(app: &mut RustGisApp) {
    let Some(doc) = app.ui.doc_tabs.active else { return };
    let pane_open = doc.pane().is_some_and(|p| app.ui.right_open.contains(&p));
    if app.mb.shown() || view_key(app) != app.ui.doc_tabs.seen || pane_open {
        app.ui.doc_tabs.active = None;
    }
    if pane_open {
        app.ui.doc_tabs.open.retain(|x| *x != doc);
    }
}

/// Stops showing a document: a map or layout tab was clicked.
pub fn leave(app: &mut RustGisApp) {
    app.ui.doc_tabs.active = None;
}

/// The document shown, full size in the map's place.
pub fn show(app: &mut RustGisApp, ui: &mut Ui, doc: Doc) {
    let t = Tokens::get(ui.ctx());
    match doc {
        Doc::Spreadsheet => crate::sheetview::show(app, ui),
        Doc::Dashboard => crate::dashboard::show(app, ui),
        Doc::Document => crate::document::show(app, ui),
        Doc::Form => crate::formview::show(app, ui),
        Doc::Statistics => crate::statistics::show(app, ui),
        Doc::Table => {
            if app.session.table_layer.is_none() && app.session.table_standalone.is_none() {
                egui::Frame::NONE.inner_margin(egui::Margin::same(24)).show(ui, |ui| {
                    ui.label(egui::RichText::new(tl!("No table is open.")).size(15.0));
                    ui.label(egui::RichText::new(tl!("Select a layer in the Layers pane, then open its table.")).color(t.text_dim));
                    if ui.button(tl!("Open the Active Layer's Table")).clicked() {
                        let _ = app.run("table.open", Value::Null);
                    }
                });
            } else {
                crate::table::show_in_tab(app, ui);
            }
        }
        _ => {
            egui::Frame::NONE.fill(t.pane).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::vertical().id_salt(("doctab_scroll", doc.title())).auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                        // As wide as reads well on a large screen; the Notebook and Presentation take it all.
                        if !matches!(doc, Doc::Notebook | Doc::Presentation) {
                            ui.set_max_width(ui.available_width().min(980.0));
                        }
                        match doc {
                            Doc::Charts => crate::chartpane::pane(app, ui),
                            Doc::Report => crate::reportpane::report(app, ui, &t),
                            Doc::Presentation => crate::docpanes::presentation(app, ui, &t),
                            Doc::Notebook => crate::docpanes::notebook(app, ui, &t),
                            Doc::Table | Doc::Spreadsheet | Doc::Dashboard | Doc::Document | Doc::Form | Doc::Statistics => {}
                        }
                    });
                });
            });
        }
    }
}

/// The New Document menu: the documents a tab can show.
pub fn new_menu(app: &mut RustGisApp, ui: &mut Ui) {
    if ui.button(tl!("New Map")).clicked() {
        let _ = app.run("map.new", Value::Null);
        ui.close();
    }
    if ui.button(tl!("New Layout")).clicked() {
        let _ = app.run("layout.new", json!({}));
        ui.close();
    }
    ui.separator();
    for doc in Doc::ALL {
        if ui.button(tl!(doc.title())).on_hover_text(tl!(doc.tip())).clicked() {
            open(app, doc);
            ui.close();
        }
    }
}

/// What the Spreadsheet, Dashboard and Document hold, as the project keeps them, with their keys.
fn tools(app: &RustGisApp) -> [(&'static str, Option<Value>); 4] {
    [
        (crate::sheetview::KEY, crate::sheetview::kept(app)),
        (crate::dashboard::KEY, crate::dashboard::kept(app)),
        (crate::document::KEY, crate::document::kept(app)),
        (crate::formview::KEY, crate::formview::kept(app)),
    ]
}

impl Docs {
    /// Looks at [`tools_unsaved`] again now (a project opened, saved or edited by a command).
    pub fn forget_unsaved(&self) {
        self.unsaved.set(None);
    }
}

/// Whether the Spreadsheet, Dashboard, Document or a form changed since the project was saved or
/// opened: they are kept with the project only when it is saved (as opened, each is kept back
/// the way it is written, so an older project's isn't taken for a change). Looked at again a
/// second after the last look: they can be large.
pub fn tools_unsaved(app: &RustGisApp) -> bool {
    let now = web_time::Instant::now();
    if let Some((at, v)) = app.ui.doc_tabs.unsaved.get()
        && now.duration_since(at).as_secs_f32() < 1.0
    {
        return v;
    }
    let settings = &app.session.project.tool_settings;
    let changed = tools(app).iter().any(|(k, v)| v.as_ref() != settings.get(*k));
    app.ui.doc_tabs.unsaved.set(Some((now, changed)));
    changed
}

/// The project's setting key for the document tabs.
const KEY: &str = "documentTabs";

/// Keeps the tabs open with the project (when saved).
pub fn keep_in_project(app: &mut RustGisApp) {
    let v = json!({"open": app.ui.doc_tabs.open});
    let settings = &mut app.session.project.tool_settings;
    if app.ui.doc_tabs.open.is_empty() {
        settings.remove(KEY);
    } else if settings.get(KEY) != Some(&v) {
        settings.insert(KEY.to_string(), v);
    }
}

/// The tabs the project now open had; none shown until clicked.
pub fn follow_project(app: &mut RustGisApp) {
    let open = app.session.project.tool_settings.get(KEY).and_then(|v| serde_json::from_value::<Vec<Doc>>(v["open"].clone()).ok());
    app.ui.doc_tabs.open = open.unwrap_or_default();
    app.ui.doc_tabs.active = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_document_has_a_title_and_a_tip() {
        for d in Doc::ALL {
            assert!(!d.title().is_empty() && !d.tip().is_empty());
        }
        let v = serde_json::to_value(Doc::ALL).unwrap_or_default();
        let back: Vec<Doc> = serde_json::from_value(v).unwrap_or_default();
        assert_eq!(back, Doc::ALL.to_vec());
    }

    #[test]
    fn document_edits_are_unsaved_changes_until_saved() {
        let mut app = RustGisApp::with_sample();
        assert!(!tools_unsaved(&app));
        app.ui.document.blocks.push(crate::document::Block::new(crate::document::Kind::Text));
        app.ui.doc_tabs.forget_unsaved();
        assert!(tools_unsaved(&app) && app.unsaved());
        crate::document::keep_in_project(&mut app);
        app.ui.doc_tabs.forget_unsaved();
        assert!(!tools_unsaved(&app));
        app.ui.sheet.book.set(vec![((0, 0), "1".into())]);
        app.ui.doc_tabs.forget_unsaved();
        assert!(tools_unsaved(&app));
    }
}
