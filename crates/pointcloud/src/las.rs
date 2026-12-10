//! LAS 1.0–1.4 and LAZ (point formats 0–10): read a chunk of points at a time, so a cloud larger
//! than memory streams through; written as LAS 1.4 point format 6 or 7 (with colour), plain or
//! LAZ-compressed, with the coordinate system records of its source.

use std::io::{BufWriter, Read, Seek, SeekFrom, Write};

use crate::{PcError, Point, PointCloud, Result};

/// A variable length record (or extended one), as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Vlr {
    pub user_id: String,
    pub record_id: u16,
    pub description: String,
    pub data: Vec<u8>,
}

impl Vlr {
    /// A coordinate system record (GeoTIFF keys, their doubles and text, or WKT).
    pub fn is_crs(&self) -> bool {
        self.user_id == "LASF_Projection" && matches!(self.record_id, 34735 | 34736 | 34737 | 2112)
    }

    /// The EPSG code its GeoTIFF keys name (projected first, then geographic).
    pub fn epsg(vlrs: &[Vlr]) -> Option<u16> {
        let keys = vlrs.iter().find(|v| v.user_id == "LASF_Projection" && v.record_id == 34735)?;
        let u = |i: usize| keys.data.get(i * 2..i * 2 + 2).and_then(|b| b.try_into().ok()).map(u16::from_le_bytes);
        let n = usize::from(u(3)?);
        let mut geographic = None;
        for k in 0..n.min(512) {
            let at = 4 + k * 4;
            let (Some(id), Some(loc), Some(val)) = (u(at), u(at + 1), u(at + 3)) else { break };
            if loc != 0 || val == 0 || val == 32767 {
                continue;
            }
            match id {
                3072 => return Some(val),
                2048 => geographic = Some(val),
                _ => {}
            }
        }
        geographic
    }

    /// The WKT its record 2112 holds.
    pub fn wkt(vlrs: &[Vlr]) -> Option<String> {
        let v = vlrs.iter().find(|v| v.user_id == "LASF_Projection" && v.record_id == 2112)?;
        let text = String::from_utf8_lossy(&v.data);
        let t = text.trim_end_matches('\0').trim();
        (!t.is_empty()).then(|| t.to_string())
    }

    /// GeoTIFF keys naming `epsg`, projected or (4326 and its kind) geographic.
    pub fn for_epsg(epsg: u16, geographic: bool) -> Vlr {
        let key: u16 = if geographic { 2048 } else { 3072 };
        let model: u16 = if geographic { 2 } else { 1 };
        let words: [u16; 12] = [1, 1, 0, 2, 1024, 0, 1, model, key, 0, 1, epsg];
        Vlr {
            user_id: "LASF_Projection".into(),
            record_id: 34735,
            description: "GeoKeyDirectoryTag".into(),
            data: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    }
}

/// What a LAS header says.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub version: (u8, u8),
    /// The point format without the compression bits.
    pub format: u8,
    pub compressed: bool,
    pub record_len: u16,
    pub header_size: u16,
    pub point_offset: u32,
    pub count: u64,
    pub scale: [f64; 3],
    pub offset: [f64; 3],
    /// min x, min y, min z, max x, max y, max z.
    pub bounds: [f64; 6],
    pub vlrs: Vec<Vlr>,
    pub software: String,
    /// The file's creation date (year, day of the year), when its header gives one.
    pub created: Option<(u16, u16)>,
}

/// Days since 1970 of a year's day (1 = 1 January), by the civil calendar (Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl Header {
    /// The creation date as seconds since 1970 (its midnight, UTC).
    pub fn created_secs(&self) -> Option<i64> {
        let (y, d) = self.created?;
        (1970..=9999).contains(&y).then(|| (days_from_civil(i64::from(y), 1, 1) + i64::from(d.max(1)) - 1) * 86_400)
    }
}

/// Today as (year, day of the year), for a header's creation date.
fn today() -> (u16, u16) {
    let secs = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let days = secs.div_euclid(86_400);
    // Civil from days (Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let day = days - days_from_civil(y, 1, 1) + 1;
    (y.clamp(1970, 9999) as u16, day.clamp(1, 366) as u16)
}

impl Header {
    /// The coordinate system records, to write again with the points.
    pub fn crs_vlrs(&self) -> Vec<Vlr> {
        self.vlrs.iter().filter(|v| v.is_crs()).cloned().collect()
    }

    pub fn has_rgb(&self) -> bool {
        matches!(self.format, 2 | 3 | 5 | 7 | 8 | 10)
    }
}

const MIN_RECORD: [u16; 11] = [20, 28, 26, 34, 57, 63, 30, 36, 38, 59, 67];
const MAX_VLRS: u32 = 10_000;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).and_then(|s| s.try_into().ok()).map(u16::from_le_bytes)
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
}
fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    b.get(at..at + 4).and_then(|s| s.try_into().ok()).map(i32::from_le_bytes)
}
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at + 8).and_then(|s| s.try_into().ok()).map(u64::from_le_bytes)
}
fn f64_at(b: &[u8], at: usize) -> Option<f64> {
    b.get(at..at + 8).and_then(|s| s.try_into().ok()).map(f64::from_le_bytes)
}
fn text_at(b: &[u8], at: usize, len: usize) -> String {
    let s = b.get(at..at + len).unwrap_or(&[]);
    String::from_utf8_lossy(s).trim_end_matches('\0').trim().to_string()
}

fn bad(what: &str) -> PcError {
    PcError::Format(format!("not a readable LAS file ({what})"))
}

/// Whether bytes start a LAS or LAZ file.
pub fn looks_like_las(b: &[u8]) -> bool {
    b.starts_with(b"LASF")
}

/// Reads the header and its records.
pub fn read_header<R: Read + Seek>(r: &mut R) -> Result<Header> {
    let mut b = vec![0u8; 375];
    r.seek(SeekFrom::Start(0))?;
    let got = read_up_to(r, &mut b)?;
    b.truncate(got);
    if !looks_like_las(&b) {
        return Err(bad("no LASF signature"));
    }
    let version = (*b.get(24).ok_or_else(|| bad("version"))?, *b.get(25).ok_or_else(|| bad("version"))?);
    if version.0 != 1 || version.1 > 4 {
        return Err(PcError::Format(format!("LAS {}.{} isn't read", version.0, version.1)));
    }
    let header_size = u16_at(&b, 94).ok_or_else(|| bad("header size"))?;
    let point_offset = u32_at(&b, 96).ok_or_else(|| bad("point offset"))?;
    let n_vlrs = u32_at(&b, 100).ok_or_else(|| bad("records"))?;
    let raw_format = *b.get(104).ok_or_else(|| bad("point format"))?;
    let compressed = raw_format & 0xC0 != 0;
    let format = raw_format & 0x3F;
    let record_len = u16_at(&b, 105).ok_or_else(|| bad("record length"))?;
    let min = *MIN_RECORD.get(usize::from(format)).ok_or_else(|| PcError::Format(format!("point format {format} isn't read")))?;
    if record_len < min {
        return Err(bad("records shorter than their format"));
    }
    let legacy = u64::from(u32_at(&b, 107).unwrap_or(0));
    let count = if version.1 >= 4 { u64_at(&b, 247).filter(|n| *n > 0).unwrap_or(legacy) } else { legacy };
    let f = |at| f64_at(&b, at).ok_or_else(|| bad("scale and offset"));
    let scale = [f(131)?, f(139)?, f(147)?];
    if scale.iter().any(|s| !s.is_finite() || *s == 0.0) {
        return Err(bad("a scale of zero"));
    }
    let offset = [f(155)?, f(163)?, f(171)?];
    let bounds = [f(187)?, f(203)?, f(219)?, f(179)?, f(195)?, f(211)?];
    let software = text_at(&b, 58, 32);
    let created = match (u16_at(&b, 90), u16_at(&b, 92)) {
        (Some(d), Some(y)) if y > 0 && (1..=366).contains(&d) => Some((y, d)),
        _ => None,
    };
    // The records.
    let mut vlrs = Vec::new();
    let mut at = u64::from(header_size);
    for _ in 0..n_vlrs.min(MAX_VLRS) {
        if at + 54 > u64::from(point_offset) {
            break;
        }
        r.seek(SeekFrom::Start(at))?;
        let mut h = [0u8; 54];
        if read_up_to(r, &mut h)? < 54 {
            break;
        }
        let len = u16_at(&h, 20).unwrap_or(0);
        let mut data = vec![0u8; usize::from(len)];
        let got = read_up_to(r, &mut data)?;
        data.truncate(got);
        vlrs.push(Vlr { user_id: text_at(&h, 2, 16), record_id: u16_at(&h, 18).unwrap_or(0), description: text_at(&h, 22, 32), data });
        at += 54 + u64::from(len);
    }
    // LAS 1.4's extended records after the points: a WKT may be there.
    if version.1 >= 4
        && let (Some(start), Some(n)) = (u64_at(&b, 235), u32_at(&b, 243))
        && start > 0
    {
        let mut at = start;
        for _ in 0..n.min(MAX_VLRS) {
            r.seek(SeekFrom::Start(at))?;
            let mut h = [0u8; 60];
            if read_up_to(r, &mut h)? < 60 {
                break;
            }
            let len = u64_at(&h, 20).unwrap_or(0);
            let user_id = text_at(&h, 2, 16);
            let record_id = u16_at(&h, 18).unwrap_or(0);
            // Only the coordinate system is kept; waveforms and the like are skipped over.
            if user_id == "LASF_Projection" && len <= 1 << 20 {
                let mut data = vec![0u8; len as usize];
                let got = read_up_to(r, &mut data)?;
                data.truncate(got);
                vlrs.push(Vlr { user_id, record_id, description: text_at(&h, 22, 32), data });
            }
            at = at.saturating_add(60).saturating_add(len);
        }
    }
    Ok(Header { version, format, compressed, record_len, header_size, point_offset, count, scale, offset, bounds, vlrs, software, created })
}

fn read_up_to<R: Read>(r: &mut R, buf: &mut [u8]) -> Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(buf.get_mut(got..).unwrap_or_default())? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

/// One record decoded.
fn decode(h: &Header, rec: &[u8]) -> Option<Point> {
    let x = f64::from(i32_at(rec, 0)?) * h.scale[0] + h.offset[0];
    let y = f64::from(i32_at(rec, 4)?) * h.scale[1] + h.offset[1];
    let z = f64::from(i32_at(rec, 8)?) * h.scale[2] + h.offset[2];
    let intensity = u16_at(rec, 12)?;
    let b14 = *rec.get(14)?;
    let rgb_at = |at: usize| Some([u16_at(rec, at)?, u16_at(rec, at + 2)?, u16_at(rec, at + 4)?]);
    let p = if h.format <= 5 {
        Point {
            x,
            y,
            z,
            intensity,
            return_number: b14 & 7,
            returns: (b14 >> 3) & 7,
            class: rec.get(15)? & 0x1F,
            source: u16_at(rec, 18)?,
            time: if matches!(h.format, 1 | 3 | 4 | 5) { f64_at(rec, 20)? } else { 0.0 },
            rgb: match h.format {
                2 => rgb_at(20),
                3 | 5 => rgb_at(28),
                _ => None,
            },
        }
    } else {
        Point {
            x,
            y,
            z,
            intensity,
            return_number: b14 & 15,
            returns: b14 >> 4,
            class: *rec.get(16)?,
            source: u16_at(rec, 20)?,
            time: f64_at(rec, 22)?,
            rgb: if matches!(h.format, 7 | 8 | 10) { rgb_at(30) } else { None },
        }
    };
    Some(p)
}

enum Src<R: Read + Seek + Send + 'static> {
    Plain(R),
    Laz(Box<laz::LasZipDecompressor<'static, R>>),
}

/// Reads a cloud's points a chunk at a time.
pub struct LasReader<R: Read + Seek + Send + 'static> {
    pub header: Header,
    src: Src<R>,
    left: u64,
    rec: Vec<u8>,
    /// Records that couldn't be decoded (a cut-off file).
    pub damaged: u64,
}

impl<R: Read + Seek + Send + Sync + 'static> LasReader<R> {
    pub fn new(mut r: R) -> Result<Self> {
        let header = read_header(&mut r)?;
        r.seek(SeekFrom::Start(u64::from(header.point_offset)))?;
        let src = if header.compressed {
            let vlr = header
                .vlrs
                .iter()
                .find(|v| v.user_id == "laszip encoded" && v.record_id == 22204)
                .ok_or_else(|| bad("a LAZ file without its laszip record"))?;
            let vlr = laz::LazVlr::from_buffer(&vlr.data).map_err(|e| PcError::Format(format!("LAZ: {e}")))?;
            Src::Laz(Box::new(laz::LasZipDecompressor::new(r, vlr).map_err(|e| PcError::Format(format!("LAZ: {e}")))?))
        } else {
            Src::Plain(r)
        };
        let rec = vec![0u8; usize::from(header.record_len)];
        Ok(LasReader { left: header.count, header, src, rec, damaged: 0 })
    }

    /// Points not yet read.
    pub fn left(&self) -> u64 {
        self.left
    }

    /// Reads up to `max` points onto `pc`, tagging each with `source` when it is `Some`; how many
    /// were read (0 at the end).
    pub fn read_into(&mut self, max: usize, pc: &mut PointCloud, source: Option<u16>) -> Result<usize> {
        let mut n = 0;
        while n < max && self.left > 0 {
            let ok = match &mut self.src {
                Src::Plain(r) => read_up_to(r, &mut self.rec)? == self.rec.len(),
                Src::Laz(d) => d.decompress_one(&mut self.rec).is_ok(),
            };
            if !ok {
                // A cut-off file: the rest can't be read.
                self.damaged += self.left;
                self.left = 0;
                break;
            }
            self.left -= 1;
            match decode(&self.header, &self.rec) {
                Some(mut p) => {
                    if let Some(s) = source {
                        p.source = s;
                    }
                    pc.push(p);
                    n += 1;
                }
                None => self.damaged += 1,
            }
        }
        if self.header.has_rgb() {
            pc.has_rgb = true;
        }
        Ok(n)
    }
}

/// Opens a file to read.
pub fn open(path: &std::path::Path) -> Result<LasReader<std::io::BufReader<std::fs::File>>> {
    let f = std::fs::File::open(path).map_err(|e| PcError::Io(format!("{}: {e}", path.display())))?;
    LasReader::new(std::io::BufReader::with_capacity(1 << 20, f))
}

enum Sink<W: Write + Seek + Send + Sync + 'static> {
    Plain(W),
    Laz(Box<laz::LasZipCompressor<'static, W>>),
}

/// Writes LAS 1.4 (point format 6, or 7 with colour), or LAZ.
pub struct LasWriter<W: Write + Seek + Send + Sync + 'static> {
    sink: Option<Sink<W>>,
    format: u8,
    record_len: u16,
    scale: [f64; 3],
    offset: [f64; 3],
    vlrs: Vec<Vlr>,
    count: u64,
    by_return: [u64; 15],
    bounds: [f64; 6],
    rec: Vec<u8>,
    /// Points whose coordinates don't fit the file's integers (too far from its offset), left out.
    pub skipped: u64,
    /// The creation date written: (year, day of the year).
    pub created: (u16, u16),
}

const SCALE: f64 = 0.001;

fn vlr_bytes(v: &Vlr) -> Vec<u8> {
    let mut out = Vec::with_capacity(54 + v.data.len());
    out.extend_from_slice(&0u16.to_le_bytes());
    let mut id = [0u8; 16];
    for (d, s) in id.iter_mut().zip(v.user_id.bytes()) {
        *d = s;
    }
    out.extend_from_slice(&id);
    out.extend_from_slice(&v.record_id.to_le_bytes());
    out.extend_from_slice(&(v.data.len().min(u16::MAX as usize) as u16).to_le_bytes());
    let mut desc = [0u8; 32];
    for (d, s) in desc.iter_mut().zip(v.description.bytes()) {
        *d = s;
    }
    out.extend_from_slice(&desc);
    out.extend_from_slice(v.data.get(..v.data.len().min(u16::MAX as usize)).unwrap_or(&[]));
    out
}

impl<W: Write + Seek + Send + Sync + 'static> LasWriter<W> {
    /// Starts a file whose coordinates are stored in millimetres from `offset` (a corner of the
    /// cloud: within ±2,000 km of it), with the coordinate system records `crs` (their WKT or
    /// GeoTIFF keys).
    pub fn new(mut w: W, laz: bool, rgb: bool, offset: [f64; 3], crs: &[Vlr]) -> Result<Self> {
        let format: u8 = if rgb { 7 } else { 6 };
        let record_len: u16 = if rgb { 36 } else { 30 };
        let mut vlrs: Vec<Vlr> = crs.iter().filter(|v| v.is_crs() && v.data.len() <= u16::MAX as usize).cloned().collect();
        let laz_vlr = if laz {
            let v = laz::LazVlrBuilder::default().with_point_format(format, 0).map_err(|e| PcError::Format(format!("LAZ: {e}")))?.build();
            let mut data = Vec::new();
            v.write_to(&mut data)?;
            vlrs.push(Vlr { user_id: "laszip encoded".into(), record_id: 22204, description: "laz-rs".into(), data });
            Some(v)
        } else {
            None
        };
        let offset = offset.map(|o| if o.is_finite() { (o / 1000.0).floor() * 1000.0 } else { 0.0 });
        let header_len: u64 = 375 + vlrs.iter().map(|v| 54 + v.data.len() as u64).sum::<u64>();
        w.write_all(&vec![0u8; header_len as usize])?;
        let sink = match laz_vlr {
            Some(v) => Sink::Laz(Box::new(laz::LasZipCompressor::new(w, v).map_err(|e| PcError::Format(format!("LAZ: {e}")))?)),
            None => Sink::Plain(w),
        };
        Ok(LasWriter {
            sink: Some(sink),
            format,
            record_len,
            scale: [SCALE; 3],
            offset,
            vlrs,
            count: 0,
            by_return: [0; 15],
            bounds: [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
            rec: vec![0u8; usize::from(record_len)],
            skipped: 0,
            created: today(),
        })
    }

    /// Writes the cloud's points.
    pub fn write(&mut self, pc: &PointCloud) -> Result<()> {
        for i in 0..pc.len() {
            let p = pc.point(i);
            let q = |v: f64, k: usize| {
                let n = ((v - self.offset[k]) / self.scale[k]).round();
                (n.is_finite() && n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX)).then_some(n as i32)
            };
            let (Some(x), Some(y), Some(z)) = (q(p.x, 0), q(p.y, 1), q(p.z, 2)) else {
                self.skipped += 1;
                continue;
            };
            let r = &mut self.rec;
            r.fill(0);
            let put = |r: &mut Vec<u8>, at: usize, b: &[u8]| {
                if let Some(d) = r.get_mut(at..at + b.len()) {
                    d.copy_from_slice(b);
                }
            };
            put(r, 0, &x.to_le_bytes());
            put(r, 4, &y.to_le_bytes());
            put(r, 8, &z.to_le_bytes());
            put(r, 12, &p.intensity.to_le_bytes());
            let ret = p.return_number.clamp(1, 15);
            let n = p.returns.clamp(1, 15).max(ret);
            put(r, 14, &[ret | (n << 4)]);
            put(r, 16, &[p.class]);
            put(r, 20, &p.source.to_le_bytes());
            put(r, 22, &p.time.to_le_bytes());
            if self.format == 7 {
                let c = p.rgb.unwrap_or([0; 3]);
                put(r, 30, &c[0].to_le_bytes());
                put(r, 32, &c[1].to_le_bytes());
                put(r, 34, &c[2].to_le_bytes());
            }
            match self.sink.as_mut() {
                Some(Sink::Plain(w)) => w.write_all(&self.rec)?,
                Some(Sink::Laz(c)) => c.compress_one(&self.rec)?,
                None => return Err(PcError::Other("the file is already finished".into())),
            }
            self.count += 1;
            if let Some(b) = self.by_return.get_mut(usize::from(ret) - 1) {
                *b += 1;
            }
            let (xs, ys, zs) =
                (f64::from(x) * SCALE + self.offset[0], f64::from(y) * SCALE + self.offset[1], f64::from(z) * SCALE + self.offset[2]);
            self.bounds = [
                self.bounds[0].min(xs),
                self.bounds[1].min(ys),
                self.bounds[2].min(zs),
                self.bounds[3].max(xs),
                self.bounds[4].max(ys),
                self.bounds[5].max(zs),
            ];
        }
        Ok(())
    }

    /// Finishes the file: its header written with the counts and bounds. How many points it holds.
    pub fn finish(mut self) -> Result<u64> {
        let mut w = match self.sink.take() {
            Some(Sink::Plain(w)) => w,
            Some(Sink::Laz(mut c)) => {
                c.done()?;
                c.into_inner()
            }
            None => return Err(PcError::Other("the file is already finished".into())),
        };
        let header = self.header_bytes();
        w.seek(SeekFrom::Start(0))?;
        w.write_all(&header)?;
        for v in &self.vlrs {
            w.write_all(&vlr_bytes(v))?;
        }
        w.flush()?;
        Ok(self.count)
    }

    fn header_bytes(&self) -> Vec<u8> {
        let mut h = vec![0u8; 375];
        let put = |h: &mut Vec<u8>, at: usize, b: &[u8]| {
            if let Some(d) = h.get_mut(at..at + b.len()) {
                d.copy_from_slice(b);
            }
        };
        put(&mut h, 0, b"LASF");
        // WKT present: global encoding bit 4.
        let wkt = self.vlrs.iter().any(|v| v.is_crs() && v.record_id == 2112);
        put(&mut h, 6, &(if wkt { 16u16 } else { 0 }).to_le_bytes());
        put(&mut h, 24, &[1, 4]);
        put(&mut h, 26, b"KHGIS");
        put(&mut h, 58, b"KHGIS point cloud");
        put(&mut h, 90, &self.created.1.to_le_bytes());
        put(&mut h, 92, &self.created.0.to_le_bytes());
        put(&mut h, 94, &375u16.to_le_bytes());
        let offset_to_points: u64 = 375 + self.vlrs.iter().map(|v| 54 + v.data.len() as u64).sum::<u64>();
        put(&mut h, 96, &(offset_to_points as u32).to_le_bytes());
        put(&mut h, 100, &(self.vlrs.len() as u32).to_le_bytes());
        let laz = self.vlrs.iter().any(|v| v.record_id == 22204);
        put(&mut h, 104, &[self.format | if laz { 0x80 } else { 0 }]);
        put(&mut h, 105, &self.record_len.to_le_bytes());
        for k in 0..3 {
            put(&mut h, 131 + k * 8, &self.scale[k].to_le_bytes());
            put(&mut h, 155 + k * 8, &self.offset[k].to_le_bytes());
        }
        let b = if self.count > 0 { self.bounds } else { [0.0; 6] };
        put(&mut h, 179, &b[3].to_le_bytes());
        put(&mut h, 187, &b[0].to_le_bytes());
        put(&mut h, 195, &b[4].to_le_bytes());
        put(&mut h, 203, &b[1].to_le_bytes());
        put(&mut h, 211, &b[5].to_le_bytes());
        put(&mut h, 219, &b[2].to_le_bytes());
        put(&mut h, 247, &self.count.to_le_bytes());
        for (k, n) in self.by_return.iter().enumerate() {
            put(&mut h, 255 + k * 8, &n.to_le_bytes());
        }
        h
    }
}

/// Creates a file to write: LAZ when its name ends in `.laz`.
pub fn create(path: &std::path::Path, rgb: bool, offset: [f64; 3], crs: &[Vlr]) -> Result<LasWriter<BufWriter<std::fs::File>>> {
    let laz = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("laz"));
    let f = std::fs::File::create(path).map_err(|e| PcError::Io(format!("{}: {e}", path.display())))?;
    LasWriter::new(BufWriter::with_capacity(1 << 20, f), laz, rgb, offset, crs)
}

/// Writes a whole cloud to `path` (LAZ for `.laz`).
pub fn write_file(path: &std::path::Path, pc: &PointCloud, crs: &[Vlr]) -> Result<u64> {
    let b = pc.bounds();
    let offset = if pc.is_empty() { [0.0; 3] } else { [b[0], b[1], b[2]] };
    let mut w = create(path, pc.has_rgb, offset, crs)?;
    w.write(pc)?;
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PointCloud {
        let mut pc = PointCloud::default();
        for i in 0..2000 {
            let f = f64::from(i);
            pc.push(Point {
                x: 500_000.0 + f * 0.37,
                y: 2_360_000.0 + (f * 0.11).sin() * 20.0,
                z: 270.0 + f * 0.001,
                intensity: (i % 4000) as u16,
                class: [2u8, 6, 5, 11, 64][(i % 5) as usize],
                return_number: 1 + (i % 2) as u8,
                returns: 2,
                source: 3,
                time: f * 0.01,
                rgb: Some([i as u16, 2 * i as u16, 7]),
            });
        }
        pc
    }

    #[test]
    fn las_and_laz_write_and_read_back_the_same_points() {
        let pc = sample();
        let crs = vec![Vlr::for_epsg(32648, false)];
        // In memory: the writer seeks back to its header.
        for laz in [false, true] {
            let mut w = LasWriter::new(std::io::Cursor::new(Vec::new()), laz, true, [500_000.0, 2_360_000.0, 0.0], &crs).unwrap();
            w.write(&pc).unwrap();
            assert_eq!(w.finish().unwrap(), 2000);
        }
        // Round trip through real files.
        let dir = std::env::temp_dir().join(format!("khgis-las-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.las", "a.laz"] {
            let path = dir.join(name);
            assert_eq!(write_file(&path, &pc, &crs).unwrap(), 2000);
            let mut r = open(&path).unwrap();
            assert_eq!(r.header.count, 2000);
            assert_eq!(r.header.compressed, name.ends_with(".laz"));
            assert_eq!(Vlr::epsg(&r.header.vlrs), Some(32648));
            // Dated today: its midnight, within a day of now.
            let now = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).unwrap().as_secs() as i64;
            let made = r.header.created_secs().unwrap();
            assert!((0..86_400).contains(&(now - made)), "{made} {now}");
            let mut back = PointCloud::default();
            while r.read_into(700, &mut back, None).unwrap() > 0 {}
            assert_eq!(back.len(), 2000);
            assert_eq!(r.damaged, 0);
            for i in [0usize, 17, 1999] {
                let (a, b) = (pc.point(i), back.point(i));
                assert!((a.x - b.x).abs() < 0.0006 && (a.y - b.y).abs() < 0.0006 && (a.z - b.z).abs() < 0.0006);
                assert_eq!((a.class, a.intensity, a.return_number, a.rgb), (b.class, b.intensity, b.return_number, b.rgb));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn calendar_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 1, 1), 20_454);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }

    #[test]
    fn junk_is_refused_not_crashed_on() {
        for junk in [&b""[..], b"LASF", b"LASF\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01\x09", &[0u8; 400][..]] {
            assert!(LasReader::new(std::io::Cursor::new(junk.to_vec())).is_err());
        }
    }
}
