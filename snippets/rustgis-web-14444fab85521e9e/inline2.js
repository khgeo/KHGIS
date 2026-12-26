
const DB = "khgis-recovery";
const ALIVE = "khgis.recovery.alive.";
// A tab that hasn't said it is open for this long has gone.
const GONE_MS = 60000;
// Version 2: what each copy is ("about", small) apart from its project text ("text", large), so
// listing the copies at start-up never reads a project. Version 1's single store is dropped.
function db() {
  return new Promise((res, rej) => {
    const r = indexedDB.open(DB, 2);
    r.onupgradeneeded = () => {
      const d = r.result;
      for (const n of Array.from(d.objectStoreNames)) d.deleteObjectStore(n);
      d.createObjectStore("about", { keyPath: "run" });
      d.createObjectStore("text", { keyPath: "run" });
    };
    r.onsuccess = () => res(r.result);
    r.onerror = () => rej(r.error);
    r.onblocked = () => rej(new Error("another KHGIS tab is updating the browser's storage"));
  });
}
let opened = null;
function handle() {
  if (!opened) opened = db().catch((e) => { opened = null; throw e; });
  return opened;
}
async function req(stores, mode, f) {
  const d = await handle();
  return new Promise((res, rej) => {
    const t = d.transaction(stores, mode);
    const q = f(t);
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
// [[run, about], …] of the copies whose tabs are gone: their descriptions only, never their text;
// given up after a few seconds, so a slow or stuck storage never holds the app's start.
export async function khgis_recovery_gone(run) {
  const list = (async () => {
    const now = Date.now();
    const all = await req(["about"], "readonly", (t) => t.objectStore("about").getAll());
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
  })();
  const late = new Promise((_, rej) => setTimeout(() => rej(new Error("the browser's storage didn't answer in time")), 3000));
  return Promise.race([list, late]);
}
export async function khgis_recovery_text(run) {
  const c = await req(["text"], "readonly", (t) => t.objectStore("text").get(run));
  return c ? c.text : null;
}
export function khgis_recovery_put(run, about, text) {
  return inOrder(() => req(["about", "text"], "readwrite", (t) => {
    t.objectStore("text").put({ run, text });
    return t.objectStore("about").put({ run, about });
  }));
}
export function khgis_recovery_delete(run) {
  return inOrder(async () => {
    await req(["about", "text"], "readwrite", (t) => { t.objectStore("text").delete(run); return t.objectStore("about").delete(run); });
    try { localStorage.removeItem(ALIVE + run); } catch (e) {}
  });
}
export function khgis_recovery_adopt(from, to) {
  return inOrder(async () => {
    const [a, x] = await Promise.all([
      req(["about"], "readonly", (t) => t.objectStore("about").get(from)),
      req(["text"], "readonly", (t) => t.objectStore("text").get(from)),
    ]);
    if (!a || !x) return;
    await req(["about", "text"], "readwrite", (t) => {
      t.objectStore("about").delete(from);
      t.objectStore("text").delete(from);
      t.objectStore("text").put({ run: to, text: x.text });
      return t.objectStore("about").put({ run: to, about: a.about });
    });
    try { localStorage.removeItem(ALIVE + from); } catch (e) {}
  });
}
