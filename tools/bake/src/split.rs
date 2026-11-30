//! Building outlines split into pieces that each fill their fitted rectangle: the game
//! builds every outline as the rectangle around it, aligned with its longest edge
//! (`Footprint::fit` in `src/buildings.rs`), so an L, U or ring of a city block would
//! cover its courtyard and stick into the street. Courtyards (inner rings) are cut open
//! first, with a cut along one of their walls right through the building; then each
//! piece is cut at an inward corner along one of its walls, the cut that wastes the
//! least area, again and again, until every piece fills `FILL` of its rectangle.

use crate::Point;

/// A piece filling less of its fitted rectangle than this is cut further.
pub const FILL: f64 = 0.85;
/// No cut leaves a piece narrower (m) or smaller (m²) than this: a porch or a wall's
/// kink isn't worth a house of its own.
const MIN_WIDTH: f64 = 2.5;
const MIN_AREA: f64 = 12.0;
/// Corners turning inward by less than this (radians, about 15°) aren't cut at.
const MIN_TURN: f64 = 0.26;
/// At most this many pieces per outline.
const MAX_PIECES: usize = 64;

/// The two rings either side of a cut.
type Pieces = (Vec<Point>, Vec<Point>);

/// The pieces of the outline `outer` (not closed) with courtyards `inners`, each not
/// closed. An outline that fills its rectangle well enough comes back as it is, and so
/// does one that the cuts can't take apart cleanly (crossing itself, say).
pub fn split(outer: &[Point], inners: &[Vec<Point>]) -> Vec<Vec<Point>> {
    let outer = oriented(clean(outer), true);
    if outer.len() < 3 {
        return vec![outer];
    }
    let holes: Vec<Vec<Point>> = inners
        .iter()
        .map(|h| oriented(clean(h), false))
        .filter(|h| h.len() >= 3 && inside(&outer, h[0]))
        .collect();
    let whole = area(&outer) - holes.iter().map(|h| area(h)).sum::<f64>();
    let mut pieces = Vec::new();
    let mut todo = vec![(outer.clone(), holes)];
    while let Some((ring, holes)) = todo.pop() {
        if pieces.len() + todo.len() >= MAX_PIECES {
            return vec![outer];
        }
        if let Some(hole) = holes.first() {
            match through_cut(&ring, hole, &holes[1..]) {
                Some((a, b)) => {
                    // The other courtyards go with the piece they're in.
                    let (mut ha, mut hb) = (Vec::new(), Vec::new());
                    for h in &holes[1..] {
                        if inside(&a, h[0]) { &mut ha } else { &mut hb }.push(h.clone());
                    }
                    todo.push((a, ha));
                    todo.push((b, hb));
                }
                // A courtyard that can't be cut to (others in the way) is covered.
                None => todo.push((ring, holes[1..].to_vec())),
            }
            continue;
        }
        if fill(&ring) >= FILL {
            pieces.push(ring);
            continue;
        }
        match best_cut(&ring) {
            Some((a, b)) => {
                todo.push((a, Vec::new()));
                todo.push((b, Vec::new()));
            }
            None => pieces.push(ring),
        }
    }
    // Cuts on outlines that cross themselves come out wrong: then it stays whole.
    let total: f64 = pieces.iter().map(|p| area(p)).sum();
    if pieces.iter().any(|p| p.len() < 3 || signed_area(p) <= 0.0)
        || (total - whole).abs() > 0.01 * whole.abs() + 0.1
    {
        return vec![outer];
    }
    pieces
}

/// The fitted rectangle's area and width: aligned with the longest edge, as the game
/// fits it.
pub fn fit(ring: &[Point]) -> (f64, f64) {
    let n = ring.len();
    let longest = (0..n)
        .map(|i| sub(ring[(i + 1) % n], ring[i]))
        .max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b)))
        .unwrap_or((1.0, 0.0));
    let len = dot(longest, longest).sqrt().max(1e-12);
    let axis = (longest.0 / len, longest.1 / len);
    let extent = |dir: Point| {
        ring.iter()
            .map(|p| dot(*p, dir))
            .fold((f64::MAX, f64::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
    };
    let ((a0, a1), (p0, p1)) = (extent(axis), extent((-axis.1, axis.0)));
    let (length, width) = (a1 - a0, p1 - p0);
    (length * width, length.min(width))
}

/// How much of its fitted rectangle a ring fills.
pub fn fill(ring: &[Point]) -> f64 {
    area(ring) / fit(ring).0.max(1e-9)
}

/// The rectangle's area the ring doesn't fill.
fn waste(ring: &[Point]) -> f64 {
    fit(ring).0 - area(ring)
}

/// The best cut of a ring at one of its inward corners along one of the corner's walls:
/// the one leaving the least wasted area (then the shortest), if it saves enough and
/// leaves no sliver.
fn best_cut(ring: &[Point]) -> Option<Pieces> {
    // Best: the most area in pieces that are done (fill their rectangle), then the least
    // wasted, then the shortest cut. Every cut takes away an inward corner and adds
    // none, so the cutting ends.
    let mut best: Option<((f64, f64, f64), Pieces)> = None;
    let n = ring.len();
    for i in 0..n {
        let (a, v, b) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        if turn(a, v, b) > -MIN_TURN {
            continue;
        }
        for dir in [unit(sub(v, a)), unit(sub(v, b))] {
            let Some((j, hit, t)) = cast(ring, i, dir) else {
                continue;
            };
            let Some((p, q)) = cut(ring, i, j, hit) else {
                continue;
            };
            let small = |r: &[Point]| area(r) < MIN_AREA || fit(r).1 < MIN_WIDTH;
            if small(&p) || small(&q) {
                continue;
            }
            let done = |r: &[Point]| if fill(r) >= FILL { area(r) } else { 0.0 };
            let score = (-(done(&p) + done(&q)), waste(&p) + waste(&q), t);
            let better = |(d, w, l): (f64, f64, f64)| {
                score.0 < d - 0.01
                    || (score.0 < d + 0.01
                        && (score.1 < w - 0.01 || (score.1 < w + 0.01 && score.2 < l)))
            };
            if best.as_ref().is_none_or(|(b, _)| better(*b)) {
                best = Some((score, (p, q)));
            }
        }
    }
    best.map(|(_, pieces)| pieces)
}

/// Cuts a ring with a courtyard in two along the line of one of the courtyard's walls,
/// right through the building on both sides: the wall that leaves the least wasted
/// area. `None` if every such cut runs into another courtyard.
fn through_cut(ring: &[Point], hole: &[Point], others: &[Vec<Point>]) -> Option<Pieces> {
    let m = hole.len();
    let mut best: Option<(f64, Pieces)> = None;
    for e in 0..m {
        let (u, w) = (hole[e], hole[(e + 1) % m]);
        let dir = unit(sub(w, u));
        // Both ends of the wall out to the building's outside, not through a courtyard.
        let blocked = |from: Point, dir: Point| {
            let reach = ray_hit(ring, from, dir, None).map(|(_, _, t)| t);
            let hole_hit = ray_hit(hole, from, dir, Some(&[u, w])).map(|(_, _, t)| t);
            let other_hit = others
                .iter()
                .filter_map(|o| ray_hit(o, from, dir, None).map(|(_, _, t)| t))
                .fold(f64::MAX, f64::min);
            reach.is_none_or(|r| hole_hit.is_some_and(|h| h < r) || other_hit < r)
        };
        if blocked(w, dir) || blocked(u, (-dir.0, -dir.1)) {
            continue;
        }
        let (j1, h1, _) = ray_hit(ring, w, dir, None)?;
        let (j2, h2, _) = ray_hit(ring, u, (-dir.0, -dir.1), None)?;
        // Into the outline: the two hits.
        let mut outer = ring.to_vec();
        // The later edge first; the other insertion may move it on by one.
        let mut put_both = |(ja, ha): (usize, Point), (jb, hb): (usize, Point)| {
            let ka = insert(&mut outer, ja, ha);
            let before = outer.len();
            let kb = insert(&mut outer, jb, hb);
            let ka = if outer.len() > before && kb <= ka {
                ka + 1
            } else {
                ka
            };
            (ka, kb)
        };
        let (k1, k2) = if j1 >= j2 {
            put_both((j1, h1), (j2, h2))
        } else {
            let (k2, k1) = put_both((j2, h2), (j1, h1));
            (k1, k2)
        };
        if k1 == k2 {
            continue;
        }
        // The outline joined with the courtyard at w (a slit from the outside to w and
        // back), then cut from u to the second hit.
        let joined: Vec<Point> = outer[..=k1]
            .iter()
            .chain(hole[(e + 1) % m..].iter())
            .chain(hole[..=(e + 1) % m].iter())
            .chain(outer[k1..].iter())
            .copied()
            .collect();
        let at_u = k1 + 1 + (e + m - (e + 1) % m) % m;
        let at_h2 = if k2 < k1 { k2 } else { k2 + m + 2 };
        let Some((p, q)) = split_at(&joined, at_u, at_h2) else {
            continue;
        };
        let (p, q) = (clean(&p), clean(&q));
        if p.len() < 3 || q.len() < 3 {
            continue;
        }
        let after = waste(&p) + waste(&q);
        if best.as_ref().is_none_or(|(w, _)| after < *w) {
            best = Some((after, (p, q)));
        }
    }
    best.map(|(_, pieces)| pieces)
}

/// Cuts the ring from its corner `i` to `hit` on its edge `j`.
fn cut(ring: &[Point], i: usize, j: usize, hit: Point) -> Option<Pieces> {
    let mut ring = ring.to_vec();
    let before = ring.len();
    let k = insert(&mut ring, j, hit);
    let i = if ring.len() > before && k <= i {
        i + 1
    } else {
        i
    };
    let (p, q) = split_at(&ring, i, k)?;
    Some((clean(&p), clean(&q)))
}

/// The two rings either side of the chord from point `i` to point `k`.
fn split_at(ring: &[Point], i: usize, k: usize) -> Option<Pieces> {
    let n = ring.len();
    if i == k || (i + 1) % n == k || (k + 1) % n == i {
        return None;
    }
    let walk = |from: usize, to: usize| {
        let mut out = vec![ring[from]];
        let mut x = from;
        while x != to {
            x = (x + 1) % n;
            out.push(ring[x]);
        }
        out
    };
    Some((walk(i, k), walk(k, i)))
}

/// Puts `p` into the ring after point `j` (unless it is one of that edge's ends), and
/// returns its index.
fn insert(ring: &mut Vec<Point>, j: usize, p: Point) -> usize {
    let n = ring.len();
    let close = |a: Point| dist(a, p) < 0.01;
    if close(ring[j]) {
        j
    } else if close(ring[(j + 1) % n]) {
        (j + 1) % n
    } else {
        ring.insert(j + 1, p);
        j + 1
    }
}

/// Where a ray from corner `i` of the ring along `dir` first meets the ring: the edge,
/// the point and how far.
fn cast(ring: &[Point], i: usize, dir: Point) -> Option<(usize, Point, f64)> {
    let n = ring.len();
    let v = ring[i];
    (0..n)
        .filter(|&j| j != i && (j + 1) % n != i)
        .filter_map(|j| hit(v, dir, ring[j], ring[(j + 1) % n]).map(|(p, t)| (j, p, t)))
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// `cast` from a point `from` that may be on the ring (edges touching it, or the points
/// `skip`, are left out).
fn ray_hit(
    ring: &[Point],
    from: Point,
    dir: Point,
    skip: Option<&[Point]>,
) -> Option<(usize, Point, f64)> {
    let n = ring.len();
    (0..n)
        .filter(|&j| {
            let (a, b) = (ring[j], ring[(j + 1) % n]);
            !skip.is_some_and(|s| s.iter().any(|&p| dist(p, a) < 1e-9 || dist(p, b) < 1e-9))
        })
        .filter_map(|j| hit(from, dir, ring[j], ring[(j + 1) % n]).map(|(p, t)| (j, p, t)))
        .filter(|(_, _, t)| *t > 0.01)
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// Where the ray from `v` along `dir` crosses the segment a–b, and how far along.
fn hit(v: Point, dir: Point, a: Point, b: Point) -> Option<(Point, f64)> {
    let e = sub(b, a);
    let denom = cross(dir, e);
    if denom.abs() < 1e-12 {
        return None;
    }
    let w = sub(a, v);
    let (t, s) = (cross(w, e) / denom, cross(w, dir) / denom);
    (t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&s))
        .then_some(((v.0 + dir.0 * t, v.1 + dir.1 * t), t))
}

/// The turn at `v` (radians, positive towards the inside on a ring with positive area).
fn turn(a: Point, v: Point, b: Point) -> f64 {
    let (d0, d1) = (sub(v, a), sub(b, v));
    cross(d0, d1).atan2(dot(d0, d1))
}

/// The ring without repeated points.
fn clean(ring: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(ring.len());
    for &p in ring {
        if out.last().is_none_or(|&q| dist(p, q) >= 0.01) {
            out.push(p);
        }
    }
    while out.len() > 1 && dist(out[0], *out.last().unwrap()) < 0.01 {
        out.pop();
    }
    out
}

/// The ring turned to have positive (outlines) or negative (courtyards) signed area.
fn oriented(mut ring: Vec<Point>, positive: bool) -> Vec<Point> {
    if (signed_area(&ring) > 0.0) != positive {
        ring.reverse();
    }
    ring
}

fn signed_area(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| cross(ring[i], ring[(i + 1) % n]))
        .sum::<f64>()
        / 2.0
}

fn area(ring: &[Point]) -> f64 {
    signed_area(ring).abs()
}

/// Whether `p` is inside the ring (even-odd).
fn inside(ring: &[Point], p: Point) -> bool {
    let n = ring.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            odd = !odd;
        }
    }
    odd
}

fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn cross(a: Point, b: Point) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn dist(a: Point, b: Point) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

fn unit(a: Point) -> Point {
    let l = dot(a, a).sqrt().max(1e-12);
    (a.0 / l, a.1 / l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(pieces: &[Vec<Point>]) -> f64 {
        pieces.iter().map(|p| area(p)).sum()
    }

    fn all_fill(pieces: &[Vec<Point>]) -> bool {
        pieces.iter().all(|p| fill(p) >= FILL)
    }

    #[test]
    fn a_rectangular_house_stays_whole() {
        let house = [(0.0, 0.0), (12.0, 0.0), (12.0, 8.0), (0.0, 8.0)];
        assert_eq!(split(&house, &[]), vec![house.to_vec()]);
        // A small notch (a porch) isn't cut off.
        let notched = [
            (0.0, 0.0),
            (12.0, 0.0),
            (12.0, 8.0),
            (6.0, 8.0),
            (6.0, 6.5),
            (4.0, 6.5),
            (4.0, 8.0),
            (0.0, 8.0),
        ];
        assert_eq!(split(&notched, &[]).len(), 1);
    }

    #[test]
    fn an_l_is_cut_in_two() {
        let l = [
            (0.0, 0.0),
            (30.0, 0.0),
            (30.0, 10.0),
            (10.0, 10.0),
            (10.0, 30.0),
            (0.0, 30.0),
        ];
        let pieces = split(&l, &[]);
        assert_eq!(pieces.len(), 2);
        assert!((total(&pieces) - 500.0).abs() < 1e-6);
        assert!(all_fill(&pieces));
    }

    #[test]
    fn a_u_is_cut_in_three() {
        let u = [
            (0.0, 0.0),
            (40.0, 0.0),
            (40.0, 30.0),
            (30.0, 30.0),
            (30.0, 10.0),
            (10.0, 10.0),
            (10.0, 30.0),
            (0.0, 30.0),
        ];
        let pieces = split(&u, &[]);
        assert_eq!(pieces.len(), 3);
        assert!((total(&pieces) - 800.0).abs() < 1e-6);
        assert!(all_fill(&pieces));
    }

    #[test]
    fn a_block_round_a_courtyard_is_cut_into_wings() {
        let block = [(0.0, 0.0), (50.0, 0.0), (50.0, 40.0), (0.0, 40.0)];
        // Turned either way round: the cuts orient the rings themselves.
        let yard = vec![(12.0, 12.0), (12.0, 28.0), (38.0, 28.0), (38.0, 12.0)];
        let pieces = split(&block, &[yard]);
        assert!((3..=5).contains(&pieces.len()), "{} pieces", pieces.len());
        assert!((total(&pieces) - (2000.0 - 26.0 * 16.0)).abs() < 1e-6);
        assert!(all_fill(&pieces));
        // Nothing of the courtyard is covered.
        for p in &pieces {
            assert!(!inside(p, (25.0, 20.0)));
        }
    }

    #[test]
    fn a_skewed_block_with_a_courtyard_still_adds_up() {
        let block = [(0.0, 0.0), (60.0, 5.0), (55.0, 50.0), (-3.0, 45.0)];
        let yard = vec![(14.0, 14.0), (44.0, 17.0), (42.0, 34.0), (12.0, 32.0)];
        let pieces = split(&block, std::slice::from_ref(&yard));
        let whole = area(&block) - area(&yard);
        assert!(pieces.len() >= 3);
        assert!((total(&pieces) - whole).abs() < 0.01 * whole);
    }
}
