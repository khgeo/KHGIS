//! The large built-in datasets, fetched beside the app (`data/`, copied there by Trunk from the
//! crates' `data/` folders) instead of being compiled into it, so the app downloads and starts
//! sooner: the communes, the detailed world outline and the geology of Cambodia, one after
//! another once the app is up. What needs one before it has come says so
//! ([`rustgis_engine::data::bundled::not_ready`]); one that can't be fetched says why.

use rustgis_engine::data::bundled::{self, Bundle};
use wasm_bindgen::JsCast;

/// The order they are fetched in: the smallest and most asked-for first.
const ORDER: [Bundle; 3] = [Bundle::CambodiaCommunes, Bundle::WorldCountries, Bundle::CambodiaGeology];

/// Starts fetching them all, each handed over as it comes, with a repaint so the map that waited
/// (the detailed world outline) is drawn with it.
pub(crate) fn fetch_all(ctx: egui::Context) {
    wasm_bindgen_futures::spawn_local(async move {
        for b in ORDER {
            match fetch(b.file()).await {
                Ok(bytes) => bundled::provide(b, bytes),
                Err(why) => {
                    log::warn!("{}: {why}", b.file());
                    bundled::fail(b, why);
                }
            }
            ctx.request_repaint();
        }
        // Then the datasets fetched only once something asks for them (the census), looked for
        // twice a second.
        loop {
            for b in bundled::take_wanted() {
                match fetch(b.file()).await {
                    Ok(bytes) => bundled::provide(b, bytes),
                    Err(why) => {
                        log::warn!("{}: {why}", b.file());
                        bundled::fail(b, why);
                    }
                }
                ctx.request_repaint();
            }
            sleep_ms(500).await;
        }
    });
}

/// The interface's language catalogs the app doesn't build in (all but Khmer's), fetched from
/// `i18n/` beside the page when the language is chosen, with a repaint so it shows in it.
pub(crate) fn fetch_catalogs(ctx: egui::Context) {
    use rustgis_ui_egui::i18n;
    wasm_bindgen_futures::spawn_local(async move {
        loop {
            if let Some(code) = i18n::wanted() {
                match fetch_at(&format!("i18n/{code}.tsv")).await.and_then(|b| String::from_utf8(b).map_err(|e| e.to_string())) {
                    Ok(text) => i18n::provide(code, text),
                    Err(why) => log::warn!("i18n/{code}.tsv: {why}"),
                }
                ctx.request_repaint();
            }
            sleep_ms(300).await;
        }
    });
}

/// Waits `ms` milliseconds without holding the page.
async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// One file of `data/`, beside the page.
async fn fetch(file: &str) -> Result<Vec<u8>, String> {
    fetch_at(&format!("data/{file}")).await
}

/// A file beside the page, by its path.
async fn fetch_at(path: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("no window")?;
    let js = |e: wasm_bindgen::JsValue| e.as_string().unwrap_or_else(|| format!("{e:?}"));
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(path)).await.map_err(js)?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "not a response".to_string())?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let buf = wasm_bindgen_futures::JsFuture::from(resp.array_buffer().map_err(js)?).await.map_err(js)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}
