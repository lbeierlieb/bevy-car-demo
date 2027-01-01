//! The roads as the AI drivers on their way at will know them (`roam`): the graph of a map's
//! roads for cars (`road_graph`), cut where nothing gets through (an event's fence, the map's
//! edge barricades, a fence across a track), with how long a car takes along each of its
//! stretches (`Pace`) and from anywhere to a place (`ToPlace`).
//!
//! A `Net` is made once for a game's ground (`Net::new`), a `Pace` once for a car: both take a
//! while, so off the server's steps. `ToPlace::new` searches the whole net and is asked for off
//! the steps too; asking it how long from here (`ToPlace::from`) costs nothing to speak of.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Arc;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::links::{self, Link};
use super::{Grip, SPACING, TOP_SPEED, Turns, curvatures, smooth, through};
use crate::car::CarSetup;

use crate::physics::G;
use crate::physics::collision::Obstacles;
use crate::physics::engine::Engine;
use crate::road_graph::{Graph, Leg, OnRoad, along_segment};
use crate::terrain::Terrain;

/// A road is looked along for what stands across it every so far (m); there's a way through
/// where a car `WIDE` either side of its middle (m: the widest's, and a little) has `ROOM` (m) to
/// choose its place in, at least on this much either side of the road's middle (`NARROWEST`, m).
/// A cut stretch ends `SHORT_OF` (m) before it.
const LOOK: f32 = 1.0;
const WIDE: f32 = 1.05;
const ROOM: f32 = 0.15;
const NARROWEST: f32 = 0.4;
const SHORT_OF: f32 = 4.0;
/// The segments' grid (m a cell).
const CELL: f32 = 32.0;
/// A road this much higher or lower (m) is another level: a bridge over it.
const LEVEL: f32 = 2.5;
/// The way a stretch leaves its node is measured over this far (m).
const LEAVING: f32 = 8.0;
/// The bends of a stretch are known at points about this far apart (m).
const BENDS: f32 = 2.0 * SPACING;
/// However narrow the roads, a corner between them has this much room (m): its paving, and the
/// verge inside it.
const CORNER: f32 = 1.6;
/// Turning round is reckoned to cost this long (s): on a paved road at least so wide (m), on a
/// narrower one, and on a track's loose ground.
const TURN_ROUND: [f32; 3] = [9.0, 13.0, 45.0];
const TURN_WIDTH: f32 = 5.5;
const LOOSE: f32 = 0.8;
/// Turning onto a one-way road the wrong way costs that much (s): only where there's no other
/// way at all.
const WRONG_WAY: f32 = 600.0;
/// After somebody (`Pace::after`) that's only so long (s), and it goes no faster than this against the
/// traffic (m/s), each metre counting so much more than its time.
const AGAINST: f32 = 4.0;
pub(super) const AGAINST_SPEED: f32 = 17.0;
const AGAINST_MORE: f32 = 1.2;
/// A link is taken at a sharper turn than this (its cosine) from no road and into none; no faster than
/// this over its ground (m/s), and leaves a car's belly so much room (m).
const BACKWARDS: f32 = -0.35;
const OVER_GROUND: f32 = 13.0;
const BELLY: f32 = 0.05;
/// Of the engine's best power, what pulls the car over a run through the gears.
const POWER_SHARE: f32 = 0.65;
/// It gets up any road at this speed (m/s).
const CRAWLS: f32 = 3.0;
/// The air (kg/m³), as the drag counts it.
const AIR: f32 = 1.2;
/// What makes a road hard for a car in a hurry (`Net::hardship`), and how much: narrow (m, the
/// first not, the second all of it), loose, loose and steep (m a metre), bending as it can only just turn.
const NARROW: (f32, f32) = (4.5, 3.0);
const NARROW_COSTS: f32 = 0.2;
const LOOSE_COSTS: f32 = 0.3;
const STEEP: (f32, f32) = (0.06, 0.16);
const STEEP_COSTS: f32 = 0.4;
const TIGHT_COSTS: f32 = 0.2;
/// The speeds along the stretches are carried on from one to the next until none changes by more
/// than this (m/s), in so many rounds at most.
const SETTLED: f32 = 0.5;
const ROUNDS: usize = 12;

/// Out of the first leg into the second.
pub type Turn = (Leg, Leg);

/// The roads of a game's ground.
pub struct Net {
    pub graph: Graph,
    lanes: Vec<Lane>,
    /// The segments (stretch, its first point's number) in each cell.
    cells: HashMap<IVec2, Vec<(u32, u32)>>,
    pub terrain: Terrain,
    /// The short ways over open ground, each way they're taken, and which of those leave each leg
    /// and come onto it (by `leg_index`).
    pub links: Vec<Link>,
    pub takes: Vec<Take>,
    leaving: Vec<Vec<u32>>,
    coming: Vec<Vec<u32>>,
    /// What stands there besides the map's houses, trees and fences: the event's fence.
    pub barriers: Arc<Obstacles>,
}

/// A link taken one way: off this leg into that one, where along their stretches (m).
#[derive(Clone, Copy, Debug)]
pub struct Take {
    pub link: u32,
    pub from: (Leg, f32),
    pub to: (Leg, f32),
    /// The cosines of half the turns into it and out of it, and how wide it is there (m).
    half: [f32; 2],
    width: [f32; 2],
}

/// What the graph doesn't say of a stretch.
struct Lane {
    /// `Road::oneway`.
    oneway: i8,
    /// Its road's width at each of its points (m).
    widths: Vec<f32>,
    /// The grip of its surface (of dry asphalt's).
    hold: f32,
    /// How it bends (1/m), at even distances (`gap`, m) from its first point to its last, once
    /// its corners are rounded within the road.
    bends: Vec<f32>,
    /// How high it is there (m).
    heights: Vec<f32>,
    gap: f32,
    /// The way it leaves its first and its last point (unit).
    leaves: [Vec2; 2],
    /// One gets to it from nearly everywhere, and away again (no way off the map's edge).
    core: bool,
}

/// How a car stands to the road nearest it.
#[derive(Clone, Copy, Debug)]
pub struct Beside {
    pub on: OnRoad,
    /// How far from the road's middle (m), and how wide the road is there (m).
    pub off: f32,
    pub width: f32,
}

impl Net {
    /// The roads for cars on `terrain`, with `barriers` standing on it too; of them only those
    /// `inside` (an event's area; none: all).
    pub fn new(
        terrain: &Terrain,
        barriers: Arc<Obstacles>,
        inside: Option<&dyn Fn(Vec2) -> bool>,
    ) -> Self {
        let whole = Graph::new(&terrain.roads);
        // Where along its road each stretch begins.
        let mut begins = Vec::with_capacity(whole.stretches.len());
        let (mut road, mut walked) = (u32::MAX, 0.0);
        for stretch in &whole.stretches {
            if stretch.road != road {
                (road, walked) = (stretch.road, 0.0);
            }
            begins.push(walked);
            walked += stretch.length();
        }
        let open = |index: u32| {
            let stretch = &whole.stretches[index as usize];
            let road = &terrain.roads[stretch.road as usize];
            let length = stretch.length();
            let count = (length / LOOK).ceil().max(1.0) as usize;
            let mut open: Vec<(f32, f32)> = Vec::new();
            let mut from = Some(0.0f32);
            for i in 0..=count {
                let s = length * i as f32 / count as f32;
                let along = begins[index as usize] + s;
                let point = stretch.point(s);
                let k = road.along.partition_point(|&a| a <= along);
                let height = road.heights[k.clamp(1, road.heights.len()) - 1];
                let free = inside.is_none_or(|inside| inside(point))
                    && passable(
                        (point, stretch.way(s), height),
                        road.width_at(along),
                        [&terrain.obstacles, &barriers],
                    );
                match (free, from) {
                    (true, None) => from = Some((s + SHORT_OF).min(length)),
                    (false, Some(begun)) => {
                        open.push((begun, (s - SHORT_OF).max(0.0)));
                        from = None;
                    }
                    _ => {}
                }
            }
            open.extend(from.map(|begun| (begun, length)));
            open.retain(|(a, b)| b - a > 1.0 || (*a <= 0.0 && *b >= length));
            open
        };
        let (graph, pieces) = whole.cut(open);
        let mut lanes: Vec<Lane> = (graph.stretches.iter().zip(&pieces))
            .map(|(stretch, piece)| {
                let road = &terrain.roads[stretch.road as usize];
                let begin = begins[piece.stretch as usize] + piece.s;
                let widths: Vec<f32> = (stretch.along().iter())
                    .map(|a| road.width_at(begin + a))
                    .collect();
                let length = stretch.length();
                let count = (length / BENDS).round().max(2.0) as usize;
                let gap = length / count as f32;
                let points: Vec<Vec2> =
                    (0..=count).map(|i| stretch.point(i as f32 * gap)).collect();
                let bounds: Vec<f32> = (0..=count)
                    .map(|i| {
                        let width = road.width_at(begin + i as f32 * gap);
                        (width / 2.0 - WIDE).max(0.2)
                    })
                    .collect();
                let bends = curvatures(&smooth(&points, &bounds, false), false);
                let heights = (0..=count)
                    .map(|i| {
                        let along = begin + i as f32 * gap;
                        let last = road.along.len() - 1;
                        let k = road.along.partition_point(|&a| a < along).clamp(1, last);
                        let (a, b) = (road.along[k - 1], road.along[k]);
                        let share = ((along - a) / (b - a).max(1e-3)).clamp(0.0, 1.0);
                        road.heights[k - 1] + (road.heights[k] - road.heights[k - 1]) * share
                    })
                    .collect();
                let reach = LEAVING.min(length);
                let (first, last) = (stretch.point(0.0), stretch.point(length));
                Lane {
                    oneway: road.oneway,
                    widths,
                    hold: road.kind.surface().grip(),
                    bends,
                    heights,
                    gap,
                    leaves: [
                        (stretch.point(reach) - first).normalize_or(Vec2::X),
                        (stretch.point(length - reach) - last).normalize_or(Vec2::X),
                    ],
                    core: false,
                }
            })
            .collect();
        for (lane, core) in lanes.iter_mut().zip(cores(&graph, &terrain.roads)) {
            lane.core = core;
        }
        let mut cells: HashMap<IVec2, Vec<(u32, u32)>> = HashMap::default();
        for (index, stretch) in graph.stretches.iter().enumerate() {
            for (i, pair) in stretch.points.windows(2).enumerate() {
                let (a, b) = (cell(pair[0].min(pair[1])), cell(pair[0].max(pair[1])));
                for z in a.y..=b.y {
                    for x in a.x..=b.x {
                        let list = cells.entry(IVec2::new(x, z)).or_default();
                        list.push((index as u32, i as u32));
                    }
                }
            }
        }
        let legs = 2 * graph.stretches.len();
        let mut net = Self {
            graph,
            lanes,
            cells,
            terrain: terrain.clone(),
            links: Vec::new(),
            takes: Vec::new(),
            leaving: vec![Vec::new(); legs],
            coming: vec![Vec::new(); legs],
            barriers,
        };
        net.links = links::find(&net);
        net.take();
        net
    }

    /// The ways its links are taken.
    fn take(&mut self) {
        for (i, link) in self.links.iter().enumerate() {
            let way = (link.points[1] - link.points[0]).normalize_or(Vec2::X);
            for (from, to, way) in [(0, 1, way), (1, 0, -way)] {
                let (from, to) = (link.ends[from], link.ends[to]);
                for sides in 0..4 {
                    let leg = |on: OnRoad, forward: bool| Leg {
                        stretch: on.stretch,
                        forward,
                    };
                    let (a, b) = (leg(from, sides & 1 == 0), leg(to, sides & 2 == 0));
                    let turns = [self.way(a, from.s).dot(way), self.way(b, to.s).dot(way)];
                    if turns.iter().any(|&turn| turn < BACKWARDS)
                        || self.wrong_way(a)
                        || self.wrong_way(b)
                    {
                        continue;
                    }
                    let k = self.takes.len() as u32;
                    self.takes.push(Take {
                        link: i as u32,
                        from: (a, from.s),
                        to: (b, to.s),
                        width: [from, to].map(|on| self.width(on).min(link.width)),
                        half: turns.map(|turn| ((1.0 + turn) / 2.0).max(0.0).sqrt()),
                    });
                    self.leaving[leg_index(a)].push(k);
                    self.coming[leg_index(b)].push(k);
                }
            }
        }
    }

    /// Where the link of `take` goes: from the road's middle to the other's.
    pub fn over(&self, take: u32) -> [Vec2; 2] {
        let take = &self.takes[take as usize];
        let link = &self.links[take.link as usize];
        let [a, b] = link.points;
        if link.ends[0].stretch == take.from.0.stretch && link.ends[0].s == take.from.1 {
            [a, b]
        } else {
            [b, a]
        }
    }

    /// Whether `leg` is against a one-way road.
    pub fn wrong_way(&self, leg: Leg) -> bool {
        let against = if leg.forward { -1 } else { 1 };
        self.lanes[leg.stretch as usize].oneway == against
    }

    /// Whether one gets to `stretch` from nearly everywhere on the roads, and away again.
    pub fn core(&self, stretch: u32) -> bool {
        self.lanes[stretch as usize].core
    }

    /// The road's width at a point of it (m).
    pub fn width(&self, on: OnRoad) -> f32 {
        let along = self.graph.stretches[on.stretch as usize].along();
        let widths = &self.lanes[on.stretch as usize].widths;
        let i = along
            .partition_point(|&a| a <= on.s)
            .clamp(1, along.len() - 1);
        let t = (on.s - along[i - 1]) / (along[i] - along[i - 1]).max(1e-6);
        widths[i - 1] + (widths[i] - widths[i - 1]) * t.clamp(0.0, 1.0)
    }

    /// How high the road is at a point of it (m).
    pub fn height(&self, on: OnRoad) -> f32 {
        let lane = &self.lanes[on.stretch as usize];
        let at = (on.s / lane.gap).clamp(0.0, (lane.heights.len() - 1) as f32);
        let i = (at as usize).min(lane.heights.len() - 2);
        lane.heights[i] + (lane.heights[i + 1] - lane.heights[i]) * (at - i as f32)
    }

    /// Whether what's at `height` there is on the road there, not on one over or under it.
    pub fn is_at(&self, on: OnRoad, height: f32) -> bool {
        (self.height(on) - height).abs() < LEVEL
    }

    /// Where along its stretch `leg` ends (m).
    pub fn end(&self, leg: Leg) -> f32 {
        if leg.forward {
            self.graph.stretches[leg.stretch as usize].length()
        } else {
            0.0
        }
    }

    pub fn point(&self, on: OnRoad) -> Vec2 {
        self.graph.stretches[on.stretch as usize].point(on.s)
    }

    /// The way `leg` goes at a point of its stretch (unit).
    pub fn way(&self, leg: Leg, s: f32) -> Vec2 {
        let way = self.graph.stretches[leg.stretch as usize].way(s);
        if leg.forward { way } else { -way }
    }

    /// Each stretch within `reach` of `p` (m), where on it is nearest.
    pub fn near(&self, p: Vec2, reach: f32) -> Vec<Beside> {
        let (a, b) = (cell(p - reach), cell(p + reach));
        let mut found: Vec<Beside> = Vec::new();
        let mut best: HashMap<u32, usize> = HashMap::default();
        for z in a.y..=b.y {
            for x in a.x..=b.x {
                for &(index, i) in self.cells.get(&IVec2::new(x, z)).into_iter().flatten() {
                    let stretch = &self.graph.stretches[index as usize];
                    let (a, b) = (stretch.points[i as usize], stretch.points[i as usize + 1]);
                    let t = along_segment(p, a, b);
                    let off = a.lerp(b, t).distance(p);
                    if off > reach {
                        continue;
                    }
                    let along = &stretch.along()[i as usize..];
                    let on = OnRoad {
                        stretch: index,
                        s: along[0] + t * (along[1] - along[0]),
                    };
                    let beside = Beside {
                        on,
                        off,
                        width: 0.0,
                    };
                    match best.get(&index) {
                        Some(&k) if found[k].off <= off => {}
                        Some(&k) => found[k] = beside,
                        None => {
                            best.insert(index, found.len());
                            found.push(beside);
                        }
                    }
                }
            }
        }
        for beside in &mut found {
            beside.width = self.width(beside.on);
        }
        found
    }

    /// The place on the roads nearest `p` that one gets to and away from again.
    pub fn nearest(&self, p: Vec2) -> Option<Beside> {
        // (Rings of cells out from it, until none farther out can have a nearer one.)
        let mut reach = CELL;
        while reach < 1.0e5 {
            let near = (self.near(p, reach).into_iter())
                .filter(|beside| self.core(beside.on.stretch))
                .min_by(|a, b| a.off.total_cmp(&b.off));
            if near.is_some() {
                return near;
            }
            reach *= 2.0;
        }
        None
    }

    /// The legs going on from the end of `leg`, but not back along it.
    pub fn onwards(&self, leg: Leg) -> impl Iterator<Item = Leg> + '_ {
        let node = self.graph.end(leg);
        (self.graph.nodes[node as usize].iter())
            .flat_map(|&stretch| [true, false].map(|forward| Leg { stretch, forward }))
            .filter(move |next| {
                let ends = self.graph.stretches[next.stretch as usize].ends;
                ends[usize::from(!next.forward)] == node && *next != back(leg)
            })
    }

    /// The legs one comes to the beginning of `leg` by, but not back along it.
    fn before(&self, leg: Leg) -> impl Iterator<Item = Leg> + '_ {
        self.onwards(back(leg)).map(back)
    }

    /// The leg going on straightest from the end of `leg`, the right way of one-way roads.
    pub fn straight_on(&self, leg: Leg) -> Option<Leg> {
        (self.onwards(leg))
            .filter(|&next| !self.wrong_way(next))
            .map(|next| (next, self.straight(leg, next)))
            .filter(|&(_, straight)| straight > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(next, _)| next)
    }

    /// How straight `to` goes on from `from` (the cosine of the turn).
    fn straight(&self, from: Leg, to: Leg) -> f32 {
        let came = -self.lanes[from.stretch as usize].leaves[usize::from(from.forward)];
        let goes = self.lanes[to.stretch as usize].leaves[usize::from(!to.forward)];
        came.dot(goes)
    }

    /// The radius a car `half_width` wide (m, half) has room for turning from `from` into `to`,
    /// from the outside of the one by the inside of the corner to the outside of the other (m).
    pub fn turn_radius(&self, from: Leg, to: Leg, half_width: f32) -> f32 {
        let end = |leg: Leg, last: bool| {
            let widths = &self.lanes[leg.stretch as usize].widths;
            if leg.forward == last {
                widths[widths.len() - 1]
            } else {
                widths[0]
            }
        };
        let width = end(from, true).min(end(to, false));
        let room = (width - 2.0 * (half_width + super::LINE_MARGIN)).max(CORNER);
        // (cos(θ/2) of the turn's angle θ.)
        let half = ((1.0 + self.straight(from, to)) / 2.0).max(0.0).sqrt();
        room / (1.0 - half).max(1e-4)
    }

    /// The stretches that lead somewhere: not into dead ends, however branched.
    pub fn leading_on(&self) -> Vec<bool> {
        let mut open: Vec<bool> = self.lanes.iter().map(|lane| lane.core).collect();
        loop {
            // (Each end counts: a road back to its own beginning leads on.)
            let ends = |node: u32| -> usize {
                (self.graph.nodes[node as usize].iter())
                    .filter(|&&i| open[i as usize])
                    .map(|&i| {
                        let ends = self.graph.stretches[i as usize].ends;
                        ends.iter().filter(|&&end| end == node).count()
                    })
                    .sum()
            };
            let shut: Vec<usize> = (0..open.len())
                .filter(|&i| open[i] && self.graph.stretches[i].ends.iter().any(|&e| ends(e) < 2))
                .collect();
            if shut.is_empty() {
                return open;
            }
            for i in shut {
                open[i] = false;
            }
        }
    }

    /// How much road there is behind each leg's end that one only comes back from along the leg
    /// again (m), by `leg_index`: a pocket of the map with one way in. Infinite where there's another
    /// way back. (Of the roads `open`: `Net::leading_on`.)
    pub fn pockets(&self, open: &[bool]) -> Vec<f32> {
        let stretches = &self.graph.stretches;
        let mut behind = vec![f32::INFINITY; 2 * stretches.len()];
        // Bridges by a search in depth: when each junction was found, the earliest found that its
        // tree leads back to, and how much road its tree has.
        let nodes = self.graph.nodes.len();
        let (mut found, mut low) = (vec![u32::MAX; nodes], vec![u32::MAX; nodes]);
        let mut road = vec![0.0f32; nodes];
        let mut time = 0;
        for root in 0..nodes {
            if found[root] != u32::MAX {
                continue;
            }
            // (A junction, the stretch it's come to by, and which of its stretches is next.)
            let mut stack: Vec<(usize, u32, usize)> = vec![(root, u32::MAX, 0)];
            let mut bridges: Vec<(u32, usize)> = Vec::new();
            (found[root], low[root]) = (time, time);
            time += 1;
            while let Some(&mut (node, by, ref mut next)) = stack.last_mut() {
                if let Some(&i) = self.graph.nodes[node].get(*next) {
                    *next += 1;
                    if i == by || !open[i as usize] {
                        continue;
                    }
                    let ends = stretches[i as usize].ends.map(|end| end as usize);
                    let to = if ends[0] == node { ends[1] } else { ends[0] };
                    if found[to] == u32::MAX {
                        (found[to], low[to]) = (time, time);
                        time += 1;
                        stack.push((to, i, 0));
                    } else {
                        low[node] = low[node].min(found[to]);
                        // (Once for both its ends.)
                        if found[to] < found[node] || to == node {
                            road[node] += stretches[i as usize].length();
                        }
                    }
                    continue;
                }
                stack.pop();
                let Some(&(parent, ..)) = stack.last() else {
                    continue;
                };
                low[parent] = low[parent].min(low[node]);
                if low[node] > found[parent] {
                    bridges.push((by, node));
                }
                road[parent] += road[node] + stretches[by as usize].length();
            }
            for (i, node) in bridges {
                let stretch = &stretches[i as usize];
                let forward = stretch.ends[1] as usize == node;
                let into = leg_index(Leg {
                    stretch: i,
                    forward,
                });
                let back = leg_index(Leg {
                    stretch: i,
                    forward: !forward,
                });
                behind[into] = road[node];
                behind[back] = road[root] - road[node] - stretch.length();
            }
        }
        behind
    }

    /// How much road the smallest pocket (`Net::pockets`, of those `small` enough) has that each
    /// stretch is in (m; infinite: in none).
    pub fn enclosed(&self, open: &[bool], behind: &[f32], small: impl Fn(f32) -> bool) -> Vec<f32> {
        let mut enclosed = vec![f32::INFINITY; self.graph.stretches.len()];
        for (i, &road) in behind.iter().enumerate() {
            if !small(road) {
                continue;
            }
            let into = leg_of(i);
            let mut stack = vec![into];
            enclosed[into.stretch as usize] = enclosed[into.stretch as usize].min(road);
            while let Some(leg) = stack.pop() {
                for next in self.onwards(leg) {
                    let in_it = &mut enclosed[next.stretch as usize];
                    // (Not back out by the way in, nor twice.)
                    if next.stretch != into.stretch && open[next.stretch as usize] && road < *in_it
                    {
                        *in_it = road;
                        stack.push(next);
                        stack.push(back(next));
                    }
                }
            }
        }
        enclosed
    }

    /// How long turning round at the end of `leg` is reckoned to take (s).
    pub fn turning_round(&self, leg: Leg) -> f32 {
        let lane = &self.lanes[leg.stretch as usize];
        let end = if leg.forward {
            lane.widths.len() - 1
        } else {
            0
        };
        if lane.hold < LOOSE {
            TURN_ROUND[2]
        } else {
            TURN_ROUND[usize::from(lane.widths[end] < TURN_WIDTH)]
        }
    }

    /// How often a car in a hurry comes to grief on `leg` (0 to 1): on narrow, loose and steep
    /// roads, and where they bend about as tight as it turns at all (`tightest`, 1/m).
    pub fn hardship(&self, leg: Leg, tightest: f32) -> f32 {
        let lane = &self.lanes[leg.stretch as usize];
        let share = |from: f32, to: f32, value: f32| ((value - from) / (to - from)).clamp(0.0, 1.0);
        let least = lane.widths.iter().copied().fold(f32::INFINITY, f32::min);
        let bend = (lane.bends.iter()).map(|b| b.abs()).fold(0.0, f32::max);
        let steep = (lane.heights.windows(2))
            .map(|pair| (pair[1] - pair[0]).abs() / lane.gap)
            .fold(0.0, f32::max);
        let loose = if lane.hold < LOOSE { 1.0 } else { 0.0 };
        let narrow = NARROW_COSTS * share(NARROW.0, NARROW.1, least);
        let ground = loose * (LOOSE_COSTS + STEEP_COSTS * share(STEEP.0, STEEP.1, steep));
        let tight = TIGHT_COSTS * share(0.6, 1.0, bend / tightest);
        (narrow + ground + tight).min(0.9)
    }

    /// How many bytes it holds, about (without the terrain it shares).
    pub fn memory(&self) -> usize {
        let stretches: usize = (self.graph.stretches.iter().zip(&self.lanes))
            .map(|(stretch, lane)| {
                stretch.points.len() * 16
                    + lane.bends.len() * 8
                    + std::mem::size_of::<crate::road_graph::Stretch>()
                    + std::mem::size_of::<Lane>()
                    + 16
            })
            .sum();
        let cells: usize = self
            .cells
            .values()
            .map(|list| list.capacity() * 8 + 32)
            .sum();
        stretches + cells + self.graph.nodes.len() * 24
    }
}

/// The same stretch driven the other way.
pub fn back(leg: Leg) -> Leg {
    Leg {
        forward: !leg.forward,
        ..leg
    }
}

fn cell(p: Vec2) -> IVec2 {
    (p / CELL).floor().as_ivec2()
}

/// Whether a car gets through where the road (its middle, the way it goes and its height
/// there, and its `width`) has these obstacles.
fn passable(
    (point, way, height): (Vec2, Vec2, f32),
    width: f32,
    obstacles: [&Obstacles; 2],
) -> bool {
    let normal = Vec2::new(way.y, -way.x);
    let side = (width / 2.0 - WIDE).max(NARROWEST);
    let mut shut: Vec<(f32, f32)> = Vec::new();
    for obstacles in obstacles {
        obstacles.each_near(point, side + WIDE + 0.5, |o| {
            if o.bottom < height + 1.5 && o.top > height + 0.3 {
                let shape = (o.center, Vec2::from_angle(o.angle), o.half);
                shut.extend(through(shape, WIDE, point, normal));
            }
        });
    }
    shut.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut from = -side;
    for (a, b) in shut {
        if a - from >= ROOM {
            return true;
        }
        from = from.max(b);
    }
    side - from >= ROOM
}

/// The stretches one gets to from nearly everywhere and away from again: those of the most legs
/// that all lead to each other, the right way of one-way roads and turning round on others.
fn cores(graph: &Graph, roads: &[crate::terrain::Road]) -> Vec<bool> {
    let n = graph.stretches.len();
    // (A two-way stretch is one thing to be on: one turns round on it.)
    let leaves = |i: usize, against: bool| {
        let stretch = &graph.stretches[i];
        let oneway = roads[stretch.road as usize].oneway;
        [(true, 1usize), (false, 0)]
            .into_iter()
            .filter(move |&(forward, _)| oneway == 0 || (oneway > 0) == (forward != against))
            .map(move |(_, end)| stretch.ends[end])
    };
    // From `at` into `next` over `node`: `next` may be entered there (or left, going against).
    let enters = |next: usize, node: u32, against: bool| {
        let stretch = &graph.stretches[next];
        match roads[stretch.road as usize].oneway {
            0 => true,
            oneway => stretch.ends[usize::from((oneway > 0) == against)] == node,
        }
    };
    let reach = |from: usize, against: bool| {
        let mut seen = vec![false; n];
        seen[from] = true;
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            for node in leaves(i, against) {
                for &next in &graph.nodes[node as usize] {
                    if !seen[next as usize] && enters(next as usize, node, against) {
                        seen[next as usize] = true;
                        stack.push(next as usize);
                    }
                }
            }
        }
        seen
    };
    let mut best = vec![false; n];
    let mut most = 0;
    let mut tried = vec![false; n];
    for i in 0..n {
        if tried[i] {
            continue;
        }
        let (on, to) = (reach(i, false), reach(i, true));
        let both: Vec<bool> = on.iter().zip(&to).map(|(a, b)| *a && *b).collect();
        let count = both.iter().filter(|b| **b).count();
        for (tried, both) in tried.iter_mut().zip(&both) {
            *tried |= both;
        }
        tried[i] = true;
        if count > most {
            (best, most) = (both, count);
        }
        if most * 2 > n {
            break;
        }
    }
    best
}

/// What a car needs and does on the roads, and how long it takes along each of them.
#[derive(Clone)]
pub struct Pace {
    /// What its tires do on dry asphalt, at the driver's skill, on roads as wet as they are.
    pub grip: Grip,
    pub turns: Turns,
    /// Its engine's power for its weight (W/kg).
    pub power: f32,
    /// Its middle ahead of its rear axle (m).
    pub middle: f32,
    /// How long each stretch takes against its points and along them, at the speeds one comes to
    /// it (s), and the speeds at its beginning and its end so (m/s).
    times: Vec<[f32; 2]>,
    ends: Vec<[(f32, f32); 2]>,
    /// How long each way of taking a link takes (`Net::takes`, s; infinite: not with this car).
    takes: Arc<Vec<f32>>,
    /// It's after somebody: it takes links and goes against one-way roads where that's quicker.
    after: bool,
}

impl Pace {
    /// For a car built as `setup`, driven with `skill` on roads `wet` as they are.
    pub fn new(net: &Net, setup: &CarSetup, skill: f32, wet: f32) -> Self {
        let grip = Grip::of(setup).wet(setup, wet).times(skill);
        let turns = Turns::of(setup);
        let mass = 2.0 * (setup.corner_mass(true) + setup.corner_mass(false));
        let pull = Pull {
            power: POWER_SHARE * power(setup) / mass,
            drag: AIR / 2.0 * setup.drag_area / mass,
        };
        let n = net.graph.stretches.len();
        let mut pace = Self {
            grip,
            turns,
            power: pull.power,
            middle: setup.rear_z,
            times: vec![[0.0; 2]; n],
            ends: vec![[(0.0, 0.0); 2]; n],
            takes: Arc::default(),
            after: false,
        };
        // Carried on from stretch to stretch: how fast one comes to each at best.
        let mut speeds = Vec::new();
        // (What each was come to at the last time: at the same again nothing changes.)
        let mut came = vec![[f32::NAN; 2]; n];
        for round in 0..ROUNDS {
            let mut most = 0.0f32;
            // (There and back, so a road's stretches in a row take one round either way.)
            for k in 0..n {
                let i = if round % 2 == 0 { k } else { n - 1 - k };
                for forward in [false, true] {
                    let leg = Leg {
                        stretch: i as u32,
                        forward,
                    };
                    let coming = (net.before(leg))
                        .map(|from| {
                            let end = pace.ends[from.stretch as usize][usize::from(from.forward)].1;
                            end.min(pace.turning(net, from, leg))
                        })
                        .fold(0.0, f32::max);
                    let last = &mut came[i][usize::from(forward)];
                    if *last == coming {
                        continue;
                    }
                    *last = coming;
                    let (time, ends) = pace.along(net, leg, coming, &pull, &mut speeds);
                    let was = &mut pace.ends[i][usize::from(forward)];
                    most = most.max((was.1 - ends.1).abs()).max((was.0 - ends.0).abs());
                    *was = ends;
                    pace.times[i][usize::from(forward)] = time;
                }
            }
            if most < SETTLED {
                break;
            }
        }
        let belly = super::manoeuvre::belly(setup);
        pace.takes = Arc::new(
            (net.takes.iter())
                .map(|take| pace.takes(net, take, belly))
                .collect(),
        );
        pace
    }

    /// The same car after somebody: it takes the links, and goes against one-way roads where that's
    /// quicker.
    pub fn after(&self) -> Self {
        self.is(true)
    }

    pub fn is(&self, after: bool) -> Self {
        Self {
            after,
            ..self.clone()
        }
    }

    pub fn is_after(&self) -> bool {
        self.after
    }

    /// The same without the links that go from a leg into another as one of `turns` does; none if
    /// there's none such.
    pub fn without_links(&self, net: &Net, turns: &[Turn]) -> Option<Self> {
        let shut = |k: &usize| {
            let take = &net.takes[*k];
            self.takes[*k].is_finite() && turns.contains(&(take.from.0, take.to.0))
        };
        let shut: Vec<usize> = (0..net.takes.len()).filter(shut).collect();
        if shut.is_empty() {
            return None;
        }
        let mut takes = self.takes.to_vec();
        shut.into_iter().for_each(|k| takes[k] = f32::INFINITY);
        Some(Self {
            takes: Arc::new(takes),
            ..self.clone()
        })
    }

    /// How long a way of `Net::takes` takes over what its roads do (s; infinite: not with this car).
    #[cfg(test)]
    pub fn takes_link(&self, take: u32) -> f32 {
        self.takes[take as usize]
    }

    /// How long `take` takes a car whose belly is so high (m), over what its roads do (s).
    fn takes(&self, net: &Net, take: &Take, belly: f32) -> f32 {
        let link = &net.links[take.link as usize];
        if link.hump > belly - BELLY {
            return f32::INFINITY;
        }
        let turns = self.turns_over(link, take);
        if turns
            .iter()
            .any(|(r, _)| r * self.turns.tightest < TIGHTEST)
        {
            return f32::INFINITY;
        }
        let v = turns.map(|(_, v)| v.min(OVER_GROUND));
        let on = |(leg, _): (Leg, f32)| {
            let length = net.graph.stretches[leg.stretch as usize].length();
            length / self.times[leg.stretch as usize][usize::from(leg.forward)].max(0.1)
        };
        let lost = |u: f32, v: f32, rate: f32| {
            let v = v.min(u);
            (u - v) * (u - v) / (2.0 * u.max(1.0) * rate)
        };
        link.length / v[0].min(v[1]).max(2.0)
            + lost(on(take.from), v[0], self.grip.braking * link.hold)
            + lost(on(take.to), v[1], self.grip.accel / 1.5)
    }

    /// The turns onto a link and off it: each one's radius (m) and how fast it's taken (m/s).
    pub fn over(&self, net: &Net, take: u32) -> [(f32, f32); 2] {
        let take = &net.takes[take as usize];
        self.turns_over(&net.links[take.link as usize], take)
    }

    fn turns_over(&self, link: &Link, take: &Take) -> [(f32, f32); 2] {
        // (As the turns from road into road, `Net::turn_radius`.)
        [0, 1].map(|k| {
            let room = take.width[k] - 2.0 * (self.turns.half_width + super::LINE_MARGIN);
            let radius = room.max(CORNER) / (1.0 - take.half[k]).max(1e-4);
            (radius, (self.grip.lateral * link.hold * radius).sqrt())
        })
    }

    /// The links that leave `leg` from `s` on, for this car: which way of `Net::takes`, how far on (m)
    /// and how long each takes (s).
    fn leaving<'a>(
        &'a self,
        net: &'a Net,
        leg: Leg,
        s: f32,
    ) -> impl Iterator<Item = (u32, f32, f32)> + 'a {
        let list: &[u32] = if self.after {
            &net.leaving[leg_index(leg)]
        } else {
            &[]
        };
        (list.iter())
            .map(move |&k| {
                let at = net.takes[k as usize].from.1;
                let ahead = if leg.forward { at - s } else { s - at };
                (k, ahead, self.takes[k as usize])
            })
            .filter(|(_, ahead, time)| *ahead >= 0.0 && time.is_finite())
    }

    /// The same with each of `legs` taking so much longer (s): something blocks it.
    pub fn without(&self, legs: impl Iterator<Item = (Leg, f32)>) -> Self {
        let mut pace = self.clone();
        for (leg, more) in legs {
            pace.times[leg.stretch as usize][usize::from(leg.forward)] += more;
        }
        pace
    }

    /// How long `leg` takes, come to at `coming` (m/s), and the speeds at its beginning and its
    /// end.
    fn along(
        &self,
        net: &Net,
        leg: Leg,
        coming: f32,
        pull: &Pull,
        speeds: &mut Vec<f32>,
    ) -> (f32, (f32, f32)) {
        let lane = &net.lanes[leg.stretch as usize];
        let n = lane.bends.len();
        let grip = self.grip;
        let index = |i: usize| if leg.forward { i } else { n - 1 - i };
        // How steeply it climbs from the point before (m a metre).
        let climb = |i: usize| (lane.heights[index(i)] - lane.heights[index(i - 1)]) / lane.gap;
        speeds.clear();
        speeds.extend((0..n).map(|i| {
            let i = index(i);
            (grip.lateral * lane.hold / lane.bends[i].abs().max(1e-6))
                .sqrt()
                .min(TOP_SPEED)
        }));
        for i in (0..n - 1).rev() {
            let braking = (grip.braking * lane.hold + G * climb(i + 1)).max(1.0);
            let braking = 2.0 * braking * lane.gap;
            speeds[i] = speeds[i].min((speeds[i + 1] * speeds[i + 1] + braking).sqrt());
        }
        speeds[0] = speeds[0].min(coming.max(3.0));
        let mut time = 0.0;
        for i in 1..n {
            let v = speeds[i - 1];
            let pulling = pull.at(v).min(grip.accel * lane.hold);
            let pulling = pulling - G * climb(i);
            // (Up the steepest it still crawls.)
            let fastest = (v * v + 2.0 * pulling * lane.gap)
                .max(CRAWLS * CRAWLS)
                .sqrt();
            speeds[i] = speeds[i].min(fastest);
            time += lane.gap / ((v + speeds[i]) / 2.0).max(1.0);
        }
        (time, (speeds[0], speeds[n - 1]))
    }

    /// The most speed for the turn from `from` into `to` (m/s).
    pub fn turning(&self, net: &Net, from: Leg, to: Leg) -> f32 {
        let hold = (net.lanes[from.stretch as usize].hold).min(net.lanes[to.stretch as usize].hold);
        let radius = net.turn_radius(from, to, self.turns.half_width);
        (self.grip.lateral * hold * radius).sqrt()
    }

    /// Whether its lock turns from `from` into `to`; else it's a turning round there.
    pub fn turns_into(&self, net: &Net, from: Leg, to: Leg) -> bool {
        to != back(from)
            && net.turn_radius(from, to, self.turns.half_width) * self.turns.tightest > TIGHTEST
    }

    /// What going on from `from` into `to` costs over what each takes by itself (s): slowing
    /// down for the turn and getting back up to speed.
    pub fn turn_time(&self, net: &Net, from: Leg, to: Leg) -> f32 {
        let wrong = if net.wrong_way(to) && !net.wrong_way(from) {
            if self.after { AGAINST } else { WRONG_WAY }
        } else {
            0.0
        };
        if !self.turns_into(net, from, to) {
            return wrong + net.turning_round(from) + self.losing(from, to, 0.0);
        }
        wrong + self.losing(from, to, self.turning(net, from, to))
    }

    /// Slowing down to `v` (m/s) between `from` and `to` costs this long (s).
    fn losing(&self, from: Leg, to: Leg, v: f32) -> f32 {
        let a = self.ends[from.stretch as usize][usize::from(from.forward)].1;
        let b = self.ends[to.stretch as usize][usize::from(to.forward)].0;
        let lost = |u: f32, rate: f32| {
            let v = v.min(u);
            (u - v) * (u - v) / (2.0 * u.max(1.0) * rate)
        };
        lost(a, self.grip.braking) + lost(b, self.grip.accel / 2.0)
    }

    /// How long `metres` of `leg` take, of what the whole of it does (s).
    pub(super) fn part(&self, net: &Net, leg: Leg, metres: f32) -> f32 {
        let whole = self.times[leg.stretch as usize][usize::from(leg.forward)];
        let time = whole * metres / net.graph.stretches[leg.stretch as usize].length();
        if net.wrong_way(leg) && self.after {
            time.max(metres / AGAINST_SPEED) * AGAINST_MORE
        } else if net.wrong_way(leg) {
            time * 10.0
        } else {
            time
        }
    }

    /// How long this car takes along `legs`, one after the other, the first from `from` and the
    /// last as far as `to` (m along their stretches), coming at speed (s).
    pub fn time_along(&self, net: &Net, legs: &[Leg], from: f32, to: f32) -> f32 {
        let last = legs.len().saturating_sub(1);
        let mut time = 0.0;
        for (i, &leg) in legs.iter().enumerate() {
            let length = net.graph.stretches[leg.stretch as usize].length();
            let begin = match (i, leg.forward) {
                (0, _) => from,
                (_, true) => 0.0,
                (_, false) => length,
            };
            let end = match (i == last, leg.forward) {
                (true, _) => to,
                (_, true) => length,
                (_, false) => 0.0,
            };
            time += self.part(net, leg, (end - begin).abs());
            if i < last {
                time += self.turn_time(net, leg, legs[i + 1]);
            }
        }
        time
    }
}

/// A turn whose room is less than this share of what the car's lock needs is a turning round.
const TIGHTEST: f32 = 0.75;

/// How a car pulls: its power for its weight (W/kg), and the air's drag (1/m).
struct Pull {
    power: f32,
    drag: f32,
}

impl Pull {
    /// At `v` (m/s), m/s².
    fn at(&self, v: f32) -> f32 {
        self.power / v.max(3.0) - self.drag * v * v - crate::physics::tire::ROLLING * G
    }
}

/// The most power a car's engine makes flat out (W).
fn power(setup: &CarSetup) -> f32 {
    /// Tried at so many speeds, each held for so long (s).
    const SPEEDS: usize = 8;
    const HELD: f32 = 1.5;
    const STEP: f32 = 1.0 / 60.0;
    let build = &setup.engine.build;
    let top = build.ecu.rev_limit;
    (1..=SPEEDS)
        .map(|i| {
            let rpm = top * (0.4 + 0.58 * i as f32 / SPEEDS as f32);
            let mut engine = Engine::default();
            for _ in 0..(HELD / STEP) as usize {
                engine.step(build, 1.0, rpm, true, STEP);
            }
            engine.torque(build, rpm) * rpm * std::f32::consts::TAU / 60.0
        })
        .fold(1.0e3, f32::max)
}

/// Where a place is come to from the roads: from this point of one, this much farther (s), along
/// these points off it (from the road's middle to the place; none: it's on the road).
#[derive(Clone, Debug)]
pub struct Entry {
    pub on: OnRoad,
    pub extra: f32,
    pub apron: Vec<Vec2>,
}

/// How long a car takes to a place from anywhere on the roads, and which way.
pub struct ToPlace {
    pub at: Vec2,
    pub entries: Vec<Entry>,
    /// From the beginning of each leg, and from its end on (s), by `leg_index`.
    from_start: Vec<f32>,
    from_end: Vec<f32>,
    /// From where each link is taken, by `Net::takes`.
    by_link: Vec<f32>,
}

pub(super) fn leg_index(leg: Leg) -> usize {
    2 * leg.stretch as usize + usize::from(leg.forward)
}

fn leg_of(i: usize) -> Leg {
    Leg {
        stretch: (i / 2) as u32,
        forward: i % 2 == 1,
    }
}

#[derive(PartialEq)]
struct Queued(f32, u32);

impl Eq for Queued {}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> Ordering {
        (other.0.total_cmp(&self.0)).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl ToPlace {
    /// To `at`, come to by `entries`.
    pub fn new(net: &Net, pace: &Pace, at: Vec2, entries: Vec<Entry>) -> Self {
        let legs = 2 * net.graph.stretches.len();
        let mut to = Self {
            at,
            entries,
            from_start: vec![f32::INFINITY; legs],
            from_end: vec![f32::INFINITY; legs],
            by_link: vec![f32::INFINITY; net.takes.len()],
        };
        let mut queue = BinaryHeap::new();
        for entry in to.entries.clone() {
            for forward in [false, true] {
                let leg = Leg {
                    stretch: entry.on.stretch,
                    forward,
                };
                let length = net.graph.stretches[leg.stretch as usize].length();
                let metres = if forward {
                    entry.on.s
                } else {
                    length - entry.on.s
                };
                let time = pace.part(net, leg, metres) + entry.extra;
                let i = leg_index(leg);
                if time < to.from_start[i] {
                    to.from_start[i] = time;
                    queue.push(Queued(time, i as u32));
                }
                to.by_links(net, pace, &mut queue, (leg, entry.on.s, entry.extra));
            }
        }
        to.search(net, pace, queue);
        to
    }

    /// Onto the way along `legs` where that's soonest at its end: from standing it may come out on a later one of them.
    pub fn onto(net: &Net, pace: &Pace, legs: &[Leg]) -> Self {
        let leg = legs[0];
        let mut to = Self::new(
            net,
            pace,
            net.point(OnRoad {
                stretch: leg.stretch,
                s: 0.0,
            }),
            Vec::new(),
        );
        let mut queue = BinaryHeap::new();
        let mut end = 0.0;
        for (k, &leg) in legs.iter().enumerate().rev() {
            if let Some(&next) = legs.get(k + 1) {
                end = to.from_start[leg_index(next)] + pace.turn_time(net, leg, next);
            }
            let i = leg_index(leg);
            to.from_end[i] = end;
            to.from_start[i] =
                end + pace.part(net, leg, net.graph.stretches[leg.stretch as usize].length());
            queue.push(Queued(to.from_start[i], i as u32));
            to.by_links(net, pace, &mut queue, (leg, net.end(leg), end));
        }
        to.search(net, pace, queue);
        to
    }

    /// From where the `queue` has it on, to all the roads.
    fn search(&mut self, net: &Net, pace: &Pace, mut queue: BinaryHeap<Queued>) {
        let to = self;
        let legs = to.from_start.len() as u32;
        while let Some(Queued(time, i)) = queue.pop() {
            // (By a link: from where it's taken, back along that leg.)
            if let Some(k) = i.checked_sub(legs) {
                if time > to.by_link[k as usize] {
                    continue;
                }
                let (leg, s) = net.takes[k as usize].from;
                let start = time + pace.part(net, leg, (s - net.end(back(leg))).abs());
                if start < to.from_start[leg_index(leg)] {
                    to.from_start[leg_index(leg)] = start;
                    queue.push(Queued(start, leg_index(leg) as u32));
                }
                to.by_links(net, pace, &mut queue, (leg, s, time));
                continue;
            }
            if time > to.from_start[i as usize] {
                continue;
            }
            let leg = leg_of(i as usize);
            for from in net.before(leg).chain([back(leg)]) {
                let end = time + pace.turn_time(net, from, leg);
                let k = leg_index(from);
                if end >= to.from_end[k] {
                    continue;
                }
                to.from_end[k] = end;
                let length = net.graph.stretches[from.stretch as usize].length();
                let start = end + pace.part(net, from, length);
                if start < to.from_start[k] {
                    to.from_start[k] = start;
                    queue.push(Queued(start, k as u32));
                }
                to.by_links(net, pace, &mut queue, (from, net.end(from), end));
            }
        }
    }

    /// The links that come onto `leg` before `s` along its stretch, from where it takes `time` (s).
    fn by_links(
        &mut self,
        net: &Net,
        pace: &Pace,
        queue: &mut BinaryHeap<Queued>,
        (leg, s, time): (Leg, f32, f32),
    ) {
        if !pace.after {
            return;
        }
        for &k in &net.coming[leg_index(leg)] {
            let on = net.takes[k as usize].to.1;
            let ahead = if leg.forward { s - on } else { on - s };
            if ahead < 0.0 {
                continue;
            }
            let time = time + pace.part(net, leg, ahead) + pace.takes[k as usize];
            if time < self.by_link[k as usize] {
                self.by_link[k as usize] = time;
                queue.push(Queued(time, self.from_start.len() as u32 + k));
            }
        }
    }

    /// The link to take ahead of `s` on `leg`, if that's quicker than any other way on.
    pub fn link(&self, net: &Net, pace: &Pace, leg: Leg, s: f32) -> Option<u32> {
        let (k, time) = self.linked(net, pace, leg, s)?;
        (time <= self.from(net, pace, leg, s)).then_some(k)
    }

    fn linked(&self, net: &Net, pace: &Pace, leg: Leg, s: f32) -> Option<(u32, f32)> {
        (pace.leaving(net, leg, s))
            .map(|(k, ahead, _)| (k, pace.part(net, leg, ahead) + self.by_link[k as usize]))
            .filter(|(_, time)| time.is_finite())
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The place itself; none if it's to a leg (`onto`).
    pub fn place(&self) -> Option<Vec2> {
        (!self.entries.is_empty()).then_some(self.at)
    }

    /// Straight on along `leg` from `s` (m along its stretch) to the place: by which entry, and
    /// how long it takes (s).
    pub fn straight(&self, net: &Net, pace: &Pace, leg: Leg, s: f32) -> Option<(usize, f32)> {
        (self.entries.iter().enumerate())
            .filter(|(_, entry)| {
                let ahead = if leg.forward {
                    entry.on.s - s
                } else {
                    s - entry.on.s
                };
                entry.on.stretch == leg.stretch && ahead >= 0.0
            })
            .map(|(k, entry)| (k, pace.part(net, leg, (entry.on.s - s).abs()) + entry.extra))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// How long it takes from `s` metres along the stretch of `leg`, going its way at speed
    /// (s; infinite: there's no way).
    pub fn from(&self, net: &Net, pace: &Pace, leg: Leg, s: f32) -> f32 {
        let length = net.graph.stretches[leg.stretch as usize].length();
        let rest = if leg.forward { length - s } else { s };
        let on = pace.part(net, leg, rest) + self.from_end[leg_index(leg)];
        let straight = self.straight(net, pace, leg, s);
        let on = straight.map_or(on, |(_, time)| time.min(on));
        (self.linked(net, pace, leg, s)).map_or(on, |(_, time)| time.min(on))
    }

    /// The leg to go on by from the end of `leg` (`back(leg)`: turning round there), but none of
    /// those `not` wanted after it.
    pub fn next(&self, net: &Net, pace: &Pace, leg: Leg, not: &[Turn]) -> Option<Leg> {
        (net.onwards(leg).chain([back(leg)]))
            .filter(|&next| !not.contains(&(leg, next)))
            .map(|next| {
                let time = self.from_start[leg_index(next)] + pace.turn_time(net, leg, next);
                (next, time)
            })
            .filter(|(_, time)| time.is_finite())
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(next, _)| next)
    }
}

/// Where a car is on the roads: going this way, so far along the stretch (m), after so long (s:
/// what it takes to get there, or to turn round).
pub type Begin = (Leg, f32, f32);

/// How soon a car is everywhere on the roads from where it is, and which way (`ToPlace` the other
/// way round).
pub struct Reach {
    begins: Vec<Begin>,
    /// At the beginning of each leg and at its end (s), by `leg_index`; and by which leg.
    at_start: Vec<f32>,
    at_end: Vec<f32>,
    by: Vec<Option<u32>>,
    /// When it's come over each link (s; by `Net::takes`), if it takes them (`Pace::after`).
    over: Vec<f32>,
}

impl Reach {
    /// From `begins`, along no leg that `keep` (told when it'd be at its end) doesn't want.
    pub fn new(
        net: &Net,
        pace: &Pace,
        begins: Vec<Begin>,
        keep: impl Fn(Leg, f32) -> bool,
    ) -> Self {
        let legs = 2 * net.graph.stretches.len();
        let mut reach = Self {
            begins,
            at_start: vec![f32::INFINITY; legs],
            at_end: vec![f32::INFINITY; legs],
            by: vec![None; legs],
            over: vec![f32::INFINITY; if pace.after { net.takes.len() } else { 0 }],
        };
        let length = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
        let mut queue = BinaryHeap::new();
        for &(leg, s, time) in &reach.begins {
            let rest = if leg.forward { length(leg) - s } else { s };
            let (i, end) = (leg_index(leg), time + pace.part(net, leg, rest));
            if end < reach.at_end[i] && keep(leg, end) {
                reach.at_end[i] = end;
                queue.push(Queued(end, i as u32));
            }
        }
        for (leg, s, time) in reach.begins.clone() {
            reach.takes(net, pace, &mut queue, (leg, s, time), &keep);
        }
        while let Some(Queued(time, i)) = queue.pop() {
            if let Some(k) = i.checked_sub(legs as u32) {
                if time > reach.over[k as usize] {
                    continue;
                }
                let (leg, s) = net.takes[k as usize].to;
                let end = time + pace.part(net, leg, (net.end(leg) - s).abs());
                let into = leg_index(leg);
                if end < reach.at_end[into] && keep(leg, end) {
                    reach.at_end[into] = end;
                    reach.by[into] = Some(leg_index(net.takes[k as usize].from.0) as u32);
                    queue.push(Queued(end, into as u32));
                }
                reach.takes(net, pace, &mut queue, (leg, s, time), &keep);
                continue;
            }
            if time > reach.at_end[i as usize] {
                continue;
            }
            let leg = leg_of(i as usize);
            for next in net.onwards(leg).chain([back(leg)]) {
                let start = time + pace.turn_time(net, leg, next);
                let k = leg_index(next);
                if start >= reach.at_start[k] {
                    continue;
                }
                let end = start + pace.part(net, next, length(next));
                if !keep(next, end) {
                    continue;
                }
                reach.at_start[k] = start;
                let from = net.end(back(next));
                reach.takes(net, pace, &mut queue, (next, from, start), &keep);
                if end < reach.at_end[k] {
                    reach.at_end[k] = end;
                    reach.by[k] = Some(i);
                    queue.push(Queued(end, k as u32));
                }
            }
        }
        reach
    }

    /// The links it takes going along a leg from there at that time.
    fn takes(
        &mut self,
        net: &Net,
        pace: &Pace,
        queue: &mut BinaryHeap<Queued>,
        (leg, s, time): Begin,
        keep: &impl Fn(Leg, f32) -> bool,
    ) {
        for (k, ahead, takes) in pace.leaving(net, leg, s) {
            let over = time + pace.part(net, leg, ahead) + takes;
            if over < self.over[k as usize] && keep(net.takes[k as usize].to.0, over) {
                self.over[k as usize] = over;
                queue.push(Queued(over, self.at_end.len() as u32 + k));
            }
        }
    }

    /// The legs it gets to the end of, and when (s).
    pub fn ends(&self) -> impl Iterator<Item = (Leg, f32)> + '_ {
        (self.at_end.iter().enumerate())
            .filter(|(_, time)| time.is_finite())
            .map(|(i, &time)| (leg_of(i), time))
    }

    /// When it's at the end of `leg` (s; infinite: never).
    pub fn end(&self, leg: Leg) -> f32 {
        self.at_end[leg_index(leg)]
    }

    /// The legs to the end of `leg` from where it is.
    pub fn way(&self, leg: Leg) -> Vec<Leg> {
        let mut way = vec![leg];
        let mut i = leg_index(leg);
        // (Never round in a circle: each is later than the one it's come to by.)
        while let Some(by) = self.by[i] {
            i = by as usize;
            way.push(leg_of(i));
        }
        way.reverse();
        way
    }

    /// When it's at a point of the roads (s; infinite: never).
    pub fn at(&self, net: &Net, pace: &Pace, on: OnRoad) -> f32 {
        let length = net.graph.stretches[on.stretch as usize].length();
        let mut best = f32::INFINITY;
        for forward in [false, true] {
            let leg = Leg {
                stretch: on.stretch,
                forward,
            };
            let metres = if forward { on.s } else { length - on.s };
            best = best.min(self.at_start[leg_index(leg)] + pace.part(net, leg, metres));
        }
        for &(leg, s, time) in &self.begins {
            let ahead = if leg.forward { on.s - s } else { s - on.s };
            if leg.stretch == on.stretch && ahead >= 0.0 {
                best = best.min(time + pace.part(net, leg, ahead));
            }
        }
        if !self.over.is_empty() {
            for forward in [false, true] {
                let leg = Leg {
                    stretch: on.stretch,
                    forward,
                };
                for &k in &net.coming[leg_index(leg)] {
                    let s = net.takes[k as usize].to.1;
                    let ahead = if forward { on.s - s } else { s - on.s };
                    if ahead >= 0.0 {
                        best = best.min(self.over[k as usize] + pace.part(net, leg, ahead));
                    }
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::with_obstacles;
    use super::*;

    /// What making a net, a pace and a way's times takes and holds, on the whole of the map.
    #[test]
    fn the_net_covers_the_roads() {
        let terrain = with_obstacles();
        let started = std::time::Instant::now();
        let net = Net::new(&terrain, Default::default(), None);
        let made = started.elapsed();
        let started = std::time::Instant::now();
        let pace = Pace::new(&net, &CarSetup::factory(0, 0), 0.96, 0.0);
        let paced = started.elapsed();
        let from = net.nearest(Vec2::new(-2650.0, -1780.0)).unwrap();
        let there = net.nearest(Vec2::new(645.0, 2572.0)).unwrap();
        let entry = Entry {
            on: there.on,
            extra: 0.0,
            apron: Vec::new(),
        };
        let started = std::time::Instant::now();
        let to = ToPlace::new(&net, &pace, net.point(there.on), vec![entry]);
        let searched = started.elapsed();
        let n = net.graph.stretches.len();
        let core = net.lanes.iter().filter(|lane| lane.core).count();
        let cored: f32 = (net.graph.stretches.iter().zip(&net.lanes))
            .filter(|(_, lane)| lane.core)
            .map(|(stretch, _)| stretch.length())
            .sum();
        let whole = Graph::new(&terrain.roads);
        let metres: f32 = net.graph.stretches.iter().map(|s| s.length()).sum();
        println!(
            "{n} stretches ({} before the cuts), {core} of the core, {} nodes, {:.0} km, {} kB; made in \
             {made:.1?}, a pace in {paced:.1?}, a search in {searched:.1?}",
            whole.stretches.len(),
            net.graph.nodes.len(),
            metres / 1000.0,
            net.memory() / 1024,
        );
        assert!(cored > 0.9 * metres, "{cored} m of {metres} are one net");
        let time = [false, true]
            .map(|forward| {
                let leg = Leg {
                    stretch: from.on.stretch,
                    forward,
                };
                to.from(&net, &pace, leg, from.on.s)
            })
            .into_iter()
            .fold(f32::INFINITY, f32::min);
        println!("Gerach to Baunach in {time:.0} s");
        assert!((120.0..600.0).contains(&time), "{time} s");
    }
}
