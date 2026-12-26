//! Street-level pictures: where Mapillary has them, as a tile layer over the map.
//!
//! The coverage is Mapillary's vector tiles, read with the user's own access token. The token is a
//! saved web-service connection's login, so it is in no project, address or log.

use serde_json::{Value, json};

use super::ps;
use crate::connections::{Connection, login_origin};
use crate::{CmdResult, CommandSpec as C, Session};

/// Where Mapillary's tiles are, which is the connection's address.
pub const ORIGIN: &str = "https://tiles.mapillary.com";
/// The query parameter its access token goes in.
pub const KEY_NAME: &str = "access_token";
/// The coverage layer's name: adding it again takes the last one's place.
pub const NAME: &str = "Street-level pictures (Mapillary)";
/// The first year asked for: Mapillary began in 2013.
pub const FIRST_YEAR: i64 = 2013;

pub fn commands() -> Vec<C> {
    vec![
        C::new("streetView.addCoverage", "Add Street-Level Picture Coverage", "Home › Add › Web Data", add_coverage).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Network)).params(
            r#"{"panoramas"?: bool (only 360° pictures), "since"?: a year from 2013 (only pictures taken since it began), "connection"?: "the id of the saved connection to Mapillary, logged in (default: the one there is)"} → the roads and places Mapillary has pictures of, green, and blue where they are 360°. It needs a connection holding a Mapillary access token: connection.new with kind service, address https://tiles.mapillary.com, auth query and keyName access_token, then connection.login"#,
        ),
    ]
}

/// Whether `c` is a connection to Mapillary's tiles with a token.
fn is_mapillary(c: &Connection) -> bool {
    c.auth == "query" && c.key_name == KEY_NAME && login_origin(c).as_deref() == Some(ORIGIN)
}

/// The saved connection to Mapillary, a logged-in one first, and whether it is logged in.
pub fn connection(s: &Session) -> Option<(String, bool)> {
    let all = || s.connections.connections.iter().filter(|c| is_mapillary(c));
    let ready = all().find(|c| crate::service_logins::logged_in(s, c));
    ready.map(|c| (c.id.clone(), true)).or_else(|| all().next().map(|c| (c.id.clone(), false)))
}

/// The style layers: dots zoomed out (`overview`), then the ways the pictures were taken along
/// (`sequence`), then each picture (`image`).
fn style(panoramas: bool, since: Option<i64>) -> Value {
    let mut tests = vec![json!("all")];
    if panoramas {
        tests.push(json!(["==", ["to-boolean", ["get", "is_pano"]], true]));
    }
    if let Some(year) = since {
        // Milliseconds since 1970 at the year's start: its days, a leap day every fourth year.
        let days = (year - 1970) * 365 + (year - 1969) / 4;
        tests.push(json!([">=", ["to-number", ["get", "captured_at"], 0], days * 86_400_000]));
    }
    let color = json!(["case", ["to-boolean", ["get", "is_pano"]], "#1E88E5", "#05A852"]);
    let mut layers = vec![
        json!({"id": "mapillary-overview", "type": "circle", "source-layer": "overview", "maxzoom": 6,
            "paint": {"circle-color": color, "circle-radius": 2.5, "circle-opacity": 0.75}}),
        json!({"id": "mapillary-sequence", "type": "line", "source-layer": "sequence", "minzoom": 6,
            "paint": {"line-color": color, "line-width": 2, "line-opacity": 0.85}}),
        json!({"id": "mapillary-image", "type": "circle", "source-layer": "image", "minzoom": 14,
            "paint": {"circle-color": color, "circle-radius": 3.5, "circle-stroke-color": "#FFFFFF", "circle-stroke-width": 1}}),
    ];
    if tests.len() > 1 {
        for l in &mut layers {
            l["filter"] = json!(tests);
        }
    }
    Value::Array(layers)
}

fn add_coverage(s: &mut Session, p: &Value) -> CmdResult {
    let since = match p.get("since").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(
            v.as_i64()
                .or_else(|| v.as_str().and_then(|t| t.trim().parse().ok()))
                .filter(|y| (FIRST_YEAR..2100).contains(y))
                .ok_or_else(|| format!("since is a year from {FIRST_YEAR}"))?,
        ),
    };
    let panoramas = p.get("panoramas").and_then(Value::as_bool).unwrap_or(false);
    let id = match ps(p, "connection").map(str::trim).filter(|c| !c.is_empty()) {
        Some(id) => {
            let c = s.connections.find(id).ok_or_else(|| format!("no connection '{id}'"))?;
            if !is_mapillary(c) {
                return Err(format!("'{}' isn't a connection to {ORIGIN} with its {KEY_NAME} in the query", c.name));
            }
            c.id.clone()
        }
        None => match connection(s) {
            Some((id, true)) => id,
            Some((_, false)) => return Err("log in to the Mapillary connection with your access token first".into()),
            None => return Err("give your Mapillary access token first: Home › Add › Web Data › Street View".into()),
        },
    };
    // As the command, which records the connection the layer is read with.
    s.run_part(
        "map.addTiles",
        &json!({"url": format!("{ORIGIN}/maps/vtp/mly1_public/2/{{z}}/{{x}}/{{y}}"), "kind": "vector", "name": NAME, "overlay": true,
            "maxZoom": 14, "attribution": "Mapillary (CC BY-SA 4.0)", "styleLayers": style(panoramas, since), "connection": id}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn coverage_needs_a_token_and_keeps_it_out_of_the_project() {
        let mut s = Session::new(Project::default());
        s.database_logins.set_store(None);
        assert!(s.run("streetView.addCoverage", &json!({})).unwrap_err().contains("token"));
        let new = json!({"kind": "service", "address": ORIGIN, "name": "Mapillary", "auth": "query", "keyName": KEY_NAME});
        let id = s.run("connection.new", &new).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(connection(&s), Some((id.clone(), false)));
        assert!(s.run("streetView.addCoverage", &json!({})).is_err(), "not logged in");
        s.run("connection.login", &json!({"id": id, "apiKey": "MLY|123|secret"})).unwrap();
        assert_eq!(connection(&s), Some((id.clone(), true)));
        s.run("streetView.addCoverage", &json!({})).unwrap();
        s.run("streetView.addCoverage", &json!({"panoramas": true, "since": 2022})).unwrap();
        let of = |s: &Session| s.map().tiles.iter().filter(|t| t.name == NAME).count();
        assert_eq!(of(&s), 1, "the last one's place is taken");
        assert_eq!(s.map().tiles.iter().find(|t| t.name == NAME).map(|t| t.connection.clone()), Some(id));
        let path = std::env::temp_dir().join(format!("khgis-street-view-{}.kgis", std::process::id()));
        s.run("project.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
        let saved = crate::project::file_text(std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(saved.contains("tiles.mapillary.com") && !saved.contains("secret"), "no token in the project");
        for bad in [json!({"since": 1999}), json!({"since": "soon"}), json!({"connection": "nope"})] {
            assert!(s.run("streetView.addCoverage", &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_year_starts_at_its_first_moment() {
        let ms = |y| style(false, Some(y))[0]["filter"][1][2].as_i64();
        assert_eq!(ms(2022), Some(1_640_995_200_000));
        assert_eq!(ms(2025), Some(1_735_689_600_000));
        assert!(style(false, None)[0].get("filter").is_none());
    }
}
