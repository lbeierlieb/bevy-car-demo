//! Who gives way at the network's junctions (a pure function of the map, as `Network` is:
//! players build it too).
//!
//! A junction is a node where three or more edges meet, and nodes like it joined by edges
//! no longer than `CLUSTER` are one junction (Gerach has many split junctions, a road's
//! two carriageways or a crossing drawn as two nodes a few metres apart): a driver decides
//! once, before it, for its whole way through (`Turn`), so nobody waits inside one. A
//! roundabout's ring isn't clustered: each node where a road meets it is a junction of
//! its own.
//!
//! Each leg into a junction (`Entrance`) has a `Rule`, as German rules have it: at a
//! roundabout's ring the ring's legs have priority and every other gives way (whatever the
//! classes and lines); else the map's stop and give-way lines (`Terrain::junction_lines`, on the leg near its end) first, the
//! other legs then having priority; otherwise the higher `RoadClass` has priority; among
//! legs of the best class from `Unclassified` down, right before left; above that, the
//! roads going on straight through have priority over those ending there (slip roads
//! always give way, but a motorway's ramps merge: no rule on motorways). Between turns of
//! the same rank, the one coming from the other's right goes first, and a driver turning
//! left gives way to one coming the other way going straight on or right (`Conflict::
//! yields`).
//!
//! Each pair of turns through a junction from different legs whose ways cross or merge
//! (go on into the same leg), or, one of them turning, pass nearer than `NEAR_PASS` inside
//! it (the path's rounded corners bring cars that near together), is a `Conflict`, with
//! where along each (from the end of its leg in, along the lanes, without the rounded
//! corners). Who waits and who goes is `traffic/yielding.rs`' `give_way`.

use std::collections::VecDeque;

use bevy::prelude::*;

use super::lights::Lights;
use super::network::{Lane, LaneChoice, Leg, Network};
use crate::terrain::{RoadClass, Terrain};

/// Junction nodes joined by an edge no longer than this are one junction (m).
const CLUSTER: f32 = 12.0;
/// A stop or give-way line on a leg into a junction this near its end counts (m, along
/// the road).
const LINE_REACH: f32 = 30.0;
/// A turn sharper than this is a turn to the left or right, two ways nearer than this to
/// opposite are oncoming (rad).
const TURNING: f32 = 30.0 * std::f32::consts::PI / 180.0;
/// A road going on within this of straight across a junction goes through it (rad).
const THROUGH: f32 = 35.0 * std::f32::consts::PI / 180.0;
/// A turn's way is judged over this much of the legs either side of the junction (m).
const REACH: f32 = 15.0;
/// Drivers wait this far before the road they cross, past its edge (m), and at least
/// this far before the end of their lane, and this far before where their way first
/// meets another's.
const CLEAR: f32 = 1.0;
const LEAST_WAIT: f32 = 3.0;
const WAIT_SHORT: f32 = 3.0;
/// Ways from different legs, one turning, that pass nearer than this inside a junction
/// (centre to centre) meet there (m): two cars that wide, their corners rounded.
const NEAR_PASS: f32 = 1.9;
/// No wait farther back than this before the end of the leg's lane (m).
const MOST_WAIT: f32 = 15.0;
/// A car waiting at a line: half its width (m); how far its front corners keep from the
/// middle of another leg's lane in (m: that one's half width and a little); the step it
/// waits farther back by until they do (m).
const WAITING: f32 = 0.95;
const BESIDE: f32 = 1.5;
const WAIT_STEP: f32 = 0.5;

/// What a leg into a junction has to do there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Goes before the legs that give way or stop.
    Priority,
    /// Gives way to those with priority (a give-way line, or the lower class).
    GiveWay,
    /// Stands still at the line first, then gives way.
    Stop,
    /// Right before left among the legs that have this.
    RightBeforeLeft,
}

impl Rule {
    /// Legs of a higher rank go first; among the same rank, right before left and turning
    /// left after oncoming traffic.
    fn rank(self) -> u8 {
        match self {
            Rule::Priority | Rule::RightBeforeLeft => 1,
            Rule::GiveWay | Rule::Stop => 0,
        }
    }
}

/// The junctions of the network, and which junction each node is in.
#[derive(Default)]
pub struct Junctions {
    pub list: Vec<Junction>,
    of: Vec<Option<u32>>,
}

/// A junction: its nodes, the legs into it, the ways through it and where they meet.
pub struct Junction {
    pub nodes: Vec<u32>,
    pub entrances: Vec<Entrance>,
    pub turns: Vec<Turn>,
    pub conflicts: Vec<Conflict>,
    /// Its traffic lights, if it's signalled (`lights.rs`).
    pub lights: Option<Lights>,
}

/// A leg into a junction.
#[derive(Clone, Copy, Debug)]
pub struct Entrance {
    pub leg: Leg,
    pub rule: Rule,
    /// How far before the end of its lane drivers who give way wait (m).
    pub wait: f32,
    /// The way it comes in (unit).
    pub heading: Vec2,
    pub class: RoadClass,
}

/// A way through a junction: from an entrance, through the legs inside it, out of it.
#[derive(Clone, Debug)]
pub struct Turn {
    pub entrance: usize,
    /// The legs after the entrance's: those inside the junction, the last leaving it.
    pub legs: Vec<Leg>,
    /// Turning left (-1), right (1) or going straight on (0).
    pub side: i8,
    /// From the end of the entrance's lane to the start of the last leg's (m).
    pub length: f32,
}

/// Two turns from different legs whose ways cross or merge.
#[derive(Clone, Copy, Debug)]
pub struct Conflict {
    pub turns: [usize; 2],
    /// Where along each, from the end of its entrance's lane (m).
    pub at: [f32; 2],
    /// Where that is.
    pub point: Vec2,
    /// They go on into the same leg (rather than cross).
    pub merge: bool,
    /// Which of the two gives way to the other (0, 1), if either.
    pub yields: Option<usize>,
}

impl Junctions {
    pub fn new(network: &Network, terrain: &Terrain) -> Self {
        let nodes = &network.nodes;
        let degree = |n: u32| nodes[n as usize].edges.len();
        // Junction nodes joined by short edges, as one.
        let mut parent: Vec<u32> = (0..nodes.len() as u32).collect();
        fn root(parent: &mut [u32], mut n: u32) -> u32 {
            while parent[n as usize] != n {
                parent[n as usize] = parent[parent[n as usize] as usize];
                n = parent[n as usize];
            }
            n
        }
        let short = |e: &super::network::Edge| {
            e.length <= CLUSTER
                && !e.roundabout
                && e.ends[0] != e.ends[1]
                && e.ends.iter().all(|&n| degree(n) >= 3)
        };
        for edge in network.edges.iter().filter(|e| short(e)) {
            let (a, b) = (
                root(&mut parent, edge.ends[0]),
                root(&mut parent, edge.ends[1]),
            );
            parent[a as usize] = b;
        }
        let mut of = vec![None; nodes.len()];
        let mut groups: Vec<Vec<u32>> = Vec::new();
        let mut index: std::collections::HashMap<u32, u32> = Default::default();
        for n in (0..nodes.len() as u32).filter(|&n| degree(n) >= 3) {
            let r = root(&mut parent, n);
            let j = *index.entry(r).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() as u32 - 1
            });
            groups[j as usize].push(n);
            of[n as usize] = Some(j);
        }
        let list = (groups.into_iter().enumerate())
            .map(|(j, group)| Junction::new(network, terrain, &of, j as u32, group))
            .collect();
        Self { list, of }
    }

    /// The junction a node is in.
    pub fn of(&self, node: u32) -> Option<u32> {
        self.of.get(node as usize).copied().flatten()
    }

    /// Whether a leg is inside a junction (a short edge between two of its nodes).
    pub fn inside(&self, network: &Network, leg: Leg) -> bool {
        let edge = &network.edges[leg.edge as usize];
        let j = self.of(edge.ends[0]);
        j.is_some() && j == self.of(edge.ends[1]) && edge.length <= CLUSTER
    }

    /// Where `route` goes through a junction from its leg `i` into the next: which
    /// junction, and which of its turns (if `route[i]` leads into one and the route is
    /// planned through it).
    pub fn crossing(
        &self,
        network: &Network,
        route: &VecDeque<Leg>,
        i: usize,
    ) -> Option<(u32, usize)> {
        let leg = *route.get(i)?;
        if self.inside(network, leg) {
            return None;
        }
        let j = self.of(network.end(leg))?;
        let junction = &self.list[j as usize];
        let entrance = junction.entrances.iter().position(|e| e.leg == leg)?;
        let rest = route.len() - i - 1;
        let turn = (junction.turns.iter()).position(|t| {
            t.entrance == entrance
                && rest >= t.legs.len()
                && route.iter().skip(i + 1).zip(&t.legs).all(|(a, b)| a == b)
        })?;
        Some((j, turn))
    }
}

/// The points of a turn's way: the last `REACH` of its entrance's lane, the lanes inside,
/// the first `REACH` of the last leg's; with each point's distance from the end of the
/// entrance's lane.
fn way(network: &Network, entrance: Leg, legs: &[Leg]) -> (Vec<Vec2>, Vec<f32>) {
    let (mut points, mut at) = (Vec::new(), Vec::new());
    let lane = network.lane(entrance);
    let length = lane.length();
    let from = (length - REACH).max(0.0);
    points.push(lane.point(from));
    at.push(from - length);
    for (&p, &a) in lane.points.iter().zip(&lane.at).filter(|(_, a)| **a > from) {
        points.push(p);
        at.push(a - length);
    }
    let mut base = 0.0;
    for (k, &leg) in legs.iter().enumerate() {
        let lane = network.lane(leg);
        let last = k + 1 == legs.len();
        let to = if last {
            REACH.min(lane.length())
        } else {
            lane.length()
        };
        let start = *points.last().unwrap();
        base += start.distance(lane.points[0]);
        for (&p, &a) in lane
            .points
            .iter()
            .zip(&lane.at)
            .take_while(|(_, a)| **a < to)
        {
            points.push(p);
            at.push(base + a);
        }
        points.push(lane.point(to));
        at.push(base + to);
        base += to;
    }
    (points, at)
}

/// The first point where two ways cross: how far along each, and where.
fn crossing(a: &(Vec<Vec2>, Vec<f32>), b: &(Vec<Vec2>, Vec<f32>)) -> Option<([f32; 2], Vec2)> {
    let mut best: Option<([f32; 2], Vec2)> = None;
    for i in 0..a.0.len().saturating_sub(1) {
        let (p, r) = (a.0[i], a.0[i + 1] - a.0[i]);
        for k in 0..b.0.len().saturating_sub(1) {
            let (q, s) = (b.0[k], b.0[k + 1] - b.0[k]);
            let cross = r.perp_dot(s);
            if cross.abs() < 1e-6 {
                continue;
            }
            let t = (q - p).perp_dot(s) / cross;
            let u = (q - p).perp_dot(r) / cross;
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                let along = [
                    a.1[i] + t * (a.1[i + 1] - a.1[i]),
                    b.1[k] + u * (b.1[k + 1] - b.1[k]),
                ];
                if best.is_none_or(|best| along[0] < best.0[0]) {
                    best = Some((along, p + r * t));
                }
            }
        }
    }
    best
}

/// Where two ways come nearest inside a junction (past where their legs in end, before
/// `REACH` into the legs out): how near, how far along each, and where (on `a`).
fn nearest(a: &(Vec<Vec2>, Vec<f32>), b: &(Vec<Vec2>, Vec<f32>)) -> Option<(f32, [f32; 2], Vec2)> {
    let mut best: Option<(f32, [f32; 2], Vec2)> = None;
    let inside =
        |way: &(Vec<Vec2>, Vec<f32>), i: usize| way.1[i] >= -1.0 && way.1[i] <= REACH / 2.0;
    for i in (0..a.0.len()).filter(|&i| inside(a, i)) {
        let p = a.0[i];
        for k in 0..b.0.len().saturating_sub(1) {
            if !inside(b, k) && !inside(b, k + 1) {
                continue;
            }
            let (q, s) = (b.0[k], b.0[k + 1] - b.0[k]);
            let t = ((p - q).dot(s) / s.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(q + s * t);
            if best.is_none_or(|best| d < best.0) {
                let along = b.1[k] + t * (b.1[k + 1] - b.1[k]);
                best = Some((d, [a.1[i], along], p));
            }
        }
    }
    best
}

/// The way a lane goes over `REACH` from its start, or into its end.
fn heading(network: &Network, leg: Leg, into: bool) -> Vec2 {
    let lane = network.lane(leg);
    let length = lane.length();
    let (a, b) = if into {
        (lane.point((length - REACH).max(0.0)), lane.point(length))
    } else {
        (lane.point(0.0), lane.point(REACH.min(length)))
    };
    (b - a).normalize_or(lane.direction(if into { length } else { 0.0 }))
}

impl Junction {
    fn new(
        network: &Network,
        terrain: &Terrain,
        of: &[Option<u32>],
        j: u32,
        nodes: Vec<u32>,
    ) -> Self {
        let edges = &network.edges;
        let ours = |n: u32| of[n as usize] == Some(j);
        let inside = |e: u32| {
            let edge = &edges[e as usize];
            edge.length <= CLUSTER && ours(edge.ends[0]) && ours(edge.ends[1])
        };
        let class = |leg: Leg| terrain.roads[edges[leg.edge as usize].road as usize].class;
        // The legs into it, the way they're driven.
        let mut entrances: Vec<Entrance> = Vec::new();
        for &n in &nodes {
            for &e in &network.nodes[n as usize].edges {
                if inside(e) {
                    continue;
                }
                for forward in [true, false] {
                    let leg = Leg { edge: e, forward };
                    if network.end(leg) == n && network.legal(leg) {
                        entrances.push(Entrance {
                            leg,
                            rule: Rule::Priority,
                            wait: LEAST_WAIT,
                            heading: heading(network, leg, true),
                            class: class(leg),
                        });
                    }
                }
            }
        }
        // The ways through from each, through the legs inside to one leaving.
        let mut turns = Vec::new();
        for (k, entrance) in entrances.iter().enumerate() {
            let mut stack: Vec<Vec<Leg>> = network.next(entrance.leg).map(|l| vec![l]).collect();
            while let Some(legs) = stack.pop() {
                let last = *legs.last().unwrap();
                if !inside(last.edge) {
                    let out = heading(network, last, false);
                    let angle = entrance.heading.angle_to(out);
                    let (points, at) = way(network, entrance.leg, &legs[..legs.len() - 1]);
                    let start = network.lane(last).points[0];
                    let length = at.last().unwrap() + points.last().unwrap().distance(start);
                    turns.push(Turn {
                        entrance: k,
                        legs,
                        // In the xz plane seen from above a positive angle turns right.
                        side: if angle.abs() < TURNING {
                            0
                        } else {
                            angle.signum() as i8
                        },
                        length,
                    });
                    continue;
                }
                if legs.len() >= 4 {
                    continue;
                }
                for next in network.next(last) {
                    if !legs.iter().any(|l| l.edge == next.edge) {
                        let mut more = legs.clone();
                        more.push(next);
                        stack.push(more);
                    }
                }
            }
        }
        rules(network, terrain, &mut entrances, &turns);
        // Where the ways meet.
        let ways: Vec<_> = (turns.iter())
            .map(|t| way(network, entrances[t.entrance].leg, &t.legs))
            .collect();
        let mut conflicts = Vec::new();
        for a in 0..turns.len() {
            for b in a + 1..turns.len() {
                let (ta, tb) = (&turns[a], &turns[b]);
                if ta.entrance == tb.entrance {
                    continue;
                }
                // Into the same leg (inside or out): they merge where it starts.
                let shared = (ta.legs.iter().enumerate())
                    .find_map(|(i, l)| Some((i, tb.legs.iter().position(|m| m == l)?)));
                let merge = shared.map(|(i, k)| {
                    // The start of its leg `i` on the way: where its lane begins.
                    let start = |turn: &Turn, i: usize, way: &(Vec<Vec2>, Vec<f32>)| {
                        let p = network.lane(turn.legs[i]).points[0];
                        let n = (way.0.iter())
                            .position(|q| q.distance(p) < 1e-3)
                            .unwrap_or(way.0.len() - 1);
                        way.1[n]
                    };
                    let at_a = if i + 1 == ta.legs.len() {
                        ta.length
                    } else {
                        start(ta, i, &ways[a])
                    };
                    let at_b = if k + 1 == tb.legs.len() {
                        tb.length
                    } else {
                        start(tb, k, &ways[b])
                    };
                    ([at_a, at_b], network.lane(ta.legs[i]).points[0])
                });
                let cross = crossing(&ways[a], &ways[b]).filter(|(c, _)| {
                    merge.is_none_or(|(m, _)| c[0] < m[0] - 0.5 && c[1] < m[1] - 0.5)
                });
                // Turning past each other too near (the corners rounded, the cars as wide
                // as they are): where they're nearest.
                let near = || {
                    if ta.side == 0 && tb.side == 0 {
                        return None;
                    }
                    let (d, along, point) = nearest(&ways[a], &ways[b])?;
                    (d < NEAR_PASS).then_some((along, point))
                };
                let ((at, point), merge) = match (cross, merge) {
                    (Some(c), _) => (c, false),
                    (None, Some(m)) => (m, true),
                    (None, None) => match near() {
                        Some(n) => (n, false),
                        None => continue,
                    },
                };
                let yields = yields(&entrances, ta, tb);
                conflicts.push(Conflict {
                    turns: [a, b],
                    at,
                    point,
                    merge,
                    yields,
                });
            }
        }
        // Waiting before the road crossed, before where its way first meets another's.
        for (k, entrance) in entrances.iter_mut().enumerate() {
            let end = network.end(entrance.leg);
            let across = (network.nodes[end as usize].edges.iter())
                .filter(|&&e| e != entrance.leg.edge)
                .map(|&e| edges[e as usize].width / 2.0)
                .fold(0.0, f32::max);
            let turns = &turns;
            let first = (conflicts.iter())
                .flat_map(|c| {
                    (0..2)
                        .filter(move |&s| turns[c.turns[s]].entrance == k)
                        .map(move |s| c.at[s])
                })
                .fold(f32::INFINITY, f32::min);
            let length = network.lane(entrance.leg).length();
            entrance.wait = (across + CLEAR)
                .max(LEAST_WAIT)
                .max(WAIT_SHORT - first)
                .min(MOST_WAIT)
                .min(length - 1.0)
                .max(0.0);
        }
        // Not waiting in the way of another leg in beside it (legs meeting at a sharp
        // angle, or a turn lane running up beside another leg): back until the front
        // corners of a car waiting in any of its lanes are clear of the other's lanes.
        let lanes = |leg: Leg| {
            [LaneChoice::Left, LaneChoice::Right]
                .into_iter()
                .filter_map(move |c| network.turn_lane(leg, c))
                .chain([network.lane(leg)])
        };
        // How near `p` comes to the last `REACH` of `lane`.
        let near = |lane: &Lane, p: Vec2| {
            let length = lane.length();
            (0..lane.points.len().saturating_sub(1))
                .filter(|&i| lane.at[i + 1] >= length - REACH)
                .map(|i| {
                    let (a, b) = (lane.points[i], lane.points[i + 1]);
                    let d = b - a;
                    let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                    p.distance(a + d * t)
                })
                .fold(f32::INFINITY, f32::min)
        };
        for k in 0..entrances.len() {
            let leg = entrances[k].leg;
            let clear = |wait: f32| {
                lanes(leg).all(|lane| {
                    let front = (lane.length() - wait).max(0.0);
                    let (p, direction) = (lane.point(front), lane.direction(front));
                    [-1.0, 1.0].into_iter().all(|side| {
                        let corner = p + direction.perp() * side * WAITING;
                        (entrances.iter().filter(|e| e.leg != leg))
                            .all(|e| lanes(e.leg).all(|other| near(other, corner) > BESIDE))
                    })
                })
            };
            let most = MOST_WAIT.min(network.lane(leg).length() - 1.0);
            let mut wait = entrances[k].wait;
            while wait + WAIT_STEP <= most && !clear(wait) {
                wait += WAIT_STEP;
            }
            entrances[k].wait = wait;
        }
        let lights = Lights::of(network, terrain, j, &entrances);
        Self {
            nodes,
            entrances,
            turns,
            conflicts,
            lights,
        }
    }
}

impl Junction {
    /// Whether `turn`'s way meets another's there (or it stops first, or there are
    /// lights).
    pub fn meets(&self, turn: usize) -> bool {
        self.lights.is_some()
            || self.entrances[self.turns[turn].entrance].rule == Rule::Stop
            || self.conflicts.iter().any(|c| c.turns.contains(&turn))
    }
}

/// Each entrance's rule (see the module's header).
fn rules(network: &Network, terrain: &Terrain, entrances: &mut [Entrance], turns: &[Turn]) {
    let edges = &network.edges;
    // The map's lines, near the end of the leg in.
    let mut lines: Vec<Option<bool>> = vec![None; entrances.len()];
    for (k, entrance) in entrances.iter().enumerate() {
        let edge = &edges[entrance.leg.edge as usize];
        let end = edge.along[usize::from(entrance.leg.forward)];
        let start = edge.along[usize::from(!entrance.leg.forward)];
        let (low, high) = (
            edge.along[0].min(edge.along[1]),
            edge.along[0].max(edge.along[1]),
        );
        for line in (terrain.junction_lines.iter()).filter(|l| l.road == edge.road as usize) {
            let off = (line.along - end).abs();
            // On the leg, nearer this end, not on the junction's node (where it would be
            // on every leg of its road there).
            let from = (line.along - start).abs();
            if line.along >= low && line.along <= high && off > 0.5 && off < LINE_REACH.min(from) {
                lines[k] = Some(lines[k].unwrap_or(false) || line.stop);
            }
        }
    }
    let slip = |e: &Entrance| {
        let edge = &edges[e.leg.edge as usize];
        edge.single && edge.oneway != 0
    };
    let motorway = |e: &Entrance| e.class == RoadClass::Motorway;
    // At a roundabout's ring: the ring first.
    let ring = |e: &Entrance| edges[e.leg.edge as usize].roundabout;
    if entrances.iter().any(ring) {
        for entrance in entrances.iter_mut() {
            entrance.rule = if ring(entrance) {
                Rule::Priority
            } else {
                Rule::GiveWay
            };
        }
        return;
    }
    if lines.iter().any(Option::is_some) {
        for (entrance, line) in entrances.iter_mut().zip(lines) {
            entrance.rule = match line {
                _ if motorway(entrance) => Rule::Priority,
                Some(true) => Rule::Stop,
                Some(false) => Rule::GiveWay,
                None => Rule::Priority,
            };
        }
        return;
    }
    let best = entrances
        .iter()
        .map(|e| e.class)
        .min()
        .unwrap_or(RoadClass::Other);
    // Going on straight into a leg of the same class.
    let through: Vec<bool> = (0..entrances.len())
        .map(|k| {
            let e = &entrances[k];
            !slip(e)
                && turns.iter().any(|t| {
                    let last = *t.legs.last().unwrap();
                    t.entrance == k
                        && last.edge != e.leg.edge
                        && terrain.roads[edges[last.edge as usize].road as usize].class == e.class
                        && e.heading.angle_to(heading(network, last, false)).abs() < THROUGH
                })
        })
        .collect();
    let best_through = (0..entrances.len()).filter(|&k| entrances[k].class == best);
    let some = best_through.clone().any(|k| through[k]);
    let all = best_through.clone().all(|k| through[k]);
    for (k, entrance) in entrances.iter_mut().enumerate() {
        entrance.rule = if motorway(entrance) {
            Rule::Priority
        } else if entrance.class > best {
            Rule::GiveWay
        } else if best >= RoadClass::Unclassified {
            Rule::RightBeforeLeft
        } else if some && !all && !through[k] {
            Rule::GiveWay
        } else {
            Rule::Priority
        };
    }
}

/// Which of two turns from different entrances gives way to the other (0: `a`, 1: `b`), if
/// either.
fn yields(entrances: &[Entrance], a: &Turn, b: &Turn) -> Option<usize> {
    let (ea, eb) = (&entrances[a.entrance], &entrances[b.entrance]);
    let (ra, rb) = (ea.rule.rank(), eb.rule.rank());
    if ra != rb {
        return Some(usize::from(ra > rb));
    }
    // In the xz plane seen from above a positive angle turns right: one coming from the
    // right goes the other way, to the left.
    let angle = ea.heading.angle_to(eb.heading);
    if angle.abs() > std::f32::consts::PI - TURNING {
        // Coming the other way: turning left gives way to straight on and right.
        return match (a.side, b.side) {
            (-1, s) if s != -1 => Some(0),
            (s, -1) if s != -1 => Some(1),
            _ => None,
        };
    }
    if angle.abs() < TURNING {
        return None;
    }
    // Right before left.
    if angle < 0.0 { Some(0) } else { Some(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The junction at a place on the map (an entrance's lane ends within 15 m of it).
    fn junction_at<'a>(
        terrain: &Terrain,
        network: &'a Network,
        lat: f64,
        lon: f64,
    ) -> &'a Junction {
        let frame = terrain.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(lat, lon);
        let p = Vec2::new(x as f32, z as f32);
        (network.junctions.list.iter())
            .find(|j| {
                (j.entrances.iter())
                    .any(|e| network.lane(e.leg).points.last().unwrap().distance(p) < 15.0)
            })
            .expect("a junction there")
    }

    /// Who gives way to whom, as a list of (entrance giving way, entrance going first)
    /// over the junction's conflicts.
    fn who_yields(junction: &Junction) -> Vec<(usize, usize)> {
        (junction.conflicts.iter())
            .filter_map(|c| {
                let y = c.yields?;
                let entrance = |s: usize| junction.turns[c.turns[s]].entrance;
                Some((entrance(y), entrance(1 - y)))
            })
            .collect()
    }

    /// Where a two-way road splits into one-way ones, an exit ramp coming in and an
    /// on-ramp leaving at one node (a Y, at (2966, 3778)), the two ramps' ways are lanes
    /// side by side and don't meet (on the centreline they did: each waited for the other).
    #[test]
    fn the_ramps_at_a_y_dont_meet() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let y = Vec2::new(2971.0, 3782.0);
        let junction = (network.junctions.list.iter())
            .find(|j| {
                (j.entrances.iter())
                    .any(|e| network.lane(e.leg).points.last().unwrap().distance(y) < 5.0)
            })
            .expect("the Y's junction");
        let slip = |turn: &Turn| {
            let edge = &network.edges[junction.entrances[turn.entrance].leg.edge as usize];
            let out = &network.edges[turn.legs.last().unwrap().edge as usize];
            (edge.single && edge.oneway != 0) || (out.single && out.oneway != 0)
        };
        for c in &junction.conflicts {
            let [a, b] = c.turns.map(|t| &junction.turns[t]);
            assert!(
                !(slip(a) && slip(b)),
                "the Y's ramps meet at {}: {c:?}",
                c.point
            );
        }
    }

    /// Every junction has its rules, turns and conflicts; on Gerach most are right before
    /// left (villages), the rest priority roads with legs giving way.
    #[test]
    fn junctions_have_rules_and_conflicts() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let junctions = &network.junctions.list;
        let mut rules: std::collections::BTreeMap<String, usize> = Default::default();
        let (mut turns, mut conflicts, mut merges, mut free) = (0, 0, 0, 0);
        let mut split = 0;
        for junction in junctions {
            split += usize::from(junction.nodes.len() > 1);
            for e in &junction.entrances {
                *rules.entry(format!("{:?}", e.rule)).or_default() += 1;
                assert!(!network.junctions.inside(&network, e.leg));
                assert!((0.0..=MOST_WAIT).contains(&e.wait), "{e:?}");
            }
            turns += junction.turns.len();
            conflicts += junction.conflicts.len();
            merges += junction.conflicts.iter().filter(|c| c.merge).count();
            free += junction
                .conflicts
                .iter()
                .filter(|c| c.yields.is_none())
                .count();
            for c in &junction.conflicts {
                let [a, b] = c.turns.map(|t| &junction.turns[t]);
                assert_ne!(a.entrance, b.entrance);
                assert!(c.at[0] > -REACH && c.at[1] > -REACH, "{c:?}");
                assert!(
                    c.at[0] <= a.length + REACH && c.at[1] <= b.length + REACH,
                    "{c:?}"
                );
            }
        }
        println!(
            "{} junctions ({split} of several nodes): {rules:?}; {turns} turns, {conflicts} \
             conflicts ({merges} merging, {free} without anyone giving way)",
            junctions.len()
        );
        assert!(junctions.len() > 500 && split > 10);
        assert!(rules["RightBeforeLeft"] > rules["Priority"]);
        assert!(rules["GiveWay"] > 100 && rules["Stop"] > 0);
        assert!(free * 10 < conflicts);
    }

    /// The road signs (`things::signs`) say what the traffic does: who reads one has the
    /// rule it shows at the junction ahead, and the 30 zone's limit is 30.
    #[test]
    fn signs_say_what_the_traffic_does() {
        use crate::terrain::format::thing::{ROAD_SIGN, road_sign as sign};
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        // The lane beside a sign whose drivers it faces, and how far along it.
        let beside = |at: Vec2, heading: Vec2| -> Option<(Leg, f32)> {
            let mut best: Option<(f32, Leg, f32)> = None;
            for edge in 0..network.edges.len() as u32 {
                for forward in [true, false] {
                    let leg = Leg { edge, forward };
                    if !network.legal(leg) {
                        continue;
                    }
                    let lane = network.lane(leg);
                    for (w, &from) in lane.points.windows(2).zip(&lane.at) {
                        let along = w[1] - w[0];
                        if along.normalize_or_zero().dot(heading) < 0.8 {
                            continue;
                        }
                        let t = (at - w[0]).dot(along) / along.length_squared();
                        let off = at.distance(w[0] + along * t.clamp(0.0, 1.0));
                        if off < best.map_or(10.0, |b| b.0) {
                            best = Some((off, leg, from + t.clamp(0.0, 1.0) * along.length()));
                        }
                    }
                }
            }
            best.map(|(_, leg, s)| (leg, s))
        };
        let mut counts = [0; sign::COUNT as usize];
        let mut wrong = Vec::new();
        for t in terrain.things.iter().filter(|t| t.kind == ROAD_SIGN) {
            counts[t.variant as usize] += 1;
            let wanted: &[Rule] = match t.variant {
                sign::PRIORITY => &[Rule::Priority],
                sign::GIVE_WAY => &[Rule::GiveWay],
                sign::STOP => &[Rule::Stop],
                sign::ZONE_30 => &[],
                _ => continue,
            };
            // (Its front looks at them.)
            let heading = -Vec2::from_angle(t.angle).perp();
            let Some((mut leg, s)) = beside(t.at, heading) else {
                wrong.push(format!("{t:?}: no lane beside it"));
                continue;
            };
            if t.variant == sign::ZONE_30 {
                let ahead = (s + 15.0).min(network.lane(leg).length());
                let limit = network.limit(leg, ahead) * 3.6;
                if limit > 30.5 {
                    wrong.push(format!("{t:?}: {limit} km/h"));
                }
                continue;
            }
            // On to the junction ahead.
            let rule = (0..10).find_map(|_| {
                let node = network.end(leg);
                if let Some(j) = network.junctions.of(node) {
                    let junction = &network.junctions.list[j as usize];
                    let entrance = junction.entrances.iter().find(|e| e.leg == leg);
                    return Some(entrance.map(|e| e.rule));
                }
                let on = network.nodes[node as usize].edges.iter();
                let next = on.copied().find(|&e| e != leg.edge)?;
                leg = Leg {
                    edge: next,
                    forward: network.edges[next as usize].ends[0] == node,
                };
                None
            });
            if !rule.flatten().is_some_and(|r| wanted.contains(&r)) {
                wrong.push(format!("{t:?}: {rule:?}"));
            }
        }
        println!("{counts:?} road signs by look");
        assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
        assert!(counts.iter().all(|&n| n > 3), "{counts:?}");
    }

    /// A side road in Gerach with a give-way line where it meets another residential
    /// street: it gives way to both other legs, which have priority.
    #[test]
    fn a_side_road_with_a_give_way_line_gives_way() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let junction = junction_at(&terrain, &network, 49.98886, 10.84716);
        let rules: Vec<Rule> = junction.entrances.iter().map(|e| e.rule).collect();
        println!("{rules:?}");
        let side = rules
            .iter()
            .position(|&r| r == Rule::GiveWay)
            .expect("a leg gives way");
        assert_eq!(rules.iter().filter(|&&r| r == Rule::Priority).count(), 2);
        let yields = who_yields(junction);
        assert!(yields.iter().any(|&(y, _)| y == side));
        for &(y, first) in &yields {
            assert!(first != side, "nobody gives way to the side road");
            if y != side {
                // Between the two with priority: only turning left.
                let turns = junction.conflicts.iter().map(|c| c.turns);
                assert!(
                    turns
                        .into_iter()
                        .flatten()
                        .any(|t| junction.turns[t].side == -1)
                );
            }
        }
    }

    /// A crossing of four residential streets in a village: right before left, each
    /// going straight on gives way to the one from its right.
    #[test]
    fn a_village_crossing_is_right_before_left() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let junction = junction_at(&terrain, &network, 49.98381, 10.85183);
        assert_eq!(junction.entrances.len(), 4);
        assert!(
            junction
                .entrances
                .iter()
                .all(|e| e.rule == Rule::RightBeforeLeft)
        );
        let mut checked = 0;
        for c in &junction.conflicts {
            let [a, b] = c.turns.map(|t| &junction.turns[t]);
            if a.side != 0 || b.side != 0 {
                continue;
            }
            let (ha, hb) = (
                junction.entrances[a.entrance].heading,
                junction.entrances[b.entrance].heading,
            );
            // x east, z south: one coming from the right heads the other's left.
            let b_from_right = ha.perp_dot(hb) < 0.0;
            assert_eq!(c.yields, Some(usize::from(!b_from_right)), "{c:?}");
            checked += 1;
        }
        assert_eq!(checked, 4, "four pairs of straight ways cross");
    }

    /// A junction drawn as two nodes a few metres apart (a residential street crossing a
    /// tertiary road, offset) is one junction: nobody's leg in is the stub between them,
    /// ways through go over it, and the tertiary road has priority.
    #[test]
    fn a_split_junction_is_one() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let junction = junction_at(&terrain, &network, 50.01801, 10.88660);
        assert_eq!(junction.nodes.len(), 2);
        let stubs: Vec<u32> = (junction.turns.iter())
            .flat_map(|t| t.legs[..t.legs.len() - 1].iter().map(|l| l.edge))
            .collect();
        assert!(!stubs.is_empty(), "ways through go over the stub");
        for e in &junction.entrances {
            assert!(!stubs.contains(&e.leg.edge));
            let tertiary = e.class == RoadClass::Tertiary;
            assert_eq!(e.rule == Rule::Priority, tertiary, "{e:?}");
        }
        for (k, _) in junction.entrances.iter().enumerate() {
            assert!(junction.turns.iter().any(|t| t.entrance == k));
        }
    }

    /// Gerach's roundabouts: their rings are one way; at each junction on one the ring's
    /// legs have priority and every other leg gives way.
    #[test]
    fn roads_into_a_roundabout_give_way_to_its_ring() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
        let mut rings = std::collections::BTreeSet::new();
        let mut junctions = 0;
        for edge in network.edges.iter().filter(|e| e.roundabout) {
            assert_ne!(edge.oneway, 0, "a ring is one way");
            rings.insert(edge.road);
        }
        for junction in network.junctions.list.iter() {
            if !junction.entrances.iter().any(|e| ring(e.leg)) {
                continue;
            }
            junctions += 1;
            for e in &junction.entrances {
                let rule = if ring(e.leg) {
                    Rule::Priority
                } else {
                    Rule::GiveWay
                };
                assert_eq!(e.rule, rule, "{e:?}");
            }
        }
        // Rings: ring edges joined end to end.
        let mut ring_of: std::collections::HashMap<u32, usize> = Default::default();
        let mut count = 0;
        for edge in network.edges.iter().filter(|e| e.roundabout) {
            let known = edge.ends.iter().find_map(|n| ring_of.get(n).copied());
            let r = known.unwrap_or_else(|| {
                count += 1;
                count
            });
            for n in edge.ends {
                if let Some(old) = ring_of.insert(n, r).filter(|&old| old != r) {
                    ring_of
                        .values_mut()
                        .filter(|v| **v == old)
                        .for_each(|v| *v = r);
                }
            }
        }
        let distinct: std::collections::BTreeSet<usize> = ring_of.values().copied().collect();
        println!(
            "{} roundabouts ({} roads), {junctions} junctions at them",
            distinct.len(),
            rings.len()
        );
        assert!(distinct.len() >= 4 && junctions >= 12);
    }
}
