//! The Site Planner panel: a site drawn or picked on the map planned as land lots or as a car
//! park (`site.plan`), again as the site is edited or a setting changes, with the counts by parcel
//! and a build-up animation on the time slider.

use egui::Ui;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{action, pick, section, vectors};

/// House types the plan can stand on its lots (`layer.buildingTypes`' Khmer preset).
const HOUSE_TYPES: [&str; 4] = ["villa", "house", "shophouse", "stilt house"];

/// The panel's choices, its last plan and what it was made from.
pub struct State {
    pub site: String,
    pub parking: bool,
    pub road: f64,
    pub lot_width: f64,
    pub lot_depth: f64,
    pub block_lots: f64,
    pub ring_road: bool,
    pub auto_angle: bool,
    pub angle: f64,
    pub setback: f64,
    pub house_type: &'static str,
    pub floors: f64,
    pub trees: bool,
    pub stall_width: f64,
    pub stall_length: f64,
    pub stall_angle: f64,
    pub aisle: f64,
    pub edge: f64,
    pub auto_orientation: bool,
    pub orientation: f64,
    pub ev: f64,
    pub cars: f64,
    /// Plan again as the site or a setting changes.
    pub live: bool,
    /// What the last plan was made from (the site's outline and the settings), to see a change.
    seen: Option<u64>,
    pub result: Option<Value>,
    pub error: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            site: String::new(),
            parking: false,
            road: 8.0,
            lot_width: 10.0,
            lot_depth: 20.0,
            block_lots: 10.0,
            ring_road: true,
            auto_angle: true,
            angle: 90.0,
            setback: 3.0,
            house_type: "villa",
            floors: 2.0,
            trees: true,
            stall_width: 2.5,
            stall_length: 5.0,
            stall_angle: 90.0,
            aisle: 6.0,
            edge: 1.5,
            auto_orientation: true,
            orientation: 0.0,
            ev: 5.0,
            cars: 60.0,
            live: true,
            seen: None,
            result: None,
            error: None,
        }
    }
}

/// `site.plan`'s parameters from the panel's choices.
pub(crate) fn params(st: &State) -> Value {
    if st.parking {
        json!({
            "layer": st.site, "mode": "parking", "stallWidth": st.stall_width, "stallLength": st.stall_length,
            "stallAngle": st.stall_angle, "aisle": st.aisle, "edge": st.edge,
            "orientation": if st.auto_orientation { json!("auto") } else { json!(st.orientation) },
            "ev": st.ev / 100.0, "cars": st.cars / 100.0,
        })
    } else {
        json!({
            "layer": st.site, "mode": "lots", "road": st.road, "lotWidth": st.lot_width, "lotDepth": st.lot_depth,
            "blockLots": st.block_lots.round(), "ringRoad": st.ring_road,
            "angle": if st.auto_angle { json!("auto") } else { json!(st.angle) },
            "setback": st.setback, "houseType": st.house_type, "floors": st.floors.round(), "trees": st.trees,
        })
    }
}

/// A fingerprint of the site's outline and the settings: a plan is made again when it changes.
fn fingerprint(app: &RustGisApp, p: &Value) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let l = app.session.map().layer_by_name(&app.ui.siteplan.site)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.to_string().hash(&mut h);
    let mut vertices = 0usize;
    for g in l.dataset.features.rows().filter_map(|f| f.geometry()) {
        let mut stop = false;
        g.for_each_coord(|c| {
            vertices += 1;
            if vertices > 200_000 {
                stop = true;
                return;
            }
            c.x.to_bits().hash(&mut h);
            c.y.to_bits().hash(&mut h);
        });
        if stop {
            break;
        }
    }
    Some(h.finish())
}

/// Plans the site with the panel's settings.
pub(crate) fn run_plan(app: &mut RustGisApp) {
    let p = params(&app.ui.siteplan);
    let print = fingerprint(app, &p);
    match app.run("site.plan", p) {
        Ok(v) => {
            app.ui.siteplan.result = Some(v);
            app.ui.siteplan.error = None;
        }
        Err(e) => {
            app.ui.siteplan.result = None;
            app.ui.siteplan.error = Some(e);
        }
    }
    app.ui.siteplan.seen = print;
    app.map.invalidate();
}

/// The build-up on the time slider: roads first, then lots block by block, houses and trees (or
/// the drive, rows of stalls, then cars), playing.
fn play_build_up(app: &mut RustGisApp) {
    let Some(r) = app.ui.siteplan.result.clone() else { return };
    let layers: Vec<String> =
        r["layers"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    for l in &layers {
        let _ = app.run("time.bind", json!({"layer": l, "field": "built", "show": "cumulative", "unit": "day"}));
    }
    let days = if r["mode"] == "parking" {
        44
    } else {
        let blocks = r["parcels"].as_array().map_or(1, |a| a.iter().filter_map(|p| p["blocks"].as_u64()).max().unwrap_or(1));
        2 * blocks as i64 + 3
    };
    let end = rustgis_engine::data::Date::from_ymd(2026, 1, 1)
        .and_then(|d| rustgis_engine::data::Date::from_days(i64::from(d.days()) + days))
        .map_or_else(|| "2026-03-01".to_string(), |d| d.to_string());
    let _ = app.run(
        "time.set",
        json!({"start": "2026-01-01", "end": end, "unit": "day", "interval": 1, "show": "cumulative", "speed": 350, "loop": false}),
    );
    let _ = app.run("time.goTo", json!({"step": 0}));
    if let Err(e) = crate::timebar::play(app) {
        app.ui.siteplan.error = Some(e);
    }
}

/// A row of the counts: the parcel, its count, its share as a bar.
fn count_row(ui: &mut Ui, label: &str, n: u64, total: u64, colour: egui::Color32) {
    ui.horizontal(|ui| {
        let share = if total > 0 { n as f32 / total as f32 } else { 0.0 };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 18.0), egui::Sense::hover());
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(120.0 * share, 18.0)), 2.0, colour);
        ui.painter().text(
            rect.left_center() + egui::vec2(4.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            ui.visuals().text_color(),
        );
        ui.label(egui::RichText::new(n.to_string()).strong());
        ui.label(egui::RichText::new(format!("{:.0}%", share * 100.0)).weak());
    });
}

fn counts_ui(ui: &mut Ui, r: &Value) {
    let parking = r["mode"] == "parking";
    let parcels = r["parcels"].as_array().cloned().unwrap_or_default();
    let key = if parking { "stalls" } else { "lots" };
    let total = r["totals"][key].as_u64().unwrap_or(0);
    let green = egui::Color32::from_rgb(0x5E, 0x8E, 0x4C);
    ui.label(egui::RichText::new(if parking { tl!("Stalls") } else { tl!("Lots") }).strong());
    for p in &parcels {
        let label = crate::i18n::fmt("parcel {n}", &[("n", &p["parcel"].to_string())]);
        count_row(ui, &label, p[key].as_u64().unwrap_or(0), total, green);
    }
    ui.horizontal(|ui| {
        ui.add_space(124.0);
        ui.label(egui::RichText::new(crate::i18n::fmt("Total {n}", &[("n", &total.to_string())])).strong());
    });
    let area: f64 = parcels.iter().filter_map(|p| p["area"].as_f64()).sum();
    if parking {
        let t = &r["totals"];
        ui.horizontal_wrapped(|ui| {
            for (k, label, c) in [
                ("standard", "Standard", egui::Color32::from_gray(140)),
                ("accessible", "Accessible", egui::Color32::from_rgb(0x2F, 0x80, 0xED)),
                ("ev", "EV charging", egui::Color32::from_rgb(0x27, 0xAE, 0x60)),
            ] {
                ui.label(egui::RichText::new("■").color(c));
                ui.label(format!("{} {}", tl!(label), t[k].as_u64().unwrap_or(0)));
            }
        });
        if area > 0.0 {
            ui.label(
                egui::RichText::new(crate::i18n::fmt("{m} m² of site a stall", &[("m", &format!("{:.0}", area / total.max(1) as f64))]))
                    .weak(),
            );
        }
    } else if area > 0.0 {
        let sum = |k: &str| parcels.iter().filter_map(|p| p[k].as_f64()).sum::<f64>();
        let (lots, roads, open) = (sum("lotArea"), sum("roadArea"), sum("greenArea"));
        ui.label(
            egui::RichText::new(crate::i18n::fmt(
                "Lots {l}%, roads {r}%, green {g}%; a lot is {a} m² on average; {h} houses",
                &[
                    ("l", &format!("{:.0}", 100.0 * lots / area)),
                    ("r", &format!("{:.0}", 100.0 * roads / area)),
                    ("g", &format!("{:.0}", 100.0 * open / area)),
                    ("a", &format!("{:.0}", lots / total.max(1) as f64)),
                    ("h", &r["totals"]["houses"].as_u64().unwrap_or(0).to_string()),
                ],
            ))
            .weak(),
        );
        ui.label(egui::RichText::new(crate::i18n::fmt("Site {ha} ha", &[("ha", &format!("{:.2}", area / 10_000.0))])).weak());
    }
}

fn number(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, unit: &str) {
    ui.horizontal(|ui| {
        ui.label(tl!(label));
        ui.add(egui::DragValue::new(v).range(range).speed(0.1).suffix(unit));
    });
}

/// The Site Planner panel.
pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(tl!("Draw a site or pick a parcel: KHGIS lays out roads, lots and houses, or a car park, and lays them out again as you change the site.")).weak());
    ui.add_space(4.0);
    let sites = vectors(app, true);
    let st = &mut app.ui.siteplan;
    if (st.site.is_empty() || !sites.contains(&st.site))
        && let Some(s) =
            sites.iter().find(|n| !n.ends_with(" lots") && !n.ends_with(" roads") && !n.ends_with(" houses") && !n.ends_with(" green"))
    {
        st.site.clone_from(s);
    }
    let has = !app.ui.siteplan.site.is_empty() && sites.contains(&app.ui.siteplan.site);
    section(ui, &t, 1, "Site", !has, has, |ui| {
        pick(ui, "site_layer", "Site layer", &mut app.ui.siteplan.site, &sites);
        if action(ui, &t, "Draw a Site", !has, true)
            .on_hover_text(tl!("Click the site's corners on the map, double-click to close it, then name it in the form"))
            .clicked()
        {
            let name = "Site";
            if app.session.map().layer_by_name(name).is_none() {
                let _ = app.run("layer.template", json!({"template": "polygons", "name": name}));
            }
            app.ui.siteplan.site = name.to_string();
            let _ = app.run("edit.enable", json!({"on": true}));
            let _ = app.run("layer.select", json!({"layer": name}));
            let _ = app.run("tool.set", json!({"tool": "createPolygon"}));
        }
        ui.label(egui::RichText::new(tl!("Each polygon is a parcel. Select some to plan only those; move a corner to plan again.")).weak());
    });
    section(ui, &t, 2, "What to plan", false, false, |ui| {
        let st = &mut app.ui.siteplan;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut st.parking, false, tl!("Land lots"));
            ui.selectable_value(&mut st.parking, true, tl!("Car park"));
        });
        if st.parking {
            number(ui, "Stall width", &mut st.stall_width, 1.5..=6.0, " m");
            number(ui, "Stall length", &mut st.stall_length, 3.0..=20.0, " m");
            ui.horizontal(|ui| {
                ui.label(tl!("Parking angle"));
                for a in [90.0, 60.0, 45.0] {
                    if ui.selectable_label(st.stall_angle == a, format!("{a:.0}°")).clicked() {
                        st.stall_angle = a;
                        st.aisle = if a >= 75.0 {
                            6.0
                        } else if a >= 52.0 {
                            5.0
                        } else {
                            4.0
                        };
                    }
                }
            });
            number(ui, "Aisle width", &mut st.aisle, 2.5..=20.0, " m");
            number(ui, "Planting along the edge", &mut st.edge, 0.0..=50.0, " m");
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.auto_orientation, tl!("Aisles turned to hold the most"));
                if !st.auto_orientation {
                    ui.add(egui::DragValue::new(&mut st.orientation).range(0.0..=180.0).suffix("°"));
                }
            });
            number(ui, "EV charging", &mut st.ev, 0.0..=100.0, " %");
            number(ui, "Parked cars", &mut st.cars, 0.0..=100.0, " %");
        } else {
            number(ui, "Road width", &mut st.road, 2.0..=60.0, " m");
            number(ui, "Lot width", &mut st.lot_width, 3.0..=500.0, " m");
            number(ui, "Lot depth", &mut st.lot_depth, 5.0..=500.0, " m");
            number(ui, "Lots along a block", &mut st.block_lots, 1.0..=200.0, "");
            ui.checkbox(&mut st.ring_road, tl!("A road round the edge"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.auto_angle, tl!("Streets along the longest side"));
                if !st.auto_angle {
                    ui.add(egui::DragValue::new(&mut st.angle).range(0.0..=180.0).suffix("°"));
                }
            });
            number(ui, "House set back", &mut st.setback, 0.0..=100.0, " m");
            ui.horizontal(|ui| {
                ui.label(tl!("Houses"));
                egui::ComboBox::from_id_salt("site_house").selected_text(tl!(st.house_type)).width(120.0).show_ui(ui, |ui| {
                    for h in HOUSE_TYPES {
                        ui.selectable_value(&mut st.house_type, h, tl!(h));
                    }
                });
                ui.add(egui::DragValue::new(&mut st.floors).range(1.0..=10.0).speed(0.05).fixed_decimals(0).suffix(tl!(" floors")));
            });
            ui.checkbox(&mut st.trees, tl!("A tree by each house"));
        }
    });
    let planned = app.ui.siteplan.result.is_some();
    section(ui, &t, 3, "Plan", has && !planned, planned, |ui| {
        ui.horizontal_wrapped(|ui| {
            if action(ui, &t, "Plan the Site", has && !planned, has).clicked() {
                run_plan(app);
            }
            ui.checkbox(&mut app.ui.siteplan.live, tl!("Plan again as I edit"));
        });
        if let Some(e) = &app.ui.siteplan.error {
            ui.label(egui::RichText::new(e).color(t.red));
        }
        if let Some(r) = app.ui.siteplan.result.clone() {
            counts_ui(ui, &r);
        }
    });
    section(ui, &t, 4, "Show it", false, false, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(planned, egui::Button::new(tl!("Play the Build-up")))
                .on_hover_text(tl!("Roads first, then lots, houses and trees, on the time slider"))
                .clicked()
            {
                play_build_up(app);
            }
            if ui.button(tl!("Tilt to 3D")).clicked() {
                let _ = app.run("map.setPitch", json!({"pitch": 55}));
            }
        });
        ui.label(egui::RichText::new(tl!("The time slider's Export makes a video of the build-up.")).weak());
    });
    // Live: plan again when the site or a setting has changed since the last plan.
    if has && app.ui.siteplan.live && app.ui.siteplan.result.is_some() {
        let p = params(&app.ui.siteplan);
        let print = fingerprint(app, &p);
        if print.is_some() && print != app.ui.siteplan.seen {
            run_plan(app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_engine::{Project, Session};

    /// A plan follows the site: made once, a setting changed shows as a change, and a car park
    /// replaces the lots.
    #[test]
    fn the_panel_plans_and_sees_a_change() {
        let mut app = RustGisApp::new(Session::new(Project::default()));
        let fc = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {}, "geometry": {"type": "Polygon", "coordinates": [[[104.90, 11.55], [104.9015, 11.55], [104.9015, 11.551], [104.90, 11.551], [104.90, 11.55]]]}}]});
        app.run("layer.addDataText", json!({"fileName": "site.geojson", "text": fc.to_string(), "name": "Site"})).unwrap();
        app.ui.siteplan.site = "Site".into();
        run_plan(&mut app);
        let r = app.ui.siteplan.result.clone().unwrap();
        assert!(r["totals"]["lots"].as_u64().unwrap() > 20, "{r}");
        let seen = app.ui.siteplan.seen;
        assert!(seen.is_some());
        assert_eq!(fingerprint(&app, &params(&app.ui.siteplan)), seen, "nothing changed");
        app.ui.siteplan.lot_width = 12.0;
        assert_ne!(fingerprint(&app, &params(&app.ui.siteplan)), seen, "a setting changed");
        app.ui.siteplan.parking = true;
        run_plan(&mut app);
        let r = app.ui.siteplan.result.clone().unwrap();
        assert!(r["totals"]["stalls"].as_u64().unwrap() > 100, "{r}");
        assert!(app.session.map().layer_by_name("Site lots").is_none());
    }
}
