//! A random forest (Breiman 2001) over the point features: trained on clouds someone classified
//! (one corrected area of a survey), it classifies the rest the same way, including classes of
//! their own (tents, barriers, kerbstones…), and says how sure it is. The model is saved as JSON
//! with its trees packed, to train once and use on every tile and survey.

use serde::{Deserialize, Serialize};

use crate::features::{COUNT, Features, NAMES};
use crate::{Ctl, PcError, Result, par_ranges};

/// Training settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrainParams {
    pub trees: usize,
    pub max_depth: usize,
    pub min_leaf: usize,
    /// At most this many points of each class are trained on (an even mix of classes).
    pub per_class: usize,
    pub seed: u64,
}

impl Default for TrainParams {
    fn default() -> Self {
        TrainParams { trees: 40, max_depth: 18, min_leaf: 4, per_class: 6000, seed: 7 }
    }
}

/// One tree, its nodes packed: a split's feature and threshold and its two children, or a leaf's
/// class (its index in the model's classes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    feature: Vec<u16>,
    threshold: Vec<f32>,
    left: Vec<u32>,
    right: Vec<u32>,
    /// 255 for a split.
    leaf: Vec<u8>,
}

const SPLIT: u8 = 255;

impl Tree {
    fn predict(&self, row: &[f32]) -> u8 {
        let mut at = 0usize;
        for _ in 0..64 {
            let leaf = self.leaf.get(at).copied().unwrap_or(0);
            if leaf != SPLIT {
                return leaf;
            }
            let f = usize::from(self.feature.get(at).copied().unwrap_or(0));
            let t = self.threshold.get(at).copied().unwrap_or(0.0);
            at = if row.get(f).copied().unwrap_or(0.0) <= t {
                self.left.get(at).copied().unwrap_or(0)
            } else {
                self.right.get(at).copied().unwrap_or(0)
            } as usize;
        }
        0
    }

    fn pack(&self) -> String {
        let mut b = Vec::with_capacity(self.leaf.len() * 15);
        for k in 0..self.leaf.len() {
            b.extend_from_slice(&self.feature.get(k).copied().unwrap_or(0).to_le_bytes());
            b.extend_from_slice(&self.threshold.get(k).copied().unwrap_or(0.0).to_le_bytes());
            b.extend_from_slice(&self.left.get(k).copied().unwrap_or(0).to_le_bytes());
            b.extend_from_slice(&self.right.get(k).copied().unwrap_or(0).to_le_bytes());
            b.push(self.leaf.get(k).copied().unwrap_or(0));
        }
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(b)
    }

    fn unpack(s: &str, classes: usize) -> Option<Tree> {
        use base64::Engine;
        let b = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
        if b.len() % 15 != 0 {
            return None;
        }
        let n = b.len() / 15;
        let mut t = Tree::default();
        for c in b.as_chunks::<15>().0 {
            let f = u16::from_le_bytes(c.get(0..2)?.try_into().ok()?);
            let th = f32::from_le_bytes(c.get(2..6)?.try_into().ok()?);
            let l = u32::from_le_bytes(c.get(6..10)?.try_into().ok()?);
            let r = u32::from_le_bytes(c.get(10..14)?.try_into().ok()?);
            let leaf = *c.get(14)?;
            // Every child within the tree, every leaf a class.
            if leaf == SPLIT && (l as usize >= n || r as usize >= n || usize::from(f) >= COUNT)
                || leaf != SPLIT && usize::from(leaf) >= classes
            {
                return None;
            }
            t.feature.push(f);
            t.threshold.push(th);
            t.left.push(l);
            t.right.push(r);
            t.leaf.push(leaf);
        }
        Some(t)
    }
}

/// A trained forest.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// The classes it gives, in the order the trees' leaves name them.
    pub classes: Vec<u8>,
    pub trees: Vec<Tree>,
    /// Points trained on, by class.
    pub trained: Vec<(u8, usize)>,
    /// The share of training points the trees that didn't see them classify right (out of bag).
    pub accuracy: f64,
    /// How much each feature's splits sorted the classes (summing to 1).
    pub importance: Vec<f64>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    format: String,
    version: u32,
    features: Vec<String>,
    classes: Vec<u8>,
    trained: Vec<(u8, usize)>,
    accuracy: f64,
    importance: Vec<f64>,
    trees: Vec<String>,
}

const FORMAT: &str = "khgis-pointcloud-forest";
const VERSION: u32 = 1;

impl Model {
    pub fn to_json(&self) -> String {
        let saved = Saved {
            format: FORMAT.into(),
            version: VERSION,
            features: NAMES.iter().map(|s| s.to_string()).collect(),
            classes: self.classes.clone(),
            trained: self.trained.clone(),
            accuracy: self.accuracy,
            importance: self.importance.clone(),
            trees: self.trees.iter().map(Tree::pack).collect(),
        };
        serde_json::to_string(&saved).unwrap_or_default()
    }

    /// Reads a saved model; one from a newer KHGIS, or for other features, is refused.
    pub fn from_json(text: &str) -> Result<Model> {
        let s: Saved = serde_json::from_str(text).map_err(|e| PcError::Format(format!("not a KHGIS point cloud model: {e}")))?;
        if s.format != FORMAT {
            return Err(PcError::Format("not a KHGIS point cloud model".into()));
        }
        if s.version > VERSION {
            return Err(PcError::Format(format!("the model is from a newer KHGIS (version {}): update KHGIS to use it", s.version)));
        }
        if s.features.len() != COUNT || s.features.iter().zip(NAMES).any(|(a, b)| a != b) {
            return Err(PcError::Format("the model was trained on other point features: train it again".into()));
        }
        if s.classes.is_empty() || s.classes.len() > 254 {
            return Err(PcError::Format("the model names no classes".into()));
        }
        let trees: Option<Vec<Tree>> = s.trees.iter().map(|t| Tree::unpack(t, s.classes.len())).collect();
        let trees = trees.filter(|t| !t.is_empty()).ok_or_else(|| PcError::Format("the model's trees are damaged".into()))?;
        Ok(Model { classes: s.classes, trees, trained: s.trained, accuracy: s.accuracy, importance: s.importance })
    }

    /// Each point's class and how many of the trees agreed (a share).
    pub fn predict(&self, f: &Features, n: usize, threads: usize, ctl: &Ctl) -> Result<(Vec<u8>, Vec<f32>)> {
        ctl.begin("Classifying with the model", n);
        let k = self.classes.len();
        let parts = par_ranges(n, threads, ctl, |r| {
            let mut votes = vec![0u16; k];
            let mut out = Vec::with_capacity(r.len());
            let len = r.len();
            for i in r {
                votes.iter_mut().for_each(|v| *v = 0);
                let row = f.row(i);
                for t in &self.trees {
                    if let Some(v) = votes.get_mut(usize::from(t.predict(row))) {
                        *v += 1;
                    }
                }
                let (best, nb) = votes.iter().enumerate().max_by_key(|(_, v)| **v).map_or((0, 0), |(c, v)| (c, *v));
                out.push((self.classes.get(best).copied().unwrap_or(1), f32::from(nb) / self.trees.len().max(1) as f32));
            }
            ctl.advance(len);
            Ok(out)
        })?;
        Ok(parts.into_iter().flatten().unzip())
    }
}

/// A small, fast random number generator (SplitMix64): the same forest from the same seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

/// Trains a forest on the points' features and classes (points of class 0, never classified, and
/// classes with fewer than 20 points are left out).
pub fn train(f: &Features, labels: &[u8], p: &TrainParams, threads: usize, ctl: &Ctl) -> Result<Model> {
    let n = labels.len().min(f.rows.len() / COUNT);
    let mut by_class: Vec<Vec<usize>> = vec![Vec::new(); 256];
    for (i, &c) in labels.iter().take(n).enumerate() {
        if c != 0
            && let Some(v) = by_class.get_mut(usize::from(c))
        {
            v.push(i);
        }
    }
    let mut rng = Rng(p.seed ^ 0x5EED);
    let mut classes = Vec::new();
    let mut sample: Vec<(usize, u8)> = Vec::new();
    let mut trained = Vec::new();
    for (c, idx) in by_class.iter_mut().enumerate() {
        if idx.len() < 20 {
            continue;
        }
        // An even sample of each class (a partial shuffle).
        let take = idx.len().min(p.per_class.max(50));
        for k in 0..take {
            let j = k + rng.below(idx.len() - k);
            idx.swap(k, j);
        }
        let ci = classes.len() as u8;
        classes.push(c as u8);
        trained.push((c as u8, take));
        sample.extend(idx.iter().take(take).map(|&i| (i, ci)));
    }
    if classes.len() < 2 {
        return Err(PcError::Other("training needs at least two classes of 20 points or more: classify part of a cloud first".into()));
    }
    if classes.len() > 254 {
        return Err(PcError::Other("too many classes to train on".into()));
    }
    let xs: Vec<f32> = sample.iter().flat_map(|(i, _)| f.row(*i).iter().copied()).collect();
    let ys: Vec<u8> = sample.iter().map(|(_, c)| *c).collect();
    let m = ys.len();
    let k = classes.len();
    let trees_n = p.trees.clamp(1, 500);
    ctl.begin("Training the model", trees_n);
    let built = par_ranges(trees_n, threads, ctl, |r| {
        let mut out = Vec::new();
        for t in r {
            ctl.check()?;
            let mut rng = Rng(p.seed.wrapping_mul(1_000_003).wrapping_add(t as u64));
            let boot: Vec<u32> = (0..m).map(|_| rng.below(m) as u32).collect();
            let mut inbag = vec![false; m];
            for &b in &boot {
                if let Some(x) = inbag.get_mut(b as usize) {
                    *x = true;
                }
            }
            let (tree, imp) = grow(&xs, &ys, k, boot, p, &mut rng);
            out.push((tree, imp, inbag));
            ctl.advance(1);
        }
        Ok(out)
    })?;
    let built: Vec<(Tree, Vec<f64>, Vec<bool>)> = built.into_iter().flatten().collect();
    // Out-of-bag accuracy and importance.
    let mut right = 0usize;
    let mut asked = 0usize;
    for i in 0..m {
        let mut votes = vec![0u32; k];
        let row = xs.get(i * COUNT..(i + 1) * COUNT).unwrap_or(&[]);
        for (t, _, inbag) in &built {
            if !inbag.get(i).copied().unwrap_or(true)
                && let Some(v) = votes.get_mut(usize::from(t.predict(row)))
            {
                *v += 1;
            }
        }
        if votes.iter().any(|v| *v > 0) {
            asked += 1;
            let best = votes.iter().enumerate().max_by_key(|(_, v)| **v).map_or(0, |(c, _)| c);
            if ys.get(i).copied() == Some(best as u8) {
                right += 1;
            }
        }
    }
    let mut importance = vec![0.0; COUNT];
    for (_, imp, _) in &built {
        for (a, b) in importance.iter_mut().zip(imp) {
            *a += b;
        }
    }
    let total: f64 = importance.iter().sum();
    if total > 0.0 {
        importance.iter_mut().for_each(|v| *v /= total);
    }
    Ok(Model {
        classes,
        trees: built.into_iter().map(|(t, ..)| t).collect(),
        trained,
        accuracy: if asked > 0 { right as f64 / asked as f64 } else { f64::NAN },
        importance,
    })
}

fn gini(counts: &[u32], n: u32) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let n = f64::from(n);
    1.0 - counts.iter().map(|c| (f64::from(*c) / n).powi(2)).sum::<f64>()
}

/// Grows one tree on the bootstrap `rows` (indices into the sample).
fn grow(xs: &[f32], ys: &[u8], k: usize, rows: Vec<u32>, p: &TrainParams, rng: &mut Rng) -> (Tree, Vec<f64>) {
    let mut t = Tree::default();
    let mut imp = vec![0.0; COUNT];
    let mtry = ((COUNT as f64).sqrt().ceil() as usize + 1).min(COUNT);
    let x = |i: u32, f: usize| xs.get(i as usize * COUNT + f).copied().unwrap_or(0.0);
    let y = |i: u32| ys.get(i as usize).copied().unwrap_or(0);
    // (node, rows, depth)
    let mut stack: Vec<(usize, Vec<u32>, usize)> = Vec::new();
    let new_node = |t: &mut Tree| {
        t.feature.push(0);
        t.threshold.push(0.0);
        t.left.push(0);
        t.right.push(0);
        t.leaf.push(0);
        t.leaf.len() - 1
    };
    let root = new_node(&mut t);
    stack.push((root, rows, 0));
    let mut sorted: Vec<(f32, u8)> = Vec::new();
    while let Some((node, rows, depth)) = stack.pop() {
        let mut counts = vec![0u32; k];
        for &i in &rows {
            if let Some(c) = counts.get_mut(usize::from(y(i))) {
                *c += 1;
            }
        }
        let n = rows.len() as u32;
        let majority = counts.iter().enumerate().max_by_key(|(_, c)| **c).map_or(0, |(c, _)| c) as u8;
        let parent = gini(&counts, n);
        if depth >= p.max_depth || rows.len() < 2 * p.min_leaf.max(1) || parent < 1e-9 {
            if let Some(l) = t.leaf.get_mut(node) {
                *l = majority;
            }
            continue;
        }
        // The best split among a few features.
        let mut best: Option<(f64, usize, f32)> = None;
        let mut feats: Vec<usize> = (0..COUNT).collect();
        for j in 0..mtry {
            let s = j + rng.below(COUNT - j);
            feats.swap(j, s);
        }
        for &f in feats.iter().take(mtry) {
            sorted.clear();
            sorted.extend(rows.iter().map(|&i| (x(i, f), y(i))));
            sorted.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut left = vec![0u32; k];
            let mut right = counts.clone();
            let min_leaf = p.min_leaf.max(1);
            for s in 0..sorted.len().saturating_sub(1) {
                let (v, c) = sorted[s];
                if let (Some(l), Some(r)) = (left.get_mut(usize::from(c)), right.get_mut(usize::from(c))) {
                    *l += 1;
                    *r = r.saturating_sub(1);
                }
                let next = sorted[s + 1].0;
                if next <= v || s + 1 < min_leaf || sorted.len() - s - 1 < min_leaf {
                    continue;
                }
                let (nl, nr) = ((s + 1) as u32, (sorted.len() - s - 1) as u32);
                let score = (f64::from(nl) * gini(&left, nl) + f64::from(nr) * gini(&right, nr)) / f64::from(n);
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, f, (v + next) / 2.0));
                }
            }
        }
        let Some((score, f, thr)) = best.filter(|b| b.0 < parent - 1e-9) else {
            if let Some(l) = t.leaf.get_mut(node) {
                *l = majority;
            }
            continue;
        };
        if let Some(v) = imp.get_mut(f) {
            *v += (parent - score) * f64::from(n);
        }
        let (lrows, rrows): (Vec<u32>, Vec<u32>) = rows.iter().partition(|&&i| x(i, f) <= thr);
        let (l, r) = (new_node(&mut t), new_node(&mut t));
        if let (Some(a), Some(b), Some(c), Some(d), Some(e)) =
            (t.feature.get_mut(node), t.threshold.get_mut(node), t.left.get_mut(node), t.right.get_mut(node), t.leaf.get_mut(node))
        {
            *a = f as u16;
            *b = thr;
            *c = l as u32;
            *d = r as u32;
            *e = SPLIT;
        }
        stack.push((l, lrows, depth + 1));
        stack.push((r, rrows, depth + 1));
    }
    (t, imp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forest_learns_and_saves() {
        // Two classes told apart by feature 0 (height) and feature 3 (scattering).
        let n = 3000;
        let mut rows = Vec::with_capacity(n * COUNT);
        let mut labels = Vec::new();
        let mut rng = Rng(1);
        for i in 0..n {
            let tall = i % 3 == 0;
            for f in 0..COUNT {
                let noise = (rng.below(1000) as f32) / 1000.0;
                rows.push(match f {
                    0 => {
                        if tall {
                            8.0 + noise
                        } else {
                            0.2 + noise
                        }
                    }
                    3 => {
                        if tall {
                            0.05 * noise
                        } else {
                            0.5 + 0.2 * noise
                        }
                    }
                    _ => noise,
                });
            }
            labels.push(if tall { 6 } else { 5 });
        }
        let feats = Features { rows };
        let p = TrainParams { trees: 12, ..TrainParams::default() };
        let m = train(&feats, &labels, &p, 2, &Ctl::default()).unwrap();
        assert!(m.accuracy > 0.98, "{}", m.accuracy);
        assert!(m.importance[0] + m.importance[3] > 0.8);
        let (pred, conf) = m.predict(&feats, n, 2, &Ctl::default()).unwrap();
        assert_eq!(pred.iter().zip(&labels).filter(|(a, b)| a == b).count(), n);
        assert!(conf.iter().all(|c| *c > 0.5));
        let back = Model::from_json(&m.to_json()).unwrap();
        assert_eq!(back, m);
        // The same seed, the same forest, on any number of threads.
        assert_eq!(train(&feats, &labels, &p, 1, &Ctl::default()).unwrap(), m);
        assert!(Model::from_json("{}").is_err());
        let newer = m.to_json().replace("\"version\":1", "\"version\":9");
        assert!(Model::from_json(&newer).unwrap_err().to_string().contains("newer"));
    }
}
