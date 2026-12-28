//! The roads as a graph, and the search for a way along them: shared by the races' routes
//! (`events::routes`) and the players' directions (`map::directions`), each with what a metre
//! counts to it (`Weigh`).
//!
//! Every road for cars is in it, narrow ones and tracks too (the traffic's network, `Network`,
//! leaves those out, and the game has none on a server's map): stretches between the points where
//! roads meet. It's built and searched in small steps, so whoever has no thread to do it on can
//! spread it over frames.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

use crate::terrain::{Road, Shared};

/// A stretch of road between two junctions (or a dead end).
pub struct Stretch {
    /// The nodes at its first and its last point.
    pub ends: [u32; 2],
    /// The road it's part of (in `Terrain::roads`).
    pub road: u32,
    pub points: Vec<Vec2>,
    /// Distance along it to each point (m).
    along: Vec<f32>,
    pub width: f32,
}

impl Stretch {
    pub fn length(&self) -> f32 {
        *self.along.last().unwrap()
    }

    /// The point `s` metres along it.
    pub fn point(&self, s: f32) -> Vec2 {
        let i = (self.along.partition_point(|&a| a <= s)).clamp(1, self.points.len() - 1) - 1;
        let span = (self.along[i + 1] - self.along[i]).max(1e-6);
        let t = ((s - self.along[i]) / span).clamp(0.0, 1.0);
        self.points[i].lerp(self.points[i + 1], t)
    }

    /// Its points from `from` to `to` metres along it (either way round), both ends
    /// included.
    pub fn piece(&self, from: f32, to: f32) -> Vec<Vec2> {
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

    /// Distance along it to each of its points (m).
    pub fn along(&self) -> &[f32] {
        &self.along
    }

    /// The way it runs at `s` metres along it (unit).
    pub fn way(&self, s: f32) -> Vec2 {
        let i = (self.along.partition_point(|&a| a <= s)).clamp(1, self.points.len() - 1) - 1;
        (self.points[i + 1] - self.points[i]).normalize_or(Vec2::NEG_Y)
    }

    /// Where driving it `forward` or not begins (m along it), or ends.
    fn end(&self, forward: bool) -> f32 {
        if forward { self.length() } else { 0.0 }
    }
}

/// A stretch driven one way: `forward` from its first end to its last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leg {
    pub stretch: u32,
    pub forward: bool,
}

/// A point on a stretch: which, and how far along it (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnRoad {
    pub stretch: u32,
    pub s: f32,
}

/// Every road for cars as a graph.
#[derive(Default)]
pub struct Graph {
    pub stretches: Vec<Stretch>,
    /// The stretches at each node.
    pub nodes: Vec<Vec<u32>>,
}

impl Graph {
    /// All at once, with the roads' own points.
    pub fn new(roads: &Shared<Road>) -> Self {
        let mut building = Building::new(roads.clone(), None);
        while !building.step() {}
        building.graph
    }

    /// The graph with only `open` of each stretch (its number, from where to where along it, m, in
    /// order): where a stretch is cut, the pieces end in dead ends of their own. With it, for each
    /// of its stretches the one it's a piece of and where on that it begins (m).
    pub fn cut(&self, open: impl Fn(u32) -> Vec<(f32, f32)>) -> (Self, Vec<OnRoad>) {
        let mut graph = Self {
            stretches: Vec::new(),
            nodes: vec![Vec::new(); self.nodes.len()],
        };
        let mut pieces = Vec::new();
        for (index, stretch) in self.stretches.iter().enumerate() {
            let length = stretch.length();
            for (from, to) in open(index as u32) {
                if to - from < 0.1 {
                    continue;
                }
                let mut end = |whole: bool, node: u32| {
                    if whole {
                        node
                    } else {
                        graph.nodes.push(Vec::new());
                        graph.nodes.len() as u32 - 1
                    }
                };
                let ends = [
                    end(from <= 0.0, stretch.ends[0]),
                    end(to >= length, stretch.ends[1]),
                ];
                let points = if from <= 0.0 && to >= length {
                    stretch.points.clone()
                } else {
                    let mut points = stretch.piece(from, to);
                    points.dedup();
                    points
                };
                if points.len() < 2 {
                    continue;
                }
                let mut along = vec![0.0];
                for pair in points.windows(2) {
                    along.push(along.last().unwrap() + pair[0].distance(pair[1]));
                }
                let number = graph.stretches.len() as u32;
                graph.nodes[ends[0] as usize].push(number);
                if ends[1] != ends[0] {
                    graph.nodes[ends[1] as usize].push(number);
                }
                pieces.push(OnRoad {
                    stretch: index as u32,
                    s: from.max(0.0),
                });
                graph.stretches.push(Stretch {
                    ends,
                    road: stretch.road,
                    points,
                    along,
                    width: stretch.width,
                });
            }
        }
        (graph, pieces)
    }

    /// The node `leg` leads to.
    pub fn end(&self, leg: Leg) -> u32 {
        self.stretches[leg.stretch as usize].ends[usize::from(leg.forward)]
    }

    /// The point on a road nearest to `p` as `rank` has it (of a stretch's number, its
    /// segment by its first point's, and how far that is: the lowest wins), and how far that is.
    pub fn nearest(&self, p: Vec2, rank: impl Fn(u32, usize, f32) -> f32) -> Option<(OnRoad, f32)> {
        let mut best: Option<(OnRoad, f32, f32)> = None;
        for (index, stretch) in self.stretches.iter().enumerate() {
            for (i, pair) in stretch.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let t = along_segment(p, a, b);
                let distance = a.lerp(b, t).distance(p);
                let rank = rank(index as u32, i, distance);
                if best.is_none_or(|(_, _, r)| rank < r) {
                    let s = stretch.along[i] + t * (stretch.along[i + 1] - stretch.along[i]);
                    let on = OnRoad {
                        stretch: index as u32,
                        s,
                    };
                    best = Some((on, distance, rank));
                }
            }
        }
        best.map(|(on, distance, _)| (on, distance))
    }

    /// The cheapest way along the roads from `a` to `b`, at once.
    pub fn way(&self, weigh: &impl Weigh, a: OnRoad, b: OnRoad) -> Option<Way> {
        let mut search = Search::new(self, weigh, a, b, [0.0; 2]);
        while !search.step(self, weigh) {}
        search.way(self, weigh)
    }
}

/// A point's place in the graph's tables: roads meet where they share a point to the centimetre.
type Key = (i32, i32);

fn key(p: Vec2) -> Key {
    ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32)
}

/// The roads being made a graph, a road at a time (`step`).
///
/// Nodes are the roads' ends and the points used twice. Of a map's million points few thousand
/// are, so they aren't all counted: a first pass marks each point in a small table of bits and
/// notes those that met a mark (`maybe`: the shared ones, and the few others that fell on the same
/// bit), a second counts only these.
pub struct Building {
    roads: Shared<Road>,
    /// The stretches' points thinned to within this of the road (m); none: all of them.
    tolerance: Option<f32>,
    /// A bit per place points fall on (`bit`).
    seen: Vec<u64>,
    maybe: HashMap<Key, u32>,
    nodes: HashSet<Key>,
    node_of: HashMap<Key, u32>,
    pass: u8,
    next: usize,
    /// A road's points without repeated ones, kept for its memory.
    points: Vec<Vec2>,
    pub graph: Graph,
}

/// Bits of `Building::seen` for each point: one in this many falls on another's.
const BITS_A_POINT: usize = 16;

impl Building {
    pub fn new(roads: Shared<Road>, tolerance: Option<f32>) -> Self {
        let points: usize = (roads.iter())
            .filter(|road| road.for_cars())
            .map(|road| road.points.len())
            .sum();
        let words = (points * BITS_A_POINT / 64).next_power_of_two();
        Self {
            roads,
            tolerance,
            seen: vec![0; words],
            maybe: HashMap::default(),
            nodes: HashSet::default(),
            node_of: HashMap::default(),
            pass: 0,
            next: 0,
            points: Vec::new(),
            graph: Graph::default(),
        }
    }

    /// Does the next road; whether all is done.
    pub fn step(&mut self) -> bool {
        if self.next == self.roads.len() {
            self.pass += 1;
            self.next = 0;
        }
        if self.pass > 2 || self.roads.is_empty() {
            return true;
        }
        let r = self.next;
        self.next += 1;
        let road = &self.roads[r];
        if !road.for_cars() {
            return false;
        }
        self.points.clear();
        self.points.extend_from_slice(&road.points);
        // (An end lying beside its node runs on to it, or its way would be cut off.)
        let last = road.points.len() - 1;
        (self.points[0], self.points[last]) = (road.node(0), road.node(last));
        self.points.dedup();
        if self.points.len() < 2 {
            return false;
        }
        match self.pass {
            0 => self.mark(),
            1 => self.count(),
            _ => self.cut(r),
        }
        false
    }

    /// Notes the road's ends as nodes and its points that may be shared.
    fn mark(&mut self) {
        let [first, inner @ .., last] = &self.points[..] else {
            return;
        };
        self.nodes.extend([key(*first), key(*last)]);
        for &p in inner {
            let key = key(p);
            let hash = (key.0 as u32 as u64 | (key.1 as u32 as u64) << 32)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let bit = (hash >> 32) as usize & (self.seen.len() * 64 - 1);
            let word = &mut self.seen[bit / 64];
            if *word & 1 << (bit % 64) != 0 {
                self.maybe.insert(key, 0);
            }
            *word |= 1 << (bit % 64);
        }
    }

    /// Counts the road's points that may be shared.
    fn count(&mut self) {
        let last = self.points.len() - 1;
        for &p in &self.points[1..last] {
            let key = key(p);
            if let Some(uses) = self.maybe.get_mut(&key) {
                *uses += 1;
                if *uses == 2 {
                    self.nodes.insert(key);
                }
            }
        }
    }

    /// Cuts the road into its stretches.
    fn cut(&mut self, r: usize) {
        let Self {
            graph,
            node_of,
            points,
            ..
        } = self;
        let mut node = |graph: &mut Graph, p: Vec2| {
            *node_of.entry(key(p)).or_insert_with(|| {
                graph.nodes.push(Vec::new());
                graph.nodes.len() as u32 - 1
            })
        };
        let mut start = 0;
        for i in 1..points.len() {
            if !self.nodes.contains(&key(points[i])) {
                continue;
            }
            let mut stretch = points[start..=i].to_vec();
            start = i;
            if let Some(tolerance) = self.tolerance {
                let keep = simplify(&stretch, tolerance, &[]);
                stretch = keep.into_iter().map(|k| stretch[k]).collect();
            }
            let mut along = vec![0.0];
            for pair in stretch.windows(2) {
                along.push(along.last().unwrap() + pair[0].distance(pair[1]));
            }
            if *along.last().unwrap() < 0.1 {
                continue;
            }
            let ends = [
                node(graph, stretch[0]),
                node(graph, stretch[stretch.len() - 1]),
            ];
            let index = graph.stretches.len() as u32;
            graph.nodes[ends[0] as usize].push(index);
            if ends[1] != ends[0] {
                graph.nodes[ends[1] as usize].push(index);
            }
            graph.stretches.push(Stretch {
                ends,
                road: r as u32,
                points: stretch,
                along,
                width: self.roads[r].width,
            });
        }
    }
}

/// What a way costs.
pub trait Weigh {
    /// Whether what a turn costs matters. Without, only where one is does, not which way one
    /// came there.
    const TURNS: bool;

    /// A metre of `leg` (infinite: not that way).
    fn metre(&self, leg: Leg) -> f32;

    /// Turning from `from` into `to` at the node between them.
    fn turn(&self, from: Leg, to: Leg) -> f32;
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

/// The search for the cheapest way from one point on the roads to another (Dijkstra), a node at a
/// time (`step`). What it goes from one to the next of is a node, or, where turns count, a leg
/// driven to its end (`state`).
pub struct Search {
    from: OnRoad,
    to: OnRoad,
    /// Straight along the one stretch both are on, if they are.
    direct: Option<f32>,
    cost: Vec<f32>,
    /// The state before, and the leg from there.
    came: Vec<Option<(u32, Leg)>>,
    queue: BinaryHeap<Queued>,
    /// The cheapest so far: what it costs, and the state its last leg goes on from.
    best: Option<(f32, u32)>,
}

/// `metres` at `each` (0 m the wrong way are the wrong way too).
fn over(metres: f32, each: f32) -> f32 {
    if each.is_finite() {
        metres * each
    } else {
        f32::INFINITY
    }
}

impl Search {
    /// `first`: what setting off along the stretch's points costs more, and against them.
    pub fn new<W: Weigh>(
        graph: &Graph,
        weigh: &W,
        from: OnRoad,
        to: OnRoad,
        first: [f32; 2],
    ) -> Self {
        let states = if W::TURNS {
            2 * graph.stretches.len()
        } else {
            graph.nodes.len()
        };
        let set_off = |forward: bool, metres: f32| {
            let leg = Leg {
                stretch: from.stretch,
                forward,
            };
            (
                leg,
                over(metres, weigh.metre(leg)) + first[usize::from(!forward)],
            )
        };
        let mut search = Self {
            from,
            to,
            direct: (from.stretch == to.stretch)
                .then(|| set_off(to.s >= from.s, (from.s - to.s).abs()).1)
                .filter(|cost| cost.is_finite()),
            cost: vec![f32::INFINITY; states],
            came: vec![None; states],
            queue: BinaryHeap::new(),
            best: None,
        };
        let length = graph.stretches[from.stretch as usize].length();
        for (forward, to_end) in [(false, from.s), (true, length - from.s)] {
            let (leg, cost) = set_off(forward, to_end);
            let state = Self::state::<W>(graph, leg);
            if cost < search.cost[state as usize] {
                search.cost[state as usize] = cost;
                search.queue.push(Queued(cost, state));
            }
        }
        search
    }

    fn state<W: Weigh>(graph: &Graph, leg: Leg) -> u32 {
        if W::TURNS {
            2 * leg.stretch + u32::from(leg.forward)
        } else {
            graph.end(leg)
        }
    }

    /// The leg a state is the end of (where turns count).
    fn leg<W: Weigh>(state: u32) -> Option<Leg> {
        W::TURNS.then_some(Leg {
            stretch: state / 2,
            forward: state % 2 == 1,
        })
    }

    fn node<W: Weigh>(graph: &Graph, state: u32) -> u32 {
        Self::leg::<W>(state).map_or(state, |leg| graph.end(leg))
    }

    /// What `leg` costs from `state`, `metres` of it.
    fn on<W: Weigh>(weigh: &W, state: u32, leg: Leg, metres: f32) -> f32 {
        let turn = Self::leg::<W>(state).map_or(0.0, |from| weigh.turn(from, leg));
        over(metres, weigh.metre(leg)) + turn
    }

    /// The ways from `state` straight to the end: the last leg, and what it costs.
    fn last<'a, W: Weigh>(
        &'a self,
        graph: &'a Graph,
        weigh: &'a W,
        state: u32,
    ) -> impl Iterator<Item = (Leg, f32)> + 'a {
        let stretch = &graph.stretches[self.to.stretch as usize];
        let node = Self::node::<W>(graph, state);
        [true, false]
            .into_iter()
            .filter(move |&forward| stretch.ends[usize::from(!forward)] == node)
            .map(move |forward| {
                let leg = Leg {
                    stretch: self.to.stretch,
                    forward,
                };
                let metres = (self.to.s - stretch.end(!forward)).abs();
                (leg, Self::on(weigh, state, leg, metres))
            })
    }

    /// Goes on from the cheapest place reached; whether the search is over.
    pub fn step<W: Weigh>(&mut self, graph: &Graph, weigh: &W) -> bool {
        let Some(Queued(c, state)) = self.queue.pop() else {
            return true;
        };
        if self.best.is_some_and(|(best, _)| c >= best) {
            return true;
        }
        if c > self.cost[state as usize] {
            return false;
        }
        let rest = (self.last(graph, weigh, state)).fold(f32::INFINITY, |m, (_, c)| m.min(c));
        let total = c + rest;
        if total.is_finite() && self.best.is_none_or(|(best, _)| total < best) {
            self.best = Some((total, state));
        }
        let node = Self::node::<W>(graph, state);
        for &index in &graph.nodes[node as usize] {
            let stretch = &graph.stretches[index as usize];
            for forward in [true, false] {
                // (A loop goes on from its node both ways; without turns one is as good.)
                if stretch.ends[usize::from(!forward)] != node {
                    continue;
                }
                let leg = Leg {
                    stretch: index,
                    forward,
                };
                let next = c + Self::on(weigh, state, leg, stretch.length());
                let to = Self::state::<W>(graph, leg) as usize;
                if next < self.cost[to] {
                    self.cost[to] = next;
                    self.came[to] = Some((state, leg));
                    self.queue.push(Queued(next, to as u32));
                }
            }
        }
        false
    }

    /// What the search came to, once it's over (none: there's no way).
    pub fn way<W: Weigh>(&self, graph: &Graph, weigh: &W) -> Option<Way> {
        let (from, to) = (self.from, self.to);
        let mut way = Way::default();
        if let Some(direct) = self.direct
            && self.best.is_none_or(|(best, _)| direct <= best)
        {
            way.add(graph, from.stretch, from.s, to.s);
            return Some(way);
        }
        let (_, last) = self.best?;
        // Back from the last state to the first, then forwards.
        let mut chain = Vec::new();
        let mut state = last;
        while let Some((before, leg)) = self.came[state as usize] {
            chain.push(leg);
            state = before;
        }
        chain.reverse();
        let stretch = &graph.stretches[from.stretch as usize];
        let first = Self::leg::<W>(state).unwrap_or(Leg {
            stretch: from.stretch,
            forward: stretch.ends[0] != state,
        });
        way.add(graph, from.stretch, from.s, stretch.end(first.forward));
        way.nodes.push(Self::node::<W>(graph, state));
        for leg in chain {
            let stretch = &graph.stretches[leg.stretch as usize];
            let (a, b) = (stretch.end(!leg.forward), stretch.end(leg.forward));
            way.add(graph, leg.stretch, a, b);
            way.nodes.push(graph.end(leg));
        }
        let mut ways = self.last(graph, weigh, last);
        let (leg, _) = if W::TURNS {
            ways.min_by(|a, b| a.1.total_cmp(&b.1))?
        } else {
            // (Either end of a loop alike: a race's routes are kept as they always were.)
            ways.next()?
        };
        let begin = graph.stretches[to.stretch as usize].end(!leg.forward);
        way.add(graph, to.stretch, begin, to.s);
        Some(way)
    }
}

/// A way between two points on the roads: its points, the road's width at each, the stretches it
/// uses and the nodes it passes.
#[derive(Default)]
pub struct Way {
    pub points: Vec<Vec2>,
    pub widths: Vec<f32>,
    pub stretches: Vec<u32>,
    pub nodes: Vec<u32>,
}

impl Way {
    /// On along `stretch`, from `from` to `to` metres along it.
    fn add(&mut self, graph: &Graph, stretch: u32, from: f32, to: f32) {
        self.stretches.push(stretch);
        let stretch = &graph.stretches[stretch as usize];
        for p in stretch.piece(from, to) {
            if self.points.last() != Some(&p) {
                self.points.push(p);
                self.widths.push(stretch.width);
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Terrain;

    /// The nodes are the roads' ends and the points used twice, as counting them all has it.
    #[test]
    fn nodes_are_where_roads_meet() {
        let terrain = Terrain::baked();
        let mut uses: HashMap<Key, u32> = HashMap::default();
        for road in terrain.roads.iter().filter(|road| road.for_cars()) {
            let mut points: Vec<Vec2> = (0..road.points.len()).map(|i| road.node(i)).collect();
            points.dedup();
            for (i, &p) in points.iter().enumerate() {
                let end = i == 0 || i == points.len() - 1;
                *uses.entry(key(p)).or_default() += if end { 2 } else { 1 };
            }
        }
        let mut building = Building::new(terrain.roads.clone(), None);
        while !building.step() {}
        let shared = uses.iter().filter(|(_, uses)| **uses >= 2);
        let shared: HashSet<Key> = shared.map(|(&key, _)| key).collect();
        assert!(building.nodes == shared);
        assert!(building.maybe.len() * 10 < uses.len(), "few are counted");
        // Every stretch is between two of them, none inside it.
        for stretch in &building.graph.stretches {
            let [first, inner @ .., last] = &stretch.points[..] else {
                panic!("a stretch of {} points", stretch.points.len())
            };
            assert!(shared.contains(&key(*first)) && shared.contains(&key(*last)));
            assert!(!inner.iter().any(|&p| shared.contains(&key(p))));
        }
    }
}
