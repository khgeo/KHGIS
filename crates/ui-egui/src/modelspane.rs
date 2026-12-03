//! The 3D Models pane: choose an area (a province, district or commune, as LEE RS Lab does, or
//! the map view), choose a model (Rupa 3D Studio's trees and crops grown in KHGIS, the simple
//! built-in ones, a model Rupa sent to this browser, or a model file of one's own), then click the
//! map to stand it there, or fill the selected fields with it, and tilt the map to see them in 3D.
//!
//! Clicks add points to a layer made for it (`layer.modelLayer`) through its feature template,
//! Place, which says the model, its growth, height and turn: the template follows the choices here,
//! so a click is one ordinary Add Point edit that Undo takes back.

use egui::{RichText, Ui};
use rustgis_engine::Tool;
use rustgis_engine::map::models::ModelKind;
use serde_json::{Value, json};

use crate::theme::{Tokens, semibold};
use crate::{RustGisApp, SharedModel, Slot};

/// The template clicks place models with (`layer.modelLayer` makes it).
const TEMPLATE: &str = "Place";

/// Rupa 3D Studio, where models are made and sent from.
const RUPA: &str = "https://khgeo.github.io/rupa-3d/";

#[derive(Debug)]
pub struct State {
    /// The built-in model chosen.
    pub kind: ModelKind,
    /// Its growth (a rice stage 0 to 8, a cashew's age, a crop's growth 0 to 1); `None` its usual.
    pub growth: Option<f64>,
    /// A height in metres for every model placed; `None` each model's usual height.
    pub height: Option<f64>,
    /// The turn of the models placed, degrees clockwise from north.
    pub turn: f64,
    /// The layer clicks place models on.
    pub target: Option<u32>,
    /// Metres between the plants when filling fields.
    pub spacing: f64,
    /// The template last written: the layer and its defaults.
    written: Option<(u32, Value)>,
    /// The models Rupa sent to this browser, once listed.
    shared: Option<Result<Vec<SharedModel>, String>>,
    listing: Option<Slot<Result<Vec<SharedModel>, String>>>,
    /// The model being read from the browser's storage: its name and the read.
    fetching: Option<(String, Slot<Result<Vec<u8>, String>>)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            kind: ModelKind::Cashew,
            growth: None,
            height: None,
            turn: 0.0,
            target: None,
            spacing: 6.0,
            written: None,
            shared: None,
            listing: None,
            fetching: None,
        }
    }
}

/// A layer's model is one of its own (a file's, Rupa's), not the built-in ones by a field.
fn own_model(app: &RustGisApp, id: u32) -> Option<String> {
    app.session.map().layer(id).and_then(|l| l.model.as_ref()).and_then(|m| m.mesh.as_ref()).map(|m| m.name.clone())
}

/// A layer made to place models on: points, with the Place template.
fn placeable(app: &RustGisApp, id: u32) -> bool {
    app.session.map().layer(id).is_some_and(|l| l.model.is_some() && l.design.templates.iter().any(|t| t.name == TEMPLATE))
}

/// Clicks on the map are placing models now.
fn placing(app: &RustGisApp) -> bool {
    let st = &app.ui.models3d;
    app.session.tool == Tool::CreatePoint
        && st.target.is_some()
        && app.session.active_layer == st.target
        && app.forms.template == TEMPLATE
        && st.target.is_some_and(|id| placeable(app, id))
}

/// The template's values for the choices: the model (when built in), its growth, height and turn.
fn defaults(st: &State, own: bool) -> Value {
    let mut d = json!({"turn": st.turn.round()});
    if !own {
        d["model"] = json!(st.kind.name());
        if st.kind.growth_label().is_some() {
            let g = st.growth.unwrap_or(st.kind.default_growth());
            d["growth"] = json!(match st.kind {
                ModelKind::Rice => format!("{}", g.round().clamp(0.0, 8.0)),
                _ => format!("{g}"),
            });
        }
    }
    if let Some(h) = st.height {
        d["height"] = json!(h);
    }
    d
}

/// Keeps the Place template as the pane's choices say, while clicks place models; and takes in
/// what the browser's storage answers.
pub(crate) fn poll(app: &mut RustGisApp) {
    if let Some(slot) = &app.ui.models3d.listing {
        let got = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = got {
            app.ui.models3d.shared = Some(r);
            app.ui.models3d.listing = None;
        }
    }
    if let Some((name, slot)) = &app.ui.models3d.fetching {
        let got = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = got {
            let name = name.clone();
            app.ui.models3d.fetching = None;
            match r {
                Ok(bytes) => {
                    use base64::Engine;
                    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                    new_own_layer(app, json!({"data": data, "modelName": name}));
                }
                Err(e) => app.session.notify(crate::i18n::fmt("{name}: {e}", &[("name", &name), ("e", &e)]), true),
            }
        }
    }
    if placing(app)
        && let Some(id) = app.ui.models3d.target
    {
        let own = own_model(app, id).is_some();
        let d = defaults(&app.ui.models3d, own);
        if app.ui.models3d.written.as_ref() != Some(&(id, d.clone())) {
            app.ui.models3d.written = Some((id, d.clone()));
            if let Err(e) = app.run("edit.template", json!({"layer": id, "name": TEMPLATE, "defaults": d})) {
                app.session.notify(e, true);
            }
        }
    }
}

/// Makes a layer for a model of one's own (`params` give its file) and starts placing it.
fn new_own_layer(app: &mut RustGisApp, params: Value) {
    match app.run("layer.modelLayer", params) {
        Ok(r) => {
            if let Some(id) = r["layer"].as_u64().and_then(|v| u32::try_from(v).ok()) {
                start(app, id);
            }
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// The layer the built-in models go on: the one made before, else a new one.
fn builtin_layer(app: &mut RustGisApp) -> Option<u32> {
    let found = app.session.map().layers.iter().rev().find(|l| {
        l.model.as_ref().is_some_and(|m| m.mesh.is_none() && m.kind_field.as_deref() == Some("model"))
            && l.design.templates.iter().any(|t| t.name == TEMPLATE)
    });
    if let Some(l) = found {
        return Some(l.id);
    }
    match app.run("layer.modelLayer", json!({})) {
        Ok(r) => r["layer"].as_u64().and_then(|v| u32::try_from(v).ok()),
        Err(e) => {
            app.session.notify(e, true);
            None
        }
    }
}

/// Clicks place models on layer `id` from now on: editing on, the layer active, its template in
/// use, the Add Point tool.
fn start(app: &mut RustGisApp, id: u32) {
    app.ui.models3d.target = Some(id);
    app.ui.models3d.written = None;
    if !app.session.map().editing.settings.enabled
        && let Err(e) = app.run("edit.enable", json!({"on": true}))
    {
        app.session.notify(e, true);
        return;
    }
    if let Err(e) = app.run("layer.select", json!({"layer": id})) {
        app.session.notify(e, true);
        return;
    }
    app.forms.template = TEMPLATE.to_string();
    app.map.cancel_sketch();
    if let Err(e) = app.run_by_user("tool.set", json!({"tool": Tool::CreatePoint.code()})) {
        app.session.notify(e, true);
        return;
    }
    poll(app);
}

fn stop(app: &mut RustGisApp) {
    let _ = app.run_by_user("tool.set", json!({"tool": Tool::Explore.code()}));
}

/// Tilts the map to see the models standing; a globe becomes a local scene first (models stand
/// on a flat map, not on the whole Earth).
fn view_3d(app: &mut RustGisApp) {
    if app.session.map().projection.is_globe()
        && let Err(e) = app.run("map.viewMode", json!({"mode": "local"}))
    {
        app.session.notify(e, true);
        return;
    }
    if let Err(e) = app.run("map.setPitch", json!({"pitch": 60})) {
        app.session.notify(e, true);
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(tl!(text)).font(semibold(13.0)));
    ui.add_space(2.0);
}

pub(crate) fn pane(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.label(
        RichText::new(tl!("Choose an area and a model, then click the map to stand the model there. Tilt the map to see them in 3D."))
            .small()
            .color(t.text_dim),
    );
    // 1. The area, as LEE RS Lab chooses it.
    crate::rslab::area_choice(app, ui);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Go to the Area")).on_hover_text(tl!("Zoom to the area chosen, its outline on the map")).clicked() {
            crate::rslab::add_area_to_map(app);
        }
        let tilted = app.session.map().camera.pitch > 1.0;
        if ui
            .add(egui::Button::selectable(tilted, tl!("View in 3D")))
            .on_hover_text(tl!("Tilt the map so the models stand up (on the globe, a local scene first)"))
            .clicked()
        {
            if tilted {
                if let Err(e) = app.run("map.setPitch", json!({"pitch": 0})) {
                    app.session.notify(e, true);
                }
            } else {
                view_3d(app);
            }
        }
    });
    // 2. The model.
    heading(ui, "Model");
    let own_target = app.ui.models3d.target.and_then(|id| own_model(app, id).map(|n| (id, n)));
    builtin_models(app, ui, own_target.is_none());
    rupa_models(app, ui, t, own_target.as_ref().map(|o| o.0));
    // 3. Its size and turn.
    heading(ui, "Size and Turn");
    {
        let st = &mut app.ui.models3d;
        ui.horizontal(|ui| {
            let mut own = st.height.is_some();
            if ui
                .checkbox(&mut own, tl!("Height (m)"))
                .on_hover_text(tl!("Every model this tall, instead of each one's usual height"))
                .changed()
            {
                st.height = own.then_some(st.height.unwrap_or(10.0));
            }
            if let Some(h) = st.height.as_mut() {
                ui.add(egui::DragValue::new(h).range(0.2..=500.0).speed(0.1).max_decimals(1));
            }
        });
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Turn"));
            ui.add(egui::Slider::new(&mut st.turn, 0.0..=359.0).suffix("°").integer()).labelled_by(label.id);
        });
    }
    // 4. Place: by clicking, or filling fields.
    heading(ui, "Place on the Map");
    let on = placing(app);
    let what = match &own_target {
        Some((_, name)) => name.clone(),
        None => tl!(app.ui.models3d.kind.label()).to_string(),
    };
    let label = if on { tl!("Stop Placing").to_string() } else { crate::i18n::fmt("Click the Map to Place: {what}", &[("what", &what)]) };
    if ui.add(egui::Button::selectable(on, label).min_size(egui::vec2(ui.available_width(), 26.0))).clicked() {
        if on {
            stop(app);
        } else {
            let id = match &own_target {
                Some((id, _)) => Some(*id),
                None => builtin_layer(app),
            };
            if let Some(id) = id {
                start(app, id);
            }
        }
    }
    if on && let Some(n) = app.ui.models3d.target.and_then(|id| app.session.map().layer(id)).map(|l| l.dataset.features.len()) {
        ui.weak(crate::i18n::fmt("{n} models on this layer. Undo takes the last one back.", &[("n", &n.to_string())]));
    }
    fill(app, ui, own_target.as_ref().map(|o| o.0));
}

/// The built-in models: Rupa 3D Studio's plants grown in KHGIS, then the simple models; and the
/// chosen plant's growth.
fn builtin_models(app: &mut RustGisApp, ui: &mut Ui, chosen: bool) {
    let st = &mut app.ui.models3d;
    let mut picked = None;
    for (title, plants) in [("Trees and crops (as Rupa 3D grows them)", true), ("Simple models", false)] {
        ui.label(RichText::new(tl!(title)).small());
        ui.horizontal_wrapped(|ui| {
            for k in ModelKind::ALL.into_iter().filter(|k| k.plant().is_some() == plants) {
                if ui.add(egui::Button::selectable(chosen && st.kind == k, tl!(k.label()))).clicked() {
                    picked = Some(k);
                }
            }
        });
    }
    if let Some(k) = picked {
        if st.kind != k {
            st.growth = None;
        }
        st.kind = k;
        // The built-in models' layer from now on.
        if st.target.is_some_and(|id| app.session.map().layer(id).is_some_and(|l| l.model.as_ref().is_some_and(|m| m.mesh.is_some()))) {
            let on = placing(app);
            app.ui.models3d.target = None;
            if on && let Some(id) = builtin_layer(app) {
                start(app, id);
            }
        }
    }
    let st = &mut app.ui.models3d;
    if !chosen {
        return;
    }
    let Some(label) = st.kind.growth_label() else { return };
    let mut g = st.growth.unwrap_or(st.kind.default_growth());
    ui.horizontal(|ui| {
        let input = ui.label(tl!(label));
        let changed = match st.kind {
            ModelKind::Rice => {
                const STAGES: [&str; 9] = [
                    "Germination",
                    "Leaf development",
                    "Tillering",
                    "Stem elongation",
                    "Booting",
                    "Flowering",
                    "Milk (green grains)",
                    "Mature (golden)",
                    "Stubble after harvest",
                ];
                let now = g.round().clamp(0.0, 8.0) as usize;
                let mut changed = false;
                egui::ComboBox::from_id_salt("models3d_rice_stage")
                    .selected_text(tl!(STAGES.get(now).copied().unwrap_or("Mature (golden)")))
                    .width(170.0)
                    .show_ui(ui, |ui| {
                        for (i, s) in STAGES.iter().enumerate() {
                            if ui.selectable_label(i == now, tl!(s)).clicked() {
                                g = i as f64;
                                changed = true;
                            }
                        }
                    })
                    .response
                    .labelled_by(input.id);
                changed
            }
            ModelKind::Cashew => {
                ui.add(egui::DragValue::new(&mut g).range(1.0..=40.0).speed(0.2).max_decimals(0)).labelled_by(input.id).changed()
            }
            ModelKind::Cassava | ModelKind::BokChoy => {
                let mut pct = (g * 100.0).round();
                let c = ui.add(egui::Slider::new(&mut pct, 10.0..=100.0).suffix("%")).labelled_by(input.id).changed();
                g = pct / 100.0;
                c
            }
            _ => false,
        };
        if changed {
            st.growth = Some(g);
        }
    });
}

/// Models of one's own: those Rupa 3D Studio sent to this browser (the web app), a model file
/// (the desktop app), and those already on the map.
fn rupa_models(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, chosen: Option<u32>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!("From Rupa 3D Studio")).small());
        ui.add(egui::Hyperlink::from_label_and_url(tl!("Open Rupa 3D ↗"), RUPA).open_in_new_tab(true))
            .on_hover_text(tl!("Make trees, rice, crops and objects there, then send or export them here"));
    });
    if app.services.shared_models.is_some() {
        if app.ui.models3d.shared.is_none() && app.ui.models3d.listing.is_none() {
            ask_shared(app);
        }
        let list = app.ui.models3d.shared.clone();
        match list {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(tl!("Looking for models Rupa sent…"));
                });
            }
            Some(Err(e)) => {
                ui.colored_label(t.red, e);
            }
            Some(Ok(list)) if list.is_empty() => {
                ui.weak(tl!("None yet. In Rupa 3D, use Export › Send to Cambodia 3D and KHGIS, then Refresh."));
            }
            Some(Ok(list)) => {
                let busy = app.ui.models3d.fetching.is_some();
                for m in list {
                    ui.horizontal(|ui| {
                        let h = if m.height > 0.0 { format!("{:.1} m", m.height) } else { String::new() };
                        if ui
                            .add_enabled(!busy, egui::Button::new(tl!("Place It")))
                            .on_hover_text(tl!("Put this model on a layer of its own and click the map to place it"))
                            .clicked()
                        {
                            fetch_shared(app, &m);
                        }
                        ui.label(&m.name);
                        ui.weak(h);
                    });
                }
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(tl!("Reading the model…"));
                    });
                }
            }
        }
        if ui.small_button(tl!("Refresh")).clicked() {
            ask_shared(app);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if ui
            .button(tl!("Import a Model File…"))
            .on_hover_text(tl!("A .glb or .obj model (Rupa 3D Studio's Export › GLB, SketchUp's, Blender's), placed by clicking"))
            .clicked()
            && let Some(path) = crate::filedialog::FileDialog::new()
                .set_title(tl!("Import a 3D model"))
                .add_filter(tl!("3D models"), &["glb", "obj"])
                .pick_file()
        {
            let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Model".into());
            new_own_layer(app, json!({"path": path.display().to_string(), "modelName": name}));
        }
        ui.weak(tl!("In Rupa 3D, Export › GLB, then import the file here."));
    }
    // The models of one's own already on the map: one of them is placed by clicking.
    let own: Vec<(u32, String)> = app
        .session
        .map()
        .layers
        .iter()
        .filter(|l| l.design.templates.iter().any(|t| t.name == TEMPLATE))
        .filter_map(|l| l.model.as_ref().and_then(|m| m.mesh.as_ref()).map(|m| (l.id, m.name.clone())))
        .collect();
    if !own.is_empty() {
        ui.label(RichText::new(tl!("On the map")).small());
        ui.horizontal_wrapped(|ui| {
            for (id, name) in own {
                if ui.add(egui::Button::selectable(chosen == Some(id), name)).clicked() {
                    let on = placing(app);
                    app.ui.models3d.target = Some(id);
                    app.ui.models3d.written = None;
                    if on {
                        start(app, id);
                    }
                }
            }
        });
    }
}

fn ask_shared(app: &mut RustGisApp) {
    let Some(sm) = &app.services.shared_models else { return };
    let slot: Slot<Result<Vec<SharedModel>, String>> = Default::default();
    (sm.list)(slot.clone());
    app.ui.models3d.listing = Some(slot);
}

fn fetch_shared(app: &mut RustGisApp, m: &SharedModel) {
    let Some(sm) = &app.services.shared_models else { return };
    let slot: Slot<Result<Vec<u8>, String>> = Default::default();
    (sm.glb)(m.id.clone(), slot.clone());
    let name = if m.name.trim().is_empty() { "Model".to_string() } else { m.name.clone() };
    app.ui.models3d.fetching = Some((name, slot));
}

/// Fills the selected polygons (fields, orchards) of the active layer with the model, in rows
/// (`analysis.plantingPoints`).
fn fill(app: &mut RustGisApp, ui: &mut Ui, own: Option<u32>) {
    use rustgis_engine::data::GeometryType;
    let polygons = app
        .session
        .active_layer
        .and_then(|id| app.session.map().layer(id))
        .filter(|l| !l.is_raster() && l.geometry_type() == GeometryType::Polygon)
        .map(|l| (l.id, l.selection.len()));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Spacing (m)"));
        ui.add(egui::DragValue::new(&mut app.ui.models3d.spacing).range(0.1..=1000.0).speed(0.1).max_decimals(2)).labelled_by(label.id);
    });
    let tip = match polygons {
        Some((_, 0)) => tl!("Fills every polygon of the active layer (none are selected)"),
        Some(_) => tl!("Fills the selected polygons of the active layer"),
        None => tl!("Select a polygon layer (fields, orchards) in the Layers panel first"),
    };
    if ui.add_enabled(polygons.is_some(), egui::Button::new(tl!("Fill Fields with the Model"))).on_hover_text(tip).clicked()
        && let Some((id, _)) = polygons
    {
        let st = &app.ui.models3d;
        let mut p = json!({"layer": id, "spacing": st.spacing, "stagger": true, "jitter": 0.15});
        match own {
            Some(m) => p["like"] = json!(m),
            None => {
                p["model"] = json!(st.kind.name());
                if st.kind.growth_label().is_some() {
                    p["growth"] = json!(st.growth.unwrap_or(st.kind.default_growth()));
                }
            }
        }
        match app.run("analysis.plantingPoints", p) {
            Ok(r) => {
                let n = r["points"].as_u64().unwrap_or(0).to_string();
                app.session.notify(crate::i18n::fmt("{n} models planted.", &[("n", &n)]), false);
            }
            Err(e) => app.session.notify(e, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_says_what_is_chosen() {
        let mut st = State { kind: ModelKind::Rice, growth: Some(6.0), turn: 30.4, ..State::default() };
        assert_eq!(defaults(&st, false), json!({"turn": 30.0, "model": "rice", "growth": "6"}));
        st.kind = ModelKind::Car;
        st.height = Some(2.0);
        assert_eq!(defaults(&st, false), json!({"turn": 30.0, "model": "car", "height": 2.0}));
        assert_eq!(defaults(&st, true), json!({"turn": 30.0, "height": 2.0}));
    }

    #[test]
    fn clicks_place_the_chosen_model() {
        let mut app = RustGisApp::with_sample();
        app.ui.models3d.kind = ModelKind::Mango;
        let id = builtin_layer(&mut app).expect("a layer for the models");
        start(&mut app, id);
        assert!(placing(&app), "the Add Point tool on the models' layer, with its template");
        let l = app.session.map().layer(id).unwrap();
        let t = l.design.templates.iter().find(|t| t.name == TEMPLATE).unwrap();
        assert!(t.defaults.iter().any(|(k, v)| k == "model" && v.to_string() == "mango"), "{:?}", t.defaults);
        // The same layer the next time.
        assert_eq!(builtin_layer(&mut app), Some(id));
        stop(&mut app);
        assert!(!placing(&app));
    }
}
