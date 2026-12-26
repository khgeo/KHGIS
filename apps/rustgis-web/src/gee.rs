//! Earth Engine Code's runner in the browser: the script runs in a Web Worker (`gee/worker.js`)
//! with Google's Earth Engine JavaScript client, and says what it printed, drew and charted in
//! messages the pane takes; and Google's sign-in, whose token stays in memory.

use std::cell::RefCell;

use rustgis_ui_egui::{GeeEvents, GeeRunner, Slot};
use serde_json::Value;
use wasm_bindgen::prelude::*;

const WORKER: &str = include_str!("gee/worker.js");

// Google's client (Apache-2.0), at a pinned version and checked against its hash: some 1.7 MB
// (250 kB on the wire), fetched the first time a script runs and kept by the browser.
#[wasm_bindgen(inline_js = r#"
const CLIENT = "https://cdn.jsdelivr.net/npm/@google/earthengine@1.7.57/build/browser.js";
const HASH = "sha384-7FNyvQHpqtwqDQxdUoRV8rgpwwTKaYBNvHSWyDcBH8viMPVuwI269FySg4HdUJvv";
let client = null;
let worker = null;
let run = 0;
function loaded() {
  if (!client) {
    client = fetch(CLIENT, { integrity: HASH, cache: "force-cache", credentials: "omit" }).then((r) => {
      if (!r.ok) throw new Error("Google's Earth Engine client couldn't be downloaded (" + r.status + ")");
      return r.text();
    });
    client.catch(() => { client = null; });
  }
  return client;
}
export function gee_stop() {
  run += 1;
  if (worker) worker.terminate();
  worker = null;
}
export function gee_start(source, message, tell) {
  gee_stop();
  const mine = run;
  const say = (m) => { if (mine === run) tell(JSON.stringify(m)); };
  loaded().then((text) => {
    if (mine !== run) return;
    const address = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    worker = new Worker(address);
    URL.revokeObjectURL(address);
    worker.onmessage = (e) => say(e.data);
    worker.onerror = (e) => { say({ t: "failed", text: e.message || "the script's runner stopped" }); e.preventDefault(); };
    worker.postMessage({ ...JSON.parse(message), t: "start", client: text });
  }).catch((e) => say({ t: "failed", text: String((e && e.message) || e) }));
}
export function gee_post(message) {
  if (worker) worker.postMessage(JSON.parse(message));
}
export function gee_sign_in(client_id, scope, tell) {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  const state = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  const back = new URL("gee-callback.html", document.baseURI).href;
  const q = new URLSearchParams({ client_id, redirect_uri: back, response_type: "token", scope, state, include_granted_scopes: "false" });
  const popup = window.open("https://accounts.google.com/o/oauth2/v2/auth?" + q, "khgis-gee", "popup,width=520,height=720");
  if (!popup) return tell("", 0, "the browser blocked the sign-in window: allow pop-ups for this site, then sign in again");
  const channel = new BroadcastChannel("khgis-gee-sign-in");
  let done = false;
  const finish = (token, seconds, error) => {
    if (done) return;
    done = true;
    clearTimeout(limit);
    channel.close();
    tell(token, seconds, error);
  };
  const limit = setTimeout(() => finish("", 0, "the sign-in timed out: finish it within five minutes"), 300000);
  channel.onmessage = (e) => {
    const a = new URLSearchParams(String(e.data));
    if (a.get("state") !== state) return;
    if (a.get("access_token")) finish(a.get("access_token"), Number(a.get("expires_in")) || 3600, "");
    else finish("", 0, "Google didn't sign in: " + (a.get("error_description") || a.get("error") || "no answer"));
  };
}
"#)]
extern "C" {
    fn gee_start(source: &str, message: &str, tell: &js_sys::Function);
    fn gee_post(message: &str);
    fn gee_stop();
    fn gee_sign_in(client_id: &str, scope: &str, tell: &js_sys::Function);
}

/// What a script needs: Earth Engine alone.
const SCOPE: &str = "https://www.googleapis.com/auth/earthengine";

thread_local! {
    /// What the running script tells; kept while it may.
    static TELL: RefCell<Option<Closure<dyn FnMut(String)>>> = const { RefCell::new(None) };
    static SIGNED: RefCell<Option<Closure<dyn FnMut(String, f64, String)>>> = const { RefCell::new(None) };
}

/// The runner for the Earth Engine Code pane.
pub fn runner(ctx: egui::Context) -> GeeRunner {
    let sign_ctx = ctx.clone();
    GeeRunner {
        start: Box::new(move |message: &Value, events: GeeEvents| {
            let ctx = ctx.clone();
            let tell = Closure::<dyn FnMut(String)>::new(move |text: String| {
                if let Ok(v) = serde_json::from_str(&text) {
                    events.lock().unwrap_or_else(|e| e.into_inner()).push(v);
                    ctx.request_repaint();
                }
            });
            gee_start(WORKER, &message.to_string(), tell.as_ref().unchecked_ref());
            TELL.with(|t| *t.borrow_mut() = Some(tell));
        }),
        post: Box::new(|message: &Value| gee_post(&message.to_string())),
        stop: Box::new(gee_stop),
        sign_in: Box::new(move |client_id: &str, slot: Slot<Result<(String, f64), String>>| {
            let ctx = sign_ctx.clone();
            let tell = Closure::<dyn FnMut(String, f64, String)>::new(move |token: String, seconds: f64, error: String| {
                let r = if error.is_empty() { Ok((token, seconds)) } else { Err(error) };
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                ctx.request_repaint();
            });
            gee_sign_in(client_id, SCOPE, tell.as_ref().unchecked_ref());
            SIGNED.with(|t| *t.borrow_mut() = Some(tell));
        }),
    }
}
