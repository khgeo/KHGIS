//! A chart as a file for a journal: as wide as one of its columns or its page, its words the size
//! they are printed at, as vectors (PDF, SVG) or as many dots an inch as asked (TIFF, PNG).

use rustgis_map::Layer;
use tiny_skia::Pixmap;

use super::{PlotSpec, draw};
use crate::canvas::Canvas;

/// What a chart is written as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Tiff,
    Pdf,
    Svg,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Png, Format::Tiff, Format::Pdf, Format::Svg];

    pub fn ending(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Tiff => "tif",
            Format::Pdf => "pdf",
            Format::Svg => "svg",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Tiff => "TIFF",
            Format::Pdf => "PDF",
            Format::Svg => "SVG",
        }
    }
}

/// `spec`'s chart of `layer` as a file, `width_mm` wide and `ratio` as high as it is wide.
pub fn file(layer: &Layer, spec: &PlotSpec, (width_mm, ratio): (f64, f64), format: Format, dpi: f64) -> Result<Vec<u8>, String> {
    let (width_mm, ratio, dpi) = (width_mm.clamp(20.0, 600.0), ratio.clamp(0.1, 5.0), dpi.clamp(72.0, 1200.0));
    let vectors = matches!(format, Format::Pdf | Format::Svg);
    // (What of a drawing is pixels all the same is this sharp.)
    let dpi = if vectors { 300.0 } else { dpi };
    let px = |mm: f64| (mm / 25.4 * dpi).round().clamp(16.0, 16_000.0) as u32;
    let (w, h) = (px(width_mm), px(width_mm * ratio));
    if u64::from(w) * u64::from(h) > 90_000_000 {
        return Err("too many dots: fewer an inch, or a narrower chart".into());
    }
    let mut c = if vectors { Canvas::recording(w, h) } else { Canvas::new(w, h) }.ok_or("too large a chart")?;
    draw(layer, spec, &mut c, (dpi / 72.0) as f32)?;
    match format {
        Format::Png => Ok(png(&c.into_pixmap(), dpi)?),
        Format::Tiff => Ok(tiff(&c.into_pixmap(), dpi)),
        Format::Pdf => {
            let d = c.into_drawing().ok_or("the chart can't be written as vectors")?;
            let page = crate::pdf::Page::drawing(d, width_mm, width_mm * ratio);
            Ok(crate::pdf::write(&[page], &spec.heading()))
        }
        Format::Svg => {
            let d = c.into_drawing().ok_or("the chart can't be written as vectors")?;
            crate::svg::drawing_svg(d, width_mm).map(String::into_bytes).ok_or_else(|| "the chart can't be written as vectors".into())
        }
    }
}

/// A PNG that says how many dots an inch it is.
fn png(pm: &Pixmap, dpi: f64) -> Result<Vec<u8>, String> {
    let bytes = pm.encode_png().map_err(|e| e.to_string())?;
    // After the header (8 bytes and the 25 of IHDR).
    let (Some(head), Some(rest)) = (bytes.get(..33), bytes.get(33..)) else { return Ok(bytes) };
    let each = ((dpi / 0.0254).round() as u32).to_be_bytes();
    let mut chunk = b"pHYs".to_vec();
    chunk.extend_from_slice(&each);
    chunk.extend_from_slice(&each);
    chunk.push(1);
    let mut out = head.to_vec();
    out.extend_from_slice(&9u32.to_be_bytes());
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&crc(&chunk).to_be_bytes());
    out.extend_from_slice(rest);
    Ok(out)
}

/// A PNG chunk's checksum.
fn crc(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ u32::from(*x), |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }))
}

/// A TIFF of red, green and blue on white, packed without loss (Deflate).
fn tiff(pm: &Pixmap, dpi: f64) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(pm.data().len() / 4 * 3);
    for p in pm.pixels() {
        let over = |c: u8| c.saturating_add(255 - p.alpha());
        rgb.extend_from_slice(&[over(p.red()), over(p.green()), over(p.blue())]);
    }
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6);
    let mut out = b"II*\0".to_vec();
    // The pixels, then what doesn't fit in the directory, then the directory.
    let pixels = 8u32;
    let extra = pixels + data.len() as u32 + (data.len() as u32 & 1);
    out.extend_from_slice(&(extra + 22).to_le_bytes());
    out.extend_from_slice(&data);
    if data.len() & 1 == 1 {
        out.push(0);
    }
    [8u16, 8, 8].iter().for_each(|b| out.extend_from_slice(&b.to_le_bytes()));
    for _ in 0..2 {
        out.extend_from_slice(&((dpi * 100.0).round() as u32).to_le_bytes());
        out.extend_from_slice(&100u32.to_le_bytes());
    }
    // (Tag, type: 3 a short, 4 a long, 5 a fraction; how many; the value or where it is.)
    let tags: [(u16, u16, u32, u32); 13] = [
        (256, 4, 1, pm.width()),
        (257, 4, 1, pm.height()),
        (258, 3, 3, extra),
        (259, 3, 1, 8),
        (262, 3, 1, 2),
        (273, 4, 1, pixels),
        (277, 3, 1, 3),
        (278, 4, 1, pm.height()),
        (279, 4, 1, data.len() as u32),
        (282, 5, 1, extra + 6),
        (283, 5, 1, extra + 14),
        (284, 3, 1, 1),
        (296, 3, 1, 2),
    ];
    out.extend_from_slice(&(tags.len() as u16).to_le_bytes());
    for (tag, ty, n, v) in tags {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&ty.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}
