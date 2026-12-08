//! The QGIS layout's Browser panel, as QGIS's: a toolbar (Add Folder, Refresh, Collapse All, a
//! filter) over a tree of Favorites (the project's folder connections), Spatial Bookmarks,
//! Project Home, Home and the file system's roots on the desktop; the folders the browser was
//! let read in the web app (Chrome, Edge); XYZ Tiles; and the project's maps and layouts.
//! Folders open in place; a double-click adds a file (a Shapefile by its `.shp`, its parts read
//! from beside it) or opens a project. A file that holds several layers (a zip, a KMZ or KML, a
//! GPX, a GeoPackage, a File Geodatabase, a DXF drawing, a spreadsheet) opens in place too, as in
//! QGIS, listing its layers (read off the frame); a double-click adds one.

use std::collections::HashMap;

use egui::{Sense, Ui, vec2};
use serde_json::json;

use crate::theme::{Tokens, regular};
use crate::{RustGisApp, Slot, icons};

/// The Browser panel's own state.
#[derive(Default)]
pub struct State {
    /// The web app's connected folders, and the answer being waited for (on start, or a pick).
    pub folders: Vec<(u32, String)>,
    pub folders_slot: Option<Slot<Result<Vec<(u32, String)>, String>>>,
    pub folders_asked: bool,
    /// The web app's folder listings, by (folder, path), as they arrive.
    pub listings: HashMap<(u32, String), Slot<Result<Vec<(String, bool)>, String>>>,
    /// Bumped by Collapse All (every node shut) and Refresh (listings read again).
    pub generation: u32,
    pub filter: String,
    /// The layers of the files that hold several, by path: each layer's name and the icon it is
    /// drawn with, as their listings arrive (desktop).
    pub contents: HashMap<std::path::PathBuf, Slot<Result<Vec<(String, &'static str)>, String>>>,
    /// The file (and the layer in it) picked with a click, whose properties show under the tree,
    /// as QGIS's Browser shows them: its layers' kind, features, coordinate system, extent and
    /// fields, read off the frame.
    pub selected: Option<(std::path::PathBuf, Option<String>)>,
    /// Each vector file's icon by the geometry it holds (point, line, polygon, table), read from
    /// its header once (desktop).
    pub geometry_icons: HashMap<std::path::PathBuf, &'static str>,
    pub preview: Option<Slot<Result<serde_json::Value, String>>>,
    /// The web app's multi-layer files, by (folder, path): their bytes as they arrive, and the
    /// layers read from them (each name and icon).
    pub web_files: HashMap<(u32, String), WebFile>,
    /// The web folders' files' starts, by (folder, path), for their geometry icons.
    pub web_heads: HashMap<(u32, String), Slot<Result<Vec<u8>, String>>>,
}

/// A zip, KMZ, KML or GPX in a web folder, opened in the Browser.
#[derive(Default)]
pub struct WebFile {
    pub bytes: Slot<Result<Vec<u8>, String>>,
    pub layers: Option<Result<Vec<(String, &'static str)>, String>>,
}

/// The files the web app opens in place in the Browser: those it reads layers from in memory.
fn web_holds_layers(name: &str) -> bool {
    matches!(ext(name).as_str(), "zip" | "kmz" | "kml" | "gpx" | "gpkg")
}

/// The member of a GeoPackage listed for the QGIS project stored in it (not a layer's name: a
/// table name can't start with this character).
const STORED_PROJECT: &str = "\u{1}qgis_project";

/// A GeoPackage's contents from its bytes (the browser's: no file to give `info.fileLayers`): its
/// layers and tables as `gpkg_contents` lists them, the QGIS project stored in it first.
fn gpkg_members(bytes: &[u8]) -> Result<Vec<(String, &'static str)>, String> {
    use rustgis_engine::data::sqlite::Db;
    let db = Db::open(bytes)?;
    let mut out = Vec::new();
    if db.table("qgis_projects").is_ok() {
        out.push((STORED_PROJECT.to_string(), "logo"));
    }
    let contents = db.table("gpkg_contents").map_err(|_| "not a GeoPackage: it has no gpkg_contents table".to_string())?;
    let col = |n: &str| contents.columns.iter().position(|c| c.name.eq_ignore_ascii_case(n));
    let (Some(name), kind) = (col("table_name"), col("data_type")) else {
        return Err("the GeoPackage's gpkg_contents has no table_name".into());
    };
    db.rows(&contents, |_, row| {
        if let Some(n) = row.get(name).and_then(|v| v.text()) {
            let icon = match kind.and_then(|k| row.get(k)).and_then(|v| v.text()).as_deref() {
                Some("tiles" | "2d-gridded-coverage") => "raster_layer",
                Some("attributes") => "table",
                _ => "polygon_layer",
            };
            out.push((n.into_owned(), icon));
        }
        std::ops::ControlFlow::Continue(())
    })?;
    Ok(out)
}

/// The files listed: vector and raster data, tables, databases and KHGIS files. A Shapefile is
/// listed by its `.shp` (its parts are read with it).
const LISTED: &[&str] = &[
    "geojson",
    "json",
    "csv",
    "tsv",
    "txt",
    "shp",
    "zip",
    "kml",
    "kmz",
    "gpx",
    "gml",
    "fgb",
    "parquet",
    "geoparquet",
    "xlsx",
    "xls",
    "ods",
    "dxf",
    "tif",
    "tiff",
    "asc",
    "img",
    "vrt",
    "jp2",
    "nc",
    "pmtiles",
    "mbtiles",
    "gpkg",
    "duckdb",
    "ddb",
    "las",
    "laz",
    "tab",
    "mif",
    "osm",
    "pbf",
    "kgis",
    "rgis",
    "rgisx",
    "rgispkg",
    "rgismap",
    "rgismpk",
    "rgislyr",
    "rgislayout",
    "qgs",
    "qgz",
];

/// The Browser's connection nodes, as QGIS names them: (icon, name, the connection kinds listed).
const CONNECTION_NODES: [(&str, &str, &[&str]); 10] = [
    ("add_database", "PostgreSQL", &["postgres"]),
    ("add_database", "MySQL / MariaDB", &["mysql"]),
    ("add_database", "MS SQL Server", &["sqlserver"]),
    ("globe_view", "WMS/WMTS", &["wms", "wmts"]),
    ("globe_view", "WFS / OGC API - Features", &["wfs", "ogcapi"]),
    ("globe_view", "WCS", &["wcs"]),
    ("globe_view", "ArcGIS REST Servers", &["arcgis"]),
    ("search", "STAC", &["stac"]),
    ("package", "Cloud (S3)", &["s3"]),
    ("globe_view", "Web Services (detected)", &["service", "csw"]),
];

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// The icon a file is drawn with, by its kind.
fn file_icon(name: &str) -> &'static str {
    match ext(name).as_str() {
        "tif" | "tiff" | "asc" | "img" | "vrt" | "jp2" | "nc" => "raster_layer",
        "csv" | "tsv" | "txt" | "xlsx" | "xls" | "ods" => "delimited",
        "gpkg" | "duckdb" | "ddb" | "gdb" | "pmtiles" | "mbtiles" => "database",
        "zip" | "kmz" => "package",
        "las" | "laz" => "point_layer",
        "kgis" | "rgis" | "rgisx" | "rgispkg" | "qgs" | "qgz" => "logo",
        "rgismap" | "rgismpk" | "rgislyr" | "rgislayout" => "new_layout",
        "gpx" | "osm" | "pbf" => "line_layer",
        _ => "polygon_layer",
    }
}

/// How much of a file's start tells its geometry: a Shapefile's 100-byte header, the first
/// stretch of a GeoJSON or KML document, nothing for a lone `.dbf` (a table); `None` for files
/// whose icon is their type's.
fn head_len(name: &str) -> Option<u64> {
    match ext(name).as_str() {
        "shp" => Some(36),
        "dbf" => Some(0),
        "geojson" | "json" | "geojsonl" | "kml" => Some(256 * 1024),
        _ => None,
    }
}

/// A vector file's icon by the geometry its start (`head`, [`head_len`] bytes) says it holds, as
/// QGIS's Browser draws it: a Shapefile's shape type, the first geometry of a GeoJSON or KML
/// file; a lone `.dbf` is a table. `None` when it doesn't say.
fn icon_from_head(name: &str, head: &[u8]) -> Option<&'static str> {
    match ext(name).as_str() {
        "shp" => {
            let t = i32::from_le_bytes(head.get(32..36)?.try_into().ok()?);
            Some(match t {
                1 | 8 | 11 | 18 | 21 | 28 => "point_layer",
                3 | 13 | 23 => "line_layer",
                5 | 15 | 25 | 31 => "polygon_layer",
                _ => "table",
            })
        }
        "dbf" => Some("table"),
        "geojson" | "json" | "geojsonl" | "kml" => first_geometry_kind(&String::from_utf8_lossy(head)),
        _ => None,
    }
}

/// A file on the desktop's icon by its geometry ([`icon_from_head`]), its start read.
#[cfg(not(target_arch = "wasm32"))]
fn geometry_icon(path: &std::path::Path) -> Option<&'static str> {
    use std::io::Read;
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let n = head_len(&name)?;
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(n).read_to_end(&mut buf).ok()?;
    icon_from_head(&name, &buf)
}

/// The icon for the first geometry named in GeoJSON or KML text (a polygon, a line or a point).
fn first_geometry_kind(text: &str) -> Option<&'static str> {
    // GeoJSON: the first "type" after "geometry"; KML: the first geometry element.
    let geojson = text.find("\"geometry\"").and_then(|i| text.get(i..)).and_then(|rest| {
        let t = rest.find("\"type\"")?;
        let after = rest.get(t + 6..)?;
        let q = after.find('"')?;
        let v = after.get(q + 1..)?;
        let end = v.find('"')?;
        v.get(..end)
    });
    let kind = match geojson {
        Some(t) => t.to_string(),
        None => ["<Point", "<LineString", "<Polygon"]
            .into_iter()
            .filter_map(|tag| text.find(tag).map(|i| (i, tag)))
            .min()
            .map(|(_, tag)| tag.trim_start_matches('<').to_string())?,
    };
    match kind.as_str() {
        "Point" | "MultiPoint" => Some("point_layer"),
        "LineString" | "MultiLineString" => Some("line_layer"),
        "Polygon" | "MultiPolygon" => Some("polygon_layer"),
        _ => None,
    }
}

/// Whether a file holds layers of its own, listed under it in the tree: an archive, a GeoPackage,
/// a File Geodatabase, a KML or GPX document, a DXF drawing, a spreadsheet's sheets.
#[cfg(not(target_arch = "wasm32"))]
fn holds_layers(name: &str) -> bool {
    matches!(ext(name).as_str(), "zip" | "kmz" | "kml" | "gpx" | "gpkg" | "gdb" | "dxf" | "xlsx" | "xls" | "ods")
}

/// The icon for a layer inside a file, by the kind of geometry `info.fileLayers` says it holds
/// (`container` names the file, for the kinds it doesn't say).
fn member_icon(kind: Option<&str>, container: &str) -> &'static str {
    match kind {
        Some("point") => "point_layer",
        Some("line") => "line_layer",
        Some("polygon") => "polygon_layer",
        Some("table") => "table",
        _ if matches!(ext(container).as_str(), "xlsx" | "xls" | "ods") => "delimited",
        _ => "polygon_layer",
    }
}

/// `info.fileLayers`'s answer as (name, icon) pairs.
#[cfg(not(target_arch = "wasm32"))]
fn member_list(v: &serde_json::Value, container: &str) -> Vec<(String, &'static str)> {
    let kinds = v.get("kinds").and_then(serde_json::Value::as_array);
    v.get("layers")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, n)| {
            let kind = kinds.and_then(|k| k.get(i)).and_then(serde_json::Value::as_str);
            n.as_str().map(|n| (n.to_string(), member_icon(kind, container)))
        })
        .collect()
}

fn listed(name: &str, filter: &str) -> bool {
    !name.starts_with('.') && LISTED.contains(&ext(name).as_str()) && (filter.is_empty() || name.to_lowercase().contains(filter))
}

/// One row of the tree: an icon and a name, clickable; its response.
/// What a row of the Browser carries when dragged onto the map: a file on this computer (one of
/// its layers, or all), or a file of a folder connected in the browser.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BrowserItem {
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a file by its path is the desktop's"))]
    File {
        path: std::path::PathBuf,
        layer: Option<String>,
    },
    Web {
        key: (u32, String),
        name: String,
        layer: Option<String>,
    },
}

impl BrowserItem {
    fn label(&self) -> String {
        match self {
            BrowserItem::File { path, layer } => layer
                .clone()
                .unwrap_or_else(|| path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())),
            BrowserItem::Web { name, layer, .. } => layer.clone().unwrap_or_else(|| name.clone()),
        }
    }
}

/// Makes a row a drag source: what it carries is set as its drag starts, and its name follows
/// the pointer while it is carried, as QGIS's Browser lets a layer be dragged onto the map.
fn drag_item(ui: &Ui, resp: &egui::Response, item: BrowserItem) {
    if resp.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), item.clone());
    }
    if egui::DragAndDrop::payload::<BrowserItem>(ui.ctx()).is_some_and(|d| *d == item)
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        let t = Tokens::get(ui.ctx());
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("browser_drag")));
        let text = format!("+ {}", item.label());
        let galley = painter.layout_no_wrap(text, regular(12.5), t.text);
        let r = egui::Rect::from_min_size(p + vec2(14.0, 8.0), galley.size() + vec2(12.0, 6.0));
        painter.rect_filled(r, 4.0, t.pane);
        painter.rect_stroke(r, 4.0, egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        painter.galley(r.min + vec2(6.0, 3.0), galley, t.text);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}

/// Adds what was dropped on the map from the Browser, as a double-click on it does.
pub(crate) fn drop_on_map(app: &mut RustGisApp, item: &BrowserItem) {
    match item {
        #[cfg(not(target_arch = "wasm32"))]
        BrowserItem::File { path, layer: Some(l) } => {
            let r = crate::readjob::run(app, "layer.addData", json!({"path": path.display().to_string(), "layer": l}));
            if let Err(e) = r {
                app.session.notify(e, true);
            }
            app.map.invalidate();
        }
        #[cfg(not(target_arch = "wasm32"))]
        BrowserItem::File { path, layer: None } => open_path(app, path),
        #[cfg(target_arch = "wasm32")]
        BrowserItem::File { .. } => {}
        BrowserItem::Web { key, name, layer } => {
            if app.ui.qgis.browse.web_files.contains_key(key) {
                web_add(app, key, name, layer.as_deref());
            } else if let Some(f) = &app.services.local_folders {
                (f.open)(key.0, key.1.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string()), name.clone());
            }
        }
    }
}

fn leaf(ui: &mut Ui, icon: &str, text: &str, t: &Tokens) -> egui::Response {
    leaf_marked(ui, icon, text, t, false)
}

/// A row of the tree, marked when it is the one picked.
fn leaf_marked(ui: &mut Ui, icon: &str, text: &str, t: &Tokens, on: bool) -> egui::Response {
    // Dragged, it carries what it names onto the map (see [`drag_item`]).
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click_and_drag());
    if on {
        ui.painter().rect_filled(r, 3.0, t.checked);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let ir = egui::Rect::from_min_size(egui::pos2(r.min.x + 2.0, r.min.y + 2.0), vec2(16.0, 16.0));
    icons::paint(ui.painter(), ir, icon, t.icon, t.accent);
    ui.painter().text(egui::pos2(ir.max.x + 6.0, r.center().y), egui::Align2::LEFT_CENTER, text, regular(12.5), t.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TreeItem, true, text));
    resp
}

/// A node that opens: its header (icon and name) and, when open, `body`.
fn node(ui: &mut Ui, id: egui::Id, open: bool, icon: &str, text: &str, t: &Tokens, body: impl FnOnce(&mut Ui)) -> egui::Response {
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let (_, header, _) = state
        .show_header(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            icons::paint(ui.painter(), r, icon, t.icon, t.accent);
            ui.add(egui::Label::new(egui::RichText::new(text).font(regular(12.5))).sense(Sense::click_and_drag()).selectable(false))
        })
        .body(body);
    // A click on the name opens or shuts it, as the arrow does.
    if header.inner.clicked()
        && let Some(mut state) = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
    {
        state.toggle(ui);
        state.store(ui.ctx());
    }
    header.inner
}

/// Adds or opens a file on the desktop by its path, as a double-click in QGIS's Browser does.
#[cfg(not(target_arch = "wasm32"))]
fn open_path(app: &mut RustGisApp, path: &std::path::Path) {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let p = path.display().to_string();
    let r = if rustgis_engine::project::opens_as_project(&name) {
        app.run_by_user("project.open", json!({"path": p}))
    } else if matches!(ext(&name).as_str(), "qgs" | "qgz") {
        app.run_by_user("project.importQgis", json!({"path": p}))
    } else if matches!(ext(&name).as_str(), "rgismap" | "rgismpk") {
        app.run("map.import", json!({"path": p}))
    } else if ext(&name) == "rgislayout" {
        app.run("layout.import", json!({"path": p}))
    } else if matches!(ext(&name).as_str(), "geojson" | "json" | "shp" | "csv" | "kml" | "kmz" | "gpx" | "tif" | "tiff" | "asc") {
        // As QGIS's Browser does: a double-click adds the file as it is, without Add Data's questions.
        crate::layerchooser::add(app, json!({"path": p}))
    } else {
        crate::layerchooser::add_file(app, &p)
    };
    if let Err(e) = r {
        app.session.notify(e, true);
    }
    app.map.invalidate();
}

/// The menu items every file and folder in the tree has, as QGIS's Browser: copy its path, show it
/// in the system's file manager, and (a folder) keep it among the Favorites.
#[cfg(not(target_arch = "wasm32"))]
fn path_items(app: &mut RustGisApp, ui: &mut Ui, path: &std::path::Path, folder: bool) {
    let shown = path.display().to_string();
    if ui.button(tl!(if folder { "Copy Folder Path" } else { "Copy File Path" })).clicked() {
        ui.ctx().copy_text(shown.clone());
        ui.close();
    }
    let dir = if folder { Some(path) } else { path.parent() };
    if let Some(dir) = dir
        && ui.button(tl!(if folder { "Open in File Manager" } else { "Show in Folder" })).clicked()
    {
        let shown = dir.display().to_string().replace('\\', "/");
        let url = if shown.starts_with('/') { format!("file://{shown}") } else { format!("file:///{shown}") };
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        ui.close();
    }
    if folder
        && !app.session.project.folders.iter().any(|f| std::path::Path::new(f) == path)
        && ui.button(tl!("Add as a Favorite")).clicked()
    {
        if let Err(e) = app.run("project.addFolder", json!({"path": shown})) {
            app.session.notify(e, true);
        }
        ui.close();
    }
}

/// A folder on the desktop, opened in place: its folders, then its files.
#[cfg(not(target_arch = "wasm32"))]
fn dir_node(
    app: &mut RustGisApp,
    ui: &mut Ui,
    path: &std::path::Path,
    label: &str,
    icon: &str,
    depth: usize,
    t: &Tokens,
) -> egui::Response {
    let id = egui::Id::unique(("qgis_browser_dir", path.to_path_buf(), app.ui.qgis.browse.generation));
    let filter = app.ui.qgis.browse.filter.to_lowercase();
    node(ui, id, false, icon, label, t, |ui| {
        let Ok(rd) = std::fs::read_dir(path) else {
            ui.label(egui::RichText::new(tl!("Can't read this folder")).small().weak());
            return;
        };
        let mut entries: Vec<(bool, String, std::path::PathBuf)> = rd
            .filter_map(Result::ok)
            .map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                // A File Geodatabase's folder is data, added like a file.
                let dir = e.path().is_dir() && !rustgis_engine::data::source::is_gdb_name(&name);
                (dir, name, e.path())
            })
            .filter(
                |(dir, name, _)| if *dir { !name.starts_with('.') } else { listed(name, &filter) || name.to_lowercase().ends_with(".gdb") },
            )
            .collect();
        entries.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        let n = entries.len();
        for (is_dir, name, p) in entries.into_iter().take(500) {
            if is_dir {
                if depth < 24 {
                    let r = dir_node(app, ui, &p, &name, "folder", depth + 1, t);
                    r.context_menu(|ui| path_items(app, ui, &p, true));
                }
            } else if holds_layers(&name) {
                let icon = if name.to_lowercase().ends_with(".gdb") { "database" } else { file_icon(&name) };
                file_node(app, ui, &p, &name, icon, t);
            } else {
                let icon = if name.to_lowercase().ends_with(".gdb") {
                    "database"
                } else {
                    let cached = app.ui.qgis.browse.geometry_icons.get(&p).copied();
                    match cached {
                        Some(i) => i,
                        None => {
                            let i = geometry_icon(&p).unwrap_or_else(|| file_icon(&name));
                            app.ui.qgis.browse.geometry_icons.insert(p.clone(), i);
                            i
                        }
                    }
                };
                let on = app.ui.qgis.browse.selected.as_ref().is_some_and(|(sp, l)| *sp == p && l.is_none());
                let resp = leaf_marked(ui, icon, &name, t, on).on_hover_text(tl!("Double-click to add it to the map"));
                if resp.clicked() {
                    select(app, &p, None);
                }
                if resp.double_clicked() {
                    open_path(app, &p);
                }
                resp.context_menu(|ui| {
                    if ui.button(tl!("Add Layer to Project")).clicked() {
                        open_path(app, &p);
                        ui.close();
                    }
                    ui.separator();
                    path_items(app, ui, &p, false);
                });
            }
        }
        if n > 500 {
            ui.label(egui::RichText::new(crate::i18n::fmt("{n} more not listed", &[("n", &(n - 500).to_string())])).small().weak());
        }
    })
}

/// A file that holds several layers, opened in place as a folder is: its layers, listed off the
/// frame; a double-click on one adds it, and the file's menu adds them all.
#[cfg(not(target_arch = "wasm32"))]
fn file_node(app: &mut RustGisApp, ui: &mut Ui, path: &std::path::Path, label: &str, icon: &str, t: &Tokens) -> egui::Response {
    let id = egui::Id::unique(("qgis_browser_file", path.to_path_buf(), app.ui.qgis.browse.generation));
    let full = path.display().to_string();
    let filter = app.ui.qgis.browse.filter.to_lowercase();
    let resp = node(ui, id, false, icon, label, t, |ui| {
        let slot = match app.ui.qgis.browse.contents.get(path) {
            Some(s) => s.clone(),
            None => {
                let slot: Slot<Result<Vec<(String, &'static str)>, String>> = Default::default();
                let out = slot.clone();
                let listed = full.clone();
                let ctx = ui.ctx().clone();
                // Listed off the frame: a zip or a geodatabase can take a while to read.
                let refused = out.clone();
                let spawned = std::thread::Builder::new().name("browser-list".into()).spawn(move || {
                    let mut session = rustgis_engine::Session::new(rustgis_engine::Project::default());
                    let r = session.run("info.fileLayers", &json!({"path": listed})).map(|v| member_list(&v, &listed));
                    *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                    ctx.request_repaint();
                });
                if let Err(e) = spawned {
                    *refused.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(format!("couldn't list it: no thread ({e})")));
                }
                app.ui.qgis.browse.contents.insert(path.to_path_buf(), slot.clone());
                slot
            }
        };
        let got = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match got {
            None => {
                ui.label(egui::RichText::new(tl!("Reading…")).small().weak());
            }
            Some(Err(e)) => {
                ui.label(egui::RichText::new(e).small().color(t.red));
                if ui.small_button(tl!("Try again")).clicked() {
                    app.ui.qgis.browse.contents.remove(path);
                }
            }
            Some(Ok(layers)) if layers.is_empty() => {
                ui.label(egui::RichText::new(tl!("No layers")).small().weak());
            }
            Some(Ok(layers)) => {
                for (layer, icon) in layers.into_iter().filter(|(n, _)| filter.is_empty() || n.to_lowercase().contains(&filter)).take(500) {
                    let on = app.ui.qgis.browse.selected.as_ref().is_some_and(|(sp, l)| sp == path && l.as_deref() == Some(layer.as_str()));
                    let resp = leaf_marked(ui, icon, &layer, t, on).on_hover_text(tl!("Double-click or drag onto the map to add it"));
                    drag_item(ui, &resp, BrowserItem::File { path: path.to_path_buf(), layer: Some(layer.clone()) });
                    if resp.clicked() {
                        select(app, path, Some(&layer));
                    }
                    let mut add = resp.double_clicked();
                    resp.context_menu(|ui| {
                        if ui.button(tl!("Add Layer to Project")).clicked() {
                            add = true;
                            ui.close();
                        }
                    });
                    if add {
                        let r = crate::readjob::run(app, "layer.addData", json!({"path": full, "layer": layer}));
                        if let Err(e) = r {
                            app.session.notify(e, true);
                        }
                        app.map.invalidate();
                    }
                }
            }
        }
    });
    let resp = resp.on_hover_text(tl!("Click to see its layers; drag onto the map to add them"));
    drag_item(ui, &resp, BrowserItem::File { path: path.to_path_buf(), layer: None });
    resp.context_menu(|ui| {
        if ui.button(tl!("Add All Layers to Project")).clicked() {
            open_path(app, path);
            ui.close();
        }
        ui.separator();
        path_items(app, ui, path, false);
    });
    resp
}

/// Picks a file (or a layer in it) and starts reading its properties off the frame: a scratch
/// session adds it and describes what it added. A project or layout file is described by its
/// file alone.
#[cfg(not(target_arch = "wasm32"))]
fn select(app: &mut RustGisApp, path: &std::path::Path, layer: Option<&str>) {
    let key = (path.to_path_buf(), layer.map(str::to_string));
    if app.ui.qgis.browse.selected.as_ref() == Some(&key) {
        return;
    }
    app.ui.qgis.browse.selected = Some(key);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if rustgis_engine::project::opens_as_project(&name)
        || matches!(ext(&name).as_str(), "qgs" | "qgz" | "rgismap" | "rgismpk" | "rgislyr" | "rgislayout")
    {
        app.ui.qgis.browse.preview = None;
        return;
    }
    let slot: Slot<Result<serde_json::Value, String>> = Default::default();
    let out = slot.clone();
    let mut q = json!({"path": path.display().to_string()});
    if let Some(l) = layer {
        q["layer"] = json!(l);
    }
    let refused = out.clone();
    let spawned = std::thread::Builder::new().name("browser-describe".into()).spawn(move || {
        let r = describe(&q);
        *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    });
    if let Err(e) = spawned {
        *refused.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(format!("couldn't read it: no thread ({e})")));
    }
    app.ui.qgis.browse.preview = Some(slot);
}

/// What a file holds, as `info.project` lists the layers of a scratch session it was added to,
/// each with its coordinate system.
#[cfg(not(target_arch = "wasm32"))]
fn describe(q: &serde_json::Value) -> Result<serde_json::Value, String> {
    let mut s = rustgis_engine::Session::new(rustgis_engine::Project::default());
    s.run("layer.addData", q)?;
    let mut info = s.run("info.project", &json!({"includeFields": true}))?;
    let crs: Vec<String> = s
        .map()
        .layers
        .iter()
        .map(|l| {
            let c = match &l.raster {
                Some(r) => r.data.as_ref().map(|d| d.crs),
                None => l.dataset.crs,
            };
            c.map_or_else(|| "EPSG:4326".to_string(), |c| c.label())
        })
        .collect();
    if let Some(layers) = info.get_mut("layers").and_then(serde_json::Value::as_array_mut) {
        for (l, c) in layers.iter_mut().zip(crs) {
            l["crs"] = json!(c);
        }
    }
    Ok(json!({"layers": info["layers"].clone()}))
}

/// The picked file's properties, under the tree: its name, size and date, then each layer's kind,
/// features or size, coordinate system, extent and fields, and Add to Map.
#[cfg(not(target_arch = "wasm32"))]
fn properties(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let Some((path, layer)) = app.ui.qgis.browse.selected.clone() else { return };
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Properties")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("×").on_hover_text(tl!("Close")).clicked() {
                app.ui.qgis.browse.selected = None;
                app.ui.qgis.browse.preview = None;
            }
            if ui.small_button(tl!("Add to Map")).clicked() {
                let r = match &layer {
                    Some(l) => crate::readjob::run(app, "layer.addData", json!({"path": path.display().to_string(), "layer": l})),
                    None => {
                        open_path(app, &path);
                        Ok(serde_json::Value::Null)
                    }
                };
                if let Err(e) = r {
                    app.session.notify(e, true);
                }
                app.map.invalidate();
            }
        });
    });
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let meta = std::fs::metadata(&path).ok();
    egui::ScrollArea::vertical().id_salt("qgis_browser_properties").auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("qgis_browser_props").num_columns(2).spacing(vec2(10.0, 3.0)).striped(true).show(ui, |ui| {
            let mut row = |k: &str, v: String| {
                ui.label(egui::RichText::new(k).color(t.text_dim));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            };
            row(tl!("File"), name.clone());
            if let Some(l) = &layer {
                row(tl!("Layer"), l.clone());
            }
            row(tl!("Folder"), path.parent().map(|p| p.display().to_string()).unwrap_or_default());
            if let Some(m) = &meta {
                if m.is_file() {
                    row(tl!("Size"), human_size(m.len()));
                }
                if let Some(age) = m.modified().ok().and_then(|t| t.elapsed().ok()) {
                    row(tl!("Modified"), human_age(age.as_secs()));
                }
            }
        });
        let got = app.ui.qgis.browse.preview.as_ref().map(|s| s.lock().unwrap_or_else(|e| e.into_inner()).clone());
        match got {
            None => {}
            Some(None) => {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new(tl!("Reading…")).small().weak());
                });
                ui.ctx().request_repaint_after(web_time::Duration::from_millis(150));
            }
            Some(Some(Err(e))) => {
                ui.label(egui::RichText::new(e).small().color(t.red));
            }
            Some(Some(Ok(v))) => {
                for l in v["layers"].as_array().into_iter().flatten() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(l["name"].as_str().unwrap_or("")).strong());
                    egui::Grid::new(("qgis_browser_layer_props", l["id"].as_u64()))
                        .num_columns(2)
                        .spacing(vec2(10.0, 3.0))
                        .striped(true)
                        .show(ui, |ui| {
                            let mut row = |k: &str, v: String| {
                                ui.label(egui::RichText::new(k).color(t.text_dim));
                                ui.add(egui::Label::new(v).wrap());
                                ui.end_row();
                            };
                            row(tl!("Type"), l["type"].as_str().unwrap_or("").to_string());
                            if let Some(n) = l["features"].as_u64() {
                                row(tl!("Features"), n.to_string());
                            }
                            if l["size"].is_array() {
                                let n = |i: usize| l["size"].get(i).and_then(serde_json::Value::as_u64).unwrap_or(0);
                                row(
                                    tl!("Size"),
                                    crate::i18n::fmt(
                                        "{w} × {h} px, {b} bands",
                                        &[("w", &n(0).to_string()), ("h", &n(1).to_string()), ("b", &n(2).to_string())],
                                    ),
                                );
                            }
                            row(tl!("CRS"), l["crs"].as_str().unwrap_or("").to_string());
                            if let Some(e) = l["extent"].as_array().filter(|e| e.len() == 4) {
                                let f =
                                    |i: usize| e.get(i).and_then(serde_json::Value::as_f64).map_or_else(String::new, |v| format!("{v:.4}"));
                                row(tl!("Extent"), format!("{}, {} : {}, {}", f(0), f(1), f(2), f(3)));
                            }
                            if let Some(fields) = l["fields"].as_array().filter(|f| !f.is_empty()) {
                                let list: Vec<&str> = fields.iter().filter_map(serde_json::Value::as_str).take(40).collect();
                                let more = fields.len().saturating_sub(40);
                                let mut text = list.join("\n");
                                if more > 0 {
                                    text.push_str(&crate::i18n::fmt("\n… {n} more", &[("n", &more.to_string())]));
                                }
                                row(tl!("Fields"), text);
                            }
                        });
                }
            }
        }
    });
}

/// A size in bytes as people read it.
#[cfg(not(target_arch = "wasm32"))]
fn human_size(n: u64) -> String {
    match n {
        0..1_024 => format!("{n} B"),
        1_024..1_048_576 => format!("{:.1} KB", n as f64 / 1_024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
    }
}

/// How long ago, in the largest whole unit.
#[cfg(not(target_arch = "wasm32"))]
fn human_age(secs: u64) -> String {
    let (n, unit) = match secs {
        0..60 => return tl!("just now").to_string(),
        60..3_600 => (secs / 60, "minutes"),
        3_600..86_400 => (secs / 3_600, "hours"),
        86_400..2_592_000 => (secs / 86_400, "days"),
        2_592_000..31_536_000 => (secs / 2_592_000, "months"),
        _ => (secs / 31_536_000, "years"),
    };
    crate::i18n::fmt(
        match unit {
            "minutes" => "{n} minutes ago",
            "hours" => "{n} hours ago",
            "days" => "{n} days ago",
            "months" => "{n} months ago",
            _ => "{n} years ago",
        },
        &[("n", &n.to_string())],
    )
}

/// A folder the browser was let read, at `path` inside it, opened in place.
fn web_node(app: &mut RustGisApp, ui: &mut Ui, folder: u32, path: &str, label: &str, icon: &str, t: &Tokens) -> egui::Response {
    let id = egui::Id::unique(("qgis_browser_web", folder, path.to_string(), app.ui.qgis.browse.generation));
    let filter = app.ui.qgis.browse.filter.to_lowercase();
    node(ui, id, false, icon, label, t, |ui| {
        let key = (folder, path.to_string());
        let slot = match app.ui.qgis.browse.listings.get(&key) {
            Some(s) => s.clone(),
            None => {
                let slot: Slot<Result<Vec<(String, bool)>, String>> = Default::default();
                if let Some(f) = &app.services.local_folders {
                    (f.list)(folder, path.to_string(), slot.clone());
                }
                app.ui.qgis.browse.listings.insert(key.clone(), slot.clone());
                slot
            }
        };
        let got = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match got {
            None => {
                ui.label(egui::RichText::new(tl!("Reading…")).small().weak());
            }
            Some(Err(e)) => {
                ui.label(egui::RichText::new(e).small().color(t.red));
                if ui.small_button(tl!("Try again")).clicked() {
                    app.ui.qgis.browse.listings.remove(&key);
                }
            }
            Some(Ok(mut entries)) => {
                entries.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
                for (name, dir) in entries.into_iter().filter(|(n, d)| *d || listed(n, &filter)).take(500) {
                    let inner = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
                    if dir {
                        web_node(app, ui, folder, &inner, &name, "folder", t);
                    } else if web_holds_layers(&name) {
                        web_file_node(app, ui, folder, path, &name, t);
                    } else {
                        let icon = web_icon(app, folder, path, &inner, &name);
                        let resp = leaf(ui, icon, &name, t).on_hover_text(tl!("Double-click to add it to the map"));
                        let mut add = resp.double_clicked();
                        resp.context_menu(|ui| {
                            if ui.button(tl!("Add Layer to Project")).clicked() {
                                add = true;
                                ui.close();
                            }
                        });
                        if add && let Some(f) = &app.services.local_folders {
                            (f.open)(folder, path.to_string(), name.clone());
                        }
                    }
                }
            }
        }
    })
}

/// A web folder's file's icon: by its geometry once its start has been read ([`icon_from_head`];
/// asked for the first time it is listed), by its type meanwhile.
fn web_icon(app: &mut RustGisApp, folder: u32, dir: &str, inner: &str, name: &str) -> &'static str {
    let Some(n) = head_len(name) else { return file_icon(name) };
    if n == 0 {
        return icon_from_head(name, &[]).unwrap_or_else(|| file_icon(name));
    }
    let key = (folder, inner.to_string());
    let slot = match app.ui.qgis.browse.web_heads.get(&key) {
        Some(s) => s.clone(),
        None => {
            let slot: Slot<Result<Vec<u8>, String>> = Default::default();
            if let Some(f) = &app.services.local_folders {
                (f.head)(folder, dir.to_string(), name.to_string(), n, slot.clone());
            }
            app.ui.qgis.browse.web_heads.insert(key, slot.clone());
            slot
        }
    };
    let got = slot.lock().unwrap_or_else(|e| e.into_inner());
    match &*got {
        Some(Ok(bytes)) => icon_from_head(name, bytes).unwrap_or_else(|| file_icon(name)),
        _ => file_icon(name),
    }
}

/// A zip, KMZ, KML or GPX in a web folder, opened in place: read whole when it opens, its layers
/// listed (with their geometry's icons); a double-click adds one, the file's menu adds them all.
fn web_file_node(app: &mut RustGisApp, ui: &mut Ui, folder: u32, dir: &str, name: &str, t: &Tokens) -> egui::Response {
    let key = (folder, if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") });
    let id = egui::Id::unique(("qgis_browser_web_file", key.clone(), app.ui.qgis.browse.generation));
    let resp = node(ui, id, false, file_icon(name), name, t, |ui| {
        if !app.ui.qgis.browse.web_files.contains_key(&key) {
            let file = WebFile::default();
            if let Some(f) = &app.services.local_folders {
                (f.read)(folder, dir.to_string(), name.to_string(), file.bytes.clone());
            }
            app.ui.qgis.browse.web_files.insert(key.clone(), file);
        }
        let Some(file) = app.ui.qgis.browse.web_files.get_mut(&key) else { return };
        // Read once the bytes are here (the browser has one thread: this is where it reads).
        if file.layers.is_none() {
            let got = file.bytes.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match got {
                None => {
                    ui.label(egui::RichText::new(tl!("Reading…")).small().weak());
                    return;
                }
                Some(Err(e)) => file.layers = Some(Err(e)),
                Some(Ok(bytes)) if ext(name) == "gpkg" => file.layers = Some(gpkg_members(&bytes)),
                Some(Ok(bytes)) => {
                    file.layers = Some(
                        rustgis_engine::data::io::read_layers(name, &bytes)
                            .map(|reads| {
                                reads
                                    .into_iter()
                                    .map(|r| {
                                        let kind = match r.dataset.geometry_type {
                                            rustgis_engine::data::GeometryType::Point => "point",
                                            rustgis_engine::data::GeometryType::Polyline => "line",
                                            rustgis_engine::data::GeometryType::Polygon => "polygon",
                                            rustgis_engine::data::GeometryType::None => "table",
                                        };
                                        (r.dataset.name, member_icon(Some(kind), name))
                                    })
                                    .collect()
                            })
                            .map_err(|e| e.to_string()),
                    );
                }
            }
        }
        let layers = file.layers.clone();
        match layers {
            None => {}
            Some(Err(e)) => {
                ui.label(egui::RichText::new(e).small().color(t.red));
                if ui.small_button(tl!("Try again")).clicked() {
                    app.ui.qgis.browse.web_files.remove(&key);
                }
            }
            Some(Ok(layers)) if layers.is_empty() => {
                ui.label(egui::RichText::new(tl!("No layers")).small().weak());
            }
            Some(Ok(layers)) => {
                for (layer, icon) in layers.into_iter().take(500) {
                    if layer == STORED_PROJECT {
                        let resp = leaf(ui, icon, tl!("QGIS project"), t)
                            .on_hover_text(tl!("The QGIS project saved in this GeoPackage: double-click to open it as a new map, its layers read from the GeoPackage"));
                        let mut open = resp.double_clicked();
                        resp.context_menu(|ui| {
                            if ui.button(tl!("Open Project")).clicked() {
                                open = true;
                                ui.close();
                            }
                        });
                        if open {
                            web_open_project(app, &key);
                        }
                        continue;
                    }
                    let resp = leaf(ui, icon, &layer, t).on_hover_text(tl!("Double-click or drag onto the map to add it"));
                    drag_item(ui, &resp, BrowserItem::Web { key: key.clone(), name: name.to_string(), layer: Some(layer.clone()) });
                    let mut add = resp.double_clicked();
                    resp.context_menu(|ui| {
                        if ui.button(tl!("Add Layer to Project")).clicked() {
                            add = true;
                            ui.close();
                        }
                    });
                    if add {
                        web_add(app, &key, name, Some(&layer));
                    }
                }
            }
        }
    });
    let resp = resp.on_hover_text(tl!("Click to see its layers; drag onto the map to add them"));
    drag_item(ui, &resp, BrowserItem::Web { key: key.clone(), name: name.to_string(), layer: None });
    resp.context_menu(|ui| {
        if ui.button(tl!("Add All Layers to Project")).clicked() {
            if app.ui.qgis.browse.web_files.contains_key(&key) {
                web_add(app, &key, name, None);
            } else if let Some(f) = &app.services.local_folders {
                (f.open)(folder, dir.to_string(), name.to_string());
            }
            ui.close();
        }
    });
    resp
}

/// Opens the QGIS project stored in a web folder's GeoPackage, read into memory.
fn web_open_project(app: &mut RustGisApp, key: &(u32, String)) {
    use base64::Engine;
    let bytes = app.ui.qgis.browse.web_files.get(key).and_then(|f| f.bytes.lock().unwrap_or_else(|e| e.into_inner()).clone());
    let Some(Ok(bytes)) = bytes else {
        app.session.notify(tl!("The file is still being read").to_string(), false);
        return;
    };
    let p = json!({"data": base64::engine::general_purpose::STANDARD.encode(&bytes)});
    if let Err(e) = app.run_by_user("project.importQgis", p) {
        app.session.notify(e, true);
    }
    app.map.invalidate();
}

/// Adds a web folder's file read into memory: one layer of it, or all.
fn web_add(app: &mut RustGisApp, key: &(u32, String), name: &str, layer: Option<&str>) {
    use base64::Engine;
    let bytes = app.ui.qgis.browse.web_files.get(key).and_then(|f| f.bytes.lock().unwrap_or_else(|e| e.into_inner()).clone());
    let Some(Ok(bytes)) = bytes else {
        app.session.notify(tl!("The file is still being read").to_string(), false);
        return;
    };
    let mut p = json!({"fileName": name, "data": base64::engine::general_purpose::STANDARD.encode(&bytes)});
    if let Some(l) = layer {
        p["layer"] = json!(l);
    }
    if let Err(e) = app.run("layer.addDataBytes", p) {
        app.session.notify(e, true);
    }
    app.map.invalidate();
}

/// Takes the connected folders when their answer has come.
fn take_folders(app: &mut RustGisApp) {
    let b = &mut app.ui.qgis.browse;
    if let Some(slot) = &b.folders_slot {
        let got = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = got {
            b.folders_slot = None;
            match r {
                Ok(list) => b.folders = list,
                Err(e) => app.session.notify(e, true),
            }
        }
    }
}

/// Add Folder…: the desktop's folder dialog (a folder connection of the project), or the
/// browser's folder picker.
fn add_folder(app: &mut RustGisApp) {
    if let Some(f) = &app.services.local_folders {
        let slot: Slot<Result<Vec<(u32, String)>, String>> = Default::default();
        (f.connect)(slot.clone());
        app.ui.qgis.browse.folders_slot = Some(slot);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = crate::filedialog::FileDialog::new().set_title(tl!("Add Folder to Favorites")).pick_folder() {
        let _ = app.run("project.addFolder", json!({"path": dir.display().to_string()}));
    }
}

pub(crate) fn show(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    // The web app's folders connected before, asked for once.
    if !app.ui.qgis.browse.folders_asked
        && let Some(f) = &app.services.local_folders
    {
        let slot: Slot<Result<Vec<(u32, String)>, String>> = Default::default();
        (f.known)(slot.clone());
        app.ui.qgis.browse.folders_slot = Some(slot);
        app.ui.qgis.browse.folders_asked = true;
    }
    take_folders(app);
    let web = app.services.local_folders.is_some();
    let can_add = web || !cfg!(target_arch = "wasm32");
    // The toolbar.
    egui::Frame::NONE.inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 2 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tip = if can_add {
                tl!("Add Folder… (to Favorites)")
            } else {
                tl!("This browser can't open local folders: use Chrome or Edge")
            };
            let r = ui.add_enabled_ui(can_add, |ui| crate::widgets::icon_button(ui, "add_folder", tip)).inner;
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can_add, tl!("Add Folder…")));
            if r.on_disabled_hover_text(tip).clicked() {
                add_folder(app);
            }
            let r = crate::widgets::icon_button(ui, "update", tl!("Refresh"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Refresh")));
            if r.clicked() {
                app.ui.qgis.browse.listings.clear();
                app.ui.qgis.browse.contents.clear();
                app.ui.qgis.browse.geometry_icons.clear();
                app.ui.qgis.browse.web_files.clear();
                app.ui.qgis.browse.web_heads.clear();
                app.ui.qgis.browse.generation = app.ui.qgis.browse.generation.wrapping_add(1);
            }
            let r = crate::widgets::icon_button(ui, "collapse_all", tl!("Collapse All"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Collapse All")));
            if r.clicked() {
                app.ui.qgis.browse.generation = app.ui.qgis.browse.generation.wrapping_add(1);
            }
        });
        let mut q = app.ui.qgis.browse.filter.clone();
        if crate::widgets::search_field(ui, &mut q, tl!("Filter files")).changed() {
            app.ui.qgis.browse.filter = q;
        }
    });
    ui.separator();
    // The picked file's properties take the lower part of the panel, as in QGIS.
    let props = app.ui.qgis.browse.selected.is_some() && !cfg!(target_arch = "wasm32");
    let tree_h = if props { (ui.available_height() * 0.6).max(120.0) } else { ui.available_height() };
    egui::ScrollArea::vertical().id_salt("qgis_browser_tree").max_height(tree_h).auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| tree(app, ui, web, t));
    });
    #[cfg(not(target_arch = "wasm32"))]
    if props {
        ui.separator();
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| properties(app, ui, t));
    }
}

fn tree(app: &mut RustGisApp, ui: &mut Ui, web: bool, t: &Tokens) {
    let generation = app.ui.qgis.browse.generation;
    // Favorites: the project's folder connections (desktop), or the folders the browser may read.
    node(ui, egui::Id::unique(("qgis_browser_fav", generation)), true, "favorites", tl!("Favorites"), t, |ui| {
        if web {
            let folders = app.ui.qgis.browse.folders.clone();
            if folders.is_empty() {
                let r =
                    leaf(ui, "add_folder", tl!("Add Folder…"), t).on_hover_text(tl!("Pick a folder on this computer to browse it here"));
                if r.clicked() {
                    add_folder(app);
                }
            }
            for (id, name) in folders {
                let r = web_node(app, ui, id, "", &name, "folder", t);
                r.context_menu(|ui| {
                    if ui.button(tl!("Remove Folder from Favorites")).clicked() {
                        if let Some(f) = &app.services.local_folders {
                            (f.forget)(id);
                        }
                        app.ui.qgis.browse.folders.retain(|f| f.0 != id);
                        app.ui.qgis.browse.listings.retain(|k, _| k.0 != id);
                        ui.close();
                    }
                });
            }
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let folders = app.session.project.folders.clone();
                if folders.is_empty() && leaf(ui, "add_folder", tl!("Add Folder…"), t).clicked() {
                    add_folder(app);
                }
                for f in folders {
                    let p = std::path::PathBuf::from(&f);
                    let label = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone());
                    let r = dir_node(app, ui, &p, &label, "folder", 0, t).on_hover_text(&f);
                    r.context_menu(|ui| {
                        if ui.button(tl!("Remove Folder from Favorites")).clicked() {
                            let _ = app.run("project.removeFolder", json!({"path": f}));
                            ui.close();
                        }
                        path_items(app, ui, &p, true);
                    });
                }
            }
            #[cfg(target_arch = "wasm32")]
            ui.label(egui::RichText::new(tl!("This browser can't open local folders: use Chrome or Edge")).small().weak());
        }
    });
    // Spatial Bookmarks.
    let marks: Vec<String> = app.session.map().bookmarks.iter().map(|b| b.name.clone()).collect();
    node(ui, egui::Id::unique(("qgis_browser_marks", generation)), false, "bookmark", tl!("Spatial Bookmarks"), t, |ui| {
        if marks.is_empty() {
            ui.label(egui::RichText::new(tl!("None yet: View › New Spatial Bookmark")).small().weak());
        }
        for m in marks {
            if leaf(ui, "bookmark", &m, t).double_clicked() {
                let _ = app.run("bookmark.go", json!({"name": m}));
            }
        }
    });
    // The desktop's folders: the project's, the home folder and the roots.
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(home) = app.session.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()) {
            let r = dir_node(app, ui, &home, tl!("Project Home"), "project_home", 0, t).on_hover_text(home.display().to_string());
            r.context_menu(|ui| path_items(app, ui, &home, true));
        }
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from) {
            let r = dir_node(app, ui, &home, tl!("Home"), "home", 0, t).on_hover_text(home.display().to_string());
            r.context_menu(|ui| path_items(app, ui, &home, true));
        }
        for root in roots() {
            let label = root.display().to_string();
            dir_node(app, ui, &root, &label, "drive", 0, t);
        }
    }
    // KHGIS's own map styles: a double-click sets one as the basemap.
    node(ui, egui::Id::unique(("qgis_browser_map_styles", generation)), false, "basemap", tl!("KHGIS Map Styles"), t, |ui| {
        for (id, name, _, about) in rustgis_engine::render::rustgis_tiles::khgis_styles::listed() {
            let r =
                leaf(ui, "basemap", tl!(name), t).on_hover_text(format!("{}\n{}", tl!(about), tl!("Double-click to make it the basemap")));
            if r.double_clicked() {
                if let Err(e) = app.run("map.styleBasemap", json!({"style": id})) {
                    app.session.notify(e, true);
                } else {
                    let _ = app.run("map.basemap", json!({"name": "blank", "keepTiles": true}));
                }
            }
        }
    });
    // XYZ Tiles: the web basemaps, a double-click adds one.
    node(ui, egui::Id::unique(("qgis_browser_xyz", generation)), false, "xyz", tl!("XYZ Tiles"), t, |ui| {
        for (name, url, attribution, max_zoom) in rustgis_engine::sample::WEB_BASEMAPS {
            let r = leaf(ui, "basemap", name, t).on_hover_text(tl!("Double-click to add it to the map"));
            if r.double_clicked() {
                let id = name.to_ascii_lowercase().replace(' ', "-");
                let p = json!({"url": url, "name": name, "attribution": attribution, "maxZoom": max_zoom, "id": id, "kind": "raster"});
                if let Err(e) = app.run("map.addTiles", p) {
                    app.session.notify(e, true);
                }
            }
        }
    });
    // The saved connections, by kind, as QGIS's Browser lists its providers: each opens to what
    // it offers (Data Sources' tree), and New Connection… adds one of that kind.
    let list = crate::sourcespane::connections_snapshot(app);
    for (icon, label, kinds) in CONNECTION_NODES {
        let database = kinds.iter().any(|k| rustgis_engine::connections::DATABASE_KINDS.contains(k));
        if database && cfg!(target_arch = "wasm32") {
            continue;
        }
        let id = egui::Id::unique(("qgis_browser_connections", label, generation));
        node(ui, id, false, icon, tl!(label), t, |ui| {
            for c in list.iter().filter(|c| kinds.contains(&c.kind.as_str())) {
                crate::sourcespane::connection_row(app, ui, t, c);
            }
            let first = kinds.first().copied().unwrap_or("service");
            if leaf(ui, "plus", tl!("New Connection…"), t).clicked()
                && let Err(e) = app.run("ui.connection", json!({"kind": first}))
            {
                app.session.notify(e, true);
            }
        });
    }
    // The project's maps and layouts.
    node(ui, egui::Id::unique(("qgis_browser_project", generation)), true, "logo", tl!("Project"), t, |ui| {
        let maps: Vec<String> = app.session.project.maps.iter().map(|m| m.name.clone()).collect();
        let active = app.session.project.active_map;
        for (i, m) in maps.iter().enumerate() {
            let shown = if i == active { format!("{m} ●") } else { m.clone() };
            let r = leaf(ui, "map", &shown, t);
            if r.double_clicked() || r.clicked() {
                let _ = app.run("map.activate", json!({"name": m}));
            }
            r.context_menu(|ui| crate::panes::map_menu(app, ui, m));
        }
        let layouts: Vec<String> = app.session.project.layouts.iter().map(|l| l.name.clone()).collect();
        for n in layouts {
            let r = leaf(ui, "new_layout", &n, t).on_hover_text(tl!("Double-click to open the layout"));
            if r.double_clicked() {
                let _ = app.run("layout.activate", json!({"name": n}));
            }
            r.context_menu(|ui| crate::panes::layout_menu(app, ui, &n));
        }
    });
}

/// The file system's roots: `/`, or each drive on Windows.
#[cfg(not(target_arch = "wasm32"))]
fn roots() -> Vec<std::path::PathBuf> {
    if cfg!(windows) {
        (b'C'..=b'Z').map(|d| std::path::PathBuf::from(format!("{}:\\", d as char))).filter(|p| p.is_dir()).collect()
    } else {
        vec![std::path::PathBuf::from("/")]
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use crate::RustGisApp;

    /// A favorite folder opens on a click of its name; a double-click on a file adds it.
    #[test]
    fn favorites_open_and_a_file_is_added() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Provinces")).unwrap();
        let geojson = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"n":1},"geometry":{"type":"Point","coordinates":[104.9,11.5]}}]}"#;
        std::fs::write(dir.path().join("Provinces").join("wells.geojson"), geojson).unwrap();
        std::fs::write(dir.path().join("notes.docx"), b"x").unwrap();
        let mut app = RustGisApp::with_sample();
        let _ = app.run("ui.language", json!({"code": "en"}));
        app.ui.qgis_layout = true;
        app.run("project.addFolder", json!({"path": dir.path().display().to_string()})).unwrap();
        let name = dir.path().file_name().unwrap().to_string_lossy().to_string();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_max_steps(64).build_ui_state(
            |ui, app: &mut RustGisApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        h.get_by_label("Browser").click();
        h.run_steps(3);
        assert!(h.query_by_label("Favorites").is_some());
        h.get_by_label(&name).click();
        h.run_steps(3);
        assert!(h.query_by_label("notes.docx").is_none(), "only data is listed");
        h.get_by_label("Provinces").click();
        h.run_steps(3);
        // A click picks it: its properties show under the tree.
        h.get_by_label("wells.geojson").click();
        h.run_steps(3);
        assert!(h.query_all_by_label("Properties").next().is_some(), "its properties show");
        // The tree's row (the properties name the file too).
        let file = h.get_by_role_and_label(egui::accesskit::Role::TreeItem, "wells.geojson");
        file.click();
        file.click();
        // Read on a thread of its own (and its properties beside it).
        for _ in 0..200 {
            h.run_steps(1);
            if h.state().session.map().layer_by_name("wells").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20)); // test-wait: the folder is read on a thread of its own, polled as the app polls it
        }
        let app = h.state();
        let notices: Vec<&str> = app.session.notices.iter().map(|n| n.text.as_str()).collect();
        let layers: Vec<&str> = app.session.map().layers.iter().map(|l| l.name.as_str()).collect();
        assert!(
            app.session.map().layer_by_name("wells").is_some(),
            "added by a double-click: selected {:?}, layers {layers:?}, notices {notices:?}, choosing {}",
            app.ui.qgis.browse.selected,
            app.ui.choosing.len()
        );
    }

    /// Files show the icon of the geometry they hold, as QGIS's Browser does.
    #[test]
    fn files_show_their_geometrys_icon() {
        use super::geometry_icon;
        let dir = tempfile::tempdir().unwrap();
        let shp = |t: i32| {
            let mut b = vec![0u8; 100];
            b[32..36].copy_from_slice(&t.to_le_bytes());
            b
        };
        let cases = [
            ("p.shp", shp(1), Some("point_layer")),
            ("l.shp", shp(3), Some("line_layer")),
            ("a.shp", shp(5), Some("polygon_layer")),
            ("z.shp", shp(15), Some("polygon_layer")),
            ("t.dbf", vec![3u8; 40], Some("table")),
            (
                "r.geojson",
                br#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"MultiLineString","coordinates":[]}}]}"#
                    .to_vec(),
                Some("line_layer"),
            ),
            ("k.kml", b"<kml><Placemark><Polygon><outerBoundaryIs/></Polygon></Placemark></kml>".to_vec(), Some("polygon_layer")),
            ("x.csv", b"a,b\n1,2\n".to_vec(), None),
        ];
        for (name, bytes, want) in cases {
            let p = dir.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            assert_eq!(geometry_icon(&p), want, "{name}");
        }
    }

    /// A zip opens in place as a folder does, listing its layers with their geometry's icons; a
    /// double-click on one adds that layer alone.
    #[test]
    fn a_zip_opens_to_its_layers_and_one_is_added() {
        let dir = tempfile::tempdir().unwrap();
        let point = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"n":1},"geometry":{"type":"Point","coordinates":[104.9,11.5]}}]}"#;
        let line = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"n":1},"geometry":{"type":"LineString","coordinates":[[104.9,11.5],[105.0,11.6]]}}]}"#;
        let zip = rustgis_engine::data::zip::write(&[
            ("data/wells.geojson".to_string(), point.as_bytes().to_vec()),
            ("data/roads.geojson".to_string(), line.as_bytes().to_vec()),
        ])
        .unwrap();
        std::fs::write(dir.path().join("Province boundary.zip"), zip).unwrap();
        let mut app = RustGisApp::with_sample();
        let _ = app.run("ui.language", json!({"code": "en"}));
        app.ui.qgis_layout = true;
        app.run("project.addFolder", json!({"path": dir.path().display().to_string()})).unwrap();
        let name = dir.path().file_name().unwrap().to_string_lossy().to_string();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_max_steps(64).build_ui_state(
            |ui, app: &mut RustGisApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        h.get_by_label("Browser").click();
        h.run_steps(3);
        h.get_by_label(&name).click();
        h.run_steps(3);
        h.get_by_label("Province boundary.zip").click();
        // Listed on a thread of its own.
        for _ in 0..200 {
            h.run_steps(1);
            if h.query_by_label("roads").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20)); // test-wait: the folder is read on a thread of its own, polled as the app polls it
        }
        assert!(h.query_by_label("wells").is_some(), "its layers are listed");
        // A click shows its properties under the tree, read off the frame.
        h.get_by_label("wells").click();
        for _ in 0..200 {
            h.run_steps(1);
            if h.query_all_by_label("EPSG:4326").next().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20)); // test-wait: the folder is read on a thread of its own, polled as the app polls it
        }
        assert!(h.query_all_by_label("Features").next().is_some(), "its properties show");
        assert!(h.query_all_by_label("EPSG:4326").next().is_some(), "with its coordinate system");
        let layer = h.get_by_label("roads");
        layer.click();
        layer.click();
        for _ in 0..200 {
            h.run_steps(1);
            if h.state().session.map().layer_by_name("roads").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20)); // test-wait: the folder is read on a thread of its own, polled as the app polls it
        }
        assert!(h.state().session.map().layer_by_name("roads").is_some(), "added by a double-click");
        assert!(h.state().session.map().layer_by_name("wells").is_none(), "only the one picked");
    }
}
