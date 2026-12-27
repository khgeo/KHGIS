//! Crop Monitor's field model in the browser: up to four Web Workers (`fieldnet/worker.js`) work
//! out the pieces of a picture with `fieldnet/fieldnet.wasm`, a small build of `fieldnet.c` that
//! reckons four numbers at a time (its head says how it is built), so the page stays free.

use std::cell::RefCell;
use std::sync::Arc;

use rustgis_ui_egui::field_net::{Job, Runner};
use wasm_bindgen::prelude::*;

const WORKER: &str = include_str!("fieldnet/worker.js");
const CODE: &[u8] = include_bytes!("fieldnet/fieldnet.wasm");

#[wasm_bindgen(inline_js = r#"
let mine = [];
export function field_net_start(source, code, net, weights, side, count, piece, done) {
  for (const w of mine) w.terminate();
  mine = [];
  const phone = matchMedia("(pointer: coarse)").matches;
  const n = Math.min(count, phone ? 2 : 4, Math.max(1, (navigator.hardwareConcurrency || 2) - 1));
  const address = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
  let next = 0;
  const give = (w) => {
    const k = next++;
    const image = piece(k);
    if (image) w.postMessage({ piece: k, side, image }, [image.buffer]);
    else w.terminate();
  };
  const set = JSON.parse(net);
  for (let i = 0; i < n; i++) {
    const w = new Worker(address);
    mine.push(w);
    w.onmessage = (e) => {
      const m = e.data;
      done(m.piece, m.out ? m.out.subarray(0, 2 * side * side) : null, m.error || "");
      if (m.error) w.terminate();
      else give(w);
    };
    w.onerror = (e) => { done(-1, null, e.message || "the field model's worker stopped"); e.preventDefault(); };
    w.postMessage({ net: set, code, weights });
    give(w);
  }
  URL.revokeObjectURL(address);
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    #[expect(clippy::too_many_arguments, reason = "one call hands over the whole job")]
    fn field_net_start(
        source: &str,
        code: &js_sys::Uint8Array,
        net: &str,
        weights: &js_sys::Float32Array,
        side: usize,
        count: usize,
        piece: &js_sys::Function,
        done: &js_sys::Function,
    ) -> Result<(), JsValue>;
}

type Piece = Closure<dyn Fn(usize) -> Option<js_sys::Float32Array>>;
type Done = Closure<dyn Fn(i32, Option<js_sys::Float32Array>, String)>;

thread_local! {
    /// What the workers of the last picture call; kept while they may.
    static CALLS: RefCell<Option<(Piece, Done)>> = const { RefCell::new(None) };
}

/// The runner for the field model.
pub fn runner(ctx: egui::Context) -> Runner {
    Box::new(move |job: Arc<Job>| {
        let (j, k, ctx) = (job.clone(), job.clone(), ctx.clone());
        let piece = Piece::new(move |k: usize| j.piece(k).map(|p| js_sys::Float32Array::from(p.as_slice())));
        let done = Done::new(move |n: i32, out: Option<js_sys::Float32Array>, error: String| {
            k.done(usize::try_from(n).unwrap_or(0), out.map(|o| o.to_vec()).ok_or(error));
            ctx.request_repaint();
        });
        let started = field_net_start(
            WORKER,
            &js_sys::Uint8Array::from(CODE),
            &serde_json::json!({"steps": job.net.steps, "pictures": job.net.pictures}).to_string(),
            &js_sys::Float32Array::from(job.net.weights.as_slice()),
            job.side,
            job.count,
            piece.as_ref().unchecked_ref(),
            done.as_ref().unchecked_ref(),
        );
        if let Err(e) = started {
            job.done(0, Err(format!("{e:?}")));
        }
        CALLS.with(|c| *c.borrow_mut() = Some((piece, done)));
    })
}
