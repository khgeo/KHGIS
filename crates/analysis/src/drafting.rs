//! The geometry of a CAD program's drawing tools, on a flat plane: lines and outlines offset to a
//! side, corners rounded or cut, lines trimmed at and extended to others, and the lines of a
//! dimension. Lengths are in the plane's units.

use rustgis_geom::Coord;

type Line = Vec<Coord>;

/// Points of a whole circle.
const CIRCLE: f64 = 72.0;

fn add(a: Coord, b: Coord) -> Coord {
    Coord::new(a.x + b.x, a.y + b.y)
}
fn sub(a: Coord, b: Coord) -> Coord {
    Coord::new(a.x - b.x, a.y - b.y)
}
fn times(a: Coord, k: f64) -> Coord {
    Coord::new(a.x * k, a.y * k)
}
fn dot(a: Coord, b: Coord) -> f64 {
    a.x * b.x + a.y * b.y
}
fn cross(a: Coord, b: Coord) -> f64 {
    a.x * b.y - a.y * b.x
}
fn len(a: Coord) -> f64 {
    a.x.hypot(a.y)
}
fn dist(a: Coord, b: Coord) -> f64 {
    len(sub(a, b))
}
fn unit(a: Coord) -> Option<Coord> {
    let l = len(a);
    (l > 0.0 && l.is_finite()).then(|| times(a, 1.0 / l))
}
/// A quarter turn to the left.
fn left(a: Coord) -> Coord {
    Coord::new(-a.y, a.x)
}
fn sides(l: &[Coord]) -> impl Iterator<Item = (Coord, Coord)> + '_ {
    l.iter().copied().zip(l.iter().copied().skip(1))
}

/// Where `p` is nearest a segment: how far along it (0 to 1), and how far off.
fn along(p: Coord, a: Coord, b: Coord) -> (f64, f64) {
    let d = sub(b, a);
    let l2 = dot(d, d);
    let t = if l2 > 0.0 { (dot(sub(p, a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (t, dist(p, add(a, times(d, t))))
}

/// How far `p` is from a line.
pub fn off(p: Coord, line: &[Coord]) -> f64 {
    sides(line).map(|(a, b)| along(p, a, b).1).fold(f64::INFINITY, f64::min)
}

/// Where two segments cross, as how far along each; none where they are parallel.
fn crossing(a: Coord, b: Coord, c: Coord, d: Coord) -> Option<(f64, f64)> {
    let (r, s, w) = (sub(b, a), sub(d, c), sub(c, a));
    let k = cross(r, s);
    if k.abs() <= 1e-12 * len(r) * len(s) {
        return None;
    }
    Some((cross(w, s) / k, cross(w, r) / k))
}

/// A line without points repeated on the spot.
fn tidy(l: &[Coord]) -> Line {
    let mut out: Line = Vec::with_capacity(l.len());
    for c in l.iter().filter(|c| c.is_finite()) {
        if out.last() != Some(c) {
            out.push(*c);
        }
    }
    out
}

/// Which side of a line `p` is on: true, its left.
pub fn is_left(line: &[Coord], p: Coord) -> bool {
    let mut best = (f64::INFINITY, true);
    for (a, b) in sides(line) {
        let (_, d) = along(p, a, b);
        // At a corner two sides are as near: the one it is squarer to tells.
        let c = cross(sub(b, a), sub(p, a));
        if d < best.0 - 1e-9 * d.max(1.0) {
            best = (d, c > 0.0);
        }
    }
    best.1
}

/// The line `d` to its left (to its right when negative), its corners sharp; `closed` for an
/// outline that repeats its first point last. Where it would fold over itself, in a bend tighter
/// than the distance, what is nearer the line than `d` is left out, which can part it.
pub fn offset(line: &[Coord], d: f64, closed: bool) -> Vec<Line> {
    let pts = tidy(line);
    if pts.len() < 2 || d == 0.0 || !d.is_finite() {
        return if pts.len() < 2 { Vec::new() } else { vec![pts] };
    }
    // Each side moved over, then joined with the next.
    let moved: Vec<(Coord, Coord)> = sides(&pts)
        .filter_map(|(a, b)| {
            let n = times(left(unit(sub(b, a))?), d);
            Some((add(a, n), add(b, n)))
        })
        .collect();
    let n = moved.len();
    let mut raw: Line = Vec::with_capacity(n + 2);
    let join = |raw: &mut Line, s: (Coord, Coord), t: (Coord, Coord), corner: Coord| {
        // Within a bend the sides cross: they go by the corner, and what is too near is cut off after.
        if cross(sub(s.1, s.0), sub(t.1, t.0)) * d > 0.0 {
            return raw.extend([s.1, corner, t.0]);
        }
        let m = crossing(s.0, s.1, t.0, t.1).map(|(u, _)| add(s.0, times(sub(s.1, s.0), u)));
        match m.filter(|m| dist(*m, corner) <= 4.0 * d.abs()) {
            Some(m) => raw.push(m),
            // A very sharp corner is squared off as far out as the line is, not carried far out.
            None => {
                let ahead = |s: (Coord, Coord)| times(unit(sub(s.1, s.0)).unwrap_or(Coord::new(0.0, 0.0)), d.abs());
                raw.extend([add(s.1, ahead(s)), sub(t.0, ahead(t))]);
            }
        }
    };
    if !closed {
        raw.extend(moved.first().map(|s| s.0));
    }
    for (i, s) in moved.iter().enumerate() {
        let next = if i + 1 < n {
            moved.get(i + 1)
        } else if closed {
            moved.first()
        } else {
            None
        };
        match next {
            Some(t) => join(&mut raw, *s, *t, pts.get(i + 1).copied().unwrap_or(s.1)),
            None => raw.push(s.1),
        }
    }
    if closed {
        raw.extend(raw.first().copied());
    }
    clean(&tidy(&raw), &pts, d.abs(), closed)
}

/// The parts of a line moved over that are as far from the one it came from as they should be,
/// joined where they meet.
fn clean(raw: &[Coord], from: &[Coord], d: f64, closed: bool) -> Vec<Line> {
    if raw.len() < 2 {
        return Vec::new();
    }
    // Cut wherever it crosses itself.
    let all: Vec<(Coord, Coord)> = sides(raw).collect();
    let mut pieces: Vec<Line> = Vec::new();
    let mut now: Line = raw.first().copied().into_iter().collect();
    for (i, (a, b)) in all.iter().enumerate() {
        let mut cuts: Vec<f64> = all
            .iter()
            .enumerate()
            .filter(|(j, _)| j.abs_diff(i) > 1)
            .filter_map(|(_, (c, e))| crossing(*a, *b, *c, *e))
            .filter(|(t, u)| (-1e-9..=1.0 + 1e-9).contains(t) && (-1e-9..=1.0 + 1e-9).contains(u))
            .map(|(t, _)| t.clamp(0.0, 1.0))
            .collect();
        cuts.sort_by(f64::total_cmp);
        for t in cuts {
            let c = add(*a, times(sub(*b, *a), t));
            now.push(c);
            pieces.push(std::mem::replace(&mut now, vec![c]));
        }
        now.push(*b);
    }
    pieces.push(now);
    for p in &mut pieces {
        *p = tidy(p);
    }
    // The slack covers curves, whose points are as far apart as their distance allows.
    let slack = d * (1.0 - 1e-6);
    pieces.retain(|p| p.len() > 1 && sides(p).all(|(a, b)| off(times(add(a, b), 0.5), from) >= slack));
    let near = 1e-7 * d.max(1e-3);
    let meets = |a: Option<&Coord>, b: Option<&Coord>| a.zip(b).is_some_and(|(a, b)| dist(*a, *b) <= near);
    let mut out: Vec<Line> = Vec::new();
    // A stretch gone over twice, where two sides lie on each other, is taken once.
    let mut once: Vec<Line> = Vec::new();
    for p in pieces {
        let twice = once.iter().any(|o| o.len() == p.len() && o.iter().zip(&p).all(|(a, b)| dist(*a, *b) <= near));
        if !twice {
            once.push(p);
        }
    }
    for p in once {
        // On from the part it follows; from within one where the two run over each other.
        let on = out.iter().rposition(|l| meets(l.last(), p.first()));
        let within = || out.iter().enumerate().rev().find_map(|(i, l)| Some((i, l.iter().rposition(|c| meets(Some(c), p.first()))?)));
        match on.map(|i| (i, usize::MAX)).or_else(within) {
            Some((i, at)) => {
                if let Some(l) = out.get_mut(i) {
                    l.truncate(at.saturating_add(1));
                    l.extend(p.into_iter().skip(1));
                }
            }
            None => out.push(p),
        }
    }
    // One that ends where another begins: an outline begun in the middle of a part, say.
    let mut i = 0;
    while i < out.len() {
        let end = out.get(i).and_then(|l| l.last().copied());
        match out.iter().enumerate().position(|(j, l)| j != i && meets(end.as_ref(), l.first())) {
            Some(j) => {
                let next = out.remove(j);
                i -= usize::from(j < i);
                if let Some(l) = out.get_mut(i) {
                    l.extend(next.into_iter().skip(1));
                }
            }
            None => i += 1,
        }
    }
    if closed {
        // Only outlines that close are an outline's.
        out.retain(|l| l.len() > 3 && l.first().zip(l.last()).is_some_and(|(a, b)| dist(*a, *b) <= near));
        for l in &mut out {
            if let (Some(a), Some(b)) = (l.first().copied(), l.last_mut()) {
                *b = a;
            }
        }
    }
    out
}

/// Twice an outline's area, above zero when it goes round anticlockwise.
fn turn_of(ring: &[Coord]) -> f64 {
    let o = ring.first().copied().unwrap_or(Coord::new(0.0, 0.0));
    sides(ring).map(|(a, b)| cross(sub(a, o), sub(b, o))).sum()
}

/// An outline made larger by `d` (smaller when negative); empty when nothing is left of it.
pub fn grow(ring: &[Coord], d: f64) -> Vec<Line> {
    // Outside is the right of one that goes round anticlockwise.
    let ccw = turn_of(ring) > 0.0;
    let mut out = offset(ring, if ccw { -d } else { d }, true);
    // One turned inside out went past its middle.
    out.retain(|r| (turn_of(r) > 0.0) == ccw);
    out
}

/// How a corner is taken off: by an arc of a radius, or a straight cut so far from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    Round(f64),
    Cut(f64),
}

impl Corner {
    /// How far from the corner it begins, for a turn of `half` (half the angle between the sides).
    fn reach(self, half: f64) -> f64 {
        match self {
            Corner::Round(r) => r / half.tan(),
            Corner::Cut(d) => d,
        }
    }
}

/// What replaces corner `c` between the points before and after it; none where the sides are too
/// short for it or there is no corner.
fn corner_points(a: Coord, c: Coord, b: Coord, how: Corner, room: (f64, f64)) -> Option<Line> {
    let (u, v) = (unit(sub(a, c))?, unit(sub(b, c))?);
    let between = dot(u, v).clamp(-1.0, 1.0).acos();
    // Straight on, or straight back.
    if !(1e-6..=std::f64::consts::PI - 1e-6).contains(&between) {
        return None;
    }
    let half = between / 2.0;
    let t = how.reach(half);
    if t <= 0.0 || t > room.0 * (1.0 + 1e-9) || t > room.1 * (1.0 + 1e-9) {
        return None;
    }
    let (p, q) = (add(c, times(u, t)), add(c, times(v, t)));
    let Corner::Round(r) = how else { return Some(vec![p, q]) };
    let mid = add(c, times(unit(add(u, v))?, r / half.sin()));
    let (from, to) = (sub(p, mid), sub(q, mid));
    let sweep = cross(from, to).atan2(dot(from, to));
    let n = ((sweep.abs() / std::f64::consts::TAU * CIRCLE).ceil() as usize).max(2);
    let mut arc: Line = (0..=n)
        .map(|i| {
            let (sin, cos) = (sweep * i as f64 / n as f64).sin_cos();
            add(mid, Coord::new(from.x * cos - from.y * sin, from.x * sin + from.y * cos))
        })
        .collect();
    if let Some(l) = arc.last_mut() {
        *l = q;
    }
    Some(arc)
}

/// A line with its corners rounded or cut: all of them, or the one at `only` (its place in
/// `line`). Says how many were. One whose sides are too short for it stays as it is.
pub fn corners(line: &[Coord], closed: bool, how: Corner, only: Option<usize>) -> (Line, usize) {
    let mut pts = line.to_vec();
    if closed {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return (line.to_vec(), 0);
    }
    let at = |i: usize| pts.get(i % n).copied().unwrap_or(Coord::new(0.0, 0.0));
    let is_corner = |i: usize| (closed || (i > 0 && i + 1 < n)) && only.is_none_or(|o| o % n == i);
    let mut out = Vec::with_capacity(n * 4);
    let mut done = 0;
    for i in 0..n {
        let c = at(i);
        let (a, b) = (at(i + n - 1), at(i + 1));
        // A side shared with another corner that is taken off gives each half of it.
        let share = |other: usize, l: f64| if is_corner(other % n) { l / 2.0 } else { l };
        let room = (share(i + n - 1, dist(a, c)), share(i + 1, dist(b, c)));
        match is_corner(i).then(|| corner_points(a, c, b, how, room)).flatten() {
            Some(arc) => {
                out.extend(arc);
                done += 1;
            }
            None => out.push(c),
        }
    }
    let mut out = tidy(&out);
    if closed && let Some(f) = out.first().copied() {
        out.push(f);
    }
    (out, done)
}

/// The corner of a line nearest a place: its place in the line.
pub fn nearest_corner(line: &[Coord], closed: bool, p: Coord) -> Option<usize> {
    let n = if closed { line.len().saturating_sub(1) } else { line.len() };
    let ok = |i: &usize| closed || (*i > 0 && *i + 1 < n);
    (0..n).filter(ok).min_by(|a, b| {
        let d = |i: &usize| line.get(*i).map_or(f64::INFINITY, |c| dist(*c, p));
        d(a).total_cmp(&d(b))
    })
}

/// Two lines made one, met at a corner that is sharp, rounded or cut: each is carried on, or cut
/// back, to where their nearest ends' last sides cross.
pub fn join(a: &[Coord], b: &[Coord], how: Option<Corner>) -> Option<Line> {
    let (mut a, mut b) = (tidy(a), tidy(b));
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    // The ends that meet: the last of `a`, the first of `b`.
    let (a0, a1, b0, b1) = (*a.first()?, *a.last()?, *b.first()?, *b.last()?);
    let nearest = [(dist(a1, b0), false, false), (dist(a1, b1), false, true), (dist(a0, b0), true, false), (dist(a0, b1), true, true)]
        .into_iter()
        .min_by(|x, y| x.0.total_cmp(&y.0))?;
    if nearest.1 {
        a.reverse();
    }
    if nearest.2 {
        b.reverse();
    }
    let (p, q) = (*a.get(a.len() - 2)?, a.pop()?);
    let (r, s) = (b.remove(0), *b.first()?);
    let (t, u) = crossing(p, q, r, s)?;
    if t <= 0.0 || u >= 1.0 {
        return None;
    }
    let c = add(p, times(sub(q, p), t));
    match how {
        None => a.push(c),
        Some(h) => a.extend(corner_points(p, c, s, h, (dist(p, c), dist(s, c)))?),
    }
    a.extend(b);
    Some(tidy(&a))
}

/// Where a line is crossed by others, as places along it: the side's number and how far along it.
fn cut_places(line: &[Coord], others: &[Line]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for (i, (a, b)) in sides(line).enumerate() {
        for o in others {
            for (c, d) in sides(o) {
                if let Some((t, u)) = crossing(a, b, c, d)
                    && (-1e-9..=1.0 + 1e-9).contains(&t)
                    && (-1e-9..=1.0 + 1e-9).contains(&u)
                {
                    out.push(i as f64 + t.clamp(0.0, 1.0));
                }
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

/// The place `at` along a line.
fn place(line: &[Coord], at: f64) -> Option<Coord> {
    let i = (at.floor() as usize).min(line.len().checked_sub(2)?);
    let (a, b) = (*line.get(i)?, *line.get(i + 1)?);
    Some(add(a, times(sub(b, a), at - i as f64)))
}

/// The stretch of a line between two places along it.
fn stretch(line: &[Coord], from: f64, to: f64) -> Line {
    let mut out: Line = place(line, from).into_iter().collect();
    out.extend(line.iter().enumerate().filter(|(i, _)| *i as f64 > from && (*i as f64) < to).map(|(_, c)| *c));
    out.extend(place(line, to));
    tidy(&out)
}

/// A line without the stretch at `p`, between the lines that cross it either side: what is left,
/// none of it when nothing is. An error's words when nothing crosses it.
pub fn trim(line: &[Coord], p: Coord, others: &[Line]) -> Result<Vec<Line>, &'static str> {
    let end = line.len().saturating_sub(1) as f64;
    let closed = line.len() > 3 && line.first() == line.last();
    let at = sides(line)
        .enumerate()
        .map(|(i, (a, b))| (along(p, a, b), i))
        .min_by(|x, y| x.0.1.total_cmp(&y.0.1))
        .map(|((t, _), i)| i as f64 + t)
        .ok_or("the line has no length")?;
    let cuts: Vec<f64> = cut_places(line, others).into_iter().filter(|c| closed || (*c > 1e-9 && *c < end - 1e-9)).collect();
    if cuts.is_empty() || (closed && cuts.len() < 2) {
        return Err("no other line crosses it");
    }
    let before = cuts.iter().rev().find(|c| **c < at).copied();
    let after = cuts.iter().find(|c| **c > at).copied();
    let long = |l: &Line| l.len() > 1;
    Ok(match (before, after, closed) {
        (Some(a), Some(b), false) => [stretch(line, 0.0, a), stretch(line, b, end)].into_iter().filter(long).collect(),
        (Some(a), Some(b), true) => {
            let mut l = stretch(line, b, end);
            l.extend(stretch(line, 0.0, a).into_iter().skip(1));
            vec![l]
        }
        (None, Some(b), false) => vec![stretch(line, b, end)],
        (Some(a), None, false) => vec![stretch(line, 0.0, a)],
        // Across an outline's first point.
        (_, _, true) => vec![stretch(line, *cuts.first().unwrap_or(&0.0), *cuts.last().unwrap_or(&end))],
        (None, None, false) => return Err("no other line crosses it"),
    })
}

/// A line carried on from the end nearest `p` to the first of the others it meets, within `far`.
pub fn extend(line: &[Coord], p: Coord, others: &[Line], far: f64) -> Result<Line, &'static str> {
    let mut l = tidy(line);
    let (Some(a), Some(b)) = (l.first().copied(), l.last().copied()) else { return Err("the line has no length") };
    if l.len() < 2 || (l.len() > 3 && a == b) {
        return Err("the line has no loose end");
    }
    let at_start = dist(p, a) < dist(p, b);
    if at_start {
        l.reverse();
    }
    let (Some(end), Some(prev)) = (l.last().copied(), l.iter().rev().nth(1).copied()) else { return Err("the line has no length") };
    let on = unit(sub(end, prev)).ok_or("the line has no length")?;
    let ray = add(end, times(on, far));
    let t = others
        .iter()
        .flat_map(|o| sides(o))
        .filter_map(|(c, d)| crossing(end, ray, c, d))
        .filter(|(t, u)| *t > 1e-9 && *t <= 1.0 && (-1e-9..=1.0 + 1e-9).contains(u))
        .map(|(t, _)| t)
        .min_by(f64::total_cmp)
        .ok_or("no line lies ahead of it")?;
    if let Some(e) = l.last_mut() {
        *e = add(end, times(on, far * t));
    }
    if at_start {
        l.reverse();
    }
    Ok(l)
}

/// The lines of a dimension of `a` to `b`, its line through `at`: the dimension line itself, the
/// lines out to it from the two places, and a slanted tick at each end, `tick` long. `turn`: the
/// line's direction, in radians, for a level or upright one; none, as the two places lie. With the
/// length it says.
pub fn dimension(a: Coord, b: Coord, at: Coord, turn: Option<f64>, tick: f64) -> Option<(Vec<Line>, f64)> {
    let u = match turn {
        Some(t) => Coord::new(t.cos(), t.sin()),
        None => unit(sub(b, a))?,
    };
    let n = left(u);
    // Each place carried square to the line, onto it.
    let onto = |p: Coord| add(p, times(n, dot(sub(at, p), n)));
    let (p, q) = (onto(a), onto(b));
    let long = dist(p, q);
    if long <= 0.0 || !long.is_finite() {
        return None;
    }
    let mut out = vec![vec![p, q]];
    for (from, to) in [(a, p), (b, q)] {
        // From a little off the place to a little past the line.
        if let Some(d) = unit(sub(to, from)).filter(|_| dist(from, to) > tick) {
            out.push(vec![add(from, times(d, tick * 0.4)), add(to, times(d, tick * 0.5))]);
        }
    }
    let slant = times(unit(add(u, n))?, tick / 2.0);
    out.extend([p, q].map(|c| vec![sub(c, slant), add(c, slant)]));
    Some((out, long))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(p: &[(f64, f64)]) -> Line {
        p.iter().map(|(x, y)| Coord::new(*x, *y)).collect()
    }
    fn close(a: &[Coord], b: &[(f64, f64)]) {
        assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
        for (p, q) in a.iter().zip(b) {
            assert!((p.x - q.0).abs() < 1e-6 && (p.y - q.1).abs() < 1e-6, "{a:?} {b:?}");
        }
    }
    const SQUARE: [(f64, f64); 5] = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)];

    #[test]
    fn lines_are_offset_to_a_side() {
        let l = line(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        close(&offset(&l, 2.0, false)[0], &[(0.0, 2.0), (8.0, 2.0), (8.0, 10.0)]);
        close(&offset(&l, -2.0, false)[0], &[(0.0, -2.0), (12.0, -2.0), (12.0, 10.0)]);
        assert!(is_left(&l, Coord::new(5.0, 1.0)) && !is_left(&l, Coord::new(5.0, -1.0)));
        // A notch narrower than the distance closes up rather than folding over.
        let notch = line(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (11.0, 5.0), (11.0, 0.0), (20.0, 0.0)]);
        for l in offset(&notch, -2.0, false) {
            assert!(l.iter().all(|c| off(*c, &notch) > 2.0 - 1e-6), "{l:?}");
        }
        assert_eq!(offset(&notch, -2.0, false).len(), 1);
    }

    #[test]
    fn outlines_grow_and_shrink_whichever_way_they_go_round() {
        let mut ring = line(&SQUARE);
        for _ in 0..2 {
            let area = |r: &[Coord]| turn_of(r).abs() / 2.0;
            assert!((area(&grow(&ring, 1.0)[0]) - 144.0).abs() < 1e-6);
            assert!((area(&grow(&ring, -1.0)[0]) - 64.0).abs() < 1e-6);
            assert!(grow(&ring, -6.0).is_empty(), "nothing is left");
            ring.reverse();
        }
        // Two rooms and a passage narrower than twice the distance: two outlines.
        let rooms = line(&[
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 4.0),
            (14.0, 4.0),
            (14.0, 0.0),
            (24.0, 0.0),
            (24.0, 10.0),
            (14.0, 10.0),
            (14.0, 6.0),
            (10.0, 6.0),
            (10.0, 10.0),
            (0.0, 10.0),
            (0.0, 0.0),
        ]);
        let two = grow(&rooms, -1.5);
        assert_eq!(two.len(), 2, "{two:?}");
        assert!(two.iter().all(|r| (turn_of(r) / 2.0 - 49.0).abs() < 1e-6));
    }

    #[test]
    fn corners_are_rounded_and_cut() {
        let (r, n) = corners(&line(&SQUARE), true, Corner::Round(2.0), None);
        assert_eq!(n, 4);
        assert!((turn_of(&r) / 2.0 - (100.0 - (4.0 - std::f64::consts::PI) * 4.0)).abs() < 0.05, "{}", turn_of(&r) / 2.0);
        let (c, n) = corners(&line(&SQUARE), true, Corner::Cut(2.0), Some(2));
        assert_eq!(n, 1);
        assert!((turn_of(&c) / 2.0 - 98.0).abs() < 1e-9);
        assert_eq!(corners(&line(&SQUARE), true, Corner::Round(6.0), None).1, 0, "too large for its sides");
        assert_eq!(corners(&line(&SQUARE), true, Corner::Round(6.0), Some(1)).1, 1, "one alone has the whole side");
        assert_eq!(nearest_corner(&line(&SQUARE), true, Coord::new(9.0, 9.0)), Some(2));
        assert_eq!(nearest_corner(&line(&[(0.0, 0.0), (1.0, 0.0)]), false, Coord::new(0.0, 0.0)), None);
    }

    #[test]
    fn two_lines_meet_at_a_corner() {
        let (a, b) = (line(&[(0.0, 0.0), (8.0, 0.0)]), line(&[(10.0, 10.0), (10.0, 3.0)]));
        close(&join(&a, &b, None).unwrap(), &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        close(&join(&a, &b, Some(Corner::Cut(2.0))).unwrap(), &[(0.0, 0.0), (8.0, 0.0), (10.0, 2.0), (10.0, 10.0)]);
        assert!(join(&a, &line(&[(0.0, 5.0), (8.0, 5.0)]), None).is_none(), "side by side");
    }

    #[test]
    fn lines_are_trimmed_and_extended_to_others() {
        let l = line(&[(0.0, 0.0), (10.0, 0.0)]);
        let posts = [line(&[(3.0, -1.0), (3.0, 1.0)]), line(&[(7.0, -1.0), (7.0, 1.0)])];
        let kept = trim(&l, Coord::new(5.0, 0.2), &posts).unwrap();
        close(&kept[0], &[(0.0, 0.0), (3.0, 0.0)]);
        close(&kept[1], &[(7.0, 0.0), (10.0, 0.0)]);
        assert_eq!(trim(&l, Coord::new(9.0, 0.0), &posts).unwrap(), [line(&[(0.0, 0.0), (7.0, 0.0)])]);
        assert!(trim(&l, Coord::new(5.0, 0.0), &[]).is_err());
        // An outline opened between two lines across it, its first point within or not.
        let across = [line(&[(-1.0, 5.0), (11.0, 5.0)])];
        for p in [Coord::new(5.0, 10.0), Coord::new(5.0, 0.0)] {
            let open = trim(&line(&SQUARE), p, &across).unwrap();
            assert_eq!(open.len(), 1);
            assert!(open[0].iter().all(|c| (c.y - 5.0) * (p.y - 5.0) <= 1e-9), "{open:?}");
        }
        close(&extend(&line(&[(0.0, 0.0), (2.0, 0.0)]), Coord::new(2.0, 0.0), &posts, 100.0).unwrap(), &[(0.0, 0.0), (3.0, 0.0)]);
        close(&extend(&line(&[(5.0, 0.0), (6.0, 0.0)]), Coord::new(5.0, 0.0), &posts, 100.0).unwrap(), &[(3.0, 0.0), (6.0, 0.0)]);
        assert!(extend(&l, Coord::new(10.0, 0.0), &posts, 100.0).is_err());
    }

    #[test]
    fn a_dimension_measures_along_its_line() {
        let (a, b) = (Coord::new(0.0, 0.0), Coord::new(3.0, 4.0));
        let (lines, m) = dimension(a, b, Coord::new(-4.0, 3.0), None, 0.5).unwrap();
        assert!((m - 5.0).abs() < 1e-9 && lines.len() == 5);
        close(&lines[0], &[(-4.0, 3.0), (-1.0, 7.0)]);
        let (lines, m) = dimension(a, b, Coord::new(1.0, 6.0), Some(0.0), 0.5).unwrap();
        assert!((m - 3.0).abs() < 1e-9);
        close(&lines[0], &[(0.0, 6.0), (3.0, 6.0)]);
    }
}
