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
}

impl Bundle {
    pub const ALL: [Bundle; 3] = [Bundle::CambodiaGeology, Bundle::CambodiaCommunes, Bundle::WorldCountries];

    /// Its file, in the app's `data/` folder.
    pub fn file(self) -> &'static str {
        match self {
            Bundle::CambodiaGeology => "cambodia_geology_2006.geojson.zz",
            Bundle::CambodiaCommunes => "cambodia_adm3.geojson.zz",
            Bundle::WorldCountries => "ne_10m_admin_0_countries.geojson.zz",
        }
    }

    /// What it is, for a message.
    pub fn title(self) -> &'static str {
        match self {
            Bundle::CambodiaGeology => "the built-in geology of Cambodia",
            Bundle::CambodiaCommunes => "the built-in communes of Cambodia",
            Bundle::WorldCountries => "the detailed world outline",
        }
    }

    fn index(self) -> usize {
        match self {
            Bundle::CambodiaGeology => 0,
            Bundle::CambodiaCommunes => 1,
            Bundle::WorldCountries => 2,
        }
    }
}

static READY: [OnceLock<Vec<u8>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
static FAILED: Mutex<[Option<String>; 3]> = Mutex::new([None, None, None]);

/// Hands over a dataset's bytes once fetched. The first one given stays.
pub fn provide(b: Bundle, bytes: Vec<u8>) {
    if let Some(slot) = READY.get(b.index()) {
        let _ = slot.set(bytes);
    }
}

/// Says a dataset couldn't be fetched, and why.
pub fn fail(b: Bundle, why: impl Into<String>) {
    if let Ok(mut f) = FAILED.lock()
        && let Some(slot) = f.get_mut(b.index())
    {
        *slot = Some(why.into());
    }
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
        assert_eq!(Bundle::ALL.iter().map(|b| b.file()).collect::<std::collections::BTreeSet<_>>().len(), 3);
    }
}
