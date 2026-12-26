//! Points in the plane (x east, z south, m), lines and rings of them: the small geometry every
//! module of the bake uses. A ring may be closed (its first point again at its end) or not,
//! unless it says so.

use std::borrow::Borrow;

use crate::Point;

pub fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}

pub fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

pub fn scale(a: Point, s: f64) -> Point {
    (a.0 * s, a.1 * s)
}

pub fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

pub fn cross(a: Point, b: Point) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

/// As long as 1, the same way.
pub fn unit(a: Point) -> Point {
    let l = a.0.hypot(a.1).max(1e-12);
    (a.0 / l, a.1 / l)
}

/// The game's `perp`: to the left of `a` as the file has it (x east, z south: the right
/// as driven along `a`).
pub fn perp(a: Point) -> Point {
    (-a.1, a.0)
}

pub fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// How far `p` is from the segment from `a` to `b`, and how far along it (0 to 1) the nearest
/// point is.
pub fn nearest_on(p: Point, a: Point, b: Point) -> (f64, f64) {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dz * dz).max(1e-12);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
    ((p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dz * t), t)
}

/// How far `p` is from the segment from `a` to `b`.
pub fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    nearest_on(p, a, b).0
}

/// A line's length.
pub fn length(line: &[Point]) -> f64 {
    line.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// The line's points and what's between them, at most `step` apart.
pub fn along(line: &[Point], step: f64) -> Vec<Point> {
    let mut out: Vec<Point> = line.first().copied().into_iter().collect();
    for w in line.windows(2) {
        let n = (distance(w[0], w[1]) / step).ceil().max(1.0) as usize;
        let d = sub(w[1], w[0]);
        out.extend((1..=n).map(|k| add(w[0], scale(d, k as f64 / n as f64))));
    }
    out
}

/// The box round the points: its lower and its upper corner.
pub fn bounds<P: Borrow<Point>>(points: impl IntoIterator<Item = P>) -> (Point, Point) {
    points.into_iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            let p = p.borrow();
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

/// The middle of the points (their mean).
pub fn middle(points: &[Point]) -> Point {
    let n = points.len().max(1) as f64;
    let sum = points.iter().fold((0.0, 0.0), |s, &p| add(s, p));
    (sum.0 / n, sum.1 / n)
}

/// A ring's area, positive for one turning from x towards z.
pub fn signed_area(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| cross(ring[i], ring[(i + 1) % n]))
        .sum::<f64>()
        / 2.0
}

pub fn area(ring: &[Point]) -> f64 {
    signed_area(ring).abs()
}

/// Whether `p` is inside the ring (even-odd).
pub fn inside(ring: &[Point], (x, z): Point) -> bool {
    let mut inside = false;
    let mut before = ring.last();
    for a in ring {
        let ((xi, zi), &(xj, zj)) = (*a, before.unwrap_or(a));
        if (zi > z) != (zj > z) && x < (xj - xi) * (z - zi) / (zj - zi) + xi {
            inside = !inside;
        }
        before = Some(a);
    }
    inside
}

/// Whether `p` is inside an odd number of the rings: an outline with its holes.
pub fn inside_rings(rings: &[Vec<Point>], p: Point) -> bool {
    rings.iter().filter(|ring| inside(ring, p)).count() % 2 == 1
}

/// How far `p` is from the ring's line, inside or outside.
pub fn ring_distance(ring: &[Point], p: Point) -> f64 {
    (0..ring.len())
        .map(|i| to_segment(p, ring[i], ring[(i + 1) % ring.len()]))
        .fold(f64::MAX, f64::min)
}
