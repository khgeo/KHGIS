//! E57 (ASTM E2807): the exchange format of terrestrial and SLAM scanners. Its XML section says
//! what each scan holds; its binary sections pack each field's values bit by bit across data
//! packets. Every scan is read in turn, a chunk at a time, placed by its pose (a rotation and a
//! translation), from Cartesian or spherical coordinates, with colour and intensity.

use std::io::{Read, Seek, SeekFrom};

use crate::{PcError, Point, PointCloud, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    X,
    Y,
    Z,
    Range,
    Azimuth,
    Elevation,
    Intensity,
    Red,
    Green,
    Blue,
    Invalid,
    Other,
}

fn role_of(name: &str) -> Role {
    match name {
        "cartesianX" => Role::X,
        "cartesianY" => Role::Y,
        "cartesianZ" => Role::Z,
        "sphericalRange" => Role::Range,
        "sphericalAzimuth" => Role::Azimuth,
        "sphericalElevation" => Role::Elevation,
        "intensity" => Role::Intensity,
        "colorRed" => Role::Red,
        "colorGreen" => Role::Green,
        "colorBlue" => Role::Blue,
        "cartesianInvalidState" | "sphericalInvalidState" => Role::Invalid,
        _ => Role::Other,
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    F32,
    F64,
    /// Bit-packed integers from `min`, scaled and offset (1 and 0 for a plain Integer).
    Int {
        min: i64,
        bits: u32,
        scale: f64,
        offset: f64,
    },
}

#[derive(Clone, Debug)]
struct Field {
    role: Role,
    kind: Kind,
    /// The value range, for scaling colour and intensity to 16 bits.
    lo: f64,
    hi: f64,
}

impl Field {
    fn bits(&self) -> u32 {
        match self.kind {
            Kind::F32 => 32,
            Kind::F64 => 64,
            Kind::Int { bits, .. } => bits,
        }
    }
}

#[derive(Clone, Debug)]
struct Scan {
    name: String,
    /// The binary section's physical offset.
    offset: u64,
    records: u64,
    fields: Vec<Field>,
    /// Rotation (w, x, y, z) and translation.
    pose: Option<([f64; 4], [f64; 3])>,
}

/// Where a scan's reading is.
struct Reading {
    /// The next data packet's logical offset.
    next: u64,
    /// The section's logical end.
    end: u64,
    done: u64,
    /// Each field's bytes not yet decoded, and the bit at which its next value starts.
    streams: Vec<(Vec<u8>, u64)>,
}

/// Reads an E57 file's scans, one after another.
pub struct E57Reader<R: Read + Seek> {
    r: R,
    page: u64,
    scans: Vec<Scan>,
    at: usize,
    reading: Option<Reading>,
    /// Every scan's points together.
    pub count: u64,
    /// Points marked invalid by the scanner (no return), left out.
    pub invalid: u64,
    /// Scans or packets that couldn't be read, said in a line each.
    pub notes: Vec<String>,
}

const MAX_XML: u64 = 64 << 20;

impl<R: Read + Seek> E57Reader<R> {
    pub fn new(mut r: R) -> Result<Self> {
        let mut h = [0u8; 48];
        r.seek(SeekFrom::Start(0))?;
        r.read_exact(&mut h).map_err(|_| PcError::Format("not an E57 file (too short)".into()))?;
        if h.get(..8) != Some(&b"ASTM-E57"[..]) {
            return Err(PcError::Format("not an E57 file".into()));
        }
        let u64_at = |at: usize| h.get(at..at + 8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes).unwrap_or(0);
        let xml_offset = u64_at(24);
        let xml_len = u64_at(32);
        let page = u64_at(40);
        if !(64..=1 << 20).contains(&page) {
            return Err(PcError::Format(format!("an E57 page size of {page} bytes")));
        }
        if xml_len == 0 || xml_len > MAX_XML {
            return Err(PcError::Format("an E57 file without a readable XML section".into()));
        }
        let mut me = E57Reader { r, page, scans: Vec::new(), at: 0, reading: None, count: 0, invalid: 0, notes: Vec::new() };
        let xml = me.read_logical(me.logical(xml_offset), xml_len as usize)?;
        let text = String::from_utf8_lossy(&xml).to_string();
        let doc = roxmltree::Document::parse(text.trim_end_matches('\0')).map_err(|e| PcError::Format(format!("E57 XML: {e}")))?;
        let data3d = doc.root_element().children().find(|n| n.tag_name().name() == "data3D");
        for (k, scan) in data3d.into_iter().flat_map(|d| d.children().filter(|n| n.is_element())).enumerate() {
            match parse_scan(scan, k) {
                Ok(s) => {
                    me.count = me.count.saturating_add(s.records);
                    me.scans.push(s);
                }
                Err(e) => me.notes.push(format!("scan {}: {e}", k + 1)),
            }
        }
        if me.scans.is_empty() {
            return Err(PcError::Format(match me.notes.first() {
                Some(n) => format!("no readable scans in the E57 file ({n})"),
                None => "no scans in the E57 file".into(),
            }));
        }
        Ok(me)
    }

    /// The scans' names and point counts.
    pub fn scans(&self) -> Vec<(String, u64)> {
        self.scans.iter().map(|s| (s.name.clone(), s.records)).collect()
    }

    /// A physical offset as a logical one (the page checksums taken out).
    fn logical(&self, phys: u64) -> u64 {
        (phys / self.page) * (self.page - 4) + (phys % self.page).min(self.page - 4)
    }

    /// `len` logical bytes from logical offset `at`.
    fn read_logical(&mut self, mut at: u64, len: usize) -> Result<Vec<u8>> {
        let payload = self.page - 4;
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let phys = (at / payload) * self.page + at % payload;
            let in_page = (payload - at % payload) as usize;
            let take = in_page.min(len - out.len());
            self.r.seek(SeekFrom::Start(phys))?;
            let start = out.len();
            out.resize(start + take, 0);
            let got = {
                let mut got = 0;
                while got < take {
                    match self.r.read(out.get_mut(start + got..start + take).unwrap_or_default())? {
                        0 => break,
                        n => got += n,
                    }
                }
                got
            };
            if got < take {
                return Err(PcError::Format("the E57 file is cut off".into()));
            }
            at += take as u64;
        }
        Ok(out)
    }

    /// Starts reading the current scan's binary section.
    fn start(&mut self) -> Result<()> {
        let Some(scan) = self.scans.get(self.at) else { return Ok(()) };
        let (offset, nfields) = (scan.offset, scan.fields.len());
        let at = self.logical(offset);
        let head = self.read_logical(at, 32)?;
        if head.first() != Some(&1) {
            return Err(PcError::Format("not a compressed vector section".into()));
        }
        let u64_at = |k: usize| head.get(k..k + 8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes).unwrap_or(0);
        let length = u64_at(8);
        let data = u64_at(16);
        self.reading =
            Some(Reading { next: self.logical(data), end: at.saturating_add(length), done: 0, streams: vec![(Vec::new(), 0); nfields] });
        Ok(())
    }

    /// Reads the next data packet into the streams; false when there are no more.
    fn packet(&mut self) -> Result<bool> {
        let Some(next) = self.reading.as_ref().map(|r| r.next) else { return Ok(false) };
        let end = self.reading.as_ref().map_or(0, |r| r.end);
        if next >= end {
            return Ok(false);
        }
        let head = self.read_logical(next, 6)?;
        let kind = head.first().copied().unwrap_or(255);
        let len = u64::from(u16::from_le_bytes([head.get(2).copied().unwrap_or(0), head.get(3).copied().unwrap_or(0)])) + 1;
        if kind != 1 {
            // An index or empty packet: skipped.
            if let Some(r) = self.reading.as_mut() {
                r.next += len.max(4);
            }
            return Ok(true);
        }
        let streams = usize::from(u16::from_le_bytes([head.get(4).copied().unwrap_or(0), head.get(5).copied().unwrap_or(0)]));
        let body = self.read_logical(next, len as usize)?;
        let mut lens = Vec::with_capacity(streams);
        for k in 0..streams {
            let at = 6 + k * 2;
            lens.push(usize::from(u16::from_le_bytes([body.get(at).copied().unwrap_or(0), body.get(at + 1).copied().unwrap_or(0)])));
        }
        let mut at = 6 + streams * 2;
        if let Some(r) = self.reading.as_mut() {
            for (k, n) in lens.into_iter().enumerate() {
                let bytes = body.get(at..at + n).ok_or_else(|| PcError::Format("an E57 packet shorter than its streams".into()))?;
                if let Some((buf, _)) = r.streams.get_mut(k) {
                    buf.extend_from_slice(bytes);
                }
                at += n;
            }
            r.next += len;
        }
        Ok(true)
    }

    pub fn read_into(&mut self, max: usize, pc: &mut PointCloud, source: Option<u16>) -> Result<usize> {
        let mut n = 0;
        while n < max && self.at < self.scans.len() {
            if self.reading.is_none()
                && let Err(e) = self.start()
            {
                let name = self.scans.get(self.at).map(|s| s.name.clone()).unwrap_or_default();
                self.notes.push(format!("{name}: {e}"));
                self.at += 1;
                continue;
            }
            let Some(scan) = self.scans.get(self.at).cloned() else { break };
            // Decode the records every stream holds.
            let finished = loop {
                let ready = match self.reading.as_mut() {
                    None => break true,
                    Some(r) => {
                        if r.done >= scan.records {
                            break true;
                        }
                        if n >= max {
                            break false;
                        }
                        let ready =
                            scan.fields.iter().zip(&r.streams).all(|(f, (buf, bit))| (buf.len() as u64) * 8 - bit >= u64::from(f.bits()));
                        if !ready {
                            // Drop the bytes already read, then read on.
                            for (buf, bit) in &mut r.streams {
                                let whole = (*bit / 8) as usize;
                                if whole > 0 {
                                    buf.drain(..whole.min(buf.len()));
                                    *bit -= whole as u64 * 8;
                                }
                            }
                        }
                        ready
                    }
                };
                if !ready {
                    match self.packet() {
                        Ok(true) => continue,
                        Ok(false) => {
                            let left = scan.records - self.reading.as_ref().map_or(0, |r| r.done);
                            self.notes.push(format!("{}: {left} points the file doesn't hold", scan.name));
                            break true;
                        }
                        Err(e) => {
                            self.notes.push(format!("{}: {e}", scan.name));
                            break true;
                        }
                    }
                }
                let Some(r) = self.reading.as_mut() else { break true };
                let mut vals = [f64::NAN; 12];
                let mut roles = [Role::Other; 12];
                for (k, (f, (buf, bit))) in scan.fields.iter().zip(r.streams.iter_mut()).enumerate() {
                    let v = take(buf, bit, f.kind);
                    if let (Some(slot), Some(role)) = (vals.get_mut(k), roles.get_mut(k)) {
                        *slot = v;
                        *role = f.role;
                    }
                }
                r.done += 1;
                match point_of(&scan, &vals, &roles) {
                    Some(mut p) => {
                        if let Some(s) = source {
                            p.source = s;
                        }
                        pc.push(p);
                        n += 1;
                    }
                    None => self.invalid += 1,
                }
            };
            if finished {
                self.reading = None;
                self.at += 1;
            }
        }
        Ok(n)
    }
}

/// The next value of a stream.
fn take(buf: &[u8], bit: &mut u64, kind: Kind) -> f64 {
    let read = |bits: u32, bit: &mut u64| -> u64 {
        if bits == 0 {
            return 0;
        }
        let byte = (*bit / 8) as usize;
        let shift = (*bit % 8) as u32;
        let mut acc: u128 = 0;
        for k in 0..9 {
            acc |= u128::from(buf.get(byte + k).copied().unwrap_or(0)) << (8 * k);
        }
        *bit += u64::from(bits);
        let mask: u128 = if bits >= 64 { u128::from(u64::MAX) } else { (1u128 << bits) - 1 };
        ((acc >> shift) & mask) as u64
    };
    match kind {
        Kind::F32 => f64::from(f32::from_bits(read(32, bit) as u32)),
        Kind::F64 => f64::from_bits(read(64, bit)),
        Kind::Int { min, bits, scale, offset } => {
            let raw = read(bits, bit);
            (min as f64 + raw as f64) * scale + offset
        }
    }
}

fn point_of(scan: &Scan, vals: &[f64; 12], roles: &[Role; 12]) -> Option<Point> {
    let get = |r: Role| roles.iter().position(|x| *x == r).and_then(|k| vals.get(k).copied());
    if get(Role::Invalid).is_some_and(|v| v != 0.0) {
        return None;
    }
    let (x, y, z) = match (get(Role::X), get(Role::Y), get(Role::Z)) {
        (Some(x), Some(y), Some(z)) => (x, y, z),
        _ => {
            let (r, az, el) = (get(Role::Range)?, get(Role::Azimuth).unwrap_or(0.0), get(Role::Elevation).unwrap_or(0.0));
            (r * el.cos() * az.cos(), r * el.cos() * az.sin(), r * el.sin())
        }
    };
    if !(x.is_finite() && y.is_finite() && z.is_finite()) {
        return None;
    }
    let (x, y, z) = match scan.pose {
        Some((q, t)) => {
            let [w, a, b, c] = q;
            let r = [
                [1.0 - 2.0 * (b * b + c * c), 2.0 * (a * b - c * w), 2.0 * (a * c + b * w)],
                [2.0 * (a * b + c * w), 1.0 - 2.0 * (a * a + c * c), 2.0 * (b * c - a * w)],
                [2.0 * (a * c - b * w), 2.0 * (b * c + a * w), 1.0 - 2.0 * (a * a + b * b)],
            ];
            (
                r[0][0] * x + r[0][1] * y + r[0][2] * z + t[0],
                r[1][0] * x + r[1][1] * y + r[1][2] * z + t[1],
                r[2][0] * x + r[2][1] * y + r[2][2] * z + t[2],
            )
        }
        None => (x, y, z),
    };
    let scaled = |role: Role| -> Option<u16> {
        let v = get(role)?;
        let f = scan.fields.iter().find(|f| f.role == role)?;
        let span = f.hi - f.lo;
        let t = if span > 0.0 { (v - f.lo) / span } else { 0.0 };
        Some((t.clamp(0.0, 1.0) * 65535.0).round() as u16)
    };
    let rgb = match (scaled(Role::Red), scaled(Role::Green), scaled(Role::Blue)) {
        (Some(r), Some(g), Some(b)) => Some([r, g, b]),
        _ => None,
    };
    Some(Point { x, y, z, intensity: scaled(Role::Intensity).unwrap_or(0), return_number: 1, returns: 1, rgb, ..Point::default() })
}

fn attr_f(n: roxmltree::Node, name: &str) -> Option<f64> {
    n.attribute(name).and_then(|v| v.trim().parse::<f64>().ok())
}

fn child<'a, 'b>(n: roxmltree::Node<'a, 'b>, name: &str) -> Option<roxmltree::Node<'a, 'b>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn text_f(n: Option<roxmltree::Node>) -> Option<f64> {
    n?.text()?.trim().parse::<f64>().ok()
}

fn parse_scan(scan: roxmltree::Node, k: usize) -> std::result::Result<Scan, String> {
    let name = child(scan, "name").and_then(|n| n.text()).map_or_else(|| format!("Scan {}", k + 1), |t| t.trim().to_string());
    let points = child(scan, "points").ok_or("no points")?;
    if points.attribute("type") != Some("CompressedVector") {
        return Err("its points aren't a compressed vector".into());
    }
    let offset = attr_f(points, "fileOffset").ok_or("no file offset")? as u64;
    let records = attr_f(points, "recordCount").ok_or("no record count")? as u64;
    let proto = child(points, "prototype").ok_or("no prototype")?;
    let mut fields = Vec::new();
    for f in proto.children().filter(|c| c.is_element()) {
        let role = role_of(f.tag_name().name());
        let (kind, lo, hi) = match f.attribute("type") {
            Some("Float") => {
                let lo = attr_f(f, "minimum").unwrap_or(0.0);
                let hi = attr_f(f, "maximum").unwrap_or(1.0);
                (if f.attribute("precision") == Some("single") { Kind::F32 } else { Kind::F64 }, lo, hi)
            }
            Some(t @ ("Integer" | "ScaledInteger")) => {
                let min = attr_f(f, "minimum").unwrap_or(0.0) as i64;
                let max = attr_f(f, "maximum").unwrap_or(0.0) as i64;
                if max < min {
                    return Err(format!("{}: a maximum below its minimum", f.tag_name().name()));
                }
                let range = max.wrapping_sub(min) as u64;
                let bits = 64 - range.leading_zeros();
                let (scale, offset) =
                    if t == "ScaledInteger" { (attr_f(f, "scale").unwrap_or(1.0), attr_f(f, "offset").unwrap_or(0.0)) } else { (1.0, 0.0) };
                (Kind::Int { min, bits, scale, offset }, min as f64 * scale + offset, max as f64 * scale + offset)
            }
            other => return Err(format!("{}: values of type {} aren't read", f.tag_name().name(), other.unwrap_or("?"))),
        };
        fields.push(Field { role, kind, lo, hi });
    }
    if fields.len() > 12 {
        // Fields past the twelfth are still decoded to keep the streams in step, but not used.
        log::debug!("{name}: {} fields", fields.len());
    }
    // Colour and intensity limits, where the scan gives them.
    for (limits, roles) in [
        (
            "colorLimits",
            [
                ("colorRedMinimum", "colorRedMaximum", Role::Red),
                ("colorGreenMinimum", "colorGreenMaximum", Role::Green),
                ("colorBlueMinimum", "colorBlueMaximum", Role::Blue),
            ],
        ),
        ("intensityLimits", [("intensityMinimum", "intensityMaximum", Role::Intensity), ("", "", Role::Other), ("", "", Role::Other)]),
    ] {
        if let Some(l) = child(scan, limits) {
            for (lo, hi, role) in roles {
                if role == Role::Other {
                    continue;
                }
                if let (Some(a), Some(b), Some(f)) =
                    (text_f(child(l, lo)), text_f(child(l, hi)), fields.iter_mut().find(|f| f.role == role))
                    && b > a
                {
                    f.lo = a;
                    f.hi = b;
                }
            }
        }
    }
    let pose = child(scan, "pose").map(|p| {
        let q = child(p, "rotation").map_or([1.0, 0.0, 0.0, 0.0], |r| {
            [
                text_f(child(r, "w")).unwrap_or(1.0),
                text_f(child(r, "x")).unwrap_or(0.0),
                text_f(child(r, "y")).unwrap_or(0.0),
                text_f(child(r, "z")).unwrap_or(0.0),
            ]
        });
        let t = child(p, "translation").map_or([0.0; 3], |t| {
            [text_f(child(t, "x")).unwrap_or(0.0), text_f(child(t, "y")).unwrap_or(0.0), text_f(child(t, "z")).unwrap_or(0.0)]
        });
        (q, t)
    });
    let has_xyz = [Role::X, Role::Y, Role::Z].iter().all(|r| fields.iter().any(|f| f.role == *r));
    let has_sph = fields.iter().any(|f| f.role == Role::Range);
    if !has_xyz && !has_sph {
        return Err("neither Cartesian nor spherical coordinates".into());
    }
    Ok(Scan { name, offset, records, fields, pose })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small E57 file: one scan of `n` points with Cartesian doubles, 8-bit colour and a
    /// 12-bit scaled intensity, translated by `t`; pages of 1024 bytes with their checksums
    /// left as zeros (not checked).
    pub(crate) fn file(n: usize, t: [f64; 3]) -> Vec<u8> {
        const PAGE: usize = 1024;
        // Streams.
        let xs: Vec<f64> = (0..n).map(|i| i as f64 * 0.5).collect();
        let mut streams: Vec<Vec<u8>> = vec![Vec::new(); 7];
        for (i, x) in xs.iter().enumerate() {
            streams[0].extend_from_slice(&x.to_le_bytes());
            streams[1].extend_from_slice(&(i as f64 * 0.25).to_le_bytes());
            streams[2].extend_from_slice(&1.5f64.to_le_bytes());
            streams[3].push((i % 256) as u8);
            streams[4].push(200);
            streams[5].push(0);
        }
        // 12-bit intensities, packed.
        let mut bits: Vec<bool> = Vec::new();
        for i in 0..n {
            let v = (i * 7 % 4096) as u16;
            for b in 0..12 {
                bits.push(v >> b & 1 == 1);
            }
        }
        for chunk in bits.chunks(8) {
            let mut byte = 0u8;
            for (k, b) in chunk.iter().enumerate() {
                if *b {
                    byte |= 1 << k;
                }
            }
            streams[6].push(byte);
        }
        // One packet per 40 points' worth of each stream, roughly.
        let mut logical: Vec<u8> = Vec::new();
        // [0..48) header, then the binary section at logical 48.
        logical.extend(vec![0u8; 48]);
        let section_at = logical.len();
        logical.extend(vec![0u8; 32]);
        let data_at = logical.len();
        let per = 40usize;
        let mut done = [0usize; 7];
        let sizes = |k: usize, recs: usize| match k {
            0..=2 => recs * 8,
            3..=5 => recs,
            _ => (recs * 12).div_ceil(8),
        };
        let mut rec = 0;
        while rec < n {
            let upto = (rec + per).min(n);
            let mut lens = Vec::new();
            let mut body = Vec::new();
            for k in 0..7 {
                let end = if upto == n { streams[k].len() } else { sizes(k, upto).min(streams[k].len()) };
                let part = &streams[k][done[k]..end];
                lens.push(part.len() as u16);
                body.extend_from_slice(part);
                done[k] = end;
            }
            let mut pkt = vec![1u8, 0, 0, 0];
            pkt.extend_from_slice(&7u16.to_le_bytes());
            for l in &lens {
                pkt.extend_from_slice(&l.to_le_bytes());
            }
            pkt.extend(body);
            while pkt.len() % 4 != 0 {
                pkt.push(0);
            }
            let l = (pkt.len() - 1) as u16;
            pkt[2..4].copy_from_slice(&l.to_le_bytes());
            logical.extend(pkt);
            rec = upto;
        }
        let section_len = (logical.len() - section_at) as u64;
        let phys = |log: usize| (log / (PAGE - 4)) * PAGE + log % (PAGE - 4);
        logical[section_at] = 1;
        logical[section_at + 8..section_at + 16].copy_from_slice(&section_len.to_le_bytes());
        logical[section_at + 16..section_at + 24].copy_from_slice(&(phys(data_at) as u64).to_le_bytes());
        let xml = format!(
            r#"<?xml version="1.0"?><e57Root type="Structure" xmlns="http://www.astm.org/COMMIT/E57/2010-e57-v1.0"><data3D type="Vector"><vectorChild type="Structure"><name type="String">Station 1</name><pose type="Structure"><rotation type="Structure"><w type="Float">1</w><x type="Float">0</x><y type="Float">0</y><z type="Float">0</z></rotation><translation type="Structure"><x type="Float">{}</x><y type="Float">{}</y><z type="Float">{}</z></translation></pose><points type="CompressedVector" fileOffset="{}" recordCount="{n}"><prototype type="Structure"><cartesianX type="Float"/><cartesianY type="Float"/><cartesianZ type="Float"/><colorRed type="Integer" minimum="0" maximum="255"/><colorGreen type="Integer" minimum="0" maximum="255"/><colorBlue type="Integer" minimum="0" maximum="255"/><intensity type="ScaledInteger" minimum="0" maximum="4095" scale="1"/></prototype></points></vectorChild></data3D></e57Root>"#,
            t[0],
            t[1],
            t[2],
            phys(section_at)
        );
        let xml_at = logical.len();
        logical.extend(xml.as_bytes());
        // The header.
        let total_phys = phys(logical.len()) + PAGE;
        let mut head = Vec::new();
        head.extend_from_slice(b"ASTM-E57");
        head.extend_from_slice(&1u32.to_le_bytes());
        head.extend_from_slice(&0u32.to_le_bytes());
        head.extend_from_slice(&(total_phys as u64).to_le_bytes());
        head.extend_from_slice(&(phys(xml_at) as u64).to_le_bytes());
        head.extend_from_slice(&(xml.len() as u64).to_le_bytes());
        head.extend_from_slice(&(PAGE as u64).to_le_bytes());
        logical[..48].copy_from_slice(&head);
        // Into pages.
        let mut out = Vec::new();
        for chunk in logical.chunks(PAGE - 4) {
            out.extend_from_slice(chunk);
            out.extend(vec![0u8; PAGE - chunk.len()]);
        }
        out
    }

    #[test]
    fn an_e57_scan_reads_placed_by_its_pose() {
        let bytes = file(500, [1000.0, 2000.0, 10.0]);
        let mut r = E57Reader::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(r.count, 500);
        assert_eq!(r.scans()[0].0, "Station 1");
        let mut pc = PointCloud::default();
        while r.read_into(77, &mut pc, Some(4)).unwrap() > 0 {}
        assert!(r.notes.is_empty(), "{:?}", r.notes);
        assert_eq!(pc.len(), 500);
        let p = pc.point(10);
        assert_eq!((p.x, p.y, p.z), (1005.0, 2002.5, 11.5));
        assert_eq!(p.source, 4);
        assert_eq!(p.rgb.map(|c| c[0]), Some(10 * 257));
        // Intensity 70 of 4095, scaled to 16 bits.
        assert_eq!(p.intensity, ((70.0 / 4095.0) * 65535.0f64).round() as u16);
        assert!(E57Reader::new(std::io::Cursor::new(b"ASTM-E57".to_vec())).is_err());
    }
}
