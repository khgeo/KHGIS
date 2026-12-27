//! The large built-in datasets the browser fetches beside the app instead of carrying them inside
//! it: the geology of Cambodia, its communes and the detailed world outline. Natively they are
//! compiled in and never come here. In the browser the app starts without them, fetches each
//! from `data/<file>` and hands it over with [`provide`] (or says why it couldn't with [`fail`]);
//! until then [`get`] has nothing and the code that wants one says it is still on its way
//! ([`not_ready`]).

use std::sync::{Mutex, OnceLock};

/// A dataset fetched beside the browser app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bundle {
    /// Geology of Cambodia (2006), zlib-compressed GeoJSON.
    CambodiaGeology,
    /// Cambodia's 1,702 communes and sangkats, zlib-compressed GeoJSON.
    CambodiaCommunes,
    /// Natural Earth's 1:10m countries, zlib-compressed GeoJSON.
    WorldCountries,
    /// The census of 2008 by province, district and commune: zlib-compressed JSON of three
    /// GeoJSON collections. Fetched in the browser only when first asked for.
    CambodiaCensus,
    /// The census of 2008's 14,073 villages, zlib-compressed GeoJSON. Fetched in the browser only
    /// when first asked for.
    CambodiaVillages,
    /// AgriMapper's model of Cambodian field boundaries (ONNX), which the interface runs for Crop
    /// Monitor. Fetched in the browser only when first asked for.
    FieldModel,
}

impl Bundle {
    pub const ALL: [Bundle; 6] = [
        Bundle::CambodiaGeology,
        Bundle::CambodiaCommunes,
        Bundle::WorldCountries,
        Bundle::CambodiaCensus,
        Bundle::CambodiaVillages,
        Bundle::FieldModel,
    ];

    /// Fetched only once something asks for it ([`not_ready`] asks), not as the app starts: data a
    /// phone shouldn't download until it is used.
    pub fn on_demand(self) -> bool {
        matches!(self, Bundle::CambodiaCensus | Bundle::CambodiaVillages | Bundle::FieldModel)
    }

    /// Its file, in the app's `data/` folder.
    pub fn file(self) -> &'static str {
        match self {
            Bundle::CambodiaGeology => "cambodia_geology_2006.geojson.zz",
            Bundle::CambodiaCommunes => "cambodia_adm3.geojson.zz",
            Bundle::WorldCountries => "ne_10m_admin_0_countries.geojson.zz",
            Bundle::CambodiaCensus => "cambodia_census_2008.json.zz",
            Bundle::CambodiaVillages => "cambodia_villages_2008.geojson.zz",
            Bundle::FieldModel => "cambodia_field_boundary.onnx",
        }
    }

    /// What it is, for a message.
    pub fn title(self) -> &'static str {
        match self {
            Bundle::CambodiaGeology => "the built-in geology of Cambodia",
            Bundle::CambodiaCommunes => "the built-in communes of Cambodia",
            Bundle::WorldCountries => "the detailed world outline",
            Bundle::CambodiaCensus => "the built-in census of 2008",
            Bundle::CambodiaVillages => "the built-in villages of the 2008 census",
            Bundle::FieldModel => "the field boundary model",
        }
    }

    fn index(self) -> usize {
        match self {
            Bundle::CambodiaGeology => 0,
            Bundle::CambodiaCommunes => 1,
            Bundle::WorldCountries => 2,
            Bundle::CambodiaCensus => 3,
            Bundle::CambodiaVillages => 4,
            Bundle::FieldModel => 5,
        }
    }
}

static READY: [OnceLock<Vec<u8>>; 6] = [const { OnceLock::new() }; 6];
static FAILED: Mutex<[Option<String>; 6]> = Mutex::new([const { None }; 6]);
/// The on-demand datasets asked for and not yet being fetched, and those being fetched.
static WANTED: Mutex<[bool; 6]> = Mutex::new([false; 6]);
static FETCHING: Mutex<[bool; 6]> = Mutex::new([false; 6]);

/// The on-demand datasets asked for since the last call, now marked as being fetched: the
/// browser app fetches each and hands it over with [`provide`] or [`fail`].
pub fn take_wanted() -> Vec<Bundle> {
    let (Ok(mut wanted), Ok(mut fetching)) = (WANTED.lock(), FETCHING.lock()) else { return Vec::new() };
    let mut out = Vec::new();
    for b in Bundle::ALL {
        let i = b.index();
        if wanted.get(i).copied().unwrap_or(false) {
            if let Some(w) = wanted.get_mut(i) {
                *w = false;
            }
            if let Some(f) = fetching.get_mut(i) {
                *f = true;
            }
            out.push(b);
        }
    }
    out
}

fn done_fetching(b: Bundle) {
    if let Ok(mut f) = FETCHING.lock()
        && let Some(slot) = f.get_mut(b.index())
    {
        *slot = false;
    }
}

/// Hands over a dataset's bytes once fetched. The first one given stays.
pub fn provide(b: Bundle, bytes: Vec<u8>) {
    if let Some(slot) = READY.get(b.index()) {
        let _ = slot.set(bytes);
    }
    done_fetching(b);
}

/// Says a dataset couldn't be fetched, and why.
pub fn fail(b: Bundle, why: impl Into<String>) {
    if let Ok(mut f) = FAILED.lock()
        && let Some(slot) = f.get_mut(b.index())
    {
        *slot = Some(why.into());
    }
    done_fetching(b);
}

/// Why the dataset couldn't be fetched, if so: told once, so asking again tries again.
pub fn failure(b: Bundle) -> Option<String> {
    FAILED.lock().ok().and_then(|mut f| f.get_mut(b.index()).and_then(Option::take))
}

/// The dataset's bytes, once they have come.
pub fn get(b: Bundle) -> Option<&'static [u8]> {
    READY.get(b.index()).and_then(OnceLock::get).map(Vec::as_slice)
}

/// Why the dataset can't be used yet: still on its way, or not fetched and why. `None` once it
/// has come.
pub fn not_ready(b: Bundle) -> Option<String> {
    if get(b).is_some() {
        return None;
    }
    if b.on_demand() {
        // Asked for: fetched now (again, after a failure), unless already on its way.
        let fetching = FETCHING.lock().ok().and_then(|f| f.get(b.index()).copied()).unwrap_or(false);
        if !fetching {
            let failed = FAILED.lock().ok().and_then(|mut f| f.get_mut(b.index()).and_then(Option::take));
            if let Ok(mut w) = WANTED.lock()
                && let Some(slot) = w.get_mut(b.index())
            {
                *slot = true;
            }
            return Some(match failed {
                Some(why) => format!("{} couldn't be downloaded ({why}): downloading it again, try again in a moment", b.title()),
                None => format!("{} is downloading: try again in a moment", b.title()),
            });
        }
        return Some(format!("{} is still downloading: try again in a moment", b.title()));
    }
    let failed = FAILED.lock().ok().and_then(|f| f.get(b.index()).cloned().flatten());
    Some(match failed {
        Some(why) => format!("{} couldn't be downloaded ({why}): reload the page to try again", b.title()),
        None => format!("{} is still downloading: try again in a moment", b.title()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_is_pending_then_failed_then_ready() {
        let b = Bundle::WorldCountries;
        assert!(not_ready(b).is_some_and(|m| m.contains("still downloading")));
        fail(b, "404");
        assert!(not_ready(b).is_some_and(|m| m.contains("couldn't be downloaded (404)")));
        provide(b, vec![1, 2, 3]);
        assert_eq!(get(b), Some(&[1u8, 2, 3][..]));
        assert_eq!(not_ready(b), None);
        assert_eq!(Bundle::ALL.iter().map(|b| b.file()).collect::<std::collections::BTreeSet<_>>().len(), Bundle::ALL.len());
    }

    #[test]
    fn an_on_demand_bundle_is_fetched_when_asked_for() {
        let b = Bundle::CambodiaVillages;
        assert!(take_wanted().is_empty());
        assert!(not_ready(b).is_some_and(|m| m.contains("is downloading")));
        assert_eq!(take_wanted(), vec![b]);
        // Asked again while on its way: not fetched twice.
        assert!(not_ready(b).is_some_and(|m| m.contains("still downloading")));
        assert!(take_wanted().is_empty());
        fail(b, "offline");
        assert!(not_ready(b).is_some_and(|m| m.contains("couldn't be downloaded (offline)")));
        assert_eq!(take_wanted(), vec![b]);
        provide(b, vec![9]);
        assert_eq!(not_ready(b), None);
    }
}
