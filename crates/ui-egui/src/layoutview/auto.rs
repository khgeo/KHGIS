//! The Auto Layout tab of the QGIS layout's right pane: a gallery of finished map layouts in
//! several styles, the page, the arrangement and the texts, made with `khgis.autoLayout` from the
//! map view in one click.

use super::*;
use crate::RustGisApp;
use crate::theme::{Tokens, semibold};
use egui::{Color32, CornerRadius, Painter, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

/// One style in the gallery: its id in the form, the `layout.publication` style it asks for (by
/// `"style"`), or the old map sheet it asks for (by `"preset"`, which brings its own style).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AutoStyle {
    pub id: &'static str,
    pub style: Option<&'static str>,
    pub preset: Option<&'static str>,
}

/// The styles of the gallery, in its order: the sheets' styles, then the old map sheets.
pub(crate) const AUTO_STYLES: [AutoStyle; 10] = [
    AutoStyle { id: "panel", style: Some("panel"), preset: None },
    AutoStyle { id: "classic", style: Some("classic"), preset: None },
    AutoStyle { id: "banner", style: Some("banner"), preset: None },
    AutoStyle { id: "editorial", style: Some("editorial"), preset: None },
    AutoStyle { id: "modular", style: Some("modular"), preset: None },
    AutoStyle { id: "poster", style: Some("poster"), preset: None },
    AutoStyle { id: "edge", style: Some("edge"), preset: None },
    AutoStyle { id: "california", style: None, preset: Some("california") },
    AutoStyle { id: "british", style: None, preset: Some("british") },
    AutoStyle { id: "vintage", style: None, preset: Some("vintage") },
];

/// Where the surrounds go: `"best"` and the built-in arrangements, with their names.
const ARRANGEMENTS: [(&str, &str); 5] = [
    ("best", "Best for this map"),
    ("classic", "Locator top left, legend bottom left"),
    ("mirrored", "Mirrored: locator top right"),
    ("legendRight", "Legend bottom right"),
    ("legendTop", "Legend top left"),
];

/// The page's orientations: `None` takes the one the map comes out larger on.
const ORIENTATIONS: [(Option<&str>, &str); 3] = [(None, "Fit the map"), (Some("portrait"), "Portrait"), (Some("landscape"), "Landscape")];

/// What the Auto Layout tab is set to, kept while the program runs.
#[derive(Debug)]
pub struct AutoForm {
    /// The tab is shown in place of the Items list and the item properties.
    pub shown: bool,
    /// The style picked, by its index in [`AUTO_STYLES`].
    pub style: usize,
    /// The page size, by its id in `PAGES`.
    pub size: String,
    /// The orientation, by its index in [`ORIENTATIONS`].
    pub orientation: usize,
    /// The arrangement, by its index in [`ARRANGEMENTS`].
    pub arrangement: usize,
    /// The texts in Khmer (else in English); `None` follows the interface's language.
    pub khmer: Option<bool>,
    pub title: String,
    pub subtitle: String,
    /// The accent colour asked for; `None` takes the style's own.
    pub accent: Option<Color32>,
    /// The new layout takes the place of the open one.
    pub replace: bool,
}

impl Default for AutoForm {
    fn default() -> Self {
        AutoForm {
            shown: false,
            style: 0,
            size: "a4".into(),
            orientation: 0,
            arrangement: 0,
            khmer: None,
            title: String::new(),
            subtitle: String::new(),
            accent: None,
            replace: false,
        }
    }
}

/// A style's name and what it looks like, translated.
pub(crate) fn style_name(id: &str) -> (&'static str, &'static str) {
    match id {
        "california" => (tl!("California Sheet"), tl!("After the 1977 Geologic Map of California: a white sheet in dark brown ink.")),
        "british" => {
            (tl!("British Sheet"), tl!("After the 1969 Geological Map of the British Islands: a grey-white sheet with degree ticks."))
        }
        "vintage" => (tl!("Vintage Atlas"), tl!("An old atlas sheet: cream paper, sepia ink and a graticule with ticks.")),
        other => crate::ribbon::publication_style(other).unwrap_or((tl!("Classic"), "")),
    }
}

/// The parameters of `khgis.autoLayout` the form asks for, the open layout's name given when it is
/// to be replaced.
pub(crate) fn auto_params(form: &AutoForm, khmer: bool, open: Option<&str>) -> Value {
    let style = AUTO_STYLES.get(form.style).copied().unwrap_or(AUTO_STYLES[0]);
    let profile = match ORIENTATIONS.get(form.orientation).and_then(|o| o.0) {
        Some(o) => format!("{}-{o}", form.size),
        None => form.size.clone(),
    };
    let mut p = json!({"lang": if khmer { "km" } else { "en" }, "profile": profile});
    if let Some(s) = style.style {
        p["style"] = json!(s);
    }
    if let Some(preset) = style.preset {
        p["preset"] = json!(preset);
    }
    if let Some((id, _)) = ARRANGEMENTS.get(form.arrangement).filter(|a| a.0 != "best") {
        p["arrangement"] = json!(id);
    }
    for (key, text) in [("title", &form.title), ("subtitle", &form.subtitle)] {
        if !text.trim().is_empty() {
            p[key] = json!(text.trim());
        }
    }
    if let Some(c) = form.accent {
        p["accent"] = json!(crate::theme::rgba(c).hex());
    }
    if let Some(name) = open.filter(|_| form.replace) {
        p["replace"] = json!(name);
    }
    p
}

/// The right pane's tabs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    /// The Items list and the item properties.
    Items,
    /// Layers, masks, effects and tools, as an image editor has them.
    Design,
    Auto,
}

/// The tabs over the right pane, and the one shown.
pub(super) fn tabs(app: &mut RustGisApp, ui: &mut Ui) -> Tab {
    let now = if app.layout.auto.shown {
        Tab::Auto
    } else if app.layout.design.shown {
        Tab::Design
    } else {
        Tab::Items
    };
    let mut tab = now;
    ui.horizontal(|ui| {
        for (of, name, tip) in [
            (Tab::Items, "Items", "Every item of the page and its properties"),
            (Tab::Design, "Design", "Layers, blending, masks and effects, as in an image editor"),
            (Tab::Auto, "Auto Layout", "Make a finished map layout of the map view in one of several styles"),
        ] {
            let text = egui::RichText::new(tl!(name)).font(semibold(13.0));
            if ui.selectable_label(now == of, text).on_hover_text(tl!(tip)).clicked() {
                tab = of;
            }
        }
    });
    (app.layout.auto.shown, app.layout.design.shown) = (tab == Tab::Auto, tab == Tab::Design);
    ui.separator();
    tab
}

/// The Auto Layout tab: the style gallery, the page, the arrangement, the texts and the button.
pub(super) fn panel(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, t: &Tokens) {
    ui.label(egui::RichText::new(tl!("A finished layout of the map view: pick a style, then Make Layout.")).small().color(t.text_dim));
    ui.add_space(4.0);
    gallery(app, ui, layout, t);
    ui.add_space(6.0);
    let form = &mut app.layout.auto;
    egui::Grid::new("auto_layout_form").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        let label = ui.label(tl!("Page"));
        let current = rustgis_engine::map::layout::PAGES.iter().find(|p| p.0 == form.size).copied();
        let shown = current.map(|(_, l, w, h)| crate::ribbon::page_label(l, w, h)).unwrap_or_else(|| form.size.clone());
        egui::ComboBox::from_id_salt("auto_layout_page")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (id, l, w, h) in rustgis_engine::map::layout::PAGES {
                    if ui.selectable_label(form.size == *id, crate::ribbon::page_label(l, *w, *h)).clicked() {
                        form.size = (*id).to_string();
                    }
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();
        let label = ui.label(tl!("Orientation"));
        let current = ORIENTATIONS.get(form.orientation).map(|o| tl!(o.1)).unwrap_or_default();
        egui::ComboBox::from_id_salt("auto_layout_orientation")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (i, (_, name)) in ORIENTATIONS.iter().enumerate() {
                    ui.selectable_value(&mut form.orientation, i, tl!(name));
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();
        let label = ui.label(tl!("Arrangement"));
        let current = ARRANGEMENTS.get(form.arrangement).map(|a| tl!(a.1)).unwrap_or_default();
        egui::ComboBox::from_id_salt("auto_layout_arrangement")
            .selected_text(current)
            .width(170.0)
            .show_ui(ui, |ui| {
                for (i, (_, name)) in ARRANGEMENTS.iter().enumerate() {
                    ui.selectable_value(&mut form.arrangement, i, tl!(name));
                }
            })
            .response
            .on_hover_text(tl!("Where the locator, north arrow, legend and scale bar sit on the map"))
            .labelled_by(label.id);
        ui.end_row();
        ui.label(tl!("Language"));
        let mut khmer = form.khmer.unwrap_or_else(crate::khdata::khmer);
        ui.horizontal(|ui| {
            if ui.selectable_label(!khmer, "English").clicked() {
                khmer = false;
                form.khmer = Some(false);
            }
            if ui.selectable_label(khmer, "ខ្មែរ (Khmer)").clicked() {
                khmer = true;
                form.khmer = Some(true);
            }
        });
        ui.end_row();
        let label = ui.label(tl!("Title"));
        ui.add(egui::TextEdit::singleline(&mut form.title).hint_text(tl!("The active layer and the map's area")).desired_width(170.0))
            .labelled_by(label.id);
        ui.end_row();
        let label = ui.label(tl!("Subtitle"));
        ui.add(egui::TextEdit::singleline(&mut form.subtitle).hint_text(tl!("Map prepared with KHGIS")).desired_width(170.0))
            .labelled_by(label.id);
        ui.end_row();
        ui.label(tl!("Accent colour"));
        ui.horizontal(|ui| {
            let style = AUTO_STYLES.get(form.style).copied().unwrap_or(AUTO_STYLES[0]);
            let mut c = form.accent.unwrap_or_else(|| style_accent(style));
            if crate::widgets::color_button(ui, &mut c).changed() {
                form.accent = Some(c);
            }
            if form.accent.is_some() && ui.small_button(tl!("Style's own")).clicked() {
                form.accent = None;
            }
        });
        ui.end_row();
    });
    ui.add_space(4.0);
    ui.checkbox(&mut form.replace, tl!("Replace the open layout"))
        .on_hover_text(tl!("Try styles one after another without piling up layouts; one undo brings the old one back"));
    ui.add_space(6.0);
    let khmer = form.khmer.unwrap_or_else(crate::khdata::khmer);
    let params = auto_params(form, khmer, Some(&layout.name));
    let make =
        ui.add(egui::Button::new(egui::RichText::new(tl!("Make Layout")).font(semibold(13.0))).min_size(vec2(ui.available_width(), 28.0)));
    if make.clicked() {
        make_layout(app, params);
    }
}

/// Runs `khgis.autoLayout` with `p`: its warnings said, and the layout it made opened.
fn make_layout(app: &mut RustGisApp, p: Value) {
    match app.run("khgis.autoLayout", p) {
        Ok(r) => {
            let said: Vec<&str> = r["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).collect();
            if said.is_empty() {
                app.session.notify(tl!("Map layout made: Layout › Export to save it as PDF or an image.").to_string(), false);
            } else {
                app.session.notify(said.join("\n"), false);
            }
            // The new layout's items are new: nothing of the old one stays selected.
            app.layout.choose(Vec::new());
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The colour a style is shown in when no accent is asked for.
fn style_accent(style: AutoStyle) -> Color32 {
    let hex = match style.preset {
        Some("california") => "#4A423A",
        Some("british") => "#2B2A28",
        Some(_) => "#6B4A2B",
        None => match style.style.and_then(rustgis_engine::cmd::layout::publication_style_accent) {
            Some(c) => return crate::theme::c32(c),
            None => "#0891B2",
        },
    };
    rustgis_engine::map::Rgba::from_hex(hex).map(crate::theme::c32).unwrap_or(Color32::from_rgb(0x08, 0x91, 0xB2))
}

/// The styles as cards, two to a row, each with a picture of its page: a click picks one.
fn gallery(app: &mut RustGisApp, ui: &mut Ui, layout: &Layout, t: &Tokens) {
    let landscape = match ORIENTATIONS.get(app.layout.auto.orientation).and_then(|o| o.0) {
        Some(o) => o == "landscape",
        None => layout.width > layout.height,
    };
    let gap = 6.0;
    let w = ((ui.available_width() - gap) / 2.0).max(60.0);
    let thumb_h = if landscape { w * 0.62 } else { w * 0.9 };
    for row in AUTO_STYLES.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for style in row {
                let i = AUTO_STYLES.iter().position(|s| s.id == style.id).unwrap_or(0);
                let (name, about) = style_name(style.id);
                let (r, resp) = ui.allocate_exact_size(vec2(w, thumb_h + 22.0), Sense::click());
                let on = app.layout.auto.style == i;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                let fill = if on {
                    t.checked
                } else if resp.hovered() {
                    t.hover
                } else {
                    Color32::TRANSPARENT
                };
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(5), fill);
                p.rect_stroke(
                    r,
                    CornerRadius::same(5),
                    Stroke::new(if on { 1.5 } else { 1.0 }, if on { t.accent } else { t.border }),
                    egui::StrokeKind::Inside,
                );
                let area = Rect::from_min_size(r.min + vec2(5.0, 5.0), vec2(w - 10.0, thumb_h - 6.0));
                let accent = app.layout.auto.accent.filter(|_| on).unwrap_or_else(|| style_accent(*style));
                thumb(p, area, style.id, accent, landscape);
                p.text(
                    pos2(r.center().x, r.max.y - 11.0),
                    egui::Align2::CENTER_CENTER,
                    name,
                    egui::FontId::proportional(12.0),
                    if on { t.text } else { t.text_dim },
                );
                if resp.on_hover_text(about).clicked() {
                    app.layout.auto.style = i;
                }
            }
        });
        ui.add_space(gap);
    }
}

/// A small picture of a page in style `id` within `area`, `accent` its colour: where its title,
/// map, locator, legend and footer go.
pub(crate) fn thumb(p: &Painter, area: Rect, id: &str, accent: Color32, landscape: bool) {
    // The page, its shape kept, centred in the area.
    let aspect = if landscape { 297.0 / 210.0 } else { 210.0 / 297.0 };
    let (pw, ph) =
        if area.width() / area.height() > aspect { (area.height() * aspect, area.height()) } else { (area.width(), area.width() / aspect) };
    let page = Rect::from_center_size(area.center(), vec2(pw, ph));
    let at = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(page.lerp_inside(vec2(x0, y0)), page.lerp_inside(vec2(x1, y1)));
    let hex = |h: &str| rustgis_engine::map::Rgba::from_hex(h).map(crate::theme::c32).unwrap_or(Color32::WHITE);
    let ink = |c: Color32| Stroke::new(1.0, c);
    let paper = match id {
        "poster" => accent,
        "modular" => hex("#EEF1F4"),
        "california" => hex("#FDFCF8"),
        "british" => hex("#ECEBE8"),
        "vintage" => hex("#EFE3C6"),
        _ => Color32::WHITE,
    };
    let dark = match id {
        "california" => hex("#2B2622"),
        "vintage" => hex("#6B4A2B"),
        "british" => hex("#2B2A28"),
        _ => hex("#2A2F36"),
    };
    let sea = match id {
        "vintage" => hex("#D8CBAA"),
        "california" | "british" => hex("#E6EEF6"),
        _ => hex("#DCEFF5"),
    };
    let land = match id {
        "vintage" => hex("#E7D2A6"),
        "california" => hex("#E9D9B8"),
        "british" => hex("#D9D6CC"),
        _ => hex("#BFE3C0"),
    };
    p.rect_filled(page, CornerRadius::same(1), paper);
    p.rect_stroke(page, CornerRadius::same(1), Stroke::new(1.0, Color32::from_black_alpha(60)), egui::StrokeKind::Outside);
    // A map: sea with a piece of land, its outline in the ink.
    let map = |r: Rect, frame: bool| {
        p.rect_filled(r, CornerRadius::ZERO, sea);
        let pts: Vec<egui::Pos2> = [(0.18, 0.2), (0.62, 0.12), (0.86, 0.38), (0.78, 0.82), (0.4, 0.9), (0.12, 0.6)]
            .iter()
            .map(|&(x, y)| r.lerp_inside(vec2(x, y)))
            .collect();
        p.add(egui::Shape::convex_polygon(pts, land, Stroke::new(0.8, dark.gamma_multiply(0.6))));
        if frame {
            p.rect_stroke(r, CornerRadius::ZERO, ink(dark), egui::StrokeKind::Inside);
        }
    };
    // Lines of text: `n` bars down `r`, each shorter than the one before.
    let lines = |r: Rect, n: usize, c: Color32| {
        let h = (r.height() / (n as f32 * 1.8)).clamp(1.0, 3.0);
        for k in 0..n {
            let y = r.min.y + r.height() * (k as f32 + 0.5) / n as f32;
            let w = r.width() * (1.0 - 0.18 * k as f32).max(0.3);
            p.rect_filled(Rect::from_min_size(pos2(r.min.x, y - h / 2.0), vec2(w, h)), CornerRadius::same(1), c);
        }
    };
    let title = |r: Rect, c: Color32| {
        p.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * 0.7, r.height() * 0.5)), CornerRadius::same(1), c);
        p.rect_filled(
            Rect::from_min_size(pos2(r.min.x, r.min.y + r.height() * 0.68), vec2(r.width() * 0.45, r.height() * 0.22)),
            CornerRadius::same(1),
            c.gamma_multiply(0.6),
        );
    };
    let swatches = |r: Rect| {
        for (k, c) in [hex("#E53935"), hex("#FB8C00"), hex("#43A047"), hex("#1E88E5")].iter().enumerate() {
            let y = r.min.y + r.height() * k as f32 / 4.0;
            let s = (r.height() / 4.0 * 0.7).min(r.width() * 0.3);
            p.rect_filled(Rect::from_min_size(pos2(r.min.x, y), vec2(s, s)), CornerRadius::ZERO, *c);
            p.rect_filled(
                Rect::from_min_size(pos2(r.min.x + s * 1.4, y + s * 0.3), vec2(r.width() - s * 1.6, (s * 0.4).max(1.0))),
                CornerRadius::ZERO,
                dark.gamma_multiply(0.5),
            );
        }
    };
    let boxed = |r: Rect, fill: Color32| {
        p.rect_filled(r, CornerRadius::same(1), fill);
        p.rect_stroke(r, CornerRadius::same(1), ink(dark.gamma_multiply(0.5)), egui::StrokeKind::Inside);
        lines(r.shrink(r.height().min(r.width()) * 0.18), 3, dark.gamma_multiply(0.45));
    };
    let locator = |r: Rect| {
        p.rect_filled(r, CornerRadius::ZERO, Color32::WHITE);
        p.rect_stroke(r, CornerRadius::ZERO, ink(dark.gamma_multiply(0.7)), egui::StrokeKind::Inside);
        p.rect_stroke(r.shrink(r.width() * 0.3), CornerRadius::ZERO, Stroke::new(1.0, hex("#E53935")), egui::StrokeKind::Inside);
    };
    match id {
        "classic" | "california" => {
            title(at(0.08, 0.04, 0.92, 0.11), if id == "california" { dark } else { accent });
            map(at(0.06, 0.14, 0.94, 0.76), true);
            locator(at(0.09, 0.17, 0.27, 0.29));
            swatches(at(0.09, 0.56, 0.3, 0.73));
            for (x0, x1) in [(0.06, 0.48), (0.52, 0.94)] {
                boxed(at(x0, 0.8, x1, 0.95), paper);
            }
        }
        "banner" => {
            p.rect_filled(at(0.0, 0.0, 1.0, 0.15), CornerRadius::ZERO, accent);
            title(at(0.08, 0.04, 0.92, 0.12), Color32::WHITE);
            map(at(0.06, 0.19, 0.94, 0.78), true);
            locator(at(0.75, 0.22, 0.91, 0.33));
            swatches(at(0.09, 0.6, 0.3, 0.75));
            for (x0, x1) in [(0.06, 0.48), (0.52, 0.94)] {
                boxed(at(x0, 0.82, x1, 0.95), paper);
            }
        }
        "panel" => {
            map(at(0.05, 0.05, 0.66, 0.95), true);
            p.rect_filled(at(0.69, 0.05, 0.95, 0.95), CornerRadius::same(1), accent.gamma_multiply(0.12));
            title(at(0.72, 0.08, 0.93, 0.17), accent);
            locator(at(0.72, 0.22, 0.92, 0.36));
            swatches(at(0.72, 0.42, 0.92, 0.62));
            lines(at(0.72, 0.7, 0.92, 0.9), 4, dark.gamma_multiply(0.45));
        }
        "editorial" => {
            p.rect_filled(at(0.06, 0.04, 0.86, 0.12), CornerRadius::same(1), dark);
            p.rect_filled(at(0.06, 0.14, 0.5, 0.16), CornerRadius::ZERO, accent);
            map(at(0.06, 0.2, 0.68, 0.9), false);
            lines(at(0.72, 0.21, 0.94, 0.4), 5, dark.gamma_multiply(0.5));
            locator(at(0.72, 0.45, 0.92, 0.58));
            swatches(at(0.72, 0.63, 0.92, 0.82));
            p.line_segment([page.lerp_inside(vec2(0.06, 0.94)), page.lerp_inside(vec2(0.94, 0.94))], ink(dark.gamma_multiply(0.5)));
        }
        "modular" => {
            title(at(0.06, 0.04, 0.9, 0.11), accent);
            let card = |r: Rect| p.rect_filled(r, CornerRadius::same(2), Color32::WHITE);
            card(at(0.05, 0.14, 0.66, 0.74));
            map(at(0.07, 0.16, 0.64, 0.72), false);
            card(at(0.69, 0.14, 0.95, 0.38));
            locator(at(0.72, 0.17, 0.92, 0.35));
            card(at(0.69, 0.41, 0.95, 0.74));
            swatches(at(0.72, 0.45, 0.92, 0.7));
            for (x0, x1) in [(0.05, 0.49), (0.51, 0.95)] {
                p.rect_filled(at(x0, 0.78, x1, 0.95), CornerRadius::same(2), accent.gamma_multiply(0.18));
                lines(at(x0 + 0.03, 0.81, x1 - 0.03, 0.92), 3, dark.gamma_multiply(0.45));
            }
        }
        "poster" => {
            title(at(0.08, 0.04, 0.92, 0.13), Color32::WHITE);
            p.rect_filled(at(0.05, 0.16, 0.95, 0.8), CornerRadius::same(2), Color32::WHITE);
            map(at(0.07, 0.18, 0.93, 0.78), false);
            locator(at(0.1, 0.21, 0.27, 0.33));
            swatches(at(0.1, 0.6, 0.3, 0.75));
            for (x0, x1) in [(0.05, 0.49), (0.51, 0.95)] {
                p.rect_filled(at(x0, 0.83, x1, 0.95), CornerRadius::same(2), Color32::from_black_alpha(70));
                lines(at(x0 + 0.03, 0.85, x1 - 0.03, 0.93), 3, Color32::from_white_alpha(170));
            }
        }
        "edge" => {
            p.rect_filled(at(0.06, 0.04, 0.3, 0.06), CornerRadius::ZERO, accent);
            title(at(0.06, 0.08, 0.92, 0.16), dark);
            map(at(0.0, 0.19, 1.0, 0.72), false);
            for k in 0..3 {
                let x0 = 0.06 + k as f32 * 0.3;
                p.rect_filled(at(x0, 0.75, x0 + 0.14, 0.81), CornerRadius::same(1), accent);
                lines(at(x0, 0.82, x0 + 0.24, 0.86), 1, dark.gamma_multiply(0.45));
            }
            p.line_segment([page.lerp_inside(vec2(0.06, 0.89)), page.lerp_inside(vec2(0.94, 0.89))], ink(dark.gamma_multiply(0.5)));
            lines(at(0.06, 0.9, 0.7, 0.96), 2, dark.gamma_multiply(0.4));
        }
        "british" => {
            title(at(0.08, 0.04, 0.8, 0.11), dark);
            let m = at(0.08, 0.15, 0.72, 0.9);
            map(m, true);
            // Degree ticks round the map.
            for k in 1..6 {
                let f = k as f32 / 6.0;
                let x = m.lerp_inside(vec2(f, 0.0)).x;
                let y = m.lerp_inside(vec2(0.0, f)).y;
                for (a, b) in [
                    (pos2(x, m.min.y), pos2(x, m.min.y - 3.0)),
                    (pos2(x, m.max.y), pos2(x, m.max.y + 3.0)),
                    (pos2(m.min.x, y), pos2(m.min.x - 3.0, y)),
                    (pos2(m.max.x, y), pos2(m.max.x + 3.0, y)),
                ] {
                    p.line_segment([a, b], ink(dark));
                }
            }
            swatches(at(0.76, 0.15, 0.94, 0.6));
            lines(at(0.76, 0.66, 0.94, 0.88), 4, dark.gamma_multiply(0.45));
        }
        _ => {
            // vintage: a double border, a graticule over the map, a cartouche for the title.
            p.rect_stroke(at(0.03, 0.03, 0.97, 0.97), CornerRadius::ZERO, ink(dark), egui::StrokeKind::Inside);
            p.rect_stroke(at(0.05, 0.05, 0.95, 0.95), CornerRadius::ZERO, Stroke::new(0.6, dark), egui::StrokeKind::Inside);
            let m = at(0.08, 0.2, 0.92, 0.78);
            map(m, true);
            for k in 1..5 {
                let f = k as f32 / 5.0;
                p.line_segment([m.lerp_inside(vec2(f, 0.0)), m.lerp_inside(vec2(f, 1.0))], Stroke::new(0.5, dark.gamma_multiply(0.5)));
                p.line_segment([m.lerp_inside(vec2(0.0, f)), m.lerp_inside(vec2(1.0, f))], Stroke::new(0.5, dark.gamma_multiply(0.5)));
            }
            let c = at(0.2, 0.07, 0.8, 0.17);
            p.rect_stroke(c, CornerRadius::same(3), ink(dark), egui::StrokeKind::Inside);
            title(c.shrink(c.height() * 0.2), dark);
            swatches(at(0.1, 0.82, 0.3, 0.93));
            lines(at(0.55, 0.83, 0.9, 0.93), 3, dark.gamma_multiply(0.5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gallery_has_every_sheet_style_and_the_old_sheets() {
        for (id, _) in rustgis_engine::cmd::layout::PUBLICATION_STYLES {
            assert!(AUTO_STYLES.iter().any(|s| s.style == Some(*id)), "{id} is in the gallery");
        }
        let presets: Vec<&str> = AUTO_STYLES.iter().filter_map(|s| s.preset).collect();
        assert_eq!(presets, ["california", "british", "vintage"]);
        for s in AUTO_STYLES {
            assert!(s.style.is_some() != s.preset.is_some(), "{} asks for a style or a sheet", s.id);
            assert!(!style_name(s.id).1.is_empty(), "{} says what it looks like", s.id);
        }
    }

    #[test]
    fn the_form_asks_for_what_it_shows() {
        let form = AutoForm::default();
        let p = auto_params(&form, false, Some("Map Layout"));
        assert_eq!(p, json!({"lang": "en", "profile": "a4", "style": "panel"}));
        let form = AutoForm {
            style: 9,
            size: "a3".into(),
            orientation: 2,
            arrangement: 2,
            title: "  Siem Reap  ".into(),
            accent: Some(Color32::from_rgb(0x12, 0x34, 0x56)),
            replace: true,
            ..AutoForm::default()
        };
        let p = auto_params(&form, true, Some("Map Layout"));
        assert_eq!(
            p,
            json!({"lang": "km", "profile": "a3-landscape", "preset": "vintage", "arrangement": "mirrored", "title": "Siem Reap", "accent": "#123456", "replace": "Map Layout"})
        );
    }
}
