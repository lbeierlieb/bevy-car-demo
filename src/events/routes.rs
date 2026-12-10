//! A race's route on the map: from a few points it passes through (the server's list),
//! along the roads between them, the shortest way (tracks and narrow lanes counted
//! longer, so a route keeps to proper roads unless its points say otherwise).
//!
//! The roads are a graph like the traffic's network, but of every road (narrow ones and
//! tracks too, not streams): stretches between the points where roads meet. A route's
//! points are put on the nearest road; between two of them, Dijkstra from the first one's
//! stretch to the second one's.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use bevy::prelude::*;

use super::race::Barrier;
use crate::terrain::Terrain;

/// A route's point must be this near a road (m).
const SNAP: f32 = 30.0;
/// What a metre counts for finding the way: on unpaved roads, on narrow ones (under
/// `NARROW` m).
const UNPAVED_COST: f32 = 3.0;
const NARROW: f32 = 3.5;
const NARROW_COST: f32 = 1.5;
/// A route turning back on itself at one of its points (its way in and out, over this
/// length, the way out against the way in by more than `TURN_BACK` in cosine) is refused:
/// a point past a junction, or on a spur.
const TURN_LOOK: f32 = 15.0;
const TURN_BACK: f32 = -0.7;
/// A point the way to it reaches from the junction its way on leaves from, further than
/// this from that junction (m), is refused too: the route would run out to it and back
/// over the same metres, however few (nearer, it's at the junction: the RING's turn at
/// (-250, 2962) snaps a couple of metres into the road it doesn't take).
const SPUR: f32 = 3.0;
/// The line sent is simplified to within this of the roads' centrelines (m).
const SIMPLIFY: f32 = 0.3;

/// A route along the roads: its line, the road's width at each point, and each of the
/// points it was asked to pass through: its index in the line.
pub struct RouteLine {
    pub line: Vec<Vec2>,
    pub widths: Vec<f32>,
    pub marks: Vec<u16>,
    pub barriers: Vec<Barrier>,
}

/// A stretch of road between two junctions.
struct Stretch {
    ends: [u32; 2],
    points: Vec<Vec2>,
    /// Distance along it to each point (m).
    along: Vec<f32>,
    width: f32,
    /// A metre of it counts this much.
    cost: f32,
}

impl Stretch {
    fn length(&self) -> f32 {
        *self.along.last().unwrap()
    }

    /// The point `s` metres along it.
    fn point(&self, s: f32) -> Vec2 {
        let i = (self.along.partition_point(|&a| a <= s)).clamp(1, self.points.len() - 1) - 1;
        let span = (self.along[i + 1] - self.along[i]).max(1e-6);
        let t = ((s - self.along[i]) / span).clamp(0.0, 1.0);
        self.points[i].lerp(self.points[i + 1], t)
    }

    /// Its points from `from` to `to` metres along it (either way round), both ends
    /// included.
    fn piece(&self, from: f32, to: f32) -> Vec<Vec2> {
        let point = |s: f32| self.point(s);
        let (lo, hi) = (from.min(to), from.max(to));
        let mut points = vec![point(lo)];
        for (&p, &a) in self.points.iter().zip(&self.along) {
            if a > lo && a < hi {
                points.push(p);
            }
        }
        points.push(point(hi));
        if from > to {
            points.reverse();
        }
        points
    }
}

/// Every road (but streams) as a graph.
pub struct Roads {
    stretches: Vec<Stretch>,
    /// The stretches at each node.
    nodes: Vec<Vec<u32>>,
}

/// A point on a stretch: which, and how far along it (m).
#[derive(Clone, Copy, Debug)]
struct OnRoad {
    stretch: u32,
    s: f32,
}

#[derive(PartialEq)]
struct Queued(f32, u32);

impl Eq for Queued {}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0)
    }
}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Roads {
    pub fn new(terrain: &Terrain) -> Self {
        let roads: Vec<(&crate::terrain::Road, Vec<Vec2>)> = (terrain.roads.iter())
            .filter(|road| road.for_cars())
            .map(|road| {
                let mut points = road.points.clone();
                points.dedup();
                (road, points)
            })
            .filter(|(_, points)| points.len() >= 2)
            .collect();
        // Points on more than one road, or used twice, and every road's ends are nodes.
        let key = |p: Vec2| ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32);
        let mut uses: HashMap<(i32, i32), u32> = HashMap::new();
        for (_, points) in &roads {
            for (i, &p) in points.iter().enumerate() {
                let end = i == 0 || i == points.len() - 1;
                *uses.entry(key(p)).or_default() += if end { 2 } else { 1 };
            }
        }
        let mut graph = Roads {
            stretches: Vec::new(),
            nodes: Vec::new(),
        };
        let mut node_of: HashMap<(i32, i32), u32> = HashMap::new();
        let mut node = |graph: &mut Roads, p: Vec2| {
            *node_of.entry(key(p)).or_insert_with(|| {
                graph.nodes.push(Vec::new());
                graph.nodes.len() as u32 - 1
            })
        };
        for (road, points) in &roads {
            let mut cost = 1.0;
            if !road.kind.paved() {
                cost *= UNPAVED_COST;
            }
            if road.width < NARROW {
                cost *= NARROW_COST;
            }
            let mut start = 0;
            for i in 1..points.len() {
                if uses[&key(points[i])] < 2 {
                    continue;
                }
                let stretch = points[start..=i].to_vec();
                start = i;
                let mut along = vec![0.0];
                for pair in stretch.windows(2) {
                    along.push(along.last().unwrap() + pair[0].distance(pair[1]));
                }
                if *along.last().unwrap() < 0.1 {
                    continue;
                }
                let ends = [
                    node(&mut graph, stretch[0]),
                    node(&mut graph, stretch[stretch.len() - 1]),
                ];
                let index = graph.stretches.len() as u32;
                graph.nodes[ends[0] as usize].push(index);
                if ends[1] != ends[0] {
                    graph.nodes[ends[1] as usize].push(index);
                }
                graph.stretches.push(Stretch {
                    ends,
                    points: stretch,
                    along,
                    width: road.width,
                    cost,
                });
            }
        }
        graph
    }

    /// The point on a road nearest to `p`, and how far that is.
    fn snap(&self, p: Vec2) -> Option<(OnRoad, f32)> {
        let mut best: Option<(OnRoad, f32)> = None;
        for (index, stretch) in self.stretches.iter().enumerate() {
            for (i, pair) in stretch.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let t = along_segment(p, a, b);
                let distance = a.lerp(b, t).distance(p);
                if best.is_none_or(|(_, d)| distance < d) {
                    let s = stretch.along[i] + t * (stretch.along[i + 1] - stretch.along[i]);
                    best = Some((
                        OnRoad {
                            stretch: index as u32,
                            s,
                        },
                        distance,
                    ));
                }
            }
        }
        best
    }

    /// The cheapest way along the roads from `a` to `b`.
    fn way(&self, a: OnRoad, b: OnRoad) -> Option<Way> {
        let sa = &self.stretches[a.stretch as usize];
        let sb = &self.stretches[b.stretch as usize];
        // Straight along the one stretch both are on.
        let direct = (a.stretch == b.stretch).then(|| (a.s - b.s).abs() * sa.cost);
        // Through the nodes: from either end of a's stretch to either end of b's.
        let mut cost = vec![f32::INFINITY; self.nodes.len()];
        let mut came: Vec<Option<(u32, u32)>> = vec![None; self.nodes.len()];
        let mut queue = BinaryHeap::new();
        for (end, to_end) in [(0, a.s), (1, sa.length() - a.s)] {
            let node = sa.ends[end];
            let c = to_end * sa.cost;
            if c < cost[node as usize] {
                cost[node as usize] = c;
                queue.push(Queued(c, node));
            }
        }
        let goal = |node: u32| {
            (0..2)
                .filter(|&end| sb.ends[end] == node)
                .map(|end| {
                    let s = if end == 0 { b.s } else { sb.length() - b.s };
                    s * sb.cost
                })
                .fold(f32::INFINITY, f32::min)
        };
        let mut best: Option<(f32, u32)> = None;
        while let Some(Queued(c, node)) = queue.pop() {
            if c > cost[node as usize] || best.is_some_and(|(b, _)| c >= b) {
                continue;
            }
            let total = c + goal(node);
            if best.is_none_or(|(b, _)| total < b) {
                best = Some((total, node));
            }
            for &index in &self.nodes[node as usize] {
                let stretch = &self.stretches[index as usize];
                let other = if stretch.ends[0] == node {
                    stretch.ends[1]
                } else {
                    stretch.ends[0]
                };
                let next = c + stretch.length() * stretch.cost;
                if next < cost[other as usize] {
                    cost[other as usize] = next;
                    came[other as usize] = Some((node, index));
                    queue.push(Queued(next, other));
                }
            }
        }
        let width_of = |stretch: &Stretch, n: usize| vec![stretch.width; n];
        if let Some(direct) = direct
            && best.is_none_or(|(b, _)| direct <= b)
        {
            let points = sa.piece(a.s, b.s);
            let widths = width_of(sa, points.len());
            return Some(Way {
                points,
                widths,
                stretches: vec![a.stretch],
                nodes: Vec::new(),
            });
        }
        let (_, last) = best?;
        // Back from the last node to the first, then forwards.
        let mut chain = Vec::new();
        let mut node = last;
        while let Some((before, index)) = came[node as usize] {
            chain.push((before, index, node));
            node = before;
        }
        chain.reverse();
        let first = node;
        let mut stretches = vec![a.stretch, b.stretch];
        let mut nodes = vec![first];
        for &(_, index, to) in &chain {
            stretches.push(index);
            nodes.push(to);
        }
        let mut points = Vec::new();
        let mut widths = Vec::new();
        let mut add = |piece: Vec<Vec2>, width: f32| {
            for p in piece {
                if points.last() != Some(&p) {
                    points.push(p);
                    widths.push(width);
                }
            }
        };
        // a to the first node.
        let to = if sa.ends[0] == first {
            0.0
        } else {
            sa.length()
        };
        add(sa.piece(a.s, to), sa.width);
        for (from, index, _) in chain {
            let stretch = &self.stretches[index as usize];
            let (s0, s1) = if stretch.ends[0] == from {
                (0.0, stretch.length())
            } else {
                (stretch.length(), 0.0)
            };
            add(stretch.piece(s0, s1), stretch.width);
        }
        // The last node to b.
        let from = if sb.ends[0] == last { 0.0 } else { sb.length() };
        add(sb.piece(from, b.s), sb.width);
        Some(Way {
            points,
            widths,
            stretches,
            nodes,
        })
    }

    /// The route through `via` along the roads (back to the first point if `looped`): its
    /// line (a loop's last point is its first), the road's width at each point, where
    /// each of `via` is in the line (a loop's first again at the end), and the barriers
    /// across the roads it doesn't take at the junctions it passes, on its way from the
    /// `grid` spots to its first point too.
    pub fn route(&self, via: &[Vec2], looped: bool, grid: &[Vec2]) -> Result<RouteLine, String> {
        if via.len() < 2 {
            return Err("needs at least two points".into());
        }
        let snapped: Vec<OnRoad> = (via.iter().enumerate())
            .map(|(i, &p)| match self.snap(p) {
                Some((on, distance)) if distance <= SNAP => Ok(on),
                Some((_, distance)) => Err(format!(
                    "checkpoint {} ({:.0} {:.0}) is {distance:.0} m from the nearest road",
                    i + 1,
                    p.x,
                    p.y
                )),
                None => Err("there are no roads".into()),
            })
            .collect::<Result<_, _>>()?;
        let mut legs: Vec<(usize, usize)> = (0..via.len() - 1).map(|i| (i, i + 1)).collect();
        if looped {
            legs.push((via.len() - 1, 0));
        }
        let mut line: Vec<Vec2> = Vec::new();
        let mut widths = Vec::new();
        // Where each point is in the line.
        let mut at_point = vec![0];
        let mut used = Used::default();
        // Each leg's first and last node (none if it keeps to one stretch).
        let mut ends: Vec<Option<(u32, u32)>> = Vec::new();
        for (i, j) in legs {
            let way = self.way(snapped[i], snapped[j]).ok_or_else(|| {
                format!(
                    "no way along the roads from checkpoint {} to {}",
                    i + 1,
                    j + 1
                )
            })?;
            used.add(&way);
            ends.push((way.nodes.first().copied()).zip(way.nodes.last().copied()));
            for (p, w) in way.points.into_iter().zip(way.widths) {
                if line.last() != Some(&p) {
                    line.push(p);
                    widths.push(w);
                }
            }
            at_point.push(line.len() - 1);
        }
        // No turning back at a point.
        let turns: Vec<usize> = if looped {
            (0..via.len()).collect()
        } else {
            (1..via.len() - 1).collect()
        };
        for k in turns {
            let turns_back = || {
                format!(
                    "the route turns back at checkpoint {} ({:.0} {:.0}): move it, or add one to say \
                     which way",
                    k + 1,
                    via[k].x,
                    via[k].y
                )
            };
            // A spur: in to it from the junction the way on leaves from.
            let into = if k == 0 { ends.len() - 1 } else { k - 1 };
            if let (Some((_, reached)), Some((left, _))) = (ends[into], ends[k])
                && reached == left
            {
                let on = snapped[k];
                let stretch = &self.stretches[on.stretch as usize];
                let out = if stretch.ends[0] == left {
                    on.s
                } else {
                    stretch.length() - on.s
                };
                if out > SPUR {
                    return Err(turns_back());
                }
            }
            let i = at_point[k];
            let (before, after) = if looped && k == 0 {
                (line.len() - 1, 0)
            } else {
                (i, i)
            };
            // The way in, and the way out.
            let came = direction(&line, before, -1).map(|back| -back);
            let ahead = direction(&line, after, 1);
            if let (Some(came), Some(ahead)) = (came, ahead)
                && came.dot(ahead) < TURN_BACK
            {
                return Err(turns_back());
            }
        }
        // The ways from the grid to the first point (one per stretch the grid stands on).
        // Where the route changes roads, a segment is as wide as the wider.
        let segments = |points: &[Vec2], widths: &[f32]| -> Vec<(Vec2, Vec2, f32)> {
            (points.windows(2).zip(widths.windows(2)))
                .map(|(pair, w)| (pair[0], pair[1], w[0].max(w[1])))
                .collect()
        };
        let mut driven = segments(&line, &widths);
        let mut from: Vec<OnRoad> = Vec::new();
        for &spot in grid {
            if let Some((on, distance)) = self.snap(spot)
                && distance <= SNAP
                && !from.iter().any(|f| f.stretch == on.stretch)
            {
                from.push(on);
            }
        }
        for on in from {
            if let Some(way) = self.way(on, snapped[0]) {
                used.add(&way);
                driven.extend(segments(&way.points, &way.widths));
            }
        }
        let barriers = self.barriers(&used, &driven);
        let keep = simplify(&line, SIMPLIFY, &at_point);
        if keep.len() > usize::from(u16::MAX) {
            return Err("too long".into());
        }
        let marks = (at_point.iter())
            .map(|&i| keep.partition_point(|&k| k < i) as u16)
            .collect();
        let line: Vec<Vec2> = keep.iter().map(|&i| line[i]).collect();
        let widths = keep.iter().map(|&i| widths[i]).collect();
        Ok(RouteLine {
            line,
            widths,
            marks,
            barriers,
        })
    }

    /// A barrier across each stretch the route doesn't use at each junction it passes
    /// (`used`), where it's clear of the roads it drives (`driven`: segments with the
    /// road's width).
    fn barriers(&self, used: &Used, driven: &[(Vec2, Vec2, f32)]) -> Vec<Barrier> {
        let mut nodes = used.nodes.clone();
        nodes.sort_unstable();
        nodes.dedup();
        let mut barriers: Vec<Barrier> = Vec::new();
        for node in nodes {
            let Some(at) = self.node_point(node) else {
                continue;
            };
            let near: Vec<(Vec2, Vec2, f32)> = (driven.iter())
                .filter(|&&(a, b, _)| segment_distance(at, a, b) < NEAR)
                .copied()
                .collect();
            for &index in &self.nodes[node as usize] {
                if used.stretches.contains(&index) {
                    continue;
                }
                let stretch = &self.stretches[index as usize];
                // From the end at this node (either, if both are).
                let outwards = stretch.ends[0] == node;
                if let Some(barrier) = place(stretch, outwards, &near)
                    && !(barriers.iter()).any(|b| b.at.distance(barrier.at) < SAME)
                {
                    barriers.push(barrier);
                }
            }
        }
        barriers
    }

    /// Where a node is.
    fn node_point(&self, node: u32) -> Option<Vec2> {
        let index = *self.nodes[node as usize].first()?;
        let stretch = &self.stretches[index as usize];
        Some(if stretch.ends[0] == node {
            stretch.points[0]
        } else {
            *stretch.points.last().unwrap()
        })
    }
}

/// The cheapest way between two points on the roads: its points, the road's width at
/// each, the stretches it uses and the nodes it passes.
struct Way {
    points: Vec<Vec2>,
    widths: Vec<f32>,
    stretches: Vec<u32>,
    nodes: Vec<u32>,
}

/// The stretches a route uses and the nodes it passes.
#[derive(Default)]
struct Used {
    stretches: std::collections::HashSet<u32>,
    nodes: Vec<u32>,
}

impl Used {
    fn add(&mut self, way: &Way) {
        self.stretches.extend(&way.stretches);
        self.nodes.extend(&way.nodes);
    }
}

/// Driven roads this near a junction are what its barriers keep clear of (m).
const NEAR: f32 = 100.0;
/// A barrier's ends and middle are at least this far from the edge of a driven road (m).
const CLEAR: f32 = 1.5;
/// A barrier reaches this far past the road's edge on either side (m).
pub const PAST_EDGE: f32 = 0.5;
/// Barriers aren't put further than this into a road (m): one running alongside the
/// route for longer is as good as part of its road.
const FURTHEST: f32 = 40.0;
/// Steps a barrier's place is looked for in (m).
const STEP: f32 = 0.5;
/// Two barriers nearer than this are one (m).
const SAME: f32 = 3.0;

/// The barrier across `stretch`, from its first end (`outwards`) or its last: the first
/// place along it where it's clear of the `near` driven roads, if any within `FURTHEST`
/// and the stretch.
fn place(stretch: &Stretch, outwards: bool, near: &[(Vec2, Vec2, f32)]) -> Option<Barrier> {
    let length = stretch.length();
    let half = stretch.width / 2.0 + PAST_EDGE;
    let reach = length.min(FURTHEST);
    let mut s = 0.0;
    while s <= reach {
        let along = if outwards { s } else { length - s };
        let ahead = if outwards {
            (along + STEP).min(length)
        } else {
            (along - STEP).max(0.0)
        };
        let at = stretch.point(along);
        let out = (stretch.point(ahead) - stretch.point(along)).normalize_or_zero();
        if out != Vec2::ZERO {
            let side = out.perp() * half;
            let clear = [at, at + side, at - side].iter().all(|&p| {
                (near.iter()).all(|&(a, b, w)| segment_distance(p, a, b) >= w / 2.0 + CLEAR)
            });
            if clear {
                return Some(Barrier {
                    at,
                    out,
                    width: 2.0 * half,
                });
            }
        }
        s += STEP;
    }
    None
}

/// Where on the segment `a`–`b` its point nearest `p` is: 0 at `a` to 1 at `b`.
pub(crate) fn along_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0)
}

/// The point of the segment `a`–`b` nearest `p`.
pub(crate) fn nearest_on_segment(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    a.lerp(b, along_segment(p, a, b))
}

/// How far `p` is from the segment `a`–`b`.
pub(crate) fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    nearest_on_segment(p, a, b).distance(p)
}

/// The way the line goes from point `i`, forwards (`step` 1) or where it came from (−1),
/// over `TURN_LOOK`.
fn direction(line: &[Vec2], i: usize, step: isize) -> Option<Vec2> {
    let from = line[i];
    let mut j = i as isize;
    loop {
        j += step;
        let p = *line.get(usize::try_from(j).ok()?)?;
        if p.distance(from) >= TURN_LOOK {
            return Some((p - from).normalize());
        }
    }
}

/// The points of `line` to keep for it to stay within `tolerance` (Douglas–Peucker),
/// `kept` among them.
pub(crate) fn simplify(line: &[Vec2], tolerance: f32, kept: &[usize]) -> Vec<usize> {
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    for &i in kept {
        keep[i] = true;
    }
    let fixed: Vec<usize> = (0..line.len()).filter(|&i| keep[i]).collect();
    let mut stack: Vec<(usize, usize)> = fixed.windows(2).map(|w| (w[0], w[1])).collect();
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (line[a], line[b]);
        let far = (a + 1..b)
            .map(|i| (i, segment_distance(line[i], pa, pb)))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, distance)) = far
            && distance > tolerance
        {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    (0..line.len()).filter(|&i| keep[i]).collect()
}
