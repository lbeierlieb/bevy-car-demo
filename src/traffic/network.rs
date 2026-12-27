//! The roads as a network the traffic drives on: stretches of road between junctions, a
//! lane each way (and turn lanes), and a speed limit along each stretch.
//!
//! OSM roads share their points where they meet, so wherever a point is on more than one
//! road (or a road ends) there's a junction; every road's ends are nodes too, so an edge
//! is always part of one road. The limits follow German defaults, judged from what the
//! map has: the road's width (the bake set it from the road's class), whether it's
//! paved, and how many houses are around (built-up areas); the motorway's carriageways
//! have none (`MOTORWAY`: the advised 130 km/h), nor its slip roads (`RAMP`: their bends
//! set the pace).
//!
//! One-way roads (`Edge::oneway`, the map's `oneway`: motorway carriageways, slip roads,
//! one-way streets) are driven their way only (user's decision): `Network::next` gives only legal legs (and
//! no U-turn onto the way back, `Network::turn_back`); where one ends with nothing legal
//! on (a dead end at the map's edge) a driver's route ends there (`traffic/mod.rs` takes it
//! off). Drivers spawn and players join facing the legal way (`Network::legal`). Where a
//! one-way slip lane (a one-way single-lane chain, from road A into road B) cuts a corner
//! of A and B that also meet at a junction within `SLIP_REACH`, the turn from A into B at
//! that junction on the slip lane's side is dropped (`Network::dropped`, `slip_turns`; user's
//! decision): turners take the slip lane; left turns and straight on stay. The map doesn't
//! say which roads are `*_link`s; on Gerach every one-way single-lane road is one.
//!
//! Where the lanes lie (`RoadLanes`): on a two-way road whose lane layout (`lanes.rs`) has
//! more than one lane a way, or a lane borrowed over a taper, each way's lane is the
//! layout's through lane (the rightmost not only for turning) at its middle, so it shifts
//! with the road's lanes over a taper or where a turn lane opens. On a one-way road both
//! ways' lane is the legal way's through lane (the middle on a road of one lane); its only
//! turn lane is the motorway's merge or exit lane in the shoulder's place (the turn lane
//! to the right, open at either end of the edge). OSM's slip roads leave from and join at
//! the carriageway's centreline: where that lane is open at the node, the ramp's lane is
//! bent over to leave from the exit lane's end or join the merge lane's start
//! (`join_ramps`). All other two-way roads keep a single lane each way
//! `lane_offset` right of the centreline. On roads with a layout and those within `SMOOTH` of one along joints
//! (nodes of two edges), the through lanes' offsets are averaged over `SMOOTH` either way
//! (`smoothed`): a taper's 24 m shift of 1.4 m would otherwise be an S-bend drivers brake
//! to 50 km/h for; averaged they stay within 0.35 m of the middle (0.4 m inside the lines)
//! and don't brake, and the lanes run on across width steps at joints. Each way's turn lanes
//! (`turn_only`, left and right: the leftmost and the rightmost) that are open at the
//! edge's end are a second path (`Edge::turns`, `Network::turn_lane`): the through lane
//! where the turn lane is closed, moving over into its middle as it opens (`open`, so over
//! the taper or the opening). Which lane a driver takes is `traffic/path.rs`'s `choices`.
//!
//! Parking lots are no one's way through (user's decision): parking aisles are left out,
//! and a road ends where its whole width goes into a lot (`in_lot`, clipped as at the
//! map's edge), so no lane lies in one.
//!
//! Single-lane roads (`single_lane`: car roads narrower than `MIN_WIDTH`, of class
//! residential and up; two-way ones chained end to end no longer than `LONG`, user's
//! decision, one-way ones
//! (slip roads) however long) are in the network too: both ways' lane is the centreline
//! (`Edge::single`), the same line. A wider road's through lanes run into the middle over
//! `MERGE` before a joint with one (a smoothstep on top of `smoothed`, so the lanes meet
//! there); at a junction they're joined by the path's corners as anywhere. No one spawns
//! on a two-way single-lane edge (someone may come the other way; on one-way ones they
//! do), nor joins on any (`net::spots::lane_spots`, `car_spots`).
//!
//! Each chain of two-way single-lane edges through nodes of two edges (a junction or a
//! dead end ends it; one-way ones need no waiting) is a narrow part (`Narrows`, `Network::narrows`), with a waiting line on each
//! wider leg leading in (`WaitingLine`): where the two ways' lanes are still `WAIT_APART`
//! (2.4 m) apart, at least `WAIT_BEFORE` (5 m) before it, back across joints (the merge);
//! where a junction cuts the merge short, on each leg into that junction instead (else
//! the line would stand where the lanes are too close to pass, or one coming out stops
//! for the one waiting). Who waits there is `traffic/narrows.rs`'s `admit`.

use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use bevy::prelude::*;

use super::junctions::Junctions;
use crate::lanes::{Kind, Layout, Layouts, Section, Way, turn_only};
use crate::terrain::{EDGE_BARRICADES, Road, RoadClass, Terrain, turn};

/// The network ends this far inside the map's edge barricades (m;
/// `terrain::EDGE_BARRICADES`): no traffic car reaches them, turning round at a dead end
/// or taken off at a one-way road's end short of them.
const EDGE_IN: f32 = crate::terrain::format::edge::NETWORK_IN as f32;
/// Roads narrower than this have no room for a lane each way (m): service roads,
/// driveways and tracks get no traffic, other car roads a single lane (`single_lane`).
const MIN_WIDTH: f32 = 4.0;
/// Two-way single-lane stretches (roads chained end to end) longer than this get no
/// traffic (m): too long to wait for someone coming the other way.
const LONG: f32 = 200.0;
/// A slip lane drops the turn it cuts off at a junction of the roads it joins this near
/// to both its ends (m, along the roads).
const SLIP_REACH: f32 = 150.0;
/// Before a single-lane road, a wider road's through lanes move into the middle over this
/// far (m): 1.6 m over 50 m is a bend drivers take at 100 km/h.
const MERGE: f32 = 50.0;
/// A lane passing a level crossing's middle this near (m, past the road's half width)
/// crosses its rails.
const RAILS_NEAR: f32 = 2.0;

/// How far lanes are from the centreline: a quarter of the road's width, but enough for
/// two cars to pass on a narrow road and no more than a lane on a wide one (m).
const LANE_LEAST: f32 = 1.05;
const LANE_MOST: f32 = 2.6;
/// Where a road's lane layout moves its lanes across, the through lanes follow it averaged
/// over this far either way (m): so a lane shifting outward over a short taper doesn't
/// make drivers brake for an S-bend, while they keep inside the lane.
const SMOOTH: f32 = 30.0;
/// What drivers aim at on the motorway's carriageways (m/s): German motorways have no
/// limit where none is signed, 130 km/h is the advised speed (Richtgeschwindigkeit).
pub const MOTORWAY: f32 = kmh(130.0);
/// The limit on the motorway's slip roads (m/s): none is signed, their bends set the pace
/// (a narrow road's 60, or a village's 30 near houses, held drivers coming up a ramp far
/// under the stream's speed where they joined it).
const RAMP: f32 = kmh(100.0);
/// Spacing of the speed limits along a stretch (m).
pub const LIMIT_STEP: f32 = 20.0;
/// Within this of a point on a road, this many houses make it a built-up area (m).
const BUILT_RADIUS: f32 = 90.0;
const BUILT_HOUSES: usize = 8;
/// Built-up areas on roads narrower than this are residential streets: 30 (m).
const RESIDENTIAL_WIDTH: f32 = 5.5;

/// How far right of a road's centreline its lanes are (m), on a road wide enough for
/// traffic (a lane each way).
pub fn lane_offset(width: f32) -> Option<f32> {
    (width >= MIN_WIDTH).then(|| (width / 4.0).clamp(LANE_LEAST, LANE_MOST))
}

/// How far inside a parking lot a road's centreline must be (m, beyond its half width)
/// to count as in it: a road the lot's outline only reaches over (mapped up to its middle)
/// passes it.
const LOT_MARGIN: f32 = 1.0;

/// Whether `p` on `road` is in a parking lot (traffic keeps out: user's decision): its
/// whole width inside one, by `LOT_MARGIN` more.
pub fn in_lot(terrain: &Terrain, road: &Road, p: Vec2) -> bool {
    terrain.in_lot(p, road.width / 2.0 + LOT_MARGIN)
}

/// Which roads are single-lane roads for traffic: car roads narrower than `MIN_WIDTH` of
/// class residential and up (not living streets, service roads, tracks): one-way ones all,
/// two-way ones unless chained end to end (where two of them end and no others) they make
/// a stretch longer than `LONG`.
fn single_lane(terrain: &Terrain) -> Vec<bool> {
    let roads = &terrain.roads;
    let thin = |road: &Road| {
        road.for_cars()
            && road.width < MIN_WIDTH
            && road.class <= RoadClass::Residential
            && road.points.len() >= 2
    };
    let narrow = |road: &Road| thin(road) && road.oneway == 0;
    let key = |p: Vec2| ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32);
    let ends = |road: &Road| [road.points[0], road.points[road.points.len() - 1]];
    let mut at: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (r, road) in roads.iter().enumerate().filter(|(_, road)| narrow(road)) {
        for p in ends(road) {
            at.entry(key(p)).or_default().push(r);
        }
    }
    let mut single: Vec<bool> = (roads.iter())
        .map(|road| thin(road) && road.oneway != 0)
        .collect();
    let mut seen = vec![false; roads.len()];
    for first in (0..roads.len()).filter(|&r| narrow(&roads[r])) {
        if seen[first] {
            continue;
        }
        seen[first] = true;
        let (mut chain, mut stack) = (vec![first], vec![first]);
        while let Some(r) = stack.pop() {
            for p in ends(&roads[r]) {
                let here = &at[&key(p)];
                if here.len() != 2 {
                    continue;
                }
                for &o in here {
                    if !seen[o] {
                        seen[o] = true;
                        chain.push(o);
                        stack.push(o);
                    }
                }
            }
        }
        let length: f32 = chain.iter().map(|&r| *roads[r].along.last().unwrap()).sum();
        if length <= LONG {
            for r in chain {
                single[r] = true;
            }
        }
    }
    single
}

const fn kmh(v: f32) -> f32 {
    v / 3.6
}

/// A stretch of road between two junctions (or a junction and a dead end).
pub struct Edge {
    /// The nodes at its start and its end.
    pub ends: [u32; 2],
    pub width: f32,
    /// Length of the centreline (m).
    pub length: f32,
    /// The lane from `ends[0]` to `ends[1]`, and the one back (the through lanes).
    pub lanes: [Lane; 2],
    /// The same ways' turn lanes to the left and to the right, where there are (open at
    /// the edge's end that way; a one-way road's merge or exit lane at either end): the
    /// through lane where the turn lane is closed, moving over as it opens.
    pub turns: [[Option<Lane>; 2]; 2],
    /// Speed limit (m/s) every `LIMIT_STEP` along the centreline from `ends[0]`.
    pub limits: Vec<f32>,
    /// Whether it's on a bridge.
    pub bridge: bool,
    /// A single-lane road: both ways' lane is the centreline (two-way ones make narrow
    /// parts, one-way ones are slip roads).
    pub single: bool,
    /// One way only: 1 from `ends[0]` to `ends[1]`, -1 the other way (0: both ways).
    pub oneway: i8,
    /// A motorway carriageway (`Road::shoulder`): one way, two lanes or more.
    pub carriageway: bool,
    /// Its road's class (`Road::class`): how busy it is (`spawn::Density`).
    pub class: RoadClass,
    /// Part of a roundabout's ring (`Road::roundabout`).
    pub roundabout: bool,
    /// On a carriageway, per way (the legal one only) the lanes beside the through lane at
    /// each point of its lane (`Across`); empty elsewhere.
    pub across: [Vec<Across>; 2],
    /// The road it's part of (in `Terrain::roads`), and how far along that road its ends
    /// are (m).
    pub road: u32,
    pub along: [f32; 2],
    /// Where each way's lane (as `lanes`) crosses a railway's rails on the level (m
    /// along it, in order): a level crossing (`rails`).
    pub rails: [Vec<f32>; 2],
}

impl Edge {
    /// The speed limit `s` along the centreline from `ends[0]`.
    pub fn limit(&self, s: f32) -> f32 {
        let i = ((s / LIMIT_STEP).round().max(0.0) as usize).min(self.limits.len() - 1);
        self.limits[i]
    }
}

/// How many lanes left of the through lane `Across` keeps.
pub const MOST_LEFT: usize = 3;

/// A carriageway's lanes beside its through lane at a point, as seen driving: how far left
/// of the through lane the middles of the lanes left of it are (m, the nearest first, as
/// many as `left`), and where the merge or exit lane's path is (its turn lane to the
/// right, `Edge::turns`: the through lane where it's closed, moving over as it opens; m
/// left of the through lane, so less than 0) and how open it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Across {
    pub lefts: [f32; MOST_LEFT],
    pub left: u8,
    pub swap: f32,
    pub open: f32,
}

impl Across {
    /// Linearly between `self` (0) and `other` (1).
    pub fn lerp(&self, other: &Across, t: f32) -> Across {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Across {
            lefts: std::array::from_fn(|j| mix(self.lefts[j], other.lefts[j])),
            left: if t < 0.5 { self.left } else { other.left },
            swap: mix(self.swap, other.swap),
            open: mix(self.open, other.open),
        }
    }
}

/// A road's lane: a line kept to the right of the centreline.
pub struct Lane {
    pub points: Vec<Vec2>,
    /// Distance of each point from the first (m).
    pub at: Vec<f32>,
}

impl Lane {
    fn new(points: Vec<Vec2>) -> Self {
        let mut at = vec![0.0];
        for pair in points.windows(2) {
            at.push(at.last().unwrap() + pair[0].distance(pair[1]));
        }
        Self { points, at }
    }

    pub fn length(&self) -> f32 {
        *self.at.last().unwrap()
    }

    /// The segment `s` along the lane is on.
    fn segment(&self, s: f32) -> usize {
        self.at
            .partition_point(|&a| a <= s)
            .clamp(1, self.points.len() - 1)
            - 1
    }

    /// The lane's direction `s` along it (unit).
    pub fn direction(&self, s: f32) -> Vec2 {
        let i = self.segment(s);
        (self.points[i + 1] - self.points[i]).normalize_or(Vec2::NEG_Y)
    }

    /// The point `s` along the lane (clamped to it).
    pub fn point(&self, s: f32) -> Vec2 {
        let i = self.segment(s);
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((s - self.at[i]) / span).clamp(0.0, 1.0);
        self.points[i].lerp(self.points[i + 1], t)
    }
}

/// Which of a leg's lanes a driver drives in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaneChoice {
    #[default]
    Through,
    /// The turn lane to the left, or to the right (`Edge::turns`).
    Left,
    Right,
}

/// A road for traffic: its centreline (without repeated points), how far along the road
/// each point is, and where its lanes are.
struct Line {
    road: usize,
    /// A single-lane road (`single_lane`).
    single: bool,
    lanes: Option<RoadLanes>,
    points: Vec<Vec2>,
    along: Vec<f32>,
}

/// Which lanes of a road's layout traffic drives in, per direction (along the points,
/// against them): the through lane, and the turn lanes to the left and to the right.
struct RoadLanes {
    through: [usize; 2],
    turns: [[Option<usize>; 2]; 2],
}

impl RoadLanes {
    /// For a two-way road whose layout has more than a lane each way or a borrowed lane
    /// (none: a lane each way `lane_offset` right of the centreline), and any one-way road
    /// (both ways the legal way's through lane; the only turn lane the motorway's merge or
    /// exit lane in the shoulder's place, as the legal way's turn lane to the right).
    fn of(road: &Road, layout: &Layout) -> Option<Self> {
        let only = |k: usize| turn_only(&layout.lanes[k].lane);
        if road.oneway != 0 {
            let way = if road.oneway > 0 {
                Way::Forward
            } else {
                Way::Backward
            };
            let k = layout.through(way)?;
            let swap =
                (layout.driving(way).into_iter()).find(|&k| layout.lanes[k].kind == Kind::Swap);
            let mut turns = [[None; 2]; 2];
            turns[usize::from(road.oneway < 0)][1] = swap;
            return Some(Self {
                through: [k; 2],
                turns,
            });
        }
        let plain = layout.lanes.len() <= 2 && !layout.lanes.iter().any(|l| l.borrowed);
        if plain || layout.centre().is_none() {
            return None;
        }
        let ways = [Way::Forward, Way::Backward].map(|way| layout.driving(way));
        let through =
            [Way::Forward, Way::Backward].map(|way| layout.through(way).expect("lanes both ways"));
        let turns = ways.map(|list| {
            let to =
                |side: u8| move |&&k: &&usize| only(k) && layout.lanes[k].lane.turns & side != 0;
            [
                list.iter().find(to(turn::LEFT)).copied(),
                list.iter().rev().find(to(turn::RIGHT)).copied(),
            ]
        });
        Some(Self { through, turns })
    }
}

/// A turn lane at each point of an edge: its middle (right of the way it drives) and how
/// open it is.
type TurnShape = Vec<(f32, f32)>;

/// An edge's centreline and where its lanes are while the network is made: per direction
/// (along the points, against them) offsets right of the way it drives at each point, for
/// the through lane and the turn lanes (left, right: the turn lane's middle and how open it
/// is).
struct Shape {
    points: Vec<Vec2>,
    /// Distance of each point from the first (m).
    at: Vec<f32>,
    through: [Vec<f32>; 2],
    turns: [[Option<TurnShape>; 2]; 2],
    /// On a road with a lane layout (`RoadLanes`).
    layout: bool,
    /// On a single-lane road (both ways on the centreline).
    single: bool,
    /// On a carriageway, the legal way's lanes beside its through lane at each point
    /// (`Across`, without the merge or exit lane yet); empty elsewhere.
    across: [Vec<Across>; 2],
}

impl Shape {
    /// The lane of direction `d` with these `offsets` (in the points' order).
    fn lane(&self, d: usize, mut offsets: Vec<f32>) -> Lane {
        if d == 0 {
            Lane::new(offset_line(&self.points, &offsets))
        } else {
            offsets.reverse();
            let back: Vec<Vec2> = self.points.iter().rev().copied().collect();
            Lane::new(offset_line(&back, &offsets))
        }
    }

    /// The through lane's offsets driving `leg`: (distance from the leg's start, offset).
    fn samples(&self, leg: Leg) -> Vec<(f32, f32)> {
        let d = usize::from(!leg.forward);
        let length = *self.at.last().unwrap();
        let list = self.at.iter().zip(&self.through[d]);
        if leg.forward {
            list.map(|(&a, &o)| (a, o)).collect()
        } else {
            list.rev().map(|(&a, &o)| (length - a, o)).collect()
        }
    }
}

/// The through lane's offsets driving `leg` (in its edge's points' order), averaged over
/// `SMOOTH` either way (a triangle) along the legs it runs on from and into where there's
/// no other way (beyond a junction or a dead end: as at the end), and moving into the
/// middle over `MERGE` before a joint with a single-lane road (a smoothstep); none where
/// no road within that has a lane layout or is single-lane (they stay as they are), nor on
/// a single-lane road (on the centreline).
fn smoothed(network: &Network, shapes: &[Shape], leg: Leg) -> Option<Vec<f32>> {
    if shapes[leg.edge as usize].single {
        return None;
    }
    let reach = SMOOTH.max(MERGE);
    let mut layout = shapes[leg.edge as usize].layout;
    let own = shapes[leg.edge as usize].samples(leg);
    let length = own.last().unwrap().0;
    let mut samples = own.clone();
    // Where a single-lane road starts, ahead and behind (from the leg's start).
    let (mut narrow_ahead, mut narrow_behind) = (None, None);
    // On ahead.
    let (mut at, mut on) = (length, leg);
    while at < length + reach {
        let mut ways = network.ways(on);
        let (Some(next), None) = (ways.next(), ways.next()) else {
            break;
        };
        if next.edge == leg.edge {
            break;
        }
        if shapes[next.edge as usize].single {
            narrow_ahead = Some(at);
            break;
        }
        layout |= at < length + SMOOTH && shapes[next.edge as usize].layout;
        let more = shapes[next.edge as usize].samples(next);
        samples.extend(more.iter().skip(1).map(|&(a, o)| (at + a, o)));
        at += more.last().unwrap().0;
        on = next;
    }
    // Back behind.
    let (mut at, mut on) = (0.0, leg);
    let mut behind = Vec::new();
    while at > -reach {
        let back = Leg {
            edge: on.edge,
            forward: !on.forward,
        };
        let mut ways = network.ways(back);
        let (Some(way), None) = (ways.next(), ways.next()) else {
            break;
        };
        if way.edge == leg.edge {
            break;
        }
        let before = Leg {
            edge: way.edge,
            forward: !way.forward,
        };
        if shapes[before.edge as usize].single {
            narrow_behind = Some(at);
            break;
        }
        layout |= at > -SMOOTH && shapes[before.edge as usize].layout;
        let more = shapes[before.edge as usize].samples(before);
        let span = more.last().unwrap().0;
        behind.extend(more.iter().rev().skip(1).map(|&(a, o)| (at - span + a, o)));
        at -= span;
        on = before;
    }
    if !layout && narrow_ahead.is_none() && narrow_behind.is_none() {
        return None;
    }
    behind.reverse();
    behind.extend(samples);
    let samples = behind;
    let value = |x: f32| {
        let i = samples.partition_point(|&(a, _)| a <= x);
        if i == 0 {
            return samples[0].1;
        }
        if i == samples.len() {
            return samples[i - 1].1;
        }
        let ((a, p), (b, q)) = (samples[i - 1], samples[i]);
        p + (q - p) * ((x - a) / (b - a).max(1e-6))
    };
    let n = SMOOTH as i32;
    let average = |x: f32| {
        let (mut sum, mut weights) = (0.0, 0.0);
        for j in -n..=n {
            let w = 1.0 - j.abs() as f32 / (n + 1) as f32;
            sum += w * value(x + j as f32);
            weights += w;
        }
        sum / weights
    };
    // Into the middle before a single-lane road: 1 from `MERGE` before it, 0 at it.
    let merge = |a: f32| {
        let to = (narrow_ahead.map(|j| j - a))
            .into_iter()
            .chain(narrow_behind.map(|j| a - j))
            .fold(MERGE, f32::min);
        let t = (to / MERGE).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mut offsets: Vec<f32> = (own.iter())
        .map(|&(a, o)| merge(a) * if layout { average(a) } else { o })
        .collect();
    if !leg.forward {
        offsets.reverse();
    }
    Some(offsets)
}

/// Where the lanes cross railways on the level (`Edge::rails`): each level crossing on a
/// lane of its road, where the lane passes nearest to it.
fn rails(network: &mut Network, terrain: &Terrain) {
    for line in &terrain.rail_lines {
        for crossing in terrain.level_crossings(line) {
            for edge in (network.edges.iter_mut()).filter(|e| e.road as usize == crossing.road) {
                let reach = edge.width / 2.0 + RAILS_NEAR;
                for d in 0..2 {
                    let lane = &edge.lanes[d];
                    let mut best = (f32::INFINITY, 0.0);
                    for k in 0..lane.points.len().saturating_sub(1) {
                        let (a, b) = (lane.points[k], lane.points[k + 1]);
                        let span = a.distance_squared(b).max(1e-6);
                        let t = ((crossing.at - a).dot(b - a) / span).clamp(0.0, 1.0);
                        let off = a.lerp(b, t).distance(crossing.at);
                        if off < best.0 {
                            best = (off, lane.at[k] + t * (lane.at[k + 1] - lane.at[k]));
                        }
                    }
                    if best.0 <= reach {
                        edge.rails[d].push(best.1);
                    }
                }
            }
        }
    }
    for edge in &mut network.edges {
        for rails in &mut edge.rails {
            rails.sort_by(f32::total_cmp);
        }
    }
}

/// A junction or a dead end, and the stretches that meet there.
pub struct Node {
    pub edges: Vec<u32>,
}

/// One stretch driven one way: from `ends[0]` to `ends[1]` if `forward`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Leg {
    pub edge: u32,
    pub forward: bool,
}

#[derive(Resource, Default)]
pub struct Network {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub narrows: Narrows,
    /// Turns not taken (into, out of a junction): those slip lanes replace (`slip_turns`),
    /// and hairpins from one slip road into another (`hairpins`).
    pub dropped: HashSet<(Leg, Leg)>,
    /// Legs whose every way on ends inside the map with nothing legal on (a rest area's
    /// branch off the motorway into its service roads, which aren't in the network): no
    /// one is routed or appears there (`stranded`).
    pub stranded: HashSet<Leg>,
    /// Who gives way at the junctions (`junctions.rs`).
    pub junctions: Junctions,
}

impl Network {
    pub fn new(terrain: &Terrain) -> Self {
        let layouts = Layouts::new(terrain);
        let single = single_lane(terrain);
        // The roads for traffic: their centrelines, and how far along each point is.
        // They end `EDGE_IN` inside the edge barricades: clipped there, each part inside a
        // line of its own.
        // Nor do they run into a parking lot (`in_lot`): parking aisles aren't in it, and
        // other roads end where they go into one (but those merely passing it).
        let roads: Vec<Line> = (terrain.roads.iter().enumerate())
            .filter(|&(r, road)| {
                road.for_cars() && !road.aisle && (road.width >= MIN_WIDTH || single[r])
            })
            .flat_map(|(r, road)| {
                let inside = |p: Vec2| {
                    terrain.within(p, EDGE_BARRICADES + EDGE_IN) && !in_lot(terrain, road, p)
                };
                let (mut points, mut along) = (Vec::new(), Vec::new());
                for (&p, &a) in road.points.iter().zip(&road.along) {
                    if points.last() != Some(&p) {
                        points.push(p);
                        along.push(a);
                    }
                }
                let line = |(points, along)| Line {
                    road: r,
                    single: single[r],
                    lanes: (!single[r])
                        .then(|| RoadLanes::of(road, layouts.get(r)))
                        .flatten(),
                    points,
                    along,
                };
                clip_inside(&points, &along, inside)
                    .into_iter()
                    .map(line)
                    .collect::<Vec<_>>()
            })
            .filter(|line| line.points.len() >= 2)
            .collect();

        // Points on more than one road, or used twice, and every road's ends are nodes.
        let key = |p: Vec2| ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32);
        let mut uses: HashMap<(i32, i32), u32> = HashMap::new();
        for line in &roads {
            for (i, &p) in line.points.iter().enumerate() {
                let end = i == 0 || i == line.points.len() - 1;
                *uses.entry(key(p)).or_default() += if end { 2 } else { 1 };
            }
        }
        let mut network = Network::default();
        let mut node_of: HashMap<(i32, i32), u32> = HashMap::new();
        let mut node = |network: &mut Network, p: Vec2| {
            *node_of.entry(key(p)).or_insert_with(|| {
                network.nodes.push(Node { edges: Vec::new() });
                network.nodes.len() as u32 - 1
            })
        };
        let houses = Houses::new(terrain);
        let mut shapes: Vec<Shape> = Vec::new();
        for line in &roads {
            let road = &terrain.roads[line.road];
            let layout = layouts.get(line.road);
            let (width, points) = (road.width, &line.points);
            let mut start = 0;
            for i in 1..points.len() {
                if uses[&key(points[i])] < 2 {
                    continue;
                }
                let (from, to) = (start, i);
                start = i;
                let stretch = &points[from..=to];
                let length: f32 = stretch.windows(2).map(|w| w[0].distance(w[1])).sum();
                if length < 0.5 {
                    continue;
                }
                let ends = [
                    node(&mut network, stretch[0]),
                    node(&mut network, stretch[stretch.len() - 1]),
                ];
                let edge = network.edges.len() as u32;
                network.nodes[ends[0] as usize].edges.push(edge);
                if ends[1] != ends[0] {
                    network.nodes[ends[1] as usize].edges.push(edge);
                }
                let along = &line.along[from..=to];
                let mut at = vec![0.0];
                for pair in stretch.windows(2) {
                    at.push(at.last().unwrap() + pair[0].distance(pair[1]));
                }
                let mut shape = Shape {
                    points: stretch.to_vec(),
                    at,
                    through: Default::default(),
                    turns: Default::default(),
                    layout: line.lanes.is_some(),
                    single: line.single,
                    across: Default::default(),
                };
                match &line.lanes {
                    None => {
                        let offset = if line.single {
                            0.0
                        } else {
                            lane_offset(width).expect("only roads wide enough")
                        };
                        shape.through = [0, 1].map(|_| vec![offset; stretch.len()]);
                    }
                    Some(plan) => {
                        let sections: Vec<Section> =
                            along.iter().map(|&a| layout.section(road, a)).collect();
                        // As seen driving: right of the way it drives.
                        let sign = [1.0, -1.0];
                        shape.through = [0, 1].map(|d| {
                            let k = plan.through[d];
                            (sections.iter())
                                .map(|s| sign[d] * s.lanes[k].middle)
                                .collect()
                        });
                        if road.shoulder && road.oneway != 0 {
                            let d = usize::from(road.oneway < 0);
                            let way = [Way::Forward, Way::Backward][d];
                            let list = layout.driving(way);
                            let k = plan.through[d];
                            let at = list.iter().position(|&l| l == k).unwrap_or(0);
                            // Nearest first.
                            let lefts: Vec<usize> = list[..at].iter().rev().copied().collect();
                            shape.across[d] = (sections.iter())
                                .map(|s| {
                                    let mut across = Across::default();
                                    for (j, &l) in lefts.iter().take(MOST_LEFT).enumerate() {
                                        across.lefts[j] =
                                            sign[d] * (s.lanes[k].middle - s.lanes[l].middle);
                                    }
                                    across.left = lefts.len().min(MOST_LEFT) as u8;
                                    across
                                })
                                .collect();
                        }
                        shape.turns = [0, 1].map(|d| {
                            plan.turns[d].map(|k| {
                                // Open at the leg's end, else it's not for this leg; a
                                // merge or exit lane (one-way roads) at either end.
                                let end = if d == 0 { sections.len() - 1 } else { 0 };
                                let start = sections.len() - 1 - end;
                                let k = k.filter(|&k| {
                                    let open = |i: usize| sections[i].lanes[k].open > 0.5;
                                    open(end) || (road.oneway != 0 && open(start))
                                })?;
                                Some(
                                    (sections.iter())
                                        .map(|s| (sign[d] * s.lanes[k].middle, s.lanes[k].open))
                                        .collect(),
                                )
                            })
                        });
                    }
                }
                shapes.push(shape);
                let limits = limits(road, stretch, length, &houses);
                network.edges.push(Edge {
                    ends,
                    width,
                    length,
                    lanes: [Lane::new(Vec::new()), Lane::new(Vec::new())],
                    turns: Default::default(),
                    limits,
                    bridge: road.bridge,
                    single: line.single,
                    oneway: road.oneway,
                    carriageway: road.shoulder && road.oneway != 0,
                    roundabout: road.roundabout,
                    class: road.class,
                    across: Default::default(),
                    road: line.road as u32,
                    along: [along[0], along[along.len() - 1]],
                    rails: Default::default(),
                });
            }
        }
        // The lanes, smoothed (`SMOOTH`) on roads with a lane layout and near them, and
        // into the middle before single-lane roads (`MERGE`).
        let lanes: Vec<_> = (0..network.edges.len())
            .map(|e| {
                let shape = &shapes[e];
                let through = [0, 1].map(|d| {
                    let leg = Leg {
                        edge: e as u32,
                        forward: d == 0,
                    };
                    smoothed(&network, &shapes, leg).unwrap_or_else(|| shape.through[d].clone())
                });
                let lanes = [0, 1].map(|d| shape.lane(d, through[d].clone()));
                // The merge or exit lane where the turn lane to the right goes (relative to
                // the smoothed through lane, as that lane is), in the lane's order.
                let across = [0, 1].map(|d| {
                    let mut across = shape.across[d].clone();
                    if let Some(turn) = &shape.turns[d][1] {
                        for (a, (&(middle, open), &o)) in
                            across.iter_mut().zip(turn.iter().zip(&through[d]))
                        {
                            a.swap = -(middle - o) * open;
                            a.open = open;
                        }
                    }
                    if d == 1 {
                        across.reverse();
                    }
                    across
                });
                let turns = [0, 1].map(|d| {
                    shape.turns[d].each_ref().map(|turn| {
                        turn.as_ref().map(|turn| {
                            // The through lane where the turn lane's closed, moving over
                            // into it as it opens.
                            let offsets = (turn.iter().zip(&through[d]))
                                .map(|(&(middle, open), &o)| o + (middle - o) * open)
                                .collect();
                            shape.lane(d, offsets)
                        })
                    })
                });
                (lanes, turns, across)
            })
            .collect();
        for (edge, (lanes, turns, across)) in network.edges.iter_mut().zip(lanes) {
            edge.lanes = lanes;
            edge.turns = turns;
            edge.across = across;
        }
        join_ramps(&mut network);
        rails(&mut network, terrain);
        network.narrows = Narrows::new(&network);
        network.dropped = slip_turns(&network);
        let hairpins = hairpins(&network);
        network.dropped.extend(hairpins);
        network.stranded = stranded(&network, terrain);
        network.junctions = Junctions::new(&network, terrain);
        network
    }

    /// A leg's through lane.
    pub fn lane(&self, leg: Leg) -> &Lane {
        &self.edges[leg.edge as usize].lanes[usize::from(!leg.forward)]
    }

    /// A leg's turn lane to the left or to the right, if it has one.
    pub fn turn_lane(&self, leg: Leg, choice: LaneChoice) -> Option<&Lane> {
        let turns = &self.edges[leg.edge as usize].turns[usize::from(!leg.forward)];
        match choice {
            LaneChoice::Through => None,
            LaneChoice::Left => turns[0].as_ref(),
            LaneChoice::Right => turns[1].as_ref(),
        }
    }

    /// Whether a leg has a turn lane.
    pub fn has_turn_lanes(&self, leg: Leg) -> bool {
        let turns = &self.edges[leg.edge as usize].turns[usize::from(!leg.forward)];
        turns.iter().any(Option::is_some)
    }

    /// A leg's lane `choice` (its through lane where it has no such turn lane).
    pub fn lane_in(&self, leg: Leg, choice: LaneChoice) -> &Lane {
        self.turn_lane(leg, choice)
            .unwrap_or_else(|| self.lane(leg))
    }

    /// A carriageway's lanes beside the through lane `s` along a leg's lane (none
    /// elsewhere).
    pub fn across(&self, leg: Leg, s: f32) -> Across {
        let d = usize::from(!leg.forward);
        let edge = &self.edges[leg.edge as usize];
        let (lane, across) = (&edge.lanes[d], &edge.across[d]);
        if across.len() != lane.points.len() || across.is_empty() {
            return Across::default();
        }
        let i = lane.segment(s);
        if i + 1 >= across.len() {
            return across[i];
        }
        let span = (lane.at[i + 1] - lane.at[i]).max(1e-6);
        across[i].lerp(&across[i + 1], ((s - lane.at[i]) / span).clamp(0.0, 1.0))
    }

    /// The speed limit `s` along a leg's lane.
    pub fn limit(&self, leg: Leg, s: f32) -> f32 {
        let edge = &self.edges[leg.edge as usize];
        let along = s / self.lane(leg).length().max(1e-3) * edge.length;
        edge.limit(if leg.forward {
            along
        } else {
            edge.length - along
        })
    }

    /// The node a leg ends at.
    pub fn end(&self, leg: Leg) -> u32 {
        self.edges[leg.edge as usize].ends[usize::from(leg.forward)]
    }

    /// The node a leg starts at.
    pub fn start(&self, leg: Leg) -> u32 {
        self.edges[leg.edge as usize].ends[usize::from(!leg.forward)]
    }

    /// Whether a leg may be driven (not against a one-way road).
    pub fn legal(&self, leg: Leg) -> bool {
        match self.edges[leg.edge as usize].oneway {
            0 => true,
            1 => leg.forward,
            _ => !leg.forward,
        }
    }

    /// The legs a driver may take after `after`: those leaving the node it ends at, other
    /// than back the way it came (a loop's way round counts once), not against a one-way
    /// road, nor a turn a slip lane replaces (`dropped`), nor into a leg that only ends
    /// inside the map (`stranded`).
    pub fn next(&self, after: Leg) -> impl Iterator<Item = Leg> + '_ {
        (self.ways(after)).filter(move |&leg| {
            self.legal(leg)
                && !self.dropped.contains(&(after, leg))
                && !self.stranded.contains(&leg)
        })
    }

    /// Back the way `after` came, at a dead end: where that's not against a one-way road.
    pub fn turn_back(&self, after: Leg) -> Option<Leg> {
        let back = Leg {
            edge: after.edge,
            forward: !after.forward,
        };
        self.legal(back).then_some(back)
    }

    /// Where a leg's lane crosses rails on the level (m along it, in order).
    pub fn rails(&self, leg: Leg) -> &[f32] {
        &self.edges[leg.edge as usize].rails[usize::from(!leg.forward)]
    }

    /// All legs leaving the node `after` ends at, other than back the way it came, legal
    /// or not: the roads as they lie (for the lanes' shapes).
    pub(super) fn ways(&self, after: Leg) -> impl Iterator<Item = Leg> + '_ {
        let node = self.end(after);
        self.nodes[node as usize]
            .edges
            .iter()
            .filter(move |&&edge| edge != after.edge)
            .map(move |&edge| Leg {
                edge,
                forward: self.edges[edge as usize].ends[0] == node,
            })
    }
}

/// A turn from one slip road into another turning back more than this (rad): an exit's
/// end where a loop ramp back onto the same carriageway starts (Gerach's motorway has two).
const HAIRPIN: f32 = 120.0 * std::f32::consts::PI / 180.0;

/// The turns from one slip road (one-way, single-lane) into another that turn back more
/// than `HAIRPIN`, where another way on is left: drivers took them at a walk, off the
/// motorway and straight back on.
fn hairpins(network: &Network) -> HashSet<(Leg, Leg)> {
    let slip = |leg: Leg| {
        let edge = &network.edges[leg.edge as usize];
        edge.single && edge.oneway != 0
    };
    let mut dropped = HashSet::new();
    for edge in 0..network.edges.len() as u32 {
        for forward in [true, false] {
            let leg = Leg { edge, forward };
            if !network.legal(leg) || !slip(leg) {
                continue;
            }
            let lane = network.lane(leg);
            let out = lane.direction(lane.length());
            let (sharp, rest): (Vec<Leg>, Vec<Leg>) = network.next(leg).partition(|&next| {
                slip(next) && out.angle_to(network.lane(next).direction(0.0)).abs() > HAIRPIN
            });
            if !rest.is_empty() {
                dropped.extend(sharp.into_iter().map(|next| (leg, next)));
            }
        }
    }
    dropped
}

/// The legs every way on from which ends with nothing legal on and no turning back inside
/// the map (a one-way road's end more than `EDGE_IN` and a little inside the edge
/// barricades): there a driver would be taken off in sight. On Gerach that's the branches
/// into the motorway's rest areas, which run into service roads (not in the network).
fn stranded(network: &Network, terrain: &Terrain) -> HashSet<Leg> {
    let legs: Vec<Leg> = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
        .filter(|&leg| network.legal(leg))
        .collect();
    let mut stranded = HashSet::new();
    loop {
        let more: Vec<Leg> = (legs.iter().copied())
            .filter(|leg| !stranded.contains(leg) && network.turn_back(*leg).is_none())
            .filter(|&leg| {
                let on: Vec<Leg> = (network.ways(leg))
                    .filter(|&l| network.legal(l) && !network.dropped.contains(&(leg, l)))
                    .collect();
                if on.is_empty() {
                    let end = *network.lane(leg).points.last().unwrap();
                    terrain.within(end, EDGE_BARRICADES + EDGE_IN + 6.0)
                } else {
                    on.iter().all(|l| stranded.contains(l))
                }
            })
            .collect();
        if more.is_empty() {
            return stranded;
        }
        stranded.extend(more);
    }
}

/// A slip road's lane leaves from the exit lane or joins the merge lane over this far (m):
/// Gerach's ramps leave the carriageway's middle at 11–13°, 4 m left of the exit lane's
/// middle, and are clear of the carriageway after about 40 m.
const RAMP_JOIN: f32 = 60.0;
/// Spacing of the points where it bends over (m).
const RAMP_STEP: f32 = 3.0;
/// A slip road at a two-way road's Y (`join_ramps`) is shifted over onto that road's lane
/// over this far (m), going on from it within this angle.
const Y_JOIN: f32 = 15.0;
const Y_ANGLE: f32 = 60.0 * std::f32::consts::PI / 180.0;

/// Where a slip road leaves a carriageway whose exit lane is open at that node (the legal
/// way's turn lane to the right, `Edge::turns`), or joins one whose merge lane is open
/// there, its lane starts at the exit lane's end (ends at the merge lane's start) instead
/// of the centreline (OSM's ramps leave from and join at the carriageway's line): the
/// exit lane run on straight blended into the ramp's lane over `RAMP_JOIN` (a smoothstep:
/// it leaves along the exit lane and goes on along the ramp; the merge lane the same way
/// back).
///
/// Where a one-way road (a slip road; or one of several lanes, not the motorway's) leaves
/// or joins a two-way road going on near straight (within `Y_ANGLE`) at a node of three
/// edges or more (a Y: a road splitting into one-way ones, one leaving it and one joining
/// it at the same node), its lane ends on that road's lane its way, not on the centreline:
/// shifted over to it, the shift fading out over `Y_JOIN`. On the centreline the ramps'
/// lanes met at the node, and traffic took the two ramps for crossing streams (each waiting
/// for the other). A road of several lanes (at (2445, 4334)) shifts its turn lanes with its
/// through lane.
fn join_ramps(network: &mut Network) {
    let edges = &network.edges;
    let carriageway = |e: u32| edges[e as usize].oneway != 0 && !edges[e as usize].single;
    // The swap lane of a carriageway's leg arriving at (`into`) or leaving `node`, where it's
    // open there: its point and direction there.
    let swap = |node: u32, into: bool| {
        (network.nodes[node as usize].edges.iter())
            .filter(|&&e| carriageway(e))
            .map(|&e| Leg {
                edge: e,
                forward: (edges[e as usize].ends[usize::from(into)] == node),
            })
            .filter(|&leg| network.legal(leg))
            .find_map(|leg| {
                let (turn, lane) = (
                    network.turn_lane(leg, LaneChoice::Right)?,
                    network.lane(leg),
                );
                let s = if into { turn.length() } else { 0.0 };
                let t = if into { lane.length() } else { 0.0 };
                (turn.point(s).distance(lane.point(t)) > 0.5)
                    .then(|| (turn.point(s), turn.direction(s)))
            })
    };
    // The lane of a two-way road's leg arriving at (`into`) or leaving `node` going on
    // nearest straight from a ramp's lane that leaves it (joins it) at `at` going `way`,
    // where it isn't on the centreline: how far over it is from there.
    let two_way = |node: u32, into: bool, at: Vec2, way: Vec2| {
        if network.nodes[node as usize].edges.len() < 3 {
            return None;
        }
        (network.nodes[node as usize].edges.iter())
            .filter(|&&e| edges[e as usize].oneway == 0 && !edges[e as usize].single)
            .map(|&e| Leg {
                edge: e,
                forward: (edges[e as usize].ends[usize::from(into)] == node),
            })
            .filter(|&leg| edges[leg.edge as usize].ends[0] != edges[leg.edge as usize].ends[1])
            .filter_map(|leg| {
                let lane = network.lane(leg);
                let s = if into { lane.length() } else { 0.0 };
                let (point, straight) = (lane.point(s), lane.direction(s).dot(way));
                (straight > crate::maths::cos(Y_ANGLE)).then_some((point - at, straight))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(over, _)| over)
            .filter(|over| over.length() > 0.5)
    };
    let mut joined = Vec::new();
    for e in 0..edges.len() as u32 {
        let edge = &edges[e as usize];
        // Slip roads; other one-way roads (not the motorway's) only at a Y.
        if edge.oneway == 0 || edge.ends[0] == edge.ends[1] || (!edge.single && edge.carriageway) {
            continue;
        }
        let leg = Leg {
            edge: e,
            forward: edge.oneway > 0,
        };
        let (from, to) = match edge.single {
            true => (
                swap(network.start(leg), true),
                swap(network.end(leg), false),
            ),
            false => (None, None),
        };
        let lane = network.lane(leg);
        let length = lane.length();
        let (over_from, over_to) = (
            from.is_none()
                .then(|| {
                    two_way(
                        network.start(leg),
                        true,
                        lane.point(0.0),
                        lane.direction(0.0),
                    )
                })
                .flatten(),
            to.is_none()
                .then(|| {
                    let s = lane.length();
                    two_way(network.end(leg), false, lane.point(s), lane.direction(s))
                })
                .flatten(),
        );
        if from.is_none() && to.is_none() && over_from.is_none() && over_to.is_none() {
            continue;
        }
        let reach = RAMP_JOIN.min(0.4 * length);
        let y_reach = Y_JOIN.min(0.4 * length);
        let mut at: Vec<f32> = lane.at.clone();
        let steps = (reach / RAMP_STEP) as usize;
        for i in 1..steps.max((y_reach / RAMP_STEP) as usize) {
            let a = i as f32 * RAMP_STEP;
            at.extend([a, length - a]);
        }
        at.sort_by(f32::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        let smooth = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let points = (at.iter())
            .map(|&a| {
                let mut p = lane.point(a);
                if let Some((q, u)) = from {
                    p = (q + u * a).lerp(p, smooth(a / reach));
                }
                if let Some((q, u)) = to {
                    p = (q - u * (length - a)).lerp(p, smooth((length - a) / reach));
                }
                if let Some(over) = over_from {
                    p += over * (1.0 - smooth(a / y_reach));
                }
                if let Some(over) = over_to {
                    p += over * (1.0 - smooth((length - a) / y_reach));
                }
                p
            })
            .collect();
        // A road of several lanes shifts its turn lanes the same way.
        let turns = (!edge.single).then(|| {
            let shifted = |turn: &Lane| {
                let length = turn.length();
                let mut at = turn.at.clone();
                for i in 1..(y_reach / RAMP_STEP) as usize {
                    let a = i as f32 * RAMP_STEP;
                    at.extend([a, length - a]);
                }
                at.retain(|a| (0.0..=length).contains(a));
                at.sort_by(f32::total_cmp);
                at.dedup_by(|a, b| (*a - *b).abs() < 0.5);
                let points = (at.iter())
                    .map(|&a| {
                        let mut p = turn.point(a);
                        if let Some(over) = over_from {
                            p += over * (1.0 - smooth(a / y_reach));
                        }
                        if let Some(over) = over_to {
                            p += over * (1.0 - smooth((length - a) / y_reach));
                        }
                        p
                    })
                    .collect();
                Lane::new(points)
            };
            let turns = &edge.turns[usize::from(!leg.forward)];
            [0, 1].map(|k| turns[k].as_ref().map(shifted))
        });
        joined.push((leg, Lane::new(points), turns));
    }
    for (leg, lane, turns) in joined {
        let d = usize::from(!leg.forward);
        let edge = &mut network.edges[leg.edge as usize];
        match turns {
            Some(turns) => {
                edge.lanes[d] = lane;
                edge.turns[d] = turns;
            }
            // (The way back, never driven, the same line: a single-lane road's.)
            None => {
                edge.lanes[1 - d] = Lane::new(lane.points.iter().rev().copied().collect());
                edge.lanes[d] = lane;
            }
        }
    }
}

/// The turns slip lanes replace (user's decision): for each one-way single-lane chain
/// (through nodes of two edges) from a junction on road A to one on road B, every turn at
/// another junction from the last leg of the shortest way there from A's junction into
/// the first of the shortest way on to B's, each within `SLIP_REACH` along legal legs
/// (not slip lanes, not through the other end's junction), whose side
/// (`traffic/path.rs`'s `turn_side`, as drivers signal it) is the side the slip lane turns to
/// from its start to its end. Straight on and the other side stay, and so does a turn
/// that would leave no way on.
fn slip_turns(network: &Network) -> HashSet<(Leg, Leg)> {
    let edges = &network.edges;
    let slip = |e: u32| edges[e as usize].single && edges[e as usize].oneway != 0;
    let degree = |n: u32| network.nodes[n as usize].edges.len();
    // The legal legs (not slip lanes) leaving a node, or arriving at it.
    let legs_at = |n: u32, leaving: bool| {
        let node = &network.nodes[n as usize];
        (node.edges.iter())
            .filter(move |&&e| !slip(e))
            .flat_map(|&e| [true, false].map(|forward| Leg { edge: e, forward }))
            .filter(move |&leg| {
                let at = if leaving {
                    network.start(leg)
                } else {
                    network.end(leg)
                };
                at == n && network.legal(leg)
            })
    };
    // How far each node is from `from` along the legs (or to it, against them), up to
    // `SLIP_REACH`, not on past `past`.
    let reach = |from: u32, forward: bool, past: u32| {
        let mut far: HashMap<u32, f32> = HashMap::from([(from, 0.0)]);
        let mut heap = BinaryHeap::from([(std::cmp::Reverse(0u32), from)]);
        while let Some((std::cmp::Reverse(cm), n)) = heap.pop() {
            let d = cm as f32 / 100.0;
            if far.get(&n).is_some_and(|&f| f < d) || n == past {
                continue;
            }
            for leg in legs_at(n, forward) {
                let to = if forward {
                    network.end(leg)
                } else {
                    network.start(leg)
                };
                let e = d + network.lane(leg).length();
                if e <= SLIP_REACH && far.get(&to).is_none_or(|&f| e < f) {
                    far.insert(to, e);
                    heap.push((std::cmp::Reverse((e * 100.0) as u32), to));
                }
            }
        }
        far
    };
    let mut dropped = HashSet::new();
    for e in (0..edges.len() as u32).filter(|&e| slip(e)) {
        let first = Leg {
            edge: e,
            forward: edges[e as usize].oneway > 0,
        };
        let from = network.start(first);
        if degree(from) < 3 {
            continue;
        }
        // On through joints of two slip edges to its end.
        let mut legs = vec![first];
        while degree(network.end(*legs.last().unwrap())) == 2 && legs.len() < edges.len() {
            match network.ways(*legs.last().unwrap()).next() {
                Some(leg) if slip(leg.edge) && network.legal(leg) && leg.edge != e => {
                    legs.push(leg);
                }
                _ => break,
            }
        }
        let last = *legs.last().unwrap();
        let to = network.end(last);
        if degree(to) < 3 {
            continue;
        }
        let (u, v) = (network.lane(first), network.lane(last));
        // In the xz plane seen from above (x east, z south) a positive angle turns right.
        let right = u.direction(0.0).angle_to(v.direction(v.length())) > 0.0;
        let side = if right {
            LaneChoice::Right
        } else {
            LaneChoice::Left
        };
        // The corner: from A's junction on to the junction (not through B's) and from it on
        // to B's (not through A's), the turn being on both ways' shortest legs.
        let (after, before) = (reach(from, true, to), reach(to, false, from));
        for (&j, &there) in &after {
            if j == from || j == to || degree(j) < 3 || !before.contains_key(&j) {
                continue;
            }
            for into in legs_at(j, false) {
                let behind = after.get(&network.start(into)).copied();
                if behind.is_none_or(|b| b + network.lane(into).length() > there + 0.01) {
                    continue;
                }
                let cut: Vec<Leg> = legs_at(j, true)
                    .filter(|&out| out.edge != into.edge)
                    .filter(|&out| {
                        before
                            .get(&network.end(out))
                            .is_some_and(|&b| b + network.lane(out).length() <= before[&j] + 0.01)
                    })
                    .filter(|&out| super::turn_side(network, &[into, out]) == Some(side))
                    .collect();
                let left = (network.next(into))
                    .filter(|&out| !cut.contains(&out) && !dropped.contains(&(into, out)))
                    .count();
                if left > 0 {
                    dropped.extend(cut.into_iter().map(|out| (into, out)));
                }
            }
        }
    }
    dropped
}

/// Where the two ways' lanes before a narrow part must still be this far apart (centre to
/// centre), for a car waiting there to let one coming out pass (m)...
const WAIT_APART: f32 = 2.4;
/// ... and at least this far before the narrow part (m).
const WAIT_BEFORE: f32 = 5.0;

/// The narrow parts of the network: each a chain of single-lane edges through nodes of
/// two edges (a junction or a dead end ends it), where drivers wait for one another
/// (`traffic/narrows.rs`'s `admit`).
#[derive(Default)]
pub struct Narrows {
    pub parts: Vec<Narrow>,
    /// Which part each edge is in, if it's single-lane.
    of: Vec<Option<u32>>,
}

/// A narrow part: its legs one way through, and where drivers wait at each end.
pub struct Narrow {
    /// Its legs from `ends[0]` to `ends[1]`.
    pub legs: Vec<Leg>,
    pub ends: [NarrowEnd; 2],
    /// Its road's half width (m): the lane box players' cars count as inside in.
    pub half_width: f32,
}

/// One end of a narrow part.
pub struct NarrowEnd {
    pub node: u32,
    /// The waiting lines on the legs leading in there (not single-lane ones).
    pub lines: Vec<WaitingLine>,
}

/// Where drivers wait before a narrow part: where the wider road's two ways' lanes are
/// still `WAIT_APART` apart (or as far apart as that road's lanes are, `lane_offset`),
/// `WAIT_BEFORE` before the narrow part or more, back along the legs leading there (across
/// joints of two edges, as the lanes' merge, up to `MERGE` and `WAIT_BEFORE`). Where a
/// junction comes first (the merge cut short), on each leg into that junction instead
/// (as they would be at a narrow part starting there); with nothing behind, where they're
/// farthest apart, nearest the narrow part.
#[derive(Clone, Copy, Debug)]
pub struct WaitingLine {
    /// The leg into the narrow part's end.
    pub into: Leg,
    /// The leg the line is on (`into`, or this many legs before it on the way there), and
    /// how far along its lane (m).
    pub back: usize,
    pub leg: Leg,
    pub at: f32,
    /// How far before the narrow part it is, along the lanes (m), and how far apart the
    /// two ways' lanes are there (m).
    pub before: f32,
    pub apart: f32,
}

impl Narrows {
    fn new(network: &Network) -> Self {
        let edges = &network.edges;
        let mut of = vec![None; edges.len()];
        let mut parts = Vec::new();
        let reverse = |leg: Leg| Leg {
            edge: leg.edge,
            forward: !leg.forward,
        };
        // Two-way single-lane edges (one-way ones need no waiting).
        let narrow = |e: u32| edges[e as usize].single && edges[e as usize].oneway == 0;
        // On through a joint of two of them.
        let on = |leg: Leg| {
            let node = &network.nodes[network.end(leg) as usize];
            let next = network.ways(leg).next()?;
            (node.edges.len() == 2 && narrow(next.edge)).then_some(next)
        };
        for e in (0..edges.len()).filter(|&e| narrow(e as u32)) {
            if of[e].is_some() {
                continue;
            }
            let n = parts.len() as u32;
            // Back to its first leg, then on through it.
            let mut back = Leg {
                edge: e as u32,
                forward: false,
            };
            for _ in 0..edges.len() {
                match on(back) {
                    Some(leg) if leg.edge != e as u32 => back = leg,
                    _ => break,
                }
            }
            let mut legs = vec![reverse(back)];
            of[back.edge as usize] = Some(n);
            while let Some(leg) = on(*legs.last().unwrap()) {
                if of[leg.edge as usize].is_some() {
                    break;
                }
                of[leg.edge as usize] = Some(n);
                legs.push(leg);
            }
            let nodes = [network.end(back), network.end(*legs.last().unwrap())];
            let ends = nodes.map(|node| NarrowEnd {
                node,
                lines: (network.nodes[node as usize].edges.iter())
                    .filter(|&&edge| !edges[edge as usize].single)
                    .flat_map(|&edge| {
                        let ends = edges[edge as usize].ends;
                        [true, false]
                            .into_iter()
                            .filter(move |&forward| ends[usize::from(forward)] == node)
                            .map(move |forward| Leg { edge, forward })
                    })
                    .filter(|&leg| network.legal(leg))
                    .flat_map(|leg| waiting_lines(network, leg))
                    .collect(),
            });
            parts.push(Narrow {
                half_width: edges[e].width / 2.0,
                legs,
                ends,
            });
        }
        Self { parts, of }
    }

    /// The narrow part an edge is in.
    pub fn of(&self, edge: u32) -> Option<u32> {
        self.of.get(edge as usize).copied().flatten()
    }

    /// Whether a driver going along `route` enters a narrow part going from its leg `i`
    /// into the next: which, from which end, and its waiting line (`None` if it has none:
    /// from another narrow part; `Passed` if it's behind the route's first leg).
    pub fn entry(&self, route: &VecDeque<Leg>, i: usize) -> Option<Entry> {
        let (leg, next) = (route[i], *route.get(i + 1)?);
        let n = self.of(next.edge)?;
        if self.of(leg.edge) == Some(n) {
            return None;
        }
        let part = &self.parts[n as usize];
        let end = part.way(next)?;
        let mut line = AtLine::None;
        for l in part.ends[end].lines.iter().filter(|l| l.into == leg) {
            if l.back > i {
                line = AtLine::Passed;
            } else if route[i - l.back] == l.leg {
                return Some(Entry {
                    part: n,
                    end,
                    line: AtLine::Ahead(i - l.back, l.at),
                });
            }
        }
        Some(Entry { part: n, end, line })
    }
}

/// A driver's way into a narrow part (`Narrows::entry`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub part: u32,
    /// From which end (`Narrow::ends`).
    pub end: usize,
    pub line: AtLine,
}

/// Where a driver's waiting line is on its route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AtLine {
    /// On the route's leg with this index, this far along its lane (m).
    Ahead(usize, f32),
    /// Behind its first leg.
    Passed,
    /// None (coming from another narrow part).
    None,
}

impl Narrow {
    /// Which end a leg in it is driven from (0: from `ends[0]`).
    pub fn way(&self, leg: Leg) -> Option<usize> {
        let l = self.legs.iter().find(|l| l.edge == leg.edge)?;
        Some(usize::from(l.forward != leg.forward))
    }

    /// Whether a point is inside it: within its half width (and `margin`) of its middle.
    pub fn inside(&self, network: &Network, p: Vec2, margin: f32) -> bool {
        let reach = self.half_width + margin;
        self.legs.iter().any(|&leg| {
            let points = &network.lane(leg).points;
            points.windows(2).any(|w| {
                let d = w[1] - w[0];
                let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                p.distance_squared(w[0] + d * t) <= reach * reach
            })
        })
    }
}

/// How far the point `s` along `leg`'s lane is from the lane the other way (m).
pub fn lanes_apart(network: &Network, leg: Leg, s: f32) -> f32 {
    let p = network.lane(leg).point(s);
    let other = &network.edges[leg.edge as usize].lanes[usize::from(leg.forward)];
    (other.points.windows(2))
        .map(|w| {
            let d = w[1] - w[0];
            let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            p.distance(w[0] + d * t)
        })
        .fold(f32::INFINITY, f32::min)
}

/// Where drivers coming along `into` wait before the narrow part at its end
/// (`WaitingLine`): one line, or one on each leg into the junction behind.
fn waiting_lines(network: &Network, into: Leg) -> Vec<WaitingLine> {
    let reverse = |leg: Leg| Leg {
        edge: leg.edge,
        forward: !leg.forward,
    };
    let reach = MERGE + WAIT_BEFORE;
    // The legs back from the narrow part, and how far before it each one starts.
    let mut legs = vec![(into, network.lane(into).length())];
    while legs.last().unwrap().1 < reach {
        let &(leg, start) = legs.last().unwrap();
        let mut ways = network.ways(reverse(leg));
        let (Some(way), None) = (ways.next(), ways.next()) else {
            break;
        };
        let edge = &network.edges[way.edge as usize];
        if way.edge == into.edge || edge.single || legs.iter().any(|l| l.0.edge == way.edge) {
            break;
        }
        legs.push((reverse(way), start + network.lane(way).length()));
    }
    if let Some(line) = waiting_line(network, into, &legs, 0) {
        return vec![line];
    }
    // Cut short by a junction: on the legs into it.
    let (last, before) = *legs.last().unwrap();
    let junction = network.end(reverse(last));
    let ways: Vec<Leg> = (network.ways(reverse(last)))
        .filter(|way| !network.edges[way.edge as usize].single)
        .filter(|way| legs.iter().all(|l| l.0.edge != way.edge))
        .map(reverse)
        .filter(|&way| network.legal(way))
        .collect();
    if network.nodes[junction as usize].edges.len() > 2 && !ways.is_empty() {
        return (ways.into_iter())
            .map(|way| {
                let behind = [(way, network.lane(way).length())];
                let mut line = waiting_line(network, into, &behind, legs.len())
                    .or_else(|| widest(network, into, &behind, legs.len()))
                    .unwrap();
                line.before += before;
                line
            })
            .collect();
    }
    widest(network, into, &legs, 0).into_iter().collect()
}

/// The line at least `WAIT_BEFORE` before a narrow part, back along `legs` (each with how
/// far before the narrow part it starts; `back` legs before `into`), nearest the narrow
/// part where the two ways' lanes are `WAIT_APART` apart or as far as that road's lanes
/// are; none if they aren't within `MERGE`.
fn waiting_line(
    network: &Network,
    into: Leg,
    legs: &[(Leg, f32)],
    back: usize,
) -> Option<WaitingLine> {
    lines(network, into, legs, back).find(|line| {
        let width = network.edges[line.leg.edge as usize].width;
        let natural = 2.0 * lane_offset(width).unwrap_or(LANE_LEAST);
        line.apart >= WAIT_APART.min(natural - 0.05)
    })
}

/// Where the two ways' lanes are farthest apart along `legs` (as `waiting_line`), nearest
/// the narrow part.
fn widest(network: &Network, into: Leg, legs: &[(Leg, f32)], back: usize) -> Option<WaitingLine> {
    let all: Vec<WaitingLine> = lines(network, into, legs, back).collect();
    let most = all.iter().map(|l| l.apart).fold(0.0, f32::max);
    all.into_iter().find(|l| l.apart >= most - 0.05)
}

/// Lines every 0.25 m back along `legs` from `WAIT_BEFORE` before the narrow part (each
/// leg with how far before the narrow part it starts) to `MERGE` beyond that, or as far as
/// they go.
fn lines<'a>(
    network: &'a Network,
    into: Leg,
    legs: &'a [(Leg, f32)],
    back: usize,
) -> impl Iterator<Item = WaitingLine> + 'a {
    let first = legs
        .first()
        .map_or(0.0, |l| l.1 - network.lane(l.0).length());
    let farthest = legs.last().unwrap().1.min(first + MERGE + WAIT_BEFORE);
    let steps = ((farthest - first - WAIT_BEFORE).max(0.0) / 0.25).ceil() as usize;
    (0..=steps).map(move |k| {
        let before = (first + WAIT_BEFORE + k as f32 * 0.25).min(farthest);
        let i = legs
            .iter()
            .position(|l| l.1 >= before)
            .unwrap_or(legs.len() - 1);
        let (leg, start) = legs[i];
        let at = (start - before).max(0.0);
        WaitingLine {
            into,
            back: back + i,
            leg,
            at,
            before,
            apart: lanes_apart(network, leg, at),
        }
    })
}

/// A line `offsets` (one per point) to the right of `points` (in the xz plane, x east and
/// z south, seen from above with y up: right of the direction of travel).
fn offset_line(points: &[Vec2], offsets: &[f32]) -> Vec<Vec2> {
    let right = |d: Vec2| Vec2::new(-d.y, d.x);
    let n = points.len();
    (0..n)
        .map(|i| {
            let before = (i > 0).then(|| (points[i] - points[i - 1]).normalize_or_zero());
            let after = (i + 1 < n).then(|| (points[i + 1] - points[i]).normalize_or_zero());
            let direction = match (before, after) {
                (Some(a), Some(b)) => (a + b).normalize_or(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => Vec2::X,
            };
            // Mitred, but not by more than twice on a sharp corner.
            let stretch = before
                .map(|a| 1.0 / a.dot(direction).max(0.5))
                .unwrap_or(1.0);
            points[i] + right(direction) * offsets[i] * stretch
        })
        .collect()
}

/// The parts of a line (its points and how far along each is) where `inside` holds, each
/// ending where the line leaves (found to a centimetre by halving).
fn clip_inside(
    points: &[Vec2],
    along: &[f32],
    inside: impl Fn(Vec2) -> bool,
) -> Vec<(Vec<Vec2>, Vec<f32>)> {
    // Between point i (inside) and j (outside): where it leaves.
    let leaves = |i: usize, j: usize| {
        let (mut t_in, mut t_out) = (0.0, 1.0);
        while (t_out - t_in) * points[i].distance(points[j]) > 0.01 {
            let t = (t_in + t_out) / 2.0;
            if inside(points[i].lerp(points[j], t)) {
                t_in = t;
            } else {
                t_out = t;
            }
        }
        (
            points[i].lerp(points[j], t_in),
            along[i] + (along[j] - along[i]) * t_in,
        )
    };
    let mut parts = Vec::new();
    let mut part: (Vec<Vec2>, Vec<f32>) = Default::default();
    let push = |part: &mut (Vec<Vec2>, Vec<f32>), (p, a): (Vec2, f32)| {
        if part.0.last() != Some(&p) {
            part.0.push(p);
            part.1.push(a);
        }
    };
    for (i, &p) in points.iter().enumerate() {
        let now = inside(p);
        if i > 0 && now != inside(points[i - 1]) {
            push(
                &mut part,
                if now {
                    leaves(i, i - 1)
                } else {
                    leaves(i - 1, i)
                },
            );
            if !now {
                parts.push(std::mem::take(&mut part));
            }
        }
        if now {
            push(&mut part, (p, along[i]));
        }
    }
    if !part.0.is_empty() {
        parts.push(part);
    }
    parts
}

/// The speed limits every `LIMIT_STEP` along a stretch of `road`.
fn limits(road: &Road, points: &[Vec2], length: f32, houses: &Houses) -> Vec<f32> {
    let count = (length / LIMIT_STEP).round() as usize + 1;
    let lane = Lane::new(points.to_vec());
    (0..count)
        .map(|i| {
            let at = || lane.point(i as f32 * LIMIT_STEP);
            speed(road, || houses.built_up(at()))
        })
        .collect()
}

/// What drivers aim at on `road` (m/s): the motorway's advised speed, its slip roads' pace, else
/// the limit (`limit`), lower where it's `built_up`.
pub(crate) fn speed(road: &Road, built_up: impl FnOnce() -> bool) -> f32 {
    if road.shoulder {
        MOTORWAY
    } else if road.class == RoadClass::Motorway && road.oneway != 0 {
        RAMP
    } else {
        limit(road.width, !road.kind.paved(), built_up())
    }
}

/// The speed limit (m/s) on a two-way road `width` wide (also the road markings' sight
/// distances): by its width, lower unpaved and in a built-up area.
pub(crate) fn limit(width: f32, unpaved: bool, built_up: bool) -> f32 {
    let mut limit = if width >= 6.0 {
        kmh(100.0)
    } else if width >= 4.5 {
        kmh(80.0)
    } else {
        kmh(60.0)
    };
    if unpaved {
        limit = limit.min(kmh(50.0));
    }
    if built_up {
        limit = limit.min(if width < RESIDENTIAL_WIDTH {
            kmh(30.0)
        } else {
            kmh(50.0)
        });
    }
    limit
}

/// The houses' middles in a grid, for counting them around a point: where a road is in a
/// built-up area (`built_up`: speed limits, and the road markings' village rules).
pub(crate) struct Houses {
    origin: Vec2,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<Vec2>>,
}

impl Houses {
    const CELL: f32 = 50.0;

    pub(crate) fn new(terrain: &Terrain) -> Self {
        Self::of(terrain.bounds(), Self::middles_of(terrain))
    }

    /// Of the houses with these `middles` on a map with these bounds.
    pub(crate) fn of((origin, hi): (Vec2, Vec2), middles: Vec<Vec2>) -> Self {
        let columns = ((hi.x - origin.x) / Self::CELL).ceil() as usize + 1;
        let rows = ((hi.y - origin.y) / Self::CELL).ceil() as usize + 1;
        let mut houses = Self {
            origin,
            columns,
            rows,
            cells: vec![Vec::new(); columns * rows],
        };
        for middle in middles {
            if let Some(cell) = houses.cell(middle) {
                houses.cells[cell].push(middle);
            }
        }
        houses
    }

    /// The middles of all of the map's houses (a streamed map's are its layer's).
    pub(crate) fn middles_of(terrain: &Terrain) -> Vec<Vec2> {
        match terrain.overview() {
            Some(overview) => overview.middles.clone(),
            None => Self::middles(terrain),
        }
    }

    /// The middles of a whole map's houses (each its outline's mean).
    pub(crate) fn middles(terrain: &Terrain) -> Vec<Vec2> {
        (terrain.buildings.iter())
            .map(|building| {
                let n = building.outline.len().max(1) as f32;
                building.outline.iter().copied().sum::<Vec2>() / n
            })
            .collect()
    }

    fn cell(&self, p: Vec2) -> Option<usize> {
        let c = ((p - self.origin) / Self::CELL).floor();
        (c.x >= 0.0 && c.y >= 0.0 && (c.x as usize) < self.columns && (c.y as usize) < self.rows)
            .then(|| c.y as usize * self.columns + c.x as usize)
    }

    /// Whether `p` is in a built-up area: `BUILT_HOUSES` houses within `BUILT_RADIUS`.
    pub(crate) fn built_up(&self, p: Vec2) -> bool {
        self.count(p, BUILT_RADIUS) >= BUILT_HOUSES
    }

    fn count(&self, p: Vec2, radius: f32) -> usize {
        let low = ((p - radius - self.origin) / Self::CELL)
            .floor()
            .max(Vec2::ZERO);
        let high = ((p + radius - self.origin) / Self::CELL).floor();
        let mut count = 0;
        for row in low.y as usize..=(high.y.max(0.0) as usize).min(self.rows - 1) {
            for column in low.x as usize..=(high.x.max(0.0) as usize).min(self.columns - 1) {
                count += self.cells[row * self.columns + column]
                    .iter()
                    .filter(|h| h.distance_squared(p) < radius * radius)
                    .count();
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::RoadClass;

    #[test]
    fn the_roads_make_a_network_with_limits() {
        let terrain = Terrain::baked();
        let start = std::time::Instant::now();
        let network = Network::new(&terrain);
        let elapsed = start.elapsed();
        let total: f32 = network.edges.iter().map(|e| e.length).sum();
        let mut by_limit: HashMap<u32, f32> = HashMap::new();
        for edge in &network.edges {
            for &limit in &edge.limits {
                *by_limit.entry((limit * 3.6).round() as u32).or_default() +=
                    edge.length / edge.limits.len() as f32;
            }
        }
        let mut by_limit: Vec<_> = by_limit.into_iter().collect();
        by_limit.sort_by_key(|&(limit, _)| limit);
        let junctions = network.nodes.iter().filter(|n| n.edges.len() > 2).count();
        let dead_ends = network.nodes.iter().filter(|n| n.edges.len() == 1).count();
        println!(
            "{} edges, {:.0} km, {} nodes ({junctions} junctions, {dead_ends} dead ends) in {elapsed:?}",
            network.edges.len(),
            total / 1000.0,
            network.nodes.len()
        );
        for (limit, length) in by_limit {
            println!("{limit:>4} km/h: {:.1} km", length / 1000.0);
        }
        assert!(junctions > 100 && total > 50e3);
        // Every lane is as long as its stretch, give or take the corners.
        for edge in &network.edges {
            for lane in &edge.lanes {
                assert!((lane.length() - edge.length).abs() < 0.3 * edge.length + 5.0);
            }
        }
    }

    #[test]
    fn lanes_keep_right() {
        let line = [Vec2::ZERO, Vec2::new(0.0, -10.0), Vec2::new(10.0, -10.0)];
        // Heading north (-z), the right is east (+x).
        let lane = Lane::new(offset_line(&line, &[1.5; 3]));
        assert!((lane.points[0] - Vec2::new(1.5, 0.0)).length() < 1e-5);
        // Turning right onto east, the right is south (+z): the inside of the corner.
        assert!((lane.points[2] - Vec2::new(10.0, -8.5)).length() < 1e-5);
        assert!((lane.point(lane.length()) - lane.points[2]).length() < 1e-5);
    }

    /// On roads with a lane layout and next to them, the through lanes run on across the
    /// joints where two roads meet (apart only by as much as the roads bend there, as
    /// everywhere: the lanes aren't mitred at an edge's ends), also where the width steps;
    /// the pockets' legs have turn lanes.
    #[test]
    fn lanes_run_on_across_joints_by_turn_lanes() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let layouts = Layouts::new(&terrain);
        let with_layout = |e: u32| {
            let r = network.edges[e as usize].road as usize;
            RoadLanes::of(&terrain.roads[r], layouts.get(r)).is_some()
        };
        let (mut joints, mut worst) = (0, 0.0f32);
        for (n, node) in network.nodes.iter().enumerate() {
            let &[a, b] = node.edges.as_slice() else {
                continue;
            };
            if a == b || !(with_layout(a) || with_layout(b)) {
                continue;
            }
            for forward in [true, false] {
                let into = Leg { edge: a, forward };
                if network.end(into) != n as u32 || !network.legal(into) {
                    continue;
                }
                let Some(out) = network.next(into).next() else {
                    continue;
                };
                let (u, v) = (network.lane(into), network.lane(out));
                let bend = u.direction(u.length()).angle_to(v.direction(0.0)).abs();
                let gap = u.points.last().unwrap().distance(v.points[0]);
                worst = worst.max(gap - 3.5 * bend);
                joints += 1;
            }
        }
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        let (mut left, mut right) = (0, 0);
        for leg in legs {
            left += usize::from(network.turn_lane(leg, LaneChoice::Left).is_some());
            right += usize::from(network.turn_lane(leg, LaneChoice::Right).is_some());
        }
        println!(
            "{joints} joints by roads with lanes: {worst:.3} m apart at worst (beyond bends); \
             {left} legs with a left-turn lane, {right} with a right-turn lane"
        );
        assert!(joints > 50 && worst < 0.1, "{worst} m");
        assert!(left > 40 && right >= 2);
    }

    /// Where traffic's network stops though a road for cars goes on, and the single-lane
    /// stretches (car roads under `MIN_WIDTH`, residential and up) that cause most of
    /// those (the pinch points on through roads). Prints both lists; there are none such
    /// but into single-lane stretches longer than `LONG` (left out; two in the north),
    /// dead ends, neither at the Baunach bridge and Itzgrundstraße in Daschendorf nor at
    /// the motorway's two-way links where slip roads go on. Single-lane edges have one line
    /// both ways, and the wider roads' lanes run into it at the joints.
    #[test]
    fn narrow_roads_and_the_dead_ends_they_leave() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let frame = terrain.frame.expect("Gerach has its frame");
        let geo = |p: Vec2| frame.to_geo((p.x as f64, p.y as f64));
        let key = |p: Vec2| ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32);
        // Roads that go on: for cars, not service roads or tracks.
        let goes_on = |road: &Road| {
            road.for_cars() && !matches!(road.class, RoadClass::Service | RoadClass::Track)
        };
        let narrow = |road: &Road| {
            road.for_cars() && road.width < MIN_WIDTH && road.class <= RoadClass::Residential
        };
        let mut at: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (r, road) in terrain.roads.iter().enumerate() {
            if goes_on(road) {
                for &p in &road.points {
                    let roads = at.entry(key(p)).or_default();
                    if roads.last() != Some(&r) {
                        roads.push(r);
                    }
                }
            }
        }
        let describe = |r: usize| {
            let road = &terrain.roads[r];
            format!(
                "#{r} {:?} {:.1} m lanes {} oneway {}",
                road.class, road.width, road.lanes, road.oneway
            )
        };

        // (a) Dead ends with a road going on.
        let mut dead_ends: Vec<Vec2> = Vec::new();
        let mut long_narrow = 0;
        for (n, node) in network.nodes.iter().enumerate() {
            let &[e] = node.edges.as_slice() else {
                continue;
            };
            let edge = &network.edges[e as usize];
            let road = &terrain.roads[edge.road as usize];
            let end = usize::from(edge.ends[1] == n as u32);
            let i = road.along.partition_point(|&a| a < edge.along[end] - 1e-3);
            let p = road.points[i.min(road.points.len() - 1)];
            // (Where the network ends near the map's edge, it ends.)
            if !terrain.within(p, EDGE_BARRICADES + EDGE_IN + 2.0) {
                continue;
            }
            let others: Vec<usize> = (at.get(&key(p)).into_iter().flatten())
                .copied()
                .filter(|&r| r != edge.road as usize)
                .collect();
            if others.is_empty() {
                continue;
            }
            // (Into a single-lane stretch longer than `LONG`, left out of the network: the
            // user's decision. The north of the bigger Gerach has two.)
            let in_network = |r: usize| network.edges.iter().any(|e| e.road as usize == r);
            if (others.iter()).all(|&r| narrow(&terrain.roads[r]) && !in_network(r)) {
                eprintln!(
                    "dead end at ({:.0}, {:.0}) into a long single-lane stretch",
                    p.x, p.y
                );
                long_narrow += 1;
                continue;
            }
            let (lat, lon) = geo(p);
            eprintln!(
                "dead end at ({:.0}, {:.0}) {lat:.5} {lon:.5}, {}; goes on: {}",
                p.x,
                p.y,
                describe(edge.road as usize),
                others
                    .iter()
                    .map(|&r| describe(r))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            dead_ends.push(p);
        }
        eprintln!("{} dead ends where a road goes on", dead_ends.len());
        assert!(dead_ends.is_empty());
        assert!(
            long_narrow <= 2,
            "{long_narrow} dead ends into long single-lane stretches"
        );

        // (b) Single-lane stretches: narrow roads chained where exactly two of them meet.
        let narrows: Vec<usize> = (0..terrain.roads.len())
            .filter(|&r| narrow(&terrain.roads[r]))
            .collect();
        let narrow_at = |p: Vec2| -> Vec<usize> {
            (at.get(&key(p)).into_iter().flatten())
                .copied()
                .filter(|&r| narrow(&terrain.roads[r]))
                .collect()
        };
        let ends = |r: usize| {
            let points = &terrain.roads[r].points;
            [points[0], points[points.len() - 1]]
        };
        let mut seen = vec![false; terrain.roads.len()];
        let mut stretches = 0;
        for &first in &narrows {
            if seen[first] {
                continue;
            }
            // Gather the chain both ways from `first`.
            let mut chain = vec![first];
            seen[first] = true;
            let mut joints_with_more = 0;
            let mut stack = vec![first];
            while let Some(r) = stack.pop() {
                for p in ends(r) {
                    let here = narrow_at(p);
                    if here.len() != 2 {
                        continue;
                    }
                    if at[&key(p)].len() > 2 {
                        joints_with_more += 1;
                    }
                    for &o in &here {
                        if !seen[o] && ends(o).iter().any(|&q| key(q) == key(p)) {
                            seen[o] = true;
                            chain.push(o);
                            stack.push(o);
                        }
                    }
                }
            }
            chain.sort();
            let length: f32 = (chain.iter())
                .map(|&r| *terrain.roads[r].along.last().unwrap())
                .sum();
            let oneway = match chain
                .iter()
                .filter(|&&r| terrain.roads[r].oneway != 0)
                .count()
            {
                0 => "two-way",
                n if n == chain.len() => "one-way",
                _ => "mixed",
            };
            // Other car roads meeting it inside (not at its ends): a junction inside.
            let inside = (chain.iter())
                .flat_map(|&r| {
                    let points = &terrain.roads[r].points;
                    points[1..points.len() - 1].iter().copied()
                })
                .filter(|&p| at[&key(p)].len() > 1)
                .count();
            let p = terrain.roads[chain[0]].points[0];
            let (lat, lon) = geo(p);
            let classes: Vec<_> = chain.iter().map(|&r| terrain.roads[r].class).collect();
            eprintln!(
                "narrow {length:.0} m {oneway} at ({:.0}, {:.0}) {lat:.5} {lon:.5}: roads {chain:?} \
                 {classes:?}{}{}",
                p.x,
                p.y,
                if joints_with_more > 0 {
                    ", joints with other roads"
                } else {
                    ""
                },
                if inside > 0 {
                    ", roads meet inside"
                } else {
                    ""
                },
            );
            stretches += 1;
        }
        eprintln!("{stretches} single-lane stretches");

        // The pinch points: no dead end at either.
        for (name, lat, lon) in [
            ("the Baunach bridge", 49.98847, 10.85255),
            ("Itzgrundstraße in Daschendorf", 50.00456, 10.8742),
        ] {
            let (x, z) = frame.to_local(lat, lon);
            let spot = Vec2::new(x as f32, z as f32);
            let near = dead_ends.iter().filter(|p| p.distance(spot) < 60.0).count();
            eprintln!("{name}: {near} dead ends within 60 m");
            assert_eq!(near, 0, "{name}");
        }

        // Single-lane edges: one line both ways (on the centreline).
        let singles: Vec<&Edge> = network.edges.iter().filter(|e| e.single).collect();
        let two_way: Vec<&&Edge> = singles.iter().filter(|e| e.oneway == 0).collect();
        let length: f32 = two_way.iter().map(|e| e.length).sum();
        eprintln!(
            "{} single-lane edges, {} two-way, {length:.0} m",
            singles.len(),
            two_way.len()
        );
        assert!(two_way.len() >= 8 && length > 300.0);
        for edge in &singles {
            let road = &terrain.roads[edge.road as usize];
            assert!(narrow(road), "{}", describe(edge.road as usize));
            let [there, back] = &edge.lanes;
            for (p, q) in there.points.iter().zip(back.points.iter().rev()) {
                assert!(p.distance(*q) < 1e-3);
            }
        }
        // Where a wider road meets a single-lane one, its lanes run into the middle: apart
        // only by the bend there (as `lanes_run_on_across_joints_by_turn_lanes`).
        let (mut joints, mut worst) = (0, 0.0f32);
        for (n, node) in network.nodes.iter().enumerate() {
            let &[a, b] = node.edges.as_slice() else {
                continue;
            };
            if a == b || network.edges[a as usize].single == network.edges[b as usize].single {
                continue;
            }
            for (edge, forward) in [a, b].into_iter().flat_map(|e| [(e, true), (e, false)]) {
                let into = Leg { edge, forward };
                if network.end(into) != n as u32 || !network.legal(into) {
                    continue;
                }
                let Some(out) = network.next(into).next() else {
                    continue;
                };
                let (u, v) = (network.lane(into), network.lane(out));
                let bend = u.direction(u.length()).angle_to(v.direction(0.0)).abs();
                let gap = u.points.last().unwrap().distance(v.points[0]);
                worst = worst.max(gap - 3.5 * bend);
                joints += 1;
            }
        }
        eprintln!(
            "{joints} ways across joints into single-lane roads: {worst:.3} m apart at worst"
        );
        assert!(joints >= 8 && worst < 0.1, "{worst} m");
    }

    /// One-way roads give only their legal legs, also where U-turns would be made; where
    /// one ends with nothing legal on it's at the map's edge or stranded (a rest area's
    /// branch: no one goes there; printed: how many one-way
    /// edges, such ends and nodes nobody may leave); the motorway's carriageways run along
    /// their points with the other way on their left (driving on the right); every turn a
    /// slip lane replaces (printed) is on its side, and Reckendorf's right turn from the
    /// B 279 at the main junction is one of them.
    /// Traffic never reaches the map's edge barricades: every lane (turn lanes too) ends
    /// `EDGE_IN` inside them, give or take a lane's offset.
    #[test]
    fn the_network_ends_short_of_the_edge_barricades() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let mut ends = 0;
        for edge in &network.edges {
            for lane in edge
                .lanes
                .iter()
                .chain(edge.turns.iter().flatten().flatten())
            {
                for &p in &lane.points {
                    assert!(
                        terrain.within(p, EDGE_BARRICADES + EDGE_IN - 6.0),
                        "a lane at {p}"
                    );
                }
                ends +=
                    usize::from(!terrain.within(lane.points[0], EDGE_BARRICADES + EDGE_IN + 6.0));
            }
        }
        println!("{ends} lanes start where the network ends at the edge");
        assert!(ends > 10);
    }

    #[test]
    fn one_way_roads_are_driven_one_way() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let frame = terrain.frame.expect("Gerach has its frame");
        let geo = |p: Vec2| frame.to_geo((p.x as f64, p.y as f64));
        let edges = &network.edges;
        let legs = || {
            (0..edges.len() as u32)
                .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
        };
        let oneway = edges.iter().filter(|e| e.oneway != 0).count();
        let slips = edges.iter().filter(|e| e.oneway != 0 && e.single).count();
        for (edge, e) in edges.iter().enumerate() {
            assert_eq!(
                e.oneway, terrain.roads[e.road as usize].oneway,
                "edge {edge}"
            );
        }
        // Nothing against a one-way road, also turning back.
        let mut ends = Vec::new();
        for leg in legs() {
            assert!(network.next(leg).all(|next| network.legal(next)));
            assert!(
                network
                    .turn_back(leg)
                    .is_none_or(|back| network.legal(back))
            );
            if network.legal(leg)
                && network.next(leg).next().is_none()
                && network.turn_back(leg).is_none()
            {
                ends.push(leg);
            }
        }
        let mut rest_areas = 0;
        for &leg in &ends {
            let p = *network.lane(leg).points.last().unwrap();
            let (lat, lon) = geo(p);
            let margin = terrain.edge_distance(p);
            eprintln!(
                "one-way end at ({:.0}, {:.0}) {lat:.5} {lon:.5}, {margin:.0} m in",
                p.x, p.y
            );
            // (Or where it runs on into a service road, which isn't in the network: a
            // rest area's branch off the motorway.)
            let road = &terrain.roads[edges[leg.edge as usize].road as usize];
            let into = road.runs_into[usize::from(leg.forward)];
            // No one is routed there or appears there (`stranded`), so no one is taken
            // off in sight.
            if into.is_some_and(|(r, _)| terrain.roads[r].class == RoadClass::Service) {
                eprintln!("  into a service road (a rest area)");
                assert!(network.stranded.contains(&leg), "stranded");
                rest_areas += 1;
                continue;
            }
            // (Where the network ends, short of the edge barricades.)
            assert!(
                (EDGE_BARRICADES..EDGE_BARRICADES + EDGE_IN + 5.0).contains(&margin),
                "a one-way road ends {margin} m inside the map"
            );
        }
        assert!(rest_areas <= 3, "{rest_areas} one-way ends at rest areas");
        // No turn from one slip road into another turns back (`hairpins`): off the
        // motorway and straight back on, at a walk.
        let slip =
            |leg: Leg| edges[leg.edge as usize].single && edges[leg.edge as usize].oneway != 0;
        let mut hairpins = 0;
        for leg in legs().filter(|&leg| network.legal(leg) && slip(leg)) {
            let lane = network.lane(leg);
            let out = lane.direction(lane.length());
            for next in network.next(leg).filter(|&next| slip(next)) {
                assert!(out.angle_to(network.lane(next).direction(0.0)).abs() <= HAIRPIN);
            }
            hairpins += network
                .dropped
                .iter()
                .filter(|d| d.0 == leg && slip(d.1))
                .count();
        }
        eprintln!("{hairpins} hairpins dropped");
        assert!(hairpins >= 2);
        // Only what leads there is stranded: the motorway's carriageways never are.
        eprintln!("{} legs stranded", network.stranded.len());
        assert!(network.stranded.len() <= 3 * rest_areas);
        for &leg in &network.stranded {
            assert!(!edges[leg.edge as usize].carriageway);
        }
        // Nodes legal legs reach but none leaves (other than such ends) and nodes none
        // reaches though legs leave (drivers only spawn there).
        let (mut sinks, mut sources) = (0, 0);
        for n in 0..network.nodes.len() as u32 {
            let arrive = legs().any(|l| network.legal(l) && network.end(l) == n);
            let leave = legs().any(|l| network.legal(l) && network.start(l) == n);
            sinks += usize::from(arrive && !leave);
            sources += usize::from(leave && !arrive);
        }
        eprintln!(
            "{oneway} one-way edges ({slips} single-lane), {} ends with nothing legal on, \
             {sinks} nodes nobody leaves, {sources} nobody reaches",
            ends.len()
        );
        assert!(oneway >= 40 && slips >= 10);
        assert_eq!(sinks, ends.len());

        // The carriageways (one-way motorway edges a lane each way wide at least): the
        // nearest one going the other way within 60 m is on the left.
        let carriageways: Vec<usize> = (0..edges.len())
            .filter(|&e| edges[e].oneway != 0 && !edges[e].single)
            .filter(|&e| terrain.roads[edges[e].road as usize].class == RoadClass::Motorway)
            .collect();
        let legal = |e: usize| Leg {
            edge: e as u32,
            forward: edges[e].oneway > 0,
        };
        let (mut left, mut right) = (0, 0);
        for &e in &carriageways {
            let lane = network.lane(legal(e));
            let (p, d) = (
                lane.point(lane.length() / 2.0),
                lane.direction(lane.length() / 2.0),
            );
            let other = (carriageways.iter())
                .flat_map(|&o| {
                    network
                        .lane(legal(o))
                        .points
                        .windows(2)
                        .map(|w| (w[0], w[1]))
                })
                .filter(|&(a, b)| (b - a).normalize_or_zero().dot(d) < -0.7)
                .map(|(a, b)| {
                    let t =
                        ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                    a + (b - a) * t
                })
                .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
                .filter(|q| q.distance(p) < 60.0);
            if let Some(q) = other {
                // Seen from above (x east, z south), right of `d` is (-d.y, d.x).
                if (q - p).dot(Vec2::new(-d.y, d.x)) > 0.0 {
                    right += 1;
                } else {
                    left += 1;
                }
            }
        }
        eprintln!(
            "{} carriageway edges: the other way on the left of {left}, on the right of {right}",
            carriageways.len()
        );
        assert!(left > 20 && right == 0);

        // The turns slip lanes replace.
        let mut reckendorf = false;
        let (x, z) = frame.to_local(50.0336, 10.8252);
        let spot = Vec2::new(x as f32, z as f32);
        let mut dropped: Vec<&(Leg, Leg)> = network.dropped.iter().collect();
        dropped.sort_by_key(|(a, b)| (a.edge, b.edge));
        for &(into, out) in dropped {
            let p = *network.lane(into).points.last().unwrap();
            let (lat, lon) = geo(p);
            let road = |leg: Leg| {
                let r = edges[leg.edge as usize].road as usize;
                format!("#{r} {:?}", terrain.roads[r].class)
            };
            let side = super::super::turn_side(&network, &[into, out]);
            eprintln!(
                "dropped at ({:.0}, {:.0}) {lat:.5} {lon:.5}: {} into {}, {side:?}",
                p.x,
                p.y,
                road(into),
                road(out)
            );
            assert!(side.is_some());
            assert!(network.next(into).next().is_some(), "a way on is left");
            reckendorf |= p.distance(spot) < 150.0 && side == Some(LaneChoice::Right);
        }
        assert!(reckendorf, "Reckendorf's right turn");
    }

    /// The narrow parts (chains of single-lane edges) and their waiting lines: each line
    /// on the wider road leading in, where its two ways' lanes are still `WAIT_APART` apart
    /// and `WAIT_BEFORE` before the narrow part, else as near that as the road allows
    /// (printed: how often, and how many lines are behind a junction). Every single-lane
    /// edge is in one part; the Baunach bridge is one part (3 edges) with lines where the
    /// lanes are 2.4 m apart at both ends (behind a junction at one).
    #[test]
    fn narrow_parts_have_waiting_lines() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let narrows = &network.narrows;
        let frame = terrain.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(49.98847, 10.85255);
        let bridge = Vec2::new(x as f32, z as f32);
        let (mut lines, mut short, mut behind, mut baunach) = (0, 0, 0, None);
        for (n, part) in narrows.parts.iter().enumerate() {
            let length: f32 = part.legs.iter().map(|&l| network.lane(l).length()).sum();
            for &leg in &part.legs {
                assert_eq!(narrows.of(leg.edge), Some(n as u32));
                assert_eq!(part.way(leg), Some(0));
            }
            let degree = |end: &NarrowEnd| network.nodes[end.node as usize].edges.len();
            let mut said = Vec::new();
            for end in &part.ends {
                for line in &end.lines {
                    let proper = line.apart >= WAIT_APART - 0.01 && line.before >= WAIT_BEFORE;
                    assert!((lanes_apart(&network, line.leg, line.at) - line.apart).abs() < 1e-3);
                    lines += 1;
                    short += usize::from(!proper);
                    behind += usize::from(
                        network.nodes[network.end(line.leg) as usize].edges.len() > 2
                            && line.back > 0,
                    );
                    said.push(format!(
                        "{:.1} m before, {} legs back, {:.2} m apart{}",
                        line.before,
                        line.back,
                        line.apart,
                        if proper { "" } else { " (not properly)" }
                    ));
                }
            }
            eprintln!(
                "part {n}: {} legs, {length:.0} m, ends of {} and {} edges; lines: {}",
                part.legs.len(),
                degree(&part.ends[0]),
                degree(&part.ends[1]),
                said.join("; ")
            );
            if part.inside(&network, bridge, 0.0) {
                baunach = Some(n);
            }
        }
        let singles = (network.edges.iter())
            .filter(|e| e.single && e.oneway == 0)
            .count();
        let covered: usize = narrows.parts.iter().map(|p| p.legs.len()).sum();
        eprintln!(
            "{} narrow parts of {singles} single-lane edges; {lines} waiting lines, {short} where \
             the lanes aren't {WAIT_APART} m apart, {behind} behind a junction",
            narrows.parts.len()
        );
        assert_eq!(covered, singles);
        let part = &narrows.parts[baunach.expect("the Baunach bridge is a narrow part")];
        assert_eq!(part.legs.len(), 3);
        for end in &part.ends {
            assert!(!end.lines.is_empty());
            for line in &end.lines {
                assert!(line.apart >= WAIT_APART - 0.01, "{line:?}");
                assert!(
                    (WAIT_BEFORE..2.0 * MERGE).contains(&line.before),
                    "{line:?}"
                );
            }
        }
    }

    /// Nothing crosses the motorway at grade: where another edge's lane crosses a
    /// carriageway's without a junction (no node shared), one runs on a bridge's deck well
    /// above the other. OSM maps an underpass with only the lower way, in a tunnel: the
    /// bake makes the carriageway a bridge there (the reported one: an unclassified road
    /// under both carriageways near x 11023, z -8900).
    #[test]
    fn nothing_crosses_the_motorway_at_grade() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let lanes = |e: &Edge| -> Vec<Vec<Vec2>> {
            (e.lanes.iter().chain(e.turns.iter().flatten().flatten()))
                .map(|l| l.points.clone())
                .collect()
        };
        let bounds = |e: &Edge| {
            let all = lanes(e);
            let points = all.iter().flatten();
            let lo = points.clone().fold(Vec2::MAX, |a, &p| a.min(p));
            let hi = points.fold(Vec2::MIN, |a, &p| a.max(p));
            (lo, hi)
        };
        let boxes: Vec<(Vec2, Vec2)> = network.edges.iter().map(bounds).collect();
        // The surface an edge's lane is on at `p`: its bridge's deck, or under any.
        let level = |e: &Edge, p: Vec2| {
            let y = if e.bridge {
                f32::INFINITY
            } else {
                f32::NEG_INFINITY
            };
            terrain.ground(p.x, p.y, y).height
        };
        let reported = Vec2::new(11023.0, -8900.0);
        let (mut crossings, mut near_reported, mut least) = (0, 0, f32::INFINITY);
        for (a, carriageway) in network.edges.iter().enumerate() {
            if !carriageway.carriageway {
                continue;
            }
            let (lo, hi) = boxes[a];
            for (b, other) in network.edges.iter().enumerate() {
                let (olo, ohi) = boxes[b];
                if other.carriageway
                    || other.ends.iter().any(|n| carriageway.ends.contains(n))
                    || olo.cmpgt(hi).any()
                    || ohi.cmplt(lo).any()
                {
                    continue;
                }
                for (s, t) in lanes(carriageway)
                    .iter()
                    .flat_map(|l| l.windows(2))
                    .flat_map(|s| lanes(other).into_iter().map(move |o| (s, o)))
                {
                    for t in t.windows(2) {
                        let (r, q) = (s[1] - s[0], t[1] - t[0]);
                        let d = r.perp_dot(q);
                        if d.abs() < 1e-9 {
                            continue;
                        }
                        let u = (t[0] - s[0]).perp_dot(q) / d;
                        let v = (t[0] - s[0]).perp_dot(r) / d;
                        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                            continue;
                        }
                        let p = s[0] + r * u;
                        let apart = (level(carriageway, p) - level(other, p)).abs();
                        assert!(
                            apart > 3.0,
                            "a lane of road #{} crosses the carriageway #{} at {p} {apart:.1} m apart",
                            other.road,
                            carriageway.road
                        );
                        crossings += 1;
                        near_reported += usize::from(p.distance(reported) < 40.0);
                        least = least.min(apart);
                    }
                }
            }
        }
        println!("{crossings} crossings of carriageways' lanes, at least {least:.1} m apart");
        assert!(
            near_reported > 0,
            "nothing passes under the motorway near {reported}"
        );
    }

    /// Where a two-way road splits into one-way ones at (2445, 4341) (one lane each way;
    /// the way to the junction north two turn lanes, the island beginning some 25 m on):
    /// the one-way road of two lanes starts with one open and opens the other over
    /// `lanes::OPEN`, and its lanes start on the two-way road's lane its way, the way back
    /// ends on its own: no lane runs head on into another.
    #[test]
    fn a_two_way_road_splitting_into_one_way_ones_keeps_its_lanes() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let layouts = Layouts::new(&terrain);
        let split = Vec2::new(2445.0, 4341.0);
        let near = |p: Vec2| p.distance(split) < 1.0;
        let (r, road) = (terrain.roads.iter().enumerate())
            .find(|(_, road)| road.oneway == 1 && road.lanes == 2 && near(road.points[0]))
            .expect("the one-way road of two lanes north");
        let open = |along: f32| {
            let section = layouts.get(r).section(road, along);
            section.lanes.iter().filter(|l| l.width > 0.5).count()
        };
        assert_eq!((open(0.0), open(crate::lanes::OPEN + 1.0)), (1, 2));
        // Each way's lane at the split: the two-way road's, the one-way roads' end there.
        let node = (0..network.nodes.len() as u32)
            .find(|&n| {
                let edge = &network.edges[network.nodes[n as usize].edges[0] as usize];
                let at = if edge.ends[0] == n { 0 } else { 1 };
                let lane = &edge.lanes[0];
                let p = if at == 0 {
                    lane.points[0]
                } else {
                    *lane.points.last().unwrap()
                };
                p.distance(split) < 4.0 && network.nodes[n as usize].edges.len() == 3
            })
            .expect("the split's node");
        let legs: Vec<Leg> = (network.nodes[node as usize].edges.iter())
            .flat_map(|&edge| [true, false].map(|forward| Leg { edge, forward }))
            .filter(|&leg| network.legal(leg))
            .collect();
        let arriving = legs.iter().filter(|&&l| network.end(l) == node);
        for &into in arriving {
            let end = *network.lane(into).points.last().unwrap();
            let way = network.lane(into).direction(network.lane(into).length());
            for out in network
                .next(into)
                .filter(|&out| network.lane(out).direction(0.0).dot(way) > 0.5)
            {
                let start = network.lane(out).points[0];
                println!("{into:?} into {out:?}: {end} on to {start}");
                assert!(
                    end.distance(start) < 1.0,
                    "{into:?} ends {end}, {out:?} starts {start}"
                );
            }
        }
    }

    /// Draws the network round a point as an SVG, for looking at a junction: every road's
    /// outline (grey), the through lanes (blue, a dot at their end), the turn lanes
    /// (green), the junctions' conflicts (red: crossing, orange: merging) and who waits
    /// (a black mark where each leg in waits). `NETWORK_AT="x,z,radius,out.svg"`.
    #[test]
    #[ignore]
    fn draw_the_network_round_a_point() {
        let Ok(at) = std::env::var("NETWORK_AT") else {
            return;
        };
        let parts: Vec<&str> = at.split(',').collect();
        let (x, z, r): (f32, f32, f32) = (
            parts[0].parse().unwrap(),
            parts[1].parse().unwrap(),
            parts[2].parse().unwrap(),
        );
        let out = parts[3];
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let centre = Vec2::new(x, z);
        let scale = 1000.0 / (2.0 * r);
        let to = |p: Vec2| (p - centre + Vec2::splat(r)) * scale;
        let near = |p: Vec2| (p - centre).abs().max_element() < r * 1.2;
        let mut svg = String::from(
            "<svg xmlns='http://www.w3.org/2000/svg' width='1000' height='1000'><rect width='1000' height='1000' fill='white'/>",
        );
        let line = |svg: &mut String, points: &[Vec2], colour: &str, width: f32| {
            if !points.iter().any(|&p| near(p)) {
                return;
            }
            let d: Vec<String> = (points.iter())
                .map(|&p| {
                    let q = to(p);
                    format!("{:.1},{:.1}", q.x, q.y)
                })
                .collect();
            svg.push_str(&format!(
                "<polyline points='{}' fill='none' stroke='{colour}' stroke-width='{width}'/>",
                d.join(" ")
            ));
        };
        for road in terrain.roads.iter().filter(|r| r.for_cars()) {
            for (i, w) in road.points.windows(2).enumerate() {
                let side =
                    (w[1] - w[0]).normalize_or_zero().perp() * road.width_at(road.along[i]) / 2.0;
                line(&mut svg, &[w[0] + side, w[1] + side], "#bbb", 1.0);
                line(&mut svg, &[w[0] - side, w[1] - side], "#bbb", 1.0);
            }
        }
        for edge in &network.edges {
            for d in 0..2 {
                let legal = edge.oneway == 0 || (edge.oneway > 0) == (d == 0);
                if !legal {
                    continue;
                }
                let lane = &edge.lanes[d];
                line(&mut svg, &lane.points, "#26c", 1.5);
                if let Some(&end) = lane.points.last().filter(|&&p| near(p)) {
                    let q = to(end);
                    svg.push_str(&format!(
                        "<circle cx='{:.1}' cy='{:.1}' r='3' fill='#26c'/>",
                        q.x, q.y
                    ));
                }
                for turn in edge.turns[d].iter().flatten() {
                    line(&mut svg, &turn.points, "#2a4", 1.2);
                }
            }
        }
        for junction in &network.junctions.list {
            for conflict in &junction.conflicts {
                if !near(conflict.point) {
                    continue;
                }
                let q = to(conflict.point);
                let colour = if conflict.merge { "orange" } else { "red" };
                svg.push_str(&format!("<circle cx='{:.1}' cy='{:.1}' r='5' fill='none' stroke='{colour}' stroke-width='2'/>", q.x, q.y));
            }
            for e in &junction.entrances {
                let lane = network.lane(e.leg);
                let p = lane.point((lane.length() - e.wait).max(0.0));
                if near(p) {
                    let q = to(p);
                    let mark = match e.rule {
                        super::super::junctions::Rule::Priority => "P",
                        _ => "w",
                    };
                    svg.push_str(&format!(
                        "<text x='{:.1}' y='{:.1}' font-size='14'>{mark}</text>",
                        q.x, q.y
                    ));
                }
            }
            let ends: Vec<Vec2> = (junction.entrances.iter())
                .map(|e| *network.lane(e.leg).points.last().unwrap())
                .collect();
            if ends.iter().any(|&p| near(p)) {
                println!(
                    "junction with legs in ending at {:?}: {} legs in, {} turns, {} conflicts",
                    ends,
                    junction.entrances.len(),
                    junction.turns.len(),
                    junction.conflicts.len()
                );
                for c in &junction.conflicts {
                    let t = |k: usize| {
                        let turn = &junction.turns[c.turns[k]];
                        let e = &junction.entrances[turn.entrance];
                        (
                            network.edges[e.leg.edge as usize].road,
                            turn.legs
                                .iter()
                                .map(|l| network.edges[l.edge as usize].road)
                                .collect::<Vec<_>>(),
                        )
                    };
                    println!(
                        "  {} at {} {:?} / {:?} yields {:?}",
                        if c.merge { "merge" } else { "cross" },
                        c.point,
                        t(0),
                        t(1),
                        c.yields
                    );
                }
            }
        }
        svg.push_str("</svg>");
        std::fs::write(out, svg).unwrap();
    }
}
