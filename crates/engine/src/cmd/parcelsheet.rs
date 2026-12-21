//! A parcel sheet: one A4 page per land parcel, in the manner of a cadastral parcel plan. A double
//! border, a heading, the parcel's details in two columns (its number, area, place and use, read
//! from its fields for each page), the parcel drawn with its neighbours and their numbers, a north
//! arrow, the scale, and lines for who prepared and checked it. It is a map series over the parcel
//! layer, so each parcel is a page. The page says it is for information only: it is a working
//! plan, not a land title.

use serde_json::{Value, json};

use super::{f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("layout.parcelSheet", "Parcel Sheet", "Layout › New", parcel_sheet).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r#"{"layer"?: polygon layer (the parcels; default the active one), "parcelField"?: field (each parcel's number; default a field named as one, as parcel_no), "title"?: string, "fields"?: [[label, expression], ...] (the details shown, each read for the page's parcel; default its number, area, and the village, commune, district, province and land use fields it has), "scale"?: n (the map's scale, as 1600 for 1:1600; default each parcel fitted with its neighbours round it), "lang"?: "km"|"en", "name"?: the layout's} → a new A4 layout, a page per parcel (a map series), its elements each the layout tools can move, change or delete; answers layout, pages and elements"#,
        ),
    ]
}

/// The words a sheet is in: English or Khmer.
struct Words {
    title: &'static str,
    note: &'static str,
    number: &'static str,
    area: &'static str,
    village: &'static str,
    commune: &'static str,
    district: &'static str,
    province: &'static str,
    land_use: &'static str,
    scale: &'static str,
    prepared: &'static str,
    checked: &'static str,
    date: &'static str,
    unit: &'static str,
}

const EN: Words = Words {
    title: "PARCEL PLAN",
    note: "For information only; not a certificate of title",
    number: "Parcel number",
    area: "Area",
    village: "Village",
    commune: "Commune / Sangkat",
    district: "District / Khan",
    province: "Province / Capital",
    land_use: "Land use",
    scale: "Scale {scale}",
    prepared: "Prepared by",
    checked: "Checked by",
    date: "Date {date}",
    unit: "m²",
};

const KM: Words = Words {
    title: "ប្លង់ក្បាលដី",
    note: "សម្រាប់ជាព័ត៌មានប៉ុណ្ណោះ មិនមែនជាប័ណ្ណកម្មសិទ្ធិទេ",
    number: "លេខក្បាលដី",
    area: "ទំហំ",
    village: "ភូមិ",
    commune: "ឃុំ/សង្កាត់",
    district: "ស្រុក/ខណ្ឌ",
    province: "ខេត្ត/រាជធានី",
    land_use: "ប្រភេទប្រើប្រាស់ដី",
    scale: "មាត្រដ្ឋាន {scale}",
    prepared: "រៀបចំដោយ",
    checked: "ពិនិត្យដោយ",
    date: "កាលបរិច្ឆេទ {date}",
    unit: "ម²",
};

/// The first of the layer's fields whose name holds one of `names` (case aside).
fn field_like(fields: &[String], names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|n| fields.iter().find(|f| f.to_lowercase() == *n))
        .or_else(|| names.iter().find_map(|n| fields.iter().find(|f| f.to_lowercase().contains(n))))
        .cloned()
}

/// A field as an expression.
fn quoted(field: &str) -> String {
    format!("\"{}\"", field.replace('"', "\"\""))
}

fn add(s: &mut Session, li: usize, mut q: Value, name: &str) -> Result<u32, String> {
    q["layout"] = json!(li);
    let r = s.run("layout.addElement", &q)?;
    let id = r.get("element").and_then(Value::as_u64).and_then(|i| u32::try_from(i).ok()).ok_or("an element wasn't added")?;
    s.run("layout.update", &json!({"layout": li, "element": id, "name": name}))?;
    Ok(id)
}

fn text(
    s: &mut Session,
    li: usize,
    (x, y, w, h): (f64, f64, f64, f64),
    (t, size, bold, align): (&str, f64, bool, &str),
    name: &str,
) -> Result<u32, String> {
    add(
        s,
        li,
        json!({"kind": "text", "text": t, "size": size, "bold": bold, "align": align, "x": x, "y": y, "w": w, "h": h, "color": "#1F2A44"}),
        name,
    )
}

fn parcel_sheet(s: &mut Session, p: &Value) -> CmdResult {
    let khmer = ps(p, "lang") == Some("km");
    let words = if khmer { &KM } else { &EN };
    // The parcels: a polygon layer of the map shown.
    let layer = match ps(p, "layer") {
        Some(n) => s.map().layer_by_name(n).ok_or_else(|| format!("no layer '{n}'"))?,
        None => s.active_layer.and_then(|id| s.map().layer(id)).ok_or("choose the parcel layer first (a polygon layer)")?,
    };
    if layer.geometry_type() != rustgis_data::GeometryType::Polygon {
        return Err(format!("{} is not a polygon layer: a parcel sheet needs the parcels' polygons", layer.name));
    }
    if layer.dataset.features.is_empty() {
        return Err(format!("{} has no parcels", layer.name));
    }
    let layer_name = layer.name.clone();
    let fields: Vec<String> = layer.dataset.fields.iter().map(|f| f.name.clone()).collect();
    let parcel = match ps(p, "parcelField") {
        Some(f) => {
            Some(fields.iter().find(|n| n.eq_ignore_ascii_case(f)).cloned().ok_or_else(|| format!("no field '{f}' in {layer_name}"))?)
        }
        None => {
            field_like(&fields, &["parcel_no", "parcel_id", "parcelno", "parcel", "pcl_no", "plot_no", "plot", "lot_no", "lot", "land_no"])
        }
    };
    // The details: given, or found among the fields.
    let rows: Vec<(String, String)> = match p.get("fields") {
        Some(Value::Array(a)) => a
            .iter()
            .take(16)
            .map(|r| {
                let pair = r.as_array().filter(|r| r.len() == 2).ok_or("each of fields is [label, expression]")?;
                let label = pair.first().and_then(Value::as_str).ok_or("each of fields is [label, expression]")?;
                let expr = pair.get(1).and_then(Value::as_str).ok_or("each of fields is [label, expression]")?;
                Ok((label.to_string(), expr.to_string()))
            })
            .collect::<Result<_, String>>()?,
        Some(_) => return Err("fields is a list of [label, expression]".into()),
        None => {
            let mut v = vec![(words.number.to_string(), parcel.as_deref().map_or("@page_number".to_string(), quoted))];
            v.push((words.area.to_string(), format!("round(area(), 0) || ' {}'", words.unit)));
            for (label, names) in [
                (words.village, &["village", "vill_name", "phum"][..]),
                (words.commune, &["commune", "com_name", "khum", "sangkat"][..]),
                (words.district, &["district", "dist_name", "srok", "khan"][..]),
                (words.province, &["province", "prov_name", "khet"][..]),
                (words.land_use, &["landuse", "land_use", "lu_class", "use"][..]),
            ] {
                if let Some(f) = field_like(&fields, names) {
                    v.push((label.to_string(), quoted(&f)));
                }
            }
            v
        }
    };
    let name = ps(p, "name")
        .map(str::to_string)
        .unwrap_or_else(|| if khmer { "ប្លង់ក្បាលដី".into() } else { "Parcel Sheet".into() });
    let made = s.run("layout.new", &json!({"name": name, "page": "a4", "orientation": "portrait", "template": "blank"}))?;
    let li = made.get("layout").and_then(Value::as_u64).ok_or("the layout wasn't made")? as usize;
    let (pw, ph) = (210.0, 297.0);
    let mut ids = Vec::new();
    // A double border.
    ids.push(add(
        s,
        li,
        json!({"kind": "rectangle", "x": 7.0, "y": 7.0, "w": pw - 14.0, "h": ph - 14.0, "outline": "#1F3A5F", "width": 2.2}),
        "Border",
    )?);
    ids.push(add(
        s,
        li,
        json!({"kind": "rectangle", "x": 9.5, "y": 9.5, "w": pw - 19.0, "h": ph - 19.0, "outline": "#1F3A5F", "width": 0.6}),
        "Inner border",
    )?);
    // The heading.
    let title = ps(p, "title").map(str::to_string).unwrap_or_else(|| words.title.to_string());
    ids.push(text(s, li, (15.0, 16.0, pw - 30.0, 11.0), (&title, 20.0, true, "center"), "Title")?);
    let number = parcel.as_deref().map_or("[% @page_number %]".to_string(), |f| format!("[% {} %]", quoted(f)));
    ids.push(text(s, li, (15.0, 28.0, pw - 30.0, 7.0), (&format!("{} {number}", words.number), 12.0, false, "center"), "Parcel number")?);
    ids.push(text(s, li, (15.0, 35.5, pw - 30.0, 5.0), (words.note, 8.0, false, "center"), "Note")?);
    ids.push(add(
        s,
        li,
        json!({"kind": "line", "x": 15.0, "y": 41.5, "w": pw - 30.0, "h": 1.0, "dir": "horizontal", "color": "#1F3A5F", "width": 1.2}),
        "Rule",
    )?);
    // The details in two columns.
    let lines: Vec<String> = rows.iter().map(|(label, expr)| format!("{label} : [% {expr} %]")).collect();
    let half = lines.len().div_ceil(2);
    let (left, right) = lines.split_at(half.min(lines.len()));
    let h = (half.max(1) as f64) * 6.2;
    ids.push(text(s, li, (16.0, 46.0, 88.0, h), (&left.join("\n"), 10.0, false, "left"), "Details, left")?);
    if !right.is_empty() {
        ids.push(text(s, li, (108.0, 46.0, 86.0, h), (&right.join("\n"), 10.0, false, "left"), "Details, right")?);
    }
    // The parcel with its neighbours.
    let top = 46.0 + h + 5.0;
    let (fx, fw) = (16.0, pw - 32.0);
    let fh = (ph - top - 52.0).max(90.0);
    let frame = s.run("layout.addFrame", &json!({"layout": li, "x": fx, "y": top, "w": fw, "h": fh}))?;
    let frame = frame.get("element").and_then(Value::as_u64).ok_or("the map frame wasn't added")?;
    s.run("layout.update", &json!({"layout": li, "element": frame, "name": "Parcel map"}))?;
    ids.push(frame as u32);
    ids.push(add(
        s,
        li,
        json!({"kind": "northArrow", "frame": frame, "x": fx + fw - 17.0, "y": top + 3.0, "w": 13.0, "h": 18.0, "style": "compass"}),
        "North arrow",
    )?);
    let below = top + fh + 3.0;
    ids.push(text(s, li, (fx, below, 60.0, 5.0), (words.scale, 9.0, false, "left"), "Scale")?);
    ids.push(add(
        s,
        li,
        json!({"kind": "scaleBar", "frame": frame, "x": fx, "y": below + 6.0, "w": 55.0, "h": 9.0, "units": "m", "divisions": 2}),
        "Scale bar",
    )?);
    // The date and who prepared and checked it.
    ids.push(text(s, li, (pw - 16.0 - 80.0, below, 80.0, 5.0), (words.date, 9.0, false, "right"), "Date")?);
    let sign_y = ph - 34.0;
    for (i, who) in [words.prepared, words.checked].iter().enumerate() {
        let x = 30.0 + i as f64 * 85.0;
        ids.push(text(s, li, (x, sign_y, 65.0, 5.0), (who, 9.0, true, "center"), who)?);
        ids.push(add(s, li, json!({"kind": "line", "x": x + 5.0, "y": sign_y + 17.5, "w": 55.0, "h": 1.0, "dir": "horizontal", "color": "#555555", "width": 0.8, "dash": [2, 2]}), "Signature line")?);
    }
    // Each parcel a page; the page's parcel drawn heavier, every parcel's number on the map.
    let mut q = json!({"layout": li, "layer": layer_name, "frame": frame, "margin": 0.9});
    if let Some(f) = &parcel {
        q["nameField"] = json!(f);
    }
    let series = s.run("layout.series", &q)?;
    s.run(
        "layer.symbolBy",
        &json!({"layer": layer_name, "fill": "if($id = @page_feature_id, '#FFF4D6', '#FFFFFF')", "stroke": "'#222222'", "strokeWidth": "if($id = @page_feature_id, 2.4, 0.6)"}),
    )?;
    if let Some(f) = &parcel {
        s.run("labels.enable", &json!({"layer": layer_name, "on": true}))?;
        s.run("labels.by", &json!({"layer": layer_name, "text": quoted(f)}))?;
    }
    if let Some(scale) = f(p, "scale").filter(|v| v.is_finite() && *v > 0.0) {
        s.run("layout.update", &json!({"layout": li, "element": frame, "scale": scale}))?;
    }
    let pages = s.project.layouts.get(li).and_then(|_| super::layout::series_info(s, li, 0)).map_or(0, |(n, _)| n);
    Ok(json!({"layout": li, "pages": pages, "elements": ids, "series": series}))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;

    #[test]
    fn a_page_per_parcel_with_its_details() {
        let mut s = Session::new(crate::Project::default());
        let geojson = json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "properties": {"parcel_no": "0286", "village": "Koh Kandal", "land_use": "Agriculture"},
             "geometry": {"type": "Polygon", "coordinates": [[[104.90, 11.50], [104.9005, 11.50], [104.9005, 11.5008], [104.90, 11.5008], [104.90, 11.50]]]}},
            {"type": "Feature", "properties": {"parcel_no": "0285", "village": "Koh Kandal", "land_use": "Residential"},
             "geometry": {"type": "Polygon", "coordinates": [[[104.9005, 11.50], [104.901, 11.50], [104.901, 11.5008], [104.9005, 11.5008], [104.9005, 11.50]]]}}
        ]});
        s.run("layer.addDataText", &json!({"fileName": "Parcels.geojson", "text": geojson.to_string()})).unwrap();
        let r = s.run("layout.parcelSheet", &json!({"layer": "Parcels"})).unwrap();
        assert_eq!(r["pages"], json!(2), "{r}");
        let li = r["layout"].as_u64().unwrap() as usize;
        let l = &s.project.layouts[li];
        let details = l.elements.iter().find(|e| e.name == "Details, left").unwrap();
        let rustgis_map::layout::ElementKind::Text { text, .. } = &details.kind else { panic!("not text") };
        let map = &s.project.maps[0];
        let shown = crate::render::layout::series_values(text, l, map);
        assert!(shown.contains("0286") && shown.contains("m²"), "{shown}");
        assert!(!shown.contains("[%"), "{shown}");
        // In Khmer, and a layer that isn't polygons refused.
        let r = s.run("layout.parcelSheet", &json!({"layer": "Parcels", "lang": "km"})).unwrap();
        assert!(r["elements"].as_array().is_some_and(|a| a.len() > 10));
        assert!(s.run("layout.parcelSheet", &json!({"layer": "Nothing"})).is_err());
    }
}
