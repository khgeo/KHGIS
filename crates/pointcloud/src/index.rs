//! Neighbour searches: the points sorted into cubes (or squares) of a fixed size, each cube's
//! points found by binary search over the sorted cube keys. Built once, read by every thread.

use crate::PointCloud;

/// A grid index over a cloud's points, in 3D (cubes) or 2D (columns).
pub struct GridIndex {
    cell: f64,
    origin: [f64; 3],
    dims: [u64; 3],
    three_d: bool,
    /// The point indices, in key order.
    order: Vec<u32>,
    /// Each occupied cell's key and the start of its points in `order`, in key order.
    keys: Vec<u64>,
    starts: Vec<u32>,
}

impl GridIndex {
    /// An index of cubes of `cell` metres (3D) or columns of `cell` metres (2D, `three_d` false).
    pub fn new(pc: &PointCloud, cell: f64, three_d: bool) -> GridIndex {
        let cell = if cell.is_finite() && cell > 0.0 { cell } else { 1.0 };
        let b = pc.bounds();
        let origin = if pc.is_empty() { [0.0; 3] } else { [b[0], b[1], b[2]] };
        let span = |lo: f64, hi: f64| if hi >= lo { ((hi - lo) / cell).floor() as u64 + 1 } else { 1 };
        let dims = [span(b[0], b[3]).max(1), span(b[1], b[4]).max(1), if three_d { span(b[2], b[5]).max(1) } else { 1 }];
        let mut keyed: Vec<(u64, u32)> = Vec::with_capacity(pc.len());
        for i in 0..pc.len().min(u32::MAX as usize) {
            if let Some(k) = key_of(pc.x[i], pc.y[i], pc.z[i], origin, cell, dims, three_d) {
                keyed.push((k, i as u32));
            }
        }
        keyed.sort_unstable();
        let mut keys = Vec::new();
        let mut starts = Vec::new();
        let mut order = Vec::with_capacity(keyed.len());
        for (j, (k, i)) in keyed.iter().enumerate() {
            if keys.last() != Some(k) {
                keys.push(*k);
                starts.push(j as u32);
            }
            order.push(*i);
        }
        GridIndex { cell, origin, dims, three_d, order, keys, starts }
    }

    /// The points of the cell at (ix, iy, iz).
    fn cell_points(&self, ix: i64, iy: i64, iz: i64) -> &[u32] {
        if ix < 0 || iy < 0 || iz < 0 || ix as u64 >= self.dims[0] || iy as u64 >= self.dims[1] || iz as u64 >= self.dims[2] {
            return &[];
        }
        let k = (iz as u64 * self.dims[1] + iy as u64) * self.dims[0] + ix as u64;
        match self.keys.binary_search(&k) {
            Ok(at) => {
                let a = self.starts.get(at).copied().unwrap_or(0) as usize;
                let b = self.starts.get(at + 1).map_or(self.order.len(), |s| *s as usize);
                self.order.get(a..b).unwrap_or(&[])
            }
            Err(_) => &[],
        }
    }

    fn cell_of(&self, x: f64, y: f64, z: f64) -> (i64, i64, i64) {
        let f = |v: f64, o: f64| ((v - o) / self.cell).floor() as i64;
        (f(x, self.origin[0]), f(y, self.origin[1]), if self.three_d { f(z, self.origin[2]) } else { 0 })
    }

    /// Calls `f` with each point within `r` of (x, y, z) (in 2D, of (x, y)) and its squared
    /// distance. `r` above the cell size searches more cells.
    pub fn within(&self, pc: &PointCloud, x: f64, y: f64, z: f64, r: f64, mut f: impl FnMut(usize, f64)) {
        let reach = (r / self.cell).ceil().max(1.0) as i64;
        let (cx, cy, cz) = self.cell_of(x, y, z);
        let r2 = r * r;
        let zr = if self.three_d { reach } else { 0 };
        for dz in -zr..=zr {
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    for &j in self.cell_points(cx + dx, cy + dy, cz + dz) {
                        let j = j as usize;
                        let (Some(px), Some(py), Some(pz)) = (pc.x.get(j), pc.y.get(j), pc.z.get(j)) else { continue };
                        let d2 = if self.three_d {
                            (px - x).powi(2) + (py - y).powi(2) + (pz - z).powi(2)
                        } else {
                            (px - x).powi(2) + (py - y).powi(2)
                        };
                        if d2 <= r2 {
                            f(j, d2);
                        }
                    }
                }
            }
        }
    }

    /// The `k` nearest points within `r` of (x, y, z), nearest first, into `out` (cleared).
    pub fn nearest(&self, pc: &PointCloud, x: f64, y: f64, z: f64, r: f64, k: usize, out: &mut Vec<(f64, usize)>) {
        out.clear();
        self.within(pc, x, y, z, r, |j, d2| out.push((d2, j)));
        if out.len() > k {
            out.select_nth_unstable_by(k, |a, b| a.0.total_cmp(&b.0));
            out.truncate(k);
        }
        out.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// The occupied cells, each as its point indices.
    pub fn cells(&self) -> impl Iterator<Item = &[u32]> + '_ {
        (0..self.keys.len()).map(move |at| {
            let a = self.starts.get(at).copied().unwrap_or(0) as usize;
            let b = self.starts.get(at + 1).map_or(self.order.len(), |s| *s as usize);
            self.order.get(a..b).unwrap_or(&[])
        })
    }
}

fn key_of(x: f64, y: f64, z: f64, origin: [f64; 3], cell: f64, dims: [u64; 3], three_d: bool) -> Option<u64> {
    if !(x.is_finite() && y.is_finite() && z.is_finite()) {
        return None;
    }
    let ix = ((x - origin[0]) / cell).floor();
    let iy = ((y - origin[1]) / cell).floor();
    let iz = if three_d { ((z - origin[2]) / cell).floor() } else { 0.0 };
    if ix < 0.0 || iy < 0.0 || iz < 0.0 {
        return None;
    }
    let (ix, iy, iz) = (ix as u64, iy as u64, iz as u64);
    if ix >= dims[0] || iy >= dims[1] || iz >= dims[2] {
        return None;
    }
    Some((iz * dims[1] + iy) * dims[0] + ix)
}
