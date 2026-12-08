//! The Site Planner panel: a site drawn or picked on the map planned as land lots or as a car
//! park (`site.plan`), again as the site is edited or a setting changes, with the counts by parcel
//! and a build-up animation on the time slider.
//!
//! While the site's outline is being drawn, or a corner of it dragged, the plan is drawn live on
//! the map as toy-like 3D (houses with coloured roofs, round trees, cars, road markings) in the
//! chosen look, with its counts in a pill, before anything is written. The site is shaped with
//! Illustrator's path tools (Offset Path, Round Corners, square up, Smooth, Simplify), and the plan
//! drawn in the looks of an architect's site analysis sheets, picked from a gallery of swatches.

use egui::{Color32, Pos2, Rect, Stroke, Ui, pos2, vec2};
use rustgis_engine::cmd::siteplan::{Ground, HOUSE_TYPES, Look, Preview};
use rustgis_engine::geom::Coord;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::rslab::{action, pick, section, vectors};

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
    /// Draw the plan live on the map while the site is drawn or a corner moved.
    pub live_preview: bool,
    /// How the plan is drawn.
    pub look: Look,
    /// Illustrator's path tools' distance: Offset Path's, Round Corners' radius (metres).
    pub shape_distance: f64,
    /// The live preview's last plan and what it was made from.
    live_plan: Option<(u64, Result<Preview, String>)>,
    /// A site is being drawn with Draw a Site: it is planned as soon as it is closed.
    plan_when_drawn: bool,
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
            live_preview: true,
            look: Look::Toy,
            shape_distance: 5.0,
            live_plan: None,
            plan_when_drawn: false,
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
            "layer": st.site, "mode": "parking", "look": st.look.id(), "stallWidth": st.stall_width, "stallLength": st.stall_length,
            "stallAngle": st.stall_angle, "aisle": st.aisle, "edge": st.edge,
            "orientation": if st.auto_orientation { json!("auto") } else { json!(st.orientation) },
            "ev": st.ev / 100.0, "cars": st.cars / 100.0,
        })
    } else {
        json!({
            "layer": st.site, "mode": "lots", "look": st.look.id(), "road": st.road, "lotWidth": st.lot_width, "lotDepth": st.lot_depth,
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
    // A new look is drawn by `site.look`, not planned again.
    let mut p = p.clone();
    if let Some(o) = p.as_object_mut() {
        o.remove("look");
    }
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
        && let Some(s) = sites.iter().find(|n| !is_plan_layer(n))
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
            app.ui.siteplan.plan_when_drawn = true;
            let _ = app.run("edit.enable", json!({"on": true}));
            let _ = app.run("layer.select", json!({"layer": name}));
            let _ = app.run("tool.set", json!({"tool": "createPolygon"}));
        }
        ui.label(egui::RichText::new(tl!("Each polygon is a parcel. Select some to plan only those; move a corner to plan again.")).weak());
        ui.checkbox(&mut app.ui.siteplan.live_preview, tl!("Show the plan live while drawing and moving corners"));
        if has {
            shape_tools(app, ui);
        }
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
        look_gallery(app, ui, planned);
        ui.add_space(4.0);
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
    let drawn = app.session.map().layer_by_name(&app.ui.siteplan.site).is_some_and(|l| !l.dataset.features.is_empty());
    if has && drawn && app.ui.siteplan.live && (app.ui.siteplan.result.is_some() || app.ui.siteplan.plan_when_drawn) {
        app.ui.siteplan.plan_when_drawn = false;
        let p = params(&app.ui.siteplan);
        let print = fingerprint(app, &p);
        if print.is_some() && print != app.ui.siteplan.seen {
            run_plan(app);
        }
    }
}

/// Whether `name` is a layer a plan made (`<site> lots`, `<site> roads` …), not a site.
fn is_plan_layer(name: &str) -> bool {
    ["lots", "roads", "markings", "houses", "green", "trees", "drive", "planting", "stalls", "cars"]
        .iter()
        .any(|w| name.strip_suffix(w).is_some_and(|rest| rest.ends_with(' ')))
}

/// Illustrator's path tools for the site: Offset Path out and in, Round Corners, square up,
/// Smooth and Simplify (`site.shape`), on the selected parcels or all of them.
fn shape_tools(app: &mut RustGisApp, ui: &mut Ui) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(tl!("Shape the site")).strong());
    ui.horizontal(|ui| {
        ui.label(tl!("Distance"));
        ui.add(egui::DragValue::new(&mut app.ui.siteplan.shape_distance).range(0.5..=500.0).speed(0.2).suffix(" m"));
    });
    let d = app.ui.siteplan.shape_distance;
    let mut run = None;
    ui.horizontal_wrapped(|ui| {
        for (label, tip, op, dist) in [
            ("Offset Out", "Grow the site by the distance all round, as Offset Path does", "offset", d),
            ("Offset In", "Shrink the site by the distance all round", "offset", -d),
            ("Round Corners", "Round the site's corners to arcs of the distance's radius", "round", d),
            ("Square Up", "Turn the sides that are nearly square to each other square", "square", d),
            ("Smooth", "Smooth the outline, cutting its corners", "smooth", d),
            ("Simplify", "Leave out the points that stray less than the distance from a straight side", "simplify", d),
        ] {
            if ui.button(tl!(label)).on_hover_text(tl!(tip)).clicked() {
                run = Some((op, dist));
            }
        }
    });
    if let Some((op, dist)) = run {
        let layer = app.ui.siteplan.site.clone();
        match app.run("site.shape", json!({"layer": layer, "op": op, "distance": dist})) {
            Ok(_) => app.ui.siteplan.error = None,
            Err(e) => app.ui.siteplan.error = Some(e),
        }
        app.map.invalidate();
    }
}

/// A colour from `#RRGGBB` or `#RRGGBBAA`.
fn hex(c: &str) -> Color32 {
    let c = c.trim_start_matches('#');
    let n = |i: usize| c.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
    match (n(0), n(2), n(4)) {
        (Some(r), Some(g), Some(b)) => Color32::from_rgba_unmultiplied(r, g, b, n(6).unwrap_or(255)),
        _ => Color32::GRAY,
    }
}

/// The looks as a gallery of swatch cards, as Illustrator's swatch libraries: each card its
/// roads, lots, green, roofs and the site's colour; picking one draws the plan that way.
fn look_gallery(app: &mut RustGisApp, ui: &mut Ui, planned: bool) {
    ui.label(egui::RichText::new(tl!("Look")).strong());
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for look in Look::ALL {
            let pal = look.palette();
            let on = app.ui.siteplan.look == look;
            let (rect, resp) = ui.allocate_exact_size(vec2(66.0, 58.0), egui::Sense::click());
            let p = ui.painter();
            let bg = if on { ui.visuals().selection.bg_fill } else { ui.visuals().faint_bg_color };
            p.rect_filled(rect, 6.0, bg);
            if resp.hovered() || on {
                p.rect_stroke(rect, 6.0, Stroke::new(if on { 2.0 } else { 1.0 }, hex(pal.site)), egui::StrokeKind::Inside);
            }
            // A little plan: a road round a block of lots with a green, a house and the site's edge.
            let m = Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(54.0, 32.0));
            p.rect_filled(m, 3.0, hex(pal.road));
            let inner = m.shrink(5.0);
            let half = inner.width() / 2.0;
            let lot_l = Rect::from_min_size(inner.min, vec2(half - 1.0, inner.height()));
            let lot_r = Rect::from_min_size(inner.min + vec2(half + 1.0, 0.0), vec2(half - 1.0, inner.height()));
            let lot2 = if pal.blocks.is_empty() { pal.lot } else { pal.blocks[1] };
            p.rect_filled(lot_l, 1.0, hex(pal.lot));
            p.rect_filled(lot_r, 1.0, hex(lot2));
            p.circle_filled(lot_r.center() + vec2(4.0, 3.0), 4.0, hex(pal.green));
            let house = Rect::from_center_size(lot_l.center(), vec2(10.0, 8.0));
            p.rect_filled(house, 1.0, hex(pal.walls));
            p.rect_filled(Rect::from_min_size(house.min, vec2(10.0, 3.5)), 1.0, hex(pal.roofs[0]));
            if let Some(c) = pal.marking {
                p.line_segment([pos2(m.min.x + 2.0, m.min.y + 2.5), pos2(m.max.x - 2.0, m.min.y + 2.5)], Stroke::new(0.8, hex(c)));
            }
            p.rect_stroke(m, 3.0, Stroke::new(1.5, hex(pal.site)), egui::StrokeKind::Outside);
            p.text(
                pos2(rect.center().x, rect.max.y - 9.0),
                egui::Align2::CENTER_CENTER,
                tl!(look.label()),
                egui::FontId::proportional(10.0),
                ui.visuals().text_color(),
            );
            if resp.on_hover_text(tl!(look_tip(look))).clicked() {
                picked = Some(look);
            }
        }
    });
    if let Some(look) = picked {
        app.ui.siteplan.look = look;
        if planned {
            let layer = app.ui.siteplan.site.clone();
            if let Err(e) = app.run("site.look", json!({"layer": layer, "look": look.id()})) {
                app.ui.siteplan.error = Some(e);
            }
            app.map.invalidate();
        }
    }
}

fn look_tip(look: Look) -> &'static str {
    match look {
        Look::Toy => "Bright toy houses with coloured roofs, round trees and toy cars, the roads marked in white",
        Look::MasterPlan => "Pale greens, white roads and buildings, the site's edge dashed orange",
        Look::FigureGround => "The buildings black on white, nothing else",
        Look::Program => "The lots coloured by block, as a plan of uses",
        Look::SiteLocation => "Quiet greys and greens, the site filled orange and named in a pill",
    }
}

/// The outline being drawn or moved on the site layer, in longitude/latitude: the sketch of a
/// new polygon with the pointer as its next corner, or the parcel whose corner is being dragged
/// with that corner where the pointer has it.
fn live_outline(app: &RustGisApp) -> Option<Vec<Vec<Vec<Coord>>>> {
    use rustgis_engine::Tool;
    let map = app.session.map();
    let site = map.layer_by_name(&app.ui.siteplan.site)?;
    match app.session.tool {
        Tool::CreatePolygon => {
            let (sketch, done) = app.map.sketch_points();
            if done || sketch.is_empty() {
                return None;
            }
            let mut ring: Vec<Coord> = sketch.to_vec();
            if let Some(c) = app.map.pointer_lonlat.filter(|c| c.is_finite() && Some(c) != sketch.last()) {
                ring.push(c);
            }
            (ring.len() >= 3).then(|| {
                ring.push(ring[0]);
                vec![vec![ring]]
            })
        }
        Tool::EditVertices => {
            let d = app.map.vertex_drag?;
            if d.layer != site.id {
                return None;
            }
            let g = site.dataset.features.row(d.row)?.geometry()?;
            let g = site.dataset.geometry_to_lonlat(g).ok()?;
            let at = d.lonlat(app)?;
            let moved = if d.insert { g.insert_vertex(d.vertex, at)? } else { g.move_vertex(d.vertex, at)? };
            match moved {
                rustgis_engine::data::Geometry::Polygon(polys) => Some(polys),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A key of the outline and the settings: the live plan is made again when it changes.
fn live_key(outline: &[Vec<Vec<Coord>>], p: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.to_string().hash(&mut h);
    for c in outline.iter().flatten().flatten() {
        c.x.to_bits().hash(&mut h);
        c.y.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Draws the plan of the site being drawn or moved, live, over the map (the Site Planner open and
/// its live preview on): toy-like 3D houses, trees and cars on the plan's ground, and its counts
/// in a pill. The plan is made again only when the outline or a setting changes.
pub(crate) fn live_overlay(app: &mut RustGisApp, ui: &Ui, p: &egui::Painter, rect: Rect) {
    if !app.ui.siteplan.live_preview || !app.ui.right_open.contains(&crate::RightPane::SitePlanner) {
        return;
    }
    let Some(outline) = live_outline(app) else {
        app.ui.siteplan.live_plan = None;
        return;
    };
    let params = params(&app.ui.siteplan);
    let key = live_key(&outline, &params);
    if app.ui.siteplan.live_plan.as_ref().is_none_or(|(k, _)| *k != key) {
        let plan = rustgis_engine::cmd::siteplan::preview(&outline, &params);
        app.ui.siteplan.live_plan = Some((key, plan));
    }
    let Some((_, plan)) = &app.ui.siteplan.live_plan else { return };
    let to = |c: Coord| crate::mapview::lonlat_to_screen(app, rect, c);
    let look = app.ui.siteplan.look;
    match plan {
        Ok(plan) => {
            let Some(scene) = Scene::new(app, rect, &outline) else { return };
            draw_plan(p, &scene, plan, &outline, look, &to);
            let text = live_text(plan);
            pill(p, ui, &scene, &outline, &to, &text, hex(look.palette().site));
        }
        Err(e) => {
            if let Some(scene) = Scene::new(app, rect, &outline) {
                let e = e.clone();
                pill(p, ui, &scene, &outline, &to, &e, Color32::from_rgb(0x8A, 0x8F, 0x98));
            }
        }
    }
}

/// The counts of a live plan, for its pill.
fn live_text(plan: &Preview) -> String {
    let t = &plan.totals;
    let ha = t["area"].as_f64().unwrap_or(0.0) / 10_000.0;
    let n = |k: &str| t[k].as_u64().unwrap_or(0).to_string();
    if plan.parking {
        crate::i18n::fmt(
            "{s} stalls, {a} accessible, {e} EV, {ha} ha",
            &[("s", &n("stalls")), ("a", &n("accessible")), ("e", &n("ev")), ("ha", &format!("{ha:.2}"))],
        )
    } else {
        crate::i18n::fmt(
            "{l} lots, {h} houses, {b} blocks, {ha} ha",
            &[("l", &n("lots")), ("h", &n("houses")), ("b", &n("blocks")), ("ha", &format!("{ha:.2}"))],
        )
    }
}

/// How the live plan stands on the screen: pixels a metre round the site, and the way up.
struct Scene {
    /// Pixels a metre on the ground.
    ppm: f32,
    /// A metre straight up, on the screen: the toy look's lift.
    up: egui::Vec2,
    /// Metres a degree of longitude and of latitude round the site.
    kx: f64,
    ky: f64,
    rect: Rect,
}

impl Scene {
    fn new(app: &RustGisApp, rect: Rect, outline: &[Vec<Vec<Coord>>]) -> Option<Scene> {
        let pts: Vec<Coord> = outline.iter().flatten().flatten().copied().filter(|c| c.is_finite()).collect();
        let n = pts.len().max(1) as f64;
        let mid = Coord::new(pts.iter().map(|c| c.x).sum::<f64>() / n, pts.iter().map(|c| c.y).sum::<f64>() / n);
        let (ky, kx) = (111_320.0, 111_320.0 * mid.y.to_radians().cos().max(1e-6));
        let a = crate::mapview::lonlat_to_screen(app, rect, mid)?;
        let b = crate::mapview::lonlat_to_screen(app, rect, Coord::new(mid.x + 10.0 / kx, mid.y))?;
        let ppm = (b - a).length() / 10.0;
        // Tilted, a metre up is foreshortened as the camera looks down.
        let pitch = app.session.map().camera.pitch.to_radians() as f32;
        let up = vec2(0.0, -ppm * (0.7 * pitch.cos() + 0.95 * pitch.sin()).clamp(0.35, 1.0));
        (ppm.is_finite() && ppm > 0.0).then_some(Scene { ppm, up, kx, ky, rect })
    }

    /// The point `dx`, `dy` metres east and north of `c`.
    fn offset(&self, c: Coord, dx: f64, dy: f64) -> Coord {
        Coord::new(c.x + dx / self.kx, c.y + dy / self.ky)
    }
}

/// The triangles of the simple polygon `pts` (ear clipping; a fan where it can't).
fn triangles(pts: &[Pos2]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f32 = (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum();
    let ccw = area > 0.0;
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let inside = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        let (d1, d2, d3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    };
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < 4 * n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let turn = cross(a, b, c);
            if (turn > 0.0) != ccw || turn.abs() < 1e-6 {
                continue;
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside(pts[j], a, b, c)) {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(k);
            cut = true;
            break;
        }
        if !cut {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    } else {
        // What ear clipping couldn't cut (a self-crossing outline): a fan.
        for k in 1..idx.len().saturating_sub(1) {
            out.push([idx[0], idx[k], idx[k + 1]]);
        }
    }
    out
}

/// Fills the polygon `pts` (screen) in `fill`.
fn fill(p: &egui::Painter, pts: &[Pos2], fill: Color32) {
    if pts.len() < 3 || fill.a() == 0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for q in pts {
        mesh.colored_vertex(*q, fill);
    }
    for t in triangles(pts) {
        mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The outside ring of `rings` on the screen, without its closing point; `None` if a corner is
/// off the map's coordinates.
fn screen_ring(rings: &[Vec<Coord>], to: &dyn Fn(Coord) -> Option<Pos2>) -> Option<Vec<Pos2>> {
    let r = rings.first()?;
    let mut out: Vec<Pos2> = r.iter().map(|c| to(*c)).collect::<Option<_>>()?;
    while out.len() > 1 && out.first().zip(out.last()).is_some_and(|(a, z)| (*a - *z).length() < 0.01) {
        out.pop();
    }
    Some(out)
}

/// The area of the polygon `pts` on the screen (square pixels).
fn screen_area(pts: &[Pos2]) -> f32 {
    let n = pts.len();
    (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum::<f32>().abs() / 2.0
}

/// A convex polygon as a plain mesh with its edges as segments, left out when it is seen edge
/// on. (A feathered polygon's sharp corners throw long spikes when it is a sliver.)
fn convex(p: &egui::Painter, pts: Vec<Pos2>, fill: Color32, stroke: Stroke) {
    if pts.len() < 3 || screen_area(&pts) < 0.5 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for q in &pts {
        mesh.colored_vertex(*q, fill);
    }
    for k in 1..pts.len() as u32 - 1 {
        mesh.add_triangle(0, k, k + 1);
    }
    p.add(egui::Shape::mesh(mesh));
    if stroke.width > 0.0 {
        ring_edges(p, &pts, stroke);
    }
}

/// A ring's edges, each its own segment (a joined outline's sharp turns throw spikes).
fn ring_edges(p: &egui::Painter, pts: &[Pos2], stroke: Stroke) {
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        if (a - b).length() > 0.3 {
            p.line_segment([a, b], stroke);
        }
    }
}

fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| ((v as f32) * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// A thing standing on the plan, drawn back to front: its screen depth and how to draw it.
enum Standing<'a> {
    House(&'a rustgis_engine::cmd::siteplan::PreviewHouse),
    Tree(Coord),
    Car(usize, Coord, f64),
}

/// The live plan: its ground (the site in the road's colour, lots and green over it, the road
/// markings), shadows, then houses, trees and cars back to front.
fn draw_plan(
    p: &egui::Painter,
    scene: &Scene,
    plan: &Preview,
    outline: &[Vec<Vec<Coord>>],
    look: Look,
    to: &dyn Fn(Coord) -> Option<Pos2>,
) {
    let pal = look.palette();
    let shown = scene.rect.expand(40.0);
    // The ground: the whole site paved (roads are what the blocks leave), or planted (a car park's
    // edge), then the plan's pieces.
    let base = if plan.parking { pal.green } else { pal.road };
    for poly in outline {
        if let Some(r) = screen_ring(poly, to) {
            fill(p, &r, hex(base));
        }
    }
    for (kind, block, rings) in &plan.ground {
        let Some(r) = screen_ring(rings, to) else { continue };
        if !r.iter().any(|q| shown.contains(*q)) && r.len() < 50 {
            continue;
        }
        let (c, edge) = match kind {
            Ground::Road => continue,
            Ground::Drive => (pal.drive, pal.road_edge),
            Ground::Green | Ground::Planting => (pal.green, pal.lot_edge),
            Ground::Lot => (if pal.blocks.is_empty() { pal.lot } else { pal.blocks[block % pal.blocks.len()] }, pal.lot_edge),
        };
        fill(p, &r, hex(c));
        ring_edges(p, &r, Stroke::new((0.12 * scene.ppm).clamp(0.4, 1.5), hex(edge)));
    }
    // Road markings, dashed.
    if let Some(m) = pal.marking {
        let stroke = Stroke::new((0.18 * scene.ppm).clamp(0.6, 2.5), hex(m));
        let (dash, gap) = ((3.0 * scene.ppm).max(3.0), (3.0 * scene.ppm).max(3.0));
        for lane in &plan.lanes {
            let pts: Vec<Pos2> = lane.iter().filter_map(|c| to(*c)).collect();
            if pts.len() >= 2 {
                p.extend(egui::Shape::dashed_line(&pts, stroke, dash, gap));
            }
        }
    }
    // Stalls: white lines, accessible blue and EV green.
    for (ring, kind) in &plan.stalls {
        let Some(r) = screen_ring(std::slice::from_ref(ring), to) else { continue };
        match *kind {
            "accessible" => fill(p, &r, Color32::from_rgb(0x2F, 0x80, 0xED)),
            "ev" => fill(p, &r, Color32::from_rgb(0x27, 0xAE, 0x60)),
            _ => {}
        }
        ring_edges(p, &r, Stroke::new((0.1 * scene.ppm).clamp(0.4, 1.2), Color32::WHITE));
    }
    // Too small to see a house: the ground is enough.
    if scene.ppm < 0.35 {
        return;
    }
    let mut things: Vec<(f32, Standing)> = Vec::new();
    for h in &plan.houses {
        if let Some(c) = h.ring.first().and_then(|c| to(*c)) {
            let y = h.ring.iter().filter_map(|c| to(*c)).map(|q| q.y).fold(c.y, f32::max);
            things.push((y, Standing::House(h)));
        }
    }
    for t in &plan.trees {
        if let Some(q) = to(*t) {
            things.push((q.y, Standing::Tree(*t)));
        }
    }
    for (i, (c, heading)) in plan.cars.iter().enumerate() {
        if let Some(q) = to(*c) {
            things.push((q.y, Standing::Car(i, *c, *heading)));
        }
    }
    things.retain(|(y, _)| *y > shown.min.y - 200.0 && *y < shown.max.y + 200.0);
    things.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Shadows first, all of them, so none falls on a roof.
    let shadow = Color32::from_rgba_unmultiplied(20, 30, 20, 60);
    for (_, t) in &things {
        match t {
            Standing::House(h) => {
                if let Some(r) = screen_ring(std::slice::from_ref(&h.ring), to) {
                    let off = vec2(0.45, 0.3) * ((h.walls + h.roof * 0.5) as f32 * scene.ppm * 0.6);
                    let mut s: Vec<Pos2> = r.iter().map(|q| *q + off).collect();
                    s.extend(r.iter().rev().copied());
                    convex(p, convex_hull(&s), shadow, Stroke::NONE);
                }
            }
            Standing::Tree(c) => {
                if let Some(q) = to(*c) {
                    let r = 2.0 * scene.ppm;
                    p.add(egui::Shape::ellipse_filled(q + vec2(r * 0.9, r * 0.45), vec2(r * 1.1, r * 0.6), shadow));
                }
            }
            Standing::Car(..) => {}
        }
    }
    for (_, t) in &things {
        match t {
            Standing::House(h) => toy_house(p, scene, h, &pal, to),
            Standing::Tree(c) => toy_tree(p, scene, *c, hex(pal.tree), to),
            Standing::Car(i, c, heading) => {
                let colour = if look == Look::Toy { hex(pal.roofs[i % pal.roofs.len()]) } else { hex(pal.car) };
                toy_car(p, scene, *c, *heading, colour, to);
            }
        }
    }
}

/// The convex hull of `pts` (Andrew's monotone chain).
fn convex_hull(pts: &[Pos2]) -> Vec<Pos2> {
    let mut v = pts.to_vec();
    v.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    v.dedup_by(|a, b| (*a - *b).length() < 1e-3);
    if v.len() < 3 {
        return v;
    }
    let cross = |o: Pos2, a: Pos2, b: Pos2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<Pos2> = Vec::new();
    for &q in &v {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<Pos2> = Vec::new();
    for &q in v.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// A face of a toy model, lit from the upper left: lighter the more it faces the light.
fn face(p: &egui::Painter, pts: Vec<Pos2>, base: Color32, facing: egui::Vec2) {
    let light = vec2(-0.55, -0.83);
    let k = if facing.length() > 1e-3 { facing.normalized().dot(light) } else { 0.0 };
    let c = shade(base, 0.82 + 0.22 * k);
    convex(p, pts, c, Stroke::new(0.6, shade(base, 0.62)));
}

/// A toy house: white walls and a hip (villa) or gable roof in its turn's colour, raised on the
/// screen by its height.
fn toy_house(
    p: &egui::Painter,
    scene: &Scene,
    h: &rustgis_engine::cmd::siteplan::PreviewHouse,
    pal: &rustgis_engine::cmd::siteplan::Palette,
    to: &dyn Fn(Coord) -> Option<Pos2>,
) {
    let Some(b) = screen_ring(std::slice::from_ref(&h.ring), to) else { return };
    if b.len() < 3 {
        return;
    }
    let lift = |q: Pos2, m: f64| q + scene.up * m as f32;
    let walls = hex(pal.walls);
    let roof_c = hex(pal.roofs[h.turn % pal.roofs.len()]);
    let t: Vec<Pos2> = b.iter().map(|q| lift(*q, h.walls)).collect();
    let n = b.len();
    let mid = b.iter().fold(vec2(0.0, 0.0), |m, q| m + q.to_vec2()) / n as f32;
    // The walls facing the viewer (down the screen), back ones first.
    let mut sides: Vec<(f32, usize)> = (0..n).map(|i| ((b[i].y + b[(i + 1) % n].y) / 2.0, i)).collect();
    sides.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i) in sides {
        let j = (i + 1) % n;
        let em = (b[i].to_vec2() + b[j].to_vec2()) / 2.0;
        let out = em - mid;
        if out.y < -0.01 * scene.ppm {
            continue;
        }
        face(p, vec![b[i], b[j], t[j], t[i]], walls, out);
    }
    // A door and windows on the front wall: a toy's painted details.
    if let Some(i) = (0..n).max_by(|&i, &j| (b[i].y + b[(i + 1) % n].y).total_cmp(&(b[j].y + b[(j + 1) % n].y))) {
        let j = (i + 1) % n;
        let along = b[j] - b[i];
        if along.length() > 10.0 && h.walls > 2.0 {
            let at = |u: f32, v: f32| b[i] + along * u + scene.up * (v * h.walls as f32);
            let door = Color32::from_rgb(0x8A, 0x5A, 0x3C);
            let glass = Color32::from_rgb(0x9C, 0xCB, 0xE8);
            convex(p, vec![at(0.44, 0.0), at(0.56, 0.0), at(0.56, 0.38), at(0.44, 0.38)], door, Stroke::NONE);
            for u in [0.18, 0.72] {
                for v in [0.2, 0.62] {
                    if v > 0.5 && h.walls < 5.0 {
                        continue;
                    }
                    convex(
                        p,
                        vec![at(u, v), at(u + 0.12, v), at(u + 0.12, v + 0.2), at(u, v + 0.2)],
                        glass,
                        Stroke::new(0.5, Color32::WHITE),
                    );
                }
            }
        }
    }
    // The roof: over a four-cornered house a ridge along its long way, else a pyramid.
    let top = h.walls + h.roof;
    let ground_ring: Vec<Coord> = {
        let mut r = h.ring.clone();
        while r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        r
    };
    let hip = h.roof > 0.0 && h.hip;
    if ground_ring.len() == 4 && b.len() == 4 {
        let g = &ground_ring;
        let d = |a: Coord, c: Coord| ((a.x - c.x) * scene.kx).hypot((a.y - c.y) * scene.ky);
        // A→B the long side.
        let k = if d(g[0], g[1]) >= d(g[1], g[2]) { 0 } else { 1 };
        let (a, bb, c, dd) = (g[k], g[(k + 1) % 4], g[(k + 2) % 4], g[(k + 3) % 4]);
        let (ia, ib, ic, id) = (k, (k + 1) % 4, (k + 2) % 4, (k + 3) % 4);
        let m0 = Coord::new((a.x + dd.x) / 2.0, (a.y + dd.y) / 2.0);
        let m1 = Coord::new((bb.x + c.x) / 2.0, (bb.y + c.y) / 2.0);
        let (long, short) = (d(a, bb), d(bb, c));
        let inset = if hip { (short / 2.0).min(long / 2.0 - 0.1).max(0.0) / long.max(1e-6) } else { 0.0 };
        let r0 = Coord::new(m0.x + (m1.x - m0.x) * inset, m0.y + (m1.y - m0.y) * inset);
        let r1 = Coord::new(m1.x - (m1.x - m0.x) * inset, m1.y - (m1.y - m0.y) * inset);
        let (Some(s0), Some(s1)) = (to(r0), to(r1)) else { return };
        let (q0, q1) = (lift(s0, top), lift(s1, top));
        let ridge_mid = (q0.to_vec2() + q1.to_vec2()) / 2.0;
        let mut faces: Vec<(Vec<Pos2>, Color32)> = vec![
            (vec![t[ia], t[ib], q1, q0], roof_c),
            (vec![t[ic], t[id], q0, q1], roof_c),
            (vec![t[ib], t[ic], q1], if hip { roof_c } else { walls }),
            (vec![t[id], t[ia], q0], if hip { roof_c } else { walls }),
        ];
        faces.sort_by(|x, y| {
            let cy = |f: &Vec<Pos2>| f.iter().map(|q| q.y).sum::<f32>() / f.len() as f32;
            cy(&x.0).total_cmp(&cy(&y.0))
        });
        for (f, c) in faces {
            let fm = f.iter().fold(vec2(0.0, 0.0), |m, q| m + q.to_vec2()) / f.len() as f32;
            face(p, f, c, fm - ridge_mid);
        }
    } else {
        let apex = lift(pos2(mid.x, mid.y), top);
        for i in 0..n {
            let j = (i + 1) % n;
            let fm = (t[i].to_vec2() + t[j].to_vec2()) / 2.0;
            face(p, vec![t[i], t[j], apex], roof_c, fm - apex.to_vec2());
        }
    }
}

/// A toy tree: a short trunk and a round crown, darker below and lit above, with a shine.
fn toy_tree(p: &egui::Painter, scene: &Scene, c: Coord, crown: Color32, to: &dyn Fn(Coord) -> Option<Pos2>) {
    let Some(q) = to(c) else { return };
    let r = (2.0 * scene.ppm).max(2.0);
    let trunk_top = q + scene.up * 2.2;
    p.line_segment([q, trunk_top], Stroke::new((0.5 * scene.ppm).max(1.0), Color32::from_rgb(0x7A, 0x52, 0x33)));
    let centre = q + scene.up * 3.8;
    p.circle_filled(centre, r, shade(crown, 0.78));
    p.circle_filled(centre + vec2(-0.12, -0.14) * r, r * 0.82, crown);
    p.circle_filled(centre + vec2(-0.3, -0.34) * r, r * 0.38, shade(crown, 1.25));
    p.circle_filled(centre + vec2(-0.38, -0.44) * r, r * 0.12, Color32::from_rgba_unmultiplied(255, 255, 255, 120));
}

/// A toy car: a chunky body in its colour, its glass and roof, and four wheels, facing `heading`.
fn toy_car(p: &egui::Painter, scene: &Scene, c: Coord, heading: f64, body: Color32, to: &dyn Fn(Coord) -> Option<Pos2>) {
    let (s, co) = (heading.to_radians().sin(), heading.to_radians().cos());
    // Metres across (x) and along (y, the way it faces) to the ground point.
    let at = |x: f64, y: f64, z: f64| -> Option<Pos2> {
        let (dx, dy) = (x * co + y * s, -x * s + y * co);
        to(scene.offset(c, dx, dy)).map(|q| q + scene.up * z as f32)
    };
    let quad = |w: f64, l0: f64, l1: f64, z: f64| -> Option<Vec<Pos2>> {
        Some(vec![at(-w, l0, z)?, at(w, l0, z)?, at(w, l1, z)?, at(-w, l1, z)?])
    };
    if scene.ppm < 1.2 {
        // Too small for a body and wheels: a dab of its colour.
        if let Some(q) = at(0.0, 0.0, 0.6) {
            p.circle_filled(q, (0.9 * scene.ppm).max(0.8), body);
        }
        return;
    }
    let tyre = Color32::from_rgb(0x22, 0x22, 0x26);
    for (x, y) in [(-0.85, 1.35), (0.85, 1.35), (-0.85, -1.35), (0.85, -1.35)] {
        if let Some(w) = at(x, y, 0.3) {
            p.circle_filled(w, (0.36 * scene.ppm).max(1.0), tyre);
        }
    }
    let (Some(base), Some(top), Some(glass), Some(roof)) =
        (quad(0.9, -2.2, 2.2, 0.3), quad(0.9, -2.2, 2.2, 0.9), quad(0.8, -1.45, 0.85, 1.35), quad(0.72, -1.3, 0.7, 1.45))
    else {
        return;
    };
    // The body's sides that face the viewer, then its top, its glass and roof.
    for i in 0..4 {
        let j = (i + 1) % 4;
        let e = (base[i].to_vec2() + base[j].to_vec2()) / 2.0;
        let m = base.iter().fold(vec2(0.0, 0.0), |m, q| m + q.to_vec2()) / 4.0;
        if (e - m).y >= 0.0 {
            face(p, vec![base[i], base[j], top[j], top[i]], body, e - m);
        }
    }
    convex(p, top, shade(body, 1.05), Stroke::new(0.6, shade(body, 0.6)));
    convex(p, glass, Color32::from_rgb(0x2C, 0x3E, 0x50), Stroke::NONE);
    convex(p, roof, shade(body, 1.12), Stroke::new(0.5, shade(body, 0.7)));
}

/// The live plan's counts in a pill over the outline's top, as the label pills of a site
/// analysis sheet.
fn pill(
    p: &egui::Painter,
    ui: &Ui,
    scene: &Scene,
    outline: &[Vec<Vec<Coord>>],
    to: &dyn Fn(Coord) -> Option<Pos2>,
    text: &str,
    colour: Color32,
) {
    let pts: Vec<Pos2> = outline.iter().flatten().flatten().filter_map(|c| to(*c)).collect();
    if pts.is_empty() {
        return;
    }
    let top = pts.iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
    let x = pts.iter().map(|q| q.x).sum::<f32>() / pts.len() as f32;
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, Color32::WHITE);
    let size = galley.size() + vec2(22.0, 8.0);
    let mut r = Rect::from_center_size(pos2(x, top - 18.0 - size.y / 2.0), size);
    // Kept on the map.
    let inner = scene.rect.shrink(6.0);
    r = r.translate(vec2(
        (inner.min.x - r.min.x).max(0.0) + (inner.max.x - r.max.x).min(0.0),
        (inner.min.y - r.min.y).max(0.0) + (inner.max.y - r.max.y).min(0.0),
    ));
    p.rect_filled(r.translate(vec2(0.0, 2.0)), size.y / 2.0, Color32::from_black_alpha(50));
    p.rect_filled(r, size.y / 2.0, colour);
    p.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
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

    /// The outline being drawn is planned live, with no layer made; a plan's own layers are no site.
    #[test]
    fn a_site_being_drawn_is_planned_live() {
        let mut app = RustGisApp::new(Session::new(Project::default()));
        app.run("layer.template", json!({"template": "polygons", "name": "Site"})).unwrap();
        app.ui.siteplan.site = "Site".into();
        app.session.tool = rustgis_engine::Tool::CreatePolygon;
        assert!(live_outline(&app).is_none(), "nothing drawn yet");
        for (x, y) in [(104.90, 11.55), (104.90184, 11.55), (104.90184, 11.55108), (104.90, 11.55108)] {
            app.map.add_sketch_point_for_tests(Coord::new(x, y));
        }
        let outline = live_outline(&app).unwrap();
        let before = app.session.map().layers.len();
        let plan = rustgis_engine::cmd::siteplan::preview(&outline, &params(&app.ui.siteplan)).unwrap();
        assert!(plan.totals["lots"].as_u64().unwrap() >= 60, "{}", plan.totals);
        assert!(plan.houses.iter().all(|h| h.hip), "villas have hipped roofs");
        assert_eq!(app.session.map().layers.len(), before);
        assert!(live_text(&plan).contains("lots"));
        assert!(is_plan_layer("Site lots") && is_plan_layer("A b markings") && !is_plan_layer("Site") && !is_plan_layer("Parking lots2"));
    }

    /// A concave outline is filled exactly: its triangles' areas add up to its own.
    #[test]
    fn a_concave_outline_is_cut_into_triangles() {
        let l = [pos2(0.0, 0.0), pos2(40.0, 0.0), pos2(40.0, 10.0), pos2(10.0, 10.0), pos2(10.0, 30.0), pos2(0.0, 30.0)];
        let tris = triangles(&l);
        assert_eq!(tris.len(), 4);
        let area: f32 = tris
            .iter()
            .map(|t| {
                let (a, b, c) = (l[t[0]], l[t[1]], l[t[2]]);
                ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0
            })
            .sum();
        assert!((area - 600.0).abs() < 1e-3, "{area}");
        assert_eq!(hex("#F07A2E80"), Color32::from_rgba_unmultiplied(0xF0, 0x7A, 0x2E, 0x80));
        assert_eq!(convex_hull(&[pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(0.5, 0.2), pos2(1.0, 1.0), pos2(0.0, 1.0)]).len(), 4);
    }
}
