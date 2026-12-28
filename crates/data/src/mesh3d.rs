//! 3D models read from glTF binary (`.glb`) and Wavefront OBJ (`.obj`) files, as triangles with a
//! colour each, for a point layer to stand on its points (Rupa 3D Studio's exports, SketchUp's,
//! Blender's). Textures aren't draped: a textured material takes its texture's average colour
//! (its opaque texels'), so leaf cards read as foliage and bark as bark.
//!
//! The file is hostile: every accessor is checked against its buffer view and buffer, counts and
//! the triangles kept are capped, and node trees are walked to a bounded depth.

use serde_json::Value as Json;

use crate::{DataError, Result};

/// The field a city model's layer keeps each object's 3D shape in.
pub const MESH_FIELD: &str = "mesh3d";
/// The most triangles a model keeps: a file with more is reduced to it as it is read.
pub const MAX_TRIANGLES: usize = 60_000;
/// The most triangles a model file may hold: past it, the file is refused with a way out (reduce
/// faces first).
pub const MAX_READ_TRIANGLES: usize = MAX_TRIANGLES * 8;
/// The most bytes a model file may hold.
pub const MAX_FILE: u64 = 64 << 20;
/// How deep a glTF node tree is walked.
const MAX_DEPTH: usize = 32;

/// A model: its corners (metres: x east, y north, z up, standing on z = 0 and centred on
/// x = y = 0), its triangles (indices into them) and each triangle's colour (RGBA).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh3d {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Each triangle's colour: where it has a picture ([`Skin`]), the picture's average.
    pub colors: Vec<[u8; 4]>,
    /// Its pictures (a model's textures), drawn on its triangles; `None` for a model of
    /// colours alone.
    pub skin: Option<Skin>,
}

/// A model's pictures, its textures packed side by side in one, and where each triangle's
/// corners fall on it: leaves cut out of their cards, bark and fruit as they were painted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    pub width: u32,
    pub height: u32,
    /// Its pixels, RGBA (not premultiplied). Alpha under [`Skin::CUT`] is a hole (a leaf
    /// card's background); a triangle without a picture points at its white corner. Shared:
    /// the many trees grown from one set of pictures hold it once.
    pub rgba: std::sync::Arc<[u8]>,
    /// Each triangle's corners on it, 0 to [`u16::MAX`] across and down.
    pub uvs: Vec<[[u16; 2]; 3]>,
    /// Each triangle's colour its picture is multiplied by (the material's and its corners').
    pub tints: Vec<[u8; 4]>,
}

impl Skin {
    /// Alpha below this is a hole.
    pub const CUT: u8 = 128;
    /// The most pixels a side of a skin.
    pub const MAX_SIDE: u32 = 2048;

    /// The colour at `(u, v)` (0 to 1 across and down; outside, its edge's), not premultiplied.
    pub fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        let (w, h) = (self.width.max(1), self.height.max(1));
        let x = ((u * w as f32) as i64).clamp(0, i64::from(w) - 1) as usize;
        let y = ((v * h as f32) as i64).clamp(0, i64::from(h) - 1) as usize;
        let i = (y * w as usize + x) * 4;
        match self.rgba.get(i..i + 4) {
            Some(p) => [p[0], p[1], p[2], p[3]],
            None => [255; 4],
        }
    }

    /// Kept for the triangles `kept` (their places before), in that order.
    fn keep(&mut self, kept: &[usize]) {
        self.uvs = kept.iter().map(|&i| self.uvs.get(i).copied().unwrap_or_default()).collect();
        self.tints = kept.iter().map(|&i| self.tints.get(i).copied().unwrap_or([255; 4])).collect();
    }
}

impl Mesh3d {
    /// How tall it stands (metres).
    pub fn height(&self) -> f32 {
        self.positions.iter().map(|p| p[2]).fold(0.0, f32::max)
    }

    /// Keeps only the triangles whose corners exist and are numbers, and only the corners they
    /// use (a model's buffers often hold corners no triangle names, such as those a face
    /// reduction left, which would stretch its size and outgrow a project's limit).
    fn compact(&mut self) {
        let n = self.positions.len();
        let ok = |i: u32| self.positions.get(i as usize).is_some_and(|p| p.iter().all(|v| v.is_finite()));
        let mut remap = vec![u32::MAX; n];
        let mut positions = Vec::new();
        let mut triangles = Vec::with_capacity(self.triangles.len());
        let mut colors = Vec::with_capacity(self.colors.len());
        let mut kept = Vec::with_capacity(self.triangles.len());
        for (k, (t, c)) in self.triangles.iter().zip(&self.colors).enumerate() {
            if !t.iter().all(|&i| ok(i)) {
                continue;
            }
            kept.push(k);
            let mut out = [0u32; 3];
            for (o, &i) in out.iter_mut().zip(t) {
                let Some(slot) = remap.get_mut(i as usize) else { continue };
                if *slot == u32::MAX {
                    *slot = positions.len() as u32;
                    positions.push(self.positions.get(i as usize).copied().unwrap_or_default());
                }
                *o = *slot;
            }
            triangles.push(out);
            colors.push(*c);
        }
        self.positions = positions;
        self.triangles = triangles;
        self.colors = colors;
        if let Some(skin) = &mut self.skin {
            skin.keep(&kept);
        }
    }

    /// Only the first `max` triangles kept.
    fn truncate(&mut self, max: usize) {
        self.triangles.truncate(max);
        self.colors.truncate(max);
        if let Some(skin) = &mut self.skin {
            skin.uvs.truncate(max);
            skin.tints.truncate(max);
        }
    }

    /// Reduced to at most `max` triangles by merging the corners that share a cell of a grid
    /// over it (each to their middle), coarser until few enough are left: a shape keeps its
    /// outline and colours, its finest detail goes. Triangles merged to a line or a point go.
    pub fn reduce(&mut self, max: usize) {
        let max = max.max(1);
        if self.triangles.len() <= max {
            return;
        }
        // Leaf cards (pictures with clear corners) are thinned out whole, a card's two triangles
        // together: merging their corners would tear the leaves off their pictures.
        if let Some(skin) = &self.skin {
            let card = |i: usize| {
                skin.uvs
                    .get(i)
                    .is_some_and(|uv| uv.iter().any(|q| skin.sample(f32::from(q[0]) / 65535.0, f32::from(q[1]) / 65535.0)[3] < Skin::CUT))
            };
            let cards: Vec<usize> = (0..self.triangles.len()).filter(|&i| card(i)).collect();
            if !cards.is_empty() {
                let rest: Vec<usize> = (0..self.triangles.len()).filter(|&i| !card(i)).collect();
                let keep_cards = max.saturating_sub(rest.len()).max(max / 2).min(cards.len());
                let mut rest = self.part(&rest);
                rest.cluster(max - keep_cards);
                // Evenly over the cards: pair `j` kept where the count kept so far steps up.
                let pairs = cards.len().div_ceil(2);
                let kept_pairs = (keep_cards / 2).max(1);
                let thinned: Vec<usize> = cards
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| (k / 2 + 1) * kept_pairs / pairs > (k / 2) * kept_pairs / pairs)
                    .map(|(_, &i)| i)
                    .collect();
                let cards = self.part(&thinned);
                *self = rest;
                self.append(cards);
                self.compact();
                return;
            }
        }
        self.cluster(max);
    }

    /// The triangles `which` alone (in that order), with their corners.
    fn part(&self, which: &[usize]) -> Mesh3d {
        let mut m = Mesh3d {
            positions: self.positions.clone(),
            triangles: which.iter().filter_map(|&i| self.triangles.get(i).copied()).collect(),
            colors: which.iter().filter_map(|&i| self.colors.get(i).copied()).collect(),
            skin: self.skin.clone(),
        };
        if let Some(skin) = &mut m.skin {
            skin.keep(which);
        }
        m.compact();
        m
    }

    /// `other`'s triangles added (its pictures the same as these).
    fn append(&mut self, other: Mesh3d) {
        let base = self.positions.len() as u32;
        self.positions.extend(other.positions);
        self.triangles.extend(other.triangles.iter().map(|t| t.map(|i| i + base)));
        self.colors.extend(other.colors);
        if let (Some(a), Some(b)) = (&mut self.skin, other.skin) {
            a.uvs.extend(b.uvs);
            a.tints.extend(b.tints);
        }
    }

    /// [`Mesh3d::reduce`] by merging corners on a grid.
    fn cluster(&mut self, max: usize) {
        let max = max.max(1);
        if self.triangles.len() <= max {
            return;
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in self.positions.iter().filter(|p| p.iter().all(|v| v.is_finite())) {
            for ((l, h), v) in lo.iter_mut().zip(hi.iter_mut()).zip(p) {
                *l = l.min(*v);
                *h = h.max(*v);
            }
        }
        let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0f32, f32::max);
        if !(size.is_finite() && size > 0.0) {
            self.truncate(max);
            self.compact();
            return;
        }
        let original = (self.positions.clone(), self.triangles.clone(), self.colors.clone());
        // Cells along the longest side: fewer each round.
        let mut cells = 1024.0f32;
        while cells >= 1.0 {
            let cell = size / cells;
            let key = |p: &[f32; 3]| -> u64 {
                let q = |k: usize| (((p[k] - lo[k]) / cell).floor().clamp(0.0, 2_000_000.0)) as u64;
                (q(0) << 42) | (q(1) << 21) | q(2)
            };
            let (positions, triangles, colors) = (&original.0, &original.1, &original.2);
            let mut slot: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
            let mut sums: Vec<([f64; 3], u32)> = Vec::new();
            let mut remap = vec![u32::MAX; positions.len()];
            for (i, p) in positions.iter().enumerate() {
                if !p.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let s = *slot.entry(key(p)).or_insert_with(|| {
                    sums.push(([0.0; 3], 0));
                    (sums.len() - 1) as u32
                });
                if let (Some(r), Some(sum)) = (remap.get_mut(i), sums.get_mut(s as usize)) {
                    *r = s;
                    for (acc, v) in sum.0.iter_mut().zip(p.iter()) {
                        *acc += f64::from(*v);
                    }
                    sum.1 += 1;
                }
            }
            let mut tris = Vec::new();
            let mut cols = Vec::new();
            let mut kept = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for (k, (t, c)) in triangles.iter().zip(colors).enumerate() {
                let m = t.map(|i| remap.get(i as usize).copied().unwrap_or(u32::MAX));
                if m.contains(&u32::MAX) || m[0] == m[1] || m[1] == m[2] || m[0] == m[2] {
                    continue;
                }
                // The same triangle twice, wound the same way, is drawn once.
                let first = (0..3).min_by_key(|&j| m[j]).unwrap_or(0);
                if seen.insert([m[first], m[(first + 1) % 3], m[(first + 2) % 3]]) {
                    tris.push(m);
                    cols.push(*c);
                    kept.push(k);
                }
            }
            if tris.len() <= max || cells <= 1.0 {
                self.positions = sums.iter().map(|(s, n)| s.map(|v| (v / f64::from((*n).max(1))) as f32)).collect();
                self.triangles = tris;
                self.colors = cols;
                if let Some(skin) = &mut self.skin {
                    skin.keep(&kept);
                }
                self.truncate(max);
                self.compact();
                return;
            }
            // Fewer cells as far as the count asks, at least a fifth fewer.
            let ratio = (max as f32 / tris.len() as f32).sqrt().clamp(0.3, 0.8);
            cells = (cells * ratio).max(1.0).floor();
        }
    }

    /// Stands it on z = 0, centred on x = y = 0, keeping only the triangles that name real
    /// corners and the corners they use.
    fn settle(&mut self) {
        self.compact();
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in &self.positions {
            for ((l, h), v) in lo.iter_mut().zip(hi.iter_mut()).zip(p) {
                *l = l.min(*v);
                *h = h.max(*v);
            }
        }
        if lo.iter().chain(&hi).all(|v| v.is_finite()) {
            let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
            for p in &mut self.positions {
                *p = [p[0] - cx, p[1] - cy, p[2] - lo[2]];
            }
        }
    }

    /// Packed for a project file: base64 of its corner count, triangle count, corners (f32),
    /// triangles (u32) and colours, little-endian.
    pub fn pack(&self) -> String {
        use base64::Engine;
        let mut b = Vec::with_capacity(8 + self.positions.len() * 12 + self.triangles.len() * 16);
        b.extend((self.positions.len() as u32).to_le_bytes());
        b.extend((self.triangles.len() as u32).to_le_bytes());
        for p in &self.positions {
            for v in p {
                b.extend(v.to_le_bytes());
            }
        }
        for t in &self.triangles {
            for v in t {
                b.extend(v.to_le_bytes());
            }
        }
        for c in &self.colors {
            b.extend(c);
        }
        // Its pictures after (projects from before have none): a PNG, and each triangle's
        // corners on it and tint.
        if let Some(skin) = &self.skin
            && let Some(png) = skin_png(skin)
            && skin.uvs.len() == self.triangles.len()
            && skin.tints.len() == self.triangles.len()
        {
            b.extend(SKIN_MARK);
            b.extend((png.len() as u32).to_le_bytes());
            b.extend(&png);
            for t in &skin.uvs {
                for c in t {
                    b.extend(c[0].to_le_bytes());
                    b.extend(c[1].to_le_bytes());
                }
            }
            for t in &skin.tints {
                b.extend(t);
            }
        }
        base64::engine::general_purpose::STANDARD.encode(b)
    }

    /// A model [`Mesh3d::pack`] packed; `None` for text that isn't one.
    pub fn unpack(s: &str) -> Option<Mesh3d> {
        use base64::Engine;
        let b = base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()?;
        let u32_at = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
        let (n, m) = (u32_at(0)? as usize, u32_at(4)? as usize);
        // Corners past three a triangle: kept by projects saved before models were compacted on
        // the way in, read and compacted here.
        let plain = 8 + n * 12 + m * 16;
        if m > MAX_TRIANGLES
            || n > MAX_TRIANGLES * 48
            || b.len() < plain
            || (b.len() > plain && b.get(plain..plain + 4) != Some(&SKIN_MARK[..]))
        {
            return None;
        }
        let f = |i: usize| -> Option<f32> { Some(f32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
        let mut mesh = Mesh3d::default();
        for k in 0..n {
            let o = 8 + k * 12;
            mesh.positions.push([f(o)?, f(o + 4)?, f(o + 8)?]);
        }
        let t0 = 8 + n * 12;
        for k in 0..m {
            let o = t0 + k * 12;
            mesh.triangles.push([u32_at(o)?, u32_at(o + 4)?, u32_at(o + 8)?]);
        }
        let c0 = t0 + m * 12;
        for k in 0..m {
            let c = b.get(c0 + k * 4..c0 + k * 4 + 4)?;
            mesh.colors.push([c[0], c[1], c[2], c[3]]);
        }
        if b.len() > plain {
            // Its pictures: left off (drawn in their colours) when they can't be read.
            let len = u32_at(plain + 4)? as usize;
            let png = b.get(plain + 8..(plain + 8).checked_add(len)?)?;
            let at = plain + 8 + len;
            let rest = b.get(at..)?;
            if rest.len() == m * 16 {
                let u16_at = |i: usize| -> u16 { rest.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]])) };
                let uvs = (0..m).map(|k| [0, 1, 2].map(|c| [u16_at(k * 12 + c * 4), u16_at(k * 12 + c * 4 + 2)])).collect();
                let tints =
                    (0..m).map(|k| rest.get(m * 12 + k * 4..m * 12 + k * 4 + 4).map_or([255; 4], |t| [t[0], t[1], t[2], t[3]])).collect();
                if let Some((width, height, rgba)) = png_rgba(png) {
                    mesh.skin = Some(Skin { width, height, rgba: rgba.into(), uvs, tints });
                }
            }
        }
        if n > MAX_TRIANGLES * 3
            || mesh.positions.iter().flatten().any(|v| !v.is_finite())
            || mesh.triangles.iter().flatten().any(|&i| i as usize >= n)
        {
            mesh.compact();
        }
        (!mesh.triangles.is_empty()).then_some(mesh)
    }
}

/// What marks a packed model's pictures.
const SKIN_MARK: [u8; 4] = *b"SKN1";

/// A skin's pixels as a PNG.
fn skin_png(skin: &Skin) -> Option<Vec<u8>> {
    let img = image::RgbaImage::from_raw(skin.width, skin.height, skin.rgba.to_vec())?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A PNG's pixels (RGBA) and size, within a skin's.
fn png_rgba(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    (w > 0 && h > 0 && w <= Skin::MAX_SIDE && h <= Skin::MAX_SIDE).then(|| (w, h, img.into_raw()))
}

/// The corners of a simple polygon's triangles (ear clipping), as indices into it; a fan past
/// 2,000 corners or when its corners won't clip.
pub fn ear_clip(poly: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n > 2000 {
        return (1..n - 1).map(|i| [0, i, i + 1]).collect();
    }
    let pt = |i: usize| poly.get(i).copied().unwrap_or((0.0, 0.0));
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let area: f64 = (0..n).map(|i| cross((0.0, 0.0), pt(i), pt((i + 1) % n))).sum();
    let ccw = area > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while idx.len() > 3 {
        let m = idx.len();
        let ear = (0..m).find(|&k| {
            let (a, b, c) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let turn = cross(pt(a), pt(b), pt(c));
            if (ccw && turn <= 0.0) || (!ccw && turn >= 0.0) {
                return false;
            }
            idx.iter().all(|&q| {
                if q == a || q == b || q == c {
                    return true;
                }
                let p = pt(q);
                let (d1, d2, d3) = (cross(pt(a), pt(b), p), cross(pt(b), pt(c), p), cross(pt(c), pt(a), p));
                let (neg, pos) = (d1 < 0.0 || d2 < 0.0 || d3 < 0.0, d1 > 0.0 || d2 > 0.0 || d3 > 0.0);
                neg && pos
            })
        });
        match ear {
            Some(k) => {
                out.push([idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]]);
                idx.remove(k);
            }
            None => {
                let first = idx[0];
                out.extend(idx.windows(2).skip(1).map(|w| [first, w[0], w[1]]));
                return out;
            }
        }
    }
    if let [a, b, c] = idx[..] {
        out.push([a, b, c]);
    }
    out
}

/// A city object's surfaces as a model: each face (its outer ring; holes are filled) cut into
/// triangles in its own plane, roofs (faces turned up) in a tiled roof's colour and the rest in a
/// wall's, faces marked `ground` left out (they are under it). Its x and y are the file's, so
/// metres in a projected system; `None` with no triangles, and `Err` past [`MAX_TRIANGLES`].
pub fn from_faces<'a>(faces: impl Iterator<Item = (&'a Vec<Vec<[f64; 3]>>, bool)>) -> Result<Option<Mesh3d>> {
    let mut mesh = Mesh3d::default();
    // The corners in the file's numbers until they are moved to the model's own middle: f32 holds
    // a projected system's millions of metres only to a decimetre.
    let mut corners: Vec<[f64; 3]> = Vec::new();
    let faces: Vec<(&Vec<Vec<[f64; 3]>>, bool)> = faces.filter(|(_, ground)| !ground).collect();
    // A level face at the very bottom is a floor, under the object: left out as a ground is.
    let bottom =
        faces.iter().filter_map(|(f, _)| f.first()).flatten().map(|p| p[2]).filter(|z| z.is_finite()).fold(f64::INFINITY, f64::min);
    for (face, _) in faces {
        let Some(ring) = face.first() else { continue };
        let mut pts: Vec<[f64; 3]> = ring.iter().copied().filter(|p| p.iter().all(|v| v.is_finite())).collect();
        if pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        if pts.len() < 3 {
            continue;
        }
        // Newell's normal: the face's plane, whatever its winding.
        let mut n = [0.0f64; 3];
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if !(len > 0.0 && len.is_finite()) {
            continue;
        }
        // Drawn in the plane the face is most square to.
        let (ax, ay) = if n[2].abs() >= n[0].abs() && n[2].abs() >= n[1].abs() {
            (0, 1)
        } else if n[0].abs() >= n[1].abs() {
            (1, 2)
        } else {
            (0, 2)
        };
        if n[2].abs() / len > 0.99 && pts.iter().all(|p| (p[2] - bottom).abs() < 0.01) {
            continue;
        }
        let flat: Vec<(f64, f64)> = pts.iter().map(|p| (p[ax], p[ay])).collect();
        // Turned up or down (a file may wind its faces either way): a roof.
        let roof = n[2].abs() / len > 0.3;
        let colour = if roof { [168, 92, 70, 255] } else { [226, 219, 206, 255] };
        let base = corners.len() as u32;
        corners.extend(pts.iter().copied());
        for t in ear_clip(&flat) {
            if mesh.triangles.len() >= MAX_TRIANGLES {
                return Err(too_many(MAX_TRIANGLES));
            }
            mesh.triangles.push(t.map(|i| base + i as u32));
            mesh.colors.push(colour);
        }
    }
    if mesh.triangles.is_empty() {
        return Ok(None);
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &corners {
        for ((l, h), v) in lo.iter_mut().zip(hi.iter_mut()).zip(p) {
            *l = l.min(*v);
            *h = h.max(*v);
        }
    }
    let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
    mesh.positions = corners.iter().map(|p| [(p[0] - cx) as f32, (p[1] - cy) as f32, (p[2] - lo[2]) as f32]).collect();
    Ok(Some(mesh))
}

/// What reading a model left out or changed, for the reader to say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshReport {
    /// Textures drawn as their average colour.
    pub textures_averaged: usize,
    /// Primitives that aren't triangles (points, lines), skipped.
    pub skipped_primitives: usize,
    /// Faces of more than three corners, cut into triangles.
    pub polygons_split: usize,
    /// Textures drawn on it (its [`Skin`]).
    pub textures_drawn: usize,
    /// The triangles the file held when there were more than [`MAX_TRIANGLES`], so the model was
    /// reduced to fewer; 0 when it wasn't.
    pub reduced_from: usize,
}

fn too_many(max: usize) -> DataError {
    DataError::Format(format!(
        "the model has more than {max} triangles; reduce its faces first (Rupa 3D Studio: Property › Reduce faces to 20k or 50k)"
    ))
}

/// A model from `bytes` named `name`: a `.glb` (by its magic) or else OBJ text, with `mtl` its
/// material file's text when there is one.
pub fn read(bytes: &[u8], mtl: Option<&str>) -> Result<(Mesh3d, MeshReport)> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(DataError::Format(format!("the model file is larger than {} MB", MAX_FILE >> 20)));
    }
    let (mut mesh, mut report) = if bytes.starts_with(b"glTF") {
        read_glb(bytes)?
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| DataError::Format("the model is neither a .glb nor an OBJ text file".into()))?;
        read_obj(text, mtl)?
    };
    // A model of many faces (Rupa's exports keep every one) is reduced, not refused.
    let n = mesh.triangles.len();
    if n > MAX_TRIANGLES {
        mesh.reduce(MAX_TRIANGLES);
        mesh.settle();
        report.reduced_from = n;
    }
    Ok((mesh, report))
}

/// From glTF's axes (y up, z toward the viewer) to the map's (z up, y north).
pub(crate) fn axes(p: [f32; 3]) -> [f32; 3] {
    [p[0], -p[2], p[1]]
}

pub(crate) type Mat4 = [f32; 16];

pub(crate) const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `a × b`, column-major as glTF writes them.
pub(crate) fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

pub(crate) fn apply(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

pub(crate) fn floats(v: Option<&Json>) -> Vec<f32> {
    v.and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_f64).map(|f| f as f32).collect()).unwrap_or_default()
}

/// A node's own transform: its matrix, else translation × rotation × scale.
pub(crate) fn local(node: &Json) -> Mat4 {
    let m = floats(node.get("matrix"));
    if m.len() == 16 && m.iter().all(|v| v.is_finite()) {
        let mut o = [0.0; 16];
        o.copy_from_slice(&m);
        return o;
    }
    let t = floats(node.get("translation"));
    let r = floats(node.get("rotation"));
    let s = floats(node.get("scale"));
    let (tx, ty, tz) = if t.len() == 3 { (t[0], t[1], t[2]) } else { (0.0, 0.0, 0.0) };
    let (x, y, z, w) = if r.len() == 4 { (r[0], r[1], r[2], r[3]) } else { (0.0, 0.0, 0.0, 1.0) };
    let (sx, sy, sz) = if s.len() == 3 { (s[0], s[1], s[2]) } else { (1.0, 1.0, 1.0) };
    let rot = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        0.0,
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        0.0,
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let scale = [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0];
    let trans = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0];
    let o = mul(&trans, &mul(&rot, &scale));
    if o.iter().all(|v| v.is_finite()) { o } else { IDENTITY }
}

pub(crate) struct Glb<'a> {
    pub(crate) json: Json,
    pub(crate) bin: &'a [u8],
}

impl Glb<'_> {
    pub(crate) fn arr(&self, k: &str) -> &[Json] {
        self.json.get(k).and_then(Json::as_array).map_or(&[], Vec::as_slice)
    }

    /// An accessor's elements, each `width` numbers, as f32 (normalised integers to 0..1).
    pub(crate) fn accessor(&self, i: usize, width: usize) -> Option<Vec<f32>> {
        let a = self.arr("accessors").get(i)?;
        let count = a.get("count")?.as_u64()? as usize;
        let comps = match a.get("type")?.as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        if comps < width || count > MAX_READ_TRIANGLES * 3 {
            return None;
        }
        let ct = a.get("componentType")?.as_u64()?;
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return None,
        };
        let normalized = a.get("normalized").and_then(Json::as_bool).unwrap_or(false);
        let bv = self.arr("bufferViews").get(a.get("bufferView")?.as_u64()? as usize)?;
        if bv.get("buffer").and_then(Json::as_u64).unwrap_or(0) != 0 {
            return None;
        }
        let start = bv.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize
            + a.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let stride = bv.get("byteStride").and_then(Json::as_u64).map_or(comps * size, |s| s as usize).max(comps * size);
        let view_end =
            (bv.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize).checked_add(bv.get("byteLength")?.as_u64()? as usize)?;
        let mut out = Vec::with_capacity(count * width);
        for e in 0..count {
            let o = start.checked_add(e.checked_mul(stride)?)?;
            if o + comps * size > view_end {
                return None;
            }
            for c in 0..width {
                let at = o + c * size;
                let b = self.bin.get(at..at + size)?;
                let v = match ct {
                    5126 => f32::from_le_bytes(b.try_into().ok()?),
                    5125 => u32::from_le_bytes(b.try_into().ok()?) as f32,
                    5123 => {
                        let v = u16::from_le_bytes(b.try_into().ok()?) as f32;
                        if normalized { v / 65535.0 } else { v }
                    }
                    5122 => {
                        let v = i16::from_le_bytes(b.try_into().ok()?) as f32;
                        if normalized { (v / 32767.0).max(-1.0) } else { v }
                    }
                    5121 => {
                        let v = f32::from(*b.first()?);
                        if normalized { v / 255.0 } else { v }
                    }
                    _ => {
                        let v = f32::from(*b.first()? as i8);
                        if normalized { (v / 127.0).max(-1.0) } else { v }
                    }
                };
                out.push(v);
            }
        }
        Some(out)
    }

    /// Indices as integers (exact past f32's 2^24, which a capped model never reaches).
    pub(crate) fn indices(&self, i: usize) -> Option<Vec<u32>> {
        Some(self.accessor(i, 1)?.into_iter().map(|v| v as u32).collect())
    }

    /// A material's colour: its base colour factor times its texture's average opaque colour.
    fn material(&self, i: Option<usize>, report: &mut MeshReport, cache: &mut std::collections::HashMap<usize, [f32; 4]>) -> [f32; 4] {
        let Some(m) = i.and_then(|i| self.arr("materials").get(i)) else { return [0.8, 0.8, 0.8, 1.0] };
        let pbr = m.get("pbrMetallicRoughness");
        let f = floats(pbr.and_then(|p| p.get("baseColorFactor")));
        let mut c = if f.len() == 4 { [f[0], f[1], f[2], f[3]] } else { [1.0; 4] };
        if let Some(t) = pbr.and_then(|p| p.get("baseColorTexture")).and_then(|t| t.get("index")).and_then(Json::as_u64) {
            let t = t as usize;
            let avg = match cache.get(&t) {
                Some(a) => Some(*a),
                None => {
                    let a = self.texture_average(t);
                    if let Some(a) = a {
                        cache.insert(t, a);
                        report.textures_averaged += 1;
                    }
                    a
                }
            };
            if let Some(a) = avg {
                c = [c[0] * a[0], c[1] * a[1], c[2] * a[2], c[3]];
            }
        }
        c
    }

    /// A material's base colour factor, and its picture (texture) with whether its clear parts
    /// are holes (alpha mode MASK or BLEND).
    fn picture(&self, i: Option<usize>) -> ([f32; 4], Option<(usize, bool)>) {
        let Some(m) = i.and_then(|i| self.arr("materials").get(i)) else { return ([0.8, 0.8, 0.8, 1.0], None) };
        let pbr = m.get("pbrMetallicRoughness");
        let f = floats(pbr.and_then(|p| p.get("baseColorFactor")));
        let c = if f.len() == 4 { [f[0], f[1], f[2], f[3]] } else { [1.0; 4] };
        let tex = pbr.and_then(|p| p.get("baseColorTexture")).and_then(|t| t.get("index")).and_then(Json::as_u64).map(|t| t as usize);
        let cut = m.get("alphaMode").and_then(Json::as_str).is_some_and(|a| a != "OPAQUE");
        (c, tex.map(|t| (t, cut)))
    }

    /// A texture's picture, at most `side` pixels a side.
    fn texture_image(&self, t: usize, side: u32) -> Option<image::RgbaImage> {
        let src = self.arr("textures").get(t)?.get("source")?.as_u64()? as usize;
        let img = self.arr("images").get(src)?;
        let bv = self.arr("bufferViews").get(img.get("bufferView")?.as_u64()? as usize)?;
        let o = bv.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let l = bv.get("byteLength")?.as_u64()? as usize;
        let bytes = self.bin.get(o..o.checked_add(l)?)?;
        let im = image::load_from_memory(bytes).ok()?;
        let im = if im.width() > side || im.height() > side { im.resize(side, side, image::imageops::FilterType::Triangle) } else { im };
        Some(im.to_rgba8())
    }

    fn texture_average(&self, t: usize) -> Option<[f32; 4]> {
        let src = self.arr("textures").get(t)?.get("source")?.as_u64()? as usize;
        let img = self.arr("images").get(src)?;
        let bv = self.arr("bufferViews").get(img.get("bufferView")?.as_u64()? as usize)?;
        let o = bv.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
        let l = bv.get("byteLength")?.as_u64()? as usize;
        let bytes = self.bin.get(o..o.checked_add(l)?)?;
        let im = image::load_from_memory(bytes).ok()?.thumbnail(64, 64).to_rgba8();
        let (mut s, mut n) = ([0f64; 3], 0f64);
        for p in im.pixels() {
            if p.0[3] >= 128 {
                for (sum, v) in s.iter_mut().zip(p.0) {
                    *sum += f64::from(v);
                }
                n += 1.0;
            }
        }
        (n > 0.0).then(|| [(s[0] / n / 255.0) as f32, (s[1] / n / 255.0) as f32, (s[2] / n / 255.0) as f32, 1.0])
    }
}

fn to_rgba(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// A glTF binary's two parts.
pub(crate) fn open_glb(bytes: &[u8]) -> Result<Glb<'_>> {
    let bad = |m: &str| DataError::Format(format!("not a readable .glb: {m}"));
    let u32_at = |i: usize| bytes.get(i..i + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    if u32_at(4) != Some(2) {
        return Err(bad("only glTF 2.0 is read"));
    }
    let mut at = 12usize;
    let (mut json, mut bin): (Option<Json>, &[u8]) = (None, &[]);
    while at + 8 <= bytes.len() {
        let (len, kind) = (u32_at(at).ok_or_else(|| bad("a chunk is cut short"))? as usize, u32_at(at + 4).unwrap_or(0));
        let body = bytes.get(at + 8..at + 8 + len).ok_or_else(|| bad("a chunk runs past the file"))?;
        match kind {
            0x4E4F_534A => json = Some(serde_json::from_slice(body).map_err(|e| bad(&e.to_string()))?),
            0x004E_4942 => bin = body,
            _ => {}
        }
        at += 8 + len;
    }
    Ok(Glb { json: json.ok_or_else(|| bad("no JSON chunk"))?, bin })
}

/// A glTF binary: its scene's meshes, each node's transform applied.
pub fn read_glb(bytes: &[u8]) -> Result<(Mesh3d, MeshReport)> {
    let glb = open_glb(bytes)?;
    let bad = |m: &str| DataError::Format(format!("not a readable .glb: {m}"));
    let mut mesh = Mesh3d::default();
    let mut report = MeshReport::default();
    let mut cache = std::collections::HashMap::new();
    let scene = glb.json.get("scene").and_then(Json::as_u64).unwrap_or(0) as usize;
    let roots: Vec<usize> = glb
        .arr("scenes")
        .get(scene)
        .and_then(|s| s.get("nodes"))
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(Json::as_u64).map(|v| v as usize).collect())
        .unwrap_or_else(|| (0..glb.arr("nodes").len()).collect());
    let mut stack: Vec<(usize, Mat4, usize)> = roots.into_iter().map(|n| (n, IDENTITY, 0)).collect();
    let mut visits = 0usize;
    // The pictures its triangles are painted with (texture, cut out), and each triangle's: its
    // picture and corners on it, and its tint.
    let mut pictures: Vec<(usize, bool)> = Vec::new();
    let mut painted: Vec<Painted> = Vec::new();
    while let Some((ni, parent, depth)) = stack.pop() {
        visits += 1;
        if depth > MAX_DEPTH || visits > 100_000 {
            continue;
        }
        let Some(node) = glb.arr("nodes").get(ni) else { continue };
        let m = mul(&parent, &local(node));
        if let Some(children) = node.get("children").and_then(Json::as_array) {
            stack.extend(children.iter().filter_map(Json::as_u64).map(|c| (c as usize, m, depth + 1)));
        }
        let Some(me) = node.get("mesh").and_then(Json::as_u64).and_then(|i| glb.arr("meshes").get(i as usize)) else { continue };
        for prim in me.get("primitives").and_then(Json::as_array).map_or(&[][..], Vec::as_slice) {
            if prim.get("mode").and_then(Json::as_u64).unwrap_or(4) != 4 {
                report.skipped_primitives += 1;
                continue;
            }
            let attrs = prim.get("attributes");
            let Some(pos) = attrs.and_then(|a| a.get("POSITION")).and_then(Json::as_u64).and_then(|i| glb.accessor(i as usize, 3)) else {
                report.skipped_primitives += 1;
                continue;
            };
            let colors = attrs.and_then(|a| a.get("COLOR_0")).and_then(Json::as_u64).and_then(|i| glb.accessor(i as usize, 3));
            let material = prim.get("material").and_then(Json::as_u64).map(|v| v as usize);
            let mat = glb.material(material, &mut report, &mut cache);
            let (factor, picture) = glb.picture(material);
            let uv = picture
                .and_then(|_| attrs.and_then(|a| a.get("TEXCOORD_0")).and_then(Json::as_u64).and_then(|i| glb.accessor(i as usize, 2)));
            let slot = picture.filter(|_| uv.is_some()).map(|p| match pictures.iter().position(|q| *q == p) {
                Some(i) => i,
                None => {
                    pictures.push(p);
                    pictures.len() - 1
                }
            });
            let n = pos.len() / 3;
            let idx = match prim.get("indices").and_then(Json::as_u64) {
                Some(i) => glb.indices(i as usize).ok_or_else(|| bad("an index accessor can't be read"))?,
                None => (0..n as u32).collect(),
            };
            let base = mesh.positions.len() as u32;
            for k in 0..n {
                mesh.positions.push(axes(apply(&m, [pos[k * 3], pos[k * 3 + 1], pos[k * 3 + 2]])));
            }
            for t in idx.as_chunks::<3>().0 {
                if mesh.triangles.len() >= MAX_READ_TRIANGLES {
                    return Err(too_many(MAX_READ_TRIANGLES));
                }
                let corners =
                    |ch: usize| colors.as_ref().map_or(1.0, |cs| t.iter().filter_map(|&i| cs.get(i as usize * 3 + ch)).sum::<f32>() / 3.0);
                let c = [mat[0] * corners(0), mat[1] * corners(1), mat[2] * corners(2), mat[3]];
                let tint = to_rgba([factor[0] * corners(0), factor[1] * corners(1), factor[2] * corners(2), 1.0]);
                let on = slot.zip(uv.as_ref()).map(|(s, uv)| {
                    let at = |i: u32| [uv.get(i as usize * 2).copied().unwrap_or(0.0), uv.get(i as usize * 2 + 1).copied().unwrap_or(0.0)];
                    (s, [at(t[0]), at(t[1]), at(t[2])])
                });
                painted.push((on, tint, to_rgba(c)));
                mesh.triangles.push([base + t[0], base + t[1], base + t[2]]);
                mesh.colors.push(to_rgba(c));
            }
        }
    }
    if mesh.triangles.is_empty() {
        return Err(bad("it holds no triangles"));
    }
    if !pictures.is_empty() {
        mesh.skin = skin_of(&glb, &pictures, &painted);
        if mesh.skin.is_some() {
            report.textures_drawn = pictures.len();
            report.textures_averaged = 0;
        }
    }
    mesh.settle();
    Ok((mesh, report))
}

/// A triangle as read: its picture (one of the model's) and corners on it, its tint, and its
/// colour without the picture.
type Painted = (Option<(usize, [[f32; 2]; 3])>, [u8; 4], [u8; 4]);

/// The pixels a picture of a model is kept at, at most, a side.
const PICTURE_SIDE: u32 = 256;

/// A model's pictures packed side by side into one skin, and each triangle's corners on it
/// (`painted`: its picture, one of `pictures`, its corners on that, and its tint). A triangle
/// whose corners spread over more than the picture once (bark repeated along a trunk) is drawn in
/// its colour, as one without a picture is. `None` when no picture can be read.
fn skin_of(glb: &Glb, pictures: &[(usize, bool)], painted: &[Painted]) -> Option<Skin> {
    let mut side = PICTURE_SIDE;
    loop {
        let images: Vec<Option<image::RgbaImage>> = pictures
            .iter()
            .map(|&(t, cut)| {
                let mut im = glb.texture_image(t, side)?;
                if !cut {
                    im.pixels_mut().for_each(|p| p.0[3] = 255);
                }
                Some(im)
            })
            .collect();
        if images.iter().all(Option::is_none) {
            return None;
        }
        // Shelves 1024 wide: a white corner first, then each picture, a pixel apart.
        const WIDTH: u32 = 1024;
        let mut places: Vec<Option<(u32, u32, u32, u32)>> = Vec::new();
        let (mut x, mut y, mut shelf) = (6u32, 0u32, 4u32);
        for im in &images {
            let Some(im) = im else {
                places.push(None);
                continue;
            };
            let (w, h) = im.dimensions();
            if x + w > WIDTH {
                x = 0;
                y += shelf + 2;
                shelf = 0;
            }
            places.push(Some((x, y, w, h)));
            x += w + 2;
            shelf = shelf.max(h);
        }
        let height = y + shelf;
        if height > Skin::MAX_SIDE && side > 16 {
            side /= 2;
            continue;
        }
        let mut atlas = image::RgbaImage::from_pixel(WIDTH, height.max(4), image::Rgba([0, 0, 0, 0]));
        for yy in 0..4 {
            for xx in 0..4 {
                atlas.put_pixel(xx, yy, image::Rgba([255; 4]));
            }
        }
        for (im, place) in images.iter().zip(&places) {
            if let (Some(im), Some((x, y, _, _))) = (im, place) {
                image::imageops::replace(&mut atlas, im, i64::from(*x), i64::from(*y));
            }
        }
        let (aw, ah) = (atlas.width() as f32, atlas.height() as f32);
        let q = |v: f32| (v.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
        let white = [q(2.0 / aw), q(2.0 / ah)];
        let mut uvs = Vec::with_capacity(painted.len());
        let mut tints = Vec::with_capacity(painted.len());
        for (on, tint, colour) in painted {
            let placed = on.and_then(|(slot, uv)| {
                let (x, y, w, h) = places.get(slot).copied().flatten()?;
                // Moved by whole pictures to start on the first; more than one across is repeated.
                let (u0, v0) = (
                    uv.iter().map(|c| c[0]).fold(f32::INFINITY, f32::min).floor(),
                    uv.iter().map(|c| c[1]).fold(f32::INFINITY, f32::min).floor(),
                );
                let fits = uv.iter().all(|c| c[0].is_finite() && c[1].is_finite() && c[0] - u0 <= 1.0 && c[1] - v0 <= 1.0);
                fits.then(|| {
                    uv.map(|c| {
                        let (u, v) = (c[0] - u0, c[1] - v0);
                        [q((x as f32 + 0.5 + u * (w as f32 - 1.0)) / aw), q((y as f32 + 0.5 + v * (h as f32 - 1.0)) / ah)]
                    })
                })
            });
            match placed {
                Some(uv) => {
                    uvs.push(uv);
                    tints.push(*tint);
                }
                None => {
                    uvs.push([white; 3]);
                    tints.push(*colour);
                }
            }
        }
        return Some(Skin { width: atlas.width(), height: atlas.height(), rgba: atlas.into_raw().into(), uvs, tints });
    }
}

/// An OBJ model: its faces (fans of their corners), each in its material's diffuse colour (`Kd`
/// in `mtl`), y up as OBJ files mostly are.
pub fn read_obj(text: &str, mtl: Option<&str>) -> Result<(Mesh3d, MeshReport)> {
    let mut kd: std::collections::HashMap<String, [f32; 4]> = std::collections::HashMap::new();
    if let Some(mtl) = mtl {
        let mut name = String::new();
        for line in mtl.lines() {
            let mut w = line.split_whitespace();
            match w.next() {
                Some("newmtl") => name = w.collect::<Vec<_>>().join(" "),
                Some("Kd") => {
                    let v: Vec<f32> = w.filter_map(|x| x.parse().ok()).collect();
                    if v.len() >= 3 {
                        kd.insert(name.clone(), [v[0], v[1], v[2], 1.0]);
                    }
                }
                _ => {}
            }
        }
    }
    let mut mesh = Mesh3d::default();
    let mut report = MeshReport::default();
    let mut colour = [0.8, 0.8, 0.8, 1.0];
    let mut verts: Vec<[f32; 3]> = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let v: Vec<f32> = w.take(3).filter_map(|x| x.parse().ok()).collect();
                if let [x, y, z] = v[..] {
                    if verts.len() >= MAX_READ_TRIANGLES * 3 {
                        return Err(too_many(MAX_READ_TRIANGLES));
                    }
                    verts.push(axes([x, y, z]));
                }
            }
            Some("usemtl") => colour = kd.get(&w.collect::<Vec<_>>().join(" ")).copied().unwrap_or([0.8, 0.8, 0.8, 1.0]),
            Some("f") => {
                let n = verts.len() as i64;
                let idx: Vec<u32> = w
                    .filter_map(|c| c.split('/').next()?.parse::<i64>().ok())
                    .filter_map(|i| {
                        let i = if i < 0 { n + i } else { i - 1 };
                        (0..n).contains(&i).then_some(i as u32)
                    })
                    .collect();
                if idx.len() > 3 {
                    report.polygons_split += 1;
                }
                for k in 1..idx.len().saturating_sub(1) {
                    if mesh.triangles.len() >= MAX_READ_TRIANGLES {
                        return Err(too_many(MAX_READ_TRIANGLES));
                    }
                    mesh.triangles.push([idx[0], idx[k], idx[k + 1]]);
                    mesh.colors.push(to_rgba(colour));
                }
            }
            _ => {}
        }
    }
    mesh.positions = verts;
    if mesh.triangles.is_empty() {
        return Err(DataError::Format("the OBJ file holds no faces".into()));
    }
    mesh.settle();
    Ok((mesh, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A leaf card: a square 2 m tall standing up, its picture half clear (a leaf on the left).
    fn leaf_card() -> Mesh3d {
        let (w, h) = (8u32, 8u32);
        let mut rgba = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                rgba.extend(if x < 4 { [40, 160, 60, 255] } else { [0, 0, 0, 0] });
            }
        }
        let q = |v: f32| (v * 65535.0) as u16;
        Mesh3d {
            positions: vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 2.0], [-1.0, 0.0, 2.0]],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            colors: vec![[40, 160, 60, 255]; 2],
            skin: Some(Skin {
                width: w,
                height: h,
                rgba: rgba.into(),
                uvs: vec![[[q(0.0), q(1.0)], [q(1.0), q(1.0)], [q(1.0), q(0.0)]], [[q(0.0), q(1.0)], [q(1.0), q(0.0)], [q(0.0), q(0.0)]]],
                tints: vec![[255; 4]; 2],
            }),
        }
    }

    #[test]
    fn a_model_of_many_leaf_cards_is_thinned_card_by_card() {
        // 40 000 cards (80 000 triangles), each a copy of the one card moved along.
        let one = leaf_card();
        let mut m = Mesh3d { positions: Vec::new(), triangles: Vec::new(), colors: Vec::new(), skin: one.skin.clone() };
        if let Some(sk) = &mut m.skin {
            sk.uvs.clear();
            sk.tints.clear();
        }
        for k in 0..40_000u32 {
            let mut c = one.clone();
            for p in &mut c.positions {
                p[0] += (k % 200) as f32 * 3.0;
                p[1] += (k / 200) as f32 * 3.0;
            }
            m.append(c);
        }
        m.reduce(MAX_TRIANGLES);
        let sk = m.skin.as_ref().expect("still painted");
        assert!(m.triangles.len() <= MAX_TRIANGLES && m.triangles.len() >= MAX_TRIANGLES - 2, "{}", m.triangles.len());
        assert_eq!((sk.uvs.len(), sk.tints.len(), m.colors.len()), (m.triangles.len(), m.triangles.len(), m.triangles.len()));
        // Whole cards kept: each still four corners, its pictures as they were.
        assert_eq!(m.positions.len(), m.triangles.len() * 2);
        assert!(sk.uvs.chunks(2).all(|p| p == &one.skin.as_ref().unwrap().uvs[..]));
    }

    #[test]
    fn a_models_pictures_are_kept_with_it() {
        let m = leaf_card();
        let back = Mesh3d::unpack(&m.pack()).expect("unpacked");
        assert_eq!(back.skin, m.skin, "its pictures and where its triangles fall on them");
        // A model packed before pictures were kept still reads.
        let plain = Mesh3d { skin: None, ..m.clone() };
        assert_eq!(Mesh3d::unpack(&plain.pack()).map(|x| x.skin), Some(None));
        // Triangles dropped keep their pictures in step.
        let mut cut = m.clone();
        cut.triangles[0] = [0, 1, 9];
        cut.compact();
        assert_eq!(cut.skin.as_ref().map(|s| s.uvs.clone()), m.skin.as_ref().map(|s| vec![s.uvs[1]]));
        let sk = m.skin.as_ref().unwrap();
        assert_eq!(sk.sample(0.1, 0.5)[3], 255);
        assert_eq!(sk.sample(0.9, 0.5)[3], 0, "the card's clear half");
    }

    #[test]
    fn corners_no_triangle_uses_are_dropped_on_the_way_in_and_out() {
        // A triangle 2 m tall, with a stray corner far off and one that is no number.
        let mut m = Mesh3d {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0], [500.0, 500.0, 900.0], [f32::NAN, 0.0, 0.0]],
            triangles: vec![[0, 1, 2], [0, 1, 4]],
            colors: vec![[200, 0, 0, 255], [0, 200, 0, 255]],
            skin: None,
        };
        m.settle();
        assert_eq!((m.positions.len(), m.triangles.len()), (3, 1));
        assert!((m.height() - 2.0).abs() < 1e-6, "the stray corner no longer makes it 900 m tall");
        // A project from before keeps its stray corners: they are dropped as it is read.
        let raw = Mesh3d {
            positions: (0..(MAX_TRIANGLES * 3 + 10)).map(|i| [i as f32, 0.0, f32::from(u8::try_from(i % 2).unwrap_or(0))]).collect(),
            triangles: vec![[0, 1, 2]],
            colors: vec![[1, 2, 3, 255]],
            skin: None,
        };
        let back = Mesh3d::unpack(&raw.pack()).expect("read, compacted");
        assert_eq!((back.positions.len(), back.triangles.len()), (3, 1));
    }

    #[test]
    fn a_model_of_too_many_faces_is_reduced_not_refused() {
        // A grid of 200 × 200 squares: 80 000 triangles, standing up.
        let n = 200u32;
        let mut obj = String::new();
        for y in 0..=n {
            for x in 0..=n {
                obj.push_str(&format!("v {} {} 0\n", f64::from(x) / 20.0, f64::from(y) / 20.0));
            }
        }
        for y in 0..n {
            for x in 0..n {
                let i = y * (n + 1) + x + 1;
                obj.push_str(&format!("f {} {} {}\nf {} {} {}\n", i, i + 1, i + n + 2, i, i + n + 2, i + n + 1));
            }
        }
        let (m, r) = read(obj.as_bytes(), None).expect("reduced");
        assert_eq!(r.reduced_from, 80_000);
        assert!(m.triangles.len() <= MAX_TRIANGLES && m.triangles.len() > 10_000, "{} triangles", m.triangles.len());
        assert_eq!(m.triangles.len(), m.colors.len());
        assert!((m.height() - 10.0).abs() < 0.2, "the shape keeps its size: {}", m.height());
        assert!(Mesh3d::unpack(&m.pack()).is_some());
    }

    #[test]
    fn an_obj_cube_stands_and_packs() {
        let obj = "mtllib c.mtl\nv 0 0 0\nv 1 0 0\nv 1 2 0\nv 0 2 0\nusemtl red\nf 1 2 3 4\n";
        let (m, r) = read_obj(obj, Some("newmtl red\nKd 1 0 0\n")).unwrap();
        assert_eq!(m.triangles.len(), 2);
        assert_eq!(r.polygons_split, 1);
        assert_eq!(m.colors[0], [255, 0, 0, 255]);
        assert!((m.height() - 2.0).abs() < 1e-6, "OBJ's y is up");
        assert_eq!(Mesh3d::unpack(&m.pack()), Some(m));
        assert!(Mesh3d::unpack("not base64!").is_none());
    }

    #[test]
    fn a_house_s_faces_become_a_model_of_roof_and_walls() {
        let (x, y) = (500_000.0, 1_200_000.0);
        let wall = vec![vec![[x, y, 10.0], [x + 10.0, y, 10.0], [x + 10.0, y, 13.0], [x, y, 13.0]]];
        let roof = vec![vec![[x, y, 13.0], [x + 10.0, y, 13.0], [x + 10.0, y + 4.0, 15.0], [x, y + 4.0, 15.0]]];
        let floor = vec![vec![[x, y, 10.0], [x + 10.0, y, 10.0], [x + 10.0, y + 8.0, 10.0], [x, y + 8.0, 10.0]]];
        let m = from_faces([(&wall, false), (&roof, false), (&floor, true)].into_iter()).unwrap().unwrap();
        assert_eq!(m.triangles.len(), 4, "the ground left out");
        assert!((m.height() - 5.0).abs() < 1e-4, "from its lowest point, to the decimetre and better");
        assert!(m.colors.iter().any(|c| c[0] == 168) && m.colors.iter().any(|c| c[0] == 226), "roof and wall");
        assert!(m.positions.iter().all(|p| p[0].abs() <= 5.0 + 1e-4), "centred");
        assert_eq!(ear_clip(&[(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0)]).len(), 4);
    }

    #[test]
    fn a_glb_triangle_is_read() {
        // One triangle, positions only, in a minimal glTF binary.
        let pos: Vec<u8> = [0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let json = r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"nodes":[{"mesh":0,"translation":[0,1,0]}],"scenes":[{"nodes":[0]}],"materials":[]}"#;
        let mut j = json.as_bytes().to_vec();
        while !j.len().is_multiple_of(4) {
            j.push(b' ');
        }
        let mut b = Vec::new();
        b.extend(b"glTF");
        b.extend(2u32.to_le_bytes());
        b.extend(((12 + 8 + j.len() + 8 + pos.len()) as u32).to_le_bytes());
        b.extend((j.len() as u32).to_le_bytes());
        b.extend(0x4E4F_534Au32.to_le_bytes());
        b.extend(&j);
        b.extend((pos.len() as u32).to_le_bytes());
        b.extend(0x004E_4942u32.to_le_bytes());
        b.extend(&pos);
        let (m, _) = read(&b, None).unwrap();
        assert_eq!(m.triangles.len(), 1);
        assert!((m.height() - 3.0).abs() < 1e-6, "glTF's y is up, stood on the ground");
        assert!(read(b"glTF\x01\0\0\0", None).is_err());
    }
}
