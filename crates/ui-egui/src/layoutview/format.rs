//! The Format pane of the selected layout element; each element's own rows are in its file under `format/`.

mod anchor;
mod chart;
mod checklist;
mod colorbar;
mod exploded;
mod frame;
mod legend;
mod legend_breaks;
mod north;
mod picture;
mod scalebar;
mod shapes;
mod table;
mod text;

use super::*;
use crate::RustGisApp;
use crate::theme::{Tokens, semibold};
use crate::widgets::Dragged;
use anchor::*;
use chart::*;
use colorbar::*;
use egui::{Color32, Ui, vec2};
use exploded::*;
use frame::*;
use legend::*;
use north::*;
use picture::*;
use rustgis_engine::map::layout::{
    Element, ElementKind, FrameShape, INK, LAYOUT_TEXT_SIZE, Layout, MAX_BACKGROUND_PADDING, MAX_BACKGROUND_RADIUS, MAX_BACKGROUND_WIDTH,
    Orientation,
};
use rustgis_engine::map::symbology::Dash;
use scalebar::*;
use serde_json::{Value, json};
use shapes::*;
use std::sync::Arc;
use table::*;
use text::*;

/// A row picking horizontal or vertical: the one picked when it changes, as its command code.
pub(super) fn orientation_row(ui: &mut Ui, current: Orientation) -> Option<&'static str> {
    ui.label(tl!("Orientation"));
    let mut picked = None;
    ui.horizontal(|ui| {
        for (label, o, code) in [("Horizontal", Orientation::Horizontal, "horizontal"), ("Vertical", Orientation::Vertical, "vertical")] {
            if ui.selectable_label(current == o, tl!(label)).clicked() && current != o {
                picked = Some(code);
            }
        }
    });
    ui.end_row();
    picked
}

/// A field text is typed into.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Field {
    /// One of the element's own, by its command key.
    Own(&'static str),
    /// A legend's own text for a layer, or for one of that layer's classes (#3436).
    Label { layer: Arc<str>, class: Option<Arc<str>> },
}

impl From<&'static str> for Field {
    fn from(key: &'static str) -> Self {
        Field::Own(key)
    }
}

/// A field's text, by the layout's place, the element and the field.
pub(super) type DraftKey = (usize, u32, Field);

/// The text a legend has of its own for a layer or a class of it; empty without one, or on any
/// other element.
pub(super) fn legend_text(kind: &ElementKind, layer: &str, class: Option<&str>) -> String {
    let ElementKind::Legend { labels, class_labels, .. } = kind else { return String::new() };
    let text = match class {
        Some(class) => class_labels.of(layer).and_then(|own| own.get(class)),
        // By its name in any case, as the legend draws it.
        None => labels.get(layer).or_else(|| labels.iter().find(|(n, _)| n.eq_ignore_ascii_case(layer)).map(|(_, l)| l)),
    };
    text.cloned().unwrap_or_default()
}

/// A section line's place among its frame's, for the name box `field` is.
pub(super) fn section_place(field: &Field) -> Option<usize> {
    match field {
        Field::Own(f) => SECTION_NAMES.iter().position(|n| n == f),
        Field::Label { .. } => None,
    }
}

/// The Filter box of a map frame shaped by a layer's polygons (#3457): it is sent inside the
/// frame's `shape`, with its layer.
pub(super) const SHAPE_FILTER: &str = "shape filter";

/// The coordinate system boxes of a frame's grids, by the grid's place (#4019).
pub(super) const GRID_CRS: [&str; rustgis_engine::map::layout::MAX_GRIDS] = ["crs", "crs1", "crs2", "crs3"];

/// A grid's place among its frame's, for the coordinate system box `field` is.
pub(super) fn grid_place(field: &Field) -> Option<usize> {
    match field {
        Field::Own(f) => GRID_CRS.iter().position(|n| n == f),
        Field::Label { .. } => None,
    }
}

/// The `layout.update` parameters giving `field`, whose value is `current`, the text `text`.
pub(super) fn field_change(field: &Field, current: &str, text: String) -> Value {
    let grid = grid_place(field);
    match field {
        // A section line is told by its name; a grid's coordinate system is as the box sends it.
        Field::Own(_) if section_place(field).is_some() => json!({"section": {"name": current, "newName": text}}),
        // Trimmed again: the command reads the text as given, and `save_fields` already trimmed it.
        Field::Own(_) if grid.is_some() => match grid {
            Some(n @ 1..) => json!({"grid": {"crs": text.trim(), "index": n}}),
            _ => json!({"grid": {"crs": text.trim()}}),
        },
        // An emptied unit label gives the unit's abbreviation back.
        Field::Own("unitLabel") if text.is_empty() => json!({"unitLabel": Value::Null}),
        Field::Own(key) => json!({*key: text}),
        Field::Label { layer, class: None } => json!({"labels": {&**layer: text}}),
        Field::Label { layer, class: Some(class) } => json!({"classLabels": {&**layer: {&**class: text}}}),
    }
}

/// A text a field sent to its element ([`send`]).
pub(super) struct Sent {
    /// The value the element had: another one drops the text.
    pub(super) was: String,
    text: String,
    /// Set when its field was drawn or saved this frame. [`super::save_drafts`] keeps the text of
    /// the element shown: an own field's while drawn, a legend label's while its value is `was`.
    pub(super) drawn: bool,
}

/// What a text field holding `current` shows: the text being typed, else the one it sent while the
/// element still has the value it was typed over (so the command refused it, #3348), else `current`.
pub(super) fn draft(app: &mut RustGisApp, key: &DraftKey, current: &str) -> String {
    // A value set since, by this text or from elsewhere, drops what was sent.
    if app.layout.sent.get(key).is_some_and(|s| s.was != current) {
        app.layout.sent.remove(key);
    }
    let kept = app.layout.sent.get_mut(key).map(|s| {
        s.drawn = true;
        s.text.clone()
    });
    app.layout.typing.remove(key).or(kept).unwrap_or_else(|| current.to_string())
}

/// What a text field gives its element on losing focus: `text`, when it differs from `current`
/// and wasn't sent already, kept for [`draft`] in case it is refused. A field is left more than
/// once with the same refused text (egui says so again, the user clicks in and out): it is said
/// once.
pub(super) fn send(app: &mut RustGisApp, key: &DraftKey, current: &str, text: String) -> Option<String> {
    // A name is trimmed by its command: spaces alone around it change nothing. A blank element
    // name is ignored without a word, so it isn't kept either.
    // A blank label where the legend has none of its own changes nothing either.
    let unchanged = match &key.2 {
        Field::Own("name") => text.trim() == current || text.trim().is_empty(),
        Field::Own(f) => SECTION_NAMES.contains(f) && text.trim() == current,
        Field::Label { .. } => current.is_empty() && text.trim().is_empty(),
    };
    if text == current || unchanged {
        app.layout.sent.remove(key);
        return None;
    }
    if app.layout.sent.get(key).is_some_and(|s| s.was == current && s.text == text) {
        return None;
    }
    app.layout.sent.insert(key.clone(), Sent { was: current.to_string(), text: text.clone(), drawn: true });
    Some(text)
}

/// A text field whose typing is kept in the view's state while it has focus. Returns the new text
/// when the field loses focus with a change; one the element doesn't take stays in the field.
pub(super) fn text_field(
    app: &mut RustGisApp,
    ui: &mut Ui,
    key: (usize, u32, &'static str),
    current: &str,
    multiline: bool,
    label_id: egui::Id,
) -> Option<String> {
    hinted_text_field(app, ui, key, current, multiline, None, label_id)
}

/// [`text_field`] showing `hint` while it's empty.
pub(super) fn hinted_text_field(
    app: &mut RustGisApp,
    ui: &mut Ui,
    key: (usize, u32, &'static str),
    current: &str,
    multiline: bool,
    hint: Option<&str>,
    label_id: egui::Id,
) -> Option<String> {
    let key = (key.0, key.1, Field::Own(key.2));
    let mut buf = draft(app, &key, current);
    let mut edit = if multiline {
        egui::TextEdit::multiline(&mut buf).desired_rows(3).desired_width(240.0)
    } else {
        egui::TextEdit::singleline(&mut buf)
    };
    if let Some(hint) = hint {
        edit = edit.hint_text(hint);
    }
    let r = ui.add(edit).labelled_by(label_id);
    if r.lost_focus() {
        return send(app, &key, current, buf);
    }
    if r.has_focus() {
        app.layout.typing.insert(key, buf);
    }
    None
}

/// One number of a [`pair_row`]: its tag ahead of it ("X", "W"), its value, its drag's key, its
/// unit and the name its tooltip gives it ("X (mm)").
pub(super) struct Half<'a> {
    pub tag: &'a str,
    pub value: f64,
    pub drag: egui::Id,
    pub suffix: &'a str,
    pub name: &'a str,
}

/// Two numbers side by side in one row of a properties grid (X and Y, width and height), each
/// tagged ahead and named by the row's label, so a pane is two columns where the pair belongs
/// together: the one changed, as (its index, its value), once its edit or drag settles.
pub(super) fn pair_row(
    ui: &mut Ui,
    label: &str,
    halves: [Half<'_>; 2],
    speed: f64,
    range: std::ops::RangeInclusive<f64>,
) -> Option<(usize, f64)> {
    let input_label = ui.label(tl!(label));
    let mut changed = None;
    ui.horizontal(|ui| {
        // Each at least as wide as the other, so the pair lines up as two columns.
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.spacing_mut().interact_size.x = 84.0;
        for (i, h) in halves.iter().enumerate() {
            let mut v = h.value;
            let drag = Dragged::lend(ui, h.drag, &mut v);
            let r = ui
                .add(
                    egui::DragValue::new(&mut v)
                        .update_while_editing(false)
                        .range(range.clone())
                        .speed(speed)
                        .max_decimals(1)
                        .prefix(format!("{}  ", tl!(h.tag)))
                        .suffix(h.suffix),
                )
                .labelled_by(input_label.id)
                .on_hover_text(tl!(h.name));
            if drag.settled(ui, &r, &mut v) && (v - h.value).abs() > 1e-6 {
                changed = Some((i, v));
            }
        }
    });
    ui.end_row();
    changed
}

/// An outline in a map frame's properties (its extent indicator, its border): the command key its
/// changes go under, its width's drag id, and its colour and width (points) within `range`.
pub(super) struct Outline {
    key: &'static str,
    drag: egui::Id,
    color: rustgis_engine::map::Rgba,
    width: f64,
    range: std::ops::RangeInclusive<f64>,
}

/// An outline's Color and Line width rows, one component for the extent indicator and the border
/// (#2557): each change goes to `update` as `{key: {"color"|"width": …}}`, the width with `hint`
/// on hover.
pub(super) fn outline_rows(
    app: &mut RustGisApp,
    ui: &mut Ui,
    grid: impl egui::AsIdSalt,
    line: Outline,
    hint: Option<&str>,
    update: &dyn Fn(&mut RustGisApp, Value),
) {
    // One row: the colour, then the width beside it.
    egui::Grid::new(grid).num_columns(2).min_col_width(crate::textform::LABEL_W).show(ui, |ui| {
        let input_label = ui.label(tl!("Line"));
        ui.horizontal(|ui| {
            let mut c = crate::theme::c32(line.color);
            let resp = crate::widgets::color_button(ui, &mut c).on_hover_text(tl!("Color"));
            if resp.changed() {
                crate::widgets::one_step_per_press(app, &resp);
                update(app, json!({line.key: {"color": crate::theme::rgba(c).hex()}}));
            }
            let mut w = line.width;
            let drag = Dragged::lend(ui, line.drag, &mut w);
            let r = ui
                .add(egui::DragValue::new(&mut w).update_while_editing(false).range(line.range).speed(0.05).max_decimals(2).suffix(" pt"))
                .labelled_by(input_label.id)
                .on_hover_text(hint.unwrap_or(tl!("Line width")));
            if drag.settled(ui, &r, &mut w) && (w - line.width).abs() > 1e-6 {
                update(app, json!({line.key: {"width": w}}));
            }
        });
        ui.end_row();
    });
}

/// The Format pane (#516): the selected layout element's properties, while its layout is on
/// screen: in its own window, or in the view unless Model Designer is there. Otherwise it waits
/// for a selection.
pub fn format(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let on_screen = app.session.active_layout.filter(|_| !app.mb.shown() || super::window::detached(app));
    let layout = on_screen.and_then(|li| Some((li, shown_layout(app, li)?)));
    let selected = layout.as_ref().and_then(|(li, l)| Some((*li, app.layout.selected.filter(|id| l.element(*id).is_some())?)));
    // The QGIS layout: the Items list above the properties, as QGIS docks its Items panel.
    if app.ui.qgis_layout
        && let Some((li, l)) = layout.as_ref()
    {
        // Its tabs: Items, and Auto Layout's gallery of finished layouts in several styles.
        if super::auto::tabs(app, ui) {
            super::auto::panel(app, ui, l, t);
            return;
        }
        super::items::items_list(app, ui, l, *li, t);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tl!("Item Properties")).font(semibold(13.0)));
        ui.separator();
    }
    match (layout, selected) {
        (Some((li, layout)), Some(drawn)) => {
            app.layout.drawn = Some(drawn);
            let Some(e) = layout.element(drawn.1) else { return };
            // Where it is ("Layout: Text"), as the pane also formats a text on the map ("Map: Text").
            let heading = crate::i18n::fmt("Layout: {kind}", &[("kind", tl_raw!(e.kind.label()))]);
            ui.label(egui::RichText::new(heading).font(semibold(14.0)));
            ui.separator();
            // Visible and Locked (#536) side by side: a locked element's properties show but take
            // no change until it is unlocked.
            ui.horizontal(|ui| {
                let mut vis = e.visible;
                if ui
                    .add_enabled(!e.locked, egui::Checkbox::new(&mut vis, tl!("Visible")))
                    .on_hover_text(tl!("Drawn on the page and in every export"))
                    .changed()
                {
                    let _ = app.run("layout.update", json!({"layout": li, "element": e.id, "visible": vis}));
                }
                ui.add_space(12.0);
                let mut lock = e.locked;
                if ui
                    .checkbox(&mut lock, tl!("Locked"))
                    .on_hover_text(tl!("Keep it from being moved, resized, deleted or edited by mistake"))
                    .changed()
                {
                    let _ = app.run("layout.update", json!({"layout": li, "element": e.id, "locked": lock}));
                }
            });
            ui.add_enabled_ui(!e.locked, |ui| properties(app, ui, &layout, li));
            // The list stays usable on a locked frame: selecting one of them changes nothing of it.
            if let Some(placed) = placed_layout(app, li) {
                anchored_list(app, ui, &layout, &placed, e);
            }
            element_actions(app, ui, &layout, li, e.id);
        }
        // Nothing selected on a layout: the page's own settings, as QGIS's Layout properties.
        (Some((li, layout)), None) => page_properties(app, ui, &layout, li, t),
        _ => {
            ui.label(egui::RichText::new(tl!("Select an element to format it.")).color(t.text_dim));
        }
    }
}

/// The page's settings, shown when the bare page is clicked: its name, size (a standard one or
/// its own), orientation, width and height, colour and guides.
fn page_properties(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize, t: &Tokens) {
    use rustgis_engine::map::layout::PAGES;
    ui.label(egui::RichText::new(tl!("Layout: Page")).font(semibold(14.0)));
    ui.separator();
    let landscape = layout.width > layout.height;
    let (short, long) = (layout.width.min(layout.height), layout.width.max(layout.height));
    let current = PAGES.iter().find(|p| (p.2 - short).abs() < 0.5 && (p.3 - long).abs() < 0.5);
    egui::Grid::new(("layout_page", li)).num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        let input_label = ui.label(tl!("Name"));
        if let Some(name) = text_field(app, ui, (li, u32::MAX, "page_name"), &layout.name, false, input_label.id)
            && !name.trim().is_empty()
            && name != layout.name
        {
            let _ = app.run("layout.rename", json!({"layout": li, "newName": name.trim()}));
        }
        ui.end_row();
        let input_label = ui.label(tl!("Page"));
        let shown = current.map_or_else(|| tl!("Custom").to_string(), |p| tl!(p.1).to_string());
        egui::ComboBox::from_id_salt(("layout_page_size", li))
            .selected_text(shown)
            .width(170.0)
            .show_ui(ui, |ui| {
                for (id, label, w, h) in PAGES {
                    let text = format!("{}  ({w} × {h} mm)", tl!(*label));
                    if ui.selectable_label(current.is_some_and(|c| c.0 == *id), text).clicked() {
                        let o = if landscape { "landscape" } else { "portrait" };
                        let _ = app.run("layout.page", json!({"layout": li, "page": id, "orientation": o}));
                    }
                }
            })
            .response
            .labelled_by(input_label.id);
        ui.end_row();
        ui.label(tl!("Orientation"));
        ui.horizontal(|ui| {
            for (o, label, on) in [("portrait", "Portrait", !landscape), ("landscape", "Landscape", landscape)] {
                if ui.selectable_label(on, tl!(label)).clicked() && !on {
                    let _ = app.run("layout.page", json!({"layout": li, "orientation": o}));
                }
            }
        });
        ui.end_row();
        // Width and height on one row.
        let halves = [
            Half { tag: "W", value: layout.width, drag: egui::Id::unique(("page_w", li)), suffix: "", name: "Width (mm)" },
            Half { tag: "H", value: layout.height, drag: egui::Id::unique(("page_h", li)), suffix: "", name: "Height (mm)" },
        ];
        if let Some((i, v)) = pair_row(ui, "Size (mm)", halves, 1.0, 10.0..=5000.0) {
            let _ = app.run("layout.page", json!({"layout": li, if i == 0 { "width" } else { "height" }: v}));
        }
        let input_label = ui.label(tl!("Page color"));
        let paper = layout.paper.unwrap_or(rustgis_engine::map::Rgba::rgb(255, 255, 255));
        let mut c = crate::theme::c32(paper);
        let r = crate::widgets::color_button(ui, &mut c).labelled_by(input_label.id);
        if r.changed() {
            let picked = crate::theme::rgba(c);
            let _ = app.run(
                "layout.page",
                json!({"layout": li, "color": rustgis_engine::map::Rgba::rgb(picked.r(), picked.g(), picked.b()).hex()}),
            );
        }
        ui.end_row();
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(tl!("White Page")).clicked() {
            let _ = app.run("layout.page", json!({"layout": li, "color": null}));
        }
        let guides = !layout.guides.x.is_empty() || !layout.guides.y.is_empty();
        if ui.add_enabled(guides, egui::Button::new(tl!("Clear Guides"))).clicked() {
            let _ = app.run("layout.guides", json!({"layout": li, "clear": true}));
        }
    });
    ui.add_space(6.0);
    let n = layout.elements.len().to_string();
    ui.label(
        egui::RichText::new(crate::i18n::fmt("{n} items · Alt-click an item to pick the one under it", &[("n", &n)])).color(t.text_dim),
    );
}

/// What the Format pane says of a text's lines left out (#2346), below its box or past the 200
/// a text draws, as the page drawn counts them: `None` when they all fit.
pub(super) fn lines_left_out_label(loss: &rustgis_engine::render::layout::TextLoss) -> Option<String> {
    // Lines past the 200 a text draws aren't the box's: no box draws them. Lines left out of
    // both are said of both, as the command's notice says them.
    let n = || loss.left_out.max(1).to_string();
    match (loss.left_out, loss.at_least, loss.below_box, loss.past_limit) {
        (0, false, ..) => None,
        (1, false, _, false) => Some(tl!("1 line doesn't fit the box").to_string()),
        (_, false, _, false) => Some(crate::i18n::fmt("{n} lines don't fit the box", &[("n", &n())])),
        (_, true, _, false) => Some(crate::i18n::fmt("{n} or more lines don't fit the box", &[("n", &n())])),
        (_, false, true, true) => Some(crate::i18n::fmt("{n} lines don't fit the box or the 200 a text draws", &[("n", &n())])),
        (_, true, true, true) => Some(crate::i18n::fmt("{n} or more lines don't fit the box or the 200 a text draws", &[("n", &n())])),
        (1, false, false, true) => Some(tl!("1 line isn't drawn: a text draws 200 at most").to_string()),
        (_, false, false, true) => Some(crate::i18n::fmt("{n} lines aren't drawn: a text draws 200 at most", &[("n", &n())])),
        (_, true, false, true) => Some(crate::i18n::fmt("{n} or more lines aren't drawn: a text draws 200 at most", &[("n", &n())])),
    }
}

/// Each number kept across a drag until it is let go (#607): one key per layout, element and field.
pub(super) fn number_key(li: usize, element: u32, field: &str) -> egui::Id {
    egui::Id::unique(("layout_drag", li, element, field))
}

/// The turn of an element that turns, clockwise about its centre as a frame's bearing: 90 reads
/// top to bottom, -90 bottom to top.
fn rotation_row(app: &mut RustGisApp, ui: &mut Ui, li: usize, e: &Element, update: &dyn Fn(&mut RustGisApp, Value)) {
    let rotation = e.rotation();
    let input_label = ui.label(tl!("Rotation"));
    // The block around the wrapped row gives its grid row the height of every line (#3757).
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            let mut a = rotation;
            let drag = Dragged::lend(ui, number_key(li, e.id, "rotation"), &mut a);
            let r = ui
                .add(egui::DragValue::new(&mut a).update_while_editing(false).range(-180.0..=180.0).speed(1.0).max_decimals(1).suffix("°"))
                .labelled_by(input_label.id);
            if drag.settled(ui, &r, &mut a) && (a - rotation).abs() > 1e-6 {
                update(app, json!({"rotation": a}));
            }
            for quick in [0.0, 90.0, -90.0] {
                if ui.selectable_label(rotation == quick, format!("{quick:.0}°")).clicked() && rotation != quick {
                    update(app, json!({"rotation": quick}));
                }
            }
        });
    });
    ui.end_row();
}

/// The selected element's properties.
pub(super) fn properties(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, li: usize) {
    let Some(e) = app.layout.selected.and_then(|id| layout.element(id)).cloned() else { return };
    let id = e.id;
    // Each number kept across a drag until it is let go (#607): one key per layout, element and field.
    let drag_key = |field: &str| number_key(li, id, field);
    let update = |app: &mut RustGisApp, p: Value| {
        let mut p = p;
        p["layout"] = json!(li);
        p["element"] = json!(id);
        let _ = app.run("layout.update", p);
    };
    // Where the page draws it, for an element anchored to a place: its box stored isn't.
    let Some(placed) = placed_layout(app, li) else { return };
    let drawn = placed.element(id).unwrap_or(&e);
    crate::textform::section(ui, "Element", |ui| {
        egui::Grid::new(("layout_props", id)).num_columns(2).min_col_width(crate::textform::LABEL_W).spacing(vec2(8.0, 6.0)).show(
            ui,
            |ui| {
                let input_label = ui.label(tl!("Name"));
                if let Some(name) = text_field(app, ui, (li, id, "name"), &e.name, false, input_label.id) {
                    update(app, json!({"name": name}));
                }
                ui.end_row();
                // Position and size, two to a row as QGIS's Position and Size.
                for (label, a, b) in [
                    (
                        "Position (mm)",
                        Half { tag: "X", value: e.x, drag: drag_key("x"), suffix: "", name: "X (mm)" },
                        Half { tag: "Y", value: e.y, drag: drag_key("y"), suffix: "", name: "Y (mm)" },
                    ),
                    (
                        "Size (mm)",
                        Half { tag: "W", value: e.w, drag: drag_key("w"), suffix: "", name: "Width (mm)" },
                        Half { tag: "H", value: e.h, drag: drag_key("h"), suffix: "", name: "Height (mm)" },
                    ),
                ] {
                    // An anchored element's place is where its anchor puts it: read, not set.
                    if label == "Position (mm)" && e.anchor.is_some() {
                        ui.label(tl!(label));
                        // One the frame doesn't show is drawn nowhere.
                        let text = if e.visible && !drawn.visible { "–".to_string() } else { format!("{:.1}, {:.1}", drawn.x, drawn.y) };
                        ui.label(text);
                        ui.end_row();
                        continue;
                    }
                    let keys = if label == "Position (mm)" { ["x", "y"] } else { ["w", "h"] };
                    if let Some((i, v)) = pair_row(ui, label, [a, b], 0.5, -10_000.0..=10_000.0) {
                        update(app, json!({keys[i]: v}));
                    }
                }
                if e.kind.takes_anchor() {
                    anchor_rows(app, ui, layout, li, &e, drawn, &update);
                }
                if e.kind.takes_rotation() {
                    rotation_row(app, ui, li, &e, &update);
                }
                match &e.kind {
                    ElementKind::Text { .. } => text_rows(app, ui, &e, &update),
                    ElementKind::Legend { .. } => legend_property_rows(app, ui, li, &e, &update),
                    ElementKind::Colorbar { .. } => colorbar_rows(app, ui, layout, li, &e, &update),
                    ElementKind::MapFrame { .. } => frame_rows(app, ui, li, &e, &update),
                    ElementKind::NorthArrow { .. } => north_arrow_rows(app, ui, &e, &update),
                    ElementKind::Picture { .. } => picture_rows(app, ui, &e, &update),
                    ElementKind::ScaleBar { .. } => scale_bar_rows(app, ui, layout, li, &e, &update),
                    ElementKind::Chart { .. } => chart_rows(app, ui, layout, li, &e, &update),
                    ElementKind::Table { .. } => table_look(app, ui, li, &e, &update),
                    ElementKind::Rectangle { .. } | ElementKind::Ellipse { .. } => shape_rows(app, ui, li, &e, &update),
                    ElementKind::Line { .. } => line_rows(app, ui, li, &e, &update),
                    ElementKind::Exploded(_) => exploded_rows(app, ui, li, &e),
                    _ => {}
                }
                // A legend's, colorbar's, table's or chart's ink (#2257), on and off as a background
                // is: off is the default dark grey, which isn't the same as a dark grey ink (a table
                // keeps its white cells only without one). Turned on, it starts white over a dark
                // colour and dark grey otherwise (`first_ink`), so its text never disappears.
                if e.kind.takes_ink() {
                    let ink = e.kind.ink();
                    let input_label = ui.label(tl!("Ink"));
                    ui.horizontal(|ui| {
                        let mut on = ink.is_some();
                        let hint = tl!("Its own colour for its text and lines; off, the default dark grey");
                        if ui.checkbox(&mut on, "").labelled_by(input_label.id).on_hover_text(hint).changed() {
                            let ink = on.then(|| ink_where_drawn(layout, &app.session.project.maps, &e).hex());
                            update(app, json!({"color": ink}));
                        }
                        let Some(current) = ink else { return };
                        let mut c = crate::theme::c32(current);
                        let resp = crate::widgets::color_button(ui, &mut c);
                        if resp.changed() {
                            crate::widgets::one_step_per_press(app, &resp);
                            update(app, json!({"color": crate::theme::rgba(c).hex()}));
                        }
                    });
                    ui.end_row();
                }
            },
        );
    });
    text_section(app, ui, layout, li, &e, &update);
    legend_layers(app, ui, layout, li, &e, &update);
    table_columns(app, ui, layout, &e, &update);
    frame_sections(app, ui, layout, li, &e, &update);
    // Its background (#2257): a box behind its content, which a map frame, drawing its own paper,
    // doesn't take.
    if e.kind.takes_background() {
        crate::textform::section(ui, "Background", |ui| {
            let mut on = e.background.is_some();
            if ui.checkbox(&mut on, tl!("Background")).on_hover_text(tl!("A box behind the element, which moves with it.")).changed() {
                // Turned on, it starts white with no outline; the options below change it.
                update(app, json!({"background": if on { json!({}) } else { Value::Null }}));
            }
            let Some(b) = e.background else { return };
            egui::Grid::new(("layout_background", id)).num_columns(2).min_col_width(crate::textform::LABEL_W).spacing(vec2(8.0, 6.0)).show(
                ui,
                |ui| {
                    // Fill, then the outline's colour and width on one row; corners and padding on one.
                    let color = |app: &mut RustGisApp, ui: &mut Ui, key: &str, current: rustgis_engine::map::Rgba, tip: &str| {
                        let mut c = crate::theme::c32(current);
                        let resp = crate::widgets::color_button(ui, &mut c).on_hover_text(tl!(tip));
                        if resp.changed() {
                            crate::widgets::one_step_per_press(app, &resp);
                            update(app, json!({"background": {key: crate::theme::rgba(c).hex()}}));
                        }
                    };
                    ui.label(tl!("Fill"));
                    color(app, ui, "fill", b.fill, "Fill");
                    ui.end_row();
                    let input_label = ui.label(tl!("Outline"));
                    ui.horizontal(|ui| {
                        color(app, ui, "outline", b.outline, "Outline");
                        let mut v = b.width;
                        let drag = Dragged::lend(ui, drag_key("background_width"), &mut v);
                        let r = ui
                            .add(
                                egui::DragValue::new(&mut v)
                                    .update_while_editing(false)
                                    .range(0.0..=MAX_BACKGROUND_WIDTH)
                                    .speed(0.1)
                                    .max_decimals(1)
                                    .suffix(" pt"),
                            )
                            .labelled_by(input_label.id)
                            .on_hover_text(tl!("Outline width"));
                        if drag.settled(ui, &r, &mut v) && (v - b.width).abs() > 1e-6 {
                            update(app, json!({"background": {"width": v}}));
                        }
                    });
                    ui.end_row();
                    let halves = [
                        Half { tag: "Radius", value: b.radius, drag: drag_key("background_radius"), suffix: " mm", name: "Corner radius" },
                        Half { tag: "Pad", value: b.padding, drag: drag_key("background_padding"), suffix: " mm", name: "Padding" },
                    ];
                    if let Some((i, v)) = pair_row(ui, "Corners", halves, 0.1, 0.0..=MAX_BACKGROUND_RADIUS.max(MAX_BACKGROUND_PADDING)) {
                        let (key, most) = if i == 0 { ("radius", MAX_BACKGROUND_RADIUS) } else { ("padding", MAX_BACKGROUND_PADDING) };
                        update(app, json!({"background": {key: v.min(most)}}));
                    }
                },
            );
        });
    }
    ui.add_space(8.0);
    if let ElementKind::MapFrame { .. } = e.kind {
        ui.toggle_value(&mut app.layout.navigate, tl!("Pan and Zoom Map"))
            .on_hover_text(tl!("Drag inside map frames to pan their maps and turn the wheel to zoom them, instead of moving them."));
        ui.horizontal_wrapped(|ui| {
            for (label, to) in [("Zoom To Map View", "view"), ("Full Extent", "full"), ("Selection", "selection")] {
                if ui.button(tl!(label)).clicked() {
                    let _ = app.run("layout.frameZoom", json!({"layout": li, "element": id, "to": to}));
                }
            }
        });
    }
}

/// The dash pattern of a layout line or outline `width` points wide, picked from the Symbology
/// pane's presets (#1763), scaled by the width as that pane scales them: the pattern
/// `layout.update` takes (`[]` for solid) when one other than `dash` is picked. A pattern set by
/// command that isn't a preset shows as its lengths.
pub(super) fn dash_picked(ui: &mut Ui, salt: (&str, u32), dash: Option<Dash>, width: f64, label: egui::Id) -> Option<Vec<f32>> {
    let scale = (width as f32).max(1.0);
    let preset = |steps: Option<&[f32]>| steps.and_then(|s| Dash::new(&s.iter().map(|v| v * scale).collect::<Vec<_>>()));
    let shown = match crate::panes::DASH_PRESETS.iter().find(|(_, steps)| preset(*steps) == dash) {
        Some((name, _)) => tl!(name).to_string(),
        None => dash.map(|d| d.steps().iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" ")).unwrap_or_default(),
    };
    let mut picked = None;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (name, steps) in crate::panes::DASH_PRESETS {
                let d = preset(steps);
                if ui.selectable_label(d == dash, tl!(name)).clicked() && d != dash {
                    picked = Some(d.map_or_else(Vec::new, |d| d.steps().to_vec()));
                }
            }
        })
        .response
        .labelled_by(label);
    picked
}

/// A drop-down of `items` (shown text, whether it is the one set, the value it sends) showing
/// `current`, labelled by `label`; the value of the item picked, when it isn't the one set.
pub(super) fn choice(ui: &mut Ui, salt: (&str, u32), label: egui::Id, current: &str, items: &[(String, bool, Value)]) -> Option<Value> {
    let mut picked = None;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (text, set, value) in items {
                if ui.selectable_label(*set, text.as_str()).clicked() && !*set {
                    picked = Some(value.clone());
                }
            }
        })
        .response
        .labelled_by(label);
    picked
}

/// [`first_ink`] for `e` where the page draws it: an anchored element is read at the place its
/// anchor gives it, over what is drawn there, the pictures' bytes still in the stored layout.
pub(super) fn ink_where_drawn(layout: &Layout, maps: &[rustgis_engine::map::Map], e: &Element) -> rustgis_engine::map::Rgba {
    let page = rustgis_engine::render::layout::anchored_page(layout, maps);
    first_ink(&page, page.element(e.id).unwrap_or(e))
}

/// The ink an element starts with when Ink is turned on (#2257): white over what shows under its
/// text when that is dark, else the default dark grey, so its text never disappears. What shows is
/// read at the centre of its box: the page's colour (#2855), the fills drawn there by the visible
/// elements under it (#2953), those under a map or a picture hidden by it, then its own background.
pub(super) fn first_ink(layout: &Layout, e: &Element) -> rustgis_engine::map::Rgba {
    let centre = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let page = layout.paper.unwrap_or(rustgis_engine::map::Rgba::rgb(0xFF, 0xFF, 0xFF));
    let under = layout.elements.split(|u| u.id == e.id).next().unwrap_or_default();
    // What lies under the topmost map or picture there doesn't show.
    let from = under.iter().rposition(|u| u.visible && hides(u, centre)).map_or(0, |i| i + 1);
    let shown_under = under.iter().skip(from).filter(|u| u.visible);
    let fills = shown_under.flat_map(|u| fills_at(u, centre)).chain(e.background.map(|b| b.fill));
    let shown = fills.fold(Color32::from_rgb(page.r(), page.g(), page.b()), |below, fill| {
        let a = u16::from(fill.a());
        let over = |c: u8, under: u8| u8::try_from((u16::from(c) * a + u16::from(under) * (255 - a)) / 255).unwrap_or(u8::MAX);
        Color32::from_rgb(over(fill.r(), below.r()), over(fill.g(), below.g()), over(fill.b(), below.b()))
    });
    let white = rustgis_engine::map::Rgba::rgb(0xFF, 0xFF, 0xFF);
    if crate::theme::contrast(shown, Color32::WHITE) > crate::theme::contrast(shown, crate::theme::c32(INK)) { white } else { INK }
}

/// Whether `e` is a map or a picture covering a page point (mm): what lies under it there doesn't
/// show, and it has no one colour of its own. A map covers its shape, a picture its image as drawn,
/// fitted and centred in its box (transparent pixels counted as covering), or the whole box where
/// it doesn't decode and a placeholder is drawn. Only a picture whose box holds the point is
/// decoded.
fn hides(e: &Element, (x, y): (f64, f64)) -> bool {
    // The point in the box's unit square, and from the box's centre in millimetres.
    let (u, v) = ((x - e.x) / e.w, (y - e.y) / e.h);
    let (dx, dy) = (x - e.x - e.w / 2.0, y - e.y - e.h / 2.0);
    let in_box = (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v);
    match &e.kind {
        ElementKind::Picture { image, .. } => {
            in_box
                && rustgis_engine::render::picture_drawn_size(image).is_none_or(|(iw, ih)| {
                    let s = (e.w / f64::from(iw)).min(e.h / f64::from(ih));
                    dx.abs() <= f64::from(iw) * s / 2.0 && dy.abs() <= f64::from(ih) * s / 2.0
                })
        }
        ElementKind::MapFrame { shape, .. } => match shape {
            // A shape from a layer's polygons (#3457) is placed only as the frame is drawn: its box.
            FrameShape::Rectangle | FrameShape::Layer { .. } => in_box,
            FrameShape::Circle => dx.hypot(dy) <= e.w.min(e.h) / 2.0,
            FrameShape::Ellipse => (dx / e.w).hypot(dy / e.h) <= 0.5,
            FrameShape::Polygon(points) => winds_around(points, (u, v)),
        },
        _ => false,
    }
}

/// Whether the closed ring `points` winds around the point, as a frame's shape is filled.
fn winds_around(points: &[(f64, f64)], (x, y): (f64, f64)) -> bool {
    let edges = points.iter().zip(points.iter().cycle().skip(1));
    let turns: i64 = edges
        .map(|(&(ax, ay), &(bx, by))| {
            let left = (bx - ax) * (y - ay) - (x - ax) * (by - ay);
            if ay <= y && by > y && left > 0.0 {
                1
            } else if ay > y && by <= y && left < 0.0 {
                -1
            } else {
                0
            }
        })
        .sum();
    turns != 0
}

/// The fills `e` draws at a page point (mm), the lower first: its background's, rounded corners
/// counted as square, then a rectangle's or an ellipse's own. Maps, pictures, text and lines have
/// no one fill to read.
fn fills_at(e: &Element, (x, y): (f64, f64)) -> impl Iterator<Item = rustgis_engine::map::Rgba> {
    let (x, y) = e.unturned(x, y);
    let inside = |(bx, by, bw, bh): (f64, f64, f64, f64)| x >= bx && x <= bx + bw && y >= by && y <= by + bh;
    let background = e.background.filter(|_| inside(e.background_box())).map(|b| b.fill);
    // The point from the box's centre, in half widths and half heights: within 1 of it, the ellipse.
    let from_centre = (((x - e.x) / e.w) * 2.0 - 1.0).hypot(((y - e.y) / e.h) * 2.0 - 1.0);
    let shape = match e.kind {
        ElementKind::Rectangle { fill, .. } if inside((e.x, e.y, e.w, e.h)) => Some(fill),
        ElementKind::Ellipse { fill, .. } if from_centre <= 1.0 => Some(fill),
        _ => None,
    };
    background.into_iter().chain(shape)
}

/// A row of a layout element's text size in points, within [`LAYOUT_TEXT_SIZE`], labelled `label`
/// (#2581): the size it settles on when it differs from `current`.
pub(super) fn text_size_row(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>, key: egui::Id, current: f64) -> Option<f64> {
    points_row(ui, label, key, current, LAYOUT_TEXT_SIZE, None)
}

/// A row of a length in points, within `range`, labelled `label` and with `hover` over its box:
/// the value it settles on when it differs from `current`.
pub(super) fn points_row(
    ui: &mut egui::Ui,
    label: impl Into<egui::WidgetText>,
    key: egui::Id,
    current: f64,
    range: std::ops::RangeInclusive<f64>,
    hover: Option<&str>,
) -> Option<f64> {
    let input_label = ui.label(label);
    let mut pt = current;
    let drag = Dragged::lend(ui, key, &mut pt);
    let mut r = ui
        .add(egui::DragValue::new(&mut pt).update_while_editing(false).range(range).speed(0.1).max_decimals(1).suffix(" pt"))
        .labelled_by(input_label.id);
    if let Some(hover) = hover {
        r = r.on_hover_text(hover);
    }
    let settled = drag.settled(ui, &r, &mut pt) && (pt - current).abs() > 1e-6;
    ui.end_row();
    settled.then_some(pt)
}
