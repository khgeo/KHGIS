//! The 3D Models pane: choose an area (a province, district or commune, as LEE RS Lab does, or
//! the map view), choose a model (Rupa 3D Studio's trees and crops grown in KHGIS, the simple
//! built-in ones, a model Rupa sent to this browser, or a model file of one's own), then click the
//! map to stand it there, or fill the selected fields with it, and tilt the map to see them in 3D.
//!
//! Clicks add points to one layer made for it (`layer.modelLayer`), 3D Models, through its feature
//! template, Place, which says the model, its growth, height and turn: the template follows the
//! choices here, so a click is one ordinary Add Point edit that Undo takes back. Models of one's own
//! are kept on that same layer (`layer.modelImport` with `add`), each point naming its model.

use egui::{Color32, RichText, Ui};
use rustgis_engine::Tool;
use rustgis_engine::data::mesh3d::Mesh3d;
use rustgis_engine::map::models::ModelKind;
use rustgis_engine::map::plants::{Tweak, designable};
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
    /// The model of one's own clicks place, by its name on the layer; `None` the built-in `kind`.
    pub own: Option<String>,
    /// Metres between the plants when filling fields.
    pub spacing: f64,
    /// How fields are filled: by spacing, plants per hectare, or each polygon's own count field.
    pub fill_by: FillBy,
    /// Plants per hectare.
    pub density: f64,
    /// The polygons' field of how many plants each holds.
    pub count_field: String,
    /// How many different trees the filled plants grow as (1: all alike).
    pub variety: f64,
    /// Ages (or growth) from and to, each plant its own at random; off: one for all.
    pub mixed_ages: bool,
    pub ages: (f64, f64),
    /// Planted over these years, each plant in its own (the trees then grow with the time slider).
    pub planted: bool,
    pub planted_years: (f64, f64),
    /// The template last written: the layer and its defaults.
    written: Option<(u32, Value)>,
    /// The models Rupa sent to this browser, once listed.
    shared: Option<Result<Vec<SharedModel>, String>>,
    listing: Option<Slot<Result<Vec<SharedModel>, String>>>,
    /// The model being read from the browser's storage: its name and the read.
    fetching: Option<(String, Slot<Result<Vec<u8>, String>>)>,
    /// A tree of one's own design: how it differs from its species', and which of its kind.
    pub tweak: Tweak,
    pub seed: u32,
    /// The design grown for the preview, by what it was grown as.
    preview: Option<(String, std::sync::Arc<Mesh3d>)>,
    /// The preview's turn and tilt (radians).
    yaw: f32,
    pitch: f32,
}

impl Default for State {
    fn default() -> Self {
        State {
            kind: ModelKind::Cashew,
            growth: None,
            height: None,
            turn: 0.0,
            target: None,
            own: None,
            spacing: 6.0,
            fill_by: FillBy::Density,
            density: 100.0,
            count_field: String::new(),
            variety: 10.0,
            mixed_ages: false,
            ages: (3.0, 10.0),
            planted: false,
            planted_years: (2015.0, 2020.0),
            written: None,
            shared: None,
            listing: None,
            fetching: None,
            tweak: Tweak::default(),
            seed: 1,
            preview: None,
            yaw: 0.6,
            pitch: 0.25,
        }
    }
}

/// A layer's one model for every point (as layers were made before models shared one), by name.
fn wide_model(app: &RustGisApp, id: u32) -> Option<String> {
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

/// The template's values for the choices: the model (by name: built in, or one's own on the
/// layer; none when the layer has one `wide` model for every point), its growth, height and turn.
fn defaults(st: &State, wide: bool) -> Value {
    let mut d = json!({"turn": st.turn.round()});
    if let (false, Some(name)) = (wide, &st.own) {
        d["model"] = json!(name);
    } else if !wide {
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
                    add_own(app, json!({"data": data, "name": name}));
                }
                Err(e) => app.session.notify(crate::i18n::fmt("{name}: {e}", &[("name", &name), ("e", &e)]), true),
            }
        }
    }
    // A model of one's own no longer on the layer (Undo, another project): the built-in ones.
    if let Some(name) = app.ui.models3d.own.clone() {
        let kept = app
            .ui
            .models3d
            .target
            .and_then(|id| app.session.map().layer(id))
            .and_then(|l| l.model.as_ref())
            .is_some_and(|m| m.mesh_named(&name).is_some() || m.mesh.as_ref().is_some_and(|w| w.name == name));
        if !kept {
            app.ui.models3d.own = None;
        }
    }
    if placing(app)
        && let Some(id) = app.ui.models3d.target
    {
        let wide = wide_model(app, id).is_some();
        let d = defaults(&app.ui.models3d, wide);
        if app.ui.models3d.written.as_ref() != Some(&(id, d.clone())) {
            app.ui.models3d.written = Some((id, d.clone()));
            if let Err(e) = app.run("edit.template", json!({"layer": id, "name": TEMPLATE, "defaults": d})) {
                app.session.notify(e, true);
            }
        }
    }
}

/// Adds a model of one's own (`params` give its file, data or design, and its name) to the 3D
/// Models layer, beside the others placed there, and starts placing it.
fn add_own(app: &mut RustGisApp, mut params: Value) {
    let Some(id) = builtin_layer(app) else { return };
    params["layer"] = json!(id);
    params["add"] = json!(true);
    match app.run("layer.modelImport", params) {
        Ok(m) => {
            // What came in, so a model of the wrong size is seen at once (a Height sets it).
            let name = m["name"].as_str().unwrap_or_default().to_string();
            if let (Some(h), Some(n)) = (m["height"].as_f64(), m["triangles"].as_u64()) {
                let text = crate::i18n::fmt(
                    "{name}: {n} triangles, {h} m tall. Click the map to place it.",
                    &[("name", &name), ("n", &n.to_string()), ("h", &format!("{h:.1}"))],
                );
                app.session.notify(text, !(0.2..=300.0).contains(&h));
            }
            app.ui.models3d.own = Some(name);
            start(app, id);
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
    if let Err(e) = app.run("map.setPitch", json!({"pitch": 60})) {
        app.session.notify(e, true);
    }
    // A drag on the map then turns and tilts it about the models (Orbit, by the zoom buttons).
    app.map.orbit = true;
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
            .on_hover_text(tl!("Tilt the map so the models stand up, and turn on Orbit: drag the map to see them from any side"))
            .clicked()
        {
            if tilted {
                if let Err(e) = app.run("map.setPitch", json!({"pitch": 0})) {
                    app.session.notify(e, true);
                }
                app.map.orbit = false;
            } else {
                view_3d(app);
            }
        }
    });
    // 2. The model.
    heading(ui, "Model");
    // A model of one's own chosen: a layer's one for every point, else one on the 3D Models layer.
    let wide = app.ui.models3d.target.and_then(|id| wide_model(app, id).map(|n| (id, n)));
    let own_target: Option<(u32, String)> = wide.clone().or_else(|| app.ui.models3d.target.zip(app.ui.models3d.own.clone()));
    builtin_models(app, ui, own_target.is_none());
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
            let id = match &wide {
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
    // 5. A design of one's own, and models from Rupa 3D Studio.
    heading(ui, "More Models");
    if own_target.is_none() {
        designer(app, ui, t);
    }
    rupa_models(app, ui, t, own_target.clone());
    // 6. Fields filled with the model.
    heading(ui, "Fill Fields");
    let like = own_target.map(|(id, name)| (id, wide.is_none().then_some(name)));
    fill(app, ui, like);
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
        st.own = None;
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
fn rupa_models(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, chosen: Option<(u32, String)>) {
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
                            .on_hover_text(tl!("Add this model to the 3D Models layer and click the map to place it"))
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
            add_own(app, json!({"path": path.display().to_string(), "name": name}));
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
        .filter_map(|l| l.model.as_ref().map(|m| (l.id, m)))
        .flat_map(|(id, m)| m.mesh.iter().chain(&m.meshes).map(move |x| (id, x.name.clone())))
        .collect();
    if !own.is_empty() {
        ui.label(RichText::new(tl!("On the map")).small());
        ui.horizontal_wrapped(|ui| {
            for (id, name) in own {
                let picked = chosen.as_ref().is_some_and(|c| c.0 == id && c.1 == name);
                if ui.add(egui::Button::selectable(picked, &name)).clicked() {
                    let on = placing(app);
                    app.ui.models3d.target = Some(id);
                    app.ui.models3d.own = Some(name);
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

/// How a field is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillBy {
    Spacing,
    Density,
    Count,
}

/// Fills the selected polygons (fields, orchards) of the active layer with the model, in rows
/// (`analysis.plantingPoints`).
/// `own` is a layer whose model the plants take: its one for every point, else the one named.
fn fill(app: &mut RustGisApp, ui: &mut Ui, own: Option<(u32, Option<String>)>) {
    let built_in = own.is_none();
    use rustgis_engine::data::GeometryType;
    let polygons = app
        .session
        .active_layer
        .and_then(|id| app.session.map().layer(id))
        .filter(|l| !l.is_raster() && l.geometry_type() == GeometryType::Polygon)
        .map(|l| (l.id, l.selection.len()));
    ui.add_space(4.0);
    let numeric: Vec<String> = polygons
        .and_then(|(id, _)| app.session.map().layer(id))
        .map(|l| l.dataset.fields.iter().filter(|f| f.ty.is_numeric()).map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    let st = &mut app.ui.models3d;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut st.fill_by, FillBy::Density, tl!("Per hectare"));
        ui.selectable_value(&mut st.fill_by, FillBy::Spacing, tl!("Spacing"));
        ui.add_enabled_ui(!numeric.is_empty(), |ui| {
            ui.selectable_value(&mut st.fill_by, FillBy::Count, tl!("Count in each field"))
                .on_hover_text(tl!("A field of the polygons says how many plants each holds (a 1 ha farm of 40 cashews: 40)"));
        });
    });
    match st.fill_by {
        FillBy::Spacing => {
            ui.horizontal(|ui| {
                let label = ui.label(tl!("Spacing (m)"));
                ui.add(egui::DragValue::new(&mut st.spacing).range(0.1..=1000.0).speed(0.1).max_decimals(2)).labelled_by(label.id);
            });
        }
        FillBy::Density => {
            ui.horizontal(|ui| {
                let label = ui.label(tl!("Plants per hectare"));
                ui.add(egui::DragValue::new(&mut st.density).range(0.01..=1_000_000.0).speed(1.0).max_decimals(1)).labelled_by(label.id);
                ui.label(
                    egui::RichText::new(crate::i18n::fmt("{m} m apart", &[("m", &format!("{:.1}", 100.0 / st.density.max(0.01).sqrt()))]))
                        .weak(),
                );
            });
        }
        FillBy::Count => {
            if !numeric.contains(&st.count_field) {
                st.count_field = numeric.first().cloned().unwrap_or_default();
            }
            ui.horizontal(|ui| {
                ui.label(tl!("Plants in each field from"));
                egui::ComboBox::from_id_salt("models_count_field").selected_text(st.count_field.as_str()).show_ui(ui, |ui| {
                    for f in &numeric {
                        ui.selectable_value(&mut st.count_field, f.clone(), f.as_str());
                    }
                });
            });
        }
    }
    if own.is_none() && st.kind.plant().is_some() {
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Different trees"));
            ui.add(egui::Slider::new(&mut st.variety, 1.0..=64.0).step_by(1.0))
                .labelled_by(label.id)
                .on_hover_text(tl!("How many different trees the field grows: each grown, turned and sized its own way (1: all alike)"));
        });
        if let Some(g) = st.kind.growth_label() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.mixed_ages, tl!("Mixed"));
                ui.label(tl!(g));
                ui.add_enabled(st.mixed_ages, egui::DragValue::new(&mut st.ages.0).range(0.0..=200.0).speed(0.1));
                ui.label("–");
                ui.add_enabled(st.mixed_ages, egui::DragValue::new(&mut st.ages.1).range(0.0..=200.0).speed(0.1));
            });
        }
    }
    if own.is_none() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut st.planted, tl!("Planted in")).on_hover_text(tl!(
                "Each plant goes in on its own day in these years; on the time slider the trees then grow year by year"
            ));
            ui.add_enabled(st.planted, egui::DragValue::new(&mut st.planted_years.0).range(1900.0..=2100.0).speed(0.2).max_decimals(0));
            ui.label("–");
            ui.add_enabled(st.planted, egui::DragValue::new(&mut st.planted_years.1).range(1900.0..=2100.0).speed(0.2).max_decimals(0));
        });
    }
    let tip = match polygons {
        Some((_, 0)) => tl!("Fills every polygon of the active layer (none are selected)"),
        Some(_) => tl!("Fills the selected polygons of the active layer"),
        None => tl!("Select a polygon layer (fields, orchards) in the Layers panel first"),
    };
    if ui.add_enabled(polygons.is_some(), egui::Button::new(tl!("Fill Fields with the Model"))).on_hover_text(tip).clicked()
        && let Some((id, _)) = polygons
    {
        let st = &app.ui.models3d;
        let mut p = json!({"layer": id, "stagger": true, "jitter": 0.15});
        match st.fill_by {
            FillBy::Spacing => p["spacing"] = json!(st.spacing),
            FillBy::Density => p["density"] = json!(st.density),
            FillBy::Count => p["countField"] = json!(st.count_field),
        }
        match own {
            Some((m, name)) => {
                p["like"] = json!(m);
                if let Some(n) = name {
                    p["likeModel"] = json!(n);
                }
            }
            None => {
                p["model"] = json!(st.kind.name());
                if st.kind.growth_label().is_some() {
                    if st.mixed_ages {
                        p["growthRange"] = json!([st.ages.0, st.ages.1]);
                    } else {
                        p["growth"] = json!(st.growth.unwrap_or(st.kind.default_growth()));
                    }
                }
                if st.kind.plant().is_some() {
                    p["variety"] = json!(st.variety.round().clamp(1.0, 64.0) as u64);
                }
                if st.planted {
                    p["planted"] = json!(years(st.planted_years));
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
    let st = &app.ui.models3d;
    if built_in
        && st.planted
        && ui
            .button(tl!("Watch Them Grow"))
            .on_hover_text(tl!("Plays the time slider year by year from the first planting to 15 years after the last"))
            .clicked()
    {
        let [a, b] = years(st.planted_years);
        let r = app
            .run("time.set", json!({"start": a.to_string(), "end": (b + 15).to_string(), "unit": "year"}))
            .and_then(|_| app.run("time.goTo", json!({"step": 0})))
            .and_then(|_| crate::timebar::play(app));
        if let Err(e) = r {
            app.session.notify(e, true);
        }
    }
}

/// The first and last planting year, in order.
fn years(y: (f64, f64)) -> [i64; 2] {
    let (a, b) = (y.0.round() as i64, y.1.round() as i64);
    [a.min(b), a.max(b)]
}

fn rgb32(c: [f64; 3]) -> Color32 {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(b(c[0]), b(c[1]), b(c[2]))
}

fn rgb_of(c: Color32) -> [f64; 3] {
    [f64::from(c.r()) / 255.0, f64::from(c.g()) / 255.0, f64::from(c.b()) / 255.0]
}

fn hex(c: [f64; 3]) -> String {
    let c = rgb32(c);
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// `layer.modelLayer`'s `"design"` for the pane's choices.
fn design_params(st: &State) -> Value {
    let tw = st.tweak.held();
    let mut d = json!({
        "plant": st.kind.name(),
        "growth": st.growth.unwrap_or(st.kind.default_growth()),
        "seed": st.seed,
        "branching": tw.branching,
        "leaves": tw.leaves,
        "leafSize": tw.leaf_size,
        "gnarl": tw.gnarl,
    });
    if let Some(f) = tw.fruit {
        d["fruit"] = json!(f);
    }
    if let Some(c) = tw.leaf {
        d["leafColor"] = json!(hex(c));
    }
    if let Some(c) = tw.bark {
        d["barkColor"] = json!(hex(c));
    }
    d
}

/// Rupa 3D Studio's tree panel, in KHGIS: the chosen plant's branching, leaves, gnarliness,
/// fruit and colours, a preview to turn, and Use This Design (added to the 3D Models layer, placed
/// by clicking).
fn designer(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let Some(plant) = app.ui.models3d.kind.plant() else { return };
    let mut use_it = false;
    egui::CollapsingHeader::new(RichText::new(tl!("Design Your Own (as in Rupa 3D)")).font(semibold(12.5)))
        .id_salt("models3d_design")
        .default_open(false)
        .show(ui, |ui| {
            let st = &mut app.ui.models3d;
            ui.horizontal(|ui| {
                let label = ui.label(tl!("Seed"));
                ui.add(egui::DragValue::new(&mut st.seed).range(0..=99_999)).labelled_by(label.id);
                if ui.small_button(tl!("Another")).on_hover_text(tl!("Another tree of the same design")).clicked() {
                    st.seed = st.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % 100_000;
                }
            });
            if designable(plant) {
                let tw = &mut st.tweak;
                for (label, v, lo, hi) in [
                    ("Branching", &mut tw.branching, 0.4, 2.0),
                    ("Leaf density", &mut tw.leaves, 0.0, 2.5),
                    ("Leaf size", &mut tw.leaf_size, 0.4, 2.5),
                    ("Gnarliness", &mut tw.gnarl, 0.0, 3.0),
                ] {
                    ui.horizontal(|ui| {
                        let l = ui.label(tl!(label));
                        ui.add(egui::Slider::new(v, lo..=hi).max_decimals(2)).labelled_by(l.id);
                    });
                }
                if plant != rustgis_engine::map::plants::Plant::Pine {
                    ui.horizontal(|ui| {
                        let mut own = tw.fruit.is_some();
                        if ui.checkbox(&mut own, tl!("Fruit")).changed() {
                            tw.fruit = own.then_some(0.3);
                        }
                        if let Some(f) = tw.fruit.as_mut() {
                            ui.add(egui::Slider::new(f, 0.0..=1.0).max_decimals(2));
                        }
                    });
                }
                for (label, c, d) in [("Leaves", &mut tw.leaf, [0.22, 0.42, 0.14]), ("Bark", &mut tw.bark, [0.47, 0.42, 0.36])] {
                    ui.horizontal(|ui| {
                        ui.label(tl!(label));
                        let mut col = rgb32(c.unwrap_or(d));
                        if crate::widgets::color_button(ui, &mut col).changed() {
                            *c = Some(rgb_of(col));
                        }
                        if c.is_some() && ui.small_button(tl!("Species' own")).clicked() {
                            *c = None;
                        }
                    });
                }
                if ui.small_button(tl!("Reset")).clicked() {
                    *tw = Tweak::default();
                }
            } else {
                ui.weak(tl!("Rice, palms and crops grow as they do: their growth and seed change them."));
            }
            // The design grown, once for each change.
            let growth = st.growth.unwrap_or(st.kind.default_growth());
            let key = format!("{plant:?} {growth} {} {:?}", st.seed, st.tweak.held());
            if st.preview.as_ref().is_none_or(|p| p.0 != key) {
                let mesh = rustgis_engine::map::plants::design(plant, growth, st.seed, st.tweak);
                st.preview = Some((key, std::sync::Arc::new(mesh)));
            }
            let Some((_, mesh)) = st.preview.clone() else { return };
            preview(ui, st, &mesh, t);
            let n = mesh.triangles.len();
            let max = rustgis_engine::data::mesh3d::MAX_TRIANGLES;
            if n > max {
                ui.colored_label(
                    t.red,
                    crate::i18n::fmt(
                        "{n} triangles: more than {max} a model may have. Fewer branches or leaves.",
                        &[("n", &n.to_string()), ("max", &max.to_string())],
                    ),
                );
            } else {
                let h = format!("{:.1}", mesh.height());
                ui.weak(crate::i18n::fmt("{n} triangles, {h} m tall. Drag the picture to turn it.", &[("n", &n.to_string()), ("h", &h)]));
            }
            use_it = ui
                .add_enabled(n > 0 && n <= max, egui::Button::new(tl!("Use This Design")))
                .on_hover_text(tl!("Add this design to the 3D Models layer and click the map to place it"))
                .clicked();
        });
    if use_it {
        let st = &app.ui.models3d;
        let name = crate::i18n::fmt("{plant} design", &[("plant", tl!(st.kind.label()))]);
        let params = json!({"design": design_params(st), "name": name});
        add_own(app, params);
    }
}

/// The design in a box, lit from the upper left, turned by dragging.
fn preview(ui: &mut Ui, st: &mut State, mesh: &Mesh3d, t: &Tokens) {
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 220.0), egui::Sense::drag());
    if resp.dragged() {
        let d = resp.drag_delta();
        st.yaw += d.x * 0.012;
        st.pitch = (st.pitch + d.y * 0.01).clamp(-0.1, 1.45);
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, if t.dark { Color32::from_rgb(0x1E, 0x26, 0x2E) } else { Color32::from_rgb(0xE9, 0xF1, 0xF5) });
    let height = mesh.height().max(0.05);
    let reach = mesh.positions.iter().map(|p| p[0].hypot(p[1])).fold(0.0f32, f32::max).max(0.05);
    let size = height.max(2.0 * reach);
    let scale = rect.height().min(rect.width()) * 0.82 / size;
    let (sy, cy) = st.yaw.sin_cos();
    let (sp, cp) = st.pitch.sin_cos();
    // x across, depth away from the eye, z up.
    let view = |p: &[f32; 3]| -> [f32; 3] {
        let x = p[0] * cy - p[1] * sy;
        let y = p[0] * sy + p[1] * cy;
        let z = p[2] - height * 0.5;
        [x, y * cp - z * sp, y * sp + z * cp]
    };
    let centre = rect.center();
    let at = |v: [f32; 3]| egui::pos2(centre.x + v[0] * scale, centre.y - v[2] * scale);
    let light = {
        let l = [-0.45f32, -0.55, 0.7];
        let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / n, l[1] / n, l[2] / n]
    };
    let mut tris: Vec<(f32, [[f32; 3]; 3], [u8; 4])> = mesh
        .triangles
        .iter()
        .zip(&mesh.colors)
        .filter_map(|(tri, c)| {
            let p = |i: u32| mesh.positions.get(i as usize).map(view);
            let (a, b, cc) = (p(tri[0])?, p(tri[1])?, p(tri[2])?);
            Some(((a[1] + b[1] + cc[1]) / 3.0, [a, b, cc], *c))
        })
        .collect();
    // Far ones first, near ones over them.
    tris.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut m = egui::Mesh::default();
    for (_, [a, b, c], col) in tris {
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
        let lit = 0.5 + 0.5 * ((n[0] * light[0] + n[1] * light[1] + n[2] * light[2]) / len).abs();
        let shade = |ch: u8| (f32::from(ch) * lit).round().clamp(0.0, 255.0) as u8;
        let colour = Color32::from_rgb(shade(col[0]), shade(col[1]), shade(col[2]));
        let i = m.vertices.len() as u32;
        m.colored_vertex(at(a), colour);
        m.colored_vertex(at(b), colour);
        m.colored_vertex(at(c), colour);
        m.add_triangle(i, i + 1, i + 2);
    }
    painter.add(egui::Shape::mesh(m));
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
        st.own = Some("Cashew 12 yrs".into());
        assert_eq!(defaults(&st, false), json!({"turn": 30.0, "model": "Cashew 12 yrs", "height": 2.0}));
    }

    #[test]
    fn a_design_is_asked_for_as_set() {
        let mut st = State { kind: ModelKind::Cashew, growth: Some(12.0), seed: 9, ..State::default() };
        st.tweak.leaves = 1.5;
        st.tweak.leaf = Some([1.0, 0.0, 0.0]);
        let d = design_params(&st);
        assert_eq!(d["plant"], json!("cashew"));
        assert_eq!(d["growth"], json!(12.0));
        assert_eq!(d["leaves"], json!(1.5));
        assert_eq!(d["leafColor"], json!("#FF0000"));
        assert!(d.get("barkColor").is_none() && d.get("fruit").is_none());
        let mut app = RustGisApp::with_sample();
        app.ui.models3d = st;
        add_own(&mut app, json!({"design": d, "name": "Cashew design"}));
        assert!(placing(&app), "the design placed by clicking");
        let id = app.ui.models3d.target.unwrap();
        assert_eq!(app.ui.models3d.own.as_deref(), Some("Cashew design"));
        let m = app.session.map().layer(id).and_then(|l| l.model.clone()).unwrap();
        assert!(m.mesh.is_none() && m.mesh_named("Cashew design").is_some(), "kept beside the built-in models");
    }

    #[test]
    fn every_model_goes_on_one_layer() {
        let mut app = RustGisApp::with_sample();
        let id = builtin_layer(&mut app).unwrap();
        let click = |app: &mut RustGisApp, x: f64| {
            poll(app);
            let p = crate::mapview::with_template(app, json!({"geometry": {"type": "Point", "coordinates": [x, 11.55]}}));
            assert!(app.run("edit.addFeature", p).is_ok());
        };
        start(&mut app, id);
        click(&mut app, 104.90);
        for (i, plant) in ["mango", "cashew"].iter().enumerate() {
            add_own(&mut app, json!({"design": {"plant": plant, "growth": 5}, "name": format!("Mine {i}")}));
            assert_eq!(app.ui.models3d.target, Some(id), "the same layer");
            click(&mut app, 104.91 + i as f64 / 100.0);
        }
        app.ui.models3d.own = None;
        app.ui.models3d.kind = ModelKind::Car;
        click(&mut app, 104.95);
        let l = app.session.map().layer(id).unwrap();
        let names: Vec<String> = (0..l.dataset.features.len()).map(|r| l.dataset.value(r, 0).to_string()).collect();
        assert_eq!(names, ["cashew", "Mine 0", "Mine 1", "car"]);
        assert_eq!(l.model.as_ref().map(|m| m.meshes.len()), Some(2));
        let n = app.session.map().layers.iter().filter(|l| l.design.templates.iter().any(|t| t.name == TEMPLATE)).count();
        assert_eq!(n, 1, "one layer for every model");
    }

    #[test]
    fn a_click_on_the_map_adds_the_model() {
        let mut app = RustGisApp::with_sample();
        app.ui.models3d.kind = ModelKind::Cashew;
        let id = builtin_layer(&mut app).unwrap();
        start(&mut app, id);
        // As the map view's Add Point click does.
        let p = crate::mapview::with_template(&app, json!({"geometry": {"type": "Point", "coordinates": [104.92, 11.55]}}));
        assert_eq!(p["template"], json!(TEMPLATE), "the click carries the template");
        let r = app.run("edit.addFeature", p);
        assert!(r.is_ok(), "{r:?}");
        let l = app.session.map().layer(id).unwrap();
        assert_eq!(l.dataset.features.len(), 1);
        assert_eq!(l.dataset.value(0, 0).to_string(), "cashew");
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
