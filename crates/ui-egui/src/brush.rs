//! A polygon's Fill style, as QGIS's Simple Fill names its brushes: Solid, No Brush, the hatches
//! (Horizontal, Vertical, Cross, B Diagonal, F Diagonal, Diagonal X) and the dense dot screens.
//! Each is a stack of fills (`layer.fillLayers`) in the feature's own colour, so it follows the
//! classes; No Brush is the layer's No Fill, or for one class a clear fill.

use egui::Ui;
use rustgis_engine::map::Layer;
use rustgis_engine::map::fills::{FillLayer, FillPattern};
use serde_json::{Value, json};

use crate::RustGisApp;

/// The brushes, in QGIS's order.
pub(crate) const BRUSHES: [&str; 15] = [
    "Solid",
    "No Brush",
    "Horizontal",
    "Vertical",
    "Cross",
    "B Diagonal",
    "F Diagonal",
    "Diagonal X",
    "Dense 1",
    "Dense 2",
    "Dense 3",
    "Dense 4",
    "Dense 5",
    "Dense 6",
    "Dense 7",
];

/// A hatch's lines apart and wide (points).
const HATCH_SPACING: f64 = 4.5;
const HATCH_WIDTH: f64 = 0.5;
/// The dense screens' dots apart (points), and each one's size: Dense 1 nearly solid, Dense 7
/// a few specks.
const DOT_SPACING: f64 = 2.4;
const DOT_SIZES: [f64; 7] = [2.6, 2.2, 1.8, 1.4, 1.0, 0.7, 0.45];

/// The hatches' angles (degrees anticlockwise from east) by brush.
fn angles(brush: usize) -> &'static [f64] {
    match brush {
        2 => &[0.0],
        3 => &[90.0],
        4 => &[0.0, 90.0],
        5 => &[135.0],
        6 => &[45.0],
        7 => &[45.0, 135.0],
        _ => &[],
    }
}

/// `layer.fillLayers`' fills for a brush other than No Brush; `None` for No Brush.
pub(crate) fn fills(brush: usize) -> Option<Vec<Value>> {
    match brush {
        0 => Some(Vec::new()),
        1 => None,
        2..=7 => Some(
            angles(brush)
                .iter()
                .map(|a| json!({"color": null, "pattern": "hatch", "angle": a, "spacing": HATCH_SPACING, "width": HATCH_WIDTH}))
                .collect(),
        ),
        _ => {
            let size = DOT_SIZES.get(brush.saturating_sub(8)).copied().unwrap_or(1.0);
            Some(vec![json!({"color": null, "pattern": "dots", "marker": "circle", "size": size, "spacing": DOT_SPACING})])
        }
    }
}

/// The brush a stack of fills is, if it is one of them (`clear`: a class's No Brush, a fill
/// that draws nothing, counts).
pub(crate) fn of(fills: &[FillLayer]) -> Option<usize> {
    if fills.is_empty() {
        return Some(0);
    }
    if let [one] = fills
        && one.pattern == FillPattern::Solid
        && one.color.is_some_and(|c| c.a() == 0)
    {
        return Some(1);
    }
    if fills.iter().all(|f| f.color.is_none() && matches!(f.pattern, FillPattern::Hatch { .. })) {
        let mut got: Vec<f64> = fills
            .iter()
            .filter_map(|f| match f.pattern {
                FillPattern::Hatch { angle, .. } => Some((f64::from(angle).rem_euclid(180.0) * 10.0).round() / 10.0),
                _ => None,
            })
            .collect();
        got.sort_by(f64::total_cmp);
        return (2..=7).find(|b| angles(*b) == got.as_slice());
    }
    if let [one] = fills
        && one.color.is_none()
        && let FillPattern::Dots { size, .. } = one.pattern
    {
        let i = DOT_SIZES
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - f64::from(size)).abs().total_cmp(&(b.1 - f64::from(size)).abs()))
            .map_or(0, |(i, _)| i);
        return Some(8 + i);
    }
    None
}

/// The layer's own brush: No Brush under No Fill, else its fills' (`None`: fills of its own
/// making, which the symbol layers' tree shows).
pub(crate) fn of_layer(l: &Layer) -> Option<usize> {
    if l.no_fill.is_some() { Some(1) } else { of(&l.fill_layers) }
}

/// The Fill style combo: the brush picked, if one was.
pub(crate) fn combo(ui: &mut Ui, salt: egui::IdSalt, current: Option<usize>, labelled_by: Option<egui::Id>) -> Option<usize> {
    let shown = current.and_then(|i| BRUSHES.get(i)).map_or_else(|| tl!("Custom (symbol layers)").to_string(), |b| tl!(b).to_string());
    let mut picked = None;
    let r = egui::ComboBox::from_id_salt(salt).selected_text(shown).width(150.0).height(420.0).show_ui(ui, |ui| {
        for (i, b) in BRUSHES.iter().enumerate() {
            if ui.selectable_label(current == Some(i), tl!(b)).clicked() && current != Some(i) {
                picked = Some(i);
            }
        }
    });
    if let Some(id) = labelled_by {
        let _ = r.response.labelled_by(id);
    }
    picked
}

/// Puts brush `brush` on the active layer: No Brush as No Fill, the others (No Fill first taken
/// away) as its fills.
pub(crate) fn set_layer(app: &mut RustGisApp, l: &Layer, brush: usize) {
    let result = match fills(brush) {
        None => app.run("layer.noFill", json!({"layer": l.id})).map(|_| ()),
        Some(list) => {
            let restored = if l.no_fill.is_some() { app.run("layer.restoreFill", json!({"layer": l.id})).map(|_| ()) } else { Ok(()) };
            restored.and_then(|()| app.run("layer.fillLayers", json!({"layer": l.id, "fills": list})).map(|_| ()))
        }
    };
    if let Err(e) = result {
        app.session.notify(e, true);
    }
}

/// `layer.fillLayers`' parameters for one class's brush (`class`: the class's layer and key, as
/// `layer.classStyle` takes them): No Brush a clear fill, the others as for the layer.
pub(crate) fn class_params(mut class: Value, brush: usize) -> Value {
    let list = fills(brush).unwrap_or_else(|| vec![json!({"color": "#00000000"})]);
    if let Some(o) = class.as_object_mut() {
        o.insert("fills".into(), json!(list));
    }
    class
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_brush_reads_back_as_itself() {
        let read = |v: &[Value]| -> Vec<FillLayer> {
            v.iter()
                .map(|f| match f["pattern"].as_str() {
                    Some("hatch") => FillLayer::hatch(f["angle"].as_f64().unwrap() as f32, 4.5, 0.5),
                    Some("dots") => FillLayer {
                        color: None,
                        pattern: FillPattern::Dots {
                            marker: Default::default(),
                            size: f["size"].as_f64().unwrap() as f32,
                            outline: None,
                            outline_width: 0.0,
                            spacing: [2.4, 2.4],
                            displacement: [0.0; 2],
                            offset: [0.0; 2],
                        },
                        fade: None,
                    },
                    _ => FillLayer { color: rustgis_engine::map::Rgba::from_hex("#00000000"), pattern: FillPattern::Solid, fade: None },
                })
                .collect()
        };
        for (b, name) in BRUSHES.iter().enumerate() {
            let list = fills(b).unwrap_or_else(|| vec![json!({"color": "#00000000"})]);
            assert_eq!(of(&read(&list)), Some(b), "{name}");
        }
        // A stack of the user's own is none of them.
        assert_eq!(of(&[FillLayer::hatch(30.0, 4.5, 0.5)]), None);
    }
}
