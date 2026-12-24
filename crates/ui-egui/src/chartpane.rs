//! The Chart Gallery pane: the R Graph Gallery's charts of the active layer's attributes, picked
//! by family (distribution, correlation, ranking, part of a whole, evolution, flow), each with its
//! fields in their roles, previewed as they change, saved as a PNG or put on the layout
//! (`chart.plot`).

use egui::Ui;
use rustgis_engine::render::plots::{self, PlotKind, Role, Stat};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::plotsend::{self, Piece};
use crate::tablemap::From;

/// What the pane holds between frames.
pub struct State {
    pub kind: PlotKind,
    /// The field in each role, by role name.
    pub roles: std::collections::BTreeMap<&'static str, String>,
    /// The fields compared (radar, parallel, correlogram, dendrogram, table).
    pub fields: Vec<String>,
    pub stat: Stat,
    pub bins: usize,
    pub most: usize,
    pub dark: bool,
    pub palette: String,
    pub title: String,
    /// A 3D chart's side turned to the eye, and what else it draws ([`plots::PlotSpec`]).
    pub turn: f64,
    pub tilt: f64,
    pub mesh: bool,
    pub contours: bool,
    pub formula: String,
    pub span: f64,
    /// Drawn as journals ask, the axes' names with their units, and what a mean's whiskers show.
    pub paper: bool,
    pub x_name: String,
    pub y_name: String,
    pub whisker: plots::Whisker,
    /// The order the categories stand in.
    pub order: plots::Order,
    /// A saved file's width in millimetres and its dots an inch.
    width: f64,
    dpi: f64,
    /// The layer the roles were filled for: another one fills them again.
    filled_for: Option<(From, PlotKind)>,
    /// The layer or sheet picked; none for the active layer.
    from: Option<From>,
    /// The preview: what it was drawn from, and the picture.
    preview: Option<(String, egui::TextureHandle, [usize; 2])>,
    error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        let new = plots::PlotSpec::new(PlotKind::Function3d);
        State {
            turn: new.turn,
            tilt: new.tilt,
            mesh: true,
            contours: true,
            formula: new.formula,
            span: new.span,
            kind: PlotKind::Histogram,
            roles: Default::default(),
            fields: Vec::new(),
            stat: Stat::Count,
            bins: 0,
            most: 30,
            dark: false,
            palette: "gallery".into(),
            title: String::new(),
            paper: false,
            x_name: String::new(),
            y_name: String::new(),
            whisker: plots::Whisker::None,
            order: plots::Order::Auto,
            width: 170.0,
            dpi: 300.0,
            filled_for: None,
            from: None,
            preview: None,
            error: None,
        }
    }
}

impl State {
    /// Whether a preview is drawn (no error in its place).
    pub fn preview_shown(&self) -> bool {
        self.preview.is_some() && self.error.is_none()
    }
    pub fn error_text(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// What is charted: what was picked while it is there, else the active layer, else the first there is.
fn source(app: &RustGisApp) -> Option<From> {
    let all = plotsend::sources(app);
    app.ui.chart.from.clone().filter(|f| all.contains(f)).or_else(|| all.into_iter().next())
}

/// Its fields: (name, numeric).
fn fields_of(app: &mut RustGisApp, from: &From) -> Vec<(String, bool)> {
    let read = |l: &rustgis_engine::map::Layer| l.dataset.fields.iter().map(|f| (f.name.clone(), f.ty.is_numeric())).collect();
    match from {
        From::Sheet(n) => plotsend::sheet_layer(app, n).map(|l| read(&l)).unwrap_or_default(),
        From::Layer(n) | From::Table(n) => crate::dashboard::layer_named(app, n).map(read).unwrap_or_default(),
    }
}

/// Fills the roles with fields that suit them: numbers for numbers, texts with a few values for
/// categories, each role a different field where it can.
fn fill(st: &mut State, fields: &[(String, bool)]) {
    st.roles.clear();
    let numeric: Vec<&String> = fields.iter().filter(|f| f.1).map(|f| &f.0).collect();
    let texts: Vec<&String> = fields.iter().filter(|f| !f.1).map(|f| &f.0).collect();
    let (mut ni, mut ti) = (0, 0);
    for &(role, needed, ty) in st.kind.roles() {
        if role == Role::Fields {
            st.fields = numeric.iter().take(5).map(|s| s.to_string()).collect();
            continue;
        }
        if !needed {
            continue;
        }
        let pick = match ty {
            '#' => numeric.get(ni).map(|s| {
                ni += 1;
                s.to_string()
            }),
            '@' => texts.get(ti).or(numeric.get(ni)).map(|s| {
                ti += 1;
                s.to_string()
            }),
            _ => numeric.get(ni).or(texts.get(ti)).map(|s| {
                ni += 1;
                s.to_string()
            }),
        };
        if let Some(f) = pick {
            st.roles.insert(role.name(), f);
        }
    }
}

/// The `chart.plot` parameters the pane's choices make, without their data.
fn params(st: &State) -> Value {
    let mut p = json!({"kind": st.kind.id(), "most": st.most, "dark": st.dark, "palette": st.palette, "statistic": st.stat.name()});
    for (role, field) in &st.roles {
        p[*role] = json!(field);
    }
    if st.kind.roles().iter().any(|r| r.0 == Role::Fields) && !st.fields.is_empty() {
        p["fields"] = json!(st.fields);
    }
    if st.bins >= 2 {
        p["bins"] = json!(st.bins);
    }
    if st.kind.is_3d() {
        (p["turn"], p["tilt"], p["mesh"], p["contours"]) = (json!(st.turn), json!(st.tilt), json!(st.mesh), json!(st.contours));
    }
    if st.kind == PlotKind::Function3d {
        (p["formula"], p["span"]) = (json!(st.formula), json!(st.span));
    }
    if st.paper {
        p["paper"] = json!(true);
        p["dark"] = json!(false);
        for (k, v) in [("xName", &st.x_name), ("yName", &st.y_name)] {
            if !v.trim().is_empty() {
                p[k] = json!(v.trim());
            }
        }
    }
    if st.whisker != plots::Whisker::None && takes_whiskers(st) {
        p["whiskers"] = json!(st.whisker.code());
    }
    if st.order != plots::Order::Auto && takes_order(st) {
        p["order"] = json!(st.order.code());
    }
    if !st.title.trim().is_empty() {
        p["title"] = json!(st.title);
    }
    p
}

/// Whether the chart's categories can stand in another order.
fn takes_order(st: &State) -> bool {
    use PlotKind as K;
    matches!(
        st.kind,
        K::Bar
            | K::Lollipop
            | K::CircularBar
            | K::GroupedBar
            | K::StackedBar
            | K::Pie
            | K::Doughnut
            | K::DivergingBar
            | K::Bars3d
            | K::Cylinders3d
            | K::Cones3d
            | K::Lollipops3d
            | K::StackedBars3d
            | K::Donut3d
    )
}

/// Whether the chart is of means, which whiskers can say more of.
fn takes_whiskers(st: &State) -> bool {
    match st.kind {
        PlotKind::Bar | PlotKind::GroupedBar => st.stat == Stat::Mean && st.roles.contains_key(Role::Value.name()),
        PlotKind::Line => true,
        _ => false,
    }
}

/// Why a chart is better another in a paper: what it shows can't be read off it exactly.
fn doubt(k: PlotKind) -> Option<&'static str> {
    match k {
        PlotKind::Pie3d
        | PlotKind::Donut3d
        | PlotKind::Infographic3d
        | PlotKind::Pyramid3d
        | PlotKind::Bars3d
        | PlotKind::Cylinders3d
        | PlotKind::Cones3d
        | PlotKind::Lollipops3d
        | PlotKind::StackedBars3d => Some("In a paper, a flat bar chart is safer: depth makes the near parts look larger."),
        PlotKind::Pie | PlotKind::Doughnut => Some("In a paper, bars are read more exactly than slices."),
        PlotKind::Wordcloud => Some("Reviewers can't read numbers off a word cloud: a bar chart shows them."),
        _ => None,
    }
}

pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    let from = match source(app) {
        Some(from) => from,
        // A formula needs no data.
        None if app.ui.chart.kind == PlotKind::Function3d => From::Sheet(String::new()),
        None => {
            ui.label(tl!("Add a layer, or open a sheet in the Spreadsheet, first."));
            if ui.button(tl!("Draw a formula in 3D")).on_hover_text(tl!(PlotKind::Function3d.what())).clicked() {
                app.ui.chart.kind = PlotKind::Function3d;
            }
            return;
        }
    };
    let fields = fields_of(app, &from);
    let st = &mut app.ui.chart;
    if st.filled_for.as_ref() != Some(&(from.clone(), st.kind)) {
        // Fields kept when they're still there; the rest filled.
        let keep = st.filled_for.as_ref().is_some_and(|f| f.0 == from);
        if !keep || st.kind.roles().iter().any(|&(r, needed, _)| needed && r != Role::Fields && !st.roles.contains_key(r.name())) {
            fill(st, &fields);
        }
        st.filled_for = Some((from.clone(), st.kind));
    }
    let name_of = |f: &From| match f {
        From::Sheet(n) => crate::i18n::fmt("Sheet: {name}", &[("name", n)]),
        From::Layer(n) | From::Table(n) => crate::i18n::fmt("Layer: {name}", &[("name", n)]),
    };
    if !matches!(&from, From::Sheet(n) if n.is_empty()) {
        data(app, ui, &from, &name_of);
    }
    ui.add_space(4.0);
    // The gallery, by family.
    for (fi, family) in plots::FAMILIES.iter().enumerate() {
        egui::CollapsingHeader::new(tl!(family)).id_salt(("chart_family", fi)).default_open(true).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for k in PlotKind::all().filter(|k| k.family() == *family) {
                    let st = &mut app.ui.chart;
                    if ui.selectable_label(st.kind == k, tl!(k.name())).on_hover_text(tl!(k.what())).clicked() {
                        st.kind = k;
                    }
                }
            });
        });
    }
    ui.separator();
    let st = &mut app.ui.chart;
    ui.label(egui::RichText::new(tl!(st.kind.name())).strong());
    ui.label(egui::RichText::new(tl!(st.kind.what())).small());
    egui::Grid::new("chart_roles").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        for &(role, needed, ty) in st.kind.roles() {
            let label = match role {
                Role::X => "Across (x)",
                Role::Y => "Up (y)",
                Role::Group => "Group",
                Role::Size => "Size",
                Role::Value => "Value",
                Role::Label => "Label",
                Role::Fields => "Fields",
                Role::Source => "From",
                Role::Target => "To",
            };
            ui.label(tl!(label));
            if role == Role::Fields {
                ui.vertical(|ui| {
                    for (f, numeric) in &fields {
                        if ty == '#' && !numeric {
                            continue;
                        }
                        let mut on = st.fields.contains(f);
                        if ui.checkbox(&mut on, f).changed() {
                            if on {
                                st.fields.push(f.clone());
                            } else {
                                st.fields.retain(|x| x != f);
                            }
                        }
                    }
                });
                ui.end_row();
                continue;
            }
            let now = st.roles.get(role.name()).cloned();
            egui::ComboBox::from_id_salt(("chart_role", role.name()))
                .selected_text(now.clone().unwrap_or_else(|| tl!("(none)").to_string()))
                .width(160.0)
                .show_ui(ui, |ui| {
                    if !needed && ui.selectable_label(now.is_none(), tl!("(none)")).clicked() {
                        st.roles.remove(role.name());
                    }
                    for (f, numeric) in &fields {
                        if ty == '#' && !numeric {
                            continue;
                        }
                        if ui.selectable_label(now.as_deref() == Some(f), f).clicked() {
                            st.roles.insert(role.name(), f.clone());
                        }
                    }
                });
            ui.end_row();
        }
        if st.kind.roles().iter().any(|r| r.0 == Role::Value) {
            ui.label(tl!("Measure"));
            egui::ComboBox::from_id_salt("chart_stat").selected_text(tl!(st.stat.name())).show_ui(ui, |ui| {
                for s in Stat::ALL {
                    ui.selectable_value(&mut st.stat, s, tl!(s.name()));
                }
            });
            ui.end_row();
        }
        if matches!(st.kind, PlotKind::Histogram | PlotKind::Histogram3d) {
            ui.label(tl!("Bins"));
            ui.add(
                egui::DragValue::new(&mut st.bins)
                    .range(0..=200)
                    .custom_formatter(|v, _| if v < 2.0 { tl!("auto").to_string() } else { format!("{v:.0}") }),
            );
            ui.end_row();
        }
        if st.kind.is_3d() {
            solid(st, ui);
        }
        // (What draws every feature, or none, has no most.)
        if !matches!(
            st.kind,
            PlotKind::Function3d
                | PlotKind::Surface3d
                | PlotKind::Scatter3d
                | PlotKind::Path3d
                | PlotKind::Histogram3d
                | PlotKind::Ribbon3d
        ) {
            ui.label(tl!("At most"));
            ui.add(egui::DragValue::new(&mut st.most).range(1..=200).suffix(tl!(" items").to_string()));
            ui.end_row();
        }
        ui.label(tl!("Colours"));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("chart_palette").selected_text(st.palette.clone()).width(90.0).show_ui(ui, |ui| {
                for (n, _) in plots::PALETTES {
                    if ui.selectable_label(st.palette == n, n).clicked() {
                        st.palette = n.to_string();
                    }
                }
            });
            if !st.paper {
                ui.checkbox(&mut st.dark, tl!("Dark"));
            }
        });
        ui.end_row();
        if takes_order(st) {
            ui.label(tl!("Order"));
            egui::ComboBox::from_id_salt("chart_order").selected_text(tl!(st.order.name())).show_ui(ui, |ui| {
                for o in plots::Order::ALL {
                    ui.selectable_value(&mut st.order, o, tl!(o.name()));
                }
            });
            ui.end_row();
        }
        if takes_whiskers(st) {
            ui.label(tl!("Whiskers"));
            egui::ComboBox::from_id_salt("chart_whiskers").selected_text(tl!(st.whisker.name())).show_ui(ui, |ui| {
                for w in plots::Whisker::ALL {
                    ui.selectable_value(&mut st.whisker, w, tl!(w.name()));
                }
            });
            ui.end_row();
        }
        ui.label(tl!("Style"));
        ui.checkbox(&mut st.paper, tl!("For a journal")).on_hover_text(tl!(
            "White, black axes, colours everyone can tell apart, no title (its caption says it), and a line's equation, R² and p"
        ));
        ui.end_row();
        if st.paper {
            for (label, v) in [("Name of x", &mut st.x_name), ("Name of y", &mut st.y_name)] {
                ui.label(tl!(label));
                let r = ui.add(egui::TextEdit::singleline(v).hint_text(tl!("with its unit: Area (ha)")).desired_width(160.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!(label)));
                ui.end_row();
            }
        }
        ui.label(tl!("Title"));
        ui.add(egui::TextEdit::singleline(&mut st.title).hint_text(tl!("(from its fields)")).desired_width(160.0));
        ui.end_row();
    });
    ui.add_space(6.0);
    let p = params(&app.ui.chart);
    preview(app, ui, &from, &p);
    if let Some(why) = doubt(app.ui.chart.kind).filter(|_| app.ui.chart.paper || app.ui.document.paper_look.on) {
        ui.label(egui::RichText::new(tl!(why)).small().color(egui::Color32::from_rgb(0xB2, 0x6A, 0x00)));
    }
    let title = app.ui.chart.title.trim().to_string();
    let title = if title.is_empty() { rustgis_engine::cmd::chart::spec_of(&p).map(|s| s.heading()).unwrap_or_default() } else { title };
    let piece = || Piece { from: from.clone(), title: title.clone(), caption: String::new(), chart: Some(p.clone()), tables: Vec::new() };
    ui.horizontal_wrapped(|ui| {
        let mut save = None;
        ui.scope(|ui| {
            let small = egui::TextStyle::Small.resolve(ui.style());
            ui.style_mut().text_styles.insert(egui::TextStyle::Button, small);
            let keep = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            egui::containers::menu::MenuButton::new(tl!("Save ▾")).config(keep).ui(ui, |ui| {
                let st = &mut app.ui.chart;
                ui.horizontal(|ui| {
                    ui.label(tl!("Width"));
                    for (w, tip) in [(85.0, "One column of a journal's page"), (170.0, "A journal's whole page")] {
                        ui.selectable_value(&mut st.width, w, format!("{w} mm")).on_hover_text(tl!(tip));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tl!("Dots an inch"));
                    for d in [300.0, 600.0] {
                        ui.selectable_value(&mut st.dpi, d, format!("{d}"));
                    }
                });
                ui.horizontal(|ui| {
                    for f in plots::file::Format::ALL {
                        if ui.button(f.name()).clicked() {
                            save = Some((st.width, f, st.dpi));
                            ui.close();
                        }
                    }
                });
            });
        });
        if let Some(as_) = save {
            plotsend::save(app, &piece(), as_);
        }
        plotsend::buttons(app, ui, &piece);
    });
}

/// What is charted, to be picked.
fn data(app: &mut RustGisApp, ui: &mut Ui, from: &From, name_of: &dyn Fn(&From) -> String) {
    ui.horizontal(|ui| {
        ui.label(tl!("Data"));
        let r = egui::ComboBox::from_id_salt("chart_from").width(200.0).selected_text(name_of(from)).show_ui(ui, |ui| {
            for s in plotsend::sources(app) {
                if ui.selectable_label(s == *from, name_of(&s)).clicked() {
                    app.ui.chart.from = Some(s);
                }
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Data")));
    });
}

/// A 3D chart's own choices: the formula, the side seen, and what else is drawn.
fn solid(st: &mut State, ui: &mut Ui) {
    use rustgis_engine::render::plots::formula::READY;
    if st.kind == PlotKind::Function3d {
        ui.label(tl!("Formula"));
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut st.formula).hint_text("sin(x)*cos(y)").desired_width(180.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Formula")));
            r.on_hover_text(tl!("x, y, r (the distance from 0), pi, e, + - * / ^, sin, cos, exp, ln, sqrt, abs, min, max…"));
            let named = READY.iter().find(|r| r.1 == st.formula).map_or("…", |r| r.0);
            egui::ComboBox::from_id_salt("chart_formula").selected_text(tl!(named)).width(80.0).show_ui(ui, |ui| {
                for (name, formula, span) in READY {
                    if ui.selectable_label(st.formula == formula, tl!(name)).clicked() {
                        (st.formula, st.span) = (formula.to_string(), span);
                    }
                }
            });
        });
        ui.end_row();
        ui.label(tl!("x and y to"));
        ui.add(egui::DragValue::new(&mut st.span).range(0.1..=1000.0).speed(0.05).prefix("± "));
        ui.end_row();
    }
    ui.label(tl!("View"));
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut st.turn).range(0.0..=360.0).suffix("°")).on_hover_text(tl!("Turn: or drag the chart"));
        ui.add(egui::DragValue::new(&mut st.tilt).range(3.0..=88.0).suffix("°")).on_hover_text(tl!("Tilt: or drag the chart"));
        if ui.small_button(tl!("Reset")).clicked() {
            let new = plots::PlotSpec::new(st.kind);
            (st.turn, st.tilt) = (new.turn, new.tilt);
        }
    });
    ui.end_row();
    let (mesh, floor) = match st.kind {
        PlotKind::Surface3d | PlotKind::Function3d => ("Mesh lines", "Contours below"),
        PlotKind::Scatter3d => ("Fitted plane", "Lines to the floor"),
        PlotKind::Path3d => ("", "Shadow on the floor"),
        PlotKind::Pie3d | PlotKind::Donut3d => ("Slices apart", ""),
        _ => return,
    };
    ui.label(tl!("Show"));
    ui.horizontal(|ui| {
        if !mesh.is_empty() {
            ui.checkbox(&mut st.mesh, tl!(mesh));
        }
        if !floor.is_empty() {
            ui.checkbox(&mut st.contours, tl!(floor));
        }
    });
    ui.end_row();
}

/// Draws the chart under the choices, again only when they or the layer change.
fn preview(app: &mut RustGisApp, ui: &mut Ui, from: &From, p: &Value) {
    let w = ui.available_width().clamp(200.0, 900.0);
    let h = (w * 0.72).round();
    // Coarser while it turns, to keep up with the pointer.
    let turning = app.ui.chart.kind.is_3d() && ui.input(|i| i.pointer.is_decidedly_dragging());
    let ppp = ui.ctx().pixels_per_point() * if turning { 0.7 } else { 1.0 };
    let key = format!("{p}|{from:?}|{}|{}|{w}|{ppp}", app.session.revision, app.ui.sheet.book.generation);
    let st = &app.ui.chart;
    if st.preview.as_ref().is_none_or(|(k, _, _)| *k != key)
        && !(st.error.is_some() && st.preview.as_ref().is_some_and(|(k, _, _)| *k == key))
    {
        match plotsend::picture(app, from, p, (w, h), ppp) {
            Ok(img) => {
                let size = img.size;
                let tex = ui.ctx().load_texture("chart_preview", img, egui::TextureOptions::LINEAR);
                app.ui.chart.preview = Some((key, tex, size));
                app.ui.chart.error = None;
            }
            Err(e) => {
                app.ui.chart.error = Some(e);
                // Kept under the same key, so it isn't drawn again every frame.
                if let Some(pv) = app.ui.chart.preview.as_mut() {
                    pv.0 = key;
                }
            }
        }
    }
    let st = &app.ui.chart;
    if let Some(e) = &st.error {
        ui.colored_label(ui.visuals().warn_fg_color, e);
    } else if let Some((_, tex, _)) = &st.preview {
        let image = egui::Image::new((tex.id(), egui::vec2(w, h))).corner_radius(4.0);
        if !st.kind.is_3d() {
            ui.add(image);
            return;
        }
        // It turns with a drag.
        let r = ui.add(image.sense(egui::Sense::drag())).on_hover_cursor(egui::CursorIcon::Grab);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Drag to turn the chart")));
        let st = &mut app.ui.chart;
        let mut view = json!({"turn": st.turn, "tilt": st.tilt});
        if plotsend::rotate(&r, &mut view) {
            (st.turn, st.tilt) = (view["turn"].as_f64().unwrap_or(st.turn), view["tilt"].as_f64().unwrap_or(st.tilt));
            ui.ctx().request_repaint();
        }
        ui.label(egui::RichText::new(tl!("Drag the chart to turn it")).small().weak());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_3d_chart_turns_with_a_drag_and_a_formula_needs_no_data() {
        let mut p = json!({"kind": "function3d", "formula": "sin(r)/r"});
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        let at = |x: f32, y: f32| egui::pos2(x, y);
        let press =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let mut turned = false;
        for events in [
            vec![egui::Event::PointerMoved(at(100.0, 100.0))],
            vec![press(at(100.0, 100.0), true)],
            vec![egui::Event::PointerMoved(at(160.0, 120.0))],
        ] {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.interact(screen, egui::Id::unique("turn"), egui::Sense::drag());
                turned |= plotsend::rotate(&r, &mut p);
            });
            out.textures_delta.clear();
        }
        assert!(turned && p["turn"].as_f64().unwrap() < 35.0 && p["tilt"].as_f64().unwrap() > 28.0, "{p}");
        let mut app = RustGisApp::with_sample();
        let img = plotsend::picture(&mut app, &From::Sheet(String::new()), &p, (300.0, 200.0), 1.0).unwrap();
        assert_eq!(img.size, [300, 200]);
    }
}
