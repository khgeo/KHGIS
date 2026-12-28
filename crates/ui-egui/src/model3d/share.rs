//! What goes out of a model and comes into one: glTF, OBJ and STL files, and a picture.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rustgis_engine::data::mesh3d;
use rustgis_engine::data::scene3d::{self, Clear};
use serde_json::{Value, json};

use super::detail::{Seen, Set};
use super::solid::{Plane, Solid, V3, cross, dot, mul, sub, triangles};
use super::stuff;

/// Triangles of one paint, each corner with its place on the paint's pattern.
struct Batch {
    paint: u32,
    points: Vec<V3>,
    normals: Vec<V3>,
    places: Vec<[f64; 2]>,
}

/// A model's faces as triangles, by paint, each turned outward where it closes something in.
fn batches(s: &Solid) -> Vec<Batch> {
    let out_of = outward(s);
    let mut by: BTreeMap<u32, Batch> = BTreeMap::new();
    for (id, f) in &s.faces {
        let Some(p) = s.plane(*id) else { continue };
        let n = if out_of.get(id).copied().unwrap_or(true) { p.n } else { mul(p.n, -1.0) };
        let frame = Plane::new(mul(p.n, dot(p.at, p.n)), if p.n[2] < 0.0 { mul(p.n, -1.0) } else { p.n });
        let size = stuff::get(f.paint).map_or(1.0, |m| f64::from(m.size));
        let rings: Vec<Vec<V3>> = f.rings.iter().map(|r| s.ring(r)).collect();
        let flat: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|q| p.flat(*q)).collect()).collect();
        let all: Vec<V3> = rings.concat();
        let b = by.entry(f.paint).or_insert_with(|| Batch { paint: f.paint, points: Vec::new(), normals: Vec::new(), places: Vec::new() });
        for t in triangles(&flat) {
            let mut t = t.map(|k| all[k]);
            if dot(cross(sub(t[1], t[0]), sub(t[2], t[0])), n) < 0.0 {
                t.swap(1, 2);
            }
            for q in t {
                b.points.push(q);
                b.normals.push(n);
                b.places.push(frame.flat(q).map(|v| v / size));
            }
        }
    }
    by.into_values().collect()
}

/// For each face, whether its plane's normal looks out of what it closes in.
fn outward(s: &Solid) -> BTreeMap<u32, bool> {
    // Each piece on its own: pieces may stand in one another.
    let mut left: std::collections::BTreeSet<u32> = s.used();
    let mut out = BTreeMap::new();
    while let Some(k) = left.first().copied() {
        let on = s.joined(k);
        left.retain(|q| !on.contains(q));
        let part = Solid {
            points: s.points.clone(),
            faces: s.faces.iter().filter(|(_, f)| on.contains(&f.rings[0][0])).map(|(k, f)| (*k, f.clone())).collect(),
            ..Solid::default()
        };
        for id in part.faces.keys() {
            if let (Some(p), Some(m)) = (part.plane(*id), part.middle(*id)) {
                let step = mul(p.n, 1e-3);
                out.insert(*id, !part.holds(super::solid::add(m, step)) || part.holds(sub(m, step)));
            }
        }
    }
    out
}

/// Looks as triangles, each skin one plain colour.
fn plain(looks: &[Seen]) -> Vec<Batch> {
    let mut by: BTreeMap<u32, Batch> = BTreeMap::new();
    for l in looks {
        let points: Vec<V3> = l.detail.points.iter().map(|p| l.place.to(p.map(f64::from))).collect();
        for (t, skin) in l.detail.tris.iter().zip(&l.detail.skins) {
            let paint = l.repaint.get(skin).copied().unwrap_or_else(|| stuff::of_color(l.detail.set.color(*skin)));
            let q = t.map(|k| points[k as usize]);
            let n = super::solid::unit(cross(sub(q[1], q[0]), sub(q[2], q[0])));
            let b = by.entry(paint).or_insert_with(|| Batch { paint, points: Vec::new(), normals: Vec::new(), places: Vec::new() });
            b.points.extend(q);
            b.normals.extend([n; 3]);
            b.places.extend([[0.0; 2]; 3]);
        }
    }
    by.into_values().collect()
}

/// A material's pattern as a PNG.
fn picture_of(paint: u32) -> Option<Vec<u8>> {
    let (side, px) = stuff::cloth(paint)?.whole();
    let im = image::RgbImage::from_fn(side as u32, side as u32, |x, y| image::Rgb(px[y as usize * side + x as usize]));
    let mut out = std::io::Cursor::new(Vec::new());
    im.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn material_name(paint: u32) -> String {
    stuff::get(paint)
        .map_or_else(|| if paint == 0 { "Plain".into() } else { format!("Colour {:06X}", paint & 0xff_ffff) }, |s| s.name.to_string())
}

/// The power that makes glTF's linear colours; the map takes them as they are seen, a power of 1.
pub(crate) const LINEAR: f32 = 2.2;

/// A binary glTF, its materials' patterns in it. (Its up is y and its north is away, as glTF has.)
pub(crate) fn glb(s: &Solid, looks: &[Seen], name: &str, gamma: f32) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut prims, mut materials, mut images, mut textures) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let turned = |p: V3| [p[0], p[2], -p[1]];
    // Faces and what looks are painted over with; then the looks' own skins, their pictures once.
    let mut all: Vec<(Batch, Option<(&Set, u16)>)> = batches(s).into_iter().map(|b| (b, None)).collect();
    let mut skins: BTreeMap<(&str, u16, Option<u32>), usize> = BTreeMap::new();
    for l in looks {
        let points: Vec<V3> = l.detail.points.iter().map(|p| l.place.to(p.map(f64::from))).collect();
        for (t, skin) in l.detail.tris.iter().zip(&l.detail.skins) {
            let over = l.repaint.get(skin).copied();
            let k = *skins.entry((l.detail.set.id(), *skin, over)).or_insert_with(|| {
                let b = Batch { paint: over.unwrap_or(0), points: Vec::new(), normals: Vec::new(), places: Vec::new() };
                all.push((b, over.is_none().then_some((&*l.detail.set, *skin))));
                all.len() - 1
            });
            let q = t.map(|k| points[k as usize]);
            let n = super::solid::unit(cross(sub(q[1], q[0]), sub(q[2], q[0])));
            let frame = Plane::new([0.0; 3], if n[2] < 0.0 { mul(n, -1.0) } else { n });
            let size = over.and_then(stuff::get).map_or(1.0, |m| f64::from(m.size));
            for (q, i) in q.into_iter().zip(t) {
                let uv = l.detail.uvs[*i as usize];
                let place = if over.is_some() { frame.flat(q).map(|v| v / size) } else { [f64::from(uv[0]), 1.0 - f64::from(uv[1])] };
                all[k].0.points.push(q);
                all[k].0.normals.push(n);
                all[k].0.places.push(place);
            }
        }
    }
    let mut shown: BTreeMap<(&str, usize), usize> = BTreeMap::new();
    for (b, own) in all {
        let count = b.points.len();
        let lists: [(Vec<f32>, &str); 3] = [
            (b.points.iter().flat_map(|p| turned(*p)).map(|v| v as f32).collect(), "VEC3"),
            (b.normals.iter().flat_map(|p| turned(*p)).map(|v| v as f32).collect(), "VEC3"),
            (b.places.iter().flat_map(|q| [q[0] as f32, 1.0 - q[1] as f32]).collect(), "VEC2"),
        ];
        let first = accessors.len();
        for (k, (v, kind)) in lists.iter().enumerate() {
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": v.len() * 4, "target": 34962}));
            let mut a = json!({"bufferView": views.len() - 1, "componentType": 5126, "count": count, "type": kind});
            if k == 0 {
                let end = |f: fn(f32, f32) -> f32, from: f32| {
                    (0..3).map(|c| v.iter().skip(c).step_by(3).copied().fold(from, f)).collect::<Vec<_>>()
                };
                a["min"] = json!(end(f32::min, f32::INFINITY));
                a["max"] = json!(end(f32::max, f32::NEG_INFINITY));
            }
            accessors.push(a);
            bin.extend(v.iter().flat_map(|v| v.to_le_bytes()));
        }
        let solid = stuff::solid(b.paint);
        let mut look = json!({"metallicFactor": 0.0, "roughnessFactor": 0.9});
        if let Some((set, skin)) = own.and_then(|(set, k)| Some((set, set.skins.get(usize::from(k))?))) {
            let c = skin.color;
            look["baseColorFactor"] = json!([c[0].powf(gamma), c[1].powf(gamma), c[2].powf(gamma), c[3]]);
            if let Some((p, im)) = skin.picture.and_then(|p| Some((p, set.pictures.get(p)?))).filter(|p| !p.1.file.is_empty()) {
                let k = *shown.entry((set.id(), p)).or_insert_with(|| {
                    views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": im.file.len()}));
                    bin.extend(&im.file);
                    bin.resize(bin.len().next_multiple_of(4), 0);
                    let kind = if im.file.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
                    images.push(json!({"bufferView": views.len() - 1, "mimeType": kind}));
                    textures.push(json!({"source": images.len() - 1, "sampler": 0}));
                    textures.len() - 1
                });
                look["baseColorTexture"] = json!({"index": k});
            }
            let mut m = json!({"name": skin.name, "pbrMetallicRoughness": look, "doubleSided": true});
            match skin.clear {
                Clear::No => {}
                Clear::Holes => m["alphaMode"] = json!("MASK"),
                Clear::Glass => m["alphaMode"] = json!("BLEND"),
            }
            materials.push(m);
            prims.push(
                json!({"attributes": {"POSITION": first, "NORMAL": first + 1, "TEXCOORD_0": first + 2}, "material": materials.len() - 1}),
            );
            continue;
        }
        if let Some(png) = picture_of(b.paint) {
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": png.len()}));
            bin.extend(&png);
            bin.resize(bin.len().next_multiple_of(4), 0);
            images.push(json!({"bufferView": views.len() - 1, "mimeType": "image/png"}));
            textures.push(json!({"source": images.len() - 1, "sampler": 0}));
            look["baseColorTexture"] = json!({"index": textures.len() - 1});
            look["baseColorFactor"] = json!([1.0, 1.0, 1.0, solid]);
        } else {
            let c = stuff::color(b.paint).map(|v| (f32::from(v) / 255.0).powf(gamma));
            look["baseColorFactor"] = json!([c[0], c[1], c[2], solid]);
        }
        let mut m = json!({"name": material_name(b.paint), "pbrMetallicRoughness": look, "doubleSided": true});
        if solid < 1.0 {
            m["alphaMode"] = json!("BLEND");
        }
        materials.push(m);
        prims.push(
            json!({"attributes": {"POSITION": first, "NORMAL": first + 1, "TEXCOORD_0": first + 2}, "material": materials.len() - 1}),
        );
    }
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "KHGIS"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": name}], "meshes": [{"primitives": prims, "name": name}],
        "materials": materials, "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": bin.len()}],
    });
    if !images.is_empty() {
        doc["images"] = Value::Array(images);
        doc["textures"] = Value::Array(textures);
        doc["samplers"] = json!([{"wrapS": 10497, "wrapT": 10497, "magFilter": 9729, "minFilter": 9987}]);
    }
    let mut text = doc.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((12 + 8 + text.len() + 8 + bin.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

/// An OBJ and its materials, as two texts.
pub(crate) fn obj(s: &Solid, looks: &[Seen], file: &str) -> (String, String) {
    let (mut o, mut m) = (format!("# KHGIS, in metres: x east, y north, z up\nmtllib {file}.mtl\n"), String::from("# KHGIS\n"));
    let mut at = 1;
    for b in batches(s).into_iter().chain(plain(looks)) {
        let name = material_name(b.paint).replace(' ', "_");
        let c = stuff::color(b.paint).map(|v| f32::from(v) / 255.0);
        let _ = writeln!(m, "newmtl {name}\nKd {:.4} {:.4} {:.4}\nd {:.3}\n", c[0], c[1], c[2], stuff::solid(b.paint));
        for p in &b.points {
            let _ = writeln!(o, "v {:.4} {:.4} {:.4}", p[0], p[1], p[2]);
        }
        let _ = writeln!(o, "usemtl {name}");
        for k in (0..b.points.len()).step_by(3) {
            let _ = writeln!(o, "f {} {} {}", at + k, at + k + 1, at + k + 2);
        }
        at += b.points.len();
    }
    (o, m)
}

/// A binary STL.
pub(crate) fn stl(s: &Solid, looks: &[Seen]) -> Vec<u8> {
    let all: Vec<Batch> = batches(s).into_iter().chain(plain(looks)).collect();
    let n: usize = all.iter().map(|b| b.points.len() / 3).sum();
    let mut out = vec![0u8; 80];
    out[..5].copy_from_slice(b"KHGIS");
    out.extend((n as u32).to_le_bytes());
    for b in &all {
        for (t, n) in b.points.as_chunks::<3>().0.iter().zip(b.normals.iter().step_by(3)) {
            for v in [n, &t[0], &t[1], &t[2]].into_iter().flatten() {
                out.extend((*v as f32).to_le_bytes());
            }
            out.extend([0, 0]);
        }
    }
    out
}

/// A `.glb`'s or `.obj`'s things, as they came.
pub(crate) fn scene(bytes: &[u8]) -> Result<scene3d::Scene3d, String> {
    if bytes.starts_with(b"glTF") {
        return scene3d::read(bytes).map_err(|e| e.to_string());
    }
    let (mesh, _) = mesh3d::read(bytes, None).map_err(|e| e.to_string())?;
    let mut skins: Vec<scene3d::Skin3d> = Vec::new();
    let of = |c: &[u8; 4]| {
        let color = c.map(|v| f32::from(v) / 255.0);
        if let Some(k) = skins.iter().position(|s| s.color == color) {
            return k as u16;
        }
        if skins.len() < 4000 {
            skins.push(scene3d::Skin3d { color, ..Default::default() });
        }
        (skins.len() - 1) as u16
    };
    let skins_of: Vec<u16> = mesh.colors.iter().map(of).collect();
    if mesh.triangles.is_empty() {
        return Err(tl!("There is nothing in this file to show.").to_string());
    }
    let n = mesh.positions.len();
    let thing = scene3d::Thing3d {
        name: String::new(),
        points: mesh.positions,
        uvs: vec![[0.0; 2]; n],
        triangles: mesh.triangles,
        skins: skins_of,
        place: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]],
    };
    Ok(scene3d::Scene3d { things: vec![thing], skins, pictures: Vec::new() })
}

/// The most triangles a file brought in may have.
const MOST: usize = 12_000;

/// Reads a `.glb` or `.obj` as faces, its flat parts whole again.
pub(crate) fn read(bytes: &[u8]) -> Result<Solid, String> {
    let (mesh, _) = mesh3d::read(bytes, None).map_err(|e| e.to_string())?;
    if mesh.triangles.len() > MOST {
        return Err(crate::i18n::fmt(
            "This model has {n} triangles; up to {most} can be worked on here.",
            &[("n", &mesh.triangles.len().to_string()), ("most", &MOST.to_string())],
        ));
    }
    let points: Vec<V3> = mesh.positions.iter().map(|p| p.map(f64::from)).collect();
    let paints = mesh.colors.iter().map(|c| stuff::of_color([c[0], c[1], c[2]])).collect::<Vec<_>>();
    let s = Solid::from_triangles(&points, &mesh.triangles, &paints);
    if s.faces.is_empty() { Err(tl!("There is nothing in this file to show.").to_string()) } else { Ok(s) }
}

/// Draws a line over a picture, its edges softened.
pub(crate) fn ink(rgba: &mut [u8], w: usize, h: usize, [a, b]: [[f32; 2]; 2], wide: f32, c: [u8; 4]) {
    let r = wide / 2.0 + 0.5;
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = (dx * dx + dy * dy).max(1e-6);
    let end = |lo: f32, hi: f32, n: usize| ((lo - r).max(0.0) as usize, ((hi + r).max(0.0) as usize + 1).min(n));
    let ((x0, x1), (y0, y1)) = (end(a[0].min(b[0]), a[0].max(b[0]), w), end(a[1].min(b[1]), a[1].max(b[1]), h));
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = ((px * dx + py * dy) / l2).clamp(0.0, 1.0);
            let d = (px - dx * t).hypot(py - dy * t);
            let k = (r - d).clamp(0.0, 1.0) * f32::from(c[3]) / 255.0;
            if k > 0.0 {
                let at = &mut rgba[(y * w + x) * 4..][..4];
                for i in 0..3 {
                    at[i] = (f32::from(at[i]) * (1.0 - k) + f32::from(c[i]) * k) as u8;
                }
                at[3] = at[3].max((k * 255.0) as u8);
            }
        }
    }
}

pub(crate) fn png(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let im = image::RgbaImage::from_raw(w as u32, h as u32, rgba.to_vec()).ok_or("the picture has no size")?;
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(im).to_rgb8().write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_goes_out_and_comes_back() {
        let mut s = super::super::tools::house();
        for f in s.faces.values_mut() {
            f.paint = stuff::named("Red Brick");
        }
        let volume = |s: &Solid| s.volume(&s.faces.keys().copied().collect()).unwrap();
        let v = volume(&s);
        let b = glb(&s, &[], "House", LINEAR);
        let (mesh, report) = mesh3d::read(&b, None).unwrap();
        assert!(report.textures_drawn > 0 && (mesh.height() - 6.4).abs() < 1e-3, "{report:?} {}", mesh.height());
        // Its triangles all look outward: they add up to the same room.
        let p = |k: u32| mesh.positions[k as usize].map(f64::from);
        let sum: f64 = mesh.triangles.iter().map(|t| dot(p(t[0]), cross(p(t[1]), p(t[2]))) / 6.0).sum();
        assert!((sum - v).abs() < 0.05, "{sum} {v}");
        let back = read(&b).unwrap();
        assert!((volume(&back) - v).abs() < 0.05);
        assert!(back.faces.len() <= s.faces.len() + 4, "flat faces are whole again: {} of {}", back.faces.len(), s.faces.len());
        let (o, m) = obj(&s, &[], "house");
        assert!(m.contains("newmtl Red_Brick") && o.contains("usemtl Red_Brick"));
        assert!((volume(&read(o.as_bytes()).unwrap()) - v).abs() < 0.05);
        assert_eq!(stl(&s, &[]).len(), 84 + 50 * mesh.triangles.len());
    }
}
