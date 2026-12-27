//! AutoCAD drawings: DWG and binary DXF turned into the ASCII DXF that [`crate::dxf`] reads, the
//! coordinate system a drawing may give, and layers written as a DXF or DWG drawing.
//!
//! The file formats themselves are read and written by `acadrust`; what a drawing's entities
//! become is decided in one place, the DXF reader, so a DWG and its DXF give the same layers.

use std::borrow::Cow;
use std::io::Cursor;

use acadrust::entities::{BoundaryEdge, BoundaryPath, Hatch, LwPolyline, Point, PolylineEdge, Text};
use acadrust::entities::{TextHorizontalAlignment, TextVerticalAlignment};
use acadrust::tables::{Layer, TextStyle};
use acadrust::types::{Color, DxfVersion, Vector2, Vector3};
use acadrust::{CadDocument, DwgReadOptions, DwgReader, DwgWriter, DxfReader, DxfReaderConfiguration, DxfWriter, EntityType};
use rustgis_geom::Coord;

use crate::{DataError, Geometry, Result};

/// The most bytes a drawing's parts may take once unpacked: a small damaged file can claim far more.
const MAX_UNPACKED: usize = if cfg!(target_arch = "wasm32") { 512 << 20 } else { 2 << 30 };

/// The drawing types written, by extension.
pub const WRITTEN: [&str; 2] = ["dxf", "dwg"];

pub fn is_written(ext: &str) -> bool {
    WRITTEN.contains(&ext)
}

/// Whether bytes are a DWG drawing: they start with its version, "AC1032" and the like.
pub fn is_dwg(bytes: &[u8]) -> bool {
    bytes.starts_with(b"AC1") && bytes.get(3..6).is_some_and(|v| v.iter().all(u8::is_ascii_digit))
        || bytes.starts_with(b"AC2.")
        || bytes.starts_with(b"MC0.0")
}

/// Whether bytes are a binary DXF.
pub fn is_binary_dxf(bytes: &[u8]) -> bool {
    bytes.starts_with(b"AutoCAD Binary DXF")
}

/// A drawing's bytes as an ASCII DXF: as they are when they are one, else converted.
pub fn as_dxf<'a>(name: &str, bytes: &'a [u8]) -> Result<Cow<'a, [u8]>> {
    let said = |e: &dyn std::fmt::Display| DataError::Format(format!("{name}: {e}"));
    let doc = if is_dwg(bytes) {
        let options = DwgReadOptions::failsafe().with_max_decompressed_bytes(MAX_UNPACKED).without_roundtrip_data();
        DwgReader::from_stream_with_options(Cursor::new(bytes.to_vec()), options).read().map_err(|e| said(&e))?
    } else if is_binary_dxf(bytes) {
        let config = DxfReaderConfiguration { failsafe: true, ..Default::default() };
        DxfReader::from_reader(Cursor::new(bytes.to_vec())).and_then(|r| r.with_configuration(config).read()).map_err(|e| said(&e))?
    } else {
        return Ok(Cow::Borrowed(bytes));
    };
    crate::progress::check()?;
    DxfWriter::new(&doc).write_to_vec().map(Cow::Owned).map_err(|e| said(&e))
}

/// The coordinate system a drawing gives, as `EPSG:n`: the one set with AutoCAD's Geographic
/// Location, which few drawings have.
pub fn declared_crs(dxf: &[u8]) -> Option<String> {
    // The last one named: before it, only the class that says what it is.
    let named = b"AcDbGeoData";
    let at = dxf.windows(named.len()).rposition(|w| w == named)?;
    // Its definition is XML in pieces of up to 255 characters, each after a code line of its own.
    let text = String::from_utf8_lossy(dxf.get(at..dxf.len().min(at + 200_000))?);
    let mut lines = text.lines().skip(1);
    let mut xml = String::new();
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        match code.trim() {
            "0" => break,
            "301" | "303" => xml.push_str(value),
            _ => {}
        }
    }
    // <Alias id="32648" type="CoordinateSystem"> … <Namespace>EPSG Code</Namespace> </Alias>
    xml.split("<Alias ").skip(1).map(|a| a.split("</Alias>").next().unwrap_or(a)).find_map(|a| {
        let id = a.split("id=\"").nth(1)?.split('"').next()?;
        let ours = a.contains("EPSG") && a.contains("CoordinateSystem") && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
        ours.then(|| format!("EPSG:{id}"))
    })
}

/// The system a drawing of a place in Cambodia is likely in, by where it lies: metres of UTM zone
/// 48N, or longitude and latitude. Its header's extents say where; a guess to start a choice with.
pub fn likely_crs(dxf: &[u8]) -> Option<&'static str> {
    let head = String::from_utf8_lossy(dxf.get(..dxf.len().min(1 << 20))?);
    let at = |name: &str| -> Option<(f64, f64)> {
        let mut lines = head.get(head.find(name)?..)?.lines().skip(1);
        let mut value = |code: &str| -> Option<f64> { (lines.next()?.trim() == code).then(|| lines.next()?.trim().parse().ok())? };
        Some((value("10")?, value("20")?))
    };
    let (a, b) = (at("$EXTMIN")?, at("$EXTMAX")?);
    let within = |x: (f64, f64), y: (f64, f64)| [a, b].iter().all(|p| (x.0..=x.1).contains(&p.0) && (y.0..=y.1).contains(&p.1));
    if a.0 > b.0 || a.1 > b.1 {
        None
    } else if within((180_000.0, 850_000.0), (1_100_000.0, 1_650_000.0)) {
        Some("EPSG:32648")
    } else if within((102.0, 108.0), (9.0, 15.0)) {
        Some("EPSG:4326")
    } else {
        None
    }
}

/// A layer to write: its name, its colour and what it draws, from the bottom up.
#[derive(Clone, Debug, Default)]
pub struct CadLayer {
    pub name: String,
    pub color: [u8; 3],
    pub items: Vec<CadItem>,
}

/// One feature: its shape in the drawing's coordinates and how it is drawn there.
#[derive(Clone, Debug)]
pub struct CadItem {
    pub shape: Geometry,
    /// Its height, for a contour or a spot height.
    pub z: f64,
    /// Its line's colour, where it isn't its layer's.
    pub color: Option<[u8; 3]>,
    /// A polygon's fill: a solid hatch behind its outline.
    pub fill: Option<[u8; 3]>,
    pub label: Option<CadLabel>,
}

/// A text, on the layer's own text layer (its name and " text").
#[derive(Clone, Debug)]
pub struct CadLabel {
    pub text: String,
    pub at: Coord,
    /// Its height in the drawing's units and its turn in degrees, anticlockwise.
    pub height: f64,
    pub turn: f64,
}

/// A name AutoCAD takes for a layer: without the characters it keeps for itself.
fn layer_name(name: &str, used: &mut std::collections::HashSet<String>) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>/\\\":;?*|,=`".contains(c) { '_' } else { c }).collect();
    let clean: String = clean.trim().chars().take(200).collect();
    let base = if clean.is_empty() || clean == "0" { "Layer".to_string() } else { clean };
    let mut out = base.clone();
    let mut n = 2;
    while !used.insert(out.to_lowercase()) {
        out = format!("{base} {n}");
        n += 1;
    }
    out
}

/// Whether text needs a font with Khmer, which AutoCAD's usual ones lack.
fn is_khmer(s: &str) -> bool {
    s.chars().any(|c| ('\u{1780}'..='\u{17ff}').contains(&c))
}

/// The layers as a DXF or DWG drawing (of AutoCAD 2010, which later ones and other CAD programs
/// open), its units metres when `metres`.
pub fn write(layers: &[CadLayer], dwg: bool, metres: bool) -> Result<Vec<u8>> {
    let said = |e: &dyn std::fmt::Display| DataError::Format(e.to_string());
    let mut doc = CadDocument::with_version(DxfVersion::AC1024);
    doc.header.insertion_units = if metres { 6 } else { 0 };
    // Points drawn as a small circle and cross, not a dot too small to see.
    doc.header.point_display_mode = 34;
    let khmer = layers.iter().flat_map(|l| &l.items).filter_map(|i| i.label.as_ref()).any(|l| is_khmer(&l.text));
    let mut style = TextStyle::new("KHGIS");
    // Leelawadee UI, which Windows has, holds Khmer too.
    (style.font_file, style.true_type_font) =
        if khmer { ("leelawui.ttf".into(), "Leelawadee UI".into()) } else { ("arial.ttf".into(), "Arial".into()) };
    doc.text_styles.add(style).map_err(|e| said(&e))?;
    let rgb = |c: [u8; 3]| Color::Rgb { r: c[0], g: c[1], b: c[2] };
    let mut used = std::collections::HashSet::new();
    let (mut low, mut high) = (Coord::new(f64::MAX, f64::MAX), Coord::new(f64::MIN, f64::MIN));
    for layer in layers {
        let name = layer_name(&layer.name, &mut used);
        doc.layers.add(Layer::with_color(name.clone(), rgb(layer.color))).map_err(|e| said(&e))?;
        let texts = layer.items.iter().any(|i| i.label.is_some()).then(|| layer_name(&format!("{name} text"), &mut used));
        if let Some(t) = &texts {
            doc.layers.add(Layer::with_color(t.clone(), rgb(layer.color))).map_err(|e| said(&e))?;
        }
        for (i, item) in layer.items.iter().enumerate() {
            if i % 1024 == 0 {
                crate::progress::check()?;
            }
            item.shape.for_each_coord(|c| {
                if c.is_finite() {
                    (low.x, low.y) = (low.x.min(c.x), low.y.min(c.y));
                    (high.x, high.y) = (high.x.max(c.x), high.y.max(c.y));
                }
            });
            for mut e in entities(item) {
                let common = e.common_mut();
                common.layer.clone_from(&name);
                let filled = matches!(e, EntityType::Hatch(_));
                if let Some(c) = if filled { item.fill } else { item.color }.filter(|c| filled || *c != layer.color) {
                    e.common_mut().color = rgb(c);
                }
                doc.add_entity(e).map_err(|e| said(&e))?;
            }
            if let (Some(l), Some(t)) = (&item.label, &texts)
                && !l.text.trim().is_empty()
                && l.at.is_finite()
            {
                let at = Vector3::new(l.at.x, l.at.y, item.z);
                let mut text =
                    Text::with_value(l.text.replace(['\r', '\n'], " "), at).with_height(l.height).with_rotation(l.turn.to_radians());
                text.style = "KHGIS".into();
                text.horizontal_alignment = TextHorizontalAlignment::Center;
                text.vertical_alignment = TextVerticalAlignment::Middle;
                text.alignment_point = Some(at);
                text.common.layer.clone_from(t);
                doc.add_entity(EntityType::Text(text)).map_err(|e| said(&e))?;
            }
        }
    }
    if low.x <= high.x {
        // What Zoom Extents shows, and what the drawing opens on.
        doc.header.model_space_extents_min = Vector3::new(low.x, low.y, 0.0);
        doc.header.model_space_extents_max = Vector3::new(high.x, high.y, 0.0);
        for v in doc.vports.iter_mut().filter(|v| v.name.eq_ignore_ascii_case("*Active")) {
            v.view_center = Vector2::new((low.x + high.x) / 2.0, (low.y + high.y) / 2.0);
            v.view_height = ((high.y - low.y).max((high.x - low.x) / 1.6) * 1.05).max(1e-6);
        }
    }
    let out = if dwg {
        let mut out = Cursor::new(Vec::new());
        DwgWriter::write_to_writer(&mut out, &doc).map(|()| out.into_inner())
    } else {
        DxfWriter::new(&doc).write_to_vec()
    };
    out.map_err(|e| said(&e))
}

/// What draws a feature: its fill, then its points or lines.
fn entities(item: &CadItem) -> Vec<EntityType> {
    let flat = |r: &[Coord]| -> Vec<Vector2> { r.iter().filter(|c| c.is_finite()).map(|c| Vector2::new(c.x, c.y)).collect() };
    // A closed line without its first point again at its end.
    let ring = |r: &[Coord]| {
        let mut pts = flat(r);
        if pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        pts
    };
    let line = |pts: Vec<Vector2>, closed: bool| {
        let mut l = LwPolyline::from_points(pts);
        (l.is_closed, l.elevation) = (closed, item.z);
        EntityType::LwPolyline(l)
    };
    let point = |c: &Coord| c.is_finite().then(|| EntityType::Point(Point::from_coords(c.x, c.y, item.z)));
    match &item.shape {
        Geometry::Point(c) => point(c).into_iter().collect(),
        Geometry::MultiPoint(pts) => pts.iter().filter_map(point).collect(),
        Geometry::Line(parts) => parts
            .iter()
            .filter_map(|p| {
                let closed = p.len() > 3 && p.first() == p.last();
                let pts = if closed { ring(p) } else { flat(p) };
                (pts.len() > 1).then(|| line(pts, closed))
            })
            .collect(),
        Geometry::Polygon(parts) => {
            let rings: Vec<Vec<Vector2>> = parts.iter().flatten().map(|r| ring(r)).filter(|r| r.len() > 2).collect();
            let mut out = Vec::new();
            if item.fill.is_some() && !rings.is_empty() {
                let mut h = Hatch::solid();
                h.elevation = item.z;
                for r in &rings {
                    let mut path = BoundaryPath::external();
                    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(r.clone(), true)));
                    h.add_path(path);
                }
                out.push(EntityType::Hatch(Box::new(h)));
            }
            out.extend(rings.into_iter().map(|r| line(r, true)));
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dxf;

    fn drawing() -> Vec<CadLayer> {
        let c = Coord::new;
        let item = |shape: Geometry, label: Option<CadLabel>| CadItem { shape, z: 12.5, color: None, fill: Some([200, 230, 200]), label };
        let ring = |a: f64, b: f64| vec![c(a, a), c(b, a), c(b, b), c(a, b), c(a, a)];
        let at = |x: f64| x + 490_000.0;
        let square = Geometry::Polygon(vec![vec![ring(at(0.0), at(20.0)), ring(at(5.0), at(10.0))]]);
        let label = CadLabel { text: "ផ្ទះ A1".into(), at: c(at(10.0), at(12.0)), height: 2.0, turn: 0.0 };
        vec![
            CadLayer { name: "Lots: A/B".into(), color: [10, 120, 60], items: vec![item(square, Some(label))] },
            CadLayer {
                name: "lots_ a_b".into(),
                color: [200, 0, 0],
                items: vec![
                    item(Geometry::Line(vec![vec![c(at(0.0), at(0.0)), c(at(3.0), at(4.0))]]), None),
                    item(Geometry::Point(c(at(1.0), at(2.0))), None),
                ],
            },
        ]
    }

    #[test]
    fn a_drawing_written_reads_back_the_same_from_dxf_and_dwg() {
        for dwg in [false, true] {
            let bytes = write(&drawing(), dwg, true).unwrap();
            assert_eq!(is_dwg(&bytes), dwg);
            let name = if dwg { "a.dwg" } else { "a.dxf" };
            let layers = dxf::layers(name, &bytes).unwrap();
            // Names AutoCAD takes, no two the same but for their case.
            for want in ["Lots_ A_B", "Lots_ A_B text", "lots_ a_b 2"] {
                assert!(layers.iter().any(|l| l == want), "{want}: {layers:?}");
            }
            let read = dxf::read(name, &bytes, &dxf::Options::default()).unwrap();
            let of = |kind: &str| read.iter().find(|(d, _)| d.name.ends_with(kind)).map(|(d, _)| d).unwrap();
            let line = of("lines");
            assert!(line.features.iter().any(|f| match &f.geometry {
                Some(Geometry::Line(p)) => p[0].len() == 2 && (p[0][1].x - 490_003.0).abs() < 1e-6 && (p[0][1].y - 490_004.0).abs() < 1e-6,
                _ => false,
            }));
            let points = of("points");
            let text = points.field_index("text").unwrap();
            assert!((0..points.features.len()).any(|r| points.value(r, text).to_string() == "ផ្ទះ A1"), "Khmer text is kept");
            assert_eq!(likely_crs(&as_dxf(name, &bytes).unwrap()), None, "not where Cambodia is");
        }
    }

    #[test]
    fn a_drawing_in_cambodia_is_known_by_where_it_lies() {
        let at = |x: f64, y: f64| {
            let line = Geometry::Line(vec![vec![Coord::new(x, y), Coord::new(x + 0.5, y + 0.5)]]);
            let item = CadItem { shape: line, z: 0.0, color: None, fill: None, label: None };
            let bytes = write(&[CadLayer { name: "a".into(), color: [0; 3], items: vec![item] }], false, true).unwrap();
            likely_crs(&bytes)
        };
        assert_eq!(at(489_100.0, 1_276_700.0), Some("EPSG:32648"));
        assert_eq!(at(104.9, 11.5), Some("EPSG:4326"));
        assert_eq!(at(10.0, 20.0), None);
        let xml = "AcDbGeoData\n  0\nX\nAcDbGeoData\n 90\n3\n303\n<Alias id=\"326\n301\n48\" type=\"CoordinateSystem\"><Namespace>EPSG Code</Namespace></Alias>\n  0\n";
        assert_eq!(declared_crs(xml.as_bytes()).as_deref(), Some("EPSG:32648"));
    }

    #[test]
    fn damaged_drawings_are_errors_not_panics() {
        let whole = write(&drawing(), true, true).unwrap();
        let mut seed = 88_172_645_463_325_252_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize
        };
        for i in 0..150 {
            let mut b = whole.clone();
            for _ in 0..=next() % 8 {
                let at = next() % b.len();
                b[at] = next() as u8;
            }
            if i % 3 == 0 {
                b.truncate(next() % whole.len());
            }
            let _ = dxf::read("a.dwg", &b, &dxf::Options::default());
        }
        assert!(dxf::read("a.dwg", b"AC1032", &dxf::Options::default()).is_err());
    }
}
