//! What Export Features writes of a layer: which features (the selected ones, those a filter
//! matches, those in a part of the map), which fields and under what names, and with what shape.

use rustgis_data::loss::Notes;
use rustgis_data::raster::Crs;
use rustgis_data::{Dataset, pick};
use rustgis_geom::Extent;
use rustgis_map::Layer;
use serde_json::Value;

use super::exports::Room;
use super::{b, ps};
use crate::Session;

/// The parameters that pick, beside `share.exportLayer`'s own.
pub(super) const KEYS: [&str; 7] = ["selected", "filter", "extent", "fields", "aliases", "geometry", "nameField"];

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    AsIs,
    /// A point in the middle of each.
    Points,
    /// The attributes alone.
    None,
    /// The attributes, and the shape as text in a column of its own (a CSV's).
    Text,
}

/// What to write of the layer.
pub(super) struct Pick {
    /// The rows selected, of the features at hand.
    rows: Option<Vec<usize>>,
    filter: Option<String>,
    /// In longitude/latitude.
    extent: Option<Extent>,
    fields: Option<Vec<String>>,
    aliases: bool,
    shape: Shape,
    /// The field a KML or GPX names its places by.
    name: Option<String>,
}

/// What `p` picks of layer `l` for a file of type `ext`; `None` when it says nothing, so the
/// layer is written as it is.
pub(super) fn read(s: &Session, p: &Value, l: &Layer, ext: &str) -> Result<Option<Pick>, String> {
    if KEYS.iter().all(|k| p.get(*k).is_none_or(Value::is_null)) {
        return Ok(None);
    }
    if l.is_raster() {
        return Err("a raster has no features to pick".into());
    }
    let rows = b(p, "selected").unwrap_or(false).then(|| l.selection.clone());
    if rows.as_ref().is_some_and(Vec::is_empty) {
        return Err(format!("nothing is selected in {}", l.name));
    }
    let filter = ps(p, "filter").map(str::trim).filter(|f| !f.is_empty()).map(str::to_string);
    if let Some(f) = &filter {
        let mut whole = l.dataset.clone();
        // Read whole before the filter is, so a figure of the whole layer can be had.
        whole.windowed = false;
        rustgis_data::query::parse(f, &whole).map_err(|e| format!("filter: {e}"))?;
    }
    let extent = match p.get("extent") {
        None | Some(Value::Null) => None,
        Some(Value::String(v)) if v.eq_ignore_ascii_case("view") => Some(super::workspace::view_extent(s)),
        Some(Value::Array(a)) => {
            let n: Vec<f64> = a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect();
            match n.as_slice() {
                [w, s, e, n] if w <= e && s <= n => Some(Extent::new(*w, *s, *e, *n)),
                _ => return Err("extent is \"view\" or [west, south, east, north] in degrees".into()),
            }
        }
        Some(_) => return Err("extent is \"view\" or [west, south, east, north] in degrees".into()),
    };
    let fields = match p.get("fields") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => {
            let names: Vec<String> = a.iter().filter_map(Value::as_str).map(str::to_string).collect();
            if let Some(n) = names.iter().find(|n| l.dataset.field_index(n).is_none()) {
                return Err(format!("no field named '{n}'"));
            }
            Some(names)
        }
        Some(_) => return Err("fields is a list of field names".into()),
    };
    let shape = match ps(p, "geometry").unwrap_or("asIs") {
        "asIs" => Shape::AsIs,
        "points" => Shape::Points,
        "none" if matches!(ext, "csv" | "geojson" | "parquet" | "geoparquet" | "gpkg") => Shape::None,
        "none" => return Err(format!("a .{ext} file holds features with a shape: export the attributes alone to .csv")),
        "wkt" if ext == "csv" => Shape::Text,
        "wkt" => return Err("geometry wkt is for a .csv file".into()),
        other => return Err(format!("geometry is asIs, points, none or wkt, not '{other}'")),
    };
    let name = ps(p, "nameField").filter(|n| !n.is_empty()).map(str::to_string);
    if let Some(n) = &name {
        if !matches!(ext, "kml" | "kmz" | "gpx") {
            return Err("nameField is for a .kml, .kmz or .gpx file".into());
        }
        l.dataset.field_index(n).ok_or_else(|| format!("no field named '{n}'"))?;
    }
    Ok(Some(Pick { rows, filter, extent, fields, aliases: b(p, "aliases").unwrap_or(false), shape, name }))
}

impl Pick {
    /// Layer `l` with only what is picked, for the file `path`, and what there is to say of it.
    pub(super) fn of(&self, l: &Layer, path: &str, crs: Option<Crs>, download: Option<Room>) -> Result<(Layer, Notes), String> {
        let mut notes = Notes::new();
        // The selected features are at hand; the rest of a layer read in place is read now.
        let mut ds = if l.is_streamed() && self.rows.is_none() {
            let (ds, lost) = match download {
                Some(room) => super::exports::read_for_download(l, room)?,
                None => l.load_all_counted()?,
            };
            notes.extend(super::share::read_notes(path, &l.name, &lost));
            ds
        } else {
            l.dataset.clone()
        };
        ds.windowed = false;
        self.features(l, path, &mut ds, &mut notes)?;
        self.columns(&mut ds);
        if self.shape == Shape::Text {
            pick::shapes_as_text(&mut ds, crs.unwrap_or(Crs::LonLat))?;
        }
        let mut out = l.clone();
        out.dataset = ds;
        out.source = None;
        out.definition_query = None;
        out.selection.clear();
        Ok((out, notes))
    }

    /// Keeps the features picked, of those the layer's own filter shows.
    fn features(&self, l: &Layer, path: &str, ds: &mut Dataset, notes: &mut Notes) -> Result<(), String> {
        let mut report = rustgis_data::export::QueryReport::default();
        let shown = l.definition_query.as_deref().and_then(|q| match rustgis_data::query::parse(q, ds) {
            Ok(e) => Some(e),
            Err(e) => {
                report.parse_error = Some(e);
                None
            }
        });
        let filter = self.filter.as_deref().map(|f| rustgis_data::query::parse(f, ds).map_err(|e| format!("filter: {e}"))).transpose()?;
        let lonlat = self.extent.map(|_| ds.lonlat_conversion()).transpose()?;
        let rows: Box<dyn Iterator<Item = usize>> = match &self.rows {
            Some(rows) => Box::new(rows.iter().copied()),
            None => Box::new(0..ds.features.len()),
        };
        let mut kept: Vec<usize> = Vec::new();
        for r in rows.filter(|r| *r < ds.features.len()) {
            if shown.as_ref().is_some_and(|e| !rustgis_data::query::eval(e, ds, r)) {
                report.filtered += 1;
                continue;
            }
            if filter.as_ref().is_some_and(|e| !rustgis_data::query::eval(e, ds, r)) {
                continue;
            }
            if let (Some(within), Some(to)) = (&self.extent, &lonlat) {
                let shape = ds.features.geometry(r);
                if !shape.is_some_and(|g| Dataset::geometry_to_lonlat_by(to, g).is_ok_and(|g| g.intersects_extent(within))) {
                    continue;
                }
            }
            kept.push(r);
        }
        if kept.is_empty() {
            return Err(format!("no feature of {} is picked: nothing to export", l.name));
        }
        pick::keep_rows(ds, &kept);
        if matches!(self.shape, Shape::Points | Shape::None) {
            pick::reduce_shapes(ds, self.shape == Shape::Points);
        }
        notes.extend(super::share::query_export_note(path, &l.name, &report).map(|n| n.english()));
        Ok(())
    }

    /// Keeps the fields picked, in the order given, under their aliases when asked.
    fn columns(&self, ds: &mut Dataset) {
        let names = self.name.as_ref().and_then(|n| ds.field_index(n)).map(|i| pick::as_texts(ds, i));
        if let Some(fields) = &self.fields {
            let at: Vec<usize> = fields.iter().filter_map(|n| ds.field_index(n)).collect();
            pick::keep_fields(ds, &at);
        }
        if self.aliases {
            let mut used = std::collections::HashSet::new();
            for f in &mut ds.fields {
                let name = f.alias.take().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).unwrap_or_else(|| f.name.clone());
                // Two fields of one name can't be told apart: the second is name_2.
                let mut free = name.clone();
                let mut n = 2;
                while !used.insert(free.to_lowercase()) {
                    free = format!("{name}_{n}");
                    n += 1;
                }
                f.name = free;
            }
        }
        // The writers name a place by its first field called name.
        if let Some(names) = names {
            pick::put_first(ds, "name", names);
        }
    }
}

/// How a CSV is written: what is between its values, and whether it starts with the mark that tells
/// Excel its text is UTF-8 (without it Khmer opens there as signs).
#[derive(Clone, Copy)]
pub(super) struct Dress {
    separator: u8,
    mark: bool,
}

impl Dress {
    /// What `p` asks of a file of type `ext`; `None` for a CSV as it is always written.
    pub(super) fn read(p: &Value, ext: &str) -> Result<Option<Dress>, String> {
        let separator = match ps(p, "separator").unwrap_or("comma") {
            "comma" | "," => b',',
            "semicolon" | ";" => b';',
            "tab" | "\t" => b'\t',
            "pipe" | "|" => b'|',
            other => return Err(format!("separator is comma, semicolon, tab or pipe, not '{other}'")),
        };
        let mark = b(p, "forExcel").unwrap_or(false);
        if separator == b',' && !mark {
            return Ok(None);
        }
        if ext != "csv" {
            return Err("separator and forExcel are for a .csv file".into());
        }
        Ok(Some(Dress { separator, mark }))
    }

    /// The CSV written, in memory (`held`) or at `path`, dressed.
    pub(super) fn apply(self, path: &str, held: &mut Option<std::sync::Arc<Vec<u8>>>) -> Result<(), String> {
        if let Some(bytes) = held {
            let mut out = Vec::with_capacity(bytes.len() + 3);
            rustgis_data::io::dress_csv(bytes.as_slice(), &mut out, self.separator, self.mark).map_err(|e| format!("{path}: {e}"))?;
            *bytes = std::sync::Arc::new(out);
            return Ok(());
        }
        let path = std::path::Path::new(path);
        let part = path.with_extension("csv.part");
        let dressed = (|| {
            use std::io::Write;
            let from = std::fs::File::open(path)?;
            let mut to = std::io::BufWriter::new(std::fs::File::create(&part)?);
            rustgis_data::io::dress_csv(from, &mut to, self.separator, self.mark)?;
            to.flush()
        })();
        dressed.and_then(|()| std::fs::rename(&part, path)).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("{}: {e}", path.display())
        })
    }
}
