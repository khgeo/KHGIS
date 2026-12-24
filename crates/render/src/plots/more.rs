//! Charts after D3's gallery and R's: quantile and cumulative plots, contours, diverging bars and
//! pyramids, marimekko, sunburst, icicle, tree and polar area, slopes, ranks, a calendar, a
//! horizon chart and a plan's timeline.

use rustgis_map::Rgba;
use tiny_skia::Rect;

use super::draw::{Axis, Pen, Pt, mix};
use super::kinds::{alpha, grouped, legend, measure_name, nested, none_left, ranked};
use super::stats::{self, Stat};
use super::{Cell, Frame, PlotKind, PlotNotes, PlotSpec};
use crate::text::Align;

pub(super) fn draw(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    match spec.kind {
        PlotKind::Qq => qq(p, area, spec, f, notes),
        PlotKind::Ecdf => ecdf(p, area, spec, f, notes),
        PlotKind::Contour => contour(p, area, spec, f, notes),
        PlotKind::DivergingBar => diverging(p, area, spec, f, notes),
        PlotKind::Pyramid => pyramid(p, area, spec, f, notes),
        PlotKind::Marimekko => marimekko(p, area, spec, f, notes),
        PlotKind::Sunburst => sunburst(p, area, spec, f, notes),
        PlotKind::Icicle => icicle(p, area, spec, f, notes),
        PlotKind::Tree => tree(p, area, spec, f, notes),
        PlotKind::PolarArea => polar(p, area, spec, f, notes),
        PlotKind::Slope | PlotKind::Bump => slope(p, area, spec, f, notes),
        PlotKind::Calendar => calendar(p, area, spec, f, notes),
        PlotKind::Gantt => gantt(p, area, spec, f, notes),
        _ => horizon(p, area, spec, f, notes),
    }
}

/// The normal value under which a share `p` lies (Acklam's approximation).
fn normal_at(p: f64) -> f64 {
    let tail = |q: f64| {
        (((((-7.784_894_002_430_293e-3 * q - 0.322_396_458_041_136_4) * q - 2.400_758_277_161_838) * q - 2.549_732_539_343_734) * q
            + 4.374_664_141_464_968)
            * q
            + 2.938_163_982_698_783)
            / ((((7.784_695_709_041_462e-3 * q + 0.322_467_129_070_039_8) * q + 2.445_134_137_142_996) * q + 3.754_408_661_907_416) * q
                + 1.0)
    };
    if p < 0.024_25 {
        return tail((-2.0 * p.max(1e-300).ln()).sqrt());
    }
    if p > 1.0 - 0.024_25 {
        return -tail((-2.0 * (1.0 - p).max(1e-300).ln()).sqrt());
    }
    let q = p - 0.5;
    let r = q * q;
    (((((-39.696_830_286_653_76 * r + 220.946_098_424_520_5) * r - 275.928_510_446_968_7) * r + 138.357_751_867_269) * r
        - 30.664_798_066_147_16)
        * r
        + 2.506_628_277_459_239)
        * q
        / (((((-54.476_098_798_224_06 * r + 161.585_836_858_040_9) * r - 155.698_979_859_886_6) * r + 66.801_311_887_719_72) * r
            - 13.280_681_552_885_72)
            * r
            + 1.0)
}

fn qq(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = grouped(f, &f.x, notes);
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let area = if groups.len() > 1 { legend(p, area, &names) } else { area };
    let (lo, hi) = stats::range(groups.iter().flat_map(|g| g.1.iter().copied())).ok_or_else(|| none_left("a number"))?;
    let most = groups.iter().map(|g| g.1.len()).max().unwrap_or(1) as f64;
    let reach = -normal_at(0.5 / most) + 0.2;
    let (_, xs, ys) = p.axes(area, Axis::Num(-reach, reach), Axis::Num(lo, hi), "normal quantiles", spec.x.as_deref().unwrap_or(""));
    let ink = p.ink();
    for (g, (_, mut v)) in groups.into_iter().enumerate() {
        let sorted = stats::sort(&mut v).to_vec();
        let n = sorted.len();
        if n < 2 {
            continue;
        }
        // The line through the quartiles, as R draws it.
        let (q1, q3) = (stats::quantile_sorted(&sorted, 0.25), stats::quantile_sorted(&sorted, 0.75));
        let m = (q3 - q1) / (2.0 * 0.674_489_75);
        let b = (q1 + q3) / 2.0;
        let y = |x: f64| ys.at((m * x + b).clamp(ys.lo, ys.hi));
        let col = p.cat(g);
        p.line((xs.at(-reach), y(-reach)), (xs.at(reach), y(reach)), alpha(ink, 150), 1.1);
        let step = n.div_ceil(3000);
        for (i, v) in sorted.iter().enumerate().step_by(step) {
            p.circle((xs.at(normal_at((i as f64 + 0.5) / n as f64)), ys.at(*v)), p.pt(2.4), alpha(col, 200), None);
        }
    }
    Ok(())
}

fn ecdf(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = grouped(f, &f.x, notes);
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let area = if groups.len() > 1 { legend(p, area, &names) } else { area };
    let (lo, hi) = stats::range(groups.iter().flat_map(|g| g.1.iter().copied())).ok_or_else(|| none_left("a number"))?;
    let (_, xs, ys) = p.axes(area, Axis::Num(lo, hi), Axis::Num(0.0, 100.0), spec.x.as_deref().unwrap_or(""), "% at or below");
    for (g, (_, mut v)) in groups.into_iter().enumerate() {
        let sorted = stats::sort(&mut v);
        let n = sorted.len() as f64;
        let mut pts: Vec<Pt> = vec![(xs.at(lo), ys.at(0.0))];
        let mut under = 0.0;
        let step = sorted.len().div_ceil(4000).max(1);
        for (i, x) in sorted.iter().enumerate().step_by(step) {
            pts.push((xs.at(*x), ys.at(under)));
            under = (i + 1) as f64 / n * 100.0;
            pts.push((xs.at(*x), ys.at(under)));
        }
        pts.push((xs.at(hi), ys.at(100.0)));
        p.polyline(&pts, p.cat(g), 1.6);
    }
    Ok(())
}

/// Bands of how thickly the points lie, by a smoothed grid of their counts.
fn contour(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let pairs: Vec<(f64, f64)> = f.x.iter().zip(&f.y).filter_map(|(a, b)| Some((a.num()?, b.num()?))).collect();
    notes.skipped += f.rows - pairs.len();
    let (xl, xh) = stats::range(pairs.iter().map(|p| p.0)).ok_or_else(|| none_left("both numbers"))?;
    let (yl, yh) = stats::range(pairs.iter().map(|p| p.1)).unwrap_or((0.0, 1.0));
    let (px, py) = ((xh - xl) * 0.08, (yh - yl) * 0.08);
    let (plot, xs, ys) = p.axes(
        area,
        Axis::Num(xl - px, xh + px),
        Axis::Num(yl - py, yh + py),
        spec.x.as_deref().unwrap_or(""),
        spec.y.as_deref().unwrap_or(""),
    );
    const N: usize = 72;
    let mut grid = vec![0.0f64; N * N];
    for (x, y) in &pairs {
        let gx = ((xs.at(*x) - plot.left()) / plot.width() * N as f32) as usize;
        let gy = ((ys.at(*y) - plot.top()) / plot.height() * N as f32) as usize;
        grid[gy.min(N - 1) * N + gx.min(N - 1)] += 1.0;
    }
    // Smoothed by a bell as wide as Scott's rule has it.
    let sigma = (N as f64 * 0.22 * (pairs.len() as f64).powf(-1.0 / 6.0)).clamp(1.2, 10.0);
    let bell: Vec<f64> = (-24i32..=24).map(|d| (-f64::from(d * d) / (2.0 * sigma * sigma)).exp()).collect();
    for across in [true, false] {
        let from = grid.clone();
        for r in 0..N {
            for c in 0..N {
                let mut sum = 0.0;
                for (k, w) in bell.iter().enumerate() {
                    let at = (if across { c } else { r }) as i64 + k as i64 - 24;
                    if (0..N as i64).contains(&at) {
                        sum += w * if across { from[r * N + at as usize] } else { from[at as usize * N + c] };
                    }
                }
                grid[r * N + c] = sum;
            }
        }
    }
    let top = grid.iter().copied().fold(0.0, f64::max).max(1e-12);
    let (cw, ch) = (plot.width() / N as f32, plot.height() / N as f32);
    let at = |c: usize, r: usize| (plot.left() + (c as f32 + 0.5) * cw, plot.top() + (r as f32 + 0.5) * ch);
    let ground = p.ground();
    for band in 1..=9 {
        let level = f64::from(band) / 10.0 * top;
        let fill = alpha(p.seq(f64::from(band) / 9.0), 235);
        for r in 0..N - 1 {
            for c in 0..N - 1 {
                // Marching squares: the part of the cell over the level.
                let corner = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)];
                let v = corner.map(|(c, r)| grid[r * N + c]);
                if v.iter().all(|v| *v < level) {
                    continue;
                }
                let mut pts: Vec<Pt> = Vec::with_capacity(6);
                let mut edge: Vec<Pt> = Vec::new();
                for k in 0..4 {
                    let (a, b) = (at(corner[k].0, corner[k].1), at(corner[(k + 1) % 4].0, corner[(k + 1) % 4].1));
                    let (va, vb) = (v[k], v[(k + 1) % 4]);
                    if va >= level {
                        pts.push(a);
                    }
                    if (va >= level) != (vb >= level) {
                        let t = ((level - va) / (vb - va)) as f32;
                        let q = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                        pts.push(q);
                        edge.push(q);
                    }
                }
                p.polygon(&pts, fill, Some((fill, 0.4)));
                if let [a, b] = edge.as_slice() {
                    p.line(*a, *b, alpha(ground, 160), 0.6);
                }
            }
        }
    }
    Ok(())
}

/// Bars either side of nought, or of the mean where nothing is below nought.
fn diverging(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mean = if spec.stat == Stat::Count { Stat::Mean } else { spec.stat };
    let m = ranked(&PlotSpec { stat: mean, ..spec.clone() }, f, notes)?;
    let below = m.iter().any(|c| c.1 < 0.0);
    let base = if below { 0.0 } else { m.iter().map(|c| c.1).sum::<f64>() / m.len() as f64 };
    let (lo, hi) = m.iter().fold((0.0f64, 0.0f64), |a, c| (a.0.min(c.1 - base), a.1.max(c.1 - base)));
    let most = hi.max(-lo).max(1e-12) * 1.18;
    let name = if below { mean_name(spec, mean) } else { format!("{} from their mean ({})", mean_name(spec, mean), stats::short(base)) };
    let (plot, xs, _) = p.axes(area, Axis::Num(-most, most), Axis::Cats(vec![String::new()]), &name, "");
    let each = plot.height() / m.len() as f32;
    let ink = p.ink();
    for (k, (n, v)) in m.iter().enumerate() {
        let cy = plot.top() + each * (k as f32 + 0.5);
        let d = v - base;
        let col = if d < 0.0 { Rgba::rgb(0xD6, 0x60, 0x4D) } else { Rgba::rgb(0x43, 0x93, 0xC3) };
        let (x0, x1) = (xs.at(0.0), xs.at(d));
        p.rect_xywh(x0, cy - each * 0.38, x1 - x0, each * 0.76, col);
        if each > p.pt(8.0) {
            // The name on the empty side, the value at the bar's end.
            let (side, way) = if d < 0.0 { (Align::Left, 1.0) } else { (Align::Right, -1.0) };
            let t = p.fit(n, p.pt(8.0), plot.width() * 0.45, false);
            p.text(x0 + way * p.pt(4.0), cy, &t, 8.0, ink, side, false);
            let end = if d < 0.0 { Align::Right } else { Align::Left };
            p.text(x1 - way * p.pt(3.0), cy, &stats::short(d), 7.5, p.dim(), end, false);
        }
    }
    p.line((xs.at(0.0), plot.top()), (xs.at(0.0), plot.bottom()), ink, 1.0);
    Ok(())
}

fn mean_name(spec: &PlotSpec, stat: Stat) -> String {
    spec.value.as_ref().map_or_else(|| "count".into(), |v| format!("{} of {v}", stat.name()))
}

/// The measure of each category of `x` (in order) in each of the largest groups.
struct Matrix {
    cats: Vec<String>,
    groups: Vec<String>,
    /// By category, then group; none where it has no rows.
    v: Vec<Vec<Option<f64>>>,
}

fn matrix(f: &Frame, value: &[Cell], stat: Stat, most: usize, notes: &mut PlotNotes) -> Result<Matrix, String> {
    let mut xs = stats::categories(&f.x);
    // Numbers in their order, texts as they come (ages 0-4, 5-9 …, by the number they begin with).
    let first = |t: &str| {
        t.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .find(|p| !p.is_empty())
            .and_then(|p| p.split('-').find(|q| !q.is_empty())?.parse::<f64>().ok())
    };
    if xs.iter().all(|c| first(&c.0).is_some()) {
        xs.sort_by(|a, b| first(&a.0).unwrap_or(0.0).total_cmp(&first(&b.0).unwrap_or(0.0)));
    }
    if xs.len() > most {
        notes.gathered += xs.len() - most;
        xs.truncate(most);
    }
    let mut gs = stats::categories(&f.group);
    if gs.len() > 12 {
        gs.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
        notes.gathered += gs.len() - 12;
        gs.truncate(12);
    }
    if xs.is_empty() || gs.is_empty() {
        return Err(none_left("a category"));
    }
    let v = xs
        .iter()
        .map(|(_, rows)| {
            gs.iter()
                .map(|(_, of)| {
                    let both = rows.iter().filter(|r| of.binary_search(r).is_ok());
                    if value.is_empty() {
                        let n = both.count();
                        return (n > 0).then_some(n as f64);
                    }
                    let mut v: Vec<f64> = both.filter_map(|r| value.get(*r).and_then(Cell::num)).collect();
                    if v.is_empty() { None } else { stat.of(&mut v) }
                })
                .collect()
        })
        .collect();
    Ok(Matrix { cats: xs.into_iter().map(|c| c.0).collect(), groups: gs.into_iter().map(|g| g.0).collect(), v })
}

/// The statistic a sum of parts takes: the sum, where none is asked for.
fn part(spec: &PlotSpec) -> Stat {
    if spec.stat == Stat::Count { Stat::Sum } else { spec.stat }
}

fn pyramid(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let m = matrix(f, if spec.value.is_some() { &f.value } else { &[] }, part(spec), 40, notes)?;
    if m.groups.len() < 2 {
        return Err("a pyramid needs two groups, such as men and women".into());
    }
    let area = legend(p, area, &m.groups[..2]);
    let hi = m.v.iter().flat_map(|r| r.iter().take(2)).flatten().copied().fold(0.0, f64::max) * 1.06;
    let mid = (area.left() + area.right()) / 2.0;
    let gutter = m.cats.iter().map(|c| p.width(c, 8.0, false)).fold(p.pt(16.0), f32::max).min(area.width() * 0.25) + p.pt(8.0);
    let half = area.width() / 2.0 - gutter / 2.0 - p.pt(4.0);
    let bottom = area.bottom() - p.pt(26.0);
    let each = (bottom - area.top()) / m.cats.len() as f32;
    let (dim, ink, grid) = (p.dim(), p.ink(), p.grid());
    for t in stats::ticks(0.0, hi, 3) {
        let w = half * (t / hi) as f32;
        for side in [-1.0, 1.0] {
            let x = mid + side * (gutter / 2.0 + w);
            p.line((x, area.top()), (x, bottom), grid, 0.7);
            p.text(x, bottom + p.pt(8.0), &stats::short(t), 8.0, dim, Align::Center, false);
        }
    }
    // The first (youngest) at the foot.
    for (k, (name, row)) in m.cats.iter().zip(&m.v).enumerate() {
        let cy = bottom - each * (k as f32 + 0.5);
        for (g, side) in [(0, -1.0f32), (1, 1.0)] {
            let w = half * (row[g].unwrap_or(0.0).max(0.0) / hi) as f32;
            p.rect_xywh(mid + side * gutter / 2.0, cy - each * 0.42, side * w, each * 0.84, p.cat(g));
        }
        if each > p.pt(7.0) {
            p.text(mid, cy, &p.fit(name, p.pt(8.0), gutter, false), 8.0, ink, Align::Center, false);
        }
    }
    p.text(mid, area.bottom() - p.pt(5.0), &measure_name(spec), 9.0, ink, Align::Center, false);
    Ok(())
}

fn marimekko(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let mut m = matrix(f, if spec.value.is_some() { &f.value } else { &[] }, part(spec), 200, notes)?;
    // The widest first.
    let sum = |r: &[Option<f64>]| r.iter().flatten().map(|v| v.max(0.0)).sum::<f64>();
    let mut order: Vec<usize> = (0..m.cats.len()).filter(|i| sum(&m.v[*i]) > 0.0).collect();
    order.sort_by(|a, b| sum(&m.v[*b]).total_cmp(&sum(&m.v[*a])));
    if order.len() > 16 {
        notes.gathered += order.len() - 16;
        order.truncate(16);
    }
    m.v = order.iter().map(|i| m.v[*i].clone()).collect();
    m.cats = order.iter().map(|i| m.cats[*i].clone()).collect();
    let total: f64 = m.v.iter().map(|r| sum(r)).sum();
    if total <= 0.0 {
        return Err(none_left("a positive value"));
    }
    let area = legend(p, area, &m.groups);
    let (top, bottom, left) = (area.top() + p.pt(2.0), area.bottom() - p.pt(26.0), area.left() + p.pt(28.0));
    let wide = area.right() - left - p.pt(4.0);
    let (dim, ink, ground) = (p.dim(), p.ink(), p.ground());
    for t in 0..=4 {
        let y = bottom - (bottom - top) * t as f32 / 4.0;
        p.text(left - p.pt(4.0), y, &format!("{}%", t * 25), 8.0, dim, Align::Right, false);
    }
    let mut x = left;
    for (name, row) in m.cats.iter().zip(&m.v) {
        let all = sum(row);
        let w = wide * (all / total) as f32;
        let mut y = bottom;
        for (g, v) in row.iter().enumerate() {
            let h = (bottom - top) * (v.unwrap_or(0.0).max(0.0) / all) as f32;
            p.rect_xywh(x + p.pt(0.7), y - h + p.pt(0.7), (w - p.pt(1.4)).max(0.5), (h - p.pt(0.7)).max(0.0), p.cat(g));
            if w > p.pt(26.0) && h > p.pt(12.0) {
                let t = format!("{:.0}%", v.unwrap_or(0.0).max(0.0) / all * 100.0);
                p.text(x + w / 2.0, y - h / 2.0, &t, 7.5, on(p.cat(g), ground), Align::Center, false);
            }
            y -= h;
        }
        if w > p.pt(14.0) {
            p.text(x + w / 2.0, bottom + p.pt(8.0), &p.fit(name, p.pt(8.0), w, false), 8.0, dim, Align::Center, false);
        }
        x += w;
    }
    p.text(left + wide / 2.0, area.bottom() - p.pt(5.0), spec.x.as_deref().unwrap_or(""), 9.0, ink, Align::Center, false);
    Ok(())
}

/// White on a dark colour, dark on a light one.
fn on(c: Rgba, _ground: Rgba) -> Rgba {
    let l = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if l > 160.0 { Rgba::rgb(0x22, 0x22, 0x22) } else { Rgba::rgb(0xFF, 0xFF, 0xFF) }
}

/// The groups, each with its parts, only what is above nought.
fn parts(spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(Vec<(String, f64, Vec<(String, f64)>)>, f64), String> {
    let mut out: Vec<(String, f64, Vec<(String, f64)>)> = nested(spec, f, notes)?
        .into_iter()
        .map(|(g, m)| {
            let m: Vec<(String, f64)> = m.into_iter().filter(|c| c.1 > 0.0).collect();
            (g, m.iter().map(|c| c.1).sum(), m)
        })
        .collect();
    out.retain(|g| g.1 > 0.0);
    let total = out.iter().map(|g| g.1).sum::<f64>();
    if total <= 0.0 { Err(none_left("a positive value")) } else { Ok((out, total)) }
}

fn sunburst(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let (groups, total) = parts(spec, f, notes)?;
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let r = area.width().min(area.height()) / 2.0 - p.pt(3.0);
    let (r0, r1) = (r * 0.28, r * 0.62);
    let (ground, white, ink) = (p.ground(), Rgba::rgb(0xFF, 0xFF, 0xFF), p.ink());
    let tau = std::f32::consts::TAU;
    let mut a = 0.0f32;
    for (g, (name, v, items)) in groups.iter().enumerate() {
        let turn = tau * (v / total) as f32;
        let col = p.cat(g);
        p.sector(c, r0, r1, a, a + turn, col, Some((ground, 1.0)));
        ring_text(p, c, (r0 + r1) / 2.0, a, turn, r1 - r0, name, on(col, ground), true);
        let mut b = a;
        for (k, (n, w)) in items.iter().enumerate() {
            let part = tau * (w / total) as f32;
            let shade = mix(col, white, 0.25 + 0.12 * (k % 4) as f32);
            p.sector(c, r1, r, b, b + part, shade, Some((ground, 0.8)));
            ring_text(p, c, (r1 + r) / 2.0, b, part, r - r1, n, on(shade, ground), false);
            b += part;
        }
        a += turn;
    }
    p.text(c.0, c.1 - p.pt(5.0), &stats::short(total), 12.0, ink, Align::Center, true);
    let under = p.fit(&measure_name(spec), p.pt(7.5), r0 * 1.7, false);
    p.text(c.0, c.1 + p.pt(8.0), &under, 7.5, p.dim(), Align::Center, false);
    Ok(())
}

/// A name in the middle of a sector, where it is wide and deep enough for it.
#[expect(clippy::too_many_arguments, reason = "a sector is its centre, radius, angle, turn and depth")]
fn ring_text(p: &mut Pen, c: Pt, r: f32, a: f32, turn: f32, deep: f32, t: &str, color: Rgba, bold: bool) {
    let mid = a + turn / 2.0;
    let wide = (turn * r).min(r * 1.6);
    if wide < p.pt(14.0) || t.is_empty() {
        return;
    }
    // Upright, so it has the arc's length near the top and foot, the ring's depth at the sides.
    let room = (wide * mid.cos().abs()).max(deep * mid.sin().abs()).min(wide.max(deep)) - p.pt(3.0);
    if room > p.pt(16.0) {
        let shown = p.fit(t, p.pt(7.5), room, bold);
        if shown.chars().count() > 2 || t.chars().count() < 3 {
            p.text(c.0 + r * mid.sin(), c.1 - r * mid.cos(), &shown, 7.5, color, Align::Center, bold);
        }
    }
}

fn icicle(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let (groups, total) = parts(spec, f, notes)?;
    let (ground, white) = (p.ground(), Rgba::rgb(0xFF, 0xFF, 0xFF));
    let w = area.width() / 3.0;
    let cell = |p: &mut Pen, x: f32, y: f32, h: f32, col: Rgba, name: &str, v: f64| {
        p.rect_xywh(x + p.pt(0.5), y + p.pt(0.5), w - p.pt(1.0), (h - p.pt(1.0)).max(0.4), col);
        if h > p.pt(10.0) {
            let color = on(col, ground);
            let value = stats::short(v);
            let room = w - p.pt(14.0) - p.width(&value, 7.5, false);
            p.text(x + p.pt(5.0), y + (h / 2.0).min(p.pt(9.0)), &p.fit(name, p.pt(8.0), room, false), 8.0, color, Align::Left, false);
            p.text(x + w - p.pt(4.0), y + (h / 2.0).min(p.pt(9.0)), &value, 7.5, color, Align::Right, false);
        }
    };
    let root = mix(p.dim(), white, 0.55);
    cell(p, area.left(), area.top(), area.height(), root, &measure_name(spec), total);
    let mut y = area.top();
    for (g, (name, v, items)) in groups.iter().enumerate() {
        let h = area.height() * (v / total) as f32;
        let col = p.cat(g);
        cell(p, area.left() + w, y, h, col, name, *v);
        let mut z = y;
        for (k, (n, u)) in items.iter().enumerate() {
            let part = area.height() * (u / total) as f32;
            cell(p, area.left() + 2.0 * w, z, part, mix(col, white, 0.25 + 0.12 * (k % 4) as f32), n, *u);
            z += part;
        }
        y += h;
    }
    Ok(())
}

fn tree(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let (groups, total) = parts(spec, f, notes)?;
    let leaves: usize = groups.iter().map(|g| g.2.len()).sum();
    let gap = area.height() / leaves.max(1) as f32;
    let (x0, x1, x2) = (area.left() + p.pt(8.0), area.left() + area.width() * 0.34, area.left() + area.width() * 0.68);
    let mid = (area.top() + area.bottom()) / 2.0;
    let (ink, dim) = (p.ink(), p.dim());
    let (least, more) = (p.pt(2.0), p.pt(7.0));
    let size = |v: f64| least + more * (v / total).sqrt() as f32;
    // A link that leaves and arrives level.
    let link = |p: &mut Pen, a: Pt, b: Pt, col: Rgba| {
        let m = (a.0 + b.0) / 2.0;
        let pts: Vec<Pt> = (0..=20)
            .map(|i| i as f32 / 20.0)
            .map(|t| {
                let u = 1.0 - t;
                let at = |q0: f32, q1: f32, q2: f32, q3: f32| u * u * u * q0 + 3.0 * u * u * t * q1 + 3.0 * u * t * t * q2 + t * t * t * q3;
                (at(a.0, m, m, b.0), at(a.1, a.1, b.1, b.1))
            })
            .collect();
        p.polyline(&pts, col, 1.0);
    };
    let mut y = area.top();
    for (g, (name, v, items)) in groups.iter().enumerate() {
        let col = p.cat(g);
        let at = (x1, y + gap * items.len() as f32 / 2.0);
        link(p, (x0, mid), at, alpha(col, 150));
        for (k, (n, u)) in items.iter().enumerate() {
            let q = (x2, y + gap * (k as f32 + 0.5));
            link(p, at, q, alpha(col, 110));
            p.circle(q, size(*u).min(gap * 0.45), alpha(col, 200), None);
            if gap > p.pt(7.0) {
                let t = p.fit(&format!("{n}  {}", stats::short(*u)), p.pt(8.0), area.right() - x2 - p.pt(12.0), false);
                p.text(q.0 + p.pt(9.0), q.1, &t, 8.0, dim, Align::Left, false);
            }
        }
        p.circle(at, size(*v), col, None);
        if !name.is_empty() {
            let t = p.fit(name, p.pt(8.5), x1 - x0 - p.pt(24.0), true);
            p.text(at.0 - size(*v) - p.pt(3.0), at.1 - p.pt(7.0), &t, 8.5, ink, Align::Right, true);
        }
        y += gap * items.len() as f32;
    }
    p.circle((x0, mid), p.pt(5.0), ink, None);
    Ok(())
}

fn polar(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let value: &[Cell] = if spec.value.is_some() { &f.value } else { &[] };
    let one = f.group.is_empty();
    let m = if one {
        let all = Frame {
            group: vec![Cell::Text(String::new()); f.rows],
            x: f.x.clone(),
            value: f.value.clone(),
            y: Vec::new(),
            size: Vec::new(),
            label: Vec::new(),
            source: Vec::new(),
            target: Vec::new(),
            fields: Vec::new(),
            place: Vec::new(),
            ..*f
        };
        matrix(&all, value, part(spec), 36, notes)?
    } else {
        matrix(f, value, part(spec), 36, notes)?
    };
    let area = if one { area } else { legend(p, area, &m.groups) };
    let c = ((area.left() + area.right()) / 2.0, (area.top() + area.bottom()) / 2.0);
    let r = area.width().min(area.height()) / 2.0 - p.pt(16.0);
    let most = m.v.iter().map(|r| r.iter().flatten().map(|v| v.max(0.0)).sum::<f64>()).fold(0.0, f64::max);
    if most <= 0.0 {
        return Err(none_left("a positive value"));
    }
    let (dim, ground, grid) = (p.dim(), p.ground(), p.grid());
    let turn = std::f32::consts::TAU / m.cats.len() as f32;
    // By area: the radius grows with the root.
    let at = |v: f64| r * (v / most).sqrt() as f32;
    for t in stats::ticks(0.0, most, 3).into_iter().filter(|t| *t > 0.0) {
        p.circle(c, at(t), Rgba::new(0, 0, 0, 0), Some((mix(grid, dim, 0.3), 0.7)));
        p.text(c.0, c.1 - at(t), &stats::short(t), 7.0, dim, Align::Center, false);
    }
    for (k, (name, row)) in m.cats.iter().zip(&m.v).enumerate() {
        let a = turn * (k as f32 - 0.5);
        let mut base = 0.0;
        for (g, v) in row.iter().enumerate() {
            let v = v.unwrap_or(0.0).max(0.0);
            let col = if one { p.cat(k) } else { p.cat(g) };
            if v > 0.0 {
                p.sector(c, at(base), at(base + v), a + turn * 0.03, a + turn * 0.97, col, Some((ground, 0.6)));
            }
            base += v;
        }
        let mid = turn * k as f32;
        let q = (c.0 + (r + p.pt(8.0)) * mid.sin(), c.1 - (r + p.pt(8.0)) * mid.cos());
        let side = if mid.sin().abs() < 0.2 {
            Align::Center
        } else if mid.sin() > 0.0 {
            Align::Left
        } else {
            Align::Right
        };
        p.text(q.0, q.1, &p.fit(name, p.pt(8.0), p.pt(70.0), false), 8.0, dim, side, false);
    }
    Ok(())
}

/// Lines between the categories across: each group's value, or its rank.
fn slope(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let stat = if spec.stat == Stat::Count { Stat::Sum } else { spec.stat };
    let mut m = matrix(f, &f.y, stat, 24, notes)?;
    if m.cats.len() < 2 {
        return Err("two places across are needed at least, such as two years".into());
    }
    let ranks = spec.kind == PlotKind::Bump;
    let n = m.groups.len();
    if ranks {
        for row in &mut m.v {
            let mut order: Vec<usize> = (0..n).filter(|g| row[*g].is_some()).collect();
            order.sort_by(|a, b| row[*b].unwrap_or(0.0).total_cmp(&row[*a].unwrap_or(0.0)));
            for (rank, g) in order.into_iter().enumerate() {
                row[g] = Some(rank as f64 + 1.0);
            }
        }
    }
    let (lo, hi) = stats::range(m.v.iter().flatten().flatten().copied()).ok_or_else(|| none_left("a number"))?;
    let label = m.groups.iter().map(|g| p.width(g, 8.0, false)).fold(0.0, f32::max).min(area.width() * 0.24)
        + p.pt(if ranks { 14.0 } else { 40.0 });
    let (left, right) = (area.left() + label, area.right() - label);
    let (top, bottom) = (area.top() + p.pt(20.0), area.bottom() - p.pt(10.0));
    let x = |k: usize| left + (right - left) * k as f32 / (m.cats.len() - 1) as f32;
    let y = |v: f64| {
        if ranks {
            top + (bottom - top) * ((v - 1.0) / (n.max(2) - 1) as f64) as f32
        } else {
            bottom - (bottom - top) * ((v - lo) / (hi - lo).max(1e-12)) as f32
        }
    };
    let (dim, ink, grid) = (p.dim(), p.ink(), p.grid());
    let every = ((p.pt(34.0) * m.cats.len() as f32 / (right - left)).ceil() as usize).max(1);
    for (k, c) in m.cats.iter().enumerate() {
        p.line((x(k), top - p.pt(6.0)), (x(k), bottom), grid, 0.9);
        if k % every == 0 || k + 1 == m.cats.len() {
            p.text(x(k), area.top() + p.pt(6.0), c, 8.5, ink, Align::Center, true);
        }
    }
    let mut ends: [Vec<(f32, usize)>; 2] = [Vec::new(), Vec::new()];
    for g in 0..n {
        let col = p.cat(g);
        let pts: Vec<(usize, Pt)> = m.v.iter().enumerate().filter_map(|(k, r)| r[g].map(|v| (k, (x(k), y(v))))).collect();
        p.polyline(&pts.iter().map(|q| q.1).collect::<Vec<_>>(), alpha(col, 220), if ranks { 3.0 } else { 1.8 });
        for (k, q) in &pts {
            p.circle(*q, p.pt(if ranks { 6.0 } else { 2.8 }), col, None);
            if ranks && let Some(v) = m.v[*k][g] {
                p.text(q.0, q.1, &format!("{v:.0}"), 7.5, on(col, ink), Align::Center, true);
            }
        }
        if let (Some(a), Some(b)) = (pts.first().filter(|q| q.0 == 0), pts.last().filter(|q| q.0 + 1 == m.cats.len())) {
            ends[0].push((a.1.1, g));
            ends[1].push((b.1.1, g));
        }
    }
    // Names at both ends, pushed apart where they would lie on each other.
    for (side, list) in ends.iter_mut().enumerate() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut last = f32::MIN;
        for (q, g) in list.iter() {
            let at = q.max(last + p.pt(9.5));
            last = at;
            let row = if side == 0 { 0 } else { m.cats.len() - 1 };
            let value = m.v[row][*g].filter(|_| !ranks).map_or(String::new(), stats::short);
            let name = p.fit(&m.groups[*g], p.pt(8.0), label - p.pt(if ranks { 12.0 } else { 38.0 }), false);
            let off = p.pt(if ranks { 10.0 } else { 6.0 });
            if side == 0 {
                p.text(left - off, at, format!("{name}  {value}").trim_end(), 8.0, dim, Align::Right, false);
            } else {
                p.text(right + off, at, format!("{value}  {name}").trim_start(), 8.0, dim, Align::Left, false);
            }
        }
    }
    Ok(())
}

fn calendar(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let stat = part(spec);
    let mut days: std::collections::BTreeMap<i64, Vec<f64>> = std::collections::BTreeMap::new();
    for r in 0..f.rows {
        let day = match f.x.get(r) {
            Some(Cell::Num(n)) if f.x_dates => Some(n.floor() as i64),
            Some(Cell::Text(t)) => super::draw::day_of(t),
            _ => None,
        };
        let v = if spec.value.is_some() { f.value.get(r).and_then(Cell::num) } else { Some(1.0) };
        match day.zip(v) {
            Some((d, v)) => days.entry(d).or_default().push(v),
            None => notes.skipped += 1,
        }
    }
    let v: std::collections::BTreeMap<i64, f64> = days.into_iter().filter_map(|(d, mut v)| stat.of(&mut v).map(|s| (d, s))).collect();
    let (Some(first), Some(last)) = (v.keys().next(), v.keys().last()) else { return Err(none_left("a date")) };
    let year = |d: i64| super::draw::ymd(d as f64).0;
    let (y0, y1) = (year(*first), year(*last));
    // The last six years.
    let from = y0.max(y1 - 5);
    notes.gathered += v.keys().filter(|d| year(**d) < from).count();
    let (lo, hi) = stats::range(v.values().copied()).unwrap_or((0.0, 1.0));
    let rows = (y1 - from + 1) as f32;
    let foot = p.pt(16.0);
    let tall = (area.height() - foot) / rows;
    let cell = ((area.width() - p.pt(34.0)) / 54.0).min((tall - p.pt(16.0)) / 7.0);
    let (dim, ink) = (p.dim(), p.ink());
    let none = p.panel();
    for y in from..=y1 {
        let top = area.top() + tall * (y - from) as f32 + p.pt(12.0);
        let left = area.left() + p.pt(32.0);
        p.text(area.left(), top + cell * 3.5, &y.to_string(), 9.0, ink, Align::Left, true);
        let start = super::draw::days_of(y, 1, 1) as i64;
        let end = super::draw::days_of(y + 1, 1, 1) as i64;
        // Monday first: 1 January 1970 was a Thursday.
        let weekday = |d: i64| (d + 3).rem_euclid(7);
        let mut month = 0;
        for d in start..end {
            let week = (d - start + weekday(start)) / 7;
            let (x, q) = (left + cell * week as f32, top + cell * weekday(d) as f32);
            let col = v.get(&d).map_or(none, |v| p.seq(1.0 - (v - lo) / (hi - lo).max(1e-12)));
            p.rect_xywh(x + cell * 0.06, q + cell * 0.06, cell * 0.88, cell * 0.88, col);
            let (_, m, day) = super::draw::ymd(d as f64);
            if day == 1 && m != month {
                month = m;
                if cell * 4.3 > p.pt(14.0) {
                    p.text(x + cell * 0.5, top - p.pt(6.0), &format!("{m:02}"), 7.0, dim, Align::Left, false);
                }
            }
        }
    }
    scale(p, area, lo, hi, true);
    Ok(())
}

/// Tasks as bars from the day each starts to the day it ends, in the order they are given, as far
/// as they are done filled; one that ends as it starts a diamond.
fn gantt(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let day = |c: Option<&Cell>, dates: bool| match c {
        Some(Cell::Num(n)) if dates => Some(n.floor()),
        Some(Cell::Text(t)) => super::draw::day_of(t).map(|d| d as f64),
        _ => None,
    };
    struct Bar {
        name: String,
        from: f64,
        to: f64,
        group: String,
        done: Option<f64>,
    }
    let mut bars = Vec::new();
    for r in 0..f.rows {
        let (a, b) = (day(f.x.get(r), f.x_dates), day(f.y.get(r), f.y_dates));
        let (Some(a), Some(b)) = (a.or(b), b.or(a)) else {
            notes.skipped += 1;
            continue;
        };
        if bars.len() >= spec.most {
            notes.gathered += 1;
            continue;
        }
        bars.push(Bar {
            name: f.label.get(r).and_then(Cell::text).unwrap_or_default(),
            from: a.min(b),
            to: a.max(b),
            group: f.group.get(r).and_then(Cell::text).unwrap_or_default(),
            done: f.value.get(r).and_then(Cell::num).map(|v| (v / 100.0).clamp(0.0, 1.0)),
        });
    }
    let first = bars.iter().map(|b| b.from).fold(f64::INFINITY, f64::min);
    let last = bars.iter().map(|b| b.to).fold(f64::NEG_INFINITY, f64::max) + 1.0;
    if bars.is_empty() {
        return Err(none_left("a day it starts and one it ends"));
    }
    let mut groups: Vec<String> = Vec::new();
    for b in &bars {
        if !b.group.is_empty() && !groups.contains(&b.group) {
            groups.push(b.group.clone());
        }
    }
    let area = legend(p, area, &groups);
    let (dim, ink, grid) = (p.dim(), p.ink(), p.grid());
    let names = bars.iter().map(|b| p.width(&b.name, 8.5, false)).fold(0.0, f32::max).min(area.width() * 0.38) + p.pt(8.0);
    let (left, right) = (area.left() + names, area.right() - p.pt(6.0));
    let (top, bottom) = (area.top() + p.pt(4.0), area.bottom() - p.pt(16.0));
    let tall = ((bottom - top) / bars.len() as f32).min(p.pt(30.0));
    let foot = top + tall * bars.len() as f32;
    let x = |d: f64| left + (right - left) * ((d - first) / (last - first)) as f32;
    let mut free = f32::NEG_INFINITY;
    for (d, t) in super::draw::date_ticks(first, last) {
        p.line((x(d), top), (x(d), foot), grid, 0.8);
        let w = p.width(&t, 8.0, false);
        let at = x(d).clamp(left + w / 2.0, right - w / 2.0);
        if at - w / 2.0 > free {
            p.text(at, foot + p.pt(9.0), &t, 8.0, dim, Align::Center, false);
            free = at + w / 2.0 + p.pt(6.0);
        }
    }
    for (i, b) in bars.iter().enumerate() {
        let mid = top + tall * (i as f32 + 0.5);
        let c = p.cat(groups.iter().position(|g| *g == b.group).unwrap_or(0));
        let name = p.fit(&b.name, p.pt(8.5), names - p.pt(8.0), false);
        p.text(left - p.pt(6.0), mid, &name, 8.5, ink, Align::Right, false);
        let h = (tall * 0.62).min(p.pt(15.0));
        if b.from == b.to {
            let (cx, r) = ((x(b.from) + x(b.from + 1.0)) / 2.0, h * 0.55);
            p.polygon(&[(cx, mid - r), (cx + r, mid), (cx, mid + r), (cx - r, mid)], ink, None);
            continue;
        }
        let (x0, x1) = (x(b.from), x(b.to + 1.0));
        match b.done {
            Some(done) => {
                let ground = p.ground();
                p.rect_xywh(x0, mid - h / 2.0, x1 - x0, h, mix(ground, c, 0.35));
                p.rect_xywh(x0, mid - h / 2.0, (x1 - x0) * done as f32, h, c);
            }
            None => p.rect_xywh(x0, mid - h / 2.0, x1 - x0, h, c),
        }
    }
    if bars.iter().any(|b| b.done.is_some_and(|d| d > 0.0)) {
        notes.words.push("darker: done".into());
    }
    if bars.iter().any(|b| b.from == b.to) {
        notes.words.push("diamonds: milestones".into());
    }
    Ok(())
}

/// A strip of the sequential colours at the foot, with the least and the greatest.
fn scale(p: &mut Pen, area: Rect, lo: f64, hi: f64, turned: bool) {
    let y = area.bottom() - p.pt(6.0);
    let dim = p.dim();
    let (a, b) = (stats::short(lo), stats::short(hi));
    let x = area.left() + p.pt(32.0) + p.width(&a, 7.5, false) + p.pt(4.0);
    p.text(x - p.pt(4.0), y, &a, 7.5, dim, Align::Right, false);
    let w = p.pt(3.0);
    for i in 0..30 {
        let t = f64::from(i) / 29.0;
        p.rect_xywh(x + w * i as f32, y - p.pt(3.5), w * 1.1, p.pt(7.0), p.seq(if turned { 1.0 - t } else { t }));
    }
    p.text(x + w * 30.0 + p.pt(4.0), y, &b, 7.5, dim, Align::Left, false);
}

/// Each group's values over x as an area folded in three, deeper the higher.
fn horizon(p: &mut Pen, area: Rect, spec: &PlotSpec, f: &Frame, notes: &mut PlotNotes) -> Result<(), String> {
    let groups = stats::categories(&f.group);
    let groups: Vec<(String, Vec<usize>)> =
        if groups.is_empty() { vec![(String::new(), (0..f.rows).collect())] } else { groups.into_iter().take(24).collect() };
    let text = f.x.iter().all(|c| !matches!(c, Cell::Num(_)));
    let order: Vec<String> = if text { stats::categories(&f.x).into_iter().map(|c| c.0).collect() } else { Vec::new() };
    let x_of =
        |r: usize| if text { f.x[r].text().and_then(|t| order.iter().position(|o| *o == t)).map(|k| k as f64) } else { f.x[r].num() };
    let stat = if spec.stat == Stat::Count { Stat::Mean } else { spec.stat };
    let mut series: Vec<Vec<(f64, f64)>> = Vec::new();
    for (_, rows) in &groups {
        let mut at: std::collections::BTreeMap<i64, Vec<f64>> = std::collections::BTreeMap::new();
        for r in rows {
            match x_of(*r).zip(f.y.get(*r).and_then(Cell::num)) {
                Some((x, y)) => at.entry((x * 1e6).round() as i64).or_default().push(y),
                None => notes.skipped += 1,
            }
        }
        series.push(at.into_iter().filter_map(|(k, mut v)| stat.of(&mut v).map(|s| (k as f64 / 1e6, s))).collect());
    }
    let (xl, xh) = stats::range(series.iter().flatten().map(|q| q.0)).ok_or_else(|| none_left("an x and a y"))?;
    let (yl, yh) = stats::range(series.iter().flatten().map(|q| q.1)).unwrap_or((0.0, 1.0));
    let names: Vec<String> = groups.iter().map(|g| g.0.clone()).rev().collect();
    let x_axis = if text {
        Axis::Cats(order.clone())
    } else if f.x_dates {
        Axis::Dates(xl, xh)
    } else {
        Axis::Num(xl, xh)
    };
    let (plot, xs, _) = p.axes(area, x_axis, Axis::Cats(names), spec.x.as_deref().unwrap_or(""), spec.y.as_deref().unwrap_or(""));
    let each = plot.height() / groups.len() as f32;
    let col = p.main();
    let (white, black) = (p.ground(), p.ink());
    let below = yl < 0.0;
    let most = if below { yh.max(-yl) } else { yh - yl }.max(1e-12);
    for (g, s) in series.iter().enumerate() {
        let foot = plot.top() + each * (g as f32 + 1.0) - p.pt(1.0);
        let room = each - p.pt(2.0);
        for band in 0..3 {
            for down in [false, true] {
                if down && !below {
                    continue;
                }
                let base = if down { Rgba::rgb(0xD6, 0x60, 0x4D) } else { col };
                let shade = [mix(base, white, 0.55), base, mix(base, black, 0.35)][band];
                let part = |v: f64| {
                    let v = if below { if down { -v } else { v } } else { v - yl };
                    (v / most * 3.0 - band as f64).clamp(0.0, 1.0) as f32
                };
                if s.iter().all(|q| part(q.1) <= 0.0) {
                    continue;
                }
                let mut pts: Vec<Pt> = s.iter().map(|q| (xs.at(q.0), foot - room * part(q.1))).collect();
                if let (Some(a), Some(b)) = (s.first(), s.last()) {
                    pts.push((xs.at(b.0), foot));
                    pts.push((xs.at(a.0), foot));
                }
                p.polygon(&pts, shade, None);
            }
        }
    }
    Ok(())
}
