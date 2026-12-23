//! Flows between places: Sankey, chord, arc, network and edge bundling, from each feature's
//! source and target (and a value for the flow's size).

use std::collections::HashMap;

use rustgis_map::Rgba;
use tiny_skia::{PathBuilder, Rect};

use super::draw::{Pen, Pt, mix};
use super::{Cell, Frame, PlotKind, PlotNotes, PlotSpec};
use crate::text::Align;

/// The flows: nodes by total flow (the largest `most`), and links between them with their sums.
pub(super) struct Graph {
    pub nodes: Vec<String>,
    /// (from, to, size)
    pub links: Vec<(usize, usize, f64)>,
    /// Each node's group (edge bundling), "" without.
    group: Vec<String>,
}

pub(super) fn graph(spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<Graph, String> {
    let mut sums: HashMap<(String, String), f64> = HashMap::new();
    let mut group: HashMap<String, String> = HashMap::new();
    for i in 0..f.rows {
        let (Some(a), Some(b)) = (f.source.get(i).and_then(Cell::text), f.target.get(i).and_then(Cell::text)) else {
            notes.skipped += 1;
            continue;
        };
        let w = if spec.value.is_some() { f.value.get(i).and_then(Cell::num).unwrap_or(0.0) } else { 1.0 };
        if w.is_nan() || w <= 0.0 {
            notes.skipped += 1;
            continue;
        }
        if let Some(g) = f.group.get(i).and_then(Cell::text) {
            group.entry(a.clone()).or_insert(g);
        }
        *sums.entry((a, b)).or_insert(0.0) += w;
    }
    if sums.is_empty() {
        return Err("no feature has a source, a target and a positive value to chart".into());
    }
    let mut total: HashMap<String, f64> = HashMap::new();
    for ((a, b), w) in &sums {
        *total.entry(a.clone()).or_insert(0.0) += w;
        *total.entry(b.clone()).or_insert(0.0) += w;
    }
    let mut nodes: Vec<(String, f64)> = total.into_iter().collect();
    nodes.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let most = spec.most.clamp(2, 120);
    if nodes.len() > most {
        notes.gathered += nodes.len() - most;
        nodes.truncate(most);
    }
    let names: Vec<String> = nodes.into_iter().map(|n| n.0).collect();
    let at = |n: &str| names.iter().position(|x| x == n);
    let mut links: Vec<(usize, usize, f64)> = sums.into_iter().filter_map(|((a, b), w)| Some((at(&a)?, at(&b)?, w))).collect();
    links.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
    let group = names.iter().map(|n| group.get(n).cloned().unwrap_or_default()).collect();
    Ok(Graph { nodes: names, links, group })
}

pub(super) fn draw(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let g = graph(spec, f, notes)?;
    match spec.kind {
        PlotKind::Sankey => sankey(p, area, &g),
        PlotKind::Chord => chord(p, area, &g),
        PlotKind::Arc => arc(p, area, &g),
        PlotKind::Network => network(p, area, &g),
        _ => bundling(p, area, &g),
    }
    Ok(())
}

fn alpha(c: Rgba, a: u8) -> Rgba {
    c.with_alpha(a)
}

/// A band from the left edge (`a0`..`a1` at `xa`) to the right (`b0`..`b1` at `xb`), its sides
/// S-curves.
fn ribbon(p: &mut Pen, xa: f32, a0: f32, a1: f32, xb: f32, b0: f32, b1: f32, color: Rgba) {
    let mx = (xa + xb) / 2.0;
    let mut pb = PathBuilder::new();
    pb.move_to(xa, a0);
    pb.cubic_to(mx, a0, mx, b0, xb, b0);
    pb.line_to(xb, b1);
    pb.cubic_to(mx, b1, mx, a1, xa, a1);
    pb.close();
    if let Some(path) = pb.finish() {
        p.fill_path(&path, color, None);
    }
}

fn sankey(p: &mut Pen, area: Rect, g: &Graph) {
    let n = g.nodes.len();
    let (mut out, mut inn) = (vec![0.0; n], vec![0.0; n]);
    for (a, b, w) in &g.links {
        out[*a] += w;
        inn[*b] += w;
    }
    let left: Vec<usize> = (0..n).filter(|&i| out[i] > 0.0).collect();
    let right: Vec<usize> = (0..n).filter(|&i| inn[i] > 0.0).collect();
    let total: f64 = g.links.iter().map(|l| l.2).sum();
    let label_w = p.pt(80.0);
    let (xa, xb) = (area.left() + label_w, area.right() - label_w);
    let bar = p.pt(10.0);
    let gap = p.pt(4.0);
    let column = |nodes: &[usize], side: &[f64]| -> Vec<(usize, f32, f32)> {
        let room = area.height() - gap * nodes.len().saturating_sub(1) as f32;
        let mut y = area.top();
        nodes
            .iter()
            .map(|&i| {
                let h = (room as f64 * side[i] / total.max(1e-12)) as f32;
                let r = (i, y, y + h);
                y += h + gap;
                r
            })
            .collect()
    };
    let lc = column(&left, &out);
    let rc = column(&right, &inn);
    let (mut lnext, mut rnext): (HashMap<usize, f32>, HashMap<usize, f32>) =
        (lc.iter().map(|c| (c.0, c.1)).collect(), rc.iter().map(|c| (c.0, c.1)).collect());
    let k = |w: f64, nodes: &[(usize, f32, f32)], side: &[f64]| -> f32 {
        // Each column's height per unit of flow.
        nodes.first().map_or(0.0, |c| (c.2 - c.1) / side[c.0].max(1e-12) as f32) * w as f32
    };
    let mut links = g.links.clone();
    links.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    for (a, b, w) in links {
        let ha = k(w, &lc, &out);
        let hb = k(w, &rc, &inn);
        let (Some(ya), Some(yb)) = (lnext.get(&a).copied(), rnext.get(&b).copied()) else { continue };
        ribbon(p, xa + bar, ya, ya + ha, xb, yb, yb + hb, alpha(p.cat(a), 110));
        lnext.insert(a, ya + ha);
        rnext.insert(b, yb + hb);
    }
    let ink = p.ink();
    for (i, y0, y1) in &lc {
        p.rect_xywh(xa, *y0, bar, y1 - y0, p.cat(*i));
        let t = p.fit(&g.nodes[*i], p.pt(8.0), label_w - p.pt(6.0), false);
        p.text(xa - p.pt(4.0), (y0 + y1) / 2.0, &t, 8.0, ink, Align::Right, false);
    }
    for (i, y0, y1) in &rc {
        p.rect_xywh(xb, *y0, bar, y1 - y0, p.cat(*i));
        let t = p.fit(&g.nodes[*i], p.pt(8.0), label_w - p.pt(6.0), false);
        p.text(xb + bar + p.pt(4.0), (y0 + y1) / 2.0, &t, 8.0, ink, Align::Left, false);
    }
}

/// A point at angle `a` (0 at the top, clockwise) and radius `r` round `c`.
fn polar(c: Pt, r: f32, a: f32) -> Pt {
    (c.0 + r * a.sin(), c.1 - r * a.cos())
}

fn round_labels(p: &mut Pen, c: Pt, r: f32, names: &[(String, f32)]) {
    let dim = p.dim();
    for (name, a) in names {
        let (x, y) = polar(c, r, *a);
        let align = if a.sin() > 0.15 {
            Align::Left
        } else if a.sin() < -0.15 {
            Align::Right
        } else {
            Align::Center
        };
        let t = p.fit(name, p.pt(7.5), p.pt(80.0), false);
        p.text(x, y, &t, 7.5, dim, align, false);
    }
}

fn chord(p: &mut Pen, area: Rect, g: &Graph) {
    let n = g.nodes.len();
    let mut size = vec![0.0; n];
    for (a, b, w) in &g.links {
        size[*a] += w;
        size[*b] += w;
    }
    let total: f64 = size.iter().sum::<f64>().max(1e-12);
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let r = area.width().min(area.height()) / 2.0 - p.pt(34.0);
    let pad = 0.02f32;
    let room = std::f32::consts::TAU - pad * n as f32;
    let mut start = vec![0.0f32; n];
    let mut a = 0.0f32;
    let mut labels = Vec::new();
    for i in 0..n {
        start[i] = a;
        let span = room * (size[i] / total) as f32;
        p.sector(c, r, r + p.pt(8.0), a, a + span, p.cat(i), None);
        labels.push((g.nodes[i].clone(), a + span / 2.0));
        a += span + pad;
    }
    let mut next = start.clone();
    for (s, t, w) in &g.links {
        let span = |w: f64| room * (w / total) as f32;
        let (a0, a1) = (next[*s], next[*s] + span(*w));
        next[*s] = a1;
        let (b0, b1) = (next[*t], next[*t] + span(*w));
        next[*t] = b1;
        let mut pb = PathBuilder::new();
        let pa0 = polar(c, r, a0);
        pb.move_to(pa0.0, pa0.1);
        for k in 1..=8 {
            let q = polar(c, r, a0 + (a1 - a0) * k as f32 / 8.0);
            pb.line_to(q.0, q.1);
        }
        let pb0 = polar(c, r, b0);
        pb.quad_to(c.0, c.1, pb0.0, pb0.1);
        for k in 1..=8 {
            let q = polar(c, r, b0 + (b1 - b0) * k as f32 / 8.0);
            pb.line_to(q.0, q.1);
        }
        pb.quad_to(c.0, c.1, pa0.0, pa0.1);
        pb.close();
        if let Some(path) = pb.finish() {
            p.fill_path(&path, alpha(p.cat(*s), 120), None);
        }
    }
    round_labels(p, c, r + p.pt(14.0), &labels);
}

fn arc(p: &mut Pen, area: Rect, g: &Graph) {
    let n = g.nodes.len();
    let mut deg = vec![0.0; n];
    for (a, b, w) in &g.links {
        deg[*a] += w;
        deg[*b] += w;
    }
    let base = area.bottom() - p.pt(50.0);
    let (m10, m20) = (p.pt(10.0), p.pt(20.0));
    let x = |i: usize| area.left() + m10 + (area.width() - m20) * (i as f32 + 0.5) / n as f32;
    let top_w = g.links.iter().map(|l| l.2).fold(0.0, f64::max).max(1e-12);
    for (a, b, w) in &g.links {
        let (x0, x1) = (x(*a), x(*b));
        let (cx, r) = ((x0 + x1) / 2.0, (x1 - x0).abs() / 2.0);
        let pts: Vec<Pt> = (0..=40)
            .map(|k| {
                let t = std::f32::consts::PI * k as f32 / 40.0;
                (cx - r * t.cos(), base - r.min(base - area.top()) * t.sin())
            })
            .collect();
        p.polyline(&pts, alpha(p.cat(*a), 120), 0.6 + 3.0 * (*w / top_w) as f32);
    }
    let dmax = deg.iter().copied().fold(0.0, f64::max).max(1e-12);
    let dim = p.dim();
    for i in 0..n {
        p.circle((x(i), base), p.pt(2.0) + p.pt(6.0) * (deg[i] / dmax).sqrt() as f32, p.cat(i), None);
        let t = p.fit(&g.nodes[i], p.pt(7.0), p.pt(46.0), false);
        if n <= 40 {
            p.text(x(i), base + p.pt(14.0), &t, 7.0, dim, Align::Center, false);
        }
    }
}

fn network(p: &mut Pen, area: Rect, g: &Graph) {
    let n = g.nodes.len();
    // Fruchterman–Reingold from a circle (so the same data lays out the same).
    let mut pos: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            (a.cos(), a.sin())
        })
        .collect();
    let k = (4.0 / n.max(1) as f64).sqrt();
    let mut temp = 0.2;
    for _ in 0..300 {
        let mut d = vec![(0.0f64, 0.0f64); n];
        for i in 0..n {
            for j in i + 1..n {
                let (dx, dy) = (pos[i].0 - pos[j].0, pos[i].1 - pos[j].1);
                let dist = dx.hypot(dy).max(1e-3);
                let f = k * k / dist;
                d[i].0 += dx / dist * f;
                d[i].1 += dy / dist * f;
                d[j].0 -= dx / dist * f;
                d[j].1 -= dy / dist * f;
            }
        }
        for (a, b, _) in &g.links {
            let (dx, dy) = (pos[*a].0 - pos[*b].0, pos[*a].1 - pos[*b].1);
            let dist = dx.hypot(dy).max(1e-3);
            let f = dist * dist / k;
            d[*a].0 -= dx / dist * f;
            d[*a].1 -= dy / dist * f;
            d[*b].0 += dx / dist * f;
            d[*b].1 += dy / dist * f;
        }
        for i in 0..n {
            let len = d[i].0.hypot(d[i].1).max(1e-9);
            let step = len.min(temp);
            pos[i].0 += d[i].0 / len * step;
            pos[i].1 += d[i].1 / len * step;
            // A little pull to the middle keeps parts that aren't linked in sight.
            pos[i].0 *= 0.995;
            pos[i].1 *= 0.995;
        }
        temp *= 0.985;
    }
    let (lx, hx) = pos.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.0), b.max(q.0)));
    let (ly, hy) = pos.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.1), b.max(q.1)));
    let pad = p.pt(26.0);
    let to = |q: (f64, f64)| -> Pt {
        (
            area.left() + pad + (area.width() - 2.0 * pad) * ((q.0 - lx) / (hx - lx).max(1e-9)) as f32,
            area.top() + pad + (area.height() - 2.0 * pad) * ((q.1 - ly) / (hy - ly).max(1e-9)) as f32,
        )
    };
    let mut deg = vec![0.0; n];
    for (a, b, w) in &g.links {
        deg[*a] += w;
        deg[*b] += w;
    }
    let top_w = g.links.iter().map(|l| l.2).fold(0.0, f64::max).max(1e-12);
    let line = mix(p.dim(), p.ground(), 0.3);
    for (a, b, w) in &g.links {
        p.line(to(pos[*a]), to(pos[*b]), alpha(line, 170), 0.5 + 2.5 * (*w / top_w) as f32);
    }
    let dmax = deg.iter().copied().fold(0.0, f64::max).max(1e-12);
    let (ground, ink) = (p.ground(), p.ink());
    for i in 0..n {
        let r = p.pt(3.0) + p.pt(9.0) * (deg[i] / dmax).sqrt() as f32;
        let at = to(pos[i]);
        p.circle(at, r, p.cat(i), Some((ground, 1.0)));
        if n <= 50 {
            let t = p.fit(&g.nodes[i], p.pt(7.0), p.pt(70.0), false);
            p.text(at.0, at.1 + r + p.pt(6.0), &t, 7.0, ink, Align::Center, false);
        }
    }
}

fn bundling(p: &mut Pen, area: Rect, g: &Graph) {
    let n = g.nodes.len();
    // Round the circle by group, then name.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| g.group[a].cmp(&g.group[b]).then(g.nodes[a].cmp(&g.nodes[b])));
    let groups: Vec<String> = {
        let mut v: Vec<String> = g.group.clone();
        v.sort();
        v.dedup();
        v
    };
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let r = area.width().min(area.height()) / 2.0 - p.pt(40.0);
    let mut angle = vec![0.0f32; n];
    for (k, &i) in order.iter().enumerate() {
        angle[i] = std::f32::consts::TAU * k as f32 / n as f32;
    }
    // Each group's anchor: its members' mean direction, partway in.
    let anchor: Vec<Pt> = groups
        .iter()
        .map(|gname| {
            let m: Vec<usize> = (0..n).filter(|&i| &g.group[i] == gname).collect();
            let (sx, sy) = m.iter().fold((0.0f32, 0.0f32), |(a, b), &i| (a + angle[i].sin(), b - angle[i].cos()));
            let len = sx.hypot(sy).max(1e-6);
            (c.0 + r * 0.45 * sx / len, c.1 + r * 0.45 * sy / len)
        })
        .collect();
    let gi = |i: usize| groups.iter().position(|x| *x == g.group[i]).unwrap_or(0);
    for (a, b, _) in &g.links {
        let (pa, pb) = (polar(c, r, angle[*a]), polar(c, r, angle[*b]));
        let (ka, kb) = (anchor[gi(*a)], anchor[gi(*b)]);
        let mut path = PathBuilder::new();
        path.move_to(pa.0, pa.1);
        if gi(*a) == gi(*b) {
            path.quad_to(ka.0, ka.1, pb.0, pb.1);
        } else {
            path.cubic_to(ka.0, ka.1, kb.0, kb.1, pb.0, pb.1);
        }
        if let Some(path) = path.finish() {
            let st = tiny_skia::Stroke { width: p.pt(0.8), ..Default::default() };
            let col = alpha(p.cat(gi(*a)), 110);
            p.c.stroke_path(&path, &super::draw::paint(col), &st, tiny_skia::Transform::identity(), None);
        }
    }
    let mut labels = Vec::new();
    for i in 0..n {
        p.circle(polar(c, r, angle[i]), p.pt(2.2), p.cat(gi(i)), None);
        if n <= 80 {
            labels.push((g.nodes[i].clone(), angle[i]));
        }
    }
    round_labels(p, c, r + p.pt(8.0), &labels);
}
