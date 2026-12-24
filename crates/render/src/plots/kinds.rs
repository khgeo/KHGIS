//! The charts of distribution, correlation, ranking, part of a whole and evolution.

use rustgis_map::Rgba;
use tiny_skia::Rect;

use super::draw::{Axis, Pen, Pt, Scale, mix};
use super::stats::{self, Stat};
use super::{Cell, Frame, PlotKind, PlotNotes, PlotSpec};
use crate::text::Align;

pub(super) fn draw(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    use PlotKind::*;
    match spec.kind {
        Histogram => histogram(p, area, spec, f, notes),
        Density => density(p, area, spec, f, notes),
        Boxplot | Violin | Beeswarm => boxes(p, area, spec, f, notes),
        Ridgeline => ridgeline(p, area, spec, f, notes),
        Scatter | Bubble | ConnectedScatter => scatter(p, area, spec, f, notes),
        Density2d => hexbin(p, area, spec, f, notes),
        Heatmap => heatmap(p, area, spec, f, notes),
        Correlogram => correlogram(p, area, f, notes),
        Bar | Lollipop => bars(p, area, spec, f, notes),
        CircularBar => circular_bars(p, area, spec, f, notes),
        Radar => radar(p, area, spec, f, notes),
        Parallel => parallel(p, area, f, notes),
        Wordcloud => wordcloud(p, area, spec, f, notes),
        Table => table(p, area, spec, f),
        GroupedBar | StackedBar => grouped_bars(p, area, spec, f, notes),
        Pie | Doughnut => pie(p, area, spec, f, notes),
        Treemap => treemap(p, area, spec, f, notes),
        Waffle => waffle(p, area, spec, f, notes),
        Dendrogram => dendrogram(p, area, spec, f, notes),
        CirclePacking => packing(p, area, spec, f, notes),
        Line | Area | StackedArea | Stream => evolution(p, area, spec, f, notes),
        Sankey | Chord | Arc | Network | EdgeBundling | Flowchart => super::flow::draw(p, area, spec, f, notes),
        k if k.is_3d() => super::solid::draw(p, area, spec, f, notes),
        _ => super::more::draw(p, area, spec, f, notes),
    }
}

/// The numbers of `cells` in each group (one unnamed group without), the rows without a number
/// counted as skipped; the groups past eight gathered as "Other".
pub(super) fn grouped(f: &Frame, cells: &[Cell], notes: &mut PlotNotes) -> Vec<(String, Vec<f64>)> {
    let mut out: Vec<(String, Vec<f64>)> = Vec::new();
    if f.group.is_empty() {
        let v: Vec<f64> = cells.iter().filter_map(Cell::num).collect();
        notes.skipped += cells.len() - v.len();
        out.push((String::new(), v));
        return out;
    }
    let cats = stats::categories(&f.group);
    let mut sized: Vec<(String, Vec<f64>)> =
        cats.iter().map(|(n, rows)| (n.clone(), rows.iter().filter_map(|&r| cells.get(r).and_then(Cell::num)).collect())).collect();
    let read: usize = sized.iter().map(|g| g.1.len()).sum();
    notes.skipped += cells.len().saturating_sub(read);
    sized.retain(|g| !g.1.is_empty());
    sized.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    const MOST_GROUPS: usize = 12;
    if sized.len() > MOST_GROUPS {
        notes.gathered += sized.len() - (MOST_GROUPS - 1);
        let rest: Vec<f64> = sized.drain(MOST_GROUPS - 1..).flat_map(|g| g.1).collect();
        sized.push(("Other".into(), rest));
    }
    sized
}

pub(super) fn legend(p: &mut Pen, area: Rect, names: &[String]) -> Rect {
    // (`Water Body (54.6)` is Water Body.)
    let of = |n: &String| {
        let n = n.trim().to_lowercase();
        let short = n.rsplit_once(" (").map_or(n.as_str(), |s| s.0);
        p.known.iter().find(|k| k.0 == n || k.0 == short).map(|k| k.1)
    };
    let known: Vec<Rgba> = names.iter().filter_map(of).collect();
    if names.len() > 1 && known.len() == names.len() {
        p.colors = known;
    }
    let items: Vec<(String, Rgba)> = names.iter().enumerate().map(|(i, n)| (n.clone(), p.cat(i))).collect();
    p.legend_top(area, &items)
}

pub(super) fn alpha(c: Rgba, a: u8) -> Rgba {
    c.with_alpha(a)
}

/// Black or white, whichever is read best over `c`.
pub(super) fn over(c: Rgba) -> Rgba {
    let light = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if light > 150.0 { Rgba::rgb(0x1A, 0x1A, 0x1A) } else { Rgba::rgb(0xFF, 0xFF, 0xFF) }
}

pub(super) fn none_left(what: &str) -> String {
    format!("no feature has {what} to chart")
}

// Distribution.

fn histogram(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = grouped(f, &f.x, notes);
    let all: Vec<f64> = groups.iter().flat_map(|g| g.1.iter().copied()).collect();
    let (lo, hi) = stats::range(all.iter().copied()).ok_or_else(|| none_left("a number"))?;
    let bins = if spec.bins >= 2 { spec.bins.min(super::MAX_BINS) } else { ((all.len() as f64).log2().ceil() as usize + 1).clamp(5, 60) };
    let w = (hi - lo) / bins as f64;
    let counts: Vec<Vec<usize>> = groups
        .iter()
        .map(|(_, v)| {
            let mut c = vec![0; bins];
            for x in v {
                c[(((x - lo) / w) as usize).min(bins - 1)] += 1;
            }
            c
        })
        .collect();
    let top = counts.iter().flatten().copied().max().unwrap_or(1) as f64;
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let area = if groups.len() > 1 { legend(p, area, &names) } else { area };
    let (_, xs, ys) = p.axes(area, Axis::Num(lo, hi), Axis::Num(0.0, top * 1.05), spec.x.as_deref().unwrap_or(""), "count");
    let edge = p.ground();
    for (g, c) in counts.iter().enumerate() {
        let col = if groups.len() > 1 { alpha(p.cat(g), 150) } else { p.main() };
        for (i, n) in c.iter().enumerate() {
            if *n == 0 {
                continue;
            }
            let (x0, x1) = (xs.at(lo + w * i as f64), xs.at(lo + w * (i + 1) as f64));
            let (y0, y1) = (ys.at(0.0), ys.at(*n as f64));
            p.rect_xywh(x0, y1, x1 - x0, y0 - y1, col);
            p.line((x0, y1), (x0, y0), edge, 0.6);
        }
    }
    notes.words.push(format!("{bins} bins of equal width ({})", stats::figures(w)));
    Ok(())
}

fn density(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = grouped(f, &f.x, notes);
    let (lo, hi) = stats::range(groups.iter().flat_map(|g| g.1.iter().copied())).ok_or_else(|| none_left("a number"))?;
    let pad = (hi - lo) * 0.08;
    let curves: Vec<Vec<(f64, f64)>> = groups.iter().map(|(_, v)| stats::density(v, lo - pad, hi + pad, 160)).collect();
    let top = curves.iter().flatten().map(|c| c.1).fold(0.0, f64::max);
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let area = if groups.len() > 1 { legend(p, area, &names) } else { area };
    let (_, xs, ys) = p.axes(area, Axis::Num(lo - pad, hi + pad), Axis::Num(0.0, top * 1.08), spec.x.as_deref().unwrap_or(""), "density");
    for (g, c) in curves.iter().enumerate() {
        let col = p.cat(g);
        let mut pts: Vec<Pt> = c.iter().map(|(x, d)| (xs.at(*x), ys.at(*d))).collect();
        let line = pts.clone();
        pts.push((xs.at(hi + pad), ys.at(0.0)));
        pts.push((xs.at(lo - pad), ys.at(0.0)));
        p.polygon(&pts, alpha(col, 90), None);
        p.polyline(&line, col, 1.4);
    }
    notes.words.push("Gaussian kernel density, Silverman's bandwidth".into());
    Ok(())
}

/// Boxplots, violins and beeswarms: a group per column.
fn boxes(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mut groups = grouped(f, &f.y, notes);
    groups.retain(|g| !g.1.is_empty());
    if groups.is_empty() {
        return Err(none_left("a number"));
    }
    let (lo, hi) = stats::range(groups.iter().flat_map(|g| g.1.iter().copied())).ok_or_else(|| none_left("a number"))?;
    let pad = (hi - lo) * 0.05;
    let names: Vec<String> = groups
        .iter()
        .map(|g| match (g.0.is_empty(), spec.paper) {
            (true, true) => String::new(),
            (true, false) => spec.y.clone().unwrap_or_default(),
            // How many each is of.
            (false, true) => format!("{} ({})", g.0, stats::grouped(g.1.len())),
            (false, false) => g.0.clone(),
        })
        .collect();
    notes.words.push(
        match spec.kind {
            PlotKind::Violin => "violins: Gaussian kernel density; lines: the quartiles; circles: the medians",
            PlotKind::Beeswarm => "each dot is one value",
            _ => "boxes: the median and quartiles; whiskers: up to 1.5 times the interquartile range; circles: values beyond them",
        }
        .into(),
    );
    if spec.paper && groups.len() > 1 {
        notes.words.push("the number of values in brackets".into());
    }
    let (plot, xs, ys) = p.axes(
        area,
        Axis::Cats(names),
        Axis::Num(lo - pad, hi + pad),
        spec.group.as_deref().unwrap_or(""),
        spec.y.as_deref().unwrap_or(""),
    );
    let each = plot.width() / groups.len() as f32;
    let ink = p.ink();
    for (i, (_, v)) in groups.iter_mut().enumerate() {
        let cx = xs.at(i as f64);
        let col = p.cat(i);
        let half = each * 0.32;
        match spec.kind {
            PlotKind::Violin => {
                let curve = stats::density(v, lo - pad, hi + pad, 90);
                let top = curve.iter().map(|c| c.1).fold(0.0, f64::max).max(1e-12);
                let mut pts: Vec<Pt> = curve.iter().map(|(y, d)| (cx + half * (*d / top) as f32, ys.at(*y))).collect();
                pts.extend(curve.iter().rev().map(|(y, d)| (cx - half * (*d / top) as f32, ys.at(*y))));
                p.polygon(&pts, alpha(col, 170), Some((mix(col, ink, 0.4), 0.8)));
                if let Some(([_, q1, q2, q3, _], _)) = stats::five(v) {
                    p.line((cx, ys.at(q1)), (cx, ys.at(q3)), ink, 2.5);
                    p.circle((cx, ys.at(q2)), p.pt(2.5), p.ground(), Some((ink, 0.8)));
                }
            }
            PlotKind::Beeswarm => {
                let r = p.pt(if v.len() > 400 { 1.6 } else { 2.6 });
                for (x, y) in swarm(v, &ys, cx, r, half * 1.4) {
                    p.circle((x, y), r, alpha(col, 210), None);
                }
            }
            _ => {
                let Some(([wl, q1, q2, q3, wh], out)) = stats::five(v) else { continue };
                p.line((cx, ys.at(wl)), (cx, ys.at(q1)), ink, 0.9);
                p.line((cx, ys.at(q3)), (cx, ys.at(wh)), ink, 0.9);
                p.line((cx - half * 0.4, ys.at(wl)), (cx + half * 0.4, ys.at(wl)), ink, 0.9);
                p.line((cx - half * 0.4, ys.at(wh)), (cx + half * 0.4, ys.at(wh)), ink, 0.9);
                p.rect_xywh(cx - half, ys.at(q3), 2.0 * half, ys.at(q1) - ys.at(q3), alpha(col, 200));
                p.polygon(
                    &[(cx - half, ys.at(q3)), (cx + half, ys.at(q3)), (cx + half, ys.at(q1)), (cx - half, ys.at(q1))],
                    Rgba::new(0, 0, 0, 0),
                    Some((ink, 0.9)),
                );
                p.line((cx - half, ys.at(q2)), (cx + half, ys.at(q2)), ink, 1.8);
                for o in out.iter().take(500) {
                    p.circle((cx, ys.at(*o)), p.pt(1.8), Rgba::new(0, 0, 0, 0), Some((ink, 0.7)));
                }
            }
        }
    }
    Ok(())
}

/// A beeswarm's dots: each at its value, pushed sideways off the dots before it.
fn swarm(v: &mut [f64], ys: &Scale, cx: f32, r: f32, reach: f32) -> Vec<Pt> {
    let mut s: Vec<f64> = v.iter().copied().take(4000).collect();
    stats::sort(&mut s);
    let mut placed: Vec<Pt> = Vec::with_capacity(s.len());
    let d = 2.0 * r * 1.05;
    for y in s {
        let py = ys.at(y);
        let mut x = cx;
        'tries: for k in 0..400 {
            let off = (k as f32 + 1.0) / 2.0;
            let tx = cx + if k % 2 == 0 { off.floor() * d * 0.5 } else { -off.floor() * d * 0.5 };
            if (tx - cx).abs() > reach {
                x = cx + (k as f32 * 0.37).sin() * reach;
                break;
            }
            // Only the dots just placed (they're in order by value) can be close above.
            for q in placed.iter().rev().take(400) {
                if (py - q.1).abs() >= d {
                    break;
                }
                if (tx - q.0).hypot(py - q.1) < d {
                    continue 'tries;
                }
            }
            x = tx;
            break;
        }
        placed.push((x, py));
    }
    placed
}

fn ridgeline(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = grouped(f, &f.x, notes);
    let (lo, hi) = stats::range(groups.iter().flat_map(|g| g.1.iter().copied())).ok_or_else(|| none_left("a number"))?;
    let pad = (hi - lo) * 0.08;
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    // The back one rises over its band, where a title would be.
    let over = if spec.paper { area.height() * 0.3 / groups.len().max(1) as f32 } else { 0.0 };
    let area = Rect::from_ltrb(area.left(), area.top() + over, area.right(), area.bottom()).unwrap_or(area);
    let (plot, xs, ys) = p.axes(area, Axis::Num(lo - pad, hi + pad), Axis::Cats(names), spec.x.as_deref().unwrap_or(""), "");
    let band = plot.height() / groups.len().max(1) as f32;
    let ground = p.ground();
    let curves: Vec<Vec<(f64, f64)>> = groups.iter().map(|(_, v)| stats::density(v, lo - pad, hi + pad, 140)).collect();
    let top = curves.iter().flatten().map(|c| c.1).fold(0.0, f64::max).max(1e-12);
    // From the back (top) to the front, each ridge overlapping the one behind.
    for (i, c) in curves.iter().enumerate().rev() {
        let base = ys.at(i as f64) + band * 0.45;
        let col = p.cat(i);
        // Each ridge up to 1.3 bands: overlapping the one behind, the back one clear of the title.
        let mut pts: Vec<Pt> = c.iter().map(|(x, d)| (xs.at(*x), base - band * 1.3 * (*d / top) as f32)).collect();
        let line = pts.clone();
        pts.push((xs.at(hi + pad), base));
        pts.push((xs.at(lo - pad), base));
        p.polygon(&pts, alpha(col, 215), None);
        p.polyline(&line, ground, 1.0);
    }
    Ok(())
}

// Correlation.

fn scatter(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let n = f.rows;
    let rows: Vec<usize> =
        (0..n).filter(|&i| f.x.get(i).and_then(Cell::num).is_some() && f.y.get(i).and_then(Cell::num).is_some()).collect();
    notes.skipped += n - rows.len();
    if rows.is_empty() {
        return Err(none_left("both numbers"));
    }
    let xv = |i: usize| f.x[i].num().unwrap_or(0.0);
    let yv = |i: usize| f.y[i].num().unwrap_or(0.0);
    let (xl, xh) = stats::range(rows.iter().map(|&i| xv(i))).unwrap_or((0.0, 1.0));
    let (yl, yh) = stats::range(rows.iter().map(|&i| yv(i))).unwrap_or((0.0, 1.0));
    let cats = stats::categories(&f.group);
    let cat_of = |i: usize| -> usize { f.group.get(i).and_then(Cell::text).and_then(|t| cats.iter().position(|c| c.0 == t)).unwrap_or(0) };
    let names: Vec<String> = cats.iter().take(12).map(|c| c.0.clone()).collect();
    let area = if names.len() > 1 { legend(p, area, &names) } else { area };
    let x_axis = if f.x_dates { Axis::Dates(xl, xh) } else { Axis::Num(xl, xh) };
    let (plot, xs, ys) = p.axes(area, x_axis, Axis::Num(yl, yh), spec.x.as_deref().unwrap_or(""), spec.y.as_deref().unwrap_or(""));
    let ink = p.ink();
    let sizes: Option<(f64, f64)> = (spec.kind == PlotKind::Bubble)
        .then(|| stats::range(rows.iter().filter_map(|&i| f.size.get(i).and_then(Cell::num)).map(f64::abs)).unwrap_or((0.0, 1.0)));
    let mut order = rows.clone();
    if sizes.is_some() {
        // The biggest first, so the small stay in sight.
        order.sort_by(|&a, &b| {
            f.size.get(b).and_then(Cell::num).unwrap_or(0.0).abs().total_cmp(&f.size.get(a).and_then(Cell::num).unwrap_or(0.0).abs())
        });
    }
    if spec.kind == PlotKind::ConnectedScatter {
        let pts: Vec<Pt> = rows.iter().map(|&i| (xs.at(xv(i)), ys.at(yv(i)))).collect();
        p.polyline(&pts, mix(p.main(), ink, 0.25), 1.2);
    }
    let base_r = p.pt(if rows.len() > 2000 {
        1.4
    } else if rows.len() > 300 {
        2.2
    } else {
        3.2
    });
    for &i in &order {
        let col = p.cat(cat_of(i));
        let r = match sizes {
            Some((_, hi)) => {
                let s = f.size.get(i).and_then(Cell::num).unwrap_or(0.0).abs();
                p.pt(2.0) + p.pt(16.0) * (s / hi.max(1e-12)).sqrt() as f32
            }
            None => base_r,
        };
        let a = if sizes.is_some() {
            150
        } else if rows.len() > 2000 {
            140
        } else {
            210
        };
        p.circle((xs.at(xv(i)), ys.at(yv(i))), r, alpha(col, a), sizes.map(|_| (p.ground(), 0.6)));
    }
    // The trend through them all.
    if spec.kind == PlotKind::Scatter {
        let pairs: Vec<(f64, f64)> = rows.iter().map(|&i| (xv(i), yv(i))).collect();
        if let Some((m, b)) = stats::trend(&pairs) {
            p.line((xs.at(xl), ys.at(m * xl + b)), (xs.at(xh), ys.at(m * xh + b)), alpha(ink, 170), 1.1);
        }
        if let Some(f) = stats::fit(&pairs).filter(|_| !f.x_dates) {
            let sign = if f.at_0 < 0.0 { "−" } else { "+" };
            let line = format!("y = {}x {sign} {}", stats::figures(f.slope), stats::figures(f.at_0.abs()));
            let good = format!("R² = {:.2}, {}", f.r2, stats::p_text(f.p));
            if spec.paper {
                let (x, y) = (plot.left() + p.pt(6.0), plot.top() + p.pt(6.0));
                // Clear of the dots: on white.
                let w = p.width(&line, 8.0, false).max(p.width(&good, 8.0, false));
                p.rect_xywh(x - p.pt(2.0), y - p.pt(5.0), w + p.pt(4.0), p.pt(21.0), alpha(p.ground(), 215));
                p.text(x, y, &line, 8.0, ink, Align::Left, false);
                p.text(x, y + p.pt(10.5), &good, 8.0, ink, Align::Left, false);
            }
            notes.words.push(format!("line: least-squares fit, {line} ({good}, n = {})", stats::grouped(f.n)));
        }
    }
    if !f.label.is_empty() && rows.len() <= 80 {
        let dim = p.dim();
        for &i in &rows {
            if let Some(t) = f.label.get(i).and_then(Cell::text) {
                p.text(xs.at(xv(i)) + p.pt(4.0), ys.at(yv(i)) - p.pt(5.0), &t, 7.5, dim, Align::Left, false);
            }
        }
    }
    Ok(())
}

fn hexbin(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let pairs: Vec<(f64, f64)> = f.x.iter().zip(&f.y).filter_map(|(a, b)| Some((a.num()?, b.num()?))).collect();
    notes.skipped += f.rows - pairs.len();
    if pairs.is_empty() {
        return Err(none_left("both numbers"));
    }
    let (xl, xh) = stats::range(pairs.iter().map(|p| p.0)).unwrap_or((0.0, 1.0));
    let (yl, yh) = stats::range(pairs.iter().map(|p| p.1)).unwrap_or((0.0, 1.0));
    // Room for the scale of colours, drawn once the counts are known.
    let whole = area;
    let area = Rect::from_ltrb(area.left(), area.top(), area.right() - p.pt(50.0), area.bottom()).unwrap_or(area);
    let (plot, xs, ys) =
        p.axes(area, Axis::Num(xl, xh), Axis::Num(yl, yh), spec.x.as_deref().unwrap_or(""), spec.y.as_deref().unwrap_or(""));
    // Hexagons in pixels, pointy-topped, about 30 across.
    let r = (plot.width() / 30.0).max(p.pt(4.0));
    let (dx, dy) = (r * 3f32.sqrt(), r * 1.5);
    let mut counts: std::collections::HashMap<(i32, i32), usize> = std::collections::HashMap::new();
    for (x, y) in &pairs {
        let (px, py) = (xs.at(*x) - plot.left(), ys.at(*y) - plot.top());
        let row = (py / dy).round() as i32;
        let shift = if row.rem_euclid(2) == 1 { dx / 2.0 } else { 0.0 };
        let col = ((px - shift) / dx).round() as i32;
        *counts.entry((col, row)).or_insert(0) += 1;
    }
    let top = counts.values().copied().max().unwrap_or(1) as f64;
    // (The colours go by the logarithm, the scale's numbers by the count.)
    p.colour_bar(whole, 0.0, top, "count", &|p, t| p.seq((t * top).ln_1p() / top.ln_1p()));
    for ((col, row), n) in counts {
        let shift = if row.rem_euclid(2) == 1 { dx / 2.0 } else { 0.0 };
        let c = (plot.left() + col as f32 * dx + shift, plot.top() + row as f32 * dy);
        let pts: Vec<Pt> = (0..6)
            .map(|k| {
                let a = std::f32::consts::PI / 3.0 * k as f32 + std::f32::consts::PI / 6.0;
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect();
        let t = (n as f64).ln_1p() / top.ln_1p();
        p.polygon(&pts, p.seq(t), Some((p.ground(), 0.3)));
    }
    Ok(())
}

fn heatmap(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let most = spec.most.clamp(2, 40);
    let top_of = |cells: &[Cell], gathered: &mut usize| -> Vec<String> {
        let cats = stats::categories(cells);
        let mut m = stats::measured(&cats, &[], Stat::Count, usize::MAX, &mut 0);
        if m.len() > most {
            *gathered += m.len() - most;
            m.truncate(most);
        }
        let mut names: Vec<String> = m.into_iter().map(|c| c.0).collect();
        names.sort();
        names
    };
    let xc = top_of(&f.x, &mut notes.gathered);
    let yc = top_of(&f.y, &mut notes.gathered);
    if xc.is_empty() || yc.is_empty() {
        return Err(none_left("both categories"));
    }
    let stat = if spec.value.is_some() && spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
    let mut cells: std::collections::HashMap<(usize, usize), Vec<f64>> = std::collections::HashMap::new();
    for i in 0..f.rows {
        let (Some(a), Some(b)) = (f.x[i].text(), f.y[i].text()) else { continue };
        let (Some(xi), Some(yi)) = (xc.iter().position(|c| *c == a), yc.iter().position(|c| *c == b)) else { continue };
        let v = if spec.value.is_some() { f.value.get(i).and_then(Cell::num) } else { Some(1.0) };
        if let Some(v) = v {
            cells.entry((xi, yi)).or_default().push(v);
        }
    }
    let vals: std::collections::HashMap<(usize, usize), f64> = cells
        .into_iter()
        .filter_map(|(k, mut v)| (if spec.value.is_none() { Some(v.len() as f64) } else { stat.of(&mut v) }).map(|x| (k, x)))
        .collect();
    let (lo, hi) = stats::range(vals.values().copied()).unwrap_or((0.0, 1.0));
    let name = measure_name(spec);
    let area = p.colour_bar(area, lo, hi, &name, &|p, t| p.seq(t));
    let (plot, xs, ys) =
        p.axes(area, Axis::Cats(xc.clone()), Axis::Cats(yc.clone()), spec.x.as_deref().unwrap_or(""), spec.y.as_deref().unwrap_or(""));
    let (cw, ch) = (plot.width() / xc.len() as f32, plot.height() / yc.len() as f32);
    let show = cw > p.pt(26.0) && ch > p.pt(12.0);
    for ((xi, yi), v) in vals {
        let t = (v - lo) / (hi - lo).max(1e-12);
        let (cx, cy) = (xs.at(xi as f64), ys.at(yi as f64));
        p.rect_xywh(cx - cw / 2.0 + 0.5, cy - ch / 2.0 + 0.5, cw - 1.0, ch - 1.0, p.seq(t));
        if show {
            let ink = if t > 0.6 { Rgba::rgb(0x20, 0x20, 0x20) } else { Rgba::rgb(0xFF, 0xFF, 0xFF) };
            p.text(cx, cy, &stats::short(v), 7.5, ink, Align::Center, false);
        }
    }
    Ok(())
}

fn correlogram(p: &mut Pen, area: Rect, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let n = f.fields.len();
    if n < 2 {
        return Err("a correlogram needs two or more numeric fields".into());
    }
    let names: Vec<String> = f.fields.iter().map(|x| x.0.clone()).collect();
    let area = p.colour_bar(area, -1.0, 1.0, "Pearson's r", &|p, t| p.div(t * 2.0 - 1.0));
    let label_w = names.iter().map(|t| p.width(t, 8.0, false)).fold(0.0, f32::max).min(area.width() * 0.3) + p.pt(6.0);
    let side = (area.width() - label_w).min(area.height() - p.pt(14.0)).max(10.0);
    let cell = side / n as f32;
    let (x0, y0) = (area.left() + label_w, area.top());
    let dim = p.dim();
    for i in 0..n {
        p.text(x0 - p.pt(4.0), y0 + cell * (i as f32 + 0.5), &p.fit(&names[i], p.pt(8.0), label_w, false), 8.0, dim, Align::Right, false);
        for j in 0..n {
            let r = if i == j { Some(1.0) } else { stats::correlation(&f.fields[i].1, &f.fields[j].1) };
            let (cx, cy) = (x0 + cell * (j as f32 + 0.5), y0 + cell * (i as f32 + 0.5));
            let panel = p.panel();
            p.rect_xywh(cx - cell / 2.0 + 0.5, cy - cell / 2.0 + 0.5, cell - 1.0, cell - 1.0, panel);
            let Some(r) = r else { continue };
            if j > i {
                // Above: a circle as large as the correlation is strong.
                p.circle((cx, cy), cell * 0.45 * r.abs() as f32, p.div(r), None);
            } else {
                p.rect_xywh(cx - cell / 2.0 + 0.5, cy - cell / 2.0 + 0.5, cell - 1.0, cell - 1.0, p.div(r));
                if cell > p.pt(22.0) {
                    let ink = if r.abs() > 0.6 { Rgba::rgb(0xFF, 0xFF, 0xFF) } else { Rgba::rgb(0x20, 0x20, 0x20) };
                    p.text(cx, cy, &format!("{r:.2}"), 7.5, ink, Align::Center, false);
                }
            }
        }
    }
    for (j, name) in names.iter().enumerate() {
        let t = p.fit(name, p.pt(7.5), cell, false);
        p.text(x0 + cell * (j as f32 + 0.5), y0 + side + p.pt(7.0), &t, 7.5, dim, Align::Center, false);
    }
    notes.words.push("Pearson's correlation of each pair, of the rows that have both".into());
    Ok(())
}

// Ranking.

/// The categories of `x` measured (count, or the statistic of `value`), largest first.
pub(super) fn ranked(spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<Vec<(String, f64)>, String> {
    let cats = stats::categories(&f.x);
    notes.skipped += f.rows - cats.iter().map(|c| c.1.len()).sum::<usize>();
    let stat = if spec.value.is_some() && spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
    let value: &[Cell] = if spec.value.is_some() { &f.value } else { &[] };
    let mut m = stats::measured(&cats, value, if spec.value.is_some() { stat } else { Stat::Count }, spec.most.max(1), &mut notes.gathered);
    if m.is_empty() {
        return Err(none_left("a category"));
    }
    let given: Vec<String> = cats.into_iter().map(|c| c.0).collect();
    spec.order.arrange(&mut m, &given);
    Ok(m)
}

pub(super) fn measure_name(spec: &PlotSpec) -> String {
    match &spec.value {
        // One value each: no statistic is taken.
        Some(v) if spec.plain => v.clone(),
        Some(v) => {
            let stat = if spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
            format!("{} of {v}", stat.name())
        }
        None => "count".into(),
    }
}

/// Whether means are drawn with whiskers.
fn whiskers(spec: &PlotSpec, notes: &mut PlotNotes) -> bool {
    let on = spec.whisker != stats::Whisker::None && spec.value.is_some() && spec.stat == Stat::Mean;
    if on {
        notes.words.push(format!("bars: the means; whiskers: {}", spec.whisker.name().to_lowercase().replace("95% c", "the 95% c")));
    }
    on
}

fn bars(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = ranked(spec, f, notes)?;
    let far: Vec<Option<f64>> = if whiskers(spec, notes) {
        let cats = stats::categories(&f.x);
        let of = |name: &String| {
            let rows = &cats.iter().find(|c| c.0 == *name)?.1;
            let v: Vec<f64> = rows.iter().filter_map(|&r| f.value.get(r).and_then(Cell::num)).collect();
            spec.whisker.of(&v)
        };
        m.iter().map(|c| of(&c.0)).collect()
    } else {
        vec![None; m.len()]
    };
    let ends = || m.iter().zip(&far).flat_map(|(c, w)| [c.1 - w.unwrap_or(0.0), c.1 + w.unwrap_or(0.0)]);
    let lo = ends().fold(0.0, f64::min);
    let hi = ends().fold(0.0, f64::max);
    // The largest at the top.
    let names: Vec<String> = m.iter().rev().map(|c| c.0.clone()).collect();
    let (plot, xs, ys) = p.axes(area, Axis::Num(lo, hi * 1.08), Axis::Cats(names), &measure_name(spec), spec.x.as_deref().unwrap_or(""));
    let each = plot.height() / m.len() as f32;
    let col = p.main();
    let ink = p.ink();
    for (k, (_, v)) in m.iter().rev().enumerate() {
        let cy = ys.at(k as f64);
        let (x0, x1) = (xs.at(0.0), xs.at(*v));
        if spec.kind == PlotKind::Lollipop {
            p.line((x0, cy), (x1, cy), mix(col, ink, 0.35), 1.0);
            p.circle((x1, cy), (each * 0.32).clamp(p.pt(2.0), p.pt(5.0)), col, None);
        } else {
            p.rect_xywh(x0, cy - each * 0.38, x1 - x0, each * 0.76, col);
        }
        let mut end = x1;
        if let Some(w) = far.get(m.len() - 1 - k).copied().flatten() {
            let (a, b, half) = (xs.at(v - w), xs.at(v + w), (each * 0.2).min(p.pt(4.0)));
            p.line((a, cy), (b, cy), ink, 0.9);
            p.line((a, cy - half), (a, cy + half), ink, 0.9);
            p.line((b, cy - half), (b, cy + half), ink, 0.9);
            end = end.max(b);
        }
        if each > p.pt(9.0) {
            p.text(end + p.pt(4.0), cy, &stats::short(*v), 7.5, p.dim(), Align::Left, false);
        }
    }
    Ok(())
}

fn circular_bars(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = ranked(spec, f, notes)?;
    let hi = m.iter().map(|c| c.1).fold(0.0, f64::max).max(1e-12);
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let rmax = area.width().min(area.height()) / 2.0 - p.pt(30.0);
    let r0 = rmax * 0.3;
    let n = m.len() as f32;
    let step = std::f32::consts::TAU / n;
    let grid = p.grid();
    for g in 1..=4 {
        let r = r0 + (rmax - r0) * g as f32 / 4.0;
        p.sector(c, r - 0.4, r + 0.4, 0.0, std::f32::consts::TAU, grid, None);
    }
    let dim = p.dim();
    for (k, (name, v)) in m.iter().enumerate() {
        let a0 = step * k as f32 + step * 0.08;
        let a1 = step * (k as f32 + 1.0) - step * 0.08;
        let r1 = r0 + (rmax - r0) * (v.max(0.0) / hi) as f32;
        p.sector(c, r0, r1.max(r0 + 0.5), a0, a1, p.cat(k), None);
        let mid = (a0 + a1) / 2.0;
        let lr = r1 + p.pt(6.0);
        let (lx, ly) = (c.0 + lr * mid.sin(), c.1 - lr * mid.cos());
        let align = if mid.sin() >= 0.0 { Align::Left } else { Align::Right };
        let t = p.fit(name, p.pt(7.0), p.pt(70.0), false);
        p.text(lx, ly, &t, 7.0, dim, align, false);
    }
    Ok(())
}

fn radar(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let k = f.fields.len();
    if k < 3 {
        return Err("a radar needs three or more numeric fields".into());
    }
    // Each field from its least to its most across the features.
    let span: Vec<(f64, f64)> = f.fields.iter().map(|(_, c)| stats::range(c.iter().filter_map(Cell::num)).unwrap_or((0.0, 1.0))).collect();
    let items: Vec<(String, Vec<f64>)> = if !f.group.is_empty() {
        stats::categories(&f.group)
            .into_iter()
            .take(6)
            .map(|(name, rows)| {
                let means = f.fields.iter().map(|(_, c)| {
                    let v: Vec<f64> = rows.iter().filter_map(|&r| c.get(r).and_then(Cell::num)).collect();
                    if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
                });
                (name, means.collect())
            })
            .collect()
    } else {
        let rows: Vec<usize> = (0..f.rows)
            .filter(|&r| f.fields.iter().all(|(_, c)| c.get(r).and_then(Cell::num).is_some()))
            .take(spec.most.clamp(1, 6))
            .collect();
        rows.iter()
            .map(|&r| {
                (
                    f.label.get(r).and_then(Cell::text).unwrap_or_else(|| format!("#{}", r + 1)),
                    f.fields.iter().map(|(_, c)| c[r].num().unwrap_or(f64::NAN)).collect(),
                )
            })
            .collect()
    };
    if items.is_empty() {
        return Err(none_left("all the fields"));
    }
    notes.gathered += if f.group.is_empty() { f.rows.saturating_sub(items.len()) } else { 0 };
    let names: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
    let area = legend(p, area, &names);
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let r = area.width().min(area.height()) / 2.0 - p.pt(26.0);
    let at = |i: usize, t: f64| -> Pt {
        let a = std::f32::consts::TAU * i as f32 / k as f32;
        (c.0 + r * t as f32 * a.sin(), c.1 - r * t as f32 * a.cos())
    };
    let (grid, dim) = (p.grid(), p.dim());
    for ring in 1..=4 {
        let pts: Vec<Pt> = (0..=k).map(|i| at(i % k, ring as f64 / 4.0)).collect();
        p.polyline(&pts, mix(grid, dim, 0.3), 0.7);
    }
    for (i, (name, _)) in f.fields.iter().enumerate() {
        p.line(c, at(i, 1.0), mix(grid, dim, 0.3), 0.7);
        let (x, y) = at(i, 1.12);
        let align = if (x - c.0).abs() < 4.0 {
            Align::Center
        } else if x > c.0 {
            Align::Left
        } else {
            Align::Right
        };
        p.text(x, y, &p.fit(name, p.pt(8.0), p.pt(90.0), false), 8.0, dim, align, false);
    }
    for (j, (_, vals)) in items.iter().enumerate() {
        let col = p.cat(j);
        let pts: Vec<Pt> = vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let (lo, hi) = span[i];
                at(i, if v.is_finite() { ((v - lo) / (hi - lo).max(1e-12)).clamp(0.0, 1.0) } else { 0.0 })
            })
            .collect();
        p.polygon(&pts, alpha(col, 60), Some((col, 1.4)));
    }
    Ok(())
}

fn parallel(p: &mut Pen, area: Rect, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let k = f.fields.len();
    if k < 2 {
        return Err("parallel coordinates need two or more numeric fields".into());
    }
    let span: Vec<(f64, f64)> = f.fields.iter().map(|(_, c)| stats::range(c.iter().filter_map(Cell::num)).unwrap_or((0.0, 1.0))).collect();
    let cats = stats::categories(&f.group);
    let names: Vec<String> = cats.iter().take(12).map(|c| c.0.clone()).collect();
    let area = if names.len() > 1 { legend(p, area, &names) } else { area };
    let (top, bottom) = (area.top() + p.pt(14.0), area.bottom() - p.pt(14.0));
    let xs: Vec<f32> = (0..k).map(|i| area.left() + p.pt(20.0) + (area.width() - p.pt(40.0)) * i as f32 / (k - 1) as f32).collect();
    let rows: Vec<usize> = (0..f.rows).filter(|&r| f.fields.iter().all(|(_, c)| c.get(r).and_then(Cell::num).is_some())).collect();
    notes.skipped += f.rows - rows.len();
    let step = (rows.len() as f64 / 2000.0).max(1.0);
    let a = if rows.len() > 500 { 50 } else { 140 };
    for j in 0..rows.len().min(2000) {
        let r = rows[(j as f64 * step) as usize];
        let g = f.group.get(r).and_then(Cell::text).and_then(|t| cats.iter().position(|c| c.0 == t)).unwrap_or(0);
        let pts: Vec<Pt> = (0..k)
            .map(|i| {
                let (lo, hi) = span[i];
                let t = (f.fields[i].1[r].num().unwrap_or(lo) - lo) / (hi - lo).max(1e-12);
                (xs[i], bottom - (bottom - top) * t as f32)
            })
            .collect();
        p.polyline(&pts, alpha(p.cat(g), a), 0.8);
    }
    let (ink, dim) = (p.ink(), p.dim());
    for (i, (name, _)) in f.fields.iter().enumerate() {
        p.line((xs[i], top), (xs[i], bottom), ink, 0.9);
        p.text(xs[i], top - p.pt(8.0), &p.fit(name, p.pt(8.0), p.pt(80.0), false), 8.0, ink, Align::Center, false);
        p.text(xs[i], bottom + p.pt(7.0), &stats::short(span[i].0), 7.0, dim, Align::Center, false);
        p.text(xs[i] + p.pt(3.0), top + p.pt(5.0), &stats::short(span[i].1), 7.0, dim, Align::Left, false);
    }
    Ok(())
}

fn wordcloud(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mut s = spec.clone();
    s.most = spec.most.max(60);
    let mut m = ranked(&s, f, notes)?;
    m.retain(|c| c.0 != "Other" && c.1 > 0.0);
    let hi = m.first().map_or(1.0, |c| c.1).max(1e-12);
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let mut placed: Vec<Rect> = Vec::new();
    for (k, (word, v)) in m.iter().enumerate() {
        let size = 8.0 + 32.0 * (v / hi).sqrt() as f32 * (area.height() / p.pt(300.0)).clamp(0.4, 1.6);
        let (w, h) = (p.width(word, size, k < 3) + p.pt(2.0), p.pt(size) * 1.1);
        // Out along a spiral until it fits.
        let mut spot = None;
        for t in 0..3000 {
            let a = t as f32 * 0.35;
            let rr = p.pt(1.4) * a;
            let (x, y) = (c.0 + rr * a.cos() * 1.5, c.1 + rr * a.sin());
            let Some(r) = Rect::from_xywh(x - w / 2.0, y - h / 2.0, w, h) else { continue };
            if r.left() < area.left() || r.right() > area.right() || r.top() < area.top() || r.bottom() > area.bottom() {
                continue;
            }
            if placed.iter().all(|q| r.right() < q.left() || r.left() > q.right() || r.bottom() < q.top() || r.top() > q.bottom()) {
                spot = Some(r);
                break;
            }
        }
        let Some(r) = spot else {
            notes.gathered += 1;
            continue;
        };
        placed.push(r);
        let col = p.cat(k);
        p.text((r.left() + r.right()) / 2.0, (r.top() + r.bottom()) / 2.0, word, size, col, Align::Center, k < 3);
    }
    Ok(())
}

fn table(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame) -> Result<(), String> {
    let cols = &f.fields;
    if cols.is_empty() {
        return Err("a table needs fields".into());
    }
    let mut rows: Vec<usize> = (0..f.rows).collect();
    if spec.value.is_some() {
        rows.sort_by(|&a, &b| {
            f.value
                .get(b)
                .and_then(Cell::num)
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&f.value.get(a).and_then(Cell::num).unwrap_or(f64::NEG_INFINITY))
        });
    }
    let row_h = p.pt(15.0);
    let fit = ((area.height() / row_h) as usize).saturating_sub(1);
    rows.truncate(spec.most.max(1).min(fit.max(1)));
    let vcol = spec.value.as_deref().and_then(|v| cols.iter().position(|c| c.0.eq_ignore_ascii_case(v)));
    let vmax = vcol.map(|i| rows.iter().filter_map(|&r| cols[i].1.get(r).and_then(Cell::num)).fold(0.0, f64::max)).unwrap_or(0.0);
    let cw = area.width() / cols.len() as f32;
    let (ink, dim, panel, main) = (p.ink(), p.dim(), p.panel(), p.main());
    for (i, (name, _)) in cols.iter().enumerate() {
        let x = area.left() + cw * i as f32 + p.pt(4.0);
        p.text(x, area.top() + row_h / 2.0, &p.fit(name, p.pt(8.5), cw - p.pt(8.0), true), 8.5, ink, Align::Left, true);
    }
    p.line((area.left(), area.top() + row_h), (area.right(), area.top() + row_h), dim, 0.8);
    for (k, &r) in rows.iter().enumerate() {
        let y = area.top() + row_h * (k as f32 + 1.0);
        if k % 2 == 1 {
            p.rect_xywh(area.left(), y, area.width(), row_h, panel);
        }
        for (i, (_, cells)) in cols.iter().enumerate() {
            let x = area.left() + cw * i as f32;
            let t = cells.get(r).and_then(Cell::text).unwrap_or_default();
            if Some(i) == vcol
                && let Some(v) = cells.get(r).and_then(Cell::num)
                && vmax > 0.0
            {
                p.rect_xywh(x + p.pt(2.0), y + row_h * 0.2, (cw - p.pt(4.0)) * (v / vmax).max(0.0) as f32, row_h * 0.6, alpha(main, 110));
            }
            p.text(x + p.pt(4.0), y + row_h / 2.0, &p.fit(&t, p.pt(8.0), cw - p.pt(8.0), false), 8.0, ink, Align::Left, false);
        }
    }
    Ok(())
}

// Part of a whole.

fn grouped_bars(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let xs_cats = ranked(&PlotSpec { most: spec.most.clamp(1, 30), ..spec.clone() }, f, notes)?;
    let gcats = stats::categories(&f.group);
    let groups: Vec<String> = {
        let mut g = stats::measured(&gcats, &[], Stat::Count, 8, &mut notes.gathered);
        g.retain(|c| c.0 != "Other");
        g.into_iter().map(|c| c.0).collect()
    };
    let stat = if spec.value.is_some() && spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
    let mut v = vec![vec![0.0f64; groups.len()]; xs_cats.len()];
    let mut far = vec![vec![None; groups.len()]; xs_cats.len()];
    let spread = spec.kind == PlotKind::GroupedBar && whiskers(spec, notes);
    for (ci, (cat, _)) in xs_cats.iter().enumerate() {
        for (gi, g) in groups.iter().enumerate() {
            let mut vals: Vec<f64> = (0..f.rows)
                .filter(|&r| f.x[r].text().as_deref() == Some(cat) && f.group.get(r).and_then(Cell::text).as_deref() == Some(g))
                .filter_map(|r| if spec.value.is_some() { f.value.get(r).and_then(Cell::num) } else { Some(1.0) })
                .collect();
            if spread {
                far[ci][gi] = spec.whisker.of(&vals);
            }
            v[ci][gi] = if spec.value.is_none() { vals.len() as f64 } else { stat.of(&mut vals).unwrap_or(0.0) };
        }
    }
    let stacked = spec.kind == PlotKind::StackedBar;
    let hi = v
        .iter()
        .map(|row| if stacked { row.iter().filter(|x| **x > 0.0).sum::<f64>() } else { row.iter().copied().fold(0.0, f64::max) })
        .fold(0.0, f64::max);
    let hi = v.iter().flatten().zip(far.iter().flatten()).map(|(a, w)| a + w.unwrap_or(0.0)).fold(hi, f64::max);
    let area = legend(p, area, &groups);
    let names: Vec<String> = xs_cats.iter().map(|c| c.0.clone()).collect();
    let (plot, xs, ys) = p.axes(area, Axis::Cats(names), Axis::Num(0.0, hi * 1.06), spec.x.as_deref().unwrap_or(""), &measure_name(spec));
    let each = plot.width() / xs_cats.len() as f32;
    for (ci, row) in v.iter().enumerate() {
        let cx = xs.at(ci as f64);
        let mut base = 0.0;
        for (gi, val) in row.iter().enumerate() {
            let col = p.cat(gi);
            if stacked {
                let (y0, y1) = (ys.at(base), ys.at(base + val.max(0.0)));
                p.rect_xywh(cx - each * 0.38, y1, each * 0.76, y0 - y1, col);
                base += val.max(0.0);
            } else {
                let w = each * 0.8 / groups.len().max(1) as f32;
                let x = cx - each * 0.4 + w * gi as f32;
                let (y0, y1) = (ys.at(0.0), ys.at(*val));
                p.rect_xywh(x, y1, w * 0.92, y0 - y1, col);
                if let Some(s) = far[ci][gi] {
                    let (cx, a, b, ink) = (x + w * 0.46, ys.at((val - s).max(0.0)), ys.at(val + s), p.ink());
                    let half = (w * 0.25).min(p.pt(4.0));
                    p.line((cx, a), (cx, b), ink, 0.9);
                    p.line((cx - half, a), (cx + half, a), ink, 0.9);
                    p.line((cx - half, b), (cx + half, b), ink, 0.9);
                }
            }
        }
    }
    Ok(())
}

fn pie(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mut m = ranked(&PlotSpec { most: spec.most.clamp(2, 12), ..spec.clone() }, f, notes)?;
    m.retain(|c| c.1 > 0.0);
    let total: f64 = m.iter().map(|c| c.1).sum();
    if total <= 0.0 {
        return Err(none_left("a positive value"));
    }
    let names: Vec<String> = m.iter().map(|c| c.0.clone()).collect();
    let area = legend(p, area, &names);
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let r = area.width().min(area.height()) / 2.0 - p.pt(6.0);
    let r0 = if spec.kind == PlotKind::Doughnut { r * 0.55 } else { 0.0 };
    let mut a = 0.0f32;
    let ground = p.ground();
    for (k, (_, v)) in m.iter().enumerate() {
        let span = std::f32::consts::TAU * (v / total) as f32;
        p.sector(c, r0, r, a, a + span, p.cat(k), Some((ground, 1.0)));
        if span > 0.3 {
            let mid = a + span / 2.0;
            let lr = (r0 + r) / 2.0 + if r0 == 0.0 { r * 0.12 } else { 0.0 };
            p.text(
                c.0 + lr * mid.sin(),
                c.1 - lr * mid.cos(),
                &format!("{:.0}%", 100.0 * v / total),
                8.0,
                over(p.cat(k)),
                Align::Center,
                true,
            );
        }
        a += span;
    }
    if r0 > 0.0 {
        let ink = p.ink();
        p.text(c.0, c.1 - p.pt(6.0), &stats::short(total), 14.0, ink, Align::Center, true);
        p.text(c.0, c.1 + p.pt(9.0), "total", 8.0, p.dim(), Align::Center, false);
    }
    Ok(())
}

/// Squarified treemap: `items` (name, value) laid out in `r`, rows of the best aspect.
fn squarify(items: &[(String, f64)], r: Rect) -> Vec<(usize, Rect)> {
    let total: f64 = items.iter().map(|i| i.1.max(0.0)).sum();
    let mut out = Vec::new();
    if total <= 0.0 {
        return out;
    }
    let scale = (r.width() * r.height()) as f64 / total;
    let mut rest = r;
    let mut i = 0;
    while i < items.len() {
        let short = rest.width().min(rest.height()) as f64;
        let worst = |row: &[f64]| -> f64 {
            let s: f64 = row.iter().sum();
            let (mx, mn) = row.iter().fold((0.0f64, f64::INFINITY), |(a, b), x| (a.max(*x), b.min(*x)));
            ((short * short * mx) / (s * s)).max((s * s) / (short * short * mn.max(1e-12)))
        };
        let mut row = vec![items[i].1.max(0.0) * scale];
        let mut j = i + 1;
        while j < items.len() {
            let mut next = row.clone();
            next.push(items[j].1.max(0.0) * scale);
            if worst(&next) > worst(&row) {
                break;
            }
            row = next;
            j += 1;
        }
        let s: f64 = row.iter().sum();
        let thick = (s / short.max(1e-12)) as f32;
        let mut off = 0.0f32;
        let across = rest.width() >= rest.height();
        for (k, a) in row.iter().enumerate() {
            let len = (*a / s * short) as f32;
            let cell = if across {
                Rect::from_xywh(rest.left(), rest.top() + off, thick, len)
            } else {
                Rect::from_xywh(rest.left() + off, rest.top(), len, thick)
            };
            if let Some(c) = cell {
                out.push((i + k, c));
            }
            off += len;
        }
        rest = if across {
            Rect::from_ltrb(rest.left() + thick, rest.top(), rest.right(), rest.bottom())
        } else {
            Rect::from_ltrb(rest.left(), rest.top() + thick, rest.right(), rest.bottom())
        }
        .unwrap_or(rest);
        i = j;
    }
    out
}

/// The categories measured within each group (one unnamed group without).
pub(super) fn nested(spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<Vec<(String, Vec<(String, f64)>)>, String> {
    if f.group.is_empty() {
        return Ok(vec![(String::new(), ranked(spec, f, notes)?)]);
    }
    let stat = if spec.value.is_some() && spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
    let mut out = Vec::new();
    for (g, rows) in stats::categories(&f.group).into_iter().take(12) {
        let cells: Vec<Cell> = (0..f.rows).map(|r| if rows.binary_search(&r).is_ok() { f.x[r].clone() } else { Cell::None }).collect();
        let cats = stats::categories(&cells);
        let value: &[Cell] = if spec.value.is_some() { &f.value } else { &[] };
        let m = stats::measured(&cats, value, if spec.value.is_some() { stat } else { Stat::Count }, spec.most.max(1), &mut notes.gathered);
        if !m.is_empty() {
            out.push((g, m));
        }
    }
    out.sort_by(|a, b| b.1.iter().map(|c| c.1).sum::<f64>().total_cmp(&a.1.iter().map(|c| c.1).sum::<f64>()));
    if out.is_empty() {
        return Err(none_left("a category"));
    }
    Ok(out)
}

fn treemap(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = nested(spec, f, notes)?;
    let tops: Vec<(String, f64)> = groups.iter().map(|(g, m)| (g.clone(), m.iter().map(|c| c.1.max(0.0)).sum())).collect();
    let ground = p.ground();
    let many = groups.len() > 1;
    for (gi, gr) in squarify(&tops, area) {
        let items = &groups[gi].1;
        let inner = if many {
            Rect::from_ltrb(gr.left() + 1.5, gr.top() + p.pt(13.0), gr.right() - 1.5, gr.bottom() - 1.5).unwrap_or(gr)
        } else {
            gr
        };
        if many {
            let c = mix(p.cat(gi), Rgba::rgb(0, 0, 0), 0.35);
            p.rect(gr, c);
            let t = p.fit(&groups[gi].0, p.pt(8.5), gr.width() - p.pt(6.0), true);
            p.text(gr.left() + p.pt(3.0), gr.top() + p.pt(6.5), &t, 8.5, Rgba::rgb(0xFF, 0xFF, 0xFF), Align::Left, true);
        }
        for (k, r) in squarify(items, inner) {
            let col = if many { mix(p.cat(gi), Rgba::rgb(0xFF, 0xFF, 0xFF), 0.12 * (k % 4) as f32) } else { p.cat(k) };
            p.rect(r, col);
            p.polygon(
                &[(r.left(), r.top()), (r.right(), r.top()), (r.right(), r.bottom()), (r.left(), r.bottom())],
                Rgba::new(0, 0, 0, 0),
                Some((ground, 1.0)),
            );
            if r.width() > p.pt(30.0) && r.height() > p.pt(14.0) {
                let t = p.fit(&items[k].0, p.pt(8.0), r.width() - p.pt(6.0), false);
                p.text(r.left() + p.pt(3.0), r.top() + p.pt(7.0), &t, 8.0, Rgba::rgb(0xFF, 0xFF, 0xFF), Align::Left, false);
                if r.height() > p.pt(26.0) {
                    p.text(
                        r.left() + p.pt(3.0),
                        r.top() + p.pt(17.0),
                        &stats::short(items[k].1),
                        7.0,
                        Rgba::new(0xFF, 0xFF, 0xFF, 200),
                        Align::Left,
                        false,
                    );
                }
            }
        }
    }
    Ok(())
}

fn waffle(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mut m = ranked(&PlotSpec { most: spec.most.clamp(2, 10), ..spec.clone() }, f, notes)?;
    m.retain(|c| c.1 > 0.0);
    let total: f64 = m.iter().map(|c| c.1).sum();
    if total <= 0.0 {
        return Err(none_left("a positive value"));
    }
    // A hundred squares, shared by the largest remainders.
    let raw: Vec<f64> = m.iter().map(|c| c.1 / total * 100.0).collect();
    let mut n: Vec<usize> = raw.iter().map(|x| x.floor() as usize).collect();
    let mut left = 100 - n.iter().sum::<usize>().min(100);
    let mut order: Vec<usize> = (0..raw.len()).collect();
    order.sort_by(|&a, &b| (raw[b] - raw[b].floor()).total_cmp(&(raw[a] - raw[a].floor())));
    for &i in order.iter().cycle().take(left) {
        n[i] += 1;
    }
    left = 0;
    let _ = left;
    let names: Vec<String> = m.iter().zip(&n).map(|(c, k)| format!("{} ({k}%)", c.0)).collect();
    let area = legend(p, area, &names);
    let side = (area.width().min(area.height()) / 10.0).max(2.0);
    let x0 = (area.left() + area.right()) / 2.0 - side * 5.0;
    let mut k = 0usize;
    for (ci, count) in n.iter().enumerate() {
        for _ in 0..*count {
            let (col, row) = (k / 10, k % 10);
            p.rect_xywh(x0 + col as f32 * side + 1.0, area.top() + (9 - row) as f32 * side + 1.0, side - 2.0, side - 2.0, p.cat(ci));
            k += 1;
        }
    }
    Ok(())
}

fn dendrogram(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let all: Vec<usize> = (0..f.rows).filter(|&r| f.fields.iter().all(|(_, c)| c.get(r).and_then(Cell::num).is_some())).collect();
    notes.skipped += f.rows - all.len();
    let most = spec.most.clamp(2, 80);
    let step = (all.len() as f64 / most as f64).max(1.0);
    let rows: Vec<usize> = (0..all.len().min(most)).map(|i| all[(i as f64 * step) as usize]).collect();
    notes.gathered += all.len() - rows.len();
    if rows.len() < 2 {
        return Err(none_left("all the fields"));
    }
    // Standardised, so no field weighs more for its units.
    let k = f.fields.len();
    let mut pts: Vec<Vec<f64>> = rows.iter().map(|&r| f.fields.iter().map(|(_, c)| c[r].num().unwrap_or(0.0)).collect()).collect();
    for j in 0..k {
        let col: Vec<f64> = pts.iter().map(|v| v[j]).collect();
        let mean = col.iter().sum::<f64>() / col.len() as f64;
        let sd = (col.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / col.len() as f64).sqrt().max(1e-12);
        for v in &mut pts {
            v[j] = (v[j] - mean) / sd;
        }
    }
    let merges = stats::cluster(&pts);
    let order = stats::leaf_order(rows.len(), &merges);
    let label_w = p.pt(70.0);
    let top = merges.last().map_or(1.0, |m| m.height).max(1e-12);
    let (x_root, x_leaf) = (area.left() + p.pt(6.0), area.right() - label_w);
    let gap = area.height() / rows.len() as f32;
    let n = rows.len();
    // Each cluster's place: across by height, up by its leaves' middle.
    let mut place: Vec<(f32, f32)> = vec![(0.0, 0.0); n + merges.len()];
    for (pos, &leaf) in order.iter().enumerate() {
        place[leaf] = (x_leaf, area.top() + gap * (pos as f32 + 0.5));
    }
    let ink = p.ink();
    let at_h = |h: f64| x_leaf - (x_leaf - x_root) * (h / top) as f32;
    for (i, m) in merges.iter().enumerate() {
        let (a, b) = (place[m.a], place[m.b]);
        let x = at_h(m.height);
        p.polyline(&[(a.0, a.1), (x, a.1), (x, b.1), (b.0, b.1)], ink, 0.9);
        place[n + i] = (x, (a.1 + b.1) / 2.0);
    }
    if gap > p.pt(5.0) {
        let dim = p.dim();
        for (pos, &leaf) in order.iter().enumerate() {
            let r = rows[leaf];
            let t = f.label.get(r).and_then(Cell::text).unwrap_or_else(|| format!("#{}", r + 1));
            p.text(
                x_leaf + p.pt(4.0),
                area.top() + gap * (pos as f32 + 0.5),
                &p.fit(&t, p.pt(7.5), label_w - p.pt(6.0), false),
                (gap / p.s).min(8.0),
                dim,
                Align::Left,
                false,
            );
        }
    }
    Ok(())
}

/// Circles of radii `r` packed round each other (each touching two before it), as close to the
/// middle as they go: their centres.
fn pack(r: &[f64]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(r.len());
    for (i, &ri) in r.iter().enumerate() {
        if i == 0 {
            out.push((0.0, 0.0));
            continue;
        }
        if i == 1 {
            out.push((r[0] + ri, 0.0));
            continue;
        }
        let mut best: Option<(f64, f64)> = None;
        let fits =
            |c: (f64, f64), out: &[(f64, f64)]| out.iter().enumerate().all(|(j, o)| (c.0 - o.0).hypot(c.1 - o.1) >= r[j] + ri - 1e-6);
        for a in 0..out.len() {
            for b in a + 1..out.len() {
                // Tangent to circles a and b.
                let (pa, pb) = (out[a], out[b]);
                let (da, db) = (r[a] + ri, r[b] + ri);
                let d = (pb.0 - pa.0).hypot(pb.1 - pa.1);
                if d <= 1e-9 || d > da + db || d < (da - db).abs() {
                    continue;
                }
                let x = (da * da - db * db + d * d) / (2.0 * d);
                let h = (da * da - x * x).max(0.0).sqrt();
                let (ux, uy) = ((pb.0 - pa.0) / d, (pb.1 - pa.1) / d);
                for s in [1.0, -1.0] {
                    let c = (pa.0 + ux * x - uy * h * s, pa.1 + uy * x + ux * h * s);
                    if fits(c, &out) && best.is_none_or(|q| c.0.hypot(c.1) < q.0.hypot(q.1)) {
                        best = Some(c);
                    }
                }
            }
        }
        out.push(best.unwrap_or((out.iter().zip(r).map(|(o, rr)| o.0 + rr).fold(0.0, f64::max) + ri, 0.0)));
    }
    out
}

fn packing(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = nested(&PlotSpec { most: spec.most.clamp(2, 60), ..spec.clone() }, f, notes)?;
    // Each group's circles packed, then the groups as circles holding them.
    let mut packs: Vec<(Vec<(f64, f64)>, Vec<f64>, f64)> = Vec::new();
    for (_, items) in &groups {
        let radii: Vec<f64> = items.iter().map(|c| c.1.max(0.0).sqrt()).collect();
        let centres = pack(&radii);
        let (mx, my) = (
            centres.iter().map(|c| c.0).sum::<f64>() / centres.len() as f64,
            centres.iter().map(|c| c.1).sum::<f64>() / centres.len() as f64,
        );
        let centres: Vec<(f64, f64)> = centres.iter().map(|c| (c.0 - mx, c.1 - my)).collect();
        let outer = centres.iter().zip(&radii).map(|(c, r)| c.0.hypot(c.1) + r).fold(0.0, f64::max) * 1.04;
        packs.push((centres, radii, outer));
    }
    let outer: Vec<f64> = packs.iter().map(|p| p.2).collect();
    let tops = if packs.len() > 1 { pack(&outer) } else { vec![(0.0, 0.0)] };
    let (lo_x, hi_x) = tops.iter().zip(&outer).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (c, r)| (a.min(c.0 - r), b.max(c.0 + r)));
    let (lo_y, hi_y) = tops.iter().zip(&outer).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (c, r)| (a.min(c.1 - r), b.max(c.1 + r)));
    let k = (area.width() as f64 / (hi_x - lo_x).max(1e-12)).min(area.height() as f64 / (hi_y - lo_y).max(1e-12));
    let ox = (area.left() + area.right()) as f64 / 2.0 - (lo_x + hi_x) / 2.0 * k;
    let oy = (area.top() + area.bottom()) as f64 / 2.0 - (lo_y + hi_y) / 2.0 * k;
    let to = |x: f64, y: f64| -> Pt { ((ox + x * k) as f32, (oy + y * k) as f32) };
    let ground = p.ground();
    for (g, (centres, radii, out)) in packs.iter().enumerate() {
        let gc = tops[g];
        if packs.len() > 1 {
            let col = alpha(p.cat(g), 50);
            p.circle(to(gc.0, gc.1), (*out * k) as f32, col, Some((p.cat(g), 0.8)));
        }
        for (i, (c, r)) in centres.iter().zip(radii).enumerate() {
            let col = if packs.len() > 1 { p.cat(g) } else { p.cat(i) };
            let at = to(gc.0 + c.0, gc.1 + c.1);
            let rr = (*r * k) as f32;
            p.circle(at, rr, alpha(col, 210), Some((ground, 0.8)));
            if rr > p.pt(14.0) {
                let name = &groups[g].1[i].0;
                p.text(at.0, at.1, &p.fit(name, p.pt(7.5), rr * 1.8, false), 7.5, Rgba::rgb(0xFF, 0xFF, 0xFF), Align::Center, false);
            }
        }
        if packs.len() > 1 {
            let (x, y) = to(gc.0, gc.1 - out);
            p.text(x, y + p.pt(7.0), &p.fit(&groups[g].0, p.pt(8.0), (*out * k) as f32 * 1.6, true), 8.0, p.ink(), Align::Center, true);
        }
    }
    Ok(())
}

// Evolution.

fn evolution(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    // Across: numbers (dates as days), or texts in the order they come.
    // Dates written as text are dates: apart as they are in time.
    let days: Option<Vec<Cell>> = (!f.x_dates && f.x.iter().any(|c| matches!(c, Cell::Text(_))))
        .then(|| {
            let of = |c: &Cell| match c {
                Cell::Text(t) => super::draw::day_of(t).map(|d| Cell::Num(d as f64)),
                Cell::None => Some(Cell::None),
                Cell::Num(_) => None,
            };
            f.x.iter().map(of).collect()
        })
        .flatten();
    let x_dates = f.x_dates || days.is_some();
    let x = days.as_ref().unwrap_or(&f.x);
    let text_x = x.iter().any(|c| matches!(c, Cell::Text(_))) && !x.iter().any(|c| matches!(c, Cell::Num(_)));
    let order: Vec<String> = if text_x { stats::categories(x).into_iter().map(|c| c.0).collect() } else { Vec::new() };
    let x_of = |i: usize| -> Option<f64> {
        if text_x { x[i].text().and_then(|t| order.iter().position(|o| *o == t)).map(|k| k as f64) } else { x[i].num() }
    };
    let gcats = stats::categories(&f.group);
    let groups: Vec<(String, Vec<usize>)> =
        if gcats.is_empty() { vec![(String::new(), (0..f.rows).collect())] } else { gcats.into_iter().take(12).collect() };
    let stat = if spec.stat == Stat::Count {
        if matches!(spec.kind, PlotKind::StackedArea | PlotKind::Stream) { Stat::Sum } else { Stat::Mean }
    } else {
        spec.stat
    };
    // Each group's value at each x (the statistic of its features there), and its whisker.
    let spread = spec.kind == PlotKind::Line && stat == Stat::Mean && spec.whisker != stats::Whisker::None;
    let mut far: Vec<std::collections::BTreeMap<i64, f64>> = Vec::new();
    let mut series: Vec<std::collections::BTreeMap<i64, f64>> = Vec::new();
    let mut read = 0usize;
    let mut several = false;
    const GRAIN: f64 = 1e6;
    for (_, rows) in &groups {
        let mut at: std::collections::BTreeMap<i64, Vec<f64>> = std::collections::BTreeMap::new();
        for &r in rows {
            if let (Some(x), Some(y)) = (x_of(r), f.y.get(r).and_then(Cell::num)) {
                at.entry((x * GRAIN).round() as i64).or_default().push(y);
                read += 1;
            }
        }
        far.push(if spread { at.iter().filter_map(|(k, v)| spec.whisker.of(v).map(|w| (*k, w))).collect() } else { Default::default() });
        several |= at.values().any(|v| v.len() > 1);
        series.push(at.into_iter().filter_map(|(k, mut v)| stat.of(&mut v).map(|s| (k, s))).collect());
    }
    notes.skipped += f.rows.saturating_sub(read);
    let xs_all: Vec<i64> = {
        let mut v: Vec<i64> = series.iter().flat_map(|s| s.keys().copied()).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    if xs_all.is_empty() {
        return Err(none_left("an x and a y"));
    }
    if several {
        notes.words.push(format!("the {} of the values at each step", stat.name()));
    }
    if spread {
        notes.words.push(format!("whiskers: {}", spec.whisker.name().to_lowercase()));
    }
    let xv = |k: i64| k as f64 / GRAIN;
    let stacked = matches!(spec.kind, PlotKind::StackedArea | PlotKind::Stream);
    // Stacks: each group's bottom and top at each x.
    let mut layers: Vec<Vec<(f64, f64, f64)>> = Vec::new();
    if stacked {
        let totals: Vec<f64> = xs_all.iter().map(|k| series.iter().map(|s| s.get(k).copied().unwrap_or(0.0).max(0.0)).sum()).collect();
        let mut base: Vec<f64> =
            if spec.kind == PlotKind::Stream { totals.iter().map(|t| -t / 2.0).collect() } else { vec![0.0; xs_all.len()] };
        for s in &series {
            let mut l = Vec::new();
            for (i, k) in xs_all.iter().enumerate() {
                let v = s.get(k).copied().unwrap_or(0.0).max(0.0);
                l.push((xv(*k), base[i], base[i] + v));
                base[i] += v;
            }
            layers.push(l);
        }
    }
    let (ylo, yhi) = if stacked {
        stats::range(layers.iter().flatten().flat_map(|l| [l.1, l.2])).unwrap_or((0.0, 1.0))
    } else {
        let ends = series.iter().zip(&far).flat_map(|(s, w)| {
            s.iter().flat_map(|(k, v)| {
                let w = w.get(k).copied().unwrap_or(0.0);
                [v - w, v + w]
            })
        });
        let (a, b) = stats::range(ends).unwrap_or((0.0, 1.0));
        if spec.kind == PlotKind::Area { (a.min(0.0), b) } else { (a, b) }
    };
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let area = if names.len() > 1 { legend(p, area, &names) } else { area };
    let (xl, xh) = (xv(xs_all[0]), xv(xs_all[xs_all.len() - 1]));
    let x_axis = if text_x {
        Axis::Cats(order.clone())
    } else if x_dates {
        Axis::Dates(xl, xh)
    } else {
        Axis::Num(xl, xh)
    };
    let y_name = if spec.kind == PlotKind::Stream { String::new() } else { spec.y.clone().unwrap_or_default() };
    let (_, xs, ys) = p.axes(area, x_axis, Axis::Num(ylo, yhi), spec.x.as_deref().unwrap_or(""), &y_name);
    let ground = p.ground();
    if stacked {
        for (g, l) in layers.iter().enumerate() {
            let mut pts: Vec<Pt> = l.iter().map(|(x, _, t)| (xs.at(*x), ys.at(*t))).collect();
            pts.extend(l.iter().rev().map(|(x, b, _)| (xs.at(*x), ys.at(*b))));
            p.polygon(&pts, alpha(p.cat(g), 220), Some((ground, 0.5)));
        }
        return Ok(());
    }
    for (g, s) in series.iter().enumerate() {
        let col = p.cat(g);
        let pts: Vec<Pt> = s.iter().map(|(k, v)| (xs.at(xv(*k)), ys.at(*v))).collect();
        if spec.kind == PlotKind::Area && pts.len() > 1 {
            let mut poly = pts.clone();
            poly.push((pts[pts.len() - 1].0, ys.at(0.0)));
            poly.push((pts[0].0, ys.at(0.0)));
            p.polygon(&poly, alpha(col, if series.len() > 1 { 90 } else { 150 }), None);
        }
        for (k, w) in far.get(g).into_iter().flatten() {
            let (Some(v), x, half) = (s.get(k), xs.at(xv(*k)), p.pt(2.5)) else { continue };
            let (a, b) = (ys.at(v - w), ys.at(v + w));
            p.line((x, a), (x, b), col, 0.8);
            p.line((x - half, a), (x + half, a), col, 0.8);
            p.line((x - half, b), (x + half, b), col, 0.8);
        }
        p.polyline(&pts, col, 1.6);
        if pts.len() <= 60 {
            for pt in &pts {
                p.circle(*pt, p.pt(2.2), col, Some((ground, 0.6)));
            }
        }
    }
    Ok(())
}
