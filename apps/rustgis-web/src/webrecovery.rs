//! Autosave in the browser: the recovery copy of unsaved work kept in the page's IndexedDB (a
//! project is far larger than localStorage holds), one copy per tab. Each tab says it is open
//! every few seconds (in localStorage); a copy whose tab has gone quiet, closed or crashed with
//! unsaved work, is offered at the next start, as the desktop offers a crashed run's copy.
//!
//! IndexedDB answers later, so the copies are listed before the app starts, and the one offered
//! is read then (the recovery dialog reads it at once); writes and removals go in order.

use std::cell::RefCell;
use std::rc::Rc;

use rustgis_ui_egui::rustgis_engine::Project;
use rustgis_ui_egui::{Recovery, RecoveryStore};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::*;
use web_time::Duration;

#[wasm_bindgen(inline_js = r#"
const DB = "khgis-recovery";
const ALIVE = "khgis.recovery.alive.";
// A tab that hasn't said it is open for this long has gone.
const GONE_MS = 60000;
function db() {
  return new Promise((res, rej) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore("c", { keyPath: "run" });
    r.onsuccess = () => res(r.result);
    r.onerror = () => rej(r.error);
  });
}
async function req(mode, f) {
  const d = await db();
  return new Promise((res, rej) => {
    const t = d.transaction("c", mode);
    const q = f(t.objectStore("c"));
    t.oncomplete = () => res(q && q.result);
    t.onerror = () => rej(t.error);
    t.onabort = () => rej(t.error || new Error("the browser stopped the write (is its storage full?)"));
  });
}
// Writes and removals one after another, in the order asked.
let queue = Promise.resolve();
function inOrder(f) {
  const next = queue.then(f, f);
  queue = next.catch(() => {});
  return next;
}
function beat(run) {
  try { localStorage.setItem(ALIVE + run, String(Date.now())); } catch (e) {}
}
export function khgis_recovery_supported() {
  return typeof indexedDB !== "undefined";
}
export function khgis_recovery_alive(run) {
  beat(run);
  setInterval(() => beat(run), 15000);
  // Asked to keep the site's storage: copies aren't cleared when the disk runs low.
  if (navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(() => {});
}
// [[run, about], …] of the copies whose tabs are gone.
export async function khgis_recovery_gone(run) {
  const now = Date.now();
  const all = await req("readonly", (s) => s.getAll());
  const out = [];
  for (const c of all || []) {
    if (c.run === run) continue;
    const seen = Number(localStorage.getItem(ALIVE + c.run) || 0);
    if (now - seen > GONE_MS) out.push([c.run, c.about]);
  }
  // Old marks of tabs with no copy left.
  try {
    for (let i = localStorage.length - 1; i >= 0; i--) {
      const k = localStorage.key(i);
      if (k && k.startsWith(ALIVE) && now - Number(localStorage.getItem(k) || 0) > 86400000) localStorage.removeItem(k);
    }
  } catch (e) {}
  return out;
}
export async function khgis_recovery_text(run) {
  const c = await req("readonly", (s) => s.get(run));
  return c ? c.text : null;
}
export function khgis_recovery_put(run, about, text) {
  return inOrder(() => req("readwrite", (s) => s.put({ run, about, text })));
}
export function khgis_recovery_delete(run) {
  return inOrder(async () => {
    await req("readwrite", (s) => s.delete(run));
    try { localStorage.removeItem(ALIVE + run); } catch (e) {}
  });
}
export function khgis_recovery_adopt(from, to) {
  return inOrder(async () => {
    const c = await req("readonly", (s) => s.get(from));
    if (!c) return;
    await req("readwrite", (s) => { s.delete(from); return s.put({ run: to, about: c.about, text: c.text }); });
    try { localStorage.removeItem(ALIVE + from); } catch (e) {}
  });
}
"#)]
extern "C" {
    fn khgis_recovery_supported() -> bool;
    fn khgis_recovery_alive(run: &str);
    #[wasm_bindgen(catch)]
    async fn khgis_recovery_gone(run: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn khgis_recovery_text(run: &str) -> Result<JsValue, JsValue>;
    fn khgis_recovery_put(run: &str, about: &str, text: &str) -> js_sys::Promise;
    fn khgis_recovery_delete(run: &str) -> js_sys::Promise;
    fn khgis_recovery_adopt(from: &str, to: &str) -> js_sys::Promise;
}

fn js_error(e: &JsValue) -> String {
    match e.dyn_ref::<js_sys::Error>() {
        Some(err) => String::from(err.message()),
        None => e.as_string().unwrap_or_else(|| format!("{e:?}")),
    }
}

#[derive(Default)]
struct Inner {
    /// The copies of tabs that are gone, newest first: (their tab, about them).
    gone: Vec<(String, Recovery)>,
    /// The offered (first) copy's project text, once read.
    text: Option<(String, Result<String, String>)>,
    /// Why the last write failed, once.
    error: Option<String>,
    wake: Option<Rc<dyn Fn()>>,
}

/// This tab's recovery store.
pub struct WebStore {
    run: String,
    inner: Rc<RefCell<Inner>>,
}

/// The store, with the copies of closed tabs listed and the newest read: `None` where the browser
/// has no IndexedDB (or forbids it, as a private window may).
pub async fn open() -> Option<WebStore> {
    if !khgis_recovery_supported() {
        return None;
    }
    let run = format!("{:x}{:x}", (js_sys::Math::random() * 1e15) as u64, js_sys::Date::now() as u64);
    let listed = match khgis_recovery_gone(&run).await {
        Ok(v) => v,
        Err(e) => {
            log::warn!("autosave is off: the browser's storage isn't available ({})", js_error(&e));
            return None;
        }
    };
    let mut gone: Vec<(String, Recovery)> = listed
        .dyn_ref::<js_sys::Array>()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let p = p.dyn_into::<js_sys::Array>().ok()?;
                    let about = serde_json::from_str::<Recovery>(&p.get(1).as_string()?).ok()?;
                    Some((p.get(0).as_string()?, about))
                })
                .collect()
        })
        .unwrap_or_default();
    gone.sort_by(|a, b| b.1.time.cmp(&a.1.time));
    khgis_recovery_alive(&run);
    let store = WebStore { run, inner: Rc::new(RefCell::new(Inner { gone, ..Default::default() })) };
    if let Some(first) = store.inner.borrow().gone.first().map(|g| g.0.clone()) {
        let text = read(&first).await;
        store.inner.borrow_mut().text = Some((first, text));
    }
    Some(store)
}

async fn read(run: &str) -> Result<String, String> {
    match khgis_recovery_text(run).await {
        Ok(v) => v.as_string().ok_or_else(|| "the recovery copy is gone".to_string()),
        Err(e) => Err(js_error(&e)),
    }
}

impl WebStore {
    /// Runs a write, noting a failure for [`RecoveryStore::take_error`].
    fn queue(&self, p: js_sys::Promise) {
        let inner = self.inner.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = wasm_bindgen_futures::JsFuture::from(p).await {
                let mut i = inner.borrow_mut();
                i.error = Some(format!("the browser couldn't keep the recovery copy: {}", js_error(&e)));
                if let Some(w) = i.wake.clone() {
                    drop(i);
                    w();
                }
            }
        });
    }

    /// The next copy offered is read, for when its dialog asks.
    fn read_next(&self) {
        let Some(run) = self.inner.borrow().gone.first().map(|g| g.0.clone()) else { return };
        let inner = self.inner.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let text = read(&run).await;
            let mut i = inner.borrow_mut();
            if i.gone.first().is_some_and(|g| g.0 == run) {
                i.text = Some((run, text));
            }
            if let Some(w) = i.wake.clone() {
                drop(i);
                w();
            }
        });
    }
}

impl RecoveryStore for WebStore {
    fn write(&self, project: Project, about: Recovery) {
        let (text, report) = match project.recovery_text_with_report() {
            Ok(t) => t,
            Err(e) => {
                self.inner.borrow_mut().error = Some(e);
                return;
            }
        };
        let mut about = about;
        about.notices.extend(report.notices());
        let Ok(header) = serde_json::to_string(&about) else { return };
        self.queue(khgis_recovery_put(&self.run, &header, &text));
    }

    fn clear(&self) {
        self.queue(khgis_recovery_delete(&self.run));
    }

    /// The browser's writes can't be waited for; they finish on their own while the page lives.
    fn flush_for(&self, _timeout: Duration) {}

    fn pending(&self) -> Option<Recovery> {
        self.inner.borrow().gone.first().map(|g| g.1.clone())
    }

    fn waiting(&self) -> usize {
        self.inner.borrow().gone.len()
    }

    fn read_pending(&self) -> Result<String, String> {
        let i = self.inner.borrow();
        let first = i.gone.first().map(|g| g.0.as_str()).ok_or("there is no unsaved work to recover")?;
        match &i.text {
            Some((run, text)) if run == first => text.clone(),
            _ => Err("the recovery copy is still being read: try again in a moment".into()),
        }
    }

    fn discard_pending(&self) {
        let first = {
            let mut i = self.inner.borrow_mut();
            i.text = None;
            (!i.gone.is_empty()).then(|| i.gone.remove(0).0)
        };
        if let Some(run) = first {
            self.queue(khgis_recovery_delete(&run));
            self.read_next();
        }
    }

    fn adopt_pending(&self) {
        let first = {
            let mut i = self.inner.borrow_mut();
            i.text = None;
            (!i.gone.is_empty()).then(|| i.gone.remove(0).0)
        };
        if let Some(run) = first {
            self.queue(khgis_recovery_adopt(&run, &self.run));
            self.read_next();
        }
    }

    fn take_error(&self) -> Option<String> {
        self.inner.borrow_mut().error.take()
    }

    fn set_wake(&self, wake: Box<dyn Fn() + Send + Sync>) {
        self.inner.borrow_mut().wake = Some(Rc::from(wake as Box<dyn Fn()>));
    }
}

