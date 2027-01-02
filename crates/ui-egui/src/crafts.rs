//! View › Drawn and Stitched Maps: the whole map in cross-stitch, as an ink landscape, as a
//! storybook map, or with shaded terrain blended into imagery; and the light and shade put on a
//! layer's symbols.

use egui::{RichText, Ui, vec2};
use rustgis_engine::data::GeometryType;
use rustgis_engine::map::view::{Sampler, Threads};
use rustgis_engine::map::{Layer, Marker};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{Tokens, c32, rgba, semibold};

/// The window's pages.
const TABS: [(&str, &str); 4] =
    [("stitch", "Cross-Stitch"), ("landscape", "Landscape Sketch"), ("storybook", "Storybook"), ("blend", "Terrain Blend")];

/// What is chosen in the window.
pub struct State {
    open: bool,
    tab: &'static str,
    dem: String,
    mountains: String,
    forests: String,
    land: String,
    water: String,
    rivers: String,
    borders: String,
    detail: &'static str,
    whole: bool,
    height: f64,
    size: f64,
    light: f64,
    ink: egui::Color32,
}

impl Default for State {
    fn default() -> State {
        State {
            open: false,
            tab: "stitch",
            dem: String::new(),
            mountains: String::new(),
            forests: String::new(),
            land: String::new(),
            water: String::new(),
            rivers: String::new(),
            borders: String::new(),
            detail: "medium",
            whole: false,
            height: 1.0,
            size: 1.0,
            light: 300.0,
            ink: egui::Color32::from_rgb(0x20, 0x1A, 0x14),
        }
    }
}

/// Opens the window (`ui.mapCrafts`), on the page named, with the layers it can tell chosen.
pub(crate) fn open(app: &mut RustGisApp, p: &Value) {
    let m = app.session.map();
    let named = |says: &[&str], g: GeometryType| -> String {
        let hit = |l: &&Layer| {
            let n = l.name.to_lowercase();
            l.visible && !l.is_raster() && l.geometry_type() == g && says.iter().any(|s| n.contains(s))
        };
        m.layers.iter().find(hit).map(|l| l.name.clone()).unwrap_or_default()
    };
    let water = named(&["water", "lake", "tonle", "reservoir", "ទឹក", "បឹង"], GeometryType::Polygon);
    let forests = named(&["forest", "ព្រៃ"], GeometryType::Polygon);
    let rivers = named(&["river", "stream", "ទន្លេ", "ស្ទឹង"], GeometryType::Polyline);
    // The raster chosen, else one named as heights, else the first of one band.
    let of_heights = |l: &&Layer| l.raster.as_ref().and_then(|r| r.data.as_ref()).is_some_and(|d| d.bands.len() == 1);
    let says = |l: &&Layer| {
        let n = l.name.to_lowercase();
        ["dem", "srtm", "elev", "height", "terrain", "copernicus", "relief"].iter().any(|s| n.contains(s))
    };
    let dem = app
        .session
        .active_layer
        .and_then(|id| m.layer(id))
        .filter(of_heights)
        .or_else(|| m.layers.iter().filter(of_heights).find(says))
        .or_else(|| m.layers.iter().find(of_heights))
        .map(|l| l.name.clone())
        .unwrap_or_default();
    let st = &mut app.ui.crafts;
    st.open = true;
    if let Some(t) = p.get("tab").and_then(Value::as_str).and_then(|t| TABS.iter().find(|x| x.0 == t)) {
        st.tab = t.0;
    }
    (st.dem, st.water, st.forests, st.rivers) = (dem, water, forests, rivers);
}

/// The window.
pub(crate) fn window(app: &mut RustGisApp, ctx: &egui::Context) {
    if !app.ui.crafts.open {
        return;
    }
    let mut open = true;
    egui::Window::new(tl!("Drawn and Stitched Maps"))
        .id(egui::Id::unique("map_crafts"))
        .open(&mut open)
        .collapsible(true)
        .resizable(false)
        .default_width(300.0)
        .default_pos(ctx.content_rect().right_top() + vec2(-330.0, 110.0))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for (id, name) in TABS {
                    if ui.selectable_label(app.ui.crafts.tab == id, RichText::new(tl!(name)).small()).clicked() {
                        app.ui.crafts.tab = id;
                    }
                }
            });
            ui.separator();
            match app.ui.crafts.tab {
                "stitch" => stitch(app, ui),
                "blend" => blend(app, ui),
                tab => drawn(app, ui, tab == "storybook"),
            }
        });
    app.ui.crafts.open &= open;
}

fn run(app: &mut RustGisApp, id: &str, p: Value) {
    if let Err(e) = app.run_by_user(id, p) {
        app.session.notify(e, true);
    }
}

fn stitch(app: &mut RustGisApp, ui: &mut Ui) {
    let now = app.session.map().view.effects.sampler.clone();
    let mut on = now.is_some();
    if ui.checkbox(&mut on, tl!("Work the map in cross-stitch")).changed() {
        run(app, "map.sampler", json!({"on": on}));
    }
    let Some(now) = now else { return };
    egui::Grid::new("crafts_stitch").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        let l = ui.label(tl!("Threads"));
        egui::ComboBox::from_id_salt("crafts_threads")
            .selected_text(tl!(Threads::ALL.iter().find(|t| t.0 == now.threads).map_or("", |t| t.2)))
            .width(170.0)
            .show_ui(ui, |ui| {
                for (t, id, name) in Threads::ALL {
                    if ui.selectable_label(now.threads == t, tl!(name)).clicked() {
                        run(app, "map.sampler", json!({"threads": id}));
                    }
                }
            })
            .response
            .labelled_by(l.id);
        ui.end_row();
        let l = ui.label(tl!("Stitch size"));
        let mut size = now.size;
        let r =
            ui.add(egui::Slider::new(&mut size, Sampler::SIZES.0..=14.0).fixed_decimals(1).update_while_editing(false)).labelled_by(l.id);
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            run(app, "map.sampler", json!({"size": size}));
        }
        ui.end_row();
        ui.label(tl!("Cloth"));
        ui.horizontal(|ui| {
            for hex in ["#F6F0E2", "#FFFFFF", "#DCE6EC", "#E9D9B8", "#7A2230", "#22304A", "#2B2B2B"] {
                let Some(c) = rustgis_engine::map::Rgba::from_hex(hex) else { continue };
                let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, now.cloth == c, hex));
                ui.painter().rect_filled(rect, 3.0, c32(c));
                let edge = if now.cloth == c {
                    egui::Stroke::new(2.0, Tokens::get(ui.ctx()).accent)
                } else {
                    egui::Stroke::new(1.0, egui::Color32::GRAY)
                };
                ui.painter().rect_stroke(rect, 3.0, edge, egui::StrokeKind::Inside);
                if r.clicked() {
                    run(app, "map.sampler", json!({"cloth": hex}));
                }
            }
        });
        ui.end_row();
    });
}

fn blend(app: &mut RustGisApp, ui: &mut Ui) {
    let on = app.session.map().tiles.iter().any(|t| t.name.starts_with("Terrain blend"));
    for (id, name, about) in [
        ("chiffon", "Chiffon", "Pale relief tinted by the land's own colours"),
        ("bumpify", "Raised Imagery", "Satellite imagery with the terrain's shade in it, so the land stands up"),
        ("warRoom", "War Room", "Dark terrain with bright edges and deep colours"),
    ] {
        if ui.add_sized(vec2(ui.available_width(), 24.0), egui::Button::new(tl!(name))).on_hover_text(tl!(about)).clicked() {
            run(app, "map.terrainBlend", json!({"style": id}));
        }
    }
    if on && ui.button(tl!("Take It Off")).clicked() {
        run(app, "map.terrainBlend", json!({"style": "none"}));
    }
}

/// A layer to pick, or none.
fn pick(ui: &mut Ui, label: &str, id: &str, names: &[String], now: &mut String, none: &str) {
    let l = ui.label(tl!(label));
    let shown = if now.is_empty() { tl!(none).to_string() } else { now.clone() };
    egui::ComboBox::from_id_salt(("crafts", id))
        .selected_text(shown)
        .width(170.0)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(now, String::new(), tl!(none));
            for n in names {
                ui.selectable_value(now, n.clone(), n);
            }
        })
        .response
        .labelled_by(l.id);
    ui.end_row();
}

fn drawn(app: &mut RustGisApp, ui: &mut Ui, story: bool) {
    let m = app.session.map();
    let of = |f: &dyn Fn(&Layer) -> bool| -> Vec<String> { m.layers.iter().filter(|l| f(l)).map(|l| l.name.clone()).collect() };
    let rasters = of(&|l| l.raster.as_ref().and_then(|r| r.data.as_ref()).is_some_and(|d| d.bands.len() == 1));
    let polygons = of(&|l| !l.is_raster() && l.geometry_type() == GeometryType::Polygon);
    let lines = of(&|l| !l.is_raster() && l.geometry_type() == GeometryType::Polyline);
    let either = of(&|l| !l.is_raster() && matches!(l.geometry_type(), GeometryType::Polygon | GeometryType::Polyline));
    let st = &mut app.ui.crafts;
    egui::Grid::new("crafts_drawn").num_columns(2).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
        pick(ui, "Heights (DEM)", "dem", &rasters, &mut st.dem, "None");
        if story {
            pick(ui, "Mountain areas", "mountains", &polygons, &mut st.mountains, "None");
            pick(ui, "Forests", "forests", &polygons, &mut st.forests, "None");
            pick(ui, "Land (sea outside)", "land", &polygons, &mut st.land, "None");
        }
        pick(ui, "Lakes and water", "water", &polygons, &mut st.water, "None");
        if story {
            pick(ui, "Rivers", "rivers", &lines, &mut st.rivers, "None");
        }
        pick(ui, "Borders", "borders", &either, &mut st.borders, "None");
        ui.label(tl!("Strokes"));
        ui.horizontal(|ui| {
            for (id, name) in [("fine", "Fine"), ("medium", "Medium"), ("bold", "Bold")] {
                ui.selectable_value(&mut st.detail, id, tl!(name));
            }
        });
        ui.end_row();
        if story {
            let l = ui.label(tl!("Size of drawings"));
            ui.add(egui::Slider::new(&mut st.size, 0.4..=3.0).fixed_decimals(1)).labelled_by(l.id);
        } else {
            let l = ui.label(tl!("Mountain height"));
            ui.add(egui::Slider::new(&mut st.height, 0.0..=3.0).fixed_decimals(1)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tl!("Light from"));
            ui.add(egui::Slider::new(&mut st.light, 0.0..=359.0).fixed_decimals(0).suffix("°")).labelled_by(l.id);
        }
        ui.end_row();
        ui.label(tl!("Ink"));
        crate::widgets::color_button(ui, &mut st.ink);
        ui.end_row();
        ui.label(tl!("Draw"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut st.whole, false, tl!("The view"));
            ui.selectable_value(&mut st.whole, true, tl!("Whole layer"));
        });
        ui.end_row();
    });
    let ready =
        if story { [&st.dem, &st.mountains, &st.forests, &st.land, &st.water].iter().any(|n| !n.is_empty()) } else { !st.dem.is_empty() };
    if !ready {
        ui.label(RichText::new(tl!("Add an elevation raster (DEM) first")).small().weak());
    }
    if !ui.add_enabled(ready, egui::Button::new(RichText::new(tl!("Draw the Map")).strong())).clicked() {
        return;
    }
    let mut p = json!({"extent": if st.whole { "layer" } else { "view" }, "detail": st.detail, "ink": rgba(st.ink).with_alpha(255).hex()});
    // Water is said even when it is none, for no other to be taken.
    p["water"] = if st.water.is_empty() { Value::Null } else { json!(st.water) };
    let mut give = |k: &str, v: &str| {
        if !v.is_empty() {
            p[k] = json!(v);
        }
    };
    give("borders", &st.borders);
    let id = if story {
        give("dem", &st.dem);
        give("mountains", &st.mountains);
        give("land", &st.land);
        give("rivers", &st.rivers);
        p["forests"] = if st.forests.is_empty() { Value::Null } else { json!(st.forests) };
        p["size"] = json!(st.size);
        "map.storybook"
    } else {
        give("layer", &st.dem);
        p["height"] = json!(st.height);
        p["light"] = json!(st.light);
        "raster.landscapeSketch"
    };
    run(app, id, p);
}

/// The Light and Shade section of a point or polygon layer's styling.
pub(crate) fn section(app: &mut RustGisApp, ui: &mut Ui, l: &Layer) {
    let points = l.geometry_type() == GeometryType::Point;
    let on = points && l.renderer.base_symbol().marker == Marker::Scale;
    let styles: &[(&str, &str)] = if points {
        &[("scales", "Glossy hexagons"), ("none", "None")]
    } else {
        &[
            ("gloss", "Gloss"),
            ("scales", "Scales"),
            ("innerShadow", "Inner shadow"),
            ("innerGlow", "Inner glow"),
            ("rim", "Rim"),
            ("none", "None"),
        ]
    };
    egui::CollapsingHeader::new(RichText::new(tl!("Light and Shade")).font(semibold(12.5)))
        .id_salt(("light_shade", l.id))
        .default_open(on)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for (id, name) in styles {
                    if ui.small_button(tl!(*name)).clicked() {
                        run(app, "layer.lightShade", json!({"layer": l.id, "style": id}));
                    }
                }
            });
        });
}
