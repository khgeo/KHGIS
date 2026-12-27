//! From what the field model says of a picture to its fields, after AgriMapper's own steps: the
//! insides of fields grow until they meet along the edges the model sees, neighbours with hardly an
//! edge between them are one, and each is outlined a little inside its bund.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use super::edges::{self, Px, dilate, erode, fill_holes, joined, outline, straighten};
use super::net::Seen;

/// How sure of a field, and how free of an edge, its inside is.
const FIELD: f32 = 0.5;
const INSIDE: f32 = 0.15;
/// The least inside a field grows from, and the largest gap in one that is filled, in pixels.
const CORE: usize = 250;
const GAP: usize = 1500;
/// Half the gap left at a bund, in pixels: about 2 m between neighbours, as AgriMapper leaves.
const BUND: usize = 1;
/// Half the width of what is too thin to be a field's, in pixels.
const SPUR: usize = 4;

/// A picture cut into fields, each pixel's number (0 for none).
pub(crate) struct Parcels {
    pub w: usize,
    pub h: usize,
    /// Before neighbours are joined, and how strong the edge between each two is.
    parts: Vec<u32>,
    between: HashMap<(u32, u32), (f32, u32)>,
    count: usize,
    pub fields: Vec<u32>,
}

/// Each group of set pixels joined by their sides, numbered from 1, and how many each has.
fn groups(mask: &[bool], w: usize) -> (Vec<u32>, Vec<usize>) {
    let mut of = vec![0u32; mask.len()];
    let mut sizes = vec![0];
    let mut stack = Vec::new();
    for s in 0..mask.len() {
        if !mask[s] || of[s] != 0 {
            continue;
        }
        let k = sizes.len() as u32;
        of[s] = k;
        stack.push(s);
        let mut n = 0;
        while let Some(i) = stack.pop() {
            n += 1;
            for j in beside(i, w, mask.len()) {
                if mask[j] && of[j] == 0 {
                    of[j] = k;
                    stack.push(j);
                }
            }
        }
        sizes.push(n);
    }
    (of, sizes)
}

/// The pixels at a pixel's sides.
fn beside(i: usize, w: usize, n: usize) -> impl Iterator<Item = usize> {
    let x = i % w;
    [(i >= w).then(|| i - w), (x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), (i + w < n).then_some(i + w)].into_iter().flatten()
}

/// Gaps smaller than `most` pixels, closed off from the picture's edge, are filled.
fn fill_small(mask: &mut [bool], w: usize, most: usize) {
    let not: Vec<bool> = mask.iter().map(|m| !m).collect();
    let (of, sizes) = groups(&not, w);
    let h = mask.len() / w;
    let mut keep: Vec<bool> = sizes.iter().map(|n| *n >= most).collect();
    for i in (0..w).chain((h - 1) * w..h * w).chain((0..h).flat_map(|y| [y * w, y * w + w - 1])) {
        keep[of[i] as usize] = true;
    }
    for (m, k) in mask.iter_mut().zip(of) {
        *m = *m || !keep[k as usize];
    }
}

/// A pixel waiting to be reached, the lowest edge first, then the first to come.
struct Next(f32, u32, usize);
impl PartialEq for Next {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Next {}
impl PartialOrd for Next {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Next {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

impl Parcels {
    /// `least`: how strong an edge must be, on average, to part two fields.
    pub(crate) fn new(s: &Seen, least: f32) -> Parcels {
        let (w, h, n) = (s.w, s.h, s.w * s.h);
        let mut field: Vec<bool> = s.field.iter().map(|v| *v >= FIELD).collect();
        fill_small(&mut field, w, GAP);
        let inside: Vec<bool> = field.iter().zip(&s.edge).map(|(f, e)| *f && *e < INSIDE).collect();
        let (mut parts, sizes) = groups(&dilate(&erode(&inside, w, h, 1), w, h, 1), w);
        let mut number = vec![0u32; sizes.len()];
        let mut count = 0;
        for (k, n) in sizes.iter().enumerate().skip(1) {
            if *n >= CORE {
                count += 1;
                number[k] = count as u32;
            }
        }
        parts.iter_mut().for_each(|p| *p = number[*p as usize]);
        // Each inside grows, over the lowest edges first, until they meet.
        let mut next = BinaryHeap::new();
        let mut turn = 0;
        for i in 0..n {
            if parts[i] != 0 && beside(i, w, n).any(|j| parts[j] == 0 && field[j]) {
                next.push(Next(s.edge[i], turn, i));
                turn += 1;
            }
        }
        while let Some(Next(_, _, i)) = next.pop() {
            for j in beside(i, w, n) {
                if parts[j] == 0 && field[j] {
                    parts[j] = parts[i];
                    next.push(Next(s.edge[j], turn, j));
                    turn += 1;
                }
            }
        }
        let mut between: HashMap<(u32, u32), (f32, u32)> = HashMap::new();
        for i in 0..n {
            for j in [(i % w + 1 < w).then_some(i + 1), (i + w < n).then_some(i + w)].into_iter().flatten() {
                let (a, b) = (parts[i].min(parts[j]), parts[i].max(parts[j]));
                if a != b && a != 0 {
                    let e = between.entry((a, b)).or_default();
                    e.0 += (s.edge[i] + s.edge[j]) / 2.0;
                    e.1 += 1;
                }
            }
        }
        let mut out = Parcels { w, h, parts, between, count, fields: Vec::new() };
        out.join(least);
        out
    }

    /// Joins the neighbours whose edge is weaker than `least`.
    pub(crate) fn join(&mut self, least: f32) {
        let mut of: Vec<u32> = (0..=self.count as u32).collect();
        fn root(of: &mut [u32], mut k: u32) -> u32 {
            while of[k as usize] != k {
                of[k as usize] = of[of[k as usize] as usize];
                k = of[k as usize];
            }
            k
        }
        for ((a, b), (sum, n)) in &self.between {
            if sum / (*n as f32) < least {
                let (a, b) = (root(&mut of, *a), root(&mut of, *b));
                of[a.max(b) as usize] = a.min(b);
            }
        }
        let of: Vec<u32> = (0..=self.count as u32).map(|k| root(&mut of, k)).collect();
        self.fields = self.parts.iter().map(|p| of[*p as usize]).collect();
    }

    /// The field at a place, or the nearest within `reach` pixels.
    pub(crate) fn at(&self, p: Px, reach: usize) -> Option<u32> {
        let (x, y) = (p[0].max(0.0) as usize, p[1].max(0.0) as usize);
        (y.saturating_sub(reach)..(y + reach + 1).min(self.h))
            .flat_map(|v| (x.saturating_sub(reach)..(x + reach + 1).min(self.w)).map(move |u| (u, v)))
            .filter(|(u, v)| self.fields[v * self.w + u] != 0)
            .min_by_key(|(u, v)| u.abs_diff(x).pow(2) + v.abs_diff(y).pow(2))
            .map(|(u, v)| self.fields[v * self.w + u])
    }

    /// The box of each field: its number, then left, top, right and foot (past the last).
    pub(crate) fn boxes(&self) -> Vec<(u32, [usize; 4])> {
        let mut b = vec![[usize::MAX, usize::MAX, 0, 0]; self.count + 1];
        for (i, k) in self.fields.iter().enumerate() {
            let (x, y, q) = (i % self.w, i / self.w, &mut b[*k as usize]);
            *q = [q[0].min(x), q[1].min(y), q[2].max(x + 1), q[3].max(y + 1)];
        }
        b.into_iter().enumerate().skip(1).filter(|(_, b)| b[2] > 0).map(|(k, b)| (k as u32, b)).collect()
    }

    /// The outline of some of the fields as one, in `within`, clear of what is `taken`; none when
    /// they don't touch. Whether it runs to the picture's edge comes with it.
    pub(crate) fn ring(&self, of: &[u32], within: [usize; 4], taken: &[bool]) -> Option<(Vec<Px>, bool)> {
        const PAD: usize = 10;
        let (x0, y0) = (within[0].saturating_sub(PAD), within[1].saturating_sub(PAD));
        let (x1, y1) = ((within[2] + PAD).min(self.w), (within[3] + PAD).min(self.h));
        let (w, h) = (x1.checked_sub(x0)?, y1.checked_sub(y0)?);
        let place = |i: usize| (y0 + i / w) * self.w + x0 + i % w;
        let mut m: Vec<bool> = (0..w * h).map(|i| of.contains(&self.fields[place(i)]) && !taken[place(i)]).collect();
        let cut = within[0] < 2 || within[1] < 2 || within[2] + 2 > self.w || within[3] + 2 > self.h;
        if of.len() > 1 {
            m = erode(&dilate(&m, w, h, 2), w, h, 2).iter().zip(&m).map(|(a, b)| *a || *b).collect();
        }
        let m = smooth(&fill_holes(&m, w, h), w, h);
        // Spurs along a path or a canal are cut, and the bund's half left.
        let m = dilate(&erode(&m, w, h, SPUR), w, h, SPUR - BUND);
        // The largest piece, which must be nearly all of it when it is of several.
        let (groups, sizes) = groups(&m, w);
        let (big, n) = sizes.iter().enumerate().skip(1).max_by_key(|(_, n)| **n)?;
        if of.len() > 1 && n * 10 < sizes.iter().sum::<usize>() * 9 {
            return None;
        }
        let seed = groups.iter().position(|g| *g as usize == big)?;
        let (m, n) = joined(&m, w, h, seed, 0);
        // The edge drawn runs along pixels' sides: straight sides, sharp corners.
        let across = (n as f64).sqrt();
        let ring = straighten(&outline(&m, w, h), (across * 0.05).clamp(1.6, 7.0), across * 0.2);
        (ring.len() >= 4).then(|| (ring.iter().map(|q| [q[0] + x0 as f64, q[1] + y0 as f64]).collect(), cut))
    }

    /// Every field that is whole in the picture, not `taken` already and shaped like one; `metres`
    /// is a pixel's side.
    pub(crate) fn all(&self, taken: &[bool], metres: f64) -> Vec<Vec<Px>> {
        let mut own = vec![(0usize, 0usize); self.count + 1];
        for (k, t) in self.fields.iter().zip(taken) {
            let o = &mut own[*k as usize];
            (o.0, o.1) = (o.0 + 1, o.1 + usize::from(*t));
        }
        let shaped = |r: &[Px]| {
            let (a, round) = (edges::area(r), r.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f64>());
            // A square metre of field to half its round: about its width.
            let (area, width) = (a * metres * metres, 2.0 * a / round.max(1e-9) * metres);
            (200.0..1e6).contains(&area) && width >= 2.5 && edges::solid(r) >= 0.65
        };
        self.boxes()
            .into_iter()
            .filter(|(k, _)| own[*k as usize].1 * 5 < own[*k as usize].0)
            .filter_map(|(k, b)| self.ring(&[k], b, taken))
            .filter(|(r, cut)| !cut && shaped(r))
            .map(|(r, _)| r)
            .collect()
    }
}

/// The mask with its edge smoothed over about two pixels. Two masks that meet still only meet.
fn smooth(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    // Twice a box of five, both ways: near a bell of two pixels.
    let mut v: Vec<f32> = mask.iter().map(|m| f32::from(u8::from(*m))).collect();
    for _ in 0..2 {
        for (n, step, lines, jump) in [(w, 1, h, w), (h, w, w, 1)] {
            let mut line = vec![0.0; n];
            for l in 0..lines {
                let at = |k: usize| l * jump + k * step;
                for (k, q) in line.iter_mut().enumerate() {
                    *q = (k.saturating_sub(2)..(k + 3).min(n)).map(|j| v[at(j)]).sum::<f32>() / 5.0;
                }
                line.iter().enumerate().for_each(|(k, q)| v[at(k)] = *q);
            }
        }
    }
    v.iter().map(|q| *q > 0.5).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two fields side by side with a faint edge between them, and a third across a clear one.
    fn seen() -> Seen {
        let (w, h) = (200, 120);
        let (mut field, mut edge) = (vec![0.05; w * h], vec![0.0; w * h]);
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            if (20..180).contains(&x) && (20..100).contains(&y) {
                field[i] = 0.9;
                edge[i] = match x {
                    68..72 => 0.2,
                    118..122 => 0.8,
                    _ => 0.02,
                };
            }
        }
        Seen { w, h, field, edge }
    }

    #[test]
    fn faint_edges_join_and_clear_ones_part() {
        let mut p = Parcels::new(&seen(), 0.25);
        let none = vec![false; p.w * p.h];
        let (a, b, c) = (p.at([40.0, 60.0], 5).unwrap(), p.at([90.0, 60.0], 5).unwrap(), p.at([150.0, 60.0], 5).unwrap());
        assert!(a == b && b != c);
        assert_eq!(p.at([5.0, 5.0], 5), None);
        assert_eq!(p.all(&none, 0.6).len(), 2);
        p.join(0.1);
        assert_eq!(p.all(&none, 0.6).len(), 3);
        // Two chosen are one outline, but not two apart.
        let of = |x: f64| p.at([x, 60.0], 5).unwrap();
        let whole = [0, 0, p.w, p.h];
        let (r, _) = p.ring(&[of(40.0), of(90.0)], whole, &none).unwrap();
        assert!((edges::area(&r) - 98.0 * 78.0).abs() < 300.0 && r.len() == 5, "{r:?}");
        assert!(p.ring(&[of(40.0), of(150.0)], whole, &none).is_none());
        // One taken already is not offered again.
        let taken: Vec<bool> = p.fields.iter().map(|k| *k == of(40.0)).collect();
        assert_eq!(p.all(&taken, 0.6).len(), 2);
    }

    /// Reads a picture of one's own (`FIELD_PICTURE`), and draws what is found over it beside it.
    #[test]
    fn a_picture_given_is_cut_into_fields() {
        let Ok(path) = std::env::var("FIELD_PICTURE") else { return };
        let mut im = image::open(&path).unwrap().to_rgb8();
        let rgb: Vec<[u8; 3]> = im.pixels().map(|p| p.0).collect();
        let (w, h) = (im.width() as usize, im.height() as usize);
        let clock = web_time::Instant::now();
        let net = super::super::net::model().unwrap().unwrap();
        let mut r = super::super::net::Reading::start(net, std::sync::Arc::new(rgb), w, None).unwrap();
        let seen = loop {
            if let Some(s) = r.poll() {
                break s.unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        eprintln!("read {} pieces: {:?}", r.all(), clock.elapsed());
        let clock = web_time::Instant::now();
        let p = Parcels::new(&seen, 0.25);
        eprintln!("cut: {:?}", clock.elapsed());
        let clock = web_time::Instant::now();
        let all = p.all(&vec![false; w * h], 0.58);
        eprintln!("{} of {} fields outlined: {:?}", all.len(), p.boxes().len(), clock.elapsed());
        for s in all.iter().flat_map(|r| r.windows(2)) {
            let n = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]).ceil().max(1.0);
            for k in 0..=(2.0 * n) as usize {
                let q = [0, 1].map(|c| s[0][c] + (s[1][c] - s[0][c]) * k as f64 / (2.0 * n));
                if let Some(p) = im.get_pixel_mut_checked(q[0] as u32, q[1] as u32) {
                    p.0 = [255, 220, 0];
                }
            }
        }
        im.save(format!("{path}.fields.png")).unwrap();
        std::fs::write(format!("{path}.labels"), p.fields.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        std::fs::write(format!("{path}.edge"), seen.edge.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    }
}
