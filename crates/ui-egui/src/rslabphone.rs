//! LEE RS Lab on a phone: the lab's work in six steps sized for a finger, for students with a
//! phone and no computer, in the touch interface (`rustgis-ui-touch`'s RS Lab sheet). The steps
//! run the lab's own commands and chains ([`crate::rslab`]): the same images, indices and
//! classifiers as the desktop pane, with the choices a first class needs and the rest left at the
//! lab's defaults (the desktop pane still has them all).
//!
//! 1. **Image**: a study area, then the clearest Sentinel-2 image of it, searched, picked and
//!    downloaded in one tap.
//! 2. **Look**: true and false colour, and the indices (NDVI, NDWI, MNDWI, NDBI…).
//! 3. **Train**: tap a class, move the map so the cross is on a place of that class, and Add: a
//!    square of 3 × 3 pixels goes in the training layer with that class.
//! 4. **Classify**: a classifier and its result, the training accuracy and each class's area.
//! 5. **Compare**: the image, NDVI, MNDWI and the class map in views that move together.
//! 6. **Save**: the map as a picture, the class map as a GeoTIFF, the training areas as a layer.

use egui::{RichText, Ui, Vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{self, Dataset};

/// The steps, as their chips say them.
const STEPS: [&str; 6] = ["1 Image", "2 Look", "3 Train", "4 Classify", "5 Compare", "6 Save"];
/// A finger's height.
const TALL: f32 = 44.0;
/// The training layer the phone adds to (the desktop pane's too).
const TRAINING: &str = "training";

/// Whether the map's cross is wanted: training areas go where it is.
pub fn wants_cross(app: &RustGisApp) -> bool {
    app.ui.rslab.phone_step == 2
}

fn big(ui: &mut Ui, label: &str, main: bool, enabled: bool) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let text = RichText::new(label).size(16.0).color(if main && enabled { egui::Color32::WHITE } else { t.text });
    let mut b = egui::Button::new(text).min_size(Vec2::new(ui.available_width().min(360.0), TALL));
    if main && enabled {
        b = b.fill(t.accent);
    }
    ui.add_enabled(enabled, b).clicked()
}

fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(14.0).weak());
}

/// The RS Lab sheet's contents.
pub fn sheet(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    // The steps, as chips a finger can hit.
    egui::ScrollArea::horizontal().id_salt("rslab_phone_steps").show(ui, |ui| {
        ui.horizontal(|ui| {
            for (i, label) in STEPS.iter().enumerate() {
                let on = app.ui.rslab.phone_step == i;
                let text = RichText::new(tl!(label)).size(15.0).color(if on { t.accent_text } else { t.text });
                let chip = egui::Button::new(text).fill(if on { t.checked } else { t.input }).min_size(Vec2::new(TALL, TALL - 6.0));
                if ui.add(chip).clicked() {
                    app.ui.rslab.phone_step = i;
                }
            }
        });
    });
    progress(app, ui);
    auto_download(app);
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("rslab_phone_body").auto_shrink([false, true]).show(ui, |ui| {
        match app.ui.rslab.phone_step {
            0 => image_step(app, ui),
            1 => look_step(app, ui),
            2 => train_step(app, ui),
            3 => classify_step(app, ui),
            4 => compare_step(app, ui),
            _ => save_step(app, ui),
        }
        ui.add_space(6.0);
        for (ok, line) in app.ui.rslab.log.iter().rev().take(3) {
            ui.label(RichText::new(format!("{} {line}", if *ok { "✓" } else { "✗" })).size(13.0).color(if *ok {
                t.text_dim
            } else {
                t.red
            }));
        }
    });
}

/// The run under way, with its Cancel.
fn progress(app: &mut RustGisApp, ui: &mut Ui) {
    let job = crate::analysispane::background_job(app);
    let searching = app.ui.rslab.search.is_some();
    let line = match (&app.ui.rslab.chain, job) {
        (Some(c), job) => {
            let mut text = format!("{} ({}/{})", c.title, (c.done + 1).min(c.total), c.total);
            if let Some((name, Some(f))) = job {
                text.push_str(&format!(" · {} {:.0}%", tl!(name), f * 100.0));
            }
            Some(text)
        }
        (None, Some((name, done))) => Some(match done {
            Some(f) => format!("{} {:.0}%", tl!(name), f * 100.0),
            None => tl!(name).to_string(),
        }),
        (None, None) if searching => Some(tl!("Searching…").to_string()),
        _ => None,
    };
    if let Some(line) = line {
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label(RichText::new(line).size(14.0));
            cancel = ui.add(egui::Button::new(tl!("Cancel")).min_size(Vec2::new(TALL * 1.6, TALL - 8.0))).clicked();
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        if cancel {
            crate::analysispane::cancel_job(app);
            app.ui.rslab.chain = None;
            app.ui.rslab.search = None;
            app.ui.rslab.phone_auto = false;
            rslab::say(app, false, tl!("cancelled").to_string());
        }
    }
}

/// Get Image's search answered: the clearest date picked and downloaded, without a list to
/// choose from on a small screen.
fn auto_download(app: &mut RustGisApp) {
    let st = &app.ui.rslab;
    if !st.phone_auto || st.search.is_some() || st.chain.is_some() {
        return;
    }
    app.ui.rslab.phone_auto = false;
    if app.ui.rslab.scenes.is_empty() {
        rslab::say(app, false, tl!("No clear image of the area in these dates: try more months, or a higher cloud limit.").to_string());
        return;
    }
    app.ui.rslab.picked = Some(0);
    let date = app.ui.rslab.scenes.first().map(|s| s.date.clone()).unwrap_or_default();
    rslab::download(app);
    app.ui.rslab.downloaded = date;
}

fn image_step(app: &mut RustGisApp, ui: &mut Ui) {
    ui.label(RichText::new(tl!("Study area")).size(16.0).strong());
    rslab::area_choice(app, ui);
    let area = rslab::area(app);
    match &area {
        Ok(a) if !a.place.is_empty() => note(ui, &format!("✓ {}", a.place)),
        Ok(_) => note(ui, tl!("✓ The area is set.")),
        Err(e) => note(ui, e),
    }
    ui.add_space(8.0);
    ui.label(RichText::new(tl!("Sentinel-2 image")).size(16.0).strong());
    let st = &mut app.ui.rslab;
    egui::Grid::new("rslab_phone_dates").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        ui.label(tl!("From"));
        ui.add(egui::TextEdit::singleline(&mut st.start).desired_width(120.0).hint_text("YYYY-MM-DD"));
        ui.end_row();
        ui.label(tl!("To"));
        ui.add(egui::TextEdit::singleline(&mut st.end).desired_width(120.0).hint_text("YYYY-MM-DD"));
        ui.end_row();
        ui.label(tl!("Most cloud"));
        ui.add(egui::Slider::new(&mut st.cloud, 0.0..=100.0).suffix(" %").integer());
        ui.end_row();
    });
    let busy = rslab::busy(app) || app.ui.rslab.search.is_some();
    if big(ui, tl!("Get the Clearest Image"), true, area.is_ok() && !busy) {
        let st = &mut app.ui.rslab;
        if st.dataset != Dataset::Sentinel2 {
            st.dataset = Dataset::Sentinel2;
            st.cell = Dataset::Sentinel2.cell();
        }
        st.mask = true;
        st.phone_auto = true;
        rslab::search(app);
    }
    note(ui, tl!("Searches the dates, picks the clearest, masks its clouds and adds it to the map, clipped to the area."));
    if !app.ui.rslab.image.is_empty() {
        ui.add_space(4.0);
        note(ui, &crate::i18n::fmt("Image: {name}. Next: 2 Look.", &[("name", &app.ui.rslab.image)]));
    }
}

fn image_or_say(app: &RustGisApp, ui: &mut Ui) -> Option<String> {
    let image = app.ui.rslab.image.clone();
    if image.is_empty() || app.session.map().layer_by_name(&image).is_none() {
        note(ui, tl!("No image yet: get one in 1 Image."));
        return None;
    }
    Some(image)
}

fn look_step(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(image) = image_or_say(app, ui) else { return };
    ui.label(RichText::new(tl!("Band combination")).size(16.0).strong());
    rslab::band_combo_ui(app, ui, &image, "phone");
    ui.add_space(8.0);
    ui.label(RichText::new(tl!("Indices")).size(16.0).strong());
    if rslab::band_count(app, &image) < 6 {
        note(ui, tl!("Indices need the six-band image from 1 Image."));
        return;
    }
    note(ui, tl!("Each adds a layer: green is plants (NDVI), blue is water (NDWI, MNDWI), red is buildings (NDBI)."));
    ui.horizontal_wrapped(|ui| {
        for (idx, tip, expr) in rslab::INDICES.iter().filter(|i| matches!(i.0, "NDVI" | "NDWI" | "MNDWI" | "NDBI" | "SAVI" | "NDMI")) {
            let b = egui::Button::new(RichText::new(*idx).size(15.0)).min_size(Vec2::new(TALL * 1.8, TALL));
            if ui.add_enabled(!rslab::busy(app), b).on_hover_text(tl!(tip)).clicked() {
                let out = format!("{image}_{idx}");
                rslab::run_one(
                    app,
                    "Computing indices",
                    "raster.function",
                    json!({"layer": image, "function": "bandMath", "expression": expr, "name": out}),
                    &out,
                    None,
                );
            }
        }
    });
}

/// The class chosen for training (its index in the class list).
fn chosen_class(app: &RustGisApp) -> Option<&crate::rsclasses::ClassDef> {
    app.ui.rslab.class_list.get(app.ui.rslab.phone_class)
}

/// Training areas of each class so far.
fn trained(app: &RustGisApp) -> Vec<(String, usize)> {
    let Some(layer) = app.session.map().layer_by_name(TRAINING) else { return Vec::new() };
    let ds = &layer.dataset;
    let Some(k) = ds.fields.iter().position(|f| f.name == "name") else { return Vec::new() };
    let mut out: Vec<(String, usize)> = Vec::new();
    for r in 0..ds.features.len() {
        let name = ds.value(r, k).to_string();
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(e) => e.1 += 1,
            None => out.push((name, 1)),
        }
    }
    out
}

fn train_step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    if image_or_say(app, ui).is_none() {
        return;
    }
    note(
        ui,
        tl!(
            "Tap a class, move the map until the cross is on a place of that class, then Add. Add several of each class, in different places."
        ),
    );
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        for (i, c) in app.ui.rslab.class_list.iter().enumerate() {
            let on = app.ui.rslab.phone_class == i;
            let [r, g, b] = c.color;
            let dot = RichText::new("● ").color(egui::Color32::from_rgb(r, g, b)).size(16.0);
            let mut job = egui::text::LayoutJob::default();
            dot.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
            RichText::new(tl_raw!(c.name.as_str())).size(15.0).color(if on { t.accent_text } else { t.text }).append_to(
                &mut job,
                ui.style(),
                egui::FontSelection::Default,
                egui::Align::Center,
            );
            let chip = egui::Button::new(job).fill(if on { t.checked } else { t.input }).min_size(Vec2::new(TALL, TALL - 6.0));
            if ui.add(chip).clicked() {
                pick = Some(i);
            }
        }
    });
    if let Some(i) = pick {
        app.ui.rslab.phone_class = i;
    }
    let class = chosen_class(app).map(|c| c.name.clone());
    let label = match &class {
        Some(c) => crate::i18n::fmt("Add {class} Here", &[("class", tl_raw!(c.as_str()))]),
        None => tl!("Add Here").to_string(),
    };
    if big(ui, &label, true, class.is_some()) {
        add_training(app);
    }
    let counts = trained(app);
    if !counts.is_empty() {
        let text = counts.iter().map(|(n, k)| format!("{} {k}", tl_raw!(n.as_str()))).collect::<Vec<_>>().join(" · ");
        note(ui, &text);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(tl!("Undo")).min_size(Vec2::new(TALL * 2.0, TALL - 6.0))).clicked() {
                let _ = app.run("edit.undo", Value::Null);
            }
        });
        let few = counts.len() < 2 || counts.iter().any(|(_, k)| *k < 3);
        note(
            ui,
            if few {
                tl!("At least 3 areas of each of 2 classes or more: then 4 Classify.")
            } else {
                tl!("Enough to classify: 4 Classify.")
            },
        );
    }
}

/// A training square of 3 × 3 pixels where the cross is, of the class chosen.
pub fn add_training(app: &mut RustGisApp) {
    let Some(class) = chosen_class(app).map(|c| c.name.clone()) else { return };
    let map = app.session.map();
    let Some(at) = map.to_lonlat(map.camera.center) else {
        return rslab::say(app, false, tl!("The cross isn't on the Earth: move the map.").to_string());
    };
    if app.session.map().layer_by_name(TRAINING).is_none() {
        rslab::now(app, "layer.template", json!({"template": "polygons", "name": TRAINING}));
    }
    app.ui.rslab.training = TRAINING.into();
    app.ui.rslab.class_field = "name".into();
    app.ui.rslab.training_from_map = false;
    if !app.session.map().editing.settings.enabled {
        let _ = app.run("edit.enable", json!({"on": true}));
    }
    let half = 1.5 * app.ui.rslab.cell.max(1.0);
    let dlat = half / 111_320.0;
    let dlon = half / (111_320.0 * at.y.to_radians().cos().max(0.05));
    let ring = [
        [at.x - dlon, at.y - dlat],
        [at.x + dlon, at.y - dlat],
        [at.x + dlon, at.y + dlat],
        [at.x - dlon, at.y + dlat],
        [at.x - dlon, at.y - dlat],
    ];
    let geometry = json!({"type": "Polygon", "coordinates": [ring]});
    match app.run("edit.addFeature", json!({"layer": TRAINING, "geometry": geometry, "attributes": {"name": class}})) {
        Ok(_) => {}
        Err(e) => rslab::say(app, false, e),
    }
}

fn classify_step(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(image) = image_or_say(app, ui) else { return };
    let counts = trained(app);
    let ready = counts.len() >= 2;
    if !ready {
        note(ui, tl!("Add training areas of two classes or more in 3 Train first."));
    }
    ui.label(RichText::new(tl!("Classifier")).size(16.0).strong());
    ui.horizontal_wrapped(|ui| {
        for (id, label, _) in rslab::CLASSIFIERS.iter().filter(|c| matches!(c.0, "randomForest" | "maxLikelihood" | "minDistance" | "knn"))
        {
            let on = app.ui.rslab.method == *id;
            if ui.add(egui::Button::selectable(on, RichText::new(tl!(label)).size(15.0)).min_size(Vec2::new(TALL, TALL - 6.0))).clicked() {
                app.ui.rslab.method = id;
                if let Some((_, _, Some((_, d, ..)))) = rslab::CLASSIFIERS.iter().find(|c| c.0 == *id) {
                    app.ui.rslab.option = *d;
                }
            }
        }
    });
    if big(ui, tl!("Classify"), true, ready && !rslab::busy(app)) {
        app.ui.rslab.training = TRAINING.into();
        app.ui.rslab.class_field = "name".into();
        app.ui.rslab.training_from_map = false;
        rslab::run_supervised(app, &image);
    }
    let class_map = app.ui.rslab.class_map.clone();
    let classified = !class_map.is_empty() && app.session.map().layer_by_name(&class_map).is_some();
    if let Some(v) = rslab::result(app, "training").cloned() {
        rslab::training_result(ui, &v);
    }
    if classified {
        if ui.add(egui::Button::new(tl!("Class Areas")).min_size(Vec2::new(TALL * 3.0, TALL - 4.0))).clicked() {
            rslab::run_one(app, "Class areas", "raster.classAreas", json!({"layer": class_map}), "", Some("areas"));
        }
        if let Some(v) = rslab::result(app, "areas").cloned() {
            areas(ui, &v);
        }
        note(ui, tl!("Next: 5 Compare to check it against the image."));
    }
}

fn areas(ui: &mut Ui, v: &Value) {
    let rows = v["classes"].as_array().or_else(|| v["rows"].as_array());
    let Some(rows) = rows else { return };
    egui::Grid::new("rslab_phone_areas").striped(true).num_columns(2).show(ui, |ui| {
        for r in rows.iter().take(20) {
            let name = r["name"].as_str().map(str::to_string).or_else(|| r["class"].as_f64().map(|c| format!("{c}"))).unwrap_or_default();
            let ha = r["hectares"].as_f64().or_else(|| r["areaHa"].as_f64()).or_else(|| r["area_ha"].as_f64());
            let pct = r["percent"].as_f64();
            ui.label(tl_raw!(name.as_str()));
            ui.label(match (ha, pct) {
                (Some(h), Some(p)) => format!("{h:.1} ha ({p:.1}%)"),
                (Some(h), None) => format!("{h:.1} ha"),
                (None, Some(p)) => format!("{p:.1}%"),
                (None, None) => String::new(),
            });
            ui.end_row();
        }
    });
}

fn compare_step(app: &mut RustGisApp, ui: &mut Ui) {
    if image_or_say(app, ui).is_none() {
        return;
    }
    note(ui, tl!("Up to four maps that move together: the image, NDVI, MNDWI and the class map. Turn the phone sideways for more room."));
    let views = crate::mapviews::slots(app).len();
    if big(ui, tl!("Compare in Views"), true, !rslab::busy(app)) {
        rslab::compare_in_views(app);
    }
    if views >= 2 && big(ui, tl!("Back to One Map"), false, true) {
        let _ = app.run("ui.mapViews", json!({"count": 1}));
    }
}

fn save_step(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("Saved to the phone's downloads, to share or hand in."));
    if big(ui, tl!("Save the Map as a Picture"), true, true) {
        let _ = app.run("ui.exportMap", Value::Null);
    }
    let class_map = app.ui.rslab.class_map.clone();
    let classified = !class_map.is_empty() && app.session.map().layer_by_name(&class_map).is_some();
    if big(ui, tl!("Save the Class Map (GeoTIFF)"), false, classified) {
        let _ = app.run("layer.select", json!({"layer": class_map}));
        let _ = app.run("ui.exportRaster", Value::Null);
    }
    let has_training = app.session.map().layer_by_name(TRAINING).is_some();
    if big(ui, tl!("Save the Training Areas"), false, has_training) {
        let _ = app.run("layer.select", json!({"layer": TRAINING}));
        let _ = app.run("ui.exportLayer", Value::Null);
    }
    if big(ui, tl!("Save the Project"), false, true) {
        let _ = app.run("ui.save", Value::Null);
    }
}
