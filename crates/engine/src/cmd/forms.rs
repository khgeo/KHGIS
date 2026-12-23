//! A form's records: a feature or a table's row saved whole, deleted with the records linked to
//! it, and a household survey to start from. The form itself (its fields, their order and how each
//! is filled in) is the app's, kept with the project.
//!
//! These run where the app draws: a record is one row, and a table's shared rows are copied once.

use rustgis_data::{Dataset, Field, FieldType, GeometryType, Value};
use serde_json::{Value as Json, json};

use super::edit::{Target, data, data_mut, editing_on, typed};
use super::ps;
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("form.save", "Save Record", "Form", save).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id (a standalone table), "row"?: number (left out: a new record), "attributes": {field: value} (the others stay), "geometry"?: GeoJSON geometry (lon/lat; a layer's new record needs one), "linked"?: [{"layer"? | "table"?, "key": its field, "parentKey": this record's field}] (records whose key follows when this record's changes)} → the record's row, in one step to undo; a layer's data design checks it as a whole"#,
        ),
        C::new("form.delete", "Delete Record", "Form", delete).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"? | "table"?: name|id, "row": number, "linked"?: [{"layer"? | "table"?, "key": its field, "parentKey": this record's field}] (their records of this one are deleted too)} → how many records went, in one step to undo"#,
        ),
        C::new("form.sample", "Household Survey Sample", "Form", sample).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{} → a point layer of households and a table of their members, linked by hh_id, with three made-up households: their names"#,
        ),
    ]
}

/// `last` with the number at its end one greater, as wide: `HH-009` gives `HH-010`.
pub fn next_after(last: &str) -> Option<String> {
    let digits = last.chars().rev().take_while(char::is_ascii_digit).count();
    let (head, tail) = last.split_at_checked(last.len() - digits)?;
    let n: u64 = tail.parse().ok()?;
    Some(format!("{head}{:0digits$}", n.checked_add(1)?))
}

/// The next number for `field`: after its greatest, `1` in an empty layer.
pub fn next_number(ds: &Dataset, field: &str) -> String {
    let Some(i) = ds.field_index(field) else { return String::new() };
    let end = |t: &str| t.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect::<String>();
    let greatest = ds
        .features
        .column(i)
        .filter(|v| !v.is_null())
        .map(ToString::to_string)
        .filter_map(|t| end(&t).parse::<u64>().ok().map(|n| (n, t)))
        .max_by_key(|(n, _)| *n);
    greatest.and_then(|(_, t)| next_after(&t)).unwrap_or_else(|| "1".to_string())
}

/// The next number for `field` among those that begin as `like` does: `R-004` after `R-003`,
/// whatever other numbers (a KoBo answer's) are beside them; `like` itself where there are none.
pub fn next_like(ds: &Dataset, field: &str, like: &str) -> String {
    let head = |t: &str| t.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
    let Some(i) = ds.field_index(field) else { return like.to_string() };
    let of = head(like);
    let end = |t: &str| t.get(of.len()..)?.parse::<u64>().ok();
    let greatest = ds
        .features
        .column(i)
        .map(ToString::to_string)
        .filter(|t| head(t) == of)
        .filter_map(|t| Some((end(&t)?, t)))
        .max_by_key(|(n, _)| *n);
    greatest.and_then(|(_, t)| next_after(&t)).unwrap_or_else(|| like.to_string())
}

/// The layer or table a record is in: always named, never the active layer, as a form is one
/// layer's whatever is chosen in the Layers pane.
fn target(s: &Session, p: &Json) -> Result<Target, String> {
    if ["layer", "table"].iter().all(|k| p.get(k).is_none_or(Json::is_null)) {
        return Err("name the record's layer or table".into());
    }
    super::edit::target(s, p)
}

fn row_of(s: &Session, t: Target, p: &Json) -> Result<Option<usize>, String> {
    let Some(v) = p.get("row").filter(|v| !v.is_null()) else { return Ok(None) };
    let row = v.as_u64().and_then(|r| usize::try_from(r).ok()).filter(|r| *r < data(s, t).map_or(0, |d| d.features.len()));
    row.map(Some).ok_or_else(|| "no such record".to_string())
}

/// Writes `cells` (field and value) into row `row` of `t`, a layer's checked by its data design
/// as one change.
fn write(s: &mut Session, t: Target, row: usize, cells: Vec<(usize, Value)>) -> Result<(), String> {
    let ds = data_mut(s, t)?;
    let before = ds.features.row(row).ok_or("no such record")?.to_feature();
    for (field, v) in cells {
        ds.features.set_value(row, field, v);
    }
    match t {
        Target::Layer(id) => super::design::apply(s, id, vec![super::design::Change { before: Some(before), row: Some(row) }]),
        Target::Table(_) => Ok(()),
    }
}

/// The attributes given, each with its field's place and as the field holds it.
fn cells(ds: &Dataset, p: &Json) -> Result<Vec<(usize, Value)>, String> {
    let given = match p.get("attributes") {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Object(o)) => o,
        Some(_) => return Err("attributes is an object of field names and values".into()),
    };
    given
        .iter()
        .map(|(k, v)| {
            let i = ds.field_index(k).ok_or_else(|| format!("no field named '{k}'"))?;
            let f = ds.fields.get(i).ok_or("no field")?;
            let value = typed(v.clone(), f.ty)?;
            // Text in a number's field is a mistake to put right, not a blank.
            if value.is_null() && v.as_str().is_some_and(|t| !t.trim().is_empty()) {
                return Err(format!("{}: '{}' isn't a {} value", f.display(), v.as_str().unwrap_or_default().trim(), f.ty.label()));
            }
            Ok((i, value))
        })
        .collect()
}

/// A link's records: their layer or table, its key field, and this record's field they match.
fn links(s: &Session, p: &Json) -> Result<Vec<(Target, usize, String)>, String> {
    let list = match p.get("linked") {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Array(a)) => a,
        Some(_) => return Err("linked is a list of {layer or table, key, parentKey}".into()),
    };
    list.iter()
        .map(|l| {
            let t = target(s, l)?;
            let key = ps(l, "key").ok_or("a link needs its key field")?;
            let at = data(s, t)?.field_index(key).ok_or_else(|| format!("no field named '{key}'"))?;
            Ok((t, at, ps(l, "parentKey").ok_or("a link needs its parentKey field")?.to_string()))
        })
        .collect()
}

/// The rows of `t` whose field `at` holds `key`, none for a blank one.
fn matching(s: &Session, t: Target, at: usize, key: &Value) -> Vec<usize> {
    if key.is_null() || key.to_string().trim().is_empty() {
        return Vec::new();
    }
    let key = key.to_string();
    data(s, t)
        .map(|d| d.features.column(at).enumerate().filter(|(_, v)| v.to_string() == key).map(|(r, _)| r).collect())
        .unwrap_or_default()
}

pub(super) fn save(s: &mut Session, p: &Json) -> CmdResult {
    editing_on(s)?;
    let t = target(s, p)?;
    let place = p.get("geometry").filter(|g| !g.is_null()).cloned();
    let Some(row) = row_of(s, t, p)? else {
        // Checked first, so text in a number's field is refused as it is in a record kept.
        cells(data(s, t)?, p)?;
        let mut q = json!({"attributes": p.get("attributes").cloned().unwrap_or_else(|| json!({}))});
        for k in ["layer", "table"] {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                q[k] = v.clone();
            }
        }
        if let Some(g) = place {
            q["geometry"] = g;
        } else if let Target::Layer(id) = t
            && s.map().layer(id).is_some_and(|l| l.geometry_type() != GeometryType::None)
        {
            return Err("give the record a place on the map first".into());
        }
        return super::edit::add_feature(s, &q);
    };
    let cells = cells(data(s, t)?, p)?;
    // Each link's key before, to find its records by.
    let mut follow = Vec::new();
    for (to, at, parent) in links(s, p)? {
        let ds = data(s, t)?;
        let field = ds.field_index(&parent).ok_or_else(|| format!("no field named '{parent}'"))?;
        let old = ds.features.value(row, field).clone();
        if let Some((_, new)) = cells.iter().find(|(i, v)| *i == field && v.to_string() != old.to_string()) {
            follow.push((to, at, matching(s, to, at, &old), new.clone()));
        }
    }
    write(s, t, row, cells)?;
    for (to, at, rows, new) in follow {
        let ty = data(s, to)?.fields.get(at).map(|f| f.ty).ok_or("no field")?;
        for r in rows {
            write(s, to, r, vec![(at, typed(new.to_json(), ty)?)])?;
        }
    }
    if let (Some(g), Target::Layer(id)) = (place, t) {
        s.run_part("edit.setGeometry", &json!({"layer": id, "row": row, "geometry": g}))?;
    }
    Ok(json!({"row": row}))
}

/// Takes `rows` out of `t`.
fn remove(s: &mut Session, t: Target, mut rows: Vec<usize>) -> Result<usize, String> {
    rows.sort_unstable();
    rows.dedup();
    let ds = data_mut(s, t)?;
    let gone: Vec<_> = rows.into_iter().rev().filter_map(|r| ds.features.remove_row(r)).collect();
    let n = gone.len();
    if let Target::Layer(id) = t {
        if let Some(l) = s.map_mut().layer_mut(id) {
            // Rows after them have moved up.
            l.selection.clear();
            l.touch_geometry();
        }
        super::design::apply(s, id, gone.into_iter().map(|f| super::design::Change { before: Some(f), row: None }).collect())?;
    }
    Ok(n)
}

pub(super) fn delete(s: &mut Session, p: &Json) -> CmdResult {
    editing_on(s)?;
    let t = target(s, p)?;
    let row = row_of(s, t, p)?.ok_or("row is required")?;
    let mut all = Vec::new();
    for (to, at, parent) in links(s, p)? {
        let ds = data(s, t)?;
        let field = ds.field_index(&parent).ok_or_else(|| format!("no field named '{parent}'"))?;
        let key = ds.features.value(row, field).clone();
        all.push((to, matching(s, to, at, &key)));
    }
    let mut linked = 0;
    for (to, rows) in all {
        linked += remove(s, to, rows)?;
    }
    remove(s, t, vec![row])?;
    Ok(json!({"deleted": 1, "linked": linked}))
}

fn sample(s: &mut Session, _: &Json) -> CmdResult {
    let text = |t: &str| Value::Text(t.into());
    let field = |(n, ty): &(&str, FieldType)| Field::new(*n, *ty);
    let fields = [
        ("hh_id", FieldType::Text),
        ("head_name", FieldType::Text),
        ("sex", FieldType::Text),
        ("village", FieldType::Text),
        ("commune", FieldType::Text),
        ("visit_date", FieldType::Date),
        ("water", FieldType::Text),
        ("toilet", FieldType::Boolean),
        ("land_ha", FieldType::Double),
        ("photo", FieldType::Text),
        ("notes", FieldType::Text),
    ];
    let mut homes = Dataset::new("Households", GeometryType::Point, fields.iter().map(field).collect());
    for (id, name, sex, water, toilet, land, lon, lat) in [
        ("HH-001", "Example 1", "Female", "Well", true, 1.2, 104.534, 11.452),
        ("HH-002", "Example 2", "Male", "Pond or river", false, 0.6, 104.541, 11.447),
        ("HH-003", "Example 3", "Female", "Piped", true, 2.0, 104.528, 11.459),
    ] {
        let date = Value::parse("2026-12-01", FieldType::Date);
        let row = vec![
            text(id),
            text(name),
            text(sex),
            text("Example village"),
            text("Example commune"),
            date,
            text(water),
            Value::Bool(toilet),
            Value::Float(land),
            Value::Null,
            Value::Null,
        ];
        homes.push(Some(rustgis_data::Geometry::Point(rustgis_geom::Coord::new(lon, lat))), row);
    }
    let fields = [
        ("hh_id", FieldType::Text),
        ("name", FieldType::Text),
        ("sex", FieldType::Text),
        ("age", FieldType::Integer),
        ("relation", FieldType::Text),
        ("at_school", FieldType::Boolean),
    ];
    let mut people = Dataset::new("Household members", GeometryType::None, fields.iter().map(field).collect());
    for (id, name, sex, age, relation, school) in [
        ("HH-001", "Example 1", "Female", 41, "Head", false),
        ("HH-001", "Example child", "Male", 9, "Child", true),
        ("HH-002", "Example 2", "Male", 36, "Head", false),
        ("HH-003", "Example 3", "Female", 58, "Head", false),
        ("HH-003", "Example grandchild", "Female", 7, "Grandchild", true),
    ] {
        people.push(None, vec![text(id), text(name), text(sex), Value::Int(age), text(relation), Value::Bool(school)]);
    }
    let mut n = 1;
    while s.project.tables.iter().any(|t| t.name.eq_ignore_ascii_case(&people.name)) {
        n += 1;
        people.name = format!("Household members ({n})");
    }
    let table = people.name.clone();
    s.project.add_table(people);
    let id = super::layer::add_dataset(s, homes);
    let layer = s.map().layer(id).map(|l| l.name.clone()).ok_or("no layer")?;
    s.run_part("layer.zoomTo", &json!({"layer": id}))?;
    Ok(json!({"layer": layer, "table": table}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn cell(s: &Session, t: &Json, row: usize, field: &str) -> String {
        let d = data(s, target(s, t).unwrap()).unwrap();
        d.features.value(row, d.field_index(field).unwrap()).to_string()
    }

    #[test]
    fn a_record_is_saved_and_deleted_with_its_linked_ones() {
        let mut s = Session::new(Project::default());
        let made = s.run("form.sample", &json!({})).unwrap();
        let homes = json!({"layer": made["layer"]});
        let people = json!({"table": made["table"]});
        let count = |s: &Session, t: &Json| data(s, target(s, t).unwrap()).unwrap().features.len();
        assert_eq!((count(&s, &homes), count(&s, &people)), (3, 5));
        let link = json!([{"table": made["table"], "key": "hh_id", "parentKey": "hh_id"}]);
        // Several values and the key at once: the members follow it, and one Undo takes it back.
        let mut p = homes.clone();
        p["row"] = json!(0);
        p["attributes"] = json!({"hh_id": "HH-100", "land_ha": "3.5", "visit_date": "2026-12-22"});
        p["geometry"] = json!({"type": "Point", "coordinates": [104.6, 11.5]});
        p["linked"] = link.clone();
        s.run("form.save", &p).unwrap();
        assert_eq!((cell(&s, &homes, 0, "land_ha").as_str(), cell(&s, &homes, 0, "visit_date").as_str()), ("3.5", "2026-12-22"));
        assert_eq!((cell(&s, &people, 1, "hh_id").as_str(), cell(&s, &people, 2, "hh_id").as_str()), ("HH-100", "HH-002"));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!((cell(&s, &homes, 0, "hh_id").as_str(), cell(&s, &people, 1, "hh_id").as_str()), ("HH-001", "HH-001"));
        // Text in a number's field, an unknown field and a new household with no place are refused.
        for (row, attributes) in [
            (json!(0), json!({"land_ha": "a lot"})),
            (json!(0), json!({"nope": 1})),
            (Json::Null, json!({"hh_id": "x"})),
            (json!(9), json!({})),
        ] {
            let mut q = homes.clone();
            q["row"] = row;
            q["attributes"] = attributes;
            assert!(s.run("form.save", &q).is_err(), "{q}");
        }
        let mut q = people.clone();
        q["attributes"] = json!({"hh_id": "HH-002", "name": "New", "age": 5});
        assert_eq!(s.run("form.save", &q).unwrap()["row"], 5);
        // Household 2 goes with its two members.
        let mut d = homes.clone();
        d["row"] = json!(1);
        d["linked"] = link;
        assert_eq!(s.run("form.delete", &d).unwrap()["linked"], 2);
        assert_eq!((count(&s, &homes), count(&s, &people)), (2, 4));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!((count(&s, &homes), count(&s, &people)), (3, 6));
        // A second sample keeps to names of its own.
        let again = s.run("form.sample", &json!({})).unwrap();
        assert!(again["layer"] != made["layer"] && again["table"] != made["table"]);
    }
}
