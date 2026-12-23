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
        State {
            kind: PlotKind::Histogram,
            roles: Default::default(),
            fields: Vec::new(),
            stat: Stat::Count,
            bins: 0,
            most: 30,
            dark: false,
            palette: "gallery".into(),
            title: String::new(),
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
    if !st.title.trim().is_empty() {
        p["title"] = json!(st.title);
    }
    p
}

pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(from) = source(app) else {
        ui.label(tl!("Add a layer, or open a sheet in the Spreadsheet, first."));
        return;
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
    ui.horizontal(|ui| {
        ui.label(tl!("Data"));
        let r = egui::ComboBox::from_id_salt("chart_from").width(200.0).selected_text(name_of(&from)).show_ui(ui, |ui| {
            for s in plotsend::sources(app) {
                if ui.selectable_label(s == from, name_of(&s)).clicked() {
                    app.ui.chart.from = Some(s);
                }
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Data")));
    });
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
        if st.kind == PlotKind::Histogram {
            ui.label(tl!("Bins"));
            ui.add(
                egui::DragValue::new(&mut st.bins)
                    .range(0..=200)
                    .custom_formatter(|v, _| if v < 2.0 { tl!("auto").to_string() } else { format!("{v:.0}") }),
            );
            ui.end_row();
        }
        ui.label(tl!("At most"));
        ui.add(egui::DragValue::new(&mut st.most).range(1..=200).suffix(tl!(" items").to_string()));
        ui.end_row();
        ui.label(tl!("Colours"));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("chart_palette").selected_text(st.palette.clone()).width(90.0).show_ui(ui, |ui| {
                for (n, _) in plots::PALETTES {
                    if ui.selectable_label(st.palette == n, n).clicked() {
                        st.palette = n.to_string();
                    }
                }
            });
            ui.checkbox(&mut st.dark, tl!("Dark"));
        });
        ui.end_row();
        ui.label(tl!("Title"));
        ui.add(egui::TextEdit::singleline(&mut st.title).hint_text(tl!("(from its fields)")).desired_width(160.0));
        ui.end_row();
    });
    ui.add_space(6.0);
    let p = params(&app.ui.chart);
    preview(app, ui, &from, &p);
    let title = app.ui.chart.title.trim().to_string();
    let title = if title.is_empty() { rustgis_engine::cmd::chart::spec_of(&p).map(|s| s.heading()).unwrap_or_default() } else { title };
    let piece = || Piece { from: from.clone(), title: title.clone(), caption: String::new(), chart: Some(p.clone()), tables: Vec::new() };
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(tl!("Save PNG…")).on_hover_text(tl!("Save the chart as a picture")).clicked() {
            plotsend::save(app, &piece());
        }
        plotsend::buttons(app, ui, &piece);
    });
}

/// Draws the chart under the choices, again only when they or the layer change.
fn preview(app: &mut RustGisApp, ui: &mut Ui, from: &From, p: &Value) {
    let w = ui.available_width().clamp(200.0, 900.0);
    let h = (w * 0.72).round();
    let ppp = ui.ctx().pixels_per_point();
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
        ui.add(egui::Image::new((tex.id(), egui::vec2(w, h))).corner_radius(4.0));
    }
}
