//! LEE RS Lab's spectral signature library (`raster.signatureLibrary`, `raster.classifyLibrary`):
//! a card in the Classify step that classifies an image with no training data. The signatures
//! are listed under their Level 1 classes with their colours and charted (their spectrum, or an
//! index or radar band through the year); the user ticks the classes to look for, what to compare
//! (optical bands, radar, indices, temporal metrics, other values) and how, the level of the
//! map, and whether to add a confidence layer or refine with a random forest. Signatures are
//! added from the training polygons, from the points of the spectral profile, or from a CSV file,
//! and the library is saved as CSV to share.

use egui::{Color32, Ui, vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{action, fresh, keep_step, now, result, say, section, start_chain};

/// The card's choices.
pub struct LibState {
    /// The library as last read.
    pub list: Option<Value>,
    /// The signatures left out.
    pub off: Vec<String>,
    /// "auto" (spectral angle for optical bands alone, else standardized distance), "sam" or
    /// "minDistance".
    pub method: &'static str,
    pub max_angle: f64,
    pub max_distance: f64,
    /// The name and Level 1 class a signature from the profile's points is saved under.
    pub point_name: String,
    pub point_group: String,
    /// What is compared: bands, radar, indices, metrics, other; set from the image's default.
    pub kinds: Vec<&'static str>,
    /// The indices compared; empty for the library's defaults.
    pub indices: Vec<String>,
    /// The image's features (`raster.signatureLibrary` "features"), for the image named.
    pub image: Option<(String, Value)>,
    /// The chart: "spectrum" (reflectance by band) or "year" (a measure by month or season).
    pub chart: &'static str,
    pub measure: String,
    /// "2", "1" or "both".
    pub level: &'static str,
    pub confidence: bool,
    pub refine: bool,
}

impl Default for LibState {
    fn default() -> Self {
        LibState {
            list: None,
            off: vec!["Cloud".into(), "Sand".into()],
            method: "auto",
            max_angle: 0.0,
            max_distance: 0.0,
            point_name: String::new(),
            point_group: String::new(),
            kinds: Vec::new(),
            indices: Vec::new(),
            image: None,
            chart: "spectrum",
            measure: "ndvi".into(),
            level: "2",
            confidence: true,
            refine: false,
        }
    }
}

const KINDS: [(&str, &str, &str); 5] = [
    ("bands", "Optical bands", "Reflectance in each band (and each period of a time series)"),
    ("radar", "Radar", "Backscatter in dB: C-band VV, VH (Sentinel-1), L-band HH, HV (ALOS-2 PALSAR, NISAR)"),
    ("indices", "Indices", "The indices ticked below, of each period"),
    (
        "metrics",
        "Temporal metrics",
        "Each index's and radar band's maximum, minimum, mean, amplitude, standard deviation and 20th and 80th percentiles through the year",
    ),
    ("other", "Other", "Elevation, slope, land surface temperature, Satellite Embedding axes"),
];

fn colour(hex: &str) -> Color32 {
    crate::rsclasses::parse_hex(hex).map_or(Color32::GRAY, |c| Color32::from_rgb(c[0], c[1], c[2]))
}

/// Runs a library action and keeps the library it answers with.
fn library(app: &mut RustGisApp, p: Value) {
    if let Some(v) = now(app, "raster.signatureLibrary", p) {
        if let Some(m) = v["message"].as_str() {
            say(app, true, m.to_string());
        }
        app.ui.rslab.speclib.list = Some(v);
    }
}

/// A signature as listed: name, colour, Level 1 class, source, starter.
struct Row {
    name: String,
    color: String,
    group: String,
    source: String,
    starter: bool,
}

fn signatures(v: &Value) -> Vec<Row> {
    v["signatures"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Row {
            name: s["name"].as_str().unwrap_or("").to_string(),
            color: s["color"].as_str().unwrap_or("#888888").to_string(),
            group: s["group"].as_str().unwrap_or("").to_string(),
            source: s["source"].as_str().unwrap_or("").to_string(),
            starter: s["starter"].as_bool().unwrap_or(false),
        })
        .collect()
}

/// The card: step `n` of the Classify tab.
pub fn library_section(app: &mut RustGisApp, ui: &mut Ui, n: usize, image: &str, classified: bool) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let done = classified && app.ui.rslab.class_map_from == "library";
    section(ui, &t, n, "Spectral library (no training)", false, done, |ui| {
        ui.label(
            egui::RichText::new(tl!(
                "A spectral signature is how a surface (water, forest, rice, soil…) looks in each band, to radar and through the year. Tick the classes to look for: each pixel takes the one it is most like."
            ))
            .weak(),
        );
        if app.ui.rslab.speclib.list.is_none() {
            library(app, json!({}));
        }
        let Some(v) = app.ui.rslab.speclib.list.clone() else { return };
        let sigs = signatures(&v);
        list_ui(app, ui, &v, &sigs, &t);
        add_ui(app, ui, image, &v);
        ui.add_space(4.0);
        classify_ui(app, ui, image, &v, &sigs, &t);
    });
}

fn list_ui(app: &mut RustGisApp, ui: &mut Ui, v: &Value, sigs: &[Row], t: &crate::theme::Tokens) {
    let mut delete: Option<String> = None;
    // Level 1 classes in the library's order, then the others signatures name.
    let mut groups: Vec<String> =
        v["level1"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str().map(str::to_string)).collect();
    for s in sigs {
        if !groups.iter().any(|g| g.eq_ignore_ascii_case(&s.group)) {
            groups.push(s.group.clone());
        }
    }
    egui::ScrollArea::vertical().id_salt("speclib_list").max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
        for g in &groups {
            let members: Vec<&Row> = sigs.iter().filter(|s| s.group.eq_ignore_ascii_case(g)).collect();
            if members.is_empty() {
                continue;
            }
            // The Level 1 class: ticks or clears all of its signatures.
            let st = &mut app.ui.rslab.speclib;
            let on_count = members.iter().filter(|s| !st.off.contains(&s.name)).count();
            let mut all = on_count == members.len();
            let label = egui::RichText::new(format!("{} ({on_count}/{})", tl!(g.as_str()), members.len())).strong().size(12.0);
            if ui.checkbox(&mut all, label).on_hover_text(tl!("Level 1 class: tick or clear all of its signatures")).changed() {
                for s in &members {
                    st.off.retain(|o| *o != s.name);
                    if !all {
                        st.off.push(s.name.clone());
                    }
                }
            }
            for s in members {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    let st = &mut app.ui.rslab.speclib;
                    let mut on = !st.off.contains(&s.name);
                    if ui.checkbox(&mut on, "").on_hover_text(tl!("Look for this class")).changed() {
                        if on {
                            st.off.retain(|o| *o != s.name);
                        } else {
                            st.off.push(s.name.clone());
                        }
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 3.0, colour(&s.color));
                    ui.label(s.name.as_str());
                    let src = if s.starter { tl!("Starter (typical values)").to_string() } else { s.source.clone() };
                    ui.add(egui::Label::new(egui::RichText::new(src).small().color(t.text_dim)).truncate());
                    if !s.starter && ui.small_button("×").on_hover_text(tl!("Delete this signature")).clicked() {
                        delete = Some(s.name.clone());
                    }
                });
            }
        }
    });
    if let Some(name) = delete {
        library(app, json!({"action": "delete", "name": name}));
    }
    chart_ui(app, ui, v, t);
}

/// The signatures ticked, charted: their reflectance by band, or an index or radar band through
/// the year (months, else RS Lab's seasons).
fn chart_ui(app: &mut RustGisApp, ui: &mut Ui, v: &Value, t: &crate::theme::Tokens) {
    let mut choices: Vec<(String, String)> = v["indices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| Some((i["key"].as_str()?.to_string(), i["label"].as_str()?.to_string())))
        .collect();
    choices.insert(0, ("vh".into(), "VH (C-band)".into()));
    choices.insert(1, ("vv".into(), "VV (C-band)".into()));
    {
        let st = &mut app.ui.rslab.speclib;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut st.chart, "spectrum", tl!("Spectrum"));
            ui.radio_value(&mut st.chart, "year", tl!("Through the year"));
            if st.chart == "year" {
                let current = choices.iter().find(|c| c.0 == st.measure).map_or("NDVI", |c| c.1.as_str()).to_string();
                egui::ComboBox::from_id_salt("speclib_measure").selected_text(current).width(110.0).show_ui(ui, |ui| {
                    for (k, label) in &choices {
                        ui.selectable_value(&mut st.measure, k.clone(), label.as_str());
                    }
                });
            }
        });
    }
    let st = &app.ui.rslab.speclib;
    let shown: Vec<&Value> = v["signatures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| !st.off.iter().any(|o| Some(o.as_str()) == s["name"].as_str()))
        .collect();
    let (keys, labels): (Vec<String>, Vec<String>) = if st.chart == "year" {
        let months: Vec<String> = (1..=12).map(|m| format!("m{m:02}:{}", st.measure)).collect();
        let has = |ks: &[String]| shown.iter().any(|s| ks.iter().all(|k| s["features"][k.as_str()].is_number()));
        if has(&months) {
            let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            (months, names.iter().map(|n| tl!(n).to_string()).collect())
        } else {
            let seasons: Vec<String> = ["dry1", "dry2", "wet"].iter().map(|p| format!("{p}:{}", st.measure)).collect();
            (seasons, vec![tl!("Dec–Feb").to_string(), tl!("Mar–May").to_string(), tl!("Jun–Oct").to_string()])
        }
    } else {
        let bands = ["coastal", "blue", "green", "red", "rededge1", "rededge2", "rededge3", "nir", "swir1", "swir2"];
        let ks: Vec<String> =
            bands.iter().filter(|b| shown.iter().any(|s| s["features"][**b].is_number())).map(|b| b.to_string()).collect();
        let ls = ks.iter().map(|k| v["labels"][k.as_str()].as_str().unwrap_or(k).to_string()).collect();
        (ks, ls)
    };
    // A line for each signature with every point.
    let series: Vec<(String, Color32, Vec<f64>)> = shown
        .iter()
        .filter(|s| keys.iter().all(|k| s["features"][k.as_str()].is_number()))
        .map(|s| {
            let vals = keys.iter().map(|k| s["features"][k.as_str()].as_f64().unwrap_or(0.0)).collect();
            (s["name"].as_str().unwrap_or("").to_string(), colour(s["color"].as_str().unwrap_or("")), vals)
        })
        .collect();
    if keys.len() >= 3 && !series.is_empty() {
        crate::rsclasses::spectra_chart(ui, &labels, &series, t);
    } else {
        ui.label(egui::RichText::new(tl!("No ticked signature has these values.")).small().weak());
    }
}

/// A Level 1 class picker: the library's, or any typed.
fn group_pick(ui: &mut Ui, id: &str, value: &mut String, v: &Value) {
    let groups: Vec<&str> = v["level1"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str()).collect();
    ui.horizontal(|ui| {
        ui.label(tl!("Level 1"));
        ui.add(egui::TextEdit::singleline(value).hint_text(tl!("from the name")).desired_width(110.0));
        egui::ComboBox::from_id_salt(id).selected_text("").width(24.0).show_ui(ui, |ui| {
            for g in groups {
                if ui.selectable_label(value == g, tl!(g)).clicked() {
                    *value = g.to_string();
                }
            }
        });
    });
}

fn add_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str, v: &Value) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Add signatures from your image")).strong())
        .id_salt("speclib_add")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(tl!(
                    "The starters are typical values. Signatures from your own image fit it far better (and keep how much each class varies), and are kept for the next image."
                ))
                .weak(),
            );
            // From the training polygons of the supervised steps.
            let (training, field) = (app.ui.rslab.training.clone(), app.ui.rslab.class_field.clone());
            let ready = !image.is_empty() && !training.is_empty() && !field.is_empty();
            if ui
                .add_enabled(ready, egui::Button::new(tl!("Save training classes")))
                .on_hover_text(tl!(
                    "Each class of the training polygons (Supervised: training data) is saved with its mean and spread in every feature; its Level 1 class is read from its name"
                ))
                .clicked()
            {
                library(app, json!({"action": "save", "layer": image, "training": training, "classField": field}));
            }
            // From the spectral profile's points (Identify on a pixel, or the Spectral Analysis section).
            let sp = &app.workflow.spectral;
            let points: Vec<[f64; 2]> = if sp.layer == image { sp.samples.iter().map(|s| [s.lon, s.lat]).collect() } else { Vec::new() };
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.ui.rslab.speclib.point_name).hint_text(tl!("Class name")).desired_width(120.0));
                let can = !points.is_empty() && !app.ui.rslab.speclib.point_name.trim().is_empty();
                let tip = crate::i18n::fmt(
                    "The mean of the {n} points of the spectral profile on this image (Identify a pixel to add one)",
                    &[("n", &points.len().to_string())],
                );
                if ui.add_enabled(can, egui::Button::new(tl!("Save profile points"))).on_hover_text(tip).clicked() {
                    let st = &app.ui.rslab.speclib;
                    let mut p = json!({"action": "save", "layer": image, "points": points, "name": st.point_name.trim()});
                    if !st.point_group.trim().is_empty() {
                        p["group"] = json!(st.point_group.trim());
                    }
                    library(app, p);
                    app.ui.rslab.speclib.point_name.clear();
                }
            });
            group_pick(ui, "speclib_point_group", &mut app.ui.rslab.speclib.point_group, v);
            ui.horizontal(|ui| {
                if ui.button(tl!("Export CSV…")).on_hover_text(tl!("Save every signature as a CSV file, to keep or share")).clicked()
                    && let Some(v) = now(app, "raster.signatureLibrary", json!({"action": "export"}))
                {
                    crate::rsclasses::save_text(app, "signatures.csv", v["csv"].as_str().unwrap_or("").to_string());
                }
                #[cfg(not(target_arch = "wasm32"))]
                if ui
                    .button(tl!("Import CSV…"))
                    .on_hover_text(tl!(
                        "A CSV with a name column, an optional group (Level 1) column, and a column a feature (Blue, Red, NIR, SWIR1, VV, VH, wet_NDVI, m03:ndvi, …)"
                    ))
                    .clicked()
                    && let Some(path) = crate::dialogs::pick_open(&["csv", "txt"], "CSV")
                {
                    match std::fs::read_to_string(&path) {
                        Ok(text) => library(app, json!({"action": "import", "csv": text})),
                        Err(e) => say(app, false, e.to_string()),
                    }
                }
                if ui.button(tl!("Reset")).on_hover_text(tl!("Delete every saved signature: only the starters stay")).clicked() {
                    library(app, json!({"action": "reset"}));
                }
            });
            if let Some(k) = v["kept"].as_str() {
                ui.label(egui::RichText::new(crate::i18n::fmt("Kept: {where}", &[("where", k)])).small().weak());
            }
        });
}

fn classify_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str, v: &Value, sigs: &[Row], t: &crate::theme::Tokens) {
    // What the image gives, read again when the image changes.
    if !image.is_empty() && app.ui.rslab.speclib.image.as_ref().is_none_or(|(n, _)| n != image) {
        let f = app.run("raster.signatureLibrary", json!({"action": "features", "layer": image})).unwrap_or(Value::Null);
        let st = &mut app.ui.rslab.speclib;
        st.kinds = f["default"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(kind_word).collect();
        st.image = Some((image.to_string(), f));
    }
    if let Some((_, f)) = app.ui.rslab.speclib.image.as_ref().filter(|(_, f)| f.is_object()) {
        let periods: Vec<&str> = f["periods"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let when = if periods.is_empty() {
            tl!("one date").to_string()
        } else {
            crate::i18n::fmt(
                "{n} periods ({list})",
                &[("n", &periods.len().to_string()), ("list", &periods.iter().take(6).copied().collect::<Vec<_>>().join(", "))],
            )
        };
        let line = crate::i18n::fmt(
            "This image: {when} · {b} optical, {r} radar, {i} index, {m} metric and {o} other features",
            &[
                ("when", &when),
                ("b", &f["bands"].to_string()),
                ("r", &f["radar"].to_string()),
                ("i", &f["indices"].to_string()),
                ("m", &f["metrics"].to_string()),
                ("o", &f["other"].to_string()),
            ],
        );
        let unread: Vec<&str> = f["unread"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut tip = tl!("Bands are read by name: Blue, Red, B04, VV dB; dry1_Red, NDVI_2025-03, VH_Mar for a time series").to_string();
        if !unread.is_empty() {
            tip.push_str(&format!("\n{}: {}", tl!("Not recognised"), unread.join(", ")));
        }
        ui.label(egui::RichText::new(line).small().color(t.text_dim)).on_hover_text(tip);
    }
    {
        let st = &mut app.ui.rslab.speclib;
        ui.horizontal_wrapped(|ui| {
            ui.label(tl!("Compare"));
            for (word, label, tip) in KINDS {
                let mut on = st.kinds.contains(&word);
                if ui.checkbox(&mut on, tl!(label)).on_hover_text(tl!(tip)).changed() {
                    if on {
                        st.kinds.push(word);
                    } else {
                        st.kinds.retain(|k| *k != word);
                    }
                }
            }
        });
    }
    indices_ui(app, ui, v);
    {
        let st = &mut app.ui.rslab.speclib;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut st.method, "auto", tl!("Automatic"))
                .on_hover_text(tl!("Spectral angle for optical bands alone, standardized distance when radar, indices or metrics are compared"));
            ui.radio_value(&mut st.method, "sam", tl!("Spectral angle (SAM)"))
                .on_hover_text(tl!("Compares the shape of the spectra: shade and brightness don't matter. Best to start with."));
            ui.radio_value(&mut st.method, "minDistance", tl!("Standardized distance")).on_hover_text(tl!(
                "Each feature's difference counted in its spread within a class (from the training pixels, else typical): reflectance, dB and indices weigh alike"
            ));
        });
        if st.method == "sam" {
            ui.horizontal(|ui| {
                ui.label(tl!("Leave unclassified beyond"));
                ui.add(egui::DragValue::new(&mut st.max_angle).range(0.0..=45.0).speed(0.2).suffix("°").fixed_decimals(0));
                ui.label(egui::RichText::new(tl!("(0: classify every pixel)")).small().weak());
            });
        } else if st.method == "minDistance" {
            ui.horizontal(|ui| {
                ui.label(tl!("Leave unclassified beyond"));
                ui.add(egui::DragValue::new(&mut st.max_distance).range(0.0..=10.0).speed(0.05).suffix(" σ").fixed_decimals(1));
                ui.label(egui::RichText::new(tl!("(0: classify every pixel; 3 is usual)")).small().weak());
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tl!("Map"));
            ui.radio_value(&mut st.level, "2", tl!("Level 2")).on_hover_text(tl!("Each signature a class"));
            ui.radio_value(&mut st.level, "1", tl!("Level 1"))
                .on_hover_text(tl!("The signatures' Level 1 classes: Forest, Agriculture, Water…"));
            ui.radio_value(&mut st.level, "both", tl!("Both"));
        });
        ui.checkbox(&mut st.confidence, tl!("Confidence layer"))
            .on_hover_text(tl!("How much nearer the best class was than the next (0–100): low values show where to check or add training"));
        ui.checkbox(&mut st.refine, tl!("Refine with a random forest")).on_hover_text(tl!(
            "The most certain pixels of each class train a random forest on every feature compared, which classifies the image again: usually more accurate"
        ));
    }
    let chosen: Vec<String> = sigs.iter().map(|s| s.name.clone()).filter(|n| !app.ui.rslab.speclib.off.contains(n)).collect();
    let can = !image.is_empty() && chosen.len() >= 2 && !app.ui.rslab.speclib.kinds.is_empty();
    if action(ui, t, "Classify with library", false, can).clicked() {
        let st = &app.ui.rslab.speclib;
        let out = fresh(app, &format!("{image}_library"));
        let mut p =
            json!({"layer": image, "classes": chosen, "features": st.kinds, "name": out, "confidence": st.confidence, "refine": st.refine});
        p["level"] = if st.level == "both" { json!("both") } else { json!(st.level.parse::<u64>().unwrap_or(2)) };
        if !st.indices.is_empty() {
            p["indices"] = json!(st.indices);
        }
        if st.method != "auto" {
            p["method"] = json!(st.method);
        }
        if st.method == "sam" && st.max_angle > 0.0 {
            p["maxAngle"] = json!(st.max_angle);
        }
        if st.method == "minDistance" && st.max_distance > 0.0 {
            p["maxDistance"] = json!(st.max_distance);
        }
        app.ui.rslab.class_map = out.clone();
        app.ui.rslab.class_map_from = "library".into();
        let steps = vec![keep_step("raster.classifyLibrary", p, "library")];
        let done = crate::i18n::fmt("{name} is ready.", &[("name", &out)]);
        start_chain(app, tl!("Classifying").to_string(), steps, done);
    }
    if !can && !image.is_empty() {
        ui.label(egui::RichText::new(tl!("Tick two classes or more, and what to compare.")).small().weak());
    }
    if let Some(v) = result(app, "library").cloned() {
        library_result(ui, &v, t);
    }
}

/// The indices compared, the library's defaults ticked to begin with.
fn indices_ui(app: &mut RustGisApp, ui: &mut Ui, v: &Value) {
    let all: Vec<(String, String, bool, bool)> = v["indices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            Some((i["key"].as_str()?.to_string(), i["label"].as_str()?.to_string(), i["default"].as_bool()?, i["radar"].as_bool()?))
        })
        .collect();
    let st = &mut app.ui.rslab.speclib;
    if st.indices.is_empty() {
        st.indices = all.iter().filter(|i| i.2).map(|i| i.0.clone()).collect();
    }
    let title = crate::i18n::fmt("Indices ({n} ticked)", &[("n", &st.indices.len().to_string())]);
    egui::CollapsingHeader::new(title).id_salt("speclib_indices").default_open(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.small_button(tl!("Defaults")).clicked() {
                st.indices = all.iter().filter(|i| i.2).map(|i| i.0.clone()).collect();
            }
            if ui.small_button(tl!("All")).clicked() {
                st.indices = all.iter().map(|i| i.0.clone()).collect();
            }
        });
        for radar in [false, true] {
            ui.label(egui::RichText::new(if radar { tl!("Radar") } else { tl!("Optical") }).small().strong());
            egui::Grid::new(("speclib_index_grid", radar)).num_columns(4).show(ui, |ui| {
                for (k, (key, label, _, _)) in all.iter().filter(|i| i.3 == radar).enumerate() {
                    let mut on = st.indices.contains(key);
                    if ui.checkbox(&mut on, label.as_str()).changed() {
                        st.indices.retain(|x| x != key);
                        if on {
                            st.indices.push(key.clone());
                        }
                    }
                    if k % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        }
    });
}

/// Each class's share of the image (and of its Level 1 classes), and what was compared.
fn library_result(ui: &mut Ui, v: &Value, t: &crate::theme::Tokens) {
    let feats: Vec<&str> = v["features"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let method = if v["method"] == "sam" { tl!("spectral angle") } else { tl!("standardized distance") };
    let mut note = crate::i18n::fmt("{n} features compared by {method}", &[("n", &feats.len().to_string()), ("method", method)]);
    if v["scale"].as_f64().is_some_and(|s| s < 1.0) {
        note.push_str(&format!(" · {}", tl!("read as reflectance × 10,000")));
    }
    if let Some(a) = v["trainingAccuracy"].as_f64() {
        note.push_str(&format!(
            " · {}",
            crate::i18n::fmt("refined by a random forest ({p}% on its training pixels)", &[("p", &format!("{:.0}", a * 100.0))])
        ));
    }
    ui.label(egui::RichText::new(note).small().color(t.text_dim)).on_hover_text(feats.join(", "));
    let bars = |ui: &mut Ui, list: &Value| {
        for c in list.as_array().into_iter().flatten() {
            let (name, col, pct) =
                (c["class"].as_str().unwrap_or(""), colour(c["color"].as_str().unwrap_or("")), c["percent"].as_f64().unwrap_or(0.0));
            ui.horizontal(|ui| {
                ui.add_sized([120.0, 14.0], egui::Label::new(egui::RichText::new(name).small()).truncate());
                let room = (ui.available_width() - 60.0).clamp(60.0, 200.0);
                let (r, _) = ui.allocate_exact_size(vec2(room, 11.0), egui::Sense::hover());
                ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2((room * pct as f32 / 100.0).max(1.0), 11.0)), 2.0, col);
                ui.label(egui::RichText::new(format!("{pct:.1}%")).small().color(t.text_dim));
            });
        }
    };
    if v["level"] != "1" {
        bars(ui, &v["classes"]);
    }
    if v["level"] != "2" {
        ui.label(egui::RichText::new(tl!("Level 1")).small().strong());
        bars(ui, &v["level1"]);
    }
    if let Some(p) = v["unclassified"]["percent"].as_f64() {
        bars(ui, &json!([{"class": tl!("Unclassified"), "color": "#000000", "percent": p}]));
    }
    if let Some(s) = v["skipped"].as_array().filter(|s| !s.is_empty()) {
        let names: Vec<&str> = s.iter().filter_map(Value::as_str).collect();
        ui.label(
            egui::RichText::new(crate::i18n::fmt("Left out (too few features in common): {names}", &[("names", &names.join(", "))]))
                .small()
                .color(t.text_dim),
        );
    }
}

fn kind_word(w: &str) -> Option<&'static str> {
    KINDS.iter().map(|k| k.0).find(|k| *k == w)
}
