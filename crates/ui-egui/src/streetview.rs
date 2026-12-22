//! Home › Add › Web Data › Street View: a place seen from the street, in Google Street View or
//! Mapillary (each in the browser, on its own site), and where Mapillary has pictures as a layer.
//!
//! Google's pictures are only linked to: its terms don't let them share a screen with another map.

use egui::{RichText, Ui};
use rustgis_engine::cmd::streetview::{self, FIRST_YEAR, KEY_NAME, ORIGIN};
use rustgis_engine::geom::Coord;
use serde_json::json;

use crate::RustGisApp;
use crate::mapmenu::wrap_lon;

/// Where the token is kept in this browser, when asked to.
const PREF: &str = "mapillary_token";

/// The pane's choices.
#[derive(Default)]
pub struct State {
    /// The token being typed.
    token: String,
    remember: bool,
    panoramas: bool,
    since: Option<i64>,
    /// The project (`Session::opened`) a kept token was last looked for.
    looked: Option<u64>,
}

/// Google Street View at the place (Maps URLs: no key, opened on Google's own site).
pub(crate) fn google_url(c: Coord) -> String {
    format!("https://www.google.com/maps/@?api=1&map_action=pano&viewpoint={:.6},{:.6}", c.y.clamp(-90.0, 90.0), wrap_lon(c.x))
}

/// Mapillary's own site at the place.
pub(crate) fn mapillary_url(c: Coord) -> String {
    format!("https://www.mapillary.com/app/?lat={:.6}&lng={:.6}&z=17", c.y.clamp(-90.0, 90.0), wrap_lon(c.x))
}

/// Logs in to Mapillary with `token`: the saved connection, or a new one.
fn log_in(app: &mut RustGisApp, token: &str, remember: bool) -> Result<(), String> {
    let id = match streetview::connection(&app.session) {
        Some((id, _)) => id,
        None => {
            let new = json!({"kind": "service", "address": ORIGIN, "name": "Mapillary", "auth": "query", "keyName": KEY_NAME});
            let made = app.run("connection.new", new)?;
            made["id"].as_str().ok_or("the connection has no id")?.to_string()
        }
    };
    app.run("connection.login", json!({"id": id, "apiKey": token, "remember": remember})).map(|_| ())
}

/// Once for each project opened: a layer of Mapillary's in it is logged in with the token kept in
/// this browser (the desktop's is in the computer's credential store, read with the connection).
pub(crate) fn poll(app: &mut RustGisApp) {
    let opened = app.session.opened;
    if app.ui.street_view.looked == Some(opened) {
        return;
    }
    let wanted = app.session.project.maps.iter().flat_map(|m| &m.tiles).any(|t| t.url.contains(ORIGIN));
    if !wanted {
        return;
    }
    app.ui.street_view.looked = Some(opened);
    use_kept(app);
}

/// Logs in with the token kept in this browser, if there is one.
fn use_kept(app: &mut RustGisApp) {
    if app.embedded || streetview::connection(&app.session).is_some_and(|(_, on)| on) {
        return;
    }
    let kept = app.services.load_pref.as_ref().and_then(|load| load(PREF)).filter(|t| !t.trim().is_empty());
    if let Some(token) = kept {
        if let Err(e) = log_in(app, token.trim(), false) {
            app.session.notify(e, true);
        }
        app.map.invalidate();
    }
}

/// The pane.
pub fn pane(app: &mut RustGisApp, ui: &mut Ui) {
    ui.label(RichText::new(tl!("See the middle of the map from the street")).strong());
    let c = app.session.map().center_lonlat();
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Google Street View")).clicked() {
            app.ui.open_url = Some(google_url(c));
        }
        if ui.button("Mapillary").clicked() {
            app.ui.open_url = Some(mapillary_url(c));
        }
    });
    ui.label(RichText::new(tl!("For another place, right-click it on the map.")).small().weak());
    ui.separator();
    ui.label(RichText::new(tl!("Where there are pictures (Mapillary)")).strong());
    if app.ui.street_view.looked.is_none() {
        // The pane opened first: the token kept is used, so it isn't asked for again.
        app.ui.street_view.looked = Some(app.session.opened);
        use_kept(app);
    }
    if streetview::connection(&app.session).is_some_and(|(_, on)| on) {
        coverage(app, ui);
    } else {
        token(app, ui);
    }
    crate::webdataui::said(app, ui);
}

/// The coverage layer's choices, and Add.
fn coverage(app: &mut RustGisApp, ui: &mut Ui) {
    let st = &mut app.ui.street_view;
    ui.checkbox(&mut st.panoramas, tl!("Only 360° pictures"));
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Taken since"));
        let shown = st.since.map_or_else(|| tl!("Any year").to_string(), |y| y.to_string());
        egui::ComboBox::from_id_salt("street_view_since")
            .selected_text(shown)
            .width(90.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut st.since, None, tl!("Any year"));
                for y in (FIRST_YEAR..=this_year()).rev() {
                    ui.selectable_value(&mut st.since, Some(y), y.to_string());
                }
            })
            .response
            .labelled_by(label.id);
    });
    let p = json!({"panoramas": st.panoramas, "since": st.since});
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Show on the Map")).clicked() {
            let r = app.run("streetView.addCoverage", p).map(|v| v["name"].as_str().unwrap_or(streetview::NAME).to_string());
            crate::webdataui::done(app, r);
        }
        if ui.small_button(tl!("Forget Token")).clicked() {
            forget(app);
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (c, label) in [((5, 168, 82), tl!("Pictures")), ((30, 136, 229), tl!("360° pictures"))] {
            let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 4.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgb(c.0, c.1, c.2));
            ui.label(RichText::new(label).small());
        }
    });
}

/// Asks for the access token.
fn token(app: &mut RustGisApp, ui: &mut Ui) {
    let label = ui.label(tl!("Mapillary access token"));
    let wide = ui.available_width();
    ui.add(egui::TextEdit::singleline(&mut app.ui.street_view.token).password(true).hint_text("MLY|…").desired_width(wide))
        .labelled_by(label.id);
    let web = cfg!(target_arch = "wasm32");
    let (text, tip) = if web {
        (tl!("Remember in this browser"), tl!("Kept as plain text in this browser: leave it off on a shared computer"))
    } else {
        (tl!("Remember on this computer"), tl!("Kept in the computer's credential store"))
    };
    ui.checkbox(&mut app.ui.street_view.remember, text).on_hover_text(tip);
    ui.horizontal_wrapped(|ui| {
        let typed = app.ui.street_view.token.trim().to_string();
        if ui.add_enabled(!typed.is_empty(), egui::Button::new(tl!("Connect"))).clicked() {
            let remember = app.ui.street_view.remember;
            match log_in(app, &typed, remember && !web) {
                Ok(()) => {
                    if web && remember {
                        app.save_pref(PREF, &typed);
                    }
                    app.ui.street_view.token.clear();
                    app.map.invalidate();
                }
                Err(e) => crate::webdataui::done(app, Err(e)),
            }
        }
        if ui.link(tl!("Get a free token")).clicked() {
            app.ui.open_url = Some("https://www.mapillary.com/dashboard/developers".into());
        }
    });
}

/// Ends the login and deletes the token kept, here or in the computer's credential store.
fn forget(app: &mut RustGisApp) {
    app.save_pref(PREF, "");
    let Some((id, _)) = streetview::connection(&app.session) else { return };
    let remembered = app.session.connections.find(&id).is_some_and(|c| c.remembered);
    let mut r = Ok(json!(null));
    if remembered {
        r = app.run("connection.forgetLogin", json!({"id": id}));
    }
    if let Err(e) = r.and_then(|_| app.run("connection.logout", json!({"id": id}))) {
        crate::webdataui::done(app, Err(e));
    }
}

/// The year now (UTC), near enough for a list of years.
fn this_year() -> i64 {
    let now = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    1970 + i64::try_from(now / 31_556_952).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_opens_on_each_site() {
        let c = Coord::new(104.9282 + 360.0, 11.5564);
        assert_eq!(google_url(c), "https://www.google.com/maps/@?api=1&map_action=pano&viewpoint=11.556400,104.928200");
        assert_eq!(mapillary_url(c), "https://www.mapillary.com/app/?lat=11.556400&lng=104.928200&z=17");
        assert!((2026..2100).contains(&this_year()));
    }

    /// A project with the coverage in it, opened again, is logged in with the token this browser
    /// keeps; without one it is left alone.
    #[test]
    fn a_kept_token_logs_a_reopened_project_in() {
        let mut app = RustGisApp::with_sample();
        app.session.database_logins.set_store(None);
        log_in(&mut app, "MLY|1|kept", false).unwrap();
        app.run("streetView.addCoverage", json!({})).unwrap();
        forget(&mut app);
        assert!(!streetview::connection(&app.session).unwrap().1);
        let url = |app: &RustGisApp| app.session.map().tiles.iter().find(|t| t.name == streetview::NAME).unwrap().url.clone();
        let before = url(&app);
        assert!(before.contains(ORIGIN) && !before.contains("kept"), "{before}");
        poll(&mut app);
        assert!(!streetview::connection(&app.session).unwrap().1, "no token kept");
        app.services.load_pref = Some(Box::new(|k| (k == PREF).then(|| "MLY|1|kept".to_string())));
        app.ui.street_view.looked = None;
        poll(&mut app);
        assert!(streetview::connection(&app.session).unwrap().1);
        assert_ne!(url(&app), before, "its tiles are read with the new login");
    }
}
