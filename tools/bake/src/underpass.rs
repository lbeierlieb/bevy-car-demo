//! Underpasses: a way running under a road that has no bridge mapped.
//!
//! OSM maps an underpass as the lower way in a `tunnel` (or on a lower `layer`) and the
//! road over it untagged, crossing it without a shared node. Laid as mapped, both would lie
//! on the ground and be tied into one surface where they overlap (`roads::tie_overlaps`):
//! the upper road dipped down to the lower one, and the lower one crossed it at grade. So
//! the stretch of the upper road over the lower way is made a bridge (`spans`, `split`): a
//! road of its own between two new nodes (ids counting up from `NODES`), to everything
//! after as a mapped bridge is (the profile carries its deck across from its approaches,
//! the ground under it is carved, it gets parapets and no ties). The lower way keeps to
//! its own ground, cut and filled to it.
//!
//! - **Lower ways** (`Lower::of`): ways in a tunnel up to `UNDERPASS` long (a path's
//!   too), and ways on a lower `layer` than the road over them. A longer tunnel is a real
//!   one, under a hill, which the map can't build: a road's lies on the ground as mapped
//!   with nothing over it made a bridge, a path's is left out.
//! - **Upper roads**: everything laid on the ground (not a bridge, not in a tunnel, not a
//!   waterway; paths and rails too) whose centreline crosses a lower way's without a
//!   shared node. A carriageway is looked at where `motorway::widen` will move it.
//! - **The deck** spans the lower way's width and `CLEAR` beyond each edge, across the
//!   upper road's whole width at the angle they cross (`MIN_SINE` at the shallowest).
//!   Decks less than `MIN_GROUND` apart are one, and one ending nearer than that to the
//!   road's end runs on to it, so no stub of road lies on the ground between. A path's
//!   deck is at least `FOOT_BRIDGE_WIDTH` wide, as a foot bridge's.
//! - **Junctions** (`Junctions`: a node the road shares with another road, path or rail,
//!   but for a continuation, where it and one other way end and nothing else meets): a
//!   deck never reaches one. Running on to the road's end, two decks started at one
//!   junction and parted, each one's parapets in the other's lane. Where a deck would
//!   cover a junction or end nearer than `MIN_GROUND` to one, the road gets none there:
//!   it keeps to its own ground, and is kept out of the tie with the lower way (`spans`'
//!   second list, `roads::profiles`' `apart`), so neither drags the other to its level.
//!   Only a dead end or a continuation is run on to, so a whole way is a deck only when
//!   both its ends are one of those. A path over a path gets no deck either, likewise
//!   (a foot bridge, parapets and all, for a footpath's underpass is out of scale).
//! - **A path's tunnel no deck can go over is left out**: where a road for cars crosses
//!   it with no deck (a junction near), the road above was still bent and cut by the
//!   path's cutting under it (user's decision: the one under the B 279 at (2232, 4293)
//!   goes; the rule is ours). A path's underpass isn't for cars, so it goes (`unbridged`
//!   in `main.rs`, found before anything is laid: no deck over it elsewhere either; the
//!   path's ways either side stay, ending at its ends).
//! - **Culverts** (waterways in a tunnel) are never lower ways: roads aren't tied to
//!   waterways anyway, and the stream runs on under them.

use std::collections::{HashMap, HashSet};

use crate::Point;
use crate::geometry::length;
use crate::osm::Tags;
use crate::roads::{Road, RoadKind};

/// A tunnel this long or shorter is an underpass (m); a longer one is a real tunnel.
pub const UNDERPASS: f64 = 100.0;
/// The deck reaches this far beyond the lower way's edges (m): room for the ground to
/// slope up from it, so the approaches' lidar is the embankment's, not the cutting's.
const CLEAR: f64 = 6.0;
/// The sine of the shallowest angle a deck is sized for (a shallower crossing is taken
/// as this one, so a deck doesn't grow without bound).
const MIN_SINE: f64 = 0.3;
/// Two decks nearer than this are one; a deck this near a road's end runs on to it (m).
const MIN_GROUND: f64 = 12.0;
/// New nodes where a road is split, ids counting up from here (`CLIPPED` in `main.rs`
/// counts up from `i64::MIN / 2`).
pub const NODES: i64 = i64::MIN / 4;

/// Which ways meet at each node: per node, (way, whether the node is one of its ends).
#[derive(Default)]
pub struct Junctions(HashMap<i64, Vec<(i64, bool)>>);

impl Junctions {
    /// Adds the way `way` through `refs` (a road, path or rail; not a waterway).
    pub fn add(&mut self, way: i64, refs: &[i64]) {
        for (i, &node) in refs.iter().enumerate() {
            let end = i == 0 || i + 1 == refs.len();
            let list = self.0.entry(node).or_default();
            match list.iter_mut().find(|e| e.0 == way) {
                Some(e) => e.1 |= end,
                None => list.push((way, end)),
            }
        }
    }

    /// The nodes of `way` (through `refs`) that are junctions: shared with another way, but
    /// for a continuation (only one other way there, both ending at it).
    pub fn of(&self, way: i64, refs: &[i64]) -> HashSet<i64> {
        let last = refs.len().saturating_sub(1);
        (refs.iter().enumerate())
            .filter(|&(i, node)| {
                let others: Vec<&(i64, bool)> = (self.0.get(node).into_iter().flatten())
                    .filter(|e| e.0 != way)
                    .collect();
                match others[..] {
                    [] => false,
                    [&(_, other_end)] => !(other_end && (i == 0 || i == last)),
                    _ => true,
                }
            })
            .map(|(_, &node)| node)
            .collect()
    }
}

/// A way something may pass over: its line, half its width and its nodes.
pub struct Lower {
    way: i64,
    points: Vec<Point>,
    half: f64,
    nodes: HashSet<i64>,
    /// Its `layer`, and whether it's in a tunnel (under anything crossing it).
    layer: i32,
    tunnel: bool,
    /// A path (not a rail).
    path: bool,
    /// Its bounding box, grown by `half`.
    lo: Point,
    hi: Point,
}

/// A way's `layer` (0 untagged or unreadable).
pub fn layer(tags: &Tags) -> i32 {
    (tags.get("layer"))
        .and_then(|l| l.split(';').next()?.trim().parse().ok())
        .unwrap_or(0)
}

/// Whether a way is in a tunnel (of any kind but `tunnel=no`).
pub fn tunnel(tags: &Tags) -> bool {
    tags.get("tunnel").is_some_and(|t| t != "no")
}

impl Lower {
    /// The way `way` (of `kind`, a `path` or not, laid on the ground `width` wide along
    /// `mapped`, its nodes and their points) as a way others may pass over: in a tunnel no longer than
    /// `UNDERPASS`, or on a layer other than 0 and in no longer tunnel. None for anything
    /// else: a waterway (a culvert too), a rail in a tunnel (not laid), a bridge.
    pub fn of(
        way: i64,
        kind: RoadKind,
        path: bool,
        tags: &Tags,
        width: f64,
        mapped: &[(i64, Point)],
    ) -> Option<Self> {
        let points: Vec<Point> = mapped.iter().map(|m| m.1).collect();
        let length: f64 = length(&points);
        let (tunnel, layer) = (tunnel(tags), layer(tags));
        if kind == RoadKind::Water
            || kind == RoadKind::Ballast && tunnel
            || tags.get("bridge").is_some_and(|b| b != "no")
            || points.len() < 2
            || tunnel && length > UNDERPASS
            || !tunnel && layer == 0
        {
            return None;
        }
        let half = width / 2.0;
        let lo = points.iter().fold((f64::MAX, f64::MAX), |l, p| {
            (l.0.min(p.0 - half), l.1.min(p.1 - half))
        });
        let hi = points.iter().fold((f64::MIN, f64::MIN), |h, p| {
            (h.0.max(p.0 + half), h.1.max(p.1 + half))
        });
        Some(Self {
            way,
            points,
            half,
            nodes: mapped.iter().map(|m| m.0).collect(),
            layer,
            tunnel,
            path: path && kind != RoadKind::Ballast,
            lo,
            hi,
        })
    }
}

impl Lower {
    /// The way's id.
    pub fn way(&self) -> i64 {
        self.way
    }

    /// A path (not a rail) in a tunnel.
    pub fn path_in_tunnel(&self) -> bool {
        self.path && self.tunnel
    }
}

/// The stretches of `road` (on the ground, the way `way` on `layer`, its nodes as mapped
/// `nodes`, of which `junctions` are junctions) over the `lowers` it crosses, as (from, to)
/// metres along its points, in order and apart (see the header); and the lower ways it
/// crosses where it gets no deck (a junction near, a path over a path: it's kept out of
/// the tie with them).
/// `right`: how far `motorway::widen` will move it to the right as driven (0 but for
/// carriageways), so it's looked at where it will lie.
pub fn spans(
    road: &Road,
    way: i64,
    layer: i32,
    nodes: &HashSet<i64>,
    junctions: &HashSet<i64>,
    right: f64,
    lowers: &[Lower],
) -> (Vec<(f64, f64)>, Vec<i64>) {
    let p = &road.points;
    let n = p.len();
    // The centreline where it will lie.
    let line: Vec<Point> = (0..n)
        .map(|i| {
            let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(n - 1)]);
            let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
            (
                p[i].0 - (b.1 - a.1) / l * right,
                p[i].1 + (b.0 - a.0) / l * right,
            )
        })
        .collect();
    let reach = road.width / 2.0;
    let lo = line.iter().fold((f64::MAX, f64::MAX), |l, q| {
        (l.0.min(q.0 - reach), l.1.min(q.1 - reach))
    });
    let hi = line.iter().fold((f64::MIN, f64::MIN), |h, q| {
        (h.0.max(q.0 + reach), h.1.max(q.1 + reach))
    });
    let mut along = vec![0.0];
    for w in p.windows(2) {
        along.push(along[along.len() - 1] + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
    }
    let total = along[n - 1];
    // Where along it the junctions are.
    let at_junctions: Vec<f64> = (road.nodes.iter().zip(&along))
        .filter(|(node, _)| node.is_some_and(|node| junctions.contains(&node)))
        .map(|(_, &a)| a)
        .collect();
    let mut spans: Vec<(f64, f64)> = Vec::new();
    let mut apart: Vec<i64> = Vec::new();
    let path = road.path && road.kind != RoadKind::Ballast;
    for lower in lowers {
        if lower.way == way
            || !(lower.tunnel || lower.layer < layer)
            || lower.hi.0 < lo.0
            || lower.lo.0 > hi.0
            || lower.hi.1 < lo.1
            || lower.lo.1 > hi.1
            || nodes.iter().any(|node| lower.nodes.contains(node))
        {
            continue;
        }
        for (i, s) in line.windows(2).enumerate() {
            for t in lower.points.windows(2) {
                let Some((u, sine, cosine)) = crossing(s[0], s[1], t[0], t[1]) else {
                    continue;
                };
                let at = along[i] + (along[i + 1] - along[i]) * u;
                let sine = sine.max(MIN_SINE);
                let half = (lower.half + CLEAR + reach * cosine) / sine;
                let (a, b) = (at - half, at + half);
                // No deck over a junction or ending near one, nor a path's over a path.
                if path && lower.path
                    || (at_junctions.iter()).any(|&j| a - MIN_GROUND < j && j < b + MIN_GROUND)
                {
                    if !apart.contains(&lower.way) {
                        apart.push(lower.way);
                    }
                } else {
                    spans.push((a, b));
                }
            }
        }
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        let (a, b) = (if a < MIN_GROUND { 0.0 } else { a }, b);
        let b = if total - b < MIN_GROUND { total } else { b };
        match merged.last_mut() {
            Some(last) if a - last.1 < MIN_GROUND => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    (merged, apart)
}

/// Where the segment a–b crosses c–d: how far along a–b (0 to 1), and the sine and
/// cosine (both positive) of the angle between them. None if they don't cross.
fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<(f64, f64, f64)> {
    let (r, s) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
    let denominator = r.0 * s.1 - r.1 * s.0;
    let (lr, ls) = (r.0.hypot(r.1), s.0.hypot(s.1));
    if denominator.abs() < 1e-12 || lr < 1e-9 || ls < 1e-9 {
        return None;
    }
    let (qx, qz) = (c.0 - a.0, c.1 - a.1);
    let u = (qx * s.1 - qz * s.0) / denominator;
    let v = (qx * r.1 - qz * r.0) / denominator;
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return None;
    }
    let sine = denominator.abs() / (lr * ls);
    let cosine = ((r.0 * s.0 + r.1 * s.1) / (lr * ls)).abs();
    Some((u, sine, cosine))
}

/// `road` split at the ends of `spans` (from `spans`) into pieces, the spans' pieces
/// bridges (`deck` wide), each cut a node of both pieces: a point of the road there (its
/// node, or a new one from `next`), or a new point between two with a new node.
pub fn split(road: Road, spans: &[(f64, f64)], deck: f64, next: &mut i64) -> Vec<Road> {
    if spans.is_empty() {
        return vec![road];
    }
    let (mut points, mut nodes) = (Vec::new(), Vec::new());
    let mut along = 0.0;
    // Each cut's index in the new points.
    let mut cuts = Vec::new();
    let mut wanted: Vec<f64> = spans.iter().flat_map(|&(a, b)| [a, b]).collect();
    wanted.reverse();
    let mut fresh = || {
        *next += 1;
        *next
    };
    for (i, &q) in road.points.iter().enumerate() {
        if i > 0 {
            let before = road.points[i - 1];
            let step = (q.0 - before.0).hypot(q.1 - before.1);
            // Cuts between the point before and this one, not near either.
            while let Some(&c) = wanted.last() {
                if c > along + step - 0.05 || c <= 0.0 {
                    break;
                }
                wanted.pop();
                if c - along < 0.05 {
                    continue;
                }
                let t = (c - along) / step;
                points.push((
                    before.0 + (q.0 - before.0) * t,
                    before.1 + (q.1 - before.1) * t,
                ));
                nodes.push(Some(fresh()));
                cuts.push(points.len() - 1);
            }
            along += step;
        }
        points.push(q);
        nodes.push(road.nodes[i]);
        // A cut on (or within a few centimetres of) this point, inside the road.
        while let Some(&c) = wanted.last() {
            if c > along + 0.05 {
                break;
            }
            wanted.pop();
            let last = i + 1 == road.points.len();
            if i > 0 && !last && cuts.last() != Some(&(points.len() - 1)) {
                let k = points.len() - 1;
                if nodes[k].is_none() {
                    nodes[k] = Some(fresh());
                }
                cuts.push(k);
            }
        }
    }
    let bounds: Vec<usize> = [0]
        .into_iter()
        .chain(cuts)
        .chain([points.len() - 1])
        .collect();
    let mut pieces = Vec::new();
    let mut from_along = 0.0;
    for w in bounds.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b <= a {
            continue;
        }
        let length: f64 = (points[a..=b].windows(2))
            .map(|s| (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1))
            .sum();
        let middle = from_along + length / 2.0;
        from_along += length;
        let bridge = spans.iter().any(|&(s, e)| s <= middle && middle <= e);
        let width = if bridge { deck } else { road.width };
        pieces.push(Road {
            width,
            bridge,
            ends: [(width, 0.0); 2],
            runs_into: [None; 2],
            widths: vec![width; b - a + 1],
            points: points[a..=b].to_vec(),
            nodes: nodes[a..=b].to_vec(),
            heights: Vec::new(),
            ..road.clone()
        });
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(list: &[(&str, &str)]) -> Tags {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_road_over_a_tunnel_keeps_its_level() {
        // A 7 m road along x on an embankment 5 m high, and a 4 m road in a tunnel under
        // it at x = 100, in a cutting down to the ground (the lidar has no deck).
        let lidar = |(x, _): Point| {
            let off = (x - 100.0_f64).abs();
            5.0 * ((off - 4.0) / 3.0).clamp(0.0, 1.0)
        };
        let lay = |bridged: bool| {
            let mapped: Vec<(i64, Point)> = (0..=4).map(|k| (k, (k as f64 * 50.0, 0.0))).collect();
            let road = Road::new(RoadKind::Asphalt, 7.0, false, &mapped);
            let under = [(100, (100.0, -30.0)), (101, (100.0, 30.0))];
            let tunnel = &tags(&[("tunnel", "yes")]);
            let lower = Lower::of(100, RoadKind::Asphalt, false, tunnel, 4.0, &under).unwrap();
            let spans = if bridged {
                spans(
                    &road,
                    1,
                    0,
                    &(0..=4).collect(),
                    &HashSet::new(),
                    0.0,
                    &[lower],
                )
                .0
            } else {
                Vec::new()
            };
            let mut roads = split(road, &spans, 7.0, &mut NODES.clone());
            roads.push(Road::new(RoadKind::Asphalt, 4.0, false, &under));
            crate::roads::taper(&mut roads);
            crate::roads::profiles(
                &mut roads,
                &Default::default(),
                &Default::default(),
                &[],
                lidar,
            );
            roads
        };
        // The road over it: on its embankment all along, the deck straight across.
        let roads = lay(true);
        let (upper, lower) = roads.split_at(roads.len() - 1);
        assert_eq!(upper.len(), 3);
        assert!(upper[1].bridge && !upper[0].bridge && !upper[2].bridge);
        let lowest = (upper.iter().flat_map(|r| &r.heights)).fold(f64::MAX, |a, &h| a.min(h));
        assert!(
            lowest > 4.95,
            "the road over the tunnel dips to {lowest:.2} m"
        );
        // The road under it: on its own ground, not tied up to the deck.
        let middle = lower[0].heights[lower[0].heights.len() / 2];
        assert!(
            middle.abs() < 0.05,
            "the road in the tunnel is at {middle:.2} m"
        );
        // Laid as mapped, both meet halfway.
        let roads = lay(false);
        let dip = roads[0].heights[100];
        assert!(dip < 4.0, "{dip}");
    }

    #[test]
    fn a_road_over_a_tunnel_is_a_bridge_there() {
        // A road along x, a 4 m track in a tunnel crossing it square at x = 100.
        let mapped: Vec<(i64, Point)> = (0..=4).map(|k| (k, (k as f64 * 50.0, 0.0))).collect();
        let road = Road::new(RoadKind::Asphalt, 7.0, false, &mapped);
        let under = [(100, (100.0, -20.0)), (101, (100.0, 20.0))];
        let lower = Lower::of(
            100,
            RoadKind::Asphalt,
            false,
            &tags(&[("tunnel", "yes")]),
            4.0,
            &under,
        )
        .unwrap();
        let nodes: HashSet<i64> = (0..=4).collect();
        let spans = spans(&road, 1, 0, &nodes, &HashSet::new(), 0.0, &[lower]).0;
        // The track's width and `CLEAR` either side.
        let half = 2.0 + CLEAR;
        assert_eq!(spans.len(), 1);
        assert!((spans[0].0 - (100.0 - half)).abs() < 1e-6, "{spans:?}");
        assert!((spans[0].1 - (100.0 + half)).abs() < 1e-6, "{spans:?}");
        let mut next = NODES;
        let pieces = split(road, &spans, 7.0, &mut next);
        assert_eq!(pieces.len(), 3);
        assert_eq!(
            pieces.iter().map(|p| p.bridge).collect::<Vec<_>>(),
            [false, true, false]
        );
        // The pieces meet at the new nodes, exactly.
        for w in pieces.windows(2) {
            assert_eq!(w[0].points.last(), w[1].points.first());
            assert_eq!(w[0].nodes.last(), w[1].nodes.first());
            assert!(w[0].nodes.last().unwrap().is_some_and(|n| n > NODES));
        }
        let deck = &pieces[1];
        assert!((deck.points[0].0 - (100.0 - half)).abs() < 1e-6);
        assert!((deck.points.last().unwrap().0 - (100.0 + half)).abs() < 1e-6);
        // The mapped nodes are all still there.
        let kept: HashSet<i64> = pieces
            .iter()
            .flat_map(|p| p.nodes.iter().flatten())
            .copied()
            .collect();
        assert!((0..=4).all(|n| kept.contains(&n)));
    }

    #[test]
    fn what_shares_a_node_or_lies_higher_is_no_underpass() {
        let mapped: Vec<(i64, Point)> = (0..=4).map(|k| (k, (k as f64 * 50.0, 0.0))).collect();
        let road = Road::new(RoadKind::Asphalt, 7.0, false, &mapped);
        let nodes: HashSet<i64> = (0..=4).collect();
        let across = |tags: &Tags, first: i64| {
            let under = [
                (first, (100.0, -20.0)),
                (2, (100.0, 0.0)),
                (first + 1, (100.0, 20.0)),
            ];
            Lower::of(100, RoadKind::Asphalt, false, tags, 4.0, &under)
        };
        // A tunnel meeting the road at its node.
        let joined = across(&tags(&[("tunnel", "yes")]), 100).unwrap();
        assert!(
            spans(&road, 1, 0, &nodes, &HashSet::new(), 0.0, &[joined])
                .0
                .is_empty()
        );
        // A way on the ground, a long tunnel, `tunnel=no`.
        assert!(
            Lower::of(
                100,
                RoadKind::Asphalt,
                false,
                &tags(&[]),
                4.0,
                &[(1, (0.0, 0.0)), (2, (1.0, 0.0))]
            )
            .is_none()
        );
        let long = [(1, (0.0, 0.0)), (2, (UNDERPASS + 1.0, 0.0))];
        assert!(
            Lower::of(
                100,
                RoadKind::Asphalt,
                false,
                &tags(&[("tunnel", "yes")]),
                4.0,
                &long
            )
            .is_none()
        );
        assert!(
            Lower::of(
                100,
                RoadKind::Asphalt,
                false,
                &tags(&[("tunnel", "no")]),
                4.0,
                &long
            )
            .is_none()
        );
        // A way on layer 1 crossing (without a node) a road on layer 0 isn't under it,
        // but it is under a road on layer 2.
        let under = [(100, (100.0, -20.0)), (101, (100.0, 20.0))];
        let up = Lower::of(
            100,
            RoadKind::Asphalt,
            false,
            &tags(&[("layer", "1")]),
            4.0,
            &under,
        )
        .unwrap();
        assert!(
            spans(&road, 1, 0, &nodes, &HashSet::new(), 0.0, &[up])
                .0
                .is_empty()
        );
        let up = Lower::of(
            100,
            RoadKind::Asphalt,
            false,
            &tags(&[("layer", "1")]),
            4.0,
            &under,
        )
        .unwrap();
        assert_eq!(
            spans(&road, 1, 2, &nodes, &HashSet::new(), 0.0, &[up])
                .0
                .len(),
            1
        );
    }

    #[test]
    fn decks_near_each_other_or_a_roads_end_run_together() {
        // Under a 100 m road two 2 m tunnels 15 m apart (their decks a metre apart), and
        // one 10 m from its end.
        let mapped = [(0, (0.0, 0.0)), (1, (100.0, 0.0))];
        let road = Road::new(RoadKind::Asphalt, 7.0, false, &mapped);
        let nodes: HashSet<i64> = [0, 1].into();
        let lowers: Vec<Lower> = [40.0, 55.0, 90.0]
            .iter()
            .enumerate()
            .map(|(k, &x)| {
                let under = [
                    (10 * k as i64 + 10, (x, -20.0)),
                    (10 * k as i64 + 11, (x, 20.0)),
                ];
                Lower::of(
                    k as i64 + 10,
                    RoadKind::Asphalt,
                    false,
                    &tags(&[("tunnel", "yes")]),
                    2.0,
                    &under,
                )
                .unwrap()
            })
            .collect();
        let spans = spans(&road, 1, 0, &nodes, &HashSet::new(), 0.0, &lowers).0;
        let half = 1.0 + CLEAR;
        assert_eq!(spans.len(), 2, "{spans:?}");
        assert!((spans[0].0 - (40.0 - half)).abs() < 1e-6, "{spans:?}");
        assert!((spans[0].1 - (55.0 + half)).abs() < 1e-6, "{spans:?}");
        assert!((spans[1].0 - (90.0 - half)).abs() < 1e-6, "{spans:?}");
        assert_eq!(spans[1].1, 100.0);
        let mut next = NODES;
        let pieces = split(road, &spans, 7.0, &mut next);
        assert_eq!(
            pieces.iter().map(|p| p.bridge).collect::<Vec<_>>(),
            [false, true, false, true]
        );
        // The last deck ends at the road's own end node; three new nodes.
        assert_eq!(pieces[3].nodes.last(), Some(&Some(1)));
        assert_eq!(next, NODES + 3);
    }

    #[test]
    fn a_deck_stops_short_of_a_junction() {
        // Two 7 m roads leave junction node 0 (where a third one ends too) 30° apart, one
        // along x, both on an embankment 5 m high; a 4 m road in a tunnel crosses both 6 m
        // out, square to the first, in a cutting down to the ground.
        let lidar = |(x, _): Point| 5.0 * ((x - 6.0_f64).abs() - 2.0).clamp(0.0, 3.0) / 3.0;
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let ways: Vec<Vec<(i64, Point)>> = vec![
            (0..=4).map(|k| (k, (k as f64 * 25.0, 0.0))).collect(),
            [(0, (0.0, 0.0))]
                .into_iter()
                .chain((1..=4).map(|k| (10 + k, (k as f64 * 25.0 * c, k as f64 * 25.0 * s))))
                .collect(),
            vec![(20, (-100.0, 0.0)), (0, (0.0, 0.0))],
        ];
        let mut junctions = Junctions::default();
        for (w, way) in ways.iter().enumerate() {
            let refs: Vec<i64> = way.iter().map(|m| m.0).collect();
            junctions.add(w as i64 + 1, &refs);
        }
        let under = [(100, (6.0, -30.0)), (101, (6.0, 60.0))];
        let tunnel = &tags(&[("tunnel", "yes")]);
        let mut roads = Vec::new();
        let mut apart = Vec::new();
        let mut next = NODES;
        for (w, way) in ways.iter().enumerate() {
            let refs: Vec<i64> = way.iter().map(|m| m.0).collect();
            let road = Road::new(RoadKind::Asphalt, 7.0, false, way);
            let lower = Lower::of(100, RoadKind::Asphalt, false, tunnel, 4.0, &under).unwrap();
            let nodes = refs.iter().copied().collect();
            let at = junctions.of(w as i64 + 1, &refs);
            assert_eq!(at, [0].into(), "way {}", w + 1);
            let (spans, untied) = spans(&road, w as i64 + 1, 0, &nodes, &at, 0.0, &[lower]);
            assert!(spans.is_empty(), "way {}: {spans:?}", w + 1);
            assert_eq!(untied.is_empty(), w == 2, "way {}", w + 1);
            for piece in split(road, &spans, 7.0, &mut next) {
                apart.extend(untied.iter().map(|_| roads.len()));
                roads.push(piece);
            }
        }
        // No bridge piece at all, so none ends at node 0.
        assert!(roads.iter().all(|r| !r.bridge));
        let lower = roads.len();
        roads.push(Road::new(RoadKind::Asphalt, 4.0, false, &under));
        let apart: HashSet<(usize, usize)> = apart.into_iter().map(|r| (r, lower)).collect();
        crate::roads::taper(&mut roads);
        crate::roads::profiles(&mut roads, &Default::default(), &apart, &[], lidar);
        // Neither road dips down to the one under it (tied, they'd meet it halfway), and
        // that one keeps to its cutting.
        for road in &roads[..2] {
            let lowest = road.heights.iter().fold(f64::MAX, |a, &h| a.min(h));
            assert!(lowest > 4.5, "a road over the tunnel dips to {lowest:.2} m");
        }
        let highest = roads[lower].heights.iter().fold(f64::MIN, |a, &h| a.max(h));
        assert!(
            highest < 0.05,
            "the road in the tunnel rises to {highest:.2} m"
        );
    }

    #[test]
    fn where_ways_only_run_on_is_no_junction() {
        // Way 1 a–b runs on into way 2 b–c; way 3 d–e–f ends at way 2's end c; way 4
        // passes through e.
        let mut junctions = Junctions::default();
        let ways: [(i64, &[i64]); 4] =
            [(1, &[1, 2]), (2, &[2, 3]), (3, &[3, 4, 5]), (4, &[6, 4, 7])];
        for (way, refs) in ways {
            junctions.add(way, refs);
        }
        assert!(junctions.of(1, &[1, 2]).is_empty());
        assert_eq!(junctions.of(2, &[2, 3]), [].into());
        // c: ways 2 and 3 both end there, nothing else: a continuation too.
        assert_eq!(junctions.of(3, &[3, 4, 5]), [4].into());
        assert_eq!(junctions.of(4, &[6, 4, 7]), [4].into());
        // A fifth way ending at c makes it a junction for all three.
        junctions.add(5, &[3, 8]);
        assert_eq!(junctions.of(2, &[2, 3]), [3].into());
        assert_eq!(junctions.of(5, &[3, 8]), [3].into());
    }

    #[test]
    fn a_culvert_is_no_underpass() {
        // A stream in a culvert under a road: the road over it stays a road on the ground
        // (it isn't tied to waterways anyway), with no deck.
        let tags = tags(&[("waterway", "stream"), ("tunnel", "culvert")]);
        let (kind, width, _) = crate::road_style(&tags).unwrap();
        assert!(kind == RoadKind::Water);
        let under = [(100, (100.0, -20.0)), (101, (100.0, 20.0))];
        assert!(Lower::of(100, kind, false, &tags, width, &under).is_none());
    }

    #[test]
    fn a_path_over_a_path_gets_no_deck() {
        // A footway along x, a footway in a tunnel crossing it: no deck, untied; a road
        // over the same tunnel gets one.
        let mapped: Vec<(i64, Point)> = (0..=4).map(|k| (k, (k as f64 * 50.0, 0.0))).collect();
        let mut footway = Road::new(RoadKind::Asphalt, 2.0, false, &mapped);
        footway.path = true;
        let under = [(100, (100.0, -20.0)), (101, (100.0, 20.0))];
        let tunnel = tags(&[("tunnel", "yes")]);
        let lower = || Lower::of(7, RoadKind::Asphalt, true, &tunnel, 2.0, &under).unwrap();
        let nodes: HashSet<i64> = (0..=4).collect();
        let none = HashSet::new();
        let (spans_of, apart) = spans(&footway, 1, 0, &nodes, &none, 0.0, &[lower()]);
        assert!(spans_of.is_empty());
        assert_eq!(apart, [7]);
        footway.path = false;
        let (spans_of, apart) = spans(&footway, 1, 0, &nodes, &none, 0.0, &[lower()]);
        assert_eq!(spans_of.len(), 1);
        assert!(apart.is_empty());
    }
}
