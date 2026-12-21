//! `layout.tracePicture`: a scanned or photographed symbol on the page traced into drawings.

use rustgis_analysis::{imagetrace, vectorize};
use rustgis_map::layout::{DrawnPath, ElementKind, MAX_PATH_NODES, PathNode, PathStroke};
use serde_json::{Value, json};

use super::*;

/// The longest side a picture is traced at, in cells: a larger one is read smaller.
const MOST_SIDE: u32 = 900;
/// The most lines kept, longest first: each is a drawing of its own.
const MOST_LINES: usize = 120;

/// A picture's cells, read smaller when it is large, and how many it is across and down.
fn cells_of(image: &str) -> Result<(Vec<Option<[u8; 3]>>, usize, usize), String> {
    let px = crate::render::layout::picture_pixels(image).ok_or("the picture can't be read")?;
    let (pw, ph) = (px.width(), px.height());
    let k = (f64::from(pw.max(ph)) / f64::from(MOST_SIDE)).max(1.0);
    let (w, h) = (((f64::from(pw) / k) as usize).max(1), ((f64::from(ph) / k) as usize).max(1));
    let data = px.pixels();
    // The pixels a cell covers, across or down.
    let span = |i: usize, most: u32| {
        let from = (i as f64 * k) as usize;
        from..(((i + 1) as f64 * k) as usize).max(from + 1).min(most as usize)
    };
    let mut cells = Vec::with_capacity(w * h);
    for r in 0..h {
        for c in 0..w {
            // Their mean.
            let (mut sum, mut n) = ([0u32; 4], 0u32);
            for y in span(r, ph) {
                for x in span(c, pw) {
                    if let Some(p) = data.get(y * pw as usize + x) {
                        let p = p.demultiply();
                        sum.iter_mut().zip([p.red(), p.green(), p.blue(), p.alpha()]).for_each(|(s, v)| *s += u32::from(v));
                        n += 1;
                    }
                }
            }
            let mean = sum.map(|s| (s / n.max(1)) as u8);
            cells.push((mean[3] >= 128).then_some([mean[0], mean[1], mean[2]]));
        }
    }
    Ok((cells, w, h))
}

/// Traces a picture. It works on the UI thread: the cells it reads are bounded ([`MOST_SIDE`]),
/// so it takes a moment at most.
pub(in crate::cmd::layout) fn trace_picture(s: &mut Session, p: &Value) -> CmdResult {
    let id = element_id(p)?;
    let lines = match ps(p, "mode") {
        None | Some("shapes") => false,
        Some("lines") => true,
        Some(o) => return Err(format!("unknown mode '{o}': shapes or lines")),
    };
    let count = match p.get("colors").filter(|v| !v.is_null()) {
        None => 2,
        Some(v) => v.as_u64().filter(|n| (1..=8).contains(n)).ok_or("colors is 1 to 8")? as usize,
    };
    let detail = match p.get("detail").filter(|v| !v.is_null()) {
        None => 0.5,
        Some(v) => v.as_f64().filter(|v| (0.0..=1.0).contains(v)).ok_or("detail is 0 to 1")?,
    };
    let keep = p.get("keep").and_then(Value::as_bool).unwrap_or(true);
    let l = active(s, p)?;
    let e = l.element(id).ok_or_else(|| format!("no element {id}"))?;
    let ElementKind::Picture { image, .. } = &e.kind else { return Err(format!("'{}' isn't a picture", e.name)) };
    if !keep {
        unlocked(l, id)?;
    }
    let (cells, w, h) = cells_of(image)?;
    // Where the picture is drawn in its box: whole, in the middle.
    let k = (e.w / w as f64).min(e.h / h as f64);
    let (x0, y0) = (e.x + (e.w - w as f64 * k) / 2.0, e.y + (e.h - h as f64 * k) / 2.0);
    let put = |n: PathNode| {
        let at = |q: [f64; 2]| [x0 + q[0] * k, y0 + q[1] * k];
        let [x, y] = at([n.x, n.y]);
        PathNode { x, y, handle_in: n.handle_in.map(at), handle_out: n.handle_out.map(at) }
    };
    // The background: what is see-through, else the colour most of the picture's edge has. One
    // colour more is looked for, to be it.
    let clear = cells.iter().any(Option::is_none);
    let (colours, at) = imagetrace::quantize(&cells, count + usize::from(!clear));
    let mut edge = vec![0usize; colours.len()];
    if !clear {
        for i in (0..w).flat_map(|c| [c, (h - 1) * w + c]).chain((0..h).flat_map(|r| [r * w, r * w + w - 1])) {
            if let Some(n) = at.get(i).copied().flatten().and_then(|c| edge.get_mut(c)) {
                *n += 1;
            }
        }
    }
    let ground = if clear { None } else { edge.iter().enumerate().max_by_key(|(_, n)| **n).map(|(i, _)| i) };
    // How far the drawing may leave the picture, in cells, and the smallest speck kept.
    let (tolerance, speck) = (2.2 - 1.7 * detail, 60.0 * (1.0 - detail).powi(2) + 3.0);
    let shade = |c: [u8; 3]| Rgba::rgb(c[0], c[1], c[2]);
    let drawing = |(nodes, rings): (Vec<PathNode>, Vec<Vec<PathNode>>), closed: bool, fill: Rgba, stroke: PathStroke| DrawnPath {
        nodes,
        closed,
        fill,
        strokes: vec![stroke],
        fills: Vec::new(),
        rings,
        effects: Default::default(),
    };
    let mut made: Vec<(&str, (f64, f64, f64, f64), DrawnPath)> = Vec::new();
    let mut left_out = 0usize;
    if lines {
        let mut mask: Vec<bool> = at.iter().map(|c| c.is_some() && *c != ground).collect();
        let covered = mask.iter().filter(|m| **m).count();
        let sum = mask.iter().zip(&cells).filter_map(|(on, c)| c.filter(|_| *on)).fold([0u64; 3], |mut s, c| {
            s.iter_mut().zip(c).for_each(|(s, v)| *s += u64::from(v));
            s
        });
        let ink = shade(sum.map(|v| (v / covered.max(1) as u64) as u8));
        vectorize::thin(&mut mask, w, h);
        let mut found = vectorize::trace(&mask, w, h).ok_or("stopped")?;
        found.retain(|l| vectorize::length(l) >= speck);
        found.sort_by(|a, b| vectorize::length(b).total_cmp(&vectorize::length(a)));
        // As wide as the line work is on the whole: its cells over its length.
        let long: f64 = found.iter().map(|l| vectorize::length(l)).sum();
        let width = (covered as f64 / long.max(1.0) * k * rustgis_map::layout::PT_PER_MM).clamp(0.3, 20.0);
        left_out = found.len().saturating_sub(MOST_LINES);
        found.truncate(MOST_LINES);
        for line in found {
            let closed = line.len() > 3 && line.first() == line.last();
            let line = line.get(..line.len() - usize::from(closed)).unwrap_or_default();
            let nodes: Vec<PathNode> = DrawnPath::smooth_outline(line, tolerance, closed).into_iter().map(put).collect();
            if nodes.len() < 2 {
                continue;
            }
            if let Some((rect, fit)) = DrawnPath::from_page(&nodes) {
                let path = drawing((fit, Vec::new()), closed, Rgba::TRANSPARENT, PathStroke::solid(ink, width));
                made.push(("Traced line", rect, path));
            }
        }
    } else {
        for (i, c) in colours.iter().enumerate().filter(|(i, _)| Some(*i) != ground) {
            let mask: Vec<bool> = at.iter().map(|a| *a == Some(i)).collect();
            let mut found = imagetrace::outlines(&mask, w, h);
            found.retain(|l| imagetrace::area(l).abs() >= speck);
            found.sort_by(|a, b| imagetrace::area(b).abs().total_cmp(&imagetrace::area(a).abs()));
            let mut nodes = 0usize;
            let mut rings: Vec<Vec<PathNode>> = Vec::new();
            for l in &found {
                let ring: Vec<PathNode> = DrawnPath::smooth_outline(l, tolerance, true).into_iter().map(put).collect();
                if ring.len() < 3 {
                    continue;
                }
                if nodes + ring.len() > MAX_PATH_NODES {
                    left_out += 1;
                    continue;
                }
                nodes += ring.len();
                rings.push(ring);
            }
            let refs: Vec<&[PathNode]> = rings.iter().map(Vec::as_slice).collect();
            let Some((rect, fit)) = DrawnPath::outlines_from_page(&refs) else { continue };
            let mut fit = fit.into_iter();
            let Some(nodes) = fit.next() else { continue };
            // A hair of its own colour round it closes the gap to the colour beside it.
            let path = drawing((nodes, fit.collect()), true, shade(*c), PathStroke::solid(shade(*c), 0.2));
            made.push(("Traced shape", rect, path));
        }
    }
    if made.is_empty() {
        return Err("nothing to trace was found: the picture is one colour, or its marks are too small (raise detail)".into());
    }
    room(l, made.len())?;
    let group = (made.len() > 1).then(|| l.new_group());
    let mut ids = Vec::with_capacity(made.len());
    for (name, rect, path) in made {
        let new = l.add(name, rect, ElementKind::Path(path));
        if let Some(e) = l.element_mut(new) {
            e.group = group;
        }
        ids.push(new);
    }
    if !keep {
        l.remove(id);
    }
    if left_out > 0 {
        s.notify(
            format!("Trace Picture: {left_out} of the smallest marks were left out: the picture has more than a drawing holds"),
            false,
        );
    }
    Ok(json!({"element": ids.first(), "elements": ids}))
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use rustgis_map::layout::ElementKind;
    use serde_json::json;

    use crate::{Project, Session};

    /// A white picture with a red disc that has a white hole, and a black bar.
    fn picture() -> String {
        let img = image::RgbaImage::from_fn(120, 80, |x, y| {
            let d = (f64::from(x) - 40.0).hypot(f64::from(y) - 40.0);
            if (10.0..28.0).contains(&d) {
                image::Rgba([210, 30, 30, 255])
            } else if (90..96).contains(&x) && (10..70).contains(&y) {
                image::Rgba([10, 10, 10, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        base64::engine::general_purpose::STANDARD.encode(png.into_inner())
    }

    fn page(s: &mut Session) -> rustgis_render::Pixmap {
        crate::render::layout::render(&s.project.layouts[0], &mut s.project.maps, 96.0, &Default::default()).unwrap()
    }

    /// The red at a place on the page (mm): 255 on white paper.
    fn red(p: &rustgis_render::Pixmap, x: f64, y: f64) -> u8 {
        p.pixel((x / 25.4 * 96.0) as u32, (y / 25.4 * 96.0) as u32).unwrap().red()
    }

    #[test]
    fn a_picture_is_traced_by_colour_and_by_line() {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        let r = s.run("layout.addElement", &json!({"kind": "picture", "image": picture(), "x": 10, "y": 10, "w": 60, "h": 40})).unwrap();
        let id = r["element"].clone();
        let r = s.run("layout.tracePicture", &json!({"element": id, "colors": 2})).unwrap();
        assert_eq!(r["elements"].as_array().unwrap().len(), 2, "{r}");
        // The disc where it is in the picture (half a millimetre a pixel), with its hole.
        let l = &s.project.layouts[0];
        let disc = l.elements.iter().find_map(|e| match &e.kind {
            ElementKind::Path(p) if p.fill.r() > 150 => Some((e, p)),
            _ => None,
        });
        let (e, p) = disc.unwrap();
        assert_eq!(p.rings.len(), 1);
        assert!((e.x - 16.0).abs() < 1.5 && (e.w - 28.0).abs() < 2.5, "{} {}", e.x, e.w);
        // Followed as lines, the picture let go.
        let r = s.run("layout.tracePicture", &json!({"element": id, "mode": "lines", "keep": false})).unwrap();
        assert!(!r["elements"].as_array().unwrap().is_empty());
        assert!(s.run("layout.tracePicture", &json!({"element": id})).is_err(), "the picture is gone");
    }

    #[test]
    fn effects_and_brushes_are_set_and_drawn() {
        let mut s = Session::new(Project::default());
        s.run("layout.new", &json!({"name": "L", "template": "blank"})).unwrap();
        let shadow = json!({"x": 10, "y": 0, "blur": 1, "color": "#000000"});
        let r = s
            .run(
                "layout.addPath",
                &json!({"shape": "rectangle", "x": 20, "y": 20, "w": 20, "h": 20, "fill": "#0000FF", "opacity": 0.5, "shadow": shadow}),
            )
            .unwrap();
        let p = page(&mut s);
        let inside = red(&p, 21.2, 30.0);
        assert!((100..=155).contains(&inside), "half see-through: {inside}");
        assert!(red(&p, 41.5, 30.0) < 200, "the shadow at its right");
        assert!(red(&p, 18.0, 30.0) > 250, "none at its left");
        // Taken off, and brush strokes, ink thin at its ends and full in the middle.
        s.run("layout.setPath", &json!({"element": r["element"], "shadow": null, "opacity": 1})).unwrap();
        assert!(red(&page(&mut s), 41.5, 30.0) > 250);
        for (i, brush) in ["nib", "taper", "grow", "dry"].iter().enumerate() {
            let y = 80 + i * 15;
            s.run("layout.addPath", &json!({"nodes": [[20, y], [80, y]], "color": "#000000", "width": 12, "brush": brush})).unwrap();
        }
        let p = page(&mut s);
        assert!(red(&p, 50.0, 96.2) < 60, "full in the middle");
        assert!(red(&p, 20.6, 96.5) > 200, "thin at its end");
        assert!(s.run("layout.addPath", &json!({"nodes": [[1, 1], [2, 2]], "brush": "mop"})).is_err());
        assert!(s.run("layout.setPath", &json!({"element": r["element"], "blend": "burn"})).is_err());
    }
}
