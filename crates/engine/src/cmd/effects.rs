//! Style tab effects: blending, masking, swipe, raster rotation, display
//! filters, point aggregation (bins or a heat map), and extrusion with face culling, lighting and
//! shadows.

use rustgis_data::GeometryType;
use rustgis_map::effects::{
    Aggregation, Blend, Cluster, Displacement, DisplayFilter, DropShadow, Extrusion, HeatMap, OuterGlow, Placement, ValueMask,
};
use serde_json::{Value, json};

use super::layer::with;
use super::{b, f, need_feature_layer, need_layer, ps};
use crate::{CmdResult, CommandSpec as C, Session};

/// A raster layer is active.
fn need_raster(s: &Session) -> Option<&'static str> {
    match s.active_layer.and_then(|id| s.map().layer(id)) {
        Some(l) if l.is_raster() => None,
        Some(_) => Some("this works on raster layers"),
        None => Some("select a layer in the Layers pane first"),
    }
}

fn need_polygons(s: &Session) -> Option<&'static str> {
    match s.active_layer.and_then(|id| s.map().layer(id)) {
        Some(l) if l.geometry_type() == GeometryType::Polygon => None,
        Some(_) => Some("this works on polygon layers"),
        None => Some("select a layer in the Layers pane first"),
    }
}

fn need_points(s: &Session) -> Option<&'static str> {
    match s.active_layer.and_then(|id| s.map().layer(id)) {
        Some(l) if l.geometry_type() == GeometryType::Point => None,
        Some(_) => Some("this works on point layers"),
        None => Some("select a layer in the Layers pane first"),
    }
}

/// The most rows [`weighs_nothing`] reads a field for: about 20 ms on the window's thread at
/// most (measured: 17 ms for a million failed number parses), where it runs with
/// `layer.aggregation`, a project's opening and a service refresh.
pub(crate) const WEIGHT_ROWS_READ: usize = 1_000_000;

/// The most rows an expression weight is worked out for by [`weighs_nothing`]: an expression
/// costs more a row than reading a field.
pub(crate) const WEIGHT_EXPRESSION_ROWS: usize = 100_000;

/// What [`weighs_nothing`] finds of a heat map's weight; a weight is named quoted, for a message.
#[derive(Debug, PartialEq)]
pub(crate) enum Weighing {
    /// A row gives a number, or the weight isn't judged (a numeric field, an empty or new layer,
    /// a layer read in place, a value only drawing gives).
    Weighs,
    /// No row gives a number: every point would weigh nothing and the map stay blank.
    Nothing(String),
    /// The weight, quoted, and the rows read: none of those gives a number, but the layer has
    /// more ([`WEIGHT_ROWS_READ`] read for a field, [`WEIGHT_EXPRESSION_ROWS`] for an
    /// expression), and a later row might, so it is said rather than refused.
    Unchecked(String, usize),
}

/// What a heat map's weight `text` (parsed as `e`) gives on the layer `ds`.
///
/// - A bare field that isn't numeric is read: a text field of names or a date field weighs
///   nothing; a text field holding numbers ("12") weighs; one whose values are all empty (a new
///   field) isn't judged.
/// - An expression is worked out row by row and weighs nothing when no row gives a number, null
///   on every row included (`upper(label)` of a field of names), unless every field it reads is
///   empty (new fields). One reading a value only drawing gives (`$scale`, `@row_number`, a
///   series page's) isn't judged.
///
/// A layer read in place (the rows in view) isn't judged. The scan stops at the first number; on
/// a layer with more rows than it reads, finding none is [`Weighing::Unchecked`].
pub(crate) fn weighs_nothing(text: &str, e: &rustgis_data::query::Expr, ds: &rustgis_data::Dataset) -> Weighing {
    judge_weight(text, e, ds, false)
}

/// As [`weighs_nothing`], for a service refresh: there a field whose values have all gone empty,
/// or a layer left with no rows, weighs nothing too, where a field not filled in yet is left alone
/// when a weight is set.
pub(crate) fn weighs_nothing_after_refresh(text: &str, e: &rustgis_data::query::Expr, ds: &rustgis_data::Dataset) -> Weighing {
    judge_weight(text, e, ds, true)
}

/// What is said of a weight [`Weighing::Unchecked`] names.
pub(crate) fn unchecked_weight_note(layer: &str, named: &str, read: usize) -> crate::notice_text::NoticeText {
    crate::notice_text::NoticeText::format(
        "{layer}: heat map weight {weight} gives no number for the first {count} points (the rest of the layer isn't read for this), so the map may draw nothing; weigh by a numeric field or an expression of one",
        [("layer", layer.to_string().into()), ("weight", named.to_string().into()), ("count", read.to_string().into())],
    )
}

fn judge_weight(text: &str, e: &rustgis_data::query::Expr, ds: &rustgis_data::Dataset, empty_weighs_nothing: bool) -> Weighing {
    use rustgis_data::query::Expr;
    let rows = ds.features.len();
    let quoted = |name: &str| format!("'{}'", name.trim());
    let nothing = |named: String, limit: usize| if rows > limit { Weighing::Unchecked(named, limit) } else { Weighing::Nothing(named) };
    if ds.windowed {
        return Weighing::Weighs;
    }
    if rows == 0 {
        return if empty_weighs_nothing { Weighing::Nothing(quoted(text)) } else { Weighing::Weighs };
    }
    if let Expr::Field(i) = *e {
        let Some(f) = ds.fields.get(i).filter(|f| empty_weighs_nothing || !f.ty.is_numeric()) else { return Weighing::Weighs };
        let mut values = ds.features.rows().take(WEIGHT_ROWS_READ).map(|r| r.value(i)).filter(|v| !v.is_null()).peekable();
        // An empty field is taken as new, when the whole layer was read.
        if values.peek().is_none() && !empty_weighs_nothing && rows <= WEIGHT_ROWS_READ {
            return Weighing::Weighs;
        }
        return if values.any(|v| v.as_f64().is_some()) { Weighing::Weighs } else { nothing(quoted(&f.name), WEIGHT_ROWS_READ) };
    }
    if rustgis_data::query::reads_drawing_context(text) {
        return Weighing::Weighs;
    }
    let env = rustgis_data::query::Env::default();
    let mut any = false;
    for row in 0..rows.min(WEIGHT_EXPRESSION_ROWS) {
        let v = rustgis_data::query::value(e, ds, row, &env);
        if v.as_f64().is_some() {
            return Weighing::Weighs;
        }
        any |= !v.is_null();
    }
    // Null on every row is judged only when a field it reads holds a value: one reading new,
    // empty fields isn't, as an empty field isn't.
    let read: Vec<usize> = (0..ds.fields.len()).filter(|&i| rustgis_data::query::reads_field(e, i)).collect();
    // Within the rows worked out: a field empty throughout them is taken as new, as an empty field is.
    let filled = || {
        empty_weighs_nothing
            || read.is_empty()
            || ds.features.rows().take(WEIGHT_EXPRESSION_ROWS).any(|r| read.iter().any(|&i| !r.value(i).is_null()))
    };
    // Past the rows worked out, fields empty throughout them aren't taken as new: said, unchecked.
    if any || rows > WEIGHT_EXPRESSION_ROWS || filled() { nothing(quoted(text), WEIGHT_EXPRESSION_ROWS) } else { Weighing::Weighs }
}

/// A cluster setting from `layer.aggregation`'s keys, each left out keeping `c`'s (#882 piece 8c).
fn cluster(p: &Value, mut c: Cluster) -> Result<Cluster, String> {
    // Opened out of range (edited by hand): it starts from what it draws with.
    (c.distance, c.size) = c.drawn();
    let number = |k: &str| p.get(k).filter(|v| !v.is_null()).map(|v| v.as_f64().ok_or(format!("{k} is a number of points")));
    if let Some(d) = number("distance") {
        c.distance = d?;
    }
    if let Some(d) = number("symbolSize") {
        c.size = d?;
    }
    let colour = |k: &str, v: &Value| v.as_str().and_then(rustgis_map::Rgba::from_hex).ok_or(format!("{k} must be #RRGGBB or #RRGGBBAA"));
    match p.get("fill") {
        None => {}
        Some(Value::Null) => c.fill = None,
        Some(v) => c.fill = Some(colour("fill", v)?),
    }
    match p.get("outline") {
        None | Some(Value::Null) => {}
        Some(v) => c.outline = colour("outline", v)?,
    }
    match p.get("count") {
        None => {}
        Some(Value::Null | Value::Bool(false)) => c.count = None,
        Some(Value::Bool(true)) => c.count = c.count.or(Cluster::default().count),
        Some(v) => {
            c.count = Some(
                colour("count", v).map_err(|_| "count is a colour (#RRGGBB or #RRGGBBAA), true, or false or null for none".to_string())?,
            )
        }
    }
    c.check()?;
    Ok(c)
}

/// A displacement setting from `layer.aggregation`'s keys, each left out keeping `d`'s (#882
/// piece 8c).
fn displacement(p: &Value, mut d: Displacement) -> Result<Displacement, String> {
    // Opened out of range (edited by hand): it starts from what it draws with.
    (d.distance, d.ring_width, d.gap, d.centre_size) = d.drawn();
    let number = |k: &str| p.get(k).filter(|v| !v.is_null()).map(|v| v.as_f64().ok_or(format!("{k} is a number of points")));
    if let Some(v) = number("distance") {
        d.distance = v?;
    }
    if let Some(v) = number("ringWidth") {
        d.ring_width = v?;
    }
    if let Some(v) = number("gap") {
        d.gap = v?;
    }
    if let Some(v) = number("centerSize") {
        d.centre_size = v?;
    }
    match p.get("placement").filter(|v| !v.is_null()) {
        None => {}
        Some(v) => {
            d.placement = match v.as_str() {
                Some("ring") => Placement::Ring,
                Some("rings") => Placement::Rings,
                Some("grid") => Placement::Grid,
                _ => return Err("placement is \"ring\", \"rings\" or \"grid\"".into()),
            }
        }
    }
    // A colour, true for the default's, or false or null for none.
    let colour = |k: &str, v: &Value, default: Option<rustgis_map::Rgba>, current: Option<rustgis_map::Rgba>| match v {
        Value::Null | Value::Bool(false) => Ok(None),
        Value::Bool(true) => Ok(current.or(default)),
        v => v
            .as_str()
            .and_then(rustgis_map::Rgba::from_hex)
            .map(Some)
            .ok_or(format!("{k} is a colour (#RRGGBB or #RRGGBBAA), true, or false or null for none")),
    };
    let start = Displacement::default();
    if let Some(v) = p.get("ring") {
        d.ring = colour("ring", v, start.ring, d.ring)?;
    }
    if let Some(v) = p.get("center") {
        d.centre = colour("center", v, start.centre, d.centre)?;
    }
    if let Some(v) = p.get("centerOutline") {
        d.centre_outline = colour("centerOutline", v, start.centre_outline, d.centre_outline)?;
    }
    d.check()?;
    Ok(d)
}

/// The heat map `layer.aggregation` sets on layer `id`: `heat` (the layer's current one, else
/// the default) with the keys `p` gives; and the weight, quoted, when it couldn't be checked
/// against the whole layer ([`Weighing::Unchecked`]).
fn heat_map(s: &Session, p: &Value, id: u32, mut heat: HeatMap) -> Result<(HeatMap, Option<(String, usize)>), String> {
    let mut unchecked = None;
    // A heat map opened out of range (edited by hand) starts from what it draws with, so changing
    // only its colours works and keeps those values.
    (heat.radius, heat.max) = (heat.drawn_radius(), heat.drawn_max());
    let was_metres = heat.metres;
    match p.get("radiusUnit") {
        None | Some(Value::Null) => {}
        Some(Value::String(u)) => match u.as_str() {
            "points" => heat.metres = false,
            "metres" | "meters" => heat.metres = true,
            o => return Err(format!("unknown radiusUnit '{o}': points or metres")),
        },
        Some(_) => return Err("radiusUnit is \"points\" or \"metres\"".into()),
    }
    if let Some(v) = p.get("radius").filter(|v| !v.is_null()) {
        heat.radius = v.as_f64().ok_or("radius is a number")?;
    } else if heat.metres != was_metres {
        // A new unit given alone: the default radius in that unit, not the old number in a new
        // unit. The unit the heat map already has keeps its radius.
        heat.radius = if heat.metres { 1000.0 } else { HeatMap::default().radius };
    }
    match p.get("weight") {
        None => {}
        Some(Value::Null) => heat.weight = None,
        Some(Value::String(t)) if t.trim().is_empty() => heat.weight = None,
        Some(Value::String(t)) => {
            let ds = &s.map().layer(id).ok_or("no such layer")?.dataset;
            let e = rustgis_data::query::parse_fields(t, ds).map_err(|e| format!("weight doesn't read: {e}"))?;
            // A field it reads whose name another field shares ignoring case is refused, as other
            // settings kept by a field's name are (#1955).
            for (i, f) in ds.fields.iter().enumerate() {
                if rustgis_data::query::reads_field(&e, i) {
                    super::edit::kept_field(ds, &f.name, "a heat map's weight")?;
                }
            }
            match weighs_nothing(t, &e, ds) {
                Weighing::Weighs => {}
                Weighing::Unchecked(named, read) => unchecked = Some((named, read)),
                Weighing::Nothing(named) => {
                    return Err(format!(
                        "weight: {named} gives no number for any of the layer's {} points, so every point would weigh nothing; weigh by a numeric field or an expression of one",
                        ds.features.len()
                    ));
                }
            }
            heat.weight = Some(t.trim().to_string());
        }
        Some(_) => return Err("weight is a numeric field's name or an expression, or null".into()),
    }
    match p.get("max") {
        None => {}
        Some(Value::Null) => heat.max = None,
        Some(v) => heat.max = Some(v.as_f64().ok_or("max is a number above 0, or null")?),
    }
    match p.get("ramp") {
        None | Some(Value::Null) => {}
        Some(Value::String(name)) => heat.ramp = s.ramp(name)?,
        Some(_) => return Err("ramp is a colour ramp's name".into()),
    }
    heat.check()?;
    Ok((heat, unchecked))
}

/// A vector layer's drop shadow or outer glow (#3734), as `layer.shadow` and `layer.glow` set it.
trait Beneath: Copy + Default + PartialEq {
    /// What a message calls it (with its article), and the key the command answers with.
    const NAME: &'static str;
    const KEY: &'static str;
    /// The keys that set it, as `layer.shadow` and `layer.glow` list them.
    const KEYS: &'static [&'static str];
    fn of(l: &rustgis_map::Layer) -> Option<Self>;
    fn put(l: &mut rustgis_map::Layer, v: Option<Self>);
    /// Its numbers, by the keys that set them.
    fn numbers(&mut self) -> Vec<(&'static str, &mut f64)>;
    fn color(&mut self) -> &mut rustgis_map::Rgba;
    fn drawn(&self) -> Self;
    fn check(&self) -> Result<(), String>;
    /// As the command takes it.
    fn json(mut self) -> Value {
        let mut v = json!({});
        for (k, n) in self.numbers() {
            v[k] = json!(*n);
        }
        v["color"] = json!(self.color().hex());
        v
    }
}

impl Beneath for DropShadow {
    const NAME: &'static str = "a drop shadow";
    const KEY: &'static str = "shadow";
    const KEYS: &'static [&'static str] = &["dx", "dy", "blur", "color", "opacity"];
    fn of(l: &rustgis_map::Layer) -> Option<Self> {
        l.shadow
    }
    fn put(l: &mut rustgis_map::Layer, v: Option<Self>) {
        l.shadow = v;
    }
    fn numbers(&mut self) -> Vec<(&'static str, &mut f64)> {
        vec![("dx", &mut self.dx), ("dy", &mut self.dy), ("blur", &mut self.blur), ("opacity", &mut self.opacity)]
    }
    fn color(&mut self) -> &mut rustgis_map::Rgba {
        &mut self.color
    }
    fn drawn(&self) -> Self {
        DropShadow::drawn(self)
    }
    fn check(&self) -> Result<(), String> {
        DropShadow::check(self)
    }
}

impl Beneath for OuterGlow {
    const NAME: &'static str = "an outer glow";
    const KEY: &'static str = "glow";
    const KEYS: &'static [&'static str] = &["spread", "blur", "color", "opacity"];
    fn of(l: &rustgis_map::Layer) -> Option<Self> {
        l.glow
    }
    fn put(l: &mut rustgis_map::Layer, v: Option<Self>) {
        l.glow = v;
    }
    fn numbers(&mut self) -> Vec<(&'static str, &mut f64)> {
        vec![("spread", &mut self.spread), ("blur", &mut self.blur), ("opacity", &mut self.opacity)]
    }
    fn color(&mut self) -> &mut rustgis_map::Rgba {
        &mut self.color
    }
    fn drawn(&self) -> Self {
        OuterGlow::drawn(self)
    }
    fn check(&self) -> Result<(), String> {
        OuterGlow::check(self)
    }
}

/// `layer.shadow` and `layer.glow` (#3734): sets, changes or removes a vector layer's drop shadow
/// or outer glow. A key left out or null keeps the current value (the default when it has none).
/// A value out of range or of the wrong type is refused, changing nothing. A raster layer takes
/// only `"off": true`, which clears one saved with it (one it doesn't draw).
/// KHGIS's earlier names for `layer.shadow` and `layer.glow`'s keys, still taken: `"on": false`
/// for `"off": true` (`"on": true` alone sets the default), `offsetX` and `offsetY` for `dx` and
/// `dy`, and a `"#RRGGBBAA"` colour for `"#RRGGBB"` with its alpha as the `opacity` (when none is
/// given).
fn beneath_aliases(p: &Value) -> std::borrow::Cow<'_, Value> {
    let Some(o) = p.as_object() else { return std::borrow::Cow::Borrowed(p) };
    let eight = |v: &Value| {
        v.as_str()
            .map(|c| c.trim().trim_start_matches('#'))
            .filter(|h| h.len() == 8 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_string)
    };
    let alpha = o.get("color").and_then(eight);
    if alpha.is_none() && !["on", "offsetX", "offsetY"].iter().any(|k| o.contains_key(*k)) {
        return std::borrow::Cow::Borrowed(p);
    }
    let mut o = o.clone();
    if let Some(hex) = alpha
        && let (Some(rgb), Some(a)) = (hex.get(..6), hex.get(6..).and_then(|a| u8::from_str_radix(a, 16).ok()))
    {
        o.insert("color".into(), Value::String(format!("#{rgb}")));
        if o.get("opacity").is_none_or(Value::is_null) {
            o.insert("opacity".into(), json!(f64::from(a) / 255.0));
        }
    }
    if let Some(on) = o.remove("on")
        && on == Value::Bool(false)
        && !o.contains_key("off")
    {
        o.insert("off".into(), Value::Bool(true));
    }
    for (old, new) in [("offsetX", "dx"), ("offsetY", "dy")] {
        if let Some(v) = o.remove(old)
            && !o.contains_key(new)
        {
            o.insert(new.into(), v);
        }
    }
    std::borrow::Cow::Owned(Value::Object(o))
}

fn set_beneath<E: Beneath>(s: &mut Session, p: &Value) -> CmdResult {
    let p = &*beneath_aliases(p);
    let id = s.layer_id(p)?;
    let layer = s.map().layer(id).ok_or("no such layer")?;
    let off = match p.get("off") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("off is true or false".into()),
    };
    if layer.is_raster() && !off {
        return Err(format!("{} is cast by feature layers, not rasters (\"off\": true clears one saved with a raster)", E::NAME));
    }
    // A value opened out of range (edited by hand) starts from what it draws with.
    let mut effect = E::of(layer).map(|d| d.drawn()).unwrap_or_default();
    if off {
        let given: Vec<&str> = E::KEYS.iter().copied().filter(|k| p.get(*k).is_some_and(|v| !v.is_null())).collect();
        if !given.is_empty() {
            return Err(format!("{} can't be given with \"off\": true", given.join(", ")));
        }
        with(s, p, |l| E::put(l, None))?;
        return Ok(json!({E::KEY: null}));
    }
    for (key, value) in effect.numbers() {
        match p.get(key) {
            None | Some(Value::Null) => {}
            Some(_) => *value = f(p, key).ok_or_else(|| format!("{key} is a number"))?,
        }
    }
    if let Some(Some(c)) = super::opaque_color(p, "color")? {
        *effect.color() = c;
    }
    effect.check()?;
    with(s, p, |l| E::put(l, Some(effect)))?;
    Ok(json!({E::KEY: effect.json()}))
}

pub fn commands() -> Vec<C> {
    vec![
        C::new("layer.model", "3D Models", "Style › 3D Models", model)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_points)
            .params(r#"{"layer"?, "model"?: "rice"|"cashew"|"mango"|"tamarind"|"sugarPalm"|"coconut"|"pine"|"cassava"|"bokChoy"|"tree"|"palm"|"conifer"|"bush"|"toyTree"|"streetLight"|"powerPole"|"car"|"person"|null (null: the points as markers again), "field"?: a text field naming each point's model (tree, palm, street_lamp… in English, Khmer or OSM tags; null clears it), "height"?: metres|null (null: the model's usual height), "heightField"?: a numeric field of heights in metres|null, "rotationField"?: a numeric field of turns (degrees clockwise from north)|null, "color"?: #RRGGBB|null (the main colour: a crown's, a car's body), "shadows"?: bool, "growth"?: number|text|null (a grown plant's growth: rice's stage, germ, leaf, tiller, elong, boot, flower, milk, mature or stubble, or 0 to 8; a cashew's age in years; cassava's or bok choy's growth, 0 to 1 or a percentage), "growthField"?: a field of each point's growth|null, "variety"?: 1 to 64 different trees of a built-in plant on the layer, each grown, turned and sized its own way|null (null: four), "plantedField"?: a date or year field of when each point was planted|null (the plants then grow with the map's time slider: a cashew to its age, a crop to its days, other trees in size; not yet planted: not drawn), "mesh"?: null (drops an imported model: the built-in ones again)} → the model. Rice, cashew, mango, tamarind, sugarPalm, coconut, pine, cassava and bokChoy are grown as Rupa 3D Studio grows them"#),
        C::new("layer.blend", "Layer Blend", "Style › Effects", |s, p| {
            let m = ps(p, "mode").ok_or("mode is required")?;
            let mode = Blend::from_code(m).ok_or_else(|| format!("unknown blend mode '{m}'"))?;
            with(s, p, |l| l.blend = mode)
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_layer)
        .params(r#"{"layer"?, "mode": "normal"|"multiply"|"screen"|"overlay"|"darken"|"lighten"|"difference"}"#),
        C::new("layer.shadow", "Drop Shadow", "Style › Effects", set_beneath::<DropShadow>)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_layer)
            .params(
                r##"{"layer"?, "dx"?: points across, -100 to 100 (default 1), "dy"?: points down, -100 to 100 (default 1.5), "blur"?: points the edge spreads, 0 to 50 (default 2; 0: a hard edge), "color"?: "#RRGGBB" (default black), "opacity"?: 0 to 1 (default 0.5), "off"?: bool} (a soft shadow drawn under a vector layer, cast by its features, not its labels; a key left out or null keeps the layer's shadow's value, or the default when it has none; "off": true removes the shadow and takes no other key; a raster layer takes only that)"##,
            ),
        C::new("layer.glow", "Outer Glow", "Style › Effects", set_beneath::<OuterGlow>)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_layer)
            .params(
                r##"{"layer"?, "spread"?: points the features are widened by before the blur, 0 to 50 (default 1), "blur"?: points the edge spreads, 0 to 50 (default 3; 0: a hard edge), "color"?: "#RRGGBB" (default white), "opacity"?: 0 to 1 (default 0.9), "off"?: bool} (a soft glow drawn round a vector layer, under it and over its drop shadow, cast by its features, not its labels; a key left out or null keeps the layer's glow's value, or the default when it has none; "off": true removes the glow and takes no other key; a raster layer takes only that)"##,
            ),
        C::new("layer.mask", "Masking", "Style › Drawing", |s, p| {
            let id = s.layer_id(p)?;
            let (mask, values) = mask_of(s, p, id)?;
            with(s, p, |l| {
                l.mask = mask;
                l.raster_mask = values;
            })
        })
        .inputs(mask_inputs)
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_layer)
        .params(r#"{"layer"?, "mask": polygon layer|{"raster", "min"?, "max"?, "inside"?: bool, "feather"?: raster units}|null}"#),
        C::new("layer.swipe", "Swipe", "Style › Compare", |s, p| {
            let id = s.layer_id(p)?;
            let pos = match p.get("position") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_f64().filter(|x| x.is_finite()).ok_or("position is 0 to 1 across the view")?),
            };
            s.map_mut().swipe = match (pos, b(p, "off")) {
                (_, Some(true)) => None,
                (Some(x), _) => Some((id, x.clamp(0.0, 1.0))),
                (None, _) => Some((id, 0.5)),
            };
            Ok(json!({"swipe": s.map().swipe.map(|(l, x)| json!({"layer": l, "position": x}))}))
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_layer)
        .params(r#"{"layer"?, "position"?: 0..1, "off"?: bool}"#),
        C::new("raster.rotation", "Rotation Type", "Style › Rotation", |s, p| {
            let a = f(p, "angle").ok_or("angle is required (degrees clockwise)")?;
            let id = s.layer_id(p)?;
            let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
            let rl = l.raster.as_mut().ok_or("this works on raster layers")?;
            rl.style.rotation = a.rem_euclid(360.0);
            Ok(json!({"angle": rl.style.rotation}))
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_raster)
        .params(r#"{"layer"?, "angle": degrees clockwise}"#),
        C::new("layer.displayFilters", "Display Filters", "Style › Drawing", display_filters)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_feature_layer)
            .params(r#"{"layer"?, "filters": [{"name", "minScale"?, "maxScale"?, "where"}] (empty to clear)}"#),
        C::new("layer.aggregation", "Aggregation", "Style › Drawing", |s, p| {
            let id = s.layer_id(p)?;
            if s.map().layer(id).map(|l| l.geometry_type()) != Some(GeometryType::Point) {
                return Err("aggregation bins point layers".into());
            }
            let current = s.map().layer(id).and_then(|l| l.aggregation.clone());
            if p.get("shape").is_some_and(|v| !v.is_null() && !v.is_string()) {
                return Err("shape is \"hexagon\", \"square\", \"heatmap\", \"cluster\", \"displacement\" or \"none\"".into());
            }
            // A key the chosen shape doesn't take is refused, changing nothing.
            let given = |keys: &[&'static str]| keys.iter().copied().filter(|k| p.get(*k).is_some_and(|v| !v.is_null())).collect::<Vec<_>>();
            const HEAT: [&str; 5] = ["radius", "radiusUnit", "weight", "max", "ramp"];
            // Clusters' own keys, displacement's own, and the distance both take.
            const CLUSTER: [&str; 4] = ["symbolSize", "fill", "outline", "count"];
            const DISPLACE: [&str; 7] = ["placement", "ring", "ringWidth", "gap", "center", "centerSize", "centerOutline"];
            const DISTANCE: [&str; 1] = ["distance"];
            let (wrong, shape) = match ps(p, "shape") {
                Some("heatmap") => (given(&[&["size"][..], &CLUSTER, &DISPLACE, &DISTANCE].concat()), "a heat map doesn't"),
                Some("hexagon" | "square") => (given(&[&HEAT[..], &CLUSTER, &DISPLACE, &DISTANCE].concat()), "bins don't"),
                Some("cluster") => (given(&[&["size"][..], &HEAT, &DISPLACE].concat()), "clusters don't"),
                Some("displacement") => (given(&[&["size"][..], &HEAT, &CLUSTER].concat()), "displacement doesn't"),
                // Aggregation off (or "shape" left out, which turns it off) takes no heat map,
                // cluster or displacement key. `size` stays ignored there: the menu sent it with
                // "none" before heat maps, so saved steps and scripts carry it.
                Some("none") | None => (given(&[&HEAT[..], &CLUSTER, &DISPLACE, &DISTANCE].concat()), "no aggregation doesn't"),
                _ => (Vec::new(), ""),
            };
            if !wrong.is_empty() {
                let (is, it) = if wrong.len() == 1 { ("is", "it") } else { ("are", "them") };
                return Err(format!("{} {is} for another shape: {shape} take {it}", wrong.join(", ")));
            }
            let mut unchecked = None;
            let agg = match ps(p, "shape") {
                None | Some("none") => None,
                Some(sh @ ("hexagon" | "square")) => Some(Aggregation::bins(sh == "hexagon", f(p, "size").unwrap_or(24.0).clamp(4.0, 400.0))),
                Some("heatmap") => {
                    let heat;
                    (heat, unchecked) = heat_map(s, p, id, current.as_ref().and_then(|a| a.heat.clone()).unwrap_or_default())?;
                    let (hexagons, size) = current.as_ref().map_or((true, 24.0), |a| (a.hexagons, a.size));
                    Some(Aggregation { heat: Some(heat), ..Aggregation::bins(hexagons, size) })
                }
                Some("cluster") => {
                    // From the displaced points' distance when switching from them, as the other way.
                    let from_displaced = |d: &Displacement| Cluster { distance: d.distance, ..Cluster::default() };
                    let start = current.as_ref().and_then(|a| a.cluster.clone().or_else(|| a.displacement.as_ref().map(from_displaced)));
                    let start = start.unwrap_or_default();
                    let (hexagons, size) = current.as_ref().map_or((true, 24.0), |a| (a.hexagons, a.size));
                    Some(Aggregation { cluster: Some(cluster(p, start)?), ..Aggregation::bins(hexagons, size) })
                }
                Some("displacement") => {
                    // From the clusters' distance when switching from them, as QGIS keeps it.
                    let start = current.as_ref().and_then(|a| {
                        a.displacement
                            .clone()
                            .or_else(|| a.cluster.as_ref().map(|c| Displacement { distance: c.distance, ..Displacement::default() }))
                    });
                    let (hexagons, size) = current.as_ref().map_or((true, 24.0), |a| (a.hexagons, a.size));
                    let next = displacement(p, start.unwrap_or_default())?;
                    Some(Aggregation { displacement: Some(next), ..Aggregation::bins(hexagons, size) })
                }
                Some(o) => return Err(format!("unknown aggregation shape '{o}'")),
            };
            let r = with(s, p, |l| l.aggregation = agg)?;
            if let Some((named, read)) = unchecked {
                let layer = s.map().layer(id).map(|l| l.name.clone()).unwrap_or_default();
                s.notify_text(unchecked_weight_note(&layer, &named, read), false);
            }
            super::diagram::hidden_notice(s, id);
            super::layer::size_hidden_notice(s, id);
            Ok(r)
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_feature_layer)
        .params(
            r#"{"layer"?, "shape": "hexagon"|"square"|"heatmap"|"cluster"|"displacement"|"none", "size"?: points (bins: 4 to 400, default 24), "distance"?: points (cluster and displacement: how near on the page a point must lie to a group's first point, across and down, to join it; 1 to 200, default 11.3, QGIS's 3 mm), "placement"?: "ring"|"rings"|"grid" (displacement: a group's points on one ring around its middle, on rings around its center symbol, or on a grid; default "ring"), "ring"?: colour|bool|null (displacement: the ring's, or a grid's lines', colour, default #7d7d7d; true: shown, in that colour when it was off; false or null: none), "ringWidth"?: points (displacement: 0 to 20, default 1.5, QGIS's 0.4 mm), "gap"?: points (displacement: more room between the middle and the ring, or between a grid's places; 0 to 100, default 0), "center"?: colour|bool|null (displacement: the center symbol's fill, a circle at the group's middle, default red; true: shown, in red when it was off; false or null: none), "centerSize"?: points (displacement: the center symbol's diameter, 0 to 100, default 7.6, QGIS's 2 mm), "centerOutline"?: colour|bool|null (displacement: the center symbol's outline, default #232323; true: shown, dark grey when it was off; false or null: none, and a center clear with none draws nothing but keeps its room), "symbolSize"?: points (cluster: its circle's diameter; 4 to 100, default 15.1, QGIS's 4 mm), "fill"?: colour|null (cluster: its circle's fill; null: its points' own colour where they all have one, else the layer's first symbol's), "outline"?: colour (cluster: its circle's outline, default #232323), "count"?: colour|bool|null (cluster: the colour the number of its points is written in, default white; false or null: none), "radius"?: (heatmap: the kernel's radius; 1 to 200 points, or 0.01 to 1000000 metres; default 20 points), "radiusUnit"?: "points"|"metres" (heatmap: points stay the same size on the screen at every zoom, metres cover the same ground), "weight"?: expression|null (heatmap: each point's weight, in the language of queries: a numeric field's name, quoted when it holds a space ("\"Pop total\""), or an expression of fields; a weight that gives no number for any point is refused (said instead on a layer too large to read whole); a point whose weight is no number, or below 0, adds nothing; null: 1 each), "max"?: number|null (heatmap: the density drawn at the ramp's end, a lone point of weight 1 giving 1 at its centre; null: the densest place in the view), "ramp"?: colour ramp name (heatmap: default Inferno)} (heatmap, cluster and displacement: a key left out keeps the layer's current setting (displacement switched to from clusters starts from their distance), except that "radiusUnit" given without "radius" and changing the unit takes that unit's default radius (20 points or 1000 metres), and a stored value out of range (a file edited by hand) is saved as drawn: a radius, distance, symbolSize, ringWidth, gap or centerSize held to its range, a maximum not above 0 as null; "shape" left out removes the aggregation; a key of another shape (bins' "size", a heat map's, clusters' or displacement's keys, which "none" or no "shape" doesn't take either), given other than null, is refused)"#,
        ),
        C::new("layer.inverted", "Inverted Polygons", "Style › Drawing", |s, p| {
            let id = s.layer_id(p)?;
            if s.map().layer(id).map(|l| l.geometry_type()) != Some(GeometryType::Polygon) {
                return Err("inverted drawing is for polygon layers".into());
            }
            let on = b(p, "on").ok_or("on is required (true or false)")?;
            with(s, p, |l| l.inverted = on)
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_polygons)
        .params(r#"{"layer"?, "on": bool (true: the fill covers everything outside the polygons)}"#),
        C::new("layer.extrusion", "Layer Extrusion", "Style › Extrusion", extrusion)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(
                r#"{"layer"?: name|id | [name|id] (default: the active layer; a list is set alike in one step, or refused whole), "type": "none"|"height"|"field", "field"?: a numeric field's name (its values are metres), "height"?: metres, "factor"?: number}"#,
            ),
        C::new("layer.faces", "Faces", "Style › Faces", |s, p| {
            let (cull, light) = (b(p, "culling"), b(p, "lighting"));
            change_extrusion(s, p, |x| {
                if let Some(v) = cull {
                    x.face_culling = v;
                }
                if let Some(v) = light {
                    x.lighting = v;
                }
            })
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_polygons)
        .params(r#"{"layer"?, "culling"?: bool, "lighting"?: bool}"#),
        C::new("layer.lightShadow", "Light and Shadow", "Style › Light and Shadow", |s, p| {
            let (light, shadow) = (b(p, "lighting"), b(p, "shadows"));
            change_extrusion(s, p, |x| {
                if let Some(v) = light {
                    x.lighting = v;
                }
                if let Some(v) = shadow {
                    x.shadows = v;
                }
            })
        })
        .roles(&[])
        .effects(crate::policy::Effects::NONE)
        .when(need_polygons)
        .params(r#"{"layer"?, "lighting"?: bool, "shadows"?: bool}"#),
        C::new("layer.roof", "Roof", "Style › Extrusion", roof)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(r#"{"layer"?, "shape"?: "flat"|"gable"|"hip"|"pyramid"|"shed"|"mansard" (flat with no field removes the roof), "field"?: a text field naming each feature's shape (gable, hip… or OSM's roof:shape values gabled, hipped, skillion…; null clears it), "height"?: metres above the walls|null (null: from the pitch), "heightField"?: a numeric field of roof heights in metres|null, "pitch"?: degrees (1 to 75; 30 by default), "across"?: bool (the ridge along the short side), "color"?: #RRGGBB|null (null: the walls' colour)} → the roof"#),
        C::new("layer.modelImport", "Import 3D Model", "Style › 3D Models", model_import)
            .roles(&[])
            .effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
            .when(need_points)
            .params(r#"{"layer"?, "path"?: "*.glb|*.obj" (an OBJ's .mtl beside it gives its colours), "data"?: base64 of the file, "design"?: as layer.modelLayer's (a plant of one's own design, in place of a file), "name"?: text, "height"?: metres (each point's model so tall; left out, the model's own height), "add"?: bool (kept beside the layer's other models: the points whose model field holds its name stand as it, the rest as before; a model of the same name is replaced)} → the model, its name, triangles and height; every point of the layer stands as it, or with add those that name it (Rupa 3D Studio's exports, SketchUp's, Blender's). A model of more than 60000 triangles is reduced to fewer, and said"#),
        C::new("layer.modelLayer", "New 3D Model Layer", "Edit › 3D Models", model_layer)
            .roles(&[])
            .effects(crate::policy::Effects::NONE.with(crate::policy::Effect::Files))
            .params(r#"{"name"?: the new layer's, "path"?: "*.glb|*.obj" (a model of one's own: Rupa 3D Studio's, SketchUp's, Blender's), "data"?: base64 of such a file, "modelName"?: text (the imported model's name), "design"?: {"plant": cashew|mango|tamarind|pine|rice|sugarPalm|coconut|cassava|bokChoy, "growth"?: as layer.model's, "seed"?: number (another tree of the same design), "branching"?: 0.4 to 2 (× the species'), "leaves"?: 0 to 2.5 (×), "leafSize"?: 0.4 to 2.5 (×), "gnarl"?: 0 to 3 (× how crooked the branches grow), "fruit"?: 0 to 1, "leafColor"?: #RRGGBB, "barkColor"?: #RRGGBB} (a plant of one's own design, as Rupa 3D Studio's tree panel shapes it, on every point)} → an empty point layer to place 3D models on by clicking: fields model, growth, height and turn, each point's model from its model field (tree, rice, cashew, car…; growth a rice stage or a tree's age, height in metres, turn in degrees clockwise from north), or every point the imported model; with a feature template, Place, that edit.template changes"#),
        C::new("layer.buildings3d", "Buildings in 3D", "Style › Extrusion", buildings3d)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(r#"{"layer"?} → the fields found: buildings raised by their own height, floors, base, roof shape and roof height, and drawn by type (Khmer preset), from OpenStreetMap's tags (height, building:levels, min_height, roof:shape, roof:height, building) or Overture's and CityJSON's fields (height, num_floors, min_height, roof_shape, roof_height, class)"#),
        C::new("layer.cityShapes", "City Model 3D Shapes", "Style › Extrusion", city_shapes)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(r#"{"layer"?, "on": bool (a city model's objects stand as their own 3D shapes, from their mesh3d field; off: as extruded footprints), "field"?: the field of shapes (mesh3d by default)} → whether they do"#),
        C::new("layer.buildingTypes", "Building Types", "Style › Extrusion", building_types)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(r#"{"layer"?, "field": a text field of each building's type|null (null: no types), "preset"?: "khmer" (the default: shophouse, villa, stilt house, house, pagoda, school, apartment, market, warehouse, government; English, Khmer and OSM building= names), "types"?: [{"names": [text], "floors"?, "floorHeight"?, "base"?: metres, "roof"?: "flat"|"gable"|"hip"|"pyramid"|"shed"|"mansard", "pitch"?, "walls"?: #RRGGBB, "roofColor"?: #RRGGBB}] (in place of the preset)} → how many buildings matched a type; extrusion is turned on when off"#),
        C::new("layer.floors", "Floors", "Style › Extrusion", floors)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(r#"{"layer"?, "field"?: a numeric field of each feature's floors|null (null clears it), "floorHeight"?: metres a floor (0.5 to 100; 3 by default)} → the walls stand floors × floor height high where the height field gives no number"#),
        C::new("layer.extrusionBase", "Extrusion Base", "Style › Extrusion", extrusion_base)
            .roles(&[])
            .effects(crate::policy::Effects::NONE)
            .when(need_polygons)
            .params(r#"{"layer"?: name|id | [name|id] (as layer.extrusion), "field"?: a numeric field's name (its values are metres; null or "" clears it), "base"?: metres (0 to 10,000,000)}"#),
    ]
}

fn display_filters(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let ds = &s.map().layer(id).ok_or("no such layer")?.dataset;
    let list = p.get("filters").and_then(Value::as_array).ok_or("filters is required (an empty list clears them)")?;
    let mut filters = Vec::new();
    super::at_most("filters", "a layer", list, 50)?;
    for v in list {
        let w = v.get("where").and_then(Value::as_str).map(str::trim).filter(|w| !w.is_empty()).ok_or("each filter has a where clause")?;
        rustgis_data::query::parse(w, ds)?;
        let scale = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0);
        filters.push(DisplayFilter {
            name: super::within("name", "a display filter's name", v.get("name").and_then(Value::as_str).unwrap_or("Filter"), 100)?,
            min_scale: scale("minScale"),
            max_scale: scale("maxScale"),
            where_: w.to_string(),
        });
    }
    let n = filters.len();
    with(s, p, |l| l.display_filters = filters)?;
    Ok(json!({"filters": n}))
}

/// The layers an extrusion command changes, and whether they were given as a list: `"layer"` as a
/// list of names or ids (each once), else the one layer it names, or the active layer.
fn targets(s: &Session, p: &Value) -> Result<(Vec<u32>, bool), String> {
    if p.get("layer").is_some_and(Value::is_array) { Ok((super::layer::layer_ids(s, p)?, true)) } else { Ok((vec![s.layer_id(p)?], false)) }
}

/// The names of the layers among `ids` that `bad` picks, quoted and joined ("'A', 'B'"; past five,
/// the first five and "and 3 more"), or `None` when it picks none.
fn named_where(s: &Session, ids: &[u32], bad: impl Fn(&rustgis_map::Layer) -> bool) -> Option<String> {
    let names: Vec<String> = ids
        .iter()
        .filter_map(|id| s.map().layer(*id))
        .filter(|l| bad(l))
        .map(|l| format!("'{}'", crate::project::short_name(&l.name)))
        .collect();
    match names.len() {
        0 => None,
        n if n > 5 => Some(format!("{} and {} more", names[..5].join(", "), n - 5)),
        _ => Some(names.join(", ")),
    }
}

/// A list of layers is checked whole before any changes, so a refusal leaves every one as it was:
/// each must be a polygon layer.
fn all_polygons(s: &Session, ids: &[u32]) -> Result<(), String> {
    match named_where(s, ids, |l| l.geometry_type() != GeometryType::Polygon) {
        Some(names) => Err(format!("extrusion raises polygon layers, and these aren't: {names}; no layer changed")),
        None => Ok(()),
    }
}

/// A list of layers must all have the numeric field `n`, or none changes.
fn all_have(s: &Session, ids: &[u32], n: &str) -> Result<(), String> {
    match named_where(s, ids, |l| numeric_field(&l.dataset, n).is_err()) {
        Some(names) => Err(format!("no numeric field '{n}' in {names}; no layer changed")),
        None => Ok(()),
    }
}

/// `layer.extrusion`: one layer, or a list of them set alike in one undo step. Each keeps its own
/// height and factor when they are left out, as one layer does.
fn extrusion(s: &mut Session, p: &Value) -> CmdResult {
    let (ids, listed) = targets(s, p)?;
    let t = ps(p, "type").ok_or("type is required")?;
    let field = match t {
        "none" | "height" => None,
        "field" => Some(ps(p, "field").ok_or("field is required")?),
        t => return Err(format!("unknown extrusion type '{t}'")),
    };
    if listed {
        all_polygons(s, &ids)?;
        if let Some(n) = field {
            all_have(s, &ids, n)?;
        }
    }
    let mut next = Vec::with_capacity(ids.len());
    for &id in &ids {
        let l = s.map().layer(id).ok_or("no such layer")?;
        let x = if t == "none" {
            None
        } else {
            let own = field.map(|n| numeric_field(&l.dataset, n)).transpose()?;
            // A new extrusion starts at 1,000 m, so it shows; an extruded layer keeps its own height
            // (the fallback where the field holds no number), as it keeps its factor. A constant
            // height of 0 shows nothing, so one kept at 0 (a city model's fallback) starts at
            // 1,000 m too.
            let height = l.extrusion.as_ref().map(|x| x.height).filter(|h| h.is_finite() && (t != "height" || *h > 0.0)).unwrap_or(1000.0);
            let keep = l.extrusion.clone().unwrap_or_default();
            Some(Extrusion {
                field: own,
                height: f(p, "height").unwrap_or(height).clamp(0.0, 1e7),
                factor: f(p, "factor").unwrap_or(keep.factor).clamp(0.0, 1e6),
                ..keep
            })
        };
        next.push((id, x));
    }
    for (id, x) in &mut next {
        if let Some(l) = s.map_mut().layer_mut(*id) {
            l.extrusion = x.take();
        }
    }
    // Diagrams the extrusion hides: one notice, as for one layer, with how many more it holds for.
    let hidden: Vec<String> = next.iter().filter_map(|(id, _)| s.map().layer(*id).and_then(super::diagram::hidden_text)).collect();
    match hidden.as_slice() {
        [] => {}
        [one] => s.notify(one.clone(), false),
        [first, rest @ ..] => {
            let more = if rest.len() == 1 { "1 more layer".to_string() } else { format!("{} more layers", rest.len()) };
            s.notify(format!("{first} (and {more} like it)"), false)
        }
    }
    // The globe draws polygons flat; extrusion shows on flat maps.
    Ok(if s.map().projection.is_globe() {
        json!({"note": "extrusion shows on flat maps; the globe draws the polygons flat"})
    } else {
        Value::Null
    })
}

/// The name of the numeric field `n` (matched as `field_index` matches), or why there is none.
pub(crate) fn numeric_field(ds: &rustgis_data::Dataset, n: &str) -> Result<String, String> {
    ds.field_index(n)
        .and_then(|i| ds.fields.get(i))
        .filter(|f| f.ty.is_numeric())
        .map(|f| f.name.clone())
        .ok_or_else(|| format!("no numeric field '{n}'"))
}

/// `layer.extrusionBase`: what an extruded layer's walls stand on, a numeric field (`field`) else
/// a constant (`base`), in metres times the extrusion's factor. Each left out stays as it is, so
/// the height, its field and the factor never change here; null or an empty name clears the
/// field, and a base that is no number, or is outside 0 to 1e7 metres (the height's limit), is
/// refused rather than changed. A list of layers is set alike in one undo step, and only when every
/// one is an extruded polygon layer with the field given.
fn extrusion_base(s: &mut Session, p: &Value) -> CmdResult {
    let (ids, listed) = targets(s, p)?;
    if listed {
        all_polygons(s, &ids)?;
        if let Some(names) = named_where(s, &ids, |l| l.extrusion.is_none()) {
            return Err(format!("turn extrusion on first (Layer Extrusion) in {names}; no layer changed"));
        }
    } else if ids.first().and_then(|id| s.map().layer(*id)).ok_or("no such layer")?.extrusion.is_none() {
        return Err("turn extrusion on first (Layer Extrusion)".into());
    }
    let name = match p.get("field") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(v) => match v.as_str().ok_or("field is a field name, or null to clear it")? {
            "" => Some(None),
            n => Some(Some(n)),
        },
    };
    if listed && let Some(Some(n)) = name {
        all_have(s, &ids, n)?;
    }
    // Each layer's own spelling of the field, as `field_index` matches it.
    let mut fields = Vec::with_capacity(ids.len());
    for &id in &ids {
        let l = s.map().layer(id).ok_or("no such layer")?;
        fields.push(match name {
            Some(Some(n)) => Some(Some(numeric_field(&l.dataset, n)?)),
            Some(None) => Some(None),
            None => None,
        });
    }
    let base = match p.get("base") {
        None => None,
        Some(_) => {
            let b = f(p, "base").ok_or("base is a number of metres")?;
            if !(0.0..=1e7).contains(&b) {
                return Err("base is between 0 and 10,000,000 metres".into());
            }
            Some(b)
        }
    };
    for (id, field) in ids.into_iter().zip(fields) {
        if let Some(x) = s.map_mut().layer_mut(id).and_then(|l| l.extrusion.as_mut()) {
            if let Some(v) = field {
                x.base_field = v;
            }
            if let Some(v) = base {
                x.base = v;
            }
        }
    }
    Ok(Value::Null)
}

/// A field of `ds` named `n` (its own spelling), any type.
fn any_field(ds: &rustgis_data::Dataset, n: &str) -> Result<String, String> {
    ds.field_index(n).and_then(|i| ds.fields.get(i)).map(|f| f.name.clone()).ok_or_else(|| format!("no field '{n}'"))
}

/// A field name to set (`Some(Some)`), clear (`Some(None)`: null or "") or leave (`None`).
fn field_param(p: &Value, k: &str) -> Result<Option<Option<String>>, String> {
    match p.get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(n)) if n.trim().is_empty() => Ok(Some(None)),
        Some(Value::String(n)) => Ok(Some(Some(n.trim().to_string()))),
        Some(_) => Err(format!("{k} is a field name, or null to clear it")),
    }
}

/// `layer.roof`: the extruded layer's pitched roof (CityEngine's and ArcGIS Pro's procedural
/// roofs): one shape for every feature or each from a field, its height or pitch, which way the
/// ridge runs and its colour. Each key left out stays as it is.
fn roof(s: &mut Session, p: &Value) -> CmdResult {
    use rustgis_map::roof::{Roof, RoofShape};
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let x = l.extrusion.as_ref().ok_or("turn extrusion on first (Layer Extrusion)")?;
    let mut r = x.roof.clone().unwrap_or_default();
    if let Some(v) = p.get("shape") {
        let name = v.as_str().ok_or("shape is flat, gable, hip, pyramid, shed or mansard")?;
        r.shape =
            RoofShape::parse(name).ok_or_else(|| format!("unknown roof shape '{name}': flat, gable, hip, pyramid, shed or mansard"))?;
    }
    if let Some(f) = field_param(p, "field")? {
        r.shape_field = f.map(|n| any_field(&l.dataset, &n)).transpose()?;
    }
    if let Some(f) = field_param(p, "heightField")? {
        r.height_field = f.map(|n| numeric_field(&l.dataset, &n)).transpose()?;
    }
    match p.get("height") {
        None => {}
        Some(Value::Null) => r.height = None,
        Some(v) => {
            let h = v.as_f64().filter(|h| h.is_finite() && (0.0..=10_000.0).contains(h)).ok_or("height is 0 to 10,000 metres, or null")?;
            r.height = Some(h);
        }
    }
    if let Some(v) = p.get("pitch") {
        r.pitch = v.as_f64().filter(|d| d.is_finite() && (1.0..=75.0).contains(d)).ok_or("pitch is 1 to 75 degrees")?;
    }
    if let Some(v) = b(p, "across") {
        r.across = v;
    }
    match p.get("color") {
        None => {}
        Some(Value::Null) => r.color = None,
        Some(Value::String(c)) => r.color = Some(rustgis_map::Rgba::from_hex(c).ok_or("color must be #RRGGBB or #RRGGBBAA")?),
        Some(_) => return Err("color is #RRGGBB, or null".into()),
    }
    let keep = r.shape != RoofShape::Flat || r.shape_field.is_some();
    let out = json!({
        "shape": r.shape.name(), "field": r.shape_field, "height": r.height, "heightField": r.height_field,
        "pitch": r.pitch, "across": r.across, "color": r.color.map(|c| c.hex()), "on": keep,
    });
    let roof: Option<Roof> = keep.then_some(r);
    change_extrusion(s, p, |x| x.roof = roof)?;
    Ok(out)
}

/// `layer.cityShapes`: a CityGML or CityJSON layer's objects stand as their own 3D shapes (walls,
/// roofs and all, as the file has them) or as extruded footprints.
fn city_shapes(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let on = b(p, "on").ok_or("on is true or false")?;
    let field = if on {
        let name = ps(p, "field").unwrap_or("mesh3d");
        Some(
            any_field(&l.dataset, name)
                .map_err(|_| format!("no field '{name}' of 3D shapes: a CityGML or CityJSON file in a projected system brings one"))?,
        )
    } else {
        None
    };
    if l.extrusion.is_none() {
        return Err("turn extrusion on first (Layer Extrusion)".into());
    }
    let out = json!({"on": field.is_some(), "field": field});
    change_extrusion(s, p, |x| x.mesh_field = field)?;
    Ok(out)
}

/// `layer.buildingTypes`: buildings drawn by type, as CityEngine rules: each type's floors, base,
/// roof and colours from a text field's value; types given, or Cambodia's common buildings. A
/// building whose value matches no type keeps the layer's own height and roof, and says how many.
fn building_types(s: &mut Session, p: &Value) -> CmdResult {
    use rustgis_map::roof::{BuildingType, BuildingTypes, MAX_BUILDING_TYPES, RoofShape, khmer_building_types};
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polygon {
        return Err("building types raise polygon layers".into());
    }
    let field = match field_param(p, "field")? {
        None => return Err("field is a text field of building types, or null".into()),
        Some(None) => {
            change_extrusion(s, p, |x| x.types = None)?;
            return Ok(json!({"on": false}));
        }
        Some(Some(n)) => any_field(&l.dataset, &n)?,
    };
    let types = match p.get("types") {
        None | Some(Value::Null) => match ps(p, "preset").unwrap_or("khmer") {
            "khmer" | "cambodia" => khmer_building_types(),
            other => return Err(format!("unknown preset '{other}': khmer")),
        },
        Some(Value::Array(list)) => {
            super::at_most("types", "a layer", list, MAX_BUILDING_TYPES)?;
            let num = |v: &Value, k: &str, lo: f64, hi: f64| -> Result<Option<f64>, String> {
                match v.get(k) {
                    None | Some(Value::Null) => Ok(None),
                    Some(x) => x
                        .as_f64()
                        .filter(|x| x.is_finite() && (lo..=hi).contains(x))
                        .map(Some)
                        .ok_or_else(|| format!("{k} is {lo} to {hi}")),
                }
            };
            let color = |v: &Value, k: &str| -> Result<Option<rustgis_map::Rgba>, String> {
                match v.get(k) {
                    None | Some(Value::Null) => Ok(None),
                    Some(Value::String(c)) => rustgis_map::Rgba::from_hex(c).map(Some).ok_or_else(|| format!("{k} must be #RRGGBB")),
                    Some(_) => Err(format!("{k} is #RRGGBB")),
                }
            };
            let mut out = Vec::with_capacity(list.len());
            for v in list {
                let names: Vec<String> = match (v.get("names"), v.get("name")) {
                    (Some(Value::Array(a)), _) => {
                        a.iter().filter_map(Value::as_str).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).take(20).collect()
                    }
                    (_, Some(Value::String(n))) => vec![n.trim().to_string()],
                    _ => Vec::new(),
                };
                if names.is_empty() {
                    return Err("each type has names (the field's values it matches)".into());
                }
                let roof = match v.get("roof").and_then(Value::as_str) {
                    None => None,
                    Some(r) => Some(RoofShape::parse(r).ok_or_else(|| format!("unknown roof shape '{r}'"))?),
                };
                out.push(BuildingType {
                    names,
                    floors: num(v, "floors", 0.0, 1000.0)?,
                    floor_height: num(v, "floorHeight", 0.5, 100.0)?,
                    base: num(v, "base", 0.0, 10_000.0)?,
                    roof,
                    pitch: num(v, "pitch", 1.0, 75.0)?,
                    walls: color(v, "walls")?,
                    roof_color: color(v, "roofColor")?,
                });
            }
            out
        }
        Some(_) => return Err("types is a list of building types".into()),
    };
    let bt = BuildingTypes { field: field.clone(), types };
    let col = l.dataset.field_index(&field);
    let n = l.dataset.features.len();
    let matched = (0..n).filter(|&r| bt.of(&l.dataset, r, col).is_some()).count();
    let count = bt.types.len();
    let on = l.extrusion.is_some();
    if !on {
        s.map_mut().layer_mut(id).ok_or("no such layer")?.extrusion = Some(Extrusion { height: 6.0, ..Extrusion::default() });
    }
    change_extrusion(s, p, |x| x.types = Some(bt))?;
    let unmatched = n - matched;
    if unmatched > 0 {
        let name = s.map().layer(id).map(|l| l.name.clone()).unwrap_or_default();
        s.notify(
            format!(
                "{unmatched} of {n} buildings in '{name}' match no building type by '{field}': they keep the layer's own height and roof"
            ),
            false,
        );
    }
    Ok(json!({"types": count, "matched": matched, "unmatched": unmatched}))
}

/// `layer.model`: a point layer's points stand as 3D models (CityEngine's and ArcGIS Pro's 3D
/// symbols): trees, sugar palms, conifers, bushes, street lights, power poles, cars and people,
/// one for all or each from a field, sized, turned and coloured. Each key left out stays.
fn model(s: &mut Session, p: &Value) -> CmdResult {
    use rustgis_map::models::{MAX_MODEL_HEIGHT, ModelKind, PointModel};
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Point {
        return Err("3D models stand on point layers".into());
    }
    if matches!(p.get("model"), Some(Value::Null)) {
        with(s, p, |l| l.model = None)?;
        return Ok(json!({"on": false}));
    }
    let mut m = l.model.clone().unwrap_or_default();
    if let Some(v) = p.get("model") {
        let all = "rice, cashew, mango, tamarind, sugarPalm, coconut, pine, cassava, bokChoy, tree, palm, conifer, bush, streetLight, powerPole, car or person";
        let n = v.as_str().ok_or_else(|| format!("model is {all}"))?;
        m.kind = ModelKind::parse(n).ok_or_else(|| format!("unknown model '{n}': {all}"))?;
    }
    if let Some(f) = field_param(p, "field")? {
        m.kind_field = f.map(|n| any_field(&l.dataset, &n)).transpose()?;
    }
    if let Some(f) = field_param(p, "heightField")? {
        m.height_field = f.map(|n| numeric_field(&l.dataset, &n)).transpose()?;
    }
    if let Some(f) = field_param(p, "rotationField")? {
        m.rotation_field = f.map(|n| numeric_field(&l.dataset, &n)).transpose()?;
    }
    match p.get("height") {
        None => {}
        Some(Value::Null) => m.height = None,
        Some(v) => {
            let h = v
                .as_f64()
                .filter(|h| h.is_finite() && *h > 0.0 && *h <= MAX_MODEL_HEIGHT)
                .ok_or("height is above 0, up to 500 metres, or null")?;
            m.height = Some(h);
        }
    }
    match p.get("color") {
        None => {}
        Some(Value::Null) => m.color = None,
        Some(Value::String(c)) => m.color = Some(rustgis_map::Rgba::from_hex(c).ok_or("color must be #RRGGBB or #RRGGBBAA")?),
        Some(_) => return Err("color is #RRGGBB, or null".into()),
    }
    if let Some(v) = b(p, "shadows") {
        m.shadows = v;
    }
    match p.get("growth") {
        None => {}
        Some(Value::Null) => m.growth = None,
        Some(Value::String(t)) => {
            let g = if m.kind == ModelKind::Rice {
                rustgis_map::plants::rice_stage(t).map(|v| v as f64)
            } else {
                t.trim().trim_end_matches('%').trim().parse::<f64>().ok().filter(|v| v.is_finite())
            };
            m.growth =
                Some(g.ok_or_else(|| format!("unknown growth '{t}': a rice stage (germ … stubble, or 0 to 8), an age or a growth"))?);
        }
        Some(v) => {
            m.growth = Some(
                v.as_f64().filter(|g| g.is_finite() && (0.0..=200.0).contains(g)).ok_or("growth is 0 to 200, a stage's name, or null")?,
            );
        }
    }
    if let Some(f) = field_param(p, "growthField")? {
        m.growth_field = f.map(|n| any_field(&l.dataset, &n)).transpose()?;
    }
    match p.get("variety") {
        None => {}
        Some(Value::Null) => m.variety = None,
        Some(v) => {
            let max = rustgis_map::models::MAX_VARIETY;
            m.variety = Some(
                v.as_u64()
                    .filter(|n| (1..=u64::from(max)).contains(n))
                    .ok_or_else(|| format!("variety is 1 to {max} different trees, or null"))? as u32,
            );
        }
    }
    if let Some(f) = field_param(p, "plantedField")? {
        m.planted_field = f.map(|n| any_field(&l.dataset, &n)).transpose()?;
    }
    match p.get("mesh") {
        None => {}
        Some(Value::Null) => m.mesh = None,
        Some(_) => return Err("mesh is null, to drop an imported model (Import 3D Model brings one)".into()),
    }
    // Points whose field names no model stand as nothing: said, with how many.
    if let Some(i) = m.kind_field.as_deref().and_then(|f| l.dataset.field_index(f)) {
        let n = l.dataset.features.len();
        let none = (0..n)
            .filter(|&r| {
                let v = l.dataset.value(r, i).to_string();
                ModelKind::parse(&v).is_none() && m.mesh_named(&v).is_none()
            })
            .count();
        if none > 0 {
            let (name, field) = (l.name.clone(), m.kind_field.clone().unwrap_or_default());
            s.notify(format!("{none} of {n} points in '{name}' name no model in '{field}': they aren't drawn as models"), false);
        }
    }
    let out = json!({
        "model": m.kind.name(), "field": m.kind_field, "height": m.height, "heightField": m.height_field,
        "rotationField": m.rotation_field, "color": m.color.map(|c| c.hex()), "shadows": m.shadows,
        "growth": m.growth, "growthField": m.growth_field, "variety": m.variety,
        "plantedField": m.planted_field,
    });
    let keep: PointModel = m;
    with(s, p, |l| l.model = Some(keep))?;
    Ok(out)
}

/// `layer.modelImport`: every point of a point layer stands as a model read from a `.glb` or
/// `.obj` file (Rupa 3D Studio's exports among them), kept in the project. Textures are drawn as
/// their average colour, and said.
/// The fields of a layer made to place 3D models on, and its feature template.
pub const MODEL_FIELDS: [&str; 4] = ["model", "growth", "height", "turn"];
pub const PLACE_TEMPLATE: &str = "Place";

fn model_layer(s: &mut Session, p: &Value) -> CmdResult {
    use rustgis_data::{Dataset, Field, FieldType};
    use rustgis_map::models::{ModelKind, PointModel};
    // A plant of one's own design, grown before anything is made.
    let designed = match p.get("design").filter(|d| !d.is_null()) {
        Some(d) => Some(design_mesh(d)?),
        None => None,
    };
    let imported = ps(p, "path").is_some() || ps(p, "data").is_some() || designed.is_some();
    let base = ps(p, "modelName").filter(|_| imported).map_or_else(|| "3D Models".to_string(), |n| format!("3D {n}"));
    let name = super::workflows::out_name(p, base)?;
    let fields = vec![
        Field::new(MODEL_FIELDS[0], FieldType::Text),
        Field::new(MODEL_FIELDS[1], FieldType::Text),
        Field::new(MODEL_FIELDS[2], FieldType::Double),
        Field::new(MODEL_FIELDS[3], FieldType::Double),
    ];
    let ds = Dataset::new(name, GeometryType::Point, fields);
    let before = s.active_layer;
    let id = super::layer::add_dataset(s, ds);
    let model = PointModel {
        kind: ModelKind::Tree,
        kind_field: (!imported).then(|| MODEL_FIELDS[0].to_string()),
        height_field: Some(MODEL_FIELDS[2].to_string()),
        rotation_field: Some(MODEL_FIELDS[3].to_string()),
        growth_field: Some(MODEL_FIELDS[1].to_string()),
        ..PointModel::default()
    };
    if let Some(l) = s.map_mut().layer_mut(id) {
        l.model = Some(model);
    }
    let mut out = json!({"layer": id, "template": PLACE_TEMPLATE});
    if let Some(m) = designed {
        out["model"] = json!({"name": m.name, "triangles": m.triangles, "height": m.height});
        if let Some(pm) = s.map_mut().layer_mut(id).and_then(|l| l.model.as_mut()) {
            pm.mesh = Some(m);
        }
    } else if imported {
        let mut mp = json!({"layer": id});
        for k in ["path", "data"] {
            if let Some(v) = ps(p, k) {
                mp[k] = json!(v);
            }
        }
        if let Some(n) = ps(p, "modelName") {
            mp["name"] = json!(n);
        }
        match s.run_part("layer.modelImport", &mp) {
            Ok(r) => {
                // The import keeps the fields of height and turn.
                if let Some(m) = s.map_mut().layer_mut(id).and_then(|l| l.model.as_mut()) {
                    m.height_field = Some(MODEL_FIELDS[2].to_string());
                    m.rotation_field = Some(MODEL_FIELDS[3].to_string());
                }
                out["model"] = r;
            }
            Err(e) => {
                // Nothing is left behind: the empty layer goes again.
                let _ = s.run_part("layer.remove", &json!({"layer": id}));
                s.active_layer = before;
                return Err(e);
            }
        }
    }
    let defaults = if imported { json!({"turn": 0}) } else { json!({"model": "tree", "turn": 0}) };
    s.run_part(
        "edit.template",
        &json!({"layer": id, "name": PLACE_TEMPLATE, "defaults": defaults, "description": "A 3D model where you click"}),
    )?;
    Ok(out)
}

/// A plant grown to a design (`layer.modelLayer`'s `"design"`), as a model kept in the project.
fn design_mesh(d: &Value) -> Result<rustgis_map::models::MeshModel, String> {
    use rustgis_map::models::{MeshModel, ModelKind};
    use rustgis_map::plants::{Tweak, design};
    let name = d.get("plant").and_then(Value::as_str).ok_or("design.plant is required")?;
    let kind = ModelKind::parse(name).ok_or_else(|| format!("unknown plant '{name}'"))?;
    let plant = kind.plant().ok_or_else(|| format!("{name} isn't a plant that grows to a design"))?;
    let num = |k: &str| d.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
    let growth = match d.get("growth") {
        Some(Value::String(t)) if kind == ModelKind::Rice => {
            rustgis_map::plants::rice_stage(t).map(|v| v as f64).ok_or_else(|| format!("unknown rice stage '{t}'"))?
        }
        _ => num("growth").unwrap_or(kind.default_growth()),
    };
    let colour = |k: &str| -> Result<Option<[f64; 3]>, String> {
        match d.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(c)) => {
                let c = rustgis_map::Rgba::from_hex(c).ok_or_else(|| format!("design.{k} must be #RRGGBB"))?;
                Ok(Some([f64::from(c.r()) / 255.0, f64::from(c.g()) / 255.0, f64::from(c.b()) / 255.0]))
            }
            Some(_) => Err(format!("design.{k} must be #RRGGBB")),
        }
    };
    let tweak = Tweak {
        branching: num("branching").unwrap_or(1.0),
        leaves: num("leaves").unwrap_or(1.0),
        leaf_size: num("leafSize").unwrap_or(1.0),
        gnarl: num("gnarl").unwrap_or(1.0),
        fruit: num("fruit"),
        leaf: colour("leafColor")?,
        bark: colour("barkColor")?,
    };
    let seed = num("seed").map_or(0, |v| v.clamp(0.0, f64::from(u32::MAX)) as u32);
    let mesh = design(plant, growth, seed, tweak);
    let triangles = mesh.triangles.len();
    if triangles == 0 {
        return Err("the design grew nothing".into());
    }
    if triangles > rustgis_data::mesh3d::MAX_TRIANGLES {
        return Err(format!(
            "the design has {triangles} triangles, more than {} a model may have: fewer branches or leaves",
            rustgis_data::mesh3d::MAX_TRIANGLES
        ));
    }
    let height = f64::from(mesh.height());
    Ok(MeshModel { name: format!("{} (my design)", kind.label()), data: mesh.pack(), triangles, height })
}

fn model_import(s: &mut Session, p: &Value) -> CmdResult {
    use base64::Engine;
    use rustgis_map::models::{MAX_MODEL_HEIGHT, MeshModel, ModelKind};
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Point {
        return Err("3D models stand on point layers".into());
    }
    let add = b(p, "add").unwrap_or(false);
    let height = match p.get("height") {
        None | Some(Value::Null) => None,
        Some(v) => {
            Some(v.as_f64().filter(|h| h.is_finite() && *h > 0.0 && *h <= MAX_MODEL_HEIGHT).ok_or("height is above 0, up to 500 metres")?)
        }
    };
    let mut m = match p.get("design").filter(|d| !d.is_null()) {
        Some(d) => design_mesh(d)?,
        None => {
            let max = rustgis_data::mesh3d::MAX_FILE;
            let (bytes, mtl, file) = match (ps(p, "data"), ps(p, "path")) {
                (Some(d), _) => {
                    if d.len() as u64 > max / 3 * 4 {
                        return Err("the model file is too large".into());
                    }
                    (base64::engine::general_purpose::STANDARD.decode(d.trim()).map_err(|_| "data must be base64".to_string())?, None, None)
                }
                (None, Some(path)) => {
                    let path = std::path::Path::new(path);
                    let bytes = crate::project::read_file(path, max)?;
                    // An OBJ's materials, in the .mtl beside it.
                    let mtl = path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("obj"))
                        .then(|| crate::project::read_file(&path.with_extension("mtl"), 8 << 20).ok())
                        .flatten()
                        .and_then(|b| String::from_utf8(b).ok());
                    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned());
                    (bytes, mtl, stem)
                }
                (None, None) => return Err("path, data or design is required".into()),
            };
            let (mesh, report) = rustgis_data::mesh3d::read(&bytes, mtl.as_deref()).map_err(|e| e.to_string())?;
            let name = ps(p, "name").map(str::to_string).or(file).unwrap_or_else(|| "Model".into());
            if report.textures_averaged > 0 {
                s.notify(
                    format!(
                        "'{name}': {} textures are drawn as their average colour (KHGIS doesn't drape textures on models)",
                        report.textures_averaged
                    ),
                    false,
                );
            }
            if report.skipped_primitives > 0 {
                s.notify(
                    format!("'{name}': {} parts that aren't triangles (points, lines) were left out", report.skipped_primitives),
                    false,
                );
            }
            if report.reduced_from > 0 {
                s.notify(
                    format!(
                        "'{name}': its {} triangles were reduced to {}, the most a model keeps (reduce its faces in Rupa 3D Studio for finer control)",
                        report.reduced_from,
                        mesh.triangles.len()
                    ),
                    false,
                );
            }
            let natural = f64::from(mesh.height());
            MeshModel { name, data: mesh.pack(), triangles: mesh.triangles.len(), height: natural }
        }
    };
    if let Some(n) = ps(p, "name").filter(|n| !n.trim().is_empty()) {
        m.name = n.trim().to_string();
    }
    let l = s.map().layer(id).ok_or("no such layer")?;
    let mut model = l.model.clone().unwrap_or_default();
    if add {
        // Named apart from the built-in models, so a point naming it isn't read as one of them.
        if ModelKind::parse(&m.name).is_some() {
            m.name = format!("{} (own)", m.name);
        }
        // Its points name it in the model field (a layer made by New 3D Model Layer has one); a
        // height is each point's, in the height field.
        if model.mesh.is_some() || !model.kind_field.as_deref().is_some_and(|f| l.dataset.field_index(f).is_some()) {
            return Err(format!("'{}' has no model field to name its models by: make one with New 3D Model Layer", l.name));
        }
        match model.meshes.iter_mut().find(|x| x.name == m.name) {
            Some(x) => *x = m.clone(),
            None => model.meshes.push(m.clone()),
        }
    } else {
        model.mesh = Some(m.clone());
        model.kind_field = None;
        model.height = height;
    }
    with(s, p, |l| l.model = Some(model))?;
    Ok(json!({"name": m.name, "triangles": m.triangles, "height": m.height}))
}

/// `layer.buildings3d`: an OpenStreetMap, Overture or CityJSON buildings layer in 3D in one step,
/// its own fields read: height, floors, base, roof shape and height, and its type by the Khmer
/// preset. A field it doesn't have is left out; the rest of the extrusion is kept.
fn buildings3d(s: &mut Session, p: &Value) -> CmdResult {
    use rustgis_map::roof::{BuildingTypes, Roof, RoofShape, khmer_building_types};
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    if l.geometry_type() != GeometryType::Polygon {
        return Err("buildings in 3D raise polygon layers".into());
    }
    let ds = &l.dataset;
    let find = |names: &[&str]| names.iter().find_map(|n| ds.field_index(n).and_then(|i| ds.fields.get(i)).map(|f| f.name.clone()));
    let height = find(&["height", "building:height", "measuredHeight", "Height", "HEIGHT"]);
    let floors = find(&["building:levels", "num_floors", "levels", "storeysAboveGround", "floors"]);
    let base = find(&["min_height", "building:min_height", "min_floor"]);
    let shape = find(&["roof:shape", "roof_shape", "roofType", "roof"]);
    let roof_h = find(&["roof:height", "roof_height"]);
    let kind = find(&["building", "class", "subtype", "type", "function"]);
    let mut x = l.extrusion.clone().unwrap_or(rustgis_map::effects::Extrusion { height: 6.0, ..Default::default() });
    x.field = height.clone();
    x.floors_field = floors.clone();
    x.base_field = base.clone();
    if shape.is_some() || roof_h.is_some() {
        let mut r = x.roof.clone().unwrap_or(Roof { shape: RoofShape::Flat, ..Roof::default() });
        r.shape_field = shape.clone();
        r.height_field = roof_h.clone();
        x.roof = Some(r);
    }
    if let Some(k) = &kind {
        x.types = Some(BuildingTypes { field: k.clone(), types: khmer_building_types() });
    }
    with(s, p, |l| l.extrusion = Some(x))?;
    Ok(json!({"height": height, "floors": floors, "base": base, "roofShape": shape, "roofHeight": roof_h, "type": kind}))
}

/// `layer.floors`: walls as high as each feature's floors times a floor's height, where the
/// height field gives no number (as CityEngine's building rules count floors).
fn floors(s: &mut Session, p: &Value) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map().layer(id).ok_or("no such layer")?;
    let x = l.extrusion.as_ref().ok_or("turn extrusion on first (Layer Extrusion)")?;
    let mut field = x.floors_field.clone();
    let mut height = x.floor_height;
    if let Some(f) = field_param(p, "field")? {
        field = f.map(|n| numeric_field(&l.dataset, &n)).transpose()?;
    }
    if let Some(v) = p.get("floorHeight") {
        height = v.as_f64().filter(|h| h.is_finite() && (0.5..=100.0).contains(h)).ok_or("floorHeight is 0.5 to 100 metres")?;
    }
    let out = json!({"field": field, "floorHeight": height});
    change_extrusion(s, p, |x| {
        x.floors_field = field;
        x.floor_height = height;
    })?;
    Ok(out)
}

fn change_extrusion(s: &mut Session, p: &Value, f: impl FnOnce(&mut Extrusion)) -> CmdResult {
    let id = s.layer_id(p)?;
    let l = s.map_mut().layer_mut(id).ok_or("no such layer")?;
    let x = l.extrusion.as_mut().ok_or("turn extrusion on first (Layer Extrusion)")?;
    f(x);
    Ok(Value::Null)
}

/// Binds the primary target and literal mask, retaining names resolved by earlier planned steps.
fn mask_inputs(input: &super::InputContext<'_>, p: &Value) -> Result<super::Inputs, String> {
    let mut inputs = super::Inputs::single_layer(input, p)?;
    if let Some((name, values)) = mask_name(p)? {
        // Preserve known live validation, binding the polygon or raster found; future names are
        // bound by the planner and checked against the actual mask and target when the handler runs.
        let map = input.map();
        if map.layer_by_name(name).is_some() {
            let mask = mask_layer(map, name, values.is_some(), input.layer_id(p).ok())?;
            inputs.extend(super::Inputs::layers([(map, mask)]));
        } else {
            inputs.extend(super::Inputs::named(map, [name])?);
        }
    }
    Ok(inputs)
}

/// Parses the optional literal mask exactly as the mask handler consumes it: the layer it names,
/// and for a raster's values (#3147) the range they show the layer in.
fn mask_name(p: &Value) -> Result<Option<(&str, Option<ValueMask>)>, String> {
    match p.get("mask") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(n)) if n.trim().is_empty() => Ok(None),
        Some(Value::String(n)) => Ok(Some((n, None))),
        Some(m @ Value::Object(_)) => {
            let name = ps(m, "raster").ok_or(r#"a raster mask names its raster: {"raster": layer, "min"?, "max"?}"#)?;
            // A number, or a numeric string as forms send it; left out or null, an open end.
            let number = |k: &str, what: &str| match m.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(_) => f(m, k).map(Some).ok_or_else(|| format!("{k} is {what}")),
            };
            let inside = match m.get("inside") {
                None | Some(Value::Null) => true,
                Some(v) => super::bool_value(v).ok_or("inside is true or false")?,
            };
            let values = ValueMask {
                raster: name.to_string(),
                min: number("min", "a number, or null for an open end")?,
                max: number("max", "a number, or null for an open end")?,
                inside,
                feather: number("feather", "0 or more, in the raster's units")?.unwrap_or(0.0),
            };
            values.check()?;
            Ok(Some((name, Some(values))))
        }
        Some(_) => Err(r#"mask is a polygon layer's name, {"raster": layer, …} or null"#.into()),
    }
}

/// Validates a live polygon (or with `values`, raster) mask, including the self-mask refusal: the
/// first layer of that name and kind, past any other named so, as the renderer finds it, which
/// also passes over the layer itself for a raster mask.
fn mask_layer<'a>(map: &'a rustgis_map::Map, name: &str, values: bool, id: Option<u32>) -> Result<&'a rustgis_map::Layer, String> {
    let kind = |l: &&rustgis_map::Layer| if values { l.is_raster() } else { l.geometry_type() == GeometryType::Polygon };
    let mut named = map.layers.iter().filter(|l| l.name.eq_ignore_ascii_case(name)).filter(kind);
    let first = named.next().ok_or_else(|| format!("no {} layer '{name}'", if values { "raster" } else { "polygon" }))?;
    if Some(first.id) != id {
        return Ok(first);
    }
    match named.next() {
        Some(other) if values => Ok(other),
        _ => Err("a layer can't mask itself".into()),
    }
}

/// Resolves and validates the literal mask against the actual execution map: a polygon layer's
/// name, or a raster's values, under the layer's own name.
fn mask_of(input: &impl super::InputSource, p: &Value, id: u32) -> Result<(Option<String>, Option<ValueMask>), String> {
    let context = input.input_context();
    let Some((name, values)) = mask_name(p)? else { return Ok((None, None)) };
    let name = mask_layer(context.map(), name, values.is_some(), Some(id))?.name.clone();
    Ok(match values {
        Some(values) => (None, Some(ValueMask { raster: name, ..values })),
        None => (Some(name), None),
    })
}
