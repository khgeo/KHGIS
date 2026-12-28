//! A 3D file as the things in it: each with its name, its place and its surfaces, their pictures
//! kept, for a model worked on part by part. ([`crate::mesh3d`] reads one as a single mesh.)

use std::collections::HashMap;

use serde_json::Value as Json;

use crate::mesh3d::{Glb, IDENTITY, Mat4, apply, axes, floats, local, mul, open_glb};
use crate::{DataError, Result};

/// The most triangles, things and pictures of a scene.
pub const MAX_TRIANGLES: usize = 600_000;
const MAX_THINGS: usize = 3000;
const MAX_PICTURES: usize = 400;
/// The most bytes of a file.
pub const MAX_FILE: u64 = 96 << 20;

/// How a surface's picture is seen through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clear {
    #[default]
    No,
    /// Holes where its picture is clear.
    Holes,
    Glass,
}

/// What a surface looks like: a colour (red, green, blue and how solid, as seen, 0 to 1), times
/// its picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin3d {
    pub name: String,
    pub color: [f32; 4],
    pub picture: Option<usize>,
    pub clear: Clear,
}

/// One thing: corners in its own metres (z up), each with its place on a picture (down from its
/// top), and where it stands: its three directions and its zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing3d {
    pub name: String,
    pub points: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    /// Each triangle's skin.
    pub skins: Vec<u16>,
    pub place: [[f64; 3]; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene3d {
    pub things: Vec<Thing3d>,
    pub skins: Vec<Skin3d>,
    /// PNG or JPEG files.
    pub pictures: Vec<Vec<u8>>,
}

fn bad(m: &str) -> DataError {
    DataError::Format(format!("not a readable .glb: {m}"))
}

/// A colour of light as a screen shows it.
fn seen(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

/// A binary glTF's scene. A thing is what the scene holds at its top, or below that when it holds
/// only one.
pub fn read(bytes: &[u8]) -> Result<Scene3d> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(DataError::Format(format!("the model file is larger than {} MB", MAX_FILE >> 20)));
    }
    let glb = open_glb(bytes)?;
    let mut out = Scene3d::default();
    let mut pictures: HashMap<usize, Option<usize>> = HashMap::new();
    for m in glb.arr("materials").iter().take(u16::MAX as usize / 2) {
        let pbr = m.get("pbrMetallicRoughness");
        let f = floats(pbr.and_then(|p| p.get("baseColorFactor")));
        let c = if f.len() == 4 { [seen(f[0]), seen(f[1]), seen(f[2]), f[3].clamp(0.0, 1.0)] } else { [1.0; 4] };
        let texture = pbr.and_then(|p| p.get("baseColorTexture")).and_then(|t| t.get("index")).and_then(Json::as_u64);
        let source = texture.and_then(|t| glb.arr("textures").get(t as usize)?.get("source")?.as_u64()).map(|s| s as usize);
        let picture = source.and_then(|s| *pictures.entry(s).or_insert_with(|| picture(&glb, s, &mut out.pictures)));
        let clear = match m.get("alphaMode").and_then(Json::as_str) {
            Some("MASK") => Clear::Holes,
            // (A picture blended is most often a leaf or a railing.)
            Some("BLEND") if picture.is_some() && c[3] > 0.98 => Clear::Holes,
            Some("BLEND") => Clear::Glass,
            _ => Clear::No,
        };
        let name = m.get("name").and_then(Json::as_str).unwrap_or_default().chars().take(80).collect();
        out.skins.push(Skin3d { name, color: c, picture, clear });
    }
    let plain = out.skins.len();
    out.skins.push(Skin3d { name: String::new(), color: [0.8, 0.8, 0.8, 1.0], ..Skin3d::default() });
    let nodes = |v: Option<&Json>| -> Vec<usize> {
        v.and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_u64).map(|v| v as usize).collect()).unwrap_or_default()
    };
    let scene = glb.json.get("scene").and_then(Json::as_u64).unwrap_or(0) as usize;
    let mut tops: Vec<(usize, Mat4)> = match glb.arr("scenes").get(scene) {
        Some(s) => nodes(s.get("nodes")),
        None => (0..glb.arr("nodes").len()).collect(),
    }
    .into_iter()
    .map(|n| (n, IDENTITY))
    .collect();
    // A lone wrapper is opened.
    for _ in 0..12 {
        let [(only, at)] = tops[..] else { break };
        let Some(n) = glb.arr("nodes").get(only) else { break };
        let below = nodes(n.get("children"));
        if below.is_empty() || n.get("mesh").is_some() {
            break;
        }
        let m = mul(&at, &local(n));
        tops = below.into_iter().map(|c| (c, m)).collect();
    }
    if tops.len() > MAX_THINGS {
        return Err(DataError::Format(format!("the model has more than {MAX_THINGS} separate things")));
    }
    let mut left = MAX_TRIANGLES;
    for (top, at) in tops {
        let Some(n) = glb.arr("nodes").get(top) else { continue };
        let m = mul(&at, &local(n));
        let mut t = Thing3d {
            name: n.get("name").and_then(Json::as_str).unwrap_or_default().chars().take(80).collect(),
            place: stands(&m),
            ..Thing3d::default()
        };
        gather(&glb, top, plain as u16, &mut out.skins, &mut t, &mut left)?;
        if !t.triangles.is_empty() {
            out.things.push(t);
        }
    }
    if out.things.is_empty() { Err(bad("it holds no surfaces")) } else { Ok(out) }
}

/// A node's place, in metres east, north and up.
fn stands(m: &Mat4) -> [[f64; 3]; 4] {
    let zero = axes(apply(m, [0.0; 3])).map(f64::from);
    let way = |d: [f32; 3]| {
        let p = axes(apply(m, d)).map(f64::from);
        [0, 1, 2].map(|k| p[k] - zero[k])
    };
    // (East, north and up as glTF has them.)
    [way([1.0, 0.0, 0.0]), way([0.0, 0.0, -1.0]), way([0.0, 1.0, 0.0]), zero]
}

fn picture(glb: &Glb<'_>, source: usize, into: &mut Vec<Vec<u8>>) -> Option<usize> {
    let img = glb.arr("images").get(source)?;
    let bv = glb.arr("bufferViews").get(img.get("bufferView")?.as_u64()? as usize)?;
    let o = bv.get("byteOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
    let l = bv.get("byteLength")?.as_u64()? as usize;
    let bytes = glb.bin.get(o..o.checked_add(l)?)?;
    if into.len() >= MAX_PICTURES {
        return None;
    }
    into.push(bytes.to_vec());
    Some(into.len() - 1)
}

/// All that hangs under a node, in the node's own space.
fn gather(glb: &Glb<'_>, top: usize, plain: u16, skins: &mut Vec<Skin3d>, t: &mut Thing3d, left: &mut usize) -> Result<()> {
    let mut stack = vec![(top, IDENTITY, 0usize)];
    let mut visits = 0;
    let mut met: HashMap<([u32; 3], [u32; 2]), u32> = HashMap::new();
    while let Some((k, m, depth)) = stack.pop() {
        visits += 1;
        if depth > 32 || visits > 100_000 {
            continue;
        }
        let Some(node) = glb.arr("nodes").get(k) else { continue };
        for c in node.get("children").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_u64) {
            if let Some(n) = glb.arr("nodes").get(c as usize) {
                stack.push((c as usize, mul(&m, &local(n)), depth + 1));
            }
        }
        let Some(mesh) = node.get("mesh").and_then(Json::as_u64).and_then(|i| glb.arr("meshes").get(i as usize)) else { continue };
        for prim in mesh.get("primitives").and_then(Json::as_array).map_or(&[][..], Vec::as_slice) {
            if prim.get("mode").and_then(Json::as_u64).unwrap_or(4) != 4 {
                continue;
            }
            let of =
                |k: &str, wide: usize| prim.get("attributes")?.get(k).and_then(Json::as_u64).and_then(|i| glb.accessor(i as usize, wide));
            let Some(pos) = of("POSITION", 3) else { continue };
            let uv = of("TEXCOORD_0", 2);
            let mut skin = prim.get("material").and_then(Json::as_u64).filter(|m| *m < u64::from(plain)).map_or(plain, |m| m as u16);
            // Corners' own colours, as their mean.
            if let Some(c) = of("COLOR_0", 3).filter(|c| c.len() >= 3) {
                let n = (c.len() / 3) as f32;
                let mean = [0, 1, 2].map(|k| c.iter().skip(k).step_by(3).sum::<f32>() / n);
                if mean.iter().any(|v| (v - 1.0).abs() > 0.02) && skins.len() < u16::MAX as usize {
                    let mut s = skins[skin as usize].clone();
                    for (v, m) in s.color.iter_mut().zip(mean) {
                        *v *= seen(m);
                    }
                    match skins.iter().position(|q| *q == s) {
                        Some(k) => skin = k as u16,
                        None => {
                            skins.push(s);
                            skin = (skins.len() - 1) as u16;
                        }
                    }
                }
            }
            let n = pos.len() / 3;
            let at: Vec<u32> = (0..n)
                .map(|i| {
                    let p = axes(apply(&m, [pos[i * 3], pos[i * 3 + 1], pos[i * 3 + 2]]));
                    let u =
                        uv.as_ref().map_or([0.0; 2], |u| [u.get(i * 2).copied().unwrap_or(0.0), u.get(i * 2 + 1).copied().unwrap_or(0.0)]);
                    if !p.iter().chain(&u).all(|v| v.is_finite() && v.abs() < 1e7) {
                        return u32::MAX;
                    }
                    *met.entry((p.map(f32::to_bits), u.map(f32::to_bits))).or_insert_with(|| {
                        t.points.push(p);
                        t.uvs.push(u);
                        t.points.len() as u32 - 1
                    })
                })
                .collect();
            let index = match prim.get("indices").and_then(Json::as_u64) {
                Some(i) => glb.indices(i as usize).ok_or_else(|| bad("an index accessor can't be read"))?,
                None => (0..n as u32).collect(),
            };
            for c in index.as_chunks::<3>().0 {
                let c = c.map(|i| at.get(i as usize).copied().unwrap_or(u32::MAX));
                if c.contains(&u32::MAX) || c[0] == c[1] || c[1] == c[2] || c[0] == c[2] {
                    continue;
                }
                *left = left.checked_sub(1).ok_or_else(|| {
                    DataError::Format(format!("the model has more than {MAX_TRIANGLES} triangles; reduce its faces first"))
                })?;
                t.triangles.push(c);
                t.skins.push(skin);
            }
        }
    }
    Ok(())
}

/// Bytes pressed small, and back (`None` where they aren't, or would be more than `most`).
pub fn press(bytes: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(bytes, 6)
}

pub fn unpress(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, most).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of two things: one turned a quarter and moved, one with a picture on it.
    fn file() -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0] {
            bin.extend(v.to_le_bytes());
        }
        let half = 5.0f64.recip();
        let json = serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [
                {"name": "all", "children": [1, 2]},
                {"name": "house", "translation": [10, 0, -5], "rotation": [0, (0.5f64).sqrt(), 0, (0.5f64).sqrt()], "children": [3]},
                {"name": "tree", "mesh": 1},
                {"mesh": 0},
            ],
            "meshes": [
                {"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]},
                {"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "material": 1}]},
            ],
            "materials": [
                {"name": "wall", "pbrMetallicRoughness": {"baseColorFactor": [half, half, half, 1]}},
                {"name": "leaf", "alphaMode": "MASK", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}},
            ],
            "textures": [{"source": 0}], "images": [{"bufferView": 2, "mimeType": "image/png"}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 24},
                {"buffer": 0, "byteOffset": 0, "byteLength": 8},
            ],
            "buffers": [{"byteLength": bin.len()}],
        });
        let mut text = json.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut out = b"glTF".to_vec();
        out.extend(2u32.to_le_bytes());
        out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(text);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
        out
    }

    #[test]
    fn a_scene_is_read_as_its_things() {
        let s = read(&file()).unwrap();
        assert_eq!(s.things.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["house", "tree"]);
        assert_eq!((s.pictures.len(), s.pictures[0].len()), (1, 8));
        assert_eq!((s.skins[1].picture, s.skins[1].clear), (Some(0), Clear::Holes));
        assert!((s.skins[0].color[0] - 0.2f32.powf(1.0 / 2.2)).abs() < 1e-3, "as a screen shows it");
        let house = &s.things[0];
        assert_eq!((house.points.len(), house.triangles.len(), house.points[2]), (3, 1, [0.0, 0.0, 1.0]));
        // Ten east, five north, its east turned to the north.
        let [x, _, up, at] = house.place;
        assert!((at[0] - 10.0).abs() < 1e-5 && (at[1] - 5.0).abs() < 1e-5, "{at:?}");
        assert!((x[1] - 1.0).abs() < 1e-5 && (up[2] - 1.0).abs() < 1e-5, "{x:?}");
        assert_eq!(s.things[1].uvs[1], [1.0, 0.0]);
    }

    #[test]
    fn hostile_files_are_errors() {
        let f = file();
        for n in [0, 4, 11, 13, 40, f.len() - 30] {
            assert!(read(&f[..n]).is_err(), "{n}");
        }
        assert_eq!(unpress(&press(b"KHGIS"), 5).as_deref(), Some(&b"KHGIS"[..]));
        assert!(unpress(&press(&[0; 1000]), 10).is_none() && unpress(b"nonsense", 100).is_none());
    }
}
