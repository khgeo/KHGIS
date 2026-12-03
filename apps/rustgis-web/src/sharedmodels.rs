//! The 3D models Rupa 3D Studio (https://khgeo.github.io/rupa-3d/) sends to this browser. Rupa,
//! Cambodia 3D and KHGIS are all served from khgeo.github.io, so they share its IndexedDB: Rupa
//! writes `{ id, name, created, faces, height, thumb, glb }` into `khgeo-shared/models`, and the
//! 3D Models pane lists them and places one on the map.

use rustgis_ui_egui::{SharedModel, Slot};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
const DB = "khgeo-shared", STORE = "models";
function open() {
  return new Promise((res, rej) => {
    if (!window.indexedDB) { rej(new Error("this browser keeps no models")); return; }
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => { const db = r.result; if (!db.objectStoreNames.contains(STORE)) db.createObjectStore(STORE, { keyPath: "id" }); };
    r.onsuccess = () => res(r.result);
    r.onerror = () => rej(r.error);
  });
}
async function read(f) {
  const db = await open();
  return new Promise((res, rej) => {
    const q = f(db.transaction(STORE, "readonly").objectStore(STORE));
    q.onsuccess = () => res(q.result);
    q.onerror = () => rej(q.error);
  });
}
export async function khgis_shared_models() {
  const all = (await read((s) => s.getAll())) || [];
  all.sort((a, b) => (b.created || 0) - (a.created || 0));
  return all.map((m) => [String(m.id), String(m.name || "Model"), Number(m.height) || 0, Number(m.faces) || 0]);
}
export async function khgis_shared_model_glb(id) {
  let rec = await read((s) => s.get(id));
  if (!rec && /^\d+$/.test(id)) rec = await read((s) => s.get(Number(id)));
  if (!rec || !rec.glb) throw new Error("the model is no longer in this browser");
  const g = rec.glb;
  if (g instanceof Blob) return new Uint8Array(await g.arrayBuffer());
  if (g instanceof ArrayBuffer) return new Uint8Array(g);
  if (ArrayBuffer.isView(g)) return new Uint8Array(g.buffer, g.byteOffset, g.byteLength);
  throw new Error("the model is stored in a form KHGIS can't read");
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn khgis_shared_models() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn khgis_shared_model_glb(id: &str) -> Result<JsValue, JsValue>;
}

fn js_error(e: &JsValue) -> String {
    match e.dyn_ref::<js_sys::Error>() {
        Some(err) => String::from(err.message()),
        None => e.as_string().unwrap_or_else(|| format!("{e:?}")),
    }
}

fn put<T: 'static>(slot: &Slot<T>, v: T, ctx: &egui::Context) {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
    ctx.request_repaint();
}

/// The largest model file read (Rupa reduces what it sends to 50,000 faces).
const MAX_GLB: u32 = 64 << 20;

pub fn list(slot: Slot<Result<Vec<SharedModel>, String>>, ctx: egui::Context) {
    wasm_bindgen_futures::spawn_local(async move {
        let r = khgis_shared_models().await.map_err(|e| js_error(&e)).map(|v| {
            v.dyn_ref::<js_sys::Array>()
                .map(|a| {
                    a.iter()
                        .filter_map(|m| {
                            let m = m.dyn_into::<js_sys::Array>().ok()?;
                            Some(SharedModel {
                                id: m.get(0).as_string()?,
                                name: m.get(1).as_string().unwrap_or_default(),
                                height: m.get(2).as_f64().filter(|h| h.is_finite()).unwrap_or(0.0),
                                faces: m.get(3).as_f64().filter(|f| f.is_finite() && *f >= 0.0).unwrap_or(0.0) as u64,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        put(&slot, r, &ctx);
    });
}

pub fn glb(id: String, slot: Slot<Result<Vec<u8>, String>>, ctx: egui::Context) {
    wasm_bindgen_futures::spawn_local(async move {
        let r = match khgis_shared_model_glb(&id).await {
            Ok(v) => match v.dyn_into::<js_sys::Uint8Array>() {
                Ok(a) if a.length() > MAX_GLB => Err("the model is too large".to_string()),
                Ok(a) => Ok(a.to_vec()),
                Err(_) => Err("the model couldn't be read".to_string()),
            },
            Err(e) => Err(js_error(&e)),
        };
        put(&slot, r, &ctx);
    });
}
