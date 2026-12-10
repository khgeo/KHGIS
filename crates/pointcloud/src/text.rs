//! Point clouds as text (XYZ, PTS, CSV, TXT: a point a line) and PLY (ASCII or binary vertices),
//! read a chunk at a time; PLY written for 3D programs and mesh tools.

use std::io::{BufRead, Write};

use crate::{PcError, Point, PointCloud, Result};

/// What a column of a text cloud holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Col {
    X,
    Y,
    Z,
    Intensity,
    R,
    G,
    B,
    Class,
    Skip,
}

fn col_of(name: &str) -> Col {
    match name.trim().trim_matches('"').to_ascii_lowercase().replace(['/', ' '], "_").as_str() {
        "x" | "//x" | "easting" | "e" => Col::X,
        "y" | "northing" | "n" => Col::Y,
        "z" | "elevation" | "height" | "h" => Col::Z,
        "i" | "intensity" | "scalar_intensity" | "reflectance" => Col::Intensity,
        "r" | "red" | "diffuse_red" => Col::R,
        "g" | "green" | "diffuse_green" => Col::G,
        "b" | "blue" | "diffuse_blue" => Col::B,
        "c" | "class" | "classification" | "scalar_classification" | "label" => Col::Class,
        _ => Col::Skip,
    }
}

/// Reads a text cloud a chunk at a time.
pub struct TextReader<R: BufRead> {
    r: R,
    cols: Option<Vec<Col>>,
    sep: Option<char>,
    /// PTS's intensity runs from -2048 to 2047.
    pts: bool,
    line: String,
    /// Lines that weren't points (a header kept as is, a damaged line).
    pub skipped: u64,
    done: bool,
}

impl<R: BufRead> TextReader<R> {
    pub fn new(r: R, pts: bool) -> Self {
        TextReader { r, cols: None, sep: None, pts, line: String::new(), skipped: 0, done: false }
    }

    fn split<'a>(&self, line: &'a str) -> Vec<&'a str> {
        match self.sep {
            Some(c) => line.split(c).map(str::trim).collect(),
            None => line.split_whitespace().collect(),
        }
    }

    pub fn read_into(&mut self, max: usize, pc: &mut PointCloud, source: Option<u16>) -> Result<usize> {
        let mut n = 0;
        while n < max && !self.done {
            self.line.clear();
            if self.r.read_line(&mut self.line)? == 0 {
                self.done = true;
                break;
            }
            let line = self.line.trim().to_string();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") && self.cols.is_some() {
                continue;
            }
            if self.sep.is_none() && self.cols.is_none() {
                self.sep = if line.contains(',') {
                    Some(',')
                } else if line.contains(';') {
                    Some(';')
                } else if line.contains('\t') {
                    Some('\t')
                } else {
                    None
                };
            }
            let parts = self.split(&line);
            if self.cols.is_none() {
                // A header names the columns.
                if parts.iter().any(|p| p.trim_matches('"').parse::<f64>().is_err()) {
                    let cols: Vec<Col> = parts.iter().map(|p| col_of(p)).collect();
                    if cols.contains(&Col::X) && cols.contains(&Col::Y) {
                        self.cols = Some(cols);
                    } else {
                        self.skipped += 1;
                    }
                    continue;
                }
                // PTS starts with the count of its points.
                if parts.len() == 1 {
                    continue;
                }
                self.cols = Some(match parts.len() {
                    3 => vec![Col::X, Col::Y, Col::Z],
                    4 => vec![Col::X, Col::Y, Col::Z, Col::Intensity],
                    6 => vec![Col::X, Col::Y, Col::Z, Col::R, Col::G, Col::B],
                    7 => vec![Col::X, Col::Y, Col::Z, Col::Intensity, Col::R, Col::G, Col::B],
                    k if k >= 8 => vec![Col::X, Col::Y, Col::Z, Col::Intensity, Col::R, Col::G, Col::B, Col::Class],
                    _ => vec![Col::X, Col::Y],
                });
            }
            let Some(cols) = &self.cols else { continue };
            let mut p = Point { return_number: 1, returns: 1, class: crate::class::CREATED, ..Point::default() };
            let mut rgb = [None::<f64>; 3];
            let mut got = 0;
            for (c, v) in cols.iter().zip(&parts) {
                let Ok(v) = v.trim_matches('"').parse::<f64>() else { continue };
                if !v.is_finite() {
                    continue;
                }
                match c {
                    Col::X => {
                        p.x = v;
                        got |= 1;
                    }
                    Col::Y => {
                        p.y = v;
                        got |= 2;
                    }
                    Col::Z => p.z = v,
                    Col::Intensity => {
                        p.intensity = if self.pts {
                            ((v + 2048.0) * 16.0).clamp(0.0, 65535.0) as u16
                        } else if (0.0..=1.0).contains(&v) && v.fract() != 0.0 {
                            (v * 65535.0) as u16
                        } else {
                            v.clamp(0.0, 65535.0) as u16
                        }
                    }
                    Col::R => rgb[0] = Some(v),
                    Col::G => rgb[1] = Some(v),
                    Col::B => rgb[2] = Some(v),
                    Col::Class => p.class = v.clamp(0.0, 255.0) as u8,
                    Col::Skip => {}
                }
            }
            if got != 3 {
                self.skipped += 1;
                continue;
            }
            if let [Some(r), Some(g), Some(b)] = rgb {
                // 0–255 colours, or 0–65535 ones.
                let k = if r.max(g).max(b) <= 255.0 { 257.0 } else { 1.0 };
                p.rgb = Some([(r * k).clamp(0.0, 65535.0) as u16, (g * k).clamp(0.0, 65535.0) as u16, (b * k).clamp(0.0, 65535.0) as u16]);
            }
            if let Some(s) = source {
                p.source = s;
            }
            pc.push(p);
            n += 1;
        }
        Ok(n)
    }
}

/// A PLY property's type.
#[derive(Clone, Copy, Debug)]
enum Ty {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Ty {
    fn parse(s: &str) -> Option<Ty> {
        Some(match s {
            "char" | "int8" => Ty::I8,
            "uchar" | "uint8" => Ty::U8,
            "short" | "int16" => Ty::I16,
            "ushort" | "uint16" => Ty::U16,
            "int" | "int32" => Ty::I32,
            "uint" | "uint32" => Ty::U32,
            "float" | "float32" => Ty::F32,
            "double" | "float64" => Ty::F64,
            _ => return None,
        })
    }
    fn size(self) -> usize {
        match self {
            Ty::I8 | Ty::U8 => 1,
            Ty::I16 | Ty::U16 => 2,
            Ty::I32 | Ty::U32 | Ty::F32 => 4,
            Ty::F64 => 8,
        }
    }
    fn read(self, b: &[u8], big: bool) -> Option<f64> {
        macro_rules! num {
            ($t:ty) => {{
                let a: [u8; std::mem::size_of::<$t>()] = b.get(..std::mem::size_of::<$t>())?.try_into().ok()?;
                f64::from(if big { <$t>::from_be_bytes(a) } else { <$t>::from_le_bytes(a) })
            }};
        }
        Some(match self {
            Ty::I8 => num!(i8),
            Ty::U8 => num!(u8),
            Ty::I16 => num!(i16),
            Ty::U16 => num!(u16),
            Ty::I32 => num!(i32),
            Ty::U32 => num!(u32),
            Ty::F32 => num!(f32),
            Ty::F64 => num!(f64),
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum PlyFormat {
    Ascii,
    Little,
    Big,
}

/// Reads a PLY file's vertices a chunk at a time.
pub struct PlyReader<R: BufRead> {
    r: R,
    format: PlyFormat,
    props: Vec<(Col, Ty, bool)>,
    left: u64,
    record: usize,
    buf: Vec<u8>,
    line: String,
    pub count: u64,
    pub skipped: u64,
}

impl<R: BufRead> PlyReader<R> {
    pub fn new(mut r: R) -> Result<Self> {
        let mut line = String::new();
        r.read_line(&mut line)?;
        if line.trim() != "ply" {
            return Err(PcError::Format("not a PLY file".into()));
        }
        let mut format = None;
        let mut count = None;
        let mut props = Vec::new();
        let mut in_vertex = false;
        let mut seen_element = false;
        for _ in 0..10_000 {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                return Err(PcError::Format("a PLY header without its end".into()));
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["format", f, ..] => {
                    format = Some(match *f {
                        "ascii" => PlyFormat::Ascii,
                        "binary_little_endian" => PlyFormat::Little,
                        "binary_big_endian" => PlyFormat::Big,
                        _ => return Err(PcError::Format(format!("PLY format {f} isn't read"))),
                    })
                }
                ["element", name, n] => {
                    in_vertex = *name == "vertex";
                    if in_vertex {
                        if seen_element {
                            return Err(PcError::Format("a PLY file whose vertices don't come first isn't read".into()));
                        }
                        count = n.parse::<u64>().ok();
                    }
                    seen_element = true;
                }
                ["property", "list", ..] if in_vertex => return Err(PcError::Format("PLY vertices with lists aren't read".into())),
                ["property", ty, name] if in_vertex => {
                    let t = Ty::parse(ty).ok_or_else(|| PcError::Format(format!("PLY type {ty} isn't read")))?;
                    let c = match col_of(name) {
                        Col::Skip if name.eq_ignore_ascii_case("scalar_intensity") => Col::Intensity,
                        c => c,
                    };
                    let byte_colour = matches!(t, Ty::U8 | Ty::I8);
                    props.push((c, t, byte_colour));
                }
                ["end_header"] => break,
                _ => {}
            }
        }
        let format = format.ok_or_else(|| PcError::Format("a PLY header without its format".into()))?;
        let count = count.ok_or_else(|| PcError::Format("a PLY file without vertices".into()))?;
        if !props.iter().any(|p| p.0 == Col::X) || !props.iter().any(|p| p.0 == Col::Y) {
            return Err(PcError::Format("PLY vertices without x and y".into()));
        }
        let record = props.iter().map(|p| p.1.size()).sum();
        Ok(PlyReader { r, format, props, left: count, record, buf: vec![0; record], line: String::new(), count, skipped: 0 })
    }

    pub fn read_into(&mut self, max: usize, pc: &mut PointCloud, source: Option<u16>) -> Result<usize> {
        let mut n = 0;
        let has_rgb = self.props.iter().any(|p| p.0 == Col::R);
        while n < max && self.left > 0 {
            let values: Vec<f64> = if self.format == PlyFormat::Ascii {
                self.line.clear();
                if self.r.read_line(&mut self.line)? == 0 {
                    self.skipped += self.left;
                    self.left = 0;
                    break;
                }
                self.line.split_whitespace().map(|w| w.parse::<f64>().unwrap_or(f64::NAN)).collect()
            } else {
                let mut got = 0;
                while got < self.record {
                    match self.r.read(self.buf.get_mut(got..).unwrap_or_default())? {
                        0 => break,
                        k => got += k,
                    }
                }
                if got < self.record {
                    self.skipped += self.left;
                    self.left = 0;
                    break;
                }
                let big = self.format == PlyFormat::Big;
                let mut at = 0;
                self.props
                    .iter()
                    .map(|(_, t, _)| {
                        let v = t.read(self.buf.get(at..).unwrap_or(&[]), big).unwrap_or(f64::NAN);
                        at += t.size();
                        v
                    })
                    .collect()
            };
            self.left -= 1;
            let mut p = Point { return_number: 1, returns: 1, ..Point::default() };
            let mut rgb = [0u16; 3];
            let mut ok = 0;
            for ((c, _, byte), v) in self.props.iter().zip(values) {
                if !v.is_finite() {
                    continue;
                }
                let colour = |v: f64| if *byte { (v.clamp(0.0, 255.0) * 257.0) as u16 } else { v.clamp(0.0, 65535.0) as u16 };
                match c {
                    Col::X => {
                        p.x = v;
                        ok |= 1;
                    }
                    Col::Y => {
                        p.y = v;
                        ok |= 2;
                    }
                    Col::Z => p.z = v,
                    Col::Intensity => {
                        p.intensity =
                            if (0.0..=1.0).contains(&v) && v.fract() != 0.0 { (v * 65535.0) as u16 } else { v.clamp(0.0, 65535.0) as u16 }
                    }
                    Col::R => rgb[0] = colour(v),
                    Col::G => rgb[1] = colour(v),
                    Col::B => rgb[2] = colour(v),
                    Col::Class => p.class = v.clamp(0.0, 255.0) as u8,
                    Col::Skip => {}
                }
            }
            if ok != 3 {
                self.skipped += 1;
                continue;
            }
            p.rgb = has_rgb.then_some(rgb);
            if let Some(s) = source {
                p.source = s;
            }
            pc.push(p);
            n += 1;
        }
        Ok(n)
    }
}

/// Writes a cloud as binary PLY: double coordinates, colour, intensity and class.
pub fn write_ply(out: &mut impl Write, pc: &PointCloud) -> Result<()> {
    let mut h = format!("ply\nformat binary_little_endian 1.0\ncomment KHGIS point cloud\nelement vertex {}\n", pc.len());
    h.push_str("property double x\nproperty double y\nproperty double z\n");
    if pc.has_rgb {
        h.push_str("property uchar red\nproperty uchar green\nproperty uchar blue\n");
    }
    h.push_str("property ushort intensity\nproperty uchar classification\nend_header\n");
    out.write_all(h.as_bytes())?;
    let mut rec = Vec::with_capacity(32);
    for i in 0..pc.len() {
        let p = pc.point(i);
        rec.clear();
        rec.extend_from_slice(&p.x.to_le_bytes());
        rec.extend_from_slice(&p.y.to_le_bytes());
        rec.extend_from_slice(&p.z.to_le_bytes());
        if pc.has_rgb {
            let c = p.rgb.unwrap_or([0; 3]);
            rec.extend(c.iter().map(|v| (v >> 8) as u8));
        }
        rec.extend_from_slice(&p.intensity.to_le_bytes());
        rec.push(p.class);
        out.write_all(&rec)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all<R: BufRead>(mut t: TextReader<R>) -> PointCloud {
        let mut pc = PointCloud::default();
        while t.read_into(2, &mut pc, None).unwrap() > 0 {}
        pc
    }

    #[test]
    fn text_clouds_with_and_without_headers() {
        let pc = all(TextReader::new("x,y,z,intensity,red,green,blue\n1,2,3,100,255,0,0\n4,5,6,200,0,255,0\n".as_bytes(), false));
        assert_eq!(pc.len(), 2);
        assert_eq!(pc.point(1).rgb, Some([0, 65535, 0]));
        let pc = all(TextReader::new("2\n1 2 3 -2048 10 20 30\n4 5 6 2047 1 2 3\n".as_bytes(), true));
        assert_eq!(pc.len(), 2);
        assert_eq!(pc.intensity, vec![0, 65520]);
        let pc = all(TextReader::new("1 2 3\nnot a point\n4 5 6\n".as_bytes(), false));
        assert_eq!(pc.len(), 2);
    }

    #[test]
    fn ply_round_trips() {
        let mut pc = PointCloud::default();
        for i in 0..50 {
            pc.push(Point { x: f64::from(i), y: 2.0, z: 3.5, intensity: 7, class: 6, rgb: Some([257 * 9, 0, 65535]), ..Point::default() });
        }
        let mut bytes = Vec::new();
        write_ply(&mut bytes, &pc).unwrap();
        let mut r = PlyReader::new(std::io::Cursor::new(bytes)).unwrap();
        let mut back = PointCloud::default();
        while r.read_into(13, &mut back, None).unwrap() > 0 {}
        assert_eq!(back.len(), 50);
        assert_eq!(back.point(49).x, 49.0);
        assert_eq!(back.point(3).class, 6);
        assert_eq!(back.point(3).rgb, Some([257 * 9, 0, 65535]));
        let ascii =
            "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n1 2 3\n4 5 6\n";
        let mut r = PlyReader::new(ascii.as_bytes()).unwrap();
        let mut back = PointCloud::default();
        r.read_into(10, &mut back, None).unwrap();
        assert_eq!(back.len(), 2);
        assert!(PlyReader::new("ply\nformat ascii 1.0\nend_header\n".as_bytes()).is_err());
    }
}
