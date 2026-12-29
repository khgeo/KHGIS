//! What comes from elsewhere with its pictures on it: triangles too many and too finely painted to
//! be faces, kept as they came. Such a look stands in a design beside its faces; it is moved,
//! turned, copied, painted over, taken apart, and what is plain of it made faces.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use base64::Engine as _;
use rustgis_engine::data::scene3d::{self, Clear, Scene3d, Skin3d};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::model::{Design, Model, Part, Place};
use super::solid::{Solid, V3};
use super::stuff;

/// The most pixels a picture keeps to a side.
const SIDE: u32 = 4096;
/// The most triangles made faces of one thing.
pub(crate) const FACES: usize = 8000;

/// A picture on surfaces, and half of it, and half of that.
pub(crate) struct Picture {
    /// Its file.
    pub file: Vec<u8>,
    levels: Vec<(usize, usize, Vec<[u8; 4]>)>,
    mean: [u8; 3],
}

impl Picture {
    fn read(file: Vec<u8>) -> Option<Picture> {
        let im = image::load_from_memory(&file).ok()?;
        let big = im.width() > SIDE || im.height() > SIDE;
        let im = if big { im.resize(SIDE, SIDE, image::imageops::FilterType::Triangle) } else { im }.to_rgba8();
        let file = if big {
            let mut out = std::io::Cursor::new(Vec::new());
            im.write_to(&mut out, image::ImageFormat::Png).ok()?;
            out.into_inner()
        } else {
            file
        };
        let (mut w, mut h) = (im.width() as usize, im.height() as usize);
        if w == 0 || h == 0 {
            return None;
        }
        let mut px: Vec<[u8; 4]> = im.pixels().map(|p| p.0).collect();
        let mut levels = Vec::new();
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let half = (0..nw * nh)
                .map(|k| {
                    let (x, y) = (k % nw * w / nw, k / nw * h / nh);
                    let of = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| px[(y + j).min(h - 1) * w + (x + i).min(w - 1)]);
                    let a: u32 = of.iter().map(|p| u32::from(p[3])).sum();
                    // (What is clear lends no colour.)
                    let c = |i: usize| (of.iter().map(|p| u32::from(p[i]) * u32::from(p[3])).sum::<u32>() / a.max(1)) as u8;
                    [c(0), c(1), c(2), (a / 4) as u8]
                })
                .collect();
            levels.push((w, h, std::mem::replace(&mut px, half)));
            (w, h) = (nw, nh);
        }
        let mean = [px[0][0], px[0][1], px[0][2]];
        levels.push((w, h, px));
        Some(Picture { file, levels, mean })
    }

    /// Its colour at a place, repeated beyond its sides, where a pixel covers so many of its own.
    pub(crate) fn at(&self, u: f32, v: f32, covers: f32) -> [f32; 4] {
        let k = (covers.max(1.0).log2() + 0.4) as usize;
        let (w, h, px) = &self.levels[k.min(self.levels.len() - 1)];
        let (x, y) = (u.rem_euclid(1.0) * *w as f32, v.rem_euclid(1.0) * *h as f32);
        if covers > 0.8 {
            return px[(y as usize).min(h - 1) * w + (x as usize).min(w - 1)].map(f32::from);
        }
        // Seen from near its pixels run into one another.
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (fx, fy) = (x - i, y - j);
        let of = |i: f32, j: f32| {
            let (i, j) = ((i as i64).rem_euclid(*w as i64) as usize, (j as i64).rem_euclid(*h as i64) as usize);
            px[j * w + i].map(f32::from)
        };
        let (a, b, c, d) = (of(i, j), of(i + 1.0, j), of(i, j + 1.0), of(i + 1.0, j + 1.0));
        [0, 1, 2, 3].map(|k| (a[k] + (b[k] - a[k]) * fx) * (1.0 - fy) + (c[k] + (d[k] - c[k]) * fx) * fy)
    }

    /// How clear it may be and still count, where so many of its pixels are one (thin leaves fade as
    /// they are made small).
    pub(crate) fn least(covers: f32) -> f32 {
        (128.0 - covers.max(1.0).log2() * 26.0).max(36.0)
    }

    pub(crate) fn size(&self) -> [f32; 2] {
        [self.levels[0].0 as f32, self.levels[0].1 as f32]
    }
}

/// The surfaces of one file: what they look like, and their pictures.
pub(crate) struct Set {
    pub skins: Vec<Skin3d>,
    pub pictures: Vec<Picture>,
    id: String,
    text: OnceLock<String>,
}

impl Set {
    fn new(skins: Vec<Skin3d>, files: Vec<Vec<u8>>) -> Set {
        // (A picture that can't be read is a grey one.)
        let grey = || Picture { file: Vec::new(), levels: vec![(1, 1, vec![[190, 190, 190, 255]])], mean: [190; 3] };
        let pictures: Vec<Picture> = files.into_iter().map(|f| Picture::read(f).unwrap_or_else(grey)).collect();
        let mut s = Set { skins, pictures, id: String::new(), text: OnceLock::new() };
        s.id = name_of(&s.bytes());
        s
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    fn bytes(&self) -> Vec<u8> {
        let skins: Vec<Value> = self
            .skins
            .iter()
            .map(|s| {
                let clear = match s.clear {
                    Clear::No => 0,
                    Clear::Holes => 1,
                    Clear::Glass => 2,
                };
                json!([s.name, s.color, s.picture, clear])
            })
            .collect();
        let text = json!(skins).to_string();
        let mut out = (text.len() as u32).to_le_bytes().to_vec();
        out.extend(text.as_bytes());
        for p in &self.pictures {
            out.extend((p.file.len() as u32).to_le_bytes());
            out.extend(&p.file);
        }
        out
    }

    fn read(text: &str) -> Option<Set> {
        let b = unpacked(text)?;
        let mut at = 0;
        let mut next = || {
            let n = u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize;
            let out = b.get(at + 4..(at + 4).checked_add(n)?)?;
            at += 4 + n;
            Some(out)
        };
        let skins: Vec<(String, [f32; 4], Option<usize>, u8)> = serde_json::from_slice(next()?).ok()?;
        let mut files = Vec::new();
        while let Some(f) = next() {
            files.push(f.to_vec());
        }
        let skins = skins
            .into_iter()
            .map(|(name, color, picture, clear)| Skin3d {
                name,
                color: color.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }),
                picture: picture.filter(|p| *p < files.len()),
                clear: [Clear::No, Clear::Holes, Clear::Glass][usize::from(clear).min(2)],
            })
            .collect();
        Some(Set::new(skins, files))
    }

    /// A skin as one plain colour.
    pub(crate) fn color(&self, skin: u16) -> [u8; 3] {
        let Some(s) = self.skins.get(usize::from(skin)) else { return [200; 3] };
        let of = s.picture.and_then(|p| self.pictures.get(p)).map_or([255; 3], |p| p.mean);
        [0, 1, 2].map(|k| (f32::from(of[k]) * s.color[k]) as u8)
    }
}

/// Triangles with their skins, and the pictures those have.
pub(crate) struct Detail {
    pub points: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub tris: Vec<[u32; 3]>,
    pub skins: Vec<u16>,
    pub set: Arc<Set>,
    pub lo: V3,
    pub hi: V3,
    pub id: String,
    text: OnceLock<String>,
}

impl std::fmt::Debug for Detail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Detail({}, {} triangles)", self.id, self.tris.len())
    }
}

impl PartialEq for Detail {
    fn eq(&self, o: &Detail) -> bool {
        self.id == o.id
    }
}

/// A name for what some bytes hold: the same for the same.
fn name_of(b: &[u8]) -> String {
    let (mut p, mut q) = (0xcbf2_9ce4_8422_2325_u64 ^ b.len() as u64, 0x9e37_79b9_7f4a_7c15_u64);
    for c in b.chunks(8) {
        let mut w = [0u8; 8];
        w[..c.len()].copy_from_slice(c);
        let w = u64::from_le_bytes(w);
        p = (p ^ w).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(29);
        q = (q.rotate_left(23) ^ w).wrapping_mul(0xff51_afd7_ed55_8ccd);
        q ^= q >> 32;
    }
    p ^= p >> 31;
    format!("{p:016x}{q:016x}")
}

fn packed(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(scene3d::press(b))
}

fn unpacked(text: &str) -> Option<Vec<u8>> {
    scene3d::unpress(&base64::engine::general_purpose::STANDARD.decode(text).ok()?, 512 << 20)
}

/// Numbers near one another in turn, as bytes that press small.
fn woven(v: impl Iterator<Item = i32>, out: &mut Vec<u8>) {
    let mut last = 0i32;
    let d: Vec<[u8; 4]> = v
        .map(|v| {
            let k = v.wrapping_sub(last);
            last = v;
            (((k << 1) ^ (k >> 31)) as u32).to_le_bytes()
        })
        .collect();
    out.extend((0..4).flat_map(|k| d.iter().map(move |b| b[k])));
}

fn unwoven(b: &[u8], n: usize) -> Vec<i32> {
    let mut last = 0i32;
    (0..n)
        .map(|i| {
            let k = u32::from_le_bytes([b[i], b[n + i], b[2 * n + i], b[3 * n + i]]);
            last = last.wrapping_add((k >> 1) as i32 ^ -((k & 1) as i32));
            last
        })
        .collect()
}

/// Kept to half a millimetre, and to a four-thousandth of a picture.
const POINT: f32 = 2000.0;
const UV: f32 = 4096.0;

impl Detail {
    fn new(points: Vec<[f32; 3]>, uvs: Vec<[f32; 2]>, tris: Vec<[u32; 3]>, skins: Vec<u16>, set: Arc<Set>) -> Detail {
        // As it will be read again, so that it is the same thing then.
        let points: Vec<[f32; 3]> = points.into_iter().map(|p| p.map(|v| (v * POINT).round() / POINT)).collect();
        let uvs: Vec<[f32; 2]> = uvs.into_iter().map(|p| p.map(|v| (v * UV).round() / UV)).collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in tris.iter().flatten().map(|k| points[*k as usize]) {
            for k in 0..3 {
                lo[k] = lo[k].min(f64::from(p[k]));
                hi[k] = hi[k].max(f64::from(p[k]));
            }
        }
        let mut d = Detail { points, uvs, tris, skins, set, lo, hi, id: String::new(), text: OnceLock::new() };
        d.id = name_of(&[d.bytes().as_slice(), d.set.id.as_bytes()].concat());
        d
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend((self.points.len() as u32).to_le_bytes());
        out.extend((self.tris.len() as u32).to_le_bytes());
        for k in 0..3 {
            woven(self.points.iter().map(|p| (p[k] * POINT).round() as i32), &mut out);
        }
        for k in 0..2 {
            woven(self.uvs.iter().map(|p| (p[k] * UV).round() as i32), &mut out);
        }
        woven(self.tris.iter().flatten().map(|v| *v as i32), &mut out);
        woven(self.skins.iter().map(|v| i32::from(*v)), &mut out);
        out
    }

    fn read(text: &str, set: Arc<Set>) -> Option<Detail> {
        let b = unpacked(text)?;
        let n = |k: usize| Some(u32::from_le_bytes(b.get(k * 4..k * 4 + 4)?.try_into().ok()?) as usize);
        let (p, t) = (n(0)?, n(1)?);
        if t == 0 || t > scene3d::MAX_TRIANGLES || p > t * 3 || b.len() != 8 + p * 4 * 5 + t * 4 * 4 {
            return None;
        }
        let mut at = 8;
        let mut next = |n: usize| {
            let v = unwoven(&b[at..], n);
            at += n * 4;
            v
        };
        let (x, y, z) = (next(p), next(p), next(p));
        let (u, v) = (next(p), next(p));
        let (tris, skins) = (next(t * 3), next(t));
        let points = (0..p).map(|k| [x[k], y[k], z[k]].map(|v| v as f32 / POINT)).collect();
        let uvs = (0..p).map(|k| [u[k], v[k]].map(|v| v as f32 / UV)).collect();
        let tris: Vec<[u32; 3]> = tris.as_chunks::<3>().0.iter().map(|t| t.map(|v| v as u32)).collect();
        let skins: Vec<u16> = skins.iter().map(|s| *s as u16).collect();
        let sound = tris.iter().flatten().all(|k| (*k as usize) < p) && skins.iter().all(|s| usize::from(*s) < set.skins.len());
        sound.then(|| Detail::new(points, uvs, tris, skins, set))
    }

    /// Some of its triangles, as a thing of their own.
    fn some(&self, of: &[usize], shift: V3) -> Detail {
        let mut at: HashMap<u32, u32> = HashMap::new();
        let (mut points, mut uvs) = (Vec::new(), Vec::new());
        let tris = of
            .iter()
            .map(|k| {
                self.tris[*k].map(|i| {
                    *at.entry(i).or_insert_with(|| {
                        let p = self.points[i as usize];
                        // (In whole steps, so that like things are the same wherever they stood.)
                        points.push([0, 1, 2].map(|k| {
                            let whole = (f64::from(p[k]) * f64::from(POINT)).round() - (shift[k] * f64::from(POINT)).round();
                            (whole / f64::from(POINT)) as f32
                        }));
                        uvs.push(self.uvs[i as usize]);
                        points.len() as u32 - 1
                    })
                })
            })
            .collect();
        Detail::new(points, uvs, tris, of.iter().map(|k| self.skins[*k]).collect(), self.set.clone())
    }

    /// The separate things in it, each by its triangles: what touches, or stands within a hand of
    /// one another, is one; wide sheets, such as the ground, join nothing.
    fn pieces(&self) -> Vec<Vec<usize>> {
        let mut at: HashMap<[i32; 3], u32> = HashMap::new();
        let mut of: Vec<u32> = Vec::with_capacity(self.points.len());
        for p in &self.points {
            let n = at.len() as u32;
            of.push(*at.entry(p.map(|v| (v * 200.0).round() as i32)).or_insert(n));
        }
        let mut up: Vec<u32> = (0..at.len() as u32).collect();
        for t in &self.tris {
            let [a, b, c] = t.map(|k| of[k as usize]);
            join(&mut up, a, b);
            join(&mut up, b, c);
        }
        let mut own: BTreeMap<u32, usize> = BTreeMap::new();
        let mut all: Vec<(Vec<usize>, [f32; 3], [f32; 3])> = Vec::new();
        for (k, t) in self.tris.iter().enumerate() {
            let r = root(&mut up, of[t[0] as usize]);
            let i = *own.entry(r).or_insert_with(|| {
                all.push((Vec::new(), [f32::INFINITY; 3], [f32::NEG_INFINITY; 3]));
                all.len() - 1
            });
            let (tris, lo, hi) = &mut all[i];
            tris.push(k);
            for p in t.map(|k| self.points[k as usize]) {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let (w, d) = ((self.hi[0] - self.lo[0]) as f32, (self.hi[1] - self.lo[1]) as f32);
        let wide = |lo: &[f32; 3], hi: &[f32; 3]| {
            let (a, b) = (hi[0] - lo[0], hi[1] - lo[1]);
            // (A ring of fence round everything is as good as a sheet.)
            a.max(b) > 12.0 && (a * b > w * d * 0.12 || (hi[2] - lo[2] < 0.35 && a * b > 60.0))
        };
        // Those that stand together, met from west to east.
        let mut order: Vec<usize> = (0..all.len()).filter(|k| !wide(&all[*k].1, &all[*k].2)).collect();
        order.sort_by(|a, b| all[*a].1[0].total_cmp(&all[*b].1[0]));
        let mut up: Vec<u32> = (0..all.len() as u32).collect();
        let mut open: Vec<usize> = Vec::new();
        for k in order {
            let (lo, hi) = (all[k].1, all[k].2);
            open.retain(|o| all[*o].2[0] + 0.08 > lo[0]);
            for o in &open {
                let near = (0..3).all(|i| all[*o].1[i] < hi[i] + 0.08 && all[*o].2[i] + 0.08 > lo[i]);
                if near {
                    join(&mut up, *o as u32, k as u32);
                }
            }
            open.push(k);
        }
        let mut out: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (k, a) in all.into_iter().enumerate() {
            out.entry(root(&mut up, k as u32)).or_default().extend(a.0);
        }
        let mut out: Vec<Vec<usize>> = out.into_values().collect();
        out.iter_mut().for_each(|t| t.sort_unstable());
        out.sort_by_key(|t| std::cmp::Reverse(t.len()));
        out
    }
}

fn root(up: &mut [u32], mut k: u32) -> u32 {
    while up[k as usize] != k {
        up[k as usize] = up[up[k as usize] as usize];
        k = up[k as usize];
    }
    k
}

fn join(up: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(up, a), root(up, b));
    let (a, b) = (a.min(b), a.max(b));
    up[b as usize] = a;
}

/// A detail as it stands in a design, and what its skins are painted over with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Look {
    pub id: String,
    pub place: Place,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub repaint: BTreeMap<u16, u32>,
    /// (Kept beside the models, once however often it stands.)
    #[serde(skip)]
    pub detail: Option<Arc<Detail>>,
}

impl Look {
    fn new(d: Arc<Detail>, place: Place) -> Look {
        Look { id: d.id.clone(), place, repaint: BTreeMap::new(), detail: Some(d) }
    }
}

/// A look as it stands in the model.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    /// Whose it is; none when it is of the part worked on.
    pub part: Option<usize>,
    pub detail: Arc<Detail>,
    pub place: Place,
    pub repaint: BTreeMap<u16, u32>,
}

impl Seen {
    /// The corners of the box it fills, turned as it is.
    pub(crate) fn corners(&self) -> [V3; 8] {
        let (lo, hi) = (self.detail.lo, self.detail.hi);
        std::array::from_fn(|k| self.place.to([0, 1, 2].map(|i| if (k >> i) & 1 == 1 { hi[i] } else { lo[i] })))
    }

    /// It for a map, whose ground can't be dug and stands what is lowest on it: what lies deep under
    /// the ground, such as a block of soil a scene stands on, is left out, and the rest comes up to it.
    pub(crate) fn on_ground(&self) -> Seen {
        if self.corners().iter().all(|p| p[2] > -0.05) {
            return self.clone();
        }
        let d = &self.detail;
        let points: Vec<V3> = d.points.iter().map(|p| self.place.to(p.map(f64::from))).collect();
        let (tris, skins): (Vec<[u32; 3]>, Vec<u16>) =
            d.tris.iter().zip(&d.skins).filter(|(t, _)| t.iter().any(|k| points[*k as usize][2] > -1.5)).map(|(t, s)| (*t, *s)).unzip();
        let up = |p: &V3| [p[0], p[1], if p[2] < 0.0 { p[2] * 1e-3 } else { p[2] }].map(|v| v as f32);
        let points = points.iter().map(up).collect();
        let detail = Arc::new(Detail::new(points, d.uvs.clone(), tris, skins, d.set.clone()));
        Seen { detail, place: Place::shift([0.0; 3]), ..self.clone() }
    }

    /// The highest floor under a place that is no higher than `reach`.
    pub(crate) fn floor(&self, x: f64, y: f64, reach: f64) -> Option<f64> {
        let c = self.corners();
        let side = |k: usize| c.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| [a.min(p[k]), b.max(p[k])]);
        let ([x0, x1], [y0, y1]) = (side(0), side(1));
        if x < x0 || x > x1 || y < y0 || y > y1 {
            return None;
        }
        let p: Vec<V3> = self.detail.points.iter().map(|p| self.place.to(p.map(f64::from))).collect();
        let set = &self.detail.set;
        let on = |(t, s): (&[u32; 3], &u16)| {
            let [a, b, c] = t.map(|k| p[k as usize]);
            if a[0].max(b[0]).max(c[0]) < x || a[0].min(b[0]).min(c[0]) > x {
                return None;
            }
            let (d1, d2) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
            let k = d1[0] * d2[1] - d1[1] * d2[0];
            // (Leaves are no floor, nor is what stands on edge.)
            if k.abs() < 1e-6 || set.skins[usize::from(*s)].clear != Clear::No {
                return None;
            }
            let (px, py) = (x - a[0], y - a[1]);
            let (u, v) = ((px * d2[1] - py * d2[0]) / k, (d1[0] * py - d1[1] * px) / k);
            let z = a[2] + (b[2] - a[2]) * u + (c[2] - a[2]) * v;
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && z <= reach).then_some(z)
        };
        self.detail.tris.iter().zip(&self.detail.skins).filter_map(on).reduce(f64::max)
    }
}

/// A board with a picture on its front: its foot's middle at zero, its front toward y.
pub(crate) fn sign(name: &str, png: Vec<u8>, wide: f64, high: f64, clear: bool) -> Design {
    let (x, z, t) = ((wide / 2.0) as f32, high as f32, if clear { 0.0 } else { 0.06f32 });
    let front = Skin3d { name: "sign".into(), color: [1.0; 4], picture: Some(0), clear: if clear { Clear::Holes } else { Clear::No } };
    let back = Skin3d { name: "board".into(), color: [0.85, 0.86, 0.88, 1.0], picture: None, clear: Clear::No };
    let set = Arc::new(Set::new(vec![front, back], vec![png]));
    // (Seen from its front, its left is at greater x.)
    let mut points = vec![[x, t, 0.0], [-x, t, 0.0], [-x, t, z], [x, t, z]];
    let mut uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let mut tris = vec![[0, 1, 2], [0, 2, 3]];
    if !clear {
        for k in 0..8u32 {
            let near = |b: u32| k >> b & 1 == 1;
            points.push([if near(0) { x } else { -x }, if near(1) { t - 0.002 } else { 0.0 }, if near(2) { z } else { 0.0 }]);
            uvs.push([0.0; 2]);
        }
        for [a, b, c, d] in [[0u32, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]] {
            tris.extend([[a, b, c], [a, c, d]].map(|t| t.map(|k| k + 4)));
        }
    }
    let skins = (0..tris.len()).map(|k| u16::from(k > 1)).collect();
    let d = Arc::new(Detail::new(points, uvs, tris, skins, set));
    Design { name: name.into(), solid: Solid::default(), looks: vec![Look::new(d, Place::shift([0.0; 3]))] }
}

/// A model of a file's things.
pub(crate) fn model(scene: Scene3d, name: &str) -> Model {
    let set = Arc::new(Set::new(scene.skins, scene.pictures));
    let mut m = Model { name: name.into(), ..Model::default() };
    for (k, t) in scene.things.into_iter().enumerate() {
        let place = Place { x: t.place[0], y: t.place[1], z: t.place[2], at: t.place[3] };
        let d = Arc::new(Detail::new(t.points, t.uvs, t.triangles, t.skins, set.clone()));
        let name = if t.name.trim().is_empty() { format!("{} {}", name, k + 1) } else { t.name };
        // The same thing over again is one design.
        let of = match m.designs.iter().find(|(_, q)| q.looks.first().is_some_and(|l| l.id == d.id)) {
            Some((of, _)) => *of,
            None => {
                let of = m.designs.len() as u32;
                m.designs.insert(of, Design { name, solid: Solid::default(), looks: vec![Look::new(d, Place::shift([0.0; 3]))] });
                of
            }
        };
        m.parts.push(Part { of, place });
    }
    m
}

/// Takes things apart into the separate things they are of; the new parts come back.
pub(crate) fn take_apart(m: &mut Model, parts: &std::collections::BTreeSet<usize>) -> std::collections::BTreeSet<usize> {
    const MOST: usize = 1500;
    let mut out = std::collections::BTreeSet::new();
    let mut gone = Vec::new();
    for k in parts {
        let Some(p) = m.parts.get(*k).cloned() else { continue };
        let Some(d) = m.designs.get(&p.of).cloned() else { continue };
        let of: Vec<(Look, Arc<Detail>, Vec<Vec<usize>>)> =
            d.looks.iter().filter_map(|l| Some((l.clone(), l.detail.clone()?, l.detail.as_ref()?.pieces()))).collect();
        let n: usize = of.iter().map(|o| o.2.len()).sum::<usize>() + usize::from(!d.solid.faces.is_empty());
        if n < 2 {
            continue;
        }
        gone.push(*k);
        if !d.solid.faces.is_empty() {
            out.insert(m.stand(&d.name, d.solid.clone(), p.place));
        }
        let mut i = 0;
        for (look, detail, mut pieces) in of {
            // Past so many the least stay together.
            if pieces.len() > MOST {
                let rest = pieces.split_off(MOST - 1).concat();
                pieces.push(rest);
            }
            for t in pieces {
                i += 1;
                let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
                for q in t.iter().flat_map(|k| detail.tris[*k]).map(|k| detail.points[k as usize]) {
                    for k in 0..3 {
                        lo[k] = lo[k].min(q[k]);
                        hi[k] = hi[k].max(q[k]);
                    }
                }
                let mid = [f64::midpoint(lo[0].into(), hi[0].into()), f64::midpoint(lo[1].into(), hi[1].into()), f64::from(lo[2])];
                let mid = mid.map(|v| (v * f64::from(POINT) + 0.25).floor() / f64::from(POINT));
                let mut l = Look::new(Arc::new(detail.some(&t, mid)), Place::shift([0.0; 3]));
                l.repaint.clone_from(&look.repaint);
                let at = p.place.over(&look.place.over(&Place::shift(mid)));
                // Trees of one kind are one design.
                let of = match m.designs.iter().find(|(_, q)| q.solid.faces.is_empty() && q.looks == [l.clone()]) {
                    Some((of, _)) => *of,
                    None => {
                        let of = m.designs.keys().next_back().map_or(0, |k| k + 1);
                        m.designs.insert(of, Design { name: format!("{} {i}", d.name), solid: Solid::default(), looks: vec![l] });
                        of
                    }
                };
                m.parts.push(Part { of, place: at });
                out.insert(m.parts.len() - 1);
            }
        }
    }
    for k in gone.iter().rev() {
        m.parts.remove(*k);
    }
    out.into_iter().map(|k| k - gone.len()).collect()
}

/// Makes faces of what is plain in a design, to be pushed and pulled; what has a picture stays as it
/// is beside them. How many faces came of it, or why none.
pub(crate) fn to_faces(m: &mut Model, part: usize) -> Result<usize, &'static str> {
    let of = m.parts.get(part).map(|p| p.of).and_then(|of| m.designs.get_mut(&of)).ok_or("There is nothing in this file to show.")?;
    let mut looks = Vec::new();
    let mut made = 0;
    let plain = |l: &Look, d: &Detail, k: usize| {
        let s = &d.set.skins[usize::from(d.skins[k])];
        (s.picture.is_none() && s.clear == Clear::No) || l.repaint.contains_key(&d.skins[k])
    };
    let count = |l: &Look| l.detail.as_ref().map_or(0, |d| (0..d.tris.len()).filter(|k| plain(l, d, *k)).count());
    let n: usize = of.looks.iter().map(count).sum();
    if n == 0 {
        return Err("All of it has pictures on it: there is nothing plain to make faces of.");
    }
    if n > FACES {
        return Err("It is too finely made for that: take it apart first, then choose one piece.");
    }
    for l in &of.looks {
        let Some(d) = &l.detail else { continue };
        let (yes, no): (Vec<usize>, Vec<usize>) = (0..d.tris.len()).partition(|k| plain(l, d, *k));
        let points: Vec<V3> = d.points.iter().map(|p| l.place.to(p.map(f64::from))).collect();
        let paint = |k: &usize| l.repaint.get(&d.skins[*k]).copied().unwrap_or_else(|| stuff::of_color(d.set.color(d.skins[*k])));
        let tris: Vec<[u32; 3]> = yes.iter().map(|k| d.tris[*k]).collect();
        let s = Solid::from_triangles(&points, &tris, &yes.iter().map(paint).collect::<Vec<_>>());
        made += s.faces.len();
        of.solid.append(&s);
        if !no.is_empty() {
            let mut rest = Look::new(Arc::new(d.some(&no, [0.0; 3])), l.place);
            rest.repaint.clone_from(&l.repaint);
            looks.push(rest);
        }
    }
    of.looks = looks;
    Ok(made)
}

// ------------------------------------------------------------------------------- in the project

/// What the models' looks are made of, by name, for the project.
pub(crate) fn kept(models: &[Model]) -> Option<(Value, Value)> {
    let (mut details, mut sets) = (serde_json::Map::new(), serde_json::Map::new());
    for d in models.iter().flat_map(|m| m.designs.values()).flat_map(|d| &d.looks).filter_map(|l| l.detail.as_ref()) {
        if !details.contains_key(&d.id) {
            let text = d.text.get_or_init(|| packed(&d.bytes()));
            details.insert(d.id.clone(), json!([d.set.id, text]));
            if !sets.contains_key(&d.set.id) {
                sets.insert(d.set.id.clone(), json!(d.set.text.get_or_init(|| packed(&d.set.bytes()))));
            }
        }
    }
    (!details.is_empty()).then_some((Value::Object(details), Value::Object(sets)))
}

/// Gives looks back what they are made of.
pub(crate) fn follow(models: &mut [Model], v: &Value) {
    // What is still open needn't be read again (a step undone on the map brings all of this back).
    static OPEN: Mutex<BTreeMap<String, Weak<Detail>>> = Mutex::new(BTreeMap::new());
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut sets: HashMap<String, Option<Arc<Set>>> = HashMap::new();
    for l in models.iter_mut().flat_map(|m| m.designs.values_mut()).flat_map(|d| &mut d.looks) {
        if let Some(d) = open.get(&l.id).and_then(Weak::upgrade) {
            l.detail = Some(d);
            continue;
        }
        let of = &v["details"][&l.id];
        let (Some(set), Some(text)) = (of[0].as_str(), of[1].as_str()) else { continue };
        let read = || v["sets"][set].as_str().and_then(Set::read).map(Arc::new);
        let Some(set) = sets.entry(set.to_string()).or_insert_with(read).clone() else { continue };
        if let Some(d) = Detail::read(text, set).map(Arc::new) {
            (l.id, l.detail) = (d.id.clone(), Some(d));
        }
    }
    open.retain(|_, d| d.strong_count() > 0);
    for d in models.iter().flat_map(|m| m.designs.values()).flat_map(|d| &d.looks).filter_map(|l| l.detail.as_ref()) {
        open.insert(d.id.clone(), Arc::downgrade(d));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;

    use super::super::share;
    use super::*;

    /// A file of a wall and two like trees, one thing all together, and a box with a picture.
    pub(crate) fn file() -> Vec<u8> {
        let mut s = super::super::tools::house();
        for f in s.faces.values_mut() {
            f.paint = stuff::of_color([240, 220, 180]);
        }
        let k = *s.faces.keys().next().unwrap();
        s.faces.get_mut(&k).unwrap().paint = stuff::named("Red Brick");
        s.append(&s.placed(&|p| [p[0] + 40.0, p[1], p[2]]));
        share::glb(&s, &[], "Two", share::LINEAR)
    }

    #[test]
    fn a_file_is_kept_taken_apart_and_made_faces() {
        let mut m = model(scene3d::read(&file()).unwrap(), "Two");
        assert_eq!((m.parts.len(), m.designs.len()), (1, 1));
        let d = m.designs[&0].looks[0].detail.clone().unwrap();
        assert!(d.tris.len() > 60 && d.set.pictures.len() == 1);
        // Kept in a project and back.
        let (details, sets) = kept(std::slice::from_ref(&m)).unwrap();
        let v = json!({"details": details, "sets": sets});
        let text = v["details"][&d.id][1].as_str().unwrap();
        let set = Set::read(v["sets"][&d.set.id].as_str().unwrap()).unwrap();
        assert_eq!(set.id, d.set.id);
        let back = Detail::read(text, Arc::new(set)).unwrap();
        assert_eq!((back.id.as_str(), &back.points, &back.tris), (d.id.as_str(), &d.points, &d.tris));
        assert!(Detail::read(&text[..text.len() / 2], d.set.clone()).is_none());
        // Two houses (whose bricks run on from one to the other, so not quite one design).
        let parts = take_apart(&mut m, &BTreeSet::from([0]));
        assert_eq!((parts.len(), m.parts.len()), (2, 2));
        let m2 = m.tidy();
        assert!(((m.parts[0].place.at[0] - m.parts[1].place.at[0]).abs() - 40.0).abs() < 1e-3);
        // Its plain walls as faces; the bricks stay as they are.
        let mut m = m2;
        let n = to_faces(&mut m, 0).unwrap();
        let d = &m.designs[&m.parts[0].of];
        assert!(n > 20 && d.solid.faces.len() == n && d.looks.len() == 1, "{n}");
        assert!(to_faces(&mut m, 0).is_err(), "nothing plain is left");
    }

    #[test]
    fn a_scene_on_a_block_of_soil_comes_down_to_the_maps_ground() {
        let mut s = super::super::build::block([-20.0, -20.0, -7.0], [60.0, 20.0, 0.0], stuff::of_color([90, 60, 30]));
        s.append(&super::super::build::block([0.0, 0.0, 0.0], [10.0, 8.0, 6.0], stuff::of_color([240, 220, 180])));
        let m = model(scene3d::read(&share::glb(&s, &[], "Soil", share::LINEAR)).unwrap(), "Soil");
        let l = m.world(None).looks[0].on_ground();
        let z: Vec<f64> = l.corners().iter().map(|c| c[2]).collect();
        assert!(z.iter().all(|z| *z > -0.01) && z.iter().any(|z| (z - 6.0).abs() < 0.01), "{z:?}");
        assert!(l.detail.tris.len() > 12 && l.detail.tris.len() < m.world(None).looks[0].detail.tris.len());
        assert!(l.on_ground().detail == l.detail, "once is enough");
    }

    #[test]
    fn a_picture_is_sampled_near_and_far() {
        let im = image::RgbaImage::from_fn(8, 8, |x, _| image::Rgba(if x < 4 { [200, 0, 0, 255] } else { [0, 0, 200, 0] }));
        let mut f = std::io::Cursor::new(Vec::new());
        im.write_to(&mut f, image::ImageFormat::Png).unwrap();
        let p = Picture::read(f.into_inner()).unwrap();
        assert_eq!(p.at(0.2, 0.5, 1.0), [200.0, 0.0, 0.0, 255.0]);
        assert_eq!(p.at(1.9, -0.5, 1.0)[3], 0.0);
        assert!(p.at(0.2, 0.5, 100.0)[0] > 195.0, "what is clear lends no colour");
        assert_eq!(p.at(0.25, 0.5, 0.1), [200.0, 0.0, 0.0, 255.0]);
    }
}
