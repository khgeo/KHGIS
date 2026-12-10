//! The Chart Gallery pane: the R Graph Gallery's charts of the active layer's attributes, picked
//! by family (distribution, correlation, ranking, part of a whole, evolution, flow), each with its
//! fields in their roles, previewed as they change, saved as a PNG or put on the layout
//! (`chart.plot`).

use egui::Ui;
use rustgis_engine::render::plots::{self, PlotKind, Role, Stat};
use serde_json::{Value, json};

use crate::RustGisApp;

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
    filled_for: Option<(u32, PlotKind)>,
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

/// The layer charted: the active one if it has features, else the first that has.
fn layer(app: &RustGisApp) -> Option<u32> {
    let m = app.session.map();
    app.session
        .active_layer
        .filter(|id| m.layer(*id).is_some_and(|l| !l.is_raster()))
        .or_else(|| m.layers.iter().find(|l| !l.is_raster()).map(|l| l.id))
}

/// The layer's fields: (name, numeric).
fn fields_of(app: &RustGisApp, id: u32) -> Vec<(String, bool)> {
    app.session.map().layer(id).map(|l| l.dataset.fields.iter().map(|f| (f.name.clone(), f.ty.is_numeric())).collect()).unwrap_or_default()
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

/// The `chart.plot` parameters the pane's choices make.
fn params(st: &State, layer: u32) -> Value {
    let mut p =
        json!({"layer": layer, "kind": st.kind.id(), "most": st.most, "dark": st.dark, "palette": st.palette, "statistic": st.stat.name()});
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
    let Some(id) = layer(app) else {
        ui.label(tl!("Add a layer with features to chart its attributes."));
        return;
    };
    let fields = fields_of(app, id);
    let st = &mut app.ui.chart;
    if st.filled_for != Some((id, st.kind)) {
        // Fields kept when they're still there; the rest filled.
        let keep = st.filled_for.is_some_and(|f| f.0 == id);
        if !keep || st.kind.roles().iter().any(|&(r, needed, _)| needed && r != Role::Fields && !st.roles.contains_key(r.name())) {
            fill(st, &fields);
        }
        st.filled_for = Some((id, st.kind));
    }
    let name = app.session.map().layer(id).map(|l| l.name.clone()).unwrap_or_default();
    ui.label(egui::RichText::new(crate::i18n::fmt("Charts of {layer}", &[("layer", &name)])).strong());
    ui.label(egui::RichText::new(tl!("The active layer's attributes, as the R Graph Gallery draws them.")).small().weak());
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
    let p = params(&app.ui.chart, id);
    preview(app, ui, id, &p);
    ui.horizontal(|ui| {
        if ui.button(tl!("Save PNG…")).on_hover_text(tl!("Save the chart as a picture")).clicked() {
            save(app, &p, &name);
        }
        if ui.button(tl!("Put on Layout")).on_hover_text(tl!("Add the chart to the layout in view as a picture")).clicked() {
            put_on_layout(app, &p);
        }
    });
}

/// Draws the chart under the choices, again only when they or the layer change.
fn preview(app: &mut RustGisApp, ui: &mut Ui, id: u32, p: &Value) {
    let w = ui.available_width().clamp(200.0, 900.0);
    let h = (w * 0.72).round();
    let ppp = ui.ctx().pixels_per_point();
    let key = format!("{p}|{}|{w}|{ppp}", app.session.revision);
    let st = &app.ui.chart;
    if st.preview.as_ref().is_none_or(|(k, _, _)| *k != key)
        && !(st.error.is_some() && st.preview.as_ref().is_some_and(|(k, _, _)| *k == key))
    {
        let drawn = rustgis_engine::cmd::chart::spec_of(p).and_then(|spec| {
            let layer = app.session.map().layer(id).ok_or("no such layer")?;
            plots::picture(layer, &spec, w, h, ppp)
        });
        match drawn {
            Ok((pm, _)) => {
                let size = [pm.width() as usize, pm.height() as usize];
                let img = egui::ColorImage::from_rgba_premultiplied(size, pm.data());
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

fn save(app: &mut RustGisApp, p: &Value, layer: &str) {
    let file = format!("{} {}.png", layer, app.ui.chart.kind.name()).replace(['/', '\\', ':'], " ");
    #[cfg(target_arch = "wasm32")]
    {
        if let Ok(out) = app.run("chart.plot", p.clone())
            && let Some(png) = out["png"].as_str().and_then(|b| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b).ok())
        {
            app.download_bytes(&file, png);
        }
    }
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    if let Some(path) = crate::dialogs::pick_save(&file, &["png"], "PNG picture") {
        let mut q = p.clone();
        q["path"] = json!(path);
        match app.run("chart.plot", q) {
            Ok(_) => app.session.notify(crate::i18n::fmt("Chart saved: {path}", &[("path", &path)]), false),
            Err(e) => app.session.notify(e, true),
        }
    }
    #[cfg(all(not(target_arch = "wasm32"), test))]
    let _ = (p, file);
}

fn put_on_layout(app: &mut RustGisApp, p: &Value) {
    let out = match app.run("chart.plot", p.clone()) {
        Ok(v) => v,
        Err(e) => {
            app.session.notify(e, true);
            return;
        }
    };
    let Some(png) = out["png"].as_str() else { return };
    // About 120 mm across, the chart's own shape.
    let (w, h) = (out["width"].as_f64().unwrap_or(1280.0), out["height"].as_f64().unwrap_or(840.0));
    let mm = 120.0;
    if let Err(e) = app.run("layout.addElement", json!({"kind": "picture", "image": png, "w": mm, "h": mm * h / w.max(1.0)})) {
        app.session.notify(crate::i18n::fmt("Put on Layout: {error}", &[("error", &e)]), true);
    }
}
