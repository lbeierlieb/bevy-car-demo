//! A race's route on the map: from a few points it passes through (the server's list),
//! along the roads between them, the shortest way (tracks and narrow lanes counted
//! longer, so a route keeps to proper roads unless its points say otherwise).
//!
//! The graph of the roads and the search are `road_graph`'s (the directions' too). A route's
//! points are put on the nearest road; the way between two of them is the search's.

use bevy::prelude::*;

use super::race::Barrier;
use crate::road_graph::{Graph, Leg, OnRoad, Stretch, Way, Weigh};
use crate::road_graph::{segment_distance, simplify};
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

/// Every road (but streams) as a graph, and what a metre of each stretch counts.
pub struct Roads {
    graph: Graph,
    costs: Costs,
}

struct Costs(Vec<f32>);

/// Either way alike (a race's roads are closed), and turning costs nothing.
impl Weigh for Costs {
    const TURNS: bool = false;

    fn metre(&self, leg: Leg) -> f32 {
        self.0[leg.stretch as usize]
    }

    fn turn(&self, _: Leg, _: Leg) -> f32 {
        0.0
    }
}

impl Roads {
    pub fn new(terrain: &Terrain) -> Self {
        let graph = Graph::new(&terrain.roads);
        let costs = (graph.stretches.iter())
            .map(|stretch| {
                let mut cost = 1.0;
                if !terrain.roads[stretch.road as usize].kind.paved() {
                    cost *= UNPAVED_COST;
                }
                if stretch.width < NARROW {
                    cost *= NARROW_COST;
                }
                cost
            })
            .collect();
        Self {
            graph,
            costs: Costs(costs),
        }
    }

    /// The point on a road nearest to `p`, and how far that is.
    fn snap(&self, p: Vec2) -> Option<(OnRoad, f32)> {
        self.graph.nearest(p, |_, _, distance| distance)
    }

    /// The cheapest way along the roads from `a` to `b`.
    fn way(&self, a: OnRoad, b: OnRoad) -> Option<Way> {
        self.graph.way(&self.costs, a, b)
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
                let stretch = &self.graph.stretches[on.stretch as usize];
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
        // (The road on from a sprint's finish is driven too: they cross it at speed.)
        if !looped
            && let (Some(&on), Some(way)) = (snapped.last(), direction(&line, line.len() - 1, -1))
        {
            for (stretch, points) in self.run_out(on, -way) {
                used.stretches.insert(stretch);
                let width = self.graph.stretches[stretch as usize].width;
                driven.extend(points.windows(2).map(|pair| (pair[0], pair[1], width)));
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

    /// The road on from a sprint's finish at `on`, crossed going `way`, for `RUN_OUT` m or as
    /// far as it goes on without a sharp turn: its stretches with their points as driven.
    fn run_out(&self, on: OnRoad, way: Vec2) -> Vec<(u32, Vec<Vec2>)> {
        let mut out: Vec<(u32, Vec<Vec2>)> = Vec::new();
        let (mut index, mut from, mut way, mut left) = (on.stretch, on.s, way, RUN_OUT);
        loop {
            let stretch = &self.graph.stretches[index as usize];
            let length = stretch.length();
            let near = |s: f32| stretch.point(s.clamp(0.0, length));
            let forward = (near(from + STEP) - near(from - STEP)).dot(way) >= 0.0;
            let end = if forward { length } else { 0.0 };
            let steps = ((end - from).abs().min(left) / STEP).ceil() as usize;
            let points: Vec<Vec2> = (0..=steps)
                .map(|i| near(from + if forward { STEP } else { -STEP } * i as f32))
                .collect();
            if let [.., a, b] = points[..] {
                way = (b - a).normalize_or(way);
            }
            left -= (end - from).abs();
            out.push((index, points));
            if left <= 0.0 {
                return out;
            }
            // On along the stretch there that goes on straightest.
            let node = stretch.ends[usize::from(forward)];
            let next = (self.graph.nodes[node as usize].iter())
                .filter(|&&next| !out.iter().any(|&(used, _)| used == next))
                .map(|&next| {
                    let stretch = &self.graph.stretches[next as usize];
                    let length = stretch.length();
                    let (from, ahead) = if stretch.ends[0] == node {
                        (0.0, RUN_OUT_LOOK.min(length))
                    } else {
                        (length, (length - RUN_OUT_LOOK).max(0.0))
                    };
                    let on = (stretch.point(ahead) - stretch.point(from)).normalize_or_zero();
                    (next, from, on.dot(way))
                })
                .max_by(|a, b| a.2.total_cmp(&b.2));
            match next {
                Some((next, start, straight)) if straight > RUN_OUT_TURN => {
                    (index, from) = (next, start);
                }
                _ => return out,
            }
        }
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
            for &index in &self.graph.nodes[node as usize] {
                if used.stretches.contains(&index) {
                    continue;
                }
                let stretch = &self.graph.stretches[index as usize];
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
        let index = *self.graph.nodes[node as usize].first()?;
        let stretch = &self.graph.stretches[index as usize];
        Some(if stretch.ends[0] == node {
            stretch.points[0]
        } else {
            *stretch.points.last().unwrap()
        })
    }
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

/// Past a sprint's finish the road stays open this far (m), on along the stretch at each
/// junction that goes on straightest (over its first `RUN_OUT_LOOK` m), if it turns by no
/// more than this (the cosine).
const RUN_OUT: f32 = 200.0;
const RUN_OUT_LOOK: f32 = 5.0;
const RUN_OUT_TURN: f32 = 0.7;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::RoadClass;

    /// Between two roads that don't meet there's no route, rather than a line across country.
    #[test]
    fn points_no_road_joins_are_refused() {
        let road = |terrain: Terrain, y: f32| {
            let points = (0..=20).map(|i| Vec2::new(i as f32 * 10.0, y)).collect();
            terrain.with_road(points, 6.0, RoadClass::Tertiary, (2, 0))
        };
        let roads = Roads::new(&road(road(Terrain::flat(), 0.0), 200.0));
        let route = |a: Vec2, b: Vec2| roads.route(&[a, b], false, &[]);
        let apart = route(Vec2::new(20.0, 0.0), Vec2::new(150.0, 200.0));
        assert!(apart.is_err_and(|why| why.contains("no way along the roads")));
        assert!(route(Vec2::new(20.0, 0.0), Vec2::new(150.0, 0.0)).is_ok());
    }
}
