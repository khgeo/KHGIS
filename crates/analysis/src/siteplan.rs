//! Site planning: a site's land lots (a ring road, streets, blocks two lots deep, numbered lots,
//! a house and a tree on each) or its car park (aisles and stalls at an angle, turned to hold the
//! most), as TestFit-style test fits drawn from the site's outline alone.
//!
//! Everything here is in metres on a plane (x east, y north). A layout is built in its own frame:
//! `u` along the streets (or the parking aisles) and `v` across them, turned by an angle given
//! in degrees clockwise from north, the way the streets run.

use geo::{Area, BooleanOps, LineString, MultiPolygon, Polygon};

/// A ring of points (closed or not), in metres.
pub type Ring = Vec<[f64; 2]>;
/// A polygon: its outside ring, then its holes.
pub type Poly = Vec<Ring>;

/// How land lots are laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct LotsParams {
    /// Road width, sidewalks included (metres).
    pub road: f64,
    /// A lot's width along its street.
    pub lot_width: f64,
    /// A lot's depth from its street.
    pub lot_depth: f64,
    /// Lots along a block before a cross street.
    pub block_lots: usize,
    /// A road all round inside the site's edge.
    pub ring_road: bool,
    /// The way the streets run, degrees clockwise from north; `None`: along the site's longest side.
    pub angle: Option<f64>,
    /// A house's distance from its street.
    pub setback: f64,
    /// A house's width along the street and its depth.
    pub house_width: f64,
    pub house_depth: f64,
}

impl Default for LotsParams {
    fn default() -> Self {
        LotsParams {
            road: 8.0,
            lot_width: 10.0,
            lot_depth: 20.0,
            block_lots: 10,
            ring_road: true,
            angle: None,
            setback: 3.0,
            house_width: 7.0,
            house_depth: 11.0,
        }
    }
}

/// A lot: its outline, area, block, and whether it is a whole lot (not cut by the site's edge).
#[derive(Clone, Debug, PartialEq)]
pub struct Lot {
    pub poly: Poly,
    pub area: f64,
    pub block: usize,
    pub whole: bool,
}

/// A house's footprint on lot `lot`.
#[derive(Clone, Debug, PartialEq)]
pub struct House {
    pub ring: Ring,
    pub lot: usize,
}

/// Land lots planned on a site.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LotsPlan {
    /// The way the streets run (degrees clockwise from north).
    pub angle: f64,
    pub roads: Vec<Poly>,
    /// Land in blocks that makes no lot (corners, slivers): green.
    pub open: Vec<Poly>,
    pub lots: Vec<Lot>,
    pub houses: Vec<House>,
    pub trees: Vec<[f64; 2]>,
    pub blocks: usize,
    /// The streets' centre lines (the ring road's too), where the road markings go.
    pub lanes: Vec<Vec<[f64; 2]>>,
}

/// How a car park is laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct ParkParams {
    pub stall_width: f64,
    pub stall_length: f64,
    /// The aisle between two rows of stalls (and the lane round the edge).
    pub aisle: f64,
    /// The stalls' angle to the aisle: 90 (straight in), 60 or 45.
    pub stall_angle: f64,
    /// Planting kept along the site's edge.
    pub setback: f64,
    /// The way the aisles run; `None`: the way that holds the most stalls.
    pub orientation: Option<f64>,
    /// Where cars come in (accessible and EV stalls are the nearest it); `None`: the middle of
    /// the site's longest side.
    pub entrance: Option<[f64; 2]>,
    /// Accessible stalls; `None`: one for each 25 stalls (at least one).
    pub accessible: Option<usize>,
    /// The share of stalls with EV charging, 0 to 1.
    pub ev_share: f64,
}

impl Default for ParkParams {
    fn default() -> Self {
        ParkParams {
            stall_width: 2.5,
            stall_length: 5.0,
            aisle: 6.0,
            stall_angle: 90.0,
            setback: 1.5,
            orientation: None,
            entrance: None,
            accessible: None,
            ev_share: 0.05,
        }
    }
}

/// What a stall is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StallKind {
    Standard,
    Accessible,
    Ev,
}

impl StallKind {
    pub fn name(self) -> &'static str {
        match self {
            StallKind::Standard => "standard",
            StallKind::Accessible => "accessible",
            StallKind::Ev => "ev",
        }
    }
}

/// A parking stall: its outline, middle, the way a parked car faces (degrees clockwise from
/// north) and its kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Stall {
    pub ring: Ring,
    pub center: [f64; 2],
    pub heading: f64,
    pub kind: StallKind,
}

/// A car park planned on a site.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParkPlan {
    /// The way the aisles run (degrees clockwise from north).
    pub orientation: f64,
    /// The paved area (aisles and stalls).
    pub drive: Vec<Poly>,
    /// Planting along the edge.
    pub landscape: Vec<Poly>,
    pub stalls: Vec<Stall>,
}

/// The layout's frame turned by `deg` (clockwise from north): `u` along, `v` across. The map
/// is its own inverse.
#[derive(Clone, Copy)]
struct Frame {
    s: f64,
    c: f64,
}

impl Frame {
    fn new(deg: f64) -> Self {
        let a = deg.to_radians();
        Frame { s: a.sin(), c: a.cos() }
    }
    fn map(self, p: [f64; 2]) -> [f64; 2] {
        [p[0] * self.s + p[1] * self.c, p[0] * self.c - p[1] * self.s]
    }
    fn polys(self, polys: &[Poly]) -> Vec<Poly> {
        polys.iter().map(|p| p.iter().map(|r| r.iter().map(|q| self.map(*q)).collect()).collect()).collect()
    }
    /// The world's way of a frame direction, degrees clockwise from north.
    fn heading(self, d: [f64; 2]) -> f64 {
        let w = self.map(d);
        w[0].atan2(w[1]).to_degrees().rem_euclid(360.0)
    }
}

fn ring_ls(r: &Ring) -> LineString<f64> {
    LineString::from(r.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>())
}

fn to_geo(polys: &[Poly]) -> MultiPolygon<f64> {
    MultiPolygon::new(
        polys
            .iter()
            .filter(|p| p.first().is_some_and(|r| r.len() >= 3))
            .map(|p| {
                let mut rings = p.iter().map(ring_ls);
                let outer = rings.next().unwrap_or_else(|| LineString::new(Vec::new()));
                Polygon::new(outer, rings.collect())
            })
            .collect(),
    )
}

pub(crate) fn from_geo(m: &MultiPolygon<f64>) -> Vec<Poly> {
    let ring = |l: &LineString<f64>| -> Ring { l.coords().map(|c| [c.x, c.y]).collect() };
    m.iter().map(|p| std::iter::once(ring(p.exterior())).chain(p.interiors().iter().map(ring)).collect()).collect()
}

fn rect(u0: f64, v0: f64, u1: f64, v1: f64) -> MultiPolygon<f64> {
    MultiPolygon::new(vec![Polygon::new(LineString::from(vec![(u0, v0), (u1, v0), (u1, v1), (u0, v1), (u0, v0)]), vec![])])
}

/// The union of `parts`, two by two so no step grows large.
pub(crate) fn union_all(mut parts: Vec<MultiPolygon<f64>>) -> MultiPolygon<f64> {
    if parts.is_empty() {
        return MultiPolygon::new(Vec::new());
    }
    while parts.len() > 1 {
        let mut next = Vec::with_capacity(parts.len().div_ceil(2));
        let mut it = parts.into_iter();
        while let Some(a) = it.next() {
            next.push(match it.next() {
                Some(b) => a.union(&b),
                None => a,
            });
        }
        parts = next;
    }
    parts.pop().unwrap_or_else(|| MultiPolygon::new(Vec::new()))
}

/// `site` with a band `d` wide taken off all round its edges (holes' too): the union of a strip
/// along each edge and a disc at each corner, taken away.
pub fn inset(site: &[Poly], d: f64) -> Vec<Poly> {
    let g = to_geo(site);
    if d <= 0.0 {
        return from_geo(&g);
    }
    from_geo(&g.difference(&edge_band(site, d)))
}

/// `site` grown by a band `d` wide all round (its corners rounded): an outline offset outward.
pub fn outset(site: &[Poly], d: f64) -> Vec<Poly> {
    let g = to_geo(site);
    if d <= 0.0 {
        return from_geo(&g);
    }
    from_geo(&g.union(&edge_band(site, d)))
}

fn edge_band(site: &[Poly], d: f64) -> MultiPolygon<f64> {
    let mut parts = Vec::new();
    for ring in site.iter().flatten() {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy);
            if len < 1e-9 {
                continue;
            }
            let (nx, ny) = (-dy / len * d, dx / len * d);
            let strip = vec![
                (a[0] + nx, a[1] + ny),
                (b[0] + nx, b[1] + ny),
                (b[0] - nx, b[1] - ny),
                (a[0] - nx, a[1] - ny),
                (a[0] + nx, a[1] + ny),
            ];
            parts.push(MultiPolygon::new(vec![Polygon::new(LineString::from(strip), vec![])]));
            let disc: Vec<(f64, f64)> = (0..=16)
                .map(|k| {
                    let t = std::f64::consts::TAU * f64::from(k % 16) / 16.0;
                    (a[0] + d * t.cos(), a[1] + d * t.sin())
                })
                .collect();
            parts.push(MultiPolygon::new(vec![Polygon::new(LineString::from(disc), vec![])]));
        }
    }
    union_all(parts)
}

/// The way along the longest side of the site's outside rings, degrees clockwise from north
/// (0 to 180).
pub fn longest_side(site: &[Poly]) -> f64 {
    let mut best = (0.0, 90.0);
    for ring in site.iter().filter_map(|p| p.first()) {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy);
            if len > best.0 {
                best = (len, dx.atan2(dy).to_degrees().rem_euclid(180.0));
            }
        }
    }
    best.1
}

/// The middle of the site's longest side.
fn longest_side_middle(site: &[Poly]) -> [f64; 2] {
    let mut best = (-1.0, [0.0, 0.0]);
    for ring in site.iter().filter_map(|p| p.first()) {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len > best.0 {
                best = (len, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
            }
        }
    }
    best.1
}

/// Whether `p` is inside `polys` (even–odd over every ring).
pub fn inside(polys: &[Poly], p: [f64; 2]) -> bool {
    let mut odd = false;
    for r in polys.iter().flatten() {
        let n = r.len();
        for i in 0..n {
            let (a, b) = (r[i], r[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                odd = !odd;
            }
        }
    }
    odd
}

fn bbox(polys: &[Poly]) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in polys.iter().flatten().flatten() {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    (b[2] > b[0] && b[3] > b[1]).then_some(b)
}

/// Land lots on `site` (polygons in metres): a ring road inside its edge (when asked), streets
/// along the layout's way every two lots deep and cross streets every `block_lots` lots, blocks
/// cut to the site, lots cut along them (a piece under half a lot is left green), a house set
/// back on each whole lot and a tree by its front corner.
pub fn plan_lots(site: &[Poly], p: &LotsParams) -> LotsPlan {
    let angle = p.angle.unwrap_or_else(|| longest_side(site)).rem_euclid(180.0);
    let f = Frame::new(angle);
    let site_f = f.polys(site);
    let inner = if p.ring_road { inset(&site_f, p.road) } else { site_f.clone() };
    let mut plan = LotsPlan { angle, ..LotsPlan::default() };
    let Some([u0, v0, u1, v1]) = bbox(&inner) else {
        plan.roads = site.to_vec();
        return plan;
    };
    let (w, d, lw) = (p.road.max(0.0), p.lot_depth.max(1.0), p.lot_width.max(1.0));
    // Bands across: two rows of lots, then a street; a last band of one row when room is left.
    let mut bands: Vec<(f64, f64, bool)> = Vec::new();
    let mut v = if p.ring_road { v0 } else { v0 + w };
    while v1 - v >= 2.0 * d * 0.98 {
        bands.push((v, v + 2.0 * d, true));
        v += 2.0 * d + w;
    }
    if v1 - v >= d * 0.6 {
        bands.push((v, (v + d).min(v1), false));
    }
    // Lengths along: block_lots lots, then a cross street.
    let length = lw * p.block_lots.max(1) as f64;
    let mut segs: Vec<(f64, f64)> = Vec::new();
    let mut u = if p.ring_road { u0 } else { u0 + w };
    while u < u1 - lw * 0.6 {
        segs.push((u, (u + length).min(u1)));
        u += length + w;
    }
    let inner_g = to_geo(&inner);
    let mut block_geos = Vec::new();
    let site_g = to_geo(&site_f);
    for &(vb, vt, two) in &bands {
        for &(ua, ub) in &segs {
            let block = rect(ua, vb, ub, vt).intersection(&inner_g);
            if block.unsigned_area() < lw * d * 0.5 {
                continue;
            }
            let bi = block_geos.len();
            let rows: Vec<(f64, f64, f64, f64)> =
                if two { vec![(vb, vb + d, vb, 1.0), (vb + d, vt, vt, -1.0)] } else { vec![(vb, vt, vb, 1.0)] };
            let mut lot_geos = Vec::new();
            for &(ra, rb, front, inward) in &rows {
                let mut k = 0usize;
                loop {
                    let ul = ua + lw * k as f64;
                    if ul >= ub - 1e-6 {
                        break;
                    }
                    let mut ur = (ul + lw).min(ub);
                    // A last strip under half a lot joins the lot before it.
                    if ub - ur < lw * 0.5 {
                        ur = ub;
                    }
                    let piece = rect(ul, ra, ur, rb).intersection(&block);
                    let nominal = (ur - ul) * (rb - ra);
                    for poly in piece.iter() {
                        let area = poly.unsigned_area();
                        if area < lw * d * 0.5 {
                            continue;
                        }
                        let one = MultiPolygon::new(vec![poly.clone()]);
                        let polys = from_geo(&one);
                        let whole = area >= nominal * 0.9;
                        let lot = plan.lots.len();
                        if whole {
                            house_and_tree(&mut plan, &polys, p, lot, (ul, ur), front, inward);
                        }
                        plan.lots.push(Lot { poly: polys.into_iter().next().unwrap_or_default(), area, block: bi, whole });
                        lot_geos.push(one);
                    }
                    k += 1;
                    if ur >= ub {
                        break;
                    }
                }
            }
            let open = block.difference(&union_all(lot_geos));
            plan.open.extend(from_geo(&open).into_iter().filter(|q| to_geo(std::slice::from_ref(q)).unsigned_area() > 1.0));
            block_geos.push(block);
        }
    }
    plan.blocks = block_geos.len();
    let roads = site_g.difference(&union_all(block_geos));
    plan.roads = from_geo(&roads);
    plan.lanes = lanes(&plan.roads, &site_f, p, &bands, &segs, [u0, v0, u1, v1]);
    // Back to the world.
    plan.roads = f.polys(&plan.roads);
    plan.open = f.polys(&plan.open);
    for l in &mut plan.lots {
        l.poly = f.polys(std::slice::from_ref(&l.poly)).into_iter().next().unwrap_or_default();
    }
    for h in &mut plan.houses {
        h.ring = h.ring.iter().map(|q| f.map(*q)).collect();
    }
    plan.trees = plan.trees.iter().map(|q| f.map(*q)).collect();
    plan.lanes = plan.lanes.iter().map(|l| l.iter().map(|q| f.map(*q)).collect()).collect();
    plan
}

/// The streets' centre lines (in the frame): between the bands of blocks, between the blocks
/// along them, and round the ring road, each kept only where it runs on the road.
fn lanes(
    roads: &[Poly],
    site: &[Poly],
    p: &LotsParams,
    bands: &[(f64, f64, bool)],
    segs: &[(f64, f64)],
    b: [f64; 4],
) -> Vec<Vec<[f64; 2]>> {
    let w = p.road;
    if w <= 0.0 || roads.is_empty() {
        return Vec::new();
    }
    let [u0, v0, u1, v1] = b;
    let mut out = Vec::new();
    let mut across: Vec<f64> = bands.windows(2).map(|q| q[0].1 + w / 2.0).collect();
    let mut along: Vec<f64> = segs.windows(2).map(|q| q[0].1 + w / 2.0).collect();
    if !p.ring_road {
        across.push(v0 + w / 2.0);
        along.push(u0 + w / 2.0);
    }
    for v in across {
        out.extend(clip_to(&[[u0 - w, v], [u1 + w, v]], roads));
    }
    for u in along {
        out.extend(clip_to(&[[u, v0 - w], [u, v1 + w]], roads));
    }
    if p.ring_road {
        for poly in inset(site, w / 2.0) {
            for ring in poly {
                let mut l = ring.clone();
                if l.first() != l.last()
                    && let Some(a) = l.first().copied()
                {
                    l.push(a);
                }
                out.extend(clip_to(&l, roads));
            }
        }
    }
    out
}

/// The runs of the line `l` inside `polys`, found a metre at a time.
fn clip_to(l: &[[f64; 2]], polys: &[Poly]) -> Vec<Vec<[f64; 2]>> {
    const STEP: f64 = 1.0;
    let mut out = Vec::new();
    let mut run: Vec<[f64; 2]> = Vec::new();
    for s in l.windows(2) {
        let (a, b) = (s[0], s[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (len / STEP).ceil().max(1.0) as usize;
        for k in 0..n {
            let t0 = k as f64 / n as f64;
            let t1 = (k + 1) as f64 / n as f64;
            let at = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if inside(polys, at((t0 + t1) / 2.0)) {
                if run.is_empty() {
                    run.push(at(t0));
                }
                run.push(at(t1));
            } else if run.len() >= 2 {
                out.push(std::mem::take(&mut run));
            } else {
                run.clear();
            }
        }
    }
    if run.len() >= 2 {
        out.push(run);
    }
    // Straight runs need only their ends: a point in line with its neighbours goes.
    for r in &mut out {
        let mut kept: Vec<[f64; 2]> = Vec::with_capacity(r.len());
        for &q in r.iter() {
            if kept.len() >= 2 {
                let (a, b) = (kept[kept.len() - 2], kept[kept.len() - 1]);
                let cross = (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
                if cross.abs() < 1e-6 * (1.0 + (q[0] - a[0]).hypot(q[1] - a[1])) {
                    kept.pop();
                }
            }
            kept.push(q);
        }
        *r = kept;
    }
    out.into_iter()
        .filter(|r| r.len() >= 2 && r.windows(2).map(|q| (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1])).sum::<f64>() >= 3.0)
        .collect()
}

/// The house on a whole lot (in the frame): across the lot's middle, `setback` from its front
/// (the street side, `inward` the way into the lot), and a tree by the front corner.
fn house_and_tree(plan: &mut LotsPlan, lot: &[Poly], p: &LotsParams, index: usize, (ul, ur): (f64, f64), front: f64, inward: f64) {
    let hw = p.house_width.min(ur - ul - 2.0);
    let hd = p.house_depth.min(p.lot_depth - p.setback - 2.0);
    if hw >= 3.0 && hd >= 3.0 {
        let uc = (ul + ur) / 2.0;
        let (a, b) = (front + inward * p.setback, front + inward * (p.setback + hd));
        let ring = vec![[uc - hw / 2.0, a], [uc + hw / 2.0, a], [uc + hw / 2.0, b], [uc - hw / 2.0, b]];
        if ring.iter().all(|q| inside(lot, *q)) {
            plan.houses.push(House { ring, lot: index });
        }
    }
    let tree = [ul + 1.2, front + inward * (p.setback * 0.5).max(1.0)];
    if inside(lot, tree) {
        plan.trees.push(tree);
    }
}

/// A car park on `site`: planting `setback` wide along the edge, a lane an aisle wide inside it,
/// and double rows of stalls back to back with an aisle between, at `stall_angle` to it; turned
/// (unless `orientation` is given) to the way that holds the most stalls. Accessible stalls and
/// EV ones are the nearest the entrance.
pub fn plan_parking(site: &[Poly], p: &ParkParams) -> ParkPlan {
    let usable = inset(site, p.setback.max(0.0));
    let inner = inset(&usable, p.aisle.max(0.0));
    let landscape = from_geo(&to_geo(site).difference(&to_geo(&usable)));
    let tries: Vec<f64> = match p.orientation {
        Some(o) => vec![o.rem_euclid(180.0)],
        None => {
            let side = longest_side(site);
            let mut t = vec![side, (side + 90.0).rem_euclid(180.0)];
            t.extend((0..36).map(|k| f64::from(k) * 5.0));
            t
        }
    };
    let mut best: (Vec<Stall>, f64) = (Vec::new(), tries.first().copied().unwrap_or(0.0));
    for &o in &tries {
        for phase in [0.0, 0.25, 0.5, 0.75] {
            let stalls = stalls_at(&usable, &inner, p, o, phase);
            if stalls.len() > best.0.len() {
                best = (stalls, o);
            }
        }
    }
    let (mut stalls, orientation) = best;
    // Accessible and EV stalls nearest the entrance.
    let entrance = p.entrance.unwrap_or_else(|| longest_side_middle(site));
    let mut order: Vec<usize> = (0..stalls.len()).collect();
    let dist = |s: &Stall| (s.center[0] - entrance[0]).hypot(s.center[1] - entrance[1]);
    order.sort_by(|a, b| dist(&stalls[*a]).total_cmp(&dist(&stalls[*b])));
    let n = stalls.len();
    let acc = if n == 0 { 0 } else { p.accessible.unwrap_or(n.div_ceil(25)).min(n) };
    let ev = ((n as f64) * p.ev_share.clamp(0.0, 1.0)).round() as usize;
    for (rank, &i) in order.iter().enumerate() {
        stalls[i].kind = if rank < acc {
            StallKind::Accessible
        } else if rank < acc + ev {
            StallKind::Ev
        } else {
            StallKind::Standard
        };
    }
    ParkPlan { orientation, drive: usable, landscape, stalls }
}

/// The stalls that fit with aisles running `orientation`, the modules starting `phase` of one in.
fn stalls_at(usable: &[Poly], inner: &[Poly], p: &ParkParams, orientation: f64, phase: f64) -> Vec<Stall> {
    let f = Frame::new(orientation);
    let (inner_f, usable_f) = (f.polys(inner), f.polys(usable));
    let Some([u0, v0, u1, v1]) = bbox(&inner_f) else { return Vec::new() };
    let alpha = p.stall_angle.clamp(30.0, 90.0).to_radians();
    let (sw, sl) = (p.stall_width.max(1.0), p.stall_length.max(2.0));
    let depth = sl * alpha.sin();
    let lean = sl * alpha.cos();
    let pitch = sw / alpha.sin();
    let module = 2.0 * depth + p.aisle.max(2.0);
    let mut out = Vec::new();
    let mut v = v0 - module + phase * module;
    while v < v1 {
        // Row A: back at v, front (the aisle) above; row B: front below, back above.
        for (back, front) in [(v, v + depth), (v + depth + p.aisle + depth, v + depth + p.aisle)] {
            let into = if front > back { 1.0 } else { -1.0 };
            let mut u = u0 - lean.abs() - pitch;
            while u < u1 + pitch {
                let ring = [[u, front], [u + pitch, front], [u + pitch + lean, back], [u + lean, back]];
                let reach = [u + pitch / 2.0, front + into * p.aisle / 2.0];
                if ring.iter().all(|q| inside(&inner_f, *q)) && inside(&usable_f, reach) {
                    let center = [u + pitch / 2.0 + lean / 2.0, (front + back) / 2.0];
                    let heading = f.heading([lean, back - front]);
                    out.push(Stall {
                        ring: ring.iter().map(|q| f.map(*q)).collect(),
                        center: f.map(center),
                        heading,
                        kind: StallKind::Standard,
                    });
                }
                u += pitch;
            }
        }
        v += module;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(w: f64, h: f64) -> Vec<Poly> {
        vec![vec![vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]]]
    }

    fn area(polys: &[Poly]) -> f64 {
        to_geo(polys).unsigned_area()
    }

    #[test]
    fn inset_takes_a_band_off_every_edge() {
        let a = area(&inset(&square(100.0, 60.0), 8.0));
        assert!((a - 84.0 * 44.0).abs() < 1.0, "{a}");
        assert!(inset(&square(10.0, 10.0), 6.0).is_empty() || area(&inset(&square(10.0, 10.0), 6.0)) < 1e-6);
    }

    #[test]
    fn a_block_of_land_makes_lots_houses_and_roads_that_add_up() {
        let site = square(200.0, 120.0);
        let plan = plan_lots(&site, &LotsParams::default());
        assert!((plan.angle - 90.0).abs() < 1e-9, "along the long side: {}", plan.angle);
        // Inside an 8 m ring road: 184 × 104; bands of 40 m with 8 m streets: 2 bands + one row.
        assert!(plan.lots.len() >= 60, "{}", plan.lots.len());
        assert!(plan.houses.len() as f64 >= plan.lots.len() as f64 * 0.8, "{} houses on {} lots", plan.houses.len(), plan.lots.len());
        let lots: f64 = plan.lots.iter().map(|l| l.area).sum();
        let total = lots + area(&plan.roads) + area(&plan.open);
        assert!((total - 200.0 * 120.0).abs() < 5.0, "lots, roads and green add up to the site: {total}");
        for h in &plan.houses {
            let lot = &plan.lots[h.lot];
            assert!(h.ring.iter().all(|q| inside(std::slice::from_ref(&lot.poly), *q)), "a house stands on its lot");
        }
        // A triangle still plans, its corners left green.
        let tri = vec![vec![vec![[0.0, 0.0], [200.0, 0.0], [0.0, 150.0]]]];
        let t = plan_lots(&tri, &LotsParams::default());
        assert!(!t.lots.is_empty() && !t.open.is_empty());
    }

    #[test]
    fn a_car_park_fills_with_stalls_turned_to_hold_the_most() {
        let site = square(100.0, 60.0);
        let plan = plan_parking(&site, &ParkParams::default());
        // 100 × 60 less 1.5 m planting and a 6 m lane: about 85 × 45 for modules of 16 m.
        assert!(plan.stalls.len() >= 150, "{}", plan.stalls.len());
        let inner = inset(&inset(&site, 1.5), 6.0);
        assert!(plan.stalls.iter().all(|s| inside(&inner, s.center)), "stalls stand inside the lane round the edge");
        let acc = plan.stalls.iter().filter(|s| s.kind == StallKind::Accessible).count();
        assert_eq!(acc, plan.stalls.len().div_ceil(25));
        // Accessible stalls are the nearest the entrance (the long side's middle).
        let entrance = longest_side_middle(&site);
        let d = |s: &Stall| (s.center[0] - entrance[0]).hypot(s.center[1] - entrance[1]);
        let far_acc = plan.stalls.iter().filter(|s| s.kind == StallKind::Accessible).map(d).fold(0.0, f64::max);
        let near_std = plan.stalls.iter().filter(|s| s.kind == StallKind::Standard).map(d).fold(f64::MAX, f64::min);
        assert!(far_acc <= near_std + 1e-6);
        // Angled stalls fit too.
        let angled = plan_parking(&site, &ParkParams { stall_angle: 60.0, aisle: 5.0, ..ParkParams::default() });
        assert!(angled.stalls.len() > 80, "{}", angled.stalls.len());
        assert!(!plan.landscape.is_empty());
    }
}
