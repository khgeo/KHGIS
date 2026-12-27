//! Export Features with what to write picked: which features, which fields, what shape, how a CSV
//! is written.

use rustgis_engine::{Project, Session};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::new(Project::new("picks"));
    let square = |x: f64, name: &str, kind: &str, pop: i64| {
        let ring = [[x, 11.0], [x + 0.1, 11.0], [x + 0.1, 11.1], [x, 11.1], [x, 11.0]];
        json!({"type": "Feature", "properties": {"kind": kind, "place": name, "pop": pop}, "geometry": {"type": "Polygon", "coordinates": [ring]}})
    };
    let v = json!({"type": "FeatureCollection", "features": [
        square(104.0, "ភ្នំពេញ", "city", 20), square(105.0, "Takeo; west", "town", 5), square(106.0, "Kratie", "town", 9)]});
    s.run("layer.addDataText", &json!({"fileName": "a.geojson", "text": v.to_string(), "name": "Places"})).unwrap();
    s
}

fn export(s: &mut Session, file: &str, more: &Value) -> Result<String, String> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("khgis_pick_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    let mut p = json!({"layer": "Places", "path": path.to_str().unwrap()});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let wrote = s.run("share.exportLayer", &p);
    let text = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned());
    std::fs::remove_dir_all(&dir).unwrap();
    wrote.map(|_| text.unwrap())
}

#[test]
fn only_the_features_picked_are_written() {
    let mut s = session();
    let names = |text: &str| ["ភ្នំពេញ", "Takeo", "Kratie"].map(|n| text.contains(n));
    assert_eq!(names(&export(&mut s, "a.geojson", &json!({"filter": "pop > 6"})).unwrap()), [true, false, true]);
    // A figure of the whole layer: above its mean, 11.3.
    assert_eq!(names(&export(&mut s, "a.geojson", &json!({"filter": "pop > mean(pop)"})).unwrap()), [true, false, false]);
    assert_eq!(names(&export(&mut s, "a.geojson", &json!({"extent": [104.9, 10.0, 105.5, 12.0]})).unwrap()), [false, true, false]);
    assert!(export(&mut s, "a.geojson", &json!({"selected": true})).unwrap_err().contains("nothing is selected"));
    s.run("select.rows", &json!({"layer": "Places", "rows": [1, 2]})).unwrap();
    assert_eq!(names(&export(&mut s, "a.geojson", &json!({"selected": true})).unwrap()), [false, true, true]);
    assert_eq!(names(&export(&mut s, "a.geojson", &json!({"selected": true, "filter": "pop > 6"})).unwrap()), [false, false, true]);
    // The layer's own filter holds too.
    s.run("layer.definitionQuery", &json!({"layer": "Places", "where": "kind = 'town'"})).unwrap();
    assert_eq!(names(&export(&mut s, "a.geojson", &json!({"filter": "pop > 6"})).unwrap()), [false, false, true]);
    assert!(export(&mut s, "a.geojson", &json!({"filter": "pop > 100"})).unwrap_err().contains("nothing to export"));
    assert!(export(&mut s, "a.geojson", &json!({"filter": "nofield > 1"})).unwrap_err().contains("filter"));
}

#[test]
fn a_csv_takes_the_fields_shape_and_separator_asked_for() {
    let mut s = session();
    let p = json!({"fields": ["place", "pop"], "geometry": "none", "separator": "semicolon", "forExcel": true});
    let text = export(&mut s, "a.csv", &p).unwrap().replace('\r', "");
    assert_eq!(text, "\u{feff}place;pop\nភ្នំពេញ;20\n\"Takeo; west\";5\nKratie;9\n");
    let text = export(&mut s, "a.csv", &json!({"fields": ["place"], "geometry": "wkt"})).unwrap();
    assert!(text.starts_with("place,WKT") && text.contains("POLYGON"), "{text}");
    let text = export(&mut s, "a.csv", &json!({"fields": ["pop"], "geometry": "points"})).unwrap();
    assert!(text.starts_with("longitude,latitude,pop") && text.contains("105.05"), "{text}");
    assert!(export(&mut s, "a.csv", &json!({"fields": ["none"]})).unwrap_err().contains("no field named"));
    assert!(export(&mut s, "a.geojson", &json!({"forExcel": true})).unwrap_err().contains(".csv"));
}

#[test]
fn fields_go_under_their_aliases_and_a_kml_is_named_by_the_field_asked_for() {
    let mut s = session();
    let kml = export(&mut s, "a.kml", &json!({"nameField": "place"})).unwrap();
    assert!(kml.contains("<name>Kratie</name>"), "{kml}");
    let id = s.map().layer_by_name("Places").unwrap().id;
    let l = s.map_mut().layer_mut(id).unwrap();
    let pop = l.dataset.field_index("pop").unwrap();
    l.dataset.fields[pop].alias = Some("People".into());
    let text = export(&mut s, "a.csv", &json!({"fields": ["pop"], "aliases": true, "geometry": "none"})).unwrap();
    assert!(text.starts_with("People"), "{text}");
    // The selected features go in a drawing alone.
    s.run("select.rows", &json!({"layer": "Places", "rows": [0]})).unwrap();
    let whole = export(&mut s, "a.dxf", &json!({})).unwrap();
    let one = export(&mut s, "a.dxf", &json!({"selected": true})).unwrap();
    assert!(one.len() < whole.len());
}
