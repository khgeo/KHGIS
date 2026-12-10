//! Any point cloud file, read a chunk at a time: LAS, LAZ, E57, PLY, XYZ, PTS, CSV and TXT.

use std::io::BufReader;
use std::path::Path;

use crate::las::Vlr;
use crate::{PcError, PointCloud, Result};

/// The extensions read.
pub const EXTENSIONS: [&str; 8] = ["las", "laz", "e57", "ply", "xyz", "pts", "csv", "txt"];

/// Whether a file's name says it is a point cloud KHGIS reads.
pub fn is_cloud_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    EXTENSIONS.iter().any(|e| l.ends_with(&format!(".{e}")))
}

type File = BufReader<std::fs::File>;

enum Inner {
    Las(Box<crate::las::LasReader<File>>),
    E57(Box<crate::e57::E57Reader<File>>),
    Ply(Box<crate::text::PlyReader<File>>),
    Text(Box<crate::text::TextReader<File>>),
}

/// A cloud file open for reading.
pub struct CloudReader {
    inner: Inner,
    pub name: String,
}

/// What a file holds, from its header (or, for text, nothing until it is read).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub format: &'static str,
    /// Its points, when the header says.
    pub count: Option<u64>,
    /// min x, min y, min z, max x, max y, max z, when the header says.
    pub bounds: Option<[f64; 6]>,
    pub rgb: bool,
    /// Its coordinate system records (LAS and LAZ).
    pub crs: Vec<Vlr>,
    pub epsg: Option<u16>,
    pub wkt: Option<String>,
    /// E57's scans, with their points.
    pub scans: Vec<(String, u64)>,
    /// When the file says it was made (seconds since 1970), LAS and LAZ.
    pub created: Option<i64>,
}

impl CloudReader {
    pub fn open(path: &Path) -> Result<CloudReader> {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let f = || -> Result<File> {
            let f = std::fs::File::open(path).map_err(|e| PcError::Io(format!("{}: {e}", path.display())))?;
            Ok(BufReader::with_capacity(1 << 20, f))
        };
        let inner = match ext.as_str() {
            "las" | "laz" => Inner::Las(Box::new(crate::las::LasReader::new(f()?)?)),
            "e57" => Inner::E57(Box::new(crate::e57::E57Reader::new(f()?)?)),
            "ply" => Inner::Ply(Box::new(crate::text::PlyReader::new(f()?)?)),
            "xyz" | "pts" | "csv" | "txt" => Inner::Text(Box::new(crate::text::TextReader::new(f()?, ext == "pts"))),
            _ => return Err(PcError::Format(format!("{name}: not a point cloud KHGIS reads (LAS, LAZ, E57, PLY, XYZ, PTS, CSV, TXT)"))),
        };
        Ok(CloudReader { inner, name })
    }

    pub fn info(&self) -> Info {
        match &self.inner {
            Inner::Las(r) => Info {
                format: if r.header.compressed { "LAZ" } else { "LAS" },
                count: Some(r.header.count),
                bounds: Some(r.header.bounds),
                rgb: r.header.has_rgb(),
                crs: r.header.crs_vlrs(),
                epsg: Vlr::epsg(&r.header.vlrs),
                wkt: Vlr::wkt(&r.header.vlrs),
                scans: Vec::new(),
                created: r.header.created_secs(),
            },
            Inner::E57(r) => Info { format: "E57", count: Some(r.count), scans: r.scans(), ..Info::default() },
            Inner::Ply(r) => Info { format: "PLY", count: Some(r.count), ..Info::default() },
            Inner::Text(_) => Info { format: "Text", ..Info::default() },
        }
    }

    /// Reads up to `max` points onto `pc`; 0 at the end.
    pub fn read_into(&mut self, max: usize, pc: &mut PointCloud, source: Option<u16>) -> Result<usize> {
        match &mut self.inner {
            Inner::Las(r) => r.read_into(max, pc, source),
            Inner::E57(r) => r.read_into(max, pc, source),
            Inner::Ply(r) => r.read_into(max, pc, source),
            Inner::Text(r) => r.read_into(max, pc, source),
        }
    }

    /// What reading left out, a line each (damaged records, lines that weren't points, invalid
    /// scanner returns, unreadable scans).
    pub fn notes(&self) -> Vec<String> {
        let mut out = Vec::new();
        match &self.inner {
            Inner::Las(r) if r.damaged > 0 => out.push(format!("{}: {} damaged or missing points left out", self.name, r.damaged)),
            Inner::E57(r) => {
                if r.invalid > 0 {
                    out.push(format!("{}: {} points the scanner marked invalid left out", self.name, r.invalid));
                }
                out.extend(r.notes.iter().map(|n| format!("{}: {n}", self.name)));
            }
            Inner::Ply(r) if r.skipped > 0 => out.push(format!("{}: {} vertices without coordinates left out", self.name, r.skipped)),
            Inner::Text(r) if r.skipped > 0 => out.push(format!("{}: {} lines that weren't points left out", self.name, r.skipped)),
            _ => {}
        }
        out
    }
}

/// Reads a whole file, refusing one of more than `max` points (so a cloud larger than memory goes
/// through the [`crate::pipeline`] in tiles instead).
pub fn read_all(path: &Path, max: usize, source: Option<u16>) -> Result<(PointCloud, Vec<String>)> {
    let mut r = CloudReader::open(path)?;
    if let Some(n) = r.info().count
        && n > max as u64
    {
        return Err(PcError::Other(format!(
            "{}: {n} points, more than the {max} read at once: run it through the pipeline, which works in tiles",
            r.name
        )));
    }
    let mut pc = PointCloud::default();
    loop {
        if r.read_into(1 << 20, &mut pc, source)? == 0 {
            break;
        }
        if pc.len() > max {
            return Err(PcError::Other(format!(
                "{}: more than the {max} points read at once: run it through the pipeline, which works in tiles",
                r.name
            )));
        }
    }
    Ok((pc, r.notes()))
}
