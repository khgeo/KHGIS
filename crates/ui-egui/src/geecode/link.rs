//! Links that carry a script: `https://khgeo.github.io/KHGIS/#gee=…` holds the script itself
//! (packed, nothing kept on a server) with its name and the map's place, and opens in the Earth
//! Engine Code pane for anyone. A link of Google's own Code Editor is read by Google's page alone,
//! for the account signed in there: the "Send to KHGIS" button (`gee-button.html`) brings its
//! script over as a link of this kind.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use egui::Ui;
use serde_json::{Value, json};

use super::{EXAMPLES, LONGEST, ONLINE, State, keep_script, load, open, store, view};
use crate::{RightPane, RustGisApp};

const MARK: &str = "#gee=";
/// How to put "Send to KHGIS" in the browser's bookmarks.
const BUTTON: &str = "https://khgeo.github.io/KHGIS/gee-button.html";
/// Past this many characters some chat and mail apps cut a link short.
const LONG_LINK: usize = 8_000;

/// A script out of a link.
#[derive(Debug, PartialEq)]
pub(super) struct Linked {
    pub name: String,
    pub code: String,
    /// Longitude, latitude and the Code Editor's zoom.
    pub place: Option<[f64; 3]>,
}

fn pack(name: &str, code: &str, view: &Value) -> String {
    let mut v = json!({"c": code});
    if !name.trim().is_empty() {
        v["n"] = json!(name.trim());
    }
    if let (Some(lon), Some(lat), Some(z)) = (view["center"][0].as_f64(), view["center"][1].as_f64(), view["zoom"].as_f64()) {
        v["v"] = json!([(lon * 1e5).round() / 1e5, (lat * 1e5).round() / 1e5, z]);
    }
    format!("{ONLINE}{MARK}{}", URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(v.to_string().as_bytes(), 9)))
}

/// The script a link carries: `None` when `text` is no such link.
pub(super) fn unpack(text: &str) -> Option<Result<Linked, String>> {
    let packed = &text[text.find(MARK)? + MARK.len()..];
    let end = packed.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(packed.len());
    let read = || {
        let bytes = URL_SAFE_NO_PAD.decode(&packed[..end]).ok()?;
        // Escaped in the JSON, a script can be longer than it is.
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, LONGEST * 6 + 1000).ok()?;
        let v: Value = serde_json::from_slice(&raw).ok()?;
        let n: Vec<f64> = v["v"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let place = match n[..] {
            [lon, lat, z] if lon.abs() <= 180.0 && lat.abs() <= 85.0 => Some([lon, lat, z.clamp(0.0, 24.0)]),
            _ => None,
        };
        let name = v["n"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(100).collect();
        Some(Linked { name, code: v["c"].as_str().filter(|c| c.len() <= LONGEST)?.to_string(), place })
    };
    Some(read().ok_or_else(|| tl!("This link was cut short: copy the whole link again.").to_string()))
}

/// Whether `text` is one link of Google's Code Editor and nothing else.
pub(super) fn google(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("https://code.earthengine.google.") && !t.contains(char::is_whitespace)
}

/// The script now open, put with My Scripts unless it is there or is an example, before a link's
/// takes its place.
fn keep_apart(st: &mut State) {
    let code = st.code.clone();
    if code.trim().is_empty() || google(&code) || EXAMPLES.iter().any(|e| e.1 == code) || st.scripts.iter().any(|s| s.1 == code) {
        return;
    }
    let base = if st.name.trim().is_empty() { tl!("Draft").to_string() } else { st.name.trim().to_string() };
    let free = |n: &str| !st.scripts.iter().any(|s| s.0 == n);
    let name = if free(&base) { base } else { (2..).map(|k| format!("{base} ({k})")).find(|n| free(n)).unwrap_or(base) };
    keep_script(st, &name, code);
}

/// Opens the script of a link, to be read before it is run; a Code Editor link opens on Google's
/// page.
pub(crate) fn open_link(app: &mut RustGisApp, text: &str) -> Result<(), String> {
    load(app);
    let text = text.trim();
    if let Some(l) = unpack(text) {
        let l = l?;
        super::stop(app);
        let st = &mut app.ui.gee_code;
        if st.code != l.code {
            keep_apart(st);
            open(st, &l.name, &l.code);
        }
        store(app);
        app.ui.open_right(RightPane::GeeCode);
        if let Some([lon, lat, z]) = l.place {
            let scale = 156_543.034 * lat.to_radians().cos() / z.exp2() * 96.0 / 0.0254;
            app.run("map.goToXY", json!({"lon": lon, "lat": lat, "scale": scale}))?;
        }
        app.session.notify(tl!("The script is open. Read it, then press Run.").to_string(), false);
        return Ok(());
    }
    if google(text) {
        app.ui.open_url = Some(text.to_string());
        app.session.notify(
            tl!("Only Google's page can read this link. There, press Send to KHGIS in your bookmarks bar, or copy the code and paste it here.")
                .to_string(),
            false,
        );
        return Ok(());
    }
    Err(tl!("Paste a KHGIS script link or a link of Google's Code Editor.").into())
}

/// The link of the script now open, copied.
pub(crate) fn copy_link(app: &mut RustGisApp) -> Result<String, String> {
    load(app);
    if app.ui.gee_code.code.trim().is_empty() {
        return Err(tl!("Write a script first.").into());
    }
    if app.ui.gee_code.code.len() > LONGEST {
        return Err(tl!("This script is too long for a link: download it as a .js file.").into());
    }
    let v = view(app);
    let link = pack(&app.ui.gee_code.name, &app.ui.gee_code.code, &v);
    app.ui.copy_out = Some(link.clone());
    let said = if link.len() > LONG_LINK {
        tl!("Link copied. It is long, so some chat apps may cut it: send it by mail or in a file.")
    } else {
        tl!("Link copied. Anyone who opens it gets this script in KHGIS.")
    };
    app.session.notify(said.to_string(), false);
    Ok(link)
}

pub(super) fn menu(app: &mut RustGisApp, ui: &mut Ui) {
    ui.menu_button(tl!("Link"), |ui| {
        ui.set_min_width(230.0);
        if ui.button(tl!("Get link")).on_hover_text(tl!("A link that opens this script in KHGIS, in any browser")).clicked() {
            if let Err(e) = copy_link(app) {
                app.session.notify(e, true);
            }
            ui.close();
        }
        ui.horizontal(|ui| {
            let st = &mut app.ui.gee_code;
            let r = ui.add(egui::TextEdit::singleline(&mut st.link).hint_text(tl!("Paste a KHGIS or GEE link")).desired_width(165.0));
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let some = !st.link.trim().is_empty();
            if (ui.add_enabled(some, egui::Button::new(tl!("Open"))).clicked() || entered) && some {
                let link = std::mem::take(&mut st.link);
                if let Err(e) = open_link(app, &link) {
                    app.session.notify(e, true);
                }
                ui.close();
            }
        });
        if ui.button(tl!("Send to KHGIS button…")).on_hover_text(tl!("Brings a script from Google's Code Editor in one click")).clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(BUTTON));
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_carries_its_script() {
        let code = "// ភ្នំពេញ\nvar a = ee.Geometry.Point([104.9, 11.5]);\nprint('a \"b\" \\ c', a);\n".repeat(40);
        let link = pack("Rice 2025", &code, &json!({"center": [104.912345678, 11.5], "zoom": 9.0}));
        assert!(link.len() < 500, "packed: {}", link.len());
        let read = unpack(&format!("see {link}, thanks")).unwrap().unwrap();
        assert_eq!(read, Linked { name: "Rice 2025".into(), code, place: Some([104.91235, 11.5, 9.0]) });
        assert!(unpack(&link[..link.len() - 9]).unwrap().is_err(), "a link cut short says so");
        assert!(unpack("https://khgeo.github.io/KHGIS/#5/12/105").is_none());
    }

    /// What the Send to KHGIS button makes in the browser (zlib's own raw deflate) is read.
    #[test]
    fn the_browsers_link_is_read() {
        let l = unpack("#gee=q1ZKVrJSKijKzCvRUM9IzcnJV9e0VqoFAA").unwrap().unwrap();
        assert_eq!((l.code.as_str(), l.place), ("print('hello');", None));
    }

    /// A link opens without running and loses nothing: the script that was open is in My Scripts.
    #[test]
    fn opening_a_link_keeps_the_script_before() {
        let mut app = RustGisApp::new(rustgis_engine::Session::new(rustgis_engine::Project::default()));
        app.ui.gee_code.loaded = true;
        let link = pack("", "print(1);", &json!({"center": [104.9, 11.5], "zoom": 10.0}));
        for own in ["print('mine');", "print('mine too');"] {
            open(&mut app.ui.gee_code, "", own);
            open_link(&mut app, &link).unwrap();
        }
        let st = &app.ui.gee_code;
        assert_eq!((st.code.as_str(), st.running), ("print(1);", false));
        assert_eq!(st.scripts.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["print('mine');", "print('mine too');"]);
        assert_eq!(view(&mut app)["zoom"], json!(10.0));

        let again = copy_link(&mut app).unwrap();
        assert_eq!(app.ui.copy_out.as_deref(), Some(again.as_str()));
        assert_eq!(unpack(&again).unwrap().unwrap().code, "print(1);");

        let gee = "https://code.earthengine.google.co.in/421ce8ce2c603c606f22aeeeb38c19b4";
        open_link(&mut app, gee).unwrap();
        assert_eq!((app.ui.open_url.as_deref(), app.ui.gee_code.code.as_str()), (Some(gee), "print(1);"));
        assert!(open_link(&mut app, "https://example.com").is_err());
    }
}
