//! Digitizing with ready shapes: the outlines a drag draws as features (`Tool::Shape`), and a
//! shape added to, cut out of or kept within polygons already there, as an illustration program's
//! path operations do.

use rustgis_analysis::shapes::Combine;
use rustgis_data::{Geometry, GeometryType};
use serde_json::{Value, json};

use super::design::{Change, apply, held_places, need_editable, need_editable_selection};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Session};

/// The shape tools: (shape, tool code, label). The first three are drawn by hand, the others by
/// dragging their box, or by a click at the size set.
pub const SHAPE_TOOLS: &[(&str, &str, &str)] = &[
    ("pen", "shapePen", "Pen (Curves)"),
    ("pencil", "shapePencil", "Pencil (Freehand)"),
    ("rectangle", "shapeRectangle", "Rectangle"),
    ("rounded", "shapeRounded", "Rounded Rectangle"),
    ("ellipse", "shapeEllipse", "Ellipse"),
    ("triangle", "shapeTriangle", "Triangle"),
    ("rightTriangle", "shapeRightTriangle", "Right Triangle"),
    ("diamond", "shapeDiamond", "Diamond"),
    ("parallelogram", "shapeParallelogram", "Parallelogram"),
    ("trapezoid", "shapeTrapezoid", "Trapezoid"),
    ("pentagon", "shapePentagon", "Pentagon"),
    ("hexagon", "shapeHexagon", "Hexagon"),
    ("octagon", "shapeOctagon", "Octagon"),
    ("star", "shapeStar", "Star"),
    ("cross", "shapeCross", "Cross"),
    ("arrow", "shapeArrow", "Arrow"),
    ("ring", "shapeRing", "Ring"),
    ("halfCircle", "shapeHalfCircle", "Half Circle"),
    ("quarterCircle", "shapeQuarterCircle", "Quarter Circle"),
    ("pond", "shapePond", "Pond"),
    ("buildingL", "shapeBuildingL", "L Building"),
    ("buildingT", "shapeBuildingT", "T Building"),
    ("buildingU", "shapeBuildingU", "U Building"),
    ("courtyard", "shapeCourtyard", "Building with a Courtyard"),
];

type Ring = Vec<(f64, f64)>;

/// A shape's outlines in a box `w` by `h`, from its top left corner, y down: the first round it,
/// the others its holes; none closed by repeating its first point. Empty for one drawn by hand.
pub fn outline(shape: &str, w: f64, h: f64) -> Vec<Ring> {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    // Points round an ellipse in the box, from an angle to another (0 right, a quarter turn down).
    let arc = |cx: f64, cy: f64, rx: f64, ry: f64, from: f64, to: f64| -> Ring {
        let n = (((to - from).abs() / TAU * 72.0).ceil() as usize).max(2);
        let whole = (to - from).abs() >= TAU - 1e-9;
        (0..if whole { n } else { n + 1 })
            .map(|i| from + (to - from) * i as f64 / n as f64)
            .map(|a| (cx + rx * a.cos(), cy + ry * a.sin()))
            .collect()
    };
    let at = |pts: &[(f64, f64)]| -> Ring { pts.iter().map(|(x, y)| (x * w, y * h)).collect() };
    let round = |n: usize, from: f64| -> Ring {
        // A regular one, stretched to touch its box on every side.
        let pts: Ring = (0..n).map(|i| from + TAU * i as f64 / n as f64).map(|a| (a.cos(), a.sin())).collect();
        let (x0, x1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        pts.iter().map(|p| ((p.0 - x0) / (x1 - x0) * w, (p.1 - y0) / (y1 - y0) * h)).collect()
    };
    let (cx, cy) = (w / 2.0, h / 2.0);
    let one = |r: Ring| vec![r];
    match shape {
        "rectangle" => one(at(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "rounded" => {
            let r = w.min(h) * 0.22;
            let corner = |x: f64, y: f64, from: f64| arc(x, y, r, r, from, from + FRAC_PI_2);
            one([corner(w - r, h - r, 0.0), corner(r, h - r, FRAC_PI_2), corner(r, r, PI), corner(w - r, r, PI + FRAC_PI_2)].concat())
        }
        "ellipse" => one(arc(cx, cy, cx, cy, 0.0, TAU)),
        "triangle" => one(at(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "rightTriangle" => one(at(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "diamond" => one(at(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)])),
        "parallelogram" => one(at(&[(0.25, 0.0), (1.0, 0.0), (0.75, 1.0), (0.0, 1.0)])),
        "trapezoid" => one(at(&[(0.22, 0.0), (0.78, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "pentagon" => one(round(5, -FRAC_PI_2)),
        "hexagon" => one(round(6, 0.0)),
        "octagon" => one(round(8, PI / 8.0)),
        "star" => one((0..10)
            .map(|i| (-FRAC_PI_2 + PI * f64::from(i) / 5.0, if i % 2 == 0 { 1.0 } else { 0.42 }))
            .map(|(a, r)| (cx + cx * r * a.cos(), cy + cy * r * a.sin()))
            .collect()),
        "cross" => {
            let (a, b) = (1.0 / 3.0, 2.0 / 3.0);
            one(at(&[(a, 0.0), (b, 0.0), (b, a), (1.0, a), (1.0, b), (b, b), (b, 1.0), (a, 1.0), (a, b), (0.0, b), (0.0, a), (a, a)]))
        }
        "arrow" => one(at(&[(0.0, 0.3), (0.6, 0.3), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.7), (0.0, 0.7)])),
        "ring" => vec![arc(cx, cy, cx, cy, 0.0, TAU), arc(cx, cy, cx * 0.55, cy * 0.55, TAU, 0.0)],
        "halfCircle" => one(arc(cx, h, cx, h, PI, TAU)),
        "quarterCircle" => one([vec![(0.0, h)], arc(0.0, h, w, h, -FRAC_PI_2, 0.0)].concat()),
        "pond" => {
            // A smooth bank that isn't quite round.
            let r = |a: f64| 0.86 + 0.09 * (2.0 * a + 0.6).sin() + 0.05 * (3.0 * a + 2.1).sin();
            one((0..64).map(|i| TAU * f64::from(i) / 64.0).map(|a| (cx + cx * r(a) * a.cos(), cy + cy * r(a) * a.sin())).collect())
        }
        "buildingL" => one(at(&[(0.0, 0.0), (0.4, 0.0), (0.4, 0.6), (1.0, 0.6), (1.0, 1.0), (0.0, 1.0)])),
        "buildingT" => one(at(&[(0.0, 0.0), (1.0, 0.0), (1.0, 0.4), (0.7, 0.4), (0.7, 1.0), (0.3, 1.0), (0.3, 0.4), (0.0, 0.4)])),
        "buildingU" => one(at(&[(0.0, 0.0), (0.3, 0.0), (0.3, 0.65), (0.7, 0.65), (0.7, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "courtyard" => vec![at(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]), at(&[(0.3, 0.3), (0.3, 0.7), (0.7, 0.7), (0.7, 0.3)])],
        _ => Vec::new(),
    }
}

pub fn commands() -> Vec<C> {
    vec![
        C::new("edit.combineShape", "Combine with a Shape", "Edit › Features › Modify", combine_shape).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(need_editable)
            .params(r#"{"layer"?: name|id (a polygon layer; default the active one), "geometry": GeoJSON polygon (lon/lat), "how": "union" (added to them) | "subtract" (cut out of them: a hole, a road, a pond) | "intersect" (only what is inside it is kept) | "exclude" (added, but cut out where they overlap)} → {"rows": the features changed: those selected, else those the shape overlaps}"#),
        C::new("edit.combine", "Combine Features", "Edit › Features › Modify", combine).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(need_editable_selection)
            .params(r#"{"how": "union"|"subtract" (the others cut out of the first selected)|"intersect" (where all of them overlap)|"exclude"} → the first selected polygon takes the result; the others are removed, but for subtract"#),
    ]
}

fn how(p: &Value) -> Result<Combine, String> {
    ps(p, "how").and_then(Combine::from_code).ok_or_else(|| "how is union, subtract, intersect or exclude".into())
}

fn polygon_layer(s: &Session, id: u32) -> Result<(), String> {
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() == GeometryType::Polygon { Ok(()) } else { Err(format!("'{}' isn't a polygon layer", l.name)) }
}

/// Puts new shapes on rows and takes rows out, as one edit.
fn change(s: &mut Session, id: u32, new: Vec<(usize, Geometry)>, mut gone: Vec<usize>) -> Result<(), String> {
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    let mut changes = Vec::new();
    for (row, g) in new {
        let before = l.dataset.features.row(row).ok_or("no such row")?.to_feature();
        l.dataset.features.set_geometry(row, Some(g));
        let after = row - gone.iter().filter(|r| **r < row).count();
        changes.push(Change { before: Some(before), row: Some(after) });
    }
    gone.sort_unstable();
    for r in gone.into_iter().rev() {
        changes.push(Change { before: l.dataset.features.remove_row(r), row: None });
    }
    l.touch_geometry();
    apply(s, id, changes)
}

fn combine_shape(s: &mut Session, p: &Value) -> CmdResult {
    let how = how(p)?;
    let id = s.layer_id(p)?;
    polygon_layer(s, id)?;
    let g = super::edit::geometry_param(p)?;
    if g.kind() != GeometryType::Polygon {
        return Err("geometry must be a polygon".into());
    }
    // In the layer's own coordinates, as its features are kept.
    let held = held_places(s, id, &[], &[&g]);
    let l = s.map().layer(id).ok_or("no such layer")?;
    let g = l.dataset.edit_from_lonlat(g, &held)?;
    let picked = !l.selection.is_empty();
    let rows: Vec<usize> = if picked { l.selection.clone() } else { (0..l.dataset.features.len()).collect() };
    let mut new = Vec::new();
    for r in rows {
        let Some(was @ Geometry::Polygon(_)) = l.dataset.features.geometry(r) else { continue };
        if !picked && rustgis_analysis::shapes::combine_polygons(was, &g, Combine::Intersect).is_none() {
            continue;
        }
        let made = rustgis_analysis::shapes::combine_polygons(was, &g, how)
            .ok_or("nothing would be left of a feature: draw a smaller shape, or delete it")?;
        new.push((r, made));
    }
    if new.is_empty() {
        return Err("the shape overlaps no polygon of the layer: select the ones to change, or draw over them".into());
    }
    if how == Combine::Union && !picked && new.len() > 1 {
        return Err(format!("the shape overlaps {} polygons: select the one to add it to", new.len()));
    }
    let rows: Vec<usize> = new.iter().map(|n| n.0).collect();
    change(s, id, new, Vec::new())?;
    Ok(json!({"rows": rows}))
}

fn combine(s: &mut Session, p: &Value) -> CmdResult {
    let how = how(p)?;
    let with: Vec<u32> = s.map().layers.iter().filter(|l| !l.selection.is_empty()).map(|l| l.id).collect();
    let [id] = with.as_slice() else { return Err("select polygons of one layer".into()) };
    let id = *id;
    polygon_layer(s, id)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    // As they were picked: the first is the one the others are cut out of.
    let mut rows: Vec<usize> = Vec::new();
    for r in &l.selection {
        if !rows.contains(r) {
            rows.push(*r);
        }
    }
    let shapes: Vec<&Geometry> = rows.iter().filter_map(|r| l.dataset.features.geometry(*r)).collect();
    let (Some((first, others)), true) = (shapes.split_first(), shapes.len() == rows.len() && rows.len() > 1) else {
        return Err("select two or more polygons, each with a shape".into());
    };
    let mut made = (*first).clone();
    for o in others {
        made = rustgis_analysis::shapes::combine_polygons(&made, o, how).ok_or("nothing would be left of them")?;
    }
    let keep = *rows.first().ok_or("nothing selected")?;
    let gone: Vec<usize> = if how == Combine::Subtract { Vec::new() } else { rows.iter().skip(1).copied().collect() };
    let stays = keep - gone.iter().filter(|r| **r < keep).count();
    change(s, id, vec![(keep, made)], gone)?;
    if let Some(l) = s.map_mut().layer_mut(id) {
        l.selection = vec![stays];
    }
    Ok(json!({"row": stays}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(r: &Ring) -> f64 {
        (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0
    }

    #[test]
    fn every_shape_fits_its_box() {
        for (shape, code, _) in SHAPE_TOOLS.iter().skip(2) {
            let rings = outline(shape, 40.0, 20.0);
            assert!(!rings.is_empty() && rings[0].len() > 2, "{shape}");
            for (x, y) in rings.iter().flatten() {
                assert!((-1e-6..=40.0 + 1e-6).contains(x) && (-1e-6..=20.0 + 1e-6).contains(y), "{shape}: {x} {y}");
            }
            assert_eq!(crate::Tool::from_code(code), Some(crate::Tool::Shape(shape)));
        }
        assert!((area(&outline("ellipse", 2.0, 2.0)[0]) - std::f64::consts::PI).abs() < 0.01);
        assert!((area(&outline("cross", 3.0, 3.0)[0]) - 5.0).abs() < 1e-9);
        assert_eq!(outline("courtyard", 10.0, 10.0).len(), 2);
    }

    #[test]
    fn shapes_are_added_to_and_cut_out_of_polygons() {
        let mut s = Session::new(crate::Project::default());
        let sq =
            |x: f64, y: f64, d: f64| json!({"type": "Polygon", "coordinates": [[[x, y], [x + d, y], [x + d, y + d], [x, y + d], [x, y]]]});
        let fc = json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "properties": {"n": "a"}, "geometry": sq(104.0, 11.0, 0.1)},
            {"type": "Feature", "properties": {"n": "b"}, "geometry": sq(104.3, 11.0, 0.1)},
            {"type": "Feature", "properties": {"n": "c"}, "geometry": sq(104.05, 11.0, 0.1)}]});
        s.run("layer.addDataText", &json!({"fileName": "p.geojson", "text": fc.to_string(), "name": "P"})).unwrap();
        s.map_mut().editing.settings.enabled = true;
        let rings = |s: &Session, r: usize| match s.map().layers[0].dataset.features.geometry(r) {
            Some(Geometry::Polygon(p)) => p.iter().map(Vec::len).sum::<usize>(),
            _ => 0,
        };
        // Nothing selected: the one it lies over gets a hole.
        let r = s.run("edit.combineShape", &json!({"geometry": sq(104.33, 11.03, 0.02), "how": "subtract"})).unwrap();
        assert_eq!((r["rows"].clone(), rings(&s, 1)), (json!([1]), 2));
        assert!(s.run("edit.combineShape", &json!({"geometry": sq(104.5, 11.0, 0.1), "how": "union"})).is_err(), "over none");
        assert!(s.run("edit.combineShape", &json!({"geometry": sq(104.0, 11.0, 0.2), "how": "subtract"})).is_err(), "nothing left");
        // The first picked, the others cut out of it; undone; joined.
        s.run("select.rows", &json!({"layer": "P", "rows": [0, 2]})).unwrap();
        s.run("edit.combine", &json!({"how": "subtract"})).unwrap();
        let wide =
            |s: &Session, r: usize| s.map().layers[0].dataset.features.geometry(r).map(|g| g.extent().max_x - g.extent().min_x).unwrap();
        assert!((wide(&s, 0) - 0.05).abs() < 1e-6 && s.map().layers[0].dataset.features.len() == 3);
        s.undo();
        s.run("select.rows", &json!({"layer": "P", "rows": [0, 2]})).unwrap();
        s.run("edit.combine", &json!({"how": "union"})).unwrap();
        assert!((wide(&s, 0) - 0.15).abs() < 1e-6 && s.map().layers[0].dataset.features.len() == 2);
    }
}
