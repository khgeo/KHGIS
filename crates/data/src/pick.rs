//! A dataset cut down to what is wanted of it in a file: some of its rows, some of its fields,
//! its shapes made points, text or nothing.

use crate::raster::Crs;
use crate::{Dataset, Feature, Field, FieldType, Geometry, GeometryType, Value};

/// Keeps `rows` of `ds`, in that order.
pub fn keep_rows(ds: &mut Dataset, rows: &[usize]) {
    let kept: Vec<Feature> = rows.iter().filter_map(|&r| ds.features.get(r).cloned()).collect();
    ds.features = kept.into();
}

/// Makes each shape of `ds` a point in the middle of it, or, unless `points`, nothing.
pub fn reduce_shapes(ds: &mut Dataset, points: bool) {
    let rows: Vec<Feature> = ds
        .features
        .iter()
        .map(|f| Feature {
            geometry: f.geometry.as_ref().filter(|_| points).and_then(Geometry::label_point).map(Geometry::Point),
            ..f.clone()
        })
        .collect();
    ds.features = rows.into();
    ds.geometry_type = if points { GeometryType::Point } else { GeometryType::None };
}

/// Keeps the fields `at` of `ds`, in that order.
pub fn keep_fields(ds: &mut Dataset, at: &[usize]) {
    let rows: Vec<Feature> = ds
        .features
        .iter()
        .map(|f| Feature { attrs: at.iter().map(|i| f.attrs.get(*i).cloned().unwrap_or_default()).collect(), ..f.clone() })
        .collect();
    ds.fields = at.iter().filter_map(|i| ds.fields.get(*i).cloned()).collect();
    ds.features = rows.into();
}

/// The values of field `at` as text, for [`put_first`].
pub fn as_texts(ds: &Dataset, at: usize) -> Vec<Value> {
    ds.features.iter().map(|f| f.attrs.get(at).filter(|v| !v.is_null()).map_or(Value::Null, |v| Value::Text(v.to_string()))).collect()
}

/// Puts a text field `name` holding `values` before the others.
pub fn put_first(ds: &mut Dataset, name: &str, values: Vec<Value>) {
    let rows: Vec<Feature> = ds
        .features
        .iter()
        .zip(values)
        .map(|(f, v)| {
            let mut f = f.clone();
            f.attrs.insert(0, v);
            f
        })
        .collect();
    ds.fields.insert(0, Field::new(name, FieldType::Text));
    ds.features = rows.into();
}

/// Puts each feature's shape, in `crs`, in a last column named WKT, and leaves it without one.
pub fn shapes_as_text(ds: &mut Dataset, crs: Crs) -> Result<(), String> {
    let mut out = ds.in_crs(crs)?.into_owned();
    let mut name = "WKT".to_string();
    while out.field_index(&name).is_some() {
        name.push('_');
    }
    let rows: Vec<Feature> = out
        .features
        .iter()
        .map(|f| {
            let mut f = f.clone();
            let text = f.geometry.take().map(|g| crate::interop::wkt(&g));
            f.attrs.resize(out.fields.len(), Value::Null);
            f.attrs.push(text.map_or(Value::Null, Value::Text));
            f
        })
        .collect();
    out.features = rows.into();
    out.fields.push(Field::new(name, FieldType::Text));
    out.geometry_type = GeometryType::None;
    *ds = out;
    Ok(())
}
