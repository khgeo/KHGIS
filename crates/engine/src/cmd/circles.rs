//! Graduated Circles (`layer.circles`): a point layer drawn as circles that grow class by class
//! (populations, counts, amounts), each class one circle size a step wider than the last, all the same colours, hollow by
//! default, as a classic proportional-circle map's legend shows them: nested on one base, each
//! led to its range. The Layers pane draws such a layer's legend nested; a layout's legend does
//! with its "Nested on one base" sizes.
//!
//! Made of the commands a user would run by hand (Graduated classes with typed bounds, circle
//! markers, each class's size and colours), so Undo, saving and every surface take it as they
//! take those.

use serde_json::{Value, json};

use super::{f, ps};
use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![C::new("layer.circles", "Graduated Circles", "Style › Drawing", circles).roles(&[]).effects(crate::policy::Effects::NONE).params(
        r##"{"layer"?, "field": numeric field name, "breaks"?: [numbers] (the classes' upper bounds, ascending; default the 1, 3, 10, 30, 100… steps below the field's largest value, so classes read 1 – 30, 30 – 100 … > 10,000), "minSize"?: points (the smallest class's circle, default 4), "maxSize"?: points (the largest's, default 36), "fill"?: "#RRGGBB"|"#RRGGBBAA"|null (default null: hollow), "outline"?: "#RRGGBB" (default #222222), "outlineWidth"?: points (default 0.8)}"##,
    )]
}

/// The bounds 1, 3, 10, 30, 100… (each about three times the last) below `max`, at most 6 (seven
/// classes, as a printed proportional-circle legend has), the largest kept: the steps a proportional-circle legend reads well in.
pub(crate) fn nice_breaks(min: f64, max: f64) -> Vec<f64> {
    if !(max.is_finite() && max > 0.0) {
        return Vec::new();
    }
    let mut steps = Vec::new();
    let mut p = 1.0_f64;
    while p < max && steps.len() < 40 {
        for m in [1.0, 3.0] {
            let b = p * m;
            if b > min.max(0.0) && b < max {
                steps.push(b);
            }
        }
        p *= 10.0;
    }
    // At most 6 bounds: the largest ones, where the circles differ most.
    let skip = steps.len().saturating_sub(6);
    steps.into_iter().skip(skip).collect()
}

/// A circle's size for class `k` of `n`, from `min` to `max` points in even steps: each class's
/// circle a step wider than the last, so the nested legend keeps them apart (growing by area, the
/// larger classes crowd together).
pub(crate) fn class_size(k: usize, n: usize, min: f64, max: f64) -> f64 {
    if n <= 1 {
        return max;
    }
    let t = k as f64 / (n - 1) as f64;
    min + t * (max - min)
}

fn circles(s: &mut Session, p: &Value) -> CmdResult {
    let field = ps(p, "field").ok_or("give field: a numeric field")?;
    let layer = s.layer_id(p)?;
    let (name, range) = {
        let l = s.map().layer(layer).ok_or("no layer")?;
        if l.geometry_type() != rustgis_data::GeometryType::Point {
            return Err(format!("'{}' isn't a point layer: Graduated Circles draws points", l.name));
        }
        let i = l.dataset.field_index(field).ok_or_else(|| format!("'{}' has no field '{field}'", l.name))?;
        if !l.dataset.fields.get(i).is_some_and(|f| f.ty.is_numeric()) {
            return Err(format!("'{field}' isn't a numeric field"));
        }
        (l.name.clone(), l.dataset.numeric_range(i, &[]))
    };
    let breaks: Vec<f64> = match p.get("breaks") {
        Some(Value::Array(a)) => {
            let b: Vec<f64> = a.iter().filter_map(Value::as_f64).filter(|v| v.is_finite()).collect();
            if b.is_empty() || b.windows(2).any(|w| w[0] >= w[1]) {
                return Err("breaks are numbers, ascending".into());
            }
            b
        }
        Some(_) => return Err("breaks are a list of numbers".into()),
        None => {
            let (lo, hi) = range.ok_or_else(|| format!("'{field}' has no numbers to class"))?;
            let b = nice_breaks(lo, hi);
            if b.is_empty() { vec![hi] } else { b }
        }
    };
    let min = f(p, "minSize").unwrap_or(4.0).clamp(1.0, 200.0);
    let max = f(p, "maxSize").unwrap_or(36.0).clamp(min, 400.0);
    let fill = match p.get("fill") {
        None | Some(Value::Null) => "#FFFFFF00".to_string(),
        Some(Value::String(c)) => c.clone(),
        Some(_) => return Err("fill is \"#RRGGBB\", \"#RRGGBBAA\" or null".into()),
    };
    let outline = ps(p, "outline").unwrap_or("#222222");
    let width = f(p, "outlineWidth").unwrap_or(0.8).clamp(0.0, 20.0);

    s.run("layer.symbology", &json!({"layer": name, "type": "graduated", "field": field, "method": "manual", "breaks": breaks}))?;
    s.run("layer.marker", &json!({"layer": name, "shape": "circle"}))?;
    let n = match &s.map().layer(layer).ok_or("no layer")?.renderer {
        rustgis_map::Renderer::Graduated { symbols, .. } => symbols.len(),
        _ => return Err("the classes didn't take".into()),
    };
    for k in 0..n {
        let size = (class_size(k, n, min, max) * 10.0).round() / 10.0;
        s.run(
            "layer.classStyle",
            &json!({"layer": name, "index": k, "color": fill, "outline": outline, "outlineWidth": width, "size": size}),
        )?;
    }
    Ok(json!({"layer": name, "classes": n, "breaks": breaks}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_step_by_about_three() {
        assert_eq!(nice_breaks(1.0, 25_000.0), vec![30.0, 100.0, 300.0, 1000.0, 3000.0, 10_000.0]);
        assert_eq!(nice_breaks(0.0, 50.0), vec![1.0, 3.0, 10.0, 30.0]);
        assert!(nice_breaks(0.0, 0.0).is_empty());
        // Even steps: the middle class's circle is halfway.
        assert!((class_size(1, 3, 4.0, 36.0) - 20.0).abs() < 1e-9);
        assert!((class_size(0, 3, 4.0, 36.0) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_point_layer_gets_hollow_circles_by_class() {
        let mut s = crate::Session::new(crate::sample::world_project());
        let r = s.run("layer.circles", &json!({"layer": "Cities", "field": "pop_max"})).unwrap();
        let n = r["classes"].as_u64().unwrap() as usize;
        assert!(n >= 3, "{r}");
        let l = s.map().layer_by_name("Cities").unwrap();
        let rustgis_map::Renderer::Graduated { symbols, .. } = &l.renderer else { panic!("{:?}", l.renderer.kind_label()) };
        assert!(symbols.windows(2).all(|w| w[0].size < w[1].size), "sizes grow");
        assert!(symbols.iter().all(|y| y.fill.0[3] == 0 && y.marker == rustgis_map::symbology::Marker::Circle));
        // A polygon layer is refused, with why.
        assert!(s.run("layer.circles", &json!({"layer": "Countries", "field": "pop_est"})).unwrap_err().contains("point"));
    }
}
