//! The computer's fonts in the browser, through the Local Font Access API (Chrome and Edge 103 and
//! later): `queryLocalFonts()` lists them once the user allows it (the browser asks once and
//! remembers), each a `FontData` with its family, style and PostScript name. They are handed to
//! the renderer's index (`families::set_local`); a face's bytes are read from its `FontData`
//! (`blob()`) only when text is first drawn in it, and the app draws again when they come. Where
//! the permission was given on an earlier visit, they are listed as the app starts.

use std::cell::RefCell;
use std::collections::HashMap;

use js_sys::{Array, Function, Promise, Reflect, Uint8Array};
use rustgis_ui_egui::computerfonts;
use rustgis_ui_egui::rustgis_engine::render::families::{self, LocalFace};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

thread_local! {
    /// Each listed face's `FontData`, by PostScript name, to read its bytes from.
    static FONTS: RefCell<HashMap<String, JsValue>> = RefCell::new(HashMap::new());
    /// The app's context, to draw again when a face's bytes come.
    static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

/// Whether this browser has the Local Font Access API.
fn supported() -> bool {
    web_sys::window().is_some_and(|w| Reflect::has(&w, &JsValue::from_str("queryLocalFonts")).unwrap_or(false))
}

/// Sets the hooks: the font pickers' button asks (where the browser can), the renderer reads a
/// face's bytes. Lists the fonts now where the user allowed it on an earlier visit.
pub fn start(ctx: &egui::Context) {
    if !supported() {
        return;
    }
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    families::set_local_fetcher(fetch);
    computerfonts::set_hook(ask);
    wasm_bindgen_futures::spawn_local(async {
        if allowed_before().await {
            if let Ok(n) = list().await {
                computerfonts::report(Ok(n));
                repaint();
            }
        }
    });
}

/// Asks the browser for the computer's fonts (it asks the user the first time) and reports how
/// it went.
fn ask() {
    wasm_bindgen_futures::spawn_local(async {
        computerfonts::report(list().await);
        repaint();
    });
}

/// Whether the user allowed this site the computer's fonts before (`navigator.permissions`).
async fn allowed_before() -> bool {
    let check = async {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let permissions = Reflect::get(&window.navigator(), &JsValue::from_str("permissions"))?;
        let query = js_sys::Object::new();
        Reflect::set(&query, &JsValue::from_str("name"), &JsValue::from_str("local-fonts"))?;
        let query: JsValue = query.into();
        let promise = call(&permissions, "query", &[query])?;
        let status = JsFuture::from(promise).await?;
        Ok::<bool, JsValue>(Reflect::get(&status, &JsValue::from_str("state"))?.as_string().as_deref() == Some("granted"))
    };
    check.await.unwrap_or(false)
}

/// Calls `object.method(args…)`, which gives a promise.
fn call(object: &JsValue, method: &str, args: &[JsValue]) -> Result<Promise, JsValue> {
    let f: Function = Reflect::get(object, &JsValue::from_str(method))?.dyn_into()?;
    let args: Array = args.iter().collect();
    f.apply(object, &args)?.dyn_into()
}

/// Lists the computer's fonts into the renderer's index: the number of families, or why not.
async fn list() -> Result<usize, String> {
    let said = |e: JsValue| {
        let name = Reflect::get(&e, &JsValue::from_str("name")).ok().and_then(|n| n.as_string()).unwrap_or_default();
        match name.as_str() {
            "NotAllowedError" | "SecurityError" => "the browser wasn't allowed to list them (allow \"Fonts\" for this site)".to_string(),
            _ => e
                .as_string()
                .or_else(|| e.dyn_ref::<js_sys::Error>().and_then(|x| x.message().as_string()))
                .unwrap_or_else(|| "the browser refused".into()),
        }
    };
    let window = web_sys::window().ok_or("no browser window")?;
    let promise = call(&window, "queryLocalFonts", &[]).map_err(said)?;
    let all: Array = JsFuture::from(promise).await.map_err(said)?.dyn_into().map_err(|_| "the browser's list wasn't one".to_string())?;
    let text = |v: &JsValue, key: &str| Reflect::get(v, &JsValue::from_str(key)).ok().and_then(|s| s.as_string()).unwrap_or_default();
    let mut faces = Vec::with_capacity(all.length() as usize);
    FONTS.with(|fonts| {
        let mut fonts = fonts.borrow_mut();
        for v in all.iter() {
            let face = LocalFace { family: text(&v, "family"), style: text(&v, "style"), postscript: text(&v, "postscriptName") };
            if face.postscript.is_empty() {
                continue;
            }
            fonts.insert(face.postscript.clone(), v);
            faces.push(face);
        }
    });
    if faces.is_empty() {
        return Err("the browser listed none".into());
    }
    let listed = faces.iter().map(|f| f.family.to_lowercase()).collect::<std::collections::HashSet<_>>().len();
    Ok(families::set_local(faces).unwrap_or(listed))
}

/// Reads the bytes of the face named `postscript` from its `FontData` and hands them over.
fn fetch(postscript: &str) {
    let Some(font) = FONTS.with(|f| f.borrow().get(postscript).cloned()) else {
        families::local_loaded(postscript, None);
        return;
    };
    let name = postscript.to_string();
    wasm_bindgen_futures::spawn_local(async move {
        let read = async {
            let blob = JsFuture::from(call(&font, "blob", &[])?).await?;
            let buffer = JsFuture::from(call(&blob, "arrayBuffer", &[])?).await?;
            Ok::<Vec<u8>, JsValue>(Uint8Array::new(&buffer).to_vec())
        };
        let bytes = read.await.map_err(|e| log::warn!("couldn't read the font {name}: {e:?}")).ok();
        families::local_loaded(&name, bytes);
        repaint();
    });
}

fn repaint() {
    CTX.with(|c| {
        if let Some(c) = c.borrow().as_ref() {
            c.request_repaint();
        }
    });
}
