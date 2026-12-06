//! The Bomb–Soil Dot Map's data, fetched as the plugin's Download all missing data does: the US
//! bombing sites (Open Development Cambodia, from Yale CEO / US Embassy, CC-BY-3.0-IGO) and the
//! soil fertility map 2003 (Forestry Administration via ODC, CC-BY-4.0), each only when no layer of
//! it is loaded; then `khgis.bombSoil` builds the map and its layout. In the background: the
//! window keeps working while they come.

use std::cell::RefCell;

use rustgis_engine::render::rustgis_tiles::cache;
use serde_json::json;

use crate::{RustGisApp, Slot};

type Answer = Slot<Result<Vec<u8>, String>>;

/// The sources: the layer's name, the words a loaded layer of it is known by, and its address.
const SOURCES: [(&str, &[&str], &str); 2] = [
    (
        "US bombing sites 1965-75",
        &["bomb", "sortie", "thor"],
        "https://data.opendevelopmentmekong.net/geoserver/ODMekong/ows?service=WFS&version=1.0.0&request=GetFeature&typeName=ODMekong%3Acambodia-sites-targeted-in-us-bombing-1965-1975&outputFormat=application%2Fjson",
    ),
    (
        "Soil fertility 2003",
        &["fertil", "soil"],
        "https://data.opendevelopmentcambodia.net/geoserver/ODCambodia/ows?service=WFS&version=1.0.0&request=GetFeature&typeName=ODCambodia%3Asoil_fertility_2003&outputFormat=application%2Fjson",
    ),
];

struct Run {
    queue: Vec<usize>,
    waiting: Option<(usize, Answer)>,
    lang: String,
}

thread_local! {
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
}

/// Starts: fetches what isn't loaded, then builds the map.
pub(crate) fn start(app: &mut RustGisApp, lang: &str) -> Result<(), String> {
    if RUN.with(|r| r.borrow().is_some()) {
        return Err(tl!("The Bomb–Soil Dot Map's data is still downloading").to_string());
    }
    let missing: Vec<usize> = (0..SOURCES.len())
        .filter(|i| {
            let words = SOURCES.get(*i).map_or(&[][..], |s| s.1);
            !app.session.map().layers.iter().any(|l| {
                let n = l.name.to_lowercase();
                words.iter().any(|w| n.contains(w))
            })
        })
        .collect();
    if missing.is_empty() {
        build(app, lang);
        return Ok(());
    }
    app.session.notify(tl!("Bomb–Soil Dot Map: downloading the bombing sites and the soil fertility map…").to_string(), false);
    RUN.with(|r| *r.borrow_mut() = Some(Run { queue: missing, waiting: None, lang: lang.to_string() }));
    next();
    Ok(())
}

fn next() {
    RUN.with(|r| {
        let mut r = r.borrow_mut();
        let Some(run) = r.as_mut() else { return };
        if run.waiting.is_some() || run.queue.is_empty() {
            return;
        }
        let i = run.queue.remove(0);
        let Some((_, _, url)) = SOURCES.get(i) else { return };
        let slot: Answer = Slot::default();
        let land = slot.clone();
        cache::download(url, Box::new(move |res| *land.lock().unwrap_or_else(|e| e.into_inner()) = Some(res)));
        run.waiting = Some((i, slot));
    });
}

fn build(app: &mut RustGisApp, lang: &str) {
    match app.run("khgis.bombSoil", json!({"lang": lang})) {
        Ok(v) => {
            let cells = v["cells"].as_u64().unwrap_or(0).to_string();
            let tonnes = format!("{:.2}", v["totalTonnes"].as_f64().unwrap_or(0.0) / 1e6);
            app.session.notify(
                crate::i18n::fmt(
                    "Bomb–Soil Dot Map: {cells} cells, {tonnes} million tonnes",
                    &[("cells", cells.as_str()), ("tonnes", tonnes.as_str())],
                ),
                false,
            );
            app.map.invalidate();
        }
        Err(e) => app.session.notify(e, true),
    }
}

/// Lands a download: adds its layer, asks for the next, and builds the map after the last.
pub(crate) fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let landed = RUN.with(|r| {
        let mut r = r.borrow_mut();
        let run = r.as_mut()?;
        let (i, slot) = run.waiting.as_ref()?;
        let got = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        match got {
            None => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                None
            }
            Some(res) => {
                let i = *i;
                run.waiting = None;
                Some((i, res, run.queue.is_empty(), run.lang.clone()))
            }
        }
    });
    let Some((i, res, last, lang)) = landed else { return };
    let name = SOURCES.get(i).map_or("", |s| s.0);
    let added = res
        .and_then(|b| String::from_utf8(b).map_err(|_| tl!("the answer isn't text").to_string()))
        .and_then(|text| app.run("layer.addDataText", json!({"fileName": format!("{name}.geojson"), "text": text, "name": name})));
    if let Err(e) = added {
        app.session.notify(format!("{name}: {e}"), true);
        RUN.with(|r| *r.borrow_mut() = None);
        return;
    }
    if last {
        RUN.with(|r| *r.borrow_mut() = None);
        build(app, &lang);
    } else {
        next();
    }
}
