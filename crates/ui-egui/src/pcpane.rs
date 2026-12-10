//! Point Cloud Studio (`ui.pane.pointClouds`): drone, SLAM and mobile-mapping clouds brought
//! together, classified (by rules, or by a model trained on a classified area) and turned into
//! roads, curbs, manholes, buildings, trees and poles, terrain and surface models and a CityJSON
//! city model (`pc.process`, which runs in the background with progress and Cancel).

use egui::Ui;
use rustgis_engine::pointcloud::Sensor;
use serde_json::{Value, json};

use crate::RustGisApp;

/// One source and how it is placed.
#[derive(Clone, Debug, PartialEq)]
pub struct Src {
    pub path: String,
    pub sensor: Sensor,
    pub shift: [f64; 3],
    pub heading: f64,
    pub align: bool,
}

/// How the points are classified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum By {
    #[default]
    Rules,
    Model,
    Train,
    Keep,
}

const FEATURES: [(&str, &str); 6] =
    [("buildings", "Buildings"), ("roads", "Roads"), ("curbs", "Curbs"), ("manholes", "Manholes"), ("trees", "Trees"), ("poles", "Poles")];

pub struct State {
    pub sources: Vec<Src>,
    pub folder: String,
    pub by: By,
    pub model: String,
    pub train: Vec<String>,
    pub save_model: String,
    pub extract: [bool; 6],
    pub tile: f64,
    pub margin: f64,
    pub thin: f64,
    pub denoise: bool,
    pub max_building: f64,
    pub raster_cell: f64,
    pub cityjson: bool,
    pub write_points: bool,
    pub epsg: String,
    pub error: Option<String>,
    pub started: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            sources: Vec::new(),
            folder: String::new(),
            by: By::Rules,
            model: String::new(),
            train: Vec::new(),
            save_model: String::new(),
            extract: [true; 6],
            tile: 250.0,
            margin: 25.0,
            thin: 0.0,
            denoise: true,
            max_building: 40.0,
            raster_cell: 0.5,
            cityjson: true,
            write_points: true,
            epsg: String::new(),
            error: None,
            started: None,
        }
    }
}

impl State {
    /// Adds a source, its sensor guessed from its name, fitted onto the first when it is a
    /// ground-level scan.
    pub fn add(&mut self, path: String) {
        if self.sources.iter().any(|s| s.path == path) {
            return;
        }
        let l = path.to_ascii_lowercase();
        let sensor = if l.contains("slam") || l.contains("walk") || l.ends_with(".e57") {
            Sensor::Slam
        } else if l.contains("mobile") || l.contains("mls") || l.contains("drive") || l.contains("vehicle") {
            Sensor::Mobile
        } else {
            Sensor::Drone
        };
        let align = !self.sources.is_empty() && sensor != Sensor::Drone;
        if self.folder.is_empty()
            && let Some(dir) = std::path::Path::new(&path).parent()
        {
            self.folder = dir.display().to_string();
        }
        self.sources.push(Src { path, sensor, shift: [0.0; 3], heading: 0.0, align });
    }

    /// The `pc.process` parameters.
    pub fn params(&self) -> Value {
        let sources: Vec<Value> = self
            .sources
            .iter()
            .map(|s| json!({"path": s.path, "sensor": s.sensor.id(), "shift": s.shift, "heading": s.heading, "align": s.align}))
            .collect();
        let extract: Vec<&str> = FEATURES.iter().zip(self.extract).filter(|(_, on)| *on).map(|((id, _), _)| *id).collect();
        let mut p = json!({
            "sources": sources,
            "folder": self.folder,
            "extract": extract,
            "tile": self.tile,
            "margin": self.margin,
            "thin": self.thin,
            "denoise": self.denoise,
            "maxBuilding": self.max_building,
            "rasterCell": self.raster_cell,
            "cityjson": self.cityjson,
            "writePoints": self.write_points,
        });
        match self.by {
            By::Rules => p["classify"] = json!("rules"),
            By::Keep => p["classify"] = json!("keep"),
            By::Model => {
                p["classify"] = json!("model");
                p["model"] = json!(self.model);
            }
            By::Train => {
                p["classify"] = json!("train");
                p["train"] = json!(self.train);
                if !self.save_model.trim().is_empty() {
                    p["saveModel"] = json!(self.save_model.trim());
                }
            }
        }
        if let Ok(e) = self.epsg.trim().trim_start_matches("EPSG:").parse::<u32>() {
            p["epsg"] = json!(e);
        }
        p
    }
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string())
}

pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    ui.label(egui::RichText::new(tl!("Bring drone, SLAM and mobile-mapping clouds together, classify them and extract roads, curbs, manholes, buildings, trees and poles: the base of a digital twin.")).small().weak());
    if cfg!(target_arch = "wasm32") {
        ui.add_space(6.0);
        ui.label(tl!("Point Cloud Studio reads and writes files on this computer: it needs the desktop app."));
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| body(app, ui));
}

fn body(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.pc;
    ui.add_space(4.0);
    ui.heading(tl!("1. Sources"));
    let mut remove = None;
    for (k, s) in st.sources.iter_mut().enumerate() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(file_name(&s.path)).strong()).on_hover_text(s.path.as_str());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(tl!("Remove this source")).clicked() {
                        remove = Some(k);
                    }
                });
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("pc-sensor", k)).selected_text(tl_raw!(s.sensor.name())).show_ui(ui, |ui| {
                    for sensor in Sensor::ALL {
                        ui.selectable_value(&mut s.sensor, sensor, tl_raw!(sensor.name()));
                    }
                });
                if k > 0 {
                    ui.checkbox(&mut s.align, tl!("Fit onto the first")).on_hover_text(tl!(
                        "Fits this cloud onto the first source (point-to-plane ICP): for a SLAM walk or a drive placed only roughly"
                    ));
                }
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Shift"));
                for v in &mut s.shift {
                    ui.add(egui::DragValue::new(v).speed(0.05).max_decimals(3).suffix(" m"));
                }
                ui.label(tl!("Turn"));
                ui.add(egui::DragValue::new(&mut s.heading).speed(0.2).range(-360.0..=360.0).suffix("°"));
            });
        });
    }
    if let Some(k) = remove {
        st.sources.remove(k);
    }
    ui.horizontal(|ui| {
        // Both buttons pick files: the browser has none to pick (it never reaches here).
        #[cfg(target_arch = "wasm32")]
        let _ = ui;
        #[cfg(not(target_arch = "wasm32"))]
        if ui.button(tl!("Add Cloud…")).on_hover_text(tl!("LAS, LAZ, E57, PLY, XYZ, PTS, CSV or TXT")).clicked()
            && let Some(p) = crate::dialogs::pick_open(&rustgis_engine::pointcloud::io::EXTENSIONS, "Point clouds")
        {
            app.ui.pc.add(p);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if ui
            .button(tl!("Try a Sample Street"))
            .on_hover_text(tl!("Writes a drone and a mobile-mapping cloud of a made-up street (in UTM 37N) to try the tools on"))
            .clicked()
        {
            let folder = crate::dialogs::pick_folder();
            if let Some(folder) = folder {
                match app.run("pc.sample", json!({"folder": folder})) {
                    Ok(v) => {
                        let st = &mut app.ui.pc;
                        st.sources.clear();
                        st.folder = folder;
                        for p in v["paths"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                            st.add(p.to_string());
                        }
                        st.error = None;
                    }
                    Err(e) => app.ui.pc.error = Some(e),
                }
            }
        }
    });
    let st = &mut app.ui.pc;
    ui.add_space(8.0);
    ui.heading(tl!("2. Classify"));
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut st.by, By::Rules, tl!("By rules"))
            .on_hover_text(tl!("Ground, road, curb, manhole, building, vegetation and pole by their shape and height"));
        ui.radio_value(&mut st.by, By::Train, tl!("Train AI")).on_hover_text(tl!(
            "Trains a random forest on clouds someone classified (one corrected area) and classifies the rest the same way"
        ));
        ui.radio_value(&mut st.by, By::Model, tl!("Use AI model")).on_hover_text(tl!("Classifies with a model trained before"));
        ui.radio_value(&mut st.by, By::Keep, tl!("Keep classes")).on_hover_text(tl!("Keeps the classes the clouds came with"));
    });
    match st.by {
        By::Model => {
            ui.horizontal(|ui| {
                ui.label(tl!("Model"));
                ui.add(egui::TextEdit::singleline(&mut st.model).desired_width(220.0));
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button("…").clicked()
                    && let Some(p) = crate::dialogs::pick_open(&["json"], "KHGIS point cloud model")
                {
                    st.model = p;
                }
            });
        }
        By::Train => {
            ui.label(egui::RichText::new(tl!("Classified clouds to learn from: classify part of a survey by rules, correct it in your point cloud editor, then train on it.")).small().weak());
            let mut drop = None;
            for (k, t) in st.train.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(file_name(t)).on_hover_text(t.as_str());
                    if ui.small_button("×").clicked() {
                        drop = Some(k);
                    }
                });
            }
            if let Some(k) = drop {
                st.train.remove(k);
            }
            ui.horizontal(|ui| {
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button(tl!("Add Classified Cloud…")).clicked()
                    && let Some(p) = crate::dialogs::pick_open(&rustgis_engine::pointcloud::io::EXTENSIONS, "Point clouds")
                    && !st.train.contains(&p)
                {
                    st.train.push(p);
                }
                ui.label(tl!("Save model as"));
                ui.add(egui::TextEdit::singleline(&mut st.save_model).desired_width(140.0).hint_text("model.json"));
            });
        }
        _ => {}
    }
    ui.add_space(8.0);
    ui.heading(tl!("3. Extract"));
    ui.horizontal_wrapped(|ui| {
        for ((_, label), on) in FEATURES.iter().zip(st.extract.iter_mut()) {
            ui.checkbox(on, tl_raw!(*label));
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut st.cityjson, tl!("City model (CityJSON)"));
        ui.checkbox(&mut st.write_points, tl!("Classified points (LAZ)"));
    });
    egui::CollapsingHeader::new(tl!("Settings")).id_salt("pc-settings").show(ui, |ui| {
        egui::Grid::new("pc-grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label(tl!("Tile")).on_hover_text(tl!("Large clouds are worked a tile at a time on every core"));
            ui.add(egui::DragValue::new(&mut st.tile).range(20.0..=5000.0).suffix(" m"));
            ui.end_row();
            ui.label(tl!("Margin")).on_hover_text(tl!("Each tile is read with this much around it: wider than half the largest building"));
            ui.add(egui::DragValue::new(&mut st.margin).range(0.0..=1000.0).suffix(" m"));
            ui.end_row();
            ui.label(tl!("Thin to")).on_hover_text(tl!("One point a cube of this size (0 keeps every point)"));
            ui.add(egui::DragValue::new(&mut st.thin).range(0.0..=10.0).speed(0.01).suffix(" m"));
            ui.end_row();
            ui.label(tl!("Widest building")).on_hover_text(tl!("The ground filter sees through buildings up to this wide"));
            ui.add(egui::DragValue::new(&mut st.max_building).range(2.0..=2000.0).suffix(" m"));
            ui.end_row();
            ui.label(tl!("Terrain model cell"));
            ui.add(egui::DragValue::new(&mut st.raster_cell).range(0.05..=100.0).speed(0.05).suffix(" m"));
            ui.end_row();
            ui.label(tl!("EPSG"))
                .on_hover_text(tl!("The clouds' coordinate system, when their files don't say (Makkah: 32637, UTM zone 37N)"));
            ui.add(egui::TextEdit::singleline(&mut st.epsg).desired_width(80.0).hint_text(tl!("from the files")));
            ui.end_row();
        });
        ui.checkbox(&mut st.denoise, tl!("Mark noise (birds, dust, multipath)"));
    });
    ui.add_space(8.0);
    ui.heading(tl!("4. Run"));
    ui.horizontal(|ui| {
        ui.label(tl!("Results in"));
        ui.add(egui::TextEdit::singleline(&mut st.folder).desired_width(200.0));
        #[cfg(not(target_arch = "wasm32"))]
        if ui.button("…").clicked()
            && let Some(p) = crate::dialogs::pick_folder()
        {
            st.folder = p;
        }
    });
    let ready = !st.sources.is_empty() && !st.folder.trim().is_empty();
    let run = ui
        .add_enabled(ready, egui::Button::new(egui::RichText::new(tl!("Run Point Cloud Studio")).strong()))
        .on_hover_text(tl!("Runs in the background: its progress and Cancel are in the Workflows pane"));
    if run.clicked() {
        let params = app.ui.pc.params();
        match app.run("pc.process", params) {
            Ok(_) => {
                app.ui.pc.error = None;
                app.ui.pc.started = Some(app.ui.pc.folder.clone());
            }
            Err(e) => app.ui.pc.error = Some(e),
        }
    }
    let st = &app.ui.pc;
    if let Some(folder) = &st.started {
        ui.label(
            egui::RichText::new(crate::i18n::fmt(
                "Started: the results go in a new folder in {folder}, and the layers are added when it finishes.",
                &[("folder", folder)],
            ))
            .small(),
        );
    }
    if let Some(e) = &st.error {
        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
    }
}
