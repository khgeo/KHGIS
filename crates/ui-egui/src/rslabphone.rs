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
//! 4. Or **unsupervised**: K-means or ISODATA groups the pixels, then each group is named.
//! 5. **Compare**: the image, NDVI, MNDWI and the class map in views that move together.
//! 6. **Layout**: the lab's A4 map sheet of the map (title, legend, scale bar, north arrow, inset,
//!    sources and who made it), and the PDF report with the class areas.
//! 7. **Save**: the map as a picture, the layout as a PDF, the class map as a GeoTIFF, the
//!    training areas as a layer.

use egui::{RichText, Ui, Vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{self, Dataset};

/// The steps, as their chips say them.
const STEPS: [&str; 7] = ["1 Image", "2 Look", "3 Train", "4 Classify", "5 Compare", "6 Layout", "7 Save"];
/// A finger's height.
const TALL: f32 = 44.0;
/// The training layer the phone adds to (the desktop pane's too).
const TRAINING: &str = "training";

/// Whether the map's cross is wanted: training areas go where it is.
pub fn wants_cross(app: &RustGisApp) -> bool {
    app.ui.rslab.phone_step == 2
}

/// A step's label with Khmer numerals in Khmer (a catalog entry other panes share may keep 4).
fn numerals(label: &str) -> String {
    if !crate::khdata::khmer() {
        return label.to_string();
    }
    label.chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(0x17E0 + d)).unwrap_or(c)).collect()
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
                let text = RichText::new(numerals(tl!(label))).size(15.0).color(if on { t.accent_text } else { t.text });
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
            5 => layout_step(app, ui),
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
    seasons(app, ui, area.as_ref().ok().map(|a| a.bbox));
}

/// The light multi-season stack: one image a season of a year, for crops and forests that differ
/// by season.
fn seasons(app: &mut RustGisApp, ui: &mut Ui, bbox: Option<[f64; 4]>) {
    ui.add_space(10.0);
    ui.label(RichText::new(tl!("Multi-season stack")).size(16.0).strong());
    note(
        ui,
        tl!(
            "One image for each season of a year (3 images a season, 20 m), each season's red, NIR, SWIR1 and NDVI in one image: rice, other crops and forest differ by season, so they classify better."
        ),
    );
    let st = &mut app.ui.rslab;
    ui.horizontal_wrapped(|ui| {
        ui.label(tl!("Year"));
        ui.add(egui::DragValue::new(&mut st.season_year).range(2017.0..=2030.0).speed(0.05).fixed_decimals(0));
    });
    ui.horizontal_wrapped(|ui| {
        for (k, name) in ["Early dry (Dec–Feb)", "Late dry (Mar–May)", "Wet (Jun–Oct)"].iter().enumerate() {
            ui.checkbox(&mut st.seasons[k], tl!(name));
        }
    });
    let km2 = bbox.map(crate::rstools::bbox_km2);
    let fits = km2.is_some_and(|k| k <= crate::rstools::LIGHT_SEASONS_KM2);
    let any = app.ui.rslab.seasons.iter().any(|s| *s);
    if big(ui, tl!("Build Multi-season Stack"), false, fits && any && !crate::rstools::seasons_busy(app)) {
        crate::rstools::seasons_start_light(app);
    }
    match km2 {
        Some(k) if !fits => note(
            ui,
            &crate::i18n::fmt(
                "This area is {n} km²: the phone's multi-season stack takes up to 600 km² (a commune or a small district). For a larger area use the Seasons lab in GEE.",
                &[("n", &format!("{k:.0}"))],
            ),
        ),
        Some(_) => note(ui, tl!("It downloads about three times as much as one image: best on Wi-Fi.")),
        None => {}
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
    let field = field_points(app).len();
    if field > 0 && big(ui, &crate::i18n::fmt("Use the GPS Lab's {n} Field Points", &[("n", &field.to_string())]), false, true) {
        let n = train_from_field(app);
        rslab::say(app, n > 0, crate::i18n::fmt("{n} training areas from the field points.", &[("n", &n.to_string())]));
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
    if let Err(e) = add_training_at(app, &class, at.x, at.y) {
        rslab::say(app, false, e);
    }
}

/// The GPS lab's points with a land cover class (its `class` field): (class, lon, lat).
fn field_points(app: &RustGisApp) -> Vec<(String, f64, f64)> {
    let mut out = Vec::new();
    for (_, en, km) in crate::phonegps::LAYERS.iter().take(1) {
        for name in [*en, *km] {
            let Some(l) = crate::phonelabs::course_layer(app, "gps", name) else { continue };
            let ds = &l.dataset;
            let Some(k) = ds.fields.iter().position(|f| f.name == "class") else { continue };
            for r in 0..ds.features.len() {
                let class = ds.value(r, k).to_string().trim().to_string();
                if class.is_empty() {
                    continue;
                }
                let g = l.lonlat_cache().get(r).and_then(Option::as_ref).or(ds.features.geometry(r));
                if let Some(c) = g.map(|g| g.extent().center()) {
                    out.push((class, c.x, c.y));
                }
            }
        }
    }
    out
}

/// Training squares at the GPS lab's field points, each of its class: how many.
fn train_from_field(app: &mut RustGisApp) -> usize {
    let mut n = 0;
    for (class, x, y) in field_points(app) {
        if add_training_at(app, &class, x, y).is_ok() {
            n += 1;
        }
    }
    n
}

/// A training square of 3 × 3 pixels of `class` at a longitude and latitude.
fn add_training_at(app: &mut RustGisApp, class: &str, x: f64, y: f64) -> Result<(), String> {
    let at = rustgis_engine::geom::Coord::new(x, y);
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
    app.run("edit.addFeature", json!({"layer": TRAINING, "geometry": geometry, "attributes": {"name": class}})).map(|_| ())
}

/// Two chips, the one on drawn checked; true when the second is clicked.
fn two_chips(ui: &mut Ui, first: &str, second: &str, on_second: bool) -> Option<bool> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut picked = None;
    ui.horizontal(|ui| {
        for (i, label) in [first, second].into_iter().enumerate() {
            let on = on_second == (i == 1);
            let text = RichText::new(label).size(15.0).color(if on { t.accent_text } else { t.text });
            let chip = egui::Button::new(text).fill(if on { t.checked } else { t.input }).min_size(Vec2::new(TALL * 2.5, TALL - 6.0));
            if ui.add(chip).clicked() {
                picked = Some(i == 1);
            }
        }
    });
    picked
}

fn classify_step(app: &mut RustGisApp, ui: &mut Ui) {
    let Some(image) = image_or_say(app, ui) else { return };
    if let Some(u) = two_chips(ui, tl!("With Training Areas"), tl!("Unsupervised"), app.ui.rslab.phone_unsupervised) {
        app.ui.rslab.phone_unsupervised = u;
    }
    if app.ui.rslab.phone_unsupervised {
        unsupervised(app, ui, &image);
    } else {
        supervised(app, ui, &image);
    }
    let class_map = app.ui.rslab.class_map.clone();
    let classified = !class_map.is_empty() && app.session.map().layer_by_name(&class_map).is_some();
    if classified {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(tl!("Class Areas")).min_size(Vec2::new(TALL * 3.0, TALL - 4.0))).clicked() {
                rslab::run_one(app, "Class areas", "raster.classAreas", json!({"layer": class_map}), "", Some("areas"));
            }
            // Specks of one pixel or a few taken into the class around them.
            let b = egui::Button::new(tl!("Clean Up")).min_size(Vec2::new(TALL * 3.0, TALL - 4.0));
            if ui.add_enabled(!rslab::busy(app) && !class_map.ends_with("_clean"), b).clicked() {
                let out = format!("{class_map}_clean");
                let p = json!({"layer": class_map, "minPixels": 8, "majority": 3, "name": out});
                rslab::run_one(app, "Cleaning up", "raster.sieve", p, &out, Some("sieve"));
                app.ui.rslab.class_map = out;
            }
        });
        if let Some(v) = rslab::result(app, "areas").cloned() {
            areas(ui, &v);
        }
        note(ui, tl!("Next: 5 Compare to check it against the image, then 6 Layout for a map sheet."));
    }
}

fn unsupervised(app: &mut RustGisApp, ui: &mut Ui, image: &str) {
    note(ui, tl!("No training needed: the computer groups pixels that look alike; then you choose a class for each group."));
    if let Some(i) = two_chips(ui, "K-means", "ISODATA", app.ui.rslab.unsupervised == "isodata") {
        app.ui.rslab.unsupervised = if i { "isodata" } else { "kmeans" };
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!("Groups")).size(15.0));
        let st = &mut app.ui.rslab;
        ui.add(egui::Slider::new(&mut st.classes, 2.0..=20.0).integer());
    });
    if big(ui, tl!("Group the Pixels"), true, !rslab::busy(app)) {
        rslab::run_clustering(app, image);
    }
    crate::rsclasses::clusters_ui(app, ui);
}

fn supervised(app: &mut RustGisApp, ui: &mut Ui, image: &str) {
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
        rslab::run_supervised(app, image);
    }
    if app.ui.rslab.class_map_from == "supervised"
        && let Some(v) = rslab::result(app, "training").cloned()
    {
        rslab::training_result(ui, &v);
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
    change_section(app, ui);
    communes_section(app, ui);
}

/// Each commune's hectares of each class of `class_map`, in the study area's province (2008
/// census communes): (commune, [(class, ha)]) for communes with any.
fn commune_areas(app: &mut RustGisApp, class_map: &str) -> Result<Vec<(String, Vec<(String, f64)>)>, String> {
    let province = app.ui.rslab.province.clone();
    if province.is_empty() {
        return Err(tl!("Choose a province (or a district or commune in it) as the study area first.").to_string());
    }
    let km = crate::khdata::khmer();
    let r = app.run("khgis.census", json!({"level": "commune", "province": province, "lang": if km { "km" } else { "en" }}))?;
    let zones = r["layer"].as_str().ok_or("no communes")?.to_string();
    let out = tl!("Class areas by commune").to_string();
    let v = app.run(
        "gp.run",
        json!({"tool": "tabulateArea", "params": {"raster": class_map, "zones": zones, "zoneField": "COMM_NAME", "measure": "Area", "unit": "ha", "output": out}}),
    )?;
    let _ = app.run("layer.visibility", json!({"layer": zones, "visible": false}));
    let table = v["table"].as_str().unwrap_or(&out).to_string();
    let names: Vec<String> = app
        .session
        .map()
        .layer_by_name(class_map)
        .and_then(|l| l.raster.as_ref()?.data.as_ref()?.bands.first().map(|b| b.classes.clone()))
        .unwrap_or_default();
    let t = app.session.project.tables.iter().find(|t| t.dataset.name == table).ok_or("the table wasn't made")?;
    let ds = &t.dataset;
    let mut rows = Vec::new();
    for r in 0..ds.features.len() {
        let zone = ds.value(r, 0).to_string();
        let mut classes = Vec::new();
        for (k, f) in ds.fields.iter().enumerate().skip(1) {
            let ha = ds.value(r, k).as_f64().unwrap_or(0.0);
            if ha <= 0.0 {
                continue;
            }
            let code = f.name.trim_start_matches("class_");
            let name = code
                .parse::<usize>()
                .ok()
                .and_then(|c| names.get(c))
                .filter(|n| !n.is_empty())
                .cloned()
                .unwrap_or_else(|| code.to_string());
            classes.push((name, ha));
        }
        if !classes.is_empty() {
            classes.sort_by(|a, b| b.1.total_cmp(&a.1));
            rows.push((zone, classes));
        }
    }
    Ok(rows)
}

/// Class areas by commune: each commune's hectares of each class, for the report.
fn communes_section(app: &mut RustGisApp, ui: &mut Ui) {
    let class_map = app.ui.rslab.class_map.clone();
    if class_map.is_empty() || app.session.map().layer_by_name(&class_map).is_none() {
        return;
    }
    ui.add_space(8.0);
    ui.label(RichText::new(tl!("Class areas by commune")).size(16.0).strong());
    note(ui, tl!("Each commune's hectares of each class: the table officials and reports ask for."));
    if big(ui, tl!("Measure by Commune"), false, !rslab::busy(app)) {
        match commune_areas(app, &class_map) {
            Ok(rows) => app.ui.rslab.phone_communes = rows,
            Err(e) => rslab::say(app, false, e),
        }
    }
    let rows = app.ui.rslab.phone_communes.clone();
    if rows.is_empty() {
        return;
    }
    egui::Grid::new("rs_communes").striped(true).num_columns(2).show(ui, |ui| {
        for (zone, classes) in rows.iter().take(30) {
            ui.label(RichText::new(zone).size(13.0).strong());
            let text = classes.iter().take(4).map(|(c, ha)| format!("{c} {ha:.0} ha")).collect::<Vec<_>>().join(", ");
            ui.label(RichText::new(text).size(12.0));
            ui.end_row();
        }
    });
    if crate::phonereport::button(ui) {
        let figures: Vec<(String, String)> = rows
            .iter()
            .take(40)
            .map(|(z, c)| (z.clone(), c.iter().take(5).map(|(n, ha)| format!("{n} {ha:.0} ha")).collect::<Vec<_>>().join(", ")))
            .collect();
        let item =
            crate::phonereport::Item { lab: "RS".into(), title: tl!("Class areas by commune").to_string(), figures, ..Default::default() };
        match crate::phonereport::add(app, item) {
            Ok(l) => rslab::say(app, true, l),
            Err(e) => rslab::say(app, false, e),
        }
    }
}

/// The class maps on the map (rasters drawn as a class map), for the change between two dates.
fn class_maps(app: &RustGisApp) -> Vec<String> {
    use rustgis_engine::map::raster::RasterRenderer as R;
    app.session
        .map()
        .layers
        .iter()
        .filter(|l| l.raster.as_ref().is_some_and(|r| matches!(r.style.renderer, R::UniqueValues { .. })))
        .map(|l| l.name.clone())
        .collect()
}

/// Land cover change: two class maps (of two years) crossed, what became what, in hectares.
fn change_section(app: &mut RustGisApp, ui: &mut Ui) {
    let maps = class_maps(app);
    ui.add_space(8.0);
    ui.label(RichText::new(tl!("Change between two dates")).size(16.0).strong());
    if maps.len() < 2 {
        note(
            ui,
            tl!("Classify two images of different years (or bring a land cover map from GEE): their change shows here, what became what."),
        );
        return;
    }
    let st = &mut app.ui.rslab;
    for (label, pick) in [(tl!("Before"), &mut st.phone_before), (tl!("After"), &mut st.phone_after)] {
        if !maps.contains(pick) {
            pick.clear();
        }
        ui.label(RichText::new(label).size(14.0));
        ui.horizontal_wrapped(|ui| {
            for m in &maps {
                if ui.add(egui::Button::new(m.as_str()).selected(pick == m)).clicked() {
                    *pick = m.clone();
                }
            }
        });
    }
    let (before, after) = (st.phone_before.clone(), st.phone_after.clone());
    let ready = !before.is_empty() && !after.is_empty() && before != after;
    if big(ui, tl!("Find the Change"), true, ready && !rslab::busy(app)) {
        let out = rslab::fresh(app, "change");
        rslab::run_one(
            app,
            "Land-cover change",
            "raster.crossTab",
            json!({"from": before, "to": after, "name": out}),
            &out,
            Some("crossTab"),
        );
    }
    let Some(c) = app.ui.rslab.results.iter().find(|r| r.0 == "crossTab").map(|r| r.1.clone()) else { return };
    let rows = change_rows(&c);
    note(ui, &crate::i18n::fmt("Changed area: {ha} ha", &[("ha", &format!("{:.1}", c["changedHectares"].as_f64().unwrap_or(0.0)))]));
    egui::Grid::new("rs_change").striped(true).num_columns(2).show(ui, |ui| {
        for (t, ha) in rows.iter().take(8) {
            ui.label(RichText::new(t).size(13.0));
            ui.label(RichText::new(format!("{ha:.1} ha")).size(13.0).strong());
            ui.end_row();
        }
    });
    if crate::phonereport::button(ui) {
        let added = crate::phonereport::picture(app).and_then(|(picture, size)| {
            let item = crate::phonereport::Item {
                lab: "RS".into(),
                title: crate::i18n::fmt("Land cover change: {a} to {b}", &[("a", &before), ("b", &after)]),
                picture: Some(picture),
                size,
                figures: std::iter::once((
                    tl!("Changed area").to_string(),
                    format!("{:.1} ha", c["changedHectares"].as_f64().unwrap_or(0.0)),
                ))
                .chain(rows.iter().take(10).map(|(t, ha)| (t.clone(), format!("{ha:.1} ha"))))
                .collect(),
                chart: Some(crate::phonereport::Chart {
                    title: tl!("Largest changes (ha)").to_string(),
                    labels: rows.iter().take(6).map(|r| r.0.clone()).collect(),
                    values: rows.iter().take(6).map(|r| (r.1 * 10.0).round() / 10.0).collect(),
                    unit: "ha".into(),
                }),
                ..Default::default()
            };
            crate::phonereport::add(app, item)
        });
        match added {
            Ok(l) => rslab::say(app, true, l),
            Err(e) => rslab::say(app, false, e),
        }
    }
}

/// A cross-tabulation's changes, largest first: (from → to, hectares).
fn change_rows(c: &Value) -> Vec<(String, f64)> {
    let mut rows: Vec<(String, f64)> = c["matrix"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["fromClass"] != r["toClass"])
        .filter_map(|r| Some((format!("{} → {}", r["fromClass"].as_str()?, r["toClass"].as_str()?), r["hectares"].as_f64()?)))
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    rows
}

/// The lab's A4 map layout of the map, titled and credited as the Layout step says; it opens in
/// place of the map.
/// A long title ("Land cover map of Spueu commune, Chamkar Leu district, Kampong Cham, 2026")
/// split at its first comma into a title and a subtitle, so the title stays on a line or two
/// over the map instead of running down into it.
pub(crate) fn split_title(t: &str) -> (String, Option<String>) {
    let t = t.trim();
    match t.split_once(',') {
        Some((head, rest)) if t.chars().count() > 38 && !rest.trim().is_empty() => (head.trim().to_string(), Some(rest.trim().to_string())),
        _ => (t.to_string(), None),
    }
}

/// The lab's map layout: the one Map Layout page's, with the title and credit typed on the
/// desktop's RS Lab when the page has none of its own.
pub fn make_layout(app: &mut RustGisApp) {
    let c = &mut app.ui.phone.carto;
    if !app.ui.rslab.title.trim().is_empty() && (c.title.trim().is_empty() || c.title == c.suggested) {
        c.title = app.ui.rslab.title.trim().to_string();
    }
    if c.author.trim().is_empty() {
        c.author = app.ui.rslab.phone_author.trim().to_string();
    }
    crate::phonelabs::make_layout_in(app, crate::phonelabs::LayoutLab::Rs);
}

/// The open layout's name, if one is open.
fn open_layout(app: &RustGisApp) -> Option<String> {
    app.session.active_layout.and_then(|i| app.session.project.layouts.get(i)).map(|l| l.name.clone())
}

fn layout_step(app: &mut RustGisApp, ui: &mut Ui) {
    crate::phonelabs::layout(app, ui, crate::phonelabs::LayoutLab::Rs);
    let class_map = app.ui.rslab.class_map.clone();
    let classified = !class_map.is_empty() && app.session.map().layer_by_name(&class_map).is_some();
    if classified && big(ui, tl!("＋ Add Class Areas to Report"), false, true) {
        match class_areas_item(app, &class_map) {
            Ok(item) => match crate::phonereport::add(app, item) {
                Ok(line) => rslab::say(app, true, line),
                Err(e) => rslab::say(app, false, e),
            },
            Err(e) => rslab::say(app, false, e),
        }
    }
    ui.add_space(6.0);
    if big(ui, tl!("PDF Report"), false, classified) {
        crate::rstools::report(app);
    }
    note(ui, tl!("An A4 report: the map, legend, class areas (table and chart), accuracy and change, saved as PDF"));
}

fn save_step(app: &mut RustGisApp, ui: &mut Ui) {
    note(ui, tl!("Saved to the phone's downloads, to share or hand in."));
    if let Some(name) = open_layout(app) {
        note(ui, &crate::i18n::fmt("The map layout {name} is open.", &[("name", &name)]));
        if big(ui, tl!("Save the Layout as PDF"), true, true) {
            let _ = app.run("ui.exportLayout", json!({"format": "pdf"}));
        }
        if big(ui, tl!("Save the Layout as a Picture"), false, true) {
            let _ = app.run("ui.exportLayout", json!({"format": "png"}));
        }
    }
    if big(ui, tl!("Save the Map as a Picture"), open_layout(app).is_none(), true) {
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
    crate::phonelabs::qgis_buttons(app, ui, |app| &mut app.ui.rslab.log);
}

/// The class map's areas (a chart and figures) and its accuracy, with the map, as a report item.
fn class_areas_item(app: &mut RustGisApp, class_map: &str) -> Result<crate::phonereport::Item, String> {
    let v = app.run("raster.classAreas", json!({"layer": class_map}))?;
    let rows: Vec<Value> = v["classes"].as_array().cloned().unwrap_or_default();
    let total: f64 = rows.iter().filter_map(|c| c["hectares"].as_f64()).sum();
    let mut figures = Vec::new();
    let (mut labels, mut values) = (Vec::new(), Vec::new());
    for c in &rows {
        let name = c["class"].as_str().unwrap_or_default().to_string();
        let ha = c["hectares"].as_f64().unwrap_or(0.0);
        let pct = if total > 0.0 { ha / total * 100.0 } else { 0.0 };
        figures.push((name.clone(), format!("{ha:.1} ha ({pct:.1}%)")));
        labels.push(name);
        values.push((ha * 10.0).round() / 10.0);
    }
    if let Some(a) = app.ui.rslab.results.iter().find(|r| r.0 == "accuracy").map(|r| r.1.clone()) {
        figures.push((tl!("Overall accuracy").to_string(), format!("{:.1}%", a["overall"].as_f64().unwrap_or(0.0) * 100.0)));
        figures.push((tl!("Kappa").to_string(), format!("{:.3}", a["kappa"].as_f64().unwrap_or(0.0))));
    }
    let (picture, size) = crate::phonereport::picture(app)?;
    let place = rslab::area(app).map(|a| a.place).unwrap_or_default();
    let title = if place.is_empty() {
        tl!("Land cover classes").to_string()
    } else {
        crate::i18n::fmt("Land cover of {place}", &[("place", &place)])
    };
    Ok(crate::phonereport::Item {
        lab: "RS".into(),
        title,
        picture: Some(picture),
        size,
        figures,
        chart: Some(crate::phonereport::Chart { title: tl!("Area of each class (ha)").to_string(), labels, values, unit: "ha".into() }),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_listed_largest_first_without_the_unchanged() {
        let c = json!({"matrix": [
            {"fromClass": "Forest", "toClass": "Forest", "hectares": 900.0},
            {"fromClass": "Forest", "toClass": "Cropland", "hectares": 40.0},
            {"fromClass": "Cropland", "toClass": "Built-up", "hectares": 75.5},
        ]});
        let rows = change_rows(&c);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], ("Cropland → Built-up".to_string(), 75.5));
    }

    #[test]
    fn long_titles_split_into_title_and_subtitle() {
        let (t, s) = split_title("Satellite image map of Spueu commune, Chamkar Leu district, Kampong Cham, 2026");
        assert_eq!(t, "Satellite image map of Spueu commune");
        assert_eq!(s.as_deref(), Some("Chamkar Leu district, Kampong Cham, 2026"));
        assert_eq!(split_title("Land cover, 2026"), ("Land cover, 2026".to_string(), None));
    }
}
