//! Charts of a layer's attributes (the Chart Gallery): `chart.plot` draws one of the gallery's
//! kinds (distribution, correlation, ranking, part of a whole, evolution, flow, 3D) as a PNG, and
//! `chart.kinds` lists them with the fields each takes.

use base64::Engine;
use rustgis_render::plots::{self, PlotKind, PlotSpec, Stat};
use serde_json::{Value, json};

use super::{b, f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("chart.plot", "Chart", "Analyze › Charts", plot).roles(&[]).effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files)).view().params(
            r##"{"layer"?: name|id (default: the active one), "table"?: {"name", "heads": [text], "rows": [[text]]} (a table's rows instead of a layer's, as a sheet has them), "kind": "histogram"|"density"|"boxplot"|"violin"|"ridgeline"|"beeswarm"|"scatter"|"bubble"|"connectedScatter"|"density2d"|"heatmap"|"correlogram"|"bar"|"lollipop"|"circularBar"|"radar"|"parallel"|"wordcloud"|"table"|"groupedBar"|"stackedBar"|"pie"|"doughnut"|"treemap"|"waffle"|"dendrogram"|"circlePacking"|"line"|"area"|"stackedArea"|"stream"|"sankey"|"chord"|"arc"|"network"|"edgeBundling"|"qq"|"ecdf"|"contour"|"divergingBar"|"pyramid"|"marimekko"|"sunburst"|"icicle"|"tree"|"polarArea"|"slope"|"bump"|"calendar"|"horizon"|"gantt"|"surface3d"|"function3d"|"bars3d"|"histogram3d"|"scatter3d"|"path3d"|"ribbon3d"|"pie3d"|"pyramid3d"|"infographic3d"|"network3d"|"cylinders3d"|"cones3d"|"lollipops3d"|"stackedBars3d"|"donut3d"|"area3d"|"flowchart" (source and target name the boxes, group colours them; chart.kinds lists each with the fields it takes), "x"?: field, "y"?: field, "group"?: field, "size"?: field, "value"?: field, "label"?: field, "source"?: field, "target"?: field, "fields"?: [field] (compared: radar, parallel, correlogram, dendrogram, table), "statistic"?: "count"|"sum"|"mean"|"median"|"min"|"max" (what a category measures of value; default count, or sum with a value), "bins"?: 2..200 (histogram), "most"?: 1..200 (categories, features or places drawn, the rest gathered or left out; default 30), "title"?: text, "dark"?: bool, "palette"?: "okabe"|"greys"|"gallery"|"viridis"|"magma"|"set2"|"neon"|"earth"|"turbo", "turn"?: degrees (a 3D chart turned about its upright axis, default 35), "tilt"?: 0 to 90 degrees (seen from the side to from above, default 28), "mesh"?: bool (a surface's mesh, a scatter's fitted plane, a pie's slices apart; default true), "contours"?: bool (on the floor: contours, lines or a shadow; default true), "formula"?: text (function3d: of x, y, r, as sin(r)/r), "span"?: how far x and y go from 0 (function3d), "paper"?: bool (as journals ask: white, black axes, colours everyone can tell apart, no title, a fitted line's equation, R² and p), "xName"?: text, "yName"?: text (the axes' names with their units), "whiskers"?: "none"|"sd"|"se"|"ci" (on means: the standard deviation, standard error or 95% confidence interval; bar, groupedBar and line), "order"?: "auto"|"size"|"given"|"name" (the categories': years, months and numbers as they follow and others largest first; largest first; as in the rows; by name), "width"?: points (default 640), "height"?: points (default 420), "scale"?: pixels to the point 1..4 (default 2), "path"?: a .png file to write (desktop; without it the PNG comes back as base64)} → the chart: features left out for lacking a value, categories gathered past most, and a sample's size said; "words": what its caption has to say (n, what marks and whiskers are, a fitted line)"##,
        ),
        C::new("chart.kinds", "Chart Kinds", "Analyze › Charts", kinds).roles(&[]).effects(crate::policy::Effects::NONE).view().params("{}"),
    ]
}

fn kinds(_s: &mut Session, _p: &Value) -> CmdResult {
    let list: Vec<Value> = PlotKind::all()
        .map(|k| {
            let roles: Vec<Value> = k.roles().iter().map(|(r, needed, ty)| json!({"role": r.name(), "needed": needed, "type": match ty { '#' => "number", '@' => "category", _ => "any" }})).collect();
            json!({"kind": k.id(), "name": k.name(), "family": k.family(), "what": k.what(), "fields": roles})
        })
        .collect();
    Ok(json!({"kinds": list, "families": plots::FAMILIES}))
}

/// The spec `p` asks for.
pub fn spec_of(p: &Value) -> Result<PlotSpec, String> {
    let kind = ps(p, "kind").ok_or("which kind of chart: chart.kinds lists them")?;
    let kind = PlotKind::parse(kind).ok_or_else(|| format!("no chart kind '{kind}': chart.kinds lists them"))?;
    let mut s = PlotSpec::new(kind);
    let field = |k: &str| ps(p, k).filter(|v| !v.trim().is_empty()).map(str::to_string);
    s.x = field("x");
    s.y = field("y");
    s.group = field("group");
    s.size = field("size");
    s.value = field("value");
    s.label = field("label");
    s.source = field("source");
    s.target = field("target");
    s.fields = p
        .get("fields")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    if let Some(st) = ps(p, "statistic") {
        s.stat = Stat::parse(st).ok_or_else(|| format!("no statistic '{st}': count, sum, mean, median, min or max"))?;
    }
    if p.get("bins").is_some_and(|v| !v.is_null()) {
        s.bins = f(p, "bins").filter(|v| (2.0..=plots::MAX_BINS as f64).contains(v)).ok_or("bins is 2 to 200")? as usize;
    }
    if p.get("most").is_some_and(|v| !v.is_null()) {
        s.most = f(p, "most").filter(|v| (1.0..=200.0).contains(v)).ok_or("most is 1 to 200")? as usize;
    }
    s.title = ps(p, "title").map(str::to_string);
    s.dark = b(p, "dark").unwrap_or(false);
    if let Some(pal) = ps(p, "palette") {
        if !plots::PALETTES.iter().any(|(n, _)| n.eq_ignore_ascii_case(pal)) {
            return Err(format!("no palette '{pal}': okabe, greys, gallery, viridis, magma, set2, neon, earth or turbo"));
        }
        s.palette = pal.to_ascii_lowercase();
    }
    s.paper = b(p, "paper").unwrap_or(false);
    s.x_name = field("xName");
    s.y_name = field("yName");
    if let Some(o) = ps(p, "order") {
        s.order = plots::Order::parse(o).ok_or_else(|| format!("no order '{o}': auto, size, given or name"))?;
    }
    if let Some(w) = ps(p, "whiskers") {
        s.whisker = plots::Whisker::parse(w).ok_or_else(|| format!("no whiskers '{w}': none, sd, se or ci"))?;
    }
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    if given("turn") {
        s.turn = f(p, "turn").filter(|v| v.is_finite()).ok_or("turn is in degrees")?.rem_euclid(360.0);
    }
    if given("tilt") {
        s.tilt = f(p, "tilt").filter(|v| (0.0..=90.0).contains(v)).ok_or("tilt is 0 to 90 degrees")?;
    }
    s.mesh = b(p, "mesh").unwrap_or(true);
    s.contours = b(p, "contours").unwrap_or(true);
    if let Some(t) = ps(p, "formula") {
        plots::formula::Formula::read(t)?;
        s.formula = t.trim().to_string();
        // A ready one is drawn as far as it is made for.
        if let Some(ready) = plots::formula::READY.iter().find(|r| r.1 == s.formula) {
            s.span = ready.2;
        }
    }
    if given("span") {
        s.span = f(p, "span").filter(|v| (1e-6..=1e9).contains(v)).ok_or("span is how far x and y go from 0, above 0")?;
    }
    Ok(s)
}

/// A table given as text as features without shapes: its columns of numbers as numbers, those of
/// dates as dates.
pub fn table_data(t: &Value) -> Result<rustgis_data::Dataset, String> {
    use rustgis_data::{Dataset, Field, FieldType, GeometryType, Value as V};
    let text = |v: &Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string);
    let heads: Vec<String> = t["heads"].as_array().ok_or("table is {name, heads, rows}")?.iter().map(text).collect();
    let rows: Vec<Vec<String>> = t["rows"]
        .as_array()
        .ok_or("table is {name, heads, rows}")?
        .iter()
        .map(|r| r.as_array().into_iter().flatten().map(text).collect())
        .collect();
    let number = |c: &str| super::fromtable::number(c.trim_end_matches('%'));
    let numeric: Vec<bool> = (0..heads.len())
        .map(|i| {
            let mut some = false;
            // A few that aren't (n/a, a note) don't make a column text.
            let (mut yes, mut all) = (0usize, 0usize);
            for c in rows.iter().filter_map(|r| r.get(i)).map(|c| c.trim()).filter(|c| !c.is_empty()) {
                some = true;
                all += 1;
                yes += usize::from(number(c).is_some());
            }
            some && yes * 10 >= all * 8
        })
        .collect();
    let fields =
        heads.iter().zip(&numeric).map(|(h, n)| Field::new(h.clone(), if *n { FieldType::Double } else { FieldType::Text })).collect();
    let mut ds = Dataset::new(t["name"].as_str().unwrap_or("Table"), GeometryType::None, fields);
    for r in rows {
        let cells = numeric.iter().enumerate().map(|(i, n)| {
            let c = r.get(i).map_or("", |c| c.trim());
            match (c.is_empty(), n) {
                (true, _) => V::Null,
                (_, true) => number(c).map_or(V::Null, V::Float),
                _ => V::Text(c.to_string()),
            }
        });
        ds.push(None, cells.collect());
    }
    Ok(ds)
}

/// What a turning chart is drawn from where it isn't a layer of the project: its own table, or
/// nothing (a formula).
pub fn own_data(chart: &Value) -> Result<Option<rustgis_map::Layer>, String> {
    if ps(chart, "kind") == Some(PlotKind::Function3d.id()) {
        return Ok(Some(no_data()));
    }
    chart.get("table").filter(|t| !t.is_null()).map(|t| Ok(rustgis_map::Layer::new(0, table_data(t)?))).transpose()
}

/// `chart` turned `by` degrees further round, `w` × `h` points large at `ppp` pixels to the point.
pub fn turned(
    maps: &[rustgis_map::Map],
    own: Option<&rustgis_map::Layer>,
    chart: &Value,
    by: f64,
    (w, h, ppp): (f32, f32, f32),
) -> Result<rustgis_render::Pixmap, String> {
    let mut spec = spec_of(chart)?;
    spec.turn = (spec.turn + by).rem_euclid(360.0);
    let named = || {
        let name = ps(chart, "layer")?;
        maps.iter().flat_map(|m| &m.layers).find(|l| l.name == name)
    };
    let layer = own.or_else(named).ok_or("the chart's layer is no longer in the project")?;
    Ok(plots::picture(layer, &spec, w, h, ppp)?.0)
}

/// A layer of nothing, for a chart of a formula.
pub fn no_data() -> rustgis_map::Layer {
    rustgis_map::Layer::new(0, rustgis_data::Dataset::new("Formula", rustgis_data::GeometryType::None, Vec::new()))
}

fn plot(s: &mut Session, p: &Value) -> CmdResult {
    let spec = spec_of(p)?;
    let table = match p.get("table").filter(|t| !t.is_null()) {
        Some(t) => Some(rustgis_map::Layer::new(0, table_data(t)?)),
        // A formula's chart needs no data.
        None if spec.kind == PlotKind::Function3d => Some(no_data()),
        None => None,
    };
    let id = if table.is_some() { 0 } else { s.layer_id(p)? };
    let size = |k: &str, d: f64| -> Result<f32, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d as f32),
            Some(_) => {
                f(p, k).filter(|v| (100.0..=4000.0).contains(v)).map(|v| v as f32).ok_or_else(|| format!("{k} is 100 to 4000 points"))
            }
        }
    };
    let (w, h) = (size("width", 640.0)?, size("height", 420.0)?);
    let scale = match p.get("scale") {
        None | Some(Value::Null) => 2.0,
        Some(_) => f(p, "scale").filter(|v| (1.0..=4.0).contains(v)).ok_or("scale is 1 to 4")? as f32,
    };
    let layer = match &table {
        Some(l) => l,
        None => s.map().layer(id).ok_or("no such layer")?,
    };
    let name = layer.name.clone();
    let (pm, notes) = plots::picture(layer, &spec, w, h, scale)?;
    let png = pm.encode_png().map_err(|e| format!("the chart's PNG: {e}"))?;
    // Said, as anything left out is.
    if notes.skipped > 0 {
        s.notify(format!("Chart of '{name}': {} features left out, without the values it needs", notes.skipped), false);
    }
    if notes.gathered > 0 {
        s.notify(
            format!(
                "Chart of '{name}': {} categories or features past the {} drawn, gathered in Other or left out",
                notes.gathered, spec.most
            ),
            false,
        );
    }
    if notes.sampled {
        s.notify(format!("Chart of '{name}': drawn from a sample of {} features spread through the layer", notes.rows), false);
    }
    let mut out = json!({"kind": spec.kind.id(), "layer": name, "width": pm.width(), "height": pm.height(), "features": notes.rows, "skipped": notes.skipped, "gathered": notes.gathered, "sampled": notes.sampled, "words": notes.words});
    match ps(p, "path") {
        Some(path) => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                std::fs::write(path, &png).map_err(|e| format!("{path}: {e}"))?;
                out["path"] = json!(path);
            }
            #[cfg(target_arch = "wasm32")]
            return Err(format!("{path}: the browser saves a chart from the Chart Gallery's Save button"));
        }
        None => out["png"] = json!(base64::engine::general_purpose::STANDARD.encode(&png)),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;

    #[test]
    fn a_3d_chart_turns_on_its_page_and_a_papers_chart_says_what_it_is_of() {
        let mut s = Session::new(crate::Project::default());
        s.run("presentation.new", &json!({"name": "Talk"})).unwrap();
        let chart = json!({"kind": "function3d", "formula": "sin(r)/r"});
        let png = s.run("chart.plot", &json!({"kind": "function3d", "width": 200, "height": 100, "scale": 1})).unwrap()["png"].clone();
        let page = s.run("presentation.imagePage", &json!({"title": "Peaks", "image": png, "turning": chart})).unwrap()["page"].clone();
        assert!(s.run("presentation.imagePage", &json!({"image": png, "turning": {"kind": "bar"}})).is_err());
        let (html, _) = super::super::presentation::export_bytes(&mut s, 0, "html", 40.0).unwrap();
        let html = String::from_utf8(html).unwrap();
        assert_eq!((html.matches("class=\"step\"").count(), html.matches("data-round=\"20\"").count()), (60, 1));
        // One page of a PDF (after the title's); still once told to stand.
        assert_eq!(super::super::presentation::export_bytes(&mut s, 0, "pdf", 40.0).unwrap().1, 2);
        s.run("presentation.updatePage", &json!({"page": page, "turns": false, "round": 500})).unwrap();
        let (html, _) = super::super::presentation::export_bytes(&mut s, 0, "html", 40.0).unwrap();
        assert!(!String::from_utf8(html).unwrap().contains("class=\"step\""));
        let rows: Vec<_> =
            (0..20).map(|i| json!([if i % 2 == 0 { "A" } else { "B" }, i.to_string(), (2 * i + i % 3).to_string()])).collect();
        let table = json!({"name": "T", "heads": ["g", "x", "y"], "rows": rows});
        let r = s.run("chart.plot", &json!({"table": table, "kind": "scatter", "x": "x", "y": "y", "paper": true})).unwrap();
        assert!(r["words"][0] == "n = 20" && r["words"].to_string().contains("R² = "), "{}", r["words"]);
        let p = json!({"table": table, "kind": "bar", "x": "g", "value": "y", "statistic": "mean", "whiskers": "ci", "xName": "Area (ha)"});
        assert!(s.run("chart.plot", &p).unwrap()["words"].to_string().contains("95% confidence interval"));
        assert!(s.run("chart.plot", &json!({"table": table, "kind": "bar", "x": "g", "whiskers": "far"})).is_err());
    }
}
