//! The built-in sample project: a world map from Natural Earth (public domain) data.

use rustgis_data::io::read_geojson;
use rustgis_geom::{Coord, lonlat_to_merc};
use rustgis_map::{Bookmark, Camera, ClassMethod, Marker, Ramp, Renderer, Rgba, Symbol};

use crate::Project;

pub use rustgis_render::sample_data::{
    CITIES, COUNTRIES, Detail, LAKES, RIVERS, View, Worldview, countries, dataset, install, set_view, text, view, worldview,
};

/// The worldview this system calls for: `RUSTGIS_WORLDVIEW` (a worldview's code, such as `ind`)
/// when set, else China when the system's time zone or first locale is mainland China's. Nothing
/// is looked up over the network. The engine's unit tests don't look at the system; its
/// integration tests turn that off with [`detect_worldview`].
pub fn system_worldview() -> Worldview {
    if let Some(w) = std::env::var("RUSTGIS_WORLDVIEW").ok().and_then(|v| Worldview::from_code(&v)) {
        return w;
    }
    if !DETECT.load(std::sync::atomic::Ordering::Relaxed) {
        return Worldview::DEFAULT;
    }
    let tz = iana_time_zone::get_timezone().ok();
    let locales: Vec<String> = sys_locale::get_locales().take(4).collect();
    Worldview::detect(tz.as_deref(), locales.iter().map(String::as_str))
}

/// Whether [`system_worldview`] looks at the system's time zone and locales: not in the engine's
/// unit tests, whose sample must not depend on the computer they run on. Integration tests link
/// the library as it ships, with this on, and turn it off with [`detect_worldview`].
static DETECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(!cfg!(test));

/// Turns looking at the system's time zone and locales for the worldview on or off. For the
/// engine's integration tests, which call it before their first session: off, they get the
/// default worldview unless `RUSTGIS_WORLDVIEW` names another, which always comes first.
#[doc(hidden)]
pub fn detect_worldview(on: bool) {
    DETECT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The worldview a preference asks for: a worldview's code, or the system's for `auto` (or
/// anything unknown).
pub fn wanted_worldview(pref: &str) -> Worldview {
    Worldview::from_code(pref).unwrap_or_else(system_worldview)
}

/// The view the preferences ask for: the worldview's (see [`wanted_worldview`]) at the detail
/// `detail` names (`original` or `simplified`; anything else is the default, simplified).
pub fn wanted_view(pref: &str, detail: &str) -> View {
    View::new(wanted_worldview(pref), Detail::from_code(detail).unwrap_or_default())
}

/// Applies the worldview preferences (see [`wanted_view`]) and returns the view asked for. It
/// shows only once its countries are in memory; until then the current one stays, and the caller
/// gets them ([`fetch`], [`download_blocking`]). Nothing is read from disk here.
pub fn apply_view(pref: &str, detail: &str) -> View {
    let v = wanted_view(pref, detail);
    if text(v).is_some() {
        set_view(v);
    }
    v
}

/// Whether downloaded worldviews are kept in the cache folder and read back from it (not in the
/// engine's own tests, which mustn't touch the computer's cache).
static KEEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(!cfg!(test));

/// Turns keeping downloaded worldviews in the cache folder on or off: off for the engine's
/// integration tests, which mustn't touch the computer's cache.
#[doc(hidden)]
pub fn keep_downloads(on: bool) {
    KEEP.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Where a downloaded view is kept: `worldviews/countries_<code>.geojson` (simplified) or
/// `worldviews/original/countries_<code>.geojson` in the cache folder (none in the browser).
fn kept_path(v: View) -> Option<std::path::PathBuf> {
    if v.built_in() || !KEEP.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    rustgis_data::dirs::cache_dir().map(|d| d.join("worldviews").join(v.file()))
}

/// Reads a view kept from an earlier download into memory. A kept file that isn't usable (too
/// big, not text, not countries) is deleted, so it's downloaded again.
fn load_kept(v: View) -> bool {
    let Some(path) = kept_path(v) else { return false };
    let Ok(meta) = std::fs::metadata(&path) else { return false };
    let usable = meta.len() <= v.max_bytes() as u64
        && std::fs::read(&path).ok().and_then(|b| String::from_utf8(b).ok()).is_some_and(|t| install(v, t).is_ok());
    if !usable {
        log::warn!("{}: not a usable worldview, removed", path.display());
        let _ = std::fs::remove_file(&path);
    }
    usable
}

/// Whether a view's countries are at hand: built in, in memory, or kept from an earlier download
/// (read now, so callers on the UI thread use [`fetch`] instead).
pub fn ready(v: View) -> bool {
    text(v).is_some() || load_kept(v)
}

/// Takes a view's downloaded countries: checks and keeps them for this run, and in the cache
/// folder for the next. Not keeping the file only costs a download next time, so it is logged.
pub fn accept(v: View, bytes: Vec<u8>) -> Result<(), String> {
    let w = v.worldview;
    // The original details are published gzipped; inflating stops at the size allowed.
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        crate::render::rustgis_tiles::mvt::gunzip_within(&bytes, v.max_bytes()).map_err(|e| {
            format!("the {} worldview's countries can't be unpacked ({e}): more than {} bytes, or damaged", w.name(), v.max_bytes())
        })?
    } else {
        bytes
    };
    if bytes.len() > v.max_bytes() {
        return Err(format!("the {} worldview's countries are {} bytes, more than the {} allowed", w.name(), bytes.len(), v.max_bytes()));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("the {} worldview's countries aren't UTF-8 text", w.name()))?;
    install(v, text)?;
    // Kept from the copy `install` keeps, not a second one.
    if let (Some(path), Some(text)) = (kept_path(v), self::text(v)) {
        let saved =
            path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| rustgis_data::io::write_atomic(&path, text.as_bytes()));
        if let Err(e) = saved {
            log::warn!("couldn't keep the {} worldview in {}: {e}", w.name(), path.display());
        }
    }
    Ok(())
}

/// How long a worldview's download may take (an original one is about 10 MB).
#[cfg(not(target_arch = "wasm32"))]
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// Gets a view's countries into memory and calls `done` with the outcome: natively on a thread of
/// its own, which reads the kept copy or downloads, checks the file and builds its world outline,
/// so an original (1:10m) view never holds the window; in the browser with its fetch, checking
/// the file when it lands. A download superseded by another choice isn't stopped: it is one
/// request of a fixed size, and what it brings is kept for the run, so choosing that worldview
/// again costs nothing. `done`'s error doesn't name the worldview; the caller's message does.
pub fn fetch(v: View, done: Box<dyn FnOnce(Result<(), String>) + Send>) {
    #[cfg(not(target_arch = "wasm32"))]
    fetch_with(v, done, |url, max| crate::render::rustgis_tiles::cache::download_blocking_within(url, max, DOWNLOAD_TIMEOUT));
    #[cfg(target_arch = "wasm32")]
    {
        let Some(url) = v.url() else {
            return done(Ok(()));
        };
        crate::render::rustgis_tiles::cache::download_limited(
            &url,
            v.max_bytes(),
            Box::new(move |r| done(r.and_then(|bytes| accept(v, bytes)))),
        );
    }
}

/// [`fetch`] natively, downloading with `download` (the address and the most bytes allowed).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch_with(
    v: View,
    done: Box<dyn FnOnce(Result<(), String>) + Send>,
    download: impl FnOnce(&str, usize) -> Result<Vec<u8>, String> + Send + 'static,
) {
    let Some(url) = v.url() else {
        return done(Ok(()));
    };
    {
        let work = move || {
            let r = if load_kept(v) {
                Ok(())
            } else {
                // The error alone: the app's notice names the worldview.
                download(&url, v.max_bytes()).and_then(|bytes| accept(v, bytes))
            };
            if r.is_ok() {
                rustgis_render::prepare_world(v);
            }
            r
        };
        // A thread the system refuses costs the worldview, never the window's time.
        let shared = std::sync::Arc::new(std::sync::Mutex::new(Some((work, done))));
        let mine = shared.clone();
        let spawned = std::thread::Builder::new().name("worldview".into()).spawn(move || {
            if let Some((work, done)) = mine.lock().ok().and_then(|mut g| g.take()) {
                // A panic (a parser on hostile bytes) is the download's error, not a silent stall.
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                    .unwrap_or_else(|payload| Err(crate::bug("the download", payload.as_ref())));
                done(r);
            }
        });
        if spawned.is_err()
            && let Some((_, done)) = shared.lock().ok().and_then(|mut g| g.take())
        {
            done(Err("couldn't start a thread".to_string()));
        }
    }
}

/// Makes a view's countries ready, downloading them and waiting if they aren't at hand (the
/// command line's `--worldview`).
#[cfg(not(target_arch = "wasm32"))]
pub fn download_blocking(v: View) -> Result<(), String> {
    if ready(v) {
        return Ok(());
    }
    let url = v.url().ok_or("the default worldview is built in")?;
    let bytes = crate::render::rustgis_tiles::cache::download_blocking_within(&url, v.max_bytes(), DOWNLOAD_TIMEOUT)
        .map_err(|e| format!("couldn't download the {} worldview: {e}", v.worldview.name()))?;
    accept(v, bytes)
}

fn cam(lon: f64, lat: f64, res: f64) -> Camera {
    Camera { center: lonlat_to_merc(Coord::new(lon, lat)), res, bearing: 0.0, pitch: 0.0, isometric: false }
}

/// Whether the project has a layer named `Countries` holding exactly the built-in countries of
/// view `v` (the sample's, whether or not it may be swapped).
pub fn holds_countries(s: &crate::Session, v: View) -> bool {
    dataset(v).is_some_and(|d| s.map().layers.iter().any(|l| l.name == "Countries" && l.dataset.features == d.features))
}

/// Swaps an untouched sample project's countries from view `from` to `to`: only in a project
/// that is unsaved, unchanged and has nothing to undo, and only a layer named `Countries` holding
/// exactly the built-in countries of `from`. Returns whether a layer was swapped.
///
/// It runs on the UI thread, where the app applies a chosen worldview, and copies the view's
/// countries read ahead of time. The copy shares the features (`Features` is copy on write):
/// measured at 15 µs for an original (1:10m) view.
pub fn swap_countries(s: &mut crate::Session, from: View, to: View) -> bool {
    if from == to || s.dirty() || s.path.is_some() || s.can_undo() {
        return false;
    }
    // Read once per view (ahead of time on the desktop, see `fetch`), so a swap only copies.
    let (Some(old), Some(new)) = (dataset(from), dataset(to)) else {
        return false;
    };
    let Some(l) = s.map_mut().layers.iter_mut().find(|l| l.name == "Countries" && l.dataset.features == old.features) else {
        return false;
    };
    l.dataset = new.clone();
    l.selection.clear();
    l.touch_geometry();
    true
}

/// Slate gray country borders: visible against both the near-white lowest population class and the ocean.
const COUNTRY_BORDER: Rgba = Rgba::rgb(0x7D, 0x8C, 0x96);

/// "World Atlas": countries by population, cities sized by population, rivers and lakes.
pub fn world_project() -> Project {
    // The default built-in worldview never changes, and `Features` is copy-on-write, so caching
    // the built project avoids re-parsing the four Natural Earth GeoJSON files and recomputing
    // Jenks breaks on every sample open and test. Renew live map and layer instance ids on each
    // copy so a fresh sample session never shares identities with an earlier one.
    // The view is read once and decides: the default view's countries are `COUNTRIES`, built in.
    // (Not the text's address: each crate that uses the constant has its own copy of it.)
    let shown = view();
    if shown == View::DEFAULT {
        static DEFAULT_WORLD: std::sync::OnceLock<Project> = std::sync::OnceLock::new();
        let mut p = DEFAULT_WORLD
            .get_or_init(|| {
                // This bundled project is shared by later sessions, even if its first caller cancels.
                let _probe = rustgis_data::progress::install(None);
                build_world_project(COUNTRIES)
            })
            .clone();
        for map in &mut p.maps {
            map.renew_instance_id();
            for layer in &mut map.layers {
                layer.renew_instance_id();
            }
        }
        return p;
    }
    // `view` gives a view only once its countries are at hand, so `text` has them; the fallback
    // is what `countries` takes too.
    build_world_project(text(shown).unwrap_or(COUNTRIES))
}

fn build_world_project(countries_text: &str) -> Project {
    let mut p = Project::new("World Atlas");
    let map = p.map_mut();
    map.name = "World".into();
    map.basemap = rustgis_map::Basemap::Ocean;
    let mut add = |name: &str, text: &str| read_geojson(text, name).ok().map(|(ds, _)| map.add_dataset(ds));
    let countries = add("Countries", countries_text);
    let lakes = add("Lakes", LAKES);
    let rivers = add("Rivers", RIVERS);
    let cities = add("Cities", CITIES);
    if let Some(l) = countries.and_then(|id| map.layer_mut(id)) {
        let base = Symbol { fill: Rgba::rgb(200, 200, 200), stroke: COUNTRY_BORDER, stroke_width: 0.6, size: 0.0, marker: Marker::Circle };
        if let Ok(r) = Renderer::graduated(&l.dataset, &[], "pop_est", 5, ClassMethod::NaturalBreaks, Ramp::Lagoon, base) {
            l.renderer = r;
            l.renderer.map_symbols(|s| {
                s.stroke = COUNTRY_BORDER;
                s.stroke_width = 0.6;
            });
        }
        l.labels.enabled = true;
        l.labels.default.field = "name".into();
        l.labels.default.size = 8.5;
        l.labels.default.color = Rgba::rgb(0x33, 0x3A, 0x44);
    }
    if let Some(l) = lakes.and_then(|id| map.layer_mut(id)) {
        l.renderer = Renderer::Single(Symbol {
            fill: Rgba::rgb(0x9C, 0xC6, 0xE0),
            stroke: Rgba::rgb(0x6E, 0xA4, 0xC8),
            stroke_width: 0.5,
            size: 0.0,
            marker: Marker::Circle,
        });
    }
    if let Some(l) = rivers.and_then(|id| map.layer_mut(id)) {
        l.renderer = Renderer::Single(Symbol {
            fill: Rgba::rgb(0x4F, 0x8F, 0xC6),
            stroke: Rgba::rgb(0x4F, 0x8F, 0xC6),
            stroke_width: 1.2,
            size: 0.0,
            marker: Marker::Circle,
        });
    }
    if let Some(l) = cities.and_then(|id| map.layer_mut(id)) {
        let base = Symbol {
            fill: Rgba::new(0xE0, 0x6A, 0x3B, 220),
            stroke: Rgba::rgb(255, 255, 255),
            stroke_width: 0.8,
            size: 6.0,
            marker: Marker::Circle,
        };
        if let Ok(r) = Renderer::proportional(&l.dataset, &[], "pop_max", base) {
            l.renderer = r;
            if let Renderer::Proportional { min_size, max_size, .. } = &mut l.renderer {
                *min_size = 3.5;
                *max_size = 18.0;
            }
        }
        l.labels.default.field = "name".into();
        l.labels.default.size = 8.0;
        l.labels.default.bold = true;
        l.labels.default.color = Rgba::rgb(0x5A, 0x2A, 0x14);
        l.max_scale = None;
    }
    map.bookmarks = vec![
        Bookmark::new("World", cam(10.0, 15.0, 26_000.0)),
        Bookmark::new("Europe", cam(12.0, 50.0, 5_200.0)),
        Bookmark::new("Africa", cam(19.0, 2.0, 8_500.0)),
        Bookmark::new("Americas", cam(-80.0, 12.0, 15_000.0)),
        Bookmark::new("East Asia", cam(118.0, 32.0, 6_500.0)),
    ];
    map.camera = cam(10.0, 18.0, 26_000.0);
    p
}

/// Cambodia's official administrative boundaries: the country (ADM0), its 25 provinces (ADM1),
/// 209 districts (ADM2: municipalities, districts and khans) and 1,702 communes (ADM3: communes
/// and sangkats), with English and Khmer names, their kind (ស្រុក, ក្រុង, ខណ្ឌ, ឃុំ, សង្កាត់),
/// codes and the units they are in. Bundled so KHGIS opens on Cambodia, and picks an area, without
/// a network. The 2024 provinces, districts and communes are simplified together (a shared border
/// stays shared) to some 80 m for communes; the communes are kept compressed and read once,
/// when first asked for ([`cambodia_communes`]).
///
/// The source punches Tonle Sap out of the national outline; those interior rings are filled, so
/// the country boundary covers the lake. The lake itself is a layer of its own.
pub const CAMBODIA_COUNTRY: &str = include_str!("../data/cambodia_adm0.geojson");
pub const CAMBODIA_PROVINCES: &str = include_str!("../data/cambodia_adm1.geojson");
pub const CAMBODIA_DISTRICTS: &str = include_str!("../data/cambodia_adm2.geojson");
/// The communes, zlib-compressed (5.6 MB of GeoJSON in 1.2 MB). The browser app fetches them
/// beside it instead ([`rustgis_data::bundled`]).
#[cfg(not(target_arch = "wasm32"))]
const CAMBODIA_COMMUNES_ZLIB: &[u8] = include_bytes!("../data/cambodia_adm3.geojson.zz");

/// Unpacks a bundled dataset the first time it is there to unpack, then keeps it: compiled in
/// natively, fetched beside the browser app (empty until it has come).
fn unpacked(text: &'static std::sync::OnceLock<String>, bundle: rustgis_data::bundled::Bundle, limit: usize) -> &'static str {
    if let Some(t) = text.get() {
        return t;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let zlib = Some(match bundle {
        rustgis_data::bundled::Bundle::CambodiaGeology => CAMBODIA_GEOLOGY_ZLIB,
        rustgis_data::bundled::Bundle::CambodiaCensus => CAMBODIA_CENSUS_ZLIB,
        rustgis_data::bundled::Bundle::CambodiaVillages => CAMBODIA_VILLAGES_ZLIB,
        _ => CAMBODIA_COMMUNES_ZLIB,
    });
    #[cfg(target_arch = "wasm32")]
    let zlib = rustgis_data::bundled::get(bundle);
    let Some(zlib) = zlib else { return "" };
    text.get_or_init(|| {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(zlib, limit)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default()
    })
}

/// Cambodia's 1,702 communes and sangkats as GeoJSON (see [`CAMBODIA_COUNTRY`]): unpacked the
/// first time they are asked for, then kept. Empty if the bundle can't be unpacked (it always can:
/// a test unpacks it), or in the browser until it has been fetched
/// ([`rustgis_data::bundled::not_ready`] says why).
pub fn cambodia_communes() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    unpacked(&TEXT, rustgis_data::bundled::Bundle::CambodiaCommunes, 64 << 20)
}
/// Geology of Cambodia (2006) by Save Cambodia's Wildlife (Atlas of Cambodia), as Open Development
/// Cambodia publishes it: 22 units, unsimplified, in degrees, each with its name in English (`name`)
/// and Khmer (`name_km`, from the Geology Poster's glossary), zlib-compressed (14.5 MB of GeoJSON in
/// 4.6 MB). The browser app fetches it beside it instead.
#[cfg(not(target_arch = "wasm32"))]
const CAMBODIA_GEOLOGY_ZLIB: &[u8] = include_bytes!("../data/cambodia_geology_2006.geojson.zz");

/// The geology as GeoJSON: unpacked when first asked for, then kept. Empty if the bundle can't be
/// unpacked (it always can: a test unpacks it), or in the browser until it has been fetched
/// ([`rustgis_data::bundled::not_ready`] says why).
pub fn cambodia_geology() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    unpacked(&TEXT, rustgis_data::bundled::Bundle::CambodiaGeology, 32 << 20)
}

/// The General Population Census of Cambodia 2008 (National Institute of Statistics) by province
/// (24), district (193) and commune (1,621), every field the census GIS data has, simplified to
/// some 60 m, in degrees, with `name_km` from the 2024 boundaries where a unit's code and name
/// match: one JSON object of three GeoJSON collections keyed province, district and commune,
/// zlib-compressed (7.1 MB in 1.9 MB). The browser app fetches it when first asked for.
#[cfg(not(target_arch = "wasm32"))]
const CAMBODIA_CENSUS_ZLIB: &[u8] = include_bytes!("../data/cambodia_census_2008.json.zz");
/// The census of 2008's 14,073 villages as points, with every census field and the codes of
/// their commune, district and province, zlib-compressed (27.9 MB of GeoJSON in 4.7 MB). The
/// browser app fetches it when first asked for.
#[cfg(not(target_arch = "wasm32"))]
const CAMBODIA_VILLAGES_ZLIB: &[u8] = include_bytes!("../data/cambodia_villages_2008.geojson.zz");
/// Cambodia's 50 protected areas under the Ministry of Environment (2018), simplified to some
/// 40 m, zlib-compressed (376 kB in 115 kB): small enough to carry in the browser app too.
const CAMBODIA_PROTECTED_AREAS_ZLIB: &[u8] = include_bytes!("../data/cambodia_protected_areas_2018.geojson.zz");

/// The census of 2008's provinces, districts and communes (see [`CAMBODIA_CENSUS_ZLIB`]): unpacked
/// when first asked for, then kept; empty in the browser until it has been fetched.
pub fn cambodia_census() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    unpacked(&TEXT, rustgis_data::bundled::Bundle::CambodiaCensus, 32 << 20)
}

/// The census of 2008's villages as GeoJSON: unpacked when first asked for, then kept; empty in
/// the browser until it has been fetched.
pub fn cambodia_villages() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    unpacked(&TEXT, rustgis_data::bundled::Bundle::CambodiaVillages, 64 << 20)
}

/// The protected areas (2018) as GeoJSON: unpacked when first asked for, then kept.
pub fn cambodia_protected_areas() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(CAMBODIA_PROTECTED_AREAS_ZLIB, 4 << 20)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default()
    })
}

/// The id of the basemap KHGIS starts on (the first of [`WEB_BASEMAPS`], Google Satellite).
pub const DEFAULT_BASEMAP_ID: &str = "google-satellite";

/// The web basemaps the Layers panel offers: (name, tile address, credit, most detailed zoom), the
/// one KHGIS starts on first.
/// Google's are its public map tiles, as QGIS users add them as XYZ Tiles; they come under
/// Google's terms of service.
pub const WEB_BASEMAPS: [(&str, &str, &str, u8); 11] = [
    ("Google Satellite", "https://mt1.google.com/vt/lyrs=s&x={x}&y={y}&z={z}", "Imagery © Google", 20),
    (
        "Esri Shaded Relief",
        "https://server.arcgisonline.com/ArcGIS/rest/services/World_Shaded_Relief/MapServer/tile/{z}/{y}/{x}",
        "Esri, USGS, NOAA",
        13,
    ),
    (
        "Esri World Imagery",
        "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
        "Esri, Maxar, Earthstar Geographics, and the GIS User Community",
        19,
    ),
    (
        "Esri World Topographic",
        "https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/{z}/{y}/{x}",
        "Esri, HERE, Garmin, FAO, NOAA, USGS, OpenStreetMap contributors",
        19,
    ),
    (
        "Esri Light Gray Canvas",
        "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Base/MapServer/tile/{z}/{y}/{x}",
        "Esri, HERE, Garmin, OpenStreetMap contributors",
        16,
    ),
    ("OpenStreetMap", "https://tile.openstreetmap.org/{z}/{x}/{y}.png", "© OpenStreetMap contributors", 19),
    ("Google Hybrid", "https://mt1.google.com/vt/lyrs=y&x={x}&y={y}&z={z}", "Imagery and map data © Google", 20),
    ("Google Roads", "https://mt1.google.com/vt/lyrs=m&x={x}&y={y}&z={z}", "Map data © Google", 20),
    ("Google Terrain", "https://mt1.google.com/vt/lyrs=p&x={x}&y={y}&z={z}", "Map data © Google", 20),
    ("Google Terrain Only", "https://mt1.google.com/vt/lyrs=t&x={x}&y={y}&z={z}", "Map data © Google", 15),
    ("Google Labels Only", "https://mt1.google.com/vt/lyrs=h&x={x}&y={y}&z={z}", "Map data © Google", 20),
];

/// Tonle Sap, which the administrative boundaries leave as a gap between provinces.
pub const CAMBODIA_TONLESAP: &str = include_str!("../data/cambodia_tonlesap.geojson");

/// "Cambodia": KHGIS's home map. Satellite imagery under glowing province outlines labelled in
/// Khmer and English, districts drawn faintly, with a bookmark per region.
pub fn cambodia_project(khmer: bool) -> Project {
    let mut p = Project::new(if khmer { "កម្ពុជា" } else { "Cambodia" });
    let map = p.map_mut();
    map.name = if khmer { "កម្ពុជា".into() } else { "Cambodia".into() };
    // The basemap: Google's satellite imagery (the Layers panel's Basemap row switches it to
    // shaded relief, topographic, OpenStreetMap or a drawn one).
    map.basemap = rustgis_map::Basemap::Blank;
    let (name, url, attribution, max_zoom) = WEB_BASEMAPS[0];
    let mut relief = rustgis_map::tiles::TileLayer::new(name, rustgis_map::tiles::TileKind::Raster, url);
    relief.attribution = attribution.into();
    relief.max_zoom = max_zoom;
    relief.id = DEFAULT_BASEMAP_ID.into();
    map.tiles.push(relief);

    let mut add = |name: &str, text: &str| read_geojson(text, name).ok().map(|(ds, _)| map.add_dataset(ds));
    // Bottom to top: the lake sits in the gap the provinces leave, then districts, provinces, and
    // the national outline drawn over them.
    let lake = add(if khmer { "បឹងទន្លេសាប" } else { "Tonle Sap Lake" }, CAMBODIA_TONLESAP);
    let districts = add(if khmer { "ស្រុក/ខណ្ឌ" } else { "Districts" }, CAMBODIA_DISTRICTS);
    let provinces = add(if khmer { "ខេត្ត/រាជធានី" } else { "Provinces" }, CAMBODIA_PROVINCES);
    let country = add(if khmer { "ព្រំដែនជាតិ" } else { "National Boundary" }, CAMBODIA_COUNTRY);
    let cyan = Rgba::rgb(0x22, 0xD3, 0xEE);
    if let Some(l) = lake.and_then(|id| map.layer_mut(id)) {
        l.renderer = Renderer::Single(Symbol {
            fill: Rgba::new(0x38, 0xBD, 0xF8, 110),
            stroke: Rgba::new(0x7D, 0xD3, 0xFC, 180),
            stroke_width: 0.8,
            size: 0.0,
            marker: Marker::Circle,
        });
    }
    if let Some(l) = country.and_then(|id| map.layer_mut(id)) {
        l.renderer = Renderer::Single(Symbol {
            fill: Rgba::new(0, 0, 0, 0),
            stroke: Rgba::new(0xE6, 0xFB, 0xFF, 220),
            stroke_width: 2.2,
            size: 0.0,
            marker: Marker::Circle,
        });
    }
    if let Some(l) = districts.and_then(|id| map.layer_mut(id)) {
        l.renderer = Renderer::Single(Symbol {
            fill: Rgba::new(0, 0, 0, 0),
            stroke: Rgba::new(0xCF, 0xFA, 0xFE, 90),
            stroke_width: 0.5,
            size: 0.0,
            marker: Marker::Circle,
        });
    }
    if let Some(l) = provinces.and_then(|id| map.layer_mut(id)) {
        l.renderer = Renderer::Single(Symbol {
            fill: Rgba::new(0x22, 0xD3, 0xEE, 18),
            stroke: cyan,
            stroke_width: 1.6,
            size: 0.0,
            marker: Marker::Circle,
        });
        l.labels.enabled = true;
        l.labels.default.field = if khmer { "name_km".into() } else { "name".into() };
        l.labels.default.size = 10.0;
        l.labels.default.bold = true;
        l.labels.default.color = Rgba::rgb(0xE6, 0xFB, 0xFF);
        l.labels.default.halo = true;
        l.labels.default.halo_color = Some(Rgba::new(0x05, 0x0B, 0x1A, 220));
    }
    map.bookmarks = vec![
        Bookmark::new(if khmer { "កម្ពុជា" } else { "Cambodia" }, cam(104.95, 12.55, 820.0)),
        Bookmark::new(if khmer { "ភ្នំពេញ" } else { "Phnom Penh" }, cam(104.92, 11.56, 18.0)),
        Bookmark::new(if khmer { "សៀមរាប និងអង្គរ" } else { "Siem Reap & Angkor" }, cam(103.86, 13.41, 25.0)),
        Bookmark::new(if khmer { "បឹងទន្លេសាប" } else { "Tonle Sap" }, cam(104.1, 12.85, 160.0)),
        Bookmark::new(if khmer { "ឆ្នេរសមុទ្រ" } else { "Coast" }, cam(103.7, 10.8, 160.0)),
        Bookmark::new(if khmer { "ភូមិភាគឦសាន" } else { "Northeast" }, cam(107.0, 13.6, 220.0)),
    ];
    map.camera = cam(104.95, 12.55, 820.0);
    p
}

#[cfg(test)]
mod cambodia_tests {
    /// A project exchanged for another comes back whole, layers and layouts, with its file.
    #[test]
    fn exchanged_projects_come_back_whole() {
        let mut s = crate::Session::new(super::world_project());
        let world = s.map().layers.len();
        s.run("layout.new", &serde_json::json!({"name": "Sheet"})).unwrap();
        let (kept, path) = s.exchange_project(super::cambodia_project(false), None).unwrap();
        assert_eq!(s.map().layers.len(), 4);
        assert!(s.active_layout.is_none() && path.is_none());
        let (cambodia, _) = s.exchange_project(kept, Some("world.rgis".into())).unwrap();
        assert_eq!(cambodia.maps[0].layers.len(), 4);
        assert_eq!(s.map().layers.len(), world);
        assert_eq!(s.project.layouts.len(), 1);
        assert_eq!(s.path.as_deref(), Some(std::path::Path::new("world.rgis")));
        assert!(!s.dirty());
    }

    /// KHGIS starts on Cambodia's view and basemap alone; the Cambodia card has the layers.
    #[test]
    fn cambodia_without_its_layers_keeps_the_view_and_basemap() {
        let mut s = crate::Session::new(super::world_project());
        s.run("project.cambodia", &serde_json::json!({"layers": false})).unwrap();
        assert!(s.map().layers.is_empty());
        assert_eq!(s.map().tiles.len(), 1);
        assert_eq!(s.map().camera, super::cambodia_project(false).maps[0].camera);
        s.run("project.cambodia", &serde_json::json!({})).unwrap();
        assert_eq!(s.map().layers.len(), 4);
    }

    #[test]
    fn the_cambodia_project_has_provinces_districts_and_imagery() {
        for khmer in [false, true] {
            let p = super::cambodia_project(khmer);
            let m = &p.maps[0];
            // Tonle Sap, districts, provinces and the national boundary, on Google Satellite.
            assert_eq!(m.layers.len(), 4);
            assert_eq!(m.tiles.len(), 1);
            assert_eq!(m.tiles[0].id, super::DEFAULT_BASEMAP_ID);
            assert_eq!(m.tiles[0].name, "Google Satellite");
            assert!(!m.tiles[0].overlay);
            let provinces = m.layers.iter().find(|l| l.labels.enabled).unwrap();
            assert_eq!(provinces.dataset.features.len(), 25);
            // Every district too (a shape the reader skipped would be a hole in the map).
            assert!(m.layers.iter().any(|l| l.dataset.features.len() == 209), "a district is missing");
        }
    }
}
