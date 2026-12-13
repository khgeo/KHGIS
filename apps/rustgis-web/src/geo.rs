//! The phone's position and camera in the browser: `navigator.geolocation.watchPosition` while the
//! app asks for positions (`RustGisApp::locate`, the GPS lab and Capture), each fix handed to
//! `RustGisApp::report_position`; and a photo from the browser's camera or gallery, made small
//! for a feature's photo field (`Services::pick_photo`).

use std::cell::RefCell;
use std::rc::Rc;

use base64::Engine;
use rustgis_ui_egui::RustGisApp;
use rustgis_ui_egui::rustgis_engine::platform::Fix;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

/// Fixes the browser gave since the last frame, with their altitude.
type Arrived = Rc<RefCell<Vec<(Fix, Option<(f64, Option<f64>)>)>>>;

/// The position being watched: its id and callbacks, kept alive while it runs.
pub(crate) struct Watch {
    id: i32,
    arrived: Arrived,
    _ok: Closure<dyn FnMut(wasm_bindgen::JsValue)>,
    _err: Closure<dyn FnMut(wasm_bindgen::JsValue)>,
}

/// Starts or stops watching as the app asks, and hands it what arrived.
pub(crate) fn follow(app: &mut RustGisApp, watch: &mut Option<Watch>, ctx: &egui::Context) {
    match (app.locate, watch.is_some()) {
        (true, false) => match start(ctx) {
            Ok(w) => *watch = Some(w),
            Err(e) => {
                app.locate = false;
                app.session.notify(e, true);
            }
        },
        (false, true) => {
            if let (Some(w), Some(geo)) = (watch.take(), geolocation()) {
                geo.clear_watch(w.id);
            }
        }
        _ => {}
    }
    if let Some(w) = watch {
        let fixes = std::mem::take(&mut *w.arrived.borrow_mut());
        for (fix, altitude) in fixes {
            if altitude.is_some() {
                app.altitude = altitude;
            }
            app.report_position(fix);
        }
    }
}

fn geolocation() -> Option<web_sys::Geolocation> {
    web_sys::window()?.navigator().geolocation().ok()
}

fn start(ctx: &egui::Context) -> Result<Watch, String> {
    let geo = geolocation().ok_or_else(|| tl("This browser can't give the device's position."))?;
    let arrived: Arrived = Rc::default();
    let (into, repaint) = (arrived.clone(), ctx.clone());
    let ok = Closure::<dyn FnMut(wasm_bindgen::JsValue)>::new(move |p: wasm_bindgen::JsValue| {
        // Read by name: web-sys keeps the position's own types behind its unstable APIs.
        let get = |o: &wasm_bindgen::JsValue, k: &str| js_sys::Reflect::get(o, &k.into()).ok();
        let num = |o: &wasm_bindgen::JsValue, k: &str| get(o, k).and_then(|v| v.as_f64()).filter(|v| v.is_finite());
        let Some(c) = get(&p, "coords") else { return };
        let (Some(lon), Some(lat)) = (num(&c, "longitude"), num(&c, "latitude")) else { return };
        let fix =
            Fix { lon, lat, accuracy: num(&c, "accuracy"), time: num(&p, "timestamp").map(|t| t as i64), elapsed_realtime_nanos: None };
        let altitude = num(&c, "altitude").map(|a| (a, num(&c, "altitudeAccuracy")));
        into.borrow_mut().push((fix, altitude));
        repaint.request_repaint();
    });
    let said = ctx.clone();
    let err = Closure::<dyn FnMut(wasm_bindgen::JsValue)>::new(move |e: wasm_bindgen::JsValue| {
        let code = js_sys::Reflect::get(&e, &"code".into()).ok().and_then(|c| c.as_f64()).unwrap_or(0.0);
        log::warn!("position: {}", if code == 1.0 { "permission denied" } else { "unavailable" });
        said.request_repaint();
    });
    let options = web_sys::PositionOptions::new();
    options.set_enable_high_accuracy(true);
    options.set_maximum_age(0);
    options.set_timeout(30_000);
    let id = geo
        .watch_position_with_error_callback_and_options(ok.as_ref().unchecked_ref(), Some(err.as_ref().unchecked_ref()), &options)
        .map_err(|_| tl("The browser refused to give the device's position."))?;
    Ok(Watch { id, arrived, _ok: ok, _err: err })
}

fn tl(s: &str) -> String {
    rustgis_ui_egui::i18n::t(s).to_string()
}

/// A photo from the browser's camera or gallery, as a JPEG some 800 pixels wide in a `data:` URL.
pub(crate) async fn take_photo() -> Result<String, String> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter("Photo", &["jpg", "jpeg", "png", "webp", "heic", "heif"])
        .pick_file()
        .await
        .ok_or_else(|| tl("No photo was taken."))?;
    let bytes = file.read().await;
    small_jpeg(&bytes).await.map_err(|e| format!("{}: {e:?}", tl("The photo couldn't be read")))
}

/// A picture for a map layout, as base64: a PNG or JPEG of up to 4 MB as chosen (a logo keeps
/// its transparency), any other picture made a PNG of at most 1,200 pixels across.
pub(crate) async fn pick_image() -> Result<String, String> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter("Picture", &["png", "jpg", "jpeg", "webp", "gif", "heic", "heif"])
        .pick_file()
        .await
        .ok_or_else(|| tl("No picture was chosen."))?;
    let bytes = file.read().await;
    let kept = bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    if kept && bytes.len() <= 4 * 1024 * 1024 {
        return Ok(base64::engine::general_purpose::STANDARD.encode(&bytes));
    }
    small_png(&bytes).await.map_err(|e| format!("{}: {e:?}", tl("The picture couldn't be read")))
}

async fn small_png(bytes: &[u8]) -> Result<String, wasm_bindgen::JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence(&parts)?;
    let options = web_sys::ImageBitmapOptions::new();
    options.set_resize_width(1200);
    options.set_resize_quality(web_sys::ResizeQuality::High);
    let bitmap: web_sys::ImageBitmap =
        wasm_bindgen_futures::JsFuture::from(window.create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &options)?)
            .await?
            .dyn_into()?;
    let (w, h) = (bitmap.width(), bitmap.height());
    let canvas = web_sys::OffscreenCanvas::new(w.max(1), h.max(1))?;
    let ctx: web_sys::OffscreenCanvasRenderingContext2d = canvas.get_context("2d")?.ok_or("no 2D canvas")?.dyn_into()?;
    ctx.draw_image_with_image_bitmap(&bitmap, 0.0, 0.0)?;
    bitmap.close();
    let encode = web_sys::ImageEncodeOptions::new();
    encode.set_type("image/png");
    let png: web_sys::Blob = wasm_bindgen_futures::JsFuture::from(canvas.convert_to_blob_with_options(&encode)?).await?.dyn_into()?;
    let buf = wasm_bindgen_futures::JsFuture::from(png.array_buffer()).await?;
    Ok(base64::engine::general_purpose::STANDARD.encode(js_sys::Uint8Array::new(&buf).to_vec()))
}

async fn small_jpeg(bytes: &[u8]) -> Result<String, wasm_bindgen::JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence(&parts)?;
    let options = web_sys::ImageBitmapOptions::new();
    options.set_resize_width(800);
    options.set_resize_quality(web_sys::ResizeQuality::Medium);
    let bitmap: web_sys::ImageBitmap =
        wasm_bindgen_futures::JsFuture::from(window.create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &options)?)
            .await?
            .dyn_into()?;
    let (w, h) = (bitmap.width(), bitmap.height());
    let canvas = web_sys::OffscreenCanvas::new(w.max(1), h.max(1))?;
    let ctx: web_sys::OffscreenCanvasRenderingContext2d = canvas.get_context("2d")?.ok_or("no 2D canvas")?.dyn_into()?;
    ctx.draw_image_with_image_bitmap(&bitmap, 0.0, 0.0)?;
    bitmap.close();
    let encode = web_sys::ImageEncodeOptions::new();
    encode.set_type("image/jpeg");
    encode.set_quality(0.72);
    let jpeg: web_sys::Blob = wasm_bindgen_futures::JsFuture::from(canvas.convert_to_blob_with_options(&encode)?).await?.dyn_into()?;
    let buf = wasm_bindgen_futures::JsFuture::from(jpeg.array_buffer()).await?;
    let data = js_sys::Uint8Array::new(&buf).to_vec();
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(data)))
}
