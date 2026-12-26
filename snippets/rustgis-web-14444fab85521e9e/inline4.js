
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
