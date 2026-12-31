// The RustGIS web app's service worker: it lets the installed app (and the page) start offline.
//
// This file is a template. `cargo xtask web-pwa dist/web`, run after `trunk build` by the deploy
// workflows, fills in VERSION and SHELL with the built files (Trunk names them by content hash) and
// writes the result to dist/web/sw.js. A plain `trunk serve` or `trunk build` has no service worker.
//
// - The app shell (index.html, the hashed .js and .wasm, the manifest) is cached when the worker
//   installs. Hashed files are served cache-first; the page itself network-first, so a new deploy
//   is picked up whenever there is a connection.
// - Map tiles kept for offline use (the phone labs' Keep the Basemap Offline, which the page stores
//   in the TILES cache itself) are answered from that cache when the network fails or refuses
//   them; the worker never stores tiles. Every other request (the AI Assistant, plugins, data the
//   user opens, analytics) is left to the browser: the worker never answers or stores it.
// - A new deploy's worker waits until the page asks it to take over (the "new version" notice in
//   index.html) or every RustGIS window has closed, so the app never changes under the user.

const VERSION = "f6aade013e46bf55";
const SHELL = [
  "data/cambodia_adm3.geojson.zz",
  "data/cambodia_census_2008.json.zz",
  "data/cambodia_field_boundary.onnx",
  "data/cambodia_geology_2006.geojson.zz",
  "data/cambodia_villages_2008.geojson.zz",
  "data/ne_10m_admin_0_countries.geojson.zz",
  "gee-button.html",
  "gee-callback.html",
  "index.html",
  "khgis-document.png",
  "khgis-icon.svg",
  "khgis-loading.svg",
  "khgis-logo.svg",
  "manifest.webmanifest",
  "oauth-callback.html",
  "rustgis-web-976227af6c507d7e.js",
  "rustgis-web-976227af6c507d7e_bg.wasm",
  "snippets/rustgis-web-14444fab85521e9e/inline0.js",
  "snippets/rustgis-web-14444fab85521e9e/inline1.js",
  "snippets/rustgis-web-14444fab85521e9e/inline2.js",
  "snippets/rustgis-web-14444fab85521e9e/inline3.js",
  "snippets/rustgis-web-14444fab85521e9e/inline4.js",
  "snippets/rustgis-web-14444fab85521e9e/inline5.js",
  "snippets/rustgis-web-14444fab85521e9e/inline6.js",
  "snippets/rustgis-web-14444fab85521e9e/inline7.js",
];
// Each shell file's content hash, so a new deploy copies the files it shares with the cache
// already here (the built-in datasets in data/, the icons) instead of downloading them again.
const HASHES = {
  "data/cambodia_adm3.geojson.zz": "447a1f1d96892dda",
  "data/cambodia_census_2008.json.zz": "65a8c991043b478f",
  "data/cambodia_field_boundary.onnx": "17ab0c439e78dec2",
  "data/cambodia_geology_2006.geojson.zz": "2839acf10421fbf6",
  "data/cambodia_villages_2008.geojson.zz": "a32dc28c86d340b4",
  "data/ne_10m_admin_0_countries.geojson.zz": "efb9ab6b3863da90",
  "gee-button.html": "9cf242a6583043a7",
  "gee-callback.html": "db39a19aecfb632f",
  "index.html": "df0b5ead84863307",
  "khgis-document.png": "86f5b8f88de0a4a3",
  "khgis-icon.svg": "aa44147072d9f645",
  "khgis-loading.svg": "1351eb19e235c534",
  "khgis-logo.svg": "27c361a9dae0349a",
  "manifest.webmanifest": "8163502bc3ceb641",
  "oauth-callback.html": "521e5c933a113e09",
  "rustgis-web-976227af6c507d7e.js": "2f1f741f945bd3f9",
  "rustgis-web-976227af6c507d7e_bg.wasm": "e022778becc85326",
  "snippets/rustgis-web-14444fab85521e9e/inline0.js": "7eb749958147a8a2",
  "snippets/rustgis-web-14444fab85521e9e/inline1.js": "aeb2b969e26e021c",
  "snippets/rustgis-web-14444fab85521e9e/inline2.js": "fa57c750767b5436",
  "snippets/rustgis-web-14444fab85521e9e/inline3.js": "bc382af212da6852",
  "snippets/rustgis-web-14444fab85521e9e/inline4.js": "01b6776eb8fbbb6c",
  "snippets/rustgis-web-14444fab85521e9e/inline5.js": "fedb5c55d8f4acb7",
  "snippets/rustgis-web-14444fab85521e9e/inline6.js": "27826edb7ce56f51",
  "snippets/rustgis-web-14444fab85521e9e/inline7.js": "73daca945922ef34",
};
// Where a cache keeps the hashes of the files it holds.
const HASHES_KEY = "__shell_hashes__";
// The icons and the loading logo, served from rustgis-assets: cached when reachable, but never
// required for the install to succeed.
const EXTRA = [
  "https://assets.rustgis.app/images/favicon.png",
  "https://assets.rustgis.app/images/logo.svg",
  "https://assets.rustgis.app/images/icon-192.png",
  "https://assets.rustgis.app/images/icon-512.png",
  "https://assets.rustgis.app/images/icon-maskable-512.png",
  "https://assets.rustgis.app/images/apple-touch-icon.png",
];

// Caches are per origin, and pull request previews share one: name them by scope so one build
// never removes another's.
const PREFIX = "rustgis-" + self.registration.scope + "-";
const CACHE = PREFIX + VERSION;

const urlOf = (path) => new URL(path, self.registration.scope).href;
const PAGE = urlOf("index.html");
// How long the page waits for the network before a cached copy is served instead.
const PAGE_TIMEOUT_MS = 4000;
const CACHED = new Set(SHELL.concat(EXTRA).map(urlOf));
// The basemap tiles kept for offline use, by the page; not named with PREFIX, so a new deploy
// keeps them. Must match OFFLINE_TILES in src/web.rs.
const TILES = "khgis-offline-tiles";
// A tile's address: …/z/x/y or …/z/y/x, with an image or tile extension or none; or x, y and z
// in its query (Google's).
const TILE = /\/\d{1,2}\/\d+\/\d+(\.(png|jpe?g|webp|pbf|mvt))?(\?|$)|[?&]x=\d+&y=\d+&z=\d+/;

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(CACHE).then(async (cache) => {
      // A file an older cache holds with the same hash is copied from it; the rest are fetched,
      // checked against the browser's HTTP cache (the page has usually just downloaded the new
      // .wasm, so it isn't downloaded twice).
      const older = [];
      for (const key of await caches.keys()) {
        if (!key.startsWith(PREFIX) || key === CACHE) continue;
        const old = await caches.open(key);
        const hashes = await old.match(urlOf(HASHES_KEY)).then((r) => (r ? r.json() : {})).catch(() => ({}));
        older.push({ old, hashes });
      }
      await Promise.all(
        SHELL.map(async (p) => {
          const url = urlOf(p);
          for (const { old, hashes } of older) {
            if (hashes[p] && hashes[p] === HASHES[p]) {
              const hit = await old.match(url);
              if (hit) return cache.put(url, hit);
            }
          }
          const resp = await fetch(new Request(url, { cache: "no-cache" }));
          if (!resp.ok) throw new Error(p + ": HTTP " + resp.status);
          return cache.put(url, resp);
        }),
      );
      await cache.put(urlOf(HASHES_KEY), new Response(JSON.stringify(HASHES), { headers: { "Content-Type": "application/json" } }));
      await Promise.all(
        EXTRA.map((p) => cache.add(new Request(urlOf(p), { cache: "reload" })).catch(() => {})),
      );
    }),
  );
});

// KHGIS deploys from its own repository on every push, so a new build should be the one that
// runs after a reload rather than waiting for the viewer to accept the update notice. Upstream
// waits because swapping assets mid-session can leave a page naming files the new cache lacks;
// taking over at install is safe here because `activate` below clears the older caches and the
// page is fetched fresh with its matching assets.
self.addEventListener("install", () => self.skipWaiting());

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith(PREFIX) && k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("message", (event) => {
  if (event.data && event.data.type === "rustgis-update") self.skipWaiting();
});

self.addEventListener("fetch", (event) => {
  const req = event.request;
  if (req.method !== "GET") return;
  if (req.mode === "navigate") {
    // Only the app's own page: `?data=` and the other start-up options are read by the app from
    // the address bar, so every query string gets the same page.
    const page = req.url.split(/[?#]/)[0];
    if (page !== self.registration.scope && page !== PAGE) return;
    // The cached page stays the one this worker installed with: a newer deploy's page would name
    // files this cache does not hold. A connection that stalls instead of failing gets the cached
    // page after a few seconds, so the app still starts.
    const cached = () => caches.match(PAGE, { cacheName: CACHE });
    event.respondWith(
      new Promise((resolve) => {
        let done = false;
        const finish = (resp) => {
          if (!done && resp) {
            done = true;
            resolve(resp);
          }
        };
        const timer = setTimeout(() => cached().then(finish), PAGE_TIMEOUT_MS);
        fetch(req).then(
          (resp) => {
            clearTimeout(timer);
            finish(resp);
          },
          () => {
            clearTimeout(timer);
            cached().then((hit) => finish(hit || Response.error()));
          },
        );
      }),
    );
    return;
  }
  const key = req.url.split("#")[0];
  if (!CACHED.has(key)) {
    if (!TILE.test(key)) return;
    // A tile: the network first, the offline copy when it fails or refuses it.
    const kept = () => caches.match(key, { cacheName: TILES });
    event.respondWith(
      fetch(req).then(
        (resp) => (resp.ok ? resp : kept().then((hit) => hit || resp)),
        () => kept().then((hit) => hit || Response.error()),
      ),
    );
    return;
  }
  event.respondWith(caches.match(key, { cacheName: CACHE }).then((hit) => hit || fetch(req)));
});
