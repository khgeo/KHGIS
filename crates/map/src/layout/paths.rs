//! A drawn path on a layout: the Pen, Pencil, Polygon and Star tools' element. Its nodes are kept
//! as fractions of the element's box (0 to 1 across and down), so moving or resizing the element
//! moves or stretches the drawing with it. Between two nodes the path is straight, or a cubic
//! Bézier curve when either has a handle on that side. It may be closed and filled, and it draws
//! its strokes one over another, first under last: a road's black casing under its orange
//! fill, a railway's line under its cross-ticks.

use super::*;
use crate::effects::{Blend, DropShadow};
use crate::symbology::{Dash, LineCap, LineJoin};

/// The most nodes a path keeps, and the most strokes.
pub const MAX_PATH_NODES: usize = 20_000;
pub const MAX_PATH_STROKES: usize = 8;

/// One point of a path, in its box (0 to 1), with the handles that curve the segments either
/// side of it (in the box too; none makes that side straight).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathNode {
    pub x: f64,
    pub y: f64,
    /// The handle towards the node before.
    #[serde(default, rename = "in", skip_serializing_if = "Option::is_none")]
    pub handle_in: Option<[f64; 2]>,
    /// The handle towards the node after.
    #[serde(default, rename = "out", skip_serializing_if = "Option::is_none")]
    pub handle_out: Option<[f64; 2]>,
}

impl PathNode {
    pub fn corner(x: f64, y: f64) -> PathNode {
        PathNode { x, y, handle_in: None, handle_out: None }
    }

    /// Whether either handle curves it.
    pub fn is_smooth(&self) -> bool {
        self.handle_in.is_some() || self.handle_out.is_some()
    }
}

/// A brush's mark along a stroke, in place of a line of one width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathBrush {
    /// A broad nib held at 40 degrees, as in calligraphy: thick across it, thin along it.
    Nib,
    /// Thin at both ends, full in the middle, as an ink brush pressed and lifted.
    Taper,
    /// Thin at the start, full at the end, as a river drawn from its source.
    Grow,
    /// Bristles side by side that skip here and there, as a dry brush or a crayon.
    Dry,
}

impl PathBrush {
    pub const ALL: [PathBrush; 4] = [PathBrush::Nib, PathBrush::Taper, PathBrush::Grow, PathBrush::Dry];

    pub fn code(self) -> &'static str {
        match self {
            PathBrush::Nib => "nib",
            PathBrush::Taper => "taper",
            PathBrush::Grow => "grow",
            PathBrush::Dry => "dry",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PathBrush::Nib => "Calligraphy nib",
            PathBrush::Taper => "Ink, thin ends",
            PathBrush::Grow => "River, growing",
            PathBrush::Dry => "Dry brush",
        }
    }

    pub fn from_code(code: &str) -> Option<PathBrush> {
        PathBrush::ALL.into_iter().find(|b| b.code().eq_ignore_ascii_case(code.trim()))
    }

    /// The share of the stroke's width at `t` (0 to 1 along it) where it runs in direction
    /// (`dx`, `dy`), a unit step on the page. A dry brush's is whole: its bristles thin it.
    pub fn share(self, t: f64, (dx, dy): (f64, f64)) -> f64 {
        const THIN: f64 = 0.12;
        let across = match self {
            PathBrush::Nib => {
                let (nx, ny) = (40f64.to_radians().cos(), -(40f64.to_radians().sin()));
                (dx * ny - dy * nx).abs()
            }
            PathBrush::Taper => (std::f64::consts::PI * t.clamp(0.0, 1.0)).sin().max(0.0).sqrt(),
            PathBrush::Grow => t.clamp(0.0, 1.0).sqrt(),
            PathBrush::Dry => 1.0,
        };
        THIN + (1.0 - THIN) * across.min(1.0)
    }
}

/// How a whole drawing is put on the page: see-through, blended with what is under it, with a
/// soft shadow or a glow round it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathEffects {
    /// 1 solid, 0 not seen.
    #[serde(default = "solid")]
    pub opacity: f32,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<DropShadow>,
    /// A shadow that isn't moved, its blur the glow's reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<DropShadow>,
}

fn solid() -> f32 {
    1.0
}

/// The widest blur of a drawing's shadow or glow, in points.
pub const MAX_PATH_BLUR: f32 = 15.0;

impl Default for PathEffects {
    fn default() -> Self {
        PathEffects { opacity: 1.0, blend: Blend::Normal, shadow: None, glow: None }
    }
}

impl PathEffects {
    /// Whether the drawing goes on the page as it is.
    pub fn is_default(&self) -> bool {
        *self == PathEffects::default()
    }

    /// Its numbers brought into range.
    pub fn clamped(self) -> PathEffects {
        let soft = |s: DropShadow| {
            let s = s.clamped();
            DropShadow { blur: s.blur.min(MAX_PATH_BLUR), ..s }
        };
        PathEffects {
            opacity: if self.opacity.is_finite() { self.opacity.clamp(0.0, 1.0) } else { 1.0 },
            shadow: self.shadow.map(soft),
            glow: self.glow.map(|g| DropShadow { offset_x: 0.0, offset_y: 0.0, ..soft(g) }),
            ..self
        }
    }
}

/// One stroke along a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathStroke {
    pub color: Rgba,
    /// Points.
    pub width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::symbology::de_dash")]
    pub dash: Option<Dash>,
    #[serde(default)]
    pub cap: LineCap,
    #[serde(default)]
    pub join: LineJoin,
    /// Arrowheads at its ends (an open path's).
    #[serde(default)]
    pub head: LineHead,
    /// Cross-ticks along it, as a railway's: their spacing and length, in millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<[f64; 2]>,
    /// Drawn with a brush: its dashes, ends and corners don't apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brush: Option<PathBrush>,
}

impl PathStroke {
    pub fn solid(color: Rgba, width: f64) -> PathStroke {
        PathStroke { color, width, dash: None, cap: LineCap::Round, join: LineJoin::Round, head: LineHead::None, ticks: None, brush: None }
    }
}

/// A drawn path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawnPath {
    pub nodes: Vec<PathNode>,
    #[serde(default)]
    pub closed: bool,
    /// Its fill (transparent: none).
    #[serde(default = "no_fill")]
    pub fill: Rgba,
    #[serde(default)]
    pub strokes: Vec<PathStroke>,
    /// Fills over `fill`, bottom first, as a map's polygons stack them: hatching, markers on a
    /// grid (rice paddies, orchards), a gradient, a tiling.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<crate::fills::FillLayer>,
    /// More closed outlines beside `nodes`' own, in the same box: the holes and separate parts
    /// that joining or cutting shapes leaves. With any, the path is filled by the even-odd rule.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rings: Vec<Vec<PathNode>>,
    /// Opacity, blending, a shadow and a glow. Left out when none, so layouts saved before keep
    /// their bytes.
    #[serde(default, skip_serializing_if = "PathEffects::is_default")]
    pub effects: PathEffects,
}

fn no_fill() -> Rgba {
    Rgba::TRANSPARENT
}

/// A piece of a path in page or box units: a straight line or a cubic curve to a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSeg {
    Line((f64, f64)),
    Cubic((f64, f64), (f64, f64), (f64, f64)),
}

/// The pieces of the outline through `nodes` in a box (x, y, w, h): where it starts, and each
/// piece after (closed: back to the start).
fn pieces(nodes: &[PathNode], closed: bool, (x, y, w, h): (f64, f64, f64, f64)) -> Option<((f64, f64), Vec<PathSeg>)> {
    let at = |p: [f64; 2]| (x + p[0] * w, y + p[1] * h);
    let first = nodes.first()?;
    let n = nodes.len();
    let count = if closed && n > 2 { n } else { n.saturating_sub(1) };
    let mut segs = Vec::with_capacity(count);
    for i in 0..count {
        let (Some(a), Some(b)) = (nodes.get(i), nodes.get((i + 1) % n)) else { continue };
        let to = at([b.x, b.y]);
        segs.push(match (a.handle_out, b.handle_in) {
            (None, None) => PathSeg::Line(to),
            (c1, c2) => PathSeg::Cubic(at(c1.unwrap_or([a.x, a.y])), at(c2.unwrap_or([b.x, b.y])), to),
        });
    }
    Some((at([first.x, first.y]), segs))
}

/// An outline as points along it, its curves cut into short straight pieces.
fn flat((start, segs): ((f64, f64), Vec<PathSeg>)) -> Vec<(f64, f64)> {
    let mut out = vec![start];
    let mut at = start;
    for s in segs {
        match s {
            PathSeg::Line(p) => out.push(p),
            PathSeg::Cubic(c1, c2, p) => {
                for k in 1..=16 {
                    let t = f64::from(k) / 16.0;
                    let u = 1.0 - t;
                    let b = |a: f64, b: f64, c: f64, d: f64| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                    out.push((b(at.0, c1.0, c2.0, p.0), b(at.1, c1.1, c2.1, p.1)));
                }
            }
        }
        at = match s {
            PathSeg::Line(p) | PathSeg::Cubic(_, _, p) => p,
        };
    }
    out
}

impl DrawnPath {
    /// The pieces of the path's own outline with `box_` (x, y, w, h) its box.
    pub fn segments(&self, box_: (f64, f64, f64, f64)) -> Option<((f64, f64), Vec<PathSeg>)> {
        pieces(&self.nodes, self.closed, box_)
    }

    /// The pieces of its further outlines ([`DrawnPath::rings`]), each closed.
    pub fn ring_segments(&self, box_: (f64, f64, f64, f64)) -> Vec<((f64, f64), Vec<PathSeg>)> {
        self.rings.iter().filter(|r| r.len() > 2).filter_map(|r| pieces(r, true, box_)).collect()
    }

    /// The path as points along it (curves cut into short straight pieces), in `box_`.
    pub fn flattened(&self, box_: (f64, f64, f64, f64)) -> Vec<(f64, f64)> {
        self.segments(box_).map(flat).unwrap_or_default()
    }

    /// Its further outlines as points along them, in `box_`.
    pub fn flat_rings(&self, box_: (f64, f64, f64, f64)) -> Vec<Vec<(f64, f64)>> {
        self.ring_segments(box_).into_iter().map(flat).collect()
    }

    /// A path from points on the page (mm), and the box it fits: its nodes and their handles
    /// put in that box. A box under a millimetre either way is given that millimetre.
    pub fn from_page(nodes: &[PathNode]) -> Option<((f64, f64, f64, f64), Vec<PathNode>)> {
        let (rect, all) = Self::outlines_from_page(&[nodes])?;
        Some((rect, all.into_iter().next()?))
    }

    /// [`DrawnPath::from_page`] for several outlines in one box.
    pub fn outlines_from_page(outlines: &[&[PathNode]]) -> Option<((f64, f64, f64, f64), Vec<Vec<PathNode>>)> {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for n in outlines.iter().copied().flatten() {
            xs.push(n.x);
            ys.push(n.y);
            for h in [n.handle_in, n.handle_out].into_iter().flatten() {
                xs.push(h[0]);
                ys.push(h[1]);
            }
        }
        if xs.iter().chain(&ys).any(|v| !v.is_finite()) || xs.is_empty() {
            return None;
        }
        let (x0, x1) = xs.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
        let (y0, y1) = ys.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
        let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let to = |p: [f64; 2]| [(p[0] - x0) / w, (p[1] - y0) / h];
        let fit = |n: &PathNode| {
            let [x, y] = to([n.x, n.y]);
            PathNode { x, y, handle_in: n.handle_in.map(to), handle_out: n.handle_out.map(to) }
        };
        Some(((x0, y0, w, h), outlines.iter().map(|o| o.iter().map(fit).collect()).collect()))
    }

    /// The nodes on the page (mm) with `box_` the path's box.
    pub fn on_page(&self, box_: (f64, f64, f64, f64)) -> Vec<PathNode> {
        placed(&self.nodes, box_)
    }

    /// The nodes of its further outlines on the page (mm).
    pub fn rings_on_page(&self, box_: (f64, f64, f64, f64)) -> Vec<Vec<PathNode>> {
        self.rings.iter().map(|r| placed(r, box_)).collect()
    }

    /// How far the drawing reaches past its box, in points: half its widest stroke (a sharp
    /// corner's point counted), its arrowheads and cross-ticks, its shadow and glow.
    pub fn reach_pt(&self) -> f64 {
        let strokes = self.strokes.iter().map(|s| {
            let head = if s.head == LineHead::None { 0.0 } else { (6.0 + 2.5 * s.width) * 0.45 };
            let corner = if s.join == LineJoin::Miter { 2.0 } else { 0.5 };
            (s.width * corner).max(s.width * 0.75).max(head).max(s.ticks.map_or(0.0, |t| (t[0].max(t[1])) * PT_PER_MM / 2.0 + s.width))
        });
        let own = strokes.fold(0.0, f64::max);
        let soft = |s: Option<DropShadow>| s.map_or(0.0, |s| f64::from(s.offset_x.abs().max(s.offset_y.abs()) + s.blur * 1.6));
        own + soft(self.effects.shadow).max(soft(self.effects.glow)) + 1.0
    }

    /// A traced outline (closed, in any units) made smooth: thinned by `tolerance`, then curved
    /// at every point but the sharp ones, which stay corners.
    pub fn smooth_outline(points: &[(f64, f64)], tolerance: f64, closed: bool) -> Vec<PathNode> {
        let mut line = points.to_vec();
        if closed {
            line.extend(points.first().copied());
        }
        let mut kept = simplify(&line, tolerance.max(0.0));
        if closed {
            kept.pop();
        }
        let n = kept.len();
        (0..n)
            .map(|i| {
                let p = kept[i];
                let ends = !closed && (i == 0 || i + 1 == n);
                if n < 3 || ends {
                    return PathNode::corner(p.0, p.1);
                }
                let (a, b) = (kept[(i + n - 1) % n], kept[(i + 1) % n]);
                let (u, v) = ((p.0 - a.0, p.1 - a.1), (b.0 - p.0, b.1 - p.1));
                let (lu, lv) = (u.0.hypot(u.1), v.0.hypot(v.1));
                // Turning by more than 70 degrees is a corner of the drawing.
                if lu <= 0.0 || lv <= 0.0 || (u.0 * v.0 + u.1 * v.1) / (lu * lv) < 70f64.to_radians().cos() {
                    return PathNode::corner(p.0, p.1);
                }
                // Handles along the chord, each a third of its own side long, so a short side
                // next to a long one doesn't overshoot.
                let (tx, ty) = (b.0 - a.0, b.1 - a.1);
                let t = tx.hypot(ty).max(1e-9);
                let at = |k: f64| Some([p.0 + tx / t * k, p.1 + ty / t * k]);
                PathNode { x: p.0, y: p.1, handle_in: at(-lu / 3.0), handle_out: at(lv / 3.0) }
            })
            .collect()
    }

    /// Points along a line, those within `tolerance` of the line without them left out.
    pub fn thinned(points: &[(f64, f64)], tolerance: f64) -> Vec<(f64, f64)> {
        simplify(points, tolerance.max(0.0))
    }

    /// A regular polygon (`inner` none) or a star (`inner` its inner points' distance from the
    /// middle, as a share of the outer's) of `sides` points, filling its box, one point at the
    /// top.
    pub fn regular(sides: usize, inner: Option<f64>) -> Vec<PathNode> {
        let sides = sides.clamp(3, 64);
        let points = if inner.is_some() { sides * 2 } else { sides };
        (0..points)
            .map(|i| {
                let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * i as f64 / points as f64;
                let r = if i % 2 == 1 { inner.map_or(1.0, |k| k.clamp(0.05, 1.0)) } else { 1.0 };
                PathNode::corner(0.5 + 0.5 * r * a.cos(), 0.5 + 0.5 * r * a.sin())
            })
            .collect()
    }

    /// A freehand line's points (mm) made a smooth path: points closer than `tolerance` to the
    /// line between their neighbours dropped (Douglas and Peucker, "Algorithms for the reduction
    /// of the number of points required to represent a digitized line or its caricature", The
    /// Canadian Cartographer 10(2), 1973), then curved through what is left, each node's handles
    /// along the line from the node before it to the one after (a Catmull-Rom spline as Bézier
    /// curves).
    pub fn smooth_freehand(points: &[(f64, f64)], tolerance: f64, closed: bool) -> Vec<PathNode> {
        let kept = simplify(points, tolerance.max(0.0));
        let n = kept.len();
        if n < 3 {
            return kept.iter().map(|p| PathNode::corner(p.0, p.1)).collect();
        }
        (0..n)
            .map(|i| {
                let p = kept[i];
                let prev = if i > 0 {
                    Some(kept[i - 1])
                } else if closed {
                    Some(kept[n - 1])
                } else {
                    None
                };
                let next = if i + 1 < n {
                    Some(kept[i + 1])
                } else if closed {
                    Some(kept[0])
                } else {
                    None
                };
                match (prev, next) {
                    (Some(a), Some(b)) => {
                        let (tx, ty) = ((b.0 - a.0) / 6.0, (b.1 - a.1) / 6.0);
                        PathNode { x: p.0, y: p.1, handle_in: Some([p.0 - tx, p.1 - ty]), handle_out: Some([p.0 + tx, p.1 + ty]) }
                    }
                    _ => PathNode::corner(p.0, p.1),
                }
            })
            .collect()
    }

    /// Keeps it within what a layout holds: at most [`MAX_PATH_NODES`] nodes and
    /// [`MAX_PATH_STROKES`] strokes, finite places (others dropped), widths and ticks in range.
    /// Whether anything was cut.
    pub fn clamp(&mut self) -> bool {
        let count = |p: &DrawnPath| (p.nodes.len(), p.strokes.len(), p.rings.iter().map(Vec::len).sum::<usize>());
        let before = count(self);
        self.nodes.retain(|n| n.x.is_finite() && n.y.is_finite());
        self.nodes.truncate(MAX_PATH_NODES);
        // The further outlines share the path's limit on nodes; one short of a triangle goes.
        let mut left = MAX_PATH_NODES - self.nodes.len();
        self.rings.retain_mut(|r| {
            r.retain(|n| n.x.is_finite() && n.y.is_finite());
            r.truncate(left);
            let keep = r.len() > 2;
            left -= if keep { r.len() } else { 0 };
            keep
        });
        for n in self.nodes.iter_mut().chain(self.rings.iter_mut().flatten()) {
            let ok = |h: Option<[f64; 2]>| h.filter(|h| h[0].is_finite() && h[1].is_finite());
            n.handle_in = ok(n.handle_in);
            n.handle_out = ok(n.handle_out);
        }
        self.strokes.truncate(MAX_PATH_STROKES);
        self.effects = self.effects.clamped();
        let fills = self.fills.len();
        self.fills.truncate(crate::fills::MAX_FILLS);
        self.fills = std::mem::take(&mut self.fills).into_iter().map(crate::fills::FillLayer::clamped).collect();
        for s in &mut self.strokes {
            s.width = if s.width.is_finite() { s.width.clamp(0.0, 50.0) } else { 1.0 };
            s.ticks = s
                .ticks
                .filter(|t| t[0].is_finite() && t[1].is_finite() && t[0] > 0.0)
                .map(|t| [t[0].clamp(0.5, 100.0), t[1].clamp(0.1, 50.0)]);
        }
        before != count(self) || fills != self.fills.len()
    }
}

/// `nodes` of a box put on the page, `(x, y, w, h)` the box.
fn placed(nodes: &[PathNode], (x, y, w, h): (f64, f64, f64, f64)) -> Vec<PathNode> {
    let at = |p: [f64; 2]| [x + p[0] * w, y + p[1] * h];
    nodes
        .iter()
        .map(|n| {
            let [px, py] = at([n.x, n.y]);
            PathNode { x: px, y: py, handle_in: n.handle_in.map(at), handle_out: n.handle_out.map(at) }
        })
        .collect()
}

/// The points of a line kept by Douglas and Peucker's method within `tolerance`.
fn simplify(points: &[(f64, f64)], tolerance: f64) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (points[a], points[b]);
        let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
        let len = dx.hypot(dy);
        let mut far = (0.0, a);
        for (i, p) in points.iter().enumerate().take(b).skip(a + 1) {
            let d = if len > 0.0 { ((p.0 - pa.0) * dy - (p.1 - pa.1) * dx).abs() / len } else { (p.0 - pa.0).hypot(p.1 - pa.1) };
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tolerance && far.1 > a {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_fits_its_box_and_curves_through_its_handles() {
        let nodes = [
            PathNode::corner(10.0, 20.0),
            PathNode { x: 30.0, y: 20.0, handle_in: Some([25.0, 10.0]), handle_out: None },
            PathNode::corner(30.0, 40.0),
        ];
        let ((x, y, w, h), fit) = DrawnPath::from_page(&nodes).unwrap();
        assert_eq!((x, y, w, h), (10.0, 10.0, 20.0, 30.0));
        let path = DrawnPath {
            nodes: fit,
            closed: false,
            fill: Rgba::TRANSPARENT,
            strokes: vec![PathStroke::solid(Rgba::rgb(0, 0, 0), 1.0)],
            fills: Vec::new(),
            rings: Vec::new(),
            effects: PathEffects::default(),
        };
        let back = path.on_page((x, y, w, h));
        assert!((back[1].x - 30.0).abs() < 1e-9 && back[1].handle_in.is_some());
        let (start, segs) = path.segments((x, y, w, h)).unwrap();
        assert_eq!(start, (10.0, 20.0));
        assert!(matches!(segs[0], PathSeg::Cubic(..)) && matches!(segs[1], PathSeg::Line(_)));
        // Moved to a box twice the size, it stretches with it.
        let flat = path.flattened((0.0, 0.0, 40.0, 60.0));
        assert_eq!(flat.last().copied(), Some((40.0, 60.0)));
        // A five-pointed star has ten nodes, the first at the top.
        let star = DrawnPath::regular(5, Some(0.4));
        assert_eq!(star.len(), 10);
        assert!((star[0].x - 0.5).abs() < 1e-9 && star[0].y.abs() < 1e-9);
        // A shaky freehand line comes back as a few smooth nodes.
        let shaky: Vec<(f64, f64)> = (0..100).map(|i| (i as f64, if i % 2 == 0 { 0.0 } else { 0.05 })).collect();
        let smooth = DrawnPath::smooth_freehand(&shaky, 0.5, false);
        assert!(smooth.len() <= 3, "{}", smooth.len());
        // A traced square keeps its corners; a traced circle is curved all round.
        let square = DrawnPath::smooth_outline(&[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], 0.1, true);
        assert!(square.len() == 4 && square.iter().all(|n| !n.is_smooth()));
        let circle: Vec<(f64, f64)> =
            (0..90).map(|i| (f64::from(i) * 4.0).to_radians()).map(|a| (50.0 * a.cos(), 50.0 * a.sin())).collect();
        let round = DrawnPath::smooth_outline(&circle, 0.5, true);
        assert!(round.len() < 40 && round.iter().skip(1).all(PathNode::is_smooth), "{round:?}");
        // A nib is thin along its angle and thick across it; a tapered stroke thin at its ends.
        let along = (40f64.to_radians().cos(), -(40f64.to_radians().sin()));
        assert!(PathBrush::Nib.share(0.5, along) < 0.2 && PathBrush::Nib.share(0.5, (-along.1, along.0)) > 0.95);
        assert!(PathBrush::Taper.share(0.0, (1.0, 0.0)) < 0.2 && PathBrush::Taper.share(0.5, (1.0, 0.0)) > 0.95);
    }
}
