//! The map's right-click menu: the clicked coordinate (a click copies it), what can be made
//! there, quick actions on the place, Quick Analysis tools run there, and the place in Google Maps or Google Earth.

use egui::Ui;
use rustgis_engine::data::GeometryType;
use rustgis_engine::geom::Coord;
use serde_json::json;

use crate::coordreadout::MapSystem;
use crate::widgets::{menu_row, submenu_row};
use crate::{CoordReadout, RustGisApp, i18n};

/// Decimal places of the coordinates shown, copied and sent to Google (~0.1 m).
const PRECISION: usize = 6;

/// Viewshed radii in metres: small enough to stay interactive.
const VIEWSHED_RADII: [f64; 3] = [2000.0, 5000.0, 15000.0];

/// The Buffer tool's distances on offer, in the units the Directions pane uses.
fn buffer_presets(imperial: bool) -> [(f64, &'static str); 3] {
    if imperial { [(0.25, "Miles"), (1.0, "Miles"), (5.0, "Miles")] } else { [(500.0, "Meters"), (1.0, "Kilometers"), (5.0, "Kilometers")] }
}

/// A distance with its unit's abbreviation ("500 m", "0.25 mi").
fn distance_label(d: f64, units: &str) -> String {
    let unit = match units {
        "Miles" => "mi",
        "Meters" => "m",
        _ => "km",
    };
    format!("{} {unit}", trim(d))
}

/// A viewshed radius in the units the Directions pane uses ("5 km", "3.1 mi").
fn radius_label(m: f64, imperial: bool) -> String {
    if imperial {
        format!("{} mi", trim((m / 1609.344 * 10.0).round() / 10.0))
    } else if m >= 1000.0 {
        format!("{} km", trim((m / 100.0).round() / 10.0))
    } else {
        format!("{} m", trim(m.round()))
    }
}

/// A number without trailing zeros (`1`, `0.25`).
fn trim(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "lat, lon", as Google Maps writes a place.
fn lat_lon(c: Coord) -> String {
    format!("{:.p$}, {:.p$}", c.y, c.x, p = PRECISION)
}

/// The coordinate row: the text it shows and copies, in the readout's format, and whether it fell
/// back from it. Decimal degrees are `lat, lon` ([`lat_lon`]); north of 84° N and south of 80° S
/// UTM and MGRS give UPS (`north …`, `Z …`); on another body's map (`earth` false) they fall back
/// to latitude and longitude (and the row's hover text says why). Map coordinates are the map's
/// own system's (`map`), followed by its name so the copy says which system they are in
/// (`2600173 mE  1200272 mN  EPSG:2056`); without one (the globe, another body) they are latitude
/// and longitude, and where the system doesn't reach they fall back to them. Layer coordinates are
/// the active layer's projected system's alike (latitude and longitude without one).
fn coordinate_row(c: Coord, f: CoordReadout, earth: bool, map: Option<&MapSystem>) -> (String, bool) {
    match (f, map) {
        (CoordReadout::Decimal, _) | (CoordReadout::Map | CoordReadout::Layer, None) => (lat_lon(c), false),
        (CoordReadout::Map | CoordReadout::Layer, Some(m)) => match f.format(c, earth, map) {
            Some(text) => (format!("{text}  {}", m.name()), false),
            None => (lat_lon(c), true),
        },
        _ => match f.format(c, earth, map) {
            Some(text) => (text, false),
            None => (lat_lon(c), true),
        },
    }
}

/// The place as a GeoJSON point feature.
fn point_geojson(c: Coord) -> String {
    let f = json!({"type": "Feature", "geometry": {"type": "Point", "coordinates": [c.x, c.y]}, "properties": {}});
    serde_json::to_string_pretty(&f).unwrap_or_default()
}

/// A longitude within ±180 (a view can run past the antimeridian).
pub(crate) fn wrap_lon(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// The web map zoom level showing `ground_res` metres per pixel at latitude `lat`.
fn web_zoom(ground_res: f64, lat: f64) -> f64 {
    let z = (156_543.033_92 * lat.to_radians().cos().abs() / ground_res).log2();
    if z.is_finite() { z } else { 12.0 }
}

/// Google Maps with a pin on the place, at zoom `zoom`.
fn google_maps_url(c: Coord, zoom: f64) -> String {
    let (lat, lon) = (format!("{:.p$}", c.y.clamp(-90.0, 90.0), p = PRECISION), format!("{:.p$}", wrap_lon(c.x), p = PRECISION));
    format!("https://www.google.com/maps/place/{lat},{lon}/@{lat},{lon},{}z", trim(zoom.clamp(2.0, 21.0)))
}

/// Google Earth on the web looking down on the place from the height zoom `zoom` shows.
fn google_earth_url(c: Coord, zoom: f64) -> String {
    let lat = c.y.clamp(-90.0, 90.0);
    let distance = (248_500_000.0 * lat.to_radians().cos() / 2f64.powf(zoom)).clamp(150.0, 65_000_000.0).round();
    format!("https://earth.google.com/web/@{lat:.p$},{:.p$},0a,{distance}d,35y,0h,0t,0r", wrap_lon(c.x), p = PRECISION)
}

/// The elevation raster for a viewshed: the active layer when it is a one-band raster, else the
/// first one-band raster.
fn elevation_layer(app: &RustGisApp) -> Option<String> {
    let map = app.session.map();
    let one_band = |l: &&rustgis_engine::map::Layer| l.raster.as_ref().and_then(|r| r.data.as_ref()).is_some_and(|d| d.band_count() == 1);
    let active = app.session.active_layer.and_then(|id| map.layer(id)).filter(one_band);
    active.or_else(|| map.layers.iter().find(one_band)).map(|l| l.name.clone())
}

/// The clicked place as the commands take it: on a world copy past the antimeridian, the same
/// place within ±180.
fn place(c: Coord) -> Coord {
    Coord::new(wrap_lon(c.x), c.y)
}

/// Runs a menu action; a failure shows in the status bar (the menu closes either way).
fn run(app: &mut RustGisApp, id: &str, params: serde_json::Value) {
    if let Err(e) = app.run(id, params) {
        app.session.notify(e, true);
    }
}

/// The menu for the place `c` that was right-clicked.
pub fn show(app: &mut RustGisApp, ui: &mut Ui, c: Coord) {
    let c = place(c);
    ui.set_min_width(240.0);
    crate::shapeconvert::menu(app, ui);
    let format = app.map.coord_format;
    let earth = app.session.map().body().is_earth();
    let system = format.system(app.session.map(), app.session.active_layer);
    let (coords, fell_back) = coordinate_row(c, format, earth, system.as_ref());
    let hover = if fell_back && format == CoordReadout::Map {
        tl!("Copy coordinates to the clipboard. The map's coordinate system doesn't reach here, so latitude and longitude are copied")
            .to_string()
    } else if fell_back && format == CoordReadout::Layer {
        tl!("Copy coordinates to the clipboard. The active layer's coordinate system doesn't reach here, so latitude and longitude are copied")
            .to_string()
    } else if fell_back && !earth {
        i18n::fmt(
            "Copy coordinates to the clipboard. {format} is a grid of the Earth, so latitude and longitude are copied",
            &[("format", format.label())],
        )
    } else {
        tl!("Copy coordinates to the clipboard").to_string()
    };
    if menu_row(ui, "locate", &coords, "", true).on_hover_text(hover).clicked() {
        ui.ctx().copy_text(coords);
        ui.close();
    }
    ui.separator();
    if let Some((layer, row)) = app.map.menu_text {
        if menu_row(ui, "g_text", tl!("Edit Text…"), "", true).clicked() {
            if let Err(e) = crate::graphicformat::edit(app, layer, row) {
                app.session.notify(e, true);
            }
            ui.close();
        }
        ui.separator();
    }
    submenu_row(ui, "point_tool", tl!("Create Here"), |ui| create_here(app, ui, c));
    if crate::coordwindow::selected(app).is_some()
        && menu_row(ui, "vertices", tl!("Edit Coordinates…"), "", true)
            .on_hover_text(tl!("The selected feature's nodes, each to be typed"))
            .clicked()
    {
        if let Err(e) = crate::coordwindow::open(app, None, None) {
            app.session.notify(e, true);
        }
        ui.close();
    }
    if menu_row(ui, "identify", tl!("What's Here"), "", true).on_hover_text(tl!("What the layers hold at this place")).clicked() {
        crate::mapview::identify_at(app, c);
        if app.map.popup.is_none() {
            app.session.notify(tl!("No layer has anything here"), false);
        }
        ui.close();
    }
    if menu_row(ui, "measure", tl!("Measure From Here"), "", true).clicked() {
        draw_from(app, "measure", c);
        ui.close();
    }
    ui.separator();
    if menu_row(ui, "copy", tl!("Copy As GeoJSON"), "", true).clicked() {
        ui.ctx().copy_text(point_geojson(c));
        ui.close();
    }
    if menu_row(ui, "goto_xy", tl!("Center Map Here"), "", true).clicked() {
        run(app, "map.goToXY", json!({"lon": c.x, "lat": c.y}));
        ui.close();
    }
    if menu_row(ui, "zoom_in", tl!("Zoom In Here"), "", true).clicked() {
        let scale = app.session.map().scale() / 2.0;
        run(app, "map.goToXY", json!({"lon": c.x, "lat": c.y, "scale": scale}));
        ui.close();
    }
    submenu_row(ui, "directions", tl!("Directions"), |ui| {
        for (label, at) in [("Directions To Here", None), ("Directions From Here", Some(0))] {
            if menu_row(ui, "directions", tl!(label), "", true).clicked() {
                crate::navui::seed(app, at, c);
                ui.close();
            }
        }
    });
    ui.separator();
    submenu_row(ui, "tools", tl!("Quick Analysis"), |ui| quick_analysis(app, ui, c));
    ui.separator();
    if menu_row(ui, "add_data", tl!("Add Data…"), "", true).clicked() {
        run(app, "ui.addData", serde_json::Value::Null);
        ui.close();
    }
    submenu_row(ui, "basemap", tl!("Basemap"), |ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            let now = crate::panes::basemap_name(app);
            crate::panes::basemap_menu(app, ui, &now);
        });
    });
    ui.separator();
    let zoom = web_zoom(app.session.map().ground_res(), app.session.map().center_lonlat().y);
    if menu_row(ui, "map", tl!("View In Google Maps"), "", true).clicked() {
        app.ui.open_url = Some(google_maps_url(c, zoom));
        ui.close();
    }
    if app.session.map().body().is_earth() {
        submenu_row(ui, "g_person", tl!("Street View Here"), |ui| {
            if menu_row(ui, "", tl!("Google Street View"), "", true).clicked() {
                app.ui.open_url = Some(crate::streetview::google_url(c));
                ui.close();
            }
            if menu_row(ui, "", "Mapillary", "", true).clicked() {
                app.ui.open_url = Some(crate::streetview::mapillary_url(c));
                ui.close();
            }
            if menu_row(ui, "", tl!("Where there are pictures…"), "", true).clicked() {
                run(app, "ui.dialog", json!({"name": "streetView"}));
                ui.close();
            }
        });
    }
    if menu_row(ui, "globe_view", tl!("View In Google Earth"), "", true).clicked() {
        app.ui.open_url = Some(google_earth_url(c, zoom));
        ui.close();
    }
}

/// The plots of a field survey: a side's length, metres.
const PLOTS: [f64; 5] = [10.0, 20.0, 30.0, 50.0, 100.0];
/// The layer the plots are kept in.
const PLOT_LAYER: &str = "Sample Plots";

/// The active layer, when a new shape of kind `of` can be drawn in it.
fn drawn_in(app: &RustGisApp, of: GeometryType) -> Option<(u32, String)> {
    let l = app.session.active_layer.and_then(|id| app.session.map().layer(id))?;
    rustgis_engine::cmd::edit::accepts_drawing(l, of).then(|| (l.id, l.name.clone()))
}

/// Turns editing on, which adding a shape needs.
fn editing(app: &mut RustGisApp) {
    if !app.session.map().editing.settings.enabled {
        run(app, "edit.enable", json!({"on": true}));
    }
}

/// Takes a drawing tool up with its first point at `c`.
fn draw_from(app: &mut RustGisApp, tool: &str, c: Coord) {
    if let Err(e) = app.run("tool.set", json!({"tool": tool})) {
        app.session.notify(e, true);
        return;
    }
    app.map.start_sketch(c);
}

/// Takes up the tool that draws a line or an area: in the active layer where it is one, else in a
/// new one.
pub(crate) fn take_up(app: &mut RustGisApp, of: GeometryType) -> Result<(), String> {
    let (template, tool) = if of == GeometryType::Polyline { ("lines", "createLine") } else { ("polygons", "createPolygon") };
    if drawn_in(app, of).is_none() {
        app.run("layer.template", json!({"template": template}))?;
    }
    editing(app);
    app.run("tool.set", json!({"tool": tool})).map(|_| ())
}

/// A line or an area drawn from `c` on.
fn draw_feature(app: &mut RustGisApp, of: GeometryType, c: Coord) {
    match take_up(app, of) {
        Ok(()) => app.map.start_sketch(c),
        Err(e) => app.session.notify(e, true),
    }
}

/// The corners of a square `side` metres across about `c`, its sides north and east.
fn square(c: Coord, side: f64) -> Vec<[f64; 2]> {
    // Metres to a degree at this latitude (WGS 84).
    let lat = c.y.to_radians();
    let north = 111_132.92 - 559.82 * (2.0 * lat).cos() + 1.175 * (4.0 * lat).cos();
    let east = (111_412.84 * lat.cos() - 93.5 * (3.0 * lat).cos()).max(1.0);
    let (x, y) = (side / 2.0 / east, side / 2.0 / north);
    [(-x, -y), (x, -y), (x, y), (-x, y), (-x, -y)].iter().map(|d| [c.x + d.0, c.y + d.1]).collect()
}

/// A square plot about `c`, numbered on in the Sample Plots layer.
fn plot(app: &mut RustGisApp, c: Coord, side: f64) -> Result<(), String> {
    let layer = match app.session.map().layer_by_name(PLOT_LAYER) {
        Some(l) if rustgis_engine::cmd::edit::accepts_drawing(l, GeometryType::Polygon) => json!(l.id),
        _ => {
            let fields = json!([
                {"name": "plot", "type": "integer", "alias": "Plot"},
                {"name": "side_m", "type": "double", "alias": "Side (m)"},
                {"name": "area_m2", "type": "double", "alias": "Area (m²)"},
                {"name": "notes", "type": "text", "alias": "Notes"}
            ]);
            app.run("layer.create", json!({"name": PLOT_LAYER, "geometry": "polygon", "fields": fields}))?["layer"].clone()
        }
    };
    editing(app);
    let n = layer.as_u64().and_then(|id| app.session.map().layer(u32::try_from(id).ok()?)).map_or(0, |l| l.dataset.features.len());
    let shape = json!({"type": "Polygon", "coordinates": [square(c, side)]});
    let attributes = json!({"plot": n + 1, "side_m": side, "area_m2": side * side});
    app.run("edit.addFeature", json!({"layer": layer, "geometry": shape, "attributes": attributes})).map(|_| ())
}

/// Create Here: a point, a line or an area from this place on, a sample plot, a text, a new layer,
/// the copied features and a bookmark.
fn create_here(app: &mut RustGisApp, ui: &mut Ui, c: Coord) {
    ui.set_min_width(210.0);
    for (icon, of, new, into) in [
        ("point_tool", GeometryType::Point, "Point", "Point in {layer}"),
        ("line_tool", GeometryType::Polyline, "Line From Here", "Line in {layer}"),
        ("polygon_tool", GeometryType::Polygon, "Polygon From Here", "Polygon in {layer}"),
    ] {
        let layer = drawn_in(app, of);
        let label = layer.as_ref().map_or_else(|| tl!(new).to_string(), |l| i18n::fmt(into, &[("layer", &l.1)]));
        let r = menu_row(ui, icon, &label, "", true);
        let r = if layer.is_none() { r.on_hover_text(tl!("In a new layer; choose a layer in Layers to draw in that one")) } else { r };
        if r.clicked() {
            if of == GeometryType::Point {
                editing(app);
                run(app, "edit.addPoint", json!({"x": c.x, "y": c.y}));
            } else {
                draw_feature(app, of, c);
            }
            ui.close();
        }
    }
    if menu_row(ui, "goto_xy", tl!("By Coordinates…"), "", true)
        .on_hover_text(tl!("Type where a point, or each node of a line or polygon, is"))
        .clicked()
    {
        if let Err(e) = crate::coordwindow::open(app, Some(GeometryType::Point), Some(c)) {
            app.session.notify(e, true);
        }
        ui.close();
    }
    submenu_row(ui, "g_rect", tl!("Sample Plot"), |ui| {
        ui.set_min_width(130.0);
        for side in PLOTS {
            let label = if side == 100.0 { "100 × 100 m (1 ha)".to_string() } else { format!("{side} × {side} m") };
            if menu_row(ui, "", &label, "", true).clicked() {
                if let Err(e) = plot(app, c, side) {
                    app.session.notify(e, true);
                }
                ui.close();
            }
        }
    });
    if menu_row(ui, "g_text", tl!("Text"), "", true).clicked() {
        let text = app.ui.dynamic_text;
        if let Err(e) = crate::graphicformat::place(app, c.x, c.y, text) {
            app.session.notify(e, true);
        }
        ui.close();
    }
    ui.separator();
    if menu_row(ui, "polygon_layer", tl!("New Layer…"), "", true)
        .on_hover_text(tl!("Choose its shapes, fields, coordinate system and file"))
        .clicked()
    {
        crate::newlayer::open(app, "");
        ui.close();
    }
    if menu_row(ui, "paste", tl!("Paste Features"), "", app.session.clipboard.is_some()).clicked() {
        run(app, "edit.paste", serde_json::Value::Null);
        ui.close();
    }
    if menu_row(ui, "bookmark_new", tl!("Bookmark This View"), "", true).clicked() {
        run(app, "bookmark.add", json!({}));
        ui.close();
    }
}

/// A viewshed of `radius` metres from `c` on `dem`, reading the ground as the Workflows pane's
/// Ground heights says (`bilinear`): the pane its progress shows in.
fn viewshed_here(bilinear: bool, dem: &str, c: Coord, radius: f64, name: &str) -> serde_json::Value {
    let mut p = json!({"layer": dem, "lon": c.x, "lat": c.y, "radius": radius, "name": name});
    if bilinear {
        p["heights"] = json!("bilinear");
    }
    p
}

/// Quick Analysis: the Buffer tool at a few distances, a viewshed and a line of sight on an
/// elevation raster in the map, and the Buffer tool's own pane.
fn quick_analysis(app: &mut RustGisApp, ui: &mut Ui, c: Coord) {
    ui.set_min_width(220.0);
    crate::navui::load(app);
    let imperial = app.ui.nav.imperial;
    for (d, units) in buffer_presets(imperial) {
        let dist = distance_label(d, units);
        if menu_row(ui, "buffer", &i18n::fmt("Buffer {distance} Here", &[("distance", &dist)]), "", true).clicked() {
            let name = i18n::fmt("Buffer {distance}", &[("distance", &dist)]);
            run(app, "gp.bufferPoint", json!({"lon": c.x, "lat": c.y, "distance": d, "units": units, "name": name}));
            ui.close();
        }
    }
    ui.separator();
    let dem = elevation_layer(app);
    let why = tl!("Add an elevation raster to the map first");
    for r in VIEWSHED_RADII {
        let radius = radius_label(r, imperial);
        let resp = menu_row(ui, "eye", &i18n::fmt("Viewshed {radius} Here", &[("radius", &radius)]), "", dem.is_some());
        if resp.clicked()
            && let Some(dem) = &dem
        {
            let name = i18n::fmt("Viewshed {radius}", &[("radius", &radius)]);
            // In the background on the desktop, its progress and Cancel in the Workflows pane.
            let p = viewshed_here(app.workflow.bilinear, dem, c, r, &name);
            crate::analysispane::run_elsewhere(app, "visibility", "analysis.viewshed", p);
            ui.close();
        }
        resp.on_disabled_hover_text(why);
    }
    let resp = menu_row(ui, "line_tool", tl!("Line Of Sight From Here"), "", dem.is_some());
    if resp.clicked()
        && let Some(dem) = dem
    {
        // The Line Of Sight workflow with this observer; the next map click is the target.
        run(app, "ui.pane.workflows", json!({"section": "lineOfSight"}));
        app.workflow.layer = dem;
        app.workflow.pick = Some(crate::analysispane::Pick { purpose: "los", needed: 2, points: vec![c] });
        ui.close();
    }
    resp.on_disabled_hover_text(why);
    ui.separator();
    if menu_row(ui, "geoprocessing", tl!("Open In Geoprocessing…"), "", true).clicked() {
        run(app, "ui.gp.open", json!({"tool": "buffer"}));
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Create Here makes a layer when the active one isn't of the shape, and draws in it after.
    #[test]
    fn shapes_are_made_where_clicked() {
        let mut app = RustGisApp::with_sample();
        app.run("project.new", serde_json::Value::Null).unwrap();
        let c = Coord::new(104.9, 11.56);
        assert_eq!(drawn_in(&app, GeometryType::Polyline), None);
        draw_feature(&mut app, GeometryType::Polyline, c);
        assert_eq!(app.session.tool, rustgis_engine::Tool::CreateLine);
        assert_eq!(app.map.sketch_len(), 1);
        assert_eq!(drawn_in(&app, GeometryType::Polyline).map(|l| l.1), Some("Lines".to_string()));
        draw_feature(&mut app, GeometryType::Polyline, c);
        assert_eq!((app.session.map().layers.len(), app.map.sketch_len()), (1, 1));
        // Plots are numbered in one layer, and as large as they say.
        plot(&mut app, c, 100.0).unwrap();
        plot(&mut app, Coord::new(104.91, 11.56), 20.0).unwrap();
        let l = app.session.map().layer_by_name(PLOT_LAYER).unwrap();
        assert_eq!(l.dataset.features.len(), 2);
        let q = square(c, 100.0);
        let across = rustgis_engine::geom::wgs84_distance_m(Coord::new(q[0][0], q[0][1]), Coord::new(q[1][0], q[1][1]));
        assert!((across - 100.0).abs() < 0.1, "{across}");
    }

    /// Viewshed N km Here reads the ground between cells when the Workflows pane, where its
    /// progress shows, is set to.
    #[test]
    fn a_viewshed_here_reads_the_ground_as_the_workflows_pane_says() {
        let c = Coord::new(8.5, 47.4);
        let nearest = viewshed_here(false, "dem", c, 2000.0, "Viewshed 2 km");
        assert_eq!(nearest, json!({"layer": "dem", "lon": 8.5, "lat": 47.4, "radius": 2000.0, "name": "Viewshed 2 km"}));
        assert_eq!(viewshed_here(true, "dem", c, 2000.0, "Viewshed 2 km")["heights"], json!("bilinear"));
    }

    /// A place on a world copy reaches the commands within ±180 (they refuse it otherwise), and
    /// a failed action shows in the status bar instead of doing nothing.
    #[test]
    fn world_copies_wrap_and_failures_show() {
        let c = place(Coord::new(-83.9207 + 360.0, 35.9606));
        assert!((c.x - -83.9207).abs() < 1e-9 && (c.y - 35.9606).abs() < 1e-9);
        let mut app = RustGisApp::with_sample();
        assert!(app.run("gp.bufferPoint", json!({"lon": c.x, "lat": c.y, "distance": 500.0, "units": "Meters"})).is_ok());
        let before = app.session.notices.len();
        run(&mut app, "map.goToXY", json!({"lon": 500.0, "lat": 0.0}));
        assert!(app.session.notices.get(before..).is_some_and(|n| n.iter().any(|n| n.error)), "the error is shown");
    }

    #[test]
    fn labels_and_links() {
        assert_eq!(distance_label(0.25, "Miles"), "0.25 mi");
        assert_eq!(distance_label(500.0, "Meters"), "500 m");
        assert_eq!(radius_label(15000.0, false), "15 km");
        assert_eq!(radius_label(5000.0, true), "3.1 mi");
        let c = Coord::new(-83.9207, 35.9606);
        assert_eq!(lat_lon(c), "35.960600, -83.920700");
        assert_eq!(
            google_maps_url(Coord::new(c.x + 360.0, c.y), 12.0),
            "https://www.google.com/maps/place/35.960600,-83.920700/@35.960600,-83.920700,12z"
        );
        assert!(google_earth_url(c, 30.0).ends_with(",0a,150d,35y,0h,0t,0r"));
        assert!((web_zoom(156_543.033_92, 0.0)).abs() < 1e-9);
        assert!(point_geojson(c).contains("\"Point\""));
    }

    #[test]
    fn the_coordinate_row_copies_the_chosen_format() {
        let p = Coord::new(44.4, 33.3);
        assert_eq!(coordinate_row(p, CoordReadout::Decimal, true, None), ("33.300000, 44.400000".into(), false));
        assert_eq!(coordinate_row(p, CoordReadout::Dms, true, None), ("44°24′00.0″ E  33°18′00.0″ N".into(), false));
        assert_eq!(coordinate_row(p, CoordReadout::Utm, true, None), ("38north 444141 3684706".into(), false));
        assert_eq!(coordinate_row(p, CoordReadout::Mgrs, true, None), ("38S MB 44140 84706".into(), false));
        // What is copied as UTM or MGRS is found again by the search box, in both hemispheres.
        for q in [p, Coord::new(-58.4, -34.6), Coord::new(151.2, -33.87), Coord::new(3.0, -1e-7), Coord::new(-21.9, 64.15)] {
            for f in [CoordReadout::Utm, CoordReadout::Mgrs] {
                let (text, fell_back) = coordinate_row(q, f, true, None);
                assert!(!fell_back, "{text}");
                let at = rustgis_engine::cmd::search::read_grid_reference(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
                assert!((at.x - q.x).abs() < 1e-4 && (at.y - q.y).abs() < 1e-4, "{text} {at:?}");
            }
        }
        // Where UTM has no zone, the row gives UPS (`north …`, `Z …`), which reads back too.
        let pole = Coord::new(10.0, 86.0);
        for f in [CoordReadout::Utm, CoordReadout::Mgrs] {
            let (text, fell_back) = coordinate_row(pole, f, true, None);
            assert!(!fell_back && (text.starts_with("north ") || text.starts_with("Z ")), "{f:?}: {text}");
            let at = rustgis_engine::cmd::search::read_grid_reference(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert!((at.x - pole.x).abs() < 1e-3 && (at.y - pole.y).abs() < 1e-4, "{text} {at:?}");
            // On another body's map the row falls back to latitude and longitude (and says so):
            // UTM, MGRS and UPS are the Earth's grids.
            assert_eq!(coordinate_row(p, f, false, None), ("33.300000, 44.400000".into(), true), "{f:?}");
        }
        assert!(!coordinate_row(pole, CoordReadout::Dms, true, None).1);
        assert_eq!(coordinate_row(p, CoordReadout::Dms, false, None), coordinate_row(p, CoordReadout::Dms, true, None));
        // Map coordinates: the map's own system's, and latitude and longitude without one (the
        // globe, another body) or where the system doesn't reach (said in the row's hover text).
        let merc = MapSystem::new(rustgis_engine::map::projection::Flat::Mercator, 1000.0, "Web Mercator");
        assert_eq!(coordinate_row(Coord::new(0.0, 0.0), CoordReadout::Map, true, Some(&merc)), ("0 mE  0 mN  Web Mercator".into(), false));
        assert_eq!(coordinate_row(p, CoordReadout::Map, true, None), ("33.300000, 44.400000".into(), false));
        let lv95 = MapSystem::new(
            rustgis_engine::map::projection::Flat::of(&rustgis_engine::map::Projection::Custom("EPSG:2056".into())),
            1.0,
            "EPSG:2056",
        );
        let (bern, _) = coordinate_row(Coord::new(7.4386, 46.9511), CoordReadout::Map, true, Some(&lv95));
        assert!(bern.starts_with("2599") && bern.ends_with(" mN  EPSG:2056"), "{bern}");
        let far = Coord::new(-150.0, -60.0);
        assert_eq!(coordinate_row(far, CoordReadout::Map, true, Some(&lv95)), ("-60.000000, -150.000000".into(), true));
    }

    /// Layer coordinates copy the active layer's projected system's easting and northing with its
    /// code, as Go To XY reads them back, and latitude and longitude without such a layer.
    #[test]
    fn the_layer_row_copies_the_layers_system_by_its_code() {
        use rustgis_engine::data::{Dataset, GeometryType, raster::Crs};
        let mut s = rustgis_engine::Session::new(rustgis_engine::Project::default());
        let mut ds = Dataset::new("laea", GeometryType::Point, Vec::new());
        ds.crs = Some(Crs::from_epsg(3035).unwrap());
        let id = s.map_mut().add_dataset(ds);
        let p = Coord::new(15.3, 49.85);
        let laea = CoordReadout::Layer.system(s.map(), Some(id));
        let (row, fell_back) = coordinate_row(p, CoordReadout::Layer, true, laea.as_ref());
        assert!(!fell_back && row.ends_with(" mN  EPSG:3035"), "{row}");
        // The copy is a position Go To XY reads, at the same place.
        s.run("map.goToXY", &serde_json::json!({"position": row})).unwrap();
        let c = s.map().center_lonlat();
        assert!((c.x - 15.3).abs() < 1e-4 && (c.y - 49.85).abs() < 1e-4, "{row}: {c:?}");
        // No layer active: latitude and longitude.
        assert_eq!(coordinate_row(p, CoordReadout::Layer, true, CoordReadout::Layer.system(s.map(), None).as_ref()), (lat_lon(p), false));
    }
}
