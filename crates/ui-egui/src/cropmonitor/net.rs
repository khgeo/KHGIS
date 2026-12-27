//! Runs the field model: AgriMapper's U-Net by YAM Sarath (its version 0.9.16 weights, 0.93 million),
//! taught on Cambodian fields, which tells for each pixel of a satellite picture how like a field
//! and how like a field's edge it is. The ONNX file is read here; its layers are worked out by the
//! functions below in threads, or in the browser by the web app's workers
//! (`apps/rustgis-web/src/fieldnet`), which are given the same steps.
//!
//! A model of the same few kinds of layer can take its place in `data/`: Conv (three by three or one
//! by one), Relu, MaxPool and ConvTranspose (two by two), Concat, Sigmoid, and a Sub and a Div first.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde::Serialize;

/// The side of the pieces a picture is read in, and how far they lie over each other.
pub(crate) const SIDE: usize = 256;
const OVER: usize = 64;

/// The picture between two layers: how many channels, and how many times smaller than the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Shape {
    pub channels: usize,
    pub down: usize,
}

/// A layer: it takes picture `from` and gives picture `to`; its numbers start at `k`, and those
/// added to each channel at `b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Step {
    Conv3 {
        from: usize,
        to: usize,
        ci: usize,
        co: usize,
        k: usize,
        b: usize,
    },
    Conv1 {
        from: usize,
        to: usize,
        ci: usize,
        co: usize,
        k: usize,
        b: usize,
    },
    Up2 {
        from: usize,
        to: usize,
        ci: usize,
        co: usize,
        k: usize,
        b: usize,
    },
    Pool2 {
        from: usize,
        to: usize,
    },
    /// In place.
    Relu {
        from: usize,
        to: usize,
    },
    Join {
        from: usize,
        with: usize,
        to: usize,
    },
}

/// A model read, ready to run.
#[derive(Debug, Default)]
pub struct Net {
    pub steps: Vec<Step>,
    pub pictures: Vec<Shape>,
    pub weights: Vec<f32>,
    /// What each colour, 0 to 1, has taken away and is then divided by.
    mean: [f32; 3],
    spread: [f32; 3],
}

// ------------------------------------------------------------------------------ the ONNX file

/// The fields of a protocol buffer message: each its number, and its bytes or its number's value.
struct Fields<'a>(&'a [u8]);

enum Item<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for k in 0..10 {
        let (first, rest) = b.split_first()?;
        *b = rest;
        v |= u64::from(first & 0x7f).checked_shl(7 * k)?;
        if first & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(a)
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Item<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        let tag = varint(&mut self.0)?;
        let item = match tag & 7 {
            0 => Item::Number(varint(&mut self.0)?),
            1 => Item::Bytes(take(&mut self.0, 8)?),
            2 => {
                let n = usize::try_from(varint(&mut self.0)?).ok()?;
                Item::Bytes(take(&mut self.0, n)?)
            }
            5 => Item::Bytes(take(&mut self.0, 4)?),
            _ => return None,
        };
        Some((tag >> 3, item))
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|q| f32::from_le_bytes(*q)).collect()
}

/// A tensor of single precision: its name, its shape and its numbers.
fn tensor(b: &[u8]) -> Option<(String, Vec<usize>, Vec<f32>)> {
    let (mut name, mut dims, mut kind, mut data) = (String::new(), Vec::new(), 0, Vec::new());
    for f in Fields(b) {
        match f {
            (1, Item::Number(n)) => dims.push(usize::try_from(n).ok()?),
            (1, Item::Bytes(mut b)) => {
                while !b.is_empty() {
                    dims.push(usize::try_from(varint(&mut b)?).ok()?);
                }
            }
            (2, Item::Number(n)) => kind = n,
            (4 | 9, Item::Bytes(b)) => data.extend(floats(b)),
            (8, Item::Bytes(b)) => name = text(b),
            _ => {}
        }
    }
    let n = dims.iter().try_fold(1usize, |a, d| a.checked_mul(*d))?;
    (kind == 1 && n == data.len()).then_some((name, dims, data))
}

/// An attribute's whole numbers, by its name.
fn numbers(b: &[u8]) -> Option<(String, Vec<u64>)> {
    let (mut name, mut all) = (String::new(), Vec::new());
    for f in Fields(b) {
        match f {
            (1, Item::Bytes(b)) => name = text(b),
            (3 | 8, Item::Number(n)) => all.push(n),
            (8, Item::Bytes(mut b)) => {
                while !b.is_empty() {
                    all.push(varint(&mut b)?);
                }
            }
            _ => {}
        }
    }
    Some((name, all))
}

impl Net {
    /// Reads an ONNX file.
    pub fn read(onnx: &[u8]) -> Result<Net, String> {
        let graph = Fields(onnx).find_map(|f| match f {
            (7, Item::Bytes(b)) => Some(b),
            _ => None,
        });
        let graph = graph.ok_or("not an ONNX model")?;
        let mut numbers_of: HashMap<String, (Vec<usize>, Vec<f32>)> = HashMap::new();
        for f in Fields(graph) {
            if let (5, Item::Bytes(b)) = f {
                let (name, dims, data) = tensor(b).ok_or("the model holds numbers of a kind that isn't read")?;
                numbers_of.insert(name, (dims, data));
            }
        }
        let mut net = Net { pictures: vec![Shape { channels: 3, down: 1 }], spread: [1.0; 3], ..Net::default() };
        // Which picture each of the graph's names is.
        let mut is: HashMap<String, usize> = HashMap::new();
        for f in Fields(graph) {
            if let (1, Item::Bytes(b)) = f {
                net.layer(b, &mut is, &numbers_of)?;
            }
        }
        let last = net.steps.last().map(Step::to).and_then(|t| net.pictures.get(t));
        if last != Some(&Shape { channels: 3, down: 1 }) {
            return Err("the model doesn't give three pictures the size of the one it takes".into());
        }
        Ok(net)
    }

    fn layer(&mut self, b: &[u8], is: &mut HashMap<String, usize>, all: &HashMap<String, (Vec<usize>, Vec<f32>)>) -> Result<(), String> {
        let (mut ins, mut out, mut op, mut with) = (Vec::new(), String::new(), String::new(), HashMap::new());
        for f in Fields(b) {
            match f {
                (1, Item::Bytes(b)) => ins.push(text(b)),
                (2, Item::Bytes(b)) => out = text(b),
                (4, Item::Bytes(b)) => op = text(b),
                (5, Item::Bytes(b)) => with.extend(numbers(b)),
                _ => {}
            }
        }
        let bad = || format!("the model has a layer that isn't read: {op}");
        // The first picture is the one no layer gave.
        let from = ins.first().map(|n| is.get(n).copied().unwrap_or(0)).ok_or_else(bad)?;
        let given = |k: usize| ins.get(k).and_then(|n| all.get(n));
        let same = |name: &str, v: u64| with.get(name).is_none_or(|a| a.iter().all(|x| *x == v));
        let shape = self.pictures.get(from).copied().ok_or_else(bad)?;
        let to = self.pictures.len();
        let mut keep = |v: &[f32]| {
            let at = self.weights.len();
            self.weights.extend_from_slice(v);
            at
        };
        let plain = same("group", 1) && same("dilations", 1);
        let (step, made) = match op.as_str() {
            "Sub" | "Div" if self.steps.is_empty() => {
                let v: [f32; 3] = given(1).and_then(|v| v.1.as_slice().try_into().ok()).ok_or_else(bad)?;
                if op == "Sub" {
                    self.mean = v;
                } else {
                    self.spread = v;
                }
                is.insert(out, from);
                return Ok(());
            }
            // Worked out at the end, over the three pictures given.
            "Sigmoid" => {
                is.insert(out, from);
                return Ok(());
            }
            "Relu" => {
                self.steps.push(Step::Relu { from, to: from });
                is.insert(out, from);
                return Ok(());
            }
            "Conv" | "ConvTranspose" => {
                let ((dims, k), (_, add)) = (given(1).ok_or_else(bad)?, given(2).ok_or_else(bad)?);
                let turned = op == "ConvTranspose";
                let &[a, b, side, high] = dims.as_slice() else { return Err(bad()) };
                let (ci, co) = if turned { (a, b) } else { (b, a) };
                if ci != shape.channels || side != high || add.len() != co || !plain {
                    return Err(bad());
                }
                let (k, b) = (keep(k), keep(add));
                match (turned, side) {
                    (false, 3) if same("pads", 1) && same("strides", 1) => {
                        (Step::Conv3 { from, to, ci, co, k, b }, Shape { channels: co, ..shape })
                    }
                    (false, 1) if same("pads", 0) && same("strides", 1) => {
                        (Step::Conv1 { from, to, ci, co, k, b }, Shape { channels: co, ..shape })
                    }
                    (true, 2) if same("pads", 0) && same("strides", 2) && shape.down > 1 => {
                        (Step::Up2 { from, to, ci, co, k, b }, Shape { channels: co, down: shape.down / 2 })
                    }
                    _ => return Err(bad()),
                }
            }
            "MaxPool" if same("kernel_shape", 2) && same("strides", 2) && same("pads", 0) => {
                (Step::Pool2 { from, to }, Shape { down: shape.down * 2, ..shape })
            }
            "Concat" if same("axis", 1) && ins.len() == 2 => {
                let with = is.get(&ins[1]).copied().ok_or_else(bad)?;
                let other = self.pictures.get(with).filter(|p| p.down == shape.down).ok_or_else(bad)?;
                (Step::Join { from, with, to }, Shape { channels: shape.channels + other.channels, ..shape })
            }
            _ => return Err(bad()),
        };
        if made.down > 16 {
            return Err(bad());
        }
        self.steps.push(step);
        self.pictures.push(made);
        is.insert(out, to);
        Ok(())
    }

    /// The three pictures (field, edge, how deep in the field; each 0 to 1 once squashed) of a piece
    /// `side` wide and high, whose colours are made ready.
    fn run(&self, side: usize, piece: &[f32]) -> Vec<f32> {
        let mut at: Vec<Vec<f32>> = self.pictures.iter().map(|p| vec![0.0; p.channels * (side / p.down).pow(2)]).collect();
        at[0].copy_from_slice(piece);
        let w = &self.weights;
        for s in &self.steps {
            let from = s.from();
            let p = self.pictures[from];
            let h = side / p.down;
            // Taken out while it is written to; what it is made from comes before it.
            let mut out = std::mem::take(&mut at[s.to()]);
            match *s {
                Step::Conv3 { ci, co, k, b, .. } => conv3(&at[from], ci, h, &w[k..k + ci * co * 9], &w[b..b + co], &mut out),
                Step::Conv1 { ci, co, k, b, .. } => conv1(&at[from], h * h, &w[k..k + ci * co], &w[b..b + co], &mut out),
                Step::Up2 { ci, co, k, b, .. } => up2(&at[from], h, &w[k..k + ci * co * 4], &w[b..b + co], &mut out),
                Step::Pool2 { .. } => pool2(&at[from], h, &mut out),
                Step::Relu { .. } => out.iter_mut().for_each(|v| *v = v.max(0.0)),
                Step::Join { with, .. } => {
                    let (a, b) = out.split_at_mut(at[from].len());
                    a.copy_from_slice(&at[from]);
                    b.copy_from_slice(&at[with]);
                }
            }
            at[s.to()] = out;
        }
        self.steps.last().map(|s| std::mem::take(&mut at[s.to()])).unwrap_or_default()
    }
}

impl Step {
    fn from(&self) -> usize {
        match *self {
            Step::Conv3 { from, .. }
            | Step::Conv1 { from, .. }
            | Step::Up2 { from, .. }
            | Step::Pool2 { from, .. }
            | Step::Relu { from, .. }
            | Step::Join { from, .. } => from,
        }
    }
    fn to(&self) -> usize {
        match *self {
            Step::Conv3 { to, .. }
            | Step::Conv1 { to, .. }
            | Step::Up2 { to, .. }
            | Step::Pool2 { to, .. }
            | Step::Relu { to, .. }
            | Step::Join { to, .. } => to,
        }
    }
}

// --------------------------------------------------------------------------------- the layers

/// Three by three, a border of nothing round the picture.
fn conv3(from: &[f32], ci: usize, h: usize, k: &[f32], b: &[f32], out: &mut [f32]) {
    let r = h + 2;
    let mut room = vec![0.0f32; ci * r * r];
    for (c, p) in from.chunks_exact(h * h).enumerate() {
        for (y, row) in p.chunks_exact(h).enumerate() {
            let a = (c * r + y + 1) * r + 1;
            room[a..a + h].copy_from_slice(row);
        }
    }
    for y in 0..h {
        for ((add, k), out) in b.iter().zip(k.chunks_exact(ci * 9)).zip(out.chunks_exact_mut(h * h)) {
            let row = &mut out[y * h..(y + 1) * h];
            row.fill(*add);
            for (k, p) in k.as_chunks::<9>().0.iter().zip(room.chunks_exact(r * r)) {
                let line = |d: usize| {
                    let l = &p[(y + d) * r..(y + d + 1) * r];
                    (&l[..h], &l[1..h + 1], &l[2..h + 2])
                };
                let ((a0, a1, a2), (b0, b1, b2), (c0, c1, c2)) = (line(0), line(1), line(2));
                for (x, v) in row.iter_mut().enumerate() {
                    *v += k[0] * a0[x]
                        + k[1] * a1[x]
                        + k[2] * a2[x]
                        + k[3] * b0[x]
                        + k[4] * b1[x]
                        + k[5] * b2[x]
                        + k[6] * c0[x]
                        + k[7] * c1[x]
                        + k[8] * c2[x];
                }
            }
        }
    }
}

fn conv1(from: &[f32], n: usize, k: &[f32], b: &[f32], out: &mut [f32]) {
    let ci = k.len() / b.len();
    for ((add, k), out) in b.iter().zip(k.chunks_exact(ci)).zip(out.chunks_exact_mut(n)) {
        out.fill(*add);
        for (k, p) in k.iter().zip(from.chunks_exact(n)) {
            out.iter_mut().zip(p).for_each(|(v, q)| *v += k * q);
        }
    }
}

/// Twice the size: each number spread over two by two.
fn up2(from: &[f32], h: usize, k: &[f32], b: &[f32], out: &mut [f32]) {
    let co = b.len();
    for (o, (add, out)) in b.iter().zip(out.chunks_exact_mut(4 * h * h)).enumerate() {
        out.fill(*add);
        for (c, p) in from.chunks_exact(h * h).enumerate() {
            let k = &k[(c * co + o) * 4..][..4];
            for (row, two) in p.chunks_exact(h).zip(out.chunks_exact_mut(4 * h)) {
                let (top, foot) = two.split_at_mut(2 * h);
                for ((q, a), b) in row.iter().zip(top.as_chunks_mut::<2>().0).zip(foot.as_chunks_mut::<2>().0) {
                    a[0] += k[0] * q;
                    a[1] += k[1] * q;
                    b[0] += k[2] * q;
                    b[1] += k[3] * q;
                }
            }
        }
    }
}

/// Half the size: the greatest of two by two.
fn pool2(from: &[f32], h: usize, out: &mut [f32]) {
    let pairs = from.chunks_exact(2 * h).flat_map(|two| {
        let (a, b) = two.split_at(h);
        a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0)
    });
    for (v, (a, b)) in out.iter_mut().zip(pairs) {
        *v = a[0].max(a[1]).max(b[0]).max(b[1]);
    }
}

// ------------------------------------------------------------------------------ a whole picture

/// What the model says of a picture: how like a field each pixel is, and how like a field's edge.
#[derive(Default)]
pub(crate) struct Seen {
    pub w: usize,
    pub h: usize,
    pub field: Vec<f32>,
    pub edge: Vec<f32>,
}

/// Pieces worked out so far, each its number and its pictures.
type Pieces = Arc<Mutex<Vec<(usize, Result<Vec<f32>, String>)>>>;

/// A picture to be read a piece at a time, by whoever has the time.
pub struct Job {
    pub net: Arc<Net>,
    /// The pieces' side, and how many there are.
    pub side: usize,
    pub count: usize,
    rgb: Arc<Vec<[u8; 3]>>,
    w: usize,
    places: Vec<(usize, usize)>,
    /// Gone once nobody waits for it.
    come: Weak<Mutex<Vec<(usize, Result<Vec<f32>, String>)>>>,
}

/// Runs a [`Job`] elsewhere ([`crate::Services::field_net`]).
pub type Runner = Box<dyn Fn(Arc<Job>)>;

impl Job {
    /// Piece `k`, its colours made ready: three pictures one after another. None past the last, or
    /// once nobody waits.
    pub fn piece(&self, k: usize) -> Option<Vec<f32>> {
        let &(x, y) = self.places.get(k).filter(|_| self.come.strong_count() > 0)?;
        let mut out = Vec::with_capacity(3 * self.side * self.side);
        for c in 0..3 {
            for r in 0..self.side {
                let row = self.rgb.get((y + r) * self.w + x..)?.get(..self.side)?;
                out.extend(row.iter().map(|p| (f32::from(p[c]) / 255.0 - self.net.mean[c]) / self.net.spread[c]));
            }
        }
        Some(out)
    }

    /// Piece `k` is worked out, or can't be: its pictures as the model leaves them.
    pub fn done(&self, k: usize, r: Result<Vec<f32>, String>) {
        if let Some(c) = self.come.upgrade() {
            c.lock().unwrap_or_else(PoisonError::into_inner).push((k, r));
        }
    }
}

/// A picture being read by the model.
pub(crate) struct Reading {
    w: usize,
    h: usize,
    /// Where each piece goes.
    places: Vec<(usize, usize)>,
    come: Pieces,
    pub done: usize,
    sum: [Vec<f32>; 2],
    weight: Vec<f32>,
}

/// Where pieces start along a side of `n`: evenly, the last ending with the side.
fn starts(n: usize) -> Vec<usize> {
    let end = n.saturating_sub(SIDE);
    let k = end.div_ceil(SIDE - OVER);
    (0..=k).map(|i| (end * i).checked_div(k).unwrap_or(0)).collect()
}

impl Reading {
    /// Starts reading a picture at least [`SIDE`] wide and high.
    pub(crate) fn start(net: Arc<Net>, rgb: Arc<Vec<[u8; 3]>>, w: usize, runner: Option<&Runner>) -> Result<Reading, String> {
        let h = rgb.len() / w;
        if w < SIDE || h < SIDE {
            return Err("the picture is too small".into());
        }
        let places: Vec<(usize, usize)> = starts(h).iter().flat_map(|y| starts(w).into_iter().map(move |x| (x, *y))).collect();
        let come = Pieces::default();
        let job = Job { net, side: SIDE, count: places.len(), rgb, w, places: places.clone(), come: Arc::downgrade(&come) };
        match runner {
            Some(run) => run(Arc::new(job)),
            None => threads(Arc::new(job))?,
        }
        Ok(Reading { w, h, places, come, done: 0, sum: [vec![0.0; w * h], vec![0.0; w * h]], weight: vec![0.0; w * h] })
    }

    pub(crate) fn all(&self) -> usize {
        self.places.len()
    }

    /// Lands the pieces done; the whole once it is.
    pub(crate) fn poll(&mut self) -> Option<Result<Seen, String>> {
        let come = std::mem::take(&mut *self.come.lock().unwrap_or_else(PoisonError::into_inner));
        // The middle of a piece counts most, its rim hardly: pieces fade into each other.
        let fade = |i: usize| (std::f32::consts::PI * (i as f32 + 1.0) / (SIDE as f32 + 1.0)).sin().powi(2);
        for (k, r) in come {
            let piece = match r {
                Ok(p) if p.len() >= 2 * SIDE * SIDE => p,
                Ok(_) => return Some(Err("the model's answer is too short".into())),
                Err(e) => return Some(Err(e)),
            };
            let Some(&(x0, y0)) = self.places.get(k) else { continue };
            for (i, (a, b)) in piece[..SIDE * SIDE].iter().zip(&piece[SIDE * SIDE..]).enumerate() {
                let (x, y) = (i % SIDE, i / SIDE);
                let (at, f) = ((y0 + y) * self.w + x0 + x, (fade(x) * fade(y)).max(1e-3));
                for (sum, v) in self.sum.iter_mut().zip([a, b]) {
                    sum[at] += f / (1.0 + (-v).exp());
                }
                self.weight[at] += f;
            }
            self.done += 1;
        }
        if self.done < self.places.len() {
            return None;
        }
        let [field, edge] = std::mem::take(&mut self.sum).map(|s| s.iter().zip(&self.weight).map(|(v, f)| v / f.max(1e-6)).collect());
        Some(Ok(Seen { w: self.w, h: self.h, field, edge }))
    }
}

/// The pieces worked out by threads, one fewer than the computer has.
fn threads(job: Arc<Job>) -> Result<(), String> {
    let n = rustgis_engine::data::threads::for_items(job.count).min(8);
    let next = Arc::new(AtomicUsize::new(0));
    for _ in 0..n {
        let (job, next) = (job.clone(), next.clone());
        let work = move || {
            loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                let Some(piece) = job.piece(k) else { return };
                job.done(k, Ok(job.net.run(job.side, &piece)));
            }
        };
        std::thread::Builder::new().name("field model".into()).spawn(work).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The model, once it is here: built in on the desktop, fetched the first time it is asked for in
/// the browser.
pub(crate) fn model() -> Result<Option<Arc<Net>>, String> {
    static NET: std::sync::OnceLock<Result<Arc<Net>, String>> = std::sync::OnceLock::new();
    if let Some(n) = NET.get() {
        return n.clone().map(Some);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let bytes: &[u8] = include_bytes!("../../data/cambodia_field_boundary.onnx");
    #[cfg(target_arch = "wasm32")]
    let bytes: &[u8] = {
        use rustgis_engine::data::bundled::{Bundle, failure, get, not_ready};
        let Some(b) = get(Bundle::FieldModel) else {
            if let Some(why) = failure(Bundle::FieldModel) {
                return Err(why);
            }
            // Asks for it.
            let _ = not_ready(Bundle::FieldModel);
            return Ok(None);
        };
        b
    };
    NET.get_or_init(|| Net::read(bytes).map(Arc::new)).clone().map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At a channel, a row and a column.
    const WANT: [((usize, usize, usize), f32); 6] = [
        ((0, 3, 5), 0.757477),
        ((0, 16, 16), 0.947915),
        ((1, 8, 20), 0.02396),
        ((1, 30, 2), 0.230264),
        ((2, 12, 12), 0.502113),
        ((2, 25, 31), 0.504032),
    ];

    #[test]
    fn the_model_is_read_and_says_what_onnx_says() {
        let net = model().unwrap().unwrap();
        assert_eq!((net.steps.len(), net.weights.len()), (18 + 18 + 1 + 4 + 4 + 4, 925_113 - 6));
        // A small piece of a made-up picture; the numbers are onnxruntime's.
        let n = 32;
        let piece: Vec<f32> = (0..3 * n * n)
            .map(|i| {
                let (c, y, x) = (i / (n * n), i / n % n, i % n);
                let v = ((x * 7 + y * 13 + c * 29) % 64) as f32 / 63.0;
                (v - net.mean[c]) / net.spread[c]
            })
            .collect();
        let out = net.run(n, &piece);
        let at = |c: usize, y: usize, x: usize| 1.0 / (1.0 + (-out[(c * n + y) * n + x]).exp());
        for ((c, y, x), want) in WANT {
            assert!((at(c, y, x) - want).abs() < 1e-4, "{c} {y} {x}: {} for {want}", at(c, y, x));
        }
        assert!(Net::read(b"not a model").is_err());
    }

    #[test]
    fn pieces_cover_a_picture() {
        assert_eq!(starts(256), [0]);
        assert_eq!(starts(768), [0, 170, 341, 512]);
        // Joined, pieces that say the same give that.
        let mut r = Reading {
            w: 300,
            h: 256,
            places: vec![(0, 0), (44, 0)],
            come: Pieces::default(),
            done: 0,
            sum: [vec![0.0; 300 * 256], vec![0.0; 300 * 256]],
            weight: vec![0.0; 300 * 256],
        };
        let piece = vec![0.0; 3 * SIDE * SIDE];
        r.come.lock().unwrap().push((1, Ok(piece.clone())));
        assert!(r.poll().is_none());
        r.come.lock().unwrap().push((0, Ok(piece)));
        let s = r.poll().unwrap().unwrap();
        assert!(s.field.iter().chain(&s.edge).all(|v| (v - 0.5).abs() < 1e-5));
    }
}
