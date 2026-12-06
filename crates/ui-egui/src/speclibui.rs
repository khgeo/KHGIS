//! LEE RS Lab's spectral signature library (`raster.signatureLibrary`, `raster.classifyLibrary`):
//! a card in the Classify step that classifies an image with no training data. The signatures
//! are listed with their colours and plotted; the user ticks the classes to look for, picks a
//! method and runs it. Signatures are added from the training polygons, from the points of the
//! spectral profile, or from a CSV file, and the library is saved as CSV to share.

use egui::{Color32, Ui, vec2};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{action, fresh, keep_step, now, result, say, section, start_chain};

/// The card's choices: the library as last read, the signatures left out, the method, its limit
/// and the name a signature from the profile's points is saved under.
pub struct LibState {
    pub list: Option<Value>,
    pub off: Vec<String>,
    pub method: &'static str,
    pub max_angle: f64,
    pub point_name: String,
}

impl Default for LibState {
    fn default() -> Self {
        LibState { list: None, off: vec!["Cloud".into(), "Sand".into()], method: "sam", max_angle: 0.0, point_name: String::new() }
    }
}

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

/// The signatures as (name, colour, source, starter).
fn signatures(v: &Value) -> Vec<(String, String, String, bool)> {
    v["signatures"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            (
                s["name"].as_str().unwrap_or("").to_string(),
                s["color"].as_str().unwrap_or("#888888").to_string(),
                s["source"].as_str().unwrap_or("").to_string(),
                s["starter"].as_bool().unwrap_or(false),
            )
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
                "A spectral signature is how bright a surface (water, forest, rice, soil…) is in each band. Tick the classes to look for: each pixel takes the one its spectrum is most like."
            ))
            .weak(),
        );
        if app.ui.rslab.speclib.list.is_none() {
            library(app, json!({}));
        }
        let Some(v) = app.ui.rslab.speclib.list.clone() else { return };
        let sigs = signatures(&v);
        list_ui(app, ui, &v, &sigs, &t);
        add_ui(app, ui, image);
        ui.add_space(4.0);
        classify_ui(app, ui, image, &sigs, &t);
    });
}

fn list_ui(app: &mut RustGisApp, ui: &mut Ui, v: &Value, sigs: &[(String, String, String, bool)], t: &crate::theme::Tokens) {
    let mut delete: Option<String> = None;
    egui::ScrollArea::vertical().id_salt("speclib_list").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
        for (name, hex, source, starter) in sigs {
            ui.horizontal(|ui| {
                let st = &mut app.ui.rslab.speclib;
                let mut on = !st.off.contains(name);
                if ui.checkbox(&mut on, "").on_hover_text(tl!("Look for this class")).changed() {
                    if on {
                        st.off.retain(|o| o != name);
                    } else {
                        st.off.push(name.clone());
                    }
                }
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 3.0, colour(hex));
                ui.label(name.as_str());
                let src = if *starter { tl!("Starter (typical values)").to_string() } else { source.clone() };
                ui.add(egui::Label::new(egui::RichText::new(src).small().color(t.text_dim)).truncate());
                if !starter && ui.small_button("×").on_hover_text(tl!("Delete this signature")).clicked() {
                    delete = Some(name.clone());
                }
            });
        }
    });
    if let Some(name) = delete {
        library(app, json!({"action": "delete", "name": name}));
    }
    // The signatures ticked, plotted over the bands they share.
    let keys: Vec<(String, String)> = v["bands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| Some((b["key"].as_str()?.to_string(), b["label"].as_str()?.to_string())))
        .collect();
    let off = &app.ui.rslab.speclib.off;
    let shown: Vec<&Value> =
        v["signatures"].as_array().into_iter().flatten().filter(|s| !off.iter().any(|o| Some(o.as_str()) == s["name"].as_str())).collect();
    let keys: Vec<&(String, String)> = keys.iter().filter(|(k, _)| shown.iter().all(|s| s["values"][k.as_str()].is_number())).collect();
    if keys.len() >= 3 && !shown.is_empty() {
        let bands: Vec<String> = keys.iter().map(|(_, l)| tl!(l.as_str()).to_string()).collect();
        let series: Vec<(String, Color32, Vec<f64>)> = shown
            .iter()
            .map(|s| {
                let vals = keys.iter().map(|(k, _)| s["values"][k.as_str()].as_f64().unwrap_or(0.0)).collect();
                (s["name"].as_str().unwrap_or("").to_string(), colour(s["color"].as_str().unwrap_or("")), vals)
            })
            .collect();
        crate::rsclasses::spectra_chart(ui, &bands, &series, t);
    }
}

fn add_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str) {
    egui::CollapsingHeader::new(egui::RichText::new(tl!("Add signatures from your image")).strong())
        .id_salt("speclib_add")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(tl!(
                    "The starters are typical values. Signatures from your own image fit it far better, and are kept for the next image."
                ))
                .weak(),
            );
            // From the training polygons of the supervised steps.
            let (training, field) = (app.ui.rslab.training.clone(), app.ui.rslab.class_field.clone());
            let ready = !image.is_empty() && !training.is_empty() && !field.is_empty();
            if ui
                .add_enabled(ready, egui::Button::new(tl!("Save training classes")))
                .on_hover_text(tl!("Each class of the training polygons (Supervised: training data) is saved with its mean spectrum"))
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
                    let name = app.ui.rslab.speclib.point_name.trim().to_string();
                    library(app, json!({"action": "save", "layer": image, "points": points, "name": name}));
                    app.ui.rslab.speclib.point_name.clear();
                }
            });
            ui.horizontal(|ui| {
                if ui.button(tl!("Export CSV…")).on_hover_text(tl!("Save every signature as a CSV file, to keep or share")).clicked()
                    && let Some(v) = now(app, "raster.signatureLibrary", json!({"action": "export"}))
                {
                    crate::rsclasses::save_text(app, "signatures.csv", v["csv"].as_str().unwrap_or("").to_string());
                }
                #[cfg(not(target_arch = "wasm32"))]
                if ui
                    .button(tl!("Import CSV…"))
                    .on_hover_text(tl!("A CSV with a name column and a column a band (Blue, Green, Red, NIR, SWIR1, SWIR2 or B02, B03…)"))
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
            if let Some(k) = app.ui.rslab.speclib.list.as_ref().and_then(|v| v["kept"].as_str()) {
                ui.label(egui::RichText::new(crate::i18n::fmt("Kept: {where}", &[("where", k)])).small().weak());
            }
        });
}

fn classify_ui(app: &mut RustGisApp, ui: &mut Ui, image: &str, sigs: &[(String, String, String, bool)], t: &crate::theme::Tokens) {
    {
        let st = &mut app.ui.rslab.speclib;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut st.method, "sam", tl!("Spectral angle (SAM)"))
                .on_hover_text(tl!("Compares the shape of the spectra: shade and brightness don't matter. Best to start with."));
            ui.radio_value(&mut st.method, "minDistance", tl!("Minimum distance"))
                .on_hover_text(tl!("Compares the reflectance itself: tells dark water from bright sand, but shade matters"));
        });
        if st.method == "sam" {
            ui.horizontal(|ui| {
                ui.label(tl!("Leave unclassified beyond"));
                ui.add(egui::DragValue::new(&mut st.max_angle).range(0.0..=45.0).speed(0.2).suffix("°").fixed_decimals(0));
                ui.label(egui::RichText::new(tl!("(0: classify every pixel)")).small().weak());
            });
        }
    }
    let chosen: Vec<String> = sigs.iter().map(|s| s.0.clone()).filter(|n| !app.ui.rslab.speclib.off.contains(n)).collect();
    let can = !image.is_empty() && chosen.len() >= 2;
    if action(ui, t, "Classify with library", false, can).clicked() {
        let st = &app.ui.rslab.speclib;
        let out = fresh(app, &format!("{image}_library"));
        let mut p = json!({"layer": image, "classes": chosen, "method": st.method, "name": out});
        if st.method == "sam" && st.max_angle > 0.0 {
            p["maxAngle"] = json!(st.max_angle);
        }
        app.ui.rslab.class_map = out.clone();
        app.ui.rslab.class_map_from = "library".into();
        let steps = vec![keep_step("raster.classifyLibrary", p, "library")];
        let done = crate::i18n::fmt("{name} is ready.", &[("name", &out)]);
        start_chain(app, tl!("Classifying").to_string(), steps, done);
    }
    if !can && !image.is_empty() {
        ui.label(egui::RichText::new(tl!("Tick two classes or more.")).small().weak());
    }
    if let Some(v) = result(app, "library").cloned() {
        library_result(ui, &v, t);
    }
}

/// Each class's share of the image, and the bands compared.
fn library_result(ui: &mut Ui, v: &Value, t: &crate::theme::Tokens) {
    let bands: Vec<&str> = v["bands"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut note = crate::i18n::fmt("Compared in {bands}", &[("bands", &bands.join(", "))]);
    if v["scale"].as_f64().is_some_and(|s| s < 1.0) {
        note.push_str(&format!(" · {}", tl!("read as reflectance × 10,000")));
    }
    ui.label(egui::RichText::new(note).small().color(t.text_dim));
    let mut rows: Vec<(String, Color32, f64)> = v["classes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            (c["class"].as_str().unwrap_or("").to_string(), colour(c["color"].as_str().unwrap_or("")), c["percent"].as_f64().unwrap_or(0.0))
        })
        .collect();
    if let Some(p) = v["unclassified"]["percent"].as_f64() {
        rows.push((tl!("Unclassified").to_string(), Color32::BLACK, p));
    }
    for (name, c, pct) in rows {
        ui.horizontal(|ui| {
            ui.add_sized([110.0, 14.0], egui::Label::new(egui::RichText::new(name).small()).truncate());
            let room = (ui.available_width() - 60.0).clamp(60.0, 200.0);
            let (r, _) = ui.allocate_exact_size(vec2(room, 11.0), egui::Sense::hover());
            ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2((room * pct as f32 / 100.0).max(1.0), 11.0)), 2.0, c);
            ui.label(egui::RichText::new(format!("{pct:.1}%")).small().color(t.text_dim));
        });
    }
    if let Some(s) = v["skipped"].as_array().filter(|s| !s.is_empty()) {
        let names: Vec<&str> = s.iter().filter_map(Value::as_str).collect();
        ui.label(
            egui::RichText::new(crate::i18n::fmt("Left out (too few bands in common): {names}", &[("names", &names.join(", "))]))
                .small()
                .color(t.text_dim),
        );
    }
}
