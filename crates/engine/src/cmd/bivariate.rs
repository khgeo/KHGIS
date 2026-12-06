//! KHGIS: Bivariate Colors, as ArcGIS Pro's bivariate color symbology: two numeric fields, each
//! classed into a few classes, each feature coloured by its pair of classes from a square colour
//! grid, so where both are high, both low or one high and the other low shows at a glance. Kept as
//! a Unique Values renderer by an expression (each feature's class pair as `i-j`), so it draws,
//! saves, exports and lists in the legend as any other; the expression's no-data branch carries
//! the palette and method for Layer Styling. `layout.bivariateLegend` draws its square legend.

use std::collections::BTreeMap;

use rustgis_data::GeometryType;
use rustgis_map::color::Rgba;
use rustgis_map::symbology::{ClassMethod, Renderer, Symbol, class_breaks};
use serde_json::{Value, json};

use super::need_feature_layer;
use crate::{CmdResult, CommandSpec as C, Session};

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("layer.bivariate", "Bivariate Colors", "Style › Drawing", bivariate).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(need_feature_layer)
            .params(r#"{"layer"?, "field1": a numeric field (across the colour grid), "field2": a numeric field (up it), "classes"?: 2..5 (each field's; default 3), "method"?: "quantile" (default)|"equalInterval"|"naturalBreaks", "palette"?: "pinkBlue" (default)|"greenBlue"|"redBlue"|"purpleGold"} → each field's class bounds and the n × n colours; features with no value in either field are No data"#),
        C::new("layout.bivariateLegend", "Bivariate Legend", "Insert › Layout", bivariate_legend).roles(&[]).effects(crate::policy::Effects::NONE)
            .when(need_feature_layer)
            .params(r#"{"layout"?: name (default: the last layout), "layer"?: a layer drawn in Bivariate Colors (default: the active one), "x"?: mm, "y"?: mm (its top left; default 20, 20), "size"?: mm (the square's side; default 30)} → the elements added: the square of colours with each field's name and arrow along its sides"#),
    ]
}

/// The 3 × 3 palettes (Joshua Stevens' bivariate choropleth schemes), by row up field 2 (low to
/// high), each row across field 1 (low to high).
const PALETTES: &[(&str, [[&str; 3]; 3])] = &[
    ("pinkBlue", [["#e8e8e8", "#ace4e4", "#5ac8c8"], ["#dfb0d6", "#a5add3", "#5698b9"], ["#be64ac", "#8c62aa", "#3b4994"]]),
    ("greenBlue", [["#e8e8e8", "#b8d6be", "#73ae80"], ["#b5c0da", "#90b2b3", "#5a9178"], ["#6c83b5", "#567994", "#2a5a5b"]]),
    ("redBlue", [["#e8e8e8", "#e4acac", "#c85a5a"], ["#b0d5df", "#ad9ea5", "#985356"], ["#64acbe", "#627f8c", "#574249"]]),
    ("purpleGold", [["#e8e8e8", "#e4d9ac", "#c8b35a"], ["#cbb8d7", "#c8ada0", "#af8e53"], ["#9972af", "#976b82", "#804d36"]]),
];

/// The palettes' names, for Layer Styling.
pub fn palette_names() -> Vec<&'static str> {
    PALETTES.iter().map(|p| p.0).collect()
}

/// The start of the no-data branch, which carries the palette and method.
const MARK: &str = "bivariate:";

fn hex(h: &str) -> Rgba {
    Rgba::from_hex(h).unwrap_or(Rgba::rgb(200, 200, 200))
}

/// The colour of class `i` of field 1 and `j` of field 2, of `n` each: the palette's grid read
/// between its cells (bilinearly), so 2, 4 or 5 classes keep its corners.
pub fn colour(palette: &str, i: usize, j: usize, n: usize) -> Rgba {
    const GREY: [[&str; 3]; 3] = [["#cccccc"; 3]; 3];
    let grid = PALETTES.iter().find(|p| p.0 == palette).or_else(|| PALETTES.first()).map_or(GREY, |p| p.1);
    let at = |k: usize| if n <= 1 { 0.0 } else { k as f32 * 2.0 / (n - 1) as f32 };
    let (u, v) = (at(i), at(j));
    let (i0, j0) = ((u.floor() as usize).min(1), (v.floor() as usize).min(1));
    let (fu, fv) = (u - i0 as f32, v - j0 as f32);
    let c = |jj: usize, ii: usize| grid.get(jj).and_then(|r| r.get(ii)).map_or(Rgba::rgb(200, 200, 200), |h| hex(h));
    let mix = |a: Rgba, b: Rgba, t: f32| {
        let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
        Rgba::rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    };
    let low = mix(c(j0, i0), c(j0, i0 + 1), fu);
    let high = mix(c(j0 + 1, i0), c(j0 + 1, i0 + 1), fu);
    mix(low, high, fv)
}

/// Each class's name along a field, low to high.
pub fn level_names(n: usize) -> Vec<&'static str> {
    match n {
        2 => vec!["Low", "High"],
        3 => vec!["Low", "Medium", "High"],
        4 => vec!["Low", "Lower middle", "Upper middle", "High"],
        _ => vec!["Lowest", "Low", "Medium", "High", "Highest"],
    }
}

/// A Bivariate Colors renderer as its expression says: the two fields, the classes along each,
/// the palette and the method.
#[derive(Clone, Debug, PartialEq)]
pub struct Bivariate {
    pub field1: String,
    pub field2: String,
    pub classes: usize,
    pub palette: String,
    pub method: String,
}

/// The Bivariate Colors a Unique Values expression is, if it is one (`classes` its class values).
pub fn read(expression: &str, classes: usize) -> Option<Bivariate> {
    let rest = expression.strip_prefix("CASE WHEN ")?;
    let (f1, rest) = quoted(rest)?;
    let rest = rest.strip_prefix(" IS NULL OR ")?;
    let (f2, rest) = quoted(rest)?;
    let rest = rest.strip_prefix(" IS NULL THEN '")?.strip_prefix(MARK)?;
    let end = rest.find('\'')?;
    let mut parts = rest.get(..end)?.split(':');
    let (palette, method, n) = (parts.next()?, parts.next()?, parts.next()?.parse::<usize>().ok()?);
    ((2..=5).contains(&n) && classes == n * n).then(|| Bivariate {
        field1: f1,
        field2: f2,
        classes: n,
        palette: palette.to_string(),
        method: method.to_string(),
    })
}

/// A field name quoted as the expression quotes it, and what follows.
fn quoted(s: &str) -> Option<(String, &str)> {
    let mut chars = s.strip_prefix('"')?.char_indices().peekable();
    let mut name = String::new();
    while let Some((i, c)) = chars.next() {
        if c == '"' {
            if chars.peek().is_some_and(|(_, n)| *n == '"') {
                chars.next();
                name.push('"');
                continue;
            }
            return Some((name, s.get(i + 2..)?));
        }
        name.push(c);
    }
    None
}

fn quote(f: &str) -> String {
    format!("\"{}\"", f.replace('"', "\"\""))
}

/// The expression: the no-data branch with its mark, then each field's class (1 to n) by its upper
/// bounds, joined as `i-j`.
fn expression(b: &Bivariate, bounds1: &[f64], bounds2: &[f64]) -> String {
    let class = |f: &str, bounds: &[f64]| {
        let mut out = String::from("CASE");
        for (k, v) in bounds.iter().take(bounds.len().saturating_sub(1)).enumerate() {
            out.push_str(&format!(" WHEN {} <= {v} THEN '{}'", quote(f), k + 1));
        }
        out.push_str(&format!(" ELSE '{}' END", bounds.len().max(1)));
        out
    };
    format!(
        "CASE WHEN {} IS NULL OR {} IS NULL THEN '{MARK}{}:{}:{}' ELSE concat({}, '-', {}) END",
        quote(&b.field1),
        quote(&b.field2),
        b.palette,
        b.method,
        b.classes,
        class(&b.field1, bounds1),
        class(&b.field2, bounds2)
    )
}

/// `layer.bivariate`.
fn bivariate(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.graphics || l.is_raster() {
        return Err("Bivariate Colors draws a feature layer".into());
    }
    let ds = &l.dataset;
    let field = |k: &str| -> Result<(String, usize), String> {
        let name = p.get(k).and_then(Value::as_str).ok_or_else(|| format!("{k} is a numeric field's name"))?;
        let (i, f) = ds
            .fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| format!("no field {name} on {}", l.name))?;
        if !f.ty.is_numeric() {
            return Err(format!("{} isn't a number field", f.name));
        }
        Ok((f.name.clone(), i))
    };
    let ((f1, i1), (f2, i2)) = (field("field1")?, field("field2")?);
    if f1 == f2 {
        return Err("field1 and field2 are two different fields".into());
    }
    let n = match p.get("classes") {
        None | Some(Value::Null) => 3,
        Some(v) => v.as_u64().filter(|n| (2..=5).contains(n)).ok_or("classes is 2 to 5")? as usize,
    };
    let (method, method_name) = match p.get("method").and_then(Value::as_str).unwrap_or("quantile") {
        "quantile" => (ClassMethod::Quantile, "quantile"),
        "equalInterval" => (ClassMethod::EqualInterval, "equalInterval"),
        "naturalBreaks" => (ClassMethod::NaturalBreaks, "naturalBreaks"),
        other => return Err(format!("method is quantile, equalInterval or naturalBreaks, not '{other}'")),
    };
    let palette = p.get("palette").and_then(Value::as_str).unwrap_or("pinkBlue");
    if !PALETTES.iter().any(|x| x.0 == palette) {
        return Err(format!("palette is one of {}", palette_names().join(", ")));
    }
    // Each field's numbers, sorted, and its class bounds.
    let mut skipped = 0usize;
    let mut numbers = |fi: usize| -> Vec<f64> {
        let mut v: Vec<f64> = Vec::new();
        for row in 0..ds.features.len() {
            match ds.features.value(row, fi).as_f64().filter(|x| x.is_finite()) {
                Some(x) => v.push(x),
                None => skipped += 1,
            }
        }
        v.sort_by(f64::total_cmp);
        v
    };
    let (v1, v2) = (numbers(i1), numbers(i2));
    if v1.is_empty() || v2.is_empty() {
        return Err(format!("{} has no numbers in {}", l.name, if v1.is_empty() { &f1 } else { &f2 }));
    }
    let (b1, b2) = (class_breaks(&v1, n, method), class_breaks(&v2, n, method));
    let b = Bivariate { field1: f1.clone(), field2: f2.clone(), classes: n, palette: palette.to_string(), method: method_name.to_string() };
    let expr = expression(&b, &b1, &b2);
    rustgis_data::query::parse_fields(&expr, ds).map_err(|e| format!("the classes' expression doesn't read: {e}"))?;
    let g = l.geometry_type();
    let base = l.symbol(0);
    let names = level_names(n);
    let mut classes: Vec<(String, Symbol)> = Vec::new();
    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    let mut colours = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let key = format!("{}-{}", i + 1, j + 1);
            let c = colour(palette, i, j, n);
            let mut sym = base.with_fill(c, g);
            if g == GeometryType::Polygon {
                sym.fill = c;
            }
            classes.push((key.clone(), sym));
            labels.insert(key, format!("{f1}: {} · {f2}: {}", names.get(i).unwrap_or(&""), names.get(j).unwrap_or(&"")));
            colours.push(c.hex());
        }
    }
    let no_data = Rgba::rgb(0xCC, 0xCC, 0xCC);
    let mut other = base.with_fill(no_data, g);
    if g == GeometryType::Polygon {
        other.fill = no_data;
    }
    let renderer = Renderer::Unique {
        field: String::new(),
        classes,
        other,
        ramp: Default::default(),
        class_labels: labels,
        other_label: Some("No data".into()),
        class_strokes: BTreeMap::new(),
        other_strokes: Vec::new(),
        class_fills: BTreeMap::new(),
        other_fills: Vec::new(),
        expression: Some(expr),
        keep_order: true,
    };
    let name = l.name.clone();
    super::layer::with(s, p, |l| {
        l.renderer = renderer;
        l.hidden_classes = Default::default();
    })?;
    if skipped > 0 {
        s.notify(format!("{name}: {skipped} value(s) not numbers, drawn as No data"), false);
    }
    Ok(
        json!({"field1": f1, "field2": f2, "classes": n, "breaks1": b1, "breaks2": b2, "palette": palette, "method": method_name, "colours": colours}),
    )
}

/// `layout.bivariateLegend`.
fn bivariate_legend(s: &mut Session, p: &Value) -> CmdResult {
    let layout = match p.get("layout").and_then(Value::as_str) {
        Some(n) => s
            .project
            .layouts
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(n))
            .map(|l| l.name.clone())
            .ok_or_else(|| format!("no layout {n}"))?,
        None => s.project.layouts.last().map(|l| l.name.clone()).ok_or("make a layout first")?,
    };
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let (expr, n_classes, colours) = match &l.renderer {
        Renderer::Unique { expression: Some(e), classes, .. } => (
            e.clone(),
            classes.len(),
            classes.iter().map(|(k, sym)| (k.clone(), sym.shown_colour(l.geometry_type()).unwrap_or(sym.fill))).collect::<Vec<_>>(),
        ),
        _ => return Err(format!("{} isn't drawn in Bivariate Colors", l.name)),
    };
    let b = read(&expr, n_classes).ok_or_else(|| format!("{} isn't drawn in Bivariate Colors", l.name))?;
    let num = |k: &str, d: f64, lo: f64, hi: f64| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(d, |v| v.clamp(lo, hi));
    let (x, y, size) = (num("x", 20.0, 0.0, 5000.0), num("y", 20.0, 0.0, 5000.0), num("size", 30.0, 8.0, 500.0));
    let n = b.classes;
    let cell = size / n as f64;
    let mut added = 0;
    let mut add = |s: &mut Session, mut q: Value| -> Result<(), String> {
        q["layout"] = json!(layout);
        s.run("layout.addElement", &q)?;
        added += 1;
        Ok(())
    };
    // The square: field 1 across to the right, field 2 up.
    for (key, c) in &colours {
        let mut ij = key.split('-').filter_map(|v| v.parse::<usize>().ok());
        let (Some(i), Some(j)) = (ij.next(), ij.next()) else { continue };
        if i == 0 || j == 0 || i > n || j > n {
            continue;
        }
        let (cx, cy) = (x + (i - 1) as f64 * cell, y + (n - j) as f64 * cell);
        add(
            s,
            json!({"kind": "rectangle", "x": cx, "y": cy, "w": cell, "h": cell, "fill": format!("{}FF", c.hex()), "color": "#FFFFFFFF", "width": 0.5}),
        )?;
    }
    let pt = (size / 5.0).clamp(6.0, 14.0);
    add(
        s,
        json!({"kind": "text", "text": format!("{} →", b.field1), "x": x, "y": y + size + 1.0, "w": size, "h": pt * 0.5, "size": pt, "align": "center", "bold": true}),
    )?;
    add(
        s,
        json!({"kind": "text", "text": format!("{} →", b.field2), "x": x - size / 2.0 - pt * 0.45, "y": y + size / 2.0 - pt * 0.25, "w": size, "h": pt * 0.5, "size": pt, "align": "center", "bold": true, "rotation": -90}),
    )?;
    Ok(json!({"layout": layout, "elements": added}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_keeps_its_corners_at_any_size() {
        for n in 2..=5 {
            assert_eq!(colour("pinkBlue", 0, 0, n), hex("#e8e8e8"));
            assert_eq!(colour("pinkBlue", n - 1, n - 1, n), hex("#3b4994"));
            assert_eq!(colour("pinkBlue", n - 1, 0, n), hex("#5ac8c8"));
            assert_eq!(colour("pinkBlue", 0, n - 1, n), hex("#be64ac"));
        }
        assert_eq!(colour("redBlue", 1, 1, 3), hex("#ad9ea5"));
    }

    #[test]
    fn its_expression_reads_back() {
        let b = Bivariate {
            field1: "pop \"x\"".into(),
            field2: "rain".into(),
            classes: 3,
            palette: "greenBlue".into(),
            method: "quantile".into(),
        };
        let e = expression(&b, &[1.0, 2.0, 3.0], &[10.0, 20.0, 30.0]);
        assert_eq!(read(&e, 9), Some(b));
        assert_eq!(read(&e, 4), None, "nine classes for three each way");
        assert_eq!(read("CASE WHEN (\"a\" > 1) THEN 'x' END", 9), None);
    }
}
