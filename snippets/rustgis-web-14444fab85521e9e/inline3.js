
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
