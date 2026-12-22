//! Cells on a layout: `layout.addCells` and `layout.setCells`, a PivotTable or a range of the
//! Spreadsheet as a table or chart. The cells are given as text and kept with the layout; the app
//! fills them again as their source changes.

use rustgis_map::layout::{Cells, CellsShow, ElementKind};
use serde_json::{Value, json};

use super::*;

/// The rows `v` gives: lists of texts, numbers, true or false, and null for a blank.
fn rows_of(v: &Value) -> Result<Vec<Vec<String>>, String> {
    let bad = || "rows is a list of rows, each a list of texts and numbers, the header first".to_string();
    let cell = |c: &Value| match c {
        Value::Null => Ok(String::new()),
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        _ => Err(bad()),
    };
    v.as_array().ok_or_else(bad)?.iter().map(|r| r.as_array().ok_or_else(bad)?.iter().map(cell).collect()).collect()
}

/// `base` with the options `p` gives.
fn options(p: &Value, base: Cells) -> Result<Cells, String> {
    let mut c = base;
    let given = |k: &str| p.get(k).filter(|v| !v.is_null());
    if let Some(v) = given("show") {
        c.show = v.as_str().and_then(CellsShow::from_code).ok_or("show is table, columns, bars, line or pie")?;
    }
    for (k, most, to) in [("source", 300, &mut c.source), ("title", 300, &mut c.title)] {
        if let Some(v) = given(k) {
            *to = v.as_str().ok_or_else(|| format!("{k} is a text"))?.trim().chars().take(most).collect();
        }
    }
    for (k, to) in [
        ("frozen", &mut c.frozen),
        ("header", &mut c.header),
        ("total", &mut c.total),
        ("stripes", &mut c.stripes),
        ("values", &mut c.values),
        ("stacked", &mut c.stacked),
    ] {
        if let Some(v) = given(k) {
            *to = v.as_bool().ok_or_else(|| format!("{k} is true or false"))?;
        }
    }
    if let Some(v) = given("totalColumns") {
        c.total_columns = v.as_u64().filter(|n| *n <= 40).ok_or("totalColumns is a number of columns, 0 to 40")? as usize;
    }
    if let Some(v) = given("textSize") {
        c.text_size = v.as_f64().filter(|v| v.is_finite() && *v > 0.0).ok_or("textSize is a size in points")?;
    }
    match p.get("decimals") {
        None => {}
        Some(Value::Null) => c.decimals = None,
        Some(v) => c.decimals = Some(v.as_u64().filter(|n| *n <= 6).ok_or("decimals is 0 to 6, or null for as they are")? as u8),
    }
    c.accent = color(p, "accent", c.accent)?;
    match p.get("color") {
        None => {}
        Some(Value::Null) => c.color = None,
        Some(_) => c.color = Some(color(p, "color", Rgba::rgb(0x22, 0x22, 0x22))?),
    }
    if let Some(v) = given("rows") {
        c.fill(rows_of(v)?);
    }
    c.clamp();
    Ok(c)
}

/// A notice for the rows a table doesn't keep.
fn say_left_out(s: &mut Session, c: &Cells) {
    if c.left_out > 0 {
        let most = rustgis_map::layout::MAX_CELL_ROWS;
        s.notify(format!("The layout keeps {most} rows of the cells: {} more were left out", c.left_out), false);
    }
}

pub(in crate::cmd::layout) fn add_cells(s: &mut Session, p: &Value) -> CmdResult {
    let c = options(p, Cells::default())?;
    if c.rows.is_empty() {
        return Err("rows is required: the cells, the header first".into());
    }
    let l = active(s, p)?;
    // As tall as its rows, to half the page; a chart half as tall as it is wide.
    let columns = c.rows.iter().map(Vec::len).max().unwrap_or(1);
    let line = c.text_size * 1.7 * 1.33 / rustgis_map::layout::PT_PER_MM;
    let wide = (l.width * 0.4).max(40.0).min((columns as f64 * 32.0).max(60.0));
    let lines = c.rows.len() as f64 + if c.title.is_empty() { 0.3 } else { 1.8 };
    let (w0, h0) = if c.show == CellsShow::Table { (wide, (line * lines).min(l.height * 0.5)) } else { (l.width * 0.4, l.width * 0.25) };
    let at = |k: &str, d: f64| match p.get(k).filter(|v| !v.is_null()) {
        None => Ok(d),
        Some(v) => v.as_f64().filter(|v| v.is_finite() && v.abs() <= 5000.0).ok_or_else(|| format!("{k} is a number of millimetres")),
    };
    let (w, h) = (at("w", w0)?, at("h", h0)?);
    if w <= 0.0 || h <= 0.0 {
        return Err("w and h are above 0 mm".into());
    }
    let rect = (at("x", ((l.width - w) / 2.0).max(0.0))?, at("y", ((l.height - h) / 2.0).max(0.0))?, w, h);
    room(l, 1)?;
    let name = if c.title.is_empty() { c.show.label().to_string() } else { c.title.clone() };
    let id = l.add(&name, rect, ElementKind::Cells(c.clone()));
    // On white, so it reads over a map; its properties take the background away.
    if let (Some(e), Ok(b)) = (l.element_mut(id), serde_json::from_value::<rustgis_map::layout::Background>(json!({}))) {
        e.background = Some(b);
    }
    say_left_out(s, &c);
    Ok(json!({"element": id}))
}

pub(in crate::cmd::layout) fn set_cells(s: &mut Session, p: &Value) -> CmdResult {
    let id = element_id(p)?;
    let l = active(s, p)?;
    unlocked(l, id)?;
    let e = l.element_mut(id).ok_or_else(|| format!("no element {id}"))?;
    let ElementKind::Cells(base) = &e.kind else { return Err(format!("'{}' isn't a table or chart of cells", e.name)) };
    let c = options(p, base.clone())?;
    e.kind = ElementKind::Cells(c.clone());
    if p.get("rows").is_some() {
        say_left_out(s, &c);
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{Project, Session};

    fn page(s: &mut Session) -> rustgis_render::Pixmap {
        crate::render::layout::render(&s.project.layouts[0], &mut s.project.maps, 96.0, &Default::default()).unwrap()
    }

    /// How many pixels of the box (mm) are close to a colour.
    fn count(p: &rustgis_render::Pixmap, (x, y, w, h): (f64, f64, f64, f64), c: [u8; 3]) -> usize {
        let k = 96.0 / 25.4;
        let mut n = 0;
        for py in (y * k) as u32..((y + h) * k) as u32 {
            for px in (x * k) as u32..((x + w) * k) as u32 {
                let q = p.pixel(px, py).unwrap();
                n += usize::from([q.red(), q.green(), q.blue()].iter().zip(c).all(|(a, b)| a.abs_diff(b) < 12));
            }
        }
        n
    }

    #[test]
    fn cells_are_drawn_as_a_table_and_as_each_chart() {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        let rows = json!([["Province", "Rice", "Maize"], ["Takeo", "1,200", 300], ["Kampot", 600, null], ["Total", "1,800", 300]]);
        let place = (20.0, 20.0, 80.0, 50.0);
        let r = s
            .run(
                "layout.addCells",
                &json!({"rows": rows, "total": true, "title": "Area", "accent": "#0000FF", "x": 20, "y": 20, "w": 80, "h": 50}),
            )
            .unwrap();
        let id = r["element"].clone();
        let blue = [0, 0, 255];
        let head = count(&page(&mut s), place, blue);
        assert!(head > 1500, "a header across the box: {head}");
        for show in ["columns", "bars", "line", "pie"] {
            s.run("layout.setCells", &json!({"element": id, "show": show})).unwrap();
            let p = page(&mut s);
            assert!(count(&p, place, blue) > 60, "{show}: the first series");
            let ink =
                p.pixels().iter().enumerate().filter(|(i, q)| i % p.width() as usize > (102.0 * 96.0 / 25.4) as usize && q.red() < 250);
            assert_eq!(ink.count(), 0, "{show}: inside its box");
        }
        // Twice as tall for Takeo as for Kampot: its column has twice the pixels.
        s.run("layout.setCells", &json!({"element": id, "show": "columns", "values": false, "rows": [["P", "A"], ["x", 100], ["y", 50]], "total": false, "title": ""})).unwrap();
        let p = page(&mut s);
        let (a, b) = (count(&p, (20.0, 20.0, 44.0, 50.0), blue), count(&p, (64.0, 20.0, 36.0, 50.0), blue));
        assert!((1.7..2.3).contains(&(a as f64 / b as f64)), "{a} {b}");
        for bad in [json!({"show": "radar"}), json!({"rows": "a"}), json!({"rows": [1]}), json!({"decimals": 9}), json!({"accent": "blue"})]
        {
            let mut q = bad.clone();
            q["element"] = id.clone();
            assert!(s.run("layout.setCells", &q).is_err(), "{bad}");
        }
        assert!(s.run("layout.addCells", &json!({"rows": []})).is_err());
    }
}
