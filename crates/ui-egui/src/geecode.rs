//! Earth Engine Code: a pane to write JavaScript for Google Earth Engine and run it, as Earth
//! Engine's own Code Editor does. The script's layers go on KHGIS's map; what it prints and charts
//! shows in the Console under it, with an Inspector (every layer's values where the map is
//! clicked), its Tasks (exports, run to Drive or brought into KHGIS) and the widgets it makes.
//!
//! The script runs in the browser (`Services::gee`), with Google's own client, and reaches Earth
//! Engine one of two ways: through the KHGIS GEE bridge, which signs in for everyone and only
//! reads and computes, or with the user's own Google account and Cloud project.

mod chart;
mod examples;
mod link;

use egui::{Color32, RichText, Ui, vec2};
use serde_json::{Value, json};

use crate::scriptcolor::Palette;
use crate::theme::Tokens;
use crate::{GeeEvents, RightPane, RustGisApp, Slot};
use examples::EXAMPLES;
pub(crate) use link::{copy_link, open_link};

/// Where the scripts and the account's settings are kept in this browser.
const PREF: &str = "gee_code";
/// The project's own script.
const TOOL_KEY: &str = "gee_code";
/// The Code Editor, to open a script copied from here in.
const EDITOR: &str = "https://code.earthengine.google.com/";
/// KHGIS in the browser, where scripts run.
const ONLINE: &str = "https://khgeo.github.io/KHGIS/";
/// The most lines the Console keeps.
const MOST: usize = 400;
/// The longest script kept with a project.
const LONGEST: usize = 400_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Console,
    Inspector,
    Tasks,
}

/// One line of the Console.
#[derive(Clone, Debug)]
enum Line {
    /// Earth Engine is computing it: what kind of thing.
    Wait(String),
    Said {
        kind: String,
        value: Value,
    },
    Error {
        text: String,
        line: Option<usize>,
    },
    Widget(Value),
    Note(String),
}

#[derive(Clone, Debug)]
struct Task {
    id: u64,
    what: String,
    place: String,
    name: String,
    detail: Value,
    state: String,
    error: String,
}

#[derive(Default)]
pub struct State {
    loaded: bool,
    pub code: String,
    name: String,
    /// The code as last saved or loaded, to know whether it was changed.
    kept: String,
    scripts: Vec<(String, String)>,
    tab: Tab,
    lines: Vec<(u64, Line)>,
    events: GeeEvents,
    running: bool,
    /// What the script is doing.
    status: String,
    /// The script answers clicks and widgets, though it has run through.
    alive: bool,
    /// The layers it drew: its own number for each, its name in the Layers pane, and the script's
    /// map it is on.
    layers: Vec<(u64, String, u64)>,
    /// The script's maps on show, when it has several (see `maps`).
    maps: Vec<u64>,
    /// Its widgets, on the map and in its app's root.
    on_map: Vec<Value>,
    root: Vec<Value>,
    tasks: Vec<Task>,
    inspect: bool,
    asked: u64,
    place: Option<(f64, f64)>,
    found: Vec<(String, Result<Value, String>)>,
    follows_clicks: bool,
    bad_line: Option<usize>,
    account: bool,
    /// The user's own Google account, not the bridge.
    own: bool,
    client_id: String,
    project: String,
    token: String,
    /// When the token ends (the interface's clock, seconds).
    token_ends: f64,
    signing: Option<Slot<Result<(String, f64), String>>>,
    /// Run once signed in.
    then_run: bool,
    height: f32,
    /// The link being pasted, in the Link menu.
    link: String,
}

// ------------------------------------------------------------------------------ kept

fn load(app: &mut RustGisApp) {
    if app.ui.gee_code.loaded {
        return;
    }
    app.ui.gee_code.loaded = true;
    let kept =
        app.services.load_pref.as_ref().and_then(|l| l(PREF)).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
    let st = &mut app.ui.gee_code;
    let text = |k: &str| kept[k].as_str().unwrap_or_default().to_string();
    st.own = kept["own"] == true;
    st.client_id = text("clientId");
    st.project = text("project");
    st.scripts = kept["scripts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["name"].as_str()?.to_string(), s["code"].as_str()?.to_string())))
        .collect();
    if st.code.is_empty() {
        st.code = text("draft");
        st.name = text("name");
        if st.code.trim().is_empty() {
            st.code = EXAMPLES[0].1.to_string();
            st.name.clear();
        }
        st.kept = st.code.clone();
    }
}

/// Keeps the scripts and settings in this browser (never the token).
fn store(app: &RustGisApp) {
    let st = &app.ui.gee_code;
    if let Some(save) = &app.services.save_pref {
        let scripts: Vec<Value> = st.scripts.iter().map(|(n, c)| json!({"name": n, "code": c})).collect();
        let v =
            json!({"own": st.own, "clientId": st.client_id, "project": st.project, "scripts": scripts, "draft": st.code, "name": st.name});
        save(PREF, &v.to_string());
    }
}

/// Keeps the script with the project, once there is one of the user's own.
pub(crate) fn keep_in_project(app: &mut RustGisApp) {
    let st = &app.ui.gee_code;
    if !st.loaded || st.code.trim().is_empty() || st.code.len() > LONGEST || EXAMPLES.iter().any(|e| e.1 == st.code) {
        return;
    }
    let v = json!({"name": st.name, "code": st.code});
    let settings = &mut app.session.project.tool_settings;
    if settings.get(TOOL_KEY) != Some(&v) {
        settings.insert(TOOL_KEY.to_string(), v);
    }
}

/// The script of the project now open, if it has one; a script changed and not saved goes to My
/// Scripts first.
pub(crate) fn follow_project(app: &mut RustGisApp) {
    let Some(v) = app.session.project.tool_settings.get(TOOL_KEY).cloned() else { return };
    let (Some(code), name) = (v["code"].as_str(), v["name"].as_str().unwrap_or_default()) else { return };
    load(app);
    if app.ui.gee_code.code == code {
        return;
    }
    let st = &mut app.ui.gee_code;
    if st.code != st.kept {
        let own = std::mem::take(&mut st.code);
        let name = if st.name.is_empty() { "Draft".to_string() } else { st.name.clone() };
        keep_script(st, &name, own);
    }
    open(st, name, code);
    store(app);
}

fn open(st: &mut State, name: &str, code: &str) {
    st.code = code.to_string();
    st.kept = st.code.clone();
    st.name = name.to_string();
    st.bad_line = None;
}

fn keep_script(st: &mut State, name: &str, code: String) {
    match st.scripts.iter_mut().find(|s| s.0 == name) {
        Some(s) => s.1 = code,
        None => st.scripts.push((name.to_string(), code)),
    }
    st.scripts.sort_by_key(|s| s.0.to_lowercase());
}

// ------------------------------------------------------------------------------ running

fn push(st: &mut State, id: u64, line: Line) {
    st.lines.push((id, line));
    if st.lines.len() > MOST {
        st.lines.remove(0);
    }
}

/// The map's view as a script reads it.
fn view(app: &mut RustGisApp) -> Value {
    let extent = app.session.run("map.extent", &Value::Null).ok().and_then(|v| v["extent"].as_array().cloned());
    let e: Vec<f64> = extent.into_iter().flatten().filter_map(|v| v.as_f64()).collect();
    let [w, s, east, n] = e[..] else { return Value::Null };
    let (lon, lat) = ((w + east) / 2.0, (s + n) / 2.0);
    // The Code Editor's zoom: tiles of 256 pixels.
    let scale = app.session.scale();
    let ground = scale * 0.0254 / 96.0;
    let zoom = (156_543.034 * lat.to_radians().cos() / ground.max(1e-6)).log2();
    json!({"center": [lon, lat], "zoom": zoom.round().clamp(0.0, 24.0), "bounds": [w, s, east, n], "scale": ground})
}

fn run(app: &mut RustGisApp, now: f64) {
    if app.services.gee.is_none() {
        return;
    }
    // A link pasted where the script goes is opened, not run.
    if link::google(&app.ui.gee_code.code) || app.ui.gee_code.code.trim().starts_with(&format!("{ONLINE}#gee=")) {
        let text = std::mem::take(&mut app.ui.gee_code.code);
        if let Err(e) = open_link(app, &text) {
            app.session.notify(e, true);
        }
        return;
    }
    let st = &mut app.ui.gee_code;
    if st.own && (st.token.is_empty() || now > st.token_ends) {
        st.then_run = true;
        sign_in(app);
        return;
    }
    clear_run(app);
    crate::geelulc::load(app);
    let (bridge, bridge_token) = crate::geelulc::bridge(app);
    let view = view(app);
    let st = &app.ui.gee_code;
    let message = if st.own {
        json!({"code": st.code, "token": st.token, "project": st.project.trim(), "view": view})
    } else {
        let base = format!("{bridge}/ee");
        json!({"code": st.code, "token": bridge_token, "bridge": base, "base": base, "project": "khgis", "view": view})
    };
    store(app);
    let events = GeeEvents::default();
    if let Some(g) = &app.services.gee {
        (g.start)(&message, events.clone());
    }
    let st = &mut app.ui.gee_code;
    st.events = events;
    (st.running, st.alive) = (true, true);
    st.status = tl!("Loading…").to_string();
    st.tab = Tab::Console;
}

/// Takes away what the last run made.
fn clear_run(app: &mut RustGisApp) {
    close_views(app);
    for (_, name, _) in std::mem::take(&mut app.ui.gee_code.layers) {
        drop_layer(app, &name);
    }
    let st = &mut app.ui.gee_code;
    st.maps.clear();
    st.lines.clear();
    st.tasks.clear();
    st.on_map.clear();
    st.root.clear();
    st.found.clear();
    st.place = None;
    st.follows_clicks = false;
    st.bad_line = None;
    app.map.invalidate();
}

/// Takes a layer of the script's off the map, if it is still there (it may have been removed or
/// renamed in the Layers pane).
fn drop_layer(app: &mut RustGisApp, name: &str) {
    if app.session.map().tiles.iter().any(|t| t.name == name) {
        let _ = app.session.run("map.removeTiles", &json!({"name": name}));
    }
}

/// Shows one map again, if the views shown are a script's.
fn close_views(app: &mut RustGisApp) {
    if app.ws.views.iter().any(|v| v.script.is_some()) {
        let _ = app.run("ui.mapViews", json!({"count": 1, "arrange": "auto"}));
    }
}

/// The view that shows the script's map `map`.
fn view_of(app: &RustGisApp, map: u64) -> Option<usize> {
    app.ws.views.iter().position(|v| v.script == Some(map))
}

/// The maps a script shows: one is KHGIS's own; two to four are views of it, each with its own
/// layers over what the map shows, set out as the script sets them (side by side, one above the
/// other, or wiped by a line), and moving together where the script links them.
fn maps(app: &mut RustGisApp, m: &Value) {
    let list: Vec<(u64, String)> = m["maps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| Some((x["id"].as_u64()?, x["title"].as_str().unwrap_or_default().to_string())))
        .take(crate::mapviews::MAX_VIEWS)
        .collect();
    let ids: Vec<u64> = list.iter().map(|x| x.0).collect();
    if ids.len() < 2 {
        close_views(app);
        app.ui.gee_code.maps = ids;
        return;
    }
    let arrange = m["arrange"].as_str().unwrap_or("auto");
    let linked = m["linked"] == true;
    // The same maps, told again: their titles, or whether they are linked, changed.
    let now: Vec<Option<u64>> = app.ws.views.iter().map(|v| v.script).collect();
    if now == ids.iter().map(|i| Some(*i)).collect::<Vec<_>>() {
        for (v, (_, title)) in app.ws.views.iter_mut().zip(&list) {
            v.title.clone_from(title);
        }
    } else {
        close_views(app);
        let own = |n: &str| app.ui.gee_code.layers.iter().any(|l| l.1 == n);
        let map = app.session.map();
        let shown = map.layers.iter().filter(|l| l.visible).map(|l| l.name.clone());
        let base: Vec<String> = shown.chain(map.tiles.iter().filter(|t| t.visible && !own(&t.name)).map(|t| t.name.clone())).collect();
        let views: Vec<Value> = list
            .iter()
            .enumerate()
            .map(|(k, (id, title))| {
                let mine = app.ui.gee_code.layers.iter().filter(|l| l.2 == *id).map(|l| l.1.clone());
                let layers: Vec<String> = base.iter().cloned().chain(mine).collect();
                let title = if title.is_empty() { format!("{} {}", tl!("Map"), k + 1) } else { title.clone() };
                json!({"layers": layers, "title": title})
            })
            .collect();
        if let Err(e) = app.run("ui.mapViews", json!({"views": views, "active": 0})) {
            app.session.notify(e, true);
            return;
        }
        for (v, id) in app.ws.views.iter_mut().zip(&ids) {
            v.script = Some(*id);
        }
        app.ws.wipe_at = None;
    }
    let _ = app.run("ui.mapViews", json!({"arrange": arrange, "together": linked}));
    // The room a view now has, for a script that fits a place in it before it is drawn.
    let (w, h) = app.session.view_size;
    let full = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w as f32, h as f32));
    let r = crate::mapviews::rects(full, ids.len(), app.ws.view_arrange)[0];
    if app.ui.gee_code.maps != ids {
        app.session.view_size = (f64::from(r.width()), f64::from(r.height()));
    }
    app.ui.gee_code.maps = ids;
    app.map.invalidate();
}

/// Shows or hides a script's layer in the view of the map it is on.
fn show_layer(app: &mut RustGisApp, name: &str, map: u64, on: bool) {
    let view = view_of(app, map);
    let here = view.is_none_or(|k| k == app.ws.active_view);
    let _ = app.session.run("map.setTiles", &json!({"name": name, "visible": on && here}));
    // The other views show what they list; the one worked in lists it too, for when it is left.
    for (k, v) in app.ws.views.iter_mut().enumerate() {
        if let Some(l) = &mut v.layers {
            l.retain(|n| n != name);
            if on && Some(k) == view {
                l.push(name.to_string());
            }
        }
    }
}

fn stop(app: &mut RustGisApp) {
    if let Some(g) = &app.services.gee {
        (g.stop)();
    }
    let st = &mut app.ui.gee_code;
    (st.running, st.alive) = (false, false);
    st.status.clear();
    for (_, l) in &mut st.lines {
        if matches!(l, Line::Wait(_)) {
            *l = Line::Note(tl!("Stopped").to_string());
        }
    }
}

fn tell(app: &RustGisApp, m: &Value) {
    if let Some(g) = app.services.gee.as_ref().filter(|_| app.ui.gee_code.alive) {
        (g.post)(m);
    }
}

fn sign_in(app: &mut RustGisApp) {
    let st = &mut app.ui.gee_code;
    if st.client_id.trim().is_empty() || st.project.trim().is_empty() {
        st.account = true;
        st.then_run = false;
        push(st, 0, Line::Error { text: tl!("Give your Cloud project and OAuth client ID first (Account).").to_string(), line: None });
        return;
    }
    let slot: Slot<Result<(String, f64), String>> = Default::default();
    if let Some(g) = &app.services.gee {
        (g.sign_in)(app.ui.gee_code.client_id.trim(), slot.clone());
    }
    app.ui.gee_code.signing = Some(slot);
}

/// A name for a layer the script draws, unlike the other tile layers'.
fn fresh(app: &RustGisApp, name: &str) -> String {
    let taken = |n: &str| app.session.map().tiles.iter().any(|t| t.name == n) || app.session.map().layer_by_name(n).is_some();
    let name: String = name.chars().take(100).collect();
    if !taken(&name) {
        return name;
    }
    (2..).map(|k| format!("{name} ({k})")).find(|n| !taken(n)).unwrap_or(name)
}

/// Lands what the script said since the last frame.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    if let Some(r) = app.ui.gee_code.signing.as_ref().and_then(|s| s.lock().unwrap_or_else(|e| e.into_inner()).take()) {
        let st = &mut app.ui.gee_code;
        st.signing = None;
        match r {
            Ok((token, seconds)) => {
                st.token = token;
                st.token_ends = now + (seconds - 60.0).max(30.0);
                if std::mem::take(&mut st.then_run) {
                    run(app, now);
                }
            }
            Err(e) => {
                st.then_run = false;
                push(st, 0, Line::Error { text: e, line: None });
            }
        }
    }
    let events: Vec<Value> = std::mem::take(&mut *app.ui.gee_code.events.lock().unwrap_or_else(|e| e.into_inner()));
    if events.is_empty() {
        return;
    }
    for m in events {
        land(app, &m);
    }
    ctx.request_repaint();
}

fn land(app: &mut RustGisApp, m: &Value) {
    let id = m["id"].as_u64().unwrap_or(0);
    let text = |k: &str| m[k].as_str().unwrap_or_default().to_string();
    let st = &mut app.ui.gee_code;
    match m["t"].as_str().unwrap_or_default() {
        "status" => {
            st.status = if m["text"] == "connecting" { tl!("Connecting to Earth Engine…") } else { tl!("Running…") }.to_string();
        }
        "idle" => {
            st.running = false;
            st.status.clear();
        }
        "failed" => {
            let connecting = st.status == tl!("Connecting to Earth Engine…");
            (st.running, st.alive) = (false, false);
            st.status.clear();
            push(st, 0, Line::Error { text: text("text"), line: None });
            if connecting && !st.own {
                let hint = "Earth Engine didn't answer through the KHGIS GEE bridge. If the bridge was deployed before Earth Engine Code, run its deploy command again (packaging/gee-bridge/README.md), or use your own Google account (Account).";
                push(st, 0, Line::Note(tl!(hint).to_string()));
            }
        }
        "error" => {
            let line = m["line"].as_u64().map(|l| l as usize);
            st.bad_line = st.bad_line.or(line);
            let said = text("text");
            // Drawn or imported in the Code Editor, a name isn't in the text copied from there.
            let name = said.strip_suffix(" is not defined").and_then(|s| s.rsplit([' ', ':']).next()).map(str::to_string);
            push(st, 0, Line::Error { text: said, line });
            if let Some(name) = name {
                let hint = "Is {name} one of the Imports in Google's Code Editor? Click the icon beside Imports there, copy the code it shows, and paste it at the top of this script.";
                push(st, 0, Line::Note(crate::i18n::fmt(hint, &[("name", &name)])));
            }
        }
        "note" => push(st, 0, Line::Note(tl!(text("text").as_str()).to_string())),
        "print" => {
            let line = if m["widget"].is_object() {
                Line::Widget(m["widget"].clone())
            } else if let Some(k) = m["wait"].as_str() {
                Line::Wait(k.to_string())
            } else {
                Line::Said { kind: String::new(), value: m["value"].clone() }
            };
            push(st, id, line);
        }
        "printed" => {
            let line = match m["error"].as_str() {
                Some(e) => Line::Error { text: e.to_string(), line: None },
                None => Line::Said { kind: text("type"), value: m["value"].clone() },
            };
            if let Some(l) = st.lines.iter_mut().find(|l| l.0 == id) {
                l.1 = line;
            }
        }
        "widget" => match m["place"].as_str() {
            Some("console") => {
                if let Some(l) = st.lines.iter_mut().find(|l| l.0 == id) {
                    l.1 = Line::Widget(m["tree"].clone());
                }
            }
            place => {
                let list = if place == Some("map") { &mut st.on_map } else { &mut st.root };
                if let Some(w) = list.iter_mut().find(|w| w["id"] == m["tree"]["id"]) {
                    *w = m["tree"].clone();
                }
            }
        },
        "widgets" => {
            let trees = m["trees"].as_array().cloned().unwrap_or_default();
            *(if m["place"] == "map" { &mut st.on_map } else { &mut st.root }) = trees;
        }
        "clicks" => st.follows_clicks = m["on"] == true,
        "maps" => maps(app, m),
        "layer" => layer(app, m, id),
        "layerGone" => {
            if let Some(k) = st.layers.iter().position(|l| l.0 == id) {
                let (_, name, _) = st.layers.remove(k);
                drop_layer(app, &name);
                app.map.invalidate();
            }
        }
        "layerLook" => {
            if let Some((_, name, map)) = st.layers.iter().find(|l| l.0 == id).cloned()
                && app.session.map().tiles.iter().any(|t| t.name == name)
            {
                let _ = app.session.run("map.setTiles", &json!({"name": name, "opacity": m["opacity"]}));
                show_layer(app, &name, map, m["shown"] == true);
                app.map.invalidate();
            }
        }
        "center" => {
            let (Some(lon), Some(lat)) = (m["lon"].as_f64(), m["lat"].as_f64()) else { return };
            let mut p = json!({"lon": lon, "lat": lat});
            if let Some(z) = m["zoom"].as_f64() {
                p["scale"] = json!(156_543.034 * lat.to_radians().cos() / z.clamp(0.0, 24.0).exp2() * 96.0 / 0.0254);
            }
            go(app, m, "map.goToXY", &p);
        }
        "fit" => {
            go(app, m, "map.zoomToExtent", &json!({"extent": m["box"]}));
        }
        "basemap" => {
            let want = "The script asks for the map type {type}: choose a basemap in Home, Basemap.";
            let said = crate::i18n::fmt(want, &[("type", &text("type"))]);
            push(st, 0, Line::Note(said));
        }
        "task" => st.tasks.push(Task {
            id,
            what: text("what"),
            place: text("where"),
            name: text("name"),
            detail: m["detail"].clone(),
            state: String::new(),
            error: String::new(),
        }),
        "taskState" => {
            if let Some(k) = st.tasks.iter_mut().find(|k| k.id == id) {
                k.state = text("state");
                k.error = text("error");
            }
        }
        "file" => file(app, &text("name"), &text("url"), id),
        "features" => {
            let p = json!({"fileName": format!("{}.geojson", text("name")), "text": m["geojson"], "name": text("name")});
            let done = app.run("layer.addDataText", p);
            let more = m["more"] == true;
            finish_task(app, id, done.map(|_| ()));
            if more {
                let said = tl!("Only the first 5,000 features were brought in.").to_string();
                push(&mut app.ui.gee_code, 0, Line::Note(said));
            }
        }
        "inspected" if m["n"].as_u64() == Some(st.asked) => {
            let r = m["error"].as_str().map_or_else(|| Ok(m["value"].clone()), |e| Err(e.to_string()));
            st.found.push((text("name"), r));
        }
        _ => {}
    }
}

/// Moves the view the script's map is in, and those that move with it.
fn go(app: &mut RustGisApp, m: &Value, command: &str, p: &Value) {
    let own = m["map"].as_u64().and_then(|i| view_of(app, i)).filter(|k| app.ws.views[*k].camera.is_some());
    if let Some(k) = own {
        crate::mapviews::in_view(app, k, |app| {
            let _ = app.session.run(command, p);
        });
    } else {
        let _ = app.run(command, p.clone());
    }
}

fn layer(app: &mut RustGisApp, m: &Value, id: u64) {
    let name = m["name"].as_str().unwrap_or("Layer").to_string();
    if let Some(e) = m["error"].as_str() {
        let text = format!("{name}: {e}");
        push(&mut app.ui.gee_code, 0, Line::Error { text, line: None });
        return;
    }
    let old = app.ui.gee_code.layers.iter().position(|l| l.0 == id).map(|k| app.ui.gee_code.layers.remove(k));
    if let Some((_, was, _)) = old {
        drop_layer(app, &was);
    }
    let name = fresh(app, &name);
    let p = json!({"url": m["url"], "name": name, "overlay": true, "kind": "raster", "attribution": "Google Earth Engine", "opacity": m["opacity"]});
    match app.run("map.addTiles", p) {
        Ok(_) => {
            let map = m["map"].as_u64().unwrap_or(0);
            show_layer(app, &name, map, m["shown"] != false);
            app.ui.gee_code.layers.push((id, name, map));
        }
        Err(e) => push(&mut app.ui.gee_code, 0, Line::Error { text: e, line: None }),
    }
    app.map.invalidate();
}

fn file(app: &mut RustGisApp, name: &str, url: &str, id: u64) {
    let done = if app.ui.gee_code.own {
        app.run("ui.addUrl", json!({"url": url, "name": fresh(app, name), "whole": true})).map(|_| ())
    } else {
        crate::geelulc::add_file(app, &json!({"name": name, "url": url}))
            .map(|_| ())
            .ok_or_else(|| "the file couldn't be added".to_string())
    };
    finish_task(app, id, done);
}

fn finish_task(app: &mut RustGisApp, id: u64, done: Result<(), String>) {
    if let Some(k) = app.ui.gee_code.tasks.iter_mut().find(|k| k.id == id) {
        (k.state, k.error) = match done {
            Ok(()) => ("ADDED".to_string(), String::new()),
            Err(e) => ("FAILED".to_string(), e),
        };
    }
}

/// A click on the map: what the script's layers hold there (the Inspector), or the script's own
/// answer to it, in map view `view`. Whether it was taken.
pub(crate) fn map_click(app: &mut RustGisApp, at: rustgis_engine::geom::Coord, view: usize) -> bool {
    let st = &app.ui.gee_code;
    if !st.alive || !app.ui.right_open.contains(&RightPane::GeeCode) || !(st.inspect || st.follows_clicks) {
        return false;
    }
    if st.follows_clicks && !st.inspect {
        let map = app.ws.views.get(view).and_then(|v| v.script);
        tell(app, &json!({"t": "click", "lon": at.x, "lat": at.y, "map": map}));
        return true;
    }
    let scale = app.session.scale() * 0.0254 / 96.0;
    let st = &mut app.ui.gee_code;
    st.asked += 1;
    st.place = Some((at.x, at.y));
    st.found.clear();
    st.tab = Tab::Inspector;
    let m = json!({"t": "inspect", "lon": at.x, "lat": at.y, "scale": scale.max(1.0), "n": st.asked});
    tell(app, &m);
    true
}

// ------------------------------------------------------------------------------ the pane

pub(crate) fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    load(app);
    let t = Tokens::get(ui.ctx());
    if app.services.gee.is_none() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tl!("Scripts run in KHGIS in the browser:")).color(t.text_dim));
            ui.hyperlink_to(tl!("open it there"), ONLINE);
        });
    }
    toolbar(app, ui, &t);
    if app.ui.gee_code.account {
        account(app, ui, &t);
    }
    // The editor above, what the script says under it: the line between them moves.
    let whole = ui.available_height();
    let st = &mut app.ui.gee_code;
    if st.height <= 0.0 {
        st.height = whole * 0.5;
    }
    let tall = st.height.clamp(90.0, (whole - 130.0).max(90.0));
    editor(app, ui, &t, tall);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), egui::Sense::drag());
    let ink = if resp.hovered() || resp.dragged() { t.accent } else { t.border_strong };
    ui.painter().line_segment([r.left_center(), r.right_center()], egui::Stroke::new(1.0, ink));
    if resp.on_hover_cursor(egui::CursorIcon::ResizeVertical).dragged() {
        app.ui.gee_code.height = tall + ui.input(|i| i.pointer.delta().y);
    }
    tabs(app, ui, &t);
    egui::ScrollArea::vertical().id_salt("gee_code_said").auto_shrink([false, false]).show(ui, |ui| {
        // A long name is cut, not let out past the pane.
        ui.set_max_width(ui.available_width() - 4.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        match app.ui.gee_code.tab {
            Tab::Console => console(app, ui, &t),
            Tab::Inspector => inspector(app, ui, &t),
            Tab::Tasks => tasks(app, ui, &t),
        }
    });
}

fn toolbar(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let now = ui.input(|i| i.time);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let running = app.ui.gee_code.running;
        let can = app.services.gee.is_some() && app.ui.gee_code.signing.is_none();
        if running {
            if ui.button(format!("■ {}", tl!("Stop"))).clicked() {
                stop(app);
            }
        } else {
            let b = egui::Button::new(RichText::new(format!("▶ {}", tl!("Run"))).color(t.on_accent)).fill(t.accent);
            if ui.add_enabled(can, b).on_hover_text(tl!("Run the script (Ctrl+Enter)")).clicked() {
                run(app, now);
            }
        }
        scripts_menu(app, ui);
        ui.menu_button(tl!("Examples"), |ui| {
            for (name, code) in EXAMPLES {
                if ui.button(tl!(*name)).clicked() {
                    let st = &mut app.ui.gee_code;
                    keep_changed(st);
                    open(st, "", code);
                    store(app);
                    ui.close();
                }
            }
        });
        insert_menu(app, ui);
        link::menu(app, ui);
        let who = if app.ui.gee_code.own { tl!("My account") } else { tl!("KHGIS bridge") };
        if ui.selectable_label(app.ui.gee_code.account, who).on_hover_text(tl!("How the script reaches Earth Engine")).clicked() {
            app.ui.gee_code.account ^= true;
        }
        if running || app.ui.gee_code.signing.is_some() {
            ui.spinner();
            let said = if app.ui.gee_code.signing.is_some() { tl!("Signing in…").to_string() } else { app.ui.gee_code.status.clone() };
            ui.label(RichText::new(said).small().color(t.text_dim));
        }
    });
}

/// A script changed and never saved, put with My Scripts before another takes its place.
fn keep_changed(st: &mut State) {
    if st.code != st.kept && !st.code.trim().is_empty() {
        let name = if st.name.is_empty() { tl!("Draft").to_string() } else { st.name.clone() };
        let code = st.code.clone();
        keep_script(st, &name, code);
    }
}

fn scripts_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("Scripts"), |ui| {
        ui.set_min_width(210.0);
        ui.horizontal(|ui| {
            let st = &mut app.ui.gee_code;
            ui.add(egui::TextEdit::singleline(&mut st.name).hint_text(tl!("Script name")).desired_width(130.0));
            let name = st.name.trim().to_string();
            if ui.add_enabled(!name.is_empty(), egui::Button::new(tl!("Save"))).clicked() {
                let code = st.code.clone();
                st.kept = code.clone();
                keep_script(st, &name, code);
                store(app);
            }
        });
        if ui.button(tl!("New")).clicked() {
            keep_changed(&mut app.ui.gee_code);
            open(&mut app.ui.gee_code, "", "");
            store(app);
            ui.close();
        }
        if ui.button(tl!("Download .js")).clicked() {
            let st = &app.ui.gee_code;
            let name = if st.name.trim().is_empty() { "script".to_string() } else { st.name.trim().replace(['/', '\\', ':'], "_") };
            let said = match &app.services.download {
                Some(d) => d(&format!("{name}.js"), std::sync::Arc::new(st.code.clone().into_bytes())),
                None => Err(tl!("Copy the script instead").to_string()),
            };
            if let Err(e) = said {
                app.session.notify(e, true);
            }
            ui.close();
        }
        if ui.button(tl!("Copy and open the Code Editor")).on_hover_text(tl!("Paste it there: the script is on the clipboard")).clicked() {
            ui.ctx().copy_text(app.ui.gee_code.code.clone());
            ui.ctx().open_url(egui::OpenUrl::new_tab(EDITOR));
            ui.close();
        }
        if app.ui.gee_code.scripts.is_empty() {
            return;
        }
        ui.separator();
        let mut gone = None;
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for (k, (name, code)) in app.ui.gee_code.scripts.clone().iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("🗑").on_hover_text(tl!("Delete")).clicked() {
                        gone = Some(k);
                    }
                    if ui.selectable_label(app.ui.gee_code.name == *name, name).clicked() {
                        keep_changed(&mut app.ui.gee_code);
                        open(&mut app.ui.gee_code, name, code);
                        store(app);
                        ui.close();
                    }
                });
            }
        });
        if let Some(k) = gone {
            app.ui.gee_code.scripts.remove(k);
            store(app);
        }
    });
}

/// KHGIS's own places brought into the script, as the Code Editor's Imports are.
fn insert_menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("Insert"), |ui| {
        let put = |app: &mut RustGisApp, line: Result<String, String>| match line {
            Ok(l) => {
                let st = &mut app.ui.gee_code;
                st.code = format!("{l}\n{}", st.code);
                st.bad_line = None;
            }
            Err(e) => app.session.notify(e, true),
        };
        if ui.button(tl!("Study area")).on_hover_text(tl!("LEE RS Lab's study area, as the variable aoi")).clicked() {
            let line = crate::geelulc::aoi(app).map(|(g, place)| format!("var aoi = ee.Geometry({g});  // {place}"));
            put(app, line);
            ui.close();
        }
        if ui.button(tl!("Map view")).on_hover_text(tl!("The map's box now, as the variable view")).clicked() {
            let v = view(app);
            let line = v["bounds"].as_array().ok_or_else(|| tl!("the view shows no part of the Earth").to_string()).map(|b| {
                let b: Vec<String> = b.iter().filter_map(Value::as_f64).map(|x| format!("{x:.5}")).collect();
                format!("var view = ee.Geometry.Rectangle([{}]);", b.join(", "))
            });
            put(app, line);
            ui.close();
        }
        let layer =
            app.session.active_layer.and_then(|id| app.session.map().layer(id)).filter(|l| !l.is_raster()).map(|l| (l.id, l.name.clone()));
        let label = layer.as_ref().map_or_else(|| tl!("Active layer").to_string(), |l| l.1.clone());
        if ui
            .add_enabled(layer.is_some(), egui::Button::new(label))
            .on_hover_text(tl!("The active layer's features, as a FeatureCollection"))
            .clicked()
            && let Some((id, name)) = layer
        {
            let line = features(app, id, &name);
            put(app, line);
            ui.close();
        }
    });
}

/// Layer `id` as a script's variable.
fn features(app: &RustGisApp, id: u32, name: &str) -> Result<String, String> {
    let l = app.session.map().layer(id).ok_or("no such layer")?;
    let v: Value = serde_json::from_str(&rustgis_engine::data::io::to_geojson_text(&l.dataset).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let text = json!({"type": "FeatureCollection", "features": v["features"]}).to_string();
    if text.len() > LONGEST {
        return Err(crate::i18n::fmt(
            "{name} is too large to write into a script: select fewer features, or upload it to Earth Engine as an asset",
            &[("name", name)],
        ));
    }
    let word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let word = word.trim_matches('_');
    let word = if word.is_empty() || word.starts_with(|c: char| c.is_ascii_digit()) { format!("layer_{word}") } else { word.to_string() };
    Ok(format!("var {word} = ee.FeatureCollection({text});"))
}

fn account(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let was = app.ui.gee_code.own;
        ui.horizontal_wrapped(|ui| {
            let st = &mut app.ui.gee_code;
            ui.radio_value(&mut st.own, false, tl!("KHGIS bridge"))
                .on_hover_text(tl!("No sign-in: the Geoinformatics and Research Lab's Earth Engine. It reads and computes; exports need your own account."));
            ui.radio_value(&mut st.own, true, tl!("My Google account"));
        });
        if app.ui.gee_code.own {
            let mut changed = false;
            egui::Grid::new("gee_code_account").num_columns(2).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                let st = &mut app.ui.gee_code;
                let wide = (ui.available_width() - 110.0).max(120.0);
                for (label, text, hint) in [
                    (tl!("Cloud project"), &mut st.project, "gee-…"),
                    (tl!("OAuth client ID"), &mut st.client_id, "….apps.googleusercontent.com"),
                ] {
                    ui.label(label);
                    changed |= ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(wide)).lost_focus();
                    ui.end_row();
                }
            });
            ui.horizontal_wrapped(|ui| {
                let now = ui.input(|i| i.time);
                let signed = !app.ui.gee_code.token.is_empty() && now < app.ui.gee_code.token_ends;
                let label = if signed { tl!("Signed in") } else { tl!("Sign in with Google") };
                let can = app.services.gee.is_some() && app.ui.gee_code.signing.is_none();
                if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                    changed = true;
                    sign_in(app);
                }
                ui.hyperlink_to(tl!("Make a client ID"), "https://console.cloud.google.com/apis/credentials").on_hover_text(tl!(
                    "Create credentials, OAuth client ID, Web application. Authorized JavaScript origin: this site. Authorized redirect URI: this site's gee-callback.html."
                ));
            });
            ui.label(RichText::new(tl!("The sign-in lasts an hour and is never saved.")).small().color(t.text_dim));
            if changed {
                store(app);
            }
        }
        if was != app.ui.gee_code.own {
            store(app);
        }
    });
}

fn editor(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens, tall: f32) {
    let font = egui::FontId::monospace(12.5);
    let palette = Palette::of(t);
    let now = ui.input(|i| i.time);
    let id = egui::Id::unique("gee_code_editor");
    // Ctrl+Enter runs, before the box takes it as a new line.
    let go = ui.ctx().memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    let bad = app.ui.gee_code.bad_line;
    let wash = t.red.gamma_multiply(0.22);
    egui::Frame::new().fill(t.input).stroke(egui::Stroke::new(1.0, t.input_border)).show(ui, |ui| {
        ui.set_height(tall);
        egui::ScrollArea::both().id_salt("gee_code_scroll").auto_shrink([false, false]).max_height(tall).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let st = &mut app.ui.gee_code;
                let n = st.code.split('\n').count().max(1);
                let numbers = (1..=n).map(|k| format!("{k:>3}")).collect::<Vec<_>>().join("\n");
                egui::Frame::new().inner_margin(egui::Margin { left: 2, right: 6, top: 2, bottom: 2 }).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(numbers).font(font.clone()).color(t.text_disabled)).selectable(false).extend());
                });
                let mut laid = |ui: &Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                    let job = colored(text.as_str(), palette, &font, bad.map(|l| (l, wash)));
                    ui.ctx().fonts_mut(|f| f.layout_job(job))
                };
                let out = ui.add(
                    egui::TextEdit::multiline(&mut st.code)
                        .id(id)
                        .code_editor()
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::same(2))
                        .desired_width((ui.available_width() - 4.0).max(200.0))
                        .desired_rows(((tall - 8.0) / 15.0).max(3.0) as usize)
                        .layouter(&mut laid),
                );
                if out.changed() {
                    st.bad_line = None;
                }
                if out.lost_focus() {
                    store(app);
                }
            });
        });
    });
    if go && !app.ui.gee_code.running && app.ui.gee_code.signing.is_none() {
        run(app, now);
    }
}

/// JavaScript with its colours, its line `bad` washed over.
fn colored(code: &str, p: Palette, font: &egui::FontId, bad: Option<(usize, Color32)>) -> egui::text::LayoutJob {
    const WORDS: [&str; 33] = [
        "var",
        "let",
        "const",
        "function",
        "return",
        "if",
        "else",
        "for",
        "while",
        "do",
        "switch",
        "case",
        "break",
        "continue",
        "new",
        "typeof",
        "in",
        "of",
        "this",
        "true",
        "false",
        "null",
        "undefined",
        "try",
        "catch",
        "finally",
        "throw",
        "delete",
        "instanceof",
        "default",
        "void",
        "class",
        "async",
    ];
    const OURS: [&str; 7] = ["ee", "Map", "print", "ui", "Chart", "Export", "Math"];
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut line = 1;
    let mut put = |job: &mut egui::text::LayoutJob, text: &str, color: Color32| {
        for (k, part) in text.split_inclusive('\n').enumerate() {
            let _ = k;
            let mut f = egui::TextFormat::simple(font.clone(), color);
            if let Some((_, wash)) = bad.filter(|b| b.0 == line) {
                f.background = wash;
            }
            job.append(part, 0.0, f);
            line += usize::from(part.ends_with('\n'));
        }
    };
    let mut rest = code;
    while let Some(c) = rest.chars().next() {
        let run = |keep: &dyn Fn(char) -> bool| rest.char_indices().find(|(_, c)| !keep(*c)).map_or(rest.len(), |(i, _)| i);
        let (n, color) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), p.comment)
        } else if rest.starts_with("/*") {
            (rest.find("*/").map_or(rest.len(), |i| i + 2), p.comment)
        } else if matches!(c, '\'' | '"' | '`') {
            let mut at = None;
            let mut skip = false;
            for (i, x) in rest.char_indices().skip(1) {
                if skip {
                    skip = false;
                } else if x == '\\' {
                    skip = true;
                } else if x == c {
                    at = Some(i + 1);
                    break;
                } else if x == '\n' && c != '`' {
                    at = Some(i);
                    break;
                }
            }
            (at.unwrap_or(rest.len()), p.string)
        } else if c.is_ascii_digit() {
            (run(&|c| c.is_ascii_alphanumeric() || c == '.'), p.number)
        } else if c.is_alphabetic() || matches!(c, '_' | '$') {
            let n = run(&|c| c.is_alphanumeric() || matches!(c, '_' | '$'));
            let word = rest.get(..n).unwrap_or_default();
            let color = if WORDS.contains(&word) {
                p.key
            } else if OURS.contains(&word) {
                p.id
            } else {
                p.text
            };
            (n, color)
        } else if c.is_whitespace() {
            (run(&char::is_whitespace), p.text)
        } else {
            (c.len_utf8(), p.dim)
        };
        let (head, tail) = rest.split_at(n.max(c.len_utf8()));
        put(&mut job, head, color);
        rest = tail;
    }
    job
}

fn tabs(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        let st = &mut app.ui.gee_code;
        let waiting = st.tasks.len();
        let tasks = if waiting > 0 { format!("{} ({waiting})", tl!("Tasks")) } else { tl!("Tasks").to_string() };
        for (tab, name) in [(Tab::Console, tl!("Console").to_string()), (Tab::Inspector, tl!("Inspector").to_string()), (Tab::Tasks, tasks)]
        {
            if ui.selectable_label(st.tab == tab, name).clicked() {
                st.tab = tab;
                st.inspect = tab == Tab::Inspector;
            }
        }
        if st.tab == Tab::Console && !st.lines.is_empty() {
            if ui.small_button(tl!("Copy")).clicked() {
                let all: Vec<String> = st.lines.iter().map(|l| as_text(&l.1)).collect();
                ui.ctx().copy_text(all.join("\n"));
            }
            if ui.small_button(tl!("Clear")).clicked() {
                st.lines.clear();
            }
        }
        if st.follows_clicks && st.tab == Tab::Console {
            ui.label(RichText::new(tl!("Click the map")).small().color(t.accent_text));
        }
    });
}

fn as_text(l: &Line) -> String {
    match l {
        Line::Wait(k) => format!("{k}…"),
        Line::Said { value, .. } => value.as_str().map_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default(), str::to_string),
        Line::Error { text, line } => line.map_or_else(|| text.clone(), |n| format!("{n}: {text}")),
        Line::Widget(w) if w["type"] == "chart" => {
            format!("{}\n{}", w["chart"]["title"].as_str().unwrap_or_default(), chart::csv(&w["chart"]))
        }
        Line::Widget(w) => w["props"]["value"].as_str().unwrap_or_default().to_string(),
        Line::Note(text) => text.clone(),
    }
}

fn console(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    if app.ui.gee_code.lines.is_empty() {
        ui.label(RichText::new(tl!("What the script prints and charts shows here.")).small().color(t.text_dim));
        return;
    }
    let mut said = Vec::new();
    let mut lines = std::mem::take(&mut app.ui.gee_code.lines);
    let mut table = None;
    for (k, (_, l)) in lines.iter_mut().enumerate() {
        ui.push_id(("gee_line", k), |ui| match l {
            Line::Wait(kind) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(format!("{kind}…")).color(t.text_dim));
                });
            }
            Line::Said { kind, value } => tree(ui, None, value, kind, t),
            Line::Error { text, line } => {
                let text =
                    line.map_or_else(|| text.clone(), |n| crate::i18n::fmt("Line {n}: {text}", &[("n", &n.to_string()), ("text", text)]));
                ui.add(egui::Label::new(RichText::new(text).color(t.red)).wrap());
            }
            Line::Note(text) => {
                ui.add(egui::Label::new(RichText::new(text.as_str()).small().color(t.text_dim)).wrap());
            }
            Line::Widget(w) => {
                let chart = w["type"] == "chart";
                widget(ui, w, &mut said, t);
                if chart && w["chart"]["x"].as_array().is_some_and(|x| !x.is_empty()) {
                    ui.horizontal(|ui| {
                        if ui.small_button(tl!("Copy CSV")).clicked() {
                            ui.ctx().copy_text(chart::csv(&w["chart"]));
                        }
                        if ui.small_button(tl!("Add as table")).on_hover_text(tl!("The chart's values as a table of the project")).clicked()
                        {
                            let name = w["chart"]["title"].as_str().filter(|x| !x.is_empty()).unwrap_or("Chart").to_string();
                            table = Some((name, chart::csv(&w["chart"])));
                        }
                    });
                }
            }
        });
        ui.separator();
    }
    app.ui.gee_code.lines = lines;
    for m in said {
        tell(app, &m);
    }
    if let Some((name, csv)) = table
        && let Err(e) = app.run("layer.addDataText", json!({"fileName": "chart.csv", "text": csv, "name": name}))
    {
        app.session.notify(e, true);
    }
}

fn inspector(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    let st = &app.ui.gee_code;
    let Some((lon, lat)) = st.place else {
        let say = if st.alive {
            tl!("Click the map for the layers' values there.")
        } else {
            tl!("Run a script, then click the map for its layers' values.")
        };
        ui.label(RichText::new(say).small().color(t.text_dim));
        return;
    };
    ui.label(RichText::new(format!("{lon:.5}, {lat:.5}")).strong());
    if st.found.is_empty() {
        ui.spinner();
    }
    for (k, (name, r)) in st.found.iter().enumerate() {
        ui.push_id(("gee_found", k), |ui| {
            ui.label(RichText::new(name).color(t.accent_text));
            match r {
                Ok(Value::Object(o)) => {
                    egui::Grid::new("values").num_columns(2).spacing(vec2(12.0, 2.0)).show(ui, |ui| {
                        for (band, v) in o {
                            ui.label(band);
                            ui.label(RichText::new(short(v)).monospace());
                            ui.end_row();
                        }
                    });
                }
                Ok(v) => tree(ui, None, v, "", t),
                Err(e) => {
                    ui.add(egui::Label::new(RichText::new(e).color(t.red)).wrap());
                }
            }
        });
        ui.separator();
    }
}

fn tasks(app: &mut RustGisApp, ui: &mut Ui, t: &Tokens) {
    if app.ui.gee_code.tasks.is_empty() {
        ui.label(RichText::new(tl!("A script's exports wait here.")).small().color(t.text_dim));
        return;
    }
    let own = app.ui.gee_code.own;
    let mut said = Vec::new();
    for k in &app.ui.gee_code.tasks {
        ui.push_id(("gee_task", k.id), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&k.name);
                let place = match k.place.as_str() {
                    "toDrive" => "Google Drive",
                    "toAsset" => "Asset",
                    _ => "Cloud Storage",
                };
                let mut about = format!("{}, {place}", k.what);
                if let Some(s) = k.detail["scale"].as_f64() {
                    about.push_str(&format!(", {} m", chart::number(s)));
                }
                ui.label(RichText::new(about).small().color(t.text_dim));
            });
            ui.horizontal_wrapped(|ui| {
                let busy = matches!(k.state.as_str(), "STARTING" | "READY" | "RUNNING" | "FETCHING" | "PENDING");
                if k.what != "video" && ui.add_enabled(!busy, egui::Button::new(tl!("Bring into KHGIS")).small()).clicked() {
                    said.push(json!({"t": "fetchTask", "id": k.id}));
                }
                let b = ui.add_enabled(own && !busy, egui::Button::new(tl!("Run")).small());
                if b.on_disabled_hover_text(tl!("Exports run with your own Google account (Account)")).clicked() {
                    said.push(json!({"t": "runTask", "id": k.id}));
                }
                if busy {
                    ui.spinner();
                }
                let state = match k.state.as_str() {
                    "" => "",
                    "FETCHING" => tl!("Computing…"),
                    "ADDED" => tl!("Added to the map"),
                    "COMPLETED" => tl!("Done"),
                    "FAILED" => tl!("Failed"),
                    "CANCELLED" => tl!("Cancelled"),
                    _ => tl!("Running…"),
                };
                let ink = if k.state == "FAILED" { t.red } else { t.text_dim };
                ui.label(RichText::new(state).small().color(ink));
            });
            if !k.error.is_empty() {
                ui.add(egui::Label::new(RichText::new(&k.error).small().color(t.red)).wrap());
            }
        });
        ui.separator();
    }
    for m in said {
        tell(app, &m);
    }
}

// ------------------------------------------------------------------------------ values

fn short(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), chart::number),
        other => other.to_string(),
    }
}

/// What a value is called when closed, as the Code Editor's Console names it.
fn title(v: &Value, kind: &str) -> String {
    let count = |k: &str| v[k].as_array().map_or(0, Vec::len);
    let id = v["id"].as_str().map(|i| format!(" {i}")).unwrap_or_default();
    match v {
        Value::Array(a) => format!("List ({})", crate::i18n::fmt("{n} elements", &[("n", &a.len().to_string())])),
        Value::Object(o) => match v["type"].as_str() {
            Some("Image") => format!("Image{id} ({})", crate::i18n::fmt("{n} bands", &[("n", &count("bands").to_string())])),
            Some(c @ ("ImageCollection" | "FeatureCollection")) => {
                format!("{c}{id} ({})", crate::i18n::fmt("{n} elements", &[("n", &count("features").to_string())]))
            }
            Some("Feature") => {
                let g = v["geometry"]["type"].as_str().unwrap_or("no geometry");
                let n = v["properties"].as_object().map_or(0, serde_json::Map::len);
                format!("Feature{id} ({g}, {})", crate::i18n::fmt("{n} properties", &[("n", &n.to_string())]))
            }
            Some("Date") => v["value"].as_f64().map_or_else(|| "Date".to_string(), |ms| format!("Date ({})", chart::date(ms))),
            Some(g @ ("Point" | "Polygon" | "MultiPolygon" | "LineString" | "MultiPoint" | "MultiLineString")) => g.to_string(),
            _ => {
                let name = if kind.is_empty() || matches!(kind, "Dictionary" | "ComputedObject" | "Element") { "Object" } else { kind };
                format!("{name} ({})", crate::i18n::fmt("{n} properties", &[("n", &o.len().to_string())]))
            }
        },
        other => short(other),
    }
}

fn tree(ui: &mut Ui, key: Option<&str>, v: &Value, kind: &str, t: &Tokens) {
    let simple = |v: &Value| !(v.is_array() || v.is_object());
    let lead = |text: String| key.map_or_else(|| text.clone(), |k| format!("{k}: {text}"));
    if simple(v) {
        ui.add(egui::Label::new(RichText::new(lead(short(v))).monospace().size(12.0)).wrap());
        return;
    }
    // A short list of plain values reads on one line.
    if let Value::Array(a) = v
        && a.len() <= 12
        && a.iter().all(simple)
    {
        let text: Vec<String> = a.iter().map(short).collect();
        ui.add(egui::Label::new(RichText::new(lead(format!("[{}]", text.join(", ")))).monospace().size(12.0)).wrap());
        return;
    }
    egui::CollapsingHeader::new(RichText::new(lead(title(v, kind))).size(12.0)).id_salt(key.unwrap_or("value")).show(ui, |ui| match v {
        Value::Array(a) => {
            for (i, x) in a.iter().take(200).enumerate() {
                tree(ui, Some(&i.to_string()), x, "", t);
            }
            if a.len() > 200 {
                ui.label(RichText::new(crate::i18n::fmt("{n} more", &[("n", &(a.len() - 200).to_string())])).small().color(t.text_dim));
            }
        }
        Value::Object(o) => {
            for (k, x) in o.iter().take(400) {
                tree(ui, Some(k), x, "", t);
            }
        }
        _ => {}
    });
}

// ------------------------------------------------------------------------------ widgets

/// The script's widgets put on the map (a legend, an app's controls), in a window over it.
pub(crate) fn windows(app: &mut RustGisApp, ctx: &egui::Context) {
    let st = &app.ui.gee_code;
    if (st.on_map.is_empty() && st.root.is_empty()) || !st.alive {
        return;
    }
    let t = Tokens::get(ctx);
    let mut said = Vec::new();
    let (mut on_map, mut root) = (std::mem::take(&mut app.ui.gee_code.on_map), std::mem::take(&mut app.ui.gee_code.root));
    egui::Window::new(tl!("Earth Engine app"))
        .id(egui::Id::unique("gee_code_app"))
        .default_pos(ctx.content_rect().left_bottom() + vec2(330.0, -330.0))
        .default_width(250.0)
        .constrain(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for w in root.iter_mut().chain(&mut on_map) {
                    widget(ui, w, &mut said, &t);
                }
            });
        });
    (app.ui.gee_code.on_map, app.ui.gee_code.root) = (on_map, root);
    for m in said {
        tell(app, &m);
    }
}

/// Draws widget `w` and those in it; what the user did goes in `said`, for the script.
fn widget(ui: &mut Ui, w: &mut Value, said: &mut Vec<Value>, t: &Tokens) {
    if w["style"]["shown"] == false {
        return;
    }
    let id = w["id"].as_u64().unwrap_or(0);
    let kind = w["type"].as_str().unwrap_or_default().to_string();
    let ink = |k: &str| w["style"][k].as_str().and_then(css);
    let styled = |text: String| {
        let mut r = RichText::new(text);
        if let Some(c) = ink("color") {
            r = r.color(c);
        }
        if let Some(c) = ink("backgroundColor") {
            r = r.background_color(c);
        }
        if matches!(w["style"]["fontWeight"].as_str(), Some("bold" | "600" | "700" | "800" | "900")) {
            r = r.strong();
        }
        let size = &w["style"]["fontSize"];
        let size = size.as_f64().or_else(|| size.as_str().and_then(|s| s.trim_end_matches("px").parse().ok()));
        if let Some(s) = size {
            r = r.size((s as f32).clamp(8.0, 30.0));
        }
        r
    };
    let label = w["props"]["label"].as_str().unwrap_or_default().to_string();
    let on = w["props"]["disabled"] != true;
    let mut new = None;
    match kind.as_str() {
        "chart" => chart::show(ui, &w["chart"], t),
        "label" => {
            let text = short(&w["props"]["value"]);
            // A legend's colour box: a label with nothing in it but its background.
            if text.trim().is_empty() && w["style"]["backgroundColor"].is_string() {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 2.0, ink("backgroundColor").unwrap_or(t.border));
            } else if w["props"]["value"].is_null() {
            } else if let Some(u) = w["props"]["targetUrl"].as_str().filter(|u| u.starts_with("https://")) {
                ui.hyperlink_to(styled(text), u);
            } else {
                ui.add(egui::Label::new(styled(text)).wrap());
            }
        }
        "button" => {
            if ui.add_enabled(on, egui::Button::new(styled(label))).clicked() {
                said.push(json!({"t": "event", "id": id}));
            }
        }
        "checkbox" => {
            let mut v = w["props"]["value"] == true;
            if ui.add_enabled(on, egui::Checkbox::new(&mut v, label)).changed() {
                new = Some(json!(v));
            }
        }
        "slider" => {
            let get = |k: &str, d: f64| w["props"][k].as_f64().unwrap_or(d);
            let (lo, hi, step) = (get("min", 0.0), get("max", 1.0), get("step", 0.01));
            let mut v = get("value", lo);
            // Told when it is let go, as the Code Editor does: each value is a new computation.
            let whole = step == step.trunc() && lo == lo.trunc();
            let s = egui::Slider::new(&mut v, lo..=hi).step_by(step.max(0.0)).max_decimals(if whole { 0 } else { 4 });
            let r = ui.add_enabled(on, s);
            if r.changed() {
                w["props"]["value"] = json!(v);
            }
            let held = egui::Id::unique(("gee_slider", id));
            if r.changed() {
                ui.data_mut(|d| d.insert_temp(held, true));
            }
            if !r.dragged() && !r.is_pointer_button_down_on() && ui.data(|d| d.get_temp(held) == Some(true)) {
                ui.data_mut(|d| d.insert_temp(held, false));
                new = Some(json!(v));
            }
        }
        "select" => {
            // An item is a text, or {label, value}.
            let items: Vec<(String, Value)> = w["props"]["items"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|i| if i.is_object() { (short(&i["label"]), i["value"].clone()) } else { (short(i), i.clone()) })
                .collect();
            let now = items.iter().find(|i| i.1 == w["props"]["value"]).map(|i| i.0.clone());
            let shown = now.unwrap_or_else(|| w["props"]["placeholder"].as_str().unwrap_or_default().to_string());
            ui.add_enabled_ui(on, |ui| {
                egui::ComboBox::from_id_salt(("gee_select", id)).selected_text(shown).show_ui(ui, |ui| {
                    for (name, v) in items {
                        if ui.selectable_label(w["props"]["value"] == v, name).clicked() {
                            new = Some(v);
                        }
                    }
                });
            });
        }
        "textbox" | "date" => {
            let mut v = w["props"]["value"].as_str().map_or_else(String::new, str::to_string);
            let hint = w["props"]["placeholder"].as_str().unwrap_or(if kind == "date" { "2025-01-31" } else { "" }).to_string();
            let r = ui.add_enabled(on, egui::TextEdit::singleline(&mut v).hint_text(hint).desired_width(160.0));
            if r.changed() {
                w["props"]["value"] = json!(v);
            }
            if r.lost_focus() {
                new = Some(json!(v));
            }
        }
        "thumbnail" => {
            if let Some(e) = w["props"]["error"].as_str().filter(|e| !e.is_empty()) {
                ui.colored_label(t.red, e);
            } else if let Some(u) = w["props"]["url"].as_str().filter(|u| !u.is_empty()) {
                ui.hyperlink_to(tl!("Open the picture"), u);
            } else {
                ui.spinner();
            }
        }
        "panel" => {
            let across = w["props"]["layout"].as_str().is_some_and(|l| l.contains("horizontal"));
            let mut kids = w["kids"].as_array().cloned().unwrap_or_default();
            let mut inside = |ui: &mut Ui| {
                for k in &mut kids {
                    widget(ui, k, said, t);
                }
            };
            if across {
                ui.horizontal_wrapped(|ui| inside(ui));
            } else {
                ui.vertical(|ui| inside(ui));
            }
            w["kids"] = Value::Array(kids);
        }
        _ => {}
    }
    if let Some(v) = new {
        w["props"]["value"] = v.clone();
        said.push(json!({"t": "event", "id": id, "value": v}));
    }
}

/// A CSS colour: #RGB, #RRGGBB, or a few names.
fn css(s: &str) -> Option<Color32> {
    let s = s.trim();
    let named = [
        ("white", "#FFFFFF"),
        ("black", "#000000"),
        ("red", "#D32F2F"),
        ("green", "#2E7D32"),
        ("blue", "#1565C0"),
        ("gray", "#808080"),
        ("grey", "#808080"),
        ("yellow", "#FBC02D"),
        ("orange", "#F57C00"),
    ];
    let hex = named.iter().find(|n| n.0.eq_ignore_ascii_case(s)).map_or(s, |n| n.1);
    let digits = hex.trim_start_matches('#');
    let full = if digits.len() == 3 { digits.chars().flat_map(|c| [c, c]).collect() } else { digits.to_string() };
    rustgis_engine::map::Rgba::from_hex(&format!("#{full}")).map(crate::theme::c32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_named_as_the_code_editor_names_them() {
        let v = json!({"type": "Image", "id": "COPERNICUS/S2", "bands": [{"id": "B4"}, {"id": "B8"}]});
        assert_eq!(title(&v, "Image"), "Image COPERNICUS/S2 (2 bands)");
        assert_eq!(title(&json!({"type": "Date", "value": 0}), "Date"), "Date (1970-01-01)");
        assert_eq!(title(&json!([1, 2, 3]), "List"), "List (3 elements)");
        assert_eq!(short(&json!(0.123456)), "0.1235");
        assert_eq!(css("#fff"), Some(Color32::WHITE));
        assert_eq!(css("rgba"), None);
    }

    #[test]
    fn a_script_keeps_its_text_whatever_its_colours() {
        let p = Palette::of(&Tokens::light());
        for (_, code) in EXAMPLES {
            assert_eq!(colored(code, p, &egui::FontId::monospace(12.0), Some((2, Color32::RED))).text, *code);
        }
        let odd = "var a = 'it\\'s';\n/* open\n\"no end\nភាសា";
        assert_eq!(colored(odd, p, &egui::FontId::monospace(12.0), None).text, odd);
    }

    /// What a running script says lands in the Console, the Layers pane, the Tasks and the
    /// Inspector; a run again starts clean.
    #[test]
    fn a_scripts_messages_land() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.ui.gee_code.loaded = true;
        app.ui.gee_code.alive = true;
        for m in [
            json!({"t": "print", "id": 1, "value": "Hello"}),
            json!({"t": "print", "id": 2, "wait": "Image"}),
            json!({"t": "printed", "id": 2, "type": "Image", "value": {"type": "Image", "bands": []}}),
            json!({"t": "layer", "id": 3, "name": "NDVI", "shown": false, "opacity": 0.5, "url": "https://earthengine.googleapis.com/v1/projects/p/maps/a/tiles/{z}/{x}/{y}"}),
            json!({"t": "layer", "id": 4, "name": "Bad", "error": "no band"}),
            json!({"t": "task", "id": 5, "what": "image", "where": "toDrive", "name": "Out", "detail": {"scale": 10}}),
            json!({"t": "taskState", "id": 5, "state": "FAILED", "error": "too large"}),
            json!({"t": "error", "text": "x is not defined", "line": 7}),
            json!({"t": "center", "lon": 104.9, "lat": 11.5, "zoom": 10}),
            json!({"t": "idle"}),
        ] {
            land(&mut app, &m);
        }
        let st = &app.ui.gee_code;
        assert_eq!(st.lines.len(), 5, "the name not found has a hint");
        assert!(matches!(&st.lines[1].1, Line::Said { kind, .. } if kind == "Image"));
        assert_eq!((st.bad_line, st.tasks[0].error.as_str(), st.layers.len()), (Some(7), "too large", 1));
        let tile = app.session.map().tiles.iter().find(|t| t.name == "NDVI").unwrap();
        assert!(!tile.visible && (tile.opacity - 0.5).abs() < 1e-6);
        let v = view(&mut app);
        assert_eq!(v["zoom"], json!(10.0));
        clear_run(&mut app);
        assert!(app.ui.gee_code.lines.is_empty() && !app.session.map().tiles.iter().any(|t| t.name == "NDVI"));
    }

    /// A script's split panel: its maps are views, each with its own layers, told in any order;
    /// linked they move together, else each by itself; run again, there is one map.
    #[test]
    fn a_scripts_maps_are_views_with_their_own_layers() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.ui.gee_code.loaded = true;
        app.ui.gee_code.alive = true;
        app.session.view_size = (1000.0, 600.0);
        let maps = |how: &str, linked: bool| json!({"t": "maps", "maps": [{"id": 1, "title": "2017"}, {"id": 2, "title": ""}], "arrange": how, "linked": linked});
        let layer = |id: u64, map: u64, name: &str, shown: bool| json!({"t": "layer", "id": id, "map": map, "name": name, "shown": shown, "opacity": 1.0, "url": format!("https://earthengine.googleapis.com/v1/projects/p/maps/{id}/tiles/{{z}}/{{x}}/{{y}}")});
        land(&mut app, &maps("wipe", true));
        for m in [layer(11, 1, "NDVI", true), layer(12, 2, "NDVI", true), layer(13, 2, "Hidden", false)] {
            land(&mut app, &m);
        }
        let has = |app: &RustGisApp, k: usize, n: &str| app.ws.views[k].layers.as_ref().unwrap().iter().any(|l| l == n);
        let on = |app: &RustGisApp, n: &str| app.session.map().tiles.iter().find(|t| t.name == n).unwrap().visible;
        assert_eq!((app.ws.views[0].title.as_str(), app.ws.views[1].title.as_str()), ("2017", "Map 2"));
        assert_eq!(app.ws.view_arrange, crate::mapviews::Arrange::Wipe);
        assert!(has(&app, 0, "NDVI") && !has(&app, 0, "NDVI (2)") && has(&app, 1, "NDVI (2)") && !has(&app, 1, "Hidden"));
        assert!(on(&app, "NDVI") && !on(&app, "NDVI (2)") && !on(&app, "Hidden"), "the map shows the view worked in");
        // The script shows its hidden layer; it is the other view's.
        land(&mut app, &json!({"t": "layerLook", "id": 13, "name": "Hidden", "shown": true, "opacity": 0.5}));
        assert!(has(&app, 1, "Hidden") && !on(&app, "Hidden"));
        // Not linked: the second map goes elsewhere, the first stays.
        land(&mut app, &maps("columns", false));
        land(&mut app, &json!({"t": "center", "lon": 105.0, "lat": 12.0, "zoom": 8, "map": 1}));
        let first = app.session.map().camera;
        land(&mut app, &json!({"t": "center", "lon": 104.0, "lat": 11.0, "zoom": 12, "map": 2}));
        assert_eq!(app.session.map().camera, first);
        let second = app.ws.views[1].camera.unwrap();
        assert!(second.res < first.res);
        // Worked in, the map looks where it did, and the first view keeps its place.
        crate::mapviews::activate_view(&mut app, 1);
        assert_eq!((app.session.map().camera, app.ws.views[0].camera), (second, Some(first)));
        assert!(on(&app, "NDVI (2)") && !on(&app, "NDVI"));
        // Removed by hand in the Layers pane: a run again says nothing of it.
        app.session.run("map.removeTiles", &json!({"name": "NDVI"})).unwrap();
        app.session.notices.clear();
        clear_run(&mut app);
        assert!(!app.session.notices.iter().any(|n| n.error));
        assert!(app.session.map().tiles.is_empty());
        assert!(crate::mapviews::slots(&mut app).is_empty());
    }

    /// The script goes with the project; opening another keeps one changed and not saved.
    #[test]
    fn a_script_is_kept_with_its_project() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.ui.gee_code.loaded = true;
        open(&mut app.ui.gee_code, "Rice", "print(1);");
        keep_in_project(&mut app);
        assert_eq!(app.session.project.tool_settings[TOOL_KEY]["code"], "print(1);");
        app.ui.gee_code.code = "print(2);".into();
        follow_project(&mut app);
        assert_eq!(app.ui.gee_code.code, "print(1);");
        assert_eq!(app.ui.gee_code.scripts, vec![("Rice".to_string(), "print(2);".to_string())]);
    }
}
