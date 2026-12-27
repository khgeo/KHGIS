//! CAD work through the commands: the drawing tools on features, and drawings saved and read.

use rustgis_engine::data::Geometry;
use rustgis_engine::geom::{Coord, wgs84_length_m};
use rustgis_engine::{Project, Session};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::new(Project::new("cad"));
    let line = |a: [f64; 2], b: [f64; 2]| json!({"type": "Feature", "properties": {"name": "Road"}, "geometry": {"type": "LineString", "coordinates": [a, b]}});
    let roads = json!({"type": "FeatureCollection", "features": [
        line([104.900, 11.550], [104.902, 11.550]),
        line([104.901, 11.549], [104.901, 11.551]),
        line([104.9035, 11.549], [104.9035, 11.551])]});
    let ring = [[104.9002, 11.5503], [104.9004, 11.5503], [104.9004, 11.5505], [104.9002, 11.5505], [104.9002, 11.5503]];
    let house = json!({"type": "FeatureCollection", "features": [
        {"type": "Feature", "properties": {"name": "House"}, "geometry": {"type": "Polygon", "coordinates": [ring]}}]});
    for (name, v) in [("Roads", roads), ("Houses", house)] {
        s.run("layer.addDataText", &json!({"fileName": "a.geojson", "text": v.to_string(), "name": name})).unwrap();
    }
    s.run("edit.enable", &json!({"on": true})).unwrap();
    s
}

fn pick(s: &mut Session, layer: &str, rows: &[usize]) {
    s.run("select.clear", &Value::Null).ok();
    s.run("select.rows", &json!({"layer": layer, "rows": rows})).unwrap();
}

fn shapes(s: &Session, layer: &str) -> Vec<Geometry> {
    let ds = &s.map().layer_by_name(layer).unwrap().dataset;
    (0..ds.features.len()).filter_map(|r| ds.features.geometry(r).cloned()).collect()
}

fn length(g: &Geometry) -> f64 {
    let Geometry::Line(parts) = g else { return 0.0 };
    parts.iter().map(|p| wgs84_length_m(p)).sum()
}

#[test]
fn lines_are_offset_trimmed_extended_and_joined() {
    let mut s = session();
    pick(&mut s, "Roads", &[0]);
    s.run("edit.offset", &json!({"distance": 10, "towards": [104.901, 11.549]})).unwrap();
    let all = shapes(&s, "Roads");
    assert_eq!(all.len(), 4);
    let south = wgs84_length_m(&[Coord::new(104.9, 11.55), Coord::new(104.9, all[3].extent().center().y)]);
    assert!((south - 10.0).abs() < 0.02, "{south}");
    s.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(shapes(&s, "Roads").len(), 3, "one step to undo");
    // Cut back to the road that crosses it, then carried on to the far one.
    s.run("edit.trim", &json!({"layer": "Roads", "at": [104.9015, 11.55]})).unwrap();
    assert!((length(&shapes(&s, "Roads")[0]) - 109.08).abs() < 0.1);
    s.run("edit.extend", &json!({"layer": "Roads", "at": [104.90099, 11.55]})).unwrap();
    assert!((length(&shapes(&s, "Roads")[0]) - 381.8).abs() < 0.2);
    // Nothing else crosses the far road's south end now but this one.
    assert!(s.run("edit.trim", &json!({"layer": "Roads", "at": [0.0, 0.0]})).is_err());
    pick(&mut s, "Roads", &[0, 2]);
    s.run("edit.fillet", &json!({"radius": 20})).unwrap();
    let left = shapes(&s, "Roads");
    assert_eq!(left.len(), 2, "two lines made one");
    let Geometry::Line(p) = &left[0] else { panic!() };
    assert!(p[0].len() > 10, "an arc at the corner");
}

#[test]
fn shapes_are_mirrored_and_repeated() {
    let mut s = session();
    pick(&mut s, "Houses", &[0]);
    s.run("edit.mirror", &json!({"from": [104.9, 11.55], "to": [104.902, 11.55]})).unwrap();
    let two = shapes(&s, "Houses");
    assert!(two.len() == 2 && (two[1].extent().max_y - 11.5497).abs() < 1e-6);
    pick(&mut s, "Houses", &[0]);
    s.run("edit.array", &json!({"rows": 2, "columns": 3, "dx": 30, "dy": 30})).unwrap();
    assert_eq!(shapes(&s, "Houses").len(), 7);
    pick(&mut s, "Houses", &[0]);
    s.run("edit.array", &json!({"count": 6, "center": [104.9005, 11.5497]})).unwrap();
    assert_eq!(shapes(&s, "Houses").len(), 12);
    assert!(s.run("edit.array", &json!({"rows": 1000, "columns": 1000, "dx": 1, "dy": 1})).is_err(), "too many");
    pick(&mut s, "Houses", &[0]);
    let done = s.run("edit.chamfer", &json!({"distance": 2})).unwrap();
    assert_eq!(done["corners"], 4);
    // What wasn't changed stays exactly as it was.
    assert_eq!(shapes(&s, "Houses")[1], two[1]);
}

#[test]
fn a_map_is_saved_as_a_drawing_that_opens_again() {
    let mut s = session();
    let done = s.run("edit.dimension", &json!({"from": [104.9, 11.55], "to": [104.901, 11.55], "through": [104.9, 11.5495]})).unwrap();
    assert!((done["length"].as_f64().unwrap() - 109.04).abs() < 0.05, "{done}");
    let dir = std::env::temp_dir().join(format!("khgis_cad_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["dxf", "dwg"] {
        let path = dir.join(format!("site.{ext}")).display().to_string();
        let out = s.run("share.exportCad", &json!({"path": path, "fills": true})).unwrap();
        assert_eq!((out["layers"].as_u64(), out["crs"].as_str()), (Some(3), Some("EPSG:32648")), "{out}");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(rustgis_engine::cmd::cad::suggested_crs(&path, &bytes).as_deref(), Some("EPSG:32648"));
        let before = s.map().layers.len();
        s.run("layer.addData", &json!({"path": path, "crs": "EPSG:32648"})).unwrap();
        assert!(s.map().layers.len() > before, "{ext}: it opens, with no other program");
        let lines = s.map().layers.iter().find(|l| l.name == "site lines").unwrap();
        let e = lines.extent();
        assert!((e.max_x - 104.9035).abs() < 1e-6 && (e.max_y - 11.551).abs() < 1e-6, "{e:?}");
        for name in ["site lines", "site points", "site polygons"] {
            s.run("layer.remove", &json!({"layer": name})).ok();
        }
    }
    let one = dir.join("h.dwg").display().to_string();
    let out = s.run("share.exportLayer", &json!({"layer": "Houses", "path": one})).unwrap();
    assert_eq!(out["features"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_drawing_opens_in_its_own_colours_with_its_texts() {
    // A red line on a layer in a true colour, and a text to the right of its point.
    let pairs = [
        (0, "SECTION"),
        (2, "TABLES"),
        (0, "LAYER"),
        (2, "Canal"),
        (62, "5"),
        (420, "255"),
        (0, "ENDSEC"),
        (0, "SECTION"),
        (2, "ENTITIES"),
        (0, "LINE"),
        (8, "Canal"),
        (10, "489100"),
        (20, "1276700"),
        (11, "489200"),
        (21, "1276700"),
        (0, "LINE"),
        (8, "0"),
        (62, "1"),
        (10, "489100"),
        (20, "1276710"),
        (11, "489200"),
        (21, "1276710"),
        (0, "TEXT"),
        (8, "0"),
        (10, "489100"),
        (20, "1276720"),
        (40, "2.5"),
        (50, "30"),
        (1, "Pump"),
        (0, "ENDSEC"),
        (0, "EOF"),
    ];
    let text: String = pairs.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect();
    let mut s = Session::new(Project::new("cad"));
    s.run("layer.addDataText", &json!({"fileName": "c.dxf", "text": text, "crs": "EPSG:32648"})).unwrap();
    let lines = s.map().layer_by_name("c lines").unwrap();
    let styler = lines.styler(None);
    let of = |r: usize| (styler.symbol(r).stroke.r(), styler.symbol(r).stroke.g(), styler.symbol(r).stroke.b());
    assert_eq!((of(0), of(1)), ((0, 0, 255), (255, 0, 0)));
    let points = s.map().layer_by_name("c points").unwrap();
    assert!(points.labels.enabled && points.labels.classes.iter().any(|c| c.name == "left"));
    // 2.5 m is 2.54 mm of capitals at about 1:984.
    assert!((points.reference_scale.unwrap() - 984.25).abs() < 0.1);
    assert!(points.styler(None).symbol(0).size == 0.0, "a text isn't a dot too");
}
