//! `layout.look`: how elements are put on the page, as an image editor's layers are (opacity,
//! blending, effects, adjustments, a mask, a frame's map let out past its edge); and
//! `layout.eraseColor`, its magic eraser.

use rustgis_map::effects::{Blend, DropShadow};
use rustgis_map::layout::{Adjust, ElementKind, Look, LookMask, LookOutline, MaskLayer, MaskMark};
use serde_json::{Value, json};

use super::paths::soft_of;
use super::*;

/// The elements asked for: `elements`, or `element`.
fn asked(p: &Value) -> Result<Vec<u32>, String> {
    let one = |v: &Value| v.as_u64().and_then(|v| u32::try_from(v).ok()).ok_or("an element is its id");
    match (p.get("elements").filter(|v| !v.is_null()), p.get("element").filter(|v| !v.is_null())) {
        (Some(all), _) => Ok(all.as_array().ok_or("elements is a list of ids")?.iter().map(one).collect::<Result<_, _>>()?),
        (None, Some(v)) => Ok(vec![one(v)?]),
        (None, None) => Err("element is required".into()),
    }
}

fn within(v: &Value, what: &str, (lo, hi): (f64, f64)) -> Result<f64, String> {
    v.as_f64().filter(|x| (lo..=hi).contains(x)).ok_or_else(|| format!("{what} is {lo} to {hi}"))
}

/// The adjustments `v` gives over `base`: a preset's name, or numbers.
fn adjust_of(v: &Value, base: Adjust) -> Result<Adjust, String> {
    let preset = |n: &str| {
        Adjust::PRESETS
            .iter()
            .find(|p| p.0.eq_ignore_ascii_case(n.trim()))
            .map(|p| p.2)
            .ok_or_else(|| format!("unknown preset '{n}' ({})", Adjust::PRESETS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")))
    };
    let o = match v {
        Value::Null | Value::Bool(false) => return Ok(Adjust::default()),
        Value::String(n) => return preset(n),
        Value::Object(o) => o,
        _ => return Err("adjust is a preset, {brightness, contrast, saturation, hue, warmth, blur, tint} or false".into()),
    };
    let mut a = match o.get("preset").and_then(Value::as_str) {
        Some(n) => preset(n)?,
        None => base,
    };
    for (k, at, m) in [
        ("brightness", &mut a.brightness, 100.0),
        ("contrast", &mut a.contrast, 100.0),
        ("saturation", &mut a.saturation, 100.0),
        ("hue", &mut a.hue, 180.0),
        ("warmth", &mut a.warmth, 100.0),
    ] {
        if let Some(v) = o.get(k).filter(|v| !v.is_null()) {
            *at = within(v, k, (-m, m))?;
        }
    }
    if let Some(v) = o.get("blur").filter(|v| !v.is_null()) {
        a.blur = within(v, "blur", (0.0, Adjust::MAX_BLUR))?;
    }
    match o.get("tint") {
        None => {}
        Some(Value::Null | Value::Bool(false)) => a.tint = None,
        Some(_) => a.tint = Some(color(v, "tint", a.tint.unwrap_or(Rgba([0xB0, 0x86, 0x50, 0xB4])))?),
    }
    Ok(a)
}

/// A mask's marks from `v`, in millimetres on the page, as shares of the box `bx`.
fn marks_of(v: &Value, bx: (f64, f64, f64, f64)) -> Result<Vec<MaskMark>, String> {
    let list = v.as_array().ok_or("a mask's marks are a list of {points | shape, width?, hide?}")?;
    let share = |x: f64, y: f64| [(x - bx.0) / bx.2.max(1e-6), (y - bx.1) / bx.3.max(1e-6)];
    list.iter()
        .map(|m| {
            let num = |k: &str| m.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
            let width = match m.get("width").filter(|v| !v.is_null()) {
                None => 0.0,
                Some(w) => within(w, "a mark's width", (0.0, 500.0))?,
            };
            let points: Vec<[f64; 2]> = match (m.get("points"), ps(m, "shape")) {
                (Some(pts), _) => pts
                    .as_array()
                    .ok_or("points is a list of [x, y] (mm)")?
                    .iter()
                    .map(|p| match (p.get(0).and_then(Value::as_f64), p.get(1).and_then(Value::as_f64)) {
                        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok(share(x, y)),
                        _ => Err("a mark's point is [x, y] (mm)".to_string()),
                    })
                    .collect::<Result<_, _>>()?,
                (None, Some(shape)) => {
                    let (Some(x), Some(y), Some(w), Some(h)) = (num("x"), num("y"), num("w"), num("h")) else {
                        return Err("a mark's shape needs x, y, w and h (mm)".into());
                    };
                    match shape {
                        "rectangle" => vec![share(x, y), share(x + w, y), share(x + w, y + h), share(x, y + h)],
                        "ellipse" => (0..72)
                            .map(|i| {
                                let a = f64::from(i) * std::f64::consts::TAU / 72.0;
                                share(x + w / 2.0 * (1.0 + a.cos()), y + h / 2.0 * (1.0 + a.sin()))
                            })
                            .collect(),
                        s => return Err(format!("unknown mark shape '{s}' (rectangle or ellipse)")),
                    }
                }
                (None, None) => return Err("a mark needs points or a shape".into()),
            };
            if points.is_empty() || (width == 0.0 && points.len() < 3) {
                return Err("a shape needs three points or more, a stroke (with a width) one or more".into());
            }
            Ok(MaskMark { points, width, hide: b(m, "hide") == Some(true) })
        })
        .collect()
}

/// The mask `v` gives over `base`; `None` for none.
fn mask_of(k: &str, v: &Value, base: Option<LookMask>, bx: (f64, f64, f64, f64)) -> Result<Option<LookMask>, String> {
    if matches!(v, Value::Null | Value::Bool(false)) {
        return Ok(None);
    }
    if !v.is_object() {
        return Err(format!("{k} is {{marks, add, layer, invert, feather}} or false"));
    }
    let mut m = base.unwrap_or_default();
    if let Some(list) = v.get("marks") {
        m.marks = if list.is_null() { Vec::new() } else { marks_of(list, bx)? };
    }
    if let Some(list) = v.get("add").filter(|v| !v.is_null()) {
        m.marks.extend(marks_of(list, bx)?);
    }
    // The last shapes and strokes taken back.
    if let Some(n) = v.get("undo").and_then(Value::as_u64) {
        m.marks.truncate(m.marks.len().saturating_sub(n as usize));
    }
    match v.get("layer") {
        None => {}
        Some(Value::Null | Value::Bool(false)) => m.layer = None,
        Some(l) => {
            let before = m.layer.take();
            let name = l.as_str().or_else(|| ps(l, "name")).map(str::to_string).or_else(|| before.as_ref().map(|b| b.name.clone()));
            let name = name.filter(|n| !n.trim().is_empty()).ok_or("a mask's layer is a layer's name, or {name, frame, grow}")?;
            m.layer = Some(MaskLayer {
                name,
                frame: match l.get("frame") {
                    None => before.as_ref().and_then(|b| b.frame),
                    Some(f) => f.as_u64().and_then(|v| u32::try_from(v).ok()),
                },
                grow: match l.get("grow").filter(|v| !v.is_null()) {
                    None => before.map_or(0.0, |b| b.grow),
                    Some(g) => within(g, "grow", (0.0, LookMask::LAYER_REACH))?,
                },
            });
        }
    }
    if let Some(on) = v.get("invert").filter(|v| !v.is_null()) {
        m.invert = on.as_bool().ok_or("invert is true or false")?;
    }
    if let Some(f) = v.get("feather").filter(|v| !v.is_null()) {
        m.feather = within(f, "feather", (0.0, LookMask::MAX_FEATHER))?;
    }
    if m.marks.len() > LookMask::MAX_MARKS || m.marks.iter().map(|k| k.points.len()).sum::<usize>() > LookMask::MAX_POINTS {
        return Err("the mask holds too many shapes: clear it, or draw it with fewer".into());
    }
    Ok((!m.marks.is_empty() || m.layer.is_some()).then_some(m))
}

/// The look `p` gives over `base`, for an element in box `bx`.
fn look_of(p: &Value, base: Look, bx: (f64, f64, f64, f64)) -> Result<Look, String> {
    let mut l = if b(p, "reset") == Some(true) { Look::default() } else { base };
    if let Some(v) = p.get("opacity").filter(|v| !v.is_null()) {
        l.opacity = within(v, "opacity", (0.0, 1.0))? as f32;
    }
    if let Some(v) = p.get("blend").filter(|v| !v.is_null()) {
        l.blend =
            v.as_str().and_then(Blend::from_code).ok_or_else(|| format!("blend is one of {}", Blend::ALL.map(Blend::code).join(", ")))?;
    }
    if let Some(v) = p.get("shadow") {
        l.shadow = soft_of("shadow", v, l.shadow.unwrap_or_else(DropShadow::standard))?;
    }
    if let Some(v) = p.get("glow") {
        let usual = DropShadow { color: Rgba::rgb(0xFF, 0xD5, 0x4A), offset_x: 0.0, offset_y: 0.0, blur: 10.0 };
        l.glow = soft_of("glow", v, l.glow.unwrap_or(usual))?;
    }
    match p.get("outline") {
        None => {}
        Some(Value::Null | Value::Bool(false)) => l.outline = None,
        Some(v) => {
            let was = l.outline.unwrap_or(LookOutline { color: Rgba::rgb(0xFF, 0xFF, 0xFF), width: 2.0 });
            l.outline = Some(LookOutline {
                color: color(v, "color", was.color)?,
                width: match v.get("width").filter(|v| !v.is_null()) {
                    None => was.width,
                    Some(w) => within(w, "an outline's width", (0.1, Look::MAX_OUTLINE))?,
                },
            });
        }
    }
    if let Some(v) = p.get("adjust") {
        l.adjust = adjust_of(v, l.adjust)?;
    }
    if let Some(v) = p.get("mask") {
        l.mask = mask_of("mask", v, l.mask.take(), bx)?;
    }
    if let Some(v) = p.get("popOut") {
        l.pop_out = mask_of("popOut", v, l.pop_out.take(), bx)?;
    }
    l.clamp();
    Ok(l)
}

pub(in crate::cmd::layout) fn look(s: &mut Session, p: &Value) -> CmdResult {
    let i = index(s, p)?;
    let ids = asked(p)?;
    let layout = s.project.layouts.get(i).ok_or("open a layout first")?;
    let mut made = Vec::new();
    for id in &ids {
        let e = layout.element(*id).ok_or_else(|| format!("no element {id}"))?;
        unlocked(layout, *id)?;
        if p.get("popOut").is_some_and(Value::is_object) {
            match &e.kind {
                ElementKind::MapFrame { pitch, .. } if *pitch != 0.0 => {
                    return Err("a tilted map can't pop out of its frame: set its pitch to 0 first".into());
                }
                ElementKind::MapFrame { .. } => {}
                _ => return Err(format!("only a map frame's map pops out of its frame, and '{}' isn't one", e.name)),
            }
        }
        // Another element's look, copied whole.
        let base = match p.get("from").and_then(Value::as_u64) {
            Some(from) => layout
                .elements
                .iter()
                .find(|x| u64::from(x.id) == from)
                .ok_or_else(|| format!("no element {from}"))?
                .look
                .as_deref()
                .cloned()
                .map(|l| Look { pop_out: None, ..l })
                .unwrap_or_default(),
            None => e.look.as_deref().cloned().unwrap_or_default(),
        };
        made.push(look_of(p, base, (e.x, e.y, e.w, e.h))?);
    }
    let l = s.project.layouts.get_mut(i).ok_or("open a layout first")?;
    let mut out = Vec::new();
    for (id, look) in ids.iter().zip(made) {
        out.push(json!({"element": id, "look": look}));
        if let Some(e) = l.element_mut(*id) {
            e.look = (!look.is_default()).then(|| Box::new(look));
        }
    }
    Ok(if out.len() == 1 { out.remove(0) } else { json!({"elements": out}) })
}

/// The magic eraser: the colour at a point of a picture made clear, next to it or everywhere.
pub(in crate::cmd::layout) fn erase_color(s: &mut Session, p: &Value) -> CmdResult {
    use base64::Engine;
    let i = index(s, p)?;
    let id = asked(p)?.first().copied().ok_or("element is required")?;
    let layout = s.project.layouts.get(i).ok_or("open a layout first")?;
    let e = layout.element(id).ok_or_else(|| format!("no element {id}"))?;
    unlocked(layout, id)?;
    let ElementKind::Picture { image, .. } = &e.kind else { return Err(format!("'{}' isn't a picture", e.name)) };
    let mut pm = rustgis_render::layout::picture_pixels(image).map(|p| p.as_ref().clone()).ok_or("the picture can't be read")?;
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let tolerance = match p.get("tolerance").filter(|v| !v.is_null()) {
        None => 12.0,
        Some(v) => within(v, "tolerance", (0.0, 100.0))?,
    };
    // Where the picture is on the page: fitted in the middle of its box.
    let k = (e.w / w as f64).min(e.h / h as f64);
    let (x0, y0) = (e.x + (e.w - w as f64 * k) / 2.0, e.y + (e.h - h as f64 * k) / 2.0);
    let everywhere = b(p, "everywhere") == Some(true);
    // The places to start from: the point, or the picture's edges for its background.
    let mut open: Vec<usize> = match (f(p, "x"), f(p, "y")) {
        (Some(x), Some(y)) => {
            let (px, py) = (((x - x0) / k).floor(), ((y - y0) / k).floor());
            if !(px >= 0.0 && py >= 0.0 && px < w as f64 && py < h as f64) {
                return Err("that point isn't on the picture".into());
            }
            vec![py as usize * w + px as usize]
        }
        _ => vec![0, w - 1, (h - 1) * w, h * w - 1],
    };
    let px = pm.data_mut().as_chunks_mut::<4>().0;
    let straight = |c: &[u8; 4]| {
        let a = f64::from(c[3]).max(1.0);
        [f64::from(c[0]) * 255.0 / a, f64::from(c[1]) * 255.0 / a, f64::from(c[2]) * 255.0 / a]
    };
    open.retain(|at| px[*at][3] > 0);
    let wanted: Vec<[f64; 3]> = open.iter().map(|at| straight(&px[*at])).collect();
    if wanted.is_empty() {
        return Err("it is clear there already".into());
    }
    // How far each colour is from those wanted, as a share of the way from black to white.
    let off = |c: &[u8; 4]| {
        let c = straight(c);
        let far = |t: &[f64; 3]| c.iter().zip(t).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) / 2.55;
        wanted.iter().map(far).fold(f64::INFINITY, f64::min)
    };
    let mut taken = vec![false; w * h];
    if everywhere {
        for (t, c) in taken.iter_mut().zip(px.iter()) {
            *t = c[3] > 0 && off(c) <= tolerance;
        }
    } else {
        open.iter().for_each(|at| taken[*at] = true);
        while let Some(at) = open.pop() {
            let (x, y) = (at % w, at / w);
            let near = [(x > 0).then(|| at - 1), (x + 1 < w).then(|| at + 1), (y > 0).then(|| at - w), (y + 1 < h).then(|| at + w)];
            for n in near.into_iter().flatten() {
                if !taken[n] && px[n][3] > 0 && off(&px[n]) <= tolerance {
                    taken[n] = true;
                    open.push(n);
                }
            }
        }
    }
    let count = taken.iter().filter(|t| **t).count();
    // What is left right beside it is half that colour: made as clear as it is near to it, so no
    // pale edge stays.
    for at in 0..w * h {
        if taken[at] || px[at][3] == 0 {
            continue;
        }
        let (x, y) = (at % w, at / w);
        let beside = (x > 0 && taken[at - 1]) || (x + 1 < w && taken[at + 1]) || (y > 0 && taken[at - w]) || (y + 1 < h && taken[at + w]);
        let far = off(&px[at]);
        if beside && far < tolerance * 3.0 + 10.0 {
            let share = ((far - tolerance) / (tolerance * 2.0 + 10.0)).clamp(0.0, 1.0);
            px[at] = px[at].map(|v| (f64::from(v) * share).round() as u8);
        }
    }
    for (c, t) in px.iter_mut().zip(&taken) {
        if *t {
            *c = [0; 4];
        }
    }
    let png = pm.encode_png().map_err(|e| e.to_string())?;
    let made = ElementKind::Picture { image: base64::engine::general_purpose::STANDARD.encode(png), source: None };
    if let Some(e) = s.project.layouts.get_mut(i).and_then(|l| l.element_mut(id)) {
        e.kind = made;
    }
    Ok(json!({"element": id, "cleared": count as f64 / (w * h) as f64}))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{Project, Session};

    /// A page with a red square 40 mm wide at (20, 20).
    fn page() -> (Session, u64) {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"template": "blank"})).unwrap();
        let v = s.run("layout.addElement", &json!({"kind": "rectangle", "x": 20, "y": 20, "w": 40, "h": 40, "fill": "#FF0000"})).unwrap();
        (s, v["element"].as_u64().unwrap())
    }

    /// The page's colours at places on it (mm), drawn at 96 dpi.
    fn seen(s: &mut Session, at: &[(f64, f64)]) -> Vec<[u8; 3]> {
        let dir = std::env::temp_dir().join(format!("khgis-look-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.png");
        s.run("layout.export", &json!({"path": path.display().to_string(), "format": "png", "dpi": 96})).unwrap();
        let img = image::open(&path).unwrap().to_rgb8();
        std::fs::remove_dir_all(dir).unwrap();
        let k = f64::from(img.width()) / s.project.layouts[0].width;
        at.iter().map(|(x, y)| img.get_pixel((x * k) as u32, (y * k) as u32).0).collect()
    }

    #[test]
    fn a_look_is_drawn_saved_and_taken_off() {
        let (mut s, id) = page();
        let inside = [(40.0, 40.0)];
        assert_eq!(seen(&mut s, &inside), [[255, 0, 0]]);
        s.run("layout.look", &json!({"element": id, "opacity": 0.5})).unwrap();
        let [c] = seen(&mut s, &inside)[..] else { panic!() };
        assert!(c[0] == 255 && (126..130).contains(&c[1]), "{c:?}");
        s.run("layout.look", &json!({"element": id, "opacity": 1, "adjust": {"hue": 120}})).unwrap();
        let [c] = seen(&mut s, &inside)[..] else { panic!() };
        assert!(c[1] > c[0] && c[1] > c[2], "turned to green: {c:?}");
        // Saved, needed by name, and read back.
        let text = serde_json::to_value(&s.project).unwrap();
        assert!(text["requires"].as_array().unwrap().contains(&json!("layout-look")), "{}", text["requires"]);
        let back: Project = serde_json::from_value(text).unwrap();
        assert_eq!(back.layouts[0].elements[0].look, s.project.layouts[0].elements[0].look);
        s.run("layout.look", &json!({"element": id, "reset": true})).unwrap();
        assert_eq!(seen(&mut s, &inside), [[255, 0, 0]]);
        assert!(s.project.layouts[0].elements[0].look.is_none());
        for bad in [
            json!({"opacity": 2}),
            json!({"blend": "x"}),
            json!({"adjust": "x"}),
            json!({"mask": {"marks": [{"points": [[1, 1]]}]}}),
            json!({"popOut": {"marks": [{"shape": "ellipse", "x": 0, "y": 0, "w": 9, "h": 9}]}}),
        ] {
            let mut p = bad.clone();
            p["element"] = json!(id);
            assert!(s.run("layout.look", &p).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_mask_shows_and_hides_and_effects_go_round_what_is_left() {
        let (mut s, id) = page();
        let half = json!({"shape": "rectangle", "x": 0, "y": 0, "w": 40, "h": 100});
        s.run("layout.look", &json!({"element": id, "mask": {"marks": [half]}, "outline": {"color": "#0000FF", "width": 4}})).unwrap();
        let (red, white, blue) = ([255, 0, 0], [255, 255, 255], [0, 0, 255]);
        // Its left half, then the outline just past the cut, then the page.
        assert_eq!(seen(&mut s, &[(30.0, 40.0), (40.7, 40.0), (50.0, 40.0), (19.4, 40.0)]), [red, blue, white, blue]);
        // A brush hides over it; inverted, the other half shows.
        let dab = json!([{"points": [[30, 40]], "width": 8, "hide": true}]);
        s.run("layout.look", &json!({"element": id, "outline": false, "mask": {"add": dab}})).unwrap();
        assert_eq!(seen(&mut s, &[(30.0, 40.0), (24.0, 24.0)]), [white, red]);
        s.run("layout.look", &json!({"element": id, "mask": {"undo": 1, "invert": true}})).unwrap();
        assert_eq!(seen(&mut s, &[(30.0, 40.0), (50.0, 40.0)]), [white, red]);
        // Another element takes the look.
        let v = s.run("layout.addElement", &json!({"kind": "ellipse", "x": 100, "y": 20, "w": 40, "h": 40, "fill": "#00FF00"})).unwrap();
        s.run("layout.look", &json!({"element": v["element"], "from": id})).unwrap();
        let [cut, kept] = seen(&mut s, &[(110.0, 40.0), (130.0, 40.0)])[..] else { panic!() };
        assert_eq!((cut, kept), (white, [0, 255, 0]));
    }

    #[test]
    fn the_magic_eraser_clears_a_pictures_background() {
        use base64::Engine;
        let mut img = image::RgbaImage::from_pixel(40, 40, image::Rgba([250, 250, 250, 255]));
        for y in 10..30 {
            for x in 10..30 {
                img.put_pixel(x, y, image::Rgba([200, 20, 20, 255]));
            }
        }
        // A pale hole inside: not next to the background.
        for y in 18..22 {
            for x in 18..22 {
                img.put_pixel(x, y, image::Rgba([250, 250, 250, 255]));
            }
        }
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"template": "blank"})).unwrap();
        s.run("layout.page", &json!({"color": "#0000FF"})).unwrap();
        let v = s.run("layout.addElement", &json!({"kind": "picture", "image": data, "x": 20, "y": 20, "w": 40, "h": 40})).unwrap();
        let id = v["element"].clone();
        let out = s.run("layout.eraseColor", &json!({"element": id})).unwrap();
        assert!((out["cleared"].as_f64().unwrap() - 0.75).abs() < 0.01, "{out}");
        let at = [(24.0, 24.0), (33.0, 33.0), (40.0, 40.0)];
        assert_eq!(seen(&mut s, &at), [[0, 0, 255], [200, 20, 20], [250, 250, 250]]);
        s.run("layout.eraseColor", &json!({"element": id, "x": 40, "y": 40})).unwrap();
        assert_eq!(seen(&mut s, &at)[2], [0, 0, 255]);
        assert!(s.run("layout.eraseColor", &json!({"element": id, "x": 24, "y": 24})).is_err(), "clear already");
    }
}
