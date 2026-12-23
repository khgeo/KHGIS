//! Shapes on a page joined, cut and intersected: a layout's Combine Shapes. Each shape is its
//! outlines, filled by the even-odd rule (an outline inside another is a hole).

use rustgis_data::Geometry;

use geo::{BooleanOps, Coord, LineString, MultiPolygon, Polygon};

/// How shapes are combined, the first the lowest on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combine {
    /// All of them as one.
    Union,
    /// The first with the others cut out of it.
    Subtract,
    /// Only where all of them overlap.
    Intersect,
    /// All of them but where two overlap.
    Exclude,
}

impl Combine {
    pub const ALL: [Combine; 4] = [Combine::Union, Combine::Subtract, Combine::Intersect, Combine::Exclude];

    pub fn code(self) -> &'static str {
        match self {
            Combine::Union => "union",
            Combine::Subtract => "subtract",
            Combine::Intersect => "intersect",
            Combine::Exclude => "exclude",
        }
    }

    pub fn from_code(code: &str) -> Option<Combine> {
        Combine::ALL.into_iter().find(|c| c.code().eq_ignore_ascii_case(code))
    }
}

/// An outline as points, closed or not.
type Outline = Vec<(f64, f64)>;

fn shape(outlines: &[Outline]) -> MultiPolygon<f64> {
    outlines.iter().filter(|o| o.len() > 2).fold(MultiPolygon::new(Vec::new()), |all, o| {
        let ring = LineString::from(o.iter().map(|(x, y)| Coord { x: *x, y: *y }).collect::<Vec<_>>());
        all.xor(&MultiPolygon::new(vec![Polygon::new(ring, Vec::new())]))
    })
}

/// The shapes combined: the outlines of what is left, none closed by repeating its first point.
/// Empty when nothing is left.
pub fn combine(shapes: &[Vec<Outline>], how: Combine) -> Vec<Outline> {
    let mut each = shapes.iter().map(|s| shape(s));
    let Some(first) = each.next() else { return Vec::new() };
    let all = each.fold(first, |a, b| match how {
        Combine::Union => a.union(&b),
        Combine::Subtract => a.difference(&b),
        Combine::Intersect => a.intersection(&b),
        Combine::Exclude => a.xor(&b),
    });
    let open = |l: &LineString<f64>| -> Outline {
        let mut o: Outline = l.0.iter().map(|c| (c.x, c.y)).collect();
        if o.len() > 1 && o.first() == o.last() {
            o.pop();
        }
        o
    };
    all.0.iter().flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors())).map(open).filter(|o| o.len() > 2).collect()
}

/// Two features' polygons combined, holes and all; none when nothing is left (or either isn't
/// polygons).
pub fn combine_polygons(a: &Geometry, b: &Geometry, how: Combine) -> Option<Geometry> {
    let of = |g: &Geometry| -> Option<MultiPolygon<f64>> {
        let Geometry::Polygon(ps) = g else { return None };
        let ring = |r: &Vec<rustgis_geom::Coord>| LineString::from(r.iter().map(|c| Coord { x: c.x, y: c.y }).collect::<Vec<_>>());
        Some(MultiPolygon::new(
            ps.iter().filter_map(|p| Some(Polygon::new(ring(p.first()?), p.iter().skip(1).map(ring).collect()))).collect(),
        ))
    };
    let (a, b) = (of(a)?, of(b)?);
    let made = match how {
        Combine::Union => a.union(&b),
        Combine::Subtract => a.difference(&b),
        Combine::Intersect => a.intersection(&b),
        Combine::Exclude => a.xor(&b),
    };
    let ring = |l: &LineString<f64>| l.0.iter().map(|c| rustgis_geom::Coord::new(c.x, c.y)).collect::<Vec<_>>();
    let polygons: Vec<_> = made
        .0
        .iter()
        .map(|p| std::iter::once(p.exterior()).chain(p.interiors()).map(ring).filter(|r| r.len() > 3).collect::<Vec<_>>())
        .filter(|p| !p.is_empty())
        .collect();
    (!polygons.is_empty()).then_some(Geometry::Polygon(polygons))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, d: f64) -> Vec<Outline> {
        vec![vec![(x, y), (x + d, y), (x + d, y + d), (x, y + d)]]
    }

    /// The area an even-odd fill of `outlines` covers, where none cross.
    fn area(outlines: &[Outline]) -> f64 {
        use geo::Area;
        shape(outlines).unsigned_area()
    }

    #[test]
    fn squares_are_joined_cut_and_intersected() {
        let two = [square(0.0, 0.0, 10.0), square(5.0, 0.0, 10.0)];
        for (how, want) in [(Combine::Union, 150.0), (Combine::Subtract, 50.0), (Combine::Intersect, 50.0), (Combine::Exclude, 100.0)] {
            assert!((area(&combine(&two, how)) - want).abs() < 1e-3, "{how:?}");
            assert_eq!(Combine::from_code(how.code()), Some(how));
        }
        // One inside the other cut out: a hole, and that shape used again keeps it.
        let ring = combine(&[square(0.0, 0.0, 10.0), square(3.0, 3.0, 4.0)], Combine::Subtract);
        assert_eq!(ring.len(), 2);
        assert!((area(&combine(&[ring, square(20.0, 0.0, 2.0)], Combine::Union)) - 88.0).abs() < 1e-3);
        // Apart, nothing is shared.
        assert!(combine(&[square(0.0, 0.0, 1.0), square(5.0, 5.0, 1.0)], Combine::Intersect).is_empty());
    }
}
