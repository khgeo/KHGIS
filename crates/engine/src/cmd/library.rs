//! KHGIS: the land cover model library, as Sarath's Sat2Topo plugin keeps one. Each place an
//! image is classified at gives the library its training pixels (the bands' values and their
//! class); the classifier is then trained on the pixels of every place learnt so far, so the
//! model gets better place by place. Each place gives at most [`PER_PLACE`] pixels a class, and
//! training draws evenly from every place, so a large area can't drown out small ones.
//!
//! On the desktop the library is a file in KHGIS's data folder; in the browser, which has no
//! folder, it lasts until the page is closed (said by `raster.modelLibrary`).

use std::sync::Mutex;

use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec as C, Session};

/// The most training pixels a place gives a class.
pub(crate) const PER_PLACE: usize = 1000;
/// The most pixels a class is trained on, drawn evenly from the places.
const PER_CLASS: usize = 6000;
/// The most places kept: the oldest is let go past it.
const MOST_PLACES: usize = 60;
const VERSION: u64 = 1;

pub fn commands() -> Vec<C> {
    vec![C::new("raster.modelLibrary", "Land Cover Model Library", "Imagery › Image Classification", model_library).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r#"{"action"?: "status" (the default: the places learnt, their pixels and classes)|"forget" (one place, by "place")|"reset" (every place), "place"?: a place's name} → the library: where it is kept, and each place with its image, date learnt, pixels and classes"#,
    )]
}

/// A place the library learnt from.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub(crate) place: String,
    pub(crate) image: String,
    pub(crate) learnt: String,
    pub(crate) classes: Vec<(String, Vec<Vec<f64>>)>,
}

/// The library: how many bands its pixels have, and its places, the oldest first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Library {
    pub(crate) bands: usize,
    pub(crate) places: Vec<Place>,
}

/// The library in the browser (and wherever the computer gives KHGIS no folder).
static IN_MEMORY: Mutex<Option<Value>> = Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
fn file() -> Option<std::path::PathBuf> {
    rustgis_data::dirs::app_data_dir().map(|d| d.join("sat2topo").join("landcover-library.json"))
}

#[cfg(target_arch = "wasm32")]
fn file() -> Option<std::path::PathBuf> {
    None
}

/// Where the library is kept, in words.
pub(crate) fn kept_at() -> String {
    match file() {
        Some(p) => p.display().to_string(),
        None => "in this page only (the browser keeps no file): it is gone when the page closes".into(),
    }
}

fn read_value() -> Result<Option<Value>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = file() {
        return match std::fs::read(&p) {
            Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| format!("the model library ({}) can't be read: {e}", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("the model library ({}) can't be read: {e}", p.display())),
        };
    }
    Ok(IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

fn write_value(v: Value) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = file() {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("the model library's folder can't be made: {e}"))?;
        }
        // Written beside it, then moved over it, so a failed write leaves the old library whole.
        let tmp = p.with_extension("json.part");
        std::fs::write(&tmp, v.to_string()).map_err(|e| format!("the model library can't be saved: {e}"))?;
        return std::fs::rename(&tmp, &p).map_err(|e| format!("the model library can't be saved: {e}"));
    }
    *IN_MEMORY.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
    Ok(())
}

/// The library as kept (empty when there is none yet). A library from a newer KHGIS is refused,
/// never saved over.
pub(crate) fn load() -> Result<Library, String> {
    let Some(v) = read_value()? else { return Ok(Library::default()) };
    let version = v["version"].as_u64().unwrap_or(0);
    if version > VERSION {
        return Err(format!("the model library was saved by a newer KHGIS (version {version}); this one reads version {VERSION}"));
    }
    let bands = v["bands"].as_u64().unwrap_or(0) as usize;
    let places = v["places"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| Place {
            place: p["place"].as_str().unwrap_or("").to_string(),
            image: p["image"].as_str().unwrap_or("").to_string(),
            learnt: p["learnt"].as_str().unwrap_or("").to_string(),
            classes: p["classes"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, px)| {
                    let rows: Vec<Vec<f64>> = px
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|r| r.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<f64>>()))
                        .filter(|r| r.len() == bands)
                        .collect();
                    (k.clone(), rows)
                })
                .collect(),
        })
        .collect();
    Ok(Library { bands, places })
}

pub(crate) fn save(lib: &Library) -> Result<(), String> {
    let places: Vec<Value> = lib
        .places
        .iter()
        .map(|p| {
            let classes: serde_json::Map<String, Value> = p
                .classes
                .iter()
                .map(|(k, px)| {
                    (
                        k.clone(),
                        json!(px.iter().map(|r| r.iter().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<f64>>()).collect::<Vec<_>>()),
                    )
                })
                .collect();
            json!({"place": p.place, "image": p.image, "learnt": p.learnt, "classes": classes})
        })
        .collect();
    write_value(json!({"version": VERSION, "bands": lib.bands, "places": places}))
}

/// Today's date (UTC) as YYYY-MM-DD, from the days since 1970 (the civil calendar's arithmetic).
pub(crate) fn today() -> String {
    let secs = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// At most `most` of `v`, evenly spread.
fn spread(v: &[Vec<f64>], most: usize) -> Vec<Vec<f64>> {
    if v.len() <= most || most == 0 {
        return v.to_vec();
    }
    let step = v.len() as f64 / most as f64;
    (0..most).filter_map(|k| v.get((k as f64 * step) as usize).cloned()).collect()
}

impl Library {
    /// Adds (or, for a place and image learnt before, replaces) a place's training pixels.
    pub(crate) fn learn(&mut self, place: &str, image: &str, learnt: &str, samples: &[(String, Vec<Vec<f64>>)]) -> Result<(), String> {
        let bands = samples.iter().flat_map(|(_, px)| px.first()).map(Vec::len).next().unwrap_or(0);
        if bands == 0 {
            return Err("the image gave the library no training pixels".into());
        }
        if self.bands != 0 && self.bands != bands {
            return Err(format!(
                "the model library learnt from images of {} bands; this one has {bands}: reset the library, or classify without it",
                self.bands
            ));
        }
        self.bands = bands;
        self.places.retain(|p| !(p.place == place && p.image == image));
        self.places.push(Place {
            place: place.to_string(),
            image: image.to_string(),
            learnt: learnt.to_string(),
            classes: samples.iter().map(|(k, px)| (k.clone(), spread(px, PER_PLACE))).collect(),
        });
        while self.places.len() > MOST_PLACES {
            self.places.remove(0);
        }
        Ok(())
    }

    /// Every place's pixels a class, drawn evenly from the places (each class at most
    /// [`PER_CLASS`]), the classes in the order first met.
    pub(crate) fn samples(&self) -> Vec<(String, Vec<Vec<f64>>)> {
        let mut names: Vec<&String> = Vec::new();
        for p in &self.places {
            for (k, _) in &p.classes {
                if !names.contains(&k) {
                    names.push(k);
                }
            }
        }
        names
            .into_iter()
            .map(|k| {
                let having: Vec<&Vec<Vec<f64>>> =
                    self.places.iter().filter_map(|p| p.classes.iter().find(|c| &c.0 == k).map(|c| &c.1)).collect();
                let share = PER_CLASS / having.len().max(1);
                (k.clone(), having.iter().flat_map(|px| spread(px, share)).collect())
            })
            .filter(|(_, px): &(String, Vec<Vec<f64>>)| !px.is_empty())
            .collect()
    }

    pub(crate) fn summary(&self) -> Value {
        json!({
            "keptAt": kept_at(),
            "bands": self.bands,
            "places": self.places.iter().map(|p| json!({
                "place": p.place, "image": p.image, "learnt": p.learnt,
                "pixels": p.classes.iter().map(|c| c.1.len()).sum::<usize>(),
                "classes": p.classes.iter().map(|c| c.0.clone()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// `raster.modelLibrary`: what the library holds; a place forgotten, or every one.
fn model_library(_s: &mut Session, p: &Value) -> CmdResult {
    let mut lib = load()?;
    match p.get("action").and_then(Value::as_str).unwrap_or("status") {
        "status" => {}
        "forget" => {
            let place = p.get("place").and_then(Value::as_str).ok_or("place is required to forget one")?;
            let before = lib.places.len();
            lib.places.retain(|x| x.place != place);
            if lib.places.len() == before {
                return Err(format!("the model library has no place '{place}'"));
            }
            if lib.places.is_empty() {
                lib.bands = 0;
            }
            save(&lib)?;
        }
        "reset" => {
            lib = Library::default();
            save(&lib)?;
        }
        other => return Err(format!("action is status, forget or reset, not '{other}'")),
    }
    Ok(lib.summary())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_learnt_replaced_and_drawn_evenly() {
        let mut lib = Library::default();
        let px = |v: f64, n: usize| vec![vec![v, v]; n];
        lib.learn("Kandal", "a", "2026-12-01", &[("Water".into(), px(0.1, 5000)), ("Trees".into(), px(0.5, 30))]).unwrap();
        lib.learn("Kampot", "b", "2026-12-01", &[("Water".into(), px(0.2, 10))]).unwrap();
        // Kandal gave at most PER_PLACE a class.
        assert_eq!(lib.places[0].classes[0].1.len(), PER_PLACE);
        let s = lib.samples();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].1.len(), PER_PLACE + 10, "both places' water");
        // The same place and image again replaces it.
        lib.learn("Kampot", "b", "2026-12-02", &[("Water".into(), px(0.3, 4))]).unwrap();
        assert_eq!(lib.places.len(), 2);
        assert_eq!(today().len(), 10);
        // Another number of bands is refused.
        assert!(lib.learn("Takeo", "c", "", &[("Water".into(), vec![vec![0.1; 3]])]).is_err());
    }
}
